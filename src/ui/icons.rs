//! Vector icons authored as SVG files (`assets/icons/*.svg`) and painted with egui shapes.
//!
//! Only a small, well-defined subset of SVG is needed for interface icons: `<path>` (M, L,
//! H, V, C, S, Q, T, Z, absolute and relative), `<circle>`, `<rect>`, `<line>`, `<polyline>`
//! and `<polygon>`, with `fill`, `stroke`, `stroke-width`, `stroke-linecap` and
//! `stroke-linejoin` inherited from the enclosing `<svg>` / `<g>`. `currentColor` is
//! replaced by the RGB value passed to [`paint`], so one icon works in every theme.

use eframe::egui::{self, Color32, Painter, Pos2, Rect, Shape, Stroke, Vec2};
use quick_xml::events::Event;
use quick_xml::Reader;
use std::collections::HashMap;
use std::sync::OnceLock;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
#[repr(usize)]
pub enum Icon {
    /// Chromatogram peaks (Sanger trace view)
    Trace,
    /// Stacked sequence rows (alignment tool)
    Align,
    /// Open reading frames (ORF finder)
    Orf,
    /// Codon usage table
    Codon,
    // ---- toolbar ----
    New,
    Open,
    Save,
    Undo,
    Redo,
    Copy,
    Paste,
    // ---- appearance toggle ----
    ThemeSystem,
    ThemeLight,
    ThemeDark,
    // ---- history kinds ----
    HistFile,
    HistFeature,
    HistPrimer,
    HistEdit,
    HistTopology,
    HistInsert,
    HistPcr,
    HistGate,
    HistDetect,
    HistExport,
    /// Warning triangle (diagnostics / notices)
    Warning,
    /// Team web portal (globe)
    Portal,
    /// RNA secondary structure (stem-loop hairpin)
    Fold,
    /// 3D molecule viewer (ball-and-stick ring)
    Molecule,
    /// Self-upgrade (upward arrow into a tray)
    Upgrade,
    /// Contig assembly (overlapping reads)
    Assemble,
    /// Preferences (gear)
    Prefs,
}

