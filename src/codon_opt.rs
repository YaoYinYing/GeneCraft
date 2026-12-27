//! Codon optimization for heterologous expression.
//!
//! Optimization starts from the plain back-translation — for every residue the host's most used
//! codon (the built-in *E. coli* / human / *S. cerevisiae* [`BackTable`] or the codon usage of the
//! open document) — and changes a codon only where the coding sequence needs it:
//!
//! * recognition sites of the cloning enzymes the user wants to keep out of the sequence are
//!   broken by a synonymous codon that overlaps the site, and
//! * runs of identical bases (`AAAAA`, `GGGGG`, …, at least [`OptOptions::max_homopolymer`] long)
//!   are broken the same way.
//!
//! Each repair takes the synonymous codon that loses the least host preference. Preference is the
//! codon's share among its amino acid relative to the most used codon for that amino acid
//! (relative adaptiveness, Sharp & Li). Without a reference document only the built-in most-used
//! codon of each amino acid is known, so every other codon counts as equally unpreferred and the
//! codon that differs from the original in the fewest bases wins. A swap is only taken when it
//! reduces the number of offending sites and runs overall and does not add a new one at the codon
//! it touches, so the optimizer never trades one problem for another.
//!
//! The result reports the sites and runs before and after optimization, the GC content, the share
//! of codons that are the host's most used codon and — when the reference is the open document —
//! the codon adaptation index (CAI) of the optimized sequence.

use crate::codon::CodonUsage;
use crate::enzymes::{self, Enzyme};
use crate::primer_design::codons_for;
use crate::revtrans::{self, BackTable};
use crate::sequtil;

/// Common cloning sites and the Golden Gate Type IIS sites kept out of an optimized sequence by
/// default.
pub const DEFAULT_AVOID: &[&str] = &[
    "EcoRI", "BamHI", "HindIII", "XbaI", "SalI", "PstI", "KpnI", "SmaI", "SacI", "NotI", "XhoI", "NdeI",
    "NcoI", "SpeI", "BglII", "NheI", "EcoRV", "BsaI", "BsmBI", "BbsI",
];

/// Codons the reference does not use at all are not impossible to pick (a site must still be
/// removable), they just count as this relative adaptiveness for the CAI.
pub const MIN_ADAPTIVENESS: f32 = 0.01;

#[derive(Clone, Debug, PartialEq)]
pub struct OptOptions {
    /// Restriction enzyme names to keep out of the sequence.
    pub avoid: Vec<String>,
    /// Break runs of at least this many identical bases; 0 disables the check.
    pub max_homopolymer: usize,
}

impl Default for OptOptions {
    fn default() -> Self {
        OptOptions { avoid: DEFAULT_AVOID.iter().map(|s| s.to_string()).collect(), max_homopolymer: 5 }
    }
}

/// A recognition site of an avoided enzyme found in the sequence (0-based start).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SiteNote {
    pub enzyme: &'static str,
    pub pos: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub struct OptResult {
    pub dna: Vec<u8>,
    pub residues: usize,
    pub codons: usize,
    /// GC content of the DNA, percent.
    pub gc: f32,
    /// Share (0..=1) of codons that are the host's most used codon for their amino acid.
    pub preferred_share: f32,
    /// Codon adaptation index against the reference codon usage (`None` without one).
    pub cai: Option<f32>,
    /// Number of synonymous codon swaps applied.
    pub swaps: usize,
    /// Avoided-enzyme sites in the plain back-translation and in the optimized sequence.
    pub sites_before: Vec<SiteNote>,
    pub sites_after: Vec<SiteNote>,
    /// Homopolymer runs (of `max_homopolymer` or more identical bases) before and after.
    pub homopolymers_before: usize,
    pub homopolymers_after: usize,
    /// Enzyme names that are not in the enzyme table (ignored).
    pub unknown: Vec<String>,
    /// Non-blocking remarks (ignored characters, missing stop codon, …).
    pub warnings: Vec<String>,
}

