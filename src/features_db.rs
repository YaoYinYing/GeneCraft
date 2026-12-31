//! Built-in database of common genetic features and similarity-based detection.

use crate::model::*;
use crate::sequtil;
use std::sync::OnceLock;

const DB_TSV: &str = include_str!("../assets/common_features.tsv");

#[derive(Clone, Debug, PartialEq)]
pub struct DbFeature {
    pub name: String,
    pub ftype: String,
    pub dir: u8,
    pub color: String,
    pub seq: Vec<u8>,
    pub translation: String,
    pub note: String,
}

static DB: OnceLock<Vec<DbFeature>> = OnceLock::new();

pub fn db() -> &'static Vec<DbFeature> {
    DB.get_or_init(|| {
        let mut out = Vec::new();
        for line in DB_TSV.lines() {
            let parts: Vec<&str> = line.splitn(8, '\t').collect();
            if parts.len() < 6 {
                continue;
            }
            let name = parts[0].trim().to_string();
            let ftype = parts[1].trim().to_string();
            let dir = parts[2].trim().parse::<u8>().unwrap_or(1);
            let color = parts[3].trim().to_string();
            let seq: Vec<u8> = parts[5].bytes().map(|b| b.to_ascii_uppercase()).collect();
            let translation = parts.get(6).map(|s| s.trim().to_string()).unwrap_or_default();
            let note = parts.get(7).map(|s| s.trim().to_string()).unwrap_or_default();
            if name.is_empty() || seq.is_empty() {
                continue;
            }
            out.push(DbFeature {
                name,
                ftype,
                dir,
                color,
                seq,
                translation,
                note,
            });
        }
        out
    })
}

#[derive(Clone, Debug)]
pub struct Detection {
    pub db_index: usize,
    pub name: String,
    pub ftype: String,
    pub color: String,
    pub start: usize,
    pub end: usize,
    pub reverse: bool,
    pub identity: f64,
    pub translation: String,
    pub note: String,
    pub dir_original: u8,
}

impl Detection {
    /// Build a Feature (with id 0) from this detection.
    pub fn to_feature(&self, seq: &[u8], seq_len: usize) -> Feature {
        let dir = if self.reverse {
            match self.dir_original {
                1 => 2,
                2 => 1,
                x => x,
            }
        } else {
            self.dir_original
        };
        let mut f = Feature::new(0, &self.name, &self.ftype, self.start, self.end, dir, &self.color);
        if self.ftype == "CDS" {
            f.segments[0].translated = true;
        }
        if !self.note.is_empty() {
            f.set_qualifier("note", &self.note);
        }
        if !self.translation.is_empty() {
            let tr = f.compute_translation(seq, seq_len);
            let tr = if tr.is_empty() { self.translation.clone() } else { tr };
            f.set_qualifier("translation", &tr);
            if tr.ends_with('*') {
                f.set_qualifier("codon_start", "1");
            }
        }
        f
    }
}

fn slice_circ(seq: &[u8], start: usize, len: usize, circular: bool) -> Option<Vec<u8>> {
    let n = seq.len();
    if len == 0 || len > n {
        return None;
    }
    if circular {
        let mut v = Vec::with_capacity(len);
        for i in 0..len {
            v.push(seq[(start + i) % n]);
        }
        Some(v)
    } else if start + len <= n {
        Some(seq[start..start + len].to_vec())
    } else {
        None
    }
}

fn evaluate_match(target: &[u8], start: usize, d: &[u8], circular: bool) -> Option<f64> {
    let slice = slice_circ(target, start, d.len(), circular)?;
    let matches = slice.iter().zip(d.iter()).filter(|(a, b)| a.eq_ignore_ascii_case(b)).count();
    Some(matches as f64 / d.len() as f64)
}

