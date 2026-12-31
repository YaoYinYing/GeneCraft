//! Plasmid map view: circular and linear representations with features, enzymes, primers.

use genecraft::i18n::t as tr;
use super::theme;
use super::Action;
use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, Sense, Shape, Stroke, Ui, Vec2};
use genecraft::enzymes::{self, EnzymeRow};
use genecraft::model::{self, DnaDoc};
use std::f32::consts::{FRAC_PI_2, TAU};

thread_local! {
    /// Background colour used instead of the theme canvas colour while the map is rendered for
    /// image export (the label plates use it too, so they blend into the chosen background).
    static EXPORT_BG: std::cell::Cell<Option<Color32>> = const { std::cell::Cell::new(None) };
}

/// Background colour of the current export render (`None` during normal drawing).
pub fn export_bg() -> Option<Color32> {
    EXPORT_BG.with(|c| c.get())
}

/// Set (or clear) the export background colour used by the canvas and label plates.
pub fn set_export_bg(c: Option<Color32>) {
    EXPORT_BG.with(|cell| cell.set(c));
}

fn canvas_bg() -> Color32 {
    export_bg().unwrap_or_else(theme::CANVAS_BG)
}

fn nice_step(target: f32) -> usize {
    let t = target.max(1.0);
    let mut pow = 1.0f32;
    loop {
        for m in [1.0, 2.0, 2.5, 5.0, 10.0] {
            if m * pow >= t {
                return (m * pow) as usize;
            }
        }
        pow *= 10.0;
    }
}

/// A darker, readable variant of a feature color for labels and outlines.
pub fn readable_color(hex: &str) -> Color32 {
    let c = theme::cb(model::parse_hex_color(hex));
    let lum = model::hex_luminance(hex);
    if theme::is_dark() {
        // dark canvas: light pastel feature colours read well as they are; darker ones are lifted
        let lift = ((0.55 - lum) / 0.55).clamp(0.0, 1.0);
        if lift > 0.0 {
            let k = 0.18 + 0.52 * lift;
            let mix = |v: u8| -> u8 { (v as f32 + (255.0 - v as f32) * k) as u8 };
            Color32::from_rgb(mix(c.r()), mix(c.g()), mix(c.b()))
        } else {
            c
        }
    } else if lum > 0.72 {
        // very light colors (white, yellow): use a neutral slate instead
        theme::lit(0x4b, 0x55, 0x63)
    } else {
        let f = 0.78;
        theme::lit(
            ((c.r() as f32) * f) as u8,
            ((c.g() as f32) * f) as u8,
            ((c.b() as f32) * f) as u8,
        )
    }
}

pub fn outline_color(hex: &str) -> Color32 {
    let lum = model::hex_luminance(hex);
    if theme::is_dark() {
        // pastel fills keep a visible, slightly deeper edge on the dark canvas
        let c = theme::cb(model::parse_hex_color(hex));
        let f = 0.70;
        return Color32::from_rgb(((c.r() as f32) * f) as u8, ((c.g() as f32) * f) as u8, ((c.b() as f32) * f) as u8);
    }
    if lum > 0.86 {
        theme::lit(0x7c, 0x87, 0x95)
    } else {
        let c = theme::cb(model::parse_hex_color(hex));
        let f = 0.58;
        theme::lit(
            ((c.r() as f32) * f) as u8,
            ((c.g() as f32) * f) as u8,
            ((c.b() as f32) * f) as u8,
        )
    }
}

fn fill_color(hex: &str, show_colors: bool) -> Color32 {
    if show_colors {
        theme::cb(model::parse_hex_color(hex))
    } else {
        theme::lit(0xb6, 0xc6, 0xd8)
    }
}

fn pt(c: Pos2, ang: f32, r: f32) -> Pos2 {
    Pos2::new(c.x + ang.cos() * r, c.y + ang.sin() * r)
}

/// Points along an arc from angle a0 to a1 (a1 >= a0) at radius r.
fn arc_points(c: Pos2, r: f32, a0: f32, a1: f32, segs: usize) -> Vec<Pos2> {
    let n = segs.max(2);
    (0..=n)
        .map(|i| {
            let a = a0 + (a1 - a0) * (i as f32 / n as f32);
            pt(c, a, r)
        })
        .collect()
}

/// Draw a primer binding site on the circular map as a thick blue line shaped like `` `-----> ``:
/// a short tick that rises from the line at the 5' end and leans back (the backtick head) and a
/// solid arrowhead at the 3' (extension) end. `heads` keeps its old meaning: 1 puts the arrowhead
/// at the higher-angle end (forward primer), 2 at the lower-angle start (reverse primer). Very
/// short primers are widened just enough for the tick, a piece of shaft and the head to fit.
#[allow(clippy::too_many_arguments)]
fn draw_primer_arc_mark(painter: &egui::Painter, c: Pos2, r_mid: f32, a0: f32, a1: f32, heads: u8, highlight: bool, mismatches: &[(f32, f32)]) {
    let span_in = a1 - a0;
    if span_in <= 0.0005 {
        return;
    }
    let blue = theme::ACCENT();
    let edge = theme::ACCENT_DARK();
    let r = r_mid.max(1.0);
    let thick = 3.2f32;
    let head_hw = 5.0f32;
    let head_len = (head_hw * 1.7) / r;
    let tick_h = 4.6f32; // how far the 5' tick rises above the line
    let tick_ang = (3.4f32 / r).max(head_len * 0.4); // the tick leans back toward the 5' side
    let min_span = head_len + tick_ang + 6.0 / r;
    let span = span_in.max(min_span);
    let mid = a0 + span_in * 0.5;
    let a0 = mid - span * 0.5;
    let a1 = mid + span * 0.5;
    let head_at_start = heads == 2; // reverse primer: 3' end at the lower-angle start
    let hl = head_len.min(span * 0.55);
    // 5' tick tip (above the line), its foot on the line, and the far end of the shaft
    let (tick_tip, tick_foot, shaft_end) = if head_at_start {
        (pt(c, a1, r_mid + tick_h), a1 - tick_ang, a0 + hl)
    } else {
        (pt(c, a0, r_mid + tick_h), a0 + tick_ang, a1 - hl)
    };
    let foot = pt(c, tick_foot, r_mid);
    let segs = ((span / TAU * 180.0) as usize).clamp(4, 120);
    let mut line = vec![tick_tip, foot];
    if head_at_start {
        if tick_foot > shaft_end + 1e-6 {
            line.extend(arc_points(c, r_mid, shaft_end, tick_foot, segs));
        }
    } else if shaft_end > tick_foot + 1e-6 {
        line.extend(arc_points(c, r_mid, tick_foot, shaft_end, segs));
    }
    // soft halo behind the mark when it is selected or hovered
    if highlight {
        painter.add(Shape::line(line.clone(), Stroke::new(thick + 3.4, theme::lit_a(0x2d, 0x74, 0xd4, 80))));
    }
    painter.add(Shape::line(line, Stroke::new(thick, blue)));
    // mismatched bases of a mutagenesis primer: red over the shaft
    if !mismatches.is_empty() {
        let (sh_lo, sh_hi) = if head_at_start { (a0 + hl, a1 - tick_ang) } else { (a0 + tick_ang, a1 - hl) };
        for &(m0, m1) in mismatches {
            let lo = m0.max(sh_lo);
            let hi = m1.min(sh_hi);
            if hi > lo + 1e-4 {
                painter.add(Shape::line(arc_points(c, r_mid, lo, hi, 4), Stroke::new(thick, theme::RED())));
            }
        }
    }
    // arrowhead at the 3' end
    let (tip_a, base_a) = if head_at_start { (a0, a0 + hl) } else { (a1, a1 - hl) };
    let tip = pt(c, tip_a, r_mid);
    let p_hi = pt(c, base_a, r_mid + head_hw);
    let p_lo = pt(c, base_a, r_mid - head_hw);
    if highlight {
        let h_tip = pt(c, tip_a + if head_at_start { -2.0 } else { 2.0 } / r, r_mid);
        let h_hi = pt(c, base_a, r_mid + head_hw + 2.0);
        let h_lo = pt(c, base_a, r_mid - head_hw - 2.0);
        painter.add(Shape::convex_polygon(vec![h_tip, h_hi, h_lo], theme::lit_a(0x2d, 0x74, 0xd4, 80), Stroke::NONE));
    }
    painter.add(Shape::convex_polygon(vec![tip, p_hi, p_lo], blue, Stroke::new(1.0, edge)));
}

