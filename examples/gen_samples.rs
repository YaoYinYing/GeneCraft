//! Deterministic generator for GeneCraft's bundled demonstration files.
//!
//! Every file under `assets/samples/` and the part library `assets/common_features.tsv`
//! are produced by this example from fixed seeds. Nothing is copied from another
//! application's resources, sample projects or resource bundles; the sequences are
//! synthetic constructs designed for GeneCraft (see `assets/SOURCES.toml` and
//! `docs/development-provenance.md`). Run from the crate root:
//!
//!     cargo run --offline --example gen_samples
//!
//! The output is byte-for-byte reproducible.

use genecraft::model::*;
use genecraft::{assemble, cloning, crispr, enzymes, gateway, io_dna, io_seq, revtrans, sequtil};
use std::fs;
use std::path::{Path, PathBuf};

// ---------------------------------------------------------------------------
// Deterministic PRNG (xorshift64)
// ---------------------------------------------------------------------------

struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        // splitmix64 mixing so that nearby seeds give unrelated streams
        let mut x = seed.wrapping_add(0x9E37_79B9_7F4A_7C15);
        x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        x ^= x >> 31;
        Rng(x | 1)
    }
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

/// Restriction-site motifs (and a few sequencing-primer motifs) kept out of random
/// filler and coding sequences so that the only sites in a construct are the ones
/// placed there deliberately.
const AVOID: &[&str] = &[
    "GAATTC", "GGATCC", "GTCGAC", "GGTACC", "AAGCTT", "TCTAGA", "CTGCAG", "CCCGGG", "CTCGAG", "ACTAGT", "CCTAGG", "AGATCT", "GATATC", "ACGCGT", "GCTAGC", "ACCGGT",
    "CATATG", "CCATGG", "GAGCTC", "GCGGCCGC", "GGCGCGCC", "TTAATTAA", "GTTTAAAC", "CCTGCAGG", "GGCCGGCC", "GGTCTC", "GAGACC", "CGTCTC", "GAGACG", "GAAGAC", "GTCTTC",
    "GCTCTTC", "GAAGAGC", "CACCTGC", "GCAGGTG", "GCGATG", "CATCGC", "GTAAAACGACGGCCAGT", "CAGGAAACAGCTATGAC",
];

fn first_hit(seq: &[u8], avoid: &[&str]) -> Option<(usize, usize)> {
    for m in avoid {
        let mb = m.as_bytes();
        if mb.len() > seq.len() {
            continue;
        }
        if let Some(pos) = seq.windows(mb.len()).position(|w| w.eq_ignore_ascii_case(mb)) {
            return Some((pos, mb.len()));
        }
    }
    None
}

fn hit_overlaps(seq: &[u8], lo: usize, hi: usize) -> bool {
    for m in AVOID {
        let mb = m.as_bytes();
        if mb.len() > seq.len() {
            continue;
        }
        for i in 0..=seq.len() - mb.len() {
            if i + mb.len() <= lo || i >= hi {
                continue;
            }
            if seq[i..i + mb.len()].eq_ignore_ascii_case(mb) {
                return true;
            }
        }
    }
    false
}

/// Random DNA that contains none of the motifs in [`AVOID`].
fn dna_avoid(rng: &mut Rng, len: usize) -> Vec<u8> {
    let mut seq: Vec<u8> = (0..len).map(|_| b"ACGT"[rng.below(4)]).collect();
    for _ in 0..20_000 {
        let Some((pos, mlen)) = first_hit(&seq, AVOID) else {
            return seq;
        };
        let i = pos + mlen / 2;
        let cur = seq[i];
        loop {
            let alt = b"ACGT"[rng.below(4)];
            if alt != cur {
                seq[i] = alt;
                break;
            }
        }
    }
    panic!("dna_avoid did not converge");
}

// ---------------------------------------------------------------------------
// Protein sequences and coding DNA
// ---------------------------------------------------------------------------

/// The 238-aa reporter protein of the demonstration set.
const REP_A_PROT: &str = "MSTAGKPLWQLAEYYQLEDPKFLVFEELVDAPVKEVRGLIPDLEAGKVQSNIKEPYRILLTLILKDAGLGETLVLDVFSISAALPASVVREEASTFFLGLGIQITLVLTPAATLSSYPTDITKNTIGSQLLNKQQVAEVAAEARKLPVERSITANVIFFIFADGFAVATVDELLDKTFQDSLAKLRRIAGQDIGKNPRGALDPLLIDNSVGNLVFLAPLRGTGVLKSESVNAVVDFAG";
/// A 198-aa synthetic selection marker.
const MARKER_PROT: &str = "MSKISGAQRRSASITNPYLAAPLAVDKEVRVYSEGAMEHLQTNDAMIWALEFELLLKMPKEPTGIALEDVNKSETKDPASIDGAFQAGGAKLAYQKGTDIRINLLAIHGNVAPLNRFLMLVANSVEPKDISDTFTSSKDEPVKYFPLDPGFLSLTGRLRHVVCTLGTQVVSSGQIAEFKARGLATCTGGQAADEDGVV";
/// A 59-aa synthetic peptide.
const ALPHA_PROT: &str = "MTMITDSLAVVLQRRDWENPGVTQLNRLAAHPPFASWRNSEEARTDRPSQQLRSLNGEW";

fn synonyms(aa: char) -> &'static [&'static str] {
    match aa {
        'A' => &["GCT", "GCC", "GCA", "GCG"],
        'R' => &["CGT", "CGC", "CGA", "CGG", "AGA", "AGG"],
        'N' => &["AAT", "AAC"],
        'D' => &["GAT", "GAC"],
        'C' => &["TGT", "TGC"],
        'Q' => &["CAA", "CAG"],
        'E' => &["GAA", "GAG"],
        'G' => &["GGT", "GGC", "GGA", "GGG"],
        'H' => &["CAT", "CAC"],
        'I' => &["ATT", "ATC", "ATA"],
        'L' => &["TTA", "TTG", "CTT", "CTC", "CTA", "CTG"],
        'K' => &["AAA", "AAG"],
        'M' => &["ATG"],
        'F' => &["TTT", "TTC"],
        'P' => &["CCT", "CCC", "CCA", "CCG"],
        'S' => &["TCT", "TCC", "TCA", "TCG", "AGT", "AGC"],
        'T' => &["ACT", "ACC", "ACA", "ACG"],
        'W' => &["TGG"],
        'Y' => &["TAT", "TAC"],
        'V' => &["GTT", "GTC", "GTA", "GTG"],
        '*' => &["TAA", "TAG", "TGA"],
        _ => panic!("unknown amino acid {aa}"),
    }
}

fn aa_of_codon(c: &[u8]) -> char {
    sequtil::codon_aa([c[0], c[1], c[2]])
}

/// Encode a protein with randomly chosen synonymous codons followed by a TAA stop.
fn encode_protein(prot: &str, rng: &mut Rng) -> Vec<u8> {
    let mut seq = Vec::with_capacity(prot.len() * 3 + 3);
    for aa in prot.chars() {
        let syn = synonyms(aa);
        let c = syn[rng.below(syn.len())];
        seq.extend_from_slice(c.as_bytes());
    }
    seq.extend_from_slice(b"TAA");
    fix_coding_avoid(&mut seq, rng);
    seq
}

/// Translation of a coding sequence without its trailing stop.
fn protein_of_coding(dna: &[u8]) -> String {
    let mut out = String::new();
    for c in dna.chunks_exact(3) {
        let aa = aa_of_codon(c);
        if aa == '*' {
            break;
        }
        out.push(aa);
    }
    out
}

/// Remove forbidden motifs from a coding sequence by choosing another synonymous codon.
fn fix_coding_avoid(seq: &mut [u8], rng: &mut Rng) {
    let n = seq.len() / 3;
    for _ in 0..5_000 {
        let Some((pos, mlen)) = first_hit(seq, AVOID) else {
            return;
        };
        let c0 = pos / 3;
        let c1 = (pos + mlen - 1) / 3;
        let mut cands: Vec<usize> = (c0..=c1.min(n.saturating_sub(1))).collect();
        for extra in 1..=8usize {
            if c0 >= extra {
                cands.push(c0 - extra);
            }
            if c1 + extra < n {
                cands.push(c1 + extra);
            }
        }
        let mut changed = false;
        'cand: for &ci in &cands {
            let cur = [seq[ci * 3], seq[ci * 3 + 1], seq[ci * 3 + 2]];
            let aa = aa_of_codon(&cur);
            let syn = synonyms(aa);
            let mut alts: Vec<&&str> = syn.iter().filter(|s| s.as_bytes() != &cur[..]).collect();
            while !alts.is_empty() {
                let pick = alts.remove(rng.below(alts.len()));
                seq[ci * 3..ci * 3 + 3].copy_from_slice(pick.as_bytes());
                if !hit_overlaps(seq, ci * 3, ci * 3 + 3) {
                    changed = true;
                    break 'cand;
                }
                seq[ci * 3..ci * 3 + 3].copy_from_slice(&cur);
            }
        }
        if !changed {
            panic!("cannot remove forbidden motif at {pos} from a coding sequence");
        }
    }
    panic!("fix_coding_avoid did not converge");
}

