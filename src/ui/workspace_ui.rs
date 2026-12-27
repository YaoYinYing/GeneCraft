//! Experiment workspace screen: project chooser, folder navigator, sortable document table,
//! linked inspector, metadata fields, saved collections, durable results, batch review and
//! reusable presets. The screen only renders state and records [`WsAct`]s; [`WorkspaceUi::apply_acts`]
//! performs every change on the project, so headless tests drive the same code path as the UI.

use super::dialogs;
use super::theme;
use super::Action;
use eframe::egui::{self, Align, Align2, Color32, Context, FontId, Layout, Pos2, Sense, Stroke, Ui, Vec2};
use genecraft::i18n::{t as tr, tf};
use genecraft::meta_import::{self, Plan, RowOutcome, Sheet};
use genecraft::model::DnaDoc;
use genecraft::review::{self, Evidence, Match, Proposal};
use genecraft::workflow;
use genecraft::workspace::{
    self, Batch, BatchItemState, CollectionQuery, DocEntry, DocKind, FieldKind, FolderScope, Freshness, ItemResult, Preset, Project, ResultDraft, ReviewState, RunRequest, Storage, StorageChoice, WsError,
};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WsView {
    Documents,
    Results,
    Review,
    Presets,
}

#[derive(Clone, Debug, PartialEq)]
pub enum FolderSel {
    All,
    Unfiled,
    Folder(String),
}

