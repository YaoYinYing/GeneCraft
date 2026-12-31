//! The GeneCraft desktop UI: application shell, views, dialogs and actions.

pub mod theme;
pub mod map_view;
pub mod map_export;
pub mod map_export_dialog;
pub mod vector_export;
pub mod seq_view;
pub mod snapgene_sync_dialog;
pub mod tables;
pub mod dialogs;
pub mod cloning_dialogs;
pub(crate) mod ctx_menu;
pub mod icons;
pub mod trace_view;
pub mod align_dialog;
pub mod phylo_dialog;
pub mod analysis_dialogs;
pub mod portal_dialog;
pub mod biosamples_dialog;
pub mod molview;
pub mod upgrade_dialog;
pub mod assemble_dialog;
pub mod gateway_dialog;
pub mod revtrans_dialog;
pub mod recipe_dialog;
pub mod probe_dialog;
pub mod oligo_dialog;
pub mod media_dialog;
pub mod feature_db_dialog;
pub mod props_dialog;
pub mod crispr_dialog;
pub mod primer_db_dialog;
pub mod primer_design_dialog;
pub mod order_dialog;
pub mod protein_tools_dialog;
pub mod online_dialog;
pub mod homology_dialog;
pub mod file_assoc_ui;
pub mod prefs_dialog;
pub mod reagent_dialog;
pub mod tour;
mod actions;
mod app;
pub mod files;
pub mod os_dialog;
pub mod workspace_ui;

pub use app::App;

use genecraft::model::{Feature, HistoryKind, Primer, ViewTab};

// ---------------------------------------------------------------------
// Data passed from dialogs to actions
// ---------------------------------------------------------------------

#[derive(Clone, Debug)]
pub struct FeatureDraft {
    pub id: Option<u32>,
    pub name: String,
    pub ftype: String,
    pub start: usize,
    pub end: usize,
    pub dir: u8,
    pub color: String,
    pub note: String,
    pub gene: String,
    pub product: String,
    pub translate: bool,
}

#[derive(Clone, Debug)]
pub struct PrimerDraft {
    pub id: Option<u32>,
    pub name: String,
    pub sequence: String,
    pub description: String,
    /// Mutagenesis primer: align the 5' part with mismatches (shown in red) instead of a plain tail.
    pub mutagenesis: bool,
}

#[derive(Clone, Debug)]
pub struct ProductData {
    pub name: String,
    pub seq: Vec<u8>,
    pub features: Vec<Feature>,
    pub primers: Vec<Primer>,
    pub circular: bool,
    pub description: String,
    pub history_title: String,
    pub history_details: String,
    pub history_kind: HistoryKind,
    pub extra_parents: Vec<String>,
    pub view_tab: Option<ViewTab>,
}

#[derive(Clone, Debug)]
pub struct BaseEditData {
    pub mode: dialogs::BaseMode,
    pub bases: String,
}

#[derive(Clone, Debug)]
pub struct NewDocData {
    pub name: String,
    pub seq: String,
    pub circular: bool,
    pub single: bool,
    pub rna: bool,
}

#[derive(Clone, Debug)]
pub struct LinearizeData {
    pub pos0: usize,
}

/// A primer to store in the personal primer database.
#[derive(Clone, Debug)]
pub struct PrimerDbDraft {
    pub name: String,
    pub sequence: String,
    pub label: String,
    pub note: String,
}

/// A CRISPR guide chosen in the guide-design dialog, to be added as a feature.
#[derive(Clone, Debug)]
pub struct CrisprGuideData {
    /// Empty → the action layer picks "gRNA 1", "gRNA 2", …
    pub name: String,
    pub start: usize,
    pub end: usize,
    pub strand: i8,
    pub target: String,
    pub pam: String,
    pub gc: f64,
    pub score: f64,
    pub off_targets: usize,
}

// ---------------------------------------------------------------------
// Actions emitted by views, menus, toolbar and dialogs
// ---------------------------------------------------------------------

