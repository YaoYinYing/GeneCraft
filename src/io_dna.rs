//! Reader and writer for the binary DNA document format (.dna) used by the original app.
//!
//! Layout: a sequence of blocks, each `[type: u8][length: u32 BE][payload]`.
//!  - 0x09  magic header "SnapGene" + version bytes
//!  - 0x00  DNA sequence: 1 byte flags (bit0 circular, bit1 double-stranded) + sequence
//!  - 0x0A  Features XML
//!  - 0x05  Primers XML
//!  - 0x06  Notes XML
//!  - other blocks (enzyme cache, history, visibility) are ignored on read.

use crate::model::*;
use crate::sequtil;
use quick_xml::events::Event;
use quick_xml::Reader;
use std::collections::HashMap;

fn be_u32(b: &[u8]) -> u32 {
    u32::from_be_bytes([b[0], b[1], b[2], b[3]])
}

fn push_block(out: &mut Vec<u8>, typ: u8, payload: &[u8]) {
    out.push(typ);
    out.extend_from_slice(&(payload.len() as u32).to_be_bytes());
    out.extend_from_slice(payload);
}

fn attrs_of(e: &quick_xml::events::BytesStart) -> HashMap<String, String> {
    let mut m = HashMap::new();
    for a in e.attributes().flatten() {
        let k = String::from_utf8_lossy(a.key.as_ref()).to_string();
        let v = a
            .unescape_value()
            .map(|c| c.into_owned())
            .unwrap_or_default();
        m.insert(k, v);
    }
    m
}

fn text_decode(e: &quick_xml::events::BytesText) -> String {
    let raw = e.decode().map(|c| c.into_owned()).unwrap_or_default();
    quick_xml::escape::unescape(&raw)
        .map(|c| c.into_owned())
        .unwrap_or(raw)
}

/// Parse the DNA sequence block payload.
fn parse_dna_block(p: &[u8]) -> (Vec<u8>, Topology, Strandedness) {
    if p.is_empty() {
        return (Vec::new(), Topology::Linear, Strandedness::Double);
    }
    let flags = p[0];
    let seq: Vec<u8> = p[1..]
        .iter()
        .map(|b| b.to_ascii_uppercase())
        .collect();
    let topology = if flags & 0x01 != 0 {
        Topology::Circular
    } else {
        Topology::Linear
    };
    let strandedness = if flags & 0x02 != 0 {
        Strandedness::Double
    } else {
        Strandedness::Single
    };
    (seq, topology, strandedness)
}

fn resolve_general_ref(r: &quick_xml::events::BytesRef) -> String {
    let name = String::from_utf8_lossy(r.as_ref()).to_string();
    if name.starts_with('#') {
        r.xml10_content().map(|c| c.to_string()).unwrap_or_default()
    } else {
        quick_xml::escape::resolve_xml_entity(&name).map(|c| c.to_string()).unwrap_or_default()
    }
}

