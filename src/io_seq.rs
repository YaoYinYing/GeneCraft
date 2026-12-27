//! Sequence file import and export and format dispatch.
//!
//! Readers: SnapGene `.dna`, GenBank, EMBL, FASTA (nucleotide and protein), UniProt flat files,
//! PIR, FASTQ reads, plain sequence text and sequencing traces (SCF and ABI `.ab1`). Export:
//! GenBank, FASTA, feature and primer tables.

use crate::io_dna;
use crate::model::*;
use crate::sequtil;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileKind {
    SnapGeneDna,
    GenBank,
    /// EMBL flat file (nucleotide or protein)
    Embl,
    /// UniProtKB flat file (protein)
    UniProt,
    /// PIR sequence record (nucleotide or protein)
    Pir,
    Fasta,
    /// FASTQ sequencing read (first record)
    Fastq,
    Plain,
    /// Sanger sequencing trace (.scf chromatogram)
    Scf,
    /// ABI sequencing trace (ABIF: .ab1 / .fsa chromatogram)
    Abi,
}

/// True when the text uses any amino-acid letter that cannot occur in a nucleotide sequence.
fn has_amino_acid_letters(seq_text: &str) -> bool {
    seq_text
        .chars()
        .filter(|c| c.is_ascii_alphabetic())
        .any(|c| !matches!(c.to_ascii_uppercase(), 'A' | 'C' | 'G' | 'T' | 'U' | 'R' | 'Y' | 'S' | 'W' | 'K' | 'M' | 'B' | 'D' | 'H' | 'V' | 'N'))
}

/// The first non-empty line of a text.
fn first_line(text: &str) -> &str {
    text.lines().map(|l| l.trim_start_matches('\u{feff}').trim()).find(|l| !l.is_empty()).unwrap_or("")
}

/// True when the text is a UniProtKB flat file: `ID   <entry>   Reviewed;`/`Unreviewed;` and an
/// `SQ   SEQUENCE` block. EMBL files also start with `ID` but never say Reviewed/Unreviewed.
pub fn is_uniprot_text(text: &str) -> bool {
    let first = first_line(text);
    (first.starts_with("ID   ") && (first.contains("Reviewed;") || first.contains("Unreviewed;"))) && text.lines().any(|l| l.starts_with("SQ   SEQUENCE"))
}

/// The molecule kind named by a PIR header line (`>P1;name`, `>DL;name`, …).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PirKind {
    Protein,
    Dna,
    Rna,
}

/// Read the two-letter type code of a PIR header line, e.g. `>DL;HLA:HLA00485` → `Dna`.
pub fn pir_kind(header: &str) -> Option<PirKind> {
    let body = header.strip_prefix('>')?;
    let code = body.get(0..2)?;
    if body.as_bytes().get(2) != Some(&b';') {
        return None;
    }
    match code {
        "P1" | "F1" => Some(PirKind::Protein),
        "DL" | "DC" => Some(PirKind::Dna),
        "RL" | "RC" => Some(PirKind::Rna),
        _ => None,
    }
}

/// True when the text is a PIR record: the first line is a PIR header (`>P1;`, `>DL;`, `>RC;`, …).
pub fn is_pir_text(text: &str) -> bool {
    pir_kind(first_line(text)).is_some()
}

/// True when the text is a FASTQ file: an `@` header line followed by at least one sequence line
/// and a `+` separator line.
pub fn is_fastq_text(text: &str) -> bool {
    let mut lines = text.lines();
    let Some(head) = lines.next() else { return false };
    if !head.starts_with('@') {
        return false;
    }
    let mut seq_lines = 0usize;
    for l in lines {
        if l.starts_with('+') {
            return seq_lines >= 1;
        }
        // a second header before the separator is not a single FASTQ record
        if l.starts_with('@') && seq_lines > 0 {
            return false;
        }
        seq_lines += 1;
    }
    false
}

/// True when the text is an EMBL flat file: an `ID` line and an `SQ` sequence block.
pub fn is_embl_text(text: &str) -> bool {
    first_line(text).starts_with("ID   ") && text.lines().any(|l| l.starts_with("SQ   "))
}

pub fn detect_kind(bytes: &[u8], filename: &str) -> FileKind {
    if io_dna::is_dna_file(bytes) {
        return FileKind::SnapGeneDna;
    }
    if crate::trace::is_scf(bytes) {
        return FileKind::Scf;
    }
    if crate::trace::is_abi(bytes) {
        return FileKind::Abi;
    }
    let text = String::from_utf8_lossy(bytes);
    let t = text.trim_start_matches('\u{feff}').trim_start();
    if t.starts_with("LOCUS") || t.contains("\nORIGIN") {
        return FileKind::GenBank;
    }
    if is_uniprot_text(t) {
        return FileKind::UniProt;
    }
    if is_embl_text(t) {
        return FileKind::Embl;
    }
    if t.starts_with('>') {
        if is_pir_text(t) {
            return FileKind::Pir;
        }
        return FileKind::Fasta;
    }
    if is_fastq_text(t) {
        return FileKind::Fastq;
    }
    let lower = filename.to_ascii_lowercase();
    if lower.ends_with(".gb") || lower.ends_with(".gbk") || lower.ends_with(".genbank") {
        return FileKind::GenBank;
    }
    if lower.ends_with(".fa") || lower.ends_with(".fasta") || lower.ends_with(".fna") || lower.ends_with(".fas") {
        return FileKind::Fasta;
    }
    if lower.ends_with(".embl") || lower.ends_with(".imgt") {
        return FileKind::Embl;
    }
    if lower.ends_with(".pir") {
        return FileKind::Pir;
    }
    if lower.ends_with(".fastq") || lower.ends_with(".fq") {
        return FileKind::Fastq;
    }
    if lower.ends_with(".ab1") || lower.ends_with(".fsa") {
        return FileKind::Abi;
    }
    FileKind::Plain
}

/// Read any supported DNA file. The caller sets `doc.path`, `doc.filename` and `doc.doc_id`.
pub fn read_any(bytes: &[u8], filename: &str) -> Result<DnaDoc, String> {
    match detect_kind(bytes, filename) {
        FileKind::SnapGeneDna => io_dna::read_dna(bytes),
        FileKind::GenBank => read_genbank(&String::from_utf8_lossy(bytes), filename),
        FileKind::Embl => read_embl(&String::from_utf8_lossy(bytes), filename),
        FileKind::UniProt => read_uniprot(&String::from_utf8_lossy(bytes), filename),
        FileKind::Pir => read_pir(&String::from_utf8_lossy(bytes), filename),
        FileKind::Fasta => read_fasta(&String::from_utf8_lossy(bytes), filename),
        FileKind::Fastq => read_fastq(&String::from_utf8_lossy(bytes), filename),
        FileKind::Plain => read_plain(&String::from_utf8_lossy(bytes), filename),
        FileKind::Scf => read_trace(bytes, filename, false),
        FileKind::Abi => read_trace(bytes, filename, true),
    }
}