fn find_seed_positions(target: &[u8], seed: &[u8], circular: bool) -> Vec<usize> {
    let n = target.len();
    let k = seed.len();
    if n == 0 || k == 0 || k > n {
        return Vec::new();
    }
    let mut out = Vec::new();
    if circular {
        for i in 0..n {
            let mut ok = true;
            for j in 0..k {
                if !target[(i + j) % n].eq_ignore_ascii_case(&seed[j]) {
                    ok = false;
                    break;
                }
            }
            if ok {
                out.push(i);
            }
        }
    } else {
        for i in 0..=n - k {
            if target[i..i + k].iter().zip(seed.iter()).all(|(a, b)| a.eq_ignore_ascii_case(b)) {
                out.push(i);
            }
        }
    }
    out
}

/// Detect common features in `seq` with at least `threshold` (0..1) identity.
pub fn detect_common_features(seq: &[u8], circular: bool, threshold: f64) -> Vec<Detection> {
    detect_common_features_with(seq, circular, threshold, &[])
}

/// Like [`detect_common_features`], also searching the user's own entries in `extra`
/// (the items of a [`PersonalFeatureDb`]) after the built-in database.
pub fn detect_common_features_with(seq: &[u8], circular: bool, threshold: f64, extra: &[DbFeature]) -> Vec<Detection> {
    let n = seq.len();
    if n == 0 {
        return Vec::new();
    }
    let mut cands: Vec<Detection> = Vec::new();
    for (idx, d) in db().iter().chain(extra.iter()).enumerate() {
        let l = d.seq.len();
        if l > n {
            continue;
        }
        let rc = sequtil::revcomp(&d.seq);
        let palindromic = rc == d.seq;
        let orientations: Vec<(Vec<u8>, bool)> = if palindromic {
            vec![(d.seq.clone(), false)]
        } else {
            vec![(d.seq.clone(), false), (rc, true)]
        };
        for (query, reverse) in orientations {
            let mut found: Vec<(usize, f64)> = Vec::new(); // (start, identity)
            let mut seen_starts: Vec<usize> = Vec::new();
            if l < 24 {
                // short features: require exact match (identity 1.0)
                for pos in sequtil::find_iupac(seq, &query, circular) {
                    found.push((pos, 1.0));
                }
            } else {
                let seed_len = 12.min(l);
                let mut seed_offsets: Vec<usize> = vec![0, l / 3, (2 * l) / 3, l - seed_len];
                seed_offsets.sort();
                seed_offsets.dedup();
                for off in seed_offsets {
                    let off = off.min(l - seed_len);
                    let seed = &query[off..off + seed_len];
                    for hp in find_seed_positions(seq, seed, circular) {
                        let start = if circular {
                            (hp + n - (off % n)) % n
                        } else if hp >= off {
                            hp - off
                        } else {
                            continue;
                        };
                        if seen_starts.contains(&start) {
                            continue;
                        }
                        seen_starts.push(start);
                        if let Some(id) = evaluate_match(seq, start, &query, circular) {
                            if id + 1e-9 >= threshold {
                                found.push((start, id));
                            }
                        }
                    }
                }
            }
            // dedupe loci
            found.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
            let mut chosen: Vec<(usize, f64)> = Vec::new();
            for (s, id) in found {
                if chosen.iter().any(|(cs, _)| {
                    let diff = if circular { (*cs + n - s) % n } else { cs.abs_diff(s) };
                    diff < l / 2
                }) {
                    continue;
                }
                chosen.push((s, id));
            }
            for (start, id) in chosen {
                cands.push(Detection {
                    db_index: idx,
                    name: d.name.clone(),
                    ftype: d.ftype.clone(),
                    color: d.color.clone(),
                    start,
                    end: start + l,
                    reverse,
                    identity: id,
                    translation: d.translation.clone(),
                    note: d.note.clone(),
                    dir_original: d.dir,
                });
            }
        }
    }
    // Resolve overlapping candidates: prefer higher identity, then longer, then DB order.
    cands.sort_by(|a, b| {
        b.identity
            .partial_cmp(&a.identity)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then((b.end - b.start).cmp(&(a.end - a.start)))
            .then(a.db_index.cmp(&b.db_index))
    });
    let mut kept: Vec<Detection> = Vec::new();
    for c in cands {
        let l = (c.end - c.start) as i64;
        let overlaps = kept.iter().any(|k| {
            let ks = k.start as i64;
            let ke = k.end as i64;
            let cs = c.start as i64;
            let ce = c.end as i64;
            // compare using circular doubling when needed
            let mut inter = 0i64;
            for shift in [-(n as i64), 0, n as i64] {
                let a0 = cs + shift;
                let a1 = ce + shift;
                if a0 < ke && a1 > ks {
                    inter += (a1.min(ke) - a0.max(ks)).max(0);
                }
            }
            let frac = inter as f64 / l as f64;
            if k.name == c.name && inter > 0 {
                true
            } else {
                frac > 0.5
            }
        });
        if !overlaps {
            kept.push(c);
        }
    }
    kept.sort_by(|a, b| a.start.cmp(&b.start).then(a.name.cmp(&b.name)));
    kept
}

