//! Trace view: chromatogram of a Sanger sequencing read (SCF file) with called bases,
//! confidence bars, a position ruler, hover read-out and click/drag base selection.

use super::icons::{self, Icon};
use super::theme;
use super::Action;
use eframe::egui::{self, Align, Align2, Color32, FontId, Layout, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2};
use genecraft::model::DnaDoc;
use genecraft::trace::{self, TraceData};

/// Default number of bases shown across the canvas before the user zooms.
const DEFAULT_SPAN: f32 = 84.0;
/// Smallest number of bases that can be shown across the canvas.
const MIN_SPAN: f32 = 10.0;

/// Dye colour of channel `k` (0=A, 1=C, 2=G, 3=T). `theme::lit` mirrors the lightness
/// in dark mode so the four traces stay readable on a dark canvas.
pub fn dye_color(k: usize) -> Color32 {
    match k {
        0 => theme::lit(0x14, 0x92, 0x46), // A green
        1 => theme::lit(0x1e, 0x66, 0xdd), // C blue
        2 => theme::lit(0x24, 0x2a, 0x35), // G black
        _ => theme::lit(0xd9, 0x33, 0x2e), // T red
    }
}

pub fn base_color(b: u8) -> Color32 {
    trace::channel_of(b).map(dye_color).unwrap_or(theme::TEXT_MUTED())
}

fn effective_span(doc: &DnaDoc, trace: &TraceData) -> f32 {
    let n = trace.len() as f32;
    if doc.trace_span < 0.0 {
        n.max(1.0)
    } else if doc.trace_span == 0.0 {
        n.min(DEFAULT_SPAN).max(MIN_SPAN.min(n))
    } else {
        doc.trace_span.clamp(MIN_SPAN.min(n), n.max(1.0))
    }
}

