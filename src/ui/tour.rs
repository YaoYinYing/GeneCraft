//! Guided tour of the main GeneCraft window: a sequence of small cards that dim the rest of
//! the interface and highlight one region at a time (menu bar, project panel, toolbar, map,
//! view tabs, description panel).
//!
//! The tour is opened from Help → Take the Quick Tour, from Edit → Preferences… or
//! automatically on the first start without a file, and can be stepped through with the
//! buttons on each card or the left/right arrow keys.

use super::theme;
use eframe::egui::{self, Color32, Pos2, Rect, Stroke, Vec2};
use genecraft::i18n::{t as tr, tf};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TourSpot {
    MenuBar,
    Header,
    Project,
    Map,
    Tabs,
    Desc,
}

pub struct TourStep {
    pub spot: TourSpot,
    /// English title, translated with `i18n::tr` when drawn.
    pub title: &'static str,
    /// English body text, translated with `i18n::tr` when drawn.
    pub body: &'static str,
}

pub const STEPS: &[TourStep] = &[
    TourStep {
        spot: TourSpot::MenuBar,
        title: "Welcome to GeneCraft",
        body: "GeneCraft opens, annotates, edits and clones DNA and RNA sequences. This quick tour points out the main regions of the window. Use Next and Back below, or close the tour at any time.",
    },
    TourStep {
        spot: TourSpot::Project,
        title: "Project panel",
        body: "Sample projects and open files are listed here. Click a sample to open it, type in the search box to filter the list, or use Open File… and New File… at the bottom.",
    },
    TourStep {
        spot: TourSpot::Header,
        title: "Tabs and toolbar",
        body: "Document tabs sit at the top; the toolbar below has New, Open, Save, Undo, Redo, Copy, Paste and Align, quick Cloning and Tools menus, the appearance toggle, and a search box that finds sequences in the active document.",
    },
    TourStep {
        spot: TourSpot::Map,
        title: "Map view",
        body: "Circular and linear maps draw every feature as an arrow on the backbone; short or overlapping features move to inner lanes so they stay readable. Drag to pan, scroll to zoom, click to select, double-click to edit, and right-click for display options.",
    },
    TourStep {
        spot: TourSpot::Tabs,
        title: "View tabs",
        body: "Switch between Map, Sequence, Enzymes, Features, Primers, History, Gel and Trace to see the same document from another angle.",
    },
    TourStep {
        spot: TourSpot::Desc,
        title: "Description panel",
        body: "The description, features, primers and edit history of the active document are listed here. Click an entry to jump to it.",
    },
    TourStep {
        spot: TourSpot::MenuBar,
        title: "You're all set",
        body: "Explore the Actions menu for cloning, PCR, Gibson and Golden Gate assembly, ORF finding, codon usage, RNA folding and the molecule viewer. All settings live in Edit → Preferences…, where you can also restart this tour.",
    },
];

/// Screen rectangles of the main window regions, refreshed every frame by the app.
#[derive(Clone, Copy, Debug)]
pub struct TourRects {
    pub menu: Rect,
    pub header: Rect,
    pub project: Rect,
    pub center: Rect,
    pub tabs: Rect,
    pub desc: Rect,
}

impl Default for TourRects {
    fn default() -> Self {
        TourRects { menu: Rect::NOTHING, header: Rect::NOTHING, project: Rect::NOTHING, center: Rect::NOTHING, tabs: Rect::NOTHING, desc: Rect::NOTHING }
    }
}

impl TourRects {
    pub fn spot(&self, s: TourSpot) -> Rect {
        match s {
            TourSpot::MenuBar => self.menu,
            TourSpot::Header => self.header,
            TourSpot::Project => self.project,
            TourSpot::Map => self.center,
            TourSpot::Tabs => self.tabs,
            TourSpot::Desc => self.desc,
        }
    }
}

#[derive(Clone, Debug)]
pub struct TourState {
    pub step: usize,
}

impl TourState {
    pub fn new() -> Self {
        TourState { step: 0 }
    }

    pub fn at(step: usize) -> Self {
        TourState { step: step.min(STEPS.len().saturating_sub(1)) }
    }

    pub fn current(&self) -> &'static TourStep {
        &STEPS[self.step.min(STEPS.len() - 1)]
    }

    pub fn is_last(&self) -> bool {
        self.step + 1 >= STEPS.len()
    }

    pub fn next(&mut self) {
        if self.step + 1 < STEPS.len() {
            self.step += 1;
        }
    }

    pub fn back(&mut self) {
        self.step = self.step.saturating_sub(1);
    }
}

