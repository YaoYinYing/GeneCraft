//! Preferences → File associations: tick a format to register GeneCraft with the operating
//! system as its default application, untick it to remove the registration again. The checkboxes
//! show the registration state read from the operating system itself.

use super::theme;
use eframe::egui::{self, RichText, Ui};
use genecraft::file_assoc::{self, Format, Locations, Status};
use genecraft::i18n::{t as tr, tf};

/// State of the File associations page, kept on the application while it runs.
pub struct AssocState {
    /// Folder override used by tests; `None` uses the real per-user locations of the system.
    pub locations: Option<Locations>,
    /// Last registration state read from the operating system (`None` until first read).
    pub status: Option<Status>,
    /// Last failure message shown under the format list.
    pub message: String,
    pub message_err: bool,
}

impl AssocState {
    pub fn new() -> Self {
        AssocState { locations: None, status: None, message: String::new(), message_err: false }
    }

    /// State that never reads or writes the user's real locations (tests): registrations go to
    /// `root/data` and `root/config`.
    pub fn for_test(root: &std::path::Path) -> Self {
        AssocState { locations: Some(Locations::under(root)), status: None, message: String::new(), message_err: false }
    }

    /// State for headless apps and unit tests that do not open the page.
    pub fn detached() -> Self {
        Self::new()
    }

    /// Read the registration state from the operating system again.
    pub fn refresh_status(&mut self) {
        self.status = Some(file_assoc::status_for(self.locations.as_ref()));
    }

    /// True when the operating system currently uses GeneCraft as the default for `id`.
    pub fn is_registered(&self, id: &str) -> bool {
        self.status.as_ref().map(|s| s.is_registered(id)).unwrap_or(false)
    }

    /// Tick (register) or untick (remove) one format with the operating system. The other
    /// formats keep their state; unticking the last registered format removes the registration
    /// files entirely.
    pub fn set_registered(&mut self, id: &str, on: bool) -> bool {
        let Some(f) = file_assoc::format(id) else { return false };
        if !file_assoc::supported() {
            self.message = tr("File associations are not supported on this operating system.").to_string();
            self.message_err = true;
            return false;
        }
        let registered = self.status.as_ref().map(|s| s.registered.clone()).unwrap_or_default();
        let formats: Vec<&Format> = file_assoc::FORMATS
            .iter()
            .filter(|x| if x.id == f.id { on } else { registered.iter().any(|r| r == x.id) })
            .collect();
        let res = if formats.is_empty() {
            file_assoc::unregister_for(self.locations.as_ref())
        } else {
            file_assoc::register_for(self.locations.as_ref(), &file_assoc::current_exe(), &formats)
        };
        match res {
            Ok(_) => {
                self.message.clear();
                self.message_err = false;
                self.refresh_status();
                true
            }
            Err(e) => {
                self.message = tf("Could not update the file associations: {}", &[&e]);
                self.message_err = true;
                self.refresh_status();
                false
            }
        }
    }
}

impl Default for AssocState {
    fn default() -> Self {
        Self::new()
    }
}

