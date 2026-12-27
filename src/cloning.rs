//! Restriction digestion, restriction cloning, PCR, Golden Gate assembly and gel simulation.

use crate::enzymes::{self, Enzyme, SiteHit};
use crate::model::*;
use crate::sequtil;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OhType {
    Blunt,
    FivePrime,
    ThreePrime,
}

impl OhType {
    pub fn label(&self) -> &'static str {
        match self {
            OhType::Blunt => "blunt",
            OhType::FivePrime => "5' overhang",
            OhType::ThreePrime => "3' overhang",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct CutEnd {
    pub top: i64,
    pub bottom: i64,
    pub oh_type: OhType,
    pub oh_seq: String,
}

impl CutEnd {
    pub fn label(&self) -> String {
        if self.oh_type == OhType::Blunt {
            "blunt end".to_string()
        } else {
            format!("{} {}", self.oh_type.label(), self.oh_seq)
        }
    }
}

/// Describe the double-strand break produced by a site hit.
pub fn cut_end(seq: &[u8], hit: &SiteHit, circular: bool) -> CutEnd {
    let n = seq.len() as i64;
    let (t, b) = if circular {
        (hit.top_cut.rem_euclid(n), hit.bottom_cut.rem_euclid(n))
    } else {
        (hit.top_cut, hit.bottom_cut)
    };
    let oh_type = if hit.delta == 0 {
        OhType::Blunt
    } else if hit.delta > 0 {
        OhType::FivePrime
    } else {
        OhType::ThreePrime
    };
    let oh_seq = hit.overhang_seq(seq, circular);
    CutEnd {
        top: t,
        bottom: b,
        oh_type,
        oh_seq,
    }
}

/// Top-strand slice between two coordinates (wrapping allowed when circular).
fn slice_between(seq: &[u8], start: i64, end: i64, circular: bool) -> Vec<u8> {
    let n = seq.len() as i64;
    if n == 0 {
        return Vec::new();
    }
    let s = start.rem_euclid(n) as usize;
    let e = end.rem_euclid(n) as usize;
    if circular {
        if e > s {
            seq[s..e].to_vec()
        } else if e < s {
            let mut v = seq[s..].to_vec();
            v.extend_from_slice(&seq[..e]);
            v
        } else if end != start {
            seq.to_vec()
        } else {
            Vec::new()
        }
    } else {
        let s = start.clamp(0, n) as usize;
        let e = end.clamp(0, n) as usize;
        if e > s {
            seq[s..e].to_vec()
        } else {
            Vec::new()
        }
    }
}

// ---------------------------------------------------------------------------
// Digestion
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
pub struct DigestFragment {
    pub start: i64,
    pub end: i64,
    pub len: usize,
    pub seq: Vec<u8>,
    pub start_oh: Option<CutEnd>,
    pub end_oh: Option<CutEnd>,
}

/// Digest a sequence at the given site hits (fragments in sequence order).
pub fn digest(seq: &[u8], circular: bool, hits: &[SiteHit]) -> Vec<DigestFragment> {
    let n = seq.len() as i64;
    if seq.is_empty() {
        return Vec::new();
    }
    // keep valid cuts, dedup by top-cut position
    let mut cuts: Vec<CutEnd> = Vec::new();
    for h in hits {
        let ce = cut_end(seq, h, circular);
        if !circular {
            let (lo, hi) = (h.top_cut.min(h.bottom_cut), h.top_cut.max(h.bottom_cut));
            if lo < 0 || hi > n {
                continue;
            }
        }
        if !cuts.iter().any(|c| c.top == ce.top) {
            cuts.push(ce);
        }
    }
    cuts.sort_by_key(|c| c.top);
    let mut out = Vec::new();
    if cuts.is_empty() {
        return out;
    }
    if circular {
        let k = cuts.len();
        if k == 1 {
            let c = cuts[0].clone();
            let seqv = slice_between(seq, c.top, c.top + n, true);
            out.push(DigestFragment {
                start: c.top,
                end: c.top + n,
                len: n as usize,
                seq: seqv,
                start_oh: Some(c.clone()),
                end_oh: Some(c),
            });
        } else {
            for i in 0..k {
                let a = &cuts[i];
                let b = &cuts[(i + 1) % k];
                let mut end_coord = b.top;
                if end_coord <= a.top {
                    end_coord += n;
                }
                let seqv = slice_between(seq, a.top, end_coord, true);
                out.push(DigestFragment {
                    start: a.top,
                    end: end_coord,
                    len: seqv.len(),
                    seq: seqv,
                    start_oh: Some(a.clone()),
                    end_oh: Some(b.clone()),
                });
            }
        }
    } else {
        let k = cuts.len();
        // terminal fragment before first cut
        if cuts[0].top > 0 {
            let seqv = seq[..cuts[0].top as usize].to_vec();
            out.push(DigestFragment {
                start: 0,
                end: cuts[0].top,
                len: seqv.len(),
                seq: seqv,
                start_oh: None,
                end_oh: Some(cuts[0].clone()),
            });
        }
        for i in 0..k.saturating_sub(1) {
            let a = &cuts[i];
            let b = &cuts[i + 1];
            let seqv = seq[a.top as usize..b.top as usize].to_vec();
            out.push(DigestFragment {
                start: a.top,
                end: b.top,
                len: seqv.len(),
                seq: seqv,
                start_oh: Some(a.clone()),
                end_oh: Some(b.clone()),
            });
        }
        // terminal fragment after last cut
        let last = &cuts[k - 1];
        if last.top < n {
            let seqv = seq[last.top as usize..].to_vec();
            out.push(DigestFragment {
                start: last.top,
                end: n,
                len: seqv.len(),
                seq: seqv,
                start_oh: Some(last.clone()),
                end_oh: None,
            });
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Restriction cloning (insert fragment)
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
pub struct CloningProduct {
    pub seq: Vec<u8>,
    pub features: Vec<Feature>,
    pub primers: Vec<Primer>,
    pub details: String,
    pub parents: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct CloningEval {
    pub v_e1_name: String,
    pub v_e2_name: String,
    pub f_e1_name: String,
    pub f_e2_name: String,
    pub vector_has_sites: bool,
    pub fragment_has_sites: bool,
    pub replaced_len: usize,
    pub replaced_alt_len: usize,
    pub kept_len: usize,
    pub frag_len: usize,
    pub frag_range_label: String,
    pub replaced_label: String,
    pub replaced_alt_label: String,
    pub forward_ok: bool,
    pub reverse_ok: bool,
    pub forward_msg: String,
    pub reverse_msg: String,
    pub messages: Vec<String>,
    pub product: Option<CloningProduct>,
    pub product_len: usize,
    // geometry for the mini diagrams (top-strand cut coordinates on the original sequences)
    pub vector_cuts: Vec<i64>,
    pub frag_cuts: Vec<i64>,
    pub vector_site_positions: Vec<usize>,
    pub frag_site_positions: Vec<usize>,
}

fn pick_two_sites(sites: &[SiteHit], same_enzyme: bool) -> Option<(SiteHit, SiteHit)> {
    let mut sorted: Vec<SiteHit> = sites.to_vec();
    sorted.sort_by_key(|s| s.top_cut);
    sorted.dedup_by_key(|s| s.top_cut);
    if same_enzyme {
        if sorted.len() >= 2 {
            Some((sorted[0].clone(), sorted[1].clone()))
        } else {
            None
        }
    } else {
        if sorted.is_empty() {
            None
        } else {
            Some((sorted[0].clone(), sorted[0].clone()))
        }
    }
}

fn compat(a_end: &CutEnd, b_start: &CutEnd) -> bool {
    a_end.oh_type == b_start.oh_type && a_end.oh_seq == b_start.oh_seq
}

fn describe_mismatch(a_end: &CutEnd, b_start: &CutEnd) -> String {
    format!(
        "{} {} does not match {} {}",
        a_end.oh_type.label(),
        if a_end.oh_seq.is_empty() { "-" } else { &a_end.oh_seq },
        b_start.oh_type.label(),
        if b_start.oh_seq.is_empty() { "-" } else { &b_start.oh_seq }
    )
}

/// Suggest a product name from vector and insert names (e.g. pUC57 + mTAGBFP -> pUC57-mTAGBFP).
pub fn suggest_product_name(vector_display: &str, insert_display: &str) -> String {
    let clean = |s: &str| -> String {
        // strip leading numbering like "2. "
        let s = s.trim();
        let s = match s.find(". ") {
            Some(i) if i <= 2 && s[..i].chars().all(|c| c.is_ascii_digit()) => &s[i + 2..],
            _ => s,
        };
        // cut at first comma or parenthesis
        let s = s.split(',').next().unwrap_or(s);
        s.trim().trim_end_matches(".dna").to_string()
    };
    let v = clean(vector_display);
    let i = clean(insert_display);
    let ins: Vec<&str> = i.split_whitespace().collect();
    let ins = if ins.len() > 1 { ins[0] } else { &i };
    format!("{}-{}", v, ins)
}

fn map_backbone_annotations(
    src: &DnaDoc,
    kept_start: usize,
    kept_len: usize,
    offset_in_product: usize,
    next_fid: &mut u32,
    next_pid: &mut u32,
    out_feats: &mut Vec<Feature>,
    out_primers: &mut Vec<Primer>,
) {
    let len = src.len();
    if len == 0 {
        return;
    }
    // feature fully contained in the kept arc?
    for f in &src.features {
        let (s, e) = f.span();
        if e > len || e <= s {
            continue; // origin-spanning: skip
        }
        let off = (s + len - kept_start % len) % len;
        if off + (e - s) <= kept_len {
            let mut nf = f.clone();
            nf.id = *next_fid;
            *next_fid += 1;
            for seg in nf.segments.iter_mut() {
                let l = seg.len();
                seg.start = offset_in_product + off + (seg.start - s);
                seg.end = seg.start + l;
            }
            out_feats.push(nf);
        }
    }
    for p in &src.primers {
        let mut np = p.clone();
        np.id = 0;
        let mut all_ok = !p.bindings.is_empty();
        for b in &p.bindings {
            let off = (b.start + len - kept_start % len) % len;
            if off + (b.end - b.start) > kept_len {
                all_ok = false;
            }
        }
        if all_ok {
            np.id = *next_pid;
            *next_pid += 1;
            for b in np.bindings.iter_mut() {
                let l = b.end - b.start;
                let off = (b.start + len - kept_start % len) % len;
                b.start = offset_in_product + off;
                b.end = b.start + l;
            }
            out_primers.push(np);
        }
    }
}

/// Map features/primers from a source range [src_start, src_start+src_len) along a circular/linear molecule
/// into a product at `offset_in_product` (forward orientation) or reversed.
#[allow(clippy::too_many_arguments)]
pub(crate) fn map_region_annotations(
    src: &DnaDoc,
    src_start: usize,
    src_len: usize,
    circular_src: bool,
    offset_in_product: usize,
    reverse: bool,
    next_fid: &mut u32,
    next_pid: &mut u32,
    out_feats: &mut Vec<Feature>,
    out_primers: &mut Vec<Primer>,
) {
    let len = src.len();
    if len == 0 || src_len == 0 {
        return;
    }
    // position of p (0-based) within the region, if contained
    let rel = |p: usize| -> Option<usize> {
        if p >= len {
            return None;
        }
        if circular_src {
            let off = (p + len - src_start % len) % len;
            if off < src_len { Some(off) } else { None }
        } else if p >= src_start && p < src_start + src_len {
            Some(p - src_start)
        } else {
            None
        }
    };
    for f in &src.features {
        let (s, e) = f.span();
        if e > len || e <= s {
            continue;
        }
        if let (Some(rs), Some(re)) = (rel(s), rel(e - 1)) {
            if re >= rs && re < src_len {
                let mut nf = f.clone();
                nf.id = *next_fid;
                *next_fid += 1;
                for seg in nf.segments.iter_mut() {
                    let l = seg.len();
                    let seg_rs = rs + (seg.start - s);
                    let new_s = if reverse {
                        offset_in_product + (src_len - (seg_rs + l))
                    } else {
                        offset_in_product + seg_rs
                    };
                    seg.start = new_s;
                    seg.end = new_s + l;
                }
                if reverse {
                    nf.directionality = match nf.directionality {
                        1 => 2,
                        2 => 1,
                        x => x,
                    };
                    if let Some(tr) = nf.translation() {
                        let _ = tr;
                    }
                }
                out_feats.push(nf);
            }
        }
    }
    for p in &src.primers {
        if p.bindings.is_empty() {
            continue;
        }
        let mut ok = true;
        let mut mapped: Vec<Binding> = Vec::new();
        for b in &p.bindings {
            match (rel(b.start), rel(b.end - 1)) {
                (Some(rs), Some(re)) if re < src_len && re >= rs => {
                    let l = b.end - b.start;
                    let mut nb = b.clone();
                    let new_s = if reverse {
                        offset_in_product + (src_len - (rs + l))
                    } else {
                        offset_in_product + rs
                    };
                    nb.start = new_s;
                    nb.end = new_s + l;
                    mapped.push(nb);
                }
                _ => {
                    ok = false;
                    break;
                }
            }
        }
        if ok && !mapped.is_empty() {
            let mut np = p.clone();
            np.id = *next_pid;
            *next_pid += 1;
            np.bindings = mapped;
            if reverse {
                np.sequence = sequtil::revcomp_str(&np.sequence);
            }
            out_primers.push(np);
        }
    }
}

fn rc_cut_end(ce: &CutEnd) -> CutEnd {
    CutEnd {
        top: 0,
        bottom: 0,
        oh_type: ce.oh_type,
        oh_seq: sequtil::revcomp_str(&ce.oh_seq),
    }
}

/// Evaluate a restriction cloning (insert fragment into vector) without modifying anything.
#[allow(clippy::too_many_arguments)]
pub fn evaluate_restriction_cloning(
    vector: &DnaDoc,
    insert: &DnaDoc,
    v_e1_name: &str,
    v_e2_name: &str,
    f_e1_name: &str,
    f_e2_name: &str,
    replace_arc: bool,
    reverse: bool,
    product_name: &str,
) -> CloningEval {
    let mut ev = CloningEval {
        v_e1_name: v_e1_name.trim().to_string(),
        v_e2_name: v_e2_name.trim().to_string(),
        f_e1_name: f_e1_name.trim().to_string(),
        f_e2_name: f_e2_name.trim().to_string(),
        vector_has_sites: false,
        fragment_has_sites: false,
        replaced_len: 0,
        replaced_alt_len: 0,
        kept_len: 0,
        frag_len: 0,
        frag_range_label: String::new(),
        replaced_label: String::new(),
        replaced_alt_label: String::new(),
        forward_ok: false,
        reverse_ok: false,
        forward_msg: String::new(),
        reverse_msg: String::new(),
        messages: Vec::new(),
        product: None,
        product_len: 0,
        vector_cuts: Vec::new(),
        frag_cuts: Vec::new(),
        vector_site_positions: Vec::new(),
        frag_site_positions: Vec::new(),
    };
    let v_e1 = match enzymes::enzyme_by_name(v_e1_name) {
        Some(e) => e,
        None => {
            ev.messages.push(format!("Unknown enzyme \"{}\"", v_e1_name.trim()));
            return ev;
        }
    };
    let v_e2 = match enzymes::enzyme_by_name(v_e2_name) {
        Some(e) => e,
        None => {
            ev.messages.push(format!("Unknown enzyme \"{}\"", v_e2_name.trim()));
            return ev;
        }
    };
    let f_e1 = match enzymes::enzyme_by_name(f_e1_name) {
        Some(e) => e,
        None => {
            ev.messages.push(format!("Unknown enzyme \"{}\"", f_e1_name.trim()));
            return ev;
        }
    };
    let f_e2 = match enzymes::enzyme_by_name(f_e2_name) {
        Some(e) => e,
        None => {
            ev.messages.push(format!("Unknown enzyme \"{}\"", f_e2_name.trim()));
            return ev;
        }
    };
    if !vector.is_circular() {
        ev.messages.push("The vector must be circular for restriction cloning".to_string());
        return ev;
    }
    let vlen = vector.len();
    let ilen = insert.len();
    // ---- vector sites ----
    let vs1 = enzymes::find_sites(&vector.seq, v_e1, true);
    let vs2 = if v_e1.name == v_e2.name { vs1.clone() } else { enzymes::find_sites(&vector.seq, v_e2, true) };
    let same_v = v_e1.name == v_e2.name;
    let vpair = pick_two_sites(&vs1, same_v).and_then(|(a, _)| {
        if same_v {
            pick_two_sites(&vs1, true)
        } else if vs2.is_empty() {
            None
        } else {
            let mut s2 = vs2.clone();
            s2.sort_by_key(|s| s.top_cut);
            if a.top_cut == s2[0].top_cut && same_v {
                None
            } else {
                Some((a, s2[0].clone()))
            }
        }
    });
    // ---- fragment sites ----
    let fs1 = enzymes::find_sites(&insert.seq, f_e1, insert.is_circular());
    let fs2 = if f_e1.name == f_e2.name { fs1.clone() } else { enzymes::find_sites(&insert.seq, f_e2, insert.is_circular()) };
    let same_f = f_e1.name == f_e2.name;
    let fpair = if same_f {
        pick_two_sites(&fs1, true)
    } else if fs1.is_empty() || fs2.is_empty() {
        None
    } else {
        let mut a1 = fs1.clone();
        a1.sort_by_key(|s| s.top_cut);
        let mut a2 = fs2.clone();
        a2.sort_by_key(|s| s.top_cut);
        Some((a1[0].clone(), a2[0].clone()))
    };
    ev.vector_site_positions = vs1.iter().chain(vs2.iter()).map(|s| s.pos).collect();
    ev.frag_site_positions = fs1.iter().chain(fs2.iter()).map(|s| s.pos).collect();
    let (vs_a, vs_b) = match vpair {
        Some(p) => {
            ev.vector_has_sites = true;
            p
        }
        None => {
            if vs1.is_empty() || vs2.is_empty() {
                let missing = if vs1.is_empty() { v_e1.name } else { v_e2.name };
                ev.messages.push(format!("The vector {} has no {} site", vector.display_name(), missing));
            } else if vs1.len() < 2 {
                ev.messages.push(format!("The vector needs two {} sites (or a second enzyme)", v_e1.name));
            } else {
                ev.messages.push("Could not find suitable cut sites in the vector".to_string());
            }
            return ev;
        }
    };
    let (fs_a, fs_b) = match fpair {
        Some(p) => {
            ev.fragment_has_sites = true;
            p
        }
        None => {
            if fs1.is_empty() || fs2.is_empty() {
                let missing = if fs1.is_empty() { f_e1.name } else { f_e2.name };
                ev.messages.push(format!("The fragment {} has no {} site", insert.display_name(), missing));
            } else if fs1.len() < 2 {
                ev.messages.push(format!("The fragment needs two {} sites (or a second enzyme)", f_e1.name));
            } else {
                ev.messages.push("Could not find suitable cut sites in the fragment".to_string());
            }
            return ev;
        }
    };
    // Normalize vector cuts
    let vc_a = cut_end(&vector.seq, &vs_a, true);
    let vc_b = cut_end(&vector.seq, &vs_b, true);
    let ta = vc_a.top;
    let tb = vc_b.top;
    let lt = vlen as i64;
    let arc1_len = ((tb - ta).rem_euclid(lt)) as usize; // clockwise from v_e1 cut to v_e2 cut
    let arc2_len = vlen - arc1_len;
    let enzyme_at = |cut: &SiteHit, n1: &str, n2: &str, same: bool| -> String {
        if same {
            n1.to_string()
        } else if cut.enzyme.eq_ignore_ascii_case(n1) {
            n1.to_string()
        } else {
            n2.to_string()
        }
    };
    let name_a = enzyme_at(&vs_a, v_e1.name, v_e2.name, same_v);
    let name_b = enzyme_at(&vs_b, v_e1.name, v_e2.name, same_v);
    ev.replaced_len = if replace_arc { arc1_len } else { arc2_len };
    ev.replaced_alt_len = if replace_arc { arc2_len } else { arc1_len };
    ev.kept_len = vlen - ev.replaced_len;
    ev.replaced_label = format!(
        "{} ({}) – {} ({})  {} bp",
        name_a, ta, name_b, tb, arc1_len
    );
    ev.replaced_alt_label = format!(
        "{} ({}) – {} ({})  {} bp",
        name_b, tb, name_a, ta, arc2_len
    );
    // kept arc: starts at kept_start cut, ends at kept_end cut
    let (start_cut, end_cut) = if replace_arc { (&vc_b, &vc_a) } else { (&vc_a, &vc_b) };
    let (kept_start, kept_end) = (start_cut.top, end_cut.top);
    let backbone = slice_between(&vector.seq, kept_start, kept_end, true);
    if backbone.len() != ev.kept_len {
        ev.kept_len = backbone.len();
    }
    // Normalize fragment cuts
    let fc_a = cut_end(&insert.seq, &fs_a, insert.is_circular());
    let fc_b = cut_end(&insert.seq, &fs_b, insert.is_circular());
    let (f_start, f_end) = if !insert.is_circular() && fc_a.top > fc_b.top {
        (fc_b.clone(), fc_a.clone())
    } else {
        (fc_a.clone(), fc_b.clone())
    };
    let il = ilen as i64;
    let frag_len = if insert.is_circular() {
        let d = (f_end.top - f_start.top).rem_euclid(il);
        if d == 0 { ilen } else { d as usize }
    } else if f_end.top > f_start.top {
        (f_end.top - f_start.top) as usize
    } else {
        0
    };
    ev.frag_len = frag_len;
    ev.vector_cuts = vec![ta, tb];
    ev.frag_cuts = vec![f_start.top, f_end.top];
    let f_start_name = if f_start.top == fc_a.top && f_start.bottom == fc_a.bottom {
        enzyme_at(&fs_a, f_e1.name, f_e2.name, same_f)
    } else {
        enzyme_at(&fs_b, f_e1.name, f_e2.name, same_f)
    };
    let f_end_name = if f_end.top == fc_b.top && f_end.bottom == fc_b.bottom {
        enzyme_at(&fs_b, f_e1.name, f_e2.name, same_f)
    } else {
        enzyme_at(&fs_a, f_e1.name, f_e2.name, same_f)
    };
    ev.frag_range_label = format!(
        "{} ({}) – {} ({})  {} bp",
        f_start_name, f_start.top, f_end_name, f_end.top, frag_len
    );
    if frag_len == 0 {
        ev.messages.push("The selected enzymes do not flank a fragment".to_string());
        return ev;
    }
    // ---- pieces ----
    let piece_forward = slice_between(&insert.seq, f_start.top, f_end.top, insert.is_circular());
    let piece_reverse_core = slice_between(&insert.seq, f_start.bottom, f_end.bottom, insert.is_circular());
    let piece_reverse = sequtil::revcomp(&piece_reverse_core);
    // overhangs
    let bb_start_oh = CutEnd { top: 0, bottom: 0, oh_type: start_cut.oh_type, oh_seq: start_cut.oh_seq.clone() };
    let bb_end_oh = CutEnd { top: 0, bottom: 0, oh_type: end_cut.oh_type, oh_seq: end_cut.oh_seq.clone() };
    let f_start_oh = CutEnd { top: 0, bottom: 0, oh_type: f_start.oh_type, oh_seq: f_start.oh_seq.clone() };
    let f_end_oh = CutEnd { top: 0, bottom: 0, oh_type: f_end.oh_type, oh_seq: f_end.oh_seq.clone() };
    // forward: backbone end joins piece start; piece end joins backbone start
    let fwd1 = compat(&bb_end_oh, &f_start_oh);
    let fwd2 = compat(&f_end_oh, &bb_start_oh);
    ev.forward_ok = fwd1 && fwd2;
    if !ev.forward_ok {
        let mut m = Vec::new();
        if !fwd1 {
            m.push(format!("Vector end ({}) vs fragment start ({})", bb_end_oh.label(), f_start_oh.label()));
        }
        if !fwd2 {
            m.push(format!("Fragment end ({}) vs vector start ({})", f_end_oh.label(), bb_start_oh.label()));
        }
        ev.forward_msg = m.join("; ");
    }
    // reverse: piece start = rc(f_end), piece end = rc(f_start)
    let r_start_oh = rc_cut_end(&f_end_oh);
    let r_end_oh = rc_cut_end(&f_start_oh);
    let rev1 = compat(&bb_end_oh, &r_start_oh);
    let rev2 = compat(&r_end_oh, &bb_start_oh);
    ev.reverse_ok = rev1 && rev2;
    if !ev.reverse_ok {
        let mut m = Vec::new();
        if !rev1 {
            m.push(format!("Vector end ({}) vs fragment start ({})", bb_end_oh.label(), r_start_oh.label()));
        }
        if !rev2 {
            m.push(format!("Fragment end ({}) vs vector start ({})", r_end_oh.label(), bb_start_oh.label()));
        }
        ev.reverse_msg = m.join("; ");
    }
    let piece_for_orientation = if reverse {
        if !ev.reverse_ok {
            return ev;
        }
        piece_reverse
    } else {
        if !ev.forward_ok {
            return ev;
        }
        piece_forward
    };
    // ---- assemble product ----
    let mut product_seq = backbone.clone();
    product_seq.extend_from_slice(&piece_for_orientation);
    ev.product_len = product_seq.len();
    let mut out_feats: Vec<Feature> = Vec::new();
    let mut out_primers: Vec<Primer> = Vec::new();
    let mut next_fid = 1u32;
    let mut next_pid = 1u32;
    map_backbone_annotations(
        vector,
        kept_start as usize,
        ev.kept_len,
        0,
        &mut next_fid,
        &mut next_pid,
        &mut out_feats,
        &mut out_primers,
    );
    map_region_annotations(
        insert,
        f_start.top as usize,
        frag_len,
        insert.is_circular(),
        ev.kept_len,
        reverse,
        &mut next_fid,
        &mut next_pid,
        &mut out_feats,
        &mut out_primers,
    );
    let orientation_txt = if reverse { "reverse" } else { "forward" };
    let details = format!(
        "Vector {} cut with {} and {}; fragment from {} ({} orientation) inserted; replaced {} bp with {} bp",
        vector.display_name(),
        name_a,
        name_b,
        insert.display_name(),
        orientation_txt,
        ev.replaced_len,
        frag_len
    );
    ev.product = Some(CloningProduct {
        seq: product_seq,
        features: out_feats,
        primers: out_primers,
        details: details.clone(),
        parents: vec![vector.display_name(), insert.display_name()],
    });
    let _ = product_name;
    ev
}

// ---------------------------------------------------------------------------
// PCR
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
pub struct PcrProduct {
    pub seq: Vec<u8>,
    pub features: Vec<Feature>,
    pub primers: Vec<Primer>,
    pub details: String,
}

#[derive(Clone, Debug)]
pub struct PcrEval {
    pub ok: bool,
    pub messages: Vec<String>,
    pub fwd_tm: f64,
    pub rev_tm: f64,
    pub fwd_anneal_len: usize,
    pub rev_anneal_len: usize,
    pub fwd_tail_len: usize,
    pub rev_tail_len: usize,
    pub fwd_site: Option<(usize, usize)>, // 0-based half-open on top strand
    pub rev_site: Option<(usize, usize)>,
    pub product_len: usize,
    pub region_start: usize, // 0-based start on template (top strand)
    pub region_end: usize,
    pub template_len: usize,
    pub product: Option<PcrProduct>,
}

fn find_primer_suffix_match(primer: &[u8], template: &[u8], circular: bool, reverse_primer: bool) -> Option<(usize, usize)> {
    // returns (template_start, matched_len) of the annealed part on the top strand
    let n = template.len();
    let m = primer.len();
    if n == 0 || m == 0 {
        return None;
    }
    let min_len = 8.min(m);
    for k in (min_len..=m).rev() {
        let suffix = &primer[m - k..];
        let query: Vec<u8> = if reverse_primer {
            sequtil::revcomp(suffix)
        } else {
            suffix.to_vec()
        };
        if k > n {
            continue;
        }
        let positions: Vec<usize> = if circular {
            (0..n)
                .filter(|&i| (0..k).all(|j| template[(i + j) % n].eq_ignore_ascii_case(&query[j])))
                .collect()
        } else {
            (0..=n - k)
                .filter(|&i| template[i..i + k].eq_ignore_ascii_case(&query))
                .collect()
        };
        if !positions.is_empty() {
            // choose first position in template coordinates
            let p = positions[0];
            return Some((p, k));
        }
    }
    None
}

/// Evaluate a PCR with two primers against a template.
pub fn evaluate_pcr(template: &DnaDoc, fwd_primer: &str, rev_primer: &str, circular_override: Option<bool>) -> PcrEval {
    let mut ev = PcrEval {
        ok: false,
        messages: Vec::new(),
        fwd_tm: 0.0,
        rev_tm: 0.0,
        fwd_anneal_len: 0,
        rev_anneal_len: 0,
        fwd_tail_len: 0,
        rev_tail_len: 0,
        fwd_site: None,
        rev_site: None,
        product_len: 0,
        region_start: 0,
        region_end: 0,
        template_len: template.len(),
        product: None,
    };
    let fp: Vec<u8> = fwd_primer.bytes().map(|b| b.to_ascii_uppercase()).filter(|b| matches!(b, b'A' | b'C' | b'G' | b'T')).collect();
    let rp: Vec<u8> = rev_primer.bytes().map(|b| b.to_ascii_uppercase()).filter(|b| matches!(b, b'A' | b'C' | b'G' | b'T')).collect();
    let tmpl = &template.seq;
    let n = tmpl.len();
    if n == 0 {
        ev.messages.push("The template has no sequence".to_string());
        return ev;
    }
    // For PCR the template may be treated as linear even when circular (amplicon cannot wrap more than once).
    let circular = circular_override.unwrap_or(template.is_circular());
    let fwd_short = fp.len() < 4;
    let rev_short = rp.len() < 4;
    if fwd_short {
        ev.messages.push("Forward primer is too short".to_string());
    }
    if rev_short {
        ev.messages.push("Reverse primer is too short".to_string());
    }
    // Each primer that is long enough is still matched on its own: the dialog shows whether the
    // forward primer anneals while the reverse primer is still being typed (and the other way
    // round), and the product is only built once both primers are usable.
    let f_match = if fwd_short { None } else { find_primer_suffix_match(&fp, tmpl, circular, false) };
    let r_match = if rev_short { None } else { find_primer_suffix_match(&rp, tmpl, circular, true) };
    if !fwd_short {
        match f_match {
            Some((pos, k)) => {
                ev.fwd_anneal_len = k;
                ev.fwd_tail_len = fp.len() - k;
                ev.fwd_site = Some((pos, pos + k));
                ev.fwd_tm = sequtil::tm_default(&fp[fp.len() - k..]);
            }
            None => ev.messages.push("Forward primer does not anneal to the template".to_string()),
        }
    }
    if !rev_short {
        match r_match {
            Some((pos, k)) => {
                ev.rev_anneal_len = k;
                ev.rev_tail_len = rp.len() - k;
                ev.rev_site = Some((pos, pos + k));
                ev.rev_tm = sequtil::tm_default(&rp[rp.len() - k..]);
            }
            None => ev.messages.push("Reverse primer does not anneal to the template".to_string()),
        }
    }
    if fwd_short || rev_short {
        return ev;
    }
    let (fs, fe) = match ev.fwd_site {
        Some(x) => x,
        None => return ev,
    };
    let (rs, re) = match ev.rev_site {
        Some(x) => x,
        None => return ev,
    };
    // region on template from fs to re (clockwise)
    let region_len = if circular {
        let d = ((re as isize - fs as isize).rem_euclid(n as isize)) as usize;
        if d == 0 { n } else { d }
    } else if re > fs {
        re - fs
    } else {
        ev.messages.push("The primers point away from each other on a linear template".to_string());
        return ev;
    };
    if circular && region_len > n {
        ev.messages.push("Amplicon would be longer than the template".to_string());
        return ev;
    }
    // build product: fwd tail + template[fs..re] + rc(rev tail)
    let fwd_tail = &fp[..ev.fwd_tail_len];
    let rev_tail_rc = sequtil::revcomp(&rp[..ev.rev_tail_len]);
    // On a circular template the reverse primer's site may wrap past the origin (re >= n).
    let re_mod = if circular { re % n } else { re };
    let core = if circular {
        if re_mod <= fs {
            let mut v = tmpl[fs..].to_vec();
            v.extend_from_slice(&tmpl[..re_mod]);
            v
        } else {
            tmpl[fs..re_mod].to_vec()
        }
    } else {
        tmpl[fs..re].to_vec()
    };
    let mut product_seq = fwd_tail.to_vec();
    product_seq.extend_from_slice(&core);
    product_seq.extend_from_slice(&rev_tail_rc);
    ev.product_len = product_seq.len();
    ev.region_start = fs;
    ev.region_end = re;
    // annotations fully inside template region
    let mut out_feats: Vec<Feature> = Vec::new();
    let mut out_primers: Vec<Primer> = Vec::new();
    let mut next_fid = 1u32;
    let mut next_pid = 1u32;
    let offset = ev.fwd_tail_len;
    map_region_annotations(template, fs, region_len, circular, offset, false, &mut next_fid, &mut next_pid, &mut out_feats, &mut out_primers);
    // add the two primers as new primer records with full-length binding sites
    let mut p1 = Primer::new(0, "Forward primer", &String::from_utf8_lossy(&fp));
    p1.bindings = vec![Binding {
        start: 0,
        end: fp.len(),
        bound_strand: 1,
        annealed: String::from_utf8_lossy(&fp).to_string(),
        tm: ev.fwd_tm as f32,
        mismatches: Vec::new(),
    }];
    p1.id = next_pid;
    next_pid += 1;
    let mut p2 = Primer::new(0, "Reverse primer", &String::from_utf8_lossy(&rp));
    p2.bindings = vec![Binding {
        start: product_seq.len() - rp.len(),
        end: product_seq.len(),
        bound_strand: 0,
        annealed: String::from_utf8_lossy(&rp).to_string(),
        tm: ev.rev_tm as f32,
        mismatches: Vec::new(),
    }];
    p2.id = next_pid;
    out_primers.push(p1);
    out_primers.push(p2);
    let details = format!(
        "PCR product from {}: {} bp ({} + {} bp template + {} bp tails)",
        template.display_name(),
        ev.product_len,
        ev.fwd_tail_len,
        region_len,
        ev.rev_tail_len
    );
    ev.product = Some(PcrProduct {
        seq: product_seq,
        features: out_feats,
        primers: out_primers,
        details,
    });
    ev.ok = true;
    ev
}

// ---------------------------------------------------------------------------
// Golden Gate assembly
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
pub struct GgFragment {
    pub part_idx: usize,
    pub part_name: String,
    pub seq: Vec<u8>,
    pub start_oh: String,
    pub end_oh: String,
    /// top-strand start coordinate of the fragment on its source part
    pub src_start: usize,
    pub circular: bool,
    pub top_cut: i64,
}

#[derive(Clone, Debug)]
pub struct GgProduct {
    pub seq: Vec<u8>,
    pub features: Vec<Feature>,
    pub primers: Vec<Primer>,
    pub details: String,
    pub order: Vec<usize>, // indices into fragments
}

#[derive(Clone, Debug)]
pub struct GgEval {
    pub ok: bool,
    pub enzyme_name: String,
    pub enzyme_ok: bool,
    pub fragments: Vec<GgFragment>,
    pub part_site_counts: Vec<usize>,
    pub messages: Vec<String>,
    pub product: Option<GgProduct>,
    /// Read-only observations about the evaluation that never change `ok`: whether the overhangs
    /// of the assembled fragments are distinct, non-palindromic and not reverse complements of
    /// each other, the per-part site counts, and whether the product can be cut again by the same
    /// enzyme.
    pub diagnostics: Vec<String>,
}

fn gg_fragments_for_part(part_idx: usize, doc: &DnaDoc, enz: &Enzyme) -> (Vec<GgFragment>, usize, Vec<String>) {
    let mut msgs = Vec::new();
    let seq = &doc.seq;
    let n = seq.len() as i64;
    let circular = doc.is_circular();
    let hits = enzymes::find_sites(seq, enz, circular);
    let mut valid_hits: Vec<SiteHit> = Vec::new();
    for h in &hits {
        if !h.is_five_prime() {
            continue;
        }
        if !circular {
            if h.top_cut < 0 || h.bottom_cut < 0 || h.top_cut > n || h.bottom_cut > n {
                continue;
            }
        }
        valid_hits.push(h.clone());
    }
    let count = hits.len();
    if !hits.is_empty() && valid_hits.is_empty() {
        msgs.push(format!("{} sites in {} do not produce usable 5' overhangs", enz.name, doc.display_name()));
    }
    // build cuts
    struct Cut {
        t: i64,
        b: i64,
        oh: String,
    }
    let mut cuts: Vec<Cut> = Vec::new();
    for h in &valid_hits {
        let t = h.top_cut;
        let b = h.bottom_cut;
        let oh = h.overhang.clone();
        if !cuts.iter().any(|c| c.t == t) {
            cuts.push(Cut { t, b, oh });
        }
    }
    cuts.sort_by_key(|c| c.t);
    let mut frags = Vec::new();
    if cuts.is_empty() {
        return (frags, count, msgs);
    }
    if circular {
        let k = cuts.len();
        if k == 1 {
            return (frags, count, msgs);
        }
        for i in 0..k {
            let a = &cuts[i];
            let b = &cuts[(i + 1) % k];
            let mut end_t = b.t.rem_euclid(n);
            let start_t = a.t.rem_euclid(n);
            if end_t <= start_t {
                end_t += n;
            }
            let s = slice_between(seq, start_t, end_t, true);
            frags.push(GgFragment {
                part_idx,
                part_name: doc.display_name(),
                seq: s,
                start_oh: a.oh.clone(),
                end_oh: b.oh.clone(),
                src_start: start_t as usize,
                circular: true,
                top_cut: a.t,
            });
        }
    } else {
        let k = cuts.len();
        if k < 2 {
            return (frags, count, msgs);
        }
        for i in 0..k - 1 {
            let a = &cuts[i];
            let b = &cuts[i + 1];
            if b.t <= a.t {
                continue;
            }
            let s = seq[a.t as usize..b.t as usize].to_vec();
            frags.push(GgFragment {
                part_idx,
                part_name: doc.display_name(),
                seq: s,
                start_oh: a.oh.clone(),
                end_oh: b.oh.clone(),
                src_start: a.t as usize,
                circular: false,
                top_cut: a.t,
            });
        }
    }
    (frags, count, msgs)
}

/// Evaluate a Golden Gate assembly. `parts[0]` is the vector (destination), the rest are inserts.
pub fn evaluate_golden_gate(parts: &[&DnaDoc], enzyme_name: &str) -> GgEval {
    let mut ev = GgEval {
        ok: false,
        enzyme_name: enzyme_name.trim().to_string(),
        enzyme_ok: false,
        fragments: Vec::new(),
        part_site_counts: Vec::new(),
        messages: Vec::new(),
        product: None,
        diagnostics: Vec::new(),
    };
    let enz = match enzymes::enzyme_by_name(enzyme_name) {
        Some(e) => e,
        None => {
            ev.messages.push(format!("Unknown enzyme \"{}\"", enzyme_name.trim()));
            return ev;
        }
    };
    if !enz.is_type_iis() || enz.is_blunt() || !enz.is_five_prime() {
        ev.messages.push(format!("{} is not a Type IIS enzyme that leaves 5' overhangs; Golden Gate assembly needs one (e.g. BsaI, BsmBI, BbsI, SapI)", enz.name));
        return ev;
    }
    ev.enzyme_ok = true;
    if parts.len() < 2 {
        ev.messages.push("Choose a vector and at least one fragment".to_string());
        return ev;
    }
    let part_names: Vec<String> = parts.iter().map(|d| d.display_name()).collect();
    let mut all_frags: Vec<GgFragment> = Vec::new();
    for (idx, doc) in parts.iter().enumerate() {
        let (frags, count, msgs) = gg_fragments_for_part(idx, doc, enz);
        ev.part_site_counts.push(count);
        ev.messages.extend(msgs);
        if count == 0 {
            ev.messages.push(format!("No {} sites found in {}", enz.name, doc.display_name()));
        }
        all_frags.extend(frags);
    }
    ev.fragments = all_frags;
    if ev.fragments.is_empty() {
        ev.diagnostics = golden_gate_diagnostics(&ev.fragments, None, &part_names, &ev.part_site_counts, enz, None);
        return ev;
    }
    let nparts = parts.len();
    let nfrags = ev.fragments.len();
    // search for a circular assembly starting from a vector fragment and using at least one fragment from every part
    let mut solution: Option<Vec<usize>> = None;
    let max_depth = (nfrags).min(14);
    fn dfs(
        frags: &[GgFragment],
        path: &mut Vec<usize>,
        used: &mut Vec<bool>,
        start_oh: &str,
        cur_end: &str,
        nparts: usize,
        max_depth: usize,
        solution: &mut Option<Vec<usize>>,
    ) {
        if solution.is_some() {
            return;
        }
        if path.len() >= 2 && cur_end == start_oh {
            // check coverage of all parts
            let mut seen = vec![false; nparts];
            for &fi in path.iter() {
                seen[frags[fi].part_idx] = true;
            }
            if seen.iter().all(|&x| x) {
                *solution = Some(path.clone());
            }
            return;
        }
        if path.len() >= max_depth {
            return;
        }
        for (i, f) in frags.iter().enumerate() {
            if used[i] {
                continue;
            }
            if f.start_oh != cur_end {
                continue;
            }
            // do not close before all parts are represented
            if f.end_oh == start_oh {
                let mut seen = vec![false; nparts];
                for &fi in path.iter() {
                    seen[frags[fi].part_idx] = true;
                }
                seen[f.part_idx] = true;
                if !seen.iter().all(|&x| x) {
                    continue;
                }
            }
            used[i] = true;
            path.push(i);
            dfs(frags, path, used, start_oh, &f.end_oh, nparts, max_depth, solution);
            path.pop();
            used[i] = false;
            if solution.is_some() {
                return;
            }
        }
    }
    let mut used = vec![false; nfrags];
    'outer: for (i, f) in ev.fragments.iter().enumerate() {
        if f.part_idx != 0 {
            continue;
        }
        used[i] = true;
        let mut path = vec![i];
        dfs(&ev.fragments, &mut path, &mut used, &f.start_oh.clone(), &f.end_oh.clone(), nparts, max_depth, &mut solution);
        used[i] = false;
        if solution.is_some() {
            break 'outer;
        }
    }
    let sol = match solution {
        Some(s) => s,
        None => {
            if ev.messages.is_empty() {
                ev.messages.push("No valid assembly: the fragment overhangs do not match".to_string());
            } else {
                ev.messages.push("No valid assembly: the fragment overhangs do not match".to_string());
            }
            ev.diagnostics = golden_gate_diagnostics(&ev.fragments, None, &part_names, &ev.part_site_counts, enz, None);
            return ev;
        }
    };
    // build product
    let mut product_seq: Vec<u8> = Vec::new();
    let mut out_feats: Vec<Feature> = Vec::new();
    let mut out_primers: Vec<Primer> = Vec::new();
    let mut next_fid = 1u32;
    let mut next_pid = 1u32;
    for &fi in &sol {
        let f = &ev.fragments[fi];
        let doc = parts[f.part_idx];
        let offset = product_seq.len();
        map_region_annotations(
            doc,
            f.src_start,
            f.seq.len(),
            f.circular,
            offset,
            false,
            &mut next_fid,
            &mut next_pid,
            &mut out_feats,
            &mut out_primers,
        );
        product_seq.extend_from_slice(&f.seq);
    }
    let order_names: Vec<String> = sol.iter().map(|&i| ev.fragments[i].part_name.clone()).collect();
    let details = format!(
        "Golden Gate assembly with {}: {} ({} fragments, {} bp) assembled from {}",
        enz.name,
        parts[0].display_name(),
        sol.len(),
        product_seq.len(),
        order_names.join(" + ")
    );
    let diagnostics = golden_gate_diagnostics(&ev.fragments, Some(&sol), &part_names, &ev.part_site_counts, enz, Some(&product_seq));
    ev.product = Some(GgProduct {
        seq: product_seq,
        features: out_feats,
        primers: out_primers,
        details,
        order: sol,
    });
    ev.ok = true;
    ev.diagnostics = diagnostics;
    ev
}

/// Read-only Golden Gate diagnostics (1.11.0): the facts the path search does not check. They are
/// stored in [`GgEval::diagnostics`] and never influence `ok`.
///
/// * overhang uniqueness, palindromes and reverse-complement pairs of the assembled fragments
///   (or of every candidate fragment when no assembly path was found),
/// * the per-part site counts already computed during the evaluation,
/// * whether the assembled product still contains usable sites for the same enzyme.
fn golden_gate_diagnostics(
    fragments: &[GgFragment],
    order: Option<&[usize]>,
    part_names: &[String],
    site_counts: &[usize],
    enz: &Enzyme,
    product_seq: Option<&[u8]>,
) -> Vec<String> {
    fn bump(list: &mut Vec<(String, usize)>, oh: String) {
        match list.iter_mut().find(|(x, _)| *x == oh) {
            Some((_, c)) => *c += 1,
            None => list.push((oh, 1)),
        }
    }
    fn count(list: &[(String, usize)], oh: &str) -> usize {
        list.iter().find(|(x, _)| x == oh).map(|(_, c)| *c).unwrap_or(0)
    }
    let norm = |s: &str| s.trim().to_ascii_uppercase();
    let palindromic = |oh: &str| sequtil::revcomp_str(oh) == oh;
    let mut out: Vec<String> = Vec::new();
    match order {
        Some(order) => {
            let frags: Vec<&GgFragment> = order.iter().filter_map(|&i| fragments.get(i)).collect();
            let mut junctions: Vec<String> = Vec::new();
            let mut starts: Vec<(String, usize)> = Vec::new();
            let mut ends: Vec<(String, usize)> = Vec::new();
            for f in &frags {
                let s = norm(&f.start_oh);
                let e = norm(&f.end_oh);
                if !s.is_empty() && !junctions.contains(&s) {
                    junctions.push(s.clone());
                }
                bump(&mut starts, s);
                bump(&mut ends, e);
            }
            let mut issues: Vec<String> = Vec::new();
            for oh in &junctions {
                if palindromic(oh) {
                    issues.push(format!("Overhangs: {} is palindromic (self-complementary)", oh));
                }
                let ns = count(&starts, oh);
                if ns > 1 {
                    issues.push(format!("Overhangs: {} is the start overhang of {} fragments of the assembly", oh, ns));
                }
                let ne = count(&ends, oh);
                if ne > 1 {
                    issues.push(format!("Overhangs: {} is the end overhang of {} fragments of the assembly", oh, ne));
                }
            }
            // Two junctions whose overhangs are reverse complements (e.g. AGGT and ACCT) are each
            // distinct and non-palindromic, yet their ends can also ligate head-to-head (two start
            // overhangs) or tail-to-tail (two end overhangs): they are not independent ligation sites.
            for (i, a) in junctions.iter().enumerate() {
                for b in &junctions[i + 1..] {
                    if sequtil::revcomp_str(a) == *b {
                        issues.push(format!(
                            "Overhangs: {} and {} are reverse complements (their ends can also ligate head-to-head or tail-to-tail)",
                            a, b
                        ));
                    }
                }
            }
            if issues.is_empty() {
                out.push(format!("Overhangs: {} junction(s) ({}) — all distinct, non-palindromic, no reverse-complement pairs", junctions.len(), junctions.join(", ")));
            } else {
                out.extend(issues);
            }
        }
        None => {
            if !fragments.is_empty() {
                let mut distinct: Vec<String> = Vec::new();
                let mut pal: Vec<String> = Vec::new();
                let mut start_set: Vec<String> = Vec::new();
                let mut end_set: Vec<String> = Vec::new();
                for f in fragments {
                    for (oh, is_start) in [(norm(&f.start_oh), true), (norm(&f.end_oh), false)] {
                        if oh.is_empty() {
                            continue;
                        }
                        let set = if is_start { &mut start_set } else { &mut end_set };
                        if !set.contains(&oh) {
                            set.push(oh.clone());
                        }
                        if !distinct.contains(&oh) {
                            distinct.push(oh.clone());
                        }
                        if palindromic(&oh) && !pal.contains(&oh) {
                            pal.push(oh);
                        }
                    }
                }
                // Reverse-complement pairs that could cross-ligate: two start overhangs (head-to-head)
                // or two end overhangs (tail-to-tail). A start overhang and an end overhang with
                // reverse-complement strings expose the same tail (end overhangs are read on the
                // opposite strand), so they are not a pair.
                let mut comp: Vec<String> = Vec::new();
                for set in [&start_set, &end_set] {
                    for (i, a) in set.iter().enumerate() {
                        for b in &set[i + 1..] {
                            if sequtil::revcomp_str(a) == *b {
                                let pair = format!("{}/{}", a, b);
                                if !comp.contains(&pair) {
                                    comp.push(pair);
                                }
                            }
                        }
                    }
                }
                let mut line = format!("Overhangs: {} distinct overhang(s) across {} fragment(s) ({})", distinct.len(), fragments.len(), distinct.join(", "));
                if !pal.is_empty() {
                    line.push_str(&format!("; palindromic: {}", pal.join(", ")));
                }
                if !comp.is_empty() {
                    line.push_str(&format!("; reverse-complement pairs: {}", comp.join(", ")));
                }
                out.push(line);
            }
        }
    }
    if !part_names.is_empty() && part_names.len() == site_counts.len() {
        let parts: Vec<String> = part_names.iter().zip(site_counts.iter()).map(|(n, c)| format!("{} {}", n, c)).collect();
        out.push(format!("Sites per part ({}): {}", enz.name, parts.join(", ")));
    }
    if let Some(seq) = product_seq {
        let usable = enzymes::find_sites(seq, enz, true).iter().filter(|h| h.is_five_prime()).count();
        if usable == 0 {
            out.push(format!("Product re-digest: no usable {} sites remain in the {} bp product", enz.name, seq.len()));
        } else {
            out.push(format!("Product re-digest: {} usable {} site(s) remain in the {} bp product (it can be re-cut in the same reaction)", usable, enz.name, seq.len()));
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Agarose gel simulation
// ---------------------------------------------------------------------------

/// Standard 1 kb DNA ladder band sizes (bp).
pub const LADDER_1KB: &[usize] = &[10000, 8000, 6000, 5000, 4000, 3000, 2500, 2000, 1500, 1000, 750, 500, 250];

/// Simulate an agarose gel with an undigested lane plus one digest lane per enzyme.
pub fn simulate_gel(doc: &DnaDoc, enzymes_used: &[String]) -> GelState {
    let mut lanes: Vec<GelLane> = Vec::new();
    lanes.push(GelLane {
        name: "1 kb Ladder".to_string(),
        bands: LADDER_1KB
            .iter()
            .map(|&s| GelBand { size: s, label: format!("{}", s) })
            .collect(),
        is_ladder: true,
        color: egui::Color32::from_rgb(0x55, 0x55, 0x55),
    });
    // undigested
    lanes.push(GelLane {
        name: "Undigested".to_string(),
        bands: vec![GelBand { size: doc.len(), label: format!("{} bp", doc.len()) }],
        is_ladder: false,
        color: egui::Color32::from_rgb(0x2d, 0x5f, 0xa8),
    });
    let palette = [
        egui::Color32::from_rgb(0x1f, 0x7a, 0x3d),
        egui::Color32::from_rgb(0xb0, 0x3a, 0x2e),
        egui::Color32::from_rgb(0x7a, 0x3d, 0xa8),
        egui::Color32::from_rgb(0xb8, 0x6e, 0x00),
    ];
    for (idx, name) in enzymes_used.iter().enumerate() {
        let enz = match enzymes::enzyme_by_name(name) {
            Some(e) => e,
            None => continue,
        };
        let hits = enzymes::find_sites(&doc.seq, enz, doc.is_circular());
        if hits.is_empty() {
            continue;
        }
        let frags = digest(&doc.seq, doc.is_circular(), &hits);
        let mut sizes: Vec<usize> = frags.iter().map(|f| f.len).collect();
        sizes.sort_by(|a, b| b.cmp(a));
        lanes.push(GelLane {
            name: enz.name.to_string(),
            bands: sizes
                .iter()
                .map(|&s| GelBand { size: s, label: format!("{} bp", s) })
                .collect(),
            is_ladder: false,
            color: palette[idx % palette.len()],
        });
    }
    let title = format!("{} — simulated agarose gel", doc.display_name());
    GelState { lanes, title }
}

/// Linearize a circular document by rotating so that `pos` becomes the first base, then setting linear topology.
pub fn linearize_in_place(doc: &mut DnaDoc, pos: usize) {
    if doc.is_circular() {
        doc.rotate_to(pos % doc.len().max(1));
    }
    doc.topology = Topology::Linear;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn golden_gate_fixture_assembles_the_dsred_insert() {
        let (vector, insert) = crate::test_fixtures::golden_gate_pair();
        let ev = evaluate_golden_gate(&[&vector, &insert], "BsaI");
        assert!(ev.ok, "messages: {:?}", ev.messages);
        let prod = ev.product.unwrap();
        assert_eq!(prod.seq.len(), 2399, "the stuffer is replaced by the DsRed insert");
        assert_eq!(prod.seq.len(), vector.len() - (crate::test_fixtures::GG_STUFFER_LEN + 60) + crate::test_fixtures::GG_GENE_LEN + 24);
        assert!(prod.features.len() >= 5, "features kept: {}", prod.features.len());
        assert!(prod.features.iter().any(|f| f.name == "DsRed"), "features: {:?}", prod.features.iter().map(|f| &f.name).collect::<Vec<_>>());
        assert!(prod.features.iter().any(|f| f.name == "CMV promoter"), "acceptor features kept: {:?}", prod.features.iter().map(|f| &f.name).collect::<Vec<_>>());
        assert!(!prod.features.iter().any(|f| f.name == "stuffer"), "the stuffer feature is removed with the stuffer");
    }

    #[test]
    fn golden_gate_diagnostics_report_overhangs_sites_and_recut() {
        let (vector, insert) = crate::test_fixtures::golden_gate_pair();
        let ev = evaluate_golden_gate(&[&vector, &insert], "BsaI");
        assert!(ev.ok, "messages: {:?}", ev.messages);
        // diagnostics are read-only: they never change the verdict or its messages
        assert!(ev.messages.is_empty(), "messages: {:?}", ev.messages);
        assert_eq!(ev.diagnostics.len(), 3, "{:?}", ev.diagnostics);
        assert_eq!(ev.diagnostics[0], "Overhangs: 2 junction(s) (ACGA, GCTT) — all distinct, non-palindromic, no reverse-complement pairs");
        assert_eq!(ev.diagnostics[1], "Sites per part (BsaI): pAcceptor - Golden Gate vector 2, DsRed BsaI insert 2");
        // the acceptor keeps its two flanking BsaI sites in the assembled product
        assert_eq!(
            ev.diagnostics[2],
            "Product re-digest: 2 usable BsaI site(s) remain in the 2399 bp product (it can be re-cut in the same reaction)"
        );
        // a second part without BsaI sites yields no assembly; the diagnostics still report the facts
        let mut other = crate::test_fixtures::dsred_gene();
        other.filename = "DsRed gene.dna".to_string();
        let none = evaluate_golden_gate(&[&vector, &other], "BsaI");
        assert!(!none.ok);
        assert_eq!(none.diagnostics.len(), 2, "{:?}", none.diagnostics);
        assert_eq!(none.diagnostics[0], "Overhangs: 2 distinct overhang(s) across 2 fragment(s) (GCTT, ACGA)");
        assert_eq!(none.diagnostics[1], "Sites per part (BsaI): pAcceptor - Golden Gate vector 2, DsRed gene 0");
    }

    #[test]
    fn golden_gate_diagnostics_flag_palindromic_and_shared_overhangs() {
        fn frag(part_idx: usize, start_oh: &str, end_oh: &str) -> GgFragment {
            GgFragment {
                part_idx,
                part_name: format!("p{}", part_idx),
                seq: Vec::new(),
                start_oh: start_oh.to_string(),
                end_oh: end_oh.to_string(),
                src_start: 0,
                circular: true,
                top_cut: 0,
            }
        }
        let enz = enzymes::enzyme_by_name("BsaI").unwrap();
        // a closed path with a palindromic overhang (GATC) and one overhang used twice at each end
        let frags = vec![
            frag(0, "GATC", "ACGA"),
            frag(1, "ACGA", "TGCT"),
            frag(0, "TGCT", "ACGA"),
            frag(0, "ACGA", "GATC"),
        ];
        let order = [0usize, 1, 2, 3];
        let diags = golden_gate_diagnostics(&frags, Some(&order), &[], &[], &enz, None);
        assert!(diags.iter().any(|d| d == "Overhangs: GATC is palindromic (self-complementary)"), "{:?}", diags);
        assert!(diags.iter().any(|d| d == "Overhangs: ACGA is the start overhang of 2 fragments of the assembly"), "{:?}", diags);
        assert!(diags.iter().any(|d| d == "Overhangs: ACGA is the end overhang of 2 fragments of the assembly"), "{:?}", diags);
        assert!(diags.iter().all(|d| !d.contains("all distinct")), "{:?}", diags);
        // a clean path: one positive line, then the site counts
        let clean = vec![frag(0, "GCTT", "ACGA"), frag(1, "ACGA", "GCTT")];
        let d2 = golden_gate_diagnostics(&clean, Some(&[0, 1]), &["pVec".to_string(), "pIns".to_string()], &[2, 2], &enz, None);
        assert_eq!(d2.len(), 2, "{:?}", d2);
        assert_eq!(d2[0], "Overhangs: 2 junction(s) (GCTT, ACGA) — all distinct, non-palindromic, no reverse-complement pairs");
        assert_eq!(d2[1], "Sites per part (BsaI): pVec 2, pIns 2");
        // a product that still carries usable sites vs. one that does not
        let recut = b"AAAAAGGTCTCAAAAAAGGTCTCAAAA".to_vec();
        let d3 = golden_gate_diagnostics(&clean, Some(&[0, 1]), &[], &[], &enz, Some(&recut));
        assert_eq!(d3.len(), 2, "{:?}", d3);
        assert_eq!(d3[1], "Product re-digest: 2 usable BsaI site(s) remain in the 27 bp product (it can be re-cut in the same reaction)");
        let clean_product = b"AAAAAAAAAAAAAAAAAAAAAAAAAAAA".to_vec();
        let d4 = golden_gate_diagnostics(&clean, Some(&[0, 1]), &[], &[], &enz, Some(&clean_product));
        assert_eq!(d4.len(), 2, "{:?}", d4);
        assert_eq!(d4[1], "Product re-digest: no usable BsaI sites remain in the 28 bp product");
    }

    #[test]
    fn golden_gate_diagnostics_flag_reverse_complement_overhangs() {
        fn frag(part_idx: usize, start_oh: &str, end_oh: &str) -> GgFragment {
            GgFragment {
                part_idx,
                part_name: format!("p{}", part_idx),
                seq: Vec::new(),
                start_oh: start_oh.to_string(),
                end_oh: end_oh.to_string(),
                src_start: 0,
                circular: true,
                top_cut: 0,
            }
        }
        let enz = enzymes::enzyme_by_name("BsaI").unwrap();
        // AGGT and ACCT are distinct and neither is palindromic, but they are reverse complements:
        // their ends can ligate head-to-head or tail-to-tail, so the path is not reported as clean
        let frags = vec![frag(0, "AGGT", "ACCT"), frag(1, "ACCT", "AGGT")];
        let diags = golden_gate_diagnostics(&frags, Some(&[0, 1]), &[], &[], &enz, None);
        assert_eq!(
            diags,
            vec!["Overhangs: AGGT and ACCT are reverse complements (their ends can also ligate head-to-head or tail-to-tail)".to_string()],
            "{:?}",
            diags
        );
        assert!(diags.iter().all(|d| !d.contains("all distinct")), "a complementary pair is not reported as clean: {:?}", diags);
        // a palindromic overhang is reported once as palindromic, not again as its own pair
        let pal = vec![frag(0, "GATC", "TGCT"), frag(1, "TGCT", "GATC")];
        let d_pal = golden_gate_diagnostics(&pal, Some(&[0, 1]), &[], &[], &enz, None);
        assert_eq!(d_pal, vec!["Overhangs: GATC is palindromic (self-complementary)".to_string()], "{:?}", d_pal);
        // no path: the summary names the complementary pair when both occur at the same end type...
        let open = vec![frag(0, "AGGT", "TTTT"), frag(1, "ACCT", "CCCC")];
        let d_open = golden_gate_diagnostics(&open, None, &[], &[], &enz, None);
        assert_eq!(
            d_open,
            vec!["Overhangs: 4 distinct overhang(s) across 2 fragment(s) (AGGT, TTTT, ACCT, CCCC); reverse-complement pairs: AGGT/ACCT".to_string()],
            "{:?}",
            d_open
        );
        // ...but not when one is a start overhang and the other an end overhang: end overhangs are
        // read on the opposite strand, so those two fragments expose the same tail, not complementary ones
        let mixed = vec![frag(0, "AGGT", "GGGG"), frag(1, "CCCC", "ACCT")];
        let d_mixed = golden_gate_diagnostics(&mixed, None, &[], &[], &enz, None);
        assert_eq!(
            d_mixed,
            vec!["Overhangs: 4 distinct overhang(s) across 2 fragment(s) (AGGT, GGGG, CCCC, ACCT)".to_string()],
            "{:?}",
            d_mixed
        );
    }

    #[test]
    fn restriction_cloning_of_pbad30_with_the_cmr_insert() {
        // pBAD30 supplies the vector: its multiple cloning site has single KpnI and SalI sites
        let (vector, insert) = crate::test_fixtures::restriction_pair();
        let ev = evaluate_restriction_cloning(&vector, &insert, "KpnI", "SalI", "SalI", "KpnI", true, true, "pBAD30-CmR");
        assert!(ev.vector_has_sites && ev.fragment_has_sites, "{:?}", ev.messages);
        assert!(!ev.forward_ok, "forward should be incompatible");
        assert!(ev.reverse_ok, "reverse should be compatible: {}", ev.reverse_msg);
        assert_eq!(ev.replaced_len, 17, "the KpnI..SalI stretch of the pBAD30 MCS is replaced");
        assert_eq!(ev.kept_len, 4923 - 17);
        let prod = ev.product.expect("product");
        assert_eq!(prod.seq.len(), 5574);
        assert_eq!(prod.seq.len(), ev.kept_len + ev.frag_len - 8, "the two 4-nt sticky ends are counted in the fragment");
        assert!(prod.features.iter().any(|f| f.name == "CmR"), "features: {:?}", prod.features.iter().map(|f| &f.name).collect::<Vec<_>>());
        assert!(prod.features.iter().any(|f| f.name == "araC"), "the vector features are kept: {:?}", prod.features.iter().map(|f| &f.name).collect::<Vec<_>>());
    }

    #[test]
    fn pcr_evaluates_each_primer_even_when_the_other_is_missing() {
        let doc = crate::test_fixtures::pbad30();
        let fwd = String::from_utf8_lossy(&doc.seq[..20]).to_string();
        let rc = sequtil::revcomp(&doc.seq[120..140]);
        let rev = String::from_utf8_lossy(&rc).to_string();
        // forward primer typed, reverse primer still empty: the forward primer is matched and its
        // anneal length is reported instead of a false "does not anneal"
        let only_fwd = evaluate_pcr(&doc, &fwd, "", None);
        assert!(!only_fwd.ok);
        assert_eq!(only_fwd.fwd_anneal_len, 20, "{:?}", only_fwd.messages);
        assert_eq!(only_fwd.fwd_site, Some((0, 20)));
        assert_eq!(only_fwd.fwd_tail_len, 0);
        assert_eq!(only_fwd.messages, vec!["Reverse primer is too short".to_string()]);
        assert!(only_fwd.product.is_none());
        // and the other way round
        let only_rev = evaluate_pcr(&doc, "", &rev, None);
        assert!(!only_rev.ok);
        assert_eq!(only_rev.rev_anneal_len, 20, "{:?}", only_rev.messages);
        assert_eq!(only_rev.rev_site, Some((120, 140)));
        assert_eq!(only_rev.messages, vec!["Forward primer is too short".to_string()]);
        // a primer that really does not match still says so while the other one is missing
        let bad = evaluate_pcr(&doc, "ACGTACGTACGTACGTACGT", "", None);
        assert_eq!(bad.fwd_anneal_len, 0);
        assert!(bad.messages.contains(&"Forward primer does not anneal to the template".to_string()), "{:?}", bad.messages);
        assert!(bad.messages.contains(&"Reverse primer is too short".to_string()), "{:?}", bad.messages);
        // with both primers the product is still built as before
        let both = evaluate_pcr(&doc, &fwd, &rev, None);
        assert!(both.ok, "{:?}", both.messages);
        assert_eq!(both.fwd_anneal_len, 20);
        assert_eq!(both.rev_anneal_len, 20);
        assert_eq!(both.product_len, 140);
    }

    #[test]
    fn pcr_of_the_cmr_template_matches_the_product() {
        let tmpl = crate::test_fixtures::pcr_template();
        let fwd = tmpl.primers.iter().find(|p| p.name == "CmR_FOR").unwrap().sequence.clone();
        let rev = tmpl.primers.iter().find(|p| p.name == "CmR_REV").unwrap().sequence.clone();
        let ev = evaluate_pcr(&tmpl, &fwd, &rev, None);
        assert!(ev.ok, "{:?}", ev.messages);
        let prod = ev.product.unwrap();
        assert_eq!(prod.seq.len(), 684);
        assert_eq!(prod.seq, crate::test_fixtures::pcr_product_seq(&tmpl));
        assert_eq!(ev.fwd_tail_len, 12);
        assert_eq!(ev.rev_tail_len, 12);
    }

    #[test]
    fn digest_circular_fragments_sum_to_length() {
        let doc = crate::test_fixtures::pbad30();
        let enz = enzymes::enzyme_by_name("EcoRI").unwrap();
        let hits = enzymes::find_sites(&doc.seq, enz, true);
        let frags = digest(&doc.seq, true, &hits);
        assert_eq!(frags.len(), 1);
        assert_eq!(frags[0].len, doc.len());
        let rows = enzymes::analyze_all(&doc.seq, true);
        let unique6 = enzymes::filter_rows(&rows, "Unique 6+ Cutters");
        assert!(unique6.len() > 20, "unique 6+ cutters: {}", unique6.len());
        for r in unique6.iter().take(10) {
            let f = digest(&doc.seq, true, &r.sites);
            let total: usize = f.iter().map(|x| x.len).sum();
            assert_eq!(total, doc.len(), "enzyme {}", r.enz.name);
        }
    }

    #[test]
    fn reverse_cloning_compatible_when_same_enzymes() {
        // Same enzyme pair in forward orientation (EcoRI + BamHI) should clone forward.
        let vector = crate::test_fixtures::pbad30();
        let insert = crate::test_fixtures::dsred_gene();
        let ev = evaluate_restriction_cloning(&vector, &insert, "EcoRI", "BamHI", "EcoRI", "BamHI", true, false, "test");
        // the DsRed CDS has neither an EcoRI nor a BamHI site -> expect an informative message.
        assert!(!ev.fragment_has_sites);
        assert!(!ev.messages.is_empty());
    }
}
