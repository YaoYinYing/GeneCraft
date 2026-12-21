//! Analysis dialogs: ORF finder, codon usage table and the icon gallery.

use genecraft::i18n::t as tr;
use super::dialogs::modal_icon;
use super::icons::{self, Icon};
use super::theme;
use super::{Action, dialogs};
use eframe::egui::text::LayoutJob;
use eframe::egui::{self, Align, Color32, FontId, Layout, RichText, ScrollArea, Stroke, Ui, Vec2};
use genecraft::codon::{self, CodonUsage};
use genecraft::model::{self, DnaDoc, Feature};
use genecraft::orf::{self, Orf, OrfOptions};
use genecraft::rnafold::{self, FoldResult};
use genecraft::sequtil;

// =====================================================================
// ORF finder
// =====================================================================

pub struct OrfState {
    pub min_aa: usize,
    pub require_start: bool,
    pub include_reverse: bool,
    pub results: Vec<Orf>,
    pub selected: Vec<bool>,
    doc_id: u64,
    computed_key: String,
}

impl OrfState {
    pub fn new(doc: &DnaDoc) -> Self {
        let mut st = OrfState {
            min_aa: 50,
            require_start: true,
            include_reverse: true,
            results: Vec::new(),
            selected: Vec::new(),
            doc_id: 0,
            computed_key: String::new(),
        };
        st.run(doc);
        st
    }

    fn opts_key(&self) -> String {
        format!("{}:{}:{}", self.min_aa.max(1), self.require_start, self.include_reverse)
    }

    pub fn run(&mut self, doc: &DnaDoc) {
        let opts = OrfOptions { min_aa: self.min_aa.max(1), require_start: self.require_start, include_reverse: self.include_reverse };
        self.results = orf::find_orfs(&doc.seq, &opts);
        self.selected = vec![true; self.results.len()];
        self.doc_id = doc.doc_id;
        self.computed_key = self.opts_key();
    }

    /// Convert the ticked ORFs into CDS features ready to be added to the document.
    pub fn to_features(&self, doc: &DnaDoc) -> Vec<Feature> {
        let mut out = Vec::new();
        let mut n = 0usize;
        for (i, o) in self.results.iter().enumerate() {
            if !self.selected.get(i).copied().unwrap_or(false) {
                continue;
            }
            n += 1;
            let dir = if o.is_forward() { 1 } else { 2 };
            let name = format!("ORF {} ({} aa)", n, o.len_aa());
            let mut f = Feature::new(0, &name, "CDS", o.start, o.end, dir, model::default_color_for_type("CDS"));
            let note = format!(
                "Open reading frame, {} strand, frame {}, {}–{} bp, {} aa{}",
                if o.is_forward() { "forward" } else { "reverse" },
                o.frame + 1,
                o.start + 1,
                o.end.min(doc.len()),
                o.len_aa(),
                if o.has_stop { "" } else { ", no stop codon (runs to the end of the sequence)" }
            );
            f.set_qualifier("note", &note);
            f.set_qualifier("translation", &o.protein_string());
            out.push(f);
        }
        out
    }
}

