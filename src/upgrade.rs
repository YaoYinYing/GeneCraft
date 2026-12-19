//! Self-upgrade: check GitHub Releases for a newer GeneCraft and install it.
//!
//! Every process is spawned through the small [`Runner`] abstraction, so the decision
//! logic (JSON parsing, version comparison, asset selection, download and install
//! commands) is unit-tested without network access or touching a real installation.

use std::cmp::Ordering;
use std::path::{Path, PathBuf};

/// GitHub repository that hosts GeneCraft releases.
pub const REPO: &str = "YaoYinYing/GeneCraft";
/// GitHub API endpoint for the latest stable release.
pub const API_LATEST: &str = "https://api.github.com/repos/YaoYinYing/GeneCraft/releases/latest";
/// Human-readable releases page.
pub const RELEASES_PAGE: &str = "https://github.com/YaoYinYing/GeneCraft/releases";

/// The version compiled into this binary.
pub fn current_version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

/// The platform GeneCraft is running on, used to pick the right release asset.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Platform {
    Linux,
    MacOs,
    Windows,
    Other,
}

impl Platform {
    pub fn current() -> Platform {
        if cfg!(target_os = "linux") {
            Platform::Linux
        } else if cfg!(target_os = "macos") {
            Platform::MacOs
        } else if cfg!(target_os = "windows") {
            Platform::Windows
        } else {
            Platform::Other
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Platform::Linux => "Linux (.deb package)",
            Platform::MacOs => "macOS (.dmg disk image)",
            Platform::Windows => "Windows (.exe)",
            Platform::Other => "this platform",
        }
    }
    /// Short OS name for compact labels.
    pub fn short_name(self) -> &'static str {
        match self {
            Platform::Linux => "Linux",
            Platform::MacOs => "macOS",
            Platform::Windows => "Windows",
            Platform::Other => "this system",
        }
    }
}

/// One downloadable file attached to a release.
#[derive(Clone, Debug, PartialEq)]
pub struct Asset {
    pub name: String,
    pub url: String,
    pub size: u64,
}

/// A published GitHub release.
#[derive(Clone, Debug, PartialEq)]
pub struct Release {
    pub tag: String,
    pub name: String,
    pub notes: String,
    pub url: String,
    pub published_at: String,
    pub assets: Vec<Asset>,
}

impl Release {
    /// Version string without a leading `v`.
    pub fn version(&self) -> &str {
        self.tag.trim().trim_start_matches(['v', 'V'])
    }
}

// ---------------------------------------------------------------------
// Version comparison (semantic versioning, tolerant of a leading v and short forms)
// ---------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq)]
enum PreId {
    Num(u64),
    Alpha(String),
}

