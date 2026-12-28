//! Auto Primer Design dialog: end-to-end primer / PCR / assembly protocols for
//! Gibson and Golden Gate assemblies, and (batch) mutagenesis primers from protein changes
//! (e.g. L72M, E8K) with an optional species codon-usage table and an "Ignore WT" option.

use super::cloning_dialogs::{build_sources, SourceDoc, GG_ENZYMES};
use super::dialogs::{field_label, modal};
use super::theme;
use super::{Action, PrimerDraft};
use eframe::egui::{self, Color32, Stroke, Ui, Vec2};
use genecraft::cloning;
use genecraft::homology::{self, HomologyOptions};
use genecraft::i18n::{t, tf};
use genecraft::model::DnaDoc;
use genecraft::primer_design::{self, CodonSpecies, DesignedPrimer, DesignResult, MutagenesisOptions};
use genecraft::sequtil::TmModel;

/// One reaction of a mutagenesis run: the change(s) it makes — one, or several proximal changes
/// merged into one reaction — and their designs (or the reason a change could not be designed).
pub struct MutEntry {
    pub input: String,
    pub outcome: Result<Vec<DesignResult>, String>,
    /// Labels of the changes made in this reaction (more than one when changes were merged).
    pub changes: Vec<String>,
}

impl MutEntry {
    /// True when several proximal changes were merged into this one reaction.
    pub fn merged(&self) -> bool {
        self.changes.len() > 1
    }
}

pub struct PrimerDesignState {
    pub tab: usize,
    // assembly tab
    pub sources: Vec<SourceDoc>,
    /// 0 = Gibson assembly, 1 = Golden Gate.
    pub strategy: usize,
    pub vector_idx: usize,
    pub insert_idxs: Vec<usize>,
    pub enzyme: String,
    pub dirty: bool,
    pub asm: Option<Result<DesignResult, Vec<String>>>,
    // mutagenesis tab
    pub doc_id: u64,
    /// Protein-coding features of the active document: (id, label).
    pub features: Vec<(u32, String)>,
    pub feature_sel: usize,
    /// One change (`L72M`) or a batch (`L72M, E8K, R100*`).
    pub mutation: String,
    /// Codon-usage species used for the new residue; `None` = minimal-change codon.
    pub species: Option<CodonSpecies>,
    /// Recently used species codes, most recent first (at most 5).
    pub recent_species: Vec<String>,
    /// Skip the wild-type residue check.
    pub ignore_wt: bool,
    /// Melting-temperature model used for every primer Tm (saved in the settings).
    pub tm_model: TmModel,
    /// Set when species / Ignore WT / recent list changed, so the app can save the settings.
    pub settings_dirty: bool,
    pub mut_res: Option<Result<Vec<MutEntry>, String>>,
}

fn is_protein_feature(f: &genecraft::model::Feature) -> bool {
    f.is_cds() || f.qualifier("translation").is_some() || f.segments.iter().any(|s| s.translated)
}

impl PrimerDesignState {
    pub fn new(open_docs: &[DnaDoc], active: usize) -> Self {
        let sources = build_sources(open_docs);
        let active_doc = open_docs.get(active);
        let active_is_linear_open = active_doc.map(|d| !d.is_circular()).unwrap_or(false);
        let mut vector_idx = if active < sources.len() { active } else { 0 };
        if active_is_linear_open {
            if let Some(i) = open_docs.iter().position(|d| d.is_circular()) {
                vector_idx = i;
            }
        }
        let mut insert_idxs = Vec::new();
        let preferred = if active_is_linear_open && active != vector_idx && active < sources.len() {
            Some(active)
        } else {
            sources
                .iter()
                .enumerate()
                .find(|(i, s)| *i != vector_idx && s.is_open && !s.doc.is_circular())
                .or_else(|| sources.iter().enumerate().find(|(i, s)| *i != vector_idx && !s.doc.is_circular()))
                .map(|(i, _)| i)
        };
        if let Some(i) = preferred {
            insert_idxs.push(i);
        }
        let (features, doc_id) = match active_doc {
            Some(d) => (protein_features(d), d.doc_id),
            None => (Vec::new(), 0),
        };
        PrimerDesignState {
            tab: 0,
            sources,
            strategy: 0,
            vector_idx,
            insert_idxs,
            enzyme: "BsaI".to_string(),
            dirty: true,
            asm: None,
            doc_id,
            features,
            feature_sel: 0,
            mutation: String::new(),
            species: Some(CodonSpecies::Ecoli),
            recent_species: Vec::new(),
            ignore_wt: false,
            tm_model: genecraft::sequtil::tm_model(),
            settings_dirty: false,
            mut_res: None,
        }
    }

    /// Switch the Tm model: it applies immediately to every Tm in the app, is remembered in the
    /// settings, and the designs are recomputed with it.
    pub fn set_tm_model(&mut self, m: TmModel) {
        if m != self.tm_model {
            self.tm_model = m;
            genecraft::sequtil::set_tm_model(m);
            self.settings_dirty = true;
            self.mut_res = None;
            self.dirty = true;
            self.asm = None;
        }
    }

    /// Apply the remembered codon-usage species and Ignore WT setting (from the settings file).
    pub fn apply_preferences(&mut self, species_code: &str, recent: &[String], ignore_wt: bool) {
        self.species = if species_code.eq_ignore_ascii_case("minimal") || species_code.is_empty() { None } else { CodonSpecies::from_code(species_code).or(Some(CodonSpecies::Ecoli)) };
        self.recent_species = recent.iter().filter(|c| CodonSpecies::from_code(c).is_some()).cloned().collect();
        self.recent_species.truncate(5);
        self.ignore_wt = ignore_wt;
        self.settings_dirty = false;
    }

    pub fn options(&self) -> MutagenesisOptions {
        MutagenesisOptions { species: self.species, ignore_wt: self.ignore_wt }
    }

    /// True once after the species / Ignore WT setting changed (for saving the settings).
    pub fn take_settings_dirty(&mut self) -> bool {
        std::mem::take(&mut self.settings_dirty)
    }

    /// Recompute the assembly primer design from the current substrates.
    pub fn refresh_assembly(&mut self) {
        self.dirty = false;
        if self.sources.is_empty() {
            self.asm = Some(Err(vec![t("Open a vector and an insert first.").to_string()]));
            return;
        }
        if self.vector_idx >= self.sources.len() {
            self.vector_idx = 0;
        }
        self.insert_idxs.retain(|&i| i != self.vector_idx && i < self.sources.len());
        let vector = &self.sources[self.vector_idx].doc;
        let inserts: Vec<&DnaDoc> = self.insert_idxs.iter().map(|&i| &self.sources[i].doc).collect();
        if self.strategy == 0 {
            let opts = HomologyOptions::default();
            let ev = homology::evaluate_homology(vector, &inserts, opts);
            if !ev.ok || ev.product.is_none() {
                let msg = if ev.messages.is_empty() { vec![t("The assembly could not be evaluated.").to_string()] } else { ev.messages.clone() };
                self.asm = Some(Err(msg));
            } else {
                self.asm = Some(Ok(primer_design::design_gibson_primers(&ev, vector, &inserts, opts)));
            }
        } else {
            let mut parts: Vec<&DnaDoc> = vec![vector];
            parts.extend(inserts.iter().copied());
            let ev = cloning::evaluate_golden_gate(&parts, &self.enzyme);
            if !ev.ok || ev.product.is_none() {
                let msg = if ev.messages.is_empty() { vec![t("The assembly could not be evaluated.").to_string()] } else { ev.messages.clone() };
                self.asm = Some(Err(msg));
            } else {
                self.asm = Some(Ok(primer_design::design_gg_primers(&ev, &parts, &self.enzyme)));
            }
        }
    }

