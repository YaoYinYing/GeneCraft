//! Gibson Assembly / In-Fusion dialog: join a vector backbone and one or more inserts that
//! share short homology arms at their ends.

use super::cloning_dialogs::{build_sources, dialog_footer, SourceDoc};
use super::dialogs::{field_label, modal, status_box};
use super::theme;
use super::{Action, ProductData};
use eframe::egui::{self, Align, Align2, Color32, FontId, Layout, Pos2, Rect, Stroke, Ui, Vec2};
use genecraft::cloning;
use genecraft::homology::{self, HomologyEval, HomologyOptions};
use genecraft::i18n::t;
use genecraft::model::{self, DnaDoc, HistoryKind};

pub struct GibsonState {
    pub sources: Vec<SourceDoc>,
    pub vector_idx: usize,
    pub insert_idxs: Vec<usize>,
    pub min_overlap: String,
    pub max_overlap: String,
    pub product_name: String,
    pub product_name_edited: bool,
    pub eval: Option<HomologyEval>,
    pub dirty: bool,
}

impl GibsonState {
    pub fn new(open_docs: &[DnaDoc], active: usize) -> Self {
        let sources = build_sources(open_docs);
        // The backbone is usually a circular vector: when the active document is linear, look
        // for a circular open document to use as the vector instead.
        let mut vector_idx = if active < sources.len() { active } else { 0 };
        let active_is_linear_open = active < open_docs.len() && !open_docs[active].is_circular();
        if active_is_linear_open {
            if let Some(i) = open_docs.iter().position(|d| d.is_circular()) {
                vector_idx = i;
            }
        }
        // preselect a linear fragment (an insert candidate), preferring the active document
        let mut insert_idxs = Vec::new();
        let preferred = if active_is_linear_open && active != vector_idx {
            Some(active)
        } else {
            sources
                .iter()
                .enumerate()
                .find(|(i, s)| *i != vector_idx && s.is_open && !s.doc.is_circular())
                .or_else(|| sources.iter().enumerate().find(|(i, s)| *i != vector_idx && !s.doc.is_circular()))
                .map(|(i, _)| i)
        };
        if let Some(i) = preferred {
            insert_idxs.push(i);
        }
        GibsonState {
            sources,
            vector_idx,
            insert_idxs,
            min_overlap: homology::DEFAULT_MIN_OVERLAP.to_string(),
            max_overlap: homology::DEFAULT_MAX_OVERLAP.to_string(),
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
        let vector = &self.sources[self.vector_idx].doc;
        let inserts: Vec<&DnaDoc> = self.insert_idxs.iter().map(|&i| &self.sources[i].doc).collect();
        let parsed = (self.min_overlap.trim().parse::<usize>(), self.max_overlap.trim().parse::<usize>());
        let ev = match parsed {
            (Ok(min_ov), Ok(max_ov)) => homology::evaluate_homology(vector, &inserts, HomologyOptions { min_overlap: min_ov, max_overlap: max_ov }),
            _ => {
                let mut names = vec![vector.display_name()];
                for d in &inserts {
                    names.push(d.display_name());
                }
                HomologyEval {
                    ok: false,
                    options: HomologyOptions::default(),
                    fragment_names: names,
                    junctions: Vec::new(),
                    messages: vec!["Enter whole numbers for the homology arm limits (8–120 bp).".to_string()],
                    product: None,
                }
            }
        };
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

    /// The finished product, ready to become a new document, when the assembly is valid.
    pub fn product(&self) -> Option<ProductData> {
        let e = self.eval.as_ref()?;
        let p = e.product.as_ref()?;
        if !e.ok || self.sources.is_empty() {
            return None;
        }
        let name = if self.product_name.trim().is_empty() {
            format!("{}-assembled", self.sources[self.vector_idx].short)
        } else {
            self.product_name.trim().to_string()
        };
        let mut parents: Vec<String> = vec![self.sources[self.vector_idx].short.clone()];
        for &i in &self.insert_idxs {
            parents.push(self.sources[i].short.clone());
        }
        Some(ProductData {
            name,
            seq: p.seq.clone(),
            features: p.features.clone(),
            primers: p.primers.clone(),
            circular: true,
            description: p.details.clone(),
            history_title: t("Gibson Assembly").to_string(),
            history_details: p.details.clone(),
            history_kind: HistoryKind::InsertFragment,
            extra_parents: parents,
            view_tab: Some(model::ViewTab::Map),
        })
    }
}

const PALETTE: [(u8, u8, u8); 5] = [
    (0xa8, 0xdc, 0xb8),
    (0xf2, 0xd0, 0x9a),
    (0xd6, 0xc3, 0xf5),
    (0xf5, 0xb8, 0xc4),
    (0xa8, 0xd4, 0xf5),
];

pub fn gibson_dialog(ctx: &egui::Context, st: &mut GibsonState, actions: &mut Vec<Action>) -> bool {
    if st.dirty || st.eval.is_none() {
        st.refresh();
    }
    let mut closed = false;
    let mut assemble_now = false;
    let (_, xclosed) = modal(ctx, "gibson_dialog", t("Gibson Assembly: Insert Fragment"), 960.0, |ui| {
        ui.horizontal_top(|ui| {
            // left: assembly diagram
            ui.vertical(|ui| {
                ui.set_width(560.0);
                let ev = st.eval.clone();
                egui::Frame::NONE.fill(theme::BG_SOFT()).stroke(Stroke::new(1.0, theme::BORDER_SOFT())).corner_radius(8).inner_margin(egui::Margin::symmetric(10, 8)).show(ui, |ui| {
                    ui.set_width(540.0);
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new(t("Assembly")).font(theme::bold(11.0)).color(theme::TEXT_MUTED()));
                        let ready = ev.as_ref().map(|e| e.ok).unwrap_or(false);
                        let summary = if ready {
                            let len = ev.as_ref().and_then(|e| e.product.as_ref()).map(|p| p.seq.len()).unwrap_or(0);
                            format!("{}  ·  {} bp  ·  {}", st.product_name, len, t("circular product"))
                        } else {
                            t("not ready yet").to_string()
                        };
                        ui.label(egui::RichText::new(summary).size(11.5).color(theme::TEXT()));
                    });
                    let (rect, _) = ui.allocate_exact_size(Vec2::new(540.0, 190.0), egui::Sense::hover());
                    let p = ui.painter_at(rect);
                    let x0 = rect.left() + 14.0;
                    let x1 = rect.right() - 14.0;
                    if let Some(e) = &ev {
                        if let Some(prod) = &e.product {
                            // segments: opened backbone, then the trimmed inserts in order
                            let mut segs: Vec<(String, usize, Color32, bool)> = Vec::new();
                            segs.push((e.fragment_names[0].clone(), prod.backbone_len, theme::lit(0xb8, 0xc8, 0xdc), true));
                            for (k, &len) in prod.trimmed_inserts.iter().enumerate() {
                                let (r, g, b) = PALETTE[k % PALETTE.len()];
                                segs.push((e.fragment_names[k + 1].clone(), len, theme::lit(r, g, b), false));
                            }
                            let total: usize = segs.iter().map(|s| s.1).sum::<usize>().max(1);
                            let cy = rect.top() + 52.0;
                            let avail = x1 - x0 - 10.0;
                            let mut x = x0 + 5.0;
                            let mut bounds: Vec<f32> = Vec::new();
                            for (name, len, col, is_backbone) in &segs {
                                let w = (*len as f32 / total as f32 * avail).max(22.0);
                                let r = Rect::from_min_max(Pos2::new(x, cy - 18.0), Pos2::new((x + w).min(x1), cy + 18.0));
                                p.rect_filled(r, 4.0, *col);
                                p.rect_stroke(r, 4.0, Stroke::new(1.2, theme::lit(0x4b, 0x5a, 0x6b)), egui::StrokeKind::Inside);
                                let full = format!("{} ({} bp)", name, len);
                                let label = if r.width() > full.chars().count() as f32 * 6.2 + 8.0 {
                                    full
                                } else if r.width() > name.chars().count() as f32 * 6.2 + 8.0 {
                                    name.clone()
                                } else {
                                    format!("{} bp", len)
                                };
                                p.text(r.center(), Align2::CENTER_CENTER, label, theme::bold(10.0), theme::lit(0x1f, 0x29, 0x33));
                                if *is_backbone {
                                    // mark the two ends of the opened backbone
                                    p.text(Pos2::new(r.left(), cy - 30.0), Align2::LEFT_CENTER, "5'", theme::mono_bold(9.0), theme::TEXT_MUTED());
                                    p.text(Pos2::new(r.right(), cy - 30.0), Align2::RIGHT_CENTER, "3'", theme::mono_bold(9.0), theme::TEXT_MUTED());
                                }
                                x = (x + w).min(x1);
                                bounds.push(x);
                            }
                            // homology arm pills at every junction (last one closes the circle)
                            for (k, j) in prod.junctions.iter().enumerate() {
                                let bx = if k < bounds.len() - 1 { bounds[k] } else { x0 + 5.0 };
                                let txt = format!("{} bp", j.overlap);
                                let w = 12.0 + txt.len() as f32 * 6.2;
                                let prot = Rect::from_min_size(Pos2::new((bx - w / 2.0).max(x0).min(x1 - w), cy + 24.0), Vec2::new(w, 15.0));
                                p.rect_filled(prot, 3.0, theme::ACCENT_SOFT());
                                p.rect_stroke(prot, 3.0, Stroke::new(1.0, theme::ACCENT_DARK()), egui::StrokeKind::Inside);
                                p.text(prot.center(), Align2::CENTER_CENTER, txt, theme::bold(9.0), theme::ACCENT_DARK());
                            }
                            let opened = match prod.linearization {
                                homology::Linearization::Linear => t("linear vector").to_string(),
                                homology::Linearization::Circular { pos } => {
                                    genecraft::i18n::tf("opened between nt {} and {}", &[&pos.to_string(), &(pos + 1).to_string()])
                                }
                            };
                            p.text(Pos2::new(x0, cy + 58.0), Align2::LEFT_CENTER, format!("{}: {}", t("Vector"), opened), FontId::proportional(11.0), theme::TEXT_MUTED());
                            let mut jy = cy + 76.0;
                            for j in &prod.junctions {
                                let seq: String = j.sequence.chars().take(46).collect();
                                let more = if j.sequence.chars().count() > 46 { "…" } else { "" };
                                let txt = format!("{} → {}  ·  {} bp  ·  {}{}", j.left, j.right, j.overlap, seq, more);
                                p.text(Pos2::new(x0, jy), Align2::LEFT_CENTER, txt, theme::mono(10.0), theme::ACCENT_DARK());
                                jy += 15.0;
                            }
                        } else {
                            let mut y = rect.top() + 16.0;
                            p.text(Pos2::new(x0, y), Align2::LEFT_CENTER, t("Fragments in this assembly:"), FontId::proportional(11.5), theme::TEXT_MUTED());
                            y += 20.0;
                            for (k, name) in e.fragment_names.iter().enumerate() {
                                let role = if k == 0 { t("vector backbone") } else { t("insert") };
                                let txt = format!("{}  ·  {}  ·  {} bp", name, role, st.sources.get(if k == 0 { st.vector_idx } else { st.insert_idxs.get(k - 1).copied().unwrap_or(0) }).map(|s| s.doc.len()).unwrap_or(0));
                                p.text(Pos2::new(x0, y), Align2::LEFT_CENTER, txt, FontId::proportional(11.0), theme::TEXT());
                                y += 17.0;
                            }
                            if e.messages.is_empty() {
                                p.text(Pos2::new(x0, y + 4.0), Align2::LEFT_CENTER, t("Add fragments to see the assembly diagram."), FontId::proportional(11.5), theme::TEXT_FAINT());
                            } else {
                                p.text(Pos2::new(x0, y + 6.0), Align2::LEFT_CENTER, t("Fix the problems listed on the right to build the product."), FontId::proportional(11.5), theme::RED());
                            }
                        }
                    }
                });
                ui.add_space(8.0);
                egui::Frame::NONE.fill(theme::BG_SOFT()).stroke(Stroke::new(1.0, theme::BORDER_SOFT())).corner_radius(8).inner_margin(egui::Margin::symmetric(10, 8)).show(ui, |ui| {
                    ui.set_width(540.0);
                    ui.label(egui::RichText::new(t("How Gibson assembly works")).font(theme::bold(11.5)).color(theme::TEXT()));
                    ui.add_space(2.0);
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(t(
                                "Each fragment carries 15–40 bp of homology to its neighbour at both ends. The vector is opened where the first insert anneals to it; a 5' exonuclease chews back the ends, the matching single-stranded overhangs anneal, and a polymerase plus ligase seal the gaps. The result is a seamless circular product with no scar. In-Fusion and NEBuilder HiFi use the same homology-arm design.",
                            ))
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
                field_label(ui, t("Vector (backbone)"));
                let mut vidx = st.vector_idx;
                egui::ComboBox::from_id_salt("gibson_vector_combo")
                    .width(320.0)
                    .selected_text(egui::RichText::new(st.sources.get(vidx).map(|s| s.label.clone()).unwrap_or_default()).size(11.5))
                    .show_ui(ui, |ui| {
                        for (i, s) in st.sources.iter().enumerate() {
                            if ui.selectable_value(&mut vidx, i, egui::RichText::new(s.label.clone()).size(11.5)).changed() {
                                st.vector_idx = i;
                                st.insert_idxs.retain(|&x| x != i);
                                st.dirty = true;
                            }
                        }
                    });
                ui.add_space(6.0);
                field_label(ui, t("Inserts (in assembly order)"));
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
                    ui.label(egui::RichText::new(t("No inserts added yet.")).size(11.5).color(theme::TEXT_FAINT()));
                }
                if let Some(r) = remove {
                    st.insert_idxs.retain(|&x| x != r);
                    st.dirty = true;
                }
                let mut add_idx: Option<usize> = None;
                egui::ComboBox::from_id_salt("gibson_add_insert_combo")
                    .width(320.0)
                    .selected_text(egui::RichText::new(t("+ Add insert…")).size(11.5))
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
                ui.add_space(8.0);
                field_label(ui, t("Homology arms (bp)"));
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new(t("Min")).size(11.5).color(theme::TEXT_MUTED()));
                    if theme::text_edit(ui, &mut st.min_overlap, "15", 52.0).changed() {
                        st.dirty = true;
                    }
                    ui.add_space(6.0);
                    ui.label(egui::RichText::new(t("Max")).size(11.5).color(theme::TEXT_MUTED()));
                    if theme::text_edit(ui, &mut st.max_overlap, "40", 52.0).changed() {
                        st.dirty = true;
                    }
                });
                ui.add_space(8.0);
                if let Some(e) = &ev {
                    if e.ok && e.product.is_some() {
                        let prod = e.product.as_ref().unwrap();
                        let arms: Vec<String> = prod.junctions.iter().map(|j| format!("{} bp", j.overlap)).collect();
                        let lines = vec![
                            genecraft::i18n::tf("Product: {} ({} bp, circular)", &[&st.product_name, &prod.seq.len().to_string()]),
                            format!("{}: {}", t("Homology arms"), arms.join(" · ")),
                        ];
                        status_box(ui, true, t("Ready to Assemble"), &lines);
                    } else {
                        let lines: Vec<String> = if e.messages.is_empty() { vec![t("No inserts added yet.").to_string()] } else { e.messages.clone() };
                        status_box(ui, false, t("Cannot Assemble Yet"), &lines);
                    }
                }
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    field_label(ui, t("Create product"));
                    if theme::text_edit(ui, &mut st.product_name, t("product name"), 210.0).changed() {
                        st.product_name_edited = true;
                    }
                });
            });
        });
        dialog_footer(ui, &mut closed, t("Assemble"), st.eval.as_ref().map(|e| e.ok && e.product.is_some()).unwrap_or(false), &mut assemble_now, |_ui| {});
    });
    if xclosed {
        closed = true;
    }
    if assemble_now && !closed {
        if let Some(data) = st.product() {
            actions.push(Action::CreateProduct(data));
            closed = true;
        }
    }
    !closed
}