pub fn orf_dialog(ctx: &egui::Context, st: &mut OrfState, doc: &DnaDoc, actions: &mut Vec<Action>) -> bool {
    if st.doc_id != doc.doc_id || st.computed_key != st.opts_key() {
        st.run(doc);
    }
    let mut add = false;
    let mut cancel = false;
    let (_, xclosed) = modal_icon(ctx, "orf_dialog", Some(Icon::Orf), tr("Find Open Reading Frames (ORFs)"), 780.0, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("Minimum ORF length:").size(12.5).color(theme::TEXT()));
            ui.add(egui::DragValue::new(&mut st.min_aa).range(1..=100_000).speed(1.0));
            ui.label(RichText::new("amino acids").size(12.0).color(theme::TEXT_MUTED()));
            ui.add_space(12.0);
            ui.checkbox(&mut st.require_start, "Require start codon (ATG)");
            ui.add_space(12.0);
            ui.checkbox(&mut st.include_reverse, "Include reverse strand");
        });
        ui.add_space(8.0);
        let n_fwd = st.results.iter().filter(|o| o.is_forward()).count();
        let n_rev = st.results.len() - n_fwd;
        let selected_count = st.selected.iter().filter(|s| **s).count();
        egui::Frame::NONE
            .fill(theme::BG_SOFT())
            .stroke(Stroke::new(1.0, theme::BORDER_SOFT()))
            .corner_radius(7)
            .show(ui, |ui| {
                egui::Frame::NONE.fill(theme::ACCENT_SOFT()).inner_margin(egui::Margin::symmetric(10, 6)).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(format!(
                                "{} open reading frame{} found in {}",
                                st.results.len(),
                                if st.results.len() == 1 { "" } else { "s" },
                                doc.display_name()
                            ))
                            .font(theme::bold(12.5))
                            .color(theme::ACCENT_DARK()),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.label(
                                RichText::new(format!("{} forward · {} reverse · sequence {} bp", n_fwd, n_rev, sequtil::fmt_int(doc.len())))
                                    .size(11.5)
                                    .color(theme::TEXT_MUTED()),
                            );
                        });
                    });
                });
                ScrollArea::vertical().id_salt("orf_scroll").max_height(330.0).auto_shrink([false, false]).show(ui, |ui| {
                    if st.results.is_empty() {
                        ui.add_space(26.0);
                        ui.vertical_centered(|ui| {
                            ui.label(RichText::new("No open reading frames match these settings.").size(12.5).color(theme::TEXT_MUTED()));
                            ui.label(RichText::new("Try lowering the minimum length or clearing “Require start codon”.").size(11.5).color(theme::TEXT_FAINT()));
                        });
                        ui.add_space(26.0);
                    } else {
                        let all = !st.selected.is_empty() && st.selected.iter().all(|s| *s);
                        egui::Grid::new("orf_grid").num_columns(6).spacing([12.0, 5.0]).striped(true).show(ui, |ui| {
                            let mut all_toggle = all;
                            if ui.checkbox(&mut all_toggle, "").on_hover_text(tr("Select all / none")).changed() {
                                for s in st.selected.iter_mut() {
                                    *s = all_toggle;
                                }
                            }
                            for h in ["Range (bp)", "Strand", "Frame", "Length", "Protein (N-terminal preview)"] {
                                ui.label(RichText::new(h).font(theme::bold(11.0)).color(theme::TEXT_MUTED()));
                            }
                            ui.end_row();
                            for (i, o) in st.results.iter().enumerate() {
                                ui.checkbox(&mut st.selected[i], "");
                                ui.label(RichText::new(o.range_label()).font(theme::mono(11.5)).color(theme::TEXT()));
                                if o.is_forward() {
                                    theme::badge(ui, "forward", theme::GREEN_SOFT(), theme::GREEN());
                                } else {
                                    theme::badge(ui, "reverse", theme::AMBER_SOFT(), theme::AMBER());
                                }
                                ui.label(
                                    RichText::new(format!("{}{}", if o.is_forward() { "+" } else { "-" }, o.frame + 1))
                                        .font(theme::mono(11.5))
                                        .color(theme::TEXT_MUTED()),
                                );
                                ui.label(RichText::new(format!("{} aa · {} bp", o.len_aa(), o.len_nt())).size(11.5).color(theme::TEXT_MUTED()));
                                let preview: String = o.protein.iter().take(44).map(|&b| b as char).collect();
                                let more = if o.len_aa() > 44 { "…" } else { "" };
                                let tail = if o.has_stop { "" } else { "  (no stop)" };
                                ui.label(RichText::new(format!("{}{}{}", preview, more, tail)).font(theme::mono(10.5)).color(theme::TEXT_FAINT()));
                                ui.end_row();
                            }
                        });
                    }
                });
            });
        ui.add_space(8.0);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let ok = selected_count > 0;
            let label = format!("Add {} Feature{}", selected_count, if selected_count == 1 { "" } else { "s" });
            let btn = egui::Button::new(RichText::new(label).color(Color32::WHITE).font(theme::bold(12.5)))
                .fill(if ok { theme::ACCENT() } else { theme::lit(0xb9, 0xc6, 0xd6) })
                .stroke(Stroke::new(1.0, if ok { theme::ACCENT_DARK() } else { theme::lit(0xb9, 0xc6, 0xd6) }))
                .corner_radius(6)
                .min_size(Vec2::new(150.0, 28.0));
            if ui.add_enabled(ok, btn).clicked() {
                add = true;
            }
            ui.add_space(6.0);
            if theme::soft_button(ui, tr("Cancel")).clicked() {
                cancel = true;
            }
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                ui.label(RichText::new(format!("{} of {} selected", selected_count, st.results.len())).size(11.5).color(theme::TEXT_MUTED()));
            });
        });
    });
    if xclosed || cancel {
        return false;
    }
    if add {
        let feats = st.to_features(doc);
        if !feats.is_empty() {
            actions.push(Action::AddOrfs(feats));
        }
        return false;
    }
    true
}

