//! Team web portal: a small built-in HTTP server that shares a folder of DNA files
//! with collaborators through the browser. Anyone who can reach the address can
//! browse the folder, inspect sequences/features/primers, download and upload files
//! and leave comments that the whole team sees.

use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream, UdpSocket};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub const INDEX_HTML: &str = include_str!("../assets/portal/index.html");
/// Largest upload accepted by the portal (32 MB).
pub const MAX_UPLOAD: usize = 32 * 1024 * 1024;
const ALLOWED_EXT: &[&str] = &["dna", "gb", "gbk", "gbff", "gp", "fasta", "fa", "fna", "faa", "ffn", "fas", "seq", "fst", "txt", "scf", "ab1", "fsa", "embl", "imgt", "pir", "fastq", "fq"];
const COMMENT_FILE: &str = ".portal_comments.tsv";
const MAX_ACTIVITY: usize = 60;

#[derive(Clone, Debug, PartialEq)]
pub struct FileEntry {
    pub name: String,
    pub size: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Comment {
    pub file: String,
    pub author: String,
    pub text: String,
    pub time: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Activity {
    pub who: String,
    pub what: String,
    pub time: String,
}

struct Shared {
    dir: PathBuf,
    comments: Mutex<Vec<Comment>>,
    activity: Mutex<VecDeque<Activity>>,
    requests: AtomicU64,
}

impl Shared {
    fn list_files(&self) -> Vec<FileEntry> {
        let mut v = Vec::new();
        if let Ok(rd) = std::fs::read_dir(&self.dir) {
            for e in rd.flatten() {
                let name = e.file_name().to_string_lossy().to_string();
                if name.starts_with('.') || !is_allowed_name(&name) {
                    continue;
                }
                let md = match e.metadata() {
                    Ok(m) if m.is_file() => m,
                    _ => continue,
                };
                v.push(FileEntry { name, size: md.len() });
            }
        }
        v.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()).then(a.name.cmp(&b.name)));
        v
    }

    fn log(&self, who: &str, what: String) {
        let who = clean_author(who);
        if let Ok(mut a) = self.activity.lock() {
            a.push_front(Activity { who, what, time: crate::sequtil::now_timestamp() });
            a.truncate(MAX_ACTIVITY);
        }
    }

    fn add_comment(&self, c: Comment) {
        if let Ok(mut list) = self.comments.lock() {
            list.push(c.clone());
        }
        append_comment(&self.dir, &c);
    }
}

/// Live portal server. Dropping it stops the server.
pub struct Portal {
    dir: PathBuf,
    port: u16,
    shared: Arc<Shared>,
    stop: Arc<AtomicBool>,
    join: Option<std::thread::JoinHandle<()>>,
}

impl Portal {
    /// Start serving `dir` on `port` (use 0 to pick a free port). Listens on all interfaces.
    pub fn start(dir: &Path, port: u16) -> Result<Portal, String> {
        std::fs::create_dir_all(dir).map_err(|e| format!("Cannot create shared folder {}: {}", dir.display(), e))?;
        let listener = TcpListener::bind(("0.0.0.0", port)).map_err(|e| format!("Cannot open port {}: {}", port, e))?;
        listener.set_nonblocking(true).map_err(|e| e.to_string())?;
        let actual = listener.local_addr().map_err(|e| e.to_string())?.port();
        let shared = Arc::new(Shared {
            dir: dir.to_path_buf(),
            comments: Mutex::new(load_comments(dir)),
            activity: Mutex::new(VecDeque::new()),
            requests: AtomicU64::new(0),
        });
        let stop = Arc::new(AtomicBool::new(false));
        let sh = shared.clone();
        let st = stop.clone();
        let join = std::thread::spawn(move || {
            while !st.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((stream, _)) => {
                        let sh2 = sh.clone();
                        std::thread::spawn(move || handle_conn(stream, sh2));
                    }
                    Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => std::thread::sleep(Duration::from_millis(20)),
                    Err(_) => std::thread::sleep(Duration::from_millis(40)),
                }
            }
        });
        Ok(Portal { dir: dir.to_path_buf(), port: actual, shared, stop, join: Some(join) })
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Addresses collaborators can use: the local one first, then the LAN one if known.
    pub fn urls(&self) -> Vec<String> {
        let mut v = vec![format!("http://127.0.0.1:{}", self.port)];
        if let Some(ip) = lan_ip() {
            let u = format!("http://{}:{}", ip, self.port);
            if !v.contains(&u) {
                v.push(u);
            }
        }
        v
    }

    pub fn requests(&self) -> u64 {
        self.shared.requests.load(Ordering::Relaxed)
    }

    pub fn file_count(&self) -> usize {
        self.shared.list_files().len()
    }

    pub fn comment_count(&self) -> usize {
        self.shared.comments.lock().map(|c| c.len()).unwrap_or(0)
    }

    /// Recent activity, newest first.
    pub fn activity(&self) -> Vec<Activity> {
        self.shared.activity.lock().map(|a| a.iter().cloned().collect()).unwrap_or_default()
    }

    pub fn stop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(j) = self.join.take() {
            let _ = j.join();
        }
    }
}

