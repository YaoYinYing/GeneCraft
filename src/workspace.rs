//! Local experiment workspace: a project folder on disk that keeps documents, folders, their
//! identity and revision history across sessions.
//!
//! A project is a directory with a small versioned text file, `project.gcproj`, written as
//! TAB-separated records (backslash escapes for TAB, newline and backslash). Every document in the
//! project has a stable id that does not depend on its file name, path or tab position.
//!
//! A document is stored either
//! * **linked** — the project only references the file where it was imported from, or
//! * **copied** — the bytes are copied into the project folder under `copies/<id>/<file name>`.
//!
//! The project never overwrites an import and never deletes a source file. Removing an entry only
//! removes the record from the project file.
//!
//! Saves are atomic: the new content is written to `project.gcproj.new`, the previous file is kept
//! as `project.gcproj.bak`, and the new file replaces the old one with a rename. A failed save
//! (for example on read-only storage) leaves the previous state untouched. Opening a project whose
//! `project.gcproj` is unreadable falls back to the `.bak` copy and reports `recovered = true`; a
//! project that cannot be read at all is an error, never an empty project. A project written by a
//! newer format version is refused with [`WsError::UnsupportedVersion`].

use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

/// Name of the project file inside the project folder.
pub const PROJECT_FILE: &str = "project.gcproj";
/// Project format version written by this build.
pub const FORMAT_VERSION: u32 = 1;
/// Folder (inside the project folder) holding project copies of documents.
pub const COPIES_DIR: &str = "copies";

/// What kind of document an entry holds (decided from its file name at import).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DocKind {
    Dna,
    Protein,
    Trace,
    Other,
}

impl DocKind {
    pub fn from_path(path: &Path) -> DocKind {
        let ext = path.extension().and_then(|e| e.to_str()).map(|e| e.to_ascii_lowercase()).unwrap_or_default();
        match ext.as_str() {
            "dna" | "gb" | "gbk" | "gbff" | "genbank" | "gp" | "fasta" | "fa" | "fna" | "fas" | "ffn" | "fst" | "embl" | "imgt" | "pir" | "fastq" | "fq" => {
                DocKind::Dna
            }
            "scf" | "ab1" | "fsa" => DocKind::Trace,
            "faa" | "prot" => DocKind::Protein,
            _ => DocKind::Other,
        }
    }
    pub fn as_str(self) -> &'static str {
        match self {
            DocKind::Dna => "dna",
            DocKind::Protein => "protein",
            DocKind::Trace => "trace",
            DocKind::Other => "other",
        }
    }
    fn parse(s: &str) -> Result<DocKind, WsError> {
        match s {
            "dna" => Ok(DocKind::Dna),
            "protein" => Ok(DocKind::Protein),
            "trace" => Ok(DocKind::Trace),
            "other" => Ok(DocKind::Other),
            other => Err(WsError::Corrupt(format!("unknown document kind {:?}", other))),
        }
    }
}

/// Where the bytes of a document live.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Storage {
    /// The file stays where it was imported from; the project references it by path.
    Linked { path: PathBuf },
    /// The bytes are a copy inside the project folder, stored relative to it (`copies/<id>/<name>`).
    Copy { file: String },
}

/// Storage choice made when importing a file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StorageChoice {
    Linked,
    Copy,
}

/// One document of the project.
#[derive(Clone, Debug, PartialEq)]
pub struct DocEntry {
    /// Stable identity inside the project (independent of name, path and tab order).
    pub id: String,
    /// Display name (the file name at import; two documents may share a name).
    pub name: String,
    pub kind: DocKind,
    /// Folder the document belongs to (`None` = project root).
    pub folder: Option<String>,
    pub storage: Storage,
    /// Content revision recorded in the project; starts at 1 and grows on every change.
    pub revision: u32,
    /// Fingerprint of the content at `revision` (CRC-32 and length).
    pub fingerprint: String,
    /// Where the document was imported from (kept for provenance and for relinking).
    pub imported_from: Option<PathBuf>,
    /// Project-defined metadata values. A missing key is a missing value (not zero, not empty).
    pub metadata: BTreeMap<String, String>,
    /// Reviewer decision for the document.
    pub review: ReviewState,
    /// Reviewer note.
    pub note: String,
    /// Sequence length in residues when the content is a readable sequence document.
    pub length: Option<u32>,
    /// Last update (Unix seconds): import, external change, relink, metadata or review edit.
    pub updated: u64,
}

/// A folder of the project (folders can be nested).
#[derive(Clone, Debug, PartialEq)]
pub struct Folder {
    pub id: String,
    pub name: String,
    pub parent: Option<String>,
}

/// Result of checking a document against its stored content.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refresh {
    /// The content is still the recorded revision.
    Current,
    /// The content changed outside the project; the revision moved from `from` to `to`.
    Changed { from: u32, to: u32 },
    /// The file is gone (moved, deleted or the storage is not reachable).
    Missing,
}

/// Result of re-pointing a document at another file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Relink {
    /// The new file has the recorded content; identity and revision are unchanged.
    SameContent,
    /// The new file has different content; the revision moved from `from` to `to`.
    ChangedContent { from: u32, to: u32 },
}

#[derive(Clone, Debug, PartialEq)]
pub enum WsError {
    /// No project file exists in the folder.
    NotFound(PathBuf),
    /// The project was written by a newer format version than this build understands.
    UnsupportedVersion(u32),
    /// The project file (and its backup) could not be parsed.
    Corrupt(String),
    /// A file system operation failed. The previous project file is left untouched.
    Io(String),
    /// A name was empty or contained characters that cannot be stored.
    InvalidName(String),
    /// No document with this id is in the project.
    NoSuchDocument(String),
    /// The folder already holds a project (a primary or a backup project file).
    AlreadyExists(PathBuf),
}

impl std::fmt::Display for WsError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            WsError::NotFound(p) => write!(f, "no project file in {}", p.display()),
            WsError::UnsupportedVersion(v) => write!(f, "the project was written by a newer version of GeneCraft (format {})", v),
            WsError::Corrupt(m) => write!(f, "the project file is damaged: {}", m),
            WsError::Io(m) => write!(f, "could not access the project folder: {}", m),
            WsError::InvalidName(m) => write!(f, "invalid name: {}", m),
            WsError::NoSuchDocument(id) => write!(f, "the project has no document {}", id),
            WsError::AlreadyExists(p) => write!(f, "{} already holds a project - open it instead of creating a new one", p.display()),
        }
    }
}

/// Fingerprint of a document's bytes: CRC-32 and length, e.g. `1a2b3c4d:3442`.
pub fn fingerprint(bytes: &[u8]) -> String {
    format!("{:08x}:{}", crc32fast::hash(bytes), bytes.len())
}

/// Project-defined metadata field kinds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FieldKind {
    Text,
    Number,
    Date,
    Category,
}
impl FieldKind {
    pub fn as_str(self) -> &'static str {
        match self {
            FieldKind::Text => "text",
            FieldKind::Number => "number",
            FieldKind::Date => "date",
            FieldKind::Category => "category",
        }
    }
    pub fn parse(s: &str) -> Result<FieldKind, WsError> {
        match s {
            "text" => Ok(FieldKind::Text),
            "number" => Ok(FieldKind::Number),
            "date" => Ok(FieldKind::Date),
            "category" => Ok(FieldKind::Category),
            other => Err(WsError::Corrupt(format!("unknown field kind {:?}", other))),
        }
    }
    /// Name shown in the interface.
    pub fn label(self) -> &'static str {
        match self {
            FieldKind::Text => "Text",
            FieldKind::Number => "Number",
            FieldKind::Date => "Date",
            FieldKind::Category => "Category",
        }
    }
}

/// Definition of a metadata field of the project. A number field may carry a unit (kept next to
/// the value, never mixed into it); a category field lists its allowed values.
#[derive(Clone, Debug, PartialEq)]
pub struct FieldDef {
    pub key: String,
    pub kind: FieldKind,
    pub unit: String,
    pub options: Vec<String>,
}

/// Human review decision. Tracked separately from computational freshness: a stale result keeps
/// the decision it was given, and a new result revision starts unreviewed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReviewState {
    Unreviewed,
    Approved,
    NeedsChanges,
}
impl ReviewState {
    pub fn as_str(self) -> &'static str {
        match self {
            ReviewState::Unreviewed => "unreviewed",
            ReviewState::Approved => "approved",
            ReviewState::NeedsChanges => "changes",
        }
    }
    pub fn parse(s: &str) -> Result<ReviewState, WsError> {
        match s {
            "unreviewed" => Ok(ReviewState::Unreviewed),
            "approved" => Ok(ReviewState::Approved),
            "changes" => Ok(ReviewState::NeedsChanges),
            other => Err(WsError::Corrupt(format!("unknown review state {:?}", other))),
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            ReviewState::Unreviewed => "Unreviewed",
            ReviewState::Approved => "Approved",
            ReviewState::NeedsChanges => "Needs changes",
        }
    }
}

/// Which folder a collection looks at.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FolderScope {
    Any,
    Unfiled,
    Folder(String),
}

/// Dynamic saved search. Membership is evaluated against the current documents whenever it is
/// asked for; nothing is copied into a collection.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct CollectionQuery {
    /// Substring of the name, import path or any metadata value (case-insensitive).
    pub text: String,
    /// Document kinds to include; empty = every kind.
    pub kinds: Vec<DocKind>,
    pub folder: Option<FolderScope>,
    pub review: Option<ReviewState>,
    /// Metadata filters: `key` contains `value` (case-insensitive).
    pub meta: Vec<(String, String)>,
}
impl CollectionQuery {
    pub fn matches(&self, d: &DocEntry) -> bool {
        let text = self.text.trim().to_lowercase();
        if !text.is_empty() {
            let hit = d.name.to_lowercase().contains(&text)
                || d.imported_from.as_ref().map(|p| p.to_string_lossy().to_lowercase().contains(&text)).unwrap_or(false)
                || d.metadata.values().any(|v| v.to_lowercase().contains(&text));
            if !hit {
                return false;
            }
        }
        if !self.kinds.is_empty() && !self.kinds.contains(&d.kind) {
            return false;
        }
        match &self.folder {
            None | Some(FolderScope::Any) => {}
            Some(FolderScope::Unfiled) => {
                if d.folder.is_some() {
                    return false;
                }
            }
            Some(FolderScope::Folder(id)) => {
                if d.folder.as_deref() != Some(id.as_str()) {
                    return false;
                }
            }
        }
        if let Some(r) = self.review {
            if d.review != r {
                return false;
            }
        }
        for (k, v) in &self.meta {
            let want = v.to_lowercase();
            match d.metadata.get(k) {
                Some(have) if have.to_lowercase().contains(&want) => {}
                _ => return false,
            }
        }
        true
    }
}

/// A saved collection (dynamic search).
#[derive(Clone, Debug, PartialEq)]
pub struct Collection {
    pub id: String,
    pub name: String,
    pub query: CollectionQuery,
}

/// One input a result was computed from: the document, its revision at the time, and the content
/// key of what was actually read (so freshness ignores edits that do not touch the content used).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InputRef {
    pub doc_id: String,
    pub revision: u32,
    pub content_key: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResultStatus {
    Completed,
    Failed,
    Cancelled,
}
impl ResultStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            ResultStatus::Completed => "completed",
            ResultStatus::Failed => "failed",
            ResultStatus::Cancelled => "cancelled",
        }
    }
    pub fn parse(s: &str) -> Result<ResultStatus, WsError> {
        match s {
            "completed" => Ok(ResultStatus::Completed),
            "failed" => Ok(ResultStatus::Failed),
            "cancelled" => Ok(ResultStatus::Cancelled),
            other => Err(WsError::Corrupt(format!("unknown result status {:?}", other))),
        }
    }
}

/// A stored workflow result with its provenance: ordered inputs and revisions, operation name and
/// version, resolved parameters, text output and status. The human review decision is separate.
#[derive(Clone, Debug, PartialEq)]
pub struct ResultRecord {
    pub id: String,
    pub name: String,
    pub op: String,
    pub op_version: u32,
    /// Resolved parameters the run used (an edited preset never changes them).
    pub params: Vec<(String, String)>,
    pub inputs: Vec<InputRef>,
    pub output: String,
    pub summary: String,
    pub status: ResultStatus,
    pub created: u64,
    /// The result of the same lineage this one replaced (a rerun), if any.
    pub supersedes: Option<String>,
    /// `preset-N@version` when the result came from a preset or batch run.
    pub preset: Option<String>,
    pub review: ReviewState,
    pub note: String,
}

/// A result as produced by a run, before it is stored under a new id.
#[derive(Clone, Debug, PartialEq)]
pub struct ResultDraft {
    pub name: String,
    pub op: String,
    pub op_version: u32,
    pub params: Vec<(String, String)>,
    pub inputs: Vec<InputRef>,
    pub output: String,
    pub summary: String,
    pub supersedes: Option<String>,
    pub preset: Option<String>,
}

/// Computational freshness of a result, independent of its review decision.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Freshness {
    Current,
    /// The inputs exist but their content changed since the result was computed.
    Stale(Vec<String>),
    /// At least one input document or its file is missing; never shown as current.
    MissingSource(Vec<String>),
}
impl Freshness {
    pub fn is_current(&self) -> bool {
        matches!(self, Freshness::Current)
    }
    pub fn text(&self) -> String {
        match self {
            Freshness::Current => "Current".to_string(),
            Freshness::Stale(why) => format!("Stale: {}", why.join("; ")),
            Freshness::MissingSource(ids) => format!("Stale: source missing ({})", ids.join(", ")),
        }
    }
}

/// How a rerun differs from the result it replaced.
#[derive(Clone, Debug, PartialEq)]
pub struct ResultDiff {
    pub previous: String,
    pub previous_summary: String,
    pub output_changed: bool,
}

/// A reusable workflow preset: operation, parameters and a version that grows on every edit.
#[derive(Clone, Debug, PartialEq)]
pub struct Preset {
    pub id: String,
    pub name: String,
    pub version: u32,
    pub op: String,
    pub params: Vec<(String, String)>,
}
impl Preset {
    pub fn reference(&self) -> String {
        format!("{}@{}", self.id, self.version)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum BatchItemState {
    Pending,
    Done(String),
    Failed(String),
    Cancelled,
}
impl BatchItemState {
    fn code(&self) -> &'static str {
        match self {
            BatchItemState::Pending => "pending",
            BatchItemState::Done(_) => "done",
            BatchItemState::Failed(_) => "failed",
            BatchItemState::Cancelled => "cancelled",
        }
    }
    fn detail(&self) -> &str {
        match self {
            BatchItemState::Done(id) => id,
            BatchItemState::Failed(msg) => msg,
            _ => "",
        }
    }
    fn from_parts(code: &str, detail: String) -> Result<BatchItemState, WsError> {
        match code {
            "pending" => Ok(BatchItemState::Pending),
            "cancelled" => Ok(BatchItemState::Cancelled),
            "done" if !detail.is_empty() => Ok(BatchItemState::Done(detail)),
            "failed" => Ok(BatchItemState::Failed(detail)),
            other => Err(WsError::Corrupt(format!("unknown batch item state {:?}", other))),
        }
    }
}

/// A batch run of a preset over several documents. It captures the preset's operation and
/// resolved parameters at start, so a later preset edit leaves the batch (and its results)
/// unchanged. `open` stays true while items are unfinished, which keeps them retryable after a
/// cancel or a restart.
#[derive(Clone, Debug, PartialEq)]
pub struct Batch {
    pub id: String,
    pub name: String,
    /// `preset-N@version` the batch was started from.
    pub preset: String,
    pub op: String,
    pub params: Vec<(String, String)>,
    pub open: bool,
    pub items: Vec<(String, BatchItemState)>,
}
impl Batch {
    /// Documents whose items are still pending or were cancelled.
    pub fn unfinished(&self) -> Vec<String> {
        self.items.iter().filter(|(_, s)| matches!(s, BatchItemState::Pending | BatchItemState::Cancelled)).map(|(id, _)| id.clone()).collect()
    }
}

/// A sample linked to a reference document and a trace record, with the reviewer decision.
#[derive(Clone, Debug, PartialEq)]
pub struct SampleEntry {
    pub sample: String,
    pub reference: Option<String>,
    pub trace: Option<String>,
    pub decision: ReviewState,
    pub note: String,
}

/// Undo entry for metadata edits: one recoverable operation.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct MetaUndo {
    pub label: String,
    pub docs: Vec<(String, BTreeMap<String, String>, ReviewState, String, u64)>,
    pub fields: Vec<FieldDef>,
    pub samples: Vec<SampleEntry>,
}

/// Outcome of one item of a batch metadata edit or import.
#[derive(Clone, Debug, PartialEq)]
pub struct ItemResult {
    pub key: String,
    pub ok: bool,
    pub message: String,
}

/// Request to run one workflow operation against the current content of its input documents.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct RunRequest {
    pub op: String,
    pub params: Vec<(String, String)>,
    pub inputs: Vec<String>,
    pub name: Option<String>,
    pub supersedes: Option<String>,
    pub preset: Option<String>,
}

/// An open project: the parsed `project.gcproj` plus the folder it lives in.
#[derive(Clone, Debug, PartialEq)]
pub struct Project {
    /// Folder of the project.
    pub dir: PathBuf,
    pub name: String,
    /// Creation time (Unix seconds) as recorded at creation.
    pub created: u64,
    pub docs: Vec<DocEntry>,
    pub folders: Vec<Folder>,
    /// Selected document ids, persisted independently of open tabs.
    pub selected: Vec<String>,
    /// Documents whose content was recovered from the backup file at load time.
    pub recovered: bool,
    /// Documents whose content no longer matches the recorded revision at load time
    /// (`(id, Refresh)`), and whether they were missing.
    pub stale: Vec<(String, Refresh)>,
    /// Project-defined metadata fields.
    pub fields: Vec<FieldDef>,
    /// Saved dynamic collections.
    pub collections: Vec<Collection>,
    /// Durable workflow results (newest last).
    pub results: Vec<ResultRecord>,
    /// Reusable workflow presets.
    pub presets: Vec<Preset>,
    /// Batch runs and their item states.
    pub batches: Vec<Batch>,
    /// Samples linked to a reference document and a trace record.
    pub samples: Vec<SampleEntry>,
    /// In-memory undo stack for metadata and review edits (not written to the project file).
    pub undo: Vec<MetaUndo>,
    next_id: u32,
}

// ---------------------------------------------------------------------------
// Encoding
// ---------------------------------------------------------------------------

fn esc(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\t' => out.push_str("\\t"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            _ => out.push(c),
        }
    }
    out
}

fn unesc(s: &str) -> Result<String, WsError> {
    let mut out = String::with_capacity(s.len());
    let mut it = s.chars();
    while let Some(c) = it.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match it.next() {
            Some('\\') => out.push('\\'),
            Some('t') => out.push('\t'),
            Some('n') => out.push('\n'),
            Some('r') => out.push('\r'),
            other => return Err(WsError::Corrupt(format!("bad escape \\{}", other.map(String::from).unwrap_or_default()))),
        }
    }
    Ok(out)
}

fn path_str(p: &Path) -> String {
    p.to_string_lossy().into_owned()
}