    /// Design mutagenesis primers for the input (one change or a batch) on the chosen feature
    /// of the active doc. The designer merges proximal changes into the fewest reactions.
    pub fn run_mutagenesis(&mut self, docs: &[DnaDoc], active: usize) {
        let Some(doc) = docs.get(active) else {
            self.mut_res = Some(Err(t("Open a DNA document first.").to_string()));
            return;
        };
        let Some((fid, _)) = self.features.get(self.feature_sel).cloned() else {
            self.mut_res = Some(Err(t("This document has no protein-coding (CDS) feature to mutate.").to_string()));
            return;
        };
        let Some(f) = doc.feature(fid) else {
            self.mut_res = Some(Err(t("The selected feature no longer exists.").to_string()));
            return;
        };
        let reactions = match primer_design::design_mutagenesis_batch(doc, f, &self.mutation, self.options()) {
            Ok(v) => v,
            Err(e) => {
                self.mut_res = Some(Err(e));
                return;
            }
        };
        let entries: Vec<MutEntry> = reactions
            .into_iter()
            .map(|r| MutEntry { input: r.label, changes: r.changes.iter().map(|c| c.label()).collect(), outcome: r.outcome })
            .collect();
        if let Some(sp) = self.species {
            let code = sp.code().to_string();
            self.recent_species.retain(|c| *c != code);
            self.recent_species.insert(0, code);
            self.recent_species.truncate(5);
            self.settings_dirty = true;
        }
        self.mut_res = Some(Ok(entries));
    }

    /// Every design result shown in the active tab (for the PDF / Word export).
    pub fn current_results(&self) -> Vec<DesignResult> {
        if self.tab == 0 {
            match &self.asm {
                Some(Ok(r)) => vec![r.clone()],
                _ => Vec::new(),
            }
        } else {
            match &self.mut_res {
                Some(Ok(entries)) => entries.iter().filter_map(|e| e.outcome.as_ref().ok()).flatten().cloned().collect(),
                _ => Vec::new(),
            }
        }
    }
}

fn protein_features(doc: &DnaDoc) -> Vec<(u32, String)> {
    let mut out = Vec::new();
    for f in &doc.features {
        if !is_protein_feature(f) {
            continue;
        }
        let dna = genecraft::mutations::feature_dna(f, &doc.seq, doc.seq.len());
        let aa = genecraft::mutations::translate_feature(f, &dna);
        let len = aa.trim_end_matches('*').chars().count();
        let label = if len > 0 { format!("{} ({} aa, {})", f.name, len, f.ftype) } else { format!("{} ({})", f.name, f.ftype) };
        out.push((f.id, label));
    }
    out
}

fn status_pill(ui: &mut Ui, res: &DesignResult) {
    if res.ok {
        theme::badge(ui, t("Validated"), theme::GREEN_SOFT(), theme::GREEN());
    } else {
        theme::badge(ui, t("Incomplete"), theme::RED_SOFT(), theme::RED());
    }
}

/// A free primer name for `doc`: `want` itself, or `want (2)`, `want (3)`… when a primer of that
/// name already exists (names are compared case-insensitively, ignoring surrounding spaces).
fn unique_primer_name(doc: &DnaDoc, want: &str) -> String {
    let taken = |name: &str| doc.primers.iter().any(|p| p.name.trim().eq_ignore_ascii_case(name));
    if !taken(want.trim()) {
        return want.trim().to_string();
    }
    let mut k = 2;
    loop {
        let cand = format!("{} ({})", want.trim(), k);
        if !taken(&cand) {
            return cand;
        }
        k += 1;
    }
}

/// The primer sequence; the bases that differ from the template (the carried mutation) are
/// drawn in bold red on a pale red ground.
fn primer_sequence_label(ui: &mut Ui, p: &DesignedPrimer) {
    if p.mismatches.is_empty() {
        ui.add(egui::Label::new(egui::RichText::new(&p.sequence).font(theme::mono(12.0)).color(theme::TEXT())).wrap());
        return;
    }
    let mut job = egui::text::LayoutJob::default();
    job.wrap.max_width = ui.available_width().max(40.0);
    job.wrap.break_anywhere = true;
    let normal = egui::TextFormat { font_id: theme::mono(12.0), color: theme::TEXT(), ..Default::default() };
    let marked = egui::TextFormat { font_id: theme::mono_bold(12.0), color: theme::RED(), background: theme::RED_SOFT(), ..Default::default() };
    let mut start = 0usize;
    for (i, ch) in p.sequence.chars().enumerate() {
        if p.mismatches.contains(&i) {
            if i > start {
                job.append(&p.sequence[start..i], 0.0, normal.clone());
            }
            job.append(&ch.to_string(), 0.0, marked.clone());
            start = i + 1;
        }
    }
    if start < p.sequence.len() {
        job.append(&p.sequence[start..], 0.0, normal);
    }
    ui.add(egui::Label::new(job).wrap());
}

fn result_card(ui: &mut Ui, res: &DesignResult, actions: &mut Vec<Action>, target: Option<&DnaDoc>, mutagenesis: bool) {
    ui.horizontal(|ui| {
        status_pill(ui, res);
        ui.label(egui::RichText::new(&res.title).font(theme::bold(13.0)).color(theme::TEXT()));
        theme::right_row(ui, |ui| {
            if theme::soft_button(ui, t("Copy Protocol")).clicked() {
                actions.push(Action::CopyText { text: res.protocol_text(), label: t("primer design protocol").to_string() });
            }
        });
    });
    for m in &res.messages {
        ui.label(egui::RichText::new(format!("• {}", m)).size(11.5).color(if res.ok { theme::TEXT_MUTED() } else { theme::RED() }));
    }
    if !res.primers.is_empty() {
        ui.add_space(4.0);
        let has_mismatch = res.primers.iter().any(|p| !p.mismatches.is_empty());
        ui.horizontal(|ui| {
            field_label(ui, t("Primers (5' → 3')"));
            if has_mismatch {
                theme::right_row(ui, |ui| {
                    // legend for the red mismatched bases (the mutation carried by the primer)
                    ui.label(egui::RichText::new(t("Red = base that differs from the template (mutation)")).size(10.5).color(theme::RED()));
                });
            }
        });
        for p in &res.primers {
            egui::Frame::NONE.fill(theme::BG_SOFT()).stroke(Stroke::new(1.0, theme::BORDER_SOFT())).corner_radius(6).inner_margin(egui::Margin::symmetric(8, 5)).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new(&p.name).font(theme::bold(12.0)).color(theme::ACCENT_DARK()));
                    ui.label(egui::RichText::new(tf("{} nt · annealing {} nt · Tm {} °C · GC {}%", &[&p.len().to_string(), &p.anneal_len.to_string(), &format!("{:.1}", p.tm), &format!("{:.0}", p.gc)])).size(11.0).color(theme::TEXT_MUTED()));
                    theme::right_row(ui, |ui| {
                        if ui.small_button(t("Copy")).clicked() {
                            actions.push(Action::CopyText { text: p.sequence.clone(), label: format!("{} sequence", p.name) });
                        }
                        // import the designed primer into the primer list of the open document
                        if let Some(doc) = target {
                            let unique = unique_primer_name(doc, &p.name);
                            let hint = if unique != p.name.trim() {
                                tf("“{}” already exists in {} — it will be saved as “{}”", &[p.name.trim(), &doc.display_name(), &unique])
                            } else {
                                tf("Adds {} to the primer list of {}", &[&p.name, &doc.display_name()])
                            };
                            if ui.small_button(t("Add to Primers")).on_hover_text(hint).clicked() {
                                actions.push(Action::SavePrimer(PrimerDraft {
                                    id: None,
                                    name: unique,
                                    sequence: p.sequence.clone(),
                                    description: format!("{} — {}", t("Auto Primer Design"), res.title),
                                    // mutagenesis primers may align to the template with mismatches
                                    mutagenesis,
                                }));
                            }
                        }
                    });
                });
                primer_sequence_label(ui, p);
                if !p.note.is_empty() {
                    ui.label(egui::RichText::new(&p.note).size(11.0).color(theme::TEXT_MUTED()));
                }
            });
            ui.add_space(4.0);
        }
    }
    if !res.programs.is_empty() {
        ui.add_space(4.0);
        field_label(ui, t("PCR programmes"));
        for (name, prog) in &res.programs {
            ui.add(egui::Label::new(egui::RichText::new(format!("{}: {}", name, prog.text())).font(theme::mono(11.0)).color(theme::TEXT())).wrap());
        }
    }
    if !res.steps.is_empty() {
        ui.add_space(4.0);
        field_label(ui, t("Workflow"));
        for (i, step) in res.steps.iter().enumerate() {
            ui.horizontal_wrapped(|ui| {
                ui.label(egui::RichText::new(format!("{}.", i + 1)).font(theme::bold(11.5)).color(theme::ACCENT_DARK()));
                ui.add(egui::Label::new(egui::RichText::new(step).size(11.5).color(theme::TEXT())).wrap());
            });
        }
    }
    if !res.validations.is_empty() {
        ui.add_space(4.0);
        field_label(ui, t("In-silico validation"));
        for v in &res.validations {
            ui.horizontal_wrapped(|ui| {
                if v.ok {
                    ui.label(egui::RichText::new("[OK]").font(theme::mono_bold(10.5)).color(theme::GREEN()));
                } else {
                    ui.label(egui::RichText::new("[FAILED]").font(theme::mono_bold(10.5)).color(theme::RED()));
                }
                ui.label(egui::RichText::new(&v.label).font(theme::bold(11.5)).color(theme::TEXT()));
                ui.add(egui::Label::new(egui::RichText::new(&v.detail).size(11.5).color(theme::TEXT_MUTED())).wrap());
            });
        }
    }
    if !res.diagnostics.is_empty() {
        ui.add_space(4.0);
        field_label(ui, t("Read-only checks"));
        for d in &res.diagnostics {
            ui.add(egui::Label::new(egui::RichText::new(format!("· {}", d)).size(11.5).color(theme::TEXT_MUTED())).wrap());
        }
    }
}

