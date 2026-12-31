//! Sequence view: bases, rulers, translations, restriction sites, feature and primer bands.

use genecraft::i18n::{t as tr, tf};
use super::map_view::{outline_color, readable_color};
use super::theme;
use super::Action;
use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, Sense, Shape, Stroke, Ui, Vec2};
use genecraft::enzymes::{self, EnzymeRow};
use genecraft::model::{self, DnaDoc};
use genecraft::sequtil;

#[derive(Clone)]
struct TransLetter {
    pos: usize,
    aa: char,
    fid: u32,
}

#[derive(Clone)]
struct BandDraw {
    fid: u32,
    a: usize,
    b: usize,
    row: usize,
    dir: u8, // arrowhead bit mask on this piece: bit 0 = right (3') end, bit 1 = left (5') start
    color: String,
    name: String,
}

#[derive(Clone)]
struct PBand {
    pid: u32,
    a: usize,
    b: usize,
    row: usize,
    dir: u8,
    name: String,
}

struct LineInfo {
    ls: usize,
    le: usize,
    y: f32,
    h: f32,
    ruler_h: f32,
    base_h: f32,
    comp_h: f32,
    trans_h: f32,
    band_h: f32,
    primer_h: f32,
    n_trans: usize,
    n_bands: usize,
    n_pbands: usize,
    bands: Vec<BandDraw>,
    pbands: Vec<PBand>,
    trans_fids: Vec<u32>,
}

struct SiteRef {
    name: &'static str,
    start: usize,
    end: usize,
    cut: i64,
    highlight: bool,
}

struct Layout {
    bpr: usize,
    char_w: f32,
    group_gap: f32,
    base_font: f32,
    left_pad: f32,
    lines: Vec<LineInfo>,
    total_h: f32,
    trans: Vec<TransLetter>,
    sites: Vec<SiteRef>,
    find_len: usize,
}

impl Layout {
    fn x_of(&self, col: usize) -> f32 {
        col as f32 * self.char_w + (col / 10) as f32 * self.group_gap
    }
    fn width_of(&self, cols: usize) -> f32 {
        if cols == 0 {
            0.0
        } else {
            self.x_of(cols - 1) + self.char_w
        }
    }
}

/// Maps between document coordinates (top strand, as stored) and the coordinates shown in the
/// sequence view. When the reverse-complement display is on, view column `v` shows the base at
/// document position `len - 1 - v`.
struct ViewMap {
    rc: bool,
    len: usize,
    rc_seq: Vec<u8>,
}

impl ViewMap {
    fn new(doc: &DnaDoc) -> Self {
        let len = doc.len();
        let rc = doc.seq_show_rc && len > 0;
        let rc_seq = if rc { sequtil::revcomp(&doc.seq) } else { Vec::new() };
        ViewMap { rc, len, rc_seq }
    }
    #[inline]
    fn to_doc(&self, v: usize) -> usize {
        if self.rc {
            self.len.saturating_sub(1).saturating_sub(v.min(self.len.saturating_sub(1)))
        } else {
            v
        }
    }
    #[inline]
    fn to_view(&self, d: usize) -> usize {
        if self.rc && self.len > 0 {
            self.len - 1 - d.min(self.len - 1)
        } else {
            d
        }
    }
    /// Map a half-open interval [a, b) to view coordinates (endpoints, so b may equal len).
    fn iv_to_view(&self, a: usize, b: usize) -> (usize, usize) {
        let (a, b) = (a.min(self.len), b.min(self.len));
        if self.rc {
            (self.len - b, self.len - a)
        } else {
            (a, b)
        }
    }
    fn seq<'a>(&'a self, doc: &'a DnaDoc) -> &'a [u8] {
        if self.rc {
            &self.rc_seq
        } else {
            &doc.seq
        }
    }
}

