//! Primer analysis: dimer and hairpin prediction and binding specificity.
//!
//! Everything here is a local, transparent estimate over the primer sequences themselves:
//!
//! * a **duplex** is scored with the same SantaLucia 1998 unified nearest-neighbour terms as
//!   `sequtil::tm_nn`, summed over a contiguous stretch of Watson-Crick base pairs (no internal
//!   loops or bulges) and reported as ΔG at 37 °C ([`sequtil::duplex_dg37`]); only stretches of at
//!   least [`MIN_DUPLEX`] base pairs are reported;
//! * a **dimer** pairs a primer with the reverse complement of itself (self-dimer) or of the
//!   other primer (cross-dimer) at every offset and keeps the most stable stretch. The bases at
//!   each 3' end that pair contiguously with the other primer are counted separately, because
//!   only a 3' end paired over at least [`EXTENDABLE_MIN`] bases counts as extendable;
//! * a **hairpin** is an inverted repeat with a stem of at least [`MIN_DUPLEX`] base pairs and a
//!   loop of at least [`MIN_LOOP`] bases; its energy is the stem ΔG plus a loop penalty that
//!   grows slowly with the loop length;
//! * **specificity** scans the template on both strands with the primer's 3'-terminal probe (the
//!   last [`PROBE_LEN`] bases) and splits the hits into exact sites, 3'-anchored near matches
//!   (potential off-targets: at most [`MAX_OFF_TARGET_MISMATCHES`] mismatches with the last
//!   [`THREE_PRIME_ANCHOR`] bases exact) and matches whose mismatch falls inside that 3' anchor —
//!   the latter is where a mutagenesis primer whose mutation sits at its 3' terminus maps.

use crate::sequtil;

/// Fewest contiguous base pairs that make a duplex, a dimer stretch or a hairpin stem.
pub const MIN_DUPLEX: usize = 4;
/// Fewest contiguous paired bases at a 3' end that count as an extendable dimer: four bases are
/// too few to stay paired at PCR annealing temperatures.
pub const EXTENDABLE_MIN: usize = 5;
/// Fewest unpaired bases in a hairpin loop.
pub const MIN_LOOP: usize = 3;
/// Length of the 3'-terminal probe used for the specificity scan.
pub const PROBE_LEN: usize = 20;
/// Number of 3'-terminal bases that must match exactly for a near match to be extendable.
pub const THREE_PRIME_ANCHOR: usize = 5;
/// Most mismatches a 3'-anchored near match (potential off-target) may carry.
pub const MAX_OFF_TARGET_MISMATCHES: usize = 3;

fn clean(seq: &str) -> Vec<u8> {
    seq.bytes().map(|b| b.to_ascii_uppercase()).filter(|b| matches!(b, b'A' | b'C' | b'G' | b'T')).collect()
}

// ---------------------------------------------------------------------------
// Dimers
// ---------------------------------------------------------------------------

/// One contiguous stretch of Watson-Crick base pairs between two primers.
#[derive(Clone, Debug, PartialEq)]
pub struct Dimer {
    /// Estimated ΔG at 37 °C of the paired stretch (kcal/mol; negative is favourable).
    pub dg: f64,
    /// Number of contiguous base pairs.
    pub pairs: usize,
    /// 0-based start of the paired stretch in the first primer (5'→3').
    pub a_start: usize,
    /// 0-based start of the paired stretch in the second primer (5'→3').
    pub b_start: usize,
    /// The paired stretch of the first primer, 5'→3'.
    pub a_seq: String,
    /// The paired stretch of the second primer, 5'→3'.
    pub b_seq: String,
}

/// Result of a self-dimer or cross-dimer check.
#[derive(Clone, Debug, PartialEq)]
pub struct DimerReport {
    /// Most stable contiguous duplex, if there is one of at least [`MIN_DUPLEX`] base pairs.
    pub duplex: Option<Dimer>,
    /// Consecutive bases at the 3' end of the first primer that pair with the second primer.
    pub three_prime_a: usize,
    /// Consecutive bases at the 3' end of the second primer that pair with the first primer.
    pub three_prime_b: usize,
}