impl Ord for PreId {
    fn cmp(&self, other: &Self) -> Ordering {
        match (self, other) {
            (PreId::Num(a), PreId::Num(b)) => a.cmp(b),
            (PreId::Alpha(a), PreId::Alpha(b)) => a.cmp(b),
            // numeric identifiers always have lower precedence than alphanumeric ones
            (PreId::Num(_), PreId::Alpha(_)) => Ordering::Less,
            (PreId::Alpha(_), PreId::Num(_)) => Ordering::Greater,
        }
    }
}
impl PartialOrd for PreId {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct SemVer {
    major: u64,
    minor: u64,
    patch: u64,
    pre: Vec<PreId>,
}

fn parse_version(s: &str) -> Option<SemVer> {
    let s = s.trim();
    let s = s.strip_prefix(['v', 'V']).unwrap_or(s);
    // build metadata is ignored for precedence
    let s = s.split('+').next().unwrap_or(s);
    let (core, pre_str) = match s.split_once('-') {
        Some((c, p)) => (c, Some(p)),
        None => (s, None),
    };
    let mut parts = core.split('.');
    let major: u64 = parts.next()?.parse().ok()?;
    let minor: u64 = match parts.next() {
        Some(p) => p.parse().ok()?,
        None => 0,
    };
    let patch: u64 = match parts.next() {
        Some(p) => p.parse().ok()?,
        None => 0,
    };
    if parts.next().is_some() {
        return None;
    }
    let mut pre = Vec::new();
    if let Some(p) = pre_str {
        if p.is_empty() {
            return None;
        }
        for id in p.split('.') {
            if id.is_empty() {
                return None;
            }
            if id.chars().all(|c| c.is_ascii_digit()) {
                pre.push(PreId::Num(id.parse().ok()?));
            } else {
                pre.push(PreId::Alpha(id.to_string()));
            }
        }
    }
    Some(SemVer { major, minor, patch, pre })
}

/// Compare two version strings (`v1.2.0`, `1.2`, `1.2.0-rc.1`). Returns `None` when
/// either side is not a version number.
pub fn compare_versions(a: &str, b: &str) -> Option<Ordering> {
    let (va, vb) = (parse_version(a)?, parse_version(b)?);
    let core = (va.major, va.minor, va.patch).cmp(&(vb.major, vb.minor, vb.patch));
    if core != Ordering::Equal {
        return Some(core);
    }
    match (va.pre.is_empty(), vb.pre.is_empty()) {
        (true, true) => Some(Ordering::Equal),
        // a release without a pre-release suffix has higher precedence
        (true, false) => Some(Ordering::Greater),
        (false, true) => Some(Ordering::Less),
        (false, false) => Some(va.pre.cmp(&vb.pre)),
    }
}

/// True when `latest` is a newer version than `current`.
pub fn is_newer(latest: &str, current: &str) -> bool {
    compare_versions(latest, current) == Some(Ordering::Greater)
}

// ---------------------------------------------------------------------
// Minimal JSON reader (GitHub API responses)
// ---------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
enum Json {
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    Arr(Vec<Json>),
    Obj(Vec<(String, Json)>),
}

impl Json {
    fn get(&self, key: &str) -> Option<&Json> {
        match self {
            Json::Obj(pairs) => pairs.iter().rev().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }
    fn as_str(&self) -> Option<&str> {
        match self {
            Json::Str(s) => Some(s),
            _ => None,
        }
    }
    fn as_arr(&self) -> Option<&[Json]> {
        match self {
            Json::Arr(v) => Some(v),
            _ => None,
        }
    }
    fn as_u64(&self) -> Option<u64> {
        match self {
            Json::Num(n) if *n >= 0.0 && n.is_finite() => Some(*n as u64),
            _ => None,
        }
    }
}

struct JsonParser<'a> {
    b: &'a [u8],
    i: usize,
    depth: usize,
}

impl<'a> JsonParser<'a> {
    fn ws(&mut self) {
        while self.i < self.b.len() && matches!(self.b[self.i], b' ' | b'\n' | b'\r' | b'\t') {
            self.i += 1;
        }
    }
    fn parse_value(&mut self) -> Result<Json, String> {
        self.ws();
        let c = *self.b.get(self.i).ok_or_else(|| "unexpected end of JSON".to_string())?;
        match c {
            b'{' => self.parse_obj(),
            b'[' => self.parse_arr(),
            b'"' => self.parse_string().map(Json::Str),
            b't' => self.literal("true", Json::Bool(true)),
            b'f' => self.literal("false", Json::Bool(false)),
            b'n' => self.literal("null", Json::Null),
            b'-' | b'0'..=b'9' => self.parse_number(),
            _ => Err(format!("unexpected character '{}' in JSON", c as char)),
        }
    }
    fn literal(&mut self, word: &str, val: Json) -> Result<Json, String> {
        if self.b[self.i..].starts_with(word.as_bytes()) {
            self.i += word.len();
            Ok(val)
        } else {
            Err(format!("invalid JSON literal near byte {}", self.i))
        }
    }
    fn parse_number(&mut self) -> Result<Json, String> {
        let start = self.i;
        while self.i < self.b.len() && matches!(self.b[self.i], b'-' | b'+' | b'.' | b'e' | b'E' | b'0'..=b'9') {
            self.i += 1;
        }
        let s = std::str::from_utf8(&self.b[start..self.i]).map_err(|_| "invalid number".to_string())?;
        s.parse::<f64>().map(Json::Num).map_err(|_| format!("invalid JSON number '{}'", s))
    }
    fn parse_hex4(&mut self) -> Result<u32, String> {
        let hex = self.b.get(self.i..self.i + 4).ok_or_else(|| "truncated \\u escape".to_string())?;
        let s = std::str::from_utf8(hex).map_err(|_| "bad \\u escape".to_string())?;
        let v = u32::from_str_radix(s, 16).map_err(|_| "bad \\u escape".to_string())?;
        self.i += 4;
        Ok(v)
    }
    fn parse_string(&mut self) -> Result<String, String> {
        if self.b.get(self.i) != Some(&b'"') {
            return Err("expected a JSON string".to_string());
        }
        self.i += 1;
        let mut out = String::new();
        loop {
            let c = *self.b.get(self.i).ok_or_else(|| "unterminated JSON string".to_string())?;
            self.i += 1;
            match c {
                b'"' => return Ok(out),
                b'\\' => {
                    let e = *self.b.get(self.i).ok_or_else(|| "unterminated JSON escape".to_string())?;
                    self.i += 1;
                    match e {
                        b'"' => out.push('"'),
                        b'\\' => out.push('\\'),
                        b'/' => out.push('/'),
                        b'b' => out.push('\u{0008}'),
                        b'f' => out.push('\u{000C}'),
                        b'n' => out.push('\n'),
                        b'r' => out.push('\r'),
                        b't' => out.push('\t'),
                        b'u' => {
                            let u = self.parse_hex4()?;
                            if (0xD800..0xDC00).contains(&u) {
                                // high surrogate: expect a following low surrogate
                                if self.b.get(self.i..self.i + 2) == Some(b"\\u") {
                                    self.i += 2;
                                    let lo = self.parse_hex4()?;
                                    let cp = 0x10000 + ((u - 0xD800) << 10) + (lo.wrapping_sub(0xDC00) & 0x3FF);
                                    out.push(char::from_u32(cp).unwrap_or('\u{FFFD}'));
                                } else {
                                    out.push('\u{FFFD}');
                                }
                            } else {
                                out.push(char::from_u32(u).unwrap_or('\u{FFFD}'));
                            }
                        }
                        other => return Err(format!("unknown JSON escape '\\{}'", other as char)),
                    }
                }
                c if c < 0x20 => return Err("control character in JSON string".to_string()),
                c if c < 0x80 => out.push(c as char),
                _ => {
                    // multi-byte UTF-8 sequence: take it verbatim
                    let start = self.i - 1;
                    let len = if c >= 0xF0 {
                        4
                    } else if c >= 0xE0 {
                        3
                    } else {
                        2
                    };
                    let end = (start + len).min(self.b.len());
                    let s = std::str::from_utf8(&self.b[start..end]).map_err(|_| "invalid UTF-8 in JSON string".to_string())?;
                    out.push_str(s);
                    self.i = end;
                }
            }
        }
    }
    fn enter(&mut self) -> Result<(), String> {
        self.depth += 1;
        if self.depth > 64 {
            return Err("JSON is nested too deeply".to_string());
        }
        Ok(())
    }
    fn parse_arr(&mut self) -> Result<Json, String> {
        self.enter()?;
        self.i += 1; // '['
        let mut items = Vec::new();
        self.ws();
        if self.b.get(self.i) == Some(&b']') {
            self.i += 1;
            self.depth -= 1;
            return Ok(Json::Arr(items));
        }
        loop {
            items.push(self.parse_value()?);
            self.ws();
            match self.b.get(self.i) {
                Some(b',') => self.i += 1,
                Some(b']') => {
                    self.i += 1;
                    break;
                }
                _ => return Err("expected ',' or ']' in JSON array".to_string()),
            }
        }
        self.depth -= 1;
        Ok(Json::Arr(items))
    }
    fn parse_obj(&mut self) -> Result<Json, String> {
        self.enter()?;
        self.i += 1; // '{'
        let mut pairs = Vec::new();
        self.ws();
        if self.b.get(self.i) == Some(&b'}') {
            self.i += 1;
            self.depth -= 1;
            return Ok(Json::Obj(pairs));
        }
        loop {
            self.ws();
            let key = self.parse_string()?;
            self.ws();
            if self.b.get(self.i) != Some(&b':') {
                return Err("expected ':' in JSON object".to_string());
            }
            self.i += 1;
            let val = self.parse_value()?;
            pairs.push((key, val));
            self.ws();
            match self.b.get(self.i) {
                Some(b',') => self.i += 1,
                Some(b'}') => {
                    self.i += 1;
                    break;
                }
                _ => return Err("expected ',' or '}' in JSON object".to_string()),
            }
        }
        self.depth -= 1;
        Ok(Json::Obj(pairs))
    }
}

fn parse_json(text: &str) -> Result<Json, String> {
    let mut p = JsonParser { b: text.as_bytes(), i: 0, depth: 0 };
    let v = p.parse_value()?;
    p.ws();
    if p.i != p.b.len() {
        return Err("trailing characters after JSON value".to_string());
    }
    Ok(v)
}

/// Parse the JSON returned by the GitHub "latest release" API endpoint.
pub fn parse_release(json_text: &str) -> Result<Release, String> {
    let v = parse_json(json_text).map_err(|e| format!("Could not understand the GitHub response: {}", e))?;
    let tag = v
        .get("tag_name")
        .and_then(|t| t.as_str())
        .ok_or_else(|| "The GitHub response has no release tag".to_string())?
        .to_string();
    if parse_version(&tag).is_none() {
        return Err(format!("The latest release tag '{}' is not a version number", tag));
    }
    let s = |k: &str| v.get(k).and_then(|x| x.as_str()).unwrap_or("").to_string();
    let mut assets = Vec::new();
    if let Some(arr) = v.get("assets").and_then(|a| a.as_arr()) {
        for a in arr {
            let (Some(name), Some(url)) = (a.get("name").and_then(|x| x.as_str()), a.get("browser_download_url").and_then(|x| x.as_str())) else {
                continue;
            };
            assets.push(Asset { name: name.to_string(), url: url.to_string(), size: a.get("size").and_then(|x| x.as_u64()).unwrap_or(0) });
        }
    }
    Ok(Release { tag, name: s("name"), notes: s("body"), url: s("html_url"), published_at: s("published_at"), assets })
}

// ---------------------------------------------------------------------
// Asset selection and URL safety
// ---------------------------------------------------------------------

/// Pick the release asset that fits `platform`, or `None` when the release has none.
pub fn pick_asset<'a>(assets: &'a [Asset], platform: Platform) -> Option<&'a Asset> {
    let find = |pred: &dyn Fn(&str) -> bool| assets.iter().find(|a| pred(&a.name.to_ascii_lowercase()));
    match platform {
        Platform::Linux => find(&|n| n.ends_with(".deb")),
        Platform::MacOs => find(&|n| n.ends_with(".dmg")),
        Platform::Windows => {
            if let Some(a) = assets.iter().find(|a| a.name.eq_ignore_ascii_case("genecraft.exe")) {
                return Some(a);
            }
            find(&|n| n.ends_with(".zip") && n.contains("windows")).or_else(|| find(&|n| n.ends_with(".zip"))).or_else(|| find(&|n| n.ends_with(".exe")))
        }
        Platform::Other => None,
    }
}

