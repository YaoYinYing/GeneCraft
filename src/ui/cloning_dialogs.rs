//! Cloning simulation dialogs: restriction cloning, PCR, Golden Gate assembly and gel setup.

use genecraft::i18n::t as tr;
use super::dialogs::{field_label, modal, status_box};
use super::theme;
use super::{Action, PrimerDraft, ProductData};
use eframe::egui::{self, Align, Align2, Color32, FontId, Layout, Pos2, Rect, Stroke, Ui, Vec2};
use genecraft::cloning::{self, CloningEval, GgEval, PcrEval};
use genecraft::enzymes::EnzymeRow;
use genecraft::model::{self, DnaDoc, HistoryKind};
use genecraft::samples;
use genecraft::sequtil;

// =====================================================================
// Source documents shared by cloning and Golden Gate dialogs
// =====================================================================

#[derive(Clone)]
pub struct SourceDoc {
    pub label: String,
    pub short: String,
    pub doc: DnaDoc,
    pub is_open: bool,
}

pub fn build_sources(open_docs: &[DnaDoc]) -> Vec<SourceDoc> {
    let mut v: Vec<SourceDoc> = Vec::new();
    for d in open_docs {
        v.push(SourceDoc {
            label: format!("Open: {} ({} bp)", d.display_name(), sequtil::fmt_int(d.len())),
            short: d.display_name(),
            doc: d.clone(),
            is_open: true,
        });
    }
    for s in samples::SAMPLES {
        if let Ok(d) = samples::load_sample(s, 0) {
            v.push(SourceDoc {
                label: format!("Sample: {} ({} bp)", s.name, sequtil::fmt_int(d.len())),
                short: d.display_name(),
                doc: d,
                is_open: false,
            });
        }
    }
    v
}

fn action_button(ui: &mut Ui, label: &str, enabled: bool, min_w: f32) -> bool {
    let btn = egui::Button::new(egui::RichText::new(label).color(Color32::WHITE).font(theme::bold(12.5)))
        .fill(if enabled { theme::ACCENT() } else { theme::lit(0xb9, 0xc6, 0xd6) })
        .stroke(Stroke::new(1.0, if enabled { theme::ACCENT_DARK() } else { theme::lit(0xb9, 0xc6, 0xd6) }))
        .corner_radius(6)
        .min_size(Vec2::new(min_w, 28.0));
    ui.add_enabled(enabled, btn).clicked()
}

pub(crate) fn dialog_footer(ui: &mut Ui, closed: &mut bool, ok_label: &str, ready: bool, ok_clicked: &mut bool, extra: impl FnOnce(&mut Ui)) {
    ui.add_space(8.0);
    theme::hline(ui, theme::BORDER_SOFT());
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        extra(ui);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if action_button(ui, ok_label, ready, 100.0) {
                *ok_clicked = true;
            }
            ui.add_space(6.0);
            if theme::soft_button(ui, tr("Cancel")).clicked() {
                *closed = true;
            }
        });
    });
}

// =====================================================================
// Restriction cloning
// =====================================================================

pub struct CloningState {
    pub sources: Vec<SourceDoc>,
    pub vector_idx: usize,
    pub insert_idx: usize,
    pub v_e1: String,
    pub v_e2: String,
    pub f_e1: String,
    pub f_e2: String,
    pub replace_arc: bool,
    pub reverse: bool,
    pub auto_orientation: bool,
    pub product_name: String,
    pub product_name_edited: bool,
    pub eval: Option<CloningEval>,
    pub dirty: bool,
}

impl CloningState {
    pub fn new(open_docs: &[DnaDoc], active: usize) -> Self {
        let sources = build_sources(open_docs);
        let vector_idx = active.min(sources.len().saturating_sub(1));
        let mut insert_idx = sources
            .iter()
            .position(|s| s.label.contains("RepB SalI-KpnI insert"))
            .unwrap_or(usize::MAX);
        if insert_idx == usize::MAX || insert_idx == vector_idx {
            insert_idx = sources
                .iter()
                .enumerate()
                .find(|(i, s)| *i != vector_idx && !s.doc.is_circular() && s.is_open)
                .or_else(|| sources.iter().enumerate().find(|(i, s)| *i != vector_idx && !s.doc.is_circular()))
                .map(|(i, _)| i)
                .unwrap_or((vector_idx + 1).min(sources.len().saturating_sub(1)));
        }
        CloningState {
            sources,
            vector_idx,
            insert_idx,
            v_e1: "KpnI".to_string(),
            v_e2: "SalI".to_string(),
            f_e1: "SalI".to_string(),
            f_e2: "KpnI".to_string(),
            replace_arc: true,
            reverse: false,
            auto_orientation: true,
            product_name: String::new(),
            product_name_edited: false,
            eval: None,
            dirty: true,
        }
    }
    pub fn vector(&self) -> &DnaDoc {
        &self.sources[self.vector_idx].doc
    }
    pub fn insert(&self) -> &DnaDoc {
        &self.sources[self.insert_idx].doc
    }
    pub fn refresh(&mut self) {
        if self.sources.is_empty() {
            return;
        }
        if self.vector_idx >= self.sources.len() {
            self.vector_idx = 0;
        }
        if self.insert_idx >= self.sources.len() {
            self.insert_idx = (self.vector_idx + 1).min(self.sources.len() - 1);
        }
        let ev = cloning::evaluate_restriction_cloning(
            self.vector(),
            self.insert(),
            &self.v_e1,
            &self.v_e2,
            &self.f_e1,
            &self.f_e2,
            self.replace_arc,
            self.reverse,
            &self.product_name,
        );
        if self.auto_orientation && ev.vector_has_sites && ev.fragment_has_sites {
            if !ev.forward_ok && ev.reverse_ok && !self.reverse {
                self.reverse = true;
                self.eval = None;
                self.refresh();
                return;
            }
            if ev.forward_ok && !ev.reverse_ok && self.reverse {
                self.reverse = false;
                self.eval = None;
                self.refresh();
                return;
            }
            if ev.forward_ok || ev.reverse_ok {
                self.auto_orientation = false;
            }
        }
        if !self.product_name_edited {
            let v = self.vector().display_name();
            let i = self.insert().display_name();
            self.product_name = cloning::suggest_product_name(&v, &i);
        }
        self.eval = Some(ev);
        self.dirty = false;
    }
}

fn draw_arc_segment(p: &egui::Painter, c: Pos2, r: f32, a0: f32, a1: f32, col: Color32, w: f32) {
    let n = ((a1 - a0).abs() * 14.0) as usize + 4;
    let pts: Vec<Pos2> = (0..=n)
        .map(|i| {
            let a = a0 + (a1 - a0) * i as f32 / n as f32;
            Pos2::new(c.x + a.cos() * r, c.y + a.sin() * r)
        })
        .collect();
    p.add(egui::Shape::line(pts, Stroke::new(w, col)));
}

