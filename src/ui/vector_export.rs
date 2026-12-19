//! Vector export (SVG and PDF) of the map picture.
//!
//! The off-screen map pass produces ordinary egui shapes before tessellation
//! (`FullOutput::shapes`). This module walks those shapes — rectangles, circles, paths, Bézier
//! curves, triangle meshes and text — and writes them as real vector graphics: SVG paths and a
//! small self-contained PDF 1.4 file with drawn glyph outlines (TrueType outlines taken from the
//! same font files the interface uses, via `ab_glyph`). Nothing is rasterised, so the files stay
//! sharp at any size.

use super::theme;
use ab_glyph::{Font as _, FontRef, OutlineCurve, ScaleFont as _};
use eframe::egui::{self, Color32, FontFamily, Pos2, Rect};
use std::collections::HashMap;
use std::fmt::Write as _;

// ---------------------------------------------------------------------
// Vector primitives
// ---------------------------------------------------------------------

#[derive(Clone, Debug)]
enum Seg {
    L(Pos2),
    Q(Pos2, Pos2),
    C(Pos2, Pos2, Pos2),
}

#[derive(Clone, Debug)]
struct Sub {
    start: Pos2,
    segs: Vec<Seg>,
    closed: bool,
}

/// One drawable vector object in canvas coordinates (points, y down).
#[derive(Clone, Debug)]
struct Item {
    clip: Option<Rect>,
    subs: Vec<Sub>,
    fill: Option<Color32>,
    stroke: Option<(f32, Color32)>,
}

fn straight(c: Color32) -> (u8, u8, u8, u8) {
    // Color32 is premultiplied (in linear space); the vector formats store straight sRGB
    // colour + opacity, so undo the premultiplication the same way egui does.
    if c.a() == 0 {
        return (0, 0, 0, 0);
    }
    let [r, g, b, a] = c.to_srgba_unmultiplied();
    (r, g, b, a)
}

fn out_color(c: Color32, gray: bool) -> Color32 {
    let (r, g, b, a) = straight(c);
    if a == 0 {
        return Color32::TRANSPARENT;
    }
    if gray {
        let y = super::map_export::luma(r, g, b);
        Color32::from_rgba_unmultiplied(y, y, y, a)
    } else {
        Color32::from_rgba_unmultiplied(r, g, b, a)
    }
}

// ---------------------------------------------------------------------
// Font outlines
// ---------------------------------------------------------------------

struct FontBook {
    defs: egui::FontDefinitions,
    cache: HashMap<usize, Vec<Option<(usize, f32)>>>, // family hash impossible → keyed by index below
}

/// Candidate font names for one family, in fallback order.
fn family_names(defs: &egui::FontDefinitions, family: &FontFamily) -> Vec<String> {
    let mut names = defs.families.get(family).cloned().unwrap_or_default();
    if names.is_empty() {
        // Unknown family: try proportional, then every font.
        names = defs.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    }
    for k in defs.font_data.keys() {
        if !names.contains(k) {
            names.push(k.clone());
        }
    }
    names
}

/// Return the outline of `ch` from the first font of `names` that has the glyph, scaled at
/// `scale_px` pixels (ab_glyph pixel units, y up relative to the baseline origin).
fn glyph_outline(defs: &egui::FontDefinitions, names: &[String], ch: char, scale_px: f32) -> Option<Vec<OutlineCurve>> {
    for name in names {
        let Some(fd) = defs.font_data.get(name) else { continue };
        let Ok(font) = FontRef::try_from_slice_and_index(fd.font.as_ref(), fd.index) else { continue };
        let id = font.glyph_id(ch);
        if id.0 == 0 {
            continue;
        }
        if let Some(outline) = font.outline(id) {
            if outline.curves.is_empty() {
                return Some(Vec::new());
            }
            let sf = font.as_scaled(scale_px).scale_factor();
            let sc = |p: ab_glyph::Point| ((p.x * sf.horizontal), (p.y * sf.vertical));
            let curves = outline
                .curves
                .iter()
                .map(|c| match *c {
                    OutlineCurve::Line(a, b) => OutlineCurve::Line(ab_glyph::point(sc(a).0, sc(a).1), ab_glyph::point(sc(b).0, sc(b).1)),
                    OutlineCurve::Quad(a, b, c) => {
                        let (a, b, c) = (sc(a), sc(b), sc(c));
                        OutlineCurve::Quad(ab_glyph::point(a.0, a.1), ab_glyph::point(b.0, b.1), ab_glyph::point(c.0, c.1))
                    }
                    OutlineCurve::Cubic(a, b, c, d) => {
                        let (a, b, c, d) = (sc(a), sc(b), sc(c), sc(d));
                        OutlineCurve::Cubic(ab_glyph::point(a.0, a.1), ab_glyph::point(b.0, b.1), ab_glyph::point(c.0, c.1), ab_glyph::point(d.0, d.1))
                    }
                })
                .collect();
            return Some(curves);
        }
    }
    None
}

