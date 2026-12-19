//! Gateway®-style site-specific recombination cloning (BP and LR reactions).
//!
//! Recombination takes place between attachment sites that share a common core sequence:
//!
//! * **BP reaction** – `attB × attP → attL + attR`. A linear attB-flanked PCR product or fragment
//!   recombines with a circular donor vector whose attP sites flank a ccdB cassette. The insert
//!   replaces the cassette and becomes an entry clone flanked by attL sites.
//! * **LR reaction** – `attL × attR → attB + attP`. An entry clone (attL sites) recombines with a
//!   circular destination vector (attR sites) to give an expression clone flanked by attB sites.
//!
//! A site only recombines with a partner of the same number (attB1 with attP1, attL2 with attR2,
//! …). The engine cuts every molecule at the crossover point inside the shared core, swaps the
//! ends and walks the pieces back into molecules, so linear and circular fragments of any
//! topology combine correctly. Source coordinates are tracked per base run, which lets features
//! land on the product and lets a circular product keep the vector's origin.

use crate::model::{DnaDoc, Feature, Segment};
use crate::sequtil;

/// Colour used for Gateway attachment-site annotations (same as the common-feature database).
pub const SITE_COLOR: &str = "#31849b";
const MAX_TEMPLATE_LEN: usize = 232;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SiteKind {
    B,
    P,
    L,
    R,
}

impl SiteKind {
    pub fn code(self) -> char {
        match self {
            SiteKind::B => 'B',
            SiteKind::P => 'P',
            SiteKind::L => 'L',
            SiteKind::R => 'R',
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            SiteKind::B => "attB",
            SiteKind::P => "attP",
            SiteKind::L => "attL",
            SiteKind::R => "attR",
        }
    }
}

/// One known attachment-site sequence. `cut` is the crossover offset (bases from the site's
/// 5' end) where the shared core starts; the first part of the site stays with the 5' side of
/// the molecule and the rest moves to the recombination partner.
pub struct SiteTemplate {
    pub kind: SiteKind,
    pub number: u8,
    pub cut: usize,
    pub seq: &'static str,
}

