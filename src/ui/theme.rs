//! Visual theme: colors (light / dark), fonts and egui style setup.

use eframe::egui::{self, Color32, FontFamily, FontId, Stroke, TextStyle};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

// ---------------------------------------------------------------------
// Light / dark palette
// ---------------------------------------------------------------------

static DARK: AtomicBool = AtomicBool::new(false);

/// User preference for the colour scheme. `System` follows the operating system at runtime.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ThemeMode {
    System,
    Light,
    Dark,
}

impl ThemeMode {
    pub fn label(self) -> &'static str {
        match self {
            ThemeMode::System => "System",
            ThemeMode::Light => "Light",
            ThemeMode::Dark => "Dark",
        }
    }
    /// Spelling used in the settings file and on the command line.
    pub fn arg(self) -> &'static str {
        match self {
            ThemeMode::System => "system",
            ThemeMode::Light => "light",
            ThemeMode::Dark => "dark",
        }
    }
    pub fn from_arg(s: &str) -> Option<ThemeMode> {
        match s.to_ascii_lowercase().as_str() {
            "system" | "auto" | "default" => Some(ThemeMode::System),
            "light" => Some(ThemeMode::Light),
            "dark" => Some(ThemeMode::Dark),
            _ => None,
        }
    }
}

/// True when the dark palette is active.
pub fn is_dark() -> bool {
    DARK.load(Ordering::Relaxed)
}

static COLOR_BLIND: AtomicBool = AtomicBool::new(false);

/// True when the colour-blind-friendly palette is active.
pub fn is_color_blind() -> bool {
    COLOR_BLIND.load(Ordering::Relaxed)
}

/// Switch the colour-blind-friendly palette on or off (colour-blind mode).
pub fn set_color_blind(on: bool) {
    COLOR_BLIND.store(on, Ordering::Relaxed);
}

/// Target hues (degrees) of the Okabe–Ito colour-blind-safe palette used for status colours and
/// feature colours in colour-blind mode: vermillion, orange, yellow, bluish green, blue and
/// reddish purple. The colour's own saturation and lightness are kept, so pale feature fills stay
/// pale and text contrast is unchanged.
const CB_HUES: [f32; 6] = [26.5, 41.5, 56.0, 136.3, 201.5, 326.7];

/// Map a colour to the colour-blind-safe palette: its hue is replaced by the closest Okabe–Ito
/// hue family (reds → vermillion, oranges → orange, yellows/ambers → yellow, greens → bluish
/// green, blues → blue, purples/magentas → reddish purple) while saturation, lightness and alpha
/// stay as they were. Greys and near-black/near-white colours are returned unchanged.
pub fn color_blind_map(c: Color32) -> Color32 {
    let (h, s, l) = rgb_to_hsl(c.r(), c.g(), c.b());
    if s < 0.12 || l <= 0.04 || l >= 0.97 {
        return c;
    }
    let target = if h < 15.0 || h >= 345.0 {
        CB_HUES[0]
    } else if h < 34.0 {
        CB_HUES[1]
    } else if h < 70.0 {
        CB_HUES[2]
    } else if h < 170.0 {
        CB_HUES[3]
    } else if h < 250.0 {
        CB_HUES[4]
    } else {
        CB_HUES[5]
    };
    let (r, g, b) = hsl_to_rgb(target, s, l);
    Color32::from_rgba_unmultiplied(r, g, b, c.a())
}

/// Applies colour-blind mode to a colour (the colour itself when the mode is off).
pub fn cb(c: Color32) -> Color32 {
    if is_color_blind() {
        color_blind_map(c)
    } else {
        c
    }
}

const fn rgb(r: u8, g: u8, b: u8) -> Color32 {
    Color32::from_rgb(r, g, b)
}

fn pick(light: Color32, dark: Color32) -> Color32 {
    if is_dark() {
        dark
    } else {
        light
    }
}

