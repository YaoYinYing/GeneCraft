//! Protein Tools dialog: local ExPASy-style protein properties (ProtParam set) with a motif
//! search, and SDS-PAGE / native PAGE gel simulation.

use super::dialogs::{field_label, modal};
use super::theme;
use super::{Action};
use eframe::egui::{self, Align, Align2, Color32, FontId, Layout, Pos2, Rect, Stroke, Ui, Vec2};
use genecraft::i18n::{t, tf};
use genecraft::model::{DnaDoc, Feature};
use genecraft::protein_gel::{self, GelSim, ProteinSample, DEFAULT_GEL, LADDERS, NATIVE_PH, SDS_GELS};
use genecraft::protein_props::{self, ProtProps};

pub struct ProteinToolsState {
    pub tab: usize,
    pub doc_id: u64,
    /// Protein-coding features of the active document: (id, name, amino-acid sequence).
    pub proteins: Vec<(u32, String, String)>,
    /// Selected protein; `proteins.len()` means "pasted sequence".
    pub sel: usize,
    pub pasted: String,
    pub motif: String,
    // gel tab
    /// 0 = SDS-PAGE, 1 = native PAGE.
    pub gel_mode: usize,
    pub gel_idx: usize,
    /// 0 = no ladder, otherwise 1 + ladder index.
    pub ladder: usize,
    pub gel_dirty: bool,
    pub sim: Option<GelSim>,
}

fn is_protein_feature(f: &Feature) -> bool {
    f.is_cds() || f.qualifier("translation").is_some() || f.segments.iter().any(|s| s.translated)
}

pub fn protein_features(doc: &DnaDoc) -> Vec<(u32, String, String)> {
    let mut out = Vec::new();
    for f in &doc.features {
        if !is_protein_feature(f) {
            continue;
        }
        let dna = genecraft::mutations::feature_dna(f, &doc.seq, doc.seq.len());
        let aa = genecraft::mutations::translate_feature(f, &dna);
        let aa = aa.trim_end_matches('*').to_string();
        if !aa.is_empty() {
            out.push((f.id, f.name.clone(), aa));
        }
    }
    out
}

impl ProteinToolsState {
    pub fn new(doc: Option<&DnaDoc>) -> Self {
        let proteins = doc.map(protein_features).unwrap_or_default();
        let doc_id = doc.map(|d| d.doc_id).unwrap_or(0);
        ProteinToolsState {
            tab: 0,
            doc_id,
            proteins,
            sel: 0,
            pasted: String::new(),
            motif: String::new(),
            gel_mode: 0,
            gel_idx: DEFAULT_GEL,
            ladder: 1,
            gel_dirty: true,
            sim: None,
        }
    }

    /// The amino-acid sequence currently selected in the properties tab.
    pub fn current_seq(&self) -> String {
        if self.sel < self.proteins.len() {
            self.proteins[self.sel].2.clone()
        } else {
            protein_props::clean_protein(&self.pasted)
        }
    }

    /// Names and sequences of every lane of the gel (CDS features first, then the pasted sequence).
    pub fn gel_samples(&self) -> Vec<ProteinSample> {
        let mut out: Vec<ProteinSample> = self.proteins.iter().map(|(_, name, seq)| ProteinSample::new(name, seq)).collect();
        let pasted = protein_props::clean_protein(&self.pasted);
        if !pasted.is_empty() {
            out.push(ProteinSample::new(t("Pasted sequence"), &pasted));
        }
        out
    }

    /// Recompute the gel simulation from the current settings.
    pub fn refresh_gel(&mut self) {
        self.gel_dirty = false;
        let samples = self.gel_samples();
        let ladder = if self.ladder == 0 { None } else { Some(self.ladder - 1) };
        let sim = if self.gel_mode == 0 {
            protein_gel::simulate_sds(&samples, self.gel_idx, ladder)
        } else {
            protein_gel::simulate_native(&samples, NATIVE_PH, ladder)
        };
        self.sim = Some(sim);
    }
}

const AA_NAMES: [&str; 20] = ["Ala", "Arg", "Asn", "Asp", "Cys", "Gln", "Glu", "Gly", "His", "Ile", "Leu", "Lys", "Met", "Phe", "Pro", "Ser", "Thr", "Trp", "Tyr", "Val"];

fn stat_row(ui: &mut Ui, label: &str, value: &str) {
    ui.label(egui::RichText::new(label).size(11.5).color(theme::TEXT_MUTED()));
    ui.add(egui::Label::new(egui::RichText::new(value).font(theme::mono(11.5)).color(theme::TEXT())).wrap());
    ui.end_row();
}