impl Drop for Portal {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Best-effort local network address of this machine (no packet is sent).
fn lan_ip() -> Option<std::net::IpAddr> {
    let sock = UdpSocket::bind("0.0.0.0:0").ok()?;
    sock.connect("8.8.8.8:80").ok()?;
    let ip = sock.local_addr().ok()?.ip();
    if ip.is_loopback() || ip.is_unspecified() {
        None
    } else {
        Some(ip)
    }
}

fn is_allowed_name(name: &str) -> bool {
    let ext = match name.rsplit_once('.') {
        Some((_, e)) => e.to_ascii_lowercase(),
        None => return false,
    };
    ALLOWED_EXT.contains(&ext.as_str())
}

/// Validate a client-supplied file name: plain file name, allowed extension, no path tricks.
pub fn sanitize_filename(raw: &str) -> Option<String> {
    let name = raw.trim();
    if name.is_empty() || name.len() > 120 || name.starts_with('.') || name.contains("..") || name.ends_with('.') || name.ends_with(' ') {
        return None;
    }
    if name.chars().any(|c| c == '/' || c == '\\' || c == '"' || c == ':' || c == '*' || c == '?' || c == '<' || c == '>' || c == '|' || (c as u32) < 0x20) {
        return None;
    }
    if !is_allowed_name(name) {
        return None;
    }
    Some(name.to_string())
}

fn clean_author(author: &str) -> String {
    let a: String = author.chars().filter(|c| !c.is_control()).collect();
    let a = a.trim();
    if a.is_empty() {
        "Guest".to_string()
    } else {
        a.chars().take(40).collect()
    }
}

// ---------------------------------------------------------------------
// Persistence of comments (tab-separated, escaped)
// ---------------------------------------------------------------------

fn esc_tsv(s: &str) -> String {
    s.replace('\\', "\\\\").replace('\t', "\\t").replace('\n', "\\n").replace('\r', "\\r")
}

fn unesc_tsv(s: &str) -> String {
    let mut o = String::new();
    let mut it = s.chars();
    while let Some(c) = it.next() {
        if c == '\\' {
            match it.next() {
                Some('t') => o.push('\t'),
                Some('n') => o.push('\n'),
                Some('r') => o.push('\r'),
                Some('\\') => o.push('\\'),
                Some(x) => {
                    o.push('\\');
                    o.push(x);
                }
                None => o.push('\\'),
            }
        } else {
            o.push(c);
        }
    }
    o
}

fn load_comments(dir: &Path) -> Vec<Comment> {
    let mut out = Vec::new();
    let Ok(text) = std::fs::read_to_string(dir.join(COMMENT_FILE)) else { return out };
    for line in text.lines() {
        let f: Vec<&str> = line.split('\t').collect();
        if f.len() < 4 {
            continue;
        }
        out.push(Comment { time: unesc_tsv(f[0]), author: unesc_tsv(f[1]), file: unesc_tsv(f[2]), text: unesc_tsv(f[3]) });
    }
    out
}

fn append_comment(dir: &Path, c: &Comment) {
    let line = format!("{}\t{}\t{}\t{}\n", esc_tsv(&c.time), esc_tsv(&c.author), esc_tsv(&c.file), esc_tsv(&c.text));
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(dir.join(COMMENT_FILE)) {
        let _ = f.write_all(line.as_bytes());
    }
}

// ---------------------------------------------------------------------
// JSON helpers
// ---------------------------------------------------------------------

fn json_escape(s: &str) -> String {
    let mut o = String::with_capacity(s.len() + 2);
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '\n' => o.push_str("\\n"),
            '\r' => o.push_str("\\r"),
            '\t' => o.push_str("\\t"),
            c if (c as u32) < 0x20 => o.push_str(&format!("\\u{:04x}", c as u32)),
            c => o.push(c),
        }
    }
    o
}

