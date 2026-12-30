//! DNA ladders for the agarose gel simulation: the built-in 1 kb ladder and the user's own
//! ladders, kept in `my_ladders.json` in the configuration folder (like the personal reagent
//! library in `my_reagents.json`).

use crate::json::parse_json;
use std::path::PathBuf;

/// Name of the built-in ladder lane.
pub const BUILTIN_NAME: &str = "1 kb Ladder";
/// Band sizes of the built-in 1 kb ladder, bp (largest first).
pub const BUILTIN_SIZES: &[usize] = &[10000, 8000, 6000, 5000, 4000, 3000, 2500, 2000, 1500, 1000, 750, 500, 250];

/// Largest band size accepted for a user ladder, bp.
pub const MAX_BAND_BP: usize = 200_000;

#[derive(Clone, Debug, PartialEq)]
pub struct Ladder {
    pub name: String,
    /// Band sizes in bp, largest first.
    pub sizes: Vec<usize>,
    /// True for the built-in 1 kb ladder (cannot be removed).
    pub builtin: bool,
}

impl Ladder {
    /// The built-in 1 kb ladder (LADDER_1KB in older code).
    pub fn builtin() -> Ladder {
        Ladder { name: BUILTIN_NAME.to_string(), sizes: BUILTIN_SIZES.to_vec(), builtin: true }
    }
}

/// The user's ladders, stored in `my_ladders.json` in the configuration folder.
#[derive(Clone, Debug)]
pub struct LadderStore {
    pub path: PathBuf,
    pub custom: Vec<Ladder>,
    pub error: Option<String>,
    /// True when the file could not be read or parsed: saving is refused until it is reloaded,
    /// so a damaged file is never overwritten.
    pub load_failed: bool,
}

impl LadderStore {
    /// The ladder file in the user configuration directory.
    pub fn default_path() -> PathBuf {
        crate::settings::config_dir().join("my_ladders.json")
    }

    /// An empty store that never reads or writes a file (headless apps, tests).
    pub fn empty() -> LadderStore {
        LadderStore { path: PathBuf::new(), custom: Vec::new(), error: None, load_failed: false }
    }

    /// Load the ladders at `path`; a missing file is an empty list.
    pub fn load(path: PathBuf) -> LadderStore {
        match std::fs::read_to_string(&path) {
            Ok(text) => match parse_ladders(&text) {
                Ok(custom) => LadderStore { path, custom, error: None, load_failed: false },
                Err(e) => LadderStore { path, custom: Vec::new(), error: Some(e), load_failed: true },
            },
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => LadderStore { path, custom: Vec::new(), error: None, load_failed: false },
            Err(e) => LadderStore { path, custom: Vec::new(), error: Some(e.to_string()), load_failed: true },
        }
    }

    /// The built-in 1 kb ladder followed by the user's ladders.
    pub fn all(&self) -> Vec<Ladder> {
        let mut out = vec![Ladder::builtin()];
        out.extend(self.custom.iter().cloned());
        out
    }

    /// The ladder called `name`, or the built-in 1 kb ladder when there is none.
    pub fn find(&self, name: &str) -> Ladder {
        self.all().into_iter().find(|l| l.name == name).unwrap_or_else(Ladder::builtin)
    }

    /// Save atomically (temporary file + rename); `false` on failure (the error is kept in
    /// `error`, the in-memory list stays so the user can retry).
    pub fn save(&mut self) -> bool {
        if self.load_failed {
            return false;
        }
        let body = ladders_json(&self.custom);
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

    /// Parse band sizes entered as text: whole numbers separated by spaces, commas, semicolons
    /// or newlines. The result is sorted largest first, without duplicates.
    pub fn parse_sizes(text: &str) -> Result<Vec<usize>, &'static str> {
        let mut sizes: Vec<usize> = Vec::new();
        for tok in text.split(|c: char| c.is_whitespace() || matches!(c, ',' | ';' | '，' | '、')) {
            let tok = tok.trim();
            if tok.is_empty() {
                continue;
            }
            match tok.parse::<usize>() {
                Ok(n) if n >= 1 && n <= MAX_BAND_BP => sizes.push(n),
                _ => return Err("Enter the band sizes in bp as whole numbers."),
            }
        }
        sizes.sort_by(|a, b| b.cmp(a));
        sizes.dedup();
        if sizes.len() < 2 {
            return Err("Enter at least two different band sizes in bp.");
        }
        Ok(sizes)
    }