/// Plain-text report of the protein properties (for copying).
pub fn props_report(name: &str, seq: &str, p: &ProtProps) -> String {
    let mut s = String::new();
    s.push_str(&format!("{} — protein properties ({} aa)\n", name, p.len));
    s.push_str(&format!("Molecular weight: {:.2} Da ({:.2} kDa)\n", p.mw, p.mw / 1000.0));
    s.push_str(&format!("Theoretical pI: {:.2}\n", p.pi));
    s.push_str(&format!("Net charge at pH 7.0: {:+.2}\n", p.charge_ph7));
    s.push_str(&format!("Extinction coefficient (280 nm): {:.0} M-1 cm-1 (reduced), {:.0} M-1 cm-1 (oxidized)\n", p.extinction_reduced, p.extinction_oxidized));
    s.push_str(&format!("Abs 0.1% (=1 g/L) at 280 nm: {:.3} (reduced), {:.3} (oxidized)\n", p.a280_01_reduced, p.a280_01_oxidized));
    s.push_str(&format!("Aliphatic index: {:.2}\n", p.aliphatic));
    s.push_str(&format!("Grand average of hydropathicity (GRAVY): {:.3}\n", p.gravy));
    s.push_str(&format!("Atomic composition: {}\n", p.formula));
    s.push_str("Amino acid composition:\n");
    for ((aa, n), full) in p.counts.iter().zip(AA_NAMES.iter()) {
        let pct = if p.len > 0 { *n as f64 * 100.0 / p.len as f64 } else { 0.0 };
        s.push_str(&format!("  {} ({}) {} {:.1}%\n", full, aa, n, pct));
    }
    let _ = seq;
    s
}

