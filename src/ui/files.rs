//! In-app file browser used for opening files and saving / exporting documents.

use genecraft::i18n::t as tr;
use super::dialogs::{field_label, modal};
use super::{theme, Action};
use eframe::egui::{self, Align, Color32, Layout, ScrollArea, Sense, Stroke, Vec2};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FileMode {
    Open,
    SaveDna,
    ExportGenBank,
    ExportFasta,
    ExportFeaturesCsv,
    ExportPrimersCsv,
    ExportMapPng,
    ExportMapJpeg,
    ExportMapTiff,
    ExportMapBmp,
    ExportMapPdf,
    ExportMapSvg,
    ExportPrimerOrderXlsx,
    ExportOrderTemplateXlsx,
    ExportProtocolPdf,
    ExportProtocolDocx,
    ExportProtocolSvg,
    OpenOrderTemplate,
}

impl FileMode {
    pub fn title(self) -> &'static str {
        match self {
            FileMode::Open => "Open File",
            FileMode::SaveDna => "Save As",
            FileMode::ExportGenBank => "Export GenBank File",
            FileMode::ExportFasta => "Export FASTA File",
            FileMode::ExportFeaturesCsv => "Export Features Table (CSV)",
            FileMode::ExportPrimersCsv => "Export Primers Table (CSV)",
            FileMode::ExportMapPng => "Export Map Image (PNG)",
            FileMode::ExportMapJpeg => "Export Map Image (JPEG)",
            FileMode::ExportMapTiff => "Export Map Image (TIFF)",
            FileMode::ExportMapBmp => "Export Map Image (BMP)",
            FileMode::ExportMapPdf => "Export Map Image (PDF)",
            FileMode::ExportMapSvg => "Export Map Image (SVG)",
            FileMode::ExportPrimerOrderXlsx => "Export Primer Order Sheet (XLSX)",
            FileMode::ExportOrderTemplateXlsx => "Save Starter Order Template (XLSX)",
            FileMode::ExportProtocolPdf => "Export Primer Design Protocol (PDF)",
            FileMode::ExportProtocolDocx => "Export Primer Design Protocol (Word)",
            FileMode::ExportProtocolSvg => "Export Cloning Process Diagram (SVG)",
            FileMode::OpenOrderTemplate => "Register Primer Order Template",
        }
    }

    /// File dialog mode for a map image format chosen in the Export Map Image dialog.
    pub fn for_map_format(f: super::map_export::MapExportFormat) -> FileMode {
        use super::map_export::MapExportFormat as F;
        match f {
            F::Png => FileMode::ExportMapPng,
            F::Jpeg => FileMode::ExportMapJpeg,
            F::Tiff => FileMode::ExportMapTiff,
            F::Bmp => FileMode::ExportMapBmp,
            F::Pdf => FileMode::ExportMapPdf,
            F::Svg => FileMode::ExportMapSvg,
        }
    }

    /// Usual file extension for a map image export mode.
    pub fn map_ext(self) -> Option<&'static str> {
        match self {
            FileMode::ExportMapPng => Some("png"),
            FileMode::ExportMapJpeg => Some("jpg"),
            FileMode::ExportMapTiff => Some("tif"),
            FileMode::ExportMapBmp => Some("bmp"),
            FileMode::ExportMapPdf => Some("pdf"),
            FileMode::ExportMapSvg => Some("svg"),
            _ => None,
        }
    }
    fn ok_label(self) -> &'static str {
        match self {
            FileMode::Open => "Open",
            FileMode::SaveDna => "Save",
            FileMode::ExportGenBank => "Export",
            FileMode::ExportFasta => "Export",
            FileMode::ExportFeaturesCsv
            | FileMode::ExportPrimersCsv
            | FileMode::ExportMapPng
            | FileMode::ExportMapJpeg
            | FileMode::ExportMapTiff
            | FileMode::ExportMapBmp
            | FileMode::ExportMapPdf
            | FileMode::ExportMapSvg
            | FileMode::ExportPrimerOrderXlsx
            | FileMode::ExportOrderTemplateXlsx
            | FileMode::ExportProtocolPdf
            | FileMode::ExportProtocolDocx
            | FileMode::ExportProtocolSvg => "Export",
            FileMode::OpenOrderTemplate => "Register",
        }
    }
    fn wants_files(self, name: &str) -> bool {
        match self {
            FileMode::Open => {
                let lower = name.to_ascii_lowercase();
                [".dna", ".gb", ".gbk", ".gbff", ".genbank", ".gp", ".fa", ".fasta", ".fna", ".faa", ".ffn", ".fas", ".seq", ".fst", ".scf", ".ab1", ".fsa", ".embl", ".imgt", ".pir", ".fastq", ".fq", ".txt"]
                    .iter()
                    .any(|ext| lower.ends_with(ext))
            }
            FileMode::OpenOrderTemplate => name.to_ascii_lowercase().ends_with(".xlsx"),
            _ => false,
        }
    }
}

