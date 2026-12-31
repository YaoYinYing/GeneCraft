//! Preferences dialog (Edit → Preferences…): all application and document display settings in
//! one place, laid out like a system preferences window — a column of group tags on the left and
//! the settings of the selected group on the right: appearance, language, panels, map view,
//! sequence view and the guided tour.

use super::dialogs::modal_icon;
use super::icons::Icon;
use super::theme;
use super::Action;
use eframe::egui::{self, Align, Layout, Ui};
use genecraft::i18n::{self, t as tr, Lang};
use genecraft::model::DnaDoc;

/// Group tags of the preferences window.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum PrefsTab {
    #[default]
    Appearance,
    Language,
    Panels,
    Map,
    Sequence,
    Primers,
    Reagents,
    FileAssociations,
    Online,
    Tour,
}

impl PrefsTab {
    pub const ALL: [PrefsTab; 10] = [
        PrefsTab::Appearance,
        PrefsTab::Language,
        PrefsTab::Panels,
        PrefsTab::Map,
        PrefsTab::Sequence,
        PrefsTab::Primers,
        PrefsTab::Reagents,
        PrefsTab::FileAssociations,
        PrefsTab::Online,
        PrefsTab::Tour,
    ];
    /// English label of the tag (also the translation key).
    pub fn label(self) -> &'static str {
        match self {
            PrefsTab::Appearance => "Appearance",
            PrefsTab::Language => "Language",
            PrefsTab::Panels => "Panels",
            PrefsTab::Map => "Map view",
            PrefsTab::Sequence => "Sequence view",
            PrefsTab::Primers => "Primers",
            PrefsTab::Reagents => "Reagents",
            PrefsTab::FileAssociations => "File associations",
            PrefsTab::Online => "Online services",
            PrefsTab::Tour => "Tour",
        }
    }
}

fn choice(ui: &mut Ui, label: &str, selected: bool) -> bool {
    ui.add(egui::Button::new(egui::RichText::new(label).size(12.0)).selected(selected)).clicked()
}

/// One group tag in the left column: a full-width button, highlighted when it is the open group.
fn tag(ui: &mut Ui, label: &str, selected: bool) -> bool {
    let text = egui::RichText::new(label).size(12.5);
    let text = if selected { text.strong() } else { text };
    ui.add(egui::Button::new(text).selected(selected).min_size(egui::vec2(148.0, 28.0))).clicked()
}

fn hint(ui: &mut Ui, text: &str) {
    ui.add_space(8.0);
    ui.add(egui::Label::new(egui::RichText::new(text).size(11.0).color(theme::TEXT_FAINT())).wrap());
}