fn properties_tab(ui: &mut Ui, st: &mut ProteinToolsState, actions: &mut Vec<Action>) {
    let source: Vec<(String, String)> = {
        let mut v: Vec<(String, String)> = st.proteins.iter().map(|(_, n, s)| (n.clone(), s.clone())).collect();
        v.push((t("Pasted sequence").to_string(), protein_props::clean_protein(&st.pasted)));
        v
    };
    if st.sel > source.len() - 1 {
        st.sel = 0;
    }
    ui.horizontal(|ui| {
        field_label(ui, t("Protein"));
        let sel_text = source.get(st.sel).map(|(n, s)| format!("{} ({} aa)", n, s.chars().count())).unwrap_or_default();
        egui::ComboBox::from_id_salt("protein_tools_source_combo")
            .width(300.0)
            .selected_text(egui::RichText::new(sel_text).size(11.5))
            .show_ui(ui, |ui| {
                for (i, (n, s)) in source.iter().enumerate() {
                    ui.selectable_value(&mut st.sel, i, egui::RichText::new(format!("{} ({} aa)", n, s.chars().count())).size(11.5));
                }
            });
        ui.add_space(8.0);
        field_label(ui, t("Motif search"));
        theme::text_edit_mono(ui, &mut st.motif, t("e.g. GXGXXG"), 140.0);
    });
    let is_pasted = st.sel == source.len() - 1;
    if is_pasted || source[st.sel].1.is_empty() {
        ui.add_space(3.0);
        ui.horizontal(|ui| {
            field_label(ui, t("Amino-acid sequence (one-letter code)"));
        });
        egui::Frame::NONE.fill(theme::BG_SOFT()).stroke(Stroke::new(1.0, theme::BORDER_SOFT())).corner_radius(6).inner_margin(egui::Margin::symmetric(8, 5)).show(ui, |ui| {
            ui.add(egui::TextEdit::multiline(&mut st.pasted).font(theme::mono(12.0)).desired_width(700.0).desired_rows(3).hint_text(t("Paste a protein sequence or the DNA of a CDS…")));
        });
    }
    let seq = st.current_seq();
    if seq.is_empty() {
        ui.add_space(8.0);
        ui.label(egui::RichText::new(t("Pick a protein-coding feature or paste a protein sequence to see its properties.")).size(12.0).color(theme::TEXT_FAINT()));
        return;
    }
    let p = protein_props::compute(&seq);
    let name = source.get(st.sel).map(|(n, _)| n.clone()).unwrap_or_default();
    let pos_charged = seq.chars().filter(|c| matches!(c, 'R' | 'K')).count();
    let neg_charged = seq.chars().filter(|c| matches!(c, 'D' | 'E')).count();
    let cys = seq.chars().filter(|&c| c == 'C').count();
    ui.add_space(8.0);
    egui::ScrollArea::vertical().id_salt("protein_tools_props_scroll").max_height(400.0).auto_shrink([false, false]).show(ui, |ui| {
        egui::Frame::NONE.fill(theme::BG_SOFT()).stroke(Stroke::new(1.0, theme::BORDER_SOFT())).corner_radius(8).inner_margin(egui::Margin::symmetric(12, 8)).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new(t("Protein properties (computed locally)")).font(theme::bold(12.5)).color(theme::TEXT()));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if theme::soft_button(ui, t("Copy Report")).clicked() {
                        actions.push(Action::CopyText { text: props_report(&name, &seq, &p), label: t("protein properties report").to_string() });
                    }
                });
            });
            ui.add_space(4.0);
            egui::Grid::new("protein_props_grid").num_columns(2).spacing([14.0, 3.0]).striped(false).show(ui, |ui| {
                stat_row(ui, t("Number of amino acids"), &p.len.to_string());
                stat_row(ui, t("Molecular weight"), &tf("{} Da ({} kDa)", &[&format!("{:.2}", p.mw), &format!("{:.2}", p.mw / 1000.0)]));
                stat_row(ui, t("Theoretical pI"), &format!("{:.2}", p.pi));
                stat_row(ui, t("Total number of negatively charged residues (Asp + Glu)"), &neg_charged.to_string());
                stat_row(ui, t("Total number of positively charged residues (Arg + Lys)"), &pos_charged.to_string());
                stat_row(ui, t("Net charge at pH 7.0"), &format!("{:+.2}", p.charge_ph7));
                stat_row(ui, t("Atomic composition"), &p.formula);
                stat_row(ui, t("Extinction coefficients (M⁻¹ cm⁻¹, 280 nm)"), &tf("{} reduced · {} oxidized ({} Cys, all pairs as cystines)", &[&format!("{:.0}", p.extinction_reduced), &format!("{:.0}", p.extinction_oxidized), &cys.to_string()]));
                stat_row(ui, t("Abs 0.1 % (= 1 g/L) at 280 nm"), &tf("{} reduced · {} oxidized", &[&format!("{:.3}", p.a280_01_reduced), &format!("{:.3}", p.a280_01_oxidized)]));
                stat_row(ui, t("Aliphatic index"), &format!("{:.2}", p.aliphatic));
                stat_row(ui, t("Grand average of hydropathicity (GRAVY)"), &format!("{:.3}", p.gravy));
            });
            // motif search
            let pat = protein_props::clean_protein(&st.motif);
            if !pat.is_empty() {
                let hits = protein_props::find_motif(&seq, &pat);
                let txt = if hits.is_empty() {
                    tf("Motif {} not found", &[&pat])
                } else {
                    let shown: Vec<String> = hits.iter().take(30).map(|h| (h + 1).to_string()).collect();
                    let more = if hits.len() > 30 { "…" } else { "" };
                    tf("Motif {} found {} time(s) at position(s) {} (1-based){}", &[&pat, &hits.len().to_string(), &shown.join(", "), more])
                };
                ui.add_space(3.0);
                ui.add(egui::Label::new(egui::RichText::new(txt).size(11.5).color(if hits.is_empty() { theme::TEXT_MUTED() } else { theme::ACCENT_DARK() })).wrap());
            }
        });
        ui.add_space(8.0);
        egui::Frame::NONE.fill(theme::BG_SOFT()).stroke(Stroke::new(1.0, theme::BORDER_SOFT())).corner_radius(8).inner_margin(egui::Margin::symmetric(12, 8)).show(ui, |ui| {
            ui.label(egui::RichText::new(t("Amino acid composition")).font(theme::bold(12.0)).color(theme::TEXT()));
            ui.add_space(3.0);
            egui::Grid::new("protein_aa_grid").num_columns(8).spacing([10.0, 2.0]).show(ui, |ui| {
                for (i, ((aa, n), full)) in p.counts.iter().zip(AA_NAMES.iter()).enumerate() {
                    let pct = if p.len > 0 { *n as f64 * 100.0 / p.len as f64 } else { 0.0 };
                    ui.label(egui::RichText::new(format!("{} ({})", full, aa)).size(11.0).color(theme::TEXT_MUTED()));
                    ui.label(egui::RichText::new(format!("{}  {:.1}%", n, pct)).font(theme::mono(11.0)).color(theme::TEXT()));
                    if i % 4 == 3 {
                        ui.end_row();
                    }
                }
            });
        });
    });
}