impl Icon {
    /// Every icon, in the same order as `doc()`'s cache.
    pub const ALL: &'static [Icon] = &[
        Icon::Trace,
        Icon::Align,
        Icon::Orf,
        Icon::Codon,
        Icon::New,
        Icon::Open,
        Icon::Save,
        Icon::Undo,
        Icon::Redo,
        Icon::Copy,
        Icon::Paste,
        Icon::ThemeSystem,
        Icon::ThemeLight,
        Icon::ThemeDark,
        Icon::HistFile,
        Icon::HistFeature,
        Icon::HistPrimer,
        Icon::HistEdit,
        Icon::HistTopology,
        Icon::HistInsert,
        Icon::HistPcr,
        Icon::HistGate,
        Icon::HistDetect,
        Icon::HistExport,
        Icon::Warning,
        Icon::Portal,
        Icon::Fold,
        Icon::Molecule,
        Icon::Upgrade,
        Icon::Assemble,
        Icon::Prefs,
    ];

    pub fn svg(self) -> &'static str {
        match self {
            Icon::Trace => include_str!("../../assets/icons/trace.svg"),
            Icon::Align => include_str!("../../assets/icons/align.svg"),
            Icon::Orf => include_str!("../../assets/icons/orf.svg"),
            Icon::Codon => include_str!("../../assets/icons/codon.svg"),
            Icon::New => include_str!("../../assets/icons/new.svg"),
            Icon::Open => include_str!("../../assets/icons/open.svg"),
            Icon::Save => include_str!("../../assets/icons/save.svg"),
            Icon::Undo => include_str!("../../assets/icons/undo.svg"),
            Icon::Redo => include_str!("../../assets/icons/redo.svg"),
            Icon::Copy => include_str!("../../assets/icons/copy.svg"),
            Icon::Paste => include_str!("../../assets/icons/paste.svg"),
            Icon::ThemeSystem => include_str!("../../assets/icons/theme_system.svg"),
            Icon::ThemeLight => include_str!("../../assets/icons/theme_light.svg"),
            Icon::ThemeDark => include_str!("../../assets/icons/theme_dark.svg"),
            Icon::HistFile => include_str!("../../assets/icons/hist_file.svg"),
            Icon::HistFeature => include_str!("../../assets/icons/hist_feature.svg"),
            Icon::HistPrimer => include_str!("../../assets/icons/hist_primer.svg"),
            Icon::HistEdit => include_str!("../../assets/icons/hist_edit.svg"),
            Icon::HistTopology => include_str!("../../assets/icons/hist_topology.svg"),
            Icon::HistInsert => include_str!("../../assets/icons/hist_insert.svg"),
            Icon::HistPcr => include_str!("../../assets/icons/hist_pcr.svg"),
            Icon::HistGate => include_str!("../../assets/icons/hist_gate.svg"),
            Icon::HistDetect => include_str!("../../assets/icons/hist_detect.svg"),
            Icon::HistExport => include_str!("../../assets/icons/hist_export.svg"),
            Icon::Warning => include_str!("../../assets/icons/warning.svg"),
            Icon::Portal => include_str!("../../assets/icons/portal.svg"),
            Icon::Fold => include_str!("../../assets/icons/fold.svg"),
            Icon::Molecule => include_str!("../../assets/icons/molecule.svg"),
            Icon::Upgrade => include_str!("../../assets/icons/upgrade.svg"),
            Icon::Assemble => include_str!("../../assets/icons/assemble.svg"),
            Icon::Prefs => include_str!("../../assets/icons/prefs.svg"),
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Icon::Trace => "trace",
            Icon::Align => "align",
            Icon::Orf => "orf",
            Icon::Codon => "codon",
            Icon::New => "new",
            Icon::Open => "open",
            Icon::Save => "save",
            Icon::Undo => "undo",
            Icon::Redo => "redo",
            Icon::Copy => "copy",
            Icon::Paste => "paste",
            Icon::ThemeSystem => "theme_system",
            Icon::ThemeLight => "theme_light",
            Icon::ThemeDark => "theme_dark",
            Icon::HistFile => "hist_file",
            Icon::HistFeature => "hist_feature",
            Icon::HistPrimer => "hist_primer",
            Icon::HistEdit => "hist_edit",
            Icon::HistTopology => "hist_topology",
            Icon::HistInsert => "hist_insert",
            Icon::HistPcr => "hist_pcr",
            Icon::HistGate => "hist_gate",
            Icon::HistDetect => "hist_detect",
            Icon::HistExport => "hist_export",
            Icon::Warning => "warning",
            Icon::Portal => "portal",
            Icon::Fold => "fold",
            Icon::Molecule => "molecule",
            Icon::Upgrade => "upgrade",
            Icon::Assemble => "assemble",
            Icon::Prefs => "prefs",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Paint {
    None,
    Color,
}

impl Paint {
    fn parse(v: &str) -> Option<Paint> {
        let t = v.trim().to_ascii_lowercase();
        if t == "none" || t == "transparent" {
            Some(Paint::None)
        } else if t.starts_with("url(") {
            None
        } else {
            Some(Paint::Color)
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct Style {
    fill: Paint,
    stroke: Paint,
    stroke_width: f32,
}

impl Default for Style {
    fn default() -> Self {
        Style { fill: Paint::None, stroke: Paint::None, stroke_width: 1.0 }
    }
}

/// One drawable primitive, in SVG user units (viewBox coordinates).
#[derive(Clone, Debug, PartialEq)]
pub enum IconShape {
    /// Closed polygons to fill (each polygon may be concave; triangulated when painting).
    Fill(Vec<Vec<(f32, f32)>>),
    /// Open or closed polylines to stroke, with the stroke width in user units.
    Stroke(Vec<Vec<(f32, f32)>>, f32),
}

#[derive(Clone, Debug, Default)]
pub struct IconDoc {
    pub viewbox: (f32, f32),
    pub shapes: Vec<IconShape>,
}

fn attrs_of(e: &quick_xml::events::BytesStart) -> HashMap<String, String> {
    let mut m = HashMap::new();
    for a in e.attributes().flatten() {
        let k = String::from_utf8_lossy(a.key.as_ref()).to_string();
        let v = a.unescape_value().map(|c| c.into_owned()).unwrap_or_default();
        m.insert(k, v);
    }
    m
}

fn apply_style(base: Style, attrs: &HashMap<String, String>) -> Style {
    let mut st = base;
    if let Some(v) = attrs.get("fill") {
        if let Some(p) = Paint::parse(v) {
            st.fill = p;
        }
    }
    if let Some(v) = attrs.get("stroke") {
        if let Some(p) = Paint::parse(v) {
            st.stroke = p;
        }
    }
    if let Some(v) = attrs.get("stroke-width") {
        if let Ok(w) = v.trim().parse::<f32>() {
            st.stroke_width = w;
        }
    }
    st
}

fn num(attrs: &HashMap<String, String>, key: &str, default: f32) -> f32 {
    attrs.get(key).and_then(|v| v.trim().parse::<f32>().ok()).unwrap_or(default)
}

fn circle_points(cx: f32, cy: f32, r: f32, segs: usize) -> Vec<(f32, f32)> {
    (0..segs)
        .map(|i| {
            let a = std::f32::consts::TAU * i as f32 / segs as f32;
            (cx + r * a.cos(), cy + r * a.sin())
        })
        .collect()
}

fn parse_points(s: &str) -> Vec<(f32, f32)> {
    let nums: Vec<f32> = s
        .split(|c: char| c == ',' || c.is_whitespace())
        .filter(|t| !t.is_empty())
        .filter_map(|t| t.parse::<f32>().ok())
        .collect();
    nums.chunks_exact(2).map(|c| (c[0], c[1])).collect()
}

// ---------------------------------------------------------------------
// Path data
// ---------------------------------------------------------------------

struct PathLexer<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> PathLexer<'a> {
    fn new(s: &'a str) -> Self {
        PathLexer { bytes: s.as_bytes(), pos: 0 }
    }
    fn skip_sep(&mut self) {
        while self.pos < self.bytes.len() && (self.bytes[self.pos].is_ascii_whitespace() || self.bytes[self.pos] == b',') {
            self.pos += 1;
        }
    }
    fn peek_cmd(&mut self) -> Option<char> {
        self.skip_sep();
        let b = *self.bytes.get(self.pos)?;
        if b.is_ascii_alphabetic() {
            Some(b as char)
        } else {
            None
        }
    }
    fn take_cmd(&mut self) -> Option<char> {
        let c = self.peek_cmd()?;
        self.pos += 1;
        Some(c)
    }
    fn more_numbers(&mut self) -> bool {
        self.skip_sep();
        match self.bytes.get(self.pos) {
            Some(b) => b.is_ascii_digit() || *b == b'-' || *b == b'+' || *b == b'.',
            None => false,
        }
    }
    fn number(&mut self) -> Option<f32> {
        self.skip_sep();
        let start = self.pos;
        if matches!(self.bytes.get(self.pos), Some(b'+') | Some(b'-')) {
            self.pos += 1;
        }
        let mut seen_dot = false;
        while let Some(&b) = self.bytes.get(self.pos) {
            if b.is_ascii_digit() {
                self.pos += 1;
            } else if b == b'.' && !seen_dot {
                seen_dot = true;
                self.pos += 1;
            } else {
                break;
            }
        }
        // exponent
        if matches!(self.bytes.get(self.pos), Some(b'e') | Some(b'E')) {
            let save = self.pos;
            self.pos += 1;
            if matches!(self.bytes.get(self.pos), Some(b'+') | Some(b'-')) {
                self.pos += 1;
            }
            let d0 = self.pos;
            while matches!(self.bytes.get(self.pos), Some(b) if b.is_ascii_digit()) {
                self.pos += 1;
            }
            if self.pos == d0 {
                self.pos = save;
            }
        }
        if self.pos == start {
            return None;
        }
        std::str::from_utf8(&self.bytes[start..self.pos]).ok()?.parse::<f32>().ok()
    }
}

fn flatten_cubic(p0: (f32, f32), c1: (f32, f32), c2: (f32, f32), p3: (f32, f32)) -> Vec<(f32, f32)> {
    let mut pts = Vec::with_capacity(12);
    for i in 1..=10 {
        let t = i as f32 / 10.0;
        let u = 1.0 - t;
        let x = u * u * u * p0.0 + 3.0 * u * u * t * c1.0 + 3.0 * u * t * t * c2.0 + t * t * t * p3.0;
        let y = u * u * u * p0.1 + 3.0 * u * u * t * c1.1 + 3.0 * u * t * t * c2.1 + t * t * t * p3.1;
        pts.push((x, y));
    }
    pts
}

fn flatten_quad(p0: (f32, f32), c: (f32, f32), p2: (f32, f32)) -> Vec<(f32, f32)> {
    let mut pts = Vec::with_capacity(9);
    for i in 1..=8 {
        let t = i as f32 / 8.0;
        let u = 1.0 - t;
        let x = u * u * p0.0 + 2.0 * u * t * c.0 + t * t * p2.0;
        let y = u * u * p0.1 + 2.0 * u * t * c.1 + t * t * p2.1;
        pts.push((x, y));
    }
    pts
}

/// Parse an SVG path `d` attribute into subpaths `(points, closed)`.
pub fn parse_path_data(d: &str) -> Vec<(Vec<(f32, f32)>, bool)> {
    let mut lx = PathLexer::new(d);
    let mut subs: Vec<(Vec<(f32, f32)>, bool)> = Vec::new();
    let mut cur_sub: Vec<(f32, f32)> = Vec::new();
    let mut cur = (0.0f32, 0.0f32);
    let mut start = (0.0f32, 0.0f32);
    let mut prev_ctrl: Option<(f32, f32)> = None;
    let mut prev_cmd = ' ';
    let mut cmd: Option<char> = None;
    let flush = |subs: &mut Vec<(Vec<(f32, f32)>, bool)>, cur_sub: &mut Vec<(f32, f32)>, closed: bool| {
        if cur_sub.len() >= 2 || (closed && cur_sub.len() >= 2) {
            subs.push((std::mem::take(cur_sub), closed));
        } else {
            cur_sub.clear();
        }
    };
    loop {
        if let Some(c) = lx.take_cmd() {
            cmd = Some(c);
        } else if cmd.is_none() {
            break;
        } else if !lx.more_numbers() {
            break;
        }
        let Some(c) = cmd else { break };
        let rel = c.is_ascii_lowercase();
        let up = c.to_ascii_uppercase();
        match up {
            'M' => {
                flush(&mut subs, &mut cur_sub, false);
                let (Some(x), Some(y)) = (lx.number(), lx.number()) else { break };
                let p = if rel { (cur.0 + x, cur.1 + y) } else { (x, y) };
                cur = p;
                start = p;
                cur_sub.push(p);
                // subsequent pairs are implicit line-tos
                cmd = Some(if rel { 'l' } else { 'L' });
                prev_ctrl = None;
                prev_cmd = 'M';
                continue;
            }
            'L' => {
                let (Some(x), Some(y)) = (lx.number(), lx.number()) else { break };
                let p = if rel { (cur.0 + x, cur.1 + y) } else { (x, y) };
                if cur_sub.is_empty() {
                    cur_sub.push(cur);
                }
                cur = p;
                cur_sub.push(p);
                prev_ctrl = None;
            }
            'H' => {
                let Some(x) = lx.number() else { break };
                let nx = if rel { cur.0 + x } else { x };
                if cur_sub.is_empty() {
                    cur_sub.push(cur);
                }
                cur = (nx, cur.1);
                cur_sub.push(cur);
                prev_ctrl = None;
            }
            'V' => {
                let Some(y) = lx.number() else { break };
                let ny = if rel { cur.1 + y } else { y };
                if cur_sub.is_empty() {
                    cur_sub.push(cur);
                }
                cur = (cur.0, ny);
                cur_sub.push(cur);
                prev_ctrl = None;
            }
            'C' => {
                let (Some(x1), Some(y1), Some(x2), Some(y2), Some(x), Some(y)) = (lx.number(), lx.number(), lx.number(), lx.number(), lx.number(), lx.number()) else { break };
                let (c1, c2, p) = if rel {
                    ((cur.0 + x1, cur.1 + y1), (cur.0 + x2, cur.1 + y2), (cur.0 + x, cur.1 + y))
                } else {
                    ((x1, y1), (x2, y2), (x, y))
                };
                if cur_sub.is_empty() {
                    cur_sub.push(cur);
                }
                cur_sub.extend(flatten_cubic(cur, c1, c2, p));
                cur = p;
                prev_ctrl = Some(c2);
            }
            'S' => {
                let (Some(x2), Some(y2), Some(x), Some(y)) = (lx.number(), lx.number(), lx.number(), lx.number()) else { break };
                let (c2, p) = if rel { ((cur.0 + x2, cur.1 + y2), (cur.0 + x, cur.1 + y)) } else { ((x2, y2), (x, y)) };
                let c1 = if matches!(prev_cmd, 'C' | 'S') {
                    prev_ctrl.map(|c| (2.0 * cur.0 - c.0, 2.0 * cur.1 - c.1)).unwrap_or(cur)
                } else {
                    cur
                };
                if cur_sub.is_empty() {
                    cur_sub.push(cur);
                }
                cur_sub.extend(flatten_cubic(cur, c1, c2, p));
                cur = p;
                prev_ctrl = Some(c2);
            }
            'Q' => {
                let (Some(x1), Some(y1), Some(x), Some(y)) = (lx.number(), lx.number(), lx.number(), lx.number()) else { break };
                let (c1, p) = if rel { ((cur.0 + x1, cur.1 + y1), (cur.0 + x, cur.1 + y)) } else { ((x1, y1), (x, y)) };
                if cur_sub.is_empty() {
                    cur_sub.push(cur);
                }
                cur_sub.extend(flatten_quad(cur, c1, p));
                cur = p;
                prev_ctrl = Some(c1);
            }
            'T' => {
                let (Some(x), Some(y)) = (lx.number(), lx.number()) else { break };
                let p = if rel { (cur.0 + x, cur.1 + y) } else { (x, y) };
                let c1 = if matches!(prev_cmd, 'Q' | 'T') {
                    prev_ctrl.map(|c| (2.0 * cur.0 - c.0, 2.0 * cur.1 - c.1)).unwrap_or(cur)
                } else {
                    cur
                };
                if cur_sub.is_empty() {
                    cur_sub.push(cur);
                }
                cur_sub.extend(flatten_quad(cur, c1, p));
                cur = p;
                prev_ctrl = Some(c1);
            }
            'A' => {
                // Arcs are not needed for the interface icons: approximate by a straight segment.
                let (Some(_rx), Some(_ry), Some(_rot), Some(_la), Some(_sw), Some(x), Some(y)) =
                    (lx.number(), lx.number(), lx.number(), lx.number(), lx.number(), lx.number(), lx.number())
                else {
                    break;
                };
                let p = if rel { (cur.0 + x, cur.1 + y) } else { (x, y) };
                if cur_sub.is_empty() {
                    cur_sub.push(cur);
                }
                cur = p;
                cur_sub.push(p);
                prev_ctrl = None;
            }
            'Z' => {
                flush(&mut subs, &mut cur_sub, true);
                cur = start;
                cmd = None;
                prev_ctrl = None;
                prev_cmd = 'Z';
                continue;
            }
            _ => break,
        }
        prev_cmd = up;
    }
    flush(&mut subs, &mut cur_sub, false);
    subs
}

/// Parse an SVG document into paint primitives.
pub fn parse_svg(src: &str) -> IconDoc {
    let mut reader = Reader::from_str(src);
    let mut doc = IconDoc { viewbox: (24.0, 24.0), shapes: Vec::new() };
    let mut stack: Vec<Style> = vec![Style::default()];
    let mut depth: Vec<bool> = Vec::new(); // true = container (pushed a style)
    let mut buf = Vec::new();
    loop {
        buf.clear();
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e)) => {
                let tag = String::from_utf8_lossy(e.name().as_ref()).to_ascii_lowercase();
                let attrs = attrs_of(&e);
                let parent = *stack.last().unwrap_or(&Style::default());
                let st = apply_style(parent, &attrs);
                if tag == "svg" {
                    let vb = attrs.get("viewbox").or_else(|| attrs.get("viewBox"));
                    if let Some(vb) = vb {
                        let parts: Vec<f32> = vb.split(|c: char| c == ',' || c.is_whitespace()).filter_map(|t| t.parse::<f32>().ok()).collect();
                        if parts.len() == 4 && parts[2] > 0.0 && parts[3] > 0.0 {
                            doc.viewbox = (parts[2], parts[3]);
                        }
                    } else if let Some(w) = attrs.get("width").and_then(|v| v.trim_end_matches("px").parse::<f32>().ok()) {
                        let h = attrs.get("height").and_then(|v| v.trim_end_matches("px").parse::<f32>().ok()).unwrap_or(w);
                        doc.viewbox = (w, h);
                    }
                }
                emit_element(&tag, &attrs, st, &mut doc);
                stack.push(st);
                depth.push(true);
            }
            Ok(Event::Empty(e)) => {
                let tag = String::from_utf8_lossy(e.name().as_ref()).to_ascii_lowercase();
                let attrs = attrs_of(&e);
                let parent = *stack.last().unwrap_or(&Style::default());
                let st = apply_style(parent, &attrs);
                emit_element(&tag, &attrs, st, &mut doc);
            }
            Ok(Event::End(_)) => {
                if depth.pop().unwrap_or(false) {
                    stack.pop();
                }
            }
            Ok(Event::Eof) => break,
            Err(_) => break,
            _ => {}
        }
    }
    doc
}