/// Only GitHub download URLs are accepted for downloads.
pub fn url_allowed(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("https://") else {
        return false;
    };
    let host = rest.split(['/', '?', '#']).next().unwrap_or("").to_ascii_lowercase();
    let host = host.split(':').next().unwrap_or("");
    host == "github.com" || host == "api.github.com" || host.ends_with(".githubusercontent.com")
}

/// Reduce an asset name to a safe file name inside the download directory.
pub fn safe_asset_filename(name: &str) -> String {
    let base = name.rsplit(['/', '\\']).next().unwrap_or("");
    let cleaned: String = base.chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | '+')).collect();
    if cleaned.is_empty() || cleaned.starts_with('.') {
        "genecraft-update.bin".to_string()
    } else {
        cleaned
    }
}

/// Human-readable byte size.
pub fn fmt_bytes(n: u64) -> String {
    if n >= 1_048_576 {
        format!("{:.1} MB", n as f64 / 1_048_576.0)
    } else if n >= 1024 {
        format!("{:.0} KB", n as f64 / 1024.0)
    } else {
        format!("{} B", n)
    }
}

// ---------------------------------------------------------------------
// Process runner abstraction
// ---------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub struct CmdOutput {
    pub status: i32,
    pub stdout: String,
    pub stderr: String,
}

/// Runs external programs (`curl`, `pkexec`, `open`, `powershell`, …).
pub trait Runner {
    fn run(&self, program: &str, args: &[String]) -> Result<CmdOutput, String>;
    fn which(&self, program: &str) -> bool;
}

/// The real system runner backed by `std::process::Command`.
pub struct SystemRunner;

impl Runner for SystemRunner {
    fn run(&self, program: &str, args: &[String]) -> Result<CmdOutput, String> {
        let out = std::process::Command::new(program)
            .args(args)
            .output()
            .map_err(|e| format!("Could not run {}: {}", program, e))?;
        Ok(CmdOutput {
            status: out.status.code().unwrap_or(-1),
            stdout: String::from_utf8_lossy(&out.stdout).to_string(),
            stderr: String::from_utf8_lossy(&out.stderr).to_string(),
        })
    }
    fn which(&self, program: &str) -> bool {
        let Some(paths) = std::env::var_os("PATH") else { return false };
        for dir in std::env::split_paths(&paths) {
            if dir.join(program).is_file() {
                return true;
            }
            #[cfg(windows)]
            if dir.join(format!("{}.exe", program)).is_file() {
                return true;
            }
        }
        false
    }
}

/// Turn a failed `curl` exit into a readable message.
pub fn describe_curl_error(status: i32, stderr: &str) -> String {
    let low = stderr.to_ascii_lowercase();
    if low.contains("could not resolve")
        || low.contains("failed to connect")
        || low.contains("timed out")
        || low.contains("network is unreachable")
        || low.contains("temporary failure in name resolution")
    {
        return "Could not reach GitHub — check your internet connection and try again.".to_string();
    }
    if low.contains("curl: (22)") || low.contains("returned error: 404") || low.contains("http error 404") {
        return "GitHub has no published release for GeneCraft right now.".to_string();
    }
    if low.contains("curl: (60)") || low.contains("ssl") || low.contains("certificate") {
        return "The secure connection to GitHub failed (certificate verification error).".to_string();
    }
    let first = stderr.lines().map(|l| l.trim()).find(|l| !l.is_empty()).unwrap_or("");
    if first.is_empty() {
        format!("Download failed (curl exited with status {})", status)
    } else {
        format!("Download failed: {}", first)
    }
}

// ---------------------------------------------------------------------
// Check, download and install
// ---------------------------------------------------------------------

/// Outcome of a successful update check.
#[derive(Clone, Debug, PartialEq)]
pub struct UpgradeCheck {
    pub current: String,
    pub release: Release,
    pub newer: bool,
    pub asset: Option<Asset>,
    pub platform: Platform,
}

/// Combine a release with the running version to decide what to offer.
pub fn evaluate(current: &str, release: Release, platform: Platform) -> UpgradeCheck {
    let newer = is_newer(&release.tag, current);
    let asset = pick_asset(&release.assets, platform).cloned();
    UpgradeCheck { current: current.to_string(), release, newer, asset, platform }
}

/// Query the GitHub API for the latest release (uses `curl`, which ships with
/// Linux, macOS and Windows 10+).
pub fn check_latest(runner: &dyn Runner) -> Result<Release, String> {
    let args: Vec<String> = vec![
        "-fsSL".into(),
        "-H".into(),
        "User-Agent: GeneCraft".into(),
        "-H".into(),
        "Accept: application/vnd.github+json".into(),
        "--connect-timeout".into(),
        "8".into(),
        "--max-time".into(),
        "20".into(),
        API_LATEST.into(),
    ];
    let out = runner.run("curl", &args).map_err(|e| format!("Could not start curl to check for updates: {}", e))?;
    if out.status != 0 {
        return Err(describe_curl_error(out.status, &out.stderr));
    }
    parse_release(&out.stdout)
}

/// Convenience: check and evaluate in one call.
pub fn run_check(current: &str, platform: Platform, runner: &dyn Runner) -> Result<UpgradeCheck, String> {
    Ok(evaluate(current, check_latest(runner)?, platform))
}

/// Directory where downloaded update artifacts are stored (inside the per-user cache folder).
pub fn download_dir() -> PathBuf {
    crate::settings::cache_dir().join("updates")
}

