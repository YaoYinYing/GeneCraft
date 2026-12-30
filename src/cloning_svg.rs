//! Cloning-process diagrams for automatic primer designs.
//!
//! A small vector model ([`Diagram`]) is built from a [`CloningProcess`] (templates → PCR →
//! amplicons with their overlap/overhang ends → assembly → product) and rendered three ways:
//!
//! * [`to_svg`] — a standalone SVG image (the "Export SVG…" button and docs),
//! * [`pdf_ops`] — vector drawing operators placed in the PDF protocol (text as glyph outlines,
//!   so Japanese / Chinese labels print correctly),
//! * [`to_png`] — an RGBA PNG (preview thumbnail and the Word `.docx` picture).

use crate::i18n::{t, tf};
use crate::primer_design::{CloningProcess, ProcessKind};
use ab_glyph::{Font as _, FontRef, OutlineCurve, ScaleFont as _};

/// Width of a process diagram in logical units (px); the report scales it to the page width.
pub const DIAGRAM_W: f32 = 760.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rgb(pub u8, pub u8, pub u8);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Anchor {
    Start,
    Middle,
    End,
}

/// One primitive of a diagram.
#[derive(Clone, Debug, PartialEq)]
pub enum Shape {
    Rect { x: f32, y: f32, w: f32, h: f32, rx: f32, fill: Option<Rgb>, stroke: Option<(Rgb, f32)> },
    Circle { cx: f32, cy: f32, r: f32, fill: Option<Rgb>, stroke: Option<(Rgb, f32)> },
    /// Open polyline (`closed = false`, stroked) or polygon (filled and/or outlined).
    Poly { pts: Vec<(f32, f32)>, closed: bool, fill: Option<Rgb>, stroke: Option<(Rgb, f32)> },
    Text { x: f32, y: f32, text: String, size: f32, bold: bool, mono: bool, anchor: Anchor, fill: Rgb },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Diagram {
    pub width: f32,
    pub height: f32,
    pub title: String,
    pub shapes: Vec<Shape>,
}

// ---------------------------------------------------------------------
// Palette
// ---------------------------------------------------------------------

const INK: Rgb = Rgb(31, 41, 55);
const MUTED: Rgb = Rgb(100, 116, 139);
const BORDER: Rgb = Rgb(203, 213, 225);
const CARD: Rgb = Rgb(248, 250, 252);
const WHITE: Rgb = Rgb(255, 255, 255);
const MUT_COL: Rgb = Rgb(200, 38, 38);
const RULE: Rgb = Rgb(226, 232, 240);
/// Fragment colours (body of the amplicon bar, product arc).
const FRAG_COLS: [Rgb; 5] = [Rgb(59, 130, 246), Rgb(16, 185, 129), Rgb(245, 158, 11), Rgb(139, 92, 246), Rgb(6, 182, 212)];
/// Junction colours (overlap / overhang ends that anneal or ligate to each other).
const JUNCTION_COLS: [Rgb; 5] = [Rgb(219, 39, 119), Rgb(13, 148, 136), Rgb(234, 88, 12), Rgb(79, 70, 229), Rgb(101, 163, 13)];

fn tint(c: Rgb, f: f32) -> Rgb {
    Rgb((c.0 as f32 + (255.0 - c.0 as f32) * f).round() as u8, (c.1 as f32 + (255.0 - c.1 as f32) * f).round() as u8, (c.2 as f32 + (255.0 - c.2 as f32) * f).round() as u8)
}

// ---------------------------------------------------------------------
// Text measuring (layout only; the renderers measure real glyphs)
// ---------------------------------------------------------------------

/// Rough width of `s` at `size` logical px, used to lay out and truncate labels.
pub fn estimate_width(s: &str, size: f32, mono: bool, bold: bool) -> f32 {
    s.chars()
        .map(|c| if c.is_ascii() { size * if mono { 0.6 } else if bold { 0.56 } else { 0.52 } } else { size })
        .sum()
}

fn ellipsize(s: &str, max_w: f32, size: f32, bold: bool) -> String {
    if estimate_width(s, size, false, bold) <= max_w {
        return s.to_string();
    }
    let mut out = String::new();
    let budget = (max_w - size).max(0.0);
    let mut w = 0.0;
    for ch in s.chars() {
        let cw = estimate_width(&ch.to_string(), size, false, bold);
        if w + cw > budget {
            break;
        }
        w += cw;
        out.push(ch);
    }
    out.push('…');
    out
}

/// Like [`ellipsize`] for monospace text (0.6 em per character).
fn ellipsize_mono(s: &str, max_w: f32, size: f32) -> String {
    if estimate_width(s, size, true, false) <= max_w {
        return s.to_string();
    }
    let mut out = String::new();
    let budget = (max_w - size * 0.6).max(0.0);
    let mut w = 0.0;
    for ch in s.chars() {
        let cw = estimate_width(&ch.to_string(), size, true, false);
        if w + cw > budget {
            break;
        }
        w += cw;
        out.push(ch);
    }
    out.push('…');
    out
}

// ---------------------------------------------------------------------
// Diagram builder
// ---------------------------------------------------------------------

/// Method name shown on the diagram header and beside the assembly arrow.
pub fn method_label(p: &CloningProcess) -> String {
    match p.kind {
        ProcessKind::GibsonAssembly => t("Gibson assembly").to_string(),
        ProcessKind::GoldenGateAssembly => tf("Golden Gate ({})", &[&p.enzyme]),
        ProcessKind::GibsonMutagenesis => t("Gibson mutagenesis").to_string(),
        ProcessKind::GoldenGateMutagenesis => tf("Golden Gate ({}) mutagenesis", &[&p.enzyme]),
    }
}

fn method_arrow_label(p: &CloningProcess) -> String {
    match p.kind {
        ProcessKind::GibsonAssembly | ProcessKind::GibsonMutagenesis => t("Gibson assembly").to_string(),
        ProcessKind::GoldenGateAssembly | ProcessKind::GoldenGateMutagenesis => tf("Golden Gate ({})", &[&p.enzyme]),
    }
}

const COL_A_X: f32 = 16.0;
const COL_A_W: f32 = 236.0;
const COL_B_X: f32 = 284.0;
const COL_B_W: f32 = 196.0;
const COL_C_CX: f32 = 660.0;
const COL_C_W: f32 = 200.0;
const Y_TOP: f32 = 74.0;
const ROW_H: f32 = 88.0;
const ROW_BOX_OFFSET: f32 = 44.0;
/// Accent used by the step-number badges.
const ACCENT: Rgb = Rgb(37, 99, 235);
const ACCENT_SOFT: Rgb = Rgb(224, 231, 255);

fn arc_points(cx: f32, cy: f32, r: f32, a0: f32, a1: f32) -> Vec<(f32, f32)> {
    // angles in degrees, clockwise on screen (y down) from -90° (top)
    let sweep = a1 - a0;
    let steps = ((sweep.abs() / 6.0).ceil() as usize).max(2);
    (0..=steps)
        .map(|i| {
            let a = (a0 + sweep * i as f32 / steps as f32).to_radians();
            (cx + r * a.cos(), cy + r * a.sin())
        })
        .collect()
}

/// Build the cloning-process diagram of a design.
pub fn process_diagram(p: &CloningProcess) -> Diagram {
    let n = p.fragments.len();
    let mut shapes: Vec<Shape> = Vec::new();
    let rows_h = ROW_H * n.max(1) as f32;
    // room for the product ring and its two label lines under it
    let body_h = rows_h.max(170.0);
    let blocks_top = Y_TOP + (body_h - rows_h) / 2.0;
    let cy_row = |i: usize| blocks_top + ROW_H * i as f32 + ROW_BOX_OFFSET;
    let cy_mid = Y_TOP + body_h / 2.0;
    let mut y_after = Y_TOP + body_h;
    let _ = &mut y_after;

    // ---- header: product title and a method pill on the right ----
    let title = ellipsize(&p.product_name, 470.0, 16.5, true);
    shapes.push(Shape::Text { x: COL_A_X, y: 28.0, text: title, size: 16.5, bold: true, mono: false, anchor: Anchor::Start, fill: INK });
    let mlabel = ellipsize(&method_label(p), 270.0, 10.5, true);
    let mw = estimate_width(&mlabel, 10.5, false, true) + 20.0;
    shapes.push(Shape::Rect { x: DIAGRAM_W - COL_A_X - mw, y: 12.5, w: mw, h: 21.0, rx: 10.5, fill: Some(CARD), stroke: Some((BORDER, 1.0)) });
    shapes.push(Shape::Text { x: DIAGRAM_W - COL_A_X - mw / 2.0, y: 27.0, text: mlabel, size: 10.5, bold: true, mono: false, anchor: Anchor::Middle, fill: MUTED });

    // ---- step headers: numbered badges over the three columns ----
    let step_header = |shapes: &mut Vec<Shape>, x: f32, num: &str, label: &str| {
        shapes.push(Shape::Circle { cx: x + 9.0, cy: 54.5, r: 8.5, fill: Some(ACCENT_SOFT), stroke: None });
        shapes.push(Shape::Text { x: x + 9.0, y: 58.0, text: num.to_string(), size: 10.0, bold: true, mono: false, anchor: Anchor::Middle, fill: ACCENT });
        shapes.push(Shape::Text { x: x + 23.0, y: 58.0, text: label.to_string(), size: 10.5, bold: true, mono: false, anchor: Anchor::Start, fill: MUTED });
    };
    step_header(&mut shapes, COL_A_X, "1", "PCR");
    step_header(&mut shapes, COL_B_X, "2", t("Amplicons"));
    step_header(&mut shapes, COL_C_CX - COL_C_W / 2.0, "3", t("Product"));
    shapes.push(Shape::Poly { pts: vec![(COL_A_X, 68.0), (DIAGRAM_W - COL_A_X, 68.0)], closed: false, fill: None, stroke: Some((RULE, 1.0)) });

    if n == 0 {
        shapes.push(Shape::Text { x: DIAGRAM_W / 2.0, y: cy_mid + 4.0, text: t("No fragments to draw.").to_string(), size: 11.5, bold: false, mono: false, anchor: Anchor::Middle, fill: MUTED });
        return Diagram { width: DIAGRAM_W, height: Y_TOP + body_h + 14.0, title: p.product_name.clone(), shapes };
    }

    let total_len: usize = p.fragments.iter().map(|f| f.length).sum::<usize>().max(1);

    for (i, f) in p.fragments.iter().enumerate() {
        let cy = cy_row(i);
        let frag_col = FRAG_COLS[i % FRAG_COLS.len()];
        let j_start = JUNCTION_COLS[((i + n - 1) % n) % JUNCTION_COLS.len()];
        let j_end = JUNCTION_COLS[i % JUNCTION_COLS.len()];

        // ---- template card ----
        shapes.push(Shape::Rect { x: COL_A_X, y: cy - 38.0, w: COL_A_W, h: 76.0, rx: 10.0, fill: Some(CARD), stroke: Some((BORDER, 1.0)) });
        if f.template_circular {
            shapes.push(Shape::Circle { cx: COL_A_X + 27.0, cy, r: 13.0, fill: None, stroke: Some((frag_col, 3.0)) });
        } else {
            shapes.push(Shape::Rect { x: COL_A_X + 13.0, y: cy - 5.0, w: 28.0, h: 10.0, rx: 5.0, fill: Some(frag_col), stroke: None });
        }
        let tx = COL_A_X + 50.0;
        let tw = COL_A_W - 58.0;
        shapes.push(Shape::Text { x: tx, y: cy - 20.0, text: ellipsize(&f.label, tw, 12.5, true), size: 12.5, bold: true, mono: false, anchor: Anchor::Start, fill: INK });
        shapes.push(Shape::Text { x: tx, y: cy - 4.0, text: ellipsize(&tf("{} bp template", &[&f.length.to_string()]), tw, 9.5, false), size: 9.5, bold: false, mono: false, anchor: Anchor::Start, fill: MUTED });
        // one line per primer so the names stay readable
        if !f.forward.is_empty() {
            shapes.push(Shape::Text { x: tx, y: cy + 10.5, text: ellipsize_mono(&format!("F {}", f.forward), tw, 8.5), size: 8.5, bold: false, mono: true, anchor: Anchor::Start, fill: MUTED });
        }
        if !f.reverse.is_empty() {
            shapes.push(Shape::Text { x: tx, y: cy + 24.5, text: ellipsize_mono(&format!("R {}", f.reverse), tw, 8.5), size: 8.5, bold: false, mono: true, anchor: Anchor::Start, fill: MUTED });
        }

        // ---- PCR arrow ----
        shapes.push(Shape::Poly { pts: vec![(COL_A_X + COL_A_W + 3.0, cy), (COL_B_X - 11.0, cy)], closed: false, fill: None, stroke: Some((MUTED, 1.6)) });
        shapes.push(Shape::Poly { pts: vec![(COL_B_X - 1.0, cy), (COL_B_X - 11.0, cy - 5.0), (COL_B_X - 11.0, cy + 5.0)], closed: true, fill: Some(MUTED), stroke: None });

        // ---- amplicon bar ----
        let bx = COL_B_X;
        let bw = COL_B_W;
        let cap_w = |o: &str| if o.chars().count() > 4 { 36.0 } else { 26.0 };
        let cw_s = cap_w(&f.start_overlap);
        let cw_e = cap_w(&f.end_overlap);
        shapes.push(Shape::Rect { x: bx, y: cy - 9.0, w: bw, h: 18.0, rx: 5.0, fill: Some(tint(frag_col, 0.72)), stroke: Some((frag_col, 1.0)) });
        let cap = |x: f32, w: f32, col: Rgb, ov: &str| -> Vec<Shape> {
            let mut v = vec![Shape::Rect { x, y: cy - 10.0, w, h: 20.0, rx: 5.0, fill: Some(col), stroke: None }];
            let label = if ov.is_empty() {
                String::new()
            } else if ov.chars().count() <= 4 {
                ov.to_string()
            } else {
                tf("{} bp", &[&ov.chars().count().to_string()])
            };
            if !label.is_empty() {
                let short = label.chars().count() <= 4;
                let size = if short { 8.5 } else { 7.5 };
                v.push(Shape::Text { x: x + w / 2.0, y: cy + 3.0, text: label, size, bold: true, mono: short, anchor: Anchor::Middle, fill: WHITE });
            }
            v
        };
        shapes.extend(cap(bx, cw_s, j_start, &f.start_overlap));
        shapes.extend(cap(bx + bw - cw_e, cw_e, j_end, &f.end_overlap));

        let len_txt = tf("{} bp", &[&f.amplicon_len.to_string()]);
        let lbl = ellipsize(&f.label, bw - 62.0, 12.0, true);
        shapes.push(Shape::Text { x: bx, y: cy - 18.0, text: lbl, size: 12.0, bold: true, mono: false, anchor: Anchor::Start, fill: INK });
        shapes.push(Shape::Text { x: bx + bw, y: cy - 18.0, text: len_txt, size: 9.5, bold: false, mono: false, anchor: Anchor::End, fill: MUTED });
        if let Some((mlabel, cod)) = &f.mutation {
            // the mutated bases are marked in red on the bar (in the overhang cap for a Golden
            // Gate mutagenesis fragment, near the 5' end for a whole-plasmid amplicon)
            let x = if p.kind == ProcessKind::GoldenGateMutagenesis && i == 0 {
                bx + cw_s + 8.0
            } else {
                bx + cw_s + (bw - cw_s - cw_e) * 0.16
            };
            shapes.push(Shape::Poly { pts: vec![(x, cy - 12.0), (x + 5.0, cy - 7.0), (x, cy -2.0), (x - 5.0, cy - 7.0)], closed: true, fill: Some(MUT_COL), stroke: Some((WHITE, 1.0)) });
            let mtxt = ellipsize(&format!("{} · {}", mlabel, cod), bw - 4.0, 9.5, true);
            shapes.push(Shape::Text { x: bx, y: cy + 25.0, text: mtxt, size: 9.5, bold: true, mono: false, anchor: Anchor::Start, fill: MUT_COL });
        } else {
            shapes.push(Shape::Text { x: bx, y: cy + 25.0, text: ellipsize(&f.template, bw, 9.0, false), size: 9.0, bold: false, mono: false, anchor: Anchor::Start, fill: MUTED });
        }
    }

    // ---- assembly arrow (column B → product) with the method in a pill above it ----
    let ax0 = COL_B_X + COL_B_W + 8.0;
    let ax1 = COL_C_CX - 48.0 - 14.0;
    let amid = (ax0 + ax1) / 2.0;
    shapes.push(Shape::Poly { pts: vec![(ax0, cy_mid), (ax1 - 11.0, cy_mid)], closed: false, fill: None, stroke: Some((INK, 2.2)) });
    shapes.push(Shape::Poly { pts: vec![(ax1, cy_mid), (ax1 - 12.0, cy_mid - 6.5), (ax1 - 12.0, cy_mid + 6.5)], closed: true, fill: Some(INK), stroke: None });
    let alabel = method_arrow_label(p);
    let max_w = 126.0;
    let lines: Vec<String> = if estimate_width(&alabel, 9.5, false, true) <= max_w {
        vec![alabel.clone()]
    } else {
        // two lines: split at the space that keeps both halves inside the pill
        let mut best: Option<(f32, Vec<String>)> = None;
        for (ix, ch) in alabel.char_indices() {
            if ch == ' ' {
                let a = alabel[..ix].to_string();
                let b = alabel[ix + 1..].to_string();
                let wa = estimate_width(&a, 9.5, false, true);
                let wb = estimate_width(&b, 9.5, false, true);
                if wa <= max_w && wb <= max_w && best.as_ref().map(|(c, _)| wa.max(wb) < *c).unwrap_or(true) {
                    best = Some((wa.max(wb), vec![a, b]));
                }
            }
        }
        match best {
            Some((_, v)) => v,
            None => match alabel.find(' ') {
                Some(sp) => vec![ellipsize(&alabel[..sp], max_w, 9.5, true), ellipsize(&alabel[sp + 1..], max_w, 9.5, true)],
                None => vec![ellipsize(&alabel, max_w, 9.5, true)],
            },
        }
    };
    let lw = lines.iter().map(|l| estimate_width(l, 9.5, false, true)).fold(0.0f32, f32::max) + 18.0;
    let lh = 14.5 * lines.len() as f32 + 9.0;
    let pill_top = cy_mid - 13.0 - lh;
    shapes.push(Shape::Rect { x: amid - lw / 2.0, y: pill_top, w: lw, h: lh, rx: 8.0, fill: Some(WHITE), stroke: Some((INK, 1.0)) });
    for (k, line) in lines.iter().enumerate() {
        shapes.push(Shape::Text { x: amid, y: pill_top + 14.5 + 14.0 * k as f32, text: line.clone(), size: 9.5, bold: true, mono: false, anchor: Anchor::Middle, fill: INK });
    }

    // ---- product ----
    let r_out = 48.0;
    let r_in = 29.0;
    if p.circular {
        let mut a = -90.0f32;
        let mut starts: Vec<f32> = Vec::new();
        for (i, f) in p.fragments.iter().enumerate() {
            let sweep = 360.0 * f.length as f32 / total_len as f32;
            starts.push(a);
            let mut pts = arc_points(COL_C_CX, cy_mid, r_out, a, a + sweep);
            let mut inner = arc_points(COL_C_CX, cy_mid, r_in, a, a + sweep);
            inner.reverse();
            pts.extend(inner);
            shapes.push(Shape::Poly { pts, closed: true, fill: Some(FRAG_COLS[i % FRAG_COLS.len()]), stroke: None });
            a += sweep;
        }
        shapes.push(Shape::Circle { cx: COL_C_CX, cy: cy_mid, r: r_out + 0.5, fill: None, stroke: Some((INK, 1.2)) });
        shapes.push(Shape::Circle { cx: COL_C_CX, cy: cy_mid, r: r_in, fill: None, stroke: Some((INK, 1.0)) });
        // junction ticks in the junction colour (same colour as the matching amplicon ends)
        for i in 0..n {
            let ang = starts[i].to_radians();
            let (s, c) = (ang.sin(), ang.cos());
            let col = JUNCTION_COLS[((i + n - 1) % n) % JUNCTION_COLS.len()];
            shapes.push(Shape::Poly {
                pts: vec![(COL_C_CX + (r_in - 5.0) * c, cy_mid + (r_in - 5.0) * s), (COL_C_CX + (r_out + 5.0) * c, cy_mid + (r_out + 5.0) * s)],
                closed: false,
                fill: None,
                stroke: Some((col, 4.0)),
            });
        }
        // the mutation: a red tick along the product ring
        for (i, f) in p.fragments.iter().enumerate() {
            if f.mutation.is_some() {
                let sweep = 360.0 * f.length as f32 / total_len as f32;
                let frac = if n == 1 { 0.12 } else { 0.04 };
                let ang = (starts[i] + sweep * frac).to_radians();
                let (s, c) = (ang.sin(), ang.cos());
                shapes.push(Shape::Poly {
                    pts: vec![(COL_C_CX + (r_in - 5.0) * c, cy_mid + (r_in - 5.0) * s), (COL_C_CX + (r_out + 5.0) * c, cy_mid + (r_out + 5.0) * s)],
                    closed: false,
                    fill: None,
                    stroke: Some((MUT_COL, 4.5)),
                });
            }
        }
        let pname = ellipsize(&p.product_name, COL_C_W, 12.0, true);
        shapes.push(Shape::Text { x: COL_C_CX, y: cy_mid + r_out + 21.0, text: pname, size: 12.0, bold: true, mono: false, anchor: Anchor::Middle, fill: INK });
        shapes.push(Shape::Text { x: COL_C_CX, y: cy_mid + r_out + 37.0, text: tf("{} bp · circular", &[&p.product_len.to_string()]), size: 9.5, bold: false, mono: false, anchor: Anchor::Middle, fill: MUTED });
    } else {
        let bw = COL_C_W - 16.0;
        let bx = COL_C_CX - bw / 2.0;
        let mut x = bx;
        for (i, f) in p.fragments.iter().enumerate() {
            let w = (bw * f.length as f32 / total_len as f32).max(2.0);
            shapes.push(Shape::Rect { x, y: cy_mid - 8.0, w, h: 16.0, rx: 3.0, fill: Some(FRAG_COLS[i % FRAG_COLS.len()]), stroke: Some((WHITE, 1.0)) });
            x += w;
        }
        shapes.push(Shape::Text { x: COL_C_CX, y: cy_mid + 28.0, text: ellipsize(&p.product_name, COL_C_W, 12.0, true), size: 12.0, bold: true, mono: false, anchor: Anchor::Middle, fill: INK });
        shapes.push(Shape::Text { x: COL_C_CX, y: cy_mid + 44.0, text: tf("{} bp · linear", &[&p.product_len.to_string()]), size: 9.5, bold: false, mono: false, anchor: Anchor::Middle, fill: MUTED });
    }

    // ---- legend card: junctions (in the junction colour) and mutations ----
    let mut rows: Vec<(Rgb, String, bool)> = Vec::new();
    for i in 0..n {
        let from = &p.fragments[i].label;
        let to = &p.fragments[(i + 1) % n].label;
        let ov = &p.fragments[i].end_overlap;
        let c = ov.chars().count();
        let ovd = if c == 0 {
            String::new()
        } else if c <= 8 {
            ov.clone()
        } else {
            let head: String = ov.chars().take(8).collect();
            format!("{} bp ({}{})", c, head, "…")
        };
        let col = JUNCTION_COLS[i % JUNCTION_COLS.len()];
        let text = if from == to {
            // one fragment closing on itself (whole-plasmid inverse PCR): the ends anneal to each other
            if ovd.is_empty() {
                tf("Circularisation of {}", &[from])
            } else {
                tf("Circularisation overlap: {}", &[&ovd])
            }
        } else if ovd.is_empty() {
            tf("Junction {} → {}", &[from, to])
        } else {
            tf("Junction {} → {}: {}", &[from, to, &ovd])
        };
        rows.push((col, text, false));
    }
    for f in &p.fragments {
        if let Some((mlabel, cod)) = &f.mutation {
            rows.push((MUT_COL, tf("Mutation {} ({})", &[mlabel, cod]), true));
        }
    }
    let mut height = Y_TOP + body_h + 14.0;
    if !rows.is_empty() {
        let top = Y_TOP + body_h + 12.0;
        let box_w = DIAGRAM_W - 2.0 * COL_A_X;
        let h = rows.len() as f32 * 16.0 + 10.0;
        shapes.push(Shape::Rect { x: COL_A_X, y: top, w: box_w, h, rx: 8.0, fill: Some(CARD), stroke: Some((BORDER, 1.0)) });
        let mut y = top + 16.5;
        for (col, text, bold) in &rows {
            shapes.push(Shape::Rect { x: COL_A_X + 10.0, y: y - 8.5, w: 10.0, h: 10.0, rx: 2.0, fill: Some(*col), stroke: None });
            shapes.push(Shape::Text {
                x: COL_A_X + 26.0,
                y,
                text: ellipsize(text, box_w - 38.0, 9.5, *bold),
                size: 9.5,
                bold: *bold,
                mono: false,
                anchor: Anchor::Start,
                fill: if *bold { MUT_COL } else { INK },
            });
            y += 16.0;
        }
        height = top + h + 12.0;
    }
    let title = format!("{} — {}", p.product_name, method_label(p));
    Diagram { width: DIAGRAM_W, height, title, shapes }
}

/// Standalone SVG of the cloning process of a design.
pub fn process_svg(p: &CloningProcess) -> String {
    to_svg(&process_diagram(p))
}

/// PNG (RGBA) of the cloning process, `scale` × the logical diagram size.
pub fn process_png(p: &CloningProcess, scale: f32) -> Vec<u8> {
    to_png(&process_diagram(p), scale)
}

// ---------------------------------------------------------------------
// SVG
// ---------------------------------------------------------------------

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

fn hex(c: Rgb) -> String {
    format!("#{:02x}{:02x}{:02x}", c.0, c.1, c.2)
}

fn num(v: f32) -> String {
    let s = format!("{:.2}", v);
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" {
        "0".to_string()
    } else {
        s.to_string()
    }
}