impl FolderSel {
    fn scope(&self) -> Option<FolderScope> {
        match self {
            FolderSel::All => None,
            FolderSel::Unfiled => Some(FolderScope::Unfiled),
            FolderSel::Folder(id) => Some(FolderScope::Folder(id.clone())),
        }
    }
    fn keeps(&self, d: &DocEntry) -> bool {
        match self {
            FolderSel::All => true,
            FolderSel::Unfiled => d.folder.is_none(),
            FolderSel::Folder(id) => d.folder.as_deref() == Some(id.as_str()),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WsSort {
    Name,
    Kind,
    Length,
    Folder,
    Revision,
    Review,
    Updated,
}

#[derive(Clone, Debug, Default)]
pub struct ImportUi {
    pub path: String,
    pub copy: bool,
    pub folder: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub struct MetaUi {
    pub path: String,
    pub sheet: Option<Sheet>,
    pub key_col: usize,
    pub mapping: Vec<Option<String>>,
    pub msg: String,
    pub results: Vec<ItemResult>,
}

#[derive(Clone, Debug, Default)]
pub struct BatchEditUi {
    pub field: String,
    pub value: String,
}

#[derive(Clone, Debug, Default)]
pub struct ResultRunUi {
    pub op: String,
    pub params: Vec<(String, String)>,
    pub inputs: [Option<String>; 2],
}

#[derive(Clone, Debug, Default)]
pub struct PresetUi {
    pub edit_id: Option<String>,
    pub name: String,
    pub op: String,
    pub params: Vec<(String, String)>,
    pub msg: String,
    pub targets: Vec<String>,
    pub batch_name: String,
}

#[derive(Clone, Debug, Default)]
pub struct ReviewUi {
    pub sheet_path: String,
    pub sheet_msg: String,
    pub proposals: Vec<Proposal>,
    pub selected_sample: Option<String>,
    pub selected_disc: Option<usize>,
    pub ref_pos_input: String,
    pub locate_msg: String,
    pub note: String,
    pub report_path: String,
    pub report_msg: String,
    pub new_sample: String,
    pub new_ref: Option<String>,
    pub new_trace: Option<String>,
    /// Trace document of the selected sample, loaded once for the chromatogram strip.
    pub trace_for: Option<String>,
    pub trace_doc: Option<DnaDoc>,
}

/// Messages sent from the batch worker thread to the UI thread.
pub enum WorkerMsg {
    /// (document id, draft or error message)
    Item(String, Result<ResultDraft, String>),
    Done,
}

pub struct BatchWorker {
    pub batch_id: String,
    pub rx: Receiver<WorkerMsg>,
    pub cancel: Arc<AtomicBool>,
}

/// Actions recorded while rendering; applied after the views are drawn.
#[derive(Clone, Debug, PartialEq)]
pub enum WsAct {
    ClickRow { id: String, ctrl: bool, shift: bool },
    OpenDoc(String),
    ClearSelection,
    RefreshAll,
    UndoMeta,
    SetFolderSel(FolderSel),
    SetCollection(Option<String>),
    SaveCollection,
    DeleteCollection(String),
    NewFolder,
    DoImport,
    LoadMetaSheet,
    ApplyMetaPlan,
    SetSort(WsSort),
    RemoveSelected,
    ConfirmRemove,
    ClearRemoveConfirm,
    RetryFailed,
    SetMeta { id: String, key: String },
    ClearMeta { id: String, key: String },
    AddField,
    RemoveField(String),
    SaveReview { id: String },
    ApplyBatchEdit,
    ExportCsv,
    RunOp,
    SelectResult(String),
    RerunResult(String),
    SaveResultReview(String),
    SavePreset,
    EditPreset(String),
    DeletePreset(String),
    ToggleTarget(String),
    StartBatch,
    RetryBatch(String),
    CancelBatch(String),
    LoadSheet,
    ApplyProposals,
    UseCandidate { sample: String, trace: bool, id: String },
    LinkSample,
    SelectSample(String),
    SelectDisc(Option<usize>),
    LocateRef,
    SaveDecision,
    ExportReport,
}

pub struct WorkspaceUi {
    pub project: Option<Project>,
    /// The workspace screen replaces the document view while it is visible.
    pub visible: bool,
    pub view: WsView,
    /// Recent project folders (kept in the user settings by the app shell).
    pub recent: Vec<String>,
    pub chooser_open: bool,
    pub chooser_dialog_open: bool,
    pub dir_input: String,
    pub name_input: String,
    pub chooser_msg: String,
    pub status: String,
    pub status_err: bool,
    // documents view
    pub folder: FolderSel,
    pub filter: String,
    pub kind_filter: Option<DocKind>,
    pub review_filter: Option<ReviewState>,
    pub meta_key: Option<String>,
    pub meta_value: String,
    pub active_collection: Option<String>,
    pub collection_name: String,
    pub sort: WsSort,
    pub sort_asc: bool,
    pub selected: Vec<String>,
    pub focus: Option<String>,
    /// Selection anchor: Shift-click and Shift+arrows extend the range from here.
    pub anchor: Option<String>,
    pub import: ImportUi,
    pub import_open: bool,
    pub meta: MetaUi,
    pub meta_open: bool,
    pub batch_edit: BatchEditUi,
    pub confirm_remove: Option<Vec<String>>,
    pub last_batch: Vec<ItemResult>,
    pub last_batch_title: String,
    pub last_batch_remove: bool,
    pub last_remove_failed: Vec<String>,
    pub new_folder: String,
    pub edit_field: String,
    pub edit_value: String,
    pub new_field_key: String,
    pub new_field_kind: FieldKind,
    pub new_field_unit: String,
    pub new_field_options: String,
    pub review_state: ReviewState,
    pub review_note: String,
    pub export_path: String,
    // results view
    pub run: ResultRunUi,
    pub selected_result: Option<String>,
    pub result_note: String,
    pub result_review: ReviewState,
    pub result_for: Option<String>,
    pub result_show_previous: bool,
    // review view
    pub review: ReviewUi,
    pub evidence: Vec<Evidence>,
    pub evidence_dirty: bool,
    // presets view
    pub preset: PresetUi,
    pub worker: Option<BatchWorker>,
}

impl Default for WorkspaceUi {
    fn default() -> Self {
        Self::new()
    }
}

impl WorkspaceUi {
    pub fn new() -> Self {
        WorkspaceUi {
            project: None,
            visible: false,
            view: WsView::Documents,
            recent: Vec::new(),
            chooser_open: false,
            chooser_dialog_open: false,
            dir_input: String::new(),
            name_input: String::new(),
            chooser_msg: String::new(),
            status: String::new(),
            status_err: false,
            folder: FolderSel::All,
            filter: String::new(),
            kind_filter: None,
            review_filter: None,
            meta_key: None,
            meta_value: String::new(),
            active_collection: None,
            collection_name: String::new(),
            sort: WsSort::Name,
            sort_asc: true,
            selected: Vec::new(),
            focus: None,
            anchor: None,
            import: ImportUi::default(),
            import_open: false,
            meta: MetaUi::default(),
            meta_open: false,
            batch_edit: BatchEditUi::default(),
            confirm_remove: None,
            last_batch: Vec::new(),
            last_batch_title: String::new(),
            last_batch_remove: false,
            last_remove_failed: Vec::new(),
            new_folder: String::new(),
            edit_field: String::new(),
            edit_value: String::new(),
            new_field_key: String::new(),
            new_field_kind: FieldKind::Text,
            new_field_unit: String::new(),
            new_field_options: String::new(),
            review_state: ReviewState::Unreviewed,
            review_note: String::new(),
            export_path: String::new(),
            run: ResultRunUi { op: workflow::DOCUMENT_REPORT.to_string(), ..Default::default() },
            selected_result: None,
            result_note: String::new(),
            result_review: ReviewState::Unreviewed,
            result_for: None,
            result_show_previous: false,
            review: ReviewUi::default(),
            evidence: Vec::new(),
            evidence_dirty: true,
            preset: PresetUi { op: workflow::DOCUMENT_REPORT.to_string(), ..Default::default() },
            worker: None,
        }
    }

    /// Menu / sidebar entry: show the workspace, or hide it when a project is already open.
    pub fn open_workspace(&mut self) {
        if self.project.is_some() {
            self.visible = !self.visible;
        } else {
            self.visible = true;
        }
    }

    pub fn with_project(p: Project) -> Self {
        let mut u = Self::new();
        u.adopt(p);
        u
    }

    /// Stop the batch worker (if any) and forget it. Its channel is dropped with it, so nothing
    /// the old thread still sends can be applied to whatever project comes next.
    fn detach_worker(&mut self) {
        if let Some(w) = &self.worker {
            w.cancel.store(true, Ordering::SeqCst);
        }
        self.worker = None;
    }

    fn adopt(&mut self, p: Project) {
        self.detach_worker();
        self.selected = p.selected.clone();
        self.focus = self.selected.first().cloned();
        self.anchor = self.selected.first().cloned();
        self.dir_input = p.dir.display().to_string();
        self.name_input.clear();
        self.chooser_msg.clear();
        self.folder = FolderSel::All;
        self.filter.clear();
        self.kind_filter = None;
        self.review_filter = None;
        self.meta_key = None;
        self.meta_value.clear();
        self.active_collection = None;
        self.selected_result = None;
        self.result_for = None;
        self.import_open = false;
        self.meta_open = false;
        self.review = ReviewUi::default();
        self.review.selected_sample = p.samples.first().map(|s| s.sample.clone());
        self.preset = PresetUi { op: workflow::DOCUMENT_REPORT.to_string(), ..Default::default() };
        self.confirm_remove = None;
        self.last_batch.clear();
        self.last_remove_failed.clear();
        self.evidence_dirty = true;
        self.evidence.clear();
        let dir = p.dir.display().to_string();
        let last_result = p.results.last().map(|r| r.id.clone());
        self.project = Some(p);
        self.visible = true;
        self.chooser_open = false;
        if let Some(id) = last_result {
            self.select_result(&id);
        }
        self.chooser_dialog_open = false;
        self.status.clear();
        self.status_err = false;
        self.remember_recent(&dir);
    }

    fn remember_recent(&mut self, dir: &str) {
        self.recent.retain(|r| r != dir);
        self.recent.insert(0, dir.to_string());
        self.recent.truncate(8);
    }

    fn touch(&mut self) {
        self.evidence_dirty = true;
    }

    fn label_of(&self, id: &str) -> String {
        self.project.as_ref().map(|p| p.display_label(id)).unwrap_or_default()
    }

    fn sanitize_selection(&mut self) {
        if let Some(p) = &self.project {
            self.selected.retain(|id| p.doc(id).is_some());
            if let Some(f) = &self.focus {
                if p.doc(f).is_none() {
                    self.focus = None;
                }
            }
        }
    }

    fn fail(&mut self, msg: String) {
        self.status = msg;
        self.status_err = true;
        if let Some(p) = &self.project {
            self.selected = p.selected.clone();
        }
        self.sanitize_selection();
    }

    // ---- project lifecycle -------------------------------------------------

    pub fn create_project(&mut self, dir: &str, name: &str) -> bool {
        let dir = dir.trim();
        match Project::create(std::path::Path::new(dir), name) {
            Ok(p) => {
                let n = p.name.clone();
                self.adopt(p);
                self.status = tf("Created project “{}”", &[&n]);
                self.status_err = false;
                true
            }
            Err(WsError::AlreadyExists(_)) => {
                self.dir_input = dir.to_string();
                self.chooser_msg = tr("A project already exists in this folder — open it instead of creating a new one.").to_string();
                false
            }
            Err(e) => {
                self.chooser_msg = e.to_string();
                false
            }
        }
    }

    pub fn open_project(&mut self, dir: &str) -> bool {
        let dir = dir.trim();
        match Project::open(std::path::Path::new(dir)) {
            Ok(p) => {
                let recovered = p.recovered;
                let stale = p.stale.len();
                let name = p.name.clone();
                self.adopt(p);
                if recovered {
                    self.status = tf("Recovered “{}” from its backup project file; {} document(s) were out of date", &[&name, &stale.to_string()]);
                } else {
                    self.status = tf("Opened “{}”", &[&name]);
                }
                self.status_err = false;
                true
            }
            Err(e) => {
                self.chooser_msg = e.to_string();
                false
            }
        }
    }

    pub fn close_project(&mut self) {
        self.detach_worker();
        self.project = None;
        self.visible = false;
        self.selected.clear();
        self.focus = None;
        self.evidence.clear();
        self.status.clear();
    }

    // ---- visible rows, sorting and selection --------------------------------

    /// Document ids shown in the table, filtered and sorted.
    pub fn visible_ids(&self) -> Vec<String> {
        let Some(p) = &self.project else { return Vec::new() };
        let text = self.filter.trim().to_lowercase();
        let members: Option<Vec<String>> = self.active_collection.as_ref().and_then(|id| p.collection_members(id).ok());
        let mut docs: Vec<&DocEntry> = p
            .docs
            .iter()
            .filter(|d| {
                if let Some(m) = &members {
                    return m.contains(&d.id);
                }
                if !self.folder.keeps(d) {
                    return false;
                }
                if let Some(k) = self.kind_filter {
                    if d.kind != k {
                        return false;
                    }
                }
                if let Some(r) = self.review_filter {
                    if d.review != r {
                        return false;
                    }
                }
                if let Some(mk) = &self.meta_key {
                    let want = self.meta_value.trim().to_lowercase();
                    match d.metadata.get(mk) {
                        Some(v) if v.to_lowercase().contains(&want) => {}
                        _ => return false,
                    }
                }
                text.is_empty() || d.name.to_lowercase().contains(&text) || d.note.to_lowercase().contains(&text) || d.metadata.values().any(|v| v.to_lowercase().contains(&text))
            })
            .collect();
        let folder_name = |id: &Option<String>| id.as_ref().and_then(|f| p.folders.iter().find(|x| &x.id == f)).map(|x| x.name.to_lowercase()).unwrap_or_default();
        docs.sort_by(|a, b| {
            let o = match self.sort {
                WsSort::Name => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
                WsSort::Kind => a.kind.as_str().cmp(b.kind.as_str()),
                WsSort::Length => a.length.unwrap_or(0).cmp(&b.length.unwrap_or(0)),
                WsSort::Folder => folder_name(&a.folder).cmp(&folder_name(&b.folder)),
                WsSort::Revision => a.revision.cmp(&b.revision),
                WsSort::Review => a.review.as_str().cmp(b.review.as_str()),
                WsSort::Updated => a.updated.cmp(&b.updated),
            };
            let o = o.then_with(|| a.id.cmp(&b.id));
            if self.sort_asc {
                o
            } else {
                o.reverse()
            }
        });
        docs.into_iter().map(|d| d.id.clone()).collect()
    }

    pub fn click_row(&mut self, id: &str, ctrl: bool, shift: bool) {
        let ids = self.visible_ids();
        if !ids.iter().any(|x| x == id) {
            return;
        }
        if shift {
            let anchor = self.anchor.clone().filter(|f| ids.contains(f)).or_else(|| self.focus.clone().filter(|f| ids.contains(f))).unwrap_or_else(|| id.to_string());
            self.anchor = Some(anchor.clone());
            let (a, b) = (ids.iter().position(|x| x == &anchor).unwrap_or(0), ids.iter().position(|x| x == id).unwrap_or(0));
            let (lo, hi) = if a <= b { (a, b) } else { (b, a) };
            if !ctrl {
                self.selected.clear();
            }
            for x in &ids[lo..=hi] {
                if !self.selected.contains(x) {
                    self.selected.push(x.clone());
                }
            }
            self.focus = Some(id.to_string());
        } else if ctrl {
            if let Some(pos) = self.selected.iter().position(|x| x == id) {
                self.selected.remove(pos);
            } else {
                self.selected.push(id.to_string());
            }
            self.focus = Some(id.to_string());
        } else {
            self.selected = vec![id.to_string()];
            self.focus = Some(id.to_string());
            self.anchor = Some(id.to_string());
        }
        self.persist_selection();
    }

    /// Keyboard navigation: move the focus over the visible rows, replacing the selection or
    /// extending it (Shift) from the first selected row.
    pub fn move_focus(&mut self, delta: isize, extend: bool) {
        let ids = self.visible_ids();
        if ids.is_empty() {
            return;
        }
        let cur = self.focus.as_ref().and_then(|f| ids.iter().position(|x| x == f));
        let next = match cur {
            Some(i) => (i as isize + delta).clamp(0, ids.len() as isize - 1) as usize,
            None => if delta < 0 { ids.len() - 1 } else { 0 },
        };
        let id = ids[next].clone();
        if extend {
            let anchor_id = self.anchor.clone().filter(|a| ids.contains(a)).or_else(|| self.selected.first().cloned()).unwrap_or_else(|| id.clone());
            self.anchor = Some(anchor_id.clone());
            let anchor = ids.iter().position(|x| x == &anchor_id).unwrap_or(next);
            let (lo, hi) = if anchor <= next { (anchor, next) } else { (next, anchor) };
            self.selected = ids[lo..=hi].to_vec();
        } else {
            self.selected = vec![id.clone()];
            self.anchor = Some(id.clone());
        }
        self.focus = Some(id);
        self.persist_selection();
    }

    fn persist_selection(&mut self) {
        let Some(p) = self.project.as_mut() else { return };
        if p.selected == self.selected {
            return;
        }
        if let Err(e) = p.set_selected(&self.selected) {
            self.selected = p.selected.clone();
            self.status = e.to_string();
            self.status_err = true;
        } else {
            self.touch();
            self.sync_doc_edit();
        }
    }

    fn sync_doc_edit(&mut self) {
        let Some(p) = &self.project else { return };
        if self.selected.len() == 1 {
            if let Some(d) = p.doc(&self.selected[0]) {
                self.review_state = d.review;
                self.review_note = d.note.clone();
            }
        }
    }

    // ---- document actions -----------------------------------------------------

    pub fn import_file(&mut self, path: &str, copy: bool, folder: Option<&str>) -> bool {
        let path = path.trim().trim_matches('"').to_string();
        if path.is_empty() {
            self.fail(tr("Enter the path of a file to import.").to_string());
            return false;
        }
        let choice = if copy { StorageChoice::Copy } else { StorageChoice::Linked };
        let res = self.project.as_mut().map(|p| p.import(std::path::Path::new(&path), choice, folder));
        match res {
            Some(Ok(e)) => {
                self.touch();
                self.import.path.clear();
                self.import.folder = None;
                if matches!(self.folder, FolderSel::Folder(_)) && folder.is_none() {
                    self.folder = FolderSel::All;
                }
                self.status = tf("Imported “{}” as {} ({})", &[&e.name, &e.id, if copy { tr("project copy") } else { tr("linked file") }]);
                self.status_err = false;
                true
            }
            Some(Err(e)) => {
                self.fail(e.to_string());
                false
            }
            None => false,
        }
    }

    pub fn refresh_all(&mut self) {
        let Some(p) = self.project.as_mut() else { return };
        let ids: Vec<String> = p.docs.iter().map(|d| d.id.clone()).collect();
        let (mut changed, mut missing) = (0usize, 0usize);
        for id in ids {
            match p.refresh(&id) {
                Ok(workspace::Refresh::Changed { .. }) => changed += 1,
                Ok(workspace::Refresh::Missing) => missing += 1,
                _ => {}
            }
        }
        let _ = p.save();
        let n = p.docs.len();
        self.touch();
        self.status = tf("Checked {} documents: {} changed, {} missing", &[&n.to_string(), &changed.to_string(), &missing.to_string()]);
        self.status_err = missing > 0;
    }

    pub fn remove_docs(&mut self, ids: &[String]) -> Vec<ItemResult> {
        let Some(p) = self.project.as_mut() else { return Vec::new() };
        let mut out = Vec::new();
        let mut failed_ids = Vec::new();
        for id in ids {
            let label = p.display_label(id);
            match p.remove_entry(id) {
                Ok(_) => out.push(ItemResult { key: label, ok: true, message: String::new() }),
                Err(e) => {
                    out.push(ItemResult { key: label, ok: false, message: e.to_string() });
                    failed_ids.push(id.clone());
                }
            }
        }
        self.touch();
        let done = out.iter().filter(|r| r.ok).count();
        let failed = out.len() - done;
        self.status = if failed == 0 {
            tf("Removed {} document(s) from the project; their files were not touched", &[&done.to_string()])
        } else {
            tf("Removed {} document(s); {} failed — see the list", &[&done.to_string(), &failed.to_string()])
        };
        self.status_err = failed > 0;
        self.last_batch = out.clone();
        self.last_batch_title = tr("Remove from project").to_string();
        self.last_batch_remove = true;
        self.last_remove_failed = failed_ids;
        self.sanitize_selection();
        out
    }

    pub fn undo_meta(&mut self) -> bool {
        let res = self.project.as_mut().map(|p| p.undo_meta());
        match res {
            Some(Ok(Some(label))) => {
                self.touch();
                self.sync_doc_edit();
                self.status = tf("Undid “{}”", &[&label]);
                self.status_err = false;
                true
            }
            Some(Ok(None)) => {
                self.status = tr("Nothing to undo.").to_string();
                self.status_err = false;
                false
            }
            Some(Err(e)) => {
                self.fail(e.to_string());
                false
            }
            None => false,
        }
    }

    pub fn add_field(&mut self, key: &str, kind: FieldKind, unit: &str, options: &str) -> bool {
        let opts: Vec<&str> = options.split(',').map(|s| s.trim()).filter(|s| !s.is_empty()).collect();
        let res = self.project.as_mut().map(|p| p.add_field(key, kind, unit, &opts));
        match res {
            Some(Ok(())) => {
                self.touch();
                self.status = tf("Added field “{}”", &[key.trim()]);
                self.status_err = false;
                true
            }
            Some(Err(e)) => {
                self.fail(e.to_string());
                false
            }
            None => false,
        }
    }

    pub fn set_meta_value(&mut self, id: &str, key: &str, value: Option<&str>) -> bool {
        let label = self.label_of(id);
        let res = self.project.as_mut().map(|p| p.set_meta(id, key, value));
        match res {
            Some(Ok(())) => {
                self.touch();
                self.status = if value.map(|v| !v.trim().is_empty()).unwrap_or(false) { tf("Saved {} for {}", &[key, &label]) } else { tf("Cleared {} for {}", &[key, &label]) };
                self.status_err = false;
                true
            }
            Some(Err(e)) => {
                self.fail(e.to_string());
                false
            }
            None => false,
        }
    }

    pub fn save_doc_review(&mut self, id: &str, state: ReviewState, note: &str) -> bool {
        let label = self.label_of(id);
        let res = self.project.as_mut().map(|p| p.set_review(id, state, note));
        match res {
            Some(Ok(())) => {
                self.touch();
                self.status = tf("Review of {} set to {}", &[&label, state.label()]);
                self.status_err = false;
                true
            }
            Some(Err(e)) => {
                self.fail(e.to_string());
                false
            }
            None => false,
        }
    }

    /// Batch metadata edit of the selected documents: a blank value clears the field.
    pub fn apply_batch_edit(&mut self, field: &str, value: &str) -> Vec<ItemResult> {
        let ids = self.selected.clone();
        let val = if value.trim().is_empty() { None } else { Some(value.trim().to_string()) };
        let changes: Vec<(String, String, Option<String>)> = ids.iter().map(|id| (id.clone(), field.to_string(), val.clone())).collect();
        let res = self.project.as_mut().map(|p| p.set_meta_batch(&changes));
        let out = match res {
            Some(Ok(r)) => r,
            Some(Err(e)) => {
                self.fail(e.to_string());
                vec![ItemResult { key: field.to_string(), ok: false, message: e.to_string() }]
            }
            None => Vec::new(),
        };
        self.touch();
        let ok = out.iter().filter(|r| r.ok).count();
        let failed = out.iter().filter(|r| !r.ok).count();
        self.status = tf("Updated {}: {} changed, {} skipped", &[field, &ok.to_string(), &failed.to_string()]);
        self.status_err = failed > 0;
        self.last_batch = out.clone();
        self.last_batch_title = tf("Batch edit: {}", &[field]);
        self.last_batch_remove = false;
        out
    }

    pub fn export_csv(&mut self, path: &str, ids: &[String]) -> bool {
        let path = path.trim().trim_matches('"').to_string();
        if path.is_empty() {
            self.fail(tr("Enter a file path for the CSV export.").to_string());
            return false;
        }
        let Some(p) = &self.project else { return false };
        let csv = meta_import::export_csv(p, ids);
        match std::fs::write(&path, csv) {
            Ok(()) => {
                self.status = tf("Exported {} row(s) to {}", &[&ids.len().to_string(), &path]);
                self.status_err = false;
                true
            }
            Err(e) => {
                self.fail(format!("{}: {}", path, e));
                false
            }
        }
    }

    // ---- saved collections -------------------------------------------------------

    /// Query described by the current filter controls.
    pub fn current_query(&self) -> CollectionQuery {
        CollectionQuery {
            text: self.filter.trim().to_string(),
            kinds: self.kind_filter.into_iter().collect(),
            folder: self.folder.scope(),
            review: self.review_filter,
            meta: match &self.meta_key {
                Some(k) if !self.meta_value.trim().is_empty() => vec![(k.clone(), self.meta_value.trim().to_string())],
                _ => Vec::new(),
            },
        }
    }

    pub fn save_collection_from_filter(&mut self, name: &str) -> bool {
        let q = self.current_query();
        let res = self.project.as_mut().map(|p| p.save_collection(name, q));
        match res {
            Some(Ok(id)) => {
                self.touch();
                self.collection_name.clear();
                self.active_collection = Some(id);
                self.status = tf("Saved collection “{}”", &[name.trim()]);
                self.status_err = false;
                true
            }
            Some(Err(e)) => {
                self.fail(e.to_string());
                false
            }
            None => false,
        }
    }

    // ---- results ---------------------------------------------------------------

    pub fn select_result(&mut self, id: &str) {
        let Some(p) = &self.project else { return };
        if let Some(r) = p.results.iter().find(|r| r.id == id) {
            self.selected_result = Some(id.to_string());
            if self.result_for.as_deref() != Some(id) {
                self.result_for = Some(id.to_string());
                self.result_review = r.review;
                self.result_note = r.note.clone();
                self.result_show_previous = false;
            }
        }
    }

    /// Run the operation configured in the results toolbar on the chosen inputs.
    pub fn run_operation(&mut self) -> bool {
        let op = self.run.op.clone();
        let spec = workflow::op_spec(&op);
        let inputs: Vec<String> = self.run.inputs.iter().take(spec.map(|s| s.inputs).unwrap_or(1)).filter_map(|x| x.clone()).collect();
        let req = RunRequest { op: op.clone(), params: self.run.params.clone(), inputs, name: None, supersedes: None, preset: None };
        let res = self.project.as_mut().map(|p| p.run_operation(&req));
        match res {
            Some(Ok(rec)) => {
                self.touch();
                self.result_for = None;
                self.select_result(&rec.id);
                self.status = tf("Stored {}: {}", &[&rec.id, &rec.summary]);
                self.status_err = false;
                true
            }
            Some(Err(e)) => {
                self.fail(e.to_string());
                false
            }
            None => false,
        }
    }

    /// Rerun a result against the current inputs: stores a new revision of the lineage.
    pub fn rerun_result(&mut self, id: &str) -> bool {
        let res = self.project.as_mut().map(|p| p.rerun_result(id));
        match res {
            Some(Ok(rec)) => {
                self.touch();
                self.result_for = None;
                self.select_result(&rec.id);
                let changed = self.project.as_ref().and_then(|p| p.compare_result(&rec.id)).map(|d| d.output_changed).unwrap_or(true);
                self.status = if changed {
                    tf("Rerun stored as {} — the output changed, so it needs a fresh review", &[&rec.id])
                } else {
                    tf("Rerun stored as {} — the output is unchanged", &[&rec.id])
                };
                self.status_err = false;
                true
            }
            Some(Err(e)) => {
                self.fail(e.to_string());
                false
            }
            None => false,
        }
    }

    pub fn save_result_review(&mut self, id: &str, state: ReviewState, note: &str) -> bool {
        let res = self.project.as_mut().map(|p| p.set_result_review(id, state, note));
        match res {
            Some(Ok(())) => {
                self.touch();
                self.status = tf("Review of {} set to {}", &[id, state.label()]);
                self.status_err = false;
                true
            }
            Some(Err(e)) => {
                self.fail(e.to_string());
                false
            }
            None => false,
        }
    }

    // ---- presets and batches -----------------------------------------------------

    pub fn save_preset(&mut self, edit_id: Option<&str>, name: &str, op: &str, params: &[(String, String)]) -> Option<Preset> {
        let res = self.project.as_mut().map(|p| p.save_preset(edit_id, name, op, params));
        match res {
            Some(Ok(pr)) => {
                self.touch();
                self.status = tf("Saved preset “{}” (version {})", &[&pr.name, &pr.version.to_string()]);
                self.status_err = false;
                Some(pr)
            }
            Some(Err(e)) => {
                self.fail(e.to_string());
                None
            }
            None => None,
        }
    }

    pub fn start_batch(&mut self, name: &str, preset_ref: &str, doc_ids: &[String]) -> bool {
        let res = self.project.as_mut().map(|p| p.start_batch(name, preset_ref, doc_ids));
        match res {
            Some(Ok(b)) => {
                self.touch();
                self.status = tf("Started batch {} with {} item(s)", &[&b.id, &b.items.len().to_string()]);
                self.status_err = false;
                self.launch_batch(&b.id);
                true
            }
            Some(Err(e)) => {
                self.fail(e.to_string());
                false
            }
            None => false,
        }
    }

    /// Spawn the worker thread for every unfinished item of the batch. Each item reads its input
    /// once, runs the operation and sends the draft back; the UI thread stores each outcome as it
    /// arrives, so completed items survive a cancel, a crash or a restart. An unfinished item
    /// whose input cannot be read (a removed document, a missing or unreadable file) is recorded
    /// as failed right away, so every requested item gets a durable, visible outcome.
    pub fn launch_batch(&mut self, batch_id: &str) {
        let mut unreadable: Vec<(String, String)> = Vec::new();
        let (preset_name, op, params, preset_ref, jobs) = {
            let Some(p) = &self.project else { return };
            let Some(b) = p.batches.iter().find(|b| b.id == batch_id) else { return };
            let preset_name = p.preset(&b.preset).map(|x| x.name.clone()).unwrap_or_else(|| b.name.clone());
            let mut jobs: Vec<(String, String, u32, String, PathBuf)> = Vec::new();
            for id in b.unfinished() {
                let Some(d) = p.doc(&id) else {
                    unreadable.push((id, "the document is no longer in the project".to_string()));
                    continue;
                };
                let Some(path) = p.content_path(&id) else {
                    unreadable.push((id, "the document has no stored file".to_string()));
                    continue;
                };
                match p.content_key(&id) {
                    Ok(key) => {
                        let label = p.display_label(&id);
                        jobs.push((id, label, d.revision, key, path));
                    }
                    Err(e) => unreadable.push((id, format!("the input could not be read: {}", e))),
                }
            }
            (preset_name, b.op.clone(), b.params.clone(), b.preset.clone(), jobs)
        };
        for (id, msg) in unreadable {
            let label = self.label_of(&id);
            let label = if label.is_empty() { id.clone() } else { label };
            let res = self.project.as_mut().map(|p| p.set_batch_item(batch_id, &id, BatchItemState::Failed(msg.clone())));
            if let Some(Ok(())) = res {
                self.touch();
                self.status = tf("{} failed: {}", &[&label, &msg]);
                self.status_err = true;
            }
        }
        if jobs.is_empty() {
            return;
        }
        let bid = batch_id.to_string();
        let (tx, rx) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let cancel_thread = cancel.clone();
        std::thread::spawn(move || {
            for (id, label, revision, content_key, path) in jobs {
                if cancel_thread.load(Ordering::SeqCst) {
                    break;
                }
                let draft = (|| -> Result<ResultDraft, String> {
                    let doc = genecraft::samples::load_file(&path, 0)?;
                    if doc.trace.is_some() || doc.seq.is_empty() {
                        return Err(format!("{} is not a sequence document", label));
                    }
                    let protein = path.extension().and_then(|e| e.to_str()).map(|e| matches!(e.to_ascii_lowercase().as_str(), "faa" | "prot")).unwrap_or(false) || doc.is_protein;
                    let input = workflow::RunInput { id: id.clone(), label: label.clone(), revision, content_key: content_key.clone(), seq: doc.seq.clone(), protein };
                    let out = workflow::run_op(&op, &params, &[input])?;
                    Ok(ResultDraft {
                        name: format!("{} — {}", preset_name, label),
                        op: op.clone(),
                        op_version: workflow::op_version(&op).unwrap_or(1),
                        params: params.clone(),
                        inputs: vec![workspace::InputRef { doc_id: id.clone(), revision, content_key }],
                        output: out.output,
                        summary: out.summary,
                        supersedes: None,
                        preset: Some(preset_ref.clone()),
                    })
                })();
                if tx.send(WorkerMsg::Item(id, draft)).is_err() {
                    break;
                }
            }
            let _ = tx.send(WorkerMsg::Done);
        });
        self.worker = Some(BatchWorker { batch_id: bid, rx, cancel });
    }

    /// Drain the messages of the running batch worker (called every frame). Returns true while a
    /// worker is still running.
    pub fn poll_worker(&mut self) -> bool {
        let mut done = false;
        let mut finished: Vec<(String, Result<ResultDraft, String>)> = Vec::new();
        if let Some(w) = &mut self.worker {
            loop {
                match w.rx.try_recv() {
                    Ok(WorkerMsg::Item(id, r)) => finished.push((id, r)),
                    Ok(WorkerMsg::Done) => {
                        done = true;
                        break;
                    }
                    Err(mpsc::TryRecvError::Empty) => break,
                    Err(mpsc::TryRecvError::Disconnected) => {
                        done = true;
                        break;
                    }
                }
            }
        }
        let batch_id = self.worker.as_ref().map(|w| w.batch_id.clone()).unwrap_or_default();
        for (id, r) in finished {
            let label = self.label_of(&id);
            let Some(p) = self.project.as_mut() else { break };
            match r {
                Ok(draft) => match p.finish_batch_item(&batch_id, &id, draft) {
                    Ok(Some(rec)) => {
                        self.touch();
                        self.status = tf("{} stored as {}", &[&label, &rec.id]);
                        self.status_err = false;
                    }
                    Ok(None) => {
                        self.touch();
                        self.status = tf("Result for {} was not stored (it was already done, cancelled or its input changed while running)", &[&label]);
                        self.status_err = true;
                    }
                    Err(e) => {
                        self.status = e.to_string();
                        self.status_err = true;
                    }
                },
                Err(msg) => {
                    let _ = p.set_batch_item(&batch_id, &id, BatchItemState::Failed(msg.clone()));
                    self.touch();
                    self.status = tf("{} failed: {}", &[&label, &msg]);
                    self.status_err = true;
                }
            }
        }
        if done {
            self.worker = None;
        }
        self.worker.is_some()
    }

    pub fn cancel_batch(&mut self, batch_id: &str) {
        let is_running = self.worker.as_ref().map(|w| w.batch_id == batch_id).unwrap_or(false);
        if is_running {
            if let Some(w) = &self.worker {
                w.cancel.store(true, Ordering::SeqCst);
            }
        }
        let res = self.project.as_mut().map(|p| p.cancel_batch(batch_id));
        match res {
            Some(Ok(_)) => {
                self.touch();
                self.status = tf("Batch {} cancelled — unfinished items can be retried later", &[batch_id]);
                self.status_err = false;
            }
            Some(Err(e)) => {
                self.status = e.to_string();
                self.status_err = true;
            }
            None => {}
        }
    }

    pub fn retry_batch(&mut self, batch_id: &str) {
        let res = self.project.as_mut().map(|p| p.retry_batch(batch_id));
        match res {
            Some(Ok(ids)) => {
                self.touch();
                if ids.is_empty() {
                    self.status = tr("No unfinished items to retry.").to_string();
                    self.status_err = false;
                } else {
                    self.status = tf("Retrying {} unfinished item(s)", &[&ids.len().to_string()]);
                    self.status_err = false;
                    self.launch_batch(batch_id);
                }
            }
            Some(Err(e)) => {
                self.status = e.to_string();
                self.status_err = true;
            }
            None => {}
        }
    }

    // ---- review ----------------------------------------------------------------

    fn refresh_evidence(&mut self) {
        if !self.evidence_dirty {
            return;
        }
        self.evidence = self.project.as_ref().map(review::evaluate_all).unwrap_or_default();
        self.evidence_dirty = false;
    }

    pub fn load_sample_sheet(&mut self, path: &str) -> bool {
        let path = path.trim().trim_matches('"');
        let text = match std::fs::read_to_string(path) {
            Ok(t) => t,
            Err(e) => {
                self.review.sheet_msg = format!("{}: {}", path, e);
                return false;
            }
        };
        match review::parse_sample_sheet(&text) {
            Ok(rows) => {
                let props = self.project.as_ref().map(|p| review::propose(p, &rows)).unwrap_or_default();
                let ready = props.iter().filter(|p| p.ready()).count();
                self.review.sheet_msg = tf("{} row(s): {} ready to link, {} need a decision", &[&props.len().to_string(), &ready.to_string(), &(props.len() - ready).to_string()]);
                self.review.proposals = props;
                true
            }
            Err(e) => {
                self.review.sheet_msg = e;
                false
            }
        }
    }

    pub fn apply_ready_proposals(&mut self) -> usize {
        let props = self.review.proposals.clone();
        let mut n = 0;
        let Some(p) = self.project.as_mut() else { return 0 };
        for pr in &props {
            if pr.ready() {
                let trace = pr.trace.doc_id();
                if p.set_sample(&pr.sample, pr.reference.doc_id(), trace).is_ok() {
                    n += 1;
                }
            }
        }
        self.review.proposals.clear();
        self.touch();
        if self.review.selected_sample.is_none() {
            self.review.selected_sample = self.project.as_ref().and_then(|p| p.samples.first().map(|s| s.sample.clone()));
        }
        self.status = tf("Linked {} sample(s)", &[&n.to_string()]);
        self.status_err = false;
        n
    }

    pub fn link_sample(&mut self, sample: &str, reference: Option<&str>, trace: Option<&str>) -> bool {
        let res = self.project.as_mut().map(|p| p.set_sample(sample, reference, trace));
        match res {
            Some(Ok(())) => {
                self.touch();
                self.status = tf("Linked sample {}", &[sample.trim()]);
                self.status_err = false;
                self.review.selected_sample = Some(sample.trim().to_string());
                true
            }
            Some(Err(e)) => {
                self.fail(e.to_string());
                false
            }
            None => false,
        }
    }

    pub fn save_decision(&mut self, sample: &str, state: ReviewState, note: &str) -> bool {
        let res = self.project.as_mut().map(|p| p.set_sample_decision(sample, state, note));
        match res {
            Some(Ok(())) => {
                self.touch();
                self.status = tf("Decision for {}: {}", &[sample, state.label()]);
                self.status_err = false;
                true
            }
            Some(Err(e)) => {
                self.fail(e.to_string());
                false
            }
            None => false,
        }
    }

    /// Review report of the whole project (samples, evidence, revisions, decisions).
    pub fn review_report_text(&self) -> String {
        self.project.as_ref().map(review_report).unwrap_or_default()
    }

    pub fn export_review_report(&mut self, path: &str) -> bool {
        let path = path.trim().trim_matches('"').to_string();
        if path.is_empty() {
            self.review.report_msg = tr("Enter a file path for the report.").to_string();
            return false;
        }
        match std::fs::write(&path, self.review_report_text()) {
            Ok(()) => {
                self.review.report_msg = tf("Report written to {}", &[&path]);
                self.status = self.review.report_msg.clone();
                self.status_err = false;
                true
            }
            Err(e) => {
                self.review.report_msg = format!("{}: {}", path, e);
                false
            }
        }
    }

    // ---- metadata import -----------------------------------------------------------

    pub fn load_meta_sheet(&mut self, path: &str) -> bool {
        let path = path.trim().trim_matches('"');
        match meta_import::read_sheet(std::path::Path::new(path)) {
            Ok(sh) => {
                let mapping = self.project.as_ref().map(|p| meta_import::default_mapping(p, &sh)).unwrap_or_default();
                let n = sh.rows.len();
                let cols = sh.headers.len();
                self.meta.sheet = Some(sh);
                self.meta.mapping = mapping;
                self.meta.key_col = 0.min(cols.saturating_sub(1));
                self.meta.results.clear();
                self.meta.msg = tf("{} row(s), {} column(s) — check the key column and the column mapping", &[&n.to_string(), &cols.to_string()]);
                true
            }
            Err(e) => {
                self.meta.sheet = None;
                self.meta.msg = e;
                false
            }
        }
    }

    pub fn meta_plan(&self) -> Option<Plan> {
        let p = self.project.as_ref()?;
        let sh = self.meta.sheet.as_ref()?;
        meta_import::plan(p, sh, self.meta.key_col, &self.meta.mapping).ok()
    }

    pub fn apply_meta_plan(&mut self) -> bool {
        let Some(pl) = self.meta_plan() else { return false };
        let res = self.project.as_mut().map(|p| pl.apply(p));
        match res {
            Some(Ok(results)) => {
                self.touch();
                self.sync_doc_edit();
                let ok = results.iter().filter(|r| r.ok).count();
                self.meta.msg = tf("Applied {} change(s) (one undo step)", &[&ok.to_string()]);
                self.meta.results = results;
                self.status = self.meta.msg.clone();
                self.status_err = false;
                true
            }
            Some(Err(e)) => {
                self.meta.msg = e.to_string();
                self.status = e.to_string();
                self.status_err = true;
                false
            }
            None => false,
        }
    }

    // ---- applying recorded actions --------------------------------------------------

    pub fn apply_acts(&mut self, acts: &[WsAct], actions: &mut Vec<Action>) {
        for act in acts {
            match act {
                WsAct::ClickRow { id, ctrl, shift } => self.click_row(id, *ctrl, *shift),
                WsAct::OpenDoc(id) => {
                    if let Some(path) = self.project.as_ref().and_then(|p| p.content_path(id)) {
                        self.visible = false;
                        actions.push(Action::OpenPath(path));
                    }
                }
                WsAct::ClearSelection => {
                    self.selected.clear();
                    self.persist_selection();
                }
                WsAct::RefreshAll => self.refresh_all(),
                WsAct::UndoMeta => {
                    self.undo_meta();
                }
                WsAct::SetFolderSel(f) => {
                    self.folder = f.clone();
                    self.active_collection = None;
                }
                WsAct::SetCollection(c) => {
                    self.active_collection = c.clone();
                }
                WsAct::SaveCollection => {
                    let name = self.collection_name.clone();
                    self.save_collection_from_filter(&name);
                }
                WsAct::DeleteCollection(id) => {
                    let id = id.clone();
                    let res = self.project.as_mut().map(|p| p.remove_collection(&id));
                    if let Some(Ok(())) = res {
                        if self.active_collection.as_deref() == Some(id.as_str()) {
                            self.active_collection = None;
                        }
                        self.touch();
                        self.status = tr("Collection removed — the documents are untouched").to_string();
                        self.status_err = false;
                    }
                }
                WsAct::NewFolder => {
                    let name = self.new_folder.clone();
                    let res = self.project.as_mut().map(|p| p.add_folder(&name, None));
                    match res {
                        Some(Ok(id)) => {
                            self.touch();
                            self.new_folder.clear();
                            self.folder = FolderSel::Folder(id);
                            self.active_collection = None;
                        }
                        Some(Err(e)) => {
                            self.status = e.to_string();
                            self.status_err = true;
                        }
                        None => {}
                    }
                }
                WsAct::DoImport => {
                    let path = self.import.path.clone();
                    if self.import_file(&path, self.import.copy, self.import.folder.clone().as_deref()) {
                        self.import_open = false;
                    }
                }
                WsAct::LoadMetaSheet => {
                    let path = self.meta.path.clone();
                    self.load_meta_sheet(&path);
                }
                WsAct::ApplyMetaPlan => {
                    self.apply_meta_plan();
                }
                WsAct::SetSort(k) => {
                    if self.sort == *k {
                        self.sort_asc = !self.sort_asc;
                    } else {
                        self.sort = *k;
                        self.sort_asc = true;
                    }
                }
                WsAct::RemoveSelected => {
                    if self.selected.is_empty() {
                        self.status = tr("Select documents first.").to_string();
                        self.status_err = false;
                    } else {
                        self.confirm_remove = Some(self.selected.clone());
                    }
                }
                WsAct::ConfirmRemove => {
                    if let Some(ids) = self.confirm_remove.take() {
                        self.remove_docs(&ids);
                    }
                }
                WsAct::ClearRemoveConfirm => self.confirm_remove = None,
                WsAct::RetryFailed => {
                    if self.last_batch_remove && !self.last_remove_failed.is_empty() {
                        let ids = std::mem::take(&mut self.last_remove_failed);
                        let prev_ok: Vec<ItemResult> = self.last_batch.iter().filter(|r| r.ok).cloned().collect();
                        let again = self.remove_docs(&ids);
                        let mut all = prev_ok;
                        all.extend(again);
                        self.last_batch = all;
                    }
                }
                WsAct::SetMeta { id, key } => {
                    let v = self.edit_value.clone();
                    if self.set_meta_value(id, key, Some(&v)) {
                        self.edit_field.clear();
                        self.edit_value.clear();
                    }
                }
                WsAct::ClearMeta { id, key } => {
                    self.set_meta_value(id, key, None);
                }
                WsAct::AddField => {
                    let (k, kind, unit, opts) = (self.new_field_key.clone(), self.new_field_kind, self.new_field_unit.clone(), self.new_field_options.clone());
                    if self.add_field(&k, kind, &unit, &opts) {
                        self.new_field_key.clear();
                        self.new_field_unit.clear();
                        self.new_field_options.clear();
                    }
                }
                WsAct::RemoveField(k) => {
                    let k = k.clone();
                    let res = self.project.as_mut().map(|p| p.remove_field(&k));
                    match res {
                        Some(Ok(())) => {
                            self.touch();
                            self.status = tf("Removed field “{}”", &[&k]);
                            self.status_err = false;
                        }
                        Some(Err(e)) => {
                            self.status = e.to_string();
                            self.status_err = true;
                        }
                        None => {}
                    }
                }
                WsAct::SaveReview { id } => {
                    let (st, note) = (self.review_state, self.review_note.clone());
                    self.save_doc_review(id, st, &note);
                }
                WsAct::ApplyBatchEdit => {
                    let (f, v) = (self.batch_edit.field.clone(), self.batch_edit.value.clone());
                    if !f.is_empty() {
                        self.apply_batch_edit(&f, &v);
                    }
                }
                WsAct::ExportCsv => {
                    let path = self.export_path.clone();
                    let ids: Vec<String> = if self.selected.is_empty() { self.visible_ids() } else { self.selected.clone() };
                    self.export_csv(&path, &ids);
                }
                WsAct::RunOp => {
                    self.run_operation();
                }
                WsAct::SelectResult(id) => self.select_result(id),
                WsAct::RerunResult(id) => {
                    self.rerun_result(id);
                }
                WsAct::SaveResultReview(id) => {
                    let (st, note) = (self.result_review, self.result_note.clone());
                    self.save_result_review(id, st, &note);
                }
                WsAct::SavePreset => {
                    let (id, name, op, params) = (self.preset.edit_id.clone(), self.preset.name.clone(), self.preset.op.clone(), self.preset.params.clone());
                    if let Some(pr) = self.save_preset(id.as_deref(), &name, &op, &params) {
                        self.preset.edit_id = Some(pr.id);
                        self.preset.msg = tf("Saved as version {}", &[&pr.version.to_string()]);
                    }
                }
                WsAct::EditPreset(id) => {
                    if let Some(p) = &self.project {
                        if let Some(pr) = p.presets.iter().find(|x| &x.id == id) {
                            self.preset.edit_id = Some(pr.id.clone());
                            self.preset.name = pr.name.clone();
                            self.preset.op = pr.op.clone();
                            self.preset.params = pr.params.clone();
                            self.preset.msg = tf("Editing {} — saving stores version {}", &[&pr.reference(), &(pr.version + 1).to_string()]);
                        }
                    }
                }
                WsAct::DeletePreset(id) => {
                    let id = id.clone();
                    let res = self.project.as_mut().map(|p| p.remove_preset(&id));
                    match res {
                        Some(Ok(())) => {
                            if self.preset.edit_id.as_deref() == Some(id.as_str()) {
                                self.preset.edit_id = None;
                            }
                            self.touch();
                            self.status = tr("Preset removed — earlier results keep their parameters").to_string();
                            self.status_err = false;
                        }
                        Some(Err(e)) => {
                            self.status = e.to_string();
                            self.status_err = true;
                        }
                        None => {}
                    }
                }
                WsAct::ToggleTarget(id) => {
                    if let Some(pos) = self.preset.targets.iter().position(|x| x == id) {
                        self.preset.targets.remove(pos);
                    } else {
                        self.preset.targets.push(id.clone());
                    }
                }
                WsAct::StartBatch => {
                    let Some(pid) = self.preset.edit_id.clone() else {
                        self.status = tr("Choose a preset first").to_string();
                        self.status_err = true;
                        continue;
                    };
                    let Some(pr) = self.project.as_ref().and_then(|p| p.presets.iter().find(|x| x.id == pid)).cloned() else { continue };
                    let name = self.preset.batch_name.clone();
                    let targets = self.preset.targets.clone();
                    self.start_batch(&name, &pr.reference(), &targets);
                }
                WsAct::RetryBatch(id) => self.retry_batch(id),
                WsAct::CancelBatch(id) => self.cancel_batch(id),
                WsAct::LoadSheet => {
                    let path = self.review.sheet_path.clone();
                    self.load_sample_sheet(&path);
                }
                WsAct::ApplyProposals => {
                    self.apply_ready_proposals();
                }
                WsAct::UseCandidate { sample, trace, id } => {
                    let existing = self.project.as_ref().and_then(|p| p.samples.iter().find(|s| &s.sample == sample)).cloned();
                    let (r, t) = match existing {
                        Some(s) => (s.reference, s.trace),
                        None => (None, None),
                    };
                    let ok = if *trace { self.link_sample(sample, r.as_deref(), Some(id)) } else { self.link_sample(sample, Some(id), t.as_deref()) };
                    if ok {
                        if let Some(pr) = self.review.proposals.iter_mut().find(|p| &p.sample == sample) {
                            if *trace {
                                pr.trace = Match::Unique(id.clone());
                            } else {
                                pr.reference = Match::Unique(id.clone());
                            }
                            let now_has_ref = pr.reference.doc_id().is_some();
                            pr.existing = !now_has_ref;
                        }
                    }
                }
                WsAct::LinkSample => {
                    let (s, r, t) = (self.review.new_sample.clone(), self.review.new_ref.clone(), self.review.new_trace.clone());
                    if self.link_sample(&s, r.as_deref(), t.as_deref()) {
                        self.review.new_sample.clear();
                    }
                }
                WsAct::SelectSample(s) => {
                    self.review.selected_sample = Some(s.clone());
                    self.review.selected_disc = None;
                    self.review.locate_msg.clear();
                    if let Some(p) = &self.project {
                        if let Some(sm) = p.samples.iter().find(|x| &x.sample == s) {
                            self.review.note = sm.note.clone();
                            self.review_state = sm.decision;
                        }
                    }
                }
                WsAct::SelectDisc(i) => self.review.selected_disc = *i,
                WsAct::LocateRef => {
                    let pos: Option<usize> = self.review.ref_pos_input.trim().parse().ok();
                    self.review.locate_msg.clear();
                    self.refresh_evidence();
                    match pos {
                        None => self.review.locate_msg = tr("Enter a reference position (1-based).").to_string(),
                        Some(0) => self.review.locate_msg = tr("Positions start at 1.").to_string(),
                        Some(p1) => {
                            let pos = p1 - 1;
                            let found = self.review.selected_sample.as_ref().and_then(|s| self.evidence.iter().find(|e| &e.sample == s)).map(|ev| (ev.ref_to_read(pos), ev.reversed, ev.discrepancies.iter().position(|d| d.ref_pos == pos)));
                            match found {
                                Some((Some(rp), rev, disc)) => {
                                    self.review.locate_msg = tf("Reference position {} is observed by read base {}{}", &[&p1.to_string(), &(rp + 1).to_string(), if rev { tr(" on the reverse-complement read") } else { "" }]);
                                    self.review.selected_disc = disc;
                                }
                                Some((None, _, _)) => {
                                    self.review.selected_disc = None;
                                    self.review.locate_msg = tf("Reference position {} has no corresponding observation in this read.", &[&p1.to_string()]);
                                }
                                None => {}
                            }
                        }
                    }
                }
                WsAct::SaveDecision => {
                    if let Some(s) = self.review.selected_sample.clone() {
                        let (st, note) = (self.review_state, self.review.note.clone());
                        self.save_decision(&s, st, &note);
                    }
                }
                WsAct::ExportReport => {
                    let path = self.review.report_path.clone();
                    self.export_review_report(&path);
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Rendering
// ---------------------------------------------------------------------------

impl WorkspaceUi {
    /// Draw the workspace screen into the central panel area.
    pub fn show(&mut self, ctx: &Context, actions: &mut Vec<Action>) {
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(theme::CANVAS_BG()))
            .show(ctx, |ui| {
                let mut acts: Vec<WsAct> = Vec::new();
                if self.project.is_none() {
                    self.chooser(ui);
                    self.chooser_dialog(ctx, &mut acts);
                    self.apply_acts(&acts, actions);
                    return;
                }
                if self.poll_worker() {
                    ctx.request_repaint_after(std::time::Duration::from_millis(60));
                }
                self.header(ui);
                self.status_line(ui);
                match self.view {
                    WsView::Documents => self.documents_view(ui, &mut acts),
                    WsView::Results => self.results_view(ui, &mut acts),
                    WsView::Review => self.review_view(ui, &mut acts),
                    WsView::Presets => self.presets_view(ui, &mut acts),
                }
                self.dialogs(ctx, &mut acts);
                self.apply_acts(&acts, actions);
            });
    }

    fn status_line(&self, ui: &mut Ui) {
        if self.status.is_empty() {
            return;
        }
        let col = if self.status_err { theme::RED() } else { theme::GREEN() };
        egui::Frame::NONE.inner_margin(theme::margin(14, 8, 4, 4)).show(ui, |ui| {
            ui.colored_label(col, egui::RichText::new(&self.status).size(12.0));
        });
    }

    fn header(&mut self, ui: &mut Ui) {
        let (name, dir) = match &self.project {
            Some(p) => (p.name.clone(), p.dir.display().to_string()),
            None => (String::new(), String::new()),
        };
        egui::Frame::NONE.fill(theme::BG_TABS()).inner_margin(theme::margin(14, 8, 14, 8)).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new(name).font(theme::bold(15.0)).color(theme::TEXT()));
                ui.label(egui::RichText::new(dir).size(11.0).color(theme::TEXT_FAINT()));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if theme::soft_button(ui, tr("Close project")).clicked() {
                        self.close_project();
                    }
                    if theme::soft_button(ui, tr("Switch project…")).clicked() {
                        self.chooser_dialog_open = true;
                    }
                });
            });
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.selectable_value(&mut self.view, WsView::Documents, tr("Documents"));
                ui.selectable_value(&mut self.view, WsView::Results, tr("Results"));
                ui.selectable_value(&mut self.view, WsView::Review, tr("Review"));
                ui.selectable_value(&mut self.view, WsView::Presets, tr("Presets"));
            });
        });
        theme::hline(ui, theme::BORDER());
    }

    fn chooser(&mut self, ui: &mut Ui) {
        ui.add_space(40.0);
        ui.vertical_centered(|ui| {
            ui.label(egui::RichText::new(tr("Experiment Workspace")).font(theme::bold(20.0)).color(theme::TEXT()));
            ui.add_space(4.0);
            ui.label(egui::RichText::new(tr("Create or open a local project folder. Documents, metadata, results and reviews stay in that folder.")).size(12.5).color(theme::TEXT_MUTED()));
        });
        ui.add_space(18.0);
        let avail = ui.available_size();
        ui.allocate_ui_with_layout(avail, Layout::top_down(Align::Center), |ui| {
            ui.set_max_width(580.0);
            theme::card().show(ui, |ui| {
                ui.set_width(560.0);
                theme::section_title(ui, tr("Project folder"));
                ui.add(egui::TextEdit::singleline(&mut self.dir_input).hint_text(tr("Folder of the project")).desired_width(f32::INFINITY));
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.add(egui::TextEdit::singleline(&mut self.name_input).hint_text(tr("Project name (new project)")).desired_width(240.0));
                    if theme::primary_button(ui, tr("Create project")).clicked() {
                        let (d, n) = (self.dir_input.clone(), self.name_input.clone());
                        self.create_project(&d, &n);
                    }
                    if theme::soft_button(ui, tr("Open project")).clicked() {
                        let d = self.dir_input.clone();
                        self.open_project(&d);
                    }
                });
                if !self.chooser_msg.is_empty() {
                    ui.add_space(4.0);
                    ui.colored_label(theme::AMBER(), egui::RichText::new(&self.chooser_msg).size(12.0));
                }
                if !self.recent.is_empty() {
                    ui.add_space(10.0);
                    theme::section_title(ui, tr("Recent projects"));
                    let recent = self.recent.clone();
                    for r in recent {
                        if ui.link(egui::RichText::new(&r).size(12.0)).clicked() {
                            self.open_project(&r);
                        }
                    }
                }
                ui.add_space(8.0);
                ui.label(egui::RichText::new(tr("Opening a single file still works without a project (File ▸ Open File).")).size(11.5).color(theme::TEXT_FAINT()));
            });
        });
    }

    fn chooser_dialog(&mut self, ctx: &Context, _acts: &mut Vec<WsAct>) {
        if !self.chooser_dialog_open {
            return;
        }
        let (_, closed) = dialogs::modal(ctx, "ws_chooser", tr("Switch project"), 520.0, |ui| {
            ui.label(tr("Project folder"));
            ui.add(egui::TextEdit::singleline(&mut self.dir_input).desired_width(f32::INFINITY));
            ui.add_space(4.0);
            ui.label(tr("Project name (new project)"));
            ui.add(egui::TextEdit::singleline(&mut self.name_input).desired_width(f32::INFINITY));
            if !self.chooser_msg.is_empty() {
                ui.colored_label(theme::AMBER(), egui::RichText::new(&self.chooser_msg).size(12.0));
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if theme::primary_button(ui, tr("Create project")).clicked() {
                    let (d, n) = (self.dir_input.clone(), self.name_input.clone());
                    self.create_project(&d, &n);
                }
                if theme::soft_button(ui, tr("Open project")).clicked() {
                    let d = self.dir_input.clone();
                    self.open_project(&d);
                }
                if theme::soft_button(ui, tr("Cancel")).clicked() {
                    self.chooser_dialog_open = false;
                }
            });
        });
        if closed {
            self.chooser_dialog_open = false;
        }
    }

    fn dialogs(&mut self, ctx: &Context, acts: &mut Vec<WsAct>) {
        if self.import_open {
            let folders: Vec<(String, String)> = self.project.as_ref().map(|p| p.folders.iter().map(|f| (f.id.clone(), f.name.clone())).collect()).unwrap_or_default();
            let (_, closed) = dialogs::modal(ctx, "ws_import", tr("Import into project"), 560.0, |ui| {
                ui.label(tr("File to import"));
                ui.add(egui::TextEdit::singleline(&mut self.import.path).hint_text(tr("Path of the file")).desired_width(f32::INFINITY));
                ui.add_space(4.0);
                ui.radio_value(&mut self.import.copy, false, tr("Link the file (it stays where it is)"));
                ui.radio_value(&mut self.import.copy, true, tr("Copy into the project folder"));
                ui.add_space(4.0);
                let cur = self.import.folder.clone().and_then(|id| folders.iter().find(|(f, _)| f == &id).map(|(_, n)| n.clone()));
                egui::ComboBox::from_id_salt("ws_import_folder").selected_text(cur.unwrap_or_else(|| tr("Project root").to_string())).show_ui(ui, |ui| {
                    if ui.selectable_label(self.import.folder.is_none(), tr("Project root")).clicked() {
                        self.import.folder = None;
                    }
                    for (fid, fname) in &folders {
                        if ui.selectable_label(self.import.folder.as_deref() == Some(fid.as_str()), fname).clicked() {
                            self.import.folder = Some(fid.clone());
                        }
                    }
                });
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if theme::primary_button(ui, tr("Import")).clicked() {
                        acts.push(WsAct::DoImport);
                    }
                    if theme::soft_button(ui, tr("Cancel")).clicked() {
                        self.import_open = false;
                    }
                });
                ui.label(egui::RichText::new(tr("A linked file is read from its original path; a copy is stored under copies/<id>/ in the project folder and an existing file is never overwritten. Removing an entry never deletes a file.")).size(11.0).color(theme::TEXT_FAINT()));
            });
            if closed {
                self.import_open = false;
            }
        }
        if self.meta_open {
            self.meta_dialog(ctx, acts);
        }
    }

    fn meta_dialog(&mut self, ctx: &Context, acts: &mut Vec<WsAct>) {
        let fields: Vec<String> = self.project.as_ref().map(|p| p.fields.iter().map(|f| f.key.clone()).collect()).unwrap_or_default();
        let (_, closed) = dialogs::modal(ctx, "ws_meta_import", tr("Import metadata"), 760.0, |ui| {
            ui.label(tr("Sheet file (.csv or .xlsx)"));
            ui.horizontal(|ui| {
                ui.add(egui::TextEdit::singleline(&mut self.meta.path).desired_width(460.0));
                if theme::soft_button(ui, tr("Load preview")).clicked() {
                    acts.push(WsAct::LoadMetaSheet);
                }
            });
            if !self.meta.msg.is_empty() {
                ui.label(egui::RichText::new(&self.meta.msg).size(12.0).color(theme::TEXT_MUTED()));
            }
            if self.meta.sheet.is_some() {
                let sh = self.meta.sheet.clone().unwrap();
                ui.add_space(4.0);
                egui::ScrollArea::horizontal().max_height(200.0).show(ui, |ui| {
                    egui::Grid::new("meta_preview").striped(true).show(ui, |ui| {
                        for (i, h) in sh.headers.iter().enumerate() {
                            ui.vertical(|ui| {
                                ui.horizontal(|ui| {
                                    if ui.selectable_label(self.meta.key_col == i, tr("Key")).clicked() {
                                        self.meta.key_col = i;
                                        self.meta.results.clear();
                                    }
                                    ui.label(egui::RichText::new(h).font(theme::bold(12.0)));
                                });
                                egui::ComboBox::from_id_salt(("meta_map", i)).selected_text(self.meta.mapping.get(i).cloned().flatten().unwrap_or_else(|| tr("Ignore").to_string())).show_ui(ui, |ui| {
                                    if ui.selectable_label(self.meta.mapping.get(i).cloned().flatten().is_none(), tr("Ignore")).clicked() {
                                        self.meta.mapping[i] = None;
                                        self.meta.results.clear();
                                    }
                                    for f in &fields {
                                        if ui.selectable_label(self.meta.mapping.get(i).cloned().flatten().as_deref() == Some(f.as_str()), f).clicked() {
                                            self.meta.mapping[i] = Some(f.clone());
                                            self.meta.results.clear();
                                        }
                                    }
                                });
                            });
                            ui.end_row();
                        }
                        for row in sh.rows.iter().take(30) {
                            for c in 0..sh.headers.len() {
                                ui.label(egui::RichText::new(row.get(c).cloned().unwrap_or_default()).size(11.5));
                            }
                            ui.end_row();
                        }
                    });
                });
            }
            if let Some(pl) = self.meta_plan() {
                let c = pl.counts();
                ui.add_space(4.0);
                ui.label(
                    egui::RichText::new(tf("Ready: {} · overwrites: {} · duplicate keys: {} · unmatched: {} · ambiguous: {} · conversion errors: {}", &[&c.ready.to_string(), &c.overwrites.to_string(), &c.duplicates.to_string(), &c.unmatched.to_string(), &c.ambiguous.to_string(), &c.errors.to_string()]))
                        .font(theme::bold(12.0)),
                );
                egui::ScrollArea::vertical().max_height(120.0).id_salt("meta_rows").show(ui, |ui| {
                    for r in &pl.rows {
                        let (col, text) = match &r.outcome {
                            RowOutcome::Ready { doc_id, changes, overwrites } => {
                                let label = self.project.as_ref().map(|p| p.display_label(doc_id)).unwrap_or_default();
                                let ch: Vec<String> = changes.iter().map(|(k, v)| format!("{}={}", k, v.clone().unwrap_or_default())).collect();
                                let ow: Vec<String> = overwrites.iter().map(|(k, old)| format!("{} was {:?}", k, old.clone().unwrap_or_default())).collect();
                                (theme::GREEN(), format!("row {} {} → {}: {}{}", r.row + 1, r.key, label, ch.join(", "), if ow.is_empty() { String::new() } else { format!(" (overwrites {})", ow.join("; ")) }))
                            }
                            RowOutcome::DuplicateKey { first_row } => (theme::AMBER(), tf("row {} {} → duplicate key (first at row {})", &[&(r.row + 1).to_string(), &r.key, &(first_row + 1).to_string()])),
                            RowOutcome::Unmatched => (theme::TEXT_MUTED(), tf("row {} {} → no matching document", &[&(r.row + 1).to_string(), &r.key])),
                            RowOutcome::Ambiguous(ids) => (theme::AMBER(), tf("row {} {} → matches several documents: {}", &[&(r.row + 1).to_string(), &r.key, &ids.join(", ")])),
                            RowOutcome::ConversionError { column, value, message } => (theme::RED(), tf("row {} {} → {} “{}”: {}", &[&(r.row + 1).to_string(), &r.key, column, value, message])),
                        };
                        ui.colored_label(col, egui::RichText::new(text).size(11.5));
                    }
                });
                ui.horizontal(|ui| {
                    if ui.add_enabled(c.ready > 0, egui::Button::new(tr("Apply ready rows"))).clicked() {
                        acts.push(WsAct::ApplyMetaPlan);
                    }
                    if ui.add_enabled(self.project.as_ref().map(|p| p.can_undo_meta().is_some()).unwrap_or(false), egui::Button::new(tr("Undo last edit"))).clicked() {
                        acts.push(WsAct::UndoMeta);
                    }
                });
            }
            for r in &self.meta.results {
                let col = if r.ok { theme::GREEN() } else { theme::RED() };
                ui.colored_label(col, egui::RichText::new(format!("{} {}", r.key, r.message)).size(11.5));
            }
            ui.add_space(6.0);
            if theme::soft_button(ui, tr("Close")).clicked() {
                self.meta_open = false;
                self.meta.sheet = None;
                self.meta.results.clear();
                self.meta.msg.clear();
            }
        });
        if closed {
            self.meta_open = false;
        }
    }

    // ---- documents view --------------------------------------------------------------

    fn documents_view(&mut self, ui: &mut Ui, acts: &mut Vec<WsAct>) {
        let avail = ui.available_size();
        ui.horizontal_top(|ui| {
            // left: folders and collections
            ui.allocate_ui_with_layout(Vec2::new(200.0, avail.y), Layout::top_down(Align::Min), |ui| {
                egui::Frame::NONE.fill(theme::BG_PANEL()).inner_margin(theme::margin(10, 6, 10, 10)).show(ui, |ui| {
                    ui.set_min_height(avail.y - 12.0);
                    ui.set_width(180.0);
                    egui::ScrollArea::vertical().id_salt("ws_side").show(ui, |ui| {
                        theme::section_title(ui, tr("Folders"));
                        if ui.selectable_label(self.active_collection.is_none() && self.folder == FolderSel::All, tr("All documents")).clicked() {
                            acts.push(WsAct::SetFolderSel(FolderSel::All));
                        }
                        if ui.selectable_label(self.active_collection.is_none() && self.folder == FolderSel::Unfiled, tr("Unfiled")).clicked() {
                            acts.push(WsAct::SetFolderSel(FolderSel::Unfiled));
                        }
                        let folders: Vec<(String, String, usize)> = self
                            .project
                            .as_ref()
                            .map(|p| p.folders.iter().map(|f| (f.id.clone(), f.name.clone(), p.docs.iter().filter(|d| d.folder.as_deref() == Some(f.id.as_str())).count())).collect())
                            .unwrap_or_default();
                        for (fid, fname, count) in folders {
                            if ui.selectable_label(self.active_collection.is_none() && self.folder == FolderSel::Folder(fid.clone()), format!("{} ({})", fname, count)).clicked() {
                                acts.push(WsAct::SetFolderSel(FolderSel::Folder(fid)));
                            }
                        }
                        ui.horizontal(|ui| {
                            ui.add(egui::TextEdit::singleline(&mut self.new_folder).hint_text(tr("New folder")).desired_width(100.0));
                            if ui.small_button(tr("Add")).clicked() {
                                acts.push(WsAct::NewFolder);
                            }
                        });
                        ui.add_space(8.0);
                        theme::section_title(ui, tr("Collections"));
                        let cols: Vec<(String, String, usize)> = self
                            .project
                            .as_ref()
                            .map(|p| p.collections.iter().map(|c| (c.id.clone(), c.name.clone(), p.collection_members(&c.id).map(|m| m.len()).unwrap_or(0))).collect())
                            .unwrap_or_default();
                        if cols.is_empty() {
                            ui.label(egui::RichText::new(tr("Save the current filter as a dynamic collection.")).size(11.0).color(theme::TEXT_FAINT()));
                        }
                        for (cid, cname, n) in cols {
                            ui.horizontal(|ui| {
                                if ui.selectable_label(self.active_collection.as_deref() == Some(cid.as_str()), format!("{} ({})", cname, n)).clicked() {
                                    let next = if self.active_collection.as_deref() == Some(cid.as_str()) { None } else { Some(cid.clone()) };
                                    acts.push(WsAct::SetCollection(next));
                                }
                                if ui.small_button("×").on_hover_text(tr("Remove collection")).clicked() {
                                    acts.push(WsAct::DeleteCollection(cid.clone()));
                                }
                            });
                        }
                        ui.horizontal(|ui| {
                            ui.add(egui::TextEdit::singleline(&mut self.collection_name).hint_text(tr("Collection name")).desired_width(100.0));
                            if ui.small_button(tr("Save filter")).on_hover_text(tr("Save the current filter as a collection that follows later edits")).clicked() {
                                acts.push(WsAct::SaveCollection);
                            }
                        });
                    });
                });
            });
            ui.separator();
            // right: toolbar, table, inspector
            let right_w = (avail.x - 216.0).max(320.0);
            ui.allocate_ui_with_layout(Vec2::new(right_w, avail.y), Layout::top_down(Align::Min), |ui| {
                self.docs_toolbar(ui, acts);
                let ids = self.visible_ids();
                let insp_w = 320.0_f32.min(right_w * 0.38);
                let table_w = (right_w - insp_w - 24.0).max(240.0);
                ui.horizontal_top(|ui| {
                    ui.allocate_ui_with_layout(Vec2::new(table_w, avail.y - 150.0), Layout::top_down(Align::Min), |ui| {
                        egui::ScrollArea::both().id_salt("ws_table").auto_shrink([false, false]).show(ui, |ui| {
                            egui::Grid::new("ws_doc_grid").striped(true).show(ui, |ui| {
                                let mut hdr = |ui: &mut Ui, label: &str, key: WsSort| {
                                    let arrow = if self.sort == key { if self.sort_asc { " ▲" } else { " ▼" } } else { "" };
                                    if ui.add(egui::Button::new(egui::RichText::new(format!("{}{}", label, arrow)).font(theme::bold(11.5))).frame(false)).clicked() {
                                        acts.push(WsAct::SetSort(key));
                                    }
                                };
                                hdr(ui, tr("Name"), WsSort::Name);
                                hdr(ui, tr("Type"), WsSort::Kind);
                                hdr(ui, tr("Length"), WsSort::Length);
                                hdr(ui, tr("Folder"), WsSort::Folder);
                                hdr(ui, tr("Rev"), WsSort::Revision);
                                hdr(ui, tr("Review"), WsSort::Review);
                                hdr(ui, tr("Updated"), WsSort::Updated);
                                ui.end_row();
                                for id in &ids {
                                    let Some(p) = &self.project else { break };
                                    let Some(d) = p.doc(id) else { continue };
                                    let label = p.display_label(id);
                                    let sel = self.selected.contains(id);
                                    let focused = self.focus.as_deref() == Some(id.as_str());
                                    let text = if focused { egui::RichText::new(label).color(theme::ACCENT_DARK()).strong() } else { egui::RichText::new(label) };
                                    let resp = ui.selectable_label(sel, text);
                                    let clicked = resp.clicked();
                                    let dbl = resp.double_clicked();
                                    if clicked || dbl {
                                        let (ctrl, shift) = ui.input(|i| (i.modifiers.command || i.modifiers.ctrl, i.modifiers.shift));
                                        acts.push(WsAct::ClickRow { id: id.clone(), ctrl, shift });
                                        if dbl {
                                            acts.push(WsAct::OpenDoc(id.clone()));
                                        }
                                    }
                                    ui.label(d.kind.as_str());
                                    ui.label(d.length.map(|n| n.to_string()).unwrap_or_else(|| "—".to_string()));
                                    let fname = d.folder.as_ref().and_then(|f| p.folders.iter().find(|x| &x.id == f)).map(|x| x.name.clone()).unwrap_or_else(|| "—".to_string());
                                    ui.label(fname);
                                    ui.label(d.revision.to_string());
                                    let rcol = match d.review {
                                        ReviewState::Approved => theme::GREEN(),
                                        ReviewState::NeedsChanges => theme::AMBER(),
                                        ReviewState::Unreviewed => theme::TEXT_FAINT(),
                                    };
                                    ui.colored_label(rcol, d.review.label());
                                    let stale = p
                                        .stale
                                        .iter()
                                        .find(|(sid, _)| sid == id)
                                        .map(|(_, r)| match r {
                                            workspace::Refresh::Changed { .. } => format!(" · {}", tr("changed on disk")),
                                            workspace::Refresh::Missing => format!(" · {}", tr("file missing")),
                                            workspace::Refresh::Current => String::new(),
                                        })
                                        .unwrap_or_default();
                                    ui.label(format!("{}{}", fmt_secs(d.updated), stale));
                                    ui.end_row();
                                }
                            });
                            if ids.is_empty() {
                                ui.add_space(6.0);
                                ui.label(egui::RichText::new(tr("No documents match the current filter.")).size(11.5).color(theme::TEXT_MUTED()));
                            }
                        });
                    });
                    ui.separator();
                    ui.allocate_ui_with_layout(Vec2::new(insp_w, avail.y - 150.0), Layout::top_down(Align::Min), |ui| {
                        egui::ScrollArea::vertical().id_salt("ws_inspector").auto_shrink([false, false]).show(ui, |ui| {
                            self.inspector(ui, acts);
                        });
                    });
                });
                self.batch_result_list(ui, acts);
            });
        });
    }

    fn docs_toolbar(&mut self, ui: &mut Ui, acts: &mut Vec<WsAct>) {
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            if ui.add(egui::TextEdit::singleline(&mut self.filter).hint_text(tr("Filter name, note or metadata")).desired_width(150.0)).changed() {
                self.active_collection = None;
            }
            egui::ComboBox::from_id_salt("ws_kind_filter").selected_text(self.kind_filter.map(|k| k.as_str()).unwrap_or(tr("Any type"))).show_ui(ui, |ui| {
                if ui.selectable_label(self.kind_filter.is_none(), tr("Any type")).clicked() {
                    self.kind_filter = None;
                    self.active_collection = None;
                }
                for k in [DocKind::Dna, DocKind::Protein, DocKind::Trace, DocKind::Other] {
                    if ui.selectable_label(self.kind_filter == Some(k), k.as_str()).clicked() {
                        self.kind_filter = Some(k);
                        self.active_collection = None;
                    }
                }
            });
            egui::ComboBox::from_id_salt("ws_rev_filter").selected_text(self.review_filter.map(|r| r.label()).unwrap_or(tr("Any review"))).show_ui(ui, |ui| {
                if ui.selectable_label(self.review_filter.is_none(), tr("Any review")).clicked() {
                    self.review_filter = None;
                    self.active_collection = None;
                }
                for r in [ReviewState::Unreviewed, ReviewState::Approved, ReviewState::NeedsChanges] {
                    if ui.selectable_label(self.review_filter == Some(r), r.label()).clicked() {
                        self.review_filter = Some(r);
                        self.active_collection = None;
                    }
                }
            });
            let fields: Vec<String> = self.project.as_ref().map(|p| p.fields.iter().map(|f| f.key.clone()).collect()).unwrap_or_default();
            if !fields.is_empty() {
                egui::ComboBox::from_id_salt("ws_meta_filter").selected_text(self.meta_key.clone().unwrap_or_else(|| tr("Any field").to_string())).show_ui(ui, |ui| {
                    if ui.selectable_label(self.meta_key.is_none(), tr("Any field")).clicked() {
                        self.meta_key = None;
                        self.active_collection = None;
                    }
                    for f in &fields {
                        if ui.selectable_label(self.meta_key.as_deref() == Some(f.as_str()), f).clicked() {
                            self.meta_key = Some(f.clone());
                            self.active_collection = None;
                        }
                    }
                });
                if self.meta_key.is_some() {
                    ui.add(egui::TextEdit::singleline(&mut self.meta_value).hint_text(tr("contains…")).desired_width(80.0));
                }
            }
        });
        ui.horizontal_wrapped(|ui| {
            if theme::soft_button(ui, tr("Import file…")).clicked() {
                self.import_open = true;
            }
            if theme::soft_button(ui, tr("Import metadata…")).clicked() {
                self.meta_open = true;
            }
            if theme::soft_button(ui, tr("Refresh")).on_hover_text(tr("Check every document against its file")).clicked() {
                acts.push(WsAct::RefreshAll);
            }
            let can_undo = self.project.as_ref().and_then(|p| p.can_undo_meta()).map(|s| s.to_string());
            if ui.add_enabled(can_undo.is_some(), egui::Button::new(tr("Undo last edit"))).on_hover_text(can_undo.unwrap_or_default()).clicked() {
                acts.push(WsAct::UndoMeta);
            }
            ui.add(egui::TextEdit::singleline(&mut self.export_path).hint_text(tr("Export CSV to…")).desired_width(140.0));
            if theme::soft_button(ui, tr("Export CSV")).clicked() {
                acts.push(WsAct::ExportCsv);
            }
        });
        ui.add_space(2.0);
    }

    fn inspector(&mut self, ui: &mut Ui, acts: &mut Vec<WsAct>) {
        let Some(p) = &self.project else { return };
        if self.selected.is_empty() {
            ui.add_space(8.0);
            ui.label(egui::RichText::new(tr("Select a document to inspect it, or several for shared fields and batch actions.")).size(12.0).color(theme::TEXT_MUTED()));
            self.field_defs(ui, acts);
            return;
        }
        if self.selected.len() == 1 {
            let id = self.selected[0].clone();
            let Some(d) = p.doc(&id) else { return };
            ui.add_space(6.0);
            ui.label(egui::RichText::new(p.display_label(&id)).font(theme::bold(14.0)).color(theme::TEXT()));
            ui.label(egui::RichText::new(format!("{} · {}", id, d.kind.as_str())).size(11.5).color(theme::TEXT_MUTED()));
            let folder = d.folder.as_ref().and_then(|f| p.folders.iter().find(|x| &x.id == f)).map(|x| x.name.clone()).unwrap_or_else(|| tr("Unfiled").to_string());
            ui.label(egui::RichText::new(tf("Folder: {} · Revision {} · Length {}", &[&folder, &d.revision.to_string(), &d.length.map(|n| n.to_string()).unwrap_or_else(|| "—".into())])).size(11.5).color(theme::TEXT_MUTED()));
            let (storage, origin) = match &d.storage {
                Storage::Linked { path } => (tf("Linked: {}", &[&path.display().to_string()]), None),
                Storage::Copy { file } => (tf("Project copy: {}", &[file]), d.imported_from.as_ref().map(|x| tf("Imported from {}", &[&x.display().to_string()]))),
            };
            ui.label(egui::RichText::new(storage).size(11.5).color(theme::TEXT_MUTED()));
            if let Some(o) = origin {
                ui.label(egui::RichText::new(o).size(11.5).color(theme::TEXT_FAINT()));
            }
            ui.label(egui::RichText::new(tf("Updated {}", &[&fmt_secs(d.updated)])).size(11.5).color(theme::TEXT_FAINT()));
            if let Some((_, r)) = p.stale.iter().find(|(sid, _)| sid == &id) {
                let msg = match r {
                    workspace::Refresh::Changed { from, to } => tf("Changed on disk: revision {} → {}", &[&from.to_string(), &to.to_string()]),
                    workspace::Refresh::Missing => tr("The file is missing.").to_string(),
                    workspace::Refresh::Current => String::new(),
                };
                ui.colored_label(theme::AMBER(), egui::RichText::new(msg).size(11.5));
            }
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                if theme::soft_button(ui, tr("Open in tab")).clicked() {
                    acts.push(WsAct::OpenDoc(id.clone()));
                }
                if theme::soft_button(ui, tr("Remove from project…")).clicked() {
                    acts.push(WsAct::RemoveSelected);
                }
            });
            theme::hline(ui, theme::BORDER_SOFT());
            ui.label(egui::RichText::new(tr("Review")).font(theme::bold(12.0)).color(theme::TEXT()));
            ui.horizontal_wrapped(|ui| {
                for r in [ReviewState::Unreviewed, ReviewState::Approved, ReviewState::NeedsChanges] {
                    if ui.selectable_label(self.review_state == r, r.label()).clicked() {
                        self.review_state = r;
                    }
                }
            });
            ui.add(egui::TextEdit::singleline(&mut self.review_note).hint_text(tr("Review note")).desired_width(f32::INFINITY));
            if theme::soft_button(ui, tr("Save review")).clicked() {
                acts.push(WsAct::SaveReview { id: id.clone() });
            }
            theme::hline(ui, theme::BORDER_SOFT());
            ui.label(egui::RichText::new(tr("Metadata")).font(theme::bold(12.0)).color(theme::TEXT()));
            if p.fields.is_empty() {
                ui.label(egui::RichText::new(tr("No fields defined yet — add one below.")).size(11.5).color(theme::TEXT_FAINT()));
            }
            let mut vals: Vec<(String, Option<String>, String)> = Vec::new();
            for f in &p.fields {
                let cur = d.metadata.get(&f.key).cloned();
                let shown = match &cur {
                    Some(v) if !f.unit.is_empty() => format!("{} {}", v, f.unit),
                    Some(v) => v.clone(),
                    None => tr("— (missing)").to_string(),
                };
                vals.push((f.key.clone(), cur, shown));
            }
            let field_keys: Vec<String> = p.fields.iter().map(|f| f.key.clone()).collect();
            for (key, cur, shown) in &vals {
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new(format!("{}:", key)).size(11.5).color(theme::TEXT_MUTED()));
                    ui.label(egui::RichText::new(shown).size(11.5).color(if cur.is_some() { theme::TEXT() } else { theme::TEXT_FAINT() }));
                });
            }
            ui.add_space(4.0);
            egui::ComboBox::from_id_salt("ws_edit_field").selected_text(if self.edit_field.is_empty() { tr("Choose field") } else { self.edit_field.as_str() }).show_ui(ui, |ui| {
                for k in &field_keys {
                    if ui.selectable_label(self.edit_field == *k, k).clicked() {
                        self.edit_field = k.clone();
                        self.edit_value = vals.iter().find(|(x, _, _)| x == k).and_then(|(_, c, _)| c.clone()).unwrap_or_default();
                    }
                }
            });
            ui.horizontal(|ui| {
                ui.add(egui::TextEdit::singleline(&mut self.edit_value).hint_text(tr("Value (blank clears)")).desired_width(110.0));
                if ui.add_enabled(!self.edit_field.is_empty(), egui::Button::new(tr("Set"))).clicked() {
                    acts.push(WsAct::SetMeta { id: id.clone(), key: self.edit_field.clone() });
                }
                if ui.add_enabled(!self.edit_field.is_empty(), egui::Button::new(tr("Clear"))).clicked() {
                    acts.push(WsAct::ClearMeta { id: id.clone(), key: self.edit_field.clone() });
                }
            });
            self.field_defs(ui, acts);
        } else {
            let ids = self.selected.clone();
            ui.add_space(6.0);
            ui.label(egui::RichText::new(tf("{} documents selected", &[&ids.len().to_string()])).font(theme::bold(14.0)).color(theme::TEXT()));
            if let Some(f) = &self.focus {
                ui.label(egui::RichText::new(tf("Focused: {}", &[&p.display_label(f)])).size(11.5).color(theme::TEXT_MUTED()));
            }
            theme::hline(ui, theme::BORDER_SOFT());
            ui.label(egui::RichText::new(tr("Shared fields")).font(theme::bold(12.0)).color(theme::TEXT()));
            let docs: Vec<&DocEntry> = ids.iter().filter_map(|i| p.doc(i)).collect();
            let mut lines: Vec<(String, bool)> = Vec::new();
            for f in &p.fields {
                let present = docs.iter().filter(|d| d.metadata.contains_key(&f.key)).count();
                let first = docs.first().and_then(|d| d.metadata.get(&f.key));
                let mixed = docs.iter().any(|d| d.metadata.get(&f.key) != first);
                let text = if present == 0 {
                    format!("{}: {}", f.key, tr("— (missing in all)"))
                } else if mixed {
                    format!("{}: {} ({}/{})", f.key, tr("mixed"), present, docs.len())
                } else {
                    format!("{}: {} ({}/{})", f.key, first.cloned().unwrap_or_default(), present, docs.len())
                };
                lines.push((text, present > 0));
            }
            let field_keys: Vec<String> = p.fields.iter().map(|f| f.key.clone()).collect();
            let has_fields = !p.fields.is_empty();
            for (text, present) in &lines {
                ui.label(egui::RichText::new(text).size(11.5).color(if *present { theme::TEXT() } else { theme::TEXT_FAINT() }));
            }
            if !has_fields {
                ui.label(egui::RichText::new(tr("no fields defined yet")).size(11.5).color(theme::TEXT_FAINT()));
            }
            ui.add_space(4.0);
            ui.label(egui::RichText::new(tr("Batch edit")).font(theme::bold(12.0)).color(theme::TEXT()));
            egui::ComboBox::from_id_salt("ws_batch_field").selected_text(if self.batch_edit.field.is_empty() { tr("Choose field") } else { self.batch_edit.field.as_str() }).show_ui(ui, |ui| {
                for k in &field_keys {
                    if ui.selectable_label(self.batch_edit.field == *k, k).clicked() {
                        self.batch_edit.field = k.clone();
                    }
                }
            });
            ui.horizontal(|ui| {
                ui.add(egui::TextEdit::singleline(&mut self.batch_edit.value).hint_text(tr("Value (blank clears)")).desired_width(100.0));
                let enabled = !self.batch_edit.field.is_empty();
                let label = tf("Apply to {} documents", &[&ids.len().to_string()]);
                if ui.add_enabled(enabled, egui::Button::new(label)).clicked() {
                    acts.push(WsAct::ApplyBatchEdit);
                }
            });
            ui.horizontal(|ui| {
                if theme::soft_button(ui, tr("Export selected CSV")).clicked() {
                    acts.push(WsAct::ExportCsv);
                }
                if theme::soft_button(ui, tr("Remove selected…")).clicked() {
                    acts.push(WsAct::RemoveSelected);
                }
                if theme::soft_button(ui, tr("Clear selection")).clicked() {
                    acts.push(WsAct::ClearSelection);
                }
            });
            self.field_defs(ui, acts);
        }
    }

    fn field_defs(&mut self, ui: &mut Ui, acts: &mut Vec<WsAct>) {
        theme::hline(ui, theme::BORDER_SOFT());
        ui.label(egui::RichText::new(tr("Project fields")).font(theme::bold(12.0)).color(theme::TEXT()));
        let fields = self.project.as_ref().map(|p| p.fields.clone()).unwrap_or_default();
        for f in &fields {
            ui.horizontal(|ui| {
                let unit = if f.unit.is_empty() { String::new() } else { format!(" [{}]", f.unit) };
                let opts = if f.options.is_empty() { String::new() } else { format!(" {{{}}}", f.options.join(", ")) };
                ui.label(egui::RichText::new(format!("{} · {}{}{}", f.key, f.kind.as_str(), unit, opts)).size(11.5).color(theme::TEXT_MUTED()));
                if ui.small_button("×").on_hover_text(tr("Remove field and its values")).clicked() {
                    acts.push(WsAct::RemoveField(f.key.clone()));
                }
            });
        }
        ui.horizontal(|ui| {
            ui.add(egui::TextEdit::singleline(&mut self.new_field_key).hint_text(tr("Field name")).desired_width(80.0));
            egui::ComboBox::from_id_salt("ws_new_field_kind").selected_text(self.new_field_kind.label()).show_ui(ui, |ui| {
                for k in [FieldKind::Text, FieldKind::Number, FieldKind::Date, FieldKind::Category] {
                    if ui.selectable_label(self.new_field_kind == k, k.label()).clicked() {
                        self.new_field_kind = k;
                    }
                }
            });
        });
        ui.horizontal(|ui| {
            if self.new_field_kind == FieldKind::Number {
                ui.add(egui::TextEdit::singleline(&mut self.new_field_unit).hint_text(tr("Unit")).desired_width(70.0));
            }
            if self.new_field_kind == FieldKind::Category {
                ui.add(egui::TextEdit::singleline(&mut self.new_field_options).hint_text(tr("Options, comma separated")).desired_width(150.0));
            }
            if ui.small_button(tr("Add field")).clicked() {
                acts.push(WsAct::AddField);
            }
        });
        ui.add_space(64.0);
    }

    fn batch_result_list(&mut self, ui: &mut Ui, acts: &mut Vec<WsAct>) {
        if let Some(ids) = self.confirm_remove.clone() {
            ui.horizontal(|ui| {
                ui.colored_label(theme::AMBER(), egui::RichText::new(tf("Remove {} document(s) from the project? Their files stay on disk.", &[&ids.len().to_string()])).size(12.0));
                if theme::primary_button(ui, tr("Remove")).clicked() {
                    acts.push(WsAct::ConfirmRemove);
                }
                if theme::soft_button(ui, tr("Cancel")).clicked() {
                    acts.push(WsAct::ClearRemoveConfirm);
                }
            });
        }
        if !self.last_batch.is_empty() {
            let failed = self.last_batch.iter().filter(|r| !r.ok).count();
            ui.label(egui::RichText::new(tf("{} — {} ok, {} skipped or failed", &[&self.last_batch_title, &(self.last_batch.len() - failed).to_string(), &failed.to_string()])).size(11.5).color(theme::TEXT_MUTED()));
            egui::ScrollArea::vertical().id_salt("ws_last_batch").max_height(60.0).show(ui, |ui| {
                for r in self.last_batch.iter().filter(|r| !r.ok) {
                    ui.colored_label(theme::RED(), egui::RichText::new(format!("{}: {}", r.key, r.message)).size(11.5));
                }
            });
            if failed > 0 && self.last_batch_remove && !self.last_remove_failed.is_empty() {
                if ui.small_button(tr("Retry failed")).clicked() {
                    acts.push(WsAct::RetryFailed);
                }
            }
        }
    }
}

