//! Printable protocol reports for primer designs: a vector PDF (A4, Helvetica + Courier, yellow
//! highlights on the key parameters and PCR conditions) and a Word `.docx` document (headings,
//! monospace sequences, yellow `w:highlight` runs on the same key lines).

use crate::primer_design::DesignResult;

#[derive(Clone, Debug, PartialEq)]
enum Block {
    Title(String),
    Heading(String),
    Normal(String),
    Highlight(String),
    Mono(String),
}

fn wrap_chars(s: &str, max: usize) -> Vec<String> {
    let chars: Vec<char> = s.chars().collect();
    if chars.is_empty() {
        return vec![String::new()];
    }
    chars.chunks(max.max(1)).map(|c| c.iter().collect()).collect()
}

fn wrap_words(s: &str, max: usize) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut line = String::new();
    for word in s.split_whitespace() {
        let wlen = word.chars().count();
        if wlen > max {
            // hard-break very long words (sequences without spaces)
            if !line.is_empty() {
                out.push(std::mem::take(&mut line));
            }
            for chunk in wrap_chars(word, max) {
                out.push(chunk);
            }
            continue;
        }
        if line.is_empty() {
            line.push_str(word);
        } else if line.chars().count() + 1 + wlen <= max {
            line.push(' ');
            line.push_str(word);
        } else {
            out.push(std::mem::take(&mut line));
            line.push_str(word);
        }
    }
    if !line.is_empty() || out.is_empty() {
        out.push(line);
    }
    out
}

const PAGE_W: f32 = 595.28; // A4 in points
const PAGE_H: f32 = 841.89;
const MARGIN: f32 = 50.0;
const BODY_W: f32 = PAGE_W - 2.0 * MARGIN;

fn build_blocks(results: &[DesignResult]) -> Vec<Block> {
    let mut b: Vec<Block> = Vec::new();
    if results.is_empty() {
        b.push(Block::Title("GeneCraft primer design protocol".to_string()));
        b.push(Block::Normal("No design result is available to export.".to_string()));
        return b;
    }
    for (ri, res) in results.iter().enumerate() {
        if ri > 0 {
            b.push(Block::Normal(String::new()));
        }
        b.push(Block::Title(res.title.clone()));
        let keys = res.key_parameters();
        if !keys.is_empty() {
            b.push(Block::Heading("Key parameters".to_string()));
            for (k, v) in keys {
                b.push(Block::Highlight(format!("{}: {}", k, v)));
            }
        }
        if !res.primers.is_empty() {
            b.push(Block::Heading("Primers (5' -> 3')".to_string()));
            for p in &res.primers {
                b.push(Block::Mono(format!("{}   ({} nt, annealing {} nt, Tm {:.1} °C, GC {:.0}%)", p.name, p.len(), p.anneal_len, p.tm, p.gc)));
                for chunk in wrap_chars(&p.sequence, 72) {
                    b.push(Block::Mono(format!("  {}", chunk)));
                }
                if !p.note.is_empty() {
                    b.push(Block::Normal(format!("  {}", p.note)));
                }
            }
        }
        if !res.programs.is_empty() {
            b.push(Block::Heading("PCR programmes".to_string()));
            for (name, prog) in &res.programs {
                b.push(Block::Normal(format!("{}:", name)));
                b.push(Block::Highlight(format!(
                    "  annealing {:.1} °C for {} s · extension {:.1} °C for {} s · {} cycles · final extension {} s",
                    prog.anneal_c, prog.anneal_s, prog.extend_c, prog.extend_s, prog.cycles, prog.final_extend_s
                )));
            }
        }
        if !res.steps.is_empty() {
            b.push(Block::Heading("Workflow".to_string()));
            for (i, step) in res.steps.iter().enumerate() {
                b.push(Block::Normal(format!("{}. {}", i + 1, step)));
            }
        }
        if !res.validations.is_empty() {
            b.push(Block::Heading("In-silico validation".to_string()));
            for v in &res.validations {
                b.push(Block::Normal(format!("[{}] {} — {}", if v.ok { "OK" } else { "FAILED" }, v.label, v.detail)));
            }
        }
        for m in &res.messages {
            b.push(Block::Normal(format!("Note: {}", m)));
        }
    }
    b
}

