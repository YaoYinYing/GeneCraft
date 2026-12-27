//! Per-user settings and cache locations.
//!
//! Preferences are kept in the platform's user configuration folder:
//!
//! | Platform | Configuration folder                               | Cache folder                          |
//! |----------|----------------------------------------------------|---------------------------------------|
//! | Linux    | `$XDG_CONFIG_HOME/genecraft` (default `~/.config/genecraft`) | `$XDG_CACHE_HOME/genecraft` (default `~/.cache/genecraft`) |
//! | macOS    | `~/Library/Application Support/GeneCraft`          | `~/Library/Caches/GeneCraft`          |
//! | Windows  | `%APPDATA%\GeneCraft`                              | `%LOCALAPPDATA%\GeneCraft\cache`      |
//!
//! `GENECRAFT_CONFIG_DIR` and `GENECRAFT_CACHE_DIR` override the two folders. The settings file
//! is a small `key=value` text file called `settings.conf`.

use std::path::{Path, PathBuf};

/// Which operating system the folders are for (so every platform's layout can be tested).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Os {
    Linux,
    Macos,
    Windows,
}

impl Os {
    pub fn current() -> Os {
        if cfg!(target_os = "macos") {
            Os::Macos
        } else if cfg!(target_os = "windows") {
            Os::Windows
        } else {
            Os::Linux
        }
    }
}

fn non_empty(s: Option<&str>) -> Option<&str> {
    s.filter(|v| !v.trim().is_empty())
}

/// Configuration folder for `os` given the relevant environment values (pure; see [`config_dir`]).
pub fn config_dir_for(os: Os, xdg_config: Option<&str>, home: Option<&str>, appdata: Option<&str>) -> Option<PathBuf> {
    match os {
        Os::Linux => match non_empty(xdg_config) {
            Some(x) => Some(PathBuf::from(x).join("genecraft")),
            None => non_empty(home).map(|h| PathBuf::from(h).join(".config").join("genecraft")),
        },
        Os::Macos => non_empty(home).map(|h| PathBuf::from(h).join("Library").join("Application Support").join("GeneCraft")),
        Os::Windows => non_empty(appdata).map(|a| PathBuf::from(a).join("GeneCraft")),
    }
}

/// Cache folder for `os` given the relevant environment values (pure; see [`cache_dir`]).
pub fn cache_dir_for(os: Os, xdg_cache: Option<&str>, home: Option<&str>, local_appdata: Option<&str>) -> Option<PathBuf> {
    match os {
        Os::Linux => match non_empty(xdg_cache) {
            Some(x) => Some(PathBuf::from(x).join("genecraft")),
            None => non_empty(home).map(|h| PathBuf::from(h).join(".cache").join("genecraft")),
        },
        Os::Macos => non_empty(home).map(|h| PathBuf::from(h).join("Library").join("Caches").join("GeneCraft")),
        Os::Windows => non_empty(local_appdata).map(|a| PathBuf::from(a).join("GeneCraft").join("cache")),
    }
}

fn env_var(key: &str) -> Option<String> {
    std::env::var(key).ok().filter(|v| !v.trim().is_empty())
}

/// Folder holding the user's GeneCraft settings (created on first save).
pub fn config_dir() -> PathBuf {
    if let Some(o) = env_var("GENECRAFT_CONFIG_DIR") {
        return PathBuf::from(o);
    }
    let home = env_var("HOME").or_else(|| env_var("USERPROFILE"));
    let xdg = env_var("XDG_CONFIG_HOME");
    let appdata = env_var("APPDATA");
    config_dir_for(Os::current(), xdg.as_deref(), home.as_deref(), appdata.as_deref()).unwrap_or_else(|| PathBuf::from(".").join(".genecraft"))
}

/// Folder for cache data (downloaded updates, temporary exports, …).
pub fn cache_dir() -> PathBuf {
    if let Some(o) = env_var("GENECRAFT_CACHE_DIR") {
        return PathBuf::from(o);
    }
    let home = env_var("HOME").or_else(|| env_var("USERPROFILE"));
    let xdg = env_var("XDG_CACHE_HOME");
    let local = env_var("LOCALAPPDATA");
    cache_dir_for(Os::current(), xdg.as_deref(), home.as_deref(), local.as_deref()).unwrap_or_else(|| std::env::temp_dir().join("genecraft-cache"))
}

/// Full path of the settings file (`settings.conf` inside [`config_dir`]).
pub fn settings_path() -> PathBuf {
    config_dir().join("settings.conf")
}

