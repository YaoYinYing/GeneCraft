//! Gibson Assembly / In-Fusion style homology-based seamless cloning.
//!
//! Fragments are joined by short sequence overlaps ("homology arms") at their ends:
//! the 5' end of each insert matches the 3' end of the fragment before it, and its 3' end
//! matches the 5' end of the fragment after it. The vector backbone closes the circle.
//! A circular vector is linearized on the fly at the position discovered from the
//! homology; an already linear vector (a PCR-amplified or digested backbone) is used
//! with its ends as they are.

use crate::cloning;
use crate::model::{DnaDoc, Feature, Primer};

/// Smallest and largest homology arm accepted by default.
pub const DEFAULT_MIN_OVERLAP: usize = 15;
pub const DEFAULT_MAX_OVERLAP: usize = 40;
/// Hard limits for the overlap range.
pub const MIN_OVERLAP_LIMIT: usize = 8;
pub const MAX_OVERLAP_LIMIT: usize = 120;

/// Homology arm length range (bases).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HomologyOptions {
    pub min_overlap: usize,
    pub max_overlap: usize,
}

impl Default for HomologyOptions {
    fn default() -> Self {
        HomologyOptions { min_overlap: DEFAULT_MIN_OVERLAP, max_overlap: DEFAULT_MAX_OVERLAP }
    }
}

impl HomologyOptions {
    /// Validate the range, returning a user-facing message when it is unusable.
    pub fn validate(&self) -> Result<(), String> {
        if self.min_overlap < MIN_OVERLAP_LIMIT {
            return Err(format!("The minimum overlap must be at least {} bp.", MIN_OVERLAP_LIMIT));
        }
        if self.max_overlap > MAX_OVERLAP_LIMIT {
            return Err(format!("The maximum overlap must be at most {} bp.", MAX_OVERLAP_LIMIT));
        }
        if self.max_overlap < self.min_overlap {
            return Err("The maximum overlap must be greater than or equal to the minimum overlap.".to_string());
        }
        Ok(())
    }
}

/// Where the vector backbone was cut to accept the inserts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Linearization {
    /// The vector was already linear; its own ends are the backbone ends.
    Linear,
    /// A circular vector opened between `pos - 1` and `pos` (0-based; 0 = the origin), so the
    /// backbone reads `vector[pos..] + vector[..pos]`.
    Circular { pos: usize },
}

impl Linearization {
    /// Backbone start position in the source vector for this linearization.
    pub fn start(&self) -> usize {
        match self {
            Linearization::Linear => 0,
            Linearization::Circular { pos } => *pos,
        }
    }
    pub fn is_circular(&self) -> bool {
        matches!(self, Linearization::Circular { .. })
    }
}

/// One homology arm joining two neighbouring fragments.
#[derive(Clone, Debug, PartialEq)]
pub struct Junction {
    /// Fragment ending at this junction (its 3' end carries the arm).
    pub left: String,
    /// Fragment starting at this junction (its 5' end carries the arm).
    pub right: String,
    /// Length of the shared sequence in bases.
    pub overlap: usize,
    /// The shared sequence itself.
    pub sequence: String,
}

/// A finished assembly: circular product sequence plus mapped annotations.
#[derive(Clone, Debug)]
pub struct HomologyProduct {
    pub seq: Vec<u8>,
    pub features: Vec<Feature>,
    pub primers: Vec<Primer>,
    pub details: String,
    pub linearization: Linearization,
    /// Junctions in order: backbone → insert 1 → … → insert n → backbone.
    pub junctions: Vec<Junction>,
    /// Length of the backbone in the product (equals the vector length).
    pub backbone_len: usize,
    /// Bases kept from each insert after trimming both homology arms.
    pub trimmed_inserts: Vec<usize>,
}

