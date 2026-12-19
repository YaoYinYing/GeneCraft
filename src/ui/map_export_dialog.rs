//! "Export Map Image" dialog: options for the exported map picture — format
//! (PNG, JPEG, TIFF, BMP), image type (colour or grayscale), resolution (Screen / Medium / High /
//! Other ppi), background (white, transparent or a custom colour) and aspect ratio — plus an
//! output-size readout.

use super::dialogs::{field_label, modal};
use super::map_export::{
    self, check_size, pixel_size, ExportBackground, ExportImageType, ExportRatio, MapExportFormat, MapExportOptions, ResolutionPreset, SizeProblem,
    MAX_PPI, MIN_PPI,
};
use super::{theme, Action};
use eframe::egui::{self, Align, Layout, RichText, Stroke};
use genecraft::i18n::{t, tf};
use genecraft::model::DnaDoc;

pub struct MapExportState {
    pub options: MapExportOptions,
    /// Text of the custom background colour field ("#RRGGBB").
    pub hex: String,
    pub error: Option<String>,
}

impl Default for MapExportState {
    fn default() -> Self {
        Self::new()
    }
}

impl MapExportState {
    pub fn new() -> Self {
        let options = MapExportOptions::default();
        let hex = hex_color(options.custom_color);
        MapExportState { options, hex, error: None }
    }

    /// Options remembered from the user's settings (watermark on/off and its text).
    pub fn from_settings(s: &genecraft::settings::Settings) -> Self {
        let mut st = Self::new();
        st.options.watermark = s.map_watermark;
        st.options.watermark_text = s.map_watermark_text.clone();
        st
    }

    /// Pixel dimensions of the image described by the current options.
    pub fn pixel_size(&self, doc: &DnaDoc) -> (u32, u32) {
        pixel_size(doc.is_circular(), self.options.ratio, self.options.ppi())
    }

    /// `Some` when the current options give an image that is too large (never for vector output).
    pub fn size_problem(&self, doc: &DnaDoc) -> Option<SizeProblem> {
        if self.options.format.is_vector() {
            return None;
        }
        let (w, h) = self.pixel_size(doc);
        check_size(w, h).err()
    }

    /// Set the custom colour from a `#RRGGBB` text field value.
    pub fn apply_hex_text(&mut self) -> bool {
        match parse_hex_color(&self.hex) {
            Some(c) => {
                self.options.custom_color = c;
                true
            }
            None => false,
        }
    }

    /// Pick a colour with the colour button: updates the hex field too.
    pub fn set_custom_color(&mut self, c: eframe::egui::Color32) {
        self.options.custom_color = c;
        self.hex = hex_color(c);
    }

    /// Colour shown by the swatch button (the effective background when opaque).
    pub fn swatch_color(&self) -> eframe::egui::Color32 {
        match self.options.background {
            ExportBackground::White => eframe::egui::Color32::WHITE,
            ExportBackground::Custom => self.options.custom_color,
            ExportBackground::Transparent => eframe::egui::Color32::TRANSPARENT,
        }
    }
}

/// Parse "#RRGGBB" / "RRGGBB" (or "#RGB") into an opaque colour.
pub fn parse_hex_color(s: &str) -> Option<eframe::egui::Color32> {
    let h = s.trim().trim_start_matches('#');
    // Only ASCII hex digits: slicing by bytes below is then always on character boundaries.
    if !h.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let hex = |a: &str| u8::from_str_radix(a, 16).ok();
    match h.len() {
        6 => Some(eframe::egui::Color32::from_rgb(hex(&h[0..2])?, hex(&h[2..4])?, hex(&h[4..6])?)),
        3 => {
            let d = |i: usize| hex(&h[i..i + 1]).map(|v| v * 17);
            Some(eframe::egui::Color32::from_rgb(d(0)?, d(1)?, d(2)?))
        }
        _ => None,
    }
}

/// "#RRGGBB" text for a colour (alpha ignored).
pub fn hex_color(c: eframe::egui::Color32) -> String {
    format!("#{:02X}{:02X}{:02X}", c.r(), c.g(), c.b())
}

fn combo_width() -> f32 {
    200.0
}

/// Short display name of a format (no extension).
fn format_name(f: MapExportFormat) -> &'static str {
    match f {
        MapExportFormat::Png => "PNG",
        MapExportFormat::Jpeg => "JPEG",
        MapExportFormat::Tiff => "TIFF",
        MapExportFormat::Bmp => "BMP",
        MapExportFormat::Pdf => "PDF",
        MapExportFormat::Svg => "SVG",
    }
}