pub fn BG_APP() -> Color32 {
    pick(rgb(0xee, 0xf1, 0xf5), rgb(0x13, 0x18, 0x1f))
}
pub fn BG_PANEL() -> Color32 {
    pick(rgb(0xff, 0xff, 0xff), rgb(0x1b, 0x22, 0x2b))
}
pub fn BG_SOFT() -> Color32 {
    pick(rgb(0xf6, 0xf8, 0xfa), rgb(0x22, 0x2a, 0x34))
}
pub fn BG_TOOLBAR() -> Color32 {
    pick(rgb(0xf7, 0xf9, 0xfb), rgb(0x1d, 0x24, 0x2d))
}
pub fn BG_TABS() -> Color32 {
    pick(rgb(0xe4, 0xe9, 0xef), rgb(0x10, 0x14, 0x1a))
}
pub fn BORDER() -> Color32 {
    pick(rgb(0xd3, 0xd9, 0xe1), rgb(0x35, 0x41, 0x4e))
}
pub fn BORDER_SOFT() -> Color32 {
    pick(rgb(0xe5, 0xe9, 0xee), rgb(0x2b, 0x35, 0x41))
}
pub fn TEXT() -> Color32 {
    pick(rgb(0x1f, 0x29, 0x33), rgb(0xe6, 0xeb, 0xf1))
}
pub fn TEXT_MUTED() -> Color32 {
    pick(rgb(0x5f, 0x6b, 0x7a), rgb(0xa9, 0xb4, 0xc1))
}
pub fn TEXT_FAINT() -> Color32 {
    pick(rgb(0x8d, 0x98, 0xa6), rgb(0x80, 0x8c, 0x9b))
}
pub fn ACCENT() -> Color32 {
    cb(pick(rgb(0x1d, 0x6f, 0xd2), rgb(0x4d, 0x9b, 0xff)))
}
pub fn ACCENT_DARK() -> Color32 {
    cb(pick(rgb(0x15, 0x55, 0xa5), rgb(0x8c, 0xbe, 0xff)))
}
pub fn ACCENT_SOFT() -> Color32 {
    cb(pick(rgb(0xdd, 0xea, 0xfc), rgb(0x1f, 0x3a, 0x5c)))
}
pub fn ACCENT_SOFT2() -> Color32 {
    cb(pick(rgb(0xed, 0xf4, 0xfd), rgb(0x1a, 0x2b, 0x40)))
}
pub fn SEL_BG() -> Color32 {
    cb(pick(rgb(0x2d, 0x74, 0xd4), rgb(0x2d, 0x74, 0xd4)))
}
pub fn GREEN() -> Color32 {
    cb(pick(rgb(0x2b, 0x8f, 0x54), rgb(0x4f, 0xc5, 0x82)))
}
pub fn GREEN_SOFT() -> Color32 {
    cb(pick(rgb(0xd8, 0xf2, 0xdf), rgb(0x18, 0x38, 0x27)))
}
pub fn GREEN_BORDER() -> Color32 {
    cb(pick(rgb(0x8f, 0xd3, 0xa4), rgb(0x2f, 0x6e, 0x49)))
}
pub fn AMBER() -> Color32 {
    cb(pick(rgb(0xb5, 0x76, 0x00), rgb(0xe3, 0xa9, 0x3c)))
}
pub fn AMBER_SOFT() -> Color32 {
    cb(pick(rgb(0xfd, 0xf2, 0x9e), rgb(0x3e, 0x32, 0x14)))
}
pub fn AMBER_BORDER() -> Color32 {
    cb(pick(rgb(0xe2, 0xc9, 0x4c), rgb(0x6f, 0x5a, 0x22)))
}
pub fn RED() -> Color32 {
    cb(pick(rgb(0xc7, 0x39, 0x39), rgb(0xf2, 0x6d, 0x6d)))
}
pub fn RED_SOFT() -> Color32 {
    cb(pick(rgb(0xfb, 0xe1, 0xe1), rgb(0x45, 0x20, 0x20)))
}
pub fn PURPLE() -> Color32 {
    cb(pick(rgb(0x8a, 0x2b, 0xe0), rgb(0xb2, 0x88, 0xf7)))
}
pub fn CANVAS_BG() -> Color32 {
    pick(rgb(0xfc, 0xfd, 0xfe), rgb(0x15, 0x1a, 0x21))
}
pub fn CANVAS_GRID() -> Color32 {
    pick(rgb(0xc9, 0xd1, 0xdb), rgb(0x30, 0x3a, 0x46))
}
pub fn BACKBONE() -> Color32 {
    pick(rgb(0x2b, 0x33, 0x3d), rgb(0xc3, 0xcc, 0xd7))
}