/// Result of evaluating a homology assembly.
#[derive(Clone, Debug)]
pub struct HomologyEval {
    pub ok: bool,
    pub options: HomologyOptions,
    /// `[vector, insert 1, …]` display names.
    pub fragment_names: Vec<String>,
    /// Junctions of the selected solution (empty when nothing assembles).
    pub junctions: Vec<Junction>,
    /// Problems that prevent assembly (empty when `ok`).
    pub messages: Vec<String>,
    pub product: Option<HomologyProduct>,
}

fn rotate(seq: &[u8], pos: usize) -> Vec<u8> {
    let n = seq.len();
    if n == 0 {
        return Vec::new();
    }
    let p = pos % n;
    let mut v = Vec::with_capacity(n);
    v.extend_from_slice(&seq[p..]);
    v.extend_from_slice(&seq[..p]);
    v
}

/// Longest exact suffix(`left`)/prefix(`right`) match with length in `min_ov..=max_ov`.
pub fn longest_overlap(left: &[u8], right: &[u8], min_ov: usize, max_ov: usize) -> Option<usize> {
    let cap = max_ov.min(left.len()).min(right.len());
    if cap < min_ov || min_ov == 0 {
        return None;
    }
    for l in (min_ov..=cap).rev() {
        if left[left.len() - l..] == right[..l] {
            return Some(l);
        }
    }
    None
}

/// Find candidate linearization points of a circular vector. Every occurrence of the first
/// `min_ov` bases of `first_insert` in the vector gives a seed `q`; the homology arm of length
/// `a1` (from `min_ov` up to the longest extension allowed) opens the backbone at `q + a1`.
/// Returns `(pos, a1)` pairs sorted by arm length (longest first), then by position.
fn candidate_cuts(vector: &[u8], first_insert: &[u8], min_ov: usize, max_ov: usize) -> Vec<(usize, usize)> {
    let nv = vector.len();
    let cap = max_ov.min(first_insert.len());
    if nv == 0 || first_insert.len() < min_ov || cap < min_ov {
        return Vec::new();
    }
    let doubled = [vector, vector].concat();
    let mut found: Vec<(usize, usize)> = Vec::new();
    for q in 0..nv {
        if doubled[q..q + min_ov] != first_insert[..min_ov] {
            continue;
        }
        // extend the match from the seed as far as the range allows
        let mut l = min_ov;
        while l < cap && doubled[q + l] == first_insert[l] {
            l += 1;
        }
        for a1 in min_ov..=l {
            found.push(((q + a1) % nv, a1));
        }
    }
    found.sort();
    found.dedup();
    found.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    found
}

struct Chain {
    junctions: Vec<Junction>,
    trimmed: Vec<usize>,
    total_homology: usize,
}