fn lane_rect(rect: Rect, lane: usize, n_lanes: usize) -> Rect {
    let total = n_lanes.max(1) as f32;
    let w = (rect.width() - 14.0) / total;
    Rect::from_min_size(Pos2::new(rect.left() + 7.0 + lane as f32 * w, rect.top()), Vec2::new(w, rect.height()))
}

fn paint_gel(ui: &mut Ui, sim: &GelSim) {
    let n = sim.lanes.len().max(1);
    let lane_w = 74.0;
    let w = (n as f32 * lane_w + 16.0).max(240.0);
    let h = 372.0;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, h), egui::Sense::hover());
    let p = ui.painter_at(rect);
    let top = rect.top() + 26.0; // below the wells
    let bottom = rect.bottom() - 26.0; // above the captions
    let left = rect.left() + 8.0;
    let gel = Rect::from_min_max(Pos2::new(left, top), Pos2::new(left + n as f32 * lane_w, bottom));
    // buffer + gel slab
    p.rect_filled(rect, 6.0, theme::lit(0x14, 0x1c, 0x2b));
    p.rect_filled(gel, 3.0, theme::lit(0x22, 0x2f, 0x45));
    p.rect_stroke(gel, 3.0, Stroke::new(1.0, theme::lit(0x3b, 0x4c, 0x66)), egui::StrokeKind::Inside);
    let is_ladder_lane = |i: usize| sim.lanes.get(i).map(|l| l == "Ladder").unwrap_or(false);
    for i in 0..n {
        let lr = lane_rect(gel, i, n);
        let _ = is_ladder_lane(i);
        // well
        let well = Rect::from_center_size(Pos2::new(lr.center().x, top - 9.0), Vec2::new((lr.width() * 0.66).min(46.0), 11.0));
        p.rect_filled(Rect::from_min_size(well.min, Vec2::new(well.width(), 4.0)), 1.0, theme::lit(0x14, 0x1c, 0x2b));
        p.rect_stroke(well, 1.5, Stroke::new(1.0, theme::lit(0x5b, 0x6f, 0x8f)), egui::StrokeKind::Inside);
        // caption (clipped to the lane)
        let clip = ui.painter_at(Rect::from_min_max(Pos2::new(lr.left(), rect.top()), Pos2::new(lr.right(), rect.bottom())));
        let cap = sim.lanes.get(i).cloned().unwrap_or_default();
        if cap == "Ladder" {
            clip.text(Pos2::new(lr.center().x, bottom + 13.0), Align2::CENTER_CENTER, "Ladder", theme::bold(10.0), theme::lit(0xc9, 0xd6, 0xe8));
        } else {
            clip.text(Pos2::new(lr.center().x, bottom + 13.0), Align2::CENTER_CENTER, cap, theme::bold(10.0), theme::lit(0xc9, 0xd6, 0xe8));
        }
    }
    // dye front line
    p.line_segment([Pos2::new(gel.left(), bottom), Pos2::new(gel.right(), bottom)], Stroke::new(1.0, theme::lit(0x4c, 0x66, 0x8c)));
    // bands
    for b in &sim.bands {
        let lr = lane_rect(gel, b.lane, n);
        let y = top + b.rf as f32 * (bottom - top);
        let bw = (lr.width() * 0.62).min(40.0);
        let center = Pos2::new(lr.center().x, y);
        let col = if b.ladder {
            theme::lit(0x7f, 0xdb, 0xff)
        } else if b.reversed {
            theme::lit(0xff, 0x7b, 0x72)
        } else {
            theme::lit(0x7e, 0xe7, 0x87)
        };
        let band = Rect::from_center_size(center, Vec2::new(bw, if b.ladder { 5.0 } else { 7.0 }));
        p.rect_filled(band, 2.0, col.gamma_multiply(0.28));
        p.rect_filled(Rect::from_center_size(center, Vec2::new(bw, 3.0)), 1.5, col);
        // label to the right of the band
        let lx = if b.ladder { band.right() + 2.0 } else { band.right() + 2.0 };
        if sim.lanes.get(b.lane).map(|l| l == "Ladder").unwrap_or(false) {
            p.text(Pos2::new(lx, y), Align2::LEFT_CENTER, &b.label, FontId::monospace(8.5), theme::lit(0xb8, 0xc9, 0xe0));
        } else if b.reversed {
            p.text(Pos2::new(lr.center().x, y - 8.0), Align2::CENTER_CENTER, "↑", theme::bold(9.0), col);
        }
    }
    // side labels: gel top / dye front
    p.text(Pos2::new(left - 2.0, top + 2.0), Align2::LEFT_TOP, "-", theme::mono(8.0), theme::lit(0x5b, 0x6f, 0x8f));
    let _ = bottom;
}