impl WorkspaceUi {
    // ---- results view ------------------------------------------------------------------

    fn results_view(&mut self, ui: &mut Ui, acts: &mut Vec<WsAct>) {
        let avail = ui.available_size();
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            egui::ComboBox::from_id_salt("ws_run_op").selected_text(workflow::op_name(&self.run.op).unwrap_or(&self.run.op)).show_ui(ui, |ui| {
                for spec in workflow::OPS {
                    if ui.selectable_label(self.run.op == spec.id, spec.name).clicked() {
                        self.run.op = spec.id.to_string();
                        self.run.params.clear();
                    }
                }
            });
            let docs: Vec<(String, String)> = self.project.as_ref().map(|p| p.docs.iter().filter(|d| d.kind != DocKind::Trace).map(|d| (d.id.clone(), p.display_label(&d.id))).collect()).unwrap_or_default();
            let n_in = workflow::input_count(&self.run.op).unwrap_or(1);
            for i in 0..n_in.min(2) {
                let cur = self.run.inputs[i].clone().and_then(|id| self.project.as_ref().map(|p| p.display_label(&id)));
                egui::ComboBox::from_id_salt(("ws_run_in", i)).selected_text(cur.unwrap_or_else(|| tr("Choose input").to_string())).show_ui(ui, |ui| {
                    for (id, label) in &docs {
                        if ui.selectable_label(self.run.inputs[i].as_deref() == Some(id.as_str()), label).clicked() {
                            self.run.inputs[i] = Some(id.clone());
                        }
                    }
                });
            }
            if let Some(spec) = workflow::op_spec(&self.run.op) {
                for ps in spec.params {
                    let cur = workflow::validate_params(spec.id, &self.run.params).ok().and_then(|v| v.into_iter().find(|(k, _)| k == ps.key).map(|(_, v)| v)).unwrap_or_else(|| ps.default.to_string());
                    ui.label(egui::RichText::new(format!("{}:", ps.label)).size(11.5).color(theme::TEXT_MUTED()));
                    if ps.choices.is_empty() {
                        let mut buf = cur.clone();
                        if ui.add(egui::TextEdit::singleline(&mut buf).desired_width(48.0)).changed() {
                            set_param(&mut self.run.params, ps.key, buf);
                        }
                    } else {
                        egui::ComboBox::from_id_salt(("ws_run_p", ps.key)).selected_text(cur.clone()).show_ui(ui, |ui| {
                            for c in ps.choices {
                                if ui.selectable_label(cur == *c, *c).clicked() {
                                    set_param(&mut self.run.params, ps.key, c.to_string());
                                }
                            }
                        });
                    }
                }
            }
            if theme::primary_button(ui, tr("Run")).clicked() {
                acts.push(WsAct::RunOp);
            }
        });
        theme::hline(ui, theme::BORDER_SOFT());
        ui.horizontal_top(|ui| {
            let list_w = (avail.x * 0.40).clamp(280.0, 520.0);
            ui.allocate_ui_with_layout(Vec2::new(list_w, avail.y - 110.0), Layout::top_down(Align::Min), |ui| {
                egui::ScrollArea::vertical().id_salt("ws_results").auto_shrink([false, false]).show(ui, |ui| {
                    let Some(p) = &self.project else { return };
                    if p.results.is_empty() {
                        ui.label(egui::RichText::new(tr("No results yet — run an operation above. Results are stored in the project and reopen with it.")).size(11.5).color(theme::TEXT_MUTED()));
                    }
                    for r in p.results.iter().rev() {
                        let fresh = p.freshness(r);
                        let is_head = p.result_head(&r.id).map(|h| h.id == r.id).unwrap_or(true);
                        let sel = self.selected_result.as_deref() == Some(r.id.as_str());
                        let title = if is_head { egui::RichText::new(&r.name) } else { egui::RichText::new(format!("{} (superseded)", r.name)).color(theme::TEXT_FAINT()) };
                        if ui.selectable_label(sel, title).clicked() {
                            acts.push(WsAct::SelectResult(r.id.clone()));
                        }
                        ui.horizontal(|ui| {
                            ui.label(egui::RichText::new(format!("{} · {}", r.id, workflow::op_name(&r.op).unwrap_or(&r.op))).size(11.0).color(theme::TEXT_MUTED()));
                            let (fcol, _) = freshness_color(&fresh);
                            ui.colored_label(fcol, egui::RichText::new(fresh.text()).size(11.0));
                        });
                        ui.horizontal(|ui| {
                            let rcol = match r.review {
                                ReviewState::Approved => theme::GREEN(),
                                ReviewState::NeedsChanges => theme::AMBER(),
                                ReviewState::Unreviewed => theme::TEXT_FAINT(),
                            };
                            ui.colored_label(rcol, egui::RichText::new(r.review.label()).size(11.0));
                            ui.label(egui::RichText::new(&r.summary).size(11.0).color(theme::TEXT_MUTED()));
                        });
                        ui.add_space(2.0);
                    }
                });
            });
            ui.separator();
            ui.allocate_ui_with_layout(Vec2::new((avail.x - list_w - 30.0).max(260.0), avail.y - 110.0), Layout::top_down(Align::Min), |ui| {
                egui::ScrollArea::vertical().id_salt("ws_result_detail").auto_shrink([false, false]).show(ui, |ui| {
                    self.result_detail(ui, acts);
                });
            });
        });
    }

    fn result_detail(&mut self, ui: &mut Ui, acts: &mut Vec<WsAct>) {
        let Some(id) = self.selected_result.clone() else {
            ui.label(egui::RichText::new(tr("Select a result to see its provenance, freshness and output.")).size(12.0).color(theme::TEXT_MUTED()));
            return;
        };
        let Some(p) = &self.project else { return };
        let Some(r) = p.results.iter().find(|r| r.id == id) else { return };
        let fresh = p.freshness(r);
        let head = p.result_head(&r.id).map(|h| h.id.clone()).unwrap_or_else(|| r.id.clone());
        let prev = p.result_previous(&r.id).cloned();
        let diff = p.compare_result(&r.id);
        let inputs: Vec<(String, String, u32, String)> = r
            .inputs
            .iter()
            .map(|i| {
                let l = p.display_label(&i.doc_id);
                let label = if l.is_empty() { tf("{} (no longer in the project)", &[&i.doc_id]) } else { l };
                (i.doc_id.clone(), label, i.revision, match p.content_key(&i.doc_id) { Err(_) => tr("source missing").to_string(), Ok(k) if k == i.content_key => tr("content unchanged").to_string(), Ok(_) => tr("content changed since this run").to_string() })
            })
            .collect();
        let has_src: Vec<bool> = r.inputs.iter().map(|i| p.doc(&i.doc_id).is_some()).collect();
        let deps: Vec<(String, String)> = p.results.iter().filter(|x| x.id != r.id && x.inputs.iter().any(|di| r.inputs.iter().any(|ri| ri.doc_id == di.doc_id))).map(|x| (x.id.clone(), x.name.clone())).collect();
        let title = r.name.clone();
        let sub = format!("{} · {} v{}", r.id, r.op, r.op_version);
        let supersedes = r.supersedes.clone();
        let params = r.params.iter().map(|(k, v)| format!("{}={}", k, v)).collect::<Vec<_>>().join("  ");
        let preset = r.preset.clone();
        let head_is_self = head == r.id;
        ui.add_space(6.0);
        ui.label(egui::RichText::new(title).font(theme::bold(15.0)).color(theme::TEXT()));
        ui.label(egui::RichText::new(sub).size(11.5).color(theme::TEXT_MUTED()));
        if !head_is_self {
            ui.colored_label(theme::AMBER(), egui::RichText::new(tf("Superseded by {} — this older revision and its review are kept", &[&head])).size(11.5));
        }
        let (fcol, _) = freshness_color(&fresh);
        ui.colored_label(fcol, egui::RichText::new(fresh.text()).size(12.0));
        if let (Some(s), Some(d)) = (&supersedes, &diff) {
            ui.label(egui::RichText::new(tf("Rerun of {} — {} (previous: {})", &[s.as_str(), if d.output_changed { tr("output changed") } else { tr("output unchanged") }, &d.previous_summary])).size(11.5).color(theme::TEXT_MUTED()));
        }
        ui.add_space(2.0);
        ui.label(egui::RichText::new(tr("Inputs (ordered)")).font(theme::bold(12.0)).color(theme::TEXT()));
        for (i, (doc_id, label, rev, state)) in inputs.iter().enumerate() {
            ui.horizontal_wrapped(|ui| {
                ui.label(egui::RichText::new(format!("{} · revision {} · {}", label, rev, state)).size(11.5));
                if has_src[i] {
                    if ui.small_button(tr("Open source")).clicked() {
                        acts.push(WsAct::OpenDoc(doc_id.clone()));
                    }
                    if ui.small_button(tr("Run report on source")).clicked() {
                        self.run.op = workflow::DOCUMENT_REPORT.to_string();
                        self.run.params.clear();
                        self.run.inputs[0] = Some(doc_id.clone());
                    }
                }
            });
        }
        ui.label(egui::RichText::new(tr("Resolved parameters")).font(theme::bold(12.0)).color(theme::TEXT()));
        ui.label(egui::RichText::new(params).size(11.5).color(theme::TEXT_MUTED()));
        if let Some(pr) = &preset {
            ui.label(egui::RichText::new(tf("Preset: {}", &[pr])).size(11.5).color(theme::TEXT_MUTED()));
        }
        ui.add_space(4.0);
        ui.label(egui::RichText::new(tr("Review decision (separate from freshness)")).font(theme::bold(12.0)).color(theme::TEXT()));
        ui.horizontal_wrapped(|ui| {
            for st in [ReviewState::Unreviewed, ReviewState::Approved, ReviewState::NeedsChanges] {
                if ui.selectable_label(self.result_review == st, st.label()).clicked() {
                    self.result_review = st;
                }
            }
        });
        ui.add(egui::TextEdit::singleline(&mut self.result_note).hint_text(tr("Review note")).desired_width(f32::INFINITY));
        ui.horizontal_wrapped(|ui| {
            if theme::soft_button(ui, tr("Save review")).clicked() {
                acts.push(WsAct::SaveResultReview(id.clone()));
            }
            let stale_now = !fresh.is_current();
            let label = if stale_now { tr("Rerun on current inputs") } else { tr("Rerun") };
            if theme::primary_button(ui, label).clicked() {
                acts.push(WsAct::RerunResult(id.clone()));
            }
            if prev.is_some() {
                ui.checkbox(&mut self.result_show_previous, tr("Compare with previous"));
            }
        });
        if !deps.is_empty() {
            ui.label(egui::RichText::new(tr("Shares inputs with")).font(theme::bold(12.0)).color(theme::TEXT()));
            ui.horizontal_wrapped(|ui| {
                for (did, name) in &deps {
                    if ui.small_button(format!("{} {}", did, name)).clicked() {
                        acts.push(WsAct::SelectResult(did.clone()));
                    }
                }
            });
        }
        theme::hline(ui, theme::BORDER_SOFT());
        if self.result_show_previous {
            if let Some(pr) = &prev {
                ui.label(egui::RichText::new(tf("Previous output ({}):", &[&pr.id])).size(11.5).color(theme::TEXT_MUTED()));
                egui::Frame::NONE.fill(theme::BG_SOFT()).inner_margin(theme::margin(8, 6, 8, 6)).show(ui, |ui| {
                    ui.add(egui::Label::new(egui::RichText::new(&pr.output).monospace().size(11.0)).wrap());
                });
            } else {
                ui.label(egui::RichText::new(tr("This is the first revision of its lineage.")).size(11.5).color(theme::TEXT_MUTED()));
            }
        } else if let Some(r) = p.results.iter().find(|x| x.id == id) {
            egui::Frame::NONE.fill(theme::BG_SOFT()).inner_margin(theme::margin(8, 6, 8, 6)).show(ui, |ui| {
                ui.add(egui::Label::new(egui::RichText::new(&r.output).monospace().size(11.0)).wrap());
            });
        }
    }

    // ---- review view ------------------------------------------------------------------

    fn review_view(&mut self, ui: &mut Ui, acts: &mut Vec<WsAct>) {
        self.refresh_evidence();
        let avail = ui.available_size();
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            ui.add(egui::TextEdit::singleline(&mut self.review.sheet_path).hint_text(tr("Sample sheet CSV (sample, reference, trace)")).desired_width(280.0));
            if theme::soft_button(ui, tr("Preview groupings")).clicked() {
                acts.push(WsAct::LoadSheet);
            }
            if !self.review.sheet_msg.is_empty() {
                ui.label(egui::RichText::new(&self.review.sheet_msg).size(11.5).color(theme::TEXT_MUTED()));
            }
        });
        if !self.review.proposals.is_empty() {
            let ready = self.review.proposals.iter().filter(|p| p.ready()).count();
            let props = self.review.proposals.clone();
            ui.horizontal(|ui| {
                if ui.add_enabled(ready > 0, egui::Button::new(tf("Link {} ready sample(s)", &[&ready.to_string()]))).clicked() {
                    acts.push(WsAct::ApplyProposals);
                }
                ui.label(egui::RichText::new(tr("Existing samples are not overwritten; ambiguous or missing matches need a choice.")).size(11.5).color(theme::TEXT_FAINT()));
            });
            egui::ScrollArea::vertical().id_salt("ws_proposals").max_height(110.0).show(ui, |ui| {
                for pr in &props {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(egui::RichText::new(format!("{}:", pr.sample)).font(theme::bold(11.5)));
                        for (trace, side, m) in [(false, "reference", &pr.reference), (true, "trace", &pr.trace)] {
                            match m {
                                Match::Unique(id) => {
                                    let label = self.project.as_ref().map(|p| p.display_label(id)).unwrap_or_default();
                                    ui.colored_label(theme::GREEN(), egui::RichText::new(format!("{} → {} ({})", side, label, id)).size(11.5));
                                }
                                Match::Ambiguous(ids) => {
                                    ui.colored_label(theme::AMBER(), egui::RichText::new(format!("{} is ambiguous:", side)).size(11.5));
                                    for id in ids {
                                        let label = self.project.as_ref().map(|p| p.display_label(id)).unwrap_or_default();
                                        if ui.small_button(format!("{} ({})", label, id)).clicked() {
                                            acts.push(WsAct::UseCandidate { sample: pr.sample.clone(), trace, id: id.clone() });
                                        }
                                    }
                                }
                                Match::Missing => {
                                    if trace {
                                        ui.label(egui::RichText::new(format!("{}: —", side)).size(11.5).color(theme::TEXT_FAINT()));
                                    } else {
                                        ui.colored_label(theme::RED(), egui::RichText::new(tf("{} not found", &[side])).size(11.5));
                                    }
                                }
                            }
                        }
                        if pr.existing {
                            ui.label(egui::RichText::new(tr("(already linked — skipped)")).size(11.5).color(theme::TEXT_FAINT()));
                        }
                    });
                }
            });
        }
        ui.horizontal_wrapped(|ui| {
            ui.label(egui::RichText::new(tr("Link a sample:")).size(11.5).color(theme::TEXT_MUTED()));
            ui.add(egui::TextEdit::singleline(&mut self.review.new_sample).hint_text(tr("Sample id")).desired_width(80.0));
            let docs: Vec<(String, String)> = self.project.as_ref().map(|p| p.docs.iter().filter(|d| d.kind != DocKind::Trace).map(|d| (d.id.clone(), p.display_label(&d.id))).collect()).unwrap_or_default();
            let traces: Vec<(String, String)> = self.project.as_ref().map(|p| p.docs.iter().filter(|d| d.kind == DocKind::Trace).map(|d| (d.id.clone(), p.display_label(&d.id))).collect()).unwrap_or_default();
            let rcur = self.review.new_ref.as_ref().and_then(|id| self.project.as_ref().map(|p| p.display_label(id)));
            egui::ComboBox::from_id_salt("ws_link_ref").selected_text(rcur.unwrap_or_else(|| tr("Reference").to_string())).show_ui(ui, |ui| {
                for (id, label) in &docs {
                    if ui.selectable_label(self.review.new_ref.as_deref() == Some(id.as_str()), label).clicked() {
                        self.review.new_ref = Some(id.clone());
                    }
                }
            });
            let tcur = self.review.new_trace.as_ref().and_then(|id| self.project.as_ref().map(|p| p.display_label(id)));
            egui::ComboBox::from_id_salt("ws_link_trace").selected_text(tcur.unwrap_or_else(|| tr("Trace").to_string())).show_ui(ui, |ui| {
                for (id, label) in &traces {
                    if ui.selectable_label(self.review.new_trace.as_deref() == Some(id.as_str()), label).clicked() {
                        self.review.new_trace = Some(id.clone());
                    }
                }
            });
            if ui.add_enabled(!self.review.new_sample.trim().is_empty(), egui::Button::new(tr("Link"))).clicked() {
                acts.push(WsAct::LinkSample);
            }
        });
        theme::hline(ui, theme::BORDER_SOFT());
        ui.horizontal_top(|ui| {
            let table_w = (avail.x * 0.46).clamp(320.0, 640.0);
            ui.allocate_ui_with_layout(Vec2::new(table_w, avail.y - 150.0), Layout::top_down(Align::Min), |ui| {
                egui::ScrollArea::vertical().id_salt("ws_review_table").auto_shrink([false, false]).show(ui, |ui| {
                    let Some(p) = &self.project else { return };
                    egui::Grid::new("ws_review_grid").striped(true).show(ui, |ui| {
                        for h in [tr("Sample"), tr("Reference"), tr("Coverage"), tr("Discrep."), tr("Evidence"), tr("Decision")] {
                            ui.label(egui::RichText::new(h).font(theme::bold(11.5)));
                        }
                        ui.end_row();
                        for s in &p.samples {
                            let ev = self.evidence.iter().find(|e| &e.sample == &s.sample);
                            let sel = self.review.selected_sample.as_deref() == Some(s.sample.as_str());
                            if ui.selectable_label(sel, &s.sample).clicked() {
                                acts.push(WsAct::SelectSample(s.sample.clone()));
                            }
                            let ref_text = match (s.reference.is_some(), ev) {
                                (true, Some(e)) => format!("{} r{}", e.reference_label, e.reference_revision.unwrap_or(0)),
                                _ => "—".to_string(),
                            };
                            ui.label(ref_text);
                            ui.label(match (ev.and_then(|e| e.coverage), ev.and_then(|e| e.covered_bases), ev.and_then(|e| e.reference_len)) {
                                (Some(c), Some(n), Some(l)) => format!("{:.0}% ({}/{} bp)", c * 100.0, n, l),
                                _ => "—".to_string(),
                            });
                            ui.label(match ev {
                                Some(e) if e.status.ok() => e.discrepancies.len().to_string(),
                                _ => "—".to_string(),
                            });
                            let (col, text) = match ev.map(|e| e.status) {
                                Some(st) if st.ok() => (theme::GREEN(), tr("Evidence complete")),
                                Some(st) => (theme::RED(), tr(st.label())),
                                None => (theme::TEXT_FAINT(), tr("No evidence")),
                            };
                            ui.colored_label(col, egui::RichText::new(text).size(11.5));
                            ui.label(s.decision.label());
                            ui.end_row();
                        }
                    });
                    if p.samples.is_empty() {
                        ui.add_space(4.0);
                        ui.label(egui::RichText::new(tr("No samples linked yet. Load a sample sheet or link one above.")).size(11.5).color(theme::TEXT_MUTED()));
                    }
                });
            });
            ui.separator();
            ui.allocate_ui_with_layout(Vec2::new((avail.x - table_w - 30.0).max(280.0), avail.y - 150.0), Layout::top_down(Align::Min), |ui| {
                egui::ScrollArea::vertical().id_salt("ws_review_detail").auto_shrink([false, false]).show(ui, |ui| {
                    self.review_detail(ui, acts);
                });
            });
        });
    }

    fn review_detail(&mut self, ui: &mut Ui, acts: &mut Vec<WsAct>) {
        let Some(sample) = self.review.selected_sample.clone() else {
            ui.add_space(8.0);
            ui.label(egui::RichText::new(tr("Select a sample to see its evidence, chromatogram and decision.")).size(12.0).color(theme::TEXT_MUTED()));
            return;
        };
        let Some(p) = &self.project else { return };
        let Some(ev) = self.evidence.iter().find(|e| e.sample == sample).cloned() else { return };
        ui.add_space(6.0);
        ui.label(egui::RichText::new(tf("Sample {}", &[&sample])).font(theme::bold(15.0)).color(theme::TEXT()));
        let ok = ev.status.ok();
        ui.colored_label(if ok { theme::GREEN() } else { theme::RED() }, egui::RichText::new(tr(ev.status.label())).size(12.0));
        if let (Some(cov), Some(cov_n), Some(rlen)) = (ev.coverage, ev.covered_bases, ev.reference_len) {
            ui.label(egui::RichText::new(tf("Coverage {}% = {} of {} reference bp covered by observed read bases", &[&format!("{:.1}", cov * 100.0), &cov_n.to_string(), &rlen.to_string()])).size(11.5).color(theme::TEXT_MUTED()));
        } else {
            ui.label(egui::RichText::new(tr("Coverage: unavailable (no complete evidence)")).size(11.5).color(theme::TEXT_FAINT()));
        }
        if ev.reference.is_some() {
            ui.label(egui::RichText::new(tf("Reference: {} · revision {}{}", &[&ev.reference_label, &ev.reference_revision.unwrap_or(0).to_string(), if ev.reversed { tr(" · reverse-complement read") } else { "" }])).size(11.5).color(theme::TEXT_MUTED()));
        }
        if let Some(t) = &ev.trace {
            ui.label(egui::RichText::new(tf("Trace: {}", &[&ev.trace_label])).size(11.5).color(theme::TEXT_MUTED()));
            if self.review.trace_for.as_deref() != Some(t.as_str()) {
                self.review.trace_for = Some(t.clone());
                self.review.trace_doc = p.content_path(t).and_then(|path| genecraft::samples::load_file(&path, 0).ok());
            }
        }
        if ok {
            ui.horizontal_wrapped(|ui| {
                if theme::soft_button(ui, tr("◀ Previous")).clicked() && !ev.discrepancies.is_empty() {
                    let cur = self.review.selected_disc.unwrap_or(0);
                    let next = if cur == 0 { ev.discrepancies.len() - 1 } else { cur - 1 };
                    acts.push(WsAct::SelectDisc(Some(next)));
                }
                if theme::soft_button(ui, tr("Next ▶")).clicked() && !ev.discrepancies.is_empty() {
                    let cur = self.review.selected_disc.map(|c| c + 1).unwrap_or(0);
                    acts.push(WsAct::SelectDisc(Some(cur.min(ev.discrepancies.len() - 1))));
                }
                ui.label(egui::RichText::new(tf("{} discrepancy(ies)", &[&ev.discrepancies.len().to_string()])).size(11.5).color(theme::TEXT_MUTED()));
            });
            for (i, d) in ev.discrepancies.iter().enumerate() {
                let sel = self.review.selected_disc == Some(i);
                if ui.selectable_label(sel, format!("ref {} {} → read {} (read pos {})", d.ref_pos + 1, d.ref_base as char, d.read_base as char, d.read_pos + 1)).clicked() {
                    acts.push(WsAct::SelectDisc(Some(i)));
                }
            }
            let focus_disc = self.review.selected_disc.and_then(|i| ev.discrepancies.get(i)).cloned();
            let focus_col = focus_disc.as_ref().and_then(|d| ev.columns.iter().position(|c| c.ref_pos == Some(d.ref_pos))).or_else(|| ev.columns.iter().position(|c| c.read_pos.is_some()));
            if let Some(fc) = focus_col {
                let (lo, hi) = (fc.saturating_sub(12), (fc + 13).min(ev.columns.len()));
                let mut rows: [Vec<char>; 3] = [Vec::new(), Vec::new(), Vec::new()];
                let mut cols: Vec<Color32> = Vec::new();
                for c in &ev.columns[lo..hi] {
                    rows[0].push(if c.ref_base == b'-' { '-' } else { c.ref_base as char });
                    rows[2].push(if c.read_base == b'-' { '-' } else { c.read_base as char });
                    let is_disc = focus_disc.as_ref().map(|d| c.ref_pos == Some(d.ref_pos)).unwrap_or(false);
                    rows[1].push(if is_disc { '^' } else if c.ref_base == c.read_base && c.ref_base != b'-' { '|' } else { ' ' });
                    cols.push(if is_disc { theme::RED() } else if c.ref_base == b'-' || c.read_base == b'-' { theme::AMBER() } else { theme::TEXT() });
                }
                ui.add_space(2.0);
                for (ri, label) in [(0usize, tr("ref ")), (1, "    "), (2, tr("read"))] {
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new(label).monospace().size(11.0).color(theme::TEXT_FAINT()));
                        for (i, ch) in rows[ri].iter().enumerate() {
                            ui.label(egui::RichText::new(ch.to_string()).monospace().size(11.5).color(cols[i]));
                        }
                    });
                }
            }
            let at_read: Option<(usize, bool)> = match &focus_disc {
                Some(d) => Some((d.read_pos, true)),
                None => focus_col.and_then(|fc| ev.columns.get(fc).and_then(|c| c.read_pos.map(|rp| (rp, false)))),
            };
            if let (Some((rp, highlight)), Some(tdoc)) = (at_read, self.review.trace_doc.clone()) {
                draw_trace_strip(ui, &tdoc, rp, highlight);
                ui.label(egui::RichText::new(tf("Chromatogram around read base {} (5'→3' of the read)", &[&(rp + 1).to_string()])).size(11.0).color(theme::TEXT_FAINT()));
            }
            ui.horizontal(|ui| {
                ui.add(egui::TextEdit::singleline(&mut self.review.ref_pos_input).hint_text(tr("Reference position (1-based)")).desired_width(130.0));
                if theme::soft_button(ui, tr("Locate")).clicked() {
                    acts.push(WsAct::LocateRef);
                }
            });
            if !self.review.locate_msg.is_empty() {
                ui.colored_label(theme::AMBER(), egui::RichText::new(&self.review.locate_msg).size(11.5));
            }
        }
        ui.add_space(4.0);
        ui.label(egui::RichText::new(tr("Reviewer decision")).font(theme::bold(12.0)).color(theme::TEXT()));
        ui.horizontal_wrapped(|ui| {
            for st in [ReviewState::Unreviewed, ReviewState::Approved, ReviewState::NeedsChanges] {
                if ui.selectable_label(self.review_state == st, st.label()).clicked() {
                    self.review_state = st;
                }
            }
        });
        ui.add(egui::TextEdit::singleline(&mut self.review.note).hint_text(tr("Review note")).desired_width(f32::INFINITY));
        ui.horizontal_wrapped(|ui| {
            if theme::soft_button(ui, tr("Save decision")).clicked() {
                acts.push(WsAct::SaveDecision);
            }
            ui.add(egui::TextEdit::singleline(&mut self.review.report_path).hint_text(tr("Review report to…")).desired_width(130.0));
            if theme::soft_button(ui, tr("Export report")).clicked() {
                acts.push(WsAct::ExportReport);
            }
        });
        if !self.review.report_msg.is_empty() {
            ui.label(egui::RichText::new(&self.review.report_msg).size(11.5).color(theme::TEXT_MUTED()));
        }
        if !ok {
            ui.label(egui::RichText::new(tr("Missing or unreadable evidence never counts as a passing result.")).size(11.5).color(theme::TEXT_FAINT()));
        }
    }

    // ---- presets view ------------------------------------------------------------------

    fn presets_view(&mut self, ui: &mut Ui, acts: &mut Vec<WsAct>) {
        let avail = ui.available_size();
        ui.add_space(6.0);
        ui.horizontal_top(|ui| {
            let left_w = (avail.x * 0.48).clamp(300.0, 640.0);
            ui.allocate_ui_with_layout(Vec2::new(left_w, avail.y - 20.0), Layout::top_down(Align::Min), |ui| {
                egui::ScrollArea::vertical().id_salt("ws_presets").auto_shrink([false, false]).show(ui, |ui| {
                    theme::section_title(ui, tr("Presets"));
                    let presets: Vec<Preset> = self.project.as_ref().map(|p| p.presets.clone()).unwrap_or_default();
                    if presets.is_empty() {
                        ui.label(egui::RichText::new(tr("No presets yet — configure an operation on the right and save it.")).size(11.5).color(theme::TEXT_MUTED()));
                    }
                    for pr in &presets {
                        ui.horizontal(|ui| {
                            ui.label(egui::RichText::new(format!("{}  v{}", pr.name, pr.version)).font(theme::bold(12.5)));
                            if ui.small_button(tr("Edit")).clicked() {
                                acts.push(WsAct::EditPreset(pr.id.clone()));
                            }
                            if ui.small_button(tr("Delete")).clicked() {
                                acts.push(WsAct::DeletePreset(pr.id.clone()));
                            }
                        });
                        ui.label(egui::RichText::new(format!("{} · {} · {}", pr.id, workflow::op_name(&pr.op).unwrap_or(&pr.op), pr.params.iter().map(|(k, v)| format!("{}={}", k, v)).collect::<Vec<_>>().join(" "))).size(11.0).color(theme::TEXT_MUTED()));
                    }
                    ui.add_space(6.0);
                    theme::section_title(ui, tr("Run a preset on several documents"));
                    let docs: Vec<(String, String)> = self.project.as_ref().map(|p| p.docs.iter().filter(|d| d.kind != DocKind::Trace).map(|d| (d.id.clone(), p.display_label(&d.id))).collect()).unwrap_or_default();
                    for (id, label) in &docs {
                        let mut on = self.preset.targets.contains(id);
                        if ui.checkbox(&mut on, label).changed() {
                            acts.push(WsAct::ToggleTarget(id.clone()));
                        }
                    }
                    ui.horizontal(|ui| {
                        ui.add(egui::TextEdit::singleline(&mut self.preset.batch_name).hint_text(tr("Batch name (optional)")).desired_width(130.0));
                        let ready = self.preset.edit_id.is_some() && !self.preset.targets.is_empty() && self.worker.is_none();
                        if ui.add_enabled(ready, egui::Button::new(tf("Start batch ({} documents)", &[&self.preset.targets.len().to_string()]))).clicked() {
                            acts.push(WsAct::StartBatch);
                        }
                    });
                    ui.add_space(6.0);
                    theme::section_title(ui, tr("Batches"));
                    let batches: Vec<Batch> = self.project.as_ref().map(|p| p.batches.clone()).unwrap_or_default();
                    let running = self.worker.as_ref().map(|w| w.batch_id.clone());
                    for b in batches.iter().rev() {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(egui::RichText::new(tf("{} ({}) · {} · {}", &[&b.name, &b.id, &b.preset, if b.open { tr("open") } else { tr("finished") }])).font(theme::bold(12.0)));
                            if b.open {
                                let is_running = running.as_deref() == Some(b.id.as_str());
                                if !is_running {
                                    let n = b.unfinished().len();
                                    if ui.small_button(tf("Retry unfinished ({})", &[&n.to_string()])).clicked() {
                                        acts.push(WsAct::RetryBatch(b.id.clone()));
                                    }
                                }
                                if is_running && ui.small_button(tr("Cancel")).clicked() {
                                    acts.push(WsAct::CancelBatch(b.id.clone()));
                                }
                            }
                        });
                        ui.label(egui::RichText::new(format!("{} · {}", workflow::op_name(&b.op).unwrap_or(&b.op), b.params.iter().map(|(k, v)| format!("{}={}", k, v)).collect::<Vec<_>>().join(" "))).size(11.0).color(theme::TEXT_MUTED()));
                        for (doc, st) in &b.items {
                            let label = self.project.as_ref().map(|p| p.display_label(doc)).filter(|l| !l.is_empty()).unwrap_or_else(|| doc.clone());
                            let (col, text) = match st {
                                BatchItemState::Pending => (theme::TEXT_MUTED(), tr("pending").to_string()),
                                BatchItemState::Cancelled => (theme::AMBER(), tr("cancelled").to_string()),
                                BatchItemState::Failed(m) => (theme::RED(), tf("failed: {}", &[m.as_str()])),
                                BatchItemState::Done(rid) => (theme::GREEN(), tf("done → {}", &[rid])),
                            };
                            ui.horizontal_wrapped(|ui| {
                                ui.label(egui::RichText::new(format!("  {} ({})", label, doc)).size(11.5));
                                ui.colored_label(col, egui::RichText::new(text).size(11.5));
                                if let BatchItemState::Done(rid) = st {
                                    if ui.small_button(tr("Show result")).clicked() {
                                        acts.push(WsAct::SelectResult(rid.clone()));
                                        self.view = WsView::Results;
                                    }
                                }
                            });
                        }
                        ui.add_space(4.0);
                    }
                });
            });
            ui.separator();
            ui.allocate_ui_with_layout(Vec2::new((avail.x - left_w - 30.0).max(260.0), avail.y - 20.0), Layout::top_down(Align::Min), |ui| {
                egui::ScrollArea::vertical().id_salt("ws_preset_edit").auto_shrink([false, false]).show(ui, |ui| {
                    theme::section_title(ui, if self.preset.edit_id.is_some() { tr("Edit preset") } else { tr("New preset") });
                    ui.add(egui::TextEdit::singleline(&mut self.preset.name).hint_text(tr("Preset name")).desired_width(220.0));
                    egui::ComboBox::from_id_salt("ws_preset_op").selected_text(workflow::op_name(&self.preset.op).unwrap_or(&self.preset.op)).show_ui(ui, |ui| {
                        for spec in workflow::OPS {
                            if spec.inputs == 1 && ui.selectable_label(self.preset.op == spec.id, spec.name).clicked() {
                                self.preset.op = spec.id.to_string();
                                self.preset.params.clear();
                            }
                        }
                    });
                    if let Some(spec) = workflow::op_spec(&self.preset.op) {
                        ui.label(egui::RichText::new(format!("{} · {}", spec.input_hint, tr("runs on one document per batch item"))).size(11.0).color(theme::TEXT_MUTED()));
                        for ps in spec.params {
                            let cur = workflow::validate_params(spec.id, &self.preset.params).ok().and_then(|v| v.into_iter().find(|(k, _)| k == ps.key).map(|(_, v)| v)).unwrap_or_else(|| ps.default.to_string());
                            ui.horizontal(|ui| {
                                ui.label(egui::RichText::new(format!("{}:", ps.label)).size(11.5).color(theme::TEXT_MUTED()));
                                if ps.choices.is_empty() {
                                    let mut buf = cur.clone();
                                    if ui.add(egui::TextEdit::singleline(&mut buf).desired_width(60.0)).changed() {
                                        set_param(&mut self.preset.params, ps.key, buf);
                                    }
                                } else {
                                    egui::ComboBox::from_id_salt(("ws_preset_p", ps.key)).selected_text(cur.clone()).show_ui(ui, |ui| {
                                        for c in ps.choices {
                                            if ui.selectable_label(cur == *c, *c).clicked() {
                                                set_param(&mut self.preset.params, ps.key, c.to_string());
                                            }
                                        }
                                    });
                                }
                            });
                        }
                    }
                    ui.horizontal(|ui| {
                        if theme::primary_button(ui, tr("Save preset")).clicked() {
                            acts.push(WsAct::SavePreset);
                        }
                        if self.preset.edit_id.is_some() && theme::soft_button(ui, tr("New preset")).clicked() {
                            self.preset.edit_id = None;
                            self.preset.name.clear();
                            self.preset.params.clear();
                            self.preset.msg.clear();
                        }
                    });
                    if !self.preset.msg.is_empty() {
                        ui.label(egui::RichText::new(&self.preset.msg).size(11.5).color(theme::TEXT_MUTED()));
                    }
                    ui.add_space(6.0);
                    ui.label(egui::RichText::new(tr("A later preset edit bumps its version; earlier runs and batches keep the resolved parameters they were executed with.")).size(11.0).color(theme::TEXT_FAINT()));
                });
            });
        });
    }
}

