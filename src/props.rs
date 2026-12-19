//! Physico-chemical properties of DNA and protein sequences.
//!
//! DNA: base composition, GC content, molecular weight (single and double strand), extinction
//! coefficient and A260 unit, melting temperature (nearest-neighbour, GC-based, Wallace).
//! Protein: amino acid composition, molecular weight, isoelectric point and charge, extinction
//! coefficient at 280 nm, absorbance, hydropathy (Kyte–Doolittle) and aliphatic index.

use crate::sequtil;

/// Bases counted in [`DnaProps::counts`], in this order.
pub const BASES: [u8; 4] = *b"ACGT";

/// Residue masses of the deoxynucleotides (average masses, Da) in [`BASES`] order, and the
/// constant subtracted for the terminal 5'-OH / internucleotide condensation of single-strand DNA.
const SS_RESIDUE_MASS: [f64; 4] = [313.21, 289.18, 329.21, 304.2];
const SS_END_CORRECTION: f64 = 61.96;
/// Molar extinction coefficients of the mononucleotides at 260 nm (M^-1 cm^-1), Cantor et al. 1970.
const BASE_EXT_260: [f64; 4] = [15400.0, 7400.0, 11500.0, 8700.0];
/// 1 A260 unit of double-stranded DNA is 50 µg/mL (1 cm light path).
pub const A260_UNIT_DS_UG_PER_ML: f64 = 50.0;
/// Sodium concentration and total strand concentration used for the Tm calculations.
pub const TM_NA: f64 = 0.05;
pub const TM_CT: f64 = 0.25e-6;

#[derive(Clone, Debug, PartialEq)]
pub struct DnaProps {
    pub len: usize,
    /// Counts of A, C, G, T.
    pub counts: [usize; 4],
    /// Characters that are not A, C, G or T.
    pub other: usize,
    /// GC content in percent of the A+C+G+T bases.
    pub gc: f64,
    /// Molecular weight of one strand, Da.
    pub mw_ss: f64,
    /// Molecular weight of the duplex (sum of both strands), Da.
    pub mw_ds: f64,
    /// Extinction coefficient at 260 nm of one strand, M^-1 cm^-1 (base composition method).
    pub ext_ss: f64,
    /// Extinction coefficient at 260 nm of the duplex, M^-1 cm^-1 (from 1 A260 unit = 50 µg/mL).
    pub ext_ds: f64,
    /// Mass of single-stranded DNA in 1 A260 unit (µg/mL at 1 cm).
    pub a260_ug_ss: f64,
    /// Mass of double-stranded DNA in 1 A260 unit (µg/mL at 1 cm).
    pub a260_ug_ds: f64,
    /// Nearest-neighbour melting temperature (SantaLucia 1998), °C; `None` for sequences shorter
    /// than two bases.
    pub tm_nn: Option<f64>,
    /// GC-based melting temperature (Tm = 81.5 + 16.6 log10[Na+] + 0.41·GC% − 675/N), °C.
    pub tm_gc: f64,
    /// Wallace rule Tm = 2(A+T) + 4(G+C), °C (useful only for short oligomers).
    pub tm_wallace: f64,
}

fn base_index(b: u8) -> Option<usize> {
    match b.to_ascii_uppercase() {
        b'A' => Some(0),
        b'C' => Some(1),
        b'G' => Some(2),
        b'T' | b'U' => Some(3),
        _ => None,
    }
}