fn emit_element(tag: &str, attrs: &HashMap<String, String>, st: Style, doc: &mut IconDoc) {
    let subs: Vec<Vec<(f32, f32)>> = match tag {
        "path" => {
            let d = attrs.get("d").cloned().unwrap_or_default();
            let parsed = parse_path_data(&d);
            // Filled shapes close every subpath; stroked shapes keep their own open/closed state.
            if st.fill != Paint::None && st.stroke == Paint::None {
                parsed.into_iter().filter(|(p, _)| p.len() >= 3).map(|(p, _)| p).collect()
            } else if st.stroke != Paint::None {
                parsed.into_iter().filter(|(p, _)| p.len() >= 2).map(|(p, closed)| if closed { close_loop(p) } else { p }).collect()
            } else {
                Vec::new()
            }
        }
        "circle" => {
            let cx = num(attrs, "cx", 0.0);
            let cy = num(attrs, "cy", 0.0);
            let r = num(attrs, "r", 0.0);
            if r > 0.0 { vec![circle_points(cx, cy, r, 20)] } else { Vec::new() }
        }
        "rect" => {
            let x = num(attrs, "x", 0.0);
            let y = num(attrs, "y", 0.0);
            let w = num(attrs, "width", 0.0);
            let h = num(attrs, "height", 0.0);
            if w > 0.0 && h > 0.0 { vec![vec![(x, y), (x + w, y), (x + w, y + h), (x, y + h)]] } else { Vec::new() }
        }
        "line" => {
            let l = vec![(num(attrs, "x1", 0.0), num(attrs, "y1", 0.0)), (num(attrs, "x2", 0.0), num(attrs, "y2", 0.0))];
            vec![l]
        }
        "polyline" | "polygon" => {
            let pts = parse_points(attrs.get("points").map(|s| s.as_str()).unwrap_or(""));
            if pts.len() >= 2 { vec![pts] } else { Vec::new() }
        }
        _ => Vec::new(),
    };
    if subs.is_empty() {
        return;
    }
    // Filled geometry: when both fill and stroke are set, fill first and then stroke the outline.
    let is_closed_shape = matches!(tag, "circle" | "rect" | "polygon");
    if st.fill != Paint::None && (st.stroke == Paint::None || is_closed_shape) {
        let polys: Vec<Vec<(f32, f32)>> = subs.iter().filter(|p| p.len() >= 3).cloned().collect();
        if !polys.is_empty() {
            doc.shapes.push(IconShape::Fill(polys.clone()));
        }
        if st.stroke != Paint::None {
            let outlines: Vec<Vec<(f32, f32)>> = polys.into_iter().map(close_loop).collect();
            doc.shapes.push(IconShape::Stroke(outlines, st.stroke_width));
        }
    } else if st.stroke != Paint::None {
        doc.shapes.push(IconShape::Stroke(subs, st.stroke_width));
    } else if st.fill != Paint::None {
        let polys: Vec<Vec<(f32, f32)>> = subs.into_iter().filter(|p| p.len() >= 3).collect();
        if !polys.is_empty() {
            doc.shapes.push(IconShape::Fill(polys));
        }
    }
}