fn gel_tab(ui: &mut Ui, st: &mut ProteinToolsState) {
    if st.gel_dirty || st.sim.is_none() {
        st.refresh_gel();
    }
    ui.horizontal(|ui| {
        field_label(ui, t("Gel type"));
        if ui.selectable_label(st.gel_mode == 0, egui::RichText::new("SDS-PAGE").size(11.5)).clicked() && st.gel_mode != 0 {
            st.gel_mode = 0;
            st.gel_dirty = true;
        }
        if ui.selectable_label(st.gel_mode == 1, egui::RichText::new("Native PAGE").size(11.5)).clicked() && st.gel_mode != 1 {
            st.gel_mode = 1;
            st.gel_dirty = true;
        }
        ui.add_space(10.0);
        if st.gel_mode == 0 {
            field_label(ui, t("Acrylamide"));
            let cur = SDS_GELS.get(st.gel_idx).map(|g| g.0).unwrap_or("12 %");
            egui::ComboBox::from_id_salt("protein_gel_percent_combo").width(120.0).selected_text(egui::RichText::new(cur).size(11.5)).show_ui(ui, |ui| {
                for (i, g) in SDS_GELS.iter().enumerate() {
                    if ui.selectable_value(&mut st.gel_idx, i, egui::RichText::new(g.0).size(11.5)).changed() {
                        st.gel_dirty = true;
                    }
                }
            });
        } else {
            field_label(ui, t("Running pH"));
            ui.label(egui::RichText::new(tf("pH {} (Tris-glycine)", &[&format!("{:.1}", NATIVE_PH)])).size(11.5).color(theme::TEXT()));
        }
        ui.add_space(10.0);
        field_label(ui, t("Ladder"));
        let cur = if st.ladder == 0 { t("None").to_string() } else { LADDERS.get(st.ladder - 1).map(|l| l.0.to_string()).unwrap_or_default() };
        egui::ComboBox::from_id_salt("protein_gel_ladder_combo").width(210.0).selected_text(egui::RichText::new(cur).size(11.5)).show_ui(ui, |ui| {
            if ui.selectable_value(&mut st.ladder, 0, egui::RichText::new(t("None")).size(11.5)).changed() {
                st.gel_dirty = true;
            }
            for (i, l) in LADDERS.iter().enumerate() {
                if ui.selectable_value(&mut st.ladder, i + 1, egui::RichText::new(l.0).size(11.5)).changed() {
                    st.gel_dirty = true;
                }
            }
        });
    });
    let Some(sim) = st.sim.clone() else { return };
    ui.add_space(6.0);
    ui.horizontal_top(|ui| {
        ui.vertical(|ui| {
            paint_gel(ui, &sim);
            if !sim.notes.is_empty() {
                ui.add_space(4.0);
                for n in &sim.notes {
                    ui.add(egui::Label::new(egui::RichText::new(n).size(11.0).color(theme::AMBER())).wrap());
                }
            }
        });
        ui.add_space(12.0);
        ui.vertical(|ui| {
            ui.set_width(250.0);
            field_label(ui, t("Lanes"));
            egui::ScrollArea::vertical().id_salt("protein_gel_lanes_scroll").max_height(330.0).auto_shrink([false, false]).show(ui, |ui| {
                let sample_lane = |lane: usize| -> Option<usize> {
                    let ladder_shift = if sim.lanes.first().map(|l| l == "Ladder").unwrap_or(false) { 1 } else { 0 };
                    if lane >= ladder_shift {
                        Some(lane - ladder_shift)
                    } else {
                        None
                    }
                };
                let samples = st.gel_samples();
                for (i, name) in sim.lanes.iter().enumerate() {
                    if name == "Ladder" {
                        continue;
                    }
                    let s_idx = sample_lane(i);
                    let s = s_idx.and_then(|k| samples.get(k).cloned());
                    let mw = s.as_ref().map(|s| s.mw_kda()).unwrap_or(0.0);
                    let band = sim.bands.iter().find(|b| b.lane == i && !b.ladder);
                    egui::Frame::NONE.fill(theme::BG_SOFT()).stroke(Stroke::new(1.0, theme::BORDER_SOFT())).corner_radius(5).inner_margin(egui::Margin::symmetric(7, 4)).show(ui, |ui| {
                        ui.set_width(228.0);
                        ui.label(egui::RichText::new(name).font(theme::bold(11.5)).color(theme::TEXT()));
                        if sim.mode == protein_gel::GelMode::Sds {
                            let apparent = band.and_then(|b| if b.rf < 0.975 { Some(protein_gel::sds_mw_from_rf(b.rf, SDS_GELS.get(st.gel_idx).map(|g| g.1).unwrap_or(12.0), SDS_GELS.get(st.gel_idx).map(|g| g.2).unwrap_or(120.0))) } else { None });
                            let app_txt = apparent.map(|a| tf("apparent ~{} kDa", &[&format!("{:.1}", a)])).unwrap_or_else(|| t("at the dye front").to_string());
                            ui.label(egui::RichText::new(tf("{} aa · {} kDa · {}", &[&s.as_ref().map(|x| x.seq.chars().count()).unwrap_or(0).to_string(), &format!("{:.1}", mw), &app_txt])).size(10.5).color(theme::TEXT_MUTED()));
                        } else {
                            let q = band.map(|b| b.net_charge).unwrap_or(0.0);
                            let state = if band.map(|b| b.reversed).unwrap_or(false) { t("migrates to the cathode (not entering the gel)").to_string() } else { tf("Rf {}", &[&format!("{:.2}", band.map(|b| b.rf).unwrap_or(0.0))]) };
                            ui.label(egui::RichText::new(tf("{} aa · {} kDa · charge {}", &[&s.as_ref().map(|x| x.seq.chars().count()).unwrap_or(0).to_string(), &format!("{:.1}", mw), &format!("{:+.1}", q)])).size(10.5).color(theme::TEXT_MUTED()));
                            ui.label(egui::RichText::new(state).size(10.5).color(if band.map(|b| b.reversed).unwrap_or(false) { theme::RED() } else { theme::TEXT_MUTED() }));
                        }
                    });
                    ui.add_space(3.0);
                }
            });
        });
    });
    ui.add_space(4.0);
    ui.add(
        egui::Label::new(
            egui::RichText::new(t(
                "SDS-PAGE: Rf is log-linear in molecular mass inside the resolution window of the chosen acrylamide percentage. Native PAGE: mobility is approximated from the net charge at pH 8.3 (Bjellqvist pKa set) and the mass (|q| / MW^(2/3)); shape and SDS-free folding are not modelled.",
            ))
            .size(10.5)
            .color(theme::TEXT_MUTED()),
        )
        .wrap(),
    );
}