impl Default for TourState {
    fn default() -> Self {
        Self::new()
    }
}

/// Place the tour card next to the highlighted region without covering it.
pub fn card_pos(screen: Rect, spot: Rect, kind: TourSpot, card: Vec2) -> Pos2 {
    let gap = 14.0;
    let (mut x, mut y) = match kind {
        TourSpot::Project => (spot.right() + gap, spot.top() + 96.0),
        TourSpot::Desc => (spot.left() - card.x - gap, spot.top() + 96.0),
        TourSpot::MenuBar => (screen.center().x - card.x * 0.5, spot.bottom() + gap),
        TourSpot::Header => (spot.right() - card.x - 24.0, spot.bottom() + gap),
        TourSpot::Tabs => (screen.center().x - card.x * 0.5, spot.top() - card.y - gap),
        TourSpot::Map => (spot.right() - card.x - 22.0, spot.bottom() - card.y - 20.0),
    };
    let min_x = screen.left() + 10.0;
    let max_x = (screen.right() - card.x - 10.0).max(min_x);
    let min_y = screen.top() + 10.0;
    let max_y = (screen.bottom() - card.y - 10.0).max(min_y);
    x = x.clamp(min_x, max_x);
    y = y.clamp(min_y, max_y);
    Pos2::new(x, y)
}

/// Handle the tour keyboard shortcuts (left/right arrows). Returns `Some(true)` to close the
/// tour (Escape), `Some(false)` while it stays open, `None` when no key was pressed.
pub fn handle_keys(ctx: &egui::Context, st: &mut TourState) -> Option<bool> {
    let (esc, left, right) = ctx.input(|i| (i.key_pressed(egui::Key::Escape), i.key_pressed(egui::Key::ArrowLeft), i.key_pressed(egui::Key::ArrowRight)));
    if esc {
        return Some(true);
    }
    if st.is_last() && right {
        return Some(true);
    }
    if right {
        st.next();
    }
    if left {
        st.back();
    }
    None
}

/// Draw the dim overlay, the highlight around the current region and the tour card.
/// Returns `true` when the tour should close (Skip / Finish).
pub fn overlay(ctx: &egui::Context, st: &mut TourState, rects: &TourRects, screen: Rect) -> bool {
    if let Some(true) = handle_keys(ctx, st) {
        return true;
    }
    let step = st.current();
    let mut spot = rects.spot(step.spot);
    if spot.width() < 8.0 || spot.height() < 8.0 {
        spot = Rect::from_center_size(screen.center(), Vec2::new(screen.width() * 0.6, screen.height() * 0.5));
    }
    // dim everything except the highlighted region
    egui::Area::new(egui::Id::new("tour_dim"))
        .order(egui::Order::Foreground)
        .fixed_pos(screen.min)
        .interactable(false)
        .show(ctx, |ui| {
            let (full, _) = ui.allocate_exact_size(screen.size(), egui::Sense::hover());
            let p = ui.painter_at(full);
            let dim = Color32::from_black_alpha(105);
            let hole = spot.expand(4.0).intersect(full);
            if hole.top() > full.top() {
                p.rect_filled(Rect::from_min_max(full.min, Pos2::new(full.right(), hole.top())), 0.0, dim);
            }
            if hole.bottom() < full.bottom() {
                p.rect_filled(Rect::from_min_max(Pos2::new(full.left(), hole.bottom()), full.max), 0.0, dim);
            }
            if hole.left() > full.left() {
                p.rect_filled(Rect::from_min_max(Pos2::new(full.left(), hole.top()), Pos2::new(hole.left(), hole.bottom())), 0.0, dim);
            }
            if hole.right() < full.right() {
                p.rect_filled(Rect::from_min_max(Pos2::new(hole.right(), hole.top()), Pos2::new(full.right(), hole.bottom())), 0.0, dim);
            }
            p.rect_stroke(hole, 7.0, Stroke::new(7.0, theme::lit_a(0x2d, 0x74, 0xd4, 70u8)), egui::StrokeKind::Outside);
            p.rect_stroke(hole, 7.0, Stroke::new(2.2, theme::ACCENT()), egui::StrokeKind::Outside);
        });
    let mut closed = false;
    let card_w = 372.0;
    let card_h_est = 200.0;
    let pos = card_pos(screen, spot, step.spot, Vec2::new(card_w, card_h_est));
    egui::Area::new(egui::Id::new("tour_card"))
        .order(egui::Order::Foreground)
        .fixed_pos(pos)
        .show(ctx, |ui| {
            egui::Frame::popup(ui.style())
                .fill(theme::BG_PANEL())
                .stroke(Stroke::new(1.5, theme::ACCENT()))
                .corner_radius(10)
                .inner_margin(egui::Margin::same(14))
                .show(ui, |ui| {
                    ui.set_width(card_w - 28.0);
                    ui.label(
                        egui::RichText::new(tf("Step {} of {}", &[&(st.step + 1).to_string(), &STEPS.len().to_string()]))
                            .font(theme::bold(10.5))
                            .color(theme::ACCENT_DARK()),
                    );
                    ui.add_space(2.0);
                    ui.label(egui::RichText::new(tr(step.title)).font(theme::bold(14.5)).color(theme::TEXT()));
                    ui.add_space(3.0);
                    ui.add(egui::Label::new(egui::RichText::new(tr(step.body)).size(12.0).color(theme::TEXT_MUTED())).wrap());
                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        if theme::soft_button(ui, tr("Skip Tour")).clicked() {
                            closed = true;
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let last = st.is_last();
                            if theme::primary_button(ui, if last { tr("Finish") } else { tr("Next") }).clicked() {
                                if last {
                                    closed = true;
                                } else {
                                    st.next();
                                }
                            }
                            if st.step > 0 && theme::soft_button(ui, tr("Back")).clicked() {
                                st.back();
                            }
                        });
                    });
                });
        });
    closed
}

