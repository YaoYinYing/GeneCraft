//! Reagent Library dialog (Tools → Reagent Library…), the Reagents page of Preferences and the
//! state behind them: browse the enabled manufacturer catalogs, keep a personal reagent list
//! (“My Reagents”, stored in `my_reagents.json`) and record reagent snapshots inside a project
//! folder (`reagents.snap`).

use super::dialogs::{field_label, modal_icon};
use super::icons::Icon;
use super::theme;
use super::Action;
use eframe::egui::{self, Align, Color32, Layout, RichText, ScrollArea, Sense, Stroke, Ui, Vec2};
use genecraft::i18n::{t as tr, tf};
use genecraft::ladders::{Ladder, LadderStore};
use genecraft::reagents::{self, Category, Hit, Package, PersonalLibrary, Product, Registry, SnapshotStore, SourceRef};
use std::path::PathBuf;

/// Tabs of the Reagent Library dialog.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum ReagentTab {
    #[default]
    Catalog,
    MyReagents,
    Snapshots,
    Ladders,
}

impl ReagentTab {
    pub const ALL: [ReagentTab; 4] = [ReagentTab::Catalog, ReagentTab::MyReagents, ReagentTab::Snapshots, ReagentTab::Ladders];
    pub fn label(self) -> &'static str {
        match self {
            ReagentTab::Catalog => "Catalog",
            ReagentTab::MyReagents => "My Reagents",
            ReagentTab::Snapshots => "Project snapshots",
            ReagentTab::Ladders => "Ladders",
        }
    }
}

/// The edit buffers of one personal reagent.
#[derive(Clone, Debug)]
pub struct PersonalEdit {
    pub id: String,
    pub name: String,
    pub brand: String,
    pub family: String,
    pub category: String,
    pub sku: String,
    pub description: String,
    pub aliases: String,
    pub attributes: String,
    pub favorite: bool,
}

/// Everything the Reagents pages remember while the app runs.
pub struct ReagentState {
    /// Installed catalog packages (bundled + local) and their diagnostics.
    pub registry: Registry,
    /// Folder scanned for local packages (`<config>/reagents/packages`); `None` = bundled only.
    pub local_dir: Option<PathBuf>,
    /// Saved provider selection: `None` = the defaults (never chosen yet); `Some(list)` as saved
    /// (an explicitly empty list stays empty).
    pub saved_providers: Option<Vec<String>>,
    pub personal: PersonalLibrary,
    pub personal_load_failed: bool,
    pub snapshots: SnapshotStore,
    pub snap_load_failed: bool,
    /// Project folder the snapshots belong to (`None` when no project is open).
    pub project_dir: Option<PathBuf>,
    pub tab: ReagentTab,
    /// Search text and category filter of the Catalog and My Reagents tabs.
    pub query: String,
    pub category: String,
    pub selected: Option<Hit>,
    /// Ask the search box for keyboard focus on the next frame.
    pub focus_search: bool,
    /// Search text of Preferences → Reagents.
    pub prefs_query: String,
    // My Reagents
    pub new_open: bool,
    pub new_name: String,
    pub new_brand: String,
    pub new_category: String,
    pub editing: Option<PersonalEdit>,
    pub confirm_remove: Option<String>,
    pub show_transfer: bool,
    pub export_text: String,
    pub import_text: String,
    // Project snapshots
    pub snap_sel: Option<String>,
    pub snap_editing: Option<String>,
    pub snap_note: String,
    pub snap_overrides: String,
    pub refresh_preview: Option<(String, Vec<String>)>,
    pub confirm_remove_snap: Option<String>,
    // Ladders tab (user DNA ladders for the agarose gel simulation)
    pub ladders: LadderStore,
    pub ladder_name: String,
    pub ladder_bands: String,
    // Status line at the bottom of the dialog
    pub message: String,
    pub message_err: bool,
}

fn parse_pairs(text: &str) -> Result<Vec<(String, String)>, String> {
    let mut out: Vec<(String, String)> = Vec::new();
    for (i, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        match line.split_once('=') {
            Some((k, v)) if !k.trim().is_empty() => out.push((k.trim().to_string(), v.trim().to_string())),
            _ => return Err(tf("Line {}: expected name=value", &[&(i + 1).to_string()])),
        }
    }
    Ok(out)
}

fn format_pairs(pairs: &[(String, String)]) -> String {
    pairs.iter().map(|(k, v)| format!("{}={}", k, v)).collect::<Vec<_>>().join("\n")
}

fn parse_aliases(text: &str) -> Vec<String> {
    text.split(|c: char| c == ',' || c == '，' || c == ';' || c == '、')
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
        .collect()
}

impl ReagentState {
    /// Live state: installed packages (bundled + the user's local package folder) and the user's
    /// My Reagents file.
    pub fn new() -> Self {
        let local_dir = Some(genecraft::settings::config_dir().join("reagents").join("packages"));
        let registry = Registry::installed(local_dir.as_deref());
        let personal = PersonalLibrary::load(PersonalLibrary::default_path());
        let mut st = Self::with_parts(registry, local_dir, None, personal);
        st.ladders = LadderStore::load(LadderStore::default_path());
        st
    }

    /// State that does not read or write the user's folders at start (headless apps, tests).
    pub fn detached() -> Self {
        let personal = PersonalLibrary { path: PathBuf::new(), items: Vec::new(), error: None, load_failed: false };
        Self::with_parts(Registry::installed(None), None, None, personal)
    }

    pub fn with_parts(registry: Registry, local_dir: Option<PathBuf>, saved_providers: Option<Vec<String>>, personal: PersonalLibrary) -> Self {
        let personal_load_failed = personal.load_failed;
        ReagentState {
            registry,
            local_dir,
            saved_providers,
            personal,
            personal_load_failed,
            snapshots: SnapshotStore { path: PathBuf::new(), snapshots: Vec::new(), error: None, load_failed: false },
            snap_load_failed: false,
            project_dir: None,
            tab: ReagentTab::Catalog,
            query: String::new(),
            category: String::new(),
            selected: None,
            focus_search: false,
            prefs_query: String::new(),
            new_open: false,
            new_name: String::new(),
            new_brand: String::new(),
            new_category: "reagent".to_string(),
            editing: None,
            confirm_remove: None,
            show_transfer: false,
            export_text: String::new(),
            import_text: String::new(),
            snap_sel: None,
            snap_editing: None,
            snap_note: String::new(),
            snap_overrides: String::new(),
            refresh_preview: None,
            confirm_remove_snap: None,
            ladders: LadderStore::empty(),
            ladder_name: String::new(),
            ladder_bands: String::new(),
            message: String::new(),
            message_err: false,
        }
    }

    pub fn set_message(&mut self, text: impl Into<String>, err: bool) {
        self.message = text.into();
        self.message_err = err;
    }

    /// Re-scan the installed packages (bundled + the local folder).
    pub fn reload(&mut self) {
        self.registry = Registry::installed(self.local_dir.as_deref());
    }

    /// Providers enabled by the saved selection (defaults when nothing was saved yet).
    pub fn effective(&self) -> Vec<String> {
        reagents::effective_enabled(self.saved_providers.as_deref(), &self.registry)
    }

    /// Turn one provider on or off and remember the explicit selection by stable provider id.
    pub fn set_provider(&mut self, id: &str, on: bool) {
        if self.registry.package(id).is_none() {
            return;
        }
        let mut cur = self.effective();
        if on {
            if !cur.iter().any(|x| x == id) {
                cur.push(id.to_string());
            }
        } else {
            cur.retain(|x| x != id);
        }
        let order: Vec<String> = self.registry.packages.iter().map(|p| p.provider.id.clone()).collect();
        cur.sort_by_key(|x| order.iter().position(|o| o == x).unwrap_or(usize::MAX));
        self.saved_providers = Some(cur);
    }

    /// Back to the built-in defaults (no saved selection).
    pub fn reset_providers(&mut self) {
        self.saved_providers = None;
    }

    /// Reload the project snapshots when the open project folder changed.
    pub fn set_project(&mut self, dir: Option<PathBuf>) {
        if self.project_dir == dir {
            return;
        }
        self.project_dir = dir.clone();
        self.snap_sel = None;
        self.snap_editing = None;
        self.refresh_preview = None;
        self.confirm_remove_snap = None;
        match dir {
            Some(d) => {
                self.snapshots = SnapshotStore::load(SnapshotStore::path_in(&d));
                self.snap_load_failed = self.snapshots.load_failed;
            }
            None => {
                self.snapshots = SnapshotStore { path: PathBuf::new(), snapshots: Vec::new(), error: None, load_failed: false };
                self.snap_load_failed = false;
            }
        }
    }

    /// Current search hits: enabled catalog products plus the personal reagents.
    pub fn hits(&self) -> Vec<Hit> {
        reagents::search(&self.registry, &self.effective(), &self.personal.items, &self.query, &self.category)
    }

    // ---- My Reagents ----

    /// Reload My Reagents from disk (after a read error).
    pub fn reload_personal(&mut self) {
        let path = self.personal.path.clone();
        self.personal = PersonalLibrary::load(path);
        self.personal_load_failed = self.personal.load_failed;
        self.editing = None;
        if let Some(err) = self.personal.error.clone() {
            self.set_message(tf("My Reagents could not be read: {}", &[&err]), true);
        }
    }

    /// Retry writing My Reagents after a save failure.
    pub fn retry_personal_save(&mut self) -> bool {
        let ok = self.personal.save();
        if ok {
            self.set_message(tr("My Reagents saved."), false);
        } else {
            let e = self.personal.error.clone().unwrap_or_default();
            self.set_message(tf("Could not save My Reagents: {}", &[&e]), true);
        }
        ok
    }

    /// Copy a catalog product into My Reagents, keeping its lineage. The new entry is selected.
    pub fn copy_to_personal(&mut self, provider_id: &str, product_id: &str) -> bool {
        let Some((pkg, product)) = self.registry.product(product_id).filter(|(p, _)| p.provider.id == provider_id).map(|(p, pr)| (p.clone(), pr.clone())) else {
            self.set_message(tr("The product is no longer in the installed catalogs."), true);
            return false;
        };
        let id = self.personal.duplicate_product(&pkg, &product, &reagents::today_utc());
        let ok = self.personal.error.is_none();
        if ok {
            self.set_message(tf("Added {} to My Reagents", &[&product.name]), false);
            self.tab = ReagentTab::MyReagents;
            self.selected = Some(Hit::Personal { id });
            self.editing = None;
            self.confirm_remove = None;
        } else {
            let e = self.personal.error.clone().unwrap_or_default();
            self.set_message(tf("Could not save My Reagents: {}", &[&e]), true);
        }
        ok
    }

    /// Add a custom personal reagent from the “New reagent” form and open it for editing.
    pub fn add_custom(&mut self) -> bool {
        let name = self.new_name.trim().to_string();
        if name.is_empty() {
            self.set_message(tr("A reagent needs a name."), true);
            return false;
        }
        let cat = Category::from_code(&self.new_category);
        let id = self.personal.add_custom(&name, self.new_brand.trim(), cat);
        let ok = self.personal.error.is_none();
        if ok {
            self.set_message(tf("Added {} to My Reagents", &[&name]), false);
            self.new_name.clear();
            self.new_brand.clear();
            self.new_open = false;
            self.query.clear();
            self.category.clear();
            self.selected = Some(Hit::Personal { id: id.clone() });
            self.begin_edit(&id);
        } else {
            let e = self.personal.error.clone().unwrap_or_default();
            self.set_message(tf("Could not save My Reagents: {}", &[&e]), true);
        }
        ok
    }

    pub fn begin_edit(&mut self, id: &str) {
        if let Some(r) = self.personal.items.iter().find(|r| r.id == id) {
            self.editing = Some(PersonalEdit {
                id: r.id.clone(),
                name: r.name.clone(),
                brand: r.brand.clone(),
                family: r.family.clone(),
                category: r.category.code().to_string(),
                sku: r.sku.clone(),
                description: r.description.clone(),
                aliases: r.aliases.join(", "),
                attributes: format_pairs(&r.attributes),
                favorite: r.favorite,
            });
            self.confirm_remove = None;
        }
    }

    /// Write the edit buffers back into the personal reagent and save.
    pub fn save_edit(&mut self) -> bool {
        if self.personal.load_failed {
            let e = self.personal.error.clone().unwrap_or_default();
            self.set_message(tf("Could not save My Reagents: {}", &[&e]), true);
            return false;
        }
        let Some(edit) = self.editing.clone() else { return false };
        if edit.name.trim().is_empty() {
            self.set_message(tr("A reagent needs a name."), true);
            return false;
        }
        let attrs = match parse_pairs(&edit.attributes) {
            Ok(a) => a,
            Err(e) => {
                self.set_message(e, true);
                return false;
            }
        };
        let aliases = parse_aliases(&edit.aliases);
        let cat = Category::from_code(&edit.category);
        let name = edit.name.trim().to_string();
        if let Some(r) = self.personal.items.iter_mut().find(|r| r.id == edit.id) {
            r.name = name.clone();
            r.brand = edit.brand.trim().to_string();
            r.family = edit.family.trim().to_string();
            r.category = cat;
            r.sku = edit.sku.trim().to_string();
            r.description = edit.description.trim().to_string();
            r.aliases = aliases;
            r.attributes = attrs;
            r.favorite = edit.favorite;
        } else {
            self.editing = None;
            return false;
        }
        let ok = self.personal.save();
        if ok {
            self.editing = None;
            self.set_message(tf("Saved {}", &[&name]), false);
        } else {
            let e = self.personal.error.clone().unwrap_or_default();
            self.set_message(tf("Could not save My Reagents: {}", &[&e]), true);
        }
        ok
    }

    pub fn toggle_favorite(&mut self, id: &str) -> bool {
        if self.personal.load_failed {
            let e = self.personal.error.clone().unwrap_or_default();
            self.set_message(tf("Could not save My Reagents: {}", &[&e]), true);
            return false;
        }
        if let Some(r) = self.personal.items.iter_mut().find(|r| r.id == id) {
            r.favorite = !r.favorite;
        }
        let ok = self.personal.save();
        if !ok {
            let e = self.personal.error.clone().unwrap_or_default();
            self.set_message(tf("Could not save My Reagents: {}", &[&e]), true);
        } else if let Some(ed) = self.editing.as_mut() {
            if ed.id == id {
                if let Some(r) = self.personal.items.iter().find(|r| r.id == id) {
                    ed.favorite = r.favorite;
                }
            }
        }
        ok
    }

