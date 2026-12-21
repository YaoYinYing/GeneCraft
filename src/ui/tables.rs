//! Tabular views: Enzymes, Features, Primers, History, Gel.

use genecraft::i18n::{t as tr, tf};
use super::theme;
use super::Action;
use eframe::egui::{self, Align, Align2, FontId, Layout, Pos2, Rect, RichText, ScrollArea, Sense, Stroke, Ui, Vec2};
use genecraft::enzymes::{self, EnzymeRow};
use genecraft::model::{self, DnaDoc, ViewTab};

#[derive(Default)]
pub struct TableState {
    pub enzyme_search: String,
    pub feature_search: String,
    pub feature_type_filter: String,
    pub primer_search: String,
}

fn header_bar(ui: &mut Ui, title: &str, subtitle: &str) {
    egui::Frame::NONE
        .fill(theme::BG_PANEL())
        .inner_margin(egui::Margin::symmetric(16, 10))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(title).font(theme::bold(15.0)).color(theme::TEXT()));
                if !subtitle.is_empty() {
                    ui.label(RichText::new(subtitle).size(12.0).color(theme::TEXT_MUTED()));
                }
            });
        });
    theme::hline(ui, theme::BORDER());
}

fn search_box(ui: &mut Ui, value: &mut String, hint: &str) {
    theme::text_edit(ui, value, hint, 210.0);
}

// =====================================================================
// Enzymes
// =====================================================================
pub fn enzymes_view(ui: &mut Ui, doc: &mut DnaDoc, rows: &[EnzymeRow], actions: &mut Vec<Action>, state: &mut TableState) {
    let filtered = enzymes::filter_rows(rows, &doc.enzyme_set);
    let with_sites: Vec<&EnzymeRow> = if doc.enzyme_set == "Noncutters" {
        filtered.iter().collect()
    } else {
        filtered.iter().filter(|r| !r.sites.is_empty()).collect()
    };
    let mut list: Vec<&EnzymeRow> = with_sites.clone();
    list.sort_by(|a, b| a.enz.name.cmp(b.enz.name));
    let q = state.enzyme_search.trim().to_ascii_lowercase();
    let shown: Vec<&EnzymeRow> = list
        .iter()
        .cloned()
        .filter(|r| q.is_empty() || r.enz.name.to_ascii_lowercase().contains(&q) || r.enz.site.to_ascii_lowercase().contains(&q))
        .collect();
    let noncutters: Vec<&EnzymeRow> = rows.iter().filter(|r| r.sites.is_empty()).collect();

    // top controls
    egui::Frame::NONE
        .fill(theme::BG_PANEL())
        .inner_margin(egui::Margin::symmetric(14, 8))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("Choose Enzymes:").font(theme::bold(12.5)).color(theme::TEXT()));
                egui::ComboBox::from_id_salt("enzymes_set_combo")
                    .width(190.0)
                    .selected_text(RichText::new(format!("{} ({})", doc.enzyme_set, list.len())).size(12.5))
                    .show_ui(ui, |ui| {
                        for s in enzymes::ENZYME_SETS {
                            ui.selectable_value(&mut doc.enzyme_set, s.to_string(), RichText::new(*s).size(12.5));
                        }
                    });
                ui.add_space(8.0);
                ui.label(RichText::new(format!("Showing {} enzymes", shown.len())).size(11.5).color(theme::TEXT_MUTED()));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    search_box(ui, &mut state.enzyme_search, "Search enzymes…");
                    egui::Button::new("+").min_size(Vec2::splat(22.0));
                    if ui.add(egui::Button::new(RichText::new(tr("Noncutters")).size(11.5))).on_hover_text(tr("Show enzymes that do not cut this sequence")).clicked() {
                        doc.enzyme_set = "Noncutters".to_string();
                    }
                    if ui.add(egui::Button::new(RichText::new(tr("Show all sites in sequence")).size(11.5))).clicked() {
                        doc.seq_show_all_sites = !doc.seq_show_all_sites;
                    }
                });
            });
            ui.add_space(3.0);
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("Highlighted:").font(theme::bold(11.0)).color(theme::TEXT_MUTED()));
                if doc.selected_enzymes.is_empty() {
                    ui.label(RichText::new("none — click an enzyme below to highlight its sites on the map and sequence").size(11.0).color(theme::TEXT_FAINT()));
                }
                let mut remove: Option<usize> = None;
                for (i, e) in doc.selected_enzymes.iter().enumerate() {
                    let txt = format!("{}  ×", e);
                    let btn = egui::Button::new(RichText::new(txt).size(11.5).color(theme::ACCENT_DARK()))
                        .fill(theme::ACCENT_SOFT())
                        .stroke(Stroke::new(1.0, theme::lit(0xa9, 0xc8, 0xf0)))
                        .corner_radius(10);
                    if ui.add(btn).on_hover_text("Click to remove from highlighted enzymes").clicked() {
                        remove = Some(i);
                    }
                }
                if let Some(i) = remove {
                    doc.selected_enzymes.remove(i);
                }
            });
        });
    theme::hline(ui, theme::BORDER());

    // table
    ScrollArea::vertical().id_salt("enzymes_scroll").auto_shrink([false, false]).show(ui, |ui| {
        egui::Frame::NONE.inner_margin(egui::Margin::symmetric(14, 6)).show(ui, |ui| {
            // header row
            let hdr_bg = theme::lit(0xf1, 0xf4, 0xf8);
            egui::Frame::NONE.fill(hdr_bg).inner_margin(egui::Margin::symmetric(8, 5)).corner_radius(4).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.allocate_ui_with_layout(Vec2::new(130.0, 18.0), Layout::left_to_right(Align::Center), |ui| {
                        ui.label(RichText::new("Enzyme").font(theme::bold(11.5)).color(theme::TEXT_MUTED()));
                    });
                    ui.allocate_ui_with_layout(Vec2::new(60.0, 18.0), Layout::left_to_right(Align::Center), |ui| {
                        ui.label(RichText::new("# Sites").font(theme::bold(11.5)).color(theme::TEXT_MUTED()));
                    });
                    ui.allocate_ui_with_layout(Vec2::new(330.0, 18.0), Layout::left_to_right(Align::Center), |ui| {
                        ui.label(RichText::new("Positions").font(theme::bold(11.5)).color(theme::TEXT_MUTED()));
                    });
                    ui.label(RichText::new("Notes").font(theme::bold(11.5)).color(theme::TEXT_MUTED()));
                });
            });
            for (ri, r) in shown.iter().enumerate() {
                let highlighted = doc.selected_enzymes.iter().any(|e| e.eq_ignore_ascii_case(r.enz.name));
                let row_bg = if highlighted {
                    theme::ACCENT_SOFT2()
                } else if ri % 2 == 1 {
                    theme::lit(0xfa, 0xfb, 0xfd)
                } else {
                    theme::lit(255, 255, 255)
                };
                egui::Frame::NONE.fill(row_bg).inner_margin(egui::Margin::symmetric(8, 3)).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        // enzyme name (click toggles highlight)
                        ui.allocate_ui_with_layout(Vec2::new(130.0, 22.0), Layout::left_to_right(Align::Center), |ui| {
                            let color = if highlighted { theme::ACCENT() } else { theme::TEXT() };
                            let font = if highlighted { theme::bold(12.5) } else { FontId::proportional(12.5) };
                            let ename: &'static str = r.enz.name;
                            let lbl = ui.add(egui::Label::new(RichText::new(ename).font(font).color(color)).sense(Sense::click()));
                            let lbl = lbl.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(format!("{} sites of {} ({}) · right-click for options", r.sites.len(), ename, r.enz.site));
                            if lbl.clicked() {
                                if let Some(i) = doc.selected_enzymes.iter().position(|e| e.eq_ignore_ascii_case(ename)) {
                                    doc.selected_enzymes.remove(i);
                                } else {
                                    doc.selected_enzymes.push(ename.to_string());
                                }
                            }
                            lbl.context_menu(|ui| {
                                ui.set_min_width(198.0);
                                super::ctx_menu::enzyme_menu(ui, doc, ename, rows, actions);
                            });
                        });
                        ui.allocate_ui_with_layout(Vec2::new(60.0, 22.0), Layout::left_to_right(Align::Center), |ui| {
                            ui.label(RichText::new(format!("{}", r.sites.len())).monospace().size(12.0).color(theme::TEXT()));
                        });
                        ui.allocate_ui_with_layout(Vec2::new(330.0, 22.0), Layout::left_to_right(Align::Center), |ui| {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 3.0;
                                for (pi, s) in r.sites.iter().enumerate().take(14) {
                                    if pi > 0 {
                                        ui.label(RichText::new(",").size(11.5).color(theme::TEXT_FAINT()));
                                    }
                                    let pos_label = format!("{}", s.top_cut);
                                    let l = ui.add(egui::Label::new(RichText::new(pos_label).size(11.5).color(theme::ACCENT())).sense(Sense::click()));
                                    if l.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(format!("Go to {} site at position {}", r.enz.name, s.top_cut)).clicked() {
                                        actions.push(Action::FocusPosition((s.pos).min(doc.len().saturating_sub(1))));
                                    }
                                }
                                if r.sites.len() > 14 {
                                    ui.label(RichText::new(format!("… +{}", r.sites.len() - 14)).size(11.0).color(theme::TEXT_FAINT()));
                                }
                            });
                        });
                        let oh = r.sites.first().map(|s| s.overhang.clone()).unwrap_or_default();
                        let note = if r.enz.is_blunt() {
                            format!("{}  ·  blunt", r.enz.cut_pattern())
                        } else {
                            format!("{}  ·  {} ({})", r.enz.cut_pattern(), r.enz.overhang_description(), oh)
                        };
                        ui.label(RichText::new(note).monospace().size(10.5).color(theme::TEXT_MUTED()));
                    });
                });
            }
            if shown.is_empty() {
                ui.add_space(20.0);
                ui.vertical_centered(|ui| {
                    ui.label(RichText::new("No enzymes match this set or search.").size(13.0).color(theme::TEXT_MUTED()));
                });
                ui.add_space(20.0);
            }
            ui.add_space(10.0);
            if doc.enzyme_set != "Noncutters" && !noncutters.is_empty() {
                let nc_bg = theme::lit(0xf3, 0xec, 0xfb);
                egui::Frame::NONE.fill(nc_bg).inner_margin(egui::Margin::symmetric(10, 6)).corner_radius(6).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(format!("Noncutters ({})", noncutters.len())).font(theme::bold(12.0)).color(theme::lit(0x5b, 0x2a, 0x86)));
                        ui.label(RichText::new("enzymes that do not cut this sequence").size(11.0).color(theme::TEXT_MUTED()));
                    });
                    ui.add_space(2.0);
                    let names: Vec<String> = noncutters.iter().map(|r| r.enz.name.to_string()).collect();
                    ui.label(RichText::new(names.join("  ·  ")).size(11.0).color(theme::lit(0x4c, 0x35, 0x66)));
                });
            }
            ui.add_space(12.0);
        });
    });
}