fn parse_features_xml(xml: &str, seq_len: usize) -> Result<Vec<Feature>, String> {
    let mut reader = Reader::from_str(xml);
    let mut out: Vec<Feature> = Vec::new();
    let mut cur: Option<Feature> = None;
    let mut q_name: Option<String> = None;
    let mut id_counter = 0u32;
    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) => {
                let tag = String::from_utf8_lossy(e.name().as_ref()).to_string();
                match tag.as_str() {
                    "Feature" => {
                        let a = attrs_of(&e);
                        id_counter += 1;
                        cur = Some(Feature {
                            id: id_counter,
                            name: a.get("name").cloned().unwrap_or_default(),
                            ftype: a.get("type").cloned().unwrap_or_else(|| "misc_feature".into()),
                            directionality: a
                                .get("directionality")
                                .and_then(|v| v.parse().ok())
                                .unwrap_or(0),
                            segments: Vec::new(),
                            qualifiers: Vec::new(),
                            visible: true,
                            // reference sequence of an edited feature (stored by GeneCraft so
                            // mutation labels survive saving and reopening the document)
                            ref_seq: a.get("geneCraftRefSeq").and_then(|v| {
                                let dna: Vec<u8> = v.bytes().filter(|b| b.is_ascii_alphabetic()).map(|b| b.to_ascii_uppercase()).collect();
                                if dna.is_empty() { None } else { Some(dna) }
                            }),
                        });
                    }
                    "Segment" => {
                        if let Some(f) = cur.as_mut() {
                            let a = attrs_of(&e);
                            if let Some((s, en)) = a.get("range").and_then(|r| sequtil::parse_range(r, seq_len)) {
                                f.segments.push(Segment {
                                    name: a.get("name").cloned().unwrap_or_default(),
                                    start: s,
                                    end: en,
                                    color: a.get("color").cloned().unwrap_or_else(|| "#99ccff".into()),
                                    seg_type: a.get("type").cloned().unwrap_or_else(|| "standard".into()),
                                    translated: a.get("translated").map(|v| v == "1").unwrap_or(false),
                                });
                            }
                        }
                    }
                    "Q" => {
                        let a = attrs_of(&e);
                        q_name = a.get("name").cloned();
                    }
                    "V" => {
                        if let (Some(f), Some(qn)) = (cur.as_mut(), q_name.as_ref()) {
                            let a = attrs_of(&e);
                            let val = a
                                .get("text")
                                .or_else(|| a.get("int"))
                                .cloned()
                                .unwrap_or_default();
                            f.qualifiers.push((qn.clone(), val));
                        }
                    }
                    _ => {}
                }
            }
            Ok(Event::Empty(e)) => {
                let tag = String::from_utf8_lossy(e.name().as_ref()).to_string();
                match tag.as_str() {
                    "Segment" => {
                        if let Some(f) = cur.as_mut() {
                            let a = attrs_of(&e);
                            if let Some((s, en)) = a.get("range").and_then(|r| sequtil::parse_range(r, seq_len)) {
                                f.segments.push(Segment {
                                    name: a.get("name").cloned().unwrap_or_default(),
                                    start: s,
                                    end: en,
                                    color: a.get("color").cloned().unwrap_or_else(|| "#99ccff".into()),
                                    seg_type: a.get("type").cloned().unwrap_or_else(|| "standard".into()),
                                    translated: a.get("translated").map(|v| v == "1").unwrap_or(false),
                                });
                            }
                        }
                    }
                    "V" => {
                        if let (Some(f), Some(qn)) = (cur.as_mut(), q_name.as_ref()) {
                            let a = attrs_of(&e);
                            let val = a
                                .get("text")
                                .or_else(|| a.get("int"))
                                .cloned()
                                .unwrap_or_default();
                            f.qualifiers.push((qn.clone(), val));
                        }
                    }
                    _ => {}
                }
            }
            Ok(Event::End(e)) => {
                let tag = String::from_utf8_lossy(e.name().as_ref()).to_string();
                if tag == "Q" {
                    q_name = None;
                } else if tag == "Feature" {
                    if let Some(f) = cur.take() {
                        if !f.segments.is_empty() {
                            out.push(f);
                        }
                    }
                }
            }
            Ok(Event::Eof) => break,
            Err(e) => return Err(format!("The feature annotations in this file are damaged: {}", e)),
            _ => {}
        }
    }
    Ok(out)
}