/// Attachment-site sequences recognised in DNA fragments: the canonical sites and the common
/// variants found in Gateway donor, entry and destination vectors. Longer templates are tried
/// first when matches overlap, so an attP site is never reported as a bare attB core.
pub static SITE_TEMPLATES: &[SiteTemplate] = &[
    SiteTemplate { kind: SiteKind::B, number: 1, cut: 4, seq: "CAAGTTTGTACAAAAAAGCAG" },
    SiteTemplate { kind: SiteKind::B, number: 1, cut: 5, seq: "ACAAGTTTGTACAAAAAAGCAGGCT" },
    SiteTemplate { kind: SiteKind::B, number: 2, cut: 2, seq: "CCACTTTGTACAAGAAAGCTG" },
    SiteTemplate { kind: SiteKind::B, number: 2, cut: 3, seq: "ACCACTTTGTACAAGAAAGCTGGGT" },
    SiteTemplate { kind: SiteKind::B, number: 3, cut: 0, seq: "CAACTTTGTATAATAAAGTTG" },
    SiteTemplate { kind: SiteKind::B, number: 4, cut: 0, seq: "CAACTTTGTATAGAAAAGTTG" },
    SiteTemplate { kind: SiteKind::B, number: 5, cut: 0, seq: "CAACTTTGTATACAAAAGTTG" },
    SiteTemplate { kind: SiteKind::B, number: 6, cut: 0, seq: "CAACTTTGTATTAAAAAGTTG" },
    SiteTemplate { kind: SiteKind::P, number: 1, cut: 79, seq: "AAATAATGATTTTATTTTGACTGATAGTGACCTGTTCGTTGCAACAAATTGATAAGCAATGCTTTTTTATAATGCCAACTTTGTACAAAAAAGTTGAACGAGAAACGTAAAATGATATAAATATCAATATATTAAATTAGATTTTGCATAAAAAACAGACTACATAATACTGTAAAACACAACATATGCAGTCACTATGAATCAACTACTTAGATGGTATTAGTGACCTGTA" },
    SiteTemplate { kind: SiteKind::P, number: 1, cut: 79, seq: "AAATAATGATTTTATTTTGACTGATAGTGACCTGTTCGTTGCAACAAATTGATGAGCAATGCTTTTTTATAATGCCAACTTTGTACAAAAAAGCTGAACGAGAAACGTAAAATGATATAAATATCAATATATTAAATTAGATTTTGCATAAAAAACAGACTACATAATACTGTAAAACACAACATATCCAGTCACTATGAATCAACTACTTAGATGGTATTAGTGACCTGTA" },
    SiteTemplate { kind: SiteKind::P, number: 1, cut: 79, seq: "AAATAATGATTTTATTTTGACTGATAGTGACCTGTTCGTTGCAACAAATTGATGAGCAATGCTTTTTTATAATGCCAAGTTTGTACAAAAAAGCAGAACGAGAAACGTAAAATGATATAAATATCAATATATTAAATTAGATTTTGCATAAAAAACAGACTACATAATACTGTAAAACACAACATATCCAGTCACTATGAATCAACTACTTAGATGGTATTAGTGACCTGTA" },
    SiteTemplate { kind: SiteKind::P, number: 1, cut: 79, seq: "AAATAATGATTTTATTTTGACTGATAGTGACCTGTTCGTTGCAACACATTGATGAGCAATGCTTTTTTATAATGCCAACTTTGTACAAAAAAGCTGAACGAGAAACGTAAAATGATATAAATATCAATATATTAAATTAGATTTTGCATAAAAAACAGACTACATAATACTGTAAAACACAACATATCCAGTCACTATGAATCAACTACTTAGATGGTATTAGTGACCTGTA" },
    SiteTemplate { kind: SiteKind::P, number: 2, cut: 77, seq: "AAATAATGATTTTATTTTGACTGATAGTGACCTGTTCGTTGCAACAAATTGATAAGCAATGCTTTCTTATAATGCCAACTTTGTACAAGAAAGCTGAACGAGAAACGTAAAATGATATAAATATCAATATATTAAATTAGATTTTGCATAAAAAACAGACTACATAATACTGTAAAACACAACATATCCAGTCACTATGAATCAACTACTTAGATGGTATTAGTGACCTGTA" },
    SiteTemplate { kind: SiteKind::P, number: 2, cut: 77, seq: "AAATAATGATTTTATTTTGACTGATAGTGACCTGTTCGTTGCAACAAATTGATAAGCAATGCTTTCTTATAATGCCCACTTTGTACAAGAAAGCTGAACGAGAAACGTAAAATGATATAAATATCAATATATTAAATTAGATTTTGCATAAAAAACAGACTACATAATACTGTAAAACACAACATATCCAGTCACTATGAATCAACTACTTAGATGGTATTAGTGACCTGTA" },
    SiteTemplate { kind: SiteKind::P, number: 2, cut: 77, seq: "AAATAATGATTTTATTTTGACTGATAGTGACCTGTTCGTTGCAACAAATTGATAAGCAATGCTTTTTTATAATGCCAACTTTGTACAAGAAAGTTGAACGAGAAACGTAAAATGATATAAATATCAATATATTAAATTAGATTTTGCATAAAAAACAGACTACATAATACTGTAAAACACAACATATGCAGTCACTATGAATCAACTACTTAGATGGTATTAGTGACCTGTA" },
    SiteTemplate { kind: SiteKind::P, number: 3, cut: 75, seq: "AAATAATGATTTTATTTTGACTGATAGTGACCTGTTCGTTGCAACAAATTGATAAGCAATGCTTTTTTATAATGCCAACTTTGTATAATAAAGTTGAACGAGAAACGTAAAATGATATAAATATCAATATATTAAATTAGATTTTGCATAAAAAACAGACTACATAATACTGTAAAACACAACATATGCAGTCACTATGAATCAACTACTTAGATGGTATTAGTGACCTGTA" },
    SiteTemplate { kind: SiteKind::P, number: 3, cut: 75, seq: "AAATAATGATTTTATTTTGACTGATAGTGACCTGTTCGTTGCAACAAATTGATGAGCAATGCTTTTTTATAATGCCAACTTTGTATAATAAAGTTGAACGAGAAACGTAAAATGATATAAATATCAATATATTAAATTAGATTTTGCATAAAAAACAGACTACATAATACTGTAAAACACAACATATCCAGTCACTATGAATCAACTACTTAGATGGTATTAGTGACCTGTA" },
    SiteTemplate { kind: SiteKind::P, number: 4, cut: 75, seq: "AAATAATGATTTTATTTTGACTGATAGTGACCTGTTCGTTGCAACAAATTGATAAGCAATGCTTTCTTATAATGCCAACTTTGTATAGAAAAGTTGAACGAGAAACGTAAAATGATATAAATATCAATATATTAAATTAGATTTTGCATAAAAAACAGACTACATAATACTGTAAAACACAACATATCCAGTCACTATGAATCAACTACTTAGATGGTATTAGTGACCTGTA" },
    SiteTemplate { kind: SiteKind::P, number: 4, cut: 75, seq: "AAATAATGATTTTATTTTGACTGATAGTGACCTGTTCGTTGCAACAAATTGATAAGCAATGCTTTTTTATAATGCCAACTTTGTATAGAAAAGTTGAACGAGAAACGTAAAATGATATAAATATCAATATATTAAATTAGATTTTGCATAAAAAACAGACTACATAATACTGTAAAACACAACATATGCAGTCACTATGAATCAACTACTTAGATGGTATTAGTGACCTGTA" },
    SiteTemplate { kind: SiteKind::P, number: 5, cut: 75, seq: "AAATAATGATTTTATTTTGACTGATAGTGACCTGTTCGTTGCAACAAATTGATGAGCAATGCTTTTTTATAATGCCAACTTTGTATACAAAAGTTGAACGAGAAACGTAAAATGATATAAATATCAATATATTAAATTAGATTTTGCATAAAAAACAGACTACATAATACTGTAAAACACAACATATCCAGTCACTATGAATCAACTACTTAGATGGTATTAGTGACCTGTA" },
    SiteTemplate { kind: SiteKind::P, number: 6, cut: 75, seq: "AAATAATGATTTTATTTTGACTGATAGTGACCTGTTCGTTGCAACAAATTGATAAGCAATGCTTTCTTATAATGCCAACTTTGTATTAAAAAGTTGAACGAGAAACGTAAAATGATATAAATATCAATATATTAAATTAGATTTTGCATAAAAAACAGACTACATAATACTGTAAAACACAACATATCCAGTCACTATGAATCAACTACTTAGATGGTATTAGTGACCTGTA" },
    SiteTemplate { kind: SiteKind::L, number: 1, cut: 79, seq: "AAATAATGATTTTATTTTGACTGATAGTGACCTGTTCGTTGCAACAAATTGATGAGCAATGCTTTTTTATAATGCCAACTTTGTACAAAAAAGCAGGCT" },
    SiteTemplate { kind: SiteKind::L, number: 1, cut: 80, seq: "CAAATAATGATTTTATTTTGACTGATAGTGACCTGTTCGTTGCAACAAATTGATGAGCAATGCTTTTTTATAATGCCAACTTTGTACAAAAAAGCAGGC" },
    SiteTemplate { kind: SiteKind::L, number: 1, cut: 80, seq: "CAAATAATGATTTTATTTTGACTGATAGTGACCTGTTCGTTGCAACAAATTGATAAGCAATGCTTTTTTATAATGCCAACTTTGTACAAAAAAGCAGGCT" },
    SiteTemplate { kind: SiteKind::L, number: 1, cut: 80, seq: "CAAATAATGATTTTATTTTGACTGATAGTGACCTGTTCGTTGCAACAAATTGATGAGCAATGCTTTTTTATAATGCCAACTTTGTACAAAAAAGCAGGCT" },
    SiteTemplate { kind: SiteKind::L, number: 2, cut: 77, seq: "AAATAATGATTTTATTTTGACTGATAGTGACCTGTTCGTTGCAACAAATTGATAAGCAATGCTTTCTTATAATGCCAACTTTGTACAAGAAAGCTGGGT" },
    SiteTemplate { kind: SiteKind::L, number: 2, cut: 78, seq: "CAAATAATGATTTTATTTTGACTGATAGTGACCTGTTCGTTGCAACAAATTGATAAGCAATGCTTTCTTATAATGCCAACTTTGTACAAGAAAGCTGGGT" },
    SiteTemplate { kind: SiteKind::L, number: 2, cut: 78, seq: "CAAATAATGATTTTATTTTGACTGATAGTGACCTGTTCGTTGCAACAAATTGATAAGCAATGCTTTCTTATAATGCCAACTTTGTACAAGAAAGCTGTCT" },
    SiteTemplate { kind: SiteKind::L, number: 2, cut: 78, seq: "CAAATAATGATTTTATTTTGACTGATAGTGACCTGTTCGTTGCAACAAATTGATGAGCAATTATTTTTTATAATGCCAACTTTGTACAAGAAAGCTGGGT" },
    SiteTemplate { kind: SiteKind::L, number: 3, cut: 75, seq: "AAATAATGATTTTATTTTGACTGATAGTGACCTGTTCGTTGCAACAAATTGATGAGCAATGCTTTTTTATAATGCCAACTTTGTATAATAAAGTTG" },
    SiteTemplate { kind: SiteKind::L, number: 4, cut: 75, seq: "AAATAATGATTTTATTTTGACTGATAGTGACCTGTTCGTTGCAACAAATTGATAAGCAATGCTTTCTTATAATGCCAACTTTGTATAGAAAAGTTG" },
    SiteTemplate { kind: SiteKind::L, number: 5, cut: 75, seq: "AAATAATGATTTTATTTTGACTGATAGTGACCTGTTCGTTGCAACAAATTGATGAGCAATGCTTTTTTATAATGCCAACTTTGTATACAAAAGTTG" },
    SiteTemplate { kind: SiteKind::L, number: 6, cut: 75, seq: "AAATAATGATTTTATTTTGACTGATAGTGACCTGTTCGTTGCAACAAATTGATAAGCAATGCTTTCTTATAATGCCAACTTTGTATTAAAAAGTTG" },
    SiteTemplate { kind: SiteKind::R, number: 1, cut: 5, seq: "ACAAGTTTGTACAAAAAAGCTGAACGAGAAACGTAAAATGATATAAATATCAATATATTAAATTAGATTTTGCATAAAAAACAGACTACATAATACTGTAAAACACAACATATCCAGTCA" },
    SiteTemplate { kind: SiteKind::R, number: 1, cut: 5, seq: "ACAAGTTTGTACAAAAAAGCTGAACGAGAAACGTAAAATGATATAAATATCAATATATTAAATTAGATTTTGCATAAAAAACAGACTACATAATACTGTAAAACACAACATATCCAGTCACTATG" },
    SiteTemplate { kind: SiteKind::R, number: 2, cut: 3, seq: "ACCACTTTGTACAAGAAAGCTGAACGAGAAACGTAAAATGATATAAATATCAATATATTAAATTAGATTTTGCATAAAAAACAGACTACATAATACTGTAAAACACAACATATCCAGTCACTATG" },
    SiteTemplate { kind: SiteKind::R, number: 3, cut: 0, seq: "CAACTTTGTATAATAAAGTTGAACGAGAAACGTAAAATGATATAAATATCAATATATTAAATTAGATTTTGCATAAAAAACAGACTACATAATACTGTAAAACACAACATATCCAGTCACTATG" },
    SiteTemplate { kind: SiteKind::R, number: 4, cut: 0, seq: "CAACTTTGTATAGAAAAGTTGAACGAGAAACGTAAAATGATATAAATATCAATATATTAAATTAGATTTTGCATAAAAAACAGACTACATAATACTGTAAAACACAACATATCCAGTCACTATG" },
    SiteTemplate { kind: SiteKind::R, number: 4, cut: 1, seq: "CCAACTTTGTATAGAAAAGTTGAACGAGAAACGTAAAATGATATAAATATCAATATATTAAATTAGATTTTGCATAAAAAACAGACTACATAATACTGTAAAACACAACATATCCAGTCACTATG" },
    SiteTemplate { kind: SiteKind::R, number: 4, cut: 1, seq: "TCAACTTTGTATAGAAAAGTTGAACGAGAAACGTAAAATGATATAAATATCAATATATTAAATTAGATTTTGCATAAAAAACAGACTACATAATACTGTAAAACACAACATATCCAGTCACTATG" },
    SiteTemplate { kind: SiteKind::R, number: 5, cut: 0, seq: "CAACTTTGTATACAAAAGTTGAACGAGAAACGTAAAATGATATAAATATCAATATATTAAATTAGATTTTGCATAAAAAACAGACTACATAATACTGTAAAACACAACATATCCAGTCACTATG" },
    SiteTemplate { kind: SiteKind::R, number: 6, cut: 0, seq: "CAACTTTGTATTAAAAAGTTGAACGAGAAACGTAAAATGATATAAATATCAATATATTAAATTAGATTTTGCATAAAAAACAGACTACATAATACTGTAAAACACAACATATCCAGTCACTATG" },
];