// =====================================================================
// Features
// =====================================================================

/// Colours of the feature-type chip on a feature card (background, text).
fn type_chip_colors(ftype: &str) -> (egui::Color32, egui::Color32) {
    match ftype {
        "CDS" => (theme::GREEN_SOFT(), theme::lit(0x1c, 0x5e, 0x37)),
        "rep_origin" => (theme::AMBER_SOFT(), theme::lit(0x5c, 0x44, 0x00)),
        "promoter" | "terminator" | "RBS" | "regulatory" => (theme::lit(0xec, 0xe7, 0xfb), theme::lit(0x4c, 0x33, 0x8c)),
        "protein_bind" | "primer_bind" => (theme::ACCENT_SOFT(), theme::ACCENT_DARK()),
        _ => (theme::lit(0xea, 0xef, 0xf5), theme::lit(0x3d, 0x4a, 0x5c)),
    }
}

/// One-line description shown under the feature name on its card.
fn feature_summary(f: &model::Feature, doc: &DnaDoc) -> String {
    let mut parts: Vec<String> = Vec::new();
    let gene = f.qualifier("gene").map(genecraft::sequtil::html_to_text).unwrap_or_default();
    if !gene.is_empty() {
        parts.push(gene);
    }
    let product = f.product();
    if !product.is_empty() {
        parts.push(product);
    }
    let mut s = parts.join(" · ");
    let tr = f.translation().or_else(|| {
        if f.is_cds() {
            let t = f.compute_translation(&doc.seq, doc.len());
            if t.is_empty() {
                None
            } else {
                Some(t)
            }
        } else {
            None
        }
    });
    if let Some(tr) = tr {
        let clean = tr.trim_end_matches('*');
        if !clean.is_empty() {
            let t = if f.is_cds() {
                format!("{} aa · {:.1} kDa", clean.len(), genecraft::sequtil::protein_mw(clean) / 1000.0)
            } else {
                format!("{} aa", clean.len())
            };
            s = if s.is_empty() { t } else { format!("{}  ·  {}", s, t) };
        }
    }
    if s.is_empty() {
        s = f.note();
    }
    s.chars().take(110).collect()
}