pub fn cloning_dialog(ctx: &egui::Context, st: &mut CloningState, actions: &mut Vec<Action>) -> bool {
    if st.dirty || st.eval.is_none() {
        st.refresh();
    }
    let mut closed = false;
    let mut clone_now = false;
    let (_, xclosed) = modal(ctx, "cloning_dialog", tr("Restriction and Insertion Cloning: Insert Fragment"), 980.0, |ui| {
        ui.horizontal_top(|ui| {
            // ---------------- left: diagrams ----------------
            ui.vertical(|ui| {
                ui.set_width(580.0);
                let ev = st.eval.clone();
                // Vector panel
                egui::Frame::NONE.fill(theme::BG_SOFT()).stroke(Stroke::new(1.0, theme::BORDER_SOFT())).corner_radius(8).inner_margin(egui::Margin::symmetric(10, 8)).show(ui, |ui| {
                    ui.set_width(560.0);
                    let vdoc = st.vector().clone();
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new(tr("Vector")).font(theme::bold(11.0)).color(theme::TEXT_MUTED()));
                        ui.label(
                            egui::RichText::new(format!(
                                "{}  ·  {} bp  ·  {} cut site(s)",
                                vdoc.display_name(),
                                sequtil::fmt_int(vdoc.len()),
                                ev.as_ref().map(|e| e.vector_cuts.len()).unwrap_or(0)
                            ))
                            .size(11.5)
                            .color(theme::TEXT()),
                        );
                    });
                    let (rect, _) = ui.allocate_exact_size(Vec2::new(560.0, 132.0), egui::Sense::hover());
                    let p = ui.painter_at(rect);
                    let c = Pos2::new(rect.left() + 74.0, rect.center().y + 2.0);
                    let r = 40.0;
                    let len = vdoc.len().max(1) as f32;
                    let ang = |x: f32| -> f32 { x / len * std::f32::consts::TAU - std::f32::consts::FRAC_PI_2 };
                    p.circle_stroke(c, r, Stroke::new(3.0, theme::lit(0xc3, 0xcc, 0xd7)));
                    if let Some(e) = &ev {
                        if e.vector_cuts.len() == 2 {
                            let ta = e.vector_cuts[0].rem_euclid(vdoc.len() as i64) as f32;
                            let tb = e.vector_cuts[1].rem_euclid(vdoc.len() as i64) as f32;
                            let (a, b) = if st.replace_arc { (ta, tb) } else { (tb, ta) };
                            let a0 = ang(a);
                            let mut span = ang(b) - a0;
                            if span <= 0.0 {
                                span += std::f32::consts::TAU;
                            }
                            draw_arc_segment(&p, c, r, a0, a0 + span, theme::lit(0xe0, 0x8a, 0x2e), 6.0);
                            draw_arc_segment(&p, c, r, a0 + span, a0 + std::f32::consts::TAU, theme::lit(0x7a, 0x8b, 0xa0), 5.0);
                            let mut d = (ang(ta) - ang(tb)).abs();
                            if d > std::f32::consts::PI {
                                d = std::f32::consts::TAU - d;
                            }
                            let close = d < 0.30;
                            let items = [
                                (ta, e.v_e1_name.as_str(), e.vector_cuts[0], if close { -0.17 } else { 0.0 }),
                                (tb, e.v_e2_name.as_str(), e.vector_cuts[1], if close { 0.17 } else { 0.0 }),
                            ];
                            for (cut, lbl, raw, da) in items {
                                let aa = ang(cut);
                                let p0 = Pos2::new(c.x + aa.cos() * (r + 3.0), c.y + aa.sin() * (r + 3.0));
                                let p1 = Pos2::new(c.x + aa.cos() * (r + 12.0), c.y + aa.sin() * (r + 12.0));
                                p.line_segment([p0, p1], Stroke::new(2.0, theme::ACCENT()));
                                let la = aa + da;
                                p.text(
                                    Pos2::new(c.x + la.cos() * (r + 27.0), c.y + la.sin() * (r + 27.0)),
                                    Align2::CENTER_CENTER,
                                    format!("{} ({})", lbl, raw),
                                    FontId::proportional(10.0),
                                    theme::ACCENT(),
                                );
                            }
                        }
                    }
                    p.text(c + Vec2::new(0.0, -6.0), Align2::CENTER_CENTER, vdoc.display_name(), theme::bold(11.5), theme::TEXT());
                    p.text(c + Vec2::new(0.0, 9.0), Align2::CENTER_CENTER, format!("{} bp", vdoc.len()), FontId::proportional(10.0), theme::TEXT_MUTED());
                    let tx = rect.left() + 190.0;
                    p.text(Pos2::new(tx, rect.top() + 22.0), Align2::LEFT_CENTER, format!("Vector: {}", vdoc.display_name()), theme::bold(12.0), theme::TEXT());
                    if let Some(e) = &ev {
                        if !e.v_e1_name.is_empty() {
                            p.text(Pos2::new(tx, rect.top() + 42.0), Align2::LEFT_CENTER, format!("Cut with {} and {}", e.v_e1_name, e.v_e2_name), FontId::proportional(11.5), theme::TEXT_MUTED());
                        }
                        if e.replaced_len > 0 {
                            p.text(Pos2::new(tx, rect.top() + 60.0), Align2::LEFT_CENTER, format!("Region to replace: {}", e.replaced_label), FontId::proportional(11.0), theme::lit(0x9a, 0x5b, 0x12));
                            p.text(Pos2::new(tx, rect.top() + 76.0), Align2::LEFT_CENTER, format!("Vector backbone kept: {} bp", e.kept_len), FontId::proportional(11.0), theme::TEXT_MUTED());
                        }
                    }
                    for (i, m) in ev.as_ref().map(|e| e.messages.clone()).unwrap_or_default().iter().take(2).enumerate() {
                        p.text(Pos2::new(tx, rect.top() + 98.0 + i as f32 * 14.0), Align2::LEFT_CENTER, m, FontId::proportional(11.0), theme::RED());
                    }
                });
                ui.add_space(6.0);
                // Fragment panel
                egui::Frame::NONE.fill(theme::BG_SOFT()).stroke(Stroke::new(1.0, theme::BORDER_SOFT())).corner_radius(8).inner_margin(egui::Margin::symmetric(10, 8)).show(ui, |ui| {
                    ui.set_width(560.0);
                    let idoc = st.insert().clone();
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new("Fragment").font(theme::bold(11.0)).color(theme::TEXT_MUTED()));
                        ui.label(
                            egui::RichText::new(format!(
                                "{}  ·  {} bp  ·  {}",
                                idoc.display_name(),
                                sequtil::fmt_int(idoc.len()),
                                if idoc.is_circular() { "circular" } else { "linear" }
                            ))
                            .size(11.5)
                            .color(theme::TEXT()),
                        );
                    });
                    let (rect, _) = ui.allocate_exact_size(Vec2::new(560.0, 104.0), egui::Sense::hover());
                    let p = ui.painter_at(rect);
                    let x0 = rect.left() + 14.0;
                    let x1 = rect.right() - 14.0;
                    let cy = rect.center().y - 4.0;
                    let ilen = idoc.len().max(1) as f32;
                    let xf = |pos: f32| -> f32 { x0 + (pos / ilen).clamp(0.0, 1.0) * (x1 - x0) };
                    p.rect_filled(Rect::from_min_max(Pos2::new(x0, cy - 9.0), Pos2::new(x1, cy + 9.0)), 4.0, theme::lit(0xd5, 0xdd, 0xe6));
                    if let Some(e) = &ev {
                        if e.frag_cuts.len() == 2 && e.frag_len > 0 {
                            let fa = e.frag_cuts[0].min(e.frag_cuts[1]);
                            let fb = e.frag_cuts[0].max(e.frag_cuts[1]);
                            let rx0 = xf(fa as f32);
                            let rx1 = xf(fb as f32).max(rx0 + 6.0);
                            let fill = if st.reverse { theme::lit(0xc4, 0xb0, 0xf0) } else { theme::lit(0xa8, 0xdc, 0xb8) };
                            let outline = if st.reverse { theme::lit(0x6d, 0x28, 0xc9) } else { theme::lit(0x2b, 0x8f, 0x54) };
                            let rct = Rect::from_min_max(Pos2::new(rx0, cy - 9.0), Pos2::new(rx1, cy + 9.0));
                            p.rect_filled(rct, 4.0, fill);
                            p.rect_stroke(rct, 4.0, Stroke::new(1.2, outline), egui::StrokeKind::Inside);
                            let dir_txt = if st.reverse { "◀  insert (reverse orientation)" } else { "insert (forward orientation)  ▶" };
                            p.text(rct.center(), Align2::CENTER_CENTER, dir_txt, theme::bold(10.0), outline);
                            for (cut, lbl, raw) in [(e.frag_cuts[0], e.f_e1_name.as_str(), e.frag_site_positions.first()), (e.frag_cuts[1], e.f_e2_name.as_str(), e.frag_site_positions.get(1))] {
                                let xx = xf(cut as f32);
                                p.line_segment([Pos2::new(xx, cy - 15.0), Pos2::new(xx, cy + 15.0)], Stroke::new(1.8, theme::ACCENT()));
                                let pos_txt = raw.map(|p| format!(" ({})", p)).unwrap_or_default();
                                let txt = format!("{}{}", lbl, pos_txt);
                                let tw = p.layout_no_wrap(txt.clone(), FontId::proportional(10.0), theme::ACCENT()).size().x;
                                let lx = xx.clamp(rect.left() + tw * 0.5 + 2.0, rect.right() - tw * 0.5 - 2.0);
                                p.text(Pos2::new(lx, cy + 28.0), Align2::CENTER_CENTER, txt, FontId::proportional(10.0), theme::ACCENT());
                            }
                        }
                    }
                });
                ui.add_space(6.0);
                // Product panel
                egui::Frame::NONE.fill(theme::BG_SOFT()).stroke(Stroke::new(1.0, theme::BORDER_SOFT())).corner_radius(8).inner_margin(egui::Margin::symmetric(10, 8)).show(ui, |ui| {
                    ui.set_width(560.0);
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new("Product").font(theme::bold(11.0)).color(theme::TEXT_MUTED()));
                        let ready = ev.as_ref().and_then(|e| e.product.as_ref()).is_some();
                        ui.label(
                            egui::RichText::new(if ready {
                                format!("{}  ·  {} bp", st.product_name, ev.as_ref().and_then(|e| e.product.as_ref()).map(|p| p.seq.len()).unwrap_or(0))
                            } else {
                                "not ready yet".to_string()
                            })
                            .size(11.5)
                            .color(theme::TEXT()),
                        );
                    });
                    let (rect, _) = ui.allocate_exact_size(Vec2::new(560.0, 74.0), egui::Sense::hover());
                    let p = ui.painter_at(rect);
                    let x0 = rect.left() + 14.0;
                    let x1 = rect.right() - 14.0;
                    let cy = rect.center().y;
                    if let Some(e) = &ev {
                        if e.product.is_some() {
                            let total = (e.kept_len + e.frag_len).max(1) as f32;
                            let bw = e.kept_len as f32 / total * (x1 - x0);
                            let bb = Rect::from_min_max(Pos2::new(x0, cy - 10.0), Pos2::new(x0 + bw, cy + 10.0));
                            p.rect_filled(bb, 4.0, theme::lit(0xc3, 0xcc, 0xd7));
                            p.rect_stroke(bb, 4.0, Stroke::new(1.0, theme::lit(0x7a, 0x8b, 0xa0)), egui::StrokeKind::Inside);
                            p.text(bb.center(), Align2::CENTER_CENTER, format!("vector backbone ({} bp)", e.kept_len), theme::bold(10.0), theme::lit(0x33, 0x41, 0x55));
                            let ib = Rect::from_min_max(Pos2::new(x0 + bw, cy - 10.0), Pos2::new(x1, cy + 10.0));
                            let (fill, outline) = if st.reverse {
                                (theme::lit(0xc4, 0xb0, 0xf0), theme::lit(0x6d, 0x28, 0xc9))
                            } else {
                                (theme::lit(0xa8, 0xdc, 0xb8), theme::lit(0x2b, 0x8f, 0x54))
                            };
                            p.rect_filled(ib, 4.0, fill);
                            p.rect_stroke(ib, 4.0, Stroke::new(1.2, outline), egui::StrokeKind::Inside);
                            let dir_txt = if st.reverse { format!("◀ fragment {} bp", e.frag_len) } else { format!("fragment {} bp ▶", e.frag_len) };
                            p.text(ib.center(), Align2::CENTER_CENTER, dir_txt, theme::bold(10.0), outline);
                            p.text(
                                Pos2::new(x0, cy + 27.0),
                                Align2::LEFT_CENTER,
                                format!(
                                    "Product: {} — {} bp, circular",
                                    st.product_name,
                                    e.product.as_ref().map(|pr| pr.seq.len()).unwrap_or(e.kept_len + e.frag_len)
                                ),
                                FontId::proportional(11.0),
                                theme::TEXT_MUTED(),
                            );
                        } else {
                            p.text(Pos2::new(x0, cy), Align2::LEFT_CENTER, "Ligate the vector backbone with the fragment to generate the product.", FontId::proportional(11.5), theme::TEXT_MUTED());
                        }
                    }
                });
            });
            ui.add_space(14.0);
            // ---------------- right: controls ----------------
            ui.vertical(|ui| {
                ui.set_width(340.0);
                let ev = st.eval.clone();
                field_label(ui, tr("Vector"));
                let mut vidx = st.vector_idx;
                egui::ComboBox::from_id_salt("cloning_vector_combo")
                    .width(330.0)
                    .selected_text(egui::RichText::new(st.sources.get(vidx).map(|s| s.label.clone()).unwrap_or_default()).size(11.5))
                    .show_ui(ui, |ui| {
                        for (i, s) in st.sources.iter().enumerate() {
                            if ui.selectable_value(&mut vidx, i, egui::RichText::new(s.label.clone()).size(11.5)).changed() {
                                st.vector_idx = i;
                                if st.insert_idx == i {
                                    st.insert_idx = (i + 1) % st.sources.len().max(1);
                                }
                                st.dirty = true;
                                st.auto_orientation = true;
                            }
                        }
                    });
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    field_label(ui, "Cut vector with");
                    let r1 = theme::text_edit(ui, &mut st.v_e1, "enzyme 1", 96.0);
                    ui.label(egui::RichText::new("and").size(11.5).color(theme::TEXT_MUTED()));
                    let r2 = theme::text_edit(ui, &mut st.v_e2, "enzyme 2", 96.0);
                    if r1.changed() || r2.changed() {
                        st.dirty = true;
                        st.auto_orientation = true;
                    }
                });
                ui.add_space(4.0);
                field_label(ui, "Region to replace");
                if let Some(e) = ev.clone() {
                    if e.replaced_len > 0 || e.replaced_alt_len > 0 {
                        if ui.radio_value(&mut st.replace_arc, true, egui::RichText::new(format!("{} → {}", e.v_e1_name, e.v_e2_name)).size(12.0)).changed() {
                            st.dirty = true;
                        }
                        if ui.radio_value(&mut st.replace_arc, false, egui::RichText::new(format!("{} → {}", e.v_e2_name, e.v_e1_name)).size(12.0)).changed() {
                            st.dirty = true;
                        }
                        ui.label(
                            egui::RichText::new(format!("Replacing: {}", if st.replace_arc { &e.replaced_label } else { &e.replaced_alt_label }))
                                .size(11.0)
                                .color(theme::TEXT_MUTED()),
                        );
                    } else {
                        ui.label(egui::RichText::new("Enter two enzymes cut in the vector").size(11.0).color(theme::TEXT_FAINT()));
                    }
                }
                ui.add_space(6.0);
                field_label(ui, "Source of fragment");
                let mut iidx = st.insert_idx;
                egui::ComboBox::from_id_salt("cloning_insert_combo")
                    .width(330.0)
                    .selected_text(egui::RichText::new(st.sources.get(iidx).map(|s| s.label.clone()).unwrap_or_default()).size(11.5))
                    .show_ui(ui, |ui| {
                        for (i, s) in st.sources.iter().enumerate() {
                            if i == st.vector_idx {
                                continue;
                            }
                            if ui.selectable_value(&mut iidx, i, egui::RichText::new(s.label.clone()).size(11.5)).changed() {
                                st.insert_idx = i;
                                st.dirty = true;
                                st.auto_orientation = true;
                            }
                        }
                    });
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    field_label(ui, "Cut fragment with");
                    let r1 = theme::text_edit(ui, &mut st.f_e1, "enzyme 1", 96.0);
                    ui.label(egui::RichText::new("and").size(11.5).color(theme::TEXT_MUTED()));
                    let r2 = theme::text_edit(ui, &mut st.f_e2, "enzyme 2", 96.0);
                    if r1.changed() || r2.changed() {
                        st.dirty = true;
                        st.auto_orientation = true;
                    }
                });
                if let Some(e) = ev.clone() {
                    if e.frag_len > 0 {
                        ui.label(egui::RichText::new(format!("Fragment to insert: {}", e.frag_range_label)).size(11.0).color(theme::TEXT_MUTED()));
                    }
                }
                ui.add_space(6.0);
                field_label(ui, "Orientation of fragment");
                ui.horizontal(|ui| {
                    let fwd_enabled = ev.as_ref().map(|e| e.forward_ok).unwrap_or(true);
                    let rev_enabled = ev.as_ref().map(|e| e.reverse_ok).unwrap_or(true);
                    if ui.add_enabled(fwd_enabled, egui::Button::new(egui::RichText::new(tr("→  Forward")).size(12.0)).selected(!st.reverse)).clicked() {
                        st.reverse = false;
                        st.dirty = true;
                        st.auto_orientation = false;
                    }
                    if ui.add_enabled(rev_enabled, egui::Button::new(egui::RichText::new(tr("←  Reverse")).size(12.0)).selected(st.reverse)).clicked() {
                        st.reverse = true;
                        st.dirty = true;
                        st.auto_orientation = false;
                    }
                });
                ui.add_space(8.0);
                let ready = ev.as_ref().and_then(|e| e.product.as_ref()).is_some();
                if ready {
                    let e = ev.as_ref().unwrap();
                    let lines = vec![format!("Product: {}  ({} bp, circular)", st.product_name, e.product_len)];
                    status_box(ui, true, "Ready to Clone", &lines);
                } else {
                    let mut lines: Vec<String> = Vec::new();
                    if let Some(e) = &ev {
                        if !e.messages.is_empty() {
                            for m in e.messages.iter().take(3) {
                                lines.push(m.clone());
                            }
                        }
                        if lines.is_empty() {
                            lines.push("The chosen ends are not compatible. Overhangs must match in type (5', 3' or blunt) and sequence.".to_string());
                            if !e.forward_msg.is_empty() {
                                lines.push(format!("Forward: {}", e.forward_msg));
                            }
                            if !e.reverse_msg.is_empty() {
                                lines.push(format!("Reverse: {}", e.reverse_msg));
                            }
                        }
                    } else {
                        lines.push("Enter enzymes to evaluate the cloning".to_string());
                    }
                    status_box(ui, false, "Cannot Clone Yet", &lines);
                }
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    field_label(ui, tr("Create product"));
                    if theme::text_edit(ui, &mut st.product_name, tr("product name"), 240.0).changed() {
                        st.product_name_edited = true;
                    }
                });
            });
        });
        dialog_footer(ui, &mut closed, tr("Clone"), st.eval.as_ref().and_then(|e| e.product.as_ref()).is_some(), &mut clone_now, |ui| {
            ui.checkbox(&mut st.auto_orientation, egui::RichText::new("Auto-pick compatible orientation").size(11.5));
        });
    });
    if xclosed {
        closed = true;
    }
    if clone_now && !closed {
        if let Some(e) = &st.eval {
            if let Some(p) = &e.product {
                let name = st.product_name.trim().to_string();
                let name = if name.is_empty() { format!("{}-cloned", st.vector().stem()) } else { name };
                actions.push(Action::CreateProduct(ProductData {
                    name,
                    seq: p.seq.clone(),
                    features: p.features.clone(),
                    primers: p.primers.clone(),
                    circular: true,
                    description: p.details.clone(),
                    history_title: "Insert Fragment".to_string(),
                    history_details: p.details.clone(),
                    history_kind: HistoryKind::InsertFragment,
                    extra_parents: p.parents.clone(),
                    view_tab: Some(model::ViewTab::Map),
                }));
                closed = true;
            }
        }
    }
    !closed
}

