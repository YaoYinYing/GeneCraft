//! Application shell: panels, menus, toolbar, project browser, view tabs and dialogs.

use genecraft::i18n::{t as tr, tf};
use super::tour;
use super::cloning_dialogs::{self};
use super::dialogs::{self, Dialog};
use super::files::{self, FileDialogState, FileMode};
use super::theme;
use super::{tables, Action};
use eframe::egui::{self, Align, Align2, Color32, FontId, Layout, Pos2, Rect, Sense, Stroke, Vec2};
use genecraft::enzymes::{self, EnzymeRow};
use genecraft::model::{DnaDoc, ViewTab};
use genecraft::sequtil;
use std::path::PathBuf;

pub struct EnzymeCache {
    pub key: (u64, usize, bool, u64),
    pub rows: Vec<EnzymeRow>,
}

pub struct ScreenshotState {
    pub path: PathBuf,
    pub frame: u32,
    pub requested: bool,
    pub saved: bool,
}

fn seq_checksum(seq: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for &b in seq {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

pub struct App {
    pub docs: Vec<DnaDoc>,
    pub active: usize,
    pub next_doc_id: u64,
    pub sidebar_filter: String,
    pub show_sidebar: bool,
    pub show_desc_panel: bool,
    pub status: String,
    pub status_kind: u8, // 0 info, 1 success, 2 error
    /// An error status message is expanded in the status bar to show its full text.
    pub status_expanded: bool,
    pub table_state: tables::TableState,
    pub dialog: Dialog,
    pub file_dialog: Option<FileDialogState>,
    /// System (OS) file dialog while it is open, when a native dialog program is available.
    pub native_dialog: Option<super::os_dialog::NativeDialog>,
    /// Folder the next file dialog starts in (the folder of the last opened or saved file).
    pub last_dir: Option<PathBuf>,
    /// Use the operating system's own file dialog when one is available.
    pub(crate) use_native_dialogs: bool,
    /// Map image export: watermark (logo + text) on by default, and its editable text.
    pub map_watermark: bool,
    pub map_watermark_text: String,
    /// Registered `.xlsx` primer order template (remembered in the settings).
    pub primer_order_template: Option<String>,
    /// Mutagenesis primer design preferences (remembered in the settings).
    pub mutagenesis_species: String,
    pub mutagenesis_recent_species: Vec<String>,
    pub mutagenesis_ignore_wt: bool,
    /// Tm model for primer Tm values (remembered in the settings).
    pub tm_model: genecraft::sequtil::TmModel,
    pub enzyme_cache: Option<EnzymeCache>,
    pub clipboard_bases: String,
    pub find_buf: String,
    pub focus_find: bool,
    /// Light / dark preference; `System` follows the operating system at runtime.
    pub theme_mode: theme::ThemeMode,
    /// Group tag selected in the Preferences window (kept while the app runs).
    pub prefs_tab: super::prefs_dialog::PrefsTab,
    /// Colour-blind-friendly palette (Okabe–Ito hue families); remembered in the settings.
    pub color_blind: bool,
    /// The user accepted the InterPro/Pfam terms of use (Preferences): allows the online domain search.
    pub interpro_consent: bool,
    /// Clicks on the wordmark and when the last one happened (drives the party-popper easter egg).
    pub brand_clicks: u32,
    pub brand_last_click: Option<f64>,
    /// Start time of the running party-popper animation, if any.
    pub party_start: Option<f64>,
    /// Developers' preview: freeze the party animation at a fixed moment (used by `--party`).
    party_preview: bool,
    pub screenshot: Option<ScreenshotState>,
    /// Guided tour of the window, while it is running.
    pub tour: Option<tour::TourState>,
    /// Screen regions of the main panels, recorded every frame for the tour highlight.
    pub tour_rects: tour::TourRects,
    /// Offer the quick tour when GeneCraft starts without a file.
    pub tour_on_start: bool,
    /// Preferences as last written to the settings file (compared to detect changes).
    saved_settings: genecraft::settings::Settings,
    /// Write preferences to the settings file when they change (off in tests and screenshot runs).
    persist_settings: bool,
    /// The running tour was opened automatically at startup; closing it turns the tour off.
    tour_auto: bool,
    /// Texture of the GeneCraft logo shown beside the wordmark in the menu bar.
    brand_logo: Option<egui::TextureHandle>,
    /// What to do once a "Save As" started by the unsaved-changes question has written the file.
    pub pending_after_save: Option<dialogs::UnsavedAfter>,
    /// Documents the user chose "Don't Save" for while closing several documents at once. They
    /// stay marked as modified until the whole close operation finishes, so a cancelled question
    /// leaves every unsaved tab as it was.
    pub unsaved_discarded: Vec<u64>,
    /// Personal primer database, stored in `primers.tsv` in the user's configuration folder.
    pub primer_db: Vec<genecraft::primer_db::DbPrimer>,
    /// Where the primer database is saved; `None` keeps it in memory only (tests).
    pub primer_db_path: Option<PathBuf>,
    /// Experiment workspace: open project, dialogs and the background batch worker.
    pub workspace: super::workspace_ui::WorkspaceUi,
    /// Reagent Library state: installed catalogs, provider selection, My Reagents, project snapshots.
    pub reagents: super::reagent_dialog::ReagentState,
    /// The user's own common-feature entries (my_common_features.json), searched by Detect Common Features.
    pub feature_db: genecraft::features_db::PersonalFeatureDb,
    /// File associations page: chosen formats and the registration state read from the system.
    pub file_assoc: super::file_assoc_ui::AssocState,
}

impl App {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        cc: &eframe::CreationContext,
        screenshot: Option<PathBuf>,
        open_files: Vec<PathBuf>,
        startup_view: Option<String>,
        startup_dialog: Option<String>,
        rc_display: bool,
        selection: Option<(usize, usize)>,
        theme_mode: theme::ThemeMode,
        preview_party: bool,
        tour_start: Option<usize>,
        stored_settings: genecraft::settings::Settings,
    ) -> Self {
        theme::install(cc);
        let persist_settings = screenshot.is_none();
        // resolve the initial appearance: System follows the operating system report
        let sys_dark = cc.egui_ctx.system_theme().map(|t| t == egui::Theme::Dark).unwrap_or(false);
        let initial_dark = match theme_mode {
            theme::ThemeMode::System => sys_dark,
            theme::ThemeMode::Light => false,
            theme::ThemeMode::Dark => true,
        };
        theme::apply(&cc.egui_ctx, initial_dark);
        theme::set_color_blind(stored_settings.color_blind);
        genecraft::sequtil::set_tm_model(genecraft::sequtil::TmModel::from_code(&stored_settings.tm_model).unwrap_or_default());
        let no_files = open_files.is_empty();
        let no_dialog = startup_dialog.is_none();
        let no_view = startup_view.is_none();
        let use_native_dialogs = screenshot.is_none() && !super::os_dialog::builtin_forced();
        let mut primer_db_path = Some(genecraft::primer_db::db_path());
        // A missing database file is simply an empty library; an unreadable one is reported and
        // left detached from storage so it cannot be overwritten by accident.
        let mut primer_db_load_error: Option<String> = None;
        let primer_db = match primer_db_path.as_ref().map(|p| genecraft::primer_db::try_load_from(p)) {
            None => Vec::new(),
            Some(Ok(db)) => db,
            Some(Err(e)) => {
                primer_db_load_error = Some(format!(
                    "Could not read the Primer Database at {}: {}",
                    primer_db_path.as_ref().map(|p| p.display().to_string()).unwrap_or_default(),
                    e
                ));
                primer_db_path = None;
                Vec::new()
            }
        };
        let last_dir = stored_settings
            .last_dir
            .as_ref()
            .map(|s| PathBuf::from(s.trim()))
            .filter(|p| p.is_absolute() && p.is_dir());
        let mut app = App {
            docs: Vec::new(),
            active: 0,
            next_doc_id: 1,
            sidebar_filter: String::new(),
            show_sidebar: stored_settings.show_sidebar,
            show_desc_panel: stored_settings.show_desc_panel,
            status: String::new(),
            status_kind: 0,
            status_expanded: false,
            table_state: tables::TableState::default(),
            dialog: Dialog::None,
            file_dialog: None,
            native_dialog: None,
            last_dir,
            use_native_dialogs,
            map_watermark: stored_settings.map_watermark,
            map_watermark_text: stored_settings.map_watermark_text.clone(),
            primer_order_template: stored_settings.primer_order_template.clone(),
            mutagenesis_species: stored_settings.mutagenesis_species.clone(),
            mutagenesis_recent_species: stored_settings.mutagenesis_recent_species.clone(),
            mutagenesis_ignore_wt: stored_settings.mutagenesis_ignore_wt,
            tm_model: genecraft::sequtil::TmModel::from_code(&stored_settings.tm_model).unwrap_or_default(),
            enzyme_cache: None,
            clipboard_bases: String::new(),
            find_buf: String::new(),
            focus_find: false,
            theme_mode,
            prefs_tab: super::prefs_dialog::PrefsTab::default(),
            color_blind: stored_settings.color_blind,
            interpro_consent: stored_settings.interpro_consent,
            brand_clicks: 0,
            brand_last_click: None,
            party_start: None,
            party_preview: preview_party,
            screenshot: screenshot.map(|path| ScreenshotState {
                path,
                frame: 0,
                requested: false,
                saved: false,
            }),
            tour: tour_start.map(tour::TourState::at),
            tour_rects: tour::TourRects::default(),
            tour_on_start: stored_settings.tour_on_start,
            workspace: {
                let mut w = super::workspace_ui::WorkspaceUi::new();
                w.recent = stored_settings.recent_projects.clone();
                w
            },
            reagents: {
                let mut st = super::reagent_dialog::ReagentState::new();
                st.saved_providers = stored_settings.reagent_providers.clone();
                st
            },
            feature_db: genecraft::features_db::PersonalFeatureDb::load(genecraft::features_db::PersonalFeatureDb::default_path()),
            file_assoc: super::file_assoc_ui::AssocState::new(),
            saved_settings: stored_settings,
            persist_settings,
            tour_auto: false,
            brand_logo: None,
            pending_after_save: None,
            unsaved_discarded: Vec::new(),
            primer_db,
            primer_db_path,
        };
        let screenshot_mode = app.screenshot.is_some();
        for p in open_files {
            app.open_path(p);
        }
        if app.status.is_empty() {
            app.status = "Ready".to_string();
        }
        if let Some(e) = primer_db_load_error {
            app.set_status(e, 2);
        }
        // first start without a file opens the quick tour (unless suppressed or in screenshot mode)
        if app.tour.is_none() && app.tour_on_start && no_files && no_dialog && no_view && !screenshot_mode {
            app.tour = Some(tour::TourState::new());
            app.tour_auto = true;
        }
        if rc_display || selection.is_some() {
            if let Some(doc) = app.active_mut() {
                if rc_display {
                    doc.seq_show_rc = true;
                }
                if let Some((s, e)) = selection {
                    let len = doc.len();
                    doc.selection = Some((s.min(len), e.min(len)));
                }
            }
        }
        if let Some(v) = startup_view {
            let tab = match v.to_ascii_lowercase().as_str() {
                "map" => Some(ViewTab::Map),
                "sequence" | "seq" => Some(ViewTab::Sequence),
                "enzymes" => Some(ViewTab::Enzymes),
                "features" => Some(ViewTab::Features),
                "primers" => Some(ViewTab::Primers),
                "history" => Some(ViewTab::History),
                "gel" => Some(ViewTab::Gel),
                "trace" => Some(ViewTab::Trace),
                _ => None,
            };
            if let Some(t) = tab {
                if let Some(doc) = app.active_mut() {
                    doc.view_tab = t;
                    if t == ViewTab::Gel && doc.gel.is_none() {
                        // convenience for --view gel: simulate a gel with the highlighted enzymes
                        let enz = doc.selected_enzymes.clone();
                        doc.gel = Some(genecraft::cloning::simulate_gel(doc, &enz, &genecraft::ladders::Ladder::builtin()));
                    }
                }
            }
        }
        if let Some(d) = startup_dialog {
            app.open_startup_dialog(&d);
        }
        if preview_party {
            app.party_start = Some(0.0);
        }
        app
    }

    /// Records a click on the "GeneCraft" wordmark. Seven quick clicks in a row launch the
    /// party-popper easter egg; returns true when the party starts.
    pub fn brand_click(&mut self, now: f64) -> bool {
        if let Some(t) = self.brand_last_click {
            if now - t > 1.6 {
                self.brand_clicks = 0;
            }
        }
        self.brand_last_click = Some(now);
        self.brand_clicks += 1;
        if self.brand_clicks >= 7 {
            self.brand_clicks = 0;
            self.brand_last_click = None;
            self.party_start = Some(now);
            true
        } else {
            false
        }
    }

    fn open_startup_dialog(&mut self, name: &str) {
        let ai = self.active.min(self.docs.len().saturating_sub(1));
        let low = name.to_ascii_lowercase();
        self.dialog = match low.as_str() {
            "feature" => match self.docs.get(ai) {
                Some(doc) => Dialog::Feature(dialogs::FeatureEditState::new(doc, doc.selected_feature.or_else(|| doc.features.first().map(|f| f.id)))),
                None => Dialog::None,
            },
            "primer" => match self.docs.get(ai) {
                Some(doc) => Dialog::Primer(dialogs::PrimerEditState::new(doc, doc.selected_primer.or_else(|| doc.primers.first().map(|p| p.id)))),
                None => Dialog::None,
            },
            "primer_new" | "newprimer" => match self.docs.get(ai) {
                Some(doc) => Dialog::Primer(dialogs::PrimerEditState::new_from_selection(doc)),
                None => Dialog::None,
            },
            "detect" => Dialog::Detect(dialogs::DetectState::new()),
            "cloning" => Dialog::Cloning(cloning_dialogs::CloningState::new(&self.docs, self.active)),
            "pcr" => match self.docs.get(ai) {
                Some(doc) => Dialog::Pcr(cloning_dialogs::PcrState::new(doc)),
                None => Dialog::None,
            },
            "gg" => Dialog::GoldenGate(cloning_dialogs::GgState::new(&self.docs, self.active)),
            "align" | "align_run" | "align_protein" | "align_protein_run" => {
                let low = name.to_ascii_lowercase();
                let mut st = super::align_dialog::AlignState::new(&self.docs, self.active);
                if low.contains("protein") {
                    st.set_molecule(genecraft::align::Molecule::Protein);
                }
                if low.ends_with("_run") {
                    st.run(&self.docs);
                }
                Dialog::Align(st)
            }
            "phylo" | "phylogeny" | "phylogenetic" | "phylogenetic_tree" | "tree" | "pssm" | "msa" | "msa_search" | "phylo_pssm" | "phylogeny_pssm" | "phylo_run" | "pssm_run" => {
                let low = name.to_ascii_lowercase();
                let mut st = super::phylo_dialog::PhyloState::new();
                match low.as_str() {
                    "pssm" => st.tab = 2,
                    "phylo_run" | "pssm_run" => {
                        st.align_open_documents(&self.docs);
                        st.tab = if low == "pssm_run" { 2 } else { 1 };
                    }
                    _ => {}
                }
                Dialog::Phylo(Box::new(st))
            }
            "orf" | "orf_run" | "find_orfs" => match self.docs.get(ai) {
                Some(doc) => Dialog::Orf(super::analysis_dialogs::OrfState::new(doc)),
                None => Dialog::None,
            },
            "codon" | "codon_usage" | "codon_table" => match self.docs.get(ai) {
                Some(doc) => Dialog::Codon(super::analysis_dialogs::CodonState::new(doc)),
                None => Dialog::None,
            },
            "fold" | "rnafold" | "rna_structure" | "rnafold_run" | "fold_run" => match self.docs.get(ai) {
                Some(doc) => Dialog::Fold(super::analysis_dialogs::FoldState::new(doc)),
                None => Dialog::None,
            },
            "mol" | "molview" | "molecule" | "pipeline" | "structure" | "structure3d" | "mol_run" | "pipeline_run" | "molview_run" => match self.docs.get(ai) {
                Some(doc) => Dialog::MolView(Box::new(super::molview::MolViewState::from_sequence(doc.display_name().as_str(), &doc.seq))),
                None => Dialog::None,
            },
            "upgrade" | "update" => Dialog::Upgrade(super::upgrade_dialog::UpgradeState::new()),
            "upgrade_run" | "upgrade_check" | "check_update" | "update_run" => Dialog::Upgrade(super::upgrade_dialog::UpgradeState::new_sync()),
            "assemble" | "contigs" | "assemble_contigs" => Dialog::Assemble(super::assemble_dialog::AssembleState::new(&self.docs, self.active)),
            "assemble_run" | "contigs_run" | "assemble_contigs_run" => {
                let mut st = super::assemble_dialog::AssembleState::new(&self.docs, self.active);
                st.run(&self.docs);
                Dialog::Assemble(st)
            }
            "gibson" | "gibson_assembly" | "homology" | "infusion" | "in_fusion" | "nebuilder" | "seamless" => {
                Dialog::Gibson(super::homology_dialog::GibsonState::new(&self.docs, self.active))
            }
            "gibson_run" | "homology_run" | "infusion_run" | "gibson_assembly_run" => {
                let mut st = super::homology_dialog::GibsonState::new(&self.docs, self.active);
                st.refresh();
                Dialog::Gibson(st)
            }
            "primerdesign" | "primer_design" | "autoprimer" | "auto_primer" | "design_primers" | "primers_design" | "primers" => {
                let mut st = super::primer_design_dialog::PrimerDesignState::new(&self.docs, self.active);
                st.apply_preferences(&self.mutagenesis_species, &self.mutagenesis_recent_species, self.mutagenesis_ignore_wt);
                Dialog::PrimerDesign(Box::new(st))
            }
            "order" | "primer_order" | "order_sheet" | "order_template" | "primerorder" | "primer_order_sheet" => {
                Dialog::PrimerOrder(Box::new(super::order_dialog::OrderState::new(self.primer_order_template.clone())))
            }
            "proteintools" | "protein_tools" | "proteinprops" | "protein_props" | "protparam" | "protein_properties" | "protein_gel" | "proteingel" | "gel_protein" | "sds" | "sds_page" | "sdspage" | "native" | "native_page" | "nativepage" => {
                let low = name.to_ascii_lowercase();
                let mut st = super::protein_tools_dialog::ProteinToolsState::new(self.docs.get(ai));
                if matches!(low.as_str(), "protein_gel" | "proteingel" | "gel_protein" | "sds" | "sds_page" | "sdspage" | "native" | "native_page" | "nativepage") {
                    st.tab = 1;
                }
                if matches!(low.as_str(), "native" | "native_page" | "nativepage") {
                    st.gel_mode = 1;
                }
                Dialog::ProteinTools(Box::new(st))
            }
            "gateway" | "gateway_cloning" | "gateway_bp" | "gateway_lr" | "gateway_run" | "gateway_bp_run" | "gateway_lr_run" | "gateway_cloning_run" => {
                let mut st = super::gateway_dialog::GatewayState::new(&self.docs, self.active);
                let want_lr = low == "gateway_lr" || low == "gateway_lr_run";
                let want_bp = low == "gateway_bp" || low == "gateway_bp_run";
                if want_lr || want_bp {
                    st.reaction = if want_lr { genecraft::gateway::Reaction::Lr } else { genecraft::gateway::Reaction::Bp };
                    st.auto_pick(None);
                }
                st.dirty = true;
                if low.ends_with("_run") || want_lr || want_bp {
                    st.refresh();
                }
                Dialog::Gateway(st)
            }
            "revtrans" | "revtranslate" | "reverse_translate" | "revtrans_run" | "reverse_translate_run" | "revtranslate_run" => {
                let st = super::revtrans_dialog::RevTransState::new(self.docs.get(ai));
                Dialog::RevTrans(st)
            }
            "recipe" | "recipes" | "reaction_setup" | "reaction" | "pcr_mix" | "pcr_master_mix" | "ligation" => {
                Dialog::Recipe(Box::new(super::recipe_dialog::RecipeState::new(self.docs.get(ai))))
            }
            "probe" | "hybrid" | "hybridization" | "hybridisation" | "probe_tm" | "hybridization_calculator" => {
                Dialog::Probe(Box::new(super::probe_dialog::ProbeState::new("")))
            }
            "oligo" | "oligocalc" | "oligo_calculator" | "oligo_calc" => Dialog::Oligo(Box::new(super::oligo_dialog::OligoState::new(""))),
            "media" | "antibiotics" | "media_antibiotics" | "media_antibiotic" => Dialog::Media(Box::new(super::media_dialog::MediaState::new())),
            "featuredb" | "feature_db" | "features_db" | "common_features" | "feature_database" => {
                Dialog::FeatureDb(Box::new(super::feature_db_dialog::FeatureDbState::new()))
            }
            "props" | "properties" | "sequence_properties" | "seqprops" | "props_dna" => match self.docs.get(ai) {
                Some(doc) => Dialog::Props(super::props_dialog::PropsState::new(doc, super::props_dialog::PropsTab::Dna)),
                None => Dialog::None,
            },
            "props_protein" | "protein_props" | "properties_protein" => match self.docs.get(ai) {
                Some(doc) => Dialog::Props(super::props_dialog::PropsState::new(doc, super::props_dialog::PropsTab::Protein)),
                None => Dialog::None,
            },
            "primerdb" | "primer_db" | "primer_database" | "primers_db" | "primerdatabase" => {
                Dialog::PrimerDb(Box::new(super::primer_db_dialog::PrimerDbState::new()))
            }
            "mapexport" | "map_export" | "mapimage" | "map_image" | "exportmap" | "export_map" => {
                Dialog::MapExport(Box::new(super::map_export_dialog::MapExportState::from_settings(&self.current_settings())))
            }
            "online" | "online_tools" | "blast" | "online_blast" | "ncbi_blast" => {
                Dialog::Online(Box::new(super::online_dialog::OnlineState::with_tab(super::online_dialog::OnlineTab::Blast)))
            }
            "blastp" | "protein_blast" => {
                let mut st = super::online_dialog::OnlineState::with_tab(super::online_dialog::OnlineTab::Blast);
                st.program_idx = genecraft::online::program_index("blastp");
                st.database_idx = genecraft::online::db_index("nr", true);
                Dialog::Online(Box::new(st))
            }
            "blastn" => {
                let mut st = super::online_dialog::OnlineState::with_tab(super::online_dialog::OnlineTab::Blast);
                st.program_idx = genecraft::online::program_index("blastn");
                Dialog::Online(Box::new(st))
            }
            "swissmodel" | "swiss_model" | "swiss" => {
                Dialog::Online(Box::new(super::online_dialog::OnlineState::with_tab(super::online_dialog::OnlineTab::SwissModel)))
            }
            "download" | "downloads" | "download_sequence" | "ncbi_download" => {
                Dialog::Online(Box::new(super::online_dialog::OnlineState::with_tab(super::online_dialog::OnlineTab::Download)))
            }
            "interpro" | "interpro_domains" | "domains" | "pfam" | "domain_search" => {
                Dialog::Online(Box::new(super::online_dialog::OnlineState::with_tab(super::online_dialog::OnlineTab::Interpro)))
            }
            "database" | "databases" | "database_search" | "search_db" | "uniprot" | "rcsb" | "rcsb_pdb" | "addgene" => {
                let mut st = super::online_dialog::OnlineState::with_tab(super::online_dialog::OnlineTab::Search);
                st.search_db = match low.as_str() {
                    "rcsb" | "rcsb_pdb" => 1,
                    "addgene" => 2,
                    _ => 0,
                };
                Dialog::Online(Box::new(st))
            }
            "crispr" | "crispr_guides" | "crispr_guide_design" | "guides" => match self.docs.get(ai) {
                Some(doc) => {
                    let mut st = super::crispr_dialog::CrisprState::new();
                    st.refresh(doc);
                    Dialog::Crispr(st)
                }
                None => Dialog::None,
            },
            "prefs" | "preferences" | "settings" => Dialog::Prefs,
            "reagents" | "reagent" | "reagent_library" | "reagentlibrary" => {
                self.reagents.reload();
                Dialog::ReagentLibrary
            }
            "portal" | "web" => Dialog::Portal(super::portal_dialog::PortalState::new(&self.docs, self.active)),
            "biosamples" => Dialog::Biosamples(super::biosamples_dialog::BiosamplesState::new()),
            "snapgene" | "snapgene_sync" | "snapgene-sync" => Dialog::SnapGeneSync(Box::new(super::snapgene_sync_dialog::SnapGeneSyncState::new())),
            "portal_run" | "web_run" => {
                let mut st = super::portal_dialog::PortalState::new(&self.docs, self.active);
                st.start();
                Dialog::Portal(st)
            }
            "icons" | "icon_sheet" => Dialog::IconSheet,
            "gel" => match self.docs.get(ai) {
                Some(doc) => {
                    let rows = enzymes::analyze_all(&doc.seq, doc.is_circular());
                    Dialog::Gel(cloning_dialogs::GelDialogState::new(doc, &rows))
                }
                None => Dialog::None,
            },
            "newdoc" => Dialog::NewDoc(dialogs::NewDocState {
                name: "Untitled.dna".to_string(),
                rna: false,
                circular: true,
                single: false,
                sequence: String::new(),
                error: String::new(),
            }),
            "linearize" => Dialog::Linearize(dialogs::LinearizeState { pos: "1".to_string(), error: String::new() }),
            "insert" => match self.docs.get(ai) {
                Some(doc) => Dialog::BaseEdit(dialogs::BaseEditState {
                    mode: dialogs::BaseMode::Insert { pos: doc.selection.map(|(_, e)| e).unwrap_or(doc.len()) },
                    text: String::new(),
                    error: String::new(),
                }),
                None => Dialog::None,
            },
            "about" => Dialog::About,
            "shortcuts" => Dialog::Shortcuts,
            "open" => {
                self.begin_file_dialog(FileMode::Open, String::new());
                Dialog::None
            }
            "saveas" => {
                let sug = self.suggested_dna_name("dna");
                self.begin_file_dialog(FileMode::SaveDna, sug);
                Dialog::None
            }
            _ => Dialog::None,
        };
    }

    /// Build an app state without a window or GPU (for automated tests and headless automation).
    pub fn headless(docs: Vec<DnaDoc>) -> Self {
        let mut app = App {
            docs,
            active: 0,
            next_doc_id: 1,
            sidebar_filter: String::new(),
            show_sidebar: true,
            show_desc_panel: true,
            status: String::new(),
            status_kind: 0,
            status_expanded: false,
            table_state: tables::TableState::default(),
            dialog: Dialog::None,
            file_dialog: None,
            native_dialog: None,
            last_dir: None,
            use_native_dialogs: false,
            enzyme_cache: None,
            clipboard_bases: String::new(),
            find_buf: String::new(),
            focus_find: false,
            theme_mode: theme::ThemeMode::System,
            prefs_tab: super::prefs_dialog::PrefsTab::default(),
            color_blind: false,
            interpro_consent: false,
            brand_clicks: 0,
            brand_last_click: None,
            party_start: None,
            party_preview: false,
            screenshot: None,
            tour: None,
            tour_rects: tour::TourRects::default(),
            tour_on_start: false,
            saved_settings: genecraft::settings::Settings::default(),
            persist_settings: false,
            tour_auto: false,
            brand_logo: None,
            pending_after_save: None,
            unsaved_discarded: Vec::new(),
            map_watermark: true,
            map_watermark_text: super::map_export::DEFAULT_WATERMARK_TEXT.to_string(),
            primer_order_template: None,
            mutagenesis_species: "ecoli".to_string(),
            mutagenesis_recent_species: Vec::new(),
            mutagenesis_ignore_wt: false,
            tm_model: genecraft::sequtil::TmModel::default(),
            primer_db: Vec::new(),
            primer_db_path: None,
            workspace: super::workspace_ui::WorkspaceUi::new(),
            reagents: super::reagent_dialog::ReagentState::detached(),
            feature_db: genecraft::features_db::PersonalFeatureDb::empty(),
            file_assoc: super::file_assoc_ui::AssocState::detached(),
        };
        app.next_doc_id = app.docs.iter().map(|d| d.doc_id).max().unwrap_or(0) + 1;
        for d in &mut app.docs {
            d.sync_feature_references();
        }
        app
    }

    /// Live preferences, in the form written to the settings file.
    pub fn current_settings(&self) -> genecraft::settings::Settings {
        genecraft::settings::Settings {
            theme: self.theme_mode.arg().to_string(),
            color_blind: self.color_blind,
            interpro_consent: self.interpro_consent,
            lang: genecraft::i18n::lang().code().to_string(),
            tour_on_start: self.tour_on_start,
            show_sidebar: self.show_sidebar,
            show_desc_panel: self.show_desc_panel,
            last_dir: self.last_dir.as_ref().map(|p| p.display().to_string()),
            map_watermark: self.map_watermark,
            map_watermark_text: self.map_watermark_text.clone(),
            primer_order_template: self.primer_order_template.clone(),
            mutagenesis_species: self.mutagenesis_species.clone(),
            mutagenesis_recent_species: self.mutagenesis_recent_species.clone(),
            mutagenesis_ignore_wt: self.mutagenesis_ignore_wt,
            tm_model: self.tm_model.code().to_string(),
            recent_projects: self.workspace.recent.clone(),
            reagent_providers: self.reagents.saved_providers.clone(),
        }
    }

    /// Save the preferences to the user's settings file when something changed since last save.
    pub fn sync_settings(&mut self) {
        if !self.persist_settings {
            return;
        }
        let cur = self.current_settings();
        if cur != self.saved_settings {
            if genecraft::settings::save(&cur).is_ok() {
                self.saved_settings = cur;
            }
        }
    }

    pub(crate) fn set_status(&mut self, msg: impl Into<String>, kind: u8) {
        self.status = msg.into();
        self.status_kind = kind;
        self.status_expanded = false;
    }
    pub(crate) fn active_ref(&self) -> Option<&DnaDoc> {
        self.docs.get(self.active.min(self.docs.len().saturating_sub(1)))
    }
    pub(crate) fn active_mut(&mut self) -> Option<&mut DnaDoc> {
        if self.docs.is_empty() {
            None
        } else {
            let i = self.active.min(self.docs.len() - 1);
            self.docs.get_mut(i)
        }
    }
    pub(crate) fn alloc_doc_id(&mut self) -> u64 {
        let id = self.next_doc_id.max(1);
        self.next_doc_id = id + 1;
        id
    }

    // -----------------------------------------------------------------
    // Screenshot mode
    // -----------------------------------------------------------------

    fn handle_screenshot(&mut self, ctx: &egui::Context) {
        let Some(ss) = self.screenshot.as_mut() else { return };
        ctx.request_repaint();
        ss.frame += 1;
        let mut img: Option<std::sync::Arc<egui::ColorImage>> = None;
        ctx.input(|i| {
            for ev in &i.events {
                if let egui::Event::Screenshot { image, .. } = ev {
                    img = Some(image.clone());
                }
            }
        });
        if let Some(image) = img {
            let [w, h] = image.size;
            let mut buf: Vec<u8> = Vec::with_capacity(w * h * 4);
            for p in &image.pixels {
                let [r, g, b, a] = p.to_array();
                buf.extend_from_slice(&[r, g, b, a]);
            }
            if let Some(parent) = ss.path.parent() {
                if !parent.as_os_str().is_empty() {
                    let _ = std::fs::create_dir_all(parent);
                }
            }
            if let Some(rgba) = image::RgbaImage::from_raw(w as u32, h as u32, buf) {
                let _ = rgba.save(&ss.path);
            }
            ss.saved = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        }
        // Wait a few frames for fonts and layout to settle, then request a screenshot.
        // Re-request periodically in case the first request arrived before the window was ready.
        if ss.frame >= 20 && (!ss.requested || ss.frame % 90 == 20) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::default()));
            ss.requested = true;
        }
        if ss.frame > 1200 {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }

    // -----------------------------------------------------------------
    // Keyboard shortcuts
    // -----------------------------------------------------------------

    fn handle_shortcuts(&mut self, ctx: &egui::Context, actions: &mut Vec<Action>) {
        if !matches!(self.dialog, Dialog::None) || self.file_dialog.is_some() || self.native_dialog.is_some() {
            return;
        }
        let typing = ctx.wants_keyboard_input();
        let keys: Vec<(egui::Key, bool, bool)> = ctx.input(|i| {
            i.events
                .iter()
                .filter_map(|e| match e {
                    egui::Event::Key { key, pressed: true, modifiers, .. } => Some((*key, modifiers.command, modifiers.shift)),
                    _ => None,
                })
                .collect()
        });
        for (key, cmd, shift) in keys {
            if cmd {
                match key {
                    egui::Key::Z => actions.push(if shift { Action::Redo } else { Action::Undo }),
                    egui::Key::Y => actions.push(Action::Redo),
                    egui::Key::N => actions.push(Action::NewDocDialog),
                    egui::Key::O => actions.push(Action::OpenFileDialog),
                    egui::Key::S => actions.push(Action::SaveDoc),
                    egui::Key::W => {
                        // Cmd+W / Ctrl+W closes the current tab
                        if let Some(doc) = self.active_ref() {
                            actions.push(Action::CloseDoc(doc.doc_id));
                        }
                    }
                    egui::Key::F => self.focus_find = true,
                    egui::Key::C if !typing => actions.push(Action::CopySelection),
                    egui::Key::X if !typing => actions.push(Action::CutSelection),
                    egui::Key::V if !typing => actions.push(Action::PasteClipboard),
                    egui::Key::A if !typing => actions.push(Action::SelectAll),
                    egui::Key::Plus | egui::Key::Equals => actions.push(Action::Zoom(1.15)),
                    egui::Key::Minus => actions.push(Action::Zoom(1.0 / 1.15)),
                    egui::Key::Num0 => actions.push(Action::ResetZoom),
                    egui::Key::Num1 => actions.push(Action::SetTab(ViewTab::Map)),
                    egui::Key::Num2 => actions.push(Action::SetTab(ViewTab::Sequence)),
                    egui::Key::Num3 => actions.push(Action::SetTab(ViewTab::Enzymes)),
                    egui::Key::Num4 => actions.push(Action::SetTab(ViewTab::Features)),
                    egui::Key::Num5 => actions.push(Action::SetTab(ViewTab::Primers)),
                    egui::Key::Num6 => actions.push(Action::SetTab(ViewTab::History)),
                    egui::Key::Num7 => actions.push(Action::SetTab(ViewTab::Gel)),
                    _ => {}
                }
            } else if !typing {
                match key {
                    egui::Key::Delete | egui::Key::Backspace => actions.push(Action::DeleteSelection),
                    egui::Key::F3 => actions.push(Action::FindNext(if shift { -1 } else { 1 })),
                    egui::Key::Escape => actions.push(Action::ClearSelection),
                    _ => {}
                }
            }
        }
    }

    // -----------------------------------------------------------------
    // Menu bar
    // -----------------------------------------------------------------

    /// Draw the guided tour (dim overlay, highlight and card) while it is running.
    fn tour_overlay(&mut self, ctx: &egui::Context) {
        let Some(mut st) = self.tour.take() else { return };
        let screen = ctx.screen_rect();
        let closed = tour::overlay(ctx, &mut st, &self.tour_rects, screen);
        if !closed {
            self.tour = Some(st);
        } else if self.tour_auto {
            // the tour was offered automatically: having seen it once is enough
            self.tour_auto = false;
            self.tour_on_start = false;
        }
    }

    fn menu_bar(&mut self, ctx: &egui::Context, actions: &mut Vec<Action>) {
        egui::TopBottomPanel::top("menu_bar")
            .frame(egui::Frame::NONE.fill(theme::BG_PANEL()).inner_margin(egui::Margin::symmetric(8, 2)))
            .show(ctx, |ui| {
                self.tour_rects.menu = ui.max_rect();
                if self.brand_logo.is_none() {
                    self.brand_logo = load_brand_logo(ctx);
                }
                let brand_logo = self.brand_logo.clone();
                egui::menu::bar(ui, |ui| {
                    // logo + wordmark, clickable: seven quick clicks pop the party poppers
                    let brand = brand_button(ui, brand_logo.as_ref());
                    let brand = brand.on_hover_cursor(egui::CursorIcon::PointingHand);
                    if brand.clicked() {
                        let now = ctx.input(|i| i.time);
                        if self.brand_click(now) {
                            actions.push(Action::Status("🎉 Party popper! Happy cloning".to_string()));
                        }
                    }
                    ui.add_space(8.0);
                    ui.menu_button(tr("File"), |ui| self.file_menu(ui, actions));
                    ui.menu_button(tr("Edit"), |ui| self.edit_menu(ui, actions));
                    ui.menu_button(tr("View"), |ui| self.view_menu(ui, actions));
                    ui.menu_button(tr("Enzymes"), |ui| self.enzymes_menu(ui, actions));
                    ui.menu_button(tr("Features"), |ui| self.features_menu(ui, actions));
                    ui.menu_button(tr("Primers"), |ui| self.primers_menu(ui, actions));
                    ui.menu_button(tr("Actions"), |ui| self.actions_menu(ui, actions));
                    ui.menu_button(tr("Help"), |ui| self.help_menu(ui, actions));
                });
            });
    }

    /// Foreground confetti and party-popper animation for the wordmark easter egg.
    fn party_overlay(&mut self, ctx: &egui::Context) {
        let Some(start) = self.party_start else { return };
        const DUR: f32 = 3.6;
        let now = ctx.input(|i| i.time);
        // `--party` freezes the animation just after the burst so screenshots are deterministic
        let t = if self.party_preview { 0.55 } else { (now - start) as f32 };
        if t > DUR || t < 0.0 {
            self.party_start = None;
            return;
        }
        ctx.request_repaint();
        let screen = ctx.screen_rect();
        const PALETTE: [Color32; 8] = [
            Color32::from_rgb(0xe5, 0x39, 0x35),
            Color32::from_rgb(0xfb, 0x8c, 0x00),
            Color32::from_rgb(0xfd, 0xd8, 0x35),
            Color32::from_rgb(0x43, 0xa0, 0x47),
            Color32::from_rgb(0x1e, 0x88, 0xe5),
            Color32::from_rgb(0x8e, 0x24, 0xaa),
            Color32::from_rgb(0xd8, 0x1b, 0x60),
            Color32::from_rgb(0x00, 0xac, 0xc1),
        ];
        egui::Area::new(egui::Id::new("party_overlay"))
            .order(egui::Order::Foreground)
            .interactable(false)
            .fixed_pos(screen.min)
            .show(ctx, |ui| {
                let (rect, _) = ui.allocate_exact_size(screen.size(), Sense::hover());
                let p = ui.painter_at(rect);
                // the logo and wordmark sit at the top-left of the menu bar
                let origin = Pos2::new(rect.left() + 58.0, rect.top() + 14.0);
                let fade = if t > DUR - 0.6 { ((DUR - t) / 0.6).clamp(0.0, 1.0) } else { 1.0 };
                let a8 = |c: Color32, k: f32| -> Color32 {
                    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), (k.clamp(0.0, 1.0) * 255.0) as u8)
                };
                // burst flash ring expanding from the wordmark
                if t < 0.4 {
                    let k = t / 0.4;
                    p.circle_stroke(
                        origin,
                        8.0 + 90.0 * k,
                        Stroke::new(3.5 * (1.0 - k) + 0.5, Color32::from_rgba_unmultiplied(0xfd, 0xd8, 0x35, ((1.0 - k) * 200.0) as u8)),
                    );
                }
                // deterministic pseudo-random number for particle `i`
                let seed = |i: u32, salt: u32| -> f32 {
                    let mut x = i.wrapping_mul(0x9E37_79B9).wrapping_add(salt.wrapping_mul(0x85EB_CA6B)).wrapping_add(0x632B_E59B);
                    x ^= x >> 15;
                    x = x.wrapping_mul(0x2C1B_3C6D);
                    x ^= x >> 12;
                    x = x.wrapping_mul(0x297A_2D39);
                    x ^= x >> 15;
                    (x & 0xFFFF) as f32 / 65535.0
                };
                let tau = std::f32::consts::TAU;
                // confetti: three staggered bursts from the wordmark that fan into the window
                // (shallow up-right, down-right and down-left) so they stay on screen while falling
                for i in 0..170u32 {
                    let burst = i % 3;
                    let delay = match burst {
                        0 => 0.0,
                        1 => 0.08,
                        _ => 0.20,
                    };
                    let tt = t - delay;
                    if tt < 0.0 {
                        continue;
                    }
                    let o = match burst {
                        0 => origin + Vec2::new(8.0, 2.0),
                        1 => origin + Vec2::new(4.0, 4.0),
                        _ => origin + Vec2::new(0.0, 4.0),
                    };
                    let ang = match burst {
                        0 => -0.85 + seed(i, 1) * 0.80,
                        1 => 0.05 + seed(i, 1) * 0.90,
                        _ => 1.35 + seed(i, 1) * 0.95,
                    };
                    let speed = 220.0 + seed(i, 2) * 340.0;
                    let g = 620.0;
                    let pos = Pos2::new(o.x + ang.cos() * speed * tt, o.y + ang.sin() * speed * tt + 0.5 * g * tt * tt);
                    if pos.y > rect.bottom() + 24.0 || pos.x < rect.left() - 24.0 || pos.x > rect.right() + 24.0 {
                        continue;
                    }
                    let shape_kind = seed(i, 3);
                    let rot = seed(i, 4) * tau + tt * (5.0 + seed(i, 5) * 10.0) * if seed(i, 6) > 0.5 { 1.0 } else { -1.0 };
                    let w = 3.6 + seed(i, 7) * 4.8;
                    let hgt = 2.2 + seed(i, 8) * 2.4;
                    let col = a8(PALETTE[(seed(i, 9) * PALETTE.len() as f32) as usize % PALETTE.len()], fade);
                    if shape_kind < 0.16 {
                        // round confetti dot
                        p.circle_filled(pos, 2.0 + seed(i, 10) * 1.8, col);
                    } else if shape_kind > 0.86 {
                        // curly paper streamer: short wavy polyline
                        let (rs, rc) = rot.sin_cos();
                        let mut prev = pos;
                        for s in 1..=5 {
                            let along = s as f32 * 3.0;
                            let wob = ((s as f32 * 1.3) + tt * 8.0).sin() * 2.4;
                            let q = Pos2::new(pos.x + along * rc - wob * rs, pos.y + along * rs + wob * rc);
                            p.line_segment([prev, q], Stroke::new(1.6, col));
                            prev = q;
                        }
                    } else {
                        // tumbling paper rectangle
                        let (rs, rc) = rot.sin_cos();
                        let corner = |dx: f32, dy: f32| -> Pos2 { Pos2::new(pos.x + dx * rc - dy * rs, pos.y + dx * rs + dy * rc) };
                        let pts = vec![corner(-w, -hgt), corner(w, -hgt), corner(w, hgt), corner(-w, hgt)];
                        p.add(egui::Shape::convex_polygon(pts, col, Stroke::NONE));
                    }
                }
                // two bouncing party poppers that pop out right below the wordmark
                let bounce = (t * 2.4).sin().abs();
                let sz_big = 26.0 + 12.0 * bounce;
                p.text(
                    origin + Vec2::new(12.0 - 5.0 * bounce, 24.0 - 14.0 * bounce),
                    Align2::CENTER_CENTER,
                    "🎉",
                    FontId::proportional(sz_big),
                    a8(Color32::from_rgb(0xf5, 0xa6, 0x23), fade),
                );
                p.text(
                    origin + Vec2::new(52.0 + 5.0 * bounce, 22.0 - 11.0 * bounce),
                    Align2::CENTER_CENTER,
                    "🎉",
                    FontId::proportional(sz_big * 0.82),
                    a8(Color32::from_rgb(0xe8, 0x5d, 0x9c), fade),
                );
                // caption that drifts down and fades out
                if t > 0.1 {
                    let k = ((t - 0.1) / 1.8).clamp(0.0, 1.0);
                    let cap_a = (1.0 - k) * fade;
                    p.text(
                        origin + Vec2::new(70.0, 66.0 + 22.0 * k),
                        Align2::CENTER_CENTER,
                        "Party popper!",
                        theme::bold(15.0),
                        a8(Color32::from_rgb(0xf5, 0xa6, 0x23), cap_a),
                    );
                }
            });
    }

    fn menu_item(ui: &mut egui::Ui, label: &str, shortcut: &str) -> bool {
        let mut b = egui::Button::new(label);
        if !shortcut.is_empty() {
            b = b.shortcut_text(shortcut);
        }
        ui.add(b).clicked()
    }

    fn file_menu(&mut self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        if Self::menu_item(ui, tr("New DNA or RNA File…"), "Ctrl+N") {
            actions.push(Action::NewDocDialog);
            ui.close_menu();
        }
        if Self::menu_item(ui, tr("Open File…"), "Ctrl+O") {
            actions.push(Action::OpenFileDialog);
            ui.close_menu();
        }
        if Self::menu_item(ui, tr("Experiment Workspace…"), "") {
            actions.push(Action::OpenWorkspace);
            ui.close_menu();
        }
        ui.separator();
        let has_doc = !self.docs.is_empty();
        if ui.add_enabled(has_doc, egui::Button::new(tr("Save")).shortcut_text("Ctrl+S")).clicked() {
            actions.push(Action::SaveDoc);
            ui.close_menu();
        }
        if ui.add_enabled(has_doc, egui::Button::new(tr("Save As…"))).clicked() {
            actions.push(Action::SaveDocAs);
            ui.close_menu();
        }
        ui.menu_button(tr("Export"), |ui| {
            if ui.add_enabled(has_doc, egui::Button::new(tr("GenBank File (.gb)…"))).clicked() {
                actions.push(Action::ExportGenBank);
                ui.close_menu();
            }
            if ui.add_enabled(has_doc, egui::Button::new(tr("FASTA File (.fasta)…"))).clicked() {
                actions.push(Action::ExportFasta);
                ui.close_menu();
            }
            ui.separator();
            if ui.add_enabled(has_doc, egui::Button::new(tr("Features Table (features.csv)…"))).clicked() {
                actions.push(Action::ExportFeaturesCsv);
                ui.close_menu();
            }
            if ui.add_enabled(has_doc, egui::Button::new(tr("Primers Table (primers.csv)…"))).clicked() {
                actions.push(Action::ExportPrimersCsv);
                ui.close_menu();
            }
            ui.separator();
            if ui.add_enabled(has_doc, egui::Button::new(tr("Map Image…"))).clicked() {
                actions.push(Action::OpenMapExportDialog);
                ui.close_menu();
            }
        });
        ui.separator();
        let cur = self.active_ref().map(|d| d.doc_id);
        if ui.add_enabled(cur.is_some(), egui::Button::new(tr("Close Document"))).clicked() {
            if let Some(id) = cur {
                actions.push(Action::CloseDoc(id));
            }
            ui.close_menu();
        }
        if Self::menu_item(ui, tr("Exit"), "") {
            actions.push(Action::Exit);
            ui.close_menu();
        }
    }

    fn edit_menu(&mut self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        let (has_doc, undo_ok, redo_ok) = match self.active_ref() {
            Some(d) => (true, !d.undo_stack.is_empty(), !d.redo_stack.is_empty()),
            None => (false, false, false),
        };
        if ui.add_enabled(undo_ok, egui::Button::new(tr("Undo")).shortcut_text("Ctrl+Z")).clicked() {
            actions.push(Action::Undo);
            ui.close_menu();
        }
        if ui.add_enabled(redo_ok, egui::Button::new(tr("Redo")).shortcut_text("Ctrl+Y")).clicked() {
            actions.push(Action::Redo);
            ui.close_menu();
        }
        ui.separator();
        if ui.add_enabled(has_doc, egui::Button::new(tr("Cut")).shortcut_text("Ctrl+X")).clicked() {
            actions.push(Action::CutSelection);
            ui.close_menu();
        }
        if ui.add_enabled(has_doc, egui::Button::new(tr("Copy")).shortcut_text("Ctrl+C")).clicked() {
            actions.push(Action::CopySelection);
            ui.close_menu();
        }
        if ui.add_enabled(has_doc, egui::Button::new(tr("Paste")).shortcut_text("Ctrl+V")).clicked() {
            actions.push(Action::PasteClipboard);
            ui.close_menu();
        }
        ui.separator();
        if ui.add_enabled(has_doc, egui::Button::new(tr("Select All")).shortcut_text("Ctrl+A")).clicked() {
            actions.push(Action::SelectAll);
            ui.close_menu();
        }
        if ui.add_enabled(has_doc, egui::Button::new(tr("Delete Selection")).shortcut_text("Del")).clicked() {
            actions.push(Action::DeleteSelection);
            ui.close_menu();
        }
        if ui.add_enabled(has_doc, egui::Button::new(tr("Insert Bases…"))).clicked() {
            actions.push(Action::InsertBasesDialog);
            ui.close_menu();
        }
        if ui.add_enabled(has_doc, egui::Button::new(tr("Replace Selection…"))).clicked() {
            actions.push(Action::ReplaceSelectionDialog);
            ui.close_menu();
        }
        ui.separator();
        if Self::menu_item(ui, tr("Find…"), "Ctrl+F") {
            self.focus_find = true;
            ui.close_menu();
        }
        if ui.add_enabled(has_doc, egui::Button::new(tr("Find Next")).shortcut_text("F3")).clicked() {
            actions.push(Action::FindNext(1));
            ui.close_menu();
        }
        ui.separator();
        if Self::menu_item(ui, tr("Preferences…"), "Ctrl+,") {
            actions.push(Action::OpenPrefsDialog);
            ui.close_menu();
        }
    }

    fn view_menu(&mut self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        let has_doc = !self.docs.is_empty();
        if has_doc {
            let ai = self.active.min(self.docs.len() - 1);
            let cur = self.docs[ai].view_tab;
            for t in [ViewTab::Map, ViewTab::Sequence, ViewTab::Enzymes, ViewTab::Features, ViewTab::Primers, ViewTab::History, ViewTab::Gel] {
                let pending = self.docs[ai].gel.is_some();
                let mut b = egui::Button::new(t.label()).selected(cur == t);
                if t == ViewTab::Gel && !pending {
                    // Gel tab always lists; without a simulated gel the view shows an empty state
                }
                if ui.add(b).clicked() {
                    actions.push(Action::SetTab(t));
                    ui.close_menu();
                }
            }
            if self.docs.get(ai).map(|d| d.trace.is_some()).unwrap_or(false) {
                if ui.add(egui::Button::new(ViewTab::Trace.label()).selected(cur == ViewTab::Trace)).clicked() {
                    actions.push(Action::SetTab(ViewTab::Trace));
                    ui.close_menu();
                }
            }
            ui.separator();
            if ui.add(egui::Button::new(tr("Zoom In")).shortcut_text("Ctrl++")).clicked() {
                actions.push(Action::Zoom(1.15));
                ui.close_menu();
            }
            if ui.add(egui::Button::new(tr("Zoom Out")).shortcut_text("Ctrl+-")).clicked() {
                actions.push(Action::Zoom(1.0 / 1.15));
                ui.close_menu();
            }
            if ui.add(egui::Button::new(tr("Zoom All")).shortcut_text("Ctrl+0")).clicked() {
                actions.push(Action::ResetZoom);
                ui.close_menu();
            }
            ui.separator();
        }
    }

    fn enzymes_menu(&mut self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        let has_doc = !self.docs.is_empty();
        if ui.add_enabled(has_doc, egui::Button::new(tr("Choose Enzymes…"))).clicked() {
            actions.push(Action::SetTab(ViewTab::Enzymes));
            ui.close_menu();
        }
        ui.separator();
        if let Some(doc) = self.active_mut() {
            for s in enzymes::ENZYME_SETS {
                if ui.add(egui::Button::new(*s).selected(doc.enzyme_set == *s)).clicked() {
                    doc.enzyme_set = s.to_string();
                    ui.close_menu();
                }
            }
            ui.separator();
            ui.checkbox(&mut doc.seq_show_all_sites, tr("Show All Sites in Sequence View"));
        } else {
            ui.label(egui::RichText::new(tr("No document open")).size(12.0).color(theme::TEXT_FAINT()));
        }
    }

    fn features_menu(&mut self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        let has_doc = !self.docs.is_empty();
        if ui.add_enabled(has_doc, egui::Button::new(tr("Add Feature…"))).clicked() {
            actions.push(Action::EditFeature(None));
            ui.close_menu();
        }
        let sel = self.active_ref().and_then(|d| d.selected_feature);
        if ui.add_enabled(sel.is_some(), egui::Button::new(tr("Edit Selected Feature"))).clicked() {
            actions.push(Action::EditFeature(sel));
            ui.close_menu();
        }
        if ui.add_enabled(sel.is_some(), egui::Button::new(tr("Duplicate Selected Feature"))).clicked() {
            if let Some(id) = sel {
                actions.push(Action::DuplicateFeature(id));
            }
            ui.close_menu();
        }
        if ui.add_enabled(sel.is_some(), egui::Button::new(tr("Delete Selected Feature"))).clicked() {
            if let Some(id) = sel {
                actions.push(Action::DeleteFeature(id));
            }
            ui.close_menu();
        }
        ui.separator();
        if ui.add_enabled(has_doc, egui::Button::new(tr("Detect Common Features…"))).clicked() {
            actions.push(Action::OpenDetect);
            ui.close_menu();
        }
        if let Some(doc) = self.active_mut() {
            ui.separator();
            if ui.button(tr("Show All Features")).clicked() {
                for f in doc.features.iter_mut() {
                    f.visible = true;
                }
                ui.close_menu();
            }
            if ui.button(tr("Hide All Features")).clicked() {
                for f in doc.features.iter_mut() {
                    f.visible = false;
                }
                ui.close_menu();
            }
        }
    }

    fn primers_menu(&mut self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        let has_doc = !self.docs.is_empty();
        if ui.add_enabled(has_doc, egui::Button::new(tr("Add Primer…"))).clicked() {
            actions.push(Action::EditPrimer(None));
            ui.close_menu();
        }
        let sel = self.active_ref().and_then(|d| d.selected_primer);
        if ui.add_enabled(sel.is_some(), egui::Button::new(tr("Edit Selected Primer"))).clicked() {
            actions.push(Action::EditPrimer(sel));
            ui.close_menu();
        }
        if ui.add_enabled(sel.is_some(), egui::Button::new(tr("Delete Selected Primer"))).clicked() {
            if let Some(id) = sel {
                actions.push(Action::DeletePrimer(id));
            }
            ui.close_menu();
        }
        ui.separator();
        if ui.add_enabled(has_doc, egui::Button::new(tr("Analyze Primers"))).clicked() {
            if let Some(doc) = self.active_mut() {
                let n = doc.primers.len();
                let bound = doc.primers.iter().filter(|p| !p.bindings.is_empty()).count();
                let unbound = n - bound;
                doc.view_tab = ViewTab::Primers;
                self.status = format!("Analyzed {} primer(s): {} bind the template, {} do not", n, bound, unbound);
                self.status_kind = if unbound == 0 { 1 } else { 0 };
            }
            ui.close_menu();
        }
        if ui.add_enabled(has_doc, egui::Button::new(tr("Simulate PCR…"))).clicked() {
            actions.push(Action::OpenPcrDialog);
            ui.close_menu();
        }
    }

    fn actions_menu(&mut self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        // menu entries stay on one line in every language (no wrapped two-line items)
        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
        let has_doc = !self.docs.is_empty();
        // The Actions menu is a short hub of submenus (the full lists live in the Tools and
        // Cloning menus of the toolbar).
        ui.menu_button(tr("Cloning & Assembly"), |ui| {
            if ui.add_enabled(has_doc, egui::Button::new(tr("Restriction and Insertion Cloning: Insert Fragment…"))).clicked() {
                actions.push(Action::OpenCloningDialog);
                ui.close_menu();
            }
            if ui.add_enabled(has_doc, egui::Button::new(tr("PCR…"))).clicked() {
                actions.push(Action::OpenPcrDialog);
                ui.close_menu();
            }
            if ui.add_enabled(has_doc, egui::Button::new(tr("Golden Gate Assembly…"))).clicked() {
                actions.push(Action::OpenGgDialog);
                ui.close_menu();
            }
            if ui.add_enabled(has_doc, egui::Button::new(tr("Gibson Assembly (Homology Cloning)…"))).clicked() {
                actions.push(Action::OpenGibsonDialog);
                ui.close_menu();
            }
            if ui.add_enabled(has_doc, egui::Button::new(tr("Gateway Cloning (BP / LR Recombination)…"))).clicked() {
                actions.push(Action::OpenGatewayDialog);
                ui.close_menu();
            }
            if ui.add_enabled(has_doc, egui::Button::new(tr("Auto Primer Design (Assembly / Mutagenesis)…"))).clicked() {
                actions.push(Action::OpenPrimerDesignDialog);
                ui.close_menu();
            }
        });
        ui.menu_button(tr("Primers & Recipes"), |ui| {
            if ui.button(tr("Primer Order Sheet (XLSX)…")).clicked() {
                actions.push(Action::OpenOrderDialog);
                ui.close_menu();
            }
            if ui.button(tr("Primer Database…")).clicked() {
                actions.push(Action::OpenPrimerDbDialog);
                ui.close_menu();
            }
            ui.separator();
            if ui.button(tr("Reaction Setup (PCR Master Mix, Ligation, Agarose Gel)…")).clicked() {
                actions.push(Action::OpenRecipeDialog);
                ui.close_menu();
            }
            if ui.button(tr("Hybridization Calculator…")).clicked() {
                actions.push(Action::OpenProbeDialog);
                ui.close_menu();
            }
            if ui.button(tr("Oligo Calculator…")).clicked() {
                actions.push(Action::OpenOligoDialog);
                ui.close_menu();
            }
            if ui.button(tr("Media & Antibiotics…")).clicked() {
                actions.push(Action::OpenMediaDialog);
                ui.close_menu();
            }
        });
        ui.menu_button(tr("Analysis"), |ui| {
            if ui.add_enabled(has_doc, egui::Button::new(tr("Align Sequences…"))).clicked() {
                actions.push(Action::OpenAlignDialog);
                ui.close_menu();
            }
            if ui.button(tr("Phylogeny & PSSM (MSA Search, Tree, PSSM)…")).clicked() {
                actions.push(Action::OpenPhyloDialog);
                ui.close_menu();
            }
            if ui.add_enabled(has_doc, egui::Button::new(tr("Find ORFs (Open Reading Frames)…"))).clicked() {
                actions.push(Action::OpenOrfDialog);
                ui.close_menu();
            }
            if ui.add_enabled(has_doc, egui::Button::new(tr("Codon Usage Table…"))).clicked() {
                actions.push(Action::OpenCodonDialog);
                ui.close_menu();
            }
            if ui.add_enabled(has_doc, egui::Button::new(tr("Sequence Properties…"))).clicked() {
                actions.push(Action::OpenPropsDialog);
                ui.close_menu();
            }
            if ui.add_enabled(has_doc, egui::Button::new(tr("CRISPR Guide Design…"))).clicked() {
                actions.push(Action::OpenCrisprDialog);
                ui.close_menu();
            }
            if ui.add_enabled(has_doc, egui::Button::new(tr("Protein Properties & Motif Search…"))).clicked() {
                actions.push(Action::OpenProteinToolsDialog);
                ui.close_menu();
            }
            if ui.add_enabled(has_doc, egui::Button::new(tr("Predict RNA Secondary Structure…"))).clicked() {
                actions.push(Action::OpenFoldDialog);
                ui.close_menu();
            }
            if ui.add_enabled(has_doc, egui::Button::new(tr("Molecule Viewer (Fold → 3D Structure)…"))).clicked() {
                if let Some(doc) = self.active_ref() {
                    let st = super::molview::MolViewState::from_sequence(doc.display_name().as_str(), &doc.seq);
                    actions.push(Action::OpenMolView(Box::new(st)));
                    ui.close_menu();
                }
            }
            if ui.add_enabled(has_doc, egui::Button::new(tr("Assemble Contigs (Merge Reads)…"))).clicked() {
                actions.push(Action::OpenAssembleDialog);
                ui.close_menu();
            }
            if ui.button(tr("Reverse Translate (Protein → DNA)…")).clicked() {
                actions.push(Action::OpenRevTransDialog);
                ui.close_menu();
            }
        });
        ui.menu_button(tr("Gels & Features"), |ui| {
            if ui.add_enabled(has_doc, egui::Button::new(tr("Detect Common Features…"))).clicked() {
                actions.push(Action::OpenDetect);
                ui.close_menu();
            }
            if ui.button(tr("Common Feature Database…")).clicked() {
                actions.push(Action::OpenFeatureDbDialog);
                ui.close_menu();
            }
            if ui.add_enabled(has_doc, egui::Button::new(tr("Simulate Agarose Gel…"))).clicked() {
                actions.push(Action::OpenGelDialog);
                ui.close_menu();
            }
            if ui.add_enabled(has_doc, egui::Button::new(tr("Simulate Protein Gel (SDS-PAGE / Native PAGE)…"))).clicked() {
                actions.push(Action::OpenProteinGelDialog);
                ui.close_menu();
            }
        });
        ui.menu_button(tr("Document"), |ui| {
            let circular = self.active_ref().map(|d| d.is_circular()).unwrap_or(false);
            if ui.add_enabled(has_doc && circular, egui::Button::new(tr("Linearize…"))).clicked() {
                actions.push(Action::LinearizeDialog);
                ui.close_menu();
            }
            if ui.add_enabled(has_doc, egui::Button::new(if circular { tr("Change Topology to Linear") } else { tr("Change Topology to Circular") })).clicked() {
                actions.push(Action::ToggleTopology);
                ui.close_menu();
            }
        });
        ui.menu_button(tr("Project & Data"), |ui| {
            if ui.button(tr("Biosamples…")).clicked() {
                actions.push(Action::OpenBiosamplesDialog);
                ui.close_menu();
            }
            if ui.button(tr("SnapGene Sync…")).clicked() {
                actions.push(Action::OpenSnapGeneSyncDialog);
                ui.close_menu();
            }
            if ui.button(tr("Team Web Portal…")).clicked() {
                actions.push(Action::OpenPortalDialog);
                ui.close_menu();
            }
            ui.separator();
            if ui.button(tr("Reagent Library…")).clicked() {
                actions.push(Action::OpenReagentLibraryDialog);
                ui.close_menu();
            }
            if ui.button(tr("Online Tools (BLAST, SWISS-MODEL, Downloads)…")).clicked() {
                actions.push(Action::OpenOnlineDialog);
                ui.close_menu();
            }
        });
    }

    fn help_menu(&mut self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        if ui.button(tr("Check for Updates…")).clicked() {
            actions.push(Action::OpenUpgradeDialog);
            ui.close_menu();
        }
        ui.separator();
        if ui.button(tr("Take the Quick Tour")).clicked() {
            actions.push(Action::StartTour);
            ui.close_menu();
        }
        if ui.button(tr("Keyboard Shortcuts")).clicked() {
            actions.push(Action::ShortcutsDialog);
            ui.close_menu();
        }
        if ui.button(tr("About GeneCraft")).clicked() {
            actions.push(Action::AboutDialog);
            ui.close_menu();
        }
    }

    // -----------------------------------------------------------------
    // Project browser (left side panel)
    // -----------------------------------------------------------------

    fn project_panel(&mut self, ctx: &egui::Context, actions: &mut Vec<Action>) {
        egui::SidePanel::left("project_panel")
            .resizable(true)
            .default_width(240.0)
            .width_range(200.0..=380.0)
            .frame(egui::Frame::NONE.fill(theme::BG_PANEL()).inner_margin(egui::Margin::same(0)))
            .show(ctx, |ui| {
                let full = ui.max_rect();
                self.tour_rects.project = full;
                ui.painter().line_segment([full.right_top(), full.right_bottom()], Stroke::new(1.0, theme::BORDER()));
                egui::Frame::NONE.inner_margin(theme::margin(12, 10, 12, 8)).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        theme::section_title(ui, tr("Project"));
                        theme::right_row(ui, |ui| {
                            if ui.add(egui::Button::new(egui::RichText::new(tr("Workspace")).size(11.0).color(theme::ACCENT_DARK())).frame(false)).on_hover_text(tr("Open or hide the experiment workspace: projects, metadata, results, review, presets")).clicked() {
                                actions.push(Action::OpenWorkspace);
                            }
                        });
                    });
                    ui.add_space(2.0);
                    ui.add(
                        egui::TextEdit::singleline(&mut self.sidebar_filter)
                            .hint_text(egui::RichText::new(tr("Search and Filter Files")).color(theme::TEXT_FAINT()))
                            .desired_width(f32::INFINITY)
                            .font(FontId::proportional(12.0))
                            .margin(egui::Margin::symmetric(8, 5)),
                    );
                });
                theme::hline(ui, theme::BORDER_SOFT());
                let filter = self.sidebar_filter.trim().to_lowercase();
                let active_idx = if self.docs.is_empty() { None } else { Some(self.active.min(self.docs.len() - 1)) };
                let list_h = (ui.available_height() - 46.0).max(60.0);
                egui::ScrollArea::vertical()
                    .id_salt("project_tree")
                    .auto_shrink([false, false])
                    .max_height(list_h)
                    .show(ui, |ui| {
                        egui::Frame::NONE.inner_margin(theme::margin(8, 8, 8, 8)).show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                ui.add_space(4.0);
                                ui.label(egui::RichText::new("▾").size(10.0).color(theme::TEXT_MUTED()));
                                ui.label(egui::RichText::new(tr("Documents")).font(theme::bold(12.0)).color(theme::TEXT()));
                            });
                            ui.add_space(2.0);
                            if self.docs.is_empty() {
                                ui.add(
                                    egui::Label::new(
                                        egui::RichText::new(tr("No documents are open. Open a file, browse the Biosamples collection or sync a SnapGene folder."))
                                            .size(11.5)
                                            .color(theme::TEXT_FAINT()),
                                    )
                                    .wrap(),
                                );
                            }
                            for (i, d) in self.docs.iter().enumerate() {
                                let name = d.display_name();
                                if !filter.is_empty() && !name.to_lowercase().contains(&filter) {
                                    continue;
                                }
                                let row = file_row(ui, &name, active_idx == Some(i));
                                if row.clicked() {
                                    actions.push(Action::SetActive(d.doc_id));
                                }
                                row.context_menu(|ui| {
                                    ui.set_min_width(210.0);
                                    theme::menu_header(ui, &name);
                                    ui.separator();
                                    if theme::menu_item(ui, tr("Copy File Name")) {
                                        actions.push(Action::CopyText { text: name.clone(), label: "file name".into() });
                                    }
                                    if theme::menu_item(ui, tr("Close")) {
                                        actions.push(Action::CloseDoc(d.doc_id));
                                    }
                                });
                            }
                        });
                    });
                theme::hline(ui, theme::BORDER_SOFT());
                egui::Frame::NONE.inner_margin(theme::margin(10, 7, 10, 8)).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        if theme::soft_button(ui, tr("Open File…")).clicked() {
                            actions.push(Action::OpenFileDialog);
                        }
                        if theme::soft_button(ui, tr("New File…")).clicked() {
                            actions.push(Action::NewDocDialog);
                        }
                    });
                });
            });
    }

    // -----------------------------------------------------------------
    // Document tabs + toolbar (top panel)
    // -----------------------------------------------------------------

    fn doc_header(&mut self, ctx: &egui::Context, actions: &mut Vec<Action>) {
        egui::TopBottomPanel::top("doc_header").frame(egui::Frame::NONE.fill(theme::BG_TABS())).show(ctx, |ui| {
            self.tour_rects.header = ui.max_rect();
            // ---- document tab strip ----
            egui::Frame::NONE.fill(theme::BG_TABS()).inner_margin(theme::margin(8, 6, 8, 0)).show(ui, |ui| {
                egui::ScrollArea::horizontal()
                    .id_salt("doc_tabs_scroll")
                    .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 4.0;
                            let mut close_req: Option<u64> = None;
                            for (i, doc) in self.docs.iter().enumerate() {
                                let active = i == self.active;
                                let bg = if active { theme::CANVAS_BG() } else { theme::lit(0xd6, 0xde, 0xe7) };
                                let fr = egui::Frame::NONE
                                    .fill(bg)
                                    .corner_radius(egui::CornerRadius { nw: 7, ne: 7, sw: 0, se: 0 })
                                    .inner_margin(theme::margin(11, 6, 6, 6));
                                let mut close_rect: Option<Rect> = None;
                                let resp = fr.show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing.x = 5.0;
                                        let name = doc.display_name();
                                        let txt = egui::RichText::new(name)
                                            .font(if active { theme::bold(12.0) } else { FontId::proportional(12.0) })
                                            .color(if active { theme::TEXT() } else { theme::TEXT_MUTED() });
                                        ui.add(egui::Label::new(txt));
                                        if doc.modified {
                                            ui.label(egui::RichText::new("●").size(7.0).color(theme::AMBER()));
                                        }
                                        // Drawn as a normal button, but clicks are routed through the tab's own
                                        // click response below (see the comment there).
                                        let close = ui.add(
                                            egui::Button::new(egui::RichText::new("×").size(13.0).color(theme::TEXT_MUTED()))
                                                .fill(Color32::TRANSPARENT)
                                                .stroke(Stroke::NONE)
                                                .corner_radius(4)
                                                .min_size(Vec2::splat(16.0)),
                                        );
                                        close_rect = Some(close.rect);
                                    });
                                });
                                // One click target for the whole tab. `Response::context_menu` turns its
                                // response into a click widget that is registered after the tab's children,
                                // so a button inside the tab would never receive a click; instead we test the
                                // pointer against the close-button rect ourselves.
                                let tab = resp.response.interact(Sense::click());
                                let ptr = ui.input(|i| i.pointer.interact_pos());
                                let over_close = tab.hovered() && ptr.zip(close_rect).map(|(p, r)| r.expand(2.0).contains(p)).unwrap_or(false);
                                if tab.hovered() {
                                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                                }
                                if over_close {
                                    if let Some(r) = close_rect {
                                        ui.painter().rect_filled(r.expand(1.0), 4.0, theme::lit_a(0x3d, 0x4a, 0x5c, 28));
                                    }
                                    let _ = tab.clone().on_hover_text("Close document");
                                }
                                if active {
                                    let r = resp.response.rect;
                                    ui.painter().rect_filled(Rect::from_min_size(r.min, Vec2::new(r.width(), 2.5)), 0.0, theme::ACCENT());
                                }
                                let tab_id = doc.doc_id;
                                let tab_title = doc.display_name();
                                let tab_file = doc.filename.clone();
                                let n_docs = self.docs.len();
                                if tab.clicked() {
                                    let on_close = ptr.zip(close_rect).map(|(p, r)| r.expand(2.0).contains(p)).unwrap_or(false);
                                    if on_close {
                                        close_req = Some(tab_id);
                                    } else if !active {
                                        actions.push(Action::SetActive(tab_id));
                                    }
                                }
                                tab.context_menu(|ui| {
                                    ui.set_min_width(212.0);
                                    theme::menu_header(ui, &tab_title);
                                    ui.separator();
                                    if !active && theme::menu_item(ui, tr("Activate")) {
                                        actions.push(Action::SetActive(tab_id));
                                    }
                                    if theme::menu_item(ui, tr("Save")) {
                                        actions.push(Action::SetActive(tab_id));
                                        actions.push(Action::SaveDoc);
                                    }
                                    if theme::menu_item(ui, tr("Save As…")) {
                                        actions.push(Action::SetActive(tab_id));
                                        actions.push(Action::SaveDocAs);
                                    }
                                    if theme::menu_item(ui, tr("Export GenBank…")) {
                                        actions.push(Action::SetActive(tab_id));
                                        actions.push(Action::ExportGenBank);
                                    }
                                    if theme::menu_item(ui, tr("Export FASTA…")) {
                                        actions.push(Action::SetActive(tab_id));
                                        actions.push(Action::ExportFasta);
                                    }
                                    ui.separator();
                                    if theme::menu_item(ui, tr("Copy File Name")) {
                                        actions.push(Action::CopyText { text: tab_file.clone(), label: "file name".into() });
                                    }
                                    ui.separator();
                                    if theme::menu_item(ui, tr("Close")) {
                                        actions.push(Action::CloseDoc(tab_id));
                                    }
                                    if theme::menu_item_enabled(ui, tr("Close Other Documents"), n_docs > 1) {
                                        actions.push(Action::CloseOtherDocs(tab_id));
                                    }
                                    if theme::menu_item_enabled(ui, tr("Close All Documents"), n_docs > 1) {
                                        actions.push(Action::CloseAllDocs);
                                    }
                                });
                            }
                            if let Some(id) = close_req {
                                actions.push(Action::CloseDoc(id));
                            }
                            let plus = ui.add(
                                egui::Button::new(egui::RichText::new("+").size(15.0).color(theme::TEXT_MUTED()))
                                    .fill(Color32::TRANSPARENT)
                                    .stroke(Stroke::NONE)
                                    .corner_radius(6)
                                    .min_size(Vec2::splat(24.0)),
                            );
                            if plus.on_hover_text("New DNA or RNA file").clicked() {
                                actions.push(Action::NewDocDialog);
                            }
                        });
                    });
            });
            // ---- toolbar ----
            egui::Frame::NONE.fill(theme::BG_TOOLBAR()).inner_margin(egui::Margin::symmetric(8, 3)).show(ui, |ui| {
                ui.horizontal(|ui| {
                    // Narrow windows: icon-only toolbar buttons and a shorter find box, so the
                    // right-aligned actions never collide with the find field.
                    let compact = ui.available_width() < 940.0;
                    let has_doc = !self.docs.is_empty();
                    let (undo_ok, redo_ok, sel_ok) = match self.active_ref() {
                        Some(d) => (
                            !d.undo_stack.is_empty(),
                            !d.redo_stack.is_empty(),
                            d.selection.map(|(s, e)| e > s).unwrap_or(false),
                        ),
                        None => (false, false, false),
                    };
                    if toolbar_button(ui, super::icons::Icon::New, tr("New"), true, compact).on_hover_text(tr("New DNA or RNA file (Ctrl+N)")).clicked() {
                        actions.push(Action::NewDocDialog);
                    }
                    if toolbar_button(ui, super::icons::Icon::Open, tr("Open"), true, compact).on_hover_text(tr("Open a sequence file (Ctrl+O)")).clicked() {
                        actions.push(Action::OpenFileDialog);
                    }
                    if toolbar_button(ui, super::icons::Icon::Save, tr("Save"), has_doc, compact).on_hover_text(tr("Save (Ctrl+S)")).clicked() {
                        actions.push(Action::SaveDoc);
                    }
                    tool_sep(ui);
                    if toolbar_button(ui, super::icons::Icon::Undo, tr("Undo"), undo_ok, compact).on_hover_text(tr("Undo (Ctrl+Z)")).clicked() {
                        actions.push(Action::Undo);
                    }
                    if toolbar_button(ui, super::icons::Icon::Redo, tr("Redo"), redo_ok, compact).on_hover_text(tr("Redo (Ctrl+Y)")).clicked() {
                        actions.push(Action::Redo);
                    }
                    tool_sep(ui);
                    if toolbar_button(ui, super::icons::Icon::Copy, tr("Copy"), sel_ok, compact).on_hover_text(tr("Copy selected bases (Ctrl+C)")).clicked() {
                        actions.push(Action::CopySelection);
                    }
                    if toolbar_button(ui, super::icons::Icon::Paste, tr("Paste"), has_doc, compact).on_hover_text(tr("Paste bases at the selection or end (Ctrl+V)")).clicked() {
                        actions.push(Action::PasteClipboard);
                    }
                    tool_sep(ui);
                    if toolbar_button(ui, super::icons::Icon::Align, tr("Align"), has_doc, compact)
                        .on_hover_text("Align two or more open sequences (pairwise or multiple)")
                        .clicked()
                    {
                        actions.push(Action::OpenAlignDialog);
                    }
                    tool_sep(ui);
                    // find box
                    ui.add_space(4.0);
                    let find_id = egui::Id::new("find_edit");
                    if self.focus_find {
                        ui.memory_mut(|m| m.request_focus(find_id));
                        self.focus_find = false;
                    }
                    let find_resp = ui.add(
                        egui::TextEdit::singleline(&mut self.find_buf)
                            .id(find_id)
                            .hint_text(egui::RichText::new(if compact { "Find DNA…" } else { "Find DNA, e.g. GAATTC or GGWCC" }).color(theme::TEXT_FAINT()))
                            .desired_width(if compact { 112.0 } else { 196.0 })
                            .font(FontId::proportional(12.5))
                            .margin(egui::Margin::symmetric(7, 4)),
                    );
                    let enter = find_resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    if find_resp.changed() {
                        actions.push(Action::Find(self.find_buf.clone()));
                    } else if enter {
                        actions.push(Action::FindNext(1));
                    }
                    if ui.add(egui::Button::new(egui::RichText::new("Find ▸").size(11.5)).corner_radius(5).min_size(Vec2::new(52.0, 24.0))).clicked() {
                        actions.push(Action::FindNext(1));
                    }
                    // right-aligned quick actions
                    theme::right_row(ui, |ui| {
                        if theme::soft_button(ui, tr("About")).clicked() {
                            actions.push(Action::AboutDialog);
                        }
                        let (appearance_icon, appearance_tip) = match self.theme_mode {
                            theme::ThemeMode::System => (super::icons::Icon::ThemeSystem, "Appearance: follow system (click for Dark)"),
                            theme::ThemeMode::Light => (super::icons::Icon::ThemeLight, "Appearance: Light (click for System)"),
                            theme::ThemeMode::Dark => (super::icons::Icon::ThemeDark, "Appearance: Dark (click for Light)"),
                        };
                        if icon_toggle_button(ui, appearance_icon, appearance_tip).clicked() {
                            self.theme_mode = match self.theme_mode {
                                theme::ThemeMode::System => theme::ThemeMode::Dark,
                                theme::ThemeMode::Dark => theme::ThemeMode::Light,
                                theme::ThemeMode::Light => theme::ThemeMode::System,
                            };
                        }
                        // In a narrow window the Tools and Cloning menus are left out of the toolbar;
                        // every entry is still reachable from the Actions menu in the menu bar.
                        if !compact {
                        ui.menu_button(tr("Tools"), |ui| {
                            let en = !self.docs.is_empty();
                            if ui.add_enabled(en, egui::Button::new(tr("Detect Common Features…"))).clicked() {
                                actions.push(Action::OpenDetect);
                                ui.close_menu();
                            }
                            if ui.button(tr("Common Feature Database…")).clicked() {
                                actions.push(Action::OpenFeatureDbDialog);
                                ui.close_menu();
                            }
                            if ui.add_enabled(en, egui::Button::new(tr("Simulate Agarose Gel…"))).clicked() {
                                actions.push(Action::OpenGelDialog);
                                ui.close_menu();
                            }
                            if ui.add_enabled(en, egui::Button::new(tr("Sequence Properties…"))).clicked() {
                                actions.push(Action::OpenPropsDialog);
                                ui.close_menu();
                            }
                            if ui.button(tr("Reaction Setup (PCR Master Mix, Ligation, Agarose Gel)…")).clicked() {
                                actions.push(Action::OpenRecipeDialog);
                                ui.close_menu();
                            }
                            if ui.button(tr("Hybridization Calculator…")).clicked() {
                                actions.push(Action::OpenProbeDialog);
                                ui.close_menu();
                            }
                            if ui.button(tr("Oligo Calculator…")).clicked() {
                                actions.push(Action::OpenOligoDialog);
                                ui.close_menu();
                            }
                            if ui.button(tr("Media & Antibiotics…")).clicked() {
                                actions.push(Action::OpenMediaDialog);
                                ui.close_menu();
                            }
                            if ui.add_enabled(en, egui::Button::new(tr("CRISPR Guide Design…"))).clicked() {
                                actions.push(Action::OpenCrisprDialog);
                                ui.close_menu();
                            }
                            if ui.button(tr("Online Tools (BLAST, SWISS-MODEL, Downloads)…")).clicked() {
                                actions.push(Action::OpenOnlineDialog);
                                ui.close_menu();
                            }
                            ui.separator();
                            if ui.add_enabled(en, egui::Button::new(tr("Linearize…"))).clicked() {
                                actions.push(Action::LinearizeDialog);
                                ui.close_menu();
                            }
                            if ui.add_enabled(en, egui::Button::new(tr("Change Topology (Circular ↔ Linear)"))).clicked() {
                                actions.push(Action::ToggleTopology);
                                ui.close_menu();
                            }
                            ui.separator();
                            if ui.button(tr("Keyboard Shortcuts")).clicked() {
                                actions.push(Action::ShortcutsDialog);
                                ui.close_menu();
                            }
                        });
                        ui.menu_button(tr("Cloning"), |ui| {
                            let en = !self.docs.is_empty();
                            if ui.add_enabled(en, egui::Button::new(tr("Restriction Cloning: Insert Fragment…"))).clicked() {
                                actions.push(Action::OpenCloningDialog);
                                ui.close_menu();
                            }
                            if ui.add_enabled(en, egui::Button::new(tr("PCR…"))).clicked() {
                                actions.push(Action::OpenPcrDialog);
                                ui.close_menu();
                            }
                            if ui.add_enabled(en, egui::Button::new(tr("Golden Gate Assembly…"))).clicked() {
                                actions.push(Action::OpenGgDialog);
                                ui.close_menu();
                            }
                            if ui.add_enabled(en, egui::Button::new(tr("Gibson Assembly (Homology Cloning)…"))).clicked() {
                                actions.push(Action::OpenGibsonDialog);
                                ui.close_menu();
                            }
                            if ui.add_enabled(en, egui::Button::new(tr("Gateway Cloning (BP / LR Recombination)…"))).clicked() {
                                actions.push(Action::OpenGatewayDialog);
                                ui.close_menu();
                            }
                        });
                        }
                        ui.add_space(4.0);
                        if let Some(doc) = self.active_ref() {
                            // Show the document title only when it fits beside the other actions
                            // (narrow windows drop it instead of letting it overlap the find box).
                            let title = format!("{}  ·  {} bp", doc.display_name(), sequtil::fmt_int(doc.len()));
                            let est_w = title.chars().count() as f32 * 6.8 + 18.0;
                            if !compact && ui.available_width() >= est_w {
                                ui.label(egui::RichText::new(title).size(11.5).color(theme::TEXT_MUTED()));
                            }
                        }
                    });
                });
            });
            theme::hline(ui, theme::BORDER());
        });
    }

    // -----------------------------------------------------------------
    // Bottom view-tab bar
    // -----------------------------------------------------------------

    fn view_tab_bar(&mut self, ctx: &egui::Context, actions: &mut Vec<Action>) {
        egui::TopBottomPanel::bottom("view_tabs")
            .frame(egui::Frame::NONE.fill(theme::BG_PANEL()))
            .show(ctx, |ui| {
                self.tour_rects.tabs = ui.max_rect();
                theme::hline(ui, theme::BORDER());
                egui::Frame::NONE.inner_margin(egui::Margin::symmetric(10, 4)).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let cur_tab = self.active_ref().map(|d| d.view_tab);
                        let has_gel = self.active_ref().map(|d| d.gel.is_some()).unwrap_or(false);
                        let has_trace = self.active_ref().map(|d| d.trace.is_some()).unwrap_or(false);
                        if cur_tab.is_some() {
                            let mut tabs: Vec<ViewTab> = vec![
                                ViewTab::Map,
                                ViewTab::Sequence,
                                ViewTab::Enzymes,
                                ViewTab::Features,
                                ViewTab::Primers,
                                ViewTab::History,
                            ];
                            if has_gel || cur_tab == Some(ViewTab::Gel) {
                                tabs.push(ViewTab::Gel);
                            }
                            if has_trace || cur_tab == Some(ViewTab::Trace) {
                                tabs.push(ViewTab::Trace);
                            }
                            for t in tabs {
                                let sel = cur_tab == Some(t);
                                let clicked = if t == ViewTab::Trace {
                                    view_tab_button_icon(ui, super::icons::Icon::Trace, t.label(), sel).clicked()
                                } else {
                                    view_tab_button(ui, t.label(), sel).clicked()
                                };
                                if clicked {
                                    actions.push(Action::SetTab(t));
                                }
                            }
                        }
                        theme::right_row(ui, |ui| {
                            ui.checkbox(&mut self.show_desc_panel, egui::RichText::new(tr("Description Panel")).size(11.5).color(theme::TEXT_MUTED()));
                        });
                    });
                });
            });
    }

    // -----------------------------------------------------------------
    // Status bar
    // -----------------------------------------------------------------

    fn status_bar(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::bottom("status_bar")
            .frame(egui::Frame::NONE.fill(theme::lit(0xf1, 0xf4, 0xf8)))
            .show(ctx, |ui| {
                theme::hline(ui, theme::BORDER_SOFT());
                egui::Frame::NONE.inner_margin(egui::Margin::symmetric(12, 4)).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let dot_col = match self.status_kind {
                            1 => theme::GREEN(),
                            2 => theme::RED(),
                            _ => theme::ACCENT(),
                        };
                        let (r, _) = ui.allocate_exact_size(Vec2::splat(8.0), Sense::hover());
                        ui.painter().circle_filled(r.center(), 3.0, dot_col);
                        let has_error = self.status_kind == 2 && !self.status.is_empty();
                        let label = egui::Label::new(egui::RichText::new(&self.status).size(11.5).color(theme::TEXT_MUTED()))
                            .truncate()
                            .sense(if has_error { Sense::click() } else { Sense::hover() });
                        let resp = ui.add(label);
                        if has_error {
                            // A failure message is often longer than the status line: clicking it expands
                            // the whole text below, with a button that copies it.
                            if resp.on_hover_text(tr("Click to show the full message")).clicked() {
                                self.status_expanded = !self.status_expanded;
                            }
                            ui.label(egui::RichText::new(if self.status_expanded { "▾" } else { "▸" }).size(10.0).color(theme::TEXT_MUTED()));
                        }
                        theme::right_row(ui, |ui| {
                            if let Some(doc) = self.active_ref() {
                                let info = format!(
                                    "{} bp  ·  {}  ·  {}  ·  GC {:.1}%{}",
                                    sequtil::fmt_int(doc.len()),
                                    if doc.is_circular() { "Circular" } else { "Linear" },
                                    if doc.is_ss() { "Single-stranded" } else { "Double-stranded" },
                                    doc.gc_percent(),
                                    if doc.modified { "  ·  Modified" } else { "" }
                                );
                                ui.label(egui::RichText::new(info).size(11.5).color(theme::TEXT_MUTED()));
                                if let Some((s, e)) = doc.selection {
                                    let len = doc.len();
                                    let (s, e) = (s.min(len), e.min(len));
                                    if e > s {
                                        let sub = &doc.seq[s..e];
                                        let tm = if sub.len() <= 60 {
                                            format!("  ·  Tm {:.1}°C", sequtil::tm_default(sub))
                                        } else {
                                            String::new()
                                        };
                                        ui.label(
                                            egui::RichText::new(format!("Selected {} bp ({:.0}% GC{})", e - s, sequtil::gc_content(sub), tm))
                                                .font(theme::bold(11.5))
                                                .color(theme::ACCENT_DARK()),
                                        );
                                    }
                                }
                            }
                        });
                    });
                    if self.status_kind == 2 && self.status_expanded && !self.status.is_empty() {
                        ui.add_space(2.0);
                        ui.add(egui::Label::new(egui::RichText::new(&self.status).size(11.5).color(theme::TEXT_MUTED())).wrap());
                        let copy = egui::Button::new(egui::RichText::new(tr("Copy message")).size(11.0)).frame(false);
                        if ui.add(copy).on_hover_text(tr("Copy the whole status message to the clipboard")).clicked() {
                            ui.ctx().copy_text(self.status.clone());
                        }
                    }
                });
            });
    }

    // -----------------------------------------------------------------
    // Description panel (right side panel)
    // -----------------------------------------------------------------

    fn description_panel(&mut self, ctx: &egui::Context, actions: &mut Vec<Action>) {
        egui::SidePanel::right("description_panel")
            .resizable(true)
            .default_width(276.0)
            .width_range(220.0..=440.0)
            .frame(egui::Frame::NONE.fill(theme::BG_PANEL()).inner_margin(egui::Margin::same(0)))
            .show(ctx, |ui| {
                let full = ui.max_rect();
                self.tour_rects.desc = full;
                ui.painter().line_segment([full.left_top(), full.left_bottom()], Stroke::new(1.0, theme::BORDER()));
                let ai = self.active.min(self.docs.len().saturating_sub(1));
                let Some(doc) = self.docs.get(ai) else { return };
                egui::Frame::NONE.inner_margin(theme::margin(14, 10, 10, 6)).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        theme::section_title(ui, tr("Description Panel"));
                        theme::right_row(ui, |ui| {
                            if ui.add(egui::Button::new(egui::RichText::new("×").size(13.0).color(theme::TEXT_MUTED())).frame(false)).on_hover_text("Hide panel").clicked() {
                                actions.push(Action::Status(String::new()));
                                self.show_desc_panel = false;
                            }
                        });
                    });
                });
                theme::hline(ui, theme::BORDER_SOFT());
                let avail = (ui.available_height() - 4.0).max(80.0);
                egui::ScrollArea::vertical().id_salt("desc_panel_scroll").auto_shrink([false, false]).max_height(avail).show(ui, |ui| {
                    egui::Frame::NONE.inner_margin(theme::margin(14, 10, 12, 12)).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(egui::RichText::new(doc.display_name()).font(theme::bold(15.0)).color(theme::TEXT()));
                        ui.add_space(3.0);
                        ui.horizontal_wrapped(|ui| {
                            let dtype = if doc.notes.dna_type.trim().is_empty() { "DNA" } else { doc.notes.dna_type.trim() };
                            theme::badge(ui, dtype, theme::ACCENT_SOFT(), theme::ACCENT_DARK());
                            theme::badge(ui, if doc.is_circular() { "Circular" } else { "Linear" }, theme::lit(0xea, 0xef, 0xf5), theme::lit(0x3d, 0x4a, 0x5c));
                            theme::badge(ui, if doc.is_ss() { "Single-stranded" } else { "Double-stranded" }, theme::lit(0xea, 0xef, 0xf5), theme::lit(0x3d, 0x4a, 0x5c));
                        });
                        ui.add_space(4.0);
                        ui.label(
                            egui::RichText::new(format!("{} bp  ·  GC {:.1}%  ·  {} feature(s)  ·  {} primer(s)", sequtil::fmt_int(doc.len()), doc.gc_percent(), doc.features.len(), doc.primers.len()))
                                .size(11.5)
                                .color(theme::TEXT_MUTED()),
                        );
                        ui.add_space(8.0);
                        // description text
                        let desc = doc.notes.description.trim();
                        if desc.is_empty() {
                            ui.label(egui::RichText::new("No description for this file.").size(12.0).color(theme::TEXT_FAINT()));
                        } else {
                            let shown = if desc.chars().count() > 240 { format!("{}…", desc.chars().take(240).collect::<String>()) } else { desc.to_string() };
                            ui.add(egui::Label::new(egui::RichText::new(shown).size(12.0).color(theme::TEXT())).wrap());
                        }
                        ui.add_space(10.0);
                        // selected feature details or feature list
                        if let Some(fid) = doc.selected_feature {
                            if let Some(f) = doc.feature(fid) {
                                let (s, e) = f.span();
                                let len = doc.len();
                                let end_disp = if e > len { e - len } else { e };
                                egui::Frame::NONE.fill(theme::ACCENT_SOFT2()).stroke(Stroke::new(1.0, theme::lit(0xbf, 0xd6, 0xf5))).corner_radius(7).inner_margin(egui::Margin::symmetric(10, 8)).show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    ui.horizontal(|ui| {
                                        let (r, _) = ui.allocate_exact_size(Vec2::splat(11.0), Sense::hover());
                                        ui.painter().rect_filled(r, 3.0, model_color(&f.color()));
                                        ui.label(egui::RichText::new(&f.name).font(theme::bold(12.5)).color(theme::TEXT()));
                                        theme::right_row(ui, |ui| {
                                            if ui.add(egui::Button::new(egui::RichText::new(tr("Edit")).size(11.0)).corner_radius(4)).clicked() {
                                                actions.push(Action::EditFeature(Some(fid)));
                                            }
                                        });
                                    });
                                    ui.label(egui::RichText::new(format!("{}  ·  {}–{}  ·  {}  ·  {} bp", f.ftype, s + 1, end_disp, f.direction_label(), f.total_len())).size(11.0).color(theme::TEXT_MUTED()));
                                    if !f.product().is_empty() {
                                        ui.label(egui::RichText::new(f.product()).size(11.5).color(theme::TEXT()));
                                    }
                                    if !f.note().is_empty() {
                                        let n = f.note();
                                        let shown = if n.chars().count() > 220 { format!("{}…", n.chars().take(220).collect::<String>()) } else { n };
                                        ui.add(egui::Label::new(egui::RichText::new(shown).size(11.5).color(theme::TEXT_MUTED())).wrap());
                                    }
                                    if let Some(tr) = f.translation() {
                                        let shown: String = tr.chars().take(90).collect();
                                        ui.label(egui::RichText::new(format!("{}{}", shown, if tr.chars().count() > 90 { "…" } else { "" })).font(theme::mono(10.0)).color(theme::TEXT_MUTED()));
                                    }
                                    for w in genecraft::mutations::cds_warnings(f, &doc.seq, doc.len()) {
                                        ui.add(egui::Label::new(egui::RichText::new(w).size(11.0).color(theme::AMBER())).wrap());
                                    }
                                    if let Some(v) = f.transl_table() {
                                        ui.add(egui::Label::new(egui::RichText::new(tf("transl_table={} is recorded but not applied — translations use the standard genetic code (table 1)", &[v])).size(11.0).color(theme::TEXT_MUTED())).wrap());
                                    }
                                    if let Some(m) = doc.feature_mutations(f) {
                                        ui.add(egui::Label::new(egui::RichText::new(format!("Mutations: {}", m.summary())).size(11.5).color(theme::RED())).wrap());
                                    }
                                });
                                ui.add_space(8.0);
                            }
                        }
                        // Features list
                        theme::section_title(ui, &format!("{} ({})", tr("Features"), doc.features.len()));
                        ui.add_space(2.0);
                        if doc.features.is_empty() {
                            ui.label(egui::RichText::new("No features annotated.").size(11.5).color(theme::TEXT_FAINT()));
                        }
                        for f in doc.features.iter().take(14) {
                            let (s, e) = f.span();
                            let end_disp = if e > doc.len() { e - doc.len() } else { e };
                            ui.horizontal(|ui| {
                                let (r, _) = ui.allocate_exact_size(Vec2::new(10.0, 10.0), Sense::hover());
                                ui.painter().rect_filled(r, 2.0, model_color(&f.color()));
                                // The coordinate range gets its width reserved first; the (often long)
                                // feature name takes what is left and is cut with an ellipsis instead
                                // of running under the numbers.
                                let range = format!("{}–{}", s + 1, end_disp);
                                let range_w = ui.fonts(|f| f.layout_no_wrap(range.clone(), FontId::monospace(10.0), theme::TEXT_FAINT()).size().x);
                                let gap = ui.spacing().item_spacing.x;
                                let name_w = (ui.available_width() - range_w - gap).max(24.0);
                                ui.allocate_ui_with_layout(Vec2::new(name_w, ui.spacing().interact_size.y), Layout::left_to_right(Align::Center), |ui| {
                                    ui.add(
                                        egui::Label::new(egui::RichText::new(&f.name).font(theme::bold(11.5)).color(if Some(f.id) == doc.selected_feature { theme::ACCENT_DARK() } else { theme::TEXT() }))
                                            .truncate(),
                                    );
                                });
                                theme::right_row(ui, |ui| {
                                    ui.add(egui::Label::new(egui::RichText::new(range).monospace().size(10.0).color(theme::TEXT_FAINT())).halign(Align::LEFT));
                                });
                            });
                        }
                        if doc.features.len() > 14 {
                            ui.label(egui::RichText::new(format!("… and {} more", doc.features.len() - 14)).size(11.0).color(theme::TEXT_FAINT()));
                        }
                        ui.add_space(10.0);
                        // Primers list
                        theme::section_title(ui, &format!("{} ({})", tr("Primers"), doc.primers.len()));
                        ui.add_space(2.0);
                        if doc.primers.is_empty() {
                            ui.label(egui::RichText::new(tr("No primers.")).size(11.5).color(theme::TEXT_FAINT()));
                        }
                        for p in doc.primers.iter().take(10) {
                            ui.horizontal(|ui| {
                                let (r, _) = ui.allocate_exact_size(Vec2::new(10.0, 10.0), Sense::hover());
                                ui.painter().circle_filled(r.center(), 4.0, if p.bindings.is_empty() { theme::TEXT_FAINT() } else { theme::PURPLE() });
                                let meta = format!("{} nt · {:.1}°C", p.len(), p.tm());
                                let meta_w = ui.fonts(|f| f.layout_no_wrap(meta.clone(), FontId::proportional(10.0), theme::TEXT_FAINT()).size().x);
                                let gap = ui.spacing().item_spacing.x;
                                let name_w = (ui.available_width() - meta_w - gap).max(24.0);
                                ui.allocate_ui_with_layout(Vec2::new(name_w, ui.spacing().interact_size.y), Layout::left_to_right(Align::Center), |ui| {
                                    ui.add(
                                        egui::Label::new(egui::RichText::new(&p.name).font(theme::bold(11.5)).color(if Some(p.id) == doc.selected_primer { theme::ACCENT_DARK() } else { theme::TEXT() }))
                                            .truncate(),
                                    );
                                });
                                theme::right_row(ui, |ui| {
                                    ui.add(egui::Label::new(egui::RichText::new(meta).size(10.0).color(theme::TEXT_FAINT())).halign(Align::LEFT));
                                });
                            });
                        }
                        ui.add_space(10.0);
                        theme::section_title(ui, tr("History"));
                        ui.add_space(2.0);
                        if let Some(last) = doc.history.last() {
                            ui.label(egui::RichText::new(&last.title).font(theme::bold(11.5)).color(theme::TEXT()));
                            if !last.details.is_empty() {
                                ui.add(egui::Label::new(egui::RichText::new(&last.details).size(11.0).color(theme::TEXT_MUTED())).wrap());
                            }
                            ui.label(egui::RichText::new(format!("{} step(s) recorded  ·  {}", doc.history.len(), last.time)).size(10.5).color(theme::TEXT_FAINT()));
                        } else {
                            ui.label(egui::RichText::new("No history yet.").size(11.5).color(theme::TEXT_FAINT()));
                        }
                        if !doc.notes.created.is_empty() || !doc.notes.modified.is_empty() {
                            ui.add_space(8.0);
                            if !doc.notes.created.is_empty() {
                                ui.label(egui::RichText::new(format!("Created: {}", doc.notes.created)).size(10.5).color(theme::TEXT_FAINT()));
                            }
                            if !doc.notes.modified.is_empty() {
                                ui.label(egui::RichText::new(format!("Modified: {}", doc.notes.modified)).size(10.5).color(theme::TEXT_FAINT()));
                            }
                        }
                    });
                });
            });
    }

    // -----------------------------------------------------------------
    // Central view
    // -----------------------------------------------------------------

    fn central(&mut self, ctx: &egui::Context, actions: &mut Vec<Action>) {
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(theme::CANVAS_BG()))
            .show(ctx, |ui| {
                self.tour_rects.center = ui.max_rect();
                if self.docs.is_empty() {
                    welcome_screen(ui, actions);
                    return;
                }
                let ai = self.active.min(self.docs.len() - 1);
                let key = {
                    let d = &self.docs[ai];
                    (d.doc_id, d.seq.len(), d.is_circular(), seq_checksum(&d.seq))
                };
                let stale = self.enzyme_cache.as_ref().map(|c| c.key != key).unwrap_or(true);
                if stale {
                    let d = &self.docs[ai];
                    self.enzyme_cache = Some(EnzymeCache {
                        key,
                        rows: enzymes::analyze_all(&d.seq, d.is_circular()),
                    });
                }
                let cache = self.enzyme_cache.take().unwrap();
                let rows: &[EnzymeRow] = &cache.rows;
                let doc = &mut self.docs[ai];
                tables::normalize_tab(doc);
                match doc.view_tab {
                    ViewTab::Map => super::map_view::show(ui, doc, rows, actions),
                    ViewTab::Sequence => super::seq_view::show(ui, doc, rows, actions),
                    ViewTab::Enzymes => tables::enzymes_view(ui, doc, rows, actions, &mut self.table_state),
                    ViewTab::Features => tables::features_view(ui, doc, actions, &mut self.table_state),
                    ViewTab::Primers => tables::primers_view(ui, doc, actions, &mut self.table_state, &mut self.status),
                    ViewTab::History => tables::history_view(ui, doc),
                    ViewTab::Gel => tables::gel_view(ui, doc, actions),
                    ViewTab::Trace => super::trace_view::show(ui, doc, actions),
                }
                self.enzyme_cache = Some(cache);
            });
    }

    // -----------------------------------------------------------------
    // Dialogs
    // -----------------------------------------------------------------

    fn dialogs(&mut self, ctx: &egui::Context, actions: &mut Vec<Action>) {
        if matches!(self.dialog, Dialog::None) {
            return;
        }
        let mut dlg = std::mem::replace(&mut self.dialog, Dialog::None);
        let ai = self.active.min(self.docs.len().saturating_sub(1));
        let mut dacts: Vec<Action> = Vec::new();
        let keep = match &mut dlg {
            Dialog::None => false,
            Dialog::Feature(st) => match self.docs.get(ai) {
                Some(doc) => dialogs::feature_dialog(ctx, st, doc, &mut dacts),
                None => false,
            },
            Dialog::Primer(st) => match self.docs.get(ai) {
                Some(doc) => dialogs::primer_dialog(ctx, st, doc, &mut dacts),
                None => false,
            },
            Dialog::Detect(st) => match self.docs.get(ai) {
                Some(doc) => dialogs::detect_dialog(ctx, st, doc, &self.feature_db.items, &mut dacts),
                None => false,
            },
            Dialog::FeatureDb(st) => super::feature_db_dialog::feature_db_dialog(ctx, st, &mut self.feature_db, &mut dacts),
            Dialog::Cloning(st) => cloning_dialogs::cloning_dialog(ctx, st, &mut dacts),
            Dialog::Pcr(st) => cloning_dialogs::pcr_dialog(ctx, st, &self.docs, self.active, &mut dacts),
            Dialog::GoldenGate(st) => cloning_dialogs::gg_dialog(ctx, st, &mut dacts),
            Dialog::Gibson(st) => super::homology_dialog::gibson_dialog(ctx, st, &mut dacts),
            Dialog::PrimerDesign(st) => super::primer_design_dialog::primer_design_dialog(ctx, st, &self.docs, self.active, &mut dacts),
            Dialog::PrimerOrder(st) => super::order_dialog::order_dialog(ctx, st, self.docs.get(ai), &self.primer_db, &mut dacts),
            Dialog::ProteinTools(st) => super::protein_tools_dialog::protein_tools_dialog(ctx, st, self.docs.get(ai), &mut dacts),
            Dialog::Gateway(st) => super::gateway_dialog::gateway_dialog(ctx, st, &mut dacts),
            Dialog::RevTrans(st) => super::revtrans_dialog::revtrans_dialog(ctx, st, &mut dacts),
            Dialog::Recipe(st) => super::recipe_dialog::recipe_dialog(ctx, st, &mut dacts),
            Dialog::Probe(st) => super::probe_dialog::probe_dialog(ctx, st, &mut dacts),
            Dialog::Oligo(st) => super::oligo_dialog::oligo_dialog(ctx, st, &mut dacts),
            Dialog::Media(st) => super::media_dialog::media_dialog(ctx, st, &mut dacts),
            Dialog::Props(st) => match self.docs.get(ai) {
                Some(doc) => super::props_dialog::props_dialog(ctx, st, doc, &mut dacts),
                None => false,
            },
            Dialog::Crispr(st) => match self.docs.get(ai) {
                Some(doc) => super::crispr_dialog::crispr_dialog(ctx, st, doc, &mut dacts),
                None => false,
            },
            Dialog::PrimerDb(st) => super::primer_db_dialog::primer_db_dialog(
                ctx,
                st,
                &self.primer_db,
                self.primer_db_path.as_deref(),
                self.docs.get(ai),
                &mut dacts,
            ),
            Dialog::Online(st) => super::online_dialog::online_dialog(ctx, st, self.docs.get(ai), &mut dacts, self.interpro_consent),
            Dialog::MapExport(st) => super::map_export_dialog::map_export_dialog(ctx, st, self.docs.get(ai), &mut dacts),
            Dialog::Gel(st) => match self.docs.get(ai) {
                Some(doc) => cloning_dialogs::gel_dialog(ctx, st, doc, &self.reagents.ladders, &mut dacts),
                None => false,
            },
            Dialog::Align(st) => super::align_dialog::align_dialog(ctx, st, &self.docs, &mut dacts),
            Dialog::Phylo(st) => super::phylo_dialog::phylo_dialog(ctx, st, &self.docs, &mut dacts),
            Dialog::Orf(st) => match self.docs.get(ai) {
                Some(doc) => super::analysis_dialogs::orf_dialog(ctx, st, doc, &mut dacts),
                None => false,
            },
            Dialog::Codon(st) => match self.docs.get(ai) {
                Some(doc) => super::analysis_dialogs::codon_dialog(ctx, st, doc, &mut dacts),
                None => false,
            },
            Dialog::Fold(st) => match self.docs.get(ai) {
                Some(doc) => super::analysis_dialogs::fold_dialog(ctx, st, doc, &mut dacts),
                None => false,
            },
            Dialog::MolView(st) => {
                let (keep, copied) = super::molview::mol_dialog(ctx, st);
                if let Some(msg) = copied {
                    dacts.push(Action::Status(msg));
                }
                keep
            }
            Dialog::Portal(st) => super::portal_dialog::portal_dialog(ctx, st),
            Dialog::Biosamples(st) => super::biosamples_dialog::biosamples_dialog(ctx, st, &mut dacts),
            Dialog::SnapGeneSync(st) => super::snapgene_sync_dialog::snapgene_sync_dialog(ctx, st, &mut dacts),
            Dialog::Upgrade(st) => {
                let (keep, uacts) = super::upgrade_dialog::upgrade_dialog(ctx, st);
                dacts.extend(uacts);
                if st.take_close_request() {
                    // the new package was downloaded and opened/installed: quit GeneCraft
                    // (Action::Exit asks about unsaved changes first)
                    dacts.push(Action::Exit);
                    false
                } else {
                    keep
                }
            }
            Dialog::Assemble(st) => super::assemble_dialog::assemble_dialog(ctx, st, &self.docs, &mut dacts),
            Dialog::Prefs => super::prefs_dialog::prefs_dialog(
                ctx,
                &mut self.prefs_tab,
                &mut self.theme_mode,
                &mut self.color_blind,
                &mut self.interpro_consent,
                &mut self.show_sidebar,
                &mut self.show_desc_panel,
                &mut self.tour_on_start,
                &mut self.tm_model,
                self.docs.get_mut(ai),
                &mut self.reagents,
                &mut self.file_assoc,
                &mut dacts,
            ),
            Dialog::ReagentLibrary => {
                self.reagents.set_project(self.workspace.project.as_ref().map(|p| p.dir.clone()));
                super::reagent_dialog::reagent_dialog(ctx, &mut self.reagents, &mut dacts)
            }
            Dialog::IconSheet => super::analysis_dialogs::icon_sheet_dialog(ctx),
            Dialog::BaseEdit(st) => match self.docs.get(ai) {
                Some(doc) => dialogs::base_dialog(ctx, st, doc, &mut dacts),
                None => false,
            },
            Dialog::NewDoc(st) => dialogs::new_doc_dialog(ctx, st, &mut dacts),
            Dialog::Linearize(st) => match self.docs.get(ai) {
                Some(doc) => dialogs::linearize_dialog(ctx, st, doc, &mut dacts),
                None => false,
            },
            Dialog::About => {
                let (keep, upgrade) = dialogs::about_dialog(ctx);
                if upgrade {
                    dacts.push(Action::OpenUpgradeDialog);
                    false
                } else {
                    keep
                }
            }
            Dialog::Shortcuts => dialogs::shortcuts_dialog(ctx),
            Dialog::Unsaved(st) => dialogs::unsaved_dialog(ctx, st, &mut dacts),
        };
        let was_unsaved = matches!(dlg, Dialog::Unsaved(_));
        // An answered "Save changes?" question is carried out by the queued UnsavedSave /
        // UnsavedDiscard action, which reads the document and the pending close from the dialog
        // state. The dialog closes as soon as a button is clicked, so keep that state around
        // until the action has been applied.
        let answered_unsaved = was_unsaved && dacts.iter().any(|a| matches!(a, Action::UnsavedSave | Action::UnsavedDiscard));
        if keep || answered_unsaved {
            self.dialog = dlg;
        } else if was_unsaved {
            // the question was cancelled: forget which documents were already marked "Don't Save"
            self.unsaved_discarded.clear();
        }
        self.sync_dialog_preferences();
        actions.extend(dacts);
    }

    /// Copy preferences owned by dialogs (mutagenesis codon-usage species, the recent species
    /// list, Ignore WT, the Tm model) into the app settings so they are remembered and saved.
    pub fn sync_dialog_preferences(&mut self) {
        if let Dialog::PrimerDesign(st) = &mut self.dialog {
            if st.take_settings_dirty() {
                self.mutagenesis_species = st.species.map(|s| s.code().to_string()).unwrap_or_else(|| "minimal".to_string());
                self.mutagenesis_recent_species = st.recent_species.clone();
                self.mutagenesis_ignore_wt = st.ignore_wt;
                self.tm_model = st.tm_model;
            }
        }
    }

    fn file_dialog_ui(&mut self, ctx: &egui::Context, actions: &mut Vec<Action>) {
        if self.file_dialog.is_none() {
            return;
        }
        let mut fd = self.file_dialog.take().unwrap();
        let keep = files::show(ctx, &mut fd, actions);
        if keep {
            self.file_dialog = Some(fd);
        } else if self.pending_after_save.is_some() && !actions.iter().any(|a| matches!(a, Action::SaveDocTo(_))) {
            // the save dialog was cancelled: forget what was waiting for the save
            self.pending_after_save = None;
            self.unsaved_discarded.clear();
        }
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // Resolve the appearance preference every frame so "System" tracks OS changes live.
        let sys_dark = ctx.system_theme().map(|t| t == egui::Theme::Dark).unwrap_or(false);
        let want_dark = match self.theme_mode {
            theme::ThemeMode::System => sys_dark,
            theme::ThemeMode::Light => false,
            theme::ThemeMode::Dark => true,
        };
        if want_dark != theme::is_dark() {
            theme::apply(ctx, want_dark);
        }
        if self.color_blind != theme::is_color_blind() {
            theme::set_color_blind(self.color_blind);
        }
        if self.tm_model != genecraft::sequtil::tm_model() {
            genecraft::sequtil::set_tm_model(self.tm_model);
        }
        if self.screenshot.is_some() {
            self.handle_screenshot(ctx);
        }
        let mut actions: Vec<Action> = Vec::new();
        // Native window close (title-bar button, Cmd+Q, Alt+F4): never let the window go away
        // while a document has unsaved changes. Cancel the request and run the same
        // unsaved-changes question as File > Exit; that question sends Close again once every
        // document has been saved or discarded.
        if ctx.input(|i| i.viewport().close_requested()) {
            let any_modified = self.docs.iter().any(|d| d.modified && !self.unsaved_discarded.contains(&d.doc_id));
            if any_modified {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                actions.push(Action::Exit);
            }
        }
        self.handle_shortcuts(ctx, &mut actions);
        self.menu_bar(ctx, &mut actions);
        // The workspace screen takes the whole window: the sample list, document header, view tabs
        // and description panel belong to the standalone document view.
        if !self.workspace.visible {
            if self.show_sidebar {
                self.project_panel(ctx, &mut actions);
            }
            self.doc_header(ctx, &mut actions);
            self.view_tab_bar(ctx, &mut actions);
        }
        self.status_bar(ctx);
        if self.show_desc_panel && !self.docs.is_empty() && !self.workspace.visible {
            self.description_panel(ctx, &mut actions);
        }
        if self.workspace.visible {
            self.workspace.show(ctx, &mut actions);
        } else {
            self.central(ctx, &mut actions);
        }
        self.dialogs(ctx, &mut actions);
        self.file_dialog_ui(ctx, &mut actions);
        self.native_dialog_ui(ctx, &mut actions);
        for a in actions {
            self.apply(a, ctx);
        }
        // guided tour card on top of the window
        self.tour_overlay(ctx);
        // easter egg: confetti on top of everything once the wordmark has been clicked 7 times
        self.party_overlay(ctx);
        // remember preferences (theme, language, panels, tour) in the user's settings file
        self.sync_settings();
    }
}

