//! Common Feature Database dialog: browse the built-in common-feature database and keep your
//! own entries (`my_common_features.json`), which Detect Common Features searches after the
//! built-in ones.

use super::dialogs::{field_label, modal};
use super::theme;
use super::Action;
use eframe::egui::{self, RichText, Sense, Stroke, Ui, Vec2};
use genecraft::features_db::{self, DbFeature, PersonalFeatureDb};
use genecraft::i18n::{t, tf};
use genecraft::model;

pub struct FeatureDbState {
    pub query: String,
    /// Selected entry: index into the combined list (built-in entries first, then the user's).
    pub selected: Option<usize>,
    // New-feature form
    pub name: String,
    pub ftype: String,
    /// 1 forward, 2 reverse.
    pub dir: u8,
    pub seq: String,
    pub note: String,
    pub message: String,
    pub message_err: bool,
}

impl FeatureDbState {
    pub fn new() -> Self {
        FeatureDbState {
            query: String::new(),
            selected: None,
            name: String::new(),
            ftype: "misc_feature".to_string(),
            dir: 1,
            seq: String::new(),
            note: String::new(),
            message: String::new(),
            message_err: false,
        }
    }
}

/// Sequence or translation wrapped to `per_line` characters a line.
fn wrap_seq(seq: &[u8], per_line: usize) -> String {
    seq.chunks(per_line).map(|c| String::from_utf8_lossy(c).to_string()).collect::<Vec<_>>().join("\n")
}

fn swatch(ui: &mut Ui, color: &str) {
    let (sw, _) = ui.allocate_exact_size(Vec2::splat(12.0), Sense::hover());
    ui.painter().rect_filled(sw, 3.0, theme::cb(model::parse_hex_color(color)));
    ui.painter().rect_stroke(sw, 3.0, Stroke::new(1.0_f32, theme::lit(0x70, 0x7b, 0x89)), egui::StrokeKind::Inside);
}

