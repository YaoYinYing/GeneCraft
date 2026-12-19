//! Upgrade dialog: check GitHub Releases for a newer GeneCraft, download the right
//! package for this platform and install it.

use genecraft::i18n::t as tr;
use super::dialogs::modal_icon;
use super::icons::Icon;
use super::theme;
use super::Action;
use eframe::egui::{self, Align, Color32, Layout, RichText, ScrollArea, Stroke, Ui, Vec2};
use genecraft::upgrade::{self, Platform, UpgradeCheck};
use std::sync::mpsc::{channel, Receiver, TryRecvError};
use std::time::Duration;

enum WorkerMsg {
    CheckDone(Result<UpgradeCheck, String>),
    InstallDone(Result<(UpgradeCheck, String), String>),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Phase {
    Idle,
    Checking,
    Checked,
    Downloading,
    Done,
    Failed,
}

pub struct UpgradeState {
    pub phase: Phase,
    pub check: Option<UpgradeCheck>,
    pub error: String,
    pub message: String,
    /// Set once the package was downloaded and installed/opened: GeneCraft should close itself.
    close_requested: bool,
    rx: Option<Receiver<WorkerMsg>>,
}

impl UpgradeState {
    /// Idle state: the user presses "Check for Updates".
    pub fn new() -> Self {
        UpgradeState { phase: Phase::Idle, check: None, error: String::new(), message: String::new(), close_requested: false, rx: None }
    }

    /// Run a check synchronously on the calling thread (used by `--dialog upgrade_run`).
    pub fn new_sync() -> Self {
        let mut st = UpgradeState::new();
        match upgrade::run_check(upgrade::current_version(), Platform::current(), &upgrade::SystemRunner) {
            Ok(c) => {
                st.check = Some(c);
                st.phase = Phase::Checked;
            }
            Err(e) => {
                st.error = e;
                st.phase = Phase::Failed;
            }
        }
        st
    }

    /// True once after the upgrade package was downloaded and opened/installed.
    pub fn take_close_request(&mut self) -> bool {
        std::mem::take(&mut self.close_requested)
    }

    pub fn is_busy(&self) -> bool {
        matches!(self.phase, Phase::Checking | Phase::Downloading)
    }

    /// Start the GitHub release check on a background thread.
    pub fn start_check(&mut self) {
        if self.rx.is_some() {
            return;
        }
        self.phase = Phase::Checking;
        self.error.clear();
        self.message.clear();
        let (tx, rx) = channel();
        self.rx = Some(rx);
        std::thread::spawn(move || {
            let res = upgrade::run_check(upgrade::current_version(), Platform::current(), &upgrade::SystemRunner);
            let _ = tx.send(WorkerMsg::CheckDone(res));
        });
    }

    /// Download and install the newer release on a background thread.
    pub fn start_install(&mut self) {
        if self.rx.is_some() {
            return;
        }
        let Some(check) = self.check.clone() else { return };
        if !check.newer || check.asset.is_none() {
            return;
        }
        self.phase = Phase::Downloading;
        self.error.clear();
        let (tx, rx) = channel();
        self.rx = Some(rx);
        std::thread::spawn(move || {
            let exe = std::env::current_exe().unwrap_or_default();
            let res = upgrade::run_install(&check, &exe, &upgrade::SystemRunner).map(|note| (check.clone(), note));
            let _ = tx.send(WorkerMsg::InstallDone(res));
        });
    }

