//! SnapGene sync dialog (Actions → SnapGene Sync…): one-way migration of a SnapGene data
//! folder. The first sync imports the `.dna` documents (and their primers) into a GeneCraft
//! library; later syncs only pick up new or changed files.

use super::dialogs::modal;
use super::theme;
use super::Action;
use eframe::egui::{self, Align, Layout};
use genecraft::i18n::{t, tf};
use genecraft::snapgene_sync::{self, SyncEntry, SyncStatus};
use std::path::PathBuf;

pub struct SnapGeneSyncState {
    /// SnapGene data folder in use (`None` until one is found or typed in).
    pub dir: Option<PathBuf>,
    pub folder_input: String,
    pub entries: Vec<SyncEntry>,
    /// Folders found on this machine that could hold SnapGene data.
    pub candidates: Vec<PathBuf>,
    /// Manifest database (injectable so tests stay inside a temp folder).
    pub db: PathBuf,
    pub msg: String,
    pub msg_err: bool,
}

impl Default for SnapGeneSyncState {
    fn default() -> Self {
        Self::new()
    }
}

impl SnapGeneSyncState {
    pub fn new() -> Self {
        Self::with_db(snapgene_sync::db_path(), snapgene_sync::default_dirs())
    }

    pub fn with_db(db: PathBuf, candidates: Vec<PathBuf>) -> Self {
        let mut s = SnapGeneSyncState { dir: None, folder_input: String::new(), entries: Vec::new(), candidates, db, msg: String::new(), msg_err: false };
        let first = s.candidates.first().cloned();
        if let Some(d) = first {
            s.adopt(Some(d));
        }
        s
    }

    /// Empty state without auto-detected folders (tests).
    pub fn empty(db: PathBuf) -> Self {
        Self::with_db(db, Vec::new())
    }

    pub fn adopt(&mut self, dir: Option<PathBuf>) {
        self.dir = dir;
        self.folder_input = self.dir.as_ref().map(|d| d.display().to_string()).unwrap_or_default();
        self.reload();
    }

    pub fn reload(&mut self) {
        let Some(dir) = &self.dir else {
            self.entries.clear();
            return;
        };
        self.entries = snapgene_sync::scan(dir, &self.db);
    }

    /// `(new, changed, up to date, unreadable)`.
    pub fn counts(&self) -> (usize, usize, usize, usize) {
        let mut c = (0, 0, 0, 0);
        for e in &self.entries {
            match e.status {
                SyncStatus::New => c.0 += 1,
                SyncStatus::Changed => c.1 += 1,
                SyncStatus::UpToDate => c.2 += 1,
                SyncStatus::Unreadable => c.3 += 1,
            }
        }
        c
    }
}

fn human_size(n: u64) -> String {
    if n >= 1 << 20 {
        format!("{:.1} MB", n as f64 / (1 << 20) as f64)
    } else if n >= 1024 {
        format!("{:.1} KB", n as f64 / 1024.0)
    } else {
        format!("{} B", n)
    }
}

fn status_colors(s: SyncStatus) -> (eframe::egui::Color32, eframe::egui::Color32) {
    match s {
        SyncStatus::New => (theme::GREEN_SOFT(), theme::GREEN()),
        SyncStatus::Changed => (theme::AMBER_SOFT(), theme::AMBER()),
        SyncStatus::UpToDate => (theme::BG_SOFT(), theme::TEXT_MUTED()),
        SyncStatus::Unreadable => (theme::RED_SOFT(), theme::RED()),
    }
}

