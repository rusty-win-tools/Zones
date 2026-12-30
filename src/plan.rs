use anyhow::{Result, anyhow, ensure};
use chrono::{
    DateTime, Datelike, Days, LocalResult, Months, NaiveDate, NaiveDateTime, NaiveTime, Offset,
    TimeDelta, TimeZone, Timelike, Utc,
};
use chrono_tz::{IANA_TZDB_VERSION, Tz};
use serde::{Deserialize, Serialize};
use std::fmt::Write;

pub const MAX_CITIES: usize = 16;
pub const DAYS: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct City {
    pub name: String,
    pub zone: Tz,
    pub days: [bool; 7],
    pub open: u16,
    pub close: u16,
}

impl City {
    pub fn new(zone: Tz) -> Self {
        Self {
            name: short_name(zone),
            zone,
            days: [true, true, true, true, true, false, false],
            open: 9 * 60,
            close: 17 * 60,
        }
    }

    pub fn validate(&self) -> Result<()> {
        ensure!(!self.name.trim().is_empty(), "Give the city a name.");
        ensure!(
            self.name.chars().count() <= 48 && !self.name.contains(char::is_control),
            "Use up to 48 characters for the city name."
        );
        ensure!(self.days.contains(&true), "Choose at least one workday.");
        ensure!(
            self.open < 1440 && self.close <= 1440 && self.open != self.close,
            "Use distinct opening and closing times. For all day, use 00:00 to 24:00."
        );
        Ok(())
    }

    pub fn hours(&self) -> String {
        let days = DAYS
            .iter()
            .zip(self.days)
            .filter_map(|(day, enabled)| enabled.then_some(*day))
            .collect::<Vec<_>>()
            .join(" ");
        let next = if self.close < self.open { " +1" } else { "" };
        format!("{days}   {}–{}{next}", clock(self.open), clock(self.close))
    }

    // An overnight shift belongs to the day on which it starts.
    fn remaining(&self, local: DateTime<Tz>) -> u16 {
        let weekday = local.weekday().num_days_from_monday() as usize;
        let now = minute(local.time());
        if self.close < self.open {
            if now < self.close && self.days[(weekday + 6) % 7] {
                return self.close - now;
            }
            if now >= self.open && self.days[weekday] {
                return 1440 - now + self.close;
            }
        } else if self.days[weekday] && now >= self.open {
            return self.close.saturating_sub(now);
        }
        0
    }

    pub fn on_shift(&self, utc: DateTime<Utc>) -> bool {
        self.remaining(utc.with_timezone(&self.zone)) != 0
    }

    fn covers(&self, utc: DateTime<Utc>, duration: u16) -> bool {
        let local = utc.with_timezone(&self.zone);
        let remaining = self.remaining(local);
        if remaining == 0 {
            return false;
        }
        let last = (utc + minutes(duration - 1)).with_timezone(&self.zone);
        if local.offset().fix() != last.offset().fix() {
            // Examine real minutes, not a wall-clock span, during gaps and folds.
            return (1..duration).all(|i| self.on_shift(utc + minutes(i)));
        }
        remaining >= duration || (self.open == 0 && self.close == 1440 && self.remaining(last) > 0)
    }
}

pub fn short_name(zone: Tz) -> String {
    zone.name().rsplit('/').next().unwrap().replace('_', " ")
}

fn minute(time: NaiveTime) -> u16 {
    (time.hour() * 60 + time.minute()) as u16
}

fn minutes(n: u16) -> TimeDelta {
    TimeDelta::minutes(n.into())
}

pub fn clock(m: u16) -> String {
    format!("{:02}:{:02}", m / 60, m % 60)
}

