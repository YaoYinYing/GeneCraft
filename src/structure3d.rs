//! Folding pipeline, step 3: turn a predicted RNA secondary structure into a coarse-grained
//! three-dimensional model and serialise / parse it as PDB.
//!
//! The model is dependency-free and deliberately small: two beads per nucleotide (the
//! backbone phosphate `P` and the glycosidic `C1'`), A-form-like double helices for stacked
//! stems, a circular cap for hairpin loops and radiating stems for multi-branch loops.
//! It is meant for teaching, inspection and export, not for all-atom simulation.

use crate::rnafold::{FoldResult, MIN_HAIRPIN};

/// Radius of the backbone (P atoms) around a helix axis, in ångström (A-form RNA ≈ 9 Å).
pub const HELIX_RADIUS: f32 = 8.6;
/// Axial rise per stacked base pair, in ångström.
pub const HELIX_RISE: f32 = 2.8;
/// Twist per stacked base pair, in degrees.
pub const HELIX_TWIST_DEG: f32 = 32.7;
/// Distance from the backbone bead to the base-attachment bead (P to C1'), in ångström.
pub const GLYCOSIDIC_LEN: f32 = 5.4;
/// Spacing of unpaired backbone beads in loops and tails, in ångström.
pub const LOOP_STEP: f32 = 5.6;

const TWIST_RAD: f32 = HELIX_TWIST_DEG * std::f32::consts::PI / 180.0;
const BASE_INNER: f32 = HELIX_RADIUS - GLYCOSIDIC_LEN;

/// One atom (bead) of the coarse-grained model.
#[derive(Clone, Debug, PartialEq)]
pub struct Atom {
    pub serial: u32,
    /// PDB atom name: `P` (phosphate backbone) or `C1'` (base attachment).
    pub name: String,
    /// One-letter base name (`A`, `U`, `G`, `C` or `N`).
    pub res_name: String,
    /// 1-based residue number along the folded sequence.
    pub res_seq: usize,
    pub chain: char,
    pub pos: [f32; 3],
    /// PDB element symbol (`P` or `C`).
    pub element: String,
}

/// What a bond represents.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BondKind {
    /// Phosphodiester link between consecutive residues (`P_i`–`P_{i+1}`).
    Backbone,
    /// Glycosidic link from backbone to base (`P`–`C1'`).
    Base,
    /// Hydrogen-bonded base pair (`C1'`–`C1'`).
    Pair,
}

/// A bond between two atoms (indices into [`Molecule::atoms`]).
#[derive(Clone, Debug, PartialEq)]
pub struct Bond {
    pub a: usize,
    pub b: usize,
    pub kind: BondKind,
}

/// A coarse-grained 3D structure.
#[derive(Clone, Debug, PartialEq)]
pub struct Molecule {
    pub title: String,
    pub atoms: Vec<Atom>,
    pub bonds: Vec<Bond>,
}

impl Molecule {
    /// Number of residues (two atoms per residue in a folded model).
    pub fn residue_count(&self) -> usize {
        self.atoms.iter().map(|a| a.res_seq).max().unwrap_or(0)
    }

