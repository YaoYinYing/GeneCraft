//! Batch review: link samples to a reference document and a trace record and evaluate the
//! supporting evidence (coverage, discrepancies, coordinate mapping). A missing or unreadable
//! piece of evidence never produces a passing status.

use crate::align::{self, AlignMode, AlignParams, Matrix};
use crate::workspace::{DocKind, Project, SampleEntry};

/// Reads shorter than this are not considered evidence of coverage.
pub const MIN_READ_LEN: usize = 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EvidenceStatus {
    /// Reference and trace are present and readable and the read aligns: measurements exist.
    Ok,
    /// The sample has no link to a reference document.
    MissingReference,
    /// The sample has no linked trace record.
    MissingTrace,
    /// The trace record exists but cannot be read as a chromatogram.
    UnreadableTrace,
    /// The reference document cannot be read as a DNA sequence.
    UnreadableReference,
    /// The read is too short or shares no alignment with the reference.
    NoAlignment,
}
impl EvidenceStatus {
    pub fn ok(self) -> bool {
        self == EvidenceStatus::Ok
    }
    pub fn label(self) -> &'static str {
        match self {
            EvidenceStatus::Ok => "Evidence complete",
            EvidenceStatus::MissingReference => "No reference linked",
            EvidenceStatus::MissingTrace => "No trace linked",
            EvidenceStatus::UnreadableTrace => "Trace unreadable",
            EvidenceStatus::UnreadableReference => "Reference unreadable",
            EvidenceStatus::NoAlignment => "No alignment",
        }
    }
}

/// One aligned column: the reference position and read position it maps to (a gap means the
/// position has no corresponding residue on that side).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Column {
    pub ref_pos: Option<usize>,
    pub read_pos: Option<usize>,
    pub ref_base: u8,
    pub read_base: u8,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Discrepancy {
    /// 0-based position in the reference (top strand).
    pub ref_pos: usize,
    /// 0-based position in the read in its own 5' -> 3' orientation.
    pub read_pos: usize,
    pub read_base: u8,
    /// IUPAC code found in the reference at this position.
    pub ref_base: u8,
}

/// Evidence of one sample, recomputed from the current project content.
#[derive(Clone, Debug, PartialEq)]
pub struct Evidence {
    pub sample: String,
    pub reference: Option<String>,
    pub reference_revision: Option<u32>,
    pub reference_label: String,
    pub trace: Option<String>,
    pub trace_label: String,
    pub status: EvidenceStatus,
    /// Length of the reference sequence: the denominator of the coverage.
    pub reference_len: Option<usize>,
    /// Reference positions aligned to an observed read base.
    pub covered_bases: Option<usize>,
    /// `covered_bases / reference_len`; `None` when no measurement is available.
    pub coverage: Option<f64>,
    pub read_len: Option<usize>,
    /// True when the read was aligned as its reverse complement.
    pub reversed: bool,
    pub identity: Option<f32>,
    pub columns: Vec<Column>,
    pub discrepancies: Vec<Discrepancy>,
}

impl Evidence {
    /// Read position observing reference position `ref_pos`, if any. `None` means the displayed
    /// reference position has no corresponding observation (it is outside the aligned region or
    /// deleted in the read).
    pub fn ref_to_read(&self, ref_pos: usize) -> Option<usize> {
        self.columns.iter().find(|c| c.ref_pos == Some(ref_pos)).and_then(|c| c.read_pos)
    }

    /// Reference position observed by read position `read_pos`, if any.
    pub fn read_to_ref(&self, read_pos: usize) -> Option<usize> {
        self.columns.iter().find(|c| c.read_pos == Some(read_pos)).and_then(|c| c.ref_pos)
    }
}

fn iupac_hit(code: u8, base: u8) -> bool {
    let code = code.to_ascii_uppercase();
    if code == b'N' || base == b'N' {
        return true;
    }
    crate::sequtil::iupac_base_matches(code, base)
}