#[cfg(test)]
mod tests {
    use super::*;
    use genecraft::i18n::{tr as tr_lang, Lang};

    #[test]
    fn steps_cover_the_main_regions_and_are_translated() {
        assert!(STEPS.len() >= 6);
        let mut spots: Vec<TourSpot> = STEPS.iter().map(|s| s.spot).collect();
        spots.dedup();
        for need in [TourSpot::MenuBar, TourSpot::Header, TourSpot::Project, TourSpot::Map, TourSpot::Tabs, TourSpot::Desc] {
            assert!(spots.contains(&need), "tour does not highlight {:?}", need);
        }
        for (i, s) in STEPS.iter().enumerate() {
            assert!(!s.title.is_empty() && !s.body.is_empty(), "step {} is empty", i);
            for l in [Lang::Ja, Lang::Zh] {
                assert_ne!(tr_lang(l, s.title), s.title, "title of step {} is not translated for {:?}", i, l);
                assert_ne!(tr_lang(l, s.body), s.body, "body of step {} is not translated for {:?}", i, l);
            }
        }
    }

    #[test]
    fn state_steps_forward_and_back_within_bounds() {
        let mut st = TourState::new();
        assert_eq!(st.step, 0);
        assert!(!st.is_last());
        st.back();
        assert_eq!(st.step, 0);
        for _ in 0..(STEPS.len() * 2) {
            st.next();
        }
        assert_eq!(st.step, STEPS.len() - 1);
        assert!(st.is_last());
        st.back();
        assert_eq!(st.step, STEPS.len() - 2);
        assert_eq!(TourState::at(999).step, STEPS.len() - 1);
    }

    #[test]
    fn card_stays_on_screen_next_to_each_region() {
        let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(1440.0, 900.0));
        let mut rects = TourRects::default();
        rects.menu = Rect::from_min_max(Pos2::new(0.0, 0.0), Pos2::new(1440.0, 26.0));
        rects.header = Rect::from_min_max(Pos2::new(232.0, 26.0), Pos2::new(1180.0, 122.0));
        rects.project = Rect::from_min_max(Pos2::new(0.0, 122.0), Pos2::new(232.0, 870.0));
        rects.center = Rect::from_min_max(Pos2::new(232.0, 122.0), Pos2::new(1180.0, 870.0));
        rects.tabs = Rect::from_min_max(Pos2::new(232.0, 870.0), Pos2::new(1180.0, 900.0));
        rects.desc = Rect::from_min_max(Pos2::new(1180.0, 122.0), Pos2::new(1440.0, 870.0));
        let card = Vec2::new(372.0, 200.0);
        for s in STEPS {
            let spot = rects.spot(s.spot);
            assert!(spot.is_positive(), "no rect for {:?}", s.spot);
            let pos = card_pos(screen, spot, s.spot, card);
            let r = Rect::from_min_size(pos, card);
            assert!(screen.contains_rect(r), "card for {:?} leaves the screen: {:?}", s.spot, r);
            if s.spot != TourSpot::Map && s.spot != TourSpot::MenuBar {
                assert!(!r.intersects(spot.shrink(2.0)), "card for {:?} covers its own region", s.spot);
            }
        }
    }
}