fn parse_primers_xml(xml: &str, seq_len: usize) -> Result<Vec<Primer>, String> {
    let mut reader = Reader::from_str(xml);
    let mut out: Vec<Primer> = Vec::new();
    let mut cur: Option<Primer> = None;
    let mut id_counter = 0u32;
    let mut handle = |tag: &str, e: &quick_xml::events::BytesStart, cur: &mut Option<Primer>| {
        match tag {
            "Primer" => {
                let a = attrs_of(e);
                id_counter += 1;
                *cur = Some(Primer {
                    id: id_counter,
                    name: a.get("name").cloned().unwrap_or_default(),
                    sequence: a
                        .get("sequence")
                        .cloned()
                        .unwrap_or_default()
                        .to_ascii_uppercase(),
                    description: a
                        .get("description")
                        .map(|d| sequtil::html_to_text(d))
                        .unwrap_or_default(),
                    visible: a.get("visible").map(|v| v != "0").unwrap_or(true),
                    bindings: Vec::new(),
                    date_added: a.get("dateAdded").cloned().unwrap_or_default(),
                    mutagenesis: a.get("mutagenesis").map(|v| v == "1").unwrap_or(false),
                });
            }
            "BindingSite" => {
                if let Some(p) = cur.as_mut() {
                    let a = attrs_of(e);
                    if a.get("simplified").map(|v| v == "1").unwrap_or(false) {
                        // simplified duplicate of a hybridized binding site: skip
                    } else if let Some((s, en)) = a.get("location").and_then(|r| sequtil::parse_range(r, seq_len)) {
                        p.bindings.push(Binding {
                            start: s,
                            end: en,
                            bound_strand: a
                                .get("boundStrand")
                                .and_then(|v| v.parse().ok())
                                .unwrap_or(0),
                            annealed: a.get("annealedBases").cloned().unwrap_or_default(),
                            tm: a
                                .get("meltingTemperature")
                                .and_then(|v| v.parse().ok())
                                .unwrap_or(0.0),
                            mismatches: a
                                .get("mismatchOffsets")
                                .map(|v| v.split(',').filter_map(|x| x.trim().parse().ok()).collect())
                                .unwrap_or_default(),
                        });
                    }
                }
            }
            _ => {}
        }
    };
    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) => {
                let tag = String::from_utf8_lossy(e.name().as_ref()).to_string();
                handle(&tag, &e, &mut cur);
            }
            Ok(Event::Empty(e)) => {
                let tag = String::from_utf8_lossy(e.name().as_ref()).to_string();
                handle(&tag, &e, &mut cur);
            }
            Ok(Event::End(e)) => {
                let tag = String::from_utf8_lossy(e.name().as_ref()).to_string();
                if tag == "Primer" {
                    if let Some(p) = cur.take() {
                        out.push(p);
                    }
                }
            }
            Ok(Event::Eof) => break,
            Err(e) => return Err(format!("The primer list in this file is damaged: {}", e)),
            _ => {}
        }
    }
    Ok(out)
}

fn parse_notes_xml(xml: &str) -> Result<Notes, String> {
    let mut n = Notes::default();
    let mut reader = Reader::from_str(xml);
    let mut cur_tag: Option<String> = None;
    let mut buf = String::new();
    let mut utc_created = String::new();
    let mut utc_modified = String::new();
    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) => {
                let tag = String::from_utf8_lossy(e.name().as_ref()).to_string();
                if tag == "Created" || tag == "LastModified" {
                    let a = attrs_of(&e);
                    if let Some(u) = a.get("UTC") {
                        if tag == "Created" {
                            utc_created = u.clone();
                        } else {
                            utc_modified = u.clone();
                        }
                    }
                }
                cur_tag = Some(tag);
                buf.clear();
            }
            Ok(Event::Text(t)) => {
                buf.push_str(&text_decode(&t));
            }
            Ok(Event::GeneralRef(r)) => {
                // character and named references such as &amp; arrive as their own events
                if cur_tag.is_some() {
                    buf.push_str(&resolve_general_ref(&r));
                }
            }
            Ok(Event::CData(c)) => {
                buf.push_str(&String::from_utf8_lossy(c.as_ref()));
            }
            Ok(Event::End(e)) => {
                let tag = String::from_utf8_lossy(e.name().as_ref()).to_string();
                if cur_tag.as_deref() == Some(tag.as_str()) {
                    let val = buf.trim().to_string();
                    match tag.as_str() {
                        "UUID" => n.uuid = val,
                        "Type" => n.dna_type = val,
                        "CustomMapLabel" => n.custom_label = val,
                        "UseCustomMapLabel" => n.use_custom_label = val == "1",
                        "Description" => n.description = sequtil::html_to_text(&val),
                        "Created" => {
                            n.created = if utc_created.is_empty() {
                                val
                            } else {
                                format!("{} {}", val, utc_created)
                            }
                        }
                        "LastModified" => {
                            n.modified = if utc_modified.is_empty() {
                                val
                            } else {
                                format!("{} {}", val, utc_modified)
                            }
                        }
                        "CreatedBy" => n.created_by = val,
                        "Organism" => n.organism = val,
                        "SequenceClass" => n.sequence_class = val,
                        "Comments" => n.comments = val,
                        _ => {}
                    }
                    cur_tag = None;
                    buf.clear();
                }
            }
            Ok(Event::Eof) => break,
            Err(e) => return Err(format!("The notes in this file are damaged: {}", e)),
            _ => {}
        }
    }
    Ok(n)
}