/// Properties of a DNA sequence.
pub fn dna_props(seq: &[u8]) -> DnaProps {
    let mut counts = [0usize; 4];
    let mut other = 0usize;
    for &b in seq {
        match base_index(b) {
            Some(i) => counts[i] += 1,
            None => other += 1,
        }
    }
    let n = counts.iter().sum::<usize>();
    let (na, nc, ng, nt) = (counts[0], counts[1], counts[2], counts[3]);
    let gc = if n > 0 { (nc + ng) as f64 * 100.0 / n as f64 } else { 0.0 };
    let mw_ss = if n > 0 {
        na as f64 * SS_RESIDUE_MASS[0] + nc as f64 * SS_RESIDUE_MASS[1] + ng as f64 * SS_RESIDUE_MASS[2] + nt as f64 * SS_RESIDUE_MASS[3]
            - SS_END_CORRECTION
    } else {
        0.0
    };
    // the complementary strand has T→A, G→C, C→G, A→T
    let mw_bottom = if n > 0 {
        nt as f64 * SS_RESIDUE_MASS[0] + ng as f64 * SS_RESIDUE_MASS[1] + nc as f64 * SS_RESIDUE_MASS[2] + na as f64 * SS_RESIDUE_MASS[3]
            - SS_END_CORRECTION
    } else {
        0.0
    };
    let mw_ds = mw_ss + mw_bottom;
    let ext_ss = na as f64 * BASE_EXT_260[0] + nc as f64 * BASE_EXT_260[1] + ng as f64 * BASE_EXT_260[2] + nt as f64 * BASE_EXT_260[3];
    let a260_ug_ss = if ext_ss > 0.0 { 1000.0 * mw_ss / ext_ss } else { 0.0 };
    let ext_ds = 1000.0 * mw_ds / A260_UNIT_DS_UG_PER_ML;
    let tm_gc = if n > 0 { 81.5 + 16.6 * TM_NA.log10() + 0.41 * gc - 675.0 / n as f64 } else { 0.0 };
    let tm_wallace = 2.0 * (na + nt) as f64 + 4.0 * (nc + ng) as f64;
    let tm_nn = tm_nearest_neighbor(seq);
    DnaProps {
        len: seq.len(),
        counts,
        other,
        gc,
        mw_ss,
        mw_ds,
        ext_ss,
        ext_ds,
        a260_ug_ss,
        a260_ug_ds: A260_UNIT_DS_UG_PER_ML,
        tm_nn,
        tm_gc,
        tm_wallace,
    }
}

/// Nearest-neighbour stack parameters (ΔH kcal/mol, ΔS cal/(mol·K)), SantaLucia 1998 unified set.
fn nn_stack(a: u8, b: u8) -> Option<(f64, f64)> {
    Some(match (a.to_ascii_uppercase(), b.to_ascii_uppercase()) {
        (b'A', b'A') | (b'T', b'T') => (-7.9, -22.2),
        (b'A', b'T') => (-7.2, -20.4),
        (b'T', b'A') => (-7.2, -21.3),
        (b'C', b'A') | (b'T', b'G') => (-8.5, -22.7),
        (b'G', b'T') | (b'A', b'C') => (-8.4, -22.4),
        (b'C', b'T') | (b'A', b'G') => (-7.8, -21.0),
        (b'G', b'A') | (b'T', b'C') => (-8.2, -22.2),
        (b'C', b'G') => (-10.6, -27.2),
        (b'G', b'C') => (-9.8, -24.4),
        (b'G', b'G') | (b'C', b'C') => (-8.0, -19.9),
        _ => return None,
    })
}

/// Nearest-neighbour melting temperature of a DNA duplex (SantaLucia 1998 unified parameters,
/// terminal A·T penalty, symmetry correction and the 0.368·(N−1)·ln[Na+] salt correction), at
/// [`TM_NA`] sodium and [`TM_CT`] total strand concentration. Non-ACGT characters are skipped;
/// `None` when fewer than two bases remain.
pub fn tm_nearest_neighbor(seq: &[u8]) -> Option<f64> {
    let s: Vec<u8> = seq.iter().map(|b| b.to_ascii_uppercase()).filter(|b| matches!(b, b'A' | b'C' | b'G' | b'T')).collect();
    if s.len() < 2 {
        return None;
    }
    // initiation
    let (mut dh, mut ds) = (0.2f64, -5.7f64);
    for &b in [s[0], s[s.len() - 1]].iter() {
        if b == b'A' || b == b'T' {
            dh += 2.2;
            ds += 6.9;
        }
    }
    for w in s.windows(2) {
        let (h, ent) = nn_stack(w[0], w[1])?;
        dh += h;
        ds += ent;
    }
    if sequtil::revcomp(&s) == s {
        ds -= 1.4; // self-complementary
    }
    ds += 0.368 * (s.len() as f64 - 1.0) * TM_NA.ln();
    const R: f64 = 1.987; // cal/(mol K)
    let tm = dh * 1000.0 / (ds + R * (TM_CT / 4.0).ln()) - 273.15;
    Some(tm)
}

