//! Contig assembly: a greedy overlap–layout–consensus assembler for Sanger reads.
//!
//! Each read is compared against the ends of every contig grown so far, in both
//! orientations. The longest high-identity suffix/prefix overlap wins; the read is
//! appended or prepended (reverse-complemented when that orientation fits), and the
//! overlap is merged into the consensus (the existing contig's base wins a conflict,
//! conflicts are counted). Reads that cannot be placed form their own contigs.

use crate::sequtil;

/// A sequencing read: a name and called bases.
#[derive(Clone, Debug, PartialEq)]
pub struct Read {
    pub name: String,
    pub seq: Vec<u8>,
}

/// Tuning knobs for [`assemble`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AssembleOptions {
    /// Smallest suffix/prefix overlap that may join two sequences.
    pub min_overlap: usize,
    /// Minimum identity (0..1) required inside the overlap, e.g. 0.90 for 90 %.
    pub min_identity: f32,
}

impl Default for AssembleOptions {
    fn default() -> Self {
        AssembleOptions { min_overlap: 20, min_identity: 0.90 }
    }
}

/// One read placed inside a contig.
#[derive(Clone, Debug, PartialEq)]
pub struct Member {
    pub name: String,
    /// True when the read had to be reverse-complemented to fit.
    pub reversed: bool,
    /// 0-based start of the (oriented) read in the contig consensus.
    pub offset: usize,
    /// Length of the oriented read.
    pub len: usize,
}

impl Member {
    /// 1-based inclusive end of the read in the contig consensus.
    pub fn end(&self) -> usize {
        self.offset + self.len
    }
}

/// One overlap that joined a read to a contig.
#[derive(Clone, Debug, PartialEq)]
pub struct Join {
    /// Name of the read placed on the 5' (left) side of the overlap.
    pub left: String,
    /// Name of the read placed on the 3' (right) side of the overlap.
    pub right: String,
    pub left_reversed: bool,
    pub right_reversed: bool,
    pub overlap: usize,
    pub mismatches: usize,
    /// True when the right-hand read was placed before the contig (prepend).
    pub prepended: bool,
}

impl Join {
    /// Identity across the overlap as a percentage (0..100).
    pub fn identity_percent(&self) -> f32 {
        if self.overlap == 0 {
            0.0
        } else {
            (1.0 - self.mismatches as f32 / self.overlap as f32) * 100.0
        }
    }
    /// `COI rev read (reverse)` style label.
    pub fn label(name: &str, reversed: bool) -> String {
        if reversed {
            format!("{} (reverse complement)", name)
        } else {
            name.to_string()
        }
    }
}

/// An assembled contig: consensus sequence plus the reads that built it.
#[derive(Clone, Debug, PartialEq)]
pub struct Contig {
    pub seq: Vec<u8>,
    pub members: Vec<Member>,
    pub joins: Vec<Join>,
    /// Total conflicting bases seen while merging overlaps.
    pub mismatches: usize,
}

impl Contig {
    pub fn len(&self) -> usize {
        self.seq.len()
    }
    pub fn is_empty(&self) -> bool {
        self.seq.is_empty()
    }
    pub fn read_count(&self) -> usize {
        self.members.len()
    }
    /// Short display label: the first two member names, or the first name and a count.
    pub fn label(&self) -> String {
        match self.members.as_slice() {
            [] => "Contig".to_string(),
            [one] => one.name.clone(),
            [first, ..] => format!("{} + {} more", first.name, self.members.len() - 1),
        }
    }
}

/// Result of an assembly run.
#[derive(Clone, Debug, PartialEq)]
pub struct Assembly {
    pub contigs: Vec<Contig>,
    pub options: AssembleOptions,
    pub reads_used: usize,
}

impl Assembly {
    /// True when every read was placed in a single contig.
    pub fn is_complete(&self) -> bool {
        self.contigs.len() == 1 && self.contigs[0].read_count() == self.reads_used && self.reads_used > 0
    }
}

struct ContigBuild {
    seq: Vec<u8>,
    members: Vec<Member>,
    joins: Vec<Join>,
    mismatches: usize,
}

#[derive(Clone, Copy, PartialEq)]
enum Side {
    Append,
    Prepend,
}

#[derive(Clone)]
struct Candidate {
    contig: usize,
    read: usize,
    reversed: bool,
    side: Side,
    overlap: usize,
    mismatches: usize,
}