/// Open a sequencing trace (SCF or ABI): the called bases become the document sequence and the
/// chromatogram is kept for the Trace view.
fn read_trace(bytes: &[u8], filename: &str, abi: bool) -> Result<DnaDoc, String> {
    let trace = if abi { crate::trace::parse_abi(bytes)? } else { crate::trace::parse_scf(bytes)? };
    let seq = trace.bases.clone();
    let n = trace.len();
    let samples = trace.samples;
    let version = trace.version.clone();
    let mut doc = DnaDoc::new(0, filename, seq);
    doc.topology = Topology::Linear;
    doc.strandedness = Strandedness::Single;
    doc.notes.dna_type = "DNA".to_string();
    let ver = if abi {
        if version.is_empty() { "ABI trace".to_string() } else { version.clone() }
    } else if version.is_empty() {
        "SCF".to_string()
    } else {
        format!("SCF {}", version)
    };
    doc.notes.description = format!("Sanger sequencing trace ({}): {} called bases from {} samples. The called bases are the document sequence.", ver, n, samples);
    doc.trace = Some(trace);
    Ok(doc)
}

fn read_plain(text: &str, filename: &str) -> Result<DnaDoc, String> {
    // Reject obvious binary content
    let sample = &text[..text.len().min(512)];
    let bad = sample.bytes().filter(|&b| b < 9 || (b > 13 && b < 32)).count();
    if bad > sample.len() / 20 {
        return Err("Unsupported or binary file format".to_string());
    }
    let seq = sequtil::clean_seq_text(text);
    if seq.is_empty() {
        return Err("No sequence found in file".to_string());
    }
    let mut doc = DnaDoc::new(0, filename, seq);
    doc.topology = Topology::Linear;
    doc.notes.dna_type = "DNA".to_string();
    Ok(doc)
}

fn read_fasta(text: &str, filename: &str) -> Result<DnaDoc, String> {
    // Use the first record only.
    let mut header = String::new();
    let mut seq_text = String::new();
    let mut in_first = false;
    for line in text.lines() {
        let l = line.trim();
        if l.starts_with('>') {
            if in_first {
                break;
            }
            in_first = true;
            header = l[1..].trim().to_string();
        } else if in_first {
            seq_text.push_str(l);
        }
    }
    if !in_first {
        return Err("Not a FASTA file".to_string());
    }
    let lower_name = filename.to_ascii_lowercase();
    if lower_name.ends_with(".faa") || lower_name.ends_with(".prot") || has_amino_acid_letters(&seq_text) {
        // a protein record (e.g. `.faa`): the nucleotide cleaner would drop E, F, I, L, P and Q
        return crate::online::protein_fasta_doc(text, filename);
    }
    let seq = sequtil::clean_seq_text(&seq_text);
    if seq.is_empty() {
        return Err("FASTA record has no sequence".to_string());
    }
    let mut doc = DnaDoc::new(0, filename, seq);
    doc.topology = Topology::Linear;
    doc.notes.dna_type = "DNA".to_string();
    let lower = header.to_ascii_lowercase();
    if lower.contains("circular") || lower.contains(" circ") || lower.ends_with(",circ") || lower.contains("covalently closed") {
        doc.topology = Topology::Circular;
    }
    let mut parts = header.splitn(2, char::is_whitespace);
    let first = parts.next().unwrap_or("").to_string();
    let rest = parts.next().unwrap_or("").trim().to_string();
    if !first.is_empty() {
        doc.notes.custom_label = first;
        doc.notes.use_custom_label = true;
    }
    if !rest.is_empty() {
        doc.notes.description = rest;
    }
    Ok(doc)
}

/// Keep only amino-acid letters (uppercase) and `*` stop marks.
fn clean_protein_text(text: &str) -> Vec<u8> {
    text.bytes().map(|b| b.to_ascii_uppercase()).filter(|b| b.is_ascii_uppercase() || *b == b'*').collect()
}

/// Molecule class of a GenBank `LOCUS` line: `… 4923 bp DNA circular …` → "DNA",
/// `… 513 bp mRNA …` → "mRNA", `… 1698 bp cRNA linear …` → "cRNA".
fn genbank_molecule_type(locus: &str) -> Option<String> {
    locus.split_whitespace().find(|t| t.ends_with("DNA") || t.ends_with("RNA")).map(|t| t.to_string())
}

/// Molecule class of an EMBL `ID` line: `…; circular; genomic DNA; STD; PRO; 9609 BP.` → "DNA",
/// `…; RNA; SYN; 51 BP.` → "RNA".
fn embl_molecule_type(id_line: &str) -> Option<String> {
    id_line
        .split(';')
        .filter_map(|field| field.split_whitespace().last())
        .find(|t| t.ends_with("DNA") || t.ends_with("RNA"))
        .map(|t| t.to_string())
}

/// Read an EMBL flat file (nucleotide or protein). The `FT` feature lines use the same columns
/// as a GenBank feature table (`FT   ` becomes five spaces), so the shared parser is used.
fn read_embl(text: &str, filename: &str) -> Result<DnaDoc, String> {
    let lines: Vec<&str> = text.lines().collect();
    let mut id_line = String::new();
    let mut definition = String::new();
    let mut organism = String::new();
    let mut accession = String::new();
    let mut ft: Vec<String> = Vec::new();
    for l in &lines {
        if let Some(rest) = l.strip_prefix("ID   ") {
            if id_line.is_empty() {
                id_line = rest.trim().to_string();
            }
        } else if let Some(rest) = l.strip_prefix("DE   ") {
            if !definition.is_empty() {
                definition.push(' ');
            }
            definition.push_str(rest.trim());
        } else if let Some(rest) = l.strip_prefix("OS   ") {
            if organism.is_empty() {
                organism = rest.trim().to_string();
            }
        } else if let Some(rest) = l.strip_prefix("AC   ") {
            if accession.is_empty() {
                accession = rest.trim().split(';').next().unwrap_or("").trim().to_string();
            }
        } else if let Some(content) = l.strip_prefix("FT   ") {
            ft.push(format!("     {}", content));
        } else if l.trim() == "FT" {
            ft.push("     ".to_string());
        }
    }
    let ft_refs: Vec<&str> = ft.iter().map(|s| s.as_str()).collect();
    let features = parse_feature_table(&ft_refs);

    // sequence block: after the SQ line, up to //
    let mut seq_lines: Vec<&str> = Vec::new();
    let mut in_seq = false;
    for l in &lines {
        if l.starts_with("SQ   ") {
            in_seq = true;
            continue;
        }
        if in_seq {
            if l.starts_with("//") {
                break;
            }
            seq_lines.push(l);
        }
    }
    let joined = seq_lines.join("\n");

    let name = id_line.split_whitespace().next().unwrap_or("").trim_end_matches(';').to_string();
    let code_tokens: Vec<&str> = id_line.split(|c: char| !c.is_ascii_alphanumeric()).filter(|t| !t.is_empty()).collect();
    let protein = code_tokens.iter().any(|t| t.eq_ignore_ascii_case("PRT"));
    let topology = if id_line.to_ascii_uppercase().contains("CIRCULAR") { Topology::Circular } else { Topology::Linear };
    let seq = if protein { clean_protein_text(&joined) } else { sequtil::clean_seq_text(&joined) };
    if seq.is_empty() {
        return Err("EMBL file has no sequence".to_string());
    }
    let mut doc = DnaDoc::new(0, filename, seq);
    doc.topology = topology;
    doc.features = features;
    if protein {
        doc.is_protein = true;
        doc.strandedness = Strandedness::Single;
        doc.notes.dna_type = "Protein".to_string();
    } else {
        doc.notes.dna_type = embl_molecule_type(&id_line).unwrap_or_else(|| "DNA".to_string());
    }
    for f in doc.features.iter_mut() {
        if !protein && f.is_cds() && f.translation().is_none() && f.total_len() >= 3 {
            let tr = f.compute_translation(&doc.seq, doc.seq.len());
            if !tr.is_empty() {
                f.set_qualifier("translation", &tr);
            }
        }
    }
    doc.next_feature_id = (doc.features.iter().map(|f| f.id).max().unwrap_or(0)) + 1;
    doc.notes.custom_label = if name.is_empty() { filename.to_string() } else { name };
    doc.notes.use_custom_label = false;
    doc.notes.description = definition;
    doc.notes.organism = organism;
    doc.notes.comments = accession;
    Ok(doc)
}

