//! Media & Antibiotics dialog: bench recipes for *E. coli* media, scaled to the entered volume,
//! and the antibiotic working concentrations of Table A2-1. The numbers come from the pure
//! [`genecraft::media`] module.

use super::dialogs::{field_label, modal, status_box};
use super::theme;
use super::Action;
use eframe::egui::{self, RichText, Stroke, Ui};
use genecraft::i18n::{t, tf};
use genecraft::media::{self, Agar, Ingredient};
use genecraft::recipe::fmt_ul;
use genecraft::sequtil::fmt_int;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MediaTab {
    Media,
    Antibiotics,
}

pub struct MediaState {
    pub tab: MediaTab,
    pub medium_idx: usize,
    pub volume: String,
    pub agar: Agar,
}

impl MediaState {
    pub fn new() -> Self {
        MediaState { tab: MediaTab::Media, medium_idx: 0, volume: "1000".to_string(), agar: Agar::None }
    }

    /// The scaled ingredients for the selected medium and volume (error text already translated).
    pub fn recipe(&self) -> Result<Vec<Ingredient>, String> {
        media::medium_recipe(self.medium_idx, parse_num(&self.volume), self.agar).map_err(|e| t(e).to_string())
    }
}

fn parse_num(s: &str) -> f64 {
    s.trim().replace(',', "").parse::<f64>().ok().filter(|v| v.is_finite()).unwrap_or(f64::NAN)
}

fn tab_button(ui: &mut Ui, label: &str, selected: bool) -> bool {
    let text = RichText::new(label).size(12.5).color(if selected { theme::ACCENT_DARK() } else { theme::TEXT_MUTED() });
    let btn = egui::Button::new(text)
        .fill(if selected { theme::ACCENT_SOFT() } else { theme::BG_PANEL() })
        .stroke(Stroke::new(1.0_f32, if selected { theme::ACCENT() } else { theme::BORDER_SOFT() }))
        .corner_radius(6);
    ui.add(btn).clicked() && !selected
}

fn media_tab(ui: &mut Ui, st: &mut MediaState) {
    ui.horizontal(|ui| {
        field_label(ui, t("Medium"));
        let cur = media::MEDIA.get(st.medium_idx).map(|m| m.name).unwrap_or("LB medium");
        egui::ComboBox::from_id_salt("media_medium")
            .width(210.0)
            .selected_text(RichText::new(t(cur)).size(12.0))
            .show_ui(ui, |ui| {
                for (i, m) in media::MEDIA.iter().enumerate() {
                    ui.selectable_value(&mut st.medium_idx, i, RichText::new(t(m.name)).size(12.0));
                }
            });
        ui.add_space(10.0);
        field_label(ui, t("Volume (mL)"));
        theme::text_edit(ui, &mut st.volume, "1000", 56.0);
        ui.add_space(10.0);
        field_label(ui, t("Agar"));
        egui::ComboBox::from_id_salt("media_agar")
            .width(200.0)
            .selected_text(RichText::new(t(st.agar.label())).size(12.0))
            .show_ui(ui, |ui| {
                for a in Agar::ALL {
                    ui.selectable_value(&mut st.agar, a, RichText::new(t(a.label())).size(12.0));
                }
            });
    });
    ui.add_space(8.0);
    match st.recipe() {
        Ok(rows) => {
            let vol = parse_num(&st.volume);
            egui::Grid::new("media_grid").num_columns(2).spacing([26.0, 4.0]).show(ui, |ui| {
                ui.label(RichText::new(t("Component")).size(11.0).color(theme::TEXT_MUTED()));
                ui.label(RichText::new(tf("Amount for {} mL", &[&fmt_int(vol.round() as usize)])).size(11.0).color(theme::TEXT_MUTED()));
                ui.end_row();
                for r in &rows {
                    ui.label(RichText::new(t(r.name)).size(12.0).color(theme::TEXT()));
                    ui.label(RichText::new(format!("{} {}", fmt_ul(r.amount), r.unit)).monospace().size(12.0).color(theme::TEXT()));
                    ui.end_row();
                }
            });
        }
        Err(e) => status_box(ui, false, t("Media & Antibiotics"), &[e]),
    }
}