fn format_label(f: MapExportFormat) -> String {
    match f {
        MapExportFormat::Png => t("PNG (*.png)").to_string(),
        MapExportFormat::Jpeg => t("JPEG (*.jpg)").to_string(),
        MapExportFormat::Tiff => t("TIFF (*.tif)").to_string(),
        MapExportFormat::Bmp => t("BMP (*.bmp)").to_string(),
        MapExportFormat::Pdf => t("PDF (vector) (*.pdf)").to_string(),
        MapExportFormat::Svg => t("SVG (vector) (*.svg)").to_string(),
    }
}

fn image_type_label(t2: ExportImageType) -> String {
    match t2 {
        ExportImageType::Color => t("Color").to_string(),
        ExportImageType::Grayscale => t("Grayscale").to_string(),
    }
}

fn resolution_label(r: ResolutionPreset) -> String {
    match r {
        ResolutionPreset::Screen => tf("Screen ({} ppi)", &["96"]),
        ResolutionPreset::Medium => tf("Medium ({} ppi)", &["150"]),
        ResolutionPreset::High => tf("High ({} ppi)", &["300"]),
        ResolutionPreset::Other => t("Other").to_string(),
    }
}

fn background_label(b: ExportBackground) -> String {
    match b {
        ExportBackground::White => t("White").to_string(),
        ExportBackground::Transparent => t("Transparent").to_string(),
        ExportBackground::Custom => t("Custom colour…").to_string(),
    }
}

fn ratio_label(r: ExportRatio) -> String {
    match r {
        ExportRatio::Auto => t("Auto").to_string(),
        ExportRatio::Square => "1:1".to_string(),
        ExportRatio::FourThree => "4:3".to_string(),
        ExportRatio::ThreeTwo => "3:2".to_string(),
        ExportRatio::SixteenNine => "16:9".to_string(),
    }
}