// =====================================================================
// PCR
// =====================================================================

pub struct PcrState {
    pub fwd: String,
    pub rev: String,
    pub name: String,
    pub name_edited: bool,
    pub eval: Option<PcrEval>,
    pub dirty: bool,
    pub fwd_primer_idx: Option<usize>,
    pub rev_primer_idx: Option<usize>,
    /// Document chosen as the template (falls back to the first open document if it was closed).
    pub template_id: Option<u64>,
    /// When a primer picked from the document is edited in the PCR dialog, save the edit back on Run PCR.
    pub update_primers: bool,
}

impl PcrState {
    fn auto_primers(doc: &DnaDoc) -> (String, Option<usize>, String, Option<usize>) {
        let mut best_f: Option<(usize, usize)> = None;
        let mut best_r: Option<(usize, usize)> = None;
        for (i, p) in doc.primers.iter().enumerate() {
            for b in &p.bindings {
                if b.bound_strand == 1 {
                    if best_f.map(|(s, _)| b.start < s).unwrap_or(true) {
                        best_f = Some((b.start, i));
                    }
                } else if best_r.map(|(e, _)| b.end > e).unwrap_or(true) {
                    best_r = Some((b.end, i));
                }
            }
        }
        let (fseq, fidx) = best_f.map(|(_, i)| (doc.primers[i].sequence.clone(), Some(i))).unwrap_or((String::new(), None));
        let (rseq, ridx) = best_r.map(|(_, i)| (doc.primers[i].sequence.clone(), Some(i))).unwrap_or((String::new(), None));
        (fseq, fidx, rseq, ridx)
    }
    pub fn new(doc: &DnaDoc) -> Self {
        let (fwd, fwd_primer_idx, rev, rev_primer_idx) = Self::auto_primers(doc);
        PcrState {
            fwd,
            rev,
            name: format!("{} Amplified", doc.stem()),
            name_edited: false,
            eval: None,
            dirty: true,
            fwd_primer_idx,
            rev_primer_idx,
            template_id: Some(doc.doc_id),
            update_primers: true,
        }
    }
    /// The template this PCR uses: the chosen document, or the first open one if it is gone.
    pub fn template<'a>(&self, docs: &'a [DnaDoc]) -> Option<&'a DnaDoc> {
        self.template_id.and_then(|id| docs.iter().find(|d| d.doc_id == id)).or_else(|| docs.first())
    }
    /// Switch to another open document as the template and re-pick its primers.
    pub fn set_template(&mut self, doc: &DnaDoc) {
        self.template_id = Some(doc.doc_id);
        let (fwd, fi, rev, ri) = Self::auto_primers(doc);
        self.fwd = fwd;
        self.fwd_primer_idx = fi;
        self.rev = rev;
        self.rev_primer_idx = ri;
        if !self.name_edited {
            self.name = format!("{} Amplified", doc.stem());
        }
        self.dirty = true;
    }
    pub fn fwd_primer_name(&self, doc: &DnaDoc) -> String {
        self.fwd_primer_idx
            .and_then(|i| doc.primers.get(i))
            .map(|p| p.name.clone())
            .unwrap_or_else(|| "Forward primer".to_string())
    }
    pub fn rev_primer_name(&self, doc: &DnaDoc) -> String {
        self.rev_primer_idx
            .and_then(|i| doc.primers.get(i))
            .map(|p| p.name.clone())
            .unwrap_or_else(|| "Reverse primer".to_string())
    }
}