fn svg_paint(fill: &Option<Rgb>, stroke: &Option<(Rgb, f32)>) -> String {
    let mut a = format!(" fill=\"{}\"", fill.map(hex).unwrap_or_else(|| "none".to_string()));
    if let Some((c, w)) = stroke {
        a.push_str(&format!(" stroke=\"{}\" stroke-width=\"{}\"", hex(*c), num(*w)));
    }
    a
}

/// Render a diagram as a standalone SVG document.
pub fn to_svg(d: &Diagram) -> String {
    let mut s = String::new();
    s.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    s.push_str(&format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{}\" height=\"{}\" viewBox=\"0 0 {} {}\" font-family=\"Helvetica, Arial, sans-serif\">\n",
        num(d.width),
        num(d.height),
        num(d.width),
        num(d.height)
    ));
    s.push_str(&format!("  <title>{}</title>\n", xml_escape(&d.title)));
    s.push_str(&format!("  <rect x=\"0\" y=\"0\" width=\"{}\" height=\"{}\" fill=\"#ffffff\"/>\n", num(d.width), num(d.height)));
    for sh in &d.shapes {
        match sh {
            Shape::Rect { x, y, w, h, rx, fill, stroke } => {
                let mut a = format!("<rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\"", num(*x), num(*y), num(*w), num(*h));
                if *rx > 0.0 {
                    a.push_str(&format!(" rx=\"{}\"", num(*rx)));
                }
                a.push_str(&svg_paint(fill, stroke));
                s.push_str(&format!("  {}/>\n", a));
            }
            Shape::Circle { cx, cy, r, fill, stroke } => {
                s.push_str(&format!("  <circle cx=\"{}\" cy=\"{}\" r=\"{}\"{}/>\n", num(*cx), num(*cy), num(*r), svg_paint(fill, stroke)));
            }
            Shape::Poly { pts, closed, fill, stroke } => {
                let points: Vec<String> = pts.iter().map(|(x, y)| format!("{},{}", num(*x), num(*y))).collect();
                let tag = if *closed { "polygon" } else { "polyline" };
                let mut a = svg_paint(fill, stroke);
                if !*closed && stroke.is_some() {
                    a.push_str(" stroke-linecap=\"round\" stroke-linejoin=\"round\"");
                }
                s.push_str(&format!("  <{} points=\"{}\"{}/>\n", tag, points.join(" "), a));
            }
            Shape::Text { x, y, text, size, bold, mono, anchor, fill } => {
                let anchor_attr = match anchor {
                    Anchor::Start => "start",
                    Anchor::Middle => "middle",
                    Anchor::End => "end",
                };
                let mut a = format!("<text x=\"{}\" y=\"{}\" font-size=\"{}\" text-anchor=\"{}\" fill=\"{}\"", num(*x), num(*y), num(*size), anchor_attr, hex(*fill));
                if *bold {
                    a.push_str(" font-weight=\"700\"");
                }
                if *mono {
                    a.push_str(" font-family=\"Courier New, monospace\"");
                }
                s.push_str(&format!("  {a}>{}</text>\n", xml_escape(text)));
            }
        }
    }
    s.push_str("</svg>\n");
    s
}