/// Relative adaptiveness of `codon` for `aa` in the host: the codon's share among its amino acid
/// relative to the most used codon (floored at [`MIN_ADAPTIVENESS`]). Without a reference usage
/// for this amino acid only the built-in table's preferred codon is known: it scores 1, any other
/// codon 0.
fn adaptiveness(codon: [u8; 3], aa: u8, table: BackTable, usage: Option<&CodonUsage>) -> f32 {
    if let Some(u) = usage {
        if let Some(g) = u.groups.iter().find(|g| g.aa == aa) {
            let max = g.codons.iter().map(|c| c.fraction).fold(0.0_f32, f32::max);
            if max > 0.0 {
                let f = g.codons.iter().find(|c| c.codon == codon).map(|c| c.fraction).unwrap_or(0.0);
                return (f / max).max(MIN_ADAPTIVENESS);
            }
        }
    }
    if table.preferred(aa) == Some(codon) {
        1.0
    } else {
        0.0
    }
}

/// The synonymous codons of an amino acid (the standard genetic code).
fn synonyms(aa: u8) -> Vec<[u8; 3]> {
    codons_for(aa as char)
        .iter()
        .filter_map(|s| {
            let b = s.as_bytes();
            if b.len() == 3 {
                Some([b[0], b[1], b[2]])
            } else {
                None
            }
        })
        .collect()
}

fn base_diff(a: [u8; 3], b: [u8; 3]) -> usize {
    (0..3).filter(|&i| a[i] != b[i]).count()
}

/// Something the optimizer tries to remove from the sequence.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Violation {
    Site { enzyme: &'static str, start: usize, end: usize },
    Run { start: usize, end: usize },
}

impl Violation {
    fn start(&self) -> usize {
        match self {
            Violation::Site { start, .. } => *start,
            Violation::Run { start, .. } => *start,
        }
    }
    fn end(&self) -> usize {
        match self {
            Violation::Site { end, .. } => *end,
            Violation::Run { end, .. } => *end,
        }
    }
}

fn site_violations(dna: &[u8], enzs: &[&Enzyme]) -> Vec<Violation> {
    let mut out = Vec::new();
    for e in enzs {
        for h in enzymes::find_sites(dna, e, false) {
            out.push(Violation::Site { enzyme: e.name, start: h.pos, end: h.pos + e.site_len() });
        }
    }
    out.sort_by_key(|v| (v.start(), v.end()));
    out
}

/// Maximal runs of `max_hp` or more identical bases.
fn run_violations(dna: &[u8], max_hp: usize) -> Vec<Violation> {
    let mut out = Vec::new();
    if max_hp == 0 || dna.is_empty() {
        return out;
    }
    let mut i = 0;
    while i < dna.len() {
        let mut j = i + 1;
        while j < dna.len() && dna[j].eq_ignore_ascii_case(&dna[i]) {
            j += 1;
        }
        if j - i >= max_hp {
            out.push(Violation::Run { start: i, end: j });
        }
        i = j;
    }
    out
}

fn violations(dna: &[u8], enzs: &[&Enzyme], max_hp: usize) -> Vec<Violation> {
    let mut v = site_violations(dna, enzs);
    v.extend(run_violations(dna, max_hp));
    v.sort_by_key(|x| (x.start(), x.end()));
    v
}

/// How much is wrong with a sequence: one per site plus, for every homopolymer run, the number of
/// bases by which it exceeds the limit (a run of 7 with a limit of 5 counts 3).
fn severity(viols: &[Violation], max_hp: usize) -> usize {
    viols
        .iter()
        .map(|v| match v {
            Violation::Site { .. } => 1,
            Violation::Run { start, end } => (end - start + 1).saturating_sub(max_hp.max(1)),
        })
        .sum()
}

/// Number of violations overlapping `[lo, hi)`.
fn local_count(viols: &[Violation], lo: usize, hi: usize) -> usize {
    viols.iter().filter(|v| v.start() < hi && v.end() > lo).count()
}