/// Small block arrow for the PCR diagram. `lo..hi` is the full primer span, `a_lo..a_hi` the annealed
/// part (drawn solid) while the rest is the 5' tail (drawn light).
#[allow(clippy::too_many_arguments)]
fn primer_arrow(p: &egui::Painter, lo: f32, hi: f32, a_lo: f32, a_hi: f32, y0: f32, y1: f32, dir: i32, solid: Color32, light: Color32, line: Color32) {
    if hi <= lo + 1.0 {
        return;
    }
    let head = 9.0f32.min((hi - lo) * 0.45);
    let ym = (y0 + y1) * 0.5;
    let pts: Vec<Pos2> = if dir == 1 {
        vec![Pos2::new(lo, y0), Pos2::new(hi - head, y0), Pos2::new(hi, ym), Pos2::new(hi - head, y1), Pos2::new(lo, y1)]
    } else {
        vec![Pos2::new(hi, y0), Pos2::new(lo + head, y0), Pos2::new(lo, ym), Pos2::new(lo + head, y1), Pos2::new(hi, y1)]
    };
    p.add(egui::Shape::convex_polygon(pts.clone(), light, Stroke::NONE));
    let x0 = a_lo.max(lo);
    let x1 = a_hi.min(hi);
    if x1 > x0 + 0.5 {
        p.rect_filled(Rect::from_min_max(Pos2::new(x0, y0 + 0.5), Pos2::new(x1, y1 - 0.5)), 0.0, solid);
    }
    p.add(egui::Shape::convex_polygon(pts, Color32::TRANSPARENT, Stroke::new(1.1, line)));
}

/// Draws the template bar, both primer arrows (annealed 3' part solid, 5' tail light), the amplified
/// region and the product bar.
fn draw_pcr_diagram(p: &egui::Painter, rect: Rect, doc: &DnaDoc, ev: Option<&PcrEval>, fwd_name: &str, rev_name: &str) {
    let x0 = rect.left() + 16.0;
    let x1 = rect.right() - 16.0;
    let cy = rect.top() + 78.0;
    let tlen = doc.len().max(1) as f32;
    let xf = |pos: f32| -> f32 { x0 + (pos / tlen).clamp(0.0, 1.0) * (x1 - x0) };

    let green_solid = theme::lit(0x5c, 0xb5, 0x7e);
    let green_light = theme::lit(0xb9, 0xe3, 0xc8);
    let green_line = theme::lit(0x2b, 0x8f, 0x54);
    let green_txt = theme::lit(0x1c, 0x5e, 0x37);
    let purple_solid = theme::lit(0x9b, 0x74, 0xe0);
    let purple_light = theme::lit(0xd6, 0xc8, 0xf3);
    let purple_line = theme::lit(0x6d, 0x28, 0xc9);
    let purple_txt = theme::lit(0x46, 0x1c, 0x85);

    // template bar
    let bar = Rect::from_min_max(Pos2::new(x0, cy - 8.0), Pos2::new(x1, cy + 8.0));
    p.rect_filled(bar, 4.0, theme::lit(0xc9, 0xd4, 0xe0));

    // amplified region on the template
    let mut region_span: Option<(f32, f32, bool)> = None;
    if let Some(e) = ev {
        if e.ok {
            let tint = theme::lit_a(0x2b, 0x8f, 0x54, 84);
            let a = xf(e.region_start as f32);
            let b = xf(e.region_end as f32);
            if e.region_end > e.region_start && b > a + 0.5 {
                let bw = (b - a).max(40.0);
                let aa = a.min(x1 - bw).max(x0);
                let bb = (aa + bw).min(x1);
                p.rect_filled(Rect::from_min_max(Pos2::new(aa, cy - 8.0), Pos2::new(bb, cy + 8.0)), 0.0, tint);
                region_span = Some((aa, bb, false));
            } else if doc.is_circular() {
                p.rect_filled(Rect::from_min_max(Pos2::new(a, cy - 8.0), Pos2::new(x1, cy + 8.0)), 0.0, tint);
                p.rect_filled(Rect::from_min_max(Pos2::new(x0, cy - 8.0), Pos2::new(b, cy + 8.0)), 0.0, tint);
                region_span = Some((x0 + 24.0, x1 - 24.0, true));
            }
        }
    }

    // product bar + connectors first, so the primer arrows and their labels sit on top of them
    if let Some(e) = ev {
        if e.ok {
            if let Some((a, b, wraps)) = region_span {
                let py0 = cy + 68.0;
                let py1 = cy + 86.0;
                let r = Rect::from_min_max(Pos2::new(a, py0), Pos2::new(b.max(a + 44.0).min(x1), py1));
                let conn = Stroke::new(0.9, green_line.gamma_multiply(0.55));
                p.line_segment([Pos2::new(a, cy + 9.0), Pos2::new(a, py0)], conn);
                if !wraps {
                    p.line_segment([Pos2::new(b, cy + 9.0), Pos2::new(b, py0)], conn);
                }
                p.rect_filled(r, 4.0, theme::lit(0xa8, 0xdc, 0xb8));
                p.rect_stroke(r, 4.0, Stroke::new(1.2, green_line), egui::StrokeKind::Inside);
                let label = format!("Product  ·  {} bp{}", sequtil::fmt_int(e.product_len), if wraps { "  (wraps origin)" } else { "" });
                let g = p.layout_no_wrap(label, theme::bold(10.5), green_txt);
                let w = g.size().x;
                let gh = g.size().y;
                if r.width() >= w + 14.0 {
                    p.galley(Pos2::new(r.center().x - w * 0.5, r.center().y - gh * 0.5), g, green_txt);
                } else {
                    p.galley(Pos2::new((r.right() + 6.0).min(x1 - w), r.center().y - gh * 0.5), g, green_txt);
                }
            }
        }
    }

    if let Some(e) = ev {
        // forward primer: above the template bar, arrow points right
        if let Some((fs, fe)) = e.fwd_site {
            let xa = xf(fs as f32);
            let xb = xf(fe as f32).max(xa + 22.0).min(x1);
            let tail_w = if e.fwd_tail_len > 0 {
                let ann = e.fwd_anneal_len.max(1) as f32;
                ((e.fwd_tail_len as f32 / ann) * (xb - xa)).clamp(6.0, 44.0)
            } else {
                0.0
            };
            let lo = (xa - tail_w).max(x0);
            let hi = (xb + 9.0).min(x1);
            primer_arrow(p, lo, hi, xa, xb, cy - 29.0, cy - 15.0, 1, green_solid, green_light, green_line);
            let mut label = format!("{}  ·  anneal {} nt", fwd_name, e.fwd_anneal_len);
            if e.fwd_tail_len > 0 {
                label.push_str(&format!(" + {} nt 5' tail", e.fwd_tail_len));
            }
            label.push_str(&format!("  ·  Tm {:.1}°C", e.fwd_tm));
            let g = p.layout_no_wrap(label, FontId::proportional(10.5), green_txt);
            let sz = g.size();
            let lx = lo.clamp(x0, (x1 - sz.x).max(x0));
            let ly = cy - 49.0;
            // small plate in the card colour so the connector lines never strike through the label
            p.rect_filled(Rect::from_min_size(Pos2::new(lx, ly), sz).expand2(Vec2::new(2.5, 1.0)), 3.0, theme::BG_SOFT());
            p.galley(Pos2::new(lx, ly), g, green_txt);
        }
        // reverse primer: below the template bar, arrow points left
        if let Some((rs, re)) = e.rev_site {
            let xa = xf(rs as f32);
            let xb = xf(re as f32).max(xa + 22.0).min(x1);
            let tail_w = if e.rev_tail_len > 0 {
                let ann = e.rev_anneal_len.max(1) as f32;
                ((e.rev_tail_len as f32 / ann) * (xb - xa)).clamp(6.0, 44.0)
            } else {
                0.0
            };
            let lo = (xa - 9.0).max(x0);
            let hi = (xb + tail_w).min(x1);
            primer_arrow(p, lo, hi, xa, xb, cy + 15.0, cy + 29.0, -1, purple_solid, purple_light, purple_line);
            let mut label = format!("{}  ·  anneal {} nt", rev_name, e.rev_anneal_len);
            if e.rev_tail_len > 0 {
                label.push_str(&format!(" + {} nt 5' tail", e.rev_tail_len));
            }
            label.push_str(&format!("  ·  Tm {:.1}°C", e.rev_tm));
            let g = p.layout_no_wrap(label, FontId::proportional(10.5), purple_txt);
            let sz = g.size();
            let lx = ((xa + xb) * 0.5 - sz.x * 0.5).clamp(x0, (x1 - sz.x).max(x0));
            let ly = cy + 35.0;
            p.rect_filled(Rect::from_min_size(Pos2::new(lx, ly), sz).expand2(Vec2::new(2.5, 1.0)), 3.0, theme::BG_SOFT());
            p.galley(Pos2::new(lx, ly), g, purple_txt);
        }
    }

    // summary line at the bottom of the diagram
    let footer = if let Some(e) = ev {
        if e.ok && e.product.is_some() {
            let tmpl_bp = e.product_len.saturating_sub(e.fwd_tail_len + e.rev_tail_len);
            let wraps = e.region_end <= e.region_start;
            let region_txt = if wraps {
                format!("template {}–{} ↻ ({} bp)", e.region_start + 1, e.region_end, tmpl_bp)
            } else {
                format!("template {}–{} ({} bp)", e.region_start + 1, e.region_end, tmpl_bp)
            };
            let tails = e.fwd_tail_len + e.rev_tail_len;
            if tails > 0 {
                format!("{}  +  {} bp of 5' tails  =  {} bp product", region_txt, tails, sequtil::fmt_int(e.product_len))
            } else {
                format!("{}  =  {} bp product", region_txt, sequtil::fmt_int(e.product_len))
            }
        } else {
            "The product appears here once both primers anneal in the correct orientation.".to_string()
        }
    } else {
        String::new()
    };
    if !footer.is_empty() {
        p.text(Pos2::new(rect.center().x, rect.bottom() - 11.0), Align2::CENTER_CENTER, footer, FontId::proportional(10.5), theme::TEXT_MUTED());
    }
}