// ---------------------------------------------------------------------
// Glyph outlines (shared by the PDF operators and the PNG rasteriser)
// ---------------------------------------------------------------------

struct Fonts {
    regular: FontRef<'static>,
    bold: FontRef<'static>,
    mono: FontRef<'static>,
    cjk: FontRef<'static>,
}

impl Fonts {
    fn load() -> Fonts {
        Fonts {
            regular: FontRef::try_from_slice(include_bytes!("../assets/fonts/DejaVuSans.ttf")).expect("DejaVuSans"),
            bold: FontRef::try_from_slice(include_bytes!("../assets/fonts/DejaVuSans-Bold.ttf")).expect("DejaVuSans-Bold"),
            mono: FontRef::try_from_slice(include_bytes!("../assets/fonts/DejaVuSansMono.ttf")).expect("DejaVuSansMono"),
            cjk: FontRef::try_from_slice(include_bytes!("../assets/fonts/DroidSansFallback.ttf")).expect("DroidSansFallback"),
        }
    }
    fn primary(&self, bold: bool, mono: bool) -> &FontRef<'static> {
        if mono {
            &self.mono
        } else if bold {
            &self.bold
        } else {
            &self.regular
        }
    }
    /// Font index (0 regular, 1 bold, 2 mono, 3 CJK fallback) and glyph id for `ch`.
    fn lookup(&self, ch: char, bold: bool, mono: bool) -> Option<(usize, ab_glyph::GlyphId)> {
        let p = self.primary(bold, mono);
        let id = p.glyph_id(ch);
        if id.0 != 0 {
            return Some((if mono { 2 } else if bold { 1 } else { 0 }, id));
        }
        let id = self.cjk.glyph_id(ch);
        if id.0 != 0 {
            return Some((3, id));
        }
        None
    }
    fn font(&self, idx: usize) -> &FontRef<'static> {
        match idx {
            0 => &self.regular,
            1 => &self.bold,
            2 => &self.mono,
            _ => &self.cjk,
        }
    }
    /// Advance width of `s` at `size` (same units as `size`).
    fn advance(&self, s: &str, size: f32, bold: bool, mono: bool) -> f32 {
        let mut w = 0.0;
        for ch in s.chars() {
            if let Some((fi, id)) = self.lookup(ch, bold, mono) {
                w += self.font(fi).as_scaled(size).h_advance(id);
            } else {
                w += size * 0.3;
            }
        }
        w
    }
}

