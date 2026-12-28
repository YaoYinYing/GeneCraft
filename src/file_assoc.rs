//! Registering GeneCraft with the operating system as the default application for the sequence
//! file formats it opens.
//!
//! Each platform uses its own per-user mechanism and never needs administrator rights:
//!
//! - **Linux** (freedesktop.org): a MIME package in `$XDG_DATA_HOME/mime/packages/genecraft.xml`
//!   (`update-mime-database`), a desktop entry in `$XDG_DATA_HOME/applications/genecraft.desktop`
//!   and the default entries in `$XDG_CONFIG_HOME/mimeapps.list`.
//! - **macOS**: `CFBundleDocumentTypes` in the application bundle's `Info.plist` and a
//!   LaunchServices re-registration.
//! - **Windows**: per-user `HKCU\Software\Classes\GeneCraft.*` program ids, the
//!   `HKCU\Software\GeneCraft\Capabilities` entry and the `RegisteredApplications` list.
//!
//! Everything is best effort and reported honestly: every function returns a status or an error
//! message for the interface, and nothing here touches files belonging to other applications
//! beyond adding or removing GeneCraft's own entries.

use std::path::{Path, PathBuf};

/// One group of file formats GeneCraft reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Format {
    /// Stable id used in the settings file.
    pub id: &'static str,
    /// English label (also the translation key) shown in Preferences.
    pub label: &'static str,
    /// Lower-case file extensions without the dot.
    pub extensions: &'static [&'static str],
    /// MIME types used on Linux (one per format).
    pub mime: &'static str,
    /// Plain English name used for the desktop entry, MIME package comment, Windows registry and
    /// macOS document type.
    pub os_name: &'static str,
    /// Short plain name used in status messages.
    pub short: &'static str,
}

/// The formats offered in Preferences → File associations. `.txt` is deliberately not included:
/// GeneCraft can read plain sequence text, but claiming every text file would be wrong.
pub const FORMATS: &[Format] = &[
    Format { id: "dna", label: "GeneCraft DNA (.dna)", extensions: &["dna"], mime: "application/x-genecraft-dna", os_name: "GeneCraft DNA document", short: "GeneCraft DNA" },
    Format { id: "genbank", label: "GenBank (.gb, .gbk, .gbff, .genbank)", extensions: &["gb", "gbk", "gbff", "genbank"], mime: "chemical/x-genbank", os_name: "GenBank sequence", short: "GenBank" },
    Format { id: "fasta", label: "FASTA (.fa, .fasta, .fna, …)", extensions: &["fa", "fasta", "fna", "faa", "ffn", "fas", "fst", "fsa"], mime: "text/x-fasta", os_name: "FASTA sequence", short: "FASTA" },
    Format { id: "embl", label: "EMBL (.embl, .imgt)", extensions: &["embl", "imgt"], mime: "chemical/x-embl-dl-nucleotide", os_name: "EMBL sequence", short: "EMBL" },
    Format { id: "pir", label: "PIR (.pir)", extensions: &["pir"], mime: "chemical/x-pir", os_name: "PIR sequence", short: "PIR" },
    Format { id: "fastq", label: "FASTQ (.fastq, .fq)", extensions: &["fastq", "fq"], mime: "text/x-fastq", os_name: "FASTQ sequence", short: "FASTQ" },
    Format { id: "trace", label: "Sequencing traces (.ab1, .scf)", extensions: &["ab1", "scf"], mime: "application/x-genecraft-trace", os_name: "Sequencing trace", short: "Sequencing trace" },
];

/// The desktop file id used on Linux.
pub const DESKTOP_ID: &str = "genecraft.desktop";
/// The program-id prefix used on Windows.
pub const WINDOWS_PROGID_PREFIX: &str = "GeneCraft.";

/// Look up a format by its stable id.
pub fn format(id: &str) -> Option<&'static Format> {
    FORMATS.iter().find(|f| f.id == id)
}

/// The formats selected in the settings: `None` (nothing saved yet) selects all of them; a saved
/// list keeps its order and ignores unknown ids.
pub fn selected_formats(saved: Option<&[String]>) -> Vec<&'static Format> {
    match saved {
        None => FORMATS.iter().collect(),
        Some(ids) => {
            let mut out: Vec<&'static Format> = Vec::new();
            for id in ids {
                if let Some(f) = format(id) {
                    if !out.iter().any(|x| x.id == f.id) {
                        out.push(f);
                    }
                }
            }
            out
        }
    }
}

/// The registration state reported by the operating system.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Status {
    /// Ids of the formats for which GeneCraft is currently the default handler.
    pub registered: Vec<String>,
    /// Technical detail: the files or registry keys that hold the registration.
    pub detail: String,
    /// A problem reading the registration state (permissions and the like).
    pub error: Option<String>,
}

impl Status {
    pub fn is_registered(&self, format_id: &str) -> bool {
        self.registered.iter().any(|x| x == format_id)
    }
}

// ---------------------------------------------------------------------
// Linux (freedesktop.org) locations and pure builders
// ---------------------------------------------------------------------

/// Per-user folders used on Linux (also injected in tests so nothing touches the real account).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Locations {
    pub data_home: PathBuf,
    pub config_home: PathBuf,
}

