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
//! `GENECRAFT_CONFIG_DIR` and `GENECRAFT_CACHE_DIR` override the two folders. Preferences are
//! stored in a small SQLite database called `settings.db`: one table, `settings (key TEXT PRIMARY
//! KEY, value TEXT NOT NULL)`, one row per preference. An older `settings.conf` text file next
//! to it is imported once on first load and renamed to `settings.conf.migrated`.

use rusqlite::{params, Connection};
use std::path::{Path, PathBuf};

/// Name of the SQLite table that holds the settings (one `key` / `value` row per preference).
pub const TABLE: &str = "settings";
/// Name of the settings database inside [`config_dir`].
pub const DB_FILE: &str = "settings.db";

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

/// Full path of the settings database (`settings.db` inside [`config_dir`]).
pub fn settings_path() -> PathBuf {
    config_dir().join(DB_FILE)
}

fn open_db(path: &Path) -> rusqlite::Result<Connection> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            let _ = std::fs::create_dir_all(parent);
        }
    }
    let conn = Connection::open(path)?;
    conn.execute_batch(&format!("CREATE TABLE IF NOT EXISTS {TABLE} (key TEXT PRIMARY KEY NOT NULL, value TEXT NOT NULL)"))?;
    Ok(conn)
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
    /// Melting-temperature model for primer Tm values: `santalucia`, `santalucia_ln`, `breslauer86`, `gc` or `wallace`.
    pub tm_model: String,
    /// Recently opened experiment project folders, most recent first (at most eight).
    pub recent_projects: Vec<String>,
    /// Colour-blind-friendly palette (Okabe–Ito hue families) for status and feature colours.
    pub color_blind: bool,
    /// InterPro/Pfam online domain search consent: the user themselves accepted the InterPro
    /// terms of use in Preferences. Off by default; the lookup is refused until it is on.
    pub interpro_consent: bool,
    /// Reagent library provider selection, saved by stable provider id. `None` = no preference
    /// saved yet (fresh install or an upgrade without one): the default set `neb`,
    /// `thermo-fisher`, `takara` is enabled. `Some(vec![])` = every provider explicitly disabled;
    /// that choice survives a restart and is never re-enabled by an update.
    pub reagent_providers: Option<Vec<String>>,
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
            tm_model: "santalucia".to_string(),
            recent_projects: Vec::new(),
            color_blind: false,
            interpro_consent: false,
            reagent_providers: None,
        }
    }
}

/// `settings` row value of [`Settings::reagent_providers`]: `"default"` when no preference has
/// been saved, otherwise the comma-separated provider ids (an empty string = none enabled).
pub fn reagent_providers_row(saved: &Option<Vec<String>>) -> String {
    match saved {
        None => "default".to_string(),
        Some(list) => list.join(","),
    }
}

/// Parse the `reagent_providers` row: `"default"` (or an absent row) → `None`; otherwise the
/// list of valid provider ids (`Some(vec![])` for an empty value).
pub fn parse_reagent_providers(value: &str) -> Option<Vec<String>> {
    let v = value.trim();
    if v.eq_ignore_ascii_case("default") {
        return None;
    }
    let mut out: Vec<String> = Vec::new();
    for tok in v.split(',') {
        let id = tok.trim().to_ascii_lowercase();
        if !id.is_empty() && id.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-') && !out.contains(&id) {
            out.push(id);
        }
    }
    Some(out)
}

fn parse_bool(v: &str) -> Option<bool> {
    match v.trim().to_ascii_lowercase().as_str() {
        "true" | "yes" | "on" | "1" => Some(true),
        "false" | "no" | "off" | "0" => Some(false),
        _ => None,
    }
}

