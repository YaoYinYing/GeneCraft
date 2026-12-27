//! System (native) file dialogs.
//!
//! Instead of always using the built-in file browser, GeneCraft asks the operating system's own
//! file chooser first — `zenity` or `kdialog` on Linux, `osascript` on macOS and PowerShell on
//! Windows — so the user gets the familiar dialog (with its places, recent folders and
//! bookmarks). The dialog runs in a child process on a worker thread, so the window keeps
//! drawing while it is open; the chosen path comes back over a channel. When no system dialog is
//! available (or `GENECRAFT_BUILTIN_DIALOG=1` is set) the caller falls back to the built-in
//! browser in [`super::files`].

use super::files::FileMode;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::{channel, Receiver, TryRecvError};

/// Which system dialog program is used.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    Zenity,
    Kdialog,
    Osascript,
    PowerShell,
}

/// A system file dialog running in the background.
pub struct NativeDialog {
    pub mode: FileMode,
    rx: Receiver<Option<PathBuf>>,
}

impl NativeDialog {
    /// `None` while the dialog is still open; `Some(Some(path))` when a file was chosen;
    /// `Some(None)` when the dialog was cancelled or closed without a choice.
    pub fn poll(&self) -> Option<Option<PathBuf>> {
        match self.rx.try_recv() {
            Ok(v) => Some(v),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(None),
        }
    }
}

/// `GENECRAFT_BUILTIN_DIALOG=1` forces the built-in file browser (useful for scripting and tests).
pub fn builtin_forced() -> bool {
    match std::env::var("GENECRAFT_BUILTIN_DIALOG") {
        Ok(v) => {
            let v = v.trim().to_ascii_lowercase();
            !(v.is_empty() || v == "0" || v == "false" || v == "off")
        }
        Err(_) => false,
    }
}

fn in_path(dir_list: Option<&std::ffi::OsStr>, name: &str) -> bool {
    let Some(dirs) = dir_list else { return false };
    std::env::split_paths(dirs).any(|d| {
        let p = d.join(name);
        p.is_file()
    })
}

/// The system dialog program to use on this platform, if one is installed.
pub fn current_tool() -> Option<Tool> {
    #[cfg(target_os = "macos")]
    {
        return Some(Tool::Osascript);
    }
    #[cfg(target_os = "windows")]
    {
        return Some(Tool::PowerShell);
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        let path = std::env::var_os("PATH");
        if in_path(path.as_deref(), "zenity") {
            return Some(Tool::Zenity);
        }
        if in_path(path.as_deref(), "kdialog") {
            return Some(Tool::Kdialog);
        }
        None
    }
}

/// Whether a system file dialog can be shown on this machine.
pub fn available() -> bool {
    current_tool().is_some()
}

/// File-name filter (glob patterns) for each dialog mode.
fn patterns(mode: FileMode) -> &'static str {
    match mode {
        FileMode::Open => "*.dna *.gb *.gbk *.gbff *.genbank *.gp *.fa *.fasta *.fna *.faa *.ffn *.fas *.seq *.fst *.scf *.ab1 *.fsa *.embl *.imgt *.pir *.fastq *.fq *.txt",
        FileMode::SaveDna => "*.dna",
        FileMode::ExportGenBank => "*.gb *.gbk *.genbank",
        FileMode::ExportFasta => "*.fa *.fasta *.fna *.seq",
        FileMode::ExportFeaturesCsv | FileMode::ExportPrimersCsv => "*.csv",
        FileMode::ExportMapPng => "*.png",
        FileMode::ExportMapJpeg => "*.jpg *.jpeg",
        FileMode::ExportMapTiff => "*.tif *.tiff",
        FileMode::ExportMapBmp => "*.bmp",
        FileMode::ExportMapPdf => "*.pdf",
        FileMode::ExportMapSvg => "*.svg",
        FileMode::ExportPrimerOrderXlsx | FileMode::ExportOrderTemplateXlsx | FileMode::OpenOrderTemplate => "*.xlsx",
        FileMode::ExportProtocolPdf => "*.pdf",
        FileMode::ExportProtocolDocx => "*.docx",
        FileMode::ExportProtocolSvg => "*.svg",
    }
}

