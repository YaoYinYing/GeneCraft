//! Reaction Setup dialog: bench recipes for the PCR master mix, the ligation reaction and an
//! agarose gel.
//!
//! The numbers come from the pure [`genecraft::recipe`] module; this dialog only edits the
//! inputs (volumes, reaction count, overage, DNA lengths and concentrations, fragment sizes and
//! gel volume) and lays the recipe out as a pipetting table.

use super::dialogs::{field_label, modal, status_box};
use super::theme;
use super::Action;
use eframe::egui::{self, RichText, Stroke, Ui};
use genecraft::i18n::{t, tf};
use genecraft::model::DnaDoc;
use genecraft::recipe::{self, AgaroseGelInput, AgaroseGelRecipe, GelBuffer, GelWarning, LigationInput, LigationRecipe, PcrMix};
use genecraft::sequtil::fmt_int;

/// Reaction volumes offered on the PCR tab, µL.
pub const PCR_VOLUMES: [f64; 3] = [20.0, 25.0, 50.0];
/// Insert : vector molar ratios offered on the ligation tab.
pub const RATIOS: [f64; 4] = [1.0, 3.0, 5.0, 8.0];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum RecipeTab {
    Pcr,
    Ligation,
    AgaroseGel,
}

pub struct RecipeState {
    pub tab: RecipeTab,
    pub pcr_volume_idx: usize,
    pub pcr_reactions: String,
    pub pcr_overage: String,
    pub vec_bp: String,
    pub ins_bp: String,
    pub vec_ng: String,
    pub ratio_idx: usize,
    pub vec_stock: String,
    pub ins_stock: String,
    pub lig_vol: String,
    /// Agarose gel tab: fragment sizes to resolve, gel volume, buffer and electrode spacing.
    pub min_bp: String,
    pub max_bp: String,
    pub gel_ml: String,
    pub gel_buffer: GelBuffer,
    pub electrode_cm: String,
}

impl RecipeState {
    pub fn new(doc: Option<&DnaDoc>) -> Self {
        RecipeState {
            tab: RecipeTab::Pcr,
            pcr_volume_idx: 1,
            pcr_reactions: "1".to_string(),
            pcr_overage: "10".to_string(),
            // the open document is usually the vector of the next ligation
            vec_bp: doc.map(|d| d.len()).filter(|n| *n > 0).map(|n| n.to_string()).unwrap_or_else(|| "5000".to_string()),
            ins_bp: "1000".to_string(),
            vec_ng: "50".to_string(),
            ratio_idx: 1,
            vec_stock: "50".to_string(),
            ins_stock: "50".to_string(),
            lig_vol: "20".to_string(),
            min_bp: "500".to_string(),
            max_bp: "3000".to_string(),
            gel_ml: "50".to_string(),
            gel_buffer: GelBuffer::Tae,
            electrode_cm: "20".to_string(),
        }
    }

    pub fn pcr_volume(&self) -> f64 {
        PCR_VOLUMES[self.pcr_volume_idx.min(PCR_VOLUMES.len() - 1)]
    }

    pub fn ratio(&self) -> f64 {
        RATIOS[self.ratio_idx.min(RATIOS.len() - 1)]
    }

    /// The PCR master mix for the entered parameters (error text already translated).
    pub fn pcr_mix(&self) -> Result<PcrMix, String> {
        let reactions: usize = self
            .pcr_reactions
            .trim()
            .parse()
            .map_err(|_| t("Enter the number of reactions.").to_string())?;
        let overage = parse_num(&self.pcr_overage);
        recipe::pcr_master_mix(self.pcr_volume(), reactions, if overage.is_finite() { overage } else { 0.0 }).map_err(|e| t(e).to_string())
    }

    /// The ligation recipe for the entered parameters (error text already translated).
    pub fn ligation(&self) -> Result<LigationRecipe, String> {
        let input = LigationInput {
            vector_bp: parse_bp(&self.vec_bp),
            insert_bp: parse_bp(&self.ins_bp),
            vector_ng: parse_num(&self.vec_ng),
            ratio: self.ratio(),
            vector_stock: parse_num(&self.vec_stock),
            insert_stock: parse_num(&self.ins_stock),
            reaction_ul: parse_num(&self.lig_vol),
        };
        recipe::ligation_setup(&input).map_err(|e| t(e).to_string())
    }

    /// The agarose gel recipe for the entered parameters (error text already translated).
    pub fn agarose_gel(&self) -> Result<AgaroseGelRecipe, String> {
        let input = AgaroseGelInput {
            min_bp: parse_u32(&self.min_bp),
            max_bp: parse_u32(&self.max_bp),
            gel_ml: parse_num(&self.gel_ml),
            buffer: self.gel_buffer,
            electrode_cm: parse_num(&self.electrode_cm),
        };
        recipe::agarose_gel(&input).map_err(|e| t(e).to_string())
    }
}

fn parse_num(s: &str) -> f64 {
    s.trim().replace(',', "").parse::<f64>().ok().filter(|v| v.is_finite()).unwrap_or(f64::NAN)
}

