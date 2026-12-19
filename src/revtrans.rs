//! Reverse translation (back-translation): protein sequence → coding DNA.
//!
//! Every amino acid is written with one preferred codon: either from a built-in table (the most
//! frequent codon in *E. coli*, human or *S. cerevisiae*) or from the codon usage of a document
//! of interest (falling back to the built-in table for amino acids that do not occur in it).

use crate::codon::CodonUsage;
use crate::sequtil;

/// Built-in back-translation tables: one preferred codon per amino acid.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BackTable {
    Ecoli,
    Human,
    Yeast,
}

impl BackTable {
    pub const ALL: [BackTable; 3] = [BackTable::Ecoli, BackTable::Human, BackTable::Yeast];

    pub fn label(self) -> &'static str {
        match self {
            BackTable::Ecoli => "E. coli (most frequent codons)",
            BackTable::Human => "Human (most frequent codons)",
            BackTable::Yeast => "S. cerevisiae (most frequent codons)",
        }
    }

    /// Preferred codon for a single-letter amino acid code (`b'*'` for stop).
    pub fn preferred(self, aa: u8) -> Option<[u8; 3]> {
        let table: &[(u8, &[u8; 3])] = match self {
            BackTable::Ecoli => &[
                (b'A', b"GCT"), (b'C', b"TGC"), (b'D', b"GAT"), (b'E', b"GAA"), (b'F', b"TTC"),
                (b'G', b"GGT"), (b'H', b"CAT"), (b'I', b"ATT"), (b'K', b"AAA"), (b'L', b"CTG"),
                (b'M', b"ATG"), (b'N', b"AAC"), (b'P', b"CCG"), (b'Q', b"CAG"), (b'R', b"CGT"),
                (b'S', b"TCT"), (b'T', b"ACC"), (b'V', b"GTT"), (b'W', b"TGG"), (b'Y', b"TAT"),
                (b'*', b"TAA"),
            ],
            BackTable::Human => &[
                (b'A', b"GCC"), (b'C', b"TGC"), (b'D', b"GAC"), (b'E', b"GAG"), (b'F', b"TTC"),
                (b'G', b"GGC"), (b'H', b"CAC"), (b'I', b"ATC"), (b'K', b"AAG"), (b'L', b"CTG"),
                (b'M', b"ATG"), (b'N', b"AAC"), (b'P', b"CCC"), (b'Q', b"CAG"), (b'R', b"CGG"),
                (b'S', b"AGC"), (b'T', b"ACC"), (b'V', b"GTG"), (b'W', b"TGG"), (b'Y', b"TAC"),
                (b'*', b"TGA"),
            ],
            BackTable::Yeast => &[
                (b'A', b"GCT"), (b'C', b"TGT"), (b'D', b"GAT"), (b'E', b"GAA"), (b'F', b"TTC"),
                (b'G', b"GGT"), (b'H', b"CAT"), (b'I', b"ATT"), (b'K', b"AAA"), (b'L', b"TTG"),
                (b'M', b"ATG"), (b'N', b"AAT"), (b'P', b"CCA"), (b'Q', b"CAA"), (b'R', b"AGA"),
                (b'S', b"TCT"), (b'T', b"ACT"), (b'V', b"GTT"), (b'W', b"TGG"), (b'Y', b"TAT"),
                (b'*', b"TAA"),
            ],
        };
        table.iter().find(|(a, _)| *a == aa).map(|(_, c)| **c)
    }
}

/// Codon for `aa`: the document's most frequent codon when that amino acid occurs in it,
/// otherwise the built-in table.
pub fn pick_codon(aa: u8, table: BackTable, usage: Option<&CodonUsage>) -> Option<[u8; 3]> {
    if let Some(u) = usage {
        if let Some(c) = u.preferred_codon(aa) {
            return Some(c);
        }
    }
    table.preferred(aa)
}

fn three_letter_code(tok: &str) -> Option<u8> {
    let low = tok.to_ascii_lowercase();
    let t = low.as_str();
    Some(match t {
        "ala" => b'A', "arg" => b'R', "asn" => b'N', "asp" => b'D', "cys" => b'C',
        "gln" => b'Q', "glu" => b'E', "gly" => b'G', "his" => b'H', "ile" => b'I',
        "leu" => b'L', "lys" => b'K', "met" => b'M', "phe" => b'F', "pro" => b'P',
        "ser" => b'S', "thr" => b'T', "trp" => b'W', "tyr" => b'Y', "val" => b'V',
        "stop" | "ter" | "end" | "***" => b'*',
        _ => return None,
    })
}