/// `c` blended towards `base` by `k` (0 = c, 1 = base).
fn tint_toward(c: egui::Color32, base: egui::Color32, k: f32) -> egui::Color32 {
    let m = |v: u8, b: u8| (v as f32 * (1.0 - k) + b as f32 * k).round().clamp(0.0, 255.0) as u8;
    egui::Color32::from_rgb(m(c.r(), base.r()), m(c.g(), base.g()), m(c.b(), base.b()))
}

/// Filter chip above the feature cards (type counts).
fn filter_chip(ui: &mut Ui, label: &str, selected: bool, bg: egui::Color32, fg: egui::Color32) -> bool {
    let text = RichText::new(label).size(11.5).color(if selected { egui::Color32::WHITE } else { fg });
    let btn = egui::Button::new(text)
        .fill(if selected { theme::ACCENT() } else { bg })
        .stroke(Stroke::new(1.0_f32, if selected { theme::ACCENT_DARK() } else { theme::BORDER_SOFT() }))
        .corner_radius(10);
    ui.add(btn).clicked()
}

/// The Features tab: one card per feature with its colour, direction, type, location, a
/// miniature map track and its gene/product/translation summary (not a plain table).
pub fn features_view(ui: &mut Ui, doc: &mut DnaDoc, actions: &mut Vec<Action>, state: &mut TableState) {
    let n = doc.features.len();
    let q = state.feature_search.trim().to_ascii_lowercase();
    let len = doc.len();
    // type counts for the filter chips
    let mut types: Vec<(String, usize)> = Vec::new();
    for f in &doc.features {
        match types.iter_mut().find(|(t, _)| *t == f.ftype) {
            Some((_, c)) => *c += 1,
            None => types.push((f.ftype.clone(), 1)),
        }
    }
    types.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    if !state.feature_type_filter.is_empty() && !types.iter().any(|(t, _)| *t == state.feature_type_filter) {
        state.feature_type_filter.clear();
    }
    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by_key(|&i| doc.features[i].span().0);
    let shown: Vec<usize> = order
        .into_iter()
        .filter(|&i| {
            let f = &doc.features[i];
            let ok_type = state.feature_type_filter.is_empty() || f.ftype == state.feature_type_filter;
            let ok_q = q.is_empty() || f.name.to_ascii_lowercase().contains(&q) || f.ftype.to_ascii_lowercase().contains(&q);
            ok_type && ok_q
        })
        .collect();

    egui::Frame::NONE.fill(theme::BG_PANEL()).inner_margin(egui::Margin::symmetric(14, 8)).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(RichText::new(format!("{} Features", n)).font(theme::bold(14.0)).color(theme::TEXT()));
            ui.add_space(8.0);
            if theme::soft_button(ui, "+ Add Feature").clicked() {
                actions.push(Action::EditFeature(None));
            }
            let has_sel = doc.selected_feature.is_some();
            if ui.add_enabled(has_sel, egui::Button::new(RichText::new(tr("Edit")).size(12.0))).clicked() {
                actions.push(Action::EditFeature(doc.selected_feature));
            }
            if ui.add_enabled(has_sel, egui::Button::new(RichText::new(tr("Duplicate")).size(12.0))).clicked() {
                if let Some(id) = doc.selected_feature {
                    actions.push(Action::DuplicateFeature(id));
                }
            }
            if ui.add_enabled(has_sel, egui::Button::new(RichText::new(tr("Delete")).size(12.0))).clicked() {
                if let Some(id) = doc.selected_feature {
                    actions.push(Action::DeleteFeature(id));
                }
            }
            if theme::soft_button(ui, "Detect Features…").clicked() {
                actions.push(Action::OpenDetect);
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                search_box(ui, &mut state.feature_search, "Filter features…");
                if ui.add(egui::Button::new(RichText::new(tr("Show All")).size(11.5))).clicked() {
                    for f in doc.features.iter_mut() {
                        f.visible = true;
                    }
                }
                if ui.add(egui::Button::new(RichText::new(tr("Hide All")).size(11.5))).clicked() {
                    for f in doc.features.iter_mut() {
                        f.visible = false;
                    }
                }
            });
        });
        if n > 0 {
            ui.add_space(5.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 5.0;
                ui.label(RichText::new(tr("Type")).font(theme::bold(10.5)).color(theme::TEXT_FAINT()));
                if filter_chip(ui, &format!("{} {}", tr("All"), n), state.feature_type_filter.is_empty(), theme::lit(0xea, 0xef, 0xf5), theme::lit(0x3d, 0x4a, 0x5c)) {
                    state.feature_type_filter.clear();
                }
                for (t, c) in &types {
                    let sel = state.feature_type_filter == *t;
                    let (bg, fg) = type_chip_colors(t);
                    let label = format!("{}  {}", t, c);
                    if filter_chip(ui, &label, sel, bg, fg) {
                        state.feature_type_filter = if sel { String::new() } else { t.clone() };
                    }
                }
            });
        }
    });
    theme::hline(ui, theme::BORDER());

    ScrollArea::vertical().id_salt("features_scroll").auto_shrink([false, false]).show(ui, |ui| {
        egui::Frame::NONE.inner_margin(egui::Margin::symmetric(14, 10)).show(ui, |ui| {
            if n == 0 {
                ui.add_space(30.0);
                ui.vertical_centered(|ui| {
                    ui.label(RichText::new("No features have been added to this sequence yet.").size(13.0).color(theme::TEXT_MUTED()));
                    ui.add_space(4.0);
                    ui.label(RichText::new("Use “+ Add Feature” or “Detect Common Features…” to annotate it.").size(12.0).color(theme::TEXT_FAINT()));
                });
                ui.add_space(30.0);
                return;
            }
            if shown.is_empty() {
                ui.add_space(26.0);
                ui.vertical_centered(|ui| {
                    ui.label(RichText::new(tr("No feature matches the search or type filter.")).size(12.5).color(theme::TEXT_MUTED()));
                });
                ui.add_space(26.0);
                return;
            }
            for &idx in &shown {
                let fid = doc.features[idx].id;
                let selected = doc.selected_feature == Some(fid);
                let (name, ftype, color_hex, dir, start, end, total_len, visible, spans_origin) = {
                    let f = &doc.features[idx];
                    let (s, e) = f.span();
                    (f.name.clone(), f.ftype.clone(), f.color(), f.directionality, s, e, f.total_len(), f.visible, e > len)
                };
                let summary = feature_summary(&doc.features[idx], doc);
                let col = model::parse_hex_color(&color_hex);
                let (bg, border, bw) = if selected {
                    (theme::ACCENT_SOFT(), theme::ACCENT(), 1.5_f32)
                } else {
                    (theme::lit(255, 255, 255), theme::BORDER_SOFT(), 1.0_f32)
                };
                let card = egui::Frame::NONE.fill(bg).stroke(Stroke::new(bw, border)).corner_radius(9).inner_margin(egui::Margin::symmetric(12, 8));
                // where the visibility switch of this card sits (clicked instead of selecting)
                let mut toggle_rect = Rect::NOTHING;
                let inner = card.show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        // coloured accent bar + direction badge
                        let (bar, _) = ui.allocate_exact_size(Vec2::new(5.0, 40.0), Sense::hover());
                        ui.painter().rect_filled(bar, 2.5, col);
                        ui.add_space(3.0);
                        let (badge, _) = ui.allocate_exact_size(Vec2::new(28.0, 28.0), Sense::hover());
                        // a soft disc tinted with the feature colour, with a readable arrow
                        let disc = tint_toward(col, theme::BG_PANEL(), if theme::is_dark() { 0.78 } else { 0.80 });
                        ui.painter().circle_filled(badge.center(), 14.0, disc);
                        ui.painter().circle_stroke(badge.center(), 14.0, Stroke::new(1.0_f32, col));
                        let arrow = match dir {
                            1 => "→",
                            2 => "←",
                            3 => "↔",
                            _ => "•",
                        };
                        let ac = match dir {
                            1 => theme::GREEN(),
                            2 => theme::RED(),
                            _ => theme::TEXT_MUTED(),
                        };
                        ui.painter().text(badge.center(), Align2::CENTER_CENTER, arrow, theme::bold(15.0), ac);
                        ui.add_space(4.0);
                        ui.vertical(|ui| {
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(if name.is_empty() { tr("(unnamed)") } else { name.as_str() }).font(theme::bold(13.0)).color(theme::TEXT()));
                                let (cbg, cfg) = type_chip_colors(&ftype);
                                theme::badge(ui, &ftype, cbg, cfg);
                                let loc = if spans_origin { format!("{}–{} ↻", start + 1, end - len) } else { format!("{}–{}", start + 1, end) };
                                ui.label(RichText::new(format!("{}  ·  {} bp", loc, genecraft::sequtil::fmt_int(total_len))).size(11.5).color(theme::TEXT_MUTED()));
                                if let Some(m) = doc.feature_mutations(&doc.features[idx]) {
                                    theme::badge(ui, &m.short_label(), theme::RED_SOFT(), theme::RED());
                                }
                            });
                            if !summary.is_empty() {
                                ui.add(egui::Label::new(RichText::new(&summary).size(11.0).color(theme::TEXT_MUTED())).truncate());
                            }
                            if let Some(m) = doc.feature_mutations(&doc.features[idx]) {
                                ui.add(egui::Label::new(RichText::new(format!("Mutations: {}", m.summary())).size(11.0).color(theme::RED())).truncate());
                            }
                        });
                        // right side: visibility switch + miniature map track
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let (sw, sw_resp) = ui.allocate_exact_size(Vec2::new(30.0, 16.0), Sense::click());
                            toggle_rect = sw;
                            let p = ui.painter();
                            let track_col = if visible { theme::ACCENT() } else { theme::lit(0xc3, 0xcb, 0xd5) };
                            p.rect_filled(sw, 8.0, if visible { theme::ACCENT_SOFT() } else { theme::lit(0xe8, 0xec, 0xf1) });
                            p.rect_stroke(sw, 8.0, Stroke::new(1.0_f32, track_col), egui::StrokeKind::Inside);
                            let kx = if visible { sw.right() - 8.0 } else { sw.left() + 8.0 };
                            p.circle_filled(Pos2::new(kx, sw.center().y), 5.5, if visible { theme::ACCENT() } else { theme::lit(0x9a, 0xa5, 0xb1) });
                            let _ = sw_resp;
                            ui.add_space(8.0);
                            let (track, _) = ui.allocate_exact_size(Vec2::new(128.0, 10.0), Sense::hover());
                            let p = ui.painter();
                            p.rect_filled(track, 5.0, if theme::is_dark() { theme::lit(0x2a, 0x33, 0x40) } else { theme::lit(0xe3, 0xe8, 0xef) });
                            if len > 0 {
                                let s = (start as f32 / len as f32).clamp(0.0, 1.0);
                                let e = (end as f32 / len as f32).clamp(0.0, 1.0);
                                let x0 = track.left() + s * track.width();
                                let x1 = track.left() + e * track.width();
                                let w = (x1 - x0).max(4.0).min(track.right() - x0);
                                let r = Rect::from_min_size(Pos2::new(x0, track.top()), Vec2::new(w, track.height()));
                                p.rect_filled(r, 5.0, if visible { col } else { theme::lit(0xb6, 0xbf, 0xca) });
                            }
                        });
                    });
                });
                let row_rect = inner.response.rect;
                let click = ui.interact(row_rect, ui.id().with(("feat_row", fid)), Sense::click());
                let mut toggled = false;
                if click.clicked() {
                    let on_switch = click.interact_pointer_pos().map(|pos| toggle_rect.contains(pos)).unwrap_or(false);
                    if on_switch {
                        toggled = true;
                    } else {
                        doc.selected_feature = Some(fid);
                        doc.selected_primer = None;
                    }
                }
                if toggled {
                    doc.features[idx].visible = !visible;
                } else if click.double_clicked() {
                    doc.selected_feature = Some(fid);
                    actions.push(Action::EditFeature(Some(fid)));
                }
                if !toggled && click.secondary_clicked() {
                    doc.selected_feature = Some(fid);
                    doc.selected_primer = None;
                }
                click.context_menu(|ui| {
                    ui.set_min_width(204.0);
                    super::ctx_menu::feature_menu(ui, doc, fid, actions);
                });
                if click.hovered() && !selected && !toggled {
                    ui.painter().rect_stroke(row_rect, 9.0, Stroke::new(1.0_f32, theme::lit(0xb9, 0xcf, 0xec)), egui::StrokeKind::Inside);
                }
                // details for the selected feature
                if selected {
                    egui::Frame::NONE
                        .fill(theme::ACCENT_SOFT2())
                        .inner_margin(theme::margin(40, 6, 12, 10))
                        .corner_radius(8)
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            let f = &mut doc.features[idx];
                            let gene = f.qualifier("gene").map(genecraft::sequtil::html_to_text).unwrap_or_default();
                            let product = f.product();
                            let note = f.note();
                            let translation = f.translation();
                            let _ = ui.checkbox(&mut f.visible, tr("Show on map and sequence"));
                            if !gene.is_empty() {
                                ui.horizontal(|ui| {
                                    ui.label(RichText::new(tr("Gene:")).font(theme::bold(11.5)).color(theme::TEXT_MUTED()));
                                    ui.label(RichText::new(gene).size(12.0));
                                });
                            }
                            if !product.is_empty() {
                                ui.horizontal_wrapped(|ui| {
                                    ui.label(RichText::new(tr("Product:")).font(theme::bold(11.5)).color(theme::TEXT_MUTED()));
                                    ui.label(RichText::new(product).size(12.0));
                                });
                            }
                            if let Some(trl) = translation.as_ref() {
                                ui.horizontal(|ui| {
                                    ui.label(RichText::new(tr("Translation:")).font(theme::bold(11.5)).color(theme::TEXT_MUTED()));
                                    ui.label(
                                        RichText::new(format!(
                                            "{} aa  ·  {:.0} kDa",
                                            trl.trim_end_matches('*').len(),
                                            genecraft::sequtil::protein_mw(trl.trim_end_matches('*')) / 1000.0
                                        ))
                                        .size(11.5)
                                        .color(theme::TEXT_MUTED()),
                                    );
                                });
                                ui.add(egui::Label::new(RichText::new(trl.clone()).font(theme::mono(11.0)).color(theme::ACCENT_DARK())).wrap());
                            }
                            // minimal CDS checks: internal stop codon, join() reading frame
                            for w in genecraft::mutations::cds_warnings(f, &doc.seq, len) {
                                ui.add(egui::Label::new(RichText::new(w).size(11.5).color(theme::AMBER())).wrap());
                            }
                            if let Some(v) = f.transl_table() {
                                ui.add(egui::Label::new(RichText::new(tf("transl_table={} is recorded but not applied — translations use the standard genetic code (table 1)", &[v])).size(11.5).color(theme::TEXT_MUTED())).wrap());
                            }
                            if !note.is_empty() {
                                ui.add(egui::Label::new(RichText::new(note).size(12.0).color(theme::TEXT())).wrap());
                            }
                        });
                }
                ui.add_space(6.0);
            }
            ui.add_space(6.0);
        });
    });
}

