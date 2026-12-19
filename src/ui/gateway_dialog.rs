//! Gateway Cloning dialog: BP (donor vector + attB fragment → entry clone) and
//! LR (entry clone + destination vector → expression clone) site-specific recombination.

use super::cloning_dialogs::{build_sources, dialog_footer, SourceDoc};
use super::dialogs::{field_label, modal, status_box};
use super::theme;
use super::{Action, ProductData};
use eframe::egui::{self, Align2, FontId, Pos2, Rect, Stroke, Vec2};
use genecraft::cloning;
use genecraft::gateway::{self, GatewayEval, Reaction, SiteHit, SiteKind};
use genecraft::i18n::{t, tf};
use genecraft::model::{self, DnaDoc, HistoryKind};

pub struct GatewayState {
    pub sources: Vec<SourceDoc>,
    pub hits: Vec<Vec<SiteHit>>,
    pub tags: Vec<String>,
    pub reaction: Reaction,
    pub vector_idx: usize,
    pub insert_idx: usize,
    pub product_name: String,
    pub product_name_edited: bool,
    pub eval: Option<GatewayEval>,
    pub dirty: bool,
}

fn tag_for(hits: &[SiteHit]) -> String {
    hits.iter().map(|h| h.name()).collect::<Vec<_>>().join(", ")
}

impl GatewayState {
    pub fn new(open_docs: &[DnaDoc], active: usize) -> Self {
        let sources = build_sources(open_docs);
        let mut hits: Vec<Vec<SiteHit>> = Vec::with_capacity(sources.len());
        let mut tags: Vec<String> = Vec::with_capacity(sources.len());
        for s in &sources {
            let h = gateway::find_sites(&s.doc.seq, s.doc.is_circular());
            tags.push(tag_for(&h));
            hits.push(h);
        }
        // An entry clone (attL sites) in the active tab suggests the LR step.
        let active_has_l = active < hits.len() && hits[active].iter().any(|h| h.kind == SiteKind::L);
        let reaction = if active_has_l { Reaction::Lr } else { Reaction::Bp };
        let mut st = GatewayState {
            sources,
            hits,
            tags,
            reaction,
            vector_idx: 0,
            insert_idx: 0,
            product_name: String::new(),
            product_name_edited: false,
            eval: None,
            dirty: true,
        };
        st.auto_pick(Some(active));
        st
    }

    fn has_kind(&self, i: usize, k: SiteKind) -> bool {
        self.hits.get(i).map(|h| h.iter().any(|x| x.kind == k)).unwrap_or(false)
    }

    /// Choose a vector and an insert for the current reaction, preferring `prefer`, then open
    /// documents, then bundled samples.
    pub fn auto_pick(&mut self, prefer: Option<usize>) {
        let n = self.sources.len();
        if n == 0 {
            self.vector_idx = 0;
            self.insert_idx = 0;
            return;
        }
        let vk = self.reaction.vector_kind();
        let ik = self.reaction.insert_kind();
        let mut order: Vec<usize> = Vec::new();
        if let Some(p) = prefer {
            if p < n {
                order.push(p);
            }
        }
        for i in 0..n {
            if self.sources[i].is_open && !order.contains(&i) {
                order.push(i);
            }
        }
        for i in 0..n {
            if !order.contains(&i) {
                order.push(i);
            }
        }
        let pick_vector = order
            .iter()
            .copied()
            .find(|&i| self.has_kind(i, vk) && self.sources[i].doc.is_circular())
            .or_else(|| order.iter().copied().find(|&i| self.sources[i].doc.is_circular()))
            .unwrap_or(0);
        self.vector_idx = pick_vector;
        let pick_insert = order
            .iter()
            .copied()
            .find(|&i| i != pick_vector && self.has_kind(i, ik))
            .or_else(|| (0..n).find(|&i| i != pick_vector))
            .unwrap_or(pick_vector);
        self.insert_idx = pick_insert;
    }