fn is_aa_letter(c: char) -> bool {
    matches!(c.to_ascii_uppercase(), 'A' | 'C' | 'D' | 'E' | 'F' | 'G' | 'H' | 'I' | 'K' | 'L' | 'M' | 'N' | 'P' | 'Q' | 'R' | 'S' | 'T' | 'V' | 'W' | 'Y' | '*')
}

fn looks_like_protein(text: &str) -> bool {
    let letters: Vec<char> = text.chars().filter(|c| !c.is_whitespace() && *c != '-').collect();
    !letters.is_empty() && letters.iter().all(|c| is_aa_letter(*c))
}

/// Parse a protein sequence into single-letter codes. Accepts one-letter codes (case-insensitive,
/// whitespace ignored, `*` for stop) as well as three-letter codes separated by spaces or dashes
/// (`Met Ala Gly`). Characters that cannot be read are returned as the second value.
pub fn parse_protein(text: &str) -> (Vec<u8>, String) {
    // three-letter form: every token is a known three-letter amino acid name
    let tokens: Vec<&str> = text.split(|c: char| c.is_whitespace() || c == '-' || c == ',' || c == ';').filter(|t| !t.is_empty()).collect();
    let tok_code = |t: &str| -> Option<u8> { if t == "*" { Some(b'*') } else { three_letter_code(t) } };
    if !tokens.is_empty() && tokens.iter().all(|t| tok_code(t).is_some()) {
        return (tokens.iter().filter_map(|t| tok_code(t)).collect(), String::new());
    }
    if !looks_like_protein(text) {
        // mixed / ambiguous text: read what looks like three-letter codes, fall back to letters
        let mut out: Vec<u8> = Vec::new();
        let mut bad = String::new();
        let mut i = 0usize;
        while i < tokens.len() {
            if let Some(c) = tok_code(tokens[i]) {
                out.push(c);
                i += 1;
                continue;
            }
            bad.push_str(tokens[i]);
            bad.push(' ');
            i += 1;
        }
        if !out.is_empty() {
            return (out, bad.trim().to_string());
        }
    }
    let mut out: Vec<u8> = Vec::new();
    let mut skipped = String::new();
    for ch in text.chars() {
        if ch.is_whitespace() || ch == '-' || ch == '.' || ch.is_ascii_digit() {
            continue;
        }
        let up = ch.to_ascii_uppercase();
        if is_aa_letter(up) {
            out.push(up as u8);
        } else if !skipped.contains(ch) {
            skipped.push(ch);
        }
    }
    (out, skipped)
}

#[derive(Clone, Debug)]
pub struct RevTransResult {
    pub dna: Vec<u8>,
    pub residues: usize,
    /// GC content of the DNA, percent.
    pub gc: f32,
    /// Non-blocking remarks (ignored characters, missing stop codon, …).
    pub warnings: Vec<String>,
}

/// Reverse-translate a protein sequence. `usage` (typically the codon usage of a document)
/// overrides the built-in table for the amino acids it contains.
pub fn reverse_translate(text: &str, table: BackTable, usage: Option<&CodonUsage>) -> Result<RevTransResult, String> {
    let (residues, skipped) = parse_protein(text);
    if residues.is_empty() {
        return Err("Enter a protein sequence (one-letter or three-letter amino acid codes).".to_string());
    }
    let mut dna: Vec<u8> = Vec::with_capacity(residues.len() * 3);
    let mut warnings: Vec<String> = Vec::new();
    let mut dropped: Vec<char> = Vec::new();
    for &aa in &residues {
        match pick_codon(aa, table, usage) {
            Some(c) => dna.extend_from_slice(&c),
            None => {
                let ch = aa as char;
                if !dropped.contains(&ch) {
                    dropped.push(ch);
                }
            }
        }
    }
    if !skipped.is_empty() {
        warnings.push(format!("Ignored characters that are not amino acids: {}", skipped));
    }
    if !dropped.is_empty() {
        let list: String = dropped.iter().collect();
        warnings.push(format!("No codon could be chosen for: {}", list));
    }
    if dna.is_empty() {
        return Err("No amino acid could be translated.".to_string());
    }
    let gc = if dna.is_empty() {
        0.0
    } else {
        let gc = dna.iter().filter(|b| matches!(b, b'G' | b'C' | b'g' | b'c')).count();
        gc as f32 * 100.0 / dna.len() as f32
    };
    Ok(RevTransResult { dna, residues: residues.len(), gc, warnings })
}