fn outline_to_subs(curves: &[OutlineCurve], origin: Pos2, angle: f32, inv_ppp: f32) -> Vec<Sub> {
    let rot = |dx: f32, dy: f32| -> (f32, f32) {
        if angle == 0.0 {
            (dx, dy)
        } else {
            let (s, c) = angle.sin_cos();
            (dx * c - dy * s, dx * s + dy * c)
        }
    };
    let tp = |x: f32, y: f32| -> Pos2 {
        // ab_glyph outlines are y-up; the canvas is y-down.
        let (dx, dy) = rot(x * inv_ppp, -y * inv_ppp);
        Pos2::new(origin.x + dx, origin.y + dy)
    };
    let mut subs: Vec<Sub> = Vec::new();
    let mut prev_end: Option<Pos2> = None;
    for curve in curves {
        let (a, seg, end) = match *curve {
            OutlineCurve::Line(a, b) => {
                let (a, b) = (tp(a.x, a.y), tp(b.x, b.y));
                (a, Seg::L(b), b)
            }
            OutlineCurve::Quad(a, c, b) => {
                let (a, c, b) = (tp(a.x, a.y), tp(c.x, c.y), tp(b.x, b.y));
                (a, Seg::Q(c, b), b)
            }
            OutlineCurve::Cubic(a, c1, c2, d) => {
                let (a, c1, c2, d) = (tp(a.x, a.y), tp(c1.x, c1.y), tp(c2.x, c2.y), tp(d.x, d.y));
                (a, Seg::C(c1, c2, d), d)
            }
        };
        let continues = prev_end.map(|p| (p - a).length() < 0.05).unwrap_or(false) && subs.last().map(|s| !s.closed).unwrap_or(false);
        if continues {
            if let Some(sub) = subs.last_mut() {
                sub.segs.push(seg);
            }
        } else {
            subs.push(Sub { start: a, segs: vec![seg], closed: false });
        }
        prev_end = Some(end);
    }
    for sub in subs.iter_mut() {
        if let Some(last) = sub.segs.last() {
            let end = match *last {
                Seg::L(p) | Seg::Q(_, p) | Seg::C(_, _, p) => p,
            };
            if (end - sub.start).length() < 0.05 {
                sub.closed = true;
            } else {
                sub.closed = true; // TrueType contours are implicitly closed
            }
        }
    }
    subs.retain(|s| !s.segs.is_empty());
    subs
}

// ---------------------------------------------------------------------
// Shape walking
// ---------------------------------------------------------------------

struct Walker<'a> {
    defs: &'a egui::FontDefinitions,
    gray: bool,
    ppp: f32,
    items: Vec<Item>,
}

fn resolve(color: Color32, fallback: Color32) -> Color32 {
    if color == Color32::PLACEHOLDER {
        fallback
    } else {
        color
    }
}

fn stroke_of(s: &egui::Stroke) -> Option<(f32, Color32)> {
    if s.width > 0.0 && s.color.a() > 0 {
        Some((s.width, s.color))
    } else {
        None
    }
}

fn path_stroke_of(s: &egui::epaint::PathStroke) -> Option<(f32, Color32)> {
    if s.width <= 0.0 {
        return None;
    }
    match &s.color {
        egui::epaint::ColorMode::Solid(c) if c.a() > 0 => Some((s.width, *c)),
        _ => None,
    }
}

