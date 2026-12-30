use crate::plan::{
    City, DAYS, Fold, MAX_CITIES, Occurrence, Plan, Repeat, clock, parse_clock, short_name,
};
use anyhow::{Result, ensure};
use chrono::{DateTime, NaiveDate, NaiveDateTime, TimeDelta, Utc};
use chrono_tz::{IANA_TZDB_VERSION, TZ_VARIANTS, Tz};
use pulse_ui::{
    self as p, Latest, Palette, Shell, eframe,
    egui::{self, *},
};
use std::{
    fs::{self, File},
    io::{self, Write},
    path::Path,
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

const DATA: &str = "planner.json";
const PAGES: &[(&str, &str)] = &[
    ("\u{e823}", "Plan"),
    ("\u{e774}", "Cities"),
    ("\u{e72d}", "Share"),
];

fn load(path: &Path) -> Result<Plan> {
    let plan: Plan = match fs::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes)?,
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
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

struct Editor {
    index: Option<usize>,
    city: City,
    open: String,
    close: String,
    search: String,
    choosing: bool,
}

impl Editor {
    fn new(source: Option<(usize, &City)>) -> Self {
        let mut city = source
            .map(|(_, c)| c.clone())
            .unwrap_or_else(|| City::new(Tz::UTC));
        if source.is_none() {
            city.name.clear();
        }
        Self {
            index: source.map(|s| s.0),
            open: clock(city.open),
            close: clock(city.close),
            city,
            search: String::new(),
            choosing: source.is_none(),
        }
    }

    fn result(&self, cities: &[City]) -> Result<City> {
        let mut city = self.city.clone();
        city.open = parse_clock(&self.open, false)?;
        city.close = parse_clock(&self.close, true)?;
        city.name = city.name.trim().to_owned();
        city.validate()?;
        ensure!(
            !cities
                .iter()
                .enumerate()
                .any(|(i, c)| Some(i) != self.index
                    && c.name.to_lowercase() == city.name.to_lowercase()),
            "Choose a unique name to distinguish these cities."
        );
        Ok(city)
    }

    fn show(&mut self, ui: &mut Ui, t: Palette) {
        if self.choosing {
            p::search(
                ui,
                &mut self.search,
                "Search IANA names, e.g. New York or Kolkata",
                ui.available_width() - 24.,
            );
            let needle = self.search.trim().to_lowercase().replace(' ', "_");
            let zones: Vec<_> = TZ_VARIANTS
                .iter()
                .copied()
                .filter(|z| z.name().to_lowercase().contains(&needle))
                .collect();
            if zones.is_empty() {
                ui.label(p::small(t, "No match. Try a nearby IANA city with the same time rules, then give it a local name."));
            }
            ScrollArea::vertical()
                .id_salt("zone-list")
                .max_height(244.)
                .show_rows(ui, p::CONTROL, zones.len(), |ui, range| {
                    for &zone in &zones[range] {
                        if ui.selectable_label(false, zone.name()).clicked() {
                            if self.city.name.is_empty()
                                || self.city.name == short_name(self.city.zone)
                            {
                                self.city.name = short_name(zone);
                            }
                            self.city.zone = zone;
                            self.choosing = false;
                        }
                    }
                });
            return;
        }
        ui.horizontal(|ui| {
            p::badge(ui, t, self.city.zone.name());
            if ui.button("Change zone").clicked() {
                self.choosing = true;
            }
        });
        ui.horizontal(|ui| {
            ui.label("Display name");
            ui.add(TextEdit::singleline(&mut self.city.name).char_limit(48));
        });
        ui.label(p::small(
            t,
            "Local workdays • select the day each shift starts",
        ));
        ui.horizontal_wrapped(|ui| {
            for (day, active) in DAYS.iter().zip(&mut self.city.days) {
                ui.toggle_value(active, *day);
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.label("Open");
            ui.add(TextEdit::singleline(&mut self.open).desired_width(70.));
            ui.label("Close");
            ui.add(TextEdit::singleline(&mut self.close).desired_width(70.));
        });
        ui.label(p::small(
            t,
            "HH:MM • earlier closing times mean overnight. Use 00:00 to 24:00 for all day.",
        ));
    }
}

struct Search {
    plan: Plan,
    result: Arc<Latest<Result<Vec<NaiveDateTime>>>>,
}

pub struct Zones {
    shell: Shell,
    page: usize,
    plan: Plan,
    events: Vec<Occurrence>,
    preview: String,
    current: usize,
    search: Option<Search>,
    suggestions: Option<Vec<NaiveDateTime>>,
    editing: Option<Editor>,
    removing: Option<usize>,
    invalid: Option<String>,
    read_error: Option<String>,
    write_error: Option<String>,
    save_after: Option<Instant>,
    export: Option<Arc<Latest<io::Result<()>>>>,
}

impl Zones {
    pub fn new(_: &eframe::CreationContext<'_>, shell: Shell) -> Self {
        let data = load(&shell.dir.join(DATA));
        let read_error = data.as_ref().err().map(ToString::to_string);
        let plan = data.unwrap_or_else(|_| Plan::new(Tz::UTC, Utc::now().date_naive()));
        let events = plan.calculate().unwrap_or_default();
        let preview = plan.share(&events);
        Self {
            shell,
            page: 0,
            plan,
            events,
            preview,
            current: 0,
            search: None,
            suggestions: None,
            editing: None,
            removing: None,
            invalid: None,
            read_error,
            write_error: None,
            save_after: None,
            export: None,
        }
    }

    fn changed(&mut self, ctx: &Context) {
        self.suggestions = None;
        self.current = 0;
        match self.plan.calculate() {
            Ok(events) => {
                self.events = events;
                self.preview = self.plan.share(&self.events);
                self.invalid = None;
                let delay = Duration::from_millis(400);
                self.save_after = Some(Instant::now() + delay);
                ctx.request_repaint_after(delay);
            }
            Err(error) => {
                self.events.clear();
                self.preview.clear();
                self.invalid = Some(error.to_string());
                self.save_after = None;
            }
        }
    }

    fn save(&mut self) {
        self.save_after = None;
        let result = serde_json::to_vec_pretty(&self.plan)
            .map_err(io::Error::other)
            .and_then(|bytes| p::save(&self.shell.dir.join(DATA), bytes));
        self.write_error = result.err().map(|e| format!("Changes not saved: {e}"));
    }

    fn add_city(&mut self) {
        if self.plan.cities.len() < MAX_CITIES {
            self.editing = Some(Editor::new(None));
        } else {
            self.shell
                .notice(format!("Up to {MAX_CITIES} cities per comparison."));
        }
    }

    fn find(&mut self, ctx: &Context) {
        if self.search.is_some() || self.invalid.is_some() {
            return;
        }
        if self.plan.cities.len() == 1 {
            self.add_city();
            return;
        }
        self.page = 0;
        self.suggestions = None;
        let plan = self.plan.clone();
        let result = Latest::new(ctx);
        let sender = result.clone();
        thread::spawn(move || sender.post(plan.suggestions()));
        self.search = Some(Search {
            plan: self.plan.clone(),
            result,
        });
    }

    fn background(&mut self) {
        if let Some(search) = &self.search
            && let Some(answer) = search.result.take()
        {
            if self.plan == search.plan {
                match answer {
                    Ok(slots) => self.suggestions = Some(slots),
                    Err(error) => self.shell.notice(error.to_string()),
                }
            }
            self.search = None;
        }
        if let Some(export) = &self.export
            && let Some(answer) = export.take()
        {
            self.shell.notice(match answer {
                Ok(()) => "Local times saved.".into(),
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
                    "Choose a new filename. Existing files are not replaced.".into()
                }
                Err(e) => format!("Could not save: {e}"),
            });
            self.export = None;
        }
    }

    fn controls(&mut self, ui: &mut Ui) {
        let t = self.shell.t;
        let plan = &mut self.plan;
        p::panel(ui, t, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.add(
                    TextEdit::singleline(&mut plan.title)
                        .desired_width(210.)
                        .char_limit(100)
                        .hint_text("Meeting title (optional)"),
                );
                ui.label("Set in");
                let mut origin = 0;
                ComboBox::from_id_salt("origin")
                    .selected_text(plan.cities[0].zone.name())
                    .width(225.)
                    .show_ui(ui, |ui| {
                        for (i, c) in plan.cities.iter().enumerate() {
                            ui.selectable_value(&mut origin, i, format!("{} • {}", c.name, c.zone));
                        }
                    })
                    .response
                    .on_hover_text(
                        "Changing the source keeps the entered wall time, not the instant.",
                    );
                plan.cities.swap(0, origin);
            });
            ui.horizontal_wrapped(|ui| {
                ui.label("Date");
                if p::glyph_button(ui, "\u{e76b}", "Previous day").clicked() {
                    step_date(&mut plan.date, -1);
                }
                ui.add(
                    TextEdit::singleline(&mut plan.date)
                        .desired_width(95.)
                        .hint_text("YYYY-MM-DD"),
                );
                if p::glyph_button(ui, "\u{e76c}", "Next day").clicked() {
                    step_date(&mut plan.date, 1);
                }
                if ui.button("Today").clicked() {
                    plan.date = Utc::now()
                        .with_timezone(&plan.cities[0].zone)
                        .date_naive()
                        .to_string();
                }
                ui.label("At");
                ui.add(
                    TextEdit::singleline(&mut plan.time)
                        .desired_width(56.)
                        .hint_text("HH:MM"),
                );
                ui.add(
                    DragValue::new(&mut plan.duration)
                        .range(1..=720)
                        .suffix(" min"),
                );
            });
            ui.horizontal_wrapped(|ui| {
                ComboBox::from_id_salt("recurrence").width(125.)
                    .selected_text(format!("{:?}", plan.repeat)).show_ui(ui, |ui| {
                        for repeat in Repeat::ALL {
                            ui.selectable_value(&mut plan.repeat, repeat, format!("{repeat:?}"));
                        }
                    });
                if plan.repeat != Repeat::Once {
                    ui.add(DragValue::new(&mut plan.count).range(2..=52).suffix(" times"));
                }
                ui.label("Repeated hour");
                ComboBox::from_id_salt("fold").width(95.)
                    .selected_text(format!("{:?}", plan.fold)).show_ui(ui, |ui| {
                        for fold in [Fold::Ask, Fold::Earlier, Fold::Later] {
                            ui.selectable_value(&mut plan.fold, fold, format!("{fold:?}"));
                        }
                    }).response.on_hover_text("If a source time occurs twice, choose the earlier or later instant for this series.");
            });
        });
    }

    fn planner(&mut self, ui: &mut Ui) {
        let t = self.shell.t;
        p::header(ui, "Meeting planner", |ui| {
            if p::primary(ui, t, "Find overlap").clicked() {
                self.find(ui.ctx());
            }
            if ui.button("Add city").clicked() {
                self.add_city();
            }
        });
        let before = self.plan.clone();
        self.controls(ui);
        if self.plan != before {
            self.changed(ui.ctx());
        }
        if let Some(error) = &self.invalid {
            ui.colored_label(
                t.danger,
                format!("{error} Changes are not saved until corrected."),
            );
            return;
        }
        if self.plan.cities.len() == 1 {
            ui.label(p::small(
                t,
                "Add a second city to compare schedules. Edit shifts in Cities.",
            ));
        }
        if self.search.is_some() {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label("Checking every occurrence against local working hours…");
            });
        }
        if let Some(slots) = &self.suggestions {
            let mut selected = None;
            p::panel(ui, t, |ui| {
                ui.label(p::section("Common working hours"));
                ui.label(p::small(t, format!(
                    "First fit per day in {} • next 7 days from the selected time • 15 min grid • entire series",
                    self.plan.cities[0].name
                )));
                if slots.is_empty() {
                    ui.colored_label(t.warning, "No shared slot. Try a shorter meeting, a different repeat pattern or wider shifts.");
                }
                ui.horizontal_wrapped(|ui| {
                    for slot in slots {
                        if ui
                            .button(slot.format("%a %b %d • %H:%M").to_string())
                            .clicked()
                        {
                            selected = Some(*slot);
                        }
                    }
                });
            });
            if let Some(slot) = selected {
                self.plan.date = slot.date().to_string();
                self.plan.time = slot.format("%H:%M").to_string();
                self.changed(ui.ctx());
            }
        }
        if self.events.len() > 1 {
            let alerts = self
                .events
                .iter()
                .filter(|e| e.issue.is_some() || e.slots.iter().any(|s| !s.flags.is_empty()))
                .count();
            ui.horizontal_wrapped(|ui| {
                ui.label("Occurrence");
                ComboBox::from_id_salt("instance")
                    .width(244.)
                    .selected_text(format!(
                        "#{}  {}",
                        self.current + 1,
                        self.events[self.current].requested
                    ))
                    .show_ui(ui, |ui| {
                        for (i, e) in self.events.iter().enumerate() {
                            ui.selectable_value(
                                &mut self.current,
                                i,
                                format!("#{}  {} • {}", i + 1, e.requested, e.summary()),
                            );
                        }
                    });
                if alerts > 0 && ui.button(format!("{alerts} clock alerts • Next")).clicked() {
                    let count = self.events.len();
                    self.current = (1..=count)
                        .map(|i| (self.current + i) % count)
                        .find(|&i| {
                            self.events[i].issue.is_some()
                                || self.events[i].slots.iter().any(|s| !s.flags.is_empty())
                        })
                        .unwrap_or(0);
                }
            });
        }
        let occurrence = &self.events[self.current];
        if let Some(error) = &occurrence.issue {
            ui.colored_label(t.danger, error);
            return;
        }
        let Some(utc) = occurrence.utc else { return };
        ui.horizontal_wrapped(|ui| {
            ui.label(p::section(utc.format("%a %Y-%m-%d %H:%M UTC").to_string()));
            p::badge(ui, t, &occurrence.summary());
        });
        ui.label(p::small(t, "24 real hours • shaded shifts sampled every 15 min • solid meeting • hover for local time"));
        for (city, slot) in self.plan.cities.iter().zip(&occurrence.slots) {
            p::panel(ui, t, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(p::section(&city.name));
                    ui.label(p::small(t, city.zone.name()));
                    if slot.working {
                        ui.colored_label(t.accent, "In hours");
                    } else {
                        ui.colored_label(t.warning, "Outside hours");
                    }
                });
                ui.label(slot.span());
                ribbon(ui, t, city, utc, self.plan.duration);
                for message in &slot.flags {
                    ui.colored_label(t.warning, message);
                }
            });
        }
    }

    fn cities(&mut self, ui: &mut Ui) {
        let t = self.shell.t;
        p::header(ui, "Cities & hours", |ui| {
            if p::primary(ui, t, "Add city").clicked() {
                self.add_city();
            }
        });
        ui.label(p::small(
            t,
            format!(
                "IANA {IANA_TZDB_VERSION} • changing source keeps the entered time in the new city."
            ),
        ));
        let mut origin = None;
        for (i, city) in self.plan.cities.iter().enumerate() {
            p::panel(ui, t, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(p::section(&city.name));
                    ui.label(city.zone.name());
                    if i == 0 {
                        p::badge(ui, t, "Source");
                    }
                });
                ui.label(p::small(t, city.hours()));
                ui.horizontal_wrapped(|ui| {
                    if ui.button("Edit hours & zone").clicked() {
                        self.editing = Some(Editor::new(Some((i, city))));
                    }
                    if i != 0 && ui.button("Use as source").clicked() {
                        origin = Some(i);
                    }
                    if self.plan.cities.len() > 1 && ui.button("Remove").clicked() {
                        self.removing = Some(i);
                    }
                });
            });
        }
        if let Some(index) = origin {
            self.plan.cities.swap(0, index);
            self.changed(ui.ctx());
        }
    }

    fn share(&mut self, ui: &mut Ui) {
        let t = self.shell.t;
        if let Some(error) = &self.invalid {
            ui.heading("Share");
            ui.colored_label(t.warning, format!("Return to Plan. {error}"));
            return;
        }
        p::header(ui, "Share local times", |ui| {
            if ui
                .add_enabled(self.export.is_none(), Button::new("Save .txt"))
                .clicked()
                && let Some(path) = rfd::FileDialog::new()
                    .add_filter("Text", &["txt"])
                    .set_file_name("meeting-local-times.txt")
                    .save_file()
            {
                let result = Latest::new(ui.ctx());
                let sender = result.clone();
                let text = self.preview.clone();
                thread::spawn(move || {
                    if !path
                        .extension()
                        .is_some_and(|s| s.eq_ignore_ascii_case("txt"))
                    {
                        sender.post(Err(io::Error::new(
                            io::ErrorKind::InvalidInput,
                            "Choose a .txt filename.",
                        )));
                        return;
                    }
                    sender.post(File::create_new(path).and_then(|mut f| {
                        f.write_all(text.as_bytes())?;
                        f.sync_all()
                    }));
                });
                self.export = Some(result);
            }
            if p::primary(ui, t, "Copy").clicked() {
                ui.ctx().copy_text(self.preview.clone());
                self.shell.notice("Copied local times to clipboard.");
            }
        });
        if self.export.is_some() {
            ui.spinner();
        }
        if self.events.iter().any(|e| e.issue.is_some()) {
            ui.colored_label(t.warning, "Unresolved occurrences are marked NOT SCHEDULED. Adjust them in Plan before inviting anyone.");
        }
        p::panel(ui, t, |ui| {
            ui.add(
                Label::new(RichText::new(&self.preview).monospace())
                    .wrap()
                    .selectable(true),
            );
        });
    }

    fn dialogs(&mut self, ctx: &Context) {
        let t = self.shell.t;
        if let Some(i) = self.removing {
            let mut remove = false;
            if p::dialog(ctx, t, "Remove city?", |ui| {
                ui.label(format!(
                    "Remove {} and its working hours from this comparison?",
                    self.plan.cities[i].name
                ));
                ui.horizontal(|ui| {
                    remove = ui.button("Remove city").clicked();
                    ui.button("Cancel").clicked() || remove
                })
                .inner
            }) {
                self.removing = None;
                if remove {
                    self.plan.cities.remove(i);
                    self.changed(ctx);
                }
            }
        }
        let Some(editor) = &mut self.editing else {
            return;
        };
        let mut committed = None;
        let modal = Modal::new("edit-city".into())
            .frame(p::card(t))
            .show(ctx, |ui| {
                ui.set_width(515.);
                ui.label(p::section(if editor.index.is_some() {
                    "Edit city"
                } else {
                    "Add city"
                }));
                ScrollArea::vertical()
                    .id_salt("editor")
                    .max_height(ctx.content_rect().height() - 165.)
                    .show(ui, |ui| {
                        editor.show(ui, t);
                        if !editor.choosing
                            && let Err(error) = editor.result(&self.plan.cities)
                        {
                            ui.colored_label(t.warning, error.to_string());
                        }
                    });
                ui.horizontal(|ui| {
                    if !editor.choosing
                        && let Ok(city) = editor.result(&self.plan.cities)
                        && p::primary(ui, t, "Save city").clicked()
                    {
                        committed = Some((editor.index, city));
                    }
                    ui.button("Cancel").clicked()
                })
                .inner
            });
        if committed.is_some() || modal.inner || modal.should_close() {
            self.editing = None;
        }
        if let Some((index, city)) = committed {
            match index {
                Some(i) => self.plan.cities[i] = city,
                None => self.plan.cities.push(city),
            }
            self.changed(ctx);
        }
    }
}