fn jstr(s: &str) -> String {
    format!("\"{}\"", json_escape(s))
}

fn state_json(shared: &Shared) -> String {
    let files = shared.list_files();
    let comments = shared.comments.lock().map(|c| c.clone()).unwrap_or_default();
    let activity = shared.activity.lock().map(|a| a.clone()).unwrap_or_default();
    let folder = shared.dir.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "Shared".to_string());
    let mut s = format!("{{\"folder\":{},\"files\":[", jstr(&folder));
    for (i, f) in files.iter().enumerate() {
        if i > 0 {
            s.push(',');
        }
        s.push_str(&format!("{{\"name\":{},\"size\":{}}}", jstr(&f.name), f.size));
    }
    s.push_str("],\"comments\":[");
    for (i, c) in comments.iter().enumerate() {
        if i > 0 {
            s.push(',');
        }
        s.push_str(&format!("{{\"file\":{},\"author\":{},\"text\":{},\"time\":{}}}", jstr(&c.file), jstr(&c.author), jstr(&c.text), jstr(&c.time)));
    }
    s.push_str("],\"activity\":[");
    for (i, a) in activity.iter().enumerate() {
        if i > 0 {
            s.push(',');
        }
        s.push_str(&format!("{{\"who\":{},\"what\":{},\"time\":{}}}", jstr(&a.who), jstr(&a.what), jstr(&a.time)));
    }
    s.push_str("]}");
    s
}

fn doc_json(name: &str, doc: &crate::model::DnaDoc) -> String {
    let mut s = format!(
        "{{\"name\":{},\"len\":{},\"circular\":{},\"gc\":{:.1},\"features\":[",
        jstr(name),
        doc.len(),
        doc.is_circular(),
        doc.gc_percent()
    );
    for (i, f) in doc.features.iter().enumerate() {
        if i > 0 {
            s.push(',');
        }
        let (st, en) = f.span();
        s.push_str(&format!(
            "{{\"name\":{},\"type\":{},\"start\":{},\"end\":{},\"length\":{},\"strand\":{},\"color\":{}}}",
            jstr(&f.name),
            jstr(&f.ftype),
            st + 1,
            en.max(st + 1),
            f.total_len().max(1),
            f.directionality,
            jstr(&f.color())
        ));
    }
    s.push_str("],\"primers\":[");
    for (i, p) in doc.primers.iter().enumerate() {
        if i > 0 {
            s.push(',');
        }
        s.push_str(&format!("{{\"name\":{},\"seq\":{},\"len\":{}}}", jstr(&p.name), jstr(&p.sequence), p.sequence.len()));
    }
    s.push_str("],\"sequence\":");
    s.push_str(&jstr(&String::from_utf8_lossy(&doc.seq)));
    s.push('}');
    s
}

// ---------------------------------------------------------------------
// HTTP plumbing
// ---------------------------------------------------------------------

fn pct_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    let hex = |c: u8| -> Option<u8> {
        match c {
            b'0'..=b'9' => Some(c - b'0'),
            b'a'..=b'f' => Some(c - b'a' + 10),
            b'A'..=b'F' => Some(c - b'A' + 10),
            _ => None,
        }
    };
    while i < b.len() {
        match b[i] {
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b'%' if i + 2 < b.len() => {
                if let (Some(x), Some(y)) = (hex(b[i + 1]), hex(b[i + 2])) {
                    out.push(x * 16 + y);
                    i += 3;
                } else {
                    out.push(b'%');
                    i += 1;
                }
            }
            c => {
                out.push(c);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).to_string()
}

fn parse_form(s: &str) -> Vec<(String, String)> {
    s.split('&')
        .filter(|p| !p.is_empty())
        .map(|p| match p.split_once('=') {
            Some((k, v)) => (pct_decode(k), pct_decode(v)),
            None => (pct_decode(p), String::new()),
        })
        .collect()
}

/// Percent-encode a file name for the RFC 5987 `filename*` parameter.
fn pct_encode(s: &str) -> String {
    let mut o = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            o.push(b as char);
        } else {
            o.push_str(&format!("%{:02X}", b));
        }
    }
    o
}