    /// Bounding-box centre and the largest distance of any atom from it.
    pub fn center_and_radius(&self) -> ([f32; 3], f32) {
        if self.atoms.is_empty() {
            return ([0.0; 3], 1.0);
        }
        let mut lo = [f32::INFINITY; 3];
        let mut hi = [f32::NEG_INFINITY; 3];
        for a in &self.atoms {
            for k in 0..3 {
                lo[k] = lo[k].min(a.pos[k]);
                hi[k] = hi[k].max(a.pos[k]);
            }
        }
        let c = [(lo[0] + hi[0]) * 0.5, (lo[1] + hi[1]) * 0.5, (lo[2] + hi[2]) * 0.5];
        let mut r = 0.0f32;
        for a in &self.atoms {
            let d = [a.pos[0] - c[0], a.pos[1] - c[1], a.pos[2] - c[2]];
            r = r.max((d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt());
        }
        (c, r.max(1.0))
    }

    /// Serialise to PDB text (`ATOM` records, `CONECT` for covalent bonds and
    /// `REMARK 950 PAIR` lines for base pairs). The output is deterministic.
    pub fn to_pdb(&self) -> String {
        let mut out = String::new();
        out.push_str("HEADER    RNA                                     01-JAN-00   GC01\n");
        let title: String = self.title.chars().filter(|c| c.is_ascii_graphic() || *c == ' ').take(70).collect();
        out.push_str(&format!("TITLE     {}\n", title.to_ascii_uppercase()));
        out.push_str("REMARK 950 COARSE-GRAINED MODEL FROM THE GENECRAFT STRUCTURE FOLDING PIPELINE\n");
        for b in &self.bonds {
            if b.kind == BondKind::Pair {
                if let (Some(ba), Some(bb)) = (self.atoms.get(b.a), self.atoms.get(b.b)) {
                    out.push_str(&format!("REMARK 950 PAIR {} {}\n", ba.serial.min(bb.serial), ba.serial.max(bb.serial)));
                }
            }
        }
        for a in &self.atoms {
            let name_field = match a.name.as_str() {
                "P" => " P  ".to_string(),
                n if n.len() >= 4 => n.chars().take(4).collect(),
                n => format!(" {:<3}", n),
            };
            let res: String = a.res_name.chars().take(3).collect();
            out.push_str(&format!(
                "ATOM  {:>5} {} {:>3} {}{:>4}    {:>8.3}{:>8.3}{:>8.3}{:>6.2}{:>6.2}          {:>2}\n",
                a.serial, name_field, res, a.chain, a.res_seq, a.pos[0], a.pos[1], a.pos[2], 1.0, 0.0, a.element
            ));
        }
        for b in &self.bonds {
            if b.kind != BondKind::Pair {
                if let (Some(ba), Some(bb)) = (self.atoms.get(b.a), self.atoms.get(b.b)) {
                    let (s1, s2) = (ba.serial.min(bb.serial), ba.serial.max(bb.serial));
                    out.push_str(&format!("CONECT{:>5}{:>5}\n", s1, s2));
                }
            }
        }
        out.push_str("END\n");
        out
    }
}

// ---------------------------------------------------------------------
// Small vector helpers (no external maths crate)
// ---------------------------------------------------------------------

type V3 = [f32; 3];
const fn v3(x: f32, y: f32, z: f32) -> V3 {
    [x, y, z]
}
fn add(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn mul(a: V3, s: f32) -> V3 {
    [a[0] * s, a[1] * s, a[2] * s]
}
fn dot(a: V3, b: V3) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: V3, b: V3) -> V3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
fn norm(a: V3) -> f32 {
    dot(a, a).sqrt()
}
fn normalize(a: V3) -> V3 {
    let l = norm(a);
    if l > 1e-6 {
        mul(a, 1.0 / l)
    } else {
        v3(0.0, 0.0, 1.0)
    }
}
fn dist(a: V3, b: V3) -> f32 {
    norm(sub(a, b))
}

/// Orthonormal helix frame: `origin` on the axis, `axis` along the helix, `u`/`v` across it.
#[derive(Clone, Copy)]
struct Frame {
    origin: V3,
    axis: V3,
    u: V3,
    v: V3,
}

impl Frame {
    fn new(origin: V3, axis: V3, u_hint: V3) -> Frame {
        let axis = normalize(axis);
        let mut u = sub(u_hint, mul(axis, dot(u_hint, axis)));
        if norm(u) < 1e-4 {
            u = sub(v3(0.0, 1.0, 0.0), mul(axis, dot(v3(0.0, 1.0, 0.0), axis)));
        }
        let u = normalize(u);
        let v = normalize(cross(axis, u));
        Frame { origin, axis, u, v }
    }
    /// Rotate the `u`/`v` basis by `phi` radians around the axis.
    fn twisted(&self, phi: f32) -> Frame {
        let (s, c) = phi.sin_cos();
        Frame {
            origin: self.origin,
            axis: self.axis,
            u: add(mul(self.u, c), mul(self.v, s)),
            v: add(mul(self.v, c), mul(self.u, -s)),
        }
    }
}

enum LoopItem {
    Base(usize),
    Stem(usize, usize),
}

/// Accumulates backbone (`p`) and base-attachment (`b`) positions for each residue.
struct Builder<'a> {
    n: usize,
    seq: &'a [u8],
    pair_of: Vec<Option<usize>>,
    p: Vec<V3>,
    b: Vec<V3>,
}