fn build_layout(doc: &DnaDoc, rows: &[EnzymeRow], base_font: f32, vm: &ViewMap, avail_w: f32) -> Layout {
    let len = doc.len();
    let rc = vm.rc;
    let char_w = base_font * 0.62;
    let group_gap = char_w * 0.85;
    let left_pad = 74.0;
    // Bases per row: rows are multiples of 10 (the ruler ticks every 10 bases) and 60 is the
    // default; the count steps down while zooming in or narrowing the window so a row never
    // exceeds the visible sequence area.
    let row_width = |cols: usize| -> f32 { left_pad + cols as f32 * char_w + (cols.saturating_sub(1) / 10) as f32 * group_gap };
    let mut bpr: usize = 60;
    while bpr > 10 && row_width(bpr) > avail_w {
        bpr -= 10;
    }
    // extremely narrow areas: keep shrinking one base at a time so the row still fits
    while bpr > 4 && row_width(bpr) > avail_w {
        bpr -= 1;
    }

    // ---- translation letters ----
    let mut trans: Vec<TransLetter> = Vec::new();
    if doc.map_view.show_translations {
        for f in &doc.features {
            if !f.visible || !f.is_cds() {
                continue;
            }
            let tr = match f.translation() {
                Some(t) => t,
                None => continue,
            };
            if tr.is_empty() {
                continue;
            }
            // positions in feature order (linear along segments / pieces)
            let mut positions: Vec<usize> = Vec::new();
            for seg in &f.segments {
                for (a, b) in sequtil::range_pieces(seg.start, seg.end, len) {
                    for p in a..b {
                        positions.push(p);
                    }
                }
            }
            let l = positions.len();
            if l < 3 {
                continue;
            }
            let skip = f
                .qualifier("codon_start")
                .and_then(|v| v.trim().parse::<usize>().ok())
                .unwrap_or(1)
                .saturating_sub(1);
            let max_codons = (l - skip.min(l)) / 3;
            let chars: Vec<char> = tr.chars().collect();
            for k in 0..max_codons.min(chars.len()) {
                let aa = chars[k];
                let center_local = if f.directionality == 2 {
                    // codon k sits at feature-order indices [l - 3k - 3, l - 3k)
                    l as isize - 3 * k as isize - skip as isize - 2
                } else {
                    3 * k as isize + skip as isize + 1
                };
                if center_local >= 0 && (center_local as usize) < l {
                    let tp = positions[center_local as usize];
                    trans.push(TransLetter {
                        pos: if rc { len.saturating_sub(1 + tp) } else { tp },
                        aa,
                        fid: f.id,
                    });
                }
            }
        }
    }

    // ---- restriction sites to show ----
    let mut sites: Vec<SiteRef> = Vec::new();
    if doc.map_view.show_enzymes {
        let mut add_sites = |row: &EnzymeRow, hl: bool| {
            for s in &row.sites {
                let st = s.pos;
                let en = st + row.enz.site_len();
                sites.push(SiteRef {
                    name: row.enz.name,
                    start: st,
                    end: en,
                    cut: s.top_cut + 1,
                    highlight: hl,
                });
            }
        };
        for row in rows {
            let hl = doc.selected_enzymes.iter().any(|e| e.eq_ignore_ascii_case(row.enz.name));
            if hl {
                add_sites(row, true);
            }
        }
        if doc.seq_show_all_sites {
            for row in rows {
                if !row.sites.is_empty() && row.sites.len() <= 4 {
                    add_sites(row, false);
                }
            }
        }
        if rc {
            for s in sites.iter_mut() {
                let (ns, ne) = vm.iv_to_view(s.start, s.end);
                s.start = ns;
                s.end = ne;
                // s.cut was top_cut + 1 on the top strand; mirror the cut coordinate
                s.cut = len as i64 - (s.cut - 1);
            }
        }
        const MAX_SITES: usize = 400;
        if sites.len() > MAX_SITES {
            // too many to draw: keep the highlighted enzymes' sites first, then fill by position
            sites.sort_by_key(|s| (!s.highlight, s.start, s.end));
            sites.truncate(MAX_SITES);
        } else {
            sites.sort_by_key(|s| (s.start, s.end));
        }
    }

    let find_len = sequtil::clean_seq_text(&doc.find_text).len();

    // ---- lines ----
    let n_lines = (len + bpr - 1) / bpr;
    let mut lines: Vec<LineInfo> = Vec::with_capacity(n_lines);
    let ruler_h = 15.0;
    let base_h = base_font * 1.5 + 3.0;
    let comp_h = if base_font >= 15.0 && !doc.is_ss() { base_font * 1.2 + 1.0 } else { 0.0 };
    let trans_h = if doc.map_view.show_translations && !trans.is_empty() { base_font * 1.12 + 2.0 } else { 0.0 };
    let band_h = if doc.map_view.show_features { 22.0 } else { 0.0 };
    let primer_h = if doc.map_view.show_primers { 16.0 } else { 0.0 };
    let mut y = 4.0f32;

    // precompute pieces for features (seg index, start, end) in view coordinates, left to right
    let feature_pieces: Vec<(u32, Vec<(usize, usize, usize)>)> = doc
        .features
        .iter()
        .filter(|f| f.visible)
        .map(|f| {
            let mut pieces: Vec<(usize, usize, usize)> = f
                .pieces(len)
                .into_iter()
                .map(|(seg_idx, a, b)| {
                    let (va, vb) = vm.iv_to_view(a, b);
                    (seg_idx, va, vb)
                })
                .collect();
            pieces.sort_by_key(|p| p.1);
            (f.id, pieces)
        })
        .collect();

    for li in 0..n_lines {
        let ls = li * bpr;
        let le = (ls + bpr).min(len);
        // translation rows relevant to this line
        let mut trans_fids: Vec<u32> = Vec::new();
        if trans_h > 0.0 {
            for t in &trans {
                if t.pos >= ls && t.pos < le && !trans_fids.contains(&t.fid) {
                    trans_fids.push(t.fid);
                }
            }
        }
        // feature bands
        let mut bands: Vec<BandDraw> = Vec::new();
        let mut row_ends: Vec<usize> = Vec::new();
        if doc.map_view.show_features {
            for f in &doc.features {
                if !f.visible {
                    continue;
                }
                let pieces = match feature_pieces.iter().find(|(id, _)| *id == f.id) {
                    Some((_, p)) => p,
                    None => continue,
                };
                let last = pieces.len().saturating_sub(1);
                // on the reverse-complement display a forward feature points left and vice versa
                let vdir = if rc {
                    match f.directionality {
                        1 => 2,
                        2 => 1,
                        d => d,
                    }
                } else {
                    f.directionality
                };
                for (pi, &(seg_idx, a, b)) in pieces.iter().enumerate() {
                    if b <= ls || a >= le {
                        continue;
                    }
                    let ca = a.max(ls);
                    let cb = b.min(le);
                    // Feature bands are arrows only: bit 0 = arrowhead at the right (3') end of this
                    // piece, bit 1 = arrowhead at its left (5') start; undirected features behave
                    // like forward arrows. Pieces cut by a line break or the origin keep their body.
                    let base_dir = if vdir == 0 { 1 } else { vdir };
                    let mut dir = 0u8;
                    if (base_dir == 1 || base_dir == 3) && pi == last && b == cb {
                        dir |= 1;
                    }
                    if (base_dir == 2 || base_dir == 3) && pi == 0 && a == ca {
                        dir |= 2;
                    }
                    let color = f.segments.get(seg_idx).map(|s| s.color.clone()).unwrap_or_else(|| f.color());
                    // find a row without overlap
                    let mut row = 0usize;
                    loop {
                        if row >= row_ends.len() {
                            row_ends.push(0);
                            break;
                        }
                        if row_ends[row] <= ca {
                            break;
                        }
                        row += 1;
                    }
                    row_ends[row] = cb;
                    let name = match doc.feature_mutations(f) {
                        Some(m) => format!("{}  {}", f.name, m.short_label()),
                        None => f.name.clone(),
                    };
                    bands.push(BandDraw {
                        fid: f.id,
                        a: ca,
                        b: cb,
                        row,
                        dir,
                        color,
                        name,
                    });
                }
            }
        }
        // primer bands
        let mut pbands: Vec<PBand> = Vec::new();
        let mut prow_ends: Vec<usize> = Vec::new();
        if doc.map_view.show_primers {
            for pr in &doc.primers {
                if !pr.visible {
                    continue;
                }
                for b in &pr.bindings {
                    let a = b.start % len.max(1);
                    let bl = (b.end - b.start).min(len);
                    // split wrapping binding into two pieces
                    let mut pieces: Vec<(usize, usize)> = Vec::new();
                    if a + bl <= len {
                        pieces.push((a, a + bl));
                    } else {
                        pieces.push((a, len));
                        pieces.push((0, a + bl - len));
                    }
                    if rc {
                        pieces = pieces.into_iter().map(|(pa, pb)| vm.iv_to_view(pa, pb)).collect();
                        pieces.sort_by_key(|p| p.0);
                    }
                    let last = pieces.len().saturating_sub(1);
                    // a forward binding arrow points left on the reverse-complement display
                    let vstrand = if rc { 1 - b.bound_strand.min(1) } else { b.bound_strand };
                    for (pi, &(pa, pb)) in pieces.iter().enumerate() {
                        if pb <= ls || pa >= le {
                            continue;
                        }
                        let ca = pa.max(ls);
                        let cb = pb.min(le);
                        // heads bit mask: bit 0 = arrowhead at the right end, bit 1 = at the left start
                        let mut dir = 0u8;
                        if vstrand == 1 && pi == last && pb == cb {
                            dir |= 1;
                        }
                        if vstrand == 0 && pi == 0 && pa == ca {
                            dir |= 2;
                        }
                        let mut row = 0usize;
                        loop {
                            if row >= prow_ends.len() {
                                prow_ends.push(0);
                                break;
                            }
                            if prow_ends[row] <= ca {
                                break;
                            }
                            row += 1;
                        }
                        prow_ends[row] = cb;
                        pbands.push(PBand {
                            pid: pr.id,
                            a: ca,
                            b: cb,
                            row,
                            dir,
                            name: pr.name.clone(),
                        });
                    }
                }
            }
        }
        let n_trans = trans_fids.len();
        let n_bands = row_ends.len();
        let n_pbands = prow_ends.len();
        let h = ruler_h + base_h + comp_h + n_trans as f32 * trans_h + n_bands as f32 * band_h + n_pbands as f32 * primer_h + 10.0;
        lines.push(LineInfo {
            ls,
            le,
            y,
            h,
            ruler_h,
            base_h,
            comp_h,
            trans_h,
            band_h,
            primer_h,
            n_trans,
            n_bands,
            n_pbands,
            bands,
            pbands,
            trans_fids,
        });
        y += h;
    }

    Layout {
        bpr,
        char_w,
        group_gap,
        base_font,
        left_pad,
        lines,
        total_h: y + 56.0,
        trans,
        sites,
        find_len,
    }
}