impl DimerReport {
    /// True when a 3' end is paired over at least [`EXTENDABLE_MIN`] bases: the polymerase can extend it.
    pub fn extendable(&self) -> bool {
        self.three_prime_a >= EXTENDABLE_MIN || self.three_prime_b >= EXTENDABLE_MIN
    }
    /// ΔG of the most stable duplex (0.0 when there is none).
    pub fn dg(&self) -> f64 {
        self.duplex.as_ref().map(|d| d.dg).unwrap_or(0.0)
    }
    /// Worth acting on: a 3'-extendable dimer (see [`Self::extendable`]), or a duplex of
    /// −9 kcal/mol or less.
    pub fn strong(&self) -> bool {
        self.extendable() || self.dg() <= -9.0
    }
    /// Worth a note: a duplex of −5 kcal/mol or less.
    pub fn moderate(&self) -> bool {
        self.duplex.is_some() && self.dg() <= -5.0
    }
    /// True when any pairing at all was found (a duplex or a 3' end pair).
    pub fn any(&self) -> bool {
        self.duplex.is_some() || self.three_prime_a > 0 || self.three_prime_b > 0
    }
    /// One-line description, e.g. `ΔG ≈ -6.2 kcal/mol · 6 bp · 3' end paired 6 nt (extendable)`,
    /// or `none detected`.
    pub fn text(&self) -> String {
        let Some(d) = &self.duplex else {
            return if self.three_prime_a == 0 && self.three_prime_b == 0 {
                "none detected".to_string()
            } else {
                format!("3' end paired {} nt", self.three_prime_a.max(self.three_prime_b))
            };
        };
        let mut s = format!("ΔG ≈ {:.1} kcal/mol · {} bp", d.dg, d.pairs);
        if self.extendable() {
            let (a, b) = (self.three_prime_a, self.three_prime_b);
            if a == b {
                s.push_str(&format!(" · 3' end paired {} nt (extendable)", a));
            } else {
                s.push_str(&format!(" · 3' end paired {} / {} nt (extendable)", a, b));
            }
        } else if self.three_prime_a.max(self.three_prime_b) >= 3 {
            s.push_str(&format!(" · 3' end paired {} nt", self.three_prime_a.max(self.three_prime_b)));
        }
        s
    }
}

/// Pair `a` with the reverse complement of `b` at every offset; collect the most stable
/// contiguous stretch and the longest 3'-end stretch of each primer.
fn dimer_scan(a: &[u8], b: &[u8]) -> DimerReport {
    let (m, n) = (a.len(), b.len());
    let mut report = DimerReport { duplex: None, three_prime_a: 0, three_prime_b: 0 };
    if m < MIN_DUPLEX || n < MIN_DUPLEX {
        return report;
    }
    let rc = sequtil::revcomp(b);
    for d in -(m as isize - 1)..=(n as isize - 1) {
        // a[i] pairs with rc[i + d]
        let i_lo = 0isize.max(-d) as usize;
        let i_hi = m.min((n as isize - d).max(0) as usize);
        let mut i = i_lo;
        while i < i_hi {
            if a[i] != rc[(i as isize + d) as usize] {
                i += 1;
                continue;
            }
            let i0 = i;
            while i < i_hi && a[i] == rc[(i as isize + d) as usize] {
                i += 1;
            }
            let len = i - i0;
            let j0 = (i0 as isize + d) as usize; // first paired index in rc(b)
            // the run reaches the 3' end of a when it ends at a[m-1]; it reaches the 3' end of b
            // (rc index 0, the reverse complement of b[n-1]) when it starts at rc[0]
            if i == m && len > report.three_prime_a {
                report.three_prime_a = len;
            }
            if j0 == 0 && len > report.three_prime_b {
                report.three_prime_b = len;
            }
            if len >= MIN_DUPLEX {
                let dg = sequtil::duplex_dg37(&a[i0..i]);
                let better = match &report.duplex {
                    Some(cur) => dg < cur.dg - 1e-9 || ((dg - cur.dg).abs() <= 1e-9 && len > cur.pairs),
                    None => true,
                };
                if better {
                    // rc[j0..j0+len] is the reverse complement of b[b_start..b_start+len]
                    let b_start = n - (j0 + len);
                    report.duplex = Some(Dimer {
                        dg,
                        pairs: len,
                        a_start: i0,
                        b_start,
                        a_seq: String::from_utf8_lossy(&a[i0..i]).to_string(),
                        b_seq: String::from_utf8_lossy(&b[b_start..b_start + len]).to_string(),
                    });
                }
            }
        }
    }
    report
}