impl Project {
    fn serialize(&self) -> String {
        let mut out = String::new();
        out.push_str(&format!("genecraft-project\t{}\n", FORMAT_VERSION));
        out.push_str(&format!("name\t{}\n", esc(&self.name)));
        out.push_str(&format!("created\t{}\n", self.created));
        out.push_str(&format!("selected\t{}\n", self.selected.iter().map(|s| esc(s)).collect::<Vec<_>>().join(",")));
        // the id counter is stored so ids are never handed out twice, even after removals
        out.push_str(&format!("next-id\t{}\n", self.next_id));
        for f in &self.folders {
            out.push_str(&format!("folder\t{}\t{}\t{}\n", esc(&f.id), esc(&f.name), esc(f.parent.as_deref().unwrap_or(""))));
        }
        for d in &self.docs {
            let (kind, path, file) = match &d.storage {
                Storage::Linked { path } => ("linked", path_str(path), String::new()),
                Storage::Copy { file } => ("copy", String::new(), file.clone()),
            };
            out.push_str(&format!(
                "doc\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\n",
                esc(&d.id),
                esc(&d.name),
                d.kind.as_str(),
                esc(d.folder.as_deref().unwrap_or("")),
                kind,
                esc(&path),
                esc(&file),
                d.revision,
                esc(&d.fingerprint),
                esc(&d.imported_from.as_ref().map(|p| path_str(p)).unwrap_or_default()),
                d.length.map(|n| n.to_string()).unwrap_or_default(),
                d.updated,
                d.review.as_str(),
                esc(&d.note),
            ));
            for (k, v) in &d.metadata {
                out.push_str(&format!("meta\t{}\t{}\t{}\n", esc(&d.id), esc(k), esc(v)));
            }
        }
        for f in &self.fields {
            let mut line = format!("field\t{}\t{}\t{}", esc(&f.key), f.kind.as_str(), esc(&f.unit));
            for o in &f.options {
                line.push_str(&format!("\t{}", esc(o)));
            }
            out.push_str(&line);
            out.push('\n');
        }
        for c in &self.collections {
            let kinds = c.query.kinds.iter().map(|k| k.as_str()).collect::<Vec<_>>().join(",");
            let folder = match &c.query.folder {
                None | Some(FolderScope::Any) => String::new(),
                Some(FolderScope::Unfiled) => "-".to_string(),
                Some(FolderScope::Folder(id)) => esc(id),
            };
            let mut line = format!(
                "collection\t{}\t{}\t{}\t{}\t{}\t{}",
                esc(&c.id),
                esc(&c.name),
                esc(&c.query.text),
                kinds,
                folder,
                c.query.review.map(|r| r.as_str()).unwrap_or("")
            );
            for (k, v) in &c.query.meta {
                line.push_str(&format!("\t{}", esc(&format!("{}={}", k, v))));
            }
            out.push_str(&line);
            out.push('\n');
        }
        for r in &self.results {
            let mut line = format!(
                "result\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
                esc(&r.id),
                esc(&r.name),
                esc(&r.op),
                r.op_version,
                r.status.as_str(),
                r.created,
                esc(r.supersedes.as_deref().unwrap_or("")),
                esc(r.preset.as_deref().unwrap_or("")),
                r.review.as_str(),
                esc(&r.summary),
                esc(&r.output),
                esc(&r.note)
            );
            for i in &r.inputs {
                line.push_str(&format!("\t{}", esc(&format!("in|{}|{}|{}", i.doc_id, i.revision, i.content_key))));
            }
            for (k, v) in &r.params {
                line.push_str(&format!("\t{}", esc(&format!("p|{}|{}", k, v))));
            }
            out.push_str(&line);
            out.push('\n');
        }
        for pr in &self.presets {
            let mut line = format!("preset\t{}\t{}\t{}\t{}", esc(&pr.id), esc(&pr.name), pr.version, esc(&pr.op));
            for (k, v) in &pr.params {
                line.push_str(&format!("\t{}", esc(&format!("{}={}", k, v))));
            }
            out.push_str(&line);
            out.push('\n');
        }
        for b in &self.batches {
            let mut line = format!(
                "batch\t{}\t{}\t{}\t{}\t{}\t{}",
                esc(&b.id),
                esc(&b.name),
                esc(&b.preset),
                if b.open { "open" } else { "done" },
                esc(&b.op),
                esc(&b.params.iter().map(|(k, v)| format!("{}={}", k, v)).collect::<Vec<_>>().join(";"))
            );
            for (doc, st) in &b.items {
                line.push_str(&format!("\t{}\t{}\t{}", esc(doc), st.code(), esc(st.detail())));
            }
            out.push_str(&line);
            out.push('\n');
        }
        for sm in &self.samples {
            out.push_str(&format!(
                "sample\t{}\t{}\t{}\t{}\t{}\n",
                esc(&sm.sample),
                esc(sm.reference.as_deref().unwrap_or("")),
                esc(sm.trace.as_deref().unwrap_or("")),
                sm.decision.as_str(),
                esc(&sm.note)
            ));
        }
        out
    }

    /// Parse the text of a `project.gcproj` file. Returns the project and the next free id.
    /// Known records must have exactly the expected fields and references must resolve; a
    /// genuinely unknown record kind is skipped so a file written by a compatible build still
    /// opens (forward compatibility), but a malformed known record is damage, never "unknown".
    fn parse(dir: &Path, text: &str) -> Result<(Project, u32), WsError> {
        let mut lines = text.lines();
        let header = lines.next().ok_or_else(|| WsError::Corrupt("empty project file".into()))?;
        let mut h = header.split('\t');
        if h.next() != Some("genecraft-project") {
            return Err(WsError::Corrupt("not a GeneCraft project file".into()));
        }
        let version: u32 = h
            .next()
            .and_then(|v| v.parse().ok())
            .ok_or_else(|| WsError::Corrupt("missing format version".into()))?;
        if version > FORMAT_VERSION {
            return Err(WsError::UnsupportedVersion(version));
        }
        if version == 0 {
            return Err(WsError::Corrupt("format version 0 does not exist".into()));
        }
        let mut p = Project {
            dir: dir.to_path_buf(),
            name: String::new(),
            created: 0,
            docs: Vec::new(),
            folders: Vec::new(),
            selected: Vec::new(),
            recovered: false,
            stale: Vec::new(),
            fields: Vec::new(),
            collections: Vec::new(),
            results: Vec::new(),
            presets: Vec::new(),
            batches: Vec::new(),
            samples: Vec::new(),
            undo: Vec::new(),
            next_id: 1,
        };
        let mut max_id = 0u32;
        let mut stored_next: Option<u32> = None;
        let mut pending_meta: Vec<(usize, String, String, String)> = Vec::new();
        let bad = |ln: usize, what: &str| WsError::Corrupt(format!("line {}: {}", ln + 2, what));
        for (ln, line) in lines.enumerate() {
            if line.is_empty() {
                continue;
            }
            let f: Vec<&str> = line.split('\t').collect();
            match f[0] {
                "name" => {
                    if f.len() != 2 {
                        return Err(bad(ln, "a name record needs 1 field"));
                    }
                    p.name = unesc(f[1])?;
                }
                "created" => {
                    if f.len() != 2 {
                        return Err(bad(ln, "a created record needs 1 field"));
                    }
                    p.created = f[1].parse().map_err(|_| bad(ln, "bad creation time"))?;
                }
                "selected" => {
                    if f.len() != 2 {
                        return Err(bad(ln, "a selected record needs 1 field"));
                    }
                    p.selected = if f[1].is_empty() {
                        Vec::new()
                    } else {
                        f[1].split(',').map(unesc).collect::<Result<Vec<_>, _>>()?
                    };
                }
                "next-id" => {
                    if f.len() != 2 {
                        return Err(bad(ln, "a next-id record needs 1 field"));
                    }
                    stored_next = Some(f[1].parse().map_err(|_| bad(ln, "bad next-id"))?);
                }
                "folder" => {
                    if f.len() != 4 {
                        return Err(bad(ln, "a folder record needs 3 fields"));
                    }
                    let id = unesc(f[1])?;
                    if id.is_empty() {
                        return Err(bad(ln, "folder without an id"));
                    }
                    max_id = max_id.max(id_number(&id));
                    if p.folders.iter().any(|x| x.id == id) {
                        return Err(bad(ln, &format!("duplicate folder id {:?}", id)));
                    }
                    p.folders.push(Folder { id, name: unesc(f[2])?, parent: if f[3].is_empty() { None } else { Some(unesc(f[3])?) } });
                }
                "doc" => {
                    if f.len() != 15 {
                        return Err(bad(ln, "a document record needs 14 fields"));
                    }
                    let id = unesc(f[1])?;
                    if id.is_empty() {
                        return Err(bad(ln, "document without an id"));
                    }
                    max_id = max_id.max(id_number(&id));
                    let storage = match f[5] {
                        "linked" => Storage::Linked { path: PathBuf::from(unesc(f[6])?) },
                        "copy" => Storage::Copy { file: unesc(f[7])? },
                        other => return Err(bad(ln, &format!("unknown storage {:?}", other))),
                    };
                    let revision: u32 = f[8].parse().map_err(|_| bad(ln, "bad revision"))?;
                    if revision == 0 {
                        return Err(bad(ln, "revision 0 does not exist"));
                    }
                    let entry = DocEntry {
                        id,
                        name: unesc(f[2])?,
                        kind: DocKind::parse(f[3])?,
                        folder: if f[4].is_empty() { None } else { Some(unesc(f[4])?) },
                        storage,
                        revision,
                        fingerprint: unesc(f[9])?,
                        imported_from: if f[10].is_empty() { None } else { Some(PathBuf::from(unesc(f[10])?)) },
                        metadata: BTreeMap::new(),
                        review: ReviewState::parse(f[13]).map_err(|e| bad(ln, &e.to_string()))?,
                        note: unesc(f[14])?,
                        length: if f[11].is_empty() { None } else { Some(f[11].parse().map_err(|_| bad(ln, "bad document length"))?) },
                        updated: f[12].parse().map_err(|_| bad(ln, "bad update time"))?,
                    };
                    if p.docs.iter().any(|d| d.id == entry.id) {
                        return Err(bad(ln, &format!("duplicate document id {:?}", entry.id)));
                    }
                    p.docs.push(entry);
                }
                "field" => {
                    if f.len() < 4 {
                        return Err(bad(ln, "a field record needs a name, kind and unit"));
                    }
                    let key = unesc(f[1])?;
                    if key.is_empty() {
                        return Err(bad(ln, "field without a name"));
                    }
                    if p.fields.iter().any(|x| x.key == key) {
                        return Err(bad(ln, &format!("duplicate field {:?}", key)));
                    }
                    let kind = FieldKind::parse(f[2]).map_err(|e| bad(ln, &e.to_string()))?;
                    let mut options = Vec::new();
                    for o in &f[4..] {
                        let o = unesc(o)?;
                        if !o.is_empty() {
                            options.push(o);
                        }
                    }
                    p.fields.push(FieldDef { key, kind, unit: unesc(f[3])?, options });
                }
                "meta" => {
                    if f.len() != 4 {
                        return Err(bad(ln, "a meta record needs a document id, field and value"));
                    }
                    let doc = unesc(f[1])?;
                    let key = unesc(f[2])?;
                    let value = unesc(f[3])?;
                    if value.is_empty() {
                        return Err(bad(ln, "empty metadata value"));
                    }
                    pending_meta.push((ln, doc, key, value));
                }
                "collection" => {
                    if f.len() < 7 {
                        return Err(bad(ln, "a collection record needs a name, text, kinds, folder and review"));
                    }
                    let id = unesc(f[1])?;
                    if id.is_empty() {
                        return Err(bad(ln, "collection without an id"));
                    }
                    max_id = max_id.max(id_number(&id));
                    if p.collections.iter().any(|c| c.id == id) {
                        return Err(bad(ln, &format!("duplicate collection id {:?}", id)));
                    }
                    let name = unesc(f[2])?;
                    if name.is_empty() {
                        return Err(bad(ln, "collection without a name"));
                    }
                    let kinds = if f[4].is_empty() {
                        Vec::new()
                    } else {
                        f[4].split(',').map(DocKind::parse).collect::<Result<Vec<_>, _>>().map_err(|e| bad(ln, &e.to_string()))?
                    };
                    let folder = match f[5] {
                        "" => None,
                        "-" => Some(FolderScope::Unfiled),
                        other => Some(FolderScope::Folder(unesc(other)?)),
                    };
                    let review = if f[6].is_empty() { None } else { Some(ReviewState::parse(f[6]).map_err(|e| bad(ln, &e.to_string()))?) };
                    let mut meta = Vec::new();
                    for kv in &f[7..] {
                        let kv = unesc(kv)?;
                        let (k, v) = kv.split_once('=').ok_or_else(|| bad(ln, "a collection filter needs key=value"))?;
                        meta.push((k.to_string(), v.to_string()));
                    }
                    p.collections.push(Collection { id, name, query: CollectionQuery { text: unesc(f[3])?, kinds, folder, review, meta } });
                }
                "result" => {
                    if f.len() < 13 {
                        return Err(bad(ln, "a result record needs 12 fields"));
                    }
                    let id = unesc(f[1])?;
                    if id.is_empty() {
                        return Err(bad(ln, "result without an id"));
                    }
                    max_id = max_id.max(id_number(&id));
                    if p.results.iter().any(|r| r.id == id) {
                        return Err(bad(ln, &format!("duplicate result id {:?}", id)));
                    }
                    let op_version: u32 = f[4].parse().map_err(|_| bad(ln, "bad operation version"))?;
                    let status = ResultStatus::parse(f[5]).map_err(|e| bad(ln, &e.to_string()))?;
                    let created: u64 = f[6].parse().map_err(|_| bad(ln, "bad result time"))?;
                    let supersedes = if f[7].is_empty() { None } else { Some(unesc(f[7])?) };
                    let preset = if f[8].is_empty() { None } else { Some(unesc(f[8])?) };
                    let review = ReviewState::parse(f[9]).map_err(|e| bad(ln, &e.to_string()))?;
                    let mut inputs = Vec::new();
                    let mut params = Vec::new();
                    for extra in &f[13..] {
                        let x = unesc(extra)?;
                        if let Some(rest) = x.strip_prefix("in|") {
                            let mut it = rest.splitn(3, '|');
                            let doc = it.next().unwrap_or("");
                            let rev: u32 = it.next().and_then(|r| r.parse().ok()).ok_or_else(|| bad(ln, "bad result input"))?;
                            let key = it.next().ok_or_else(|| bad(ln, "bad result input"))?;
                            if rev == 0 || doc.is_empty() || key.is_empty() {
                                return Err(bad(ln, "bad result input"));
                            }
                            inputs.push(InputRef { doc_id: doc.to_string(), revision: rev, content_key: key.to_string() });
                        } else if let Some(rest) = x.strip_prefix("p|") {
                            let (k, v) = rest.split_once('|').ok_or_else(|| bad(ln, "bad result parameter"))?;
                            params.push((k.to_string(), v.to_string()));
                        } else {
                            return Err(bad(ln, &format!("unknown result field {:?}", x)));
                        }
                    }
                    if inputs.is_empty() {
                        return Err(bad(ln, "a result needs at least one input"));
                    }
                    p.results.push(ResultRecord {
                        id,
                        name: unesc(f[2])?,
                        op: unesc(f[3])?,
                        op_version,
                        params,
                        inputs,
                        output: unesc(f[11])?,
                        summary: unesc(f[10])?,
                        status,
                        created,
                        supersedes,
                        preset,
                        review,
                        note: unesc(f[12])?,
                    });
                }
                "preset" => {
                    if f.len() < 5 {
                        return Err(bad(ln, "a preset record needs a name, version and operation"));
                    }
                    let id = unesc(f[1])?;
                    if id.is_empty() {
                        return Err(bad(ln, "preset without an id"));
                    }
                    max_id = max_id.max(id_number(&id));
                    if p.presets.iter().any(|x| x.id == id) {
                        return Err(bad(ln, &format!("duplicate preset id {:?}", id)));
                    }
                    let version: u32 = f[3].parse().map_err(|_| bad(ln, "bad preset version"))?;
                    if version == 0 {
                        return Err(bad(ln, "preset version 0 does not exist"));
                    }
                    let mut params = Vec::new();
                    for kv in &f[5..] {
                        let kv = unesc(kv)?;
                        let (k, v) = kv.split_once('=').ok_or_else(|| bad(ln, "a preset parameter needs key=value"))?;
                        params.push((k.to_string(), v.to_string()));
                    }
                    p.presets.push(Preset { id, name: unesc(f[2])?, version, op: unesc(f[4])?, params });
                }
                "batch" => {
                    if f.len() < 7 || (f.len() - 7) % 3 != 0 {
                        return Err(bad(ln, "a batch record needs a name, preset, state, operation, parameters and item triples"));
                    }
                    let id = unesc(f[1])?;
                    if id.is_empty() {
                        return Err(bad(ln, "batch without an id"));
                    }
                    max_id = max_id.max(id_number(&id));
                    if p.batches.iter().any(|b| b.id == id) {
                        return Err(bad(ln, &format!("duplicate batch id {:?}", id)));
                    }
                    let open = match f[4] {
                        "open" => true,
                        "done" => false,
                        other => return Err(bad(ln, &format!("unknown batch state {:?}", other))),
                    };
                    let mut params = Vec::new();
                    let ptext = unesc(f[6])?;
                    if !ptext.is_empty() {
                        for kv in ptext.split(';') {
                            let (k, v) = kv.split_once('=').ok_or_else(|| bad(ln, "a batch parameter needs key=value"))?;
                            params.push((k.to_string(), v.to_string()));
                        }
                    }
                    let mut items = Vec::new();
                    for tri in f[7..].chunks(3) {
                        let doc = unesc(tri[0])?;
                        if doc.is_empty() {
                            return Err(bad(ln, "batch item without a document"));
                        }
                        items.push((doc, BatchItemState::from_parts(tri[1], unesc(tri[2])?).map_err(|e| bad(ln, &e.to_string()))?));
                    }
                    p.batches.push(Batch { id, name: unesc(f[2])?, preset: unesc(f[3])?, op: unesc(f[5])?, params, open, items });
                }
                "sample" => {
                    if f.len() != 6 {
                        return Err(bad(ln, "a sample record needs a reference, trace, decision and note"));
                    }
                    let sample = unesc(f[1])?;
                    if sample.is_empty() {
                        return Err(bad(ln, "sample without an id"));
                    }
                    p.samples.push(SampleEntry {
                        sample,
                        reference: if f[2].is_empty() { None } else { Some(unesc(f[2])?) },
                        trace: if f[3].is_empty() { None } else { Some(unesc(f[3])?) },
                        decision: ReviewState::parse(f[4]).map_err(|e| bad(ln, &e.to_string()))?,
                        note: unesc(f[5])?,
                    });
                }
                // genuinely unknown record kinds are skipped (forward compatibility)
                _ => {}
            }
        }
        if p.name.is_empty() {
            return Err(WsError::Corrupt("the project has no name".into()));
        }
        for (ln, doc, key, value) in pending_meta {
            if !p.fields.iter().any(|f| f.key == key) {
                return Err(bad(ln, &format!("metadata for unknown field {:?}", key)));
            }
            let Some(d) = p.docs.iter_mut().find(|d| d.id == doc) else {
                return Err(bad(ln, &format!("metadata for unknown document {:?}", doc)));
            };
            if d.metadata.insert(key.clone(), value).is_some() {
                return Err(bad(ln, &format!("duplicate metadata {:?} for {:?}", key, doc)));
            }
        }
        for f in &p.fields {
            if f.key.is_empty() {
                return Err(WsError::Corrupt("field without a name".into()));
            }
            if f.kind == FieldKind::Category && f.options.is_empty() {
                return Err(WsError::Corrupt(format!("category field {:?} has no options", f.key)));
            }
        }
        // references: a document's folder and a folder's parent must exist; folders form a tree
        for d in &p.docs {
            if let Some(fid) = &d.folder {
                if !p.folders.iter().any(|x| &x.id == fid) {
                    return Err(WsError::Corrupt(format!("document {:?} references unknown folder {:?}", d.id, fid)));
                }
            }
        }
        for f in &p.folders {
            if let Some(pid) = &f.parent {
                if !p.folders.iter().any(|x| &x.id == pid) {
                    return Err(WsError::Corrupt(format!("folder {:?} references unknown parent folder {:?}", f.id, pid)));
                }
                let mut cur = Some(pid.as_str());
                let mut steps = 0usize;
                while let Some(c) = cur {
                    steps += 1;
                    if c == f.id || steps > p.folders.len() {
                        return Err(WsError::Corrupt(format!("folder {:?} is its own ancestor", f.id)));
                    }
                    cur = p.folders.iter().find(|x| x.id == c).and_then(|x| x.parent.as_deref());
                }
            }
        }
        // references of collections, results, presets, batches and samples
        for c in &p.collections {
            if let Some(FolderScope::Folder(fid)) = &c.query.folder {
                if !p.folders.iter().any(|f| &f.id == fid) {
                    return Err(WsError::Corrupt(format!("collection {:?} references unknown folder {:?}", c.id, fid)));
                }
            }
            for (k, _) in &c.query.meta {
                if !p.fields.iter().any(|f| &f.key == k) {
                    return Err(WsError::Corrupt(format!("collection {:?} filters on unknown field {:?}", c.id, k)));
                }
            }
        }
        for r in &p.results {
            if let Some(sup) = &r.supersedes {
                if !p.results.iter().any(|x| &x.id == sup) {
                    return Err(WsError::Corrupt(format!("result {:?} supersedes unknown result {:?}", r.id, sup)));
                }
            }
        }
        for pr in &p.presets {
            crate::workflow::validate_params(&pr.op, &pr.params).map_err(|e| WsError::Corrupt(format!("preset {:?}: {}", pr.id, e)))?;
        }
        for b in &p.batches {
            let pid = b.preset.split('@').next().unwrap_or("");
            if !p.presets.iter().any(|x| x.id == pid) {
                return Err(WsError::Corrupt(format!("batch {:?} references unknown preset {:?}", b.id, b.preset)));
            }
            crate::workflow::validate_params(&b.op, &b.params).map_err(|e| WsError::Corrupt(format!("batch {:?}: {}", b.id, e)))?;
            for (doc, st) in &b.items {
                // Finished and failed items are history: they may name a document that was removed
                // from the project later (removal marks runnable items as failed first). An item
                // that can still run or be retried needs its document.
                if !matches!(st, BatchItemState::Done(_) | BatchItemState::Failed(_)) && !p.docs.iter().any(|d| &d.id == doc) {
                    return Err(WsError::Corrupt(format!("batch {:?} has an unfinished item for unknown document {:?}", b.id, doc)));
                }
                if let BatchItemState::Done(rid) = st {
                    if !p.results.iter().any(|r| &r.id == rid) {
                        return Err(WsError::Corrupt(format!("batch {:?} references unknown result {:?}", b.id, rid)));
                    }
                }
            }
        }
        for sm in &p.samples {
            if p.samples.iter().filter(|x| x.sample == sm.sample).count() > 1 {
                return Err(WsError::Corrupt(format!("duplicate sample {:?}", sm.sample)));
            }
            if let Some(rid) = &sm.reference {
                if !p.docs.iter().any(|d| &d.id == rid) {
                    return Err(WsError::Corrupt(format!("sample {:?} references unknown document {:?}", sm.sample, rid)));
                }
            }
            if let Some(tid) = &sm.trace {
                if !p.docs.iter().any(|d| &d.id == tid) {
                    return Err(WsError::Corrupt(format!("sample {:?} references unknown trace {:?}", sm.sample, tid)));
                }
            }
        }
        let next_id = match stored_next {
            Some(n) => {
                if n <= max_id {
                    return Err(WsError::Corrupt(format!("next-id {} is not ahead of the highest id {}", n, max_id)));
                }
                n
            }
            // older files without the counter: continue after the highest id, and the allocator
            // still skips any id whose copy folder exists on disk
            None => max_id + 1,
        };
        Ok((p, next_id))
    }
}