impl<'a> Builder<'a> {
    /// Place a stem beginning at the pair `(i, j)` inside `frame`; returns
    /// `(stem length in base pairs, number of residues in the enclosed loop)`.
    fn place_closed(&mut self, i: usize, j: usize, frame: Frame) -> (usize, usize) {
        // Count consecutive stacked pairs (i+k, j-k); the first must be (i, j).
        let mut h = 0usize;
        while i + h < j - h && self.pair_of[i + h] == Some(j - h) {
            h += 1;
        }
        if h == 0 {
            return (0, 0);
        }
        for k in 0..h {
            let ang = k as f32 * TWIST_RAD;
            let (s, c) = ang.sin_cos();
            let dir = add(mul(frame.u, c), mul(frame.v, s));
            let mid = add(frame.origin, mul(frame.axis, k as f32 * HELIX_RISE));
            let (a, bb) = (i + k, j - k);
            self.p[a] = add(mid, mul(dir, HELIX_RADIUS));
            self.p[bb] = sub(mid, mul(dir, HELIX_RADIUS));
            self.b[a] = add(mid, mul(dir, BASE_INNER));
            self.b[bb] = sub(mid, mul(dir, BASE_INNER));
        }
        let end = Frame {
            origin: add(frame.origin, mul(frame.axis, h as f32 * HELIX_RISE)),
            ..frame.twisted(h as f32 * TWIST_RAD)
        };
        let (a0, b0) = (i + h, j - h);
        if a0 > b0 || b0 >= self.n {
            return (h, 0);
        }
        self.place_loop(a0, b0, end);
        (h, b0 - a0 + 1)
    }

    /// Place the interior of a closed loop spanning residues `start..=end` in `frame`
    /// (the frame at the exit of the enclosing stem).
    fn place_loop(&mut self, start: usize, end: usize, frame: Frame) {
        let mut items: Vec<LoopItem> = Vec::new();
        let mut k = start;
        while k <= end && k < self.n {
            if let Some(m) = self.pair_of[k] {
                if k < m && m <= end {
                    items.push(LoopItem::Stem(k, m));
                    k = m + 1;
                    continue;
                }
            }
            items.push(LoopItem::Base(k));
            k += 1;
        }
        if items.is_empty() {
            return;
        }
        let has_stem = items.iter().any(|it| matches!(it, LoopItem::Stem(..)));
        // Backbone anchors on the last pair of the enclosing stem.
        let anchor_ok = start >= 1 && end + 1 < self.n;
        if !has_stem {
            let u_bases = items.len();
            let (a, c) = if anchor_ok { (self.p[start - 1], self.p[end + 1]) } else { (frame.origin, frame.origin) };
            let d = sub(c, a);
            let chord = norm(d);
            let height = ((u_bases + 1) as f32 * LOOP_STEP * 0.42).max(chord * 0.42).max(LOOP_STEP);
            let mid = add(a, mul(d, 0.5));
            let centre = add(mid, mul(frame.axis, height * 0.55));
            for (idx, item) in items.iter().enumerate() {
                if let LoopItem::Base(k) = *item {
                    let t = (idx + 1) as f32 / (u_bases + 1) as f32;
                    let pos = add(add(a, mul(d, t)), mul(frame.axis, height * (std::f32::consts::PI * t).sin()));
                    self.p[k] = pos;
                    let toward = normalize(sub(centre, pos));
                    self.b[k] = add(pos, mul(toward, GLYCOSIDIC_LEN));
                }
            }
            return;
        }
        // Multi-branch loop: lay the loop out on a circle around the helix axis and
        // grow child stems radially outward (continuing along the helix direction).
        let slots: usize = items
            .iter()
            .map(|it| match it {
                LoopItem::Base(_) => 1,
                LoopItem::Stem(..) => 2,
            })
            .sum();
        // compact packing: the loop radius grows with the square root of the number of slots
        let radius = ((slots as f32).sqrt() * LOOP_STEP * 0.62).max(HELIX_RADIUS * 0.8);
        let centre = add(frame.origin, mul(frame.axis, radius * 0.35 + 1.5));
        let anchor = if anchor_ok { self.p[start - 1] } else { add(frame.origin, mul(frame.u, HELIX_RADIUS)) };
        let rel = sub(anchor, frame.origin);
        let phi_start = dot(rel, frame.v).atan2(dot(rel, frame.u));
        let dphi = std::f32::consts::TAU / slots.max(1) as f32;
        let radial = |phi: f32| add(mul(frame.u, phi.cos()), mul(frame.v, phi.sin()));
        let mut slot = 0usize;
        for item in &items {
            match *item {
                LoopItem::Base(k) => {
                    let phi = phi_start + (slot as f32 + 0.5) * dphi;
                    let r = radial(phi);
                    let pos = add(centre, mul(r, radius));
                    self.p[k] = pos;
                    self.b[k] = add(pos, mul(normalize(sub(centre, pos)), GLYCOSIDIC_LEN));
                    slot += 1;
                }
                LoopItem::Stem(k, m) => {
                    let phi_mid = phi_start + (slot as f32 + 1.0) * dphi;
                    let r = radial(phi_mid);
                    let origin = add(centre, mul(r, radius));
                    // fan the child helix outwards so the structure grows in three dimensions
                    let child_axis = normalize(add(frame.axis, mul(r, 0.7)));
                    let child = Frame::new(origin, child_axis, r);
                    self.place_closed(k, m, child);
                    slot += 2;
                }
            }
        }
    }

