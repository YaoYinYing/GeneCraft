//! RNA secondary structure prediction: a Nussinov-style dynamic program that maximises
//! base pairing (GC > AU > GU) with a bonus for stacked pairs, and a minimum hairpin loop
//! of three unpaired bases. DNA input is accepted (T is treated as U).

/// Longest sequence that will be folded (the search is O(n^3)).
pub const MAX_FOLD_LEN: usize = 500;
/// Minimum number of unpaired bases in a hairpin loop.
pub const MIN_HAIRPIN: usize = 3;
/// Extra score for a pair that stacks directly on an enclosing pair.
const STACK_BONUS: i32 = 2;

/// Predicted secondary structure of a sequence.
#[derive(Clone, Debug, PartialEq)]
pub struct FoldResult {
    /// Dot-bracket string: `(` and `)` are paired bases, `.` is unpaired.
    pub dot_bracket: Vec<u8>,
    /// Base pairs `(i, j)` with `i < j` (0-based positions in the folded sequence).
    pub pairs: Vec<(usize, usize)>,
    /// Watson–Crick pairs (AU, UA, GC, CG).
    pub wc_pairs: usize,
    /// Wobble pairs (GU, UG).
    pub wobble_pairs: usize,
    /// Number of bases that were folded.
    pub len: usize,
}

impl FoldResult {
    pub fn dot_bracket_string(&self) -> String {
        String::from_utf8_lossy(&self.dot_bracket).to_string()
    }
    pub fn pair_count(&self) -> usize {
        self.pairs.len()
    }
    /// Percentage of bases that are paired.
    pub fn paired_percent(&self) -> f32 {
        if self.len == 0 {
            0.0
        } else {
            self.pairs.len() as f32 * 200.0 / self.len as f32
        }
    }
}

fn norm(b: u8) -> u8 {
    match b.to_ascii_uppercase() {
        b'T' | b'U' => b'U',
        c => c,
    }
}

/// Pair weight: GC/CG = 3, AU/UA = 2, GU/UG = 1, anything else cannot pair (0).
pub fn pair_weight(a: u8, b: u8) -> i32 {
    match (norm(a), norm(b)) {
        (b'G', b'C') | (b'C', b'G') => 3,
        (b'A', b'U') | (b'U', b'A') => 2,
        (b'G', b'U') | (b'U', b'G') => 1,
        _ => 0,
    }
}

/// Fold the sequence (at most [`MAX_FOLD_LEN`] bases are considered).
pub fn fold(seq: &[u8]) -> FoldResult {
    fold_prefix(seq, MAX_FOLD_LEN)
}