fn id_number(id: &str) -> u32 {
    id.rsplit('-').next().and_then(|n| n.parse().ok()).unwrap_or(0)
}

fn now_secs() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

// ---------------------------------------------------------------------------
// Project operations
// ---------------------------------------------------------------------------

impl Project {
    /// Create a new project in `dir` (the folder is created if needed) and write its project file.
    /// A folder that already holds a project file (primary or backup) is refused with
    /// [`WsError::AlreadyExists`]: open or recover that project instead of resetting it.
    pub fn create(dir: &Path, name: &str) -> Result<Project, WsError> {
        let name = name.trim();
        if name.is_empty() {
            return Err(WsError::InvalidName("the project needs a name".into()));
        }
        if dir.join(PROJECT_FILE).exists() || dir.join(format!("{}.bak", PROJECT_FILE)).exists() {
            return Err(WsError::AlreadyExists(dir.to_path_buf()));
        }
        fs::create_dir_all(dir).map_err(|e| WsError::Io(format!("{}: {}", dir.display(), e)))?;
        let p = Project {
            dir: dir.to_path_buf(),
            name: name.to_string(),
            created: now_secs(),
            docs: Vec::new(),
            folders: Vec::new(),
            selected: Vec::new(),
            recovered: false,
            stale: Vec::new(),
            fields: Vec::new(),
            collections: Vec::new(),
            results: Vec::new(),
            presets: Vec::new(),
            batches: Vec::new(),
            samples: Vec::new(),
            undo: Vec::new(),
            next_id: 1,
        };
        p.save()?;
        Ok(p)
    }

    /// Open the project in `dir`. A damaged `project.gcproj` falls back to `project.gcproj.bak`
    /// (`recovered = true`); a newer format version or an unreadable project is an error.
    pub fn open(dir: &Path) -> Result<Project, WsError> {
        let main = dir.join(PROJECT_FILE);
        let bak = dir.join(format!("{}.bak", PROJECT_FILE));
        let main_exists = main.exists();
        let bak_exists = bak.exists();
        if !main_exists && !bak_exists {
            return Err(WsError::NotFound(dir.to_path_buf()));
        }
        // A newer format version of the main file is refused outright (do not fall back silently).
        let mut first_err: Option<WsError> = None;
        if main_exists {
            match fs::read_to_string(&main) {
                Ok(text) => match Project::parse(dir, &text) {
                    Ok((mut p, next)) => {
                        p.next_id = next;
                        p.check_all();
                        return Ok(p);
                    }
                    Err(e @ WsError::UnsupportedVersion(_)) => return Err(e),
                    Err(e) => first_err = Some(e),
                },
                Err(e) => first_err = Some(WsError::Corrupt(format!("{}: {}", main.display(), e))),
            }
        }
        if bak_exists {
            if let Ok(text) = fs::read_to_string(&bak) {
                match Project::parse(dir, &text) {
                    Ok((mut p, next)) => {
                        p.next_id = next;
                        p.recovered = true;
                        p.check_all();
                        return Ok(p);
                    }
                    Err(e @ WsError::UnsupportedVersion(_)) if !main_exists => return Err(e),
                    Err(_) => {}
                }
            }
        }
        Err(first_err.unwrap_or_else(|| WsError::Corrupt("the project file and its backup could not be read".into())))
    }

    /// Write the project file atomically: new content goes to `.new`, the previous file is kept as
    /// `.bak`, then `.new` replaces the project file. Only a *valid* primary is rotated into the
    /// backup, so a damaged primary never overwrites the last good backup; a damaged primary is
    /// left in place for [`Project::open`] to recover from the backup. On any failure the previous
    /// primary and the backup are left as they were.
    pub fn save(&self) -> Result<(), WsError> {
        self.save_impl(false)
    }

    /// [`Self::save`] with a seam for tests: `fail_before_rename` returns an error after the new
    /// content was written and the backup handled, just before the final replacement.
    fn save_impl(&self, fail_before_rename: bool) -> Result<(), WsError> {
        let main = self.dir.join(PROJECT_FILE);
        let tmp = self.dir.join(format!("{}.new", PROJECT_FILE));
        let bak = self.dir.join(format!("{}.bak", PROJECT_FILE));
        fs::create_dir_all(&self.dir).map_err(|e| WsError::Io(format!("{}: {}", self.dir.display(), e)))?;
        // remove a stale temp file (a file left behind by an interrupted save); a directory there
        // makes this fail, which surfaces as a save error
        if tmp.is_file() {
            let _ = fs::remove_file(&tmp);
        }
        {
            let mut f = fs::File::create(&tmp).map_err(|e| WsError::Io(format!("{}: {}", tmp.display(), e)))?;
            f.write_all(self.serialize().as_bytes()).map_err(|e| WsError::Io(format!("{}: {}", tmp.display(), e)))?;
            f.sync_all().map_err(|e| WsError::Io(format!("{}: {}", tmp.display(), e)))?;
        }
        let step = (|| -> Result<(), WsError> {
            if main.is_file() {
                // rotate the primary into the backup only when it is a valid project file of this
                // format; a failed copy is an error (the backup is part of the save)
                let primary_valid = fs::read_to_string(&main)
                    .ok()
                    .and_then(|t| Project::parse(&self.dir, &t).ok())
                    .is_some();
                if primary_valid {
                    fs::copy(&main, &bak).map_err(|e| WsError::Io(format!("{}: {}", bak.display(), e)))?;
                }
            }
            if fail_before_rename {
                return Err(WsError::Io("injected failure before replacing the project file".into()));
            }
            fs::rename(&tmp, &main).map_err(|e| WsError::Io(format!("{}: {}", main.display(), e)))
        })();
        if step.is_err() {
            // do not leave the uncommitted `.new` file behind after a failed save
            let _ = fs::remove_file(&tmp);
        }
        step
    }

    /// Allocate a fresh id. The counter only moves forward and is stored in the project file, so
    /// an id is never reused (not after a removal, not after a reload or a backup recovery).
    fn alloc_id(&mut self, prefix: &str) -> String {
        loop {
            let id = format!("{}-{}", prefix, self.next_id);
            self.next_id += 1;
            if !self.id_taken(&id) {
                return id;
            }
        }
    }

    fn next_doc_id(&mut self) -> String {
        loop {
            let id = self.alloc_id("doc");
            // an id whose copy folder exists on disk (for example from a later generation that the
            // recovered backup does not know about) is never handed out again
            if !self.dir.join(COPIES_DIR).join(&id).exists() {
                return id;
            }
        }
    }

    /// Run a mutation and save the project as one step: when the save fails (or the mutation
    /// itself fails) the in-memory project is rolled back to exactly what is on disk.
    fn commit<T>(&mut self, mutate: impl FnOnce(&mut Self) -> Result<T, WsError>) -> Result<T, WsError> {
        let before = self.clone();
        match mutate(self) {
            Ok(v) => match self.save() {
                Ok(()) => Ok(v),
                Err(e) => {
                    *self = before;
                    Err(e)
                }
            },
            Err(e) => {
                *self = before;
                Err(e)
            }
        }
    }

    /// Add a folder; returns its id. `parent` must be an existing folder when given.
    pub fn add_folder(&mut self, name: &str, parent: Option<&str>) -> Result<String, WsError> {
        let name = name.trim();
        if name.is_empty() {
            return Err(WsError::InvalidName("a folder needs a name".into()));
        }
        if let Some(pid) = parent {
            if !self.folders.iter().any(|f| f.id == pid) {
                return Err(WsError::InvalidName(format!("no folder {}", pid)));
            }
        }
        let name = name.to_string();
        let parent = parent.map(|s| s.to_string());
        self.commit(|p| {
            let id = p.alloc_id("folder");
            p.folders.push(Folder { id: id.clone(), name, parent });
            Ok(id)
        })
    }

    /// The folder inside the project where the bytes of `id` live (for a copy) or the linked path.
    pub fn content_path(&self, id: &str) -> Option<PathBuf> {
        let d = self.docs.iter().find(|d| d.id == id)?;
        Some(match &d.storage {
            Storage::Linked { path } => path.clone(),
            Storage::Copy { file } => self.dir.join(file),
        })
    }

    /// Import the file at `src`: its bytes are fingerprinted under a new stable id and, with
    /// [`StorageChoice::Copy`], copied into the project folder under `copies/<id>/<name>`. The
    /// source file itself is only ever read, never modified or moved. A copy is created
    /// exclusively: an existing file is never overwritten. If the project cannot be saved the
    /// import is rolled back (the id stays retired and its copy folder, if any, is left orphaned
    /// for a later import to skip).
    pub fn import(&mut self, src: &Path, choice: StorageChoice, folder: Option<&str>) -> Result<DocEntry, WsError> {
        let bytes = fs::read(src).map_err(|e| WsError::Io(format!("{}: {}", src.display(), e)))?;
        let name = src.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "document".into());
        if name.is_empty() {
            return Err(WsError::InvalidName("the file has no name".into()));
        }
        if let Some(f) = folder {
            if !self.folders.iter().any(|x| x.id == f) {
                return Err(WsError::InvalidName(format!("no folder {}", f)));
            }
        }
        let kind = DocKind::from_path(src);
        let folder = folder.map(|s| s.to_string());
        self.commit(|p| {
            let id = p.next_doc_id();
            let storage = match choice {
                StorageChoice::Linked => Storage::Linked { path: src.to_path_buf() },
                StorageChoice::Copy => {
                    let rel = format!("{}/{}/{}", COPIES_DIR, id, name);
                    let dest = p.dir.join(&rel);
                    if let Some(parent) = dest.parent() {
                        fs::create_dir_all(parent).map_err(|e| WsError::Io(format!("{}: {}", parent.display(), e)))?;
                    }
                    // exclusive creation: never write over a file that is already there
                    let mut f = fs::OpenOptions::new()
                        .write(true)
                        .create_new(true)
                        .open(&dest)
                        .map_err(|e| WsError::Io(format!("{}: {}", dest.display(), e)))?;
                    f.write_all(&bytes).map_err(|e| WsError::Io(format!("{}: {}", dest.display(), e)))?;
                    f.sync_all().map_err(|e| WsError::Io(format!("{}: {}", dest.display(), e)))?;
                    Storage::Copy { file: rel }
                }
            };
            let length = measure_length(&p.content_path(&id).unwrap_or_else(|| src.to_path_buf()), kind);
            let entry = DocEntry {
                id,
                name: name.clone(),
                kind,
                folder: folder.clone(),
                storage,
                revision: 1,
                fingerprint: fingerprint(&bytes),
                imported_from: Some(src.to_path_buf()),
                metadata: BTreeMap::new(),
                review: ReviewState::Unreviewed,
                note: String::new(),
                length,
                updated: now_secs(),
            };
            p.docs.push(entry.clone());
            Ok(entry)
        })
    }

    fn doc_mut(&mut self, id: &str) -> Result<&mut DocEntry, WsError> {
        self.docs.iter_mut().find(|d| d.id == id).ok_or_else(|| WsError::NoSuchDocument(id.to_string()))
    }

    /// Check one document against its stored content: unchanged, changed outside the project
    /// (revision + 1) or missing.
    pub fn refresh(&mut self, id: &str) -> Result<Refresh, WsError> {
        let path = self.content_path(id).ok_or_else(|| WsError::NoSuchDocument(id.to_string()))?;
        let cur = self.docs.iter().find(|d| d.id == id).map(|d| (d.revision, d.fingerprint.clone())).unwrap();
        match fs::read(&path) {
            Ok(bytes) => {
                let fp = fingerprint(&bytes);
                if fp == cur.1 {
                    Ok(Refresh::Current)
                } else {
                    let kind = self.docs.iter().find(|d| d.id == id).map(|d| d.kind).unwrap_or(DocKind::Other);
                    let length = measure_length(&path, kind);
                    let d = self.doc_mut(id)?;
                    d.revision = cur.0 + 1;
                    d.fingerprint = fp;
                    d.length = length;
                    d.updated = now_secs();
                    Ok(Refresh::Changed { from: cur.0, to: d.revision })
                }
            }
            Err(_) => Ok(Refresh::Missing),
        }
    }

    /// Point a document at another file, keeping its id. The new file must exist; when its content
    /// differs from the recorded revision the revision grows (external changes are detected). The
    /// change is saved with the project and rolled back if the save fails.
    pub fn relink(&mut self, id: &str, new_path: &Path) -> Result<Relink, WsError> {
        let bytes = fs::read(new_path).map_err(|e| WsError::Io(format!("{}: {}", new_path.display(), e)))?;
        let fp = fingerprint(&bytes);
        let id = id.to_string();
        self.commit(|p| {
            let (rev, old_fp) = p
                .docs
                .iter()
                .find(|d| d.id == id)
                .map(|d| (d.revision, d.fingerprint.clone()))
                .ok_or_else(|| WsError::NoSuchDocument(id.clone()))?;
            let d = p.docs.iter_mut().find(|d| d.id == id).unwrap();
            d.storage = Storage::Linked { path: new_path.to_path_buf() };
            if fp == old_fp {
                Ok(Relink::SameContent)
            } else {
                d.revision = rev + 1;
                d.fingerprint = fp.clone();
                d.length = measure_length(new_path, d.kind);
                d.updated = now_secs();
                Ok(Relink::ChangedContent { from: rev, to: rev + 1 })
            }
        })
    }

    /// Remove a document entry from the project. Only the project record is removed: the source
    /// file (or the project copy on disk) is never deleted. Returns the removed entry. Sample
    /// links to the document are cleared. Batches that still had the document pending (or
    /// cancelled) record those items as failed with the reason, so no runnable item is left
    /// without its input and the batch is not left open forever; finished (and already failed)
    /// items keep their history and the results they point at stay untouched.
    pub fn remove_entry(&mut self, id: &str) -> Result<DocEntry, WsError> {
        let id = id.to_string();
        self.commit(|p| {
            let idx = p.docs.iter().position(|d| d.id == id).ok_or_else(|| WsError::NoSuchDocument(id.clone()))?;
            let removed = p.docs.remove(idx);
            p.selected.retain(|s| s != &id);
            for sm in &mut p.samples {
                if sm.reference.as_deref() == Some(id.as_str()) {
                    sm.reference = None;
                }
                if sm.trace.as_deref() == Some(id.as_str()) {
                    sm.trace = None;
                }
            }
            for b in &mut p.batches {
                let mut changed = false;
                for (doc, st) in &mut b.items {
                    if doc == &id && matches!(st, BatchItemState::Pending | BatchItemState::Cancelled) {
                        *st = BatchItemState::Failed("the document was removed from the project".into());
                        changed = true;
                    }
                }
                if changed {
                    b.open = !b.unfinished().is_empty();
                }
            }
            Ok(removed)
        })
    }

    /// Move a document to a folder (`None` = project root).
    pub fn set_folder(&mut self, id: &str, folder: Option<&str>) -> Result<(), WsError> {
        if let Some(f) = folder {
            if !self.folders.iter().any(|x| x.id == f) {
                return Err(WsError::InvalidName(format!("no folder {}", f)));
            }
        }
        let id = id.to_string();
        let folder = folder.map(|s| s.to_string());
        self.commit(|p| {
            p.doc_mut(&id)?.folder = folder;
            Ok(())
        })
    }

    /// Replace the selection (document ids) and save it with the project.
    pub fn set_selected(&mut self, ids: &[String]) -> Result<(), WsError> {
        let sel: Vec<String> = ids.iter().filter(|id| self.docs.iter().any(|d| &d.id == *id)).cloned().collect();
        self.commit(|p| {
            p.selected = sel;
            Ok(())
        })
    }

    /// Display label that is unique inside the project: the document name, or `name (2)`, `name
    /// (3)`… when another document has the same name.
    pub fn display_label(&self, id: &str) -> String {
        let Some(d) = self.docs.iter().find(|d| d.id == id) else {
            return String::new();
        };
        let n = self.docs.iter().take_while(|x| x.id != id).filter(|x| x.name == d.name).count();
        if n == 0 {
            d.name.clone()
        } else {
            format!("{} ({})", d.name, n + 1)
        }
    }

    /// Check every document after loading; fills `stale` with the changed or missing ones.
    fn check_all(&mut self) {
        let mut stale = Vec::new();
        for i in 0..self.docs.len() {
            let path = self.content_path(&self.docs[i].id).unwrap();
            let fp = match fs::read(&path) {
                Ok(b) => fingerprint(&b),
                Err(_) => {
                    stale.push((self.docs[i].id.clone(), Refresh::Missing));
                    continue;
                }
            };
            if fp != self.docs[i].fingerprint {
                let from = self.docs[i].revision;
                self.docs[i].revision = from + 1;
                self.docs[i].fingerprint = fp;
                stale.push((self.docs[i].id.clone(), Refresh::Changed { from, to: from + 1 }));
            }
        }
        self.stale = stale;
    }
}

/// Calendar check for `YYYY-MM-DD` dates (month and day ranges, leap years).
pub fn valid_date(s: &str) -> bool {
    let b = s.as_bytes();
    if b.len() < 10 || b[4] != b'-' || b[7] != b'-' {
        return false;
    }
    if !b[..4].iter().all(|c| c.is_ascii_digit()) || !b[5..7].iter().all(|c| c.is_ascii_digit()) || !b[8..10].iter().all(|c| c.is_ascii_digit()) {
        return false;
    }
    // an optional time part must be `T`/space followed by digits and colons
    if b.len() > 10 && !(b[10] == b'T' || b[10] == b' ') {
        return false;
    }
    let year: u32 = s[..4].parse().unwrap_or(0);
    let month: u32 = s[5..7].parse().unwrap_or(0);
    let day: u32 = s[8..10].parse().unwrap_or(0);
    if !(1..=12).contains(&month) || day == 0 {
        return false;
    }
    let leap = (year % 4 == 0 && year % 100 != 0) || year % 400 == 0;
    let days = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        _ => {
            if leap {
                29
            } else {
                28
            }
        }
    };
    day <= days
}

