//! Trace view: chromatogram of a Sanger sequencing read (SCF or ABI file) with called bases,
//! confidence bars coloured on a high-contrast scale (green high → red low, legend in the
//! header), a position ruler, hover read-out and click/drag base selection.

use super::icons::{self, Icon};
use super::theme;
use super::Action;
use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2};
use genecraft::i18n::t;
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

/// Colour of a per-base confidence bar for confidence `q` (0..1): dark green at ≥ 85 %,
/// yellow-green at 70–85 %, amber at 50–70 % and red below 50 %, so high and low confidence
/// stand apart at a glance.
pub fn confidence_color(q: f32) -> Color32 {
    if q >= 0.85 {
        theme::lit(0x15, 0x80, 0x3d)
    } else if q >= 0.70 {
        theme::lit(0x65, 0xa3, 0x0d)
    } else if q >= 0.50 {
        theme::lit(0xd9, 0x77, 0x06)
    } else {
        theme::lit(0xdc, 0x26, 0x26)
    }
}

/// The four legend entries of the confidence colour scale: swatch colour and label.
pub fn confidence_bands() -> [(Color32, &'static str); 4] {
    [
        (confidence_color(0.90), "≥85%"),
        (confidence_color(0.75), "70–85%"),
        (confidence_color(0.55), "50–70%"),
        (confidence_color(0.30), "<50%"),
    ]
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

/// Sample position of base coordinate `b`: integer `i` is the peak of base `i`, fractional
/// values are interpolated between neighbouring peaks and the two ends are extrapolated with
/// the first / last peak spacing. `i - 0.5` is the boundary just before base `i`.
fn sample_at_base(peaks: &[usize], b: f32) -> f32 {
    let n = peaks.len();
    if n == 0 {
        return b;
    }
    if n == 1 {
        return peaks[0] as f32;
    }
    let p0 = peaks[0] as f32;
    if b <= 0.0 {
        return p0 + b * (peaks[1] as f32 - p0);
    }
    let last = (n - 1) as f32;
    if b >= last {
        let d = peaks[n - 1] as f32 - peaks[n - 2] as f32;
        return peaks[n - 1] as f32 + (b - last) * d;
    }
    let i = b.floor() as usize;
    let f = b - i as f32;
    peaks[i] as f32 + f * (peaks[i + 1] as f32 - peaks[i] as f32)
}

/// The base coordinate (integer `i` = the peak of base `i`) at a sample position: the inverse
/// of [`sample_at_base`].
fn base_at_sample(peaks: &[usize], s: f32) -> f32 {
    let n = peaks.len();
    if n < 2 {
        return 0.0;
    }
    let p0 = peaks[0] as f32;
    let plast = peaks[n - 1] as f32;
    if s <= p0 {
        let d = peaks[1] as f32 - p0;
        return if d > 0.0 { (s - p0) / d } else { 0.0 };
    }
    if s >= plast {
        let d = plast - peaks[n - 2] as f32;
        return if d > 0.0 { (n - 1) as f32 + (s - plast) / d } else { (n - 1) as f32 };
    }
    let mut lo = 0usize;
    let mut hi = n - 1;
    while hi - lo > 1 {
        let mid = (lo + hi) / 2;
        if peaks[mid] as f32 <= s {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    let d = peaks[hi] as f32 - peaks[lo] as f32;
    lo as f32 + if d > 0.0 { (s - peaks[lo] as f32) / d } else { 0.0 }
}

pub fn show(ui: &mut Ui, doc: &mut DnaDoc, actions: &mut Vec<Action>) {
    let Some(trace) = doc.trace.clone() else {
        ui.add_space(70.0);
        ui.vertical_centered(|ui| {
            ui.label(egui::RichText::new("This document has no sequencing trace.").size(14.0).color(theme::TEXT_MUTED()));
            ui.add_space(4.0);
            ui.label(egui::RichText::new("Open an SCF or ABI chromatogram file (.scf, .ab1) to see its peaks and base calls here.").size(12.0).color(theme::TEXT_FAINT()));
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
            }
            ui.add_space(6.0);
            for k in 0..4 {
                ui.label(egui::RichText::new((trace::CHANNEL_BASES[k] as char).to_string()).font(theme::mono_bold(12.0)).color(dye_color(k)));
            }
            theme::right_row(ui, |ui| {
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
        if !compact {
            // second header line: the confidence colour legend (green high → red low) and the read stats
            ui.add_space(2.0);
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new(t("Confidence")).size(10.5).color(theme::TEXT_MUTED()));
                for (col, lab) in confidence_bands() {
                    let (sw, _) = ui.allocate_exact_size(Vec2::splat(9.0), Sense::hover());
                    ui.painter().rect_filled(sw, 2.0, col);
                    ui.label(egui::RichText::new(lab).size(10.0).color(theme::TEXT_MUTED()));
                }
                ui.add_space(10.0);
                ui.label(
                    egui::RichText::new(format!("{} bp · {} samples · {:.1} samples/base", n, trace.samples, trace.avg_spacing()))
                        .size(10.5)
                        .color(theme::TEXT_FAINT()),
                );
            });
        }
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
            // keep the base under the pointer in place: the canvas spans base coordinates
            // start - 0.5 .. start + span - 0.5 (base i is centred on its own peak)
            let frac = ((pos.x - chart.left()) / chart_w).clamp(0.0, 1.0);
            let under = (start - 0.5) + frac * span;
            let new_span = (span / zoom_delta).clamp(MIN_SPAN.min(n as f32), n as f32);
            start = (under + 0.5 - frac * new_span).clamp(0.0, (n as f32 - new_span).max(0.0));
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

    // ---- geometry for drawing (after all pan / zoom changes of this frame) ----
    // The called peaks of a real trace are not evenly spaced (a 3730 run stretches and
    // compresses along the read), so base coordinates are mapped through the peak positions:
    // base `i` is drawn over its own peak, not at `start + (i + 0.5) × average spacing`.
    let px_per_base = chart_w / span;
    let peak_map = n >= 2
        && trace.peaks.len() == n
        && trace.peaks.windows(2).all(|w| w[0] <= w[1])
        && trace.peaks[n - 1] > trace.peaks[0];
    let (s_start, px_per_sample) = if peak_map {
        let s_left = sample_at_base(&trace.peaks, start - 0.5);
        let s_right = sample_at_base(&trace.peaks, start + span - 0.5);
        (s_left, chart_w / (s_right - s_left).max(0.5))
    } else {
        (start * s_per_base, chart_w / (span * s_per_base))
    };
    // samples across the canvas (the inverse of px_per_sample)
    let s_window = chart_w / px_per_sample;
    let x_of_sample = |s: f32| -> f32 { chart.left() + (s - s_start) * px_per_sample };
    let x_of_base = |i: usize| -> f32 {
        if peak_map {
            match trace.peaks.get(i) {
                Some(&pk) => x_of_sample(pk as f32),
                None => x_of_sample(sample_at_base(&trace.peaks, n as f32 - 0.5)),
            }
        } else {
            chart.left() + (i as f32 + 0.5 - start) * px_per_base
        }
    };
    // left boundary of the cell of base `i` (half way to the previous peak)
    let x_before = |i: usize| -> f32 {
        if peak_map {
            x_of_sample(sample_at_base(&trace.peaks, i as f32 - 0.5))
        } else {
            chart.left() + (i as f32 - start) * px_per_base
        }
    };
    // fractional base-cell position under a canvas x; its floor is the base index there
    let base_cell_at = |x: f32| -> f32 {
        if peak_map {
            base_at_sample(&trace.peaks, s_start + (x - chart.left()) / px_per_sample) + 0.5
        } else {
            start + (x - chart.left()) / px_per_base
        }
    };
    let y_of = |v: f32| -> f32 { chart.bottom() - v.clamp(0.0, 1.0) * chart_h * 0.92 };

    // ---- selection by click / drag on bases ----
    if let Some(pos) = resp.interact_pointer_pos() {
        if chart.expand2(Vec2::new(0.0, 40.0)).contains(pos) && (resp.clicked() || resp.drag_started() || resp.dragged()) {
            let b = base_cell_at(pos.x).floor().clamp(0.0, (n - 1) as f32) as usize;
            if resp.drag_started() || resp.clicked() {
                doc.selection = Some((b, b + 1));
            } else if let Some((s0, _)) = doc.selection {
                let (a, c) = if b >= s0 { (s0.min(n - 1), b + 1) } else { (b, s0 + 1) };
                doc.selection = Some((a.min(n - 1), c.min(n)));
            }
        }
    }
    let sel = doc.selection.filter(|(a, b)| b > a && *b <= n);

    // ---- selection highlight ----
    if let Some((a, b)) = sel {
        let x0 = x_before(a).max(chart.left());
        let x1 = x_before(b).min(chart.right());
        if x1 > x0 {
            let r = Rect::from_min_max(Pos2::new(x0, q_top - 2.0), Pos2::new(x1, chart.bottom()));
            p.rect_filled(r, 2.0, theme::lit_a(0x3b, 0x82, 0xf6, 24));
            let rt = Rect::from_min_max(Pos2::new(x0, inner.top() + 0.0), Pos2::new(x1, q_bottom + 3.0));
            p.rect_filled(rt, 3.0, theme::ACCENT_SOFT());
        }
    }

    // ---- chromatogram traces ----
    let s_lo = (s_start - 2.0 * s_per_base).max(0.0) as usize;
    let s_hi = ((s_start + s_window) + 2.0 * s_per_base).min(trace.samples.saturating_sub(1) as f32) as usize;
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
        // confidence bar, coloured by the confidence scale (green high → red low)
        let q = trace.quality.get(i).copied().unwrap_or(0) as f32 / 100.0;
        let bw = (px_per_base * 0.42).clamp(1.5, 5.0);
        let bh = (q * (q_bottom - q_top - 1.0)).max(1.0);
        let bc = base_color(trace.bases[i]);
        let bar = Rect::from_min_max(Pos2::new(xc - bw * 0.5, q_bottom - bh), Pos2::new(xc + bw * 0.5, q_bottom));
        p.rect_filled(bar, 1.0, confidence_color(q));
        if sel.map(|(a, b)| i >= a && i < b).unwrap_or(false) {
            p.rect_stroke(Rect::from_min_max(Pos2::new(xc - bw * 0.5 - 1.0, q_top - 1.0), Pos2::new(xc + bw * 0.5 + 1.0, q_bottom + 1.0)), 2.0, Stroke::new(1.0, theme::ACCENT()), StrokeKind::Inside);
        }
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
        let x = x_before(tick);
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
            let x1 = x_before(trace.clipped_left.min(n));
            if x1 > chart.left() {
                p.rect_filled(Rect::from_min_max(Pos2::new(chart.left(), inner.top()), Pos2::new(x1.min(chart.right()), chart.bottom())), 0.0, dim);
            }
        }
        if trace.clipped_right > 0 {
            let x0 = x_before(n.saturating_sub(trace.clipped_right));
            if x0 < chart.right() {
                p.rect_filled(Rect::from_min_max(Pos2::new(x0.max(chart.left()), inner.top()), Pos2::new(chart.right(), chart.bottom())), 0.0, dim);
            }
        }
    }

    // ---- hover cursor + read-out ----
    if let Some(pos) = resp.hover_pos() {
        if chart.expand2(Vec2::new(0.0, 40.0)).contains(pos) && !resp.dragged() {
            let bi = base_cell_at(pos.x).floor().clamp(0.0, (n - 1) as f32) as usize;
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

#[cfg(test)]
mod tests {
    use super::*;
    use genecraft::model::Topology;

    fn test_ctx() -> egui::Context {
        let ctx = egui::Context::default();
        ctx.set_fonts(theme::fonts());
        theme::apply(&ctx, false);
        ctx
    }

    /// A trace with unevenly spaced peaks like a real ABI run: `gaps[i]` samples separate peak
    /// `i` and peak `i + 1`. Every called base's channel reaches 1.0 at its own peak.
    fn uneven_trace(bases: &[u8], gaps: &[usize]) -> TraceData {
        let mut peaks = vec![20usize];
        for &g in gaps {
            peaks.push(peaks.last().unwrap() + g);
        }
        assert_eq!(peaks.len(), bases.len());
        let samples = peaks.last().unwrap() + 40;
        let mut channels = [vec![0.0f32; samples], vec![0.0f32; samples], vec![0.0f32; samples], vec![0.0f32; samples]];
        for (i, &b) in bases.iter().enumerate() {
            if let Some(k) = trace::channel_of(b) {
                channels[k][peaks[i]] = 1.0;
            }
        }
        TraceData { samples, channels, peaks, bases: bases.to_vec(), quality: vec![60; bases.len()], clipped_left: 0, clipped_right: 0, version: "test".into(), delta_encoded: false }
    }

    fn trace_doc(trace: TraceData) -> DnaDoc {
        let seq = trace.bases.clone();
        let mut doc = DnaDoc::new(1, "trace.ab1", seq);
        doc.topology = Topology::Linear;
        doc.trace = Some(trace);
        doc
    }

    struct Drawn {
        /// Single-character texts: `(character, centre x, centre y)`.
        letters: Vec<(char, f32, f32)>,
        /// One point list per dye channel, in drawing order (A, C, G, T).
        paths: Vec<Vec<Pos2>>,
    }

    fn draw(doc: &mut DnaDoc) -> Drawn {
        let ctx = test_ctx();
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1280.0, 860.0))),
            ..Default::default()
        };
        let mut actions: Vec<Action> = Vec::new();
        let mut shapes = Vec::new();
        for _ in 0..3 {
            let out = ctx.run(input.clone(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    show(ui, doc, &mut actions);
                });
            });
            shapes = out.shapes;
        }
        fn walk(shape: &egui::Shape, letters: &mut Vec<(char, f32, f32)>, paths: &mut Vec<Vec<Pos2>>) {
            match shape {
                egui::Shape::Text(ts) => {
                    let t = ts.galley.text().to_string();
                    if t.chars().count() == 1 && "ACGTN".contains(t.as_str()) {
                        let c = t.chars().next().unwrap();
                        letters.push((c, ts.pos.x + ts.galley.size().x * 0.5, ts.pos.y + ts.galley.size().y * 0.5));
                    }
                }
                egui::Shape::Path(ps) if ps.points.len() >= 100 => paths.push(ps.points.clone()), // the chromatogram polylines (icons are much shorter)
                egui::Shape::Vec(v) => {
                    for s in v {
                        walk(s, letters, paths);
                    }
                }
                _ => {}
            }
        }
        let mut letters = Vec::new();
        let mut paths = Vec::new();
        for cs in &shapes {
            walk(&cs.shape, &mut letters, &mut paths);
        }
        Drawn { letters, paths }
    }

    #[test]
    fn peak_coordinates_round_trip_through_uneven_peaks() {
        let peaks = [2usize, 13, 38, 51, 67, 78, 92, 118, 138, 162];
        for (i, &pk) in peaks.iter().enumerate() {
            assert!((sample_at_base(&peaks, i as f32) - pk as f32).abs() < 1e-3);
            assert!((base_at_sample(&peaks, pk as f32) - i as f32).abs() < 1e-3);
        }
        // halfway between two peaks is their midpoint, in both directions
        let mid = sample_at_base(&peaks, 2.5);
        assert!((mid - 44.5).abs() < 1e-3, "{mid}");
        assert!((base_at_sample(&peaks, mid) - 2.5).abs() < 1e-3);
        // the boundary before the first and after the last base extrapolates with the end gap
        assert!((sample_at_base(&peaks, -0.5) - (2.0 - 5.5)).abs() < 1e-3);
        assert!((sample_at_base(&peaks, 9.5) - (162.0 + 12.0)).abs() < 1e-3);
        // strictly increasing, and the two functions invert each other
        let mut prev = f32::NEG_INFINITY;
        for k in 0..190 {
            let b = k as f32 * 0.05 - 0.5;
            let v = sample_at_base(&peaks, b);
            assert!(v > prev, "monotonic at {b}");
            prev = v;
            assert!((base_at_sample(&peaks, v) - b).abs() < 1e-2, "inverse at {b}");
        }
    }

    #[test]
    fn base_letters_sit_over_their_peaks_in_a_trace_with_uneven_spacing() {
        let bases: Vec<u8> = b"ACGTACGTACGTACGTACGTACGTACGTAC".to_vec();
        let gaps = [11usize, 25, 13, 16, 11, 14, 26, 20, 24, 19, 10, 19, 12, 17, 14, 13, 14, 8, 16, 13, 16, 14, 12, 16, 11, 8, 12, 12, 15];
        let trace = uneven_trace(&bases, &gaps);
        let mut doc = trace_doc(trace);
        let d = draw(&mut doc);
        assert_eq!(d.paths.len(), 4, "one polyline per channel (A, C, G, T)");
        // the letters row is the group of single-character texts with one text per base
        let mut rows: Vec<Vec<(char, f32, f32)>> = Vec::new();
        for &(c, x, y) in &d.letters {
            match rows.iter_mut().find(|r| (r[0].2 - y).abs() < 2.0) {
                Some(r) => r.push((c, x, y)),
                None => rows.push(vec![(c, x, y)]),
            }
        }
        let mut row = rows.into_iter().find(|r| r.len() == bases.len()).expect("one letter per base");
        row.sort_by(|a, b| a.1.partial_cmp(&b.1).unwrap());
        // every letter is centred on the sample of its own peak, at the top of the spike
        let top = d.paths.iter().flatten().map(|q| q.y).fold(f32::INFINITY, f32::min);
        let mut prev_x = f32::NEG_INFINITY;
        for (i, &(c, x, _)) in row.iter().enumerate() {
            assert_eq!(c as u8, bases[i], "letter {i}");
            assert!(x > prev_x, "letters follow the peaks left to right");
            prev_x = x;
            let k = trace::channel_of(bases[i]).unwrap();
            let p = d.paths[k].iter().min_by(|a, b| (a.x - x).abs().partial_cmp(&(b.x - x).abs()).unwrap()).unwrap();
            assert!((p.x - x).abs() < 0.6, "base {i} ({c}) is drawn at the sample of its peak: letter at {x}, spike at {}", p.x);
            assert!((p.y - top).abs() < 0.6, "base {i} sits over the top of its spike, not between peaks (y {} vs {top})", p.y);
        }
        // the letter positions follow the uneven peak gaps, not a constant average spacing
        let px_per_sample = (d.paths[0][1].x - d.paths[0][0].x).abs();
        assert!(px_per_sample > 0.0);
        for i in 0..bases.len() - 1 {
            let gap = gaps[i] as f32 * px_per_sample;
            let drawn = row[i + 1].1 - row[i].1;
            assert!((drawn - gap).abs() < 1.0, "gap {i}: drawn {drawn} px, peaks {gap} px");
        }
    }

    #[test]
    fn the_3730_biosample_letters_stand_over_the_tallest_channel_of_their_peak() {
        let mut doc = genecraft::biosamples::fixture_doc("abi/3730.ab1", 1);
        let d = draw(&mut doc);
        assert_eq!(d.paths.len(), 4);
        // the letters row is the only band that holds many single-character texts
        let y_row = d.letters.iter().map(|(_, _, y)| *y).find(|y| d.letters.iter().filter(|(_, _, yy)| (yy - y).abs() < 2.0).count() > 10).expect("the base letters are drawn");
        let mut row: Vec<(char, f32, f32)> = d.letters.iter().copied().filter(|(_, _, y)| (y - y_row).abs() < 2.0).collect();
        row.sort_by(|a, b| a.1.partial_cmp(&b.1).unwrap());
        row.dedup_by(|a, b| (a.1 - b.1).abs() < 0.01);
        assert_eq!(row.len(), 84, "the opening window shows bases 1..84");
        // at the point under each called letter, its own channel is the highest of the four traces
        let mut ok = 0usize;
        let mut tot = 0usize;
        for (i, &(c, x, _)) in row.iter().enumerate() {
            let Some(k) = trace::channel_of(c as u8) else { continue };
            let y_at = |pts: &Vec<Pos2>| -> f32 {
                let p = pts.iter().min_by(|a, b| (a.x - x).abs().partial_cmp(&(b.x - x).abs()).unwrap()).unwrap();
                assert!((p.x - x).abs() < 1.0, "base {} has a sample point under the letter", i + 1);
                p.y
            };
            let own = y_at(&d.paths[k]);
            let others = (0..4).filter(|&c2| c2 != k).map(|c2| y_at(&d.paths[c2])).fold(f32::NEG_INFINITY, f32::max);
            tot += 1;
            if own <= others + 0.5 {
                ok += 1;
            }
        }
        assert!(tot > 60, "{tot} called bases in the window");
        let frac = ok as f32 / tot as f32;
        assert!(frac > 0.85, "the called channel is on top under {ok}/{tot} letters ({frac:.2})");
    }

    #[test]
    fn confidence_colours_form_a_high_contrast_scale_and_are_drawn_on_the_bars() {
        // thresholds: green ≥ 85 %, yellow-green 70–85 %, amber 50–70 %, red < 50 %
        let hi = confidence_color(0.95);
        let good = confidence_color(0.75);
        let mid = confidence_color(0.55);
        let low = confidence_color(0.30);
        assert!(hi.g() as i32 > hi.r() as i32 + 40, "high confidence is green: {:?}", hi);
        assert!(low.r() as i32 > low.g() as i32 + 80, "low confidence is red: {:?}", low);
        let dist = |a: Color32, b: Color32| -> f32 {
            (((a.r() as f32 - b.r() as f32).powi(2) + (a.g() as f32 - b.g() as f32).powi(2) + (a.b() as f32 - b.b() as f32).powi(2)) as f32).sqrt()
        };
        assert!(dist(hi, low) > 200.0, "high vs low contrast: {}", dist(hi, low));
        assert!(dist(hi, good) > 80.0 && dist(good, mid) > 60.0 && dist(mid, low) > 80.0, "adjacent bands differ: {} {} {}", dist(hi, good), dist(good, mid), dist(mid, low));
        assert_eq!(confidence_color(0.85), hi, "the boundary belongs to the higher band");
        assert_eq!(confidence_color(0.849), good);
        assert_eq!(confidence_color(0.70), good);
        assert_eq!(confidence_color(0.50), mid);
        // the bars of a trace with mixed confidences are filled with the band colours
        let mut trace = uneven_trace(b"ACGTACGT", &[12, 12, 12, 12, 12, 12, 12]);
        trace.quality = vec![98, 80, 60, 30, 98, 80, 60, 30];
        let mut doc = trace_doc(trace);
        let ctx = test_ctx();
        let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1280.0, 860.0))), ..Default::default() };
        let mut actions: Vec<Action> = Vec::new();
        let mut fills: Vec<Color32> = Vec::new();
        let mut texts: Vec<String> = Vec::new();
        for _ in 0..3 {
            let out = ctx.run(input.clone(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    show(ui, &mut doc, &mut actions);
                });
            });
            fills.clear();
            texts.clear();
            fn walk(shape: &egui::Shape, fills: &mut Vec<Color32>, texts: &mut Vec<String>) {
                match shape {
                    egui::Shape::Rect(rs) => fills.push(rs.fill),
                    egui::Shape::Text(ts) => texts.push(ts.galley.text().to_string()),
                    egui::Shape::Vec(v) => {
                        for s in v {
                            walk(s, fills, texts);
                        }
                    }
                    _ => {}
                }
            }
            for cs in &out.shapes {
                walk(&cs.shape, &mut fills, &mut texts);
            }
        }
        for (col, name) in [(confidence_color(0.98), "high"), (confidence_color(0.80), "good"), (confidence_color(0.60), "mid"), (confidence_color(0.30), "low")] {
            assert!(fills.iter().any(|c| *c == col), "the {} confidence colour is used on the bars: {:?}", name, col);
        }
        // the colour legend sits in the header strip
        for want in ["Confidence", "≥85%", "70–85%", "50–70%", "<50%"] {
            assert!(texts.iter().any(|l| l == want), "{} in {:?}", want, texts);
        }
    }
}