impl Settings {
    /// Read settings from the text of an older `settings.conf` file (used to import it once).
    /// Unknown keys and invalid values are ignored, so a damaged file still yields usable settings.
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
                "color_blind" => {
                    if let Some(b) = parse_bool(v) {
                        s.color_blind = b;
                    }
                }
                "interpro_consent" => {
                    if let Some(b) = parse_bool(v) {
                        s.interpro_consent = b;
                    }
                }
                "reagent_providers" => {
                    s.reagent_providers = parse_reagent_providers(v);
                }
                "tm_model" => {
                    s.tm_model = crate::sequtil::TmModel::from_code(v).unwrap_or_default().code().to_string();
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

    /// The settings as `(key, value)` rows of the `settings` table: one row per preference.
    pub fn rows(&self) -> Vec<(&'static str, String)> {
        vec![
            ("theme", self.theme.clone()),
            ("lang", self.lang.clone()),
            ("tour_on_start", self.tour_on_start.to_string()),
            ("show_sidebar", self.show_sidebar.to_string()),
            ("show_desc_panel", self.show_desc_panel.to_string()),
            ("last_dir", self.last_dir.clone().unwrap_or_default()),
            ("map_watermark", self.map_watermark.to_string()),
            ("map_watermark_text", self.map_watermark_text.clone()),
            ("primer_order_template", self.primer_order_template.clone().unwrap_or_default()),
            ("mutagenesis_species", self.mutagenesis_species.clone()),
            ("mutagenesis_recent_species", self.mutagenesis_recent_species.join(",")),
            ("mutagenesis_ignore_wt", self.mutagenesis_ignore_wt.to_string()),
            ("tm_model", self.tm_model.clone()),
            ("recent_projects", self.recent_projects.join("|")),
            ("color_blind", self.color_blind.to_string()),
            ("interpro_consent", self.interpro_consent.to_string()),
            ("reagent_providers", reagent_providers_row(&self.reagent_providers)),
        ]
    }

    /// Settings built from `(key, value)` rows of the `settings` table (same rules as [`parse`](Settings::parse)).
    pub fn from_rows(rows: &[(String, String)]) -> Settings {
        let mut text = String::new();
        for (k, v) in rows {
            text.push_str(k);
            text.push('=');
            text.push_str(v);
            text.push('\n');
        }
        Settings::parse(&text)
    }

    /// Text form of the settings (the format of the older `settings.conf` files; used by the
    /// one-time import and by tests).
    pub fn to_text(&self) -> String {
        format!(
            "# GeneCraft settings\n# theme: system | light | dark   lang: en | ja | zh\ntheme={}\nlang={}\ntour_on_start={}\nshow_sidebar={}\nshow_desc_panel={}\nlast_dir={}\nmap_watermark={}\nmap_watermark_text={}\nprimer_order_template={}\nmutagenesis_species={}\nmutagenesis_recent_species={}\nmutagenesis_ignore_wt={}\ntm_model={}\nrecent_projects={}\ncolor_blind={}\ninterpro_consent={}\nreagent_providers={}\n",
            self.theme, self.lang, self.tour_on_start, self.show_sidebar, self.show_desc_panel, self.last_dir.as_deref().unwrap_or(""), self.map_watermark, self.map_watermark_text, self.primer_order_template.as_deref().unwrap_or(""), self.mutagenesis_species, self.mutagenesis_recent_species.join(","), self.mutagenesis_ignore_wt, self.tm_model, self.recent_projects.join("|"), self.color_blind, self.interpro_consent, reagent_providers_row(&self.reagent_providers)
        )
    }

    /// Load settings from the SQLite database at `path` (table `settings`); a missing or
    /// unreadable database gives the defaults. When the database does not exist yet and an older
    /// `settings.conf` sits next to it, that file is imported once and renamed to
    /// `settings.conf.migrated`.
    pub fn load_from(path: &Path) -> Settings {
        migrate_conf(path);
        read_db(path).unwrap_or_default()
    }

    /// Write the settings into the SQLite database at `path`, creating the folder and the
    /// `settings` table when needed. All rows are replaced in one transaction.
    pub fn save_to(&self, path: &Path) -> std::io::Result<()> {
        (|| -> rusqlite::Result<()> {
            let mut conn = open_db(path)?;
            let tx = conn.transaction()?;
            tx.execute(&format!("DELETE FROM {TABLE}"), [])?;
            {
                let mut st = tx.prepare(&format!("INSERT INTO {TABLE} (key, value) VALUES (?1, ?2)"))?;
                for (k, v) in self.rows() {
                    st.execute(params![k, v])?;
                }
            }
            tx.commit()
        })()
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, e.to_string()))
    }
}

/// Read the `settings` rows of an existing database; `None` when the file does not exist, is not
/// a SQLite database or has no `settings` table.
fn read_db(path: &Path) -> Option<Settings> {
    if !path.is_file() {
        return None;
    }
    let conn = Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).ok()?;
    let mut st = conn.prepare(&format!("SELECT key, value FROM {TABLE}")).ok()?;
    let rows: Vec<(String, String)> = st
        .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
        .ok()?
        .filter_map(|r| r.ok())
        .collect();
    if rows.is_empty() {
        return None;
    }
    Some(Settings::from_rows(&rows))
}

/// One-time migration of an older `settings.conf` text file next to a database that does not
/// exist yet: write the parsed settings into the database and keep the old file as
/// `settings.conf.migrated`.
fn migrate_conf(db_path: &Path) {
    if db_path.exists() {
        return;
    }
    let Some(dir) = db_path.parent() else { return };
    let conf = dir.join("settings.conf");
    if !conf.is_file() {
        return;
    }
    let Ok(text) = std::fs::read_to_string(&conf) else { return };
    let s = Settings::parse(&text);
    if s.save_to(db_path).is_ok() {
        let _ = std::fs::rename(&conf, dir.join("settings.conf.migrated"));
    }
}