/// Translate a coding DNA sequence in frame 1 to single-letter protein text (helper for tests and
/// for filling the protein box from a CDS feature).
pub fn protein_of(dna: &[u8]) -> String {
    let mut out = String::new();
    for chunk in dna.chunks(3) {
        if chunk.len() < 3 {
            break;
        }
        out.push(sequtil::codon_aa([chunk[0], chunk[1], chunk[2]]));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::codon;

    #[test]
    fn every_amino_acid_has_a_preferred_codon_in_every_table() {
        for t in BackTable::ALL {
            for aa in b"ACDEFGHIKLMNPQRSTVWY*" {
                let c = t.preferred(*aa).unwrap_or_else(|| panic!("{} missing for {}", t.label(), *aa as char));
                assert_eq!(sequtil::codon_aa(c) as u8, *aa, "{} -> {}", t.label(), String::from_utf8_lossy(&c));
            }
        }
    }

    #[test]
    fn reverse_translation_round_trips_a_protein() {
        let protein = "MVSKGEELFTGVVPILVELDGDVNGHKFSVSGEGEGDATYGKLTLKFICT";
        let r = reverse_translate(protein, BackTable::Ecoli, None).unwrap();
        assert_eq!(r.residues, protein.len());
        assert_eq!(r.dna.len(), protein.len() * 3);
        assert_eq!(protein_of(&r.dna), protein);
        assert!(r.warnings.is_empty());
        // E. coli preferred codons are used
        assert_eq!(&r.dna[0..3], b"ATG");
        assert_eq!(&r.dna[3..6], b"GTT");
        assert!(r.gc > 40.0 && r.gc < 70.0);
    }

    #[test]
    fn accepts_three_letter_codes_lowercase_and_stop() {
        let (a, skipped) = parse_protein("Met Ala Gly Stop");
        assert_eq!(a, b"MAG*");
        assert!(skipped.is_empty());
        let (b, _) = parse_protein("met-ala-gly");
        assert_eq!(b, b"MAG");
        let (b2, _) = parse_protein("met-ala-gly-Stop");
        assert_eq!(b2, b"MAG*");
        let (b3, _) = parse_protein("Met-Ala-Gly-***");
        assert_eq!(b3, b"MAG*");
        let (c, _) = parse_protein("atg gct ggc taa".to_ascii_uppercase().as_str());
        assert_eq!(c, b"ATG GCT GGC TAA".iter().copied().filter(|b| *b != b' ').collect::<Vec<u8>>());
        let r = reverse_translate("Met Ala Gly *", BackTable::Human, None).unwrap();
        assert_eq!(String::from_utf8(r.dna.clone()).unwrap(), "ATGGCCGGCTGA"); // ATG GCC GGC TGA
        assert_eq!(protein_of(&r.dna), "MAG*");
        let r2 = reverse_translate("MAG*", BackTable::Human, None).unwrap();
        assert_eq!(String::from_utf8(r2.dna).unwrap(), "ATGGCCGGCTGA");
    }

    #[test]
    fn document_codon_usage_overrides_the_builtin_table() {
        // a document that only uses GCG for alanine and GAA for glutamate
        let seq = b"ATGGCGGCGGCGGAAGCGGAAGCGGCGGCGGAA";
        let usage = codon::codon_usage(seq);
        let r = reverse_translate("MAAAE", BackTable::Ecoli, Some(&usage)).unwrap();
        assert_eq!(r.dna, b"ATGGCGGCGGCGGAA".to_vec());
        // amino acids absent from the document fall back to the built-in table
        let r2 = reverse_translate("MK", BackTable::Ecoli, Some(&usage)).unwrap();
        assert_eq!(&r2.dna[3..6], b"AAA");
    }

    #[test]
    fn bad_input_gives_messages_and_warnings() {
        let e = reverse_translate("   ", BackTable::Ecoli, None).unwrap_err();
        assert!(e.contains("protein sequence"), "{}", e);
        let e2 = reverse_translate("12345 678", BackTable::Ecoli, None).unwrap_err();
        assert!(e2.contains("protein sequence"), "{}", e2);
        let r = reverse_translate("MKGZ", BackTable::Ecoli, None).unwrap();
        assert_eq!(protein_of(&r.dna), "MKG");
        assert!(!r.warnings.is_empty());
    }
}