fn step_date(text: &mut String, delta: i64) {
    if let Ok(date) = NaiveDate::parse_from_str(text.trim(), "%Y-%m-%d")
        && let Some(new) = date.checked_add_signed(TimeDelta::days(delta))
    {
        *text = new.to_string();
    }
}

fn ribbon(ui: &mut Ui, t: Palette, city: &City, utc: DateTime<Utc>, duration: u16) {
    let (r, response) = ui.allocate_exact_size(vec2(ui.available_width(), 14.), Sense::hover());
    if !ui.is_rect_visible(r) {
        return;
    }
    let from = utc - TimeDelta::hours(6);
    let x = |m: f32| r.left() + r.width() * m / 1440.;
    let painter = ui.painter();
    painter.rect_filled(r, 3, t.surface);
    for i in 0..96 {
        if city.on_shift(from + TimeDelta::minutes(i * 15)) {
            let start = x((i * 15) as f32);
            let end = x(((i + 1) * 15) as f32);
            painter.rect_filled(
                Rect::from_x_y_ranges(start..=end, r.y_range()),
                0,
                t.series[2].gamma_multiply(0.45),
            );
        }
    }
    let start = x(360.);
    let right = x(360. + f32::from(duration)).max(start + 2.);
    painter.rect_filled(
        Rect::from_x_y_ranges(start..=right, r.y_range()),
        2,
        t.accent,
    );
    if let Some(pos) = response.hover_pos() {
        let at = from + TimeDelta::minutes(((pos.x - r.left()) * 1440. / r.width()) as i64);
        response.on_hover_text(format!(
            "{} • {}",
            at.with_timezone(&city.zone).format("%a %H:%M %:z"),
            city.hours()
        ));
    }
}

