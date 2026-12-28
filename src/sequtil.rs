//! Low-level nucleotide / protein sequence utilities.

use std::collections::HashMap;

/// Complement a single IUPAC nucleotide code.
pub fn complement_base(b: u8) -> u8 {
    match b.to_ascii_uppercase() {
        b'A' => b'T',
        b'T' => b'A',
        b'U' => b'A',
        b'C' => b'G',
        b'G' => b'C',
        b'R' => b'Y',
        b'Y' => b'R',
        b'S' => b'S',
        b'W' => b'W',
        b'K' => b'M',
        b'M' => b'K',
        b'B' => b'V',
        b'V' => b'B',
        b'D' => b'H',
        b'H' => b'D',
        b'N' => b'N',
        other => other,
    }
}

/// Reverse complement of a sequence of bases.
pub fn revcomp(seq: &[u8]) -> Vec<u8> {
    seq.iter().rev().map(|&b| complement_base(b)).collect()
}

/// Reverse complement of a string.
pub fn revcomp_str(s: &str) -> String {
    let v: Vec<u8> = s.bytes().map(|b| b.to_ascii_uppercase()).collect();
    String::from_utf8(revcomp(&v)).unwrap_or_default()
}

/// Complement of a string (no reversal).
pub fn complement_str(s: &str) -> String {
    s.bytes()
        .map(|b| complement_base(b.to_ascii_uppercase()) as char)
        .collect()
}

/// Clean raw sequence text into uppercase sequence letters (strips whitespace, digits, punctuation).
pub fn clean_seq_text(text: &str) -> Vec<u8> {
    text.bytes()
        .map(|b| b.to_ascii_uppercase())
        .filter(|b| matches!(b, b'A' | b'C' | b'G' | b'T' | b'U' | b'R' | b'Y' | b'S' | b'W' | b'K' | b'M' | b'B' | b'D' | b'H' | b'V' | b'N'))
        .collect()
}

/// True if every character is a plain A/C/G/T/U base.
pub fn is_plain_bases(seq: &[u8]) -> bool {
    seq.iter().all(|b| matches!(b, b'A' | b'C' | b'G' | b'T' | b'U'))
}

/// GC content as a percentage (0..100).
pub fn gc_content(seq: &[u8]) -> f64 {
    if seq.is_empty() {
        return 0.0;
    }
    let gc = seq
        .iter()
        .filter(|&&b| matches!(b.to_ascii_uppercase(), b'G' | b'C' | b'S'))
        .count();
    gc as f64 * 100.0 / seq.len() as f64
}

/// Unified nearest-neighbour parameters (SantaLucia 1998): enthalpy (kcal/mol) and entropy
/// (cal/mol/K) of a perfect duplex — initiation, the stacks of `s` and the terminal AT penalties.
/// `s` must be non-empty, upper-case and made of A, C, G and T only.
fn nn_terms(s: &[u8]) -> (f64, f64) {
    let n = s.len();
    let nn: HashMap<&[u8], (f64, f64)> = {
        let mut m = HashMap::new();
        m.insert(&b"AA"[..], (-7.9, -22.2));
        m.insert(&b"TT"[..], (-7.9, -22.2));
        m.insert(&b"AT"[..], (-7.2, -20.4));
        m.insert(&b"TA"[..], (-7.2, -21.3));
        m.insert(&b"CA"[..], (-8.5, -22.7));
        m.insert(&b"TG"[..], (-8.5, -22.7));
        m.insert(&b"GT"[..], (-8.4, -22.4));
        m.insert(&b"AC"[..], (-8.4, -22.4));
        m.insert(&b"CT"[..], (-7.8, -21.0));
        m.insert(&b"AG"[..], (-7.8, -21.0));
        m.insert(&b"GA"[..], (-8.2, -22.2));
        m.insert(&b"TC"[..], (-8.2, -22.2));
        m.insert(&b"CG"[..], (-10.6, -27.2));
        m.insert(&b"GC"[..], (-9.8, -24.4));
        m.insert(&b"GG"[..], (-8.0, -19.9));
        m.insert(&b"CC"[..], (-8.0, -19.9));
        m
    };
    let mut dh = 0.2; // initiation
    let mut ds = -5.7;
    for w in s.windows(2) {
        if let Some(&(h, e)) = nn.get(w) {
            dh += h;
            ds += e;
        } else {
            // ambiguous base: approximate with AT
            dh += -7.2;
            ds += -20.4;
        }
    }
    // terminal AT penalty
    if matches!(s[0], b'A' | b'T') {
        dh += 2.2;
        ds += 6.9;
    }
    if matches!(s[n - 1], b'A' | b'T') {
        dh += 2.2;
        ds += 6.9;
    }
    (dh, ds)
}