fn error_lines(ui: &mut Ui, lines: &[String]) {
    egui::Frame::NONE.fill(theme::RED_SOFT()).stroke(Stroke::new(1.0, theme::RED())).corner_radius(6).inner_margin(egui::Margin::symmetric(10, 7)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.label(egui::RichText::new(t("Cannot design primers yet")).font(theme::bold(12.0)).color(theme::RED()));
        for m in lines {
            ui.add(egui::Label::new(egui::RichText::new(format!("• {}", m)).size(11.5).color(theme::TEXT())).wrap());
        }
    });
}

fn assembly_tab(ui: &mut Ui, st: &mut PrimerDesignState, target: Option<&DnaDoc>, actions: &mut Vec<Action>) {
    if st.dirty || st.asm.is_none() {
        st.refresh_assembly();
    }
    ui.horizontal_top(|ui| {
        // left: designed protocol
        ui.vertical(|ui| {
            ui.set_width(560.0);
            egui::Frame::NONE.fill(theme::BG_SOFT()).stroke(Stroke::new(1.0, theme::BORDER_SOFT())).corner_radius(8).inner_margin(egui::Margin::symmetric(10, 8)).show(ui, |ui| {
                ui.set_width(540.0);
                egui::ScrollArea::vertical().id_salt("primer_design_asm_scroll").max_height(430.0).auto_shrink([false, false]).show(ui, |ui| {
                    match &st.asm {
                        Some(Ok(res)) => result_card(ui, res, actions, target, false),
                        Some(Err(lines)) => error_lines(ui, lines),
                        None => {
                            ui.label(egui::RichText::new(t("Choose the substrates on the right.")).size(11.5).color(theme::TEXT_FAINT()));
                        }
                    }
                });
            });
            ui.add_space(8.0);
            ui.add(
                egui::Label::new(
                    egui::RichText::new(t(
                        "Primers are designed from the evaluated assembly: inserts get 5' tails homologous to their neighbours (Gibson) or Type IIS sites with 4-nt overhangs (Golden Gate), the vector is opened by PCR, and every design is checked by in-silico PCR and re-assembly before it is shown.",
                    ))
                    .size(11.5)
                    .color(theme::TEXT_MUTED()),
                )
                .wrap(),
            );
        });
        ui.add_space(14.0);
        // right: substrates
        ui.vertical(|ui| {
            ui.set_width(320.0);
            field_label(ui, t("Strategy"));
            ui.horizontal(|ui| {
                if ui.selectable_label(st.strategy == 0, egui::RichText::new(t("Gibson Assembly")).size(11.5)).clicked() && st.strategy != 0 {
                    st.strategy = 0;
                    st.dirty = true;
                }
                if ui.selectable_label(st.strategy == 1, egui::RichText::new(t("Golden Gate")).size(11.5)).clicked() && st.strategy != 1 {
                    st.strategy = 1;
                    st.dirty = true;
                }
            });
            ui.add_space(6.0);
            field_label(ui, t("Vector (backbone)"));
            let vidx = st.vector_idx;
            egui::ComboBox::from_id_salt("primer_design_vector_combo")
                .width(320.0)
                .selected_text(egui::RichText::new(st.sources.get(vidx).map(|s| s.label.clone()).unwrap_or_default()).size(11.5))
                .show_ui(ui, |ui| {
                    for (i, s) in st.sources.iter().enumerate() {
                        if ui.selectable_value(&mut st.vector_idx, i, egui::RichText::new(s.label.clone()).size(11.5)).changed() {
                            st.vector_idx = i;
                            st.insert_idxs.retain(|&x| x != i);
                            st.dirty = true;
                        }
                    }
                });
            ui.add_space(6.0);
            field_label(ui, t("Inserts (in assembly order)"));
            let mut remove: Option<usize> = None;
            let ins_len = st.insert_idxs.len();
            for (k, &idx) in st.insert_idxs.iter().enumerate() {
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new(format!("{}.", k + 1)).font(theme::bold(11.5)).color(theme::TEXT_MUTED()));
                    ui.label(egui::RichText::new(st.sources.get(idx).map(|s| s.label.clone()).unwrap_or_default()).size(11.5));
                    if ui.small_button("×").clicked() {
                        remove = Some(idx);
                    }
                });
            }
            if ins_len == 0 {
                ui.label(egui::RichText::new(t("No inserts added yet.")).size(11.5).color(theme::TEXT_FAINT()));
            }
            if let Some(r) = remove {
                st.insert_idxs.retain(|&x| x != r);
                st.dirty = true;
            }
            let mut add_idx: Option<usize> = None;
            egui::ComboBox::from_id_salt("primer_design_add_insert_combo")
                .width(320.0)
                .selected_text(egui::RichText::new(t("+ Add insert…")).size(11.5))
                .show_ui(ui, |ui| {
                    egui::ScrollArea::vertical().max_height(240.0).show(ui, |ui| {
                        for (i, s) in st.sources.iter().enumerate() {
                            if i == st.vector_idx || st.insert_idxs.contains(&i) {
                                continue;
                            }
                            if ui.selectable_label(false, egui::RichText::new(s.label.clone()).size(11.5)).clicked() {
                                add_idx = Some(i);
                            }
                        }
                    });
                });
            if let Some(i) = add_idx {
                st.insert_idxs.push(i);
                st.dirty = true;
            }
            if st.strategy == 1 {
                ui.add_space(8.0);
                field_label(ui, t("Type IIS enzyme"));
                egui::ComboBox::from_id_salt("primer_design_enzyme_combo")
                    .width(320.0)
                    .selected_text(egui::RichText::new(st.enzyme.clone()).size(11.5))
                    .show_ui(ui, |ui| {
                        for e in GG_ENZYMES {
                            if ui.selectable_value(&mut st.enzyme, e.to_string(), egui::RichText::new(*e).size(11.5)).changed() {
                                st.dirty = true;
                            }
                        }
                    });
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                field_label(ui, t("Tm model"));
                tm_model_combo(ui, st);
            });
            ui.add_space(8.0);
            let info = match &st.asm {
                Some(Ok(res)) if res.ok => (
                    true,
                    t("Design ready").to_string(),
                    vec![tf("{} primer(s) · {} PCR programme(s) · product {} bp", &[&res.primers.len().to_string(), &res.programs.len().to_string(), &res.product_len.to_string()])],
                ),
                Some(Ok(res)) => (false, t("Design incomplete").to_string(), if res.messages.is_empty() { vec![t("See the notes on the left.").to_string()] } else { res.messages.clone() }),
                Some(Err(lines)) => (false, t("Cannot design primers yet").to_string(), lines.clone()),
                None => (false, t("Cannot design primers yet").to_string(), Vec::new()),
            };
            egui::Frame::NONE.fill(if info.0 { theme::GREEN_SOFT() } else { theme::AMBER_SOFT() }).stroke(Stroke::new(1.0, if info.0 { theme::GREEN_BORDER() } else { theme::AMBER_BORDER() })).corner_radius(6).inner_margin(egui::Margin::symmetric(10, 7)).show(ui, |ui| {
                ui.set_width(300.0);
                ui.label(egui::RichText::new(&info.1).font(theme::bold(12.0)).color(if info.0 { theme::GREEN() } else { theme::AMBER() }));
                for l in &info.2 {
                    ui.add(egui::Label::new(egui::RichText::new(l).size(11.0).color(theme::TEXT())).wrap());
                }
            });
        });
    });
}

