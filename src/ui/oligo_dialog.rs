//! Oligo Calculator dialog: molecular mass, pmol per µg and resuspension volume of an
//! oligonucleotide. The numbers come from the pure [`genecraft::oligo`] module; this dialog only
//! edits the sequence, the amount and the target concentration and lays the result out as a
//! small table.

use super::dialogs::{field_label, modal, status_box};
use super::theme;
use super::Action;
use eframe::egui::{self, RichText, Ui};
use genecraft::i18n::{t, tf};
use genecraft::oligo::{self, OligoStats};
use genecraft::recipe::fmt_ul;
use genecraft::sequtil::fmt_int;

#[derive(Clone, Debug)]
pub struct OligoState {
    /// Oligonucleotide sequence, 5′→3′ (pasted DNA; spaces and digits are ignored).
    pub seq: String,
    /// Amount of the dry oligonucleotide, nmol.
    pub nmol: String,
    /// Target concentration of the stock, µM.
    pub target: String,
}

impl OligoState {
    pub fn new(seq: &str) -> Self {
        OligoState { seq: seq.to_string(), nmol: "25".to_string(), target: "100".to_string() }
    }

    /// The oligo stats for the entered parameters (error text already translated).
    pub fn eval(&self) -> Result<OligoStats, String> {
        let bases = oligo::parse_oligo(&self.seq).map_err(|e| t(e).to_string())?;
        oligo::oligo_stats(&bases, parse_num(&self.nmol), parse_num(&self.target)).map_err(|e| t(e).to_string())
    }
}

fn parse_num(s: &str) -> f64 {
    s.trim().replace(',', "").parse::<f64>().ok().filter(|v| v.is_finite()).unwrap_or(f64::NAN)
}

pub fn oligo_dialog(ctx: &egui::Context, st: &mut OligoState, _actions: &mut Vec<Action>) -> bool {
    let mut closed = false;
    let (_, xclosed) = modal(ctx, "oligo_dialog", t("Oligo Calculator"), 660.0, |ui| {
        ui.horizontal(|ui| {
            field_label(ui, t("Oligo sequence (5′→3′)"));
            theme::text_edit(ui, &mut st.seq, "ACGT…", 380.0);
        });
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            field_label(ui, t("Amount (nmol)"));
            theme::text_edit(ui, &mut st.nmol, "25", 56.0);
            ui.add_space(12.0);
            field_label(ui, t("Target concentration (µM)"));
            theme::text_edit(ui, &mut st.target, "100", 56.0);
        });
        ui.add_space(8.0);
        match st.eval() {
            Ok(r) => {
                egui::Grid::new("oligo_grid").num_columns(3).spacing([26.0, 4.0]).show(ui, |ui| {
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
                    row(
                        ui,
                        t("Molecular mass").to_string(),
                        tf("{} Da", &[&fmt_int(r.mw.round() as usize)]),
                        t("313·A + 304·T + 289·C + 329·G").to_string(),
                    );
                    row(ui, t("pmol per µg").to_string(), format!("{:.1} pmol/µg", r.pmol_per_ug), String::new());
                    row(
                        ui,
                        t("Mass").to_string(),
                        format!("{:.1} µg", r.mass_ug),
                        tf("for {} nmol", &[&fmt_ul(parse_num(&st.nmol))]),
                    );
                    row(
                        ui,
                        t("Resuspension volume").to_string(),
                        format!("{} µL", fmt_ul(r.resuspend_ul)),
                        tf("for {} µM", &[&fmt_ul(parse_num(&st.target))]),
                    );
                });
            }
            Err(e) => status_box(ui, false, t("Oligo Calculator"), &[e]),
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

    fn frame(ctx: &egui::Context, st: &mut OligoState) -> egui::FullOutput {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::Vec2::new(1280.0, 900.0))),
            ..Default::default()
        };
        ctx.run(input, |ctx| {
            let mut actions: Vec<Action> = Vec::new();
            let _ = oligo_dialog(ctx, st, &mut actions);
        })
    }

    #[test]
    fn state_evaluates_mass_and_resuspension_from_the_fields() {
        let mut st = OligoState::new("");
        assert_eq!(st.eval().unwrap_err(), "Enter an oligo sequence.");
        st.seq = "acgt acgt 1 acgt\nacgt acgt".into();
        let r = st.eval().unwrap();
        assert_eq!((r.length, r.gc_pct), (20, 50.0));
        assert!((r.mw - 6179.0).abs() < 1e-9);
        assert!((r.mass_ug - 154.475).abs() < 1e-9);
        assert!((r.resuspend_ul - 250.0).abs() < 1e-9);
        // 10 nmol in 50 µM → 200 µL
        st.nmol = "10".into();
        st.target = "50".into();
        let r = st.eval().unwrap();
        assert!((r.resuspend_ul - 200.0).abs() < 1e-9);
        assert!((r.mass_ug - 61.79).abs() < 1e-9);
        // bad entries are reported
        st.seq = "ACGTX".into();
        assert_eq!(st.eval().unwrap_err(), "Enter a DNA sequence of A, C, G and T.");
        st.seq = "ACGTACGTACGTACGTACGT".into();
        st.nmol = "0".into();
        assert_eq!(st.eval().unwrap_err(), "Enter the oligo amount in nmol.");
        st.nmol = "25".into();
        st.target = "".into();
        assert_eq!(st.eval().unwrap_err(), "Enter a target concentration above zero.");
    }

    #[test]
    fn the_dialog_shows_mass_and_the_resuspension_volume() {
        let ctx = test_ctx();
        let mut st = OligoState::new("ACGTACGTACGTACGTACGT");
        let _ = frame(&ctx, &mut st);
        let all = texts(&frame(&ctx, &mut st).shapes);
        for want in [
            "Oligo Calculator",
            "Oligo sequence (5′→3′)",
            "Amount (nmol)",
            "Target concentration (µM)",
            "Item",
            "Value",
            "Notes",
            "Length",
            "20 nt",
            "G+C content",
            "50.0 %",
            "Molecular mass",
            "6,179 Da",
            "313·A + 304·T + 289·C + 329·G",
            "pmol per µg",
            "161.8 pmol/µg",
            "Mass",
            "154.5 µg",
            "for 25 nmol",
            "Resuspension volume",
            "250 µL",
            "for 100 µM",
        ] {
            assert!(all.iter().any(|t| t == want), "{} in {:?}", want, all);
        }
        // 100 nmol in 50 µM: 2000 µL and 617.9 µg
        st.nmol = "100".into();
        st.target = "50".into();
        let all = texts(&frame(&ctx, &mut st).shapes);
        for want in ["617.9 µg", "for 100 nmol", "2000 µL", "for 50 µM"] {
            assert!(all.iter().any(|t| t == want), "{} in {:?}", want, all);
        }
        // bad entries are reported instead of a result
        st.seq = "".into();
        let all = texts(&frame(&ctx, &mut st).shapes);
        assert!(all.iter().any(|t| t == "Enter an oligo sequence."), "{:?}", all);
        st.seq = "ACGTACGTACGTACGTACGT".into();
        st.target = "0".into();
        let all = texts(&frame(&ctx, &mut st).shapes);
        assert!(all.iter().any(|t| t == "Enter a target concentration above zero."), "{:?}", all);
    }
}
