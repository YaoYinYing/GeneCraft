//! Sample files from the DNALinux/biosamples reference collection.
//!
//! The collection is not vendored into this repository: it is pinned as the git submodule
//! `third_party/biosamples` (the fork `YaoYinYing/biosamples`, a backup of
//! `DNALinux/biosamples`). This module lists the formats GeneCraft can open — FASTA, GenBank,
//! SnapGene, EMBL, ABI traces, UniProt, PIR and FASTQ — and previews or loads one sample at a
//! time through the normal file readers, so nothing is copied into the repository and the files
//! keep their recorded origin and license.

use crate::model::DnaDoc;
use std::fs;
use std::path::{Path, PathBuf};

/// Formats GeneCraft can open from the collection: `(folder, label, extensions)`.
pub const FORMATS: &[(&str, &str, &[&str])] = &[
    ("fasta", "FASTA", &["fa", "fasta", "fna", "faa", "ffn", "fas", "seq", "fst"]),
    ("genbank", "GenBank", &["gb", "gbk", "gbff", "gp"]),
    ("snapgene", "SnapGene", &["dna"]),
    ("embl", "EMBL", &["embl", "imgt"]),
    ("abi", "ABI trace", &["ab1", "fsa"]),
    ("uniprot", "UniProt", &["txt"]),
    ("pir", "PIR", &["pir"]),
    ("fastq", "FASTQ", &["fastq", "fq"]),
];

/// One sample file inside the collection.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BioSample {
    /// Format folder in the collection (`fasta`, `genbank`, …).
    pub format: &'static str,
    /// File name without the directory.
    pub name: String,
    /// Path relative to the collection folder, `/`-separated.
    pub rel: String,
    pub size: u64,
}

/// Folders that may hold the collection, in the order they are tried.
pub fn candidates() -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Ok(p) = std::env::var("GENECRAFT_BIOSAMPLES_DIR") {
        if !p.trim().is_empty() {
            out.push(PathBuf::from(p.trim()));
        }
    }
    // the git submodule in the source tree
    out.push(Path::new(env!("CARGO_MANIFEST_DIR")).join("third_party").join("biosamples"));
    // a folder next to the executable
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            out.push(dir.join("biosamples"));
        }
    }
    // where the dialog's "Fetch from GitHub" puts the collection
    let cfg = crate::settings::config_dir();
    out.push(cfg.join("biosamples"));
    out
}

/// True when `dir` looks like a biosamples checkout (has a `formats` folder with a known format).
pub fn is_collection(dir: &Path) -> bool {
    FORMATS.iter().any(|(folder, _, _)| dir.join("formats").join(folder).is_dir())
}

/// The first candidate folder that holds the collection.
pub fn find_dir() -> Option<PathBuf> {
    candidates().into_iter().find(|d| is_collection(d))
}

/// List every openable sample file of the collection, grouped by format (in `FORMATS` order) and
/// sorted by name inside a format. Compressed, index and documentation files are skipped, and so
/// are files of the newer formats that turn out not to be readable records (for example a text
/// file with an `.ab1` name, a trace without base calls or a gapped PIR alignment).
pub fn list(dir: &Path) -> Vec<BioSample> {
    let mut out = Vec::new();
    for (folder, _, exts) in FORMATS {
        let root = dir.join("formats").join(folder);
        let mut found = Vec::new();
        walk(&root, &root, exts, folder, &mut found);
        found.retain(|s| openable(folder, &root.join(&s.rel)));
        found.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()).then_with(|| a.rel.cmp(&b.rel)));
        out.extend(found);
    }
    out
}

/// True when a file of a sniffed format really is a readable record of that format.
fn openable(format: &str, path: &Path) -> bool {
    match format {
        "snapgene" => fs::read(path).map(|b| crate::io_dna::is_dna_file(&b)).unwrap_or(false),
        "abi" => fs::read(path).map(|b| crate::trace::parse_abi(&b).is_ok()).unwrap_or(false),
        "embl" => fs::read(path).map(|b| crate::io_seq::is_embl_text(&String::from_utf8_lossy(&b))).unwrap_or(false),
        "uniprot" => fs::read(path).map(|b| crate::io_seq::is_uniprot_text(&String::from_utf8_lossy(&b))).unwrap_or(false),
        "fastq" => fs::read(path).map(|b| crate::io_seq::is_fastq_text(&String::from_utf8_lossy(&b))).unwrap_or(false),
        // a PIR file with gaps is an alignment rather than one sequence
        "pir" => fs::read(path).map(|b| {
            let t = String::from_utf8_lossy(&b);
            crate::io_seq::is_pir_text(&t) && !t.contains('-')
        }).unwrap_or(false),
        _ => true,
    }
}