#[allow(clippy::too_many_arguments)]
pub fn prefs_dialog(
    ctx: &egui::Context,
    tab: &mut PrefsTab,
    theme_mode: &mut theme::ThemeMode,
    color_blind: &mut bool,
    interpro_consent: &mut bool,
    show_sidebar: &mut bool,
    show_desc_panel: &mut bool,
    tour_on_start: &mut bool,
    tm_model: &mut genecraft::sequtil::TmModel,
    doc: Option<&mut DnaDoc>,
    reagents: &mut super::reagent_dialog::ReagentState,
    assoc: &mut super::file_assoc_ui::AssocState,
    actions: &mut Vec<Action>,
) -> bool {
    let mut doc = doc;
    let mut closed = false;
    let (_, xclosed) = modal_icon(ctx, "prefs_dialog", Some(Icon::Prefs), tr("Preferences"), 680.0, |ui| {
        ui.horizontal_top(|ui| {
            // ---- left column: group tags (like a system preferences window) ----
            ui.allocate_ui_with_layout(egui::vec2(148.0, 326.0), Layout::top_down(Align::Min), |ui| {
                ui.spacing_mut().item_spacing.y = 4.0;
                for t in PrefsTab::ALL {
                    if tag(ui, tr(t.label()), *tab == t) {
                        *tab = t;
                        if t == PrefsTab::FileAssociations {
                            // read the registration state again whenever the page is opened
                            assoc.status = None;
                        }
                    }
                }
            });
            ui.add_space(12.0);
            // vertical hairline between the tags and the settings of the open group
            let (r, _) = ui.allocate_exact_size(egui::vec2(1.0, 326.0), egui::Sense::hover());
            ui.painter().rect_filled(r, 0.0, theme::BORDER_SOFT());
            ui.add_space(14.0);
            // ---- right column: the settings of the selected group ----
            ui.allocate_ui_with_layout(egui::vec2(446.0, 326.0), Layout::top_down(Align::Min), |ui| {
                ui.set_width(446.0);
                ui.label(egui::RichText::new(tr(tab.label())).font(theme::bold(14.0)).color(theme::TEXT()));
                ui.add_space(10.0);
                match tab {
                    PrefsTab::Appearance => {
                        ui.horizontal(|ui| {
                            for m in [theme::ThemeMode::System, theme::ThemeMode::Light, theme::ThemeMode::Dark] {
                                if choice(ui, tr(m.label()), *theme_mode == m) {
                                    *theme_mode = m;
                                }
                            }
                        });
                        hint(ui, tr("System follows the operating system."));
                        ui.add_space(8.0);
                        ui.checkbox(color_blind, tr("Color-blind friendly palette"));
                        hint(ui, tr("Uses colour-blind-safe (Okabe–Ito) hues for status and feature colours."));
                    }
                    PrefsTab::Language => {
                        ui.horizontal(|ui| {
                            let cur = i18n::lang();
                            for l in Lang::ALL {
                                if choice(ui, l.native_name(), cur == l) {
                                    i18n::set_lang(l);
                                    ui.ctx().request_repaint();
                                }
                            }
                        });
                    }
                    PrefsTab::Panels => {
                        ui.checkbox(show_sidebar, tr("Project Panel"));
                        ui.add_space(4.0);
                        ui.checkbox(show_desc_panel, tr("Description Panel"));
                    }
                    PrefsTab::Map => match doc.as_deref_mut() {
                        Some(d) => {
                            let mp = &mut d.map_view;
                            ui.horizontal(|ui| {
                                ui.checkbox(&mut mp.show_enzymes, tr("Show Enzymes"));
                                ui.add_space(14.0);
                                ui.checkbox(&mut mp.show_features, tr("Show Features"));
                            });
                            ui.horizontal(|ui| {
                                ui.checkbox(&mut mp.show_primers, tr("Show Primers"));
                                ui.add_space(14.0);
                                ui.checkbox(&mut mp.show_colors, tr("Show Colors"));
                            });
                            ui.horizontal(|ui| {
                                ui.checkbox(&mut mp.show_feature_labels, tr("Show Feature Labels"));
                                ui.add_space(14.0);
                                ui.checkbox(&mut mp.show_enzyme_labels, tr("Show Enzyme Labels"));
                            });
                            ui.horizontal(|ui| {
                                ui.checkbox(&mut mp.show_primer_labels, tr("Show Primer Labels"));
                                ui.add_space(14.0);
                                ui.checkbox(&mut mp.show_translations, tr("Show Translations"));
                            });
                        }
                        None => {
                            ui.add(egui::Label::new(egui::RichText::new(tr("Open a document to change its map and sequence options.")).size(11.5).color(theme::TEXT_FAINT())).wrap());
                        }
                    },
                    PrefsTab::Sequence => match doc.as_deref_mut() {
                        Some(d) => {
                            ui.checkbox(&mut d.seq_show_rc, tr("Show Reverse Complement (Sequence View)"));
                            ui.add_space(4.0);
                            ui.checkbox(&mut d.seq_show_all_sites, tr("Show All Sites in Sequence View"));
                        }
                        None => {
                            ui.add(egui::Label::new(egui::RichText::new(tr("Open a document to change its map and sequence options.")).size(11.5).color(theme::TEXT_FAINT())).wrap());
                        }
                    },
                    PrefsTab::Primers => {
                        ui.label(egui::RichText::new(tr("Melting-temperature model for primer Tm values")).size(12.0).color(theme::TEXT_MUTED()));
                        ui.add_space(4.0);
                        for m in genecraft::sequtil::TmModel::ALL {
                            if choice(ui, tr(m.label()), *tm_model == m) {
                                *tm_model = m;
                            }
                        }
                        hint(ui, tr(tm_model.hint()));
                        hint(ui, tr("All models use 50 mM Na⁺ and 250 nM oligo. The choice applies to every primer Tm: primer list, primer design, order sheet and exported protocols."));
                    }
                    PrefsTab::Reagents => {
                        super::reagent_dialog::reagents_prefs_ui(ui, reagents, actions);
                    }
                    PrefsTab::FileAssociations => {
                        super::file_assoc_ui::file_assoc_prefs_ui(ui, assoc);
                    }
                    PrefsTab::Online => {
                        ui.checkbox(interpro_consent, tr("Allow InterPro/Pfam online domain search"));
                        hint(
                            ui,
                            tr("The domain lookup sends the UniProt accession you type to the InterPro API of EMBL-EBI (ebi.ac.uk). InterPro and Pfam are third-party services: their terms of use are an agreement you sign yourself, so the lookup stays off until you tick this box."),
                        );
                    }
                    PrefsTab::Tour => {
                        ui.checkbox(tour_on_start, tr("Show the quick tour on startup"));
                        ui.add_space(8.0);
                        ui.horizontal(|ui| {
                            if theme::soft_button(ui, tr("Start the Tour")).clicked() {
                                actions.push(Action::StartTour);
                                closed = true;
                            }
                            ui.label(egui::RichText::new(tr("A guided tour of the main window.")).size(11.5).color(theme::TEXT_MUTED()));
                        });
                    }
                }
            });
        });
        ui.add_space(10.0);
        theme::hline(ui, theme::BORDER_SOFT());
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new(genecraft::i18n::tf(
                    "Settings are saved in {}",
                    &[&genecraft::settings::settings_path().display().to_string()],
                ))
                .size(10.5)
                .color(theme::TEXT_FAINT()),
            );
            theme::right_row(ui, |ui| {
                if theme::primary_button(ui, tr("Close")).clicked() {
                    closed = true;
                }
            });
        });
    });
    !(closed || xclosed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::Vec2;

    fn test_ctx() -> egui::Context {
        let ctx = egui::Context::default();
        ctx.set_fonts(theme::fonts());
        theme::apply(&ctx, false);
        ctx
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

    #[allow(clippy::too_many_arguments)]
    fn frame_consent(
        ctx: &egui::Context,
        tab: &mut PrefsTab,
        theme_mode: &mut theme::ThemeMode,
        cb: &mut bool,
        interpro: &mut bool,
        show_sidebar: &mut bool,
        show_desc_panel: &mut bool,
        tour_on_start: &mut bool,
        tm_model: &mut genecraft::sequtil::TmModel,
        doc: Option<&mut DnaDoc>,
        reagents: &mut crate::ui::reagent_dialog::ReagentState,
        assoc: &mut crate::ui::file_assoc_ui::AssocState,
        actions: &mut Vec<Action>,
        events: Vec<egui::Event>,
    ) -> (egui::FullOutput, bool) {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(1100.0, 800.0))),
            events,
            ..Default::default()
        };
        let mut doc = doc;
        let mut open = true;
        let out = ctx.run(input, |ctx| {
            open = prefs_dialog(ctx, tab, theme_mode, cb, interpro, show_sidebar, show_desc_panel, tour_on_start, tm_model, doc.as_deref_mut(), reagents, assoc, actions);
        });
        (out, open)
    }

    #[allow(clippy::too_many_arguments)]
    fn frame(
        ctx: &egui::Context,
        tab: &mut PrefsTab,
        theme_mode: &mut theme::ThemeMode,
        cb: &mut bool,
        show_sidebar: &mut bool,
        show_desc_panel: &mut bool,
        tour_on_start: &mut bool,
        tm_model: &mut genecraft::sequtil::TmModel,
        doc: Option<&mut DnaDoc>,
        reagents: &mut crate::ui::reagent_dialog::ReagentState,
        assoc: &mut crate::ui::file_assoc_ui::AssocState,
        actions: &mut Vec<Action>,
        events: Vec<egui::Event>,
    ) -> (egui::FullOutput, bool) {
        frame_consent(ctx, tab, theme_mode, cb, &mut false, show_sidebar, show_desc_panel, tour_on_start, tm_model, doc, reagents, assoc, actions, events)
    }

    #[allow(clippy::too_many_arguments)]
    fn click_at(ctx: &egui::Context, at: egui::Pos2, tab: &mut PrefsTab, theme_mode: &mut theme::ThemeMode, cb: &mut bool, sidebar: &mut bool, desc: &mut bool, tour: &mut bool, tm: &mut genecraft::sequtil::TmModel, doc: &mut DnaDoc, reagents: &mut crate::ui::reagent_dialog::ReagentState, assoc: &mut crate::ui::file_assoc_ui::AssocState, actions: &mut Vec<Action>) -> (egui::FullOutput, bool) {
        let press = egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed: true, modifiers: egui::Modifiers::NONE };
        let release = egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed: false, modifiers: egui::Modifiers::NONE };
        let _ = frame(ctx, tab, theme_mode, cb, sidebar, desc, tour, tm, Some(doc), reagents, assoc, actions, vec![egui::Event::PointerMoved(at), press]);
        frame(ctx, tab, theme_mode, cb, sidebar, desc, tour, tm, Some(doc), reagents, assoc, actions, vec![release])
    }

    #[test]
    fn preferences_are_grouped_into_tags_like_a_system_preferences_window() {
        let ctx = test_ctx();
        let mut doc = crate::test_fixtures::pbad30();
        let (mut tab, mut theme_mode, mut cb, mut sidebar, mut desc, mut tour) = (PrefsTab::default(), theme::ThemeMode::System, false, true, true, false);
        let mut tm = genecraft::sequtil::TmModel::default();
        let mut actions: Vec<Action> = Vec::new();
        let mut reagents = crate::ui::reagent_dialog::ReagentState::detached();
        let assoc_root = std::env::temp_dir().join(format!("genecraft_prefs_assoc_{}", std::process::id()));
        let mut assoc = crate::ui::file_assoc_ui::AssocState::for_test(&assoc_root);
        let _ = frame(&ctx, &mut tab, &mut theme_mode, &mut cb, &mut sidebar, &mut desc, &mut tour, &mut tm, Some(&mut doc), &mut reagents, &mut assoc, &mut actions, Vec::new());
        let (out, open) = frame(&ctx, &mut tab, &mut theme_mode, &mut cb, &mut sidebar, &mut desc, &mut tour, &mut tm, Some(&mut doc), &mut reagents, &mut assoc, &mut actions, Vec::new());
        assert!(open);
        let all = texts(&out.shapes);
        // every group is a tag in the left column
        for t in PrefsTab::ALL {
            assert!(all.iter().any(|s| s == t.label()), "tag `{}` is shown: {:?}", t.label(), all);
        }
        // the first group is open: its choices are shown, the other groups' settings are not
        for label in ["System", "Light", "Dark"] {
            assert!(all.iter().any(|s| s == label), "Appearance choice `{}`: {:?}", label, all);
        }
        assert!(all.iter().any(|s| s == "Color-blind friendly palette"), "the colour-blind switch is in the Appearance group: {:?}", all);
        assert!(!all.iter().any(|s| s == "Show Enzymes"), "map options belong to another tag");
        assert!(!all.iter().any(|s| s == "Show the quick tour on startup"), "tour options belong to another tag");

        // clicking a tag opens its group: Map view shows the map options of the open document
        let r = text_rect(&out.shapes, "Map view").expect("the Map view tag");
        let (out, _) = click_at(&ctx, r.center(), &mut tab, &mut theme_mode, &mut cb, &mut sidebar, &mut desc, &mut tour, &mut tm, &mut doc, &mut reagents, &mut assoc, &mut actions);
        assert_eq!(tab, PrefsTab::Map);
        let all = texts(&out.shapes);
        for label in ["Show Enzymes", "Show Features", "Show Primers", "Show Colors", "Show Feature Labels", "Show Enzyme Labels", "Show Primer Labels", "Show Translations"] {
            assert!(all.iter().any(|s| s == label), "map option `{}` is shown in the Map view group: {:?}", label, all);
        }
        assert!(!all.iter().any(|s| s == "Show Reverse Complement (Sequence View)"), "sequence options are in their own group");

        // the Panels tag shows its two switches and nothing from the map group
        let r = text_rect(&out.shapes, "Panels").expect("the Panels tag");
        let (out, _) = click_at(&ctx, r.center(), &mut tab, &mut theme_mode, &mut cb, &mut sidebar, &mut desc, &mut tour, &mut tm, &mut doc, &mut reagents, &mut assoc, &mut actions);
        assert_eq!(tab, PrefsTab::Panels);
        let all = texts(&out.shapes);
        assert!(all.iter().any(|s| s == "Project Panel") && all.iter().any(|s| s == "Description Panel"));
        assert!(!all.iter().any(|s| s == "Show Enzymes"));

        // Sequence view and Tour groups
        let r = text_rect(&out.shapes, "Sequence view").expect("the Sequence view tag");
        let (out, _) = click_at(&ctx, r.center(), &mut tab, &mut theme_mode, &mut cb, &mut sidebar, &mut desc, &mut tour, &mut tm, &mut doc, &mut reagents, &mut assoc, &mut actions);
        assert_eq!(tab, PrefsTab::Sequence);
        let all = texts(&out.shapes);
        assert!(all.iter().any(|s| s == "Show Reverse Complement (Sequence View)") && all.iter().any(|s| s == "Show All Sites in Sequence View"));
        // the Primers group lists the Tm models; clicking one selects it
        let r = text_rect(&out.shapes, "Primers").expect("the Primers tag");
        let (out, _) = click_at(&ctx, r.center(), &mut tab, &mut theme_mode, &mut cb, &mut sidebar, &mut desc, &mut tour, &mut tm, &mut doc, &mut reagents, &mut assoc, &mut actions);
        assert_eq!(tab, PrefsTab::Primers);
        let all = texts(&out.shapes);
        for m in genecraft::sequtil::TmModel::ALL {
            let label = m.label();
            assert!(all.iter().any(|s| s == label), "Tm model choice `{}` is shown: {:?}", label, all);
        }
        assert!(all.iter().any(|s| s.contains("unified 1998 parameters")), "the hint explains the selected model: {:?}", all);
        assert_eq!(tm, genecraft::sequtil::TmModel::SantaLucia, "the default model is selected");
        let r = text_rect(&out.shapes, genecraft::sequtil::TmModel::Wallace.label()).expect("the Wallace rule choice");
        let _ = click_at(&ctx, r.center(), &mut tab, &mut theme_mode, &mut cb, &mut sidebar, &mut desc, &mut tour, &mut tm, &mut doc, &mut reagents, &mut assoc, &mut actions);
        assert_eq!(tm, genecraft::sequtil::TmModel::Wallace, "clicking a model selects it");
        assert!(!all.iter().any(|s| s == "Show the quick tour on startup"), "tour options are in their own group");
        let (out, _) = frame(&ctx, &mut tab, &mut theme_mode, &mut cb, &mut sidebar, &mut desc, &mut tour, &mut tm, Some(&mut doc), &mut reagents, &mut assoc, &mut actions, Vec::new());
        let all = texts(&out.shapes);
        assert!(all.iter().any(|s| s.contains("2(A+T) + 4(G+C)")), "the hint follows the selected model: {:?}", all);

        // the Reagents group lists the installed manufacturer catalogs with their switches
        let r = text_rect(&out.shapes, "Reagents").expect("the Reagents tag");
        let (out, _) = click_at(&ctx, r.center(), &mut tab, &mut theme_mode, &mut cb, &mut sidebar, &mut desc, &mut tour, &mut tm, &mut doc, &mut reagents, &mut assoc, &mut actions);
        assert_eq!(tab, PrefsTab::Reagents);
        let all = texts(&out.shapes);
        assert!(all.iter().any(|s| s == "Bio-Rad"), "provider rows are shown in the Reagents group: {:?}", all);
        assert!(all.iter().any(|s| s == "Reset to Defaults"));
        assert!(all.iter().any(|s| s == "3 of 18 providers enabled"), "{:?}", all);
        assert!(!all.iter().any(|s| s == "Show Enzymes"), "map options are in their own group");

        // the File associations group lists the formats and registers GeneCraft with the system
        let r = text_rect(&out.shapes, "File associations").expect("the File associations tag");
        let (out, _) = click_at(&ctx, r.center(), &mut tab, &mut theme_mode, &mut cb, &mut sidebar, &mut desc, &mut tour, &mut tm, &mut doc, &mut reagents, &mut assoc, &mut actions);
        assert_eq!(tab, PrefsTab::FileAssociations);
        let all = texts(&out.shapes);
        assert!(all.iter().any(|s| s == "GeneCraft DNA (.dna)"), "format choices are shown: {:?}", all);
        assert!(all.iter().any(|s| s == "Sequencing traces (.ab1, .scf)"), "{:?}", all);
        assert!(all.iter().any(|s| s == "Not registered with the system."), "{:?}", all);

        let r = text_rect(&out.shapes, "Tour").expect("the Tour tag");
        let (out, _) = click_at(&ctx, r.center(), &mut tab, &mut theme_mode, &mut cb, &mut sidebar, &mut desc, &mut tour, &mut tm, &mut doc, &mut reagents, &mut assoc, &mut actions);
        assert_eq!(tab, PrefsTab::Tour);
        let all = texts(&out.shapes);
        assert!(all.iter().any(|s| s == "Show the quick tour on startup") && all.iter().any(|s| s == "Start the Tour"));

        // Close still closes the window from any group
        let r = text_rect(&out.shapes, "Close").expect("the Close button");
        let press = egui::Event::PointerButton { pos: r.center(), button: egui::PointerButton::Primary, pressed: true, modifiers: egui::Modifiers::NONE };
        let release = egui::Event::PointerButton { pos: r.center(), button: egui::PointerButton::Primary, pressed: false, modifiers: egui::Modifiers::NONE };
        let _ = frame(&ctx, &mut tab, &mut theme_mode, &mut cb, &mut sidebar, &mut desc, &mut tour, &mut tm, Some(&mut doc), &mut reagents, &mut assoc, &mut actions, vec![egui::Event::PointerMoved(r.center()), press]);
        let (_, open) = frame(&ctx, &mut tab, &mut theme_mode, &mut cb, &mut sidebar, &mut desc, &mut tour, &mut tm, Some(&mut doc), &mut reagents, &mut assoc, &mut actions, vec![release]);
        assert!(!open, "the Close button closes the preferences window");
    }
    #[test]
    fn online_services_tag_holds_the_interpro_consent_switch() {
        let ctx = test_ctx();
        let mut doc = crate::test_fixtures::pbad30();
        let (mut tab, mut theme_mode, mut cb, mut sidebar, mut desc, mut tour) = (PrefsTab::Online, theme::ThemeMode::System, false, true, true, false);
        let mut consent = false;
        let mut tm = genecraft::sequtil::TmModel::default();
        let mut actions: Vec<Action> = Vec::new();
        let mut reagents = crate::ui::reagent_dialog::ReagentState::detached();
        let assoc_root = std::env::temp_dir().join(format!("genecraft_prefs_assoc_{}", std::process::id()));
        let mut assoc = crate::ui::file_assoc_ui::AssocState::for_test(&assoc_root);
        let _ = frame_consent(&ctx, &mut tab, &mut theme_mode, &mut cb, &mut consent, &mut sidebar, &mut desc, &mut tour, &mut tm, Some(&mut doc), &mut reagents, &mut assoc, &mut actions, Vec::new());
        let (out, open) = frame_consent(&ctx, &mut tab, &mut theme_mode, &mut cb, &mut consent, &mut sidebar, &mut desc, &mut tour, &mut tm, Some(&mut doc), &mut reagents, &mut assoc, &mut actions, Vec::new());
        assert!(open);
        let all = texts(&out.shapes);
        assert!(all.iter().any(|s| s == "Online services"), "the tag is in the column: {:?}", all);
        assert!(all.iter().any(|s| s == "Allow InterPro/Pfam online domain search"), "the consent switch is shown: {:?}", all);
        assert!(!consent, "consent is off until the user gives it");
        // clicking the box gives the user's consent; it is their own agreement
        let at = text_rect(&out.shapes, "Allow InterPro/Pfam online domain search").expect("consent switch").center();
        let press = egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed: true, modifiers: egui::Modifiers::NONE };
        let release = egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed: false, modifiers: egui::Modifiers::NONE };
        let _ = frame_consent(&ctx, &mut tab, &mut theme_mode, &mut cb, &mut consent, &mut sidebar, &mut desc, &mut tour, &mut tm, Some(&mut doc), &mut reagents, &mut assoc, &mut actions, vec![egui::Event::PointerMoved(at), press]);
        let _ = frame_consent(&ctx, &mut tab, &mut theme_mode, &mut cb, &mut consent, &mut sidebar, &mut desc, &mut tour, &mut tm, Some(&mut doc), &mut reagents, &mut assoc, &mut actions, vec![release]);
        assert!(consent, "ticking the box records the user's consent");
    }

}
