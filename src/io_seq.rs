//! GenBank / FASTA / plain sequence import and export, and format dispatch.

use crate::io_dna;
use crate::model::*;
use crate::sequtil;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileKind {
    SnapGeneDna,
    GenBank,
    Fasta,
    Plain,
    /// Sanger sequencing trace (.scf chromatogram)
    Scf,
}

pub fn detect_kind(bytes: &[u8], filename: &str) -> FileKind {
    if io_dna::is_dna_file(bytes) {
        return FileKind::SnapGeneDna;
    }
    if crate::trace::is_scf(bytes) {
        return FileKind::Scf;
    }
    let text = String::from_utf8_lossy(&bytes[..bytes.len().min(4096)]);
    let t = text.trim_start_matches('\u{feff}').trim_start();
    if t.starts_with("LOCUS") || t.contains("\nORIGIN") {
        return FileKind::GenBank;
    }
    if t.starts_with('>') {
        return FileKind::Fasta;
    }
    let lower = filename.to_ascii_lowercase();
    if lower.ends_with(".gb") || lower.ends_with(".gbk") || lower.ends_with(".genbank") {
        return FileKind::GenBank;
    }
    if lower.ends_with(".fa") || lower.ends_with(".fasta") || lower.ends_with(".fna") || lower.ends_with(".fas") {
        return FileKind::Fasta;
    }
    FileKind::Plain
}

/// Read any supported DNA file. The caller sets `doc.path`, `doc.filename` and `doc.doc_id`.
pub fn read_any(bytes: &[u8], filename: &str) -> Result<DnaDoc, String> {
    match detect_kind(bytes, filename) {
        FileKind::SnapGeneDna => io_dna::read_dna(bytes),
        FileKind::GenBank => read_genbank(&String::from_utf8_lossy(bytes), filename),
        FileKind::Fasta => read_fasta(&String::from_utf8_lossy(bytes), filename),
        FileKind::Plain => read_plain(&String::from_utf8_lossy(bytes), filename),
        FileKind::Scf => read_scf(bytes, filename),
    }
}

/// Open a Sanger sequencing trace: the called bases become the document sequence and the
/// chromatogram is kept for the Trace view.
fn read_scf(bytes: &[u8], filename: &str) -> Result<DnaDoc, String> {
    let trace = crate::trace::parse_scf(bytes)?;
    let seq = trace.bases.clone();
    let n = trace.len();
    let samples = trace.samples;
    let version = trace.version.clone();
    let mut doc = DnaDoc::new(0, filename, seq);
    doc.topology = Topology::Linear;
    doc.strandedness = Strandedness::Single;
    let ver = if version.is_empty() { "SCF".to_string() } else { format!("SCF {}", version) };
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
    let seq = sequtil::clean_seq_text(&seq_text);
    if seq.is_empty() {
        return Err("FASTA record has no sequence".to_string());
    }
    let mut doc = DnaDoc::new(0, filename, seq);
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
        }
    }
    let single_base = cleaned.trim().parse::<usize>().is_ok();
    (segs, reverse, single_base)
}

fn read_genbank(text: &str, filename: &str) -> Result<DnaDoc, String> {
    let lines: Vec<&str> = text.lines().collect();
    let mut name = String::new();
    let mut topology = Topology::Linear;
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
    let seq = sequtil::clean_seq_text(&seq_text);
    if seq.is_empty() {
        return Err("GenBank file has no sequence".to_string());
    }
    let mut doc = DnaDoc::new(0, filename, seq);
    doc.topology = topology;
    doc.features = features;
    // A CDS without a /translation qualifier gets one derived from the sequence. The sequence
    // is only known here (after ORIGIN), so this runs after the feature table is parsed.
    for f in doc.features.iter_mut() {
        if f.is_cds() && f.translation().is_none() && f.total_len() >= 3 {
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
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/assets/samples/1. Annotation basics/pDemo2 - Annotated vector.dna");
        let doc = io_dna::read_dna(&std::fs::read(path).unwrap()).unwrap();
        let gb = write_genbank(&doc);
        let doc2 = read_genbank(&gb, "pDemo2.gb").unwrap();
        assert_eq!(doc2.seq, doc.seq);
        assert_eq!(doc2.topology, Topology::Circular);
        assert_eq!(doc2.features.len(), doc.features.len());
        assert!(doc2.features.iter().any(|f| f.name == "GC marker" && f.directionality == 2));
        assert!(doc2.features.iter().any(|f| f.name == "GC alpha-peptide" && f.translation().is_some()));
    }

    #[test]
    fn fasta_roundtrip() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/assets/samples/1. Annotation basics/pDemo2 - Annotated vector.dna");
        let doc = io_dna::read_dna(&std::fs::read(path).unwrap()).unwrap();
        let fa = write_fasta(&doc);
        let doc2 = read_fasta(&fa, "pDemo2.fa").unwrap();
        assert_eq!(doc2.seq, doc.seq);
        assert_eq!(doc2.topology, Topology::Linear);
        assert_eq!(doc2.features.len(), 0);
    }

    #[test]
    fn plain_sequence_read() {
        let doc = read_any(b"atg gtg agc aag\n/ggc gag gag\n", "x.txt").unwrap();
        assert_eq!(doc.seq, b"ATGGTGAGCAAGGGCGAGGAG".to_vec());
    }
}