impl Locations {
    /// `$XDG_DATA_HOME` / `$XDG_CONFIG_HOME`, falling back to `~/.local/share` and `~/.config`.
    pub fn from_env() -> Locations {
        let home = std::env::var("HOME").unwrap_or_default();
        let data_env = std::env::var("XDG_DATA_HOME").ok().filter(|s| !s.trim().is_empty());
        let conf_env = std::env::var("XDG_CONFIG_HOME").ok().filter(|s| !s.trim().is_empty());
        let data_home = match data_env {
            Some(d) => PathBuf::from(d),
            None => PathBuf::from(&home).join(".local").join("share"),
        };
        let config_home = match conf_env {
            Some(d) => PathBuf::from(d),
            None => PathBuf::from(&home).join(".config"),
        };
        Locations { data_home, config_home }
    }
    /// Locations under a test folder.
    pub fn under(root: &Path) -> Locations {
        Locations { data_home: root.join("data"), config_home: root.join("config") }
    }
    pub fn mime_package(&self) -> PathBuf {
        self.data_home.join("mime").join("packages").join("genecraft.xml")
    }
    pub fn desktop_file(&self) -> PathBuf {
        self.data_home.join("applications").join(DESKTOP_ID)
    }
    pub fn icon_file(&self) -> PathBuf {
        self.data_home.join("icons").join("hicolor").join("256x256").join("apps").join("genecraft.png")
    }
    pub fn mimeapps(&self) -> PathBuf {
        self.config_home.join("mimeapps.list")
    }
}

