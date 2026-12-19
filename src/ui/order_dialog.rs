//! Primer order sheet dialog: pick primers from the active document and the primer database,
//! then export them into a registered `.xlsx` order template (or the built-in order sheet).

use super::dialogs::{field_label, modal};
use super::theme;
use super::{Action};
use eframe::egui::{self, Align, Color32, Layout, Stroke, Ui, Vec2};
use genecraft::i18n::{t, tf};
use genecraft::model::DnaDoc;
use genecraft::primer_db::DbPrimer;
use genecraft::xlsx::{self, OrderPrimer};

pub struct OrderState {
    /// Registered template file (remembered in the settings).
    pub template_path: Option<String>,
    /// Loaded template workbook (None → built-in order sheet).
    pub template_bytes: Option<Vec<u8>>,
    pub template_placeholders: Vec<String>,
    pub template_error: Option<String>,
    /// IDs of picked primers of the active document.
    pub picked_doc: Vec<u32>,
    /// IDs of picked primers from the primer database.
    pub picked_db: Vec<u32>,
    pub error: Option<String>,
    pub last_export: Option<String>,
}

impl OrderState {
    pub fn new(template_path: Option<String>) -> Self {
        let mut st = OrderState {
            template_path: None,
            template_bytes: None,
            template_placeholders: Vec::new(),
            template_error: None,
            picked_doc: Vec::new(),
            picked_db: Vec::new(),
            error: None,
            last_export: None,
        };
        if let Some(p) = template_path {
            st.template_path = Some(p.clone());
            st.load_template(&p);
        }
        st
    }

    /// Read and check a template workbook. On failure the reason is kept in `template_error`.
    pub fn load_template(&mut self, path: &str) {
        self.template_bytes = None;
        self.template_placeholders.clear();
        self.template_error = None;
        let bytes = match std::fs::read(path) {
            Ok(b) => b,
            Err(e) => {
                self.template_error = Some(tf("Could not read the template {}: {}", &[path, &e.to_string()]));
                return;
            }
        };
        match xlsx::template_placeholders(&bytes) {
            Ok(ph) if ph.is_empty() => {
                self.template_error = Some(t("The workbook has no placeholder row — put placeholders such as {{primer_name}} and {{primer_seq}} into the cells of one row.").to_string());
            }
            Ok(ph) => {
                self.template_placeholders = ph;
                self.template_bytes = Some(bytes);
            }
            Err(e) => {
                self.template_error = Some(e);
            }
        }
    }

    pub fn clear_template(&mut self) {
        self.template_path = None;
        self.template_bytes = None;
        self.template_placeholders.clear();
        self.template_error = None;
    }

    /// The primer rows that will be exported: picked document primers first, then database primers.
    pub fn rows(&self, doc: Option<&DnaDoc>, db: &[DbPrimer]) -> Vec<OrderPrimer> {
        let mut rows: Vec<OrderPrimer> = Vec::new();
        if let Some(doc) = doc {
            for p in &doc.primers {
                if !self.picked_doc.contains(&p.id) {
                    continue;
                }
                let seq = p.sequence.to_ascii_uppercase();
                rows.push(OrderPrimer {
                    id: format!("P{}", rows.len() + 1),
                    name: p.name.clone(),
                    length: seq.len(),
                    tm: genecraft::sequtil::tm_default(seq.as_bytes()),
                    gc: genecraft::sequtil::gc_content(seq.as_bytes()),
                    seq,
                    description: p.description.clone(),
                    date_added: p.date_added.clone(),
                    template: doc.display_name(),
                });
            }
        }
        for e in db {
            if !self.picked_db.contains(&e.id) {
                continue;
            }
            let seq = e.sequence.to_ascii_uppercase();
            let desc = if e.note.trim().is_empty() { e.label.clone() } else { e.note.clone() };
            rows.push(OrderPrimer {
                id: format!("P{}", rows.len() + 1),
                name: e.name.clone(),
                length: seq.len(),
                tm: genecraft::sequtil::tm_default(seq.as_bytes()),
                gc: genecraft::sequtil::gc_content(seq.as_bytes()),
                seq,
                description: desc,
                date_added: e.added.clone(),
                template: t("Primer Database").to_string(),
            });
        }
        rows
    }
}