/// A site found in a DNA sequence (top-strand coordinates).
#[derive(Clone, Debug, PartialEq)]
pub struct SiteHit {
    pub kind: SiteKind,
    pub number: u8,
    /// First base of the site on the top strand (0-based).
    pub start: usize,
    /// End of the site on the top strand, exclusive. A site spanning the origin of a circular
    /// molecule has `end < start` (and `wraps == true`).
    pub end: usize,
    /// +1 when the site reads 5'→3' on the top strand, -1 when it lies on the bottom strand.
    pub strand: i8,
    /// Top-strand position of the crossover point (between `cut - 1` and `cut`).
    pub cut: usize,
    pub template_len: usize,
    pub wraps: bool,
}

impl SiteHit {
    pub fn name(&self) -> String {
        format!("att{}{}", self.kind.code(), self.number)
    }
    pub fn len(&self) -> usize {
        self.template_len
    }
    pub fn is_empty(&self) -> bool {
        self.template_len == 0
    }
}

/// Find every attachment site in `seq`. Overlapping matches are resolved in favour of the
/// longest template.
pub fn find_sites(seq: &[u8], circular: bool) -> Vec<SiteHit> {
    let n = seq.len();
    if n == 0 {
        return Vec::new();
    }
    let up: Vec<u8> = seq.iter().map(|b| b.to_ascii_uppercase()).collect();
    let mut ext = up.clone();
    if circular {
        let extra = (MAX_TEMPLATE_LEN - 1).min(n);
        ext.extend_from_slice(&up[..extra]);
    }
    let mut hits: Vec<SiteHit> = Vec::new();
    for t in SITE_TEMPLATES {
        let pat = t.seq.as_bytes();
        let plen = pat.len();
        if plen > ext.len() {
            continue;
        }
        let rpat = sequtil::revcomp(pat);
        for (strand, p) in [(1i8, pat), (-1i8, &rpat[..])] {
            let last = ext.len() - plen;
            for i in 0..=last {
                if i >= n {
                    break;
                }
                if &ext[i..i + plen] != p {
                    continue;
                }
                let end_full = i + plen;
                let wraps = end_full > n;
                let end = if wraps { end_full - n } else { end_full };
                let cut = if strand > 0 { (i + t.cut) % n } else { (i + plen - t.cut) % n };
                hits.push(SiteHit { kind: t.kind, number: t.number, start: i, end, strand, cut, template_len: plen, wraps });
            }
        }
    }
    // longest match wins where sites overlap
    hits.sort_by(|a, b| b.template_len.cmp(&a.template_len).then(a.start.cmp(&b.start)));
    let mut used = vec![false; n];
    let mut kept: Vec<SiteHit> = Vec::new();
    for h in hits {
        let mut free = true;
        for k in 0..h.template_len {
            if used[(h.start + k) % n] {
                free = false;
                break;
            }
        }
        if !free {
            continue;
        }
        for k in 0..h.template_len {
            used[(h.start + k) % n] = true;
        }
        kept.push(h);
    }
    kept.sort_by(|a, b| a.start.cmp(&b.start));
    kept
}

/// The two Gateway cloning reactions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reaction {
    Bp,
    Lr,
}

impl Reaction {
    pub const ALL: [Reaction; 2] = [Reaction::Bp, Reaction::Lr];

    pub fn label(self) -> &'static str {
        match self {
            Reaction::Bp => "BP",
            Reaction::Lr => "LR",
        }
    }
    /// Site kind carried by the vector (donor for BP, destination for LR).
    pub fn vector_kind(self) -> SiteKind {
        match self {
            Reaction::Bp => SiteKind::P,
            Reaction::Lr => SiteKind::R,
        }
    }
    /// Site kind carried by the insert (attB fragment for BP, entry clone for LR).
    pub fn insert_kind(self) -> SiteKind {
        match self {
            Reaction::Bp => SiteKind::B,
            Reaction::Lr => SiteKind::L,
        }
    }
    /// Site kind flanking the cloned insert in the main product.
    pub fn product_kind(self) -> SiteKind {
        match self {
            Reaction::Bp => SiteKind::L,
            Reaction::Lr => SiteKind::B,
        }
    }
    /// Site kind flanking the replaced cassette in the byproduct.
    pub fn byproduct_kind(self) -> SiteKind {
        match self {
            Reaction::Bp => SiteKind::R,
            Reaction::Lr => SiteKind::P,
        }
    }
    fn pair(self, a: SiteKind, b: SiteKind) -> bool {
        match self {
            Reaction::Bp => (a == SiteKind::B && b == SiteKind::P) || (a == SiteKind::P && b == SiteKind::B),
            Reaction::Lr => (a == SiteKind::L && b == SiteKind::R) || (a == SiteKind::R && b == SiteKind::L),
        }
    }
}

// ---------------------------------------------------------------------
// Recombination machinery
// ---------------------------------------------------------------------

/// A contiguous stretch of a product traced back to a source molecule (0 = vector, 1 = insert).
#[derive(Clone, Debug, PartialEq)]
struct Run {
    src: u8,
    start: usize,
    end: usize,
    rev: bool,
}

fn rc_runs(runs: &[Run]) -> Vec<Run> {
    runs.iter().rev().map(|r| Run { src: r.src, start: r.start, end: r.end, rev: !r.rev }).collect()
}