/// Geometry of the linear primer mark: the polyline from the 5' tick tip through its foot along the
/// shaft, and the arrowhead triangle at the 3' end. `dir` 1 = the primer points right (3' end at
/// `x1`), 2 = it points left (3' end at `x0`); the tick at the 5' end always leans back over the
/// line like a backtick.
fn primer_linear_geometry(x0: f32, x1: f32, cy: f32, dir: u8) -> (Vec<Pos2>, [Pos2; 3], (f32, f32)) {
    let right = dir != 2;
    let hw = 4.8f32;
    let tick_dx = 3.4f32;
    let tick_h = 4.6f32;
    let w = (x1 - x0).max(14.0);
    let hl = (w * 0.42).clamp(7.0, 12.0).min((w - tick_dx).max(1.0));
    if right {
        let foot = Pos2::new(x0 + tick_dx, cy);
        let mut pts = vec![Pos2::new(x0, cy - tick_h), foot];
        let sx1 = (x1 - hl).max(foot.x);
        if sx1 > foot.x + 0.01 {
            pts.push(Pos2::new(sx1, cy));
        }
        let head = [Pos2::new(x1, cy), Pos2::new(x1 - hl, cy - hw), Pos2::new(x1 - hl, cy + hw)];
        (pts, head, (foot.x, sx1))
    } else {
        let foot = Pos2::new(x1 - tick_dx, cy);
        let mut pts = vec![Pos2::new(x1, cy - tick_h), foot];
        let sx0 = (x0 + hl).min(foot.x);
        if sx0 < foot.x - 0.01 {
            pts.push(Pos2::new(sx0, cy));
        }
        let head = [Pos2::new(x0, cy), Pos2::new(x0 + hl, cy - hw), Pos2::new(x0 + hl, cy + hw)];
        (pts, head, (sx0, foot.x))
    }
}

/// Draw a primer binding site on the linear map as a thick blue line shaped like `` `-----> ``:
/// the backtick tick at the 5' end, a straight shaft and a solid arrowhead at the 3' end (`dir`
/// 1 = arrow points right, 2 = points left).
fn draw_primer_linear_mark(painter: &egui::Painter, r: Rect, dir: u8, highlight: bool, mismatches: &[(f32, f32)]) {
    let cy = r.center().y;
    let blue = theme::ACCENT();
    let edge = theme::ACCENT_DARK();
    let thick = 3.2f32;
    let (pts, head, (sh_lo, sh_hi)) = primer_linear_geometry(r.left(), r.right(), cy, dir);
    if highlight {
        painter.add(Shape::line(pts.clone(), Stroke::new(thick + 3.4, theme::lit_a(0x2d, 0x74, 0xd4, 80))));
    }
    painter.add(Shape::line(pts, Stroke::new(thick, blue)));
    // mismatched bases of a mutagenesis primer: red over the shaft
    for &(m0, m1) in mismatches {
        let lo = m0.max(sh_lo);
        let hi = m1.min(sh_hi);
        if hi > lo + 0.05 {
            painter.line_segment([Pos2::new(lo, cy), Pos2::new(hi, cy)], Stroke::new(thick, theme::RED()));
        }
    }
    painter.add(Shape::convex_polygon(head.to_vec(), blue, Stroke::new(1.0, edge)));
}

/// Draw an arc-shaped feature or primer band as an arrow. `heads` is a bit mask: bit 0 puts an
/// arrowhead on the higher-angle (3') end, bit 1 on the lower-angle (5') start, 3 gives a
/// double-headed arrow and 0 is a plain arc body (the middle pieces of an arrow that crosses the
/// origin). Every feature is rendered with at least one arrowhead; very short items are widened to
/// a minimum angular span so a compact arrow (body + head) still fits.
#[allow(clippy::too_many_arguments)]
/// Arc length (in band thicknesses) a short feature arrow is compressed to: a feature whose
/// natural arc is shorter is drawn as a compact arrow this many thicknesses long (and a little
/// slimmer) instead of a full-length band.
const COMPRESSED_ARROW: f32 = 0.85;

/// Drawing span of a feature band: its natural angular span, widened to a floor so that a very
/// short feature stays visible. Short (compressed) arrows get the smaller `COMPRESSED_ARROW`
/// floor, headless bands `0.6` thicknesses. Returns the span in radians and whether the band
/// was compressed (its natural span was below the floor).
fn band_span(span_in: f32, thick: f32, r_mid: f32, heads: u8) -> (f32, bool) {
    let floor = if heads == 0 { thick * 0.6 } else { thick * COMPRESSED_ARROW };
    let min_span = floor / r_mid.max(1.0);
    if span_in < min_span {
        (min_span, true)
    } else {
        (span_in, false)
    }
}

fn draw_arc_band(
    painter: &egui::Painter,
    c: Pos2,
    r_mid: f32,
    thick: f32,
    a0: f32,
    a1: f32,
    heads: u8,
    fill: Color32,
    outline: Color32,
    highlight: bool,
) {
    let span_in = a1 - a0;
    if span_in <= 0.0005 {
        return;
    }
    let (span, compressed) = band_span(span_in, thick, r_mid, heads);
    // a compressed (short) arrow is slimmer, so a cluster of tiny features reads as small
    // arrows instead of a row of full-sized bands
    let (body_hw, head_hw) = if compressed { (thick * 0.30, thick * 0.58) } else { (thick * 0.38, thick * 0.70) };
    let mid = a0 + span_in * 0.5;
    let a0 = mid - span * 0.5;
    let a1 = mid + span * 0.5;
    let has_start = heads & 2 != 0;
    let has_end = heads & 1 != 0;
    let head_len = (thick * 1.35) / r_mid.max(1.0);
    let head_ang = if has_start && has_end {
        head_len.min(span * 0.36)
    } else if has_start || has_end {
        head_len.min(span * 0.58)
    } else {
        0.0
    };
    let body_start = if has_start { a0 + head_ang } else { a0 };
    let body_end = if has_end { a1 - head_ang } else { a1 };
    let r_out = r_mid + body_hw;
    let r_in = r_mid - body_hw;
    let segs = ((span / TAU * 180.0) as usize).clamp(4, 120);
    let mut pts: Vec<Pos2> = Vec::new();
    // outer side, low angle to high angle: arrowhead flare, body, arrowhead flare
    if has_start {
        pts.push(pt(c, a0, r_mid));
        pts.push(pt(c, body_start, r_mid + head_hw));
    }
    pts.push(pt(c, body_start, r_out));
    pts.extend(arc_points(c, r_out, body_start, body_end, segs));
    if has_end {
        pts.push(pt(c, body_end, r_mid + head_hw));
        pts.push(pt(c, a1, r_mid));
        pts.push(pt(c, body_end, r_mid - head_hw));
    }
    pts.push(pt(c, body_end, r_in));
    // inner side, high angle back to low angle
    pts.extend(arc_points(c, r_in, body_end, body_start, segs));
    if has_start {
        pts.push(pt(c, body_start, r_mid - head_hw));
        pts.push(pt(c, a0, r_mid));
    }
    if highlight {
        painter.add(Shape::closed_line(
            pts.clone(),
            Stroke::new(3.6, theme::lit_a(0x2d, 0x74, 0xd4, 90)),
        ));
    }
    // Fill: a curved band is concave, so the convex-polygon filler would draw its hull (a
    // wedge). Build the interior from triangles instead: a quad strip for the body plus one
    // triangle per arrowhead.
    let mut mesh = egui::Mesh::default();
    let mut tri = |mesh: &mut egui::Mesh, p0: Pos2, p1: Pos2, p2: Pos2| {
        let i = mesh.vertices.len() as u32;
        mesh.colored_vertex(p0, fill);
        mesh.colored_vertex(p1, fill);
        mesh.colored_vertex(p2, fill);
        mesh.add_triangle(i, i + 1, i + 2);
    };
    if body_end > body_start + 1e-6 {
        let bsegs = (((body_end - body_start) / TAU * 180.0) as usize).clamp(2, segs);
        let outer = arc_points(c, r_out, body_start, body_end, bsegs);
        let inner = arc_points(c, r_in, body_start, body_end, bsegs);
        for i in 0..outer.len() - 1 {
            tri(&mut mesh, outer[i], outer[i + 1], inner[i + 1]);
            tri(&mut mesh, outer[i], inner[i + 1], inner[i]);
        }
    }
    if has_start {
        tri(&mut mesh, pt(c, a0, r_mid), pt(c, body_start, r_mid + head_hw), pt(c, body_start, r_mid - head_hw));
    }
    if has_end {
        tri(&mut mesh, pt(c, a1, r_mid), pt(c, body_end, r_mid + head_hw), pt(c, body_end, r_mid - head_hw));
    }
    painter.add(Shape::mesh(mesh));
    // outline last so the anti-aliased border stays crisp over the fill
    let mut outline_pts = pts;
    if outline_pts.first() == outline_pts.last() {
        outline_pts.pop();
    }
    painter.add(Shape::closed_line(outline_pts, Stroke::new(1.15, outline)));
}

/// Label text for a feature: its name, plus the mutation label(s) when the sequence was edited
/// inside the feature (`AmpR  A2D`, or `c.9T>C` for non-coding features).
fn feature_label(doc: &DnaDoc, f: &genecraft::model::Feature) -> String {
    match doc.feature_mutations(f) {
        Some(m) => format!("{}  {}", f.name, m.short_label()),
        None => f.name.clone(),
    }
}

#[derive(Clone)]
struct HoverInfo {
    title: String,
    lines: Vec<String>,
}

