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

    /// Parse the text of a `project.gcproj` file. `next_id` continues after the highest id found.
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
        for (ln, line) in lines.enumerate() {
            if line.is_empty() {
                continue;
            }
            let f: Vec<&str> = line.split('\t').collect();
            match f[0] {
                "name" if f.len() == 2 => p.name = unesc(f[1])?,
                "created" if f.len() == 2 => p.created = f[1].parse().map_err(|_| WsError::Corrupt(format!("line {}: bad creation time", ln + 2)))?,
                "selected" if f.len() == 2 => {
                    p.selected = if f[1].is_empty() {
                        Vec::new()
                    } else {
                        let mut v = Vec::new();
                        for s in f[1].split(',') {
                            v.push(unesc(s)?);
                        }
                        v
                    };
                }
                "folder" if f.len() == 4 => {
                    let id = unesc(f[1])?;
                    max_id = max_id.max(id_number(&id));
                    p.folders.push(Folder {
                        id,
                        name: unesc(f[2])?,
                        parent: if f[3].is_empty() { None } else { Some(unesc(f[3])?) },
                    });
                }
                "doc" if f.len() == 11 => {
                    let id = unesc(f[1])?;
                    max_id = max_id.max(id_number(&id));
                    let storage = match f[5] {
                        "linked" => Storage::Linked { path: PathBuf::from(unesc(f[6])?) },
                        "copy" => Storage::Copy { file: unesc(f[7])? },
                        other => return Err(WsError::Corrupt(format!("line {}: unknown storage {:?}", ln + 2, other))),
                    };
                    let entry = DocEntry {
                        id,
                        name: unesc(f[2])?,
                        kind: DocKind::parse(f[3])?,
                        folder: if f[4].is_empty() { None } else { Some(unesc(f[4])?) },
                        storage,
                        revision: f[8].parse().map_err(|_| WsError::Corrupt(format!("line {}: bad revision", ln + 2)))?,
                        fingerprint: unesc(f[9])?,
                        imported_from: if f[10].is_empty() { None } else { Some(PathBuf::from(unesc(f[10])?)) },
                    };
                    if p.docs.iter().any(|d| d.id == entry.id) {
                        return Err(WsError::Corrupt(format!("line {}: duplicate document id {:?}", ln + 2, entry.id)));
                    }
                    p.docs.push(entry);
                }
                // Unknown record kinds are skipped so a file written by a compatible build still opens.
                _ => {}
            }
        }
        if p.name.is_empty() {
            return Err(WsError::Corrupt("the project has no name".into()));
        }
        Ok((p, max_id + 1))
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
    pub fn create(dir: &Path, name: &str) -> Result<Project, WsError> {
        let name = name.trim();
        if name.is_empty() {
            return Err(WsError::InvalidName("the project needs a name".into()));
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
    /// `.bak`, then `.new` replaces the project file. On any failure the previous file is untouched.
    pub fn save(&self) -> Result<(), WsError> {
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
        if main.is_file() {
            // keep the last good file as the backup; a failed copy is not fatal
            let _ = fs::copy(&main, &bak);
        }
        fs::rename(&tmp, &main).map_err(|e| WsError::Io(format!("{}: {}", main.display(), e)))?;
        Ok(())
    }

    fn alloc_id(&mut self, prefix: &str) -> String {
        let id = format!("{}-{}", prefix, self.next_id);
        self.next_id += 1;
        id
    }

    fn next_doc_id(&mut self) -> String {
        loop {
            let id = self.alloc_id("doc");
            if !self.docs.iter().any(|d| d.id == id) {
                return id;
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
        let id = self.alloc_id("folder");
        self.folders.push(Folder { id: id.clone(), name: name.to_string(), parent: parent.map(|s| s.to_string()) });
        self.save()?;
        Ok(id)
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
    /// source file itself is only ever read, never modified or moved.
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
        let id = self.next_doc_id();
        let storage = match choice {
            StorageChoice::Linked => Storage::Linked { path: src.to_path_buf() },
            StorageChoice::Copy => {
                let rel = format!("{}/{}/{}", COPIES_DIR, id, name);
                let dest = self.dir.join(&rel);
                if let Some(parent) = dest.parent() {
                    fs::create_dir_all(parent).map_err(|e| WsError::Io(format!("{}: {}", parent.display(), e)))?;
                }
                // a copy lives inside the project folder, so the project never touches `src`
                fs::write(&dest, &bytes).map_err(|e| WsError::Io(format!("{}: {}", dest.display(), e)))?;
                Storage::Copy { file: rel }
            }
        };
        let entry = DocEntry {
            id,
            name,
            kind: DocKind::from_path(src),
            folder: folder.map(|s| s.to_string()),
            storage,
            revision: 1,
            fingerprint: fingerprint(&bytes),
            imported_from: Some(src.to_path_buf()),
        };
        self.docs.push(entry.clone());
        if let Err(e) = self.save() {
            // roll the in-memory list back so it matches the saved project
            self.docs.retain(|d| d.id != entry.id);
            return Err(e);
        }
        Ok(entry)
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
    /// differs from the recorded revision the revision grows (external changes are detected).
    pub fn relink(&mut self, id: &str, new_path: &Path) -> Result<Relink, WsError> {
        let bytes = fs::read(new_path).map_err(|e| WsError::Io(format!("{}: {}", new_path.display(), e)))?;
        let fp = fingerprint(&bytes);
        let (rev, old_fp) = self.docs.iter().find(|d| d.id == id).map(|d| (d.revision, d.fingerprint.clone())).ok_or_else(|| WsError::NoSuchDocument(id.to_string()))?;
        let d = self.doc_mut(id)?;
        d.storage = Storage::Linked { path: new_path.to_path_buf() };
        if fp == old_fp {
            Ok(Relink::SameContent)
        } else {
            d.revision = rev + 1;
            d.fingerprint = fp;
            Ok(Relink::ChangedContent { from: rev, to: d.revision })
        }
    }

    /// Remove a document entry from the project. Only the project record is removed: the source
    /// file (or the project copy on disk) is never deleted. Returns the removed entry.
    pub fn remove_entry(&mut self, id: &str) -> Result<DocEntry, WsError> {
        let idx = self.docs.iter().position(|d| d.id == id).ok_or_else(|| WsError::NoSuchDocument(id.to_string()))?;
        let removed = self.docs.remove(idx);
        self.selected.retain(|s| s != id);
        self.save()?;
        Ok(removed)
    }

    /// Move a document to a folder (`None` = project root).
    pub fn set_folder(&mut self, id: &str, folder: Option<&str>) -> Result<(), WsError> {
        if let Some(f) = folder {
            if !self.folders.iter().any(|x| x.id == f) {
                return Err(WsError::InvalidName(format!("no folder {}", f)));
            }
        }
        self.doc_mut(id)?.folder = folder.map(|s| s.to_string());
        self.save()
    }

    /// Replace the selection (document ids) and save it with the project.
    pub fn set_selected(&mut self, ids: &[String]) -> Result<(), WsError> {
        self.selected = ids.iter().filter(|id| self.docs.iter().any(|d| &d.id == *id)).cloned().collect();
        self.save()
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
}