/// What the right-click landed on in the sequence view.
#[derive(Clone, Copy)]
enum SeqCtx {
    None,
    Base(usize),
    Feature(u32),
    Primer(u32),
}

pub fn show(ui: &mut Ui, doc: &mut DnaDoc, rows: &[EnzymeRow], actions: &mut Vec<Action>) {
    let full = ui.available_rect_before_wrap();
    let base_font = (13.0 * doc.zoom).clamp(8.5, 26.0);
    let vm = ViewMap::new(doc);
    // Leave room for the vertical scroll bar so every row fits the visible sequence area.
    let avail_w = (full.width() - 22.0).max(120.0);
    let layout = build_layout(doc, rows, base_font, &vm, avail_w);
    let len = doc.len();

    // ================= overview strip =================
    let ov_rect = Rect::from_min_size(full.min, Vec2::new(full.width(), 40.0));
    let ov_resp = ui.interact(ov_rect, ui.id().with("seq_overview"), Sense::click());
    {
        let p = ui.painter_at(ov_rect);
        p.rect_filled(ov_rect, 0.0, theme::BG_TOOLBAR());
        let strip = Rect::from_min_max(Pos2::new(ov_rect.left() + 14.0, ov_rect.top() + 9.0), Pos2::new(ov_rect.right() - 14.0, ov_rect.bottom() - 9.0));
        p.rect_filled(strip, 5.0, theme::lit(255, 255, 255));
        p.rect_stroke(strip, 5.0, Stroke::new(1.0, theme::BORDER()), egui::StrokeKind::Inside);
        if len > 0 {
            // overview geometry works in view coordinates so the strip mirrors with the sequence
            let xv = |v: usize| -> f32 { strip.left() + (v as f32 / len as f32) * strip.width() };
            let x_of = |pos: usize| -> f32 { xv(vm.to_view(pos)) };
            let xo = |a: usize, b: usize| -> (f32, f32) {
                let (va, vb) = vm.iv_to_view(a, b);
                (xv(va), xv(vb))
            };
            let cy = strip.center().y;
            p.line_segment([Pos2::new(strip.left() + 2.0, cy), Pos2::new(strip.right() - 2.0, cy)], Stroke::new(1.6, theme::BACKBONE().gamma_multiply(0.6)));
            // features
            if doc.map_view.show_features {
                for f in &doc.features {
                    if !f.visible {
                        continue;
                    }
                    for (seg_idx, a, b) in f.pieces(len) {
                        let (x0, x1) = xo(a, b);
                        let x1 = x1.max(x0 + 1.5);
                        let seg = &f.segments[seg_idx];
                        let fill = if doc.map_view.show_colors { theme::cb(model::parse_hex_color(&seg.color)) } else { theme::lit(0xb6, 0xc6, 0xd8) };
                        let r = Rect::from_min_max(Pos2::new(x0, cy - 5.0), Pos2::new(x1, cy + 5.0));
                        p.rect_filled(r, 1.5, fill);
                        p.rect_stroke(r, 1.5, Stroke::new(0.8, outline_color(&seg.color)), egui::StrokeKind::Inside);
                    }
                }
            }
            if doc.map_view.show_primers {
                for pr in &doc.primers {
                    if !pr.visible {
                        continue;
                    }
                    for b in pr.bindings.iter().take(2) {
                        let bs = b.start % len;
                        let (x, _) = xo(bs, (bs + 1).min(len));
                        p.line_segment([Pos2::new(x, cy - 9.0), Pos2::new(x, cy + 9.0)], Stroke::new(1.8, theme::PURPLE()));
                    }
                }
            }
            // find hits
            if layout.find_len > 0 {
                for &hpos in &doc.find_hits {
                    let hs = hpos % len;
                    let (x0, x1) = xo(hs, (hs + layout.find_len).min(len));
                    let x1 = x1.max(x0 + 3.0);
                    p.rect_filled(Rect::from_min_max(Pos2::new(x0, cy - 10.0), Pos2::new(x1, cy + 10.0)), 2.0, theme::lit_a(0xfc, 0xc4, 0x19, 170));
                }
            }
            // selection
            if let Some((s, e)) = doc.selection {
                let (x0, x1) = xo(s.min(len), e.min(len));
                let x1 = x1.max(x0 + 2.0);
                p.rect_filled(Rect::from_min_max(Pos2::new(x0, cy - 11.0), Pos2::new(x1, cy + 11.0)), 2.0, theme::lit_a(0x2d, 0x74, 0xd4, 120));
            }
        }
        let (caption, cap_col) = if vm.rc { ("Reverse complement · bottom strand 5'→3'", theme::ACCENT_DARK()) } else { ("Sequence overview", theme::TEXT_FAINT()) };
        p.text(Pos2::new(ov_rect.right() - 18.0, ov_rect.top() + 7.0), Align2::RIGHT_CENTER, caption, FontId::proportional(9.5), cap_col);
    }
    if ov_resp.clicked() {
        if let Some(pos) = ov_resp.interact_pointer_pos() {
            if len > 0 {
                let frac = ((pos.x - (ov_rect.left() + 14.0)) / (ov_rect.width() - 28.0)).clamp(0.0, 0.999);
                let v = ((frac * len as f32) as usize).min(len - 1);
                doc.seq_scroll_to = Some(vm.to_doc(v));
            }
        }
    }
    ui.allocate_rect(ov_rect, Sense::hover());

    // ================= sequence scroll area =================
    let seq_area = Rect::from_min_max(Pos2::new(full.left(), ov_rect.bottom()), full.max);
    let mut area_ui = ui.new_child(egui::UiBuilder::new().max_rect(seq_area).layout(egui::Layout::top_down(egui::Align::Min)));
    let anchor_id = egui::Id::new("seq_drag_anchor");
    let scroll_out = egui::ScrollArea::vertical()
        .id_salt("seq_scroll")
        .auto_shrink([false, false])
        .show_viewport(&mut area_ui, |ui, viewport| {
            let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), layout.total_h.max(1.0)), Sense::click_and_drag());
            let painter = ui.painter_at(ui.clip_rect());
            let base_x = rect.left() + layout.left_pad;
            let content_top = rect.top();
            let content_bottom = rect.top() + layout.total_h;

            // scroll into view request
            if let Some(target) = doc.seq_scroll_to.take() {
                let tv = vm.to_view(target);
                let li = (tv / layout.bpr).min(layout.lines.len().saturating_sub(1));
                if let Some(line) = layout.lines.get(li) {
                    let y = content_top + line.y;
                    ui.scroll_to_rect(Rect::from_min_size(Pos2::new(rect.left(), y - 80.0), Vec2::new(10.0, 100.0)), Some(egui::Align::Center));
                }
            }

            let pointer = resp.hover_pos().or_else(|| resp.interact_pointer_pos());
            // locate line & base under pointer
            let mut hover_line: Option<usize> = None;
            let mut hover_pos: Option<usize> = None;
            if let Some(p) = pointer {
                let cy = p.y - content_top;
                for (i, line) in layout.lines.iter().enumerate() {
                    if cy >= line.y && cy < line.y + line.h {
                        hover_line = Some(i);
                        // base column from x
                        let lx = p.x - base_x;
                        if lx >= -layout.char_w * 0.5 && lx < layout.width_of(line.le - line.ls) + layout.char_w {
                            let mut best = 0usize;
                            let mut best_d = f32::MAX;
                            let ncols = line.le - line.ls;
                            for c in 0..ncols {
                                let cx = layout.x_of(c) + layout.char_w * 0.5;
                                let d = (cx - lx).abs();
                                if d < best_d {
                                    best_d = d;
                                    best = c;
                                }
                            }
                            if best_d <= layout.char_w * 0.75 {
                                hover_pos = Some((line.ls + best).min(len.saturating_sub(1)));
                            }
                        }
                        break;
                    }
                }
            }

            // The column under the pointer is a view position; convert it to a document position
            // (they differ when the reverse complement is displayed). Selections, drag anchors and
            // tooltips all work in document coordinates.
            let hover_v: Option<usize> = hover_pos;
            let hover_pos: Option<usize> = hover_v.map(|v| vm.to_doc(v));

            // ---- input handling ----
            let mut click_band: Option<(u32, bool)> = None; // (feature id, double)
            let mut click_pband: Option<(u32, bool)> = None;
            if let Some(p) = pointer {
                if let Some(li) = hover_line {
                    let line = &layout.lines[li];
                    let cy = p.y - content_top;
                    // bands hit test
                    let bands_y0 = line.y + line.ruler_h + line.base_h + line.comp_h + line.n_trans as f32 * line.trans_h;
                    if cy >= bands_y0 && cy < bands_y0 + line.n_bands as f32 * line.band_h {
                        let row = ((cy - bands_y0) / line.band_h) as usize;
                        let lx = p.x - base_x;
                        for b in &line.bands {
                            if b.row != row {
                                continue;
                            }
                            let x0 = layout.x_of(b.a - line.ls);
                            let x1 = layout.x_of(b.b - line.ls - 1) + layout.char_w;
                            if lx >= x0 - 2.0 && lx <= x1 + 2.0 {
                                click_band = Some((b.fid, resp.double_clicked()));
                            }
                        }
                    }
                    let pb_y0 = bands_y0 + line.n_bands as f32 * line.band_h;
                    if cy >= pb_y0 && cy < pb_y0 + line.n_pbands as f32 * line.primer_h && click_band.is_none() {
                        let row = ((cy - pb_y0) / line.primer_h) as usize;
                        let lx = p.x - base_x;
                        for b in &line.pbands {
                            if b.row != row {
                                continue;
                            }
                            let x0 = layout.x_of(b.a - line.ls);
                            let x1 = layout.x_of(b.b - line.ls - 1) + layout.char_w;
                            if lx >= x0 - 2.0 && lx <= x1 + 2.0 {
                                click_pband = Some((b.pid, resp.double_clicked()));
                            }
                        }
                    }
                }
            }
            if resp.drag_started() || (resp.is_pointer_button_down_on() && resp.clicked()) {
                if let Some(pos) = resp.interact_pointer_pos() {
                    // anchor only when over bases region
                    if let (Some(li), Some(hp)) = (hover_line, hover_pos) {
                        let cy = pos.y - content_top;
                        let line = &layout.lines[li];
                        if cy >= line.y + line.ruler_h && cy < line.y + line.ruler_h + line.base_h + line.comp_h {
                            ui.data_mut(|d| d.insert_temp(anchor_id, hp));
                        }
                    }
                }
            }
            if resp.dragged() {
                if let (Some(anchor), Some(hp)) = (ui.data(|d| d.get_temp::<usize>(anchor_id)), hover_pos) {
                    let (s, e) = if anchor <= hp { (anchor, hp + 1) } else { (hp, anchor + 1) };
                    doc.selection = Some((s, e));
                }
            }
            if resp.clicked() {
                if let Some((fid, dbl)) = click_band {
                    doc.selected_feature = Some(fid);
                    doc.selected_primer = None;
                    if dbl {
                        actions.push(Action::EditFeature(Some(fid)));
                    }
                } else if let Some((pid, dbl)) = click_pband {
                    doc.selected_primer = Some(pid);
                    doc.selected_feature = None;
                    if dbl {
                        actions.push(Action::EditPrimer(Some(pid)));
                    }
                } else if let Some(hp) = hover_pos {
                    if let Some(li) = hover_line {
                        let cy = resp.interact_pointer_pos().map(|p| p.y - content_top).unwrap_or(0.0);
                        let line = &layout.lines[li];
                        if cy >= line.y + line.ruler_h && cy < line.y + line.ruler_h + line.base_h + line.comp_h {
                            if resp.double_clicked() {
                                // double-click selects the surrounding feature if any, else single base
                                doc.selection = Some((hp, hp + 1));
                            } else {
                                doc.selection = Some((hp, hp + 1));
                            }
                            ui.data_mut(|d| d.insert_temp(anchor_id, hp));
                        }
                    }
                }
            }

            // ---- right-click context menu ----
            // The target is captured when the right button goes down; the pointer then moves over
            // the menu, so the captured target is kept in egui temp storage while the menu is open.
            let ctx_id = egui::Id::new("seq_ctx_target");
            if resp.secondary_clicked() {
                let target = if let Some((fid, _)) = click_band {
                    doc.selected_feature = Some(fid);
                    doc.selected_primer = None;
                    SeqCtx::Feature(fid)
                } else if let Some((pid, _)) = click_pband {
                    doc.selected_primer = Some(pid);
                    doc.selected_feature = None;
                    SeqCtx::Primer(pid)
                } else if let Some(hp) = hover_pos {
                    let inside = doc.selection.map(|(s, e)| hp >= s && hp < e).unwrap_or(false);
                    if !inside {
                        doc.selection = Some((hp, hp + 1));
                        ui.data_mut(|d| d.insert_temp(anchor_id, hp));
                    }
                    SeqCtx::Base(hp)
                } else {
                    SeqCtx::None
                };
                ui.data_mut(|d| d.insert_temp(ctx_id, target));
            }
            resp.context_menu(|ui| {
                let target: SeqCtx = ui.data(|d| d.get_temp(ctx_id)).unwrap_or(SeqCtx::None);
                ui.set_min_width(208.0);
                match target {
                    SeqCtx::Feature(fid) => super::ctx_menu::feature_menu(ui, doc, fid, actions),
                    SeqCtx::Primer(pid) => super::ctx_menu::primer_menu(ui, doc, pid, actions),
                    SeqCtx::Base(hp) => {
                        let len = doc.len();
                        let sel = doc.selection.filter(|(s, e)| *e > *s && *e <= len);
                        let strand = if vm.rc { tr(" · bottom strand") } else { "" };
                        match sel {
                            Some((s, e)) if e - s > 1 => theme::menu_header(
                                ui,
                                &tf("Selection  {}–{}  ({} bp){}", &[&(s + 1).to_string(), &e.to_string(), &(e - s).to_string(), strand]),
                            ),
                            _ => theme::menu_header(ui, &tf("Base {} of {}{}", &[&(hp + 1).to_string(), &len.to_string(), strand])),
                        }
                        let has_sel = sel.is_some();
                        // new primer / feature from the dragged selection come first: the usual flow is
                        // drag-select a fragment, right-click it, then "New Primer from Selection…".
                        let sel_len = sel.map(|(s, e)| e - s).unwrap_or(0);
                        let primer_label = if sel_len > 1 {
                            tf("New Primer from Selection ({} bp)…", &[&sel_len.to_string()])
                        } else {
                            tr("New Primer…").to_string()
                        };
                        if theme::menu_item(ui, &primer_label) {
                            if sel_len > 1 {
                                actions.push(Action::NewPrimerFromSelection);
                            } else {
                                actions.push(Action::EditPrimer(None));
                            }
                        }
                        let feature_label = if sel_len > 1 {
                            tf("New Feature from Selection ({} bp)…", &[&sel_len.to_string()])
                        } else {
                            tr("New Feature…").to_string()
                        };
                        if theme::menu_item(ui, &feature_label) {
                            actions.push(Action::EditFeature(None));
                        }
                        ui.separator();
                        if theme::menu_item(ui, tr("Copy Bases")) {
                            actions.push(Action::CopySelection);
                        }
                        if theme::menu_item_enabled(ui, tr("Cut Bases"), has_sel) {
                            actions.push(Action::CutSelection);
                        }
                        if theme::menu_item(ui, tr("Paste")) {
                            actions.push(Action::PasteClipboard);
                        }
                        if theme::menu_item_enabled(ui, tr("Delete Bases"), has_sel) {
                            actions.push(Action::DeleteSelection);
                        }
                        if theme::menu_item(ui, tr("Select All")) {
                            actions.push(Action::SelectAll);
                        }
                        ui.separator();
                        if theme::menu_item(ui, tr("Insert Bases…")) {
                            actions.push(Action::InsertBasesDialog);
                        }
                        if theme::menu_item_enabled(ui, tr("Replace Selection…"), has_sel) {
                            actions.push(Action::ReplaceSelectionDialog);
                        }
                        if let Some((s, e)) = sel {
                            let text = String::from_utf8_lossy(&doc.seq[s..e]).to_string();
                            if !text.is_empty() && text.len() <= 120 {
                                let shown = if text.len() > 22 { format!("{}…", &text[..22]) } else { text.clone() };
                                if theme::menu_item(ui, &tf("Find '{}'", &[&shown])) {
                                    actions.push(Action::Find(text));
                                }
                            }
                        }
                        ui.separator();
                        if theme::menu_item(ui, tr("Zoom In")) {
                            actions.push(Action::Zoom(1.12));
                        }
                        if theme::menu_item(ui, tr("Zoom Out")) {
                            actions.push(Action::Zoom(0.89));
                        }
                        if theme::menu_item(ui, tr("Zoom 100%")) {
                            actions.push(Action::ResetZoom);
                        }
                    }
                    SeqCtx::None => super::ctx_menu::seq_bg_menu(ui, doc, actions),
                }
            });

            // ---- render visible lines ----
            let vis_min = viewport.min.y;
            let vis_max = viewport.max.y;
            // clip painter to the sequence area (not the overview strip)
            let clip = ui.clip_rect().intersect(Rect::from_min_max(Pos2::new(full.left(), ov_rect.bottom()), full.max));
            let painter = painter.with_clip_rect(clip);
            let view_seq: Vec<u8> = vm.seq(doc).to_vec();
            let view_sel: Option<(usize, usize)> = doc.selection.map(|(s, e)| vm.iv_to_view(s, e));
            let view_find: Vec<(usize, usize)> = if layout.find_len > 0 {
                doc.find_hits
                    .iter()
                    .filter_map(|&hp| {
                        let hs = hp % len.max(1);
                        let he = (hs + layout.find_len).min(len);
                        if he > hs {
                            Some(vm.iv_to_view(hs, he))
                        } else {
                            None
                        }
                    })
                    .collect()
            } else {
                Vec::new()
            };
            for (li, line) in layout.lines.iter().enumerate() {
                let ly = content_top + line.y;
                if ly + line.h < content_top + vis_min - 30.0 || ly > content_top + vis_max + 30.0 {
                    continue;
                }
                paint_line(
                    &painter,
                    &layout,
                    li,
                    line,
                    ly,
                    base_x,
                    doc,
                    &view_seq,
                    view_sel,
                    &view_find,
                    hover_v,
                    clip,
                );
            }

            // ---- hover tooltip (features or enzyme sites) ----
            if let Some(hp) = hover_pos {
                if click_band.is_none() && click_pband.is_none() {
                    if let Some(li) = hover_line {
                        let line = &layout.lines[li];
                        let cy = pointer.map(|p| p.y - content_top).unwrap_or(0.0);
                        let in_band_zone = cy >= line.y + line.ruler_h;
                        if in_band_zone {
                            if let Some(f) = doc.features.iter().find(|f| f.visible && f.covers(hp, len)) {
                                let (s, e) = f.span();
                                let mut lines = vec![format!("{}  •  {}  •  {} bp", f.ftype, f.direction_label(), f.total_len())];
                                lines.push(format!("Location: {}–{}", s + 1, e.min(s + len)));
                                let note = f.note();
                                if !note.is_empty() {
                                    lines.push(note.chars().take(200).collect());
                                }
                                if let Some(tr) = f.translation() {
                                    lines.push(format!("Translation: {}", tr.chars().take(60).collect::<String>()));
                                }
                                lines.extend(genecraft::mutations::cds_warnings(f, &doc.seq, len));
                                if let Some(v) = f.transl_table() {
                                    lines.push(tf("transl_table={} is recorded but not applied — translations use the standard genetic code (table 1)", &[v]));
                                }
                                if let Some(p) = pointer {
                                    tooltip(&painter, full, p, &f.name, &lines);
                                }
                            } else if let Some(sr) = hover_v.and_then(|hv| layout.sites.iter().find(|s| hv >= s.start && hv < s.end)) {
                                let labs = vec![format!("Recognition site  •  cut after base {}", sr.cut)];
                                if let Some(p) = pointer {
                                    tooltip(&painter, full, p, &format!("{}", sr.name), &labs);
                                }
                            }
                        }
                    }
                }
            }
        });

    // zoom overlay bottom-left over sequence (zoom controls + reverse-complement switch)
    let zoom_rect = Rect::from_min_size(Pos2::new(full.left() + 12.0, full.bottom() - 42.0), Vec2::new(452.0, 30.0));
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
                        doc.zoom = (doc.zoom * 0.88).clamp(0.65, 2.0);
                    }
                    let mut z = doc.zoom;
                    if ui.add(egui::Slider::new(&mut z, 0.65..=2.0).show_value(false)).changed() {
                        doc.zoom = z;
                    }
                    if ui.add(egui::Button::new("+").min_size(Vec2::splat(20.0))).clicked() {
                        doc.zoom = (doc.zoom * 1.14).clamp(0.65, 2.0);
                    }
                    ui.label(egui::RichText::new(format!("{:.0}%", doc.zoom * 100.0)).font(theme::bold(11.0)).color(theme::TEXT_MUTED()));
                    if ui.add(egui::Button::new(egui::RichText::new(tr("Zoom All")).size(11.5))).clicked() {
                        doc.zoom = 1.0;
                    }
                    ui.add_space(4.0);
                    let rc_btn = ui.add(
                        egui::Button::new(egui::RichText::new(tr("⇄ Reverse complement")).size(11.5)).selected(doc.seq_show_rc),
                    );
                    if rc_btn
                        .on_hover_text("Show the bottom strand 5'→3'. Drag to select a fragment and right-click it to create a reverse primer from the selection.")
                        .clicked()
                    {
                        doc.seq_show_rc = !doc.seq_show_rc;
                    }
                });
            });
    });
    let _ = scroll_out;
}