// ---------------------------------------------------------------------
// Free helpers
// ---------------------------------------------------------------------

/// Load the GeneCraft logo (the app icon PNG) as a texture for the menu bar wordmark.
fn load_brand_logo(ctx: &egui::Context) -> Option<egui::TextureHandle> {
    let bytes = include_bytes!("../../assets/genecraft-256.png");
    let img = image::load_from_memory(bytes).ok()?.to_rgba8();
    let (w, h) = (img.width() as usize, img.height() as usize);
    let ci = egui::ColorImage::from_rgba_unmultiplied([w, h], img.as_raw());
    Some(ctx.load_texture("brand_logo", ci, egui::TextureOptions::LINEAR))
}

/// The clickable brand in the menu bar: the GeneCraft logo followed by the wordmark.
fn brand_button(ui: &mut egui::Ui, logo: Option<&egui::TextureHandle>) -> egui::Response {
    let galley = ui.painter().layout_no_wrap("GeneCraft".to_string(), theme::bold(13.5), theme::ACCENT());
    let logo_sz = 18.0;
    let gap = 6.0;
    let w = logo_sz + gap + galley.size().x;
    let h = galley.size().y.max(logo_sz);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, h), Sense::click());
    let cy = rect.center().y;
    if let Some(tex) = logo {
        let lr = Rect::from_min_size(Pos2::new(rect.left(), cy - logo_sz / 2.0), Vec2::splat(logo_sz));
        ui.painter().image(tex.id(), lr, Rect::from_min_max(Pos2::new(0.0, 0.0), Pos2::new(1.0, 1.0)), Color32::WHITE);
    } else {
        // fallback when the image could not be decoded: a small accent dot
        ui.painter().circle_filled(Pos2::new(rect.left() + logo_sz / 2.0, cy), logo_sz / 2.0 - 1.0, theme::ACCENT());
    }
    ui.painter().galley(Pos2::new(rect.left() + logo_sz + gap, cy - galley.size().y / 2.0), galley, theme::ACCENT());
    resp
}

