//! Sequence Properties dialog: physico-chemical properties of the active document, for DNA
//! (base composition, weight, extinction coefficient, melting temperature) and for proteins
//! (amino acid composition, weight, pI, charge, extinction coefficient, hydropathy).

use super::theme;
use super::Action;
use eframe::egui::{self, Align, Layout, RichText, Stroke, Ui};
use genecraft::i18n::{t, tf};
use genecraft::model::{DnaDoc, Feature};
use genecraft::props::{self, DnaProps, ProteinProps, AMINO_ACIDS};
use genecraft::sequtil;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PropsTab {
    Dna,
    Protein,
}

pub struct PropsState {
    pub tab: PropsTab,
    /// 0 = whole sequence, 1 = selection, 2 + i = feature i
    pub dna_source: usize,
    /// 0..cds.len() = a CDS feature, cds.len() = pasted sequence
    pub prot_source: usize,
    pub pasted: String,
}

/// Indices of the CDS features of a document, in document order.
pub fn cds_indices(doc: &DnaDoc) -> Vec<usize> {
    doc.features.iter().enumerate().filter(|(_, f)| f.is_cds()).map(|(i, _)| i).collect()
}

/// Sequence covered by a feature (wrapping around the origin for circular documents).
pub fn feature_seq(doc: &DnaDoc, f: &Feature) -> Vec<u8> {
    let len = doc.seq.len();
    if len == 0 {
        return Vec::new();
    }
    let (s, e) = f.span();
    let mut out = Vec::new();
    for i in s..e {
        if i < len {
            out.push(doc.seq[i]);
        } else if doc.is_circular() {
            out.push(doc.seq[i % len]);
        } else {
            break;
        }
    }
    out
}

fn has_selection(doc: &DnaDoc) -> bool {
    doc.selection.map(|(a, b)| a < b && b <= doc.len()).unwrap_or(false)
}

impl PropsState {
    pub fn new(doc: &DnaDoc, tab: PropsTab) -> Self {
        let dna_source = if has_selection(doc) { 1 } else { 0 };
        let cds = cds_indices(doc);
        let selected_cds = doc.selected_feature.and_then(|id| doc.features.iter().position(|f| f.id == id && f.is_cds()));
        let longest = cds
            .iter()
            .copied()
            .max_by_key(|&i| {
                let (s, e) = doc.features[i].span();
                e.saturating_sub(s)
            });
        let prot_source = selected_cds
            .and_then(|fi| cds.iter().position(|&i| i == fi))
            .or_else(|| longest.and_then(|li| cds.iter().position(|&i| i == li)))
            .unwrap_or(cds.len());
        PropsState { tab, dna_source, prot_source, pasted: String::new() }
    }

    /// The DNA sequence the DNA tab describes.
    pub fn dna_sequence(&self, doc: &DnaDoc) -> Vec<u8> {
        match self.dna_source {
            0 => doc.seq.clone(),
            1 => match doc.selection {
                Some((a, b)) if a < b && b <= doc.len() => doc.seq[a..b].to_vec(),
                _ => doc.seq.clone(),
            },
            k => match doc.features.get(k - 2) {
                Some(f) => feature_seq(doc, f),
                None => doc.seq.clone(),
            },
        }
    }

    /// The protein text the Protein tab describes (CDS translation or pasted sequence).
    pub fn protein_text(&self, doc: &DnaDoc) -> String {
        let cds = cds_indices(doc);
        if self.prot_source < cds.len() {
            let f = &doc.features[cds[self.prot_source]];
            f.compute_translation(&doc.seq, doc.len()).trim_end_matches('*').to_string()
        } else {
            self.pasted.clone()
        }
    }

    /// Keep the source choices valid for `doc`.
    pub fn normalize(&mut self, doc: &DnaDoc) {
        if self.dna_source == 1 && !has_selection(doc) {
            self.dna_source = 0;
        }
        if self.dna_source >= 2 && self.dna_source - 2 >= doc.features.len() {
            self.dna_source = 0;
        }
        let n_cds = cds_indices(doc).len();
        if self.prot_source > n_cds {
            self.prot_source = n_cds;
        }
    }