/// Load the user's settings (defaults when there is none yet).
pub fn load() -> Settings {
    Settings::load_from(&settings_path())
}

/// Save the user's settings.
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
    fn save_and_load_through_the_sqlite_settings_table() {
        let dir = std::env::temp_dir().join(format!("genecraft_settings_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("nested").join(DB_FILE);
        // nothing saved yet: defaults
        assert_eq!(Settings::load_from(&path), Settings::default());
        assert!(!path.exists(), "loading does not create the database");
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
            tm_model: "wallace".to_string(),
            recent_projects: vec!["/home/tester/proj-a".to_string(), "/home/tester/proj b".to_string()],
            color_blind: true,
            interpro_consent: true,
            reagent_providers: Some(vec!["neb".to_string(), "solis".to_string()]),
        };
        s.save_to(&path).unwrap();
        assert!(path.exists());
        assert_eq!(Settings::load_from(&path), s);
        // it is a real SQLite database with one `settings` table holding key/value rows
        let head = std::fs::read(&path).unwrap();
        assert!(head.starts_with(b"SQLite format 3\0"), "SQLite file header");
        let conn = Connection::open(&path).unwrap();
        let tables: Vec<String> = conn
            .prepare("SELECT name FROM sqlite_master WHERE type = 'table'")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .filter_map(|r| r.ok())
            .collect();
        assert_eq!(tables, vec![TABLE.to_string()], "one settings table");
        let get = |k: &str| -> String { conn.query_row("SELECT value FROM settings WHERE key = ?1", [k], |r| r.get(0)).unwrap() };
        assert_eq!(get("theme"), "dark");
        assert_eq!(get("lang"), "ja");
        assert_eq!(get("tour_on_start"), "false");
        assert_eq!(get("last_dir"), "/home/tester/dna");
        assert_eq!(get("map_watermark"), "false");
        assert_eq!(get("map_watermark_text"), "Made in the lab");
        assert_eq!(get("primer_order_template"), "/home/tester/order form.xlsx");
        assert_eq!(get("recent_projects"), "/home/tester/proj-a|/home/tester/proj b");
        assert_eq!(get("mutagenesis_species"), "human");
        assert_eq!(get("mutagenesis_recent_species"), "human,ecoli");
        assert_eq!(get("mutagenesis_ignore_wt"), "true");
        assert_eq!(get("tm_model"), "wallace");
        assert_eq!(get("color_blind"), "true");
        assert_eq!(get("interpro_consent"), "true");
        assert_eq!(get("reagent_providers"), "neb,solis");
        let count: i64 = conn.query_row("SELECT COUNT(*) FROM settings", [], |r| r.get(0)).unwrap();
        assert_eq!(count, s.rows().len() as i64, "one row per preference");
        drop(conn);
        // saving again replaces rows instead of duplicating them
        let mut s2 = s.clone();
        s2.theme = "light".to_string();
        s2.save_to(&path).unwrap();
        let conn = Connection::open(&path).unwrap();
        let count: i64 = conn.query_row("SELECT COUNT(*) FROM settings", [], |r| r.get(0)).unwrap();
        assert_eq!(count, s.rows().len() as i64);
        drop(conn);
        assert_eq!(Settings::load_from(&path).theme, "light");
        // the text form still parses the same keys (old settings.conf files)
        assert_eq!(Settings::parse(&s.to_text()), s);
        let m = Settings::parse("mutagenesis_species=Minimal\nmutagenesis_recent_species=worm,fly,bogus,worm,rat,mouse,human,yeast\nmutagenesis_ignore_wt=1\nmutagenesis_species_extra=1\n");
        assert_eq!(m.mutagenesis_species, "minimal");
        assert_eq!(m.mutagenesis_recent_species, vec!["worm", "fly", "rat", "mouse", "human"]);
        assert!(m.mutagenesis_ignore_wt);
        let bad = Settings::parse("mutagenesis_species=klingon\nmutagenesis_ignore_wt=maybe\ntm_model=klingon\n");
        assert_eq!(bad.mutagenesis_species, "ecoli");
        assert!(!bad.mutagenesis_ignore_wt);
        assert_eq!(bad.tm_model, "santalucia", "an unknown Tm model falls back to the default");
        assert_eq!(Settings::parse("tm_model=Breslauer86\n").tm_model, "breslauer86");
        assert_eq!(Settings::parse("tm_model=santalucia_ln\n").tm_model, "santalucia_ln");
        assert_eq!(Settings::parse("map_watermark=off\nmap_watermark_text=\n").map_watermark, false);
        assert_eq!(Settings::parse("map_watermark_text=\n").map_watermark_text, "");
        assert_eq!(Settings::parse("last_dir=\n").last_dir, None);
        assert_eq!(settings_path().file_name().unwrap(), "settings.db");
        assert!(settings_path().starts_with(config_dir()));
        // a damaged database gives the defaults instead of failing
        std::fs::write(&path, b"not a database").unwrap();
        assert_eq!(Settings::load_from(&path), Settings::default());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_older_settings_conf_is_imported_once_and_kept_as_migrated() {
        let dir = std::env::temp_dir().join(format!("genecraft_settings_migrate_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let db = dir.join(DB_FILE);
        let conf = dir.join("settings.conf");
        std::fs::write(&conf, "theme=dark\nlang=zh\nshow_sidebar=false\nrecent_projects=/a/proj|/b/proj\n").unwrap();
        // first load: the text file is parsed into the database and renamed
        let s = Settings::load_from(&db);
        assert_eq!((s.theme.as_str(), s.lang.as_str()), ("dark", "zh"));
        assert!(!s.show_sidebar);
        assert_eq!(s.recent_projects, vec!["/a/proj".to_string(), "/b/proj".to_string()]);
        assert!(db.is_file() && !conf.exists(), "the old file is moved aside");
        assert!(dir.join("settings.conf.migrated").is_file());
        // later loads come from the database only (the migrated file is not read again)
        let mut s2 = s.clone();
        s2.theme = "light".to_string();
        s2.save_to(&db).unwrap();
        assert_eq!(Settings::load_from(&db).theme, "light");
        // a database that exists is never overwritten from a conf file
        std::fs::write(&conf, "theme=dark\n").unwrap();
        assert_eq!(Settings::load_from(&db).theme, "light");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn reagent_provider_selection_migrates_resets_and_keeps_an_explicit_empty_choice() {
        let dir = std::env::temp_dir().join(format!("genecraft_settings_reagents_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let db = dir.join(DB_FILE);
        // no preference saved yet: None means "the built-in defaults"
        assert_eq!(Settings::default().reagent_providers, None);
        assert_eq!(reagent_providers_row(&None), "default");
        assert_eq!(parse_reagent_providers("default"), None);
        assert_eq!(parse_reagent_providers("DEFAULT"), None);
        assert_eq!(Settings::parse("reagent_providers=default\n").reagent_providers, None);
        // an older settings file / database without the key migrates to the defaults
        assert_eq!(Settings::parse("theme=dark\nlang=zh\n").reagent_providers, None);
        let old = Settings { theme: "dark".to_string(), ..Settings::default() };
        old.save_to(&db).unwrap();
        {
            let conn = Connection::open(&db).unwrap();
            conn.execute("DELETE FROM settings WHERE key = 'reagent_providers'", []).unwrap();
        }
        let loaded = Settings::load_from(&db);
        assert_eq!(loaded.theme, "dark");
        assert_eq!(loaded.reagent_providers, None, "an old database migrates to the default provider set");

        // an explicit choice is remembered by stable provider id; unknown or malformed ids are dropped
        assert_eq!(parse_reagent_providers("NEB, bogus!, solis , neb,,bio-rad"), Some(vec!["neb".to_string(), "solis".to_string(), "bio-rad".to_string()]));
        let mut chosen = Settings::default();
        chosen.reagent_providers = Some(vec!["solis".to_string(), "vazyme".to_string()]);
        chosen.save_to(&db).unwrap();
        assert_eq!(Settings::load_from(&db).reagent_providers, Some(vec!["solis".to_string(), "vazyme".to_string()]));
        assert_eq!(Settings::parse(&chosen.to_text()).reagent_providers, chosen.reagent_providers);
        // a newly installed provider (not in the saved list) stays disabled after a restart: the
        // saved list is used as it is, not extended with defaults
        assert_eq!(chosen.rows().iter().find(|(k, _)| *k == "reagent_providers").map(|(_, v)| v.as_str()), Some("solis,vazyme"));

        // an explicitly empty selection survives a restart (it is not the same as "default")
        let mut none_on = Settings::default();
        none_on.reagent_providers = Some(Vec::new());
        assert_eq!(reagent_providers_row(&none_on.reagent_providers), "");
        assert_eq!(parse_reagent_providers(""), Some(Vec::new()));
        none_on.save_to(&db).unwrap();
        assert_eq!(Settings::load_from(&db).reagent_providers, Some(Vec::new()), "an explicit empty choice is kept");
        assert_eq!(Settings::parse(&none_on.to_text()).reagent_providers, Some(Vec::new()));
        assert_ne!(Settings::load_from(&db).reagent_providers, Settings::default().reagent_providers);

        // Reset to Defaults drops the saved selection back to None ("default")
        let mut reset = none_on.clone();
        reset.reagent_providers = None;
        reset.save_to(&db).unwrap();
        assert_eq!(Settings::load_from(&db).reagent_providers, None);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