fn runs_len(runs: &[Run]) -> usize {
    runs.iter().map(|r| r.end.saturating_sub(r.start)).sum()
}

/// The part of `runs` that covers positions `[a, b)` of the molecule sequence.
fn section_runs(runs: &[Run], a: usize, b: usize) -> Vec<Run> {
    let mut out = Vec::new();
    if a >= b {
        return out;
    }
    let mut pos = 0usize;
    for r in runs {
        let rlen = r.end.saturating_sub(r.start);
        let r_start = pos;
        let r_end = pos + rlen;
        pos = r_end;
        let lo = a.max(r_start);
        let hi = b.min(r_end);
        if lo >= hi {
            continue;
        }
        let lo_rel = lo - r_start;
        let hi_rel = hi - r_start;
        if !r.rev {
            out.push(Run { src: r.src, start: r.start + lo_rel, end: r.start + hi_rel, rev: false });
        } else {
            out.push(Run { src: r.src, start: r.start + (rlen - hi_rel), end: r.start + (rlen - lo_rel), rev: true });
        }
    }
    out
}

#[derive(Clone, Debug)]
struct Mol {
    seq: Vec<u8>,
    circular: bool,
    runs: Vec<Run>,
}

fn flip_mol(m: &mut Mol) {
    m.seq = sequtil::revcomp(&m.seq);
    m.runs = rc_runs(&m.runs);
}

fn rotate_mol(m: &mut Mol, k: usize) {
    let n = m.seq.len();
    if n == 0 || k % n == 0 {
        return;
    }
    let k = k % n;
    let mut s = Vec::with_capacity(n);
    s.extend_from_slice(&m.seq[k..]);
    s.extend_from_slice(&m.seq[..k]);
    let mut r = section_runs(&m.runs, k, n);
    r.extend(section_runs(&m.runs, 0, k));
    m.seq = s;
    m.runs = r;
}

#[derive(Clone, Debug)]
struct Piece {
    seq: Vec<u8>,
    runs: Vec<Run>,
}

fn flip_site(s: &SiteHit, len: usize) -> SiteHit {
    let mut f = s.clone();
    f.cut = (2 * len - s.cut) % len;
    f.strand = -s.strand;
    f
}

/// Record which physical ends of the freshly cut pieces carry the site's left half (the 5' side
/// of the crossover in the site's own orientation) and right half. Each end is encoded as
/// `piece * 2 + side` with side 0 = left end, 1 = right end.
fn set_site_ends(ends: &mut (usize, usize), strand: i8, left_of: (usize, usize), right_of: (usize, usize)) {
    let lo = left_of.0 * 2 + left_of.1;
    let ro = right_of.0 * 2 + right_of.1;
    if strand > 0 {
        *ends = (lo, ro);
    } else {
        *ends = (ro, lo);
    }
}

fn walk_piece(start_p: usize, start_enter: u8, pieces: &[Piece], glue: &[Option<usize>], visited: &mut [bool]) -> Mol {
    let mut seq: Vec<u8> = Vec::new();
    let mut runs: Vec<Run> = Vec::new();
    let mut p = start_p;
    let mut ent = start_enter;
    let mut circ = false;
    loop {
        visited[p] = true;
        if ent == 0 {
            seq.extend_from_slice(&pieces[p].seq);
            runs.extend(pieces[p].runs.iter().cloned());
        } else {
            seq.extend_from_slice(&sequtil::revcomp(&pieces[p].seq));
            runs.extend(rc_runs(&pieces[p].runs));
        }
        let exit = 1 - ent;
        match glue[p * 2 + exit as usize] {
            None => break,
            Some(e) => {
                let np = e / 2;
                let nside = (e % 2) as u8;
                if np == start_p && nside == start_enter {
                    circ = true;
                    break;
                }
                p = np;
                ent = nside;
            }
        }
    }
    Mol { seq, circular: circ, runs }
}

/// Recombine site `sa` on molecule `ia` with site `sb` on molecule `ib` (possibly the same
/// molecule). Returns the molecules that replace the two cut molecules.
fn apply_event(mols: &[Mol], ia: usize, sa: &SiteHit, ib: usize, sb: &SiteHit) -> Vec<Mol> {
    let same = ia == ib;
    let slots = if same { 1 } else { 2 };
    let idxs: [usize; 2] = if same { [ia, ia] } else { [ia, ib] };
    let mut a = sa.clone();
    let mut b = sb.clone();
    let mut flips = [false; 2];
    for key in 0..2usize {
        let slot = if key == 0 || same { 0 } else { 1 };
        let st = if key == 0 { a.strand } else { b.strand };
        if st < 0 && !flips[slot] {
            flips[slot] = true;
            let l = mols[idxs[slot]].seq.len();
            if key == 0 {
                a = flip_site(&a, l);
            } else {
                b = flip_site(&b, l);
            }
            if same {
                if key == 0 {
                    b = flip_site(&b, l);
                } else {
                    a = flip_site(&a, l);
                }
            }
        }
    }
    let mut pieces: Vec<Piece> = Vec::new();
    // (end carrying the site's left half, end carrying the site's right half)
    let mut site_ends: [(usize, usize); 2] = [(0, 0), (0, 0)];
    for slot in 0..slots {
        let mi = idxs[slot];
        let orig = &mols[mi];
        let seq: Vec<u8> = if flips[slot] { sequtil::revcomp(&orig.seq) } else { orig.seq.clone() };
        let runs: Vec<Run> = if flips[slot] { rc_runs(&orig.runs) } else { orig.runs.clone() };
        let n = seq.len();
        let circular = orig.circular;
        if n == 0 {
            continue;
        }
        let mut cuts: Vec<(usize, usize, i8)> = Vec::new();
        if slot == 0 {
            cuts.push((a.cut, 0usize, a.strand));
        }
        if (!same && slot == 1) || same {
            cuts.push((b.cut, 1usize, b.strand));
        }
        cuts.sort_by_key(|c| c.0);
        if circular {
            if cuts.len() == 1 {
                let (c, key, strand) = cuts[0];
                let c = c % n;
                let p = pieces.len();
                let mut pseq = Vec::with_capacity(n);
                pseq.extend_from_slice(&seq[c..]);
                pseq.extend_from_slice(&seq[..c]);
                let mut pruns = section_runs(&runs, c, n);
                pruns.extend(section_runs(&runs, 0, c));
                pieces.push(Piece { seq: pseq, runs: pruns });
                // right end (side 1) is the left-of-cut end, left end (side 0) the right-of-cut end
                set_site_ends(&mut site_ends[key], strand, (p, 1), (p, 0));
            } else if cuts.len() == 2 {
                let (c1, k1, s1) = cuts[0];
                let (c2, k2, s2) = cuts[1];
                let c1 = c1 % n;
                let c2 = c2 % n;
                if c1 == c2 {
                    return Vec::new();
                }
                let px = pieces.len();
                pieces.push(Piece { seq: seq[c1..c2].to_vec(), runs: section_runs(&runs, c1, c2) });
                let py = pieces.len();
                let mut yseq = Vec::with_capacity(n - (c2 - c1));
                yseq.extend_from_slice(&seq[c2..]);
                yseq.extend_from_slice(&seq[..c1]);
                let mut yruns = section_runs(&runs, c2, n);
                yruns.extend(section_runs(&runs, 0, c1));
                pieces.push(Piece { seq: yseq, runs: yruns });
                // cut c1: piece ending at c1 is Y (right end), piece starting at c1 is X (left end)
                set_site_ends(&mut site_ends[k1], s1, (py, 1), (px, 0));
                // cut c2: piece ending at c2 is X, piece starting at c2 is Y
                set_site_ends(&mut site_ends[k2], s2, (px, 1), (py, 0));
            }
        } else if cuts.len() == 1 {
            let (c, key, strand) = cuts[0];
            let c = c.min(n);
            let p1 = pieces.len();
            pieces.push(Piece { seq: seq[..c].to_vec(), runs: section_runs(&runs, 0, c) });
            let p2 = pieces.len();
            pieces.push(Piece { seq: seq[c..].to_vec(), runs: section_runs(&runs, c, n) });
            set_site_ends(&mut site_ends[key], strand, (p1, 1), (p2, 0));
        } else if cuts.len() == 2 {
            let (c1, k1, s1) = cuts[0];
            let (c2, k2, s2) = cuts[1];
            let c1 = c1.min(n);
            let c2 = c2.min(n);
            if c1 == c2 {
                return Vec::new();
            }
            let pa = pieces.len();
            pieces.push(Piece { seq: seq[..c1].to_vec(), runs: section_runs(&runs, 0, c1) });
            let pb = pieces.len();
            pieces.push(Piece { seq: seq[c1..c2].to_vec(), runs: section_runs(&runs, c1, c2) });
            let pc = pieces.len();
            pieces.push(Piece { seq: seq[c2..].to_vec(), runs: section_runs(&runs, c2, n) });
            set_site_ends(&mut site_ends[k1], s1, (pa, 1), (pb, 0));
            set_site_ends(&mut site_ends[k2], s2, (pb, 1), (pc, 0));
        }
    }
    if pieces.is_empty() {
        return Vec::new();
    }
    // cross-join the half sites: Left(a) with Right(b), Left(b) with Right(a)
    let mut glue: Vec<Option<usize>> = vec![None; pieces.len() * 2];
    let e1 = site_ends[0].0;
    let e2 = site_ends[1].1;
    glue[e1] = Some(e2);
    glue[e2] = Some(e1);
    let e3 = site_ends[1].0;
    let e4 = site_ends[0].1;
    glue[e3] = Some(e4);
    glue[e4] = Some(e3);
    // walk the glued pieces into molecules
    let mut visited = vec![false; pieces.len()];
    let mut out: Vec<Mol> = Vec::new();
    for p in 0..pieces.len() {
        if visited[p] {
            continue;
        }
        if glue[p * 2].is_none() {
            out.push(walk_piece(p, 0, &pieces, &glue, &mut visited));
        } else if glue[p * 2 + 1].is_none() {
            out.push(walk_piece(p, 1, &pieces, &glue, &mut visited));
        }
    }
    for p in 0..pieces.len() {
        if visited[p] {
            continue;
        }
        out.push(walk_piece(p, 0, &pieces, &glue, &mut visited));
    }
    out
}