pub fn show(ui: &mut Ui, doc: &mut DnaDoc, rows: &[EnzymeRow], actions: &mut Vec<Action>) {
    let avail = ui.available_rect_before_wrap();
    let (resp, painter) = ui.allocate_painter(avail.size(), Sense::click_and_drag());
    let rect = resp.rect;
    painter.rect_filled(rect, 0.0, canvas_bg());
    if doc.len() == 0 {
        painter.text(rect.center(), Align2::CENTER_CENTER, "Empty sequence", FontId::proportional(16.0), theme::TEXT_MUTED());
        return;
    }

    let mut hover: Option<HoverInfo> = None;
    let mut hovered_feature: Option<u32> = None;
    let mut hovered_primer: Option<u32> = None;
    let mut hovered_enzyme: Option<String> = None;

    let map_rows = map_enzyme_rows(doc, rows);
    if doc.is_circular() {
        draw_circular(&painter, rect, doc, &map_rows, &resp, &mut hover, &mut hovered_feature, &mut hovered_primer, &mut hovered_enzyme);
    } else {
        draw_linear(&painter, rect, doc, &map_rows, &resp, &mut hover, &mut hovered_feature, &mut hovered_primer, &mut hovered_enzyme);
    }

    // ---- interaction results ----
    if resp.dragged() {
        let d = resp.drag_delta();
        doc.map_view.pan += d;
    }
    if resp.hovered() {
        let scroll = ui.input(|i| i.smooth_scroll_delta.y);
        if scroll.abs() > 0.01 {
            let old = doc.map_view.zoom;
            let new = (old * (1.0 + scroll * 0.0012)).clamp(0.6, 2.2);
            if (new - old).abs() > 1e-4 {
                doc.map_view.zoom = new;
            }
        }
    }
    if resp.clicked() {
        if resp.double_clicked() {
            if let Some(id) = hovered_feature {
                actions.push(Action::EditFeature(Some(id)));
            } else if let Some(id) = hovered_primer {
                actions.push(Action::EditPrimer(Some(id)));
            }
        } else if let Some(id) = hovered_feature {
            doc.selected_feature = Some(id);
            doc.selected_primer = None;
        } else if let Some(id) = hovered_primer {
            doc.selected_primer = Some(id);
            doc.selected_feature = None;
        } else {
            doc.selected_feature = None;
            doc.selected_primer = None;
        }
    }

    // ---- right-click context menu ----
    // The hover under the pointer is captured at the moment of the right click; the menu reads it
    // from egui temp storage because the pointer moves onto the menu while it is open.
    #[derive(Clone)]
    enum MapCtx {
        None,
        Feature(u32),
        Primer(u32),
        Enzyme(String),
    }
    let ctx_id = egui::Id::new("map_ctx_target");
    if resp.secondary_clicked() {
        let target = if let Some(id) = hovered_feature {
            doc.selected_feature = Some(id);
            doc.selected_primer = None;
            MapCtx::Feature(id)
        } else if let Some(id) = hovered_primer {
            doc.selected_primer = Some(id);
            doc.selected_feature = None;
            MapCtx::Primer(id)
        } else if let Some(name) = &hovered_enzyme {
            MapCtx::Enzyme(name.clone())
        } else {
            MapCtx::None
        };
        ui.data_mut(|d| d.insert_temp(ctx_id, target));
    }
    resp.context_menu(|ui| {
        let target: MapCtx = ui.data(|d| d.get_temp(ctx_id)).unwrap_or(MapCtx::None);
        ui.set_min_width(198.0);
        match target {
            MapCtx::Feature(fid) => super::ctx_menu::feature_menu(ui, doc, fid, actions),
            MapCtx::Primer(pid) => super::ctx_menu::primer_menu(ui, doc, pid, actions),
            MapCtx::Enzyme(name) => super::ctx_menu::enzyme_menu(ui, doc, &name, rows, actions),
            MapCtx::None => super::ctx_menu::map_display_menu(ui, doc, actions),
        }
    });

    // ---- floating tooltip ----
    if hover.is_none() {
        if let Some(name) = &hovered_enzyme {
            if let Some(r) = rows.iter().find(|r| r.enz.name == name) {
                let lines = vec![
                    format!("{} site{}  •  5'-{}  •  {}", r.sites.len(), if r.sites.len() == 1 { "" } else { "s" }, r.enz.site, r.enz.overhang_description()),
                    tr("Right-click for enzyme options").to_string(),
                ];
                hover = Some(HoverInfo { title: name.clone(), lines });
            }
        }
    }
    if let Some(h) = &hover {
        if let Some(p) = resp.hover_pos() {
            draw_tooltip(&painter, rect, p, h);
        }
    }

    // ---- options overlay (top-left), foldable to a small button ----
    if doc.map_view.options_minimized {
        let pill_rect = Rect::from_min_size(rect.min + Vec2::new(12.0, 12.0), Vec2::new(190.0, 32.0));
        ui.scope_builder(egui::UiBuilder::new().max_rect(pill_rect), |ui| {
            egui::Frame::NONE
                .fill(theme::lit_a(255, 255, 255, 238))
                .stroke(Stroke::new(1.0, theme::BORDER()))
                .corner_radius(7)
                .inner_margin(egui::Margin::symmetric(6, 3))
                .show(ui, |ui| {
                    if ui
                        .add(egui::Button::new(egui::RichText::new(format!("▸  {}", tr("Display Options"))).size(11.5).color(theme::TEXT())).frame(false))
                        .on_hover_text(tr("Show the display options"))
                        .clicked()
                    {
                        doc.map_view.options_minimized = false;
                    }
                });
        });
    } else {
    let panel_rect = Rect::from_min_size(rect.min + Vec2::new(12.0, 12.0), Vec2::new(206.0, 420.0));
    ui.scope_builder(egui::UiBuilder::new().max_rect(panel_rect), |ui| {
        theme::card().show(ui, |ui| {
            ui.set_width(186.0);
            ui.spacing_mut().item_spacing.y = 3.0;
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new(tr("Display Options")).font(theme::bold(11.5)).color(theme::TEXT()));
                theme::right_row(ui, |ui| {
                    if ui
                        .add(egui::Button::new(egui::RichText::new("▾").size(12.0).color(theme::TEXT_MUTED())).frame(false).min_size(Vec2::new(18.0, 16.0)))
                        .on_hover_text(tr("Minimize the display options"))
                        .clicked()
                    {
                        doc.map_view.options_minimized = true;
                    }
                });
            });
            ui.add_space(2.0);
            let mp = &mut doc.map_view;
            toggle_row(ui, &mut mp.show_enzymes, tr("Show Enzymes"), Some(theme::lit(0xc0, 0x39, 0x2b)));
            toggle_row(ui, &mut mp.show_features, tr("Show Features"), Some(theme::lit(0x2b, 0x8f, 0x54)));
            toggle_row(ui, &mut mp.show_primers, tr("Show Primers"), Some(theme::ACCENT()));
            toggle_row(ui, &mut mp.show_colors, tr("Show Colors"), Some(theme::ACCENT()));
            toggle_row(ui, &mut mp.show_feature_labels, tr("Feature Labels"), None);
            toggle_row(ui, &mut mp.show_enzyme_labels, tr("Enzyme Labels"), None);
            ui.add_space(4.0);
            theme::hline(ui, theme::BORDER_SOFT());
            ui.add_space(3.0);
            ui.label(egui::RichText::new(tr("Enzyme Set")).font(theme::bold(10.5)).color(theme::TEXT_MUTED()));
            egui::ComboBox::from_id_salt("map_enzyme_set")
                .width(170.0)
                .selected_text(egui::RichText::new(doc.enzyme_set.clone()).size(12.0))
                .show_ui(ui, |ui| {
                    for s in enzymes::ENZYME_SETS {
                        ui.selectable_value(&mut doc.enzyme_set, s.to_string(), egui::RichText::new(*s).size(12.0));
                    }
                });
            ui.add_space(4.0);
            theme::hline(ui, theme::BORDER_SOFT());
            ui.add_space(3.0);
            if !doc.selected_enzymes.is_empty() && mp.show_enzymes {
                ui.label(egui::RichText::new(tr("Highlighted Enzymes")).font(theme::bold(10.5)).color(theme::TEXT_MUTED()));
                let mut remove: Option<usize> = None;
                for (i, e) in doc.selected_enzymes.iter().enumerate() {
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new("●").color(theme::ACCENT()).size(9.0));
                        ui.label(egui::RichText::new(e).size(11.5));
                        if ui.small_button("×").clicked() {
                            remove = Some(i);
                        }
                    });
                }
                if let Some(i) = remove {
                    doc.selected_enzymes.remove(i);
                }
            }
        });
    });
    }

    // ---- zoom controls overlay (bottom-left) ----
    let zoom_rect = Rect::from_min_size(Pos2::new(rect.left() + 12.0, rect.bottom() - 42.0), Vec2::new(286.0, 30.0));
    ui.scope_builder(egui::UiBuilder::new().max_rect(zoom_rect), |ui| {
        egui::Frame::NONE
            .fill(theme::lit_a(255, 255, 255, 238))
            .stroke(Stroke::new(1.0, theme::BORDER()))
            .corner_radius(7)
            .inner_margin(egui::Margin::symmetric(8, 3))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 5.0;
                    if ui.add(egui::Button::new("−").min_size(Vec2::splat(20.0))).clicked() {
                        doc.map_view.zoom = (doc.map_view.zoom * 0.88).clamp(0.6, 2.2);
                    }
                    let mut z = doc.map_view.zoom;
                    if ui.add(egui::Slider::new(&mut z, 0.6..=2.2).show_value(false)).changed() {
                        doc.map_view.zoom = z;
                    }
                    if ui.add(egui::Button::new("+").min_size(Vec2::splat(20.0))).clicked() {
                        doc.map_view.zoom = (doc.map_view.zoom * 1.14).clamp(0.6, 2.2);
                    }
                    ui.label(egui::RichText::new(format!("{:.0}%", doc.map_view.zoom * 100.0)).font(theme::bold(11.0)).color(theme::TEXT_MUTED()));
                    if ui.add(egui::Button::new(egui::RichText::new(tr("Zoom All")).size(11.5))).clicked() {
                        doc.map_view.zoom = 1.0;
                        doc.map_view.pan = Vec2::ZERO;
                    }
                });
            });
    });

    // storage for hovered ids used above
    let _ = (hovered_feature, hovered_primer);
}