impl Candidate {
    fn score(&self) -> i64 {
        self.overlap as i64 - 3 * self.mismatches as i64
    }
}

fn bases_match(a: u8, b: u8) -> bool {
    a == b || a == b'N' || b == b'N'
}

fn normalize(seq: &[u8]) -> Vec<u8> {
    seq.iter().map(|b| b.to_ascii_uppercase()).collect()
}

/// Find the best suffix(`a`)/prefix(`b`) overlap: the highest-scoring length
/// `L >= min_overlap` with `mismatches <= L * (1 - min_identity)`.
/// Returns `(overlap_len, mismatches)`.
pub fn best_overlap(a: &[u8], b: &[u8], opts: &AssembleOptions) -> Option<(usize, usize)> {
    let max_l = a.len().min(b.len());
    if max_l < opts.min_overlap || opts.min_overlap == 0 {
        return None;
    }
    let mut best: Option<(usize, usize, i64)> = None;
    for l in opts.min_overlap..=max_l {
        let tail = &a[a.len() - l..];
        let head = &b[..l];
        let mut mm = 0usize;
        for i in 0..l {
            if !bases_match(tail[i], head[i]) {
                mm += 1;
            }
        }
        let allowed = ((l as f32) * (1.0 - opts.min_identity.clamp(0.0, 1.0)) + 1e-6).floor() as usize;
        if mm > allowed {
            continue;
        }
        let score = l as i64 - 3 * mm as i64;
        let better = match best {
            None => true,
            Some((bl, bmm, bs)) => score > bs || (score == bs && (l > bl || (l == bl && mm < bmm))),
        };
        if better {
            best = Some((l, mm, score));
        }
    }
    best.map(|(l, mm, _)| (l, mm))
}

/// Merge a read placed on the left (`left`, already oriented) with a contig whose prefix
/// overlaps the read's suffix... this helper appends `right_tail` after `left`.
fn merge_overlap(left: &[u8], right: &[u8], overlap: usize) -> (Vec<u8>, usize) {
    let mut out = Vec::with_capacity(left.len() + right.len() - overlap);
    out.extend_from_slice(left);
    let start = left.len() - overlap;
    let mut mism = 0usize;
    for i in 0..overlap {
        let a = left[start + i];
        let b = right[i];
        if a == b {
            continue;
        }
        if a == b'N' && b != b'N' {
            out[start + i] = b;
        } else if b != b'N' {
            mism += 1;
        }
    }
    out.extend_from_slice(&right[overlap..]);
    (out, mism)
}