/// Read a UniProtKB flat file (`.txt`) as a protein document.
fn read_uniprot(text: &str, filename: &str) -> Result<DnaDoc, String> {
    let lines: Vec<&str> = text.lines().collect();
    let mut entry = String::new();
    let mut definition = String::new();
    let mut organism = String::new();
    let mut accession = String::new();
    let mut seq_text = String::new();
    let mut in_seq = false;
    for l in &lines {
        if let Some(rest) = l.strip_prefix("ID   ") {
            entry = rest.split_whitespace().next().unwrap_or("").to_string();
        } else if let Some(rest) = l.strip_prefix("AC   ") {
            if accession.is_empty() {
                accession = rest.split(|c: char| c == ';' || c.is_whitespace()).next().unwrap_or("").trim().to_string();
            }
        } else if let Some(rest) = l.strip_prefix("DE   ") {
            if definition.is_empty() {
                if let Some(pos) = rest.find("Full=") {
                    let tail = &rest[pos + 5..];
                    let name = tail.split('{').next().unwrap_or(tail).split(';').next().unwrap_or(tail).trim();
                    if !name.is_empty() {
                        definition = name.to_string();
                    }
                }
            }
        } else if let Some(rest) = l.strip_prefix("OS   ") {
            if organism.is_empty() {
                organism = rest.trim().trim_end_matches('.').to_string();
            }
        } else if l.starts_with("SQ   ") {
            in_seq = true;
        } else if in_seq {
            if l.starts_with("//") {
                break;
            }
            seq_text.push_str(l);
            seq_text.push('\n');
        }
    }
    let seq = clean_protein_text(&seq_text);
    if seq.is_empty() {
        return Err("UniProt entry has no sequence".to_string());
    }
    let mut doc = DnaDoc::new(0, filename, seq);
    doc.topology = Topology::Linear;
    doc.strandedness = Strandedness::Single;
    doc.is_protein = true;
    doc.notes.dna_type = "Protein".to_string();
    doc.notes.custom_label = if entry.is_empty() { filename.to_string() } else { entry };
    doc.notes.use_custom_label = false;
    doc.notes.description = definition;
    doc.notes.organism = organism;
    doc.notes.comments = accession;
    Ok(doc)
}

/// Read a PIR record (`>P1;name`, `>DL;name`, …): the first record of the file.
fn read_pir(text: &str, filename: &str) -> Result<DnaDoc, String> {
    let mut lines = text.lines().map(|l| l.trim()).skip_while(|l| l.is_empty());
    let header = lines.next().ok_or("Not a PIR file")?.to_string();
    let kind = pir_kind(&header).ok_or("Not a PIR file")?;
    let name = header.split_once(';').map(|(_, n)| n.trim().to_string()).unwrap_or_default();
    let mut description = String::new();
    let mut seq_text = String::new();
    let mut first = true;
    for l in lines {
        if l.is_empty() {
            continue;
        }
        if l.starts_with('>') {
            break;
        }
        if first {
            first = false;
            // the line after the header is the description unless it is already sequence
            if !l.chars().all(|c| c.is_ascii_uppercase() || c == ' ' || c == '-' || c == '*') {
                description = l.to_string();
                continue;
            }
        }
        seq_text.push_str(l);
        seq_text.push('\n');
    }
    let seq = match kind {
        PirKind::Protein => clean_protein_text(&seq_text),
        PirKind::Dna | PirKind::Rna => sequtil::clean_seq_text(&seq_text),
    };
    if seq.is_empty() {
        return Err("PIR record has no sequence".to_string());
    }
    let mut doc = DnaDoc::new(0, filename, seq);
    doc.topology = if header.starts_with(">DC;") || header.starts_with(">RC;") { Topology::Circular } else { Topology::Linear };
    if kind == PirKind::Protein {
        doc.is_protein = true;
        doc.strandedness = Strandedness::Single;
        doc.notes.dna_type = "Protein".to_string();
    } else if kind == PirKind::Rna {
        doc.strandedness = Strandedness::Single;
        doc.notes.dna_type = "RNA".to_string();
    } else {
        doc.notes.dna_type = "DNA".to_string();
    }
    if !name.is_empty() {
        doc.notes.custom_label = name;
        doc.notes.use_custom_label = true;
    }
    doc.notes.description = description;
    Ok(doc)
}

/// Read the first record of a FASTQ file (the quality line is not loaded).
fn read_fastq(text: &str, filename: &str) -> Result<DnaDoc, String> {
    let mut lines = text.lines().skip_while(|l| l.trim().is_empty());
    let header_line = lines.next().ok_or("Not a FASTQ file")?;
    let header = header_line.trim_start_matches('\u{feff}').strip_prefix('@').unwrap_or(header_line).trim().to_string();
    let mut seq_text = String::new();
    for l in lines {
        if l.starts_with('+') {
            break;
        }
        seq_text.push_str(l.trim());
    }
    let seq = sequtil::clean_seq_text(&seq_text);
    if seq.is_empty() {
        return Err("FASTQ record has no sequence".to_string());
    }
    let mut doc = DnaDoc::new(0, filename, seq);
    doc.topology = Topology::Linear;
    doc.strandedness = Strandedness::Single;
    doc.notes.dna_type = "DNA".to_string();
    let mut parts = header.splitn(2, char::is_whitespace);
    let first = parts.next().unwrap_or("").to_string();
    let rest = parts.next().unwrap_or("").trim().to_string();
    if !first.is_empty() {
        doc.notes.custom_label = first;
        doc.notes.use_custom_label = true;
    }
    if !rest.is_empty() {
        doc.notes.description = rest;
    }
    Ok(doc)
}

fn parse_gb_location(loc: &str) -> (Vec<(usize, usize)>, bool, bool) {
    let reverse = loc.contains("complement(");
    let mut segs = Vec::new();
    let cleaned: String = loc.chars().filter(|c| c.is_ascii_digit() || *c == '.' || *c == ',' || *c == '^').collect();
    for part in cleaned.split(',') {
        let part = part.trim().trim_matches(|c| c == '^');
        if part.is_empty() {
            continue;
        }
        // remove "single" or "between" style anchors: take digits before '..' and after
        if let Some((a, b)) = part.split_once("..") {
            // a may look like "100^101" -> take first number; b may look like "200^201" -> take last
            let a_num: String = a.chars().take_while(|c| c.is_ascii_digit()).collect();
            let b_num: String = b.chars().take_while(|c| c.is_ascii_digit()).collect();
            if let (Ok(av), Ok(bv)) = (a_num.parse::<usize>(), b_num.parse::<usize>()) {
                if av >= 1 && bv >= av {
                    segs.push((av - 1, bv));
                }
            }
        } else if let Ok(av) = part.parse::<usize>() {
            if av >= 1 {
                segs.push((av - 1, av));
            }
        } else if let Some((a, _)) = part.split_once('^') {
            // a^b (between two bases, e.g. an EMBL variation) is a point: anchor it on base a
            if let Ok(av) = a.parse::<usize>() {
                if av >= 1 {
                    segs.push((av - 1, av));
                }
            }
        }
    }
    let single_base = cleaned.trim().parse::<usize>().is_ok();
    (segs, reverse, single_base)
}