// ---------------------------------------------------------------------
// PDF
// ---------------------------------------------------------------------

/// Convert text to PDF (WinAnsi / Latin-1) bytes, transliterating the few symbols outside Latin-1.
fn latin1(s: &str) -> Vec<u8> {
    let mut out: Vec<u8> = Vec::with_capacity(s.len());
    for c in s.chars() {
        if c.is_ascii() {
            out.push(c as u8);
        } else if (c as u32) <= 0xFF {
            out.push(c as u8);
        } else {
            match c {
                '→' => out.extend_from_slice(b"->"),
                '←' => out.extend_from_slice(b"<-"),
                '—' | '–' => out.push(b'-'),
                '’' => out.push(b'\''),
                '‘' => out.push(b'\''),
                '“' | '”' => out.push(b'"'),
                '…' => out.extend_from_slice(b"..."),
                '≈' => out.push(b'~'),
                '⁻' => out.push(b'-'),
                '¹' => out.push(b'1'),
                '₂' => out.push(b'2'),
                '‐' | '‑' => out.push(b'-'),
                _ => out.push(b'?'),
            }
        }
    }
    out
}

/// Escape bytes for a PDF literal string `( … )`.
fn pdf_escape(bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(bytes.len() + 8);
    for &b in bytes {
        match b {
            b'(' | b')' | b'\\' => {
                out.push(b'\\');
                out.push(b);
            }
            b'\n' | b'\r' => out.push(b' '),
            _ => out.push(b),
        }
    }
    out
}

struct PdfPage {
    content: Vec<u8>,
    y: f32,
    used: bool,
}

fn text_width(bytes: &[u8], size: f32, mono: bool) -> f32 {
    bytes.len() as f32 * size * if mono { 0.6 } else { 0.5 }
}

fn flush_text(page: &mut PdfPage, font: &str, size: f32, x: f32, y: f32, bytes: &[u8]) {
    page.content.extend_from_slice(format!("BT /{} {:.1} Tf {:.1} {:.1} Td (", font, size, x, y).as_bytes());
    page.content.extend_from_slice(&pdf_escape(bytes));
    page.content.extend_from_slice(b") Tj ET\n");
}

fn new_page() -> PdfPage {
    PdfPage { content: Vec::new(), y: PAGE_H - MARGIN, used: false }
}