// ---------------------------------------------------------------------------
// User features ("My Features")
// ---------------------------------------------------------------------------

/// Minimum length of a user feature sequence, bp.
pub const MIN_USER_FEATURE_BP: usize = 10;
/// Maximum length of a user feature sequence, bp.
pub const MAX_USER_FEATURE_BP: usize = 50_000;

/// The user's own common-feature entries, stored in `my_common_features.json` in the
/// configuration folder (like the personal reagent library) and searched by Detect Common
/// Features after the built-in database.
#[derive(Clone, Debug)]
pub struct PersonalFeatureDb {
    pub path: std::path::PathBuf,
    pub items: Vec<DbFeature>,
    pub error: Option<String>,
    /// True when the file could not be read or parsed: saving is refused until it is reloaded,
    /// so a damaged file is never overwritten.
    pub load_failed: bool,
}

/// Colour for a user feature of `ftype`: the colour the built-in database uses for that type,
/// otherwise the application default.
pub fn color_for_type(ftype: &str) -> String {
    if let Some(d) = db().iter().find(|d| d.ftype.eq_ignore_ascii_case(ftype)) {
        return d.color.clone();
    }
    crate::model::default_color_for_type(ftype).to_string()
}

/// Upper-case A/C/G/T bases of an entered feature sequence; spaces, tabs, newlines and digits
/// are ignored.
fn clean_feature_seq(text: &str) -> Result<Vec<u8>, &'static str> {
    let mut out = Vec::new();
    for b in text.bytes() {
        match b {
            b' ' | b'\t' | b'\n' | b'\r' | b'0'..=b'9' => {}
            b'A' | b'C' | b'G' | b'T' => out.push(b),
            b'a' | b'c' | b'g' | b't' => out.push(b.to_ascii_uppercase()),
            _ => return Err("Enter the feature sequence in A, C, G and T."),
        }
    }
    if out.is_empty() {
        return Err("Enter the feature sequence.");
    }
    if out.len() < MIN_USER_FEATURE_BP {
        return Err("The feature sequence must be at least 10 bp long.");
    }
    if out.len() > MAX_USER_FEATURE_BP {
        return Err("The feature sequence is longer than 50000 bp.");
    }
    Ok(out)
}

impl PersonalFeatureDb {
    /// The feature file in the user configuration directory.
    pub fn default_path() -> std::path::PathBuf {
        crate::settings::config_dir().join("my_common_features.json")
    }

    /// An empty store that never reads or writes a file (headless apps, tests).
    pub fn empty() -> Self {
        PersonalFeatureDb { path: std::path::PathBuf::new(), items: Vec::new(), error: None, load_failed: false }
    }

    /// Load the user features at `path`; a missing file is an empty list.
    pub fn load(path: std::path::PathBuf) -> Self {
        match std::fs::read_to_string(&path) {
            Ok(text) => match parse_personal_features(&text) {
                Ok(items) => PersonalFeatureDb { path, items, error: None, load_failed: false },
                Err(e) => PersonalFeatureDb { path, items: Vec::new(), error: Some(e), load_failed: true },
            },
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => PersonalFeatureDb { path, items: Vec::new(), error: None, load_failed: false },
            Err(e) => PersonalFeatureDb { path, items: Vec::new(), error: Some(e.to_string()), load_failed: true },
        }
    }