fn site_notes(dna: &[u8], enzs: &[&Enzyme]) -> Vec<SiteNote> {
    let mut out = Vec::new();
    for e in enzs {
        for h in enzymes::find_sites(dna, e, false) {
            out.push(SiteNote { enzyme: e.name, pos: h.pos });
        }
    }
    out.sort_by_key(|s| (s.pos, s.enzyme));
    out
}

fn flatten(codons: &[(u8, [u8; 3])]) -> Vec<u8> {
    let mut dna = Vec::with_capacity(codons.len() * 3);
    for (_, c) in codons {
        dna.extend_from_slice(c);
    }
    dna
}

fn gc_of(dna: &[u8]) -> f32 {
    if dna.is_empty() {
        return 0.0;
    }
    let gc = dna.iter().filter(|b| matches!(b, b'G' | b'C' | b'g' | b'c')).count();
    gc as f32 * 100.0 / dna.len() as f32
}

/// Codon adaptation index of `dna` against a reference codon usage: the geometric mean, over the
/// codons, of each codon's share of its amino acid relative to the most used codon for that amino
/// acid. Codons absent from the reference count as [`MIN_ADAPTIVENESS`]; amino acids absent from
/// the reference are left out. `None` when no codon can be scored.
pub fn cai(dna: &[u8], usage: &CodonUsage) -> Option<f32> {
    let mut log_sum = 0.0_f64;
    let mut n = 0usize;
    for chunk in dna.chunks_exact(3) {
        let codon = [chunk[0], chunk[1], chunk[2]];
        let aa = sequtil::codon_aa(codon) as u8;
        let Some(g) = usage.groups.iter().find(|g| g.aa == aa) else { continue };
        let max = g.codons.iter().map(|c| c.fraction).fold(0.0_f32, f32::max);
        if max <= 0.0 {
            continue;
        }
        let f = g.codons.iter().find(|c| c.codon == codon).map(|c| c.fraction).unwrap_or(0.0);
        let w = (f / max).max(MIN_ADAPTIVENESS) as f64;
        log_sum += w.ln();
        n += 1;
    }
    if n == 0 {
        None
    } else {
        Some((log_sum / n as f64).exp() as f32)
    }
}

