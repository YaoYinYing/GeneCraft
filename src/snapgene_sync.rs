//! One-way sync (migration) of a SnapGene data folder into GeneCraft.
//!
//! SnapGene keeps a user's documents as `.dna` files in a data folder (`SnapGene Data` /
//! `Collections`, or wherever the user points us). [`sync`] imports every new or changed
//! `.dna` file into a GeneCraft-managed library folder, records each imported file in a small
//! SQLite manifest (`sync_files` table in `snapgene_sync.db`) and returns the primers found in
//! the documents (deduplicated by sequence) so they can join the primer database. Running the
//! first sync once migrates the collection; later syncs are incremental and only pick up new or
//! changed files. Nothing in the SnapGene folder is changed or deleted.

use crate::primer_db::{self, DbPrimer};
use rusqlite::{params, Connection};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// Manifest database in the GeneCraft configuration folder.
pub const DB_FILE: &str = "snapgene_sync.db";
/// Folder the imported `.dna` copies are written to.
pub const LIBRARY_DIR: &str = "snapgene_library";
/// Manifest table: one row per imported source file.
pub const TABLE: &str = "sync_files";

pub fn db_path() -> PathBuf {
    crate::settings::config_dir().join(DB_FILE)
}

pub fn library_dir() -> PathBuf {
    crate::settings::config_dir().join(LIBRARY_DIR)
}

/// Candidate SnapGene data folders on this machine (only those that exist), most likely first.
pub fn default_dirs() -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = Vec::new();
    let mut push = |p: PathBuf| {
        if p.is_dir() && !out.contains(&p) {
            out.push(p);
        }
    };
    if let Ok(p) = std::env::var("GENECRAFT_SNAPGENE_DIR") {
        if !p.trim().is_empty() {
            push(PathBuf::from(p.trim()));
        }
    }
    let home = std::env::var_os("HOME").map(PathBuf::from).or_else(|| std::env::var_os("USERPROFILE").map(PathBuf::from));
    if let Some(h) = &home {
        // macOS
        push(h.join("Library/Application Support/SnapGene"));
        push(h.join("Documents/SnapGene Data"));
        // Linux
        push(h.join(".local/share/SnapGene"));
        push(h.join(".config/SnapGene"));
        push(h.join("SnapGene"));
        // Windows
        push(h.join("Documents/SnapGene Data"));
        push(h.join("SnapGene Data"));
    }
    if let Some(appdata) = std::env::var_os("APPDATA").map(PathBuf::from) {
        push(appdata.join("SnapGene"));
        push(appdata.join("SnapGene Data"));
    }
    out
}

/// One row of the manifest.
#[derive(Clone, Debug, PartialEq)]
pub struct Record {
    /// Absolute path of the source file in the SnapGene folder.
    pub source: String,
    pub size: u64,
    pub mtime: u64,
    /// Fingerprint (CRC-32 and length) of the bytes that were imported.
    pub fingerprint: String,
    /// File name in the library folder.
    pub imported: String,
    pub imported_at: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SyncStatus {
    New,
    Changed,
    UpToDate,
    Unreadable,
}

impl SyncStatus {
    /// Short label for the dialog list.
    pub fn label(self) -> &'static str {
        match self {
            SyncStatus::New => crate::i18n::t("New"),
            SyncStatus::Changed => crate::i18n::t("Changed"),
            SyncStatus::UpToDate => crate::i18n::t("Up to date"),
            SyncStatus::Unreadable => crate::i18n::t("Unreadable"),
        }
    }
}

/// A `.dna` file found under the SnapGene folder, with what a sync would do with it.
#[derive(Clone, Debug, PartialEq)]
pub struct SyncEntry {
    pub source: String,
    pub name: String,
    /// Path relative to the scanned folder.
    pub rel: String,
    pub size: u64,
    pub status: SyncStatus,
    pub note: String,
}

/// What one sync did.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SyncReport {
    pub imported: usize,
    pub updated: usize,
    pub skipped: usize,
    pub unreadable: usize,
    /// Primers found in the imported documents that are not in the primer database yet.
    pub primers_added: Vec<DbPrimer>,
    pub library: PathBuf,
    pub messages: Vec<String>,
}

impl SyncReport {
    /// Files that were imported or updated by this sync.
    pub fn changed(&self) -> usize {
        self.imported + self.updated
    }
}