// =====================================================================
// Codon usage table
// =====================================================================

pub struct CodonState {
    /// 0 = whole sequence (frame 1), otherwise index + 1 into the document's CDS features.
    pub source: usize,
    pub usage: CodonUsage,
    key: String,
}

impl CodonState {
    pub fn new(doc: &DnaDoc) -> Self {
        let mut st = CodonState { source: 0, usage: codon::codon_usage(&doc.seq), key: String::new() };
        st.refresh(doc);
        st
    }

    fn cds_list(doc: &DnaDoc) -> Vec<&Feature> {
        doc.features.iter().filter(|f| f.is_cds()).collect()
    }

    fn key_for(&self, doc: &DnaDoc, cds: &[&Feature]) -> String {
        let span = if self.source == 0 { (0, 0) } else { cds[self.source - 1].span() };
        format!("{}:{}:{}:{}:{:?}", doc.doc_id, self.source, doc.len(), cds.len(), span)
    }

    pub fn refresh(&mut self, doc: &DnaDoc) {
        let cds = Self::cds_list(doc);
        if self.source > cds.len() {
            self.source = 0;
        }
        let key = self.key_for(doc, &cds);
        if key == self.key {
            return;
        }
        if self.source == 0 {
            self.usage = codon::codon_usage(&doc.seq);
        } else {
            self.usage = codon::codon_usage(&feature_sequence(doc, cds[self.source - 1]));
        }
        self.key = key;
    }
}

/// Sequence of a feature in its own 5' -> 3' orientation (honours segments, wrap-around and strand).
fn feature_sequence(doc: &DnaDoc, f: &Feature) -> Vec<u8> {
    let len = doc.len();
    if len == 0 {
        return Vec::new();
    }
    let mut dna: Vec<u8> = Vec::new();
    for seg in &f.segments {
        let mut remaining = seg.end.saturating_sub(seg.start);
        let mut pos = seg.start;
        while remaining > 0 {
            let a = pos % len;
            let chunk = remaining.min(len - a);
            dna.extend_from_slice(&doc.seq[a..a + chunk]);
            pos += chunk;
            remaining -= chunk;
        }
    }
    if f.directionality == 2 {
        dna = sequtil::revcomp(&dna);
    }
    let skip = f.qualifier("codon_start").and_then(|v| v.trim().parse::<usize>().ok()).unwrap_or(1).saturating_sub(1) % 3;
    if skip > 0 && skip < dna.len() {
        dna.drain(..skip);
    }
    dna
}

