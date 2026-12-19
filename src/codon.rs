//! Codon usage statistics: counts and frequencies of the 64 codons grouped by amino acid.

use crate::sequtil;

#[derive(Clone, Debug, PartialEq)]
pub struct CodonCount {
    pub codon: [u8; 3],
    pub count: u32,
    /// Frequency per 1,000 codons of the analysed sequence.
    pub per_thousand: f32,
    /// Share of this codon within its own amino acid (0..=1).
    pub fraction: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AminoAcidUsage {
    /// Single-letter code, or `b'*'` for the stop codons.
    pub aa: u8,
    /// Three-letter name (`Ala`, `Arg`, ... `Stop`).
    pub name: &'static str,
    pub codons: Vec<CodonCount>,
    /// Number of codons coding for this amino acid.
    pub total: u32,
    /// Share of all analysed codons (0..=1).
    pub fraction: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CodonUsage {
    pub groups: Vec<AminoAcidUsage>,
    pub total_codons: u32,
    /// GC content at third codon positions (percent).
    pub gc3: f32,
    /// GC content over all three codon positions (percent).
    pub gc: f32,
}

/// Amino acids in display order (alphabetical by single-letter code, stop codons last).
const AA_ORDER: &[u8] = b"ACDEFGHIKLMNPQRSTVWY*";
/// Base order used to enumerate the 64 codons.
const BASES: [u8; 4] = [b'T', b'C', b'A', b'G'];

fn base_index(b: u8) -> Option<usize> {
    match b.to_ascii_uppercase() {
        b'T' | b'U' => Some(0),
        b'C' => Some(1),
        b'A' => Some(2),
        b'G' => Some(3),
        _ => None,
    }
}

/// Count codons in reading frame 1 starting at the first base; codons that contain a
/// character other than A/C/G/T/U are skipped.
pub fn count_codons(seq: &[u8]) -> ([u32; 64], u32) {
    let mut counts = [0u32; 64];
    let mut total = 0u32;
    let mut i = 0usize;
    while i + 3 <= seq.len() {
        if let (Some(a), Some(b), Some(c)) = (base_index(seq[i]), base_index(seq[i + 1]), base_index(seq[i + 2])) {
            counts[a * 16 + b * 4 + c] += 1;
            total += 1;
        }
        i += 3;
    }
    (counts, total)
}

/// Codon usage table for a coding sequence (frame 1).
pub fn codon_usage(seq: &[u8]) -> CodonUsage {
    let (counts, total) = count_codons(seq);
    let mut groups: Vec<AminoAcidUsage> = Vec::with_capacity(AA_ORDER.len());
    let mut gc_pos = 0u32;
    let mut gc3 = 0u32;
    for &aa in AA_ORDER {
        let mut rows: Vec<(CodonCount, usize)> = Vec::new();
        let mut aa_total = 0u32;
        for a in 0..4 {
            for b in 0..4 {
                for c in 0..4 {
                    let codon = [BASES[a], BASES[b], BASES[c]];
                    if sequtil::codon_aa(codon) as u8 != aa {
                        continue;
                    }
                    let cnt = counts[a * 16 + b * 4 + c];
                    aa_total += cnt;
                    if matches!(codon[0], b'G' | b'C') {
                        gc_pos += cnt;
                    }
                    if matches!(codon[1], b'G' | b'C') {
                        gc_pos += cnt;
                    }
                    if matches!(codon[2], b'G' | b'C') {
                        gc_pos += cnt;
                        gc3 += cnt;
                    }
                    rows.push((
                        CodonCount {
                            codon,
                            count: cnt,
                            per_thousand: if total > 0 { cnt as f32 * 1000.0 / total as f32 } else { 0.0 },
                            fraction: 0.0,
                        },
                        a,
                    ));
                }
            }
        }
        // scale each codon's share once the amino-acid total is known
        let codons: Vec<CodonCount> = rows
            .into_iter()
            .map(|(mut row, _)| {
                row.fraction = if aa_total > 0 { row.count as f32 / aa_total as f32 } else { 0.0 };
                row
            })
            .collect();
        let name: &'static str = if aa == b'*' { "Stop" } else { sequtil::aa_three_letter(aa as char) };
        groups.push(AminoAcidUsage {
            aa,
            name,
            codons,
            total: aa_total,
            fraction: if total > 0 { aa_total as f32 / total as f32 } else { 0.0 },
        });
    }
    let t = total.max(1) as f32;
    CodonUsage {
        groups,
        total_codons: total,
        gc3: gc3 as f32 * 100.0 / t,
        gc: gc_pos as f32 * 100.0 / (t * 3.0),
    }
}

impl CodonUsage {
    /// Number of distinct codons that occur at least once.
    pub fn distinct_codons(&self) -> usize {
        self.groups.iter().flat_map(|g| g.codons.iter()).filter(|c| c.count > 0).count()
    }
    /// Most frequently used codon among the given amino acid (or `None` when it does not occur).
    pub fn preferred_codon(&self, aa: u8) -> Option<[u8; 3]> {
        self.groups
            .iter()
            .find(|g| g.aa == aa)
            .and_then(|g| g.codons.iter().filter(|c| c.count > 0).max_by_key(|c| c.count).map(|c| c.codon))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_a_small_coding_sequence() {
        // ATG AAA TTT GGG CCC -> M K F G P
        let u = codon_usage(b"ATGAAATTTGGGCCC");
        assert_eq!(u.total_codons, 5);
        assert_eq!(u.distinct_codons(), 5);
        let group = |aa: u8| u.groups.iter().find(|g| g.aa == aa).unwrap();
        assert_eq!(group(b'M').name, "Met");
        assert_eq!(group(b'M').total, 1);
        assert_eq!(group(b'M').codons.len(), 1);
        assert_eq!(group(b'M').codons[0].codon, *b"ATG");
        assert!((group(b'M').codons[0].fraction - 1.0).abs() < 1e-6);
        assert_eq!(group(b'K').codons.len(), 2, "AAA and AAG code for Lys");
        let aaa = group(b'K').codons.iter().find(|c| c.codon == *b"AAA").unwrap();
        assert_eq!(aaa.count, 1);
        assert!((aaa.per_thousand - 200.0).abs() < 1e-3);
        assert_eq!(u.groups.iter().map(|g| g.total).sum::<u32>(), 5);
        assert_eq!(u.groups.len(), 21, "20 amino acids + stop");
        let stop = group(b'*');
        assert_eq!(stop.name, "Stop");
        assert_eq!(stop.codons.len(), 3);
        assert_eq!(stop.total, 0);
        // third positions: G, A, T, G, C -> 3 of 5 are GC
        assert!((u.gc3 - 60.0).abs() < 1e-4);
        // all positions: G count = 1 + 3 + 3 = 7 of 15
        assert!((u.gc - 46.6667).abs() < 0.01);
        assert_eq!(u.preferred_codon(b'K'), Some(*b"AAA"));
        assert_eq!(u.preferred_codon(b'W'), None);
    }

    #[test]
    fn skips_ambiguous_codons_and_handles_empty_input() {
        let u = codon_usage(b"ATGNNNCCCTRA");
        assert_eq!(u.total_codons, 2, "only ATG and CCC are complete unambiguous codons");
        let empty = codon_usage(b"");
        assert_eq!(empty.total_codons, 0);
        assert_eq!(empty.groups.len(), 21);
        assert!(empty.groups.iter().all(|g| g.total == 0));
        assert_eq!(empty.gc3, 0.0);
        // RNA U is read as T
        let rna = codon_usage(b"AUGUUUUAA");
        assert_eq!(rna.total_codons, 3);
        assert_eq!(rna.groups.iter().find(|g| g.aa == b'*').unwrap().total, 1);
    }

    #[test]
    fn every_codon_belongs_to_exactly_one_group() {
        let u = codon_usage(b"");
        let n: usize = u.groups.iter().map(|g| g.codons.len()).sum();
        assert_eq!(n, 64);
        let mut all: Vec<[u8; 3]> = u.groups.iter().flat_map(|g| g.codons.iter().map(|c| c.codon)).collect();
        all.sort();
        all.dedup();
        assert_eq!(all.len(), 64);
    }
}
