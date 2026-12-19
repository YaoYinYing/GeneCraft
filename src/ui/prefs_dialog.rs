//! Preferences dialog (Edit → Preferences…): all application and document display settings in
//! one place — appearance, language, panels, map and sequence options, and the guided tour.

use super::dialogs::modal_icon;
use super::icons::Icon;
use super::theme;
use super::Action;
use eframe::egui::{self, Align, Layout, Ui};
use genecraft::i18n::{self, t as tr, Lang};
use genecraft::model::DnaDoc;

fn choice(ui: &mut Ui, label: &str, selected: bool) -> bool {
    ui.add(egui::Button::new(egui::RichText::new(label).size(12.0)).selected(selected)).clicked()
}

fn section(ui: &mut Ui, title: &'static str) {
    ui.add_space(9.0);
    ui.label(egui::RichText::new(tr(title)).font(theme::bold(12.0)).color(theme::TEXT()));
    ui.add_space(2.0);
}

#[allow(clippy::too_many_arguments)]
pub fn prefs_dialog(
    ctx: &egui::Context,
    theme_mode: &mut theme::ThemeMode,
    show_sidebar: &mut bool,
    show_desc_panel: &mut bool,
    tour_on_start: &mut bool,
    doc: Option<&mut DnaDoc>,
    actions: &mut Vec<Action>,
) -> bool {
    let mut doc = doc;
    let mut closed = false;
    let (_, xclosed) = modal_icon(ctx, "prefs_dialog", Some(Icon::Prefs), tr("Preferences"), 620.0, |ui| {
        // ---- Appearance ----
        section(ui, "Appearance");
        ui.horizontal(|ui| {
            for m in [theme::ThemeMode::System, theme::ThemeMode::Light, theme::ThemeMode::Dark] {
                if choice(ui, tr(m.label()), *theme_mode == m) {
                    *theme_mode = m;
                }
            }
        });
        // ---- Language ----
        section(ui, "Language");
        ui.horizontal(|ui| {
            let cur = i18n::lang();
            for l in Lang::ALL {
                if choice(ui, l.native_name(), cur == l) {
                    i18n::set_lang(l);
                    ui.ctx().request_repaint();
                }
            }
        });
        // ---- Panels ----
        section(ui, "Panels");
        ui.horizontal(|ui| {
            ui.checkbox(show_sidebar, tr("Project Panel"));
            ui.add_space(14.0);
            ui.checkbox(show_desc_panel, tr("Description Panel"));
        });
        // ---- Document display options ----
        section(ui, "Map view");
        if let Some(d) = doc.as_deref_mut() {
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
            section(ui, "Sequence view");
            ui.horizontal(|ui| {
                ui.checkbox(&mut d.seq_show_rc, tr("Show Reverse Complement (Sequence View)"));
                ui.add_space(14.0);
                ui.checkbox(&mut d.seq_show_all_sites, tr("Show All Sites in Sequence View"));
            });
        } else {
            ui.label(egui::RichText::new(tr("Open a document to change its map and sequence options.")).size(11.5).color(theme::TEXT_FAINT()));
            section(ui, "Sequence view");
            ui.label(egui::RichText::new(tr("Open a document to change its map and sequence options.")).size(11.5).color(theme::TEXT_FAINT()));
        }
        // ---- Guided tour ----
        section(ui, "Tour");
        ui.horizontal(|ui| {
            ui.checkbox(tour_on_start, tr("Show the quick tour on startup"));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if theme::soft_button(ui, tr("Start the Tour")).clicked() {
                    actions.push(Action::StartTour);
                    closed = true;
                }
                ui.label(egui::RichText::new(tr("A guided tour of the main window.")).size(11.5).color(theme::TEXT_MUTED()));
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
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if theme::primary_button(ui, tr("Close")).clicked() {
                    closed = true;
                }
            });
        });
    });
    !(closed || xclosed)
}