/// Pair a primer with a second copy of itself (self-dimer). A 3'-extendable result means the two
/// copies can prime on each other.
pub fn self_dimer(primer: &str) -> DimerReport {
    let p = clean(primer);
    dimer_scan(&p, &p)
}

/// Pair two primers with each other (cross-dimer, e.g. the forward and reverse primers of a PCR).
pub fn cross_dimer(a: &str, b: &str) -> DimerReport {
    let ca = clean(a);
    let cb = clean(b);
    dimer_scan(&ca, &cb)
}

// ---------------------------------------------------------------------------
// Hairpins
// ---------------------------------------------------------------------------

/// An intramolecular stem-loop.
#[derive(Clone, Debug, PartialEq)]
pub struct Hairpin {
    /// Estimated ΔG at 37 °C: stem duplex energy plus the loop penalty (kcal/mol).
    pub dg: f64,
    /// Base pairs in the stem.
    pub stem: usize,
    /// Unpaired bases in the loop.
    pub loop_len: usize,
    /// 0-based index of the first base of the 5' arm.
    pub start: usize,
    /// 0-based exclusive end of the 3' arm.
    pub end: usize,
    /// True when the 3' arm reaches the primer's 3' end.
    pub three_prime: bool,
}

impl Hairpin {
    /// Worth acting on: a stable stem (ΔG of −3 kcal/mol or less).
    pub fn strong(&self) -> bool {
        self.dg <= -3.0
    }
    /// One-line description, e.g. `ΔG ≈ -10.9 kcal/mol · 6 bp stem, 4 nt loop`.
    pub fn text(&self) -> String {
        let mut s = format!("ΔG ≈ {:.1} kcal/mol · {} bp stem, {} nt loop", self.dg, self.stem, self.loop_len);
        if self.three_prime {
            s.push_str(" · reaches the 3' end");
        }
        s
    }
}

/// Loop initiation penalty (kcal/mol at 37 °C) for a hairpin loop of `len` unpaired bases.
fn loop_penalty(len: usize) -> f64 {
    let rt = 1.987 * 310.15 / 1000.0; // 0.616 kcal/mol
    4.0 + 1.75 * rt * (len as f64 / MIN_LOOP as f64).ln()
}

/// Most stable hairpin of `primer`: an inverted repeat with a stem of at least [`MIN_DUPLEX`]
/// base pairs and a loop of at least [`MIN_LOOP`] bases.
pub fn hairpin(primer: &str) -> Option<Hairpin> {
    let s = clean(primer);
    let m = s.len();
    let max_stem = m.saturating_sub(MIN_LOOP) / 2;
    let mut best: Option<Hairpin> = None;
    for stem in MIN_DUPLEX..=max_stem {
        for i in 0..m {
            let j_min = i + stem + MIN_LOOP;
            if j_min + stem > m {
                break;
            }
            for j in j_min..=(m - stem) {
                // stem: s[i..i+stem] pairs antiparallel with s[j..j+stem]
                if !(0..stem).all(|t| sequtil::complement_base(s[i + t]) == s[j + stem - 1 - t]) {
                    continue;
                }
                let dg = sequtil::duplex_dg37(&s[i..i + stem]) + loop_penalty(j - (i + stem));
                if best.as_ref().map(|b| dg < b.dg - 1e-9).unwrap_or(true) {
                    best = Some(Hairpin { dg, stem, loop_len: j - (i + stem), start: i, end: j + stem, three_prime: j + stem == m });
                }
            }
        }
    }
    best
}