/// User preferences that outlive a session.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Settings {
    /// Colour scheme: `system`, `light` or `dark`.
    pub theme: String,
    /// Interface language: `en`, `ja` or `zh`.
    pub lang: String,
    /// Offer the quick tour when GeneCraft starts without a file (turned off after it was shown once).
    pub tour_on_start: bool,
    pub show_sidebar: bool,
    pub show_desc_panel: bool,
    /// Folder of the last opened, saved or exported file (where file dialogs start next time).
    pub last_dir: Option<String>,
    /// Map image export: draw the watermark (logo + text) by default.
    pub map_watermark: bool,
    /// Map image export: watermark text shown after the logo (remembered from the export dialog).
    pub map_watermark_text: String,
    /// Registered `.xlsx` primer order template (path of the workbook with `{{placeholder}}` cells).
    pub primer_order_template: Option<String>,
    /// Mutagenesis primer design: codon-usage species code (`minimal` or e.g. `ecoli`, `human`).
    pub mutagenesis_species: String,
    /// Mutagenesis primer design: recently used species codes, most recent first (at most five).
    pub mutagenesis_recent_species: Vec<String>,
    /// Mutagenesis primer design: skip the wild-type residue check.
    pub mutagenesis_ignore_wt: bool,
    /// Recently opened experiment project folders, most recent first (at most eight).
    pub recent_projects: Vec<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            theme: "system".to_string(),
            lang: "en".to_string(),
            tour_on_start: true,
            show_sidebar: true,
            show_desc_panel: true,
            last_dir: None,
            map_watermark: true,
            map_watermark_text: crate::ui::map_export::DEFAULT_WATERMARK_TEXT.to_string(),
            primer_order_template: None,
            mutagenesis_species: "ecoli".to_string(),
            mutagenesis_recent_species: Vec::new(),
            mutagenesis_ignore_wt: false,
            recent_projects: Vec::new(),
        }
    }
}

fn parse_bool(v: &str) -> Option<bool> {
    match v.trim().to_ascii_lowercase().as_str() {
        "true" | "yes" | "on" | "1" => Some(true),
        "false" | "no" | "off" | "0" => Some(false),
        _ => None,
    }
}

