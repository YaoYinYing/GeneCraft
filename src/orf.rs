//! Open reading frame (ORF) finder: scans the six reading frames of a DNA sequence for
//! start-to-stop open reading frames.

use crate::sequtil;

/// One open reading frame found on either strand.
#[derive(Clone, Debug, PartialEq)]
pub struct Orf {
    /// 0-based start in top-strand coordinates (always `start < end`).
    pub start: usize,
    /// 0-based exclusive end in top-strand coordinates (includes the stop codon when present).
    pub end: usize,
    /// `+1` on the top strand, `-1` on the bottom (reverse-complement) strand.
    pub strand: i8,
    /// Reading-frame offset (0, 1 or 2) within the strand's 5' -> 3' sequence.
    pub frame: usize,
    /// First codon (e.g. `ATG`) in the ORF's 5' -> 3' orientation.
    pub start_codon: [u8; 3],
    /// Stop codon in the ORF's orientation when `has_stop` is true.
    pub stop_codon: [u8; 3],
    /// Translated protein: starts with `M`, never contains a stop.
    pub protein: Vec<u8>,
    /// False when the ORF runs into the end of the sequence without a stop codon.
    pub has_stop: bool,
}

impl Orf {
    /// Length of the ORF in nucleotides (including the stop codon when present).
    pub fn len_nt(&self) -> usize {
        self.end - self.start
    }
    /// Length of the translated protein in amino acids.
    pub fn len_aa(&self) -> usize {
        self.protein.len()
    }
    pub fn is_forward(&self) -> bool {
        self.strand > 0
    }
    /// `124-1261` style label (1-based inclusive top-strand coordinates).
    pub fn range_label(&self) -> String {
        format!("{}–{}", self.start + 1, self.end)
    }
    /// Protein as a string.
    pub fn protein_string(&self) -> String {
        String::from_utf8_lossy(&self.protein).to_string()
    }
}

/// Options for [`find_orfs`].
#[derive(Clone, Debug, PartialEq)]
pub struct OrfOptions {
    /// Minimum protein length in amino acids (stop codon not counted).
    pub min_aa: usize,
    /// Only report ORFs that begin with a start codon (ATG follows ATG -> ATG).
    pub require_start: bool,
    /// Also scan the reverse-complement strand.
    pub include_reverse: bool,
}

impl Default for OrfOptions {
    fn default() -> Self {
        OrfOptions { min_aa: 50, require_start: true, include_reverse: true }
    }
}

const STOP_CODONS: [&[u8; 3]; 3] = [b"TAA", b"TAG", b"TGA"];

fn is_stop(c: &[u8]) -> bool {
    STOP_CODONS.iter().any(|s| s.as_slice() == c)
}

fn codon_at(seq: &[u8], i: usize) -> [u8; 3] {
    [seq[i].to_ascii_uppercase(), seq[i + 1].to_ascii_uppercase(), seq[i + 2].to_ascii_uppercase()]
}

/// Find ORFs in `seq` (DNA; U is treated as T). Results are ordered by top-strand position
/// (`start`, then forward strand before reverse).
pub fn find_orfs(seq: &[u8], opts: &OrfOptions) -> Vec<Orf> {
    let len = seq.len();
    let mut out: Vec<Orf> = Vec::new();
    if len < 3 {
        return out;
    }
    let top: Vec<u8> = seq.iter().map(|b| match b.to_ascii_uppercase() {
        b'U' => b'T',
        other => other,
    }).collect();
    let rc = sequtil::revcomp(&top);

    for &(strand, oriented) in &[(1i8, &top), (-1i8, &rc)] {
        if strand < 0 && !opts.include_reverse {
            continue;
        }
        for frame in 0..3 {
            if frame + 3 > len {
                break;
            }
            // collect codon starts within this frame
            let mut orf_start: Option<usize> = if opts.require_start { None } else { Some(frame) };
            let mut i = frame;
            while i + 3 <= len {
                let c = codon_at(oriented, i);
                if opts.require_start {
                    if orf_start.is_none() {
                        if &c == b"ATG" {
                            orf_start = Some(i);
                        }
                    } else if is_stop(&c) {
                        let a = orf_start.unwrap();
                        push_orf(&mut out, &oriented, a, i + 3, &c, strand, frame, len, true, opts.min_aa);
                        orf_start = None;
                    }
                } else if is_stop(&c) {
                    let a = orf_start.unwrap_or(frame);
                    push_orf(&mut out, &oriented, a, i + 3, &c, strand, frame, len, true, opts.min_aa);
                    orf_start = Some(i + 3);
                }
                i += 3;
            }
            // ORF reaching the end of the sequence without a stop codon
            if let Some(a) = orf_start {
                if i > a {
                    push_orf(&mut out, &oriented, a, i, &[0; 3], strand, frame, len, false, opts.min_aa);
                }
            }
        }
    }
    out.sort_by(|a, b| a.start.cmp(&b.start).then(b.strand.cmp(&a.strand)).then(a.end.cmp(&b.end)));
    out
}