/// Parse GenBank-style feature table lines (the lines after the `FEATURES` header) into features.
fn parse_feature_table(lines: &[&str]) -> Vec<Feature> {
    let mut features: Vec<Feature> = Vec::new();
    let mut i = 0usize;
    // collect feature table lines
    let mut raw_feats: Vec<(String, String, Vec<(String, String)>)> = Vec::new();
    let mut cur_key = String::new();
    let mut cur_loc = String::new();
    let mut cur_quals: Vec<(String, String)> = Vec::new();
    let mut cur_qkey: Option<String> = None;
    let mut cur_qval = String::new();
    let mut in_quote = false;
    let flush_qual = |qkey: &mut Option<String>, qval: &mut String, quals: &mut Vec<(String, String)>| {
        if let Some(k) = qkey.take() {
            quals.push((k, qval.trim().to_string()));
            qval.clear();
        }
    };
    let flush_feat = |key: &mut String, loc: &mut String, quals: &mut Vec<(String, String)>, out: &mut Vec<(String, String, Vec<(String, String)>)>, qkey: &mut Option<String>, qval: &mut String, in_quote: &mut bool| {
        if *in_quote {
            // unclosed quote: ignore
            *in_quote = false;
        }
        flush_qual(qkey, qval, quals);
        if !key.is_empty() {
            out.push((key.clone(), loc.clone(), quals.clone()));
        }
        key.clear();
        loc.clear();
        quals.clear();
    };
    while i < lines.len() {
        let l = lines[i];
        if l.starts_with("ORIGIN") || l.starts_with("//") || (l.starts_with("BASE COUNT") ) || l.starts_with("CONTIG") {
            break;
        }
        if l.trim().is_empty() {
            i += 1;
            continue;
        }
        if let Some(rest) = l.strip_prefix("     ") {
            // either a new feature key or continuation
            if rest.starts_with(' ') {
                // continuation line (location or qualifier)
                let content = rest.trim();
                if let Some(q) = content.strip_prefix('/') {
                    // new qualifier
                    flush_qual(&mut cur_qkey, &mut cur_qval, &mut cur_quals);
                    in_quote = false;
                    if let Some((k, v)) = q.split_once('=') {
                        let k = k.trim().to_string();
                        let v = v.trim();
                        if let Some(vv) = v.strip_prefix('"') {
                            if let Some(inner) = vv.strip_suffix('"') {
                                // check if the closing quote is the real end (not escaped)
                                cur_qkey = Some(k);
                                cur_qval = inner.to_string();
                                in_quote = false;
                                flush_qual(&mut cur_qkey, &mut cur_qval, &mut cur_quals);
                            } else {
                                cur_qkey = Some(k);
                                cur_qval = vv.to_string();
                                in_quote = true;
                            }
                        } else {
                            cur_qkey = Some(k);
                            cur_qval = v.trim_matches('"').to_string();
                            flush_qual(&mut cur_qkey, &mut cur_qval, &mut cur_quals);
                        }
                    } else {
                        // flag qualifier without value, e.g. /pseudo
                        cur_quals.push((q.trim().to_string(), String::new()));
                    }
                } else if in_quote {
                    // continuation of a quoted qualifier value
                    cur_qval.push(' ');
                    if content.ends_with('"') {
                        cur_qval.push_str(&content[..content.len() - 1]);
                        in_quote = false;
                    } else {
                        cur_qval.push_str(content);
                    }
                } else if cur_key.is_empty() {
                    // location continuation
                } else if cur_quals.is_empty() {
                    cur_loc.push_str(&content.replace(' ', ""));
                }
            } else {
                // new feature: key padded to column 21
                flush_feat(&mut cur_key, &mut cur_loc, &mut cur_quals, &mut raw_feats, &mut cur_qkey, &mut cur_qval, &mut in_quote);
                let mut key = String::new();
                let mut loc = String::new();
                let bytes = rest.as_bytes();
                let mut k = 0;
                while k < bytes.len() && bytes[k] != b' ' {
                    key.push(bytes[k] as char);
                    k += 1;
                }
                if k < bytes.len() {
                    loc = rest[k..].trim().replace(' ', "");
                }
                cur_key = key;
                cur_loc = loc;
            }
        }
        i += 1;
    }
    flush_feat(&mut cur_key, &mut cur_loc, &mut cur_quals, &mut raw_feats, &mut cur_qkey, &mut cur_qval, &mut in_quote);
    // convert raw features
    let mut next_id = 1u32;
    for (key, loc, quals) in raw_feats {
        if key == "source" && quals.is_empty() {
            continue;
        }
        let (segs, reverse, single) = parse_gb_location(&loc);
        if segs.is_empty() {
            continue;
        }
        let ftype = if key == "misc_feature" || key == "gene" || key == "CDS" || key == "promoter" || key == "terminator" || key == "rep_origin" || key == "protein_bind" || key == "primer_bind" || key == "mRNA" || key == "tRNA" || key == "rRNA" || key == "ncRNA" || key == "misc_RNA" || key == "regulatory" || key == "RBS" {
            key.clone()
        } else {
            key.clone()
        };
        let dir = if reverse { 2 } else if key == "CDS" || key == "gene" || key == "mRNA" || key == "promoter" || key == "terminator" || key == "rep_origin" || key == "primer_bind" {
            1
        } else {
            0
        };
        let color = default_color_for_type(&ftype).to_string();
        let name = ["label", "gene", "note"]
            .iter()
            .find_map(|want| quals.iter().find(|(k, v)| k == want && !v.is_empty()).map(|(_, v)| v.clone()))
            .unwrap_or_else(|| key.clone());
        let name_short: String = name.chars().take(60).collect();
        let mut f = Feature {
            id: next_id,
            name: if single { name_short } else { name_short },
            ftype: ftype.clone(),
            directionality: dir,
            segments: segs
                .iter()
                .map(|&(s, e)| Segment {
                    name: String::new(),
                    start: s,
                    end: e,
                    color: color.clone(),
                    seg_type: "standard".to_string(),
                    translated: ftype == "CDS",
                })
                .collect(),
            qualifiers: quals,
            visible: true,
            ref_seq: None,
        };
        features.push(f);
        next_id += 1;
    }

    features
}