/// Content of the File associations page of Preferences: one checkbox per format; checking
/// registers GeneCraft for that format immediately, unchecking removes it.
pub fn file_assoc_prefs_ui(ui: &mut Ui, st: &mut AssocState) {
    if st.status.is_none() {
        st.refresh_status();
    }
    let supported = file_assoc::supported();
    ui.add(
        egui::Label::new(
            RichText::new(tr("Tick a format to register GeneCraft with the operating system as its default application; untick it to remove the registration. Other programs are left untouched."))
                .size(11.0)
                .color(theme::TEXT_FAINT()),
        )
        .wrap(),
    );
    ui.add_space(4.0);
    let mut toggles: Vec<(String, bool)> = Vec::new();
    let registered: Vec<String> = st.status.as_ref().map(|s| s.registered.clone()).unwrap_or_default();
    ui.add_enabled_ui(supported, |ui| {
        for f in file_assoc::FORMATS {
            let mut on = registered.iter().any(|r| r == f.id);
            if ui.checkbox(&mut on, tr(f.label)).changed() {
                toggles.push((f.id.to_string(), on));
            }
        }
    });
    for (id, on) in toggles {
        st.set_registered(&id, on);
    }
    ui.add_space(6.0);
    if let Some(status) = st.status.clone() {
        if let Some(err) = &status.error {
            ui.add(egui::Label::new(RichText::new(err).size(10.5).color(theme::RED())).wrap());
        } else if status.registered.is_empty() {
            ui.label(RichText::new(tr("Not registered with the system.")).size(11.0).color(theme::TEXT_MUTED()));
        } else {
            ui.label(RichText::new(tf("Registered with the system for {} format(s).", &[&status.registered.len().to_string()])).size(11.0).color(theme::GREEN()));
        }
        if !status.detail.is_empty() {
            ui.add(egui::Label::new(RichText::new(&status.detail).size(10.0).color(theme::TEXT_FAINT())).truncate());
        }
    }
    if !st.message.is_empty() {
        let color = if st.message_err { theme::RED() } else { theme::GREEN() };
        ui.add(egui::Label::new(RichText::new(&st.message).size(11.0).color(color)).wrap());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{Align, Layout, Vec2};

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

    fn frame(ctx: &egui::Context, st: &mut AssocState, events: Vec<egui::Event>) -> egui::FullOutput {
        let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(640.0, 420.0))), events, ..Default::default() };
        ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                ui.allocate_ui_with_layout(Vec2::new(446.0, 300.0), Layout::top_down(Align::Min), |ui| {
                    ui.set_width(446.0);
                    file_assoc_prefs_ui(ui, st);
                });
            });
        })
    }

    fn click_at(ctx: &egui::Context, at: egui::Pos2, st: &mut AssocState) -> egui::FullOutput {
        let press = egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed: true, modifiers: egui::Modifiers::NONE };
        let release = egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed: false, modifiers: egui::Modifiers::NONE };
        let _ = frame(ctx, st, vec![egui::Event::PointerMoved(at), press]);
        frame(ctx, st, vec![release])
    }

    fn click_format(ctx: &egui::Context, st: &mut AssocState, label: &str) -> egui::FullOutput {
        let out = frame(ctx, st, Vec::new());
        let r = text_rect(&out.shapes, label).unwrap_or_else(|| panic!("the format `{}` is shown: {:?}", label, texts(&out.shapes)));
        click_at(ctx, r.center(), st)
    }

    #[test]
    fn unknown_format_ids_are_ignored() {
        let mut st = AssocState::detached();
        assert!(!st.is_registered("dna"));
        assert!(!st.set_registered("nope", true), "unknown format ids are ignored");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn ticking_registers_a_format_and_unticking_removes_it() {
        let root = std::env::temp_dir().join(format!("genecraft_assoc_ui_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let mut st = AssocState::for_test(&root);
        let ctx = test_ctx();
        let _ = frame(&ctx, &mut st, Vec::new());
        let out = frame(&ctx, &mut st, Vec::new());
        let all = texts(&out.shapes);
        assert!(all.iter().any(|s| s == "Not registered with the system."), "{:?}", all);
        assert!(all.iter().any(|s| s == "GeneCraft DNA (.dna)"), "format choices shown: {:?}", all);
        assert!(!all.iter().any(|s| s == "Register with the System"), "there are no extra buttons to press: {:?}", all);
        let loc = Locations::under(&root);

        // tick FASTA: GeneCraft is registered for FASTA at once
        let out = click_format(&ctx, &mut st, "FASTA (.fa, .fasta, .fna, …)");
        let all = texts(&out.shapes);
        assert!(all.iter().any(|s| s == "Registered with the system for 1 format(s)."), "{:?}", all);
        assert_eq!(st.status.as_ref().unwrap().registered, vec!["fasta".to_string()]);
        assert!(loc.desktop_file().is_file() && loc.mime_package().is_file());
        let desktop = std::fs::read_to_string(loc.desktop_file()).unwrap();
        assert!(desktop.contains("MimeType=text/x-fasta;\n"), "{}", desktop);
        let apps = std::fs::read_to_string(loc.mimeapps()).unwrap();
        assert!(apps.contains("text/x-fasta=genecraft.desktop;"), "{}", apps);

        // tick GeneCraft DNA too: both stay registered, nothing else changes
        let out = click_format(&ctx, &mut st, "GeneCraft DNA (.dna)");
        let all = texts(&out.shapes);
        assert!(all.iter().any(|s| s == "Registered with the system for 2 format(s)."), "{:?}", all);
        assert_eq!(st.status.as_ref().unwrap().registered, vec!["dna".to_string(), "fasta".to_string()]);
        let desktop = std::fs::read_to_string(loc.desktop_file()).unwrap();
        assert!(desktop.contains("MimeType=application/x-genecraft-dna;text/x-fasta;\n"), "{}", desktop);
        let apps = std::fs::read_to_string(loc.mimeapps()).unwrap();
        assert!(apps.contains("application/x-genecraft-dna=genecraft.desktop;"));
        assert!(apps.contains("text/x-fasta=genecraft.desktop;"));

        // untick FASTA: only FASTA is removed
        let out = click_format(&ctx, &mut st, "FASTA (.fa, .fasta, .fna, …)");
        let all = texts(&out.shapes);
        assert!(all.iter().any(|s| s == "Registered with the system for 1 format(s)."), "{:?}", all);
        assert_eq!(st.status.as_ref().unwrap().registered, vec!["dna".to_string()]);
        let desktop = std::fs::read_to_string(loc.desktop_file()).unwrap();
        assert!(desktop.contains("MimeType=application/x-genecraft-dna;\n"), "{}", desktop);
        let apps = std::fs::read_to_string(loc.mimeapps()).unwrap();
        assert!(!apps.contains("text/x-fasta=genecraft.desktop"), "{}", apps);
        assert!(apps.contains("application/x-genecraft-dna=genecraft.desktop;"));

        // untick the last one: the registration files and entries are removed completely
        let out = click_format(&ctx, &mut st, "GeneCraft DNA (.dna)");
        let all = texts(&out.shapes);
        assert!(all.iter().any(|s| s == "Not registered with the system."), "{:?}", all);
        assert!(st.status.as_ref().unwrap().registered.is_empty());
        assert!(!loc.desktop_file().exists());
        assert!(!loc.mime_package().exists());
        assert!(!loc.icon_file().exists());
        let apps = std::fs::read_to_string(loc.mimeapps()).unwrap();
        assert!(!apps.contains("genecraft.desktop"), "{}", apps);
        let _ = std::fs::remove_dir_all(&root);
    }
}