fn model_color(hex: &str) -> Color32 {
    theme::cb(genecraft::model::parse_hex_color(hex))
}

/// Toolbar button: an SVG icon above its label, or icon-only when the toolbar is compact.
fn toolbar_button(ui: &mut egui::Ui, icon: super::icons::Icon, label: &str, enabled: bool, compact: bool) -> egui::Response {
    let galley = ui.painter().layout_no_wrap(label.to_string(), FontId::proportional(10.0), theme::TEXT());
    let w = if compact { 34.0 } else { (galley.size().x + 18.0).max(40.0) };
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 42.0), Sense::click());
    let hovered = resp.hovered() && enabled;
    if hovered {
        ui.painter().rect_filled(rect.shrink(2.0), 6.0, theme::ACCENT_SOFT());
    } else if resp.is_pointer_button_down_on() && enabled {
        ui.painter().rect_filled(rect.shrink(2.0), 6.0, theme::ACCENT_SOFT2());
    }
    let col = if !enabled {
        theme::lit(0xa9, 0xb3, 0xbf)
    } else if hovered {
        theme::ACCENT_DARK()
    } else {
        theme::TEXT()
    };
    if compact {
        let irect = Rect::from_center_size(rect.center(), Vec2::splat(19.0));
        super::icons::paint(ui.painter(), irect, icon, col);
    } else {
        let irect = Rect::from_center_size(Pos2::new(rect.center().x, rect.top() + 14.0), Vec2::splat(19.0));
        super::icons::paint(ui.painter(), irect, icon, col);
        ui.painter().text(rect.center_bottom() - Vec2::new(0.0, 9.0), Align2::CENTER_CENTER, label, FontId::proportional(10.0), col);
    }
    if enabled {
        resp.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        resp
    }
}

