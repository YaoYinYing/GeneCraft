//! Reverse Translation (back-translation) dialog: a protein sequence is turned into coding DNA
//! with the preferred codons of a host (E. coli, human, S. cerevisiae) or with the codon usage
//! of the open document.

use super::cloning_dialogs::dialog_footer;
use super::dialogs::{field_label, modal, status_box};
use super::theme;
use super::{Action, ProductData};
use eframe::egui::{self, Stroke};
use genecraft::codon::{self, CodonUsage};
use genecraft::i18n::{t, tf};
use genecraft::model::{DnaDoc, Feature, HistoryKind, ViewTab};
use genecraft::revtrans::{self, BackTable, RevTransResult};

pub struct RevTransState {
    pub protein: String,
    pub table: BackTable,
    /// Use the codon usage of the open document (where it covers the amino acid).
    pub doc_table: bool,
    pub doc_name: Option<String>,
    pub doc_usage: Option<CodonUsage>,
    /// Translation of a CDS of the active document, offered as a shortcut.
    pub prefill: Option<(String, String)>,
    pub product_name: String,
    pub product_name_edited: bool,
    pub result: Result<RevTransResult, String>,
}

/// Protein of the selected CDS of `doc` (or of its longest CDS when none is selected), with the
/// leading methionine kept and any trailing stop codon removed.
fn cds_prefill(doc: &DnaDoc) -> Option<(String, String)> {
    let selected = doc.selected_feature.and_then(|id| doc.features.iter().find(|f| f.id == id)).filter(|f| f.is_cds());
    let longest = doc.features.iter().filter(|f| f.is_cds()).max_by_key(|f| f.span().1.saturating_sub(f.span().0));
    let f = selected.or(longest)?;
    let raw = f.compute_translation(&doc.seq, doc.len());
    let protein: String = raw.chars().filter(|c| *c != '*').collect();
    if protein.is_empty() {
        None
    } else {
        Some((f.name.clone(), protein))
    }
}

impl RevTransState {
    pub fn new(doc: Option<&DnaDoc>) -> Self {
        let prefill = doc.and_then(cds_prefill);
        let doc_usage = doc.map(|d| codon::codon_usage(&d.seq));
        let doc_name = doc.map(|d| d.display_name());
        let mut st = RevTransState {
            protein: String::new(),
            table: BackTable::Ecoli,
            doc_table: false,
            doc_name,
            doc_usage,
            prefill,
            product_name: String::new(),
            product_name_edited: false,
            result: Err(String::new()),
        };
        // Start from the protein of the active document's CDS when there is one.
        if let Some((_, protein)) = &st.prefill {
            st.protein = protein.clone();
        }
        st.refresh();
        st
    }

    fn default_name(&self) -> String {
        match &self.prefill {
            Some((name, protein)) if self.protein.trim() == protein => tf("{} (reverse translated)", &[name]),
            _ => t("Reverse Translated").to_string(),
        }
    }

    /// Name of the codon source that is actually used for the translation.
    pub fn source_label(&self) -> String {
        if self.doc_table {
            if let Some(n) = &self.doc_name {
                return tf("codon usage of {}", &[n]);
            }
        }
        t(self.table.label()).to_string()
    }

    pub fn refresh(&mut self) {
        let usage = if self.doc_table { self.doc_usage.as_ref() } else { None };
        self.result = revtrans::reverse_translate(&self.protein, self.table, usage);
        if !self.product_name_edited {
            self.product_name = self.default_name();
        }
    }

    /// The translated DNA, when the protein could be read.
    pub fn dna(&self) -> Option<&[u8]> {
        match &self.result {
            Ok(r) if !r.dna.is_empty() => Some(&r.dna),
            _ => None,
        }
    }

    /// The new DNA document, ready to be created, when there is a result.
    pub fn product(&self) -> Option<ProductData> {
        let r = self.result.as_ref().ok()?;
        if r.dna.is_empty() {
            return None;
        }
        let name = if self.product_name.trim().is_empty() { self.default_name() } else { self.product_name.trim().to_string() };
        let protein_clean: String = revtrans::protein_of(&r.dna).chars().filter(|c| *c != '*').collect();
        let mut feat = Feature::new(1, &name, "CDS", 0, r.dna.len(), 1, "#00c853");
        feat.set_qualifier("translation", &protein_clean);
        feat.set_qualifier("note", t("Created by reverse translation"));
        let src = self.source_label();
        let details = tf(
            "Reverse translation of the protein ({} aa) into {} bp of coding DNA using {}.",
            &[&r.residues.to_string(), &r.dna.len().to_string(), &src],
        );
        Some(ProductData {
            name,
            seq: r.dna.clone(),
            features: vec![feat],
            primers: Vec::new(),
            circular: false,
            description: details.clone(),
            history_title: t("Reverse Translation").to_string(),
            history_details: details,
            history_kind: HistoryKind::Edit,
            extra_parents: self.doc_name.clone().into_iter().collect(),
            view_tab: Some(ViewTab::Sequence),
        })
    }
}

