//! Local protein property calculations (the ExPASy ProtParam set: molecular weight, theoretical
//! pI, extinction coefficient, aliphatic index, GRAVY, amino-acid and atomic composition) plus a
//! simple motif search — everything runs locally, no network access needed.

/// The twenty standard amino acids in the order used by ExPASy tables.
pub const AA_ORDER: [char; 20] = ['A', 'R', 'N', 'D', 'C', 'Q', 'E', 'G', 'H', 'I', 'L', 'K', 'M', 'F', 'P', 'S', 'T', 'W', 'Y', 'V'];

/// Average residue masses in Da (ExPASy ProtParam values; a free amino acid is residue + H2O).
fn residue_mass(aa: char) -> Option<f64> {
    Some(match aa {
        'A' => 71.0788,
        'R' => 156.1875,
        'N' => 114.1038,
        'D' => 115.0886,
        'C' => 103.1388,
        'Q' => 128.1307,
        'E' => 129.1155,
        'G' => 57.0519,
        'H' => 137.1411,
        'I' => 113.1594,
        'L' => 113.1594,
        'K' => 128.1741,
        'M' => 131.1926,
        'F' => 147.1766,
        'P' => 97.1167,
        'S' => 87.0782,
        'T' => 101.1051,
        'W' => 186.2132,
        'Y' => 163.1760,
        'V' => 99.1326,
        _ => return None,
    })
}

/// Residue formulas (atoms of C, H, N, O, S) — ExPASy atomic composition table.
fn residue_atoms(aa: char) -> Option<[u32; 5]> {
    Some(match aa {
        'A' => [3, 5, 1, 1, 0],
        'R' => [6, 12, 4, 1, 0],
        'N' => [4, 6, 2, 2, 0],
        'D' => [4, 5, 1, 3, 0],
        'C' => [3, 5, 1, 1, 1],
        'Q' => [5, 8, 2, 2, 0],
        'E' => [5, 7, 1, 3, 0],
        'G' => [2, 3, 1, 1, 0],
        'H' => [6, 7, 3, 1, 0],
        'I' | 'L' => [6, 11, 1, 1, 0],
        'K' => [6, 12, 2, 1, 0],
        'M' => [5, 9, 1, 1, 1],
        'F' => [9, 9, 1, 1, 0],
        'P' => [5, 7, 1, 1, 0],
        'S' => [3, 5, 1, 2, 0],
        'T' => [4, 7, 1, 2, 0],
        'W' => [11, 10, 2, 1, 0],
        'Y' => [9, 9, 1, 2, 0],
        'V' => [5, 9, 1, 1, 0],
        _ => return None,
    })
}

/// Kyte–Doolittle hydropathy value (used for GRAVY).
fn kyte_doolittle(aa: char) -> Option<f64> {
    Some(match aa {
        'A' => 1.8,
        'R' => -4.5,
        'N' => -3.5,
        'D' => -3.5,
        'C' => 2.5,
        'Q' => -3.5,
        'E' => -3.5,
        'G' => -0.4,
        'H' => -3.2,
        'I' => 4.5,
        'L' => 3.8,
        'K' => -3.9,
        'M' => 1.9,
        'F' => 2.8,
        'P' => -1.6,
        'S' => -0.8,
        'T' => -0.7,
        'W' => -0.9,
        'Y' => -1.3,
        'V' => 4.2,
        _ => return None,
    })
}

/// Keep only the letters of a protein sequence (upper case); stops (`*`) and whitespace are dropped.
pub fn clean_protein(text: &str) -> String {
    text.chars().filter(|c| c.is_ascii_alphabetic()).map(|c| c.to_ascii_uppercase()).collect()
}

/// Molecular weight in Da (average masses + one H2O).
pub fn molecular_weight(seq: &str) -> f64 {
    let s = clean_protein(seq);
    let sum: f64 = s.chars().filter_map(residue_mass).sum();
    if s.is_empty() {
        0.0
    } else {
        sum + 18.01524
    }
}

/// Number of each amino acid (A R N D C Q E G H I L K M F P S T W Y V).
pub fn aa_counts(seq: &str) -> [usize; 20] {
    let s = clean_protein(seq);
    let mut counts = [0usize; 20];
    for c in s.chars() {
        if let Some(i) = AA_ORDER.iter().position(|&a| a == c) {
            counts[i] += 1;
        }
    }
    counts
}