/// Approximate free energy of a perfect duplex at 37 °C in kcal/mol, from the same SantaLucia
/// 1998 unified nearest-neighbour terms as [`tm_nn`] (1 M Na+ standard state, no salt correction).
/// Negative values mean a favourable duplex; every stack adds roughly −1 to −2.5 kcal/mol.
pub fn duplex_dg37(seq: &[u8]) -> f64 {
    let s: Vec<u8> = seq
        .iter()
        .map(|b| b.to_ascii_uppercase())
        .filter(|b| matches!(b, b'A' | b'C' | b'G' | b'T'))
        .collect();
    if s.is_empty() {
        return 0.0;
    }
    let (dh, ds) = nn_terms(&s);
    dh - 310.15 * ds / 1000.0
}

/// Melting temperature estimate (nearest-neighbour, SantaLucia 1998 unified parameters).
/// `na_mm` sodium concentration in mM (default 50), `primer_nm` strand concentration in nM (default 250).
pub fn tm_nn(seq: &[u8], na_mm: f64, primer_nm: f64) -> f64 {
    let s: Vec<u8> = seq
        .iter()
        .map(|b| b.to_ascii_uppercase())
        .filter(|b| matches!(b, b'A' | b'C' | b'G' | b'T'))
        .collect();
    let n = s.len();
    if n == 0 {
        return 0.0;
    }
    if n < 8 {
        // Too short for NN reliably; use Wallace-ish estimate.
        let gc = gc_content(&s);
        return 2.0 * (n as f64 - gc * n as f64 / 100.0) + 4.0 * (gc * n as f64 / 100.0);
    }
    let (dh, ds) = nn_terms(&s);
    let r = 1.987;
    let ct = primer_nm * 1e-9;
    let salt_corr = 16.6 * (na_mm / 1000.0).max(1e-6).log10();
    let denom = ds + r * (ct / 4.0).ln();
    if denom == 0.0 {
        return 0.0;
    }
    let tm = (dh * 1000.0) / denom - 273.15 + salt_corr;
    tm
}

/// Upper-case A/C/G/T bases of a sequence (other characters, such as ambiguous codes, are skipped).
fn clean_bases(seq: &[u8]) -> Vec<u8> {
    seq.iter().map(|b| b.to_ascii_uppercase()).filter(|b| matches!(b, b'A' | b'C' | b'G' | b'T')).collect()
}

/// Wallace rule Tm = 2(A+T) + 4(G+C), °C (only meaningful for short oligomers).
pub fn tm_wallace(seq: &[u8]) -> f64 {
    let s = clean_bases(seq);
    if s.is_empty() {
        return 0.0;
    }
    let gc = s.iter().filter(|&&b| b == b'G' || b == b'C').count() as f64;
    2.0 * (s.len() as f64 - gc) + 4.0 * gc
}

/// GC-content Tm estimate: 81.5 + 16.6·log10[Na⁺] + 0.41·GC% − 675/N (Marmur & Doty 1962;
/// Schildkraut & Lifson 1965; Chester & Marshak 1993).
pub fn tm_gc(seq: &[u8], na_mm: f64) -> f64 {
    let s = clean_bases(seq);
    let n = s.len();
    if n == 0 {
        return 0.0;
    }
    81.5 + 16.6 * (na_mm / 1000.0).max(1e-6).log10() + 0.41 * gc_content(&s) - 675.0 / n as f64
}

/// Nearest-neighbour Tm with the length-dependent salt correction 0.368·(N−1)·ln[Na⁺] (SantaLucia
/// 1998 unified parameters, the default salt correction of Biopython's `Tm_NN`). A
/// self-complementary sequence gets the symmetry entropy correction (−1.4 cal/mol/K); sequences
/// shorter than 8 bases use the Wallace rule.
pub fn tm_nn_salt_ln(seq: &[u8], na_mm: f64, primer_nm: f64) -> f64 {
    let s = clean_bases(seq);
    let n = s.len();
    if n == 0 {
        return 0.0;
    }
    if n < 8 {
        return tm_wallace(&s);
    }
    let (dh, mut ds) = nn_terms(&s);
    if revcomp(&s) == s {
        ds -= 1.4;
    }
    ds += 0.368 * (n as f64 - 1.0) * (na_mm / 1000.0).max(1e-6).ln();
    let r = 1.987;
    let ct = primer_nm * 1e-9;
    let denom = ds + r * (ct / 4.0).ln();
    if denom == 0.0 {
        return 0.0;
    }
    (dh * 1000.0) / denom - 273.15
}