fn parse_bp(s: &str) -> usize {
    s.trim().replace(',', "").parse::<usize>().unwrap_or(0)
}

fn parse_u32(s: &str) -> u32 {
    s.trim().replace(',', "").parse::<u32>().unwrap_or(0)
}

/// A DNA amount or concentration: at most two decimals, no trailing zeros.
fn fmt_ng(v: f64) -> String {
    let s = format!("{:.2}", v);
    let s = s.trim_end_matches('0').trim_end_matches('.');
    s.to_string()
}

fn tab_button(ui: &mut Ui, label: &str, selected: bool) -> bool {
    let text = RichText::new(label).size(12.5).color(if selected { theme::ACCENT_DARK() } else { theme::TEXT_MUTED() });
    let btn = egui::Button::new(text)
        .fill(if selected { theme::ACCENT_SOFT() } else { theme::BG_PANEL() })
        .stroke(Stroke::new(1.0_f32, if selected { theme::ACCENT() } else { theme::BORDER_SOFT() }))
        .corner_radius(6);
    ui.add(btn).clicked() && !selected
}

fn header(ui: &mut Ui, cols: &[&str]) {
    for c in cols {
        ui.label(RichText::new(*c).size(11.0).color(theme::TEXT_MUTED()));
    }
    ui.end_row();
}

fn pcr_tab(ui: &mut Ui, st: &mut RecipeState) {
    ui.add(
        egui::Label::new(
            RichText::new(t("Volumes for a standard PCR: 1× buffer, 0.2 mM of each dNTP, 0.4 µM of each primer and 1.25 U polymerase per 25 µL; the template DNA is added to each tube separately."))
                .size(11.5)
                .color(theme::TEXT_MUTED()),
        )
        .wrap(),
    );
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        field_label(ui, t("Reaction volume"));
        egui::ComboBox::from_id_salt("recipe_pcr_volume")
            .width(86.0)
            .selected_text(RichText::new(tf("{} µL", &[&recipe::fmt_ul(st.pcr_volume())])).size(12.0))
            .show_ui(ui, |ui| {
                for (i, v) in PCR_VOLUMES.iter().enumerate() {
                    ui.selectable_value(&mut st.pcr_volume_idx, i, RichText::new(tf("{} µL", &[&recipe::fmt_ul(*v)])).size(12.0));
                }
            });
        ui.add_space(12.0);
        field_label(ui, t("Reactions"));
        theme::text_edit(ui, &mut st.pcr_reactions, "1", 46.0);
        ui.add_space(12.0);
        field_label(ui, t("Overage (%)"));
        theme::text_edit(ui, &mut st.pcr_overage, "10", 46.0);
    });
    ui.add_space(8.0);
    match st.pcr_mix() {
        Ok(m) => {
            egui::Grid::new("recipe_pcr_grid").num_columns(3).spacing([26.0, 4.0]).show(ui, |ui| {
                header(ui, &[&t("Component"), &t("Per reaction"), &tf("Total for {} reactions", &[&recipe::fmt_ul(m.mix_reactions)])]);
                for c in &m.components {
                    let color = if c.separate { theme::TEXT_FAINT() } else { theme::TEXT() };
                    ui.label(RichText::new(t(c.name)).size(12.0).color(color));
                    ui.label(RichText::new(format!("{} µL", recipe::fmt_ul(c.per_rxn))).monospace().size(12.0).color(color));
                    let total = if c.separate {
                        tf("{} µL (one per tube)", &[&recipe::fmt_ul(c.total)])
                    } else {
                        format!("{} µL", recipe::fmt_ul(c.total))
                    };
                    ui.label(RichText::new(total).monospace().size(12.0).color(color));
                    ui.end_row();
                }
            });
            ui.add_space(8.0);
            let mut lines = vec![
                tf(
                    "Pipette {} µL of the master mix into each tube, then add {} µL of template DNA.",
                    &[&recipe::fmt_ul(m.mix_per_rxn), &recipe::fmt_ul(recipe::TEMPLATE_UL)],
                ),
                tf(
                    "Master mix total: {} µL ({} reactions + {}% overage = {} reactions).",
                    &[&recipe::fmt_ul(m.mix_total), &m.reactions.to_string(), &recipe::fmt_ul(m.overage_pct), &recipe::fmt_ul(m.mix_reactions)],
                ),
            ];
            if !m.small.is_empty() {
                let list: Vec<String> = m.small.iter().map(|(n, v)| format!("{} {} µL", t(n), recipe::fmt_ul(*v))).collect();
                lines.push(tf(
                    "Below 1 µL per reaction: {}. Prepare the master mix as a whole instead of tube by tube.",
                    &[&list.join(", ")],
                ));
            }
            status_box(ui, true, t("PCR Master Mix"), &lines);
        }
        Err(e) => status_box(ui, false, t("PCR Master Mix"), &[e]),
    }
}