/// One recombination event between two sites (for the history / details text).
#[derive(Clone, Debug, PartialEq)]
pub struct EventLog {
    pub left: String,
    pub right: String,
    pub result: String,
}

fn describe_event(reaction: Reaction, a: &SiteHit, b: &SiteHit) -> EventLog {
    let result = match reaction {
        Reaction::Bp => format!("attL{} + attR{}", a.number, a.number),
        Reaction::Lr => format!("attB{} + attP{}", a.number, a.number),
    };
    EventLog { left: a.name(), right: b.name(), result }
}

fn has_kind(m: &Mol, kind: SiteKind) -> bool {
    find_sites(&m.seq, m.circular).iter().any(|h| h.kind == kind)
}

/// Apply recombination events until no compatible pair of sites is left.
fn simulate(reaction: Reaction, mut mols: Vec<Mol>) -> (Vec<Mol>, Vec<EventLog>) {
    let mut log: Vec<EventLog> = Vec::new();
    for _ in 0..32 {
        let hits: Vec<Vec<SiteHit>> = mols.iter().map(|m| find_sites(&m.seq, m.circular)).collect();
        let mut found: Option<(usize, SiteHit, usize, SiteHit)> = None;
        'outer: for i in 0..mols.len() {
            for j in 0..mols.len() {
                if i == j {
                    continue;
                }
                for a in &hits[i] {
                    for b in &hits[j] {
                        if reaction.pair(a.kind, b.kind) && a.number == b.number {
                            found = Some((i, a.clone(), j, b.clone()));
                            break 'outer;
                        }
                    }
                }
            }
        }
        if found.is_none() {
            'inner: for i in 0..mols.len() {
                for ai in 0..hits[i].len() {
                    for bi in (ai + 1)..hits[i].len() {
                        let (a, b) = (&hits[i][ai], &hits[i][bi]);
                        if reaction.pair(a.kind, b.kind) && a.number == b.number {
                            found = Some((i, a.clone(), i, b.clone()));
                            break 'inner;
                        }
                    }
                }
            }
        }
        let Some((ia, sa, ib, sb)) = found else { break };
        let newmols = apply_event(&mols, ia, &sa, ib, &sb);
        if newmols.is_empty() {
            break;
        }
        log.push(describe_event(reaction, &sa, &sb));
        if ia == ib {
            mols.remove(ia);
        } else {
            let (hi, lo) = if ia > ib { (ia, ib) } else { (ib, ia) };
            mols.remove(hi);
            mols.remove(lo);
        }
        mols.extend(newmols);
    }
    (mols, log)
}

// ---------------------------------------------------------------------
// Evaluation and product building
// ---------------------------------------------------------------------

#[derive(Clone, Debug)]
pub struct GatewayProduct {
    pub seq: Vec<u8>,
    pub circular: bool,
    pub features: Vec<Feature>,
    pub details: String,
    /// Attachment sites found in the finished product (product coordinates).
    pub sites: Vec<SiteHit>,
    /// Other molecules released by the reaction: (length, circular).
    pub byproducts: Vec<(usize, bool)>,
    /// Consecutive blocks of the product as `(source, length)` with source 0 = vector and
    /// 1 = insert (after orientation and rotation). Used to draw the reaction diagram.
    pub layout: Vec<(u8, usize)>,
}

#[derive(Clone, Debug)]
pub struct GatewayEval {
    pub ok: bool,
    pub reaction: Reaction,
    pub vector_sites: Vec<SiteHit>,
    pub insert_sites: Vec<SiteHit>,
    pub events: Vec<EventLog>,
    pub messages: Vec<String>,
    pub product: Option<GatewayProduct>,
}

fn site_list(hits: &[SiteHit]) -> String {
    if hits.is_empty() {
        return "none".to_string();
    }
    hits.iter().map(|h| format!("{} (nt {})", h.name(), h.start + 1)).collect::<Vec<_>>().join(", ")
}