/// Quote one argument for the `Exec=` key of a desktop entry (desktop entry specification:
/// arguments with spaces are double-quoted; `"`, `` ` ``, `$` and `\` are backslash-escaped
/// inside the quotes, and `%` is written `%%`).
pub fn desktop_exec_quote(arg: &str) -> String {
    let mut out = String::from("\"");
    for c in arg.chars() {
        match c {
            '"' | '`' | '$' | '\\' => {
                out.push('\\');
                out.push(c);
            }
            '%' => out.push_str("%%"),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// The `genecraft.desktop` entry opening the given formats with `exe`.
pub fn desktop_entry(exe: &Path, formats: &[&Format]) -> String {
    let mimes: String = formats.iter().map(|f| format!("{};", f.mime)).collect();
    let exe = exe.to_string_lossy();
    format!(
        "[Desktop Entry]\nType=Application\nVersion=1.0\nName=GeneCraft\nGenericName=DNA Sequence Editor\nComment=View and edit DNA sequences, plasmids and cloning workflows\nExec={} %F\nIcon=genecraft\nTerminal=false\nCategories=Science;Education;Biology;\nMimeType={}\nStartupNotify=true\n",
        desktop_exec_quote(&exe),
        mimes
    )
}

/// The shared-mime-info package defining every GeneCraft format (so file managers recognise the
/// extensions even when a format is not currently assigned to GeneCraft).
pub fn mime_package_xml() -> String {
    let mut s = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<mime-info xmlns=\"http://www.freedesktop.org/standards/shared-mime-info\">\n");
    for f in FORMATS {
        s.push_str(&format!("  <mime-type type=\"{}\">\n    <comment>{}</comment>\n", f.mime, f.os_name));
        for ext in f.extensions {
            s.push_str(&format!("    <glob pattern=\"*.{}\"/>\n", ext));
        }
        s.push_str("  </mime-type>\n");
    }
    s.push_str("</mime-info>\n");
    s
}

fn trim_blank_tail(lines: &mut Vec<String>) {
    while lines.last().map(|l| l.trim().is_empty()).unwrap_or(false) {
        lines.pop();
    }
}

fn parse_ini(text: &str) -> (Vec<String>, Vec<(String, Vec<String>)>) {
    let mut pre: Vec<String> = Vec::new();
    let mut blocks: Vec<(String, Vec<String>)> = Vec::new();
    for line in text.lines() {
        let t = line.trim();
        if t.starts_with('[') && t.ends_with(']') && t.len() >= 2 {
            if let Some(b) = blocks.last_mut() {
                trim_blank_tail(&mut b.1);
            }
            blocks.push((t[1..t.len() - 1].trim().to_string(), Vec::new()));
        } else if let Some(b) = blocks.last_mut() {
            b.1.push(line.to_string());
        } else {
            pre.push(line.to_string());
        }
    }
    if let Some(b) = blocks.last_mut() {
        trim_blank_tail(&mut b.1);
    }
    trim_blank_tail(&mut pre);
    (pre, blocks)
}

fn render_ini(pre: &[String], blocks: &[(String, Vec<String>)]) -> String {
    let mut out = String::new();
    for l in pre {
        out.push_str(l);
        out.push('\n');
    }
    let mut first = pre.is_empty();
    for (name, lines) in blocks {
        if !first {
            out.push('\n');
        }
        first = false;
        out.push_str(&format!("[{}]\n", name));
        for l in lines {
            out.push_str(l);
            out.push('\n');
        }
    }
    out
}

fn assoc_values(line: &str) -> Option<(&str, Vec<String>)> {
    let (k, v) = line.split_once('=')?;
    let vals: Vec<String> = v.split(';').map(|s| s.trim()).filter(|s| !s.is_empty()).map(|s| s.to_string()).collect();
    Some((k.trim(), vals))
}

fn apply_mimeapps_block(lines: &mut Vec<String>, desktop_id: &str, set_defaults: &[&str], clear: &[&str], added: bool) {
    for &mime in set_defaults {
        let mut rest: Vec<String> = Vec::new();
        if let Some(pos) = lines.iter().position(|l| assoc_values(l).map(|(k, _)| k == mime).unwrap_or(false)) {
            if let Some((_, vals)) = assoc_values(&lines[pos]) {
                rest = vals.into_iter().filter(|v| v != desktop_id).collect();
            }
            lines.remove(pos);
        }
        let mut vals = vec![desktop_id.to_string()];
        if added {
            for v in rest {
                if !vals.contains(&v) {
                    vals.push(v);
                }
            }
        } else {
            // keep the previous handlers as fallbacks after GeneCraft
            for v in rest {
                if !vals.contains(&v) {
                    vals.push(v);
                }
            }
        }
        lines.push(format!("{}={};", mime, vals.join(";")));
    }
    for &mime in clear {
        let mut i = 0;
        while i < lines.len() {
            if let Some((k, vals)) = assoc_values(&lines[i]) {
                if k == mime && vals.iter().any(|v| v == desktop_id) {
                    let rest: Vec<String> = vals.into_iter().filter(|v| v != desktop_id).collect();
                    if rest.is_empty() {
                        lines.remove(i);
                        continue;
                    } else {
                        lines[i] = format!("{}={};", mime, rest.join(";"));
                    }
                }
            }
            i += 1;
        }
    }
}

/// Update `mimeapps.list`: `set_defaults` MIME types list GeneCraft first in
/// `[Default Applications]` (keeping previous handlers as fallbacks), and GeneCraft is removed
/// from `clear` MIME types in both `[Default Applications]` and `[Added Associations]`. Every
/// other line of the file is preserved.
pub fn mimeapps_update(current: &str, desktop_id: &str, set_defaults: &[&str], clear: &[&str]) -> String {
    let (pre, mut blocks) = parse_ini(current);
    for section in ["Default Applications", "Added Associations"] {
        if !blocks.iter().any(|(n, _)| n == section) {
            blocks.push((section.to_string(), Vec::new()));
        }
    }
    for (name, lines) in blocks.iter_mut() {
        if name == "Default Applications" {
            apply_mimeapps_block(lines, desktop_id, set_defaults, clear, false);
        } else if name == "Added Associations" {
            // Added Associations only ever gets GeneCraft removed (and added for the defaults)
            let added: Vec<&str> = set_defaults.to_vec();
            apply_mimeapps_block(lines, desktop_id, &added, clear, true);
        }
    }
    // drop sections that ended up empty and were not there before only if empty and not ours
    blocks.retain(|(name, lines)| !lines.is_empty() || name == "Default Applications" || name == "Added Associations");
    render_ini(&pre, &blocks)
}

/// True when `desktop_id` is the first (default) handler of `mime` in `mimeapps.list`.
pub fn mimeapps_has_default(text: &str, desktop_id: &str, mime: &str) -> bool {
    let (_, blocks) = parse_ini(text);
    blocks.iter().any(|(name, lines)| name == "Default Applications" && lines.iter().any(|l| assoc_values(l).map(|(k, v)| k == mime && v.first().map(|x| x == desktop_id).unwrap_or(false)).unwrap_or(false)))
}

fn all_mimes() -> Vec<&'static str> {
    FORMATS.iter().map(|f| f.mime).collect()
}

fn run_tool(program: &str, args: &[&str]) -> Result<String, String> {
    match std::process::Command::new(program).args(args).output() {
        Ok(o) if o.status.success() => Ok(String::from_utf8_lossy(&o.stdout).to_string()),
        Ok(o) => Err(format!("{} {} failed: {}", program, args.join(" "), String::from_utf8_lossy(&o.stderr).trim())),
        Err(e) => Err(format!("{}: {}", program, e)),
    }
}

// ---------------------------------------------------------------------
// Linux implementation
// ---------------------------------------------------------------------

#[cfg(target_os = "linux")]
fn linux_status(loc: &Locations) -> Status {
    let mut st = Status::default();
    let desktop = loc.desktop_file();
    let mimeapps = loc.mimeapps();
    let text = match std::fs::read_to_string(&mimeapps) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => {
            st.error = Some(format!("{}: {}", mimeapps.display(), e));
            return st;
        }
    };
    let desktop_present = desktop.is_file();
    if desktop_present {
        for f in FORMATS {
            if mimeapps_has_default(&text, DESKTOP_ID, f.mime) {
                st.registered.push(f.id.to_string());
            }
        }
    }
    st.detail = if desktop_present || !st.registered.is_empty() {
        format!("{} · {}", desktop.display(), mimeapps.display())
    } else {
        format!("{}", mimeapps.display())
    };
    st
}

/// Read `mimeapps.list`: `Ok(None)` only when it does not exist yet. Every other read error
/// (permissions, invalid UTF-8, …) is returned so callers never treat an unreadable file as an
/// empty configuration.
#[cfg(target_os = "linux")]
fn read_mimeapps(loc: &Locations) -> Result<Option<String>, String> {
    let path = loc.mimeapps();
    match std::fs::read_to_string(&path) {
        Ok(text) => Ok(Some(text)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("{}: {}", path.display(), e)),
    }
}