fn ligation_tab(ui: &mut Ui, st: &mut RecipeState) {
    ui.add(
        egui::Label::new(
            RichText::new(t(
                "A T4 DNA ligase reaction: vector and insert DNA at the chosen insert : vector molar ratio, 10× ligase buffer, ligase, water to volume. One base pair of double-stranded DNA counts as 660 g/mol.",
            ))
            .size(11.5)
            .color(theme::TEXT_MUTED()),
        )
        .wrap(),
    );
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        field_label(ui, t("Vector length (bp)"));
        theme::text_edit(ui, &mut st.vec_bp, "5000", 64.0);
        ui.add_space(10.0);
        field_label(ui, t("Insert length (bp)"));
        theme::text_edit(ui, &mut st.ins_bp, "1000", 64.0);
        ui.add_space(10.0);
        field_label(ui, t("Vector DNA (ng)"));
        theme::text_edit(ui, &mut st.vec_ng, "50", 52.0);
    });
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        field_label(ui, t("Insert : vector molar ratio"));
        egui::ComboBox::from_id_salt("recipe_ratio")
            .width(70.0)
            .selected_text(RichText::new(tf("{} : 1", &[&recipe::fmt_ul(st.ratio())])).size(12.0))
            .show_ui(ui, |ui| {
                for (i, r) in RATIOS.iter().enumerate() {
                    ui.selectable_value(&mut st.ratio_idx, i, RichText::new(tf("{} : 1", &[&recipe::fmt_ul(*r)])).size(12.0));
                }
            });
        ui.add_space(10.0);
        field_label(ui, t("Vector stock (ng/µL)"));
        theme::text_edit(ui, &mut st.vec_stock, "50", 52.0);
        ui.add_space(10.0);
        field_label(ui, t("Insert stock (ng/µL)"));
        theme::text_edit(ui, &mut st.ins_stock, "50", 52.0);
        ui.add_space(10.0);
        field_label(ui, t("Reaction volume (µL)"));
        theme::text_edit(ui, &mut st.lig_vol, "20", 46.0);
    });
    ui.add_space(8.0);
    match st.ligation() {
        Ok(r) => {
            let vec_bp = parse_bp(&st.vec_bp);
            let ins_bp = parse_bp(&st.ins_bp);
            let vol = format!("{} µL", recipe::fmt_ul(r.reaction_ul));
            egui::Grid::new("recipe_lig_grid").num_columns(3).spacing([26.0, 4.0]).show(ui, |ui| {
                header(ui, &[&t("Component"), &t("Volume"), &t("DNA")]);
                let row = |ui: &mut Ui, name: String, v: String, dna: String| {
                    ui.label(RichText::new(name).size(12.0).color(theme::TEXT()));
                    ui.label(RichText::new(v).monospace().size(12.0).color(theme::TEXT()));
                    ui.label(RichText::new(dna).monospace().size(12.0).color(theme::TEXT_MUTED()));
                    ui.end_row();
                };
                row(ui, tf("Vector DNA ({} bp)", &[&fmt_int(vec_bp)]), format!("{} µL", recipe::fmt_ul(r.vector_ul)), format!("{} ng", fmt_ng(r.vector_ng)));
                row(ui, tf("Insert DNA ({} bp)", &[&fmt_int(ins_bp)]), format!("{} µL", recipe::fmt_ul(r.insert_ul)), format!("{} ng", fmt_ng(r.insert_ng)));
                row(ui, t("10× T4 DNA ligase buffer").to_string(), format!("{} µL", recipe::fmt_ul(r.buffer_ul)), String::new());
                row(ui, t("T4 DNA ligase (400 U/µL)").to_string(), format!("{} µL", recipe::fmt_ul(r.ligase_ul)), String::new());
                let water = if r.overfill_ul > 0.0 { t("none: the DNA overfills the reaction").to_string() } else { format!("{} µL", recipe::fmt_ul(r.water_ul)) };
                row(ui, t("Nuclease-free water").to_string(), water, tf("to {}", &[&vol]));
            });
            ui.add_space(8.0);
            let mut lines = vec![
                tf("Vector DNA: {} ng = {} pmol", &[&fmt_ng(r.vector_ng), &recipe::fmt_pmol(r.vector_pmol)]),
                tf("Insert DNA: {} ng = {} pmol ({} × molar excess)", &[&fmt_ng(r.insert_ng), &recipe::fmt_pmol(r.insert_pmol), &recipe::fmt_ul(st.ratio())]),
            ];
            if let Some(c) = r.vector_dilute_to {
                lines.push(tf(
                    "The vector volume is below 1 µL: dilute the vector stock to about {} ng/µL so that 1 µL delivers {} ng.",
                    &[&fmt_ng(c), &fmt_ng(r.vector_ng)],
                ));
            }
            if let Some(c) = r.insert_dilute_to {
                lines.push(tf(
                    "The insert volume is below 1 µL: dilute the insert stock to about {} ng/µL so that 1 µL delivers {} ng.",
                    &[&fmt_ng(c), &fmt_ng(r.insert_ng)],
                ));
            }
            let over = r.overfill_ul > 0.0;
            if over {
                lines.push(tf(
                    "The DNA, buffer and ligase exceed the reaction volume by {} µL: use more concentrated stocks, less vector DNA or a larger reaction volume.",
                    &[&recipe::fmt_ul(r.overfill_ul)],
                ));
            }
            status_box(ui, !over, t("Ligation Recipe"), &lines);
        }
        Err(e) => status_box(ui, false, t("Ligation Recipe"), &[e]),
    }
}

