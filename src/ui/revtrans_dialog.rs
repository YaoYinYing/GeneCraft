//! Reverse Translation (back-translation) dialog: a protein sequence is turned into coding DNA
//! with the preferred codons of a host (E. coli, human, S. cerevisiae) or with the codon usage
//! of the open document. The optional codon optimization step keeps the host's codons but swaps
//! synonymous ones where the sequence would carry restriction sites to avoid or runs of
//! identical bases.

use super::cloning_dialogs::dialog_footer;
use super::dialogs::{field_label, modal, status_box};
use super::theme;
use super::{Action, ProductData};
use eframe::egui::{self, Stroke};
use genecraft::codon::{self, CodonUsage};
use genecraft::i18n::{t, tf};
use genecraft::codon_opt::{self, OptOptions, OptResult};
use genecraft::model::{DnaDoc, Feature, HistoryKind, ViewTab};
use genecraft::revtrans::{self, BackTable, RevTransResult};

/// Length of a run of identical bases the optimizer breaks when the option is on.
pub const HOMOPOLYMER_LIMIT: usize = 5;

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
    /// Codon optimization: remove the listed restriction sites and break runs of identical bases
    /// with synonymous codon swaps.
    pub optimize: bool,
    /// Restriction enzymes to keep out of the sequence, separated by commas or spaces.
    pub avoid_text: String,
    /// Break runs of five or more identical bases.
    pub break_homopolymers: bool,
    /// The optimized sequence (only computed while `optimize` is on).
    pub opt_result: Option<Result<OptResult, String>>,
    /// Inputs the results were computed from, so a frame with unchanged inputs does not redo the
    /// optimization.
    cache: Option<(String, BackTable, bool, bool, String, bool)>,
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
            optimize: false,
            avoid_text: codon_opt::DEFAULT_AVOID.join(", "),
            break_homopolymers: true,
            opt_result: None,
            cache: None,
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
            Some((name, protein)) if self.protein.trim() == protein => {
                if self.optimize {
                    tf("{} (codon optimized)", &[name])
                } else {
                    tf("{} (reverse translated)", &[name])
                }
            }
            _ => t(if self.optimize { "Codon Optimized" } else { "Reverse Translated" }).to_string(),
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
        let key = (self.protein.clone(), self.table, self.doc_table, self.optimize, self.avoid_text.clone(), self.break_homopolymers);
        if self.cache.as_ref() == Some(&key) {
            return;
        }
        let usage = if self.doc_table { self.doc_usage.as_ref() } else { None };
        self.result = revtrans::reverse_translate(&self.protein, self.table, usage);
        self.opt_result = if self.optimize {
            let opts = OptOptions {
                avoid: parse_avoid(&self.avoid_text),
                max_homopolymer: if self.break_homopolymers { HOMOPOLYMER_LIMIT } else { 0 },
            };
            Some(codon_opt::optimize(&self.protein, self.table, usage, &opts))
        } else {
            None
        };
        self.cache = Some(key);
        if !self.product_name_edited {
            self.product_name = self.default_name();
        }
    }

    /// The DNA to create: the optimized sequence while optimizing, otherwise the plain
    /// back-translation; `None` when there is no result.
    pub fn dna(&self) -> Option<&[u8]> {
        if self.optimize {
            match &self.opt_result {
                Some(Ok(r)) if !r.dna.is_empty() => Some(&r.dna),
                _ => None,
            }
        } else {
            match &self.result {
                Ok(r) if !r.dna.is_empty() => Some(&r.dna),
                _ => None,
            }
        }
    }

    /// The new DNA document, ready to be created, when there is a result.
    pub fn product(&self) -> Option<ProductData> {
        let dna = self.dna()?.to_vec();
        let name = if self.product_name.trim().is_empty() { self.default_name() } else { self.product_name.trim().to_string() };
        let protein_clean: String = revtrans::protein_of(&dna).chars().filter(|c| *c != '*').collect();
        let mut feat = Feature::new(1, &name, "CDS", 0, dna.len(), 1, "#00c853");
        feat.set_qualifier("translation", &protein_clean);
        let src = self.source_label();
        let (details, note, title) = if self.optimize {
            let r = match &self.opt_result {
                Some(Ok(r)) => r,
                _ => return None,
            };
            let details = tf(
                "Codon-optimized reverse translation of the protein ({} aa) into {} bp of coding DNA using {}.",
                &[&r.residues.to_string(), &dna.len().to_string(), &src],
            );
            (details, t("Created by codon optimization"), t("Codon Optimization"))
        } else {
            let r = match &self.result {
                Ok(r) if !r.dna.is_empty() => r,
                _ => return None,
            };
            let details = tf(
                "Reverse translation of the protein ({} aa) into {} bp of coding DNA using {}.",
                &[&r.residues.to_string(), &dna.len().to_string(), &src],
            );
            (details, t("Created by reverse translation"), t("Reverse Translation"))
        };
        feat.set_qualifier("note", note);
        Some(ProductData {
            name,
            seq: dna,
            features: vec![feat],
            primers: Vec::new(),
            circular: false,
            description: details.clone(),
            history_title: title.to_string(),
            history_details: details,
            history_kind: HistoryKind::Edit,
            extra_parents: self.doc_name.clone().into_iter().collect(),
            view_tab: Some(ViewTab::Sequence),
        })
    }
}