#[cfg(test)]
mod tests {
    use super::*;
    use genecraft::model::Topology;

    fn dna(len: usize, seed: u64) -> Vec<u8> {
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
    fn state_evaluates_and_names_the_product() {
        let backbone = dna(500, 91);
        let gene = dna(120, 92);
        let cut = 200usize;
        let mut ins = Vec::new();
        ins.extend_from_slice(&backbone[cut - 20..cut]);
        ins.extend_from_slice(&gene);
        ins.extend_from_slice(&backbone[cut..cut + 20]);
        let mut vector = DnaDoc::new(1, "pBackbone", backbone);
        vector.topology = Topology::Circular;
        let insert = DnaDoc::new(2, "gfp insert", ins);
        let mut st = GibsonState::new(&[vector, insert], 0);
        assert_eq!(st.insert_idxs, vec![1]);
        st.refresh();
        let ev = st.eval.as_ref().unwrap();
        assert!(ev.ok, "messages: {:?}", ev.messages);
        let p = ev.product.as_ref().unwrap();
        assert_eq!(p.seq.len(), 620);
        assert_eq!(st.product_name, "pBackbone-gfp");
        assert_eq!(st.min_overlap, "15");
        assert_eq!(st.max_overlap, "40");
    }

    #[test]
    fn bad_overlap_limits_give_a_message_instead_of_a_panic() {
        let backbone = dna(300, 93);
        let mut vector = DnaDoc::new(1, "pVec", backbone);
        vector.topology = Topology::Circular;
        let mut st = GibsonState::new(&[vector], 0);
        st.insert_idxs.clear();
        st.min_overlap = "abc".to_string();
        st.refresh();
        let ev = st.eval.as_ref().unwrap();
        assert!(!ev.ok && ev.product.is_none());
        assert!(ev.messages[0].contains("whole numbers"), "{:?}", ev.messages);
        // out-of-range limits are reported by the engine
        st.min_overlap = "4".to_string();
        st.max_overlap = "40".to_string();
        st.refresh();
        let ev = st.eval.as_ref().unwrap();
        assert!(!ev.ok && ev.messages[0].contains("at least 8"));
        // the suggested name falls back to "-assembled" with no inserts
        assert_eq!(st.product_name, "pVec-assembled");
    }
}