/// An amber warning line with the same icon the PCR diagnostics use.
fn warning_row(ui: &mut Ui, text: &str) {
    ui.add_space(4.0);
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 5.0;
        let (ir, _) = ui.allocate_exact_size(egui::Vec2::splat(13.0), egui::Sense::hover());
        super::icons::paint(ui.painter(), egui::Rect::from_center_size(ir.center(), egui::Vec2::splat(13.0)), super::icons::Icon::Warning, theme::AMBER());
        ui.add(egui::Label::new(RichText::new(text).size(11.0).color(theme::AMBER())).wrap());
    });
}

/// Translates a gel warning; `pct` is the recommended percentage and `range` its resolution range.
fn gel_warning_text(w: GelWarning, r: &AgaroseGelRecipe, pct: &str) -> String {
    let lo = fmt_int(r.range_bp.0 as usize);
    let hi = fmt_int(r.range_bp.1 as usize);
    match w {
        GelWarning::NotCovered => tf(
            "No single agarose percentage resolves both fragment sizes: {} % resolves {}–{} bp — run two gels, or accept poor resolution at one end.",
            &[pct, &lo, &hi],
        ),
        GelWarning::AboveRange => t("Fragments longer than about 60 kb do not separate in standard agarose gels — use pulsed-field gel electrophoresis.").to_string(),
        GelWarning::BelowRange => t("Fragments shorter than about 100 bp are better resolved on polyacrylamide gels.").to_string(),
        GelWarning::Fragile => tf(
            "A {} % agarose gel is fragile: pour it on a supporting 1 % agarose gel without wells, or handle it with care.",
            &[pct],
        ),
        GelWarning::Borate => t("Borate in TBE inhibits ligation and glass-bead DNA purification — use TAE when fragments will be recovered from the gel or ligated.").to_string(),
    }
}

