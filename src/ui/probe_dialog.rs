//! Hybridization Calculator dialog: melting temperature and working temperatures of a DNA
//! oligonucleotide probe. The numbers come from the pure [`genecraft::probe`] module; this
//! dialog only edits the probe, the Na⁺ concentration, the mismatch percentage and the equation
//! and lays the result out as a small table.

use super::dialogs::{field_label, modal, status_box, warning_row};
use super::theme;
use super::Action;
use eframe::egui::{self, RichText, Ui};
use genecraft::i18n::{t, tf};
use genecraft::probe::{self, ProbeTm, ProbeTmModel, ProbeWarning};

#[derive(Clone, Debug)]
pub struct ProbeState {
    /// Probe sequence, 5′→3′ (pasted DNA; spaces and digits are ignored).
    pub seq: String,
    /// Na⁺ concentration, M.
    pub na: String,
    /// Mismatched base pairs, %.
    pub mismatch: String,
    pub model: ProbeTmModel,
}

impl ProbeState {
    pub fn new(seq: &str) -> Self {
        ProbeState { seq: seq.to_string(), na: "0.5".to_string(), mismatch: "0".to_string(), model: ProbeTmModel::Baldino }
    }

    /// The probe Tm for the entered parameters (error text already translated).
    pub fn eval(&self) -> Result<ProbeTm, String> {
        let bases = probe::parse_probe(&self.seq).map_err(|e| t(e).to_string())?;
        let na = parse_num(&self.na);
        let mismatch = parse_num(&self.mismatch);
        probe::probe_tm(&bases, na, if mismatch.is_finite() { mismatch } else { 0.0 }, self.model).map_err(|e| t(e).to_string())
    }
}

fn parse_num(s: &str) -> f64 {
    s.trim().replace(',', "").parse::<f64>().ok().filter(|v| v.is_finite()).unwrap_or(f64::NAN)
}

/// The warning text for a stated limit of the chosen equation.
fn warning_text(w: ProbeWarning) -> String {
    match w {
        ProbeWarning::BaldinoSalt => t("The Bolton–McCarthy equation is stated for Na⁺ concentrations of 0.5 M or less.").to_string(),
        ProbeWarning::GcRange => t("The equation is stated for a G+C content between 30 % and 70 %.").to_string(),
        ProbeWarning::GuessmerSalt => t("The guessmer formula is stated for Na⁺ concentrations of 1.0 M or less.").to_string(),
        ProbeWarning::WallaceLength => t("The Wallace rule applies to perfect duplexes 15–20 nucleotides long.").to_string(),
        ProbeWarning::WallaceMismatch => t("The Wallace rule assumes a perfect duplex and makes no allowance for mismatches.").to_string(),
        ProbeWarning::WallaceSalt => t("The Wallace rule assumes high ionic strength (1 M NaCl or 6× SSC).").to_string(),
    }
}