#[derive(Debug)]
pub enum Action {
    // documents
    OpenPath(std::path::PathBuf),
    OpenFileDialog,
    CloseDoc(u64),
    /// Answer to the unsaved-changes question: save the document, then continue.
    UnsavedSave,
    /// Answer to the unsaved-changes question: drop the changes, then continue.
    UnsavedDiscard,
    SetActive(u64),
    NewDocDialog,
    NewDoc(NewDocData),
    SaveDoc,
    SaveDocAs,
    SaveDocTo(std::path::PathBuf),
    ExportGenBank,
    OpenMapExportDialog,
    /// Show the experiment workspace screen (or the project chooser when no project is open).
    OpenWorkspace,
    ExportMapImage,
    ExportFasta,
    ExportGenBankTo(std::path::PathBuf),
    ExportMapImageTo(std::path::PathBuf),
    ExportFastaTo(std::path::PathBuf),
    ExportFeaturesCsv,
    ExportPrimersCsv,
    ExportFeaturesCsvTo(std::path::PathBuf),
    ExportPrimersCsvTo(std::path::PathBuf),
    ToggleTopology,
    LinearizeDialog,
    Linearize(LinearizeData),
    Exit,
    // editing
    Undo,
    Redo,
    CopySelection,
    CutSelection,
    PasteClipboard,
    SelectAll,
    ClearSelection,
    DeleteSelection,
    InsertBasesDialog,
    ReplaceSelectionDialog,
    BaseEdit(BaseEditData),
    Find(String),
    FindNext(i32),
    // features & primers
    EditFeature(Option<u32>),
    SaveFeature(FeatureDraft),
    DeleteFeature(u32),
    DuplicateFeature(u32),
    AddDetected(Vec<Feature>),
    OpenDetect,
    EditPrimer(Option<u32>),
    SavePrimer(PrimerDraft),
    DeletePrimer(u32),
    // views
    SetTab(ViewTab),
    FocusPosition(usize),
    Zoom(f32),
    ResetZoom,
    OpenGelDialog,
    /// Simulate an agarose gel: the enzymes to digest with and the ladder name to show.
    GelSimulate(Vec<String>, String),
    // cloning
    OpenCloningDialog,
    OpenPcrDialog,
    OpenGgDialog,
    OpenGibsonDialog,
    OpenPrimerDesignDialog,
    OpenOrderDialog,
    OpenProteinGelDialog,
    OpenProteinToolsDialog,
    /// Register a chosen .xlsx workbook as the primer order template.
    RegisterOrderTemplate(std::path::PathBuf),
    /// Ask for a destination and export the picked primers into the order template.
    ExportPrimerOrderXlsx,
    ExportPrimerOrderXlsxTo(std::path::PathBuf),
    /// Start the order dialog's template file picker (built-in file dialog).
    PickOrderTemplate,
    /// Forget the registered template and use the built-in order sheet again.
    ClearOrderTemplate,
    /// Ask for a destination and save the built-in order sheet as a starter template file.
    ExportOrderTemplateXlsx,
    ExportOrderTemplateXlsxTo(std::path::PathBuf),
    /// Ask for a destination and save the active primer design as a highlighted PDF protocol.
    ExportProtocolPdf,
    ExportProtocolPdfTo(std::path::PathBuf),
    /// Ask for a destination and save the active primer design as a Word (.docx) protocol.
    ExportProtocolDocx,
    ExportProtocolDocxTo(std::path::PathBuf),
    /// Ask for a destination and save the cloning-process diagram of the active primer design as SVG.
    ExportProtocolSvg,
    ExportProtocolSvgTo(std::path::PathBuf),
    /// Open the SnapGene sync dialog (one-way migration of a SnapGene data folder).
    OpenSnapGeneSyncDialog,
    /// Run the SnapGene sync for a folder.
    SyncSnapGeneData(std::path::PathBuf),
    OpenGatewayDialog,
    OpenRevTransDialog,
    /// Open the Reaction Setup dialog (PCR master mix, ligation and agarose gel recipes).
    OpenRecipeDialog,
    /// Open the Hybridization Calculator (probe Tm, hybridization and wash temperatures).
    OpenProbeDialog,
    /// Open the Oligo Calculator (molecular mass, pmol per µg, resuspension volume).
    OpenOligoDialog,
    /// Open the Media & Antibiotics bench reference.
    OpenMediaDialog,
    /// Open the Common Feature Database (built-in features and your own entries).
    OpenFeatureDbDialog,
    OpenPropsDialog,
    OpenCrisprDialog,
    OpenPrimerDbDialog,
    /// Open the Reagent Library dialog (catalogs, My Reagents and project snapshots).
    OpenReagentLibraryDialog,
    /// Open Preferences with the Reagents page selected.
    OpenReagentPrefsDialog,
    /// Open the Online Tools dialog on the InterPro Domains tab, optionally with a UniProt accession.
    OpenInterpro { accession: Option<String> },
    OpenOnlineDialog,
    /// Open a downloaded sequence record as a new document (source: ncbi_nucleotide, ncbi_protein or uniprot).
    OpenDownloaded { accession: String, source: String, text: String },
    OpenAlignDialog,
    /// Open the Phylogeny & PSSM dialog (MSA search, tree, PSSM) with no alignment yet.
    OpenPhyloDialog,
    /// Open the Phylogeny & PSSM dialog with an alignment made elsewhere (the Align dialog result).
    OpenPhylo { names: Vec<String>, rows: Vec<Vec<u8>>, protein: bool },
    OpenOrfDialog,
    OpenCodonDialog,
    OpenFoldDialog,
    OpenPortalDialog,
    OpenBiosamplesDialog,
    OpenBiosample(std::path::PathBuf),
    OpenMolView(Box<molview::MolViewState>),
    OpenUpgradeDialog,
    OpenAssembleDialog,
    OpenPrefsDialog,
    StartTour,
    OpenUrl(String),
    AddOrfs(Vec<Feature>),
    AddCrisprGuide(CrisprGuideData),
    CreateProduct(ProductData),
    // clipboard / document management / context-menu helpers
    CopyText { text: String, label: String },
    NewPrimerFromSelection,
    DuplicatePrimer(u32),
    /// Store an existing primer of the active document in the primer database.
    QuickAddPrimerToDb(u32),
    /// Add a new entry to the primer database.
    PrimerDbAdd(PrimerDbDraft),
    /// Remove an entry from the primer database.
    PrimerDbDelete(u32),
    /// Add every database primer that binds in the active document to its Primers.
    PrimerDbAnnotate,
    OpenPcrDialogWith { fwd: Option<u32>, rev: Option<u32> },
    CloseOtherDocs(u64),
    CloseAllDocs,
    // dialogs / misc
    AboutDialog,
    ShortcutsDialog,
    Status(String),
}