// =====================================================================
// Primers
// =====================================================================
pub fn primers_view(ui: &mut Ui, doc: &mut DnaDoc, actions: &mut Vec<Action>, state: &mut TableState, status: &mut String) {
    let n = doc.primers.len();
    let q = state.primer_search.trim().to_ascii_lowercase();
    let shown: Vec<usize> = (0..n)
        .filter(|&i| {
            let p = &doc.primers[i];
            q.is_empty() || p.name.to_ascii_lowercase().contains(&q) || p.sequence.to_ascii_lowercase().contains(&q)
        })
        .collect();

    egui::Frame::NONE.fill(theme::BG_PANEL()).inner_margin(egui::Margin::symmetric(14, 8)).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(RichText::new(format!("{} Primers", n)).font(theme::bold(14.0)).color(theme::TEXT()));
            ui.add_space(8.0);
            if theme::soft_button(ui, "+ Add Primer").clicked() {
                actions.push(Action::EditPrimer(None));
            }
            if theme::soft_button(ui, tr("Primer Database…")).clicked() {
                actions.push(Action::OpenPrimerDbDialog);
            }
            let has_sel = doc.selected_primer.is_some();
            if ui.add_enabled(has_sel, egui::Button::new(RichText::new(tr("Edit")).size(12.0))).clicked() {
                actions.push(Action::EditPrimer(doc.selected_primer));
            }
            if ui.add_enabled(has_sel, egui::Button::new(RichText::new(tr("Duplicate")).size(12.0))).clicked() {
                if let Some(id) = doc.selected_primer {
                    actions.push(Action::DuplicatePrimer(id));
                }
            }
            if ui.add_enabled(has_sel, egui::Button::new(RichText::new(tr("Use in PCR…")).size(12.0))).clicked() {
                if let Some(pid) = doc.selected_primer {
                    let fwd = doc
                        .primers
                        .iter()
                        .find(|p| p.id == pid)
                        .map(|p| !p.bindings.iter().any(|b| b.bound_strand == 1) && p.bindings.iter().any(|b| b.bound_strand == 0))
                        .unwrap_or(false);
                    actions.push(Action::OpenPcrDialogWith {
                        fwd: if fwd { None } else { Some(pid) },
                        rev: if fwd { Some(pid) } else { None },
                    });
                }
            }
            if ui.add_enabled(has_sel, egui::Button::new(RichText::new(tr("Delete")).size(12.0))).clicked() {
                if let Some(id) = doc.selected_primer {
                    actions.push(Action::DeletePrimer(id));
                }
            }
            if ui.add_enabled(has_sel, egui::Button::new(RichText::new(tr("Analyze")).size(12.0))).clicked() {
                if let Some(pid) = doc.selected_primer {
                    if let Some(p) = doc.primers.iter().find(|x| x.id == pid) {
                        let gc = p.gc();
                        *status = format!(
                            "{}: {} nt, Tm {:.1}°C (NN, 50 mM Na⁺), GC {:.1}%, {} binding site(s){}",
                            p.name,
                            p.len(),
                            p.tm(),
                            gc,
                            p.bindings.len(),
                            if p.bindings.is_empty() { " — no exact match on this sequence" } else { "" }
                        );
                    }
                }
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                search_box(ui, &mut state.primer_search, "Filter primers…");
            });
        });
    });
    theme::hline(ui, theme::BORDER());

    ScrollArea::vertical().id_salt("primers_scroll").auto_shrink([false, false]).show(ui, |ui| {
        egui::Frame::NONE.inner_margin(egui::Margin::symmetric(14, 8)).show(ui, |ui| {
            if n == 0 {
                ui.add_space(30.0);
                ui.vertical_centered(|ui| {
                    ui.label(RichText::new("No primers for this sequence.").size(13.0).color(theme::TEXT_MUTED()));
                    ui.add_space(4.0);
                    ui.label(RichText::new("Use “+ Add Primer” to add one; binding sites and Tm are computed automatically.").size(12.0).color(theme::TEXT_FAINT()));
                });
                ui.add_space(30.0);
                return;
            }
            egui::Frame::NONE.fill(theme::lit(0xf1, 0xf4, 0xf8)).inner_margin(egui::Margin::symmetric(10, 5)).corner_radius(4).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.allocate_ui_with_layout(Vec2::new(24.0, 18.0), Layout::left_to_right(Align::Center), |ui| { ui.label(RichText::new("").size(11.0)); });
                    ui.allocate_ui_with_layout(Vec2::new(140.0, 18.0), Layout::left_to_right(Align::Center), |ui| { ui.label(RichText::new("Primer").font(theme::bold(11.5)).color(theme::TEXT_MUTED())); });
                    ui.allocate_ui_with_layout(Vec2::new(360.0, 18.0), Layout::left_to_right(Align::Center), |ui| { ui.label(RichText::new("Sequence (5'→3')").font(theme::bold(11.5)).color(theme::TEXT_MUTED())); });
                    ui.allocate_ui_with_layout(Vec2::new(48.0, 18.0), Layout::left_to_right(Align::Center), |ui| { ui.label(RichText::new("Length").font(theme::bold(11.5)).color(theme::TEXT_MUTED())); });
                    ui.allocate_ui_with_layout(Vec2::new(56.0, 18.0), Layout::left_to_right(Align::Center), |ui| { ui.label(RichText::new("Tm").font(theme::bold(11.5)).color(theme::TEXT_MUTED())); });
                    ui.allocate_ui_with_layout(Vec2::new(56.0, 18.0), Layout::left_to_right(Align::Center), |ui| { ui.label(RichText::new("GC%").font(theme::bold(11.5)).color(theme::TEXT_MUTED())); });
                    ui.label(RichText::new("Binding Sites").font(theme::bold(11.5)).color(theme::TEXT_MUTED()));
                });
            });
            for (ri, &idx) in shown.iter().enumerate() {
                let pid = doc.primers[idx].id;
                let selected = doc.selected_primer == Some(pid);
                let (name, sequence, length, tm, gc, visible, bindings, description) = {
                    let p = &doc.primers[idx];
                    (p.name.clone(), p.sequence.clone(), p.len(), p.tm(), p.gc(), p.visible, p.bindings.clone(), p.description.clone())
                };
                let bg = if selected {
                    theme::ACCENT_SOFT()
                } else if ri % 2 == 1 {
                    theme::lit(0xfa, 0xfb, 0xfd)
                } else {
                    theme::lit(255, 255, 255)
                };
                let frame = egui::Frame::NONE.fill(bg).inner_margin(egui::Margin::symmetric(10, 5)).corner_radius(4);
                let inner = frame.show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.allocate_ui_with_layout(Vec2::new(24.0, 22.0), Layout::left_to_right(Align::Center), |ui| {
                            let (r, _) = ui.allocate_exact_size(Vec2::splat(10.0), Sense::hover());
                            ui.painter().circle_filled(r.center(), 4.5, if visible { theme::PURPLE() } else { theme::TEXT_FAINT() });
                        });
                        ui.allocate_ui_with_layout(Vec2::new(140.0, 22.0), Layout::left_to_right(Align::Center), |ui| {
                            ui.add(egui::Label::new(RichText::new(if name.is_empty() { "(unnamed)" } else { &name }).font(theme::bold(12.5)).color(theme::TEXT())).truncate());
                        });
                        ui.allocate_ui_with_layout(Vec2::new(360.0, 22.0), Layout::left_to_right(Align::Center), |ui| {
                            ui.add(egui::Label::new(RichText::new(sequence.clone()).font(theme::mono(11.0)).color(theme::ACCENT_DARK())).truncate());
                        });
                        ui.allocate_ui_with_layout(Vec2::new(48.0, 22.0), Layout::left_to_right(Align::Center), |ui| {
                            ui.label(RichText::new(format!("{}", length)).size(12.0));
                        });
                        ui.allocate_ui_with_layout(Vec2::new(56.0, 22.0), Layout::left_to_right(Align::Center), |ui| {
                            ui.label(RichText::new(format!("{:.0}°C", tm)).size(12.0));
                        });
                        ui.allocate_ui_with_layout(Vec2::new(56.0, 22.0), Layout::left_to_right(Align::Center), |ui| {
                            ui.label(RichText::new(format!("{:.0}%", gc)).size(12.0));
                        });
                        if bindings.is_empty() {
                            ui.label(RichText::new("no binding site").size(11.5).color(theme::TEXT_FAINT()));
                        } else {
                            let txt: Vec<String> = bindings.iter().take(3).map(|b| format!("{}–{}", b.start + 1, b.end.min(doc.len()))).collect();
                            ui.label(RichText::new(txt.join(", ")).monospace().size(11.0).color(theme::TEXT_MUTED()));
                        }
                    });
                });
                let row_rect = inner.response.rect;
                let click = ui.interact(row_rect, ui.id().with(("primer_row", pid)), Sense::click());
                if click.clicked() {
                    doc.selected_primer = Some(pid);
                    doc.selected_feature = None;
                }
                if click.double_clicked() {
                    doc.selected_primer = Some(pid);
                    actions.push(Action::EditPrimer(Some(pid)));
                }
                if click.secondary_clicked() {
                    doc.selected_primer = Some(pid);
                    doc.selected_feature = None;
                }
                click.context_menu(|ui| {
                    ui.set_min_width(216.0);
                    super::ctx_menu::primer_menu(ui, doc, pid, actions);
                });
                if click.hovered() {
                    ui.painter().rect_stroke(row_rect, 4.0, Stroke::new(1.0, theme::lit(0xb9, 0xcf, 0xec)), egui::StrokeKind::Inside);
                }
                if selected {
                    egui::Frame::NONE.fill(theme::ACCENT_SOFT2()).inner_margin(theme::margin(46, 6, 12, 10)).corner_radius(6).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.checkbox(&mut doc.primers[idx].visible, "Show on map and sequence");
                        ui.add_space(2.0);
                        let role_fwd = !(bindings.iter().any(|b| b.bound_strand == 1) == false && bindings.iter().any(|b| b.bound_strand == 0));
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            if ui.add(egui::Button::new(RichText::new(tr("Edit Primer…")).size(11.5))).clicked() {
                                actions.push(Action::EditPrimer(Some(pid)));
                            }
                            if ui.add(egui::Button::new(RichText::new(tr("Duplicate")).size(11.5))).clicked() {
                                actions.push(Action::DuplicatePrimer(pid));
                            }
                            if ui.add(egui::Button::new(RichText::new(tr("Copy Sequence")).size(11.5))).clicked() {
                                actions.push(Action::CopyText { text: sequence.clone(), label: "primer sequence".into() });
                            }
                            if ui.add(egui::Button::new(RichText::new(if role_fwd { "Use in PCR as Forward…" } else { "Use in PCR as Reverse…" }).size(11.5))).clicked() {
                                actions.push(Action::OpenPcrDialogWith {
                                    fwd: if role_fwd { Some(pid) } else { None },
                                    rev: if role_fwd { None } else { Some(pid) },
                                });
                            }
                            if ui.add(egui::Button::new(RichText::new(tr("Delete")).size(11.5))).clicked() {
                                actions.push(Action::DeletePrimer(pid));
                            }
                        });
                        if !description.is_empty() {
                            ui.add(egui::Label::new(RichText::new(description.clone()).size(12.0)).wrap());
                        }
                        for (bi, b) in bindings.iter().enumerate() {
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(format!("Site {}:", bi + 1)).font(theme::bold(11.0)).color(theme::TEXT_MUTED()));
                                ui.label(
                                    RichText::new(format!(
                                        "{}–{}  ({})  Tm {:.0}°C  annealed {}",
                                        b.start + 1,
                                        b.end.min(doc.len()),
                                        if b.bound_strand == 1 { "top strand, forward" } else { "bottom strand, reverse" },
                                        b.tm,
                                        b.annealed
                                    ))
                                    .font(theme::mono(10.5))
                                    .color(theme::TEXT()),
                                );
                            });
                        }
                    });
                }
            }
            ui.add_space(12.0);
        });
    });
}

