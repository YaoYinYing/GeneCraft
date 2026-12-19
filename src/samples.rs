//! Bundled demonstration documents, embedded in the binary so the app works from any directory.
//!
//! Every file is generated from scratch by `examples/gen_samples.rs` (see `assets/SOURCES.toml`);
//! the samples are synthetic and carry no third-party data.

use crate::io_dna;
use crate::io_seq;
use crate::model::DnaDoc;

#[derive(Debug)]
pub struct SampleFile {
    pub folder: &'static str,
    pub name: &'static str,
    pub bytes: &'static [u8],
}

macro_rules! sample {
    ($folder:expr, $name:expr, $path:expr) => {
        SampleFile {
            folder: $folder,
            name: $name,
            bytes: include_bytes!(concat!("../assets/samples/", $path)),
        }
    };
}

pub static SAMPLES: &[SampleFile] = &[
    sample!("1. Annotation basics", "pDemo1 - Reporter plasmid.dna", "1. Annotation basics/pDemo1 - Reporter plasmid.dna"),
    sample!("1. Annotation basics", "pDemo2 - Annotated vector.dna", "1. Annotation basics/pDemo2 - Annotated vector.dna"),
    sample!("1. Annotation basics", "pDemo2 - Unannotated vector.dna", "1. Annotation basics/pDemo2 - Unannotated vector.dna"),
    sample!("2. Experiment design/PCR", "RepA gene.dna", "2. Experiment design/PCR/RepA gene.dna"),
    sample!("2. Experiment design/PCR", "RepA amplified.dna", "2. Experiment design/PCR/RepA amplified.dna"),
    sample!("2. Experiment design/Restriction cloning", "pDemo3 - Cloning vector.dna", "2. Experiment design/Restriction cloning/pDemo3 - Cloning vector.dna"),
    sample!("2. Experiment design/Restriction cloning", "RepB SalI-KpnI insert.dna", "2. Experiment design/Restriction cloning/RepB SalI-KpnI insert.dna"),
    sample!("2. Experiment design/Restriction cloning", "pDemo3-RepB.dna", "2. Experiment design/Restriction cloning/pDemo3-RepB.dna"),
    sample!("2. Experiment design/Golden Gate", "pDemo4 - Acceptor vector.dna", "2. Experiment design/Golden Gate/pDemo4 - Acceptor vector.dna"),
    sample!("2. Experiment design/Golden Gate", "RepC BsaI insert.dna", "2. Experiment design/Golden Gate/RepC BsaI insert.dna"),
    sample!("2. Experiment design/Golden Gate", "pDemo4-RepC.dna", "2. Experiment design/Golden Gate/pDemo4-RepC.dna"),
    sample!("3. Sequence library/Reporter genes", "RepA.dna", "3. Sequence library/Reporter genes/RepA.dna"),
    sample!("3. Sequence library/Reporter genes", "RepB.dna", "3. Sequence library/Reporter genes/RepB.dna"),
    sample!("3. Sequence library/Reporter genes", "RepC.dna", "3. Sequence library/Reporter genes/RepC.dna"),
    sample!("3. Sequence library/Reporter genes", "RepD.dna", "3. Sequence library/Reporter genes/RepD.dna"),
    sample!("3. Sequence library/Reporter genes", "RepE.dna", "3. Sequence library/Reporter genes/RepE.dna"),
    sample!("3. Sequence library/Vectors", "pDemo5 - CRISPR vector.dna", "3. Sequence library/Vectors/pDemo5 - CRISPR vector.dna"),
    sample!("3. Sequence library/Vectors", "pDemo6 - Expression vector.dna", "3. Sequence library/Vectors/pDemo6 - Expression vector.dna"),
    sample!("3. Sequence library/Vectors", "ssDNA oligo.dna", "3. Sequence library/Vectors/ssDNA oligo.dna"),
    sample!("3. Sequence library/Traces", "demo fwd read.scf", "3. Sequence library/Traces/demo fwd read.scf"),
    sample!("3. Sequence library/Traces", "demo rev read.scf", "3. Sequence library/Traces/demo rev read.scf"),
    sample!("3. Sequence library/Traces", "demo_F.scf", "3. Sequence library/Traces/demo_F.scf"),
    sample!("3. Sequence library/Traces", "demo_R.scf", "3. Sequence library/Traces/demo_R.scf"),
    sample!("3. Sequence library/Traces", "demo reference.dna", "3. Sequence library/Traces/demo reference.dna"),
    sample!("4. Gateway cloning", "RepA attB PCR.gb", "4. Gateway cloning/RepA attB PCR.gb"),
    sample!("4. Gateway cloning", "pDemo7 - Donor vector.dna", "4. Gateway cloning/pDemo7 - Donor vector.dna"),
    sample!("4. Gateway cloning", "pDemo8 - Destination vector.dna", "4. Gateway cloning/pDemo8 - Destination vector.dna"),
];

/// Ordered list of sample folders for the project browser.
pub fn sample_folders() -> Vec<&'static str> {
    let mut v: Vec<&'static str> = Vec::new();
    for s in SAMPLES {
        if !v.contains(&s.folder) {
            v.push(s.folder);
        }
    }
    v
}

pub fn samples_in_folder(folder: &str) -> Vec<&'static SampleFile> {
    SAMPLES.iter().filter(|s| s.folder == folder).collect()
}

pub fn hero_sample() -> &'static SampleFile {
    &SAMPLES[0]
}

/// Load a bundled sample into a document with a fresh id.
pub fn load_sample(s: &SampleFile, doc_id: u64) -> Result<DnaDoc, String> {
    let mut doc = io_seq::read_any(s.bytes, s.name)?;
    doc.doc_id = doc_id;
    doc.filename = s.name.to_string();
    doc.sample_label = Some(format!("{}/{}", s.folder, s.name));
    doc.path = None;
    doc.modified = false;
    doc.undo_stack.clear();
    doc.redo_stack.clear();
    doc.history.clear();
    doc.next_history_id = 1;
    doc.push_history(None, "Opened", &format!("Sample file: {}", s.name), crate::model::HistoryKind::File);
    Ok(doc)
}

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
    // Only native .dna documents can be saved in place. Imported formats (GenBank, FASTA,
    // plain text, SCF traces) may hold records, comments or data GeneCraft does not model, so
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