fn close_loop(mut p: Vec<(f32, f32)>) -> Vec<(f32, f32)> {
    if let (Some(&a), Some(&b)) = (p.first(), p.last()) {
        if (a.0 - b.0).abs() > 1e-4 || (a.1 - b.1).abs() > 1e-4 {
            p.push(a);
        }
    }
    p
}

// ---------------------------------------------------------------------
// Triangulation (ear clipping) for filled convex/concave polygons
// ---------------------------------------------------------------------

fn cross2(a: (f32, f32), b: (f32, f32), c: (f32, f32)) -> f32 {
    (b.0 - a.0) * (c.1 - a.1) - (b.1 - a.1) * (c.0 - a.0)
}

/// Ear-clip a simple polygon into triangles (indices into `poly`).
///
/// Duplicate and collinear vertices (which cubic curves produce in abundance) are dropped
/// first, so curves flatten into clean outlines. Should the remainder still be degenerate,
/// the leftover hull is fanned instead of giving up.
pub fn triangulate(poly: &[(f32, f32)]) -> Vec<[usize; 3]> {
    if poly.len() < 3 {
        return Vec::new();
    }
    // 1. drop consecutive duplicates (and a closing duplicate), remembering original indices
    let mut pts: Vec<(f32, f32)> = Vec::with_capacity(poly.len());
    let mut orig: Vec<usize> = Vec::with_capacity(poly.len());
    for (i, &p) in poly.iter().enumerate() {
        if let Some(&last) = pts.last() {
            if (last.0 - p.0).abs() < 1e-5 && (last.1 - p.1).abs() < 1e-5 {
                continue;
            }
        }
        pts.push(p);
        orig.push(i);
    }
    while pts.len() > 3 {
        let (f, l) = (pts[0], pts[pts.len() - 1]);
        if (f.0 - l.0).abs() < 1e-5 && (f.1 - l.1).abs() < 1e-5 {
            pts.pop();
            orig.pop();
        } else {
            break;
        }
    }
    // 2. drop collinear vertices
    let mut changed = true;
    while changed && pts.len() > 3 {
        changed = false;
        let m = pts.len();
        for i in 0..m {
            let a = pts[(i + m - 1) % m];
            let b = pts[i];
            let c = pts[(i + 1) % m];
            if cross2(a, b, c).abs() < 1e-4 * (1.0 + (b.0 - a.0).abs() + (b.1 - a.1).abs()) {
                pts.remove(i);
                orig.remove(i);
                changed = true;
                break;
            }
        }
    }
    let m = pts.len();
    if m < 3 {
        return Vec::new();
    }
    // 3. ear clipping, working counter-clockwise
    let mut idx: Vec<usize> = (0..m).collect();
    let area: f32 = (0..m).map(|i| pts[i].0 * pts[(i + 1) % m].1 - pts[(i + 1) % m].0 * pts[i].1).sum();
    if area < 0.0 {
        idx.reverse();
    }
    let mut tris: Vec<[usize; 3]> = Vec::with_capacity(m.saturating_sub(2));
    let mut guard = 0usize;
    let limit = m * m + 8;
    while idx.len() > 3 && guard < limit {
        guard += 1;
        let len = idx.len();
        let mut clipped = false;
        for k in 0..len {
            let i0 = idx[(k + len - 1) % len];
            let i1 = idx[k];
            let i2 = idx[(k + 1) % len];
            let (a, b, c) = (pts[i0], pts[i1], pts[i2]);
            if cross2(a, b, c) <= 1e-6 {
                continue;
            }
            let mut blocked = false;
            for &j in idx.iter() {
                if j == i0 || j == i1 || j == i2 {
                    continue;
                }
                let p = pts[j];
                if cross2(a, b, p) > 1e-6 && cross2(b, c, p) > 1e-6 && cross2(c, a, p) > 1e-6 {
                    blocked = true;
                    break;
                }
            }
            if blocked {
                continue;
            }
            tris.push([orig[i0], orig[i1], orig[i2]]);
            idx.remove(k);
            clipped = true;
            break;
        }
        if !clipped {
            break;
        }
    }
    if idx.len() == 3 {
        let (a, b, c) = (pts[idx[0]], pts[idx[1]], pts[idx[2]]);
        if cross2(a, b, c).abs() > 1e-9 {
            tris.push([orig[idx[0]], orig[idx[1]], orig[idx[2]]]);
        }
    } else if idx.len() > 3 {
        // degenerate remainder: fan around its first vertex so the shape still fills
        for k in 1..idx.len() - 1 {
            tris.push([orig[idx[0]], orig[idx[k]], orig[idx[k + 1]]]);
        }
    }
    tris
}

