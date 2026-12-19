//! Built-in database of common genetic features and similarity-based detection.

use crate::model::*;
use crate::sequtil;
use std::sync::OnceLock;

const DB_TSV: &str = include_str!("../assets/common_features.tsv");

#[derive(Clone, Debug)]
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
    let n = seq.len();
    if n == 0 {
        return Vec::new();
    }
    let mut cands: Vec<Detection> = Vec::new();
    for (idx, d) in db().iter().enumerate() {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::io_dna;

    #[test]
    fn detects_features_in_unannotated_demo_vector() {
        let p = concat!(env!("CARGO_MANIFEST_DIR"), "/assets/samples/1. Annotation basics/pDemo2 - Unannotated vector.dna");
        let doc = io_dna::read_dna(&std::fs::read(p).unwrap()).unwrap();
        let dets = detect_common_features(&doc.seq, doc.is_circular(), 0.90);
        let names: Vec<&str> = dets.iter().map(|d| d.name.as_str()).collect();
        assert!(names.contains(&"GC marker"), "names: {:?}", names);
        assert!(names.contains(&"GC ori"), "names: {:?}", names);
        assert!(names.contains(&"GC alpha-peptide"), "names: {:?}", names);
        assert!(names.contains(&"GC promoter P1"), "names: {:?}", names);
        assert!(names.contains(&"GC primer F"), "names: {:?}", names);
        assert!(names.contains(&"GC primer R"), "names: {:?}", names);
        assert!(dets.len() >= 8, "detected: {:?}", names);
        // exact match with the annotated file's marker coordinates
        let p2 = concat!(env!("CARGO_MANIFEST_DIR"), "/assets/samples/1. Annotation basics/pDemo2 - Annotated vector.dna");
        let ann = io_dna::read_dna(&std::fs::read(p2).unwrap()).unwrap();
        let marker = ann.features.iter().find(|f| f.name == "GC marker").unwrap();
        let (as_, ae) = marker.span();
        let det = dets.iter().find(|d| d.name == "GC marker").unwrap();
        assert_eq!((det.start, det.end), (as_, ae), "marker location");
        assert_eq!(det.reverse, true);
    }

    #[test]
    fn detects_repc_in_gg_insert() {
        let p = concat!(env!("CARGO_MANIFEST_DIR"), "/assets/samples/2. Experiment design/Golden Gate/RepC BsaI insert.dna");
        let doc = io_dna::read_dna(&std::fs::read(p).unwrap()).unwrap();
        let dets = detect_common_features(&doc.seq, doc.is_circular(), 0.90);
        assert!(dets.iter().any(|d| d.name == "GC RepC"), "names: {:?}", dets.iter().map(|d| &d.name).collect::<Vec<_>>());
    }
}
