//! Upgrade dialog: check GitHub Releases for a newer GeneCraft, download the right
//! package for this platform and install it.

use genecraft::i18n::t as tr;
use super::dialogs::modal_icon;
use super::icons::Icon;
use super::theme;
use super::Action;
use eframe::egui::{self, Align, Color32, FontId, Layout, RichText, ScrollArea, Stroke, Ui, Vec2};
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SpanStyle {
    Normal,
    Bold,
    Code,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum NoteKind {
    Heading,
    Bullet,
    Text,
}

#[derive(Clone, Debug, PartialEq)]
struct NoteLine {
    kind: NoteKind,
    spans: Vec<(String, SpanStyle)>,
}

/// True for a release-notes title line such as "GeneCraft 1.17.0 — what's new".
fn is_version_heading(line: &str) -> bool {
    let l = line.trim_start();
    let Some(rest) = l.strip_prefix("GeneCraft ") else { return false };
    let digits: String = rest.chars().take_while(|c| c.is_ascii_digit() || *c == '.').collect();
    digits.split('.').count() >= 2 && digits.chars().any(|c| c.is_ascii_digit()) && rest[digits.len()..].starts_with(' ')
}

/// The part of the release notes that belongs to `version`: a body that stacks several
/// "GeneCraft X.Y.Z — what's new" sections is cut to the section of `version` (or to the first
/// section when `version` is not named in it).
fn notes_for_release(notes: &str, version: &str) -> String {
    let lines: Vec<&str> = notes.lines().collect();
    let heads: Vec<usize> = lines.iter().enumerate().filter(|(_, l)| is_version_heading(l)).map(|(i, _)| i).collect();
    let start = heads.iter().copied().find(|&i| lines[i].contains(version)).or_else(|| heads.first().copied());
    match start {
        Some(s) => {
            let end = heads.iter().copied().find(|&i| i > s).unwrap_or(lines.len());
            lines[s..end].join("\n")
        }
        None => notes.to_string(),
    }
}

/// Split one line into normal, **bold** and `code` spans (the markdown markers are dropped).
fn inline_spans(line: &str) -> Vec<(String, SpanStyle)> {
    let mut out: Vec<(String, SpanStyle)> = Vec::new();
    let mut cur = String::new();
    let (mut bold, mut code) = (false, false);
    let flush = |cur: &mut String, bold: bool, code: bool, out: &mut Vec<(String, SpanStyle)>| {
        if !cur.is_empty() {
            let style = if code {
                SpanStyle::Code
            } else if bold {
                SpanStyle::Bold
            } else {
                SpanStyle::Normal
            };
            out.push((std::mem::take(cur), style));
        }
    };
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '*' && chars.peek() == Some(&'*') {
            chars.next();
            flush(&mut cur, bold, code, &mut out);
            bold = !bold;
        } else if c == '`' {
            flush(&mut cur, bold, code, &mut out);
            code = !code;
        } else {
            cur.push(c);
        }
    }
    flush(&mut cur, bold, code, &mut out);
    out
}

/// Turn release notes into display lines: the version heading is dropped (the dialog has its
/// own "What's new" title), `#` headings stay headings, `- ` / `* ` lines become bullets, and
/// inline **bold** and `code` markdown becomes styled spans.
fn parse_notes(notes: &str, version: &str) -> Vec<NoteLine> {
    let section = notes_for_release(notes, version);
    let mut out = Vec::new();
    for raw in section.lines() {
        let line = raw.trim();
        if line.is_empty() || is_version_heading(line) {
            continue;
        }
        if let Some(rest) = line.strip_prefix('#') {
            let text = rest.trim_start_matches('#').trim().trim_end_matches('#').trim();
            if !text.is_empty() {
                out.push(NoteLine { kind: NoteKind::Heading, spans: inline_spans(text) });
            }
            continue;
        }
        if let Some(rest) = line.strip_prefix("- ").or_else(|| line.strip_prefix("* ")) {
            out.push(NoteLine { kind: NoteKind::Bullet, spans: inline_spans(rest) });
            continue;
        }
        out.push(NoteLine { kind: NoteKind::Text, spans: inline_spans(line) });
    }
    out
}

fn note_job(spans: &[(String, SpanStyle)], base: f32, color: Color32) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob::default();
    for (text, style) in spans {
        let (font, col) = match style {
            SpanStyle::Normal => (FontId::proportional(base), color),
            SpanStyle::Bold => (theme::bold(base), color),
            SpanStyle::Code => (FontId::monospace(base - 1.0), theme::ACCENT_DARK()),
        };
        job.append(text, 0.0, egui::TextFormat { font_id: font, color: col, ..Default::default() });
    }
    job
}