/// Small square button with a single SVG icon (the toolbar appearance toggle).
fn icon_toggle_button(ui: &mut egui::Ui, icon: super::icons::Icon, tip: &str) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(28.0, 24.0), Sense::click());
    let hovered = resp.hovered();
    let (fill, stroke, col) = if hovered {
        (theme::ACCENT_SOFT(), theme::ACCENT(), theme::ACCENT_DARK())
    } else {
        (theme::BG_PANEL(), theme::BORDER(), theme::TEXT())
    };
    ui.painter().rect_filled(rect, 5.0, fill);
    ui.painter().rect_stroke(rect, 5.0, Stroke::new(1.0, stroke), egui::StrokeKind::Inside);
    let irect = Rect::from_center_size(rect.center(), Vec2::splat(15.0));
    super::icons::paint(ui.painter(), irect, icon, col);
    resp.on_hover_text(tip).on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn tool_sep(ui: &mut egui::Ui) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(9.0, 36.0), Sense::hover());
    ui.painter().line_segment(
        [Pos2::new(rect.center().x, rect.top() + 5.0), Pos2::new(rect.center().x, rect.bottom() - 5.0)],
        Stroke::new(1.0, theme::BORDER()),
    );
}

fn view_tab_button(ui: &mut egui::Ui, label: &str, selected: bool) -> egui::Response {
    let galley = ui.painter().layout_no_wrap(label.to_string(), if selected { theme::bold(12.5) } else { FontId::proportional(12.5) }, theme::TEXT());
    let w = galley.size().x + 24.0;
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 28.0), Sense::click());
    if selected {
        ui.painter().rect_filled(Rect::from_min_size(Pos2::new(rect.left() + 4.0, rect.bottom() - 2.5), Vec2::new(rect.width() - 8.0, 2.5)), 1.0, theme::ACCENT());
    } else if resp.hovered() {
        ui.painter().rect_filled(rect.shrink2(Vec2::new(1.0, 2.0)), 5.0, theme::BG_SOFT());
    }
    let col = if selected {
        theme::ACCENT_DARK()
    } else if resp.hovered() {
        theme::TEXT()
    } else {
        theme::TEXT_MUTED()
    };
    let font = if selected { theme::bold(12.5) } else { FontId::proportional(12.5) };
    ui.painter().text(rect.center() - Vec2::new(0.0, 1.0), Align2::CENTER_CENTER, label, font, col);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// View tab with a small SVG icon before its label (used by the Trace tab).
