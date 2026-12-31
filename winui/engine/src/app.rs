#[path = r"..\..\..\src\plan.rs"]
mod plan;

use anyhow::{Context, Result, bail, ensure};
use chrono::{DateTime, Offset, TimeDelta, Utc};
use chrono_tz::{IANA_TZDB_VERSION, TZ_VARIANTS, Tz};
use plan::{City, MAX_CITIES, Plan, Repeat, clock, parse_clock, short_name};
use serde_json::{Value, json};
use std::{fs, io::Write, path::Path};

#[derive(Default)]
pub struct Engine {
    plan: Option<Plan>,
}

fn load_plan() -> Result<Plan> {
    let plan = match fs::read(crate::data_dir()?.join("planner.json")) {
        Ok(bytes) => serde_json::from_slice(&bytes).context("Could not read the saved meeting")?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            let zone = iana_time_zone::get_timezone()
                .ok()
                .and_then(|name| name.parse::<Tz>().ok())
                .unwrap_or(Tz::UTC);
            Plan::new(zone, Utc::now().with_timezone(&zone).date_naive())
        }
        Err(e) => return Err(e.into()),
    };
    plan.validate()?;
    Ok(plan)
}

fn save_plan(current: &Plan, plan: &Plan) -> Result<()> {
    let path = crate::data_dir()?.join("planner.json");
    ensure!(
        !path.try_exists()? || load_plan()? == *current,
        "This meeting changed in another window. Reopen Zones to reload."
    );
    crate::store::save(&path, serde_json::to_vec_pretty(plan)?)?;
    Ok(())
}

fn text<'a>(request: &'a Value, key: &str) -> Result<&'a str> {
    request[key]
        .as_str()
        .with_context(|| format!("Provide {key}."))
}

fn index(plan: &Plan, value: &Value) -> Result<usize> {
    let i = serde_json::from_value::<usize>(value.clone())?;
    ensure!(i < plan.cities.len(), "Select a city in this comparison.");
    Ok(i)
}

fn revise(current: &Plan, op: &str, request: &Value) -> Result<Plan> {
    let mut plan = current.clone();
    match op {
        "compare" | "overlap" => {
            let fields = &request["meeting"];
            let source = index(current, &fields["source"])?;
            plan.cities.swap(0, source);
            plan.title = text(fields, "title")?.trim().into();
            ensure!(
                plan.title.chars().count() <= 100 && !plan.title.contains(char::is_control),
                "Use up to 100 characters for the meeting title."
            );
            plan.date = text(fields, "date")?.into();
            plan.time = clock(parse_clock(text(fields, "time")?, false)?);
            plan.duration = serde_json::from_value(fields["duration"].clone())?;
            plan.repeat = serde_json::from_value(fields["repeat"].clone())?;
            plan.count = serde_json::from_value(fields["count"].clone())?;
            plan.fold = serde_json::from_value(fields["fold"].clone())?;
        }
        "city" => {
            let zone: Tz = text(request, "zone")?
                .parse()
                .context("Select a listed IANA time zone.")?;
            let name = text(request, "name")?.trim();
            let city = City {
                zone,
                name: if name.is_empty() {
                    short_name(zone)
                } else {
                    name.into()
                },
                days: serde_json::from_value(request["days"].clone())?,
                open: parse_clock(text(request, "open")?, false)?,
                close: parse_clock(text(request, "close")?, true)?,
            };
            city.validate()?;
            let target = if request["index"].is_null() {
                ensure!(
                    plan.cities.len() < MAX_CITIES,
                    "Compare up to {MAX_CITIES} cities."
                );
                None
            } else {
                Some(index(current, &request["index"])?)
            };
            ensure!(
                !plan
                    .cities
                    .iter()
                    .enumerate()
                    .any(|(i, other)| Some(i) != target
                        && other.name.to_lowercase() == city.name.to_lowercase()),
                "Give each city a unique display name."
            );
            if let Some(i) = target {
                plan.cities[i] = city;
            } else {
                plan.cities.push(city);
            }
        }
        "remove" => {
            ensure!(plan.cities.len() > 1, "Keep at least one city.");
            plan.cities.remove(index(current, &request["index"])?);
        }
        _ => bail!("Unknown planner command."),
    }
    plan.validate()?;
    Ok(plan)
}

// Consecutive working quarters on a shared 24-hour axis, starting six hours before the meeting.
fn shifts(city: &City, utc: DateTime<Utc>) -> Vec<(i64, i64)> {
    let start = utc - TimeDelta::hours(6);
    let mut spans = Vec::new();
    let mut open = None;
    for minute in (0..=1440).step_by(15) {
        if minute < 1440 && city.on_shift(start + TimeDelta::minutes(minute)) {
            open.get_or_insert(minute);
        } else if let Some(begin) = open.take() {
            spans.push((begin, minute));
        }
    }
    spans
}

// The ribbon measures elapsed minutes. Start a new wall-clock segment at
// each offset change rather than interpolating through a skipped/repeated hour.
fn clock_segments(city: &City, utc: DateTime<Utc>) -> Vec<(i64, String, String)> {
    let start = utc - TimeDelta::hours(6);
    let at = |minute| (start + TimeDelta::minutes(minute)).with_timezone(&city.zone);
    let mark = |minute| {
        let local = at(minute);
        (
            minute,
            local.format("%Y-%m-%d %H:%M").to_string(),
            local.offset().fix().to_string(),
        )
    };
    let mut segments = vec![mark(0)];
    let mut offset = at(0).offset().fix();
    for hour in 1..=24 {
        let end = hour * 60;
        let next = at(end).offset().fix();
        if next != offset {
            if let Some(change) =
                (end - 59..=end).find(|&m| m < 1440 && at(m).offset().fix() != offset)
            {
                segments.push(mark(change));
            }
            offset = next;
        }
    }
    segments
}