/// One primer card in the PCR dialog: document primer picker, editable sequence, live annealing
/// read-out and (when an edited document primer is loaded) the "save change" option.
#[allow(clippy::too_many_arguments)]
fn pcr_primer_card(
    ui: &mut Ui,
    fwd: bool,
    seq: &mut String,
    idx: &mut Option<usize>,
    doc: &DnaDoc,
    ev: Option<&PcrEval>,
    update_primers: &mut bool,
    can_update_doc: bool,
    dirty: &mut bool,
) {
    let (bg, border, accent_dark) = if fwd {
        (
            theme::lit(0xf1, 0xf8, 0xf3),
            theme::lit(0xc3, 0xe0, 0xcd),
            theme::lit(0x1c, 0x5e, 0x37),
        )
    } else {
        (
            theme::lit(0xf6, 0xf3, 0xfd),
            theme::lit(0xd8, 0xcb, 0xf1),
            theme::lit(0x46, 0x1c, 0x85),
        )
    };
    egui::Frame::NONE
        .fill(bg)
        .stroke(Stroke::new(1.0, border))
        .corner_radius(8)
        .inner_margin(egui::Margin::symmetric(10, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new(if fwd { "Forward primer" } else { "Reverse primer" }).font(theme::bold(12.0)).color(accent_dark));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(
                        egui::RichText::new(if fwd { "anneals to bottom strand · extends →" } else { "anneals to top strand · extends ←" })
                            .size(10.0)
                            .color(theme::TEXT_MUTED()),
                    );
                });
            });
            ui.add_space(4.0);
            let cur_name = idx.and_then(|i| doc.primers.get(i)).map(|p| p.name.clone());
            egui::ComboBox::from_id_salt(if fwd { "pcr_fwd_primer_combo" } else { "pcr_rev_primer_combo" })
                .width(ui.available_width())
                .selected_text(
                    egui::RichText::new(match &cur_name {
                        Some(n) => format!("{}  ·  from {}", n, doc.display_name()),
                        None => "Custom sequence".to_string(),
                    })
                    .size(11.5),
                )
                .show_ui(ui, |ui| {
                    ui.set_min_width(320.0);
                    if ui.selectable_label(idx.is_none(), egui::RichText::new("Custom sequence").size(11.5).italics()).clicked() {
                        *idx = None;
                    }
                    if doc.primers.is_empty() {
                        ui.label(egui::RichText::new("No primers saved in this document yet.").size(11.0).color(theme::TEXT_FAINT()));
                    }
                    for (i, p) in doc.primers.iter().enumerate() {
                        let site = p
                            .bindings
                            .iter()
                            .find(|b| if fwd { b.bound_strand == 1 } else { b.bound_strand == 0 })
                            .map(|b| format!("binds {}–{}", b.start + 1, b.end.min(doc.len())))
                            .unwrap_or_else(|| if fwd { "no forward site".to_string() } else { "no reverse site".to_string() });
                        let label = format!("{}  ·  {} nt  ·  Tm {:.0}°C  ·  {}", p.name, p.len(), p.tm(), site);
                        if ui.selectable_label(*idx == Some(i), egui::RichText::new(label).size(11.5)).clicked() {
                            *idx = Some(i);
                            *seq = p.sequence.clone();
                            *dirty = true;
                        }
                    }
                });
            ui.add_space(4.0);
            let te = ui.add(
                egui::TextEdit::multiline(seq)
                    .hint_text(if fwd { "forward primer, 5'→3'" } else { "reverse primer, 5'→3'" })
                    .desired_width(ui.available_width())
                    .desired_rows(2)
                    .font(theme::mono(12.0)),
            );
            if te.changed() {
                *dirty = true;
            }
            ui.add_space(3.0);
            let clean = sequtil::clean_seq_text(seq);
            let clean_str = String::from_utf8_lossy(&clean).to_string();
            let invalid = seq.chars().any(|c| !c.is_whitespace() && !"ACGTUacgtu".contains(c));
            let (ann, tail, tm, site) = match ev {
                Some(e) if fwd => (e.fwd_anneal_len, e.fwd_tail_len, e.fwd_tm, e.fwd_site),
                Some(e) => (e.rev_anneal_len, e.rev_tail_len, e.rev_tm, e.rev_site),
                None => (0, 0, 0.0, None),
            };
            if clean.is_empty() {
                ui.label(egui::RichText::new("Enter a sequence or choose a primer from the document.").size(11.0).color(theme::TEXT_MUTED()));
            } else if invalid {
                ui.label(egui::RichText::new("Only A, C, G and T are allowed in a primer sequence.").size(11.0).color(theme::RED()));
            } else if ann > 0 {
                let s = format!("Anneal {} nt · Tail {} nt · Tm {:.1} °C", ann, tail, tm);
                ui.label(egui::RichText::new(s).font(theme::mono(10.5)).color(accent_dark));
                if let Some((a, b)) = site {
                    ui.label(
                        egui::RichText::new(format!(
                            "Binds template {}–{} on the {} strand",
                            a + 1,
                            b,
                            if fwd { "bottom" } else { "top" }
                        ))
                        .size(10.5)
                        .color(theme::TEXT_MUTED()),
                    );
                }
            } else {
                ui.label(egui::RichText::new("Does not anneal to the template").font(theme::bold(11.0)).color(theme::lit(0x9a, 0x5b, 0x00)));
                ui.add(egui::Label::new(egui::RichText::new("The 3' end of the primer must match the template for at least 8 nt.").size(10.5).color(theme::TEXT_MUTED())).wrap());
            }
            if let Some(i) = *idx {
                if let Some(p) = doc.primers.get(i) {
                    if !invalid && !clean_str.is_empty() && !clean_str.eq_ignore_ascii_case(&p.sequence) {
                        ui.add_space(3.0);
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(format!("Edited here — differs from “{}” saved in {}.", p.name, doc.display_name()))
                                    .size(10.5)
                                    .color(theme::lit(0x9a, 0x5b, 0x00)),
                            )
                            .wrap(),
                        );
                        if can_update_doc {
                            ui.checkbox(update_primers, egui::RichText::new(format!("Save this change to “{}” when running PCR", p.name)).size(11.0));
                        } else {
                            ui.label(egui::RichText::new(format!("Switch to {} to save changes to its saved primers.", doc.display_name())).size(10.5).color(theme::TEXT_MUTED()));
                        }
                    }
                }
            }
        });
}