impl<'a> Walker<'a> {
    fn push(&mut self, clip: Option<Rect>, subs: Vec<Sub>, fill: Option<Color32>, stroke: Option<(f32, Color32)>) {
        if subs.is_empty() {
            return;
        }
        let fill = fill.map(|c| out_color(c, self.gray)).filter(|c| c.a() > 0);
        let stroke = stroke.map(|(w, c)| (w, out_color(c, self.gray))).filter(|(_, c)| c.a() > 0);
        if fill.is_none() && stroke.is_none() {
            return;
        }
        self.items.push(Item { clip, subs, fill, stroke });
    }

    fn walk(&mut self, shape: &egui::Shape, clip: Option<Rect>) {
        match shape {
            egui::Shape::Noop | egui::Shape::Callback(_) => {}
            egui::Shape::Vec(v) => {
                for s in v {
                    self.walk(s, clip);
                }
            }
            egui::Shape::Circle(c) => {
                let subs = vec![circle_sub(c.center, c.radius, 0.0)];
                self.push(clip, subs, Some(c.fill), stroke_of(&c.stroke));
            }
            egui::Shape::Ellipse(e) => {
                // Ellipse → path of 4 cubic Béziers
                let (rx, ry) = (e.radius.x, e.radius.y);
                let k = 0.5522847498;
                let p = |x: f32, y: f32| Pos2::new(e.center.x + x * rx, e.center.y + y * ry);
                let sub = Sub {
                    start: p(1.0, 0.0),
                    segs: vec![
                        Seg::C(p(1.0, k), p(k, 1.0), p(0.0, 1.0)),
                        Seg::C(p(-k, 1.0), p(-1.0, k), p(-1.0, 0.0)),
                        Seg::C(p(-1.0, -k), p(-k, -1.0), p(0.0, -1.0)),
                        Seg::C(p(k, -1.0), p(1.0, -k), p(1.0, 0.0)),
                    ],
                    closed: true,
                };
                self.push(clip, vec![sub], Some(e.fill), stroke_of(&e.stroke));
            }
            egui::Shape::LineSegment { points, stroke } => {
                let sub = Sub { start: points[0], segs: vec![Seg::L(points[1])], closed: false };
                self.push(clip, vec![sub], None, stroke_of(stroke));
            }
            egui::Shape::Path(p) => {
                if p.points.len() < 2 {
                    return;
                }
                let sub = Sub { start: p.points[0], segs: p.points[1..].iter().map(|&q| Seg::L(q)).collect(), closed: p.closed };
                let fill = if p.closed { Some(p.fill) } else { None };
                self.push(clip, vec![sub], fill, path_stroke_of(&p.stroke));
            }
            egui::Shape::Rect(r) => {
                let mut rect = r.rect;
                let stroke = stroke_of(&r.stroke);
                // Centre the stroke on the drawn outline for inside/outside kinds.
                if let Some((w, _)) = stroke {
                    match r.stroke_kind {
                        egui::StrokeKind::Inside => rect = rect.shrink(w * 0.5),
                        egui::StrokeKind::Outside => rect = rect.expand(w * 0.5),
                        egui::StrokeKind::Middle => {}
                    }
                }
                if rect.width() <= 0.0 || rect.height() <= 0.0 {
                    return;
                }
                let cr = r.corner_radius;
                if cr.nw == 0 && cr.ne == 0 && cr.sw == 0 && cr.se == 0 {
                    let pts = [rect.left_top(), rect.right_top(), rect.right_bottom(), rect.left_bottom()];
                    let sub = Sub { start: pts[0], segs: pts[1..].iter().map(|&q| Seg::L(q)).collect(), closed: true };
                    self.push(clip, vec![sub], Some(r.fill), stroke);
                } else {
                    let sub = rounded_rect_sub(rect, [cr.nw as f32, cr.ne as f32, cr.se as f32, cr.sw as f32]);
                    self.push(clip, vec![sub], Some(r.fill), stroke);
                }
            }
            egui::Shape::Text(ts) => self.walk_text(ts, clip),
            egui::Shape::Mesh(mesh) => self.walk_mesh(mesh, clip),
            egui::Shape::QuadraticBezier(q) => {
                let [a, c, b] = q.points;
                let sub = Sub { start: a, segs: vec![Seg::Q(c, b)], closed: q.closed };
                let fill = if q.closed { Some(q.fill) } else { None };
                self.push(clip, vec![sub], fill, path_stroke_of(&q.stroke));
            }
            egui::Shape::CubicBezier(cb) => {
                let [a, c1, c2, d] = cb.points;
                let sub = Sub { start: a, segs: vec![Seg::C(c1, c2, d)], closed: cb.closed };
                let fill = if cb.closed { Some(cb.fill) } else { None };
                self.push(clip, vec![sub], fill, path_stroke_of(&cb.stroke));
            }
        }
    }

