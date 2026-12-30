use eframe::egui::*;

pub const UNIT: f32 = 4.;
pub const GAP: f32 = UNIT * 3.;
pub const INSET: f32 = UNIT * 4.;
pub const ROW: f32 = UNIT * 11.;
pub const CONTROL: f32 = UNIT * 9.;
pub const RADIUS: u8 = 8;
pub const CARD: u8 = 14;
pub const CAPTION: f32 = 13.;
pub const BODY: f32 = 15.;
pub const SECTION: f32 = 18.;
pub const HEAD: f32 = 26.;

#[derive(Clone, Copy)]
pub struct Palette {
    pub base: Color32,
    pub panel: Color32,
    pub surface: Color32,
    pub line: Color32,
    pub ink: Color32,
    pub sub: Color32,
    pub accent: Color32,
    pub contrast: Color32,
    pub hover: Color32,
    pub danger: Color32,
    pub warning: Color32,
    pub series: [Color32; 6],
}

fn rgb(c: u32) -> Color32 {
    Color32::from_rgb((c >> 16) as u8, (c >> 8) as u8, c as u8)
}

impl Palette {
    pub fn new(light: bool, _name: &str) -> Self {
        let series = if light {
            [0x006c5b, 0x7248bb, 0x1265b1, 0x994e0d, 0xa82d6d, 0x006d78]
        } else {
            [0x60e6c4, 0xb89fff, 0x6ec7ff, 0xffba6e, 0xff94cf, 0x5ee2db]
        }
        .map(rgb);
        let accent = series[5];
        let [base, panel, surface, line, ink, sub, danger, warning] = if light {
            [
                0xeff3f8, 0xffffff, 0xf4f7fb, 0xdbe2ec, 0x142136, 0x4b6079, 0xb52645, 0x96510a,
            ]
        } else {
            [
                0x090e17, 0x111a28, 0x182436, 0x29394f, 0xf0f5fc, 0xa9bad0, 0xff8295, 0xffbd71,
            ]
        }
        .map(rgb);
        Self {
            base,
            panel,
            surface,
            line,
            ink,
            sub,
            accent,
            contrast: if light { panel } else { base },
            hover: panel.lerp_to_gamma(accent, 0.12),
            danger,
            warning,
            series,
        }
    }

    pub fn apply(self, ctx: &Context, light: bool) {
        ctx.set_theme(if light { Theme::Light } else { Theme::Dark });
        let mut style = Style::default();
        style.spacing.item_spacing = vec2(8., 10.);
        style.spacing.interact_size = vec2(CONTROL, CONTROL);
        style.spacing.button_padding = vec2(12., 6.);
        style.spacing.icon_spacing = 8.;
        style.spacing.combo_width = 160.;
        style.spacing.window_margin = Margin::same(16);
        style.animation_time = 0.1;
        style
            .text_styles
            .insert(TextStyle::Body, FontId::proportional(BODY));
        style.text_styles.insert(TextStyle::Button, bold(BODY));
        style
            .text_styles
            .insert(TextStyle::Small, FontId::proportional(CAPTION));
        style.text_styles.insert(TextStyle::Heading, bold(HEAD));
        style
            .text_styles
            .insert(TextStyle::Monospace, FontId::monospace(14.));
        let mut v = if light {
            Visuals::light()
        } else {
            Visuals::dark()
        };
        v.panel_fill = self.base;
        v.window_fill = self.panel;
        v.extreme_bg_color = self.base;
        v.faint_bg_color = self.surface;
        v.window_stroke = Stroke::new(1_f32, self.line);
        v.window_corner_radius = CARD.into();
        v.hyperlink_color = self.accent;
        v.selection.bg_fill = self.hover;
        v.selection.stroke = Stroke::new(1.5_f32, self.accent);
        v.warn_fg_color = self.warning;
        v.error_fg_color = self.danger;
        v.widgets.noninteractive.bg_stroke.color = self.line;
        v.widgets.noninteractive.fg_stroke.color = self.ink;
        for (w, bg, stroke) in [
            (&mut v.widgets.inactive, self.surface, self.line),
            (&mut v.widgets.hovered, self.hover, self.accent),
            (&mut v.widgets.active, self.hover, self.accent),
            (&mut v.widgets.open, self.hover, self.accent),
        ] {
            w.bg_fill = bg;
            w.weak_bg_fill = bg;
            w.bg_stroke = Stroke::new(1_f32, stroke);
            w.fg_stroke.color = self.ink;
            w.corner_radius = RADIUS.into();
            w.expansion = 0.;
        }
        style.visuals = v;
        ctx.set_style(style);
    }
}

pub fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("Semibold".into()))
}

pub fn fonts(ctx: &Context) {
    let mut defs = FontDefinitions::default();
    let root = std::path::PathBuf::from(
        std::env::var_os("WINDIR").unwrap_or_else(|| "C:\\Windows".into()),
    )
    .join("Fonts");
    let mut body = defs.families[&FontFamily::Proportional].clone();
    for (key, file) in [
        ("UI", "segoeui.ttf"),
        ("Semibold", "seguisb.ttf"),
        ("Glyphs", "SegoeIcons.ttf"),
    ] {
        let data =
            std::fs::read(root.join(file)).or_else(|_| std::fs::read(root.join("segmdl2.ttf")));
        let mut family = body.clone();
        if let Ok(bytes) = data {
            defs.font_data
                .insert(key.into(), FontData::from_owned(bytes).into());
            family.insert(0, key.into());
        }
        if key == "UI" {
            body = family;
            defs.families.insert(FontFamily::Proportional, body.clone());
        } else {
            defs.families.insert(FontFamily::Name(key.into()), family);
        }
    }
    ctx.set_fonts(defs);
}