/// Nearest-neighbour stack parameters (ΔH kcal/mol, ΔS cal/(mol·K)) of Breslauer et al. (1986),
/// keyed by the top-strand dinucleotide (the `DNA_NN1` table of Biopython).
fn breslauer_stack(a: u8, b: u8) -> (f64, f64) {
    match (a, b) {
        (b'A', b'A') | (b'T', b'T') => (-9.1, -24.0),
        (b'A', b'T') => (-8.6, -23.9),
        (b'T', b'A') => (-6.0, -16.9),
        (b'C', b'A') | (b'T', b'G') => (-5.8, -12.9),
        (b'G', b'T') | (b'A', b'C') => (-6.5, -17.3),
        (b'C', b'T') | (b'A', b'G') => (-7.8, -20.8),
        (b'G', b'A') | (b'T', b'C') => (-5.6, -13.5),
        (b'C', b'G') => (-11.9, -27.8),
        (b'G', b'C') => (-11.1, -26.7),
        _ => (-11.0, -26.6), // GG / CC
    }
}

/// Nearest-neighbour Tm with the Breslauer et al. (1986) stack parameters, the initiation entropy
/// of duplexes with at least one G·C pair (−16.8, or −20.1 for all-A/T) and the 16.6·log10[Na⁺]
/// salt correction. A self-complementary sequence gets the symmetry correction (−1.3 cal/mol/K);
/// sequences shorter than 8 bases use the Wallace rule.
pub fn tm_breslauer(seq: &[u8], na_mm: f64, primer_nm: f64) -> f64 {
    let s = clean_bases(seq);
    let n = s.len();
    if n == 0 {
        return 0.0;
    }
    if n < 8 {
        return tm_wallace(&s);
    }
    let mut dh = 0.0;
    let mut ds = if s.iter().any(|&b| b == b'G' || b == b'C') { -16.8 } else { -20.1 };
    for w in s.windows(2) {
        let (h, e) = breslauer_stack(w[0], w[1]);
        dh += h;
        ds += e;
    }
    if revcomp(&s) == s {
        ds -= 1.3;
    }
    let r = 1.987;
    let ct = primer_nm * 1e-9;
    let denom = ds + r * (ct / 4.0).ln();
    if denom == 0.0 {
        return 0.0;
    }
    (dh * 1000.0) / denom - 273.15 + 16.6 * (na_mm / 1000.0).max(1e-6).log10()
}

/// Melting-temperature model used for primer Tm values throughout GeneCraft (50 mM Na⁺,
/// 250 nM oligo). Chosen in Preferences → Primers; `settings.tm_model` stores its code.
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum TmModel {
    /// SantaLucia 1998 unified nearest-neighbour parameters with the 16.6·log10[Na⁺] salt correction (GeneCraft's default).
    #[default]
    SantaLucia = 0,
    /// SantaLucia 1998 nearest-neighbour parameters with the 0.368·(N−1)·ln[Na⁺] salt correction.
    SantaLuciaSaltLn = 1,
    /// Breslauer et al. 1986 nearest-neighbour parameters with the 16.6·log10[Na⁺] salt correction.
    Breslauer = 2,
    /// GC-content formula: 81.5 + 16.6·log10[Na⁺] + 0.41·GC% − 675/N.
    GcContent = 3,
    /// Wallace rule: 2(A+T) + 4(G+C) — short oligomers only.
    Wallace = 4,
}

impl TmModel {
    pub const ALL: [TmModel; 5] = [TmModel::SantaLucia, TmModel::SantaLuciaSaltLn, TmModel::Breslauer, TmModel::GcContent, TmModel::Wallace];