/// Text colour drawn on top of a purple primer band.
pub fn on_purple() -> Color32 {
    pick(Color32::WHITE, rgb(0x1e, 0x10, 0x38))
}

fn rgb_to_hsl(r: u8, g: u8, b: u8) -> (f32, f32, f32) {
    let r = r as f32 / 255.0;
    let g = g as f32 / 255.0;
    let b = b as f32 / 255.0;
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let l = (max + min) * 0.5;
    let d = max - min;
    if d < 1e-6 {
        return (0.0, 0.0, l);
    }
    let s = if l > 0.5 { d / (2.0 - max - min) } else { d / (max + min) };
    let h = if max == r {
        ((g - b) / d).rem_euclid(6.0)
    } else if max == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    ((h * 60.0).rem_euclid(360.0), s, l)
}

fn hsl_to_rgb(h: f32, s: f32, l: f32) -> (u8, u8, u8) {
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let hp = h.rem_euclid(360.0) / 60.0;
    let x = c * (1.0 - ((hp % 2.0) - 1.0).abs());
    let (r1, g1, b1) = match hp as i32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = l - c * 0.5;
    let to = |v: f32| -> u8 { ((v + m) * 255.0).round().clamp(0.0, 255.0) as u8 };
    (to(r1), to(g1), to(b1))
}

/// Adapts a colour literal that was written for the light theme to the dark theme: light surfaces
/// become dark surfaces and dark inks become light inks, keeping the hue (and a little of the tint).
fn adapt_dark(r: u8, g: u8, b: u8) -> Color32 {
    let (mut h, s, l) = rgb_to_hsl(r, g, b);
    let neutral = s < 0.04;
    if neutral {
        h = 213.0;
    }
    let (nl, ns) = if l >= 0.72 {
        // surface / pastel tint
        let t = ((l - 0.72) / 0.28).clamp(0.0, 1.0);
        let nl = 0.31 - 0.18 * t;
        let ns = if neutral { 0.16 } else { (s * (0.88 - 0.30 * t)).min(0.55) };
        (nl, ns)
    } else if l <= 0.46 {
        // ink / dark accent
        let t = (l / 0.46).clamp(0.0, 1.0);
        let nl = 0.92 - 0.20 * t;
        let ns = if neutral { 0.12 } else { (s * 0.92).min(1.0) };
        (nl, ns)
    } else {
        // mid-tone accent or filled band
        let t = ((l - 0.46) / 0.26).clamp(0.0, 1.0);
        (0.60 + 0.14 * t, (s * 0.95).min(1.0))
    };
    let (r2, g2, b2) = hsl_to_rgb(h, ns.clamp(0.0, 1.0), nl);
    Color32::from_rgb(r2, g2, b2)
}

/// Colour literal written for the light theme; returned unchanged in light mode and adapted in dark mode.
pub fn lit(r: u8, g: u8, b: u8) -> Color32 {
    if is_dark() {
        adapt_dark(r, g, b)
    } else {
        Color32::from_rgb(r, g, b)
    }
}

/// Colour literal used exactly as given in both themes (for example dark tooltips with white text).
pub fn fixed(r: u8, g: u8, b: u8) -> Color32 {
    Color32::from_rgb(r, g, b)
}

/// Translucent colour literal adapted like [`lit`].
pub fn lit_a(r: u8, g: u8, b: u8, a: u8) -> Color32 {
    if is_dark() {
        let c = adapt_dark(r, g, b);
        Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), a)
    } else {
        Color32::from_rgba_unmultiplied(r, g, b, a)
    }
}

/// Translucent colour literal kept as-is in both themes.
pub fn fixed_a(r: u8, g: u8, b: u8, a: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(r, g, b, a)
}

/// Switch the colour scheme: updates the global flag and the egui visuals of every style.
pub fn apply(ctx: &egui::Context, dark: bool) {
    DARK.store(dark, Ordering::Relaxed);
    let v = visuals();
    ctx.all_styles_mut(|style| {
        style.visuals = v.clone();
    });
}

