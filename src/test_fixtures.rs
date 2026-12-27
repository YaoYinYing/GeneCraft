//! Shared fixtures for the test-suite.
//!
//! GeneCraft ships no bundled sample documents. The tests open real files from the pinned
//! `third_party/biosamples` collection (through [`crate::biosamples::fixture_doc`]) and, where a
//! test needs a purpose-built construct (a Golden Gate acceptor, an insert flanked by
//! restriction sites, a Gateway donor …), assemble it from those sequences plus deterministic
//! synthetic filler. Everything here is test support only.

use crate::biosamples;
use crate::gateway::{self, SiteKind};
use crate::model::*;
use crate::sequtil;

/// pBAD30: 4923 bp circular plasmid with the araC regulatory gene and a multiple cloning site
/// (unique KpnI, SalI, EcoRI, BamHI, HindIII … sites).
pub const PBAD30: &str = "genbank/pBAD30.gb";
/// Addgene plasmid 11664: 8596 bp linear mammalian expression vector (DsRed, CmR, AmpR …).
pub const ADDGENE: &str = "genbank/addgene-plasmid-11664-sequence-180430.gbk";

/// The pBAD30 plasmid as a fresh document.
pub fn pbad30() -> DnaDoc {
    biosamples::fixture_doc(PBAD30, 1)
}

/// The addgene plasmid 11664 as a fresh document.
pub fn addgene() -> DnaDoc {
    biosamples::fixture_doc(ADDGENE, 1)
}

/// The same sequence without any feature annotations.
pub fn unannotated(doc: &DnaDoc) -> DnaDoc {
    let mut d = doc.clone();
    d.features.clear();
    d.primers.clear();
    d
}

// ---------------------------------------------------------------------------
// Deterministic filler DNA
// ---------------------------------------------------------------------------

struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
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

/// Restriction and type IIS motifs kept out of the synthetic filler so the only sites in a
/// fixture are the ones placed there on purpose.
const AVOID: &[&str] = &[
    "GAATTC", "GGATCC", "AAGCTT", "GTCGAC", "GGTACC", "TCTAGA", "CTGCAG", "CCCGGG", "CTCGAG", "ACTAGT", "CCTAGG", "AGATCT", "GATATC", "ACGCGT", "GCTAGC", "ACCGGT",
    "CATATG", "CCATGG", "GAGCTC", "GCGGCCGC", "GGTCTC", "GAGACC", "CGTCTC", "GAGACG", "GAAGAC", "GTCTTC", "GCTCTTC", "GAAGAGC",
];