/// Check that the chosen documents carry the sites the reaction needs and report the problems
/// in plain language (empty when the reaction can proceed).
fn precheck(reaction: Reaction, vector_sites: &[SiteHit], insert_sites: &[SiteHit], vector_circular: bool) -> Vec<String> {
    let mut msgs: Vec<String> = Vec::new();
    let vk = reaction.vector_kind();
    let ik = reaction.insert_kind();
    let (vname, iname, vdesc) = match reaction {
        Reaction::Bp => ("donor vector", "insert", "attP"),
        Reaction::Lr => ("destination vector", "entry clone", "attR"),
    };
    let (idesc, iprefix) = match reaction {
        Reaction::Bp => ("attB", "attB primers"),
        Reaction::Lr => ("attL", "an entry clone"),
    };
    let vs: Vec<SiteHit> = vector_sites.iter().filter(|h| h.kind == vk).cloned().collect();
    let is: Vec<SiteHit> = insert_sites.iter().filter(|h| h.kind == ik).cloned().collect();
    if vs.is_empty() {
        msgs.push(format!(
            "The {} has no {} sites. Choose a {} with {} sites ({}).",
            vname, vdesc, vname, vdesc,
            match reaction {
                Reaction::Bp => "for example a donor vector such as pDONR221 with attP1 and attP2 flanking the ccdB cassette",
                Reaction::Lr => "for example a destination vector such as pDEST14 with attR1 and attR2 flanking the ccdB cassette",
            }
        ));
    }
    if is.is_empty() {
        msgs.push(format!("The {} has no {} sites. Amplify or choose a fragment carrying {} sites ({}).", iname, idesc, idesc, iprefix));
    }
    if !vs.is_empty() && !is.is_empty() {
        let mut vnums: Vec<u8> = vs.iter().map(|h| h.number).collect();
        vnums.sort_unstable();
        vnums.dedup();
        let mut inums: Vec<u8> = is.iter().map(|h| h.number).collect();
        inums.sort_unstable();
        inums.dedup();
        if vnums != inums {
            let vl: Vec<String> = vnums.iter().map(|n| format!("{}{}", vk.label(), n)).collect();
            let il: Vec<String> = inums.iter().map(|n| format!("{}{}", ik.label(), n)).collect();
            msgs.push(format!(
                "Site numbers do not match: the {} carries {} but the {} carries {}. Each site recombines only with the partner of the same number.",
                vname, vl.join(", "), iname, il.join(", ")
            ));
        }
    }
    if !vs.is_empty() && !vector_circular {
        msgs.push(format!("The {} must be circular (a plasmid).", vname));
    }
    msgs
}

fn map_source_features(src: &DnaDoc, src_idx: u8, runs: &[Run], next_fid: &mut u32, out: &mut Vec<Feature>) {
    // output offset of each run
    let mut offsets: Vec<usize> = Vec::with_capacity(runs.len());
    let mut acc = 0usize;
    for r in runs {
        offsets.push(acc);
        acc += r.end.saturating_sub(r.start);
    }
    for f in &src.features {
        if f.name.to_ascii_lowercase().starts_with("att") {
            continue;
        }
        if f.segments.is_empty() {
            continue;
        }
        let mut mapped: Vec<Segment> = Vec::with_capacity(f.segments.len());
        let mut ok = true;
        let mut any_rev = false;
        for seg in &f.segments {
            let (a, b) = (seg.start, seg.end);
            if b <= a {
                ok = false;
                break;
            }
            let mut found = false;
            for (ri, r) in runs.iter().enumerate() {
                if r.src != src_idx {
                    continue;
                }
                let rlen = r.end.saturating_sub(r.start);
                if !r.rev {
                    if r.start <= a && b <= r.end {
                        let mut ns = seg.clone();
                        ns.start = offsets[ri] + (a - r.start);
                        ns.end = ns.start + (b - a);
                        mapped.push(ns);
                        found = true;
                        break;
                    }
                } else if r.start <= a && b <= r.end {
                    let mut ns = seg.clone();
                    ns.start = offsets[ri] + (rlen - (b - r.start));
                    ns.end = ns.start + (b - a);
                    mapped.push(ns);
                    found = true;
                    any_rev = true;
                    break;
                }
            }
            if !found {
                ok = false;
                break;
            }
        }
        if !ok || mapped.is_empty() {
            continue;
        }
        let mut nf = f.clone();
        nf.id = *next_fid;
        *next_fid += 1;
        nf.segments = mapped;
        if any_rev {
            nf.directionality = match nf.directionality {
                1 => 2,
                2 => 1,
                x => x,
            };
        }
        out.push(nf);
    }
}

fn site_feature(hit: &SiteHit, total_len: usize, id: u32) -> Feature {
    let dir: u8 = if hit.strand > 0 { 1 } else { 2 };
    let mut f = Feature::new(id, &hit.name(), "protein_bind", hit.start, if hit.wraps { total_len } else { hit.end }, dir, SITE_COLOR);
    if hit.wraps {
        let color = SITE_COLOR.to_string();
        f.segments.push(Segment { name: String::new(), start: 0, end: hit.end, color, seg_type: "standard".to_string(), translated: false });
    }
    f.qualifiers.push(("note".to_string(), "recombination site".to_string()));
    f
}

fn build_product(reaction: Reaction, mut mol: Mol, vector: &DnaDoc, insert: &DnaDoc, events: &[EventLog], byproducts: Vec<(usize, bool)>) -> GatewayProduct {
    let pk = reaction.product_kind();
    // Orient the circle so the product-defining site with the lowest number reads forward.
    if mol.circular {
        let hits = find_sites(&mol.seq, mol.circular);
        if let Some(primary) = hits.iter().filter(|h| h.kind == pk).min_by_key(|h| h.number) {
            if primary.strand < 0 {
                flip_mol(&mut mol);
            }
        }
        // Put the vector's first base at position 0 when it is part of the product.
        let mut acc = 0usize;
        let mut rot: Option<usize> = None;
        for r in &mol.runs {
            if r.src == 0 && !r.rev && r.start == 0 {
                rot = Some(acc);
                break;
            }
            acc += r.end.saturating_sub(r.start);
        }
        if let Some(k) = rot {
            rotate_mol(&mut mol, k);
        } else {
            // fall back to starting the product at its first product-type site
            let hits = find_sites(&mol.seq, mol.circular);
            if let Some(primary) = hits.iter().filter(|h| h.kind == pk).min_by_key(|h| h.number) {
                rotate_mol(&mut mol, primary.start);
            }
        }
    }
    let mut layout: Vec<(u8, usize)> = Vec::new();
    for r in &mol.runs {
        let l = r.end.saturating_sub(r.start);
        if l == 0 {
            continue;
        }
        match layout.last_mut() {
            Some((src, len)) if *src == r.src => *len += l,
            _ => layout.push((r.src, l)),
        }
    }
    let hits = find_sites(&mol.seq, mol.circular);
    let mut next_fid = 1u32;
    let mut features: Vec<Feature> = Vec::new();
    map_source_features(vector, 0, &mol.runs, &mut next_fid, &mut features);
    map_source_features(insert, 1, &mol.runs, &mut next_fid, &mut features);
    for h in &hits {
        let f = site_feature(h, mol.seq.len(), next_fid);
        next_fid += 1;
        features.push(f);
    }

    let vname = vector.display_name();
    let iname = insert.display_name();
    let theo = if insert.is_circular() { "circular" } else { "linear" };
    let mut details = String::new();
    match reaction {
        Reaction::Bp => details.push_str(&format!(
            "Gateway BP recombination (attB × attP → attL + attR): {} donor vector ({} bp, circular) + {} insert ({} bp, {}).",
            vname,
            vector.seq.len(),
            iname,
            insert.seq.len(),
            theo
        )),
        Reaction::Lr => details.push_str(&format!(
            "Gateway LR recombination (attL × attR → attB + attP): {} destination vector ({} bp, circular) + {} entry clone ({} bp, {}).",
            vname,
            vector.seq.len(),
            iname,
            insert.seq.len(),
            theo
        )),
    }
    for ev in events {
        details.push_str(&format!("\n  {} × {} → {}", ev.left, ev.right, ev.result));
    }
    let label = match reaction {
        Reaction::Bp => "Entry clone",
        Reaction::Lr => "Expression clone",
    };
    let site_names: Vec<String> = hits.iter().filter(|h| !h.wraps || h.template_len > 0).map(|h| h.name()).collect();
    details.push_str(&format!(
        "\n  {}: {} bp, {}; sites: {}.",
        label,
        mol.seq.len(),
        if mol.circular { "circular" } else { "linear" },
        if site_names.is_empty() { "none".to_string() } else { site_names.join(", ") }
    ));
    for (len, circ) in &byproducts {
        details.push_str(&format!("\n  byproduct: {} bp, {}.", len, if *circ { "circular" } else { "linear" }));
    }

    GatewayProduct { seq: mol.seq, circular: mol.circular, features, details, sites: hits, byproducts, layout }
}