    /// Register a ladder from a name and band sizes as text (bp) and save it.
    pub fn add(&mut self, name: &str, sizes_text: &str) -> Result<(), &'static str> {
        if self.load_failed {
            return Err("The ladder file could not be loaded.");
        }
        let name = name.trim();
        if name.is_empty() {
            return Err("Enter the ladder name.");
        }
        if name.eq_ignore_ascii_case(BUILTIN_NAME) || self.custom.iter().any(|l| l.name.eq_ignore_ascii_case(name)) {
            return Err("A ladder with this name already exists.");
        }
        let sizes = Self::parse_sizes(sizes_text)?;
        self.custom.push(Ladder { name: name.to_string(), sizes, builtin: false });
        if !self.save() {
            self.custom.pop();
            return Err("The ladder file could not be saved.");
        }
        Ok(())
    }

    /// Remove the user ladder at `idx` and save.
    pub fn remove(&mut self, idx: usize) -> bool {
        if self.load_failed || idx >= self.custom.len() {
            return false;
        }
        let l = self.custom.remove(idx);
        if !self.save() {
            self.custom.insert(idx, l);
            return false;
        }
        true
    }
}

/// Parse the text of `my_ladders.json`: `{"ladders": [{"name": "...", "bands": [1000, 900]}]}`.
pub fn parse_ladders(text: &str) -> Result<Vec<Ladder>, String> {
    let root = parse_json(text)?;
    let arr = root.get("ladders").and_then(|l| l.as_arr()).ok_or_else(|| "the file has no \"ladders\" array".to_string())?;
    let mut out: Vec<Ladder> = Vec::new();
    for (i, e) in arr.iter().enumerate() {
        let name = e.get("name").and_then(|n| n.as_str()).unwrap_or("").trim().to_string();
        if name.is_empty() {
            return Err(format!("ladder #{} has no name", i + 1));
        }
        if name.eq_ignore_ascii_case(BUILTIN_NAME) || out.iter().any(|l| l.name.eq_ignore_ascii_case(&name)) {
            return Err(format!("duplicate ladder name {:?}", name));
        }
        let bands = e.get("bands").and_then(|b| b.as_arr()).ok_or_else(|| format!("ladder {:?} has no \"bands\" array", name))?;
        let mut sizes: Vec<usize> = Vec::new();
        for b in bands {
            match b.as_u64() {
                Some(n) if n >= 1 && n <= MAX_BAND_BP as u64 => sizes.push(n as usize),
                _ => return Err(format!("ladder {:?} has a band that is not a whole number of bp", name)),
            }
        }
        sizes.sort_by(|a, b| b.cmp(a));
        sizes.dedup();
        if sizes.len() < 2 {
            return Err(format!("ladder {:?} needs at least two different band sizes", name));
        }
        out.push(Ladder { name, sizes, builtin: false });
    }
    Ok(out)
}

