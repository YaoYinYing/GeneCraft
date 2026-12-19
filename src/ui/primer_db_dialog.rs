//! Primer Database dialog: a personal, persistent library of primers that can be reused across
//! documents (stored in `primers.tsv` in the user's configuration folder) and used to annotate
//! the active sequence with every database primer that binds in it.

use super::dialogs::{field_label, modal};
use super::theme;
use super::{Action, PrimerDbDraft};
use eframe::egui::{self, Align, Color32, Layout, RichText, ScrollArea, Sense, Stroke, Ui, Vec2};
use genecraft::i18n::{t, tf};
use genecraft::model::DnaDoc;
use genecraft::primer_db::{self, DbPrimer};

pub struct PrimerDbState {
    pub search: String,
    /// Id of the selected database entry, if any.
    pub selected: Option<u32>,
    /// "Add a primer" form is open.
    pub show_add: bool,
    pub name: String,
    pub sequence: String,
    pub label: String,
    pub note: String,
    pub error: String,
}

impl Default for PrimerDbState {
    fn default() -> Self {
        Self::new()
    }
}

impl PrimerDbState {
    pub fn new() -> Self {
        PrimerDbState {
            search: String::new(),
            selected: None,
            show_add: false,
            name: String::new(),
            sequence: String::new(),
            label: String::new(),
            note: String::new(),
            error: String::new(),
        }
    }

    pub fn selected_entry<'a>(&self, db: &'a [DbPrimer]) -> Option<&'a DbPrimer> {
        self.selected.and_then(|id| db.iter().find(|e| e.id == id))
    }

    /// Check the "Add a primer" form against the current database: the draft to store on
    /// success, or the (translated) message to show under the form.
    pub fn draft(&self, db: &[DbPrimer]) -> Result<PrimerDbDraft, String> {
        primer_db::validate(&self.name, &self.sequence).map_err(t)?;
        if let Some(existing) = primer_db::find_by_sequence(db, &self.sequence) {
            return Err(tf("This primer is already in the database as {}", &[&existing.name]));
        }
        Ok(PrimerDbDraft {
            name: self.name.trim().to_string(),
            sequence: primer_db::clean_primer_sequence(&self.sequence),
            label: self.label.trim().to_string(),
            note: self.note.trim().to_string(),
        })
    }

    /// Empty the form after a successful add.
    pub fn clear_form(&mut self) {
        self.name.clear();
        self.sequence.clear();
        self.label.clear();
        self.note.clear();
        self.error.clear();
        self.show_add = false;
    }
}

/// Detail pane for the selected entry: sequence, statistics, note, binding sites in the active
/// document, and the copy / delete buttons.
fn entry_details(ui: &mut Ui, e: &DbPrimer, doc: Option<&DnaDoc>, actions: &mut Vec<Action>) {
    ui.add(egui::Label::new(RichText::new(&e.name).font(theme::bold(15.0)).color(theme::TEXT())).truncate());
    ui.add_space(2.0);
    ui.horizontal_wrapped(|ui| {
        if !e.label.is_empty() {
            theme::badge(ui, &e.label, theme::ACCENT_SOFT(), theme::ACCENT_DARK());
        }
        ui.label(
            RichText::new(format!("{} nt · GC {:.1} % · Tm {:.1} °C", e.len(), e.gc(), e.tm()))
                .size(11.5)
                .color(theme::TEXT_MUTED()),
        );
    });
    ui.add_space(6.0);
    egui::Frame::NONE
        .fill(theme::BG_SOFT())
        .corner_radius(6)
        .inner_margin(egui::Margin::symmetric(8, 6))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.add(egui::Label::new(RichText::new(&e.sequence).font(theme::mono(12.0)).color(theme::TEXT())).wrap());
        });
    ui.add_space(6.0);
    if !e.note.is_empty() {
        ui.add(egui::Label::new(RichText::new(&e.note).size(12.0).color(theme::TEXT())).wrap());
        ui.add_space(3.0);
    }
    if !e.added.is_empty() {
        ui.label(RichText::new(tf("Added {}", &[&e.added])).size(10.5).color(theme::TEXT_FAINT()));
    }
    ui.add_space(6.0);
    if let Some(d) = doc {
        let bs = primer_db::entry_bindings(e, &d.seq, d.is_circular());
        if bs.is_empty() {
            ui.label(RichText::new(tf("Does not bind in {}", &[&d.display_name()])).size(11.5).color(theme::TEXT_MUTED()));
        } else {
            ui.label(
                RichText::new(tf("Binds {} site(s) in {}", &[&bs.len().to_string(), &d.display_name()]))
                    .font(theme::bold(11.5))
                    .color(theme::TEXT()),
            );
            for (bi, b) in bs.iter().enumerate().take(4) {
                let strand = if b.bound_strand == 1 { t("top strand, forward") } else { t("bottom strand, reverse") };
                ui.label(
                    RichText::new(format!("{}. {}–{}  ·  {}", bi + 1, b.start + 1, b.end.min(d.len()), strand))
                        .size(11.0)
                        .color(theme::TEXT_MUTED()),
                );
            }
            if bs.len() > 4 {
                ui.label(RichText::new(tf("… and {} more", &[&(bs.len() - 4).to_string()])).size(11.0).color(theme::TEXT_FAINT()));
            }
        }
    }
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        if theme::soft_button(ui, t("Copy sequence")).clicked() {
            actions.push(Action::CopyText { text: e.sequence.clone(), label: "primer sequence".to_string() });
        }
        if theme::soft_button(ui, t("Delete from Database")).clicked() {
            actions.push(Action::PrimerDbDelete(e.id));
        }
    });
}