fn tooltip(painter: &egui::Painter, bounds: Rect, pointer: Pos2, title: &str, lines: &[String]) {
    let tg = painter.layout_no_wrap(title.to_string(), theme::bold(12.0), Color32::WHITE);
    let mut galleys = Vec::new();
    let mut width = tg.size().x;
    let mut height = tg.size().y + 4.0;
    galleys.push(tg);
    for l in lines {
        let g = painter.layout(l.clone(), FontId::proportional(11.0), theme::fixed(0xd7, 0xdd, 0xe5), 300.0);
        width = width.max(g.size().x);
        height += g.size().y + 3.0;
        galleys.push(g);
    }
    let pad = 9.0;
    let w = width + pad * 2.0;
    let h = height + pad * 2.0;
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
    painter.rect_filled(r, 7.0, theme::fixed(0x1f, 0x29, 0x33));
    let mut y = pos.y + pad;
    for (i, g) in galleys.into_iter().enumerate() {
        let hgt = g.size().y;
        painter.galley(Pos2::new(pos.x + pad, y), g, if i == 0 { Color32::WHITE } else { theme::fixed(0xd7, 0xdd, 0xe5) });
        y += hgt + if i == 0 { 4.0 } else { 3.0 };
    }
}

#[allow(clippy::too_many_arguments)]
#[allow(clippy::too_many_arguments)]
fn paint_line(
    painter: &egui::Painter,
    layout: &Layout,
    li: usize,
    line: &LineInfo,
    ly: f32,
    base_x: f32,
    doc: &DnaDoc,
    view_seq: &[u8],
    view_sel: Option<(usize, usize)>,
    view_find: &[(usize, usize)],
    hover_v: Option<usize>,
    clip: Rect,
) {
    // `view_seq`, `line.ls/le`, bands, sites, view_sel, view_find and hover_v are all in view
    // coordinates; with the reverse-complement display on, view column v holds doc base len-1-v.
    let seq = view_seq;
    let len = doc.len();
    let rc = doc.seq_show_rc && len > 0;
    let font_base = theme::mono(layout.base_font);
    let char_w = layout.char_w;

    // ---- ruler numbers + ticks ----
    let ruler_top = ly;
    for c in 0..(line.le - line.ls) {
        let pos = line.ls + c;
        let x = base_x + layout.x_of(c);
        // document (top-strand) 1-based number of the base in this column: counts down when flipped
        let doc_num = if rc { len - pos } else { pos + 1 };
        if doc_num % 10 == 0 {
            let cx = x + char_w * 0.5;
            painter.text(Pos2::new(cx, ruler_top + 7.0), Align2::CENTER_CENTER, format!("{}", doc_num), FontId::proportional(9.5), theme::TEXT_FAINT());
            painter.line_segment([Pos2::new(cx, ruler_top + 13.0), Pos2::new(cx, ruler_top + 16.0)], Stroke::new(1.0, theme::CANVAS_GRID()));
        }
    }
    // line start number in gutter (document numbering)
    let gutter_num = if rc { len - line.ls } else { line.ls + 1 };
    painter.text(
        Pos2::new(base_x - 10.0, ruler_top + line.ruler_h + line.base_h * 0.5),
        Align2::RIGHT_CENTER,
        format!("{}", gutter_num),
        FontId::proportional(10.0),
        theme::TEXT_FAINT(),
    );

    let base_cy = ruler_top + line.ruler_h + line.base_h * 0.5;

    // ---- highlight background: find hits, selection, site underlines ----
    for &(hs, he) in view_find {
        if he <= line.ls || hs >= line.le {
            continue;
        }
        let a = hs.max(line.ls) - line.ls;
        let b = he.min(line.le) - line.ls;
        let r = Rect::from_min_max(Pos2::new(base_x + layout.x_of(a), base_cy - layout.base_font * 0.62), Pos2::new(base_x + layout.x_of(b - 1) + char_w, base_cy + layout.base_font * 0.62));
        painter.rect_filled(r, 2.0, theme::lit(0xff, 0xe9, 0x8a));
    }
    if let Some((s, e)) = view_sel {
        let (s, e) = (s.min(len), e.min(len));
        if e > s && e > line.ls && s < line.le {
            let a = s.max(line.ls) - line.ls;
            let b = e.min(line.le) - line.ls;
            let r = Rect::from_min_max(Pos2::new(base_x + layout.x_of(a), base_cy - layout.base_font * 0.66), Pos2::new(base_x + layout.x_of(b - 1) + char_w, base_cy + layout.base_font * 0.66));
            painter.rect_filled(r, 2.0, theme::lit(0xbf, 0xdb, 0xfe));
        }
    }
    if let Some(hp) = hover_v {
        if hp >= line.ls && hp < line.le {
            let c = hp - line.ls;
            let r = Rect::from_min_max(Pos2::new(base_x + layout.x_of(c), base_cy - layout.base_font * 0.66), Pos2::new(base_x + layout.x_of(c) + char_w, base_cy + layout.base_font * 0.66));
            painter.rect_stroke(r, 2.0, Stroke::new(1.0, theme::lit_a(0x2d, 0x74, 0xd4, 110)), egui::StrokeKind::Inside);
        }
    }
    // site underlines
    for sr in &layout.sites {
        let (s, e) = (sr.start, sr.end.min(len));
        if e <= line.ls || s >= line.le {
            continue;
        }
        let a = s.max(line.ls) - line.ls;
        let b = e.min(line.le) - line.ls;
        let y = base_cy + layout.base_font * 0.62;
        let color = if sr.highlight { theme::ACCENT() } else { theme::lit(0x8f, 0xa3, 0xb8) };
        painter.line_segment([Pos2::new(base_x + layout.x_of(a), y), Pos2::new(base_x + layout.x_of(b - 1) + char_w, y)], Stroke::new(1.8, color));
        if sr.highlight && s >= line.ls && layout.base_font >= 10.5 {
            let cx = base_x + layout.x_of(((s + e) / 2).saturating_sub(line.ls)) + char_w * 0.5;
            painter.text(Pos2::new(cx, ruler_top + 7.0 + 0.0), Align2::CENTER_CENTER, sr.name, FontId::proportional(9.0), theme::ACCENT());
        }
    }

    // ---- bases ----
    for c in 0..(line.le - line.ls) {
        let pos = line.ls + c;
        let ch = seq[pos] as char;
        let x = base_x + layout.x_of(c);
        let in_site = layout.sites.iter().any(|sr| pos >= sr.start && pos < sr.end && sr.highlight);
        let in_find = view_find.iter().any(|&(hs, he)| pos >= hs && pos < he);
        let color = if in_find {
            theme::lit(0x7c, 0x4a, 0x00)
        } else if in_site {
            theme::ACCENT_DARK()
        } else {
            theme::TEXT()
        };
        let font = if in_site { theme::mono_bold(layout.base_font) } else { font_base.clone() };
        painter.text(Pos2::new(x + char_w * 0.5, base_cy), Align2::CENTER_CENTER, ch, font, color);
    }

    // ---- complement strand ----
    if line.comp_h > 0.0 {
        let comp_cy = base_cy + layout.base_font * 0.62 + line.comp_h * 0.5;
        let cfont = theme::mono(layout.base_font * 0.8);
        for c in 0..(line.le - line.ls) {
            let pos = line.ls + c;
            let ch = sequtil::complement_base(seq[pos]) as char;
            let x = base_x + layout.x_of(c);
            painter.text(Pos2::new(x + char_w * 0.5, comp_cy), Align2::CENTER_CENTER, ch, cfont.clone(), theme::lit(0x94, 0xa1, 0xb0));
        }
    }

    // ---- translations ----
    let mut y_after_bases = ruler_top + line.ruler_h + line.base_h + line.comp_h;
    if line.n_trans > 0 && line.trans_h > 0.0 {
        for (row, fid) in line.trans_fids.iter().enumerate() {
            let ty = y_after_bases + row as f32 * line.trans_h + line.trans_h * 0.5;
            let fcolor = doc.feature(*fid).map(|f| readable_color(&f.color())).unwrap_or(theme::ACCENT_DARK());
            // hairline to the left showing translation track
            painter.line_segment(
                [Pos2::new(base_x - 4.0, ty), Pos2::new(base_x + layout.width_of(line.le - line.ls) + 4.0, ty)],
                Stroke::new(0.5, theme::BORDER_SOFT()),
            );
            for t in &layout.trans {
                if t.fid != *fid || t.pos < line.ls || t.pos >= line.le {
                    continue;
                }
                let c = t.pos - line.ls;
                let x = base_x + layout.x_of(c) + char_w * 0.5;
                let color = if t.aa == '*' { theme::RED() } else { fcolor };
                painter.text(Pos2::new(x, ty), Align2::CENTER_CENTER, t.aa, theme::mono_bold((layout.base_font * 0.86).max(8.5)), color);
            }
        }
        y_after_bases += line.n_trans as f32 * line.trans_h;
    }

    // ---- feature bands ----
    let tx = layout.left_pad - 4.0; // content x offset applied below via base_x
    let _ = tx;
    for b in &line.bands {
        let cy = y_after_bases + b.row as f32 * line.band_h + line.band_h * 0.5;
        let x0 = base_x + layout.x_of(b.a - line.ls);
        let x1 = base_x + layout.x_of(b.b - line.ls - 1) + char_w;
        let r = Rect::from_min_max(Pos2::new(x0, cy - 7.5), Pos2::new(x1, cy + 7.5));
        if r.right() < clip.left() - 5.0 || r.left() > clip.right() + 5.0 {
            continue;
        }
        let selected = doc.selected_feature == Some(b.fid);
        let show_colors = doc.map_view.show_colors;
        let fill = if show_colors { theme::cb(model::parse_hex_color(&b.color)) } else { theme::lit(0xb6, 0xc6, 0xd8) };
        let outline = if selected { theme::ACCENT() } else { outline_color(&b.color) };
        draw_band(painter, r, b.dir, fill, outline, selected);
        // label
        let fg = if show_colors { model::text_on(&b.color) } else { Color32::WHITE };
        let avail = r.width() - 6.0;
        if avail >= 14.0 {
            let g = painter.layout_no_wrap(b.name.clone(), FontId::proportional(10.5), fg);
            if g.size().x <= avail {
                painter.galley(Pos2::new(r.left() + 3.0, cy - g.size().y * 0.5), g, fg);
            } else if avail > 30.0 {
                let p2 = painter.with_clip_rect(Rect::from_min_max(Pos2::new(r.left(), r.top()), Pos2::new(r.right() - 2.0, r.bottom())));
                let g = painter.layout_no_wrap(b.name.clone(), FontId::proportional(10.5), fg);
                p2.galley(Pos2::new(r.left() + 3.0, cy - g.size().y * 0.5), g, fg);
            }
        }
        // selection halo
        if selected {
            painter.rect_stroke(r.expand(2.0), 5.0, Stroke::new(2.0, theme::lit_a(0x2d, 0x74, 0xd4, 110)), egui::StrokeKind::Outside);
        }
    }
    y_after_bases += line.n_bands as f32 * line.band_h;

    // ---- primer bands ----
    for b in &line.pbands {
        let cy = y_after_bases + b.row as f32 * line.primer_h + line.primer_h * 0.5;
        let x0 = base_x + layout.x_of(b.a - line.ls);
        let x1 = base_x + layout.x_of(b.b - line.ls - 1) + char_w;
        let r = Rect::from_min_max(Pos2::new(x0, cy - 5.0), Pos2::new(x1, cy + 5.0));
        if r.right() < clip.left() - 5.0 || r.left() > clip.right() + 5.0 {
            continue;
        }
        let selected = doc.selected_primer == Some(b.pid);
        let fill = if selected { theme::ACCENT() } else { theme::PURPLE() };
        draw_band(painter, r, b.dir, fill, theme::lit(0x4a, 0x10, 0x80), selected);
        let avail = r.width() - 6.0;
        if avail >= 16.0 {
            let g = painter.layout_no_wrap(b.name.clone(), FontId::proportional(9.5), theme::on_purple());
            if g.size().x <= avail {
                painter.galley(Pos2::new(r.left() + 3.0, cy - g.size().y * 0.5), g, theme::on_purple());
            }
        }
    }
    let _ = li;
}