fn open_manifest(db: &Path) -> Result<Connection, String> {
    if let Some(p) = db.parent() {
        if !p.as_os_str().is_empty() {
            let _ = std::fs::create_dir_all(p);
        }
    }
    let conn = Connection::open(db).map_err(|e| format!("Cannot open {}: {}", db.display(), e))?;
    conn.execute(
        "CREATE TABLE IF NOT EXISTS sync_files (source TEXT PRIMARY KEY NOT NULL, size INTEGER NOT NULL, mtime INTEGER NOT NULL, fingerprint TEXT NOT NULL, imported TEXT NOT NULL, imported_at INTEGER NOT NULL)",
        [],
    )
    .map_err(|e| e.to_string())?;
    Ok(conn)
}

fn load_map(db: &Path) -> HashMap<String, Record> {
    let mut out = HashMap::new();
    if !db.exists() {
        return out;
    }
    let Ok(conn) = Connection::open_with_flags(db, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY) else {
        return out;
    };
    let Ok(mut st) = conn.prepare("SELECT source, size, mtime, fingerprint, imported, imported_at FROM sync_files") else {
        return out;
    };
    let Ok(rows) = st.query_map([], |r| {
        Ok(Record {
            source: r.get(0)?,
            size: r.get::<_, i64>(1)? as u64,
            mtime: r.get::<_, i64>(2)? as u64,
            fingerprint: r.get(3)?,
            imported: r.get(4)?,
            imported_at: r.get::<_, i64>(5)? as u64,
        })
    }) else {
        return out;
    };
    for r in rows.flatten() {
        out.insert(r.source.clone(), r);
    }
    out
}

/// The manifest rows, sorted by source path.
pub fn records(db: &Path) -> Vec<Record> {
    let mut v: Vec<Record> = load_map(db).into_values().collect();
    v.sort_by(|a, b| a.source.cmp(&b.source));
    v
}

fn walk(root: &Path, dir: &Path, skip: &Path, out: &mut Vec<(String, PathBuf)>, depth: usize) {
    if depth > 12 {
        return;
    }
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for ent in rd.flatten() {
        let p = ent.path();
        let name = ent.file_name().to_string_lossy().to_string();
        if name.starts_with('.') {
            continue;
        }
        let Ok(ft) = ent.file_type() else {
            continue;
        };
        if ft.is_dir() {
            if p == skip || name.eq_ignore_ascii_case(LIBRARY_DIR) {
                continue;
            }
            walk(root, &p, skip, out, depth + 1);
        } else if ft.is_file() && name.to_ascii_lowercase().ends_with(".dna") {
            // forward slashes on every OS so the relative path reads the same everywhere
            let rel = p
                .strip_prefix(root)
                .map(|r| r.components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect::<Vec<_>>().join("/"))
                .unwrap_or_else(|_| name.clone());
            out.push((rel, p));
        }
    }
}

/// Find the `.dna` files under `dir` and compare them with the manifest: `New`, `Changed`,
/// `UpToDate` or `Unreadable` (not a SnapGene `.dna` file / cannot be read).
pub fn scan(dir: &Path, db: &Path) -> Vec<SyncEntry> {
    let recs = load_map(db);
    let lib = library_dir();
    let mut files: Vec<(String, PathBuf)> = Vec::new();
    walk(dir, dir, &lib, &mut files, 0);
    files.sort_by(|a, b| a.0.to_lowercase().cmp(&b.0.to_lowercase()));
    let mut out = Vec::new();
    for (rel, path) in files {
        let name = path.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
        let source = path.display().to_string();
        let meta = std::fs::metadata(&path).ok();
        let size = meta.as_ref().map(|m| m.len()).unwrap_or(0);
        let make = |status: SyncStatus, note: &str| SyncEntry { source: source.clone(), name: name.clone(), rel: rel.clone(), size, status, note: note.to_string() };
        match std::fs::read(&path) {
            Err(e) => out.push(make(SyncStatus::Unreadable, &e.to_string())),
            Ok(bytes) => {
                if !crate::io_dna::is_dna_file(&bytes) {
                    out.push(make(SyncStatus::Unreadable, "not a SnapGene .dna file"));
                    continue;
                }
                let fp = crate::workspace::fingerprint(&bytes);
                let status = match recs.get(&source) {
                    None => SyncStatus::New,
                    Some(r) if r.fingerprint != fp => SyncStatus::Changed,
                    Some(_) => SyncStatus::UpToDate,
                };
                out.push(make(status, ""));
            }
        }
    }
    out
}

fn safe_stem(name: &str) -> String {
    let base = name.rsplit('/').next().unwrap_or(name);
    let stem = base.rsplit_once('.').map(|(s, _)| s).unwrap_or(base);
    let s: String = stem
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
        .collect();
    let t = s.trim_matches('_').to_string();
    if t.is_empty() {
        "document".to_string()
    } else {
        t.chars().take(40).collect()
    }
}