// ---------------------------------------------------------------------
// Proteins
// ---------------------------------------------------------------------

/// The 20 standard amino acids in alphabetical order: one-letter code, three-letter code,
/// full name, average residue mass (Da) and Kyte–Doolittle hydropathy.
pub const AMINO_ACIDS: [(u8, &str, &str, f64, f64); 20] = [
    (b'A', "Ala", "Alanine", 71.0788, 1.8),
    (b'C', "Cys", "Cysteine", 103.1388, 2.5),
    (b'D', "Asp", "Aspartic acid", 115.0886, -3.5),
    (b'E', "Glu", "Glutamic acid", 129.1155, -3.5),
    (b'F', "Phe", "Phenylalanine", 147.1766, 2.8),
    (b'G', "Gly", "Glycine", 57.0519, -0.4),
    (b'H', "His", "Histidine", 137.1411, -3.2),
    (b'I', "Ile", "Isoleucine", 113.1594, 4.5),
    (b'K', "Lys", "Lysine", 128.1741, -3.9),
    (b'L', "Leu", "Leucine", 113.1594, 3.8),
    (b'M', "Met", "Methionine", 131.1926, 1.9),
    (b'N', "Asn", "Asparagine", 114.1038, -3.5),
    (b'P', "Pro", "Proline", 97.1167, -1.6),
    (b'Q', "Gln", "Glutamine", 128.1307, -3.5),
    (b'R', "Arg", "Arginine", 156.1875, -4.5),
    (b'S', "Ser", "Serine", 87.0782, -0.8),
    (b'T', "Thr", "Threonine", 101.1051, -0.7),
    (b'V', "Val", "Valine", 99.1326, 4.2),
    (b'W', "Trp", "Tryptophan", 186.2132, -0.9),
    (b'Y', "Tyr", "Tyrosine", 163.1760, -1.3),
];

const WATER_MASS: f64 = 18.01528;

// pKa values used for the charge and isoelectric point (EMBOSS set).
const PK_NTERM: f64 = 8.6;
const PK_CTERM: f64 = 3.6;
const PK_ASP: f64 = 3.9;
const PK_GLU: f64 = 4.1;
const PK_CYS: f64 = 8.5;
const PK_TYR: f64 = 10.1;
const PK_HIS: f64 = 6.5;
const PK_LYS: f64 = 10.8;
const PK_ARG: f64 = 12.5;

/// Molar extinction coefficients at 280 nm (Pace et al. 1995): Trp, Tyr and one cystine.
const EXT_TRP: f64 = 5500.0;
const EXT_TYR: f64 = 1490.0;
const EXT_CYSTINE: f64 = 125.0;

#[derive(Clone, Debug, PartialEq)]
pub struct ProteinProps {
    /// Number of standard amino acids (stop codons and unknown letters are not counted).
    pub len: usize,
    /// Counts in [`AMINO_ACIDS`] order.
    pub counts: [usize; 20],
    /// Letters that are not one of the 20 standard amino acids (stop codons excluded).
    pub other: usize,
    /// Molecular weight, Da.
    pub mw: f64,
    /// Isoelectric point (pH of zero net charge).
    pub pi: f64,
    /// Net charge at pH 7.0.
    pub charge_ph7: f64,
    /// Extinction coefficient at 280 nm with reduced cysteines, M^-1 cm^-1.
    pub ext280_reduced: f64,
    /// Extinction coefficient at 280 nm counting cystines (Cys–Cys), M^-1 cm^-1.
    pub ext280_oxidized: f64,
    /// Absorbance at 280 nm of a 1 g/L (0.1 %) solution (1 cm path).
    pub a280_01: f64,
    /// Grand average of hydropathy (Kyte–Doolittle).
    pub gravy: f64,
    /// Aliphatic index (Ikai 1980).
    pub aliphatic: f64,
}

fn aa_index(b: u8) -> Option<usize> {
    AMINO_ACIDS.iter().position(|a| a.0 == b.to_ascii_uppercase())
}

fn protein_letters(protein: &[u8]) -> Vec<u8> {
    protein.iter().map(|b| b.to_ascii_uppercase()).filter(|b| b.is_ascii_alphabetic()).collect()
}