/// Tm model picker: every model with its hint; returns `true` when the selection changed.
fn tm_model_combo(ui: &mut Ui, st: &mut PrimerDesignState) -> bool {
    let mut sel = st.tm_model;
    egui::ComboBox::from_id_salt("primer_design_tm_model_combo")
        .width(215.0)
        .selected_text(egui::RichText::new(st.tm_model.label()).size(11.5))
        .show_ui(ui, |ui| {
            for m in TmModel::ALL {
                ui.selectable_value(&mut sel, m, egui::RichText::new(m.label()).size(11.5)).on_hover_text(m.hint());
            }
        });
    if sel != st.tm_model {
        st.set_tm_model(sel);
        true
    } else {
        false
    }
}

fn species_label(sp: Option<CodonSpecies>) -> String {
    match sp {
        Some(s) => s.label().to_string(),
        None => t("Minimal change (closest codon)").to_string(),
    }
}

fn mutagenesis_tab(ui: &mut Ui, st: &mut PrimerDesignState, docs: &[DnaDoc], active: usize, actions: &mut Vec<Action>) {
    ui.horizontal_top(|ui| {
        // left: results
        ui.vertical(|ui| {
            ui.set_width(560.0);
            egui::Frame::NONE.fill(theme::BG_SOFT()).stroke(Stroke::new(1.0, theme::BORDER_SOFT())).corner_radius(8).inner_margin(egui::Margin::symmetric(10, 8)).show(ui, |ui| {
                ui.set_width(540.0);
                egui::ScrollArea::vertical().id_salt("primer_design_mut_scroll").max_height(430.0).auto_shrink([false, false]).show(ui, |ui| {
                    match &st.mut_res {
                        Some(Ok(entries)) if entries.len() == 1 => {
                            let e = &entries[0];
                            match &e.outcome {
                                Ok(results) if !results.is_empty() => {
                                    for (k, res) in results.iter().enumerate() {
                                        if k > 0 {
                                            ui.add_space(8.0);
                                            theme::hline(ui, theme::BORDER_SOFT());
                                            ui.add_space(8.0);
                                        }
                                        result_card(ui, res, actions, docs.get(active), true);
                                    }
                                }
                                Ok(_) => {
                                    ui.label(egui::RichText::new(t("No primers could be designed.")).size(11.5).color(theme::TEXT_MUTED()));
                                }
                                Err(err) => error_lines(ui, &[err.clone()]),
                            }
                        }
                        Some(Ok(entries)) if !entries.is_empty() => {
                            // batch: one collapsible section per change
                            for e in entries {
                                match &e.outcome {
                                    Ok(results) => {
                                        let n_ok = results.iter().filter(|r| r.ok).count();
                                        let total = results.len();
                                        let merged_note = if e.merged() { format!("  ·  {}", tf("{} changes in 1 reaction", &[&e.changes.len().to_string()])) } else { String::new() };
                                        let head = if n_ok == total && total > 0 {
                                            format!("{}  ·  {}{} ({}/{})", e.input, t("Validated"), merged_note, n_ok, total)
                                        } else {
                                            format!("{}  ·  {}{} ({}/{})", e.input, t("Incomplete"), merged_note, n_ok, total)
                                        };
                                        let col = if n_ok == total && total > 0 { theme::GREEN() } else { theme::RED() };
                                        egui::CollapsingHeader::new(egui::RichText::new(head).font(theme::bold(12.5)).color(col))
                                            .id_salt(format!("mut_batch_{}", e.input))
                                            .default_open(n_ok != total)
                                            .show(ui, |ui| {
                                                for (k, res) in results.iter().enumerate() {
                                                    if k > 0 {
                                                        ui.add_space(8.0);
                                                        theme::hline(ui, theme::BORDER_SOFT());
                                                        ui.add_space(8.0);
                                                    }
                                                    result_card(ui, res, actions, docs.get(active), true);
                                                }
                                            });
                                    }
                                    Err(err) => {
                                        ui.label(egui::RichText::new(format!("{}  ·  {}", e.input, t("Incomplete"))).font(theme::bold(12.5)).color(theme::RED()));
                                        error_lines(ui, &[err.clone()]);
                                    }
                                }
                                ui.add_space(4.0);
                            }
                        }
                        Some(Ok(_)) => {
                            ui.label(egui::RichText::new(t("No primers could be designed.")).size(11.5).color(theme::TEXT_MUTED()));
                        }
                        Some(Err(e)) => error_lines(ui, &[e.clone()]),
                        None => {
                            ui.label(egui::RichText::new(t("Pick a protein feature, enter a change such as L72M and press Design Primers.")).size(11.5).color(theme::TEXT_FAINT()));
                        }
                    }
                });
            });
            ui.add_space(8.0);
            ui.add(
                egui::Label::new(
                    egui::RichText::new(t(
                        "Enter one change (L72M, R100*, *10Q) or a batch separated by commas or spaces (L72M, E8K, R100*). Proximal changes (within 18 bp) are merged into one reaction: one primer pair installs them together and the batch needs fewer reactions. With a species selected the new residue gets that organism's most frequent codon; Minimal change picks the codon closest to the original. Every design is checked by in-silico PCR and assembly and must rebuild the mutated plasmid exactly.",
                    ))
                    .size(11.5)
                    .color(theme::TEXT_MUTED()),
                )
                .wrap(),
            );
        });
        ui.add_space(14.0);
        // right: inputs
        ui.vertical(|ui| {
            ui.set_width(320.0);
            field_label(ui, t("Protein feature (CDS)"));
            if st.features.is_empty() {
                ui.label(egui::RichText::new(t("This document has no protein-coding (CDS) feature to mutate.")).size(11.5).color(theme::TEXT_FAINT()));
            } else {
                if st.feature_sel >= st.features.len() {
                    st.feature_sel = 0;
                }
                let sel_label = st.features.get(st.feature_sel).map(|(_, l)| l.clone()).unwrap_or_default();
                egui::ComboBox::from_id_salt("primer_design_feature_combo")
                    .width(320.0)
                    .selected_text(egui::RichText::new(sel_label).size(11.5))
                    .show_ui(ui, |ui| {
                        egui::ScrollArea::vertical().max_height(240.0).show(ui, |ui| {
                            for (i, (_, l)) in st.features.iter().enumerate() {
                                if ui.selectable_value(&mut st.feature_sel, i, egui::RichText::new(l.clone()).size(11.5)).changed() {
                                    st.mut_res = None;
                                }
                            }
                        });
                    });
            }
            ui.add_space(6.0);
            field_label(ui, t("Protein change(s)"));
            egui::Frame::NONE.fill(theme::lit(255, 255, 255)).stroke(Stroke::new(1.0, theme::BORDER())).corner_radius(5).inner_margin(egui::Margin::symmetric(6, 4)).show(ui, |ui| {
                ui.set_width(304.0);
                if egui::TextEdit::multiline(&mut st.mutation)
                    .font(theme::mono(12.0))
                    .desired_width(304.0)
                    .desired_rows(2)
                    .frame(false)
                    .hint_text(t("e.g. L72M, E8K"))
                    .show(ui)
                    .response
                    .changed()
                {
                    st.mut_res = None;
                }
            });
            ui.label(egui::RichText::new(t("Reference residue, position, new residue (one-letter code); separate several changes with commas or spaces.")).size(10.5).color(theme::TEXT_MUTED()));
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                field_label(ui, t("Codon usage"));
                let mut sel = st.species;
                egui::ComboBox::from_id_salt("primer_design_species_combo")
                    .width(180.0)
                    .selected_text(egui::RichText::new(species_label(sel)).size(11.5))
                    .show_ui(ui, |ui| {
                        // recent species first (most recent at the top, up to five remembered)
                        let recent: Vec<CodonSpecies> = st.recent_species.iter().filter_map(|c| CodonSpecies::from_code(c)).collect();
                        if !recent.is_empty() {
                            ui.label(egui::RichText::new(t("Recent")).size(10.5).color(theme::TEXT_FAINT()));
                            for sp in &recent {
                                if ui.selectable_value(&mut sel, Some(*sp), egui::RichText::new(format!("{}  ·  {}", sp.label(), t("recent"))).size(11.5)).changed() {
                                    st.mut_res = None;
                                }
                            }
                            ui.separator();
                        }
                        for sp in CodonSpecies::ALL {
                            if ui.selectable_value(&mut sel, Some(sp), egui::RichText::new(sp.label()).size(11.5)).changed() {
                                st.mut_res = None;
                            }
                        }
                        ui.separator();
                        if ui.selectable_value(&mut sel, None, egui::RichText::new(species_label(None)).size(11.5)).changed() {
                            st.mut_res = None;
                        }
                    });
                if sel != st.species {
                    st.species = sel;
                    st.settings_dirty = true;
                    st.mut_res = None;
                }
            });
            if ui.checkbox(&mut st.ignore_wt, egui::RichText::new(t("Ignore WT")).size(11.5)).on_hover_text(t("Skip the check that the stated reference residue matches the sequence: mutate this position whatever residue is there.")).changed() {
                st.settings_dirty = true;
                st.mut_res = None;
            }
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                field_label(ui, t("Tm model"));
                tm_model_combo(ui, st);
            });
            ui.add_space(6.0);
            let can_run = !st.features.is_empty();
            let clicked = ui
                .add_enabled(
                    can_run,
                    egui::Button::new(egui::RichText::new(t("Design Primers")).color(Color32::WHITE).font(theme::bold(12.5)))
                        .fill(if can_run { theme::ACCENT() } else { theme::lit(0xb9, 0xc6, 0xd6) })
                        .stroke(Stroke::new(1.0, if can_run { theme::ACCENT_DARK() } else { theme::lit(0xb9, 0xc6, 0xd6) }))
                        .corner_radius(6)
                        .min_size(Vec2::new(150.0, 28.0)),
                )
                .clicked();
            let enter = can_run && ui.input(|i| i.key_pressed(egui::Key::Enter) && !st.mutation.trim().is_empty());
            if clicked || enter {
                let active = active.min(docs.len().saturating_sub(1));
                st.run_mutagenesis(docs, active);
            }
            if let Some(Ok(entries)) = &st.mut_res {
                let total = entries.len();
                let n_changes: usize = entries.iter().map(|e| e.changes.len().max(1)).sum();
                let all_ok = entries.iter().all(|e| matches!(&e.outcome, Ok(v) if !v.is_empty() && v.iter().all(|r| r.ok)));
                let ok_count = entries.iter().filter(|e| matches!(&e.outcome, Ok(v) if !v.is_empty() && v.iter().all(|r| r.ok))).count();
                ui.add_space(8.0);
                let (title, lines): (String, Vec<String>) = if total == 1 {
                    let e = &entries[0];
                    let mut lines: Vec<String> = if e.merged() { vec![tf("{} changes in 1 reaction", &[&e.changes.len().to_string()])] } else { Vec::new() };
                    match &e.outcome {
                        Ok(results) if all_ok => {
                            lines.extend(results.iter().map(|r| r.title.clone()));
                            (t("Validated designs").to_string(), lines)
                        }
                        Ok(results) => {
                            lines.extend(results.iter().filter(|r| !r.ok).flat_map(|r| if r.messages.is_empty() { vec![r.title.clone()] } else { r.messages.clone() }));
                            (t("Design incomplete").to_string(), lines)
                        }
                        Err(err) => {
                            lines.push(err.clone());
                            (t("Design incomplete").to_string(), lines)
                        }
                    }
                } else if all_ok {
                    (
                        t("Batch validated").to_string(),
                        vec![
                            tf("{} of {} reactions validated", &[&ok_count.to_string(), &total.to_string()]),
                            tf("{} changes in {} reactions", &[&n_changes.to_string(), &total.to_string()]),
                        ],
                    )
                } else {
                    let bad: Vec<String> = entries.iter().filter(|e| !matches!(&e.outcome, Ok(v) if !v.is_empty() && v.iter().all(|r| r.ok))).map(|e| e.input.clone()).collect();
                    (
                        t("Batch incomplete").to_string(),
                        vec![
                            tf("{} of {} reactions validated", &[&ok_count.to_string(), &total.to_string()]),
                            tf("{} changes in {} reactions", &[&n_changes.to_string(), &total.to_string()]),
                            bad.join(", "),
                        ],
                    )
                };
                egui::Frame::NONE.fill(if all_ok { theme::GREEN_SOFT() } else { theme::AMBER_SOFT() }).stroke(Stroke::new(1.0, if all_ok { theme::GREEN_BORDER() } else { theme::AMBER_BORDER() })).corner_radius(6).inner_margin(egui::Margin::symmetric(10, 7)).show(ui, |ui| {
                    ui.set_width(300.0);
                    ui.label(egui::RichText::new(title).font(theme::bold(12.0)).color(if all_ok { theme::GREEN() } else { theme::AMBER() }));
                    for l in &lines {
                        ui.add(egui::Label::new(egui::RichText::new(l).size(11.0).color(theme::TEXT())).wrap());
                    }
                });
            }
        });
    });
}