/// A homolog of `base` with single-base codon substitutions at roughly `rate` of the codons
/// (first codon, last codon and stop codons are left intact).
fn mutate_coding(base: &[u8], rng: &mut Rng, rate: f64) -> Vec<u8> {
    let mut seq = base.to_vec();
    let n = seq.len() / 3;
    for ci in 1..n.saturating_sub(1) {
        if (rng.next() % 1000) as f64 / 1000.0 >= rate {
            continue;
        }
        let p = ci * 3 + rng.below(3);
        let cur = seq[p];
        loop {
            let alt = b"ACGT"[rng.below(4)];
            if alt != cur {
                seq[p] = alt;
                break;
            }
        }
        if aa_of_codon(&seq[ci * 3..ci * 3 + 3]) == '*' {
            seq[p] = cur;
        }
    }
    // remove forbidden motifs (synonymous changes only, never in the first/last codon)
    for _ in 0..5_000 {
        let Some((pos, mlen)) = first_hit(&seq, AVOID) else {
            return seq;
        };
        let c0 = (pos / 3).max(1);
        let c1 = ((pos + mlen - 1) / 3).min(n - 2);
        let mut cands: Vec<usize> = (c0..=c1).collect();
        for extra in 1..=8usize {
            if c0 >= 1 + extra {
                cands.push(c0 - extra);
            }
            if c1 + extra <= n - 2 {
                cands.push(c1 + extra);
            }
        }
        let mut changed = false;
        'cand: for &ci in &cands {
            let cur = [seq[ci * 3], seq[ci * 3 + 1], seq[ci * 3 + 2]];
            let aa = aa_of_codon(&cur);
            let syn = synonyms(aa);
            let mut alts: Vec<&&str> = syn.iter().filter(|s| s.as_bytes() != &cur[..]).collect();
            while !alts.is_empty() {
                let pick = alts.remove(rng.below(alts.len()));
                seq[ci * 3..ci * 3 + 3].copy_from_slice(pick.as_bytes());
                if !hit_overlaps(&seq, ci * 3, ci * 3 + 3) {
                    changed = true;
                    break 'cand;
                }
                seq[ci * 3..ci * 3 + 3].copy_from_slice(&cur);
            }
        }
        if !changed {
            panic!("cannot remove forbidden motif at {pos} from a mutated coding sequence");
        }
    }
    panic!("mutate_coding did not converge");
}

// ---------------------------------------------------------------------------
// Part library
// ---------------------------------------------------------------------------

struct Library {
    ori: Vec<u8>,
    prom1: Vec<u8>,
    prom2: Vec<u8>,
    term1: Vec<u8>,
    term2: Vec<u8>,
    marker: Vec<u8>,
    alpha: Vec<u8>,
    rep: Vec<Vec<u8>>,
    rep_prot: Vec<String>,
    primer_f: Vec<u8>,
    primer_r: Vec<u8>,
    enhancer: Vec<u8>,
    insulator: Vec<u8>,
    tag: Vec<u8>,
    linker: Vec<u8>,
    stuffer: Vec<u8>,
}

impl Library {
    fn new() -> Self {
        let mut rep = Vec::new();
        let mut rep_prot = Vec::new();
        let mut a = encode_protein(REP_A_PROT, &mut Rng::new(0x2001));
        // The eighth codon of RepA is CTG (Leu): the reverse-strand mutagenesis example
        // in the test suite mutates position 8 (CTG -> ATG on the bottom strand).
        a[7 * 3..7 * 3 + 3].copy_from_slice(b"CTG");
        fix_coding_avoid(&mut a, &mut Rng::new(0x2099));
        rep.push(a.clone());
        rep_prot.push(REP_A_PROT.to_string());
        for (i, rate) in [0.12f64, 0.40, 0.30, 0.45].iter().enumerate() {
            let m = mutate_coding(&a, &mut Rng::new(0x2002 + i as u64), *rate);
            rep_prot.push(protein_of_coding(&m));
            rep.push(m);
        }
        Library {
            ori: dna_avoid(&mut Rng::new(0x1001), 300),
            prom1: dna_avoid(&mut Rng::new(0x1002), 40),
            prom2: dna_avoid(&mut Rng::new(0x1003), 40),
            term1: dna_avoid(&mut Rng::new(0x1004), 32),
            term2: dna_avoid(&mut Rng::new(0x1005), 32),
            marker: encode_protein(MARKER_PROT, &mut Rng::new(0x1006)),
            alpha: encode_protein(ALPHA_PROT, &mut Rng::new(0x1007)),
            rep,
            rep_prot,
            primer_f: dna_avoid(&mut Rng::new(0x1008), 20),
            primer_r: dna_avoid(&mut Rng::new(0x1009), 20),
            enhancer: dna_avoid(&mut Rng::new(0x100a), 60),
            insulator: dna_avoid(&mut Rng::new(0x100b), 50),
            tag: dna_avoid(&mut Rng::new(0x100c), 45),
            linker: dna_avoid(&mut Rng::new(0x100d), 24),
            stuffer: dna_avoid(&mut Rng::new(0x100e), 420),
        }
    }

    fn tsv(&self) -> String {
        let mut s = String::new();
        let mut row = |name: &str, ftype: &str, dir: u8, color: &str, seq: &[u8], translation: &str, note: &str| {
            let seq = String::from_utf8(seq.to_vec()).unwrap();
            s.push_str(&format!("{name}\t{ftype}\t{dir}\t{color}\t{}\t{seq}\t{translation}\t{note}\n", seq.len()));
        };
        row("GC ori", "rep_origin", 1, "#8ecae6", &self.ori, "", "synthetic origin of replication of the GeneCraft demonstration set");
        row("GC promoter P1", "promoter", 1, "#f4a261", &self.prom1, "", "synthetic promoter, GeneCraft demonstration set");
        row("GC promoter P2", "promoter", 1, "#f4a261", &self.prom2, "", "synthetic promoter, GeneCraft demonstration set");
        row("GC terminator T1", "terminator", 1, "#adb5bd", &self.term1, "", "synthetic terminator, GeneCraft demonstration set");
        row("GC terminator T2", "terminator", 1, "#adb5bd", &self.term2, "", "synthetic terminator, GeneCraft demonstration set");
        row("GC marker", "CDS", 1, "#f59e0b", &self.marker, MARKER_PROT, "synthetic selection marker, GeneCraft demonstration set");
        row("GC alpha-peptide", "CDS", 1, "#9b5de5", &self.alpha, ALPHA_PROT, "synthetic peptide, GeneCraft demonstration set");
        row("GC RepA", "CDS", 1, "#22c55e", &self.rep[0], &self.rep_prot[0], "synthetic reporter protein A, GeneCraft demonstration set");
        row("GC RepB", "CDS", 1, "#0ea5e9", &self.rep[1], &self.rep_prot[1], "synthetic reporter protein B (homolog of RepA), GeneCraft demonstration set");
        row("GC RepC", "CDS", 1, "#ef4444", &self.rep[2], &self.rep_prot[2], "synthetic reporter protein C, GeneCraft demonstration set");
        row("GC RepD", "CDS", 1, "#a855f7", &self.rep[3], &self.rep_prot[3], "synthetic reporter protein D, GeneCraft demonstration set");
        row("GC RepE", "CDS", 1, "#14b8a6", &self.rep[4], &self.rep_prot[4], "synthetic reporter protein E, GeneCraft demonstration set");
        row("GC primer F", "primer_bind", 1, "#a020f0", &self.primer_f, "", "synthetic primer binding site, GeneCraft demonstration set");
        row("GC primer R", "primer_bind", 1, "#a020f0", &self.primer_r, "", "synthetic primer binding site, GeneCraft demonstration set");
        row("GC enhancer", "enhancer", 1, "#e76f51", &self.enhancer, "", "synthetic enhancer, GeneCraft demonstration set");
        row("GC insulator", "insulator", 1, "#6d597a", &self.insulator, "", "synthetic insulator, GeneCraft demonstration set");
        row("GC tag", "misc_feature", 1, "#457b9d", &self.tag, "", "synthetic sequence tag, GeneCraft demonstration set");
        row("GC linker L1", "misc_feature", 1, "#457b9d", &self.linker, "", "synthetic linker, GeneCraft demonstration set");
        row("GC stuffer", "misc_feature", 1, "#b5838d", &self.stuffer, "", "synthetic stuffer cassette of the GeneCraft Gateway demonstration vectors");
        s
    }
}

// ---------------------------------------------------------------------------
// Construct builder and document helpers
// ---------------------------------------------------------------------------

struct Builder {
    seq: Vec<u8>,
    rng: Rng,
}

impl Builder {
    fn new(seed: u64) -> Self {
        Builder { seq: Vec::new(), rng: Rng::new(seed) }
    }
    fn gap(&mut self, len: usize) {
        let d = dna_avoid(&mut self.rng, len);
        self.seq.extend_from_slice(&d);
    }
    fn put(&mut self, bytes: &[u8]) -> (usize, usize) {
        let s = self.seq.len();
        self.seq.extend_from_slice(bytes);
        (s, self.seq.len())
    }
    fn put_rev(&mut self, bytes: &[u8]) -> (usize, usize) {
        let rc = sequtil::revcomp(bytes);
        self.put(&rc)
    }
    fn end(&self) -> usize {
        self.seq.len()
    }
    /// Append filler up to `target` bases, keeping the origin junction free of [`AVOID`] motifs.
    fn finish_target(&mut self, target: usize, circular: bool) {
        assert!(self.end() <= target, "construct already longer than its target ({} > {})", self.end(), target);
        let need = target - self.end();
        if !circular {
            self.gap(need);
            return;
        }
        for _ in 0..500 {
            let mut trial = Builder { seq: self.seq.clone(), rng: Rng::new(self.rng.next()) };
            trial.gap(need);
            let n = trial.seq.len();
            let doubled = [trial.seq.clone(), trial.seq.clone()].concat();
            let mut bad = false;
            for m in AVOID {
                let mb = m.as_bytes();
                if mb.len() > n {
                    continue;
                }
                for i in 0..doubled.len() - mb.len() {
                    if i < n && i + mb.len() > n && doubled[i..i + mb.len()].eq_ignore_ascii_case(mb) {
                        bad = true;
                        break;
                    }
                }
                if bad {
                    break;
                }
            }
            if !bad {
                self.seq = trial.seq;
                self.rng = trial.rng;
                return;
            }
        }
        panic!("could not fill the origin junction");
    }
}

