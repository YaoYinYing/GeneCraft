//! Primer order sheets in Excel `.xlsx` format, driven by user-defined templates.
//!
//! A template is any `.xlsx` workbook whose first worksheet has a row with named placeholders
//! such as `{{id}}`, `{{primer_name}}`, `{{primer_seq}}`, `{{length}}`, `{{tm}}`, `{{gc}}`,
//! `{{description}}`, `{{date_added}}` or `{{template}}`. The placeholder row is repeated once
//! per chosen primer with the placeholders filled in; every other row is kept as it is. When no
//! template is registered a built-in order sheet is generated.
//!
//! XLSX is a ZIP archive of XML parts, so this module contains a small ZIP reader/writer
//! (`flate2` deflate + `crc32fast`) and just enough SpreadsheetML handling to fill a sheet.

use std::io::{Read, Write};
use std::path::Path;

pub const PLACEHOLDERS: &[&str] = &["id", "primer_name", "primer_seq", "length", "tm", "gc", "description", "date_added", "template"];

/// One primer row for an order sheet.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct OrderPrimer {
    pub id: String,
    pub name: String,
    pub seq: String,
    pub length: usize,
    pub tm: f64,
    pub gc: f64,
    pub description: String,
    pub date_added: String,
    pub template: String,
}

impl OrderPrimer {
    /// Value of a named placeholder.
    pub fn placeholder(&self, key: &str) -> Option<String> {
        match key {
            "id" => Some(self.id.clone()),
            "primer_name" => Some(self.name.clone()),
            "primer_seq" => Some(self.seq.clone()),
            "length" => Some(self.length.to_string()),
            "tm" => Some(format!("{:.1}", self.tm)),
            "gc" => Some(format!("{:.1}", self.gc)),
            "description" => Some(self.description.clone()),
            "date_added" => Some(self.date_added.clone()),
            "template" => Some(self.template.clone()),
            _ => None,
        }
    }
}

// ---------------------------------------------------------------------
// Minimal ZIP archive support
// ---------------------------------------------------------------------

fn crc32(data: &[u8]) -> u32 {
    crc32fast::hash(data)
}

fn u16le(b: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([b[at], b[at + 1]])
}
fn u32le(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}

fn zip_read(bytes: &[u8]) -> Result<Vec<(String, Vec<u8>)>, String> {
    if bytes.len() < 22 {
        return Err("The file is too small to be an .xlsx workbook.".to_string());
    }
    // locate the end-of-central-directory record
    let mut eocd = None;
    let min = bytes.len().saturating_sub(22 + 65535);
    let mut i = bytes.len() - 22;
    loop {
        if &bytes[i..i + 4] == b"PK\x05\x06" {
            eocd = Some(i);
            break;
        }
        if i == min {
            break;
        }
        i -= 1;
    }
    let e = eocd.ok_or_else(|| "Not a valid .xlsx workbook (ZIP end record not found).".to_string())?;
    let count = u16le(bytes, e + 10) as usize;
    let cd_off = u32le(bytes, e + 16) as usize;
    let mut out: Vec<(String, Vec<u8>)> = Vec::new();
    let mut p = cd_off;
    for _ in 0..count {
        if p + 46 > bytes.len() || &bytes[p..p + 4] != b"PK\x01\x02" {
            return Err("Not a valid .xlsx workbook (damaged ZIP directory).".to_string());
        }
        let method = u16le(bytes, p + 10);
        let csize = u32le(bytes, p + 20) as usize;
        let usize_ = u32le(bytes, p + 24) as usize;
        let nlen = u16le(bytes, p + 28) as usize;
        let elen = u16le(bytes, p + 30) as usize;
        let clen = u16le(bytes, p + 32) as usize;
        let loff = u32le(bytes, p + 42) as usize;
        let name = String::from_utf8_lossy(&bytes[p + 46..p + 46 + nlen]).to_string();
        p += 46 + nlen + elen + clen;
        if loff + 30 > bytes.len() || &bytes[loff..loff + 4] != b"PK\x03\x04" {
            return Err(format!("Damaged ZIP entry: {}", name));
        }
        let lnlen = u16le(bytes, loff + 26) as usize;
        let lelen = u16le(bytes, loff + 28) as usize;
        let d0 = loff + 30 + lnlen + lelen;
        if d0 + csize > bytes.len() {
            return Err(format!("Truncated ZIP entry: {}", name));
        }
        let raw = &bytes[d0..d0 + csize];
        let data = match method {
            0 => raw.to_vec(),
            8 => {
                let mut v = Vec::with_capacity(usize_);
                flate2::read::DeflateDecoder::new(raw).read_to_end(&mut v).map_err(|e| format!("Could not decompress {}: {}", name, e))?;
                v
            }
            m => return Err(format!("Unsupported ZIP compression method {} in {}", m, name)),
        };
        out.push((name, data));
    }
    Ok(out)
}