/// Evaluate the evidence of one linked sample against the current project content.
pub fn evaluate(project: &Project, sample: &SampleEntry) -> Evidence {
    let mut ev = Evidence {
        sample: sample.sample.clone(),
        reference: sample.reference.clone(),
        reference_revision: None,
        reference_label: String::new(),
        trace: sample.trace.clone(),
        trace_label: String::new(),
        status: EvidenceStatus::MissingReference,
        reference_len: None,
        covered_bases: None,
        coverage: None,
        read_len: None,
        reversed: false,
        identity: None,
        columns: Vec::new(),
        discrepancies: Vec::new(),
    };
    // reference
    let ref_doc = sample.reference.as_deref().and_then(|id| project.doc(id));
    let Some(ref_doc) = ref_doc else {
        return ev;
    };
    ev.reference_label = project.display_label(&ref_doc.id);
    ev.reference_revision = Some(ref_doc.revision);
    let ref_seq = match project.content_path(&ref_doc.id).map(|p| crate::samples::load_file(&p, 0)) {
        Some(Ok(d)) if d.trace.is_none() && !d.seq.is_empty() && !d.is_protein => d.seq.clone(),
        _ => {
            ev.status = EvidenceStatus::UnreadableReference;
            return ev;
        }
    };
    ev.reference_len = Some(ref_seq.len());
    // trace
    let trace_doc = sample.trace.as_deref().and_then(|id| project.doc(id));
    let Some(trace_doc) = trace_doc else {
        ev.status = EvidenceStatus::MissingTrace;
        return ev;
    };
    ev.trace_label = project.display_label(&trace_doc.id);
    let trace_read = match project.content_path(&trace_doc.id).map(|p| crate::samples::load_file(&p, 0)) {
        Some(Ok(d)) if d.trace.is_some() && !d.seq.is_empty() => Some(d.seq.clone()),
        _ => None,
    };
    let Some(read) = trace_read else {
        ev.status = EvidenceStatus::UnreadableTrace;
        return ev;
    };
    ev.read_len = Some(read.len());
    if read.len() < MIN_READ_LEN {
        ev.status = EvidenceStatus::NoAlignment;
        return ev;
    }
    // local alignment of the read against the reference, both orientations
    let matrix = Matrix::parse("NUC44", align::MATRIX_NUC44).expect("built-in matrix");
    let params = AlignParams { mode: AlignMode::Local, gap_open: 10, gap_extend: 1 };
    let fwd = align::align_pair(&read, &ref_seq, &matrix, &params);
    let rc = crate::sequtil::revcomp(&read);
    let rev = align::align_pair(&rc, &ref_seq, &matrix, &params);
    let reversed = rev.score > fwd.score;
    let al = if reversed { &rev } else { &fwd };
    let read_used: &[u8] = if reversed { &rc } else { &read };
    if al.paired == 0 {
        ev.status = EvidenceStatus::NoAlignment;
        return ev;
    }
    ev.reversed = reversed;
    ev.identity = Some(al.identity());
    // walk the alignment columns, mapping every residue to its position on both sides
    let mut ra = al.start_a;
    let mut rf = al.start_b;
    let mut covered = 0usize;
    for c in 0..al.a_aligned.len() {
        let ca = al.a_aligned[c];
        let cb = al.b_aligned[c];
        let ref_pos = if cb != b'-' {
            let p = rf;
            rf += 1;
            Some(p)
        } else {
            None
        };
        let aligned_read_pos = if ca != b'-' {
            let p = ra;
            ra += 1;
            Some(p)
        } else {
            None
        };
        let read_pos = aligned_read_pos.map(|p| if reversed { read.len() - 1 - p } else { p });
        if let (Some(_), Some(_)) = (ref_pos, read_pos) {
            covered += 1;
        }
        ev.columns.push(Column { ref_pos, read_pos, ref_base: if cb == b'-' { b'-' } else { cb }, read_base: if ca == b'-' { b'-' } else { ca } });
        if let (Some(rp), Some(qp)) = (ref_pos, read_pos) {
            if !iupac_hit(cb, ca) {
                ev.discrepancies.push(Discrepancy { ref_pos: rp, read_pos: qp, read_base: ca, ref_base: cb });
            }
        }
    }
    let _ = read_used;
    ev.covered_bases = Some(covered);
    ev.coverage = Some(covered as f64 / ref_seq.len() as f64);
    ev.status = EvidenceStatus::Ok;
    ev
}

/// Evaluate every linked sample of the project, in link order.
pub fn evaluate_all(project: &Project) -> Vec<Evidence> {
    project.samples.iter().map(|s| evaluate(project, s)).collect()
}

/// One row of a sample sheet: sample id, reference document name (or id) and trace record name.
#[derive(Clone, Debug, PartialEq)]
pub struct SampleRow {
    pub sample: String,
    pub reference: String,
    pub trace: String,
}

