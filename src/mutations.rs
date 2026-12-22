//! Feature-aware mutation detection.
//!
//! Every feature remembers the DNA sequence it was annotated against (`Feature::ref_seq`, in
//! transcription order, 5'→3'). When the document sequence is edited, [`feature_mutations_for`]
//! compares the current feature DNA with that baseline — nucleotide (NA) changes with `c.`
//! labels (`c.123A>G`, `c.45_47del`, `c.60_61insT`, `c.45_47delinsAA`) and, for CDS features,
//! protein changes with `p.`-style labels (`A123T`, `R100*`, `A123fs`, `A123del`, `A123ins`).
//! The map, sequence view, feature table and description panel show these labels.

use crate::model::{Feature, DnaDoc};
use crate::sequtil;

/// DNA of a feature in top-strand order: segments concatenated in their listed order (wrapping
/// at the origin of a circular molecule), without reverse-complementing the reverse strand.
fn feature_dna_top(f: &Feature, seq: &[u8], seq_len: usize) -> Vec<u8> {
    let mut dna: Vec<u8> = Vec::new();
    for seg in &f.segments {
        for (a, b) in sequtil::range_pieces(seg.start, seg.end, seq_len) {
            let a = a.min(seq.len());
            let b = b.min(seq.len());
            if b > a {
                dna.extend_from_slice(&seq[a..b]);
            }
        }
    }
    dna
}

/// DNA of a feature in transcription order (sense strand, 5'→3'): segments in order, reverse
/// complemented for reverse-strand features.
pub fn feature_dna(f: &Feature, seq: &[u8], seq_len: usize) -> Vec<u8> {
    let dna = feature_dna_top(f, seq, seq_len);
    if f.directionality == 2 {
        sequtil::revcomp(&dna)
    } else {
        dna
    }
}

/// Translation of a feature's DNA, exactly as `Feature::compute_translation` does it: honours
/// `codon_start`, reads triplets and stops after the first stop codon (inclusive).
pub fn translate_feature(f: &Feature, dna: &[u8]) -> String {
    let skip = f.qualifier("codon_start").and_then(|v| v.trim().parse::<usize>().ok()).unwrap_or(1).saturating_sub(1);
    let frame = skip % 3;
    let mut out = String::new();
    let mut i = frame;
    while i + 3 <= dna.len() {
        let aa = sequtil::codon_aa([dna[i].to_ascii_uppercase(), dna[i + 1].to_ascii_uppercase(), dna[i + 2].to_ascii_uppercase()]);
        out.push(aa);
        i += 3;
        if aa == '*' {
            break;
        }
    }
    out
}

// ---------------------------------------------------------------------
// Minimal CDS checks (1.11.0): internal stop codon, join() reading frame
// ---------------------------------------------------------------------

/// Bases to skip at the 5' end of the feature DNA for a `codon_start` qualifier (1-based; 1
/// when absent), exactly as [`translate_feature`] and `Feature::compute_translation` do.
fn codon_start_offset(codon_start: usize) -> usize {
    codon_start.saturating_sub(1) % 3
}

/// Internal stop codon check: a stop codon in the reading frame that is followed by at least one
/// more complete codon. `dna` is the feature DNA in top-strand order (segments concatenated),
/// `codon_start` the GenBank qualifier value (1-based; 1 when absent) and `reverse` whether the
/// feature is on the reverse strand (the DNA is reverse-complemented first).
///
/// Returns `(codon, pos)`: the 0-based codon number counted from c.1 and the 0-based offset of
/// the stop codon in the transcription-order DNA. `None` when the only stop codon is the
/// terminal one at the end of the reading frame, or when the CDS has no stop codon at all.
pub fn cds_internal_stop(dna: &[u8], codon_start: usize, reverse: bool) -> Option<(usize, usize)> {
    let oriented: Vec<u8> = if reverse { sequtil::revcomp(dna) } else { dna.to_vec() };
    let mut pos = codon_start_offset(codon_start);
    let mut codon = 0usize;
    while pos + 3 <= oriented.len() {
        let triplet = [oriented[pos].to_ascii_uppercase(), oriented[pos + 1].to_ascii_uppercase(), oriented[pos + 2].to_ascii_uppercase()];
        if sequtil::codon_aa(triplet) == '*' {
            // a stop is terminal when it is the last complete codon of the reading frame
            return if pos + 6 <= oriented.len() { Some((codon, pos)) } else { None };
        }
        codon += 1;
        pos += 3;
    }
    None
}

/// `join()` reading frame check: `true` when the coding sequence is a whole number of codons in
/// its reading frame, i.e. the bases after the `codon_start` offset are a multiple of 3. `dna` is
/// the feature DNA in top-strand order (segments concatenated by [`feature_dna`]), `reverse`
/// whether it is on the reverse strand. Reverse-complementing does not change the length, so the
/// strand cannot change this check.
pub fn cds_join_frame_ok(dna: &[u8], codon_start: usize, reverse: bool) -> bool {
    let _ = reverse;
    let skip = codon_start_offset(codon_start);
    dna.len() >= skip && (dna.len() - skip) % 3 == 0
}