    /// Collect a finished background job, if any. Returns true when the state changed.
    pub fn poll(&mut self) -> bool {
        let Some(rx) = &self.rx else { return false };
        match rx.try_recv() {
            Ok(WorkerMsg::CheckDone(Ok(c))) => {
                self.check = Some(c);
                self.phase = Phase::Checked;
                self.rx = None;
                true
            }
            Ok(WorkerMsg::CheckDone(Err(e))) => {
                self.error = e;
                self.phase = Phase::Failed;
                self.rx = None;
                true
            }
            Ok(WorkerMsg::InstallDone(Ok((c, note)))) => {
                self.check = Some(c);
                self.message = note;
                self.phase = Phase::Done;
                // the new package has been opened/installed: close GeneCraft once it is safe to do so
                self.close_requested = true;
                self.rx = None;
                true
            }
            Ok(WorkerMsg::InstallDone(Err(e))) => {
                self.error = e;
                self.phase = Phase::Failed;
                self.rx = None;
                true
            }
            Err(TryRecvError::Empty) => false,
            Err(TryRecvError::Disconnected) => {
                self.error = "The update worker stopped unexpectedly.".to_string();
                self.phase = Phase::Failed;
                self.rx = None;
                true
            }
        }
    }
}

fn banner(ui: &mut Ui, bg: Color32, stroke: Color32, fg: Color32, title: &str, lines: &[String], actions: &mut Vec<Action>) {
    egui::Frame::NONE
        .fill(bg)
        .stroke(Stroke::new(1.0, stroke))
        .corner_radius(8)
        .inner_margin(egui::Margin::symmetric(12, 10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(title).font(theme::bold(13.0)).color(fg));
            for l in lines {
                if l.is_empty() {
                    ui.add_space(4.0);
                    continue;
                }
                ui.add(egui::Label::new(RichText::new(l).size(12.0).color(theme::TEXT())).wrap());
            }
            let _ = actions;
        });
}

fn version_card(ui: &mut Ui, label: &str, version: &str, sub: &str, bg: Color32, fg: Color32, width: f32) {
    egui::Frame::NONE
        .fill(bg)
        .stroke(Stroke::new(1.0, theme::BORDER_SOFT()))
        .corner_radius(8)
        .inner_margin(egui::Margin::symmetric(12, 9))
        .show(ui, |ui| {
            ui.set_width(width - 24.0);
            ui.label(RichText::new(label.to_uppercase()).font(theme::bold(9.5)).color(theme::TEXT_FAINT()));
            ui.label(RichText::new(version).font(theme::bold(19.0)).color(fg));
            ui.add(egui::Label::new(RichText::new(sub).size(10.5).color(theme::TEXT_MUTED())).truncate());
        });
}

fn release_notes(ui: &mut Ui, notes: &str) {
    egui::Frame::NONE
        .fill(theme::BG_SOFT())
        .stroke(Stroke::new(1.0, theme::BORDER_SOFT()))
        .corner_radius(7)
        .inner_margin(egui::Margin::symmetric(10, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ScrollArea::vertical().id_salt("upgrade_notes").max_height(132.0).auto_shrink([false, false]).show(ui, |ui| {
                let text = if notes.trim().is_empty() { "No release notes were provided for this version." } else { notes.trim() };
                ui.add(egui::Label::new(RichText::new(text).font(theme::mono(11.5)).color(theme::TEXT())).wrap());
            });
        });
}

