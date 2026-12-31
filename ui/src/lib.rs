pub use eframe::{self, egui};
use egui::*;
mod mark;
pub mod native;
mod tokens;
mod worksets;
use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
pub use tokens::*;

/// Single-slot delivery for snapshots. A minimized window never queues stale frames.
pub struct Latest<T> {
    value: Mutex<Option<T>>,
    ctx: Context,
}

impl<T> Latest<T> {
    pub fn new(ctx: &Context) -> Arc<Self> {
        Arc::new(Self {
            value: Mutex::new(None),
            ctx: ctx.clone(),
        })
    }

    pub fn post(&self, value: T) {
        let replaced = self.value.lock().unwrap().replace(value);
        if replaced.is_none() {
            self.ctx.request_repaint();
        }
    }

    pub fn take(&self) -> Option<T> {
        self.value.lock().unwrap().take()
    }
}

pub fn save(path: &Path, bytes: impl AsRef<[u8]>) -> io::Result<()> {
    let tmp = path.with_added_extension("pending");
    fs::write(&tmp, bytes)?;
    fs::rename(tmp, path)
}

pub fn run<A: eframe::App + 'static>(
    name: &'static str,
    init: impl FnOnce(&eframe::CreationContext<'_>, Shell) -> A + 'static,
) {
    let Some(root) = std::env::var_os("LOCALAPPDATA") else {
        return native::message(name, "Local application data is unavailable.");
    };
    let dir = PathBuf::from(root).join(name);
    if let Err(e) = fs::create_dir_all(&dir) {
        return native::message(name, &e.to_string());
    }
    let _lock = {
        let Ok(lock) = fs::File::create(dir.join("session.lock")) else {
            return native::message(name, "Could not open the session lock.");
        };
        if lock.try_lock().is_err() {
            return native::message(name, "Already running. Check your taskbar.");
        }
        lock
    };
    let viewport = ViewportBuilder::default()
        .with_title(format!("Rusty {name}"))
        .with_inner_size([1100., 730.])
        .with_min_inner_size([820., 540.])
        .with_drag_and_drop(true)
        .with_icon(IconData {
            rgba: mark::pixels(name),
            width: 64,
            height: 64,
        });
    let options = eframe::NativeOptions {
        viewport,
        centered: true,
        ..Default::default()
    };
    if let Err(err) = eframe::run_native(
        name,
        options,
        Box::new(move |cc| {
            fonts(&cc.egui_ctx);
            let shell = Shell::new(name, dir, cc);
            Ok(Box::new(init(cc, shell)))
        }),
    ) {
        native::message(name, &format!("Cannot open the window: {err}"));
    }
}

pub struct Shell {
    desk: worksets::Desk,
    pub dir: PathBuf,
    pub t: Palette,
    name: &'static str,
    hwnd: isize,
    compact: bool,
    light: bool,
    toast: Option<(String, Instant)>,
}

impl Shell {
    fn new(name: &'static str, dir: PathBuf, cc: &eframe::CreationContext<'_>) -> Self {
        let prefs = fs::read(dir.join("appearance")).unwrap_or_default();
        let light = prefs.first() == Some(&1);
        let shell = Self {
            desk: worksets::Desk::new(&dir, &cc.egui_ctx),
            t: Palette::new(light, name),
            dir,
            name,
            hwnd: native::window(cc),
            light,
            compact: prefs.get(1) == Some(&1),
            toast: None,
        };
        shell.apply_theme(&cc.egui_ctx);
        shell
    }

    fn apply_theme(&self, ctx: &Context) {
        self.t.apply(ctx, self.light);
        // Windows 10 uses the native theme even when custom DWM colors are unavailable.
        ctx.send_viewport_cmd(ViewportCommand::SetTheme(if self.light {
            SystemTheme::Light
        } else {
            SystemTheme::Dark
        }));
        native::titlebar(self.hwnd, self.t);
    }

    pub fn notice(&mut self, message: impl Into<String>) {
        self.toast = Some((message.into(), Instant::now() + Duration::from_secs(4)));
    }