/// The action for a file chosen in a file dialog (system or built-in). Export targets get their
/// usual extension when the chosen name has none.
pub fn action_for(mode: FileMode, path: PathBuf) -> Action {
    let with_ext = |ext: &str| if path.extension().is_none() { path.with_extension(ext) } else { path.clone() };
    match mode {
        FileMode::Open => Action::OpenPath(path),
        FileMode::SaveDna => Action::SaveDocTo(path),
        FileMode::ExportGenBank => Action::ExportGenBankTo(with_ext("gb")),
        FileMode::ExportFasta => Action::ExportFastaTo(with_ext("fasta")),
        FileMode::ExportFeaturesCsv => Action::ExportFeaturesCsvTo(with_ext("csv")),
        FileMode::ExportPrimersCsv => Action::ExportPrimersCsvTo(with_ext("csv")),
        FileMode::ExportMapPng => Action::ExportMapImageTo(with_ext("png")),
        FileMode::ExportMapJpeg => Action::ExportMapImageTo(with_ext("jpg")),
        FileMode::ExportMapTiff => Action::ExportMapImageTo(with_ext("tif")),
        FileMode::ExportMapBmp => Action::ExportMapImageTo(with_ext("bmp")),
        FileMode::ExportMapPdf => Action::ExportMapImageTo(with_ext("pdf")),
        FileMode::ExportMapSvg => Action::ExportMapImageTo(with_ext("svg")),
        FileMode::ExportPrimerOrderXlsx => Action::ExportPrimerOrderXlsxTo(with_ext("xlsx")),
        FileMode::ExportOrderTemplateXlsx => Action::ExportOrderTemplateXlsxTo(with_ext("xlsx")),
        FileMode::ExportProtocolPdf => Action::ExportProtocolPdfTo(with_ext("pdf")),
        FileMode::ExportProtocolDocx => Action::ExportProtocolDocxTo(with_ext("docx")),
        FileMode::ExportProtocolSvg => Action::ExportProtocolSvgTo(with_ext("svg")),
        FileMode::OpenOrderTemplate => Action::RegisterOrderTemplate(path),
    }
}

pub struct FileDialogState {
    pub mode: FileMode,
    pub dir: PathBuf,
    pub entries: Vec<(String, bool)>, // (name, is_dir)
    pub loaded_dir: Option<PathBuf>,
    pub filename: String,
    pub error: String,
}

impl FileDialogState {
    pub fn new(mode: FileMode, dir: PathBuf, filename: String) -> Self {
        let mut st = FileDialogState {
            mode,
            dir,
            entries: Vec::new(),
            loaded_dir: None,
            filename,
            error: String::new(),
        };
        st.refresh();
        st
    }
    fn refresh(&mut self) {
        self.entries.clear();
        if let Ok(rd) = std::fs::read_dir(&self.dir) {
            for e in rd.flatten() {
                let name = e.file_name().to_string_lossy().to_string();
                let is_dir = e.file_type().map(|t| t.is_dir()).unwrap_or(false);
                if name.starts_with('.') {
                    continue;
                }
                if !is_dir && !self.mode.wants_files(&name) {
                    continue;
                }
                self.entries.push((name, is_dir));
            }
        }
        self.entries.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.to_ascii_lowercase().cmp(&b.0.to_ascii_lowercase())));
        self.loaded_dir = Some(self.dir.clone());
    }
    fn navigate(&mut self, dir: PathBuf) {
        self.dir = dir;
        self.error.clear();
        self.refresh();
    }
}