/// The two minimal CDS checks for `feature` in the document sequence, as human-readable warnings
/// to show beside the translation. Empty for non-CDS features and for a clean CDS:
/// * an internal stop codon (the translation stops before the end of the CDS);
/// * a multi-segment (`join()`) feature whose coding length is not a multiple of 3.
pub fn cds_warnings(f: &Feature, seq: &[u8], seq_len: usize) -> Vec<String> {
    let cds = f.is_cds() || f.qualifier("translation").is_some() || f.segments.iter().any(|s| s.translated);
    if !cds || f.segments.is_empty() || seq.is_empty() {
        return Vec::new();
    }
    let dna = feature_dna_top(f, seq, seq_len);
    let reverse = f.directionality == 2;
    let codon_start = f.qualifier("codon_start").and_then(|v| v.trim().parse::<usize>().ok()).unwrap_or(1);
    let mut out: Vec<String> = Vec::new();
    if let Some((codon, _pos)) = cds_internal_stop(&dna, codon_start, reverse) {
        out.push(format!("Internal stop codon at codon {} — the translation stops before the end of the CDS", codon + 1));
    }
    if f.segments.len() > 1 && !cds_join_frame_ok(&dna, codon_start, reverse) {
        let skip = codon_start_offset(codon_start);
        let coding = dna.len().saturating_sub(skip);
        out.push(format!(
            "join() reading frame: {} coding bases after codon_start {} are not a multiple of 3 ({} extra base(s))",
            coding,
            codon_start,
            coding % 3
        ));
    }
    out
}

// ---------------------------------------------------------------------
// Nucleotide changes
// ---------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub enum NaChange {
    /// Single-base substitution at `pos` (0-based within the feature DNA).
    Sub { pos: usize, from: u8, to: u8 },
    /// Deletion of `len` bases starting at `pos`.
    Del { pos: usize, len: usize },
    /// Insertion of `seq` before 0-based index `pos` (0 = before the first base; `pos == old_len`
    /// = after the last base).
    Ins { pos: usize, seq: Vec<u8> },
    /// Replacement of `del` bases at `pos` by `ins` bases (consecutive mismatches, delins).
    Delins { pos: usize, del: Vec<u8>, ins: Vec<u8> },
}

impl NaChange {
    /// HGVS-like coding label, e.g. `c.123A>G`, `c.45_47del`, `c.60_61insT`, `c.45_47delinsAA`,
    /// numbered with c.1 at the first base of the feature DNA.
    pub fn label(&self) -> String {
        self.label_with_offset(0)
    }