pub fn probe_dialog(ctx: &egui::Context, st: &mut ProbeState, _actions: &mut Vec<Action>) -> bool {
    let mut closed = false;
    let (_, xclosed) = modal(ctx, "probe_dialog", t("Hybridization Calculator"), 660.0, |ui| {
        ui.horizontal(|ui| {
            field_label(ui, t("Probe sequence (5′→3′)"));
            theme::text_edit(ui, &mut st.seq, "ACGT…", 380.0);
        });
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            field_label(ui, t("Na⁺ (M)"));
            theme::text_edit(ui, &mut st.na, "0.5", 46.0);
            ui.add_space(12.0);
            field_label(ui, t("Mismatches (%)"));
            theme::text_edit(ui, &mut st.mismatch, "0", 46.0);
            ui.add_space(12.0);
            field_label(ui, t("Equation"));
            egui::ComboBox::from_id_salt("probe_model")
                .width(190.0)
                .selected_text(RichText::new(t(st.model.label())).size(12.0))
                .show_ui(ui, |ui| {
                    for m in ProbeTmModel::ALL {
                        ui.selectable_value(&mut st.model, m, RichText::new(t(m.label())).size(12.0));
                    }
                });
        });
        ui.add_space(8.0);
        match st.eval() {
            Ok(r) => {
                egui::Grid::new("probe_grid").num_columns(3).spacing([26.0, 4.0]).show(ui, |ui| {
                    for c in [t("Item"), t("Value"), t("Notes")] {
                        ui.label(RichText::new(c).size(11.0).color(theme::TEXT_MUTED()));
                    }
                    ui.end_row();
                    let row = |ui: &mut Ui, name: String, value: String, note: String| {
                        ui.label(RichText::new(name).size(12.0).color(theme::TEXT()));
                        ui.label(RichText::new(value).monospace().size(12.0).color(theme::TEXT()));
                        ui.label(RichText::new(note).size(11.0).color(theme::TEXT_MUTED()));
                        ui.end_row();
                    };
                    row(ui, t("Length").to_string(), tf("{} nt", &[&r.length.to_string()]), String::new());
                    row(ui, t("G+C content").to_string(), format!("{:.1} %", r.gc_pct), String::new());
                    row(ui, t("Tm").to_string(), format!("{:.1} °C", r.tm), t(r.model.label()).to_string());
                    row(
                        ui,
                        t("Hybridize at").to_string(),
                        format!("{:.1}–{:.1} °C", r.hybridize_low, r.hybridize_high),
                        t("5–12 °C below Tm").to_string(),
                    );
                    row(ui, t("Wash at").to_string(), format!("{:.1} °C", r.wash), t("5 °C below Tm").to_string());
                });
                for w in &r.warnings {
                    warning_row(ui, &warning_text(*w));
                }
            }
            Err(e) => status_box(ui, false, t("Hybridization Calculator"), &[e]),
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

    fn frame_ev(ctx: &egui::Context, st: &mut ProbeState, events: Vec<egui::Event>) -> egui::FullOutput {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::Vec2::new(1280.0, 900.0))),
            events,
            ..Default::default()
        };
        ctx.run(input, |ctx| {
            let mut actions: Vec<Action> = Vec::new();
            let _ = probe_dialog(ctx, st, &mut actions);
        })
    }

    fn frame(ctx: &egui::Context, st: &mut ProbeState) -> egui::FullOutput {
        frame_ev(ctx, st, Vec::new())
    }

    /// Centre of the first drawn text that reads exactly `label`.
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

    /// Centres of every drawn text that reads exactly `label`.
    fn text_centers(shapes: &[egui::epaint::ClippedShape], label: &str) -> Vec<egui::Pos2> {
        fn walk(shape: &egui::Shape, label: &str, out: &mut Vec<egui::Pos2>) {
            match shape {
                egui::Shape::Text(ts) => {
                    if ts.galley.text().trim() == label {
                        out.push(egui::Rect::from_min_size(ts.pos, ts.galley.size()).center());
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
        let mut out = Vec::new();
        for cs in shapes {
            walk(&cs.shape, label, &mut out);
        }
        out
    }

    fn click(ctx: &egui::Context, st: &mut ProbeState, pos: egui::Pos2) {
        let _ = frame_ev(ctx, st, vec![egui::Event::PointerMoved(pos), egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed: true, modifiers: egui::Modifiers::NONE }]);
        let _ = frame_ev(ctx, st, vec![egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed: false, modifiers: egui::Modifiers::NONE }]);
    }

    #[test]
    fn state_evaluates_the_probe_tm_from_the_fields() {
        let mut st = ProbeState::new("");
        assert_eq!(st.eval().unwrap_err(), "Enter a probe sequence.");
        // lower case, spaces and digits are ignored
        st.seq = "acgt acgt 1 acgt\nacgt acgt".into();
        let r = st.eval().unwrap();
        assert_eq!((r.length, r.gc_pct), (20, 50.0));
        assert!((r.tm - 63.2529).abs() < 1e-3, "{}", r.tm);
        assert!(r.warnings.is_empty());
        // 10 % mismatches subtract 10 °C from the Baldino and guessmer equations
        st.mismatch = "10".into();
        assert!((st.eval().unwrap().tm - 53.2529).abs() < 1e-3);
        st.model = ProbeTmModel::Guessmer;
        assert!((st.eval().unwrap().tm - 62.0029).abs() < 1e-3);
        st.model = ProbeTmModel::Wallace;
        st.na = "1".into();
        let r = st.eval().unwrap();
        assert_eq!(r.tm, 60.0);
        assert_eq!(r.warnings, vec![ProbeWarning::WallaceMismatch]);
        // bad entries are reported
        st.seq = "ACGTX".into();
        assert_eq!(st.eval().unwrap_err(), "Enter a DNA sequence of A, C, G and T.");
        st.seq = "ACGTACGTACGTACGTACGT".into();
        st.na = "0".into();
        assert_eq!(st.eval().unwrap_err(), "Enter a Na⁺ concentration above zero.");
        st.na = "x".into();
        assert_eq!(st.eval().unwrap_err(), "Enter a Na⁺ concentration above zero.");
    }

    #[test]
    fn the_calculator_shows_tm_and_the_hybridization_and_wash_temperatures() {
        let ctx = test_ctx();
        let mut st = ProbeState::new("ACGTACGTACGTACGTACGT");
        let _ = frame(&ctx, &mut st);
        let all = texts(&frame(&ctx, &mut st).shapes);
        for want in [
            "Hybridization Calculator",
            "Probe sequence (5′→3′)",
            "Na⁺ (M)",
            "Mismatches (%)",
            "Equation",
            "Item",
            "Value",
            "Notes",
            "Length",
            "20 nt",
            "G+C content",
            "50.0 %",
            "Tm",
            "63.3 °C",
            "Hybridize at",
            "51.3–58.3 °C",
            "5–12 °C below Tm",
            "Wash at",
            "58.3 °C",
            "5 °C below Tm",
            "Bolton–McCarthy / Baldino",
        ] {
            assert!(all.iter().any(|t| t == want), "{} in {:?}", want, all);
        }
        // the default values are inside every stated limit: no warning rows
        assert!(!all.iter().any(|t| t.starts_with("The Bolton–McCarthy equation")), "{:?}", all);
        assert!(!all.iter().any(|t| t.starts_with("The equation is stated")), "{:?}", all);
        // Guessmer: 72.0 °C; Wallace at 0.5 M warns about the ionic strength
        st.model = ProbeTmModel::Guessmer;
        let all = texts(&frame(&ctx, &mut st).shapes);
        assert!(all.iter().any(|t| t == "72.0 °C"), "{:?}", all);
        assert!(all.iter().any(|t| t == "60.0–67.0 °C"), "{:?}", all);
        assert!(all.iter().any(|t| t == "67.0 °C"), "{:?}", all);
        assert!(!all.iter().any(|t| t.starts_with("The guessmer formula")), "{:?}", all);
        st.model = ProbeTmModel::Wallace;
        let all = texts(&frame(&ctx, &mut st).shapes);
        assert!(all.iter().any(|t| t == "60.0 °C"), "{:?}", all);
        assert!(all.iter().any(|t| t == "48.0–55.0 °C"), "{:?}", all);
        assert!(all.iter().any(|t| t == "55.0 °C"), "{:?}", all);
        assert!(all.iter().any(|t| t == "Wallace rule"), "{:?}", all);
        assert!(all.iter().any(|t| t == "The Wallace rule assumes high ionic strength (1 M NaCl or 6× SSC)."), "{:?}", all);
        // 1 M Na⁺ is the Wallace solvent; mismatches are not part of the rule
        st.na = "1".into();
        st.mismatch = "10".into();
        let all = texts(&frame(&ctx, &mut st).shapes);
        assert!(!all.iter().any(|t| t.starts_with("The Wallace rule assumes high ionic strength")), "{:?}", all);
        assert!(all.iter().any(|t| t == "The Wallace rule assumes a perfect duplex and makes no allowance for mismatches."), "{:?}", all);
        // a short, G+C-rich probe on the Baldino equation: length and G+C warnings only where stated
        st.model = ProbeTmModel::Baldino;
        st.na = "1".into();
        st.mismatch = "0".into();
        st.seq = "GGCCGGCCGGCCGGCCAAAA".into();
        let all = texts(&frame(&ctx, &mut st).shapes);
        assert!(all.iter().any(|t| t == "80.0 %"), "{:?}", all);
        assert!(all.iter().any(|t| t == "The Bolton–McCarthy equation is stated for Na⁺ concentrations of 0.5 M or less."), "{:?}", all);
        assert!(all.iter().any(|t| t == "The equation is stated for a G+C content between 30 % and 70 %."), "{:?}", all);
        // a 14-mer on the Wallace rule is outside the 15–20 nt range
        st.model = ProbeTmModel::Wallace;
        st.na = "1".into();
        st.seq = "ACGTACGTACGTAC".into();
        let all = texts(&frame(&ctx, &mut st).shapes);
        assert!(all.iter().any(|t| t == "The Wallace rule applies to perfect duplexes 15–20 nucleotides long."), "{:?}", all);
        // bad entries are reported instead of a result
        st.seq = "ACGTX".into();
        let all = texts(&frame(&ctx, &mut st).shapes);
        assert!(all.iter().any(|t| t == "Enter a DNA sequence of A, C, G and T."), "{:?}", all);
        st.seq = "".into();
        let all = texts(&frame(&ctx, &mut st).shapes);
        assert!(all.iter().any(|t| t == "Enter a probe sequence."), "{:?}", all);
    }

    #[test]
    fn the_equation_combo_switches_the_model() {
        let ctx = test_ctx();
        let mut st = ProbeState::new("ACGTACGTACGTACGTACGT");
        let _ = frame(&ctx, &mut st);
        let out = frame(&ctx, &mut st);
        // the label appears twice (the combo and the Tm note): the combo is the upper one
        let mut matches = text_centers(&out.shapes, "Bolton–McCarthy / Baldino");
        assert_eq!(matches.len(), 2, "combo text and Tm note: {:?}", matches);
        matches.sort_by(|a, b| a.y.total_cmp(&b.y));
        click(&ctx, &mut st, matches[0]);
        let out = frame(&ctx, &mut st);
        let pos = text_center(&out.shapes, "Guessmer (Hall et al.)").expect("the Guessmer entry is drawn in the open list");
        click(&ctx, &mut st, pos);
        assert_eq!(st.model, ProbeTmModel::Guessmer);
        let all = texts(&frame(&ctx, &mut st).shapes);
        assert!(all.iter().any(|t| t == "72.0 °C"), "{:?}", all);
    }
}