    pub fn finish(&mut self, ctx: &Context) {
        if let Some((message, until)) = &self.toast {
            let remaining = until.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                self.toast = None;
                return;
            }
            ctx.request_repaint_after(remaining);
            let mut dismiss = false;
            Area::new("notice".into())
                .order(Order::Foreground)
                .anchor(Align2::CENTER_BOTTOM, [0., -20.])
                .show(ctx, |ui| {
                    card(self.t)
                        .stroke(Stroke::new(1_f32, self.t.accent))
                        .show(ui, |ui| {
                            ui.set_max_width((ctx.content_rect().width() - 80.).min(600.));
                            ui.horizontal(|ui| {
                                if ui.small_button("OK").clicked() {
                                    dismiss = true;
                                }
                                ui.add(Label::new(message).wrap());
                            });
                        });
                });
            if dismiss {
                self.toast = None;
            }
        }
    }

    pub fn nav(&mut self, ctx: &Context, page: &mut usize, items: &[(&str, &str)], shortcut: &str) {
        let t = self.t;
        let before = (self.compact, self.light);
        if ctx.input_mut(|i| i.consume_key(Modifiers::CTRL, Key::B)) {
            self.compact = !self.compact;
        }
        let compact = self.compact || ctx.content_rect().width() < 900.;
        let width = if compact { 68. } else { 202. };
        SidePanel::left("navigation")
            .exact_width(width)
            .resizable(false)
            .show_separator_line(false)
            .frame(
                Frame::NONE
                    .fill(t.panel)
                    .inner_margin(Margin::symmetric(12, 16)),
            )
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing.y = UNIT;
                if sidebar_header(ui, t, self.name, self.name, compact) {
                    self.compact = !self.compact;
                }
                ui.add_space(12.);
                let bottom = if compact { 52. } else { 82. };
                ScrollArea::vertical()
                    .id_salt("pages")
                    .max_height((ui.available_height() - bottom).max(60.))
                    .show(ui, |ui| {
                        for (index, &(icon, text)) in items.iter().enumerate() {
                            if nav_row(ui, t, compact, icon, text, index == *page).clicked() {
                                *page = index;
                            }
                        }
                        if !items.is_empty() {
                            self.desk.button(ui, t, compact);
                        }
                    });
                ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
                    let (icon, label) = if self.light {
                        ("\u{e708}", "Dark theme")
                    } else {
                        ("\u{e706}", "Light theme")
                    };
                    if nav_row(ui, t, compact, icon, label, false).clicked() {
                        self.light = !self.light;
                        self.t = Palette::new(self.light, self.name);
                        self.apply_theme(ctx);
                    }
                    if !compact && !shortcut.is_empty() {
                        ui.add_space(GAP);
                        ui.label(small(t, shortcut));
                    }
                });
            });
        self.desk.show(ctx, t, page, items);
        if before != (self.compact, self.light) {
            if let Err(e) = save(
                &self.dir.join("appearance"),
                [self.light as u8, self.compact as u8],
            ) {
                self.notice(format!("Could not save appearance: {e}"));
            }
            ctx.request_repaint();
        }
    }
}

fn logo(ui: &mut Ui, t: Palette, name: &str) -> Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(28.), Sense::hover());
    let (_, lines) = mark::design(name);
    let mut bounds = Rect::NOTHING;
    for &(x, y, u, v) in lines {
        bounds.extend_with(pos2(x as f32, y as f32));
        bounds.extend_with(pos2(u as f32, v as f32));
    }
    let stroke = Stroke::new(2.4_f32, t.accent);
    let scale = (rect.width() - stroke.width) / bounds.width().max(bounds.height()).max(1.);
    let at = |x: i16, y: i16| rect.center() + (pos2(x as f32, y as f32) - bounds.center()) * scale;
    for &(x, y, u, v) in lines {
        ui.painter().line_segment([at(x, y), at(u, v)], stroke);
    }
    response
}

