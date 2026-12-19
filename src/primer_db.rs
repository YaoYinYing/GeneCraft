//! Personal primer database: store, label and reuse primers across documents.
//!
//! Entries are kept in a small tab-separated text file (`primers.tsv`) in the user's
//! configuration folder (see [`crate::settings::config_dir`]), so they are available in every
//! document and survive restarts. A stored primer can be copied to the clipboard or used in
//! PCR, and every database primer that binds in the active sequence can be added to that
//! document as a primer ("Annotate from Primer Database").

use crate::model::{compute_primer_bindings, Binding};
use crate::sequtil;
use crate::settings;
use std::path::{Path, PathBuf};

/// One stored primer.
#[derive(Clone, Debug, PartialEq)]
pub struct DbPrimer {
    pub id: u32,
    pub name: String,
    /// Uppercased base sequence (IUPAC letters allowed).
    pub sequence: String,
    /// Free-form tag used to group primers (for example "Cloning" or "qPCR").
    pub label: String,
    pub note: String,
    /// When the primer was added (text timestamp).
    pub added: String,
}

impl DbPrimer {
    pub fn new(id: u32, name: &str, sequence: &str, label: &str, note: &str) -> Self {
        DbPrimer {
            id,
            name: clean_field(name),
            sequence: clean_primer_sequence(sequence),
            label: clean_field(label),
            note: clean_field(note),
            added: sequtil::now_timestamp(),
        }
    }
    pub fn tm(&self) -> f64 {
        sequtil::tm_default(self.sequence.as_bytes())
    }
    pub fn gc(&self) -> f64 {
        sequtil::gc_content(self.sequence.as_bytes())
    }
    pub fn len(&self) -> usize {
        self.sequence.len()
    }
    pub fn is_empty(&self) -> bool {
        self.sequence.is_empty()
    }
}

/// Upper-case the sequence and keep only IUPAC nucleotide letters (spaces, numbers and
/// punctuation are dropped).
pub fn clean_primer_sequence(s: &str) -> String {
    String::from_utf8(sequtil::clean_seq_text(s)).unwrap_or_default()
}

/// Fields are stored one per line/column: tabs and line breaks become spaces.
fn clean_field(s: &str) -> String {
    s.replace(['\t', '\n', '\r'], " ").trim().to_string()
}

/// Full path of the primer database file: `primers.tsv` in the user's config folder, or the
/// file named by `GENECRAFT_PRIMER_DB`.
pub fn db_path() -> PathBuf {
    if let Ok(p) = std::env::var("GENECRAFT_PRIMER_DB") {
        if !p.trim().is_empty() {
            return PathBuf::from(p.trim());
        }
    }
    settings::config_dir().join("primers.tsv")
}

/// Check a new entry; `Err` holds a message for the user (an English key for the translator).
pub fn validate(name: &str, sequence: &str) -> Result<(), &'static str> {
    if name.trim().is_empty() {
        return Err("Enter a primer name.");
    }
    let seq = clean_primer_sequence(sequence);
    if seq.is_empty() {
        return Err("Enter a primer sequence (A, C, G, T).");
    }
    if seq.len() < 4 {
        return Err("A primer needs at least 4 bases.");
    }
    Ok(())
}

/// The stored primer with the same sequence (ignoring case and spacing), if any.
pub fn find_by_sequence<'a>(entries: &'a [DbPrimer], sequence: &str) -> Option<&'a DbPrimer> {
    let seq = clean_primer_sequence(sequence);
    if seq.is_empty() {
        return None;
    }
    entries.iter().find(|e| e.sequence == seq)
}

/// Next free id for a new entry.
pub fn next_id(entries: &[DbPrimer]) -> u32 {
    entries.iter().map(|e| e.id).max().unwrap_or(0) + 1
}

/// Indices of the entries matching a search string (name, label, note or sequence).
pub fn search_indices(entries: &[DbPrimer], query: &str) -> Vec<usize> {
    let q = query.trim().to_ascii_lowercase();
    entries
        .iter()
        .enumerate()
        .filter(|(_, e)| {
            q.is_empty()
                || e.name.to_ascii_lowercase().contains(&q)
                || e.label.to_ascii_lowercase().contains(&q)
                || e.note.to_ascii_lowercase().contains(&q)
                || e.sequence.to_ascii_lowercase().contains(&q)
        })
        .map(|(i, _)| i)
        .collect()
}

/// Distinct labels in use, sorted case-insensitively.
pub fn labels(entries: &[DbPrimer]) -> Vec<String> {
    let mut v: Vec<String> = entries.iter().map(|e| e.label.clone()).filter(|l| !l.is_empty()).collect();
    v.sort_by_key(|s| s.to_lowercase());
    v.dedup();
    v
}