/// Is this byte buffer a binary DNA document?
pub fn is_dna_file(bytes: &[u8]) -> bool {
    bytes.len() > 20 && bytes[0] == 0x09 && &bytes[5..13] == b"SnapGene"
}

/// Parse a binary .dna file into a document.
pub fn read_dna(bytes: &[u8]) -> Result<DnaDoc, String> {
    if !is_dna_file(bytes) {
        return Err("Not a valid DNA document (missing header)".to_string());
    }
    let mut seq: Vec<u8> = Vec::new();
    let mut topology = Topology::Linear;
    let mut strandedness = Strandedness::Double;
    let mut features_xml = String::new();
    let mut primers_xml = String::new();
    let mut notes_xml = String::new();
    let mut opaque: Vec<(u8, Vec<u8>)> = Vec::new();
    let mut pos = 0usize;
    let mut saw_header = false;
    let mut saw_seq = false;
    while pos < bytes.len() {
        let typ = bytes[pos];
        if typ == 0xFF {
            break;
        }
        if pos + 5 > bytes.len() {
            return Err("The DNA file is truncated or incomplete".to_string());
        }
        let len = be_u32(&bytes[pos + 1..pos + 5]) as usize;
        let start = pos + 5;
        let end = start
            .checked_add(len)
            .ok_or_else(|| "The DNA file is damaged (invalid block length)".to_string())?;
        if end > bytes.len() {
            return Err("The DNA file is truncated or incomplete".to_string());
        }
        let payload = &bytes[start..end];
        match typ {
            0x09 => saw_header = true,
            0x00 => {
                let (s, t, st) = parse_dna_block(payload);
                saw_seq = true;
                seq = s;
                topology = t;
                strandedness = st;
            }
            0x0A => features_xml = String::from_utf8_lossy(payload).to_string(),
            0x05 => primers_xml = String::from_utf8_lossy(payload).to_string(),
            0x06 => notes_xml = String::from_utf8_lossy(payload).to_string(),
            // Everything else (enzyme cache, per-base metadata, sticky ends, ...) is kept as it
            // is, so saving an untouched document does not silently drop the original data.
            other => opaque.push((other, payload.to_vec())),
        }
        pos = end;
    }
    if !saw_header || !saw_seq {
        return Err("The DNA file is incomplete (the sequence data is missing)".to_string());
    }
    let mut doc = DnaDoc::new(0, "", seq);
    doc.topology = topology;
    doc.strandedness = strandedness;
    doc.opaque_blocks = opaque;
    doc.loaded_seq_sig = Some(crate::model::seq_signature(&doc.seq));
    doc.features = if features_xml.is_empty() {
        Vec::new()
    } else {
        parse_features_xml(&features_xml, doc.seq.len())?
    };
    doc.next_feature_id = (doc.features.iter().map(|f| f.id).max().unwrap_or(0)) + 1;
    doc.primers = if primers_xml.is_empty() {
        Vec::new()
    } else {
        parse_primers_xml(&primers_xml, doc.seq.len())?
    };
    doc.next_primer_id = (doc.primers.iter().map(|p| p.id).max().unwrap_or(0)) + 1;
    doc.notes = if notes_xml.is_empty() {
        Notes::default()
    } else {
        parse_notes_xml(&notes_xml)?
    };
    // Make sure every primer has binding sites computed against the template.
    doc.recompute_all_bindings();
    // Fill CDS translations if missing so sequence view can show them.
    for f in doc.features.iter_mut() {
        if f.is_cds() && f.translation().is_none() && f.total_len() >= 3 {
            let tr = f.compute_translation(&doc.seq, doc.seq.len());
            if !tr.is_empty() {
                f.set_qualifier("translation", &tr);
            }
        }
    }
    doc.history.clear();
    doc.next_history_id = 1;
    Ok(doc)
}