    /// Top-level (external) region: a gentle line of unpaired bases and stems that
    /// grow out of the plane at a slight tilt.
    fn place_external(&mut self) {
        let mut x = 0.0f32;
        let mut k = 0usize;
        while k < self.n {
            if let Some(m) = self.pair_of[k] {
                if k < m {
                    let origin = v3(x + HELIX_RADIUS, 0.0, 0.0);
                    let axis = normalize(v3(0.18, -0.42, 1.0));
                    let frame = Frame::new(origin, axis, v3(1.0, 0.0, 0.0));
                    let (h, _loop_span) = self.place_closed(k, m, frame);
                    // only the stem footprint advances the line: loops and child stems wrap around the
                    // helix axis and do not extend the external region sideways
                    x += 2.0 * HELIX_RADIUS + 7.0 + h as f32 * HELIX_RISE * 0.35;
                    k = m + 1;
                    continue;
                }
            }
            self.p[k] = v3(x + 1.0, 0.0, 0.0);
            self.b[k] = v3(x + 1.0, -1.2, -2.4);
            x += LOOP_STEP;
            k += 1;
        }
    }
}

/// Normalise a base for the model: `T` → `U`, anything that is not A/U/G/C → `N`.
fn model_base(b: u8) -> u8 {
    match b.to_ascii_uppercase() {
        b'A' => b'A',
        b'C' => b'C',
        b'G' => b'G',
        b'T' | b'U' => b'U',
        _ => b'N',
    }
}