/// Evaluate a Gateway BP or LR recombination between a circular vector and an insert fragment.
pub fn evaluate(reaction: Reaction, vector: &DnaDoc, insert: &DnaDoc) -> GatewayEval {
    let vector_sites = find_sites(&vector.seq, vector.is_circular());
    let insert_sites = find_sites(&insert.seq, insert.is_circular());
    let mut ev = GatewayEval { ok: false, reaction, vector_sites: vector_sites.clone(), insert_sites: insert_sites.clone(), events: Vec::new(), messages: Vec::new(), product: None };
    if vector.seq.is_empty() {
        ev.messages.push("The vector has no sequence.".to_string());
        return ev;
    }
    if insert.seq.is_empty() {
        ev.messages.push("The insert has no sequence.".to_string());
        return ev;
    }
    let pre = precheck(reaction, &vector_sites, &insert_sites, vector.is_circular());
    if !pre.is_empty() {
        ev.messages = pre;
        return ev;
    }
    let vmol = Mol { seq: vector.seq.clone(), circular: vector.is_circular(), runs: vec![Run { src: 0, start: 0, end: vector.seq.len(), rev: false }] };
    let imol = Mol { seq: insert.seq.clone(), circular: insert.is_circular(), runs: vec![Run { src: 1, start: 0, end: insert.seq.len(), rev: false }] };
    let (mols, log) = simulate(reaction, vec![vmol, imol]);
    ev.events = log;
    let pk = reaction.product_kind();
    let mut main_idx: Option<usize> = None;
    for (i, m) in mols.iter().enumerate() {
        if m.circular && !m.seq.is_empty() && has_kind(m, pk) {
            main_idx = Some(i);
            break;
        }
    }
    if main_idx.is_none() {
        for (i, m) in mols.iter().enumerate() {
            if !m.seq.is_empty() && has_kind(m, pk) {
                main_idx = Some(i);
                break;
            }
        }
    }
    let Some(mi) = main_idx else {
        ev.messages.push("The att sites could not be recombined into a product carrying the expected sites.".to_string());
        return ev;
    };
    let byproducts: Vec<(usize, bool)> = mols.iter().enumerate().filter(|(i, m)| *i != mi && !m.seq.is_empty()).map(|(_, m)| (m.seq.len(), m.circular)).collect();
    let prod = build_product(reaction, mols[mi].clone(), vector, insert, &ev.events, byproducts);
    ev.messages.clear();
    ev.ok = true;
    ev.product = Some(prod);
    ev
}