fn feature_to_xml(f: &Feature, idx: usize, seq: &[u8], out: &mut String) {
    use std::fmt::Write;
    let seq_len = seq.len();
    let _ = write!(
        out,
        "<Feature recentID=\"{}\" name=\"{}\"",
        idx,
        sequtil::xml_escape(&f.name)
    );
    if f.directionality != 0 {
        let _ = write!(out, " directionality=\"{}\"", f.directionality);
    }
    let _ = write!(out, " type=\"{}\"", sequtil::xml_escape(&f.ftype));
    if f.directionality == 2 || f.directionality == 0 {
        out.push_str(" swappedSegmentNumbering=\"1\"");
    }
    out.push_str(" allowSegmentOverlaps=\"0\"");
    if f.directionality != 1 {
        out.push_str(" readingFrame=\"-1\"");
    }
    out.push_str(" consecutiveTranslationNumbering=\"1\"");
    // An edited feature carries its reference (annotated) sequence so mutation labels survive
    // saving and reopening. Unedited features need no attribute: on open their reference is the
    // sequence they are annotated on.
    if let Some(r) = &f.ref_seq {
        let current = crate::mutations::feature_dna(f, seq, seq_len);
        if !r.is_empty() && !r.eq_ignore_ascii_case(&current) && r.iter().all(|b| b.is_ascii_alphabetic()) {
            let r_text = String::from_utf8_lossy(r).to_ascii_uppercase();
            let _ = write!(out, " geneCraftRefSeq=\"{}\"", r_text);
        }
    }
    out.push('>');
    for seg in &f.segments {
        let _ = write!(
            out,
            "<Segment range=\"{}\"",
            sequtil::format_range(seg.start, seg.end, seq_len)
        );
        if !seg.name.is_empty() {
            let _ = write!(out, " name=\"{}\"", sequtil::xml_escape(&seg.name));
        }
        let _ = write!(out, " color=\"{}\"", sequtil::xml_escape(&seg.color));
        let _ = write!(out, " type=\"{}\"", if seg.seg_type.is_empty() { "standard" } else { &seg.seg_type });
        if seg.translated {
            out.push_str(" translated=\"1\"");
        }
        out.push_str("/>");
    }
    for (k, v) in &f.qualifiers {
        let _ = write!(out, "<Q name=\"{}\">", sequtil::xml_escape(k));
        if matches!(k.as_str(), "codon_start" | "transl_table") && v.trim().parse::<i64>().is_ok() {
            let _ = write!(out, "<V int=\"{}\"/>", v.trim());
        } else {
            let _ = write!(
                out,
                "<V text=\"{}\"/>",
                sequtil::xml_escape(v)
            );
        }
        out.push_str("</Q>");
    }
    out.push_str("</Feature>");
}

fn primers_to_xml(primers: &[Primer], seq_len: usize) -> String {
    use std::fmt::Write;
    let mut out = String::new();
    let _ = write!(out, "<?xml version=\"1.0\"?><Primers nextValidID=\"{}\"><HybridizationParams minContinuousMatchLen=\"10\" allowMismatch=\"1\" minMeltingTemperature=\"40\" showAdditionalFivePrimeMatches=\"1\" minimumFivePrimeAnnealing=\"15\"/>", primers.len() + 1);
    for (idx, p) in primers.iter().enumerate() {
        let _ = write!(
            out,
            "<Primer recentID=\"{}\" name=\"{}\" sequence=\"{}\" description=\"{}\" visible=\"{}\"",
            idx,
            sequtil::xml_escape(&p.name),
            sequtil::xml_escape(&p.sequence),
            sequtil::xml_escape(&p.description),
            if p.visible { "1" } else { "0" }
        );
        if !p.date_added.is_empty() {
            let _ = write!(out, " dateAdded=\"{}\"", sequtil::xml_escape(&p.date_added));
        }
        if p.mutagenesis {
            out.push_str(" mutagenesis=\"1\"");
        }
        out.push('>');
        for b in &p.bindings {
            let loc = sequtil::format_range(b.start, b.end, seq_len);
            let mm = if b.mismatches.is_empty() {
                String::new()
            } else {
                format!(" mismatchOffsets=\"{}\"", b.mismatches.iter().map(|o| o.to_string()).collect::<Vec<_>>().join(","))
            };
            let _ = write!(
                out,
                "<BindingSite location=\"{}\" boundStrand=\"{}\" annealedBases=\"{}\" meltingTemperature=\"{:.0}\"{}><Component hybridizedRange=\"{}\" bases=\"{}\"/></BindingSite>",
                loc,
                b.bound_strand,
                sequtil::xml_escape(&b.annealed),
                b.tm,
                mm,
                loc,
                sequtil::xml_escape(&b.annealed)
            );
        }
        out.push_str("</Primer>");
    }
    out.push_str("</Primers>");
    out
}