fn read_genbank(text: &str, filename: &str) -> Result<DnaDoc, String> {
    let lines: Vec<&str> = text.lines().collect();
    let mut name = String::new();
    let mut topology = Topology::Linear;
    let mut is_protein = false;
    let mut molecule_type: Option<String> = None;
    let mut definition = String::new();
    let mut organism = String::new();
    let mut accession = String::new();
    let mut created_by = String::new();
    let mut seq_text = String::new();
    let mut i = 0usize;
    // header lines until FEATURES or ORIGIN
    let mut in_definition = false;
    while i < lines.len() {
        let l = lines[i];
        if l.starts_with("LOCUS") {
            let toks: Vec<&str> = l.split_whitespace().collect();
            if toks.len() > 1 {
                name = toks[1].to_string();
            }
            if toks.iter().any(|t| t.eq_ignore_ascii_case("circular")) {
                topology = Topology::Circular;
            }
            if toks.iter().any(|t| t.eq_ignore_ascii_case("aa")) {
                is_protein = true;
            }
            if molecule_type.is_none() {
                molecule_type = genbank_molecule_type(l);
            }
            in_definition = false;
        } else if l.starts_with("DEFINITION") {
            definition = l[10..].trim().to_string();
            in_definition = true;
        } else if l.starts_with("ACCESSION") {
            accession = l.split_whitespace().nth(1).unwrap_or("").to_string();
            in_definition = false;
        } else if l.starts_with("VERSION") {
            accession = l.split_whitespace().nth(1).unwrap_or("").to_string();
            in_definition = false;
        } else if l.starts_with("  ORGANISM") {
            organism = l[10..].trim().to_string();
            in_definition = false;
        } else if l.starts_with("  SOURCE") {
            in_definition = false;
        } else if l.starts_with("FEATURES") || l.starts_with("ORIGIN") {
            break;
        } else if l.starts_with(' ') && in_definition {
            definition.push(' ');
            definition.push_str(l.trim());
        } else if !l.starts_with(' ') {
            in_definition = false;
        }
        i += 1;
    }
    // find FEATURES start
    let mut features: Vec<Feature> = Vec::new();
    while i < lines.len() && !lines[i].starts_with("FEATURES") {
        if lines[i].starts_with("ORIGIN") {
            break;
        }
        i += 1;
    }
    if i < lines.len() && lines[i].starts_with("FEATURES") {
        i += 1;
        let start = i;
        while i < lines.len() {
            let l = lines[i];
            if l.starts_with("ORIGIN") || l.starts_with("//") || l.starts_with("BASE COUNT") || l.starts_with("CONTIG") {
                break;
            }
            i += 1;
        }
        features = parse_feature_table(&lines[start..i]);
    }
    // ORIGIN section
    let mut in_origin = false;
    for l in &lines[i..] {
        if l.starts_with("ORIGIN") {
            in_origin = true;
            continue;
        }
        if l.starts_with("//") {
            break;
        }
        if in_origin {
            seq_text.push_str(l);
        }
    }
    let seq = if is_protein { clean_protein_text(&seq_text) } else { sequtil::clean_seq_text(&seq_text) };
    if seq.is_empty() {
        return Err("GenBank file has no sequence".to_string());
    }
    let mut doc = DnaDoc::new(0, filename, seq);
    doc.topology = topology;
    doc.features = features;
    if is_protein {
        doc.is_protein = true;
        doc.strandedness = Strandedness::Single;
        doc.notes.dna_type = "Protein".to_string();
    } else {
        doc.notes.dna_type = molecule_type.unwrap_or_else(|| "DNA".to_string());
    }
    // A CDS without a /translation qualifier gets one derived from the sequence. The sequence
    // is only known here (after ORIGIN), so this runs after the feature table is parsed.
    for f in doc.features.iter_mut() {
        if !is_protein && f.is_cds() && f.translation().is_none() && f.total_len() >= 3 {
            let tr = f.compute_translation(&doc.seq, doc.seq.len());
            if !tr.is_empty() {
                f.set_qualifier("translation", &tr);
            }
        }
    }
    doc.next_feature_id = (doc.features.iter().map(|f| f.id).max().unwrap_or(0)) + 1;
    doc.notes.custom_label = if name.is_empty() { filename.to_string() } else { name };
    doc.notes.use_custom_label = false;
    doc.notes.description = definition;
    doc.notes.organism = organism;
    doc.notes.comments = accession;
    doc.notes.created_by = created_by.clone();
    doc.notes.created = String::new();
    Ok(doc)
}

/// Write a GenBank record.
pub fn write_genbank(doc: &DnaDoc) -> String {
    use std::fmt::Write;
    let mut out = String::new();
    let name: String = doc
        .display_name()
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect::<String>()
        .chars()
        .take(16)
        .collect::<String>()
        .to_ascii_uppercase();
    let name = if name.is_empty() { "SEQUENCE".to_string() } else { name };
    let topo = if doc.is_circular() { "circular" } else { "linear" };
    let _ = writeln!(
        out,
        "LOCUS       {:<16} {:>11} bp    DNA     {} SYN 01-JAN-2025",
        name,
        doc.seq.len(),
        topo
    );
    let def = if doc.notes.description.trim().is_empty() {
        format!("{}.", doc.display_name())
    } else {
        doc.notes.description.trim().to_string()
    };
    // wrap definition at 79 chars
    let def_words: Vec<&str> = def.split_whitespace().collect();
    let mut line = String::new();
    let mut first_def = true;
    for w in def_words {
        if line.len() + w.len() + 1 > 67 {
            if first_def {
                let _ = writeln!(out, "DEFINITION  {}.", line.trim_end_matches('.'));
                first_def = false;
            } else {
                let _ = writeln!(out, "            {}", line);
            }
            line.clear();
        }
        if !line.is_empty() {
            line.push(' ');
        }
        line.push_str(w);
    }
    if !line.is_empty() {
        if first_def {
            let _ = writeln!(out, "DEFINITION  {}.", line.trim_end_matches('.'));
        } else {
            let _ = writeln!(out, "            {}", line);
        }
    }
    let _ = writeln!(out, "ACCESSION   {}", if doc.notes.comments.trim().is_empty() { ".".to_string() } else { doc.notes.comments.trim().to_string() });
    let _ = writeln!(out, "VERSION     {}", if doc.notes.comments.trim().is_empty() { ".".to_string() } else { doc.notes.comments.trim().to_string() });
    let _ = writeln!(out, "KEYWORDS    .");
    if !doc.notes.organism.is_empty() {
        let _ = writeln!(out, "SOURCE      {}", doc.notes.organism);
        let _ = writeln!(out, "  ORGANISM  {}", doc.notes.organism);
    } else {
        let _ = writeln!(out, "SOURCE      synthetic DNA construct");
        let _ = writeln!(out, "  ORGANISM  synthetic DNA construct");
    }
    out.push_str("FEATURES             Location/Qualifiers\n");
    let seq_len = doc.seq.len();
    for f in &doc.features {
        let mut loc_parts: Vec<String> = Vec::new();
        for seg in &f.segments {
            let s = seg.start.min(seq_len);
            if doc.is_circular() && seg.end > seq_len && seg.start < seq_len {
                // A segment that wraps the origin is written as its two GenBank ranges, e.g.
                // join(16..18,1..3); the strand operator is applied around the whole location.
                if s + 1 <= seq_len {
                    loc_parts.push(format!("{}..{}", s + 1, seq_len));
                }
                let wrap = seg.end - seq_len;
                if wrap >= 1 {
                    loc_parts.push(format!("1..{}", wrap.min(seq_len)));
                }
            } else if seg.end > s {
                loc_parts.push(format!("{}..{}", s + 1, seg.end.min(seq_len)));
            }
        }
        if loc_parts.is_empty() {
            continue;
        }
        let mut loc = if loc_parts.len() == 1 {
            loc_parts[0].clone()
        } else {
            format!("join({})", loc_parts.join(","))
        };
        if f.directionality == 2 {
            loc = format!("complement({})", loc);
        }
        let _ = writeln!(out, "     {:<16}{}", f.ftype.chars().take(15).collect::<String>(), loc);
        if !f.name.is_empty() && f.name != f.ftype {
            let _ = writeln!(out, "                     /label=\"{}\"", f.name.replace('"', "'"));
        }
        for (k, v) in &f.qualifiers {
            if k == "translation" {
                let tr: String = v.chars().filter(|c| c.is_ascii_alphabetic() || *c == '*').collect();
                if tr.is_empty() {
                    continue;
                }
                // GenBank quotes run over the continuation lines: the opening quote is on the
                // first chunk and the closing quote only on the last one.
                let chunks: Vec<String> = tr
                    .as_bytes()
                    .chunks(57)
                    .map(|c| String::from_utf8_lossy(c).to_string())
                    .collect();
                for (ci, ch) in chunks.iter().enumerate() {
                    let last = ci + 1 == chunks.len();
                    let close = if last { "\"" } else { "" };
                    if ci == 0 {
                        let _ = writeln!(out, "                     /translation=\"{}{}", ch, close);
                    } else {
                        let _ = writeln!(out, "                     {}{}", ch, close);
                    }
                }
            } else if v.is_empty() {
                let _ = writeln!(out, "                     /{}", k);
            } else if matches!(k.as_str(), "codon_start" | "transl_table") {
                let _ = writeln!(out, "                     /{}={}", k, v.trim());
            } else {
                let clean = sequtil::html_to_text(v).replace('"', "'");
                let _ = writeln!(out, "                     /{}=\"{}\"", k, clean);
            }
        }
    }
    out.push_str("ORIGIN\n");
    let seq = &doc.seq;
    let mut pos = 0usize;
    while pos < seq.len() {
        let end = (pos + 60).min(seq.len());
        let _ = write!(out, "{:>9}", pos + 1);
        let mut p = pos;
        while p < end {
            let ge = (p + 10).min(end);
            out.push(' ');
            out.push_str(&String::from_utf8_lossy(&seq[p..ge]).to_lowercase());
            p = ge;
        }
        out.push('\n');
        pos = end;
    }
    out.push_str("//\n");
    out
}