impl eframe::App for Zones {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        self.background();
        if self.export.is_some() && ctx.input(|i| i.viewport().close_requested()) {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            self.shell
                .notice("Saving. Close Zones again after it finishes.");
        }
        if let Some(deadline) = self.save_after {
            if Instant::now() >= deadline {
                self.save();
            } else {
                ctx.request_repaint_after(deadline.saturating_duration_since(Instant::now()));
            }
        }
        self.shell.nav(
            ctx,
            &mut self.page,
            PAGES,
            "Ctrl+N  Add city\nCtrl+R  Find overlap\nCtrl+E  Share",
        );
        let t = self.shell.t;
        if self.read_error.is_none() && self.editing.is_none() && self.removing.is_none() {
            if ctx.input_mut(|i| i.consume_key(Modifiers::CTRL, Key::N)) {
                self.add_city();
            }
            if ctx.input_mut(|i| i.consume_key(Modifiers::CTRL, Key::R)) {
                self.find(ctx);
            }
            if ctx.input_mut(|i| i.consume_key(Modifiers::CTRL, Key::E)) {
                self.page = 2;
            }
        }
        p::body(t).show(ctx, |ui| {
            if let Some(error) = &self.read_error {
                p::empty(
                    ui,
                    t,
                    "\u{e7ba}",
                    "Could not load the planner",
                    &format!(
                        "{error}\nYour file has not been changed. Repair or move {} and restart.",
                        self.shell.dir.join(DATA).display()
                    ),
                );
                return;
            }
            if let Some(error) = &self.write_error {
                ui.colored_label(t.danger, error);
                if ui.button("Retry save").clicked() && self.invalid.is_none() {
                    self.save();
                }
            }
            if self.invalid.is_some() && self.page != 0 {
                ui.colored_label(
                    t.warning,
                    "Changes won’t be saved until the input in Plan is valid.",
                );
            }
            ScrollArea::vertical()
                .id_salt(self.page)
                .auto_shrink([false; 2])
                .show(ui, |ui| match self.page {
                    0 => self.planner(ui),
                    1 => self.cities(ui),
                    _ => self.share(ui),
                });
        });
        self.dialogs(ctx);
        self.shell.finish(ctx);
    }

    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) {
        if self.save_after.is_some() {
            self.save();
        }
    }
}