fn agarose_tab(ui: &mut Ui, st: &mut RecipeState) {
    ui.add(
        egui::Label::new(
            RichText::new(t(
                "Cast and run a horizontal agarose gel: the agarose percentage for the fragment sizes (Sambrook & Russell, Table 5-5), the gel mix, ethidium bromide, loading buffer and running voltage.",
            ))
            .size(11.5)
            .color(theme::TEXT_MUTED()),
        )
        .wrap(),
    );
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        field_label(ui, t("Smallest band (bp)"));
        theme::text_edit(ui, &mut st.min_bp, "500", 56.0);
        field_label(ui, t("Largest band (bp)"));
        theme::text_edit(ui, &mut st.max_bp, "3000", 56.0);
        ui.add_space(10.0);
        field_label(ui, t("Gel volume (mL)"));
        theme::text_edit(ui, &mut st.gel_ml, "50", 46.0);
        ui.add_space(10.0);
        field_label(ui, t("Buffer"));
        egui::ComboBox::from_id_salt("recipe_gel_buffer")
            .width(110.0)
            .selected_text(RichText::new(t(st.gel_buffer.name())).size(12.0))
            .show_ui(ui, |ui| {
                for b in GelBuffer::ALL {
                    ui.selectable_value(&mut st.gel_buffer, b, RichText::new(t(b.name())).size(12.0));
                }
            });
    });
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        field_label(ui, t("Electrode spacing (cm)"));
        theme::text_edit(ui, &mut st.electrode_cm, "20", 46.0);
        ui.add_space(10.0);
        ui.add(
            egui::Label::new(
                RichText::new(t("Gel 3–5 mm thick: a 7 × 10 cm tray takes about 20–35 mL, a 15 × 15 cm tray about 70–110 mL."))
                    .size(11.0)
                    .color(theme::TEXT_FAINT()),
            )
            .wrap(),
        );
    });
    ui.add_space(8.0);
    match st.agarose_gel() {
        Ok(r) => {
            let pct = format!("{:.1}", r.percent);
            let range_lo = fmt_int(r.range_bp.0 as usize);
            let range_hi = fmt_int(r.range_bp.1 as usize);
            egui::Grid::new("recipe_gel_grid").num_columns(3).spacing([26.0, 4.0]).show(ui, |ui| {
                header(ui, &[&t("Component"), &t("Amount"), &t("Notes")]);
                let row = |ui: &mut Ui, name: String, amount: String, note: String| {
                    ui.label(RichText::new(name).size(12.0).color(theme::TEXT()));
                    ui.label(RichText::new(amount).monospace().size(12.0).color(theme::TEXT()));
                    ui.label(RichText::new(note).size(11.0).color(theme::TEXT_MUTED()));
                    ui.end_row();
                };
                row(
                    ui,
                    t("Agarose powder").to_string(),
                    format!("{} g", recipe::fmt_ul(r.agarose_g)),
                    tf("{} % (w/v) · resolves {}–{} bp", &[&pct, &range_lo, &range_hi]),
                );
                row(
                    ui,
                    t(r.buffer.stock_name()).to_string(),
                    format!("{} mL", recipe::fmt_ul(r.stock_ml)),
                    tf("diluted to {} mL with water (1× working buffer)", &[&recipe::fmt_ul(r.gel_ml)]),
                );
                row(ui, t("Water").to_string(), format!("{} mL", recipe::fmt_ul(r.water_ml)), String::new());
                row(
                    ui,
                    t("Ethidium bromide (10 mg/mL)").to_string(),
                    format!("{} µL", recipe::fmt_ul(r.etbr_ul)),
                    tf("{} µg/mL final · add at 55 °C", &[&recipe::fmt_ul(recipe::ETBR_WORKING_UG_ML)]),
                );
            });
            ui.add_space(8.0);
            let mut lines = vec![
                t("Heat the agarose suspension until no translucent specks remain (use a flask at least twice the buffer volume), cool to 55 °C, add the ethidium bromide, pour a 3–5 mm thick gel and let it set for 30–45 min at room temperature.").to_string(),
                t("Cover the set gel with 1× running buffer to a depth of about 1 mm; use the same batch of buffer in the tank and in the gel.").to_string(),
                tf(
                    "Run at 1–5 V/cm measured between the electrodes: {}–{} V at {} cm spacing ({} V = 5 V/cm).",
                    &[&recipe::fmt_ul(r.volts_low), &recipe::fmt_ul(r.volts_high), &recipe::fmt_ul(r.electrode_cm), &recipe::fmt_ul(r.volts_high)],
                ),
            ];
            if parse_u32(&st.max_bp) > 2000 {
                lines.push(t("For fragments over 2 kb stay near the low end of the 1–5 V/cm range — high voltage makes large fragments trail and smear.").to_string());
            }
            lines.push(tf(
                "Add 0.2 volumes of 6× loading buffer to each sample ({} µL per {} µL sample); a 1.5 × 0.5 × 0.15 cm slot holds about 40 µL.",
                &["2", "10"],
            ));
            lines.push(t("Load size standards on both sides of the gel; do not load more than 500 ng of DNA in a 0.5-cm-wide band.").to_string());
            lines.push(t("Bromophenol blue migrates with about 300 bp and xylene cyanol with about 4 kb linear double-stranded DNA in 0.5× TBE (0.5–1.4 % gels).").to_string());
            lines.push(t("Ethidium bromide shows about 2–10 ng per band; SYBR Gold detects as little as 20 pg and is added after the run, not to the molten gel.").to_string());
            lines.push(t(r.buffer.stock_recipe()).to_string());
            status_box(ui, true, t("Agarose Gel Recipe"), &lines);
            for w in &r.warnings {
                warning_row(ui, &gel_warning_text(*w, &r, &pct));
            }
        }
        Err(e) => status_box(ui, false, t("Agarose Gel Recipe"), &[e]),
    }
}