fn add_cds(doc: &mut DnaDoc, name: &str, start: usize, end: usize, dir: u8, color: &str, note: &str) {
    let mut f = Feature::new(0, name, "CDS", start, end, dir, color);
    if !note.is_empty() {
        f.set_qualifier("note", note);
    }
    let tr = f.compute_translation(&doc.seq, doc.seq.len());
    let tr = tr.trim_end_matches('*').to_string();
    if !tr.is_empty() {
        f.set_qualifier("translation", &tr);
    }
    doc.add_feature(f);
}

fn add_feat(doc: &mut DnaDoc, name: &str, ftype: &str, start: usize, end: usize, dir: u8, color: &str, note: &str) {
    let mut f = Feature::new(0, name, ftype, start, end, dir, color);
    if !note.is_empty() {
        f.set_qualifier("note", note);
    }
    doc.add_feature(f);
}

fn add_primer(doc: &mut DnaDoc, name: &str, seq: &[u8], description: &str) {
    let mut p = Primer::new(0, name, &String::from_utf8_lossy(seq));
    p.description = description.to_string();
    p.date_added = "2026-12-12".to_string();
    doc.add_primer(p);
}

fn top(seq: &[u8], start: usize, len: usize) -> Vec<u8> {
    seq[start..start + len].to_vec()
}

/// Add a primer in `[start, start + len)` (reverse-complemented when `rev`) that binds the
/// template exactly once; nearby windows are tried in order when the first one is not unique.
fn add_unique_primer(doc: &mut DnaDoc, name: &str, start: usize, len: usize, rev: bool, desc: &str) {
    let seq = doc.seq.clone();
    let circular = doc.is_circular();
    for off in 0..400usize {
        if start + off + len > seq.len() {
            break;
        }
        let mut w = top(&seq, start + off, len);
        if rev {
            w = sequtil::revcomp(&w);
        }
        let binds = compute_primer_bindings(&String::from_utf8_lossy(&w), &seq, circular);
        if binds.len() == 1 {
            add_primer(doc, name, &w, desc);
            return;
        }
    }
    panic!("no unique binding site for primer {name}");
}

fn rc_str(seq: &[u8]) -> String {
    String::from_utf8_lossy(&sequtil::revcomp(seq)).to_string()
}

/// Fill in deterministic file metadata used by every generated `.dna` document.
fn finish(mut doc: DnaDoc, filename: &str, label: Option<&str>, desc: &str, serial: u32) -> DnaDoc {
    doc.filename = filename.to_string();
    doc.notes.uuid = format!("00000000-0000-4000-8000-{serial:012x}");
    doc.notes.dna_type = "Synthetic".to_string();
    if let Some(l) = label {
        doc.notes.custom_label = l.to_string();
        doc.notes.use_custom_label = true;
    } else {
        doc.notes.custom_label.clear();
        doc.notes.use_custom_label = false;
    }
    doc.notes.description = desc.to_string();
    doc.notes.created = "2026-12-12T00:00:00Z".to_string();
    doc.notes.modified = "2026-12-12T00:00:00Z".to_string();
    doc.notes.created_by = "GeneCraft sample generator".to_string();
    doc.notes.organism = "synthetic construct".to_string();
    doc.notes.sequence_class = "SYN".to_string();
    doc.notes.comments = "Independently generated demonstration data (examples/gen_samples.rs); see assets/SOURCES.toml.".to_string();
    doc.history.clear();
    doc.next_history_id = 1;
    doc.recompute_all_bindings();
    for (i, f) in doc.features.iter_mut().enumerate() {
        f.id = (i + 1) as u32;
    }
    for (i, p) in doc.primers.iter_mut().enumerate() {
        p.id = (i + 1) as u32;
    }
    doc.next_feature_id = doc.features.len() as u32 + 1;
    doc.next_primer_id = doc.primers.len() as u32 + 1;
    doc.modified = false;
    doc
}

fn circular(mut d: DnaDoc) -> DnaDoc {
    d.topology = Topology::Circular;
    d
}

// ---------------------------------------------------------------------------
// Sample constructs
// ---------------------------------------------------------------------------

fn gen_hero(lib: &Library) -> DnaDoc {
    let mut b = Builder::new(0x3001);
    b.gap(56);
    let (s, e) = b.put(&lib.ori);
    let ori = (s, e);
    b.gap(36);
    let (s, e) = b.put(&lib.prom1);
    let prom1 = (s, e);
    b.gap(48);
    let (s, e) = b.put_rev(&lib.rep[0]);
    let repa = (s, e);
    b.gap(24);
    let (s, e) = b.put(&lib.term1);
    let term1 = (s, e);
    b.gap(40);
    let (s, e) = b.put(&lib.marker);
    let marker = (s, e);
    b.gap(36);
    let (s, e) = b.put(&lib.prom2);
    let prom2 = (s, e);
    b.gap(32);
    let (s, e) = b.put(&lib.rep[1]);
    let repb = (s, e);
    b.gap(28);
    let (s, e) = b.put(&lib.term2);
    let term2 = (s, e);
    b.gap(36);
    let (s, e) = b.put(&lib.enhancer);
    let enhancer = (s, e);
    b.gap(30);
    let (s, e) = b.put(&lib.insulator);
    let insulator = (s, e);
    b.gap(30);
    let (s, e) = b.put(&lib.tag);
    let tag = (s, e);
    b.gap(30);
    let (s, e) = b.put(&lib.linker);
    let linker = (s, e);
    b.finish_target(3442, true);
    let seq = b.seq.clone();
    let mut d = circular(DnaDoc::new(0, "pDemo1 - Reporter plasmid.dna", seq.clone()));
    add_feat(&mut d, "GC ori", "rep_origin", ori.0, ori.1, 1, "#8ecae6", "synthetic origin of replication");
    add_feat(&mut d, "GC promoter P1", "promoter", prom1.0, prom1.1, 1, "#f4a261", "synthetic promoter");
    add_cds(&mut d, "RepA", repa.0, repa.1, 2, "#22c55e", "synthetic reporter protein A, reverse strand");
    add_feat(&mut d, "GC terminator T1", "terminator", term1.0, term1.1, 1, "#adb5bd", "synthetic terminator");
    add_cds(&mut d, "GC marker", marker.0, marker.1, 1, "#f59e0b", "synthetic selection marker");
    add_feat(&mut d, "GC promoter P2", "promoter", prom2.0, prom2.1, 1, "#f4a261", "synthetic promoter");
    add_cds(&mut d, "RepB", repb.0, repb.1, 1, "#0ea5e9", "synthetic reporter protein B");
    add_feat(&mut d, "GC terminator T2", "terminator", term2.0, term2.1, 1, "#adb5bd", "synthetic terminator");
    add_feat(&mut d, "GC enhancer", "enhancer", enhancer.0, enhancer.1, 1, "#e76f51", "synthetic enhancer");
    add_feat(&mut d, "GC insulator", "insulator", insulator.0, insulator.1, 1, "#6d597a", "synthetic insulator");
    add_feat(&mut d, "GC tag", "misc_feature", tag.0, tag.1, 1, "#457b9d", "synthetic sequence tag");
    add_feat(&mut d, "GC linker L1", "misc_feature", linker.0, linker.1, 1, "#457b9d", "synthetic linker");
    // six primers on the reporter plasmid
    add_unique_primer(&mut d, "P1.FOR", prom1.0, 22, false, "forward primer in promoter P1");
    add_unique_primer(&mut d, "P1.REV", prom1.0 + 2, 22, true, "reverse primer in promoter P1");
    add_unique_primer(&mut d, "RepA.FOR", repa.0 + 200, 22, false, "forward primer in RepA");
    add_unique_primer(&mut d, "RepA.REV", repa.0 + 420, 24, true, "reverse primer in RepA");
    add_unique_primer(&mut d, "GCmarker.FOR", marker.0 + 300, 22, false, "forward primer in the GC marker");
    add_unique_primer(&mut d, "GCmarker.REV", marker.0 + 480, 22, true, "reverse primer in the GC marker");
    finish(d, "pDemo1 - Reporter plasmid.dna", Some("pDemo1"), "Demonstration reporter plasmid (independently generated).", 1)
}