/// Outlines of one glyph in "font height = `size`" units, y up from the baseline origin.
fn outlines(fonts: &Fonts, ch: char, size: f32, bold: bool, mono: bool) -> (Vec<OutlineCurve>, f32) {
    let Some((fi, id)) = fonts.lookup(ch, bold, mono) else {
        return (Vec::new(), size * 0.3);
    };
    let font = fonts.font(fi);
    let scaled = font.as_scaled(size);
    let sf = scaled.scale_factor();
    let adv = scaled.h_advance(id);
    let Some(outline) = font.outline(id) else {
        return (Vec::new(), adv);
    };
    let sc = |p: ab_glyph::Point| ab_glyph::point(p.x * sf.horizontal, p.y * sf.vertical);
    let curves = outline
        .curves
        .iter()
        .map(|c| match *c {
            OutlineCurve::Line(a, b) => OutlineCurve::Line(sc(a), sc(b)),
            OutlineCurve::Quad(a, b, c) => OutlineCurve::Quad(sc(a), sc(b), sc(c)),
            OutlineCurve::Cubic(a, b, c, d) => OutlineCurve::Cubic(sc(a), sc(b), sc(c), sc(d)),
        })
        .collect();
    (curves, adv)
}

// ---------------------------------------------------------------------
// PDF operators
// ---------------------------------------------------------------------