    /// Stable code stored in the settings.
    pub fn code(self) -> &'static str {
        match self {
            TmModel::SantaLucia => "santalucia",
            TmModel::SantaLuciaSaltLn => "santalucia_ln",
            TmModel::Breslauer => "breslauer86",
            TmModel::GcContent => "gc",
            TmModel::Wallace => "wallace",
        }
    }

    /// Accepts the stable codes and a few aliases, case-insensitively.
    pub fn from_code(code: &str) -> Option<TmModel> {
        let c = code.trim().to_ascii_lowercase().replace(['-', ' '], "_");
        match c.as_str() {
            "santalucia" | "santalucia1998" | "santalucia_1998" | "nn" => Some(TmModel::SantaLucia),
            "santalucia_ln" | "santalucia_salt_ln" | "nn_ln" => Some(TmModel::SantaLuciaSaltLn),
            "breslauer86" | "breslauer" | "breslauer_1986" => Some(TmModel::Breslauer),
            "gc" | "gc_content" => Some(TmModel::GcContent),
            "wallace" => Some(TmModel::Wallace),
            _ => None,
        }
    }

    /// Name shown in the interface.
    pub fn label(self) -> &'static str {
        match self {
            TmModel::SantaLucia => crate::i18n::t("SantaLucia 1998 (16.6·log[Na⁺])"),
            TmModel::SantaLuciaSaltLn => crate::i18n::t("SantaLucia 1998 (0.368·(N−1)·ln[Na⁺])"),
            TmModel::Breslauer => crate::i18n::t("Breslauer 1986"),
            TmModel::GcContent => crate::i18n::t("GC content formula"),
            TmModel::Wallace => crate::i18n::t("Wallace rule"),
        }
    }

    /// One-line explanation of the model (a hint in Preferences).
    pub fn hint(self) -> &'static str {
        match self {
            TmModel::SantaLucia => crate::i18n::t("Nearest-neighbour duplex thermodynamics (unified 1998 parameters) with the classical 16.6·log10[Na⁺] salt correction — GeneCraft's default."),
            TmModel::SantaLuciaSaltLn => crate::i18n::t("The same nearest-neighbour parameters with the length-dependent 0.368·(N−1)·ln[Na⁺] salt correction (Biopython's default)."),
            TmModel::Breslauer => crate::i18n::t("The original 1986 nearest-neighbour enthalpy and entropy parameters with the 16.6·log10[Na⁺] salt correction."),
            TmModel::GcContent => crate::i18n::t("Tm = 81.5 + 16.6·log10[Na⁺] + 0.41·GC% − 675/N — a quick estimate from length and GC content."),
            TmModel::Wallace => crate::i18n::t("Tm = 2(A+T) + 4(G+C) — only meaningful for short oligomers (about 15 bases or fewer)."),
        }
    }

    /// Tm (°C) of `seq` by this model at `na_mm` mM Na⁺ and `primer_nm` nM oligo.
    pub fn tm(self, seq: &[u8], na_mm: f64, primer_nm: f64) -> f64 {
        match self {
            TmModel::SantaLucia => tm_nn(seq, na_mm, primer_nm),
            TmModel::SantaLuciaSaltLn => tm_nn_salt_ln(seq, na_mm, primer_nm),
            TmModel::Breslauer => tm_breslauer(seq, na_mm, primer_nm),
            TmModel::GcContent => tm_gc(seq, na_mm),
            TmModel::Wallace => tm_wallace(seq),
        }
    }
}

use std::sync::atomic::{AtomicU8, Ordering};

static TM_MODEL: AtomicU8 = AtomicU8::new(0);

#[cfg(test)]
thread_local! {
    /// Test-only per-thread model override (`with_tm_model`), so a test can switch models
    /// without changing what tests running in parallel see.
    static TM_OVERRIDE: std::cell::Cell<Option<TmModel>> = const { std::cell::Cell::new(None) };
}

/// The Tm model currently selected (default [`TmModel::SantaLucia`]).
pub fn tm_model() -> TmModel {
    #[cfg(test)]
    if let Some(m) = TM_OVERRIDE.with(|c| c.get()) {
        return m;
    }
    match TM_MODEL.load(Ordering::Relaxed) {
        1 => TmModel::SantaLuciaSaltLn,
        2 => TmModel::Breslauer,
        3 => TmModel::GcContent,
        4 => TmModel::Wallace,
        _ => TmModel::SantaLucia,
    }
}

/// Select the Tm model for primer Tm values (the app saves it in the settings).
pub fn set_tm_model(m: TmModel) {
    #[cfg(test)]
    if TM_OVERRIDE.with(|c| c.get().is_some()) {
        TM_OVERRIDE.with(|c| c.set(Some(m)));
        return;
    }
    TM_MODEL.store(m as u8, Ordering::Relaxed);
}

/// Run `f` with the Tm model temporarily set to `m` on this thread (tests).
#[cfg(test)]
pub fn with_tm_model<R>(m: TmModel, f: impl FnOnce() -> R) -> R {
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            TM_OVERRIDE.with(|c| c.set(None));
        }
    }
    TM_OVERRIDE.with(|c| c.set(Some(m)));
    let _reset = Reset;
    f()
}

/// Default Tm (the selected model, 50 mM Na+, 250 nM oligo).
pub fn tm_default(seq: &[u8]) -> f64 {
    tm_model().tm(seq, 50.0, 250.0)
}