/// `Content-Disposition` for a download: an ASCII fallback plus the exact UTF-8 name
/// (browsers choke on raw non-ASCII header bytes, which broke downloads of non-ASCII .dna files).
fn content_disposition(name: &str) -> String {
    let mut ascii: String = name
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | ' ' | '(' | ')' | ',' | '+') { c } else { '_' })
        .collect();
    ascii = ascii.trim().trim_matches('.').to_string();
    if ascii.is_empty() {
        ascii = "download.bin".to_string();
    }
    format!("attachment; filename=\"{}\"; filename*=UTF-8''{}", ascii, pct_encode(name))
}

fn respond(stream: &mut TcpStream, status: u16, ctype: &str, body: &[u8], extra: &[(&str, String)]) {
    let reason = match status {
        200 => "OK",
        400 => "Bad Request",
        404 => "Not Found",
        405 => "Method Not Allowed",
        409 => "Conflict",
        413 => "Payload Too Large",
        422 => "Unprocessable Entity",
        500 => "Internal Server Error",
        _ => "OK",
    };
    let mut head = format!(
        "HTTP/1.1 {} {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nConnection: close\r\n",
        status,
        reason,
        ctype,
        body.len()
    );
    for (k, v) in extra {
        head.push_str(&format!("{}: {}\r\n", k, v));
    }
    head.push_str("\r\n");
    let _ = stream.write_all(head.as_bytes());
    let _ = stream.write_all(body);
    let _ = stream.flush();
}

fn respond_json(stream: &mut TcpStream, status: u16, body: &str) {
    respond(stream, status, "application/json; charset=utf-8", body.as_bytes(), &[]);
}

fn err_json(msg: &str) -> String {
    format!("{{\"error\":{}}}", jstr(msg))
}