/// Result of matching one sheet name against the project documents.
#[derive(Clone, Debug, PartialEq)]
pub enum Match {
    Unique(String),
    /// Several documents share the name; the user has to pick one.
    Ambiguous(Vec<String>),
    Missing,
}

impl Match {
    pub fn doc_id(&self) -> Option<&str> {
        match self {
            Match::Unique(id) => Some(id),
            _ => None,
        }
    }
}

/// A proposed sample link from a sheet row.
#[derive(Clone, Debug, PartialEq)]
pub struct Proposal {
    pub sample: String,
    pub reference: Match,
    pub trace: Match,
    /// True when the sample already has a link in the project.
    pub existing: bool,
}

impl Proposal {
    /// A proposal can be applied as it is when the sample is new and both sides resolved
    /// uniquely (a trace may be left out when the sheet lists none).
    pub fn ready(&self) -> bool {
        !self.existing && matches!(self.reference, Match::Unique(_)) && matches!(self.trace, Match::Unique(_) | Match::Missing)
    }
}

fn match_doc(project: &Project, name: &str, trace: bool) -> Match {
    let key = name.trim();
    if key.is_empty() {
        return Match::Missing;
    }
    if let Some(d) = project.doc(key) {
        return Match::Unique(d.id.clone());
    }
    let mut hits: Vec<String> = Vec::new();
    for d in &project.docs {
        if trace && d.kind != DocKind::Trace {
            continue;
        }
        if !trace && d.kind == DocKind::Trace {
            continue;
        }
        let stem = std::path::Path::new(&d.name).file_stem().and_then(|s| s.to_str()).unwrap_or("");
        let hit = d.name == key
            || (!stem.is_empty() && stem == key)
            || project.display_label(&d.id) == key
            || d.imported_from.as_ref().and_then(|p| p.file_name()).map(|n| n.to_string_lossy() == key).unwrap_or(false);
        if hit {
            hits.push(d.id.clone());
        }
    }
    match hits.len() {
        0 => Match::Missing,
        1 => Match::Unique(hits.remove(0)),
        _ => Match::Ambiguous(hits),
    }
}

/// Parse a sample sheet CSV (`sample`, `reference`, `trace` columns, case-insensitive; a
/// missing trace column is allowed).
pub fn parse_sample_sheet(text: &str) -> Result<Vec<SampleRow>, String> {
    let sheet = crate::meta_import::parse_csv(text);
    let col = |name: &str| sheet.headers.iter().position(|h| h.eq_ignore_ascii_case(name));
    let (Some(s), Some(r)) = (col("sample").or_else(|| col("sample_id")), col("reference")) else {
        return Err("the sheet needs a sample column and a reference column".to_string());
    };
    let t = col("trace");
    let mut rows = Vec::new();
    for (i, row) in sheet.rows.iter().enumerate() {
        let sample = row.get(s).cloned().unwrap_or_default();
        if sample.trim().is_empty() {
            return Err(format!("row {} has no sample id", i + 1));
        }
        rows.push(SampleRow {
            sample: sample.trim().to_string(),
            reference: row.get(r).cloned().unwrap_or_default(),
            trace: t.and_then(|c| row.get(c)).cloned().unwrap_or_default(),
        });
    }
    Ok(rows)
}