/// Build a coarse-grained 3D model from a sequence and its predicted secondary structure.
/// Only the first `fold.len` bases are modelled; pairs reaching past the folded prefix are
/// ignored. The result is centred on the origin.
pub fn build_molecule(title: &str, seq: &[u8], fold: &FoldResult) -> Molecule {
    let n = fold.len.min(seq.len());
    let mut pair_of: Vec<Option<usize>> = vec![None; n];
    let mut pairs: Vec<(usize, usize)> = Vec::new();
    for &(i, j) in &fold.pairs {
        if i < j && j < n && pair_of[i].is_none() && pair_of[j].is_none() {
            pair_of[i] = Some(j);
            pair_of[j] = Some(i);
            pairs.push((i, j));
        }
    }
    pairs.sort_unstable();
    let mut builder = Builder { n, seq: &seq[..n], pair_of, p: vec![v3(0.0, 0.0, 0.0); n], b: vec![v3(0.0, 0.0, 0.0); n] };
    if n > 0 {
        builder.place_external();
    }
    // Centre on the mean backbone position.
    if n > 0 {
        let mut mean = v3(0.0, 0.0, 0.0);
        for pos in &builder.p {
            mean = add(mean, *pos);
        }
        mean = mul(mean, 1.0 / n as f32);
        for pos in builder.p.iter_mut() {
            *pos = sub(*pos, mean);
        }
        for pos in builder.b.iter_mut() {
            *pos = sub(*pos, mean);
        }
    }

    let mut atoms = Vec::with_capacity(n * 2);
    for i in 0..n {
        let res = (model_base(seq[i]) as char).to_string();
        atoms.push(Atom {
            serial: (2 * i + 1) as u32,
            name: "P".to_string(),
            res_name: res.clone(),
            res_seq: i + 1,
            chain: 'A',
            pos: builder.p[i],
            element: "P".to_string(),
        });
        atoms.push(Atom {
            serial: (2 * i + 2) as u32,
            name: "C1'".to_string(),
            res_name: res,
            res_seq: i + 1,
            chain: 'A',
            pos: builder.b[i],
            element: "C".to_string(),
        });
    }
    let mut bonds = Vec::new();
    for i in 0..n {
        bonds.push(Bond { a: 2 * i, b: 2 * i + 1, kind: BondKind::Base });
        if i + 1 < n {
            bonds.push(Bond { a: 2 * i, b: 2 * i + 2, kind: BondKind::Backbone });
        }
    }
    for &(i, j) in &pairs {
        bonds.push(Bond { a: 2 * i + 1, b: 2 * j + 1, kind: BondKind::Pair });
    }
    Molecule { title: title.to_string(), atoms, bonds }
}