/// Assemble reads into contigs with a greedy overlap–layout–consensus strategy.
pub fn assemble(reads: &[Read], opts: AssembleOptions) -> Assembly {
    let norm: Vec<Vec<u8>> = reads.iter().map(|r| normalize(&r.seq)).collect();
    let rc: Vec<Vec<u8>> = norm.iter().map(|s| sequtil::revcomp(s)).collect();
    let mut used = vec![false; reads.len()];
    let mut contigs: Vec<ContigBuild> = Vec::new();
    let mut reads_used = 0usize;

    let mut evaluate = |contigs: &[ContigBuild], used: &[bool]| -> Option<Candidate> {
        let mut best: Option<Candidate> = None;
        for (ci, c) in contigs.iter().enumerate() {
            for (ri, r) in reads.iter().enumerate() {
                if used[ri] || norm[ri].is_empty() {
                    continue;
                }
                for reversed in [false, true] {
                    let seq = if reversed { &rc[ri] } else { &norm[ri] };
                    // append: contig suffix vs read prefix
                    if let Some((ov, mm)) = best_overlap(&c.seq, seq, &opts) {
                        let cand = Candidate { contig: ci, read: ri, reversed, side: Side::Append, overlap: ov, mismatches: mm };
                        if is_better(&cand, &best) {
                            best = Some(cand);
                        }
                    }
                    // prepend: read suffix vs contig prefix
                    if let Some((ov, mm)) = best_overlap(seq, &c.seq, &opts) {
                        let cand = Candidate { contig: ci, read: ri, reversed, side: Side::Prepend, overlap: ov, mismatches: mm };
                        if is_better(&cand, &best) {
                            best = Some(cand);
                        }
                    }
                }
                let _ = r;
            }
        }
        best
    };

    loop {
        // grow existing contigs while any read can join one of them
        while let Some(cand) = evaluate(&contigs, &used) {
            used[cand.read] = true;
            reads_used += 1;
            let name = reads[cand.read].name.clone();
            let placed: Vec<u8> = if cand.reversed { rc[cand.read].clone() } else { norm[cand.read].clone() };
            let c = &mut contigs[cand.contig];
            match cand.side {
                Side::Append => {
                    let left = c.members.last().map(|m| (m.name.clone(), m.reversed)).unwrap_or_else(|| (name.clone(), cand.reversed));
                    let offset = c.seq.len() - cand.overlap;
                    let (seq, mm) = merge_overlap(&c.seq, &placed, cand.overlap);
                    c.seq = seq;
                    c.mismatches += mm;
                    c.members.push(Member { name: name.clone(), reversed: cand.reversed, offset, len: placed.len() });
                    c.joins.push(Join { left: left.0, right: name, left_reversed: left.1, right_reversed: cand.reversed, overlap: cand.overlap, mismatches: mm, prepended: false });
                }
                Side::Prepend => {
                    let right = c.members.first().map(|m| (m.name.clone(), m.reversed)).unwrap_or_else(|| (name.clone(), cand.reversed));
                    let shift = placed.len() - cand.overlap;
                    let (seq, mm) = merge_overlap(&placed, &c.seq, cand.overlap);
                    c.seq = seq;
                    c.mismatches += mm;
                    for m in c.members.iter_mut() {
                        m.offset += shift;
                    }
                    c.members.insert(0, Member { name: name.clone(), reversed: cand.reversed, offset: 0, len: placed.len() });
                    c.joins.push(Join { left: name, right: right.0, left_reversed: cand.reversed, right_reversed: right.1, overlap: cand.overlap, mismatches: mm, prepended: true });
                }
            }
        }
        // start a new contig from the first unused, non-empty read
        let Some(next) = (0..reads.len()).find(|&i| !used[i] && !norm[i].is_empty()) else { break };
        used[next] = true;
        reads_used += 1;
        contigs.push(ContigBuild {
            seq: norm[next].clone(),
            members: vec![Member { name: reads[next].name.clone(), reversed: false, offset: 0, len: norm[next].len() }],
            joins: Vec::new(),
            mismatches: 0,
        });
    }
    let contigs = contigs
        .into_iter()
        .map(|mut c| {
            c.members.sort_by_key(|m| m.offset);
            Contig { seq: c.seq, members: c.members, joins: c.joins, mismatches: c.mismatches }
        })
        .collect();
    Assembly { contigs, options: opts, reads_used }
}

fn is_better(cand: &Candidate, best: &Option<Candidate>) -> bool {
    match best {
        None => true,
        Some(b) => {
            let (cs, bs) = (cand.score(), b.score());
            if cs != bs {
                return cs > bs;
            }
            // tie-breaks: longer overlap, fewer mismatches, append before prepend, forward before reverse
            if cand.overlap != b.overlap {
                return cand.overlap > b.overlap;
            }
            if cand.mismatches != b.mismatches {
                return cand.mismatches < b.mismatches;
            }
            let rank = |c: &Candidate| (matches!(c.side, Side::Append) as u8, !c.reversed as u8, std::cmp::Reverse(c.read));
            rank(cand) > rank(b)
        }
    }
}

/// Keep the bases `head..len-tail` of a read: ignores the first `head` and the last `tail`
/// bases (low-confidence trace heads and tails, vector or primer regions, …). Out-of-range
/// values are clamped; a trim that would leave nothing returns an empty slice.
pub fn trim_read(seq: &[u8], head: usize, tail: usize) -> Vec<u8> {
    let n = seq.len();
    let start = head.min(n);
    let end = n.saturating_sub(tail).max(start);
    seq[start..end].to_vec()
}