    /// The same label with the numbering of a coding DNA reference sequence: `offset` is the
    /// number of leading feature bases before c.1 (the `codon_start` offset, 0 for a feature
    /// without `codon_start`). Bases before c.1 are numbered c.-1, c.-2, ... so that c.1 is the
    /// first base of the first complete codon, the same reading frame the protein labels use.
    pub fn label_with_offset(&self, offset: usize) -> String {
        // c. coordinate of the 0-based feature-DNA base `pos` (pos may be -1: the base just 5' of the feature)
        let c = |pos: i64| -> String {
            let n = pos + 1 - offset as i64;
            if n >= 1 {
                n.to_string()
            } else {
                (n - 1).to_string()
            }
        };
        match self {
            NaChange::Sub { pos, from, to } => format!("c.{}{}>{}", c(*pos as i64), *from as char, *to as char),
            NaChange::Del { pos, len } => {
                if *len <= 1 {
                    format!("c.{}del", c(*pos as i64))
                } else {
                    format!("c.{}_{}del", c(*pos as i64), c((pos + len - 1) as i64))
                }
            }
            NaChange::Ins { pos, seq } => {
                let s = String::from_utf8_lossy(seq);
                if *pos == 0 && offset == 0 {
                    format!("c.1ins{}", s)
                } else {
                    format!("c.{}_{}ins{}", c(*pos as i64 - 1), c(*pos as i64), s)
                }
            }
            NaChange::Delins { pos, del, ins } => {
                let s = String::from_utf8_lossy(ins);
                if del.len() <= 1 {
                    format!("c.{}delins{}", c(*pos as i64), s)
                } else {
                    format!("c.{}_{}delins{}", c(*pos as i64), c((pos + del.len() - 1) as i64), s)
                }
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Edit {
    Eq(usize),
    Del(usize), // count
    Ins(usize), // count
}

/// Diff two byte strings into runs of equal / deleted / inserted bases. Common prefix and suffix
/// are trimmed first; the middle is aligned by LCS for moderate sizes (so several separate
/// point mutations stay separate), and represented as one replacement otherwise.
fn diff_bytes(a: &[u8], b: &[u8]) -> Vec<Edit> {
    let mut p = 0;
    while p < a.len() && p < b.len() && a[p].eq_ignore_ascii_case(&b[p]) {
        p += 1;
    }
    let mut s = 0;
    while s < a.len() - p && s < b.len() - p && a[a.len() - 1 - s].eq_ignore_ascii_case(&b[b.len() - 1 - s]) {
        s += 1;
    }
    let ma = &a[p..a.len() - s];
    let mb = &b[p..b.len() - s];
    let mut ops: Vec<Edit> = Vec::new();
    if p > 0 {
        ops.push(Edit::Eq(p));
    }
    if !ma.is_empty() || !mb.is_empty() {
        if ma.len() * mb.len() <= 400_000 {
            // LCS table (m × n)
            let (m, n) = (ma.len(), mb.len());
            let mut dp = vec![0u32; (m + 1) * (n + 1)];
            for i in (0..m).rev() {
                for j in (0..n).rev() {
                    dp[i * (n + 1) + j] = if ma[i].eq_ignore_ascii_case(&mb[j]) {
                        dp[(i + 1) * (n + 1) + j + 1] + 1
                    } else {
                        dp[(i + 1) * (n + 1) + j].max(dp[i * (n + 1) + j + 1])
                    };
                }
            }
            let (mut i, mut j) = (0usize, 0usize);
            while i < m || j < n {
                if i < m && j < n && ma[i].eq_ignore_ascii_case(&mb[j]) {
                    let mut k = 0;
                    while i + k < m && j + k < n && ma[i + k].eq_ignore_ascii_case(&mb[j + k]) {
                        k += 1;
                    }
                    ops.push(Edit::Eq(k));
                    i += k;
                    j += k;
                } else if j < n && (i == m || dp[i * (n + 1) + j + 1] >= dp[(i + 1) * (n + 1) + j]) {
                    let mut k = 0;
                    while j + k < n && (i == m || dp[i * (n + 1) + j + k + 1] >= dp[(i + 1) * (n + 1) + j + k]) && !(i < m && ma[i].eq_ignore_ascii_case(&mb[j + k])) {
                        k += 1;
                    }
                    if k == 0 {
                        k = 1;
                    }
                    ops.push(Edit::Ins(k));
                    j += k;
                } else {
                    let mut k = 0;
                    while i + k < m && (j == n || dp[(i + k + 1) * (n + 1) + j] >= dp[(i + k) * (n + 1) + j + 1]) && !(j < n && ma[i + k].eq_ignore_ascii_case(&mb[j])) {
                        k += 1;
                    }
                    if k == 0 {
                        k = 1;
                    }
                    ops.push(Edit::Del(k));
                    i += k;
                }
            }
        } else if ma.len() == mb.len() {
            for k in 0..ma.len() {
                if ma[k].eq_ignore_ascii_case(&mb[k]) {
                    ops.push(Edit::Eq(1));
                } else {
                    ops.push(Edit::Del(1));
                    ops.push(Edit::Ins(1));
                }
            }
        } else {
            ops.push(Edit::Del(ma.len()));
            ops.push(Edit::Ins(mb.len()));
        }
    }
    if s > 0 {
        ops.push(Edit::Eq(s));
    }
    // merge adjacent runs of the same kind
    let mut merged: Vec<Edit> = Vec::new();
    for op in ops {
        match (merged.last_mut(), op) {
            (Some(Edit::Eq(x)), Edit::Eq(n)) | (Some(Edit::Del(x)), Edit::Del(n)) | (Some(Edit::Ins(x)), Edit::Ins(n)) => *x += n,
            _ => merged.push(op),
        }
    }
    merged
}

/// Build the nucleotide changes between a baseline and the current feature DNA.
pub fn na_changes(baseline: &[u8], current: &[u8]) -> Vec<NaChange> {
    // Same length: every difference is a substitution (no alignment ambiguity).
    if baseline.len() == current.len() {
        let mut subs = Vec::new();
        for i in 0..baseline.len() {
            let (from, to) = (baseline[i].to_ascii_uppercase(), current[i].to_ascii_uppercase());
            if from != to {
                subs.push(NaChange::Sub { pos: i, from, to });
            }
        }
        return subs;
    }
    let ops = diff_bytes(baseline, current);
    let mut out: Vec<NaChange> = Vec::new();
    let mut ia = 0usize; // index into baseline
    let mut ib = 0usize; // index into current
    let mut k = 0usize;
    while k < ops.len() {
        match ops[k] {
            Edit::Eq(n) => {
                ia += n;
                ib += n;
                k += 1;
            }
            Edit::Del(d) => {
                // a run of Del + Ins (in either order) at the same spot is a replacement
                let mut del = d;
                let mut ins = 0usize;
                let mut kk = k + 1;
                if kk < ops.len() {
                    if let Edit::Ins(n) = ops[kk] {
                        ins = n;
                        kk += 1;
                    }
                }
                if kk < ops.len() {
                    // Ins followed by Del is already handled above; Del after Del was merged
                }
                if ins == 0 {
                    out.push(NaChange::Del { pos: ia, len: del });
                } else if del == ins {
                    // substitutions (one entry per changed base)
                    for j in 0..del {
                        let (from, to) = (baseline[ia + j].to_ascii_uppercase(), current[ib + j].to_ascii_uppercase());
                        if from != to {
                            out.push(NaChange::Sub { pos: ia + j, from, to });
                        }
                    }
                } else if del <= 2 && ins == 1 {
                    // e.g. a codon change written as 2 del + 1 ins is still a delins
                    out.push(NaChange::Delins { pos: ia, del: baseline[ia..ia + del].to_vec(), ins: current[ib..ib + ins].to_vec() });
                } else {
                    out.push(NaChange::Delins { pos: ia, del: baseline[ia..ia + del].to_vec(), ins: current[ib..ib + ins].to_vec() });
                }
                ia += del;
                ib += ins;
                k = kk;
            }
            Edit::Ins(n) => {
                // an insertion followed by a deletion at the same spot is a replacement
                let mut ins = n;
                let mut del = 0usize;
                let mut kk = k + 1;
                if kk < ops.len() {
                    if let Edit::Del(d) = ops[kk] {
                        del = d;
                        kk += 1;
                    }
                }
                if del == 0 {
                    out.push(NaChange::Ins { pos: ia, seq: current[ib..ib + ins].to_vec() });
                } else if del == ins {
                    for j in 0..del {
                        let (from, to) = (baseline[ia + j].to_ascii_uppercase(), current[ib + j].to_ascii_uppercase());
                        if from != to {
                            out.push(NaChange::Sub { pos: ia + j, from, to });
                        }
                    }
                } else {
                    out.push(NaChange::Delins { pos: ia, del: baseline[ia..ia + del].to_vec(), ins: current[ib..ib + ins].to_vec() });
                }
                ia += del;
                ib += ins;
                k = kk;
            }
        }
    }
    // consecutive single-base substitutions read better as one delins when there are many
    out
}

// ---------------------------------------------------------------------
// Protein changes
// ---------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AaKind {
    Substitution,
    Frameshift,
    Deletion,
    Insertion,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AaChange {
    /// 1-based amino-acid position in the reference protein.
    pub pos: usize,
    pub reference: char,
    /// New amino acid (`*` = stop) for substitutions.
    pub alt: char,
    pub kind: AaKind,
}

impl AaChange {
    /// Protein label: `A123T`, `R100*`, `*123Q`, `A123fs`, `A123del`, `A123ins`.
    pub fn label(&self) -> String {
        match self.kind {
            AaKind::Substitution => format!("{}{}{}", self.reference, self.pos, self.alt),
            AaKind::Frameshift => format!("{}{}fs", self.reference, self.pos),
            AaKind::Deletion => format!("{}{}del", self.reference, self.pos),
            AaKind::Insertion => format!("{}{}ins", self.reference, self.pos),
        }
    }
}

/// Protein changes between a reference translation and the current translation. `frameshift`
/// tells whether the coding DNA length changed by a number of bases that is not a multiple of
/// three (then a length change of the protein is reported as a frameshift, not as an in-frame
/// insertion/deletion).
pub fn aa_changes(reference: &str, current: &str, frameshift: bool) -> Vec<AaChange> {
    if reference == current {
        return Vec::new();
    }
    let ra: Vec<char> = reference.chars().collect();
    let ca: Vec<char> = current.chars().collect();
    let mut p = 0;
    while p < ra.len() && p < ca.len() && ra[p] == ca[p] {
        p += 1;
    }
    // Nonsense (premature stop) and stop-loss mutations are single substitutions.
    if p < ra.len() && p < ca.len() {
        if ca[p] == '*' {
            return vec![AaChange { pos: p + 1, reference: ra[p], alt: '*', kind: AaKind::Substitution }];
        }
        if ra[p] == '*' {
            return vec![AaChange { pos: p + 1, reference: '*', alt: ca[p], kind: AaKind::Substitution }];
        }
    }
    if ra.len() == ca.len() {
        let mut out: Vec<AaChange> = Vec::new();
        for i in p..ra.len() {
            if ra[i] != ca[i] {
                out.push(AaChange { pos: i + 1, reference: ra[i], alt: ca[i], kind: AaKind::Substitution });
            }
        }
        return out;
    }
    if frameshift {
        let r0 = *ra.get(p).unwrap_or(ra.last().unwrap_or(&'*'));
        return vec![AaChange { pos: p + 1, reference: r0, alt: '?', kind: AaKind::Frameshift }];
    }
    let r0 = *ra.get(p).unwrap_or(ra.last().unwrap_or(&'*'));
    if ca.len() < ra.len() {
        vec![AaChange { pos: p + 1, reference: r0, alt: '-', kind: AaKind::Deletion }]
    } else {
        vec![AaChange { pos: p + 1, reference: r0, alt: '+', kind: AaKind::Insertion }]
    }
}

// ---------------------------------------------------------------------
// Per-feature result
// ---------------------------------------------------------------------

#[derive(Clone, Debug, Default, PartialEq)]
pub struct FeatureMutations {
    /// Nucleotide changes relative to the annotated sequence.
    pub na: Vec<NaChange>,
    /// Protein changes (CDS features only).
    pub aa: Vec<AaChange>,
    /// The coding DNA changed but the protein did not (silent mutation).
    pub silent: bool,
    /// Leading feature bases before c.1 (the `codon_start` offset; 0 without a `codon_start`
    /// qualifier). `na_labels` numbers the DNA changes from c.1 so they agree with the protein
    /// labels of the same reading frame.
    pub na_offset: usize,
}

impl FeatureMutations {
    pub fn is_empty(&self) -> bool {
        self.na.is_empty() && self.aa.is_empty()
    }
    pub fn na_labels(&self) -> Vec<String> {
        self.na.iter().map(|c| c.label_with_offset(self.na_offset)).collect()
    }
    pub fn protein_labels(&self) -> Vec<String> {
        self.aa.iter().map(|c| c.label()).collect()
    }
    /// What the map and feature labels show: protein changes for CDS (`A123T`, `A123fs`), or
    /// nucleotide changes for other features (`c.123A>G`).
    pub fn short_labels(&self) -> Vec<String> {
        if !self.aa.is_empty() {
            self.protein_labels()
        } else {
            self.na_labels()
        }
    }
    /// Compact label for maps and tables: up to two changes, then "+N".
    pub fn short_label(&self) -> String {
        let labels = self.short_labels();
        if labels.len() <= 2 {
            labels.join(" ")
        } else {
            format!("{} +{}", labels[..2].join(" "), labels.len() - 2)
        }
    }
    /// Full one-line summary: protein changes, then the nucleotide changes in brackets
    /// (`p.A123T (c.367G>A)`); a coding change that leaves the protein unchanged reads
    /// `silent (c.9T>C)`.
    pub fn summary(&self) -> String {
        let na = self.na_labels();
        let shown = if na.len() > 3 { format!("{}, … (+{})", na[..3].join(", "), na.len() - 3) } else { na.join(", ") };
        if self.aa.is_empty() {
            if self.silent {
                return format!("silent ({})", shown);
            }
            return shown;
        }
        format!("p.{} ({})", self.protein_labels().join(", p."), shown)
    }
}

/// Mutations of a feature relative to its annotated baseline; `None` when unchanged or when the
/// feature has no baseline yet.
pub fn feature_mutations_for(f: &Feature, seq: &[u8]) -> Option<FeatureMutations> {
    let baseline = f.ref_seq.as_deref()?;
    if seq.is_empty() || f.segments.is_empty() {
        return None;
    }
    let current = feature_dna(f, seq, seq.len());
    if baseline.eq_ignore_ascii_case(&current) {
        return None;
    }
    let na = na_changes(baseline, &current);
    if na.is_empty() {
        return None;
    }
    let codon_start = f.qualifier("codon_start").and_then(|v| v.trim().parse::<usize>().ok()).unwrap_or(1);
    let na_offset = codon_start_offset(codon_start);
    let mut out = FeatureMutations { na, aa: Vec::new(), silent: false, na_offset };
    let cds = f.is_cds() || f.qualifier("translation").is_some() || f.segments.iter().any(|s| s.translated);
    if cds {
        let ref_prot = translate_feature(f, baseline);
        let cur_prot = translate_feature(f, &current);
        let frame_shift = (current.len() as i64 - baseline.len() as i64).rem_euclid(3) != 0;
        out.aa = aa_changes(&ref_prot, &cur_prot, frame_shift);
        if out.aa.is_empty() {
            out.silent = true;
        }
    }
    Some(out)
}

impl DnaDoc {
    /// Mutations of feature `f` relative to the sequence it was annotated against.
    pub fn feature_mutations(&self, f: &Feature) -> Option<FeatureMutations> {
        feature_mutations_for(f, &self.seq)
    }

    /// Give every feature that has no baseline yet the current sequence of its segments. Called
    /// when a document is opened or created so later edits can be detected.
    pub fn sync_feature_references(&mut self) {
        let seq = self.seq.clone();
        let len = seq.len();
        for f in self.features.iter_mut() {
            if f.ref_seq.is_none() && !f.segments.is_empty() {
                f.ref_seq = Some(feature_dna(f, &seq, len));
            }
        }
    }

    /// Total number of features that currently differ from their annotated sequence.
    pub fn mutated_feature_count(&self) -> usize {
        self.features.iter().filter(|f| self.feature_mutations(f).is_some()).count()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Segment, Topology};

    fn doc_with_cds() -> DnaDoc {
        // ATG GCT ... = M A ... ; 30 bp CDS with a stop-less frame
        let seq = b"TTTTTTATGGCTGCTGAATTTGGCCATAAAACGTAGGGGCCC".to_vec();
        let mut d = DnaDoc::new(1, "t.dna", seq);
        d.topology = Topology::Circular;
        let f = Feature::new(0, "geneA", "CDS", 6, 45, 1, "#2b8f54");
        // start at index 6: ATG GCT GCT GAA TTT GGC CAT AAA ACG TAG
        d.add_feature(f);
        d
    }

    fn mutations_baseline(d: &DnaDoc) -> Vec<u8> {
        feature_dna(&d.features[0], &d.seq, d.seq.len())
    }

    #[test]
    fn add_feature_records_the_baseline_and_no_mutation_is_reported_at_first() {
        let mut d = doc_with_cds();
        assert!(d.features[0].ref_seq.is_some());
        assert!(d.feature_mutations(&d.features[0]).is_none());
        assert_eq!(d.mutated_feature_count(), 0);
        // baseline is the CDS DNA in transcription order
        let f = &d.features[0];
        assert_eq!(f.ref_seq.as_deref(), Some(&b"ATGGCTGCTGAATTTGGCCATAAAACGTAGGGGCCCTTT"[..]));
    }

    #[test]
    fn missense_mutation_is_labeled_at_na_and_protein_level() {
        let mut d = doc_with_cds();
        // codon 2 GCT (A) → GAT (D): change base index 6+4 (0-based doc pos 10) C→A
        assert_eq!(d.seq[10], b'C');
        d.seq[10] = b'A';
        let f = &d.features[0];
        let m = d.feature_mutations(f).expect("mutation detected");
        assert_eq!(m.na_labels(), vec!["c.5C>A".to_string()]);
        assert_eq!(m.protein_labels(), vec!["A2D".to_string()]);
        assert!(!m.silent);
        assert_eq!(m.short_label(), "A2D");
        assert_eq!(m.summary(), "p.A2D (c.5C>A)");
        assert_eq!(d.mutated_feature_count(), 1);
    }

    #[test]
    fn silent_mutation_reports_na_only_and_is_marked_silent() {
        let mut d = doc_with_cds();
        // codon 3 GCT (A) → GCC (A): base index 6+8 = 14 T → C
        assert_eq!(d.seq[14], b'T');
        d.seq[14] = b'C';
        let m = d.feature_mutations(&d.features[0]).unwrap();
        assert_eq!(m.na_labels(), vec!["c.9T>C".to_string()]);
        assert!(m.aa.is_empty());
        assert!(m.silent);
        assert_eq!(m.short_label(), "c.9T>C");
        assert_eq!(m.summary(), "silent (c.9T>C)");
    }

    #[test]
    fn nonsense_and_stop_loss_and_frameshift_labels() {
        // codon 3 GCT (A) → TAA? change GAA (E, codon 4) → TAA stop: bases idx 6+9..12 "GAA" → "TAA"
        let mut d = doc_with_cds();
        assert_eq!(&d.seq[15..18], b"GAA");
        d.seq[15] = b'T';
        let m = d.feature_mutations(&d.features[0]).unwrap();
        assert_eq!(m.protein_labels(), vec!["E4*".to_string()]);
        assert_eq!(m.na_labels(), vec!["c.10G>T".to_string()]);
        // stop-loss: the stop codon TAG at c.28-30 → CAG (Q): now translation runs on
        let mut d = doc_with_cds();
        assert_eq!(&d.seq[6 + 27..6 + 30], b"TAG");
        d.seq[6 + 27] = b'C';
        let m = d.feature_mutations(&d.features[0]).unwrap();
        assert!(m.protein_labels().contains(&"*10Q".to_string()), "{:?}", m.protein_labels());
        // frameshift: insert one base after codon 3 (doc index 6+9)
        let mut d = doc_with_cds();
        d.insert_bases(15, b"A");
        let m = d.feature_mutations(&d.features[0]).unwrap();
        assert_eq!(m.protein_labels(), vec!["E4fs".to_string()]);
        assert_eq!(m.short_label(), "E4fs");
        assert!(m.na_labels()[0].contains("insA"), "{:?}", m.na_labels());
    }

    #[test]
    fn insertions_deletions_and_several_changes_have_hgvs_like_labels() {
        let base = b"ATGGCTGCTGAATTTGGCCATAAAACGTAG".to_vec();
        // deletion of 3 bases (codon GAA → deleted): c.10_12del
        let mut cur = base.clone();
        cur.drain(9..12);
        let na = na_changes(&base, &cur);
        assert_eq!(na.len(), 1);
        assert_eq!(na[0].label(), "c.10_12del");
        let m = feature_mutations_for(&Feature { ref_seq: Some(base.clone()), ..Feature::new(0, "g", "CDS", 0, 30, 1, "#2b8f54") }, &cur).unwrap();
        assert_eq!(m.protein_labels(), vec!["E4del".to_string()]);
        // insertion of 3 bases after c.9: c.9_10insTTC
        let mut cur = base.clone();
        cur.splice(9..9, b"TTC".iter().copied());
        let na = na_changes(&base, &cur);
        assert_eq!(na[0].label(), "c.9_10insTTC");
        // two separate point mutations stay separate
        let mut cur = base.clone();
        cur[4] = b'A'; // c.5C>A
        cur[15] = b'C'; // c.16G>C
        let na = na_changes(&base, &cur);
        assert_eq!(na.iter().map(|c| c.label()).collect::<Vec<_>>(), vec!["c.5C>A".to_string(), "c.16G>C".to_string()]);
        // deletion + insertion of different length at one spot is a delins
        let mut cur = base.clone();
        cur.splice(9..12, b"TT".iter().copied());
        let na = na_changes(&base, &cur);
        assert_eq!(na[0].label(), "c.10_12delinsTT");
        // two adjacent substitutions in one codon stay two base changes (same length overall)
        let mut cur = base.clone();
        cur[4] = b'A';
        cur[5] = b'C';
        let na = na_changes(&base, &cur);
        assert_eq!(na.iter().map(|c| c.label()).collect::<Vec<_>>(), vec!["c.5C>A".to_string(), "c.6T>C".to_string()]);
    }

    #[test]
    fn non_cds_features_report_nucleotide_changes_only_and_reverse_strand_works() {
        let mut d = DnaDoc::new(2, "r.dna", b"AAAACCCCGGGGTTTT".to_vec());
        // reverse-strand feature on 4..16: transcription DNA = revcomp(CCCCGGGGTTTT... )
        let mut f = Feature::new(0, "prom", "promoter", 4, 12, 2, "#2d74d4");
        d.add_feature(f.clone());
        f = d.features[0].clone();
        let base = f.ref_seq.clone().unwrap();
        // edit doc base at index 5 (within feature): its complement in transcription order
        d.seq[5] = b'G';
        let m = d.feature_mutations(&d.features[0]).unwrap();
        assert!(m.aa.is_empty() && !m.silent);
        // doc index 5 is the 2nd base of the feature (0-based 1); on the reverse strand it maps to
        // c. position len-1 (8 bases → c.8)
        assert_eq!(m.na_labels(), vec!["c.7G>C".to_string()]);
        assert_eq!(m.short_label(), "c.7G>C");
        assert_eq!(base.len(), 8);
    }

    #[test]
    fn sync_fills_missing_baselines_after_loading_and_undo_restores_clean_labels() {
        let mut d = doc_with_cds();
        // simulate a loaded document whose feature has no baseline yet
        d.features[0].ref_seq = None;
        d.sync_feature_references();
        assert!(d.feature_mutations(&d.features[0]).is_none());
        // undo/redo round trip keeps the labels consistent (snapshots include the baseline)
        d.push_undo();
        d.seq[10] = b'A';
        assert_eq!(d.feature_mutations(&d.features[0]).unwrap().short_label(), "A2D");
        assert!(d.undo());
        assert!(d.feature_mutations(&d.features[0]).is_none(), "undo removes the mutation label");
        assert!(d.redo());
        assert_eq!(d.feature_mutations(&d.features[0]).unwrap().short_label(), "A2D");
    }

    #[test]
    fn a_feature_annotated_after_an_edit_starts_clean() {
        let mut d = doc_with_cds();
        d.seq[10] = b'A';
        assert!(d.feature_mutations(&d.features[0]).is_some());
        // a new feature added on the edited sequence has no mutations
        let f = Feature::new(0, "geneB", "CDS", 6, 45, 1, "#2b8f54");
        let id = d.add_feature(f);
        let nf = d.feature(id).unwrap();
        assert!(d.feature_mutations(nf).is_none());
        assert_eq!(d.mutated_feature_count(), 1);
    }

    #[test]
    fn internal_stop_codon_check_is_table_driven() {
        // (feature DNA in top-strand order, codon_start, reverse, expected (0-based codon, offset))
        let cases: &[(&[u8], usize, bool, Option<(usize, usize)>)] = &[
            // the stop codon as the last complete codon of the frame is the terminal stop
            (b"ATGGCTGCTGAATTTGGCCATTAA", 1, false, None),
            // stop at codon 2 followed by more complete codons: internal
            (b"ATGTAGGCTGCTGAATTTGGCTAA", 1, false, Some((1, 3))),
            // only the first internal stop is reported
            (b"ATGTAGTAGGCTGCTGAATTTTTAA", 1, false, Some((1, 3))),
            // no stop codon at all: nothing to report
            (b"ATGGCTGCTGAATTTGGCCATAAA", 1, false, None),
            // two codons ending in a stop: terminal; no complete codon: no internal stop
            (b"ATGTAA", 1, false, None),
            (b"AT", 1, false, None),
            // a stop at the last complete codon with 1 leftover base is not internal
            (b"ATGGCTTAAA", 1, false, None),
            // codon_start = 2: the frame starts at the second base (c.1 is the A of the ATG)
            (b"CATGGCTGCTGAATTTGGCCATTAA", 2, false, None),
            (b"CATGTAAGCTGCTTAA", 2, false, Some((1, 4))),
            // codon_start = 3: the frame starts at the third base
            (b"CCATGTAGGCTGAATAA", 3, false, Some((1, 5))),
        ];
        for &(dna, cs, reverse, want) in cases {
            assert_eq!(
                cds_internal_stop(dna, cs, reverse),
                want,
                "dna={} codon_start={} reverse={}",
                String::from_utf8_lossy(dna),
                cs,
                reverse
            );
        }
        // reverse strand: the same coding sequence written as its reverse complement
        let coding = b"ATGTAGGCTGCTGAATTTGGCTAA";
        let rev = sequtil::revcomp(coding);
        assert_eq!(cds_internal_stop(&rev, 1, true), Some((1, 3)));
        assert_eq!(cds_internal_stop(&rev, 1, false), None, "the top strand has no in-frame ATG/stop pattern");
        let clean = b"ATGGCTGCTGAATTTGGCCATTAA";
        assert_eq!(cds_internal_stop(&sequtil::revcomp(clean), 1, true), None);
    }

    #[test]
    fn join_frame_check_is_table_driven() {
        // (feature DNA in top-strand order, codon_start, reverse, expected)
        let cases: &[(&[u8], usize, bool, bool)] = &[
            (b"ATGGCTGCTGAATTTGGCCATTAA", 1, false, true),  // 24 bases = 8 codons
            (b"ATGGCTGCTGAATTTGGCCATTAA", 2, false, false), // 23 coding bases from offset 1
            (b"CATGGCTGCTGAATTTGGCCATTAA", 2, false, true), // 25 bases, offset 1 -> 24 coding bases
            (b"ATGGCTGCTGAATTTGGCCATTAAA", 1, false, false), // 25 bases: one extra base
            (b"ATGGCTGCTGAATTT", 1, false, true),           // 15 bases = 5 codons
            (b"AT", 1, false, false),
            (b"AT", 3, false, true),                        // offset 2 -> 0 coding bases
            (b"ATGGCTGCTGAATTTGGCCATTAA", 1, true, true),   // the strand does not change the length
            (b"ATGGCTGCTGAATTTGGCCATTAAA", 1, true, false),
        ];
        for &(dna, cs, reverse, want) in cases {
            assert_eq!(
                cds_join_frame_ok(dna, cs, reverse),
                want,
                "dna={} codon_start={} reverse={}",
                String::from_utf8_lossy(dna),
                cs,
                reverse
            );
        }
    }

    #[test]
    fn cds_warnings_report_internal_stops_and_join_frames() {
        // clean forward CDS (ATG GCT GCT GAA TTT GGC CAT TAA): no warnings
        let clean = b"CCCCCATGGCTGCTGAATTTGGCCATTAACCCCC".to_vec();
        let f = Feature::new(0, "ok", "CDS", 5, 29, 1, "#2b8f54");
        assert_eq!(f.total_len(), 24);
        assert!(cds_warnings(&f, &clean, clean.len()).is_empty());

        // forward CDS with an internal stop: ATG TAG GCT GAA TAA
        let bad = b"CCCCCATGTAGGCTGAATAACCCCC".to_vec();
        let f = Feature::new(0, "bad", "CDS", 5, 20, 1, "#2b8f54");
        let want = vec!["Internal stop codon at codon 2 — the translation stops before the end of the CDS".to_string()];
        assert_eq!(cds_warnings(&f, &bad, bad.len()), want);

        // the same internal stop on the reverse strand
        let coding = b"ATGTAGGCTGAATAA";
        let mut rev = vec![b'G'; 4];
        rev.extend_from_slice(&sequtil::revcomp(coding));
        rev.extend_from_slice(b"TTTT");
        let rf = Feature::new(0, "rev", "CDS", 4, 4 + coding.len(), 2, "#2b8f54");
        assert_eq!(cds_warnings(&rf, &rev, rev.len()), want);

        // a non-CDS feature is never checked
        let misc = Feature::new(0, "m", "misc_feature", 5, 20, 1, "#2b8f54");
        assert!(cds_warnings(&misc, &bad, bad.len()).is_empty());

        // codon_start = 2: c.1 is the A of the ATG, so the stop is still codon 2
        let cs2 = b"CATGTAAGCTGCTTAA".to_vec();
        let mut f2 = Feature::new(0, "cs2", "CDS", 0, 16, 1, "#2b8f54");
        f2.set_qualifier("codon_start", "2");
        assert_eq!(cds_warnings(&f2, &cs2, cs2.len()), want);

        // a clean join(): two segments that concatenate to 24 coding bases with a terminal stop
        let seq = b"ATGGCTGCTGAACCCCTTTGGCCATTAA".to_vec();
        let mut jok = Feature::new(0, "join_ok", "CDS", 0, 12, 1, "#2b8f54");
        jok.segments.push(Segment { name: String::new(), start: 16, end: 28, color: "#2b8f54".to_string(), seg_type: "standard".to_string(), translated: true });
        assert_eq!(jok.total_len(), 24);
        assert!(cds_warnings(&jok, &seq, seq.len()).is_empty());

        // a join() whose total length is not a multiple of 3: 12 + 14 = 26 coding bases
        let seq2 = b"ATGGCTGCTGAACCCCTTTGGCCATTAAGG".to_vec();
        let mut jbad = Feature::new(0, "join_bad", "CDS", 0, 12, 1, "#2b8f54");
        jbad.segments.push(Segment { name: String::new(), start: 16, end: 30, color: "#2b8f54".to_string(), seg_type: "standard".to_string(), translated: true });
        assert_eq!(jbad.total_len(), 26);
        assert_eq!(
            cds_warnings(&jbad, &seq2, seq2.len()),
            vec!["join() reading frame: 26 coding bases after codon_start 1 are not a multiple of 3 (2 extra base(s))".to_string()]
        );
    }

    #[test]
    fn c_labels_are_numbered_from_c1_of_the_codon_start_reading_frame() {
        // codon_start = 2: feature base 2 is the first base of the first complete codon (c.1)
        let mut d = doc_with_cds();
        d.features[0].set_qualifier("codon_start", "2");
        // the translated frame is TGG CTG CTG AAT TTG GCC ATA AAA CGT AGG GGC CCT (12 codons)
        let base = mutations_baseline(&d);
        assert_eq!(&base[..6], b"ATGGCT");
        // base at feature index 1 (doc index 7, the T of the first codon TGG) T -> A: AGG = R
        assert_eq!(d.seq[7], b'T');
        d.seq[7] = b'A';
        let m = d.feature_mutations(&d.features[0]).expect("mutation detected");
        // c.1 is the first base of the translated codon, so the DNA and protein labels agree
        assert_eq!(m.na_labels(), vec!["c.1T>A".to_string()]);
        assert_eq!(m.protein_labels(), vec!["W1R".to_string()]);
        assert_eq!(m.summary(), "p.W1R (c.1T>A)");
        // the base before c.1 (feature base 1) is c.-1; it is outside the reading frame
        let mut d = doc_with_cds();
        d.features[0].set_qualifier("codon_start", "2");
        assert_eq!(d.seq[6], b'A');
        d.seq[6] = b'G';
        let m = d.feature_mutations(&d.features[0]).expect("mutation detected");
        assert_eq!(m.na_labels(), vec!["c.-1A>G".to_string()]);
        assert!(m.aa.is_empty() && m.silent);
        // codon_start = 3: c.1 is feature base 3 (doc index 8)
        let mut d = doc_with_cds();
        d.features[0].set_qualifier("codon_start", "3");
        assert_eq!(d.seq[8], b'G');
        d.seq[8] = b'A';
        let m = d.feature_mutations(&d.features[0]).expect("mutation detected");
        assert_eq!(m.na_labels(), vec!["c.1G>A".to_string()]);
        // GGC -> AGC: glycine 1 becomes serine
        assert_eq!(m.protein_labels(), vec!["G1S".to_string()]);
        // without codon_start the numbering starts at the first base of the feature (c.1 = base 1)
        let mut d = doc_with_cds();
        d.seq[6] = b'G';
        let m = d.feature_mutations(&d.features[0]).expect("mutation detected");
        assert_eq!(m.na_labels(), vec!["c.1A>G".to_string()]);
    }
}