/// Translate DNA with the standard genetic code starting at `frame` (0,1,2) until a stop codon or end.
pub fn translate_frame(seq: &[u8], frame: usize) -> String {
    let mut out = String::new();
    let mut i = frame;
    while i + 3 <= seq.len() {
        let codon = [
            seq[i].to_ascii_uppercase(),
            seq[i + 1].to_ascii_uppercase(),
            seq[i + 2].to_ascii_uppercase(),
        ];
        out.push(codon_aa(codon));
        i += 3;
    }
    out
}

/// Translate entire sequence including internal stops and trailing stop.
pub fn translate_all(seq: &[u8], frame: usize) -> String {
    translate_frame(seq, frame)
}

/// Standard genetic code (table 1).
pub fn codon_aa(c: [u8; 3]) -> char {
    match &c {
        b"TTT" | b"TTC" => 'F',
        b"TTA" | b"TTG" | b"CTT" | b"CTC" | b"CTA" | b"CTG" => 'L',
        b"ATT" | b"ATC" | b"ATA" => 'I',
        b"ATG" => 'M',
        b"GTT" | b"GTC" | b"GTA" | b"GTG" => 'V',
        b"TCT" | b"TCC" | b"TCA" | b"TCG" | b"AGT" | b"AGC" => 'S',
        b"CCT" | b"CCC" | b"CCA" | b"CCG" => 'P',
        b"ACT" | b"ACC" | b"ACA" | b"ACG" => 'T',
        b"GCT" | b"GCC" | b"GCA" | b"GCG" => 'A',
        b"TAT" | b"TAC" => 'Y',
        b"TAA" | b"TAG" | b"TGA" => '*',
        b"CAT" | b"CAC" => 'H',
        b"CAA" | b"CAG" => 'Q',
        b"AAT" | b"AAC" => 'N',
        b"AAA" | b"AAG" => 'K',
        b"GAT" | b"GAC" => 'D',
        b"GAA" | b"GAG" => 'E',
        b"TGT" | b"TGC" => 'C',
        b"TGG" => 'W',
        b"CGT" | b"CGC" | b"CGA" | b"CGG" | b"AGA" | b"AGG" => 'R',
        b"GGT" | b"GGC" | b"GGA" | b"GGG" => 'G',
        _ => 'X',
    }
}

/// Three-letter amino acid code for display.
pub fn aa_three_letter(a: char) -> &'static str {
    match a {
        'A' => "Ala", 'R' => "Arg", 'N' => "Asn", 'D' => "Asp", 'C' => "Cys",
        'Q' => "Gln", 'E' => "Glu", 'G' => "Gly", 'H' => "His", 'I' => "Ile",
        'L' => "Leu", 'K' => "Lys", 'M' => "Met", 'F' => "Phe", 'P' => "Pro",
        'S' => "Ser", 'T' => "Thr", 'W' => "Trp", 'Y' => "Tyr", 'V' => "Val",
        '*' => "***", 'X' => "Xaa", _ => "   ",
    }
}

/// Average molecular weight (Da) of a protein sequence (residue masses + water).
pub fn protein_mw(protein: &str) -> f64 {
    let mut mw = 18.01528;
    for ch in protein.chars() {
        mw += match ch {
            'A' => 71.0788, 'R' => 156.1875, 'N' => 114.1038, 'D' => 115.0886,
            'C' => 103.1388, 'E' => 129.1155, 'Q' => 128.1307, 'G' => 57.0519,
            'H' => 137.1411, 'I' | 'L' => 113.1594, 'K' => 128.1741, 'M' => 131.1926,
            'F' => 147.1766, 'P' => 97.1167, 'S' => 87.0782, 'T' => 101.1051,
            'W' => 186.2132, 'Y' => 163.1760, 'V' => 99.1326, _ => 0.0,
        };
    }
    mw
}

/// IUPAC nucleotide expansion: returns true if `base` matches IUPAC `code`.
pub fn iupac_base_matches(code: u8, base: u8) -> bool {
    let base = base.to_ascii_uppercase();
    match code.to_ascii_uppercase() {
        b'A' => base == b'A',
        b'C' => base == b'C',
        b'G' => base == b'G',
        b'T' | b'U' => base == b'T' || base == b'U',
        b'R' => base == b'A' || base == b'G',
        b'Y' => base == b'C' || base == b'T' || base == b'U',
        b'S' => base == b'G' || base == b'C',
        b'W' => base == b'A' || base == b'T' || base == b'U',
        b'K' => base == b'G' || base == b'T' || base == b'U',
        b'M' => base == b'A' || base == b'C',
        b'B' => matches!(base, b'C' | b'G' | b'T' | b'U'),
        b'D' => matches!(base, b'A' | b'G' | b'T' | b'U'),
        b'H' => matches!(base, b'A' | b'C' | b'T' | b'U'),
        b'V' => matches!(base, b'A' | b'C' | b'G'),
        b'N' => true,
        _ => false,
    }
}