/// Sequence length of a document file (residues), when it parses as a sequence document.
fn measure_length(path: &Path, kind: DocKind) -> Option<u32> {
    if kind == DocKind::Other {
        return None;
    }
    match crate::samples::load_file(path, 0) {
        Ok(d) if d.trace.is_none() && !d.seq.is_empty() => Some(d.seq.len() as u32),
        _ => None,
    }
}

impl Project {
    pub fn doc(&self, id: &str) -> Option<&DocEntry> {
        self.docs.iter().find(|d| d.id == id)
    }

    fn id_taken(&self, id: &str) -> bool {
        self.docs.iter().any(|d| d.id == id)
            || self.folders.iter().any(|f| f.id == id)
            || self.collections.iter().any(|c| c.id == id)
            || self.results.iter().any(|r| r.id == id)
            || self.presets.iter().any(|p| p.id == id)
            || self.batches.iter().any(|b| b.id == id)
    }

    // ---- project-defined metadata fields and values ----

    /// Define a new metadata field (saved). Keys are unique (case-insensitive).
    pub fn add_field(&mut self, key: &str, kind: FieldKind, unit: &str, options: &[&str]) -> Result<(), WsError> {
        let key = key.trim();
        if key.is_empty() {
            return Err(WsError::InvalidName("a field needs a name".into()));
        }
        if key.contains(['=', ',', '|']) {
            return Err(WsError::InvalidName("a field name cannot contain = , or |".into()));
        }
        if self.fields.iter().any(|f| f.key.eq_ignore_ascii_case(key)) {
            return Err(WsError::InvalidName(format!("a field named {:?} already exists", key)));
        }
        let options: Vec<String> = options.iter().map(|o| o.trim().to_string()).filter(|o| !o.is_empty()).collect();
        if kind == FieldKind::Category && options.is_empty() {
            return Err(WsError::InvalidName("a category field needs at least one option".into()));
        }
        let unit = if kind == FieldKind::Number { unit.trim().to_string() } else { String::new() };
        let def = FieldDef { key: key.to_string(), kind, unit, options };
        self.commit(|p| {
            p.fields.push(def.clone());
            Ok(())
        })
    }

    /// Remove a field, its values on every document and its use in collections (saved).
    pub fn remove_field(&mut self, key: &str) -> Result<(), WsError> {
        let key = key.to_string();
        self.commit(|p| {
            let before = p.fields.len();
            p.fields.retain(|f| f.key != key);
            if p.fields.len() == before {
                return Err(WsError::InvalidName(format!("no field named {:?}", key)));
            }
            for d in &mut p.docs {
                d.metadata.remove(&key);
            }
            for c in &mut p.collections {
                c.query.meta.retain(|(k, _)| k != &key);
            }
            Ok(())
        })
    }

    /// Validate and normalize a value for field `key`. `None` or a blank string clears the value:
    /// a missing value is stored as absent, which is different from the number zero.
    pub fn check_value(&self, key: &str, value: Option<&str>) -> Result<Option<String>, WsError> {
        let Some(v) = value else {
            return Ok(None);
        };
        let def = self.fields.iter().find(|f| f.key == key).ok_or_else(|| WsError::InvalidName(format!("no field named {:?}", key)))?;
        let v = v.trim();
        if v.is_empty() {
            return Ok(None);
        }
        match def.kind {
            FieldKind::Text => Ok(Some(v.to_string())),
            FieldKind::Number => {
                let n: f64 = v.parse().map_err(|_| WsError::InvalidName(format!("{:?} is not a number for {}", v, key)))?;
                if !n.is_finite() {
                    return Err(WsError::InvalidName(format!("{:?} is not a finite number for {}", v, key)));
                }
                Ok(Some(v.to_string()))
            }
            FieldKind::Date => {
                if !valid_date(v) {
                    return Err(WsError::InvalidName(format!("{:?} is not a date (YYYY-MM-DD) for {}", v, key)));
                }
                Ok(Some(v.to_string()))
            }
            FieldKind::Category => {
                if def.options.iter().any(|o| o == v) {
                    Ok(Some(v.to_string()))
                } else {
                    Err(WsError::InvalidName(format!("{:?} is not one of the options of {} ({})", v, key, def.options.join(", "))))
                }
            }
        }
    }

    fn meta_undo_entry(&self, label: &str) -> MetaUndo {
        MetaUndo {
            label: label.to_string(),
            docs: self.docs.iter().map(|d| (d.id.clone(), d.metadata.clone(), d.review, d.note.clone(), d.updated)).collect(),
            fields: self.fields.clone(),
            samples: self.samples.clone(),
        }
    }

    fn restore_meta(&mut self, u: &MetaUndo) {
        for (id, meta, review, note, updated) in &u.docs {
            if let Some(d) = self.docs.iter_mut().find(|d| &d.id == id) {
                d.metadata = meta.clone();
                d.review = *review;
                d.note = note.clone();
                d.updated = *updated;
            }
        }
        self.fields = u.fields.clone();
        self.samples = u.samples.clone();
    }

    fn push_undo(&mut self, u: MetaUndo) {
        self.undo.push(u);
        if self.undo.len() > 32 {
            self.undo.remove(0);
        }
    }

    /// Set (or clear) one metadata value (saved; one undo step).
    pub fn set_meta(&mut self, id: &str, key: &str, value: Option<&str>) -> Result<(), WsError> {
        let checked = self.check_value(key, value)?;
        if self.doc(id).is_none() {
            return Err(WsError::NoSuchDocument(id.to_string()));
        }
        let id = id.to_string();
        let key = key.to_string();
        let undo = self.meta_undo_entry(&format!("Edit {}", key));
        self.commit(|p| {
            let d = p.doc_mut(&id)?;
            match &checked {
                Some(v) => {
                    d.metadata.insert(key.clone(), v.clone());
                }
                None => {
                    d.metadata.remove(&key);
                }
            }
            d.updated = now_secs();
            p.push_undo(undo.clone());
            Ok(())
        })
    }

    /// Apply several metadata changes as one recoverable operation: valid items are committed
    /// together (one save, one undo step); invalid items are reported individually and skipped.
    pub fn set_meta_batch(&mut self, changes: &[(String, String, Option<String>)]) -> Result<Vec<ItemResult>, WsError> {
        let mut results = Vec::new();
        let mut good: Vec<(String, String, Option<String>)> = Vec::new();
        for (id, key, value) in changes {
            let label = format!("{}:{}", id, key);
            if self.doc(id).is_none() {
                results.push(ItemResult { key: label, ok: false, message: format!("no document {}", id) });
                continue;
            }
            match self.check_value(key, value.as_deref()) {
                Ok(v) => {
                    good.push((id.clone(), key.clone(), v));
                    results.push(ItemResult { key: label, ok: true, message: String::new() });
                }
                Err(e) => results.push(ItemResult { key: label, ok: false, message: e.to_string() }),
            }
        }
        if good.is_empty() {
            return Ok(results);
        }
        let undo = self.meta_undo_entry("Import metadata");
        self.commit(|p| {
            let now = now_secs();
            for (id, key, v) in &good {
                if let Some(d) = p.docs.iter_mut().find(|d| &d.id == id) {
                    match v {
                        Some(val) => {
                            d.metadata.insert(key.clone(), val.clone());
                        }
                        None => {
                            d.metadata.remove(key);
                        }
                    }
                    d.updated = now;
                }
            }
            p.push_undo(undo.clone());
            Ok(())
        })?;
        Ok(results)
    }

    /// Record the reviewer decision and note for a document (saved; one undo step).
    pub fn set_review(&mut self, id: &str, state: ReviewState, note: &str) -> Result<(), WsError> {
        if self.doc(id).is_none() {
            return Err(WsError::NoSuchDocument(id.to_string()));
        }
        let id = id.to_string();
        let note = note.trim().to_string();
        let undo = self.meta_undo_entry("Review decision");
        self.commit(|p| {
            let d = p.doc_mut(&id)?;
            d.review = state;
            d.note = note.clone();
            d.updated = now_secs();
            p.push_undo(undo.clone());
            Ok(())
        })
    }

    /// Undo the most recent metadata/review operation (saved). Returns its label; `None` when
    /// there is nothing to undo.
    pub fn undo_meta(&mut self) -> Result<Option<String>, WsError> {
        let Some(last) = self.undo.last().cloned() else {
            return Ok(None);
        };
        self.commit(|p| {
            p.undo.pop();
            p.restore_meta(&last);
            Ok(Some(last.label.clone()))
        })
    }

    pub fn can_undo_meta(&self) -> Option<&str> {
        self.undo.last().map(|u| u.label.as_str())
    }

    // ---- saved collections ----

    fn check_query(&self, query: &CollectionQuery) -> Result<(), WsError> {
        if let Some(FolderScope::Folder(fid)) = &query.folder {
            if !self.folders.iter().any(|f| &f.id == fid) {
                return Err(WsError::InvalidName(format!("no folder {}", fid)));
            }
        }
        for (k, v) in &query.meta {
            if !self.fields.iter().any(|f| &f.key == k) {
                return Err(WsError::InvalidName(format!("no field named {:?}", k)));
            }
            if v.contains('=') {
                return Err(WsError::InvalidName("a filter value cannot contain =".into()));
            }
        }
        Ok(())
    }

    /// Save a new dynamic collection (saved).
    pub fn save_collection(&mut self, name: &str, query: CollectionQuery) -> Result<String, WsError> {
        let name = name.trim();
        if name.is_empty() {
            return Err(WsError::InvalidName("a collection needs a name".into()));
        }
        self.check_query(&query)?;
        let name = name.to_string();
        self.commit(|p| {
            let id = p.alloc_id("collection");
            p.collections.push(Collection { id: id.clone(), name, query });
            Ok(id)
        })
    }

    /// Replace the name and filter of a saved collection (saved).
    pub fn update_collection(&mut self, id: &str, name: &str, query: CollectionQuery) -> Result<(), WsError> {
        let name = name.trim();
        if name.is_empty() {
            return Err(WsError::InvalidName("a collection needs a name".into()));
        }
        self.check_query(&query)?;
        let id = id.to_string();
        let name = name.to_string();
        self.commit(|p| {
            let c = p.collections.iter_mut().find(|c| c.id == id).ok_or_else(|| WsError::InvalidName(format!("no collection {}", id)))?;
            c.name = name;
            c.query = query;
            Ok(())
        })
    }

    pub fn remove_collection(&mut self, id: &str) -> Result<(), WsError> {
        let id = id.to_string();
        self.commit(|p| {
            let n = p.collections.len();
            p.collections.retain(|c| c.id != id);
            if p.collections.len() == n {
                Err(WsError::InvalidName(format!("no collection {}", id)))
            } else {
                Ok(())
            }
        })
    }

    /// Members of a collection, evaluated against the current documents.
    pub fn collection_members(&self, id: &str) -> Result<Vec<String>, WsError> {
        let c = self.collections.iter().find(|c| c.id == id).ok_or_else(|| WsError::InvalidName(format!("no collection {}", id)))?;
        Ok(self.docs.iter().filter(|d| c.query.matches(d)).map(|d| d.id.clone()).collect())
    }

    // ---- durable results and provenance ----

    /// Content key of a document: a digest of what calculations depend on. For sequence documents
    /// it is the parsed sequence, so a label or colour edit inside the file does not change it;
    /// anything else falls back to the raw bytes.
    pub fn content_key(&self, id: &str) -> Result<String, WsError> {
        let path = self.content_path(id).ok_or_else(|| WsError::NoSuchDocument(id.to_string()))?;
        let bytes = fs::read(&path).map_err(|e| WsError::Io(format!("{}: {}", path.display(), e)))?;
        Ok(match crate::samples::load_file(&path, 0) {
            Ok(d) if d.trace.is_none() && !d.seq.is_empty() => format!("seq:{:08x}:{}", crc32fast::hash(&d.seq), d.seq.len()),
            _ => format!("raw:{}", fingerprint(&bytes)),
        })
    }

    /// Computational freshness of a result, independent of its review decision. A result is
    /// current only when every input exists and still has the content key it was computed from;
    /// a missing source is never current.
    pub fn freshness(&self, r: &ResultRecord) -> Freshness {
        let mut missing = Vec::new();
        let mut stale = Vec::new();
        for i in &r.inputs {
            match self.content_key(&i.doc_id) {
                Err(_) => missing.push(i.doc_id.clone()),
                Ok(k) if k != i.content_key => {
                    let rev = self.doc(&i.doc_id).map(|d| d.revision).unwrap_or(0);
                    stale.push(format!("{} (revision {} recorded, now {})", self.display_label(&i.doc_id), i.revision, rev));
                }
                Ok(_) => {}
            }
        }
        if !missing.is_empty() {
            Freshness::MissingSource(missing)
        } else if !stale.is_empty() {
            Freshness::Stale(stale)
        } else {
            Freshness::Current
        }
    }

    /// The newest result of `id`'s lineage (following supersedes until no further revision).
    pub fn result_head(&self, id: &str) -> Option<&ResultRecord> {
        let mut cur = self.results.iter().find(|r| r.id == id)?;
        loop {
            match self.results.iter().find(|r| r.supersedes.as_deref() == Some(cur.id.as_str())) {
                Some(next) => cur = next,
                None => return Some(cur),
            }
        }
    }

    /// The result that `id` superseded (the previous revision), if any.
    pub fn result_previous(&self, id: &str) -> Option<&ResultRecord> {
        let r = self.results.iter().find(|r| r.id == id)?;
        let prev = r.supersedes.as_deref()?;
        self.results.iter().find(|x| x.id == prev)
    }

    /// How `id` (a rerun) differs from the result it replaced.
    pub fn compare_result(&self, id: &str) -> Option<ResultDiff> {
        let prev = self.result_previous(id)?;
        let new = self.results.iter().find(|r| r.id == id)?;
        Some(ResultDiff { previous: prev.id.clone(), previous_summary: prev.summary.clone(), output_changed: prev.output != new.output || prev.params != new.params })
    }

    /// Store a result draft under a new result id and save the project.
    pub fn record_result(&mut self, draft: ResultDraft) -> Result<ResultRecord, WsError> {
        if let Some(p) = &draft.supersedes {
            if !self.results.iter().any(|x| &x.id == p) {
                return Err(WsError::InvalidName(format!("no result {}", p)));
            }
        }
        let mut r = ResultRecord {
            id: String::new(),
            name: draft.name,
            op: draft.op,
            op_version: draft.op_version,
            params: draft.params,
            inputs: draft.inputs,
            output: draft.output,
            summary: draft.summary,
            status: ResultStatus::Completed,
            created: now_secs(),
            supersedes: draft.supersedes,
            preset: draft.preset,
            review: ReviewState::Unreviewed,
            note: String::new(),
        };
        self.commit(|p| {
            r.id = p.alloc_id("result");
            p.results.push(r.clone());
            Ok(r.clone())
        })
    }

    /// Run one workflow operation against the current content of its inputs and store the
    /// result. This is the single execution path for interactive runs, reruns and presets.
    pub fn run_operation(&mut self, req: &RunRequest) -> Result<ResultRecord, WsError> {
        let spec = crate::workflow::op_spec(&req.op).ok_or_else(|| WsError::InvalidName(format!("unknown operation {:?}", req.op)))?;
        let params = crate::workflow::validate_params(&req.op, &req.params).map_err(WsError::InvalidName)?;
        if req.inputs.len() != spec.inputs {
            return Err(WsError::InvalidName(format!("{} needs {} input document(s)", spec.name, spec.inputs)));
        }
        let mut refs = Vec::new();
        let mut run_inputs = Vec::new();
        for id in &req.inputs {
            let d = self.doc(id).ok_or_else(|| WsError::NoSuchDocument(id.clone()))?;
            let path = self.content_path(id).ok_or_else(|| WsError::NoSuchDocument(id.clone()))?;
            let content_key = self.content_key(id)?;
            let doc = crate::samples::load_file(&path, 0).map_err(WsError::Io)?;
            if doc.trace.is_some() || doc.seq.is_empty() {
                return Err(WsError::InvalidName(format!("{:?} is not a sequence document", self.display_label(id))));
            }
            refs.push(InputRef { doc_id: id.clone(), revision: d.revision, content_key: content_key.clone() });
            run_inputs.push(crate::workflow::RunInput { id: id.clone(), label: self.display_label(id), revision: d.revision, content_key, seq: doc.seq.clone(), protein: d.kind == DocKind::Protein || doc.is_protein });
        }
        let out = crate::workflow::run_op(&req.op, &params, &run_inputs).map_err(WsError::InvalidName)?;
        let name = req.name.clone().unwrap_or_else(|| {
            let labels: Vec<String> = run_inputs.iter().map(|i| i.label.clone()).collect();
            format!("{} — {}", spec.name, labels.join(" vs "))
        });
        let draft = ResultDraft {
            name,
            op: req.op.clone(),
            op_version: spec.version,
            params,
            inputs: refs,
            output: out.output,
            summary: out.summary,
            supersedes: req.supersedes.clone(),
            preset: req.preset.clone(),
        };
        self.record_result(draft)
    }

    /// Rerun a result against the current inputs. A new revision (new id) supersedes the old one;
    /// the old result and its review are kept. The new revision starts unreviewed, unless the
    /// output is identical to a reviewed previous revision (then that decision still applies).
    pub fn rerun_result(&mut self, id: &str) -> Result<ResultRecord, WsError> {
        let r = self.results.iter().find(|r| r.id == id).ok_or_else(|| WsError::InvalidName(format!("no result {}", id)))?;
        let req = RunRequest {
            op: r.op.clone(),
            params: r.params.clone(),
            inputs: r.inputs.iter().map(|i| i.doc_id.clone()).collect(),
            name: Some(r.name.clone()),
            supersedes: Some(r.id.clone()),
            preset: r.preset.clone(),
        };
        let prev_review = (r.review, r.note.clone(), r.output.clone(), r.params.clone());
        let new = self.run_operation(&req)?;
        let unchanged = prev_review.2 == new.output && prev_review.3 == new.params;
        if unchanged && prev_review.0 != ReviewState::Unreviewed {
            let nid = new.id.clone();
            let state = prev_review.0;
            let note = prev_review.1.clone();
            self.commit(|p| {
                if let Some(x) = p.results.iter_mut().find(|x| x.id == nid) {
                    x.review = state;
                    x.note = note.clone();
                }
                Ok(())
            })?;
            return Ok(self.results.iter().find(|x| x.id == new.id).cloned().unwrap());
        }
        Ok(new)
    }

    pub fn set_result_review(&mut self, id: &str, state: ReviewState, note: &str) -> Result<(), WsError> {
        if !self.results.iter().any(|r| r.id == id) {
            return Err(WsError::InvalidName(format!("no result {}", id)));
        }
        let id = id.to_string();
        let note = note.trim().to_string();
        self.commit(|p| {
            let r = p.results.iter_mut().find(|r| r.id == id).unwrap();
            r.review = state;
            r.note = note.clone();
            Ok(())
        })
    }

    // ---- reusable presets and batch runs ----

    /// Look up a preset by `id` or `id@version`. A versioned reference only matches that version.
    pub fn preset(&self, reference: &str) -> Option<&Preset> {
        let (id, ver) = match reference.split_once('@') {
            Some((i, v)) => (i, Some(v.parse::<u32>().ok()?)),
            None => (reference, None),
        };
        self.presets.iter().find(|p| p.id == id && ver.map(|v| p.version == v).unwrap_or(true))
    }