    /// Save atomically (temporary file + rename); `false` on failure (the error is kept in
    /// `error`, the in-memory list stays so the user can retry).
    pub fn save(&mut self) -> bool {
        if self.load_failed {
            return false;
        }
        let body = personal_features_json(&self.items);
        let res = (|| -> std::io::Result<()> {
            if let Some(dir) = self.path.parent() {
                std::fs::create_dir_all(dir)?;
            }
            let tmp = self.path.with_extension("json.tmp");
            std::fs::write(&tmp, body.as_bytes())?;
            std::fs::rename(&tmp, &self.path)
        })();
        match res {
            Ok(()) => {
                self.error = None;
                true
            }
            Err(e) => {
                self.error = Some(e.to_string());
                false
            }
        }
    }

    /// Register a feature from the entered name, type, orientation (1 forward, 2 reverse),
    /// sequence text and note, and save it.
    pub fn add(&mut self, name: &str, ftype: &str, dir: u8, seq_text: &str, note: &str) -> Result<(), &'static str> {
        if self.load_failed {
            return Err("The feature file could not be loaded.");
        }
        let name = name.trim();
        if name.is_empty() {
            return Err("Enter the feature name.");
        }
        if db().iter().any(|d| d.name.eq_ignore_ascii_case(name)) || self.items.iter().any(|d| d.name.eq_ignore_ascii_case(name)) {
            return Err("A feature with this name already exists.");
        }
        let seq = clean_feature_seq(seq_text)?;
        let ftype = if ftype.trim().is_empty() { "misc_feature" } else { ftype.trim() };
        let dir = if dir == 2 { 2 } else { 1 };
        self.items.push(DbFeature {
            name: name.to_string(),
            ftype: ftype.to_string(),
            dir,
            color: color_for_type(ftype),
            seq,
            translation: String::new(),
            note: note.trim().to_string(),
        });
        if !self.save() {
            self.items.pop();
            return Err("The feature file could not be saved.");
        }
        Ok(())
    }

    /// Remove the user feature at `idx` and save.
    pub fn remove(&mut self, idx: usize) -> bool {
        if self.load_failed || idx >= self.items.len() {
            return false;
        }
        let f = self.items.remove(idx);
        if !self.save() {
            self.items.insert(idx, f);
            return false;
        }
        true
    }
}

/// Parse the text of `my_common_features.json`:
/// `{"schema": 1, "features": [{"name", "type", "dir", "color", "note", "seq"}]}`.
pub fn parse_personal_features(text: &str) -> Result<Vec<DbFeature>, String> {
    let root = crate::json::parse_json(text)?;
    let arr = root.get("features").and_then(|f| f.as_arr()).ok_or_else(|| "the file has no \"features\" array".to_string())?;
    let mut out: Vec<DbFeature> = Vec::new();
    for (i, e) in arr.iter().enumerate() {
        let name = e.get("name").and_then(|n| n.as_str()).unwrap_or("").trim().to_string();
        if name.is_empty() {
            return Err(format!("feature #{} has no name", i + 1));
        }
        if db().iter().any(|d| d.name.eq_ignore_ascii_case(&name)) || out.iter().any(|d| d.name.eq_ignore_ascii_case(&name)) {
            return Err(format!("duplicate or built-in feature name {:?}", name));
        }
        let ftype = e.get("type").and_then(|t| t.as_str()).unwrap_or("").trim().to_string();
        if ftype.is_empty() {
            return Err(format!("feature {:?} has no type", name));
        }
        let dir = e.get("dir").and_then(|d| d.as_u64()).unwrap_or(1);
        if dir != 1 && dir != 2 {
            return Err(format!("feature {:?} must have dir 1 or 2", name));
        }
        let color = e.get("color").and_then(|c| c.as_str()).unwrap_or("").trim().to_string();
        let color = if color.is_empty() { color_for_type(&ftype) } else { color };
        let seq_txt = e.get("seq").and_then(|s| s.as_str()).unwrap_or("");
        let seq = clean_feature_seq(seq_txt).map_err(|m| format!("feature {:?}: {}", name, m))?;
        let note = e.get("note").and_then(|n| n.as_str()).unwrap_or("").trim().to_string();
        out.push(DbFeature { name, ftype, dir: dir as u8, color, seq, translation: String::new(), note });
    }
    Ok(out)
}