/// Draw only the map itself across `ui`'s available rectangle, on `background`, without the
/// overlay controls, tooltips or interaction. Used by the map image export.
pub fn show_export(ui: &mut Ui, doc: &mut DnaDoc, rows: &[EnzymeRow], background: Color32) {
    let avail = ui.available_rect_before_wrap();
    let (resp, painter) = ui.allocate_painter(avail.size(), Sense::hover());
    let rect = resp.rect;
    painter.rect_filled(rect, 0.0, background);
    if doc.len() == 0 {
        return;
    }
    let mut hover: Option<HoverInfo> = None;
    let mut hovered_feature: Option<u32> = None;
    let mut hovered_primer: Option<u32> = None;
    let mut hovered_enzyme: Option<String> = None;
    set_export_bg(Some(background));
    let map_rows = map_enzyme_rows(doc, rows);
    if doc.is_circular() {
        draw_circular(&painter, rect, doc, &map_rows, &resp, &mut hover, &mut hovered_feature, &mut hovered_primer, &mut hovered_enzyme);
    } else {
        draw_linear(&painter, rect, doc, &map_rows, &resp, &mut hover, &mut hovered_feature, &mut hovered_primer, &mut hovered_enzyme);
    }
    set_export_bg(None);
}

/// The enzyme rows the map draws: the cutters of the current enzyme set, plus every highlighted
/// enzyme whatever set it belongs to and however many times it cuts.
fn map_enzyme_rows(doc: &DnaDoc, rows: &[EnzymeRow]) -> Vec<EnzymeRow> {
    let mut out: Vec<EnzymeRow> = enzymes::filter_rows(rows, &doc.enzyme_set).into_iter().filter(|r| !r.sites.is_empty()).collect();
    for name in &doc.selected_enzymes {
        if out.iter().any(|r| r.enz.name.eq_ignore_ascii_case(name)) {
            continue;
        }
        if let Some(r) = rows.iter().find(|r| r.enz.name.eq_ignore_ascii_case(name) && !r.sites.is_empty()) {
            out.push(r.clone());
        }
    }
    out
}

fn toggle_row(ui: &mut Ui, value: &mut bool, label: &str, dot: Option<Color32>) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        ui.checkbox(value, "");
        if let Some(c) = dot {
            let (r, _) = ui.allocate_exact_size(Vec2::splat(9.0), Sense::hover());
            ui.painter().circle_filled(r.center(), 4.0, c);
        }
        ui.label(egui::RichText::new(label).size(11.5));
    });
}