fn comparison(plan: &Plan, op: &str) -> Result<Value> {
    let occurrences = plan.calculate()?;
    let events = occurrences
        .iter()
        .map(|event| {
            let slots = event
                .slots
                .iter()
                .zip(&plan.cities)
                .map(|(slot, city)| {
                    json!({
                        "span": slot.span(), "working": slot.working, "flags": slot.flags,
                        "shifts": shifts(city, slot.start.to_utc()),
                        "clocks": clock_segments(city, slot.start.to_utc()),
                    })
                })
                .collect::<Vec<_>>();
            json!({
                "requested": event.requested, "summary": event.summary(), "issue": event.issue,
                "utc": event.utc.map(|dt| dt.format("%a %Y-%m-%d %H:%M UTC").to_string()),
                "alert": event.issue.is_some() || event.slots.iter().any(|s| !s.flags.is_empty()),
                "slots": slots,
            })
        })
        .collect::<Vec<_>>();
    let mut result = json!({
        "meeting": plan,
        "hours": plan.cities.iter().map(City::hours).collect::<Vec<_>>(),
        "events": events, "share": plan.share(&occurrences),
    });
    if op == "load" {
        result["zones"] = json!(&TZ_VARIANTS[..]);
        result["database"] = json!(IANA_TZDB_VERSION);
        result["patterns"] = json!(Repeat::ALL);
    } else if op == "overlap" {
        result["suggestions"] = json!(
            plan.suggestions()?
                .iter()
                .map(|dt| json!({
                    "label": dt.format("%a %b %d · %H:%M").to_string(),
                    "date": dt.date().to_string(), "time": dt.format("%H:%M").to_string()
                }))
                .collect::<Vec<_>>()
        );
    }
    Ok(result)
}

impl Engine {
    pub fn handle(&mut self, request: &Value) -> Result<Value> {
        if self.plan.is_none() {
            self.plan = Some(load_plan()?);
        }
        let current = self.plan.as_ref().context("No meeting loaded.")?;
        let op = text(request, "op")?;
        match op {
            "load" => comparison(current, op),
            "today" => {
                let city = &current.cities[index(current, &request["source"])?];
                Ok(json!(Utc::now().with_timezone(&city.zone).date_naive()))
            }
            "export" => {
                let path = Path::new(text(request, "path")?);
                ensure!(
                    crate::store::local(path)
                        && path
                            .extension()
                            .is_some_and(|e| e.eq_ignore_ascii_case("txt")),
                    "Select a new .txt file."
                );
                let output = current.share(&current.calculate()?);
                let mut file = fs::File::create_new(path)
                    .context("Choose a new filename. Existing files are not replaced.")?;
                file.write_all(output.as_bytes())?;
                file.sync_all()?;
                Ok(Value::Null)
            }
            _ => {
                let plan = revise(current, op, request)?;
                let result = comparison(&plan, op)?;
                if &plan != current {
                    save_plan(current, &plan).context("Could not save your comparison")?;
                    self.plan = Some(plan);
                }
                Ok(result)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hover_clock_handles_a_fold_between_quarter_hour_samples() {
        let city = City::new(chrono_tz::America::New_York);
        let display = clock_segments(&city, "2027-11-07T05:40:00Z".parse().unwrap());
        assert_eq!(
            display,
            [
                (0, "2027-11-06 19:40".into(), "-04:00".into()),
                (380, "2027-11-07 01:00".into(), "-05:00".into())
            ]
        );
    }

    #[test]
    fn switch_source_preserves_wall_time_and_reports_skipped_hour() {
        let mut p = Plan::new(Tz::UTC, "2027-03-14".parse().unwrap());
        p.cities.push(City::new(chrono_tz::America::New_York));
        let edited = revise(
            &p,
            "compare",
            &json!({"meeting": {
                "source": 1, "title": "Test", "date": p.date, "time": "02:15",
                "duration": 30, "count": 2, "repeat": "Weekly", "fold": "Ask"
            }}),
        )
        .unwrap();
        let data = comparison(&edited, "compare").unwrap();
        assert!(data["events"][0]["utc"].is_null());
        assert_eq!(data["events"][1]["utc"], "Sun 2027-03-21 06:15 UTC");
        assert!(data["share"].as_str().unwrap().contains("NOT SCHEDULED"));
    }

    #[test]
    fn city_changes_guard_unique_names_days_and_last_city() {
        let p = Plan::new(Tz::UTC, "2030-07-01".parse().unwrap());
        assert!(revise(&p, "remove", &json!({"index":0})).is_err());
        let mut add = json!({"name": "utc", "zone": "Europe/London", "open": "00:00",
            "close": "24:00", "days": [true, true, true, true, true, false, false]});
        assert!(revise(&p, "city", &add).is_err());
        add["name"] = json!("");
        let edited = revise(&p, "city", &add).unwrap();
        assert_eq!(edited.cities[1].name, "London");
        assert_eq!(
            shifts(
                &edited.cities[1],
                edited.calculate().unwrap()[0].utc.unwrap()
            ),
            [(0, 1440)]
        );
        assert_eq!(p.cities.len(), 1);
    }
}