fn zip_write(entries: &[(String, Vec<u8>)]) -> Vec<u8> {
    let mut out: Vec<u8> = Vec::new();
    let mut central: Vec<u8> = Vec::new();
    for (name, data) in entries {
        let crc = crc32(data);
        let mut enc = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::new(6));
        let _ = enc.write_all(data);
        let comp = enc.finish().unwrap_or_default();
        let (method, body): (u16, &[u8]) = if comp.len() < data.len() { (8, &comp) } else { (0, data) };
        let offset = out.len() as u32;
        let nb = name.as_bytes();
        // local file header
        out.extend_from_slice(b"PK\x03\x04");
        out.extend_from_slice(&20u16.to_le_bytes());
        out.extend_from_slice(&0x0800u16.to_le_bytes()); // UTF-8 names
        out.extend_from_slice(&method.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes()); // time
        out.extend_from_slice(&0x0021u16.to_le_bytes()); // date 1980-01-01
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&(body.len() as u32).to_le_bytes());
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend_from_slice(&(nb.len() as u16).to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(nb);
        out.extend_from_slice(body);
        // central directory entry
        central.extend_from_slice(b"PK\x01\x02");
        central.extend_from_slice(&20u16.to_le_bytes()); // made by
        central.extend_from_slice(&20u16.to_le_bytes()); // needed
        central.extend_from_slice(&0x0800u16.to_le_bytes());
        central.extend_from_slice(&method.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0x0021u16.to_le_bytes());
        central.extend_from_slice(&crc.to_le_bytes());
        central.extend_from_slice(&(body.len() as u32).to_le_bytes());
        central.extend_from_slice(&(data.len() as u32).to_le_bytes());
        central.extend_from_slice(&(nb.len() as u16).to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes()); // extra
        central.extend_from_slice(&0u16.to_le_bytes()); // comment
        central.extend_from_slice(&0u16.to_le_bytes()); // disk
        central.extend_from_slice(&0u16.to_le_bytes()); // internal attrs
        central.extend_from_slice(&0u32.to_le_bytes()); // external attrs
        central.extend_from_slice(&offset.to_le_bytes());
        central.extend_from_slice(nb);
    }
    let cd_off = out.len() as u32;
    let cd_size = central.len() as u32;
    out.extend_from_slice(&central);
    out.extend_from_slice(b"PK\x05\x06");
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    out.extend_from_slice(&cd_size.to_le_bytes());
    out.extend_from_slice(&cd_off.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out
}

/// Pack named parts into a ZIP archive (deflate or stored, whichever is smaller). Used for the
/// `.xlsx` order sheets and the `.docx` protocol reports.
pub(crate) fn zip_pack(entries: &[(String, Vec<u8>)]) -> Vec<u8> {
    zip_write(entries)
}

/// Unpack a ZIP archive into `(name, bytes)` pairs (tests, previews).
pub(crate) fn zip_unpack(bytes: &[u8]) -> Result<Vec<(String, Vec<u8>)>, String> {
    zip_read(bytes)
}

// ---------------------------------------------------------------------
// XML helpers
// ---------------------------------------------------------------------

pub fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