fn antibiotics_tab(ui: &mut Ui) {
    egui::Grid::new("antibiotics_grid").num_columns(4).spacing([22.0, 4.0]).show(ui, |ui| {
        for c in [t("Antibiotic"), t("Stock solution"), t("Stringent plasmids"), t("Relaxed plasmids")] {
            ui.label(RichText::new(c).size(11.0).color(theme::TEXT_MUTED()));
        }
        ui.end_row();
        for a in media::ANTIBIOTICS {
            ui.label(RichText::new(t(a.name)).size(12.0).color(theme::TEXT()));
            ui.label(RichText::new(t(a.stock)).size(12.0).color(theme::TEXT()));
            ui.label(RichText::new(format!("{} µg/mL", fmt_ul(a.stringent))).monospace().size(12.0).color(theme::TEXT()));
            ui.label(RichText::new(format!("{} µg/mL", fmt_ul(a.relaxed))).monospace().size(12.0).color(theme::TEXT()));
            ui.end_row();
        }
    });
    ui.add_space(6.0);
    for n in media::ANTIBIOTIC_NOTES {
        ui.add(egui::Label::new(RichText::new(t(n)).size(10.5).color(theme::TEXT_MUTED())).wrap());
    }
}

pub fn media_dialog(ctx: &egui::Context, st: &mut MediaState, _actions: &mut Vec<Action>) -> bool {
    let mut closed = false;
    let (_, xclosed) = modal(ctx, "media_dialog", t("Media & Antibiotics"), 660.0, |ui| {
        ui.horizontal(|ui| {
            if tab_button(ui, t("Media"), st.tab == MediaTab::Media) {
                st.tab = MediaTab::Media;
            }
            if tab_button(ui, t("Antibiotics"), st.tab == MediaTab::Antibiotics) {
                st.tab = MediaTab::Antibiotics;
            }
        });
        ui.add_space(8.0);
        match st.tab {
            MediaTab::Media => media_tab(ui, st),
            MediaTab::Antibiotics => antibiotics_tab(ui),
        }
        ui.add_space(10.0);
        theme::hline(ui, theme::BORDER_SOFT());
        ui.add_space(6.0);
        theme::right_row(ui, |ui| {
            if theme::primary_button(ui, t("Close")).clicked() {
                closed = true;
            }
        });
    });
    !(closed || xclosed)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_ctx() -> egui::Context {
        let ctx = egui::Context::default();
        ctx.set_fonts(theme::fonts());
        theme::apply(&ctx, false);
        ctx
    }

    fn texts(shapes: &[egui::epaint::ClippedShape]) -> Vec<String> {
        fn walk(shape: &egui::Shape, out: &mut Vec<String>) {
            match shape {
                egui::Shape::Text(ts) => out.push(ts.galley.text().to_string()),
                egui::Shape::Vec(v) => {
                    for s in v {
                        walk(s, out);
                    }
                }
                _ => {}
            }
        }
        let mut out = Vec::new();
        for cs in shapes {
            walk(&cs.shape, &mut out);
        }
        out
    }

    fn frame_ev(ctx: &egui::Context, st: &mut MediaState, events: Vec<egui::Event>) -> egui::FullOutput {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::Vec2::new(1280.0, 900.0))),
            events,
            ..Default::default()
        };
        ctx.run(input, |ctx| {
            let mut actions: Vec<Action> = Vec::new();
            let _ = media_dialog(ctx, st, &mut actions);
        })
    }

    fn frame(ctx: &egui::Context, st: &mut MediaState) -> egui::FullOutput {
        frame_ev(ctx, st, Vec::new())
    }

    /// Centre of the last drawn text that reads exactly `label`.
    fn text_center(shapes: &[egui::epaint::ClippedShape], label: &str) -> Option<egui::Pos2> {
        fn walk(shape: &egui::Shape, label: &str, out: &mut Option<egui::Pos2>) {
            match shape {
                egui::Shape::Text(ts) => {
                    if ts.galley.text().trim() == label {
                        *out = Some(egui::Rect::from_min_size(ts.pos, ts.galley.size()).center());
                    }
                }
                egui::Shape::Vec(v) => {
                    for s in v {
                        walk(s, label, out);
                    }
                }
                _ => {}
            }
        }
        let mut out = None;
        for cs in shapes {
            walk(&cs.shape, label, &mut out);
        }
        out
    }

    fn click(ctx: &egui::Context, st: &mut MediaState, pos: egui::Pos2) {
        let _ = frame_ev(ctx, st, vec![egui::Event::PointerMoved(pos), egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed: true, modifiers: egui::Modifiers::NONE }]);
        let _ = frame_ev(ctx, st, vec![egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed: false, modifiers: egui::Modifiers::NONE }]);
    }

    #[test]
    fn state_scales_the_medium_to_the_volume_and_adds_agar() {
        let mut st = MediaState::new();
        let r = st.recipe().unwrap();
        assert_eq!(r.len(), 3);
        assert_eq!((r[0].name, r[0].amount), ("Tryptone", 10.0));
        assert_eq!((r[1].name, r[1].amount), ("Yeast extract", 5.0));
        assert_eq!((r[2].name, r[2].amount), ("NaCl", 10.0));
        st.volume = "500".into();
        assert_eq!(st.recipe().unwrap()[0].amount, 5.0);
        st.volume = "100".into();
        st.agar = Agar::Plates;
        let r = st.recipe().unwrap();
        assert_eq!(r.len(), 4);
        assert_eq!((r[3].name, r[3].amount, r[3].unit), ("Agar (plates)", 1.5, "g"));
        st.agar = Agar::Top;
        assert!((st.recipe().unwrap()[3].amount - 0.7).abs() < 1e-9);
        st.medium_idx = 4;
        st.agar = Agar::None;
        st.volume = "1000".into();
        let r = st.recipe().unwrap();
        assert_eq!(r.len(), 4);
        assert_eq!(r[3].amount, 100.0);
        st.volume = "0".into();
        assert!(st.recipe().unwrap_err().contains("medium volume"));
        st.volume = "abc".into();
        assert!(st.recipe().unwrap_err().contains("medium volume"));
    }

    #[test]
    fn the_dialog_shows_the_media_table_and_the_antibiotics_table() {
        let ctx = test_ctx();
        let mut st = MediaState::new();
        let _ = frame(&ctx, &mut st);
        let all = texts(&frame(&ctx, &mut st).shapes);
        for want in ["Media & Antibiotics", "Media", "Antibiotics", "Medium", "LB medium", "Volume (mL)", "Agar", "None", "Component", "Amount for 1,000 mL"] {
            assert!(all.iter().any(|t| t == want), "{} in {:?}", want, all);
        }
        for amt in ["10 g", "5 g"] {
            assert!(all.iter().any(|t| t == amt), "{} in {:?}", amt, all);
        }
        assert_eq!(all.iter().filter(|t| *t == "10 g").count(), 2, "tryptone 10 g and NaCl 10 g are two rows: {:?}", all);
        // 100 mL of LB with agar for plates: 1 g tryptone, 1.5 g agar
        st.volume = "100".into();
        st.agar = Agar::Plates;
        let all = texts(&frame(&ctx, &mut st).shapes);
        for want in ["Amount for 100 mL", "1 g", "0.5 g", "1.5 g", "Agar (plates)"] {
            assert!(all.iter().any(|t| t == want), "{} in {:?}", want, all);
        }
        // M9 minimal: 200 mL 5× salts and 0.1 mL CaCl2 per litre
        st.volume = "1000".into();
        st.agar = Agar::None;
        st.medium_idx = 8;
        let all = texts(&frame(&ctx, &mut st).shapes);
        for want in ["M9 minimal medium", "200 mL", "2 mL", "20 mL", "0.1 mL", "5× M9 salts", "CaCl₂ (1 M)"] {
            assert!(all.iter().any(|t| t == want), "{} in {:?}", want, all);
        }
        // the antibiotics tab: Table A2-1
        let out = frame(&ctx, &mut st);
        let pos = text_center(&out.shapes, "Antibiotics").expect("the Antibiotics tab is drawn");
        click(&ctx, &mut st, pos);
        assert_eq!(st.tab, MediaTab::Antibiotics);
        let all = texts(&frame(&ctx, &mut st).shapes);
        for want in [
            "Antibiotic",
            "Stock solution",
            "Stringent plasmids",
            "Relaxed plasmids",
            "Ampicillin",
            "50 mg/mL in H₂O",
            "20 µg/mL",
            "50 µg/mL",
            "Carbenicillin",
            "60 µg/mL",
            "Chloramphenicol",
            "34 mg/mL in ethanol",
            "25 µg/mL",
            "170 µg/mL",
            "Kanamycin",
            "10 µg/mL",
            "Streptomycin",
            "Tetracycline",
            "5 mg/mL in ethanol",
            "Magnesium ions antagonize tetracycline: use a medium without Mg²⁺ (e.g. LB medium).",
            "Filter-sterilize stocks in H₂O through a 0.22-µm filter; ethanol stocks need no sterilization.",
        ] {
            assert!(all.iter().any(|t| t == want), "{} in {:?}", want, all);
        }
        // a bad volume is reported instead of a recipe
        st.tab = MediaTab::Media;
        st.volume = "0".into();
        let all = texts(&frame(&ctx, &mut st).shapes);
        assert!(all.iter().any(|t| t == "Enter a medium volume between 10 and 100000 mL."), "{:?}", all);
    }
}
