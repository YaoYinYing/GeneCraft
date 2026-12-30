//! Oligonucleotide molecular mass, yield conversions and resuspension volume.
//!
//! Sambrook & Russell, *Molecular Cloning*, 3rd ed.: the molecular mass of an
//! oligonucleotide follows from its base composition, `Mr = 313·A + 304·T + 289·C + 329·G` Da
//! (the residue masses of the four deoxynucleotides); one microgram holds `10^6 / Mr` pmol
//! (Appendix 6, Table A6-13: a 20-mer of 6.60 × 10³ Da gives 152 pmol per µg). A dry
//! oligonucleotide of `x` nmol is taken up in `1000·x / c` µL to give `c` µM.

/// Residue masses of the four deoxynucleotides, Da.
pub const MW_A: f64 = 313.2;
pub const MW_T: f64 = 304.2;
pub const MW_C: f64 = 289.2;
pub const MW_G: f64 = 329.2;

#[derive(Clone, Debug, PartialEq)]
pub struct OligoStats {
    /// Number of bases.
    pub length: usize,
    /// G+C content, %.
    pub gc_pct: f64,
    /// Molecular mass, Da: `313·A + 304·T + 289·C + 329·G`.
    pub mw: f64,
    /// Picomoles of oligonucleotide in one microgram: `10^6 / Mr`.
    pub pmol_per_ug: f64,
    /// Mass of the entered amount, µg.
    pub mass_ug: f64,
    /// Volume of water or TE to add for the target concentration, µL.
    pub resuspend_ul: f64,
}

/// Upper-case A/C/G/T bases of an entered oligonucleotide; spaces, tabs, newlines and digits are
/// ignored. Fails on any other character, or when no base is present.
pub fn parse_oligo(s: &str) -> Result<Vec<u8>, &'static str> {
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
        return Err("Enter an oligo sequence.");
    }
    Ok(out)
}

/// Molecular mass, yield and resuspension volume for `seq` with the entered amount (nmol) and
/// target concentration (µM).
pub fn oligo_stats(seq: &[u8], nmol: f64, target_um: f64) -> Result<OligoStats, &'static str> {
    let n = seq.len();
    if n == 0 {
        return Err("Enter an oligo sequence.");
    }
    if !(nmol > 0.0) || !nmol.is_finite() {
        return Err("Enter the oligo amount in nmol.");
    }
    if !(target_um > 0.0) || !target_um.is_finite() {
        return Err("Enter a target concentration above zero.");
    }
    let count = |x: u8| seq.iter().filter(|&&b| b == x).count() as f64;
    let (a, t, c, g) = (count(b'A'), count(b'T'), count(b'C'), count(b'G'));
    let mw = MW_A * a + MW_T * t + MW_C * c + MW_G * g;
    Ok(OligoStats {
        length: n,
        gc_pct: 100.0 * (c + g) / n as f64,
        mw,
        pmol_per_ug: 1e6 / mw,
        mass_ug: nmol * mw / 1000.0,
        resuspend_ul: nmol * 1000.0 / target_um,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 20 bases, 50 % G+C: A5 T5 C5 G5.
    const HALF_GC: &[u8] = b"ACGTACGTACGTACGTACGT";

    #[test]
    fn parse_oligo_cleans_spacing_digits_and_case() {
        assert_eq!(parse_oligo("acgt ACGT\nacgt\tacgt 123 acgt").unwrap(), HALF_GC);
        assert_eq!(parse_oligo("  ").unwrap_err(), "Enter an oligo sequence.");
        assert_eq!(parse_oligo("").unwrap_err(), "Enter an oligo sequence.");
        assert_eq!(parse_oligo("123 456").unwrap_err(), "Enter an oligo sequence.");
        assert_eq!(parse_oligo("ACGTX").unwrap_err(), "Enter a DNA sequence of A, C, G and T.");
        assert_eq!(parse_oligo("ACGU").unwrap_err(), "Enter a DNA sequence of A, C, G and T.");
    }

    #[test]
    fn mass_follows_the_residue_masses_and_the_molar_conversions() {
        // 20-mer, 50 % GC: 5 · (313.2 + 304.2 + 289.2 + 329.2) = 5 · 1235.8 = 6179 Da
        let r = oligo_stats(HALF_GC, 25.0, 100.0).unwrap();
        assert_eq!((r.length, r.gc_pct), (20, 50.0));
        assert!((r.mw - 6179.0).abs() < 1e-9, "{}", r.mw);
        // 1 µg = 10^6 / 6179 pmol = 161.8 pmol
        assert!((r.pmol_per_ug - 1e6 / 6179.0).abs() < 1e-9, "{}", r.pmol_per_ug);
        // 25 nmol × 6179 Da = 154.5 µg
        assert!((r.mass_ug - 154.475).abs() < 1e-9, "{}", r.mass_ug);
        // 25 nmol in 100 µM: 25 000 pmol / 100 pmol/µL = 250 µL
        assert!((r.resuspend_ul - 250.0).abs() < 1e-9, "{}", r.resuspend_ul);
        // composition matters: AAAAA... = 313.2 per base; GGGG... = 329.2 per base
        let poly_a = oligo_stats(b"AAAAAAAAAA", 10.0, 100.0).unwrap();
        assert!((poly_a.mw - 3132.0).abs() < 1e-9);
        assert_eq!(poly_a.gc_pct, 0.0);
        let poly_g = oligo_stats(b"GGGGGGGGGG", 10.0, 100.0).unwrap();
        assert!((poly_g.mw - 3292.0).abs() < 1e-9);
        assert_eq!(poly_g.gc_pct, 100.0);
        // 10 nmol at 50 µM → 200 µL; 100 nmol at 100 µM → 1000 µL
        assert!((oligo_stats(HALF_GC, 10.0, 50.0).unwrap().resuspend_ul - 200.0).abs() < 1e-9);
        assert!((oligo_stats(HALF_GC, 100.0, 100.0).unwrap().resuspend_ul - 1000.0).abs() < 1e-9);
        // a 20-mer of average composition sits near Table A6-13 (330 Da per nucleotide, 152 pmol/µg)
        let avg = oligo_stats(b"ACGTACGTACGTACGTACGA", 10.0, 100.0).unwrap();
        assert!(avg.mw > 6.0e3 && avg.mw < 6.4e3, "{}", avg.mw);
        assert!(avg.pmol_per_ug > 155.0 && avg.pmol_per_ug < 170.0, "{}", avg.pmol_per_ug);
    }

    #[test]
    fn oligo_stats_rejects_an_empty_sequence_or_bad_amounts() {
        assert_eq!(oligo_stats(b"", 25.0, 100.0).unwrap_err(), "Enter an oligo sequence.");
        assert_eq!(oligo_stats(HALF_GC, 0.0, 100.0).unwrap_err(), "Enter the oligo amount in nmol.");
        assert_eq!(oligo_stats(HALF_GC, f64::NAN, 100.0).unwrap_err(), "Enter the oligo amount in nmol.");
        assert_eq!(oligo_stats(HALF_GC, 25.0, 0.0).unwrap_err(), "Enter a target concentration above zero.");
        assert_eq!(oligo_stats(HALF_GC, 25.0, -5.0).unwrap_err(), "Enter a target concentration above zero.");
    }
}