fn walk(root: &Path, dir: &Path, exts: &[&str], format: &'static str, out: &mut Vec<BioSample>) {
    let Ok(rd) = fs::read_dir(dir) else { return };
    for entry in rd.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        if name.starts_with('.') {
            continue;
        }
        let Ok(ft) = entry.file_type() else { continue };
        if ft.is_dir() {
            walk(root, &path, exts, format, out);
            continue;
        }
        let lower = name.to_lowercase();
        // compressed derivatives, indexes and read-mes are not samples
        if lower.contains(".bgz") || lower.ends_with(".gz") || lower.ends_with(".fai") || lower.starts_with("readme") {
            continue;
        }
        let ext = lower.rsplit_once('.').map(|(_, e)| e.to_string()).unwrap_or_default();
        if !exts.contains(&ext.as_str()) {
            continue;
        }
        let Ok(meta) = entry.metadata() else { continue };
        if !meta.is_file() || meta.len() == 0 {
            continue;
        }
        let rel = path.strip_prefix(root).unwrap_or(&path).to_string_lossy().replace('\\', "/");
        out.push(BioSample { format, name, rel, size: meta.len() });
    }
}

/// Full path of a sample inside the collection folder.
pub fn sample_path(dir: &Path, s: &BioSample) -> PathBuf {
    dir.join("formats").join(s.format).join(&s.rel)
}

/// Read a sample as a document (imported, never saved in place) through the normal file readers.
pub fn load(dir: &Path, s: &BioSample) -> Result<DnaDoc, String> {
    if s.format.contains('/') || s.format.contains('\\') || s.rel.split(['/', '\\']).any(|c| c == ".." || c.is_empty()) {
        return Err("the sample path leaves the collection".to_string());
    }
    crate::samples::load_file(&sample_path(dir, s), 0)
}

/// Full path of a file inside the collection folder, e.g. `genbank/pBAD30.gb`.
/// Panics with a checkout hint when the collection is not available.
pub fn fixture_path(rel: &str) -> PathBuf {
    let dir = find_dir().unwrap_or_else(|| {
        panic!(
            "the biosamples collection was not found; check out the git submodule first: \
             git submodule update --init --depth 1 third_party/biosamples"
        )
    });
    dir.join("formats").join(rel)
}

/// Raw bytes of a file inside the collection.
pub fn fixture_bytes(rel: &str) -> Vec<u8> {
    let path = fixture_path(rel);
    fs::read(&path).unwrap_or_else(|e| panic!("cannot read biosample {}: {}", path.display(), e))
}

/// Read a file inside the collection through the normal readers (never saved in place).
pub fn fixture_doc(rel: &str, doc_id: u64) -> DnaDoc {
    let path = fixture_path(rel);
    crate::samples::load_file(&path, doc_id).unwrap_or_else(|e| panic!("cannot load biosample {}: {}", path.display(), e))
}

/// One-line summary of a loaded sample for the preview pane.
pub fn summary(doc: &DnaDoc) -> String {
    let gc = crate::sequtil::gc_content(&doc.seq);
    let topo = if doc.is_circular() { "circular" } else { "linear" };
    format!(
        "{} {} · {} · {:.1}% GC · {} feature(s) · {} primer(s)",
        crate::sequtil::fmt_int(doc.len()),
        if doc.is_protein { "aa" } else { "bp" },
        topo,
        gc,
        doc.features.len(),
        doc.primers.len()
    )
}

/// The public repository of the collection (upstream) and the pinned backup fork.
pub const UPSTREAM: &str = "https://github.com/DNALinux/biosamples";
pub const FORK: &str = "https://github.com/YaoYinYing/biosamples";