/// Set only the global light/dark flag behind [`lit`], [`TEXT`], [`CANVAS_BG`] and friends.
/// Used by the offscreen map image renderer, which draws into its own egui context and always
/// wants the light palette; `apply` additionally restyles a context.
pub fn set_dark(dark: bool) {
    DARK.store(dark, Ordering::Relaxed);
}

pub fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("bold".into()))
}
pub fn italic(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("italic".into()))
}
pub fn mono(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("mono".into()))
}
pub fn mono_bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("mono_bold".into()))
}

fn family(name: &str) -> FontFamily {
    FontFamily::Name(name.into())
}

/// The application fonts: Lato and DejaVu with the CJK fallback, plus the bold, italic, mono
/// and mono-bold families. Used by `install` and by the offscreen map image renderer.
pub fn fonts() -> egui::FontDefinitions {
    let mut fonts = egui::FontDefinitions::default();
    fonts.font_data.insert(
        "lato".into(),
        Arc::new(egui::FontData::from_static(include_bytes!("../../assets/fonts/Lato-Regular.ttf"))),
    );
    fonts.font_data.insert(
        "lato_bold".into(),
        Arc::new(egui::FontData::from_static(include_bytes!("../../assets/fonts/Lato-Bold.ttf"))),
    );
    fonts.font_data.insert(
        "lato_italic".into(),
        Arc::new(egui::FontData::from_static(include_bytes!("../../assets/fonts/Lato-Italic.ttf"))),
    );
    fonts.font_data.insert(
        "dejavu".into(),
        Arc::new(egui::FontData::from_static(include_bytes!("../../assets/fonts/DejaVuSans.ttf"))),
    );
    fonts.font_data.insert(
        "dejavu_bold".into(),
        Arc::new(egui::FontData::from_static(include_bytes!("../../assets/fonts/DejaVuSans-Bold.ttf"))),
    );
    fonts.font_data.insert(
        "dejavu_mono".into(),
        Arc::new(egui::FontData::from_static(include_bytes!("../../assets/fonts/DejaVuSansMono.ttf"))),
    );
    fonts.font_data.insert(
        "dejavu_mono_bold".into(),
        Arc::new(egui::FontData::from_static(include_bytes!("../../assets/fonts/DejaVuSansMono-Bold.ttf"))),
    );
    // CJK fallback (full Droid Sans Fallback, Apache-2.0, ~28k characters): covers the Japanese
    // and Simplified Chinese interface as well as Chinese/Japanese text inside documents, file
    // names and notes; Latin glyphs still come from Lato / DejaVu first.
    fonts.font_data.insert(
        "cjk".into(),
        Arc::new(egui::FontData::from_static(include_bytes!("../../assets/fonts/DroidSansFallback.ttf"))),
    );
    // Proportional: Lato first, DejaVu as fallback (Greek letters, symbols)
    let prop = fonts.families.entry(FontFamily::Proportional).or_default();
    prop.insert(0, "dejavu".into());
    prop.insert(0, "lato".into());
    prop.push("cjk".into());
    let mon = fonts.families.entry(FontFamily::Monospace).or_default();
    mon.insert(0, "dejavu".into());
    mon.insert(0, "dejavu_mono".into());
    mon.push("cjk".into());
    fonts.families.insert(family("bold"), vec!["lato_bold".into(), "dejavu_bold".into(), "dejavu".into(), "lato".into(), "cjk".into()]);
    fonts.families.insert(family("italic"), vec!["lato_italic".into(), "lato".into(), "dejavu".into(), "cjk".into()]);
    fonts.families.insert(family("mono"), vec!["dejavu_mono".into(), "dejavu".into(), "cjk".into()]);
    fonts.families.insert(family("mono_bold"), vec!["dejavu_mono_bold".into(), "dejavu_mono".into(), "dejavu".into(), "cjk".into()]);
    fonts
}

