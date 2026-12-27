//! Loading files from disk into documents.
//!
//! GeneCraft ships no bundled sample files: every document is read from a file the user
//! opened. Sample data comes from the pinned `third_party/biosamples` collection (see
//! [`crate::biosamples`]) and the `assets/common_features.tsv` part library, which is derived
//! from entries of that collection.

use crate::io_dna;
use crate::io_seq;
use crate::model::DnaDoc;

/// Read a file from disk into a document.
pub fn load_file(path: &std::path::Path, doc_id: u64) -> Result<DnaDoc, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("Cannot read {}: {}", path.display(), e))?;
    let filename = path
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| path.to_string_lossy().to_string());
    let mut doc = io_seq::read_any(&bytes, &filename)?;
    doc.doc_id = doc_id;
    doc.filename = filename;
    // Only native .dna documents can be saved in place. Imported formats (GenBank, EMBL, FASTA,
    // UniProt, PIR, FASTQ, plain text, SCF/ABI traces) may hold records, comments or data GeneCraft
    // does not model, so
    // their source file is never a save destination: Save asks for a new .dna file instead.
    if io_dna::is_dna_file(&bytes) {
        doc.path = Some(path.to_path_buf());
        doc.imported_from = None;
    } else {
        doc.path = None;
        doc.imported_from = Some(path.to_path_buf());
    }
    doc.modified = false;
    doc.undo_stack.clear();
    doc.redo_stack.clear();
    doc.history.clear();
    doc.next_history_id = 1;
    doc.push_history(None, "Opened", &format!("File: {}", path.display()), crate::model::HistoryKind::File);
    Ok(doc)
}