fn notes_to_xml(n: &Notes) -> String {
    use std::fmt::Write;
    let mut out = String::from("<Notes>\n");
    let _ = writeln!(out, "<UUID>{}</UUID>", sequtil::xml_escape(&n.uuid));
    let _ = writeln!(out, "<Type>{}</Type>", sequtil::xml_escape(if n.dna_type.is_empty() { "Synthetic" } else { &n.dna_type }));
    if !n.custom_label.is_empty() {
        let _ = writeln!(out, "<CustomMapLabel>{}</CustomMapLabel>", sequtil::xml_escape(&n.custom_label));
    }
    let _ = writeln!(out, "<UseCustomMapLabel>{}</UseCustomMapLabel>", if n.use_custom_label { 1 } else { 0 });
    if !n.description.is_empty() {
        let _ = writeln!(out, "<Description>{}</Description>", sequtil::xml_escape(&n.description));
    }
    if !n.created.is_empty() {
        let _ = writeln!(out, "<Created>{}</Created>", sequtil::xml_escape(&n.created));
    }
    if !n.modified.is_empty() {
        let _ = writeln!(out, "<LastModified>{}</LastModified>", sequtil::xml_escape(&n.modified));
    }
    if !n.created_by.is_empty() {
        let _ = writeln!(out, "<CreatedBy>{}</CreatedBy>", sequtil::xml_escape(&n.created_by));
    }
    if !n.organism.is_empty() {
        let _ = writeln!(out, "<Organism>{}</Organism>", sequtil::xml_escape(&n.organism));
    }
    let _ = writeln!(out, "<SequenceClass>{}</SequenceClass>", sequtil::xml_escape(if n.sequence_class.is_empty() { "UNA" } else { &n.sequence_class }));
    if !n.comments.is_empty() {
        let _ = writeln!(out, "<Comments>{}</Comments>", sequtil::xml_escape(&n.comments));
    }
    out.push_str("</Notes>");
    out
}