/// Write a FASTA record.
pub fn write_fasta(doc: &DnaDoc) -> String {
    use std::fmt::Write;
    let mut out = format!(">{}", doc.display_name().replace(' ', "_"));
    if !doc.notes.description.trim().is_empty() {
        let _ = write!(out, " {}", doc.notes.description.trim());
    }
    out.push('\n');
    for chunk in doc.seq.chunks(70) {
        out.push_str(&String::from_utf8_lossy(chunk));
        out.push('\n');
    }
    out
}

/// Escape a field for CSV (quotes fields containing commas or quotes, flattens newlines).
fn csv_field(s: &str) -> String {
    let clean = s.replace("\r", " ").replace('\n', " ").trim().to_string();
    if clean.contains(',') || clean.contains('"') {
        format!("\"{}\"", clean.replace('"', "\"\""))
    } else {
        clean
    }
}

/// Feature table as CSV: one row per feature, 1-based inclusive coordinates.
pub fn features_csv(doc: &DnaDoc) -> String {
    use std::fmt::Write;
    let mut out = String::from("Name,Type,Start,End,Length,Direction,Color,Product,Gene,Note\n");
    let len = doc.len().max(1);
    for f in &doc.features {
        let (s, e) = f.span();
        let end_disp = if e > len { e - len } else { e };
        let gene = f.qualifier("gene").map(sequtil::html_to_text).unwrap_or_default();
        let _ = writeln!(
            out,
            "{},{},{},{},{},{},{},{},{},{}",
            csv_field(&f.name),
            csv_field(&f.ftype),
            s + 1,
            end_disp.max(1),
            f.total_len(),
            f.direction_label(),
            f.color(),
            csv_field(&f.product()),
            csv_field(&gene),
            csv_field(&f.note())
        );
    }
    out
}