fn gen_annotated_vector(lib: &Library) -> DnaDoc {
    let mut b = Builder::new(0x3002);
    b.gap(70);
    let (s, e) = b.put(&lib.ori);
    let ori = (s, e);
    b.gap(36);
    let (s, e) = b.put(&lib.prom1);
    let prom1 = (s, e);
    b.gap(28);
    let (s, e) = b.put(&lib.primer_f);
    let pf = (s, e);
    b.gap(36);
    b.put(b"GAATTC");
    b.gap(14);
    b.put(b"GGATCC");
    b.gap(14);
    b.put(b"CTCGAG");
    b.gap(14);
    b.put(b"CTGCAG");
    b.gap(14);
    b.put(b"TCTAGA");
    b.gap(14);
    b.put(b"CCCGGG");
    b.gap(14);
    b.put(b"GAGCTC");
    b.gap(14);
    b.put(b"GCTAGC");
    b.gap(24);
    let (s, e) = b.put_rev(&lib.marker);
    let marker = (s, e);
    b.gap(44);
    let (s, e) = b.put(&lib.term1);
    let term1 = (s, e);
    b.gap(28);
    let (s, e) = b.put(&lib.alpha);
    let alpha = (s, e);
    b.gap(32);
    let (s, e) = b.put(&lib.primer_r);
    let pr = (s, e);
    b.gap(28);
    let (s, e) = b.put(&lib.enhancer);
    let enhancer = (s, e);
    b.gap(30);
    let (s, e) = b.put(&lib.insulator);
    let insulator = (s, e);
    b.gap(40);
    let (s, e) = b.put(&lib.tag);
    let tag = (s, e);
    b.finish_target(2686, true);
    let seq = b.seq.clone();
    let mut d = circular(DnaDoc::new(0, "pDemo2 - Annotated vector.dna", seq));
    add_feat(&mut d, "GC ori", "rep_origin", ori.0, ori.1, 1, "#8ecae6", "synthetic origin of replication");
    add_feat(&mut d, "GC promoter P1", "promoter", prom1.0, prom1.1, 1, "#f4a261", "synthetic promoter");
    add_feat(&mut d, "GC primer F", "primer_bind", pf.0, pf.1, 1, "#a020f0", "synthetic primer binding site");
    add_cds(&mut d, "GC marker", marker.0, marker.1, 2, "#f59e0b", "synthetic selection marker, reverse strand");
    add_feat(&mut d, "GC terminator T1", "terminator", term1.0, term1.1, 1, "#adb5bd", "synthetic terminator");
    add_cds(&mut d, "GC alpha-peptide", alpha.0, alpha.1, 1, "#9b5de5", "synthetic peptide");
    add_feat(&mut d, "GC primer R", "primer_bind", pr.0, pr.1, 1, "#a020f0", "synthetic primer binding site");
    add_feat(&mut d, "GC enhancer", "enhancer", enhancer.0, enhancer.1, 1, "#e76f51", "synthetic enhancer");
    add_feat(&mut d, "GC insulator", "insulator", insulator.0, insulator.1, 1, "#6d597a", "synthetic insulator");
    add_feat(&mut d, "GC tag", "misc_feature", tag.0, tag.1, 1, "#457b9d", "synthetic sequence tag");
    let mut d = finish(d, "pDemo2 - Annotated vector.dna", Some("pDemo2"), "Annotated demonstration vector (independently generated).", 2);
    // Two opaque blocks so saving an untouched document exercises the pass-through path.
    d.opaque_blocks = vec![
        (0x03, b"<EnzymeCache generator=\"GeneCraft\" note=\"demonstration block, not interpreted\"/>".to_vec()),
        (0x0D, vec![0u8; 32]),
    ];
    d.loaded_seq_sig = Some(seq_signature(&d.seq));
    d
}

fn gen_unannotated_vector(lib: &Library, annotated: &DnaDoc) -> DnaDoc {
    let _ = lib;
    let d = circular(DnaDoc::new(0, "pDemo2 - Unannotated vector.dna", annotated.seq.clone()));
    finish(d, "pDemo2 - Unannotated vector.dna", Some("pDemo2 (unannotated)"), "Unannotated demonstration vector (independently generated).", 3)
}

fn gen_rep_gene(lib: &Library, idx: usize, serial: u32) -> DnaDoc {
    let name = format!("Rep{}", ['A', 'B', 'C', 'D', 'E'][idx]);
    let file = format!("{name}.dna");
    let dna = lib.rep[idx].clone();
    let mut d = DnaDoc::new(0, &file, dna);
    let glen = d.seq.len();
    add_cds(&mut d, &name, 0, glen, 1, ["#22c55e", "#0ea5e9", "#ef4444", "#a855f7", "#14b8a6"][idx], "synthetic reporter coding sequence, GeneCraft demonstration set");
    finish(d, &file, None, "Synthetic reporter gene (independently generated).", serial)
}

fn gen_pcr(lib: &Library) -> (DnaDoc, DnaDoc) {
    let dna = lib.rep[0].clone();
    let gene_len = dna.len();
    let mut d = DnaDoc::new(0, "RepA gene.dna", dna.clone());
    add_cds(&mut d, "RepA", 0, gene_len, 1, "#22c55e", "synthetic reporter protein A");
    let tail_f = b"CATGACGTCTAG";
    let tail_r = b"TGCAGTCAGCTT";
    let mut fwd = tail_f.to_vec();
    fwd.extend_from_slice(&dna[..20]);
    let mut rev = tail_r.to_vec();
    rev.extend_from_slice(&sequtil::revcomp(&dna[gene_len - 20..]));
    add_primer(&mut d, "RepA_FOR", &fwd, "forward primer for the RepA amplicon");
    add_primer(&mut d, "RepA_REV", &rev, "reverse primer for the RepA amplicon");
    let tmpl = finish(d, "RepA gene.dna", None, "PCR template: synthetic RepA gene with two flanking primers (independently generated).", 4);
    let q = evaluate_pcr_chk(&tmpl, &String::from_utf8_lossy(&fwd), &String::from_utf8_lossy(&rev));
    let mut amp = DnaDoc::new(0, "RepA amplified.dna", q.seq.clone());
    amp.features = q.features.clone();
    amp.primers = q.primers.clone();
    let amp = finish(amp, "RepA amplified.dna", None, "In-silico PCR product of RepA gene (generated).", 5);
    (tmpl, amp)
}

fn evaluate_pcr_chk(tmpl: &DnaDoc, fwd: &str, rev: &str) -> cloning::PcrProduct {
    let ev = cloning::evaluate_pcr(tmpl, fwd, rev, None);
    assert!(ev.ok, "PCR evaluation failed: {:?}", ev.messages);
    assert_eq!(ev.fwd_tail_len, 12, "forward tail");
    assert_eq!(ev.rev_tail_len, 12, "reverse tail");
    assert_eq!(ev.product_len, tmpl.len() + 24, "amplicon length");
    ev.product.expect("PCR product")
}

fn gen_cloning(lib: &Library) -> (DnaDoc, DnaDoc, DnaDoc) {
    // vector pDemo3: 2710 bp circular, unique KpnI .. 36 bp .. SalI in the MCS, single sites
    // for EcoRI, BamHI and HindIII.
    let mut b = Builder::new(0x3006);
    b.gap(60);
    let (s, e) = b.put(&lib.ori);
    let ori = (s, e);
    b.gap(36);
    let (s, e) = b.put(&lib.prom1);
    let prom1 = (s, e);
    b.gap(32);
    let (s, e) = b.put(&lib.marker);
    let marker = (s, e);
    b.gap(36);
    let (s, e) = b.put(&lib.term1);
    let term1 = (s, e);
    b.gap(40);
    let (k_s, _) = b.put(b"GGTACC"); // KpnI
    b.gap(34);
    let (sal_s, _) = b.put(b"GTCGAC"); // SalI
    assert_eq!(sal_s, k_s + 40);
    b.gap(50);
    b.put(b"GAATTC"); // EcoRI
    b.gap(30);
    b.put(b"GGATCC"); // BamHI
    b.gap(30);
    b.put(b"AAGCTT"); // HindIII
    b.gap(40);
    let (s, e) = b.put(&lib.tag);
    let tag = (s, e);
    b.gap(40);
    b.finish_target(2710, true);
    let vseq = b.seq.clone();
    let mut v = circular(DnaDoc::new(0, "pDemo3 - Cloning vector.dna", vseq));
    add_feat(&mut v, "GC ori", "rep_origin", ori.0, ori.1, 1, "#8ecae6", "synthetic origin of replication");
    add_feat(&mut v, "GC promoter P1", "promoter", prom1.0, prom1.1, 1, "#f4a261", "synthetic promoter");
    add_cds(&mut v, "GC marker", marker.0, marker.1, 1, "#f59e0b", "synthetic selection marker");
    add_feat(&mut v, "GC terminator T1", "terminator", term1.0, term1.1, 1, "#adb5bd", "synthetic terminator");
    add_feat(&mut v, "GC tag", "misc_feature", tag.0, tag.1, 1, "#457b9d", "synthetic sequence tag");
    let vector = finish(v, "pDemo3 - Cloning vector.dna", Some("pDemo3"), "Restriction-cloning demonstration vector (independently generated).", 6);

    // insert: SalI + 6 bp + RepB + KpnI
    let mut iseq = Vec::new();
    iseq.extend_from_slice(b"GTCGAC");
    iseq.extend_from_slice(&dna_avoid(&mut Rng::new(0x3007), 6));
    let gstart = iseq.len();
    iseq.extend_from_slice(&lib.rep[1]);
    let gend = iseq.len();
    iseq.extend_from_slice(b"GGTACC");
    assert_eq!(iseq.len(), 735);
    let mut ins = DnaDoc::new(0, "RepB SalI-KpnI insert.dna", iseq.clone());
    add_cds(&mut ins, "RepB", gstart, gend, 1, "#0ea5e9", "synthetic reporter protein B");
    let mut pfor = b"ATAGTCGAC".to_vec();
    pfor.extend_from_slice(&iseq[gstart..gstart + 16]);
    let mut prev = b"ATGGTACC".to_vec();
    prev.extend_from_slice(&sequtil::revcomp(&iseq[gend - 16..gend]));
    add_primer(&mut ins, "RepB_FOR_SalI", &pfor, "forward primer with a SalI tail");
    add_primer(&mut ins, "RepB_REV_KpnI", &prev, "reverse primer with a KpnI tail");
    let insert = finish(ins, "RepB SalI-KpnI insert.dna", None, "Synthetic RepB insert flanked by SalI and KpnI sites (independently generated).", 7);

    // evaluate the cloning exactly as the dialog does by default
    let mut rev = false;
    let mut ev = cloning::evaluate_restriction_cloning(&vector, &insert, "KpnI", "SalI", "SalI", "KpnI", true, rev, "");
    if !ev.forward_ok && ev.reverse_ok {
        rev = true;
        ev = cloning::evaluate_restriction_cloning(&vector, &insert, "KpnI", "SalI", "SalI", "KpnI", true, rev, "");
    }
    assert!(!ev.forward_ok && ev.reverse_ok && rev, "expected the insert to clone in reverse: fwd={} rev={} msgs={:?}", ev.forward_ok, ev.reverse_ok, ev.messages);
    assert_eq!(ev.vector_cuts.len(), 2);
    let prod = ev.product.expect("cloning product");
    let mut out = circular(DnaDoc::new(0, "pDemo3-RepB.dna", prod.seq.clone()));
    out.features = prod.features.clone();
    out.primers = prod.primers.clone();
    let out = finish(out, "pDemo3-RepB.dna", None, "In-silico restriction clone of RepB into pDemo3 (generated).", 8);
    println!("CLONING replaced={} kept={} frag={} product={} fwd_ok={} rev_ok={}", ev.replaced_len, ev.kept_len, ev.frag_len, prod.seq.len(), ev.forward_ok, ev.reverse_ok);
    (vector, insert, out)
}