/// Net charge of a protein at `ph` (N-terminus, C-terminus and the charged side chains).
pub fn charge_at_ph(protein: &[u8], ph: f64) -> f64 {
    let s = protein_letters(protein);
    if s.is_empty() {
        return 0.0;
    }
    let frac = |pka: f64, positive: bool| -> f64 {
        if positive {
            1.0 / (1.0 + 10f64.powf(ph - pka))
        } else {
            1.0 / (1.0 + 10f64.powf(pka - ph))
        }
    };
    let mut pos = frac(PK_NTERM, true);
    let mut neg = frac(PK_CTERM, false);
    for &b in &s {
        match b {
            b'H' => pos += frac(PK_HIS, true),
            b'K' => pos += frac(PK_LYS, true),
            b'R' => pos += frac(PK_ARG, true),
            b'D' => neg += frac(PK_ASP, false),
            b'E' => neg += frac(PK_GLU, false),
            b'C' => neg += frac(PK_CYS, false),
            b'Y' => neg += frac(PK_TYR, false),
            _ => {}
        }
    }
    pos - neg
}

/// Isoelectric point: the pH at which the net charge is zero (found by bisection on [0, 14]).
pub fn isoelectric_point(protein: &[u8]) -> f64 {
    if protein_letters(protein).is_empty() {
        return 0.0;
    }
    let (mut lo, mut hi) = (0.0f64, 14.0f64);
    let c_lo = charge_at_ph(protein, lo);
    let c_hi = charge_at_ph(protein, hi);
    if c_lo <= 0.0 {
        return lo;
    }
    if c_hi >= 0.0 {
        return hi;
    }
    for _ in 0..80 {
        let mid = 0.5 * (lo + hi);
        if charge_at_ph(protein, mid) > 0.0 {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    0.5 * (lo + hi)
}

/// Properties of a protein sequence (one-letter amino acid codes; other characters are ignored).
pub fn protein_props(protein: &[u8]) -> ProteinProps {
    let s = protein_letters(protein);
    let mut counts = [0usize; 20];
    let mut other = 0usize;
    for &b in &s {
        match aa_index(b) {
            Some(i) => counts[i] += 1,
            None => other += 1,
        }
    }
    let len: usize = counts.iter().sum();
    let n = len as f64;
    let mut mw = if len > 0 { WATER_MASS } else { 0.0 };
    let mut hydro = 0.0f64;
    for (i, a) in AMINO_ACIDS.iter().enumerate() {
        mw += counts[i] as f64 * a.3;
        hydro += counts[i] as f64 * a.4;
    }
    let nw = counts[aa_index(b'W').unwrap()];
    let ny = counts[aa_index(b'Y').unwrap()];
    let nc = counts[aa_index(b'C').unwrap()];
    let ext280_reduced = nw as f64 * EXT_TRP + ny as f64 * EXT_TYR;
    let ext280_oxidized = ext280_reduced + (nc / 2) as f64 * EXT_CYSTINE;
    let n_a = counts[aa_index(b'A').unwrap()] as f64;
    let n_v = counts[aa_index(b'V').unwrap()] as f64;
    let n_i = counts[aa_index(b'I').unwrap()] as f64;
    let n_l = counts[aa_index(b'L').unwrap()] as f64;
    ProteinProps {
        len,
        counts,
        other,
        mw,
        pi: isoelectric_point(&s),
        charge_ph7: charge_at_ph(&s, 7.0),
        ext280_reduced,
        ext280_oxidized,
        a280_01: if mw > 0.0 { ext280_reduced / mw } else { 0.0 },
        gravy: if len > 0 { hydro / n } else { 0.0 },
        aliphatic: if len > 0 { 100.0 * (n_a + 2.9 * n_v + 3.9 * (n_i + n_l)) / n } else { 0.0 },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dna_composition_weight_and_extinction() {
        let p = dna_props(b"ATGC");
        assert_eq!(p.len, 4);
        assert_eq!(p.counts, [1, 1, 1, 1]);
        assert_eq!(p.other, 0);
        assert!((p.gc - 50.0).abs() < 1e-9);
        // 313.21 + 304.2 + 329.21 + 289.18 − 61.96
        assert!((p.mw_ss - 1173.84).abs() < 1e-6, "{}", p.mw_ss);
        // the second strand has the same base counts here, so the duplex is twice as heavy
        assert!((p.mw_ds - 2.0 * p.mw_ss).abs() < 1e-6);
        assert!((p.ext_ss - 43000.0).abs() < 1e-6);
        assert!((p.a260_ug_ss - 1000.0 * 1173.84 / 43000.0).abs() < 1e-6);
        assert!((p.ext_ds - 1000.0 * p.mw_ds / 50.0).abs() < 1e-6);
        assert_eq!(p.a260_ug_ds, 50.0);
        assert!((p.tm_wallace - 12.0).abs() < 1e-9);
        assert!((p.tm_gc - (81.5 + 16.6 * 0.05f64.log10() + 0.41 * 50.0 - 675.0 / 4.0)).abs() < 1e-9);
    }

    #[test]
    fn dna_handles_ambiguous_bases_and_empty_input() {
        let p = dna_props(b"AAAGGGNNN");
        assert_eq!(p.counts, [3, 0, 3, 0]);
        assert_eq!(p.other, 3);
        assert!((p.gc - 50.0).abs() < 1e-9);
        assert_eq!(p.len, 9);
        let e = dna_props(b"");
        assert_eq!(e.len, 0);
        assert_eq!(e.mw_ss, 0.0);
        assert_eq!(e.ext_ss, 0.0);
        assert_eq!(e.tm_nn, None);
        // lower case and U are read as DNA bases
        assert_eq!(dna_props(b"acgu").counts, [1, 1, 1, 1]);
    }

    #[test]
    fn homopolymer_weights_and_gc() {
        let a = dna_props(&vec![b'A'; 100]);
        assert_eq!(a.gc, 0.0);
        assert!((a.mw_ss - (100.0 * 313.21 - 61.96)).abs() < 1e-6);
        // the bottom strand of poly(A) is poly(T)
        assert!((a.mw_ds - (100.0 * 313.21 - 61.96 + 100.0 * 304.2 - 61.96)).abs() < 1e-6);
        assert!((a.ext_ss - 1_540_000.0).abs() < 1e-6);
        let g = dna_props(&vec![b'G'; 50]);
        assert_eq!(g.gc, 100.0);
        assert!((g.tm_wallace - 200.0).abs() < 1e-9);
    }

    #[test]
    fn nearest_neighbour_tm_matches_the_reference_values() {
        // values computed with the SantaLucia (1998) unified parameters at 50 mM Na+, 0.25 µM strands
        let t20 = tm_nearest_neighbor(b"ACGTACGTACGTACGTACGT").unwrap();
        assert!((t20 - 54.22).abs() < 0.05, "{}", t20);
        let t28 = tm_nearest_neighbor(b"CGTTCCAAAGATGTGGGCATGAGCTTAC").unwrap();
        assert!((t28 - 61.87).abs() < 0.05, "{}", t28);
        // longer, GC-richer duplexes melt higher than short AT-rich ones
        let short_at = tm_nearest_neighbor(b"ATATATATAT").unwrap();
        let long_gc = tm_nearest_neighbor(b"GCGCGCGCGCGCGCGCGCGCGCGCGCGCGC").unwrap();
        assert!(short_at < t20 && t20 < long_gc, "{} {} {}", short_at, t20, long_gc);
        // lower case and non-DNA letters are tolerated; too short gives None
        assert_eq!(tm_nearest_neighbor(b"acgtacgtacgtacgtacgt"), Some(t20));
        assert_eq!(tm_nearest_neighbor(b"A"), None);
        assert_eq!(tm_nearest_neighbor(b""), None);
        // a self-complementary duplex is corrected for symmetry (palindrome melts slightly lower)
        assert!(tm_nearest_neighbor(b"GAATTC").is_some());
    }

    #[test]
    fn protein_weight_pi_charge_and_extinction() {
        // single alanine: residue + water
        let a = protein_props(b"A");
        assert_eq!(a.len, 1);
        assert!((a.mw - (71.0788 + 18.01528)).abs() < 1e-6);
        assert!((a.pi - 6.1).abs() < 1e-3, "pI {}", a.pi); // (pKa N-term 8.6 + C-term 3.6) / 2
        assert!((a.charge_ph7 - (1.0 / (1.0 + 10f64.powf(-1.6)) - 1.0 / (1.0 + 10f64.powf(-3.4)))).abs() < 1e-9);
        // lysine: two basic groups (8.6, 10.8) pair with the acidic C-terminus (3.6) → pI 9.7
        let k = protein_props(b"K");
        assert!((k.pi - 9.7).abs() < 1e-3, "pI {}", k.pi);
        assert!(k.charge_ph7 > 0.9);
        // aspartate: two acidic groups (3.9, 3.6) → pI 3.75
        let d = protein_props(b"D");
        assert!((d.pi - 3.75).abs() < 1e-3, "pI {}", d.pi);
        assert!(d.charge_ph7 < -0.9);
        // tryptophan and tyrosine absorb at 280 nm; a cysteine pair adds a cystine
        assert_eq!(protein_props(b"WWY").ext280_reduced, 2.0 * 5500.0 + 1490.0);
        assert_eq!(protein_props(b"CC").ext280_reduced, 0.0);
        assert_eq!(protein_props(b"CC").ext280_oxidized, 125.0);
        assert_eq!(protein_props(b"CCC").ext280_oxidized, 125.0);
        // MW of Met-Lys = 131.1926 + 128.1741 + water
        assert!((protein_props(b"MK").mw - (131.1926 + 128.1741 + 18.01528)).abs() < 1e-6);
    }

    #[test]
    fn protein_hydropathy_aliphatic_index_and_ignored_letters() {
        let p = protein_props(b"AK");
        assert!((p.gravy - (1.8 - 3.9) / 2.0).abs() < 1e-9);
        // AI = 100·(A + 2.9·V + 3.9·(I + L)) / N
        let q = protein_props(b"AVIL");
        assert!((q.aliphatic - 100.0 * (1.0 + 2.9 + 3.9 + 3.9) / 4.0).abs() < 1e-9);
        // stop codons, digits and spaces are ignored; unknown letters are counted separately
        let r = protein_props(b"MK* 12XB");
        assert_eq!(r.len, 2);
        assert_eq!(r.counts[aa_index(b'M').unwrap()], 1);
        assert_eq!(r.counts[aa_index(b'K').unwrap()], 1);
        assert_eq!(r.other, 2); // X and B are not standard amino acids
        assert_eq!(protein_props(b"").len, 0);
        assert_eq!(protein_props(b"").mw, 0.0);
    }

    #[test]
    fn gfp_protein_properties_are_plausible() {
        // GFP: 238 aa, ~26.9 kDa, acidic (pI ~ 5.5–6.0), GRAVY slightly negative
        let gfp = b"MSKGEELFTGVVPILVELDGDVNGHKFSVSGEGEGDATYGKLTLKFICTTGKLPVPWPTLVTTFGYGLMCFARYPDHMKQHDFFKSAMPEGYVQERTIFFKDDGNYKTRAEVKFEGDTLVNRIELKGIDFKEDGNILGHKLEYNYNSHNVYITADKQKNGIKANFKIRHNIEDGSVQLADHYQQNTPIGDGPVLLPDNHYLSTQSALSKDPNEKRDHMVLLEFVTAAGITLGMDELYK";
        let p = protein_props(gfp);
        assert_eq!(p.len, 238);
        assert_eq!(p.other, 0);
        assert!((p.mw - 26775.0).abs() < 40.0, "MW {}", p.mw);
        assert!(p.pi > 5.0 && p.pi < 6.3, "pI {}", p.pi);
        assert!(p.charge_ph7 < -3.0 && p.charge_ph7 > -12.0, "charge {}", p.charge_ph7);
        assert!(p.gravy < 0.0 && p.gravy > -0.6, "gravy {}", p.gravy);
        assert!(p.ext280_reduced > 15000.0 && p.ext280_reduced < 30000.0, "ext {}", p.ext280_reduced);
        let sum: usize = p.counts.iter().sum();
        assert_eq!(sum, 238);
        // the 20 composition rows are alphabetical by one-letter code
        let mut sorted = AMINO_ACIDS;
        sorted.sort_by_key(|a| a.0);
        assert_eq!(sorted, AMINO_ACIDS);
    }
}