pub fn parse_clock(text: &str, closing: bool) -> Result<u16> {
    if closing && text.trim() == "24:00" {
        return Ok(1440);
    }
    let t = NaiveTime::parse_from_str(text.trim(), "%H:%M")
        .map_err(|_| anyhow!("Use a 24-hour time such as 09:30."))?;
    Ok(minute(t))
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Repeat {
    Once,
    Daily,
    Weekly,
    Fortnightly,
    Monthly,
}

impl Repeat {
    pub const ALL: [Self; 5] = [
        Self::Once,
        Self::Daily,
        Self::Weekly,
        Self::Fortnightly,
        Self::Monthly,
    ];

    fn date(self, first: NaiveDate, index: u16) -> Option<NaiveDate> {
        match self {
            Self::Monthly => first.checked_add_months(Months::new(index.into())),
            Self::Once => Some(first),
            _ => {
                let days = match self {
                    Self::Weekly => 7,
                    Self::Fortnightly => 14,
                    _ => 1,
                };
                first.checked_add_days(Days::new(u64::from(index) * days))
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Fold {
    Ask,
    Earlier,
    Later,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Plan {
    pub title: String,
    pub cities: Vec<City>,
    pub date: String,
    pub time: String,
    pub duration: u16,
    pub repeat: Repeat,
    pub count: u16,
    pub fold: Fold,
}

#[derive(Clone, Debug)]
pub struct LocalSlot {
    pub start: DateTime<Tz>,
    pub end: DateTime<Tz>,
    pub working: bool,
    pub flags: Vec<String>,
}

impl LocalSlot {
    pub fn span(&self) -> String {
        let end = if self.start.date_naive() == self.end.date_naive() {
            self.end.format("%H:%M")
        } else {
            self.end.format("%a %Y-%m-%d %H:%M")
        };
        format!(
            "{} {} – {} {}",
            self.start.format("%a %Y-%m-%d %H:%M"),
            offset(self.start),
            end,
            offset(self.end)
        )
    }
}

#[derive(Clone, Debug)]
pub struct Occurrence {
    pub requested: String,
    pub utc: Option<DateTime<Utc>>,
    pub slots: Vec<LocalSlot>,
    pub issue: Option<String>,
}

impl Occurrence {
    pub fn summary(&self) -> String {
        if let Some(issue) = &self.issue {
            return issue.clone();
        }
        let outside = self.slots.iter().filter(|s| !s.working).count();
        let mut status = if outside == 0 {
            "All within hours".to_string()
        } else {
            format!("{outside} outside hours")
        };
        if self.slots.iter().any(|s| !s.flags.is_empty()) {
            status.push_str("  ·  Clock alert");
        }
        status
    }
}

fn offset(local: DateTime<Tz>) -> String {
    format!("UTC{}", local.offset().fix())
}

fn local_slot(
    city: &City,
    utc: DateTime<Utc>,
    duration: u16,
    previous: Option<DateTime<Utc>>,
) -> LocalSlot {
    let start = utc.with_timezone(&city.zone);
    let end = (utc + minutes(duration)).with_timezone(&city.zone);
    let mut flags = Vec::new();
    if let Some(prev) = previous {
        let old = prev.with_timezone(&city.zone);
        if old.offset().fix() != start.offset().fix() {
            flags.push(format!("Offset changed from {}", offset(old)));
        }
    }
    if start.offset().fix() != end.offset().fix() {
        let change = end.offset().fix().local_minus_utc() - start.offset().fix().local_minus_utc();
        let action = if change > 0 { "skips" } else { "repeats" };
        flags.push(format!(
            "Clock {action} {} min during meeting",
            change.abs() / 60
        ));
    }
    for (name, local) in [("Start", start), ("End", end)] {
        if let LocalResult::Ambiguous(first, _) =
            city.zone.from_local_datetime(&local.naive_local())
        {
            let which = if first == local { "earlier" } else { "later" };
            flags.push(format!("{name} in repeated hour ({which})"));
        }
    }
    LocalSlot {
        start,
        end,
        working: city.covers(utc, duration),
        flags,
    }
}

impl Plan {
    pub fn new(zone: Tz, date: NaiveDate) -> Self {
        Self {
            title: String::new(),
            cities: vec![City::new(zone)],
            date: date.to_string(),
            time: "09:00".into(),
            duration: 30,
            repeat: Repeat::Once,
            count: 4,
            fold: Fold::Ask,
        }
    }

    pub fn title(&self) -> &str {
        match self.title.trim() {
            "" => "Meeting",
            name => name,
        }
    }

    pub fn total(&self) -> u16 {
        if self.repeat == Repeat::Once {
            1
        } else {
            self.count
        }
    }

    pub fn validate(&self) -> Result<NaiveDateTime> {
        ensure!(
            (1..=MAX_CITIES).contains(&self.cities.len()),
            "Choose 1–{MAX_CITIES} cities."
        );
        for city in &self.cities {
            city.validate()?;
        }
        ensure!(
            (1..=720).contains(&self.duration),
            "Set a duration of 1–720 minutes."
        );
        ensure!(
            (2..=52).contains(&self.count),
            "Set a series length of 2–52 meetings."
        );
        let date = NaiveDate::parse_from_str(self.date.trim(), "%Y-%m-%d")
            .map_err(|_| anyhow!("Enter a valid date as YYYY-MM-DD."))?;
        let time = parse_clock(&self.time, false)?;
        ensure!(
            date.year() >= 1970 && self.in_range(date),
            "All occurrences must be between 1970 and 2099."
        );
        Ok(date
            .and_hms_opt((time / 60).into(), (time % 60).into(), 0)
            .unwrap())
    }

    fn in_range(&self, first: NaiveDate) -> bool {
        self.repeat
            .date(first, self.total() - 1)
            .is_some_and(|last| last.year() <= 2099)
    }

    fn resolve(&self, first: NaiveDateTime, n: u16) -> (String, Result<DateTime<Utc>>) {
        let date = self.repeat.date(first.date(), n).unwrap();
        let requested = date.and_time(first.time());
        if self.repeat == Repeat::Monthly && date.day() != first.day() {
            let label = format!(
                "{}-{:02} {}",
                date.format("%Y-%m"),
                first.day(),
                first.format("%H:%M")
            );
            return (label, Err(anyhow!("Skipped: no such day in this month.")));
        }
        let zone = self.cities[0].zone;
        let result = match zone.from_local_datetime(&requested) {
            LocalResult::Single(dt) => Ok(dt),
            LocalResult::None => Err(anyhow!(
                "Skipped: this local time does not exist in {zone}. Choose a different start."
            )),
            LocalResult::Ambiguous(a, b) => match self.fold {
                Fold::Ask => Err(anyhow!(
                    "Ambiguous time in {zone}. Choose Earlier ({}) or Later ({}).",
                    offset(a),
                    offset(b)
                )),
                Fold::Earlier => Ok(a),
                Fold::Later => Ok(b),
            },
        };
        (
            requested.format("%a %Y-%m-%d %H:%M").to_string(),
            result.map(|v| v.to_utc()),
        )
    }

    pub fn calculate(&self) -> Result<Vec<Occurrence>> {
        let first = self.validate()?;
        let mut previous = None;
        let mut occurrences = Vec::new();
        for i in 0..self.total() {
            let (requested, instant) = self.resolve(first, i);
            let occurrence = match instant {
                Ok(utc) => {
                    let slots = self
                        .cities
                        .iter()
                        .map(|c| local_slot(c, utc, self.duration, previous))
                        .collect();
                    previous = Some(utc);
                    Occurrence {
                        requested,
                        utc: Some(utc),
                        slots,
                        issue: None,
                    }
                }
                Err(e) => Occurrence {
                    requested,
                    utc: None,
                    slots: Vec::new(),
                    issue: Some(e.to_string()),
                },
            };
            occurrences.push(occurrence);
        }
        Ok(occurrences)
    }

    pub fn suggestions(&self) -> Result<Vec<NaiveDateTime>> {
        let from = self.validate()?;
        ensure!(
            self.cities.len() > 1,
            "Add another city to compare work hours."
        );
        let round = (15 - minute(from.time()) % 15) % 15;
        let mut options = Vec::new();
        let mut last = None;
        for step in 0..(7 * 96) {
            let wall = from + minutes(round + step * 15);
            if !self.in_range(wall.date()) {
                break;
            }
            if last == Some(wall.date()) {
                continue;
            }
            let fits = (0..self.total()).all(|i| {
                let (_, instant) = self.resolve(wall, i);
                instant.is_ok_and(|utc| self.cities.iter().all(|c| c.covers(utc, self.duration)))
            });
            if fits {
                options.push(wall);
                last = Some(wall.date());
            }
        }
        Ok(options)
    }

    pub fn share(&self, occurrences: &[Occurrence]) -> String {
        let mut text = format!(
            "{}\n{} min · {:?} · {} occurrence(s) · source: {}\n",
            self.title(),
            self.duration,
            self.repeat,
            self.total(),
            self.cities[0].zone
        );
        for (i, event) in occurrences.iter().enumerate() {
            let _ = writeln!(text, "\n#{}  {}", i + 1, event.requested);
            if let Some(issue) = &event.issue {
                let _ = writeln!(text, "NOT SCHEDULED — {issue}");
                continue;
            }
            if let Some(utc) = event.utc {
                let _ = writeln!(text, "{} UTC", utc.format("%Y-%m-%d %H:%M"));
            }
            for (city, slot) in self.cities.iter().zip(&event.slots) {
                let _ = write!(text, "{} ({}): {}", city.name, city.zone, slot.span());
                if !slot.working {
                    text.push_str(" · outside working hours");
                }
                for flag in &slot.flags {
                    let _ = write!(text, " · {flag}");
                }
                text.push('\n');
            }
        }
        let _ = writeln!(text, "\nIANA time zone data {IANA_TZDB_VERSION}");
        text
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono_tz::{America::New_York, Asia::Kathmandu, Europe::London, Pacific::Auckland, UTC};

    fn plan(date: &str, time: &str) -> Plan {
        let mut p = Plan::new(New_York, date.parse().unwrap());
        p.time = time.to_owned();
        p.cities.push(City::new(London));
        p
    }

    #[test]
    fn gap_never_moves_the_meeting_and_fold_requires_an_explicit_choice() {
        let gap = plan("2027-03-14", "02:30");
        let events = gap.calculate().unwrap();
        assert_eq!(events[0].utc, None);
        assert!(gap.share(&events).contains("NOT SCHEDULED"));
        let mut p = plan("2027-11-07", "01:15");
        assert!(p.calculate().unwrap()[0].summary().contains("Ambiguous"));
        p.fold = Fold::Earlier;
        let early = p.calculate().unwrap();
        p.fold = Fold::Later;
        let late = p.calculate().unwrap();
        assert_eq!(late[0].utc.unwrap() - early[0].utc.unwrap(), minutes(60));
        assert!(p.share(&late).contains("repeated hour (later)"));
    }

    #[test]
    fn weekly_meetings_keep_the_origin_clock_and_warn_when_offsets_diverge() {
        let mut p = plan("2027-03-08", "10:00");
        p.repeat = Repeat::Weekly;
        let events = p.calculate().unwrap();
        let london: Vec<_> = events.iter().map(|e| e.slots[1].start.hour()).collect();
        assert_eq!(london, [15, 14, 14, 15]);
        assert!(events.iter().all(|e| e.slots[0].start.hour() == 10));
        assert_eq!(events[1].slots[0].flags, ["Offset changed from UTC-05:00"]);
        assert_eq!(events[3].slots[1].flags, ["Offset changed from UTC+00:00"]);
    }

    #[test]
    fn real_elapsed_minutes_span_dst_and_only_included_minutes_must_be_open() {
        let mut p = plan("2027-03-14", "01:45");
        p.cities[0].days.fill(true);
        p.cities[0].open = 60;
        p.cities[0].close = 195;
        let spring = p.calculate().unwrap();
        assert!(spring[0].slots[0].working);
        assert!(p.share(&spring).contains("Clock skips 60 min"));
        p.duration = 31;
        assert!(!p.calculate().unwrap()[0].slots[0].working);
        p.date = "2027-11-07".into();
        p.fold = Fold::Earlier;
        p.cities[0].open = 90;
        let autumn = p.calculate().unwrap();
        assert!(!autumn[0].slots[0].working);
        assert!(p.share(&autumn).contains("Clock repeats 60 min"));
    }

    #[test]
    fn missing_monthly_date_is_skipped_not_clamped_or_shifted() {
        let mut p = plan("2028-01-31", "09:00");
        p.repeat = Repeat::Monthly;
        let times = p.calculate().unwrap();
        assert!(times[1].issue.is_some());
        assert_eq!(times[2].slots[0].start.day(), 31);
        p.date = "2028-02-29".into();
        assert!(p.validate().is_ok());
        p.date = "2027-02-29".into();
        assert!(p.validate().is_err());
        p.date = "2099-12-31".into();
        assert!(p.validate().is_err());
    }

    #[test]
    fn workdays_anchor_night_shifts_and_midnight_boundaries() {
        let mut city = City::new(UTC);
        city.days = [true, false, false, false, false, false, false];
        city.open = 22 * 60;
        city.close = 2 * 60;
        let late = Utc.with_ymd_and_hms(2027, 1, 4, 23, 30, 0).unwrap();
        assert!(city.covers(late, 150));
        assert!(!city.covers(late, 151));
        assert!(city.covers(late + minutes(60), 90));
        assert!(!city.on_shift(late + minutes(1440)));
        city.open = 0;
        city.close = parse_clock("24:00", true).unwrap();
        assert!(!city.covers(late, 31));
        city.days[1] = true;
        assert!(city.covers(late, 31));
        assert!(parse_clock("24:00", false).is_err());
    }

    #[test]
    fn overlap_requires_full_series_and_rounds_up() {
        let mut p = plan("2027-03-08", "09:01");
        p.repeat = Repeat::Weekly;
        p.duration = 60;
        p.cities[1].open = 14 * 60;
        p.cities[1].close = 16 * 60;
        let next = p.suggestions().unwrap();
        assert_eq!(next[0].to_string(), "2027-03-08 10:00:00");
        p.cities[1].open = 14 * 60 + 1;
        assert!(p.suggestions().unwrap().is_empty());
        p.repeat = Repeat::Once;
        assert_eq!(
            p.suggestions().unwrap()[0].to_string(),
            "2027-03-08 09:15:00"
        );
    }

    #[test]
    fn share_keeps_quarter_hour_offsets_and_calendar_rollover() {
        let mut p = plan("2027-12-31", "12:00");
        p.cities.extend([City::new(Kathmandu), City::new(Auckland)]);
        let exported = p.share(&p.calculate().unwrap());
        assert!(exported.contains("22:45 UTC+05:45"));
        assert!(exported.contains("2028-01-01 06:00 UTC+13:00"));
        let restored: Plan = serde_json::from_slice(&serde_json::to_vec(&p).unwrap()).unwrap();
        assert_eq!(restored, p);
    }
}