/// Suggested end trim for a trace read: how many bases to ignore at the head and at the tail
/// so that every kept base has quality `>= threshold`. When no base reaches the threshold the
/// whole read is trimmed `(len, 0)`.
pub fn low_quality_trim(quality: &[u8], threshold: u8) -> (usize, usize) {
    let Some(first) = quality.iter().position(|&q| q >= threshold) else {
        return (quality.len(), 0);
    };
    let last = quality.iter().rposition(|&q| q >= threshold).unwrap_or(first);
    let tail = quality.len().saturating_sub(last + 1);
    (first, tail)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Deterministic pseudo-random DNA so tests do not depend on any external data.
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

    fn read(name: &str, seq: &[u8]) -> Read {
        Read { name: name.to_string(), seq: seq.to_vec() }
    }

    #[test]
    fn overlap_finder_respects_minimum_length_and_identity() {
        let a = b"AAAACCCCGGGGTTTTACGTACGT";
        let opts = AssembleOptions { min_overlap: 8, min_identity: 0.9 };
        // 8-base suffix of a == prefix of b
        assert_eq!(best_overlap(a, b"ACGTACGTTTTTTT", &opts), Some((8, 0)));
        // full containment
        assert_eq!(best_overlap(a, a, &opts), Some((24, 0)));
        // too short
        assert_eq!(best_overlap(a, b"ACGTAAAAAA", &opts), None);
        // one mismatch in nine bases is allowed at 85 % identity: ACGTACGTA vs ACGTACATA
        let left = b"GGGGACGTACGTA";
        let nine = best_overlap(left, b"ACGTACATATTTTT", &AssembleOptions { min_overlap: 8, min_identity: 0.85 });
        assert_eq!(nine, Some((9, 1)));
        // a completely unrelated primer cannot join
        assert_eq!(best_overlap(left, b"TTTTTTTTTTTT", &opts), None);
    }

    #[test]
    fn merges_two_reads_with_overlap() {
        let genome = dna(200, 1);
        let r1 = &genome[0..120];
        let r2 = &genome[80..200];
        let asm_res = assemble(&[read("fwd", r1), read("rev", r2)], AssembleOptions::default());
        assert_eq!(asm_res.contigs.len(), 1);
        let c = &asm_res.contigs[0];
        assert_eq!(c.seq, genome.to_vec());
        assert_eq!(c.read_count(), 2);
        assert_eq!(c.members[0].offset, 0);
        assert_eq!(c.members[1].offset, 80);
        assert_eq!(c.joins.len(), 1);
        assert_eq!(c.joins[0].overlap, 40);
        assert_eq!(c.joins[0].mismatches, 0);
        assert!(!c.joins[0].right_reversed);
        assert!((c.joins[0].identity_percent() - 100.0).abs() < 1e-4);
        assert!(asm_res.is_complete());
        assert_eq!(c.label(), "fwd + 1 more");
    }

    #[test]
    fn reverse_complements_a_read_when_that_orientation_fits() {
        let genome = dna(160, 2);
        // the second read is the reverse complement of the genome's 80..150 slice
        let minus = sequtil::revcomp(&genome[80..150]);
        let asm_res = assemble(&[read("plus", &genome[20..110]), read("minus", &minus)], AssembleOptions::default());
        assert_eq!(asm_res.contigs.len(), 1, "reads should assemble into one contig");
        let c = &asm_res.contigs[0];
        assert_eq!(c.seq, genome[20..150].to_vec());
        assert_eq!(c.read_count(), 2);
        let plus_member = c.members.iter().find(|m| m.name == "plus").unwrap();
        let minus_member = c.members.iter().find(|m| m.name == "minus").unwrap();
        assert!(!plus_member.reversed);
        assert!(minus_member.reversed, "the reverse read should be flagged as reverse-complemented");
        assert_eq!(minus_member.offset, 60);
        assert_eq!(plus_member.offset, 0);
        assert_eq!(c.joins.len(), 1);
        assert_eq!(c.joins[0].left, "plus");
        assert_eq!(c.joins[0].right, "minus");
        assert!(c.joins[0].right_reversed);
        assert_eq!(c.joins[0].overlap, 30);
        assert!(Join::label("minus", true).contains("reverse complement"));
        // starting from the minus-strand read, the other read is reverse-complemented instead
        let flipped = assemble(&[read("minus", &minus), read("plus", &genome[20..110])], AssembleOptions::default());
        assert_eq!(flipped.contigs.len(), 1);
        assert_eq!(flipped.contigs[0].seq, sequtil::revcomp(&genome[20..150]));
        assert!(flipped.contigs[0].members.iter().find(|m| m.name == "plus").unwrap().reversed);
    }

    #[test]
    fn mismatches_are_counted_and_first_sequence_wins() {
        let genome = dna(150, 3);
        let r1 = genome[0..100].to_vec();
        let mut r2 = genome[60..150].to_vec();
        // corrupt two bases inside the 40-base overlap
        let orig_b1 = r2[5];
        let orig_b2 = r2[30];
        r2[5] = if orig_b1 == b'A' { b'C' } else { b'A' };
        r2[30] = if orig_b2 == b'G' { b'T' } else { b'G' };
        let asm_res = assemble(&[read("a", &r1), read("b", &r2)], AssembleOptions::default());
        assert_eq!(asm_res.contigs.len(), 1);
        let c = &asm_res.contigs[0];
        assert_eq!(c.len(), 150);
        assert_eq!(c.mismatches, 2);
        assert_eq!(c.joins[0].mismatches, 2);
        assert_eq!(c.joins[0].overlap, 40);
        assert!((c.joins[0].identity_percent() - 95.0).abs() < 0.01);
        // consensus keeps the first read's bases in the overlap
        assert_eq!(&c.seq[..100], &r1[..]);
        assert_eq!(&c.seq[100..], &r2[40..]);
    }

    #[test]
    fn chains_three_reads_given_out_of_order() {
        let genome = dna(300, 4);
        let reads = vec![read("right", &genome[200..300]), read("left", &genome[0..120]), read("mid", &genome[90..220])];
        let asm_res = assemble(&reads, AssembleOptions::default());
        assert_eq!(asm_res.contigs.len(), 1);
        let c = &asm_res.contigs[0];
        assert_eq!(c.seq, genome.to_vec());
        assert_eq!(c.read_count(), 3);
        assert!(asm_res.is_complete());
        let names: Vec<&str> = c.members.iter().map(|m| m.name.as_str()).collect();
        assert_eq!(names, vec!["left", "mid", "right"]);
        assert_eq!(c.members[0].offset, 0);
        assert_eq!(c.members[1].offset, 90);
        assert_eq!(c.members[2].offset, 200);
        assert!(c.members.iter().all(|m| !m.reversed));
        // one join was a prepend (the left read was added before an existing contig)
        assert_eq!(c.joins.len(), 2);
        assert!(c.joins.iter().any(|j| j.prepended));
        assert_eq!(c.mismatches, 0);
        assert_eq!(c.members[2].end(), 300);
    }

    #[test]
    fn unrelated_reads_form_separate_contigs() {
        let r1 = dna(100, 5);
        let r2 = dna(100, 6);
        let asm_res = assemble(&[read("one", &r1), read("two", &r2)], AssembleOptions::default());
        assert_eq!(asm_res.contigs.len(), 2);
        assert!(!asm_res.is_complete());
        assert_eq!(asm_res.reads_used, 2);
        assert_eq!(asm_res.contigs[0].read_count(), 1);
        assert_eq!(asm_res.contigs[1].read_count(), 1);
        assert_eq!(asm_res.contigs[0].label(), "one");
    }

    #[test]
    fn respects_min_overlap_and_identity_thresholds() {
        let genome = dna(120, 7);
        let r1 = &genome[0..60];
        let r2 = &genome[50..120]; // 10-base overlap
        let strict = assemble(&[read("a", r1), read("b", r2)], AssembleOptions { min_overlap: 20, min_identity: 0.9 });
        assert_eq!(strict.contigs.len(), 2);
        let loose = assemble(&[read("a", r1), read("b", r2)], AssembleOptions { min_overlap: 8, min_identity: 0.9 });
        assert_eq!(loose.contigs.len(), 1);
        assert_eq!(loose.contigs[0].seq, genome.to_vec());
        // a noisy overlap is refused with a strict identity threshold but accepted with a loose one
        let mut r3 = genome[40..120].to_vec();
        for p in [0usize, 3, 7, 11, 15] {
            r3[p] = if r3[p] == b'A' { b'G' } else { b'A' };
        }
        let strict = assemble(&[read("a", r1), read("b", &r3)], AssembleOptions { min_overlap: 20, min_identity: 0.95 });
        assert_eq!(strict.contigs.len(), 2);
        let loose = assemble(&[read("a", r1), read("b", &r3)], AssembleOptions { min_overlap: 20, min_identity: 0.75 });
        assert_eq!(loose.contigs.len(), 1);
        assert!(loose.contigs[0].mismatches >= 5);
    }

    #[test]
    fn handles_degenerate_inputs() {
        let none = assemble(&[], AssembleOptions::default());
        assert!(none.contigs.is_empty());
        assert!(!none.is_complete());
        assert_eq!(none.reads_used, 0);
        // empty reads are ignored
        let one = assemble(&[read("empty", b""), read("solo", b"ACGTACGTACGTACGTACGTACGT")], AssembleOptions::default());
        assert_eq!(one.contigs.len(), 1);
        assert_eq!(one.reads_used, 1);
        assert_eq!(one.contigs[0].seq, b"ACGTACGTACGTACGTACGTACGT".to_vec());
        // lowercase input and N wildcards: the 24-base suffix ACGTACGTACGTNNNNACGTACGT of a
        // matches the 24-base prefix of b once the N stretch is treated as a wildcard
        let a = read("a", b"acgtacgtacgtacgtacgtNNNNACGTACGT");
        let b = read("b", b"ACGTACGTACGTACGTACGTACGTAAAA");
        let r = assemble(&[a, b], AssembleOptions { min_overlap: 12, min_identity: 0.9 });
        assert_eq!(r.contigs.len(), 1);
        assert_eq!(r.contigs[0].len(), 36);
        assert_eq!(r.contigs[0].mismatches, 0);
        assert_eq!(r.contigs[0].joins[0].overlap, 24);
        // the N stretch is filled in from the second read
        assert_eq!(&r.contigs[0].seq[..32], b"ACGTACGTACGTACGTACGTACGTACGTACGT");
        assert_eq!(&r.contigs[0].seq[32..], b"AAAA");
    }
    #[test]
    fn trim_read_ignores_head_and_tail_bases() {
        let seq = b"AAACCCGGGTTT";
        assert_eq!(trim_read(seq, 0, 0), seq.to_vec());
        assert_eq!(trim_read(seq, 3, 0), b"CCCGGGTTT".to_vec());
        assert_eq!(trim_read(seq, 0, 3), b"AAACCCGGG".to_vec());
        assert_eq!(trim_read(seq, 3, 3), b"CCCGGG".to_vec());
        // out-of-range trims clamp; a trim that leaves nothing gives an empty read
        assert_eq!(trim_read(seq, 100, 0), Vec::<u8>::new());
        assert_eq!(trim_read(seq, 0, 100), Vec::<u8>::new());
        assert_eq!(trim_read(seq, 8, 8), Vec::<u8>::new());
        assert_eq!(trim_read(b"", 2, 2), Vec::<u8>::new());
        // trimming lets a read with low-quality head sequence assemble cleanly
        let genome = dna(120, 21);
        let mut b = b"TTTTTTTTTT".to_vec();
        b.extend_from_slice(&genome[50..120]);
        let plain = assemble(&[read("a", &genome[0..80]), read("b", &b)], AssembleOptions::default());
        assert_eq!(plain.contigs.len(), 2, "the unclipped junk head does not overlap the first read");
        let trimmed: Vec<Read> = [("a", &genome[0..80][..], 0usize, 0usize), ("b", &b[..], 10, 0)]
            .iter()
            .map(|(n, s, h, t)| Read { name: n.to_string(), seq: trim_read(s, *h, *t) })
            .collect();
        let joined = assemble(&trimmed, AssembleOptions::default());
        assert_eq!(joined.contigs.len(), 1);
        assert_eq!(joined.contigs[0].seq, genome.to_vec());
    }

    #[test]
    fn low_quality_trim_finds_the_first_and_last_good_base() {
        //     0   1   2   3   4   5   6   7
        let q = [5u8, 10, 30, 40, 8, 50, 6, 3];
        assert_eq!(low_quality_trim(&q, 20), (2, 2), "bases 0–1 and 6–7 are below Q20");
        assert_eq!(low_quality_trim(&q, 35), (3, 2), "Q40 at base 3 through Q50 at base 5");
        assert_eq!(low_quality_trim(&q, 1), (0, 0), "everything passes a low threshold");
        // nothing reaches the threshold: the whole read is ignored
        assert_eq!(low_quality_trim(&[1, 2, 3], 20), (3, 0));
        assert_eq!(low_quality_trim(&[], 20), (0, 0));
        // applying the suggested trim keeps exactly the good run
        let seq = b"AAAAACGTACGTGTTTT";
        let qual = [5u8, 5, 5, 5, 5, 40, 40, 40, 40, 40, 40, 40, 2, 2, 2, 2];
        let (head, tail) = low_quality_trim(&qual, 20);
        assert_eq!((head, tail), (5, 4));
        assert_eq!(trim_read(seq, head, tail), b"CGTACGTG".to_vec());
    }

}