/// Text written to the database file: a comment header, then one tab-separated line per primer
/// (`name`, `sequence`, `label`, `note`, `added`).
pub fn to_tsv(entries: &[DbPrimer]) -> String {
    let mut out = String::from("# GeneCraft primer database\n# name\tsequence\tlabel\tnote\tadded\n");
    for e in entries {
        out.push_str(&format!(
            "{}\t{}\t{}\t{}\t{}\n",
            clean_field(&e.name),
            clean_primer_sequence(&e.sequence),
            clean_field(&e.label),
            clean_field(&e.note),
            clean_field(&e.added)
        ));
    }
    out
}

/// Read entries from the text of a database file; comment lines, blank lines and lines without
/// a name or sequence are skipped, and ids are assigned in order.
pub fn from_tsv(text: &str) -> Vec<DbPrimer> {
    let mut out: Vec<DbPrimer> = Vec::new();
    for line in text.lines() {
        if line.trim().is_empty() || line.trim_start().starts_with('#') {
            continue;
        }
        let mut parts = line.split('\t');
        let name = clean_field(parts.next().unwrap_or(""));
        let seq = clean_primer_sequence(parts.next().unwrap_or(""));
        if name.is_empty() || seq.is_empty() {
            continue;
        }
        let label = clean_field(parts.next().unwrap_or(""));
        let note = clean_field(parts.next().unwrap_or(""));
        let added = clean_field(parts.next().unwrap_or(""));
        let id = out.iter().map(|e| e.id).max().unwrap_or(0) + 1;
        out.push(DbPrimer { id, name, sequence: seq, label, note, added });
    }
    out
}

/// Load the database from `path`, telling "no database yet" apart from real storage errors: a
/// missing file is an empty database, but an unreadable one (permissions, a folder in its place,
/// ...) is reported, so it is never mistaken for an empty database that could be overwritten.
pub fn try_load_from(path: &Path) -> std::io::Result<Vec<DbPrimer>> {
    match std::fs::read_to_string(path) {
        Ok(t) => Ok(from_tsv(&t)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(e),
    }
}

/// Load the database from `path`; a missing or unreadable file gives an empty database.
pub fn load_from(path: &Path) -> Vec<DbPrimer> {
    try_load_from(path).unwrap_or_default()
}

/// Write the database to `path`, creating the folder when needed. The text is staged in a
/// temporary file next to the destination and renamed into place, so a failed write leaves the
/// previous database intact and is reported to the caller instead of being ignored.
pub fn save_to(path: &Path, entries: &[DbPrimer]) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)?;
        }
    }
    crate::sequtil::atomic_write(path, to_tsv(entries).as_bytes())
}

/// A database primer that binds in a sequence, with its binding sites.
#[derive(Clone, Debug)]
pub struct DbHit {
    pub entry_id: u32,
    pub name: String,
    pub sequence: String,
    pub label: String,
    pub note: String,
    pub bindings: Vec<Binding>,
}

/// Binding sites of one database primer in `template`.
pub fn entry_bindings(entry: &DbPrimer, template: &[u8], circular: bool) -> Vec<Binding> {
    compute_primer_bindings(&entry.sequence, template, circular)
}