fn gen_golden_gate(lib: &Library) -> (DnaDoc, DnaDoc, DnaDoc) {
    let o1 = "GCTT";
    let o2 = "ACGA";
    // acceptor pDemo4
    let mut b = Builder::new(0x3009);
    b.gap(60);
    let (s, e) = b.put(&lib.ori);
    let ori = (s, e);
    b.gap(36);
    let (s, e) = b.put(&lib.prom1);
    let prom1 = (s, e);
    b.gap(36);
    let (s, e) = b.put(&lib.marker);
    let marker = (s, e);
    b.gap(36);
    let (s, e) = b.put(&lib.term1);
    let term1 = (s, e);
    b.gap(40);
    let (s, e) = b.put(&lib.tag);
    let tag = (s, e);
    b.gap(60);
    let block1 = format!("GGTCTCA{o1}");
    let (a, _) = b.put(block1.as_bytes());
    b.gap(30);
    let (s, e) = b.put(&lib.stuffer);
    let stuffer = (s, e);
    b.gap(30);
    let block2 = format!("{o2}AGAGACC");
    let (b2, _) = b.put(block2.as_bytes());
    b.gap(40);
    b.finish_target(2400, true);
    let vseq = b.seq.clone();
    let t1 = a + 7;
    let t2 = b2;
    let mut v = circular(DnaDoc::new(0, "pDemo4 - Acceptor vector.dna", vseq.clone()));
    add_feat(&mut v, "GC ori", "rep_origin", ori.0, ori.1, 1, "#8ecae6", "synthetic origin of replication");
    add_feat(&mut v, "GC promoter P1", "promoter", prom1.0, prom1.1, 1, "#f4a261", "synthetic promoter");
    add_cds(&mut v, "GC marker", marker.0, marker.1, 1, "#f59e0b", "synthetic selection marker");
    add_feat(&mut v, "GC terminator T1", "terminator", term1.0, term1.1, 1, "#adb5bd", "synthetic terminator");
    add_feat(&mut v, "GC tag", "misc_feature", tag.0, tag.1, 1, "#457b9d", "synthetic sequence tag");
    add_feat(&mut v, "GC stuffer", "misc_feature", stuffer.0, stuffer.1, 1, "#b5838d", "synthetic stuffer cassette between two BsaI sites");
    let vector = finish(v, "pDemo4 - Acceptor vector.dna", Some("pDemo4"), "Golden Gate acceptor vector with a BsaI stuffer cassette (independently generated).", 9);
    check_bsai(&vector, 2, t1, o1, t2, o2);

    // insert: BsaI site + RepC + BsaI site
    let mut b = Builder::new(0x300a);
    b.gap(24);
    let ins1 = format!("GGTCTCA{o1}");
    let (q1, _) = b.put(ins1.as_bytes());
    b.gap(6);
    let (s, e) = b.put(&lib.rep[2]);
    let repc = (s, e);
    b.gap(18);
    let ins2 = format!("{o2}AGAGACC");
    let (q2, _) = b.put(ins2.as_bytes());
    b.gap(24);
    let iseq = b.seq.clone();
    let u1 = q1 + 7;
    let u2 = q2;
    let mut ins = DnaDoc::new(0, "RepC BsaI insert.dna", iseq);
    add_cds(&mut ins, "RepC", repc.0, repc.1, 1, "#ef4444", "synthetic reporter protein C");
    let insert = finish(ins, "RepC BsaI insert.dna", None, "Synthetic RepC insert flanked by BsaI sites (independently generated).", 10);
    check_bsai(&insert, 2, u1, o1, u2, o2);

    let ev = cloning::evaluate_golden_gate(&[&vector, &insert], "BsaI");
    assert!(ev.ok, "Golden Gate evaluation failed: {:?}", ev.messages);
    let prod = ev.product.expect("GG product");
    let mut out = circular(DnaDoc::new(0, "pDemo4-RepC.dna", prod.seq.clone()));
    out.features = prod.features.clone();
    out.primers = prod.primers.clone();
    let out = finish(out, "pDemo4-RepC.dna", None, "In-silico Golden Gate assembly of RepC into pDemo4 (generated).", 11);
    println!("GOLDEN_GATE product={} features={}", prod.seq.len(), prod.features.len());
    (vector, insert, out)
}

fn check_bsai(doc: &DnaDoc, n: usize, t1: usize, o1: &str, t2: usize, o2: &str) {
    let enz = enzymes::enzyme_by_name("BsaI").expect("BsaI enzyme");
    let hits = enzymes::find_sites(&doc.seq, enz, doc.is_circular());
    assert_eq!(hits.len(), n, "{}: expected {n} BsaI sites, found {}", doc.display_name(), hits.len());
    let h1 = hits.iter().find(|h| h.top_cut == t1 as i64).unwrap_or_else(|| panic!("{}: no BsaI cut at {t1}: {:?}", doc.display_name(), hits.iter().map(|h| (h.top_cut, &h.overhang)).collect::<Vec<_>>()));
    assert_eq!(h1.overhang, o1);
    let h2 = hits.iter().find(|h| h.top_cut == t2 as i64).unwrap_or_else(|| panic!("{}: no BsaI cut at {t2}: {:?}", doc.display_name(), hits.iter().map(|h| (h.top_cut, &h.overhang)).collect::<Vec<_>>()));
    assert_eq!(h2.overhang, o2);
}

fn gen_crispr_vector(lib: &Library) -> DnaDoc {
    for attempt in 0..200u64 {
        let mut b = Builder::new(0x3011 + attempt);
        b.gap(60);
        let (s, e) = b.put(&lib.ori);
        let ori = (s, e);
        b.gap(40);
        let (s, e) = b.put(&lib.marker);
        let marker = (s, e);
        b.gap(36);
        let (s, e) = b.put(&lib.prom1);
        let prom1 = (s, e);
        b.gap(30);
        let (s, e) = b.put(&lib.term1);
        let term1 = (s, e);
        b.gap(40);
        let (s, e) = b.put(&lib.tag);
        let tag = (s, e);
        b.gap(60);
        let (s, e) = b.put(&lib.enhancer);
        let enhancer = (s, e);
        b.finish_target(4500, true);
        let seq = b.seq.clone();
        let guides = crispr::find_guides(&seq, true, "NGG");
        let mut sorted = guides.clone();
        sorted.sort_by(|a, b| b.score.partial_cmp(&a.score).unwrap().then(a.start.cmp(&b.start)));
        let nags = crispr::find_guides(&seq, true, "NAG");
        let top = match sorted.first() {
            Some(g) => g,
            None => continue,
        };
        if top.strand != 1 || top.score < 60.0 {
            continue;
        }
        if !guides.iter().any(|g| g.strand < 0) || nags.len() == guides.len() {
            continue;
        }
        let mut d = circular(DnaDoc::new(0, "pDemo5 - CRISPR vector.dna", seq));
        add_feat(&mut d, "GC ori", "rep_origin", ori.0, ori.1, 1, "#8ecae6", "synthetic origin of replication");
        add_cds(&mut d, "GC marker", marker.0, marker.1, 1, "#f59e0b", "synthetic selection marker");
        add_feat(&mut d, "GC promoter P1", "promoter", prom1.0, prom1.1, 1, "#f4a261", "synthetic promoter");
        add_feat(&mut d, "GC terminator T1", "terminator", term1.0, term1.1, 1, "#adb5bd", "synthetic terminator");
        add_feat(&mut d, "GC tag", "misc_feature", tag.0, tag.1, 1, "#457b9d", "synthetic sequence tag");
        add_feat(&mut d, "GC enhancer", "enhancer", enhancer.0, enhancer.1, 1, "#e76f51", "synthetic enhancer");
        println!("CRISPR attempt={} guides_ngg={} guides_nag={} top_score={:.1} top_forward={}", attempt, guides.len(), nags.len(), top.score, top.is_forward());
        return finish(d, "pDemo5 - CRISPR vector.dna", Some("pDemo5"), "Demonstration vector for CRISPR guide design (independently generated).", 17);
    }
    panic!("no CRISPR vector seed gave a top forward guide");
}