    /// Keep vector and insert on different documents.
    fn ensure_distinct(&mut self) {
        let n = self.sources.len();
        if n < 2 || self.insert_idx != self.vector_idx {
            return;
        }
        let ik = self.reaction.insert_kind();
        let alt = (0..n).find(|&i| i != self.vector_idx && self.has_kind(i, ik)).or_else(|| (0..n).find(|&i| i != self.vector_idx));
        if let Some(i) = alt {
            self.insert_idx = i;
        }
    }

    pub fn combo_label(&self, i: usize) -> String {
        match self.sources.get(i) {
            None => String::new(),
            Some(s) => {
                if self.tags.get(i).map(|t| t.is_empty()).unwrap_or(true) {
                    s.label.clone()
                } else {
                    format!("{}  ·  {}", s.label, self.tags[i])
                }
            }
        }
    }

    fn default_name(&self) -> String {
        let v = &self.sources[self.vector_idx].short;
        let i = &self.sources[self.insert_idx].short;
        match self.reaction {
            Reaction::Bp => cloning::suggest_product_name(v, i),
            Reaction::Lr => {
                let base = i.rsplit('-').next().unwrap_or(i).trim();
                let base = if base.is_empty() { i.as_str() } else { base };
                cloning::suggest_product_name(v, base)
            }
        }
    }

    pub fn refresh(&mut self) {
        if self.sources.is_empty() {
            self.eval = None;
            self.dirty = false;
            return;
        }
        if self.vector_idx >= self.sources.len() {
            self.vector_idx = 0;
        }
        if self.insert_idx >= self.sources.len() {
            self.insert_idx = 0;
        }
        let ev = gateway::evaluate(self.reaction, &self.sources[self.vector_idx].doc, &self.sources[self.insert_idx].doc);
        if !self.product_name_edited {
            self.product_name = self.default_name();
        }
        self.eval = Some(ev);
        self.dirty = false;
    }

    /// The finished clone, ready to become a new document, when the reaction is valid.
    pub fn product(&self) -> Option<ProductData> {
        let e = self.eval.as_ref()?;
        let p = e.product.as_ref()?;
        if !e.ok || self.sources.is_empty() {
            return None;
        }
        let name = if self.product_name.trim().is_empty() { self.default_name() } else { self.product_name.trim().to_string() };
        let parents = vec![self.sources[self.vector_idx].short.clone(), self.sources[self.insert_idx].short.clone()];
        let title = match self.reaction {
            Reaction::Bp => t("Gateway BP Reaction"),
            Reaction::Lr => t("Gateway LR Reaction"),
        };
        Some(ProductData {
            name,
            seq: p.seq.clone(),
            features: p.features.clone(),
            primers: Vec::new(),
            circular: p.circular,
            description: p.details.clone(),
            history_title: title.to_string(),
            history_details: p.details.clone(),
            history_kind: HistoryKind::InsertFragment,
            extra_parents: parents,
            view_tab: Some(model::ViewTab::Map),
        })
    }
}