pub fn pcr_dialog(ctx: &egui::Context, st: &mut PcrState, docs: &[DnaDoc], active: usize, actions: &mut Vec<Action>) -> bool {
    let doc: &DnaDoc = match st.template(docs) {
        Some(d) => d,
        None => return false,
    };
    if st.template_id != Some(doc.doc_id) {
        st.template_id = Some(doc.doc_id);
    }
    if st.dirty || st.eval.is_none() {
        st.eval = Some(cloning::evaluate_pcr(doc, &st.fwd, &st.rev, None));
        st.dirty = false;
    }
    if !st.name_edited {
        st.name = format!("{} Amplified", doc.stem());
    }
    let ev = st.eval.clone();
    let fwd_name = st.fwd_primer_name(doc);
    let rev_name = st.rev_primer_name(doc);
    let can_update_doc = docs.get(active).map(|d| d.doc_id == doc.doc_id).unwrap_or(false);
    let mut closed = false;
    let mut pcr_now = false;
    let (_, xclosed) = modal(ctx, "pcr_dialog", "PCR", 992.0, |ui| {
        ui.set_width(952.0);
        // ---- template picker ----
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new("Template").font(theme::bold(11.5)).color(theme::TEXT_MUTED()));
            ui.add_space(4.0);
            let cur_text = format!(
                "{}  ·  {} bp  ·  {}",
                doc.display_name(),
                sequtil::fmt_int(doc.len()),
                if doc.is_circular() { "circular" } else { "linear" }
            );
            egui::ComboBox::from_id_salt("pcr_template_combo")
                .width(380.0)
                .selected_text(egui::RichText::new(cur_text).size(12.0))
                .show_ui(ui, |ui| {
                    for d in docs {
                        let label = format!(
                            "{}  ·  {} bp  ·  {}",
                            d.display_name(),
                            sequtil::fmt_int(d.len()),
                            if d.is_circular() { "circular" } else { "linear" }
                        );
                        let sel = st.template_id == Some(d.doc_id);
                        if ui.selectable_label(sel, egui::RichText::new(label).size(12.0)).clicked() && !sel {
                            st.set_template(d);
                        }
                    }
                });
            ui.label(
                egui::RichText::new(format!(
                    "{} primer{} saved in this document",
                    doc.primers.len(),
                    if doc.primers.len() == 1 { "" } else { "s" }
                ))
                .size(11.0)
                .color(theme::TEXT_FAINT()),
            );
        });
        ui.add_space(8.0);
        ui.horizontal_top(|ui| {
            // ================= left: diagram + diagnostics =================
            ui.vertical(|ui| {
                ui.set_width(574.0);
                egui::Frame::NONE
                    .fill(theme::BG_SOFT())
                    .stroke(Stroke::new(1.0, theme::BORDER_SOFT()))
                    .corner_radius(8)
                    .inner_margin(egui::Margin::symmetric(10, 8))
                    .show(ui, |ui| {
                        ui.set_width(554.0);
                        let (rect, _) = ui.allocate_exact_size(Vec2::new(554.0, 200.0), egui::Sense::hover());
                        let p = ui.painter_at(rect);
                        draw_pcr_diagram(&p, rect, doc, ev.as_ref(), &fwd_name, &rev_name);
                    });
                ui.add_space(8.0);
                // ---- diagnostics ----
                let mut dg: Vec<(&str, String, Color32)> = Vec::new();
                let mut warns: Vec<String> = Vec::new();
                if let Some(e) = &ev {
                    if e.ok && e.product.is_some() {
                        let tmpl_bp = e.product_len.saturating_sub(e.fwd_tail_len + e.rev_tail_len);
                        dg.push(("Product length", format!("{} bp", sequtil::fmt_int(e.product_len)), theme::TEXT()));
                        let wraps = e.region_end <= e.region_start;
                        let region = if wraps {
                            format!("{}–{} ↻ (wraps origin) · {} bp", e.region_start + 1, e.region_end, tmpl_bp)
                        } else {
                            format!("{}–{} · {} bp of template", e.region_start + 1, e.region_end, tmpl_bp)
                        };
                        dg.push(("Template region", region, theme::TEXT()));
                        let tails = e.fwd_tail_len + e.rev_tail_len;
                        dg.push((
                            "5' tails added",
                            format!("{} bp  (forward {} + reverse {})", tails, e.fwd_tail_len, e.rev_tail_len),
                            theme::TEXT(),
                        ));
                        let dtm = (e.fwd_tm - e.rev_tm).abs();
                        let amber_txt = theme::lit(0x9a, 0x5b, 0x00);
                        let tm_col = if dtm > 5.0 { amber_txt } else { theme::TEXT() };
                        dg.push((
                            "Annealing Tm",
                            format!("{:.1} °C forward · {:.1} °C reverse", e.fwd_tm, e.rev_tm),
                            theme::TEXT(),
                        ));
                        dg.push(("Tm difference", format!("{:.1} °C", dtm), tm_col));
                        dg.push((
                            "Anneal length",
                            format!("{} nt forward · {} nt reverse", e.fwd_anneal_len, e.rev_anneal_len),
                            if e.fwd_anneal_len.min(e.rev_anneal_len) < 15 { amber_txt } else { theme::TEXT() },
                        ));
                        if let Some(p) = &e.product {
                            dg.push(("Product GC", format!("{:.1}%", sequtil::gc_content(&p.seq)), theme::TEXT()));
                            dg.push((
                                "Carried over",
                                format!(
                                    "{} feature{} · {} primer{} (incl. forward + reverse)",
                                    p.features.len(),
                                    if p.features.len() == 1 { "" } else { "s" },
                                    p.primers.len(),
                                    if p.primers.len() == 1 { "" } else { "s" }
                                ),
                                theme::TEXT(),
                            ));
                        }
                        if dtm > 5.0 {
                            warns.push(format!(
                                "The primers differ in Tm by {:.1} °C — a gap above 5 °C can favour one primer; adjust lengths or GC content to even them out.",
                                dtm
                            ));
                        }
                        if e.fwd_anneal_len > 0 && e.fwd_anneal_len < 15 {
                            warns.push(format!(
                                "The forward primer anneals over only {} nt — lengthen its 3' match to the template for specificity.",
                                e.fwd_anneal_len
                            ));
                        }
                        if e.rev_anneal_len > 0 && e.rev_anneal_len < 15 {
                            warns.push(format!(
                                "The reverse primer anneals over only {} nt — lengthen its 3' match to the template for specificity.",
                                e.rev_anneal_len
                            ));
                        }
                    } else {
                        if e.fwd_anneal_len > 0 {
                            dg.push((
                                "Forward primer",
                                format!("anneals {} nt · tail {} nt · Tm {:.1} °C", e.fwd_anneal_len, e.fwd_tail_len, e.fwd_tm),
                                theme::TEXT(),
                            ));
                        }
                        if e.rev_anneal_len > 0 {
                            dg.push((
                                "Reverse primer",
                                format!("anneals {} nt · tail {} nt · Tm {:.1} °C", e.rev_anneal_len, e.rev_tail_len, e.rev_tm),
                                theme::TEXT(),
                            ));
                        }
                    }
                }
                egui::Frame::NONE
                    .fill(theme::BG_SOFT())
                    .stroke(Stroke::new(1.0, theme::BORDER_SOFT()))
                    .corner_radius(8)
                    .inner_margin(egui::Margin::symmetric(10, 8))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(egui::RichText::new("Diagnostics").font(theme::bold(11.5)).color(theme::TEXT()));
                        ui.add_space(3.0);
                        if dg.is_empty() {
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new("The product length, template region, primer Tm values and carried-over annotations appear here once both primers anneal in the correct orientation.")
                                        .size(11.0)
                                        .color(theme::TEXT_MUTED()),
                                )
                                .wrap(),
                            );
                        } else {
                            egui::Grid::new("pcr_diag_grid").num_columns(2).spacing([10.0, 3.0]).min_col_width(0.0).show(ui, |ui| {
                                for (k, v, c) in &dg {
                                    ui.add_sized([104.0, 15.0], egui::Label::new(egui::RichText::new(*k).size(11.0).color(theme::TEXT_MUTED())));
                                    ui.label(egui::RichText::new(v).font(theme::mono(11.0)).color(*c));
                                    ui.end_row();
                                }
                            });
                        }
                        for w in &warns {
                            ui.add_space(4.0);
                            ui.horizontal_top(|ui| {
                                ui.spacing_mut().item_spacing.x = 5.0;
                                let (ir, _) = ui.allocate_exact_size(Vec2::splat(13.0), egui::Sense::hover());
                                super::icons::paint(ui.painter(), egui::Rect::from_center_size(ir.center(), Vec2::splat(13.0)), super::icons::Icon::Warning, theme::AMBER());
                                ui.add(egui::Label::new(egui::RichText::new(w.as_str()).size(10.5).color(theme::AMBER())).wrap());
                            });
                        }
                        if let Some(e) = &ev {
                            if (e.fwd_tail_len + e.rev_tail_len) > 0 {
                                ui.add_space(4.0);
                                ui.add(
                                    egui::Label::new(
                                        egui::RichText::new("5' tails do not anneal to the template — they are added to the ends of the product.")
                                            .size(10.5)
                                            .color(theme::TEXT_MUTED()),
                                    )
                                    .wrap(),
                                );
                            }
                        }
                        ui.add_space(3.0);
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new("Each primer's 3' end anneals to the template; the product runs from the 5' end of the forward primer to the 5' end of the reverse primer, and features inside the region are carried over.")
                                    .size(10.5)
                                    .color(theme::TEXT_FAINT()),
                            )
                            .wrap(),
                        );
                    });
            });
            ui.add_space(14.0);
            // ================= right: primer cards, status, product name =================
            ui.vertical(|ui| {
                ui.set_width(350.0);
                pcr_primer_card(ui, true, &mut st.fwd, &mut st.fwd_primer_idx, doc, ev.as_ref(), &mut st.update_primers, can_update_doc, &mut st.dirty);
                ui.add_space(8.0);
                pcr_primer_card(ui, false, &mut st.rev, &mut st.rev_primer_idx, doc, ev.as_ref(), &mut st.update_primers, can_update_doc, &mut st.dirty);
                ui.add_space(8.0);
                if let Some(e) = &ev {
                    if e.ok && e.product.is_some() {
                        let carried = e.product.as_ref().map(|p| p.features.len()).unwrap_or(0);
                        let prod_name = if st.name.trim().is_empty() { "Untitled".to_string() } else { st.name.trim().to_string() };
                        let lines = vec![
                            format!("Product: {}  ({} bp)", prod_name, sequtil::fmt_int(e.product_len)),
                            format!(
                                "{} feature{} carried over  ·  saved as a new linear document",
                                carried,
                                if carried == 1 { "" } else { "s" }
                            ),
                        ];
                        status_box(ui, true, "Ready for PCR", &lines);
                    } else {
                        let mut msgs = e.messages.clone();
                        if msgs.is_empty() {
                            msgs.push("Enter a forward and a reverse primer to simulate PCR.".to_string());
                        }
                        status_box(ui, false, "Cannot Run PCR Yet", &msgs);
                    }
                }
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    field_label(ui, tr("Create product"));
                    if theme::text_edit(ui, &mut st.name, tr("product name"), 244.0).changed() {
                        st.name_edited = true;
                    }
                });
            });
        });
        let ready = ev.as_ref().map(|e| e.ok && e.product.is_some()).unwrap_or(false);
        dialog_footer(ui, &mut closed, tr("Run PCR"), ready, &mut pcr_now, |ui| {
            ui.label(egui::RichText::new("Runs the simulation and opens the product as a new document").size(11.0).color(theme::TEXT_FAINT()));
        });
    });
    if xclosed {
        closed = true;
    }
    if pcr_now && !closed {
        if let Some(e) = &ev {
            if let Some(prod) = &e.product {
                if st.update_primers && can_update_doc {
                    for (is_fwd, idx) in [(true, st.fwd_primer_idx), (false, st.rev_primer_idx)] {
                        let Some(i) = idx else { continue };
                        let Some(pr) = doc.primers.get(i) else { continue };
                        let cleaned = String::from_utf8_lossy(&sequtil::clean_seq_text(if is_fwd { &st.fwd } else { &st.rev })).to_string();
                        if !cleaned.is_empty() && !cleaned.eq_ignore_ascii_case(&pr.sequence) {
                            actions.push(Action::SavePrimer(PrimerDraft {
                                id: Some(pr.id),
                                name: pr.name.clone(),
                                sequence: cleaned,
                                description: pr.description.clone(),
                            }));
                        }
                    }
                }
                let name = if st.name.trim().is_empty() { format!("{} Amplified", doc.stem()) } else { st.name.trim().to_string() };
                actions.push(Action::CreateProduct(ProductData {
                    name,
                    seq: prod.seq.clone(),
                    features: prod.features.clone(),
                    primers: prod.primers.clone(),
                    circular: false,
                    description: prod.details.clone(),
                    history_title: "PCR".to_string(),
                    history_details: prod.details.clone(),
                    history_kind: HistoryKind::Pcr,
                    extra_parents: vec![doc.display_name()],
                    view_tab: Some(model::ViewTab::Map),
                }));
                closed = true;
            }
        }
    }
    !closed
}