/// Does `pattern` (IUPAC) match `seq` starting at 0? Returns false if seq shorter.
pub fn iupac_matches_at(pattern: &[u8], seq: &[u8]) -> bool {
    if seq.len() < pattern.len() {
        return false;
    }
    pattern
        .iter()
        .zip(seq.iter())
        .all(|(&c, &b)| iupac_base_matches(c, b))
}

/// Find all positions where `pattern` (IUPAC) matches the top strand.
/// If `circular`, matches may wrap around the origin (positions are in 0..len).
pub fn find_iupac(seq: &[u8], pattern: &[u8], circular: bool) -> Vec<usize> {
    let n = seq.len();
    let m = pattern.len();
    if m == 0 || n == 0 || m > n {
        // allow m == n circular single-site
        if circular && m == n && n > 0 && iupac_matches_at(pattern, seq) {
            return vec![0];
        }
        return vec![];
    }
    let mut out = Vec::new();
    if circular {
        for i in 0..n {
            let mut ok = true;
            for j in 0..m {
                if !iupac_base_matches(pattern[j], seq[(i + j) % n]) {
                    ok = false;
                    break;
                }
            }
            if ok {
                out.push(i);
            }
        }
    } else {
        for i in 0..=n - m {
            if iupac_matches_at(pattern, &seq[i..i + m]) {
                out.push(i);
            }
        }
    }
    out
}

/// Strip HTML tags and decode basic entities, collapsing whitespace.
pub fn html_to_text(s: &str) -> String {
    // Two passes: .dna notes sometimes store doubly-escaped HTML
    let mut cur = s.to_string();
    for _ in 0..2 {
        if cur.contains("&lt;") && cur.contains("&gt;") {
            cur = unescape_entities(&cur);
        } else {
            break;
        }
    }
    let mut out = String::new();
    let mut in_tag = false;
    for ch in cur.chars() {
        match ch {
            '<' => {
                in_tag = true;
                out.push(' ');
            }
            '>' => in_tag = false,
            _ if !in_tag => out.push(ch),
            _ => {}
        }
    }
    let out = unescape_entities(&out);
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn unescape_entities(s: &str) -> String {
    s.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&apos;", "'")
        .replace("&nbsp;", " ")
        .replace("&amp;", "&")
}

/// Escape text for XML attribute or content.
pub fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// Parse a ".dna" format "a-b" 1-based inclusive range into 0-based half-open (start, end).
/// If `b < a` the range wraps the origin and `end` becomes `origin_len + b`.
pub fn parse_range(s: &str, origin_len: usize) -> Option<(usize, usize)> {
    let (a, b) = s.split_once('-')?;
    let a: usize = a.trim().parse().ok()?;
    let b: usize = b.trim().parse().ok()?;
    if a == 0 {
        return None;
    }
    let start = a - 1;
    let end = if b >= a { b } else { origin_len + b };
    Some((start, end))
}

/// Convert 0-based half-open (start, end) with possible wrap into the ".dna" format "a-b" 1-based inclusive.
pub fn format_range(start: usize, end: usize, origin_len: usize) -> String {
    let a = start + 1;
    let b = if end > origin_len { end - origin_len } else { end };
    format!("{}-{}", a, b)
}

/// Split a possibly-wrapping half-open range into non-wrapping pieces within [0, len).
pub fn range_pieces(start: usize, end: usize, len: usize) -> Vec<(usize, usize)> {
    if len == 0 || end <= start {
        return vec![];
    }
    if start >= len {
        return range_pieces(start - len, end - len, len);
    }
    if end <= len {
        vec![(start, end)]
    } else if end <= start + len {
        vec![(start, len), (0, end - len)]
    } else {
        // extremely long wrap: clamp
        vec![(start, len), (0, len)]
    }
}

/// Format a number with thousands separators.
pub fn fmt_int(n: usize) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, ch) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

/// Slice a circular or linear sequence between two top-strand coordinates (may wrap).
pub fn slice_circular(seq: &[u8], start: usize, end: usize) -> Vec<u8> {
    let n = seq.len();
    if n == 0 {
        return vec![];
    }
    let s = start % n;
    let e = end % n;
    if end >= start && end - start <= n && s <= e {
        seq[s..e].to_vec()
    } else if s < e {
        seq[s..e].to_vec()
    } else if s > e {
        let mut v = seq[s..].to_vec();
        v.extend_from_slice(&seq[..e]);
        v
    } else if end > start {
        seq.to_vec()
    } else {
        vec![]
    }
}