/// Parse PDB text (as written by [`Molecule::to_pdb`], or any simple protein/nucleic-acid
/// PDB with `ATOM`/`HETATM` records and optional `CONECT` records) into a [`Molecule`].
pub fn parse_pdb(text: &str) -> Result<Molecule, String> {
    use std::collections::HashMap;
    let field = |line: &str, a: usize, b: usize, ln: usize| -> Result<String, String> {
        line.get(a..b)
            .map(|s| s.trim().to_string())
            .ok_or_else(|| format!("PDB line {} is too short to be a valid record", ln))
    };
    let mut atoms: Vec<Atom> = Vec::new();
    let mut serial_idx: HashMap<u32, usize> = HashMap::new();
    let mut pending_conect: Vec<(u32, u32)> = Vec::new();
    let mut pending_pairs: Vec<(u32, u32)> = Vec::new();
    let mut title = String::new();
    let mut saw_title = false;
    for (idx, raw) in text.lines().enumerate() {
        let ln = idx + 1;
        let line = raw.trim_end();
        let rec = line.get(0..6).unwrap_or(line);
        if rec == "ATOM  " || rec == "HETATM" {
            if line.len() < 54 {
                return Err(format!("PDB line {}: ATOM record is too short", ln));
            }
            let serial: u32 = field(line, 6, 11, ln)?.parse().map_err(|_| format!("PDB line {}: bad atom serial", ln))?;
            let name = field(line, 12, 16, ln)?;
            let res_name = field(line, 17, 20, ln)?;
            let chain = line.get(21..22).and_then(|s| s.chars().next()).unwrap_or('A');
            let res_seq: usize = field(line, 22, 26, ln)?.parse().map_err(|_| format!("PDB line {}: bad residue number", ln))?;
            let x: f32 = field(line, 30, 38, ln)?.parse().map_err(|_| format!("PDB line {}: bad x coordinate", ln))?;
            let y: f32 = field(line, 38, 46, ln)?.parse().map_err(|_| format!("PDB line {}: bad y coordinate", ln))?;
            let z: f32 = field(line, 46, 54, ln)?.parse().map_err(|_| format!("PDB line {}: bad z coordinate", ln))?;
            if !(x.is_finite() && y.is_finite() && z.is_finite()) {
                return Err(format!("PDB line {}: non-finite coordinate", ln));
            }
            let mut element = if line.len() >= 78 { field(line, 76, 78, ln).unwrap_or_default() } else { String::new() };
            if element.is_empty() {
                element = name.chars().find(|c| c.is_ascii_alphabetic()).unwrap_or('C').to_ascii_uppercase().to_string();
            }
            let atom = Atom { serial, name, res_name, res_seq, chain, pos: [x, y, z], element };
            serial_idx.insert(serial, atoms.len());
            atoms.push(atom);
        } else if rec == "CONECT" {
            if line.len() >= 11 {
                let a: u32 = match field(line, 6, 11, ln)?.parse() {
                    Ok(v) => v,
                    Err(_) => continue,
                };
                let mut col = 11usize;
                while col + 5 <= line.len() {
                    if let Ok(b) = line.get(col..col + 5).unwrap_or("").trim().parse::<u32>() {
                        pending_conect.push((a, b));
                    }
                    col += 5;
                }
            }
        } else if rec == "TITLE " {
            let t = line.get(10..).unwrap_or("").trim();
            if !t.is_empty() {
                if saw_title {
                    title.push(' ');
                }
                title.push_str(t);
                saw_title = true;
            }
        } else if let Some(rest) = line.strip_prefix("REMARK 950 PAIR ") {
            let mut it = rest.split_whitespace();
            if let (Some(a), Some(b)) = (it.next(), it.next()) {
                if let (Ok(a), Ok(b)) = (a.parse::<u32>(), b.parse::<u32>()) {
                    pending_pairs.push((a, b));
                }
            }
        }
    }
    if atoms.is_empty() {
        return Err("No ATOM records found — this does not look like a PDB file".to_string());
    }
    if title.is_empty() {
        title = "PDB structure".to_string();
    }
    let mut bonds: Vec<Bond> = Vec::new();
    let mut seen: std::collections::HashSet<(usize, usize, u8)> = std::collections::HashSet::new();
    let mut push_bond = |a: usize, b: usize, kind: BondKind| {
        if a == b {
            return;
        }
        let key = (a.min(b), a.max(b), kind as u8);
        if seen.insert(key) {
            bonds.push(Bond { a: key.0, b: key.1, kind });
        }
    };
    for (sa, sb) in pending_conect {
        if let (Some(&a), Some(&b)) = (serial_idx.get(&sa), serial_idx.get(&sb)) {
            let kind = match (atoms[a].name.as_str(), atoms[b].name.as_str()) {
                ("P", "P") => BondKind::Backbone,
                ("P", "C1'") | ("C1'", "P") => BondKind::Base,
                _ => BondKind::Pair,
            };
            push_bond(a, b, kind);
        }
    }
    for (sa, sb) in pending_pairs {
        if let (Some(&a), Some(&b)) = (serial_idx.get(&sa), serial_idx.get(&sb)) {
            push_bond(a, b, BondKind::Pair);
        }
    }
    Ok(Molecule { title, atoms, bonds })
}

/// Sanity check used by tests and the pipeline: every coordinate is finite and every
/// bond refers to existing atoms.
pub fn validate(mol: &Molecule) -> Result<(), String> {
    for a in &mol.atoms {
        if !(a.pos[0].is_finite() && a.pos[1].is_finite() && a.pos[2].is_finite()) {
            return Err(format!("atom {} has a non-finite coordinate", a.serial));
        }
    }
    for b in &mol.bonds {
        if b.a >= mol.atoms.len() || b.b >= mol.atoms.len() || b.a == b.b {
            return Err("bond refers to a missing atom".to_string());
        }
    }
    Ok(())
}