    pub fn remove_personal(&mut self, id: &str) -> bool {
        if self.personal.load_failed {
            let e = self.personal.error.clone().unwrap_or_default();
            self.set_message(tf("Could not save My Reagents: {}", &[&e]), true);
            return false;
        }
        let name = self.personal.items.iter().find(|r| r.id == id).map(|r| r.name.clone()).unwrap_or_default();
        if !self.personal.remove(id) {
            return false;
        }
        if self.selected == Some(Hit::Personal { id: id.to_string() }) {
            self.selected = None;
        }
        if self.editing.as_ref().map(|e| e.id.as_str()) == Some(id) {
            self.editing = None;
        }
        self.confirm_remove = None;
        if let Some(e) = self.personal.error.clone() {
            self.set_message(tf("Could not save My Reagents: {}", &[&e]), true);
            false
        } else {
            self.set_message(tf("Removed {}", &[&name]), false);
            true
        }
    }

    /// Fill the export box with the current My Reagents JSON.
    pub fn begin_export(&mut self) {
        self.export_text = self.personal.export_json();
        self.show_transfer = true;
    }

    pub fn do_import(&mut self) -> bool {
        match self.personal.import_json(&self.import_text) {
            Ok(n) => {
                self.import_text.clear();
                if let Some(e) = self.personal.error.clone() {
                    self.set_message(tf("Could not save My Reagents: {}", &[&e]), true);
                    false
                } else {
                    self.set_message(tf("Imported {} reagent(s)", &[&n.to_string()]), false);
                    true
                }
            }
            Err(e) => {
                self.set_message(tf("Could not import: {}", &[&e]), true);
                false
            }
        }
    }

    // ---- Project snapshots ----

    /// Reload the snapshot file after a read error.
    pub fn reload_snapshots(&mut self) {
        let path = self.snapshots.path.clone();
        if path.as_os_str().is_empty() {
            return;
        }
        self.snapshots = SnapshotStore::load(path);
        self.snap_load_failed = self.snapshots.load_failed;
        self.snap_sel = None;
        self.snap_editing = None;
        self.refresh_preview = None;
        if let Some(err) = self.snapshots.error.clone() {
            self.set_message(tf("The snapshot store could not be read: {}", &[&err]), true);
        }
    }

    /// Retry writing the snapshot file after a save failure.
    pub fn retry_snapshots_save(&mut self) -> bool {
        let ok = self.snapshots.save();
        if ok {
            self.set_message(tr("Snapshots saved."), false);
        } else {
            let e = self.snapshots.error.clone().unwrap_or_default();
            self.set_message(tf("Could not save the project snapshots: {}", &[&e]), true);
        }
        ok
    }

    /// Record a catalog product in the open project's snapshot file.
    pub fn record_snapshot(&mut self, provider_id: &str, product_id: &str) -> bool {
        if self.project_dir.is_none() {
            self.set_message(tr("Open a project to record reagent snapshots."), true);
            return false;
        }
        if self.snapshots.load_failed {
            let e = self.snapshots.error.clone().unwrap_or_default();
            self.set_message(tf("Could not save the project snapshots: {}", &[&e]), true);
            return false;
        }
        let Some((pkg, product)) = self.registry.product(product_id).filter(|(p, _)| p.provider.id == provider_id).map(|(p, pr)| (p.clone(), pr.clone())) else {
            self.set_message(tr("The product is no longer in the installed catalogs."), true);
            return false;
        };
        let already = self.snapshots.snapshots.iter().any(|s| s.product.id == product.id);
        let id = self.snapshots.record(&pkg, &product, &reagents::today_utc());
        let ok = self.snapshots.error.is_none();
        if ok {
            if already {
                self.set_message(tf("{} is already recorded in the project", &[&product.name]), false);
            } else {
                self.set_message(tf("Recorded {} in the project", &[&product.name]), false);
            }
            self.tab = ReagentTab::Snapshots;
            self.select_snapshot(&id);
        } else {
            let e = self.snapshots.error.clone().unwrap_or_default();
            self.set_message(tf("Could not save the project snapshots: {}", &[&e]), true);
            self.snap_sel = Some(id);
        }
        ok
    }

    /// Select a snapshot and load its note / override buffers.
    pub fn select_snapshot(&mut self, id: &str) {
        self.snap_sel = Some(id.to_string());
        self.confirm_remove_snap = None;
        self.refresh_preview = None;
        self.snap_editing = None;
        self.load_snap_buffers(id);
    }

    fn load_snap_buffers(&mut self, id: &str) {
        if let Some(sn) = self.snapshots.get(id) {
            self.snap_note = sn.note.clone();
            self.snap_overrides = format_pairs(&sn.overrides);
            self.snap_editing = Some(id.to_string());
        }
    }

    /// Save the note and overrides typed for a snapshot.
    pub fn save_snap_note(&mut self, id: &str) -> bool {
        if self.snapshots.load_failed {
            let e = self.snapshots.error.clone().unwrap_or_default();
            self.set_message(tf("Could not save the project snapshots: {}", &[&e]), true);
            return false;
        }
        let attrs = match parse_pairs(&self.snap_overrides) {
            Ok(a) => a,
            Err(e) => {
                self.set_message(e, true);
                return false;
            }
        };
        let note = self.snap_note.clone();
        if !self.snapshots.set_note(id, &note, &attrs) {
            return false;
        }
        let ok = self.snapshots.error.is_none();
        if ok {
            self.set_message(tr("Note saved."), false);
        } else {
            let e = self.snapshots.error.clone().unwrap_or_default();
            self.set_message(tf("Could not save the project snapshots: {}", &[&e]), true);
        }
        ok
    }

    /// Compare a snapshot with the installed catalog (no change is applied).
    pub fn check_refresh(&mut self, id: &str) {
        let installed = self.snapshots.get(id).map(|s| self.registry.product(&s.product.id).is_some()).unwrap_or(false);
        if !installed {
            self.refresh_preview = None;
            self.set_message(tr("The product is no longer in the installed catalogs."), true);
            return;
        }
        let changes = self.snapshots.refresh_preview(id, &self.registry);
        if changes.is_empty() {
            self.refresh_preview = None;
            self.set_message(tr("This snapshot matches the installed catalog."), false);
        } else {
            self.refresh_preview = Some((id.to_string(), changes));
            self.set_message("", false);
        }
    }

    /// Apply the refresh the user confirmed in the preview.
    pub fn apply_refresh(&mut self, id: &str) -> bool {
        if self.snapshots.load_failed {
            let e = self.snapshots.error.clone().unwrap_or_default();
            self.set_message(tf("Could not save the project snapshots: {}", &[&e]), true);
            self.refresh_preview = None;
            return false;
        }
        let ok = self.snapshots.apply_refresh(id, &self.registry);
        self.refresh_preview = None;
        if ok {
            if let Some(e) = self.snapshots.error.clone() {
                self.set_message(tf("Could not save the project snapshots: {}", &[&e]), true);
            } else {
                self.set_message(tr("Snapshot refreshed from the installed catalog."), false);
            }
            self.snap_editing = None;
            self.load_snap_buffers(id);
        } else {
            self.set_message(tr("The product is no longer in the installed catalogs."), true);
        }
        ok
    }

    pub fn remove_snapshot(&mut self, id: &str) -> bool {
        if self.snapshots.load_failed {
            let e = self.snapshots.error.clone().unwrap_or_default();
            self.set_message(tf("Could not save the project snapshots: {}", &[&e]), true);
            return false;
        }
        if !self.snapshots.remove(id) {
            return false;
        }
        if self.snap_sel.as_deref() == Some(id) {
            self.snap_sel = None;
            self.snap_editing = None;
            self.refresh_preview = None;
        }
        self.confirm_remove_snap = None;
        if let Some(e) = self.snapshots.error.clone() {
            self.set_message(tf("Could not save the project snapshots: {}", &[&e]), true);
            false
        } else {
            self.set_message(tr("Snapshot removed."), false);
            true
        }
    }
}

impl Default for ReagentState {
    fn default() -> Self {
        Self::new()
    }
}

// =====================================================================
// Small widgets
// =====================================================================

fn chip(ui: &mut Ui, label: &str, selected: bool) -> bool {
    let text = RichText::new(label).size(11.0);
    ui.add(egui::Button::new(text).selected(selected).corner_radius(10)).clicked()
}

fn tab_button(ui: &mut Ui, label: &str, selected: bool) -> bool {
    let text = RichText::new(label).size(12.5);
    let text = if selected { text.strong() } else { text };
    ui.add(egui::Button::new(text).selected(selected).min_size(egui::vec2(0.0, 26.0))).clicked()
}

fn primary_enabled(ui: &mut Ui, text: &str, enabled: bool) -> bool {
    let fg = if enabled { Color32::WHITE } else { theme::TEXT_FAINT() };
    let btn = egui::Button::new(RichText::new(text).color(fg).font(theme::bold(12.5)))
        .fill(if enabled { theme::ACCENT() } else { theme::BG_SOFT() })
        .stroke(Stroke::new(1.0_f32, if enabled { theme::ACCENT_DARK() } else { theme::BORDER() }))
        .corner_radius(5);
    ui.add_enabled(enabled, btn).clicked()
}

fn small_muted(ui: &mut Ui, text: &str) {
    ui.add(egui::Label::new(RichText::new(text).size(11.0).color(theme::TEXT_MUTED())).wrap());
}

fn faint(ui: &mut Ui, text: &str) {
    ui.add(egui::Label::new(RichText::new(text).size(10.5).color(theme::TEXT_FAINT())).wrap());
}

/// Red banner with a Retry button; returns true when Retry was clicked.
fn error_banner(ui: &mut Ui, text: &str, retry_label: &str) -> bool {
    let mut clicked = false;
    egui::Frame::NONE
        .fill(theme::RED_SOFT())
        .stroke(Stroke::new(1.0_f32, theme::RED()))
        .corner_radius(6)
        .inner_margin(egui::Margin::symmetric(8, 5))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                ui.add(egui::Label::new(RichText::new(text).size(11.5).color(theme::RED())).wrap());
                if theme::soft_button(ui, retry_label).clicked() {
                    clicked = true;
                }
            });
        });
    ui.add_space(6.0);
    clicked
}

/// The search box and category chips shared by the Catalog and My Reagents tabs.
fn filter_row(ui: &mut Ui, st: &mut ReagentState, hint: &str) {
    ui.horizontal(|ui| {
        let max_w = if st.tab == ReagentTab::Catalog { 330.0 } else { 220.0 };
        let w = (ui.available_width() - 70.0).clamp(120.0, max_w);
        let te = theme::text_edit(ui, &mut st.query, hint, w);
        if st.focus_search {
            te.request_focus();
            st.focus_search = false;
        }
        if !st.query.is_empty() && theme::soft_button(ui, tr("Clear")).clicked() {
            st.query.clear();
        }
    });
    ui.add_space(4.0);
    ui.horizontal_wrapped(|ui| {
        if chip(ui, tr("All"), st.category.is_empty()) {
            st.category.clear();
        }
        for code in Category::all_codes() {
            let label = Category::from_code(code).label();
            if chip(ui, &label, st.category == code) {
                st.category = code.to_string();
            }
        }
    });
}

/// Description, aliases, pack sizes, kit relations, attributes, missing information and the
/// source citation of a product record (catalog product or recorded snapshot copy). Returns the
/// id of a related product (kit component, kit or buffer) when the user clicked its name.
fn product_card(ui: &mut Ui, reg: &Registry, p: &Product, source: Option<&SourceRef>, open_url: &mut Option<String>) -> Option<String> {
    let mut related: Option<String> = None;
    if !p.description.is_empty() {
        ui.add(egui::Label::new(RichText::new(&p.description).size(12.0).color(theme::TEXT())).wrap());
        ui.add_space(3.0);
    }
    if !p.aliases.is_empty() {
        small_muted(ui, &tf("Also known as: {}", &[&p.aliases.join(", ")]));
    }
    if !p.variants.is_empty() {
        ui.add_space(4.0);
        ui.label(RichText::new(tr("Pack sizes")).font(theme::bold(11.5)).color(theme::TEXT_MUTED()));
        for v in &p.variants {
            let line = match &v.size {
                Some(s) if !s.is_empty() => format!("{}  —  {}", v.sku, s),
                _ => v.sku.clone(),
            };
            ui.add(egui::Label::new(RichText::new(line).size(11.0).color(theme::TEXT())).wrap());
        }
    }
    if !p.components.is_empty() {
        ui.add_space(4.0);
        ui.label(RichText::new(tr("Kit contents")).font(theme::bold(11.5)).color(theme::TEXT_MUTED()));
        for cid in &p.components {
            let line = match reg.product(cid) {
                Some((_, c)) if !c.sku.is_empty() => format!("{} ({})", c.name, c.sku),
                Some((_, c)) => c.name.clone(),
                None => cid.clone(),
            };
            if reg.product(cid).is_some() {
                if ui.link(RichText::new(line).size(11.0)).clicked() {
                    related = Some(cid.clone());
                }
            } else {
                ui.add(egui::Label::new(RichText::new(line).size(11.0).color(theme::TEXT())).wrap());
            }
        }
    }
    if let Some(kid) = &p.kit_of {
        let line = match reg.product(kid) {
            Some((_, k)) => k.name.clone(),
            None => kid.clone(),
        };
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(tr("Part of kit")).size(11.0).color(theme::TEXT_MUTED()));
            if reg.product(kid).is_some() {
                if ui.link(RichText::new(line).size(11.0)).clicked() {
                    related = Some(kid.clone());
                }
            } else {
                ui.label(RichText::new(line).size(11.0).color(theme::TEXT()));
            }
        });
    }
    if let Some(bid) = &p.buffer {
        let line = match reg.product(bid) {
            Some((_, b)) => b.name.clone(),
            None => bid.clone(),
        };
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(tr("Recommended buffer")).size(11.0).color(theme::TEXT_MUTED()));
            if reg.product(bid).is_some() {
                if ui.link(RichText::new(line).size(11.0)).clicked() {
                    related = Some(bid.clone());
                }
            } else {
                ui.label(RichText::new(line).size(11.0).color(theme::TEXT()));
            }
        });
    }
    if !p.attributes.is_empty() {
        ui.add_space(4.0);
        for (k, v) in &p.attributes {
            small_muted(ui, &format!("{}: {}", k, v));
        }
    }
    if !p.missing.is_empty() {
        ui.add_space(4.0);
        ui.add(egui::Label::new(RichText::new(tf("Missing information: {}", &[&p.missing.join(", ")])).size(11.0).color(theme::AMBER())).wrap());
    }
    if let Some(s) = source {
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(tr("Source")).size(11.0).color(theme::TEXT_MUTED()));
            if ui.link(RichText::new(&s.title).size(11.5)).on_hover_text(&s.url).clicked() {
                *open_url = Some(s.url.clone());
            }
        });
        let mut meta = tf("Retrieved {}", &[&s.retrieved]);
        if let Some(r) = &s.revision {
            if !r.is_empty() {
                meta.push_str(&format!(" · {}", r));
            }
        }
        if !s.locator.is_empty() {
            meta.push_str(&format!(" · {}", s.locator));
        }
        faint(ui, &meta);
    }
    related
}