/// Enzyme names from the "Restriction sites to avoid" field: separated by commas, semicolons or
/// whitespace.
pub fn parse_avoid(text: &str) -> Vec<String> {
    text.split(|c: char| c == ',' || c == ';' || c.is_whitespace())
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
        .collect()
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
        ui.add_space(6.0);
        // codon optimization options
        ui.checkbox(&mut st.optimize, egui::RichText::new(t("Optimize for expression (codon optimization)")).size(11.5));
        if st.optimize {
            ui.add_space(2.0);
            ui.horizontal(|ui| {
                field_label(ui, t("Restriction sites to avoid"));
                theme::text_edit(ui, &mut st.avoid_text, "EcoRI, BamHI, …", 430.0);
            });
            ui.horizontal(|ui| {
                ui.checkbox(&mut st.break_homopolymers, egui::RichText::new(t("Break runs of 5 or more identical bases")).size(11.5));
                ui.label(
                    egui::RichText::new(t("Only synonymous codons are swapped, so the protein and the codon source stay the same."))
                        .size(10.5)
                        .color(theme::TEXT_FAINT()),
                );
            });
        }
        ui.add_space(8.0);
        // status
        let plain_error = |e: &str| -> Vec<String> {
            if e.is_empty() { vec![t("Enter a protein sequence to translate.").to_string()] } else { vec![error_text(e)] }
        };
        if st.optimize {
            match st.opt_result.as_ref() {
                Some(Ok(r)) => {
                    let gc = format!("{:.1}", r.gc);
                    let mut lines = vec![
                        tf(
                            "{} amino acids → {} codons, {} bp · GC {}%",
                            &[&r.residues.to_string(), &r.codons.to_string(), &r.dna.len().to_string(), &gc],
                        ),
                        tf("Codon source: {}", &[&st.source_label()]),
                        tf(
                            "Restriction sites avoided: {} → {} · homopolymer runs: {} → {} · {} synonymous codon swap(s)",
                            &[
                                &r.sites_before.len().to_string(),
                                &r.sites_after.len().to_string(),
                                &r.homopolymers_before.to_string(),
                                &r.homopolymers_after.to_string(),
                                &r.swaps.to_string(),
                            ],
                        ),
                    ];
                    let pct = format!("{:.0}", r.preferred_share * 100.0);
                    match r.cai {
                        Some(cai) => lines.push(tf("Preferred codons: {}% · codon adaptation index (CAI): {}", &[&pct, &format!("{:.2}", cai)])),
                        None => lines.push(tf("Preferred codons: {}%", &[&pct])),
                    }
                    if !r.sites_after.is_empty() {
                        let list: Vec<String> = r.sites_after.iter().map(|s| format!("{} @ {}", s.enzyme, s.pos + 1)).collect();
                        lines.push(tf("Sites that no synonymous codon can remove: {}", &[&list.join(", ")]));
                    }
                    if r.homopolymers_after > 0 {
                        lines.push(tf("{} homopolymer run(s) remain.", &[&r.homopolymers_after.to_string()]));
                    }
                    if !r.unknown.is_empty() {
                        lines.push(tf("Unknown enzyme name(s) ignored: {}", &[&r.unknown.join(", ")]));
                    }
                    for w in &r.warnings {
                        lines.push(warning_text(w));
                    }
                    let clean = r.sites_after.is_empty() && r.homopolymers_after == 0;
                    status_box(ui, clean, t("Ready to Create DNA"), &lines);
                }
                Some(Err(e)) => status_box(ui, false, t("Enter a Protein Sequence"), &plain_error(e)),
                None => status_box(ui, false, t("Enter a Protein Sequence"), &plain_error("")),
            }
        } else {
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
                Err(e) => status_box(ui, false, t("Enter a Protein Sequence"), &plain_error(e)),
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

    #[test]
    fn optimization_mode_removes_sites_and_builds_an_optimized_product() {
        let mut st = RevTransState::new(None);
        st.protein = "MEFG".to_string();
        st.refresh();
        // plain back-translation keeps the EcoRI site over GAA TTC
        assert_eq!(st.dna().unwrap(), b"ATGGAATTCGGT");
        assert_eq!(st.product_name, "Reverse Translated");
        // codon optimization breaks it with one synonymous swap
        st.optimize = true;
        st.avoid_text = "EcoRI".to_string();
        st.break_homopolymers = false;
        st.refresh();
        assert_eq!(st.dna().unwrap(), b"ATGGAGTTCGGT");
        assert_eq!(st.product_name, "Codon Optimized");
        let data = st.product().unwrap();
        assert_eq!(data.seq, b"ATGGAGTTCGGT".to_vec());
        assert_eq!(data.history_title, "Codon Optimization");
        assert!(data.description.contains("Codon-optimized"), "{}", data.description);
        assert_eq!(data.features[0].note(), "Created by codon optimization");
        assert_eq!(data.features[0].qualifier("translation"), Some("MEFG"));
        let r = match &st.opt_result {
            Some(Ok(r)) => r,
            _ => panic!("optimization result expected"),
        };
        assert_eq!(r.sites_before.len(), 1);
        assert!(r.sites_after.is_empty());
        assert_eq!(r.swaps, 1);
        // homopolymer breaking is on by default: M K K K has nine A's in a row
        st.avoid_text = String::new();
        st.break_homopolymers = true;
        st.protein = "MKKK".to_string();
        st.refresh();
        let dna = st.dna().unwrap().to_vec();
        let s = String::from_utf8_lossy(&dna).to_string();
        assert!(!s.contains("AAAAA"), "{}", s);
        assert_eq!(revtrans::protein_of(&dna), "MKKK");
        // switching optimization off returns the plain sequence and name
        st.optimize = false;
        st.refresh();
        assert_eq!(st.dna().unwrap(), b"ATGAAAAAAAAA");
        assert_eq!(st.product_name, "Reverse Translated");
        assert_eq!(st.product().unwrap().history_title, "Reverse Translation");
        // the default enzyme list is prefilled and editable
        let fresh = RevTransState::new(None);
        assert!(fresh.avoid_text.contains("EcoRI") && fresh.avoid_text.contains("BsaI"));
        assert!(fresh.break_homopolymers);
        assert!(!fresh.optimize);
        assert_eq!(parse_avoid("EcoRI, BamHI;XhoI  SalI"), vec!["EcoRI", "BamHI", "XhoI", "SalI"]);
    }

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

    fn frame(ctx: &egui::Context, st: &mut RevTransState) -> Vec<String> {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::Vec2::new(1280.0, 1000.0))),
            ..Default::default()
        };
        let out = ctx.run(input, |ctx| {
            let mut actions: Vec<Action> = Vec::new();
            let _ = revtrans_dialog(ctx, st, &mut actions);
        });
        texts(&out.shapes)
    }

    #[test]
    fn optimization_report_is_shown_in_the_dialog() {
        let ctx = test_ctx();
        let mut st = RevTransState::new(None);
        st.protein = "MEFG".to_string();
        st.table = BackTable::Ecoli;
        let _ = frame(&ctx, &mut st);
        let all = frame(&ctx, &mut st);
        // the option starts unticked and the plain report has no optimization lines
        assert!(all.iter().any(|t| t == "Optimize for expression (codon optimization)"), "{:?}", all);
        assert!(all.iter().any(|t| t == "Ready to Create DNA"), "{:?}", all);
        assert!(!all.iter().any(|t| t.contains("Restriction sites avoided")), "{:?}", all);
        // tick it: the report names the sites before → after, the swaps and the codon quality
        st.optimize = true;
        let all = frame(&ctx, &mut st);
        assert!(all.iter().any(|t| t == "Restriction sites to avoid"), "{:?}", all);
        assert!(all.iter().any(|t| t == "Break runs of 5 or more identical bases"), "{:?}", all);
        assert!(all.iter().any(|t| t.contains("Restriction sites avoided: 1 → 0")), "{:?}", all);
        assert!(all.iter().any(|t| t == "Preferred codons: 75%"), "{:?}", all);
        // the shown DNA is the optimized one (codons ten per line in the preview box)
        assert!(all.iter().any(|t| t.replace(' ', "") == "ATGGAGTTCGGT"), "{:?}", all);
        // a document reference adds the CAI and the doc name
        let mut doc = DnaDoc::new(1, "codon_doc.dna", b"ATGGAATTCGATGAATTCGATGAATTCGAT".to_vec());
        doc.topology = Topology::Linear;
        let mut st = RevTransState::new(Some(&doc));
        st.protein = "MEF".to_string();
        st.doc_table = true;
        st.optimize = true;
        st.avoid_text = "EcoRI".to_string();
        let _ = frame(&ctx, &mut st);
        let all = frame(&ctx, &mut st);
        assert!(all.iter().any(|t| t.contains("codon adaptation index (CAI)")), "{:?}", all);
        // an unknown enzyme name is called out and the rest still works
        st.avoid_text = "EcoRI, MadeUpI".to_string();
        let all = frame(&ctx, &mut st);
        assert!(all.iter().any(|t| t == "Unknown enzyme name(s) ignored: MadeUpI"), "{:?}", all);
        assert!(all.iter().any(|t| t.contains("Restriction sites avoided: 1 → 0")), "{:?}", all);
    }
}