pub fn show(ui: &mut Ui, doc: &mut DnaDoc, actions: &mut Vec<Action>) {
    let Some(trace) = doc.trace.clone() else {
        ui.add_space(70.0);
        ui.vertical_centered(|ui| {
            ui.label(egui::RichText::new("This document has no sequencing trace.").size(14.0).color(theme::TEXT_MUTED()));
            ui.add_space(4.0);
            ui.label(egui::RichText::new("Open an SCF chromatogram file (.scf) to see its peaks and base calls here.").size(12.0).color(theme::TEXT_FAINT()));
        });
        return;
    };
    let n = trace.len();
    let mut span = effective_span(doc, &trace);
    let mut start = doc.trace_start.clamp(0.0, (n as f32 - span).max(0.0));
    let mut zoom_cmd: Option<f32> = None;

    // ---- header strip -------------------------------------------------
    egui::Frame::NONE.fill(theme::BG_PANEL()).inner_margin(egui::Margin::symmetric(14, 6)).show(ui, |ui| {
        let compact = ui.available_width() < 820.0;
        ui.horizontal(|ui| {
            icons::icon(ui, Icon::Trace, 20.0, theme::ACCENT());
            ui.label(egui::RichText::new("Sanger Sequencing Trace").font(theme::bold(14.0)).color(theme::TEXT()));
            if compact {
                ui.label(egui::RichText::new(format!("{} bp", n)).size(11.5).color(theme::TEXT_MUTED()));
            } else {
                ui.label(
                    egui::RichText::new(format!("{} bp · {} samples · {:.1} samples/base", n, trace.samples, trace.avg_spacing()))
                        .size(11.5)
                        .color(theme::TEXT_MUTED()),
                );
            }
            ui.add_space(6.0);
            for k in 0..4 {
                ui.label(egui::RichText::new((trace::CHANNEL_BASES[k] as char).to_string()).font(theme::mono_bold(12.0)).color(dye_color(k)));
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.add(egui::Button::new(egui::RichText::new(if compact { "Copy" } else { "Copy Bases" }).size(11.5)).corner_radius(5).min_size(Vec2::new(0.0, 24.0))).on_hover_text("Copy the called bases to the clipboard").clicked() {
                    actions.push(Action::CopyText { text: trace.sequence_string(), label: "called bases".into() });
                }
                if ui.add(egui::Button::new(egui::RichText::new(if compact { "Fit" } else { "Fit All" }).size(11.5)).corner_radius(5).min_size(Vec2::new(0.0, 24.0))).on_hover_text("Show the whole read").clicked() {
                    doc.trace_span = -1.0;
                    doc.trace_start = 0.0;
                }
                if ui.add(egui::Button::new(egui::RichText::new("+").size(13.0)).corner_radius(5).min_size(Vec2::new(26.0, 24.0))).on_hover_text("Zoom in").clicked() {
                    zoom_cmd = Some(1.5);
                }
                if ui.add(egui::Button::new(egui::RichText::new("−").size(13.0)).corner_radius(5).min_size(Vec2::new(26.0, 24.0))).on_hover_text("Zoom out").clicked() {
                    zoom_cmd = Some(1.0 / 1.5);
                }
            });
        });
    });
    theme::hline(ui, theme::BORDER());
    if let Some(z) = zoom_cmd {
        let new_span = (span / z).clamp(MIN_SPAN.min(n as f32), n as f32);
        let center = start + span * 0.5;
        doc.trace_span = new_span;
        doc.trace_start = (center - new_span * 0.5).clamp(0.0, (n as f32 - new_span).max(0.0));
        span = new_span;
        start = doc.trace_start.clamp(0.0, (n as f32 - span).max(0.0));
    }

    // ---- canvas --------------------------------------------------------
    let avail_size = ui.available_size();
    if avail_size.x < 60.0 || avail_size.y < 80.0 {
        return;
    }
    let (full, resp) = ui.allocate_exact_size(avail_size, Sense::click_and_drag());
    let p = ui.painter_at(full);
    p.rect_filled(full, 0.0, theme::BG_PANEL());

    let inner = Rect::from_min_max(full.min + Vec2::new(14.0, 6.0), full.max - Vec2::new(14.0, 8.0));
    let letters_y = inner.top() + 11.0;
    let q_top = inner.top() + 24.0;
    let q_bottom = q_top + 9.0;
    let chart = Rect::from_min_max(Pos2::new(inner.left(), q_bottom + 8.0), Pos2::new(inner.right(), inner.bottom() - 22.0));
    let ruler_y = inner.bottom() - 14.0;
    let scroll_y = inner.bottom() - 3.0;
    let chart_w = chart.width().max(1.0);
    let chart_h = chart.height().max(1.0);
    let s_per_base = trace.avg_spacing().max(1.0);

    // subtle horizontal grid + baseline
    for frac in [0.25f32, 0.5, 0.75] {
        let y = chart.bottom() - frac * chart_h * 0.92;
        p.line_segment([Pos2::new(chart.left(), y), Pos2::new(chart.right(), y)], Stroke::new(1.0, theme::lit_a(0x80, 0x8c, 0x9c, 22)));
    }
    p.rect_filled(Rect::from_min_max(Pos2::new(chart.left(), chart.bottom() - 1.0), Pos2::new(chart.right(), chart.bottom() + 0.5)), 0.0, theme::BORDER_SOFT());

    // ---- zoom / pan input ----
    if let Some(pos) = resp.hover_pos() {
        let (zoom_delta, scroll) = ui.input(|i| (i.zoom_delta(), i.smooth_scroll_delta));
        if (zoom_delta - 1.0).abs() > 1e-3 {
            let anchor = (start + (pos.x - chart.left()) / (chart_w / span)).clamp(0.0, n as f32);
            let new_span = (span / zoom_delta).clamp(MIN_SPAN.min(n as f32), n as f32);
            // keep the base under the pointer in place
            let frac = ((pos.x - chart.left()) / chart_w).clamp(0.0, 1.0);
            start = (anchor - frac * new_span).clamp(0.0, (n as f32 - new_span).max(0.0));
            span = new_span;
            doc.trace_span = span;
            doc.trace_start = start;
        } else if scroll.x.abs() + scroll.y.abs() > 0.0 {
            let shift = (scroll.x + scroll.y) / (chart_w / span).max(0.01);
            start = (start - shift).clamp(0.0, (n as f32 - span).max(0.0));
            doc.trace_start = start;
        }
    }
    // horizontal scrollbar on the very bottom of the canvas
    let track = Rect::from_min_max(Pos2::new(inner.left(), scroll_y), Pos2::new(inner.right(), scroll_y + 6.0));
    p.rect_filled(track, 3.0, theme::BG_SOFT());
    let frac_vis = (span / n as f32).clamp(0.0, 1.0);
    if frac_vis < 0.999 {
        let thumb_w = (track.width() * frac_vis).max(28.0);
        let max_start = (n as f32 - span).max(0.01);
        let thumb_x = track.left() + (track.width() - thumb_w) * (start / max_start).clamp(0.0, 1.0);
        let thumb = Rect::from_min_size(Pos2::new(thumb_x, track.top()), Vec2::new(thumb_w, track.height()));
        let sresp = ui.interact(track.expand2(Vec2::new(0.0, 4.0)), egui::Id::new(("trace_scroll", doc.doc_id)), Sense::click_and_drag());
        if sresp.dragged() || sresp.clicked() {
            let px = sresp.interact_pointer_pos().map(|q| q.x).unwrap_or(thumb.center().x);
            let t = ((px - track.left() - thumb_w * 0.5) / (track.width() - thumb_w).max(1.0)).clamp(0.0, 1.0);
            start = t * max_start;
            doc.trace_start = start;
        }
        let active = sresp.hovered() || sresp.dragged();
        p.rect_filled(thumb, 3.0, if active { theme::ACCENT_DARK() } else { theme::lit(0x9a, 0xa8, 0xb8) });
    }

    // ---- selection by click / drag on bases ----
    if let Some(pos) = resp.interact_pointer_pos() {
        if chart.expand2(Vec2::new(0.0, 40.0)).contains(pos) && (resp.clicked() || resp.drag_started() || resp.dragged()) {
            let b = (start + (pos.x - chart.left()) / (chart_w / span)).floor().clamp(0.0, (n - 1) as f32) as usize;
            if resp.drag_started() || resp.clicked() {
                doc.selection = Some((b, b + 1));
            } else if let Some((s0, _)) = doc.selection {
                let (a, c) = if b >= s0 { (s0.min(n - 1), b + 1) } else { (b, s0 + 1) };
                doc.selection = Some((a.min(n - 1), c.min(n)));
            }
        }
    }
    let sel = doc.selection.filter(|(a, b)| b > a && *b <= n);

    // ---- geometry for drawing (after all pan / zoom changes of this frame) ----
    let px_per_base = chart_w / span;
    let s_start = start * s_per_base;
    let px_per_sample = chart_w / (span * s_per_base);
    let x_of_sample = |s: f32| -> f32 { chart.left() + (s - s_start) * px_per_sample };
    let x_of_base = |i: usize| -> f32 { chart.left() + (i as f32 + 0.5 - start) * px_per_base };
    let y_of = |v: f32| -> f32 { chart.bottom() - v.clamp(0.0, 1.0) * chart_h * 0.92 };
    let s_to_base = |x: f32| -> f32 { start + (x - chart.left()) / px_per_base };

    // ---- selection highlight ----
    if let Some((a, b)) = sel {
        let x0 = (x_of_base(a) - px_per_base * 0.5).max(chart.left());
        let x1 = (x_of_base(b.saturating_sub(1)) + px_per_base * 0.5).min(chart.right());
        if x1 > x0 {
            let r = Rect::from_min_max(Pos2::new(x0, q_top - 2.0), Pos2::new(x1, chart.bottom()));
            p.rect_filled(r, 2.0, theme::lit_a(0x3b, 0x82, 0xf6, 24));
            let rt = Rect::from_min_max(Pos2::new(x0, inner.top() + 0.0), Pos2::new(x1, q_bottom + 3.0));
            p.rect_filled(rt, 3.0, theme::ACCENT_SOFT());
        }
    }

    // ---- chromatogram traces ----
    let s_lo = (s_start - 2.0 * s_per_base).max(0.0) as usize;
    let s_hi = (((start + span) * s_per_base) + 2.0 * s_per_base).min((trace.samples - 1) as f32) as usize;
    if s_hi > s_lo {
        let step = (((s_hi - s_lo) as f32 / (chart_w * 2.0)).ceil() as usize).max(1);
        // Draw the taller-calling channels first is unnecessary: simply overlay A, C, G, T.
        for k in 0..4 {
            let mut pts: Vec<Pos2> = Vec::with_capacity(((s_hi - s_lo) / step) + 2);
            let mut s = s_lo;
            while s <= s_hi {
                pts.push(Pos2::new(x_of_sample(s as f32), y_of(trace.channels[k][s])));
                s += step;
            }
            if pts.len() >= 2 {
                p.add(egui::Shape::line(pts, Stroke::new(1.6, dye_color(k))));
            }
        }
    }

    // ---- base letters + confidence bars ----
    let b_lo = (start.floor() as isize - 1).max(0) as usize;
    let b_hi = ((start + span).ceil() as usize + 1).min(n);
    let letter_every = if px_per_base >= 8.2 { 1 } else { (10.5 / px_per_base.max(0.5)).ceil() as usize };
    for i in b_lo..b_hi {
        let xc = x_of_base(i);
        if xc < chart.left() - 2.0 || xc > chart.right() + 2.0 {
            continue;
        }
        // confidence bar
        let q = trace.quality.get(i).copied().unwrap_or(0) as f32 / 100.0;
        let bw = (px_per_base * 0.42).clamp(1.5, 5.0);
        let bh = (q * (q_bottom - q_top - 1.0)).max(1.0);
        let bc = base_color(trace.bases[i]);
        let bar = Rect::from_min_max(Pos2::new(xc - bw * 0.5, q_bottom - bh), Pos2::new(xc + bw * 0.5, q_bottom));
        p.rect_filled(bar, 1.0, if sel.map(|(a, b)| i >= a && i < b).unwrap_or(false) { bc } else { bc.gamma_multiply(0.55) });
        // base letter
        if letter_every == 1 || i % letter_every == 0 {
            let font = if sel.map(|(a, b)| i >= a && i < b).unwrap_or(false) { theme::mono_bold(13.0) } else { theme::mono_bold(12.5) };
            p.text(Pos2::new(xc, letters_y), Align2::CENTER_CENTER, (trace.bases[i] as char).to_string(), font, bc);
        }
    }

    // ---- ruler ----
    let ruler_step: usize = if px_per_base >= 5.5 { 10 } else if px_per_base >= 2.2 { 50 } else { 100 };
    let first_tick = ((start as usize) / ruler_step) * ruler_step;
    let mut tick = first_tick;
    while tick <= (start + span) as usize && tick <= n {
        let x = chart.left() + (tick as f32 - start) * px_per_base;
        if x >= chart.left() - 0.5 && x <= chart.right() + 0.5 {
            p.line_segment([Pos2::new(x, ruler_y - 4.0), Pos2::new(x, ruler_y + 1.0)], Stroke::new(1.0, theme::BORDER()));
            let label = if tick == 0 { "1".to_string() } else { tick.to_string() };
            if x + 16.0 < chart.right() {
                p.text(Pos2::new(x + 3.0, ruler_y - 6.0), Align2::LEFT_CENTER, label, FontId::proportional(9.5), theme::TEXT_FAINT());
            }
        }
        tick += ruler_step;
    }
    if trace.clipped_left > 0 || trace.clipped_right > 0 {
        let dim = theme::lit_a(0x80, 0x8c, 0x9c, 40);
        if trace.clipped_left > 0 {
            let x1 = chart.left() + (trace.clipped_left as f32 - start) * px_per_base;
            if x1 > chart.left() {
                p.rect_filled(Rect::from_min_max(Pos2::new(chart.left(), inner.top()), Pos2::new(x1.min(chart.right()), chart.bottom())), 0.0, dim);
            }
        }
        if trace.clipped_right > 0 {
            let x0 = chart.left() + ((n - trace.clipped_right) as f32 - start) * px_per_base;
            if x0 < chart.right() {
                p.rect_filled(Rect::from_min_max(Pos2::new(x0.max(chart.left()), inner.top()), Pos2::new(chart.right(), chart.bottom())), 0.0, dim);
            }
        }
    }

    // ---- hover cursor + read-out ----
    if let Some(pos) = resp.hover_pos() {
        if chart.expand2(Vec2::new(0.0, 40.0)).contains(pos) && !resp.dragged() {
            let bi = s_to_base(pos.x).floor().clamp(0.0, (n - 1) as f32) as usize;
            let xc = x_of_base(bi);
            if xc >= chart.left() && xc <= chart.right() {
                p.line_segment([Pos2::new(xc, inner.top() + 2.0), Pos2::new(xc, chart.bottom())], Stroke::new(1.0, theme::lit_a(0x3b, 0x82, 0xf6, 110)));
                p.circle_filled(Pos2::new(xc, y_of(trace.peak_height(bi))), 3.2, base_color(trace.bases[bi]));
                let info = format!(
                    "Base {} · {} · confidence {}% · peak sample {}",
                    bi + 1,
                    char::from(trace.bases[bi]),
                    trace.quality.get(bi).copied().unwrap_or(0),
                    trace.peaks.get(bi).copied().unwrap_or(0)
                );
                let font = FontId::proportional(11.0);
                let galley = p.layout_no_wrap(info, font, theme::TEXT());
                let text_pos = Pos2::new(chart.right() - galley.size().x - 14.0, chart.top() + 4.0);
                let bg = Rect::from_min_size(Pos2::new(text_pos.x - 6.0, text_pos.y - 2.0), galley.size() + Vec2::new(12.0, 4.0));
                p.rect_filled(bg, 5.0, theme::BG_PANEL());
                p.rect_stroke(bg, 5.0, Stroke::new(1.0, theme::BORDER()), StrokeKind::Inside);
                p.galley(text_pos, galley, theme::TEXT());
            }
        }
    }

    // ---- usage hint in the free top strip of the chart area (hidden while the hover read-out shows) ----
    let hovering = resp.hover_pos().map(|q| chart.expand2(Vec2::new(0.0, 40.0)).contains(q)).unwrap_or(false) && !resp.dragged();
    if !hovering {
        let hint = format!("Bases {:.0}–{:.0} of {} · drag to select · scroll to pan · Ctrl+scroll to zoom", start + 1.0, (start + span).min(n as f32), n);
        p.text(Pos2::new(chart.left() + 4.0, chart.top() + 8.0), Align2::LEFT_CENTER, hint, FontId::proportional(9.5), theme::TEXT_FAINT());
    }
}