#[cfg(target_os = "linux")]
fn linux_register(loc: &Locations, exe: &Path, formats: &[&Format]) -> Result<String, String> {
    if formats.is_empty() {
        return Err("no file format selected".to_string());
    }
    // Read the existing associations before writing anything: only a missing file means "no
    // configuration yet"; an unreadable file is reported and left untouched together with the
    // user's other associations.
    let current = read_mimeapps(loc)?.unwrap_or_default();
    let write = |path: &Path, data: &[u8]| -> Result<(), String> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| format!("{}: {}", dir.display(), e))?;
        }
        std::fs::write(path, data).map_err(|e| format!("{}: {}", path.display(), e))
    };
    write(&loc.mime_package(), mime_package_xml().as_bytes())?;
    write(&loc.desktop_file(), desktop_entry(exe, formats).as_bytes())?;
    // the application icon, when the build carries one
    const ICON: &[u8] = include_bytes!("../assets/genecraft-256.png");
    let _ = write(&loc.icon_file(), ICON);
    // mimeapps.list: GeneCraft becomes the default for the selected formats and is removed from
    // the others (so deselecting a format in Preferences takes effect on the next registration)
    let set: Vec<&str> = formats.iter().map(|f| f.mime).collect();
    let clear: Vec<&str> = all_mimes().into_iter().filter(|m| !set.contains(m)).collect();
    let updated = mimeapps_update(&current, DESKTOP_ID, &set, &clear);
    write(&loc.mimeapps(), updated.as_bytes())?;
    // refresh the MIME and desktop caches (best effort: both tools are optional)
    let mime_dir = loc.data_home.join("mime");
    let _ = run_tool("update-mime-database", &[&mime_dir.to_string_lossy()]);
    let apps_dir = loc.data_home.join("applications");
    let _ = run_tool("update-desktop-database", &[&apps_dir.to_string_lossy()]);
    Ok(format!("{} · {}", loc.desktop_file().display(), loc.mimeapps().display()))
}

#[cfg(target_os = "linux")]
fn linux_unregister(loc: &Locations) -> Result<String, String> {
    // Read the associations first: an unreadable file is reported before anything is removed.
    let current = read_mimeapps(loc)?;
    let mut removed_any = false;
    for p in [loc.desktop_file(), loc.mime_package(), loc.icon_file()] {
        match std::fs::remove_file(&p) {
            Ok(()) => removed_any = true,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(format!("{}: {}", p.display(), e)),
        }
    }
    let mimeapps = loc.mimeapps();
    if let Some(current) = current {
        let clear = all_mimes();
        let updated = mimeapps_update(&current, DESKTOP_ID, &[], &clear);
        if updated != current {
            removed_any = true;
            std::fs::write(&mimeapps, updated.as_bytes()).map_err(|e| format!("{}: {}", mimeapps.display(), e))?;
        }
    }
    let mime_dir = loc.data_home.join("mime");
    let _ = run_tool("update-mime-database", &[&mime_dir.to_string_lossy()]);
    let apps_dir = loc.data_home.join("applications");
    let _ = run_tool("update-desktop-database", &[&apps_dir.to_string_lossy()]);
    Ok(if removed_any { "removed".to_string() } else { "nothing was registered".to_string() })
}

// ---------------------------------------------------------------------
// macOS implementation (best effort, by editing the bundle's Info.plist)
// ---------------------------------------------------------------------

#[cfg(target_os = "macos")]
fn mac_bundle(exe: &Path) -> Option<PathBuf> {
    let mut p = exe.parent();
    while let Some(cur) = p {
        if cur.extension().map(|e| e == "app").unwrap_or(false) {
            return Some(cur.to_path_buf());
        }
        p = cur.parent();
    }
    None
}

#[cfg(target_os = "macos")]
fn mac_plist_query(bundle: &Path) -> Result<String, String> {
    let plist = bundle.join("Contents").join("Info.plist");
    run_tool("/usr/libexec/PlistBuddy", &["-c", "Print :CFBundleDocumentTypes", &plist.to_string_lossy()])
}

#[cfg(target_os = "macos")]
fn mac_status() -> Status {
    let mut st = Status::default();
    let Ok(exe) = std::env::current_exe() else { return st };
    let Some(bundle) = mac_bundle(&exe) else { return st };
    match mac_plist_query(&bundle) {
        Ok(out) => {
            for f in FORMATS {
                if out.contains(f.os_name) {
                    st.registered.push(f.id.to_string());
                }
            }
            st.detail = bundle.join("Contents").join("Info.plist").display().to_string();
        }
        Err(_) => {
            st.detail = bundle.join("Contents").join("Info.plist").display().to_string();
        }
    }
    st
}

#[cfg(target_os = "macos")]
fn mac_register(formats: &[&Format]) -> Result<String, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let bundle = mac_bundle(&exe).ok_or_else(|| "GeneCraft is not running from a .app bundle; move GeneCraft.app to Applications and try again".to_string())?;
    let plist = bundle.join("Contents").join("Info.plist");
    let pl = plist.to_string_lossy().to_string();
    let pb = |args: &[&str]| -> Result<String, String> { run_tool("/usr/libexec/PlistBuddy", args) };
    let _ = pb(&["-c", "Delete :CFBundleDocumentTypes", &pl]);
    pb(&["-c", "Add :CFBundleDocumentTypes array", &pl])?;
    for (i, f) in formats.iter().enumerate() {
        pb(&["-c", &format!("Add :CFBundleDocumentTypes:{} dict", i), &pl])?;
        pb(&["-c", &format!("Add :CFBundleDocumentTypes:{}:CFBundleTypeName string {}", i, f.os_name), &pl])?;
        pb(&["-c", &format!("Add :CFBundleDocumentTypes:{}:CFBundleTypeRole string Editor", i), &pl])?;
        pb(&["-c", &format!("Add :CFBundleDocumentTypes:{}:LSHandlerRank string Default", i), &pl])?;
        pb(&["-c", &format!("Add :CFBundleDocumentTypes:{}:CFBundleTypeExtensions array", i), &pl])?;
        for (j, ext) in f.extensions.iter().enumerate() {
            pb(&["-c", &format!("Add :CFBundleDocumentTypes:{}:CFBundleTypeExtensions:{} string {}", i, j, ext), &pl])?;
        }
    }
    let _ = run_tool("/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister", &["-f", &bundle.to_string_lossy()]);
    Ok(plist.display().to_string())
}