fn codon_job(codon: &[u8; 3], size: f32) -> LayoutJob {
    let mut job = LayoutJob::default();
    for &b in codon {
        let col = match b {
            b'A' => theme::GREEN(),
            b'T' => theme::RED(),
            b'G' => theme::AMBER(),
            b'C' => theme::ACCENT(),
            _ => theme::TEXT(),
        };
        job.append(
            &(b as char).to_string(),
            0.0,
            egui::TextFormat { font_id: theme::mono_bold(size), color: col, ..Default::default() },
        );
    }
    job
}

/// Tab-separated codon usage table (for spreadsheets).
pub fn usage_tsv(u: &CodonUsage) -> String {
    let mut s = String::from("Amino acid\tCodon\tCount\tPer 1000\tFraction\n");
    for g in &u.groups {
        for c in &g.codons {
            s.push_str(&format!(
                "{} ({})\t{}\t{}\t{:.1}\t{:.3}\n",
                g.name,
                g.aa as char,
                String::from_utf8_lossy(&c.codon),
                c.count,
                c.per_thousand,
                c.fraction
            ));
        }
    }
    s
}

pub fn codon_dialog(ctx: &egui::Context, st: &mut CodonState, doc: &DnaDoc, _actions: &mut Vec<Action>) -> bool {
    st.refresh(doc);
    let cds = CodonState::cds_list(doc);
    let mut close = false;
    let mut copy = false;
    let source_before = st.source;
    let (_, xclosed) = modal_icon(ctx, "codon_dialog", Some(Icon::Codon), tr("Codon Usage Table"), 800.0, |ui| {
        ui.horizontal(|ui| {
            ui.label(RichText::new("Sequence:").size(12.5).color(theme::TEXT()));
            let sel_text = if st.source == 0 {
                "Whole sequence (frame 1)".to_string()
            } else {
                let f = cds[st.source - 1];
                let sp = f.span();
                format!("CDS: {} ({}–{}{})", f.name, sp.0 + 1, sp.1, if f.directionality == 2 { ", reverse" } else { "" })
            };
            egui::ComboBox::from_id_salt("codon_source_combo").selected_text(sel_text).width(300.0).show_ui(ui, |ui| {
                ui.selectable_value(&mut st.source, 0, "Whole sequence (frame 1)");
                for (i, f) in cds.iter().enumerate() {
                    let sp = f.span();
                    let label = format!("CDS: {} ({}–{}{})", f.name, sp.0 + 1, sp.1, if f.directionality == 2 { ", reverse" } else { "" });
                    ui.selectable_value(&mut st.source, i + 1, label);
                }
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                theme::badge(ui, &format!("GC3 {:.1}%", st.usage.gc3), theme::ACCENT_SOFT(), theme::ACCENT());
                ui.add_space(4.0);
                theme::badge(ui, &format!("GC {:.1}%", st.usage.gc), theme::GREEN_SOFT(), theme::GREEN());
                ui.add_space(4.0);
                theme::badge(
                    ui,
                    &format!("{} codons", sequtil::fmt_int(st.usage.total_codons as usize)),
                    theme::lit(0xea, 0xef, 0xf5),
                    theme::lit(0x3d, 0x4a, 0x5c),
                );
            });
        });
        if st.source == 0 {
            // the numbers below are counted from every base of the whole sequence, not from a CDS
            ui.label(RichText::new(tr("Whole sequence, frame 1 — includes non-coding bases")).size(11.0).color(theme::TEXT_MUTED()));
        }
        ui.add_space(8.0);
        egui::Frame::NONE
            .fill(theme::BG_SOFT())
            .stroke(Stroke::new(1.0, theme::BORDER_SOFT()))
            .corner_radius(7)
            .show(ui, |ui| {
                ScrollArea::vertical().id_salt("codon_scroll").max_height(370.0).auto_shrink([false, false]).show(ui, |ui| {
                    if st.usage.total_codons == 0 {
                        ui.add_space(26.0);
                        ui.vertical_centered(|ui| {
                            ui.label(RichText::new("No complete codons to count in this sequence.").size(12.5).color(theme::TEXT_MUTED()));
                        });
                        ui.add_space(26.0);
                    }
                    egui::Grid::new("codon_grid").num_columns(5).spacing([14.0, 3.0]).striped(true).show(ui, |ui| {
                        for h in ["Amino acid", "Codon", "Count", "Per 1,000", "Share of amino acid"] {
                            ui.label(RichText::new(h).font(theme::bold(11.0)).color(theme::TEXT_MUTED()));
                        }
                        ui.end_row();
                        for g in &st.usage.groups {
                            let active = g.total > 0;
                            for (j, c) in g.codons.iter().enumerate() {
                                ui.allocate_ui_with_layout(Vec2::new(118.0, 18.0), Layout::left_to_right(Align::Center), |ui| {
                                    if j == 0 {
                                        let name_col = if active { theme::TEXT() } else { theme::TEXT_FAINT() };
                                        ui.label(RichText::new(g.name).font(theme::bold(12.0)).color(name_col));
                                        ui.add_space(4.0);
                                        ui.label(RichText::new((g.aa as char).to_string()).font(theme::mono(11.0)).color(theme::TEXT_MUTED()));
                                    }
                                });
                                ui.allocate_ui_with_layout(Vec2::new(46.0, 18.0), Layout::left_to_right(Align::Center), |ui| {
                                    ui.add(egui::Label::new(codon_job(&c.codon, 12.0)));
                                });
                                ui.allocate_ui_with_layout(Vec2::new(48.0, 18.0), Layout::right_to_left(Align::Center), |ui| {
                                    ui.label(
                                        RichText::new(c.count.to_string())
                                            .font(theme::mono(11.5))
                                            .color(if c.count > 0 { theme::TEXT() } else { theme::TEXT_FAINT() }),
                                    );
                                });
                                ui.allocate_ui_with_layout(Vec2::new(60.0, 18.0), Layout::right_to_left(Align::Center), |ui| {
                                    ui.label(RichText::new(format!("{:.1}", c.per_thousand)).font(theme::mono(11.5)).color(theme::TEXT_MUTED()));
                                });
                                ui.allocate_ui_with_layout(Vec2::new(220.0, 18.0), Layout::left_to_right(Align::Center), |ui| {
                                    let (r, _) = ui.allocate_exact_size(Vec2::new(128.0, 8.0), egui::Sense::hover());
                                    ui.painter().rect_filled(r, 4.0, if theme::is_dark() { theme::lit(0x2a, 0x36, 0x44) } else { theme::lit(0xe4, 0xea, 0xf2) });
                                    if c.count > 0 {
                                        let w = (r.width() * c.fraction.clamp(0.0, 1.0)).max(3.0);
                                        let fr = egui::Rect::from_min_size(r.min, Vec2::new(w, r.height()));
                                        ui.painter().rect_filled(fr, 4.0, theme::ACCENT());
                                    }
                                    ui.add_space(6.0);
                                    ui.label(
                                        RichText::new(if c.count > 0 { format!("{:.0}%", c.fraction * 100.0) } else { "—".to_string() })
                                            .font(theme::mono(11.0))
                                            .color(if c.count > 0 { theme::TEXT_MUTED() } else { theme::TEXT_FAINT() }),
                                    );
                                });
                                ui.end_row();
                            }
                        }
                    });
                });
            });
        ui.add_space(8.0);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if theme::soft_button(ui, tr("Close")).clicked() {
                close = true;
            }
            ui.add_space(6.0);
            if theme::soft_button(ui, "Copy Table").clicked() {
                copy = true;
            }
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                ui.label(
                    RichText::new(format!(
                        "{} of 64 codons used · “Copy Table” puts a tab-separated table on the clipboard",
                        st.usage.distinct_codons()
                    ))
                    .size(11.5)
                    .color(theme::TEXT_MUTED()),
                );
            });
        });
    });
    if copy {
        ctx.copy_text(usage_tsv(&st.usage));
    }
    if st.source != source_before {
        st.refresh(doc);
    }
    !(xclosed || close)
}