/// DNA laid out as codons, ten codons (30 nt) per line.
pub fn format_dna(dna: &[u8]) -> String {
    let s = String::from_utf8_lossy(dna);
    let mut out = String::new();
    for (li, line) in s.as_bytes().chunks(30).enumerate() {
        if li > 0 {
            out.push('\n');
        }
        let l = std::str::from_utf8(line).unwrap_or("");
        for (ci, c) in l.as_bytes().chunks(3).enumerate() {
            if ci > 0 {
                out.push(' ');
            }
            out.push_str(std::str::from_utf8(c).unwrap_or(""));
        }
    }
    out
}

fn warning_text(w: &str) -> String {
    if let Some(rest) = w.strip_prefix("Ignored characters that are not amino acids: ") {
        tf("Ignored characters that are not amino acids: {}", &[rest])
    } else if let Some(rest) = w.strip_prefix("No codon could be chosen for: ") {
        tf("No codon could be chosen for: {}", &[rest])
    } else {
        w.to_string()
    }
}

fn error_text(e: &str) -> String {
    match e {
        "Enter a protein sequence (one-letter or three-letter amino acid codes)." => {
            t("Enter a protein sequence (one-letter or three-letter amino acid codes).").to_string()
        }
        "No amino acid could be translated." => t("No amino acid could be translated.").to_string(),
        _ => e.to_string(),
    }
}

pub fn revtrans_dialog(ctx: &egui::Context, st: &mut RevTransState, actions: &mut Vec<Action>) -> bool {
    st.refresh();
    let mut closed = false;
    let mut go_now = false;
    let (_, xclosed) = modal(ctx, "revtrans_dialog", t("Reverse Translate"), 760.0, |ui| {
        // protein input
        ui.horizontal(|ui| {
            field_label(ui, t("Protein sequence"));
            if let Some((fname, protein)) = st.prefill.clone() {
                let label = tf("Use the {} CDS translation", &[&fname]);
                if ui.add(egui::Button::new(egui::RichText::new(label).size(11.0).color(theme::ACCENT_DARK())).frame(false)).clicked() {
                    st.protein = protein;
                }
            }
        });
        ui.add_space(2.0);
        let te = egui::TextEdit::multiline(&mut st.protein)
            .hint_text(
                egui::RichText::new(t("One-letter or three-letter amino acid codes, e.g. MVSKGEEL or Met Val Ser Lys Gly Glu Glu Leu"))
                    .color(theme::TEXT_FAINT())
                    .font(theme::mono(12.0)),
            )
            .desired_width(f32::INFINITY)
            .desired_rows(4)
            .font(theme::mono(12.0))
            .margin(egui::Margin::symmetric(8, 6));
        ui.add(te);
        ui.add_space(8.0);
        // codon source
        ui.horizontal(|ui| {
            field_label(ui, t("Codon table"));
            let mut tbl = st.table;
            egui::ComboBox::from_id_salt("revtrans_table_combo")
                .width(240.0)
                .selected_text(egui::RichText::new(t(st.table.label())).size(11.5))
                .show_ui(ui, |ui| {
                    for t2 in BackTable::ALL {
                        ui.selectable_value(&mut tbl, t2, egui::RichText::new(t(t2.label())).size(11.5));
                    }
                });
            st.table = tbl;
            ui.add_space(14.0);
            let has_doc = st.doc_usage.is_some();
            let cb_label = match &st.doc_name {
                Some(n) => tf("Prefer codons from the open document ({})", &[n]),
                None => t("Prefer codons from the open document").to_string(),
            };
            ui.add_enabled(
                has_doc,
                egui::Checkbox::new(&mut st.doc_table, egui::RichText::new(cb_label).size(11.5)),
            );
        });
        if st.doc_table && st.doc_usage.is_some() {
            ui.label(
                egui::RichText::new(t("Document codon usage: whole sequence, frame 1 — includes non-coding bases"))
                    .size(10.5)
                    .color(theme::TEXT_FAINT()),
            );
        }
        ui.add_space(8.0);
        // status
        match &st.result {
            Ok(r) => {
                let gc = format!("{:.1}", r.gc);
                let mut lines = vec![
                    tf(
                        "{} amino acids → {} codons, {} bp · GC {}%",
                        &[&r.residues.to_string(), &(r.dna.len() / 3).to_string(), &r.dna.len().to_string(), &gc],
                    ),
                    tf("Codon source: {}", &[&st.source_label()]),
                ];
                for w in &r.warnings {
                    lines.push(warning_text(w));
                }
                status_box(ui, true, t("Ready to Create DNA"), &lines);
            }
            Err(e) => {
                let lines = if e.is_empty() { vec![t("Enter a protein sequence to translate.").to_string()] } else { vec![error_text(e)] };
                status_box(ui, false, t("Enter a Protein Sequence"), &lines);
            }
        }
        ui.add_space(8.0);
        // DNA result
        field_label(ui, t("DNA sequence"));
        ui.add_space(2.0);
        let dna_text = st.dna().map(format_dna).unwrap_or_default();
        egui::Frame::NONE
            .fill(theme::BG_SOFT())
            .stroke(Stroke::new(1.0, theme::BORDER_SOFT()))
            .corner_radius(7)
            .inner_margin(egui::Margin::symmetric(10, 8))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                egui::ScrollArea::vertical().id_salt("revtrans_dna_scroll").max_height(118.0).auto_shrink([false, false]).show(ui, |ui| {
                    if dna_text.is_empty() {
                        ui.label(egui::RichText::new(t("The translated DNA will appear here.")).size(11.5).color(theme::TEXT_FAINT()));
                    } else {
                        ui.add(egui::Label::new(egui::RichText::new(&dna_text).font(theme::mono(11.5)).color(theme::TEXT())).extend());
                    }
                });
            });
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            field_label(ui, t("Create DNA"));
            if theme::text_edit(ui, &mut st.product_name, t("DNA name"), 300.0).changed() {
                st.product_name_edited = true;
            }
        });
        dialog_footer(ui, &mut closed, t("Create DNA"), st.dna().is_some(), &mut go_now, |_ui| {});
    });
    if xclosed {
        closed = true;
    }
    if go_now && !closed {
        if let Some(data) = st.product() {
            actions.push(Action::CreateProduct(data));
            closed = true;
        }
    }
    !closed
}

