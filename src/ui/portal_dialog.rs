//! Team web portal dialog: start/stop the built-in sharing server and show its address.

use genecraft::i18n::t as tr;
use super::dialogs::modal_icon;
use super::icons::Icon;
use super::theme;
use eframe::egui::{self, Align, Color32, Layout, RichText, ScrollArea, Stroke, Vec2};
use genecraft::model::DnaDoc;
use genecraft::portal::Portal;
use std::path::PathBuf;

pub struct PortalState {
    pub dir: String,
    pub port: String,
    pub portal: Option<Portal>,
    pub error: String,
}

fn default_dir() -> PathBuf {
    if let Ok(home) = std::env::var("HOME") {
        if !home.is_empty() {
            return PathBuf::from(home).join("GeneCraft Portal");
        }
    }
    if let Ok(profile) = std::env::var("USERPROFILE") {
        if !profile.is_empty() {
            return PathBuf::from(profile).join("GeneCraft Portal");
        }
    }
    std::env::temp_dir().join("GeneCraft Portal")
}

impl PortalState {
    /// Default shared folder: the folder of the active document when it has been saved,
    /// otherwise a "GeneCraft Portal" folder in the home directory.
    pub fn new(docs: &[DnaDoc], active: usize) -> Self {
        let dir = docs
            .get(active)
            .and_then(|d| d.path.as_ref())
            .and_then(|p| p.parent())
            .map(|p| p.to_path_buf())
            .unwrap_or_else(default_dir);
        PortalState { dir: dir.to_string_lossy().to_string(), port: "8787".to_string(), portal: None, error: String::new() }
    }

    pub fn start(&mut self) {
        self.error.clear();
        let dir = self.dir.trim().to_string();
        if dir.is_empty() {
            self.error = "Enter the folder you want to share.".to_string();
            return;
        }
        let port: u16 = match self.port.trim().parse::<u16>() {
            Ok(p) if p >= 1 => p,
            _ => {
                self.error = "Enter a port number between 1 and 65535 (8787 works well).".to_string();
                return;
            }
        };
        match Portal::start(std::path::Path::new(&dir), port) {
            Ok(p) => self.portal = Some(p),
            Err(e) => self.error = e,
        }
    }

    pub fn stop(&mut self) {
        if let Some(mut p) = self.portal.take() {
            p.stop();
        }
    }
}