/// Database primers that bind in `template`, with their binding sites (both strands, circular
/// sequences included; see [`crate::model::compute_primer_bindings`]).
pub fn bindings_in(entries: &[DbPrimer], template: &[u8], circular: bool) -> Vec<DbHit> {
    let mut out = Vec::new();
    if template.is_empty() {
        return out;
    }
    for e in entries {
        let bindings = compute_primer_bindings(&e.sequence, template, circular);
        if !bindings.is_empty() {
            out.push(DbHit {
                entry_id: e.id,
                name: e.name.clone(),
                sequence: e.sequence.clone(),
                label: e.label.clone(),
                note: e.note.clone(),
                bindings,
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn e(name: &str, seq: &str, label: &str, note: &str) -> DbPrimer {
        DbPrimer::new(0, name, seq, label, note)
    }

    #[test]
    fn entries_clean_their_fields_and_report_basics() {
        let p = e("  M13 fwd ", "gt aaa acg\nacg gcc agt", "Cloning", "universal");
        assert_eq!(p.name, "M13 fwd");
        assert_eq!(p.sequence, "GTAAAACGACGGCCAGT");
        assert_eq!(p.len(), 17);
        assert!(p.tm() > 40.0 && p.tm() < 70.0);
        assert!((p.gc() - 52.94).abs() < 0.1, "gc {}", p.gc());
        // tabs and newlines cannot break the one-line format
        let q = e("a\tb", "ACGTACGT", "x\ny", "line1\nline2");
        assert_eq!(q.name, "a b");
        assert_eq!(q.label, "x y");
        assert_eq!(q.note, "line1 line2");
        assert!(!q.is_empty());
    }

    #[test]
    fn validate_and_duplicate_detection() {
        assert!(validate("P1", "ACGTACGTACGT").is_ok());
        assert!(validate("  ", "ACGTACGT").is_err());
        assert!(validate("P1", "  123 ").is_err());
        assert!(validate("P1", "ACG").is_err());
        let db = vec![DbPrimer { id: 1, ..e("P1", "ACGTACGTACGT", "lab", "") }, DbPrimer { id: 2, ..e("P2", "TTTTGGGGCCCC", "", "") }];
        assert_eq!(find_by_sequence(&db, "acgt acgt acgt").map(|p| p.id), Some(1));
        assert_eq!(find_by_sequence(&db, "GGGGGGGG").map(|p| p.id), None);
        assert_eq!(next_id(&db), 3);
    }

    #[test]
    fn tsv_round_trip_skips_junk_and_survives_a_file() {
        let db = vec![
            DbPrimer { id: 1, added: "2026-01-02 03:04".to_string(), ..e("GFP F", "ATGGTGAGCAAGGGCGAGGA", "Cloning", "binds GFP 5'") },
            DbPrimer { id: 2, added: String::new(), ..e("GFP R", "TTACTTGTACAGCTCGTCCA", "qPCR", "") },
        ];
        let text = to_tsv(&db);
        assert!(text.starts_with("# GeneCraft primer database\n"));
        let back = from_tsv(&text);
        assert_eq!(back.len(), 2);
        assert_eq!(back[0], db[0]);
        assert_eq!(back[1], db[1]);
        // malformed lines are ignored and ids stay in order
        let messy = "# c\n\nonlyname\nno sequence\t\nX\tACGTACGT\tlab\n";
        let parsed = from_tsv(messy);
        assert_eq!(parsed.len(), 1);
        assert_eq!((parsed[0].id, parsed[0].name.as_str(), parsed[0].sequence.as_str(), parsed[0].label.as_str()), (1, "X", "ACGTACGT", "lab"));

        let dir = std::env::temp_dir().join(format!("genecraft_primerdb_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("nested").join("primers.tsv");
        assert!(load_from(&path).is_empty(), "missing file gives an empty database");
        save_to(&path, &db).unwrap();
        assert_eq!(load_from(&path), db);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn search_labels_and_bindings() {
        let db = vec![
            DbPrimer { id: 1, ..e("GFP F", "ATGGTGAGCAAGGGCGAGGA", "Cloning", "5' end of GFP") },
            DbPrimer { id: 2, ..e("GFP R", "TTACTTGTACAGCTCGTCCA", "qPCR", "") },
            DbPrimer { id: 3, ..e("Amp F", "TTACCAATGCTTAATCAGTGA", "", "ampicillin") },
        ];
        assert_eq!(search_indices(&db, ""), vec![0, 1, 2]);
        assert_eq!(search_indices(&db, "gfp"), vec![0, 1]);
        assert_eq!(search_indices(&db, "QPCR"), vec![1]);
        assert_eq!(search_indices(&db, "ampicillin"), vec![2]);
        assert_eq!(search_indices(&db, "atggtg"), vec![0]);
        assert_eq!(labels(&db), vec!["Cloning".to_string(), "qPCR".to_string()]);

        // a template carrying GFP F on the top strand and the reverse complement of GFP R
        let mut template = b"CCCC".to_vec();
        template.extend_from_slice(b"ATGGTGAGCAAGGGCGAGGA");
        template.extend_from_slice(b"TTTTTTTTTT");
        template.extend_from_slice(&crate::sequtil::revcomp(b"TTACTTGTACAGCTCGTCCA"));
        template.extend_from_slice(b"GGGG");
        let hits = bindings_in(&db, &template, false);
        assert_eq!(hits.len(), 2, "GFP F and GFP R bind, Amp F does not");
        assert_eq!(hits[0].name, "GFP F");
        assert_eq!(hits[0].bindings.len(), 1);
        assert_eq!((hits[0].bindings[0].start, hits[0].bindings[0].end, hits[0].bindings[0].bound_strand), (4, 24, 1));
        assert_eq!(hits[1].name, "GFP R");
        assert_eq!(hits[1].bindings[0].bound_strand, 0);
        assert_eq!(hits[1].bindings[0].start, 34);
        // 5' extensions still bind through the matching 3' end
        let mut ext = db[0].clone();
        ext.sequence = format!("GGGGTTTAAA{}", ext.sequence);
        let b = entry_bindings(&ext, &template, false);
        assert_eq!(b.len(), 1);
        assert_eq!((b[0].start, b[0].end), (4, 24));
        // nothing binds in an unrelated sequence
        assert!(bindings_in(&db, b"GGGGGGGGGGGGGGGGGGGGGGGG", false).is_empty());
        assert!(bindings_in(&db, b"", false).is_empty());
    }
}