    fn walk_text(&mut self, ts: &egui::epaint::TextShape, clip: Option<Rect>) {
        let galley = &ts.galley;
        let mut names_cache: HashMap<FontFamily, Vec<String>> = HashMap::new();
        let mut by_color: Vec<(Color32, Vec<Sub>)> = Vec::new();
        for row in &galley.rows {
            for g in &row.glyphs {
                if g.chr.is_whitespace() || g.chr.is_control() {
                    continue;
                }
                let sec = match galley.job.sections.get(g.section_index as usize) {
                    Some(s) => s,
                    None => continue,
                };
                let font_id = &sec.format.font_id;
                let scale_px = (font_id.size * self.ppp).round().max(1.0);
                let names = names_cache.entry(font_id.family.clone()).or_insert_with(|| family_names(self.defs, &font_id.family));
                let Some(curves) = glyph_outline(self.defs, names, g.chr, scale_px) else { continue };
                if curves.is_empty() {
                    continue;
                }
                let origin = Pos2::new(ts.pos.x + g.pos.x, ts.pos.y + g.pos.y);
                let subs = outline_to_subs(&curves, origin, ts.angle, 1.0 / self.ppp);
                let mut color = resolve(sec.format.color, ts.fallback_color);
                if let Some(o) = ts.override_text_color {
                    color = o;
                }
                if color.a() == 0 {
                    continue;
                }
                let out = out_color(color, self.gray);
                if out.a() == 0 {
                    continue;
                }
                match by_color.iter_mut().find(|(c, _)| c.r() == out.r() && c.g() == out.g() && c.b() == out.b() && c.a() == out.a()) {
                    Some((_, v)) => v.extend(subs),
                    None => by_color.push((out, subs)),
                }
            }
        }
        for (color, subs) in by_color {
            self.items.push(Item { clip, subs, fill: Some(color), stroke: None });
        }
    }

    fn walk_mesh(&mut self, mesh: &egui::epaint::Mesh, clip: Option<Rect>) {
        if mesh.indices.len() < 3 || mesh.vertices.is_empty() {
            return;
        }
        // Textured meshes (images) are not produced by the map view; solid-coloured triangle
        // meshes are (arrow fills). Group triangles by colour into single filled paths so shared
        // edges leave no anti-aliasing seams.
        let mut groups: Vec<(Color32, Vec<Sub>)> = Vec::new();
        for tri in mesh.indices.chunks_exact(3) {
            let (ia, ib, ic) = (tri[0] as usize, tri[1] as usize, tri[2] as usize);
            if ia >= mesh.vertices.len() || ib >= mesh.vertices.len() || ic >= mesh.vertices.len() {
                continue;
            }
            let (a, b, c) = (&mesh.vertices[ia], &mesh.vertices[ib], &mesh.vertices[ic]);
            let same_uv = a.uv == b.uv && b.uv == c.uv;
            let (col, col2, col3) = (a.color, b.color, c.color);
            let solid = col == col2 && col2 == col3;
            if !same_uv {
                continue; // textured triangles (no images are used on the exported map)
            }
            let color = if solid {
                col
            } else {
                // interpolate at the triangle centroid
                let avg = |x: u8, y: u8, z: u8| ((x as u32 + y as u32 + z as u32 + 1) / 3) as u8;
                let arr = Color32::from_rgba_premultiplied(avg(col.r(), col2.r(), col3.r()), avg(col.g(), col2.g(), col3.g()), avg(col.b(), col2.b(), col3.b()), avg(col.a(), col2.a(), col3.a()));
                arr
            };
            if color.a() == 0 {
                continue;
            }
            let out = out_color(color, self.gray);
            if out.a() == 0 {
                continue;
            }
            let area = (b.pos.x - a.pos.x) * (c.pos.y - a.pos.y) - (c.pos.x - a.pos.x) * (b.pos.y - a.pos.y);
            if area.abs() < 1e-7 {
                continue;
            }
            let sub = Sub { start: a.pos, segs: vec![Seg::L(b.pos), Seg::L(c.pos)], closed: true };
            match groups.iter_mut().find(|(k, _)| k.r() == out.r() && k.g() == out.g() && k.b() == out.b() && k.a() == out.a()) {
                Some((_, v)) => v.push(sub),
                None => groups.push((out, vec![sub])),
            }
        }
        for (color, subs) in groups {
            self.items.push(Item { clip, subs, fill: Some(color), stroke: None });
        }
    }
}