/// Short description of the sites found in a fragment, e.g. `attP1 (nt 570), attP2 (nt 2753)`.
pub fn describe_sites(hits: &[SiteHit]) -> String {
    site_list(hits)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Topology;

    const ATTB1: &str = "ACAAGTTTGTACAAAAAAGCAGGCT";
    const ATTB2: &str = "ACCACTTTGTACAAGAAAGCTGGGT";

    fn dna(len: usize, seed: u64) -> Vec<u8> {
        let mut x = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
        (0..len)
            .map(|_| {
                x ^= x << 13;
                x ^= x >> 7;
                x ^= x << 17;
                b"ACGT"[(x % 4) as usize]
            })
            .collect()
    }

    fn site_doc(name: &str, seq: Vec<u8>, circular: bool) -> DnaDoc {
        let mut d = DnaDoc::new(1, name, seq);
        d.topology = if circular { Topology::Circular } else { Topology::Linear };
        d
    }

    /// A canonical 232-bp attP template for the given site number (cut at the shared core).
    fn p_template(number: u8, canonical_mid: &str) -> &'static str {
        SITE_TEMPLATES
            .iter()
            .find(|t| t.kind == SiteKind::P && t.number == number && t.seq.len() == 232 && t.seq.contains(canonical_mid))
            .map(|t| t.seq)
            .expect("attP template")
    }

    fn r_template(number: u8) -> &'static str {
        SITE_TEMPLATES
            .iter()
            .find(|t| t.kind == SiteKind::R && t.number == number && (number != 1 || t.seq.len() == 125))
            .map(|t| t.seq)
            .expect("attR template")
    }

    /// Synthetic donor vector: backbone + attP1 + cassette + attP2 (reverse strand), like pDONR221.
    fn donor() -> DnaDoc {
        let p1 = p_template(1, "TTTGTACAAAAAAGCTGAACGAG");
        let p2 = p_template(2, "TTTGTACAAGAAAGCTGAACGAG");
        let mut seq = Vec::new();
        seq.extend_from_slice(&dna(600, 21));
        seq.extend_from_slice(p1.as_bytes());
        seq.extend_from_slice(&dna(500, 22));
        seq.extend_from_slice(&sequtil::revcomp(p2.as_bytes()));
        let mut d = site_doc("pDonor", seq, true);
        d.features.push(Feature::new(1, "KanR", "CDS", 100, 500, 1, "#00a0b0"));
        d
    }

    /// Synthetic destination vector: backbone + attR1 + cassette + attR2 (reverse strand).
    fn destination() -> DnaDoc {
        let mut seq = Vec::new();
        seq.extend_from_slice(&dna(500, 31));
        seq.extend_from_slice(r_template(1).as_bytes());
        seq.extend_from_slice(&dna(400, 32));
        seq.extend_from_slice(&sequtil::revcomp(r_template(2).as_bytes()));
        let mut d = site_doc("pDest", seq, true);
        d.features.push(Feature::new(1, "AmpR", "CDS", 50, 450, 1, "#00a0b0"));
        d
    }

    /// attB1 – gene – attB2 amplicon as produced with attB adapter primers.
    fn attb_insert(gene_seed: u64) -> (DnaDoc, Vec<u8>) {
        let gene = dna(150, gene_seed);
        let mut seq = Vec::new();
        seq.extend_from_slice(ATTB1.as_bytes());
        seq.extend_from_slice(&gene);
        seq.extend_from_slice(&sequtil::revcomp(ATTB2.as_bytes()));
        let mut d = site_doc("gfp attB PCR", seq, false);
        d.features.push(Feature::new(1, "GFP", "CDS", 25, 175, 1, "#00c853"));
        (d, gene)
    }

    #[test]
    fn templates_are_well_formed() {
        assert!(SITE_TEMPLATES.len() >= 30);
        for t in SITE_TEMPLATES {
            assert!(t.cut < t.seq.len(), "cut inside template");
            assert!((1..=6).contains(&t.number));
            assert!(t.seq.bytes().all(|b| matches!(b, b'A' | b'C' | b'G' | b'T')));
        }
    }

    #[test]
    fn finds_forward_and_reverse_sites() {
        let mut seq = dna(400, 7);
        seq[50..75].copy_from_slice(ATTB1.as_bytes());
        let rc2 = sequtil::revcomp(ATTB2.as_bytes());
        seq[300..325].copy_from_slice(&rc2);
        let hits = find_sites(&seq, false);
        assert_eq!(hits.len(), 2);
        assert_eq!(hits[0].kind, SiteKind::B);
        assert_eq!(hits[0].number, 1);
        assert_eq!((hits[0].start, hits[0].end), (50, 75));
        assert_eq!(hits[0].strand, 1);
        assert_eq!(hits[0].cut, 55);
        assert_eq!((hits[1].start, hits[1].end), (300, 325));
        assert_eq!(hits[1].strand, -1);
        assert_eq!(hits[1].number, 2);
        assert_eq!(hits[1].cut, 300 + 25 - 3);
    }

    #[test]
    fn finds_sites_across_the_origin() {
        let mut seq = dna(300, 11);
        let b = ATTB1.as_bytes();
        seq[290..300].copy_from_slice(&b[..10]);
        seq[0..15].copy_from_slice(&b[10..]);
        let hits = find_sites(&seq, true);
        assert_eq!(hits.len(), 1);
        assert!(hits[0].wraps);
        assert_eq!(hits[0].start, 290);
        assert_eq!(hits[0].end, 15);
        assert_eq!(hits[0].strand, 1);
        assert_eq!(hits[0].cut, (290 + 5) % 300);
        assert!(find_sites(&seq, false).is_empty());
    }

    #[test]
    fn donor_vector_sites_are_detected_with_correct_polarity() {
        let d = donor();
        let hits = find_sites(&d.seq, true);
        assert_eq!(hits.len(), 2, "{:?}", hits);
        assert!(hits.iter().any(|h| h.kind == SiteKind::P && h.number == 1 && h.strand == 1));
        assert!(hits.iter().any(|h| h.kind == SiteKind::P && h.number == 2 && h.strand == -1));
        // no stray attB or attL calls inside the attP sites
        assert!(hits.iter().all(|h| h.kind == SiteKind::P));
    }

    #[test]
    fn bp_reaction_builds_a_circular_entry_clone() {
        let d = donor();
        let (ins, gene) = attb_insert(41);
        let ev = evaluate(Reaction::Bp, &d, &ins);
        assert!(ev.ok, "{:?}", ev.messages);
        let p = ev.product.as_ref().unwrap();
        assert!(p.circular);
        // backbone arc 756 bp + kept insert core 192 bp
        assert_eq!(p.seq.len(), 948);
        assert_eq!(ev.events.len(), 2, "{:?}", ev.events);
        let names: Vec<String> = p.sites.iter().map(|h| h.name()).collect();
        assert_eq!(names, vec!["attL1".to_string(), "attL2".to_string()]);
        // the gene survived intact and is annotated; the backbone feature came across too
        let gene_pos = p.seq.windows(gene.len()).position(|w| w == gene.as_slice()).expect("gene present");
        assert!(p.features.iter().any(|f| f.name == "GFP" && f.segments[0].start == gene_pos && f.segments[0].end == gene_pos + gene.len()));
        assert!(p.features.iter().any(|f| f.name == "KanR"));
        assert!(p.features.iter().any(|f| f.name == "attL1" && f.directionality == 1));
        // the ccdB cassette (and the insert's outer flanks) went to a linear byproduct
        assert_eq!(p.byproducts.len(), 1);
        assert_eq!(p.byproducts[0], (d.seq.len() + ins.seq.len() - p.seq.len(), false));
        // the product keeps the donor origin: the first bases equal the donor's first bases
        assert_eq!(&p.seq[..40], &d.seq[..40]);
        assert!(p.details.contains("Gateway BP"), "{}", p.details);
        assert!(p.details.contains("Entry clone: 948 bp, circular"), "{}", p.details);
    }

    #[test]
    fn lr_reaction_builds_an_expression_clone() {
        let d = donor();
        let (ins, gene) = attb_insert(43);
        let bp = evaluate(Reaction::Bp, &d, &ins);
        assert!(bp.ok);
        let entry_seq = bp.product.unwrap().seq;
        let gene_at = entry_seq.windows(gene.len()).position(|w| w == gene.as_slice()).expect("gene in entry clone");
        let mut entry = site_doc("pDonor-gfp", entry_seq, true);
        entry.features.push(Feature::new(1, "GFP", "CDS", gene_at, gene_at + gene.len(), 1, "#00c853"));
        let dest = destination();
        let ev = evaluate(Reaction::Lr, &dest, &entry);
        assert!(ev.ok, "{:?}", ev.messages);
        let p = ev.product.as_ref().unwrap();
        assert!(p.circular);
        // destination minus its 642-bp cassette arc, plus the entry's 192-bp kept insert core
        assert_eq!(p.seq.len(), 700);
        assert_eq!(ev.events.len(), 2, "{:?}", ev.events);
        let names: Vec<String> = p.sites.iter().map(|h| h.name()).collect();
        assert_eq!(names, vec!["attB1".to_string(), "attB2".to_string()]);
        assert!(p.seq.windows(gene.len()).any(|w| w == gene.as_slice()), "gene present on top strand");
        assert!(p.features.iter().any(|f| f.name == "GFP" && f.segments[0].end - f.segments[0].start == 150));
        assert!(p.features.iter().any(|f| f.name == "AmpR"));
        assert_eq!(p.byproducts.len(), 1);
        assert!(p.byproducts[0].1, "byproduct is a circle");
        assert_eq!(p.byproducts[0].0, dest.seq.len() + entry.seq.len() - 700);
        assert_eq!(&p.seq[..40], &dest.seq[..40]);
        assert!(p.details.contains("Gateway LR"), "{}", p.details);
        assert!(p.details.contains("Expression clone: 700 bp, circular"), "{}", p.details);
    }

    #[test]
    fn missing_sites_and_mismatched_numbers_are_reported() {
        let d = donor();
        let dest = destination();
        let (ins, _) = attb_insert(47);
        // BP with the donor used as insert: no attB sites
        let ev = evaluate(Reaction::Bp, &d, &d);
        assert!(!ev.ok && ev.product.is_none());
        assert!(ev.messages.iter().any(|m| m.contains("no attB sites")), "{:?}", ev.messages);
        // BP with the attB fragment as vector: no attP sites
        let ev = evaluate(Reaction::Bp, &ins, &ins);
        assert!(!ev.ok);
        assert!(ev.messages.iter().any(|m| m.contains("no attP sites")), "{:?}", ev.messages);
        // LR needs attR on the vector and attL on the insert
        let ev = evaluate(Reaction::Lr, &dest, &ins);
        assert!(!ev.ok);
        assert!(ev.messages.iter().any(|m| m.contains("no attL sites")), "{:?}", ev.messages);
        // a donor with attB1 + attB4 does not match a donor vector carrying attP1 + attP2
        let mut seq = Vec::new();
        seq.extend_from_slice(ATTB1.as_bytes());
        seq.extend_from_slice(&dna(80, 51));
        let b4 = SITE_TEMPLATES.iter().find(|t| t.kind == SiteKind::B && t.number == 4).unwrap().seq;
        seq.extend_from_slice(b4.as_bytes());
        let mut odd = site_doc("odd", seq, false);
        odd.topology = Topology::Linear;
        let ev = evaluate(Reaction::Bp, &d, &odd);
        assert!(!ev.ok);
        assert!(ev.messages.iter().any(|m| m.contains("Site numbers do not match")), "{:?}", ev.messages);
    }

    #[test]
    fn donor_must_be_circular() {
        let mut d = donor();
        d.topology = Topology::Linear;
        let (ins, _) = attb_insert(53);
        let ev = evaluate(Reaction::Bp, &d, &ins);
        assert!(!ev.ok);
        assert!(ev.messages.iter().any(|m| m.contains("must be circular")), "{:?}", ev.messages);
    }
}