fn product_header(ui: &mut Ui, p: &Product, pkg: &Package) {
    ui.horizontal(|ui| {
        ui.add(egui::Label::new(RichText::new(&p.name).font(theme::bold(14.5)).color(theme::TEXT())).wrap());
        theme::right_row(ui, |ui| {
            let lab = p.category.label();
            theme::badge(ui, &lab, theme::ACCENT_SOFT(), theme::ACCENT_DARK());
        });
    });
    let mut meta = String::new();
    if !p.brand.is_empty() {
        meta.push_str(&p.brand);
    }
    if !p.family.is_empty() {
        if !meta.is_empty() {
            meta.push_str(" · ");
        }
        meta.push_str(&p.family);
    }
    if !p.sku.is_empty() {
        if !meta.is_empty() {
            meta.push_str(" · ");
        }
        meta.push_str(&format!("SKU {}", p.sku));
    }
    if !meta.is_empty() {
        small_muted(ui, &meta);
    }
    faint(ui, &format!("{} · {} · {}", pkg.provider.name, pkg.provider.region, pkg.provider.version));
    ui.add_space(4.0);
}

// =====================================================================
// Preferences → Reagents
// =====================================================================

/// Content of the Reagents page of Preferences: the installed providers with their independent
/// switches (saved by stable provider id), each name a link to the provider's homepage, the
/// default reset and reload of local packages.
pub fn reagents_prefs_ui(ui: &mut Ui, st: &mut ReagentState, actions: &mut Vec<Action>) {
    faint(ui, tr("Choose which manufacturer catalogs are available in the Reagent Library and in search."));
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        theme::text_edit(ui, &mut st.prefs_query, tr("Search providers…"), 220.0);
        if !st.prefs_query.is_empty() && theme::soft_button(ui, tr("Clear")).clicked() {
            st.prefs_query.clear();
        }
        let mut reload = false;
        theme::right_row(ui, |ui| {
            if theme::soft_button(ui, tr("Refresh")).clicked() {
                reload = true;
            }
        });
        if reload {
            st.reload();
        }
    });
    ui.add_space(2.0);
    let enabled = st.effective();
    struct Row {
        id: String,
        name: String,
        region: String,
        version: String,
        count: usize,
        sources: usize,
        is_default: bool,
        diag: Option<String>,
        homepage: String,
    }
    let rows: Vec<Row> = st
        .registry
        .packages
        .iter()
        .filter(|p| st.registry.match_provider(&p.provider.id, &st.prefs_query))
        .map(|p| Row {
            id: p.provider.id.clone(),
            name: p.provider.name.clone(),
            region: if p.provider.region.is_empty() { "—".to_string() } else { p.provider.region.clone() },
            version: p.provider.version.clone(),
            count: p.products.len(),
            sources: p.sources.len(),
            is_default: reagents::DEFAULT_PROVIDERS.contains(&p.provider.id.as_str()),
            diag: st.registry.diagnostics.iter().find(|d| d.package == p.provider.id).map(|d| d.message.clone()),
            homepage: p.provider.homepage.clone(),
        })
        .collect();
    let orphan_diags: Vec<(String, String)> = st
        .registry
        .diagnostics
        .iter()
        .filter(|d| !st.registry.packages.iter().any(|p| p.provider.id == d.package))
        .map(|d| (d.package.clone(), d.message.clone()))
        .collect();
    let mut toggles: Vec<(String, bool)> = Vec::new();
    ScrollArea::vertical().id_salt("prefs_reagent_providers").max_height(136.0).auto_shrink([false, false]).show(ui, |ui| {
        ui.set_width(ui.available_width());
        if rows.is_empty() {
            ui.add_space(8.0);
            ui.label(RichText::new(tr("No provider matches the search.")).size(11.5).color(theme::TEXT_MUTED()));
        }
        for r in &rows {
            let mut on = enabled.contains(&r.id);
            let mut open_url: Option<String> = None;
            ui.horizontal(|ui| {
                if ui.checkbox(&mut on, "").changed() {
                    toggles.push((r.id.clone(), on));
                }
                // the provider name opens its official site (a source link for the catalog)
                let name = ui.link(RichText::new(&r.name).font(theme::bold(12.5)));
                if !r.homepage.is_empty() && name.on_hover_text(&r.homepage).clicked() {
                    open_url = Some(r.homepage.clone());
                }
                if r.is_default {
                    theme::badge(ui, tr("Default"), theme::ACCENT_SOFT(), theme::ACCENT_DARK());
                }
            });
            if let Some(url) = open_url {
                actions.push(Action::OpenUrl(url));
            }
            let meta = format!("{} · {} · {}", r.region, r.version, tf("{} products · {} sources", &[&r.count.to_string(), &r.sources.to_string()]));
            ui.horizontal(|ui| {
                ui.add_space(22.0);
                ui.add(egui::Label::new(RichText::new(meta).size(10.0).color(theme::TEXT_FAINT())).truncate());
            });
            if let Some(d) = &r.diag {
                ui.label(RichText::new(format!("· {}", d)).size(10.5).color(theme::AMBER()));
            }
            ui.add_space(2.0);
        }
        for (pkg, msg) in &orphan_diags {
            ui.add(egui::Label::new(RichText::new(format!("{} · {}", pkg, tf("Not loaded: {}", &[msg]))).size(10.5).color(theme::AMBER())).wrap());
        }
        ui.add_space(2.0);
    });
    for (id, on) in toggles {
        st.set_provider(&id, on);
    }
    ui.horizontal(|ui| {
        ui.label(RichText::new(tf("{} of {} providers enabled", &[&st.effective().len().to_string(), &st.registry.packages.len().to_string()])).size(10.5).color(theme::TEXT_FAINT()));
        let mut reset = false;
        theme::right_row(ui, |ui| {
            if theme::soft_button(ui, tr("Reset to Defaults")).clicked() {
                reset = true;
            }
        });
        if reset {
            st.reset_providers();
        }
    });
    if st.effective().is_empty() {
        ui.add(egui::Label::new(RichText::new(tr("No provider is enabled. The catalog is empty until you enable a provider.")).size(10.5).color(theme::AMBER())).wrap());
    }
}

// =====================================================================
// Reagent Library dialog
// =====================================================================

/// Draw the Reagent Library dialog. Returns false when the dialog asked to close.
pub fn reagent_dialog(ctx: &egui::Context, st: &mut ReagentState, actions: &mut Vec<Action>) -> bool {
    let mut closed = false;
    // narrower windows get a narrower dialog that still fits on screen
    let width = 820.0_f32.min((ctx.screen_rect().width() - 24.0).max(320.0));
    let (_, xclosed) = modal_icon(ctx, "reagent_dialog", Some(Icon::Prefs), tr("Reagent Library"), width, |ui| {
        ui.horizontal(|ui| {
            for t in ReagentTab::ALL {
                if tab_button(ui, tr(t.label()), st.tab == t) {
                    st.tab = t;
                    st.editing = None;
                    st.confirm_remove = None;
                    st.confirm_remove_snap = None;
                    st.refresh_preview = None;
                }
            }
            if ui.available_width() > 150.0 {
                theme::right_row(ui, |ui| {
                    let meta = tf("{} of {} providers enabled", &[&st.effective().len().to_string(), &st.registry.packages.len().to_string()]);
                    ui.label(RichText::new(meta).size(10.5).color(theme::TEXT_FAINT()));
                });
            }
        });
        ui.add_space(6.0);
        match st.tab {
            ReagentTab::Catalog => catalog_tab(ui, st, actions),
            ReagentTab::MyReagents => my_reagents_tab(ui, st, actions),
            ReagentTab::Snapshots => snapshots_tab(ui, st, actions),
            ReagentTab::Ladders => ladders_tab(ui, st),
        }
        ui.add_space(8.0);
        theme::hline(ui, theme::BORDER_SOFT());
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if !st.message.is_empty() {
                let color = if st.message_err { theme::RED() } else { theme::GREEN() };
                ui.add(egui::Label::new(RichText::new(&st.message).size(11.5).color(color)).wrap());
            }
            theme::right_row(ui, |ui| {
                if theme::primary_button(ui, tr("Close")).clicked() {
                    closed = true;
                }
            });
        });
    });
    !(closed || xclosed)
}

fn catalog_tab(ui: &mut Ui, st: &mut ReagentState, actions: &mut Vec<Action>) {
    let enabled = st.effective();
    filter_row(ui, st, tr("Search by name, alias, catalog number or brand…"));
    ui.add_space(6.0);
    if enabled.is_empty() {
        egui::Frame::NONE
            .fill(theme::BG_SOFT())
            .stroke(Stroke::new(1.0_f32, theme::BORDER_SOFT()))
            .corner_radius(8)
            .inner_margin(egui::Margin::symmetric(14, 22))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.vertical_centered(|ui| {
                    ui.label(RichText::new(tr("No reagent providers are enabled.")).size(13.0).color(theme::TEXT_MUTED()));
                    ui.add_space(4.0);
                    ui.label(RichText::new(tr("Enable providers in Preferences → Reagents to browse manufacturer catalogs.")).size(11.5).color(theme::TEXT_FAINT()));
                    ui.add_space(10.0);
                    if theme::primary_button(ui, tr("Open Preferences")).clicked() {
                        actions.push(Action::OpenReagentPrefsDialog);
                    }
                });
            });
        return;
    }
    let hits: Vec<Hit> = st.hits().into_iter().filter(|h| matches!(h, Hit::Product { .. })).collect();
    let mut new_sel: Option<Hit> = None;
    let list_w = (ui.available_width() * 0.42).clamp(150.0, 316.0);
    ui.horizontal_top(|ui| {
        egui::Frame::NONE
            .fill(theme::BG_SOFT())
            .stroke(Stroke::new(1.0_f32, theme::BORDER_SOFT()))
            .corner_radius(8)
            .inner_margin(egui::Margin::symmetric(8, 8))
            .show(ui, |ui| {
                ui.set_width(list_w);
                ui.set_min_height(372.0);
                ui.with_layout(Layout::top_down(Align::LEFT), |ui| {
                    ScrollArea::vertical().id_salt("reagent_catalog_list").max_height(372.0).auto_shrink([false, false]).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        let mut any = false;
                        for pkg in &st.registry.packages {
                            if !enabled.contains(&pkg.provider.id) {
                                continue;
                            }
                            let rows: Vec<&Product> = hits
                                .iter()
                                .filter_map(|h| match h {
                                    Hit::Product { provider, product_id } if *provider == pkg.provider.id => pkg.product(product_id),
                                    _ => None,
                                })
                                .collect();
                            if rows.is_empty() {
                                continue;
                            }
                            any = true;
                            ui.add_space(2.0);
                            ui.add(egui::Label::new(RichText::new(format!("{} ({})", pkg.provider.name, rows.len())).font(theme::bold(11.0)).color(theme::TEXT_FAINT())).truncate());
                            for p in rows {
                                let hit = Hit::Product { provider: pkg.provider.id.clone(), product_id: p.id.clone() };
                                let sel = st.selected.as_ref() == Some(&hit);
                                let bg = if sel { theme::ACCENT_SOFT() } else { Color32::TRANSPARENT };
                                let row = egui::Frame::NONE.fill(bg).inner_margin(egui::Margin::symmetric(6, 5)).corner_radius(6).show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    ui.horizontal(|ui| {
                                        ui.add(egui::Label::new(RichText::new(&p.name).font(theme::bold(12.0)).color(theme::TEXT())).truncate());
                                        theme::right_row(ui, |ui| {
                                            let lab = p.category.label();
                                            theme::badge(ui, &lab, theme::ACCENT_SOFT(), theme::ACCENT_DARK());
                                        });
                                    });
                                    let mut meta = String::new();
                                    if !p.brand.is_empty() {
                                        meta.push_str(&p.brand);
                                    }
                                    if !p.sku.is_empty() {
                                        if !meta.is_empty() {
                                            meta.push_str(" · ");
                                        }
                                        meta.push_str(&p.sku);
                                    }
                                    ui.add(egui::Label::new(RichText::new(meta).size(10.5).color(theme::TEXT_MUTED())).truncate());
                                });
                                let rr = row.response.rect;
                                let click = ui.interact(rr, ui.id().with(("reagent_row", pkg.provider.id.as_str(), p.id.as_str())), Sense::click());
                                if click.clicked() {
                                    new_sel = Some(hit);
                                }
                                if click.hovered() && !sel {
                                    ui.painter().rect_stroke(rr, 6.0, Stroke::new(1.0_f32, theme::BORDER_SOFT()), egui::StrokeKind::Inside);
                                }
                            }
                        }
                        if !any {
                            ui.add_space(28.0);
                            ui.vertical_centered(|ui| {
                                ui.label(RichText::new(tr("No product matches the search.")).size(12.5).color(theme::TEXT_MUTED()));
                            });
                        }
                    });
                });
            });
        ui.add_space(10.0);
        let detail = match &st.selected {
            Some(Hit::Product { provider, product_id }) => Some((provider.clone(), product_id.clone())),
            _ => None,
        };
        let mut copy_clicked = false;
        let mut snap_clicked = false;
        let mut open_url: Option<String> = None;
        ui.allocate_ui_with_layout(Vec2::new(ui.available_width(), 372.0), Layout::top_down(Align::LEFT), |ui| {
            ui.set_min_height(372.0);
            match detail.as_ref().and_then(|(_, pid)| st.registry.product(pid)) {
                Some((pkg, p)) => {
                    product_header(ui, p, pkg);
                    if let Some(rid) = product_card(ui, &st.registry, p, pkg.source(&p.source), &mut open_url) {
                        if let Some((rp, _)) = st.registry.product(&rid) {
                            new_sel = Some(Hit::Product { provider: rp.provider.id.clone(), product_id: rid });
                        }
                    }
                    ui.add_space(10.0);
                    ui.horizontal_wrapped(|ui| {
                        if theme::soft_button(ui, tr("Copy to My Reagents")).clicked() {
                            copy_clicked = true;
                        }
                        let has_project = st.project_dir.is_some();
                        if primary_enabled(ui, tr("Record in Project"), has_project) {
                            snap_clicked = true;
                        }
                    });
                    if st.project_dir.is_none() {
                        ui.add_space(4.0);
                        faint(ui, tr("Open a project to record reagent snapshots."));
                    }
                }
                None => {
                    ui.add_space(10.0);
                    ui.label(RichText::new(tr("Select a product to see its details.")).size(12.0).color(theme::TEXT_FAINT()));
                }
            }
        });
        if let Some(url) = open_url {
            actions.push(Action::OpenUrl(url));
        }
        if copy_clicked {
            if let Some((prov, pid)) = &detail {
                st.copy_to_personal(prov, pid);
            }
        }
        if snap_clicked {
            if let Some((prov, pid)) = &detail {
                st.record_snapshot(prov, pid);
            }
        }
        if let Some(h) = new_sel {
            st.selected = Some(h);
        }
    });
}