fn draw_diagram(p: &egui::Painter, rect: Rect, st: &GatewayState, ev: Option<&GatewayEval>) {
    let x0 = rect.left() + 14.0;
    let x1 = rect.right() - 14.0;
    if let Some(e) = ev {
        if let Some(prod) = &e.product {
            let total = prod.seq.len().max(1);
            let cy = rect.top() + 52.0;
            let avail = x1 - x0 - 10.0;
            let mut x = x0 + 5.0;
            let mut bounds: Vec<f32> = Vec::new();
            let vname = st.sources.get(st.vector_idx).map(|s| s.short.clone()).unwrap_or_default();
            let iname = st.sources.get(st.insert_idx).map(|s| s.short.clone()).unwrap_or_default();
            for (src, len) in &prod.layout {
                let w = (*len as f32 / total as f32 * avail).max(20.0);
                let r = Rect::from_min_max(Pos2::new(x, cy - 18.0), Pos2::new((x + w).min(x1), cy + 18.0));
                let col = if *src == 0 { theme::lit(0xb8, 0xc8, 0xdc) } else { theme::lit(0xa8, 0xdc, 0xb8) };
                p.rect_filled(r, 4.0, col);
                p.rect_stroke(r, 4.0, Stroke::new(1.2, theme::lit(0x4b, 0x5a, 0x6b)), egui::StrokeKind::Inside);
                let name = if *src == 0 { vname.clone() } else { iname.clone() };
                let fits = |t: &str| r.width() > t.chars().count() as f32 * 6.2 + 6.0;
                let full = format!("{} ({} bp)", name, len);
                let bp_txt = format!("{} bp", len);
                let label = if fits(&full) {
                    full
                } else if fits(&name) {
                    name.clone()
                } else if fits(&bp_txt) {
                    bp_txt
                } else if fits(&len.to_string()) {
                    len.to_string()
                } else {
                    String::new()
                };
                p.text(r.center(), Align2::CENTER_CENTER, label, theme::bold(10.0), theme::lit(0x1f, 0x29, 0x33));
                x = (x + w).min(x1);
                bounds.push(x);
            }
            // site pills where the molecule switches between vector and insert
            let mut si = 0usize;
            for (k, w) in prod.layout.windows(2).enumerate() {
                if let Some(site) = prod.sites.get(si) {
                    let bx = bounds[k];
                    let txt = site.name();
                    let pw = 12.0 + txt.len() as f32 * 6.2;
                    let prot = Rect::from_min_size(Pos2::new((bx - pw / 2.0).max(x0).min(x1 - pw), cy + 23.0), Vec2::new(pw, 15.0));
                    p.rect_filled(prot, 3.0, theme::ACCENT_SOFT());
                    p.rect_stroke(prot, 3.0, Stroke::new(1.0, theme::ACCENT_DARK()), egui::StrokeKind::Inside);
                    p.text(prot.center(), Align2::CENTER_CENTER, txt, theme::bold(9.0), theme::ACCENT_DARK());
                }
                if w[0].0 != w[1].0 {
                    si += 1;
                }
            }
            let mut ty = cy + 58.0;
            let evs: Vec<String> = e.events.iter().map(|v| format!("{} × {} → {}", v.left, v.right, v.result)).collect();
            p.text(Pos2::new(x0, ty), Align2::LEFT_CENTER, evs.join("   ·   "), theme::mono(10.0), theme::ACCENT_DARK());
            ty += 17.0;
            for (len, circ) in &prod.byproducts {
                let txt = tf("Byproduct: {} bp, {}", &[&len.to_string(), if *circ { t("circular") } else { t("linear") }]);
                p.text(Pos2::new(x0, ty), Align2::LEFT_CENTER, txt, FontId::proportional(11.0), theme::TEXT_MUTED());
                ty += 15.0;
            }
            return;
        }
    }
    // not ready: list the chosen fragments
    let mut y = rect.top() + 18.0;
    p.text(Pos2::new(x0, y), Align2::LEFT_CENTER, t("Fragments in this reaction:"), FontId::proportional(11.5), theme::TEXT_MUTED());
    y += 20.0;
    if let (Some(v), Some(i)) = (st.sources.get(st.vector_idx), st.sources.get(st.insert_idx)) {
        let vrole = match st.reaction {
            Reaction::Bp => t("donor vector"),
            Reaction::Lr => t("destination vector"),
        };
        let irole = match st.reaction {
            Reaction::Bp => t("attB fragment"),
            Reaction::Lr => t("entry clone"),
        };
        let l1 = format!("{}  ·  {}  ·  {} bp", v.short, vrole, v.doc.len());
        let l2 = format!("{}  ·  {}  ·  {} bp", i.short, irole, i.doc.len());
        p.text(Pos2::new(x0, y), Align2::LEFT_CENTER, l1, FontId::proportional(11.0), theme::TEXT());
        y += 17.0;
        p.text(Pos2::new(x0, y), Align2::LEFT_CENTER, l2, FontId::proportional(11.0), theme::TEXT());
        y += 20.0;
    }
    let hint = if ev.map(|e| e.messages.is_empty()).unwrap_or(true) {
        t("Choose a vector and an insert to see the recombination diagram.")
    } else {
        t("Fix the problems listed on the right to build the product.")
    };
    p.text(Pos2::new(x0, y + 4.0), Align2::LEFT_CENTER, hint, FontId::proportional(11.5), theme::TEXT_FAINT());
}