fn pdf_from_blocks(blocks: &[Block], title: &str) -> Vec<u8> {
    let mut pages: Vec<PdfPage> = vec![new_page()];
    // first-open "keep the title with content" is not needed: blocks are short
    for block in blocks {
        let (font, size, mono, highlight, spacing_before, spacing_after): (&str, f32, bool, bool, f32, f32) = match block {
            Block::Title(_) => ("F2", 15.0, false, false, 0.0, 6.0),
            Block::Heading(_) => ("F2", 11.0, false, false, 6.0, 2.0),
            Block::Normal(_) => ("F1", 9.5, false, false, 0.0, 1.0),
            Block::Highlight(_) => ("F1", 9.5, false, true, 0.0, 1.5),
            Block::Mono(_) => ("F3", 8.6, true, false, 0.0, 0.5),
        };
        let text: &str = match block {
            Block::Title(t) | Block::Heading(t) | Block::Normal(t) | Block::Highlight(t) | Block::Mono(t) => t,
        };
        if text.is_empty() {
            pages.last_mut().unwrap().y -= 6.0;
            continue;
        }
        // wrap to the printable width
        let max_chars = ((BODY_W - 4.0) / (size * if mono { 0.6 } else { 0.5 })).floor().max(10.0) as usize;
        let lines: Vec<String> = if mono { wrap_chars(text, max_chars.min(84)) } else { wrap_words(text, max_chars) };
        let line_h = size * 1.38;
        for line in lines {
            let bytes = latin1(&line);
            let page = pages.last_mut().unwrap();
            if page.y - line_h < MARGIN {
                pages.push(new_page());
            }
            let page = pages.last_mut().unwrap();
            page.y -= spacing_before;
            let y = page.y - size;
            if highlight {
                let w = (text_width(&bytes, size, mono) + 4.0).min(BODY_W);
                let (r, g, b) = (1.0, 0.93, 0.45);
                page.content.extend_from_slice(format!("{:.2} {:.2} {:.2} rg {:.1} {:.1} {:.1} {:.1} re f 0 0 0 rg\n", r, g, b, MARGIN - 2.0, y - 2.4, w, size + 3.0).as_bytes());
            }
            flush_text(page, font, size, if mono { MARGIN + 2.0 } else { MARGIN }, y, &bytes);
            page.y = y - spacing_after;
            page.used = true;
        }
    }
    // drop trailing empty page
    while pages.len() > 1 && !pages.last().unwrap().used {
        pages.pop();
    }
    // ---- assemble PDF objects ----
    // 1 Catalog, 2 Pages, 3 F1, 4 F2, 5 F3, 6 Info, then per page i: 7+2i page, 8+2i content
    let n = pages.len();
    let kids: Vec<String> = (0..n).map(|i| format!("{} 0 R", 7 + 2 * i)).collect();
    let mut objects: Vec<Vec<u8>> = Vec::new();
    objects.push(b"<< /Type /Catalog /Pages 2 0 R >>".to_vec());
    objects.push(format!("<< /Type /Pages /Kids [{}] /Count {} >>", kids.join(" "), n).into_bytes());
    objects.push(b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>".to_vec());
    objects.push(b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica-Bold /Encoding /WinAnsiEncoding >>".to_vec());
    objects.push(b"<< /Type /Font /Subtype /Type1 /BaseFont /Courier /Encoding /WinAnsiEncoding >>".to_vec());
    let title_bytes: Vec<u8> = latin1(title).into_iter().map(|b| if b == b'(' || b == b')' || b == b'\\' { b'?' } else { b }).collect();
    let mut info = b"<< /Title (".to_vec();
    info.extend_from_slice(&title_bytes);
    info.extend_from_slice(b") /Producer (GeneCraft) /Creator (GeneCraft) >>");
    objects.push(info);
    for (i, p) in pages.iter().enumerate() {
        objects.push(format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {:.2} {:.2}] /Resources << /Font << /F1 3 0 R /F2 4 0 R /F3 5 0 R >> >> /Contents {} 0 R >>", PAGE_W, PAGE_H, 8 + 2 * i).into_bytes());
        let mut stream = format!("<< /Length {} >>\nstream\n", p.content.len()).into_bytes();
        stream.extend_from_slice(&p.content);
        stream.extend_from_slice(b"\nendstream");
        objects.push(stream);
    }
    let mut out: Vec<u8> = b"%PDF-1.4\n%\xe2\xe3\xcf\xd3\n".to_vec();
    let mut offsets: Vec<usize> = Vec::with_capacity(objects.len());
    for (i, obj) in objects.iter().enumerate() {
        offsets.push(out.len());
        out.extend_from_slice(format!("{} 0 obj\n", i + 1).as_bytes());
        out.extend_from_slice(obj);
        out.extend_from_slice(b"\nendobj\n");
    }
    let xref_at = out.len();
    out.extend_from_slice(format!("xref\n0 {}\n", objects.len() + 1).as_bytes());
    out.extend_from_slice(b"0000000000 65535 f \n");
    for off in &offsets {
        out.extend_from_slice(format!("{:010} 00000 n \n", off).as_bytes());
    }
    out.extend_from_slice(format!("trailer\n<< /Size {} /Root 1 0 R /Info 6 0 R >>\nstartxref\n{}\n%%EOF\n", objects.len() + 1, xref_at).as_bytes());
    out
}

/// A printable PDF protocol for one or more primer designs (multi-page A4; key parameters and
/// PCR conditions are highlighted in yellow).
pub fn protocol_pdf(results: &[DesignResult]) -> Vec<u8> {
    let blocks = build_blocks(results);
    let title = results.first().map(|r| r.title.clone()).unwrap_or_else(|| "GeneCraft primer design protocol".to_string());
    pdf_from_blocks(&blocks, &title)
}

// ---------------------------------------------------------------------
// DOCX (Word)
// ---------------------------------------------------------------------

const CONTENT_TYPES: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\"><Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/><Default Extension=\"xml\" ContentType=\"application/xml\"/><Override PartName=\"/word/document.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml\"/><Override PartName=\"/word/styles.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml\"/></Types>";
const ROOT_RELS: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument\" Target=\"word/document.xml\"/></Relationships>";
const DOC_RELS: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles\" Target=\"styles.xml\"/></Relationships>";
const STYLES: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<w:styles xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\"><w:docDefaults><w:rPrDefault><w:rPr><w:rFonts w:ascii=\"Calibri\" w:hAnsi=\"Calibri\"/><w:sz w:val=\"20\"/></w:rPr></w:rPrDefault><w:pPrDefault><w:pPr><w:spacing w:after=\"80\"/></w:pPr></w:pPrDefault></w:docDefaults><w:style w:type=\"paragraph\" w:default=\"1\" w:styleId=\"Normal\"><w:name w:val=\"Normal\"/></w:style></w:styles>";

fn docx_par(p: &str, runs: &str) -> String {
    format!("<w:p><w:pPr>{}</w:pPr>{}</w:p>", p, runs)
}

fn docx_run(rpr: &str, text: &str) -> String {
    format!("<w:r><w:rPr>{}</w:rPr><w:t xml:space=\"preserve\">{}</w:t></w:r>", rpr, crate::xlsx::xml_escape(text))
}

fn docx_from_blocks(blocks: &[Block]) -> Vec<u8> {
    let mut body = String::new();
    for block in blocks {
        match block {
            Block::Title(t) => {
                body.push_str(&docx_par("<w:spacing w:after=\"160\"/>", &docx_run("<w:b/><w:sz w:val=\"30\"/><w:color w:val=\"1D4ED8\"/>", t)));
            }
            Block::Heading(t) => {
                body.push_str(&docx_par("<w:spacing w:before=\"200\" w:after=\"60\"/>", &docx_run("<w:b/><w:sz w:val=\"23\"/>", t)));
            }
            Block::Normal(t) => {
                if t.is_empty() {
                    body.push_str("<w:p/>");
                } else {
                    body.push_str(&docx_par("<w:spacing w:after=\"60\"/>", &docx_run("<w:sz w:val=\"19\"/>", t)));
                }
            }
            Block::Highlight(t) => {
                // key parameters and PCR conditions: yellow highlight + bold
                body.push_str(&docx_par("<w:spacing w:after=\"70\"/>", &docx_run("<w:b/><w:sz w:val=\"19\"/><w:highlight w:val=\"yellow\"/>", t)));
            }
            Block::Mono(t) => {
                body.push_str(&docx_par("<w:spacing w:after=\"20\"/>", &docx_run("<w:rFonts w:ascii=\"Courier New\" w:hAnsi=\"Courier New\"/><w:sz w:val=\"17\"/>", t)));
            }
        }
    }
    let doc = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<w:document xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\"><w:body>{}<w:sectPr><w:pgSz w:w=\"11906\" w:h=\"16838\"/><w:pgMar w:top=\"1134\" w:right=\"1134\" w:bottom=\"1134\" w:left=\"1134\" w:header=\"708\" w:footer=\"708\" w:gutter=\"0\"/></w:sectPr></w:body></w:document>",
        body
    );
    let entries: Vec<(String, Vec<u8>)> = vec![
        ("[Content_Types].xml".to_string(), CONTENT_TYPES.as_bytes().to_vec()),
        ("_rels/.rels".to_string(), ROOT_RELS.as_bytes().to_vec()),
        ("word/document.xml".to_string(), doc.into_bytes()),
        ("word/styles.xml".to_string(), STYLES.as_bytes().to_vec()),
        ("word/_rels/document.xml.rels".to_string(), DOC_RELS.as_bytes().to_vec()),
    ];
    crate::xlsx::zip_pack(&entries)
}

/// A Word `.docx` protocol for one or more primer designs; key parameters and PCR conditions are
/// highlighted in yellow.
pub fn protocol_docx(results: &[DesignResult]) -> Vec<u8> {
    docx_from_blocks(&build_blocks(results))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::primer_design::{DesignedPrimer, PcrProgram, Strategy, Validation};

    fn sample() -> DesignResult {
        DesignResult {
            strategy: Strategy::Gibson,
            enzyme: String::new(),
            title: "Gibson mutagenesis: mEGFP L8M (pDemo: CTG → ATG)".to_string(),
            primers: vec![
                DesignedPrimer { name: "pDemo_Mut_F".into(), sequence: "ACGTTGCAACGTTGCAACGTTGCAACGTTGCAACGTTGCAACGTTGCAACGT".into(), template: "pDemo".into(), anneal_len: 24, tail: "ACGTTGCAAC".into(), tm: 62.3, gc: 50.0, note: "L8M (CTG → ATG), plus 25 bp Gibson overlap".into() },
                DesignedPrimer { name: "pDemo_Mut_R".into(), sequence: "TTGGCCAATTGGCCAATTGGCC".into(), template: "pDemo".into(), anneal_len: 24, tail: String::new(), tm: 60.1, gc: 50.0, note: String::new() },
            ],
            programs: vec![("pDemo whole plasmid".into(), PcrProgram { denature_c: 98.0, denature_s: 10, anneal_c: 57.3, anneal_s: 15, extend_c: 72.0, extend_s: 120, cycles: 25, final_extend_s: 120 })],
            steps: vec!["Design: codon 8 (CTG) → M (ATG) = L8M; DNA change 22G>T.".into(), "PCR — whole-plasmid inverse PCR on pDemo.".into()],
            validations: vec![Validation { label: "In-silico PCR".into(), ok: true, detail: "3467 bp amplicon".into() }],
            ok: true,
            product_len: 3442,
            messages: vec![],
            diagnostics: vec![],
        }
    }

    #[test]
    fn pdf_has_pages_highlights_and_key_parameters() {
        let res = sample();
        let pdf = protocol_pdf(&[res.clone()]);
        assert!(pdf.starts_with(b"%PDF-1.4"));
        let text = String::from_utf8_lossy(&pdf);
        assert!(text.contains("/Count 1"), "single page for a short design: {}", &text[..200.min(text.len())]);
        assert!(text.contains("/BaseFont /Helvetica") && text.contains("/BaseFont /Courier"));
        assert!(text.contains("1.00 0.93 0.45 rg"), "yellow highlight fills");
        assert!(text.matches("0.93 0.45 rg").count() >= 3, "key parameter lines and PCR conditions highlighted: {}", text.matches("0.93 0.45 rg").count());
        // text is latin-1 with transliterated arrows
        let raw = &pdf[..];
        let needle = b"annealing 57.3";
        assert!(raw.windows(needle.len()).any(|w| w == needle), "annealing temperature printed");
        assert!(raw.windows(7).any(|w| w == b"CTG -> "), "arrow transliterated");
        assert!(raw.windows(12).any(|w| w == b"pDemo_Mut_F "), "primer name printed");
        assert!(text.contains("/Producer (GeneCraft)"));
        // the xref table offsets point at real objects
        let sx = text.rfind("startxref").unwrap();
        let off: usize = text[sx + 9..].trim().split_whitespace().next().unwrap().parse().unwrap();
        assert_eq!(&pdf[off..off + 4], b"xref");
        // many results → several pages
        let many: Vec<DesignResult> = (0..6).map(|i| { let mut r = res.clone(); r.title = format!("Design {}", i + 1); r.steps = vec![format!("Step {}", "x".repeat(300)); 8]; r }).collect();
        let big = protocol_pdf(&many);
        let bt = String::from_utf8_lossy(&big);
        let count_pos = bt.find("/Count ").unwrap();
        let n_pages: usize = bt[count_pos + 7..].split_whitespace().next().unwrap().parse().unwrap();
        assert!(n_pages >= 2, "long protocols paginate: {} pages", n_pages);
    }

    #[test]
    fn docx_is_a_valid_zip_with_highlighted_key_parameters() {
        let res = sample();
        let docx = protocol_docx(&[res.clone()]);
        assert_eq!(&docx[..4], b"PK\x03\x04");
        let parts = crate::xlsx::zip_unpack(&docx).unwrap();
        let names: Vec<&str> = parts.iter().map(|(n, _)| n.as_str()).collect();
        assert!(names.contains(&"word/document.xml") && names.contains(&"[Content_Types].xml") && names.contains(&"word/styles.xml"));
        let doc = String::from_utf8_lossy(&parts.iter().find(|(n, _)| n == "word/document.xml").unwrap().1).to_string();
        // well-formed XML
        let mut reader = quick_xml::Reader::from_str(&doc);
        loop {
            match reader.read_event() {
                Ok(quick_xml::events::Event::Eof) => break,
                Ok(_) => {}
                Err(e) => panic!("document.xml is not well formed: {} at {}", e, reader.buffer_position()),
            }
        }
        assert!(doc.contains("<w:highlight w:val=\"yellow\"/>"), "yellow highlights");
        assert!(doc.matches("<w:highlight").count() >= 3, "key parameters + PCR conditions highlighted");
        assert!(doc.contains("Key parameters") && doc.contains("In-silico validation"));
        assert!(doc.contains("annealing 57.3") && doc.contains("Tm 62.3 °C"));
        assert!(doc.contains("pDemo_Mut_F") && doc.contains("ACGTTGCAACGTTGCAACGTTGCAACGTTGCAACGTTGCAACGTTGCAACGT"));
        assert!(doc.contains("<w:b/>"), "bold headings/runs");
        // escaping: a title with & and < must not break the XML
        let mut odd = res.clone();
        odd.title = "A & B <test>".into();
        odd.steps = vec!["x < y & z".into()];
        let d2 = protocol_docx(&[odd]);
        let parts2 = crate::xlsx::zip_unpack(&d2).unwrap();
        let doc2 = String::from_utf8_lossy(&parts2.iter().find(|(n, _)| n == "word/document.xml").unwrap().1).to_string();
        assert!(doc2.contains("A &amp; B &lt;test&gt;") && doc2.contains("x &lt; y &amp; z"));
    }

    #[test]
    fn empty_results_still_produce_a_document() {
        let pdf = protocol_pdf(&[]);
        assert!(pdf.starts_with(b"%PDF-1.4"));
        let docx = protocol_docx(&[]);
        let parts = crate::xlsx::zip_unpack(&docx).unwrap();
        let doc = String::from_utf8_lossy(&parts.iter().find(|(n, _)| n == "word/document.xml").unwrap().1).to_string();
        assert!(doc.contains("GeneCraft primer design protocol"));
    }

}