/// Modal dialog. Returns `false` when the dialog should close.
pub fn primer_design_dialog(ctx: &egui::Context, st: &mut PrimerDesignState, docs: &[DnaDoc], active: usize, actions: &mut Vec<Action>) -> bool {
    let active = active.min(docs.len().saturating_sub(1));
    // keep the feature list in step with the active document
    let cur_id = docs.get(active).map(|d| d.doc_id).unwrap_or(0);
    if cur_id != st.doc_id {
        st.doc_id = cur_id;
        st.features = docs.get(active).map(protein_features).unwrap_or_default();
        st.feature_sel = 0;
        st.mut_res = None;
    }
    let mut closed = false;
    let (_, xclosed) = modal(ctx, "primer_design_dialog", t("Auto Primer Design"), 940.0, |ui| {
        // tabs
        ui.horizontal(|ui| {
            if ui.selectable_label(st.tab == 0, egui::RichText::new(t("Assembly (Gibson / Golden Gate)")).font(theme::bold(12.5))).clicked() {
                st.tab = 0;
            }
            ui.add_space(4.0);
            if ui.selectable_label(st.tab == 1, egui::RichText::new(t("Mutagenesis (protein change)")).font(theme::bold(12.5))).clicked() {
                st.tab = 1;
            }
        });
        ui.add_space(6.0);
        theme::hline(ui, theme::BORDER_SOFT());
        ui.add_space(8.0);
        if st.tab == 0 {
            assembly_tab(ui, st, docs.get(active), actions);
        } else {
            mutagenesis_tab(ui, st, docs, active, actions);
        }
        ui.add_space(8.0);
        theme::hline(ui, theme::BORDER_SOFT());
        ui.add_space(6.0);
        theme::right_row(ui, |ui| {
            if theme::soft_button(ui, t("Close")).clicked() {
                closed = true;
            }
            let has_results = !st.current_results().is_empty();
            ui.add_space(6.0);
            if ui.add_enabled(has_results, egui::Button::new(egui::RichText::new(t("Export Word (.docx)…")).size(11.5))).clicked() {
                actions.push(Action::ExportProtocolDocx);
            }
            ui.add_space(6.0);
            if ui.add_enabled(has_results, egui::Button::new(egui::RichText::new(t("Export PDF…")).size(11.5))).clicked() {
                actions.push(Action::ExportProtocolPdf);
            }
            ui.add_space(6.0);
            if ui
                .add_enabled(has_results, egui::Button::new(egui::RichText::new(t("Export SVG…")).size(11.5)))
                .on_hover_text(t("Saves the cloning process of this design as a standalone vector image."))
                .clicked()
            {
                actions.push(Action::ExportProtocolSvg);
            }
        });
    });
    !(closed || xclosed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use genecraft::model::{Feature, Topology};

    fn test_plasmid() -> DnaDoc {
        // 240 bp circular plasmid with a 60 bp CDS (M + 19 A + stop) starting at base 30
        let seq = b"ACGTACGTACGTACGTACGTACGTACGTACATGGCGGCGGCGGCGGCGGCGGCGGCGGCGGCGGCGGCGGCGGCGGCGGCGGCGGCGGCGGCGGCGTAAAAAACGTACGTACGTACGTACGTACGTACGTACGTACGTACGTACGTACGTACGTACGTACGTACGTACGTACGTACGTACGTACGTACGTACGTACGTACGTACGTACGTACGTACGTACGTACGTACGTACGTACGTACGTACGT".to_vec();
        let mut d = DnaDoc::new(7, "pTest", seq);
        d.topology = Topology::Circular;
        let f = Feature::new(0, "testCDS", "CDS", 30, 90, 1, "#2563eb");
        d.add_feature(f);
        d
    }

    #[test]
    fn state_lists_protein_features_and_designs_mutagenesis() {
        let mut doc = test_plasmid();
        doc.features[0].name = "testCDS".into();
        let mut st = PrimerDesignState::new(&[doc.clone()], 0);
        assert_eq!(st.features.len(), 1, "features: {:?}", st.features);
        assert_eq!(st.species, Some(CodonSpecies::Ecoli), "E. coli codon usage is the default");
        assert!(!st.ignore_wt);
        st.feature_sel = 0;
        st.mutation = "A2V".into();
        st.run_mutagenesis(&[doc], 0);
        match &st.mut_res {
            Some(Ok(entries)) => {
                assert_eq!(entries.len(), 1);
                let v = entries[0].outcome.as_ref().expect("designs");
                assert_eq!(v.len(), 2);
                assert!(v.iter().all(|r| !r.primers.is_empty()), "results: {:?}", v.iter().map(|r| (&r.title, &r.messages)).collect::<Vec<_>>());
            }
            other => panic!("expected designs, got {:?}", other.as_ref().and_then(|r| r.as_ref().err().cloned())),
        }
        assert!(st.settings_dirty && st.take_settings_dirty(), "using a species records it as recent");
        assert_eq!(st.recent_species, vec!["ecoli".to_string()]);
        assert!(!st.take_settings_dirty());
    }

    #[test]
    fn batch_design_handles_several_changes_and_reports_bad_ones() {
        let doc = test_plasmid();
        let mut st = PrimerDesignState::new(&[doc.clone()], 0);
        st.mutation = "A2V, A5G; A9L".into();
        st.run_mutagenesis(&[doc.clone()], 0);
        match &st.mut_res {
            Some(Ok(entries)) => {
                assert_eq!(entries.len(), 3);
                for e in entries {
                    assert!(e.outcome.is_ok(), "{} failed: {:?}", e.input, e.outcome.as_ref().err());
                    assert!(e.outcome.as_ref().unwrap().iter().all(|r| r.title.contains(&e.input)));
                }
            }
            _ => panic!("expected a batch"),
        }
        // a bad entry in the list is reported as a list error
        st.mutation = "A2V, nonsense".into();
        st.run_mutagenesis(&[doc.clone()], 0);
        assert!(matches!(st.mut_res, Some(Err(_))));
        // a wrong wild-type residue is an error by default and allowed with Ignore WT
        st.mutation = "G3V".into(); // residue 3 is A in the test CDS
        st.ignore_wt = false;
        st.run_mutagenesis(&[doc.clone()], 0);
        let err = match &st.mut_res {
            Some(Ok(entries)) => entries[0].outcome.as_ref().err().cloned(),
            _ => None,
        };
        assert!(err.as_deref().unwrap_or("").contains("Ignore WT"), "{:?}", err);
        st.ignore_wt = true;
        st.run_mutagenesis(&[doc], 0);
        match &st.mut_res {
            Some(Ok(entries)) => {
                let v = entries[0].outcome.as_ref().expect("design with Ignore WT");
                assert!(v.iter().all(|r| r.title.contains("A3V")), "the label uses the residue actually found: {:?}", v.iter().map(|r| &r.title).collect::<Vec<_>>());
            }
            _ => panic!("expected a design"),
        }
    }

    #[test]
    fn species_preferences_and_recent_list_are_remembered() {
        let doc = test_plasmid();
        let mut st = PrimerDesignState::new(&[doc.clone()], 0);
        st.apply_preferences("human", &["yeast".to_string(), "fly".to_string()], true);
        assert_eq!(st.species, Some(CodonSpecies::Human));
        assert_eq!(st.recent_species, vec!["yeast".to_string(), "fly".to_string()]);
        assert!(st.ignore_wt);
        st.mutation = "A2V".into();
        for code in ["ecoli", "mouse", "rat", "human", "fly", "worm"] {
            st.species = CodonSpecies::from_code(code);
            st.run_mutagenesis(&[doc.clone()], 0);
        }
        // newest first, at most five
        assert_eq!(st.recent_species, vec!["worm", "fly", "human", "rat", "mouse"]);
        assert_eq!(st.recent_species.len(), 5);
        st.species = None; // minimal change
        st.mutation = "A2V".into();
        st.tab = 1;
        st.run_mutagenesis(&[doc], 0);
        assert_eq!(st.recent_species[0], "worm", "minimal change does not add a species");
        // current_results gathers designs for the export
        assert!(!st.current_results().is_empty());
        st.tab = 0;
        st.insert_idxs.clear();
        st.refresh_assembly();
        assert!(st.current_results().is_empty());
    }

    #[test]
    fn bad_mutation_input_is_reported_not_panicked() {
        let doc = test_plasmid();
        let mut st = PrimerDesignState::new(&[doc.clone()], 0);
        st.mutation = "nonsense".into();
        st.run_mutagenesis(&[doc], 0);
        assert!(matches!(st.mut_res, Some(Err(_))));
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

    /// On-screen rectangle of a piece of text emitted during a pass (the last match wins).
    fn text_rect(shapes: &[egui::epaint::ClippedShape], label: &str) -> Option<egui::Rect> {
        fn walk(shape: &egui::Shape, label: &str, out: &mut Option<egui::Rect>) {
            match shape {
                egui::Shape::Text(ts) => {
                    if ts.galley.text().trim() == label {
                        *out = Some(egui::Rect::from_min_size(ts.pos, ts.galley.size()));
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

    fn frame(ctx: &egui::Context, st: &mut PrimerDesignState, docs: &[DnaDoc], actions: &mut Vec<Action>, events: Vec<egui::Event>) -> egui::FullOutput {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::Vec2::new(1280.0, 1000.0))),
            events,
            ..Default::default()
        };
        ctx.run(input, |ctx| {
            primer_design_dialog(ctx, st, docs, 0, actions);
        })
    }

    fn pointer(pos: egui::Pos2, pressed: bool) -> egui::Event {
        egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE }
    }

    #[test]
    fn designed_primers_can_be_added_to_the_primer_list_of_the_document() {
        let ctx = egui::Context::default();
        ctx.set_fonts(theme::fonts());
        theme::apply(&ctx, false);
        let doc = test_plasmid();
        let mut st = PrimerDesignState::new(&[doc.clone()], 0);
        st.tab = 1;
        st.feature_sel = 0;
        st.mutation = "A2V".into();
        st.run_mutagenesis(&[doc.clone()], 0);
        let designed: Vec<(String, String)> = st
            .mut_res
            .as_ref()
            .unwrap()
            .as_ref()
            .unwrap()
            .iter()
            .flat_map(|e| e.outcome.as_ref().unwrap().iter())
            .flat_map(|r| r.primers.iter().map(|p| (p.name.clone(), p.sequence.clone())))
            .collect();
        assert!(!designed.is_empty(), "the mutagenesis design has primers");
        let name_of = |seq: &str| designed.iter().find(|(_, s)| s == seq).map(|(n, _)| n.clone()).expect("a designed primer");
        let docs = vec![doc.clone()];
        let mut actions: Vec<Action> = Vec::new();
        let _ = frame(&ctx, &mut st, &docs, &mut actions, Vec::new());
        let out = frame(&ctx, &mut st, &docs, &mut actions, Vec::new());
        let btn = text_rect(&out.shapes, "Add to Primers").expect("an import button on each designed primer");

        // the first click queues the primer as a new primer of the open document
        let _ = frame(&ctx, &mut st, &docs, &mut actions, vec![egui::Event::PointerMoved(btn.center()), pointer(btn.center(), true)]);
        let _ = frame(&ctx, &mut st, &docs, &mut actions, vec![pointer(btn.center(), false)]);
        let (first_seq, first_name) = actions
            .iter()
            .find_map(|a| match a {
                Action::SavePrimer(d) => Some((d.sequence.clone(), d.name.clone(), d.id, d.description.clone(), d.mutagenesis)),
                _ => None,
            })
            .map(|(s, n, id, desc, muta)| {
                assert!(id.is_none(), "imported as a new primer");
                assert!(desc.contains("Auto Primer Design"), "the description names the source: {}", desc);
                assert!(muta, "a primer from the mutagenesis tab imports as a mutagenesis primer (mismatches show in red)");
                (s, n)
            })
            .expect("SavePrimer action");
        assert_eq!(first_name, name_of(&first_seq), "the primer keeps its designed name");

        // once a primer of that name exists in the document, the next import is numbered instead
        let mut docs2 = vec![doc.clone()];
        let _ = docs2[0].add_primer(genecraft::model::Primer::new(0, &first_name, &first_seq));
        let mut actions2: Vec<Action> = Vec::new();
        let _ = frame(&ctx, &mut st, &docs2, &mut actions2, Vec::new());
        let out = frame(&ctx, &mut st, &docs2, &mut actions2, Vec::new());
        let btn = text_rect(&out.shapes, "Add to Primers").expect("the import button is still there");
        let _ = frame(&ctx, &mut st, &docs2, &mut actions2, vec![egui::Event::PointerMoved(btn.center()), pointer(btn.center(), true)]);
        let _ = frame(&ctx, &mut st, &docs2, &mut actions2, vec![pointer(btn.center(), false)]);
        let second = actions2
            .iter()
            .find_map(|a| match a {
                Action::SavePrimer(d) => Some((d.sequence.clone(), d.name.clone())),
                _ => None,
            })
            .expect("second SavePrimer action");
        let orig = name_of(&second.0);
        let expect = if orig.eq_ignore_ascii_case(&first_name) { format!("{} (2)", first_name) } else { orig.clone() };
        assert_eq!(second.1, expect, "a clashing name is numbered instead of duplicated");
        assert_eq!(unique_primer_name(&docs2[0], &first_name), format!("{} (2)", first_name));
        assert_eq!(unique_primer_name(&docs2[0], "Fresh name"), "Fresh name");
    }

    #[test]
    fn assembly_tab_requires_evaluable_assembly() {
        let doc = test_plasmid();
        let mut st = PrimerDesignState::new(&[doc], 0);
        st.insert_idxs.clear();
        st.refresh_assembly();
        assert!(matches!(st.asm, Some(Err(_))), "an assembly without inserts must explain what is missing");
    }
    /// `(text, colour)` of every layout section of every text shape emitted in a pass.
    fn colored_texts(shapes: &[egui::epaint::ClippedShape]) -> Vec<(String, Color32)> {
        fn walk(shape: &egui::Shape, out: &mut Vec<(String, Color32)>) {
            match shape {
                egui::Shape::Text(ts) => {
                    let text = ts.galley.job.text.as_str();
                    for sec in &ts.galley.job.sections {
                        if let Some(t) = text.get(sec.byte_range.clone()) {
                            out.push((t.to_string(), sec.format.color));
                        }
                    }
                }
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

    #[test]
    fn mutagenesis_result_cards_highlight_the_mismatched_bases_in_red_and_offer_the_svg_export() {
        let ctx = egui::Context::default();
        ctx.set_fonts(theme::fonts());
        theme::apply(&ctx, false);
        let doc = test_plasmid();
        let mut st = PrimerDesignState::new(&[doc.clone()], 0);
        st.tab = 1;
        st.feature_sel = 0;
        st.mutation = "A2V".into();
        st.run_mutagenesis(&[doc.clone()], 0);
        let results: Vec<DesignResult> = st.mut_res.as_ref().unwrap().as_ref().unwrap()[0].outcome.as_ref().unwrap().clone();
        // the first card (Gibson) is in view; the Golden Gate card continues below the scroll
        // viewport (egui culls it), and its mismatches are recorded the same way
        let expected: String = results[0].primers.iter().flat_map(|p| p.mismatches.iter().map(move |&i| p.sequence.as_bytes()[i] as char)).collect();
        assert_eq!(expected, "TT", "A2V with the E. coli codon GTT changes two bases");
        assert!(results[1].primers.iter().any(|p| !p.mismatches.is_empty()), "the Golden Gate design also marks its overhang bases");
        let docs = vec![doc.clone()];
        let mut actions: Vec<Action> = Vec::new();
        let _ = frame(&ctx, &mut st, &docs, &mut actions, Vec::new());
        let out = frame(&ctx, &mut st, &docs, &mut actions, Vec::new());
        let colored = colored_texts(&out.shapes);
        // the red DNA runs spell exactly the mismatched bases, in order
        let red_dna: String = colored
            .iter()
            .filter(|(t, c)| *c == theme::RED() && !t.is_empty() && t.chars().all(|ch| "ACGTN".contains(ch)))
            .map(|(t, _)| t.as_str())
            .collect();
        assert_eq!(red_dna, expected, "mismatched bases drawn in red (legend: {:?})", colored.iter().filter(|(_, c)| *c == theme::RED()).map(|(t, _)| t.as_str()).collect::<Vec<_>>());
        // ... and the red runs are only the bases (short), on the pale red ground
        let red_sections: Vec<&(String, Color32)> = colored.iter().filter(|(t, c)| *c == theme::RED() && t.chars().all(|ch| "ACGTN".contains(ch))).collect();
        assert!(red_sections.iter().all(|(t, _)| t.len() <= 4), "a red run is a mutated base / codon, not a whole sequence: {:?}", red_sections);
        assert!(colored.iter().any(|(t, _)| t == "Red = base that differs from the template (mutation)"), "legend explains the red bases");
        // the footer offers the SVG export of the cloning process
        let btn = text_rect(&out.shapes, "Export SVG…").expect("Export SVG button");
        let _ = frame(&ctx, &mut st, &docs, &mut actions, vec![egui::Event::PointerMoved(btn.center()), pointer(btn.center(), true)]);
        let _ = frame(&ctx, &mut st, &docs, &mut actions, vec![pointer(btn.center(), false)]);
        assert!(actions.iter().any(|a| matches!(a, Action::ExportProtocolSvg)), "clicking Export SVG asks for the SVG export");
    }

    #[test]
    fn proximal_changes_are_shown_as_one_merged_reaction_in_the_dialog() {
        let ctx = egui::Context::default();
        ctx.set_fonts(theme::fonts());
        theme::apply(&ctx, false);
        let doc = genecraft::test_fixtures::mutagenesis_plasmid();
        let mut st = PrimerDesignState::new(&[doc.clone()], 0);
        st.tab = 1;
        st.feature_sel = 0;
        // araC: L9M and P11A are one codon apart; E27K is far away
        st.mutation = "L9M, P11A, E27K".into();
        st.run_mutagenesis(&[doc.clone()], 0);
        let entries = st.mut_res.as_ref().unwrap().as_ref().unwrap();
        assert_eq!(entries.len(), 2, "two reactions: L9M + P11A merged, E27K alone");
        assert_eq!(entries[0].input, "L9M + P11A");
        assert!(entries[0].merged());
        assert_eq!(entries[0].changes, vec!["L9M".to_string(), "P11A".to_string()]);
        assert!(!entries[1].merged());
        let designs = entries[0].outcome.as_ref().unwrap();
        assert_eq!(designs.len(), 2);
        assert!(designs.iter().all(|r| r.ok), "{:?}", designs.iter().map(|r| (&r.title, &r.messages)).collect::<Vec<_>>());
        assert!(designs[0].primers.len() == 2 && designs[0].primers[0].name.contains("L9M_P11A"), "{}", designs[0].primers[0].name);
        // the collapsible header and the summary count reactions and changes
        let docs = vec![doc.clone()];
        let mut actions: Vec<Action> = Vec::new();
        let _ = frame(&ctx, &mut st, &docs, &mut actions, Vec::new());
        let out = frame(&ctx, &mut st, &docs, &mut actions, Vec::new());
        let all = texts(&out.shapes);
        assert!(all.iter().any(|s| s.contains("L9M + P11A") && s.contains("2 changes in 1 reaction")), "{:?}", all.iter().filter(|s| s.contains("L9M")).collect::<Vec<_>>());
        assert!(all.iter().any(|s| s == "Batch validated"), "{:?}", all);
        assert!(all.iter().any(|s| s == "2 of 2 reactions validated"), "{:?}", all);
        assert!(all.iter().any(|s| s == "3 changes in 2 reactions"), "{:?}", all);
    }

    #[test]
    fn the_tm_model_picker_switches_the_model_for_primer_design() {
        use genecraft::sequtil::{self, TmModel};
        let doc = genecraft::test_fixtures::mutagenesis_plasmid();
        sequtil::with_tm_model(TmModel::SantaLucia, || {
            let ctx = egui::Context::default();
            ctx.set_fonts(theme::fonts());
            theme::apply(&ctx, false);
            let mut st = PrimerDesignState::new(&[doc.clone()], 0);
            assert_eq!(st.tm_model, TmModel::SantaLucia);
            st.tab = 1;
            st.mutation = "L9M".into();
            st.run_mutagenesis(&[doc.clone()], 0);
            let tm_default = st.mut_res.as_ref().unwrap().as_ref().unwrap()[0].outcome.as_ref().unwrap()[0].primers[0].tm;
            // the dialog shows the picker with the selected model
            let docs = vec![doc.clone()];
            let mut actions: Vec<Action> = Vec::new();
            let _ = frame(&ctx, &mut st, &docs, &mut actions, Vec::new());
            let out = frame(&ctx, &mut st, &docs, &mut actions, Vec::new());
            let all = texts(&out.shapes);
            assert!(all.iter().any(|s| s == "Tm model"), "{:?}", all);
            assert!(all.iter().any(|s| s == TmModel::SantaLucia.label()), "the picker shows the selected model: {:?}", all);
            // switching the model recomputes the designs with the new Tm
            st.set_tm_model(TmModel::Wallace);
            assert!(st.take_settings_dirty(), "the choice is saved in the settings");
            assert_eq!(sequtil::tm_model(), TmModel::Wallace);
            assert!(st.mut_res.is_none(), "designs are cleared when the model changes");
            st.run_mutagenesis(&[doc.clone()], 0);
            let primer = &st.mut_res.as_ref().unwrap().as_ref().unwrap()[0].outcome.as_ref().unwrap()[0].primers[0];
            let tm_wallace = primer.tm;
            assert_ne!(tm_default, tm_wallace, "the Tm follows the selected model: {} vs {}", tm_default, tm_wallace);
            assert_eq!(tm_wallace, TmModel::Wallace.tm(primer.anneal().as_bytes(), 50.0, 250.0), "the reported Tm is the Wallace rule of the annealing part");
            let out = frame(&ctx, &mut st, &docs, &mut actions, Vec::new());
            let all = texts(&out.shapes);
            assert!(all.iter().any(|s| s == TmModel::Wallace.label()), "the picker now shows the new model: {:?}", all);
            assert!(!all.iter().any(|s| s == TmModel::SantaLucia.label()));
        });
    }

}