// ---------------------------------------------------------------------------
// Specificity
// ---------------------------------------------------------------------------

/// One place on the template where the primer's 3'-terminal probe lines up.
#[derive(Clone, Debug, PartialEq)]
pub struct SiteMatch {
    /// 0-based start on the top strand of the window compared with the probe.
    pub pos: usize,
    /// 1 = the primer matches the top strand (forward); 0 = it matches the bottom strand (reverse).
    pub strand: u8,
    /// Mismatches over the whole probe.
    pub mismatches: usize,
    /// Mismatches within the 3'-terminal [`THREE_PRIME_ANCHOR`] bases of the primer.
    pub anchor_mismatches: usize,
}

/// Result of the specificity scan of one primer against a template.
#[derive(Clone, Debug, PartialEq)]
pub struct Specificity {
    /// Length of the 3'-terminal probe that was scanned (at most [`PROBE_LEN`]).
    pub probe_len: usize,
    /// Sites where the probe matches exactly: potential priming sites.
    pub exact: Vec<SiteMatch>,
    /// Near matches with 1..=max mismatches outside the 3' anchor: potential off-targets.
    pub near: Vec<SiteMatch>,
    /// Matches whose mismatch falls inside the 3' anchor: the 3' end is not an exact match, but
    /// this is where a mutagenesis primer whose mutation sits at its 3' terminus maps.
    pub end_mismatch: Vec<SiteMatch>,
}

impl Specificity {
    /// One exact site and no other site of any kind (no near match, no 3'-end mismatch): the
    /// primer is specific for this template. A mutagenesis primer whose only hit is a 3'-end
    /// mismatch is not `unique` because it has no exact site at all.
    pub fn unique(&self) -> bool {
        self.exact.len() == 1 && self.near.is_empty() && self.end_mismatch.is_empty()
    }
    /// Short summary, e.g. `1 exact site · 0 near matches · 0 with a 3' end mismatch`.
    pub fn text(&self) -> String {
        let n_near: usize = self.near.len();
        let n_end = self.end_mismatch.len();
        format!(
            "{} exact site{} · {} near match{} · {} 3' end mismatch{}",
            self.exact.len(),
            if self.exact.len() == 1 { "" } else { "s" },
            n_near,
            if n_near == 1 { "" } else { "es" },
            n_end,
            if n_end == 1 { "" } else { "es" }
        )
    }
}

/// The 3'-terminal part of `primer` that anneals to the template when its first `tail` bases are a
/// 5' tail (a non-matching overhang). Returns the whole primer when `tail` is 0 or not shorter
/// than the primer. `primer` must be the cleaned, uppercase sequence.
pub fn annealed_part<'a>(primer: &'a str, tail: usize) -> &'a str {
    if tail > 0 && tail < primer.len() {
        &primer[tail..]
    } else {
        primer
    }
}

/// Specificity of `primer` on `template` with the default mismatch tolerance
/// ([`MAX_OFF_TARGET_MISMATCHES`]).
pub fn specificity(primer: &str, template: &[u8], circular: bool) -> Specificity {
    specificity_with(primer, template, circular, MAX_OFF_TARGET_MISMATCHES)
}