// Bjellqvist pKa values as used by ExPASy ProtParam.
const PKA_CTERM: f64 = 3.55;
const PKA_NTERM: f64 = 7.50;
const PKA_D: f64 = 4.05;
const PKA_E: f64 = 4.45;
const PKA_C: f64 = 9.00;
const PKA_Y: f64 = 10.00;
const PKA_H: f64 = 5.98;
const PKA_K: f64 = 10.00;
const PKA_R: f64 = 12.00;

fn pos_term(pka: f64, ph: f64) -> f64 {
    1.0 / (1.0 + 10f64.powf(ph - pka))
}
fn neg_term(pka: f64, ph: f64) -> f64 {
    1.0 / (1.0 + 10f64.powf(pka - ph))
}

/// Net charge of the protein at a given pH (Bjellqvist pKa set, like ExPASy).
pub fn net_charge(seq: &str, ph: f64) -> f64 {
    let s = clean_protein(seq);
    if s.is_empty() {
        return 0.0;
    }
    let mut q = pos_term(PKA_NTERM, ph) - neg_term(PKA_CTERM, ph);
    for c in s.chars() {
        q += match c {
            'D' => -neg_term(PKA_D, ph),
            'E' => -neg_term(PKA_E, ph),
            'C' => -neg_term(PKA_C, ph),
            'Y' => -neg_term(PKA_Y, ph),
            'H' => pos_term(PKA_H, ph),
            'K' => pos_term(PKA_K, ph),
            'R' => pos_term(PKA_R, ph),
            _ => 0.0,
        };
    }
    q
}

