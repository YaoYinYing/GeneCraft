//! Contig assembly dialog: merge overlapping sequencing reads (for example Sanger
//! trace documents) into consensus contigs, and open a consensus as a new document.

use genecraft::i18n::{t as tr, tf};
use super::dialogs::modal_icon;
use super::icons::Icon;
use super::theme;
use super::{Action, ProductData};
use eframe::egui::{self, Align, Color32, FontId, Layout, RichText, ScrollArea, Stroke, Ui, Vec2};
use genecraft::assemble::{self, AssembleOptions, Assembly, Contig};
use genecraft::model::{DnaDoc, HistoryKind, ViewTab};
use genecraft::sequtil;

/// Bases ignored at the 5′ head and at the 3′ tail of a read (not given to the assembler).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ReadTrim {
    pub head: usize,
    pub tail: usize,
}

pub struct AssembleState {
    /// Open documents offered as reads: (doc id, display name, length, is trace).
    pub docs: Vec<(u64, String, usize, bool)>,
    pub selected: Vec<bool>,
    /// Per-document trim (same order as `docs`): low-confidence heads/tails, vector, primer, …
    pub trims: Vec<ReadTrim>,
    /// Confidence threshold (0–100) used by the low-confidence end trim of trace reads.
    pub q_threshold: String,
    pub min_overlap: String,
    pub identity: String,
    pub result: Option<Assembly>,
    pub chosen: usize,
    pub error: String,
}

impl AssembleState {
    pub fn new(docs: &[DnaDoc], active: usize) -> Self {
        let mut st = AssembleState {
            docs: docs.iter().map(|d| (d.doc_id, d.display_name(), d.len(), d.trace.is_some())).collect(),
            selected: vec![false; docs.len()],
            trims: vec![ReadTrim::default(); docs.len()],
            q_threshold: "20".to_string(),
            min_overlap: "20".to_string(),
            identity: "90".to_string(),
            result: None,
            chosen: 0,
            error: String::new(),
        };
        // Preselect read-sized documents (50–3000 nt), always including the active one when it fits.
        for (i, d) in docs.iter().enumerate() {
            let fits = d.len() >= 50 && d.len() <= 3000;
            st.selected[i] = fits && (i == active || d.trace.is_some() || docs.len() <= 8);
        }
        if st.selected.iter().filter(|s| **s).count() < 2 {
            if let Some(d) = docs.get(active) {
                if d.len() >= 50 && d.len() <= 3000 {
                    st.selected[active] = true;
                }
            }
        }
        st
    }

    /// Parse the numeric fields into assembler options.
    pub fn options(&self) -> Result<AssembleOptions, String> {
        let min_ov: usize = self
            .min_overlap
            .trim()
            .parse()
            .map_err(|_| "Minimum overlap must be a whole number of bases (8–500).".to_string())?;
        if !(8..=500).contains(&min_ov) {
            return Err("Minimum overlap must be between 8 and 500 bases.".to_string());
        }
        let pct: f32 = self
            .identity
            .trim()
            .trim_end_matches('%')
            .trim()
            .parse()
            .map_err(|_| "Minimum identity must be a number between 50 and 100 %.".to_string())?;
        if !(pct >= 50.0 && pct <= 100.0) {
            return Err("Minimum identity must be between 50 and 100 %.".to_string());
        }
        Ok(AssembleOptions { min_overlap: min_ov, min_identity: pct / 100.0 })
    }

    /// Run the assembler on the ticked documents. Returns true on success.
    pub fn run(&mut self, docs: &[DnaDoc]) -> bool {
        self.error.clear();
        self.result = None;
        let opts = match self.options() {
            Ok(o) => o,
            Err(e) => {
                self.error = e;
                return false;
            }
        };
        let reads: Vec<assemble::Read> = self
            .docs
            .iter()
            .enumerate()
            .filter(|(i, _)| self.selected.get(*i).copied().unwrap_or(false))
            .filter_map(|(i, (id, name, _, _))| {
                let trim = self.trims.get(i).copied().unwrap_or_default();
                docs.iter()
                    .find(|d| d.doc_id == *id)
                    .map(|d| assemble::Read { name: name.clone(), seq: assemble::trim_read(&d.seq, trim.head, trim.tail) })
                    .filter(|r| !r.seq.is_empty())
            })
            .collect();
        if reads.len() < 2 {
            let ticked = (0..self.docs.len()).filter(|&i| self.selected.get(i).copied().unwrap_or(false)).count();
            self.error = if ticked >= 2 {
                "After trimming, fewer than two reads are left to assemble.".to_string()
            } else {
                "Select at least two documents with reads to assemble.".to_string()
            };
            return false;
        }
        let res = assemble::assemble(&reads, opts);
        self.chosen = res.contigs.iter().position(|c| c.read_count() > 1).unwrap_or(0);
        self.result = Some(res);
        true
    }