fn sidebar_header(ui: &mut Ui, t: Palette, name: &str, title: &str, compact: bool) -> bool {
    if compact {
        return ui
            .vertical_centered(|ui| {
                ui.spacing_mut().button_padding.x = 8.;
                logo(ui, t, name).on_hover_text(title);
                glyph_button(ui, "\u{e76c}", "Expand sidebar  (Ctrl+B)").clicked()
            })
            .inner;
    }
    ui.horizontal(|ui| {
        ui.spacing_mut().button_padding.x = 8.;
        ui.spacing_mut().item_spacing.x = 7.;
        ui.add_space(8.);
        logo(ui, t, name).on_hover_text(title);
        let width = (ui.available_width() - CONTROL - ui.spacing().item_spacing.x).max(1.);
        let natural = ui
            .painter()
            .layout_no_wrap(title.to_owned(), bold(25.), t.accent)
            .size()
            .x;
        let size = (25. * width / natural.max(1.)).clamp(16., 25.).floor();
        ui.allocate_ui(vec2(width, CONTROL), |ui| {
            ui.set_min_width(width);
            ui.add(Label::new(RichText::new(title).font(bold(size)).color(t.accent)).truncate())
                .on_hover_text(title);
        });
        glyph_button(ui, "\u{e76b}", "Collapse sidebar  (Ctrl+B)").clicked()
    })
    .inner
}

fn nav_row(
    ui: &mut Ui,
    t: Palette,
    compact: bool,
    icon: &str,
    label: &str,
    active: bool,
) -> Response {
    let (r, response) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::click());
    response.widget_info(|| {
        WidgetInfo::selected(WidgetType::SelectableLabel, ui.is_enabled(), active, label)
    });
    let color = if active { t.accent } else { t.ink };
    let p = ui.painter();
    if active || response.hovered() || response.has_focus() {
        p.rect_filled(r, RADIUS, if active { t.hover } else { t.surface });
    }
    if response.has_focus() {
        p.rect_stroke(r, RADIUS, Stroke::new(1_f32, t.accent), StrokeKind::Inside);
    }
    p.text(
        pos2(r.left() + 22., r.center().y),
        Align2::CENTER_CENTER,
        icon,
        symbol(17.),
        color,
    );
    if !compact {
        p.text(
            pos2(r.left() + 43., r.center().y),
            Align2::LEFT_CENTER,
            label,
            bold(BODY),
            color,
        );
    }
    response
        .on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text(label)
}

pub fn symbol(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("Glyphs".into()))
}
pub fn glyph_button(ui: &mut Ui, icon: &str, label: &str) -> Response {
    ui.add_sized(
        [CONTROL, CONTROL],
        Button::new(RichText::new(icon).font(symbol(16.))),
    )
    .on_hover_text(label)
}
pub fn body(t: Palette) -> CentralPanel {
    CentralPanel::default().frame(Frame::NONE.fill(t.base).inner_margin(Margin::same(20)))
}
pub fn card(t: Palette) -> Frame {
    Frame::NONE
        .fill(t.panel)
        .stroke(Stroke::new(1_f32, t.line))
        .inner_margin(Margin::same(INSET as i8))
        .corner_radius(CARD)
}
pub fn panel<R>(ui: &mut Ui, t: Palette, inner: impl FnOnce(&mut Ui) -> R) -> R {
    card(t)
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            inner(ui)
        })
        .inner
}
pub fn small(t: Palette, text: impl Into<String>) -> RichText {
    RichText::new(text).size(CAPTION).color(t.sub)
}
pub fn section(text: impl Into<String>) -> RichText {
    RichText::new(text).font(bold(SECTION))
}
pub fn header(ui: &mut Ui, title: &str, actions: impl FnOnce(&mut Ui)) {
    ui.horizontal(|ui| {
        ui.heading(title);
        ui.with_layout(Layout::right_to_left(Align::Center), actions);
    });
    ui.add_space(4.);
}
pub fn primary(ui: &mut Ui, t: Palette, text: &str) -> Response {
    ui.add(
        Button::new(RichText::new(text).font(bold(BODY)).color(t.contrast))
            .fill(t.accent)
            .stroke(Stroke::NONE),
    )
}
pub fn badge(ui: &mut Ui, t: Palette, text: &str) {
    Frame::NONE
        .fill(t.hover)
        .corner_radius(6)
        .inner_margin(Margin::symmetric(9, 4))
        .show(ui, |ui| {
            ui.label(RichText::new(text).color(t.accent).font(bold(CAPTION)));
        });
}
pub fn meter(ui: &mut Ui, t: Palette, fraction: f32, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), UNIT * 2.), Sense::hover());
    let draw = ui.painter();
    draw.rect_filled(rect, 4, t.line);
    if fraction > 0. {
        let mut fill = rect;
        fill.max.x = rect.left() + rect.width() * fraction.min(1.);
        draw.rect_filled(fill, 4, color);
    }
}