/// Preview proposed groupings from a sheet: existing samples are flagged (their link is not
/// overwritten silently), ambiguous or missing names stay unresolved.
pub fn propose(project: &Project, rows: &[SampleRow]) -> Vec<Proposal> {
    rows.iter()
        .map(|r| Proposal {
            sample: r.sample.clone(),
            reference: match_doc(project, &r.reference, false),
            trace: if r.trace.trim().is_empty() { Match::Missing } else { match_doc(project, &r.trace, true) },
            existing: project.samples.iter().any(|s| s.sample == r.sample),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workspace::{StorageChoice, WsError};
    use std::fs;

    struct Tmp(std::path::PathBuf);
    impl Drop for Tmp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    fn tmp(tag: &str) -> Tmp {
        let p = std::env::temp_dir().join(format!("genecraft-review-{}-{}", tag, std::process::id()));
        let _ = fs::remove_dir_all(&p);
        fs::create_dir_all(&p).unwrap();
        Tmp(p)
    }

    /// A tiny classic-layout SCF file whose called bases are `bases`.
    fn scf_bytes(bases: &[u8]) -> Vec<u8> {
        let samples = bases.len() * 4;
        let mut f = Vec::new();
        f.extend_from_slice(b".scf");
        for v in [samples as u32, 128, bases.len() as u32, 0, 0, 128 + samples as u32 * 8, 0, 0] {
            f.extend_from_slice(&v.to_be_bytes());
        }
        f.extend_from_slice(b"2.00");
        f.resize(128, 0);
        let chan = |b: u8| match b {
            b'A' => 0,
            b'C' => 1,
            b'G' => 2,
            _ => 3,
        };
        for k in 0..4 {
            for i in 0..samples {
                let mut v: i16 = 10;
                if i % 4 == 2 && chan(bases[i / 4]) == k {
                    v = 900;
                }
                f.extend_from_slice(&v.to_be_bytes());
            }
        }
        for (b, &base) in bases.iter().enumerate() {
            f.extend_from_slice(&((b * 4 + 2) as u32).to_be_bytes());
            f.push(50);
            f.extend_from_slice(&[0, 0, 0]);
            f.push(base);
            f.extend_from_slice(&[0, 0, 0]);
        }
        f
    }

    fn fasta(seq: &str) -> Vec<u8> {
        format!(">ref\n{}\n", seq).into_bytes()
    }

    // 60 bp reference; positions 20..32 vary between the reads below
    const REF: &str = "ATGCTAGACGTTCCGGAATCGATCGGCTATAGCATGCGATCCGTTAGCAATGGCCTAGCT";

    fn setup(tag: &str) -> (Tmp, Project) {
        let t = tmp(tag);
        let rf = t.0.join("ref.fasta");
        fs::write(&rf, fasta(REF)).unwrap();
        let mut p = Project::create(&t.0.join("proj"), "Review").unwrap();
        let r = p.import(&rf, StorageChoice::Linked, None).unwrap();
        p.samples.push(SampleEntry { sample: "S_match".into(), reference: Some(r.id.clone()), trace: None, decision: crate::workspace::ReviewState::Unreviewed, note: String::new() });
        (t, p)
    }

    fn add_trace(t: &Tmp, p: &mut Project, name: &str, bases: &[u8]) -> String {
        let path = t.0.join(name);
        fs::write(&path, scf_bytes(bases)).unwrap();
        let d = p.import(&path, StorageChoice::Linked, None).unwrap();
        assert_eq!(d.kind, DocKind::Trace);
        d.id
    }

    #[test]
    fn complete_match_reports_full_coverage_and_no_discrepancy() {
        let (t, mut p) = setup("match");
        let read = &REF.as_bytes()[10..50]; // 40 of the 60 reference bases
        let tid = add_trace(&t, &mut p, "s1.scf", read);
        p.set_sample("S_match", p.samples[0].reference.clone().as_deref(), Some(&tid)).unwrap();
        let ev = evaluate(&p, &p.samples[0]);
        assert_eq!(ev.status, EvidenceStatus::Ok);
        assert_eq!(ev.reference_len, Some(60));
        assert_eq!(ev.read_len, Some(40));
        assert_eq!(ev.covered_bases, Some(40));
        assert_eq!(ev.coverage, Some(40.0 / 60.0), "coverage denominator is the full reference length");
        assert!(ev.discrepancies.is_empty());
        assert_eq!(ev.identity, Some(1.0));
        assert!(!ev.reversed);
        // coordinate mapping follows the alignment: read base 0 is reference position 10
        assert_eq!(ev.ref_to_read(10), Some(0));
        assert_eq!(ev.read_to_ref(0), Some(10));
        assert_eq!(ev.read_to_ref(39), Some(49));
        // positions outside the read have no observation
        assert_eq!(ev.ref_to_read(0), None);
        assert_eq!(ev.ref_to_read(59), None);
        assert_eq!(ev.ref_to_read(50), None);
    }

    #[test]
    fn mismatch_is_located_on_the_reference_and_mapped_back_to_the_read() {
        let (t, mut p) = setup("mismatch");
        let mut read = REF.as_bytes()[10..50].to_vec();
        read[5] = if read[5] == b'A' { b'G' } else { b'A' }; // reference position 15
        let tid = add_trace(&t, &mut p, "s2.scf", &read);
        p.set_sample("S_match", p.samples[0].reference.clone().as_deref(), Some(&tid)).unwrap();
        let ev = evaluate(&p, &p.samples[0]);
        assert_eq!(ev.status, EvidenceStatus::Ok);
        assert_eq!(ev.discrepancies.len(), 1, "{:?}", ev.discrepancies);
        let d = &ev.discrepancies[0];
        assert_eq!((d.ref_pos, d.read_pos), (15, 5));
        assert_eq!(d.ref_base, REF.as_bytes()[15]);
        assert_eq!(d.read_base, read[5]);
        assert_ne!(d.ref_base, d.read_base);
        assert!(ev.coverage.unwrap() > 0.6, "a mismatch is still covered");
        // navigating from the discrepancy: reference 15 <-> read 5
        assert_eq!(ev.ref_to_read(15), Some(5));
        assert_eq!(ev.read_to_ref(5), Some(15));
    }

    #[test]
    fn reverse_reads_map_coordinates_back_to_the_read_orientation() {
        let (t, mut p) = setup("reverse");
        // a read from the bottom strand: reverse complement of reference 10..50, with one change
        let mut fwd = REF.as_bytes()[10..50].to_vec();
        fwd[20] = if fwd[20] == b'C' { b'T' } else { b'C' }; // reference position 30
        let read = crate::sequtil::revcomp(&fwd);
        let tid = add_trace(&t, &mut p, "s3.scf", &read);
        p.set_sample("S_match", p.samples[0].reference.clone().as_deref(), Some(&tid)).unwrap();
        let ev = evaluate(&p, &p.samples[0]);
        assert_eq!(ev.status, EvidenceStatus::Ok);
        assert!(ev.reversed, "the reverse complement aligned better");
        assert_eq!(ev.discrepancies.len(), 1, "{:?}", ev.discrepancies);
        let d = &ev.discrepancies[0];
        assert_eq!(d.ref_pos, 30);
        // read is the reverse complement of reference 10..50: read position i is fwd position 39 - i
        assert_eq!(d.read_pos, 39 - 20);
        assert_eq!(ev.read_to_ref(39 - 20), Some(30));
        assert_eq!(ev.ref_to_read(30), Some(39 - 20));
        // the first read base (5' end of the read) observes the highest reference position
        assert_eq!(ev.read_to_ref(0), Some(49));
        assert_eq!(ev.ref_to_read(49), Some(0));
    }

    #[test]
    fn deletions_have_no_observation_and_coverage_counts_only_covered_reference_bases() {
        let (t, mut p) = setup("gap");
        // the read covers reference 10..50 but misses reference positions 24..29 (six bases)
        let mut read = REF.as_bytes()[10..24].to_vec();
        read.extend_from_slice(&REF.as_bytes()[30..50]);
        assert_eq!(read.len(), 34);
        let tid = add_trace(&t, &mut p, "s4.scf", &read);
        p.set_sample("S_match", p.samples[0].reference.clone().as_deref(), Some(&tid)).unwrap();
        let ev = evaluate(&p, &p.samples[0]);
        assert_eq!(ev.status, EvidenceStatus::Ok);
        // the deleted positions have no corresponding observation
        for pos in 24usize..30 {
            assert_eq!(ev.ref_to_read(pos), None, "reference {} is not observed", pos);
        }
        assert_eq!(ev.ref_to_read(23), Some(13));
        assert_eq!(ev.ref_to_read(30), Some(14), "the mapping continues after the gap");
        assert_eq!(ev.read_to_ref(14), Some(30));
        assert_eq!(ev.covered_bases, Some(34));
        assert_eq!(ev.coverage, Some(34.0 / 60.0));
        assert!(ev.discrepancies.is_empty(), "{:?}", ev.discrepancies);
    }

    #[test]
    fn missing_ambiguous_and_unreadable_evidence_never_passes() {
        let (t, mut p) = setup("missing");
        let ref_id = p.samples[0].reference.clone().unwrap();
        // no trace linked yet
        let ev = evaluate(&p, &p.samples[0]);
        assert_eq!(ev.status, EvidenceStatus::MissingTrace);
        assert!(!ev.status.ok());
        assert_eq!((ev.coverage, ev.covered_bases, ev.discrepancies.len()), (None, None, 0), "no measurement is shown as unavailable");
        // a trace record whose bytes are not a chromatogram
        let junk = t.0.join("junk.scf");
        fs::write(&junk, b"this is not an scf file").unwrap();
        let jid = p.import(&junk, StorageChoice::Linked, None).unwrap().id;
        assert_eq!(p.doc(&jid).unwrap().kind, DocKind::Trace);
        p.set_sample("S_match", Some(&ref_id), Some(&jid)).unwrap();
        let ev = evaluate(&p, &p.samples[0]);
        assert_eq!(ev.status, EvidenceStatus::UnreadableTrace);
        assert_eq!(ev.coverage, None);
        // a very short read is readable but is no alignment evidence
        let short = add_trace(&t, &mut p, "short.scf", b"ATGAAACCC");
        p.set_sample("S_match", Some(&ref_id), Some(&short)).unwrap();
        let ev = evaluate(&p, &p.samples[0]);
        assert_eq!(ev.status, EvidenceStatus::NoAlignment);
        assert_eq!(ev.read_len, Some(9));
        assert_eq!(ev.coverage, None);
        // a sample without a reference
        p.set_sample("S_orphan", None, Some(&short)).unwrap();
        let ev = evaluate(&p, p.samples.iter().find(|s| s.sample == "S_orphan").unwrap());
        assert_eq!(ev.status, EvidenceStatus::MissingReference);
        // the linked file disappears: the evidence is not current anymore
        let good = add_trace(&t, &mut p, "good.scf", &REF.as_bytes()[5..45]);
        p.set_sample("S_match", Some(&ref_id), Some(&good)).unwrap();
        assert_eq!(evaluate(&p, &p.samples[0]).status, EvidenceStatus::Ok);
        fs::remove_file(t.0.join("good.scf")).unwrap();
        assert_eq!(evaluate(&p, &p.samples[0]).status, EvidenceStatus::UnreadableTrace);
        let _ = WsError::NoSuchDocument(String::new());
    }

    #[test]
    fn sample_sheet_proposals_resolve_names_and_flag_ambiguity_and_existing_links() {
        let (t, mut p) = setup("sheet");
        let r2 = t.0.join("other/ref.fasta");
        fs::create_dir_all(r2.parent().unwrap()).unwrap();
        fs::write(&r2, fasta(REF)).unwrap();
        let r2id = p.import(&r2, StorageChoice::Linked, None).unwrap().id;
        let trace = add_trace(&t, &mut p, "read1.scf", &REF.as_bytes()[5..45]);
        let rows = parse_sample_sheet("sample,reference,trace\nS_new,ref,read1\nS_match,ref,\nS_other,ref,read1\nS_missing,nope,read1\nS_x,,\n").unwrap();
        assert_eq!(rows.len(), 5);
        assert_eq!(rows[0], SampleRow { sample: "S_new".into(), reference: "ref".into(), trace: "read1".into() });
        // "ref" matches two reference documents with the same name: ambiguous until one is picked by id
        let props = propose(&p, &rows);
        match &props[0].reference {
            Match::Ambiguous(ids) => assert_eq!(ids.len(), 2, "{:?}", ids),
            other => panic!("expected ambiguous, got {:?}", other),
        }
        assert_eq!(props[0].trace, Match::Unique(trace.clone()));
        assert!(!props[0].ready());
        assert!(props[1].existing, "S_match exists in the project: its link is not overwritten silently");
        assert_eq!(props[2].reference, props[0].reference);
        assert_eq!(props[3].reference, Match::Missing);
        assert_eq!(props[4].reference, Match::Missing);
        assert_eq!(props[4].trace, Match::Missing);
        // resolving by id makes a proposal ready
        let rows2 = parse_sample_sheet(&format!("sample,reference,trace\nS_new,{},read1.scf\n", r2id)).unwrap();
        let props2 = propose(&p, &rows2);
        assert_eq!(props2[0].reference, Match::Unique(r2id.clone()));
        assert_eq!(props2[0].trace, Match::Unique(trace.clone()));
        assert!(props2[0].ready());
        // a trace name that points at a sequence document is not a trace match
        let rows3 = parse_sample_sheet(&format!("sample,reference,trace\nS_new,{},ref.fasta\n", r2id)).unwrap();
        assert_eq!(propose(&p, &rows3)[0].trace, Match::Missing);
        // malformed sheets are refused with a reason
        assert!(parse_sample_sheet("reference,trace\nref,read1\n").unwrap_err().contains("sample"));
        assert!(parse_sample_sheet("sample,reference\n,ref\n").unwrap_err().contains("no sample id"));
    }
}