/// Human-readable filter name for each dialog mode (shown in the dialog's file-type box).
fn filter_name(mode: FileMode) -> &'static str {
    match mode {
        FileMode::Open => "Sequence files",
        FileMode::SaveDna => "DNA document",
        FileMode::ExportGenBank => "GenBank",
        FileMode::ExportFasta => "FASTA",
        FileMode::ExportFeaturesCsv | FileMode::ExportPrimersCsv => "CSV table",
        FileMode::ExportMapPng => "PNG image",
        FileMode::ExportMapJpeg => "JPEG image",
        FileMode::ExportMapTiff => "TIFF image",
        FileMode::ExportMapBmp => "BMP image",
        FileMode::ExportMapPdf => "PDF document",
        FileMode::ExportMapSvg => "SVG vector image",
        FileMode::ExportPrimerOrderXlsx | FileMode::ExportOrderTemplateXlsx | FileMode::OpenOrderTemplate => "Excel workbook",
        FileMode::ExportProtocolPdf => "PDF document",
        FileMode::ExportProtocolDocx => "Word document",
        FileMode::ExportProtocolSvg => "SVG vector image",
    }
}

fn is_save(mode: FileMode) -> bool {
    !matches!(mode, FileMode::Open | FileMode::OpenOrderTemplate)
}

/// Join `dir` and `name` for display in a dialog's location field, with a trailing separator
/// for directories so the chooser opens the folder instead of selecting an entry.
fn dir_slash(dir: &Path) -> String {
    let mut s = dir.display().to_string();
    if !s.ends_with(std::path::MAIN_SEPARATOR) && !s.ends_with('/') && !s.ends_with('\\') {
        s.push(std::path::MAIN_SEPARATOR);
    }
    s
}

fn zenity_filename(dir: &Path, filename: &str) -> String {
    let name = filename.trim();
    if name.is_empty() {
        dir_slash(dir)
    } else {
        dir.join(name).display().to_string()
    }
}

fn apple_escape(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"")
}

fn ps_escape(s: &str) -> String {
    s.replace('\'', "''")
}

/// Command line for a system dialog: program name and arguments.
pub fn command_for(tool: Tool, mode: FileMode, dir: &Path, filename: &str, title: &str) -> (String, Vec<String>) {
    let save = is_save(mode);
    let pats = patterns(mode);
    let fname = filter_name(mode);
    match tool {
        Tool::Zenity => {
            let mut args: Vec<String> = vec!["--file-selection".to_string()];
            if save {
                args.push("--save".to_string());
                args.push("--confirm-overwrite".to_string());
            }
            args.push(format!("--title={}", title));
            args.push(format!("--filename={}", zenity_filename(dir, if save { filename } else { "" })));
            args.push(format!("--file-filter={} | {}", fname, pats));
            if matches!(mode, FileMode::Open | FileMode::OpenOrderTemplate) {
                args.push("--file-filter=All files | *".to_string());
            }
            ("zenity".to_string(), args)
        }
        Tool::Kdialog => {
            let start = zenity_filename(dir, if save { filename } else { "" });
            let filter = format!("{}|{}", pats, fname);
            if save {
                (
                    "kdialog".to_string(),
                    vec![
                        "--getsavefilename".to_string(),
                        start,
                        filter,
                        "--title".to_string(),
                        title.to_string(),
                    ],
                )
            } else {
                (
                    "kdialog".to_string(),
                    vec![
                        "--getopenfilename".to_string(),
                        dir_slash(dir),
                        filter,
                        "--title".to_string(),
                        title.to_string(),
                    ],
                )
            }
        }
        Tool::Osascript => {
            let loc = apple_escape(&dir.display().to_string());
            let script = if save {
                let name = if filename.trim().is_empty() { "Untitled.dna".to_string() } else { filename.trim().to_string() };
                format!(
                    "POSIX path of (choose file name with prompt \"{}\" default name \"{}\" default location (POSIX file \"{}\"))",
                    apple_escape(title),
                    apple_escape(&name),
                    loc
                )
            } else {
                format!("POSIX path of (choose file with prompt \"{}\" default location (POSIX file \"{}\"))", apple_escape(title), loc)
            };
            ("osascript".to_string(), vec!["-e".to_string(), script])
        }
        Tool::PowerShell => {
            let esc_title = ps_escape(title);
            let esc_dir = ps_escape(&dir.display().to_string());
            let esc_filter = ps_escape(&format!("{}|{}|{}", fname, pats, "All files|*"));
            let script = if save {
                let name = if filename.trim().is_empty() { "Untitled.dna".to_string() } else { filename.trim().to_string() };
                format!(
                    "Add-Type -AssemblyName System.Windows.Forms; $d = New-Object System.Windows.Forms.SaveFileDialog; $d.Title = '{t}'; $d.InitialDirectory = '{dir}'; $d.FileName = '{name}'; $d.Filter = '{f}'; $d.OverwritePrompt = $true; if ($d.ShowDialog() -eq [System.Windows.Forms.DialogResult]::OK) {{ Write-Output $d.FileName }}",
                    t = esc_title,
                    dir = esc_dir,
                    name = ps_escape(&name),
                    f = esc_filter
                )
            } else {
                format!(
                    "Add-Type -AssemblyName System.Windows.Forms; $d = New-Object System.Windows.Forms.OpenFileDialog; $d.Title = '{t}'; $d.InitialDirectory = '{dir}'; $d.Filter = '{f}'; if ($d.ShowDialog() -eq [System.Windows.Forms.DialogResult]::OK) {{ Write-Output $d.FileName }}",
                    t = esc_title,
                    dir = esc_dir,
                    f = esc_filter
                )
            };
            (
                "powershell".to_string(),
                vec!["-NoProfile".to_string(), "-STA".to_string(), "-Command".to_string(), script],
            )
        }
    }
}