/// Primer table as CSV: one row per primer with length, Tm, GC% and binding sites.
pub fn primers_csv(doc: &DnaDoc) -> String {
    use std::fmt::Write;
    let mut out = String::from("Name,Sequence,Length,Tm,GC%,Bindings,Description\n");
    for p in &doc.primers {
        let binds: Vec<String> = p
            .bindings
            .iter()
            .map(|b| format!("{}-{}({})", b.start + 1, b.end, if b.bound_strand == 0 { "bottom" } else { "top" }))
            .collect();
        let _ = writeln!(
            out,
            "{},{},{},{:.1},{:.1},{},{}",
            csv_field(&p.name),
            csv_field(&p.sequence),
            p.len(),
            p.tm(),
            p.gc(),
            csv_field(&binds.join("; ")),
            csv_field(&p.description)
        );
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn genbank_roundtrip() {
        let doc = crate::test_fixtures::pbad30();
        let gb = write_genbank(&doc);
        let doc2 = read_genbank(&gb, "pBAD30.gb").unwrap();
        assert_eq!(doc2.seq, doc.seq);
        assert_eq!(doc2.topology, Topology::Circular);
        assert_eq!(doc2.features.len(), doc.features.len());
        assert!(doc2.features.iter().any(|f| f.name == "araC" && f.directionality == 2));
        assert!(doc2.features.iter().any(|f| f.name == "araC" && f.translation().is_some()));
        assert!(doc2.features.iter().any(|f| f.name == "AP(R)" && f.directionality == 1));
    }

    #[test]
    fn fasta_roundtrip() {
        let doc = crate::test_fixtures::pbad30();
        let fa = write_fasta(&doc);
        let doc2 = read_fasta(&fa, "pBAD30.fa").unwrap();
        assert_eq!(doc2.seq, doc.seq);
        assert_eq!(doc2.topology, Topology::Linear);
        assert_eq!(doc2.features.len(), 0);
    }

    #[test]
    fn plain_sequence_read() {
        let doc = read_any(b"atg gtg agc aag\n/ggc gag gag\n", "x.txt").unwrap();
        assert_eq!(doc.seq, b"ATGGTGAGCAAGGGCGAGGAG".to_vec());
    }

    fn bio(rel: &str) -> Vec<u8> {
        crate::biosamples::fixture_bytes(rel)
    }

    #[test]
    fn detects_the_supported_sequence_formats() {
        assert_eq!(detect_kind(b"LOCUS       P 12 bp DNA linear\nORIGIN\n", "p.gb"), FileKind::GenBank);
        assert_eq!(detect_kind(b"ID   X1; SV 1; linear; DNA; 12 BP.\nSQ   Sequence 12 BP;\n", "x.embl"), FileKind::Embl);
        assert_eq!(detect_kind(b"ID   6PGL_ECOLC   Reviewed;   10 AA.\nSQ   SEQUENCE   10 AA;\n", "x.txt"), FileKind::UniProt);
        assert_eq!(detect_kind(b"ID   6PGL_ECOLC   Unreviewed;  10 AA.\nSQ   SEQUENCE   10 AA;\n", "x.txt"), FileKind::UniProt);
        // an EMBL ID line never says Reviewed; the same ID without it stays EMBL
        assert_eq!(detect_kind(b"ID   P1; SV 1; linear; DNA; 12 BP.\nSQ   Sequence 12 BP;\n", "x.txt"), FileKind::Embl);
        assert_eq!(detect_kind(b">P1;HLA:HLA00489\nMITFLP\n", "x.pir"), FileKind::Pir);
        assert_eq!(detect_kind(b">DL;HLA:HLA00485\nATGGGT\n", "x.pir"), FileKind::Pir);
        assert_eq!(detect_kind(b">plain fasta\nACGT\n", "x.fa"), FileKind::Fasta);
        assert_eq!(detect_kind(b"@read1 some text\nACGTACGT\n+\nIIIIIIII\n", "x.fastq"), FileKind::Fastq);
        // an @ line without a + separator is not a FASTQ record
        assert_eq!(detect_kind(b"@not a read\nACGTACGT\nACGT\n", "x.txt"), FileKind::Plain);
        assert_eq!(detect_kind(b"ACGTACGT\n", "x.fastq"), FileKind::Fastq);
        assert_eq!(detect_kind(b"just text\n", "fake.ab1"), FileKind::Abi);
        assert_eq!(detect_kind(b"ID   X1; SV 1; DNA; 12 BP.\n", "x.imgt"), FileKind::Embl);
    }

    #[test]
    fn reads_embl_records_from_the_biosamples_collection() {
        let aaa = bio("embl/AAA03323.embl");
        assert_eq!(detect_kind(&aaa, "AAA03323.embl"), FileKind::Embl);
        let doc = read_any(&aaa, "AAA03323.embl").unwrap();
        assert_eq!(doc.seq.len(), 1545);
        assert_eq!(doc.topology, Topology::Linear);
        assert!(!doc.is_protein);
        assert_eq!(doc.features.len(), 2, "source and CDS: {:?}", doc.features.iter().map(|f| &f.ftype).collect::<Vec<_>>());
        assert!(doc.features.iter().any(|f| f.ftype == "CDS" && f.translation().is_some()), "a CDS without /translation is translated");
        assert!(doc.notes.organism.contains("Anopheles merus"), "{}", doc.notes.organism);
        assert!(doc.notes.description.to_lowercase().contains("amylase"), "{}", doc.notes.description);
        assert!(doc.seq.starts_with(b"ATG"), "the EMBL sequence lines are read: {:?}", &doc.seq[..6.min(doc.seq.len())]);

        let circ = read_any(&bio("embl/AE017046.embl"), "AE017046.embl").unwrap();
        assert_eq!(circ.seq.len(), 9609);
        assert_eq!(circ.topology, Topology::Circular);
        assert_eq!(circ.features.len(), 29, "{:?}", circ.features.iter().map(|f| &f.ftype).collect::<Vec<_>>());
        assert_eq!(circ.features.iter().filter(|f| f.ftype == "CDS").count(), 10);
        assert!(circ.features.iter().any(|f| f.ftype == "CDS" && f.directionality == 2), "complement(...) locations are reverse features");
        assert_eq!(circ.notes.comments, "AE017046");

        let cosmid = read_any(&bio("embl/SC10H5.embl"), "SC10H5.embl").unwrap();
        assert_eq!(cosmid.seq.len(), 4870);
        assert_eq!(cosmid.features.len(), 17);
        assert!(cosmid.features.iter().any(|f| f.ftype == "CDS" && f.directionality == 2), "<1..327 partial locations are read");

        let rna = read_any(&bio("embl/A04195.imgt"), "A04195.imgt").unwrap();
        assert_eq!(rna.seq.len(), 51, "an IMGT file is an EMBL record");

        let prot = read_any(&bio("embl/kipo_prt_sample.embl"), "kipo_prt_sample.embl").unwrap();
        assert!(prot.is_protein);
        assert_eq!(prot.notes.dna_type, "Protein");
        assert_eq!(prot.seq.len(), 111);
        assert_eq!(&prot.seq[..10], b"DVVMTQTPLS");
    }

    #[test]
    fn reads_uniprot_flat_files_as_proteins() {
        let b = bio("uniprot/B1IXL9.txt");
        assert_eq!(detect_kind(&b, "B1IXL9.txt"), FileKind::UniProt);
        let doc = read_any(&b, "B1IXL9.txt").unwrap();
        assert!(doc.is_protein);
        assert_eq!(doc.notes.dna_type, "Protein");
        assert_eq!(doc.seq.len(), 331);
        assert_eq!(&doc.seq[..14], b"MKQTVYIASPESQQ");
        assert_eq!(doc.notes.custom_label, "6PGL_ECOLC");
        assert_eq!(doc.notes.description, "6-phosphogluconolactonase");
        assert_eq!(doc.notes.comments, "B1IXL9");
        assert!(doc.notes.organism.starts_with("Escherichia coli"), "{}", doc.notes.organism);
        let small = read_any(&bio("uniprot/P60137.txt"), "P60137.txt").unwrap();
        assert!(small.is_protein);
        assert_eq!(small.seq.len(), 38);
        assert_eq!(&small.seq[..8], b"MTQSNPNE");
        // an unreviewed entry is a UniProt record too
        let unrev = read_any(&bio("uniprot/F2CXE6.txt"), "F2CXE6.txt").unwrap();
        assert!(unrev.is_protein);
        assert_eq!(unrev.seq.len(), 291);
    }

    #[test]
    fn reads_pir_records_as_dna_or_protein() {
        let dna = read_any(&bio("pir/DMA_nuc.pir"), "DMA_nuc.pir").unwrap();
        assert!(!dna.is_protein);
        assert_eq!(dna.topology, Topology::Linear);
        assert_eq!(dna.seq.len(), 786, "the first record only; '*' is dropped");
        assert_eq!(&dna.seq[..14], b"ATGGGTCATGAACA");
        assert_eq!(dna.notes.custom_label, "HLA:HLA00485");
        assert!(dna.notes.use_custom_label);
        assert!(dna.notes.description.contains("786 bases"), "{}", dna.notes.description);

        let prot = read_any(&bio("pir/DMB_prot.pir"), "DMB_prot.pir").unwrap();
        assert!(prot.is_protein);
        assert_eq!(prot.notes.dna_type, "Protein");
        assert_eq!(prot.seq.len(), 264, "263 residues and the stop");
        assert_eq!(&prot.seq[..14], b"MITFLPLLLGLSLG");
        assert_eq!(prot.seq.last(), Some(&b'*'));
        assert_eq!(prot.notes.custom_label, "HLA:HLA00489");

        // circular DNA and RNA codes
        let circ = read_any(b">DC;ring\nA ring plasmid.\nATGCATGC\n", "ring.pir").unwrap();
        assert_eq!(circ.topology, Topology::Circular);
        let rna = read_any(b">RL;r1\nAn RNA.\nAUGC\n", "r1.pir").unwrap();
        assert_eq!(rna.strandedness, Strandedness::Single);
        assert_eq!(rna.seq, b"AUGC".to_vec());
    }

    #[test]
    fn reads_the_first_record_of_a_fastq_file() {
        let ex = bio("fastq/example.fastq");
        assert_eq!(detect_kind(&ex, "example.fastq"), FileKind::Fastq);
        let doc = read_any(&ex, "example.fastq").unwrap();
        assert_eq!(doc.seq, b"CCCTTCTTGTCTTCAGCGTTTCTCC".to_vec());
        assert_eq!(doc.topology, Topology::Linear);
        assert_eq!(doc.notes.custom_label, "EAS54_6_R1_2_1_413_324");
        assert!(doc.trace.is_none(), "the quality line is not loaded as a chromatogram");
        // lower-case sequence lines are accepted and uppercased; only the first read is kept
        let mixed = read_any(&bio("fastq/misc_dna_original_sanger.fastq"), "misc_dna_original_sanger.fastq").unwrap();
        assert_eq!(mixed.seq, b"ACGTACGTACGTACGTACGTACGTACGTACGTACGTACGTA".to_vec());
        assert!(mixed.notes.description.contains("lower case"), "{}", mixed.notes.description);
        let illumina = read_any(&bio("fastq/illumina_faked.fastq"), "illumina_faked.fastq").unwrap();
        assert_eq!(illumina.seq.len(), 41);
        assert_eq!(illumina.seq.last(), Some(&b'N'));
        // multi-line records: the sequence runs until the '+' line
        let wrapped = read_any(b"@r1 note\nACGT\nACGT\n+\nIIII\nIIII\n", "w.fastq").unwrap();
        assert_eq!(wrapped.seq, b"ACGTACGT".to_vec());
        assert_eq!(wrapped.notes.custom_label, "r1");
        assert_eq!(wrapped.notes.description, "note");
    }

    #[test]
    fn reads_protein_fasta_and_genbank_records_from_the_collection() {
        // protein FASTA in the fasta tab: amino-acid letters must survive (not be cleaned as DNA)
        let faa = read_any(&bio("fasta/NC_005816.faa"), "NC_005816.faa").unwrap();
        assert!(faa.is_protein);
        assert_eq!(faa.seq.len(), 340);
        assert_eq!(&faa.seq[..16], b"MVTFETVMEIKILHKQ");
        assert_eq!(faa.notes.dna_type, "Protein");
        for (rel, len) in [("fasta/pdbaa.fasta", 155), ("fasta/prot.fas", 522), ("fasta/Q5R5X8.fas", 477)] {
            let d = read_any(&bio(rel), rel.rsplit('/').next().unwrap()).unwrap();
            assert!(d.is_protein, "{} is protein", rel);
            assert_eq!(d.seq.len(), len, "{}", rel);
            assert!(d.seq.contains(&b'E') && d.seq.contains(&b'L'), "{} keeps amino-acid letters", rel);
        }
        // a nucleotide FASTA is still DNA
        let fna = read_any(&bio("fasta/NC_005816.fna"), "NC_005816.fna").unwrap();
        assert!(!fna.is_protein);
        assert!(fna.seq.iter().all(|b| matches!(b, b'A' | b'C' | b'G' | b'T' | b'N')), "no amino-acid letters in DNA");

        // a GenBank record whose LOCUS line counts amino acids is a protein
        let gb = bio("genbank/protein_refseq.gb");
        assert_eq!(detect_kind(&gb, "protein_refseq.gb"), FileKind::GenBank);
        let doc = read_any(&gb, "protein_refseq.gb").unwrap();
        assert!(doc.is_protein);
        assert_eq!(doc.notes.dna_type, "Protein");
        assert_eq!(doc.seq.len(), 182);
        assert_eq!(&doc.seq[..12], b"MNNRWILHAAFL");
        assert!(doc.notes.description.contains("interferon beta"), "{}", doc.notes.description);
        assert_eq!(doc.notes.organism, "Mus musculus");
    }

    #[test]
    fn reads_the_snapgene_samples_of_the_collection() {
        let pfa = crate::biosamples::fixture_doc("snapgene/pFA-KanMX4.dna", 1);
        assert_eq!(pfa.seq.len(), 3941);
        assert_eq!(pfa.topology, Topology::Circular);
        assert_eq!(pfa.features.len(), 9, "{:?}", pfa.features.iter().map(|f| &f.name).collect::<Vec<_>>());
        assert!(pfa.features.iter().any(|f| f.name == "SP6 promoter"));
        let sample = crate::biosamples::fixture_doc("snapgene/sample-d.dna", 2);
        assert_eq!(sample.seq.len(), 1000);
        assert_eq!(sample.topology, Topology::Linear);
        assert_eq!(sample.features.len(), 4);
        assert!(sample.features.iter().any(|f| f.name == "FeatureA"));
    }

    #[test]
    fn imported_files_report_their_own_molecule_type_instead_of_synthetic() {
        // GenBank: the molecule class comes from the LOCUS line
        for (rel, kind, want) in [
            ("genbank/pBAD30.gb", "pBAD30.gb", "DNA"),
            ("genbank/NC_000932.gb", "NC_000932.gb", "DNA"),
            ("genbank/cor6_6.gb", "cor6_6.gb", "mRNA"),
            ("genbank/EU851978.gbk", "EU851978.gbk", "cRNA"),
            ("genbank/addgene-plasmid-11664-sequence-180430.gbk", "addgene.gbk", "ds-DNA"),
            ("genbank/protein_refseq.gb", "protein_refseq.gb", "Protein"),
        ] {
            let doc = read_any(&bio(rel), kind).unwrap_or_else(|e| panic!("{}: {}", rel, e));
            assert_eq!(doc.notes.dna_type, want, "{}", rel);
        }
        // EMBL: the molecule class comes from the ID line ("genomic DNA" → DNA, "RNA" → RNA …)
        for (rel, want) in [
            ("embl/AE017046.embl", "DNA"),
            ("embl/AAA03323.embl", "DNA"),
            ("embl/SC10H5.embl", "DNA"),
            ("embl/A04195.imgt", "RNA"),
            ("embl/kipo_prt_sample.embl", "Protein"),
        ] {
            let doc = read_any(&bio(rel), rel.rsplit('/').next().unwrap()).unwrap_or_else(|e| panic!("{}: {}", rel, e));
            assert_eq!(doc.notes.dna_type, want, "{}", rel);
        }
        // FASTA / FASTQ / plain sequence / PIR / sequencing trace
        let fna = read_any(&bio("fasta/NC_005816.fna"), "NC_005816.fna").unwrap();
        assert_eq!(fna.notes.dna_type, "DNA");
        let faa = read_any(&bio("fasta/NC_005816.faa"), "NC_005816.faa").unwrap();
        assert_eq!(faa.notes.dna_type, "Protein");
        let fq = read_any(&bio("fastq/example.fastq"), "example.fastq").unwrap();
        assert_eq!(fq.notes.dna_type, "DNA");
        let plain = read_any(b"ACGTACGTACGT\n", "x.txt").unwrap();
        assert_eq!(plain.notes.dna_type, "DNA");
        let pir_dna = read_any(&bio("pir/DMA_nuc.pir"), "DMA_nuc.pir").unwrap();
        assert_eq!(pir_dna.notes.dna_type, "DNA");
        let pir_prot = read_any(&bio("pir/DMB_prot.pir"), "DMB_prot.pir").unwrap();
        assert_eq!(pir_prot.notes.dna_type, "Protein");
        let pir_rna = read_any(b">RL;r1\nAn RNA.\nAUGC\n", "r1.pir").unwrap();
        assert_eq!(pir_rna.notes.dna_type, "RNA");
        let trace = read_any(&bio("abi/3730.ab1"), "3730.ab1").unwrap();
        assert_eq!(trace.notes.dna_type, "DNA");
        // SnapGene documents keep the Type recorded in their Notes packet
        let sg = crate::biosamples::fixture_doc("snapgene/sample-d.dna", 2);
        assert_eq!(sg.notes.dna_type, "Natural");
        // nothing from a file is tagged as a synthetic construct any more
        for doc in [&fna, &fq, &plain, &pir_dna, &trace] {
            assert_ne!(doc.notes.dna_type, "Synthetic");
        }
    }
}