/// Try to join `inserts` onto the linear backbone `backbone` (already linearized).
/// On failure returns the user-facing reason for the first broken junction.
fn try_chain(backbone: &[u8], inserts: &[&DnaDoc], names: &[String], opts: HomologyOptions, first_override: Option<usize>) -> Result<Chain, String> {
    let (min_ov, max_ov) = (opts.min_overlap, opts.max_overlap);
    let n = inserts.len();
    let mut junctions: Vec<Junction> = Vec::with_capacity(n + 1);
    let mut total = 0usize;
    // backbone 3' end -> insert 1 5' end (a circular vector may fix the arm length when it was
    // used to choose the linearization point)
    let a1 = match first_override {
        Some(a) if a <= backbone.len() && a <= inserts[0].seq.len() && backbone[backbone.len() - a..] == inserts[0].seq[..a] => a,
        _ => longest_overlap(backbone, &inserts[0].seq, min_ov, max_ov).ok_or_else(|| {
            format!(
                "The 5' end of {} does not match the 3' end of the {} backbone ({}–{} bp of homology required).",
                names[1], names[0], min_ov, max_ov
            )
        })?,
    };
    junctions.push(Junction {
        left: names[0].clone(),
        right: names[1].clone(),
        overlap: a1,
        sequence: String::from_utf8_lossy(&inserts[0].seq[..a1]).to_string(),
    });
    total += a1;
    // prefix/suffix trims of each insert
    let mut prefix = vec![0usize; n];
    let mut suffix = vec![0usize; n];
    for k in 0..n {
        if k == 0 {
            prefix[0] = a1;
        } else {
            let ov = longest_overlap(&inserts[k - 1].seq, &inserts[k].seq, min_ov, max_ov).ok_or_else(|| {
                format!(
                    "The 3' end of {} does not match the 5' end of {} ({}–{} bp of homology required).",
                    names[k], names[k + 1], min_ov, max_ov
                )
            })?;
            // the earlier insert keeps the shared bases; the later insert's copy is trimmed
            prefix[k] = ov;
            junctions.push(Junction {
                left: names[k].clone(),
                right: names[k + 1].clone(),
                overlap: ov,
                sequence: String::from_utf8_lossy(&inserts[k].seq[..ov]).to_string(),
            });
            total += ov;
        }
    }
    // insert n 3' end -> backbone 5' end
    let tail = longest_overlap(&inserts[n - 1].seq, backbone, min_ov, max_ov).ok_or_else(|| {
        format!(
            "The 3' end of {} does not match the 5' end of the {} backbone ({}–{} bp of homology required).",
            names[n], names[0], min_ov, max_ov
        )
    })?;
    suffix[n - 1] = tail;
    junctions.push(Junction {
        left: names[n].clone(),
        right: names[0].clone(),
        overlap: tail,
        sequence: String::from_utf8_lossy(&inserts[n - 1].seq[inserts[n - 1].seq.len() - tail..]).to_string(),
    });
    total += tail;
    let mut trimmed = vec![0usize; n];
    for k in 0..n {
        let len = inserts[k].seq.len();
        if prefix[k] + suffix[k] >= len {
            return Err(format!(
                "{} is {} bp long, which is not longer than its two homology arms ({} + {} bp); nothing of the insert would remain.",
                names[k + 1], len, prefix[k], suffix[k]
            ));
        }
        trimmed[k] = len - prefix[k] - suffix[k];
    }
    Ok(Chain { junctions, trimmed, total_homology: total })
}

/// Number of insert features that fall completely inside the trimmed insert cores under `chain`.
/// Used to break ties between equivalent cut positions: keep the annotations intact.
fn insert_feature_score(inserts: &[&DnaDoc], chain: &Chain) -> usize {
    let mut score = 0usize;
    for (k, ins) in inserts.iter().enumerate() {
        let start = chain.junctions[k].overlap;
        let end = start + chain.trimmed[k];
        for f in &ins.features {
            if !f.segments.is_empty() && f.segments.iter().all(|seg| seg.start >= start && seg.end <= end) {
                score += 1;
            }
        }
    }
    score
}