    pub fn dna_source_label(&self, doc: &DnaDoc, i: usize) -> String {
        match i {
            0 => tf("Whole sequence ({} bp)", &[&sequtil::fmt_int(doc.len())]),
            1 => match doc.selection {
                Some((a, b)) if b <= doc.len() => tf("Selection {}-{} ({} bp)", &[&(a + 1).to_string(), &b.to_string(), &sequtil::fmt_int(b.saturating_sub(a))]),
                _ => t("Selection").to_string(),
            },
            k => match doc.features.get(k - 2) {
                Some(f) => {
                    let (s, e) = f.span();
                    let name = if f.name.is_empty() { f.ftype.clone() } else { f.name.clone() };
                    tf("Feature: {} ({}-{})", &[&name, &(s + 1).to_string(), &e.to_string()])
                }
                None => String::new(),
            },
        }
    }

    pub fn prot_source_label(&self, doc: &DnaDoc, i: usize) -> String {
        let cds = cds_indices(doc);
        if i < cds.len() {
            let f = &doc.features[cds[i]];
            let name = if f.name.is_empty() { "CDS".to_string() } else { f.name.clone() };
            let aa = f.compute_translation(&doc.seq, doc.len()).trim_end_matches('*').len();
            tf("{} (CDS, {} aa)", &[&name, &aa.to_string()])
        } else {
            t("Pasted sequence").to_string()
        }
    }

    /// DNA properties as a plain-text summary (for "Copy properties").
    pub fn dna_text(&self, doc: &DnaDoc) -> String {
        let seq = self.dna_sequence(doc);
        let p = props::dna_props(&seq);
        let mut out = String::new();
        out.push_str(&format!("{}\n", self.dna_source_label(doc, self.dna_source)));
        out.push_str(&format!("Length: {} bp\n", p.len));
        out.push_str(&format!("GC content: {:.1} %\n", p.gc));
        out.push_str(&format!("Base composition: {}\n", composition_text(&p)));
        out.push_str(&format!("Molecular weight (ss): {:.0} Da\n", p.mw_ss));
        out.push_str(&format!("Molecular weight (ds): {:.0} Da\n", p.mw_ds));
        out.push_str(&format!("Extinction coefficient (ss): {:.0} M-1 cm-1\n", p.ext_ss));
        out.push_str(&format!("Extinction coefficient (ds): {:.0} M-1 cm-1\n", p.ext_ds));
        out.push_str(&format!("1 A260 unit: {:.1} ug/mL (ss), {:.1} ug/mL (ds)\n", p.a260_ug_ss, p.a260_ug_ds));
        if let Some(tm) = p.tm_nn {
            out.push_str(&format!("Tm (nearest-neighbour): {:.1} C\n", tm));
        }
        out.push_str(&format!("Tm (GC-based): {:.1} C\n", p.tm_gc));
        out.push_str(&format!("Tm (Wallace): {:.0} C\n", p.tm_wallace));
        out
    }

    /// Protein properties as a plain-text summary (for "Copy properties").
    pub fn protein_text_summary(&self, doc: &DnaDoc) -> String {
        let text = self.protein_text(doc);
        let p = props::protein_props(text.as_bytes());
        let mut out = String::new();
        out.push_str(&format!("{}\n", self.prot_source_label(doc, self.prot_source)));
        out.push_str(&format!("Length: {} aa\n", p.len));
        out.push_str(&format!("Molecular weight: {:.1} Da\n", p.mw));
        out.push_str(&format!("Isoelectric point: {:.2}\n", p.pi));
        out.push_str(&format!("Charge at pH 7.0: {:+.2}\n", p.charge_ph7));
        out.push_str(&format!("Extinction coefficient (280 nm, reduced): {:.0} M-1 cm-1\n", p.ext280_reduced));
        out.push_str(&format!("Extinction coefficient (280 nm, cystines): {:.0} M-1 cm-1\n", p.ext280_oxidized));
        out.push_str(&format!("Absorbance 0.1% (280 nm): {:.3}\n", p.a280_01));
        out.push_str(&format!("Hydropathy (Kyte-Doolittle): {:+.3}\n", p.gravy));
        out.push_str(&format!("Aliphatic index: {:.1}\n", p.aliphatic));
        out.push_str("Amino acid composition:\n");
        for (i, a) in AMINO_ACIDS.iter().enumerate() {
            let pct = if p.len > 0 { p.counts[i] as f64 * 100.0 / p.len as f64 } else { 0.0 };
            out.push_str(&format!("  {} {} {} {:.1}%\n", a.0 as char, a.1, p.counts[i], pct));
        }
        out
    }
}