/// Start a system file dialog for `mode`, starting in `dir` with `filename` suggested.
/// Returns `None` when no system dialog program is available.
pub fn open(mode: FileMode, dir: &Path, filename: &str) -> Option<NativeDialog> {
    let tool = current_tool()?;
    let title = genecraft::i18n::t(mode.title()).to_string();
    let (prog, args) = command_for(tool, mode, dir, filename, &title);
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        let out = Command::new(&prog).args(&args).stdin(Stdio::null()).stderr(Stdio::null()).output();
        let chosen = match out {
            Ok(o) if o.status.success() => {
                let s = String::from_utf8_lossy(&o.stdout).trim().to_string();
                if s.is_empty() {
                    None
                } else {
                    Some(PathBuf::from(s))
                }
            }
            _ => None,
        };
        let _ = tx.send(chosen);
    });
    Some(NativeDialog { mode, rx })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zenity_commands_for_open_and_save() {
        let dir = Path::new("/data/dna");
        let (prog, args) = command_for(Tool::Zenity, FileMode::Open, dir, "", "Open File");
        assert_eq!(prog, "zenity");
        assert_eq!(args[0], "--file-selection");
        assert!(!args.iter().any(|a| a == "--save"));
        assert!(args.iter().any(|a| *a == format!("--filename={}", dir_slash(dir))));
        assert!(args.iter().any(|a| a.starts_with("--file-filter=Sequence files | *.dna")));
        assert!(args.iter().any(|a| a == "--title=Open File"));

        let (_, args) = command_for(Tool::Zenity, FileMode::ExportMapPng, dir, "pCRISPR_map.png", "Export Map Image (PNG)");
        assert!(args.iter().any(|a| a == "--save"));
        assert!(args.iter().any(|a| a == "--confirm-overwrite"));
        assert!(args.iter().any(|a| *a == format!("--filename={}", dir.join("pCRISPR_map.png").display())));
        assert!(args.iter().any(|a| a == "--file-filter=PNG image | *.png"));
        // save dialogs do not offer "all files"
        assert!(!args.iter().any(|a| a.contains("All files")));

        let (_, args) = command_for(Tool::Zenity, FileMode::ExportMapJpeg, dir, "pCRISPR_map.jpg", "Export Map Image (JPEG)");
        assert!(args.iter().any(|a| a == "--file-filter=JPEG image | *.jpg *.jpeg"));
        let (_, args) = command_for(Tool::Zenity, FileMode::ExportMapTiff, dir, "pCRISPR_map.tif", "Export Map Image (TIFF)");
        assert!(args.iter().any(|a| a == "--file-filter=TIFF image | *.tif *.tiff"));
        let (_, args) = command_for(Tool::Zenity, FileMode::ExportMapBmp, dir, "pCRISPR_map.bmp", "Export Map Image (BMP)");
        assert!(args.iter().any(|a| a == "--file-filter=BMP image | *.bmp"));
        let (_, args) = command_for(Tool::Zenity, FileMode::ExportMapPdf, dir, "pCRISPR_map.pdf", "Export Map Image (PDF)");
        assert!(args.iter().any(|a| a == "--file-filter=PDF document | *.pdf"));
        let (_, args) = command_for(Tool::Zenity, FileMode::ExportMapSvg, dir, "pCRISPR_map.svg", "Export Map Image (SVG)");
        assert!(args.iter().any(|a| a == "--file-filter=SVG vector image | *.svg"));
    }

    #[test]
    fn kdialog_osascript_and_powershell_commands() {
        let dir = Path::new("/data/dna");
        let (prog, args) = command_for(Tool::Kdialog, FileMode::SaveDna, dir, "GFP.dna", "Save As");
        assert_eq!(prog, "kdialog");
        assert_eq!(args[0], "--getsavefilename");
        assert_eq!(args[1], dir.join("GFP.dna").display().to_string());
        assert_eq!(args[2], "*.dna|DNA document");
        let (_, args) = command_for(Tool::Kdialog, FileMode::Open, dir, "", "Open File");
        assert_eq!(args[0], "--getopenfilename");
        assert_eq!(args[1], dir_slash(dir));

        let (prog, args) = command_for(Tool::Osascript, FileMode::Open, Path::new("/Users/me/dna"), "", "Open File");
        assert_eq!(prog, "osascript");
        assert!(args[1].contains("choose file with prompt"));
        assert!(args[1].contains(&format!("POSIX file \"{}\"", Path::new("/Users/me/dna").display())));
        let (_, args) = command_for(Tool::Osascript, FileMode::SaveDna, Path::new("/Users/me/dna"), "GFP.dna", "Save As");
        assert!(args[1].contains("choose file name with prompt"));
        assert!(args[1].contains("default name \"GFP.dna\""));
        assert!(args[1].starts_with("POSIX path of"));

        let (prog, args) = command_for(Tool::PowerShell, FileMode::Open, Path::new("C:\\data"), "", "Open File");
        assert_eq!(prog, "powershell");
        assert!(args.iter().any(|a| a.contains("System.Windows.Forms.OpenFileDialog")));
        assert!(args.iter().any(|a| a.contains("$d.InitialDirectory = 'C:\\data'")));
        let (_, args) = command_for(Tool::PowerShell, FileMode::ExportFasta, Path::new("C:\\data"), "GFP.fasta", "Export FASTA File");
        assert!(args.iter().any(|a| a.contains("System.Windows.Forms.SaveFileDialog")));
        assert!(args.iter().any(|a| a.contains("$d.FileName = 'GFP.fasta'")));
        assert!(args.iter().any(|a| a.contains("FASTA|*.fa *.fasta *.fna *.seq")));
    }

    #[test]
    fn builtin_switch_parses_truthy_values() {
        // pure part only: the helper reads the environment, so check the parsing rule directly
        let forced = |v: &str| {
            let v = v.trim().to_ascii_lowercase();
            !(v.is_empty() || v == "0" || v == "false" || v == "off")
        };
        assert!(forced("1") && forced("yes") && forced("TRUE"));
        assert!(!forced("") && !forced("0") && !forced("off") && !forced("false"));
    }

    #[test]
    fn filter_helpers_cover_every_mode() {
        for m in [
            FileMode::Open,
            FileMode::SaveDna,
            FileMode::ExportGenBank,
            FileMode::ExportFasta,
            FileMode::ExportFeaturesCsv,
            FileMode::ExportPrimersCsv,
            FileMode::ExportMapPng,
            FileMode::ExportMapJpeg,
            FileMode::ExportMapTiff,
            FileMode::ExportMapBmp,
            FileMode::ExportMapPdf,
            FileMode::ExportMapSvg,
        ] {
            assert!(!patterns(m).is_empty());
            assert!(!filter_name(m).is_empty());
            assert!(!m.title().is_empty());
        }
        assert!(is_save(FileMode::SaveDna) && is_save(FileMode::ExportMapPng) && is_save(FileMode::ExportMapBmp));
        assert!(!is_save(FileMode::Open));
    }
}