/// Download `asset` into `dest_dir` and return the path of the saved file.
pub fn download(runner: &dyn Runner, asset: &Asset, dest_dir: &Path) -> Result<PathBuf, String> {
    if !url_allowed(&asset.url) {
        return Err(format!("Refusing to download from an untrusted address: {}", asset.url));
    }
    std::fs::create_dir_all(dest_dir).map_err(|e| format!("Could not create {}: {}", dest_dir.display(), e))?;
    let dest = dest_dir.join(safe_asset_filename(&asset.name));
    let args: Vec<String> = vec![
        "-fL".into(),
        "--retry".into(),
        "2".into(),
        "--connect-timeout".into(),
        "15".into(),
        "--max-time".into(),
        "900".into(),
        "-H".into(),
        "User-Agent: GeneCraft".into(),
        "-o".into(),
        dest.to_string_lossy().to_string(),
        asset.url.clone(),
    ];
    let out = runner.run("curl", &args)?;
    if out.status != 0 {
        return Err(describe_curl_error(out.status, &out.stderr));
    }
    let meta = std::fs::metadata(&dest).map_err(|_| format!("The download did not produce {}", dest.display()))?;
    if meta.len() == 0 {
        let _ = std::fs::remove_file(&dest);
        return Err("The downloaded update file is empty".to_string());
    }
    // The release API states the exact size of every asset. A short (or otherwise different)
    // download is a broken transfer, not an update: delete it and say so instead of handing a
    // truncated package to the installer.
    if asset.size > 0 && meta.len() != asset.size {
        let _ = std::fs::remove_file(&dest);
        return Err(format!(
            "The downloaded update file is incomplete or damaged ({} bytes instead of {}). Please try again.",
            meta.len(),
            asset.size
        ));
    }
    Ok(dest)
}

/// How an update artifact is installed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InstallMethod {
    /// Install the `.deb` package (with `pkexec dpkg -i` when available).
    Deb,
    /// Open the `.dmg` so the user can drag GeneCraft into Applications.
    OpenDmg,
    /// Replace the running `.exe` after the app exits, then relaunch.
    ExeSwap,
    /// Extract the Windows `.zip`, replace the `.exe` and relaunch.
    ZipSwap,
    /// Nothing is run automatically; the user is shown the downloaded file.
    Manual,
}

/// One external command to run during installation.
#[derive(Clone, Debug, PartialEq)]
pub struct CommandSpec {
    pub program: String,
    pub args: Vec<String>,
}

/// What installing a downloaded artifact will do on this platform.
#[derive(Clone, Debug, PartialEq)]
pub struct InstallPlan {
    pub method: InstallMethod,
    pub steps: Vec<CommandSpec>,
    /// Message shown to the user once the steps succeed.
    pub note: String,
}

fn ps_quote(s: &str) -> String {
    s.replace('\'', "''")
}

/// Standard base64 of `text` encoded as UTF-16LE (the format PowerShell's `-EncodedCommand`
/// expects), so the helper script can be handed over without any shell quoting problems.
pub fn base64_utf16le(text: &str) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let bytes: Vec<u8> = text.encode_utf16().flat_map(|u| u.to_le_bytes()).collect();
    let mut out = String::with_capacity((bytes.len() + 2) / 3 * 4);
    for chunk in bytes.chunks(3) {
        let b = [chunk[0], *chunk.get(1).unwrap_or(&0), *chunk.get(2).unwrap_or(&0)];
        let n = ((b[0] as u32) << 16) | ((b[1] as u32) << 8) | b[2] as u32;
        out.push(ALPHABET[((n >> 18) & 63) as usize] as char);
        out.push(ALPHABET[((n >> 12) & 63) as usize] as char);
        out.push(if chunk.len() > 1 { ALPHABET[((n >> 6) & 63) as usize] as char } else { '=' });
        out.push(if chunk.len() > 2 { ALPHABET[(n & 63) as usize] as char } else { '=' });
    }
    out
}

/// PowerShell helper for a Windows self-upgrade. `watch_pid` is the GeneCraft process that must
/// have really exited before anything is copied (and that decides whether a restart still makes
/// sense); `launch_pid` is the process ID written into the script. `src_expr` is a PowerShell
/// expression for the new executable (`'C:\path\genecraft.exe'` or `Join-Path '<dir>' 'genecraft.exe'`),
/// `cur` the installed executable that gets replaced. Keeping `launch_pid` a parameter lets the
/// generated text be checked in tests.
fn windows_swap_helper(launch_pid: u32, watch_pid: u32, src_expr: &str, cur: &str, prepare: &str) -> String {
    let mut s = String::new();
    s.push_str("$ErrorActionPreference = 'SilentlyContinue'\n");
    // 1. wait for the running GeneCraft to exit (the exe is locked until then)
    s.push_str(&format!("Wait-Process -Id {} -Timeout 120 -ErrorAction SilentlyContinue\n", launch_pid));
    if watch_pid != launch_pid {
        s.push_str(&format!("Wait-Process -Id {} -Timeout 120 -ErrorAction SilentlyContinue\n", watch_pid));
    }
    // 2. unpack a zip when the update is a zip archive
    if !prepare.is_empty() {
        s.push_str(prepare);
        s.push('\n');
    }
    s.push_str(&format!("$target = '{}'\n", ps_quote(cur)));
    s.push_str(&format!("$backup = '{}'\n", ps_quote(&format!("{}.old", cur))));
    // 3. copy with retries, keeping the old executable as a backup until the copy checks out
    s.push_str("$ok = $false\n");
    s.push_str("for ($i = 0; $i -lt 40 -and -not $ok; $i++) {\n");
    s.push_str("  Copy-Item -LiteralPath $target -Destination $backup -Force\n");
    s.push_str(&format!("  Copy-Item -LiteralPath {} -Destination $target -Force\n", src_expr));
    s.push_str(&format!("  $n = Get-Item -LiteralPath {} -ErrorAction SilentlyContinue\n", src_expr));
    s.push_str("  $t = Get-Item -LiteralPath $target -ErrorAction SilentlyContinue\n");
    s.push_str("  if (($n -ne $null) -and ($t -ne $null) -and ($n.Length -gt 0) -and ($t.Length -eq $n.Length)) { $ok = $true } else { Start-Sleep -Milliseconds 500 }\n");
    s.push_str("}\n");
    // 4. drop the backup on success, restore it on failure
    s.push_str("if ($ok) { Remove-Item -LiteralPath $backup -Force } elseif (Test-Path -LiteralPath $backup) { Copy-Item -LiteralPath $backup -Destination $target -Force }\n");
    // 5. start GeneCraft again, but only when the original process is really gone
    s.push_str(&format!(
        "if ((Get-Process -Id {} -ErrorAction SilentlyContinue) -eq $null) {{ Start-Process -FilePath '{}' }}\n",
        launch_pid,
        ps_quote(cur)
    ));
    s
}