#[allow(clippy::too_many_arguments)]
pub fn primer_db_dialog(
    ctx: &egui::Context,
    st: &mut PrimerDbState,
    db: &[DbPrimer],
    db_path: Option<&std::path::Path>,
    doc: Option<&DnaDoc>,
    actions: &mut Vec<Action>,
) -> bool {
    let mut closed = false;
    let (_, xclosed) = modal(ctx, "primer_db_dialog", t("Primer Database"), 900.0, |ui| {
        // ---- header: count + file, search ----
        ui.horizontal(|ui| {
            ui.label(RichText::new(tf("{} primers stored", &[&db.len().to_string()])).font(theme::bold(12.5)).color(theme::TEXT()));
            if let Some(p) = db_path {
                ui.add(egui::Label::new(RichText::new(format!("·  {}", p.display())).size(10.5).color(theme::TEXT_FAINT())).truncate());
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if theme::text_edit(ui, &mut st.search, t("Search primers…"), 220.0).changed() {
                    st.error.clear();
                }
            });
        });
        ui.add_space(6.0);

        let doc_hits = match doc {
            Some(d) => primer_db::bindings_in(db, &d.seq, d.is_circular()).len(),
            None => 0,
        };
        let doc_name = doc.map(|d| d.display_name()).unwrap_or_default();

        // ---- entry list + details ----
        let shown = primer_db::search_indices(db, &st.search);
        // keep a selection so the details pane always shows something
        if st.selected_entry(db).is_none() && !shown.is_empty() {
            st.selected = Some(db[shown[0]].id);
        }
        let mut new_sel: Option<u32> = None;
        ui.horizontal_top(|ui| {
            egui::Frame::NONE
                .fill(theme::BG_SOFT())
                .stroke(Stroke::new(1.0_f32, theme::BORDER_SOFT()))
                .corner_radius(8)
                .inner_margin(egui::Margin::symmetric(8, 8))
                .show(ui, |ui| {
                    ui.set_width(500.0);
                    ui.set_min_height(318.0);
                    // the frame sits in a horizontal row: lay the entries out top to bottom
                    ui.with_layout(Layout::top_down(Align::LEFT), |ui| {
                    ScrollArea::vertical().id_salt("primerdb_list").max_height(318.0).auto_shrink([false, false]).show(ui, |ui| {
                        if db.is_empty() {
                            ui.add_space(40.0);
                            ui.vertical_centered(|ui| {
                                ui.label(RichText::new(t("The primer database is empty.")).size(13.0).color(theme::TEXT_MUTED()));
                                ui.add_space(4.0);
                                ui.label(
                                    RichText::new(t(
                                        "Add a primer below, or right-click a primer in the Primers view and choose “Add to Primer Database”.",
                                    ))
                                    .size(11.5)
                                    .color(theme::TEXT_FAINT()),
                                );
                            });
                            ui.add_space(40.0);
                        } else if shown.is_empty() {
                            ui.add_space(24.0);
                            ui.vertical_centered(|ui| {
                                ui.label(RichText::new(t("No primer matches the search.")).size(12.5).color(theme::TEXT_MUTED()));
                            });
                            ui.add_space(24.0);
                        }
                        for &i in &shown {
                            let e = &db[i];
                            let sel = st.selected == Some(e.id);
                            let bg = if sel { theme::ACCENT_SOFT() } else { Color32::TRANSPARENT };
                            let row = egui::Frame::NONE
                                .fill(bg)
                                .inner_margin(egui::Margin::symmetric(6, 5))
                                .corner_radius(6)
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    ui.horizontal(|ui| {
                                        ui.label(RichText::new(&e.name).font(theme::bold(12.5)).color(theme::TEXT()));
                                        if !e.label.is_empty() {
                                            theme::badge(ui, &e.label, theme::ACCENT_SOFT(), theme::ACCENT_DARK());
                                        }
                                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                            ui.label(RichText::new(format!("{} nt · Tm {:.1} °C", e.len(), e.tm())).size(10.5).color(theme::TEXT_MUTED()));
                                        });
                                    });
                                    ui.add(egui::Label::new(RichText::new(&e.sequence).font(theme::mono(11.0)).color(theme::TEXT_MUTED())).truncate());
                                });
                            let rr = row.response.rect;
                            let click = ui.interact(rr, ui.id().with(("primerdb_row", e.id)), Sense::click());
                            if click.clicked() {
                                new_sel = Some(e.id);
                            }
                            if click.hovered() && !sel {
                                ui.painter().rect_stroke(rr, 6.0, Stroke::new(1.0_f32, theme::BORDER_SOFT()), egui::StrokeKind::Inside);
                            }
                        }
                    });
                    });
                });
            ui.add_space(10.0);
            ui.allocate_ui_with_layout(Vec2::new(ui.available_width(), 334.0), Layout::top_down(Align::LEFT), |ui| {
                ui.set_min_height(334.0);
                match st.selected_entry(db) {
                    Some(e) => entry_details(ui, e, doc, actions),
                    None => {
                        ui.add_space(10.0);
                        ui.label(RichText::new(t("Select a primer to see its details.")).size(12.0).color(theme::TEXT_FAINT()));
                    }
                }
            });
        });
        if let Some(id) = new_sel {
            st.selected = Some(id);
        }
        ui.add_space(8.0);

        // ---- add form ----
        if !st.show_add {
            if theme::soft_button(ui, t("+ Add Primer to Database…")).clicked() {
                st.show_add = true;
                st.error.clear();
            }
        } else {
            egui::Frame::NONE
                .fill(theme::BG_SOFT())
                .stroke(Stroke::new(1.0_f32, theme::BORDER_SOFT()))
                .corner_radius(8)
                .inner_margin(egui::Margin::symmetric(12, 10))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(RichText::new(t("Add a primer to the database")).font(theme::bold(12.5)).color(theme::TEXT()));
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        field_label(ui, t("Name"));
                        if theme::text_edit(ui, &mut st.name, t("e.g. GFP F"), 170.0).changed() {
                            st.error.clear();
                        }
                        ui.add_space(8.0);
                        field_label(ui, t("Label"));
                        if theme::text_edit(ui, &mut st.label, t("optional, e.g. Cloning"), 170.0).changed() {
                            st.error.clear();
                        }
                    });
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        field_label(ui, t("Sequence (5′→3′)"));
                        if theme::text_edit_mono(ui, &mut st.sequence, "ACGTACGT…", 430.0).changed() {
                            st.error.clear();
                        }
                    });
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        field_label(ui, t("Note"));
                        if theme::text_edit(ui, &mut st.note, t("optional"), 440.0).changed() {
                            st.error.clear();
                        }
                    });
                    let labs = primer_db::labels(db);
                    if !labs.is_empty() {
                        ui.add_space(4.0);
                        ui.horizontal_wrapped(|ui| {
                            ui.label(RichText::new(t("Existing labels:")).size(10.5).color(theme::TEXT_FAINT()));
                            for l in labs.iter().take(10) {
                                let btn = egui::Button::new(RichText::new(l).size(10.5).color(theme::ACCENT_DARK()))
                                    .fill(theme::ACCENT_SOFT())
                                    .stroke(Stroke::NONE)
                                    .corner_radius(9);
                                if ui.add(btn).clicked() {
                                    st.label = l.clone();
                                    st.error.clear();
                                }
                            }
                        });
                    }
                    ui.add_space(5.0);
                    if !st.error.is_empty() {
                        ui.label(RichText::new(&st.error).size(12.0).color(theme::RED()));
                        ui.add_space(3.0);
                    }
                    ui.horizontal(|ui| {
                        let clicked = theme::primary_button(ui, t("Add to Database")).clicked();
                        let seq_len = primer_db::clean_primer_sequence(&st.sequence).len();
                        ui.label(RichText::new(tf("{} nt", &[&seq_len.to_string()])).size(11.0).color(theme::TEXT_MUTED()));
                        if clicked {
                            match st.draft(db) {
                                Ok(d) => {
                                    actions.push(Action::PrimerDbAdd(d));
                                    st.clear_form();
                                }
                                Err(msg) => st.error = msg,
                            }
                        }
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if theme::soft_button(ui, t("Cancel")).clicked() {
                                st.clear_form();
                            }
                        });
                    });
                });
        }

        // ---- footer ----
        ui.add_space(8.0);
        theme::hline(ui, theme::BORDER_SOFT());
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if doc.is_some() {
                if doc_hits > 0 {
                    ui.label(
                        RichText::new(tf("{} database primer(s) bind in {}", &[&doc_hits.to_string(), &doc_name]))
                            .size(11.5)
                            .color(theme::TEXT()),
                    );
                } else {
                    ui.label(RichText::new(t("No database primer binds in the active document.")).size(11.5).color(theme::TEXT_FAINT()));
                }
            } else {
                ui.label(RichText::new(t("Open a document to annotate it with database primers.")).size(11.5).color(theme::TEXT_FAINT()));
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if theme::soft_button(ui, t("Close")).clicked() {
                    closed = true;
                }
                ui.add_space(6.0);
                let can = doc.is_some() && doc_hits > 0;
                if can {
                    let resp = theme::primary_button(ui, t("Annotate Sequence"));
                    if resp.clicked() {
                        actions.push(Action::PrimerDbAnnotate);
                    }
                } else {
                    let b = egui::Button::new(RichText::new(t("Annotate Sequence")).size(12.0).color(theme::TEXT_FAINT()))
                        .fill(theme::BG_SOFT())
                        .stroke(Stroke::new(1.0_f32, theme::BORDER_SOFT()))
                        .corner_radius(6);
                    ui.add_enabled(false, b).on_hover_text(t("Annotate Sequence adds every database primer that binds in the active document to its Primers."));
                }
            });
        });
    });
    !(closed || xclosed)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn db() -> Vec<DbPrimer> {
        vec![
            DbPrimer { id: 1, added: "2026-01-01 10:00".to_string(), ..DbPrimer::new(0, "GFP F", "ATGGTGAGCAAGGGCGAGGA", "Cloning", "5' end") },
            DbPrimer { id: 2, added: String::new(), ..DbPrimer::new(0, "GFP R", "TTACTTGTACAGCTCGTCCA", "qPCR", "") },
        ]
    }

    #[test]
    fn form_validation_duplicates_and_selection() {
        let db = db();
        let mut st = PrimerDbState::new();
        assert!(st.selected_entry(&db).is_none());

        // empty form
        assert_eq!(st.draft(&db).unwrap_err(), t("Enter a primer name."));
        st.name = "New primer".to_string();
        assert_eq!(st.draft(&db).unwrap_err(), t("Enter a primer sequence (A, C, G, T)."));
        st.sequence = "AC".to_string();
        assert_eq!(st.draft(&db).unwrap_err(), t("A primer needs at least 4 bases."));

        // a duplicate sequence (ignoring case and spaces) is refused
        st.sequence = "atggtgagcaagggcgagga".to_string();
        let err = st.draft(&db).unwrap_err();
        assert!(err.contains("GFP F"), "{}", err);

        // a new primer gives a cleaned draft
        st.name = "  New primer ".to_string();
        st.sequence = "acgt acgt acgt".to_string();
        st.label = " Test ".to_string();
        st.note = " note ".to_string();
        let d = st.draft(&db).unwrap();
        assert_eq!(d.name, "New primer");
        assert_eq!(d.sequence, "ACGTACGTACGT");
        assert_eq!(d.label, "Test");
        assert_eq!(d.note, "note");

        st.selected = Some(2);
        assert_eq!(st.selected_entry(&db).map(|e| e.name.as_str()), Some("GFP R"));
        st.selected = Some(99);
        assert!(st.selected_entry(&db).is_none());

        st.error = "boom".to_string();
        st.clear_form();
        assert!(!st.show_add && st.name.is_empty() && st.sequence.is_empty() && st.error.is_empty());
    }
}
