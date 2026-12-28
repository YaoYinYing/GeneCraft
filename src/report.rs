//! Printable protocol reports for primer designs: a vector PDF (A4; built-in Helvetica /
//! Courier for Latin text, glyph outlines for Japanese / Chinese, constrained yellow highlights
//! on the key values only, and the cloning-process figure) and a Word `.docx` document
//! (headings, monospace sequences, yellow `w:highlight` runs on the same key spans, the
//! cloning-process picture, red mismatched bases).

use crate::cloning_svg::{self, Anchor, Diagram, Rgb};
use crate::i18n::{t, tf};
use crate::primer_design::{parse_marked, CloningProcess, DesignResult, Mark};

#[derive(Clone, Debug, PartialEq)]
enum Block {
    Title(String),
    Heading(String),
    Normal(String),
    /// A paragraph with inline markup: `[[key value]]` spans are the only ones highlighted
    /// (constrained highlighting: yellow + bold) and `{{mutated}}` spans are printed red + bold.
    Keyed(String),
    /// Monospace paragraph; `{{mutated}}` spans (mismatched bases of mutagenesis primers) red.
    MonoKeyed(String),
    Mono(String),
    /// Cloning-process figure of the design.
    Figure(Box<CloningProcess>),
}

/// One run of a laid-out line.
#[derive(Clone, Debug, PartialEq)]
struct Run {
    text: String,
    mark: Mark,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Style {
    Title,
    Heading,
    Normal,
    Keyed,
    Mono,
    MonoKeyed,
}

#[derive(Clone, Debug, PartialEq)]
struct Line {
    style: Style,
    runs: Vec<Run>,
    space_before: f32,
}

#[derive(Clone, Debug, PartialEq)]
enum Out {
    Line(Line),
    Figure { diagram: Diagram, caption: String },
    /// New page: every design of a multi-design protocol starts at the top of its own page.
    PageBreak,
}

fn wrap_chars(s: &str, max: usize) -> Vec<String> {
    let chars: Vec<char> = s.chars().collect();
    if chars.is_empty() {
        return vec![String::new()];
    }
    chars.chunks(max.max(1)).map(|c| c.iter().collect()).collect()
}

/// Approximate advance width of one character at `size` (used for wrapping only).
fn char_w(ch: char, size: f32, mono: bool, bold: bool) -> f32 {
    if ch.is_ascii() {
        size * if mono { 0.6 } else if bold { 0.55 } else { 0.5 }
    } else {
        size
    }
}

fn append_run(line: &mut Vec<Run>, text: &str, mark: Mark) {
    if text.is_empty() {
        return;
    }
    match line.last_mut() {
        Some(r) if r.mark == mark => r.text.push_str(text),
        _ => line.push(Run { text: text.to_string(), mark }),
    }
}

/// Lay out a marked paragraph into lines no wider than `max_w`: words are kept together in
/// proportional text, monospace text breaks between characters. Marks are kept per character.
fn layout(text: &str, max_w: f32, size: f32, mono: bool, bold: bool) -> Vec<Vec<Run>> {
    let chars: Vec<(char, Mark)> = parse_marked(text).into_iter().flat_map(|r| r.text.chars().map(move |c| (c, r.mark)).collect::<Vec<_>>()).collect();
    let mut lines: Vec<Vec<Run>> = vec![Vec::new()];
    let mut line_w = 0.0f32;
    let mut i = 0usize;
    while i < chars.len() {
        if mono {
            let (ch, mark) = chars[i];
            let cw = char_w(ch, size, mono, bold);
            if line_w + cw > max_w && !lines.last().unwrap().is_empty() {
                lines.push(Vec::new());
                line_w = 0.0;
            }
            append_run(lines.last_mut().unwrap(), &ch.to_string(), mark);
            line_w += cw;
            i += 1;
        } else if chars[i].0 == ' ' {
            if !lines.last().unwrap().is_empty() {
                append_run(lines.last_mut().unwrap(), " ", chars[i].1);
                line_w += char_w(' ', size, mono, bold);
            }
            i += 1;
        } else {
            // a word: consecutive non-space characters
            let mut j = i;
            let mut w = 0.0f32;
            while j < chars.len() && chars[j].0 != ' ' {
                w += char_w(chars[j].0, size, mono, bold);
                j += 1;
            }
            if line_w + w > max_w && !lines.last().unwrap().is_empty() {
                lines.push(Vec::new());
                line_w = 0.0;
            }
            if w > max_w {
                // a single word longer than a line: break it between characters
                for &(ch, mark) in &chars[i..j] {
                    let cw = char_w(ch, size, mono, bold);
                    if line_w + cw > max_w && !lines.last().unwrap().is_empty() {
                        lines.push(Vec::new());
                        line_w = 0.0;
                    }
                    append_run(lines.last_mut().unwrap(), &ch.to_string(), mark);
                    line_w += cw;
                }
            } else {
                for &(ch, mark) in &chars[i..j] {
                    append_run(lines.last_mut().unwrap(), &ch.to_string(), mark);
                }
                line_w += w;
            }
            i = j;
        }
    }
    lines
}

const PAGE_W: f32 = 595.28; // A4 in points
const PAGE_H: f32 = 841.89;
const MARGIN: f32 = 50.0;
const BODY_W: f32 = PAGE_W - 2.0 * MARGIN;

fn style_size(style: Style) -> f32 {
    match style {
        Style::Title => 15.0,
        Style::Heading => 11.0,
        Style::Normal | Style::Keyed => 9.5,
        Style::Mono | Style::MonoKeyed => 8.6,
    }
}

fn push_text(out: &mut Vec<Out>, style: Style, text: &str, space_before: f32) {
    let size = style_size(style);
    let mono = matches!(style, Style::Mono | Style::MonoKeyed);
    let bold = matches!(style, Style::Title | Style::Heading);
    let max_w = if mono { 72.0 * size * 0.6 } else { BODY_W - 4.0 };
    if text.is_empty() {
        out.push(Out::Line(Line { style, runs: Vec::new(), space_before: 0.0 }));
        return;
    }
    for (k, runs) in layout(text, max_w, size, mono, bold).into_iter().enumerate() {
        out.push(Out::Line(Line { style, runs, space_before: if k == 0 { space_before } else { 0.0 } }));
    }
}

fn build_output(results: &[DesignResult]) -> Vec<Out> {
    let mut out: Vec<Out> = Vec::new();
    if results.is_empty() {
        push_text(&mut out, Style::Title, t("GeneCraft primer design protocol"), 0.0);
        push_text(&mut out, Style::Normal, t("No design result is available to export."), 0.0);
        return out;
    }
    for (ri, res) in results.iter().enumerate() {
        if ri > 0 {
            out.push(Out::PageBreak);
        }
        push_text(&mut out, Style::Title, &res.title, 0.0);
        let keys = res.key_parameter_lines();
        if !keys.is_empty() {
            push_text(&mut out, Style::Heading, t("Key parameters"), 6.0);
            for (k, runs) in keys {
                let mut line = format!("{}: ", k);
                for r in runs {
                    match r.mark {
                        Mark::Key => line.push_str(&format!("[[{}]]", r.text)),
                        Mark::Mutation => line.push_str(&format!("{{{{{}}}}}", r.text)),
                        Mark::Plain => line.push_str(&r.text),
                    }
                }
                push_text(&mut out, Style::Keyed, &line, 0.0);
            }
        }
        if !res.primers.is_empty() {
            push_text(&mut out, Style::Heading, t("Primers (5' -> 3')"), 6.0);
            for p in &res.primers {
                let stats = tf(
                    "{}   ({} nt, annealing {} nt, Tm {} °C, GC {}%)",
                    &[&p.name, &p.len().to_string(), &p.anneal_len.to_string(), &format!("{:.1}", p.tm), &format!("{:.0}", p.gc)],
                );
                push_text(&mut out, Style::Mono, &stats, 0.0);
                let marked = format!("  {}", p.marked_sequence());
                let size = style_size(Style::Mono);
                for runs in layout(&marked, 72.0 * size * 0.6, size, true, false) {
                    out.push(Out::Line(Line { style: Style::MonoKeyed, runs, space_before: 0.0 }));
                }
                if !p.note.is_empty() {
                    push_text(&mut out, Style::Normal, &format!("  {}", p.note), 0.0);
                }
            }
        }
        if !res.programs.is_empty() {
            push_text(&mut out, Style::Heading, t("PCR programmes"), 6.0);
            for (name, prog) in &res.programs {
                push_text(&mut out, Style::Normal, &format!("{}:", name), 0.0);
                push_text(&mut out, Style::Keyed, &format!("  {}", crate::primer_design::program_marked(prog)), 0.0);
            }
        }
        if !res.steps.is_empty() {
            push_text(&mut out, Style::Heading, t("Workflow"), 6.0);
            for (i, step) in res.steps.iter().enumerate() {
                push_text(&mut out, Style::Normal, &format!("{}. {}", i + 1, step), 0.0);
            }
        }
        if !res.validations.is_empty() {
            push_text(&mut out, Style::Heading, t("In-silico validation"), 6.0);
            for v in &res.validations {
                push_text(
                    &mut out,
                    Style::Normal,
                    &format!("[{}] {} — {}", if v.ok { t("OK") } else { t("FAILED") }, v.label, v.detail),
                    0.0,
                );
            }
        }
        for m in &res.messages {
            push_text(&mut out, Style::Normal, &format!("{}: {}", t("Note"), m), 0.0);
        }
        if let Some(proc) = &res.process {
            push_text(&mut out, Style::Heading, t("Cloning process"), 8.0);
            let diagram = cloning_svg::process_diagram(proc);
            let caption = proc.product_name.clone();
            out.push(Out::Figure { diagram, caption });
        }
    }
    out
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

/// True when `c` can be written with the built-in WinAnsi fonts (directly or transliterated).
fn is_latin1_safe(c: char) -> bool {
    c.is_ascii() || (c as u32) <= 0xFF || matches!(c, '→' | '←' | '—' | '–' | '’' | '‘' | '“' | '”' | '…' | '≈' | '⁻' | '¹' | '₂' | '‐' | '‑')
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

/// Width of Latin text in the built-in fonts (Helvetica / Courier approximation).
fn builtin_width(s: &str, size: f32, mono: bool, bold: bool) -> f32 {
    s.chars().count() as f32 * size * if mono { 0.6 } else if bold { 0.55 } else { 0.5 }
}

fn flush_text(page: &mut PdfPage, font: &str, size: f32, x: f32, y: f32, bytes: &[u8]) {
    page.content.extend_from_slice(format!("BT /{} {:.1} Tf {:.1} {:.1} Td (", font, size, x, y).as_bytes());
    page.content.extend_from_slice(&pdf_escape(bytes));
    page.content.extend_from_slice(b") Tj ET\n");
}

fn new_page() -> PdfPage {
    PdfPage { content: Vec::new(), y: PAGE_H - MARGIN, used: false }
}

const KEY_YELLOW: &str = "1.00 0.93 0.45 rg";
const MUT_RED_RGB: (f32, f32, f32) = (0.72, 0.15, 0.15);

fn pdf_line(page: &mut PdfPage, line: &Line) {
    let size = style_size(line.style);
    let mono = matches!(line.style, Style::Mono | Style::MonoKeyed);
    let bold = matches!(line.style, Style::Title | Style::Heading);
    let baseline = page.y - size;
    let latin = line.runs.iter().all(|r| r.text.chars().all(is_latin1_safe));
    let mut x = MARGIN + if mono { 2.0 } else { 0.0 };
    if latin {
        for run in &line.runs {
            let is_key = run.mark == Mark::Key && !mono;
            let w = builtin_width(&run.text, size, mono, is_key);
            if run.mark == Mark::Key {
                // the yellow mark covers only this span, not the whole line
                page.content.extend_from_slice(format!("{} {:.1} {:.1} {:.1} {:.1} re f 0 0 0 rg\n", KEY_YELLOW, x - 1.2, baseline - 2.4, w + 2.4, size + 3.4).as_bytes());
            }
            if run.mark == Mark::Mutation {
                page.content.extend_from_slice(format!("{:.2} {:.2} {:.2} rg\n", MUT_RED_RGB.0, MUT_RED_RGB.1, MUT_RED_RGB.2).as_bytes());
            }
            let font = if mono { "F3" } else if bold || is_key { "F2" } else { "F1" };
            let bytes = latin1(&run.text);
            flush_text(page, font, size, x, baseline, &bytes);
            if run.mark == Mark::Mutation {
                page.content.extend_from_slice(b"0 0 0 rg\n");
            }
            x += w;
        }
    } else {
        // text with characters outside WinAnsi (Japanese, Chinese, …): drawn as glyph outlines
        for run in &line.runs {
            let b = bold || run.mark == Mark::Key;
            let w = cloning_svg::pdf_text_width(&run.text, size, b, mono);
            if run.mark == Mark::Key {
                page.content.extend_from_slice(format!("{} {:.1} {:.1} {:.1} {:.1} re f 0 0 0 rg\n", KEY_YELLOW, x - 1.2, baseline - 2.4, w + 2.4, size + 3.4).as_bytes());
            }
            let col = if run.mark == Mark::Mutation { Rgb(184, 38, 38) } else { Rgb(17, 24, 39) };
            cloning_svg::pdf_text(&mut page.content, &run.text, x, baseline, size, b, mono, Anchor::Start, col);
            x += w;
        }
    }
}

fn pdf_from_output(out: &[Out], title: &str) -> Vec<u8> {
    let mut pages: Vec<PdfPage> = vec![new_page()];
    for item in out {
        match item {
            Out::Line(line) => {
                let size = style_size(line.style);
                let empty = line.runs.iter().all(|r| r.text.trim().is_empty());
                if line.runs.is_empty() {
                    pages.last_mut().unwrap().y -= 6.0;
                    continue;
                }
                let line_h = size * 1.38;
                let before = line.space_before;
                let page = pages.last_mut().unwrap();
                if page.y - before - line_h < MARGIN && page.used {
                    pages.push(new_page());
                }
                let page = pages.last_mut().unwrap();
                page.y -= before;
                if empty {
                    page.y -= 6.0;
                    continue;
                }
                pdf_line(page, line);
                page.y = page.y - size - 1.2;
                page.used = true;
            }
            Out::Figure { diagram, caption } => {
                let scale = BODY_W / diagram.width;
                let h = diagram.height * scale;
                let page = pages.last_mut().unwrap();
                if page.y - h - 6.0 < MARGIN && page.used {
                    pages.push(new_page());
                }
                let page = pages.last_mut().unwrap();
                let oy = page.y - h;
                cloning_svg::pdf_ops(diagram, MARGIN, oy, scale, &mut page.content);
                let _ = caption;
                page.y = oy - 8.0;
                page.used = true;
            }
            Out::PageBreak => {
                if pages.last().unwrap().used {
                    pages.push(new_page());
                }
            }
        }
    }
    // drop trailing empty page
    while pages.len() > 1 && !pages.last().unwrap().used {
        pages.pop();
    }
    // page number at the foot of every page ("1 / 2")
    let total = pages.len();
    for (i, p) in pages.iter_mut().enumerate() {
        let label = format!("{} / {}", i + 1, total);
        let w = builtin_width(&label, 8.0, false, false);
        p.content.extend_from_slice(b"0.45 0.45 0.45 rg\n");
        flush_text(p, "F1", 8.0, (PAGE_W - w) / 2.0, 24.0, label.as_bytes());
        p.content.extend_from_slice(b"0 0 0 rg\n");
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
    let mut info = b"<< /Title ".to_vec();
    if title.chars().all(is_latin1_safe) {
        info.push(b'(');
        let title_bytes: Vec<u8> = latin1(title).into_iter().map(|b| if b == b'(' || b == b')' || b == b'\\' { b'?' } else { b }).collect();
        info.extend_from_slice(&title_bytes);
        info.push(b')');
    } else {
        // UTF-16BE text string with byte-order mark (PDF 1.4 §3.8.1)
        let mut hexs = String::from("<FEFF");
        for u in title.encode_utf16() {
            hexs.push_str(&format!("{:04X}", u));
        }
        hexs.push('>');
        info.extend_from_slice(hexs.as_bytes());
    }
    info.extend_from_slice(b" /Producer (GeneCraft) /Creator (GeneCraft) >>");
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

/// A printable PDF protocol for one or more primer designs (multi-page A4; only the key values
/// — product size, primer Tm/annealing length, PCR annealing/extension times and cycles — are
/// highlighted in yellow; includes the cloning-process figure).
pub fn protocol_pdf(results: &[DesignResult]) -> Vec<u8> {
    let out = build_output(results);
    let title = results.first().map(|r| r.title.clone()).unwrap_or_else(|| t("GeneCraft primer design protocol").to_string());
    pdf_from_output(&out, &title)
}

// ---------------------------------------------------------------------
// DOCX (Word)
// ---------------------------------------------------------------------

const CONTENT_TYPES_HEAD: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\"><Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/><Default Extension=\"xml\" ContentType=\"application/xml\"/>";
const CONTENT_TYPES_TAIL: &str = "<Override PartName=\"/word/document.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml\"/><Override PartName=\"/word/styles.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml\"/></Types>";
const ROOT_RELS: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument\" Target=\"word/document.xml\"/></Relationships>";
const STYLES: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<w:styles xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\"><w:docDefaults><w:rPrDefault><w:rPr><w:rFonts w:ascii=\"Calibri\" w:hAnsi=\"Calibri\"/><w:sz w:val=\"20\"/></w:rPr></w:rPrDefault><w:pPrDefault><w:pPr><w:spacing w:after=\"80\"/></w:pPr></w:pPrDefault></w:docDefaults><w:style w:type=\"paragraph\" w:default=\"1\" w:styleId=\"Normal\"><w:name w:val=\"Normal\"/></w:style></w:styles>";

fn docx_par(p: &str, runs: &str) -> String {
    format!("<w:p><w:pPr>{}</w:pPr>{}</w:p>", p, runs)
}

fn docx_run(rpr: &str, text: &str) -> String {
    format!("<w:r><w:rPr>{}</w:rPr><w:t xml:space=\"preserve\">{}</w:t></w:r>", rpr, crate::xlsx::xml_escape(text))
}

/// Run properties for one run of a laid-out line: only `Key` spans carry `w:highlight`, only
/// `Mutation` spans are red and bold.
fn docx_rpr(style: Style, mark: Mark) -> String {
    let mono = matches!(style, Style::Mono | Style::MonoKeyed);
    let base = if mono {
        "<w:rFonts w:ascii=\"Courier New\" w:hAnsi=\"Courier New\"/><w:sz w:val=\"17\"/>".to_string()
    } else {
        match style {
            Style::Title => "<w:b/><w:sz w:val=\"30\"/><w:color w:val=\"1D4ED8\"/>".to_string(),
            Style::Heading => "<w:b/><w:sz w:val=\"23\"/>".to_string(),
            _ => "<w:sz w:val=\"19\"/>".to_string(),
        }
    };
    match mark {
        Mark::Plain => base,
        Mark::Key if !mono => format!("<w:b/><w:sz w:val=\"19\"/><w:highlight w:val=\"yellow\"/>"),
        Mark::Key => base,
        Mark::Mutation => {
            if mono {
                format!("{}<w:b/><w:color w:val=\"B82626\"/>", base)
            } else {
                "<w:b/><w:sz w:val=\"19\"/><w:color w:val=\"B82626\"/>".to_string()
            }
        }
    }
}

fn docx_pic_par(rid: &str, doc_id: u32, name: &str, cx: i64, cy: i64) -> String {
    format!(
        "<w:p><w:pPr><w:jc w:val=\"center\"/><w:spacing w:before=\"60\" w:after=\"140\"/></w:pPr><w:r><w:drawing><wp:inline distT=\"0\" distB=\"0\" distL=\"0\" distR=\"0\"><wp:extent cx=\"{cx}\" cy=\"{cy}\"/><wp:docPr id=\"{doc_id}\" name=\"{name}\"/><a:graphic><a:graphicData uri=\"http://schemas.openxmlformats.org/drawingml/2006/picture\"><pic:pic><pic:nvPicPr><pic:cNvPr id=\"0\" name=\"{name}\"/><pic:cNvPicPr/></pic:nvPicPr><pic:blipFill><a:blip r:embed=\"{rid}\"/><a:stretch><a:fillRect/></a:stretch></pic:blipFill><pic:spPr><a:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"{cx}\" cy=\"{cy}\"/></a:xfrm><a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom></pic:spPr></pic:pic></a:graphicData></a:graphic></wp:inline></w:drawing></w:r></w:p>"
    )
}

fn docx_from_output(out: &[Out]) -> Vec<u8> {
    let mut body = String::new();
    let mut media: Vec<(String, Vec<u8>)> = Vec::new(); // (file name under word/media, bytes)
    let mut rels: Vec<String> = vec![
        "<Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles\" Target=\"styles.xml\"/>".to_string(),
    ];
    for item in out {
        match item {
            Out::Line(line) => {
                let empty = line.runs.iter().all(|r| r.text.trim().is_empty());
                if line.runs.is_empty() || empty {
                    body.push_str("<w:p/>");
                    continue;
                }
                let ppr = match line.style {
                    Style::Title => "<w:spacing w:after=\"160\"/>",
                    Style::Heading => "<w:spacing w:before=\"200\" w:after=\"60\"/>",
                    Style::Mono | Style::MonoKeyed => "<w:spacing w:after=\"20\"/>",
                    _ => "<w:spacing w:after=\"60\"/>",
                };
                let mut runs = String::new();
                for run in &line.runs {
                    runs.push_str(&docx_run(&docx_rpr(line.style, run.mark), &run.text));
                }
                body.push_str(&docx_par(ppr, &runs));
            }
            Out::Figure { diagram, caption } => {
                let k = media.len() + 1;
                let name = format!("cloning-{}.png", k);
                let png = cloning_svg::to_png(diagram, 2.0);
                media.push((name.clone(), png));
                let rid = format!("rId{}", rels.len() + 1);
                rels.push(format!(
                    "<Relationship Id=\"{}\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/image\" Target=\"media/{}\"/>",
                    rid, name
                ));
                // 470 pt wide, height by aspect ratio (1 pt = 12700 EMU)
                let cx = 470_i64 * 12700;
                let cy = ((470.0 * diagram.height / diagram.width) * 12700.0).round() as i64;
                let safe_name = crate::xlsx::xml_escape(caption).replace('"', "&quot;");
                body.push_str(&docx_pic_par(&rid, k as u32, &safe_name, cx, cy));
            }
            Out::PageBreak => body.push_str("<w:p><w:r><w:br w:type=\"page\"/></w:r></w:p>"),
        }
    }
    let doc = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<w:document xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\" xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\" xmlns:wp=\"http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing\" xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" xmlns:pic=\"http://schemas.openxmlformats.org/drawingml/2006/picture\"><w:body>{}<w:sectPr><w:pgSz w:w=\"11906\" w:h=\"16838\"/><w:pgMar w:top=\"1134\" w:right=\"1134\" w:bottom=\"1134\" w:left=\"1134\" w:header=\"708\" w:footer=\"708\" w:gutter=\"0\"/></w:sectPr></w:body></w:document>",
        body
    );
    let rels_xml = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">{}</Relationships>",
        rels.join("")
    );
    let mut ct = String::from(CONTENT_TYPES_HEAD);
    if !media.is_empty() {
        ct.push_str("<Default Extension=\"png\" ContentType=\"image/png\"/>");
    }
    ct.push_str(CONTENT_TYPES_TAIL);
    let mut entries: Vec<(String, Vec<u8>)> = vec![
        ("[Content_Types].xml".to_string(), ct.into_bytes()),
        ("_rels/.rels".to_string(), ROOT_RELS.as_bytes().to_vec()),
        ("word/document.xml".to_string(), doc.into_bytes()),
        ("word/styles.xml".to_string(), STYLES.as_bytes().to_vec()),
        ("word/_rels/document.xml.rels".to_string(), rels_xml.into_bytes()),
    ];
    for (name, bytes) in media {
        entries.push((format!("word/media/{}", name), bytes));
    }
    crate::xlsx::zip_pack(&entries)
}

/// A Word `.docx` protocol for one or more primer designs; only the key values are highlighted
/// in yellow, mismatched bases of mutagenesis primers are red, and the cloning process is
/// embedded as a picture.
pub fn protocol_docx(results: &[DesignResult]) -> Vec<u8> {
    docx_from_output(&build_output(results))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::primer_design::{CloningProcess, DesignedPrimer, PcrProgram, ProcessFragment, ProcessKind, Strategy, Validation};

    fn sample() -> DesignResult {
        DesignResult {
            strategy: Strategy::Gibson,
            enzyme: String::new(),
            title: "Gibson mutagenesis: mEGFP L8M (pDemo: CTG → ATG)".to_string(),
            primers: vec![
                DesignedPrimer {
                    name: "pDemo_Mut_F".into(),
                    sequence: "ACGTTGCAACGTTGCAACGTTGCAACGTTGCAACGTTGCAACGTTGCAACGT".into(),
                    template: "pDemo".into(),
                    anneal_len: 24,
                    tail: "ACGTTGCAAC".into(),
                    tm: 62.3,
                    gc: 50.0,
                    note: "L8M (CTG → ATG), plus 25 bp Gibson overlap".into(),
                    mismatches: vec![5, 8],
                },
                DesignedPrimer { name: "pDemo_Mut_R".into(), sequence: "TTGGCCAATTGGCCAATTGGCC".into(), template: "pDemo".into(), anneal_len: 24, tail: String::new(), tm: 60.1, gc: 50.0, note: String::new(), mismatches: vec![] },
            ],
            programs: vec![("pDemo whole plasmid".into(), PcrProgram { denature_c: 98.0, denature_s: 10, anneal_c: 57.3, anneal_s: 15, extend_c: 72.0, extend_s: 120, cycles: 25, final_extend_s: 120 })],
            steps: vec!["Design: codon 8 (CTG) → M (ATG) = L8M; DNA change 22G>T.".into(), "PCR — whole-plasmid inverse PCR on pDemo.".into()],
            validations: vec![Validation { label: "In-silico PCR".into(), ok: true, detail: "3467 bp amplicon".into() }],
            ok: true,
            product_len: 3442,
            messages: vec![],
            diagnostics: vec![],
            design: Some("codon 8 (CTG) → M ([[ATG]]) = [[L8M]]; DNA change [[22G>T]]".into()),
            process: Some(CloningProcess {
                kind: ProcessKind::GibsonMutagenesis,
                enzyme: String::new(),
                fragments: vec![ProcessFragment {
                    label: "pDemo (whole plasmid)".into(),
                    template: "pDemo".into(),
                    template_circular: true,
                    length: 3442,
                    amplicon_len: 3467,
                    forward: "pDemo_Mut_F".into(),
                    reverse: "pDemo_Mut_R".into(),
                    start_overlap: "ACGTTGCAACGTTGCAACGTTGCAACG".into(),
                    end_overlap: "ACGTTGCAACGTTGCAACGTTGCAACG".into(),
                    mutation: Some(("L8M".into(), "CTG → ATG".into())),
                }],
                product_name: "pDemo (L8M)".into(),
                product_len: 3442,
                circular: true,
            }),
        }
    }

    /// All `(x, w)` of the yellow highlight rectangles in a PDF content stream.
    fn highlight_rects(pdf: &[u8]) -> Vec<(f32, f32)> {
        let text = String::from_utf8_lossy(pdf);
        let mut out = Vec::new();
        for seg in text.split("1.00 0.93 0.45 rg ").skip(1) {
            let nums: Vec<f32> = seg.split_whitespace().take(4).filter_map(|n| n.parse::<f32>().ok()).collect();
            if nums.len() == 4 && seg.contains("re f") {
                out.push((nums[0], nums[2]));
            }
        }
        out
    }

    #[test]
    fn pdf_has_pages_constrained_highlights_and_key_parameters() {
        let res = sample();
        let pdf = protocol_pdf(&[res.clone()]);
        assert!(pdf.starts_with(b"%PDF-1.4"));
        let text = String::from_utf8_lossy(&pdf);
        assert!(text.contains("/BaseFont /Helvetica") && text.contains("/BaseFont /Courier"));
        // constrained highlighting: yellow marks sit behind spans only, never behind a whole line
        let marks = highlight_rects(&pdf);
        assert!(marks.len() >= 8, "key values of key parameters, primers and PCR conditions are marked: {}", marks.len());
        let widest = marks.iter().map(|m| m.1).fold(0.0f32, f32::max);
        assert!(widest < 200.0, "highlighting is restricted to the key span, not the full text width: widest {} pt of {} pt", widest, BODY_W);
        // the primer name is not part of the highlight; the Tm value is
        let tm_w = marks.iter().filter(|m| (m.1 - 62.3).abs() < 35.0).count();
        assert!(tm_w >= 1, "a highlight covers the Tm value: {:?}", marks);
        // text is latin-1 with transliterated arrows
        let raw = &pdf[..];
        let needle = b"annealing 57.3";
        assert!(raw.windows(needle.len()).any(|w| w == needle), "annealing temperature printed");
        assert!(raw.windows(7).any(|w| w == b"CTG -> "), "arrow transliterated");
        assert!(raw.windows(12).any(|w| w == b"pDemo_Mut_F "), "primer name printed");
        // mismatched bases of the mutagenesis primer are printed in red
        assert!(raw.windows(20).any(|w| w == b"0.72 0.15 0.15 rg\nBT"), "red mismatched bases");
        assert!(text.contains("/Producer (GeneCraft)"));
        // the cloning-process figure is drawn as vectors (glyph outlines for its labels)
        assert!(text.contains("\nS Q") || text.contains("\nf Q"), "figure shapes present");
        assert!(text.matches(" c\n").count() > 300, "figure labels drawn as glyph outlines");
        // the xref table offsets point at real objects
        let sx = text.rfind("startxref").unwrap();
        let off: usize = text[sx + 9..].trim().split_whitespace().next().unwrap().parse().unwrap();
        assert_eq!(&pdf[off..off + 4], b"xref");
        // many results → several pages
        let many: Vec<DesignResult> = (0..6)
            .map(|i| {
                let mut r = res.clone();
                r.title = format!("Design {}", i + 1);
                r.steps = vec![format!("Step {}", "x".repeat(300)); 8];
                r
            })
            .collect();
        let big = protocol_pdf(&many);
        let bt = String::from_utf8_lossy(&big);
        let count_pos = bt.find("/Count ").unwrap();
        let n_pages: usize = bt[count_pos + 7..].split_whitespace().next().unwrap().parse().unwrap();
        assert!(n_pages >= 2, "long protocols paginate: {} pages", n_pages);
    }

    #[test]
    fn every_design_of_a_protocol_starts_on_a_new_page_with_page_numbers() {
        let a = sample();
        let mut b = sample();
        b.title = "Second design".into();
        let pdf = protocol_pdf(&[a.clone(), b.clone()]);
        let text = String::from_utf8_lossy(&pdf);
        let count_pos = text.find("/Count ").unwrap();
        let n_pages: usize = text[count_pos + 7..].split_whitespace().next().unwrap().parse().unwrap();
        assert_eq!(n_pages, 2, "two designs → two pages, each design starting at the top of its page");
        // content streams: the second design's title opens the second page, not the first
        let streams: Vec<&str> = text.split("\nstream\n").collect();
        assert!(streams.len() >= 3, "two page content streams");
        assert!(streams[1].contains("Key parameters") && !streams[1].contains("Second design"), "page 1 holds only the first design");
        assert!(streams[2].contains("Second design") && streams[2].contains("Key parameters"), "page 2 opens with the second design");
        // a page number sits at the foot of each page
        assert!(streams[1].contains("(1 / 2) Tj") && streams[2].contains("(2 / 2) Tj"), "page numbers 1 / 2 and 2 / 2");
        // Word: a page break between the designs
        let docx = protocol_docx(&[a, b]);
        let parts = crate::xlsx::zip_unpack(&docx).unwrap();
        let doc = String::from_utf8_lossy(&parts.iter().find(|(n, _)| n == "word/document.xml").unwrap().1).to_string();
        assert_eq!(doc.matches("<w:br w:type=\"page\"/>").count(), 1, "one page break between the two designs");
        // a single design has no page break
        let one = protocol_pdf(&[sample()]);
        let t1 = String::from_utf8_lossy(&one);
        let cp = t1.find("/Count ").unwrap();
        let np: usize = t1[cp + 7..].split_whitespace().next().unwrap().parse().unwrap();
        assert_eq!(np, 1);
    }

    #[test]
    fn docx_is_a_valid_zip_with_constrained_highlights_and_the_cloning_process_picture() {
        let res = sample();
        let docx = protocol_docx(&[res.clone()]);
        assert_eq!(&docx[..4], b"PK\x03\x04");
        let parts = crate::xlsx::zip_unpack(&docx).unwrap();
        let names: Vec<&str> = parts.iter().map(|(n, _)| n.as_str()).collect();
        assert!(names.contains(&"word/document.xml") && names.contains(&"[Content_Types].xml") && names.contains(&"word/styles.xml"));
        assert!(names.contains(&"word/media/cloning-1.png"), "the cloning-process picture is embedded: {:?}", names);
        assert!(names.contains(&"word/_rels/document.xml.rels"));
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
        // highlights are run-level and only on key spans: bold+highlight runs are short
        let hl_runs: Vec<&str> = doc.split("<w:r>").filter(|r| r.contains("<w:highlight w:val=\"yellow\"/>")).collect();
        assert!(hl_runs.len() >= 8, "key spans highlighted: {}", hl_runs.len());
        for r in &hl_runs {
            let text_len: usize = r.split("<w:t xml:space=\"preserve\">").nth(1).and_then(|t| t.split("</w:t>").next()).map(|t| t.chars().count()).unwrap_or(0);
            assert!(text_len > 0 && text_len <= 70, "a highlighted run is one key span, not a whole long line: {:?}", r);
        }
        assert!(doc.contains("<w:color w:val=\"B82626\"/>"), "mismatched bases in red");
        assert!(doc.contains("Key parameters") && doc.contains("In-silico validation") && doc.contains("Cloning process"));
        assert!(doc.contains("annealing 57.3") && doc.contains("Tm 62.3 °C"));
        assert!(doc.contains("pDemo_Mut_F") && doc.contains("ACGTTGCAACGTTGCAACGTTGCAACGTTGCAACGTTGCAACGTTGCAACGT"));
        assert!(doc.contains("<w:b/>"), "bold headings/runs");
        assert!(doc.contains("<w:drawing>") && doc.contains("<pic:pic") && doc.contains("r:embed=\"rId2\""), "picture run");
        // the embedded PNG is a real image
        let png = &parts.iter().find(|(n, _)| n == "word/media/cloning-1.png").unwrap().1;
        assert!(png.starts_with(&[0x89, b'P', b'N', b'G']), "PNG media");
        let img = image::load_from_memory(png).expect("embedded PNG decodes");
        assert!(img.width() >= 1000 && img.height() >= 300);
        // the rels resolve the image
        let rels = String::from_utf8_lossy(&parts.iter().find(|(n, _)| n == "word/_rels/document.xml.rels").unwrap().1).to_string();
        assert!(rels.contains("Target=\"media/cloning-1.png\""));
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
        assert!(!doc.contains("<w:drawing>"), "no picture without a design");
    }

    #[test]
    fn reports_are_translated_in_japanese_and_chinese() {
        let res = sample();
        crate::i18n::with_lang(crate::i18n::Lang::Ja, || {
            let pdf = protocol_pdf(&[res.clone()]);
            let docx = protocol_docx(&[res.clone()]);
            let parts = crate::xlsx::zip_unpack(&docx).unwrap();
            let doc = String::from_utf8_lossy(&parts.iter().find(|(n, _)| n == "word/document.xml").unwrap().1).to_string();
            assert!(doc.contains("主要パラメーター"), "Japanese heading in the Word report");
            assert!(doc.contains("プライマー"), "Japanese primer heading");
            assert!(!doc.contains("Key parameters"));
            // the PDF draws the Japanese text as glyph outlines (curves), not as `?`
            let text = String::from_utf8_lossy(&pdf);
            assert!(text.matches(" c\n").count() > 400, "Japanese text is outlined in the PDF");
            assert!(text.contains("0.72 0.15 0.15 rg\n"), "red mutated bases still marked");
            let marks = highlight_rects(&pdf);
            assert!(marks.len() >= 8 && marks.iter().all(|m| m.1 < 200.0));
        });
        crate::i18n::with_lang(crate::i18n::Lang::Zh, || {
            let docx = protocol_docx(&[res.clone()]);
            let parts = crate::xlsx::zip_unpack(&docx).unwrap();
            let doc = String::from_utf8_lossy(&parts.iter().find(|(n, _)| n == "word/document.xml").unwrap().1).to_string();
            assert!(doc.contains("关键参数") && doc.contains("克隆"), "Chinese report");
            let pdf = protocol_pdf(&[res.clone()]);
            let _ = pdf;
        });
        // English is unchanged
        let docx = protocol_docx(&[res]);
        let parts = crate::xlsx::zip_unpack(&docx).unwrap();
        let doc = String::from_utf8_lossy(&parts.iter().find(|(n, _)| n == "word/document.xml").unwrap().1).to_string();
        assert!(doc.contains("Key parameters"));
    }

    #[test]
    fn layout_wraps_marked_text_and_keeps_the_marks() {
        let lines = layout("one [[two three]] four {{five}} six", 60.0, 10.0, false, false);
        assert!(lines.len() >= 2, "wraps: {:?}", lines);
        let all: Vec<(char, Mark)> = lines.iter().flatten().flat_map(|r| r.text.chars().map(move |c| (c, r.mark))).collect();
        let text: String = all.iter().map(|(c, _)| *c).collect();
        assert!(text.contains("one two three four five six") || text.contains("one two three four fivesix"), "{}", text);
        let marked: Vec<char> = all.iter().filter(|(_, m)| *m == Mark::Key).map(|(c, _)| *c).collect();
        assert_eq!(marked, "two three".chars().collect::<Vec<_>>());
        let mut_marks: Vec<char> = all.iter().filter(|(_, m)| *m == Mark::Mutation).map(|(c, _)| *c).collect();
        assert_eq!(mut_marks, "five".chars().collect::<Vec<_>>());
        // long words are hard-broken instead of overflowing
        let l2 = layout("ACGTTGCAACGTTGCAACGTTGCAACGTTGCAACGTTGCAACGTTGCAACGT", 50.0, 10.0, true, false);
        assert!(l2.len() >= 2 && l2.iter().all(|l| l.iter().map(|r| r.text.chars().count()).sum::<usize>() <= 9));
    }
}