fn handle_conn(mut stream: TcpStream, shared: Arc<Shared>) {
    // The listener is non-blocking. On macOS/BSD an accepted socket inherits that flag (Linux
    // does not), so the first read could fail with WouldBlock before the client's request has
    // arrived and the connection would close without a response. Make the stream blocking again
    // and rely on the read timeout for slow clients.
    let _ = stream.set_nonblocking(false);
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));
    shared.requests.fetch_add(1, Ordering::Relaxed);
    let Ok(clone) = stream.try_clone() else { return };
    let mut reader = BufReader::new(clone);
    let mut line = String::new();
    // a slow client may time out on the first read once; retry briefly before giving up
    let mut read_ok = false;
    for _ in 0..3 {
        match reader.read_line(&mut line) {
            Ok(0) => break,
            Ok(_) => {
                read_ok = true;
                break;
            }
            Err(ref e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => continue,
        }
    }
    if !read_ok {
        return;
    }
    let parts: Vec<String> = line.split_whitespace().map(|s| s.to_string()).collect();
    if parts.len() < 2 {
        return;
    }
    let method = parts[0].as_str();
    let target = parts[1].as_str();
    let mut content_length = 0usize;
    loop {
        let mut h = String::new();
        if reader.read_line(&mut h).unwrap_or(0) == 0 {
            break;
        }
        let t = h.trim();
        if t.is_empty() {
            break;
        }
        if let Some((k, v)) = t.split_once(':') {
            if k.eq_ignore_ascii_case("content-length") {
                content_length = v.trim().parse().unwrap_or(0);
            }
        }
    }
    if content_length > MAX_UPLOAD {
        respond_json(&mut stream, 413, &err_json("File is too large (max 32 MB)"));
        return;
    }
    let mut body = vec![0u8; content_length];
    if content_length > 0 && reader.read_exact(&mut body).is_err() {
        respond_json(&mut stream, 400, &err_json("Incomplete request body"));
        return;
    }
    drop(reader);

    let (path, query) = match target.split_once('?') {
        Some((p, q)) => (p, q),
        None => (target, ""),
    };
    let params = parse_form(query);
    let param = |k: &str| -> &str { params.iter().find(|(a, _)| a == k).map(|(_, b)| b.as_str()).unwrap_or("") };

    match (method, path) {
        ("GET", "/") | ("GET", "/index.html") => {
            respond(&mut stream, 200, "text/html; charset=utf-8", INDEX_HTML.as_bytes(), &[]);
        }
        ("GET", "/api/state") => {
            respond_json(&mut stream, 200, &state_json(&shared));
        }
        ("GET", "/api/doc") => {
            let name = param("name");
            let Some(safe) = sanitize_filename(name) else {
                respond_json(&mut stream, 400, &err_json("Invalid file name"));
                return;
            };
            let p = shared.dir.join(&safe);
            let Ok(bytes) = std::fs::read(&p) else {
                respond_json(&mut stream, 404, &err_json("File not found in the shared folder"));
                return;
            };
            match crate::io_seq::read_any(&bytes, &safe) {
                Ok(doc) => respond_json(&mut stream, 200, &doc_json(&safe, &doc)),
                Err(e) => respond_json(&mut stream, 422, &err_json(&format!("Could not read {}: {}", safe, e))),
            }
        }
        ("GET", "/api/download") => {
            let name = param("name");
            let Some(safe) = sanitize_filename(name) else {
                respond_json(&mut stream, 400, &err_json("Invalid file name"));
                return;
            };
            match std::fs::read(shared.dir.join(&safe)) {
                Ok(bytes) => {
                    respond(&mut stream, 200, "application/octet-stream", &bytes, &[("Content-Disposition", content_disposition(&safe))]);
                    let author = clean_author(param("author"));
                    if !author.is_empty() && author != "Guest" {
                        shared.log(&author, format!("downloaded {}", safe));
                    }
                }
                Err(_) => respond_json(&mut stream, 404, &err_json("File not found in the shared folder")),
            }
        }
        ("POST", "/api/comment") => {
            let form = parse_form(&String::from_utf8_lossy(&body));
            let get = |k: &str| form.iter().find(|(a, _)| a == k).map(|(_, b)| b.as_str()).unwrap_or("");
            let Some(safe) = sanitize_filename(get("name")) else {
                respond_json(&mut stream, 400, &err_json("Invalid file name"));
                return;
            };
            let text = get("text").trim().to_string();
            if text.is_empty() {
                respond_json(&mut stream, 400, &err_json("Comment text is empty"));
                return;
            }
            if text.chars().count() > 4000 {
                respond_json(&mut stream, 400, &err_json("Comment is too long (max 4000 characters)"));
                return;
            }
            if !shared.dir.join(&safe).is_file() {
                respond_json(&mut stream, 404, &err_json("File not found in the shared folder"));
                return;
            }
            let author = clean_author(get("author"));
            let c = Comment { file: safe.clone(), author: author.clone(), text: text.chars().take(4000).collect(), time: crate::sequtil::now_timestamp() };
            shared.add_comment(c);
            shared.log(&author, format!("commented on {}", safe));
            respond_json(&mut stream, 200, "{\"ok\":true}");
        }
        ("POST", "/api/upload") => {
            let Some(safe) = sanitize_filename(param("name")) else {
                respond_json(&mut stream, 400, &err_json("Unsupported file name or type (use .dna, .gb, .fasta, .scf, ...)"));
                return;
            };
            if body.is_empty() {
                respond_json(&mut stream, 400, &err_json("The uploaded file is empty"));
                return;
            }
            if let Err(e) = crate::io_seq::read_any(&body, &safe) {
                respond_json(&mut stream, 422, &err_json(&format!("Not a readable sequence file: {}", e)));
                return;
            }
            let dest = shared.dir.join(&safe);
            let overwrite = matches!(param("overwrite"), "1" | "true" | "yes");
            // Stage the data in a hidden temporary file next to the destination, then publish it
            // in one atomic step: a rename for an explicit overwrite, or a hard link for a new
            // file, which fails if the name was taken in the meantime. Two concurrent first
            // uploads of the same name therefore give one success, one conflict, and the file
            // on disk is always complete — never a half-written or interleaved mix.
            static UPLOAD_SEQ: AtomicU64 = AtomicU64::new(0);
            let n = UPLOAD_SEQ.fetch_add(1, Ordering::Relaxed);
            let tmp = shared.dir.join(format!(".upload-{}-{}.part", std::process::id(), n));
            if let Err(e) = std::fs::write(&tmp, &body) {
                let _ = std::fs::remove_file(&tmp);
                respond_json(&mut stream, 500, &err_json(&format!("Could not save the file: {}", e)));
                return;
            }
            let published: std::io::Result<bool> = if overwrite {
                let replaced = dest.is_file();
                std::fs::rename(&tmp, &dest).map(|_| replaced)
            } else {
                match std::fs::hard_link(&tmp, &dest) {
                    Ok(()) => Ok(false),
                    Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => Err(e),
                    Err(_) => {
                        // a filesystem without hard links: fall back to an exclusive create
                        match std::fs::OpenOptions::new().write(true).create_new(true).open(&dest) {
                            Ok(mut f) => match f.write_all(&body) {
                                Ok(()) => Ok(false),
                                Err(e) => {
                                    let _ = std::fs::remove_file(&dest);
                                    Err(e)
                                }
                            },
                            Err(e) => Err(e),
                        }
                    }
                }
            };
            let _ = std::fs::remove_file(&tmp);
            match published {
                Ok(replaced) => {
                    let author = clean_author(param("author"));
                    shared.log(&author, format!("{} {}", if replaced { "replaced" } else { "uploaded" }, safe));
                    respond_json(&mut stream, 200, &format!("{{\"ok\":true,\"name\":{},\"replaced\":{}}}", jstr(&safe), replaced));
                }
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                    respond_json(&mut stream, 409, &format!("{{\"error\":{},\"exists\":true}}", jstr(&format!("{} already exists in the shared folder", safe))));
                }
                Err(e) => {
                    respond_json(&mut stream, 500, &err_json(&format!("Could not save the file: {}", e)));
                }
            }
        }
        (_, p) if p.starts_with("/api/") => {
            respond_json(&mut stream, 404, &err_json("Unknown endpoint"));
        }
        _ => {
            respond(&mut stream, 405, "text/plain; charset=utf-8", b"Method not allowed", &[]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read as _;

    fn tmp_dir(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("genecraft_portal_{}_{}", tag, std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn request(port: u16, raw: &str) -> (u16, String) {
        let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
        s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        s.write_all(raw.as_bytes()).unwrap();
        let mut buf = Vec::new();
        s.read_to_end(&mut buf).unwrap();
        let text = String::from_utf8_lossy(&buf).to_string();
        let status = text.lines().next().and_then(|l| l.split_whitespace().nth(1)).and_then(|c| c.parse().ok()).unwrap_or(0);
        (status, text)
    }

    fn get(port: u16, path: &str) -> (u16, String) {
        request(port, &format!("GET {} HTTP/1.1\r\nHost: localhost\r\n\r\n", path))
    }

    fn post(port: u16, path: &str, ctype: &str, body: &[u8]) -> (u16, String) {
        let mut raw = format!("POST {} HTTP/1.1\r\nHost: localhost\r\nContent-Type: {}\r\nContent-Length: {}\r\n\r\n", path, ctype, body.len()).into_bytes();
        raw.extend_from_slice(body);
        let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
        s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        s.write_all(&raw).unwrap();
        let mut buf = Vec::new();
        s.read_to_end(&mut buf).unwrap();
        let text = String::from_utf8_lossy(&buf).to_string();
        let status = text.lines().next().and_then(|l| l.split_whitespace().nth(1)).and_then(|c| c.parse().ok()).unwrap_or(0);
        (status, text)
    }

    fn body_of(resp: &str) -> &str {
        resp.split_once("\r\n\r\n").map(|(_, b)| b).unwrap_or("")
    }

    #[test]
    fn serves_files_docs_uploads_and_comments() {
        let dir = tmp_dir("flow");
        std::fs::write(dir.join("demo.fasta"), b">demo test sequence\nATGGCCATTGTAATGGGCCGCTGAAAGGGTGCCCGATAG\n").unwrap();
        std::fs::write(dir.join("notes.md"), b"not a sequence").unwrap();
        let portal = Portal::start(&dir, 0).unwrap();
        let port = portal.port();
        assert!(port > 0);

        // index page
        let (st, page) = get(port, "/");
        assert_eq!(st, 200);
        assert!(page.contains("GeneCraft"));
        assert!(page.contains("Team Portal"));

        // state lists only sequence-like files
        let (st, state) = get(port, "/api/state");
        assert_eq!(st, 200);
        let sb = body_of(&state);
        assert!(sb.contains("\"folder\":\""));
        assert!(sb.contains("\"name\":\"demo.fasta\""));
        assert!(!sb.contains("notes.md"));
        assert!(sb.contains("\"files\":["));
        assert!(sb.contains("\"comments\":[]"));

        // document summary
        let (st, doc) = get(port, "/api/doc?name=demo.fasta");
        assert_eq!(st, 200);
        let db = body_of(&doc);
        assert!(db.contains("\"len\":39"), "doc body: {}", db);
        assert!(db.contains("ATGGCCATTGTAATGGGCCGCTGAAAGGGTGCCCGATAG"));
        assert!(db.contains("\"circular\":true") || db.contains("\"circular\":false"));

        // missing / traversal / unknown-extension files are rejected
        assert_eq!(get(port, "/api/doc?name=missing.dna").0, 404);
        assert_eq!(get(port, "/api/doc?name=..%2F..%2Fetc%2Fpasswd").0, 400);
        assert_eq!(get(port, "/api/doc?name=notes.md").0, 400);

        // comment round-trip + persistence on disk
        let (st, _) = post(port, "/api/comment", "application/x-www-form-urlencoded", b"name=demo.fasta&author=Alice&text=Looks+good%21+%3Cb%3E");
        assert_eq!(st, 200);
        let (_, state) = get(port, "/api/state");
        let sb = body_of(&state);
        assert!(sb.contains("\"author\":\"Alice\""));
        assert!(sb.contains("Looks good! <b>"));
        assert!(sb.contains("commented on demo.fasta"));
        // comment for an empty text is refused
        assert_eq!(post(port, "/api/comment", "application/x-www-form-urlencoded", b"name=demo.fasta&author=Alice&text=").0, 400);

        // upload of a valid FASTA succeeds and shows up in the folder
        let (st, up) = post(port, "/api/upload?name=new.fasta&author=Bob", "application/octet-stream", b">new\nATGCCCGGGTTTAAA\n");
        assert_eq!(st, 200, "upload response: {}", up);
        assert!(body_of(&up).contains("\"name\":\"new.fasta\""));
        assert!(body_of(&up).contains("\"replaced\":false"));
        assert!(tmp_dir_exists(&dir.join("new.fasta")));
        let (_, state) = get(port, "/api/state");
        assert!(body_of(&state).contains("\"name\":\"new.fasta\""));
        assert!(body_of(&state).contains("uploaded new.fasta"));

        // a second upload with the same name is refused unless overwrite is asked for
        let (st, dup) = post(port, "/api/upload?name=new.fasta&author=Bob", "application/octet-stream", b">other\nACGTACGT\n");
        assert_eq!(st, 409, "duplicate upload should conflict: {}", dup);
        assert!(body_of(&dup).contains("\"exists\":true"));
        assert!(std::fs::read(&dir.join("new.fasta")).unwrap().starts_with(b">new"));
        let (st, up2) = post(port, "/api/upload?name=new.fasta&author=Bob&overwrite=1", "application/octet-stream", b">other\nACGTACGT\n");
        assert_eq!(st, 200, "overwrite upload: {}", up2);
        assert!(body_of(&up2).contains("\"replaced\":true"));
        assert!(std::fs::read(&dir.join("new.fasta")).unwrap().starts_with(b">other"));
        assert!(portal.activity().iter().any(|a| a.what == "replaced new.fasta"));

        // bad uploads are refused and never written
        assert_eq!(post(port, "/api/upload?name=evil.exe", "application/octet-stream", b"MZ").0, 400);
        assert_eq!(post(port, "/api/upload?name=..%2Fescape.fasta", "application/octet-stream", b">x\nACGT\n").0, 400);
        assert_eq!(post(port, "/api/upload?name=junk.fasta", "application/octet-stream", b"\x00\x01\x02\x03").0, 422);
        assert!(!dir.parent().unwrap().join("escape.fasta").exists());
        assert!(!dir.join("junk.fasta").exists());

        // download returns the original bytes
        let (st, dl) = get(port, "/api/download?name=demo.fasta");
        assert_eq!(st, 200);
        assert!(dl.contains("Content-Disposition: attachment; filename=\"demo.fasta\""));
        assert!(body_of(&dl).starts_with(">demo test sequence"));

        // activity is newest first
        let act = portal.activity();
        assert!(act.len() >= 2);
        assert_eq!(act[0].who, "Bob");
        assert!(act[0].what.contains("replaced new.fasta"), "newest activity: {:?}", act[0]);
        assert!(act.iter().any(|a| a.what == "uploaded new.fasta"));
        assert!(portal.requests() >= 8);
        assert_eq!(portal.file_count(), 2);
        assert_eq!(portal.comment_count(), 1);

        drop(portal);
        // a fresh portal on the same folder reloads the comments from disk
        let portal2 = Portal::start(&dir, 0).unwrap();
        let (_, state) = get(portal2.port(), "/api/state");
        assert!(body_of(&state).contains("Looks good! <b>"));
        drop(portal2);
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn tmp_dir_exists(p: &Path) -> bool {
        p.is_file()
    }

    #[test]
    fn escapes_json_and_form_decoding() {
        assert_eq!(json_escape("a\"b\\c\nd"), "a\\\"b\\\\c\\nd");
        assert_eq!(pct_decode("a+b%20c%2F%ZZ"), "a b c/%ZZ");
        assert_eq!(parse_form("name=x.dna&text=hi+there"), vec![("name".to_string(), "x.dna".to_string()), ("text".to_string(), "hi there".to_string())]);
        assert_eq!(sanitize_filename("../x.dna"), None);
        assert_eq!(sanitize_filename(".hidden.dna"), None);
        assert_eq!(sanitize_filename("my seq (1).dna").as_deref(), Some("my seq (1).dna"));
        assert_eq!(sanitize_filename("bad\".dna"), None);
        assert_eq!(sanitize_filename("trailing..dna"), None);
        assert_eq!(sanitize_filename("trailing.dna."), None);
        assert_eq!(clean_author("   "), "Guest");
        assert_eq!(clean_author("Alice\n"), "Alice");
    }

    #[test]
    fn concurrent_uploads_of_one_name_yield_one_winner_and_no_partial_file() {
        let dir = tmp_dir("race");
        let portal = Portal::start(&dir, 0).unwrap();
        let port = portal.port();
        // A tiny sequence pair; each body is a valid FASTA record, large enough that writing it
        // is not a single instant operation.
        let body_a = format!(">first\n{}\n", "ATGGCCATTGTAATGGGCCGCTGAAAGGGTGCCCGATAG".repeat(40));
        let body_b = format!(">second\n{}\n", "GCTAGCTAGCTAGCTAGCTAGCTAGCTAGCTAGCTAGCTA".repeat(40));
        let mut handles = Vec::new();
        for i in 0..8 {
            let body = if i % 2 == 0 { body_a.clone() } else { body_b.clone() };
            handles.push(std::thread::spawn(move || {
                post(port, "/api/upload?name=race.fasta&author=Racer", "application/octet-stream", body.as_bytes()).0
            }));
        }
        let mut ok = 0;
        let mut conflict = 0;
        for h in handles {
            match h.join().unwrap() {
                200 => ok += 1,
                409 => conflict += 1,
                other => panic!("unexpected upload status {}", other),
            }
        }
        assert_eq!((ok, conflict), (1, 7), "exactly one first upload may win");
        // the file on disk is one complete record, never a mix or a partial write
        let on_disk = std::fs::read_to_string(dir.join("race.fasta")).unwrap();
        assert!(on_disk == body_a || on_disk == body_b, "file is not one intact upload ({} bytes)", on_disk.len());
        // no staging files are left behind, and the portal lists exactly the one file
        let leftovers: Vec<String> = std::fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().to_string())
            .filter(|n| n.ends_with(".part") || n.starts_with('.'))
            .collect();
        assert!(leftovers.is_empty(), "staging leftovers: {:?}", leftovers);
        let (_, state) = get(port, "/api/state");
        assert_eq!(body_of(&state).matches("\"name\":\"race.fasta\"").count(), 1);
        drop(portal);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn download_headers_and_unicode_dna_names_work() {
        let dir = tmp_dir("unicode");
        // a FASTA file with a non-ASCII name: the header must stay ASCII-safe and carry filename*
        std::fs::write(dir.join("质粒 A.fasta"), b">p\nATGGCC\n").unwrap();
        let portal = Portal::start(&dir, 0).unwrap();
        let port = portal.port();
        let (_, state) = get(port, "/api/state");
        assert!(body_of(&state).contains("质粒 A.fasta"));
        let (st, resp) = get(port, &format!("/api/download?name={}", pct_encode("质粒 A.fasta")));
        assert_eq!(st, 200);
        let head = resp.split_once("\r\n\r\n").map(|(h, _)| h).unwrap_or("");
        assert!(head.is_ascii(), "response headers must be ASCII: {}", head);
        assert!(head.contains("Content-Disposition: attachment; filename=\"__ A.fasta\"; filename*=UTF-8''%E8%B4%A8%E7%B2%92%20A.fasta"), "header: {}", head);
        assert!(body_of(&resp).starts_with(">p"));
        // the document endpoint resolves the same percent-encoded name
        let (st, doc) = get(port, &format!("/api/doc?name={}", pct_encode("质粒 A.fasta")));
        assert_eq!(st, 200);
        assert!(body_of(&doc).contains("ATGGCC"));
        drop(portal);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