pub fn row(
    ui: &mut Ui,
    t: Palette,
    cells: &[(&str, f32, Align)],
    header: bool,
    selected: bool,
) -> Response {
    let (rect, r) = ui.allocate_exact_size(
        vec2(ui.available_width(), if header { CONTROL } else { ROW }),
        if header {
            Sense::hover()
        } else {
            Sense::click()
        },
    );
    let bg = if selected {
        t.hover
    } else if header || r.hovered() || r.has_focus() {
        t.surface
    } else {
        t.panel
    };
    ui.painter().rect_filled(rect, RADIUS, bg);
    let mut x = rect.left();
    for (i, &(value, part, align)) in cells.iter().enumerate() {
        let width = rect.width() * part;
        let bounds = Rect::from_min_size(pos2(x, rect.top()), vec2(width, rect.height()))
            .shrink2(vec2(GAP, 0.));
        text(
            ui,
            bounds,
            value,
            if header {
                bold(CAPTION)
            } else if i == 0 {
                bold(BODY)
            } else {
                FontId::proportional(BODY)
            },
            if header {
                t.sub
            } else if selected && i == 0 {
                t.accent
            } else {
                t.ink
            },
            align,
        );
        x += width;
    }
    r.widget_info(|| {
        WidgetInfo::selected(
            WidgetType::SelectableLabel,
            ui.is_enabled(),
            selected,
            cells.iter().map(|c| c.0).collect::<Vec<_>>().join(", "),
        )
    });
    r
}
pub fn search(ui: &mut Ui, value: &mut String, hint: &str, width: f32) -> Response {
    let r = ui.add(
        TextEdit::singleline(value)
            .hint_text(hint)
            .desired_width(width.max(64.))
            .margin(Margin::symmetric(10, 8))
            .min_size(vec2(0., CONTROL)),
    );
    if ui.input_mut(|i| i.consume_key(Modifiers::CTRL, Key::F)) {
        r.request_focus();
    }
    if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Escape)) {
        value.clear();
    }
    r
}

/// Reuse the normalization buffer across file names, lines and table cells.
pub struct TextFilter {
    query: String,
    scratch: String,
}

impl TextFilter {
    pub fn new(query: &str) -> Self {
        Self {
            query: query.to_lowercase(),
            scratch: String::new(),
        }
    }

    pub fn matches(&mut self, text: &str) -> bool {
        if self.query.is_empty() {
            return true;
        }
        if !text.is_ascii() {
            return text.to_lowercase().contains(&self.query);
        }
        if text.len() < self.query.len() {
            return false;
        }
        self.scratch.clear();
        self.scratch.push_str(text);
        self.scratch.make_ascii_lowercase();
        self.scratch.contains(&self.query)
    }
}

pub fn filter_bar(
    ui: &mut Ui,
    t: Palette,
    value: &mut String,
    hint: &str,
    count: &str,
) -> Response {
    ui.horizontal(|ui| {
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            badge(ui, t, count);
            if glyph_button(ui, "\u{e711}", "Clear filter").clicked() {
                value.clear();
            }
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                search(ui, value, hint, ui.available_width() - 20.)
            })
            .inner
        })
        .inner
    })
    .inner
}