#[allow(clippy::too_many_arguments)]
fn push_orf(
    out: &mut Vec<Orf>,
    oriented: &[u8],
    a: usize,
    b: usize,
    stop: &[u8; 3],
    strand: i8,
    frame: usize,
    len: usize,
    has_stop: bool,
    min_aa: usize,
) {
    // translate from `a` up to the stop codon (exclusive)
    let coding_end = if has_stop { b - 3 } else { b };
    let mut protein = Vec::with_capacity((coding_end - a) / 3);
    let mut j = a;
    while j + 3 <= coding_end {
        let c = codon_at(oriented, j);
        let aa = sequtil::codon_aa(c);
        if aa == '*' || aa == 'X' {
            // internal stop or ambiguous codon: stop translating here
            if aa == '*' {
                break;
            }
            protein.push(b'X');
        } else {
            protein.push(aa as u8);
        }
        j += 3;
    }
    if protein.len() < min_aa {
        return;
    }
    // translate the oriented interval [a, b) back to top-strand coordinates
    let (start, end) = if strand > 0 { (a, b) } else { (len - b, len - a) };
    out.push(Orf {
        start,
        end,
        strand,
        frame,
        start_codon: codon_at(oriented, a),
        stop_codon: *stop,
        protein,
        has_stop,
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_a_forward_orf() {
        // CC ATG AAA TTT GGG CCC TAG CC  -> M K F G P
        let seq = b"CCATGAAATTTGGGCCCTAGCC";
        let orfs = find_orfs(seq, &OrfOptions { min_aa: 3, require_start: true, include_reverse: false });
        assert_eq!(orfs.len(), 1);
        let o = &orfs[0];
        assert_eq!(o.strand, 1);
        assert_eq!(o.frame, 2);
        assert_eq!(o.start, 2);
        assert_eq!(o.end, 20, "range includes the TAG stop codon");
        assert_eq!(o.start_codon, *b"ATG");
        assert_eq!(o.stop_codon, *b"TAG");
        assert_eq!(o.protein_string(), "MKFGP");
        assert_eq!(o.len_aa(), 5);
        assert_eq!(o.len_nt(), 18);
        assert!(o.has_stop);
        assert_eq!(o.range_label(), "3–20");
    }

    #[test]
    fn finds_a_reverse_strand_orf() {
        // the reverse complement of a forward ORF must be found on the bottom strand
        let coding = b"ATGAAATTTGGGCCCTAA";
        let seq = sequtil::revcomp(coding);
        let orfs = find_orfs(&seq, &OrfOptions { min_aa: 3, require_start: true, include_reverse: true });
        assert_eq!(orfs.len(), 1);
        let o = &orfs[0];
        assert_eq!(o.strand, -1);
        assert!(!o.is_forward());
        assert_eq!(o.start, 0);
        assert_eq!(o.end, seq.len());
        assert_eq!(o.protein_string(), "MKFGP");
        assert_eq!(o.stop_codon, *b"TAA");
        // forward-only search finds nothing
        let fwd = find_orfs(&seq, &OrfOptions { min_aa: 3, require_start: true, include_reverse: false });
        assert!(fwd.is_empty());
    }

    #[test]
    fn respects_the_minimum_length_and_sequence_end() {
        // ATG AAA TTT TAA  (3 aa, stopped) followed by an ORF that runs off the end: ATG CCC GGG AAA
        let seq = b"ATGAAATTTTAAATGCCCGGGAAA".to_vec();
        let none = find_orfs(&seq, &OrfOptions { min_aa: 10, require_start: true, include_reverse: true });
        assert!(none.is_empty(), "nothing is long enough");
        let all = find_orfs(&seq, &OrfOptions { min_aa: 3, require_start: true, include_reverse: true });
        assert_eq!(all.len(), 2, "{:?}", all);
        assert_eq!(all[0].strand, 1);
        assert!(all[0].has_stop);
        assert_eq!(all[0].protein_string(), "MKF");
        assert_eq!((all[0].start, all[0].end), (0, 12));
        // the second ORF has no stop codon before the end of the sequence
        let tail = &all[1];
        assert!(!tail.has_stop);
        assert_eq!(tail.strand, 1);
        assert_eq!((tail.start, tail.end), (12, seq.len()));
        assert_eq!(tail.protein_string(), "MPGK");
    }

    #[test]
    fn without_start_requirement_every_open_frame_is_reported() {
        // frame 0: GCT ATG AAA TTT GGG TAG -> starts at the first codon, not at ATG
        let seq = b"GCTATGAAATTTGGGTAG";
        let orfs = find_orfs(seq, &OrfOptions { min_aa: 3, require_start: false, include_reverse: false });
        let frame0: Vec<&Orf> = orfs.iter().filter(|o| o.frame == 0).collect();
        assert_eq!(frame0.len(), 1, "{:?}", orfs);
        let o = frame0[0];
        assert_eq!(o.start, 0);
        assert_eq!(o.end, 18);
        assert_eq!(o.protein_string(), "AMKFG");
        assert_eq!(o.start_codon, *b"GCT");
        // the start-codon search starts at the ATG instead
        let started = find_orfs(seq, &OrfOptions { min_aa: 3, require_start: true, include_reverse: false });
        assert_eq!(started.len(), 1);
        assert_eq!(started[0].start, 3);
        assert_eq!(started[0].protein_string(), "MKFG");
    }

    #[test]
    fn handles_rna_and_short_sequences() {
        assert!(find_orfs(b"AT", &OrfOptions::default()).is_empty());
        assert!(find_orfs(b"", &OrfOptions::default()).is_empty());
        // U is read as T: AUG AAA UUU GGG CCC UAG
        let orfs = find_orfs(b"AUGAUAUUUGGGCCCUAG", &OrfOptions { min_aa: 3, require_start: true, include_reverse: false });
        assert!(orfs.iter().any(|o| o.protein_string() == "MIFGP"));
    }
}