pub fn gateway_dialog(ctx: &egui::Context, st: &mut GatewayState, actions: &mut Vec<Action>) -> bool {
    if st.dirty || st.eval.is_none() {
        st.refresh();
    }
    let mut closed = false;
    let mut go_now = false;
    let (_, xclosed) = modal(ctx, "gateway_dialog", t("Gateway Cloning"), 960.0, |ui| {
        ui.horizontal_top(|ui| {
            // left: reaction diagram
            ui.vertical(|ui| {
                ui.set_width(560.0);
                let ev = st.eval.clone();
                egui::Frame::NONE
                    .fill(theme::BG_SOFT())
                    .stroke(Stroke::new(1.0, theme::BORDER_SOFT()))
                    .corner_radius(8)
                    .inner_margin(egui::Margin::symmetric(10, 8))
                    .show(ui, |ui| {
                        ui.set_width(540.0);
                        ui.horizontal(|ui| {
                            ui.label(egui::RichText::new(t("Reaction")).font(theme::bold(11.0)).color(theme::TEXT_MUTED()));
                            let ready = ev.as_ref().map(|e| e.ok).unwrap_or(false);
                            let summary = if ready {
                                let len = ev.as_ref().and_then(|e| e.product.as_ref()).map(|p| p.seq.len()).unwrap_or(0);
                                let kind = match st.reaction {
                                    Reaction::Bp => t("entry clone"),
                                    Reaction::Lr => t("expression clone"),
                                };
                                format!("{}  ·  {} bp  ·  {}", st.product_name, len, kind)
                            } else {
                                t("not ready yet").to_string()
                            };
                            ui.label(egui::RichText::new(summary).size(11.5).color(theme::TEXT()));
                        });
                        // reaction selector
                        ui.horizontal(|ui| {
                            for r in Reaction::ALL {
                                let label = match r {
                                    Reaction::Bp => format!("{}  ·  attB × attP → attL + attR", t("BP Reaction")),
                                    Reaction::Lr => format!("{}  ·  attL × attR → attB + attP", t("LR Reaction")),
                                };
                                let selected = st.reaction == r;
                                let text = egui::RichText::new(label).size(11.5).color(if selected { theme::ACCENT_DARK() } else { theme::TEXT_MUTED() });
                                let btn = egui::Button::new(text)
                                    .fill(if selected { theme::ACCENT_SOFT() } else { theme::BG_PANEL() })
                                    .stroke(Stroke::new(1.0, if selected { theme::ACCENT() } else { theme::BORDER_SOFT() }))
                                    .corner_radius(6);
                                if ui.add(btn).clicked() && !selected {
                                    st.reaction = r;
                                    st.auto_pick(None);
                                    st.dirty = true;
                                }
                            }
                        });
                        let (rect, _) = ui.allocate_exact_size(Vec2::new(540.0, 176.0), egui::Sense::hover());
                        let p = ui.painter_at(rect);
                        draw_diagram(&p, rect, st, ev.as_ref());
                    });
                ui.add_space(8.0);
                egui::Frame::NONE
                    .fill(theme::BG_SOFT())
                    .stroke(Stroke::new(1.0, theme::BORDER_SOFT()))
                    .corner_radius(8)
                    .inner_margin(egui::Margin::symmetric(10, 8))
                    .show(ui, |ui| {
                        ui.set_width(540.0);
                        ui.label(egui::RichText::new(t("How Gateway cloning works")).font(theme::bold(11.5)).color(theme::TEXT()));
                        ui.add_space(2.0);
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(t(
                                    "BP Clonase recombines the attB sites of the insert with the attP sites of a donor vector (attB × attP → attL + attR). The insert replaces the ccdB cassette and becomes an entry clone flanked by attL sites. LR Clonase then recombines the attL sites of the entry clone with the attR sites of a destination vector (attL × attR → attB + attP) to build the expression clone. A site only recombines with the partner of the same number: attB1 with attP1, attL2 with attR2, and so on.",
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
                let vlabel = match st.reaction {
                    Reaction::Bp => t("Donor Vector"),
                    Reaction::Lr => t("Destination Vector"),
                };
                field_label(ui, vlabel);
                let mut vidx = st.vector_idx;
                egui::ComboBox::from_id_salt("gateway_vector_combo")
                    .width(320.0)
                    .selected_text(egui::RichText::new(st.combo_label(vidx)).size(11.5))
                    .show_ui(ui, |ui| {
                        egui::ScrollArea::vertical().max_height(280.0).show(ui, |ui| {
                            for i in 0..st.sources.len() {
                                if ui.selectable_value(&mut vidx, i, egui::RichText::new(st.combo_label(i)).size(11.5)).changed() {
                                    st.vector_idx = i;
                                    st.ensure_distinct();
                                    st.dirty = true;
                                }
                            }
                        });
                    });
                ui.add_space(6.0);
                let ilabel = match st.reaction {
                    Reaction::Bp => t("Insert (attB fragment)"),
                    Reaction::Lr => t("Insert (entry clone)"),
                };
                field_label(ui, ilabel);
                let mut iidx = st.insert_idx;
                egui::ComboBox::from_id_salt("gateway_insert_combo")
                    .width(320.0)
                    .selected_text(egui::RichText::new(st.combo_label(iidx)).size(11.5))
                    .show_ui(ui, |ui| {
                        egui::ScrollArea::vertical().max_height(280.0).show(ui, |ui| {
                            for i in 0..st.sources.len() {
                                if i == st.vector_idx {
                                    continue;
                                }
                                if ui.selectable_value(&mut iidx, i, egui::RichText::new(st.combo_label(i)).size(11.5)).changed() {
                                    st.insert_idx = i;
                                    st.dirty = true;
                                }
                            }
                        });
                    });
                ui.add_space(8.0);
                if let Some(e) = &ev {
                    if e.ok && e.product.is_some() {
                        let prod = e.product.as_ref().unwrap();
                        let circ = if prod.circular { t("circular") } else { t("linear") };
                        let mut lines = vec![tf("Product: {} ({} bp, {})", &[&st.product_name, &prod.seq.len().to_string(), circ])];
                        let names: Vec<String> = prod.sites.iter().map(|h| h.name()).collect();
                        lines.push(format!("{}: {}", t("Sites"), names.join(" · ")));
                        for (len, c) in &prod.byproducts {
                            lines.push(tf("Byproduct: {} bp, {}", &[&len.to_string(), if *c { t("circular") } else { t("linear") }]));
                        }
                        status_box(ui, true, t("Ready to Recombine"), &lines);
                    } else {
                        let lines: Vec<String> = if e.messages.is_empty() { vec![t("Choose a vector and an insert.").to_string()] } else { e.messages.clone() };
                        status_box(ui, false, t("Cannot Recombine Yet"), &lines);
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
        dialog_footer(ui, &mut closed, t("Recombine"), st.eval.as_ref().map(|e| e.ok && e.product.is_some()).unwrap_or(false), &mut go_now, |_ui| {});
    });
    if xclosed {
        closed = true;
    }
    if go_now && !closed {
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
    use genecraft::model::{Feature, Topology};
    use genecraft::sequtil;

    const ATTB1: &str = "ACAAGTTTGTACAAAAAAGCAGGCT";
    const ATTB2: &str = "ACCACTTTGTACAAGAAAGCTGGGT";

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

    fn p_template(number: u8, canonical_mid: &str) -> &'static str {
        gateway::SITE_TEMPLATES
            .iter()
            .find(|t| t.kind == SiteKind::P && t.number == number && t.seq.len() == 232 && t.seq.contains(canonical_mid))
            .map(|t| t.seq)
            .expect("attP template")
    }

    fn donor_and_insert() -> (DnaDoc, DnaDoc) {
        let mut dseq = Vec::new();
        dseq.extend_from_slice(&dna(500, 71));
        dseq.extend_from_slice(p_template(1, "TTTGTACAAAAAAGCTGAACGAG").as_bytes());
        dseq.extend_from_slice(&dna(400, 72));
        dseq.extend_from_slice(&sequtil::revcomp(p_template(2, "TTTGTACAAGAAAGCTGAACGAG").as_bytes()));
        let mut donor = DnaDoc::new(1, "pDonor", dseq);
        donor.topology = Topology::Circular;
        let mut iseq = Vec::new();
        iseq.extend_from_slice(ATTB1.as_bytes());
        iseq.extend_from_slice(&dna(120, 73));
        iseq.extend_from_slice(&sequtil::revcomp(ATTB2.as_bytes()));
        let mut insert = DnaDoc::new(2, "gfp attB PCR", iseq);
        insert.topology = Topology::Linear;
        insert.features.push(Feature::new(1, "GFP", "CDS", 25, 145, 1, "#00c853"));
        (donor, insert)
    }

    #[test]
    fn state_picks_fragments_and_builds_the_entry_clone() {
        let (donor, insert) = donor_and_insert();
        let mut st = GatewayState::new(&[donor, insert], 1);
        assert_eq!(st.reaction, Reaction::Bp);
        assert_eq!(st.vector_idx, 0);
        assert_eq!(st.insert_idx, 1);
        st.refresh();
        let ev = st.eval.as_ref().unwrap();
        assert!(ev.ok, "{:?}", ev.messages);
        assert_eq!(st.product_name, "pDonor-gfp");
        assert_eq!(st.tags[0], "attP1, attP2");
        assert!(st.tags[1].contains("attB1") && st.tags[1].contains("attB2"));
        let data = st.product().unwrap();
        assert!(data.circular);
        assert_eq!(data.history_title, "Gateway BP Reaction");
        assert!(data.features.iter().any(|f| f.name == "attL1"));
        assert!(data.features.iter().any(|f| f.name == "attL2"));
        assert!(data.features.iter().any(|f| f.name == "GFP"));
        // the diagram layout alternates vector / insert / vector
        let p = ev.product.as_ref().unwrap();
        assert_eq!(p.layout.iter().map(|b| b.0).collect::<Vec<_>>(), vec![0, 1, 0]);
        // switching to LR with the same documents is rejected with a helpful message
        st.reaction = Reaction::Lr;
        st.refresh();
        let ev = st.eval.as_ref().unwrap();
        assert!(!ev.ok && ev.product.is_none());
        assert!(ev.messages.iter().any(|m| m.contains("no attR sites")), "{:?}", ev.messages);
    }

    #[test]
    fn entry_clone_as_active_document_starts_the_lr_reaction() {
        let (donor, insert) = donor_and_insert();
        let mut st = GatewayState::new(&[donor.clone(), insert.clone()], 1);
        st.refresh();
        let entry = st.product().unwrap();
        let mut entry_doc = DnaDoc::new(3, "pDonor-gfp", entry.seq.clone());
        entry_doc.topology = Topology::Circular;
        entry_doc.features = entry.features.clone();
        let mut dseq = Vec::new();
        dseq.extend_from_slice(&dna(300, 81));
        let r1 = gateway::SITE_TEMPLATES.iter().find(|t| t.kind == SiteKind::R && t.number == 1 && t.seq.len() == 125).unwrap().seq;
        let r2 = gateway::SITE_TEMPLATES.iter().find(|t| t.kind == SiteKind::R && t.number == 2).unwrap().seq;
        dseq.extend_from_slice(r1.as_bytes());
        dseq.extend_from_slice(&dna(350, 82));
        dseq.extend_from_slice(&sequtil::revcomp(r2.as_bytes()));
        let mut dest = DnaDoc::new(4, "pDest", dseq);
        dest.topology = Topology::Circular;
        // entry clone (active) + destination vector: LR is preselected
        let mut st2 = GatewayState::new(&[entry_doc, dest], 0);
        assert_eq!(st2.reaction, Reaction::Lr);
        assert_eq!(st2.vector_idx, 1);
        assert_eq!(st2.insert_idx, 0);
        st2.refresh();
        let ev = st2.eval.as_ref().unwrap();
        assert!(ev.ok, "{:?}", ev.messages);
        let data = st2.product().unwrap();
        assert_eq!(data.history_title, "Gateway LR Reaction");
        assert_eq!(st2.product_name, "pDest-gfp");
        assert!(data.features.iter().any(|f| f.name == "attB1"));
        assert!(data.features.iter().any(|f| f.name == "GFP"));
    }
}
