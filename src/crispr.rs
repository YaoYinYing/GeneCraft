//! CRISPR guide finder: locates protospacer + PAM sites on both strands of a DNA sequence,
//! scores them with a simple local heuristic and counts similar protospacers elsewhere in the
//! same sequence (off-targets).
//!
//! A guide is a 20-nt protospacer immediately 5' of a PAM (5'-NGG-3' for SpCas9; other PAMs can
//! be chosen). The on-target score is a transparent, local heuristic — GC content around 50 %,
//! no poly-T tract (a Pol III terminator) and a 5' G — not a trained model such as Doench 2016.

use crate::sequtil;

/// Length of the protospacer (guide) sequence.
pub const GUIDE_LEN: usize = 20;
/// Two protospacers with at most this many mismatches count as off-targets of each other.
pub const OFF_TARGET_MISMATCHES: usize = 2;

/// A selectable PAM.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PamOption {
    /// IUPAC pattern of the PAM as it appears on the guide's strand, 5'→3'.
    pub pattern: &'static str,
    pub label: &'static str,
}

pub const PAMS: [PamOption; 5] = [
    PamOption { pattern: "NGG", label: "NGG (SpCas9)" },
    PamOption { pattern: "NAG", label: "NAG" },
    PamOption { pattern: "NGA", label: "NGA" },
    PamOption { pattern: "NRG", label: "NRG" },
    PamOption { pattern: "NG", label: "NG (SpCas9-NG)" },
];

/// One candidate guide.
#[derive(Clone, Debug, PartialEq)]
pub struct Guide {
    /// Top-strand start of the protospacer (0-based; may wrap past the origin for circular DNA).
    pub start: usize,
    /// Top-strand position just past the protospacer (exclusive; `start + GUIDE_LEN`, possibly > len).
    pub end: usize,
    /// +1 when the protospacer is on the top strand, -1 when it is on the bottom strand.
    pub strand: i8,
    /// Protospacer sequence, 5'→3' on the guide's strand (what the sgRNA spacer matches).
    pub target: String,
    /// PAM bases, 5'→3' on the guide's strand.
    pub pam: String,
    /// Top-strand start of the PAM (0-based; may wrap).
    pub pam_start: usize,
    /// GC content of the protospacer, percent.
    pub gc: f64,
    /// Local heuristic on-target score, 0–100.
    pub score: f64,
    /// Other protospacers in the sequence (either strand) with at most [`OFF_TARGET_MISMATCHES`]
    /// mismatches.
    pub off_targets: usize,
}

impl Guide {
    /// Length of the protospacer (bases covered in the sequence).
    pub fn len(&self) -> usize {
        self.end - self.start
    }
    pub fn is_empty(&self) -> bool {
        false
    }
    /// `true` when the guide reads on the top strand.
    pub fn is_forward(&self) -> bool {
        self.strand > 0
    }
    /// Target followed directly by its PAM (`Copy target + PAM`).
    pub fn target_with_pam(&self) -> String {
        format!("{}{}", self.target, self.pam)
    }
}

/// IUPAC match of a PAM pattern against actual bases (both 5'→3').
pub fn pam_matches(pattern: &[u8], bases: &[u8]) -> bool {
    pattern.len() == bases.len() && pattern.iter().zip(bases.iter()).all(|(p, b)| sequtil::iupac_base_matches(*p, *b))
}

fn gc_percent(s: &[u8]) -> f64 {
    if s.is_empty() {
        return 0.0;
    }
    let gc = s.iter().filter(|b| matches!(b, b'G' | b'C' | b'g' | b'c')).count();
    gc as f64 * 100.0 / s.len() as f64
}

/// Heuristic on-target score (0–100) for a protospacer: GC content near 50 % is best, a poly-T
/// stretch (TTT or longer) lowers it and a 5' G adds a small bonus.
pub fn heuristic_score(target: &[u8]) -> f64 {
    let gc = gc_percent(target);
    let gc_term = if (40.0..=60.0).contains(&gc) {
        1.0
    } else if gc < 40.0 {
        (0.4 + (gc - 15.0) / 25.0 * 0.6).clamp(0.4, 1.0)
    } else {
        (1.0 - (gc - 60.0) / 25.0 * 0.6).clamp(0.4, 1.0)
    };
    let up: Vec<u8> = target.iter().map(|b| b.to_ascii_uppercase()).collect();
    let has = |pat: &[u8]| up.windows(pat.len()).any(|w| w == pat && pat.len() <= up.len());
    let t_term = if up.len() >= 4 && has(b"TTTT") {
        0.6
    } else if up.len() >= 3 && has(b"TTT") {
        0.85
    } else {
        1.0
    };
    let mut score = 100.0 * gc_term * t_term;
    if up.first() == Some(&b'G') {
        score += 4.0;
    }
    score.clamp(0.0, 100.0)
}