fn my_reagents_tab(ui: &mut Ui, st: &mut ReagentState, actions: &mut Vec<Action>) {
    if st.personal_load_failed {
        if let Some(err) = st.personal.error.clone() {
            if error_banner(ui, &tf("My Reagents could not be read: {}", &[&err]), tr("Retry")) {
                st.reload_personal();
            }
        }
    } else if let Some(err) = st.personal.error.clone() {
        if error_banner(ui, &tf("Could not save My Reagents: {}", &[&err]), tr("Retry")) {
            st.retry_personal_save();
        }
    }
    filter_row(ui, st, tr("Search my reagents…"));
    ui.add_space(6.0);

    let hits = st.hits();
    let mut ids: Vec<String> = hits
        .iter()
        .filter_map(|h| match h {
            Hit::Personal { id } => Some(id.clone()),
            _ => None,
        })
        .collect();
    // favourites first, keeping the library order inside each group
    ids.sort_by_key(|id| !st.personal.items.iter().find(|r| &r.id == id).map(|r| r.favorite).unwrap_or(false));

    let mut new_sel: Option<String> = None;
    let mut fav_toggle: Option<String> = None;
    let mut add_clicked = false;
    let mut cancel_new = false;
    let mut toggle_transfer = false;
    let mut edit_clicked = false;
    let mut ask_remove_clicked = false;
    let mut confirm_remove_clicked = false;
    let mut cancel_remove_clicked = false;
    let mut cancel_edit = false;
    let mut save_clicked = false;
    let mut open_url: Option<String> = None;
    let mut import_clicked = false;

    let left_w = (ui.available_width() * 0.42).clamp(170.0, 280.0);
    ui.horizontal_top(|ui| {
        // ---- left column: actions, new-reagent form, list ----
        ui.allocate_ui_with_layout(Vec2::new(left_w, 372.0), Layout::top_down(Align::LEFT), |ui| {
            ui.horizontal(|ui| {
                if theme::soft_button(ui, tr("+ New reagent")).clicked() {
                    st.new_open = !st.new_open;
                }
                theme::right_row(ui, |ui| {
                    if theme::soft_button(ui, tr("Export / Import…")).clicked() {
                        toggle_transfer = true;
                    }
                });
            });
            if st.new_open {
                ui.add_space(4.0);
                egui::Frame::NONE
                    .fill(theme::BG_SOFT())
                    .stroke(Stroke::new(1.0_f32, theme::BORDER_SOFT()))
                    .corner_radius(8)
                    .inner_margin(egui::Margin::symmetric(8, 6))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(RichText::new(tr("New reagent")).font(theme::bold(12.0)).color(theme::TEXT()));
                        let ew = (ui.available_width() - 70.0).clamp(80.0, 150.0);
                        ui.horizontal(|ui| {
                            field_label(ui, tr("Name"));
                            theme::text_edit(ui, &mut st.new_name, tr("e.g. Lab Taq"), ew);
                        });
                        ui.horizontal(|ui| {
                            field_label(ui, tr("Brand"));
                            theme::text_edit(ui, &mut st.new_brand, tr("optional"), ew);
                        });
                        ui.horizontal_wrapped(|ui| {
                            for code in Category::all_codes() {
                                let label = Category::from_code(code).label();
                                if chip(ui, &label, st.new_category == code) {
                                    st.new_category = code.to_string();
                                }
                            }
                        });
                        ui.horizontal(|ui| {
                            if theme::primary_button(ui, tr("Add")).clicked() {
                                add_clicked = true;
                            }
                            if theme::soft_button(ui, tr("Cancel")).clicked() {
                                cancel_new = true;
                            }
                        });
                    });
            }
            ui.add_space(4.0);
            egui::Frame::NONE
                .fill(theme::BG_SOFT())
                .stroke(Stroke::new(1.0_f32, theme::BORDER_SOFT()))
                .corner_radius(8)
                .inner_margin(egui::Margin::symmetric(8, 8))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    let h = if st.new_open { 210.0 } else { 300.0 };
                    ScrollArea::vertical().id_salt("my_reagents_list").max_height(h).auto_shrink([false, false]).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        if st.personal.items.is_empty() {
                            ui.add_space(18.0);
                            ui.vertical_centered(|ui| {
                                ui.label(RichText::new(tr("The personal library is empty.")).size(12.5).color(theme::TEXT_MUTED()));
                                ui.add_space(4.0);
                                ui.add(egui::Label::new(RichText::new(tr("Create a reagent with “New reagent”, or copy a catalog product from the Catalog tab.")).size(11.0).color(theme::TEXT_FAINT())).wrap());
                            });
                        } else if ids.is_empty() {
                            ui.add_space(18.0);
                            ui.vertical_centered(|ui| {
                                ui.label(RichText::new(tr("No product matches the search.")).size(12.5).color(theme::TEXT_MUTED()));
                            });
                        }
                        for id in &ids {
                            let Some(r) = st.personal.items.iter().find(|r| &r.id == id) else { continue };
                            let sel = st.selected == Some(Hit::Personal { id: r.id.clone() });
                            let bg = if sel { theme::ACCENT_SOFT() } else { Color32::TRANSPARENT };
                            let fav = r.favorite;
                            let row = egui::Frame::NONE.fill(bg).inner_margin(egui::Margin::symmetric(6, 5)).corner_radius(6).show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.horizontal(|ui| {
                                    let star = egui::Button::new(RichText::new(if fav { "★" } else { "☆" }).size(12.5).color(if fav { theme::AMBER() } else { theme::TEXT_FAINT() }))
                                        .fill(Color32::TRANSPARENT)
                                        .stroke(Stroke::NONE)
                                        .corner_radius(4);
                                    if ui.add(star).on_hover_text(tr("Favorite")).clicked() {
                                        fav_toggle = Some(r.id.clone());
                                    }
                                    ui.add(egui::Label::new(RichText::new(&r.name).font(theme::bold(12.0)).color(theme::TEXT())).truncate());
                                    theme::right_row(ui, |ui| {
                                        let lab = r.category.label();
                                        theme::badge(ui, &lab, theme::ACCENT_SOFT(), theme::ACCENT_DARK());
                                    });
                                });
                                let mut meta = String::new();
                                if !r.brand.is_empty() {
                                    meta.push_str(&r.brand);
                                }
                                if !r.sku.is_empty() {
                                    if !meta.is_empty() {
                                        meta.push_str(" · ");
                                    }
                                    meta.push_str(&r.sku);
                                }
                                if r.lineage.is_some() {
                                    if !meta.is_empty() {
                                        meta.push_str(" · ");
                                    }
                                    meta.push_str(tr("Copied"));
                                }
                                ui.add(egui::Label::new(RichText::new(meta).size(10.5).color(theme::TEXT_MUTED())).truncate());
                            });
                            let rr = row.response.rect;
                            let click = ui.interact(rr, ui.id().with(("my_reagent_row", r.id.as_str())), Sense::click());
                            if click.clicked() {
                                new_sel = Some(r.id.clone());
                            }
                            if click.hovered() && !sel {
                                ui.painter().rect_stroke(rr, 6.0, Stroke::new(1.0_f32, theme::BORDER_SOFT()), egui::StrokeKind::Inside);
                            }
                        }
                    });
                });
        });
        ui.add_space(10.0);
        // ---- right column: edit form or details ----
        ui.allocate_ui_with_layout(Vec2::new(ui.available_width(), 372.0), Layout::top_down(Align::LEFT), |ui| {
            ui.set_min_height(372.0);
            if let Some(edit) = st.editing.as_mut() {
                ui.label(RichText::new(tr("Edit")).font(theme::bold(12.5)).color(theme::TEXT()));
                ui.add_space(4.0);
                let ew = (ui.available_width() - 90.0).clamp(120.0, 300.0);
                egui::Grid::new("personal_edit_grid").num_columns(2).spacing([8.0, 4.0]).show(ui, |ui| {
                    field_label(ui, tr("Name"));
                    theme::text_edit(ui, &mut edit.name, tr("e.g. Lab Taq"), ew);
                    ui.end_row();
                    field_label(ui, tr("Brand"));
                    theme::text_edit(ui, &mut edit.brand, tr("optional"), ew);
                    ui.end_row();
                    field_label(ui, tr("Family"));
                    theme::text_edit(ui, &mut edit.family, tr("optional"), ew);
                    ui.end_row();
                    field_label(ui, tr("Category"));
                    ui.horizontal_wrapped(|ui| {
                        for code in Category::all_codes() {
                            let label = Category::from_code(code).label();
                            if chip(ui, &label, edit.category == code) {
                                edit.category = code.to_string();
                            }
                        }
                    });
                    ui.end_row();
                    field_label(ui, "SKU");
                    theme::text_edit(ui, &mut edit.sku, tr("optional"), ew);
                    ui.end_row();
                    field_label(ui, tr("Aliases"));
                    theme::text_edit(ui, &mut edit.aliases, tr("Aliases (comma-separated)"), ew);
                    ui.end_row();
                    field_label(ui, tr("Description"));
                    theme::text_edit(ui, &mut edit.description, tr("optional"), ew);
                    ui.end_row();
                    field_label(ui, tr("Attributes"));
                    ui.add(egui::TextEdit::multiline(&mut edit.attributes).hint_text(RichText::new(tr("Attributes (one name=value per line)")).color(theme::TEXT_FAINT())).desired_width(ew).desired_rows(3).font(theme::mono(11.5)));
                    ui.end_row();
                });
                ui.checkbox(&mut edit.favorite, tr("Favorite"));
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if theme::primary_button(ui, tr("Save")).clicked() {
                        save_clicked = true;
                    }
                    if theme::soft_button(ui, tr("Cancel")).clicked() {
                        cancel_edit = true;
                    }
                });
            } else if let Some(sel_id) = match &st.selected {
                Some(Hit::Personal { id }) => Some(id.clone()),
                _ => None,
            } {
                match st.personal.items.iter().find(|r| r.id == sel_id) {
                    Some(r) => {
                        ui.horizontal(|ui| {
                            ui.add(egui::Label::new(RichText::new(&r.name).font(theme::bold(14.5)).color(theme::TEXT())).wrap());
                            theme::right_row(ui, |ui| {
                                let lab = r.category.label();
                                theme::badge(ui, &lab, theme::ACCENT_SOFT(), theme::ACCENT_DARK());
                            });
                        });
                        let mut meta = String::new();
                        if !r.brand.is_empty() {
                            meta.push_str(&r.brand);
                        }
                        if !r.family.is_empty() {
                            if !meta.is_empty() {
                                meta.push_str(" · ");
                            }
                            meta.push_str(&r.family);
                        }
                        if !r.sku.is_empty() {
                            if !meta.is_empty() {
                                meta.push_str(" · ");
                            }
                            meta.push_str(&format!("SKU {}", r.sku));
                        }
                        if !meta.is_empty() {
                            small_muted(ui, &meta);
                        }
                        if r.favorite {
                            ui.label(RichText::new("★").size(12.0).color(theme::AMBER()));
                        }
                        ui.add_space(3.0);
                        if !r.description.is_empty() {
                            ui.add(egui::Label::new(RichText::new(&r.description).size(12.0).color(theme::TEXT())).wrap());
                            ui.add_space(2.0);
                        }
                        if !r.aliases.is_empty() {
                            small_muted(ui, &tf("Also known as: {}", &[&r.aliases.join(", ")]));
                        }
                        for (k, v) in &r.attributes {
                            small_muted(ui, &format!("{}: {}", k, v));
                        }
                        if let Some(l) = &r.lineage {
                            ui.add_space(6.0);
                            ui.label(RichText::new(tr("Copied from")).font(theme::bold(11.0)).color(theme::TEXT_MUTED()));
                            faint(ui, &tf("{} · {} · catalog {} · {}", &[&l.provider, &l.product_id, &l.catalog_version, &l.copied_at]));
                            if !l.source_url.is_empty() {
                                if ui.link(RichText::new(&l.source_url).size(10.5)).clicked() {
                                    open_url = Some(l.source_url.clone());
                                }
                            }
                        }
                        ui.add_space(10.0);
                        if st.confirm_remove.as_deref() == Some(r.id.as_str()) {
                            ui.horizontal(|ui| {
                                if theme::primary_button(ui, tr("Confirm remove")).clicked() {
                                    confirm_remove_clicked = true;
                                }
                                if theme::soft_button(ui, tr("Cancel")).clicked() {
                                    cancel_remove_clicked = true;
                                }
                            });
                        } else {
                            ui.horizontal(|ui| {
                                if theme::primary_button(ui, tr("Edit")).clicked() {
                                    edit_clicked = true;
                                }
                                if theme::soft_button(ui, tr("Remove")).clicked() {
                                    ask_remove_clicked = true;
                                }
                            });
                        }
                    }
                    None => {
                        ui.add_space(10.0);
                        ui.label(RichText::new(tr("Select a reagent to see its details.")).size(12.0).color(theme::TEXT_FAINT()));
                    }
                }
            } else {
                ui.add_space(10.0);
                ui.label(RichText::new(tr("Select a reagent to see its details.")).size(12.0).color(theme::TEXT_FAINT()));
            }
        });
    });
    if let Some(id) = new_sel {
        st.selected = Some(Hit::Personal { id });
        st.editing = None;
        st.confirm_remove = None;
    }
    if let Some(id) = fav_toggle {
        st.toggle_favorite(&id);
    }
    if add_clicked {
        st.add_custom();
    }
    if cancel_new {
        st.new_open = false;
        st.new_name.clear();
        st.new_brand.clear();
    }
    if toggle_transfer {
        if st.show_transfer {
            st.show_transfer = false;
        } else {
            st.begin_export();
        }
    }
    if edit_clicked {
        if let Some(Hit::Personal { id }) = &st.selected {
            let id = id.clone();
            st.begin_edit(&id);
        }
    }
    if save_clicked {
        st.save_edit();
    }
    if cancel_edit {
        st.editing = None;
    }
    if ask_remove_clicked {
        if let Some(Hit::Personal { id }) = &st.selected {
            st.confirm_remove = Some(id.clone());
        }
    }
    if cancel_remove_clicked {
        st.confirm_remove = None;
    }
    if confirm_remove_clicked {
        if let Some(id) = st.confirm_remove.clone() {
            st.remove_personal(&id);
        }
    }
    if let Some(url) = open_url {
        actions.push(Action::OpenUrl(url));
    }

    // ---- export / import panel ----
    if st.show_transfer {
        ui.add_space(8.0);
        egui::Frame::NONE
            .fill(theme::BG_SOFT())
            .stroke(Stroke::new(1.0_f32, theme::BORDER_SOFT()))
            .corner_radius(8)
            .inner_margin(egui::Margin::symmetric(10, 8))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label(RichText::new(tr("Export")).font(theme::bold(11.5)).color(theme::TEXT_MUTED()));
                    if theme::soft_button(ui, tr("Copy JSON")).clicked() {
                        actions.push(Action::CopyText { text: st.export_text.clone(), label: "My Reagents JSON".to_string() });
                    }
                    if theme::soft_button(ui, tr("Refresh")).clicked() {
                        st.export_text = st.personal.export_json();
                    }
                });
                ui.add(egui::TextEdit::multiline(&mut st.export_text).desired_width(f32::INFINITY).desired_rows(3).font(theme::mono(11.0)).code_editor());
                ui.add_space(6.0);
                ui.label(RichText::new(tr("Import")).font(theme::bold(11.5)).color(theme::TEXT_MUTED()));
                ui.add(
                    egui::TextEdit::multiline(&mut st.import_text)
                        .hint_text(RichText::new(tr("Paste exported JSON here")).color(theme::TEXT_FAINT()))
                        .desired_width(f32::INFINITY)
                        .desired_rows(3)
                        .font(theme::mono(11.0)),
                );
                ui.add_space(4.0);
                if theme::primary_button(ui, tr("Import JSON")).clicked() {
                    import_clicked = true;
                }
            });
    }
    if import_clicked {
        st.do_import();
    }
}

