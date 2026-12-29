//! Melting temperature and working temperatures of DNA oligonucleotide probes.
//!
//! The equations are those given by Sambrook & Russell, *Molecular Cloning*, 3rd ed.,
//! Chapter 10 (Working with Synthetic Oligonucleotide Probes):
//!
//! * **Wallace rule** (p. 10.3): `Tm = 2(A + T) + 4(G + C)` for perfect duplexes 15–20
//!   nucleotides long in a solvent of high ionic strength (1 M NaCl or 6× SSC).
//! * **Bolton–McCarthy (1962), modified by Baldino et al. (1989)** (p. 10.3):
//!   `Tm = 81.5 + 16.6 log10[Na+] + 0.41 (%G+C) − 675/n − 1.0 m`, where `n` is the number of
//!   bases and `m` the percentage of mismatched base pairs; stated for oligonucleotides shorter
//!   than 100 nucleotides, cation concentrations of 0.5 M or less and a G+C content between
//!   30 % and 70 %. The same page also applies it to an amplified product of known sequence and
//!   size (the calculated Tm should not exceed ~85 °C).
//! * **Guessmer formula** (p. 10.8): `Tm = 81.5 + 16.6 log10[Na+] + 0.41 (%G+C) − 500/n − 1.0 m`,
//!   which works for Na⁺ concentrations of 1.0 M or less.
//!
//! When an oligonucleotide is used as a probe, hybridization is usually carried out at about
//! 5–12 °C below the calculated Tm and stringent posthybridization washing at about 5 °C below
//! Tm (p. 10.4).

/// Number of bases in the "high ionic strength" solvent (1 M NaCl) the Wallace rule assumes.
pub const WALLACE_NA_M: f64 = 1.0;
/// Hybridization temperature of an oligonucleotide probe: Tm − 12 °C (low) to Tm − 5 °C (high).
pub const HYBRIDIZE_BELOW_LOW: f64 = 12.0;
pub const HYBRIDIZE_BELOW_HIGH: f64 = 5.0;

/// Equation used by the hybridization calculator.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ProbeTmModel {
    /// Bolton–McCarthy (1962) as modified by Baldino et al. (1989).
    Baldino,
    /// Guessmer estimate of Hall et al. (1980), given for degenerate pools.
    Guessmer,
    /// Wallace rule, for perfect duplexes 15–20 nt long at high ionic strength.
    Wallace,
}

impl ProbeTmModel {
    pub const ALL: [ProbeTmModel; 3] = [ProbeTmModel::Baldino, ProbeTmModel::Guessmer, ProbeTmModel::Wallace];

    /// Display name (also the translation key).
    pub fn label(self) -> &'static str {
        match self {
            ProbeTmModel::Baldino => "Bolton–McCarthy / Baldino",
            ProbeTmModel::Guessmer => "Guessmer (Hall et al.)",
            ProbeTmModel::Wallace => "Wallace rule",
        }
    }
}

/// A stated limit of the chosen equation that the entered values fall outside of (English keys,
/// translated by the UI).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ProbeWarning {
    /// Bolton–McCarthy / Baldino: [Na⁺] above 0.5 M.
    BaldinoSalt,
    /// Bolton–McCarthy / Baldino: G+C content outside 30–70 %.
    GcRange,
    /// Guessmer: [Na⁺] above 1.0 M.
    GuessmerSalt,
    /// Wallace rule: the probe is not 15–20 nt long.
    WallaceLength,
    /// Wallace rule: mismatches were entered, but the rule assumes a perfect duplex.
    WallaceMismatch,
    /// Wallace rule: below high ionic strength (1 M NaCl or 6× SSC).
    WallaceSalt,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ProbeTm {
    /// Number of bases.
    pub length: usize,
    /// G+C content, %.
    pub gc_pct: f64,
    /// Melting temperature, °C.
    pub tm: f64,
    /// Hybridization temperature of an oligonucleotide probe, °C: Tm − 12 to Tm − 5.
    pub hybridize_low: f64,
    pub hybridize_high: f64,
    /// Stringent post-hybridization wash, °C: Tm − 5.
    pub wash: f64,
    pub model: ProbeTmModel,
    pub warnings: Vec<ProbeWarning>,
}