const PLACEHOLDER_HELP: &[(&str, &str)] = &[
    ("{{id}}", "row id (P1, P2, …)"),
    ("{{primer_name}}", "primer name"),
    ("{{primer_seq}}", "sequence 5' → 3'"),
    ("{{length}}", "length in nt"),
    ("{{tm}}", "melting temperature (°C)"),
    ("{{gc}}", "GC content (%)"),
    ("{{description}}", "notes / description"),
    ("{{date_added}}", "date the primer was added"),
    ("{{template}}", "document the primer came from"),
];

fn primer_row(ui: &mut Ui, checked: bool, name: &str, seq: &str, extra: &str) -> bool {
    let mut on = checked;
    ui.horizontal(|ui| {
        let resp = ui.checkbox(&mut on, egui::RichText::new(name).size(11.5).color(theme::TEXT()));
        ui.label(egui::RichText::new(seq).font(theme::mono(10.5)).color(theme::TEXT_MUTED()));
        ui.label(egui::RichText::new(extra).size(10.5).color(theme::TEXT_FAINT()));
        let _ = resp;
    });
    on != checked
}

pub fn order_dialog(ctx: &egui::Context, st: &mut OrderState, doc: Option<&DnaDoc>, db: &[DbPrimer], actions: &mut Vec<Action>) -> bool {
    let mut closed = false;
    let (_, xclosed) = modal(ctx, "primer_order_dialog", t("Primer Order Sheet (XLSX)"), 860.0, |ui| {
        // ---- template ----
        egui::Frame::NONE.fill(theme::BG_SOFT()).stroke(Stroke::new(1.0, theme::BORDER_SOFT())).corner_radius(8).inner_margin(egui::Margin::symmetric(10, 8)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            field_label(ui, t("Order template (.xlsx)"));
            ui.horizontal(|ui| {
                let text = match (&st.template_path, st.template_bytes.is_some()) {
                    (Some(p), true) => p.clone(),
                    (Some(p), false) => format!("{}  ({})", p, t("invalid")),
                    (None, _) => t("Built-in order sheet (no template registered)").to_string(),
                };
                let col = if st.template_error.is_some() { theme::RED() } else { theme::TEXT() };
                egui::Frame::NONE.fill(theme::lit(255, 255, 255)).stroke(Stroke::new(1.0, theme::BORDER())).corner_radius(5).inner_margin(egui::Margin::symmetric(8, 4)).show(ui, |ui| {
                    ui.set_width(430.0);
                    ui.add(egui::Label::new(egui::RichText::new(text).font(theme::mono(10.5)).color(col)).truncate());
                });
                if theme::soft_button(ui, t("Register Template…")).clicked() {
                    actions.push(Action::PickOrderTemplate);
                }
                if st.template_path.is_some() && theme::soft_button(ui, t("Use Built-in")).clicked() {
                    actions.push(Action::ClearOrderTemplate);
                }
                if theme::soft_button(ui, t("Save Starter Template…")).clicked() {
                    actions.push(Action::ExportOrderTemplateXlsx);
                }
            });
            if let Some(e) = &st.template_error {
                ui.add(egui::Label::new(egui::RichText::new(e).size(11.5).color(theme::RED())).wrap());
            }
            ui.add_space(3.0);
            let used: Vec<String> = if st.template_bytes.is_some() { st.template_placeholders.iter().map(|k| format!("{{{{{}}}}}", k)).collect() } else { Vec::new() };
            if !used.is_empty() {
                ui.add(egui::Label::new(egui::RichText::new(tf("Placeholders in this template: {}", &[&used.join(", ")])).size(11.0).color(theme::GREEN())).wrap());
            }
            ui.add(
                egui::Label::new(
                    egui::RichText::new(t(
                        "Register any .xlsx workbook whose first sheet has a row containing placeholders such as {{primer_name}} and {{primer_seq}}. That row is repeated once per chosen primer with the values filled in; all other rows, headers and formulas are kept.",
                    ))
                    .size(11.0)
                    .color(theme::TEXT_MUTED()),
                )
                .wrap(),
            );
            ui.add_space(3.0);
            let legend: Vec<String> = PLACEHOLDER_HELP.iter().map(|(k, v)| format!("{} {}", k, t(v))).collect();
            ui.add(egui::Label::new(egui::RichText::new(legend.join("  ·  ")).size(10.5).color(theme::TEXT_MUTED())).wrap());
        });
        ui.add_space(8.0);
        // ---- primer lists ----
        let mut toggle_doc: Vec<(u32, bool)> = Vec::new();
        let mut toggle_db: Vec<(u32, bool)> = Vec::new();
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width(400.0);
                let title = match doc {
                    Some(d) => tf("Primers in {} ({})", &[&d.display_name(), &doc.map(|d| d.primers.len()).unwrap_or(0).to_string()]),
                    None => t("Primers in the open document").to_string(),
                };
                field_label(ui, &title);
                egui::Frame::NONE.fill(theme::BG_SOFT()).stroke(Stroke::new(1.0, theme::BORDER_SOFT())).corner_radius(6).inner_margin(egui::Margin::symmetric(8, 6)).show(ui, |ui| {
                    ui.set_width(380.0);
                    egui::ScrollArea::vertical().id_salt("order_doc_primers").max_height(230.0).auto_shrink([false, false]).show(ui, |ui| {
                        let empty = doc.map(|d| d.primers.is_empty()).unwrap_or(true);
                        if empty {
                            ui.label(egui::RichText::new(t("The active document has no primers.")).size(11.5).color(theme::TEXT_FAINT()));
                        }
                        if let Some(d) = doc {
                            for p in &d.primers {
                                let checked = st.picked_doc.contains(&p.id);
                                let tm = genecraft::sequtil::tm_default(p.sequence.as_bytes());
                                if primer_row(ui, checked, &p.name, &p.sequence, &format!("{:.1} °C", tm)) {
                                    toggle_doc.push((p.id, !checked));
                                }
                            }
                        }
                    });
                });
            });
            ui.add_space(10.0);
            ui.vertical(|ui| {
                ui.set_width(400.0);
                field_label(ui, &tf("Primer Database ({})", &[&db.len().to_string()]));
                egui::Frame::NONE.fill(theme::BG_SOFT()).stroke(Stroke::new(1.0, theme::BORDER_SOFT())).corner_radius(6).inner_margin(egui::Margin::symmetric(8, 6)).show(ui, |ui| {
                    ui.set_width(380.0);
                    egui::ScrollArea::vertical().id_salt("order_db_primers").max_height(230.0).auto_shrink([false, false]).show(ui, |ui| {
                        if db.is_empty() {
                            ui.label(egui::RichText::new(t("The Primer Database is empty.")).size(11.5).color(theme::TEXT_FAINT()));
                        }
                        for e in db {
                            let checked = st.picked_db.contains(&e.id);
                            let tm = genecraft::sequtil::tm_default(e.sequence.as_bytes());
                            if primer_row(ui, checked, &e.name, &e.sequence, &format!("{:.1} °C", tm)) {
                                toggle_db.push((e.id, !checked));
                            }
                        }
                    });
                });
            });
        });
        for (id, on) in toggle_doc {
            if on {
                if !st.picked_doc.contains(&id) {
                    st.picked_doc.push(id);
                }
            } else {
                st.picked_doc.retain(|x| *x != id);
            }
        }
        for (id, on) in toggle_db {
            if on {
                if !st.picked_db.contains(&id) {
                    st.picked_db.push(id);
                }
            } else {
                st.picked_db.retain(|x| *x != id);
            }
        }
        let rows = st.rows(doc, db);
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if theme::soft_button(ui, t("Select All")).clicked() {
                if let Some(d) = doc {
                    for p in &d.primers {
                        if !st.picked_doc.contains(&p.id) {
                            st.picked_doc.push(p.id);
                        }
                    }
                }
                for e in db {
                    if !st.picked_db.contains(&e.id) {
                        st.picked_db.push(e.id);
                    }
                }
            }
            if theme::soft_button(ui, t("Clear")).clicked() {
                st.picked_doc.clear();
                st.picked_db.clear();
            }
            ui.add_space(8.0);
            ui.label(
                egui::RichText::new(tf("{} primer(s) selected · exported as {} row(s)", &[&(st.picked_doc.len() + st.picked_db.len()).to_string(), &rows.len().to_string()]))
                    .size(11.5)
                    .color(if rows.is_empty() { theme::TEXT_MUTED() } else { theme::TEXT() }),
            );
        });
        if let Some(e) = &st.error {
            ui.add_space(4.0);
            ui.add(egui::Label::new(egui::RichText::new(e).size(11.5).color(theme::RED())).wrap());
        }
        if let Some(p) = &st.last_export {
            ui.add_space(4.0);
            ui.add(egui::Label::new(egui::RichText::new(tf("Exported to {}", &[p])).size(11.5).color(theme::GREEN())).wrap());
        }
        ui.add_space(8.0);
        theme::hline(ui, theme::BORDER_SOFT());
        ui.add_space(6.0);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let ready = !rows.is_empty() && st.template_error.is_none();
            let btn = egui::Button::new(egui::RichText::new(t("Export XLSX…")).color(Color32::WHITE).font(theme::bold(12.5)))
                .fill(if ready { theme::ACCENT() } else { theme::lit(0xb9, 0xc6, 0xd6) })
                .stroke(Stroke::new(1.0, if ready { theme::ACCENT_DARK() } else { theme::lit(0xb9, 0xc6, 0xd6) }))
                .corner_radius(6)
                .min_size(Vec2::new(120.0, 28.0));
            if ui.add_enabled(ready, btn).clicked() {
                actions.push(Action::ExportPrimerOrderXlsx);
            }
            ui.add_space(6.0);
            if theme::soft_button(ui, t("Close")).clicked() {
                closed = true;
            }
        });
    });
    !(closed || xclosed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use genecraft::model::Primer;

    #[test]
    fn rows_cover_document_and_database_primers_with_values() {
        let mut doc = DnaDoc::new(1, "pDemo.dna", b"ACGTACGTACGTACGTACGT".to_vec());
        doc.add_primer(Primer::new(0, "F1", "atggtgagcaagggc"));
        doc.add_primer(Primer::new(0, "R1", "ttacttgtacagctcgtccat"));
        let p1 = doc.primers[0].id;
        let p2 = doc.primers[1].id;
        let db = vec![
            DbPrimer::new(5, "DB_F", "ACGTACGTACGTACGTACGT", "Cloning", "from database"),
            DbPrimer::new(6, "DB_R", "TTTTTTTTTTTTTTTTTTTT", "", "db note"),
        ];
        let mut st = OrderState::new(None);
        st.picked_doc.push(p1);
        st.picked_db.push(6);
        let rows = st.rows(Some(&doc), &db);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].id, "P1");
        assert_eq!(rows[0].name, "F1");
        assert_eq!(rows[0].seq, "ATGGTGAGCAAGGGC");
        assert_eq!(rows[0].length, 15);
        assert!(rows[0].tm > 40.0 && rows[0].gc > 50.0);
        assert_eq!(rows[0].template, "pDemo");
        assert_eq!(rows[1].name, "DB_R");
        assert_eq!(rows[1].description, "db note");
        assert_eq!(rows[1].template, "Primer Database");
        // picking the other document primer and clearing works through the state vectors
        st.picked_doc.push(p2);
        assert_eq!(st.rows(Some(&doc), &db).len(), 3);
        st.picked_doc.clear();
        st.picked_db.clear();
        assert!(st.rows(Some(&doc), &db).is_empty());
    }

    #[test]
    fn registering_a_template_reads_placeholders_and_reports_bad_files() {
        let dir = std::env::temp_dir().join(format!("gc_order_test_{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let good = dir.join("order.xlsx");
        std::fs::write(&good, xlsx::default_template()).unwrap();
        let mut st = OrderState::new(Some(good.display().to_string()));
        assert!(st.template_error.is_none(), "{:?}", st.template_error);
        assert!(st.template_bytes.is_some());
        assert!(st.template_placeholders.contains(&"primer_name".to_string()) && st.template_placeholders.contains(&"primer_seq".to_string()));
        // a file that is not an xlsx workbook
        let bad = dir.join("bad.xlsx");
        std::fs::write(&bad, b"hello").unwrap();
        st.load_template(&bad.display().to_string());
        assert!(st.template_bytes.is_none() && st.template_error.is_some());
        // a missing file
        st.load_template(&dir.join("missing.xlsx").display().to_string());
        assert!(st.template_error.as_ref().unwrap().contains("Could not read"));
        st.clear_template();
        assert!(st.template_path.is_none() && st.template_error.is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