/// Modal dialog. Returns `false` when the dialog should close.
pub fn protein_tools_dialog(ctx: &egui::Context, st: &mut ProteinToolsState, doc: Option<&DnaDoc>, actions: &mut Vec<Action>) -> bool {
    let cur_id = doc.map(|d| d.doc_id).unwrap_or(0);
    if cur_id != st.doc_id {
        st.doc_id = cur_id;
        st.proteins = doc.map(protein_features).unwrap_or_default();
        st.sel = 0;
        st.gel_dirty = true;
        st.sim = None;
    }
    let mut closed = false;
    let (_, xclosed) = modal(ctx, "protein_tools_dialog", t("Protein Tools: Properties & Gels"), 980.0, |ui| {
        ui.horizontal(|ui| {
            if ui.selectable_label(st.tab == 0, egui::RichText::new(t("Properties & motif search")).font(theme::bold(12.5))).clicked() {
                st.tab = 0;
            }
            ui.add_space(4.0);
            if ui.selectable_label(st.tab == 1, egui::RichText::new(t("Gel simulation (SDS-PAGE / Native PAGE)")).font(theme::bold(12.5))).clicked() {
                st.tab = 1;
            }
        });
        ui.add_space(6.0);
        theme::hline(ui, theme::BORDER_SOFT());
        ui.add_space(8.0);
        if st.tab == 0 {
            properties_tab(ui, st, actions);
        } else {
            gel_tab(ui, st);
        }
        ui.add_space(8.0);
        theme::hline(ui, theme::BORDER_SOFT());
        ui.add_space(6.0);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if theme::soft_button(ui, t("Close")).clicked() {
                closed = true;
            }
        });
    });
    !(closed || xclosed)
}