/// Clone a shallow copy of the collection into `dest` with the system `git` program (the backup
/// fork first, the upstream repository as fallback). Returns the folder on success.
pub fn fetch(dest: &Path) -> Result<PathBuf, String> {
    if is_collection(dest) {
        return Ok(dest.to_path_buf());
    }
    if let Some(parent) = dest.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if dest.exists() {
        let _ = fs::remove_dir_all(dest);
    }
    let mut errors = Vec::new();
    for repo in [FORK, UPSTREAM] {
        let out = std::process::Command::new("git")
            .args(["clone", "--depth", "1", "--quiet", repo, &dest.to_string_lossy()])
            .output();
        match out {
            Ok(o) if o.status.success() && is_collection(dest) => return Ok(dest.to_path_buf()),
            Ok(o) => errors.push(format!("{}: {}", repo, String::from_utf8_lossy(&o.stderr).trim())),
            Err(e) => errors.push(format!("{}: {}", repo, e)),
        }
    }
    Err(format!("could not fetch the biosamples collection ({})", errors.join("; ")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};

    static N: AtomicU32 = AtomicU32::new(0);

    struct Tmp(PathBuf);
    impl Tmp {
        fn path(&self) -> &Path {
            &self.0
        }
        fn new(tag: &str) -> Tmp {
            let n = N.fetch_add(1, Ordering::SeqCst);
            let p = std::env::temp_dir().join(format!("genecraft-bio-{}-{}-{}", tag, std::process::id(), n));
            let _ = fs::remove_dir_all(&p);
            fs::create_dir_all(&p).unwrap();
            Tmp(p)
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
    fn lists_only_openable_sample_files_and_loads_them() {
        let tmp = Tmp::new("list");
        let dir = tmp.path().join("biosamples");
        write(&dir.join("formats/fasta/b.fasta"), b">b\nACGTACGTACGT\n");
        write(&dir.join("formats/fasta/a.fna"), b">a\nGGGGCCCCAAAATTTT\n");
        write(&dir.join("formats/fasta/nested/c.fa"), b">c\nACGTACGT\n");
        write(&dir.join("formats/fasta/README.md"), b"# readme\n");
        write(&dir.join("formats/fasta/a.fna.fai"), b"a\t12\t3\t12\t13\n");
        write(&dir.join("formats/fasta/empty.fa"), b"");
        write(&dir.join("formats/genbank/p.gbk"), b"LOCUS       P 12 bp DNA linear\nORIGIN\n        1 acgtacgtacgt\n//\n");
        write(&dir.join("formats/genbank/p.gbk.bgz"), b"\x1f\x8b");
        write(&dir.join("formats/pdb/x.pdb"), b"ATOM\n");
        assert!(is_collection(&dir));
        assert!(!is_collection(tmp.path()));
        let list = list(&dir);
        let names: Vec<(String, String)> = list.iter().map(|s| (s.format.to_string(), s.rel.clone())).collect();
        assert_eq!(
            names,
            vec![
                ("fasta".to_string(), "a.fna".to_string()),
                ("fasta".to_string(), "b.fasta".to_string()),
                ("fasta".to_string(), "nested/c.fa".to_string()),
                ("genbank".to_string(), "p.gbk".to_string()),
            ],
            "only openable, non-empty files of the supported formats"
        );
        assert_eq!(list[1].name, "b.fasta");
        assert_eq!(list[1].size, 16);
        let doc = load(&dir, &list[1]).expect("FASTA sample loads");
        assert_eq!(doc.len(), 12);
        assert!(doc.path.is_none(), "a biosample is an imported source, never saved in place");
        assert!(summary(&doc).contains("12 bp") && summary(&doc).contains("GC"));
        let gb = load(&dir, &list[3]).expect("GenBank sample loads");
        assert_eq!(gb.len(), 12);
        // a sample path that escapes the collection is never read
        let evil = BioSample { format: "fasta", name: "x".into(), rel: "../../secret.fa".into(), size: 1 };
        assert!(load(&dir, &evil).is_err());
    }

    #[test]
    fn submodule_folder_is_found_and_lists_the_pinned_collection() {
        // the repository pins the collection as third_party/biosamples; when the submodule is
        // checked out the module finds it and sees both supported formats
        let sub = Path::new(env!("CARGO_MANIFEST_DIR")).join("third_party").join("biosamples");
        if is_collection(&sub) {
            let list = list(&sub);
            assert!(list.iter().any(|s| s.format == "fasta"), "FASTA files are listed");
            assert!(list.iter().any(|s| s.format == "genbank"), "GenBank files are listed");
            let first = list.iter().find(|s| s.format == "genbank").unwrap();
            let doc = load(&sub, first).unwrap_or_else(|e| panic!("{}: {}", first.rel, e));
            assert!(!doc.seq.is_empty());
        }
    }

    #[test]
    fn lists_the_newer_formats_of_the_pinned_collection_and_loads_them() {
        let sub = Path::new(env!("CARGO_MANIFEST_DIR")).join("third_party").join("biosamples");
        if !is_collection(&sub) {
            return;
        }
        let list = list(&sub);
        let count = |f: &str| list.iter().filter(|s| s.format == f).count();
        let names = |f: &str| -> Vec<String> { list.iter().filter(|s| s.format == f).map(|s| s.name.clone()).collect() };
        assert_eq!(names("snapgene"), vec!["pFA-KanMX4.dna".to_string(), "sample-d.dna".to_string()]);
        assert_eq!(count("embl"), 6, "{:?}", names("embl"));
        assert_eq!(
            names("abi"),
            vec!["310.ab1".to_string(), "3100.ab1".to_string(), "3730.ab1".to_string()],
            "fake.ab1 (not ABIF) and test.fsa (no base calls) are not offered"
        );
        assert_eq!(count("uniprot"), 7, "{:?}", names("uniprot"));
        assert_eq!(names("pir"), vec!["DMA_nuc.pir".to_string(), "DMB_prot.pir".to_string()], "the gapped alignment is not offered");
        assert_eq!(count("fastq"), 8, "{:?}", names("fastq"));
        for s in list.iter().filter(|s| ["snapgene", "embl", "abi", "uniprot", "pir", "fastq"].contains(&s.format)) {
            let doc = load(&sub, s).unwrap_or_else(|e| panic!("{}/{}: {}", s.format, s.rel, e));
            assert!(!doc.seq.is_empty(), "{}/{}", s.format, s.rel);
        }
    }
}