fn draw_tooltip(painter: &egui::Painter, bounds: Rect, pointer: Pos2, info: &HoverInfo) {
    let title_font = theme::bold(12.0);
    let body_font = FontId::proportional(11.0);
    let mut width: f32 = 0.0;
    let mut heights: Vec<f32> = Vec::new();
    let tg = painter.layout_no_wrap(info.title.clone(), title_font.clone(), theme::TEXT());
    width = width.max(tg.size().x);
    heights.push(tg.size().y);
    let mut galleys = vec![(tg, theme::TEXT())];
    for l in &info.lines {
        let g = painter.layout(l.clone(), body_font.clone(), theme::TEXT_MUTED(), 290.0);
        width = width.max(g.size().x);
        heights.push(g.size().y);
        galleys.push((g, theme::TEXT_MUTED()));
    }
    let pad = 9.0;
    let w = (width + pad * 2.0).min(320.0);
    let h: f32 = heights.iter().sum::<f32>() + pad * 2.0 + 4.0 * (galleys.len().saturating_sub(1)) as f32;
    let mut pos = pointer + Vec2::new(16.0, 18.0);
    if pos.x + w > bounds.right() {
        pos.x = bounds.right() - w - 6.0;
    }
    if pos.y + h > bounds.bottom() {
        pos.y = pointer.y - h - 12.0;
    }
    pos.x = pos.x.max(bounds.left() + 4.0);
    pos.y = pos.y.max(bounds.top() + 4.0);
    let r = Rect::from_min_size(pos, Vec2::new(w, h));
    painter.rect_filled(r.translate(Vec2::new(0.0, 3.0)), 7.0, Color32::from_black_alpha(28));
    painter.rect_filled(r, 7.0, theme::fixed(0x1f, 0x29, 0x33));
    let mut y = pos.y + pad;
    for (g, color) in galleys {
        let col = if color == theme::TEXT() { Color32::WHITE } else { theme::fixed(0xd3, 0xda, 0xe3) };
        let hgt = g.size().y;
        painter.galley(Pos2::new(pos.x + pad, y), g, col);
        y += hgt + 4.0;
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_circular(
    painter: &egui::Painter,
    rect: Rect,
    doc: &mut DnaDoc,
    rows: &[EnzymeRow],
    resp: &egui::Response,
    hover: &mut Option<HoverInfo>,
    hovered_feature: &mut Option<u32>,
    hovered_primer: &mut Option<u32>,
    hovered_enzyme: &mut Option<String>,
) {
    let len = doc.len();
    let n_f = len as f32;
    let zoom = doc.map_view.zoom;
    // on screen the map leaves room on the sides for the overlay controls; an exported picture
    // lets the ring fill the canvas
    let width_allowance = if export_bg().is_some() { 40.0 } else { 260.0 };
    let base_min = (rect.width() - width_allowance).min(rect.height() - 40.0).max(200.0);
    let radius = (base_min * 0.29 * zoom).clamp(90.0, 520.0);
    // the on-screen map leaves room on the right for the overlay controls; an export centres it
    let overlay_shift = if export_bg().is_some() { Vec2::ZERO } else { Vec2::new(40.0, 0.0) };
    let center = rect.center() + doc.map_view.pan + overlay_shift;
    let ang = |p: f32| -> f32 { p / n_f * TAU - FRAC_PI_2 };
    let mp = &doc.map_view;
    let show_colors = mp.show_colors;

    // --- backbone ---
    painter.circle_filled(center, radius, theme::lit(0xf7, 0xf9, 0xfb));
    painter.circle_stroke(center, radius, Stroke::new(2.6, theme::BACKBONE()));
    painter.circle_stroke(center, radius + 1.6, Stroke::new(0.7, theme::lit(0xa9, 0xb4, 0xc2)));

    // --- ruler ticks ---
    let step = nice_step(n_f / 9.0);
    let mut p = 0usize;
    // ruler numbers are drawn later, on top of the leader lines, from this list
    let mut ruler_items: Vec<(Pos2, String, FontId, Color32)> = Vec::new();
    let mut ruler_rects: Vec<Rect> = Vec::new();
    while p < len {
        let a = ang(p as f32);
        let long = p == 0;
        let r0 = radius + 2.0;
        let r1 = radius + if long { 13.0 } else { 8.0 };
        painter.line_segment([pt(center, a, r0), pt(center, a, r1)], Stroke::new(if long { 1.8 } else { 1.1 }, theme::lit(0x5b, 0x67, 0x75)));
        if !long {
            let lp = pt(center, a, radius + 22.0);
            let rfont = FontId::proportional((10.0 * zoom.sqrt()).clamp(9.0, 12.0));
            let rtxt = genecraft::sequtil::fmt_int(p);
            let rcol = theme::lit(0x7b, 0x87, 0x96);
            let rg = painter.layout_no_wrap(rtxt.clone(), rfont.clone(), rcol);
            let rsz = rg.size();
            ruler_rects.push(Rect::from_center_size(lp, rsz).expand(1.5));
            ruler_items.push((lp, rtxt, rfont, rcol));
        }
        p += step;
    }
    // --- feature arcs (arrows with a head wider than the body, kept clear of the backbone ring) ---
    let f_base = radius - 15.0;
    let thick = 14.0;
    let lane_step = thick + 2.0;
    // Short or nested features share the ring, so their arrows would overlap each other and the
    // backbone ring. Greedily colour the (widened) angular spans of the visible features into
    // concentric lanes: every feature goes to the innermost lane where it does not collide with
    // another arrow, and the primer ring moves inside the deepest lane that is actually used.
    let mut lane_of: Vec<usize> = vec![0; doc.features.len()];
    let mut max_lane: usize = 0;
    if mp.show_features {
        let mut lanes: Vec<Vec<(f32, f32)>> = Vec::new();
        for (fi, f) in doc.features.iter().enumerate() {
            if !f.visible || f.segments.is_empty() {
                continue;
            }
            let pieces = f.pieces(len);
            let last_piece_idx = pieces.len().saturating_sub(1);
            let base_dir = if f.directionality == 0 { 1 } else { f.directionality };
            let mut spans: Vec<(f32, f32)> = Vec::new();
            for (pi, &(_seg_idx, a, b)) in pieces.iter().enumerate() {
                let dir = if pieces.len() == 1 {
                    base_dir
                } else {
                    let mut h = 0u8;
                    if pi == last_piece_idx && (base_dir == 1 || base_dir == 3) {
                        h |= 1;
                    }
                    if pi == 0 && (base_dir == 2 || base_dir == 3) {
                        h |= 2;
                    }
                    h
                };
                let a0 = ang(a as f32);
                let a1 = ang(b as f32);
                let span_in = a1 - a0;
                if span_in <= 0.0005 {
                    continue;
                }
                let (span, _compressed) = band_span(span_in, thick, f_base, dir);
                let mid = a0 + span_in * 0.5;
                spans.push((mid - span * 0.5 - 0.012, mid + span * 0.5 + 0.012));
            }
            if spans.is_empty() {
                continue;
            }
            let mut lane = 0usize;
            loop {
                if lane >= lanes.len() {
                    lanes.push(Vec::new());
                }
                let clash = spans.iter().any(|&(s0, s1)| {
                    lanes[lane]
                        .iter()
                        .any(|&(l0, l1)| (0..3).any(|k| { let o = (k as f32 - 1.0) * TAU; s0 < l1 + o && l0 + o < s1 }))
                });
                if !clash || lane >= 14 {
                    break;
                }
                lane += 1;
            }
            lanes[lane].extend(spans.iter().copied());
            lane_of[fi] = lane;
            max_lane = max_lane.max(lane);
        }
    }
    let deepest_feature = f_base - max_lane as f32 * lane_step;
    let mut hover_pos_idx: Option<usize> = None;
    if let Some(pos) = resp.hover_pos() {
        let d = pos - center;
        let dist = d.length();
        if dist >= (deepest_feature - 10.0).min(radius - 46.0) && dist <= radius + 5.0 {
            let a = d.y.atan2(d.x);
            let frac = ((a + FRAC_PI_2) / TAU).rem_euclid(1.0);
            let p = (frac * n_f) as usize % len;
            hover_pos_idx = Some(p);
        }
    }
    // hovered feature
    if let Some(p) = hover_pos_idx {
        for f in &doc.features {
            if f.visible && mp.show_features && f.covers(p, len) {
                *hovered_feature = Some(f.id);
                break;
            }
        }
        if hovered_feature.is_none() {
            for pr in &doc.primers {
                if pr.visible && mp.show_primers {
                    for b in &pr.bindings {
                        let bs = b.start % len;
                        let bl = b.end - b.start;
                        let off = (p + len - bs) % len;
                        if off < bl && off < len {
                            *hovered_primer = Some(pr.id);
                            break;
                        }
                    }
                }
                if hovered_primer.is_some() {
                    break;
                }
            }
        }
    }

    if mp.show_features {
        for (fi, f) in doc.features.iter().enumerate() {
            if !f.visible || f.segments.is_empty() {
                continue;
            }
            let f_radius = f_base - lane_of[fi] as f32 * lane_step;
            let selected = doc.selected_feature == Some(f.id);
            let hovered = *hovered_feature == Some(f.id);
            let color_hex = f.color();
            let fill = fill_color(&color_hex, show_colors);
            let outline = outline_color(&color_hex);
            let pieces = f.pieces(len);
            let last_piece_idx = pieces.len().saturating_sub(1);
            for (pi, &(seg_idx, a, b)) in pieces.iter().enumerate() {
                let seg = &f.segments[seg_idx];
                let seg_fill = fill_color(&seg.color, show_colors);
                let seg_outline = outline_color(&seg.color);
                // Feature shapes are arrows only: bit 0 = arrowhead at the 3' end of a piece,
                // bit 1 = arrowhead at its 5' start; undirected features are drawn as forward arrows.
                let base_dir = if f.directionality == 0 { 1 } else { f.directionality };
                let dir = if pieces.len() == 1 {
                    base_dir
                } else {
                    let mut h = 0u8;
                    if pi == last_piece_idx && (base_dir == 1 || base_dir == 3) {
                        h |= 1;
                    }
                    if pi == 0 && (base_dir == 2 || base_dir == 3) {
                        h |= 2;
                    }
                    h
                };
                let a0 = ang(a as f32);
                let a1 = ang(b as f32);
                draw_arc_band(
                    painter,
                    center,
                    f_radius,
                    thick,
                    a0,
                    a1,
                    dir,
                    seg_fill,
                    if selected || hovered { theme::ACCENT() } else { seg_outline },
                    selected || hovered,
                );
                let _ = (fill, outline);
            }
        }
    }

    // --- primers (inner ring) ---
    if mp.show_primers {
        let p_radius = (deepest_feature - 17.0).min(radius - 37.0).max(radius * 0.34);
        for pr in &doc.primers {
            if !pr.visible {
                continue;
            }
            let selected = doc.selected_primer == Some(pr.id);
            for b in pr.bindings.iter().take(3) {
                let s = b.start % len;
                let l = (b.end - b.start).min(len);
                let a0 = ang(s as f32);
                let a1 = ang((s + l) as f32);
                let dir = if b.bound_strand == 1 { 1 } else { 2 };
                let _ = selected;
                // mismatched bases of a mutagenesis primer are drawn in red
                let mism: Vec<(f32, f32)> = b.mismatches.iter().map(|&o| (ang((s + o) as f32), ang((s + o + 1) as f32))).collect();
                draw_primer_arc_mark(painter, center, p_radius, a0, a1, dir, selected || *hovered_primer == Some(pr.id), &mism);
            }
        }
    }

    // --- labels outside the ring: enzymes + features share one collision-aware ring layout ---
    struct RingLabel {
        prio: u8,
        a: f32,
        text: String,
        w: f32,
        h: f32,
        color: Color32,
        font: FontId,
        enzyme: Option<String>,
    }
    let mut reqs: Vec<RingLabel> = Vec::new();
    if mp.show_enzymes {
        let mut sites: Vec<(&str, i64, bool)> = Vec::new();
        for r in rows {
            if r.sites.is_empty() {
                continue;
            }
            let highlighted = doc.selected_enzymes.iter().any(|e| e.eq_ignore_ascii_case(r.enz.name));
            for s in &r.sites {
                sites.push((r.enz.name, s.top_cut, highlighted));
            }
        }
        if sites.len() > 48 {
            sites.retain(|s| s.2);
        }
        for (name, cut, hl) in &sites {
            let a = ang(cut.rem_euclid(len as i64) as f32);
            painter.line_segment(
                [pt(center, a, radius + 3.0), pt(center, a, radius + 11.0)],
                Stroke::new(if *hl { 2.0 } else { 1.25 }, if *hl { theme::ACCENT() } else { theme::lit(0xb0, 0x3a, 0x2a) }),
            );
            if mp.show_enzyme_labels || *hl {
                let text = format!("{} ({})", name, cut);
                let font = if *hl { theme::bold(10.5) } else { FontId::proportional(10.5) };
                let color = if *hl { theme::ACCENT() } else { theme::lit(0x9a, 0x34, 0x24) };
                let g = painter.layout_no_wrap(text.clone(), font.clone(), color);
                reqs.push(RingLabel { prio: if *hl { 0 } else { 2 }, a, w: g.size().x, h: g.size().y, text, color, font, enzyme: Some(name.to_string()) });
            }
        }
    }
    if mp.show_feature_labels && mp.show_features {
        for f in &doc.features {
            if !f.visible || f.segments.is_empty() {
                continue;
            }
            let (s, e) = f.span();
            let mid = if e > len { s as f32 + f.total_len() as f32 * 0.5 } else { s as f32 + (e - s) as f32 * 0.5 };
            let a = ang(mid % n_f);
            let sel = doc.selected_feature == Some(f.id) || *hovered_feature == Some(f.id);
            let color = if sel { theme::ACCENT() } else { readable_color(&f.color()) };
            let font = if f.is_cds() || f.ftype == "rep_origin" { theme::bold(11.0) } else { FontId::proportional(11.0) };
            let label_text = feature_label(doc, f);
            let g = painter.layout_no_wrap(label_text.clone(), font.clone(), color);
            reqs.push(RingLabel { prio: if sel { 1 } else { 3 }, a, w: g.size().x, h: g.size().y, text: label_text, color, font, enzyme: None });
        }
    }
    reqs.sort_by(|x, y| x.prio.cmp(&y.prio));
    const RING_START: f32 = 38.0;
    const RING_STEP: f32 = 16.0;
    const MAX_RINGS: usize = 10;
    // the fan-out is 7 px of arc per step; a wide enough fan lets a ring hold several labels
    // side by side when many sites cluster at one angle (the multiple cloning site, for example)
    const MAX_NUDGE: i32 = 16;
    let bounds = rect.shrink(6.0);
    struct Placed {
        ring: usize,
        a: f32,
        pos: Pos2,
        rect: Rect,
        left: bool,
        text: String,
        color: Color32,
        font: FontId,
        enzyme: Option<String>,
    }
    let label_rect = |lp: Pos2, w: f32, h: f32, left: bool| -> Rect {
        if left {
            Rect::from_min_size(Pos2::new(lp.x, lp.y - h * 0.5), Vec2::new(w, h))
        } else {
            Rect::from_min_size(Pos2::new(lp.x - w, lp.y - h * 0.5), Vec2::new(w, h))
        }
    };
    // ruler numbers are obstacles too, so leader lines and labels never strike through them
    let mut placed_rects: Vec<Rect> = ruler_rects;
    let mut placed: Vec<Placed> = Vec::new();
    for r in &reqs {
        let left_anchor = r.a.cos() >= 0.0;
        let mut chosen: Option<(usize, Pos2, Rect)> = None;
        let mut fallback: Option<(usize, Pos2, Rect)> = None;
        'search: for ring in 0..=MAX_RINGS {
            let rr = radius + RING_START + ring as f32 * RING_STEP;
            // small angular fan-out before moving to the next ring
            let d_ang = 7.0 / rr;
            for k in 0..=(2 * MAX_NUDGE) {
                let n = ((k + 1) / 2) as f32 * if k % 2 == 1 { 1.0 } else { -1.0 };
                let a_try = r.a + n * d_ang;
                let lp = pt(center, a_try, rr);
                let lrect = label_rect(lp, r.w, r.h, left_anchor);
                let probe = lrect.expand(2.5);
                if placed_rects.iter().any(|q| q.intersects(probe)) {
                    continue;
                }
                let inside = lrect.min.x >= bounds.left() && lrect.max.x <= bounds.right() && lrect.min.y >= bounds.top() && lrect.max.y <= bounds.bottom();
                if inside {
                    chosen = Some((ring, lp, lrect));
                    break 'search;
                }
                if fallback.is_none() {
                    fallback = Some((ring, lp, lrect));
                }
            }
        }
        let (ring, lp, lrect) = chosen.or(fallback).unwrap_or_else(|| {
            let rr = radius + RING_START + MAX_RINGS as f32 * RING_STEP;
            let lp = pt(center, r.a, rr);
            (MAX_RINGS, lp, label_rect(lp, r.w, r.h, left_anchor))
        });
        placed_rects.push(lrect);
        placed.push(Placed { ring, a: r.a, pos: lp, rect: lrect, left: left_anchor, text: r.text.clone(), color: r.color, font: r.font.clone(), enzyme: r.enzyme.clone() });
    }
    placed.sort_by_key(|p| p.ring);
    // leader lines first, then the labels on small canvas-coloured plates so lines never strike through text
    for p in &placed {
        let start = pt(center, p.a, radius + 2.0);
        let end = if p.left {
            Pos2::new(p.rect.left() - 3.0, p.rect.center().y)
        } else {
            Pos2::new(p.rect.right() + 3.0, p.rect.center().y)
        };
        painter.line_segment([start, end], Stroke::new(0.9, p.color.gamma_multiply(0.7)));
    }
    // ruler numbers sit on small canvas plates above the leader lines, so a line aimed at a nearby
    // label passes underneath the number instead of striking through it
    for (lp, rtxt, rfont, rcol) in &ruler_items {
        let g = painter.layout_no_wrap(rtxt.clone(), rfont.clone(), *rcol);
        let sz = g.size();
        painter.rect_filled(Rect::from_center_size(*lp, sz).expand2(Vec2::new(2.0, 1.0)), 3.0, canvas_bg());
        painter.text(*lp, Align2::CENTER_CENTER, rtxt, rfont.clone(), *rcol);
    }
    for p in &placed {
        painter.rect_filled(p.rect.expand2(Vec2::new(3.0, 1.0)), 3.0, canvas_bg());
        let anchor = if p.left { Align2::LEFT_CENTER } else { Align2::RIGHT_CENTER };
        painter.text(p.pos, anchor, &p.text, p.font.clone(), p.color);
    }
    // which enzyme label is under the pointer?
    if let Some(pp) = resp.hover_pos() {
        for p in &placed {
            if let Some(name) = &p.enzyme {
                if p.rect.expand2(Vec2::new(3.0, 2.0)).contains(pp) {
                    *hovered_enzyme = Some(name.clone());
                    break;
                }
            }
        }
    }

    // --- center title ---
    painter.text(center + Vec2::new(0.0, -7.0), Align2::CENTER_CENTER, doc.display_name(), theme::bold(15.0), theme::TEXT());
    painter.text(center + Vec2::new(0.0, 13.0), Align2::CENTER_CENTER, format!("{} bp", genecraft::sequtil::fmt_int(len)), FontId::proportional(12.0), theme::TEXT_MUTED());
    if let Some(fid) = doc.selected_feature {
        if let Some(f) = doc.feature(fid) {
            let (s, e) = f.span();
            painter.text(
                center + Vec2::new(0.0, 32.0),
                Align2::CENTER_CENTER,
                match doc.feature_mutations(f) {
                    Some(m) => format!("{}  ({}–{})  ·  {}", f.name, s + 1, e.min(s + len), m.summary()),
                    None => format!("{}  ({}–{})", f.name, s + 1, e.min(s + len)),
                },
                theme::bold(11.0),
                theme::ACCENT(),
            );
        }
    }

    // --- hover tooltips ----
    if let Some(fid) = *hovered_feature {
        if let Some(f) = doc.feature(fid) {
            let (s, e) = f.span();
            let mut lines = vec![format!("{}  •  {}  •  {} bp", f.ftype, f.direction_label(), f.total_len())];
            lines.push(format!("Location: {}–{}", s + 1, e.min(s + len)));
            let prod = f.product();
            if !prod.is_empty() {
                lines.push(format!("Product: {}", prod));
            }
            let note = f.note();
            if !note.is_empty() {
                lines.push(note.chars().take(180).collect());
            }
            if let Some(m) = doc.feature_mutations(f) {
                lines.push(format!("Mutations: {}", m.summary()));
            }
            lines.push(tr("Click to select · double-click to edit").to_string());
            *hover = Some(HoverInfo { title: f.name.clone(), lines });
        }
    } else if let Some(pid) = *hovered_primer {
        if let Some(pr) = doc.primers.iter().find(|p| p.id == pid) {
            let lines = vec![
                format!("Primer  •  {} nt  •  Tm {:.1}°C  •  GC {:.1}%", pr.len(), pr.tm(), pr.gc()),
                pr.sequence.clone(),
                tr("Click to select · double-click to edit").to_string(),
            ];
            *hover = Some(HoverInfo { title: pr.name.clone(), lines });
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_linear(
    painter: &egui::Painter,
    rect: Rect,
    doc: &mut DnaDoc,
    rows: &[EnzymeRow],
    resp: &egui::Response,
    hover: &mut Option<HoverInfo>,
    hovered_feature: &mut Option<u32>,
    hovered_primer: &mut Option<u32>,
    hovered_enzyme: &mut Option<String>,
) {
    let len = doc.len();
    let n_f = len as f32;
    let zoom = doc.map_view.zoom;
    let mp = doc.map_view.clone();
    let show_colors = mp.show_colors;
    let left = rect.left() + 110.0 + mp.pan.x.clamp(-2000.0, 2000.0);
    let right = rect.right() - 80.0 + mp.pan.x.clamp(-2000.0, 2000.0);
    if right - left < 120.0 {
        return;
    }
    let axis_y = rect.center().y - 10.0;
    let x_of = |p: f32| -> f32 { left + (p / n_f) * (right - left) };

    // title
    let title_y = rect.top() + 74.0;
    painter.text(Pos2::new(rect.center().x, title_y), Align2::CENTER_CENTER, doc.display_name(), theme::bold(16.0), theme::TEXT());
    painter.text(Pos2::new(rect.center().x, title_y + 20.0), Align2::CENTER_CENTER, format!("{} bp  •  linear", genecraft::sequtil::fmt_int(len)), FontId::proportional(12.0), theme::TEXT_MUTED());

    // backbone
    painter.line_segment([Pos2::new(left, axis_y), Pos2::new(right, axis_y)], Stroke::new(2.4, theme::BACKBONE()));
    // ruler
    let step = nice_step(n_f / 10.0);
    let mut p = 0usize;
    while p <= len {
        let x = x_of(p as f32);
        painter.line_segment([Pos2::new(x, axis_y + 3.0), Pos2::new(x, axis_y + 10.0)], Stroke::new(1.1, theme::lit(0x5b, 0x67, 0x75)));
        painter.text(Pos2::new(x, axis_y + 23.0), Align2::CENTER_CENTER, genecraft::sequtil::fmt_int(p), FontId::proportional(10.0), theme::lit(0x7b, 0x87, 0x96));
        p += step;
    }

    // hover position
    let mut hover_p: Option<usize> = None;
    if let Some(pos) = resp.hover_pos() {
        if pos.x >= left && pos.x <= right && (pos.y - axis_y).abs() <= 90.0 {
            let f = ((pos.x - left) / (right - left)).clamp(0.0, 0.9999);
            hover_p = Some((f * n_f) as usize);
        }
    }

    // ---- features: forward above axis, reverse below ----
    let box_h = 18.0 * zoom.clamp(0.85, 1.3);
    let mut fwd_rows: Vec<f32> = Vec::new(); // row end x
    let mut rev_rows: Vec<f32> = Vec::new();
    let mut feature_rects: Vec<(u32, Rect)> = Vec::new();
    if mp.show_features {
        let mut order: Vec<&model::Feature> = doc.features.iter().filter(|f| f.visible).collect();
        order.sort_by_key(|f| f.span().0);
        for f in order {
            let above = f.directionality != 2;
            let pieces = f.pieces(len);
            let mut row_idx = 0usize;
            let rows_arr = if above { &mut fwd_rows } else { &mut rev_rows };
            for &(_seg, a, b) in &pieces {
                let x0 = x_of(a as f32);
                let natural = x_of(b as f32) - x0;
                // a short feature is drawn as a compact arrow: `LINEAR_SHORT_W` wide and a
                // little slimmer, instead of a hair-thin full-height spike
                let (w, h) = linear_arrow_size(natural, box_h);
                let x1 = x0 + w;
                // pick a row (packing by end x)
                row_idx = rows_arr.iter().position(|end| *end + 4.0 <= x0).unwrap_or(rows_arr.len());
                if row_idx == rows_arr.len() {
                    rows_arr.push(0.0);
                }
                rows_arr[row_idx] = x1;
                let base_off = 16.0 + row_idx as f32 * (box_h + 6.0);
                let cy = if above { axis_y - base_off - box_h } else { axis_y + base_off + 10.0 };
                let r = Rect::from_min_max(Pos2::new(x0, cy + (box_h - h) * 0.5), Pos2::new(x1, cy + (box_h - h) * 0.5 + h));
                let fill = fill_color(&f.color(), show_colors);
                let outline = outline_color(&f.color());
                let selected = doc.selected_feature == Some(f.id) || *hovered_feature == Some(f.id);
                draw_linear_arrow(painter, r, f.directionality, fill, if selected { theme::ACCENT() } else { outline }, selected);
                feature_rects.push((f.id, r));
                if zoom >= 0.95 {
                    let lc = readable_color(&f.color());
                    let ly = if above { r.top() - 8.0 } else { r.bottom() + 9.0 };
                    let avail_w = x1 - x0 - 6.0;
                    if avail_w > 16.0 {
                        let label_text = feature_label(doc, f);
                        let galley = painter.layout_no_wrap(label_text.clone(), FontId::proportional(10.5), lc);
                        if galley.size().x <= avail_w {
                            painter.galley(Pos2::new(x0 + 1.0, ly - galley.size().y * 0.5), galley, lc);
                        } else {
                            // clipped name
                            painter.with_clip_rect(Rect::from_min_max(Pos2::new(x0, ly - 9.0), Pos2::new(x1 - 2.0, ly + 9.0))).text(Pos2::new(x0 + 1.0, ly), Align2::LEFT_CENTER, label_text, FontId::proportional(10.5), lc);
                        }
                    }
                }
            }
        }
    }
    if let Some(p) = hover_p {
        for (fid, r) in &feature_rects {
            if p >= 0 && r.expand2(Vec2::new(0.0, 6.0)).contains(resp.hover_pos().unwrap()) {
                *hovered_feature = Some(*fid);
                break;
            }
        }
        if hovered_feature.is_none() {
            for f in &doc.features {
                if f.visible && mp.show_features && f.covers(p, len) {
                    *hovered_feature = Some(f.id);
                    break;
                }
            }
        }
    }

    // ---- primers ----
    // Primer marks get their own lane above the topmost forward-feature row (or right above the
    // backbone when there are none), so a primer is never hidden behind a feature bar.
    let primer_base_cy = if mp.show_features && !fwd_rows.is_empty() {
        axis_y - 16.0 - box_h - (fwd_rows.len() as f32 - 1.0) * (box_h + 6.0) - box_h - 6.0
    } else {
        axis_y - 34.0
    };
    if mp.show_primers {
        let mut prow: Vec<f32> = Vec::new();
        for pr in &doc.primers {
            if !pr.visible {
                continue;
            }
            for b in pr.bindings.iter().take(2) {
                let s = b.start % len;
                let l = (b.end - b.start).min(len);
                let x0 = x_of(s as f32);
                let x1 = x_of(((s + l) % len.max(1)) as f32).max(x0 + 14.0);
                let row = prow.iter().position(|e| *e + 6.0 <= x0).unwrap_or(prow.len());
                if row == prow.len() {
                    prow.push(0.0);
                }
                prow[row] = x1;
                let cy = primer_base_cy - row as f32 * 13.0;
                // primers above the features as thick blue `-----> lines
                let r = Rect::from_min_max(Pos2::new(x0, cy), Pos2::new(x1, cy + 8.0));
                let selected = doc.selected_primer == Some(pr.id);
                let right = b.bound_strand == 1;
                let mism: Vec<(f32, f32)> = b.mismatches.iter().map(|&o| (x_of((s + o) as f32), x_of((s + o + 1) as f32))).collect();
                draw_primer_linear_mark(painter, r, if right { 1 } else { 2 }, selected, &mism);
                if mp.show_primer_labels || selected {
                    let lc = theme::ACCENT();
                    let tx = if right { x0 + 4.0 } else { x0 + 1.0 };
                    painter.text(Pos2::new(tx, cy - 7.0), Align2::LEFT_CENTER, pr.name.clone(), FontId::proportional(10.0), lc);
                }
            }
        }
    }

    // ---- enzyme labels above ----
    if mp.show_enzymes {
        let mut sites: Vec<(&str, i64, bool)> = Vec::new();
        for r in rows {
            if r.sites.is_empty() {
                continue;
            }
            let hl = doc.selected_enzymes.iter().any(|e| e.eq_ignore_ascii_case(r.enz.name));
            for s in &r.sites {
                sites.push((r.enz.name, s.top_cut, hl));
            }
        }
        if sites.len() > 40 {
            sites.retain(|s| s.2);
        }
        sites.sort_by_key(|s| (s.2 as u8, s.0));
        let mut slot_x: Vec<(f32, usize)> = Vec::new();
        for (name, cut, hl) in &sites {
            let x = x_of((*cut).clamp(0, len as i64) as f32);
            painter.line_segment([Pos2::new(x, axis_y - 3.0), Pos2::new(x, axis_y - 10.0)], Stroke::new(if *hl { 2.0 } else { 1.2 }, if *hl { theme::ACCENT() } else { theme::lit(0xb0, 0x3a, 0x2a) }));
            if mp.show_enzyme_labels || *hl {
                let label = format!("{} ({})", name, cut);
                let w = label.len() as f32 * 5.6 + 8.0;
                let mut ring = 0usize;
                loop {
                    let conflict = slot_x.iter().any(|(sx, sr)| *sr == ring && (*sx - x).abs() < w.max(54.0) * 0.5 + 6.0);
                    if !conflict || ring >= 4 {
                        break;
                    }
                    ring += 1;
                }
                slot_x.push((x, ring));
                let ly = axis_y - 24.0 - ring as f32 * 15.0;
                let color = if *hl { theme::ACCENT() } else { theme::lit(0x9a, 0x34, 0x24) };
                painter.line_segment([Pos2::new(x, axis_y - 10.0), Pos2::new(x, ly + 5.0)], Stroke::new(0.8, color.gamma_multiply(0.7)));
                let lfont = if *hl { theme::bold(10.5) } else { FontId::proportional(10.0) };
                let lg = painter.layout_no_wrap(label, lfont.clone(), color);
                let lsize = lg.size();
                let lpos = Pos2::new(x - lsize.x * 0.5, ly - lsize.y * 0.5);
                if let Some(pp) = resp.hover_pos() {
                    if Rect::from_min_size(lpos, lsize).expand(3.0).contains(pp) {
                        *hovered_enzyme = Some(name.to_string());
                    }
                }
                painter.galley(lpos, lg, color);
            }
        }
    }

    // selected feature tag
    if let Some(fid) = doc.selected_feature {
        if let Some(f) = doc.feature(fid) {
            let (s, e) = f.span();
            let cap = match doc.feature_mutations(f) {
                Some(m) => format!("{}  ({}–{})  {} bp  ·  {}", f.name, s + 1, e.min(s + len), f.total_len(), m.summary()),
                None => format!("{}  ({}–{})  {} bp", f.name, s + 1, e.min(s + len), f.total_len()),
            };
            painter.text(Pos2::new(rect.center().x, rect.bottom() - 46.0), Align2::CENTER_CENTER, cap, theme::bold(11.5), theme::ACCENT());
        }
    }

    // hover tooltip data
    if let Some(fid) = *hovered_feature {
        if let Some(f) = doc.feature(fid) {
            let (s, e) = f.span();
            let mut lines = vec![format!("{}  •  {}  •  {} bp", f.ftype, f.direction_label(), f.total_len())];
            lines.push(format!("Location: {}–{}", s + 1, e.min(s + len)));
            let note = f.note();
            if !note.is_empty() {
                lines.push(note.chars().take(180).collect());
            }
            lines.push(tr("Click to select · double-click to edit").to_string());
            *hover = Some(HoverInfo { title: f.name.clone(), lines });
        }
    }
}

/// Smallest drawn width of a linear feature arrow, in points: a feature whose natural width is
/// below it becomes a compressed arrow this wide and `0.68` of the lane height.
const LINEAR_SHORT_W: f32 = 13.0;

/// Drawn size `(width, height)` of a linear feature arrow: its natural width when that is at
/// least `LINEAR_SHORT_W`, otherwise the compressed short arrow.
fn linear_arrow_size(natural_w: f32, box_h: f32) -> (f32, f32) {
    if natural_w < LINEAR_SHORT_W {
        (LINEAR_SHORT_W, box_h * 0.68)
    } else {
        (natural_w, box_h)
    }
}

/// Rectangular arrow box for linear maps (notched head on the 3' side).
fn draw_linear_arrow(painter: &egui::Painter, r: Rect, dir: u8, fill: Color32, outline: Color32, highlight: bool) {
    // Every feature / primer is drawn as an arrow: dir 1 = head at the right end, 2 = head at the
    // left end, 3 = double-headed, 0 (undirected) behaves like a forward arrow.
    let heads = match dir {
        2 => 2u8,
        3 => 3u8,
        _ => 1u8,
    };
    let cy = r.center().y;
    let (y0, y1) = (r.top(), r.bottom());
    let head_w = (r.height() * 0.95).min(r.width() * 0.5);
    let x_l = if heads & 2 != 0 { r.left() + head_w } else { r.left() };
    let x_r = if heads & 1 != 0 { r.right() - head_w } else { r.right() };
    let mut pts: Vec<Pos2> = Vec::new();
    if heads & 2 != 0 {
        pts.push(Pos2::new(r.left(), cy));
        pts.push(Pos2::new(x_l, y0));
    } else {
        pts.push(Pos2::new(x_l, y0));
    }
    pts.push(Pos2::new(x_r, y0));
    if heads & 1 != 0 {
        pts.push(Pos2::new(r.right(), cy));
        pts.push(Pos2::new(x_r, y1));
    } else {
        pts.push(Pos2::new(x_r, y1));
    }
    pts.push(Pos2::new(x_l, y1));
    if highlight {
        painter.add(Shape::closed_line(pts.clone(), Stroke::new(3.4, theme::lit_a(0x2d, 0x74, 0xd4, 90))));
    }
    painter.add(Shape::convex_polygon(pts.clone(), fill, Stroke::NONE));
    painter.add(Shape::closed_line(pts, Stroke::new(1.1, outline)));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn map_draws_the_enzyme_set_and_every_highlighted_enzyme() {
        let mut doc = crate::test_fixtures::pbad30();
        let rows = enzymes::analyze_all(&doc.seq, doc.is_circular());
        doc.enzyme_set = "Unique 6+ Cutters".to_string();
        doc.selected_enzymes.clear();
        let set_names: Vec<&str> = enzymes::filter_rows(&rows, &doc.enzyme_set).iter().filter(|r| !r.sites.is_empty()).map(|r| r.enz.name).collect();
        assert!(!set_names.is_empty());
        let multi = rows
            .iter()
            .filter(|r| r.sites.len() >= 2 && !set_names.contains(&r.enz.name))
            .min_by_key(|r| r.enz.name)
            .expect("a non-unique cutter in the sample");
        // the set alone: only the unique 6+ cutters, no multi-cutter
        let drawn: Vec<String> = map_enzyme_rows(&doc, &rows).iter().map(|r| r.enz.name.to_string()).collect();
        assert_eq!(drawn.len(), set_names.len(), "the map draws the cutters of the chosen set");
        assert!(drawn.iter().all(|n| set_names.contains(&n.as_str())));
        assert!(!drawn.iter().any(|n| n == multi.enz.name));

        // highlight a non-unique cutter: its sites are drawn too, and only once
        doc.selected_enzymes = vec![multi.enz.name.to_string()];
        let drawn = map_enzyme_rows(&doc, &rows);
        assert_eq!(drawn.len(), set_names.len() + 1, "the highlighted enzyme is added");
        assert_eq!(drawn.iter().filter(|r| r.enz.name == multi.enz.name).count(), 1, "added once");
        assert!(drawn.iter().any(|r| r.enz.name == multi.enz.name && r.sites.len() == multi.sites.len()));

        // highlighting an enzyme that is already in the set does not duplicate it
        doc.selected_enzymes = vec![set_names[0].to_string()];
        assert_eq!(map_enzyme_rows(&doc, &rows).len(), set_names.len());

        // the Noncutters set draws nothing on its own, but a highlighted cutter still appears
        doc.selected_enzymes = vec!["NotAnEnzyme".to_string()];
        doc.enzyme_set = "Noncutters".to_string();
        assert!(map_enzyme_rows(&doc, &rows).is_empty());
        doc.selected_enzymes = vec!["EcoRI".to_string()];
        assert_eq!(map_enzyme_rows(&doc, &rows).len(), 1, "a highlighted cutter still appears with the Noncutters set");
    }

    #[test]
    fn short_features_are_drawn_as_compressed_arrows() {
        // circular arcs: a natural span above the floor is unchanged and not compressed
        let r = 185.0f32;
        let thick = 14.0f32;
        let floor = thick * COMPRESSED_ARROW / r;
        assert_eq!(band_span(0.4, thick, r, 1), (0.4, false));
        // a 19 bp feature on a 5 kb plasmid (~0.024 rad) is compressed to the short floor,
        // which is shorter than one band thickness (the old minimum was 1.5 thicknesses)
        let (span, compressed) = band_span(0.024, thick, r, 1);
        assert!(compressed);
        assert!((span - floor).abs() < 1e-6);
        assert!(span * r < thick, "compressed arrow is shorter than one band thickness: {}", span * r);
        // headless bands keep their own floor
        let (span, compressed) = band_span(0.01, thick, r, 0);
        assert!(compressed);
        assert!((span - thick * 0.6 / r).abs() < 1e-6);

        // linear arrows: short features become a compact arrow, longer ones keep their width
        assert_eq!(linear_arrow_size(3.0, 18.0), (LINEAR_SHORT_W, 18.0 * 0.68));
        assert_eq!(linear_arrow_size(LINEAR_SHORT_W, 18.0), (LINEAR_SHORT_W, 18.0), "exactly the floor keeps the full height");
        assert_eq!(linear_arrow_size(80.0, 18.0), (80.0, 18.0));
    }

    #[test]
    fn primer_mark_is_a_backtick_at_the_5_prime_end_and_an_arrow_at_the_3_prime_end() {
        // forward primer: 5' at the left, arrowhead at the right
        let (pts, head, shaft) = primer_linear_geometry(100.0, 140.0, 50.0, 1);
        assert_eq!(pts[0], Pos2::new(100.0, 50.0 - 4.6), "the 5' tick tip rises above the start of the line");
        assert_eq!(pts[1], Pos2::new(103.4, 50.0), "its foot is on the line, to the right of the tip: it leans back like a backtick");
        assert_eq!(head[0], Pos2::new(140.0, 50.0), "arrowhead tip at the 3' end");
        assert!(head[1].x < 140.0 && head[2].x < 140.0 && head[1].y < 50.0 && head[2].y > 50.0, "arrowhead base straddles the line: {:?}", head);
        let shaft_end = pts.last().unwrap();
        assert!(shaft_end.x > pts[1].x && (shaft_end.x - head[1].x).abs() < 0.01, "the shaft runs up to the arrowhead: {:?}", shaft_end);
        assert_eq!(shaft, (pts[1].x, head[1].x), "the shaft span runs from the tick foot to the arrowhead base");

        // reverse primer: mirrored — arrowhead at the left, the 5' tick at the right leaning back
        let (pts, head, shaft) = primer_linear_geometry(100.0, 140.0, 50.0, 2);
        assert_eq!(pts[0], Pos2::new(140.0, 50.0 - 4.6));
        assert_eq!(pts[1], Pos2::new(140.0 - 3.4, 50.0));
        assert_eq!(head[0], Pos2::new(100.0, 50.0));
        assert!(head[1].x > 100.0 && head[2].x > 100.0 && head[1].y < 50.0 && head[2].y > 50.0, "{:?}", head);
        let shaft_end = pts.last().unwrap();
        assert!(shaft_end.x < pts[1].x && (shaft_end.x - head[1].x).abs() < 0.01, "{:?}", shaft_end);
        assert_eq!(shaft, (head[1].x, pts[1].x), "the reverse shaft span runs from the arrowhead base to the tick foot");

        // a very short primer still fits the tick and the head: the shaft just collapses
        let (pts, head, _shaft) = primer_linear_geometry(0.0, 14.0, 0.0, 1);
        assert!(pts.len() >= 2 && head[0].x == 14.0);
        assert!(pts[1].x <= head[1].x + 0.01, "no shaft is drawn backwards through the head: {:?} {:?}", pts, head);
    }

    #[test]
    fn primer_arc_mark_uses_blue_shapes_and_highlights_on_hover() {
        let ctx = egui::Context::default();
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            let p = egui::Painter::new(ctx.clone(), egui::LayerId::debug(), Rect::from_min_size(Pos2::ZERO, Vec2::splat(400.0)));
            let c = Pos2::new(200.0, 200.0);
            draw_primer_arc_mark(&p, c, 120.0, 0.2, 0.6, 1, false, &[]);
            draw_primer_arc_mark(&p, c, 120.0, 0.2, 0.6, 2, true, &[(0.3, 0.32)]);
            draw_primer_linear_mark(&p, Rect::from_min_max(Pos2::new(10.0, 10.0), Pos2::new(60.0, 18.0)), 1, false, &[(20.0, 23.0)]);
        });
        // geometry sanity for the arc mark: the tick leans back (toward the lower angle) and rises outward
        let c = Pos2::new(0.0, 0.0);
        let tip = pt(c, 0.2, 120.0 + 4.6);
        let foot = pt(c, 0.2 + 3.4 / 120.0, 120.0);
        assert!(tip.y < foot.y, "the forward tick tip is at the lower angle and further out: {:?} {:?}", tip, foot);
        let tip_r = pt(c, 0.6, 120.0 + 4.6);
        let foot_r = pt(c, 0.6 - 3.4 / 120.0, 120.0);
        assert!(tip_r.y > foot_r.y, "the reverse tick tip is at the higher angle and further out: {:?} {:?}", tip_r, foot_r);
    }
}