/// Theoretical isoelectric point: the pH at which the net charge is zero.
pub fn theoretical_pi(seq: &str) -> f64 {
    let s = clean_protein(seq);
    if s.is_empty() {
        return 0.0;
    }
    let (mut lo, mut hi) = (0.0f64, 14.0f64);
    for _ in 0..60 {
        let mid = (lo + hi) / 2.0;
        if net_charge(&s, mid) > 0.0 {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    ((lo + hi) / 2.0 * 100.0).round() / 100.0
}

/// Molar extinction coefficient at 280 nm (M⁻¹ cm⁻¹): (reduced, oxidized with cystines).
/// Trp 5500, Tyr 1490, cystine 125.
pub fn extinction_coefficient(seq: &str) -> (f64, f64) {
    let s = clean_protein(seq);
    let w = s.chars().filter(|&c| c == 'W').count() as f64;
    let y = s.chars().filter(|&c| c == 'Y').count() as f64;
    let cys = s.chars().filter(|&c| c == 'C').count() as f64;
    let reduced = w * 5500.0 + y * 1490.0;
    let oxidized = reduced + (cys / 2.0).floor() * 125.0;
    (reduced, oxidized)
}

/// Absorbance of a 0.1 % (1 g/L) solution at 280 nm: A = extinction / molecular weight.
pub fn absorbance_01(seq: &str, extinction: f64) -> f64 {
    let mw = molecular_weight(seq);
    if mw > 0.0 {
        extinction / mw
    } else {
        0.0
    }
}

/// Aliphatic index (Ikai): 100·(A% + 2.9·V% + 3.9·(I% + L%)) with mole percentages.
pub fn aliphatic_index(seq: &str) -> f64 {
    let s = clean_protein(seq);
    let n = s.chars().count();
    if n == 0 {
        return 0.0;
    }
    let count = |c: char| s.chars().filter(|&x| x == c).count() as f64;
    let pct = |c: char| count(c) * 100.0 / n as f64;
    pct('A') + 2.9 * pct('V') + 3.9 * (pct('I') + pct('L'))
}

/// Grand average of hydropathicity (GRAVY): mean Kyte–Doolittle value.
pub fn gravy(seq: &str) -> f64 {
    let s = clean_protein(seq);
    let n = s.chars().count();
    if n == 0 {
        return 0.0;
    }
    let sum: f64 = s.chars().filter_map(kyte_doolittle).sum();
    sum / n as f64
}

/// Atomic composition: (C, H, N, O, S) including the terminal H2O.
pub fn atomic_composition(seq: &str) -> [u32; 5] {
    let s = clean_protein(seq);
    let mut atoms = [0u32; 5];
    for c in s.chars() {
        if let Some(a) = residue_atoms(c) {
            for i in 0..5 {
                atoms[i] += a[i];
            }
        }
    }
    if !s.is_empty() {
        atoms[1] += 2; // H2O
        atoms[3] += 1;
    }
    atoms
}

/// Formula string like `C1234H1902N340O380S12`.
pub fn molecular_formula(seq: &str) -> String {
    let a = atomic_composition(seq);
    if a[4] > 0 {
        format!("C{}H{}N{}O{}S{}", a[0], a[1], a[2], a[3], a[4])
    } else {
        format!("C{}H{}N{}O{}", a[0], a[1], a[2], a[3])
    }
}

/// All ExPASy-style properties of a protein at once.
#[derive(Clone, Debug, PartialEq)]
pub struct ProtProps {
    pub len: usize,
    pub mw: f64,
    pub pi: f64,
    pub charge_ph7: f64,
    pub extinction_reduced: f64,
    pub extinction_oxidized: f64,
    pub a280_01_reduced: f64,
    pub a280_01_oxidized: f64,
    pub aliphatic: f64,
    pub gravy: f64,
    /// (amino acid, count) for all twenty residues.
    pub counts: Vec<(char, usize)>,
    pub atoms: [u32; 5],
    pub formula: String,
}

pub fn compute(seq: &str) -> ProtProps {
    let s = clean_protein(seq);
    let counts = aa_counts(&s);
    let (ext_red, ext_ox) = extinction_coefficient(&s);
    ProtProps {
        len: s.chars().count(),
        mw: molecular_weight(&s),
        pi: theoretical_pi(&s),
        charge_ph7: net_charge(&s, 7.0),
        extinction_reduced: ext_red,
        extinction_oxidized: ext_ox,
        a280_01_reduced: absorbance_01(&s, ext_red),
        a280_01_oxidized: absorbance_01(&s, ext_ox),
        aliphatic: aliphatic_index(&s),
        gravy: gravy(&s),
        counts: AA_ORDER.iter().copied().zip(counts.iter().copied()).collect(),
        atoms: atomic_composition(&s),
        formula: molecular_formula(&s),
    }
}

/// Find a motif (plain letters, or `X` as a wildcard for any residue) in a protein sequence.
/// Returns 0-based start positions.
pub fn find_motif(seq: &str, pattern: &str) -> Vec<usize> {
    let s: Vec<char> = clean_protein(seq).chars().collect();
    let p: Vec<char> = clean_protein(pattern).chars().collect();
    let mut out = Vec::new();
    if p.is_empty() || p.len() > s.len() {
        return out;
    }
    for i in 0..=s.len() - p.len() {
        if p.iter().enumerate().all(|(k, &pc)| pc == 'X' || pc == s[i + k]) {
            out.push(i);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    // A 20-residue test peptide: ACDEFGHIKLMNPQRSTVWY (one of each amino acid).
    const ALL: &str = "ACDEFGHIKLMNPQRSTVWY";

    #[test]
    fn molecular_weight_sums_residues_plus_water() {
        // one of each residue + H2O
        let expect: f64 = [
            71.0788, 156.1875, 114.1038, 115.0886, 103.1388, 128.1307, 129.1155, 57.0519, 137.1411, 113.1594, 113.1594, 128.1741, 131.1926, 147.1766, 97.1167,
            87.0782, 101.1051, 186.2132, 163.1760, 99.1326,
        ]
        .iter()
        .sum::<f64>()
            + 18.01524;
        assert!((molecular_weight(ALL) - expect).abs() < 1e-3, "{} vs {}", molecular_weight(ALL), expect);
        // GFP (238 aa, ExPASy: 26 870 Da) starts MSKGEELFTGVVPILVELDGDVNGHKFSVSGEGEGDATYGKLTLK...
        let gfp = "MSKGEELFTGVVPILVELDGDVNGHKFSVSGEGEGDATYGKLTLKFICTTGKLPVPWPTLVTTFSYGVQCFSRYPDHMKQHDFFKSAMPEGYVQERTIFFKDDGNYKTRAEVKFEGDTLVNRIELKGIDFKEDGNILGHKLEYNFNSHNVYITADKQKNGIKANFKIRHNIEDGSVQLADHYQQNTPIGDGPVLLPDNHYLSTQSALSKDPNEKRDHMVLLEFVTAAGITHGMDELYK";
        let mw = molecular_weight(gfp);
        assert!((mw - 26870.0).abs() < 80.0, "GFP MW {}", mw);
        assert_eq!(clean_protein("ac def\n*"), "ACDEF");
        assert_eq!(molecular_weight(""), 0.0);
    }

    #[test]
    fn composition_and_atoms() {
        let c = aa_counts(ALL);
        assert!(c.iter().all(|&n| n == 1), "{:?}", c);
        let atoms = atomic_composition(ALL);
        // sum residue formulas + H2O: computed independently for a short peptide GA = C5H10N2O3
        let ga = atomic_composition("GA");
        // G C2H3NO + A C3H5NO + H2O = C5 H10 N2 O3
        assert_eq!(ga, [5, 10, 2, 3, 0]);
        assert!(atoms[0] > 50 && atoms[1] > 50 && atoms[2] > 20 && atoms[4] == 2);
        assert_eq!(molecular_formula("GA"), "C5H10N2O3");
    }

    #[test]
    fn charge_and_pi_follow_the_bjellqvist_model() {
        // at very low pH everything is protonated, at very high pH deprotonated
        assert!(net_charge(ALL, 1.0) > 1.5);
        assert!(net_charge(ALL, 13.0) < -2.5);
        assert!(net_charge(ALL, theoretical_pi(ALL)).abs() < 1e-2);
        // a poly-lysine peptide is basic (high pI), poly-glutamate acidic (low pI)
        let poly_k = "KKKKKKKKKK";
        let poly_e = "EEEEEEEEEE";
        assert!(theoretical_pi(poly_k) > 9.0, "pI poly-K {}", theoretical_pi(poly_k));
        assert!(theoretical_pi(poly_e) < 4.5, "pI poly-E {}", theoretical_pi(poly_e));
        assert!(net_charge(poly_k, 7.0) > 5.0 && net_charge(poly_e, 7.0) < -5.0);
        // a neutral-ish peptide: charge at pH 7 is within a small window
        assert!(net_charge("AGAGAGAGAG", 7.0).abs() < 0.3);
        assert_eq!(net_charge("", 7.0), 0.0);
        assert_eq!(theoretical_pi(""), 0.0);
    }

    #[test]
    fn extinction_aliphatic_gravy_and_motif_search() {
        // W 5500 + Y 1490 = 6990; one C → cystine needs 2 Cys, so oxidized also 6990
        assert_eq!(extinction_coefficient("AWY"), (6990.0, 6990.0));
        assert_eq!(extinction_coefficient("AWYCC"), (6990.0, 6990.0 + 125.0));
        assert!(absorbance_01("AWY", 6990.0) > 9.0);
        // poly-alanine: aliphatic index 100, GRAVY 1.8
        assert!((aliphatic_index("AAAA") - 100.0).abs() < 1e-9);
        assert!((gravy("AAAA") - 1.8).abs() < 1e-9);
        assert!(gravy("DDDD") < -3.0);
        // aliphatic index of A V I L: 100*(25 + 2.9*25 + 3.9*50) = 100*(25+72.5+195) = 292.5
        assert!((aliphatic_index("AVIL") - 292.5).abs() < 1e-6);
        // motif search with wildcard
        assert_eq!(find_motif("ACDEFGHIKLACDE", "CDE"), vec![1, 11]);
        assert_eq!(find_motif("ACDEFGHIKLACDE", "XDE"), vec![1, 11]);
        assert_eq!(find_motif("ACDEFGHIKLACDE", "KLX"), vec![8]);
        assert_eq!(find_motif("ACDEFGHIKLACDE", "W"), Vec::<usize>::new());
        assert_eq!(find_motif("ACDE", ""), Vec::<usize>::new());
        let p = compute("MKTAYIAKQRQISFVKSHFSRQLEERLGLIEVQAPILSRVGDGTQDNLSGAEKAVQVKVKALPDAQFEVVHSLAKWKRQQ");
        assert_eq!(p.len, 80);
        assert!(p.mw > 8000.0 && p.mw < 9500.0);
        assert_eq!(p.counts.len(), 20);
        assert_eq!(p.counts.iter().map(|(_, n)| n).sum::<usize>(), p.len);
        assert_eq!(p.formula, molecular_formula("MKTAYIAKQRQISFVKSHFSRQLEERLGLIEVQAPILSRVGDGTQDNLSGAEKAVQVKVKALPDAQFEVVHSLAKWKRQQ"));
    }
}