fn gen_expression_vector(lib: &Library) -> DnaDoc {
    let mut b = Builder::new(0x3020);
    b.gap(70);
    let (s, e) = b.put(&lib.ori);
    let ori = (s, e);
    b.gap(36);
    let (s, e) = b.put(&lib.prom2);
    let prom2 = (s, e);
    b.gap(30);
    let (s, e) = b.put(&lib.rep[3]);
    let repd = (s, e);
    b.gap(28);
    let (s, e) = b.put(&lib.term2);
    let term2 = (s, e);
    b.gap(40);
    let (s, e) = b.put(&lib.marker);
    let marker = (s, e);
    b.gap(36);
    let (s, e) = b.put(&lib.prom1);
    let prom1 = (s, e);
    b.gap(32);
    let (s, e) = b.put(&lib.tag);
    let tag = (s, e);
    b.gap(40);
    let (s, e) = b.put(&lib.enhancer);
    let enhancer = (s, e);
    b.finish_target(5200, true);
    let mut d = circular(DnaDoc::new(0, "pDemo6 - Expression vector.dna", b.seq.clone()));
    add_feat(&mut d, "GC ori", "rep_origin", ori.0, ori.1, 1, "#8ecae6", "synthetic origin of replication");
    add_feat(&mut d, "GC promoter P2", "promoter", prom2.0, prom2.1, 1, "#f4a261", "synthetic promoter");
    add_cds(&mut d, "RepD", repd.0, repd.1, 1, "#a855f7", "synthetic reporter protein D");
    add_feat(&mut d, "GC terminator T2", "terminator", term2.0, term2.1, 1, "#adb5bd", "synthetic terminator");
    add_cds(&mut d, "GC marker", marker.0, marker.1, 1, "#f59e0b", "synthetic selection marker");
    add_feat(&mut d, "GC promoter P1", "promoter", prom1.0, prom1.1, 1, "#f4a261", "synthetic promoter");
    add_feat(&mut d, "GC tag", "misc_feature", tag.0, tag.1, 1, "#457b9d", "synthetic sequence tag");
    add_feat(&mut d, "GC enhancer", "enhancer", enhancer.0, enhancer.1, 1, "#e76f51", "synthetic enhancer");
    finish(d, "pDemo6 - Expression vector.dna", Some("pDemo6"), "Demonstration expression vector expressing RepD (independently generated).", 18)
}

fn gen_ssdna() -> DnaDoc {
    let seq = dna_avoid(&mut Rng::new(0x3021), 100);
    let mut d = DnaDoc::new(0, "ssDNA oligo.dna", seq);
    d.strandedness = Strandedness::Single;
    finish(d, "ssDNA oligo.dna", None, "Single-stranded synthetic oligonucleotide (independently generated).", 19)
}

// ---------------------------------------------------------------------------
// SCF traces
// ---------------------------------------------------------------------------

/// Write a delta-encoded SCF 3.0 trace for the given base calls.
fn scf_file(bases: &[u8], spacing: usize, rng: &mut Rng) -> Vec<u8> {
    let spacing = spacing.max(9);
    let nb = bases.len();
    let mut peaks = Vec::with_capacity(nb);
    for i in 0..nb {
        let jitter = (i % 5) as i64 - 2;
        let pk = (2 * spacing + i * spacing) as i64 + jitter;
        peaks.push(pk.max(1) as usize);
    }
    let samples = peaks[nb - 1] + 2 * spacing + 12;
    let mut ch = vec![vec![0f32; samples]; 4];
    for v in ch.iter_mut() {
        for x in v.iter_mut() {
            *x = (rng.below(60)) as f32;
        }
    }
    for (i, &b) in bases.iter().enumerate() {
        let k = match b {
            b'A' => 0,
            b'C' => 1,
            b'G' => 2,
            _ => 3,
        };
        let pk = peaks[i] as i64;
        let amp = 620.0 + rng.below(300) as f32;
        for d in -7i64..=7 {
            let x = pk + d;
            if x < 0 || x >= samples as i64 {
                continue;
            }
            let g = (-0.5 * (d as f32 / 1.9).powi(2)).exp();
            ch[k][x as usize] += amp * g;
        }
        // small cross-talk into the other channels
        for kk in 0..4 {
            if kk != k {
                ch[kk][pk as usize] += (rng.below(40)) as f32;
            }
        }
    }
    let mut words: Vec<u8> = Vec::with_capacity(4 * samples * 2);
    for k in 0..4 {
        let mut prev = 0i32;
        for x in 0..samples {
            let v = ch[k][x].round().clamp(0.0, 3000.0) as i32;
            let d = (v - prev).clamp(-32000, 32000) as i16;
            prev += d as i32;
            words.extend_from_slice(&d.to_be_bytes());
        }
    }
    let samples_off = 128usize;
    let bases_off = samples_off + words.len();
    let mut out = Vec::new();
    out.extend_from_slice(b".scf");
    out.extend_from_slice(&(samples as u32).to_be_bytes());
    out.extend_from_slice(&(samples_off as u32).to_be_bytes());
    out.extend_from_slice(&(nb as u32).to_be_bytes());
    out.extend_from_slice(&0u32.to_be_bytes()); // clipped left
    out.extend_from_slice(&0u32.to_be_bytes()); // clipped right
    out.extend_from_slice(&(bases_off as u32).to_be_bytes());
    out.extend_from_slice(&0u32.to_be_bytes()); // comments offset
    out.extend_from_slice(&0u32.to_be_bytes()); // comments size
    out.extend_from_slice(b"3.00");
    out.resize(128, 0);
    out.extend_from_slice(&words);
    for &p in &peaks {
        out.extend_from_slice(&(p as u32).to_be_bytes());
    }
    for &p in &peaks {
        out.extend_from_slice(&(p as u32).to_be_bytes());
    }
    out.extend_from_slice(bases);
    out
}

fn substitute(seq: &[u8], positions: &[usize], rng: &mut Rng) -> Vec<u8> {
    let mut v = seq.to_vec();
    for &p in positions {
        let cur = v[p];
        loop {
            let alt = b"ACGT"[rng.below(4)];
            if alt != cur {
                v[p] = alt;
                break;
            }
        }
    }
    v
}

fn gen_traces(lib: &Library) -> Vec<(String, Vec<u8>, Vec<u8>, String)> {
    // (filename, scf bytes, called bases, description)
    let mut out = Vec::new();
    // --- two reads of a 756-bp demonstration locus ---
    let locus = dna_avoid(&mut Rng::new(0x4001), 756);
    let fwd = substitute(&locus[0..724], &[640, 655, 700], &mut Rng::new(0x4002));
    let rev_core = sequtil::revcomp(&locus[56..756]);
    let rev = substitute(&rev_core, &[5, 300], &mut Rng::new(0x4003));
    // check the assembly result before writing
    let reads = [
        assemble::Read { name: "demo fwd read.scf".to_string(), seq: fwd.clone() },
        assemble::Read { name: "demo rev read.scf".to_string(), seq: rev.clone() },
    ];
    let res = assemble::assemble(&reads, assemble::AssembleOptions::default());
    assert_eq!(res.contigs.len(), 1, "assembly should give one contig");
    let c = &res.contigs[0];
    assert_eq!(c.len(), 756, "contig length");
    assert_eq!(c.read_count(), 2);
    assert_eq!(c.joins.len(), 1);
    assert!(c.members.iter().any(|m| m.reversed));
    assert!(c.mismatches > 0);
    println!(
        "ASSEMBLY contig={} overlap={} identity={:.1} mismatches={}",
        c.len(),
        c.joins[0].overlap,
        c.joins[0].identity_percent(),
        c.mismatches
    );
    out.push(("demo fwd read.scf".to_string(), scf_file(&fwd, 13, &mut Rng::new(0x4101)), fwd.clone(), "Synthetic forward Sanger read of the demo locus (generated chromatogram).".to_string()));
    out.push(("demo rev read.scf".to_string(), scf_file(&rev, 13, &mut Rng::new(0x4102)), rev.clone(), "Synthetic reverse Sanger read of the demo locus (generated chromatogram).".to_string()));
    let _ = locus;

    // --- read/reference pairs ---
    let mut reference_parts = Builder::new(0x4004);
    reference_parts.gap(80);
    let (s, e) = reference_parts.put(&lib.ori.clone());
    let r_ori = (s, e);
    reference_parts.gap(60);
    let (s, e) = reference_parts.put(&lib.prom1.clone());
    let r_prom = (s, e);
    reference_parts.gap(50);
    let seg = dna_avoid(&mut Rng::new(0x4005), 867);
    let (seg_s, seg_e) = reference_parts.put(&seg);
    reference_parts.gap(60);
    let (s, e) = reference_parts.put(&lib.marker.clone());
    let r_marker = (s, e);
    reference_parts.gap(50);
    let (s, e) = reference_parts.put(&lib.tag.clone());
    let r_tag = (s, e);
    reference_parts.finish_target(2400, true);
    let mut refdoc = circular(DnaDoc::new(0, "demo reference.dna", reference_parts.seq.clone()));
    add_feat(&mut refdoc, "GC ori", "rep_origin", r_ori.0, r_ori.1, 1, "#8ecae6", "synthetic origin of replication");
    add_feat(&mut refdoc, "GC promoter P1", "promoter", r_prom.0, r_prom.1, 1, "#f4a261", "synthetic promoter");
    add_feat(&mut refdoc, "demo locus", "misc_feature", seg_s, seg_e, 1, "#3b82f6", "synthetic locus covered by the demo sequencing reads");
    add_cds(&mut refdoc, "GC marker", r_marker.0, r_marker.1, 1, "#f59e0b", "synthetic selection marker");
    add_feat(&mut refdoc, "GC tag", "misc_feature", r_tag.0, r_tag.1, 1, "#457b9d", "synthetic sequence tag");
    let refdoc = finish(refdoc, "demo reference.dna", Some("demo reference"), "Reference plasmid for the synthetic demo sequencing reads (independently generated).", 24);
    let read_f = substitute(&seg, &[40, 150, 311, 500, 642, 790], &mut Rng::new(0x4006));
    let read_r = substitute(&sequtil::revcomp(&seg[20..860]), &[30, 240, 410, 600, 760], &mut Rng::new(0x4007));
    println!("TRACE read_F first10={} len={}", String::from_utf8_lossy(&read_f[..10]), read_f.len());
    println!("TRACE read_R first10={} len={}", String::from_utf8_lossy(&read_r[..10]), read_r.len());
    out.push(("demo_F.scf".to_string(), scf_file(&read_f, 12, &mut Rng::new(0x4103)), read_f.clone(), "Synthetic forward read through the demo locus (generated chromatogram).".to_string()));
    out.push(("demo_R.scf".to_string(), scf_file(&read_r, 12, &mut Rng::new(0x4104)), read_r.clone(), "Synthetic reverse read through the demo locus (generated chromatogram).".to_string()));
    out.push(("demo reference.dna".to_string(), io_dna::write_dna(&refdoc), refdoc.seq.clone(), "reference".to_string()));
    out
}