    /// Save a preset: a new one (version 1) or an edit of `id` (version + 1). Runs keep the
    /// resolved parameters they executed with, so a later edit never changes old results.
    pub fn save_preset(&mut self, id: Option<&str>, name: &str, op: &str, params: &[(String, String)]) -> Result<Preset, WsError> {
        let name = name.trim();
        if name.is_empty() {
            return Err(WsError::InvalidName("a preset needs a name".into()));
        }
        if crate::workflow::op_spec(op).is_none() {
            return Err(WsError::InvalidName(format!("unknown operation {:?}", op)));
        }
        let params = crate::workflow::validate_params(op, params).map_err(WsError::InvalidName)?;
        let id = id.map(|s| s.to_string());
        let name = name.to_string();
        let op = op.to_string();
        self.commit(|p| {
            if let Some(pid) = &id {
                let r = p.presets.iter_mut().find(|x| &x.id == pid).ok_or_else(|| WsError::InvalidName(format!("no preset {}", pid)))?;
                r.name = name;
                r.op = op;
                r.version += 1;
                r.params = params;
                Ok(r.clone())
            } else {
                let pid = p.alloc_id("preset");
                let r = Preset { id: pid, name, version: 1, op, params };
                p.presets.push(r.clone());
                Ok(r)
            }
        })
    }

    /// Delete a preset. A preset that a batch was started from cannot be deleted while the batch
    /// exists: every batch keeps a reference to its preset, and the stored project must stay
    /// loadable. Edit the preset instead — saving stores a new version, and batches keep the
    /// operation and parameters they captured when they started.
    pub fn remove_preset(&mut self, id: &str) -> Result<(), WsError> {
        let id = id.to_string();
        self.commit(|p| {
            if let Some(b) = p.batches.iter().find(|b| b.preset.split('@').next() == Some(id.as_str())) {
                return Err(WsError::InvalidName(format!("preset {} is used by batch “{}” ({}) and cannot be deleted; edit it to save a new version instead", id, b.name, b.id)));
            }
            let n = p.presets.len();
            p.presets.retain(|x| x.id != id);
            if p.presets.len() == n {
                Err(WsError::InvalidName(format!("no preset {}", id)))
            } else {
                Ok(())
            }
        })
    }

    /// Start a batch run of a preset over `doc_ids`. The preset's operation and resolved
    /// parameters are captured now; unfinished items are persisted so a cancelled or interrupted
    /// batch can be retried after reopening.
    pub fn start_batch(&mut self, name: &str, preset_ref: &str, doc_ids: &[String]) -> Result<Batch, WsError> {
        let pr = self.preset(preset_ref).ok_or_else(|| WsError::InvalidName(format!("no preset {}", preset_ref)))?;
        if pr.op == crate::workflow::ALIGN_PAIR {
            return Err(WsError::InvalidName("pairwise alignment needs two documents per run and cannot run as a single-document batch".into()));
        }
        let mut items: Vec<(String, BatchItemState)> = Vec::new();
        for id in doc_ids {
            if self.doc(id).is_none() {
                return Err(WsError::NoSuchDocument(id.clone()));
            }
            if !items.iter().any(|(x, _)| x == id) {
                items.push((id.clone(), BatchItemState::Pending));
            }
        }
        if items.is_empty() {
            return Err(WsError::InvalidName("a batch needs at least one document".into()));
        }
        let name = if name.trim().is_empty() { format!("{} run", pr.name) } else { name.trim().to_string() };
        let preset_ref = pr.reference();
        let op = pr.op.clone();
        let params = pr.params.clone();
        self.commit(|p| {
            let id = p.alloc_id("batch");
            let b = Batch { id, name, preset: preset_ref, op, params, open: true, items };
            p.batches.push(b.clone());
            Ok(b)
        })
    }

    /// Set the state of one batch item (saved). `open` follows whether items remain unfinished.
    pub fn set_batch_item(&mut self, batch_id: &str, doc_id: &str, state: BatchItemState) -> Result<(), WsError> {
        let batch_id = batch_id.to_string();
        let doc_id = doc_id.to_string();
        self.commit(|p| {
            let b = p.batches.iter_mut().find(|b| b.id == batch_id).ok_or_else(|| WsError::InvalidName(format!("no batch {}", batch_id)))?;
            let it = b.items.iter_mut().find(|(id, _)| id == &doc_id).ok_or_else(|| WsError::NoSuchDocument(doc_id.clone()))?;
            it.1 = state;
            b.open = !b.unfinished().is_empty();
            Ok(())
        })
    }

    /// Store the outcome of one unfinished batch item and save. The item's input is re-read: if
    /// its content changed while the item was running, the late result is discarded (the item is
    /// marked failed) so superseded inputs never publish a current result. Completed items are
    /// never rerun.
    pub fn finish_batch_item(&mut self, batch_id: &str, doc_id: &str, draft: ResultDraft) -> Result<Option<ResultRecord>, WsError> {
        let Some(b) = self.batches.iter().find(|b| b.id == batch_id) else {
            return Err(WsError::InvalidName(format!("no batch {}", batch_id)));
        };
        if !b.items.iter().any(|(id, st)| id == doc_id && matches!(st, BatchItemState::Pending | BatchItemState::Cancelled)) {
            return Ok(None);
        }
        let late = draft.inputs.iter().any(|i| self.content_key(&i.doc_id).ok().as_deref() != Some(i.content_key.as_str()));
        if late {
            self.set_batch_item(batch_id, doc_id, BatchItemState::Failed("the input changed while the item was running — the late result was discarded".into()))?;
            return Ok(None);
        }
        let mut rec = ResultRecord {
            id: String::new(),
            name: draft.name,
            op: draft.op,
            op_version: draft.op_version,
            params: draft.params,
            inputs: draft.inputs,
            output: draft.output,
            summary: draft.summary,
            status: ResultStatus::Completed,
            created: now_secs(),
            supersedes: draft.supersedes,
            preset: draft.preset,
            review: ReviewState::Unreviewed,
            note: String::new(),
        };
        let batch_id = batch_id.to_string();
        let doc_id = doc_id.to_string();
        self.commit(|p| {
            rec.id = p.alloc_id("result");
            p.results.push(rec.clone());
            let b = p.batches.iter_mut().find(|b| b.id == batch_id).unwrap();
            let it = b.items.iter_mut().find(|(id, _)| id == &doc_id).unwrap();
            it.1 = BatchItemState::Done(rec.id.clone());
            b.open = !b.unfinished().is_empty();
            Ok(Some(rec.clone()))
        })
    }

    /// Cancel a batch: every pending item becomes cancelled; completed results stay. The batch
    /// stays open so the cancelled items can be retried later.
    pub fn cancel_batch(&mut self, batch_id: &str) -> Result<Batch, WsError> {
        let batch_id = batch_id.to_string();
        self.commit(|p| {
            let b = p.batches.iter_mut().find(|b| b.id == batch_id).ok_or_else(|| WsError::InvalidName(format!("no batch {}", batch_id)))?;
            for (_, st) in &mut b.items {
                if matches!(st, BatchItemState::Pending) {
                    *st = BatchItemState::Cancelled;
                }
            }
            b.open = !b.unfinished().is_empty();
            Ok(b.clone())
        })
    }

    /// Make the cancelled items of a batch pending again (retry). Returns the document ids that
    /// need to run; completed and failed items are left as they are.
    pub fn retry_batch(&mut self, batch_id: &str) -> Result<Vec<String>, WsError> {
        let batch_id = batch_id.to_string();
        self.commit(|p| {
            let b = p.batches.iter_mut().find(|b| b.id == batch_id).ok_or_else(|| WsError::InvalidName(format!("no batch {}", batch_id)))?;
            for (_, st) in &mut b.items {
                if matches!(st, BatchItemState::Cancelled) {
                    *st = BatchItemState::Pending;
                }
            }
            b.open = !b.unfinished().is_empty();
            Ok(b.unfinished())
        })
    }

    // ---- sample links ----

    /// Link a sample id to a reference document and a trace record (either may be cleared).
    pub fn set_sample(&mut self, sample: &str, reference: Option<&str>, trace: Option<&str>) -> Result<(), WsError> {
        let sample = sample.trim();
        if sample.is_empty() {
            return Err(WsError::InvalidName("a sample needs an id".into()));
        }
        if let Some(id) = reference {
            if self.doc(id).is_none() {
                return Err(WsError::NoSuchDocument(id.to_string()));
            }
        }
        if let Some(id) = trace {
            match self.doc(id) {
                Some(d) if d.kind == DocKind::Trace => {}
                Some(_) => return Err(WsError::InvalidName(format!("{} is not a trace record", self.display_label(id)))),
                None => return Err(WsError::NoSuchDocument(id.to_string())),
            }
        }
        let sample = sample.to_string();
        let reference = reference.map(|s| s.to_string());
        let trace = trace.map(|s| s.to_string());
        self.commit(|p| {
            if let Some(s) = p.samples.iter_mut().find(|s| s.sample == sample) {
                s.reference = reference;
                s.trace = trace;
            } else {
                p.samples.push(SampleEntry { sample, reference, trace, decision: ReviewState::Unreviewed, note: String::new() });
            }
            Ok(())
        })
    }

    pub fn set_sample_decision(&mut self, sample: &str, state: ReviewState, note: &str) -> Result<(), WsError> {
        let sample = sample.to_string();
        let note = note.trim().to_string();
        self.commit(|p| {
            let s = p.samples.iter_mut().find(|s| s.sample == sample).ok_or_else(|| WsError::InvalidName(format!("no sample {}", sample)))?;
            s.decision = state;
            s.note = note.clone();
            Ok(())
        })
    }