// ---------------------------------------------------------------------
// Painting
// ---------------------------------------------------------------------

/// Parsed icon documents, indexed by `Icon as usize` (the order of `Icon::ALL`).
static DOCS: OnceLock<Vec<IconDoc>> = OnceLock::new();

pub fn doc(icon: Icon) -> &'static IconDoc {
    let all = DOCS.get_or_init(|| Icon::ALL.iter().map(|ic| parse_svg(ic.svg())).collect());
    &all[icon as usize]
}

/// Paint `icon` centred inside `rect`, using the largest square that fits.
pub fn paint(painter: &Painter, rect: Rect, icon: Icon, color: Color32) {
    let d = doc(icon);
    let (vw, vh) = (d.viewbox.0.max(1.0), d.viewbox.1.max(1.0));
    let scale = (rect.width() / vw).min(rect.height() / vh);
    let ox = rect.center().x - vw * scale * 0.5;
    let oy = rect.center().y - vh * scale * 0.5;
    let map = |p: (f32, f32)| Pos2::new(ox + p.0 * scale, oy + p.1 * scale);
    for sh in &d.shapes {
        match sh {
            IconShape::Stroke(subs, width) => {
                let sw = (width * scale).max(0.85);
                for sub in subs {
                    if sub.len() < 2 {
                        continue;
                    }
                    let pts: Vec<Pos2> = sub.iter().map(|&p| map(p)).collect();
                    painter.add(Shape::line(pts, Stroke::new(sw, color)));
                }
            }
            IconShape::Fill(subs) => {
                let mut mesh = egui::Mesh::default();
                for sub in subs {
                    for tri in triangulate(sub) {
                        let base = mesh.vertices.len() as u32;
                        for &vi in tri.iter() {
                            let p = map(sub[vi]);
                            mesh.colored_vertex(p, color);
                        }
                        mesh.add_triangle(base, base + 1, base + 2);
                    }
                }
                if !mesh.indices.is_empty() {
                    painter.add(Shape::mesh(mesh));
                }
            }
        }
    }
}