#[cfg(target_os = "macos")]
fn mac_unregister() -> Result<String, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let bundle = mac_bundle(&exe).ok_or_else(|| "GeneCraft is not running from a .app bundle".to_string())?;
    let plist = bundle.join("Contents").join("Info.plist");
    let pl = plist.to_string_lossy().to_string();
    let _ = run_tool("/usr/libexec/PlistBuddy", &["-c", "Delete :CFBundleDocumentTypes", &pl]);
    let _ = run_tool("/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister", &["-f", &bundle.to_string_lossy()]);
    Ok(plist.display().to_string())
}

// ---------------------------------------------------------------------
// Windows implementation (per-user registry keys)
// ---------------------------------------------------------------------

#[cfg(target_os = "windows")]
fn win_reg(args: &[&str]) -> Result<String, String> {
    run_tool("reg", args)
}

#[cfg(target_os = "windows")]
fn win_status() -> Status {
    let mut st = Status::default();
    let caps = "HKCU\\Software\\GeneCraft\\Capabilities\\FileAssociations";
    let out = match win_reg(&["query", caps]) {
        Ok(o) => o,
        Err(_) => {
            st.detail = caps.to_string();
            return st;
        }
    };
    let has_app = win_reg(&["query", "HKCU\\Software\\RegisteredApplications", "/v", "GeneCraft"]).is_ok();
    if has_app {
        for f in FORMATS {
            if f.extensions.iter().all(|ext| out.lines().any(|l| l.contains(&format!(".{}", ext)) && l.contains(&format!("{}{}", WINDOWS_PROGID_PREFIX, f.id)))) {
                st.registered.push(f.id.to_string());
            }
        }
    }
    st.detail = caps.to_string();
    st
}

#[cfg(target_os = "windows")]
fn win_register(exe: &Path, formats: &[&Format]) -> Result<String, String> {
    if formats.is_empty() {
        return Err("no file format selected".to_string());
    }
    let exe_s = exe.to_string_lossy().to_string();
    let command = format!("\"{}\" \"%1\"", exe_s);
    let icon = format!("\"{}\",0", exe_s);
    let selected_ids: Vec<&str> = formats.iter().map(|f| f.id).collect();
    // remove the program ids of formats that are no longer selected
    for f in FORMATS {
        if !selected_ids.contains(&f.id) {
            let _ = win_reg(&["delete", &format!("HKCU\\Software\\Classes\\{}{}", WINDOWS_PROGID_PREFIX, f.id), "/f"]);
        }
    }
    for f in formats {
        let key = format!("HKCU\\Software\\Classes\\{}{}", WINDOWS_PROGID_PREFIX, f.id);
        win_reg(&["add", &key, "/ve", "/t", "REG_SZ", "/d", f.os_name, "/f"])?;
        win_reg(&["add", &format!("{}\\DefaultIcon", key), "/ve", "/t", "REG_SZ", "/d", &icon, "/f"])?;
        win_reg(&["add", &format!("{}\\shell\\open\\command", key), "/ve", "/t", "REG_SZ", "/d", &command, "/f"])?;
    }
    let caps = "HKCU\\Software\\GeneCraft\\Capabilities";
    win_reg(&["add", caps, "/v", "ApplicationName", "/t", "REG_SZ", "/d", "GeneCraft", "/f"])?;
    win_reg(&["add", caps, "/v", "ApplicationDescription", "/t", "REG_SZ", "/d", "DNA sequence editor and cloning workbench", "/f"])?;
    let _ = win_reg(&["delete", &format!("{}\\FileAssociations", caps), "/f"]);
    for f in formats {
        for ext in f.extensions {
            win_reg(&["add", &format!("{}\\FileAssociations", caps), "/v", &format!(".{}", ext), "/t", "REG_SZ", "/d", &format!("{}{}", WINDOWS_PROGID_PREFIX, f.id), "/f"])?;
        }
    }
    win_reg(&["add", "HKCU\\Software\\RegisteredApplications", "/v", "GeneCraft", "/t", "REG_SZ", "/d", "Software\\GeneCraft\\Capabilities", "/f"])?;
    Ok(caps.to_string())
}

#[cfg(target_os = "windows")]
fn win_unregister() -> Result<String, String> {
    let _ = win_reg(&["delete", "HKCU\\Software\\GeneCraft", "/f"]);
    for f in FORMATS {
        let _ = win_reg(&["delete", &format!("HKCU\\Software\\Classes\\{}{}", WINDOWS_PROGID_PREFIX, f.id), "/f"]);
    }
    let _ = win_reg(&["delete", "HKCU\\Software\\RegisteredApplications", "/v", "GeneCraft", "/f"]);
    Ok("removed".to_string())
}