/// Width of `text` drawn as glyph outlines at `size` points (same fonts as [`pdf_text`]).
pub fn pdf_text_width(text: &str, size: f32, bold: bool, mono: bool) -> f32 {
    Fonts::load().advance(text, size, bold, mono)
}

fn pdf_xy(x: f32, y: f32, ox: f32, oy: f32, scale: f32, dh: f32) -> (f32, f32) {
    (ox + x * scale, oy + (dh - y) * scale)
}

fn pdf_col(c: Rgb) -> String {
    format!("{:.3} {:.3} {:.3}", c.0 as f32 / 255.0, c.1 as f32 / 255.0, c.2 as f32 / 255.0)
}

/// Draw one line of text as filled glyph outlines at `(x, baseline)` in PDF coordinates (y up,
/// points). `anchor` shifts `x` for centred / right-aligned text.
pub fn pdf_text(out: &mut Vec<u8>, text: &str, x: f32, baseline: f32, size: f32, bold: bool, mono: bool, anchor: Anchor, col: Rgb) {
    if text.is_empty() || size <= 0.0 {
        return;
    }
    let fonts = Fonts::load();
    let w = fonts.advance(text, size, bold, mono);
    let mut pen = match anchor {
        Anchor::Start => x,
        Anchor::Middle => x - w / 2.0,
        Anchor::End => x - w,
    };
    let mut ops = String::new();
    for ch in text.chars() {
        let (curves, adv) = outlines(&fonts, ch, size, bold, mono);
        let mut prev: Option<(f32, f32)> = None;
        for curve in &curves {
            let (a, seg, end): ((f32, f32), String, (f32, f32)) = match *curve {
                OutlineCurve::Line(a, b) => ((pen + a.x, baseline + a.y), format!("{:.2} {:.2} l\n", pen + b.x, baseline + b.y), (pen + b.x, baseline + b.y)),
                OutlineCurve::Quad(a, c, b) => {
                    let c1 = (a.x + (c.x - a.x) * 2.0 / 3.0, a.y + (c.y - a.y) * 2.0 / 3.0);
                    let c2 = (b.x + (c.x - b.x) * 2.0 / 3.0, b.y + (c.y - b.y) * 2.0 / 3.0);
                    (
                        (pen + a.x, baseline + a.y),
                        format!("{:.2} {:.2} {:.2} {:.2} {:.2} {:.2} c\n", pen + c1.0, baseline + c1.1, pen + c2.0, baseline + c2.1, pen + b.x, baseline + b.y),
                        (pen + b.x, baseline + b.y),
                    )
                }
                OutlineCurve::Cubic(a, c1, c2, b) => (
                    (pen + a.x, baseline + a.y),
                    format!("{:.2} {:.2} {:.2} {:.2} {:.2} {:.2} c\n", pen + c1.x, baseline + c1.y, pen + c2.x, baseline + c2.y, pen + b.x, baseline + b.y),
                    (pen + b.x, baseline + b.y),
                ),
            };
            let cont = prev.map(|p| (p.0 - a.0).abs() < 0.08 && (p.1 - a.1).abs() < 0.08).unwrap_or(false);
            if !cont {
                if prev.is_some() {
                    ops.push_str("h\n");
                }
                ops.push_str(&format!("{:.2} {:.2} m\n", a.0, a.1));
            }
            ops.push_str(&seg);
            prev = Some(end);
        }
        if prev.is_some() {
            ops.push_str("h\n");
        }
        pen += adv;
    }
    if !ops.is_empty() {
        out.extend_from_slice(format!("q {} rg\n", pdf_col(col)).as_bytes());
        out.extend_from_slice(ops.as_bytes());
        out.extend_from_slice(b"f Q 0 0 0 rg\n");
    }
}

fn round_rect_path(x: f32, y: f32, w: f32, h: f32, r: f32) -> String {
    // in PDF coordinates (y up): x, y = bottom-left corner
    let r = r.min(w / 2.0).min(h / 2.0).max(0.0);
    let k = r * 0.5523;
    let mut s = String::new();
    if r <= 0.0 {
        s.push_str(&format!("{:.2} {:.2} {:.2} {:.2} re ", x, y, w, h));
    } else {
        s.push_str(&format!("{:.2} {:.2} m\n", x + r, y));
        s.push_str(&format!("{:.2} {:.2} l\n", x + w - r, y));
        s.push_str(&format!("{:.2} {:.2} {:.2} {:.2} {:.2} {:.2} c\n", x + w - r + k, y, x + w, y + r - k, x + w, y + r));
        s.push_str(&format!("{:.2} {:.2} l\n", x + w, y + h - r));
        s.push_str(&format!("{:.2} {:.2} {:.2} {:.2} {:.2} {:.2} c\n", x + w, y + h - r + k, x + w - r + k, y + h, x + w - r, y + h));
        s.push_str(&format!("{:.2} {:.2} l\n", x + r, y + h));
        s.push_str(&format!("{:.2} {:.2} {:.2} {:.2} {:.2} {:.2} c\n", x + r - k, y + h, x, y + h - r + k, x, y + h - r));
        s.push_str(&format!("{:.2} {:.2} l\n", x, y + r));
        s.push_str(&format!("{:.2} {:.2} {:.2} {:.2} {:.2} {:.2} c\n", x, y + r - k, x + r - k, y, x + r, y));
        s.push_str("h\n");
    }
    s
}

fn circle_path(cx: f32, cy: f32, r: f32) -> String {
    let k = r * 0.5523;
    let mut s = String::new();
    s.push_str(&format!("{:.2} {:.2} m\n", cx + r, cy));
    s.push_str(&format!("{:.2} {:.2} {:.2} {:.2} {:.2} {:.2} c\n", cx + r, cy + k, cx + k, cy + r, cx, cy + r));
    s.push_str(&format!("{:.2} {:.2} {:.2} {:.2} {:.2} {:.2} c\n", cx - k, cy + r, cx - r, cy + k, cx - r, cy));
    s.push_str(&format!("{:.2} {:.2} {:.2} {:.2} {:.2} {:.2} c\n", cx - r, cy - k, cx - k, cy - r, cx, cy - r));
    s.push_str(&format!("{:.2} {:.2} {:.2} {:.2} {:.2} {:.2} c\n", cx + k, cy - r, cx + r, cy - k, cx + r, cy));
    s.push_str("h\n");
    s
}