// ---------------------------------------------------------------------------
// Gateway constructs
// ---------------------------------------------------------------------------

fn p_template(number: u8, mid: &str) -> &'static str {
    gateway::SITE_TEMPLATES
        .iter()
        .find(|t| t.kind == gateway::SiteKind::P && t.number == number && t.seq.len() == 232 && t.seq.contains(mid))
        .map(|t| t.seq)
        .expect("attP template")
}

fn r_template(number: u8) -> &'static str {
    gateway::SITE_TEMPLATES
        .iter()
        .find(|t| t.kind == gateway::SiteKind::R && t.number == number && (number != 1 || t.seq.len() == 125))
        .map(|t| t.seq)
        .expect("attR template")
}

fn b_template(number: u8) -> &'static str {
    gateway::SITE_TEMPLATES
        .iter()
        .find(|t| t.kind == gateway::SiteKind::B && t.number == number && t.seq.len() == 25)
        .map(|t| t.seq)
        .expect("attB template")
}

fn gen_gateway(lib: &Library) -> (DnaDoc, DnaDoc, DnaDoc, DnaDoc) {
    let p1 = p_template(1, "TTTGTACAAAAAAGCTGAACGAG");
    let p2 = p_template(2, "TTTGTACAAGAAAGCTGAACGAG");
    let r1 = r_template(1);
    let r2 = r_template(2);
    let b1 = b_template(1);
    let b2 = b_template(2);

    // donor vector pDemo7
    let mut b = Builder::new(0x5001);
    b.gap(100);
    let (s, e) = b.put(&lib.ori);
    let d_ori = (s, e);
    b.gap(60);
    let (s, e) = b.put(p1.as_bytes());
    let d_p1 = (s, e);
    b.gap(40);
    let (s, e) = b.put(&lib.stuffer);
    let d_stuffer = (s, e);
    b.gap(40);
    let (s, e) = b.put_rev(p2.as_bytes());
    let d_p2 = (s, e);
    b.gap(60);
    let (s, e) = b.put(&lib.marker);
    let d_marker = (s, e);
    b.gap(50);
    let (s, e) = b.put(&lib.tag);
    let d_tag = (s, e);
    b.finish_target(3200, true);
    let mut donor = circular(DnaDoc::new(0, "pDemo7 - Donor vector.dna", b.seq.clone()));
    add_feat(&mut donor, "GC ori", "rep_origin", d_ori.0, d_ori.1, 1, "#8ecae6", "synthetic origin of replication");
    add_feat(&mut donor, "attP1", "protein_bind", d_p1.0, d_p1.1, 1, "#31849b", "recombination site");
    add_feat(&mut donor, "GC stuffer", "misc_feature", d_stuffer.0, d_stuffer.1, 1, "#b5838d", "synthetic stuffer cassette");
    add_feat(&mut donor, "attP2", "protein_bind", d_p2.0, d_p2.1, 2, "#31849b", "recombination site");
    add_cds(&mut donor, "GC marker", d_marker.0, d_marker.1, 1, "#f59e0b", "synthetic selection marker");
    add_feat(&mut donor, "GC tag", "misc_feature", d_tag.0, d_tag.1, 1, "#457b9d", "synthetic sequence tag");
    let donor = finish(donor, "pDemo7 - Donor vector.dna", Some("pDemo7"), "Gateway demonstration donor vector with attP1/attP2 and a synthetic stuffer cassette (independently generated).", 26);

    // destination vector pDemo8
    let mut b = Builder::new(0x5002);
    b.gap(90);
    let (s, e) = b.put(&lib.ori);
    let e_ori = (s, e);
    b.gap(40);
    let (s, e) = b.put(r1.as_bytes());
    let e_r1 = (s, e);
    b.gap(36);
    let (s, e) = b.put(&lib.stuffer);
    let e_stuffer = (s, e);
    b.gap(36);
    let (s, e) = b.put_rev(r2.as_bytes());
    let e_r2 = (s, e);
    b.gap(50);
    let (s, e) = b.put(&lib.marker);
    let e_marker = (s, e);
    b.gap(40);
    let (s, e) = b.put(&lib.tag);
    let e_tag = (s, e);
    b.finish_target(2800, true);
    let mut dest = circular(DnaDoc::new(0, "pDemo8 - Destination vector.dna", b.seq.clone()));
    add_feat(&mut dest, "GC ori", "rep_origin", e_ori.0, e_ori.1, 1, "#8ecae6", "synthetic origin of replication");
    add_feat(&mut dest, "attR1", "protein_bind", e_r1.0, e_r1.1, 1, "#31849b", "recombination site");
    add_feat(&mut dest, "GC stuffer", "misc_feature", e_stuffer.0, e_stuffer.1, 1, "#b5838d", "synthetic stuffer cassette");
    add_feat(&mut dest, "attR2", "protein_bind", e_r2.0, e_r2.1, 2, "#31849b", "recombination site");
    add_cds(&mut dest, "GC marker", e_marker.0, e_marker.1, 1, "#f59e0b", "synthetic selection marker");
    add_feat(&mut dest, "GC tag", "misc_feature", e_tag.0, e_tag.1, 1, "#457b9d", "synthetic sequence tag");
    let dest = finish(dest, "pDemo8 - Destination vector.dna", Some("pDemo8"), "Gateway demonstration destination vector with attR1/attR2 and a synthetic stuffer cassette (independently generated).", 27);

    let donor_sites = gateway::find_sites(&donor.seq, true);
    let dnames: Vec<String> = donor_sites.iter().map(|h| format!("{}{}", h.name(), if h.strand < 0 { "-" } else { "+" })).collect();
    assert_eq!(dnames, vec!["attP1+".to_string(), "attP2-".to_string()], "donor sites: {:?}", dnames);
    let dest_sites = gateway::find_sites(&dest.seq, true);
    let enames: Vec<String> = dest_sites.iter().map(|h| format!("{}{}", h.name(), if h.strand < 0 { "-" } else { "+" })).collect();
    assert_eq!(enames, vec!["attR1+".to_string(), "attR2-".to_string()], "destination sites: {:?}", enames);

    // attB PCR product (GenBank, linear)
    let mut gseq = Vec::new();
    gseq.extend_from_slice(b1.as_bytes());
    gseq.extend_from_slice(&lib.rep[0]);
    gseq.extend_from_slice(&sequtil::revcomp(b2.as_bytes()));
    let mut gb = DnaDoc::new(0, "RepA attB PCR.gb", gseq.clone());
    add_feat(&mut gb, "attB1", "protein_bind", 0, b1.len(), 1, "#31849b", "recombination site");
    add_cds(&mut gb, "RepA", b1.len(), b1.len() + lib.rep[0].len(), 1, "#22c55e", "synthetic reporter protein A");
    add_feat(&mut gb, "attB2", "protein_bind", b1.len() + lib.rep[0].len(), gseq.len(), 2, "#31849b", "recombination site");
    let gb_doc = finish(gb, "RepA attB PCR.gb", None, "attB-flanked RepA amplicon (independently generated).", 25);
    let gb_text = io_seq::write_genbank(&gb_doc);
    let gb_rt = io_seq::read_any(gb_text.as_bytes(), "RepA attB PCR.gb").expect("generated GenBank parses");
    let rt_names: Vec<&str> = gb_rt.features.iter().map(|f| f.name.as_str()).collect();
    assert!(rt_names.contains(&"attB1") && rt_names.contains(&"attB2") && rt_names.contains(&"RepA"), "gb features after roundtrip: {:?}", rt_names);
    let gb_sites = gateway::find_sites(&gb_rt.seq, false);
    let bnames: Vec<String> = gb_sites.iter().map(|h| format!("{}{}", h.name(), if h.strand < 0 { "-" } else { "+" })).collect();
    assert_eq!(bnames, vec!["attB1+".to_string(), "attB2-".to_string()], "insert sites: {:?}", bnames);

    // BP reaction: donor + attB amplicon -> entry clone
    let ev = gateway::evaluate(gateway::Reaction::Bp, &donor, &gb_rt);
    assert!(ev.ok, "BP failed: {:?}", ev.messages);
    let bp = ev.product.expect("BP product");
    let mut entry = if bp.circular { circular(DnaDoc::new(0, "entry.dna", bp.seq.clone())) } else { DnaDoc::new(0, "entry.dna", bp.seq.clone()) };
    entry.features = bp.features.clone();
    let entry = finish(entry, "entry.dna", Some("pDemo7-RepA"), "BP entry clone (generated in silico).", 28);
    let en: Vec<&str> = entry.features.iter().map(|f| f.name.as_str()).collect();
    println!("GATEWAY BP len={} byproducts={:?} layout={:?} features={:?}", bp.seq.len(), bp.byproducts, bp.layout.iter().map(|b| b.0).collect::<Vec<_>>(), en);
    // LR reaction: destination + entry clone -> expression clone
    let ev2 = gateway::evaluate(gateway::Reaction::Lr, &dest, &entry);
    assert!(ev2.ok, "LR failed: {:?}", ev2.messages);
    let lr = ev2.product.expect("LR product");
    println!("GATEWAY LR len={} byproducts={:?} features={:?}", lr.seq.len(), lr.byproducts, lr.features.iter().map(|f| f.name.as_str()).collect::<Vec<_>>());
    let bp_len = bp.seq.len();
    let bp_byp = bp.byproducts.clone();
    let bp_layout: Vec<u8> = bp.layout.iter().map(|b| b.0).collect();
    let lr_len = lr.seq.len();
    let lr_byp = lr.byproducts.clone();
    let _ = (bp_len, bp_byp, bp_layout, lr_len, lr_byp);
    // The donor origin is kept by the entry clone.
    assert_eq!(&entry.seq[..60], &donor.seq[..60], "entry clone keeps the donor origin");
    let _ = donor;
    (donor, dest, gb_doc, entry)
}