fn view_tab_button_icon(ui: &mut egui::Ui, icon: super::icons::Icon, label: &str, selected: bool) -> egui::Response {
    let font = if selected { theme::bold(12.5) } else { FontId::proportional(12.5) };
    let galley = ui.painter().layout_no_wrap(label.to_string(), font.clone(), theme::TEXT());
    let w = galley.size().x + 24.0 + 17.0;
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 28.0), Sense::click());
    if selected {
        ui.painter().rect_filled(Rect::from_min_size(Pos2::new(rect.left() + 4.0, rect.bottom() - 2.5), Vec2::new(rect.width() - 8.0, 2.5)), 1.0, theme::ACCENT());
    } else if resp.hovered() {
        ui.painter().rect_filled(rect.shrink2(Vec2::new(1.0, 2.0)), 5.0, theme::BG_SOFT());
    }
    let col = if selected {
        theme::ACCENT_DARK()
    } else if resp.hovered() {
        theme::TEXT()
    } else {
        theme::TEXT_MUTED()
    };
    let irect = Rect::from_center_size(Pos2::new(rect.left() + 15.0, rect.center().y - 1.0), Vec2::splat(13.0));
    super::icons::paint(ui.painter(), irect, icon, col);
    ui.painter().text(
        Pos2::new(rect.left() + 23.0 + (rect.width() - 23.0) * 0.5, rect.center().y - 1.0),
        Align2::CENTER_CENTER,
        label,
        font,
        col,
    );
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn fit_text(painter: &egui::Painter, text: &str, font: FontId, max_w: f32) -> String {
    if max_w <= 8.0 {
        return String::new();
    }
    if painter.layout_no_wrap(text.to_string(), font.clone(), Color32::WHITE).size().x <= max_w {
        return text.to_string();
    }
    let mut s: String = text.to_string();
    loop {
        if s.chars().count() <= 1 {
            break;
        }
        s.pop();
        let probe = format!("{}…", s);
        if painter.layout_no_wrap(probe.clone(), font.clone(), Color32::WHITE).size().x <= max_w {
            return probe;
        }
    }
    "…".to_string()
}