#[cfg(test)]
mod tests {
    use super::*;
    use genecraft::model::Topology;

    #[test]
    fn state_translates_and_builds_a_dna_document() {
        let mut st = RevTransState::new(None);
        assert!(st.dna().is_none());
        assert!(st.product().is_none());
        st.protein = "MVSK".to_string();
        st.refresh();
        assert_eq!(st.dna().unwrap(), b"ATGGTTTCTAAA");
        assert_eq!(st.product_name, "Reverse Translated");
        // human table gives different codons
        st.table = BackTable::Human;
        st.refresh();
        assert_eq!(st.dna().unwrap(), b"ATGGTGAGCAAG");
        let data = st.product().unwrap();
        assert!(!data.circular);
        assert_eq!(data.history_title, "Reverse Translation");
        assert_eq!(data.seq, b"ATGGTGAGCAAG".to_vec());
        assert_eq!(data.features.len(), 1);
        assert_eq!(data.features[0].ftype, "CDS");
        assert_eq!(data.features[0].qualifier("translation"), Some("MVSK"));
        assert!(data.description.contains("Human"));
        assert_eq!(format_dna(b"ATGGTGAGCAAG"), "ATG GTG AGC AAG");
        // three-letter input works too
        st.protein = "Met Val Ser Lys".to_string();
        st.refresh();
        assert_eq!(st.dna().unwrap(), b"ATGGTGAGCAAG");
        // unchanged protein keeps the default name
        assert_eq!(st.product().unwrap().name, "Reverse Translated");
    }

    #[test]
    fn document_prefill_and_codon_usage() {
        let seq = b"ATGGCGGCGGCGGAAGCGGAAGCGGCGGCGGAA".to_vec();
        let mut doc = DnaDoc::new(1, "codon_doc.dna", seq.clone());
        doc.topology = Topology::Linear;
        let mut f = Feature::new(7, "testORF", "CDS", 0, 33, 1, "#00c853");
        f.set_qualifier("translation", "MAAAEAEAAAE");
        doc.features.push(f);
        doc.selected_feature = Some(7);
        let mut st = RevTransState::new(Some(&doc));
        assert_eq!(st.protein, "MAAAEAEAAAE");
        assert_eq!(st.prefill.as_ref().map(|p| p.0.as_str()), Some("testORF"));
        assert_eq!(st.product_name, "testORF (reverse translated)");
        // E. coli codons by default
        st.refresh();
        assert_eq!(st.dna().unwrap(), b"ATGGCTGCTGCTGAAGCTGAAGCTGCTGCTGAA");
        assert!(st.source_label().contains("E. coli"));
        // document codons: GCG for alanine, GAA for glutamate - back to the document's own sequence
        st.doc_table = true;
        st.refresh();
        assert_eq!(st.dna().unwrap(), &seq[..]);
        let dn = st.doc_name.clone().unwrap();
        assert!(dn.contains("codon_doc"), "{}", dn);
        assert!(st.source_label().contains(&dn));
        let data = st.product().unwrap();
        assert!(data.description.contains(&format!("codon usage of {}", dn)), "{}", data.description);
        assert_eq!(data.extra_parents, vec![dn]);
        assert_eq!(data.features[0].name, "testORF (reverse translated)");
        assert_eq!(data.features[0].qualifier("translation"), Some("MAAAEAEAAAE"));
        // the shortcut button re-fills the protein after editing
        st.protein.clear();
        st.refresh();
        assert!(st.dna().is_none());
        let (_, p) = st.prefill.clone().unwrap();
        st.protein = p;
        st.refresh();
        assert!(st.dna().is_some());
    }
}