impl Settings {
    /// Read settings from the text of a settings file. Unknown keys and invalid values are
    /// ignored, so a damaged file still yields usable settings.
    pub fn parse(text: &str) -> Settings {
        let mut s = Settings::default();
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let Some((k, v)) = line.split_once('=') else { continue };
            let k = k.trim().to_ascii_lowercase();
            let v = v.trim();
            match k.as_str() {
                "theme" => {
                    let low = v.to_ascii_lowercase();
                    if matches!(low.as_str(), "system" | "light" | "dark") {
                        s.theme = low;
                    }
                }
                "lang" => {
                    if let Some(l) = crate::i18n::Lang::from_code(v) {
                        s.lang = l.code().to_string();
                    }
                }
                "tour_on_start" => {
                    if let Some(b) = parse_bool(v) {
                        s.tour_on_start = b;
                    }
                }
                "show_sidebar" => {
                    if let Some(b) = parse_bool(v) {
                        s.show_sidebar = b;
                    }
                }
                "show_desc_panel" => {
                    if let Some(b) = parse_bool(v) {
                        s.show_desc_panel = b;
                    }
                }
                "last_dir" => {
                    s.last_dir = if v.is_empty() { None } else { Some(v.to_string()) };
                }
                "map_watermark" => {
                    if let Some(b) = parse_bool(v) {
                        s.map_watermark = b;
                    }
                }
                "map_watermark_text" => {
                    s.map_watermark_text = v.to_string();
                }
                "primer_order_template" => {
                    s.primer_order_template = if v.is_empty() { None } else { Some(v.to_string()) };
                }
                "mutagenesis_species" => {
                    let low = v.to_ascii_lowercase();
                    s.mutagenesis_species = if low == "minimal" || crate::primer_design::CodonSpecies::from_code(&low).is_some() { if low == "minimal" { "minimal".to_string() } else { crate::primer_design::CodonSpecies::from_code(&low).unwrap().code().to_string() } } else { "ecoli".to_string() };
                }
                "mutagenesis_recent_species" => {
                    let mut list: Vec<String> = Vec::new();
                    for tok in v.split(',') {
                        if let Some(sp) = crate::primer_design::CodonSpecies::from_code(tok) {
                            let code = sp.code().to_string();
                            if !list.contains(&code) {
                                list.push(code);
                            }
                        }
                    }
                    list.truncate(5);
                    s.mutagenesis_recent_species = list;
                }
                "mutagenesis_ignore_wt" => {
                    if let Some(b) = parse_bool(v) {
                        s.mutagenesis_ignore_wt = b;
                    }
                }
                "recent_projects" => {
                    let mut list: Vec<String> = Vec::new();
                    for tok in v.split('|') {
                        let tok = tok.trim();
                        if !tok.is_empty() && !list.iter().any(|x| x == tok) {
                            list.push(tok.to_string());
                        }
                    }
                    list.truncate(8);
                    s.recent_projects = list;
                }
                _ => {}
            }
        }
        s
    }

    /// Text written to the settings file.
    pub fn to_text(&self) -> String {
        format!(
            "# GeneCraft settings\n# theme: system | light | dark   lang: en | ja | zh\ntheme={}\nlang={}\ntour_on_start={}\nshow_sidebar={}\nshow_desc_panel={}\nlast_dir={}\nmap_watermark={}\nmap_watermark_text={}\nprimer_order_template={}\nmutagenesis_species={}\nmutagenesis_recent_species={}\nmutagenesis_ignore_wt={}\nrecent_projects={}\n",
            self.theme, self.lang, self.tour_on_start, self.show_sidebar, self.show_desc_panel, self.last_dir.as_deref().unwrap_or(""), self.map_watermark, self.map_watermark_text, self.primer_order_template.as_deref().unwrap_or(""), self.mutagenesis_species, self.mutagenesis_recent_species.join(","), self.mutagenesis_ignore_wt, self.recent_projects.join("|")
        )
    }

    /// Load settings from `path`; a missing or unreadable file gives the defaults.
    pub fn load_from(path: &Path) -> Settings {
        std::fs::read_to_string(path).map(|t| Settings::parse(&t)).unwrap_or_default()
    }

    /// Write the settings to `path`, creating the folder when needed.
    pub fn save_to(&self, path: &Path) -> std::io::Result<()> {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)?;
            }
        }
        std::fs::write(path, self.to_text())
    }
}

/// Load the user's settings file (defaults when there is none yet).
pub fn load() -> Settings {
    Settings::load_from(&settings_path())
}