fn personal_features_json(items: &[DbFeature]) -> String {
    let esc = |x: &str| -> String {
        let mut o = String::new();
        for c in x.chars() {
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
    };
    let mut s = String::from("{\n  \"schema\": 1,\n  \"features\": [\n");
    for (i, f) in items.iter().enumerate() {
        let seq = String::from_utf8_lossy(&f.seq);
        s.push_str(&format!(
            "    {{\"name\": \"{}\", \"type\": \"{}\", \"dir\": {}, \"color\": \"{}\", \"note\": \"{}\", \"seq\": \"{}\"}}{}\n",
            esc(&f.name),
            esc(&f.ftype),
            f.dir,
            esc(&f.color),
            esc(&f.note),
            seq,
            if i + 1 < items.len() { "," } else { "" }
        ));
    }
    s.push_str("  ]\n}\n");
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_biosample_features_in_unannotated_pbad30() {
        let ann = crate::test_fixtures::pbad30();
        let doc = crate::test_fixtures::unannotated(&ann);
        let dets = detect_common_features(&doc.seq, doc.is_circular(), 0.90);
        let names: Vec<&str> = dets.iter().map(|d| d.name.as_str()).collect();
        for want in ["P15A ori", "araC", "araC promoter", "araBAD promoter", "rrnB T1/T2 terminator", "M13 ori"] {
            assert!(names.contains(&want), "missing {}: detected {:?}", want, names);
        }
        assert!(names.iter().any(|n| n.starts_with("AmpR")), "the beta-lactamase CDS is detected: {:?}", names);
        assert!(names.iter().all(|n| !n.contains("DsRed") && !n.contains("CMV")), "no addgene-only feature on pBAD30: {:?}", names);
        // exact match with the annotated file's araC coordinates, kept on the bottom strand
        let arac = ann.features.iter().find(|f| f.name == "araC").unwrap();
        let (as_, ae) = arac.span();
        let det = dets.iter().find(|d| d.name == "araC").unwrap();
        assert_eq!((det.start, det.end), (as_, ae), "araC location");
        let f = det.to_feature(&doc.seq, doc.len());
        assert_eq!(f.directionality, 2, "araC stays on the reverse strand");
        assert!(f.translation().map(|t| t.starts_with("MAEAQ")).unwrap_or(false), "{:?}", f.translation());
    }

    #[test]
    fn detects_addgene_features_in_an_unannotated_plasmid_and_in_the_gg_insert() {
        let ann = crate::test_fixtures::addgene();
        let doc = crate::test_fixtures::unannotated(&ann);
        let dets = detect_common_features(&doc.seq, doc.is_circular(), 0.90);
        let names: Vec<&str> = dets.iter().map(|d| d.name.as_str()).collect();
        for want in ["DsRed-Express", "CmR", "cat promoter", "WPRE", "ColE1 ori", "CMV promoter", "CMV enhancer", "AmpR promoter"] {
            assert!(names.contains(&want), "missing {}: detected {:?}", want, names);
        }
        // the two CMV promoter copies and the two AmpR copies are found where the file annotates them
        let cmv: Vec<_> = dets.iter().filter(|d| d.name == "CMV promoter").collect();
        assert_eq!(cmv.len(), 2, "both CMV promoters: {:?}", cmv.iter().map(|d| d.start).collect::<Vec<_>>());
        let dsred = ann.features.iter().find(|f| f.name == "DsRed-Express").unwrap();
        let d = dets.iter().find(|d| d.name == "DsRed-Express").unwrap();
        assert_eq!((d.start, d.end), dsred.span());
        let f = d.to_feature(&doc.seq, doc.len());
        assert!(f.translation().map(|t| t.starts_with("MDSSEDVIK")).unwrap_or(false), "{:?}", f.translation());
        // the Golden Gate insert carries the DsRed CDS from the addgene plasmid
        let (_, insert) = crate::test_fixtures::golden_gate_pair();
        let ids = detect_common_features(&insert.seq, insert.is_circular(), 0.90);
        assert!(ids.iter().any(|d| d.name == "DsRed-Express"), "names: {:?}", ids.iter().map(|d| &d.name).collect::<Vec<_>>());
    }

    fn tmp_feature_path(name: &str) -> std::path::PathBuf {
        let mut p = std::env::temp_dir();
        p.push(format!("genecraft_my_features_{}_{}.json", std::process::id(), name));
        let _ = std::fs::remove_file(&p);
        p
    }

    #[test]
    fn personal_features_validate_add_remove_and_round_trip_through_the_file() {
        let path = tmp_feature_path("roundtrip");
        let mut dbp = PersonalFeatureDb::load(path.clone());
        assert!(!dbp.load_failed && dbp.items.is_empty());
        // a 40 bp element from pBAD30 registered as a user feature
        let doc = crate::test_fixtures::pbad30();
        let element: String = String::from_utf8_lossy(&doc.seq[1000..1040]).to_uppercase();
        let spaced = format!("{} {}", &element[..20], &element[20..]);
        dbp.add("my element", "terminator", 2, &spaced, "seen in pBAD30").unwrap();
        assert_eq!(dbp.items.len(), 1);
        assert_eq!(dbp.items[0].seq.len(), 40);
        assert_eq!(dbp.items[0].ftype, "terminator");
        assert_eq!(dbp.items[0].dir, 2);
        assert_eq!(dbp.items[0].color, "#adb5bd", "colour taken from the built-in terminator entries");
        assert_eq!(dbp.items[0].note, "seen in pBAD30");
        // the file holds the entry and loads back identically
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("\"my element\"") && text.contains("\"type\": \"terminator\"") && text.contains("\"dir\": 2"));
        let back = PersonalFeatureDb::load(path.clone());
        assert!(!back.load_failed, "{:?}", back.error);
        assert_eq!(back.items, dbp.items);
        // validation
        assert_eq!(dbp.add("", "terminator", 1, &element, "").unwrap_err(), "Enter the feature name.");
        assert_eq!(dbp.add("araC", "CDS", 1, &element, "").unwrap_err(), "A feature with this name already exists.", "built-in names cannot be shadowed");
        assert_eq!(dbp.add("MY ELEMENT", "CDS", 1, &element, "").unwrap_err(), "A feature with this name already exists.");
        assert_eq!(dbp.add("short", "misc_feature", 1, "ACGTACGT", "").unwrap_err(), "The feature sequence must be at least 10 bp long.");
        assert_eq!(dbp.add("bad", "misc_feature", 1, "ACGTACGTNACGTACGT", "").unwrap_err(), "Enter the feature sequence in A, C, G and T.");
        assert_eq!(dbp.add("empty", "misc_feature", 1, "  12  ", "").unwrap_err(), "Enter the feature sequence.");
        assert_eq!(dbp.items.len(), 1, "rejected entries are not stored");
        // a second feature with another type gets that type's colour from the built-in database
        dbp.add("my promoter", "promoter", 1, "TTGACATATAATGGCTTAGC", "").unwrap();
        assert_eq!(dbp.items[1].color, "#f4a261");
        assert_eq!(dbp.items[1].dir, 1);
        // removing keeps the file and the list in step
        assert!(dbp.remove(0));
        assert_eq!(dbp.items.len(), 1);
        assert_eq!(PersonalFeatureDb::load(path.clone()).items.len(), 1);
        assert!(!dbp.remove(9));
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn personal_features_are_searched_after_the_built_in_database() {
        let doc = crate::test_fixtures::pbad30();
        // a stretch of pBAD30 that is not in the built-in database
        let element = doc.seq[1000..1040].to_vec();
        let mut dbp = PersonalFeatureDb::empty();
        dbp.path = tmp_feature_path("detect");
        let text: String = String::from_utf8_lossy(&element).to_string();
        dbp.add("my element", "terminator", 1, &text, "").unwrap();
        // built-in detection alone does not report it
        assert!(!detect_common_features(&doc.seq, true, 0.90).iter().any(|d| d.name == "my element"));
        // with the user entries it is found at the exact locus, in the forward orientation
        let dets = detect_common_features_with(&doc.seq, true, 0.90, &dbp.items);
        let d = dets.iter().find(|d| d.name == "my element").expect("user feature detected");
        assert_eq!((d.start, d.end, d.reverse), (1000, 1040, false));
        assert_eq!(d.ftype, "terminator");
        // the built-in features are still found alongside
        assert!(dets.iter().any(|d| d.name == "araC"));
        // a feature whose reverse complement is in the sequence is found on the bottom strand
        let rc = crate::sequtil::revcomp(&element);
        dbp.remove(0);
        dbp.add("rev element", "misc_feature", 1, &String::from_utf8_lossy(&rc), "").unwrap();
        let dets = detect_common_features_with(&doc.seq, true, 0.90, &dbp.items);
        let d = dets.iter().find(|d| d.name == "rev element").expect("reverse user feature detected");
        assert!(d.reverse, "matched on the bottom strand");
        let f = d.to_feature(&doc.seq, doc.len());
        assert_eq!(f.directionality, 2, "the feature is annotated on the reverse strand");
        let _ = std::fs::remove_file(&dbp.path);
    }

    #[test]
    fn a_damaged_feature_file_blocks_writes_until_it_is_reloaded() {
        let path = tmp_feature_path("damaged");
        std::fs::write(&path, "{\"features\": [{\"name\": \"broken\", \"type\": \"x\", \"seq\": \"ACGT\"}]}").unwrap();
        let mut dbp = PersonalFeatureDb::load(path.clone());
        assert!(dbp.load_failed && dbp.error.is_some(), "a sequence shorter than 10 bp fails the load");
        assert_eq!(dbp.add("mine", "misc_feature", 1, "ACGTACGTACGT", "").unwrap_err(), "The feature file could not be loaded.");
        assert!(!dbp.remove(0));
        assert!(!dbp.save());
        assert!(std::fs::read_to_string(&path).unwrap().contains("broken"), "the damaged file is not overwritten");
        for bad in [
            "not json",
            "{\"items\": []}",
            "{\"features\": [{\"name\": \"\", \"type\": \"x\", \"seq\": \"ACGTACGTACGT\"}]}",
            "{\"features\": [{\"name\": \"a\", \"type\": \"\", \"seq\": \"ACGTACGTACGT\"}]}",
            "{\"features\": [{\"name\": \"a\", \"type\": \"x\", \"dir\": 3, \"seq\": \"ACGTACGTACGT\"}]}",
            "{\"features\": [{\"name\": \"a\", \"type\": \"x\", \"seq\": \"ACGTACGTACGT\"}, {\"name\": \"A\", \"type\": \"x\", \"seq\": \"ACGTACGTACGT\"}]}",
            "{\"features\": [{\"name\": \"araC\", \"type\": \"CDS\", \"seq\": \"ACGTACGTACGT\"}]}",
        ] {
            std::fs::write(&path, bad).unwrap();
            assert!(PersonalFeatureDb::load(path.clone()).load_failed, "should fail: {}", bad);
        }
        let _ = std::fs::remove_file(&path);
        assert!(!PersonalFeatureDb::load(path).load_failed, "a missing file is an empty database");
    }
}