    pub fn chosen_contig(&self) -> Option<&Contig> {
        self.result.as_ref().and_then(|r| r.contigs.get(self.chosen))
    }

    /// Build the "new document" payload for the chosen contig.
    pub fn product(&self) -> Option<ProductData> {
        let contig = self.chosen_contig()?;
        if contig.is_empty() {
            return None;
        }
        let name = contig_doc_name(contig);
        let mut lines: Vec<String> = Vec::new();
        lines.push(format!("Assembled {} reads into a {} bp contig with a greedy overlap–layout–consensus assembler.", contig.read_count(), contig.len()));
        if let Some(r) = &self.result {
            lines.push(format!("Settings: minimum overlap {} nt, minimum identity {:.0} %.", r.options.min_overlap, r.options.min_identity * 100.0));
        }
        for m in &contig.members {
            let trim_note = self
                .docs
                .iter()
                .position(|(_, name, _, _)| name == &m.name)
                .map(|i| self.trims.get(i).copied().unwrap_or_default())
                .filter(|t| t.head > 0 || t.tail > 0)
                .map(|t| format!("; ignored {} at the start and {} at the end", t.head, t.tail))
                .unwrap_or_default();
            lines.push(format!("  {} — {} ({}–{} nt{})", m.name, if m.reversed { "reverse complement" } else { "forward" }, m.offset + 1, m.end(), trim_note));
        }
        for j in &contig.joins {
            lines.push(format!(
                "  join: {} → {} · {} bp overlap · {:.1} % identity · {} mismatch(es)",
                assemble::Join::label(&j.left, j.left_reversed),
                assemble::Join::label(&j.right, j.right_reversed),
                j.overlap,
                j.identity_percent(),
                j.mismatches
            ));
        }
        let details = lines.join("\n");
        Some(ProductData {
            name,
            seq: contig.seq.clone(),
            features: Vec::new(),
            primers: Vec::new(),
            circular: false,
            description: details.clone(),
            history_title: "Assemble Contigs".to_string(),
            history_details: details,
            history_kind: HistoryKind::InsertFragment,
            extra_parents: contig.members.iter().map(|m| m.name.clone()).collect(),
            view_tab: Some(ViewTab::Sequence),
        })
    }
}

/// Name for the assembled document derived from its first member:
/// "COI fwd read" → "COI contig", "read1.scf" → "read1 contig".
pub fn contig_doc_name(contig: &Contig) -> String {
    let first = contig.members.first().map(|m| m.name.as_str()).unwrap_or("Contig");
    let mut base = first.trim();
    for suffix in [".scf", ".ab1", ".dna", ".fasta", ".fa", ".seq", ".txt"] {
        if base.len() > suffix.len() && base.to_ascii_lowercase().ends_with(suffix) {
            base = &base[..base.len() - suffix.len()];
        }
    }
    let mut base = base.trim();
    // strip trailing role words one after another: "COI rev read" → "COI rev" → "COI"
    loop {
        let lower = base.to_ascii_lowercase();
        let mut stripped = false;
        for suffix in [" read", " fwd", " forward", " rev", " reverse"] {
            if lower.ends_with(suffix) && lower.len() > suffix.len() {
                base = base[..base.len() - suffix.len()].trim_end();
                stripped = true;
                break;
            }
        }
        if !stripped {
            break;
        }
    }
    if contig.read_count() > 1 && !base.to_ascii_lowercase().contains("contig") {
        format!("{} contig", base)
    } else {
        base.to_string()
    }
}

fn member_color(i: usize) -> Color32 {
    use super::theme::lit;
    let palette = [
        lit(0x25, 0x63, 0xeb),
        lit(0x16, 0xa3, 0x4a),
        lit(0xd9, 0x77, 0x06),
        lit(0x7c, 0x3a, 0xed),
        lit(0xdc, 0x26, 0x26),
        lit(0x08, 0x91, 0xb2),
        lit(0xca, 0x8a, 0x04),
        lit(0xdb, 0x27, 0x77),
    ];
    palette[i % palette.len()]
}