fn poly_path(pts: &[(f32, f32)], ox: f32, oy: f32, scale: f32, dh: f32, closed: bool) -> String {
    let mut s = String::new();
    for (i, (x, y)) in pts.iter().enumerate() {
        let (px, py) = pdf_xy(*x, *y, ox, oy, scale, dh);
        s.push_str(&format!("{:.2} {:.2} {}\n", px, py, if i == 0 { "m" } else { "l" }));
    }
    if closed {
        s.push_str("h\n");
    }
    s
}

/// Append the PDF drawing operators of `d` placed with its bottom-left corner at `(ox, oy)`
/// (PDF points, y up) and scaled by `scale`.
pub fn pdf_ops(d: &Diagram, ox: f32, oy: f32, scale: f32, out: &mut Vec<u8>) {
    let dh = d.height;
    for sh in &d.shapes {
        match sh {
            Shape::Rect { x, y, w, h, rx, fill, stroke } => {
                let (px, py_top) = pdf_xy(*x, *y, ox, oy, scale, dh);
                let pw = *w * scale;
                let ph = *h * scale;
                let path = round_rect_path(px, py_top - ph, pw, ph, *rx * scale);
                match (fill, stroke) {
                    (Some(f), Some((sc, sw))) => {
                        out.extend_from_slice(format!("q {} rg {} RG {:.2} w\n{}B Q 0 0 0 rg 0 0 0 RG\n", pdf_col(*f), pdf_col(*sc), sw * scale, path).as_bytes());
                    }
                    (Some(f), None) => {
                        out.extend_from_slice(format!("q {} rg\n{}f Q 0 0 0 rg\n", pdf_col(*f), path).as_bytes());
                    }
                    (None, Some((sc, sw))) => {
                        out.extend_from_slice(format!("q {} RG {:.2} w\n{}S Q 0 0 0 RG\n", pdf_col(*sc), sw * scale, path).as_bytes());
                    }
                    (None, None) => {}
                }
            }
            Shape::Circle { cx, cy, r, fill, stroke } => {
                let (px, py) = pdf_xy(*cx, *cy, ox, oy, scale, dh);
                let path = circle_path(px, py, *r * scale);
                match (fill, stroke) {
                    (Some(f), Some((sc, sw))) => {
                        out.extend_from_slice(format!("q {} rg {} RG {:.2} w\n{}B Q 0 0 0 rg 0 0 0 RG\n", pdf_col(*f), pdf_col(*sc), sw * scale, path).as_bytes());
                    }
                    (Some(f), None) => {
                        out.extend_from_slice(format!("q {} rg\n{}f Q 0 0 0 rg\n", pdf_col(*f), path).as_bytes());
                    }
                    (None, Some((sc, sw))) => {
                        out.extend_from_slice(format!("q {} RG {:.2} w 1 j 1 J\n{}S Q 0 0 0 RG\n", pdf_col(*sc), sw * scale, path).as_bytes());
                    }
                    (None, None) => {}
                }
            }
            Shape::Poly { pts, closed, fill, stroke } => {
                let path = poly_path(pts, ox, oy, scale, dh, *closed);
                match (fill, stroke) {
                    (Some(f), Some((sc, sw))) => {
                        out.extend_from_slice(format!("q {} rg {} RG {:.2} w 1 j 1 J\n{}B Q 0 0 0 rg 0 0 0 RG\n", pdf_col(*f), pdf_col(*sc), sw * scale, path).as_bytes());
                    }
                    (Some(f), None) => {
                        out.extend_from_slice(format!("q {} rg\n{}f Q 0 0 0 rg\n", pdf_col(*f), path).as_bytes());
                    }
                    (None, Some((sc, sw))) => {
                        out.extend_from_slice(format!("q {} RG {:.2} w 1 j 1 J\n{}S Q 0 0 0 RG\n", pdf_col(*sc), sw * scale, path).as_bytes());
                    }
                    (None, None) => {}
                }
            }
            Shape::Text { x, y, text, size, bold, mono, anchor, fill } => {
                let (px, py) = pdf_xy(*x, *y, ox, oy, scale, dh);
                pdf_text(out, text, px, py, *size * scale, *bold, *mono, *anchor, *fill);
            }
        }
    }
}

// ---------------------------------------------------------------------
// PNG rasteriser
// ---------------------------------------------------------------------

const SS: usize = 2; // supersampling per axis

struct Canvas {
    w: usize,
    h: usize,
    px: Vec<[u8; 4]>,
}

impl Canvas {
    fn new(w: usize, h: usize) -> Canvas {
        Canvas { w, h, px: vec![[255, 255, 255, 255]; w * h] }
    }
    /// Non-zero winding fill of a polygon (device pixel coordinates).
    fn fill(&mut self, pts: &[(f32, f32)], col: Rgb) {
        if pts.len() < 3 {
            return;
        }
        let mut ymin = f32::INFINITY;
        let mut ymax = f32::NEG_INFINITY;
        for p in pts {
            ymin = ymin.min(p.1);
            ymax = ymax.max(p.1);
        }
        let y0 = ymin.max(0.0).floor() as i32;
        let y1 = (ymax.min(self.h as f32)).ceil() as i32;
        let mut xs: Vec<(f32, i32)> = Vec::new();
        for y in y0..y1 {
            let sy = y as f32 + 0.5;
            xs.clear();
            let n = pts.len();
            for i in 0..n {
                let (a, b) = (pts[i], pts[(i + 1) % n]);
                if (a.1 <= sy && b.1 > sy) || (b.1 <= sy && a.1 > sy) {
                    let t = (sy - a.1) / (b.1 - a.1);
                    let x = a.0 + t * (b.0 - a.0);
                    xs.push((x, if b.1 > a.1 { 1 } else { -1 }));
                }
            }
            if xs.is_empty() {
                continue;
            }
            xs.sort_by(|p, q| p.0.partial_cmp(&q.0).unwrap_or(std::cmp::Ordering::Equal));
            let mut wind = 0i32;
            let mut start = 0usize;
            let mut i = 0usize;
            while i < xs.len() {
                let prev = wind;
                wind += xs[i].1;
                if prev == 0 && wind != 0 {
                    start = i;
                } else if prev != 0 && wind == 0 && start < i {
                    let xa = (xs[start].0 - 0.5).ceil().max(0.0) as usize;
                    let xb = ((xs[i].0 - 0.5).floor() + 1.0).min(self.w as f32) as usize;
                    for x in xa..xb.min(self.w) {
                        self.px[y as usize * self.w + x] = [col.0, col.1, col.2, 255];
                    }
                }
                i += 1;
            }
        }
    }
}

fn rounded_rect_pts(x: f32, y: f32, w: f32, h: f32, r: f32) -> Vec<(f32, f32)> {
    let r = r.min(w / 2.0).min(h / 2.0).max(0.0);
    if r <= 0.01 {
        return vec![(x, y), (x + w, y), (x + w, y + h), (x, y + h)];
    }
    let mut pts = Vec::new();
    // corners: top-left, top-right, bottom-right, bottom-left (y down); clockwise
    let corners = [(x + w - r, y + r, -90.0f32), (x + w - r, y + h - r, 0.0), (x + r, y + h - r, 90.0), (x + r, y + r, 180.0)];
    for (cx, cy, a0) in corners {
        for k in 0..=4 {
            let a = (a0 + 90.0 * k as f32 / 4.0).to_radians();
            pts.push((cx + r * a.cos(), cy + r * a.sin()));
        }
    }
    pts
}

fn circle_pts(cx: f32, cy: f32, r: f32, steps: usize) -> Vec<(f32, f32)> {
    (0..steps)
        .map(|i| {
            let a = std::f32::consts::TAU * i as f32 / steps as f32;
            (cx + r * a.cos(), cy + r * a.sin())
        })
        .collect()
}