// =====================================================================
// History
// =====================================================================
pub fn history_view(ui: &mut Ui, doc: &mut DnaDoc) {
    egui::Frame::NONE.fill(theme::BG_PANEL()).inner_margin(egui::Margin::symmetric(14, 8)).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(RichText::new(format!("{} History", doc.history.len())).font(theme::bold(14.0)).color(theme::TEXT()));
            let hn = doc.history.len();
            ui.label(RichText::new(format!("action{} recorded on this document", if hn == 1 { "" } else { "s" })).size(11.5).color(theme::TEXT_MUTED()));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.selectable_label(!doc.history_text_mode, RichText::new("Graph").size(12.0)).clicked() {
                    doc.history_text_mode = false;
                }
                if ui.selectable_label(doc.history_text_mode, RichText::new("Text").size(12.0)).clicked() {
                    doc.history_text_mode = true;
                }
            });
        });
    });
    theme::hline(ui, theme::BORDER());
    ScrollArea::vertical().id_salt("history_scroll").auto_shrink([false, false]).show(ui, |ui| {
        egui::Frame::NONE.inner_margin(egui::Margin::symmetric(24, 14)).show(ui, |ui| {
            if doc.history_text_mode {
                for h in &doc.history {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(&h.time).font(theme::mono(10.0)).color(theme::TEXT_FAINT()));
                        ui.label(RichText::new(h.to_text()).size(12.0).color(theme::TEXT()));
                    });
                }
                return;
            }
            let nodes = doc.history.clone();
            // compute depth per node
            let depth_of = |id: u32| -> usize {
                let mut depth = 0usize;
                let mut cur = id;
                for _ in 0..16 {
                    match nodes.iter().find(|n| n.id == cur).and_then(|n| n.parent) {
                        Some(p) => {
                            depth += 1;
                            cur = p;
                        }
                        None => break,
                    }
                }
                depth
            };
            // Simple graph layout: newest step on top, ancestors indented beneath
            for (i, h) in nodes.iter().enumerate().rev() {
                let depth = depth_of(h.id);
                ui.horizontal(|ui| {
                    ui.add_space(depth as f32 * 26.0);
                    let (icon, col) = match h.kind {
                        model::HistoryKind::File => (super::icons::Icon::HistFile, theme::TEXT_MUTED()),
                        model::HistoryKind::Feature => (super::icons::Icon::HistFeature, theme::GREEN()),
                        model::HistoryKind::Primer => (super::icons::Icon::HistPrimer, theme::PURPLE()),
                        model::HistoryKind::Edit => (super::icons::Icon::HistEdit, theme::ACCENT()),
                        model::HistoryKind::Topology => (super::icons::Icon::HistTopology, theme::AMBER()),
                        model::HistoryKind::InsertFragment => (super::icons::Icon::HistInsert, theme::ACCENT()),
                        model::HistoryKind::Pcr => (super::icons::Icon::HistPcr, theme::GREEN()),
                        model::HistoryKind::GoldenGate => (super::icons::Icon::HistGate, theme::AMBER()),
                        model::HistoryKind::Detect => (super::icons::Icon::HistDetect, theme::GREEN()),
                        model::HistoryKind::Export => (super::icons::Icon::HistExport, theme::TEXT_MUTED()),
                    };
                    let (r, _) = ui.allocate_exact_size(Vec2::splat(28.0), Sense::hover());
                    ui.painter().circle_filled(r.center(), 13.0, col.gamma_multiply(0.16));
                    super::icons::paint(ui.painter(), Rect::from_center_size(r.center(), Vec2::splat(16.0)), icon, col);
                    ui.add_space(4.0);
                    egui::Frame::NONE
                        .fill(theme::BG_PANEL())
                        .stroke(Stroke::new(1.0, if i == nodes.len() - 1 { theme::lit(0xa9, 0xc8, 0xf0) } else { theme::BORDER() }))
                        .corner_radius(7)
                        .inner_margin(egui::Margin::symmetric(10, 6))
                        .show(ui, |ui| {
                            ui.vertical(|ui| {
                                ui.horizontal(|ui| {
                                    ui.label(RichText::new(&h.title).font(theme::bold(12.5)).color(theme::TEXT()));
                                    ui.label(RichText::new(&h.time).font(FontId::proportional(10.0)).color(theme::TEXT_FAINT()));
                                });
                                if !h.details.is_empty() {
                                    ui.add(egui::Label::new(RichText::new(&h.details).size(11.5).color(theme::TEXT_MUTED())).wrap());
                                }
                            });
                        });
                });
                if depth > 0 || i > 0 {
                    ui.add_space(4.0);
                }
            }
            if nodes.is_empty() {
                ui.label(RichText::new("No history recorded.").size(12.5).color(theme::TEXT_MUTED()));
            }
        });
    });
}