// =====================================================================
// Icon gallery (previews every bundled SVG icon)
// =====================================================================

pub fn icon_sheet_dialog(ctx: &egui::Context) -> bool {
    let (_, closed) = modal_icon(ctx, "icon_sheet", Some(Icon::HistEdit), tr("Icon Gallery"), 660.0, |ui| {
        ui.label(
            RichText::new(format!(
                "{} interface icons, each drawn from its own SVG file in assets/icons and tinted through currentColor.",
                Icon::ALL.len()
            ))
            .size(12.0)
            .color(theme::TEXT_MUTED()),
        );
        ui.add_space(10.0);
        icons::sheet(ui);
    });
    !closed
}

// =====================================================================
// RNA secondary structure (folding)
// =====================================================================

pub struct FoldState {
    pub result: FoldResult,
    pub folded_len: usize,
    pub total_len: usize,
    key: String,
}

impl FoldState {
    pub fn new(doc: &DnaDoc) -> Self {
        let mut st = FoldState {
            result: rnafold::fold(&doc.seq),
            folded_len: 0,
            total_len: doc.len(),
            key: String::new(),
        };
        st.folded_len = st.result.len;
        st.key = st.key_for(doc);
        st
    }

    /// Cheap fingerprint of the folded input (id, length, first/last bases).
    fn key_for(&self, doc: &DnaDoc) -> String {
        let n = doc.seq.len();
        let head: String = doc.seq.iter().take(24).map(|&b| b as char).collect();
        let tail: String = doc.seq.iter().skip(n.saturating_sub(24)).map(|&b| b as char).collect();
        format!("{}:{}:{}:{}", doc.doc_id, n, head, tail)
    }