/// Draw the read layout track: one bar per read placed along the contig ruler.
fn contig_track(ui: &mut Ui, contig: &Contig) {
    let width = ui.available_width();
    let rows = contig.members.len().max(1);
    let row_h = 13.0f32;
    let height = 30.0 + rows as f32 * row_h + 8.0;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, height), egui::Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, 7.0, theme::BG_SOFT());
    p.rect_stroke(rect, 7.0, Stroke::new(1.0, theme::BORDER_SOFT()), egui::StrokeKind::Inside);
    let x0 = rect.left() + 12.0;
    let x1 = rect.right() - 12.0;
    let len = contig.len().max(1) as f32;
    let x_of = |pos: usize| -> f32 { x0 + (x1 - x0) * pos as f32 / len };
    // ruler
    let ry = rect.top() + 13.0;
    p.line_segment([egui::pos2(x0, ry), egui::pos2(x1, ry)], Stroke::new(1.0, theme::BORDER()));
    let step = nice_step(contig.len());
    let mut tick = 0usize;
    while tick <= contig.len() {
        let x = x_of(tick);
        p.line_segment([egui::pos2(x, ry - 3.0), egui::pos2(x, ry + 3.0)], Stroke::new(1.0, theme::BORDER()));
        let label = if tick == 0 { "1".to_string() } else { sequtil::fmt_int(tick) };
        p.text(egui::pos2(x, ry - 5.0), egui::Align2::CENTER_BOTTOM, label, theme::mono(9.0), theme::TEXT_FAINT());
        tick += step;
    }
    let label_end = sequtil::fmt_int(contig.len());
    p.text(egui::pos2(x1, ry + 14.0), egui::Align2::RIGHT_TOP, format!("{} bp", label_end), theme::mono(9.5), theme::TEXT_MUTED());
    // read bars
    for (i, m) in contig.members.iter().enumerate() {
        let y = rect.top() + 30.0 + i as f32 * row_h;
        let bx0 = x_of(m.offset);
        let bx1 = x_of(m.end()).max(bx0 + 2.0);
        let bar = egui::Rect::from_min_max(egui::pos2(bx0, y), egui::pos2(bx1, y + row_h - 4.0));
        let col = member_color(i);
        p.rect_filled(bar, 3.0, col.gamma_multiply(0.88));
        // arrow head on the 3' end showing the strand orientation as placed
        let cy = bar.center().y;
        if m.reversed {
            // left-pointing chevron
            let x = bar.left() + 4.0;
            p.line_segment([egui::pos2(x + 4.0, cy - 3.0), egui::pos2(x, cy)], Stroke::new(1.4, Color32::WHITE));
            p.line_segment([egui::pos2(x + 4.0, cy + 3.0), egui::pos2(x, cy)], Stroke::new(1.4, Color32::WHITE));
        } else {
            let x = bar.right() - 4.0;
            p.line_segment([egui::pos2(x - 4.0, cy - 3.0), egui::pos2(x, cy)], Stroke::new(1.4, Color32::WHITE));
            p.line_segment([egui::pos2(x - 4.0, cy + 3.0), egui::pos2(x, cy)], Stroke::new(1.4, Color32::WHITE));
        }
        if bar.width() > 60.0 {
            let label = format!("{}  {:.0}–{}", m.name, m.offset + 1, m.end());
            let galley = p.layout_no_wrap(label, theme::bold(9.5), Color32::WHITE);
            if galley.size().x <= bar.width() - 16.0 {
                p.galley(egui::pos2(bar.center().x - galley.size().x * 0.5, cy - galley.size().y * 0.5), galley, Color32::WHITE);
            }
        }
    }
}

fn nice_step(len: usize) -> usize {
    if len <= 120 {
        20
    } else if len <= 600 {
        100
    } else if len <= 1500 {
        250
    } else if len <= 4000 {
        500
    } else {
        1000
    }
}

fn base_color(b: u8) -> Color32 {
    match b.to_ascii_uppercase() {
        b'A' => theme::GREEN(),
        b'T' | b'U' => theme::RED(),
        b'G' => theme::AMBER(),
        b'C' => theme::ACCENT(),
        _ => theme::TEXT_MUTED(),
    }
}

fn chip(ui: &mut Ui, active: bool, text: &str) -> egui::Response {
    let (fill, stroke, fg) = if active {
        (theme::ACCENT_SOFT(), theme::ACCENT(), theme::ACCENT_DARK())
    } else {
        (theme::BG_SOFT(), theme::BORDER(), theme::TEXT_MUTED())
    };
    let btn = egui::Button::new(RichText::new(text).font(if active { theme::bold(11.5) } else { FontId::proportional(11.5) }).color(fg))
        .fill(fill)
        .stroke(Stroke::new(1.0, stroke))
        .corner_radius(5);
    ui.add(btn)
}