/// Number with thousands separators, e.g. 1133456.7 → "1,133,457".
fn fmt_num(x: f64, decimals: usize) -> String {
    let neg = x < 0.0;
    let s = format!("{:.*}", decimals, x.abs());
    let (int_part, frac) = match s.split_once('.') {
        Some((a, b)) => (a.to_string(), Some(b.to_string())),
        None => (s.clone(), None),
    };
    let mut grouped = String::new();
    for (i, ch) in int_part.chars().enumerate() {
        if i > 0 && (int_part.len() - i) % 3 == 0 {
            grouped.push(',');
        }
        grouped.push(ch);
    }
    let mut out = String::new();
    if neg && (int_part != "0" || frac.as_deref().map(|f| f.chars().any(|c| c != '0')).unwrap_or(false)) {
        out.push('-');
    }
    out.push_str(&grouped);
    if let Some(f) = frac {
        out.push('.');
        out.push_str(&f);
    }
    out
}

fn composition_text(p: &DnaProps) -> String {
    let n: usize = p.counts.iter().sum();
    let pct = |c: usize| if n > 0 { c as f64 * 100.0 / n as f64 } else { 0.0 };
    format!(
        "A {} ({:.1} %), C {} ({:.1} %), G {} ({:.1} %), T {} ({:.1} %)",
        fmt_num(p.counts[0] as f64, 0),
        pct(p.counts[0]),
        fmt_num(p.counts[1] as f64, 0),
        pct(p.counts[1]),
        fmt_num(p.counts[2] as f64, 0),
        pct(p.counts[2]),
        fmt_num(p.counts[3] as f64, 0),
        pct(p.counts[3]),
    )
}

fn prop_row(ui: &mut Ui, label: &str, value: &str) {
    ui.label(RichText::new(label).size(12.0).color(theme::TEXT_MUTED()));
    ui.label(RichText::new(value).size(12.5).color(theme::TEXT()));
    ui.end_row();
}

fn tab_button(ui: &mut Ui, label: &str, selected: bool) -> bool {
    let text = RichText::new(label).size(12.5).color(if selected { theme::ACCENT_DARK() } else { theme::TEXT_MUTED() });
    let btn = egui::Button::new(text)
        .fill(if selected { theme::ACCENT_SOFT() } else { theme::BG_PANEL() })
        .stroke(Stroke::new(1.0_f32, if selected { theme::ACCENT() } else { theme::BORDER_SOFT() }))
        .corner_radius(6);
    ui.add(btn).clicked() && !selected
}