/// The "What's new" box of the upgrade dialog: the notes of this release as headings, bullets
/// and paragraphs with bold and code spans instead of raw markdown text.
fn release_notes(ui: &mut Ui, notes: &str, version: &str) {
    egui::Frame::NONE
        .fill(theme::BG_SOFT())
        .stroke(Stroke::new(1.0, theme::BORDER_SOFT()))
        .corner_radius(7)
        .inner_margin(egui::Margin::symmetric(10, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            let lines = parse_notes(notes, version);
            if lines.is_empty() {
                ui.label(RichText::new("No release notes were provided for this version.").size(11.5).color(theme::TEXT_MUTED()));
                return;
            }
            ScrollArea::vertical().id_salt("upgrade_notes").max_height(176.0).auto_shrink([false, false]).show(ui, |ui| {
                ui.set_width(ui.available_width());
                for line in &lines {
                    match line.kind {
                        NoteKind::Heading => {
                            ui.add_space(4.0);
                            ui.add(egui::Label::new(note_job(&line.spans, 12.5, theme::ACCENT_DARK())).wrap());
                        }
                        NoteKind::Bullet => {
                            ui.horizontal_top(|ui| {
                                ui.spacing_mut().item_spacing.x = 6.0;
                                ui.label(RichText::new("•").size(12.0).color(theme::ACCENT()));
                                ui.add(egui::Label::new(note_job(&line.spans, 11.5, theme::TEXT())).wrap());
                            });
                            ui.add_space(4.0);
                        }
                        NoteKind::Text => {
                            ui.add(egui::Label::new(note_job(&line.spans, 11.5, theme::TEXT())).wrap());
                            ui.add_space(4.0);
                        }
                    }
                }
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
                            release_notes(ui, &c.release.notes, c.release.version());
                        } else {
                            let lines = vec![
                                format!("You have v{} — the new release v{} is available.", current, c.release.version()),
                                format!("This release has no installer for {} — open the release page to download it manually.", platform.label()),
                            ];
                            banner(ui, theme::AMBER_SOFT(), theme::AMBER_BORDER(), theme::AMBER(), &format!("GeneCraft {} is available", c.release.version()), &lines, &mut acts);
                            ui.add_space(8.0);
                            release_notes(ui, &c.release.notes, c.release.version());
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
    #[test]
    fn stacked_release_notes_are_cut_to_the_new_version() {
        let notes = "GeneCraft 1.17.0 — what's new\n\n- **New thing.** Does stuff.\n\nGeneCraft 1.16.0 — what's new\n\n- **Old thing.** Old.\n";
        assert_eq!(notes_for_release(notes, "1.17.0").trim(), "GeneCraft 1.17.0 — what's new\n\n- **New thing.** Does stuff.");
        // the matching section is found wherever it sits in a stacked body
        assert_eq!(notes_for_release(notes, "1.16.0").trim(), "GeneCraft 1.16.0 — what's new\n\n- **Old thing.** Old.");
        // a version that is not named falls back to the first (newest) section
        assert!(notes_for_release(notes, "1.15.0").contains("1.17.0") && !notes_for_release(notes, "1.15.0").contains("Old thing"));
        // no version headings at all: the text is used as it is
        assert_eq!(notes_for_release("## Highlights\n- A\n", "1.17.0"), "## Highlights\n- A\n");
    }

    #[test]
    fn release_notes_are_parsed_into_headings_bullets_and_styled_spans() {
        let notes = "GeneCraft 1.17.0 — what's new\n\n- **Agarose gel recipe.** **Actions → Reaction Setup…** shows `--dialog recipe` numbers.\n- Plain bullet\n\n## Highlights\n- one\nplain text line\n";
        let lines = parse_notes(notes, "1.17.0");
        assert_eq!(lines.len(), 5, "{:?}", lines);
        assert_eq!(lines[0].kind, NoteKind::Bullet);
        assert_eq!(lines[0].spans[0], ("Agarose gel recipe.".to_string(), SpanStyle::Bold));
        assert!(lines[0].spans.iter().any(|(t, s)| t.contains("--dialog recipe") && *s == SpanStyle::Code), "{:?}", lines[0].spans);
        // no markdown asterisks or backticks survive in the display text
        for l in &lines {
            for (t, _) in &l.spans {
                assert!(!t.contains("**") && !t.contains('`'), "markdown left in {:?}", t);
            }
        }
        assert_eq!(lines[1].kind, NoteKind::Bullet);
        assert_eq!(lines[1].spans, vec![("Plain bullet".to_string(), SpanStyle::Normal)]);
        assert_eq!(lines[2].kind, NoteKind::Heading);
        assert_eq!(lines[3].kind, NoteKind::Bullet);
        assert_eq!(lines[4].kind, NoteKind::Text);
        // the version heading line itself is not repeated under the dialog's "What's new" title
        assert!(lines.iter().all(|l| !l.spans.iter().any(|(t, _)| t.contains("what's new"))));
        assert!(parse_notes("   \n", "1.17.0").is_empty());
    }

    #[test]
    fn notes_render_styled_without_markdown_marks() {
        let ctx = egui::Context::default();
        ctx.set_fonts(theme::fonts());
        theme::apply(&ctx, false);
        let notes = "GeneCraft 1.17.0 — what's new\n\n- **Bold lead.** and `code`.\n\nGeneCraft 1.16.0 — what's new\n\n- **Old.**\n";
        let mut out = None;
        for _ in 0..2 {
            out = Some(ctx.run(egui::RawInput::default(), |cx| {
                egui::CentralPanel::default().show(cx, |ui| {
                    release_notes(ui, notes, "1.17.0");
                });
            }));
        }
        let out = out.unwrap();
        let mut texts = Vec::new();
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
        for cs in &out.shapes {
            walk(&cs.shape, &mut texts);
        }
        assert!(texts.iter().any(|t| t.starts_with("Bold lead.") && t.contains("and code.")), "bullet text as one job: {:?}", texts);
        assert!(texts.iter().any(|t| t == "•"), "bullet marker is drawn: {:?}", texts);
        assert!(texts.iter().all(|t| !t.contains("**") && !t.contains('`') && !t.contains("Old.")), "no raw markdown and no older version: {:?}", texts);
    }

}