fn build_product(vector: &DnaDoc, inserts: &[&DnaDoc], names: &[String], lin: Linearization, chain: &Chain, opts: HomologyOptions) -> HomologyProduct {
    let backbone = rotate(&vector.seq, lin.start());
    let nv = backbone.len();
    let mut seq: Vec<u8> = Vec::with_capacity(nv + chain.trimmed.iter().sum::<usize>());
    seq.extend_from_slice(&backbone);
    let mut offsets: Vec<usize> = Vec::with_capacity(inserts.len());
    // Each junction's homology is kept once: the earlier piece (backbone or insert k-1) retains
    // the shared bases and the later insert's copy is trimmed from its 5' end. The last insert's
    // 3' arm duplicates the start of the opened backbone, so it is trimmed from the 3' end.
    //   junction[0]:     backbone -> insert 0     (prefix trim of insert 0)
    //   junction[k]:     insert k-1 -> insert k   (prefix trim of insert k)
    //   junction[n]:     insert n-1 -> backbone   (suffix trim of insert n-1, already in `trimmed`)
    let n = inserts.len();
    for (k, ins) in inserts.iter().enumerate() {
        let start = chain.junctions[k].overlap;
        offsets.push(seq.len());
        seq.extend_from_slice(&ins.seq[start..start + chain.trimmed[k]]);
    }

    // carry annotations over
    let mut next_fid = 1u32;
    let mut next_pid = 1u32;
    let mut out_feats: Vec<Feature> = Vec::new();
    let mut out_primers: Vec<Primer> = Vec::new();
    cloning::map_region_annotations(
        vector,
        lin.start(),
        nv,
        lin.is_circular(),
        0,
        false,
        &mut next_fid,
        &mut next_pid,
        &mut out_feats,
        &mut out_primers,
    );
    for (k, ins) in inserts.iter().enumerate() {
        cloning::map_region_annotations(
            ins,
            chain.junctions[k].overlap,
            chain.trimmed[k],
            false,
            offsets[k],
            false,
            &mut next_fid,
            &mut next_pid,
            &mut out_feats,
            &mut out_primers,
        );
    }

    let mut details = String::new();
    details.push_str(&format!(
        "Gibson assembly (homology cloning): {} backbone ({} bp",
        names[0], nv
    ));
    match lin {
        Linearization::Linear => details.push_str(", linear)"),
        Linearization::Circular { pos } => details.push_str(&format!(", opened between nt {} and {})", pos, pos + 1)),
    }
    details.push_str(&format!(" assembled with {} via {} homology arm(s) ({}–{} bp allowed) into a {} bp circular product.", names[1..].join(" + "), chain.junctions.len(), opts.min_overlap, opts.max_overlap, seq.len()));
    for j in &chain.junctions {
        details.push_str(&format!("\n  junction: {} → {} · {} bp homology ({})", j.left, j.right, j.overlap, j.sequence));
    }

    HomologyProduct {
        seq,
        features: out_feats,
        primers: out_primers,
        details,
        linearization: lin,
        junctions: chain.junctions.clone(),
        backbone_len: nv,
        trimmed_inserts: chain.trimmed.clone(),
    }
}