fn file_row(ui: &mut egui::Ui, name: &str, active: bool) -> egui::Response {
    let w = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 23.0), Sense::click());
    if active {
        ui.painter().rect_filled(rect, 5.0, theme::ACCENT_SOFT());
    } else if resp.hovered() {
        ui.painter().rect_filled(rect, 5.0, theme::BG_SOFT());
    }
    let icon_c = Pos2::new(rect.left() + 18.0, rect.center().y);
    let irect = Rect::from_center_size(icon_c, Vec2::new(10.0, 13.0));
    ui.painter().rect_filled(irect, 2.0, if active { theme::ACCENT() } else { theme::lit(0xa9, 0xb6, 0xc6) });
    ui.painter().rect_filled(Rect::from_min_size(irect.left_top() + Vec2::new(1.8, 1.8), Vec2::new(6.4, 4.6)), 1.0, Color32::WHITE);
    let col = if active { theme::ACCENT_DARK() } else { theme::TEXT() };
    let font = if active { theme::bold(12.0) } else { FontId::proportional(12.0) };
    let avail = rect.right() - (rect.left() + 30.0) - 4.0;
    let txt = fit_text(ui.painter(), name, font.clone(), avail);
    let clipped = ui.painter().with_clip_rect(Rect::from_min_max(Pos2::new(rect.left() + 30.0, rect.top()), Pos2::new(rect.right(), rect.bottom())));
    clipped.text(Pos2::new(rect.left() + 30.0, rect.center().y), Align2::LEFT_CENTER, txt, font, col);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(name)
}