/// Allocate a `size` x `size` square and paint `icon` inside it.
pub fn icon(ui: &mut egui::Ui, icon: Icon, size: f32, color: Color32) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(size), egui::Sense::hover());
    paint(ui.painter(), rect, icon, color);
    resp
}

/// Preview grid of every bundled SVG icon (used by the Icon Gallery dialog).
pub fn sheet(ui: &mut egui::Ui) {
    let cols = 5;
    egui::Grid::new("icon_sheet_grid").num_columns(cols).spacing([10.0, 10.0]).show(ui, |ui| {
        for (i, ic) in Icon::ALL.iter().enumerate() {
            let (rect, resp) = ui.allocate_exact_size(Vec2::new(112.0, 76.0), egui::Sense::hover());
            let p = ui.painter();
            p.rect_filled(rect, 9.0, super::theme::BG_SOFT());
            p.rect_stroke(rect, 9.0, Stroke::new(1.0, super::theme::BORDER_SOFT()), egui::StrokeKind::Inside);
            let col = if resp.hovered() { super::theme::ACCENT() } else { super::theme::TEXT() };
            paint(p, Rect::from_center_size(Pos2::new(rect.center().x, rect.top() + 28.0), Vec2::splat(28.0)), *ic, col);
            p.text(
                Pos2::new(rect.center().x, rect.bottom() - 14.0),
                egui::Align2::CENTER_CENTER,
                ic.name(),
                egui::FontId::monospace(10.0),
                super::theme::TEXT_MUTED(),
            );
            resp.on_hover_text(format!("assets/icons/{}.svg", ic.name()));
            if (i + 1) % cols == 0 {
                ui.end_row();
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundled_icons_parse_to_geometry() {
        // the cache index of every icon must match its position in Icon::ALL
        for (i, &ic) in Icon::ALL.iter().enumerate() {
            assert_eq!(ic as usize, i, "{:?} out of order in Icon::ALL", ic);
        }
        let mut names: Vec<&str> = Vec::new();
        for &ic in Icon::ALL {
            let d = doc(ic);
            assert_eq!(d.viewbox, (24.0, 24.0), "{:?}", ic);
            assert!(!d.shapes.is_empty(), "{:?} has shapes", ic);
            let strokes = d.shapes.iter().filter(|s| matches!(s, IconShape::Stroke(..))).count();
            let fills = d.shapes.iter().filter(|s| matches!(s, IconShape::Fill(..))).count();
            assert!(strokes + fills >= 1, "{:?} draws something", ic);
            assert!(ic.svg().starts_with("<svg"), "{:?} svg header", ic);
            assert!(ic.svg().contains("currentColor"), "{:?} uses currentColor so it follows the theme", ic);
            names.push(ic.name());
            // Every point stays inside a slightly padded viewBox.
            for sh in &d.shapes {
                let subs = match sh {
                    IconShape::Stroke(s, _) => s,
                    IconShape::Fill(s) => s,
                };
                for sub in subs {
                    for &(x, y) in sub {
                        assert!(x >= -1.0 && x <= 25.0 && y >= -1.0 && y <= 25.0, "{:?} point {x},{y}", ic);
                    }
                }
            }
        }
        names.sort();
        let count = names.len();
        names.dedup();
        assert_eq!(names.len(), count, "icon names must be unique");
        assert!(count >= 20, "expected the full icon set, found {count}");
    }

    #[test]
    fn filled_icons_triangulate() {
        // the half-disc (system theme), crescent (dark theme) and dot (warning) use fills
        for ic in [Icon::ThemeSystem, Icon::ThemeDark, Icon::Warning] {
            let d = doc(ic);
            let fills: Vec<&Vec<Vec<(f32, f32)>>> = d
                .shapes
                .iter()
                .filter_map(|s| match s {
                    IconShape::Fill(p) => Some(p),
                    _ => None,
                })
                .collect();
            assert!(!fills.is_empty(), "{:?} should have a filled shape", ic);
            for poly in fills {
                for sub in poly {
                    let tris = triangulate(sub);
                    assert!(!tris.is_empty(), "{:?} fill did not triangulate", ic);
                    for t in &tris {
                        assert!(t[0] < sub.len() && t[1] < sub.len() && t[2] < sub.len(), "{:?} triangle index out of range", ic);
                    }
                }
            }
        }
    }

    #[test]
    fn path_data_handles_relative_curves_and_fill_triangulation() {
        let subs = parse_path_data("M2 2 h10 v10 h-10 z");
        assert_eq!(subs.len(), 1);
        assert!(subs[0].1, "closed with z");
        let tris = triangulate(&subs[0].0);
        assert_eq!(tris.len(), 2, "a quadrilateral splits into two triangles");

        // Concave "L" shape: 6 vertices -> 4 triangles.
        let l = vec![(0.0, 0.0), (4.0, 0.0), (4.0, 1.0), (1.0, 1.0), (1.0, 4.0), (0.0, 4.0)];
        assert_eq!(triangulate(&l).len(), 4);

        let doc = parse_svg(r##"<svg viewBox="0 0 10 10"><g fill="currentColor"><circle cx="5" cy="5" r="2"/><path d="M1 1 L3 1 L2 3 Z" stroke="none"/></g></svg>"##);
        assert_eq!(doc.viewbox, (10.0, 10.0));
        assert_eq!(doc.shapes.len(), 2);
        assert!(matches!(doc.shapes[0], IconShape::Fill(_)));
    }
}