fn dna_tab(ui: &mut Ui, st: &mut PropsState, doc: &DnaDoc, actions: &mut Vec<Action>) {
    st.normalize(doc);
    // source picker
    ui.horizontal(|ui| {
        ui.label(RichText::new(t("Properties of")).size(12.0).color(theme::TEXT_MUTED()));
        let mut sel = st.dna_source;
        egui::ComboBox::from_id_salt("props_dna_source")
            .width(360.0)
            .selected_text(RichText::new(st.dna_source_label(doc, sel)).size(12.0))
            .show_ui(ui, |ui| {
                for i in 0..(2 + doc.features.len()) {
                    if i == 1 && !has_selection(doc) {
                        continue;
                    }
                    ui.selectable_value(&mut sel, i, RichText::new(st.dna_source_label(doc, i)).size(12.0));
                }
            });
        st.dna_source = sel;
    });
    ui.add_space(8.0);
    let seq = st.dna_sequence(doc);
    let p = props::dna_props(&seq);
    egui::Frame::NONE
        .fill(theme::BG_SOFT())
        .stroke(Stroke::new(1.0_f32, theme::BORDER_SOFT()))
        .corner_radius(8)
        .inner_margin(egui::Margin::symmetric(14, 10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            egui::Grid::new("props_dna_grid").num_columns(2).spacing([18.0, 7.0]).min_col_width(190.0).show(ui, |ui| {
                prop_row(ui, t("Length"), &tf("{} bp", &[&fmt_num(p.len as f64, 0)]));
                prop_row(ui, t("GC content"), &tf("{} %  (A+T {} %)", &[&format!("{:.1}", p.gc), &format!("{:.1}", if p.len > p.other { 100.0 - p.gc } else { 0.0 })]));
                prop_row(ui, t("Base composition"), &composition_text(&p));
                prop_row(ui, t("Molecular weight"), &tf("{} Da (ss)  ·  {} Da (ds)", &[&fmt_num(p.mw_ss, 0), &fmt_num(p.mw_ds, 0)]));
                prop_row(
                    ui,
                    t("Extinction coefficient (ε260)"),
                    &tf("{} M⁻¹cm⁻¹ (ss)  ·  {} (ds)", &[&fmt_num(p.ext_ss, 0), &fmt_num(p.ext_ds, 0)]),
                );
                prop_row(ui, t("1 A260 unit"), &tf("{} µg/mL (ss)  ·  {} µg/mL (ds)", &[&format!("{:.1}", p.a260_ug_ss), &format!("{:.1}", p.a260_ug_ds)]));
                let tn = match p.tm_nn {
                    Some(tm) => tf("{} °C  (nearest-neighbour, 50 mM Na⁺)", &[&format!("{:.1}", tm)]),
                    None => "—".to_string(),
                };
                prop_row(ui, t("Melting temperature (Tm)"), &tn);
                prop_row(ui, t("Tm, GC-based"), &tf("{} °C  (81.5 + 16.6 log[Na⁺] + 0.41·GC% − 675/N)", &[&format!("{:.1}", p.tm_gc)]));
                prop_row(ui, t("Tm, Wallace rule"), &tf("{} °C  (2(A+T) + 4(G+C), for short oligomers)", &[&format!("{:.0}", p.tm_wallace)]));
            });
            if p.other > 0 {
                ui.add_space(4.0);
                ui.label(RichText::new(tf("{} characters are not A, C, G or T and were left out of the percentages.", &[&p.other.to_string()])).size(11.0).color(theme::TEXT_FAINT()));
            }
        });
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        if theme::soft_button(ui, t("Copy properties")).clicked() {
            actions.push(Action::CopyText { text: st.dna_text(doc), label: t("properties").to_string() });
        }
        ui.label(RichText::new(t("Acid-base and extinction values follow Cantor et al. (1970) and SantaLucia (1998).")).size(11.0).color(theme::TEXT_FAINT()));
    });
}

fn protein_props_view(ui: &mut Ui, p: &ProteinProps) {
    egui::Frame::NONE
        .fill(theme::BG_SOFT())
        .stroke(Stroke::new(1.0_f32, theme::BORDER_SOFT()))
        .corner_radius(8)
        .inner_margin(egui::Margin::symmetric(14, 10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            egui::Grid::new("props_prot_grid").num_columns(2).spacing([18.0, 7.0]).min_col_width(200.0).show(ui, |ui| {
                prop_row(ui, t("Length"), &tf("{} aa", &[&fmt_num(p.len as f64, 0)]));
                prop_row(ui, t("Molecular weight"), &tf("{} Da  ({} kDa)", &[&fmt_num(p.mw, 0), &format!("{:.1}", p.mw / 1000.0)]));
                prop_row(ui, t("Isoelectric point (pI)"), &format!("{:.2}", p.pi));
                prop_row(ui, t("Charge at pH 7.0"), &format!("{:+.2}", p.charge_ph7));
                let ext = if (p.ext280_oxidized - p.ext280_reduced).abs() > 0.5 {
                    tf("{} M⁻¹cm⁻¹ (reduced)  ·  {} (with cystines)", &[&fmt_num(p.ext280_reduced, 0), &fmt_num(p.ext280_oxidized, 0)])
                } else {
                    tf("{} M⁻¹cm⁻¹ (reduced)", &[&fmt_num(p.ext280_reduced, 0)])
                };
                prop_row(ui, t("Extinction coefficient (ε280)"), &ext);
                prop_row(ui, t("Absorbance 0.1 % (280 nm)"), &format!("{:.3}", p.a280_01));
                prop_row(ui, t("Hydropathy (Kyte–Doolittle)"), &format!("{:+.3}", p.gravy));
                prop_row(ui, t("Aliphatic index"), &format!("{:.1}", p.aliphatic));
            });
            ui.add_space(8.0);
            ui.label(RichText::new(t("Amino acid composition")).font(theme::bold(11.5)).color(theme::TEXT_MUTED()));
            ui.add_space(2.0);
            // 4 columns of 5 amino acids: one-letter · three-letter · count · percent
            for row in 0..5 {
                ui.horizontal(|ui| {
                    for col in 0..4 {
                        let i = col * 5 + row;
                        let a = AMINO_ACIDS[i];
                        let pct = if p.len > 0 { p.counts[i] as f64 * 100.0 / p.len as f64 } else { 0.0 };
                        ui.allocate_ui_with_layout(egui::Vec2::new(172.0, 18.0), Layout::left_to_right(Align::Center), |ui| {
                            ui.label(RichText::new(a.0 as char).font(theme::mono_bold(11.5)).color(theme::ACCENT_DARK()));
                            ui.label(RichText::new(a.1).size(11.0).color(theme::TEXT_MUTED()));
                            ui.label(RichText::new(format!("{:>4}", p.counts[i])).font(theme::mono(11.0)).color(theme::TEXT()));
                            ui.label(RichText::new(format!("{:>5.1} %", pct)).font(theme::mono(11.0)).color(theme::TEXT_MUTED()));
                        });
                    }
                });
            }
            if p.other > 0 {
                ui.add_space(4.0);
                ui.label(RichText::new(tf("{} letters are not standard amino acids and were left out.", &[&p.other.to_string()])).size(11.0).color(theme::TEXT_FAINT()));
            }
        });
}