pub fn recipe_dialog(ctx: &egui::Context, st: &mut RecipeState, _actions: &mut Vec<Action>) -> bool {
    let mut closed = false;
    let (_, xclosed) = modal(ctx, "recipe_dialog", t("Reaction Setup"), 720.0, |ui| {
        ui.horizontal(|ui| {
            if tab_button(ui, t("PCR master mix"), st.tab == RecipeTab::Pcr) {
                st.tab = RecipeTab::Pcr;
            }
            if tab_button(ui, t("Ligation"), st.tab == RecipeTab::Ligation) {
                st.tab = RecipeTab::Ligation;
            }
            if tab_button(ui, t("Agarose gel"), st.tab == RecipeTab::AgaroseGel) {
                st.tab = RecipeTab::AgaroseGel;
            }
        });
        ui.add_space(8.0);
        match st.tab {
            RecipeTab::Pcr => pcr_tab(ui, st),
            RecipeTab::Ligation => ligation_tab(ui, st),
            RecipeTab::AgaroseGel => agarose_tab(ui, st),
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
    use genecraft::model::Topology;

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

    fn frame_ev(ctx: &egui::Context, st: &mut RecipeState, events: Vec<egui::Event>) -> egui::FullOutput {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::Vec2::new(1280.0, 900.0))),
            events,
            ..Default::default()
        };
        ctx.run(input, |ctx| {
            let mut actions: Vec<Action> = Vec::new();
            let _ = recipe_dialog(ctx, st, &mut actions);
        })
    }

    fn frame(ctx: &egui::Context, st: &mut RecipeState) -> egui::FullOutput {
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

    #[test]
    fn state_prefills_the_vector_from_the_open_document() {
        let mut doc = DnaDoc::new(1, "pBAD30.gb", vec![b'A'; 4923]);
        doc.topology = Topology::Circular;
        let st = RecipeState::new(Some(&doc));
        assert_eq!(st.vec_bp, "4923");
        assert_eq!(st.ins_bp, "1000");
        assert_eq!(st.pcr_volume(), 25.0);
        assert_eq!(st.ratio(), 3.0);
        assert_eq!(st.tab, RecipeTab::Pcr);
        // no document: the usual plasmid size
        assert_eq!(RecipeState::new(None).vec_bp, "5000");
        // the entered values drive the recipes
        let mut st = RecipeState::new(None);
        st.pcr_reactions = "4".into();
        st.pcr_overage = "10".into();
        let m = st.pcr_mix().unwrap();
        assert_eq!(m.reactions, 4);
        assert_eq!(m.mix_total, 105.6);
        st.pcr_reactions = "x".into();
        assert!(st.pcr_mix().unwrap_err().contains("number of reactions"));
        st.pcr_reactions = "0".into();
        assert!(st.pcr_mix().is_err());
        let mut st = RecipeState::new(None);
        st.vec_bp = "4923".into();
        st.ins_bp = "140".into();
        let r = st.ligation().unwrap();
        assert!((r.insert_ng - 4.2657).abs() < 1e-3, "{}", r.insert_ng);
        assert_eq!(r.vector_ng, 50.0);
        st.vec_bp = "".into();
        assert!(st.ligation().unwrap_err().contains("vector length"));
        st.vec_bp = "4923".into();
        st.vec_stock = "0".into();
        assert!(st.ligation().unwrap_err().contains("vector stock"));
    }

    #[test]
    fn pcr_tab_lists_the_master_mix_and_updates_with_the_inputs() {
        let ctx = test_ctx();
        let mut st = RecipeState::new(None);
        let _ = frame(&ctx, &mut st);
        let all = texts(&frame(&ctx, &mut st).shapes);
        for want in ["10× PCR buffer", "dNTP mix (10 mM each)", "Forward primer (10 µM)", "Reverse primer (10 µM)", "Polymerase (5 U/µL)", "Nuclease-free water", "Template DNA"] {
            assert!(all.iter().any(|t| t == want), "{} in {:?}", want, all);
        }
        for vol in ["2.5 µL", "0.5 µL", "1 µL", "0.25 µL", "18.75 µL"] {
            assert!(all.iter().any(|t| t == vol), "{} µL in {:?}", vol, all);
        }
        assert!(all.iter().any(|t| t == "1 µL (one per tube)"), "{:?}", all);
        assert!(all.iter().any(|t| t.contains("Pipette 24 µL of the master mix into each tube, then add 1 µL of template DNA.")), "{:?}", all);
        // the volumes below 1 µL are called out
        assert!(all.iter().any(|t| t.contains("dNTP mix (10 mM each) 0.5 µL") && t.contains("Polymerase (5 U/µL) 0.25 µL")), "{:?}", all);
        // three reactions with 10 % overage: totals scale and the header names the mix size
        st.pcr_reactions = "3".into();
        st.pcr_overage = "10".into();
        let all = texts(&frame(&ctx, &mut st).shapes);
        assert!(all.iter().any(|t| t == "Total for 3.3 reactions"), "{:?}", all);
        assert!(all.iter().any(|t| t == "8.3 µL"), "buffer total 8.25 rounded up: {:?}", all);
        assert!(all.iter().any(|t| t == "3 µL (one per tube)"), "template is one per tube, not scaled: {:?}", all);
    }

    #[test]
    fn a_click_on_the_ligation_tab_shows_the_ligation_recipe() {
        let ctx = test_ctx();
        let mut st = RecipeState::new(None);
        let _ = frame(&ctx, &mut st);
        let out = frame(&ctx, &mut st);
        let pos = text_center(&out.shapes, "Ligation").expect("the Ligation tab is drawn");
        let _ = frame_ev(&ctx, &mut st, vec![egui::Event::PointerMoved(pos), egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed: true, modifiers: egui::Modifiers::NONE }]);
        let _ = frame_ev(&ctx, &mut st, vec![egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed: false, modifiers: egui::Modifiers::NONE }]);
        assert_eq!(st.tab, RecipeTab::Ligation);
        st.vec_bp = "4923".into();
        st.ins_bp = "140".into();
        let out = frame(&ctx, &mut st);
        let all = texts(&out.shapes);
        for want in ["Vector DNA (4,923 bp)", "Insert DNA (140 bp)", "10× T4 DNA ligase buffer", "T4 DNA ligase (400 U/µL)", "Nuclease-free water"] {
            assert!(all.iter().any(|t| t == want), "{} in {:?}", want, all);
        }
        // vector 50 ng at 50 ng/µL = 1 µL; insert 4.27 ng at 50 ng/µL = 0.085 µL; buffer 2 µL; ligase 1 µL
        assert!(all.iter().any(|t| t == "1 µL"), "{:?}", all);
        assert!(all.iter().any(|t| t == "0.085 µL"), "{:?}", all);
        assert!(all.iter().any(|t| t == "4.27 ng"), "{:?}", all);
        assert!(all.iter().any(|t| t == "50 ng"), "{:?}", all);
        assert!(all.iter().any(|t| t == "15.91 µL"), "water: {:?}", all);
        assert!(all.iter().any(|t| t.starts_with("Insert DNA: 4.27 ng = 0.0462 pmol (3 × molar excess)")), "{:?}", all);
        // the insert needs less than 1 µL: a dilution is suggested
        assert!(all.iter().any(|t| t.starts_with("The insert volume is below 1 µL: dilute the insert stock to about 4.3 ng/µL")), "{:?}", all);
        assert!(!all.iter().any(|t| t.starts_with("The vector volume is below 1 µL")), "the vector is pipetted as it is: {:?}", all);
        // an overfilled reaction is flagged
        st.vec_bp = "5000".into();
        st.ins_bp = "5000".into();
        st.vec_ng = "1000".into();
        st.vec_stock = "100".into();
        st.ins_stock = "300".into();
        let all = texts(&frame(&ctx, &mut st).shapes);
        assert!(all.iter().any(|t| t.starts_with("The DNA, buffer and ligase exceed the reaction volume by 3 µL")), "{:?}", all);
        assert!(all.iter().any(|t| t == "none: the DNA overfills the reaction"), "{:?}", all);
        // a bad entry is reported instead of a recipe
        st.vec_bp = "five thousand".into();
        let all = texts(&frame(&ctx, &mut st).shapes);
        assert!(all.iter().any(|t| t == "Enter the vector length in bp."), "{:?}", all);
    }

    #[test]
    fn state_computes_the_agarose_gel_recipe_from_the_fields() {
        let mut st = RecipeState::new(None);
        assert_eq!((st.min_bp.as_str(), st.max_bp.as_str(), st.gel_ml.as_str()), ("500", "3000", "50"));
        let g = st.agarose_gel().unwrap();
        assert_eq!(g.percent, 0.9);
        assert_eq!(g.range_bp, (500, 7000));
        assert_eq!((g.agarose_g, g.stock_ml, g.water_ml, g.etbr_ul), (0.45, 1.0, 49.0, 2.5));
        assert_eq!((g.volts_low, g.volts_high), (20.0, 100.0));
        assert!(g.warnings.is_empty());
        // TBE is diluted from its 5× stock and raises the borate warning
        st.gel_buffer = GelBuffer::Tbe;
        let g = st.agarose_gel().unwrap();
        assert_eq!((g.stock_ml, g.water_ml), (5.0, 45.0));
        assert_eq!(g.warnings, vec![GelWarning::Borate]);
        // comma-separated sizes and a larger gel
        st.gel_buffer = GelBuffer::Tae;
        st.min_bp = "1,000".into();
        st.max_bp = "15,000".into();
        st.gel_ml = "100".into();
        let g = st.agarose_gel().unwrap();
        assert_eq!(g.percent, 0.6);
        assert_eq!(g.agarose_g, 0.6);
        assert_eq!(g.etbr_ul, 5.0);
        // bad entries are reported
        st.gel_ml = "0".into();
        assert!(st.agarose_gel().unwrap_err().contains("gel volume"));
        st.gel_ml = "50".into();
        st.min_bp = "".into();
        assert!(st.agarose_gel().unwrap_err().contains("fragment sizes"));
        st.min_bp = "500".into();
        st.max_bp = "100".into();
        assert!(st.agarose_gel().unwrap_err().contains("largest fragment"));
        st.max_bp = "3000".into();
        st.electrode_cm = "0".into();
        assert!(st.agarose_gel().unwrap_err().contains("electrode spacing"));
    }

    fn click_tab(ctx: &egui::Context, st: &mut RecipeState, label: &str) {
        let _ = frame(ctx, st);
        let out = frame(ctx, st);
        let pos = text_center(&out.shapes, label).unwrap_or_else(|| panic!("the {} tab is drawn", label));
        let _ = frame_ev(ctx, st, vec![egui::Event::PointerMoved(pos), egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed: true, modifiers: egui::Modifiers::NONE }]);
        let _ = frame_ev(ctx, st, vec![egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed: false, modifiers: egui::Modifiers::NONE }]);
    }

    #[test]
    fn a_click_on_the_agarose_gel_tab_shows_the_gel_recipe() {
        let ctx = test_ctx();
        let mut st = RecipeState::new(None);
        click_tab(&ctx, &mut st, "Agarose gel");
        assert_eq!(st.tab, RecipeTab::AgaroseGel);
        let all = texts(&frame(&ctx, &mut st).shapes);
        // the gel mix for 500 bp – 3 kb in a 50 mL TAE gel: 0.9 % agarose, 1 mL 50× TAE + 49 mL water, 2.5 µL EtBr
        for want in ["Agarose powder", "50× TAE stock", "Water", "Ethidium bromide (10 mg/mL)", "Amount", "Notes", "Electrode spacing (cm)", "Gel volume (mL)", "Smallest band (bp)", "Largest band (bp)"] {
            assert!(all.iter().any(|t| t == want), "{} in {:?}", want, all);
        }
        for amt in ["0.45 g", "1 mL", "49 mL", "2.5 µL"] {
            assert!(all.iter().any(|t| t == amt), "{} in {:?}", amt, all);
        }
        assert!(all.iter().any(|t| t == "0.9 % (w/v) · resolves 500–7,000 bp"), "{:?}", all);
        assert!(all.iter().any(|t| t == "diluted to 50 mL with water (1× working buffer)"), "{:?}", all);
        assert!(all.iter().any(|t| t == "0.5 µg/mL final · add at 55 °C"), "{:?}", all);
        assert!(all.iter().any(|t| t == "Run at 1–5 V/cm measured between the electrodes: 20–100 V at 20 cm spacing (100 V = 5 V/cm)."), "{:?}", all);
        assert!(all.iter().any(|t| t.starts_with("For fragments over 2 kb stay near the low end")), "3 kb fragments: {:?}", all);
        assert!(all.iter().any(|t| t.starts_with("Add 0.2 volumes of 6× loading buffer to each sample (2 µL per 10 µL sample)")), "{:?}", all);
        assert!(all.iter().any(|t| t == "Bromophenol blue migrates with about 300 bp and xylene cyanol with about 4 kb linear double-stranded DNA in 0.5× TBE (0.5–1.4 % gels)."), "{:?}", all);
        assert!(all.iter().any(|t| t.starts_with("50× TAE (1 L): 242 g Tris base, 57.1 mL glacial acetic acid, 100 mL 0.5 M EDTA (pH 8.0)")), "{:?}", all);
        assert!(!all.iter().any(|t| t.starts_with("Borate in TBE")), "TAE does not raise the borate warning: {:?}", all);
        // TBE: the 5× stock and the borate warning
        st.gel_buffer = GelBuffer::Tbe;
        let all = texts(&frame(&ctx, &mut st).shapes);
        assert!(all.iter().any(|t| t == "5× TBE stock"), "{:?}", all);
        for amt in ["5 mL", "45 mL", "2.5 µL"] {
            assert!(all.iter().any(|t| t == amt), "{} in {:?}", amt, all);
        }
        assert!(
            all.iter().any(|t| t == "Borate in TBE inhibits ligation and glass-bead DNA purification — use TAE when fragments will be recovered from the gel or ligated."),
            "{:?}",
            all
        );
        assert!(all.iter().any(|t| t.starts_with("5× TBE (1 L): 54 g Tris base, 27.5 g boric acid")), "{:?}", all);
        // small fragments: no >2 kb note, 1.5 % agarose for 200–800 bp, 1.2 % for 400–6000 bp
        st.gel_buffer = GelBuffer::Tae;
        st.min_bp = "200".into();
        st.max_bp = "800".into();
        st.gel_ml = "30".into();
        let all = texts(&frame(&ctx, &mut st).shapes);
        assert!(all.iter().any(|t| t == "1.5 % (w/v) · resolves 200–3,000 bp"), "{:?}", all);
        assert!(all.iter().any(|t| t == "0.45 g"), "1.5 % × 30 mL: {:?}", all);
        assert!(all.iter().any(|t| t == "0.6 mL"), "30 mL / 50: {:?}", all);
        assert!(all.iter().any(|t| t == "29.4 mL"), "{:?}", all);
        assert!(!all.iter().any(|t| t.starts_with("For fragments over 2 kb")), "{:?}", all);
        // a range no single gel covers, and fragments outside the table
        st.min_bp = "150".into();
        st.max_bp = "2500".into();
        let all = texts(&frame(&ctx, &mut st).shapes);
        assert!(all.iter().any(|t| t == "2.0 % (w/v) · resolves 100–2,000 bp"), "{:?}", all);
        assert!(all.iter().any(|t| t.starts_with("No single agarose percentage resolves both fragment sizes: 2.0 % resolves 100–2,000 bp")), "{:?}", all);
        st.min_bp = "20000".into();
        st.max_bp = "40000".into();
        let all = texts(&frame(&ctx, &mut st).shapes);
        assert!(all.iter().any(|t| t == "0.3 % (w/v) · resolves 5,000–60,000 bp"), "{:?}", all);
        assert!(all.iter().any(|t| t.starts_with("A 0.3 % agarose gel is fragile: pour it on a supporting 1 % agarose gel without wells")), "{:?}", all);
        // a bad entry is reported instead of a recipe
        st.min_bp = "50000".into();
        st.max_bp = "1000".into();
        let all = texts(&frame(&ctx, &mut st).shapes);
        assert!(all.iter().any(|t| t == "The largest fragment must be at least as long as the smallest."), "{:?}", all);
    }
}