fn dna_avoid(rng: &mut Rng, len: usize) -> Vec<u8> {
    let mut out: Vec<u8> = Vec::with_capacity(len + 8);
    while out.len() < len {
        let b = b"ACGT"[rng.below(4)];
        out.push(b);
        let hit = AVOID.iter().any(|m| {
            let mb = m.as_bytes();
            out.len() >= mb.len() && out[out.len() - mb.len()..].eq_ignore_ascii_case(mb)
        });
        if hit {
            out.pop();
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Gene fragments taken from the addgene plasmid
// ---------------------------------------------------------------------------

/// 0-based half-open span of a feature's location in the addgene plasmid.
const CMR_SPAN: (usize, usize) = (1825, 2485); // CDS 1826..2485, chloramphenicol acetyltransferase
const DSRED_SPAN: (usize, usize) = (525, 1203); // CDS 526..1203, DsRed-Express
const WPRE_SPAN: (usize, usize) = (2759, 3348); // misc_feature 2760..3348, WPRE

/// The CmR (chloramphenicol acetyltransferase) CDS as a linear 660 bp document.
pub fn cmr_gene() -> DnaDoc {
    let add = addgene();
    let seq = add.seq[CMR_SPAN.0..CMR_SPAN.1].to_vec();
    let mut d = DnaDoc::new(1, "CmR gene.dna", seq);
    d.topology = Topology::Linear;
    let mut f = Feature::new(0, "CmR", "CDS", 0, d.seq.len(), 1, "#22c55e");
    f.set_qualifier("note", "chloramphenicol acetyltransferase (addgene plasmid 11664)");
    d.add_feature(f);
    d.recompute_all_bindings();
    d
}

/// A close DNA homolog of [`cmr_gene`]: every fourth codon carries a synonymous third-base
/// change (same protein, ~80% DNA identity).
pub fn cmr_variant() -> DnaDoc {
    let mut d = cmr_gene();
    d.filename = "CmR variant.dna".to_string();
    let codons = d.seq.len() / 3;
    for c in (0..codons.saturating_sub(1)).step_by(4) {
        let i = c * 3 + 2;
        let first_two = [d.seq[i - 2], d.seq[i - 1]];
        // TA* / TG* codons can turn into a stop with a third-base change: leave them alone
        if first_two.eq_ignore_ascii_case(b"TA") || first_two.eq_ignore_ascii_case(b"TG") {
            continue;
        }
        let alts: &[u8] = match d.seq[i] {
            b'A' => b"CG",
            b'C' => b"AG",
            b'G' => b"AT",
            _ => b"CG",
        };
        d.seq[i] = alts[c % alts.len()];
    }
    d.recompute_all_bindings();
    d
}

/// The DsRed-Express CDS as a linear 678 bp document.
pub fn dsred_gene() -> DnaDoc {
    let add = addgene();
    let seq = add.seq[DSRED_SPAN.0..DSRED_SPAN.1].to_vec();
    let mut d = DnaDoc::new(3, "DsRed gene.dna", seq);
    d.topology = Topology::Linear;
    let mut f = Feature::new(0, "DsRed", "CDS", 0, d.seq.len(), 1, "#ef4444");
    f.set_qualifier("note", "DsRed-Express (addgene plasmid 11664)");
    d.add_feature(f);
    d.recompute_all_bindings();
    d
}

/// A circular 3.9 kb plasmid free of BsaI sites for mutagenesis designs: an addgene backbone
/// segment, the pBAD30 araC gene on the bottom strand, the addgene CmR CDS and the DsRed CDS.
pub fn mutagenesis_plasmid() -> DnaDoc {
    let add = addgene();
    let pbad = pbad30();
    let mut rng = Rng::new(0x4001);
    let mut seq = add.seq[5025..6700].to_vec();
    seq.extend_from_slice(&dna_avoid(&mut rng, 30));
    let arac = pbad.seq[1081..1960].to_vec();
    let arac_span = (seq.len(), seq.len() + arac.len());
    seq.extend_from_slice(&arac);
    seq.extend_from_slice(&dna_avoid(&mut rng, 30));
    let cmr = add.seq[CMR_SPAN.0..CMR_SPAN.1].to_vec();
    let cmr_span = (seq.len(), seq.len() + cmr.len());
    seq.extend_from_slice(&cmr);
    seq.extend_from_slice(&dna_avoid(&mut rng, 40));
    let dsred = add.seq[DSRED_SPAN.0..DSRED_SPAN.1].to_vec();
    let dsred_span = (seq.len(), seq.len() + dsred.len());
    seq.extend_from_slice(&dsred);
    let mut d = DnaDoc::new(1, "pMut - araC plasmid.dna", seq);
    d.topology = Topology::Circular;
    add_note_feature(&mut d, "araC", "CDS", arac_span, 2, "#22c55e", "araC regulator of the arabinose BAD promoter (pBAD30)");
    add_note_feature(&mut d, "CmR", "CDS", cmr_span, 1, "#f59e0b", "chloramphenicol acetyltransferase (addgene plasmid 11664)");
    add_note_feature(&mut d, "DsRed", "CDS", dsred_span, 1, "#ef4444", "DsRed-Express (addgene plasmid 11664)");
    d.recompute_all_bindings();
    d
}

// ---------------------------------------------------------------------------
// PCR
// ---------------------------------------------------------------------------

const PCR_TAIL_F: &[u8] = b"CATGACGTCTAG";
const PCR_TAIL_R: &[u8] = b"TGCAGTCAGCTT";

/// The CmR CDS as a linear PCR template with a forward and a reverse primer already attached
/// (each with a 12 nt 5' tail).
pub fn pcr_template() -> DnaDoc {
    let mut d = cmr_gene();
    d.filename = "CmR PCR template.dna".to_string();
    let gene = d.seq.clone();
    let mut fwd = PCR_TAIL_F.to_vec();
    fwd.extend_from_slice(&gene[..20]);
    let mut rev = PCR_TAIL_R.to_vec();
    rev.extend_from_slice(&sequtil::revcomp(&gene[gene.len() - 20..]));
    let mut pf = Primer::new(0, "CmR_FOR", &String::from_utf8_lossy(&fwd));
    pf.description = "forward primer for the CmR amplicon".to_string();
    let mut pr = Primer::new(0, "CmR_REV", &String::from_utf8_lossy(&rev));
    pr.description = "reverse primer for the CmR amplicon".to_string();
    d.add_primer(pf);
    d.add_primer(pr);
    d.recompute_all_bindings();
    d
}

/// The CmR gene with a forward and a reverse 22-nt primer that each bind the template exactly
/// once (100..122 and the reverse complement of 400..422).
pub fn primer_template() -> DnaDoc {
    let gene = cmr_gene();
    let mut doc = gene.clone();
    doc.filename = "CmR gene.dna".to_string();
    let fwd = String::from_utf8(gene.seq[100..122].to_vec()).unwrap();
    let rev = String::from_utf8(sequtil::revcomp(&gene.seq[400..422])).unwrap();
    let mut p1 = Primer::new(0, "CmR_FOR", &fwd);
    p1.description = "forward primer".to_string();
    let mut p2 = Primer::new(0, "CmR_REV", &rev);
    p2.description = "reverse primer".to_string();
    doc.add_primer(p1);
    doc.add_primer(p2);
    doc.recompute_all_bindings();
    doc
}

/// Top strand of the amplicon [`pcr_template`] produces: both tails plus the whole gene.
pub fn pcr_product_seq(tmpl: &DnaDoc) -> Vec<u8> {
    let mut out = PCR_TAIL_F.to_vec();
    out.extend_from_slice(&tmpl.seq);
    out.extend_from_slice(&sequtil::revcomp(PCR_TAIL_R));
    out
}

// ---------------------------------------------------------------------------
// Restriction cloning
// ---------------------------------------------------------------------------

/// A restriction-cloning pair: pBAD30 itself (unique KpnI and SalI sites in its multiple
/// cloning site) as the vector, and the addgene CmR CDS flanked by SalI (5') and KpnI (3')
/// as the insert.
pub fn restriction_pair() -> (DnaDoc, DnaDoc) {
    let vector = pbad30();
    let gene = cmr_gene().seq;
    let spacer = dna_avoid(&mut Rng::new(0x3017), 6);
    let mut iseq = Vec::new();
    iseq.extend_from_slice(b"GTCGAC"); // SalI
    iseq.extend_from_slice(&spacer);
    let gstart = iseq.len();
    iseq.extend_from_slice(&gene);
    let gend = iseq.len();
    iseq.extend_from_slice(b"GGTACC"); // KpnI
    let mut ins = DnaDoc::new(2, "CmR SalI-KpnI insert.dna", iseq);
    let mut f = Feature::new(0, "CmR", "CDS", gstart, gend, 1, "#0ea5e9");
    f.set_qualifier("note", "chloramphenicol acetyltransferase");
    ins.add_feature(f);
    ins.recompute_all_bindings();
    (vector, ins)
}

// ---------------------------------------------------------------------------
// Golden Gate
// ---------------------------------------------------------------------------

/// Length of the stuffer cassette between the two BsaI sites of the acceptor fixture.
pub const GG_STUFFER_LEN: usize = WPRE_SPAN.1 - WPRE_SPAN.0;
/// Length of the gene carried by the Golden Gate insert fixture (DsRed CDS).
pub const GG_GENE_LEN: usize = DSRED_SPAN.1 - DSRED_SPAN.0;

/// A Golden Gate pair built from the addgene plasmid: a circular acceptor (an addgene backbone
/// segment carrying the WPRE stuffer between two inward BsaI sites that leave GCTT / ACGA
/// overhangs) and a linear insert (the DsRed CDS flanked by the matching BsaI sites).
pub fn golden_gate_pair() -> (DnaDoc, DnaDoc) {
    let add = addgene();
    let o1 = "GCTT";
    let o2 = "ACGA";
    let mut rng = Rng::new(0x3009);
    // acceptor: an addgene segment without BsaI sites (AmpR promoter, CMV enhancer and
    // promoter) followed by the BsaI stuffer cassette
    const BB: (usize, usize) = (5025, 6700);
    let mut seq = add.seq[BB.0..BB.1].to_vec();
    let cassette_start = seq.len();
    seq.extend_from_slice(b"GGTCTCA");
    seq.extend_from_slice(o1.as_bytes());
    seq.extend_from_slice(&dna_avoid(&mut rng, 30));
    let stuffer_start = seq.len();
    seq.extend_from_slice(&add.seq[WPRE_SPAN.0..WPRE_SPAN.1]);
    let stuffer_end = seq.len();
    seq.extend_from_slice(&dna_avoid(&mut rng, 30));
    seq.extend_from_slice(o2.as_bytes());
    seq.extend_from_slice(b"AGAGACC");
    let mut acc = DnaDoc::new(1, "pAcceptor - Golden Gate vector.dna", seq);
    acc.topology = Topology::Circular;
    // the annotations the addgene plasmid carries inside the chosen backbone segment
    for f in add.features.iter() {
        let (s0, e0) = f.span();
        if s0 >= BB.0 && e0 <= BB.1 {
            let mut c = f.clone();
            for seg in c.segments.iter_mut() {
                seg.start -= BB.0;
                seg.end -= BB.0;
            }
            acc.add_feature(c);
        }
    }
    let mut cas = Feature::new(0, "BsaI cassette", "misc_feature", cassette_start, stuffer_end + 30 + 4 + 7, 1, "#b5838d");
    cas.set_qualifier("note", "two inward BsaI sites around a stuffer");
    acc.add_feature(cas);
    let mut st = Feature::new(0, "stuffer", "misc_feature", stuffer_start, stuffer_end, 1, "#b5838d");
    st.set_qualifier("note", "WPRE stuffer between the BsaI sites");
    acc.add_feature(st);
    acc.recompute_all_bindings();

    // insert: BsaI + GCTT + 6 bp + DsRed + 18 bp + ACGA + BsaI(reverse)
    let mut iseq = dna_avoid(&mut rng, 24);
    iseq.extend_from_slice(b"GGTCTCA");
    iseq.extend_from_slice(o1.as_bytes());
    iseq.extend_from_slice(&dna_avoid(&mut rng, 6));
    let gstart = iseq.len();
    iseq.extend_from_slice(&add.seq[DSRED_SPAN.0..DSRED_SPAN.1]);
    let gend = iseq.len();
    iseq.extend_from_slice(&dna_avoid(&mut rng, 18));
    iseq.extend_from_slice(o2.as_bytes());
    iseq.extend_from_slice(b"AGAGACC");
    iseq.extend_from_slice(&dna_avoid(&mut rng, 24));
    let mut ins = DnaDoc::new(2, "DsRed BsaI insert.dna", iseq);
    let mut f = Feature::new(0, "DsRed", "CDS", gstart, gend, 1, "#ef4444");
    f.set_qualifier("note", "DsRed-Express (addgene plasmid 11664)");
    ins.add_feature(f);
    ins.recompute_all_bindings();
    (acc, ins)
}

// ---------------------------------------------------------------------------
// Gateway cloning
// ---------------------------------------------------------------------------

/// The three documents of a Gateway BP + LR workflow built from biosample parts: a donor
/// vector (attP1 / attP2 around a stuffer), a destination vector (attR1 / attR2 around a
/// stuffer) and an attB-flanked PCR product carrying the DsRed CDS.
pub struct GatewayParts {
    pub donor: DnaDoc,
    pub destination: DnaDoc,
    pub insert: DnaDoc,
    pub gene_len: usize,
}

pub fn gateway_parts() -> GatewayParts {
    let p1 = gateway::SITE_TEMPLATES
        .iter()
        .find(|t| t.kind == SiteKind::P && t.number == 1 && t.seq.len() == 232 && t.seq.contains("TTTGTACAAAAAAGCTGAACGAG"))
        .map(|t| t.seq)
        .expect("attP1 template");
    let p2 = gateway::SITE_TEMPLATES
        .iter()
        .find(|t| t.kind == SiteKind::P && t.number == 2 && t.seq.len() == 232 && t.seq.contains("TTTGTACAAGAAAGCTGAACGAG"))
        .map(|t| t.seq)
        .expect("attP2 template");
    let r1 = gateway::SITE_TEMPLATES
        .iter()
        .find(|t| t.kind == SiteKind::R && t.number == 1 && t.seq.len() == 125)
        .map(|t| t.seq)
        .expect("attR1 template");
    let r2 = gateway::SITE_TEMPLATES
        .iter()
        .find(|t| t.kind == SiteKind::R && t.number == 2)
        .map(|t| t.seq)
        .expect("attR2 template");
    let b1 = gateway::SITE_TEMPLATES
        .iter()
        .find(|t| t.kind == SiteKind::B && t.number == 1 && t.seq.len() == 25)
        .map(|t| t.seq)
        .expect("attB1 template");
    let b2 = gateway::SITE_TEMPLATES
        .iter()
        .find(|t| t.kind == SiteKind::B && t.number == 2 && t.seq.len() == 25)
        .map(|t| t.seq)
        .expect("attB2 template");

    let pbad = pbad30();
    let add = addgene();
    let ori = pbad.seq[0..843].to_vec(); // P15A origin of replication
    let stuffer = dna_avoid(&mut Rng::new(0x5000), 420);
    let marker = add.seq[CMR_SPAN.0..CMR_SPAN.1].to_vec(); // CmR CDS
    let tag = dna_avoid(&mut Rng::new(0x5003), 45);

    // donor vector: ori + attP1 + stuffer + rev(attP2) + marker + tag
    let mut rng = Rng::new(0x5001);
    let mut seq = dna_avoid(&mut rng, 100);
    let d_ori = (seq.len(), seq.len() + ori.len());
    seq.extend_from_slice(&ori);
    seq.extend_from_slice(&dna_avoid(&mut rng, 60));
    let d_p1 = (seq.len(), seq.len() + p1.len());
    seq.extend_from_slice(p1.as_bytes());
    seq.extend_from_slice(&dna_avoid(&mut rng, 40));
    let d_stuffer = (seq.len(), seq.len() + stuffer.len());
    seq.extend_from_slice(&stuffer);
    seq.extend_from_slice(&dna_avoid(&mut rng, 40));
    let p2rc = sequtil::revcomp(p2.as_bytes());
    let d_p2 = (seq.len(), seq.len() + p2rc.len());
    seq.extend_from_slice(&p2rc);
    seq.extend_from_slice(&dna_avoid(&mut rng, 60));
    let d_marker = (seq.len(), seq.len() + marker.len());
    seq.extend_from_slice(&marker);
    seq.extend_from_slice(&dna_avoid(&mut rng, 50));
    let d_tag = (seq.len(), seq.len() + tag.len());
    seq.extend_from_slice(&tag);
    seq.extend_from_slice(&dna_avoid(&mut rng, 3200 - seq.len()));
    let mut donor = DnaDoc::new(1, "Donor vector.dna", seq);
    donor.topology = Topology::Circular;
    add_note_feature(&mut donor, "P15A ori", "rep_origin", d_ori, 1, "#8ecae6", "origin of replication");
    add_note_feature(&mut donor, "attP1", "protein_bind", d_p1, 1, "#31849b", "recombination site");
    add_note_feature(&mut donor, "stuffer", "misc_feature", d_stuffer, 1, "#b5838d", "stuffer cassette between the attP sites");
    add_note_feature(&mut donor, "attP2", "protein_bind", d_p2, 2, "#31849b", "recombination site");
    add_note_feature(&mut donor, "CmR", "CDS", d_marker, 1, "#f59e0b", "chloramphenicol acetyltransferase");
    add_note_feature(&mut donor, "tag", "misc_feature", d_tag, 1, "#457b9d", "synthetic sequence tag");
    donor.recompute_all_bindings();

    // destination vector: ori + attR1 + stuffer + rev(attR2) + marker + tag
    let mut rng = Rng::new(0x5002);
    let mut seq = dna_avoid(&mut rng, 90);
    let e_ori = (seq.len(), seq.len() + ori.len());
    seq.extend_from_slice(&ori);
    seq.extend_from_slice(&dna_avoid(&mut rng, 40));
    let e_r1 = (seq.len(), seq.len() + r1.len());
    seq.extend_from_slice(r1.as_bytes());
    seq.extend_from_slice(&dna_avoid(&mut rng, 36));
    let e_stuffer = (seq.len(), seq.len() + stuffer.len());
    seq.extend_from_slice(&stuffer);
    seq.extend_from_slice(&dna_avoid(&mut rng, 36));
    let r2rc = sequtil::revcomp(r2.as_bytes());
    let e_r2 = (seq.len(), seq.len() + r2rc.len());
    seq.extend_from_slice(&r2rc);
    seq.extend_from_slice(&dna_avoid(&mut rng, 50));
    let e_marker = (seq.len(), seq.len() + marker.len());
    seq.extend_from_slice(&marker);
    seq.extend_from_slice(&dna_avoid(&mut rng, 40));
    let e_tag = (seq.len(), seq.len() + tag.len());
    seq.extend_from_slice(&tag);
    seq.extend_from_slice(&dna_avoid(&mut rng, 2800 - seq.len()));
    let mut dest = DnaDoc::new(3, "Destination vector.dna", seq);
    dest.topology = Topology::Circular;
    add_note_feature(&mut dest, "P15A ori", "rep_origin", e_ori, 1, "#8ecae6", "origin of replication");
    add_note_feature(&mut dest, "attR1", "protein_bind", e_r1, 1, "#31849b", "recombination site");
    add_note_feature(&mut dest, "stuffer", "misc_feature", e_stuffer, 1, "#b5838d", "stuffer cassette between the attR sites");
    add_note_feature(&mut dest, "attR2", "protein_bind", e_r2, 2, "#31849b", "recombination site");
    add_note_feature(&mut dest, "CmR", "CDS", e_marker, 1, "#f59e0b", "chloramphenicol acetyltransferase");
    add_note_feature(&mut dest, "tag", "misc_feature", e_tag, 1, "#457b9d", "synthetic sequence tag");
    dest.recompute_all_bindings();

    // attB PCR product (linear): attB1 + DsRed CDS + rev(attB2)
    let gene = add.seq[DSRED_SPAN.0..DSRED_SPAN.1].to_vec();
    let mut gseq = Vec::new();
    gseq.extend_from_slice(b1.as_bytes());
    gseq.extend_from_slice(&gene);
    gseq.extend_from_slice(&sequtil::revcomp(b2.as_bytes()));
    let mut ins = DnaDoc::new(2, "DsRed attB PCR.gb", gseq.clone());
    add_note_feature(&mut ins, "attB1", "protein_bind", (0, b1.len()), 1, "#31849b", "recombination site");
    add_note_feature(&mut ins, "DsRed", "CDS", (b1.len(), b1.len() + gene.len()), 1, "#ef4444", "DsRed-Express (addgene plasmid 11664)");
    add_note_feature(&mut ins, "attB2", "protein_bind", (b1.len() + gene.len(), gseq.len()), 2, "#31849b", "recombination site");
    ins.recompute_all_bindings();

    GatewayParts { donor, destination: dest, insert: ins, gene_len: gene.len() }
}

fn add_note_feature(doc: &mut DnaDoc, name: &str, ftype: &str, span: (usize, usize), dir: u8, color: &str, note: &str) {
    let mut f = Feature::new(0, name, ftype, span.0, span.1, dir, color);
    f.set_qualifier("note", note);
    doc.add_feature(f);
}

// ---------------------------------------------------------------------------
// Sanger traces
// ---------------------------------------------------------------------------

/// Encode called `bases` as a classic SCF 2.0 trace: absolute 16-bit planar channels (A, C, G,
/// T) with one tall peak per base every `spacing` samples, and 12-byte base records.
pub fn scf_bytes(bases: &[u8], spacing: usize) -> Vec<u8> {
    let spacing = spacing.max(4);
    let n = bases.len().max(1);
    let samples = n * spacing;
    let mut f = Vec::new();
    f.extend_from_slice(b".scf");
    for v in [samples as u32, 128, bases.len() as u32, 0, 0, 128 + samples as u32 * 8, 0, 0] {
        f.extend_from_slice(&v.to_be_bytes());
    }
    f.extend_from_slice(b"2.00");
    f.resize(128, 0);
    let chan = |b: u8| match b.to_ascii_uppercase() {
        b'A' => 0,
        b'C' => 1,
        b'G' => 2,
        _ => 3,
    };
    let half = spacing / 2;
    for k in 0..4 {
        for i in 0..samples {
            let mut v: i16 = 10;
            if i % spacing == half && bases.get(i / spacing).map(|&b| chan(b) == k).unwrap_or(false) {
                v = 900;
            }
            f.extend_from_slice(&v.to_be_bytes());
        }
    }
    for (i, &base) in bases.iter().enumerate() {
        f.extend_from_slice(&((i * spacing + half) as u32).to_be_bytes());
        f.push(50);
        f.extend_from_slice(&[0, 0, 0]);
        f.push(base.to_ascii_uppercase());
        f.extend_from_slice(&[0, 0, 0]);
    }
    f
}

/// A called read of `seq` with a base substitution at every `step`-th position (sequencing
/// errors for assembly and alignment fixtures).
pub fn read_with_errors(seq: &[u8], step: usize) -> Vec<u8> {
    let mut out: Vec<u8> = seq.iter().map(|b| b.to_ascii_uppercase()).collect();
    let step = step.max(1);
    for (i, b) in out.iter_mut().enumerate() {
        if i % step == step / 2 {
            *b = match *b {
                b'A' => b'G',
                b'C' => b'T',
                b'G' => b'A',
                _ => b'C',
            };
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{cloning, gateway};

    #[test]
    fn pcr_fixture_amplifies_the_cmr_gene() {
        let tmpl = pcr_template();
        let fwd = tmpl.primers.iter().find(|p| p.name == "CmR_FOR").unwrap().sequence.clone();
        let rev = tmpl.primers.iter().find(|p| p.name == "CmR_REV").unwrap().sequence.clone();
        let ev = cloning::evaluate_pcr(&tmpl, &fwd, &rev, None);
        assert!(ev.ok, "messages: {:?}", ev.messages);
        let prod = ev.product.unwrap();
        assert_eq!(prod.seq, pcr_product_seq(&tmpl));
        assert_eq!(prod.seq.len(), 660 + 24);
        assert_eq!((ev.fwd_tail_len, ev.rev_tail_len), (12, 12));
    }

    #[test]
    fn restriction_fixture_clones_the_insert_in_reverse() {
        let (vector, insert) = restriction_pair();
        assert!(crate::enzymes::find_sites(&vector.seq, crate::enzymes::enzyme_by_name("KpnI").unwrap(), true).len() == 1);
        assert!(crate::enzymes::find_sites(&vector.seq, crate::enzymes::enzyme_by_name("SalI").unwrap(), true).len() == 1);
        let ev = cloning::evaluate_restriction_cloning(&vector, &insert, "KpnI", "SalI", "SalI", "KpnI", true, false, "pBAD30-CmR");
        eprintln!("RESTR fwd_ok={} rev_ok={} replaced={} kept={} frag={} vector_sites={} frag_sites={} msgs={:?}", ev.forward_ok, ev.reverse_ok, ev.replaced_len, ev.kept_len, ev.frag_len, ev.vector_has_sites, ev.fragment_has_sites, ev.messages);
        let ev = cloning::evaluate_restriction_cloning(&vector, &insert, "KpnI", "SalI", "SalI", "KpnI", true, true, "pBAD30-CmR");
        eprintln!("RESTR rev: fwd_ok={} rev_ok={} replaced={} kept={} frag={} msgs={:?}", ev.forward_ok, ev.reverse_ok, ev.replaced_len, ev.kept_len, ev.frag_len, ev.messages);
        assert!(ev.vector_has_sites && ev.fragment_has_sites, "{:?}", ev.messages);
        assert!(!ev.forward_ok, "forward should be incompatible");
        assert!(ev.reverse_ok, "reverse should be compatible: {}", ev.reverse_msg);
        let prod = ev.product.expect("product");
        assert_eq!(prod.seq.len(), ev.kept_len + ev.frag_len - 8, "the two 4-nt sticky ends are counted in the fragment");
        assert!(prod.features.iter().any(|f| f.name == "CmR"), "features: {:?}", prod.features.iter().map(|f| &f.name).collect::<Vec<_>>());
    }

    #[test]
    fn golden_gate_fixture_assembles_the_dsred_insert() {
        let (acc, ins) = golden_gate_pair();
        let enz = crate::enzymes::enzyme_by_name("BsaI").unwrap();
        let ah = crate::enzymes::find_sites(&acc.seq, enz, true);
        let ih = crate::enzymes::find_sites(&ins.seq, enz, false);
        eprintln!("GG acceptor sites {:?} insert sites {:?}", ah.iter().map(|h| (h.pos, h.top_cut, h.overhang.clone())).collect::<Vec<_>>(), ih.iter().map(|h| (h.pos, h.top_cut, h.overhang.clone())).collect::<Vec<_>>());
        let ev = cloning::evaluate_golden_gate(&[&acc, &ins], "BsaI");
        eprintln!("GG ok={} msgs={:?} diags={:?}", ev.ok, ev.messages, ev.diagnostics);
        assert!(ev.ok, "messages: {:?} diags: {:?}", ev.messages, ev.diagnostics);
        eprintln!("GG names: acc={:?} ins={:?}", acc.display_name(), ins.display_name());
        let prod = ev.product.unwrap();
        let expected_len = acc.len() - (GG_STUFFER_LEN + 60) + (GG_GENE_LEN + 24);
        eprintln!("GG product len {} expected {} features {:?}", prod.seq.len(), expected_len, prod.features.iter().map(|f| &f.name).collect::<Vec<_>>());
        assert_eq!(prod.seq.len(), expected_len);
        assert!(prod.features.iter().any(|f| f.name == "DsRed"));
    }

    #[test]
    fn gateway_fixture_reacts_bp_and_lr() {
        let parts = gateway_parts();
        let ds = gateway::find_sites(&parts.donor.seq, true);
        let es = gateway::find_sites(&parts.destination.seq, true);
        let is = gateway::find_sites(&parts.insert.seq, false);
        let names = |v: &[gateway::SiteHit]| v.iter().map(|h| format!("{}{}", h.name(), if h.strand < 0 { "-" } else { "+" })).collect::<Vec<_>>();
        eprintln!("GW donor sites {:?} dest {:?} insert {:?}", names(&ds), names(&es), names(&is));
        let ev = gateway::evaluate(gateway::Reaction::Bp, &parts.donor, &parts.insert);
        eprintln!("GW BP ok={} msgs={:?} lens={:?} byp={:?}", ev.ok, ev.messages, ev.product.as_ref().map(|p| p.seq.len()), ev.product.as_ref().map(|p| p.byproducts.clone()));
        assert!(ev.ok, "{:?}", ev.messages);
        let bp = ev.product.unwrap();
        eprintln!("GW BP layout {:?} features {:?}", bp.layout.iter().map(|b| b.0).collect::<Vec<_>>(), bp.features.iter().map(|f| &f.name).collect::<Vec<_>>());
        let mut entry = DnaDoc::new(9, "entry.dna", bp.seq.clone());
        entry.topology = Topology::Circular;
        entry.features = bp.features.clone();
        let ev2 = gateway::evaluate(gateway::Reaction::Lr, &parts.destination, &entry);
        eprintln!("GW LR ok={} msgs={:?} lens={:?} byp={:?}", ev2.ok, ev2.messages, ev2.product.as_ref().map(|p| p.seq.len()), ev2.product.as_ref().map(|p| p.byproducts.clone()));
        assert!(ev2.ok, "{:?}", ev2.messages);
        let lr = ev2.product.unwrap();
        eprintln!("GW LR features {:?} details={:?}", lr.features.iter().map(|f| &f.name).collect::<Vec<_>>(), lr.details);
        eprintln!("GW donor len {} dest len {} insert len {} bp details {:?}", parts.donor.len(), parts.destination.len(), parts.insert.len(), bp.details);
    }

    #[test]
    fn mutagenesis_plasmid_has_a_clean_reverse_strand_cds() {
        let d = mutagenesis_plasmid();
        let enz = crate::enzymes::enzyme_by_name("BsaI").unwrap();
        assert!(crate::enzymes::find_sites(&d.seq, enz, true).is_empty(), "the mutagenesis plasmid carries no BsaI site");
        let f = d.features.iter().find(|f| f.is_cds() && f.name == "araC").unwrap().clone();
        assert_eq!(f.directionality, 2);
        let coding = crate::mutations::feature_dna(&f, &d.seq, d.len());
        let prot = crate::mutations::translate_feature(&f, &coding);
        eprintln!("ARAC prot {} len {} coding {} codons {}", &prot[..30], prot.len(), String::from_utf8_lossy(&coding[..12]), coding.len() / 3);
        assert!(prot.starts_with("MAEAQNDPLL"));
        let cc = prot.len() / 3;
        for i in 0..cc.min(30) {
            eprintln!("codon {} {} {}", i + 1, prot.chars().nth(i).unwrap(), String::from_utf8_lossy(&coding[i * 3..i * 3 + 3]));
        }
        // both mutagenesis strategies validate for a reverse-strand CTG leucine
        let (pos, codon) = (0..cc)
            .find_map(|i| (prot.chars().nth(i) == Some('L') && &coding[i * 3..i * 3 + 3] == b"CTG").then(|| (i, String::from_utf8_lossy(&coding[i * 3..i * 3 + 3]).to_string())))
            .expect("a CTG leucine in araC");
        let input = format!("L{}M", pos + 1);
        eprintln!("mutating {} codon {} -> ATG", input, codon);
        let res = crate::primer_design::design_mutagenesis(&d, &f, &input).unwrap();
        assert_eq!(res.len(), 2);
        for r in &res {
            eprintln!("  {} ok={} validations={:?} msgs={:?}", r.title, r.ok, r.validations.iter().map(|v| (&v.label, v.ok, &v.detail)).collect::<Vec<_>>(), r.messages);
            assert!(r.ok, "{} failed: {:?}", r.title, r.validations.iter().filter(|v| !v.ok).map(|v| (&v.label, &v.detail)).collect::<Vec<_>>());
        }
        assert!(res[0].primers.iter().any(|p| p.sequence.contains("CAT") && p.note.contains("CTG → ATG")), "{:?}", res[0].primers);
    }
}