fn protein_tab(ui: &mut Ui, st: &mut PropsState, doc: &DnaDoc, actions: &mut Vec<Action>) {
    st.normalize(doc);
    let cds = cds_indices(doc);
    ui.horizontal(|ui| {
        ui.label(RichText::new(t("Protein sequence")).size(12.0).color(theme::TEXT_MUTED()));
        let mut sel = st.prot_source;
        egui::ComboBox::from_id_salt("props_prot_source")
            .width(330.0)
            .selected_text(RichText::new(st.prot_source_label(doc, sel)).size(12.0))
            .show_ui(ui, |ui| {
                for i in 0..=cds.len() {
                    ui.selectable_value(&mut sel, i, RichText::new(st.prot_source_label(doc, i)).size(12.0));
                }
            });
        st.prot_source = sel;
        ui.label(RichText::new(tf("{} CDS features", &[&cds.len().to_string()])).size(11.0).color(theme::TEXT_FAINT()));
    });
    ui.add_space(6.0);
    if st.prot_source >= cds.len() {
        let te = egui::TextEdit::multiline(&mut st.pasted)
            .hint_text(egui::RichText::new(t("Paste a protein sequence in one-letter amino acid codes, e.g. MSKGEELFTG")).color(theme::TEXT_FAINT()).font(theme::mono(12.0)))
            .desired_width(f32::INFINITY)
            .desired_rows(3)
            .font(theme::mono(12.0))
            .margin(egui::Margin::symmetric(8, 6));
        ui.add(te);
    } else {
        let text = st.protein_text(doc);
        egui::Frame::NONE
            .fill(theme::BG_SOFT())
            .stroke(Stroke::new(1.0_f32, theme::BORDER_SOFT()))
            .corner_radius(7)
            .inner_margin(egui::Margin::symmetric(10, 6))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                egui::ScrollArea::vertical().id_salt("props_prot_seq_scroll").max_height(54.0).auto_shrink([false, false]).show(ui, |ui| {
                    ui.add(egui::Label::new(RichText::new(&text).font(theme::mono(11.5)).color(theme::TEXT())).wrap());
                });
            });
    }
    ui.add_space(8.0);
    let text = st.protein_text(doc);
    let p = props::protein_props(text.as_bytes());
    if p.len == 0 {
        let msg = if text.trim().is_empty() { t("Choose a CDS feature or paste a protein sequence.") } else { t("No amino acid could be read from the sequence.") };
        ui.label(RichText::new(msg).size(12.0).color(theme::TEXT_FAINT()));
        return;
    }
    protein_props_view(ui, &p);
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        if theme::soft_button(ui, t("Copy properties")).clicked() {
            actions.push(Action::CopyText { text: st.protein_text_summary(doc), label: t("properties").to_string() });
        }
        ui.label(RichText::new(t("pI and charge use the EMBOSS pKa set; ε280 follows Pace et al. (1995).")).size(11.0).color(theme::TEXT_FAINT()));
    });
}

