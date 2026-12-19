//! CRISPR Guide Design dialog: finds 20-nt protospacer + PAM sites on both strands of the
//! active document, ranks them by a local heuristic score and adds a chosen guide as a feature.

use super::dialogs::{field_label, modal};
use super::theme;
use super::{Action, CrisprGuideData};
use eframe::egui::{self, Align, Color32, Layout, Rect, RichText, ScrollArea, Sense, Stroke, Ui, Vec2};
use genecraft::crispr::{self, Guide, PAMS};
use genecraft::i18n::{t, tf};
use genecraft::model::DnaDoc;

pub struct CrisprState {
    pub pam_idx: usize,
    /// Guides in display order (sorted by score or by position).
    pub guides: Vec<Guide>,
    pub selected: Option<usize>,
    /// Sort the table by score (true) or by position (false).
    pub by_score: bool,
    /// (doc id, sequence length, PAM index, sequence checksum) the guides were computed for.
    key: Option<(u64, usize, usize, u64)>,
}

fn seq_checksum(seq: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for &b in seq {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

fn score_color(score: f64) -> Color32 {
    if score >= 80.0 {
        theme::GREEN()
    } else if score >= 60.0 {
        theme::AMBER()
    } else {
        theme::RED()
    }
}

fn choice_button(ui: &mut Ui, label: &str, selected: bool) -> bool {
    let text = RichText::new(label).size(11.5).color(if selected { theme::ACCENT_DARK() } else { theme::TEXT_MUTED() });
    let btn = egui::Button::new(text)
        .fill(if selected { theme::ACCENT_SOFT() } else { theme::BG_PANEL() })
        .stroke(Stroke::new(1.0_f32, if selected { theme::ACCENT() } else { theme::BORDER_SOFT() }))
        .corner_radius(6);
    ui.add(btn).clicked()
}

impl Default for CrisprState {
    fn default() -> Self {
        Self::new()
    }
}

impl CrisprState {
    pub fn new() -> Self {
        CrisprState { pam_idx: 0, guides: Vec::new(), selected: None, by_score: true, key: None }
    }

    /// Recompute the guides when the document, its sequence or the PAM choice changed.
    pub fn refresh(&mut self, doc: &DnaDoc) {
        let key = (doc.doc_id, doc.seq.len(), self.pam_idx, seq_checksum(&doc.seq));
        if self.key == Some(key) {
            return;
        }
        self.key = Some(key);
        let mut g = crispr::find_guides(&doc.seq, doc.is_circular(), PAMS[self.pam_idx].pattern);
        self.sort(&mut g);
        self.guides = g;
        self.selected = if self.guides.is_empty() { None } else { Some(0) };
    }

    fn sort(&self, g: &mut [Guide]) {
        if self.by_score {
            g.sort_by(|a, b| {
                b.score
                    .partial_cmp(&a.score)
                    .unwrap_or(std::cmp::Ordering::Equal)
                    .then_with(|| a.start.cmp(&b.start))
                    .then_with(|| b.strand.cmp(&a.strand))
            });
        } else {
            g.sort_by(|a, b| a.start.cmp(&b.start).then_with(|| b.strand.cmp(&a.strand)));
        }
    }

    pub fn set_pam(&mut self, idx: usize) {
        if idx != self.pam_idx && idx < PAMS.len() {
            self.pam_idx = idx;
            self.key = None;
        }
    }

    pub fn set_sort(&mut self, by_score: bool) {
        if self.by_score != by_score {
            self.by_score = by_score;
            let mut g = std::mem::take(&mut self.guides);
            self.sort(&mut g);
            self.guides = g;
            self.selected = if self.guides.is_empty() { None } else { Some(0) };
        }
    }

    pub fn selected_guide(&self) -> Option<&Guide> {
        self.selected.and_then(|i| self.guides.get(i))
    }

    /// The feature to add for `guide` (name left to the action layer).
    pub fn guide_feature_data(&self, guide: &Guide) -> CrisprGuideData {
        CrisprGuideData {
            name: String::new(),
            start: guide.start,
            end: guide.end,
            strand: guide.strand,
            target: guide.target.clone(),
            pam: guide.pam.clone(),
            gc: guide.gc,
            score: guide.score,
            off_targets: guide.off_targets,
        }
    }
}

pub fn crispr_dialog(ctx: &egui::Context, st: &mut CrisprState, doc: &DnaDoc, actions: &mut Vec<Action>) -> bool {
    st.refresh(doc);
    let mut closed = false;
    let (_, xclosed) = modal(ctx, "crispr_dialog", t("CRISPR Guide Design"), 920.0, |ui| {
        // ---- options row ----
        ui.horizontal(|ui| {
            field_label(ui, t("PAM"));
            let mut idx = st.pam_idx;
            egui::ComboBox::from_id_salt("crispr_pam_combo")
                .width(170.0)
                .selected_text(RichText::new(PAMS[st.pam_idx].label).size(12.0))
                .show_ui(ui, |ui| {
                    for (i, p) in PAMS.iter().enumerate() {
                        ui.selectable_value(&mut idx, i, RichText::new(p.label).size(12.0));
                    }
                });
            st.set_pam(idx);
            ui.add_space(10.0);
            ui.label(RichText::new(tf("Guide length: {} nt", &[&crispr::GUIDE_LEN.to_string()])).size(12.0).color(theme::TEXT_MUTED()));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let pos_sel = !st.by_score;
                if choice_button(ui, t("By position"), pos_sel) {
                    st.set_sort(false);
                }
                ui.add_space(4.0);
                if choice_button(ui, t("Best score"), !pos_sel) {
                    st.set_sort(true);
                }
                ui.add_space(4.0);
                ui.label(RichText::new(t("Sort")).size(11.5).color(theme::TEXT_MUTED()));
            });
        });
        ui.add_space(4.0);
        let ng = st.guides.len();
        if ng == 0 {
            ui.label(RichText::new(t("No guides found for this PAM.")).size(12.5).color(theme::TEXT()));
        } else {
            ui.label(RichText::new(tf("{} guides found on both strands of {}", &[&ng.to_string(), &doc.display_name()])).size(12.5).color(theme::TEXT()));
        }
        ui.add_space(4.0);

        // ---- guides table ----
        egui::Frame::NONE
            .fill(theme::BG_SOFT())
            .stroke(Stroke::new(1.0_f32, theme::BORDER_SOFT()))
            .corner_radius(8)
            .inner_margin(egui::Margin::symmetric(10, 8))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    let cols: [(f32, &str); 8] = [
                        (26.0, t("#")),
                        (210.0, t("Guide (5′→3′)")),
                        (44.0, t("PAM")),
                        (92.0, t("Position")),
                        (40.0, t("Strand")),
                        (56.0, t("GC %")),
                        (100.0, t("Score")),
                        (78.0, t("Off-targets")),
                    ];
                    for (w, h) in cols {
                        ui.allocate_ui_with_layout(Vec2::new(w, 18.0), Layout::left_to_right(Align::Center), |ui| {
                            ui.label(RichText::new(h).font(theme::bold(11.0)).color(theme::TEXT_MUTED()));
                        });
                    }
                });
                theme::hline(ui, theme::BORDER_SOFT());
                let mut new_sel: Option<usize> = None;
                ScrollArea::vertical().id_salt("crispr_scroll").max_height(330.0).auto_shrink([false, false]).show(ui, |ui| {
                    if ng == 0 {
                        ui.add_space(10.0);
                        ui.label(RichText::new(t("Try a different PAM or a longer sequence.")).size(12.0).color(theme::TEXT_FAINT()));
                        ui.add_space(10.0);
                    }
                    for (i, g) in st.guides.iter().enumerate() {
                        let sel = st.selected == Some(i);
                        let bg = if sel {
                            theme::ACCENT_SOFT()
                        } else if i % 2 == 1 {
                            theme::lit(0xfa, 0xfb, 0xfd)
                        } else {
                            Color32::TRANSPARENT
                        };
                        let row = egui::Frame::NONE.fill(bg).inner_margin(egui::Margin::symmetric(4, 3)).corner_radius(4).show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 8.0;
                                ui.allocate_ui_with_layout(Vec2::new(26.0, 20.0), Layout::left_to_right(Align::Center), |ui| {
                                    ui.label(RichText::new(format!("{}", i + 1)).size(11.0).color(theme::TEXT_FAINT()));
                                });
                                ui.allocate_ui_with_layout(Vec2::new(210.0, 20.0), Layout::left_to_right(Align::Center), |ui| {
                                    ui.label(RichText::new(&g.target).font(theme::mono(12.0)).color(theme::TEXT()));
                                });
                                ui.allocate_ui_with_layout(Vec2::new(44.0, 20.0), Layout::left_to_right(Align::Center), |ui| {
                                    ui.label(RichText::new(&g.pam).font(theme::mono_bold(12.0)).color(theme::ACCENT_DARK()));
                                });
                                let loc = if g.end > doc.len() {
                                    format!("{}–{} ↻", g.start + 1, g.end - doc.len())
                                } else {
                                    format!("{}–{}", g.start + 1, g.end)
                                };
                                ui.allocate_ui_with_layout(Vec2::new(92.0, 20.0), Layout::left_to_right(Align::Center), |ui| {
                                    ui.label(RichText::new(loc).size(11.5).color(theme::TEXT_MUTED()));
                                });
                                ui.allocate_ui_with_layout(Vec2::new(40.0, 20.0), Layout::left_to_right(Align::Center), |ui| {
                                    let (arr, c) = if g.strand > 0 { ("→ +", theme::GREEN()) } else { ("← −", theme::RED()) };
                                    ui.label(RichText::new(arr).font(theme::bold(12.0)).color(c));
                                });
                                ui.allocate_ui_with_layout(Vec2::new(56.0, 20.0), Layout::left_to_right(Align::Center), |ui| {
                                    ui.label(RichText::new(format!("{:.0} %", g.gc)).size(11.5).color(theme::TEXT()));
                                });
                                ui.allocate_ui_with_layout(Vec2::new(100.0, 20.0), Layout::left_to_right(Align::Center), |ui| {
                                    ui.spacing_mut().item_spacing.x = 5.0;
                                    let (bar, _) = ui.allocate_exact_size(Vec2::new(52.0, 8.0), Sense::hover());
                                    ui.painter().rect_filled(bar, 4.0, theme::lit(0xe3, 0xe8, 0xef));
                                    let w = (bar.width() * (g.score as f32 / 100.0)).clamp(2.0, bar.width());
                                    ui.painter().rect_filled(Rect::from_min_size(bar.min, Vec2::new(w, bar.height())), 4.0, score_color(g.score));
                                    ui.label(RichText::new(format!("{:.0}", g.score)).font(theme::bold(11.5)).color(theme::TEXT()));
                                });
                                ui.allocate_ui_with_layout(Vec2::new(78.0, 20.0), Layout::left_to_right(Align::Center), |ui| {
                                    let col = if g.off_targets == 0 { theme::GREEN() } else { theme::AMBER() };
                                    ui.label(RichText::new(g.off_targets.to_string()).font(theme::bold(11.5)).color(col));
                                });
                            });
                        });
                        let rr = row.response.rect;
                        let click = ui.interact(rr, ui.id().with(("crispr_row", i)), Sense::click());
                        if click.clicked() {
                            new_sel = Some(i);
                        }
                    }
                });
                if let Some(i) = new_sel {
                    st.selected = Some(i);
                }
            });
        ui.add_space(8.0);

        // ---- selected guide ----
        if let Some(g) = st.selected_guide().cloned() {
            ui.horizontal(|ui| {
                ui.label(RichText::new(t("Selected guide")).font(theme::bold(12.0)).color(theme::TEXT()));
                ui.label(RichText::new(format!("5′-{}-{} -3′", g.target, g.pam)).font(theme::mono(12.5)).color(theme::ACCENT_DARK()));
                ui.label(
                    RichText::new(tf("GC {} % · score {} · {} off-target(s)", &[&format!("{:.0}", g.gc), &format!("{:.0}", g.score), &g.off_targets.to_string()]))
                        .size(11.5)
                        .color(theme::TEXT_MUTED()),
                );
            });
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                if theme::soft_button(ui, t("Copy target")).clicked() {
                    actions.push(Action::CopyText { text: g.target.clone(), label: t("guide target").to_string() });
                }
                if theme::soft_button(ui, t("Copy target + PAM")).clicked() {
                    actions.push(Action::CopyText { text: g.target_with_pam(), label: t("guide target + PAM").to_string() });
                }
                if theme::primary_button(ui, t("Add as Feature")).clicked() {
                    actions.push(Action::AddCrisprGuide(st.guide_feature_data(&g)));
                }
            });
        }
        ui.add_space(8.0);
        ui.add(
            egui::Label::new(
                RichText::new(t(
                    "A guide is a 20-nt protospacer next to the PAM on either strand. The score is a local heuristic (GC content near 50 %, no poly-T tract, 5′ G); off-targets are other protospacers in this sequence with at most 2 mismatches.",
                ))
                .size(11.0)
                .color(theme::TEXT_FAINT()),
            )
            .wrap(),
        );
        ui.add_space(8.0);
        theme::hline(ui, theme::BORDER_SOFT());
        ui.add_space(6.0);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if theme::primary_button(ui, t("Close")).clicked() {
                closed = true;
            }
        });
    });
    !(closed || xclosed)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc() -> DnaDoc {
        // one NGG site on the top strand (protospacer 20 nt at 5..25, PAM AGG at 25..28)
        let mut seq = b"TTTTT".to_vec();
        seq.extend_from_slice(b"GCGTACGTACGATCGCATGC");
        seq.extend_from_slice(b"AGG");
        seq.extend_from_slice(b"ATATATAT");
        DnaDoc::new(1, "crispr_test.dna", seq)
    }

    #[test]
    fn state_finds_sorts_and_converts_guides() {
        let d = doc();
        let mut st = CrisprState::new();
        assert_eq!(st.pam_idx, 0);
        st.refresh(&d);
        assert_eq!(st.guides.len(), 1);
        assert_eq!(st.selected, Some(0));
        let g = st.selected_guide().unwrap();
        assert_eq!(g.target, "GCGTACGTACGATCGCATGC");
        assert_eq!(g.pam, "AGG");
        let data = st.guide_feature_data(g);
        assert_eq!((data.start, data.end, data.strand), (5, 25, 1));
        assert_eq!(data.target, "GCGTACGTACGATCGCATGC");
        // the guide starts with G: heuristic score 100
        assert!((data.score - 100.0).abs() < 1e-9, "score {}", data.score);

        // a permissive PAM finds more sites and sorting by position keeps the order
        st.set_pam(4); // NG
        st.refresh(&d);
        let n_ng = st.guides.len();
        assert!(n_ng > 1, "NG finds more sites: {}", n_ng);
        st.set_sort(false);
        assert!(st.guides.windows(2).all(|w| w[0].start <= w[1].start));
        st.set_sort(true);
        assert!(st.guides.windows(2).all(|w| w[0].score >= w[1].score));
        // switching PAM resets the cached result
        st.set_pam(0);
        st.refresh(&d);
        assert_eq!(st.guides.len(), 1);

        // editing the sequence invalidates the cached guides
        let mut d2 = d.clone();
        d2.seq[26] = b'T'; // AGG → ATG: no NGG site left
        st.refresh(&d2);
        assert!(st.guides.is_empty());
        assert_eq!(st.selected, None);
        // a state for an empty sequence finds nothing
        let empty = DnaDoc::new(9, "empty.dna", Vec::new());
        st.refresh(&empty);
        assert!(st.guides.is_empty());
        assert!(st.selected_guide().is_none());
    }
}