// =====================================================================
// Gel
// =====================================================================
pub fn gel_view(ui: &mut Ui, doc: &mut DnaDoc, actions: &mut Vec<Action>) {
    egui::Frame::NONE.fill(theme::BG_PANEL()).inner_margin(egui::Margin::symmetric(14, 8)).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(RichText::new("Agarose Gel Simulation").font(theme::bold(14.0)).color(theme::TEXT()));
            if let Some(g) = &doc.gel {
                ui.label(RichText::new(&g.title).size(11.5).color(theme::TEXT_MUTED()));
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if theme::primary_button(ui, tr("New Gel Simulation…")).clicked() {
                    actions.push(Action::OpenGelDialog);
                }
            });
        });
    });
    theme::hline(ui, theme::BORDER());
    let gel = match doc.gel.clone() {
        Some(g) => g,
        None => {
            ui.add_space(60.0);
            ui.vertical_centered(|ui| {
                ui.label(RichText::new("No gel has been simulated for this sequence yet.").size(14.0).color(theme::TEXT_MUTED()));
                ui.add_space(6.0);
                if theme::primary_button(ui, tr("Simulate Agarose Gel…")).clicked() {
                    actions.push(Action::OpenGelDialog);
                }
            });
            return;
        }
    };
    ui.horizontal_top(|ui| {
        // ---- gel drawing ----
        let n_lanes = gel.lanes.len().max(2);
        let lane_w = 74.0f32;
        let gel_w = (n_lanes as f32 * lane_w + 36.0).min(ui.available_width() * 0.62);
        let gel_h = (ui.available_height() - 20.0).max(260.0);
        let (rect, _resp) = ui.allocate_exact_size(Vec2::new(gel_w, gel_h), Sense::hover());
        let p = ui.painter_at(rect);
        let body = Rect::from_min_max(Pos2::new(rect.left(), rect.top() + 26.0), rect.right_bottom());
        p.rect_filled(body, 8.0, theme::fixed(0x0d, 0x11, 0x17));
        p.rect_stroke(body, 8.0, Stroke::new(1.0, theme::lit(0x2a, 0x33, 0x40)), egui::StrokeKind::Inside);
        let inner = body.shrink2(Vec2::new(16.0, 18.0));
        let x_lane = |i: usize| -> f32 { inner.left() + (i as f32 + 0.5) * inner.width() / n_lanes as f32 };
        // lane headers
        for (i, lane) in gel.lanes.iter().enumerate() {
            let x = x_lane(i);
            p.text(Pos2::new(x, rect.top() + 12.0), Align2::CENTER_CENTER, &lane.name, if lane.is_ladder { theme::bold(11.0) } else { FontId::proportional(11.0) }, theme::TEXT());
            p.line_segment([Pos2::new(x - 22.0, body.bottom() - 6.0), Pos2::new(x - 22.0, body.bottom() - 12.0)], Stroke::new(1.0, theme::lit(0x3a, 0x46, 0x56)));
            p.line_segment([Pos2::new(x + 22.0, body.bottom() - 6.0), Pos2::new(x + 22.0, body.bottom() - 12.0)], Stroke::new(1.0, theme::lit(0x3a, 0x46, 0x56)));
        }
        // migration: log scale between max 15000 and min 100 bp
        let log_max = 15000f32.log10();
        let log_min = 100f32.log10();
        let y_of = |size: usize| -> f32 {
            let ls = (size.max(1) as f32).log10().clamp(log_min, log_max);
            let frac = (ls - log_min) / (log_max - log_min); // 0 small (bottom) .. 1 large (top)
            inner.bottom() - frac * inner.height()
        };
        for (i, lane) in gel.lanes.iter().enumerate() {
            let x = x_lane(i);
            // lane background shade
            let lr = Rect::from_min_max(Pos2::new(x - 24.0, inner.top() - 4.0), Pos2::new(x + 24.0, inner.bottom() + 4.0));
            p.rect_filled(lr, 4.0, theme::fixed_a(255, 255, 255, 8));
            for b in &lane.bands {
                let y = y_of(b.size);
                let intensity = ((b.size as f32 + 150.0) / 3000.0).clamp(0.55, 1.0);
                let base_col = if lane.is_ladder { theme::lit(0xbf, 0xe6, 0xff) } else { lane.color };
                let col = theme::lit_a(
                    (base_col.r() as f32 * 0.4 + 160.0) as u8,
                    (base_col.g() as f32 * 0.4 + 160.0) as u8,
                    (base_col.b() as f32 * 0.4 + 160.0) as u8,
                    (intensity * 235.0) as u8,
                );
                let thick = (2.2 + intensity * 2.6).min(5.0);
                let w = 24.0;
                p.rect_filled(Rect::from_min_max(Pos2::new(x - w * 0.5, y - thick * 0.5), Pos2::new(x + w * 0.5, y + thick * 0.5)), 2.0, theme::lit_a(col.r(), col.g(), col.b(), 70));
                p.rect_filled(Rect::from_min_max(Pos2::new(x - w * 0.42, y - thick * 0.33), Pos2::new(x + w * 0.42, y + thick * 0.33)), 1.5, col);
                if lane.is_ladder {
                    p.text(Pos2::new(x + 27.0, y), Align2::LEFT_CENTER, format!("{}", b.size), FontId::proportional(9.0), theme::lit(0x9f, 0xb3, 0xc8));
                }
            }
        }
        // ---- fragment table ----
        ui.add_space(10.0);
        // The parent row is laid out left-to-right, so give the card list its own vertical ui.
        ui.vertical(|ui| {
            ui.set_width(ui.available_width());
            ScrollArea::vertical().id_salt("gel_table").auto_shrink([false, false]).show(ui, |ui| {
                for lane in &gel.lanes {
                    let _fr = egui::Frame::NONE
                        .fill(theme::BG_PANEL())
                        .stroke(Stroke::new(1.0, theme::BORDER()))
                        .corner_radius(7)
                        .inner_margin(egui::Margin::symmetric(10, 7))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width().max(120.0));
                            ui.horizontal(|ui| {
                                let (r, _) = ui.allocate_exact_size(Vec2::splat(10.0), Sense::hover());
                                ui.painter().circle_filled(r.center(), 4.5, lane.color);
                                ui.label(RichText::new(&lane.name).font(theme::bold(12.5)).color(theme::TEXT()));
                                ui.label(RichText::new(format!("{} band{}", lane.bands.len(), if lane.bands.len() == 1 { "" } else { "s" })).size(11.0).color(theme::TEXT_MUTED()));
                            });
                            ui.add_space(2.0);
                            let sizes: Vec<String> = lane.bands.iter().map(|b| format!("{} bp", genecraft::sequtil::fmt_int(b.size))).collect();
                            ui.add(egui::Label::new(RichText::new(sizes.join("  ·  ")).size(11.5).color(theme::TEXT_MUTED())).wrap());
                        });
                    let _ = _fr;
                    ui.add_space(6.0);
                }
            });
        });
    });
}

/// Ensure the view tab is valid for the current doc.
pub fn normalize_tab(doc: &mut DnaDoc) {
    if doc.view_tab == ViewTab::Gel && doc.gel.is_none() {
        // keep Gel tab visible as an empty prompt; nothing to do
    }
}