/// Import every new or changed `.dna` file under `dir` into `library`, recording each in the
/// manifest at `db` (`sync_files`) so a later sync only picks up new or changed files.
/// `existing_primers` is the current primer database: primers carried by the imported documents
/// that are not in it yet are returned in [`SyncReport::primers_added`] (deduplicated by
/// sequence).
pub fn sync(dir: &Path, db: &Path, library: &Path, existing_primers: &[DbPrimer]) -> Result<SyncReport, String> {
    if !dir.is_dir() {
        return Err(format!("{} is not a folder.", dir.display()));
    }
    let entries = scan(dir, db);
    let mut conn = open_manifest(db)?;
    std::fs::create_dir_all(library).map_err(|e| format!("Cannot create {}: {}", library.display(), e))?;
    let mut rep = SyncReport { library: library.to_path_buf(), ..Default::default() };
    let mut taken: Vec<DbPrimer> = existing_primers.to_vec();
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    for e in &entries {
        match e.status {
            SyncStatus::UpToDate => {
                rep.skipped += 1;
                continue;
            }
            SyncStatus::Unreadable => {
                rep.unreadable += 1;
                rep.messages.push(format!("{}: {}", e.rel, if e.note.is_empty() { "unreadable" } else { e.note.as_str() }));
                continue;
            }
            _ => {}
        }
        let path = Path::new(&e.source);
        let bytes = match std::fs::read(path) {
            Ok(b) => b,
            Err(err) => {
                rep.unreadable += 1;
                rep.messages.push(format!("{}: {}", e.rel, err));
                continue;
            }
        };
        let doc = match crate::io_seq::read_any(&bytes, &e.name) {
            Ok(d) => d,
            Err(err) => {
                rep.unreadable += 1;
                rep.messages.push(format!("{}: {}", e.rel, err));
                continue;
            }
        };
        let fp = crate::workspace::fingerprint(&bytes);
        let short = fp.split(':').next().unwrap_or("0");
        let imported = format!("{}-{}.dna", safe_stem(&e.name), &short[..short.len().min(8)]);
        let dest = library.join(&imported);
        if let Err(err) = std::fs::write(&dest, &bytes) {
            rep.unreadable += 1;
            rep.messages.push(format!("{}: {}", e.rel, err));
            continue;
        }
        let meta = std::fs::metadata(path).ok();
        let size = meta.as_ref().map(|m| m.len()).unwrap_or(bytes.len() as u64);
        let mtime = meta
            .as_ref()
            .and_then(|m| m.modified().ok())
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_secs())
            .unwrap_or(0);
        conn.execute(
            "INSERT INTO sync_files (source, size, mtime, fingerprint, imported, imported_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6) ON CONFLICT(source) DO UPDATE SET size = excluded.size, mtime = excluded.mtime, fingerprint = excluded.fingerprint, imported = excluded.imported, imported_at = excluded.imported_at",
            params![e.source, size as i64, mtime as i64, fp, imported, now as i64],
        )
        .map_err(|err| err.to_string())?;
        if e.status == SyncStatus::New {
            rep.imported += 1;
        } else {
            rep.updated += 1;
        }
        // primers carried by the document join the primer database (deduplicated by sequence)
        for p in &doc.primers {
            let seq = primer_db::clean_primer_sequence(&p.sequence);
            let name = if p.name.trim().is_empty() { format!("{} primer", safe_stem(&e.name)) } else { p.name.trim().to_string() };
            if primer_db::validate(&name, &seq).is_err() {
                continue;
            }
            if primer_db::find_by_sequence(&taken, &seq).is_some() {
                continue;
            }
            let note = if p.description.trim().is_empty() { format!("from {}", e.rel) } else { format!("from {} — {}", e.rel, p.description.trim()) };
            let entry = DbPrimer::new(primer_db::next_id(&taken), &name, &seq, "SnapGene", &note);
            taken.push(entry.clone());
            rep.primers_added.push(entry);
        }
    }
    Ok(rep)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{DnaDoc, Primer, Topology};
    use std::sync::atomic::{AtomicU32, Ordering};

    static N: AtomicU32 = AtomicU32::new(0);

    struct Tmp(PathBuf);
    impl Tmp {
        fn new(tag: &str) -> Tmp {
            let n = N.fetch_add(1, Ordering::SeqCst);
            let p = std::env::temp_dir().join(format!("genecraft-sgsync-{}-{}-{}", tag, std::process::id(), n));
            let _ = std::fs::remove_dir_all(&p);
            std::fs::create_dir_all(&p).unwrap();
            Tmp(p)
        }
        fn path(&self) -> &Path {
            &self.0
        }
    }
    impl Drop for Tmp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn dna_bytes(name: &str, seq: &[u8], primers: &[(&str, &str)]) -> Vec<u8> {
        let mut d = DnaDoc::new(0, name, seq.to_vec());
        d.topology = Topology::Circular;
        for (i, (n, s)) in primers.iter().enumerate() {
            let _ = d.add_primer(Primer::new(i as u32 + 1, n, s));
        }
        crate::io_dna::write_dna(&d)
    }

    fn write(path: &Path, bytes: &[u8]) {
        if let Some(p) = path.parent() {
            std::fs::create_dir_all(p).unwrap();
        }
        std::fs::write(path, bytes).unwrap();
    }

    #[test]
    fn first_sync_imports_and_later_syncs_only_pick_up_new_or_changed_files() {
        let tmp = Tmp::new("sync");
        let src = tmp.path().join("SnapGene Data");
        let db = tmp.path().join("cfg").join(DB_FILE);
        let lib = tmp.path().join("cfg").join(LIBRARY_DIR);
        let seq = b"ATGGCTGCTGAATTTGGCCATAAAACGTAGCTAGCTAGCTAGCTAGCTAGCTAGCTAGCTAGCTAGCTAGCTAGCTAGGATCCGGTACCAAGCTTGCATGCCTGCAGGTCGACTCTAGAGGATCCCCGGGTACCGAGCTCGAATTCGTAATCATGGTCATAGCTGTTTCCTGTGTGAAATTGTTATCCGCTCACAATTCCACACAACATACGAGCCGGAAGCATAAAGTGTAAAGCCTGGGGTGCCTAATGAGTGAGCTAACTCACATTAATTGCGTTGCGCTCACTGCCCGCTTTCCAGTCGGGAAACCTGTCGTGCCAGCTGCATTAATGAATCGGCCAACGCGCGGGGAGAGGCGGTTTGCGTATTGGGCGCTCTTCCGCTTCCTCGCTCACTGACTCGCTGCGCTCGGTCGTTCGGCTGCGGCGAGCGGTATCAGCTCACTCAAAGGCGGTAATACGGTTATCCACAGAATCAGGGGATAACGCAGGAAAGAACATGTGAGCAAAAGGCCAGCAAAAGGCCAGGAACCGTAAAAAGGCCGCGTTGCTGGCGTTTTTCCATAGGCTCCGCCCCCCTGACGAGCATCACAAAAATCGACGCTCAAGTCAGAGGTGGCGAAACCCGACAGGACTATAAAGATACCAGGCGTTTCCCCCTGGAAGCTCCCTCGTGCGCTCTCCTGTTCCGACCCTGCCGCTTACCGGATACCTGTCCGCCTTTCTCCCTTCGGGAAGCGTGGCGCTTTCTCA";
        write(&src.join("Collections/Plasmids/pUC19.dna"), &dna_bytes("pUC19.dna", seq, &[("M13F", "GTAAAACGACGGCCAGT"), ("GFP_F", "ATGGTGAGCAAGGGCGAGGAG")]));
        write(&src.join("Collections/Genes/GFP.dna"), &dna_bytes("GFP.dna", b"ATGGTGAGCAAGGGCGAGGAGCTGTTCACCGGGGTGGTGCCCATCCTGGTCGAGCTGGACGGCGACGTAAACGGCCACAAGTTCTAA", &[("GFP_F", "ATGGTGAGCAAGGGCGAGGAG")]));
        // hidden folders and non-.dna files are ignored; a .dna that is not SnapGene format is unreadable
        write(&src.join(".Trash/old.dna"), &dna_bytes("old.dna", seq, &[]));
        write(&src.join("Collections/notes.txt"), b"hello");
        write(&src.join("Collections/junk.dna"), b"not a snapgene file at all, just text bytes......");

        // scan: three .dna files inside the collection (junk is listed as unreadable), the hidden one ignored
        let entries = scan(&src, &db);
        let names: Vec<&str> = entries.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, vec!["GFP.dna", "junk.dna", "pUC19.dna"], "{:?}", names);
        assert!(entries.iter().all(|e| e.status == SyncStatus::New || (e.name == "junk.dna" && e.status == SyncStatus::Unreadable)));
        assert_eq!(entries[0].rel, "Collections/Genes/GFP.dna");

        // first sync: both documents are imported, the primers join the database (deduplicated)
        let rep = sync(&src, &db, &lib, &[]).unwrap();
        assert_eq!((rep.imported, rep.updated, rep.skipped, rep.unreadable), (2, 0, 0, 1), "{:?}", rep);
        assert_eq!(rep.changed(), 2);
        assert_eq!(rep.primers_added.len(), 2, "M13F + GFP_F (the GFP_F shared by both files is added once): {:?}", rep.primers_added);
        assert!(rep.primers_added.iter().all(|p| p.label == "SnapGene"));
        assert!(rep.primers_added.iter().any(|p| p.name == "M13F" && p.sequence == "GTAAAACGACGGCCAGT"));
        assert!(rep.primers_added.iter().find(|p| p.name == "GFP_F").unwrap().note.contains("Collections/"), "the note names the source file");
        // the library holds the copied documents, byte for byte, and they open again
        let copied: Vec<String> = std::fs::read_dir(&lib).unwrap().flatten().map(|e| e.file_name().to_string_lossy().to_string()).collect();
        assert_eq!(copied.len(), 2, "{:?}", copied);
        assert!(copied.iter().all(|n| n.ends_with(".dna")), "{:?}", copied);
        assert!(copied.iter().any(|n| n.starts_with("pUC19-")) && copied.iter().any(|n| n.starts_with("GFP-")), "{:?}", copied);
        for n in &copied {
            let b = std::fs::read(lib.join(n)).unwrap();
            assert!(crate::io_dna::is_dna_file(&b));
            assert!(crate::io_dna::read_dna(&b).unwrap().seq.len() > 80);
        }
        // the manifest is a SQLite table with one row per imported file
        let mut header = [0u8; 16];
        {
            use std::io::Read as _;
            std::fs::File::open(&db).unwrap().read_exact(&mut header).unwrap();
        }
        assert_eq!(&header[..15], b"SQLite format 3");
        let recs = records(&db);
        assert_eq!(recs.len(), 2);
        assert!(recs.iter().all(|r| r.fingerprint.contains(':') && r.imported_at > 0 && r.size > 100));

        // immediate rescan / resync: everything is up to date and nothing is added
        let entries = scan(&src, &db);
        assert!(entries.iter().filter(|e| e.name != "junk.dna").all(|e| e.status == SyncStatus::UpToDate));
        let rep2 = sync(&src, &db, &lib, &rep.primers_added).unwrap();
        assert_eq!((rep2.imported, rep2.updated, rep2.skipped, rep2.unreadable), (0, 0, 2, 1), "{:?}", rep2);
        assert!(rep2.primers_added.is_empty(), "no primer is added twice");

        // a new file appears and an imported file changes
        write(&src.join("Collections/Plasmids/pET21.dna"), &dna_bytes("pET21.dna", &seq[..400], &[("T7", "TAATACGACTCACTATAGGG")]));
        let changed = dna_bytes("pUC19.dna", &seq[10..], &[("M13F", "GTAAAACGACGGCCAGT")]);
        write(&src.join("Collections/Plasmids/pUC19.dna"), &changed);
        let entries = scan(&src, &db);
        let st: Vec<(&str, SyncStatus)> = entries.iter().map(|e| (e.name.as_str(), e.status)).collect();
        assert_eq!(
            st,
            vec![("GFP.dna", SyncStatus::UpToDate), ("junk.dna", SyncStatus::Unreadable), ("pET21.dna", SyncStatus::New), ("pUC19.dna", SyncStatus::Changed)],
            "{:?}",
            st
        );
        let rep3 = sync(&src, &db, &lib, &rep.primers_added).unwrap();
        assert_eq!((rep3.imported, rep3.updated, rep3.skipped, rep3.unreadable), (1, 1, 1, 1), "{:?}", rep3);
        assert_eq!(rep3.primers_added.len(), 1);
        assert_eq!(rep3.primers_added[0].name, "T7");
        assert_eq!(records(&db).len(), 3, "one manifest row per source file");
        // the changed file got a new library copy (new fingerprint), the old copy is kept
        assert_eq!(std::fs::read_dir(&lib).unwrap().count(), 4);
    }

    #[test]
    fn sync_refuses_a_missing_folder_and_ignores_files_inside_the_library() {
        let tmp = Tmp::new("bad");
        let db = tmp.path().join("m.db");
        let lib = tmp.path().join("lib");
        let err = sync(&tmp.path().join("nope"), &db, &lib, &[]).unwrap_err();
        assert!(err.contains("is not a folder"), "{}", err);
        // scanning a folder named like the library skips it
        let src = tmp.path().join("data");
        write(&src.join(LIBRARY_DIR).join("copy.dna"), &dna_bytes("copy.dna", b"ATGGCTGCTGAATTTGGCCATAAAACGTAGCTAGCTAGCTAGCTAGCTAG", &[]));
        assert!(scan(&src, &db).is_empty());
    }
}