fn stroke_polyline(c: &mut Canvas, pts: &[(f32, f32)], closed: bool, width: f32, col: Rgb) {
    let hw = width / 2.0;
    let n = pts.len();
    if n == 0 {
        return;
    }
    if n == 1 {
        c.fill(&circle_pts(pts[0].0, pts[0].1, hw, 12), col);
        return;
    }
    let segs = if closed { n } else { n - 1 };
    for i in 0..segs {
        let a = pts[i];
        let b = pts[(i + 1) % n];
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let l = (dx * dx + dy * dy).sqrt();
        if l < 1e-4 {
            continue;
        }
        let (nx, ny) = (-dy / l * hw, dx / l * hw);
        c.fill(&[(a.0 + nx, a.1 + ny), (b.0 + nx, b.1 + ny), (b.0 - nx, b.1 - ny), (a.0 - nx, a.1 - ny)], col);
    }
    for p in pts {
        c.fill(&circle_pts(p.0, p.1, hw, 10), col);
    }
}

/// Rasterise a diagram to an RGBA PNG (`scale` = device pixels per logical unit).
pub fn to_png(d: &Diagram, scale: f32) -> Vec<u8> {
    let scale = scale.max(0.1);
    let out_w = (d.width * scale).round().max(1.0) as usize;
    let out_h = (d.height * scale).round().max(1.0) as usize;
    let ss = SS as f32;
    let s = scale * ss;
    let mut c = Canvas::new(out_w * SS, out_h * SS);
    let fonts = Fonts::load();
    for sh in &d.shapes {
        match sh {
            Shape::Rect { x, y, w, h, rx, fill, stroke } => {
                if let Some(f) = fill {
                    c.fill(&rounded_rect_pts(x * s, y * s, w * s, h * s, rx * s), *f);
                }
                if let Some((sc, sw)) = stroke {
                    let mut outer = rounded_rect_pts(x * s, y * s, w * s, h * s, rx * s);
                    let inw = (w - sw) * s;
                    let inh = (h - sw) * s;
                    if inw > 0.0 && inh > 0.0 {
                        let mut inner = rounded_rect_pts((x + sw / 2.0) * s, (y + sw / 2.0) * s, inw, inh, (rx - sw / 2.0).max(0.0) * s);
                        inner.reverse();
                        outer.extend(inner);
                    }
                    c.fill(&outer, *sc);
                }
            }
            Shape::Circle { cx, cy, r, fill, stroke } => {
                if let Some(f) = fill {
                    c.fill(&circle_pts(cx * s, cy * s, r * s, 64), *f);
                }
                if let Some((sc, sw)) = stroke {
                    let mut outer = circle_pts(cx * s, cy * s, (r + sw / 2.0) * s, 64);
                    let inner_r = (r - sw / 2.0) * s;
                    if inner_r > 0.0 {
                        let mut inner = circle_pts(cx * s, cy * s, inner_r, 64);
                        inner.reverse();
                        outer.extend(inner);
                    }
                    c.fill(&outer, *sc);
                }
            }
            Shape::Poly { pts, closed, fill, stroke } => {
                let sp: Vec<(f32, f32)> = pts.iter().map(|(x, y)| (x * s, y * s)).collect();
                if let Some(f) = fill {
                    c.fill(&sp, *f);
                }
                if let Some((sc, sw)) = stroke {
                    stroke_polyline(&mut c, &sp, *closed, sw * s, *sc);
                }
            }
            Shape::Text { x, y, text, size, bold, mono, anchor, fill } => {
                let fsize = size * s;
                let w = fonts.advance(text, fsize, *bold, *mono);
                let mut pen = match anchor {
                    Anchor::Start => x * s,
                    Anchor::Middle => x * s - w / 2.0,
                    Anchor::End => x * s - w,
                };
                let base = y * s;
                for ch in text.chars() {
                    let (curves, adv) = outlines(&fonts, ch, fsize, *bold, *mono);
                    let mut poly: Vec<(f32, f32)> = Vec::new();
                    let mut prev: Option<(f32, f32)> = None;
                    let mut polys: Vec<Vec<(f32, f32)>> = Vec::new();
                    let push_poly = |poly: &mut Vec<(f32, f32)>, polys: &mut Vec<Vec<(f32, f32)>>| {
                        if poly.len() >= 3 {
                            polys.push(std::mem::take(poly));
                        } else {
                            poly.clear();
                        }
                    };
                    for curve in &curves {
                        match *curve {
                            OutlineCurve::Line(a, b) => {
                                let a2 = (pen + a.x, base - a.y);
                                let b2 = (pen + b.x, base - b.y);
                                let cont = prev.map(|p| (p.0 - a2.0).abs() < 0.1 && (p.1 - a2.1).abs() < 0.1).unwrap_or(false);
                                if !cont {
                                    push_poly(&mut poly, &mut polys);
                                    poly.push(a2);
                                }
                                poly.push(b2);
                                prev = Some(b2);
                            }
                            OutlineCurve::Quad(a, c, b) => {
                                let a2 = (pen + a.x, base - a.y);
                                let c2 = (pen + c.x, base - c.y);
                                let b2 = (pen + b.x, base - b.y);
                                let cont = prev.map(|p| (p.0 - a2.0).abs() < 0.1 && (p.1 - a2.1).abs() < 0.1).unwrap_or(false);
                                if !cont {
                                    push_poly(&mut poly, &mut polys);
                                    poly.push(a2);
                                }
                                let approx = ((a2.0 - c2.0).abs() + (a2.1 - c2.1).abs() + (b2.0 - c2.0).abs() + (b2.1 - c2.1).abs()) / 2.0;
                                let steps = ((approx / 2.5).ceil() as usize).clamp(2, 10);
                                for k in 1..=steps {
                                    let t = k as f32 / steps as f32;
                                    let u = 1.0 - t;
                                    poly.push((u * u * a2.0 + 2.0 * u * t * c2.0 + t * t * b2.0, u * u * a2.1 + 2.0 * u * t * c2.1 + t * t * b2.1));
                                }
                                prev = Some(b2);
                            }
                            OutlineCurve::Cubic(a, c1, c2, b) => {
                                let a2 = (pen + a.x, base - a.y);
                                let p1 = (pen + c1.x, base - c1.y);
                                let p2 = (pen + c2.x, base - c2.y);
                                let b2 = (pen + b.x, base - b.y);
                                let cont = prev.map(|p| (p.0 - a2.0).abs() < 0.1 && (p.1 - a2.1).abs() < 0.1).unwrap_or(false);
                                if !cont {
                                    push_poly(&mut poly, &mut polys);
                                    poly.push(a2);
                                }
                                let steps = 8usize;
                                for k in 1..=steps {
                                    let t = k as f32 / steps as f32;
                                    let u = 1.0 - t;
                                    let x = u * u * u * a2.0 + 3.0 * u * u * t * p1.0 + 3.0 * u * t * t * p2.0 + t * t * t * b2.0;
                                    let y = u * u * u * a2.1 + 3.0 * u * u * t * p1.1 + 3.0 * u * t * t * p2.1 + t * t * t * b2.1;
                                    poly.push((x, y));
                                }
                                prev = Some(b2);
                            }
                        }
                    }
                    push_poly(&mut poly, &mut polys);
                    for p in &polys {
                        c.fill(p, *fill);
                    }
                    pen += adv;
                }
            }
        }
    }
    // downsample
    let mut rgba = Vec::with_capacity(out_w * out_h * 4);
    let n = (SS * SS) as u32;
    for y in 0..out_h {
        for x in 0..out_w {
            let mut acc = [0u32; 3];
            for dy in 0..SS {
                for dx in 0..SS {
                    let p = c.px[(y * SS + dy) * c.w + (x * SS + dx)];
                    acc[0] += p[0] as u32;
                    acc[1] += p[1] as u32;
                    acc[2] += p[2] as u32;
                }
            }
            rgba.push((acc[0] / n) as u8);
            rgba.push((acc[1] / n) as u8);
            rgba.push((acc[2] / n) as u8);
            rgba.push(255);
        }
    }
    let mut png: Vec<u8> = Vec::new();
    let enc = image::codecs::png::PngEncoder::new(&mut png);
    use image::ImageEncoder as _;
    enc.write_image(&rgba, out_w as u32, out_h as u32, image::ExtendedColorType::Rgba8).expect("PNG encode");
    png
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::primer_design::{CloningProcess, ProcessFragment, ProcessKind};

    pub(crate) fn gm_frag() -> CloningProcess {
        CloningProcess {
            kind: ProcessKind::GibsonAssembly,
            enzyme: String::new(),
            fragments: vec![
                ProcessFragment {
                    label: "pUC19 backbone".into(),
                    template: "pUC19".into(),
                    template_circular: true,
                    length: 2686,
                    amplicon_len: 2686,
                    forward: "pUC19_F".into(),
                    reverse: "pUC19_R".into(),
                    start_overlap: "GCTAGCTAGCTAGCTAGCTAGCTAGC".into(),
                    end_overlap: "CGTACGTACGTACGTACGTACGTACG".into(),
                    mutation: None,
                },
                ProcessFragment {
                    label: "GFP insert".into(),
                    template: "GFP".into(),
                    template_circular: false,
                    length: 720,
                    amplicon_len: 720,
                    forward: "GFP_F".into(),
                    reverse: "GFP_R".into(),
                    start_overlap: "CGTACGTACGTACGTACGTACGTACG".into(),
                    end_overlap: "GCTAGCTAGCTAGCTAGCTAGCTAGC".into(),
                    mutation: None,
                },
            ],
            product_name: "pUC19 + GFP".into(),
            product_len: 3406,
            circular: true,
        }
    }

    #[test]
    fn svg_shows_templates_primer_names_junctions_and_product() {
        let p = gm_frag();
        let svg = process_svg(&p);
        assert!(svg.starts_with("<?xml") && svg.contains("<svg xmlns=\"http://www.w3.org/2000/svg\""));
        assert!(svg.contains("viewBox=\"0 0 760 "));
        assert!(svg.contains("pUC19 backbone") && svg.contains("GFP insert"));
        // each primer on its own line of the template card
        assert!(svg.contains("F pUC19_F") && svg.contains("R pUC19_R") && svg.contains("F GFP_F") && svg.contains("R GFP_R"), "primer names on the card");
        assert!(svg.contains("2686 bp") && svg.contains("720 bp") && svg.contains("3406 bp"));
        assert!(svg.contains("Gibson assembly"));
        // numbered step badges with their labels
        assert!(svg.contains(">Amplicons<") && svg.contains(">Product<"));
        assert!(svg.contains(">PCR<"));
        assert!(svg.contains("<polygon") && svg.contains("<rect") && svg.contains("<circle") && svg.contains("<polyline"));
        // junction legend: the 25 bp arms are shown by length and start
        assert!(svg.contains("Junction pUC19 backbone → GFP insert"), "{}", svg);
        assert!(svg.contains("26 bp (CGTACGTA…)"), "{}", svg);
        assert!(svg.contains("Junction GFP insert → pUC19 backbone: 26 bp (GCTAGCTA…)"), "{}", svg);
        // titles are escaped
        let mut odd = p.clone();
        odd.product_name = "A & B <test>".into();
        let svg2 = process_svg(&odd);
        assert!(svg2.contains("A &amp; B &lt;test&gt;") && svg2.contains("<title>A &amp; B &lt;test&gt; — Gibson assembly</title>"));
    }

    #[test]
    fn golden_gate_and_mutagenesis_diagrams_mark_the_enzyme_overhangs_and_mutation() {
        let mut gg = gm_frag();
        gg.kind = ProcessKind::GoldenGateAssembly;
        gg.enzyme = "BsaI".into();
        gg.fragments[0].start_overlap = "AATG".into();
        gg.fragments[0].end_overlap = "GCTT".into();
        gg.fragments[1].start_overlap = "GCTT".into();
        gg.fragments[1].end_overlap = "AATG".into();
        let svg = process_svg(&gg);
        assert!(svg.contains("Golden Gate (BsaI)"));
        assert!(svg.contains(">AATG<") && svg.contains(">GCTT<"), "4-nt overhangs are written in the end caps");
        assert!(svg.contains("Junction pUC19 backbone → GFP insert: GCTT"));

        let mut mutp = CloningProcess {
            kind: ProcessKind::GibsonMutagenesis,
            enzyme: String::new(),
            fragments: vec![ProcessFragment {
                label: "pTest (whole plasmid)".into(),
                template: "pTest".into(),
                template_circular: true,
                length: 3000,
                amplicon_len: 3025,
                forward: "pTest_Mut_F".into(),
                reverse: "pTest_Mut_R".into(),
                start_overlap: "GCTAGCTAGCTAGCTAGCTAGCTAGC".into(),
                end_overlap: "GCTAGCTAGCTAGCTAGCTAGCTAGC".into(),
                mutation: Some(("A3V".into(), "GCT → GTT".into())),
            }],
            product_name: "pTest (A3V)".into(),
            product_len: 3000,
            circular: true,
        };
        let svg = process_svg(&mutp);
        assert!(svg.contains("Gibson mutagenesis") && svg.contains("Mutation A3V (GCT → GTT)"));
        assert!(svg.contains("3025 bp") && svg.contains("3000 bp · circular"));
        // linear products are drawn as bars
        mutp.circular = false;
        let svg_lin = process_svg(&mutp);
        assert!(svg_lin.contains("3000 bp · linear"));
    }

    #[test]
    fn png_is_a_real_image_with_drawn_pixels() {
        let p = gm_frag();
        let d = process_diagram(&p);
        let png = to_png(&d, 1.0);
        assert!(png.starts_with(&[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]), "PNG signature");
        let img = image::load_from_memory(&png).expect("decodes as an image");
        assert_eq!(img.width(), d.width as u32);
        assert_eq!(img.height(), d.height as u32);
        let rgba = img.to_rgba8();
        let non_white = rgba.pixels().filter(|px| px[0] < 250 || px[1] < 250 || px[2] < 250).count();
        assert!(non_white > 2000, "the diagram drew shapes and text: {} non-white pixels", non_white);
        // the junction magenta and the fragment blue are present
        assert!(rgba.pixels().any(|px| px[0] > 190 && px[1] < 90 && px[2] > 90));
        assert!(rgba.pixels().any(|px| px[2] > 200 && px[0] < 110));
    }

    #[test]
    fn pdf_operators_draw_vector_shapes_and_outlined_text() {
        let p = gm_frag();
        let d = process_diagram(&p);
        let mut ops: Vec<u8> = Vec::new();
        pdf_ops(&d, 50.0, 100.0, 0.6, &mut ops);
        let s = String::from_utf8_lossy(&ops).to_string();
        assert!(s.contains(" rg\n") && s.contains(" RG "), "fills and strokes");
        assert!(s.contains(" c\n"), "text is drawn as Bézier glyph outlines (works for CJK too)");
        assert!(s.matches(" c\n").count() > 300, "glyph curves: {}", s.matches(" c\n").count());
        assert!(s.matches("f Q").count() > 20, "each text run and shape is filled with non-zero winding: {}", s.matches("f Q").count());
        assert!(s.contains(" S Q") || s.contains("\nS Q"), "stroked lines and rings");
        // every operator line ends in a known PDF operator
        for line in s.lines() {
            let op = line.split_whitespace().last().unwrap_or("");
            assert!(matches!(op, "m" | "l" | "c" | "h" | "f" | "S" | "B" | "Q" | "q" | "rg" | "RG" | "w" | "j" | "J" | "re"), "unexpected op: {}", line);
        }
    }
}