pub fn props_dialog(ctx: &egui::Context, st: &mut PropsState, doc: &DnaDoc, actions: &mut Vec<Action>) -> bool {
    let mut closed = false;
    let (_, xclosed) = super::dialogs::modal(ctx, "props_dialog", t("Sequence Properties"), 800.0, |ui| {
        ui.horizontal(|ui| {
            if tab_button(ui, t("DNA"), st.tab == PropsTab::Dna) {
                st.tab = PropsTab::Dna;
            }
            if tab_button(ui, t("Protein"), st.tab == PropsTab::Protein) {
                st.tab = PropsTab::Protein;
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(RichText::new(doc.display_name()).size(11.5).color(theme::TEXT_MUTED()));
            });
        });
        ui.add_space(8.0);
        match st.tab {
            PropsTab::Dna => dna_tab(ui, st, doc, actions),
            PropsTab::Protein => protein_tab(ui, st, doc, actions),
        }
        ui.add_space(10.0);
        theme::hline(ui, theme::BORDER_SOFT());
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if theme::primary_button(ui, t("Close")).clicked() {
                    closed = true;
                }
            });
        });
    });
    !(closed || xclosed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use genecraft::model::{Feature, Topology};

    fn doc() -> DnaDoc {
        // ATG GCT GGC GAA TAA (ORF) followed by a short promoter stretch
        let mut d = DnaDoc::new(1, "props_test.dna", b"ATGGCTGGCGAATAATTCGAC".to_vec());
        d.topology = Topology::Linear;
        let mut f = Feature::new(5, "ORF", "CDS", 0, 15, 1, "#00c853");
        f.set_qualifier("translation", "MAGE");
        d.features.push(f);
        d.features.push(Feature::new(6, "promoter", "promoter", 15, 21, 1, "#ffffff"));
        d
    }

    #[test]
    fn state_chooses_sources_and_computes_properties() {
        let mut d = doc();
        let mut st = PropsState::new(&d, PropsTab::Dna);
        assert_eq!(st.dna_source, 0);
        assert_eq!(st.prot_source, 0);
        assert_eq!(st.dna_sequence(&d), d.seq);
        assert_eq!(st.protein_text(&d), "MAGE");
        // selection becomes the DNA source; a selected CDS the protein source
        d.selection = Some((1, 5));
        let st2 = PropsState::new(&d, PropsTab::Dna);
        assert_eq!(st2.dna_source, 1);
        assert_eq!(st2.dna_sequence(&d), b"TGGC");
        assert!(st2.dna_source_label(&d, 1).contains("2-5"));
        // a feature as source (the promoter is not a CDS, so normalisation resets the index)
        st.dna_source = 3; // second feature (promoter)
        st.normalize(&d);
        assert_eq!(st.dna_sequence(&d), b"TTCGAC".to_vec());
        st.dna_source = 99;
        st.normalize(&d);
        assert_eq!(st.dna_source, 0);
        st.prot_source = 99;
        st.normalize(&d);
        assert_eq!(st.prot_source, 1); // the pasted slot
        // pasted protein is used for the pasted slot
        st.pasted = "MKTAYIAK".to_string();
        assert_eq!(st.protein_text(&d), "MKTAYIAK");
        let sum = st.protein_text_summary(&d);
        assert!(sum.contains("Length: 8 aa"));
        assert!(sum.contains("Molecular weight:"));
        assert!(sum.contains("A Ala"));
        // DNA text summary
        let t = st.dna_text(&d);
        assert!(t.contains("Length: 21 bp"));
        assert!(t.contains("GC content:"));
        assert!(t.contains("Tm (nearest-neighbour):"));
    }

    #[test]
    fn format_helpers_group_digits() {
        assert_eq!(fmt_num(1133456.7, 0), "1,133,457");
        assert_eq!(fmt_num(123.45, 2), "123.45");
        assert_eq!(fmt_num(999.0, 0), "999");
        assert_eq!(fmt_num(1000.0, 0), "1,000");
        assert_eq!(fmt_num(0.0, 0), "0");
        assert_eq!(fmt_num(-1234.0, 0), "-1,234");
        let p = props::dna_props(b"ATGC");
        assert_eq!(composition_text(&p), "A 1 (25.0 %), C 1 (25.0 %), G 1 (25.0 %), T 1 (25.0 %)");
    }
}