/// Small confidence strip of a trace read: one column per block of bases, coloured on the
/// trace view's confidence scale (worst base of the block sets the colour), with the ignored
/// head and tail veiled.
fn quality_strip(ui: &mut Ui, quality: &[u8], trim: ReadTrim, name: &str) {
    let w = 74.0f32;
    let h = 11.0f32;
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, h), egui::Sense::hover());
    let p = ui.painter_at(rect);
    p.rect_filled(rect, 2.0, theme::BORDER_SOFT());
    let n = quality.len();
    if n > 0 {
        let cols = w.floor() as usize;
        for c in 0..cols {
            let a = c * n / cols;
            let b = (((c + 1) * n / cols).max(a + 1)).min(n);
            if a >= b {
                continue;
            }
            let worst = quality[a..b].iter().copied().min().unwrap_or(0);
            let col = super::trace_view::confidence_color(worst as f32 / 100.0);
            let x = rect.left() + c as f32 + 0.5;
            p.line_segment([egui::pos2(x, rect.top() + 1.0), egui::pos2(x, rect.bottom() - 1.0)], Stroke::new(1.0, col));
        }
        let bg = theme::BG_SOFT();
        let veil = Color32::from_rgba_unmultiplied(bg.r(), bg.g(), bg.b(), 190);
        let xh = rect.left() + (trim.head.min(n) as f32 / n as f32) * w;
        let xt = rect.left() + (n.saturating_sub(trim.tail.min(n)) as f32 / n as f32) * w;
        if xh > rect.left() + 0.5 {
            p.rect_filled(egui::Rect::from_min_max(rect.left_top(), egui::pos2(xh, rect.bottom())), 0.0, veil);
        }
        if xt < rect.right() - 0.5 {
            p.rect_filled(egui::Rect::from_min_max(egui::pos2(xt, rect.top()), rect.right_bottom()), 0.0, veil);
        }
    }
    p.rect_stroke(rect, 2.0, Stroke::new(1.0, theme::BORDER()), egui::StrokeKind::Inside);
    let kept = n.saturating_sub(trim.head + trim.tail);
    resp.on_hover_text(format!("{}: confidence 0–100 per base (green ≥ 85, high ≥ 70, amber ≥ 50, red below) · keeping {} of {} bases", name, kept, n));
}