fn snapshots_tab(ui: &mut Ui, st: &mut ReagentState, actions: &mut Vec<Action>) {
    if st.project_dir.is_none() {
        egui::Frame::NONE
            .fill(theme::BG_SOFT())
            .stroke(Stroke::new(1.0_f32, theme::BORDER_SOFT()))
            .corner_radius(8)
            .inner_margin(egui::Margin::symmetric(14, 22))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.vertical_centered(|ui| {
                    ui.label(RichText::new(tr("Open a project to keep reagent snapshots with it.")).size(13.0).color(theme::TEXT_MUTED()));
                    ui.add_space(4.0);
                    ui.add(
                        egui::Label::new(
                            RichText::new(tr("A snapshot records the product, its source and the catalog version in the project folder; it stays readable when the provider is disabled, removed or updated."))
                                .size(11.5)
                                .color(theme::TEXT_FAINT()),
                        )
                        .wrap(),
                    );
                });
            });
        return;
    }
    if st.snap_load_failed {
        if let Some(err) = st.snapshots.error.clone() {
            if error_banner(ui, &tf("The snapshot store could not be read: {}", &[&err]), tr("Retry")) {
                st.reload_snapshots();
            }
        }
    } else if let Some(err) = st.snapshots.error.clone() {
        if error_banner(ui, &tf("Could not save the project snapshots: {}", &[&err]), tr("Retry")) {
            st.retry_snapshots_save();
        }
    }
    if st.snap_sel.is_none() && !st.snap_load_failed && !st.snapshots.snapshots.is_empty() {
        let id = st.snapshots.snapshots[0].snapshot_id.clone();
        st.select_snapshot(&id);
    }
    let rows: Vec<(String, String, String, String, bool)> = st
        .snapshots
        .snapshots
        .iter()
        .map(|s| (s.snapshot_id.clone(), s.product.name.clone(), s.provider.name.clone(), s.recorded_version.clone(), st.snapshots.outdated(&s.snapshot_id, &st.registry)))
        .collect();
    let mut new_sel: Option<String> = None;
    let mut save_note = false;
    let mut check_clicked = false;
    let mut apply_clicked = false;
    let mut keep_clicked = false;
    let mut ask_remove_clicked = false;
    let mut confirm_remove_clicked = false;
    let mut cancel_remove_clicked = false;
    let mut open_url: Option<String> = None;

    let left_w = (ui.available_width() * 0.42).clamp(170.0, 280.0);
    ui.horizontal_top(|ui| {
        // ---- left column: snapshot list ----
        egui::Frame::NONE
            .fill(theme::BG_SOFT())
            .stroke(Stroke::new(1.0_f32, theme::BORDER_SOFT()))
            .corner_radius(8)
            .inner_margin(egui::Margin::symmetric(8, 8))
            .show(ui, |ui| {
                ui.set_width(left_w);
                ui.set_min_height(372.0);
                ui.with_layout(Layout::top_down(Align::LEFT), |ui| {
                    ScrollArea::vertical().id_salt("reagent_snapshot_list").max_height(372.0).auto_shrink([false, false]).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        if rows.is_empty() {
                            ui.add_space(24.0);
                            ui.vertical_centered(|ui| {
                                ui.label(RichText::new(tr("No reagent snapshots in this project yet.")).size(12.5).color(theme::TEXT_MUTED()));
                                ui.add_space(4.0);
                                ui.add(egui::Label::new(RichText::new(tr("Select a catalog product and choose “Record in Project”.")).size(11.0).color(theme::TEXT_FAINT())).wrap());
                            });
                        }
                        for (id, name, provider, version, outdated) in &rows {
                            let sel = st.snap_sel.as_deref() == Some(id.as_str());
                            let bg = if sel { theme::ACCENT_SOFT() } else { Color32::TRANSPARENT };
                            let row = egui::Frame::NONE.fill(bg).inner_margin(egui::Margin::symmetric(6, 5)).corner_radius(6).show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.horizontal(|ui| {
                                    ui.add(egui::Label::new(RichText::new(name).font(theme::bold(12.0)).color(theme::TEXT())).truncate());
                                    if *outdated {
                                        theme::right_row(ui, |ui| {
                                            theme::badge(ui, tr("Update available"), theme::AMBER_SOFT(), theme::AMBER());
                                        });
                                    }
                                });
                                ui.add(egui::Label::new(RichText::new(format!("{} · {}", provider, version)).size(10.5).color(theme::TEXT_MUTED())).truncate());
                            });
                            let rr = row.response.rect;
                            let click = ui.interact(rr, ui.id().with(("snap_row", id.as_str())), Sense::click());
                            if click.clicked() {
                                new_sel = Some(id.clone());
                            }
                            if click.hovered() && !sel {
                                ui.painter().rect_stroke(rr, 6.0, Stroke::new(1.0_f32, theme::BORDER_SOFT()), egui::StrokeKind::Inside);
                            }
                        }
                    });
                });
            });
        ui.add_space(10.0);
        // ---- right column: recorded copy, provenance, note and refresh ----
        ui.allocate_ui_with_layout(Vec2::new(ui.available_width(), 372.0), Layout::top_down(Align::LEFT), |ui| {
            ui.set_min_height(372.0);
            let sn = st.snap_sel.as_ref().and_then(|id| st.snapshots.get(id)).cloned();
            match sn {
                Some(sn) => {
                    ui.horizontal(|ui| {
                        ui.add(egui::Label::new(RichText::new(&sn.product.name).font(theme::bold(14.5)).color(theme::TEXT())).wrap());
                        theme::right_row(ui, |ui| {
                            let lab = sn.product.category.label();
                            theme::badge(ui, &lab, theme::ACCENT_SOFT(), theme::ACCENT_DARK());
                        });
                    });
                    faint(ui, &format!("{}  ·  {}", sn.snapshot_id, sn.product.id));
                    ui.add_space(3.0);
                    small_muted(ui, &format!("{} ({}) · {}", sn.provider.name, sn.provider.id, sn.provider.region));
                    let installed = st.registry.package(&sn.provider.id);
                    match installed {
                        None => {
                            faint(ui, tr("The provider is not installed. The recorded snapshot stays readable."));
                        }
                        Some(pkg) if pkg.provider.version != sn.recorded_version => {
                            ui.add(egui::Label::new(RichText::new(tf("Installed catalog: {}", &[&pkg.provider.version])).size(10.5).color(theme::AMBER())).wrap());
                        }
                        _ => {}
                    }
                    faint(ui, &tf("Recorded {} · catalog {}", &[&sn.recorded_at, &sn.recorded_version]));
                    ui.add_space(5.0);
                    let _ = product_card(ui, &st.registry, &sn.product, sn.source.as_ref(), &mut open_url);

                    ui.add_space(8.0);
                    theme::hline(ui, theme::BORDER_SOFT());
                    ui.add_space(6.0);
                    field_label(ui, tr("Note"));
                    let nw = (ui.available_width() - 4.0).clamp(120.0, 330.0);
                    theme::text_edit(ui, &mut st.snap_note, tr("optional"), nw);
                    ui.add_space(3.0);
                    field_label(ui, tr("Overrides"));
                    let ow = (ui.available_width() - 4.0).clamp(120.0, 360.0);
                    ui.add(
                        egui::TextEdit::multiline(&mut st.snap_overrides)
                            .hint_text(RichText::new(tr("Overrides (one name=value per line)")).color(theme::TEXT_FAINT()))
                            .desired_width(ow)
                            .desired_rows(2)
                            .font(theme::mono(11.5)),
                    );
                    ui.add_space(4.0);
                    ui.horizontal_wrapped(|ui| {
                        let changed = st.snap_note != sn.note || parse_pairs(&st.snap_overrides).map(|p| p != sn.overrides).unwrap_or(true);
                        if primary_enabled(ui, tr("Save note"), changed) {
                            save_note = true;
                        }
                        if theme::soft_button(ui, tr("Check for updates")).clicked() {
                            check_clicked = true;
                        }
                    });
                    if let Some((pid, changes)) = &st.refresh_preview {
                        if pid == &sn.snapshot_id {
                            ui.add_space(6.0);
                            egui::Frame::NONE
                                .fill(theme::AMBER_SOFT())
                                .stroke(Stroke::new(1.0_f32, theme::AMBER_BORDER()))
                                .corner_radius(6)
                                .inner_margin(egui::Margin::symmetric(8, 6))
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    ui.label(RichText::new(tr("Changes in the installed catalog")).font(theme::bold(11.5)).color(theme::TEXT()));
                                    for c in changes {
                                        ui.add(egui::Label::new(RichText::new(format!("• {}", c)).size(11.0).color(theme::TEXT())).wrap());
                                    }
                                    faint(ui, tr("Changes are applied only when you choose “Apply refresh”."));
                                    ui.add_space(3.0);
                                    ui.horizontal(|ui| {
                                        if theme::primary_button(ui, tr("Apply refresh")).clicked() {
                                            apply_clicked = true;
                                        }
                                        if theme::soft_button(ui, tr("Keep recorded copy")).clicked() {
                                            keep_clicked = true;
                                        }
                                    });
                                });
                        }
                    }
                    ui.add_space(8.0);
                    if st.confirm_remove_snap.as_deref() == Some(sn.snapshot_id.as_str()) {
                        ui.horizontal(|ui| {
                            if theme::primary_button(ui, tr("Confirm remove")).clicked() {
                                confirm_remove_clicked = true;
                            }
                            if theme::soft_button(ui, tr("Cancel")).clicked() {
                                cancel_remove_clicked = true;
                            }
                        });
                    } else if theme::soft_button(ui, tr("Remove snapshot")).clicked() {
                        ask_remove_clicked = true;
                    }
                }
                None => {
                    ui.add_space(10.0);
                    ui.label(RichText::new(tr("Select a snapshot to see its details.")).size(12.0).color(theme::TEXT_FAINT()));
                }
            }
        });
    });
    if let Some(url) = open_url {
        actions.push(Action::OpenUrl(url));
    }
    if let Some(id) = new_sel {
        st.select_snapshot(&id);
        return;
    }
    let sid = st.snap_sel.clone();
    if let Some(id) = &sid {
        if save_note {
            st.save_snap_note(id);
        }
        if check_clicked {
            st.check_refresh(id);
        }
        if apply_clicked {
            st.apply_refresh(id);
        }
        if keep_clicked {
            st.refresh_preview = None;
        }
        // two-step remove: the first click asks for confirmation, the second removes
        if ask_remove_clicked {
            st.confirm_remove_snap = Some(id.clone());
        }
        if cancel_remove_clicked {
            st.confirm_remove_snap = None;
        }
        if confirm_remove_clicked && st.confirm_remove_snap.as_deref() == Some(id.as_str()) {
            st.remove_snapshot(id);
        }
    }
}