/// Evaluate a Gibson / In-Fusion style assembly: `vector` is the backbone (circular or already
/// linear) and `inserts` are joined in the given order between the two backbone ends.
pub fn evaluate_homology(vector: &DnaDoc, inserts: &[&DnaDoc], opts: HomologyOptions) -> HomologyEval {
    let mut names: Vec<String> = vec![vector.display_name()];
    for (k, d) in inserts.iter().enumerate() {
        let name = d.display_name();
        // keep names distinguishable in messages
        names.push(if name == names[0] { format!("{} (insert {})", name, k + 1) } else { name });
    }
    let mut ev = HomologyEval { ok: false, options: opts, fragment_names: names.clone(), junctions: Vec::new(), messages: Vec::new(), product: None };
    if let Err(e) = opts.validate() {
        ev.messages.push(e);
        return ev;
    }
    if vector.seq.is_empty() {
        ev.messages.push("The vector has no sequence.".to_string());
        return ev;
    }
    if inserts.is_empty() {
        ev.messages.push("Add at least one insert fragment to assemble with the vector.".to_string());
        return ev;
    }
    if let Some((k, _)) = inserts.iter().enumerate().find(|(_, d)| d.seq.is_empty()) {
        ev.messages.push(format!("{} has no sequence.", names[k + 1]));
        return ev;
    }

    if vector.is_circular() {
        let cands = candidate_cuts(&vector.seq, &inserts[0].seq, opts.min_overlap, opts.max_overlap);
        if cands.is_empty() {
            ev.messages.push(format!(
                "No matching linearization site was found in the circular {}: the first {}–{} bases of {} do not occur at the end of the backbone before any cut position.",
                names[0], opts.min_overlap, opts.max_overlap, names[1]
            ));
            return ev;
        }
        // (product, total homology, first arm, cut position)
        // ranked by: total homology, insert features that stay intact, then the longer 5' arm
        // and the earlier cut (ties occur when an arm can slide along the vector because the
        // insert starts or ends with the same bases as the backbone; they describe the same circle)
        let mut best: Option<(HomologyProduct, (usize, usize, usize, std::cmp::Reverse<usize>))> = None;
        let mut errors: Vec<String> = Vec::new();
        for (pos, a1) in &cands {
            let backbone = rotate(&vector.seq, *pos);
            match try_chain(&backbone, inserts, &names, opts, Some(*a1)) {
                Ok(chain) => {
                    let key = (chain.total_homology, insert_feature_score(inserts, &chain), *a1, std::cmp::Reverse(*pos));
                    let better = match &best {
                        None => true,
                        Some((_, k)) => key > *k,
                    };
                    if better {
                        let lin = Linearization::Circular { pos: *pos };
                        let prod = build_product(vector, inserts, &names, lin, &chain, opts);
                        best = Some((prod, key));
                    }
                }
                Err(e) => errors.push(e),
            }
        }
        if let Some((prod, _)) = best {
            ev.junctions = prod.junctions.clone();
            ev.product = Some(prod);
            ev.ok = true;
        } else if !errors.is_empty() {
            // the most useful message is the one explaining that an insert is too short,
            // otherwise the first failure (from the longest candidate arm)
            let pick = errors.iter().find(|e| e.contains("nothing of the insert would remain")).cloned().unwrap_or_else(|| errors[0].clone());
            ev.messages.push(pick);
        }
    } else {
        let backbone = vector.seq.clone();
        match try_chain(&backbone, inserts, &names, opts, None) {
            Ok(chain) => {
                let prod = build_product(vector, inserts, &names, Linearization::Linear, &chain, opts);
                ev.junctions = prod.junctions.clone();
                ev.product = Some(prod);
                ev.ok = true;
            }
            Err(e) => ev.messages.push(e),
        }
    }
    if !ev.ok && ev.messages.is_empty() {
        ev.messages.push("The fragments could not be assembled with the current homology range.".to_string());
    }
    ev
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Feature, Topology};
    use crate::sequtil;

    /// Deterministic pseudo-random DNA.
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

    fn doc(name: &str, seq: Vec<u8>, circular: bool) -> DnaDoc {
        let mut d = DnaDoc::new(1, name, seq);
        d.topology = if circular { Topology::Circular } else { Topology::Linear };
        d
    }

    #[test]
    fn overlap_finder_finds_longest_match_in_range() {
        let a = b"TTTTACGTACGTACGT";
        let b = b"ACGTACGTACGTGGGG";
        // the full 12-base match is the longest valid overlap
        assert_eq!(longest_overlap(a, b, 8, 20), Some(12));
        // with max 10 the 12-base match is out of range; the longest remaining match is 8 bases
        assert_eq!(longest_overlap(a, b, 8, 10), Some(8));
        assert_eq!(longest_overlap(a, b, 9, 10), None);
        assert_eq!(longest_overlap(b"GGGGGGGGACGT", b"ACGTAAAA", 4, 12), Some(4));
        assert_eq!(longest_overlap(b"GGGGGGGGACGT", b"ACGTAAAA", 5, 12), None);
        assert_eq!(longest_overlap(b"", b"ACGT", 1, 10), None);
        assert_eq!(longest_overlap(b"ACGT", b"ACGT", 0, 10), None);
    }

    #[test]
    fn assembles_a_circular_vector_with_one_insert() {
        let backbone = dna(600, 21);
        let insert_core = dna(180, 22);
        // PCR-style insert: 20 bp matching the backbone before the cut, the gene, 20 bp matching after
        let cut = 300usize;
        let mut insert_seq = Vec::new();
        insert_seq.extend_from_slice(&backbone[cut - 20..cut]);
        insert_seq.extend_from_slice(&insert_core);
        insert_seq.extend_from_slice(&backbone[cut..cut + 20]);
        let vector = doc("pVec", backbone.clone(), true);
        let insert = doc("gene insert", insert_seq, false);
        let ev = evaluate_homology(&vector, &[&insert], HomologyOptions::default());
        assert!(ev.ok, "messages: {:?}", ev.messages);
        let p = ev.product.as_ref().unwrap();
        assert_eq!(p.linearization, Linearization::Circular { pos: cut });
        assert_eq!(p.backbone_len, 600);
        assert_eq!(p.trimmed_inserts, vec![180]);
        assert_eq!(p.seq.len(), 600 + 180);
        // the product starts at the cut: backbone[cut..] + backbone[..cut], with the insert core
        // joined at the cut (between backbone[cut-1] and backbone[cut]) on the circle
        let mut expected = Vec::new();
        expected.extend_from_slice(&backbone[cut..]);
        expected.extend_from_slice(&backbone[..cut]);
        expected.extend_from_slice(&insert_core);
        assert_eq!(p.seq, expected);
        assert_eq!(p.junctions.len(), 2);
        assert_eq!(p.junctions[0].left, "pVec");
        assert_eq!(p.junctions[0].right, "gene insert");
        assert_eq!(p.junctions[0].overlap, 20);
        assert_eq!(p.junctions[1].left, "gene insert");
        assert_eq!(p.junctions[1].right, "pVec");
        assert_eq!(p.junctions[1].overlap, 20);
        assert_eq!(p.junctions[0].sequence.len(), 20);
        assert!(p.details.contains("Gibson assembly"));
        assert!(p.details.contains("780 bp circular product"));
        assert!(p.details.contains("nt 300 and 301"));
    }

    #[test]
    fn joins_two_inserts_in_order_and_keeps_the_longest_arms() {
        let backbone = dna(500, 31);
        let gene_a = dna(120, 32);
        let gene_b = dna(90, 33);
        let cut = 100usize;
        // insert A: backbone[cut-24..cut] + geneA + 18 bp shared with insert B
        let link_ab = dna(30, 34);
        let mut a = Vec::new();
        a.extend_from_slice(&backbone[cut - 24..cut]);
        a.extend_from_slice(&gene_a);
        a.extend_from_slice(&link_ab[..18]);
        // insert B: link + geneB + backbone[cut..cut+16]
        let mut b = Vec::new();
        b.extend_from_slice(&link_ab[..18]);
        b.extend_from_slice(&gene_b);
        b.extend_from_slice(&backbone[cut..cut + 16]);
        let vector = doc("pVec", backbone.clone(), true);
        let ia = doc("frag A", a, false);
        let ib = doc("frag B", b, false);
        let ev = evaluate_homology(&vector, &[&ia, &ib], HomologyOptions { min_overlap: 15, max_overlap: 30 });
        assert!(ev.ok, "messages: {:?}", ev.messages);
        let p = ev.product.as_ref().unwrap();
        // 18 bp of link_ab stay on frag A; frag B contributes only gene_b
        assert_eq!(p.seq.len(), 500 + 138 + 90);
        assert_eq!(p.trimmed_inserts, vec![138, 90]);
        assert_eq!(p.linearization, Linearization::Circular { pos: cut });
        assert_eq!(p.junctions.len(), 3);
        assert_eq!(p.junctions[0].overlap, 24);
        assert_eq!(p.junctions[1].left, "frag A");
        assert_eq!(p.junctions[1].right, "frag B");
        assert_eq!(p.junctions[1].overlap, 18);
        assert_eq!(p.junctions[2].overlap, 16);
        let mut expected = Vec::new();
        expected.extend_from_slice(&backbone[cut..]);
        expected.extend_from_slice(&backbone[..cut]);
        expected.extend_from_slice(&gene_a);
        expected.extend_from_slice(&link_ab[..18]);
        expected.extend_from_slice(&gene_b);
        assert_eq!(p.seq, expected);
        // swapping the insert order breaks the assembly
        let bad = evaluate_homology(&vector, &[&ib, &ia], HomologyOptions { min_overlap: 15, max_overlap: 30 });
        assert!(!bad.ok && bad.product.is_none());
        assert!(!bad.messages.is_empty());
    }

    #[test]
    fn works_with_an_already_linear_vector() {
        let backbone = dna(400, 41);
        let gene = dna(150, 42);
        let mut ins = Vec::new();
        ins.extend_from_slice(&backbone[backbone.len() - 22..]);
        ins.extend_from_slice(&gene);
        ins.extend_from_slice(&backbone[..25]);
        let vector = doc("linear backbone", backbone.clone(), false);
        let insert = doc("insert", ins, false);
        let ev = evaluate_homology(&vector, &[&insert], HomologyOptions::default());
        assert!(ev.ok, "messages: {:?}", ev.messages);
        let p = ev.product.as_ref().unwrap();
        assert_eq!(p.linearization, Linearization::Linear);
        assert_eq!(p.seq.len(), 400 + 150);
        assert_eq!(&p.seq[..400], &backbone[..]);
        assert_eq!(&p.seq[400..], &gene[..]);
        assert_eq!(p.junctions[0].overlap, 22);
        assert_eq!(p.junctions[1].overlap, 25);
        assert!(p.details.contains("linear"));
    }

    #[test]
    fn reports_useful_errors() {
        let backbone = dna(400, 51);
        let vector = doc("pVec", backbone.clone(), true);
        // no inserts
        let ev = evaluate_homology(&vector, &[], HomologyOptions::default());
        assert!(!ev.ok && ev.messages[0].contains("at least one insert"));
        // insert without any homology to the vector
        let stray = doc("stray", dna(100, 52), false);
        let ev = evaluate_homology(&vector, &[&stray], HomologyOptions::default());
        assert!(!ev.ok);
        assert!(ev.messages[0].contains("No matching linearization site"), "{:?}", ev.messages);
        assert!(ev.messages[0].contains("stray"));
        // insert whose 5' end matches but whose 3' end is wrong
        let mut bad = Vec::new();
        bad.extend_from_slice(&backbone[180..200]);
        bad.extend_from_slice(&dna(80, 53));
        bad.extend_from_slice(&dna(20, 54));
        let bad = doc("half", bad, false);
        let ev = evaluate_homology(&vector, &[&bad], HomologyOptions::default());
        assert!(!ev.ok);
        assert!(ev.messages[0].contains("3' end of half"), "{:?}", ev.messages);
        // insert consumed by its two arms (20 bp arm + 20 bp arm, nothing left in between)
        let tiny = doc("tiny", backbone[180..220].to_vec(), false);
        let ev = evaluate_homology(&vector, &[&tiny], HomologyOptions::default());
        assert!(!ev.ok);
        assert!(ev.messages[0].contains("tiny") && ev.messages[0].contains("homology arms"), "{:?}", ev.messages);
        // invalid option ranges
        let good = doc("hidden", dna(50, 55), false);
        for (opts, needle) in [
            (HomologyOptions { min_overlap: 4, max_overlap: 30 }, "at least 8"),
            (HomologyOptions { min_overlap: 20, max_overlap: 10 }, "greater than or equal"),
            (HomologyOptions { min_overlap: 15, max_overlap: 500 }, "at most 120"),
        ] {
            let ev = evaluate_homology(&vector, &[&good], opts);
            assert!(!ev.ok);
            assert!(ev.messages[0].contains(needle), "{:?} for {:?}", ev.messages, opts);
        }
        // a linear vector with no matching ends
        let lin = doc("lin", backbone.clone(), false);
        let ev = evaluate_homology(&lin, &[&stray], HomologyOptions::default());
        assert!(!ev.ok && ev.messages[0].contains("5' end of stray"));
    }

    #[test]
    fn an_insert_can_span_the_vector_origin() {
        let backbone = dna(300, 61);
        let gene = dna(70, 62);
        // cut near the origin (pos 10): the 5' arm wraps around the end of the vector
        let cut = 10usize;
        let mut ins = Vec::new();
        // backbone[cut-20..cut] wraps: [280..300] + [0..10]
        ins.extend_from_slice(&backbone[280..300]);
        ins.extend_from_slice(&backbone[0..10]);
        ins.extend_from_slice(&gene);
        ins.extend_from_slice(&backbone[10..30]);
        let vector = doc("circle", backbone.clone(), true);
        let insert = doc("origin gene", ins, false);
        let ev = evaluate_homology(&vector, &[&insert], HomologyOptions::default());
        assert!(ev.ok, "messages: {:?}", ev.messages);
        let p = ev.product.as_ref().unwrap();
        assert_eq!(p.linearization, Linearization::Circular { pos: 10 });
        assert_eq!(p.seq.len(), 370);
        assert_eq!(&p.seq[..290], &backbone[10..300]);
        assert_eq!(&p.seq[290..300], &backbone[..10]);
        assert_eq!(&p.seq[300..370], &gene[..]);
    }

    #[test]
    fn carries_features_and_primers_across_the_assembly() {
        let backbone = dna(400, 71);
        let gene = dna(120, 72);
        let cut = 150usize;
        let mut ins = Vec::new();
        ins.extend_from_slice(&backbone[cut - 18..cut]);
        ins.extend_from_slice(&gene);
        ins.extend_from_slice(&backbone[cut..cut + 18]);
        let mut vector = doc("pVec", backbone.clone(), true);
        vector.add_feature(Feature::new(0, "backbone feat A", "misc_feature", 10, 60, 1, "#60a5fa"));
        vector.add_feature(Feature::new(0, "backbone feat B", "CDS", 330, 390, 2, "#f87171"));
        vector.add_feature(Feature::new(0, "cut feature", "misc_feature", cut - 5, cut + 5, 1, "#34d399")); // interrupted? no, it spans the cut
        let mut insert = doc("gene", ins.clone(), false);
        insert.add_feature(Feature::new(0, "gene CDS", "CDS", 18, 18 + 120, 1, "#4ade80"));
        insert.add_feature(Feature::new(0, "arm feature", "misc_feature", 0, 18, 1, "#fbbf24")); // inside the trimmed 5' arm
        let ev = evaluate_homology(&vector, &[&insert], HomologyOptions::default());
        assert!(ev.ok, "messages: {:?}", ev.messages);
        let p = ev.product.as_ref().unwrap();
        let find = |n: &str| p.features.iter().find(|f| f.name == n);
        let fa = find("backbone feat A").expect("backbone feat A mapped");
        let (s, e) = fa.span();
        // backbone[cut..] is placed first, so position 10 of the vector lands at 400-150+10 = 260
        assert_eq!((s, e), (260, 310));
        let fb = find("backbone feat B").expect("backbone feat B mapped");
        let (s, e) = fb.span();
        assert_eq!((s, e), (180, 240));
        assert_eq!(fb.directionality, 2);
        // the feature that spans the cut wraps around: mapped with both ends? it is split into the
        // circular backbone region, so at least it is placed; the key point is that inserts are offset
        let cds = find("gene CDS").expect("insert feature mapped");
        let (s, e) = cds.span();
        assert_eq!((s, e), (400, 520));
        // a feature that lies entirely inside a trimmed homology arm is not carried over
        assert!(find("arm feature").is_none());
        // ids are unique starting from 1
        let mut ids: Vec<u32> = p.features.iter().map(|f| f.id).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), p.features.len());
        assert_eq!(ids[0], 1);
    }

    #[test]
    fn rc_helper_sanity_for_arm_sequences() {
        // homology arms are matched on the top strand of every fragment; the helper below just
        // documents that a reverse-complemented fragment does not match (as expected)
        let backbone = dna(300, 81);
        let mut ins = Vec::new();
        ins.extend_from_slice(&backbone[130..150]);
        ins.extend_from_slice(&dna(60, 82));
        ins.extend_from_slice(&backbone[150..170]);
        let rc = sequtil::revcomp(&ins);
        let vector = doc("pVec", backbone.clone(), true);
        let ev = evaluate_homology(&vector, &[&doc("rc insert", rc, false)], HomologyOptions::default());
        assert!(!ev.ok);
        let ev = evaluate_homology(&vector, &[&doc("insert", ins, false)], HomologyOptions::default());
        assert!(ev.ok);
    }
}