/// Circle as four cubic Bézier arcs, starting at angle `start` (radians, canvas space y down).
fn circle_sub(center: Pos2, r: f32, start: f32) -> Sub {
    let k = 0.5522847498 * r;
    let mut segs = Vec::with_capacity(4);
    let pt = |a: f32| Pos2::new(center.x + r * a.cos(), center.y + r * a.sin());
    let tan = |a: f32| (-a.sin(), a.cos());
    let mut a0 = start;
    for _ in 0..4 {
        let a1 = a0 + std::f32::consts::FRAC_PI_2;
        let (p0, p1) = (pt(a0), pt(a1));
        let (t0, t1) = (tan(a0), tan(a1));
        segs.push(Seg::C(Pos2::new(p0.x + k * t0.0, p0.y + k * t0.1), Pos2::new(p1.x - k * t1.0, p1.y - k * t1.1), p1));
        a0 = a1;
    }
    Sub { start: pt(start), segs, closed: true }
}

/// Rounded rectangle (corners: nw, ne, se, sw radii), clockwise in screen coordinates.
fn rounded_rect_sub(r: Rect, radii: [f32; 4]) -> Sub {
    let k = 0.5522847498;
    let max_r = (r.width().min(r.height()) * 0.5).max(0.0);
    let [nw, ne, se, sw] = radii.map(|v| v.clamp(0.0, max_r));
    let (l, t, rr, b) = (r.min.x, r.min.y, r.max.x, r.max.y);
    let mut subs = Sub { start: Pos2::new(l + nw, t), segs: Vec::new(), closed: true };
    // top edge → NE corner
    subs.segs.push(Seg::L(Pos2::new(rr - ne, t)));
    if ne > 0.0 {
        subs.segs.push(Seg::C(Pos2::new(rr - ne * (1.0 - k), t), Pos2::new(rr, t + ne * (1.0 - k)), Pos2::new(rr, t + ne)));
    }
    // right edge → SE corner
    subs.segs.push(Seg::L(Pos2::new(rr, b - se)));
    if se > 0.0 {
        subs.segs.push(Seg::C(Pos2::new(rr, b - se * (1.0 - k)), Pos2::new(rr - se * (1.0 - k), b), Pos2::new(rr - se, b)));
    }
    // bottom edge → SW corner
    subs.segs.push(Seg::L(Pos2::new(l + sw, b)));
    if sw > 0.0 {
        subs.segs.push(Seg::C(Pos2::new(l + sw * (1.0 - k), b), Pos2::new(l, b - sw * (1.0 - k)), Pos2::new(l, b - sw)));
    }
    // left edge → NW corner
    subs.segs.push(Seg::L(Pos2::new(l, t + nw)));
    if nw > 0.0 {
        subs.segs.push(Seg::C(Pos2::new(l, t + nw * (1.0 - k)), Pos2::new(l + nw * (1.0 - k), t), Pos2::new(l + nw, t)));
    }
    subs
}

fn collect(shapes: &[egui::epaint::ClippedShape], canvas: Rect, gray: bool, ppp: f32) -> Vec<Item> {
    let defs = theme::fonts();
    let mut w = Walker { defs: &defs, gray, ppp, items: Vec::new() };
    for cs in shapes {
        let c = cs.clip_rect;
        let clip = if c.min.x <= canvas.min.x + 0.51 && c.min.y <= canvas.min.y + 0.51 && c.max.x >= canvas.max.x - 0.51 && c.max.y >= canvas.max.y - 0.51 {
            None
        } else {
            Some(c.intersect(canvas))
        };
        if clip.map(|r| r.width() <= 0.0 || r.height() <= 0.0).unwrap_or(false) {
            continue;
        }
        w.walk(&cs.shape, clip);
    }
    w.items
}