/// Ladders tab: the built-in 1 kb ladder and the user's own DNA ladders (`my_ladders.json`),
/// offered by Simulate Agarose Gel.
fn ladders_tab(ui: &mut Ui, st: &mut ReagentState) {
    let builtin = Ladder::builtin();
    let bands_text = |sizes: &[usize]| sizes.iter().map(|s| s.to_string()).collect::<Vec<_>>().join(", ");
    ui.label(RichText::new(tr("DNA ladders offered by Simulate Agarose Gel.")).size(11.5).color(theme::TEXT_MUTED()));
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        ui.label(RichText::new(format!("{}  ·  {}", builtin.name, tf("{} bands", &[&builtin.sizes.len().to_string()]))).size(12.0).color(theme::TEXT()));
        ui.label(RichText::new(tr("(built-in)")).size(11.0).color(theme::TEXT_FAINT()));
    });
    ui.add(egui::Label::new(RichText::new(bands_text(&builtin.sizes)).size(10.5).color(theme::TEXT_FAINT())).wrap());
    ui.add_space(8.0);
    if st.ladders.load_failed {
        let msg = tf("The ladder file could not be loaded: {}", &[st.ladders.error.as_deref().unwrap_or("")]);
        ui.add(egui::Label::new(RichText::new(msg).size(11.5).color(theme::AMBER())).wrap());
        return;
    }
    let mut remove_idx: Option<usize> = None;
    for (i, l) in st.ladders.custom.iter().enumerate() {
        egui::Frame::NONE
            .fill(theme::BG_SOFT())
            .stroke(Stroke::new(1.0_f32, theme::BORDER_SOFT()))
            .corner_radius(6)
            .inner_margin(egui::Margin::symmetric(8, 5))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label(RichText::new(&l.name).font(theme::bold(12.0)).color(theme::TEXT()));
                    ui.label(RichText::new(tf("{} bands", &[&l.sizes.len().to_string()])).size(11.0).color(theme::TEXT_MUTED()));
                    theme::right_row(ui, |ui| {
                        if theme::soft_button(ui, tr("Remove")).clicked() {
                            remove_idx = Some(i);
                        }
                    });
                });
                ui.add(egui::Label::new(RichText::new(bands_text(&l.sizes)).size(10.5).color(theme::TEXT_MUTED())).wrap());
            });
        ui.add_space(4.0);
    }
    if let Some(i) = remove_idx {
        let name = st.ladders.custom[i].name.clone();
        if st.ladders.remove(i) {
            st.set_message(tf("Ladder “{}” removed", &[&name]), false);
        } else {
            st.set_message(tr("The ladder file could not be saved."), true);
        }
    }
    ui.add_space(6.0);
    let mut add_clicked = false;
    ui.horizontal(|ui| {
        field_label(ui, tr("Name"));
        theme::text_edit(ui, &mut st.ladder_name, "100 bp Ladder", 150.0);
        ui.add_space(8.0);
        field_label(ui, tr("Bands (bp)"));
        theme::text_edit(ui, &mut st.ladder_bands, "1500, 1000, 900, 800…", 250.0);
        ui.add_space(8.0);
        add_clicked = theme::soft_button(ui, tr("Add")).clicked();
    });
    if add_clicked {
        match st.ladders.add(&st.ladder_name, &st.ladder_bands) {
            Ok(()) => {
                let name = st.ladder_name.trim().to_string();
                st.ladder_name.clear();
                st.ladder_bands.clear();
                st.set_message(tf("Ladder “{}” saved", &[&name]), false);
            }
            Err(e) => st.set_message(tr(e), true),
        }
    }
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

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("genecraft_reagents_ui_{}_{}", tag, std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn state_with_personal(dir: &std::path::Path) -> ReagentState {
        let personal = PersonalLibrary::load(dir.join("my_reagents.json"));
        ReagentState::with_parts(Registry::installed(None), None, None, personal)
    }

    fn frame_dialog(ctx: &egui::Context, st: &mut ReagentState, actions: &mut Vec<Action>, events: Vec<egui::Event>, size: Vec2) -> (egui::FullOutput, bool) {
        let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)), events, ..Default::default() };
        let mut open = true;
        let out = ctx.run(input, |ctx| {
            open = reagent_dialog(ctx, st, actions);
        });
        (out, open)
    }

    fn click_at(ctx: &egui::Context, at: egui::Pos2, st: &mut ReagentState, actions: &mut Vec<Action>, size: Vec2) -> (egui::FullOutput, bool) {
        let press = egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed: true, modifiers: egui::Modifiers::NONE };
        let release = egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed: false, modifiers: egui::Modifiers::NONE };
        let _ = frame_dialog(ctx, st, actions, vec![egui::Event::PointerMoved(at), press], size);
        frame_dialog(ctx, st, actions, vec![release], size)
    }

    fn frame_prefs(ctx: &egui::Context, st: &mut ReagentState, events: Vec<egui::Event>) -> egui::FullOutput {
        let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(640.0, 420.0))), events, ..Default::default() };
        ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                ui.allocate_ui_with_layout(Vec2::new(446.0, 260.0), Layout::top_down(Align::Min), |ui| {
                    ui.set_width(446.0);
                    let mut acts: Vec<Action> = Vec::new();
                    reagents_prefs_ui(ui, st, &mut acts);
                });
            });
        })
    }

    fn click_prefs(ctx: &egui::Context, at: egui::Pos2, st: &mut ReagentState) -> egui::FullOutput {
        let press = egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed: true, modifiers: egui::Modifiers::NONE };
        let release = egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed: false, modifiers: egui::Modifiers::NONE };
        let _ = frame_prefs(ctx, st, vec![egui::Event::PointerMoved(at), press]);
        frame_prefs(ctx, st, vec![release])
    }

    #[test]
    fn preferences_reagents_page_lists_providers_and_resets_to_defaults() {
        let dir = temp_dir("prefs");
        let mut st = state_with_personal(&dir);
        let ctx = test_ctx();
        let _ = frame_prefs(&ctx, &mut st, Vec::new());
        let out = frame_prefs(&ctx, &mut st, Vec::new());
        let all = texts(&out.shapes);
        // the list scrolls inside the settings page: the first providers and the switches are shown
        assert!(all.iter().any(|s| s == "Bio-Rad"), "provider name shown: {:?}", all);
        assert!(all.iter().any(|s| s == "Reset to Defaults"));
        assert!(all.iter().any(|s| s == "3 of 18 providers enabled"), "{:?}", all);
        // searching the provider list finds any installed provider by name or alias
        st.prefs_query = "NEB".to_string();
        let out = frame_prefs(&ctx, &mut st, Vec::new());
        let all = texts(&out.shapes);
        assert!(all.iter().any(|s| s == "New England Biolabs (NEB)"), "NEB found by alias: {:?}", all);
        assert!(!all.iter().any(|s| s == "Bio-Rad"), "others filtered out: {:?}", all);
        st.prefs_query.clear();
        assert_eq!(st.effective(), vec!["neb".to_string(), "thermo-fisher".to_string(), "takara".to_string()]);
        // independent switches saved by stable provider id: enable a European provider, turn a default off
        st.set_provider("solis", true);
        st.set_provider("takara", false);
        assert_eq!(st.saved_providers, Some(vec!["neb".to_string(), "solis".to_string(), "thermo-fisher".to_string()]));
        let out = frame_prefs(&ctx, &mut st, Vec::new());
        let all = texts(&out.shapes);
        assert!(all.iter().any(|s| s == "3 of 18 providers enabled"), "{:?}", all);
        // the search narrows the list to matching providers (here by an alias of Solis BioDyne)
        st.prefs_query = "FIREPol".to_string();
        let out = frame_prefs(&ctx, &mut st, Vec::new());
        let all = texts(&out.shapes);
        assert!(all.iter().any(|s| s == "Solis BioDyne"), "{:?}", all);
        assert!(!all.iter().any(|s| s == "Takara Bio"), "filtered out: {:?}", all);
        // an explicit empty selection stays empty (it is not replaced by the defaults)
        st.prefs_query.clear();
        let ids: Vec<String> = st.registry.packages.iter().map(|p| p.provider.id.clone()).collect();
        for id in ids {
            st.set_provider(&id, false);
        }
        assert_eq!(st.saved_providers, Some(Vec::new()));
        assert!(st.effective().is_empty());
        let out = frame_prefs(&ctx, &mut st, Vec::new());
        let all = texts(&out.shapes);
        assert!(all.iter().any(|s| s == "0 of 18 providers enabled"), "{:?}", all);
        assert!(all.iter().any(|s| s.contains("No provider is enabled")), "{:?}", all);
        // Reset to Defaults drops the saved selection back to the built-in default set
        let r = text_rect(&out.shapes, "Reset to Defaults").expect("the reset button");
        let _ = click_prefs(&ctx, r.center(), &mut st);
        assert_eq!(st.saved_providers, None, "reset drops the saved selection");
        let out = frame_prefs(&ctx, &mut st, Vec::new());
        let all = texts(&out.shapes);
        assert!(all.iter().any(|s| s == "3 of 18 providers enabled"), "{:?}", all);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn catalog_tab_searches_copies_to_my_reagents_and_records_a_project_snapshot() {
        let dir = temp_dir("catalog");
        let proj = dir.join("proj");
        std::fs::create_dir_all(&proj).unwrap();
        let mut st = state_with_personal(&dir);
        st.set_project(Some(proj.clone()));
        let ctx = test_ctx();
        let size = Vec2::new(1100.0, 900.0);
        let mut actions: Vec<Action> = Vec::new();
        let _ = frame_dialog(&ctx, &mut st, &mut actions, Vec::new(), size);
        let (out, open) = frame_dialog(&ctx, &mut st, &mut actions, Vec::new(), size);
        assert!(open);
        let all = texts(&out.shapes);
        assert!(all.iter().any(|s| s == "Reagent Library"));
        assert!(all.iter().any(|s| s == "Catalog") && all.iter().any(|s| s == "My Reagents") && all.iter().any(|s| s == "Project snapshots"));
        assert!(all.iter().any(|s| s == "Q5 High-Fidelity DNA Polymerase"), "default NEB catalog shown: {:?}", all);
        assert!(!all.iter().any(|s| s == "FIREPol Master Mix"), "disabled provider hidden");
        // a disabled provider's product is not found until its provider is enabled
        st.query = "FIREPol".to_string();
        let (out, _) = frame_dialog(&ctx, &mut st, &mut actions, Vec::new(), size);
        assert!(!texts(&out.shapes).iter().any(|s| s.contains("FIREPol Master Mix")), "disabled provider hidden from search");
        st.set_provider("solis", true);
        let (out, _) = frame_dialog(&ctx, &mut st, &mut actions, Vec::new(), size);
        let all = texts(&out.shapes);
        assert!(all.iter().any(|s| s == "FIREPol Master Mix"), "enabled provider found: {:?}", all);
        assert!(all.iter().any(|s| s == "FIREPol Master Mix Ready to Load"));
        // clicking a row shows the details pane with the actions
        let r = text_rect(&out.shapes, "FIREPol Master Mix").expect("the product row");
        let _ = click_at(&ctx, r.center(), &mut st, &mut actions, size);
        let (out, _) = frame_dialog(&ctx, &mut st, &mut actions, Vec::new(), size);
        assert_eq!(st.selected, Some(Hit::Product { provider: "solis".to_string(), product_id: "solis:firepol-master-mix".to_string() }));
        let all = texts(&out.shapes);
        assert!(all.iter().any(|s| s == "Copy to My Reagents"), "{:?}", all);
        assert!(all.iter().any(|s| s == "Record in Project"));
        assert!(all.iter().any(|s| s.contains("Solis BioDyne")), "provider and catalog version shown: {:?}", all);
        // copy into My Reagents: switches tab, writes the file, keeps the lineage
        let r = text_rect(&out.shapes, "Copy to My Reagents").unwrap();
        let _ = click_at(&ctx, r.center(), &mut st, &mut actions, size);
        assert_eq!(st.tab, ReagentTab::MyReagents);
        assert_eq!(st.personal.items.len(), 1);
        let item = &st.personal.items[0];
        assert_eq!(item.name, "FIREPol Master Mix");
        assert_eq!(item.lineage.as_ref().map(|l| l.provider.as_str()), Some("solis"));
        assert!(std::fs::read_to_string(dir.join("my_reagents.json")).unwrap().contains("FIREPol Master Mix"));
        let (out, _) = frame_dialog(&ctx, &mut st, &mut actions, Vec::new(), size);
        let all = texts(&out.shapes);
        assert!(all.iter().any(|s| s == "Copied from"), "lineage shown on the My Reagents tab: {:?}", all);
        assert!(all.iter().any(|s| s == "Edit"));
        // back to the Catalog tab and record the product in the project
        let r = text_rect(&out.shapes, "Catalog").expect("the Catalog tab");
        let _ = click_at(&ctx, r.center(), &mut st, &mut actions, size);
        assert_eq!(st.tab, ReagentTab::Catalog);
        st.selected = Some(Hit::Product { provider: "solis".to_string(), product_id: "solis:firepol-master-mix".to_string() });
        let (out, _) = frame_dialog(&ctx, &mut st, &mut actions, Vec::new(), size);
        let r = text_rect(&out.shapes, "Record in Project").expect("the Record in Project button");
        let _ = click_at(&ctx, r.center(), &mut st, &mut actions, size);
        assert_eq!(st.tab, ReagentTab::Snapshots);
        assert_eq!(st.snapshots.snapshots.len(), 1);
        let sn = &st.snapshots.snapshots[0];
        assert_eq!(sn.product.id, "solis:firepol-master-mix");
        assert_eq!(sn.recorded_version, "2026-12-28");
        assert_eq!(sn.recorded_at, reagents::today_utc());
        assert!(SnapshotStore::path_in(&proj).is_file(), "reagents.snap written in the project folder");
        let (out, _) = frame_dialog(&ctx, &mut st, &mut actions, Vec::new(), size);
        let all = texts(&out.shapes);
        assert!(all.iter().any(|s| s == "Check for updates"), "snapshot details shown: {:?}", all);
        assert!(all.iter().any(|s| s.contains("Recorded") && s.contains("2026-12-28")), "{:?}", all);
        // Close closes the dialog
        let r = text_rect(&out.shapes, "Close").expect("the Close button");
        let (_, open) = click_at(&ctx, r.center(), &mut st, &mut actions, size);
        assert!(!open, "the Close button closes the dialog");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn snapshot_tab_stays_readable_without_the_provider_and_applies_refresh_only_after_preview() {
        let dir = temp_dir("snap");
        let proj = dir.join("proj");
        std::fs::create_dir_all(&proj).unwrap();
        let mut st = state_with_personal(&dir);
        st.set_provider("solis", true);
        st.set_project(Some(proj.clone()));
        let id = "solis:firepol-master-mix";
        assert!(st.record_snapshot("solis", id));
        let sid = st.snap_sel.clone().unwrap();
        st.snap_note = "lab stock -20".to_string();
        st.snap_overrides = "storage=room temperature".to_string();
        assert!(st.save_snap_note(&sid));
        let ctx = test_ctx();
        let size = Vec2::new(1100.0, 900.0);
        let mut actions: Vec<Action> = Vec::new();
        let _ = frame_dialog(&ctx, &mut st, &mut actions, Vec::new(), size);
        let (out, _) = frame_dialog(&ctx, &mut st, &mut actions, Vec::new(), size);
        let all = texts(&out.shapes);
        assert!(all.iter().any(|s| s == "FIREPol Master Mix"), "{:?}", all);
        assert!(all.iter().any(|s| s.contains("lab stock -20")), "note shown: {:?}", all);
        // provider removed from the installed catalogs: the recorded copy stays readable
        let good = st.registry.clone();
        st.registry = Registry { packages: Vec::new(), diagnostics: Vec::new() };
        let (out, _) = frame_dialog(&ctx, &mut st, &mut actions, Vec::new(), size);
        let all = texts(&out.shapes);
        assert!(all.iter().any(|s| s == "FIREPol Master Mix"), "recorded copy still shown: {:?}", all);
        assert!(all.iter().any(|s| s == "The provider is not installed. The recorded snapshot stays readable."), "{:?}", all);
        // provider disabled (explicit empty selection): the snapshot is still readable too
        st.registry = good.clone();
        st.set_provider("solis", false);
        let (out, _) = frame_dialog(&ctx, &mut st, &mut actions, Vec::new(), size);
        let all = texts(&out.shapes);
        assert!(all.iter().any(|s| s == "FIREPol Master Mix"));
        // a catalog update is installed: the list marks the snapshot, nothing changes until Apply
        let mut upgraded = good.package("solis").cloned().unwrap();
        upgraded.provider.version = "2027-06-01".to_string();
        upgraded.products.iter_mut().find(|p| p.id == id).unwrap().name = "FIREPol Master Mix (new formulation)".to_string();
        st.registry = Registry { packages: vec![upgraded], diagnostics: Vec::new() };
        let (out, _) = frame_dialog(&ctx, &mut st, &mut actions, Vec::new(), size);
        let all = texts(&out.shapes);
        assert!(all.iter().any(|s| s == "Update available"), "outdated badge: {:?}", all);
        assert!(all.iter().any(|s| s == "FIREPol Master Mix"), "recorded copy unchanged: {:?}", all);
        assert!(!all.iter().any(|s| s == "FIREPol Master Mix (new formulation)"));
        // Check for updates shows the preview only
        let r = text_rect(&out.shapes, "Check for updates").expect("the Check for updates button");
        let _ = click_at(&ctx, r.center(), &mut st, &mut actions, size);
        let (out, _) = frame_dialog(&ctx, &mut st, &mut actions, Vec::new(), size);
        let all = texts(&out.shapes);
        assert!(all.iter().any(|s| s == "Changes in the installed catalog"), "{:?}", all);
        assert!(all.iter().any(|s| s == "Apply refresh") && all.iter().any(|s| s == "Keep recorded copy"));
        assert!(all.iter().any(|s| s.contains("FIREPol Master Mix (new formulation)")), "the preview lists the new name: {:?}", all);
        assert_eq!(st.snapshots.get(&sid).unwrap().product.name, "FIREPol Master Mix", "the preview does not change the snapshot");
        // Keep recorded copy closes the preview without touching the snapshot
        let r = text_rect(&out.shapes, "Keep recorded copy").unwrap();
        let _ = click_at(&ctx, r.center(), &mut st, &mut actions, size);
        assert!(st.refresh_preview.is_none());
        assert_eq!(st.snapshots.get(&sid).unwrap().product.name, "FIREPol Master Mix");
        // preview again and Apply refresh: recorded copy updated, note and override kept
        st.check_refresh(&sid);
        let (out, _) = frame_dialog(&ctx, &mut st, &mut actions, Vec::new(), size);
        let r = text_rect(&out.shapes, "Apply refresh").unwrap();
        let _ = click_at(&ctx, r.center(), &mut st, &mut actions, size);
        let sn = st.snapshots.get(&sid).unwrap();
        assert_eq!(sn.product.name, "FIREPol Master Mix (new formulation)");
        assert_eq!(sn.recorded_version, "2027-06-01");
        assert_eq!(sn.note, "lab stock -20");
        assert_eq!(sn.overrides, vec![("storage".to_string(), "room temperature".to_string())]);
        let on_disk = SnapshotStore::load(SnapshotStore::path_in(&proj));
        assert_eq!(on_disk.snapshots[0].product.name, "FIREPol Master Mix (new formulation)");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn failed_store_loads_block_copy_and_record_until_the_files_are_reloaded() {
        let dir = temp_dir("blocked");
        let proj = dir.join("proj");
        std::fs::create_dir_all(&proj).unwrap();
        let personal_path = dir.join("my_reagents.json");
        let snap_path = SnapshotStore::path_in(&proj);
        let bad_personal = b"{\"schema\":2,\"existing\":\"keep\"}".to_vec();
        let bad_snap = b"{\"schema\":2,\"existing\":\"keep\"}".to_vec();
        std::fs::write(&personal_path, &bad_personal).unwrap();
        std::fs::write(&snap_path, &bad_snap).unwrap();
        let mut st = state_with_personal(&dir);
        st.set_provider("solis", true);
        st.set_project(Some(proj.clone()));
        assert!(st.personal_load_failed && st.snap_load_failed, "both load-failure flags are set");
        let pid = "solis:firepol-master-mix";
        st.selected = Some(Hit::Product { provider: "solis".to_string(), product_id: pid.to_string() });
        let ctx = test_ctx();
        let size = Vec2::new(1100.0, 900.0);
        let mut actions: Vec<Action> = Vec::new();
        let _ = frame_dialog(&ctx, &mut st, &mut actions, Vec::new(), size);
        let (out, _) = frame_dialog(&ctx, &mut st, &mut actions, Vec::new(), size);
        // Copy to My Reagents from the Catalog detail: refused, original bytes and library untouched
        let r = text_rect(&out.shapes, "Copy to My Reagents").expect("the Copy to My Reagents button");
        let _ = click_at(&ctx, r.center(), &mut st, &mut actions, size);
        assert_eq!(st.tab, ReagentTab::Catalog, "the refused copy does not switch tabs");
        assert!(st.message.contains("Could not save My Reagents"), "{}", st.message);
        assert!(st.message_err);
        assert!(st.personal.items.is_empty());
        assert_eq!(std::fs::read(&personal_path).unwrap(), bad_personal, "the unreadable library file is untouched");
        assert!(st.personal_load_failed);
        // Record in Project from the same detail: refused, snapshot file untouched
        let (out, _) = frame_dialog(&ctx, &mut st, &mut actions, Vec::new(), size);
        let r = text_rect(&out.shapes, "Record in Project").expect("the Record in Project button");
        let _ = click_at(&ctx, r.center(), &mut st, &mut actions, size);
        assert_eq!(st.tab, ReagentTab::Catalog, "the refused record does not switch tabs");
        assert!(st.message.contains("Could not save the project snapshots"), "{}", st.message);
        assert!(st.message_err);
        assert!(st.snapshots.snapshots.is_empty());
        assert_eq!(std::fs::read(&snap_path).unwrap(), bad_snap, "the unreadable snapshot file is untouched");
        assert!(st.snap_load_failed);
        // New reagent and Import are refused too
        st.new_name = "Blocked reagent".to_string();
        assert!(!st.add_custom());
        assert!(st.message.contains("Could not save My Reagents"), "{}", st.message);
        st.import_text = "{\"schema\":1,\"reagents\":[]}".to_string();
        assert!(!st.do_import());
        assert!(st.message.contains("Could not import"), "{}", st.message);
        assert!(st.personal.items.is_empty());
        assert_eq!(std::fs::read(&personal_path).unwrap(), bad_personal);
        // the dialogs show the read errors with Retry
        st.tab = ReagentTab::MyReagents;
        let (out, _) = frame_dialog(&ctx, &mut st, &mut actions, Vec::new(), size);
        let all = texts(&out.shapes);
        assert!(all.iter().any(|s| s.contains("My Reagents could not be read")), "{:?}", all);
        assert!(all.iter().any(|s| s == "Retry"));
        st.tab = ReagentTab::Snapshots;
        let (out, _) = frame_dialog(&ctx, &mut st, &mut actions, Vec::new(), size);
        let all = texts(&out.shapes);
        assert!(all.iter().any(|s| s.contains("snapshot store could not be read")), "{:?}", all);
        assert!(all.iter().any(|s| s == "Retry"));
        // fix both files, then Retry/reload lifts the block and normal writes resume
        std::fs::write(&personal_path, b"{\"schema\":1,\"reagents\":[]}").unwrap();
        std::fs::write(&snap_path, b"{\"schema\":1,\"snapshots\":[]}").unwrap();
        st.reload_personal();
        st.reload_snapshots();
        assert!(!st.personal_load_failed && st.personal.error.is_none());
        assert!(!st.snap_load_failed && st.snapshots.error.is_none());
        assert!(st.copy_to_personal("solis", pid));
        assert_eq!(st.personal.items.len(), 1);
        assert!(std::fs::read_to_string(&personal_path).unwrap().contains("FIREPol Master Mix"));
        assert!(st.record_snapshot("solis", pid));
        assert_eq!(st.snapshots.snapshots.len(), 1);
        assert!(std::fs::read_to_string(&snap_path).unwrap().contains("FIREPol Master Mix"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn repeat_record_selects_the_existing_snapshot_and_refresh_waits_for_confirmation() {
        let dir = temp_dir("repeat");
        let proj = dir.join("proj");
        std::fs::create_dir_all(&proj).unwrap();
        let mut st = state_with_personal(&dir);
        st.set_provider("solis", true);
        st.set_project(Some(proj.clone()));
        let pid = "solis:firepol-master-mix";
        assert!(st.record_snapshot("solis", pid));
        let sid = st.snap_sel.clone().unwrap();
        st.snap_note = "lab stock -20".to_string();
        st.snap_overrides = "storage=room temperature".to_string();
        assert!(st.save_snap_note(&sid));
        let recorded = st.snapshots.get(&sid).unwrap().clone();
        let snap_path = SnapshotStore::path_in(&proj);
        let bytes_before = std::fs::read(&snap_path).unwrap();
        // a newer catalog is installed (vNext)
        let mut upgraded = st.registry.package("solis").cloned().unwrap();
        upgraded.provider.version = "vNext".to_string();
        upgraded.products.iter_mut().find(|p| p.id == pid).unwrap().name = "FIREPol Master Mix (vNext)".to_string();
        st.registry = Registry { packages: vec![upgraded], diagnostics: Vec::new() };
        // record the same product again: selects the existing snapshot, nothing changes
        st.tab = ReagentTab::Catalog;
        st.snap_sel = None;
        st.snap_editing = None;
        assert!(st.record_snapshot("solis", pid));
        assert_eq!(st.tab, ReagentTab::Snapshots);
        assert_eq!(st.snap_sel.as_deref(), Some(sid.as_str()));
        assert!(st.message.contains("already recorded"), "{}", st.message);
        assert_eq!(st.snapshots.snapshots.len(), 1);
        assert_eq!(st.snapshots.get(&sid).unwrap(), &recorded, "contents, version, timestamp, note and overrides unchanged");
        assert_eq!(std::fs::read(&snap_path).unwrap(), bytes_before, "the snapshot file is untouched by a repeat record");
        // the dialog shows the update badge and the unchanged recorded copy
        let ctx = test_ctx();
        let size = Vec2::new(1100.0, 900.0);
        let mut actions: Vec<Action> = Vec::new();
        let _ = frame_dialog(&ctx, &mut st, &mut actions, Vec::new(), size);
        let (out, _) = frame_dialog(&ctx, &mut st, &mut actions, Vec::new(), size);
        let all = texts(&out.shapes);
        assert!(all.iter().any(|s| s == "Update available"), "{:?}", all);
        assert!(!all.iter().any(|s| s == "FIREPol Master Mix (vNext)"), "the recorded name is shown, not the installed one: {:?}", all);
        // preview + Keep recorded copy leaves it untouched
        let r = text_rect(&out.shapes, "Check for updates").unwrap();
        let _ = click_at(&ctx, r.center(), &mut st, &mut actions, size);
        let (out, _) = frame_dialog(&ctx, &mut st, &mut actions, Vec::new(), size);
        assert!(texts(&out.shapes).iter().any(|s| s == "Apply refresh"));
        let r = text_rect(&out.shapes, "Keep recorded copy").unwrap();
        let _ = click_at(&ctx, r.center(), &mut st, &mut actions, size);
        assert_eq!(st.snapshots.get(&sid).unwrap(), &recorded);
        assert_eq!(std::fs::read(&snap_path).unwrap(), bytes_before);
        // preview + Apply refresh updates the copy and keeps note and overrides
        st.check_refresh(&sid);
        let (out, _) = frame_dialog(&ctx, &mut st, &mut actions, Vec::new(), size);
        let r = text_rect(&out.shapes, "Apply refresh").unwrap();
        let _ = click_at(&ctx, r.center(), &mut st, &mut actions, size);
        let sn = st.snapshots.get(&sid).unwrap();
        assert_eq!(sn.product.name, "FIREPol Master Mix (vNext)");
        assert_eq!(sn.recorded_version, "vNext");
        assert_eq!(sn.recorded_at, recorded.recorded_at, "the recorded date is kept");
        assert_eq!(sn.note, "lab stock -20");
        assert_eq!(sn.overrides, vec![("storage".to_string(), "room temperature".to_string())]);
        // a further repeat record after the refresh still changes nothing
        let after = std::fs::read(&snap_path).unwrap();
        assert!(st.record_snapshot("solis", pid));
        assert_eq!(std::fs::read(&snap_path).unwrap(), after);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn failed_snapshot_save_is_shown_and_can_be_retried() {
        let dir = temp_dir("snapretry");
        let proj = dir.join("proj");
        std::fs::create_dir_all(&proj).unwrap();
        let mut st = state_with_personal(&dir);
        st.set_provider("solis", true);
        st.set_project(Some(proj.clone()));
        let pid = "solis:firepol-master-mix";
        let snap_path = SnapshotStore::path_in(&proj);
        // make the temporary file path a directory so the atomic write fails
        std::fs::create_dir_all(snap_path.with_extension("snap.tmp")).unwrap();
        assert!(!st.record_snapshot("solis", pid));
        assert!(st.message.contains("Could not save the project snapshots"), "{}", st.message);
        assert_eq!(st.snapshots.snapshots.len(), 1, "the snapshot stays in memory for the retry");
        assert!(st.snap_sel.is_some());
        assert!(!snap_path.exists());
        st.tab = ReagentTab::Snapshots;
        let ctx = test_ctx();
        let size = Vec2::new(1100.0, 900.0);
        let mut actions: Vec<Action> = Vec::new();
        let _ = frame_dialog(&ctx, &mut st, &mut actions, Vec::new(), size);
        let (out, _) = frame_dialog(&ctx, &mut st, &mut actions, Vec::new(), size);
        let all = texts(&out.shapes);
        assert!(all.iter().any(|s| s.contains("Could not save the project snapshots")), "{:?}", all);
        assert!(all.iter().any(|s| s == "Retry"));
        // fix the folder and click Retry: the file is written and the error clears
        std::fs::remove_dir_all(snap_path.with_extension("snap.tmp")).unwrap();
        let r = text_rect(&out.shapes, "Retry").expect("the Retry button");
        let _ = click_at(&ctx, r.center(), &mut st, &mut actions, size);
        assert!(st.snapshots.error.is_none(), "{:?}", st.snapshots.error);
        let disk = SnapshotStore::load(snap_path.clone());
        assert!(!disk.load_failed && disk.snapshots.len() == 1);
        assert_eq!(disk.snapshots[0].product.id, pid);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn failed_my_reagents_save_is_shown_and_can_be_retried() {
        let dir = temp_dir("retry");
        let mut st = state_with_personal(&dir);
        let ctx = test_ctx();
        let size = Vec2::new(1100.0, 900.0);
        let mut actions: Vec<Action> = Vec::new();
        st.tab = ReagentTab::MyReagents;
        st.new_open = true;
        st.new_name = "Bench Taq".to_string();
        // make the temporary file path a directory so the atomic write fails
        std::fs::create_dir_all(dir.join("my_reagents.json.tmp")).unwrap();
        assert!(!st.add_custom());
        assert!(st.personal.error.is_some());
        assert_eq!(st.personal.items.len(), 1, "the entry stays in memory for the retry");
        let _ = frame_dialog(&ctx, &mut st, &mut actions, Vec::new(), size);
        let (out, _) = frame_dialog(&ctx, &mut st, &mut actions, Vec::new(), size);
        let all = texts(&out.shapes);
        assert!(all.iter().any(|s| s.contains("Could not save My Reagents")), "the failure is visible: {:?}", all);
        assert!(all.iter().any(|s| s == "Retry"));
        // fix the folder and click Retry: the file is written and the error clears
        std::fs::remove_dir_all(dir.join("my_reagents.json.tmp")).unwrap();
        let r = text_rect(&out.shapes, "Retry").expect("the Retry button");
        let _ = click_at(&ctx, r.center(), &mut st, &mut actions, size);
        assert!(st.personal.error.is_none());
        assert!(std::fs::read_to_string(dir.join("my_reagents.json")).unwrap().contains("Bench Taq"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn empty_selection_shows_the_catalog_empty_state_and_a_narrow_window_still_renders() {
        let dir = temp_dir("empty");
        let mut st = state_with_personal(&dir);
        st.saved_providers = Some(Vec::new());
        let ctx = test_ctx();
        let mut actions: Vec<Action> = Vec::new();
        let size = Vec2::new(1100.0, 900.0);
        st.focus_search = true;
        let _ = frame_dialog(&ctx, &mut st, &mut actions, Vec::new(), size);
        assert!(!st.focus_search, "the search box takes the keyboard focus on the first frame");
        assert!(ctx.memory(|m| m.focused().is_some()), "a widget holds the keyboard focus");
        let (out, _) = frame_dialog(&ctx, &mut st, &mut actions, Vec::new(), size);
        let all = texts(&out.shapes);
        assert!(all.iter().any(|s| s == "No reagent providers are enabled."), "{:?}", all);
        assert!(all.iter().any(|s| s == "Open Preferences"));
        let r = text_rect(&out.shapes, "Open Preferences").expect("the Open Preferences button");
        let _ = click_at(&ctx, r.center(), &mut st, &mut actions, size);
        assert!(actions.iter().any(|a| matches!(a, Action::OpenReagentPrefsDialog)), "{:?}", actions);
        // narrow window: the dialog still draws its title and the Close button
        let small = Vec2::new(520.0, 380.0);
        let ctx2 = test_ctx();
        let _ = frame_dialog(&ctx2, &mut st, &mut actions, Vec::new(), small);
        let (out, open) = frame_dialog(&ctx2, &mut st, &mut actions, Vec::new(), small);
        assert!(open);
        let all = texts(&out.shapes);
        assert!(all.iter().any(|s| s == "Reagent Library"), "{:?}", all);
        assert!(all.iter().any(|s| s == "Close"), "{:?}", all);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn offline_end_to_end_flow_across_restart_disable_upgrade_and_retry() {
        use genecraft::settings::Settings;
        let dir = temp_dir("e2e");
        let personal_path = dir.join("my_reagents.json");
        let proj = dir.join("project");
        std::fs::create_dir_all(&proj).unwrap();
        let db = dir.join("settings.db");
        let q = |st: &ReagentState, text: &str| reagents::search(&st.registry, &st.effective(), &st.personal.items, text, "");
        // 1. pick the European provider Solis BioDyne only (explicit selection, saved by provider id)
        let mut st = ReagentState::with_parts(Registry::installed(None), None, None, PersonalLibrary::load(personal_path.clone()));
        st.set_provider("solis", true);
        for id in ["neb", "thermo-fisher", "takara"] {
            st.set_provider(id, false);
        }
        assert_eq!(st.effective(), vec!["solis".to_string()]);
        let mut s = Settings::default();
        s.reagent_providers = st.saved_providers.clone();
        s.save_to(&db).unwrap();
        let saved = Settings::load_from(&db);
        assert_eq!(saved.reagent_providers, Some(vec!["solis".to_string()]));
        // 2. restart: the selection and the empty personal library come back
        let mut st = ReagentState::with_parts(Registry::installed(None), None, saved.reagent_providers, PersonalLibrary::load(personal_path.clone()));
        assert_eq!(st.effective(), vec!["solis".to_string()]);
        assert!(!q(&st, "FIREPol").is_empty());
        assert!(q(&st, "Q5 High-Fidelity").is_empty(), "disabled default providers do not appear");
        // 3. copy a product into My Reagents, edit it and keep the lineage
        assert!(st.copy_to_personal("solis", "solis:firepol-master-mix"));
        let pid = match st.selected.clone().unwrap() {
            Hit::Personal { id } => id,
            _ => panic!("the personal copy is selected"),
        };
        st.begin_edit(&pid);
        let edit = st.editing.as_mut().unwrap();
        edit.name = "House FIREPol mix".to_string();
        edit.aliases = "house mix, bench mix".to_string();
        edit.attributes = "aliquoted=2026-12-20\nfreezer=-20 C".to_string();
        edit.favorite = true;
        assert!(st.save_edit());
        assert!(st.editing.is_none());
        let reloaded = PersonalLibrary::load(personal_path.clone());
        assert_eq!(reloaded.items.len(), 1);
        assert_eq!(reloaded.items[0].name, "House FIREPol mix");
        assert_eq!(reloaded.items[0].aliases, vec!["house mix".to_string(), "bench mix".to_string()]);
        assert_eq!(reloaded.items[0].attributes.len(), 2);
        assert!(reloaded.items[0].favorite);
        assert_eq!(reloaded.items[0].lineage.as_ref().unwrap().product_id, "solis:firepol-master-mix");
        assert!(q(&st, "bench mix").iter().any(|h| matches!(h, Hit::Personal { id } if *id == pid)), "alias search finds the personal copy");
        // 4. record a project snapshot with a note and an override
        st.set_project(Some(proj.clone()));
        assert!(st.record_snapshot("solis", "solis:firepol-master-mix"));
        let sid = st.snap_sel.clone().unwrap();
        st.snap_note = "used for colony PCR".to_string();
        st.snap_overrides = "storage=room temperature".to_string();
        assert!(st.save_snap_note(&sid));
        assert!(SnapshotStore::path_in(&proj).is_file());
        assert!(!st.snapshots.outdated(&sid, &st.registry));
        // 5. a catalog upgrade arrives: the preview lists the change, nothing changes before Apply
        let base = Registry::installed(None).package("solis").cloned().unwrap();
        let mut up = base.clone();
        up.provider.version = "2027-01-15".to_string();
        up.products.iter_mut().find(|p| p.id == "solis:firepol-master-mix").unwrap().name = "FIREPol Master Mix (2027)".to_string();
        let upreg = Registry { packages: vec![up], diagnostics: Vec::new() };
        st.registry = upreg;
        st.check_refresh(&sid);
        let (_, changes) = st.refresh_preview.clone().expect("preview changes");
        assert!(changes.iter().any(|c| c.contains("FIREPol Master Mix (2027)")));
        assert!(changes.iter().any(|c| c.contains("2027-01-15")));
        assert_eq!(st.snapshots.get(&sid).unwrap().product.name, "FIREPol Master Mix");
        assert!(st.apply_refresh(&sid));
        let sn = st.snapshots.get(&sid).unwrap().clone();
        assert_eq!(sn.product.name, "FIREPol Master Mix (2027)");
        assert_eq!(sn.recorded_version, "2027-01-15");
        assert_eq!(sn.note, "used for colony PCR");
        assert_eq!(sn.overrides, vec![("storage".to_string(), "room temperature".to_string())]);
        // 6. the provider is disabled: catalog search hides it; My Reagents and the snapshot stay usable
        st.set_provider("solis", false);
        st.registry = Registry::installed(None);
        assert_eq!(st.saved_providers, Some(Vec::new()));
        assert!(!q(&st, "FIREPol").iter().any(|h| matches!(h, Hit::Product { .. })), "no catalog product while the provider is disabled");
        assert!(q(&st, "FIREPol").iter().any(|h| matches!(h, Hit::Personal { .. })), "the personal copy is still found");
        assert_eq!(st.personal.items.len(), 1);
        st.begin_edit(&pid);
        st.editing.as_mut().unwrap().sku = "LAB-42".to_string();
        assert!(st.save_edit());
        assert!(st.snapshots.get(&sid).is_some());
        // 7. the provider is removed from the installed catalogs: the snapshot stays readable
        st.registry = Registry { packages: Vec::new(), diagnostics: Vec::new() };
        st.check_refresh(&sid);
        assert!(st.refresh_preview.is_none());
        assert!(st.message.contains("no longer in the installed catalogs"), "{}", st.message);
        assert_eq!(st.snapshots.get(&sid).unwrap().product.name, "FIREPol Master Mix (2027)");
        // 8. restart with the explicit empty selection: nothing enabled, files reloaded from disk
        let mut s2 = Settings::default();
        s2.reagent_providers = Some(Vec::new());
        s2.save_to(&db).unwrap();
        let loaded = Settings::load_from(&db);
        let mut st = ReagentState::with_parts(Registry::installed(None), None, loaded.reagent_providers, PersonalLibrary::load(personal_path.clone()));
        st.set_project(Some(proj.clone()));
        assert!(st.effective().is_empty());
        assert!(st.hits().iter().all(|h| matches!(h, Hit::Personal { .. })), "no catalog products with an explicit empty selection");
        assert_eq!(st.personal.items[0].sku, "LAB-42");
        assert_eq!(st.snapshots.snapshots.len(), 1);
        assert_eq!(st.snapshots.snapshots[0].product.name, "FIREPol Master Mix (2027)");
        // 9. reset brings the three default providers back
        st.reset_providers();
        assert_eq!(st.effective(), vec!["neb".to_string(), "thermo-fisher".to_string(), "takara".to_string()]);
        // 10. a failed My Reagents write is reported and can be retried
        std::fs::create_dir_all(personal_path.with_extension("json.tmp")).unwrap();
        st.new_name = "Retry reagent".to_string();
        assert!(!st.add_custom());
        assert!(st.personal.error.is_some());
        std::fs::remove_dir_all(personal_path.with_extension("json.tmp")).unwrap();
        assert!(st.retry_personal_save());
        assert!(st.personal.error.is_none());
        assert!(std::fs::read_to_string(&personal_path).unwrap().contains("Retry reagent"));
        // 11. a newly installed local provider starts disabled and becomes available once chosen
        let local = dir.join("reagents-packages");
        std::fs::create_dir_all(&local).unwrap();
        let acme = r#"{
      "schema": 1,
      "provider": {"id": "acme-lab", "name": "Acme Lab", "brand": "Acme", "aliases": ["Acme"], "region": "Test", "homepage": "https://acme.example/", "version": "2026-12-01", "retrieved": "2026-12-01", "license": "test data", "redistribution": "test only", "notes": "synthetic"},
      "sources": [{"id": "s1", "url": "https://acme.example/pol", "title": "Acme Polymerase", "retrieved": "2026-12-01", "locator": "Specifications"}],
      "products": [{"id": "acme-lab:pol", "sku": "AC-1", "name": "Acme Proof Polymerase", "family": "DNA polymerases", "category": "enzyme", "description": "Proofreading DNA polymerase for tests.", "source": "s1", "aliases": ["Acme Proof"], "attributes": [{"name": "concentration", "value": "2 U/µL"}]}]
    }"#;
        std::fs::write(local.join("acme-lab.json"), acme).unwrap();
        let reg = Registry::installed(Some(&local));
        assert_eq!(reg.packages.len(), 19, "18 bundled + 1 local");
        let mut st = ReagentState::with_parts(reg, Some(local.clone()), None, PersonalLibrary::load(personal_path.clone()));
        assert!(!st.effective().contains(&"acme-lab".to_string()), "a newly installed provider starts disabled");
        assert!(!q(&st, "Acme Proof").iter().any(|h| matches!(h, Hit::Product { .. })));
        st.set_provider("acme-lab", true);
        assert!(q(&st, "Acme Proof").iter().any(|h| matches!(h, Hit::Product { provider, .. } if provider == "acme-lab")));
        // after the local package is removed and the registry reloaded it is gone
        let _ = std::fs::remove_file(local.join("acme-lab.json"));
        let mut st = ReagentState::with_parts(Registry::installed(Some(&local)), Some(local.clone()), Some(vec!["acme-lab".to_string()]), PersonalLibrary::load(personal_path.clone()));
        assert!(st.effective().is_empty(), "a removed provider is ignored in a saved selection");
        st.set_provider("acme-lab", true);
        assert_eq!(st.saved_providers, Some(vec!["acme-lab".to_string()]), "toggling an uninstalled provider does nothing");
        assert!(st.effective().is_empty(), "and does not enable it");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_ladders_tab_registers_and_removes_a_user_ladder() {
        let ctx = test_ctx();
        let dir = temp_dir("ladders");
        let mut st = state_with_personal(&dir);
        st.ladders = LadderStore::load(dir.join("my_ladders.json"));
        st.tab = ReagentTab::Ladders;
        let mut actions: Vec<Action> = Vec::new();
        let size = Vec2::new(1100.0, 820.0);
        let _ = frame_dialog(&ctx, &mut st, &mut actions, Vec::new(), size);
        let out = frame_dialog(&ctx, &mut st, &mut actions, Vec::new(), size).0;
        let all = texts(&out.shapes);
        // the built-in ladder and the add form
        for want in ["Ladders", "DNA ladders offered by Simulate Agarose Gel.", "(built-in)", "Name", "Bands (bp)", "Add"] {
            assert!(all.iter().any(|t| t == want), "{} in {:?}", want, all);
        }
        assert!(all.iter().any(|t| t.contains("1 kb Ladder") && t.contains("13 bands")), "{:?}", all);
        // register a ladder: the list shows it and the file holds it
        st.ladder_name = "100 bp Ladder".into();
        st.ladder_bands = "1500, 1000, 900, 800, 700, 500, 400, 300, 200, 100".into();
        let out = frame_dialog(&ctx, &mut st, &mut actions, Vec::new(), size).0;
        let r = text_rect(&out.shapes, "Add").expect("the Add button is drawn");
        let _ = click_at(&ctx, r.center(), &mut st, &mut actions, size);
        let all = texts(&frame_dialog(&ctx, &mut st, &mut actions, Vec::new(), size).0.shapes);
        assert!(all.iter().any(|t| t == "100 bp Ladder"), "{:?}", all);
        assert!(all.iter().any(|t| t == "10 bands"), "{:?}", all);
        assert!(all.iter().any(|t| t == "Ladder “100 bp Ladder” saved"), "{:?}", all);
        assert_eq!(st.ladders.custom.len(), 1);
        assert!(dir.join("my_ladders.json").exists());
        assert_eq!(st.ladder_name, "", "the form is cleared after saving");
        // a bad entry reports the reason and adds nothing
        st.ladder_name = "Broken".into();
        st.ladder_bands = "1000".into();
        let out = frame_dialog(&ctx, &mut st, &mut actions, Vec::new(), size).0;
        let r = text_rect(&out.shapes, "Add").expect("the Add button is drawn");
        let _ = click_at(&ctx, r.center(), &mut st, &mut actions, size);
        let all = texts(&frame_dialog(&ctx, &mut st, &mut actions, Vec::new(), size).0.shapes);
        assert!(all.iter().any(|t| t == "Enter at least two different band sizes in bp."), "{:?}", all);
        assert_eq!(st.ladders.custom.len(), 1);
        // remove the ladder again
        let out = frame_dialog(&ctx, &mut st, &mut actions, Vec::new(), size).0;
        let r = text_rect(&out.shapes, "Remove").expect("the Remove button is drawn");
        let _ = click_at(&ctx, r.center(), &mut st, &mut actions, size);
        let all = texts(&frame_dialog(&ctx, &mut st, &mut actions, Vec::new(), size).0.shapes);
        assert!(st.ladders.custom.is_empty(), "removed: {:?}", all);
        assert!(all.iter().any(|t| t == "Ladder “100 bp Ladder” removed"), "{:?}", all);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