pub fn install(cc: &eframe::CreationContext) {
    let ctx = &cc.egui_ctx;
    // The application manages light/dark itself through `apply` (so that the System setting can be
    // resolved at runtime); egui's own theme is pinned to Light so it never fights the palette.
    ctx.set_theme(egui::Theme::Light);
    ctx.set_fonts(fonts());

    ctx.all_styles_mut(|style| {
        style.text_styles = [
            (TextStyle::Small, FontId::new(10.5, FontFamily::Proportional)),
            (TextStyle::Body, FontId::new(13.0, FontFamily::Proportional)),
            (TextStyle::Button, FontId::new(13.0, FontFamily::Proportional)),
            (TextStyle::Heading, bold(16.0)),
            (TextStyle::Monospace, FontId::new(12.5, family("mono"))),
        ]
        .into();
        style.spacing.item_spacing = egui::vec2(7.0, 5.0);
        style.spacing.button_padding = egui::vec2(9.0, 4.0);
        style.spacing.window_margin = egui::Margin::same(0);
        style.spacing.menu_margin = egui::Margin::same(6);
        style.spacing.interact_size.y = 24.0;
        style.visuals = visuals();
    });
}

fn visuals() -> egui::Visuals {
    let dark = is_dark();
    let mut v = if dark { egui::Visuals::dark() } else { egui::Visuals::light() };
    v.panel_fill = BG_APP();
    v.window_fill = BG_PANEL();
    v.extreme_bg_color = pick(Color32::WHITE, rgb(0x12, 0x17, 0x1d));
    v.faint_bg_color = BG_SOFT();
    v.code_bg_color = BG_SOFT();
    v.override_text_color = Some(TEXT());
    v.window_stroke = Stroke::new(1.0, BORDER());
    v.window_corner_radius = egui::CornerRadius::same(10);
    v.menu_corner_radius = egui::CornerRadius::same(6);
    v.selection.bg_fill = ACCENT_SOFT();
    v.selection.stroke = Stroke::new(1.0, ACCENT());
    v.hyperlink_color = ACCENT();
    v.window_shadow = egui::epaint::Shadow {
        offset: [0, 6],
        blur: 24,
        spread: 0,
        color: Color32::from_black_alpha(if dark { 90 } else { 46 }),
    };
    v.popup_shadow = egui::epaint::Shadow {
        offset: [0, 3],
        blur: 12,
        spread: 0,
        color: Color32::from_black_alpha(if dark { 80 } else { 36 }),
    };
    let r = egui::CornerRadius::same(5);
    v.widgets.noninteractive.bg_fill = BG_PANEL();
    v.widgets.noninteractive.weak_bg_fill = BG_SOFT();
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, BORDER());
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0, TEXT());
    v.widgets.noninteractive.corner_radius = r;
    v.widgets.inactive.bg_fill = lit(0xec, 0xf0, 0xf4);
    v.widgets.inactive.weak_bg_fill = lit(0xec, 0xf0, 0xf4);
    v.widgets.inactive.bg_stroke = Stroke::new(1.0, BORDER());
    v.widgets.inactive.fg_stroke = Stroke::new(1.0, TEXT());
    v.widgets.inactive.corner_radius = r;
    v.widgets.hovered.bg_fill = ACCENT_SOFT();
    v.widgets.hovered.weak_bg_fill = ACCENT_SOFT();
    v.widgets.hovered.bg_stroke = Stroke::new(1.0, lit(0x8f, 0xb8, 0xe8));
    v.widgets.hovered.fg_stroke = Stroke::new(1.0, TEXT());
    v.widgets.hovered.corner_radius = r;
    v.widgets.active.bg_fill = ACCENT_SOFT2();
    v.widgets.active.weak_bg_fill = ACCENT_SOFT2();
    v.widgets.active.bg_stroke = Stroke::new(1.0, ACCENT());
    v.widgets.active.fg_stroke = Stroke::new(1.0, TEXT());
    v.widgets.active.corner_radius = r;
    v.widgets.open.bg_fill = ACCENT_SOFT();
    v.widgets.open.weak_bg_fill = ACCENT_SOFT();
    v.widgets.open.bg_stroke = Stroke::new(1.0, lit(0x8f, 0xb8, 0xe8));
    v.widgets.open.fg_stroke = Stroke::new(1.0, TEXT());
    v.widgets.open.corner_radius = r;
    v
}

// ---------- small shared widgets ----------