    pub fn refresh(&mut self, doc: &DnaDoc) {
        let k = self.key_for(doc);
        if k == self.key {
            return;
        }
        self.result = rnafold::fold(&doc.seq);
        self.folded_len = self.result.len;
        self.total_len = doc.len();
        self.key = k;
    }
}

/// Draw the base-pair arcs above a line of bases (letters when they fit, ticks otherwise).
fn fold_arc_diagram(ui: &mut Ui, seq: &[u8], res: &FoldResult) {
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 150.0), egui::Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, 7.0, theme::BG_SOFT());
    p.rect_stroke(rect, 7.0, Stroke::new(1.0, theme::BORDER_SOFT()), egui::StrokeKind::Inside);
    let n = res.len;
    if n == 0 {
        p.text(rect.center(), egui::Align2::CENTER_CENTER, "Nothing to fold", FontId::proportional(12.0), theme::TEXT_MUTED());
        return;
    }
    let left = rect.left() + 14.0;
    let right = rect.right() - 14.0;
    let base_y = rect.bottom() - 22.0;
    let x_of = |i: usize| -> f32 {
        if n <= 1 {
            (left + right) * 0.5
        } else {
            left + (right - left) * i as f32 / (n - 1) as f32
        }
    };
    p.line_segment([egui::pos2(left, base_y), egui::pos2(right, base_y)], Stroke::new(2.0, theme::BACKBONE()));
    if n <= 110 {
        let fs = ((right - left) / n as f32 * 0.95).clamp(6.0, 11.0);
        for i in 0..n {
            let b = seq.get(i).copied().unwrap_or(b'N').to_ascii_uppercase();
            let col = match b {
                b'A' => theme::GREEN(),
                b'T' | b'U' => theme::RED(),
                b'G' => theme::AMBER(),
                b'C' => theme::ACCENT(),
                _ => theme::TEXT_MUTED(),
            };
            p.text(egui::pos2(x_of(i), base_y + 10.0), egui::Align2::CENTER_CENTER, (b as char).to_string(), FontId::monospace(fs), col);
        }
    } else {
        for i in 0..n {
            let x = x_of(i);
            p.line_segment([egui::pos2(x, base_y - 2.0), egui::pos2(x, base_y + 2.0)], Stroke::new(1.0, theme::BACKBONE().gamma_multiply(0.5)));
        }
    }
    let max_h = rect.height() - 34.0;
    for &(i, j) in &res.pairs {
        let wobble = matches!(
            (seq.get(i).map(|b| b.to_ascii_uppercase()), seq.get(j).map(|b| b.to_ascii_uppercase())),
            (Some(b'G'), Some(b'T' | b'U')) | (Some(b'T' | b'U'), Some(b'G'))
        );
        let col = if wobble { theme::AMBER() } else { theme::ACCENT() };
        let (xi, xj) = (x_of(i), x_of(j));
        let h = (((j - i) as f32 / n as f32) * max_h * 1.15 + 6.0).min(max_h);
        let cx = (xi + xj) * 0.5;
        let half = (xj - xi) * 0.5;
        let steps = 20;
        let pts: Vec<egui::Pos2> = (0..=steps)
            .map(|t| {
                let th = std::f32::consts::PI * (1.0 - t as f32 / steps as f32);
                egui::pos2(cx + half * th.cos(), base_y - h * th.sin())
            })
            .collect();
        p.add(egui::Shape::line(pts, Stroke::new(1.5, col.gamma_multiply(0.85))));
    }
}