/// Serialize a document in the native binary format.
pub fn write_dna(doc: &DnaDoc) -> Vec<u8> {
    let mut out: Vec<u8> = Vec::new();
    // header block
    let mut hdr = b"SnapGene".to_vec();
    hdr.extend_from_slice(&[0x00, 0x01, 0x00, 0x0f, 0x00, 0x13]);
    push_block(&mut out, 0x09, &hdr);
    // DNA block
    let mut flags: u8 = 0x1c;
    if doc.is_circular() {
        flags |= 0x01;
    }
    if doc.strandedness == Strandedness::Double {
        flags |= 0x02;
    }
    let mut dna = Vec::with_capacity(doc.seq.len() + 1);
    dna.push(flags);
    for b in &doc.seq {
        dna.push(b.to_ascii_uppercase());
    }
    push_block(&mut out, 0x00, &dna);
    // Features block
    let mut fx = String::from("<?xml version=\"1.0\"?><Features nextValidID=\"");
    fx.push_str(&(doc.features.len() + 1).to_string());
    fx.push_str("\">");
    for (i, f) in doc.features.iter().enumerate() {
        feature_to_xml(f, i, &doc.seq, &mut fx);
    }
    fx.push_str("</Features>");
    push_block(&mut out, 0x0A, fx.as_bytes());
    // Primers block
    let px = primers_to_xml(&doc.primers, doc.seq.len());
    push_block(&mut out, 0x05, px.as_bytes());
    // Notes block
    let nx = notes_to_xml(&doc.notes);
    push_block(&mut out, 0x06, nx.as_bytes());
    // Blocks GeneCraft does not interpret. While the sequence is still the one they were read
    // with they are written back verbatim (in their original order): the original data of the
    // file survives saving. After a sequence edit the coordinate-bearing ones (anything except
    // the sticky ends, custom enzyme sets and enzyme visibilities) are dropped.
    let same_seq = doc.loaded_seq_sig == Some(crate::model::seq_signature(&doc.seq));
    for (typ, payload) in &doc.opaque_blocks {
        if same_seq {
            push_block(&mut out, *typ, payload);
        } else if matches!(*typ, 0x08 | 0x0E | 0x1C) {
            push_block(&mut out, *typ, payload);
        }
    }
    // Defaults for the blocks a new (or edited) document has no original for.
    if !doc.opaque_blocks.iter().any(|(t, _)| *t == 0x08) {
        push_block(
            &mut out,
            0x08,
            b"<AdditionalSequenceProperties><UpstreamStickiness>0</UpstreamStickiness><DownstreamStickiness>0</DownstreamStickiness><UpstreamModification>FivePrimePhosphorylated</UpstreamModification><DownstreamModification>FivePrimePhosphorylated</DownstreamModification></AdditionalSequenceProperties>",
        );
    }
    if !doc.opaque_blocks.iter().any(|(t, _)| *t == 0x0E) {
        push_block(&mut out, 0x0E, b"<?xml version=\"1.0\"?><CustomEnzymeSets/>\n");
    }
    if !doc.opaque_blocks.iter().any(|(t, _)| *t == 0x1C) {
        push_block(&mut out, 0x1C, b"<?xml version=\"1.0\"?><EnzymeVisibilities vals=\"\"/>\n");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_puc19() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/assets/samples/1. Annotation basics/pDemo2 - Annotated vector.dna");
        let bytes = std::fs::read(path).unwrap();
        let doc = read_dna(&bytes).unwrap();
        assert_eq!(doc.seq.len(), 2686);
        assert_eq!(doc.topology, Topology::Circular);
        assert_eq!(doc.strandedness, Strandedness::Double);
        assert_eq!(doc.features.len(), 10);
        assert!(doc.features.iter().any(|f| f.name == "GC marker"));
        assert!(doc.features.iter().any(|f| f.name == "GC alpha-peptide"));
        let out = write_dna(&doc);
        let doc2 = read_dna(&out).unwrap();
        assert_eq!(doc.seq, doc2.seq);
        assert_eq!(doc.topology, doc2.topology);
        assert_eq!(doc.features.len(), doc2.features.len());
        for (a, b) in doc.features.iter().zip(doc2.features.iter()) {
            assert_eq!(a.name, b.name);
            assert_eq!(a.ftype, b.ftype);
            assert_eq!(a.directionality, b.directionality);
            assert_eq!(a.segments.len(), b.segments.len());
            for (sa, sb) in a.segments.iter().zip(b.segments.iter()) {
                assert_eq!((sa.start, sa.end, &sa.color), (sb.start, sb.end, &sb.color));
            }
            assert_eq!(a.translation(), b.translation());
        }
    }

    #[test]
    fn reads_hero_sample_with_primers() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/assets/samples/1. Annotation basics/pDemo1 - Reporter plasmid.dna");
        let bytes = std::fs::read(path).unwrap();
        let doc = read_dna(&bytes).unwrap();
        assert_eq!(doc.seq.len(), 3442);
        assert_eq!(doc.topology, Topology::Circular);
        assert_eq!(doc.features.len(), 12);
        assert_eq!(doc.primers.len(), 6);
        assert!(doc.primers.iter().all(|p| !p.bindings.is_empty() || p.sequence.len() > doc.seq.len()));
        // roundtrip keeps primers and features
        let out = write_dna(&doc);
        let doc2 = read_dna(&out).unwrap();
        assert_eq!(doc2.features.len(), 12);
        assert_eq!(doc2.primers.len(), 6);
        assert_eq!(doc2.seq, doc.seq);
    }

    #[test]
    fn mutagenesis_primer_flag_and_mismatch_offsets_survive_a_roundtrip() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/assets/samples/1. Annotation basics/pDemo1 - Reporter plasmid.dna");
        let mut doc = read_dna(&std::fs::read(path).unwrap()).unwrap();
        let seq = doc.seq.clone();
        let base = doc.primers[0].sequence.clone();
        // mutate one middle base: with the mutagenesis flag the primer still binds with 1 mismatch
        let mut mutated: Vec<u8> = base.clone().into_bytes();
        let pos = mutated.len() / 2;
        mutated[pos] = match mutated[pos] {
            b'A' => b'C',
            b'C' => b'G',
            b'G' => b'T',
            _ => b'A',
        };
        let mutated = String::from_utf8(mutated).unwrap();
        let mut p = Primer::new(0, "Mut primer", &mutated);
        p.mutagenesis = true;
        p.bindings = p.bindings_on(&seq, doc.is_circular());
        assert!(p.bindings.iter().any(|b| b.has_mismatches()), "mismatch binding: {:?}", p.bindings);
        let expected = p.bindings.clone();
        doc.add_primer(p);
        let back = read_dna(&write_dna(&doc)).unwrap();
        let bp = back.primers.iter().find(|x| x.name == "Mut primer").expect("primer survived");
        assert!(bp.mutagenesis, "the mutagenesis flag is written and read back");
        assert_eq!(bp.bindings, expected, "bindings keep their mismatch offsets");
        assert!(back.primers.iter().filter(|x| x.name != "Mut primer").all(|x| !x.mutagenesis), "other primers stay plain");
        // a second roundtrip keeps it as well
        let back2 = read_dna(&write_dna(&back)).unwrap();
        let bp2 = back2.primers.iter().find(|x| x.name == "Mut primer").unwrap();
        assert!(bp2.mutagenesis);
        assert_eq!(bp2.bindings, expected);
    }

    #[test]
    fn uninterpreted_blocks_survive_an_untouched_save_and_are_dropped_after_a_sequence_edit() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/assets/samples/1. Annotation basics/pDemo2 - Annotated vector.dna");
        let doc = read_dna(&std::fs::read(path).unwrap()).unwrap();
        // the generated sample carries opaque blocks 0x03 and 0x0D next to the defaults
        assert!(doc.opaque_blocks.iter().any(|(t, _)| *t == 0x03));
        assert!(doc.opaque_blocks.iter().any(|(t, _)| *t == 0x0D));
        let out = write_dna(&doc);
        let back = read_dna(&out).unwrap();
        assert_eq!(back.opaque_blocks, doc.opaque_blocks, "uninterpreted blocks must be written back verbatim");
        // a metadata-only change (a note) keeps them as well
        let mut renamed = doc.clone();
        renamed.notes.comments = "renamed".into();
        let back2 = read_dna(&write_dna(&renamed)).unwrap();
        assert_eq!(back2.opaque_blocks, doc.opaque_blocks);
        // after a sequence edit the coordinate-bearing blocks are stale and are not written
        let mut edited = doc.clone();
        edited.replace_range(0, 1, b"A");
        let back3 = read_dna(&write_dna(&edited)).unwrap();
        assert!(!back3.opaque_blocks.iter().any(|(t, _)| *t == 0x03 || *t == 0x0D), "stale blocks kept: {:?}", back3.opaque_blocks.iter().map(|(t, _)| *t).collect::<Vec<_>>());
        // and a document built from scratch still gets the default blocks
        let fresh = DnaDoc::new(1, "new.dna", b"ATGGCC".to_vec());
        let back4 = read_dna(&write_dna(&fresh)).unwrap();
        assert!(back4.opaque_blocks.iter().any(|(t, _)| *t == 0x08));
        assert!(back4.opaque_blocks.iter().any(|(t, _)| *t == 0x0E));
        assert!(back4.opaque_blocks.iter().any(|(t, _)| *t == 0x1C));
    }

    #[test]
    fn reads_linear_and_single_stranded() {
        let p1 = concat!(env!("CARGO_MANIFEST_DIR"), "/assets/samples/2. Experiment design/Restriction cloning/RepB SalI-KpnI insert.dna");
        let doc = read_dna(&std::fs::read(p1).unwrap()).unwrap();
        assert_eq!(doc.seq.len(), 735);
        assert_eq!(doc.topology, Topology::Linear);
        assert_eq!(doc.strandedness, Strandedness::Double);
        let p2 = concat!(env!("CARGO_MANIFEST_DIR"), "/assets/samples/3. Sequence library/Vectors/ssDNA oligo.dna");
        let doc2 = read_dna(&std::fs::read(p2).unwrap()).unwrap();
        assert_eq!(doc2.seq.len(), 100);
        assert_eq!(doc2.strandedness, Strandedness::Single);
        assert_eq!(doc2.topology, Topology::Linear);
    }
}