// ---------------------------------------------------------------------
// SVG
// ---------------------------------------------------------------------

fn fmt(v: f32) -> String {
    let s = format!("{:.2}", v);
    let s = s.trim_end_matches('0').trim_end_matches('.').to_string();
    if s == "-0" {
        "0".to_string()
    } else {
        s
    }
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

fn svg_path_d(item: &Item) -> String {
    let mut d = String::new();
    for sub in &item.subs {
        let _ = write!(d, "M{} {} ", fmt(sub.start.x), fmt(sub.start.y));
        let mut cur = sub.start;
        for seg in &sub.segs {
            match *seg {
                Seg::L(p) => {
                    let _ = write!(d, "L{} {} ", fmt(p.x), fmt(p.y));
                    cur = p;
                }
                Seg::Q(c, p) => {
                    let _ = write!(d, "Q{} {} {} {} ", fmt(c.x), fmt(c.y), fmt(p.x), fmt(p.y));
                    cur = p;
                }
                Seg::C(c1, c2, p) => {
                    let _ = write!(d, "C{} {} {} {} {} {} ", fmt(c1.x), fmt(c1.y), fmt(c2.x), fmt(c2.y), fmt(p.x), fmt(p.y));
                    cur = p;
                }
            }
        }
        let _ = cur;
        if sub.closed {
            d.push_str("Z ");
        }
    }
    d.trim_end().to_string()
}

/// The map as an SVG document. 1 user unit = 1 point of the egui canvas; the physical size is
/// the printed size at 96 ppi (points × 0.75).
pub fn svg(shapes: &[egui::epaint::ClippedShape], w_pt: f32, h_pt: f32, gray: bool, title: &str, ppp: f32) -> String {
    let canvas = Rect::from_min_size(Pos2::ZERO, egui::vec2(w_pt, h_pt));
    let items = collect(shapes, canvas, gray, ppp);
    // distinct clip rectangles
    let mut clips: Vec<Rect> = Vec::new();
    for it in &items {
        if let Some(c) = it.clip {
            if !clips.iter().any(|x| *x == c) {
                clips.push(c);
            }
        }
    }
    let mut out = String::new();
    let _ = writeln!(
        out,
        r#"<?xml version="1.0" encoding="UTF-8"?>
<svg xmlns="http://www.w3.org/2000/svg" width="{}pt" height="{}pt" viewBox="0 0 {} {}">"#,
        fmt(w_pt * 0.75),
        fmt(h_pt * 0.75),
        fmt(w_pt),
        fmt(h_pt)
    );
    let _ = writeln!(out, "<title>{}</title>", xml_escape(title));
    if !clips.is_empty() {
        out.push_str("<defs>");
        for (i, c) in clips.iter().enumerate() {
            let _ = write!(out, r#"<clipPath id="c{}"><rect x="{}" y="{}" width="{}" height="{}"/></clipPath>"#, i, fmt(c.min.x), fmt(c.min.y), fmt(c.width()), fmt(c.height()));
        }
        out.push_str("</defs>\n");
    }
    for it in &items {
        let d = svg_path_d(it);
        if d.is_empty() {
            continue;
        }
        let mut attrs = String::new();
        match it.fill {
            Some(c) => {
                let (r, g, b, a) = straight(c);
                let _ = write!(attrs, r##" fill="#{:02x}{:02x}{:02x}""##, r, g, b);
                if a < 255 {
                    let _ = write!(attrs, r#" fill-opacity="{}""#, fmt(a as f32 / 255.0));
                }
            }
            None => attrs.push_str(r#" fill="none""#),
        }
        if let Some((w, c)) = it.stroke {
            let (r, g, b, a) = straight(c);
            let _ = write!(attrs, r##" stroke="#{:02x}{:02x}{:02x}" stroke-width="{}" stroke-linejoin="round""##, r, g, b, fmt(w));
            if a < 255 {
                let _ = write!(attrs, r#" stroke-opacity="{}""#, fmt(a as f32 / 255.0));
            }
        }
        if let Some(cl) = it.clip {
            if let Some(i) = clips.iter().position(|x| *x == cl) {
                let _ = write!(attrs, r#" clip-path="url(#c{})""#, i);
            }
        }
        let _ = writeln!(out, r#"<path d="{}"{}/>"#, d, attrs);
    }
    out.push_str("</svg>\n");
    out
}

// ---------------------------------------------------------------------
// PDF (1.4, hand-written)
// ---------------------------------------------------------------------

fn pdf_num(v: f32) -> String {
    fmt(v)
}

fn pdf_color(c: Color32) -> String {
    let (r, g, b, _) = straight(c);
    format!("{} {} {} rg", fmt(r as f32 / 255.0), fmt(g as f32 / 255.0), fmt(b as f32 / 255.0))
}

fn pdf_stroke_color(c: Color32) -> String {
    let (r, g, b, _) = straight(c);
    format!("{} {} {} RG", fmt(r as f32 / 255.0), fmt(g as f32 / 255.0), fmt(b as f32 / 255.0))
}

fn pdf_path(item: &Item) -> String {
    let mut s = String::new();
    for sub in &item.subs {
        let _ = write!(s, "{} {} m\n", pdf_num(sub.start.x), pdf_num(sub.start.y));
        let mut cur = sub.start;
        for seg in &sub.segs {
            match *seg {
                Seg::L(p) => {
                    let _ = write!(s, "{} {} l\n", pdf_num(p.x), pdf_num(p.y));
                    cur = p;
                }
                Seg::Q(c, p) => {
                    let c1 = Pos2::new(cur.x + 2.0 / 3.0 * (c.x - cur.x), cur.y + 2.0 / 3.0 * (c.y - cur.y));
                    let c2 = Pos2::new(p.x + 2.0 / 3.0 * (c.x - p.x), p.y + 2.0 / 3.0 * (c.y - p.y));
                    let _ = write!(s, "{} {} {} {} {} {} c\n", pdf_num(c1.x), pdf_num(c1.y), pdf_num(c2.x), pdf_num(c2.y), pdf_num(p.x), pdf_num(p.y));
                    cur = p;
                }
                Seg::C(c1, c2, p) => {
                    let _ = write!(s, "{} {} {} {} {} {} c\n", pdf_num(c1.x), pdf_num(c1.y), pdf_num(c2.x), pdf_num(c2.y), pdf_num(p.x), pdf_num(p.y));
                    cur = p;
                }
            }
        }
        if sub.closed {
            s.push_str("h\n");
        }
    }
    s
}

/// The map as a single-page vector PDF. Page size is the printed size at 96 ppi
/// (canvas points × 0.75 = PDF points).
pub fn pdf(shapes: &[egui::epaint::ClippedShape], w_pt: f32, h_pt: f32, gray: bool, title: &str, ppp: f32) -> Vec<u8> {
    let canvas = Rect::from_min_size(Pos2::ZERO, egui::vec2(w_pt, h_pt));
    let items = collect(shapes, canvas, gray, ppp);
    let w = w_pt * 0.75;
    let h = h_pt * 0.75;

    // ExtGState objects for each partial alpha used on fills or strokes.
    let mut alphas: Vec<u8> = Vec::new();
    let mut note_alpha = |c: Option<Color32>| {
        if let Some(c) = c {
            let a = c.a();
            if a > 0 && a < 255 && !alphas.contains(&a) {
                alphas.push(a);
            }
        }
    };
    for it in &items {
        note_alpha(it.fill);
        note_alpha(it.stroke.map(|(_, c)| c));
    }

    let mut content = String::new();
    content.push_str("q\n");
    // Flip into canvas coordinates (points, y down) and scale 96 ppi points → PDF points (72).
    let _ = writeln!(content, "0.75 0 0 -0.75 0 {} cm", pdf_num(h));
    content.push_str("1 j 0 J 10 M\n");
    for it in &items {
        if let Some(cl) = it.clip {
            let _ = writeln!(content, "q {} {} {} {} re W n", pdf_num(cl.min.x), pdf_num(cl.min.y), pdf_num(cl.width()), pdf_num(cl.height()));
        }
        if let Some(c) = it.fill {
            let a = c.a();
            if a < 255 {
                let idx = alphas.iter().position(|x| *x == a).unwrap();
                let _ = writeln!(content, "/GS{} gs", idx);
            }
            let _ = writeln!(content, "{}", pdf_color(c));
        }
        if let Some((sw, c)) = it.stroke {
            let a = c.a();
            if a < 255 {
                let idx = alphas.iter().position(|x| *x == a).unwrap();
                let _ = writeln!(content, "/GS{} gs", idx);
            }
            let _ = writeln!(content, "{} {} w {}", pdf_stroke_color(c), pdf_num(sw), "");
        }
        content.push_str(&pdf_path(it));
        match (it.fill.is_some(), it.stroke.is_some()) {
            (true, true) => content.push_str("B\n"),
            (true, false) => content.push_str("f\n"),
            (false, true) => content.push_str("S\n"),
            (false, false) => {}
        }
        if it.clip.is_some() {
            content.push_str("Q\n");
        }
    }
    content.push_str("Q\n");

    // Assemble the objects: 1 catalog, 2 pages, 3 page, 4 content stream, 5 info, 6.. ExtGStates.
    let mut objects: Vec<Vec<u8>> = Vec::new();
    objects.push(b"<< /Type /Catalog /Pages 2 0 R >>".to_vec());
    objects.push(b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_vec());
    let gs_dict = if alphas.is_empty() {
        String::new()
    } else {
        let mut s = String::from(" /ExtGState << ");
        for (i, _) in alphas.iter().enumerate() {
            let _ = write!(s, "/GS{} {} 0 R ", i, 6 + i);
        }
        s.push_str(">>");
        s
    };
    objects.push(format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {} {}] /Contents 4 0 R /Resources <<{} >> >>", pdf_num(w), pdf_num(h), gs_dict).into_bytes());
    let mut stream = format!("<< /Length {} >>\nstream\n", content.len()).into_bytes();
    stream.extend_from_slice(content.as_bytes());
    stream.extend_from_slice(b"\nendstream");
    objects.push(stream);
    let title_ascii: String = title.chars().map(|c| if c.is_ascii() && c != '(' && c != ')' && c != '\\' { c } else { '?' }).collect();
    objects.push(format!("<< /Title ({}) /Producer (GeneCraft) >>", title_ascii).into_bytes());
    for a in &alphas {
        let v = fmt(*a as f32 / 255.0);
        objects.push(format!("<< /Type /ExtGState /ca {} /CA {} >>", v, v).into_bytes());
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
    out.extend_from_slice(format!("trailer\n<< /Size {} /Root 1 0 R /Info 5 0 R >>\nstartxref\n{}\n%%EOF\n", objects.len() + 1, xref_at).as_bytes());
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn svg_path_and_pdf_path_agree_on_segments() {
        let item = Item {
            clip: None,
            subs: vec![Sub {
                start: Pos2::new(0.0, 0.0),
                segs: vec![Seg::L(Pos2::new(10.0, 0.0)), Seg::Q(Pos2::new(10.0, 5.0), Pos2::new(5.0, 10.0)), Seg::C(Pos2::new(4.0, 11.0), Pos2::new(3.0, 12.0), Pos2::new(0.0, 10.0))],
                closed: true,
            }],
            fill: Some(Color32::from_rgb(0x12, 0x34, 0x56)),
            stroke: None,
        };
        let d = svg_path_d(&item);
        assert!(d.starts_with("M0 0 L10 0 Q10 5 5 10 C4 11 3 12 0 10 Z"), "{}", d);
        let p = pdf_path(&item);
        assert!(p.contains("0 0 m") && p.contains("10 0 l") && p.contains(" c\n") && p.ends_with("h\n"));
        assert_eq!(out_color(Color32::from_rgba_unmultiplied(10, 20, 30, 255), true), Color32::from_rgb(18, 18, 18));
    }

    #[test]
    fn straight_alpha_and_gray_conversion() {
        let c = Color32::from_rgba_unmultiplied(200, 100, 50, 128);
        let (r, g, b, a) = straight(c);
        assert_eq!(a, 128);
        assert!((r as i32 - 200).abs() <= 1 && (g as i32 - 100).abs() <= 1 && (b as i32 - 50).abs() <= 1, "{} {} {}", r, g, b);
        let gr = out_color(Color32::from_rgb(255, 0, 0), true);
        assert_eq!(gr.r(), gr.g());
        assert_eq!(gr.g(), gr.b());
    }
}