fn ladders_json(ladders: &[Ladder]) -> String {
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
    let mut s = String::from("{\n  \"schema\": 1,\n  \"ladders\": [\n");
    for (i, l) in ladders.iter().enumerate() {
        let bands = l.sizes.iter().map(|b| b.to_string()).collect::<Vec<_>>().join(", ");
        s.push_str(&format!("    {{\"name\": \"{}\", \"bands\": [{}]}}{}\n", esc(&l.name), bands, if i + 1 < ladders.len() { "," } else { "" }));
    }
    s.push_str("  ]\n}\n");
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp_path(name: &str) -> PathBuf {
        let mut p = std::env::temp_dir();
        p.push(format!("genecraft_ladders_{}_{}.json", std::process::id(), name));
        let _ = std::fs::remove_file(&p);
        p
    }

    #[test]
    fn builtin_ladder_is_always_first_and_found_by_name() {
        let st = LadderStore::empty();
        let all = st.all();
        assert_eq!(all.len(), 1);
        assert_eq!(all[0].name, "1 kb Ladder");
        assert!(all[0].builtin);
        assert_eq!(all[0].sizes, BUILTIN_SIZES.to_vec());
        assert_eq!(all[0].sizes.first(), Some(&10000));
        assert_eq!(all[0].sizes.last(), Some(&250));
        assert_eq!(st.find("1 kb Ladder").sizes, BUILTIN_SIZES.to_vec());
        // an unknown name falls back to the built-in ladder
        assert_eq!(st.find("nothing").name, "1 kb Ladder");
    }

    #[test]
    fn band_sizes_parse_from_text_are_sorted_and_deduplicated() {
        assert_eq!(LadderStore::parse_sizes("250, 500 1000;750\n1000").unwrap(), vec![1000, 750, 500, 250]);
        assert_eq!(LadderStore::parse_sizes("100、200，300").unwrap(), vec![300, 200, 100]);
        assert_eq!(LadderStore::parse_sizes("").unwrap_err(), "Enter at least two different band sizes in bp.");
        assert_eq!(LadderStore::parse_sizes("1000").unwrap_err(), "Enter at least two different band sizes in bp.");
        assert_eq!(LadderStore::parse_sizes("1000 1000").unwrap_err(), "Enter at least two different band sizes in bp.");
        assert_eq!(LadderStore::parse_sizes("1000 abc").unwrap_err(), "Enter the band sizes in bp as whole numbers.");
        assert_eq!(LadderStore::parse_sizes("1000 0").unwrap_err(), "Enter the band sizes in bp as whole numbers.");
        assert_eq!(LadderStore::parse_sizes("1000 300000").unwrap_err(), "Enter the band sizes in bp as whole numbers.");
        assert_eq!(LadderStore::parse_sizes("1000 2.5").unwrap_err(), "Enter the band sizes in bp as whole numbers.");
    }

    #[test]
    fn added_ladders_round_trip_through_the_file() {
        let path = tmp_path("roundtrip");
        let mut st = LadderStore::load(path.clone());
        assert!(st.custom.is_empty() && !st.load_failed);
        st.add("100 bp Ladder", "1500, 1000, 900, 800, 700, 600, 500, 400, 300, 200, 100").unwrap();
        st.add("λ HindIII", "23130 9416 6557 4361 2322 2027 564 125").unwrap();
        assert_eq!(st.custom.len(), 2);
        assert_eq!(st.custom[0].sizes.first(), Some(&1500));
        assert_eq!(st.custom[1].sizes.last(), Some(&125));
        // the file holds both ladders and loads back identically
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("\"100 bp Ladder\"") && text.contains("[1500, 1000, 900"));
        let back = LadderStore::load(path.clone());
        assert!(!back.load_failed, "{:?}", back.error);
        assert_eq!(back.custom, st.custom);
        assert_eq!(back.all().len(), 3, "built-in + two user ladders");
        assert_eq!(back.find("100 bp Ladder").sizes.len(), 11);
        // names are unique (case-insensitive) and cannot shadow the built-in ladder
        assert_eq!(st.add("100 bp ladder", "100 200").unwrap_err(), "A ladder with this name already exists.");
        assert_eq!(st.add("1 kb Ladder", "100 200").unwrap_err(), "A ladder with this name already exists.");
        assert_eq!(st.add("  ", "100 200").unwrap_err(), "Enter the ladder name.");
        // removing one ladder keeps the other and saves
        assert!(st.remove(0));
        assert_eq!(st.custom.len(), 1);
        let back = LadderStore::load(path.clone());
        assert_eq!(back.custom.len(), 1);
        assert_eq!(back.custom[0].name, "λ HindIII");
        assert!(!st.remove(5));
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn a_damaged_file_blocks_writes_until_it_is_reloaded() {
        let path = tmp_path("damaged");
        std::fs::write(&path, "{\"ladders\": [{\"name\": \"broken\", \"bands\": [1000, \"x\"]}]}").unwrap();
        let mut st = LadderStore::load(path.clone());
        assert!(st.load_failed, "malformed entries fail the load");
        assert!(st.error.is_some());
        assert!(st.custom.is_empty());
        // edits and saves are refused; the damaged file stays untouched
        assert_eq!(st.add("Mine", "100 200").unwrap_err(), "The ladder file could not be loaded.");
        assert!(!st.remove(0));
        assert!(!st.save());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "{\"ladders\": [{\"name\": \"broken\", \"bands\": [1000, \"x\"]}]}");
        // not JSON at all, no ladders array, duplicate names, built-in name: all fail
        std::fs::write(&path, "not json").unwrap();
        assert!(LadderStore::load(path.clone()).load_failed);
        std::fs::write(&path, "{\"items\": []}").unwrap();
        assert!(LadderStore::load(path.clone()).load_failed);
        std::fs::write(&path, "{\"ladders\": [{\"name\": \"A\", \"bands\": [100, 200]}, {\"name\": \"a\", \"bands\": [300, 400]}]}").unwrap();
        assert!(LadderStore::load(path.clone()).load_failed);
        std::fs::write(&path, "{\"ladders\": [{\"name\": \"1 kb Ladder\", \"bands\": [100, 200]}]}").unwrap();
        assert!(LadderStore::load(path.clone()).load_failed);
        // a missing file is simply empty
        let _ = std::fs::remove_file(&path);
        let st = LadderStore::load(path.clone());
        assert!(!st.load_failed && st.custom.is_empty());
    }
}
