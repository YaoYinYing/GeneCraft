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
            "dna" => DocKind::Dna,
            "scf" | "ab1" => DocKind::Trace,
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
                "doc\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\n",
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
            next_id: 1,
        };
        let mut max_id = 0u32;
        let mut stored_next: Option<u32> = None;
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
                    if f.len() != 11 {
                        return Err(bad(ln, "a document record needs 10 fields"));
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
                    };
                    if p.docs.iter().any(|d| d.id == entry.id) {
                        return Err(bad(ln, &format!("duplicate document id {:?}", entry.id)));
                    }
                    p.docs.push(entry);
                }
                // genuinely unknown record kinds are skipped (forward compatibility)
                _ => {}
            }
        }
        if p.name.is_empty() {
            return Err(WsError::Corrupt("the project has no name".into()));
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
            if !self.docs.iter().any(|d| d.id == id) && !self.folders.iter().any(|f| f.id == id) {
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
            let entry = DocEntry {
                id,
                name: name.clone(),
                kind,
                folder: folder.clone(),
                storage,
                revision: 1,
                fingerprint: fingerprint(&bytes),
                imported_from: Some(src.to_path_buf()),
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
                    let d = self.doc_mut(id)?;
                    d.revision = cur.0 + 1;
                    d.fingerprint = fp;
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
                Ok(Relink::ChangedContent { from: rev, to: rev + 1 })
            }
        })
    }

    /// Remove a document entry from the project. Only the project record is removed: the source
    /// file (or the project copy on disk) is never deleted. Returns the removed entry.
    pub fn remove_entry(&mut self, id: &str) -> Result<DocEntry, WsError> {
        let id = id.to_string();
        self.commit(|p| {
            let idx = p.docs.iter().position(|d| d.id == id).ok_or_else(|| WsError::NoSuchDocument(id.clone()))?;
            let removed = p.docs.remove(idx);
            p.selected.retain(|s| s != &id);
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
}