// ---------------------------------------------------------------------------
// Main
// ---------------------------------------------------------------------------

fn write_file(root: &Path, rel: &str, bytes: &[u8]) {
    let p = root.join(rel);
    if let Some(parent) = p.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    fs::write(&p, bytes).unwrap();
}

fn emit(outputs: &mut Vec<(String, Vec<u8>)>, rel: &str, bytes: &[u8]) {
    outputs.push((rel.to_string(), bytes.to_vec()));
}

fn main() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("assets");
    let mut outputs: Vec<(String, Vec<u8>)> = Vec::new();
    let lib = Library::new();

    let f1 = "1. Annotation basics";
    let f2a = "2. Experiment design/PCR";
    let f2b = "2. Experiment design/Restriction cloning";
    let f2c = "2. Experiment design/Golden Gate";
    let f3a = "3. Sequence library/Reporter genes";
    let f3b = "3. Sequence library/Vectors";
    let f3c = "3. Sequence library/Traces";
    let f4 = "4. Gateway cloning";

    // library part table
    write_file(&root, "common_features.tsv", lib.tsv().as_bytes());

    // 1. annotation basics
    let hero = gen_hero(&lib);
    println!("HERO len={} features={} primers={}", hero.len(), hero.features.len(), hero.primers.len());
    for f in &hero.features {
        println!("  HERO_FEAT {} {} {:?} dir={}", f.name, f.ftype, f.span(), f.directionality);
    }
    for p in &hero.primers {
        println!("  HERO_PRIMER {} {} bindings={:?}", p.name, p.sequence, p.bindings.iter().map(|b| (b.start, b.end, b.bound_strand)).collect::<Vec<_>>());
    }
    let first20 = String::from_utf8_lossy(&hero.seq[..20]).to_string();
    println!("  HERO first20={} gc={:.1}", first20, hero.gc_percent());
    let sel = &hero.seq[530..569];
    let bind = compute_primer_bindings(&rc_str(sel), &hero.seq, true);
    println!("  HERO rc(530..569) bindings={:?}", bind.iter().map(|b| (b.start, b.end, b.bound_strand)).collect::<Vec<_>>());
    emit(&mut outputs, &format!("{f1}/pDemo1 - Reporter plasmid.dna"), &io_dna::write_dna(&hero));

    let ann = gen_annotated_vector(&lib);
    println!("ANNOTATED len={} features={}", ann.len(), ann.features.len());
    for f in &ann.features {
        println!("  ANN_FEAT {} {} {:?} dir={}", f.name, f.ftype, f.span(), f.directionality);
    }
    emit(&mut outputs, &format!("{f1}/pDemo2 - Annotated vector.dna"), &io_dna::write_dna(&ann));
    let unann = gen_unannotated_vector(&lib, &ann);
    emit(&mut outputs, &format!("{f1}/pDemo2 - Unannotated vector.dna"), &io_dna::write_dna(&unann));
    let dets = genecraft::features_db::detect_common_features(&unann.seq, true, 0.90);
    println!("  UNANN detections({})={:?}", dets.len(), dets.iter().map(|d| (d.name.clone(), d.start, d.end, d.reverse)).collect::<Vec<_>>());

    // 2a PCR
    let (tmpl, amp) = gen_pcr(&lib);
    println!("PCR template={} product={} product_features={:?}", tmpl.len(), amp.len(), amp.features.iter().map(|f| (f.name.clone(), f.span(), f.directionality)).collect::<Vec<_>>());
    println!("  PCR fwd={} rev={}", tmpl.primers[0].sequence, tmpl.primers[1].sequence);
    emit(&mut outputs, &format!("{f2a}/RepA gene.dna"), &io_dna::write_dna(&tmpl));
    emit(&mut outputs, &format!("{f2a}/RepA amplified.dna"), &io_dna::write_dna(&amp));

    // 2b restriction cloning
    let (v3, ins_b, prod_b) = gen_cloning(&lib);
    println!("CLONING vector={} insert={} product={} product_features={:?}", v3.len(), ins_b.len(), prod_b.len(), prod_b.features.iter().map(|f| (f.name.clone(), f.span(), f.directionality)).collect::<Vec<_>>());
    emit(&mut outputs, &format!("{f2b}/pDemo3 - Cloning vector.dna"), &io_dna::write_dna(&v3));
    emit(&mut outputs, &format!("{f2b}/RepB SalI-KpnI insert.dna"), &io_dna::write_dna(&ins_b));
    emit(&mut outputs, &format!("{f2b}/pDemo3-RepB.dna"), &io_dna::write_dna(&prod_b));

    // 2c Golden Gate
    let (v4, ins_c, prod_c) = gen_golden_gate(&lib);
    println!("GG vector={} insert={} product={} product_features={:?}", v4.len(), ins_c.len(), prod_c.len(), prod_c.features.iter().map(|f| (f.name.clone(), f.span(), f.directionality)).collect::<Vec<_>>());
    emit(&mut outputs, &format!("{f2c}/pDemo4 - Acceptor vector.dna"), &io_dna::write_dna(&v4));
    emit(&mut outputs, &format!("{f2c}/RepC BsaI insert.dna"), &io_dna::write_dna(&ins_c));
    emit(&mut outputs, &format!("{f2c}/pDemo4-RepC.dna"), &io_dna::write_dna(&prod_c));

    // 3a reporter genes
    for idx in 0..5 {
        let g = gen_rep_gene(&lib, idx, 12 + idx as u32);
        let tr = g.features[0].translation().unwrap_or_default();
        println!(
            "REP{} len={} prot_len={} mw={:.0} gc={:.1} prefix={}",
            ['A', 'B', 'C', 'D', 'E'][idx],
            g.len(),
            tr.len(),
            sequtil::protein_mw(&tr),
            g.gc_percent(),
            &tr[..tr.len().min(12)]
        );
        emit(&mut outputs, &format!("samples/{f3a}/Rep{}.dna", ['A', 'B', 'C', 'D', 'E'][idx]), &io_dna::write_dna(&g));
    }
    println!("REP_A_PROT first12={} revtrans_ecoli_first12={}", &REP_A_PROT[..12], {
        let r = revtrans::reverse_translate(REP_A_PROT, revtrans::BackTable::Ecoli, None).unwrap();
        String::from_utf8_lossy(&r.dna[..12]).to_string()
    });

    // 3b vectors
    let crispr_vec = gen_crispr_vector(&lib);
    emit(&mut outputs, &format!("{f3b}/pDemo5 - CRISPR vector.dna"), &io_dna::write_dna(&crispr_vec));
    let expr_vec = gen_expression_vector(&lib);
    emit(&mut outputs, &format!("{f3b}/pDemo6 - Expression vector.dna"), &io_dna::write_dna(&expr_vec));
    let ss = gen_ssdna();
    emit(&mut outputs, &format!("{f3b}/ssDNA oligo.dna"), &io_dna::write_dna(&ss));

    // 3c traces
    let traces = gen_traces(&lib);
    for (fname, scf, _bases, desc) in &traces {
        if fname.ends_with(".scf") {
            let t = genecraft::trace::parse_scf(scf).unwrap_or_else(|e| panic!("{fname}: {e}"));
            assert!(t.delta_encoded, "{fname}: expected delta encoding");
            assert_eq!(t.clipped_left, 0);
            assert_eq!(t.clipped_right, 0);
            println!("  TRACE {fname} samples={} bases={} first8={} first10={} spacing={:.1} desc_len={}", t.samples, t.len(), &t.sequence_string()[..8], &t.sequence_string()[..10.min(t.len())], t.avg_spacing(), desc.len());
            emit(&mut outputs, &format!("samples/{f3c}/{fname}"), scf);
        }
    }
    for (fname, bytes, _seq, _desc) in &traces {
        if fname.ends_with(".dna") {
            emit(&mut outputs, &format!("samples/{f3c}/{fname}"), bytes);
        }
    }

    // 4. Gateway
    let (donor, dest, gb_doc, entry) = gen_gateway(&lib);
    emit(&mut outputs, &format!("samples/{f4}/RepA attB PCR.gb"), io_seq::write_genbank(&gb_doc).as_bytes());
    emit(&mut outputs, &format!("{f4}/pDemo7 - Donor vector.dna"), &io_dna::write_dna(&donor));
    emit(&mut outputs, &format!("{f4}/pDemo8 - Destination vector.dna"), &io_dna::write_dna(&dest));
    println!("GATEWAY donor={} dest={} insert_gb={} entry={} entry_name={}", donor.len(), dest.len(), gb_doc.len(), entry.len(), entry.display_name());

    // stage and swap so a failed run never leaves a half-written sample directory
    let stage = root.join("samples.next");
    if stage.exists() {
        fs::remove_dir_all(&stage).unwrap();
    }
    for (rel, bytes) in &outputs {
        let rel = rel.strip_prefix("samples/").unwrap_or(rel);
        write_file(&stage, rel, bytes);
    }
    let samples = root.join("samples");
    if samples.exists() {
        fs::remove_dir_all(&samples).unwrap();
    }
    fs::rename(&stage, &samples).unwrap();
    println!("WROTE {} sample files", outputs.len());
}