fn set_param(params: &mut Vec<(String, String)>, key: &str, value: String) {
    if let Some(p) = params.iter_mut().find(|(k, _)| k == key) {
        p.1 = value;
    } else {
        params.push((key.to_string(), value));
    }
}

fn freshness_color(f: &Freshness) -> (Color32, &'static str) {
    match f {
        Freshness::Current => (theme::GREEN(), "Current"),
        Freshness::Stale(_) | Freshness::MissingSource(_) => (theme::RED(), "Stale"),
    }
}

/// Compact date (`YYYY-MM-DD`, UTC) for table cells; 0 shows a dash.
fn fmt_secs(secs: u64) -> String {
    if secs == 0 {
        return "—".to_string();
    }
    let days = secs / 86_400;
    let (mut y, mut d) = (1970u32, days);
    loop {
        let leap = (y % 4 == 0 && y % 100 != 0) || y % 400 == 0;
        let yd = if leap { 366 } else { 365 };
        if d >= yd {
            d -= yd;
            y += 1;
        } else {
            break;
        }
    }
    let leap = (y % 4 == 0 && y % 100 != 0) || y % 400 == 0;
    let months = [31u64, if leap { 29 } else { 28 }, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
    let mut m = 0usize;
    while m < 12 && d >= months[m] {
        d -= months[m];
        m += 1;
    }
    format!("{:04}-{:02}-{:02}", y, m + 1, d + 1)
}

/// The review report: evidence, revisions and reviewer decisions for every linked sample.
pub fn review_report(p: &Project) -> String {
    let mut out = String::new();
    out.push_str(&format!("GeneCraft review report\nProject: {}\n", p.name));
    out.push_str("Coverage is the number of reference positions covered by an observed read base divided by the full reference length.\nMissing or unreadable evidence is reported as unavailable, never as passing.\n\n");
    for ev in review::evaluate_all(p) {
        let sample = p.samples.iter().find(|s| s.sample == ev.sample);
        out.push_str(&format!("Sample: {}\n", ev.sample));
        out.push_str(&format!("  Reference: {} (revision {})\n", if ev.reference_label.is_empty() { "—" } else { &ev.reference_label }, ev.reference_revision.unwrap_or(0)));
        out.push_str(&format!("  Trace: {}\n", if ev.trace_label.is_empty() { "—" } else { &ev.trace_label }));
        out.push_str(&format!("  Evidence: {}\n", ev.status.label()));
        match (ev.coverage, ev.covered_bases, ev.reference_len) {
            (Some(c), Some(n), Some(l)) => out.push_str(&format!("  Coverage: {:.1}% ({} of {} bp){}\n", c * 100.0, n, l, if ev.reversed { " — reverse-complement read" } else { "" })),
            _ => out.push_str("  Coverage: unavailable\n"),
        }
        if !ev.discrepancies.is_empty() {
            let list: Vec<String> = ev.discrepancies.iter().map(|d| format!("ref {} {}→{} (read pos {})", d.ref_pos + 1, d.ref_base as char, d.read_base as char, d.read_pos + 1)).collect();
            out.push_str(&format!("  Discrepancies ({}): {}\n", list.len(), list.join(", ")));
        } else if ev.status.ok() {
            out.push_str("  Discrepancies: 0\n");
        }
        if let Some(s) = sample {
            out.push_str(&format!("  Decision: {}{}\n", s.decision.label(), if s.note.is_empty() { String::new() } else { format!(" — {}", s.note) }));
        }
        out.push('\n');
    }
    out
}

/// Draw the chromatogram of the trace document around one called base (4 dye channels).
fn draw_trace_strip(ui: &mut Ui, doc: &DnaDoc, read_pos: usize, highlight: bool) {
    let w = ui.available_width().clamp(120.0, 520.0);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, 92.0), Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 4.0, theme::BG_SOFT());
    let Some(t) = &doc.trace else {
        painter.text(rect.center(), Align2::CENTER_CENTER, tr("No chromatogram data"), FontId::proportional(12.0), theme::TEXT_MUTED());
        return;
    };
    if t.peaks.len() != t.bases.len() || read_pos >= t.peaks.len() || t.samples < 2 {
        return;
    }
    let p0 = t.peaks[read_pos];
    let lo_base = read_pos.saturating_sub(5);
    let hi_base = (read_pos + 5).min(t.peaks.len() - 1);
    let half = ((t.peaks[hi_base].saturating_sub(t.peaks[lo_base])) / 2).max(16);
    let s0 = p0.saturating_sub(half);
    let s1 = (p0 + half).min(t.samples - 1);
    if s1 <= s0 {
        return;
    }
    let cols = [theme::GREEN(), theme::ACCENT(), theme::AMBER(), theme::RED()];
    let n = (s1 - s0).min(240).max(2);
    for (k, col) in cols.iter().enumerate() {
        let ch = &t.channels[k];
        let mut pts: Vec<Pos2> = Vec::with_capacity(n + 1);
        for i in 0..=n {
            let s = s0 + (s1 - s0) * i / n;
            let v = ch.get(s).copied().unwrap_or(0.0).clamp(0.0, 1.0);
            let x = rect.left() + rect.width() * (i as f32 / n as f32);
            let y = rect.bottom() - 4.0 - v * (rect.height() - 18.0);
            pts.push(Pos2::new(x, y));
        }
        painter.add(egui::Shape::line(pts, Stroke::new(1.2, *col)));
    }
    let x = rect.left() + rect.width() * ((p0 - s0) as f32 / (s1 - s0) as f32);
    let line_col = if highlight { theme::RED() } else { theme::ACCENT() };
    painter.line_segment([Pos2::new(x, rect.top() + 2.0), Pos2::new(x, rect.bottom() - 2.0)], Stroke::new(1.5, line_col));
    painter.text(Pos2::new(x, rect.top() + 1.0), Align2::CENTER_TOP, (t.bases[read_pos] as char).to_string(), FontId::monospace(11.0), theme::TEXT());
}