pub fn show(ctx: &egui::Context, st: &mut FileDialogState, actions: &mut Vec<Action>) -> bool {
    if st.loaded_dir.as_ref() != Some(&st.dir) {
        st.refresh();
    }
    let mut closed = false;
    let mut confirm = false;
    let title = st.mode.title();
    let (_, xclosed) = modal(ctx, "file_dialog", title, 620.0, |ui| {
        // location row
        ui.horizontal(|ui| {
            if ui.add(egui::Button::new(egui::RichText::new(tr("↑ Up")).size(11.5)).corner_radius(5)).clicked() {
                if let Some(parent) = st.dir.parent().map(|p| p.to_path_buf()) {
                    st.dir = parent;
                    st.error.clear();
                }
            }
            if ui.add(egui::Button::new(egui::RichText::new(tr("⌂ Home")).size(11.5)).corner_radius(5)).clicked() {
                if let Some(home) = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")) {
                    st.dir = PathBuf::from(home);
                    st.error.clear();
                }
            }
            let path_txt = st.dir.display().to_string();
            egui::Frame::NONE.fill(theme::BG_SOFT()).stroke(Stroke::new(1.0, theme::BORDER_SOFT())).corner_radius(5).inner_margin(egui::Margin::symmetric(8, 4)).show(ui, |ui| {
                ui.set_width(450.0);
                ui.add(egui::Label::new(egui::RichText::new(path_txt).font(theme::mono(11.0)).color(theme::TEXT_MUTED())).truncate());
            });
        });
        ui.add_space(6.0);
        // listing
        egui::Frame::NONE.fill(theme::lit(255, 255, 255)).stroke(Stroke::new(1.0, theme::BORDER())).corner_radius(6).show(ui, |ui| {
            ScrollArea::vertical().id_salt("file_dialog_list").max_height(300.0).auto_shrink([false, false]).show(ui, |ui| {
                egui::Frame::NONE.inner_margin(egui::Margin::same(4)).show(ui, |ui| {
                    ui.set_width(580.0);
                    if st.entries.is_empty() {
                        ui.add_space(10.0);
                        ui.vertical_centered(|ui| {
                            ui.label(egui::RichText::new("This folder has no matching files.").size(12.0).color(theme::TEXT_MUTED()));
                        });
                        ui.add_space(10.0);
                    }
                    let mut nav_to: Option<PathBuf> = None;
                    for (name, is_dir) in &st.entries {
                        let w = ui.available_width();
                        let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 24.0), Sense::click());
                        let selected = !is_dir && st.filename == *name;
                        if selected {
                            ui.painter().rect_filled(rect, 4.0, theme::ACCENT_SOFT());
                        } else if resp.hovered() {
                            ui.painter().rect_filled(rect, 4.0, theme::BG_SOFT());
                        }
                        let col = if selected { theme::ACCENT_DARK() } else { theme::TEXT() };
                        let icon_x = rect.left() + 16.0;
                        if *is_dir {
                            let r = egui::Rect::from_center_size(egui::pos2(icon_x, rect.center().y), Vec2::new(14.0, 11.0));
                            ui.painter().rect_filled(r, 2.0, theme::lit(0xe2, 0xb9, 0x4c));
                            ui.painter().rect_stroke(r, 2.0, Stroke::new(1.0, theme::lit(0xb8, 0x8f, 0x24)), egui::StrokeKind::Inside);
                        } else {
                            let r = egui::Rect::from_center_size(egui::pos2(icon_x, rect.center().y), Vec2::new(10.0, 13.0));
                            ui.painter().rect_filled(r, 2.0, theme::lit(0x9f, 0xb2, 0xc7));
                        }
                        let font = if *is_dir { theme::bold(12.0) } else { egui::FontId::proportional(12.0) };
                        ui.painter().text(egui::pos2(rect.left() + 32.0, rect.center().y), egui::Align2::LEFT_CENTER, name, font, col);
                        let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                        if resp.double_clicked() {
                            if *is_dir {
                                nav_to = Some(st.dir.join(name));
                            } else {
                                st.filename = name.clone();
                                confirm = true;
                            }
                        } else if resp.clicked() && !*is_dir {
                            st.filename = name.clone();
                            st.error.clear();
                        }
                    }
                    if let Some(p) = nav_to {
                        st.dir = p;
                        st.error.clear();
                    }
                });
            });
        });
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            field_label(ui, "File name");
            if theme::text_edit(ui, &mut st.filename, "file name", 420.0).changed() {
                st.error.clear();
            }
        });
        ui.add_space(4.0);
        if !st.error.is_empty() {
            ui.label(egui::RichText::new(&st.error).size(12.0).color(theme::RED()));
        }
        ui.add_space(6.0);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let has_name = !st.filename.trim().is_empty();
            let btn = egui::Button::new(egui::RichText::new(st.mode.ok_label()).color(Color32::WHITE).font(theme::bold(12.5)))
                .fill(if has_name { theme::ACCENT() } else { theme::lit(0xb9, 0xc6, 0xd6) })
                .stroke(Stroke::new(1.0, if has_name { theme::ACCENT_DARK() } else { theme::lit(0xb9, 0xc6, 0xd6) }))
                .corner_radius(6)
                .min_size(Vec2::new(96.0, 28.0));
            if ui.add_enabled(has_name, btn).clicked() {
                confirm = true;
            }
            ui.add_space(6.0);
            if theme::soft_button(ui, tr("Cancel")).clicked() {
                closed = true;
            }
        });
    });
    if xclosed {
        closed = true;
    }
    if confirm && !closed {
        let name = st.filename.trim().to_string();
        if name.is_empty() {
            st.error = "Please enter a file name".to_string();
            return true;
        }
        let path: PathBuf = if Path::new(&name).is_absolute() { PathBuf::from(&name) } else { st.dir.join(&name) };
        match st.mode {
            FileMode::Open => {
                if !path.is_file() {
                    st.error = format!("File not found: {}", path.display());
                    return true;
                }
                actions.push(Action::OpenPath(path));
                closed = true;
            }
            FileMode::SaveDna => {
                if path.is_dir() {
                    st.error = "That is a folder; please enter a file name".to_string();
                    return true;
                }
                // documents are always saved in the native .dna format
                let path = if path.extension().is_none() { path.with_extension("dna") } else { path };
                actions.push(Action::SaveDocTo(path));
                closed = true;
            }
            FileMode::ExportGenBank => {
                let p = if path.extension().is_none() { path.with_extension("gb") } else { path };
                actions.push(Action::ExportGenBankTo(p));
                closed = true;
            }
            FileMode::ExportFasta => {
                let p = if path.extension().is_none() { path.with_extension("fasta") } else { path };
                actions.push(Action::ExportFastaTo(p));
                closed = true;
            }
            FileMode::ExportFeaturesCsv => {
                let p = if path.extension().is_none() { path.with_extension("csv") } else { path };
                actions.push(Action::ExportFeaturesCsvTo(p));
                closed = true;
            }
            FileMode::ExportPrimersCsv => {
                let p = if path.extension().is_none() { path.with_extension("csv") } else { path };
                actions.push(Action::ExportPrimersCsvTo(p));
                closed = true;
            }
            FileMode::ExportMapPng
            | FileMode::ExportMapJpeg
            | FileMode::ExportMapTiff
            | FileMode::ExportMapBmp
            | FileMode::ExportMapPdf
            | FileMode::ExportMapSvg => {
                let ext = st.mode.map_ext().unwrap_or("png");
                let p = if path.extension().is_none() { path.with_extension(ext) } else { path };
                actions.push(Action::ExportMapImageTo(p));
                closed = true;
            }
            FileMode::ExportPrimerOrderXlsx => {
                let p = if path.extension().is_none() { path.with_extension("xlsx") } else { path };
                actions.push(Action::ExportPrimerOrderXlsxTo(p));
                closed = true;
            }
            FileMode::ExportOrderTemplateXlsx => {
                let p = if path.extension().is_none() { path.with_extension("xlsx") } else { path };
                actions.push(Action::ExportOrderTemplateXlsxTo(p));
                closed = true;
            }
            FileMode::ExportProtocolPdf => {
                let p = if path.extension().is_none() { path.with_extension("pdf") } else { path };
                actions.push(Action::ExportProtocolPdfTo(p));
                closed = true;
            }
            FileMode::ExportProtocolDocx => {
                let p = if path.extension().is_none() { path.with_extension("docx") } else { path };
                actions.push(Action::ExportProtocolDocxTo(p));
                closed = true;
            }
            FileMode::ExportProtocolSvg => {
                let p = if path.extension().is_none() { path.with_extension("svg") } else { path };
                actions.push(Action::ExportProtocolSvgTo(p));
                closed = true;
            }
            FileMode::OpenOrderTemplate => {
                if !path.is_file() {
                    st.error = format!("File not found: {}", path.display());
                    return true;
                }
                actions.push(Action::RegisterOrderTemplate(path));
                closed = true;
            }
        }
    }
    !closed
}