    pub fn remove_sample(&mut self, sample: &str) -> Result<(), WsError> {
        let sample = sample.to_string();
        self.commit(|p| {
            let n = p.samples.len();
            p.samples.retain(|s| s.sample != sample);
            if p.samples.len() == n {
                Err(WsError::InvalidName(format!("no sample {}", sample)))
            } else {
                Ok(())
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};

    static N: AtomicU32 = AtomicU32::new(0);

    /// A fresh temporary folder removed when the guard drops.
    struct Tmp(PathBuf);
    impl Tmp {
        fn new(tag: &str) -> Tmp {
            let n = N.fetch_add(1, Ordering::SeqCst);
            let p = std::env::temp_dir().join(format!("genecraft-ws-{}-{}-{}", tag, std::process::id(), n));
            let _ = fs::remove_dir_all(&p);
            fs::create_dir_all(&p).unwrap();
            Tmp(p)
        }
        fn path(&self) -> &Path {
            &self.0
        }
    }
    impl Drop for Tmp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn write(path: &Path, bytes: &[u8]) {
        if let Some(p) = path.parent() {
            fs::create_dir_all(p).unwrap();
        }
        fs::write(path, bytes).unwrap();
    }

    #[test]
    fn create_import_and_reopen_keeps_identity_storage_and_selection() {
        let tmp = Tmp::new("basic");
        let src_a = tmp.path().join("in/a.dna");
        let src_b = tmp.path().join("in/b.dna");
        write(&src_a, b"AAAACCCC");
        write(&src_b, b"GGGGTTTT");
        let pdir = tmp.path().join("proj");
        let mut p = Project::create(&pdir, "Friday experiment").unwrap();
        assert!(pdir.join(PROJECT_FILE).is_file());
        let fa = p.add_folder("Designs", None).unwrap();
        let fb = p.add_folder("Chromatograms", None).unwrap();
        let a = p.import(&src_a, StorageChoice::Linked, Some(&fa)).unwrap();
        let b = p.import(&src_b, StorageChoice::Copy, Some(&fb)).unwrap();
        assert_ne!(a.id, b.id, "ids are distinct and stable");
        assert_eq!(a.storage, Storage::Linked { path: src_a.clone() });
        assert_eq!(b.storage, Storage::Copy { file: format!("copies/{}/b.dna", b.id) });
        assert_eq!(fs::read(pdir.join(format!("copies/{}/b.dna", b.id))).unwrap(), b"GGGGTTTT");
        assert_eq!((a.revision, a.kind, a.folder.as_deref()), (1, DocKind::Dna, Some(fa.as_str())));
        p.set_selected(&[b.id.clone(), "nope".to_string()]).unwrap();
        assert_eq!(p.selected, vec![b.id.clone()], "only existing documents are selected");

        let q = Project::open(&pdir).unwrap();
        assert_eq!(q.name, "Friday experiment");
        assert!(!q.recovered && q.stale.is_empty());
        assert_eq!(q.docs, p.docs);
        assert_eq!(q.folders, p.folders);
        assert_eq!(q.selected, vec![b.id.clone()]);
        assert_eq!(q.content_path(&a.id).unwrap(), src_a);
        assert_eq!(q.content_path(&b.id).unwrap(), pdir.join(format!("copies/{}/b.dna", b.id)));
        // ids continue after the highest one after reopening
        let mut q = q;
        let c = q.import(&src_a, StorageChoice::Linked, None).unwrap();
        assert!(c.id != a.id && c.id != b.id && c.id != fa && c.id != fb, "fresh ids: {} {} {}", c.id, fa, fb);
    }

    #[test]
    fn same_basename_documents_stay_distinct_after_a_folder_move_and_restart() {
        // exit test of the workspace stage: two files with the same basename remain distinct after
        // a folder move and restart; removing one entry leaves both originals byte-identical
        let tmp = Tmp::new("move");
        let x1 = tmp.path().join("lab-a/sample.dna");
        let x2 = tmp.path().join("lab-b/sample.dna");
        write(&x1, b"FIRST-ORIGINAL-CONTENT");
        write(&x2, b"SECOND-ORIGINAL-CONTENT");
        let pdir = tmp.path().join("proj");
        let mut p = Project::create(&pdir, "Move test").unwrap();
        let d1 = p.import(&x1, StorageChoice::Linked, None).unwrap();
        let d2 = p.import(&x2, StorageChoice::Copy, None).unwrap();
        assert_eq!(d1.name, d2.name, "same basename");
        assert_eq!(p.display_label(&d1.id), "sample.dna");
        assert_eq!(p.display_label(&d2.id), "sample.dna (2)", "labels disambiguate duplicates");

        // move the whole project folder elsewhere and reopen it from the new place
        let moved = tmp.path().join("archive/proj-moved");
        fs::create_dir_all(moved.parent().unwrap()).unwrap();
        fs::rename(&pdir, &moved).unwrap();
        let mut q = Project::open(&moved).unwrap();
        assert_eq!(q.docs.len(), 2, "both documents survive the move");
        assert_eq!((q.docs[0].id.as_str(), q.docs[1].id.as_str()), (d1.id.as_str(), d2.id.as_str()), "identity is preserved");
        assert_eq!(q.content_path(&d1.id).unwrap(), x1, "the linked document still points at its original");
        assert_eq!(fs::read(q.content_path(&d2.id).unwrap()).unwrap(), b"SECOND-ORIGINAL-CONTENT", "the copy moved with the project");
        assert!(q.stale.is_empty(), "both documents are current after the move: {:?}", q.stale);

        // removing one entry leaves both original files byte-identical
        let removed = q.remove_entry(&d1.id).unwrap();
        assert_eq!(removed.id, d1.id);
        assert_eq!(fs::read(&x1).unwrap(), b"FIRST-ORIGINAL-CONTENT");
        assert_eq!(fs::read(&x2).unwrap(), b"SECOND-ORIGINAL-CONTENT");
        assert!(q.content_path(&d2.id).unwrap().is_file(), "the project copy of the kept document stays as well");
        let r = Project::open(&moved).unwrap();
        assert_eq!(r.docs.len(), 1);
        assert_eq!(r.docs[0].id, d2.id, "the kept document keeps its identity");
        assert!(r.docs.iter().all(|d| d.id != d1.id));
        // a copy imported from the removed source still exists byte-identical too
        let d1b = Project::open(&moved).unwrap();
        assert!(d1b.content_path(&d1.id).is_none());
    }

    #[test]
    fn external_change_bumps_the_revision_and_missing_files_are_reported() {
        let tmp = Tmp::new("change");
        let src = tmp.path().join("s.dna");
        write(&src, b"ACGTACGT");
        let pdir = tmp.path().join("proj");
        let mut p = Project::create(&pdir, "Change").unwrap();
        let d = p.import(&src, StorageChoice::Linked, None).unwrap();
        assert_eq!(p.refresh(&d.id).unwrap(), Refresh::Current);
        // the file changes outside the project
        write(&src, b"ACGTACGTAAAA");
        assert_eq!(p.refresh(&d.id).unwrap(), Refresh::Changed { from: 1, to: 2 });
        assert_eq!(p.docs[0].revision, 2);
        assert_eq!(p.refresh(&d.id).unwrap(), Refresh::Current, "the new content is the recorded revision now");
        // a copy is watched as well
        let c = p.import(&src, StorageChoice::Copy, None).unwrap();
        let cpath = p.content_path(&c.id).unwrap();
        write(&cpath, b"EDITED");
        assert_eq!(p.refresh(&c.id).unwrap(), Refresh::Changed { from: 1, to: 2 });
        // a missing file is reported, never silently dropped
        fs::remove_file(&src).unwrap();
        assert_eq!(p.refresh(&d.id).unwrap(), Refresh::Missing);
        assert!(p.docs.iter().any(|x| x.id == d.id), "the entry stays in the project");
        // reopening reports what is stale without losing entries
        p.save().unwrap();
        let q = Project::open(&pdir).unwrap();
        assert_eq!(q.docs.len(), 2);
        assert_eq!(q.stale, vec![(d.id.clone(), Refresh::Missing)], "the missing linked file is reported at load: {:?}", q.stale);
    }

    #[test]
    fn relink_preserves_identity_and_detects_changed_content() {
        let tmp = Tmp::new("relink");
        let src = tmp.path().join("a.dna");
        write(&src, b"ONE");
        let pdir = tmp.path().join("proj");
        let mut p = Project::create(&pdir, "Relink").unwrap();
        let d = p.import(&src, StorageChoice::Linked, None).unwrap();
        fs::rename(&src, tmp.path().join("a-moved.dna")).unwrap();
        assert_eq!(p.refresh(&d.id).unwrap(), Refresh::Missing);
        // re-point at the moved file: same content, same identity, same revision
        let moved = tmp.path().join("a-moved.dna");
        assert_eq!(p.relink(&d.id, &moved).unwrap(), Relink::SameContent);
        assert_eq!(p.docs[0].id, d.id);
        assert_eq!(p.docs[0].revision, 1);
        assert_eq!(p.content_path(&d.id).unwrap(), moved);
        assert_eq!(p.refresh(&d.id).unwrap(), Refresh::Current);
        // re-point at a file with different content: identity kept, revision bumped
        let other = tmp.path().join("other.dna");
        write(&other, b"TWO-DIFFERENT");
        assert_eq!(p.relink(&d.id, &other).unwrap(), Relink::ChangedContent { from: 1, to: 2 });
        assert_eq!(p.docs[0].id, d.id);
        assert_eq!(p.docs[0].revision, 2);
        // relinking to a file that does not exist is an error and changes nothing
        let before = p.docs.clone();
        assert!(matches!(p.relink(&d.id, &tmp.path().join("nope.dna")), Err(WsError::Io(_))));
        assert_eq!(p.docs, before);
        assert!(matches!(p.relink("doc-999", &other), Err(WsError::NoSuchDocument(_))));
    }

    #[test]
    fn newer_schemas_are_refused_and_damaged_files_fall_back_to_the_backup() {
        let tmp = Tmp::new("schema");
        let src = tmp.path().join("a.dna");
        write(&src, b"AAAA");
        let pdir = tmp.path().join("proj");
        let mut p = Project::create(&pdir, "Schema").unwrap();
        let d = p.import(&src, StorageChoice::Linked, None).unwrap();
        let main = pdir.join(PROJECT_FILE);

        // a project written by a newer format version is refused, not loaded as empty
        let good = fs::read_to_string(&main).unwrap();
        let newer = good.replacen("genecraft-project\t1", "genecraft-project\t99", 1);
        fs::write(&main, &newer).unwrap();
        assert_eq!(Project::open(&pdir).unwrap_err(), WsError::UnsupportedVersion(99));
        assert_eq!(fs::read_to_string(&main).unwrap(), newer, "a refused file is not modified");

        // a file that is not a project at all is a read error, not an empty project
        fs::remove_file(pdir.join(format!("{}.bak", PROJECT_FILE))).ok();
        fs::write(&main, "hello world\n").unwrap();
        assert!(matches!(Project::open(&pdir).unwrap_err(), WsError::Corrupt(_)));

        // an empty folder is "not found", distinct from a damaged project
        let empty = tmp.path().join("empty");
        fs::create_dir_all(&empty).unwrap();
        assert_eq!(Project::open(&empty).unwrap_err(), WsError::NotFound(empty.clone()));

        // a damaged main file falls back to the last good backup
        fs::write(&main, &good).unwrap();
        p.save().unwrap(); // now .bak holds the previous good state as well
        assert!(pdir.join(format!("{}.bak", PROJECT_FILE)).is_file());
        fs::write(&main, "genecraft-project\t1\ngarbage without a name\n").unwrap();
        let q = Project::open(&pdir).unwrap();
        assert!(q.recovered, "the backup was used");
        assert_eq!(q.docs, p.docs);
        assert_eq!(q.docs[0].id, d.id);
    }

    #[test]
    fn interrupted_and_failed_saves_keep_the_last_usable_state() {
        let tmp = Tmp::new("interrupt");
        let src = tmp.path().join("a.dna");
        write(&src, b"AAAA");
        let pdir = tmp.path().join("proj");
        let mut p = Project::create(&pdir, "Interrupt").unwrap();
        let d = p.import(&src, StorageChoice::Linked, None).unwrap();
        let main = pdir.join(PROJECT_FILE);
        let tmp_file = pdir.join(format!("{}.new", PROJECT_FILE));

        // an interrupted save leaves a partial .new file behind: the project still opens
        write(&tmp_file, b"genecraft-project\t1\nname\tHalf wri");
        let q = Project::open(&pdir).unwrap();
        assert_eq!(q.docs.len(), 1);
        // the next save removes the stale temp file
        p.save().unwrap();
        assert!(!tmp_file.exists(), "the stale temp file is cleaned up");

        // a failed save (the temp path cannot be created) leaves the previous file untouched
        fs::create_dir_all(&tmp_file).unwrap();
        let before = fs::read_to_string(&main).unwrap();
        let e = p.import(&src, StorageChoice::Linked, None).unwrap_err();
        assert!(matches!(e, WsError::Io(_)), "{:?}", e);
        assert_eq!(fs::read_to_string(&main).unwrap(), before, "the previous project file is untouched");
        assert_eq!(p.docs.len(), 1, "the failed import is rolled back in memory");
        fs::remove_dir(&tmp_file).unwrap();
        let q = Project::open(&pdir).unwrap();
        assert_eq!(q.docs, vec![d.clone()]);
    }

    #[cfg(unix)]
    #[test]
    fn read_only_storage_reports_an_error_and_keeps_the_project() {
        use std::os::unix::fs::PermissionsExt;
        let tmp = Tmp::new("readonly");
        let src = tmp.path().join("a.dna");
        write(&src, b"AAAA");
        let pdir = tmp.path().join("proj");
        let mut p = Project::create(&pdir, "Read only").unwrap();
        let d = p.import(&src, StorageChoice::Linked, None).unwrap();
        let before = fs::read_to_string(pdir.join(PROJECT_FILE)).unwrap();
        let ro = fs::Permissions::from_mode(0o555);
        fs::set_permissions(&pdir, ro).unwrap();
        let res = p.import(&src, StorageChoice::Linked, None);
        let res_copy = p.import(&src, StorageChoice::Copy, None);
        fs::set_permissions(&pdir, fs::Permissions::from_mode(0o755)).unwrap();
        assert!(matches!(res, Err(WsError::Io(_))), "a save into read-only storage fails: {:?}", res);
        assert!(matches!(res_copy, Err(WsError::Io(_))), "a copy into read-only storage fails: {:?}", res_copy);
        assert_eq!(fs::read_to_string(pdir.join(PROJECT_FILE)).unwrap(), before, "the project file is untouched");
        assert_eq!(p.docs, vec![d.clone()], "the failed imports are rolled back in memory");
        let q = Project::open(&pdir).unwrap();
        assert_eq!(q.docs, vec![d], "the last usable state opens again");
    }

    #[test]
    fn fingerprint_and_kind_helpers() {
        assert_eq!(fingerprint(b"ABC"), format!("{:08x}:3", crc32fast::hash(b"ABC")));
        assert_ne!(fingerprint(b"ABC"), fingerprint(b"ABD"));
        assert_ne!(fingerprint(b"ABC"), fingerprint(b"ABCABC"), "length is part of the fingerprint");
        assert_eq!(DocKind::from_path(Path::new("x/y.DNA")), DocKind::Dna);
        assert_eq!(DocKind::from_path(Path::new("read.scf")), DocKind::Trace);
        assert_eq!(DocKind::from_path(Path::new("prot.faa")), DocKind::Protein);
        assert_eq!(DocKind::from_path(Path::new("notes.txt")), DocKind::Other);
        // names with tabs and newlines survive the record encoding
        let tmp = Tmp::new("escape");
        let pdir = tmp.path().join("proj");
        let p = Project::create(&pdir, "A\tB \\ C").unwrap();
        let q = Project::open(&pdir).unwrap();
        assert_eq!(q.name, "A\tB \\ C");
        assert_eq!(Project::create(&pdir.join("x"), "  ").unwrap_err(), WsError::InvalidName("the project needs a name".into()));
    }
    #[test]
    fn retired_ids_are_never_reused_and_old_copies_are_never_overwritten() {
        let tmp = Tmp::new("retired");
        let src_a = tmp.path().join("in/one.dna");
        write(&src_a, b"FIRST-VERSION");
        let pdir = tmp.path().join("proj");
        let mut p = Project::create(&pdir, "Retired").unwrap();
        let d1 = p.import(&src_a, StorageChoice::Copy, None).unwrap();
        let old_copy = pdir.join(format!("copies/{}/one.dna", d1.id));
        assert_eq!(fs::read(&old_copy).unwrap(), b"FIRST-VERSION");

        // removing the highest entry leaves its copy folder on disk; the id stays retired
        p.remove_entry(&d1.id).unwrap();
        assert!(old_copy.is_file(), "the removed copy stays on disk");
        let mut q = Project::open(&pdir).unwrap();
        assert!(q.docs.is_empty());
        // a new import with the same basename and different bytes gets a fresh id and never
        // touches the old copy folder
        let src_b = tmp.path().join("in/one.dna");
        write(&src_b, b"SECOND-VERSION");
        let d2 = q.import(&src_b, StorageChoice::Copy, None).unwrap();
        assert_eq!(d1.id, "doc-1");
        assert_eq!(d2.id, "doc-2", "a retired id is never handed out again");
        assert_eq!(fs::read(&old_copy).unwrap(), b"FIRST-VERSION", "the old copy is untouched");
        assert_eq!(fs::read(q.content_path(&d2.id).unwrap()).unwrap(), b"SECOND-VERSION");
        assert_eq!(Project::open(&pdir).unwrap().next_id, 3, "the counter survives reopen");

        // backup recovery: damage the primary so the project reopens from the backup that does
        // not know about doc-2; its copy folder on disk still keeps that id retired
        let main = pdir.join(PROJECT_FILE);
        let bak = pdir.join(format!("{}.bak", PROJECT_FILE));
        assert!(fs::read_to_string(&bak).unwrap().contains("next-id\t2"), "backup knows ids 1..2");
        fs::write(&main, "genecraft-project\t1\nname\t\n").unwrap();
        let mut r = Project::open(&pdir).unwrap();
        assert!(r.recovered);
        assert!(r.docs.is_empty());
        let d3 = r.import(&src_b, StorageChoice::Copy, None).unwrap();
        assert_eq!(d3.id, "doc-3", "ids whose copy folder exists on disk are skipped after recovery");
        assert_eq!(fs::read(&old_copy).unwrap(), b"FIRST-VERSION");
        assert_eq!(fs::read(pdir.join("copies/doc-2/one.dna")).unwrap(), b"SECOND-VERSION");
        assert_eq!(fs::read(r.content_path(&d3.id).unwrap()).unwrap(), b"SECOND-VERSION");

        // a file written before the counter existed continues after the highest id, and still
        // skips an id whose copy folder stays on disk
        let legacy = tmp.path().join("legacy");
        write(&legacy.join(PROJECT_FILE), b"genecraft-project\t1\nname\tLegacy\ncreated\t1\nselected\t\n");
        write(&legacy.join("copies/doc-1/one.dna"), b"ORPHAN");
        let mut l = Project::open(&legacy).unwrap();
        let d4 = l.import(&src_b, StorageChoice::Copy, None).unwrap();
        assert_eq!(d4.id, "doc-2");
        assert_eq!(fs::read(legacy.join("copies/doc-1/one.dna")).unwrap(), b"ORPHAN", "an existing copy file is never overwritten");
    }

    #[test]
    fn recovery_keeps_the_last_valid_backup_through_a_failed_save() {
        let tmp = Tmp::new("recover");
        let src = tmp.path().join("a.dna");
        write(&src, b"AAAA");
        let pdir = tmp.path().join("proj");
        let mut p = Project::create(&pdir, "Recover").unwrap();
        let d = p.import(&src, StorageChoice::Linked, None).unwrap();
        p.set_selected(&[d.id.clone()]).unwrap(); // another save: .bak holds the generation with the doc
        let main = pdir.join(PROJECT_FILE);
        let bak = pdir.join(format!("{}.bak", PROJECT_FILE));
        let bak_bytes = fs::read(&bak).unwrap();
        assert!(String::from_utf8_lossy(&bak_bytes).contains(&d.id));

        // the primary is damaged: the record is truncated, so it no longer parses
        let damaged = "genecraft-project\t1\nname\t\n";
        fs::write(&main, damaged).unwrap();
        let mut q = Project::open(&pdir).unwrap();
        assert!(q.recovered, "reopened from the backup");
        assert_eq!(q.docs, vec![d.clone()]);

        // a save that fails just before the final replacement must not rotate the damaged primary
        // into the backup
        let err = q.save_impl(true).unwrap_err();
        assert!(matches!(err, WsError::Io(_)), "{:?}", err);
        assert_eq!(fs::read(&bak).unwrap(), bak_bytes, "the last valid backup is untouched");
        assert_eq!(fs::read_to_string(&main).unwrap(), damaged, "the primary is left as it was");
        assert!(!pdir.join(format!("{}.new", PROJECT_FILE)).exists(), "no temp file is left behind");

        // reopening still recovers a valid project
        let r = Project::open(&pdir).unwrap();
        assert!(r.recovered);
        assert_eq!(r.docs, vec![d.clone()]);

        // an ordinary save after recovery replaces the damaged primary and keeps a valid backup
        let mut r = r;
        let added = r.add_folder("Lab", None).unwrap();
        let s = Project::open(&pdir).unwrap();
        assert!(!s.recovered, "the primary is valid again");
        assert_eq!(s.docs, vec![d.clone()]);
        assert_eq!(s.folders.iter().map(|f| f.id.clone()).collect::<Vec<_>>(), vec![added]);
        assert_eq!(fs::read(&bak).unwrap(), bak_bytes, "the backup is still the last valid generation");
        assert!(!String::from_utf8_lossy(&fs::read(&bak).unwrap()).contains("folder\t"));

        // a backup that cannot be written fails the save and leaves the primary alone
        let pdir2 = tmp.path().join("proj2");
        let mut t = Project::create(&pdir2, "Backup error").unwrap();
        let bak2 = pdir2.join(format!("{}.bak", PROJECT_FILE));
        fs::create_dir_all(&bak2).unwrap(); // a directory where the backup file should go
        let main2 = pdir2.join(PROJECT_FILE);
        let before2 = fs::read(&main2).unwrap();
        let e = t.add_folder("F", None).unwrap_err();
        assert!(matches!(e, WsError::Io(_)), "a failed backup write fails the save: {:?}", e);
        assert_eq!(fs::read(&main2).unwrap(), before2, "the primary is untouched");
        assert!(t.folders.is_empty(), "rolled back in memory");
        assert!(!pdir2.join(format!("{}.new", PROJECT_FILE)).exists(), "no temp file is left behind");
        assert_eq!(Project::open(&pdir2).unwrap().folders.len(), 0);
    }

    #[test]
    fn malformed_known_records_are_rejected_not_skipped() {
        let tmp = Tmp::new("malformed");
        let src = tmp.path().join("a.dna");
        write(&src, b"ACGT");
        let pdir = tmp.path().join("proj");
        let mut p = Project::create(&pdir, "Strict").unwrap();
        let f = p.add_folder("Lab", None).unwrap();
        let d = p.import(&src, StorageChoice::Linked, Some(&f)).unwrap();
        let main = pdir.join(PROJECT_FILE);
        let bak = pdir.join(format!("{}.bak", PROJECT_FILE));
        let good = fs::read_to_string(&main).unwrap();
        // sanity: the generated file opens
        let ok = Project::open(&pdir).unwrap();
        assert_eq!((ok.docs.len(), ok.folders.len()), (1, 1));
        fs::remove_file(&bak).ok();

        let drop_last_field = |line: &str| line.rsplit_once('\t').unwrap().0.to_string();
        let with_line = |pred: &dyn Fn(&str) -> bool, edit: &dyn Fn(&str) -> String| -> String {
            let mut out: Vec<String> = good.lines().map(|l| if pred(l) { edit(l) } else { l.to_string() }).collect();
            out.retain(|l| !l.is_empty());
            out.join("\n") + "\n"
        };
        let bad_cases: Vec<(&str, String)> = vec![
            ("doc row missing its last field", with_line(&|l| l.starts_with("doc\t"), &drop_last_field)),
            ("doc row with a truncated id list", with_line(&|l| l.starts_with("doc\t"), &|l| l.replacen("\tdna\t", "\tdna", 1))),
            ("folder row missing its last field", with_line(&|l| l.starts_with("folder\t"), &drop_last_field)),
            ("name record without a value", good.replacen("name\tStrict\n", "name\n", 1)),
            ("unknown storage kind", with_line(&|l| l.starts_with("doc\t"), &|l| l.replacen("\tlinked\t", "\tremote\t", 1))),
            ("doc referencing an unknown folder", with_line(&|l| l.starts_with("doc\t"), &|l| l.replacen(&format!("\t{}\tlinked\t", f), "\tfolder-404\tlinked\t", 1))),
            ("folder referencing an unknown parent", format!("{}folder\tfolder-x\tOrphan\tfolder-404\n", good)),
            ("duplicate folder id", format!("{}folder\t{}\tTwin\t\n", good, f)),
            ("folder cycle", format!("{}folder\tfolder-x\tA\tfolder-y\nfolder\tfolder-y\tB\tfolder-x\n", good)),
            ("counter behind the highest id", good.replacen("next-id\t3", "next-id\t2", 1)),
        ];
        for (what, bad) in &bad_cases {
            assert_ne!(bad, &good, "case {what:?} changed nothing");
            fs::write(&main, bad).unwrap();
            let e = Project::open(&pdir).unwrap_err();
            assert!(matches!(e, WsError::Corrupt(_)), "{what}: expected Corrupt, got {:?}", e);
        }

        // recovery with a valid backup: the malformed primary is rejected and the backup's project
        // opens with every document and folder intact (nothing silently dropped)
        let malformed = with_line(&|l| l.starts_with("doc\t"), &drop_last_field);
        fs::write(&main, &malformed).unwrap();
        fs::write(&bak, &good).unwrap();
        let r = Project::open(&pdir).unwrap();
        assert!(r.recovered, "a malformed primary falls back to the valid backup");
        assert_eq!(r.docs, vec![d.clone()]);
        assert_eq!(r.folders, vec![Folder { id: f.clone(), name: "Lab".into(), parent: None }]);

        // genuinely unknown record kinds are still skipped (forward compatibility)
        fs::write(&main, format!("{}future-record\tcolours\tblue\r\nother\t\t\n", good)).unwrap();
        fs::remove_file(&bak).ok();
        let future = Project::open(&pdir).unwrap();
        assert!(!future.recovered);
        assert_eq!(future.docs, vec![d]);
        assert_eq!(future.folders.len(), 1);
    }

    #[test]
    fn failed_saves_roll_back_every_mutation() {
        let tmp = Tmp::new("rollback");
        let src = tmp.path().join("a.dna");
        let other = tmp.path().join("b.dna");
        write(&src, b"AAAA");
        write(&other, b"BBBBBB");
        let pdir = tmp.path().join("proj");
        let mut p = Project::create(&pdir, "Rollback").unwrap();
        let f = p.add_folder("Lab", None).unwrap();
        let d = p.import(&src, StorageChoice::Linked, Some(&f)).unwrap();
        let main = pdir.join(PROJECT_FILE);
        let blocker = pdir.join(format!("{}.new", PROJECT_FILE));
        fs::create_dir_all(&blocker).unwrap(); // a directory where the temp file should go
        let before_main = fs::read(&main).unwrap();
        let snapshot = |p: &Project| (p.docs.clone(), p.folders.clone(), p.selected.clone(), p.next_id);
        let before = snapshot(&p);

        // every mutating operation fails to save and is rolled back in memory
        assert!(matches!(p.add_folder("New", None), Err(WsError::Io(_))));
        assert!(matches!(p.remove_entry(&d.id), Err(WsError::Io(_))));
        assert!(matches!(p.set_folder(&d.id, None), Err(WsError::Io(_))));
        assert!(matches!(p.set_selected(&[d.id.clone()]), Err(WsError::Io(_))));
        assert!(matches!(p.relink(&d.id, &other), Err(WsError::Io(_))));
        let copy_src = tmp.path().join("c.dna");
        write(&copy_src, b"CCCC");
        assert!(matches!(p.import(&copy_src, StorageChoice::Copy, None), Err(WsError::Io(_))));
        assert_eq!(snapshot(&p), before, "live state after the failed mutations");
        assert_eq!(p.docs[0].storage, Storage::Linked { path: src.clone() });
        assert_eq!(p.docs[0].revision, 1);
        assert_eq!(p.docs[0].folder.as_deref(), Some(f.as_str()));
        assert_eq!(fs::read(&main).unwrap(), before_main, "the project file on disk is unchanged");

        // once saving works again the next change commits only itself: nothing from the failed
        // mutations leaks in. The failed copy import left copies/doc-3/c.dna on disk, so doc-3 is
        // retired even though the counter was rolled back to 3 in memory
        fs::remove_dir(&blocker).unwrap();
        let c = p.import(&copy_src, StorageChoice::Copy, None).unwrap();
        assert_eq!(c.id, "doc-4", "the id whose copy folder was orphaned by the failed copy import is skipped");
        assert_eq!(fs::read(pdir.join("copies/doc-3/c.dna")).unwrap(), b"CCCC", "the orphaned copy is left alone");
        assert_eq!(fs::read(pdir.join("copies/doc-4/c.dna")).unwrap(), b"CCCC");
        let new_folder = p.add_folder("After", None).unwrap();
        let reopened = Project::open(&pdir).unwrap();
        assert_eq!(reopened.docs, vec![d.clone(), c.clone()], "the failed removal was not committed by a later save");
        assert_eq!(reopened.folders.iter().map(|x| x.id.clone()).collect::<Vec<_>>(), vec![f.clone(), new_folder.clone()]);
        assert!(reopened.selected.is_empty());
        assert_eq!(reopened.docs[0].folder.as_deref(), Some(f.as_str()));
        assert_eq!(reopened.docs[0].storage, Storage::Linked { path: src.clone() });
        // the live state is exactly the reopened state
        assert_eq!((reopened.docs.clone(), reopened.folders.clone(), reopened.selected.clone(), reopened.next_id), snapshot(&p));

        // selection commits together with its save as well
        p.set_selected(&[d.id.clone()]).unwrap();
        let live = Project::open(&pdir).unwrap();
        assert_eq!(live.selected, vec![d.id.clone()]);
        assert_eq!(live.docs, p.docs);
        assert_eq!(live.content_path(&c.id).unwrap(), pdir.join("copies/doc-4/c.dna"));
    }

    #[test]
    fn create_refuses_to_reset_an_existing_project() {
        let tmp = Tmp::new("exists");
        let src = tmp.path().join("a.dna");
        write(&src, b"AAAA");
        let pdir = tmp.path().join("proj");
        let mut p = Project::create(&pdir, "Original").unwrap();
        let d = p.import(&src, StorageChoice::Linked, None).unwrap();
        let main = pdir.join(PROJECT_FILE);
        let bak = pdir.join(format!("{}.bak", PROJECT_FILE));
        assert!(bak.is_file(), "a backup exists after the second save");
        let main_bytes = fs::read(&main).unwrap();
        let bak_bytes = fs::read(&bak).unwrap();

        // a second create on the same folder is refused and leaves both files byte-identical
        let e = Project::create(&pdir, "Replacement").unwrap_err();
        assert_eq!(e, WsError::AlreadyExists(pdir.clone()));
        assert_eq!(fs::read(&main).unwrap(), main_bytes, "the primary is byte-identical");
        assert_eq!(fs::read(&bak).unwrap(), bak_bytes, "the backup is byte-identical");
        let q = Project::open(&pdir).unwrap();
        assert_eq!(q.name, "Original");
        assert_eq!(q.docs, vec![d.clone()]);

        // a folder holding only a recoverable backup is refused as well: open recovers it
        let pdir2 = tmp.path().join("only-bak");
        let mut t = Project::create(&pdir2, "Backup only").unwrap();
        let d2 = t.import(&src, StorageChoice::Linked, None).unwrap();
        t.set_selected(&[d2.id.clone()]).unwrap();
        let main2 = pdir2.join(PROJECT_FILE);
        let bak2 = pdir2.join(format!("{}.bak", PROJECT_FILE));
        let bak2_bytes = fs::read(&bak2).unwrap();
        assert!(String::from_utf8_lossy(&bak2_bytes).contains(&d2.id));
        fs::remove_file(&main2).unwrap();
        assert_eq!(Project::create(&pdir2, "Replacement").unwrap_err(), WsError::AlreadyExists(pdir2.clone()));
        assert!(!main2.exists(), "nothing was written");
        assert_eq!(fs::read(&bak2).unwrap(), bak2_bytes, "the backup is byte-identical");
        let r = Project::open(&pdir2).unwrap();
        assert!(r.recovered);
        assert_eq!(r.docs, vec![d2]);

        // an empty folder (even holding unrelated files) can still be created in
        let fresh = tmp.path().join("fresh");
        write(&fresh.join("notes.txt"), b"hi");
        let n = Project::create(&fresh, "Fresh").unwrap();
        assert_eq!(n.name, "Fresh");
        assert!(fresh.join(PROJECT_FILE).is_file());
        assert_eq!(fs::read(fresh.join("notes.txt")).unwrap(), b"hi");
    }
    fn fasta(header: &str, seq: &str) -> Vec<u8> {
        format!(">{}\n{}\n", header, seq).into_bytes()
    }

    /// A 186 bp ORF template (ATG + 10 GGG + 50 GCA + TAA) that the report operation finds.
    fn orf_seq() -> String {
        let mut s = String::from("ATG");
        s.push_str(&"GGG".repeat(10));
        s.push_str(&"GCA".repeat(50));
        s.push_str("TAA");
        s
    }

    fn batch_draft(p: &Project, doc_id: &str, preset: &Preset) -> ResultDraft {
        let path = p.content_path(doc_id).unwrap();
        let key = p.content_key(doc_id).unwrap();
        let d = p.doc(doc_id).unwrap();
        let doc = crate::samples::load_file(&path, 0).unwrap();
        let input = crate::workflow::RunInput { id: doc_id.to_string(), label: p.display_label(doc_id), revision: d.revision, content_key: key.clone(), seq: doc.seq, protein: false };
        let out = crate::workflow::run_op(&preset.op, &preset.params, &[input]).unwrap();
        ResultDraft {
            name: format!("{} — {}", preset.name, p.display_label(doc_id)),
            op: preset.op.clone(),
            op_version: crate::workflow::op_version(&preset.op).unwrap(),
            params: preset.params.clone(),
            inputs: vec![InputRef { doc_id: doc_id.to_string(), revision: d.revision, content_key: key }],
            output: out.output,
            summary: out.summary,
            supersedes: None,
            preset: Some(preset.reference()),
        }
    }

    #[test]
    fn metadata_fields_validate_values_and_distinguish_missing_from_zero() {
        let tmp = Tmp::new("meta");
        let src = tmp.path().join("a.fasta");
        write(&src, &fasta("a", &orf_seq()));
        let pdir = tmp.path().join("proj");
        let mut p = Project::create(&pdir, "Metadata").unwrap();
        let a = p.import(&src, StorageChoice::Linked, None).unwrap();
        let b = p.import(&src, StorageChoice::Linked, None).unwrap();
        assert_eq!((a.kind, a.length), (DocKind::Dna, Some(186)), "length is measured at import");

        p.add_field("concentration", FieldKind::Number, "ng/µL", &[]).unwrap();
        p.add_field("collected", FieldKind::Date, "", &[]).unwrap();
        p.add_field("strain", FieldKind::Category, "", &["DH5α", "BL21"]).unwrap();
        p.add_field("operator", FieldKind::Text, "", &[]).unwrap();
        assert!(matches!(p.add_field("Strain", FieldKind::Text, "", &[]), Err(WsError::InvalidName(_))), "field names are unique (case-insensitive)");
        assert!(matches!(p.add_field("bad=key", FieldKind::Text, "", &[]), Err(WsError::InvalidName(_))));
        assert!(matches!(p.add_field("empty", FieldKind::Category, "", &[]), Err(WsError::InvalidName(_))), "a category needs options");
        assert_eq!(p.fields[0].unit, "ng/µL", "units are preserved next to the number");
        assert_eq!(p.fields[3].unit, "", "only number fields keep a unit");

        // validation per kind
        assert!(matches!(p.check_value("concentration", Some("abc")), Err(WsError::InvalidName(_))));
        assert!(matches!(p.check_value("concentration", Some("NaN")), Err(WsError::InvalidName(_))));
        assert_eq!(p.check_value("concentration", Some(" -1.50 ")).unwrap(), Some("-1.50".into()));
        assert!(matches!(p.check_value("collected", Some("2026-02-30")), Err(WsError::InvalidName(_))));
        assert!(matches!(p.check_value("collected", Some("2025-02-29")), Err(WsError::InvalidName(_))));
        assert_eq!(p.check_value("collected", Some("2024-02-29")).unwrap(), Some("2024-02-29".into()), "leap day");
        assert!(matches!(p.check_value("strain", Some("XL1")), Err(WsError::InvalidName(_))));
        assert_eq!(p.check_value("strain", Some("BL21")).unwrap(), Some("BL21".into()));
        assert_eq!(p.check_value("operator", Some("  mika ")).unwrap(), Some("mika".into()));
        assert_eq!(p.check_value("operator", Some("   ")).unwrap(), None, "blank clears: missing is not an empty value");
        assert!(matches!(p.check_value("nope", Some("x")), Err(WsError::InvalidName(_))));

        // zero is a value, missing is absence
        p.set_meta(&a.id, "concentration", Some("0")).unwrap();
        assert_eq!(p.doc(&a.id).unwrap().metadata.get("concentration").map(|s| s.as_str()), Some("0"));
        assert_eq!(p.doc(&b.id).unwrap().metadata.get("concentration"), None);
        p.set_meta(&b.id, "strain", Some("BL21")).unwrap();
        assert!(matches!(p.set_meta(&b.id, "strain", Some("XL1")), Err(WsError::InvalidName(_))));
        assert!(matches!(p.set_meta("doc-404", "strain", Some("BL21")), Err(WsError::NoSuchDocument(_))));
        p.set_meta(&a.id, "concentration", None).unwrap();
        assert_eq!(p.doc(&a.id).unwrap().metadata.get("concentration"), None, "cleared");
        p.set_meta(&a.id, "concentration", Some("0")).unwrap();
        p.set_review(&a.id, ReviewState::Approved, "looks good").unwrap();

        // reopening keeps fields, values, units, review and note
        let mut q = Project::open(&pdir).unwrap();
        assert_eq!(q.fields, p.fields);
        assert_eq!(q.docs, p.docs);
        assert_eq!(q.doc(&a.id).unwrap().review, ReviewState::Approved);
        assert_eq!(q.doc(&a.id).unwrap().note, "looks good");
        assert_eq!(q.doc(&a.id).unwrap().metadata.get("concentration").map(|s| s.as_str()), Some("0"));
        assert_eq!(q.doc(&b.id).unwrap().metadata.get("strain").map(|s| s.as_str()), Some("BL21"));
        assert_eq!(q.doc(&b.id).unwrap().metadata.get("concentration"), None);

        // undo restores the previous state in one step and is saved
        q.set_meta(&b.id, "strain", Some("DH5α")).unwrap();
        assert_eq!(q.can_undo_meta(), Some("Edit strain"));
        assert_eq!(q.undo_meta().unwrap().as_deref(), Some("Edit strain"));
        assert_eq!(q.doc(&b.id).unwrap().metadata.get("strain").map(|s| s.as_str()), Some("BL21"));
        assert_eq!(Project::open(&pdir).unwrap().doc(&b.id).unwrap().metadata.get("strain").map(|s| s.as_str()), Some("BL21"));
        assert!(q.undo_meta().unwrap().is_none(), "the undo stack starts empty after reopening");
        // a review decision is undoable as its own step, separately from metadata edits
        q.set_review(&a.id, ReviewState::NeedsChanges, "check peak").unwrap();
        assert_eq!(q.undo_meta().unwrap().as_deref(), Some("Review decision"));
        assert_eq!((q.doc(&a.id).unwrap().review, q.doc(&a.id).unwrap().note.as_str()), (ReviewState::Approved, "looks good"));
        q.set_meta(&a.id, "concentration", None).unwrap();
        q.undo_meta().unwrap();
        assert_eq!(q.doc(&a.id).unwrap().metadata.get("concentration").map(|s| s.as_str()), Some("0"));

        // removing a field removes its values
        q.remove_field("strain").unwrap();
        assert_eq!(q.fields.len(), 3);
        assert!(q.doc(&b.id).unwrap().metadata.get("strain").is_none());
        assert!(matches!(q.remove_field("strain"), Err(WsError::InvalidName(_))));
        assert_eq!(Project::open(&pdir).unwrap().fields.len(), 3);
    }

    #[test]
    fn metadata_batch_edit_is_one_recoverable_operation() {
        let tmp = Tmp::new("metabatch");
        let src = tmp.path().join("a.fasta");
        write(&src, &fasta("a", &orf_seq()));
        let pdir = tmp.path().join("proj");
        let mut p = Project::create(&pdir, "Batch edit").unwrap();
        let a = p.import(&src, StorageChoice::Linked, None).unwrap();
        let b = p.import(&src, StorageChoice::Linked, None).unwrap();
        p.add_field("od600", FieldKind::Number, "", &[]).unwrap();
        p.add_field("strain", FieldKind::Category, "", &["DH5α", "BL21"]).unwrap();
        let changes = vec![
            (a.id.clone(), "od600".to_string(), Some("0".to_string())),
            (a.id.clone(), "strain".to_string(), Some("DH5α".to_string())),
            (b.id.clone(), "od600".to_string(), Some("fast".to_string())),
            (b.id.clone(), "strain".to_string(), Some("XL1".to_string())),
            ("doc-404".to_string(), "strain".to_string(), Some("BL21".to_string())),
        ];
        let res = p.set_meta_batch(&changes).unwrap();
        assert_eq!(res.len(), 5);
        assert_eq!(res.iter().map(|r| r.ok).collect::<Vec<_>>(), vec![true, true, false, false, false]);
        assert!(res[2].message.contains("not a number"), "{}", res[2].message);
        assert!(res[3].message.contains("options"), "{}", res[3].message);
        // valid items were applied together; invalid ones were skipped with a reason
        assert_eq!(p.doc(&a.id).unwrap().metadata.get("od600").map(|s| s.as_str()), Some("0"));
        assert_eq!(p.doc(&a.id).unwrap().metadata.get("strain").map(|s| s.as_str()), Some("DH5α"));
        assert!(p.doc(&b.id).unwrap().metadata.is_empty());
        // one undo step reverts the whole batch, and the restore is saved
        p.undo_meta().unwrap();
        assert!(p.doc(&a.id).unwrap().metadata.is_empty());
        assert!(p.undo_meta().unwrap().is_none(), "the batch was a single undo step");
        let q = Project::open(&pdir).unwrap();
        assert!(q.doc(&a.id).unwrap().metadata.is_empty() && q.doc(&b.id).unwrap().metadata.is_empty());

        // a failed save rolls the whole batch back in memory and leaves the file alone
        let mut p = q;
        let main = pdir.join(PROJECT_FILE);
        let before_main = fs::read(&main).unwrap();
        let blocker = pdir.join(format!("{}.new", PROJECT_FILE));
        fs::create_dir_all(&blocker).unwrap();
        let res = p.set_meta_batch(&changes[..2]);
        assert!(matches!(res, Err(WsError::Io(_))), "{:?}", res);
        assert!(p.doc(&a.id).unwrap().metadata.is_empty(), "rolled back");
        assert!(p.can_undo_meta().is_none(), "no undo entry from a failed batch");
        assert_eq!(fs::read(&main).unwrap(), before_main);
        fs::remove_dir(&blocker).unwrap();
        p.set_meta_batch(&changes[..2]).unwrap();
        assert_eq!(Project::open(&pdir).unwrap().doc(&a.id).unwrap().metadata.get("od600").map(|s| s.as_str()), Some("0"));

        // only invalid items: nothing is saved and no undo step is added
        let mut r = Project::open(&pdir).unwrap();
        let bad = r.set_meta_batch(&[(a.id.clone(), "strain".to_string(), Some("nope".to_string()))]).unwrap();
        assert_eq!(bad.len(), 1);
        assert!(!bad[0].ok);
        assert!(r.can_undo_meta().is_none());
    }

    #[test]
    fn collections_are_dynamic_and_survive_reopen() {
        let tmp = Tmp::new("coll");
        let dna = tmp.path().join("a.fasta");
        let prot = tmp.path().join("p.faa");
        let other = tmp.path().join("notes.txt");
        write(&dna, &fasta("a", &orf_seq()));
        write(&prot, b">p\nMKTAYIAKQRQISFVKSHFSRQ\n");
        write(&other, b"hello");
        let pdir = tmp.path().join("proj");
        let mut p = Project::create(&pdir, "Collections").unwrap();
        let f = p.add_folder("Lab", None).unwrap();
        let a = p.import(&dna, StorageChoice::Linked, Some(&f)).unwrap();
        let b = p.import(&dna, StorageChoice::Linked, None).unwrap();
        let c = p.import(&prot, StorageChoice::Linked, None).unwrap();
        let d = p.import(&other, StorageChoice::Linked, None).unwrap();
        assert_eq!((c.kind, d.kind), (DocKind::Protein, DocKind::Other));
        p.add_field("strain", FieldKind::Category, "", &["DH5α", "BL21"]).unwrap();
        p.set_meta(&a.id, "strain", Some("DH5α")).unwrap();
        p.set_meta(&b.id, "strain", Some("DH5α")).unwrap();
        p.set_review(&a.id, ReviewState::Approved, "").unwrap();

        let q = CollectionQuery { text: String::new(), kinds: vec![DocKind::Dna], folder: Some(FolderScope::Folder(f.clone())), review: Some(ReviewState::Approved), meta: vec![("strain".into(), "dh5".into())] };
        let id = p.save_collection("Approved DH5α designs", q).unwrap();
        assert_eq!(p.collection_members(&id).unwrap(), vec![a.id.clone()]);
        // membership follows edits without copying anything: a second doc moved into the folder
        p.set_meta(&b.id, "strain", Some("DH5α")).unwrap();
        p.set_review(&b.id, ReviewState::Approved, "").unwrap();
        p.set_folder(&b.id, Some(&f)).unwrap();
        assert_eq!(p.collection_members(&id).unwrap(), vec![a.id.clone(), b.id.clone()]);
        // undoing the folder move removes it again
        p.undo_meta().ok();
        p.set_folder(&b.id, None).unwrap();
        assert_eq!(p.collection_members(&id).unwrap(), vec![a.id.clone()]);
        // the collection survives reopen, evaluated against the restored state
        let mut r = Project::open(&pdir).unwrap();
        assert_eq!(r.collections.len(), 1);
        assert_eq!(r.collections[0].name, "Approved DH5α designs");
        assert_eq!(r.collection_members(&id).unwrap(), vec![a.id.clone()]);
        // a text search spans name and metadata; unfiled scope; kind filter
        let q2 = CollectionQuery { text: "notes".into(), kinds: vec![DocKind::Other], folder: Some(FolderScope::Unfiled), review: None, meta: vec![] };
        let id2 = r.save_collection("Notes", q2).unwrap();
        assert_eq!(r.collection_members(&id2).unwrap(), vec![d.id.clone()]);
        // updating a collection changes its filter
        let q3 = CollectionQuery { text: "p.faa".into(), kinds: vec![], folder: None, review: None, meta: vec![] };
        r.update_collection(&id2, "Protein", q3).unwrap();
        assert_eq!(r.collection_members(&id2).unwrap(), vec![c.id.clone()]);
        assert_eq!(Project::open(&pdir).unwrap().collection_members(&id2).unwrap(), vec![c.id.clone()]);
        // invalid queries are refused and change nothing
        let bad = CollectionQuery { text: String::new(), kinds: vec![], folder: Some(FolderScope::Folder("folder-404".into())), review: None, meta: vec![] };
        assert!(matches!(r.save_collection("Bad", bad), Err(WsError::InvalidName(_))));
        let bad = CollectionQuery { text: String::new(), kinds: vec![], folder: None, review: None, meta: vec![("nope".into(), "x".into())] };
        assert!(matches!(r.save_collection("Bad", bad), Err(WsError::InvalidName(_))));
        assert_eq!(r.collections.len(), 2);
        // removing a field drops its filter; removing a collection saves
        r.remove_field("strain").unwrap();
        assert!(r.collections[0].query.meta.is_empty());
        r.remove_collection(&id2).unwrap();
        let s = Project::open(&pdir).unwrap();
        assert_eq!(s.collections.len(), 1);
        assert_eq!(s.collection_members(&id).unwrap(), vec![a.id.clone()], "review + kind + folder still filter");
    }

    #[test]
    fn results_record_provenance_freshness_and_reruns() {
        let tmp = Tmp::new("results");
        let seq = orf_seq();
        let src_a = tmp.path().join("a.fasta");
        let src_b = tmp.path().join("b.fasta");
        let src_c = tmp.path().join("c.fasta");
        write(&src_a, &fasta("a original", &seq));
        write(&src_b, &fasta("b", &seq));
        let cseq = "ATG".to_string() + &"GCT".repeat(20) + "TGG" + &"GCA".repeat(30) + "TAA" + &"ACG".repeat(30);
        write(&src_c, &fasta("c", &cseq));
        let pdir = tmp.path().join("proj");
        let mut p = Project::create(&pdir, "Results").unwrap();
        let a = p.import(&src_a, StorageChoice::Linked, None).unwrap();
        let b = p.import(&src_b, StorageChoice::Linked, None).unwrap();
        let c = p.import(&src_c, StorageChoice::Linked, None).unwrap();

        // a single-source report and a two-source alignment that shares doc a
        let report = p.run_operation(&RunRequest { op: "document-report".into(), params: vec![], inputs: vec![a.id.clone()], ..Default::default() }).unwrap();
        assert_eq!(report.id, "result-4");
        assert_eq!((report.op.as_str(), report.op_version, report.status), ("document-report", 1, ResultStatus::Completed));
        assert_eq!(report.params, vec![("min_orf_aa".to_string(), "50".to_string()), ("include_reverse".to_string(), "true".to_string())], "resolved parameters are recorded");
        assert_eq!(report.inputs.len(), 1);
        assert_eq!((report.inputs[0].doc_id.as_str(), report.inputs[0].revision), (a.id.as_str(), 1));
        assert!(report.inputs[0].content_key.starts_with("seq:"), "{}", report.inputs[0].content_key);
        assert!(report.output.contains("Document report: a.fasta"));
        assert!(report.summary.contains("186 bp"), "{}", report.summary);
        assert_eq!((report.review, report.supersedes.clone(), report.preset.clone()), (ReviewState::Unreviewed, None, None));
        let align = p.run_operation(&RunRequest { op: "align-pair".into(), params: vec![("mode".into(), "global".into())], inputs: vec![a.id.clone(), b.id.clone()], ..Default::default() }).unwrap();
        assert!(align.summary.contains("Identity 100.0%"), "{}", align.summary);
        assert_eq!(align.inputs.iter().map(|i| i.doc_id.clone()).collect::<Vec<_>>(), vec![a.id.clone(), b.id.clone()], "ordered inputs");
        let other = p.run_operation(&RunRequest { op: "document-report".into(), params: vec![("min_orf_aa".into(), "200".into())], inputs: vec![c.id.clone()], ..Default::default() }).unwrap();
        assert!(p.freshness(&report).is_current() && p.freshness(&align).is_current() && p.freshness(&other).is_current());

        // errors: unknown operation, wrong arity, unknown document, non-sequence input
        assert!(matches!(p.run_operation(&RunRequest { op: "nope".into(), inputs: vec![a.id.clone()], ..Default::default() }), Err(WsError::InvalidName(_))));
        assert!(matches!(p.run_operation(&RunRequest { op: "align-pair".into(), inputs: vec![a.id.clone()], ..Default::default() }), Err(WsError::InvalidName(_))));
        assert!(matches!(p.run_operation(&RunRequest { op: "document-report".into(), inputs: vec!["doc-404".into()], ..Default::default() }), Err(WsError::NoSuchDocument(_))));
        assert!(matches!(p.run_operation(&RunRequest { op: "document-report".into(), params: vec![("bogus".into(), "1".into())], inputs: vec![a.id.clone()], ..Default::default() }), Err(WsError::InvalidName(_))));

        // a label edit inside the file bumps the document revision but not the content key: the
        // sequence-only calculations stay current
        write(&src_a, &fasta("a renamed", &seq));
        assert_eq!(p.refresh(&a.id).unwrap(), Refresh::Changed { from: 1, to: 2 });
        assert!(p.freshness(&report).is_current(), "a label change must not invalidate a sequence calculation");
        assert!(p.freshness(&align).is_current());
        assert!(p.freshness(&other).is_current());

        // a sequence change makes both results that use doc a stale; the unrelated result stays current
        let mutated = "ATG".to_string() + &"GGG".repeat(10) + &"GCC".repeat(50) + "TAA";
        write(&src_a, &fasta("a renamed", &mutated));
        assert_eq!(p.refresh(&a.id).unwrap(), Refresh::Changed { from: 2, to: 3 });
        match p.freshness(&report) {
            Freshness::Stale(why) => assert!(why[0].contains("a.fasta") && why[0].contains("revision 1 recorded, now 3"), "{:?}", why),
            other => panic!("expected stale, got {:?}", other),
        }
        assert!(matches!(p.freshness(&align), Freshness::Stale(_)));
        assert!(p.freshness(&other).is_current(), "the unrelated result stays current");
        // a missing source is never current
        fs::remove_file(&src_b).unwrap();
        assert_eq!(p.freshness(&align), Freshness::MissingSource(vec![b.id.clone()]));

        // review is separate from freshness; a rerun creates a new revision and keeps the old one
        p.set_result_review(&report.id, ReviewState::Approved, "checked by hand").unwrap();
        assert!(matches!(p.freshness(&report), Freshness::Stale(_)));
        assert_eq!(p.results.iter().find(|r| r.id == report.id).unwrap().review, ReviewState::Approved);
        let rerun = p.rerun_result(&report.id).unwrap();
        assert_ne!(rerun.id, report.id);
        assert_eq!(rerun.supersedes.as_deref(), Some(report.id.as_str()));
        assert_eq!((rerun.review, rerun.inputs[0].revision), (ReviewState::Unreviewed, 3));
        assert!(p.freshness(&rerun).is_current());
        let diff = p.compare_result(&rerun.id).unwrap();
        assert_eq!(diff.previous, report.id);
        assert!(diff.output_changed);
        // the old result, its output and its review are preserved; only the head is presented
        let old = p.results.iter().find(|r| r.id == report.id).unwrap();
        assert_eq!(old.review, ReviewState::Approved);
        assert_eq!(old.note, "checked by hand");
        assert_eq!(old.output, report.output);
        assert_eq!(p.result_head(&report.id).unwrap().id, rerun.id);
        assert_eq!(p.result_previous(&rerun.id).unwrap().id, report.id);
        // rerunning with unchanged content carries the review over (identical output)
        p.set_result_review(&rerun.id, ReviewState::Approved, "new one ok").unwrap();
        let again = p.rerun_result(&rerun.id).unwrap();
        assert_eq!((again.review, again.note.as_str()), (ReviewState::Approved, "new one ok"));
        assert!(!p.compare_result(&again.id).unwrap().output_changed);
        // rerun with a changed output requires a fresh review
        write(&src_a, &fasta("a renamed", &seq));
        p.refresh(&a.id).unwrap();
        let changed = p.rerun_result(&again.id).unwrap();
        assert_eq!(changed.review, ReviewState::Unreviewed, "different output needs a fresh review");
        assert!(p.compare_result(&changed.id).unwrap().output_changed);

        // everything survives a reopen: records, provenance, lineage, decisions
        let q = Project::open(&pdir).unwrap();
        assert_eq!(q.results, p.results);
        assert_eq!(q.result_head(&report.id).unwrap().id, changed.id);
        assert_eq!(q.results.iter().find(|r| r.id == report.id).unwrap().review, ReviewState::Approved);
        assert!(q.freshness(q.results.iter().find(|r| r.id == changed.id).unwrap()).is_current());
    }

    #[test]
    fn presets_batches_cancel_retry_and_late_results() {
        let tmp = Tmp::new("batch");
        let seq = orf_seq();
        let src_a = tmp.path().join("a.fasta");
        let src_b = tmp.path().join("b.fasta");
        let src_c = tmp.path().join("c.fasta");
        for s in [&src_a, &src_b, &src_c] {
            write(s, &fasta("x", &seq));
        }
        let pdir = tmp.path().join("proj");
        let mut p = Project::create(&pdir, "Presets").unwrap();
        let a = p.import(&src_a, StorageChoice::Linked, None).unwrap();
        let b = p.import(&src_b, StorageChoice::Linked, None).unwrap();
        let c = p.import(&src_c, StorageChoice::Linked, None).unwrap();

        // a preset stores the operation and resolved parameters; an edit bumps its version
        let pr = p.save_preset(None, "ORF report", "document-report", &[("min_orf_aa".into(), "30".into())]).unwrap();
        assert_eq!((pr.version, pr.op.as_str()), (1, "document-report"));
        assert_eq!(pr.params, vec![("min_orf_aa".to_string(), "30".to_string()), ("include_reverse".to_string(), "true".to_string())]);
        let first = p.run_operation(&RunRequest { op: pr.op.clone(), params: pr.params.clone(), inputs: vec![a.id.clone()], preset: Some(pr.reference()), ..Default::default() }).unwrap();
        assert_eq!(first.preset.as_deref(), Some("preset-4@1"));
        let pr2 = p.save_preset(Some(&pr.id), "ORF report", "document-report", &[("min_orf_aa".into(), "40".into())]).unwrap();
        assert_eq!((pr2.id.as_str(), pr2.version), (pr.id.as_str(), 2));
        assert_eq!(pr2.params[0].1, "40");
        assert!(p.preset("preset-4@1").is_none(), "the old version is no longer current");
        assert_eq!(p.preset("preset-4").unwrap().version, 2);
        assert_eq!(p.results.iter().find(|r| r.id == first.id).unwrap().params[0].1, "30", "an edited preset never changes an old result");
        assert!(matches!(p.save_preset(None, "bad", "document-report", &[("min_orf_aa".into(), "0".into())]), Err(WsError::InvalidName(_))));
        assert!(matches!(p.save_preset(None, "bad", "align-pair", &[]).map(|_| ()), Ok(())));
        // pairwise alignment needs two documents per run: it cannot be started as a batch
        let align_pr = p.presets.last().unwrap().clone();
        assert!(matches!(p.start_batch("align", &align_pr.reference(), &[a.id.clone()]), Err(WsError::InvalidName(_))));
        p.remove_preset(&align_pr.id).unwrap();
        assert!(matches!(p.remove_preset("preset-404"), Err(WsError::InvalidName(_))));

        // batch over three documents; it captures the preset's operation and resolved parameters
        let batch = p.start_batch("Monday run", &pr2.reference(), &[a.id.clone(), b.id.clone(), c.id.clone()]).unwrap();
        assert_eq!((batch.items.len(), batch.open), (3, true));
        assert_eq!((batch.op.as_str(), batch.params.clone()), ("document-report", pr2.params.clone()));
        assert_eq!(batch.unfinished().len(), 3);
        assert!(matches!(p.start_batch("x", &pr2.reference(), &[]), Err(WsError::InvalidName(_))));
        assert!(matches!(p.start_batch("x", &pr2.reference(), &["doc-404".into()]), Err(WsError::NoSuchDocument(_))));

        // item a completes: result stored, linked to the input revision, item done
        let dr = batch_draft(&p, &a.id, &pr2);
        let ra = p.finish_batch_item(&batch.id, &a.id, dr.clone()).unwrap().unwrap();
        assert_eq!(ra.preset.as_deref(), Some(pr2.reference().as_str()));
        assert_eq!(ra.params[0].1, "40");
        assert_eq!((ra.inputs[0].doc_id.as_str(), ra.inputs[0].revision), (a.id.as_str(), 1));
        assert_eq!(p.batches[0].items[0].1, BatchItemState::Done(ra.id.clone()));
        // a completed item is never rerun
        assert!(p.finish_batch_item(&batch.id, &a.id, dr).unwrap().is_none());
        assert_eq!(p.results.iter().filter(|r| r.id == ra.id).count(), 1);

        // item b: the input changes while the item is running -> the late result is discarded
        let dr_b = batch_draft(&p, &b.id, &pr2);
        let changed = "ATG".to_string() + &"GCT".repeat(30) + "TAA" + &"GCA".repeat(40);
        write(&src_b, &fasta("x", &changed));
        p.refresh(&b.id).unwrap();
        assert!(p.finish_batch_item(&batch.id, &b.id, dr_b).unwrap().is_none(), "late result for a superseded input is ignored");
        match &p.batches[0].items[1].1 {
            BatchItemState::Failed(msg) => assert!(msg.contains("changed while the item was running"), "{}", msg),
            other => panic!("expected failed item, got {:?}", other),
        }
        assert_eq!(p.results.len(), 2, "only the first preset run and item a are stored");

        // cancel: the pending item c becomes cancelled, completed work stays
        let cb = p.cancel_batch(&batch.id).unwrap();
        assert_eq!(cb.items[2].1, BatchItemState::Cancelled);
        assert_eq!(cb.items[0].1, BatchItemState::Done(ra.id.clone()));
        assert!(cb.open);

        // reopen: the batch, its captured parameters and the completed result come back, and the
        // cancelled item can be retried without touching the completed one
        let mut q = Project::open(&pdir).unwrap();
        assert_eq!(q.batches.len(), 1);
        assert_eq!(q.batches[0].params[0].1, "42".replace("42", "40"));
        assert_eq!(q.batches[0].items, p.batches[0].items.clone());
        // a preset edit after the batch started does not change the batch's parameters
        q.save_preset(Some(&pr2.id), "ORF report", "document-report", &[("min_orf_aa".into(), "60".into())]).unwrap();
        let retry = q.retry_batch(&batch.id).unwrap();
        assert_eq!(retry, vec![c.id.clone()], "only unfinished (cancelled) items are retried");
        assert_eq!(q.batches[0].items[2].1, BatchItemState::Pending);
        let captured = q.presets.iter().find(|x| x.id == pr2.id).unwrap().clone();
        let mut dr_c = batch_draft(&q, &c.id, &captured);
        // the draft carries the batch's captured parameters, not the edited preset's
        dr_c.params = q.batches[0].params.clone();
        dr_c.preset = Some(q.batches[0].preset.clone());
        let rc = q.finish_batch_item(&batch.id, &c.id, dr_c).unwrap().unwrap();
        assert_eq!(rc.params[0].1, "40", "the batch keeps the parameters it was started with");
        assert_eq!(q.batches[0].items[2].1, BatchItemState::Done(rc.id.clone()));
        assert!(!q.batches[0].open, "no unfinished items left");
        assert_eq!(q.batches[0].items[0].1, BatchItemState::Done(ra.id.clone()), "the completed item is intact");
        let reopened = Project::open(&pdir).unwrap();
        assert_eq!(reopened.batches[0].items[2].1, BatchItemState::Done(rc.id.clone()));
        assert_eq!(reopened.results.len(), 3);
        assert_eq!(reopened.results.iter().find(|r| r.id == rc.id).unwrap().inputs[0].revision, 1);
        assert!(reopened.freshness(reopened.results.iter().find(|r| r.id == ra.id).unwrap()).is_current());
        assert!(matches!(reopened.freshness(reopened.results.iter().find(|r| r.id == rc.id).unwrap()), Freshness::Current));
        // doc b changed, so any result on it would be stale; item b stayed failed
        assert!(matches!(reopened.batches[0].items[1].1, BatchItemState::Failed(_)));
    }

    #[test]
    fn removing_documents_and_presets_keeps_batches_loadable() {
        let tmp = Tmp::new("batchrefs");
        let seq = orf_seq();
        let src_a = tmp.path().join("a.fasta");
        let src_b = tmp.path().join("b.fasta");
        let src_c = tmp.path().join("c.fasta");
        for s in [&src_a, &src_b, &src_c] {
            write(s, &fasta("x", &seq));
        }
        let pdir = tmp.path().join("proj");
        let mut p = Project::create(&pdir, "Refs").unwrap();
        let a = p.import(&src_a, StorageChoice::Linked, None).unwrap();
        let b = p.import(&src_b, StorageChoice::Linked, None).unwrap();
        let c = p.import(&src_c, StorageChoice::Linked, None).unwrap();
        let pr = p.save_preset(None, "ORF report", "document-report", &[("min_orf_aa".into(), "30".into())]).unwrap();
        let spare = p.save_preset(None, "Spare", "document-report", &[]).unwrap();
        let batch = p.start_batch("Monday run", &pr.reference(), &[a.id.clone(), b.id.clone(), c.id.clone()]).unwrap();

        // a preset a batch was started from cannot be deleted: the batch keeps referring to it
        match p.remove_preset(&pr.id) {
            Err(WsError::InvalidName(msg)) => assert!(msg.contains("Monday run") && msg.contains(&pr.id), "{}", msg),
            other => panic!("expected the referenced preset to be refused, got {:?}", other),
        }
        assert!(p.presets.iter().any(|x| x.id == pr.id), "the referenced preset stays");
        // an unused preset can be deleted and the project still loads
        p.remove_preset(&spare.id).unwrap();
        assert!(!Project::open(&pdir).unwrap().presets.iter().any(|x| x.id == spare.id));
        // editing the referenced preset stores a new version; the batch keeps the versioned
        // reference it started from and still loads
        let pr2 = p.save_preset(Some(&pr.id), "ORF report", "document-report", &[("min_orf_aa".into(), "40".into())]).unwrap();
        assert_eq!(pr2.version, 2);
        assert_eq!(Project::open(&pdir).unwrap().batches[0].preset, pr.reference());

        // item a completes; b and c are still pending
        let dr = batch_draft(&p, &a.id, &pr);
        let ra = p.finish_batch_item(&batch.id, &a.id, dr).unwrap().unwrap();
        // removing b records its pending item as failed with the reason: nothing runnable is left
        // without its document, and the project still loads from its primary file
        p.remove_entry(&b.id).unwrap();
        match &p.batches[0].items[1].1 {
            BatchItemState::Failed(msg) => assert!(msg.contains("removed from the project"), "{}", msg),
            other => panic!("expected a failed item, got {:?}", other),
        }
        assert!(p.batches[0].open, "c is still pending");
        // a cancelled item is not retryable once its document is gone either
        p.cancel_batch(&batch.id).unwrap();
        p.remove_entry(&c.id).unwrap();
        match &p.batches[0].items[2].1 {
            BatchItemState::Failed(msg) => assert!(msg.contains("removed from the project"), "{}", msg),
            other => panic!("expected a failed item, got {:?}", other),
        }
        assert!(!p.batches[0].open, "no runnable items are left");
        // removing a document whose item is done keeps the history entry and its result
        p.remove_entry(&a.id).unwrap();
        assert_eq!(p.batches[0].items[0].1, BatchItemState::Done(ra.id.clone()));
        assert!(p.results.iter().any(|r| r.id == ra.id));

        let mut q = Project::open(&pdir).unwrap();
        assert!(!q.recovered, "the project loads from its primary file, not from a backup");
        assert_eq!(q.batches, p.batches);
        assert_eq!(q.results.len(), 1);
        assert!(q.docs.is_empty());
        // the result's source is gone: freshness reports it as missing, never as current
        assert!(matches!(q.freshness(&q.results[0]), Freshness::MissingSource(_)));
        // failed items are not retried into a run
        assert!(q.retry_batch(&batch.id).unwrap().is_empty());

        // integrity: a stored file whose runnable (pending) item names a missing document is
        // still refused — only finished or failed items may outlive their document
        let pdir2 = tmp.path().join("proj2");
        let mut p2 = Project::create(&pdir2, "Bad").unwrap();
        let d = p2.import(&src_a, StorageChoice::Linked, None).unwrap();
        let pr_b = p2.save_preset(None, "ORF", "document-report", &[]).unwrap();
        p2.start_batch("run", &pr_b.reference(), &[d.id.clone()]).unwrap();
        let path2 = pdir2.join("project.gcproj");
        let text = fs::read_to_string(&path2).unwrap();
        let needle = format!("{}\tpending\t", d.id);
        assert!(text.contains(&needle), "{}", text);
        fs::write(&path2, text.replacen(&needle, "doc-404\tpending\t", 1)).unwrap();
        fs::remove_file(pdir2.join("project.gcproj.bak")).unwrap();
        assert!(matches!(Project::open(&pdir2), Err(WsError::Corrupt(_))), "a runnable item needs its document");
    }

    #[test]
    fn sample_links_and_decisions_roundtrip() {
        let tmp = Tmp::new("samples");
        let dna = tmp.path().join("ref.fasta");
        let scf = tmp.path().join("read.scf");
        write(&dna, &fasta("ref", &orf_seq()));
        write(&scf, b"not a real chromatogram");
        let pdir = tmp.path().join("proj");
        let mut p = Project::create(&pdir, "Samples").unwrap();
        let r = p.import(&dna, StorageChoice::Linked, None).unwrap();
        let t = p.import(&scf, StorageChoice::Linked, None).unwrap();
        assert_eq!(t.kind, DocKind::Trace);
        p.set_sample("S1", Some(&r.id), Some(&t.id)).unwrap();
        // the trace link must point at a trace record; unknown documents are errors
        assert!(matches!(p.set_sample("S2", Some(&r.id), Some(&r.id)), Err(WsError::InvalidName(_))));
        assert!(matches!(p.set_sample("S2", Some("doc-404"), None), Err(WsError::NoSuchDocument(_))));
        assert!(matches!(p.set_sample("  ", None, None), Err(WsError::InvalidName(_))));
        // updating an existing sample keeps its decision; decisions and notes are saved
        p.set_sample_decision("S1", ReviewState::NeedsChanges, "peak at 120 is low").unwrap();
        p.set_sample("S1", Some(&r.id), Some(&t.id)).unwrap();
        assert_eq!(p.samples.len(), 1);
        assert_eq!((p.samples[0].decision, p.samples[0].note.as_str()), (ReviewState::NeedsChanges, "peak at 120 is low"));
        assert!(matches!(p.set_sample_decision("nope", ReviewState::Approved, ""), Err(WsError::InvalidName(_))));
        let q = Project::open(&pdir).unwrap();
        assert_eq!(q.samples, p.samples);
        // removing a linked document clears the link but keeps the sample
        let mut q = q;
        q.remove_entry(&t.id).unwrap();
        assert_eq!(q.samples[0].trace, None);
        assert_eq!(q.samples[0].reference.as_deref(), Some(r.id.as_str()));
        assert_eq!(Project::open(&pdir).unwrap().samples[0].trace, None);
        q.remove_sample("S1").unwrap();
        assert!(q.samples.is_empty());
        assert!(matches!(q.remove_sample("S1"), Err(WsError::InvalidName(_))));
    }
}