// =====================================================================
// Golden Gate assembly
// =====================================================================

pub(crate) const GG_ENZYMES: &[&str] = &["BsaI", "BsmBI", "Esp3I", "BbsI", "SapI", "BspQI", "PaqCI", "BtgZI", "AarI"];

pub struct GgState {
    pub sources: Vec<SourceDoc>,
    pub vector_idx: usize,
    pub insert_idxs: Vec<usize>,
    pub enzyme: String,
    pub product_name: String,
    pub product_name_edited: bool,
    pub eval: Option<GgEval>,
    pub dirty: bool,
}

impl GgState {
    pub fn new(open_docs: &[DnaDoc], active: usize) -> Self {
        let sources = build_sources(open_docs);
        let vector_idx = if active < sources.len() { active } else { 0 };
        let mut insert_idxs = Vec::new();
        if let Some(i) = sources.iter().position(|s| s.label.contains("RepC BsaI insert")) {
            if i != vector_idx {
                insert_idxs.push(i);
            }
        }
        GgState {
            sources,
            vector_idx,
            insert_idxs,
            enzyme: "BsaI".to_string(),
            product_name: String::new(),
            product_name_edited: false,
            eval: None,
            dirty: true,
        }
    }
    pub fn refresh(&mut self) {
        if self.sources.is_empty() {
            return;
        }
        if self.vector_idx >= self.sources.len() {
            self.vector_idx = 0;
        }
        self.insert_idxs.retain(|&i| i != self.vector_idx && i < self.sources.len());
        let mut parts: Vec<&DnaDoc> = Vec::new();
        parts.push(&self.sources[self.vector_idx].doc);
        for &i in &self.insert_idxs {
            parts.push(&self.sources[i].doc);
        }
        let ev = cloning::evaluate_golden_gate(&parts, &self.enzyme);
        if !self.product_name_edited {
            let v = self.sources[self.vector_idx].short.clone();
            if let Some(&first_ins) = self.insert_idxs.first() {
                self.product_name = cloning::suggest_product_name(&v, &self.sources[first_ins].short);
            } else {
                self.product_name = format!("{}-assembled", v);
            }
        }
        self.eval = Some(ev);
        self.dirty = false;
    }
}

pub fn gg_dialog(ctx: &egui::Context, st: &mut GgState, actions: &mut Vec<Action>) -> bool {
    if st.dirty || st.eval.is_none() {
        st.refresh();
    }
    let mut closed = false;
    let mut assemble_now = false;
    let (_, xclosed) = modal(ctx, "gg_dialog", tr("Golden Gate Assembly: Insert Fragment"), 960.0, |ui| {
        ui.horizontal_top(|ui| {
            // left: assembly diagram
            ui.vertical(|ui| {
                ui.set_width(560.0);
                let ev = st.eval.clone();
                egui::Frame::NONE.fill(theme::BG_SOFT()).stroke(Stroke::new(1.0, theme::BORDER_SOFT())).corner_radius(8).inner_margin(egui::Margin::symmetric(10, 8)).show(ui, |ui| {
                    ui.set_width(540.0);
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new(tr("Assembly")).font(theme::bold(11.0)).color(theme::TEXT_MUTED()));
                        let ready = ev.as_ref().map(|e| e.ok).unwrap_or(false);
                        ui.label(
                            egui::RichText::new(if ready {
                                format!(
                                    "{}  ·  {} bp  ·  circular product",
                                    st.product_name,
                                    ev.as_ref().and_then(|e| e.product.as_ref()).map(|p| p.seq.len()).unwrap_or(0)
                                )
                            } else {
                                "not ready yet".to_string()
                            })
                            .size(11.5)
                            .color(theme::TEXT()),
                        );
                    });
                    let (rect, _) = ui.allocate_exact_size(Vec2::new(540.0, 180.0), egui::Sense::hover());
                    let p = ui.painter_at(rect);
                    let x0 = rect.left() + 16.0;
                    let x1 = rect.right() - 16.0;
                    if let Some(e) = &ev {
                        if let Some(prod) = &e.product {
                            let total: usize = prod.order.iter().map(|&fi| e.fragments[fi].seq.len()).sum();
                            let total_f = total.max(1) as f32;
                            let cy = rect.center().y + 8.0;
                            let mut x = x0;
                            let palette = [
                                theme::lit(0xb8, 0xc8, 0xdc),
                                theme::lit(0xa8, 0xdc, 0xb8),
                                theme::lit(0xf2, 0xd0, 0x9a),
                                theme::lit(0xd6, 0xc3, 0xf5),
                                theme::lit(0xf5, 0xb8, 0xc4),
                            ];
                            for &fi in &prod.order {
                                let f = &e.fragments[fi];
                                let w = (f.seq.len() as f32 / total_f * (x1 - x0 - 20.0)).max(24.0);
                                let col = palette[f.part_idx % palette.len()];
                                let r = Rect::from_min_max(Pos2::new(x, cy - 16.0), Pos2::new((x + w).min(x1), cy + 16.0));
                                p.rect_filled(r, 4.0, col);
                                p.rect_stroke(r, 4.0, Stroke::new(1.2, theme::lit(0x4b, 0x5a, 0x6b)), egui::StrokeKind::Inside);
                                let label = if r.width() > 90.0 { format!("{} ({} bp)", f.part_name, f.seq.len()) } else { format!("{} bp", f.seq.len()) };
                                p.text(r.center(), Align2::CENTER_CENTER, label, theme::bold(10.0), theme::lit(0x1f, 0x29, 0x33));
                                // overhang box at the junction
                                let orect = Rect::from_min_size(Pos2::new((x - 16.0).max(x0 - 6.0), cy - 36.0), Vec2::new(32.0, 15.0));
                                p.rect_filled(orect, 3.0, theme::fixed(0x1f, 0x29, 0x33));
                                p.text(orect.center(), Align2::CENTER_CENTER, f.start_oh.clone(), theme::mono_bold(9.5), Color32::WHITE);
                                x += w;
                            }
                            let end_oh = prod.order.last().map(|&fi| e.fragments[fi].end_oh.clone()).unwrap_or_default();
                            let orect = Rect::from_min_size(Pos2::new((x - 16.0).min(x1 - 32.0), cy - 36.0), Vec2::new(32.0, 15.0));
                            p.rect_filled(orect, 3.0, theme::fixed(0x1f, 0x29, 0x33));
                            p.text(orect.center(), Align2::CENTER_CENTER, end_oh, theme::mono_bold(9.5), Color32::WHITE);
                            p.text(
                                Pos2::new(x0, cy + 38.0),
                                Align2::LEFT_CENTER,
                                format!("Ligation order: {}", prod.order.iter().map(|&fi| e.fragments[fi].part_name.clone()).collect::<Vec<_>>().join(" → ")),
                                FontId::proportional(11.0),
                                theme::TEXT_MUTED(),
                            );
                            p.text(
                                Pos2::new(x0, cy + 56.0),
                                Align2::LEFT_CENTER,
                                format!("5' overhangs: {}", prod.order.iter().map(|&fi| e.fragments[fi].start_oh.clone()).collect::<Vec<_>>().join(" · ")),
                                theme::mono(10.5),
                                theme::ACCENT_DARK(),
                            );
                        } else {
                            let mut y = rect.top() + 14.0;
                            p.text(Pos2::new(x0, y), Align2::LEFT_CENTER, format!("Digest of each part with {}:", e.enzyme_name), FontId::proportional(11.5), theme::TEXT_MUTED());
                            y += 18.0;
                            for (k, f) in e.fragments.iter().enumerate().take(7) {
                                let txt = format!("{} fragment {}: {} bp  ·  overhangs  {} → {}", f.part_name, k + 1, f.seq.len(), f.start_oh, f.end_oh);
                                p.text(Pos2::new(x0, y), Align2::LEFT_CENTER, txt, FontId::proportional(11.0), theme::TEXT());
                                y += 16.0;
                            }
                            if e.fragments.is_empty() {
                                p.text(Pos2::new(x0, y), Align2::LEFT_CENTER, format!("No usable {} cut sites were found in the chosen parts.", e.enzyme_name), FontId::proportional(11.5), theme::RED());
                            }
                        }
                    }
                });
                ui.add_space(8.0);
                egui::Frame::NONE.fill(theme::BG_SOFT()).stroke(Stroke::new(1.0, theme::BORDER_SOFT())).corner_radius(8).inner_margin(egui::Margin::symmetric(10, 8)).show(ui, |ui| {
                    ui.set_width(540.0);
                    ui.label(egui::RichText::new("How Golden Gate assembly works").font(theme::bold(11.5)).color(theme::TEXT()));
                    ui.add_space(2.0);
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new("Each part is digested with a Type IIS enzyme (e.g. BsaI) that cuts outside its recognition site and leaves 4-nt 5' overhangs. Fragments whose overhangs match are ligated in order into a circular product, without leaving the recognition sites behind.")
                                .size(11.5)
                                .color(theme::TEXT_MUTED()),
                        )
                        .wrap(),
                    );
                });
            });
            ui.add_space(14.0);
            // right controls
            ui.vertical(|ui| {
                ui.set_width(320.0);
                let ev = st.eval.clone();
                field_label(ui, "Vector (destination)");
                let mut vidx = st.vector_idx;
                egui::ComboBox::from_id_salt("gg_vector_combo")
                    .width(320.0)
                    .selected_text(egui::RichText::new(st.sources.get(vidx).map(|s| s.label.clone()).unwrap_or_default()).size(11.5))
                    .show_ui(ui, |ui| {
                        for (i, s) in st.sources.iter().enumerate() {
                            if ui.selectable_value(&mut vidx, i, egui::RichText::new(s.label.clone()).size(11.5)).changed() {
                                st.vector_idx = i;
                                st.dirty = true;
                            }
                        }
                    });
                ui.add_space(6.0);
                field_label(ui, "Fragments to assemble");
                let mut remove: Option<usize> = None;
                let ins_len = st.insert_idxs.len();
                for (k, &idx) in st.insert_idxs.iter().enumerate() {
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new(format!("{}.", k + 1)).font(theme::bold(11.5)).color(theme::TEXT_MUTED()));
                        ui.label(egui::RichText::new(st.sources.get(idx).map(|s| s.label.clone()).unwrap_or_default()).size(11.5));
                        if ui.small_button("×").clicked() {
                            remove = Some(idx);
                        }
                    });
                }
                if ins_len == 0 {
                    ui.label(egui::RichText::new("No fragments added yet.").size(11.5).color(theme::TEXT_FAINT()));
                }
                if let Some(r) = remove {
                    st.insert_idxs.retain(|&x| x != r);
                    st.dirty = true;
                }
                let mut add_idx: Option<usize> = None;
                egui::ComboBox::from_id_salt("gg_add_fragment_combo")
                    .width(320.0)
                    .selected_text(egui::RichText::new("+ Add fragment…").size(11.5))
                    .show_ui(ui, |ui| {
                        egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
                            for (i, s) in st.sources.iter().enumerate() {
                                if i == st.vector_idx || st.insert_idxs.contains(&i) {
                                    continue;
                                }
                                if ui.selectable_label(false, egui::RichText::new(s.label.clone()).size(11.5)).clicked() {
                                    add_idx = Some(i);
                                }
                            }
                        });
                    });
                if let Some(i) = add_idx {
                    st.insert_idxs.push(i);
                    st.dirty = true;
                }
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    field_label(ui, "Enzyme");
                    let mut enz = st.enzyme.clone();
                    egui::ComboBox::from_id_salt("gg_enzyme_combo")
                        .width(150.0)
                        .selected_text(egui::RichText::new(enz.clone()).size(12.0))
                        .show_ui(ui, |ui| {
                            for e in GG_ENZYMES {
                                ui.selectable_value(&mut enz, e.to_string(), egui::RichText::new(*e).size(12.0));
                            }
                        });
                    if enz != st.enzyme {
                        st.enzyme = enz;
                        st.dirty = true;
                    }
                });
                ui.add_space(8.0);
                if let Some(e) = &ev {
                    if e.ok && e.product.is_some() {
                        let lines = vec![format!("Product: {}  ({} bp, circular)", st.product_name, e.product.as_ref().unwrap().seq.len())];
                        status_box(ui, true, tr("Ready to Assemble"), &lines);
                    } else {
                        status_box(ui, false, tr("Cannot Assemble Yet"), &e.messages);
                    }
                    if !e.diagnostics.is_empty() {
                        ui.add_space(6.0);
                        field_label(ui, tr("Read-only checks"));
                        for d in &e.diagnostics {
                            ui.add(egui::Label::new(egui::RichText::new(format!("· {}", d)).size(11.0).color(theme::TEXT_MUTED())).wrap());
                        }
                    }
                }
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    field_label(ui, tr("Create product"));
                    if theme::text_edit(ui, &mut st.product_name, tr("product name"), 210.0).changed() {
                        st.product_name_edited = true;
                    }
                });
            });
        });
        dialog_footer(ui, &mut closed, tr("Assemble"), st.eval.as_ref().map(|e| e.ok && e.product.is_some()).unwrap_or(false), &mut assemble_now, |_ui| {});
    });
    if xclosed {
        closed = true;
    }
    if assemble_now && !closed {
        if let Some(e) = &st.eval {
            if let Some(p) = &e.product {
                let name = if st.product_name.trim().is_empty() { format!("{}-assembled", st.sources[st.vector_idx].short) } else { st.product_name.trim().to_string() };
                let mut parents: Vec<String> = vec![st.sources[st.vector_idx].short.clone()];
                for &i in &st.insert_idxs {
                    parents.push(st.sources[i].short.clone());
                }
                actions.push(Action::CreateProduct(ProductData {
                    name,
                    seq: p.seq.clone(),
                    features: p.features.clone(),
                    primers: p.primers.clone(),
                    circular: true,
                    description: p.details.clone(),
                    history_title: tr("Golden Gate Assembly").to_string(),
                    history_details: p.details.clone(),
                    history_kind: HistoryKind::GoldenGate,
                    extra_parents: parents,
                    view_tab: Some(model::ViewTab::Map),
                }));
                closed = true;
            }
        }
    }
    !closed
}

