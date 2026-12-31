//! Position-specific scoring matrices (PSSM) from a multiple sequence alignment.
//!
//! Each column of the alignment gives a log-odds profile: `log2(p / bg)` for every residue of
//! the alphabet, where `p` is the observed residue frequency smoothed with a small pseudocount
//! against the background composition of the alignment, and `bg` is that background. A column's
//! information content is the relative entropy of the smoothed distribution against the
//! background (bits, never negative).

/// The 20 standard amino acids.
pub const AA_ALPHABET: &[u8] = b"ACDEFGHIKLMNPQRSTVWY";
/// DNA alphabet.
pub const DNA_ALPHABET: &[u8] = b"ACGT";

/// Default pseudocount added to every column (in units of background-weighted observations).
pub const DEFAULT_PSEUDOCOUNT: f32 = 0.5;

/// Algebra of a position-specific scoring matrix.
#[derive(Clone, Debug, PartialEq)]
pub struct Pssm {
    /// True for a protein alphabet (20 amino acids), false for DNA (A, C, G, T).
    pub protein: bool,
    /// Alphabet letters, in the order of every score row.
    pub alphabet: Vec<u8>,
    /// Number of alignment columns.
    pub cols: usize,
    /// Log-odds scores in bits: `scores[col][letter]`.
    pub scores: Vec<Vec<f32>>,
    /// Consensus residue per column (the letter with the highest smoothed frequency; `' '` for
    /// a column without residues).
    pub consensus: Vec<u8>,
    /// Information content per column in bits.
    pub info: Vec<f32>,
    /// Non-gap residues counted in each column.
    pub counts: Vec<usize>,
    /// Background frequency of each alphabet letter (from the alignment).
    pub background: Vec<f32>,
    /// Pseudocount used.
    pub pseudocount: f32,
}

fn index_of(alphabet: &[u8], ch: u8) -> Option<usize> {
    let ch = ch.to_ascii_uppercase();
    let ch = if ch == b'U' { b'T' } else { ch };
    alphabet.iter().position(|&a| a == ch)
}

/// Background composition of the alignment over the alphabet: overall letter counts smoothed
/// with `pseudocount` and normalised; uniform when the alignment has no residues.
fn background_of(rows: &[Vec<u8>], alphabet: &[u8], pseudocount: f32) -> Vec<f32> {
    let k = alphabet.len().max(1);
    let mut tot = vec![0.0f32; k];
    let mut sum = 0.0f32;
    for row in rows {
        for &ch in row {
            if let Some(i) = index_of(alphabet, ch) {
                tot[i] += 1.0;
                sum += 1.0;
            }
        }
    }
    let alpha = pseudocount.max(0.0);
    let denom = sum + alpha * k as f32;
    if denom <= 0.0 {
        return vec![1.0 / k as f32; k];
    }
    tot.iter().map(|&t| (t + alpha) / denom).collect()
}

/// Build the PSSM of an alignment (equal-length rows; gap `'-'` and letters outside the
/// alphabet are ignored). `protein` picks the 20-amino-acid alphabet, otherwise A/C/G/T.
pub fn build(rows: &[Vec<u8>], protein: bool, pseudocount: f32) -> Pssm {
    let alphabet: Vec<u8> = if protein { AA_ALPHABET.to_vec() } else { DNA_ALPHABET.to_vec() };
    let k = alphabet.len();
    let cols = rows.iter().map(|r| r.len()).max().unwrap_or(0);
    let alpha = pseudocount.max(0.0);
    let bg = background_of(rows, &alphabet, alpha);
    let mut scores = Vec::with_capacity(cols);
    let mut consensus = Vec::with_capacity(cols);
    let mut info = Vec::with_capacity(cols);
    let mut counts = Vec::with_capacity(cols);
    for c in 0..cols {
        let mut cnt = vec![0.0f32; k];
        let mut n = 0usize;
        for row in rows {
            if let Some(&ch) = row.get(c) {
                if let Some(i) = index_of(&alphabet, ch) {
                    cnt[i] += 1.0;
                    n += 1;
                }
            }
        }
        counts.push(n);
        if n == 0 {
            // an all-gap column carries no information: every score is 0
            scores.push(vec![0.0; k]);
            consensus.push(b' ');
            info.push(0.0);
            continue;
        }
        let denom = n as f32 + alpha;
        let p: Vec<f32> = (0..k).map(|i| (cnt[i] + alpha * bg[i]) / denom).collect();
        let sc: Vec<f32> = (0..k).map(|i| (p[i] / bg[i].max(1e-12)).log2()).collect();
        let bits: f32 = (0..k).map(|i| p[i] * sc[i]).sum();
        let (best, _) = (0..k).map(|i| (i, cnt[i])).max_by(|a, b| a.1.total_cmp(&b.1)).unwrap_or((0, 0.0));
        consensus.push(alphabet[best]);
        info.push(bits.max(0.0));
        scores.push(sc);
    }
    Pssm { protein, alphabet, cols, scores, consensus, info, counts, background: bg, pseudocount: alpha }
}

impl Pssm {
    /// Per-column scores of a sequence aligned to the PSSM (gaps and unknown letters score 0).
    pub fn score(&self, seq: &[u8]) -> Vec<f32> {
        let n = self.cols.min(seq.len());
        (0..n)
            .map(|c| match index_of(&self.alphabet, seq[c]) {
                Some(i) => self.scores[c][i],
                None => 0.0,
            })
            .collect()
    }

    /// Total log-odds score of a sequence in bits.
    pub fn total_score(&self, seq: &[u8]) -> f32 {
        self.score(seq).iter().sum()
    }