/// Decide how to install a downloaded artifact. `has_pkexec` selects between a
/// graphical password prompt (`pkexec dpkg -i`) and manual instructions on Linux.
pub fn plan_install(platform: Platform, downloaded: &Path, current_exe: &Path, has_pkexec: bool) -> Result<InstallPlan, String> {
    let name = downloaded.file_name().map(|s| s.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    let path = downloaded.to_string_lossy().to_string();
    match platform {
        Platform::Linux => {
            if !name.ends_with(".deb") {
                return Err("The downloaded file is not a .deb package".to_string());
            }
            if has_pkexec {
                Ok(InstallPlan {
                    method: InstallMethod::Deb,
                    steps: vec![CommandSpec { program: "pkexec".into(), args: vec!["dpkg".into(), "-i".into(), path.clone()] }],
                    note: format!("GeneCraft was upgraded by installing {}.\nRestart GeneCraft to use the new version.", path),
                })
            } else {
                Ok(InstallPlan {
                    method: InstallMethod::Manual,
                    steps: Vec::new(),
                    note: format!("Downloaded {}.\n\nInstall it from a terminal with:\n    sudo dpkg -i \"{}\"", path, path),
                })
            }
        }
        Platform::MacOs => {
            if !name.ends_with(".dmg") {
                return Err("The downloaded file is not a .dmg disk image".to_string());
            }
            Ok(InstallPlan {
                method: InstallMethod::OpenDmg,
                steps: vec![CommandSpec { program: "open".into(), args: vec![path.clone()] }],
                note: format!("Opened {}.\nDrag GeneCraft into your Applications folder (replacing the old copy) to finish upgrading.", path),
            })
        }
        Platform::Windows => {
            let cur = current_exe.to_string_lossy().to_string();
            let pid = std::process::id();
            // The running .exe is locked while GeneCraft is open, so the swap cannot happen from
            // this process: a small PowerShell helper is started detached, waits for this very
            // process (by PID) to exit, copies the new executable into place with retries, checks
            // that the copy is complete, rolls back to the saved old one when it is not, and
            // only then starts GeneCraft again. The launching command returns immediately, so the
            // upgrade dialog can ask about unsaved changes and close the app in the right order.
            let (method, prepare, src_expr) = if name.ends_with(".zip") {
                let extract_dir = std::env::temp_dir().join("genecraft-updates").join("extracted").to_string_lossy().to_string();
                (
                    InstallMethod::ZipSwap,
                    format!("Expand-Archive -LiteralPath '{}' -DestinationPath '{}' -Force", ps_quote(&path), ps_quote(&extract_dir)),
                    format!("Join-Path '{}' 'genecraft.exe'", ps_quote(&extract_dir)),
                )
            } else if name.ends_with(".exe") {
                (InstallMethod::ExeSwap, String::new(), format!("'{}'", ps_quote(&path)))
            } else {
                return Err("The downloaded file is not a Windows executable or zip archive".to_string());
            };
            let helper = windows_swap_helper(pid, pid, &src_expr, &cur, &prepare);
            let encoded = base64_utf16le(&helper);
            let launcher = format!(
                "Start-Process -FilePath 'powershell.exe' -WindowStyle Hidden -ArgumentList '-NoProfile','-ExecutionPolicy','Bypass','-EncodedCommand','{}'",
                encoded
            );
            Ok(InstallPlan {
                method,
                steps: vec![CommandSpec { program: "powershell".into(), args: vec!["-NoProfile".into(), "-Command".into(), launcher] }],
                note: "GeneCraft will close, replace its executable with the new version and restart.".to_string(),
            })
        }
        Platform::Other => Err("Self-upgrade is not supported on this platform — download the release manually".to_string()),
    }
}

/// Run every step of an install plan, stopping at the first failure.
pub fn execute_plan(runner: &dyn Runner, plan: &InstallPlan) -> Result<String, String> {
    for step in &plan.steps {
        let out = runner.run(&step.program, &step.args)?;
        if out.status != 0 {
            let detail: String = [out.stderr.trim(), out.stdout.trim()]
                .iter()
                .find(|s| !s.is_empty())
                .copied()
                .unwrap_or("")
                .lines()
                .take(3)
                .collect::<Vec<_>>()
                .join(" ");
            return Err(if detail.is_empty() {
                format!("{} exited with status {}", step.program, out.status)
            } else {
                format!("{} failed: {}", step.program, detail)
            });
        }
    }
    Ok(plan.note.clone())
}

/// Download and install the update described by `check`.
pub fn run_install(check: &UpgradeCheck, current_exe: &Path, runner: &dyn Runner) -> Result<String, String> {
    let asset = check
        .asset
        .as_ref()
        .ok_or_else(|| "This release has no installer for your platform — open the release page to download it manually.".to_string())?;
    let dest = download(runner, asset, &download_dir())?;
    let plan = plan_install(check.platform, &dest, current_exe, runner.which("pkexec"))?;
    execute_plan(runner, &plan)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    /// Decode the PowerShell helper carried inside the Windows plan's launcher command.
    fn decode_windows_helper(plan: &InstallPlan) -> String {
        let launcher = &plan.steps[0].args[2];
        let b64 = launcher
            .split('\'')
            .find(|tok| tok.len() > 32 && tok.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'+' || b == b'/' || b == b'='))
            .expect("encoded helper in launcher");
        let val = |c: u8| -> u32 {
            match c {
                b'A'..=b'Z' => (c - b'A') as u32,
                b'a'..=b'z' => (c - b'a' + 26) as u32,
                b'0'..=b'9' => (c - b'0' + 52) as u32,
                b'+' => 62,
                b'/' => 63,
                _ => 0,
            }
        };
        let mut bytes = Vec::new();
        for chunk in b64.as_bytes().chunks(4) {
            if chunk.len() < 4 {
                break;
            }
            let n = (val(chunk[0]) << 18) | (val(chunk[1]) << 12) | (val(chunk[2]) << 6) | val(chunk[3]);
            bytes.push(((n >> 16) & 255) as u8);
            if chunk[2] != b'=' {
                bytes.push(((n >> 8) & 255) as u8);
            }
            if chunk[3] != b'=' {
                bytes.push((n & 255) as u8);
            }
        }
        let units: Vec<u16> = bytes.chunks_exact(2).map(|p| u16::from_le_bytes([p[0], p[1]])).collect();
        String::from_utf16(&units).expect("helper is UTF-16 text")
    }

    struct FakeRunner {
        replies: RefCell<Vec<Result<CmdOutput, String>>>,
        calls: RefCell<Vec<(String, Vec<String>)>>,
        tools: Vec<String>,
        write_download: bool,
    }

    impl FakeRunner {
        fn new(replies: Vec<CmdOutput>) -> Self {
            FakeRunner {
                replies: RefCell::new(replies.into_iter().map(Ok).collect()),
                calls: RefCell::new(Vec::new()),
                tools: Vec::new(),
                write_download: true,
            }
        }
        fn with_tools(mut self, tools: &[&str]) -> Self {
            self.tools = tools.iter().map(|s| s.to_string()).collect();
            self
        }
        fn calls(&self) -> Vec<(String, Vec<String>)> {
            self.calls.borrow().clone()
        }
    }

    impl Runner for FakeRunner {
        fn run(&self, program: &str, args: &[String]) -> Result<CmdOutput, String> {
            self.calls.borrow_mut().push((program.to_string(), args.to_vec()));
            // emulate curl -o writing a file when asked
            if self.write_download && program == "curl" {
                if let Some(pos) = args.iter().position(|a| a == "-o") {
                    if let Some(path) = args.get(pos + 1) {
                        let _ = std::fs::write(path, b"fake artifact");
                    }
                }
            }
            let mut q = self.replies.borrow_mut();
            if q.is_empty() {
                Ok(CmdOutput { status: 0, stdout: String::new(), stderr: String::new() })
            } else {
                q.remove(0)
            }
        }
        fn which(&self, program: &str) -> bool {
            self.tools.iter().any(|t| t == program)
        }
    }

    fn sample_json() -> &'static str {
        r###"{
          "url": "https://api.github.com/repos/x/y/releases/1",
          "html_url": "https://github.com/x/y/releases/tag/v1.2.0",
          "tag_name": "v1.2.0",
          "name": "GeneCraft 1.2.0 \"Nova\"",
          "body": "## Highlights\n- Feature A\n- Feature B\n",
          "published_at": "2026-12-01T10:00:00Z",
          "draft": false,
          "prerelease": false,
          "assets": [
            {"name": "genecraft_1.2.0-1_amd64.deb", "size": 12345678, "browser_download_url": "https://github.com/OWNER/GeneCraft/releases/download/v1.2.0/genecraft_1.2.0-1_amd64.deb", "uploader": {"login": "bot", "id": 1}},
            {"name": "genecraft-v1.2.0-macos-universal.dmg", "size": 23456789, "browser_download_url": "https://github.com/OWNER/GeneCraft/releases/download/v1.2.0/genecraft-v1.2.0-macos-universal.dmg"},
            {"name": "genecraft.exe", "size": 9000000, "browser_download_url": "https://github.com/OWNER/GeneCraft/releases/download/v1.2.0/genecraft.exe"},
            {"name": "genecraft-v1.2.0-windows-x64.zip", "size": 9100000, "browser_download_url": "https://github.com/OWNER/GeneCraft/releases/download/v1.2.0/genecraft-v1.2.0-windows-x64.zip"}
          ]
        }"###
    }

    #[test]
    fn version_ordering_follows_semver() {
        assert!(is_newer("v1.2.0", "1.1.0"));
        assert!(is_newer("1.10.0", "1.9.9"));
        assert!(is_newer("2.0", "1.9.9"));
        assert!(is_newer("1.1.1", "1.1.0"));
        assert!(!is_newer("v1.1.0", "1.1.0"));
        assert!(!is_newer("1.0.9", "1.1.0"));
        assert!(!is_newer("not-a-version", "1.1.0"));
        assert!(!is_newer("1.1.0", "garbage"));
        // pre-releases sort below the final release
        assert!(!is_newer("1.1.0-rc.1", "1.1.0"));
        assert!(is_newer("1.2.0", "1.2.0-rc.1"));
        assert!(is_newer("1.2.0-rc.2", "1.2.0-rc.1"));
        assert!(is_newer("1.2.0-rc.10", "1.2.0-rc.2"));
        assert!(is_newer("1.2.0-beta.1", "1.2.0-alpha.9"));
        assert!(is_newer("1.2.0-alpha.1", "1.2.0-alpha"));
        assert!(!is_newer("1.2.0-alpha", "1.2.0-alpha.1"));
        // numeric identifiers sort below alphanumeric ones
        assert!(is_newer("1.2.0-alpha", "1.2.0-1"));
        // build metadata is ignored
        assert!(!is_newer("1.2.0+build.7", "1.2.0"));
        assert_eq!(compare_versions("v1.2", "1.2.0"), Some(Ordering::Equal));
        assert_eq!(compare_versions("1.2.0.1", "1.2.0"), None);
    }

    #[test]
    fn json_parser_handles_escapes_unicode_and_errors() {
        let v = parse_json(r#"{"a": [1, -2.5, true, false, null], "b": "x\ny\"z\\\/\u0041\u00e9\ud83d\ude00", "c": {"d": 3}}"#).unwrap();
        assert_eq!(v.get("a").and_then(|a| a.as_arr()).map(|a| a.len()), Some(5));
        assert_eq!(v.get("b").and_then(|b| b.as_str()), Some("x\ny\"z\\/Aé😀"));
        assert_eq!(v.get("c").and_then(|c| c.get("d")).and_then(|d| d.as_u64()), Some(3));
        assert!(parse_json("{").is_err());
        assert!(parse_json("[1, 2").is_err());
        assert!(parse_json("{\"a\": }").is_err());
        assert!(parse_json("nope").is_err());
        assert!(parse_json("{} trailing").is_err());
    }

    #[test]
    fn parses_a_github_release_and_picks_assets_per_platform() {
        let rel = parse_release(sample_json()).unwrap();
        assert_eq!(rel.tag, "v1.2.0");
        assert_eq!(rel.version(), "1.2.0");
        assert_eq!(rel.name, "GeneCraft 1.2.0 \"Nova\"");
        assert!(rel.notes.contains("Feature A"));
        assert_eq!(rel.url, "https://github.com/x/y/releases/tag/v1.2.0");
        assert_eq!(rel.published_at, "2026-12-01T10:00:00Z");
        assert_eq!(rel.assets.len(), 4);
        assert_eq!(rel.assets[0].size, 12345678);
        assert!(rel.assets[0].url.ends_with(".deb"));
        let pick = |p| pick_asset(&rel.assets, p).map(|a| a.name.clone());
        assert_eq!(pick(Platform::Linux).as_deref(), Some("genecraft_1.2.0-1_amd64.deb"));
        assert_eq!(pick(Platform::MacOs).as_deref(), Some("genecraft-v1.2.0-macos-universal.dmg"));
        assert_eq!(pick(Platform::Windows).as_deref(), Some("genecraft.exe"));
        assert_eq!(pick(Platform::Other), None);
        // without the bare .exe, Windows falls back to the zip
        let no_exe: Vec<Asset> = rel.assets.iter().filter(|a| a.name != "genecraft.exe").cloned().collect();
        assert_eq!(pick_asset(&no_exe, Platform::Windows).map(|a| a.name.as_str()), Some("genecraft-v1.2.0-windows-x64.zip"));
        // empty asset list
        let none: Vec<Asset> = vec![];
        assert!(pick_asset(&none, Platform::Linux).is_none());
        // a bad release payload is rejected
        assert!(parse_release("{}").is_err());
        assert!(parse_release(r#"{"tag_name":"nightly"}"#).is_err());
        assert!(parse_release("not json").is_err());
    }

    #[test]
    fn evaluate_compares_and_selects() {
        let rel = parse_release(sample_json()).unwrap();
        let older = evaluate("1.1.0", rel.clone(), Platform::Linux);
        assert!(older.newer);
        assert!(older.asset.is_some());
        let same = evaluate("1.2.0", rel.clone(), Platform::MacOs);
        assert!(!same.newer);
        let other = evaluate("1.1.0", rel, Platform::Other);
        assert!(other.newer && other.asset.is_none());
    }

    #[test]
    fn urls_are_restricted_to_github() {
        assert!(url_allowed("https://github.com/OWNER/GeneCraft/releases/download/v1.2.0/genecraft.exe"));
        assert!(url_allowed("https://objects.githubusercontent.com/github-production-release-asset/1/2"));
        assert!(url_allowed("https://api.github.com/repos/x/y/releases"));
        assert!(!url_allowed("http://github.com/x/y"));
        assert!(!url_allowed("https://evil.example.com/genecraft.deb"));
        assert!(!url_allowed("https://github.com.evil.example/x"));
        assert!(!url_allowed("file:///etc/passwd"));
        assert!(!url_allowed(""));
        assert_eq!(safe_asset_filename("../../etc/passwd"), "passwd");
        assert_eq!(safe_asset_filename("genecraft-v1.2.0-macos-universal.dmg"), "genecraft-v1.2.0-macos-universal.dmg");
        assert_eq!(safe_asset_filename(".."), "genecraft-update.bin");
        assert_eq!(safe_asset_filename("a b;rm -rf.deb"), "abrm-rf.deb");
        assert_eq!(fmt_bytes(512), "512 B");
        assert_eq!(fmt_bytes(2048), "2 KB");
        assert_eq!(fmt_bytes(12_345_678), "11.8 MB");
    }

    #[test]
    fn check_latest_calls_curl_and_maps_errors() {
        let ok = FakeRunner::new(vec![CmdOutput { status: 0, stdout: sample_json().to_string(), stderr: String::new() }]);
        let rel = check_latest(&ok).unwrap();
        assert_eq!(rel.tag, "v1.2.0");
        let calls = ok.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "curl");
        assert!(calls[0].1.iter().any(|a| a == API_LATEST));
        assert!(calls[0].1.iter().any(|a| a == "-fsSL"));
        // offline
        let offline = FakeRunner::new(vec![CmdOutput { status: 6, stdout: String::new(), stderr: "curl: (6) Could not resolve host: api.github.com".into() }]);
        let err = check_latest(&offline).unwrap_err();
        assert!(err.contains("internet connection"), "unexpected error: {}", err);
        // not found
        let missing = FakeRunner::new(vec![CmdOutput { status: 22, stdout: String::new(), stderr: "curl: (22) The requested URL returned error: 404".into() }]);
        assert!(check_latest(&missing).unwrap_err().contains("no published release"));
        // generic failure
        let odd = FakeRunner::new(vec![CmdOutput { status: 7, stdout: String::new(), stderr: "something odd happened".into() }]);
        assert!(check_latest(&odd).unwrap_err().contains("something odd happened"));
        let garbage = FakeRunner::new(vec![CmdOutput { status: 0, stdout: "<html>oops</html>".into(), stderr: String::new() }]);
        assert!(check_latest(&garbage).is_err());
    }

    #[test]
    fn download_saves_the_asset_and_rejects_untrusted_urls() {
        let dir = std::env::temp_dir().join(format!("genecraft_upgrade_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let asset = Asset {
            name: "genecraft_1.2.0-1_amd64.deb".to_string(),
            url: "https://github.com/OWNER/GeneCraft/releases/download/v1.2.0/genecraft_1.2.0-1_amd64.deb".to_string(),
            size: b"fake artifact".len() as u64,
        };
        let runner = FakeRunner::new(vec![CmdOutput { status: 0, stdout: String::new(), stderr: String::new() }]);
        let path = download(&runner, &asset, &dir).unwrap();
        assert!(path.starts_with(&dir));
        assert_eq!(path.file_name().unwrap().to_string_lossy(), "genecraft_1.2.0-1_amd64.deb");
        assert_eq!(std::fs::read(&path).unwrap(), b"fake artifact");
        let calls = runner.calls();
        assert!(calls[0].1.iter().any(|a| a == "-fL"));
        assert!(calls[0].1.iter().any(|a| a == &asset.url));
        // a short non-empty download (the server closed the connection early) is not accepted:
        // the size the release API reports is checked and the broken file is removed
        let bigger = Asset { size: 5_000_000, ..asset.clone() };
        let short = FakeRunner::new(vec![CmdOutput { status: 0, stdout: String::new(), stderr: String::new() }]);
        let err = download(&short, &bigger, &dir).unwrap_err();
        assert!(err.contains("incomplete") && err.contains("13 bytes instead of 5000000"), "{}", err);
        assert!(!dir.join("genecraft_1.2.0-1_amd64.deb").exists(), "the short download must be cleaned up");
        // unknown size (0, as for assets uploaded before GitHub records sizes): only emptiness is checked
        let unknown = Asset { size: 0, ..asset.clone() };
        let runner2 = FakeRunner::new(vec![CmdOutput { status: 0, stdout: String::new(), stderr: String::new() }]);
        assert!(download(&runner2, &unknown, &dir).is_ok());
        // a failing curl leaves an error, not a path
        let failing = FakeRunner::new(vec![CmdOutput { status: 28, stdout: String::new(), stderr: "curl: (28) Operation timed out".into() }]);
        assert!(download(&failing, &asset, &dir).unwrap_err().contains("internet connection"));
        // untrusted URLs never reach curl
        let bad = Asset { name: "x.deb".into(), url: "https://example.com/x.deb".into(), size: 1 };
        let untouched = FakeRunner::new(vec![]);
        assert!(download(&untouched, &bad, &dir).unwrap_err().contains("untrusted"));
        assert!(untouched.calls().is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn install_plans_match_each_platform() {
        let deb = Path::new("/tmp/genecraft-updates/genecraft_1.2.0-1_amd64.deb");
        let exe = Path::new("/home/me/genecraft/Genecraft.exe");
        // Linux with pkexec → graphical install
        let plan = plan_install(Platform::Linux, deb, Path::new("/usr/bin/genecraft"), true).unwrap();
        assert_eq!(plan.method, InstallMethod::Deb);
        assert_eq!(
            plan.steps,
            vec![CommandSpec { program: "pkexec".into(), args: vec!["dpkg".into(), "-i".into(), deb.to_string_lossy().to_string()] }]
        );
        // Linux without pkexec → manual instructions only
        let plan = plan_install(Platform::Linux, deb, Path::new("/usr/bin/genecraft"), false).unwrap();
        assert_eq!(plan.method, InstallMethod::Manual);
        assert!(plan.steps.is_empty());
        assert!(plan.note.contains("sudo dpkg -i"));
        assert!(plan.note.contains("genecraft_1.2.0-1_amd64.deb"));
        // macOS → open the disk image
        let dmg = Path::new("/tmp/genecraft-updates/genecraft-v1.2.0-macos-universal.dmg");
        let plan = plan_install(Platform::MacOs, dmg, Path::new("/Applications/GeneCraft.app/Contents/MacOS/genecraft"), false).unwrap();
        assert_eq!(plan.method, InstallMethod::OpenDmg);
        assert_eq!(plan.steps[0].program, "open");
        assert!(plan.note.contains("Applications"));
        // Windows → a detached helper swaps the exe once the process has really exited, verifies
        // the copy, keeps a backup for rollback and relaunches GeneCraft
        let plan = plan_install(Platform::Windows, Path::new("C:\\Temp\\genecraft.exe"), exe, false).unwrap();
        assert_eq!(plan.method, InstallMethod::ExeSwap);
        assert_eq!(plan.steps[0].program, "powershell");
        // the launching command only starts a hidden helper and returns at once
        let launcher = &plan.steps[0].args[2];
        assert!(launcher.starts_with("Start-Process -FilePath 'powershell.exe' -WindowStyle Hidden"), "{}", launcher);
        assert!(launcher.contains("-EncodedCommand"));
        let script = decode_windows_helper(&plan);
        assert!(script.contains(&format!("Wait-Process -Id {} -Timeout 120", std::process::id())), "{}", script);
        assert!(script.contains("Copy-Item -LiteralPath 'C:\\Temp\\genecraft.exe'"), "{}", script);
        assert!(script.contains("Copy-Item -LiteralPath 'C:\\Temp\\genecraft.exe' -Destination $target -Force"));
        assert!(script.contains("Start-Process -FilePath '/home/me/genecraft/Genecraft.exe'"));
        // rollback: the old exe is copied aside first and restored when the copy check fails
        assert!(script.contains("$backup = '/home/me/genecraft/Genecraft.exe.old'"));
        assert!(script.contains("Copy-Item -LiteralPath $target -Destination $backup -Force"));
        assert!(script.contains("elseif (Test-Path -LiteralPath $backup) { Copy-Item -LiteralPath $backup -Destination $target -Force }"));
        assert!(script.contains("($t.Length -eq $n.Length)"));
        // no detached start: the helper must wait for the process to exit on its own
        assert!(!script.contains("Start-Sleep -Seconds 2"));
        // Windows zip → extract first
        let plan = plan_install(Platform::Windows, Path::new("C:\\Temp\\genecraft-v1.2.0-windows-x64.zip"), exe, false).unwrap();
        assert_eq!(plan.method, InstallMethod::ZipSwap);
        let script = decode_windows_helper(&plan);
        assert!(script.contains("Expand-Archive -LiteralPath 'C:\\Temp\\genecraft-v1.2.0-windows-x64.zip'"));
        assert!(script.contains("Join-Path"));
        // single quotes in paths are escaped for PowerShell
        let odd = plan_install(Platform::Windows, Path::new("C:\\it's\\genecraft.exe"), Path::new("C:\\O'Brien\\genecraft.exe"), false).unwrap();
        let script = decode_windows_helper(&odd);
        assert!(script.contains("'C:\\it''s\\genecraft.exe'"), "{}", script);
        assert!(script.contains("'C:\\O''Brien\\genecraft.exe'"), "{}", script);
        // wrong artifact types
        assert!(plan_install(Platform::Linux, Path::new("/tmp/x.dmg"), Path::new("/usr/bin/genecraft"), true).is_err());
        assert!(plan_install(Platform::MacOs, Path::new("/tmp/x.deb"), Path::new("/x"), false).is_err());
        assert!(plan_install(Platform::Windows, Path::new("C:\\x.tar.gz"), exe, false).is_err());
        assert!(plan_install(Platform::Other, deb, Path::new("/x"), false).is_err());
    }

    #[test]
    fn executing_a_plan_runs_steps_and_reports_failures() {
        let plan = InstallPlan {
            method: InstallMethod::Deb,
            steps: vec![CommandSpec { program: "pkexec".into(), args: vec!["dpkg".into(), "-i".into(), "/tmp/a.deb".into()] }],
            note: "Installed".into(),
        };
        let ok = FakeRunner::new(vec![CmdOutput { status: 0, stdout: String::new(), stderr: String::new() }]);
        assert_eq!(execute_plan(&ok, &plan).unwrap(), "Installed");
        assert_eq!(ok.calls()[0].0, "pkexec");
        let denied = FakeRunner::new(vec![CmdOutput { status: 126, stdout: String::new(), stderr: "Error executing command as another user: Request dismissed".into() }]);
        let err = execute_plan(&denied, &plan).unwrap_err();
        assert!(err.contains("pkexec failed") && err.contains("Request dismissed"), "unexpected: {}", err);
    }

    #[test]
    fn end_to_end_check_and_install_with_a_fake_system() {
        let dir = download_dir();
        let _ = std::fs::remove_dir_all(&dir);
        // 1) check
        let runner = FakeRunner::new(vec![CmdOutput { status: 0, stdout: sample_json().to_string(), stderr: String::new() }]).with_tools(&["pkexec"]);
        let mut check = run_check("1.1.0", Platform::Linux, &runner).unwrap();
        assert!(check.newer);
        assert_eq!(check.asset.as_ref().unwrap().name, "genecraft_1.2.0-1_amd64.deb");
        // the fake curl writes exactly "fake artifact"; the release API reports that true size
        check.asset.as_mut().unwrap().size = b"fake artifact".len() as u64;
        // 2) install: download (curl) then pkexec dpkg -i
        let runner = FakeRunner::new(vec![CmdOutput { status: 0, stdout: String::new(), stderr: String::new() }, CmdOutput { status: 0, stdout: String::new(), stderr: String::new() }]).with_tools(&["pkexec"]);
        let note = run_install(&check, Path::new("/usr/bin/genecraft"), &runner).unwrap();
        assert!(note.contains("upgraded"));
        let calls = runner.calls();
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[0].0, "curl");
        assert_eq!(calls[1].0, "pkexec");
        assert_eq!(calls[1].1[0], "dpkg");
        assert!(calls[1].1[2].ends_with("genecraft_1.2.0-1_amd64.deb"));
        assert!(Path::new(&calls[1].1[2]).is_file());
        // 3) without pkexec the artifact is only downloaded and instructions returned
        let runner = FakeRunner::new(vec![CmdOutput { status: 0, stdout: String::new(), stderr: String::new() }]);
        let note = run_install(&check, Path::new("/usr/bin/genecraft"), &runner).unwrap();
        assert!(note.contains("sudo dpkg -i"));
        assert_eq!(runner.calls().len(), 1);
        // 4) nothing to install for this platform
        let mut no_asset = check.clone();
        no_asset.asset = None;
        let runner = FakeRunner::new(vec![]);
        assert!(run_install(&no_asset, Path::new("/usr/bin/genecraft"), &runner).unwrap_err().contains("no installer"));
        assert!(runner.calls().is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