fn draw_band(painter: &egui::Painter, r: Rect, dir: u8, fill: Color32, outline: Color32, highlight: bool) {
    // Bands are drawn as arrows only. `dir` is a bit mask: bit 0 = arrowhead at the right end,
    // bit 1 = arrowhead at the left start, 3 = double-headed, 0 = plain body (a piece cut by a
    // line break or by the origin, continuing as a head on its neighbouring piece).
    let h = r.height();
    let cy = r.center().y;
    let hw = (h * 0.85).min(r.width() * 0.5);
    let has_left = dir & 2 != 0;
    let has_right = dir & 1 != 0;
    let x_l = if has_left { r.left() + hw } else { r.left() };
    let x_r = if has_right { r.right() - hw } else { r.right() };
    let mut pts: Vec<Pos2> = Vec::new();
    if has_left {
        pts.push(Pos2::new(r.left(), cy));
        pts.push(Pos2::new(x_l, r.top()));
    } else {
        pts.push(Pos2::new(x_l, r.top()));
    }
    pts.push(Pos2::new(x_r, r.top()));
    if has_right {
        pts.push(Pos2::new(r.right(), cy));
        pts.push(Pos2::new(x_r, r.bottom()));
    } else {
        pts.push(Pos2::new(x_r, r.bottom()));
    }
    pts.push(Pos2::new(x_l, r.bottom()));
    if highlight {
        painter.add(Shape::closed_line(pts.clone(), Stroke::new(3.2, theme::lit_a(0x2d, 0x74, 0xd4, 80))));
    }
    painter.add(Shape::convex_polygon(pts.clone(), fill, Stroke::NONE));
    painter.add(Shape::closed_line(pts, Stroke::new(1.0, outline)));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sequence_rows_fit_available_width() {
        let hero = genecraft::test_fixtures::pbad30();
        let rows: Vec<EnzymeRow> = Vec::new();
        let vm = ViewMap::new(&hero);
        for &w in &[220.0f32, 320.0, 420.0, 520.0, 700.0, 900.0, 1400.0] {
            for &zoom in &[0.65f32, 1.0, 1.3, 1.6, 2.0] {
                let base_font = (13.0 * zoom).clamp(8.5, 26.0);
                let layout = build_layout(&hero, &rows, base_font, &vm, w);
                let max_cols = layout.lines.iter().map(|l| l.le - l.ls).max().unwrap_or(0);
                let needed = layout.left_pad + layout.width_of(max_cols);
                assert!(needed <= w + 0.01, "w={} zoom={} bpr={} needed={}", w, zoom, layout.bpr, needed);
                assert!(layout.bpr % 10 == 0 || layout.bpr < 10, "bpr={} must stay a multiple of 10 unless very narrow", layout.bpr);
                assert!(layout.bpr >= 4);
            }
        }
        // a wide area at default zoom keeps the classic 60 bases per row
        let layout = build_layout(&hero, &rows, 13.0, &vm, 900.0);
        assert_eq!(layout.bpr, 60);
        assert_eq!(layout.lines.len(), (hero.len() + 59) / 60);
        // zooming in reduces the row length so the layout still fits
        let zoomed = build_layout(&hero, &rows, 26.0, &vm, 700.0);
        assert!(zoomed.bpr < 60);
        assert!(zoomed.left_pad + zoomed.width_of(zoomed.bpr) <= 700.0 + 0.01);
    }

    #[test]
    fn highlighted_non_unique_enzymes_keep_all_their_sites() {
        let doc = genecraft::test_fixtures::pbad30();
        let rows: Vec<EnzymeRow> = enzymes::analyze_all(&doc.seq, doc.is_circular());
        let vm = ViewMap::new(&doc);
        let multi = rows.iter().filter(|r| r.sites.len() >= 5).min_by_key(|r| r.enz.name).expect("an enzyme with five or more sites");
        let mut d = doc.clone();
        d.selected_enzymes = vec![multi.enz.name.to_string()];
        d.seq_show_all_sites = false;
        let layout = build_layout(&d, &rows, 13.0, &vm, 900.0);
        assert_eq!(layout.sites.iter().filter(|s| s.name == multi.enz.name).count(), multi.sites.len(), "all {} sites of the highlighted enzyme are drawn", multi.sites.len());
        assert!(layout.sites.iter().all(|s| s.name != multi.enz.name || s.highlight));
        // another multi-cutter that is not highlighted stays off the sequence
        let other = rows.iter().filter(|r| r.sites.len() >= 5 && r.enz.name != multi.enz.name).min_by_key(|r| r.enz.name).unwrap();
        assert!(layout.sites.iter().all(|s| s.name != other.enz.name));

        // past the drawing cap the highlighted sites are kept first
        let mut seq = b"GAATTC".to_vec();
        for _ in 0..420 {
            seq.extend_from_slice(b"AGCT");
        }
        seq.extend_from_slice(b"GAATTC");
        let mut big = DnaDoc::new(77, "repeats.fa", seq);
        let big_rows = enzymes::analyze_all(&big.seq, big.is_circular());
        let alu = big_rows.iter().find(|r| r.enz.name == "AluI").expect("AluI in the enzyme table");
        let eco = big_rows.iter().find(|r| r.enz.name == "EcoRI").expect("EcoRI in the enzyme table");
        assert!(alu.sites.len() > 400, "the repeat sequence has more AluI sites than the cap: {}", alu.sites.len());
        assert_eq!(eco.sites.len(), 2);
        big.selected_enzymes = vec!["AluI".to_string()];
        big.seq_show_all_sites = true;
        let vmb = ViewMap::new(&big);
        let layout = build_layout(&big, &big_rows, 13.0, &vmb, 900.0);
        assert_eq!(layout.sites.len(), 400, "capped");
        assert!(layout.sites.iter().all(|s| s.highlight && s.name == "AluI"), "the highlighted sites fill the cap before anything else");
    }
}