// ---------------------------------------------------------------------
// Public entry points
// ---------------------------------------------------------------------

/// True when this build knows how to register file associations on this operating system.
pub fn supported() -> bool {
    cfg!(any(target_os = "linux", target_os = "macos", target_os = "windows"))
}

/// The current registration state. `locations` overrides the Linux folders (tests); on the other
/// systems, and when it is `None`, the real per-user locations are used.
pub fn status_for(locations: Option<&Locations>) -> Status {
    #[cfg(target_os = "linux")]
    {
        match locations {
            Some(l) => linux_status(l),
            None => linux_status(&Locations::from_env()),
        }
    }
    #[cfg(target_os = "macos")]
    {
        let _ = locations;
        mac_status()
    }
    #[cfg(target_os = "windows")]
    {
        let _ = locations;
        win_status()
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
    {
        let _ = locations;
        Status::default()
    }
}

/// Register GeneCraft as the default handler for `formats`.
pub fn register_for(locations: Option<&Locations>, exe: &Path, formats: &[&Format]) -> Result<String, String> {
    #[cfg(target_os = "linux")]
    {
        match locations {
            Some(l) => linux_register(l, exe, formats),
            None => linux_register(&Locations::from_env(), exe, formats),
        }
    }
    #[cfg(target_os = "macos")]
    {
        let _ = (locations, exe);
        mac_register(formats)
    }
    #[cfg(target_os = "windows")]
    {
        let _ = locations;
        win_register(exe, formats)
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
    {
        let _ = (locations, exe, formats);
        Err("File associations are not supported on this operating system.".to_string())
    }
}

/// Remove GeneCraft's file associations.
pub fn unregister_for(locations: Option<&Locations>) -> Result<String, String> {
    #[cfg(target_os = "linux")]
    {
        match locations {
            Some(l) => linux_unregister(l),
            None => linux_unregister(&Locations::from_env()),
        }
    }
    #[cfg(target_os = "macos")]
    {
        let _ = locations;
        mac_unregister()
    }
    #[cfg(target_os = "windows")]
    {
        let _ = locations;
        win_unregister()
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
    {
        let _ = locations;
        Err("File associations are not supported on this operating system.".to_string())
    }
}

/// The path of the running GeneCraft executable (the program written into the registrations).
pub fn current_exe() -> PathBuf {
    std::env::current_exe().unwrap_or_else(|_| PathBuf::from("genecraft"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_cover_the_extensions_gene_craft_opens() {
        assert_eq!(FORMATS.len(), 7);
        let mut ids: Vec<&str> = FORMATS.iter().map(|f| f.id).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), FORMATS.len(), "format ids are unique");
        for ext in ["dna", "gb", "gbk", "gbff", "genbank", "fa", "fasta", "fna", "faa", "ffn", "fas", "fst", "fsa", "embl", "imgt", "pir", "fastq", "fq", "ab1", "scf"] {
            assert!(FORMATS.iter().any(|f| f.extensions.contains(&ext)), "extension .{} is covered", ext);
        }
        assert!(!FORMATS.iter().any(|f| f.extensions.contains(&"txt")), ".txt is not claimed");
        let mut mimes: Vec<&str> = FORMATS.iter().map(|f| f.mime).collect();
        mimes.sort();
        mimes.dedup();
        assert_eq!(mimes.len(), FORMATS.len(), "each format has its own MIME type");
        // no extension is claimed by two formats
        for (i, a) in FORMATS.iter().enumerate() {
            for b in &FORMATS[i + 1..] {
                for e in a.extensions {
                    assert!(!b.extensions.contains(e), ".{} in both {} and {}", e, a.id, b.id);
                }
            }
        }
        // default selection is every format; a saved list keeps its order and drops unknown ids
        assert_eq!(selected_formats(None).len(), FORMATS.len());
        let saved = vec!["fasta".to_string(), "nope".to_string(), "dna".to_string(), "fasta".to_string()];
        let sel = selected_formats(Some(&saved));
        assert_eq!(sel.iter().map(|f| f.id).collect::<Vec<_>>(), vec!["fasta", "dna"]);
        assert_eq!(format("genbank").unwrap().mime, "chemical/x-genbank");
        assert!(format("nope").is_none());
    }

    #[test]
    fn desktop_entry_and_mime_package_are_well_formed() {
        let exe = Path::new("/opt/my tools/GeneCraft/genecraft");
        let all: Vec<&Format> = FORMATS.iter().collect();
        let entry = desktop_entry(exe, &[format("dna").unwrap(), format("fasta").unwrap()]);
        assert!(entry.starts_with("[Desktop Entry]\n"));
        assert!(entry.contains("Exec=\"/opt/my tools/GeneCraft/genecraft\" %F\n"), "{}", entry);
        assert!(entry.contains("MimeType=application/x-genecraft-dna;text/x-fasta;\n"), "{}", entry);
        assert!(entry.contains("Icon=genecraft\n"));
        assert!(entry.contains("Terminal=false\n"));
        // quoting of special characters in the Exec line
        assert_eq!(desktop_exec_quote("a b"), "\"a b\"");
        assert_eq!(desktop_exec_quote("a\"b$c`d\\e"), "\"a\\\"b\\$c\\`d\\\\e\"");
        assert_eq!(desktop_exec_quote("100%"), "\"100%%\"");
        let full = desktop_entry(exe, &all);
        for f in FORMATS {
            assert!(full.contains(&format!("{};", f.mime)), "desktop entry lists {}", f.mime);
        }
        let xml = mime_package_xml();
        assert!(xml.starts_with("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<mime-info"));
        assert!(xml.contains("<mime-type type=\"application/x-genecraft-dna\">"));
        assert!(xml.contains("<glob pattern=\"*.dna\"/>"));
        assert!(xml.contains("<glob pattern=\"*.fasta\"/>"));
        assert!(xml.contains("<glob pattern=\"*.ab1\"/>"));
        // every extension has a glob and every format a comment
        for f in FORMATS {
            assert!(xml.contains(&format!("<comment>{}</comment>", f.os_name)));
            for ext in f.extensions {
                assert!(xml.contains(&format!("<glob pattern=\"*.{}\"/>", ext)), "glob .{}", ext);
            }
        }
        assert_eq!(xml.matches("<mime-type ").count(), FORMATS.len());
    }

    #[test]
    fn mimeapps_update_sets_clears_and_preserves_other_entries() {
        let current = "# my comments\ntext/html=google-chrome.desktop\n\n[Default Applications]\ntext/html=google-chrome.desktop\ntext/x-fasta=other.desktop;\nx-scheme-handler/http=google-chrome.desktop\n\n[Added Associations]\ntext/x-fasta=other.desktop;viewer.desktop;\n";
        let set = ["application/x-genecraft-dna", "text/x-fasta"];
        let clear = ["chemical/x-genbank"];
        let updated = mimeapps_update(current, DESKTOP_ID, &set, &clear);
        // untouched entries and comments stay
        assert!(updated.contains("# my comments\ntext/html=google-chrome.desktop\n"));
        assert!(updated.contains("text/html=google-chrome.desktop\n"));
        assert!(updated.contains("x-scheme-handler/http=google-chrome.desktop\n"));
        assert!(updated.contains("viewer.desktop"));
        // GeneCraft is first for the selected types and the previous handler stays as fallback
        assert!(updated.contains("application/x-genecraft-dna=genecraft.desktop;\n"), "{}", updated);
        assert!(updated.contains("text/x-fasta=genecraft.desktop;other.desktop;\n"), "{}", updated);
        assert!(mimeapps_has_default(&updated, DESKTOP_ID, "application/x-genecraft-dna"));
        assert!(mimeapps_has_default(&updated, DESKTOP_ID, "text/x-fasta"));
        assert!(!mimeapps_has_default(&updated, DESKTOP_ID, "chemical/x-genbank"));
        // [Added Associations] lists GeneCraft too, without dropping the other apps
        let (_, blocks) = parse_ini(&updated);
        let added = &blocks.iter().find(|(n, _)| n == "Added Associations").unwrap().1;
        assert!(added.iter().any(|l| l == "text/x-fasta=genecraft.desktop;other.desktop;viewer.desktop;"), "{:?}", added);
        assert!(added.iter().any(|l| l == "application/x-genecraft-dna=genecraft.desktop;"));
        // idempotent
        assert_eq!(mimeapps_update(&updated, DESKTOP_ID, &set, &clear), updated);
        // clearing removes only GeneCraft and drops the line when nothing is left
        let cleared = mimeapps_update(&updated, DESKTOP_ID, &[], &["text/x-fasta", "application/x-genecraft-dna"]);
        assert!(!cleared.contains("genecraft.desktop"), "{}", cleared);
        assert!(cleared.contains("text/x-fasta=other.desktop;\n"), "{}", cleared);
        assert!(!cleared.contains("application/x-genecraft-dna="), "{}", cleared);
        // a fresh file gets both sections
        let fresh = mimeapps_update("", DESKTOP_ID, &["text/x-fasta"], &[]);
        assert!(fresh.contains("[Default Applications]\ntext/x-fasta=genecraft.desktop;\n"));
        assert!(fresh.contains("[Added Associations]\ntext/x-fasta=genecraft.desktop;\n"));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn linux_registration_writes_updates_and_removes_only_gene_craft_entries() {
        let root = std::env::temp_dir().join(format!("genecraft_file_assoc_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let loc = Locations::under(&root);
        std::fs::create_dir_all(loc.mimeapps().parent().unwrap()).unwrap();
        std::fs::write(loc.mimeapps(), "[Default Applications]\ntext/html=google-chrome.desktop\n").unwrap();
        let exe = Path::new("/opt/GeneCraft/genecraft");

        // nothing registered yet
        let st = status_for(Some(&loc));
        assert!(st.registered.is_empty());

        // register two formats
        let sel = [format("dna").unwrap(), format("fasta").unwrap()];
        let detail = register_for(Some(&loc), exe, &sel).unwrap();
        assert!(detail.contains("genecraft.desktop"), "{}", detail);
        assert!(loc.desktop_file().is_file());
        assert!(loc.mime_package().is_file());
        assert!(loc.icon_file().is_file(), "the icon is installed next to the desktop entry");
        let desktop = std::fs::read_to_string(loc.desktop_file()).unwrap();
        assert!(desktop.contains("Exec=\"/opt/GeneCraft/genecraft\" %F"));
        assert!(desktop.contains("MimeType=application/x-genecraft-dna;text/x-fasta;\n"));
        assert!(!desktop.contains("chemical/x-genbank"), "unselected formats are not in the desktop entry");
        let xml = std::fs::read_to_string(loc.mime_package()).unwrap();
        assert!(xml.contains("<glob pattern=\"*.ab1\"/>"), "all formats are still recognised on the system");
        let apps = std::fs::read_to_string(loc.mimeapps()).unwrap();
        assert!(apps.contains("text/html=google-chrome.desktop"), "other defaults are preserved");
        assert!(apps.contains("application/x-genecraft-dna=genecraft.desktop;"));
        assert!(apps.contains("text/x-fasta=genecraft.desktop;"));

        // status reports exactly the registered formats
        let st = status_for(Some(&loc));
        assert_eq!(st.registered, vec!["dna".to_string(), "fasta".to_string()], "{:?}", st);
        assert!(st.error.is_none());
        assert!(st.is_registered("dna") && !st.is_registered("genbank"));
        assert!(st.detail.contains("mimeapps.list"));

        // registering another selection moves the default and drops the deselected ones
        let sel = [format("genbank").unwrap()];
        register_for(Some(&loc), exe, &sel).unwrap();
        let apps = std::fs::read_to_string(loc.mimeapps()).unwrap();
        assert!(apps.contains("chemical/x-genbank=genecraft.desktop;"));
        assert!(!apps.contains("text/x-fasta=genecraft.desktop"), "{}", apps);
        assert!(!apps.contains("application/x-genecraft-dna=genecraft.desktop"), "{}", apps);
        let st = status_for(Some(&loc));
        assert_eq!(st.registered, vec!["genbank".to_string()]);

        // unregister removes our files and entries and keeps the rest of mimeapps.list
        unregister_for(Some(&loc)).unwrap();
        assert!(!loc.desktop_file().exists());
        assert!(!loc.mime_package().exists());
        assert!(!loc.icon_file().exists());
        let apps = std::fs::read_to_string(loc.mimeapps()).unwrap();
        assert!(!apps.contains("genecraft.desktop"), "{}", apps);
        assert!(apps.contains("text/html=google-chrome.desktop"));
        let st = status_for(Some(&loc));
        assert!(st.registered.is_empty());
        // unregistering again is harmless
        unregister_for(Some(&loc)).unwrap();

        // an empty selection is refused
        let err = register_for(Some(&loc), exe, &[]).unwrap_err();
        assert!(err.contains("no file format"), "{}", err);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn linux_registration_reads_mimeapps_first_and_preserves_it_on_read_errors() {
        let root = std::env::temp_dir().join(format!("genecraft_file_assoc_read_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let exe = Path::new("/opt/GeneCraft/genecraft");
        let sel = [format("dna").unwrap()];
        // a missing mimeapps.list is the only case that starts from an empty configuration
        let fresh = Locations::under(&root.join("fresh"));
        register_for(Some(&fresh), exe, &sel).unwrap();
        let apps = std::fs::read_to_string(fresh.mimeapps()).unwrap();
        assert!(apps.contains("application/x-genecraft-dna=genecraft.desktop;"), "{}", apps);
        // an unreadable mimeapps.list (invalid UTF-8 byte in a comment) is reported and left
        // untouched, together with the other associations and the registration files
        let loc = Locations::under(&root.join("unreadable"));
        std::fs::create_dir_all(loc.mimeapps().parent().unwrap()).unwrap();
        let original: Vec<u8> = b"# keep \xff\xfe this comment\ntext/plain=editor.desktop;\n".to_vec();
        std::fs::write(loc.mimeapps(), &original).unwrap();
        let err = register_for(Some(&loc), exe, &sel).unwrap_err();
        assert!(err.contains("mimeapps.list"), "{}", err);
        assert_eq!(std::fs::read(loc.mimeapps()).unwrap(), original, "the existing associations are preserved byte for byte");
        assert!(!loc.desktop_file().exists(), "nothing is written before the existing configuration is read");
        assert!(!loc.mime_package().exists());
        assert!(!loc.icon_file().exists());
        // status reports the read error instead of pretending nothing is registered
        let st = status_for(Some(&loc));
        assert!(st.error.is_some(), "{:?}", st);
        assert!(st.registered.is_empty());
        // unregistering refuses as well and keeps everything as it was
        let err = unregister_for(Some(&loc)).unwrap_err();
        assert!(err.contains("mimeapps.list"), "{}", err);
        assert_eq!(std::fs::read(loc.mimeapps()).unwrap(), original);
        // once the file is readable again the editor association survives the round trip
        std::fs::write(loc.mimeapps(), "[Default Applications]\ntext/plain=editor.desktop;\n").unwrap();
        register_for(Some(&loc), exe, &sel).unwrap();
        let apps = std::fs::read_to_string(loc.mimeapps()).unwrap();
        assert!(apps.contains("text/plain=editor.desktop;"), "unrelated associations kept: {}", apps);
        assert!(apps.contains("application/x-genecraft-dna=genecraft.desktop;"));
        unregister_for(Some(&loc)).unwrap();
        let apps = std::fs::read_to_string(loc.mimeapps()).unwrap();
        assert!(apps.contains("text/plain=editor.desktop;"), "unrelated associations kept after unregister: {}", apps);
        assert!(!apps.contains("genecraft.desktop"));
        let _ = std::fs::remove_dir_all(&root);
    }
}