/// Save the user's settings file.
pub fn save(s: &Settings) -> std::io::Result<()> {
    s.save_to(&settings_path())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_round_trip_through_text() {
        let s = Settings::default();
        assert_eq!(s.theme, "system");
        assert_eq!(s.lang, "en");
        assert!(s.tour_on_start && s.show_sidebar && s.show_desc_panel);
        assert_eq!(Settings::parse(&s.to_text()), s);
    }

    #[test]
    fn parse_reads_values_and_ignores_junk() {
        let text = "# comment\n\ntheme=Dark\nlang=zh\ntour_on_start = no\nshow_sidebar=0\nshow_desc_panel=off\nbogus=1\nnot a pair\n";
        let s = Settings::parse(text);
        assert_eq!(s.theme, "dark");
        assert_eq!(s.lang, "zh");
        assert!(!s.tour_on_start);
        assert!(!s.show_sidebar);
        assert!(!s.show_desc_panel);
        // invalid values keep the defaults
        let bad = Settings::parse("theme=neon\nlang=klingon\ntour_on_start=maybe\n");
        assert_eq!(bad, Settings::default());
        assert_eq!(Settings::parse("tour_on_start=YES").tour_on_start, true);
    }

    #[test]
    fn platform_folders_follow_each_os_convention() {
        // Linux: XDG variables first, then ~/.config and ~/.cache
        assert_eq!(
            config_dir_for(Os::Linux, Some("/xdg/cfg"), Some("/home/tester"), None).unwrap(),
            PathBuf::from("/xdg/cfg/genecraft")
        );
        assert_eq!(config_dir_for(Os::Linux, None, Some("/home/tester"), None).unwrap(), PathBuf::from("/home/tester/.config/genecraft"));
        assert_eq!(cache_dir_for(Os::Linux, Some("/xdg/cache"), Some("/home/tester"), None).unwrap(), PathBuf::from("/xdg/cache/genecraft"));
        assert_eq!(cache_dir_for(Os::Linux, Some(""), Some("/home/tester"), None).unwrap(), PathBuf::from("/home/tester/.cache/genecraft"));
        // macOS: Application Support and Caches
        assert_eq!(
            config_dir_for(Os::Macos, Some("/xdg"), Some("/Users/tester"), None).unwrap(),
            PathBuf::from("/Users/tester/Library/Application Support/GeneCraft")
        );
        assert_eq!(cache_dir_for(Os::Macos, None, Some("/Users/tester"), None).unwrap(), PathBuf::from("/Users/tester/Library/Caches/GeneCraft"));
        // Windows: %APPDATA% and %LOCALAPPDATA%
        assert_eq!(
            config_dir_for(Os::Windows, None, Some("C:\\Users\\tester"), Some("C:\\Users\\tester\\AppData\\Roaming")).unwrap(),
            PathBuf::from("C:\\Users\\tester\\AppData\\Roaming").join("GeneCraft")
        );
        assert_eq!(
            cache_dir_for(Os::Windows, None, None, Some("C:\\Users\\tester\\AppData\\Local")).unwrap(),
            PathBuf::from("C:\\Users\\tester\\AppData\\Local").join("GeneCraft").join("cache")
        );
        // no home directory at all: nothing to return
        assert!(config_dir_for(Os::Linux, None, None, None).is_none());
        assert!(config_dir_for(Os::Macos, None, None, None).is_none());
        assert!(cache_dir_for(Os::Windows, None, None, None).is_none());
    }

    #[test]
    fn save_and_load_from_a_file() {
        let dir = std::env::temp_dir().join(format!("genecraft_settings_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("nested").join("settings.conf");
        // nothing saved yet: defaults
        assert_eq!(Settings::load_from(&path), Settings::default());
        let s = Settings {
            theme: "dark".to_string(),
            lang: "ja".to_string(),
            tour_on_start: false,
            show_sidebar: false,
            show_desc_panel: true,
            last_dir: Some("/home/tester/dna".to_string()),
            map_watermark: false,
            map_watermark_text: "Made in the lab".to_string(),
            primer_order_template: Some("/home/tester/order form.xlsx".to_string()),
            mutagenesis_species: "human".to_string(),
            mutagenesis_recent_species: vec!["human".to_string(), "ecoli".to_string()],
            mutagenesis_ignore_wt: true,
            recent_projects: vec!["/home/tester/proj-a".to_string(), "/home/tester/proj b".to_string()],
        };
        s.save_to(&path).unwrap();
        assert!(path.exists());
        assert_eq!(Settings::load_from(&path), s);
        // the file lives in the configured folder and is plain text
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("theme=dark") && text.contains("lang=ja") && text.contains("tour_on_start=false"));
        assert!(text.contains("last_dir=/home/tester/dna"));
        assert!(text.contains("map_watermark=false") && text.contains("map_watermark_text=Made in the lab"));
        assert!(text.contains("primer_order_template=/home/tester/order form.xlsx"));
        assert_eq!(Settings::parse("primer_order_template=\n").primer_order_template, None);
        assert!(text.contains("recent_projects=/home/tester/proj-a|/home/tester/proj b"));
        assert!(text.contains("mutagenesis_species=human") && text.contains("mutagenesis_recent_species=human,ecoli") && text.contains("mutagenesis_ignore_wt=true"));
        let m = Settings::parse("mutagenesis_species=Minimal\nmutagenesis_recent_species=worm,fly,bogus,worm,rat,mouse,human,yeast\nmutagenesis_ignore_wt=1\nmutagenesis_species_extra=1\n");
        assert_eq!(m.mutagenesis_species, "minimal");
        assert_eq!(m.mutagenesis_recent_species, vec!["worm", "fly", "rat", "mouse", "human"]);
        assert!(m.mutagenesis_ignore_wt);
        let bad = Settings::parse("mutagenesis_species=klingon\nmutagenesis_ignore_wt=maybe\n");
        assert_eq!(bad.mutagenesis_species, "ecoli");
        assert!(!bad.mutagenesis_ignore_wt);
        assert_eq!(Settings::parse("map_watermark=off\nmap_watermark_text=\n").map_watermark, false);
        assert_eq!(Settings::parse("map_watermark_text=\n").map_watermark_text, "");
        // an empty last_dir means "none remembered"
        assert_eq!(Settings::parse("last_dir=\n").last_dir, None);
        assert_eq!(settings_path().file_name().unwrap(), "settings.conf");
        assert!(settings_path().starts_with(config_dir()));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