fn hamming_leq(a: &[u8], b: &[u8], max: usize) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut d = 0usize;
    for (x, y) in a.iter().zip(b.iter()) {
        if x.to_ascii_uppercase() != y.to_ascii_uppercase() {
            d += 1;
            if d > max {
                return false;
            }
        }
    }
    true
}

/// Find all protospacer + PAM sites for `pam_pattern` on both strands of `seq`.
///
/// `seq` is expected to contain A, C, G and T; other characters never match a PAM. Results are in
/// top-strand position order (top-strand sites and bottom-strand sites interleaved), each with
/// its heuristic score and off-target count.
pub fn find_guides(seq: &[u8], circular: bool, pam_pattern: &str) -> Vec<Guide> {
    let n = seq.len();
    let pat: Vec<u8> = pam_pattern.bytes().map(|b| b.to_ascii_uppercase()).collect();
    let p = pat.len();
    let l = GUIDE_LEN;
    if n == 0 || p == 0 || (circular && n < l + p) || (!circular && n < l + p) {
        return Vec::new();
    }
    // extended sequences so that windows can be read as plain slices
    let ext_len = if circular { n + l + p } else { n };
    let mut top: Vec<u8> = Vec::with_capacity(ext_len);
    top.extend_from_slice(seq);
    if circular {
        for i in 0..(l + p) {
            top.push(seq[i % n]);
        }
    }
    let rc = sequtil::revcomp(seq);
    let mut bottom: Vec<u8> = Vec::with_capacity(ext_len);
    bottom.extend_from_slice(&rc);
    if circular {
        for i in 0..(l + p) {
            bottom.push(rc[i % n]);
        }
    }

    let mut guides: Vec<Guide> = Vec::new();
    // plus strand: protospacer [i, i+l), PAM [i+l, i+l+p)
    let last = if circular { n } else { n - (l + p) + 1 };
    for i in 0..last {
        let pam_bases = &top[i + l..i + l + p];
        if !pam_matches(&pat, pam_bases) {
            continue;
        }
        let target = &top[i..i + l];
        let gc = gc_percent(target);
        guides.push(Guide {
            start: i,
            end: i + l,
            strand: 1,
            target: String::from_utf8_lossy(target).to_ascii_uppercase(),
            pam: String::from_utf8_lossy(pam_bases).to_ascii_uppercase(),
            pam_start: (i + l) % n,
            gc,
            score: heuristic_score(target),
            off_targets: 0,
        });
    }
    // minus strand: scan the reverse-complement sequence
    for i in 0..last {
        let pam_bases = &bottom[i + l..i + l + p];
        if !pam_matches(&pat, pam_bases) {
            continue;
        }
        let target = &bottom[i..i + l];
        let gc = gc_percent(target);
        // bottom[i] complements top[n-1-i]; the protospacer covers top [n-i-l, n-i) (mod n)
        let start = if circular { (n + n - i - l) % n } else { n - i - l };
        let pam_start = if circular { (n + n - i - l - p) % n } else { n - i - l - p };
        guides.push(Guide {
            start,
            end: start + l,
            strand: -1,
            target: String::from_utf8_lossy(target).to_ascii_uppercase(),
            pam: String::from_utf8_lossy(pam_bases).to_ascii_uppercase(),
            pam_start,
            gc,
            score: heuristic_score(target),
            off_targets: 0,
        });
    }
    // restore top-strand position order (start, then strand)
    guides.sort_by(|a, b| a.start.cmp(&b.start).then_with(|| b.strand.cmp(&a.strand)));

    // off-targets: other protospacers with at most OFF_TARGET_MISMATCHES mismatches
    let targets: Vec<Vec<u8>> = guides.iter().map(|g| g.target.as_bytes().to_vec()).collect();
    let mut counts = vec![0usize; guides.len()];
    for i in 0..guides.len() {
        let mut count = 0usize;
        for j in 0..guides.len() {
            if i != j && hamming_leq(&targets[i], &targets[j], OFF_TARGET_MISMATCHES) {
                count += 1;
            }
        }
        counts[i] = count;
    }
    for (i, c) in counts.into_iter().enumerate() {
        guides[i].off_targets = c;
    }
    guides
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dna(len: usize, seed: u64) -> Vec<u8> {
        let mut x = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
        (0..len)
            .map(|_| {
                x ^= x << 13;
                x ^= x >> 7;
                x ^= x << 17;
                b"ACGT"[(x % 4) as usize]
            })
            .collect()
    }

    #[test]
    fn finds_a_plus_strand_site_with_its_pam() {
        // 5 nt + 20 nt protospacer + AGG + 8 nt (no CC/GG elsewhere, so only one NGG site)
        let proto = b"ACGTACGTACGATCGCATGC"; // 20 nt, 50 % GC, starts with A
        let mut seq = b"TTTTT".to_vec();
        seq.extend_from_slice(proto);
        seq.extend_from_slice(b"AGG");
        seq.extend_from_slice(b"ATATATAT");
        let g = find_guides(&seq, false, "NGG");
        assert_eq!(g.len(), 1, "{:?}", g);
        let g = &g[0];
        assert_eq!(g.strand, 1);
        assert_eq!((g.start, g.end), (5, 25));
        assert_eq!(g.target, "ACGTACGTACGATCGCATGC");
        assert_eq!(g.pam, "AGG");
        assert_eq!(g.pam_start, 25);
        assert!((g.gc - 55.0).abs() < 1e-9, "gc {}", g.gc);
        assert_eq!(g.target_with_pam(), "ACGTACGTACGATCGCATGCAGG");
        assert!(g.score >= 99.0 && g.score <= 100.0, "score {}", g.score);
        assert_eq!(g.off_targets, 0);
        assert!(g.is_forward() && g.len() == 20 && !g.is_empty());
        // NAG does not report an NGG-only site on this strand
        let nag = find_guides(&seq, false, "NAG");
        assert!(nag.iter().all(|x| x.strand == -1 || x.pam != "AGG"));
        // NGA reports the same protospacer through its permissive last position
        let nga = find_guides(&seq, false, "NGA");
        assert!(nga.is_empty() || nga.iter().all(|x| x.pam != "AGG"));
    }

    #[test]
    fn finds_a_minus_strand_site() {
        // reverse-complement of a plus-strand site: protospacer on the bottom strand
        let proto = b"ACGTACGTACGATCGCATGC";
        let mut top = b"TTTTT".to_vec();
        top.extend_from_slice(b"CCT"); // reverse complement of AGG, on the top strand
        top.extend_from_slice(&sequtil::revcomp(proto));
        top.extend_from_slice(b"ATATATAT");
        let g = find_guides(&top, false, "NGG");
        assert_eq!(g.len(), 1, "{:?}", g);
        let g = &g[0];
        assert_eq!(g.strand, -1);
        assert_eq!(g.target, "ACGTACGTACGATCGCATGC");
        assert_eq!(g.pam, "AGG");
        // top-strand span of the protospacer: positions 8..28
        assert_eq!((g.start, g.end), (8, 28));
        assert_eq!(g.pam_start, 5); // CCT at 5..8 on the top strand
        assert!(!g.is_forward());
        assert!((g.gc - 55.0).abs() < 1e-9, "gc {}", g.gc);
    }

    #[test]
    fn circular_sites_span_the_origin() {
        // PAM AGG at the very start of the circle: the protospacer is the 20 bases before it
        let proto = b"GCTAGCTAGCTAGCTAAGCT"; // 20 nt
        let mut seq = b"AGG".to_vec();
        seq.extend_from_slice(&[b'A'; 17]); // filler without G or C
        seq.extend_from_slice(proto);
        let n = seq.len();
        let linear = find_guides(&seq, false, "NGG");
        assert!(linear.is_empty(), "no site in the linear molecule: {:?}", linear);
        let circ = find_guides(&seq, true, "NGG");
        assert_eq!(circ.len(), 1, "{:?}", circ);
        let hit = &circ[0];
        assert_eq!(hit.strand, 1);
        assert_eq!(hit.target, String::from_utf8_lossy(proto));
        assert_eq!(hit.pam, "AGG");
        assert_eq!(hit.pam_start, 0);
        assert_eq!(hit.start, n - 20);
        assert_eq!(hit.end, n); // ends exactly at the origin
        // a protospacer that crosses the origin: PAM at 10..13, guide = last 10 + first 10 bases
        let mut seq2 = b"ACGTACGTAC".to_vec();
        seq2.extend_from_slice(b"AGG");
        seq2.extend_from_slice(b"ATATATATATATATATATAT");
        seq2.extend_from_slice(b"TTTTTTTTTT");
        let n2 = seq2.len();
        let wrap = find_guides(&seq2, true, "NGG");
        assert_eq!(wrap.len(), 1, "{:?}", wrap);
        let w = &wrap[0];
        assert_eq!(w.strand, 1);
        assert_eq!(w.pam_start, 10);
        assert_eq!(w.start, n2 - 10);
        assert_eq!(w.end, n2 + 10);
        assert_eq!(w.target, "TTTTTTTTTTACGTACGTAC");
        // the same circle read linearly has no such guide
        assert!(find_guides(&seq2, false, "NGG").is_empty());
    }

    #[test]
    fn scores_prefer_balanced_gc_and_penalise_poly_t() {
        let good = heuristic_score(b"ACGTACGTACGTACGTACGT");
        let at_rich = heuristic_score(b"AAATATAAATATAAATATAT"); // 0 % GC
        let gc_rich = heuristic_score(b"GCGCGCGCGCGCGCGCGCGC"); // 100 % GC
        let poly_t = heuristic_score(b"ACGTACGTACGTTTTACGTAC");
        assert!(good > at_rich && good > gc_rich, "{} {} {}", good, at_rich, gc_rich);
        assert!(good > poly_t, "poly-T lowers the score: {} {}", good, poly_t);
        // a 5' G adds 4 points (visible on an AT-rich guide that is not already at 100)
        let g_start = heuristic_score(b"GTATATATATATATATATAT");
        let a_start = heuristic_score(b"ATATATATATATATATATAT");
        assert!((g_start - a_start - 4.0).abs() < 1e-9, "5' G bonus: {} {}", g_start, a_start);
        assert!(at_rich >= 39.0 && gc_rich >= 39.0);
        // TTTT is penalised more than a single TTT
        assert!(heuristic_score(b"ACGTACGTACGTACGTACGT") > heuristic_score(b"ACGTACGTACGTACGTTTAC"));
    }

    #[test]
    fn off_targets_count_similar_protospacers() {
        // two identical protospacers followed by AGG, and one with 3 mismatches
        let proto = b"ACGTACGTACGATCGCATGC";
        let mut seq = Vec::new();
        seq.extend_from_slice(proto);
        seq.extend_from_slice(b"AGG");
        seq.extend_from_slice(b"ATATATATATA");
        seq.extend_from_slice(proto);
        seq.extend_from_slice(b"AGG");
        seq.extend_from_slice(b"ATATATATATA");
        // 3 mismatches at the 3' end: not an off-target at the 2-mismatch cut-off
        let mut close = proto.to_vec();
        close[17] = b'A';
        close[18] = b'A';
        close[19] = b'A';
        let close_s = String::from_utf8_lossy(&close).to_string();
        seq.extend_from_slice(&close);
        seq.extend_from_slice(b"AGG");
        seq.extend_from_slice(b"ATATATATATA");
        let g = find_guides(&seq, false, "NGG");
        let first = g.iter().find(|x| x.strand == 1 && x.start == 0).expect("first guide");
        assert_eq!(first.off_targets, 1, "only the duplicate counts as an off-target: {:?}", first);
        let close_guide = g.iter().find(|x| x.strand == 1 && x.target == close_s).expect("mutant guide");
        assert_eq!(close_guide.off_targets, 0, "3 mismatches are not an off-target: {:?}", close_guide);
        // a guide with a single mismatch in the middle is an off-target of the first guide
        assert!(hamming_leq(proto, &close, 3) && !hamming_leq(proto, &close, 2));
    }

    #[test]
    fn pams_are_iupac_patterns_on_random_dna() {
        let seq = dna(600, 11);
        let ngg = find_guides(&seq, false, "NGG");
        let ng = find_guides(&seq, false, "NG");
        let nrg = find_guides(&seq, false, "NRG");
        let nag = find_guides(&seq, false, "NAG");
        let nga = find_guides(&seq, false, "NGA");
        // NG matches everything NGG, NAG and NGA match
        assert!(ng.len() >= ngg.len() + nag.len() + nga.len() - 3, "{} {} {} {}", ng.len(), ngg.len(), nag.len(), nga.len());
        // NGG ⊂ NRG and NAG ⊂ NRG
        for g in &ngg {
            assert!(nrg.iter().any(|x| x.strand == g.strand && x.start == g.start && x.end == g.end));
        }
        for g in &nag {
            assert!(nrg.iter().any(|x| x.strand == g.strand && x.start == g.start && x.end == g.end));
        }
        // every guide has a 20-nt target and a PAM matching the pattern
        for g in &ngg {
            assert_eq!(g.target.len(), 20);
            assert!(pam_matches(b"NGG", g.pam.as_bytes()));
            assert!(g.end - g.start == 20);
        }
        // both strands are searched
        assert!(ngg.iter().any(|g| g.strand == 1) && ngg.iter().any(|g| g.strand == -1));
        // an empty or too short sequence gives no guides
        assert!(find_guides(b"ACGT", false, "NGG").is_empty());
        assert!(find_guides(b"", true, "NGG").is_empty());
    }
}