/// Modally show the contig assembly dialog.
pub fn assemble_dialog(ctx: &egui::Context, st: &mut AssembleState, docs: &[DnaDoc], actions: &mut Vec<Action>) -> bool {
    // keep document list in sync with the open documents
    let stale = st.docs.len() != docs.len() || st.docs.iter().zip(docs.iter()).any(|(a, d)| a.0 != d.doc_id || a.2 != d.len());
    if stale {
        // documents changed while the dialog was open: rebuild the list, keeping ticks for known ids
        let old: Vec<(u64, bool, ReadTrim)> = st.docs.iter().zip(st.selected.iter()).enumerate().map(|(i, (d, s))| (d.0, *s, st.trims.get(i).copied().unwrap_or_default())).collect();
        let mut fresh = AssembleState::new(docs, 0);
        for (id, s, t) in old {
            if let Some(i) = fresh.docs.iter().position(|d| d.0 == id) {
                fresh.selected[i] = s;
                fresh.trims[i] = t;
            }
        }
        fresh.q_threshold = st.q_threshold.clone();
        fresh.min_overlap = st.min_overlap.clone();
        fresh.identity = st.identity.clone();
        fresh.result = st.result.clone();
        fresh.chosen = st.chosen;
        *st = fresh;
    }

    let mut close = false;
    let mut do_run = false;
    let mut copy: Option<String> = None;
    let mut open_doc = false;

    let selected_count = st.selected.iter().filter(|s| **s).count();
    let (_, xclosed) = modal_icon(ctx, "assemble_dialog", Some(Icon::Assemble), tr("Assemble Contigs"), 820.0, |ui| {
        ui.horizontal(|ui| {
            ui.label(RichText::new("Merge overlapping sequencing reads into consensus contigs").font(theme::bold(12.5)).color(theme::TEXT()));
            theme::right_row(ui, |ui| {
                if let Some(r) = &st.result {
                    theme::badge(ui, &format!("{} contig(s)", r.contigs.len()), theme::ACCENT_SOFT(), theme::ACCENT_DARK());
                    ui.add_space(4.0);
                    theme::badge(ui, &format!("{} read(s) placed", r.reads_used), theme::GREEN_SOFT(), theme::GREEN());
                } else {
                    theme::badge(ui, &format!("{} read(s) selected", selected_count), theme::ACCENT_SOFT(), theme::ACCENT_DARK());
                }
            });
        });
        ui.add_space(8.0);
        theme::section_title(ui, "1 · Reads (open documents)");
        ui.add_space(3.0);
        egui::Frame::NONE
            .fill(theme::BG_SOFT())
            .stroke(Stroke::new(1.0, theme::BORDER_SOFT()))
            .corner_radius(7)
            .show(ui, |ui| {
                ScrollArea::vertical().id_salt("assemble_reads").max_height(176.0).auto_shrink([false, false]).show(ui, |ui| {
                    ui.add_space(4.0);
                    for i in 0..st.docs.len() {
                        let (_, name, len, is_trace) = st.docs[i].clone();
                        let trim0 = st.trims.get(i).copied().unwrap_or_default();
                        let quality: Option<&[u8]> = docs.get(i).and_then(|d| d.trace.as_ref()).map(|t| t.quality.as_slice());
                        let sel = st.selected.get_mut(i);
                        let mut ticked = false;
                        ui.horizontal(|ui| {
                            ui.add_space(8.0);
                            if let Some(s) = sel {
                                ui.checkbox(s, RichText::new(&name).size(12.0).color(theme::TEXT()));
                                ticked = *s;
                            }
                            theme::right_row(ui, |ui| {
                                ui.add_space(8.0);
                                if let Some(q) = quality {
                                    quality_strip(ui, q, trim0, &name);
                                    ui.add_space(6.0);
                                }
                                ui.label(RichText::new(format!("{} bp", sequtil::fmt_int(len))).font(theme::mono(11.0)).color(theme::TEXT_MUTED()));
                                if is_trace {
                                    ui.add_space(4.0);
                                    let low = name.to_ascii_lowercase();
                                    let label = if low.ends_with(".ab1") || low.ends_with(".fsa") { "ABI trace" } else { "SCF trace" };
                                    theme::badge(ui, label, theme::ACCENT_SOFT(), theme::ACCENT_DARK());
                                }
                            });
                        });
                        if ticked {
                            // ignore bases at the start and at the end of the read (low-confidence
                            // heads and tails, vector or primer regions, …)
                            let mut trim = trim0;
                            let mut changed = false;
                            let thr: u8 = st.q_threshold.trim().parse::<u8>().unwrap_or(20).min(100);
                            ui.horizontal(|ui| {
                                ui.add_space(36.0);
                                ui.label(RichText::new(tr("Ignore start")).size(11.0).color(theme::TEXT_MUTED()));
                                if ui.add(egui::DragValue::new(&mut trim.head).range(0..=len).speed(1.0)).changed() {
                                    changed = true;
                                }
                                ui.label(RichText::new("bp").size(11.0).color(theme::TEXT_MUTED()));
                                ui.add_space(8.0);
                                ui.label(RichText::new(tr("Ignore end")).size(11.0).color(theme::TEXT_MUTED()));
                                if ui.add(egui::DragValue::new(&mut trim.tail).range(0..=len).speed(1.0)).changed() {
                                    changed = true;
                                }
                                ui.label(RichText::new("bp").size(11.0).color(theme::TEXT_MUTED()));
                                if let Some(q) = quality {
                                    ui.add_space(8.0);
                                    if ui
                                        .add(egui::Button::new(RichText::new(tf("Trim low confidence (< Q{})", &[&thr.to_string()])).size(11.0)))
                                        .on_hover_text("Ignore the leading and trailing bases whose confidence is below the threshold")
                                        .clicked()
                                    {
                                        let (h, t) = assemble::low_quality_trim(q, thr);
                                        trim = ReadTrim { head: h, tail: t };
                                        changed = true;
                                    }
                                    ui.label(RichText::new("Q").size(11.0).color(theme::TEXT_MUTED()));
                                    theme::text_edit(ui, &mut st.q_threshold, "20", 34.0);
                                }
                                ui.add_space(8.0);
                                let kept = len.saturating_sub(trim.head + trim.tail);
                                ui.label(RichText::new(tf("keeps {} bp", &[&sequtil::fmt_int(kept)])).size(11.0).color(theme::TEXT_FAINT()));
                            });
                            if changed {
                                if let Some(slot) = st.trims.get_mut(i) {
                                    *slot = trim;
                                }
                            }
                        } else if trim0 != ReadTrim::default() {
                            ui.horizontal(|ui| {
                                ui.add_space(36.0);
                                let kept = len.saturating_sub(trim0.head + trim0.tail);
                                ui.label(RichText::new(tf("keeps {} bp", &[&sequtil::fmt_int(kept)])).size(11.0).color(theme::TEXT_FAINT()));
                            });
                        }
                    }
                    ui.add_space(4.0);
                });
            });
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new("Minimum overlap").size(11.5).color(theme::TEXT_MUTED()));
            theme::text_edit(ui, &mut st.min_overlap, "20", 46.0);
            ui.label(RichText::new("bp").size(11.5).color(theme::TEXT_MUTED()));
            ui.add_space(10.0);
            ui.label(RichText::new("Minimum identity").size(11.5).color(theme::TEXT_MUTED()));
            theme::text_edit(ui, &mut st.identity, "90", 46.0);
            ui.label(RichText::new("%").size(11.5).color(theme::TEXT_MUTED()));
            theme::right_row(ui, |ui| {
                if theme::primary_button(ui, tr("Assemble")).clicked() {
                    do_run = true;
                }
            });
        });
        if !st.error.is_empty() {
            ui.add_space(4.0);
            ui.label(RichText::new(&st.error).size(11.5).color(theme::RED()));
        }
        if st.result.is_some() {
            ui.add_space(8.0);
            theme::hline(ui, theme::BORDER_SOFT());
            ui.add_space(8.0);
            theme::section_title(ui, "2 · Result");
            ui.add_space(4.0);
            let n_contigs = st.result.as_ref().map(|r| r.contigs.len()).unwrap_or(0);
            if n_contigs > 1 {
                ui.horizontal_wrapped(|ui| {
                    for ci in 0..n_contigs {
                        if let Some(c) = st.result.as_ref().and_then(|r| r.contigs.get(ci)) {
                            let label = format!("Contig {} · {} bp · {} read(s)", ci + 1, sequtil::fmt_int(c.len()), c.read_count());
                            if chip(ui, st.chosen == ci, &label).clicked() {
                                st.chosen = ci;
                            }
                        }
                    }
                });
                ui.add_space(6.0);
            }
            if let Some(c) = st.chosen_contig().cloned() {
                let multi = c.read_count() > 1;
                ui.horizontal(|ui| {
                    if multi {
                        theme::badge(ui, &format!("{} bp consensus", sequtil::fmt_int(c.len())), theme::GREEN_SOFT(), theme::GREEN());
                    } else {
                        theme::badge(ui, &format!("{} bp — no overlap found", sequtil::fmt_int(c.len())), theme::AMBER_SOFT(), theme::AMBER());
                    }
                    ui.add_space(4.0);
                    theme::badge(ui, &format!("{} read(s)", c.read_count()), theme::ACCENT_SOFT(), theme::ACCENT_DARK());
                    ui.add_space(4.0);
                    theme::badge(ui, &format!("{} mismatch(es) in overlaps", c.mismatches), theme::BG_SOFT(), theme::TEXT_MUTED());
                    theme::right_row(ui, |ui| {
                        ui.label(RichText::new(format!("greedy overlap–layout–consensus → {}", contig_doc_name(&c))).size(11.0).color(theme::TEXT_FAINT()));
                    });
                });
                ui.add_space(6.0);
                contig_track(ui, &c);
                ui.add_space(6.0);
                // members + joins report
                for (i, m) in c.members.iter().enumerate() {
                    ui.horizontal(|ui| {
                        let (r, _) = ui.allocate_exact_size(Vec2::new(10.0, 10.0), egui::Sense::hover());
                        ui.painter().circle_filled(r.center(), 4.0, member_color(i));
                        ui.label(RichText::new(format!("{}  ·  {}–{} nt  ·  {}", m.name, sequtil::fmt_int(m.offset + 1), sequtil::fmt_int(m.end()), if m.reversed { "reverse complement" } else { "forward" })).size(11.5).color(theme::TEXT()));
                    });
                }
                for j in &c.joins {
                    ui.horizontal(|ui| {
                        ui.add_space(14.0);
                        ui.label(
                            RichText::new(format!(
                                "↳ {} → {}  ·  {} bp overlap  ·  {:.1} % identity  ·  {} mismatch(es){}",
                                assemble::Join::label(&j.left, j.left_reversed),
                                assemble::Join::label(&j.right, j.right_reversed),
                                j.overlap,
                                j.identity_percent(),
                                j.mismatches,
                                if j.prepended { "  ·  prepended" } else { "" }
                            ))
                            .size(11.5)
                            .color(theme::TEXT_MUTED()),
                        );
                    });
                }
                ui.add_space(6.0);
                // consensus sequence in 60-base blocks, coloured by base
                egui::Frame::NONE
                    .fill(theme::BG_SOFT())
                    .stroke(Stroke::new(1.0, theme::BORDER_SOFT()))
                    .corner_radius(7)
                    .show(ui, |ui| {
                        ScrollArea::vertical().id_salt("assemble_seq").max_height(104.0).auto_shrink([false, false]).show(ui, |ui| {
                            ui.add_space(6.0);
                            let chunk = 60usize;
                            let mut start = 0usize;
                            while start < c.seq.len() {
                                let end = (start + chunk).min(c.seq.len());
                                ui.horizontal(|ui| {
                                    ui.add_space(8.0);
                                    ui.label(RichText::new(format!("{:>5} ", start + 1)).font(theme::mono(11.5)).color(theme::TEXT_FAINT()));
                                    let mut job = egui::text::LayoutJob::default();
                                    for &b in &c.seq[start..end] {
                                        let ch = (b as char).to_ascii_uppercase();
                                        job.append(&ch.to_string(), 0.0, egui::TextFormat { font_id: theme::mono_bold(12.0), color: base_color(b), ..Default::default() });
                                    }
                                    ui.label(job);
                                });
                                start = end;
                            }
                            ui.add_space(6.0);
                        });
                    });
                ui.add_space(10.0);
                let fw = ui.available_width();
                ui.allocate_ui_with_layout(Vec2::new(fw, 30.0), Layout::right_to_left(Align::Center), |ui| {
                    if theme::primary_button(ui, tr("Open as New Document")).clicked() {
                        open_doc = true;
                    }
                    ui.add_space(6.0);
                    if theme::soft_button(ui, "Copy Consensus").clicked() {
                        copy = Some(String::from_utf8_lossy(&c.seq).to_string());
                    }
                    ui.add_space(6.0);
                    if theme::soft_button(ui, tr("Close")).clicked() {
                        close = true;
                    }
                });
            }
        } else {
            ui.add_space(10.0);
            let fw = ui.available_width();
            ui.allocate_ui_with_layout(Vec2::new(fw, 30.0), Layout::right_to_left(Align::Center), |ui| {
                if theme::soft_button(ui, tr("Close")).clicked() {
                    close = true;
                }
                ui.add_space(6.0);
                ui.label(RichText::new("Pick the reads above, tune the overlap thresholds, then press Assemble.").size(11.0).color(theme::TEXT_FAINT()));
            });
        }
    });

    if do_run {
        st.run(docs);
    }
    if let Some(seq) = copy {
        ctx.copy_text(seq);
    }
    if open_doc {
        if let Some(p) = st.product() {
            actions.push(Action::CreateProduct(p));
            close = true;
        }
    }
    !(xclosed || close)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc(id: u64, name: &str, seq: &[u8]) -> DnaDoc {
        let mut d = DnaDoc::new(id, name, seq.to_vec());
        d.filename = name.to_string();
        d
    }

    fn lcg_dna(len: usize, seed: u64) -> Vec<u8> {
        let mut x = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
        (0..len)
            .map(|_| {
                x ^= x << 13;
                x ^= x >> 7;
                x ^= x << 17;
                b"ACGT"[(x % 4) as usize]
            })
            .collect()
    }

    #[test]
    fn state_validates_inputs_runs_and_builds_a_product() {
        let g = lcg_dna(240, 11);
        let d1 = doc(7, "COI fwd read.scf", &g[0..140]);
        let d2 = doc(8, "COI rev read.scf", &sequtil::revcomp(&g[110..240]));
        let docs = vec![d1, d2];
        let mut st = AssembleState::new(&docs, 0);
        assert_eq!(st.docs.len(), 2);
        assert!(st.selected.iter().all(|s| *s), "read-sized documents are preselected");
        // bad numbers are rejected with clear messages
        st.min_overlap = "3".into();
        assert!(st.options().unwrap_err().contains("8 and 500"));
        st.min_overlap = "abc".into();
        assert!(st.run(&docs) == false);
        assert!(st.error.contains("whole number"));
        st.min_overlap = "20".into();
        st.identity = "150".into();
        assert!(st.run(&docs) == false);
        assert!(st.error.contains("50 and 100"));
        st.identity = "90 %".into();
        let opts = st.options().unwrap();
        assert_eq!(opts.min_overlap, 20);
        assert!((opts.min_identity - 0.9).abs() < 1e-6);
        // too few reads selected
        st.selected[1] = false;
        assert!(!st.run(&docs));
        assert!(st.error.contains("at least two"));
        st.selected[1] = true;
        assert!(st.run(&docs));
        assert!(st.result.is_some());
        let c = st.chosen_contig().unwrap().clone();
        assert_eq!(c.len(), 240);
        assert_eq!(c.read_count(), 2);
        assert_eq!(c.seq, g);
        let p = st.product().unwrap();
        assert_eq!(p.name, "COI contig");
        assert_eq!(p.seq, g);
        assert!(!p.circular);
        assert!(p.history_details.contains("reverse complement"));
        assert!(p.extra_parents.contains(&"COI rev read.scf".to_string()));
    }

    fn texts(shapes: &[egui::epaint::ClippedShape]) -> Vec<String> {
        fn walk(shape: &egui::Shape, out: &mut Vec<String>) {
            match shape {
                egui::Shape::Text(ts) => out.push(ts.galley.text().to_string()),
                egui::Shape::Vec(v) => {
                    for s in v {
                        walk(s, out);
                    }
                }
                _ => {}
            }
        }
        let mut out = Vec::new();
        for cs in shapes {
            walk(&cs.shape, &mut out);
        }
        out
    }

    fn text_rect(shapes: &[egui::epaint::ClippedShape], label: &str) -> Option<egui::Rect> {
        fn walk(shape: &egui::Shape, label: &str, out: &mut Option<egui::Rect>) {
            match shape {
                egui::Shape::Text(ts) => {
                    if ts.galley.text().trim() == label {
                        *out = Some(egui::Rect::from_min_size(ts.pos, ts.galley.size()));
                    }
                }
                egui::Shape::Vec(v) => {
                    for s in v {
                        walk(s, label, out);
                    }
                }
                _ => {}
            }
        }
        let mut out = None;
        for cs in shapes {
            walk(&cs.shape, label, &mut out);
        }
        out
    }

    fn trace_doc(id: u64, name: &str, seq: &[u8], quality: &[u8]) -> DnaDoc {
        let mut d = doc(id, name, seq);
        let samples = seq.len() * 10;
        let mut channels: [Vec<f32>; 4] = Default::default();
        for (k, ch) in channels.iter_mut().enumerate() {
            *ch = (0..samples).map(|i| if seq.get(i / 10).map(|&b| (b % 4) as usize) == Some(k) { 0.8 } else { 0.05 }).collect();
        }
        d.trace = Some(genecraft::trace::TraceData {
            samples,
            channels,
            peaks: (0..seq.len()).map(|i| i * 10 + 5).collect(),
            bases: seq.to_vec(),
            quality: quality.to_vec(),
            clipped_left: 0,
            clipped_right: 0,
            version: "ABIF test".to_string(),
            delta_encoded: false,
        });
        d
    }

    #[test]
    fn trims_are_applied_to_the_reads_and_noted_in_the_product() {
        let g = lcg_dna(120, 21);
        let d1 = doc(7, "read A", &g[0..80]);
        let mut junk = b"TTTTTTTTTT".to_vec();
        junk.extend_from_slice(&g[50..120]);
        let d2 = doc(8, "read B", &junk);
        let docs = vec![d1, d2];
        let mut st = AssembleState::new(&docs, 0);
        assert!(st.run(&docs));
        assert_eq!(st.result.as_ref().unwrap().contigs.len(), 2, "the junk head blocks the overlap");
        // ignore the 10 junk bases at the start of read B
        st.trims[1] = ReadTrim { head: 10, tail: 0 };
        assert!(st.run(&docs));
        let c = st.chosen_contig().unwrap().clone();
        assert_eq!(c.read_count(), 2);
        assert_eq!(c.seq, g);
        let p = st.product().unwrap();
        assert!(p.history_details.contains("ignored 10 at the start and 0 at the end"), "{}", p.history_details);
        // trimming everything away is reported
        st.trims[0] = ReadTrim { head: 80, tail: 0 };
        assert!(!st.run(&docs));
        assert!(st.error.contains("After trimming"), "{}", st.error);
    }

    #[test]
    fn auto_trim_button_uses_the_trace_quality() {
        let ctx = egui::Context::default();
        ctx.set_fonts(theme::fonts());
        theme::apply(&ctx, false);
        let g = lcg_dna(40, 5);
        let mut qual = [40u8; 40];
        for q in qual.iter_mut().take(5) {
            *q = 5;
        }
        for q in qual.iter_mut().skip(35) {
            *q = 2;
        }
        let d1 = trace_doc(7, "coi_f.ab1", &g, &qual);
        let d2 = doc(8, "coi_r.fa", &g[20..40]);
        let docs = vec![d1, d2];
        let mut st = AssembleState::new(&docs, 0);
        st.selected = vec![true, true];
        st.q_threshold = "20".to_string();
        assert_eq!(st.trims[0], ReadTrim::default());
        let mut actions: Vec<Action> = Vec::new();
        let mut frame = |st: &mut AssembleState, events: Vec<egui::Event>| {
            let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(1280.0, 1000.0))), events, ..Default::default() };
            ctx.run(input, |cx| {
                assemble_dialog(cx, st, &docs, &mut actions);
            })
        };
        let _ = frame(&mut st, Vec::new());
        let out = frame(&mut st, Vec::new());
        let label = tf("Trim low confidence (< Q{})", &["20"]);
        let pos = text_rect(&out.shapes, &label).expect("auto-trim button for the trace read").center();
        let pointer = |pos: egui::Pos2, pressed: bool| egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE };
        let _ = frame(&mut st, vec![egui::Event::PointerMoved(pos), pointer(pos, true)]);
        let _ = frame(&mut st, vec![pointer(pos, false)]);
        assert_eq!(st.trims[0], ReadTrim { head: 5, tail: 5 }, "bases 1–5 and 36–40 are below Q20");
        // the dialog shows the kept length after trimming
        let out = frame(&mut st, Vec::new());
        let all = texts(&out.shapes);
        assert!(all.iter().any(|t| t == "keeps 30 bp"), "{:?}", all.iter().filter(|t| t.contains("keeps")).collect::<Vec<_>>());
    }

    #[test]
    fn contig_doc_name_strips_read_suffixes() {
        let c = |names: &[&str]| Contig {
            seq: b"ACGT".to_vec(),
            members: names.iter().enumerate().map(|(i, n)| assemble::Member { name: n.to_string(), reversed: false, offset: i, len: 2 }).collect(),
            joins: vec![],
            mismatches: 0,
        };
        // a single read keeps its own (cleaned) name; merged contigs are named after the first read
        assert_eq!(contig_doc_name(&c(&["COI fwd read"])), "COI");
        assert_eq!(contig_doc_name(&c(&["COI rev read"])), "COI");
        assert_eq!(contig_doc_name(&c(&["COI fwd read", "COI rev read"])), "COI contig");
        assert_eq!(contig_doc_name(&c(&["COI rev read", "COI fwd read"])), "COI contig");
        assert_eq!(contig_doc_name(&c(&["SYFP2_CAT_F.scf"])), "SYFP2_CAT_F");
        assert_eq!(contig_doc_name(&c(&["plasmid"])), "plasmid");
        assert_eq!(contig_doc_name(&c(&["my contig"])), "my contig");
        assert_eq!(contig_doc_name(&c(&["COI.fasta", "COI rev.fa"])), "COI contig");
    }
}