pub fn map_export_dialog(ctx: &egui::Context, st: &mut MapExportState, doc: Option<&DnaDoc>, actions: &mut Vec<Action>) -> bool {
    let mut closed = false;
    let mut export = false;
    let circular = doc.map(|d| d.is_circular()).unwrap_or(true);

    let (_, xclosed) = modal(ctx, "map_export_dialog", t("Export Map Image"), 660.0, |ui| {
        ui.add(
            egui::Label::new(
                RichText::new(t(
                    "The map is drawn again for the picture at the chosen resolution — without the on-screen controls, pan or zoom — using the current display options.",
                ))
                .size(12.0)
                .color(theme::TEXT_MUTED()),
            )
            .wrap(),
        );
        ui.add_space(8.0);

        egui::Grid::new("map_export_grid").num_columns(2).spacing([16.0, 8.0]).show(ui, |ui| {
            // ---- format ----
            field_label(ui, t("Format"));
            ui.horizontal(|ui| {
                let mut sel = st.options.format;
                egui::ComboBox::from_id_salt("map_export_format")
                    .width(combo_width())
                    .selected_text(RichText::new(format_label(sel)).size(12.0))
                    .show_ui(ui, |ui| {
                        for f in MapExportFormat::ALL {
                            ui.selectable_value(&mut sel, f, RichText::new(format_label(f)).size(12.0));
                        }
                    });
                st.options.format = sel;
                let hint = match sel {
                    MapExportFormat::Png => t("lossless, keeps transparency"),
                    MapExportFormat::Jpeg => t("small files, no transparency"),
                    MapExportFormat::Tiff => t("lossless, keeps transparency"),
                    MapExportFormat::Bmp => t("uncompressed, no transparency"),
                    MapExportFormat::Pdf | MapExportFormat::Svg => t("vector, resolution independent"),
                };
                ui.label(RichText::new(hint).size(11.0).color(theme::TEXT_FAINT()));
            });
            ui.end_row();

            // ---- image type ----
            field_label(ui, t("Image Type:"));
            ui.horizontal(|ui| {
                let mut sel = st.options.image_type;
                egui::ComboBox::from_id_salt("map_export_type")
                    .width(combo_width())
                    .selected_text(RichText::new(image_type_label(sel)).size(12.0))
                    .show_ui(ui, |ui| {
                        for ty in [ExportImageType::Color, ExportImageType::Grayscale] {
                            ui.selectable_value(&mut sel, ty, RichText::new(image_type_label(ty)).size(12.0));
                        }
                    });
                st.options.image_type = sel;
            });
            ui.end_row();

            // ---- resolution ----
            field_label(ui, t("Resolution:"));
            if st.options.format.is_vector() {
                ui.label(RichText::new(t("Resolution independent — drawn as vector outlines")).size(11.5).color(theme::TEXT_MUTED()));
                ui.end_row();
            } else {
            ui.horizontal(|ui| {
                let mut sel = st.options.resolution;
                egui::ComboBox::from_id_salt("map_export_resolution")
                    .width(combo_width())
                    .selected_text(RichText::new(resolution_label(sel)).size(12.0))
                    .show_ui(ui, |ui| {
                        for r in ResolutionPreset::ALL {
                            ui.selectable_value(&mut sel, r, RichText::new(resolution_label(r)).size(12.0));
                        }
                    });
                st.options.resolution = sel;
                ui.add_space(6.0);
                if sel == ResolutionPreset::Other {
                    ui.add(egui::DragValue::new(&mut st.options.custom_ppi).range(MIN_PPI..=MAX_PPI).speed(1.0));
                    ui.label(RichText::new(t("ppi")).size(12.0).color(theme::TEXT_MUTED()));
                    ui.label(RichText::new(tf("({}–{} ppi)", &[&MIN_PPI.to_string(), &MAX_PPI.to_string()])).size(11.0).color(theme::TEXT_FAINT()));
                } else {
                    let factor = ((st.options.ppi() as f32 / 96.0) * 100.0).round() / 100.0;
                    let est = if st.options.ppi() == 96 { t("1 pixel per point (screen resolution)").to_string() } else { tf("{} × the screen resolution", &[&format!("{}", factor)]) };
                    ui.label(RichText::new(est).size(11.0).color(theme::TEXT_FAINT()));
                }
            });
            ui.end_row();
            }

            // ---- background ----
            field_label(ui, t("Background:"));
            ui.horizontal(|ui| {
                let mut sel = st.options.background;
                egui::ComboBox::from_id_salt("map_export_background")
                    .width(combo_width())
                    .selected_text(RichText::new(background_label(sel)).size(12.0))
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut sel, ExportBackground::White, RichText::new(background_label(ExportBackground::White)).size(12.0));
                        ui.selectable_value(&mut sel, ExportBackground::Transparent, RichText::new(background_label(ExportBackground::Transparent)).size(12.0));
                        ui.selectable_value(&mut sel, ExportBackground::Custom, RichText::new(background_label(ExportBackground::Custom)).size(12.0));
                    });
                st.options.background = sel;
                if sel == ExportBackground::Custom {
                    ui.add_space(6.0);
                    let mut c = st.options.custom_color;
                    if egui::color_picker::color_edit_button_srgba(ui, &mut c, egui::color_picker::Alpha::Opaque).changed() {
                        st.set_custom_color(c);
                    }
                    let resp = theme::text_edit_mono(ui, &mut st.hex, "#FFFFFF", 88.0);
                    if resp.changed() {
                        st.apply_hex_text();
                    }
                    if parse_hex_color(&st.hex).is_none() {
                        ui.label(RichText::new(t("Use #RRGGBB")).size(11.0).color(theme::RED()));
                    }
                }
            });
            ui.end_row();

            // ---- aspect ratio ----
            field_label(ui, t("Aspect ratio:"));
            ui.horizontal(|ui| {
                let mut sel = st.options.ratio;
                egui::ComboBox::from_id_salt("map_export_ratio")
                    .width(combo_width())
                    .selected_text(RichText::new(ratio_label(sel)).size(12.0))
                    .show_ui(ui, |ui| {
                        for r in ExportRatio::ALL {
                            ui.selectable_value(&mut sel, r, RichText::new(ratio_label(r)).size(12.0));
                        }
                    });
                st.options.ratio = sel;
                if sel == ExportRatio::Auto {
                    let hint = if circular { t("square canvas for a circular map") } else { t("wide canvas for a linear map") };
                    ui.label(RichText::new(hint).size(11.0).color(theme::TEXT_FAINT()));
                }
            });
            ui.end_row();

            // ---- watermark ----
            field_label(ui, t("Watermark:"));
            ui.horizontal(|ui| {
                ui.checkbox(&mut st.options.watermark, RichText::new(t("Include watermark")).size(12.0));
                if st.options.watermark {
                    ui.add_space(4.0);
                    theme::text_edit(ui, &mut st.options.watermark_text, t("Generated by GeneCraft"), 230.0);
                    ui.label(RichText::new(t("logo + text, bottom right")).size(11.0).color(theme::TEXT_FAINT()));
                }
            });
            ui.end_row();

            // ---- JPEG quality (only for JPEG) ----
            if st.options.format == MapExportFormat::Jpeg {
                field_label(ui, t("Quality:"));
                ui.horizontal(|ui| {
                    ui.add(egui::Slider::new(&mut st.options.jpeg_quality, 10..=100).show_value(true));
                    ui.label(RichText::new(t("higher is better and larger")).size(11.0).color(theme::TEXT_FAINT()));
                });
                ui.end_row();
            }
        });

        ui.add_space(6.0);
        // ---- notes about options that the chosen format cannot honour ----
        let mut notes: Vec<String> = Vec::new();
        let fmt_name = format_name(st.options.format).to_string();
        if st.options.background == ExportBackground::Transparent && !st.options.format.supports_alpha() {
            notes.push(tf("{} has no transparent background — white is used instead.", &[&fmt_name]));
        }
        if st.options.background == ExportBackground::Custom && !st.options.format.supports_alpha() {
            let c = st.options.background_color().map(hex_color).unwrap_or_default();
            notes.push(tf("{} has no transparency; the custom colour {} is exported opaque.", &[&fmt_name, &c]));
        }
        for n in &notes {
            ui.add(egui::Label::new(RichText::new(n).size(11.5).color(theme::AMBER())).wrap());
        }

        ui.add_space(6.0);
        // ---- output size ----
        egui::Frame::NONE
            .fill(theme::BG_SOFT())
            .stroke(Stroke::new(1.0_f32, theme::BORDER_SOFT()))
            .corner_radius(8)
            .inner_margin(egui::Margin::symmetric(12, 9))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                if let Some(d) = doc {
                    let (pw, ph) = st.pixel_size(d);
                    let ppi = st.options.ppi();
                    let (w_pt, h_pt) = map_export::logical_size(d.is_circular(), st.options.ratio);
                    if st.options.format.is_vector() {
                        let bg = if st.options.background_color().is_none() { t("transparent").to_string() } else { hex_color(st.options.background_color().unwrap_or(egui::Color32::WHITE)) };
                        let (ws, hs) = (format!("{:.0}", w_pt), format!("{:.0}", h_pt));
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(tf("Vector {} · {} × {} pt", &[&fmt_name, &ws, &hs])).font(theme::bold(12.5)).color(theme::TEXT()));
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                let info = tf("background {} · {}", &[&bg, &ratio_label(st.options.ratio)]);
                                ui.label(RichText::new(info).size(11.5).color(theme::TEXT_MUTED()));
                            });
                        });
                        let (inch_w, inch_h) = (format!("{:.1}", w_pt / 96.0), format!("{:.1}", h_pt / 96.0));
                        let line = tf("Printed size {} × {} in ({} × {} mm) · vector paths and glyph outlines, no pixels", &[&inch_w, &inch_h, &format!("{:.0}", w_pt / 96.0 * 25.4), &format!("{:.0}", h_pt / 96.0 * 25.4)]);
                        ui.label(RichText::new(line).size(11.0).color(theme::TEXT_FAINT()));
                        return;
                    }
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(tf("Output: {} × {} px", &[&pw.to_string(), &ph.to_string()])).font(theme::bold(12.5)).color(theme::TEXT()));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let bg = if st.options.background_color().is_none() { t("transparent").to_string() } else { hex_color(st.options.background_color().unwrap_or(egui::Color32::WHITE)) };
                            let info = tf("{} ppi · background {} · {}", &[&ppi.to_string(), &bg, &ratio_label(st.options.ratio)]);
                            ui.label(RichText::new(info).size(11.5).color(theme::TEXT_MUTED()));
                        });
                    });
                    let inch_w = format!("{:.1}", pw as f32 / ppi as f32);
                    let inch_h = format!("{:.1}", ph as f32 / ppi as f32);
                    let canvas_txt = tf("Canvas {} × {} pt at 96 ppi · printed size {} × {} in", &[&format!("{:.0}", w_pt), &format!("{:.0}", h_pt), &inch_w, &inch_h]);
                    ui.label(RichText::new(canvas_txt).size(11.0).color(theme::TEXT_FAINT()));
                    match check_size(pw, ph) {
                        Ok(()) => {}
                        Err(SizeProblem::TooManyPixels) | Err(SizeProblem::SideTooLong) => {
                            ui.add(
                                egui::Label::new(
                                    RichText::new(tf(
                                        "The image would be too large ({} × {} px). Choose a lower resolution or a smaller ratio.",
                                        &[&pw.to_string(), &ph.to_string()],
                                    ))
                                    .size(11.5)
                                    .color(theme::RED()),
                                )
                                .wrap(),
                            );
                        }
                    }
                } else {
                    ui.label(RichText::new(t("No document is open.")).size(12.0).color(theme::TEXT_MUTED()));
                }
            });
        if let Some(err) = &st.error {
            ui.add_space(6.0);
            ui.add(egui::Label::new(RichText::new(err).size(12.0).color(theme::RED())).wrap());
        }
        ui.add_space(8.0);
        theme::hline(ui, theme::BORDER_SOFT());
        ui.add_space(6.0);
        let can_export = doc.is_some() && doc.map(|d| st.size_problem(d).is_none()).unwrap_or(false);
        ui.allocate_ui_with_layout(egui::vec2(ui.available_width(), 30.0), Layout::right_to_left(Align::Center), |ui| {
            ui.add_enabled_ui(can_export, |ui| {
                if theme::primary_button(ui, t("Export…")).clicked() {
                    export = true;
                }
            });
            ui.add_space(4.0);
            if theme::soft_button(ui, t("Cancel")).clicked() {
                closed = true;
            }
        });
    });
    if export {
        st.error = None;
        actions.push(Action::ExportMapImage);
    }
    !(closed || xclosed)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc(circular: bool) -> DnaDoc {
        let mut d = DnaDoc::new(1, "pTest.dna", b"ATGGCTAGCTAGCTAGCTAGCTAGCTAGCTAGCTAGCTAGCT".to_vec());
        d.topology = if circular { genecraft::model::Topology::Circular } else { genecraft::model::Topology::Linear };
        d
    }

    #[test]
    fn hex_colours_parse_and_format() {
        assert_eq!(parse_hex_color("#F0E8D8"), Some(egui::Color32::from_rgb(0xf0, 0xe8, 0xd8)));
        assert_eq!(parse_hex_color("f0e8d8"), Some(egui::Color32::from_rgb(0xf0, 0xe8, 0xd8)));
        assert_eq!(parse_hex_color(" #fff "), Some(egui::Color32::WHITE));
        assert_eq!(parse_hex_color("#000"), Some(egui::Color32::BLACK));
        assert_eq!(parse_hex_color("#12345"), None);
        assert_eq!(parse_hex_color("zzzzzz"), None);
        assert_eq!(parse_hex_color(""), None);
        assert_eq!(hex_color(egui::Color32::from_rgb(0xab, 0xcd, 0xef)), "#ABCDEF");
    }

    #[test]
    fn state_reports_size_problems_and_tracks_the_custom_colour() {
        let circ = doc(true);
        let lin = doc(false);
        let mut st = MapExportState::new();
        // defaults: PNG, colour, High (300 ppi), white, auto → 2500 × 2500 for a circular map
        assert_eq!(st.pixel_size(&circ), (2500, 2500));
        assert_eq!(st.pixel_size(&lin), (3125, 1750));
        assert!(st.size_problem(&circ).is_none());
        assert!(st.size_problem(&lin).is_none());
        // 16:9 at 600 ppi is too large
        st.options.resolution = ResolutionPreset::Other;
        st.options.custom_ppi = 600;
        st.options.ratio = ExportRatio::SixteenNine;
        assert_eq!(st.pixel_size(&circ), (8889, 5000));
        assert_eq!(st.size_problem(&circ), Some(SizeProblem::TooManyPixels));
        assert_eq!(st.options.ppi(), 600);
        // Screen is always fine
        st.options.resolution = ResolutionPreset::Screen;
        assert_eq!(st.pixel_size(&circ), (1422, 800));
        assert!(st.size_problem(&circ).is_none());

        // hex field and colour button stay in sync
        st.hex = "#102030".to_string();
        assert!(st.apply_hex_text());
        assert_eq!(st.options.custom_color, egui::Color32::from_rgb(0x10, 0x20, 0x30));
        st.hex = "nope".to_string();
        assert!(!st.apply_hex_text());
        assert_eq!(st.options.custom_color, egui::Color32::from_rgb(0x10, 0x20, 0x30));
        st.set_custom_color(egui::Color32::from_rgb(1, 2, 3));
        assert_eq!(st.hex, "#010203");
        st.options.background = ExportBackground::Custom;
        assert_eq!(st.swatch_color(), egui::Color32::from_rgb(1, 2, 3));
        st.options.background = ExportBackground::White;
        assert_eq!(st.swatch_color(), egui::Color32::WHITE);
        assert_eq!(st.options.custom_color, egui::Color32::from_rgb(1, 2, 3));
    }
}