/// True when the dot-bracket string respects the minimum hairpin size of the folder.
pub fn hairpin_ok(dot_bracket: &[u8]) -> bool {
    let mut stack: Vec<usize> = Vec::new();
    for (i, &c) in dot_bracket.iter().enumerate() {
        match c {
            b'(' => stack.push(i),
            b')' => {
                if let Some(open) = stack.pop() {
                    if i - open < MIN_HAIRPIN + 1 {
                        return false;
                    }
                }
            }
            _ => {}
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rnafold;

    const SEQ: &[u8] = b"GGGGAAAACCCCGGGGUUUUCCCC";

    #[test]
    fn builds_two_atoms_per_residue_with_valid_bonds() {
        let fold = rnafold::fold(SEQ);
        assert!(fold.pair_count() >= 4);
        let mol = build_molecule("test hairpin", SEQ, &fold);
        assert_eq!(mol.atoms.len(), 2 * fold.len);
        assert_eq!(mol.residue_count(), fold.len);
        assert!(validate(&mol).is_ok());
        for (i, a) in mol.atoms.iter().enumerate() {
            assert_eq!(a.serial as usize, i + 1);
            assert_eq!(a.res_seq, i / 2 + 1);
            assert_eq!(a.chain, 'A');
            let finite = a.pos.iter().all(|v| v.is_finite());
            assert!(finite, "atom {} has a bad coordinate", a.serial);
        }
        assert_eq!(mol.atoms[0].name, "P");
        assert_eq!(mol.atoms[1].name, "C1'");
        assert_eq!(mol.atoms[1].res_name, "G");
        // T is modelled as U
        let with_t = build_molecule("t", b"GGGGTTTTCCCC", &rnafold::fold(b"GGGGTTTTCCCC"));
        assert!(with_t.atoms.iter().any(|a| a.res_name == "U"));
        assert!(!with_t.atoms.iter().any(|a| a.res_name == "T"));
        // bond inventory: one base + one backbone link per residue, one pair per base pair
        let nb = mol.bonds.iter().filter(|b| b.kind == BondKind::Backbone).count();
        let nbase = mol.bonds.iter().filter(|b| b.kind == BondKind::Base).count();
        let npair = mol.bonds.iter().filter(|b| b.kind == BondKind::Pair).count();
        assert_eq!(nb, fold.len - 1);
        assert_eq!(nbase, fold.len);
        assert_eq!(npair, fold.pair_count());
    }

    #[test]
    fn stems_are_helical_and_loops_close_the_chain() {
        let fold = rnafold::fold(b"GGGGAAAACCCC");
        assert_eq!(fold.dot_bracket_string(), "((((....))))");
        let mol = build_molecule("hairpin", b"GGGGAAAACCCC", &fold);
        let p = |i: usize| mol.atoms[2 * i].pos;
        // consecutive backbone beads are bonded and within a plausible distance
        for i in 0..fold.len - 1 {
            let d = dist(p(i), p(i + 1));
            assert!(d > 1.0 && d < 22.0, "backbone step {} is {} Å", i, d);
        }
        // the two strands of the stem sit opposite each other across the axis
        let (c, r) = mol.center_and_radius();
        assert!(r > 5.0 && r < 40.0, "model radius {}", r);
        assert!(c.iter().all(|v| v.is_finite()));
        // paired C1' atoms point towards each other (closer than the P atoms)
        for &(i, j) in &fold.pairs {
            let bp = dist(mol.atoms[2 * i + 1].pos, mol.atoms[2 * j + 1].pos);
            let pp = dist(p(i), p(j));
            assert!(bp < pp, "pair ({}, {}): C1' distance {} should be below P distance {}", i, j, bp, pp);
        }
        // hairpin bases bulge away from the stem end
        let stem_mid_z = 0.5 * (p(0)[2] + p(3)[2]);
        let loop_z = p(5)[2];
        assert!((loop_z - stem_mid_z).abs() > 1.0);
    }

    #[test]
    fn handles_multibranch_loops_and_unpaired_ends() {
        // two hairpins joined by a linker, plus unpaired tails: a multi-loop with 2 stems
        let seq = b"AAAAAGGGGAAAACCCCAGGGGAAAACCCCAAAA";
        let fold = rnafold::fold(seq);
        let mol = build_molecule("two hairpins", seq, &fold);
        assert_eq!(mol.atoms.len(), 2 * seq.len());
        assert!(validate(&mol).is_ok());
        let (_, r) = mol.center_and_radius();
        assert!(r.is_finite() && r > 5.0);
        // all-unpaired sequence still produces a linear, valid model
        let open = rnafold::fold(b"AAAAAAAAAAAA");
        assert_eq!(open.pair_count(), 0);
        let lin = build_molecule("open", b"AAAAAAAAAAAA", &open);
        assert_eq!(lin.atoms.len(), 24);
        assert!(validate(&lin).is_ok());
        for i in 0..11 {
            let d = dist(lin.atoms[2 * i].pos, lin.atoms[2 * (i + 1)].pos);
            assert!((d - LOOP_STEP).abs() < 0.01);
        }
        // empty input is handled without panicking
        let empty = rnafold::fold(b"");
        let none = build_molecule("empty", b"", &empty);
        assert!(none.atoms.is_empty());
        assert!(none.to_pdb().contains("END"));
    }

    #[test]
    fn pdb_round_trip_preserves_atoms_and_bonds() {
        let fold = rnafold::fold(SEQ);
        let mol = build_molecule("round trip", SEQ, &fold);
        let pdb = mol.to_pdb();
        assert!(pdb.starts_with("HEADER"));
        assert!(pdb.contains("ATOM  "));
        assert!(pdb.contains("CONECT"));
        assert!(pdb.contains("REMARK 950 PAIR"));
        assert!(pdb.trim_end().ends_with("END"));
        // fixed-width columns: coordinates sit in columns 31-54
        for line in pdb.lines().filter(|l| l.starts_with("ATOM  ")) {
            assert_eq!(line.len(), 78, "ATOM line has {} columns: {:?}", line.len(), line);
            assert_eq!(&line[12..16], if &line[12..16] == " P  " { " P  " } else { " C1'" });
            assert!(line[30..38].trim().parse::<f32>().is_ok());
        }
        let back = parse_pdb(&pdb).expect("parse own PDB");
        assert_eq!(back.atoms.len(), mol.atoms.len());
        assert_eq!(back.title, "ROUND TRIP");
        for (a, b) in mol.atoms.iter().zip(back.atoms.iter()) {
            assert_eq!(a.serial, b.serial);
            assert_eq!(a.name, b.name);
            assert_eq!(a.res_name, b.res_name);
            assert_eq!(a.res_seq, b.res_seq);
            for k in 0..3 {
                assert!((a.pos[k] - b.pos[k]).abs() < 0.0011, "coordinate drift for atom {}", a.serial);
            }
        }
        assert_eq!(back.bonds.len(), mol.bonds.len());
        for kind in [BondKind::Backbone, BondKind::Base, BondKind::Pair] {
            assert_eq!(
                back.bonds.iter().filter(|b| b.kind == kind).count(),
                mol.bonds.iter().filter(|b| b.kind == kind).count(),
                "bond kind {:?} lost in round trip",
                kind
            );
        }
    }

    #[test]
    fn parse_pdb_reports_bad_input() {
        assert!(parse_pdb("").is_err());
        assert!(parse_pdb("HEADER    nothing here\nEND\n").unwrap_err().contains("No ATOM"));
        let bad = "ATOM      1  P     A A   1       0.000   0.000   0.000  1.00  0.00           P\n";
        let ok = parse_pdb(bad).expect("minimal ATOM line parses");
        assert_eq!(ok.atoms.len(), 1);
        assert_eq!(ok.atoms[0].pos, [0.0, 0.0, 0.0]);
        assert!(parse_pdb("ATOM      1  P     A A   1      NOTANUM   0.000   0.000  1.00  0.00           P\n").is_err());
        let nan = "ATOM      1  P     A A   1         NaN   0.000   0.000  1.00  0.00           P\n";
        assert!(parse_pdb(nan).unwrap_err().contains("non-finite"));
    }

    #[test]
    fn hairpin_rule_helper() {
        assert!(hairpin_ok(b"((((....))))"));
        assert!(hairpin_ok(b"((...))"));
        assert!(!hairpin_ok(b"((..))"));
    }
}