/// Upper-case A/C/G/T bases of an entered probe; spaces, tabs, newlines and digits are ignored.
/// Fails on any other character, or when no base is present.
pub fn parse_probe(s: &str) -> Result<Vec<u8>, &'static str> {
    let mut out = Vec::new();
    for b in s.bytes() {
        match b {
            b'A' | b'C' | b'G' | b'T' => out.push(b),
            b'a' | b'c' | b'g' | b't' => out.push(b.to_ascii_uppercase()),
            b' ' | b'\t' | b'\n' | b'\r' | b'0'..=b'9' => {}
            _ => return Err("Enter a DNA sequence of A, C, G and T."),
        }
    }
    if out.is_empty() {
        return Err("Enter a probe sequence.");
    }
    Ok(out)
}

/// Melting temperature and working temperatures of a DNA probe for `na_m` mol/L Na⁺ and
/// `mismatch_pct` percent of mismatched base pairs (clamped to 0–100; the Wallace rule ignores
/// mismatches and warns instead).
pub fn probe_tm(seq: &[u8], na_m: f64, mismatch_pct: f64, model: ProbeTmModel) -> Result<ProbeTm, &'static str> {
    let n = seq.len();
    if n == 0 {
        return Err("Enter a probe sequence.");
    }
    if !(na_m > 0.0) || !na_m.is_finite() {
        return Err("Enter a Na⁺ concentration above zero.");
    }
    let mismatch = if mismatch_pct.is_finite() { mismatch_pct.clamp(0.0, 100.0) } else { 0.0 };
    let gc = seq.iter().filter(|&&b| matches!(b, b'G' | b'C' | b'g' | b'c')).count();
    let at = seq.iter().filter(|&&b| matches!(b, b'A' | b'T' | b'a' | b't')).count();
    let gc_pct = 100.0 * gc as f64 / n as f64;
    let tm = match model {
        ProbeTmModel::Baldino => 81.5 + 16.6 * na_m.log10() + 0.41 * gc_pct - 675.0 / n as f64 - mismatch,
        ProbeTmModel::Guessmer => 81.5 + 16.6 * na_m.log10() + 0.41 * gc_pct - 500.0 / n as f64 - mismatch,
        ProbeTmModel::Wallace => 2.0 * at as f64 + 4.0 * gc as f64,
    };
    let mut warnings = Vec::new();
    match model {
        ProbeTmModel::Baldino => {
            if na_m > 0.5 {
                warnings.push(ProbeWarning::BaldinoSalt);
            }
            if !(30.0..=70.0).contains(&gc_pct) {
                warnings.push(ProbeWarning::GcRange);
            }
        }
        ProbeTmModel::Guessmer => {
            if na_m > 1.0 {
                warnings.push(ProbeWarning::GuessmerSalt);
            }
        }
        ProbeTmModel::Wallace => {
            if !(15..=20).contains(&n) {
                warnings.push(ProbeWarning::WallaceLength);
            }
            if mismatch > 0.0 {
                warnings.push(ProbeWarning::WallaceMismatch);
            }
            if na_m < WALLACE_NA_M - 0.1 {
                warnings.push(ProbeWarning::WallaceSalt);
            }
        }
    }
    Ok(ProbeTm {
        length: n,
        gc_pct,
        tm,
        hybridize_low: tm - HYBRIDIZE_BELOW_LOW,
        hybridize_high: tm - HYBRIDIZE_BELOW_HIGH,
        wash: tm - HYBRIDIZE_BELOW_HIGH,
        model,
        warnings,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 20 bases, 50 % G+C.
    const HALF_GC: &[u8] = b"ACGTACGTACGTACGTACGT";

    #[test]
    fn parse_probe_cleans_spacing_digits_and_case() {
        assert_eq!(parse_probe("acgt ACGT\nacgt\tacgt 123 acgt").unwrap(), HALF_GC);
        assert_eq!(parse_probe("  ").unwrap_err(), "Enter a probe sequence.");
        assert_eq!(parse_probe("").unwrap_err(), "Enter a probe sequence.");
        assert_eq!(parse_probe("123 456").unwrap_err(), "Enter a probe sequence.");
        assert_eq!(parse_probe("ACGTX").unwrap_err(), "Enter a DNA sequence of A, C, G and T.");
        assert_eq!(parse_probe("ACGU").unwrap_err(), "Enter a DNA sequence of A, C, G and T.");
        assert_eq!(parse_probe("ACGT;ACGT").unwrap_err(), "Enter a DNA sequence of A, C, G and T.");
    }

    #[test]
    fn probe_tm_matches_the_three_book_equations() {
        // 20-mer, 50 % GC, 0.5 M Na⁺, no mismatches
        // Baldino:  81.5 + 16.6·log10(0.5) + 0.41·50 − 675/20 = 63.2529 °C
        // Guessmer: 81.5 + 16.6·log10(0.5) + 0.41·50 − 500/20 = 72.0029 °C
        // Wallace:  2·10 + 4·10 = 60 °C
        let r = probe_tm(HALF_GC, 0.5, 0.0, ProbeTmModel::Baldino).unwrap();
        assert_eq!((r.length, r.gc_pct), (20, 50.0));
        assert!((r.tm - 63.2529).abs() < 1e-3, "{}", r.tm);
        assert!((r.hybridize_low - (r.tm - 12.0)).abs() < 1e-9);
        assert!((r.hybridize_high - (r.tm - 5.0)).abs() < 1e-9);
        assert_eq!(r.hybridize_high, r.wash);
        assert_eq!(r.model, ProbeTmModel::Baldino);
        assert!(r.warnings.is_empty(), "{:?}", r.warnings);
        let g = probe_tm(HALF_GC, 0.5, 0.0, ProbeTmModel::Guessmer).unwrap();
        assert!((g.tm - 72.0029).abs() < 1e-3, "{}", g.tm);
        assert!(g.warnings.is_empty(), "{:?}", g.warnings);
        let w = probe_tm(HALF_GC, 1.0, 0.0, ProbeTmModel::Wallace).unwrap();
        assert_eq!(w.tm, 60.0);
        assert_eq!((w.hybridize_low, w.hybridize_high, w.wash), (48.0, 55.0, 55.0));
        assert!(w.warnings.is_empty(), "{:?}", w.warnings);
        // a 16-mer of 25 % GC: Wallace = 2·12 + 4·4 = 40 °C
        let at_rich = b"AAATTTGGCCAAATTT";
        assert_eq!(probe_tm(at_rich, 1.0, 0.0, ProbeTmModel::Wallace).unwrap().tm, 40.0);
    }

    #[test]
    fn mismatches_subtract_one_degree_per_percent_from_baldino_and_guessmer() {
        let b0 = probe_tm(HALF_GC, 0.5, 0.0, ProbeTmModel::Baldino).unwrap().tm;
        let b10 = probe_tm(HALF_GC, 0.5, 10.0, ProbeTmModel::Baldino).unwrap();
        assert!((b0 - b10.tm - 10.0).abs() < 1e-9);
        assert!(b10.warnings.is_empty(), "10 % mismatch inside the range: {:?}", b10.warnings);
        let g0 = probe_tm(HALF_GC, 0.5, 0.0, ProbeTmModel::Guessmer).unwrap().tm;
        let g25 = probe_tm(HALF_GC, 0.5, 25.0, ProbeTmModel::Guessmer).unwrap();
        assert!((g0 - g25.tm - 25.0).abs() < 1e-9);
        // the Wallace rule ignores mismatches and says so
        let w = probe_tm(HALF_GC, 1.0, 10.0, ProbeTmModel::Wallace).unwrap();
        assert_eq!(w.tm, 60.0);
        assert_eq!(w.warnings, vec![ProbeWarning::WallaceMismatch]);
        // out-of-range mismatch percentages are clamped to 0–100; a missing value counts as 0
        let hi = probe_tm(HALF_GC, 0.5, 150.0, ProbeTmModel::Baldino).unwrap().tm;
        assert!((b0 - hi - 100.0).abs() < 1e-9);
        assert!((probe_tm(HALF_GC, 0.5, -5.0, ProbeTmModel::Baldino).unwrap().tm - b0).abs() < 1e-9);
        assert!((probe_tm(HALF_GC, 0.5, f64::NAN, ProbeTmModel::Baldino).unwrap().tm - b0).abs() < 1e-9);
    }

    #[test]
    fn warnings_flag_values_outside_each_equations_stated_limits() {
        // salt: Baldino is stated for ≤ 0.5 M, the guessmer formula for ≤ 1.0 M
        assert_eq!(probe_tm(HALF_GC, 0.5, 0.0, ProbeTmModel::Baldino).unwrap().warnings, vec![]);
        assert_eq!(probe_tm(HALF_GC, 0.51, 0.0, ProbeTmModel::Baldino).unwrap().warnings, vec![ProbeWarning::BaldinoSalt]);
        assert_eq!(probe_tm(HALF_GC, 1.0, 0.0, ProbeTmModel::Guessmer).unwrap().warnings, vec![]);
        assert_eq!(probe_tm(HALF_GC, 1.01, 0.0, ProbeTmModel::Guessmer).unwrap().warnings, vec![ProbeWarning::GuessmerSalt]);
        // higher salt raises the Tm through 16.6·log10[Na⁺]: 10-fold salt adds 16.6 °C
        let lo = probe_tm(HALF_GC, 0.05, 0.0, ProbeTmModel::Baldino).unwrap().tm;
        let hi = probe_tm(HALF_GC, 0.5, 0.0, ProbeTmModel::Baldino).unwrap().tm;
        assert!((hi - lo - 16.6).abs() < 1e-9, "{} vs {}", lo, hi);
        // G+C content outside 30–70 % (Baldino only)
        let gc80 = b"GGCCGGCCGGCCGGCCAAAA";
        let r = probe_tm(gc80, 0.5, 0.0, ProbeTmModel::Baldino).unwrap();
        assert_eq!(r.gc_pct, 80.0);
        assert_eq!(r.warnings, vec![ProbeWarning::GcRange]);
        let gc20 = b"ATATATATATATATATGGCC";
        let r = probe_tm(gc20, 0.5, 0.0, ProbeTmModel::Baldino).unwrap();
        assert_eq!(r.gc_pct, 20.0);
        assert_eq!(r.warnings, vec![ProbeWarning::GcRange]);
        // exactly 30 % and 70 % are inside the stated range
        let gc30 = b"ATATATATATATATGGCCGG"; // 20 bases, 6 GC = 30 %
        let gc70 = b"GCGCGCGCGCGCGCATATAT"; // 20 bases, 14 GC = 70 %
        assert_eq!(probe_tm(gc30, 0.5, 0.0, ProbeTmModel::Baldino).unwrap().warnings, vec![]);
        assert_eq!(probe_tm(gc70, 0.5, 0.0, ProbeTmModel::Baldino).unwrap().warnings, vec![]);
        assert_eq!(probe_tm(gc80, 0.5, 0.0, ProbeTmModel::Guessmer).unwrap().warnings, vec![], "the guessmer formula has no G+C limit");
        // Wallace rule: 15–20 nt, perfect duplex, high ionic strength
        assert_eq!(probe_tm(b"ACGTACGTACGTACGT", 1.0, 0.0, ProbeTmModel::Wallace).unwrap().warnings, vec![]);
        let short = probe_tm(b"ACGTACGTACGTAC", 1.0, 0.0, ProbeTmModel::Wallace).unwrap();
        assert_eq!(short.warnings, vec![ProbeWarning::WallaceLength]);
        let long = probe_tm(b"ACGTACGTACGTACGTACGTA", 1.0, 0.0, ProbeTmModel::Wallace).unwrap();
        assert_eq!(long.warnings, vec![ProbeWarning::WallaceLength]);
        let low_salt = probe_tm(HALF_GC, 0.5, 0.0, ProbeTmModel::Wallace).unwrap();
        assert_eq!(low_salt.warnings, vec![ProbeWarning::WallaceSalt]);
        let all = probe_tm(b"ACGTACGTACGTAC", 0.05, 5.0, ProbeTmModel::Wallace).unwrap();
        assert_eq!(all.warnings, vec![ProbeWarning::WallaceLength, ProbeWarning::WallaceMismatch, ProbeWarning::WallaceSalt]);
    }

    #[test]
    fn probe_tm_rejects_an_empty_probe_or_bad_salt() {
        assert_eq!(probe_tm(b"", 0.5, 0.0, ProbeTmModel::Baldino).unwrap_err(), "Enter a probe sequence.");
        for na in [0.0, -0.5, f64::NAN, f64::INFINITY] {
            assert_eq!(probe_tm(HALF_GC, na, 0.0, ProbeTmModel::Baldino).unwrap_err(), "Enter a Na⁺ concentration above zero.");
        }
    }
}