pub fn portal_dialog(ctx: &egui::Context, st: &mut PortalState) -> bool {
    let mut close = false;
    let mut start = false;
    let mut stop = false;
    let mut copy_url: Option<String> = None;
    let running = st.portal.is_some();
    if running {
        ctx.request_repaint_after(std::time::Duration::from_secs(1));
    }
    let (_, xclosed) = modal_icon(ctx, "portal_dialog", Some(Icon::Portal), tr("Team Web Portal"), 660.0, |ui| {
        ui.label(
            RichText::new(
                "Share a folder of sequence files with everyone on your network. Anyone who can reach the address below opens the portal in a browser to browse and inspect files, upload new sequences, download them and leave comments the whole team sees.",
            )
            .size(12.5)
            .color(theme::TEXT()),
        );
        ui.add_space(10.0);
        ui.add_enabled_ui(!running, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("Shared folder:").size(12.0).color(theme::TEXT_MUTED()));
                theme::text_edit(ui, &mut st.dir, "/path/to/shared/folder", 420.0);
                let w = ui.available_width();
                ui.allocate_ui_with_layout(Vec2::new(w, 24.0), Layout::right_to_left(Align::Center), |ui| {
                    theme::text_edit_mono(ui, &mut st.port, "8787", 62.0);
                    ui.add_space(4.0);
                    ui.label(RichText::new("Port:").size(12.0).color(theme::TEXT_MUTED()));
                });
            });
        });
        ui.add_space(4.0);
        ui.label(
            RichText::new("Accepted files: .dna, GenBank, EMBL, FASTA, UniProt, PIR, FASTQ, .scf/.ab1 traces and plain sequence text. The folder is created when missing.")
                .size(11.0)
                .color(theme::TEXT_FAINT()),
        );
        ui.add_space(10.0);
        if !st.error.is_empty() {
            egui::Frame::NONE
                .fill(theme::AMBER_SOFT())
                .stroke(Stroke::new(1.0, theme::AMBER_BORDER()))
                .corner_radius(7)
                .inner_margin(egui::Margin::symmetric(12, 8))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(RichText::new(&st.error).font(theme::bold(12.0)).color(theme::lit(0x5c, 0x44, 0x00)));
                });
            ui.add_space(8.0);
        }
        if let Some(p) = st.portal.as_ref() {
            let urls = p.urls();
            egui::Frame::NONE
                .fill(theme::GREEN_SOFT())
                .stroke(Stroke::new(1.0, theme::GREEN_BORDER()))
                .corner_radius(7)
                .inner_margin(egui::Margin::symmetric(12, 9))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        let (ir, _) = ui.allocate_exact_size(Vec2::splat(14.0), egui::Sense::hover());
                        super::icons::paint(ui.painter(), egui::Rect::from_center_size(ir.center(), Vec2::splat(14.0)), Icon::Portal, theme::lit(0x1c, 0x5e, 0x37));
                        ui.label(RichText::new("Portal is live — share these addresses with your team").font(theme::bold(12.5)).color(theme::lit(0x1c, 0x5e, 0x37)));
                    });
                    ui.add_space(4.0);
                    for (i, url) in urls.iter().enumerate() {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(if i == 0 { "This computer:" } else { "Network:" }).size(11.5).color(theme::lit(0x1c, 0x5e, 0x37)));
                            ui.label(RichText::new(url).font(theme::mono_bold(12.5)).color(theme::lit(0x14, 0x43, 0x28)));
                            if theme::soft_button(ui, tr("Copy")).clicked() {
                                copy_url = Some(url.clone());
                            }
                        });
                    }
                    ui.add_space(2.0);
                    ui.label(
                        RichText::new("Collaborators on other computers use the network address. Closing this window stops sharing.")
                            .size(11.0)
                            .color(theme::lit(0x1c, 0x5e, 0x37)),
                    );
                });
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                theme::badge(ui, &format!("{} file(s) shared", p.file_count()), theme::ACCENT_SOFT(), theme::ACCENT());
                ui.add_space(4.0);
                theme::badge(ui, &format!("{} comment(s)", p.comment_count()), theme::GREEN_SOFT(), theme::GREEN());
                ui.add_space(4.0);
                theme::badge(ui, &format!("{} request(s) served", p.requests()), theme::lit(0xea, 0xef, 0xf5), theme::lit(0x3d, 0x4a, 0x5c));
            });
            ui.add_space(8.0);
            ui.label(RichText::new("Recent activity").font(theme::bold(12.0)).color(theme::TEXT()));
            ui.add_space(3.0);
            let act = p.activity();
            egui::Frame::NONE
                .fill(theme::BG_SOFT())
                .stroke(Stroke::new(1.0, theme::BORDER_SOFT()))
                .corner_radius(7)
                .show(ui, |ui| {
                    ScrollArea::vertical().id_salt("portal_activity").max_height(132.0).auto_shrink([false, false]).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        if act.is_empty() {
                            ui.add_space(8.0);
                            ui.vertical_centered(|ui| {
                                ui.label(RichText::new("No activity yet — uploads and comments from collaborators show up here.").size(11.5).color(theme::TEXT_MUTED()));
                            });
                            ui.add_space(8.0);
                        }
                        for a in &act {
                            let hhmm = a.time.get(11..16).unwrap_or("");
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(hhmm).font(theme::mono(10.5)).color(theme::TEXT_FAINT()));
                                ui.label(RichText::new(&a.who).font(theme::bold(11.5)).color(theme::TEXT()));
                                ui.label(RichText::new(&a.what).size(11.5).color(theme::TEXT_MUTED()));
                            });
                        }
                    });
                });
        }
        ui.add_space(10.0);
        theme::hline(ui, theme::BORDER_SOFT());
        ui.add_space(8.0);
        let fw = ui.available_width();
        ui.allocate_ui_with_layout(Vec2::new(fw, 30.0), Layout::right_to_left(Align::Center), |ui| {
            if theme::soft_button(ui, if running { "Close Portal Window" } else { "Close" }).clicked() {
                close = true;
            }
            if running {
                ui.add_space(6.0);
                let btn = egui::Button::new(RichText::new(tr("Stop Sharing")).color(Color32::WHITE).font(theme::bold(12.5)))
                    .fill(theme::RED())
                    .stroke(Stroke::new(1.0, theme::RED()))
                    .corner_radius(6)
                    .min_size(Vec2::new(108.0, 28.0));
                if ui.add(btn).clicked() {
                    stop = true;
                }
            } else {
                ui.add_space(6.0);
                let btn = egui::Button::new(RichText::new(tr("Start Sharing")).color(Color32::WHITE).font(theme::bold(12.5)))
                    .fill(theme::ACCENT())
                    .stroke(Stroke::new(1.0, theme::ACCENT_DARK()))
                    .corner_radius(6)
                    .min_size(Vec2::new(112.0, 28.0));
                if ui.add(btn).clicked() {
                    start = true;
                }
            }
        });
    });
    if let Some(u) = copy_url {
        ctx.copy_text(u);
    }
    if start {
        st.start();
    }
    if stop {
        st.stop();
    }
    if xclosed || close {
        st.stop();
        return false;
    }
    true
}