pub fn fold_dialog(ctx: &egui::Context, st: &mut FoldState, doc: &DnaDoc, actions: &mut Vec<Action>) -> bool {
    st.refresh(doc);
    let mut close = false;
    let mut copy = false;
    let mut open_viewer = false;
    let (_, xclosed) = modal_icon(ctx, "fold_dialog", Some(Icon::Fold), tr("RNA Secondary Structure"), 800.0, |ui| {
        ui.horizontal(|ui| {
            ui.label(RichText::new(format!("Nussinov-style folding of {}", doc.display_name())).font(theme::bold(12.5)).color(theme::TEXT()));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                theme::badge(ui, &format!("{} base pairs", st.result.pair_count()), theme::ACCENT_SOFT(), theme::ACCENT());
                ui.add_space(4.0);
                theme::badge(ui, &format!("{:.0}% paired", st.result.paired_percent()), theme::GREEN_SOFT(), theme::GREEN());
                ui.add_space(4.0);
                theme::badge(ui, &format!("{} nt folded", st.folded_len), theme::lit(0xea, 0xef, 0xf5), theme::lit(0x3d, 0x4a, 0x5c));
            });
        });
        if st.total_len > st.folded_len {
            ui.add_space(4.0);
            ui.label(
                RichText::new(format!(
                    "{} is {} nt long; only the first {} bases were folded (the folding search is limited to {} nt).",
                    doc.display_name(),
                    sequtil::fmt_int(st.total_len),
                    st.folded_len,
                    rnafold::MAX_FOLD_LEN
                ))
                .size(11.5)
                .color(theme::AMBER()),
            );
        }
        ui.add_space(8.0);
        fold_arc_diagram(ui, &doc.seq, &st.result);
        ui.add_space(10.0);
        let db = st.result.dot_bracket_string();
        let seqstr: String = doc.seq[..st.folded_len.min(doc.seq.len())].iter().map(|&b| (b as char).to_ascii_uppercase()).collect();
        egui::Frame::NONE
            .fill(theme::BG_SOFT())
            .stroke(Stroke::new(1.0, theme::BORDER_SOFT()))
            .corner_radius(7)
            .show(ui, |ui| {
                ScrollArea::vertical().id_salt("fold_scroll").max_height(148.0).auto_shrink([false, false]).show(ui, |ui| {
                    ui.add_space(6.0);
                    let chunk = 60usize;
                    let mut start = 0usize;
                    while start < seqstr.len() {
                        let end = (start + chunk).min(seqstr.len());
                        ui.horizontal(|ui| {
                            ui.add_space(8.0);
                            ui.label(RichText::new(format!("{:>4}  {}", start + 1, &seqstr[start..end])).font(theme::mono(12.0)).color(theme::TEXT()));
                        });
                        ui.horizontal(|ui| {
                            ui.add_space(8.0);
                            ui.label(RichText::new(format!("      {}", &db[start..end])).font(theme::mono_bold(12.0)).color(theme::ACCENT()));
                        });
                        start = end;
                    }
                    ui.add_space(6.0);
                });
            });
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(format!(
                    "{} Watson–Crick pairs (GC/AU) · {} wobble pairs (GU) · {} unpaired bases",
                    st.result.wc_pairs,
                    st.result.wobble_pairs,
                    st.folded_len.saturating_sub(st.result.pair_count() * 2)
                ))
                .size(11.5)
                .color(theme::TEXT_MUTED()),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(RichText::new("( ) paired   ·   . unpaired   ·   amber arc = GU wobble").size(11.0).color(theme::TEXT_FAINT()));
            });
        });
        ui.add_space(8.0);
        let fw = ui.available_width();
        ui.allocate_ui_with_layout(Vec2::new(fw, 30.0), Layout::right_to_left(Align::Center), |ui| {
            if theme::soft_button(ui, tr("Close")).clicked() {
                close = true;
            }
            ui.add_space(6.0);
            if theme::soft_button(ui, "Copy Dot-Bracket").clicked() {
                copy = true;
            }
            ui.add_space(6.0);
            if theme::primary_button(ui, tr("Open in Molecule Viewer")).on_hover_text("Build a 3D model of this fold and open it in the molecule viewer").clicked() {
                open_viewer = true;
            }
        });
    });
    if copy {
        ctx.copy_text(st.result.dot_bracket_string());
    }
    if open_viewer {
        let mol = super::molview::MolViewState::from_fold(&doc.display_name(), &doc.seq, &st.result);
        actions.push(Action::OpenMolView(Box::new(mol)));
    }
    !(xclosed || close)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Collect the text of every text shape emitted during a pass.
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

    #[test]
    fn codon_dialog_says_when_it_counts_the_whole_sequence_in_frame_1() {
        let ctx = egui::Context::default();
        ctx.set_fonts(theme::fonts());
        theme::apply(&ctx, false);
        let mut doc = crate::samples::load_sample(&crate::samples::SAMPLES[0], 1).expect("sample");
        doc.features.push(Feature::new(99, "test CDS", "CDS", 0, 30, 1, "#2b8f54"));
        let mut st = CodonState::new(&doc);
        assert_eq!(st.source, 0);
        let mut actions: Vec<Action> = Vec::new();
        // egui needs one pass to lay the modal out before its text shapes appear
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            codon_dialog(ctx, &mut st, &doc, &mut actions);
        });
        let out = ctx.run(egui::RawInput::default(), |ctx| {
            codon_dialog(ctx, &mut st, &doc, &mut actions);
        });
        let all = texts(&out.shapes);
        let wording = "Whole sequence, frame 1 — includes non-coding bases";
        assert!(all.iter().any(|t| t == wording), "frame-1 wording is shown: {:?}", all.iter().filter(|t| t.contains("frame") || t.contains("Whole")).collect::<Vec<_>>());
        // the TSV export is unchanged: header + 64 codons, no extra note line
        assert_eq!(usage_tsv(&st.usage).lines().count(), 65, "header + 64 codons");
        // switching to a CDS feature replaces the note: the numbers then describe that feature only
        st.source = 1;
        st.refresh(&doc);
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            codon_dialog(ctx, &mut st, &doc, &mut actions);
        });
        let out = ctx.run(egui::RawInput::default(), |ctx| {
            codon_dialog(ctx, &mut st, &doc, &mut actions);
        });
        let all = texts(&out.shapes);
        assert!(all.iter().all(|t| t != wording), "the whole-sequence note is gone for a CDS source");
    }
}