fn xml_unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let Some(j) = rest.find(';') else { break };
        let ent = &rest[1..j];
        let ch = match ent {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            _ if ent.starts_with("#x") || ent.starts_with("#X") => u32::from_str_radix(&ent[2..], 16).ok().and_then(char::from_u32),
            _ if ent.starts_with('#') => ent[1..].parse::<u32>().ok().and_then(char::from_u32),
            _ => None,
        };
        match ch {
            Some(c) => {
                out.push(c);
                rest = &rest[j + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// Text runs inside an XML fragment: concatenation of all `<t ...>…</t>` elements.
fn t_texts(frag: &str) -> String {
    let mut out = String::new();
    let mut i = 0;
    while let Some(a) = frag[i..].find("<t") {
        let a = i + a;
        let after = a + 2;
        // must be <t> or <t ...> (not <tab> etc.)
        let ok = frag[after..].starts_with('>') || frag[after..].starts_with(' ') || frag[after..].starts_with('/');
        if !ok {
            i = after;
            continue;
        }
        let Some(gt) = frag[after..].find('>') else { break };
        let gt = after + gt;
        if frag[..gt].ends_with('/') {
            i = gt + 1;
            continue;
        }
        let Some(end) = frag[gt..].find("</t>") else { break };
        out.push_str(&xml_unescape(&frag[gt + 1..gt + end]));
        i = gt + end + 4;
    }
    out
}

/// Shared strings of a workbook (`xl/sharedStrings.xml`): one entry per `<si>`.
fn parse_shared_strings(xml: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut i = 0;
    while let Some(a) = xml[i..].find("<si>") {
        let a = i + a + 4;
        let Some(b) = xml[a..].find("</si>") else { break };
        out.push(t_texts(&xml[a..a + b]));
        i = a + b + 5;
    }
    // <si ...> with attributes is unusual but possible
    if out.is_empty() {
        let mut i = 0;
        while let Some(a) = xml[i..].find("<si ") {
            let a = i + a;
            let Some(gt) = xml[a..].find('>') else { break };
            let start = a + gt + 1;
            let Some(b) = xml[start..].find("</si>") else { break };
            out.push(t_texts(&xml[start..start + b]));
            i = start + b + 5;
        }
    }
    out
}

/// Expand `{{name}}` / `{{ name }}` placeholders inside a cell's text for one primer. Unknown
/// placeholders are left untouched.
pub fn expand_placeholders(text: &str, p: &OrderPrimer) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(i) = rest.find("{{") {
        out.push_str(&rest[..i]);
        let after = &rest[i + 2..];
        if let Some(j) = after.find("}}") {
            let key = after[..j].trim();
            match p.placeholder(key) {
                Some(v) => out.push_str(&v),
                None => {
                    out.push_str("{{");
                    out.push_str(&after[..j]);
                    out.push_str("}}");
                }
            }
            rest = &after[j + 2..];
        } else {
            out.push_str("{{");
            rest = after;
        }
    }
    out.push_str(rest);
    out
}

/// Names of the placeholders used in a text (lower-cased, without braces).
pub fn placeholders_in(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(i) = rest.find("{{") {
        let after = &rest[i + 2..];
        if let Some(j) = after.find("}}") {
            let key = after[..j].trim().to_ascii_lowercase();
            if !key.is_empty() && !out.contains(&key) {
                out.push(key);
            }
            rest = &after[j + 2..];
        } else {
            break;
        }
    }
    out
}

fn col_letters(cell_ref: &str) -> String {
    cell_ref.chars().take_while(|c| c.is_ascii_alphabetic()).collect()
}

fn col_index(letters: &str) -> usize {
    let mut n = 0usize;
    for c in letters.chars() {
        n = n * 26 + (c.to_ascii_uppercase() as usize - 'A' as usize + 1);
    }
    n.max(1)
}

fn col_name(mut idx: usize) -> String {
    let mut s = Vec::new();
    while idx > 0 {
        let r = (idx - 1) % 26;
        s.push((b'A' + r as u8) as char);
        idx = (idx - 1) / 26;
    }
    s.iter().rev().collect()
}

/// Attribute value `key="…"` inside a start tag.
fn attr(tag: &str, key: &str) -> Option<String> {
    let pat = format!("{}=\"", key);
    let i = tag.find(&pat)? + pat.len();
    let j = tag[i..].find('"')? + i;
    Some(tag[i..j].to_string())
}

fn set_ref(tag: &str, new_ref: &str) -> String {
    // replace r="..." inside a tag
    if let Some(i) = tag.find(" r=\"") {
        let start = i + 4;
        if let Some(j) = tag[start..].find('"') {
            let mut s = String::new();
            s.push_str(&tag[..start]);
            s.push_str(new_ref);
            s.push_str(&tag[start + j..]);
            return s;
        }
    }
    tag.to_string()
}

/// Text of one `<c …>…</c>` cell (or None when it holds no value).
fn cell_text(cell: &str, shared: &[String]) -> Option<String> {
    let gt = cell.find('>')?;
    let tag = &cell[..gt];
    let t = attr(tag, "t").unwrap_or_default();
    let inner = &cell[gt + 1..cell.rfind("</c>").unwrap_or(cell.len())];
    let v = if let Some(a) = inner.find("<v>") {
        let a = a + 3;
        let b = inner[a..].find("</v>").map(|x| a + x).unwrap_or(inner.len());
        Some(xml_unescape(&inner[a..b]))
    } else {
        None
    };
    match t.as_str() {
        "s" => v.and_then(|i| i.trim().parse::<usize>().ok()).and_then(|i| shared.get(i).cloned()),
        "inlineStr" => Some(t_texts(inner)),
        _ => v,
    }
}

/// Rewrite the cells of one `<row …>…</row>` block for a given row number and (optionally) one
/// primer. Cells whose text does not change keep their original XML (only the row number moves).
fn rewrite_row(row_xml: &str, new_row: u32, primer: Option<&OrderPrimer>, shared: &[String]) -> String {
    let gt = match row_xml.find('>') {
        Some(g) => g,
        None => return row_xml.to_string(),
    };
    let mut out = String::new();
    let tag = &row_xml[..gt];
    let tag_new = set_ref(&tag.replacen("<row", "<row", 1), "") // placeholder, fixed below
        ;
    let _ = tag_new;
    // row tag: replace r="N"
    let row_tag = if let Some(i) = tag.find(" r=\"") {
        let s = i + 4;
        let j = tag[s..].find('"').unwrap_or(0);
        format!("{}{}{}", &tag[..s], new_row, &tag[s + j..])
    } else {
        format!("{} r=\"{}\"", tag, new_row)
    };
    out.push_str(&row_tag);
    out.push('>');
    let body = &row_xml[gt + 1..];
    let body = body.strip_suffix("</row>").unwrap_or(body);
    let mut i = 0usize;
    let mut next_col = 1usize;
    while i < body.len() {
        let Some(a) = body[i..].find("<c") else {
            out.push_str(&body[i..]);
            break;
        };
        let a = i + a;
        let after = a + 2;
        // only <c> / <c …> elements
        let ok = body[after..].starts_with('>') || body[after..].starts_with(' ') || body[after..].starts_with('/');
        out.push_str(&body[i..a]);
        if !ok {
            out.push_str("<c");
            i = after;
            continue;
        }
        let self_closing = body[after..].find('>').map(|g| body[..after + g].ends_with('/')).unwrap_or(false);
        let end = if self_closing {
            after + body[after..].find('>').unwrap() + 1
        } else {
            match body[after..].find("</c>") {
                Some(e) => after + e + 4,
                None => body.len(),
            }
        };
        let cell = &body[a..end];
        let cgt = cell.find('>').unwrap_or(cell.len());
        let ctag = &cell[..cgt];
        let letters = attr(ctag, "r").map(|r| col_letters(&r)).filter(|l| !l.is_empty()).unwrap_or_else(|| col_name(next_col));
        next_col = col_index(&letters) + 1;
        let old_row = attr(ctag, "r").map(|r| r.chars().skip_while(|c| c.is_alphabetic()).collect::<String>()).unwrap_or_default();
        let new_ref = format!("{}{}", letters, new_row);
        match primer {
            None => {
                // just move the cell reference to the new row (if the row moved)
                if old_row != new_row.to_string() {
                    let mut c2 = set_ref(ctag, &new_ref);
                    if let Some(g) = c2.find('>') {
                        // nothing else to change
                        let _ = g;
                    }
                    let _ = &mut c2;
                    out.push_str(&c2);
                    out.push_str(&cell[cgt..]);
                } else {
                    out.push_str(cell);
                }
            }
            Some(p) => {
                let text = cell_text(cell, shared);
                let new_text = text.as_deref().map(|t| expand_placeholders(t, p));
                let changed = new_text.as_deref() != text.as_deref();
                if !changed && old_row == new_row.to_string() {
                    out.push_str(cell);
                } else if !changed {
                    out.push_str(&set_ref(ctag, &new_ref));
                    out.push_str(&cell[cgt..]);
                } else {
                    // rewrite as an inline string, keeping the style index
                    let s_attr = attr(ctag, "s").map(|s| format!(" s=\"{}\"", s)).unwrap_or_default();
                    out.push_str(&format!(
                        "<c r=\"{}\"{} t=\"inlineStr\"><is><t xml:space=\"preserve\">{}</t></is></c>",
                        new_ref,
                        s_attr,
                        xml_escape(new_text.as_deref().unwrap_or(""))
                    ));
                }
            }
        }
        i = end;
    }
    out.push_str("</row>");
    out
}

/// Fill the worksheet XML with the primer rows. The first row containing a `{{placeholder}}`
/// is repeated once per primer; other rows are kept. Rows are renumbered when the sheet grows.
pub fn fill_sheet(sheet_xml: &str, shared: &[String], rows: &[OrderPrimer]) -> Result<String, String> {
    // collect <row> blocks
    let mut blocks: Vec<(usize, usize, u32)> = Vec::new();
    let mut i = 0usize;
    while let Some(a) = sheet_xml[i..].find("<row") {
        let a = i + a;
        let after = a + 4;
        let ok = sheet_xml[after..].starts_with('>') || sheet_xml[after..].starts_with(' ') || sheet_xml[after..].starts_with('/');
        if !ok {
            i = after;
            continue;
        }
        let gt = match sheet_xml[after..].find('>') {
            Some(g) => after + g,
            None => break,
        };
        if sheet_xml[..gt].ends_with('/') {
            i = gt + 1;
            continue;
        }
        let end = match sheet_xml[gt..].find("</row>") {
            Some(e) => gt + e + 6,
            None => break,
        };
        let rnum = attr(&sheet_xml[a..gt], "r").and_then(|r| r.parse::<u32>().ok()).unwrap_or((blocks.len() as u32) + 1);
        blocks.push((a, end, rnum));
        i = end;
    }
    // which block repeats? (cell texts may live in sharedStrings.xml, so resolve them)
    let mut repeat_idx: Option<usize> = None;
    for (bi, &(a, b, _)) in blocks.iter().enumerate() {
        let block = &sheet_xml[a..b];
        let mut texts = vec![block.to_string()];
        let mut j = 0usize;
        while let Some(ca) = block[j..].find("<c") {
            let ca = j + ca;
            let after = ca + 2;
            let ok = block[after..].starts_with('>') || block[after..].starts_with(' ');
            if !ok {
                j = after;
                continue;
            }
            let Some(cgt) = block[after..].find('>') else { break };
            let cgt = after + cgt;
            if block[..cgt].ends_with('/') {
                j = cgt + 1;
                continue;
            }
            let Some(cend) = block[cgt..].find("</c>") else { break };
            if let Some(t) = cell_text(&block[ca..cgt + cend + 4], shared) {
                texts.push(t);
            }
            j = cgt + cend + 4;
        }
        if texts.iter().any(|t| placeholders_in(t).iter().any(|k| PLACEHOLDERS.contains(&k.as_str()))) {
            repeat_idx = Some(bi);
            break;
        }
    }
    let Some(ri) = repeat_idx else {
        return Err("The template has no placeholder row — put placeholders such as {{primer_name}} and {{primer_seq}} into the cells of one row.".to_string());
    };
    let extra = rows.len().saturating_sub(1) as i64;
    let mut out = String::with_capacity(sheet_xml.len() + rows.len() * 200);
    let (ra, rb, rrow) = blocks[ri];
    // text before the repeating row: unchanged (rows before keep their numbers)
    out.push_str(&sheet_xml[..ra]);
    // we must render blocks before ri unchanged
    let mut cursor = 0usize;
    let _ = cursor;
    // rebuild: find the start of the first row block to keep ordering
    // easy approach: iterate blocks
    out.clear();
    let mut last = 0usize;
    for (bi, &(a, b, rnum)) in blocks.iter().enumerate() {
        out.push_str(&sheet_xml[last..a]);
        if bi < ri {
            out.push_str(&sheet_xml[a..b]);
        } else if bi == ri {
            for (k, p) in rows.iter().enumerate() {
                // rows prepared before the template row keep numbering; the first copy takes the
                // template's row number, further copies follow and push later rows down
                let new_row = rnum + k as u32;
                let xml = if extra > 0 && k == 0 { sheet_xml[a..b].replacen("{{", "{{", 1) } else { sheet_xml[a..b].to_string() };
                let _ = xml;
                out.push_str(&rewrite_row(&sheet_xml[a..b], new_row, Some(p), shared));
            }
            if rows.is_empty() {
                // no primers chosen: keep the template row but drop the placeholder row
            }
        } else {
            let new_row = (rnum as i64 + extra) as u32;
            out.push_str(&rewrite_row(&sheet_xml[a..b], new_row, None, shared));
        }
        last = b;
    }
    out.push_str(&sheet_xml[last..]);
    // the worksheet dimension changes when rows are added: drop the cached <dimension …/>
    let mut result = out;
    if let Some(d0) = result.find("<dimension") {
        if let Some(d1) = result[d0..].find("/>") {
            result.replace_range(d0..d0 + d1 + 2, "");
        }
    }
    let _ = (ra, rb, rrow);
    Ok(result)
}

/// Read the first worksheet and shared strings from a workbook archive.
fn read_workbook(bytes: &[u8]) -> Result<(Vec<(String, Vec<u8>)>, String, Vec<String>), String> {
    let entries = zip_read(bytes)?;
    let sheet = entries
        .iter()
        .find(|(n, _)| n.eq_ignore_ascii_case("xl/worksheets/sheet1.xml"))
        .or_else(|| entries.iter().find(|(n, _)| n.starts_with("xl/worksheets/") && n.ends_with(".xml")))
        .ok_or_else(|| "The workbook has no worksheet (is it really an .xlsx file?).".to_string())?;
    let sheet_xml = String::from_utf8_lossy(&sheet.1).to_string();
    let sheet_name = sheet.0.clone();
    let shared = entries
        .iter()
        .find(|(n, _)| n.eq_ignore_ascii_case("xl/sharedStrings.xml"))
        .map(|(_, d)| parse_shared_strings(&String::from_utf8_lossy(d)))
        .unwrap_or_default();
    let _ = sheet_xml;
    Ok((entries, sheet_name, shared))
}

/// List the placeholders used by a template workbook.
pub fn template_placeholders(template: &[u8]) -> Result<Vec<String>, String> {
    let (entries, sheet_name, _) = read_workbook(template)?;
    let mut all = String::new();
    if let Some((_, d)) = entries.iter().find(|(n, _)| *n == sheet_name) {
        all.push_str(&String::from_utf8_lossy(d));
    }
    for (_, d) in entries.iter().filter(|(n, _)| n.eq_ignore_ascii_case("xl/sharedStrings.xml")) {
        all.push_str(&String::from_utf8_lossy(d));
    }
    let mut ph = placeholders_in(&all);
    ph.retain(|k| PLACEHOLDERS.contains(&k.as_str()));
    ph.sort();
    ph.dedup();
    Ok(ph)
}

/// Fill a template workbook: the first placeholder row is repeated for every primer row.
pub fn fill_template(template: &[u8], rows: &[OrderPrimer]) -> Result<Vec<u8>, String> {
    let (entries, sheet_name, shared) = read_workbook(template)?;
    let mut out_entries: Vec<(String, Vec<u8>)> = Vec::with_capacity(entries.len());
    for (name, data) in entries {
        if name == sheet_name {
            let xml = String::from_utf8_lossy(&data).to_string();
            let filled = fill_sheet(&xml, &shared, rows)?;
            out_entries.push((name, filled.into_bytes()));
        } else {
            out_entries.push((name, data));
        }
    }
    Ok(zip_write(&out_entries))
}

// ---------------------------------------------------------------------
// Built-in order sheet
// ---------------------------------------------------------------------

const HEADERS: &[&str] = &["ID", "Primer Name", "Sequence (5'->3')", "Length (nt)", "Tm (°C)", "GC (%)", "Notes", "Template"];
const FIELDS: &[&str] = &["{{id}}", "{{primer_name}}", "{{primer_seq}}", "{{length}}", "{{tm}}", "{{gc}}", "{{description}}", "{{template}}"];

fn inline_cell(col: &str, row: u32, text: &str, style: u32) -> String {
    format!("<c r=\"{}{}\" s=\"{}\" t=\"inlineStr\"><is><t xml:space=\"preserve\">{}</t></is></c>", col, row, style, xml_escape(text))
}

fn default_sheet_xml() -> String {
    let mut s = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<worksheet xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\"><cols><col min=\"1\" max=\"1\" width=\"8\" customWidth=\"1\"/><col min=\"2\" max=\"2\" width=\"24\" customWidth=\"1\"/><col min=\"3\" max=\"3\" width=\"46\" customWidth=\"1\"/><col min=\"4\" max=\"6\" width=\"12\" customWidth=\"1\"/><col min=\"7\" max=\"7\" width=\"32\" customWidth=\"1\"/><col min=\"8\" max=\"8\" width=\"20\" customWidth=\"1\"/></cols><sheetData>");
    s.push_str("<row r=\"1\">");
    for (i, h) in HEADERS.iter().enumerate() {
        s.push_str(&inline_cell(&col_name(i + 1), 1, h, 1));
    }
    s.push_str("</row>");
    s.push_str("<row r=\"2\">");
    for (i, f) in FIELDS.iter().enumerate() {
        s.push_str(&inline_cell(&col_name(i + 1), 2, *f, if i == 2 { 0 } else { 0 }));
    }
    s.push_str("</row></sheetData></worksheet>\n");
    s
}

const CONTENT_TYPES: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\"><Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/><Default Extension=\"xml\" ContentType=\"application/xml\"/><Override PartName=\"/xl/workbook.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml\"/><Override PartName=\"/xl/worksheets/sheet1.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml\"/><Override PartName=\"/xl/styles.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml\"/></Types>";
const ROOT_RELS: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument\" Target=\"xl/workbook.xml\"/></Relationships>";
const WORKBOOK: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<workbook xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\" xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\"><sheets><sheet name=\"Primer Order\" sheetId=\"1\" r:id=\"rId1\"/></sheets></workbook>";
const WORKBOOK_RELS: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet\" Target=\"worksheets/sheet1.xml\"/><Relationship Id=\"rId2\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles\" Target=\"styles.xml\"/></Relationships>";
const STYLES: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<styleSheet xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\"><fonts count=\"2\"><font><sz val=\"11\"/><name val=\"Calibri\"/></font><font><b/><sz val=\"11\"/><name val=\"Calibri\"/></font></fonts><fills count=\"2\"><fill><patternFill patternType=\"none\"/></fill><fill><patternFill patternType=\"gray125\"/></fill></fills><borders count=\"1\"><border><left/><right/><top/><bottom/><diagonal/></border></borders><cellStyleXfs count=\"1\"><xf numFmtId=\"0\" fontId=\"0\" fillId=\"0\" borderId=\"0\"/></cellStyleXfs><cellXfs count=\"2\"><xf numFmtId=\"0\" fontId=\"0\" fillId=\"0\" borderId=\"0\" xfId=\"0\"/><xf numFmtId=\"0\" fontId=\"1\" fillId=\"0\" borderId=\"0\" xfId=\"0\" applyFont=\"1\"/></cellXfs><cellStyles count=\"1\"><cellStyle name=\"Normal\" xfId=\"0\" builtinId=\"0\"/></cellStyles></styleSheet>";

/// A fresh workbook with the built-in primer order sheet (header + placeholder row).
pub fn default_template() -> Vec<u8> {
    let entries = vec![
        ("[Content_Types].xml".to_string(), CONTENT_TYPES.as_bytes().to_vec()),
        ("_rels/.rels".to_string(), ROOT_RELS.as_bytes().to_vec()),
        ("xl/workbook.xml".to_string(), WORKBOOK.as_bytes().to_vec()),
        ("xl/_rels/workbook.xml.rels".to_string(), WORKBOOK_RELS.as_bytes().to_vec()),
        ("xl/styles.xml".to_string(), STYLES.as_bytes().to_vec()),
        ("xl/worksheets/sheet1.xml".to_string(), default_sheet_xml().into_bytes()),
    ];
    zip_write(&entries)
}

/// Fill the built-in order sheet with primer rows.
pub fn default_order_xlsx(rows: &[OrderPrimer]) -> Vec<u8> {
    let t = default_template();
    fill_template(&t, rows).unwrap_or(t)
}

/// A ready-made template file with the built-in layout (useful for "save starter template").
pub fn export_order(template: Option<&[u8]>, rows: &[OrderPrimer], out: &Path) -> Result<usize, String> {
    let bytes = match template {
        Some(t) => fill_template(t, rows)?,
        None => default_order_xlsx(rows),
    };
    if let Some(parent) = out.parent() {
        if !parent.as_os_str().is_empty() {
            let _ = std::fs::create_dir_all(parent);
        }
    }
    std::fs::write(out, &bytes).map_err(|e| format!("Could not write {}: {}", out.display(), e))?;
    Ok(rows.len())
}

/// All cell texts of the first worksheet of a filled workbook (for tests and previews).
pub fn sheet_texts(xlsx: &[u8]) -> Result<Vec<Vec<String>>, String> {
    let (entries, sheet_name, shared) = read_workbook(xlsx)?;
    let sheet = entries.iter().find(|(n, _)| *n == sheet_name).unwrap();
    let xml = String::from_utf8_lossy(&sheet.1);
    let mut rows = Vec::new();
    let mut i = 0;
    while let Some(a) = xml[i..].find("<row") {
        let a = i + a;
        let Some(gt) = xml[a..].find('>') else { break };
        let gt = a + gt;
        if xml[..gt].ends_with('/') {
            i = gt + 1;
            continue;
        }
        let Some(end) = xml[gt..].find("</row>") else { break };
        let body = &xml[gt + 1..gt + end];
        let mut cells = Vec::new();
        let mut j = 0;
        while let Some(ca) = body[j..].find("<c") {
            let ca = j + ca;
            let after = ca + 2;
            if !(body[after..].starts_with('>') || body[after..].starts_with(' ')) {
                j = after;
                continue;
            }
            let Some(cgt) = body[after..].find('>') else { break };
            let cgt = after + cgt;
            if body[..cgt].ends_with('/') {
                cells.push(String::new());
                j = cgt + 1;
                continue;
            }
            let Some(cend) = body[cgt..].find("</c>") else { break };
            let cell = &body[ca..cgt + cend + 4];
            cells.push(cell_text(cell, &shared).unwrap_or_default());
            j = cgt + cend + 4;
        }
        rows.push(cells);
        i = gt + end + 6;
    }
    Ok(rows)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn primers() -> Vec<OrderPrimer> {
        vec![
            OrderPrimer { id: "P1".into(), name: "GFP_F".into(), seq: "ATGGTGAGCAAGGGC".into(), length: 15, tm: 58.4, gc: 60.0, description: "forward".into(), date_added: "2026-01-02".into(), template: "GFP".into() },
            OrderPrimer { id: "P2".into(), name: "GFP_R".into(), seq: "TTACTTGTACAGCTCGTCCAT&<".into(), length: 21, tm: 60.2, gc: 52.4, description: "reverse & <b>".into(), date_added: "2026-01-02".into(), template: "GFP".into() },
        ]
    }

    #[test]
    fn placeholder_expansion() {
        let p = &primers()[0];
        assert_eq!(expand_placeholders("{{id}} / {{ primer_name }} / {{primer_seq}}", p), "P1 / GFP_F / ATGGTGAGCAAGGGC");
        assert_eq!(expand_placeholders("{{unknown}} stays", p), "{{unknown}} stays");
        assert_eq!(expand_placeholders("no placeholders", p), "no placeholders");
        assert_eq!(placeholders_in("{{Primer_Name}} {{id}} {{ primer_name }}"), vec!["primer_name".to_string(), "id".to_string()]);
        assert_eq!(p.placeholder("tm"), Some("58.4".to_string()));
        assert_eq!(p.placeholder("length"), Some("15".to_string()));
        assert_eq!(p.placeholder("nope"), None);
    }

    #[test]
    fn default_workbook_fills_one_row_per_primer_and_is_valid_zip() {
        let rows = primers();
        let xlsx = default_order_xlsx(&rows);
        assert_eq!(&xlsx[..4], b"PK\x03\x04");
        assert_eq!(export_order(None, &rows, &std::env::temp_dir().join(format!("gc_xlsx_default_{}.xlsx", std::process::id()))).unwrap(), 2);
        let texts = sheet_texts(&xlsx).unwrap();
        assert_eq!(texts.len(), 3, "header + one filled row per primer: {:?}", texts);
        // header, then one filled row per primer
        assert_eq!(texts[0][0], "ID");
        assert_eq!(texts[1], vec!["P1", "GFP_F", "ATGGTGAGCAAGGGC", "15", "58.4", "60.0", "forward", "GFP"]);
        assert_eq!(texts[2][0], "P2");
        assert_eq!(texts[2][2], "TTACTTGTACAGCTCGTCCAT&<");
        assert_eq!(texts[2][6], "reverse & <b>");
    }

    #[test]
    fn template_placeholders_lists_names_and_fill_repeats_the_template_row() {
        let t = default_template();
        let ph = template_placeholders(&t).unwrap();
        assert_eq!(ph, vec!["description", "gc", "id", "length", "primer_name", "primer_seq", "template", "tm"]);
        let filled = fill_template(&t, &primers()).unwrap();
        let back = zip_read(&filled).unwrap();
        let names: Vec<&str> = back.iter().map(|(n, _)| n.as_str()).collect();
        assert!(names.contains(&"xl/worksheets/sheet1.xml") && names.contains(&"[Content_Types].xml"));
        // every XML part is well formed enough to contain matching tags
        let sheet = String::from_utf8_lossy(&back.iter().find(|(n, _)| n == "xl/worksheets/sheet1.xml").unwrap().1).to_string();
        assert!(!sheet.contains("{{"), "no placeholder left: {}", &sheet[..sheet.len().min(600)]);
        let texts = sheet_texts(&filled).unwrap();
        assert_eq!(texts.len(), 3);
        assert_eq!(texts[2][1], "GFP_R");
        // row numbers are consecutive
        assert!(sheet.contains("<row r=\"2\"") && sheet.contains("<row r=\"3\""));
    }

    #[test]
    fn shared_string_templates_fill_and_shift_following_rows() {
        // hand-made template that uses shared strings and has a total row below the placeholder row
        let shared = "<?xml version=\"1.0\"?><sst xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\" count=\"4\" uniqueCount=\"4\"><si><t>Order form</t></si><si><t>Name: {{primer_name}}</t></si><si><t>Seq: {{primer_seq}}</t></si><si><t>Total primers: {{id}}</t></si></sst>";
        let sheet = "<?xml version=\"1.0\"?><worksheet xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\"><dimension ref=\"A1:B4\"/><sheetData><row r=\"1\"><c r=\"A1\" t=\"s\"><v>0</v></c></row><row r=\"2\"><c r=\"A2\" s=\"1\" t=\"s\"><v>1</v></c><c r=\"B2\" t=\"s\"><v>2</v></c></row><row r=\"3\"><c r=\"A3\"><v>42</v></c></row><row r=\"4\"><c r=\"A4\" t=\"s\"><v>3</v></c></row></sheetData></worksheet>";
        let mut entries: Vec<(String, Vec<u8>)> = vec![
            ("[Content_Types].xml".into(), CONTENT_TYPES.as_bytes().to_vec()),
            ("_rels/.rels".into(), ROOT_RELS.as_bytes().to_vec()),
            ("xl/workbook.xml".into(), WORKBOOK.as_bytes().to_vec()),
            ("xl/_rels/workbook.xml.rels".into(), WORKBOOK_RELS.as_bytes().to_vec()),
            ("xl/styles.xml".into(), STYLES.as_bytes().to_vec()),
            ("xl/sharedStrings.xml".into(), shared.as_bytes().to_vec()),
            ("xl/worksheets/sheet1.xml".into(), sheet.as_bytes().to_vec()),
        ];
        // round-trip through the zip writer first (exercises compress + read)
        let template = zip_write(&entries);
        assert_eq!(template_placeholders(&template).unwrap(), vec!["id".to_string(), "primer_name".to_string(), "primer_seq".to_string()]);
        let rows = primers();
        let filled = fill_template(&template, &rows).unwrap();
        let texts = sheet_texts(&filled).unwrap();
        assert_eq!(texts.len(), 5, "{:?}", texts);
        assert_eq!(texts[0], vec!["Order form"]);
        assert_eq!(texts[1], vec!["Name: GFP_F".to_string(), "Seq: ATGGTGAGCAAGGGC".to_string()]);
        assert_eq!(texts[2], vec!["Name: GFP_R".to_string(), "Seq: TTACTTGTACAGCTCGTCCAT&<".to_string()]);
        // rows after the repeated row moved down untouched: the numeric 42 row is now row 4,
        // the shared-string row row 5 (rows outside the placeholder row are kept verbatim)
        assert_eq!(texts[3], vec!["42"]);
        assert_eq!(texts[4], vec!["Total primers: {{id}}"]);
        let back = zip_read(&filled).unwrap();
        let sheet_out = String::from_utf8_lossy(&back.iter().find(|(n, _)| n == "xl/worksheets/sheet1.xml").unwrap().1).to_string();
        assert!(sheet_out.contains("<row r=\"4\"><c r=\"A4\"><v>42</v></c></row>"), "{}", sheet_out);
        assert!(sheet_out.contains("<row r=\"5\">"), "{}", sheet_out);
        assert!(sheet_out.contains("r=\"A2\" s=\"1\""), "style kept on rewritten cell: {}", sheet_out);
        // the shared strings part is carried over untouched
        assert!(back.iter().any(|(n, d)| n == "xl/sharedStrings.xml" && d == shared.as_bytes()));
        // no placeholders in the filled sheet
        assert!(!sheet_out.contains("{{"));
        let _ = &mut entries;
    }

    #[test]
    fn templates_without_placeholders_or_not_xlsx_are_rejected_with_a_message() {
        let sheet = "<?xml version=\"1.0\"?><worksheet xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\"><sheetData><row r=\"1\"><c r=\"A1\"><v>1</v></c></row></sheetData></worksheet>";
        let entries: Vec<(String, Vec<u8>)> = vec![
            ("[Content_Types].xml".into(), CONTENT_TYPES.as_bytes().to_vec()),
            ("xl/workbook.xml".into(), WORKBOOK.as_bytes().to_vec()),
            ("xl/worksheets/sheet1.xml".into(), sheet.as_bytes().to_vec()),
        ];
        let t = zip_write(&entries);
        let err = fill_template(&t, &primers()).unwrap_err();
        assert!(err.contains("no placeholder row"), "{}", err);
        assert!(template_placeholders(&t).unwrap().is_empty());
        assert!(fill_template(b"not a zip at all", &primers()).is_err());
        assert!(invalid_zip_error().contains(".xlsx") || invalid_zip_error().contains("ZIP"));
    }

    fn invalid_zip_error() -> String {
        fill_template(&[0u8; 40], &primers()).unwrap_err()
    }
}