pub fn snapgene_sync_dialog(ctx: &egui::Context, st: &mut SnapGeneSyncState, actions: &mut Vec<Action>) -> bool {
    let mut closed = false;
    let (_, xclosed) = modal(ctx, "snapgene_sync_dialog", t("SnapGene Sync"), 720.0, |ui| {
        ui.set_width(688.0);
        ui.add(
            egui::Label::new(
                egui::RichText::new(t("Import the .dna documents of a SnapGene data folder into your GeneCraft library. The first sync migrates the folder; later syncs only import new or changed files. Files in the SnapGene folder are never changed or deleted."))
                    .size(11.0)
                    .color(theme::TEXT_MUTED()),
            )
            .wrap(),
        );
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new(t("SnapGene folder")).size(11.5).color(theme::TEXT_MUTED()));
            theme::text_edit(ui, &mut st.folder_input, "/path/to/SnapGene Data", 360.0);
            if theme::soft_button(ui, t("Use Folder")).clicked() {
                let p = PathBuf::from(st.folder_input.trim());
                if p.is_dir() {
                    st.adopt(Some(p));
                    st.msg.clear();
                    st.msg_err = false;
                } else {
                    st.msg = tf("{} is not a folder.", &[&st.folder_input.trim()]);
                    st.msg_err = true;
                }
            }
            if st.dir.is_some() && theme::soft_button(ui, t("Rescan")).clicked() {
                st.reload();
            }
        });
        ui.add_space(4.0);
        if let Some(dir) = st.dir.clone() {
            let (n, c, up, bad) = st.counts();
            ui.label(
                egui::RichText::new(format!(
                    "{} · {}",
                    dir.display(),
                    tf("{} file(s): {} new, {} changed, {} up to date, {} unreadable", &[&st.entries.len().to_string(), &n.to_string(), &c.to_string(), &up.to_string(), &bad.to_string()])
                ))
                .size(10.5)
                .color(theme::TEXT_FAINT()),
            );
            ui.add_space(4.0);
            egui::Frame::NONE.fill(theme::BG_SOFT()).stroke(egui::Stroke::new(1.0, theme::BORDER_SOFT())).corner_radius(6).inner_margin(egui::Margin::symmetric(8, 6)).show(ui, |ui| {
                egui::ScrollArea::vertical().id_salt("snapgene_sync_list").max_height(300.0).auto_shrink([false, false]).show(ui, |ui| {
                    if st.entries.is_empty() {
                        ui.label(egui::RichText::new(t("No .dna files were found in this folder.")).size(11.5).color(theme::TEXT_MUTED()));
                    }
                    for e in &st.entries {
                        ui.horizontal(|ui| {
                            let (bg, fg) = status_colors(e.status);
                            theme::badge(ui, e.status.label(), bg, fg);
                            ui.label(egui::RichText::new(&e.name).font(theme::bold(12.0)).color(theme::TEXT()));
                            ui.label(egui::RichText::new(format!("({})", human_size(e.size))).size(10.5).color(theme::TEXT_MUTED()));
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.label(egui::RichText::new(&e.rel).size(10.0).color(theme::TEXT_FAINT()));
                            });
                        });
                    }
                });
            });
        } else {
            ui.add_space(4.0);
            ui.add(
                egui::Label::new(
                    egui::RichText::new(t("No SnapGene data folder was found automatically. Type the path above (the folder that holds your SnapGene .dna files or Collections) and choose Use Folder."))
                        .size(11.5)
                        .color(theme::TEXT_MUTED()),
                )
                .wrap(),
            );
            if !st.candidates.is_empty() {
                ui.add_space(6.0);
                let mut pick: Option<PathBuf> = None;
                for c in &st.candidates {
                    if theme::soft_button(ui, &c.display().to_string()).clicked() {
                        pick = Some(c.clone());
                    }
                }
                if let Some(p) = pick {
                    st.adopt(Some(p));
                }
            }
        }
        if !st.msg.is_empty() {
            ui.add_space(6.0);
            ui.add(egui::Label::new(egui::RichText::new(&st.msg).size(11.5).color(if st.msg_err { theme::RED() } else { theme::GREEN() })).wrap());
        }
        ui.add_space(8.0);
        theme::hline(ui, theme::BORDER_SOFT());
        ui.add_space(6.0);
        let (new_n, changed_n, _, _) = st.counts();
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let can_sync = st.dir.is_some() && new_n + changed_n > 0;
            let label = if new_n + changed_n > 0 {
                tf("Sync Now ({} new, {} changed)", &[&new_n.to_string(), &changed_n.to_string()])
            } else {
                t("Sync Now").to_string()
            };
            if ui.add_enabled(can_sync, egui::Button::new(egui::RichText::new(label).font(theme::bold(12.0)))).clicked() {
                if let Some(dir) = &st.dir {
                    actions.push(Action::SyncSnapGeneData(dir.clone()));
                }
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
    use eframe::egui::Vec2;
    use genecraft::model::{DnaDoc, Primer, Topology};
    use std::fs;
    use std::path::Path;
    use std::sync::atomic::{AtomicU32, Ordering};

    static N: AtomicU32 = AtomicU32::new(0);

    struct Tmp(PathBuf);
    impl Tmp {
        fn new(tag: &str) -> Tmp {
            let n = N.fetch_add(1, Ordering::SeqCst);
            let p = std::env::temp_dir().join(format!("genecraft-sgui-{}-{}-{}", tag, std::process::id(), n));
            let _ = fs::remove_dir_all(&p);
            fs::create_dir_all(&p).unwrap();
            Tmp(p)
        }
        fn path(&self) -> &Path {
            &self.0
        }
    }
    impl Drop for Tmp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn dna_bytes(seq: &[u8], primers: &[(&str, &str)]) -> Vec<u8> {
        let mut d = DnaDoc::new(0, "x.dna", seq.to_vec());
        d.topology = Topology::Circular;
        for (i, (n, s)) in primers.iter().enumerate() {
            let _ = d.add_primer(Primer::new(i as u32 + 1, n, s));
        }
        genecraft::io_dna::write_dna(&d)
    }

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

    fn frame(ctx: &egui::Context, st: &mut SnapGeneSyncState, actions: &mut Vec<Action>, events: Vec<egui::Event>) -> (egui::FullOutput, bool) {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(1280.0, 900.0))),
            events,
            ..Default::default()
        };
        let mut open = true;
        let out = ctx.run(input, |ctx| {
            open = snapgene_sync_dialog(ctx, st, actions);
        });
        (out, open)
    }

    fn click(ctx: &egui::Context, st: &mut SnapGeneSyncState, actions: &mut Vec<Action>, at: egui::Pos2) -> (egui::FullOutput, bool) {
        let press = egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed: true, modifiers: egui::Modifiers::NONE };
        let release = egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed: false, modifiers: egui::Modifiers::NONE };
        let _ = frame(ctx, st, actions, vec![egui::Event::PointerMoved(at), press]);
        frame(ctx, st, actions, vec![release])
    }

    #[test]
    fn snapgene_sync_dialog_lists_new_and_up_to_date_files_and_requests_the_sync() {
        let tmp = Tmp::new("dlg");
        let src = tmp.path().join("SnapGene Data");
        fs::create_dir_all(src.join("Collections")).unwrap();
        let seq = b"ATGGCTGCTGAATTTGGCCATAAAACGTAGCTAGCTAGCTAGCTAGCTAGCTAGCTAGCTAGCTAGCTAGCTAGCTAG";
        fs::write(src.join("Collections/pUC19.dna"), dna_bytes(seq, &[("M13F", "GTAAAACGACGGCCAGT")])).unwrap();
        let db = tmp.path().join("snapgene_sync.db");
        let ctx = test_ctx();
        let mut st = SnapGeneSyncState::empty(db.clone());
        let mut actions: Vec<Action> = Vec::new();
        // no folder yet: the explanation is shown and Sync is disabled
        let _ = frame(&ctx, &mut st, &mut actions, Vec::new());
        let (out, open) = frame(&ctx, &mut st, &mut actions, Vec::new());
        assert!(open);
        let all = texts(&out.shapes);
        assert!(all.iter().any(|t| t.starts_with("No SnapGene data folder was found automatically")), "{:?}", all);
        assert!(st.counts() == (0, 0, 0, 0));

        // use the folder: the file is listed as new
        st.folder_input = src.display().to_string();
        let r = text_rect(&out.shapes, "Use Folder").expect("Use Folder button");
        let (out, _) = click(&ctx, &mut st, &mut actions, r.center());
        assert_eq!(st.dir.as_deref(), Some(src.as_path()));
        assert_eq!(st.counts(), (1, 0, 0, 0), "{:?}", st.entries);
        let all = texts(&out.shapes);
        assert!(all.iter().any(|t| t == "pUC19.dna"), "the file is listed: {:?}", all);
        assert!(all.iter().any(|t| t == "New"), "its status badge: {:?}", all);
        assert!(all.iter().any(|t| t.contains("1 new, 0 changed, 0 up to date, 0 unreadable")), "{:?}", all);

        // Sync Now queues the sync action for the folder
        let r = text_rect(&out.shapes, "Sync Now (1 new, 0 changed)").expect("the Sync Now button");
        let (_, _) = click(&ctx, &mut st, &mut actions, r.center());
        assert!(actions.iter().any(|a| matches!(a, Action::SyncSnapGeneData(p) if p == &src)), "the sync action names the folder: {}", actions.len());

        // after the sync ran (the app calls sync and reloads), the file is up to date and Sync is disabled
        let rep = snapgene_sync::sync(&src, &db, &tmp.path().join("lib"), &[]).unwrap();
        assert_eq!((rep.imported, rep.changed()), (1, 1));
        st.reload();
        assert_eq!(st.counts(), (0, 0, 1, 0));
        let (out, _) = frame(&ctx, &mut st, &mut actions, Vec::new());
        let all = texts(&out.shapes);
        assert!(all.iter().any(|t| t == "Up to date"), "{:?}", all);
        assert!(all.iter().any(|t| t == "Sync Now"), "button stays but is disabled: {:?}", all);

        // a non-folder path is refused with a message
        st.folder_input = tmp.path().join("nope").display().to_string();
        let (out, _) = frame(&ctx, &mut st, &mut actions, Vec::new());
        let r = text_rect(&out.shapes, "Use Folder").expect("Use Folder button");
        let (out, _) = click(&ctx, &mut st, &mut actions, r.center());
        assert!(st.msg_err && st.msg.contains("is not a folder"), "{}", st.msg);
        assert!(texts(&out.shapes).iter().any(|t| t.contains("is not a folder")));
        // Close closes the dialog
        let r = text_rect(&out.shapes, "Close").expect("Close button");
        let (_, open) = click(&ctx, &mut st, &mut actions, r.center());
        assert!(!open);
    }

    #[test]
    fn candidate_folders_are_offered_and_adopted() {
        let tmp = Tmp::new("cand");
        let d = tmp.path().join("SnapGene Data");
        fs::create_dir_all(d.join("Collections")).unwrap();
        fs::write(d.join("Collections/a.dna"), dna_bytes(b"ATGGCTGCTGAATTTGGCCATAAAACGTAGCTAGCTAGCTAGCTAGCTAGCTAGCTAGCTAGCTAG", &[])).unwrap();
        let db = tmp.path().join("m.db");
        let ctx = test_ctx();
        let mut st = SnapGeneSyncState::with_db(db, vec![d.clone()]);
        // the first existing candidate is adopted automatically and scanned
        assert_eq!(st.dir.as_deref(), Some(d.as_path()));
        assert_eq!(st.counts(), (1, 0, 0, 0));
        let mut actions = Vec::new();
        let _ = frame(&ctx, &mut st, &mut actions, Vec::new());
        let (out, _) = frame(&ctx, &mut st, &mut actions, Vec::new());
        let all = texts(&out.shapes);
        assert!(all.iter().any(|t| t == "a.dna") && all.iter().any(|t| t == "New"), "{:?}", all);
        assert!(all.iter().any(|t| t == "SnapGene Sync"), "dialog title: {:?}", all);
    }
}