// =====================================================================
// Gel dialog
// =====================================================================

pub struct GelDialogState {
    pub options: Vec<(String, bool)>,
}

impl GelDialogState {
    pub fn new(doc: &DnaDoc, rows: &[EnzymeRow]) -> Self {
        let mut names: Vec<String> = Vec::new();
        for r in rows {
            if r.sites.len() == 1 && r.enz.site_len() >= 4 {
                let n = r.enz.name.to_string();
                if !names.iter().any(|x| x.eq_ignore_ascii_case(&n)) {
                    names.push(n);
                }
            }
        }
        names.sort();
        let mut options: Vec<(String, bool)> = names
            .into_iter()
            .map(|n| {
                let sel = doc.selected_enzymes.iter().any(|e| e.eq_ignore_ascii_case(&n));
                (n, sel)
            })
            .collect();
        if !options.iter().any(|(_, s)| *s) {
            for common in ["EcoRI", "BamHI", "HindIII", "XhoI", "SalI", "KpnI", "PstI", "SmaI", "XbaI", "NotI"] {
                if let Some(o) = options.iter_mut().find(|(n, _)| n == common) {
                    o.1 = true;
                }
            }
        }
        if !options.iter().any(|(_, s)| *s) {
            for o in options.iter_mut().take(3) {
                o.1 = true;
            }
        }
        GelDialogState { options }
    }
}

pub fn gel_dialog(ctx: &egui::Context, st: &mut GelDialogState, doc: &DnaDoc, actions: &mut Vec<Action>) -> bool {
    let mut closed = false;
    let mut run = false;
    let selected: Vec<String> = st.options.iter().filter(|(_, s)| *s).map(|(n, _)| n.clone()).collect();
    let (_, xclosed) = modal(ctx, "gel_dialog", tr("Simulate Agarose Gel"), 560.0, |ui| {
        ui.add(
            egui::Label::new(
                egui::RichText::new(format!(
                    "Choose the enzymes to digest {} with. Each enzyme produces a lane; an undigested lane and a 1 kb ladder are always included.",
                    doc.display_name()
                ))
                .size(12.0)
                .color(theme::TEXT_MUTED()),
            )
            .wrap(),
        );
        ui.add_space(8.0);
        field_label(ui, "Restriction enzymes (unique cutters)");
        egui::Frame::NONE.fill(theme::BG_SOFT()).stroke(Stroke::new(1.0, theme::BORDER_SOFT())).corner_radius(7).show(ui, |ui| {
            egui::ScrollArea::vertical().id_salt("gel_dialog_scroll").max_height(300.0).auto_shrink([false, false]).show(ui, |ui| {
                egui::Frame::NONE.inner_margin(egui::Margin::symmetric(10, 6)).show(ui, |ui| {
                    ui.set_width(500.0);
                    let cols = 3usize;
                    let mut i = 0usize;
                    let n = st.options.len();
                    while i < n {
                        ui.horizontal(|ui| {
                            for _ in 0..cols {
                                if i >= n {
                                    break;
                                }
                                let (name, sel) = &mut st.options[i];
                                ui.allocate_ui_with_layout(Vec2::new(162.0, 22.0), Layout::left_to_right(Align::Center), |ui| {
                                    ui.checkbox(sel, egui::RichText::new(name.clone()).size(12.0));
                                });
                                i += 1;
                            }
                        });
                    }
                    if n == 0 {
                        ui.label(egui::RichText::new("This sequence has no unique enzyme cut sites.").size(12.0).color(theme::TEXT_MUTED()));
                    }
                });
            });
        });
        ui.add_space(8.0);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let ok = !selected.is_empty();
            if action_button(ui, &format!("Simulate Gel ({})", selected.len()), ok, 150.0) {
                run = true;
            }
            ui.add_space(6.0);
            if theme::soft_button(ui, tr("Cancel")).clicked() {
                closed = true;
            }
        });
    });
    if xclosed {
        closed = true;
    }
    if run && !closed {
        actions.push(Action::GelSimulate(selected));
        closed = true;
    }
    !closed
}