    /// Tab-separated matrix: `pos  cons  info  <letter>…` with one row per column.
    pub fn to_tsv(&self) -> String {
        let mut out = String::from("pos\tcons\tinfo");
        for &a in &self.alphabet {
            out.push('\t');
            out.push(a as char);
        }
        out.push('\n');
        for c in 0..self.cols {
            out.push_str(&format!("{}\t{}\t{:.2}", c + 1, self.consensus[c] as char, self.info[c]));
            for v in &self.scores[c] {
                out.push_str(&format!("\t{:.2}", v));
            }
            out.push('\n');
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-4
    }

    #[test]
    fn dna_pssm_matches_a_hand_computed_column() {
        // columns: A/A/A, C/C/G, -/C/C
        let rows: Vec<Vec<u8>> = vec![b"AC-".to_vec(), b"ACC".to_vec(), b"AGC".to_vec()];
        let p = build(&rows, false, 0.5);
        assert_eq!(p.cols, 3);
        assert_eq!(p.alphabet, b"ACGT".to_vec());
        // overall composition: A 3, C 4, G 1, T 0; smoothed background with pseudocount 0.5
        let total = 8.0f32 + 0.5 * 4.0;
        let bg_a = (3.0 + 0.5) / total;
        let bg_c = (4.0 + 0.5) / total;
        let bg_g = (1.0 + 0.5) / total;
        let bg_t = (0.0 + 0.5) / total;
        for (got, want) in p.background.iter().zip([bg_a, bg_c, bg_g, bg_t]) {
            assert!(close(*got, want), "background {:?} vs {}", p.background, want);
        }
        // column 1: three A's
        let p_a = (3.0 + 0.5 * bg_a) / 3.5;
        assert!(close(p.scores[0][0], (p_a / bg_a).log2()), "score of A in column 1: {}", p.scores[0][0]);
        assert_eq!(p.consensus, b"ACC".to_vec());
        assert_eq!(p.counts, vec![3, 3, 2]);
        // an all-gap column scores 0 everywhere
        let g = build(&[b"A-".to_vec(), b"C-".to_vec()], false, 0.5);
        assert_eq!(g.scores[1], vec![0.0; 4]);
        assert_eq!(g.consensus[1], b' ');
        assert_eq!(g.info[1], 0.0);
    }

    #[test]
    fn info_is_relative_entropy_and_scores_add_up() {
        let rows: Vec<Vec<u8>> = vec![b"AC-".to_vec(), b"ACC".to_vec(), b"AGC".to_vec()];
        let p = build(&rows, false, 0.5);
        // info = sum p * log2(p/bg) with the same smoothed p used for the scores
        for c in 0..p.cols {
            let n = p.counts[c] as f32;
            let denom = n + p.pseudocount;
            let mut bits = 0.0f32;
            for (i, &bg) in p.background.iter().enumerate() {
                let cnt = rows.iter().filter(|r| r.get(c).map(|&ch| ch.to_ascii_uppercase() == p.alphabet[i]).unwrap_or(false)).count() as f32;
                let pv = (cnt + p.pseudocount * bg) / denom;
                bits += pv * (pv / bg).log2();
            }
            assert!(close(p.info[c], bits), "column {} info {} vs {}", c, p.info[c], bits);
            assert!(p.info[c] >= 0.0);
        }
        // scoring a sequence sums the per-column scores; gaps score 0
        let s = p.score(b"ACG");
        assert_eq!(s.len(), 3);
        assert!(close(p.total_score(b"ACG"), s.iter().sum::<f32>()));
        let with_gap = p.score(b"AC-");
        assert_eq!(with_gap[2], 0.0);
        assert!(close(p.total_score(b"AC-"), with_gap[0] + with_gap[1]));
        // a conserved column prefers its own residue over the others
        assert!(p.scores[0][0] > p.scores[0][1] && p.scores[0][0] > p.scores[0][2] && p.scores[0][0] > p.scores[0][3]);
    }

    #[test]
    fn protein_alphabet_and_tsv_shape() {
        let rows: Vec<Vec<u8>> = vec![b"MKV".to_vec(), b"MKV".to_vec(), b"MRV".to_vec()];
        let p = build(&rows, true, DEFAULT_PSEUDOCOUNT);
        assert_eq!(p.alphabet.len(), 20);
        assert_eq!(p.cols, 3);
        assert_eq!(p.consensus, b"MKV".to_vec());
        // the TSV has a header and one row per column, all with 3 + 20 fields
        let tsv = p.to_tsv();
        let lines: Vec<&str> = tsv.lines().collect();
        assert_eq!(lines.len(), 4);
        assert!(lines[0].starts_with("pos\tcons\tinfo\tA\tC\tD"));
        for l in &lines {
            assert_eq!(l.split('\t').count(), 23, "fields in {}", l);
        }
        assert!(lines[1].starts_with("1\tM\t"), "{}", lines[1]);
        // scores are log-odds: a fully conserved residue scores positive, an absent one negative
        let m = p.alphabet.iter().position(|&a| a == b'M').unwrap();
        let w = p.alphabet.iter().position(|&a| a == b'W').unwrap();
        assert!(p.scores[0][m] > 0.0 && p.scores[0][w] < 0.0);
        // an empty alignment is valid and has no columns
        let empty = build(&[], true, 0.5);
        assert_eq!(empty.cols, 0);
        assert_eq!(empty.background.len(), 20);
        assert!((empty.background.iter().sum::<f32>() - 1.0).abs() < 1e-4);
    }
}