/// A primary (blue) button.
pub fn primary_button(ui: &mut egui::Ui, text: &str) -> egui::Response {
    let btn = egui::Button::new(egui::RichText::new(text).color(Color32::WHITE).font(bold(12.5)))
        .fill(ACCENT())
        .stroke(Stroke::new(1.0, ACCENT_DARK()))
        .corner_radius(5);
    ui.add(btn)
}

/// A soft (secondary) button.
pub fn soft_button(ui: &mut egui::Ui, text: &str) -> egui::Response {
    let btn = egui::Button::new(egui::RichText::new(text).color(TEXT()))
        .fill(lit(0xf3, 0xf5, 0xf8))
        .stroke(Stroke::new(1.0, BORDER()))
        .corner_radius(5);
    ui.add(btn)
}

/// A right-aligned row of widgets that hugs its content (footer buttons, badges, hints).
///
/// [`egui::Ui::with_layout`] with `Layout::right_to_left(Align::Center)` hands the row all the
/// height left in its parent. Inside a scroll area that is the height of the viewport, so the row
/// stretches to the bottom and a short dialog ends up filling the screen. Like
/// [`egui::Ui::horizontal`], this gives the row one row's height instead.
pub fn right_row<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> egui::InnerResponse<R> {
    row(ui, egui::Layout::right_to_left(egui::Align::Center), add)
}

/// The left-aligned twin of [`right_row`].
pub fn left_row<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> egui::InnerResponse<R> {
    row(ui, egui::Layout::left_to_right(egui::Align::Center), add)
}

fn row<R>(ui: &mut egui::Ui, layout: egui::Layout, add: impl FnOnce(&mut egui::Ui) -> R) -> egui::InnerResponse<R> {
    let size = egui::vec2(ui.available_width(), ui.spacing().interact_size.y);
    ui.allocate_ui_with_layout(size, layout, add)
}

/// Small colored pill/badge.
pub fn badge(ui: &mut egui::Ui, text: &str, bg: Color32, fg: Color32) {
    let galley = ui.painter().layout_no_wrap(text.to_string(), bold(10.5), fg);
    let pad = egui::vec2(6.0, 2.0);
    let (rect, _) = ui.allocate_exact_size(galley.size() + pad * 2.0, egui::Sense::hover());
    ui.painter().rect_filled(rect, 4.0, bg);
    ui.painter().galley(rect.min + pad, galley, fg);
}

/// Section header with small caps look.
pub fn section_title(ui: &mut egui::Ui, text: &str) {
    ui.label(egui::RichText::new(text.to_uppercase()).font(bold(10.5)).color(TEXT_FAINT()));
}

/// Horizontal separator line.
pub fn hline(ui: &mut egui::Ui, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 1.0), egui::Sense::hover());
    ui.painter().line_segment([rect.left_center(), rect.right_center()], Stroke::new(1.0, color));
}

/// A rounded card frame.
pub fn card() -> egui::Frame {
    egui::Frame::NONE
        .fill(BG_PANEL())
        .stroke(Stroke::new(1.0, BORDER()))
        .corner_radius(8)
        .inner_margin(egui::Margin::same(10))
}

/// Light text edit with rounded styling.
pub fn text_edit(ui: &mut egui::Ui, value: &mut String, hint: &str, width: f32) -> egui::Response {
    let te = egui::TextEdit::singleline(value)
        .hint_text(egui::RichText::new(hint).color(TEXT_FAINT()))
        .desired_width(width)
        .font(FontId::new(12.5, FontFamily::Proportional))
        .margin(egui::Margin::symmetric(7, 4));
    ui.add(te)
}

/// Four-sided margin helper (left, right, top, bottom).
pub fn margin(left: i8, right: i8, top: i8, bottom: i8) -> egui::Margin {
    egui::Margin { left, right, top, bottom }
}

/// Monospace single-line text edit (used for primer sequences and enzymes).
pub fn text_edit_mono(ui: &mut egui::Ui, value: &mut String, hint: &str, width: f32) -> egui::Response {
    let te = egui::TextEdit::singleline(value)
        .hint_text(egui::RichText::new(hint).color(TEXT_FAINT()))
        .desired_width(width)
        .font(mono(12.0))
        .margin(egui::Margin::symmetric(7, 4));
    ui.add(te)
}