/// Modally show the upgrade dialog. Returns `(keep_open, actions)`.
pub fn upgrade_dialog(ctx: &egui::Context, st: &mut UpgradeState) -> (bool, Vec<Action>) {
    st.poll();
    if st.is_busy() {
        ctx.request_repaint_after(Duration::from_millis(120));
    }
    let mut close = false;
    let mut acts: Vec<Action> = Vec::new();
    let mut do_check = false;
    let mut do_install = false;
    let mut open_url: Option<String> = None;
    let current = upgrade::current_version();
    let platform = Platform::current();

    let (_, xclosed) = modal_icon(ctx, "upgrade_dialog", Some(Icon::Upgrade), tr("Upgrade GeneCraft"), 620.0, |ui| {
        // ---- installed vs latest ----
        let gap = 8.0;
        let cw = (ui.available_width() - gap) * 0.5;
        ui.horizontal(|ui| {
            version_card(ui, "Installed version", &format!("v{}", current), &format!("running on {}", platform.short_name()), theme::ACCENT_SOFT(), theme::ACCENT_DARK(), cw);
            ui.add_space(gap);
            match &st.check {
                Some(c) => {
                    let date = c.release.published_at.get(0..10).unwrap_or("");
                    let sub = if date.is_empty() { "published on GitHub Releases".to_string() } else { format!("published {}", date) };
                    if c.newer {
                        version_card(ui, "Latest release", &format!("v{}", c.release.version()), &sub, theme::GREEN_SOFT(), theme::GREEN(), cw);
                    } else {
                        version_card(ui, "Latest release", &format!("v{}", c.release.version()), &sub, theme::BG_SOFT(), theme::TEXT(), cw);
                    }
                }
                None => version_card(ui, "Latest release", "—", "not checked yet", theme::BG_SOFT(), theme::TEXT_FAINT(), cw),
            }
        });
        ui.add_space(10.0);

        // ---- body per phase ----
        match st.phase {
            Phase::Idle => {
                ui.label(
                    RichText::new("GeneCraft can ask GitHub for the latest release and, when a newer version exists, download the right package for your platform and install it for you.")
                        .size(12.5)
                        .color(theme::TEXT()),
                );
                ui.add_space(6.0);
                ui.label(
                    RichText::new(format!(
                        "Only github.com/{} is contacted; nothing about you or your documents is uploaded.",
                        upgrade::REPO
                    ))
                    .size(11.0)
                    .color(theme::TEXT_FAINT()),
                );
            }
            Phase::Checking => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.add_space(4.0);
                    ui.label(RichText::new("Contacting GitHub Releases…").size(12.5).color(theme::TEXT()));
                });
            }
            Phase::Downloading => {
                let name = st.check.as_ref().and_then(|c| c.asset.as_ref()).map(|a| a.name.clone()).unwrap_or_default();
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.add_space(4.0);
                    ui.label(RichText::new(format!("Downloading {} and installing…", name)).size(12.5).color(theme::TEXT()));
                });
                ui.add_space(4.0);
                ui.label(RichText::new("This can take a moment on a slow connection. Keep GeneCraft open.").size(11.0).color(theme::TEXT_MUTED()));
            }
            Phase::Checked => {
                if let Some(c) = st.check.clone() {
                    if c.newer {
                        if let Some(asset) = &c.asset {
                            let lines = vec![
                                format!("You have v{} — the new release {} is ready to install.", current, if c.release.name.is_empty() { format!("v{}", c.release.version()) } else { format!("\"{}\"", c.release.name) }),
                                String::new(),
                                format!("Package for {}: {}  ({})", platform.label(), asset.name, upgrade::fmt_bytes(asset.size)),
                            ];
                            banner(ui, theme::GREEN_SOFT(), theme::GREEN_BORDER(), theme::GREEN(), &format!("GeneCraft {} is available", c.release.version()), &lines, &mut acts);
                            ui.add_space(8.0);
                            theme::section_title(ui, "What's new");
                            ui.add_space(3.0);
                            release_notes(ui, &c.release.notes);
                        } else {
                            let lines = vec![
                                format!("You have v{} — the new release v{} is available.", current, c.release.version()),
                                format!("This release has no installer for {} — open the release page to download it manually.", platform.label()),
                            ];
                            banner(ui, theme::AMBER_SOFT(), theme::AMBER_BORDER(), theme::AMBER(), &format!("GeneCraft {} is available", c.release.version()), &lines, &mut acts);
                            ui.add_space(8.0);
                            release_notes(ui, &c.release.notes);
                        }
                    } else {
                        let lines = vec![
                            format!("You are running the latest version (v{}).", current),
                            format!("The newest published release is v{} — there is nothing to install.", c.release.version()),
                        ];
                        banner(ui, theme::ACCENT_SOFT(), theme::BORDER(), theme::ACCENT_DARK(), "GeneCraft is up to date", &lines, &mut acts);
                    }
                }
            }
            Phase::Done => {
                let lines: Vec<String> = st.message.lines().map(|l| l.to_string()).collect();
                banner(ui, theme::GREEN_SOFT(), theme::GREEN_BORDER(), theme::GREEN(), "Upgrade complete", &lines, &mut acts);
            }
            Phase::Failed => {
                let lines: Vec<String> = st.error.lines().map(|l| l.to_string()).collect();
                banner(ui, theme::RED_SOFT(), theme::RED(), theme::RED(), "The upgrade was not completed", &lines, &mut acts);
                ui.add_space(6.0);
                ui.label(RichText::new("Check your connection (or your package manager) and try again.").size(11.0).color(theme::TEXT_MUTED()));
            }
        }
        ui.add_space(12.0);

        // ---- footer buttons ----
        let fw = ui.available_width();
        ui.allocate_ui_with_layout(Vec2::new(fw, 30.0), Layout::right_to_left(Align::Center), |ui| {
            match st.phase {
                Phase::Idle => {
                    if theme::primary_button(ui, tr("Check for Updates")).clicked() {
                        do_check = true;
                    }
                    ui.add_space(6.0);
                    if theme::soft_button(ui, tr("Close")).clicked() {
                        close = true;
                    }
                }
                Phase::Checking | Phase::Downloading => {
                    ui.label(RichText::new("Working…").size(11.5).color(theme::TEXT_MUTED()));
                }
                Phase::Checked => {
                    let newer_asset = st.check.as_ref().map(|c| c.newer && c.asset.is_some()).unwrap_or(false);
                    if newer_asset {
                        if theme::primary_button(ui, tr("Download & Install")).clicked() {
                            do_install = true;
                        }
                        ui.add_space(6.0);
                    } else if theme::primary_button(ui, tr("Check Again")).clicked() {
                        do_check = true;
                    }
                    ui.add_space(6.0);
                    if theme::soft_button(ui, "Open Release Page").clicked() {
                        let url = st.check.as_ref().map(|c| c.release.url.clone()).filter(|u| upgrade::url_allowed(u)).unwrap_or_else(|| upgrade::RELEASES_PAGE.to_string());
                        open_url = Some(url);
                    }
                    ui.add_space(6.0);
                    if theme::soft_button(ui, tr("Close")).clicked() {
                        close = true;
                    }
                }
                Phase::Done => {
                    if theme::primary_button(ui, tr("Close")).clicked() {
                        close = true;
                    }
                    ui.add_space(6.0);
                    if theme::soft_button(ui, "Open Release Page").clicked() {
                        let url = st.check.as_ref().map(|c| c.release.url.clone()).filter(|u| upgrade::url_allowed(u)).unwrap_or_else(|| upgrade::RELEASES_PAGE.to_string());
                        open_url = Some(url);
                    }
                }
                Phase::Failed => {
                    if theme::primary_button(ui, tr("Try Again")).clicked() {
                        do_check = true;
                    }
                    ui.add_space(6.0);
                    if theme::soft_button(ui, tr("Close")).clicked() {
                        close = true;
                    }
                }
            }
        });
    });

    if do_check {
        st.start_check();
    }
    if do_install {
        st.start_install();
    }
    if let Some(url) = open_url {
        acts.push(Action::OpenUrl(url));
    }
    // Closing while a check is still running is fine: the worker thread finishes on its own.
    (!(xclosed || close), acts)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn starts_idle_and_sync_check_reports_a_result() {
        let st = UpgradeState::new();
        assert_eq!(st.phase, Phase::Idle);
        assert!(!st.is_busy());
        assert!(st.check.is_none());
        // A synchronous check either finds a release (Checked) or reports a clear error (Failed).
        let sync = UpgradeState::new_sync();
        match sync.phase {
            Phase::Checked => {
                let c = sync.check.expect("check data");
                assert_eq!(c.current, upgrade::current_version());
                assert_eq!(c.platform, Platform::current());
            }
            Phase::Failed => assert!(!sync.error.is_empty()),
            other => panic!("unexpected phase {:?}", other),
        }
    }

    #[test]
    fn install_without_check_is_ignored() {
        let mut st = UpgradeState::new();
        st.start_install();
        assert_eq!(st.phase, Phase::Idle);
        assert!(st.rx.is_none());
        assert!(!st.poll());
    }
}