/// Codon-optimize a protein sequence (one-letter or three-letter amino acid codes, as for
/// [`revtrans::reverse_translate`]). See the module documentation for what is optimized and how.
pub fn optimize(text: &str, table: BackTable, usage: Option<&CodonUsage>, opts: &OptOptions) -> Result<OptResult, String> {
    let (residues, skipped) = revtrans::parse_protein(text);
    if residues.is_empty() {
        return Err("Enter a protein sequence (one-letter or three-letter amino acid codes).".to_string());
    }
    let mut warnings: Vec<String> = Vec::new();
    if !skipped.is_empty() {
        warnings.push(format!("Ignored characters that are not amino acids: {}", skipped));
    }
    let mut codons: Vec<(u8, [u8; 3])> = Vec::with_capacity(residues.len());
    let mut dropped: Vec<char> = Vec::new();
    for &aa in &residues {
        match revtrans::pick_codon(aa, table, usage) {
            Some(c) => codons.push((aa, c)),
            None => {
                let ch = aa as char;
                if !dropped.contains(&ch) {
                    dropped.push(ch);
                }
            }
        }
    }
    if !dropped.is_empty() {
        let list: String = dropped.iter().collect();
        warnings.push(format!("No codon could be chosen for: {}", list));
    }
    if codons.is_empty() {
        return Err("No amino acid could be translated.".to_string());
    }
    // enzymes to keep out
    let mut enzs: Vec<&'static Enzyme> = Vec::new();
    let mut unknown: Vec<String> = Vec::new();
    for name in &opts.avoid {
        let n = name.trim();
        if n.is_empty() {
            continue;
        }
        match enzymes::enzyme_by_name(n) {
            Some(e) => {
                if !enzs.iter().any(|x| x.name == e.name) {
                    enzs.push(e);
                }
            }
            None => {
                if !unknown.iter().any(|u| u.eq_ignore_ascii_case(n)) {
                    unknown.push(n.to_string());
                }
            }
        }
    }
    let max_hp = opts.max_homopolymer;
    let mut dna = flatten(&codons);
    let sites_before = site_notes(&dna, &enzs);
    let homopolymers_before = run_violations(&dna, max_hp).len();
    let mut swaps = 0usize;
    // Violations that no synonymous swap could remove; skipped from then on.
    let mut hopeless: Vec<Violation> = Vec::new();
    loop {
        let viols = violations(&dna, &enzs, max_hp);
        let Some(v) = viols.iter().find(|v| !hopeless.contains(v)).cloned() else { break };
        let sev_now = severity(&viols, max_hp);
        // only codons overlapping the violation can break it
        let c_lo = v.start() / 3;
        let c_hi = (v.end().saturating_sub(1) / 3).min(codons.len().saturating_sub(1));
        // (cost, base changes from the original codon, new codon, codon index)
        let mut best: Option<(f32, usize, [u8; 3], usize)> = None;
        for ci in c_lo..=c_hi {
            let (aa, cur) = codons[ci];
            for syn in synonyms(aa) {
                if syn == cur {
                    continue;
                }
                codons[ci].1 = syn;
                let trial = flatten(&codons);
                let tv = violations(&trial, &enzs, max_hp);
                codons[ci].1 = cur;
                // the swap must help overall and must not leave a new problem at this codon
                if severity(&tv, max_hp) >= sev_now {
                    continue;
                }
                if local_count(&tv, ci * 3, ci * 3 + 3) > local_count(&viols, ci * 3, ci * 3 + 3) {
                    continue;
                }
                let cand = (1.0 - adaptiveness(syn, aa, table, usage), base_diff(cur, syn), syn, ci);
                let better = match &best {
                    None => true,
                    Some(b) => (cand.0.total_cmp(&b.0), cand.1, cand.2) < (std::cmp::Ordering::Equal, b.1, b.2),
                };
                if better {
                    best = Some(cand);
                }
            }
        }
        match best {
            Some((_, _, syn, ci)) => {
                codons[ci].1 = syn;
                dna = flatten(&codons);
                swaps += 1;
            }
            None => hopeless.push(v),
        }
    }
    let sites_after = site_notes(&dna, &enzs);
    let homopolymers_after = run_violations(&dna, max_hp).len();
    let preferred = codons.iter().filter(|(aa, c)| revtrans::pick_codon(*aa, table, usage) == Some(*c)).count();
    Ok(OptResult {
        codons: codons.len(),
        residues: residues.len(),
        gc: gc_of(&dna),
        preferred_share: preferred as f32 / codons.len() as f32,
        cai: usage.and_then(|u| cai(&dna, u)),
        swaps,
        sites_before,
        sites_after,
        homopolymers_before,
        homopolymers_after,
        unknown,
        warnings,
        dna,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::codon;

    fn opts(avoid: &[&str], max_hp: usize) -> OptOptions {
        OptOptions { avoid: avoid.iter().map(|s| s.to_string()).collect(), max_homopolymer: max_hp }
    }

    #[test]
    fn optimization_breaks_a_restriction_site_but_keeps_the_protein() {
        // E. coli preferred codons: E = GAA, F = TTC → M E F G back-translates to ATG GAA TTC GGT,
        // which carries an EcoRI site (GAATTC) over the two codons GAA TTC.
        let plain = revtrans::reverse_translate("MEFG", BackTable::Ecoli, None).unwrap();
        assert!(crate::sequtil::find_iupac(&plain.dna, b"GAATTC", false).len() == 1, "{}", String::from_utf8_lossy(&plain.dna));
        let r = optimize("MEFG", BackTable::Ecoli, None, &opts(&["EcoRI"], 0)).unwrap();
        assert_eq!(revtrans::protein_of(&r.dna), "MEFG");
        assert_eq!(r.dna, b"ATGGAGTTCGGT", "glutamate GAA → GAG breaks the site with one base change");
        assert_eq!(r.sites_before, vec![SiteNote { enzyme: "EcoRI", pos: 3 }]);
        assert!(r.sites_after.is_empty());
        assert_eq!(r.swaps, 1);
        assert_eq!(r.residues, 4);
        assert_eq!(r.codons, 4);
        assert!((r.preferred_share - 0.75).abs() < 1e-6, "three of four codons are the preferred ones: {}", r.preferred_share);
        assert!((r.gc - gc_of(&r.dna)).abs() < 1e-4);
        // without the enzyme on the list nothing is touched
        let keep = optimize("MEFG", BackTable::Ecoli, None, &opts(&[], 0)).unwrap();
        assert_eq!(keep.dna, plain.dna);
        assert_eq!(keep.swaps, 0);
        assert!(keep.sites_before.is_empty());
    }

    #[test]
    fn homopolymer_runs_are_broken_with_the_fewest_swaps() {
        // M K K K with E. coli codons: ATG AAA AAA AAA has a run of nine A's
        let plain = revtrans::reverse_translate("MKKK", BackTable::Ecoli, None).unwrap();
        assert!(String::from_utf8_lossy(&plain.dna).contains("AAAAAAAAA"));
        let r = optimize("MKKK", BackTable::Ecoli, None, &opts(&[], 5)).unwrap();
        assert_eq!(revtrans::protein_of(&r.dna), "MKKK");
        assert!(run_violations(&r.dna, 5).is_empty(), "no run of five identical bases left: {}", String::from_utf8_lossy(&r.dna));
        assert_eq!(r.homopolymers_before, 1);
        assert_eq!(r.homopolymers_after, 0);
        assert!(r.swaps >= 1 && r.swaps <= 3, "{}", r.swaps);
        // a limit of 0 disables the check
        let off = optimize("MKKK", BackTable::Ecoli, None, &opts(&[], 0)).unwrap();
        assert_eq!(off.dna, plain.dna);
        assert_eq!(off.homopolymers_before, 0);
        // a run shorter than the limit is left alone (M K = ATG AAA, three A's)
        let ok = optimize("MK", BackTable::Ecoli, None, &opts(&[], 5)).unwrap();
        assert_eq!(ok.dna, b"ATGAAA".to_vec());
    }

    #[test]
    fn unknown_enzyme_names_are_reported_and_ignored() {
        let r = optimize("MVSK", BackTable::Ecoli, None, &opts(&["NotAnEnzyme", "EcoRI", "notanenzyme"], 0)).unwrap();
        assert_eq!(r.unknown, vec!["NotAnEnzyme".to_string()]);
        assert_eq!(revtrans::protein_of(&r.dna), "MVSK");
        // a name in a different case still finds the enzyme
        let r2 = optimize("MEFG", BackTable::Ecoli, None, &opts(&["ecori"], 0)).unwrap();
        assert!(r2.sites_after.is_empty());
        assert_eq!(r2.swaps, 1);
    }

    #[test]
    fn a_clean_sequence_is_returned_unchanged_and_scored() {
        let r = optimize("MVSKGEEL", BackTable::Ecoli, None, &opts(&["EcoRI"], 5)).unwrap();
        let plain = revtrans::reverse_translate("MVSKGEEL", BackTable::Ecoli, None).unwrap();
        assert_eq!(r.dna, plain.dna);
        assert_eq!(r.swaps, 0);
        assert!((r.preferred_share - 1.0).abs() < 1e-6);
        assert!(r.cai.is_none(), "no reference usage → no CAI");
        assert!((r.gc - 9.0 * 100.0 / 24.0).abs() < 0.01, "ATGGTTTCTAAAGGTGAAGAACTG has 9 GC of 24: {}", r.gc);
        // invalid input gives the same messages as the reverse translation
        assert!(optimize("   ", BackTable::Ecoli, None, &OptOptions::default()).unwrap_err().contains("protein sequence"));
        assert!(optimize("123 456", BackTable::Ecoli, None, &OptOptions::default()).is_err());
    }

    #[test]
    fn document_usage_drives_the_choice_and_is_scored_by_cai() {
        // a reference that uses only GAA for glutamate and TTC for phenylalanine, in a frame that
        // carries an EcoRI site (GAA TTC)
        let reference = b"ATGGAATTCGATGAATTCGATGAATTCGATGAATTCGATGAATTCGAT".to_vec();
        let usage = codon::codon_usage(&reference);
        let clean = optimize("MEF", BackTable::Ecoli, Some(&usage), &opts(&[], 0)).unwrap();
        assert_eq!(clean.dna, b"ATGGAATTC".to_vec(), "the reference's own codons");
        assert!((clean.cai.unwrap() - 1.0).abs() < 1e-4, "CAI of preferred codons is 1: {:?}", clean.cai);
        assert!((clean.preferred_share - 1.0).abs() < 1e-6);
        // with EcoRI on the avoid list one codon has to give way; both alternatives are absent from
        // the reference (adaptiveness 0.01) and one base change each → GAG is chosen
        let r = optimize("MEF", BackTable::Ecoli, Some(&usage), &opts(&["EcoRI"], 0)).unwrap();
        assert_eq!(r.dna, b"ATGGAGTTC".to_vec());
        assert!(r.sites_after.is_empty());
        assert!((r.preferred_share - 2.0 / 3.0).abs() < 1e-5);
        let expected = 0.01_f64.powf(1.0 / 3.0) as f32;
        assert!((r.cai.unwrap() - expected).abs() < 1e-3, "CAI {:?} vs {}", r.cai, expected);
        assert_eq!(r.cai, cai(&r.dna, &usage));
        // CAI of a sequence whose codons all match the reference is 1
        assert!((cai(b"ATGGAATTC", &usage).unwrap() - 1.0).abs() < 1e-4);
        assert!(cai(b"", &usage).is_none());
        // an amino acid the reference does not use falls back to the built-in table
        let k = optimize("MK", BackTable::Ecoli, Some(&usage), &opts(&[], 0)).unwrap();
        assert_eq!(&k.dna[3..6], b"AAA");
    }

    #[test]
    fn default_options_cover_the_common_cloning_sites() {
        let d = OptOptions::default();
        assert!(d.avoid.iter().any(|n| n == "EcoRI"));
        assert!(d.avoid.iter().any(|n| n == "BsaI"));
        assert_eq!(d.max_homopolymer, 5);
        for n in DEFAULT_AVOID {
            assert!(enzymes::enzyme_by_name(n).is_some(), "{} is not in the enzyme table", n);
        }
        // A long protein run through the default options stays a valid protein with no listed
        // site and no long homopolymer.
        let protein = "MVSKGEELFTGVVPILVELDGDVNGHKFSVSGEGEGDATYGKLTLKFICTTGKLPVPWPTLVTTFGYGLMCFARYPDHMKQHDFFKSAMPEGYVQERTIFFKDDGNYKTRAEVKFEGDTLVNRIELKGIDFKEDGNILGHKLEYNYNSHNVYIMADKQKNGIKVNFKIRHNIEDGSVQLADHYQQNTPIGDGPVLLPDNHYLSTQSALSKDPNEKRDHMVLLEFVTAAGITHGMDELYK";
        let r = optimize(protein, BackTable::Ecoli, None, &OptOptions::default()).unwrap();
        assert_eq!(revtrans::protein_of(&r.dna), protein);
        assert!(r.sites_after.is_empty(), "sites left: {:?}", r.sites_after);
        assert_eq!(r.homopolymers_after, 0);
        assert_eq!(r.unknown, Vec::<String>::new());
        assert!(r.swaps > 0, "the default enzyme set (or a homopolymer) occurs in this protein");
    }
}