/// Wall-clock local time string (UTC) for history timestamps "YYYY-MM-DD HH:MM".
pub fn now_timestamp() -> String {
    use std::time::{SystemTime, UNIX_EPOCH};
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let days = secs / 86400;
    let rem = secs % 86400;
    let (h, mi) = (rem / 3600, (rem % 3600) / 60);
    // civil from days (Howard Hinnant algorithm)
    let z = days as i64 + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = (z - era * 146097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!("{:04}-{:02}-{:02} {:02}:{:02} UTC", y, m, d, h, mi)
}

/// Write `bytes` to `path` safely: the data goes to a temporary file in the same folder first,
/// is flushed to disk, and only then replaces `path` with an atomic rename. A failed write never
/// leaves a half-written destination behind, and an existing file keeps its old contents until
/// the new data is complete.
pub fn atomic_write(path: &std::path::Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let dir = match path.parent() {
        Some(p) if !p.as_os_str().is_empty() => p.to_path_buf(),
        _ => std::path::PathBuf::from("."),
    };
    let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "file".to_string());
    // Unique staging name next to the destination: same filesystem, so the rename is atomic.
    static COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let tmp = dir.join(format!(".{}.{}.{}.tmp", name, std::process::id(), n));
    let staged = (|| -> std::io::Result<()> {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
        Ok(())
    })();
    if let Err(e) = staged {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    if let Err(e) = std::fs::rename(&tmp, path) {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn revcomp_basic() {
        assert_eq!(revcomp_str("GAATTC"), "GAATTC");
        assert_eq!(revcomp_str("ATGGTG"), "CACCAT");
    }

    #[test]
    fn translate_basic() {
        assert_eq!(translate_frame(b"ATGGTGAGCAAGGGCGAGGAGCTGTTC", 0), "MVSKGEELF");
        let p = translate_frame(b"ATGGTGTCT", 0);
        assert_eq!(p, "MVS");
    }

    #[test]
    fn iupac_find_works() {
        let seq = b"GGATCCGGTACCGAGCTCGGATCC";
        assert_eq!(find_iupac(seq, b"GGATCC", false), vec![0, 18]);
        assert_eq!(find_iupac(seq, b"GGTNCC", false), vec![6]);
    }

    #[test]
    fn range_parsing() {
        let (s, e) = parse_range("489-505", 2686).unwrap();
        assert_eq!((s, e), (488, 505));
        assert_eq!(format_range(488, 505, 2686), "489-505");
        let (s, e) = parse_range("2680-100", 2686).unwrap();
        assert_eq!((s, e), (2679, 2786));
        assert_eq!(range_pieces(s, e, 2686), vec![(2679, 2686), (0, 100)]);
        assert_eq!(format_range(s, e, 2686), "2680-100");
    }

    #[test]
    fn circular_find() {
        let seq = b"ATTCGGGGGGGGA"; // GAATTC spans origin: positions 11,12,0,1,2,3 -> "GAATTC"
        let hits = find_iupac(seq, b"GAATTC", true);
        assert_eq!(hits, vec![11]);
    }

    #[test]
    fn tm_reasonable() {
        let tm = tm_default(b"GTCACTGGATCCTTACTTGTACAGCTCGTCCA");
        assert!(tm > 55.0 && tm < 75.0, "tm={tm}");
    }

    #[test]
    fn tm_models_match_reference_values() {
        // 50 mM Na+, 250 nM oligo (C_T/4 term), non-self-complementary sequences. Reference values
        // computed with a separate script from the published parameter tables: SantaLucia 1998
        // unified stacks with initiation 0.2/−5.7 and terminal A·T 2.2/6.9 (this agrees with
        // Biopython's DNA_NN3 to within 0.06 °C; its table uses the 2004 initiation constants
        // 2.3/4.1 and 0.1/−2.8), Breslauer 1986 stacks with initiation −16.8 (one G·C pair or
        // more), symmetry −1.3 (identical to Biopython's DNA_NN1), and the GC-content / Wallace
        // formulas.
        let seqs: [&[u8]; 5] = [
            b"CGTTCCAAAGATGTGGGCATGAGCTTAC",
            b"CAACTCTGGCGCATCGGGCTTCCC",
            b"GGTAGCGTTGCCAATGATGTTACA",
            b"GGTCTCACTTCGGTAGCGTTGCCAATGATGTTACAGATGAG",
            b"TTAACCGGTTAACCGGTTAACCGGTTAC",
        ];
        let santalucia = [55.967, 59.918, 51.665, 62.079, 54.846];
        let salt_ln = [61.874, 65.903, 57.831, 67.451, 60.675];
        let breslauer = [69.868, 74.841, 63.130, 78.074, 66.938];
        let gc = [56.296, 59.111, 50.570, 63.439, 54.831];
        let wallace = [84.0, 80.0, 70.0, 122.0, 82.0];
        for (i, s) in seqs.iter().enumerate() {
            let close = |got: f64, want: f64, what: &str| assert!((got - want).abs() < 0.01, "{} of {:?}: got {:.3}, reference {:.3}", what, String::from_utf8_lossy(s), got, want);
            close(TmModel::SantaLucia.tm(s, 50.0, 250.0), santalucia[i], "SantaLucia 1998");
            close(TmModel::SantaLuciaSaltLn.tm(s, 50.0, 250.0), salt_ln[i], "SantaLucia 1998 (ln salt)");
            close(TmModel::Breslauer.tm(s, 50.0, 250.0), breslauer[i], "Breslauer 1986");
            close(TmModel::GcContent.tm(s, 50.0, 250.0), gc[i], "GC formula");
            close(TmModel::Wallace.tm(s, 50.0, 250.0), wallace[i], "Wallace rule");
            // the default model is SantaLucia 1998 with the 16.6·log10[Na⁺] salt correction
            assert_eq!(tm_default(s), tm_nn(s, 50.0, 250.0));
        }
        // the properties dialog's nearest-neighbour Tm is the same calculation for ordinary oligos
        for s in &seqs[..4] {
            let p = crate::props::dna_props(s);
            assert!((p.tm_nn.unwrap() - TmModel::SantaLuciaSaltLn.tm(s, 50.0, 250.0)).abs() < 1e-9);
            assert!((p.tm_gc - TmModel::GcContent.tm(s, 50.0, 250.0)).abs() < 1e-9);
            assert!((p.tm_wallace - TmModel::Wallace.tm(s, 50.0, 250.0)).abs() < 1e-9);
        }
        // short oligomers: the nearest-neighbour models fall back to the Wallace rule
        assert_eq!(tm_nn(b"ATCGATC", 50.0, 250.0), tm_wallace(b"ATCGATC"));
        assert_eq!(tm_breslauer(b"ATCGATC", 50.0, 250.0), tm_wallace(b"ATCGATC"));
        assert_eq!(tm_nn_salt_ln(b"ATCGATC", 50.0, 250.0), tm_wallace(b"ATCGATC"));
        assert_eq!(tm_wallace(b"ATCGATC"), 20.0, "2(A+T) + 4(G+C) = 2·4 + 4·3");
        // empty sequences and ambiguous bases do not panic
        for m in TmModel::ALL {
            assert_eq!(m.tm(b"", 50.0, 250.0), 0.0);
            assert!(m.tm(b"ACGTNNNNACGTACGTACGT", 50.0, 250.0).is_finite());
        }
        // self-complementary sequences get the symmetry correction (slightly higher Tm)
        let pal = b"GCGCGCGCGCGCGCGCGCGCGCGCGCGCGC";
        assert!(tm_nn_salt_ln(pal, 50.0, 250.0) > 85.0, "symmetry-corrected: {}", tm_nn_salt_ln(pal, 50.0, 250.0));
        assert!((tm_nn_salt_ln(pal, 50.0, 250.0) - crate::props::dna_props(pal).tm_nn.unwrap()).abs() < 1e-9);
    }

    #[test]
    fn tm_model_codes_and_the_thread_override() {
        for m in TmModel::ALL {
            assert_eq!(TmModel::from_code(m.code()), Some(m));
        }
        assert_eq!(TmModel::from_code(" SantaLucia-LN "), Some(TmModel::SantaLuciaSaltLn));
        assert_eq!(TmModel::from_code("Breslauer"), Some(TmModel::Breslauer));
        assert_eq!(TmModel::from_code("klingon"), None);
        assert_eq!(tm_model(), TmModel::SantaLucia, "the default model");
        let s = b"CAACTCTGGCGCATCGGGCTTCCC";
        let by_default = tm_default(s);
        with_tm_model(TmModel::Wallace, || {
            assert_eq!(tm_model(), TmModel::Wallace);
            assert_eq!(tm_default(s), 80.0);
            assert_eq!(tm_default(s), TmModel::Wallace.tm(s, 50.0, 250.0));
            // switching inside the scope stays local to this thread
            set_tm_model(TmModel::Breslauer);
            assert_eq!(tm_model(), TmModel::Breslauer);
            assert_eq!(tm_default(s), TmModel::Breslauer.tm(s, 50.0, 250.0));
        });
        assert_eq!(tm_model(), TmModel::SantaLucia);
        assert_eq!(tm_default(s), by_default);
    }
}