/// Fold the first `max_len` bases of `seq`.
pub fn fold_prefix(seq: &[u8], max_len: usize) -> FoldResult {
    let n = seq.len().min(max_len);
    let s: Vec<u8> = seq[..n].iter().map(|&b| norm(b)).collect();
    let mut score = vec![0i32; n * n];
    let get = |score: &Vec<i32>, i: usize, j: usize| -> i32 {
        if i < j && j < n {
            score[i * n + j]
        } else {
            0
        }
    };
    let min_span = MIN_HAIRPIN + 1; // j - i must be at least this for a hairpin of MIN_HAIRPIN bases
    for span in min_span..n {
        for i in 0..n - span {
            let j = i + span;
            let mut best = get(&score, i + 1, j).max(get(&score, i, j - 1));
            for k in (i + min_span)..=j {
                let w = pair_weight(s[i], s[k]);
                if w == 0 {
                    continue;
                }
                let mut val = w + get(&score, i + 1, k - 1) + get(&score, k + 1, j);
                if k >= i + 2 && pair_weight(s[i + 1], s[k - 1]) > 0 {
                    val += STACK_BONUS;
                }
                if val > best {
                    best = val;
                }
            }
            score[i * n + j] = best;
        }
    }

    // Traceback: recover the pairs behind the optimal score.
    let mut pairs: Vec<(usize, usize)> = Vec::new();
    if n >= min_span + 1 {
        let mut stack: Vec<(usize, usize)> = vec![(0, n - 1)];
        while let Some((i, j)) = stack.pop() {
            if i >= j || j >= n {
                continue;
            }
            let cur = score[i * n + j];
            if cur <= 0 {
                continue;
            }
            if cur == get(&score, i + 1, j) {
                stack.push((i + 1, j));
                continue;
            }
            if cur == get(&score, i, j - 1) {
                stack.push((i, j - 1));
                continue;
            }
            let mut found = false;
            for k in (i + min_span)..=j {
                let w = pair_weight(s[i], s[k]);
                if w == 0 {
                    continue;
                }
                let mut val = w + get(&score, i + 1, k - 1) + get(&score, k + 1, j);
                if k >= i + 2 && pair_weight(s[i + 1], s[k - 1]) > 0 {
                    val += STACK_BONUS;
                }
                if val == cur {
                    pairs.push((i, k));
                    stack.push((k + 1, j));
                    stack.push((i + 1, k - 1));
                    found = true;
                    break;
                }
            }
            if !found {
                // Should not happen, but never loop forever on a score mismatch.
                stack.push((i + 1, j));
            }
        }
    }
    pairs.sort_unstable();

    let mut dot_bracket = vec![b'.'; n];
    let mut wc_pairs = 0usize;
    let mut wobble_pairs = 0usize;
    for &(i, j) in &pairs {
        dot_bracket[i] = b'(';
        dot_bracket[j] = b')';
        if pair_weight(s[i], s[j]) == 1 {
            wobble_pairs += 1;
        } else {
            wc_pairs += 1;
        }
    }
    FoldResult { dot_bracket, pairs, wc_pairs, wobble_pairs, len: n }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folds_a_simple_hairpin() {
        let r = fold(b"GGGGAAAACCCC");
        assert_eq!(r.dot_bracket_string(), "((((....))))");
        assert_eq!(r.pair_count(), 4);
        assert_eq!(r.wc_pairs, 4);
        assert_eq!(r.wobble_pairs, 0);
        assert_eq!(r.len, 12);
        assert!((r.paired_percent() - 66.666).abs() < 0.01);
        // every pair is G-C
        for &(i, j) in &r.pairs {
            assert_eq!((b"GGGGAAAACCCC"[i], b"GGGGAAAACCCC"[j]), (b'G', b'C'));
            assert!(j - i >= MIN_HAIRPIN + 1);
        }
    }

    #[test]
    fn respects_the_minimum_hairpin_loop() {
        // only two bases between the G and C: cannot form a hairpin
        assert_eq!(fold(b"GCCC").dot_bracket_string(), "....");
        assert_eq!(fold(b"GCCC").pair_count(), 0);
        // exactly three unpaired bases in the loop is allowed
        let r = fold(b"GCAAAGC");
        assert_eq!(r.dot_bracket_string(), "((...))");
        assert_eq!(r.pair_count(), 2);
    }

    #[test]
    fn treats_t_as_u_and_handles_rna_and_edge_cases() {
        assert_eq!(fold(b"GGGGTTTTCCCC").dot_bracket_string(), fold(b"GGGGUUUUCCCC").dot_bracket_string());
        let rna = fold(b"GGGAAAUUCCC"); // U pairs with A
        assert!(rna.dot_bracket_string().contains('('));
        assert_eq!(rna.dot_bracket_string(), fold(b"GGGAAATTCCC").dot_bracket_string());
        let empty = fold(b"");
        assert_eq!(empty.len, 0);
        assert_eq!(empty.pair_count(), 0);
        assert_eq!(empty.paired_percent(), 0.0);
        let short = fold(b"GCU");
        assert_eq!(short.dot_bracket_string(), "...");
        // paired count of a balanced structure equals 2 * pairs
        for (seq, db) in [(&b"GGGGAAAACCCC"[..], "((((....))))"), (&b"GCAAAGC"[..], "((...))")] {
            let r = fold(seq);
            assert_eq!(r.dot_bracket_string(), db);
            assert_eq!(r.dot_bracket.iter().filter(|&&c| c == b'(').count(), r.pair_count());
            assert_eq!(r.dot_bracket.iter().filter(|&&c| c == b')').count(), r.pair_count());
        }
    }

    #[test]
    fn prefers_a_stem_over_a_single_loose_pair_and_caps_the_length() {
        // stacking makes the two-pair stem win over one outer pair with an unpaired interior
        let r = fold(b"GGGGAAAACCCCAAAAGGGGAAAACCCC");
        assert!(r.pair_count() >= 4);
        let capped = fold_prefix(b"GGGGAAAACCCCGGGGAAAACCCC", 12);
        assert_eq!(capped.len, 12);
        assert_eq!(capped.dot_bracket_string(), "((((....))))");
    }
}