/// Specificity of `primer` on `template`: slide the 3'-terminal probe (the last [`PROBE_LEN`]
/// bases of the primer) along both strands. `template` is not cleaned, so positions are template
/// coordinates and ambiguous template bases count as mismatches.
pub fn specificity_with(primer: &str, template: &[u8], circular: bool, max_mismatches: usize) -> Specificity {
    let p = clean(primer);
    let m = p.len();
    let n = template.len();
    let w = m.min(PROBE_LEN);
    let mut out = Specificity { probe_len: w, exact: Vec::new(), near: Vec::new(), end_mismatch: Vec::new() };
    if w == 0 || n == 0 || w > n {
        return out;
    }
    let probe: Vec<u8> = p[m - w..].to_vec();
    let rc_probe = sequtil::revcomp(&probe);
    let anchor = THREE_PRIME_ANCHOR.min(w);
    let starts: Vec<usize> = if circular { (0..n).collect() } else { (0..=(n - w)).collect() };
    for &i in &starts {
        // strand 1: the probe is written like the top strand, its 3' end is at the window's right;
        // strand 0: the reverse-complement probe has the primer's 3' end at the window's left.
        for (strand, needle) in [(1u8, &probe), (0u8, &rc_probe)] {
            let mut mm = 0usize;
            let mut amm = 0usize;
            for j in 0..w {
                let tb = template[(i + j) % n].to_ascii_uppercase();
                if tb != needle[j] {
                    mm += 1;
                    let in_anchor = if strand == 1 { j >= w - anchor } else { j < anchor };
                    if in_anchor {
                        amm += 1;
                    }
                }
            }
            if mm == 0 {
                out.exact.push(SiteMatch { pos: i, strand, mismatches: 0, anchor_mismatches: 0 });
            } else if mm <= max_mismatches {
                let hit = SiteMatch { pos: i, strand, mismatches: mm, anchor_mismatches: amm };
                if amm == 0 {
                    out.near.push(hit);
                } else {
                    out.end_mismatch.push(hit);
                }
            }
        }
    }
    let key = |s: &SiteMatch| (s.mismatches, s.anchor_mismatches, s.pos, s.strand);
    out.exact.sort_by_key(|s| (s.pos, s.strand));
    out.near.sort_by_key(key);
    out.end_mismatch.sort_by_key(key);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn duplex_dg_prefers_gc_pairs_and_grows_with_length() {
        let at = sequtil::duplex_dg37(b"ATATAT");
        let gc = sequtil::duplex_dg37(b"GCGCGC");
        assert!(gc < at - 3.0, "GC stack {} should be far below AT stack {}", gc, at);
        assert!(sequtil::duplex_dg37(b"GCGCGC") < sequtil::duplex_dg37(b"GCGC"));
        assert!(sequtil::duplex_dg37(b"") == 0.0);
        // a 4-bp GC stem is already slightly favourable
        assert!(sequtil::duplex_dg37(b"GGCC") < 0.0, "{}", sequtil::duplex_dg37(b"GGCC"));
    }

    #[test]
    fn self_dimer_finds_a_palindromic_3_prime_end() {
        // the 3' end GAATTC is its own reverse complement: the two copies pair over 6 bases,
        // both 3' ends included, so the dimer can be extended
        let r = self_dimer("AAAAGAATTC");
        assert!(r.any());
        let d = r.duplex.as_ref().expect("a 6 bp duplex");
        assert_eq!(d.pairs, 6, "{:?}", d);
        assert_eq!(d.a_seq, "GAATTC");
        assert_eq!(d.b_seq, "GAATTC");
        assert_eq!((d.a_start, d.b_start), (4, 4));
        assert_eq!((r.three_prime_a, r.three_prime_b), (6, 6), "{:?}", r);
        assert!(r.extendable() && r.strong());
        assert!(r.text().contains("6 bp") && r.text().contains("extendable"), "{}", r.text());

        // no complementarity at all: nothing detected
        let none = self_dimer("AAAAAAAAAAAA");
        assert!(!none.any(), "{:?}", none);
        assert_eq!(none.text(), "none detected");
        assert!(!none.extendable() && !none.strong());
    }

    #[test]
    fn four_paired_bases_at_a_3_prime_end_are_not_extendable() {
        // the 3'-terminal GATC is self-complementary: 4 bp with both 3' ends paired, which is too
        // short to stay paired at PCR annealing temperatures
        let r = self_dimer("AAAAAAAAGATC");
        assert_eq!((r.three_prime_a, r.three_prime_b), (4, 4), "{:?}", r);
        assert_eq!(r.duplex.as_ref().map(|d| d.pairs), Some(4), "{:?}", r);
        assert!(!r.extendable(), "{:?}", r);
        assert!(!r.strong(), "{:?}", r);
        assert!(r.text().contains("3' end paired 4 nt") && !r.text().contains("extendable"), "{}", r.text());
        // five paired bases at the 3' end do count
        let five = cross_dimer("AAAAAAAAGATCG", "CGATCTTTTTTTT");
        assert!(five.three_prime_a >= 5 || five.three_prime_b >= 5, "{:?}", five);
        assert!(five.extendable(), "{:?}", five);
    }

    #[test]
    fn cross_dimer_reports_the_paired_stretches() {
        // a = GGGGG TTTTT and b = AAAAA CCCCC are full reverse complements
        let r = cross_dimer("GGGGGTTTTT", "AAAAACCCCC");
        let d = r.duplex.as_ref().expect("duplex");
        assert_eq!(d.pairs, 10);
        assert_eq!((d.a_start, d.b_start), (0, 0));
        assert_eq!(d.a_seq, "GGGGGTTTTT");
        assert_eq!(d.b_seq, "AAAAACCCCC");
        assert_eq!((r.three_prime_a, r.three_prime_b), (10, 10));
        assert!(r.extendable());

        // only the first primer's 3' end pairs (8 bases: CCCC ATGC A against TGCATGGG reversed)
        let r = cross_dimer("CCCCCCCATGCA", "TTTGCATGGG");
        let d = r.duplex.as_ref().expect("duplex");
        assert_eq!(d.pairs, 8, "{:?}", d);
        assert_eq!((d.a_start, d.b_start), (4, 2));
        assert_eq!(d.a_seq, "CCCATGCA");
        assert_eq!(d.b_seq, "TGCATGGG");
        assert_eq!((r.three_prime_a, r.three_prime_b), (8, 8));

        // unrelated primers: no dimer
        let none = cross_dimer("AAAAAAAAAAAA", "CCCCCCCCCCCC");
        assert!(!none.any());
        assert!(!none.strong() && !none.moderate());
    }

    #[test]
    fn hairpin_finds_the_stem_loop_and_the_3_prime_arm() {
        // GGGGG TTTT CCCCC: 5 bp stem with a 4 nt loop reaching the 3' end
        let hp = hairpin("GGGGGTTTTCCCCC").expect("hairpin");
        assert_eq!((hp.stem, hp.loop_len), (5, 4), "{:?}", hp);
        assert_eq!((hp.start, hp.end), (0, 14));
        assert!(hp.three_prime);
        assert!((hp.dg - (sequtil::duplex_dg37(b"GGGGG") + loop_penalty(4))).abs() < 1e-9);
        assert!(hp.text().contains("5 bp stem, 4 nt loop") && hp.text().contains("reaches the 3' end"), "{}", hp.text());
        assert!(!hp.strong(), "{} kcal/mol is not called strong", hp.dg);

        // a 6 bp GC stem is strong
        let strong = hairpin("GCGCGCTTTTGCGCGC").expect("hairpin");
        assert_eq!(strong.stem, 6, "{:?}", strong);
        assert!(strong.loop_len >= 4 && strong.three_prime, "{:?}", strong);
        assert!(strong.strong(), "{} kcal/mol", strong.dg);

        // an internal hairpin (bases after the 3' arm) does not reach the 3' end
        let internal = hairpin("GGGGGGTTTTCCCCCCAAAA").expect("hairpin");
        assert_eq!(internal.stem, 6, "{:?}", internal);
        assert!(!internal.three_prime, "{:?}", internal);

        // no inverted repeat: no hairpin
        assert!(hairpin("AAAAAAAAAAAAAAAAAAAA").is_none());
        // only a 2-nt loop fits between these arms, shorter than MIN_LOOP
        assert!(hairpin("GGGTTCCC").is_none());
    }

    const PROBE: &str = "ACGTCAGTTA";

    #[test]
    fn specificity_finds_exact_sites_and_anchored_near_matches() {
        // exact copy at 12, and a second copy at 34 with one mismatch outside the 3' anchor
        let template = b"TTTCCTCATGCAACGTCAGTTAATTCAAAACCATACTTCAGTTAGTCCGTAATGTA";
        let sp = specificity(PROBE, template, false);
        assert_eq!(sp.probe_len, 10);
        assert_eq!(sp.exact.len(), 1, "{:?}", sp.exact);
        assert_eq!((sp.exact[0].pos, sp.exact[0].strand), (12, 1));
        assert_eq!(sp.near.len(), 1, "{:?}", sp.near);
        let nm = &sp.near[0];
        assert_eq!((nm.pos, nm.strand, nm.mismatches, nm.anchor_mismatches), (34, 1, 1, 0));
        assert!(sp.end_mismatch.is_empty(), "{:?}", sp.end_mismatch);
        assert!(!sp.unique());
        assert!(sp.text().contains("1 exact site · 1 near match · 0 3' end mismatch"), "{}", sp.text());
        // with no tolerance the near match disappears
        let strict = specificity_with(PROBE, template, false, 0);
        assert!(strict.near.is_empty() && strict.end_mismatch.is_empty());
        assert_eq!(strict.exact.len(), 1);
    }

    #[test]
    fn specificity_separates_3_prime_end_mismatches_for_mutagenesis_primers() {
        // the second copy differs only in the last (3'-terminal) base: a mutagenesis primer whose
        // mutation sits at its 3' terminus maps here, not under the exact-site rules
        let template = b"GGCGAAATAGTAACGTCAGTTATTTCCTCATGCAACGTCAGTTCATTCAAAACCAT";
        let sp = specificity(PROBE, template, false);
        assert_eq!(sp.exact.len(), 1, "{:?}", sp.exact);
        assert_eq!((sp.exact[0].pos, sp.exact[0].strand), (12, 1));
        assert!(sp.near.is_empty(), "{:?}", sp.near);
        assert_eq!(sp.end_mismatch.len(), 1, "{:?}", sp.end_mismatch);
        let em = &sp.end_mismatch[0];
        assert_eq!((em.pos, em.strand, em.mismatches, em.anchor_mismatches), (34, 1, 1, 1));
        assert!(!sp.unique(), "a 3'-end mismatch is not a clean unique hit");
    }

    #[test]
    fn specificity_scans_both_strands_and_wraps_a_circular_template() {
        // the reverse-complement probe on the bottom strand: the primer matches the bottom strand
        let rev = b"TTTCCTCATGCATAACTGACGTATTCAAAACCAT";
        let sp = specificity(PROBE, rev, false);
        assert_eq!(sp.exact.len(), 1, "{:?}", sp.exact);
        assert_eq!((sp.exact[0].pos, sp.exact[0].strand), (12, 0));
        assert!(sp.near.is_empty() && sp.end_mismatch.is_empty());
        assert!(sp.unique());

        // circular: the probe spans the origin (8 bases before it, 2 after)
        let circular = b"TATTTCCTCATGCAATTCAAAACCATACGTCAGT";
        assert!(specificity(PROBE, circular, false).exact.is_empty(), "linear scan cannot see across the origin");
        let sp = specificity(PROBE, circular, true);
        assert_eq!(sp.exact.len(), 1, "{:?}", sp.exact);
        assert_eq!((sp.exact[0].pos, sp.exact[0].strand), (26, 1));

        // a template shorter than the probe (linear) has no sites
        assert!(specificity(PROBE, b"ACGT", false).exact.is_empty());
    }
}