fn welcome_screen(ui: &mut egui::Ui, actions: &mut Vec<Action>) {
    let rect = ui.max_rect();
    let center = rect.center() + Vec2::new(0.0, -30.0);
    ui.scope_builder(egui::UiBuilder::new().max_rect(Rect::from_center_size(center, Vec2::new(560.0, 360.0))), |ui| {
        ui.vertical_centered(|ui| {
            ui.add_space(24.0);
            ui.label(egui::RichText::new("GeneCraft").font(theme::bold(34.0)).color(theme::TEXT()));
            ui.add_space(4.0);
            ui.label(egui::RichText::new("A native DNA analysis and cloning workbench").size(14.0).color(theme::TEXT_MUTED()));
            ui.add_space(22.0);
            ui.horizontal(|ui| {
                let w = 560.0;
                let bw = 170.0;
                ui.add_space((w - bw * 3.0 - 16.0) / 2.0);
                if ui.add(egui::Button::new(egui::RichText::new(tr("Open File…")).font(theme::bold(12.5))).min_size(Vec2::new(bw, 34.0)).corner_radius(7)).clicked() {
                    actions.push(Action::OpenFileDialog);
                }
                if ui.add(egui::Button::new(egui::RichText::new(tr("New DNA/RNA File")).font(theme::bold(12.5))).min_size(Vec2::new(bw, 34.0)).corner_radius(7)).clicked() {
                    actions.push(Action::NewDocDialog);
                }
                if ui.add(egui::Button::new(egui::RichText::new(tr("Biosamples…")).font(theme::bold(12.5))).min_size(Vec2::new(bw, 34.0)).corner_radius(7)).clicked() {
                    actions.push(Action::OpenBiosamplesDialog);
                }
            });
            ui.add_space(18.0);
            ui.label(egui::RichText::new(tr("Or pick a file from the Biosamples collection in the project panel on the left.")).size(12.0).color(theme::TEXT_FAINT()));
        });
    });
    let _ = rect;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::dialogs::Dialog;

    /// Find the on-screen rectangle of a piece of text emitted during a pass.
    fn text_rect(shapes: &[egui::epaint::ClippedShape], label: &str) -> Option<Rect> {
        fn walk(shape: &egui::Shape, label: &str, out: &mut Option<Rect>) {
            match shape {
                egui::Shape::Text(ts) => {
                    if ts.galley.text().trim() == label {
                        *out = Some(Rect::from_min_size(ts.pos, ts.galley.size()));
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

    /// One frame of `App::update` reduced to the dialog step: draw the dialog and apply the
    /// actions it queued, in the same order the real frame loop uses.
    fn dialog_frame(ctx: &egui::Context, app: &mut App, events: Vec<egui::Event>) -> egui::FullOutput {
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1440.0, 900.0))),
            events,
            ..Default::default()
        };
        ctx.run(input, |ctx| {
            let mut actions: Vec<Action> = Vec::new();
            app.dialogs(ctx, &mut actions);
            for a in actions {
                app.apply(a, ctx);
            }
        })
    }

    fn pointer(pos: Pos2, pressed: bool) -> egui::Event {
        egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE }
    }

    fn asked_to_close(out: &egui::FullOutput) -> bool {
        out.viewport_output
            .get(&egui::ViewportId::ROOT)
            .map(|v| v.commands.contains(&egui::ViewportCommand::Close))
            .unwrap_or(false)
    }

    fn test_ctx() -> egui::Context {
        let ctx = egui::Context::default();
        ctx.set_fonts(theme::fonts());
        theme::apply(&ctx, false);
        ctx
    }

    fn sample_doc() -> DnaDoc {
        crate::test_fixtures::pbad30()
    }

    #[test]
    fn dont_save_button_discards_changes_and_lets_the_window_close() {
        let ctx = test_ctx();
        let mut app = App::headless(vec![sample_doc()]);
        app.docs[0].modified = true;
        app.apply(Action::Exit, &ctx);
        assert!(matches!(app.dialog, Dialog::Unsaved(_)), "quitting a modified document asks first");

        // lay the question out and click "Don't Save" like a person would
        let _ = dialog_frame(&ctx, &mut app, Vec::new());
        let out = dialog_frame(&ctx, &mut app, Vec::new());
        let pos = text_rect(&out.shapes, "Don't Save").expect("the question shows a Don't Save button").center();
        let _ = dialog_frame(&ctx, &mut app, vec![egui::Event::PointerMoved(pos), pointer(pos, true)]);
        let out = dialog_frame(&ctx, &mut app, vec![pointer(pos, false)]);

        assert!(matches!(app.dialog, Dialog::None), "the answered question is gone");
        assert!(!app.docs[0].modified, "the changes were discarded");
        assert!(asked_to_close(&out), "the exit goes on and asks the window to close");
    }

    #[test]
    fn dont_save_answers_each_unsaved_document_then_closes() {
        let ctx = test_ctx();
        let mut doc_a = sample_doc();
        doc_a.doc_id = 101;
        let mut doc_b = sample_doc();
        doc_b.doc_id = 102;
        let mut app = App::headless(vec![doc_a, doc_b]);
        app.docs[0].modified = true;
        app.docs[1].modified = true;
        app.apply(Action::Exit, &ctx);
        assert!(matches!(&app.dialog, Dialog::Unsaved(st) if st.doc_id == 101));

        let _ = dialog_frame(&ctx, &mut app, Vec::new());
        let out = dialog_frame(&ctx, &mut app, Vec::new());
        let pos = text_rect(&out.shapes, "Don't Save").expect("Don't Save button").center();
        let _ = dialog_frame(&ctx, &mut app, vec![egui::Event::PointerMoved(pos), pointer(pos, true)]);
        let out = dialog_frame(&ctx, &mut app, vec![pointer(pos, false)]);
        assert!(matches!(&app.dialog, Dialog::Unsaved(st) if st.doc_id == 102), "the second document is asked about next");
        assert!(!asked_to_close(&out), "the window stays open until every question is answered");

        let _ = dialog_frame(&ctx, &mut app, Vec::new());
        let out = dialog_frame(&ctx, &mut app, Vec::new());
        let pos = text_rect(&out.shapes, "Don't Save").expect("Don't Save button").center();
        let _ = dialog_frame(&ctx, &mut app, vec![egui::Event::PointerMoved(pos), pointer(pos, true)]);
        let out = dialog_frame(&ctx, &mut app, vec![pointer(pos, false)]);
        assert!(matches!(app.dialog, Dialog::None));
        assert!(app.docs.iter().all(|d| !d.modified));
        assert!(asked_to_close(&out), "after the last answer the window closes");
    }

    #[test]
    fn save_button_in_the_question_saves_then_closes() {
        let ctx = test_ctx();
        let mut app = App::headless(vec![sample_doc()]);
        let tmp = std::env::temp_dir().join(format!("genecraft_ui_unsaved_save_{}.dna", std::process::id()));
        let _ = std::fs::remove_file(&tmp);
        app.docs[0].path = Some(tmp.clone());
        app.docs[0].modified = true;
        app.apply(Action::Exit, &ctx);
        assert!(matches!(app.dialog, Dialog::Unsaved(_)));

        let _ = dialog_frame(&ctx, &mut app, Vec::new());
        let out = dialog_frame(&ctx, &mut app, Vec::new());
        let pos = text_rect(&out.shapes, "Save").expect("the question shows a Save button").center();
        let _ = dialog_frame(&ctx, &mut app, vec![egui::Event::PointerMoved(pos), pointer(pos, true)]);
        let out = dialog_frame(&ctx, &mut app, vec![pointer(pos, false)]);

        assert!(matches!(app.dialog, Dialog::None));
        assert!(!app.docs[0].modified, "the document was saved");
        assert!(tmp.exists(), "the file was written");
        assert!(asked_to_close(&out), "after saving the window closes");
        let _ = std::fs::remove_file(&tmp);
    }

    #[test]
    fn error_status_message_expands_and_can_be_copied() {
        let ctx = test_ctx();
        let mut app = App::headless(vec![sample_doc()]);
        let long = "Could not save /home/user/projects/experiment/clone-17.dna: Permission denied (os error 13)";
        app.set_status(long, 2);

        let frame = |ctx: &egui::Context, app: &mut App, events: Vec<egui::Event>| -> egui::FullOutput {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1440.0, 900.0))),
                events,
                ..Default::default()
            };
            ctx.run(input, |ctx| app.status_bar(ctx))
        };
        // a failure status is one truncated row: no copy button until the message is expanded
        let _ = frame(&ctx, &mut app, Vec::new());
        let out = frame(&ctx, &mut app, Vec::new());
        assert!(text_rect(&out.shapes, long).is_some(), "the status line carries the error text");
        assert!(text_rect(&out.shapes, "Copy message").is_none(), "collapsed: no copy button yet");
        assert!(out.platform_output.commands.is_empty(), "nothing is copied unprompted");

        // clicking the status text expands the full message
        let pos = text_rect(&out.shapes, long).expect("status text").center();
        let _ = frame(&ctx, &mut app, vec![egui::Event::PointerMoved(pos), pointer(pos, true)]);
        let _ = frame(&ctx, &mut app, vec![pointer(pos, false)]);
        assert!(app.status_expanded, "a click on the failure text expands it");
        let _ = frame(&ctx, &mut app, Vec::new());
        let out = frame(&ctx, &mut app, Vec::new());
        let copy_pos = text_rect(&out.shapes, "Copy message").expect("expanded: a Copy message button").center();

        // clicking Copy message puts the whole text on the clipboard
        let _ = frame(&ctx, &mut app, vec![egui::Event::PointerMoved(copy_pos), pointer(copy_pos, true)]);
        let out = frame(&ctx, &mut app, vec![pointer(copy_pos, false)]);
        assert!(
            out.platform_output.commands.contains(&egui::OutputCommand::CopyText(long.to_string())),
            "the whole message is copied: {:?}",
            out.platform_output.commands
        );

        // a new status collapses the panel again, and non-error statuses have no expand/copy controls
        app.set_status("Saved clone-17.dna", 1);
        assert!(!app.status_expanded);
        let _ = frame(&ctx, &mut app, Vec::new());
        let out = frame(&ctx, &mut app, Vec::new());
        assert!(text_rect(&out.shapes, "Copy message").is_none(), "success statuses have no copy button");
        app.set_status("Could not read notes.txt: invalid UTF-8", 2);
        assert!(!app.status_expanded, "a fresh error starts collapsed again");
    }

    /// Rectangle and visible glyphs of the first text shape whose drawn text starts with `prefix`
    /// (a truncated label keeps the full string in `galley.text()`, so the glyphs are read instead).
    fn text_rect_prefix(shapes: &[egui::epaint::ClippedShape], prefix: &str) -> Option<(String, Rect)> {
        fn walk(shape: &egui::Shape, prefix: &str, out: &mut Option<(String, Rect)>) {
            match shape {
                egui::Shape::Text(ts) => {
                    let drawn: String = ts.galley.rows.iter().flat_map(|r| r.glyphs.iter()).map(|g| g.chr).collect();
                    if out.is_none() && drawn.starts_with(prefix) {
                        *out = Some((drawn, Rect::from_min_size(ts.pos, ts.galley.size())));
                    }
                }
                egui::Shape::Vec(v) => {
                    for s in v {
                        walk(s, prefix, out);
                    }
                }
                _ => {}
            }
        }
        let mut out = None;
        for cs in shapes {
            walk(&cs.shape, prefix, &mut out);
        }
        out
    }

    #[test]
    fn description_panel_cuts_long_feature_and_primer_names_before_their_metadata() {
        let ctx = test_ctx();
        let mut doc = sample_doc();
        let long = "similar to corresponding CDS from previously sequenced plasmid pCPP1 of Yersinia pestis";
        doc.features = vec![
            genecraft::model::Feature::new(doc.next_feature_id, long, "CDS", 0, 300, 1, "#22c55e"),
            genecraft::model::Feature::new(doc.next_feature_id + 1, "short_feat", "gene", 400, 500, 1, "#22c55e"),
        ];
        doc.next_feature_id += 2;
        doc.selected_feature = None;
        let long_primer = "A very long primer name that would otherwise run under the length and Tm";
        doc.primers = vec![genecraft::model::Primer::new(1, long_primer, "GCTAGCGGAGTGTATACTGG")];
        let meta = format!("{} nt · {:.1}°C", doc.primers[0].len(), doc.primers[0].tm());
        let mut app = App::headless(vec![doc]);
        let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(1440.0, 900.0));
        let mut run = |app: &mut App| -> egui::FullOutput {
            ctx.run(egui::RawInput { screen_rect: Some(screen), ..Default::default() }, |ctx| {
                let mut actions: Vec<Action> = Vec::new();
                app.description_panel(ctx, &mut actions);
            })
        };
        let _ = run(&mut app);
        let out = run(&mut app);

        // the coordinate range is drawn at the right edge of the row ...
        let range = text_rect(&out.shapes, "1–300").expect("the feature range is drawn");

        // ... and the long name is shortened with an ellipsis so it ends before the range starts
        let (shown, name) = text_rect_prefix(&out.shapes, "similar to corresponding").expect("the feature name is drawn");
        assert!(shown.ends_with('…'), "the long name is truncated: {:?}", shown);
        assert!(name.right() <= range.left() + 0.5, "the name {:?} stops before the range {:?}", name, range);
        assert!(name.left() < range.left(), "the name still starts at the left of the row: {:?}", name);
        // short names and their ranges are untouched
        let (_, short) = text_rect_prefix(&out.shapes, "short_feat").expect("the short name is drawn");
        let range2 = text_rect(&out.shapes, "401–500").expect("the second range is drawn");
        assert!(short.right() <= range2.left() + 0.5, "short name {:?} vs range {:?}", short, range2);
        // both rows stay inside the panel
        assert!(range.right() <= screen.right() && name.left() >= 0.0);

        // the primer row follows the same rule: the length / Tm text keeps its place at the right
        let meta_rect = text_rect(&out.shapes, &meta).expect("the primer length and Tm are drawn");
        let (primer_shown, primer_rect) = text_rect_prefix(&out.shapes, "A very long primer name").expect("the primer name is drawn");
        assert!(primer_shown.ends_with('…'), "the long primer name is truncated: {:?}", primer_shown);
        assert!(primer_rect.right() <= meta_rect.left() + 0.5, "primer name {:?} stops before {:?}", primer_rect, meta_rect);
        assert!(meta_rect.right() <= screen.right());
    }
}