pub fn feature_db_dialog(ctx: &egui::Context, st: &mut FeatureDbState, db: &mut PersonalFeatureDb, _actions: &mut Vec<Action>) -> bool {
    let mut closed = false;
    let (_, xclosed) = modal(ctx, "feature_db_dialog", t("Common Feature Database"), 820.0, |ui| {
        let mut add_clicked = false;
        let mut remove_clicked = false;
        {
            let builtin = features_db::db();
            let all: Vec<(&DbFeature, bool)> = builtin.iter().map(|f| (f, false)).chain(db.items.iter().map(|f| (f, true))).collect();
            ui.horizontal(|ui| {
                field_label(ui, t("Search"));
                theme::text_edit(ui, &mut st.query, t("name, type or note"), 250.0);
                ui.add_space(8.0);
                ui.label(RichText::new(tf("{} built-in · {} of your own", &[&builtin.len().to_string(), &db.items.len().to_string()])).size(11.0).color(theme::TEXT_FAINT()));
            });
            if db.load_failed {
                ui.add(
                    egui::Label::new(
                        RichText::new(tf("The feature file could not be loaded: {}", &[db.error.as_deref().unwrap_or("")]))
                            .size(11.5)
                            .color(theme::AMBER()),
                    )
                    .wrap(),
                );
            }
            ui.add_space(6.0);
            let q = st.query.trim().to_lowercase();
            let matches: Vec<usize> = all
                .iter()
                .enumerate()
                .filter(|(_, (f, _))| q.is_empty() || f.name.to_lowercase().contains(&q) || f.ftype.to_lowercase().contains(&q) || f.note.to_lowercase().contains(&q))
                .map(|(i, _)| i)
                .collect();
            ui.horizontal_top(|ui| {
                // ---- left: the list ----
                egui::Frame::NONE.fill(theme::BG_SOFT()).stroke(Stroke::new(1.0_f32, theme::BORDER_SOFT())).corner_radius(7).show(ui, |ui| {
                    ui.set_width(380.0);
                    // the frame inherits the horizontal layout of the two columns: lay the list out top-down
                    ui.with_layout(egui::Layout::top_down(egui::Align::LEFT), |ui| {
                    egui::ScrollArea::vertical().id_salt("feature_db_list").max_height(330.0).auto_shrink([false, false]).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        if matches.is_empty() {
                            ui.add_space(6.0);
                            ui.label(RichText::new(t("No feature matches the search.")).size(11.5).color(theme::TEXT_MUTED()));
                        }
                        for &idx in &matches {
                            let (f, mine) = all[idx];
                            let sel = st.selected == Some(idx);
                            let bg = if sel { theme::ACCENT_SOFT() } else { theme::BG_SOFT() };
                            let resp = egui::Frame::NONE
                                .fill(bg)
                                .inner_margin(egui::Margin::symmetric(8, 5))
                                .corner_radius(5)
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    ui.horizontal(|ui| {
                                        swatch(ui, &f.color);
                                        ui.add(egui::Label::new(RichText::new(&f.name).font(theme::bold(12.0)).color(theme::TEXT())).truncate());
                                        if mine {
                                            theme::badge(ui, t("Mine"), theme::ACCENT_SOFT(), theme::ACCENT_DARK());
                                        }
                                        theme::right_row(ui, |ui| {
                                            ui.label(RichText::new(format!("{} bp", f.seq.len())).size(10.5).color(theme::TEXT_MUTED()));
                                            theme::badge(ui, &f.ftype, theme::lit(0xea, 0xef, 0xf5), theme::lit(0x3d, 0x4a, 0x5c));
                                        });
                                    });
                                })
                                .response;
                            let resp = ui.interact(resp.rect, ui.id().with(("fdb_row", idx)), Sense::click());
                            if resp.clicked() {
                                st.selected = Some(idx);
                            }
                        }
                    });
                    });
                });
                ui.add_space(10.0);
                // ---- right: the selected entry ----
                ui.vertical(|ui| {
                    ui.set_width(ui.available_width());
                    match st.selected.and_then(|i| all.get(i).copied()) {
                        Some((f, mine)) => {
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(&f.name).font(theme::bold(14.5)).color(theme::TEXT()));
                                if mine {
                                    theme::badge(ui, t("Mine"), theme::ACCENT_SOFT(), theme::ACCENT_DARK());
                                }
                            });
                            ui.horizontal(|ui| {
                                theme::badge(ui, &f.ftype, theme::lit(0xea, 0xef, 0xf5), theme::lit(0x3d, 0x4a, 0x5c));
                                ui.label(RichText::new(if f.dir == 2 { "←" } else { "→" }).font(theme::bold(13.0)).color(if f.dir == 2 { theme::RED() } else { theme::GREEN() }));
                                ui.label(RichText::new(format!("{} bp", f.seq.len())).monospace().size(11.5).color(theme::TEXT_MUTED()));
                                ui.label(RichText::new(&f.color).monospace().size(11.0).color(theme::TEXT_FAINT()));
                            });
                            if !f.note.is_empty() {
                                ui.add_space(2.0);
                                ui.add(egui::Label::new(RichText::new(&f.note).size(11.5).color(theme::TEXT_MUTED())).wrap());
                            }
                            if !f.translation.is_empty() {
                                ui.add_space(4.0);
                                ui.label(RichText::new(t("Translation")).size(11.0).color(theme::TEXT_MUTED()));
                                ui.label(RichText::new(wrap_seq(f.translation.as_bytes(), 54)).monospace().size(10.5).color(theme::TEXT()));
                            }
                            ui.add_space(4.0);
                            ui.label(RichText::new(t("Sequence")).size(11.0).color(theme::TEXT_MUTED()));
                            egui::ScrollArea::vertical().id_salt("feature_db_seq").max_height(120.0).auto_shrink([false, true]).show(ui, |ui| {
                                ui.label(RichText::new(wrap_seq(&f.seq, 54)).monospace().size(10.5).color(theme::TEXT()));
                            });
                            if mine {
                                ui.add_space(4.0);
                                if theme::soft_button(ui, t("Remove")).clicked() {
                                    remove_clicked = true;
                                }
                            }
                        }
                        None => {
                            ui.label(RichText::new(t("Select a feature to see its sequence and note.")).size(12.0).color(theme::TEXT_MUTED()));
                        }
                    }
                });
            });
        }
        if remove_clicked {
            let nb = features_db::db().len();
            if let Some(i) = st.selected {
                if i >= nb {
                    let name = db.items[i - nb].name.clone();
                    if db.remove(i - nb) {
                        st.message = tf("Feature “{}” removed", &[&name]);
                        st.message_err = false;
                        st.selected = None;
                    } else {
                        st.message = t("The feature file could not be saved.").to_string();
                        st.message_err = true;
                    }
                }
            }
        }
        ui.add_space(8.0);
        theme::hline(ui, theme::BORDER_SOFT());
        ui.add_space(6.0);
        // ---- add form: your own feature ----
        ui.horizontal(|ui| {
            field_label(ui, t("Name"));
            theme::text_edit(ui, &mut st.name, t("e.g. my terminator"), 140.0);
            ui.add_space(8.0);
            field_label(ui, t("Type"));
            egui::ComboBox::from_id_salt("fdb_type")
                .width(130.0)
                .selected_text(RichText::new(st.ftype.clone()).size(12.0))
                .show_ui(ui, |ui| {
                    for ty in model::FEATURE_TYPES {
                        ui.selectable_value(&mut st.ftype, ty.to_string(), RichText::new(*ty).size(12.0));
                    }
                });
            ui.add_space(8.0);
            field_label(ui, t("Orientation"));
            egui::ComboBox::from_id_salt("fdb_dir")
                .width(96.0)
                .selected_text(RichText::new(format!("{} {}", if st.dir == 2 { "←" } else { "→" }, if st.dir == 2 { t("Reverse") } else { t("Forward") })).size(12.0))
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut st.dir, 1u8, RichText::new(format!("→ {}", t("Forward"))).size(12.0));
                    ui.selectable_value(&mut st.dir, 2u8, RichText::new(format!("← {}", t("Reverse"))).size(12.0));
                });
        });
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            field_label(ui, t("Sequence (A, C, G, T)"));
            theme::text_edit(ui, &mut st.seq, "ACGT…", 330.0);
            ui.add_space(8.0);
            field_label(ui, t("Note"));
            theme::text_edit(ui, &mut st.note, "", 140.0);
            ui.add_space(8.0);
            if theme::soft_button(ui, t("Add")).clicked() {
                add_clicked = true;
            }
        });
        if add_clicked {
            match db.add(&st.name, &st.ftype, st.dir, &st.seq, &st.note) {
                Ok(()) => {
                    let name = st.name.trim().to_string();
                    st.name.clear();
                    st.seq.clear();
                    st.note.clear();
                    st.selected = Some(features_db::db().len() + db.items.len() - 1);
                    st.message = tf("Feature “{}” saved", &[&name]);
                    st.message_err = false;
                }
                Err(e) => {
                    st.message = t(e).to_string();
                    st.message_err = true;
                }
            }
        }
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if !st.message.is_empty() {
                let color = if st.message_err { theme::RED() } else { theme::GREEN() };
                ui.add(egui::Label::new(RichText::new(&st.message).size(11.5).color(color)).wrap());
            }
            theme::right_row(ui, |ui| {
                if theme::primary_button(ui, t("Close")).clicked() {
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

    fn frame_ev(ctx: &egui::Context, st: &mut FeatureDbState, db: &mut PersonalFeatureDb, events: Vec<egui::Event>) -> egui::FullOutput {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::Vec2::new(1280.0, 900.0))),
            events,
            ..Default::default()
        };
        ctx.run(input, |ctx| {
            let mut actions: Vec<Action> = Vec::new();
            let _ = feature_db_dialog(ctx, st, db, &mut actions);
        })
    }

    fn frame(ctx: &egui::Context, st: &mut FeatureDbState, db: &mut PersonalFeatureDb) -> egui::FullOutput {
        let _ = frame_ev(ctx, st, db, Vec::new());
        frame_ev(ctx, st, db, Vec::new())
    }

    fn click(ctx: &egui::Context, st: &mut FeatureDbState, db: &mut PersonalFeatureDb, pos: egui::Pos2) {
        let _ = frame_ev(ctx, st, db, vec![egui::Event::PointerMoved(pos), egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed: true, modifiers: egui::Modifiers::NONE }]);
        let _ = frame_ev(ctx, st, db, vec![egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed: false, modifiers: egui::Modifiers::NONE }]);
    }

    fn temp_db(tag: &str) -> PersonalFeatureDb {
        let mut p = std::env::temp_dir();
        p.push(format!("genecraft_fdb_dialog_{}_{}.json", std::process::id(), tag));
        let _ = std::fs::remove_file(&p);
        PersonalFeatureDb::load(p)
    }

    #[test]
    fn the_dialog_lists_the_database_filters_it_and_shows_details() {
        let ctx = test_ctx();
        let mut st = FeatureDbState::new();
        let mut db = temp_db("list");
        let nb = features_db::db().len();
        let out = frame(&ctx, &mut st, &mut db);
        let all = texts(&out.shapes);
        for want in ["Common Feature Database", "Search", format!("{} built-in · 0 of your own", nb).as_str(), "araC", "P15A ori", "M13 ori"] {
            assert!(all.iter().any(|t| t == want), "{} in {:?}", want, all);
        }
        assert!(all.iter().any(|t| t == "Select a feature to see its sequence and note."), "{:?}", all);
        // select araC (2nd built-in entry): its type, colour, length, note, translation and sequence appear
        let arac = features_db::db().iter().position(|f| f.name == "araC").unwrap();
        st.selected = Some(arac);
        let all = texts(&frame(&ctx, &mut st, &mut db).shapes);
        for want in ["araC", "CDS", "879 bp", "#f59e0b", "Translation", "Sequence"] {
            assert!(all.iter().any(|t| t == want), "{} in {:?}", want, all);
        }
        assert!(all.iter().any(|t| t.starts_with("TTATGACAACTTGACGGCTACATCATTCACTTTT")), "the sequence is shown: {:?}", all.iter().filter(|t| t.len() > 40).collect::<Vec<_>>());
        assert!(all.iter().any(|t| t.contains("araC regulator of the arabinose")), "{:?}", all);
        // no Remove button for a built-in entry
        assert!(!all.iter().any(|t| t == "Remove"), "built-in entries cannot be removed");
        // filter by name / type / note
        st.selected = None;
        st.query = "m13".into();
        let all = texts(&frame(&ctx, &mut st, &mut db).shapes);
        assert!(all.iter().any(|t| t == "M13 ori"), "{:?}", all);
        assert!(!all.iter().any(|t| t == "araC"), "filtered out: {:?}", all);
        st.query = "terminator".into();
        let all = texts(&frame(&ctx, &mut st, &mut db).shapes);
        assert!(all.iter().any(|t| t == "rrnB T1/T2 terminator"), "{:?}", all);
        st.query = "no such thing".into();
        let all = texts(&frame(&ctx, &mut st, &mut db).shapes);
        assert!(all.iter().any(|t| t == "No feature matches the search."), "{:?}", all);
        let _ = std::fs::remove_file(&db.path);
    }

    #[test]
    fn the_add_form_registers_a_user_feature_removes_it_and_reports_errors() {
        let ctx = test_ctx();
        let mut st = FeatureDbState::new();
        let mut db = temp_db("add");
        let nb = features_db::db().len();
        let _ = frame(&ctx, &mut st, &mut db);
        // fill the form and click Add
        st.name = "my element".into();
        st.ftype = "terminator".into();
        st.dir = 2;
        st.seq = "ACGTACGTAC GTACGTACGT".into();
        st.note = "from pBAD30".into();
        let out = frame(&ctx, &mut st, &mut db);
        let r = text_rect(&out.shapes, "Add").expect("the Add button is drawn");
        click(&ctx, &mut st, &mut db, r.center());
        let out = frame(&ctx, &mut st, &mut db);
        let all = texts(&out.shapes);
        assert_eq!(db.items.len(), 1, "{:?}", all);
        assert_eq!(db.items[0].dir, 2);
        assert_eq!(db.items[0].seq, b"ACGTACGTACGTACGTACGT".to_vec());
        assert!(all.iter().any(|t| t == "my element"), "the new entry is listed: {:?}", all);
        assert!(all.iter().any(|t| t == "Mine"), "{:?}", all);
        assert!(all.iter().any(|t| t == "Feature “my element” saved"), "{:?}", all);
        assert!(all.iter().any(|t| t == "20 bp"), "its length in the list: {:?}", all);
        assert_eq!(st.selected, Some(nb), "the new entry is selected");
        assert_eq!(st.name, "", "the form is cleared");
        assert!(all.iter().any(|t| t == "Remove"), "user entries can be removed: {:?}", all);
        assert!(std::fs::read_to_string(&db.path).unwrap().contains("\"my element\""));
        // a duplicate name is refused with the reason
        st.name = "araC".into();
        st.seq = "ACGTACGTACGTACGTACGT".into();
        let out = frame(&ctx, &mut st, &mut db);
        let r = text_rect(&out.shapes, "Add").expect("the Add button is drawn");
        click(&ctx, &mut st, &mut db, r.center());
        let all = texts(&frame(&ctx, &mut st, &mut db).shapes);
        assert!(all.iter().any(|t| t == "A feature with this name already exists."), "{:?}", all);
        assert_eq!(db.items.len(), 1);
        // remove the user feature again
        st.name.clear();
        let out = frame(&ctx, &mut st, &mut db);
        let r = text_rect(&out.shapes, "Remove").expect("the Remove button is drawn");
        click(&ctx, &mut st, &mut db, r.center());
        let all = texts(&frame(&ctx, &mut st, &mut db).shapes);
        assert!(db.items.is_empty(), "{:?}", all);
        assert!(all.iter().any(|t| t == "Feature “my element” removed"), "{:?}", all);
        assert!(all.iter().any(|t| t == format!("{} built-in · 0 of your own", nb).as_str()), "{:?}", all);
        let _ = std::fs::remove_file(&db.path);
    }
}