// ---------- right-click context menu helpers ----------

/// A compact menu entry for context menus. Closes the menu and returns true when clicked.
pub fn menu_item(ui: &mut egui::Ui, label: &str) -> bool {
    if ui.add(egui::Button::new(egui::RichText::new(label).size(12.0))).clicked() {
        ui.close_menu();
        true
    } else {
        false
    }
}

/// A menu entry that can be disabled.
pub fn menu_item_enabled(ui: &mut egui::Ui, label: &str, enabled: bool) -> bool {
    if ui.add_enabled(enabled, egui::Button::new(egui::RichText::new(label).size(12.0))).clicked() {
        ui.close_menu();
        true
    } else {
        false
    }
}

/// A checkable/toggle entry for context menus. The menu stays open so several options can be flipped.
pub fn menu_toggle(ui: &mut egui::Ui, label: &str, value: &mut bool) -> bool {
    let resp = ui.add(egui::Button::new(egui::RichText::new(label).size(12.0)).selected(*value));
    if resp.clicked() {
        *value = !*value;
        true
    } else {
        false
    }
}

/// A non-interactive muted caption at the top of a context menu.
pub fn menu_header(ui: &mut egui::Ui, text: &str) {
    ui.add(egui::Label::new(egui::RichText::new(text).size(11.0).color(TEXT_FAINT())));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hue(c: Color32) -> f32 {
        rgb_to_hsl(c.r(), c.g(), c.b()).0
    }
    fn hue_dist(c: Color32, target: f32) -> f32 {
        ((hue(c) - target + 540.0) % 360.0 - 180.0).abs()
    }

    #[test]
    fn color_blind_map_uses_okabe_ito_hue_families_and_keeps_greys() {
        // greys and near-white / near-black are untouched
        for c in [rgb(0x80, 0x80, 0x80), rgb(0xff, 0xff, 0xff), rgb(0x14, 0x14, 0x14)] {
            assert_eq!(color_blind_map(c), c);
        }
        // red, green, amber and purple move to their colour-blind-safe hue families
        assert!(hue_dist(color_blind_map(rgb(0xc7, 0x39, 0x39)), CB_HUES[0]) < 1.5, "red -> vermillion");
        assert!(hue_dist(color_blind_map(rgb(0xb5, 0x76, 0x00)), CB_HUES[2]) < 1.5, "amber -> yellow");
        assert!(hue_dist(color_blind_map(rgb(0xe6, 0x73, 0x00)), CB_HUES[1]) < 1.5, "orange -> orange");
        assert!(hue_dist(color_blind_map(rgb(0x2b, 0x8f, 0x54)), CB_HUES[3]) < 1.5, "green -> bluish green");
        assert!(hue_dist(color_blind_map(rgb(0x1d, 0x6f, 0xd2)), CB_HUES[4]) < 1.5, "blue stays blue");
        assert!(hue_dist(color_blind_map(rgb(0x8a, 0x2b, 0xe0)), CB_HUES[5]) < 1.5, "purple -> reddish purple");
        // pale feature fills keep their lightness and only change hue family
        let (_, s0, l0) = rgb_to_hsl(0xcc, 0xff, 0xcc);
        let pale = color_blind_map(rgb(0xcc, 0xff, 0xcc));
        let (hp, sp, lp) = rgb_to_hsl(pale.r(), pale.g(), pale.b());
        assert!((lp - l0).abs() < 0.02 && (sp - s0).abs() < 0.05, "lightness {} vs {}, saturation {} vs {}", lp, l0, sp, s0);
        assert!((hp - CB_HUES[3]).abs() < 2.0, "pale green -> pale bluish green ({})", hp);
        // alpha is preserved
        assert_eq!(color_blind_map(Color32::from_rgba_unmultiplied(0xc7, 0x39, 0x39, 90)).a(), 90);
        // with the mode off, cb() is the identity
        set_color_blind(false);
        assert_eq!(cb(rgb(0xc7, 0x39, 0x39)), rgb(0xc7, 0x39, 0x39));
        assert_eq!(GREEN(), pick(rgb(0x2b, 0x8f, 0x54), rgb(0x4f, 0xc5, 0x82)));
    }
}