pub fn dialog(
    ctx: &Context,
    t: Palette,
    title: &str,
    content: impl FnOnce(&mut Ui) -> bool,
) -> bool {
    let modal = Modal::new("dialog".into()).frame(card(t)).show(ctx, |ui| {
        ui.set_width(440.);
        ui.label(section(title));
        content(ui)
    });
    modal.inner || modal.should_close()
}
pub fn empty(ui: &mut Ui, t: Palette, icon: &str, title: &str, text: &str) {
    panel(ui, t, |ui| {
        ui.vertical_centered(|ui| {
            ui.add_space(INSET);
            ui.label(RichText::new(icon).font(symbol(32.)).color(t.accent));
            ui.label(section(title));
            ui.add(Label::new(small(t, text)).wrap());
            ui.add_space(INSET);
        })
    });
}

pub fn property(ui: &mut Ui, t: Palette, name: &str, value: &str) {
    ui.horizontal(|ui| {
        let w = ui.available_width();
        ui.add_sized(
            [w * 0.32, 24.],
            Label::new(small(t, name)).halign(Align::Min).truncate(),
        );
        ui.add(Label::new(RichText::new(value).font(bold(BODY))).truncate())
            .on_hover_text(value);
    });
}

pub fn text(ui: &Ui, rect: Rect, value: &str, font: FontId, color: Color32, align: Align) {
    if value.is_empty() || !ui.is_rect_visible(rect) {
        return;
    }
    let mut job = text::LayoutJob::simple_singleline(value.to_owned(), font, color);
    job.wrap.max_width = rect.width().max(1.);
    job.wrap.max_rows = 1;
    job.wrap.break_anywhere = true;
    let galley = ui.painter().layout_job(job);
    let at = Align2([align, Align::Center])
        .align_size_within_rect(galley.size(), rect)
        .min;
    ui.painter().with_clip_rect(rect).galley(at, galley, color);
}

pub fn item(ui: &mut Ui, t: Palette, title: &str, detail: &str, selected: bool) -> Response {
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 62.), Sense::click());
    r.widget_info(|| {
        WidgetInfo::selected(
            WidgetType::SelectableLabel,
            ui.is_enabled(),
            selected,
            title,
        )
    });
    if !ui.is_rect_visible(rect) {
        return r;
    }
    let bg = if selected {
        t.hover
    } else if r.hovered() || r.has_focus() {
        t.surface
    } else {
        t.panel
    };
    ui.painter().rect_filled(rect, RADIUS, bg);
    if selected {
        ui.painter().rect_filled(
            Rect::from_min_size(rect.min + vec2(0., 10.), vec2(3., 42.)),
            2,
            t.accent,
        );
    }
    let line = |y| {
        Rect::from_min_size(
            rect.min + vec2(12., y),
            vec2((rect.width() - 24.).max(1.), 22.),
        )
    };
    text(
        ui,
        line(8.),
        title,
        bold(BODY),
        if selected { t.accent } else { t.ink },
        Align::Min,
    );
    text(
        ui,
        line(32.),
        detail,
        FontId::proportional(CAPTION),
        t.sub,
        Align::Min,
    );
    r.on_hover_cursor(CursorIcon::PointingHand)
}

pub fn bytes(n: u64) -> String {
    let mut v = n as f64;
    for unit in ["B", "KiB", "MiB", "GiB", "TiB", "PiB"] {
        if v < 1024. || unit == "PiB" {
            return if unit == "B" {
                format!("{n} B")
            } else {
                format!("{v:.1} {unit}")
            };
        }
        v /= 1024.;
    }
    unreachable!()
}

pub fn dropped(ctx: &Context) -> Vec<PathBuf> {
    worksets::receive(
        ctx,
        ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .filter_map(|f| f.path.clone())
                .collect()
        }),
    )
}
