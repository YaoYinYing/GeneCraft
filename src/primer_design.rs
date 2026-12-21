//! Automatic primer design:
//!
//! * **Assembly primers** for Gibson and Golden Gate: from the evaluated assembly (substrates →
//!   product) it designs the PCR primers for every fragment (homology arms for Gibson; Type IIS
//!   sites and 4-nt overhangs for Golden Gate), the PCR programme for each amplicon, the
//!   end-to-end workflow, and it validates the design by in-silico PCR and re-assembly of the
//!   amplicons.
//! * **Mutagenesis primers** from a protein change such as `L72M` on a CDS feature: the codon is
//!   replaced by a minimal-change codon, and primers are designed both for whole-plasmid inverse
//!   PCR + Gibson circularisation and for a two-fragment Golden Gate reaction. Both designs are
//!   validated by in-silico PCR and assembly and must reproduce the mutated plasmid.

use crate::cloning::{self, GgEval};
use crate::enzymes;
use crate::homology::{HomologyEval, HomologyOptions};
use crate::model::{DnaDoc, Feature, Topology};
use crate::sequtil;

/// Annealing part of a primer: target Tm and length bounds.
pub const TARGET_TM: f64 = 60.0;
pub const MIN_ANNEAL: usize = 16;
pub const MAX_ANNEAL: usize = 30;
/// Gibson terminal homology (whole-plasmid circularisation) and flank lengths.
pub const GIBSON_OVERLAP: usize = 25;
pub const MUT_FLANK_5: usize = 15;

#[derive(Clone, Debug, PartialEq)]
pub struct DesignedPrimer {
    /// Suggested primer name, e.g. `GFP_F`, `pUC19_Mut_F`.
    pub name: String,
    pub sequence: String,
    /// Template the primer anneals to.
    pub template: String,
    /// Length of the 3' annealing part.
    pub anneal_len: usize,
    /// 5' tail added to the amplicon (homology arm, restriction site + overhang, mutation…).
    pub tail: String,
    /// Tm of the annealing part (°C, nearest-neighbour default in `sequtil`).
    pub tm: f64,
    /// GC content of the annealing part (0–100).
    pub gc: f64,
    pub note: String,
}

impl DesignedPrimer {
    pub fn len(&self) -> usize {
        self.sequence.len()
    }
    pub fn is_empty(&self) -> bool {
        self.sequence.is_empty()
    }
    /// The 3' annealing part.
    pub fn anneal(&self) -> &str {
        &self.sequence[self.sequence.len().saturating_sub(self.anneal_len)..]
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct PcrProgram {
    pub denature_c: f64,
    pub denature_s: u32,
    pub anneal_c: f64,
    pub anneal_s: u32,
    pub extend_c: f64,
    pub extend_s: u32,
    pub cycles: u32,
    pub final_extend_s: u32,
}

impl PcrProgram {
    /// One-line programme: `98 °C 10 s · 30 × (98 °C 10 s, 62 °C 15 s, 72 °C 45 s) · 72 °C 2 min`.
    pub fn text(&self) -> String {
        format!(
            "{} °C {} s · {} × ({} °C {} s, {} °C {} s, {} °C {} s) · {} °C {} s",
            fmt_c(self.denature_c),
            self.denature_s,
            self.cycles,
            fmt_c(self.denature_c),
            self.denature_s,
            fmt_c(self.anneal_c),
            self.anneal_s,
            fmt_c(self.extend_c),
            self.extend_s,
            fmt_c(self.extend_c),
            self.final_extend_s
        )
    }
    /// Annealing temperature from the two primer Tm values (lowest Tm − 3 °C, clamped).
    pub fn from_primer_tm(tm1: f64, tm2: f64, amplicon_len: usize, cycles: u32, plasmid_scale: bool) -> PcrProgram {
        let anneal = ((tm1.min(tm2) - 3.0).clamp(50.0, 72.0) * 10.0).round() / 10.0;
        // Q5-style speed: 30 s per kb, at least 15 s (30 s for whole-plasmid products)
        let extend_s = if plasmid_scale { (((amplicon_len as f64 / 1000.0).ceil() as u32).max(1)) * 30 } else { (((amplicon_len as f64 / 1000.0).ceil() as u32).max(1)) * 30 };
        PcrProgram { denature_c: 98.0, denature_s: 10, anneal_c: anneal, anneal_s: 15, extend_c: 72.0, extend_s, cycles, final_extend_s: 120 }
    }
}

fn fmt_c(v: f64) -> String {
    let s = format!("{:.1}", v);
    s.strip_suffix(".0").unwrap_or(&s).to_string()
}

#[derive(Clone, Debug, PartialEq)]
pub struct Validation {
    pub label: String,
    pub ok: bool,
    pub detail: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Strategy {
    Gibson,
    GoldenGate,
}

impl Strategy {
    pub fn label(self) -> &'static str {
        match self {
            Strategy::Gibson => "Gibson assembly",
            Strategy::GoldenGate => "Golden Gate",
        }
    }
}

#[derive(Clone, Debug)]
pub struct DesignResult {
    pub strategy: Strategy,
    /// What is amplified: enzyme name for Golden Gate, empty otherwise.
    pub enzyme: String,
    pub title: String,
    pub primers: Vec<DesignedPrimer>,
    /// `(amplicon name, programme)` for every PCR in the design.
    pub programs: Vec<(String, PcrProgram)>,
    /// End-to-end workflow steps, in order.
    pub steps: Vec<String>,
    pub validations: Vec<Validation>,
    pub ok: bool,
    pub product_len: usize,
    pub messages: Vec<String>,
    /// Read-only diagnostics from the Golden Gate evaluation (empty for Gibson and mutagenesis
    /// designs): they never affect `ok` or the validations.
    pub diagnostics: Vec<String>,
}

impl DesignResult {
    /// The key numbers of the design, as `(parameter, value)` pairs: product size, primers with
    /// their Tm, and the annealing / extension conditions of every PCR programme. These are the
    /// lines highlighted in the exported PDF / Word protocol.
    pub fn key_parameters(&self) -> Vec<(String, String)> {
        let mut out: Vec<(String, String)> = Vec::new();
        if self.product_len > 0 {
            let shape = if self.strategy == Strategy::Gibson { " bp (circular, Gibson)" } else { " bp (circular)" };
            out.push(("Product size".to_string(), format!("{}{}", self.product_len, shape)));
        }
        if !self.enzyme.is_empty() {
            out.push(("Type IIS enzyme".to_string(), format!("{} (37 °C digest, 50 °C ligation in one pot)", self.enzyme)));
        }
        if let Some(first) = self.steps.first() {
            if let Some(rest) = first.strip_prefix("Design: ") {
                out.push(("Design".to_string(), rest.trim_end_matches('.').to_string()));
            }
        }
        for p in &self.primers {
            out.push((
                format!("Primer {}", p.name),
                format!("{} nt · annealing {} nt · Tm {:.1} °C · GC {:.0}% · {}", p.len(), p.anneal_len, p.tm, p.gc, p.sequence),
            ));
        }
        for (name, prog) in &self.programs {
            out.push((
                format!("PCR · {}", name),
                format!("annealing {} °C for {} s · extension {} °C for {} s · {} cycles · final extension {} s", fmt_c(prog.anneal_c), prog.anneal_s, fmt_c(prog.extend_c), prog.extend_s, prog.cycles, prog.final_extend_s),
            ));
        }
        out
    }

    /// Plain-text protocol for copying: key parameters, primers, PCR programmes, workflow and
    /// validation.
    pub fn protocol_text(&self) -> String {
        let mut s = String::new();
        s.push_str(&format!("{}\n{}\n\n", self.title, "=".repeat(self.title.len())));
        let keys = self.key_parameters();
        if !keys.is_empty() {
            s.push_str("Key parameters:\n");
            for (k, v) in &keys {
                s.push_str(&format!("  {}: {}\n", k, v));
            }
            s.push('\n');
        }
        s.push_str("Primers (5' -> 3'):\n");
        for p in &self.primers {
            s.push_str(&format!(
                "  {:<22} {}  ({} nt; annealing {} nt, Tm {:.1} °C, GC {:.0}%){}\n",
                p.name,
                p.sequence,
                p.len(),
                p.anneal_len,
                p.tm,
                p.gc,
                if p.note.is_empty() { String::new() } else { format!("  [{}]", p.note) }
            ));
        }
        if !self.programs.is_empty() {
            s.push_str("\nPCR programmes:\n");
            for (name, prog) in &self.programs {
                s.push_str(&format!("  {}: {}\n", name, prog.text()));
            }
        }
        s.push_str("\nWorkflow:\n");
        for (i, step) in self.steps.iter().enumerate() {
            s.push_str(&format!("  {}. {}\n", i + 1, step));
        }
        if !self.validations.is_empty() {
            s.push_str("\nIn-silico validation:\n");
            for v in &self.validations {
                s.push_str(&format!("  [{}] {} — {}\n", if v.ok { "OK" } else { "FAILED" }, v.label, v.detail));
            }
        }
        for m in &self.messages {
            s.push_str(&format!("\nNote: {}", m));
        }
        s
    }
}

// ---------------------------------------------------------------------
// Small helpers
// ---------------------------------------------------------------------

fn gc_percent(s: &[u8]) -> f64 {
    if s.is_empty() {
        return 0.0;
    }
    let gc = s.iter().filter(|b| matches!(b.to_ascii_uppercase(), b'G' | b'C')).count();
    gc as f64 * 100.0 / s.len() as f64
}

/// `true` when `a` and `b` are the same circular sequence (a rotation of each other).
pub fn cyclic_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    if a.is_empty() {
        return true;
    }
    let doubled: Vec<u8> = [b, b].concat();
    (0..b.len()).any(|i| doubled[i..i + a.len()].eq_ignore_ascii_case(a))
}

/// Base of a possibly circular sequence at `i` (wraps around for circular sequences).
fn base_at(seq: &[u8], i: isize, circular: bool) -> u8 {
    let n = seq.len() as isize;
    let k = if circular { i.rem_euclid(n) } else { i.clamp(0, n - 1) };
    seq[k as usize].to_ascii_uppercase()
}

/// `n` bases starting at `start` (wraps when `circular`).
fn slice_circ(seq: &[u8], start: isize, n: usize, circular: bool) -> Vec<u8> {
    (0..n as isize).map(|k| base_at(seq, start + k, circular)).collect()
}

/// Pick the annealing length (MIN_ANNEAL..=MAX_ANNEAL, capped at `avail`) whose Tm is closest to
/// TARGET_TM, preferring Tm ≥ 58 °C.
fn choose_anneal_len(tm_of: impl Fn(usize) -> f64, avail: usize) -> usize {
    let hi = avail.min(MAX_ANNEAL);
    let lo = MIN_ANNEAL.min(hi);
    let mut best = lo;
    let mut best_score = f64::INFINITY;
    for l in lo..=hi {
        let tm = tm_of(l);
        let mut score = (tm - TARGET_TM).abs();
        if tm < 57.0 {
            score += 20.0;
        }
        if tm > 68.0 {
            score += 10.0;
        }
        if score < best_score {
            best_score = score;
            best = l;
        }
    }
    best
}

fn primer_tm(seq: &[u8]) -> f64 {
    sequtil::tm_default(seq)
}

fn mk_primer(name: &str, seq: Vec<u8>, template: &str, anneal_len: usize, note: String) -> DesignedPrimer {
    let l = seq.len();
    let a = &seq[l - anneal_len.min(l)..];
    DesignedPrimer {
        name: name.to_string(),
        sequence: String::from_utf8_lossy(&seq).to_string(),
        template: template.to_string(),
        anneal_len: anneal_len.min(l),
        tail: String::from_utf8_lossy(&seq[..l - anneal_len.min(l)]).to_string(),
        tm: primer_tm(a),
        gc: gc_percent(a),
        note,
    }
}

// ---------------------------------------------------------------------
// Gibson assembly primers
// ---------------------------------------------------------------------

/// Design PCR primers for a Gibson assembly that has already been evaluated (`eval.ok`). The
/// inserts are amplified from their substrate documents with primers whose 5' tails are the
/// homology arms to their neighbours; a circular vector is linearised by PCR (or restriction
/// digest) at the assembly's cut point. The design is validated by in-silico PCR of every
/// amplicon and by re-assembling the amplicons with `homology::evaluate_homology`.
pub fn design_gibson_primers(eval: &HomologyEval, vector: &DnaDoc, inserts: &[&DnaDoc], opts: HomologyOptions) -> DesignResult {
    let mut res = DesignResult {
        strategy: Strategy::Gibson,
        enzyme: String::new(),
        title: "Gibson assembly primers".to_string(),
        primers: Vec::new(),
        programs: Vec::new(),
        steps: Vec::new(),
        validations: Vec::new(),
        ok: false,
        product_len: 0,
        messages: Vec::new(),
        diagnostics: Vec::new(),
    };
    let Some(product) = &eval.product else {
        res.messages.extend(eval.messages.iter().cloned());
        if res.messages.is_empty() {
            res.messages.push("The assembly could not be evaluated.".to_string());
        }
        return res;
    };
    if !eval.ok {
        res.messages.extend(eval.messages.iter().cloned());
        return res;
    }
    res.product_len = product.seq.len();
    let vname = vector.display_name();
    let junctions = &product.junctions; // [backbone→ins1, ins1→ins2, …, insN→backbone]
    let n = inserts.len();

    // (amplicon name, template doc, forward primer, reverse primer, expected product)
    let mut amplicons: Vec<(String, DnaDoc, DesignedPrimer, DesignedPrimer, Vec<u8>)> = Vec::new();

    // --- backbone ---
    match product.linearization {
        crate::homology::Linearization::Circular { pos } => {
            let vlen = vector.len();
            let a = choose_anneal_len(|l| primer_tm(&slice_circ(&vector.seq, pos as isize, l, true)), vlen.min(MAX_ANNEAL));
            let f_seq = slice_circ(&vector.seq, pos as isize, a, true);
            let r_seq = sequtil::revcomp(&slice_circ(&vector.seq, pos as isize - a as isize, a, true));
            let fname = format!("{}_F", short_name(&vname));
            let rname = format!("{}_R", short_name(&vname));
            let fp = mk_primer(&fname, f_seq, &vname, a, format!("linearises the vector at nt {}", pos + 1));
            let rp = mk_primer(&rname, r_seq, &vname, a, format!("linearises the vector at nt {}", pos));
            let mut expected = vector.seq.clone();
            expected.rotate_left(pos % vlen.max(1));
            amplicons.push((format!("{} backbone ({})", vname, vlen), (*vector).clone(), fp, rp, expected));
        }
        crate::homology::Linearization::Linear => {
            res.messages.push(format!("{} is already linear: use it directly as the backbone (no PCR needed).", vname));
        }
    }

    // --- inserts ---
    for k in 0..n {
        let ins = inserts[k];
        let len = ins.seq.len();
        let name = ins.display_name();
        let prefix = junctions[k].overlap; // 5' homology arm to the upstream fragment
        let suffix = junctions[k + 1].overlap; // 3' homology arm to the downstream fragment
        if prefix + suffix >= len {
            res.messages.push(format!("{} is too short to amplify ({} bp).", name, len));
            continue;
        }
        let core = len - prefix - suffix;
        let a_f = choose_anneal_len(|l| primer_tm(&ins.seq[prefix..(prefix + l).min(prefix + core)]), core.min(MAX_ANNEAL));
        let a_r = choose_anneal_len(|l| primer_tm(&sequtil::revcomp(&ins.seq[len - suffix - l..len - suffix])), core.min(MAX_ANNEAL));
        let f_seq = ins.seq[..prefix + a_f].to_vec();
        let r_seq = sequtil::revcomp(&ins.seq[len - suffix - a_r..]);
        let base = short_name(&name);
        let fp = mk_primer(
            &format!("{}_F", base),
            f_seq,
            &name,
            a_f,
            format!("5' arm {} bp to {} ({})", prefix, junctions[k].left, junctions[k].sequence),
        );
        let rp = mk_primer(
            &format!("{}_R", base),
            r_seq,
            &name,
            a_r,
            format!("5' arm {} bp to {} ({})", suffix, junctions[k + 1].right, junctions[k + 1].sequence),
        );
        amplicons.push((format!("{} insert ({})", name, len), ins.clone(), fp, rp, ins.seq.clone()));
    }

    // --- validate: in-silico PCR then re-assembly from the amplicons ---
    let mut amplicon_docs: Vec<DnaDoc> = Vec::new();
    for (aname, tmpl, fp, rp, expected) in &amplicons {
        res.primers.push(fp.clone());
        res.primers.push(rp.clone());
        let ev = cloning::evaluate_pcr(tmpl, &fp.sequence, &rp.sequence, None);
        let ok = ev.ok && ev.product.as_ref().map(|p| p.seq.eq_ignore_ascii_case(expected)).unwrap_or(false);
        let detail = match &ev.product {
            Some(p) if ok => format!("{} bp amplicon from {}", p.seq.len(), tmpl.display_name()),
            Some(p) => format!("unexpected product ({} bp, expected {} bp)", p.seq.len(), expected.len()),
            None => ev.messages.join("; "),
        };
        res.validations.push(Validation { label: format!("In-silico PCR: {}", aname), ok, detail });
        let prog = PcrProgram::from_primer_tm(fp.tm, rp.tm, expected.len(), 30, false);
        res.programs.push((aname.clone(), prog));
        if let Some(p) = &ev.product {
            let mut d = DnaDoc::new(0, &format!("{}.pcr", short_name(aname)), p.seq.clone());
            d.topology = Topology::Linear;
            amplicon_docs.push(d);
        }
    }
    if res.validations.iter().all(|v| v.ok) && amplicon_docs.len() == amplicons.len() && amplicon_docs.len() >= 2 {
        let bb = amplicon_docs[0].clone();
        let ins_docs: Vec<&DnaDoc> = amplicon_docs[1..].iter().collect();
        let check = crate::homology::evaluate_homology(&bb, &ins_docs, opts);
        let ok = check.ok && check.product.as_ref().map(|p| cyclic_eq(&p.seq, &product.seq)).unwrap_or(false);
        let detail = match &check.product {
            Some(p) if ok => format!("{} bp circular product identical to the designed assembly", p.seq.len()),
            Some(p) => format!("assembled {} bp, which differs from the designed {} bp product", p.seq.len(), product.seq.len()),
            None => check.messages.join("; "),
        };
        res.validations.push(Validation { label: "Gibson assembly of the PCR products".to_string(), ok, detail });
        res.ok = ok && res.validations.iter().all(|v| v.ok);
    } else {
        res.validations.push(Validation {
            label: "Gibson assembly of the PCR products".to_string(),
            ok: false,
            detail: "not every amplicon passed the in-silico PCR".to_string(),
        });
        res.ok = false;
    }

    // --- workflow ---
    let mut steps: Vec<String> = Vec::new();
    for (i, (aname, _, fp, rp, expected)) in amplicons.iter().enumerate() {
        let prog = &res.programs[i].1;
        steps.push(format!(
            "PCR — amplify {} with {} and {}: {} (amplicon {} bp).",
            aname,
            fp.name,
            rp.name,
            prog.text(),
            expected.len() + fp.tail.len() + rp.tail.len() + 0 * fp.anneal_len
        ));
    }
    steps.push("Purify the PCR products (spin column or gel) and measure their concentration.".to_string());
    if let Some(p) = product.junctions.first() {
        let _ = p;
    }
    let jtxt: Vec<String> = junctions.iter().map(|j| format!("{} → {} ({} bp, {})", j.left, j.right, j.overlap, j.sequence)).collect();
    steps.push(format!(
        "Gibson assembly — combine the backbone and inserts at a 1:2 vector:insert molar ratio (0.02–0.1 pmol backbone) with Gibson master mix: 50 °C for 15–60 min, then hold at 4 °C. Homology arms: {}.",
        jtxt.join("; ")
    ));
    steps.push("Transform 2–5 µL of the reaction into chemically competent E. coli (heat shock 42 °C, 45 s), recover in SOC for 1 h and plate on the selection antibiotic.".to_string());
    steps.push(format!("Verify clones by colony PCR or sequencing; expected product: {} ({} bp, circular).", product_name(eval, &vname), product.seq.len()));
    res.steps = steps;
    res.title = format!("Gibson assembly: {} ({} bp)", product_name(eval, &vname), product.seq.len());
    res
}

fn product_name(eval: &HomologyEval, _vector: &str) -> String {
    if eval.fragment_names.len() <= 1 {
        "product".to_string()
    } else {
        format!("{} + {}", eval.fragment_names[0], eval.fragment_names[1..].join(" + "))
    }
}

fn short_name(display: &str) -> String {
    let s: String = display
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '_' || c == '-' { c } else if c.is_whitespace() { '_' } else { '_' })
        .collect();
    let t = s.trim_matches('_').to_string();
    if t.is_empty() {
        "frag".to_string()
    } else {
        t.chars().take(18).collect()
    }
}

// ---------------------------------------------------------------------
// Golden Gate assembly primers
// ---------------------------------------------------------------------

/// Enzyme geometry for primer tails: recognition site, spacer length and overhang length.
struct TypeIis {
    name: String,
    site: Vec<u8>,
    spacer: usize,
    oh_len: usize,
}

fn type_iis(name: &str) -> Option<TypeIis> {
    let e = enzymes::enzyme_by_name(name)?;
    if !e.is_type_iis() || e.is_blunt() || !e.is_five_prime() {
        return None;
    }
    let top = e.top_offset() as usize;
    let bottom = e.bottom_offset() as usize;
    if top < e.site_len() || bottom <= top {
        return None;
    }
    Some(TypeIis { name: e.name.to_string(), site: e.site.as_bytes().to_vec(), spacer: top - e.site_len(), oh_len: bottom - top })
}

/// Design PCR primers for a Golden Gate assembly that has already been evaluated (`eval.ok`).
/// Every fragment of the product gets a primer pair that adds the Type IIS sites and 4-nt
/// overhangs at both ends of its amplicon; the design is validated by in-silico PCR of every
/// fragment and by running `cloning::evaluate_golden_gate` on the amplicons.
pub fn design_gg_primers(eval: &GgEval, parts: &[&DnaDoc], enzyme_name: &str) -> DesignResult {
    let mut res = DesignResult {
        strategy: Strategy::GoldenGate,
        enzyme: enzyme_name.to_string(),
        title: format!("Golden Gate ({}) assembly primers", enzyme_name),
        primers: Vec::new(),
        programs: Vec::new(),
        steps: Vec::new(),
        validations: Vec::new(),
        ok: false,
        product_len: 0,
        messages: Vec::new(),
        diagnostics: Vec::new(),
    };
    // Read-only facts from the assembly evaluation shown beside the validation report.
    res.diagnostics = eval.diagnostics.clone();
    let Some(enz) = type_iis(enzyme_name) else {
        res.messages.push(format!("{} is not a Type IIS enzyme leaving 5' overhangs.", enzyme_name));
        return res;
    };
    let Some(product) = &eval.product else {
        res.messages.extend(eval.messages.iter().cloned());
        return res;
    };
    if !eval.ok {
        res.messages.extend(eval.messages.iter().cloned());
        return res;
    }
    res.product_len = product.seq.len();
    res.title = format!("Golden Gate ({}) assembly: {} bp circular product", enz.name, product.seq.len());

    // fragments in product order
    let frags: Vec<&cloning::GgFragment> = product.order.iter().map(|&i| &eval.fragments[i]).collect();
    if frags.is_empty() {
        res.messages.push("The assembly has no fragments.".to_string());
        return res;
    }
    let spacer = vec![b'N'; enz.spacer]; // filled with A: any base works between site and overhang
    let spacer: Vec<u8> = spacer.iter().map(|_| b'A').collect();
    let mut amplicons: Vec<(String, DnaDoc, DesignedPrimer, DesignedPrimer, Vec<u8>)> = Vec::new();
    for (fi, f) in frags.iter().enumerate() {
        let part = parts[f.part_idx];
        let plen = part.seq.len();
        let circular = part.is_circular();
        let len = f.seq.len();
        let fname = format!("{}_frag{}", short_name(&part.display_name()), fi + 1);
        // the fragment sequence must be a contiguous slice of its part (wrapping if circular)
        let slice_ok = (0..len).all(|k| base_at(&part.seq, f.src_start as isize + k as isize, circular) == f.seq[k].to_ascii_uppercase());
        if !slice_ok || len < MIN_ANNEAL + 12 {
            res.messages.push(format!("{} ({} bp) is not a plain slice of {}; prepare it directly instead of by PCR.", fname, len, part.display_name()));
            continue;
        }
        let a_f = choose_anneal_len(|l| primer_tm(&f.seq[..l]), len.min(MAX_ANNEAL));
        let a_r = choose_anneal_len(|l| primer_tm(&sequtil::revcomp(&f.seq[len - l..])), len.min(MAX_ANNEAL));
        let start_oh = f.start_oh.to_ascii_uppercase();
        let end_oh = f.end_oh.to_ascii_uppercase();
        let mut f_seq = Vec::new();
        f_seq.extend_from_slice(&enz.site);
        f_seq.extend_from_slice(&spacer);
        f_seq.extend_from_slice(&f.seq[..a_f]); // starts with the start overhang
        let mut r_seq = Vec::new();
        r_seq.extend_from_slice(&enz.site);
        r_seq.extend_from_slice(&spacer);
        // the overhang on the bottom strand is the reverse complement of the top-strand 4-mer
        r_seq.extend_from_slice(&sequtil::revcomp(end_oh.as_bytes()));
        r_seq.extend_from_slice(&sequtil::revcomp(&f.seq[len - a_r..]));
        let fp = mk_primer(
            &format!("{}_F", short_name(&part.display_name())),
            f_seq,
            &part.display_name(),
            a_f,
            format!("{} site + {} overhang", enz.name, start_oh),
        );
        let rp = mk_primer(
            &format!("{}_R", short_name(&part.display_name())),
            r_seq,
            &part.display_name(),
            a_r,
            format!("{} site + {} overhang", enz.name, end_oh),
        );
        let mut expected = f.seq.clone();
        expected.make_ascii_uppercase();
        amplicons.push((format!("{} fragment {} ({} bp)", part.display_name(), fi + 1, len), (*part).clone(), fp, rp, expected));
    }
    if amplicons.len() != frags.len() {
        res.validations.push(Validation { label: "Golden Gate of the amplicons".to_string(), ok: false, detail: "not every fragment could be assigned primers".to_string() });
        return res;
    }

    let mut amplicon_docs: Vec<DnaDoc> = Vec::new();
    for (aname, tmpl, fp, rp, expected) in &amplicons {
        res.primers.push(fp.clone());
        res.primers.push(rp.clone());
        let ev = cloning::evaluate_pcr(tmpl, &fp.sequence, &rp.sequence, None);
        let mut ok = ev.ok && ev.product.is_some();
        let mut detail = match &ev.product {
            Some(p) => format!("{} bp amplicon (+{} bp of {} sites and spacers)", p.seq.len(), fp.tail.len() + rp.tail.len() - 0 + 0, enz.name),
            None => ev.messages.join("; "),
        };
        if let Some(p) = &ev.product {
            // the amplicon must contain the fragment between its two sites and start/end as designed
            let core_start = enz.site.len() + enz.spacer;
            let core_end = p.seq.len() - (enz.site.len() + enz.spacer + enz.oh_len);
            if core_end <= core_start || !p.seq[core_start..core_end].eq_ignore_ascii_case(expected) {
                ok = false;
                detail = "the amplicon body does not match the fragment".to_string();
            }
        }
        res.validations.push(Validation { label: format!("In-silico PCR: {}", aname), ok, detail });
        let prog = PcrProgram::from_primer_tm(fp.tm, rp.tm, expected.len(), 30, false);
        res.programs.push((aname.clone(), prog));
        if let Some(p) = &ev.product {
            let mut d = DnaDoc::new(0, &format!("{}.pcr", short_name(aname)), p.seq.clone());
            d.topology = Topology::Linear;
            amplicon_docs.push(d);
        }
    }
    if amplicon_docs.len() == amplicons.len() && res.validations.iter().all(|v| v.ok) {
        let refs: Vec<&DnaDoc> = amplicon_docs.iter().collect();
        let check = cloning::evaluate_golden_gate(&refs, &enz.name);
        let ok = check.ok && check.product.as_ref().map(|p| cyclic_eq(&p.seq, &product.seq)).unwrap_or(false);
        let detail = match &check.product {
            Some(p) if ok => format!("{} bp circular product identical to the designed assembly ({} fragments)", p.seq.len(), check.product.as_ref().unwrap().order.len()),
            Some(p) => format!("assembled {} bp, which differs from the designed {} bp product", p.seq.len(), product.seq.len()),
            None => check.messages.join("; "),
        };
        res.validations.push(Validation { label: format!("Golden Gate ({}) assembly of the PCR products", enz.name), ok, detail });
    } else {
        res.validations.push(Validation { label: format!("Golden Gate ({}) assembly of the PCR products", enz.name), ok: false, detail: "not every amplicon passed the in-silico PCR".to_string() });
    }
    res.ok = res.validations.iter().all(|v| v.ok) && !res.validations.is_empty();

    // workflow
    let mut steps: Vec<String> = Vec::new();
    for (i, (aname, _, fp, rp, expected)) in amplicons.iter().enumerate() {
        let prog = &res.programs[i].1;
        steps.push(format!("PCR — amplify {} with {} and {}: {}.", aname, fp.name, rp.name, prog.text()));
        let _ = expected;
    }
    steps.push(format!("Optional: digest the PCR mix with DpnI (37 °C, 30 min) to remove the plasmid template, then purify the amplicons and measure their concentration."));
    steps.push(format!(
        "Golden Gate reaction — equimolar pool of all fragments (30–50 fmol each) in T4 DNA ligase buffer with {} and T4 DNA ligase: 30–50 cycles of 37 °C 2 min / 16 °C 2 min (or 37 °C 60 min), then 60 °C 5 min and 80 °C 5 min.",
        enz.name
    ));
    steps.push("Transform 2–5 µL into chemically competent E. coli, recover and plate on the selection antibiotic.".to_string());
    steps.push(format!(
        "Verify clones by colony PCR or sequencing; expected product: {} bp circular plasmid built from {} fragments (overhangs: {}).",
        product.seq.len(),
        frags.len(),
        frags.iter().map(|f| f.start_oh.to_ascii_uppercase()).collect::<Vec<_>>().join(" · ")
    ));
    res.steps = steps;
    res
}

// ---------------------------------------------------------------------
// Mutagenesis from a protein change (e.g. "L72M")
// ---------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProteinMutation {
    pub from: char,
    /// 1-based residue position in the feature's translation.
    pub pos: usize,
    pub to: char,
}

impl ProteinMutation {
    pub fn label(&self) -> String {
        format!("{}{}{}", self.from, self.pos, self.to)
    }
}

/// Parse a protein change such as `L72M`, `p.L72M`, `R100*` or `*100Q`.
pub fn parse_protein_mutation(input: &str) -> Result<ProteinMutation, String> {
    let s = input.trim();
    let s = s.strip_prefix("p.").unwrap_or(s);
    let mut chars = s.chars();
    let from = chars.next().ok_or_else(|| "Enter a protein change such as L72M.".to_string())?;
    let rest: String = chars.collect();
    let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
    let to_s: String = rest[digits.len()..].to_string();
    if digits.is_empty() || to_s.chars().count() != 1 {
        return Err(format!("\"{}\" is not a protein change — use the form L72M (reference residue, position, new residue).", input.trim()));
    }
    let from = from.to_ascii_uppercase();
    let to = to_s.chars().next().unwrap().to_ascii_uppercase();
    let aa_ok = |c: char| c == '*' || "ACDEFGHIKLMNPQRSTVWY".contains(c);
    if !aa_ok(from) || !aa_ok(to) {
        return Err(format!("\"{}\" contains an unknown amino-acid letter (use one-letter codes, * for a stop).", input.trim()));
    }
    let pos: usize = digits.parse().map_err(|_| format!("\"{}\": the position is too large.", input.trim()))?;
    if pos == 0 {
        return Err("Residue positions start at 1.".to_string());
    }
    if from == to {
        return Err(format!("{}{} is the same residue — nothing to mutate.", from, pos));
    }
    Ok(ProteinMutation { from, pos, to })
}

/// The codon table: amino acid → codons.
fn codons_for(aa: char) -> &'static [&'static str] {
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
        _ => &[],
    }
}

/// Codon for `to` that differs from `original` in as few bases as possible.
pub fn best_codon(original: &[u8], to: char) -> Option<[u8; 3]> {
    let mut best: Option<([u8; 3], usize)> = None;
    for c in codons_for(to) {
        let cb = c.as_bytes();
        let d = (0..3).filter(|&i| !original[i].eq_ignore_ascii_case(&cb[i])).count();
        if best.map(|(_, bd)| d < bd).unwrap_or(true) {
            best = Some(([cb[0], cb[1], cb[2]], d));
        }
        if d == 1 {
            break;
        }
    }
    best.map(|(c, _)| c)
}

/// Species codon-usage tables for choosing the codon of the new residue in mutagenesis designs
/// (most frequent codon per amino acid). `None` in [`best_codon_with`] means "minimal change":
/// the codon that differs from the original in as few bases as possible.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CodonSpecies {
    Ecoli,
    Human,
    Mouse,
    Rat,
    Yeast,
    Pombe,
    Fly,
    Zebrafish,
    Worm,
    Arabidopsis,
}

impl CodonSpecies {
    pub const ALL: [CodonSpecies; 10] = [
        CodonSpecies::Ecoli,
        CodonSpecies::Human,
        CodonSpecies::Mouse,
        CodonSpecies::Rat,
        CodonSpecies::Yeast,
        CodonSpecies::Pombe,
        CodonSpecies::Fly,
        CodonSpecies::Zebrafish,
        CodonSpecies::Worm,
        CodonSpecies::Arabidopsis,
    ];

    /// Stable code stored in the settings file.
    pub fn code(self) -> &'static str {
        match self {
            CodonSpecies::Ecoli => "ecoli",
            CodonSpecies::Human => "human",
            CodonSpecies::Mouse => "mouse",
            CodonSpecies::Rat => "rat",
            CodonSpecies::Yeast => "yeast",
            CodonSpecies::Pombe => "pombe",
            CodonSpecies::Fly => "fly",
            CodonSpecies::Zebrafish => "zebrafish",
            CodonSpecies::Worm => "worm",
            CodonSpecies::Arabidopsis => "arabidopsis",
        }
    }

    pub fn from_code(s: &str) -> Option<CodonSpecies> {
        let low = s.trim().to_ascii_lowercase().replace(['.', '_', '-', ' '], "");
        match low.as_str() {
            "ecoli" | "e" | "ec" | "escherichiacoli" => Some(CodonSpecies::Ecoli),
            "human" | "hs" | "homo" | "homosapiens" => Some(CodonSpecies::Human),
            "mouse" | "mm" | "mus" | "musmusculus" => Some(CodonSpecies::Mouse),
            "rat" | "rn" | "rattus" | "rattusnorvegicus" => Some(CodonSpecies::Rat),
            "yeast" | "sc" | "sce" | "scerevisiae" | "saccharomycescerevisiae" => Some(CodonSpecies::Yeast),
            "pombe" | "sp" | "schizosaccharomycespombe" => Some(CodonSpecies::Pombe),
            "fly" | "dm" | "drosophila" | "drosophilamelanogaster" => Some(CodonSpecies::Fly),
            "zebrafish" | "dr" | "danio" | "daniorerio" => Some(CodonSpecies::Zebrafish),
            "worm" | "ce" | "elegans" | "caenorhabditiselegans" => Some(CodonSpecies::Worm),
            "arabidopsis" | "at" | "thaliana" | "arabidopsisthaliana" => Some(CodonSpecies::Arabidopsis),
            _ => None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            CodonSpecies::Ecoli => "E. coli",
            CodonSpecies::Human => "Human",
            CodonSpecies::Mouse => "Mouse",
            CodonSpecies::Rat => "Rat",
            CodonSpecies::Yeast => "S. cerevisiae",
            CodonSpecies::Pombe => "S. pombe",
            CodonSpecies::Fly => "D. melanogaster",
            CodonSpecies::Zebrafish => "Zebrafish",
            CodonSpecies::Worm => "C. elegans",
            CodonSpecies::Arabidopsis => "A. thaliana",
        }
    }

    /// Most frequent codon for an amino acid (one-letter code, `*` for stop) in this species.
    pub fn preferred(self, aa: char) -> Option<[u8; 3]> {
        let table: &[(char, &[u8; 3])] = match self {
            CodonSpecies::Ecoli => &[
                ('A', b"GCT"), ('C', b"TGC"), ('D', b"GAT"), ('E', b"GAA"), ('F', b"TTC"), ('G', b"GGT"), ('H', b"CAT"), ('I', b"ATT"), ('K', b"AAA"), ('L', b"CTG"),
                ('M', b"ATG"), ('N', b"AAC"), ('P', b"CCG"), ('Q', b"CAG"), ('R', b"CGT"), ('S', b"TCT"), ('T', b"ACC"), ('V', b"GTT"), ('W', b"TGG"), ('Y', b"TAT"), ('*', b"TAA"),
            ],
            CodonSpecies::Human | CodonSpecies::Mouse | CodonSpecies::Rat => &[
                ('A', b"GCC"), ('C', b"TGC"), ('D', b"GAC"), ('E', b"GAG"), ('F', b"TTC"), ('G', b"GGC"), ('H', b"CAC"), ('I', b"ATC"), ('K', b"AAG"), ('L', b"CTG"),
                ('M', b"ATG"), ('N', b"AAC"), ('P', b"CCC"), ('Q', b"CAG"), ('R', b"CGG"), ('S', b"AGC"), ('T', b"ACC"), ('V', b"GTG"), ('W', b"TGG"), ('Y', b"TAC"), ('*', b"TGA"),
            ],
            CodonSpecies::Yeast => &[
                ('A', b"GCT"), ('C', b"TGT"), ('D', b"GAT"), ('E', b"GAA"), ('F', b"TTC"), ('G', b"GGT"), ('H', b"CAT"), ('I', b"ATT"), ('K', b"AAA"), ('L', b"TTG"),
                ('M', b"ATG"), ('N', b"AAT"), ('P', b"CCA"), ('Q', b"CAA"), ('R', b"AGA"), ('S', b"TCT"), ('T', b"ACT"), ('V', b"GTT"), ('W', b"TGG"), ('Y', b"TAT"), ('*', b"TAA"),
            ],
            CodonSpecies::Pombe => &[
                ('A', b"GCT"), ('C', b"TGT"), ('D', b"GAT"), ('E', b"GAA"), ('F', b"TTT"), ('G', b"GGT"), ('H', b"CAT"), ('I', b"ATT"), ('K', b"AAA"), ('L', b"CTT"),
                ('M', b"ATG"), ('N', b"AAT"), ('P', b"CCA"), ('Q', b"CAA"), ('R', b"AGA"), ('S', b"TCT"), ('T', b"ACT"), ('V', b"GTT"), ('W', b"TGG"), ('Y', b"TAT"), ('*', b"TAA"),
            ],
            CodonSpecies::Fly => &[
                ('A', b"GCC"), ('C', b"TGC"), ('D', b"GAC"), ('E', b"GAG"), ('F', b"TTC"), ('G', b"GGC"), ('H', b"CAC"), ('I', b"ATC"), ('K', b"AAG"), ('L', b"CTG"),
                ('M', b"ATG"), ('N', b"AAC"), ('P', b"CCC"), ('Q', b"CAG"), ('R', b"CGC"), ('S', b"AGC"), ('T', b"ACC"), ('V', b"GTC"), ('W', b"TGG"), ('Y', b"TAC"), ('*', b"TAA"),
            ],
            CodonSpecies::Zebrafish => &[
                ('A', b"GCC"), ('C', b"TGC"), ('D', b"GAC"), ('E', b"GAG"), ('F', b"TTC"), ('G', b"GGC"), ('H', b"CAC"), ('I', b"ATC"), ('K', b"AAG"), ('L', b"CTG"),
                ('M', b"ATG"), ('N', b"AAC"), ('P', b"CCC"), ('Q', b"CAG"), ('R', b"CGC"), ('S', b"AGC"), ('T', b"ACC"), ('V', b"GTG"), ('W', b"TGG"), ('Y', b"TAC"), ('*', b"TGA"),
            ],
            CodonSpecies::Worm => &[
                ('A', b"GCT"), ('C', b"TGC"), ('D', b"GAT"), ('E', b"GAA"), ('F', b"TTC"), ('G', b"GGA"), ('H', b"CAT"), ('I', b"ATT"), ('K', b"AAA"), ('L', b"CTG"),
                ('M', b"ATG"), ('N', b"AAT"), ('P', b"CCA"), ('Q', b"CAA"), ('R', b"CGC"), ('S', b"TCT"), ('T', b"ACC"), ('V', b"GTT"), ('W', b"TGG"), ('Y', b"TAC"), ('*', b"TAA"),
            ],
            CodonSpecies::Arabidopsis => &[
                ('A', b"GCT"), ('C', b"TGC"), ('D', b"GAT"), ('E', b"GAG"), ('F', b"TTC"), ('G', b"GGT"), ('H', b"CAT"), ('I', b"ATT"), ('K', b"AAG"), ('L', b"CTG"),
                ('M', b"ATG"), ('N', b"AAC"), ('P', b"CCA"), ('Q', b"CAG"), ('R', b"AGA"), ('S', b"TCT"), ('T', b"ACC"), ('V', b"GTT"), ('W', b"TGG"), ('Y', b"TAC"), ('*', b"TGA"),
            ],
        };
        table.iter().find(|(a, _)| *a == aa).map(|(_, c)| **c)
    }
}

/// Codon for `to` given a species preference (its most frequent codon) — or, with `None`, the
/// codon that differs from the original in as few bases as possible.
pub fn best_codon_with(original: &[u8], to: char, species: Option<CodonSpecies>) -> Option<[u8; 3]> {
    match species {
        Some(sp) => sp.preferred(to),
        None => best_codon(original, to),
    }
}

/// Everything needed to build mutagenesis primers: where the codon sits and what it becomes.
#[derive(Clone, Debug)]
pub struct MutPlan {
    pub mutation: ProteinMutation,
    /// 0-based doc position of each of the three codon bases (top strand).
    pub codon_doc_pos: [usize; 3],
    pub old_codon: [u8; 3],
    pub new_codon: [u8; 3],
    /// Top-strand base substitutions actually needed: (doc position, old base, new base).
    pub edits: Vec<(usize, u8, u8)>,
    /// 1-based coding DNA positions of the changed bases (feature-relative).
    pub c_positions: Vec<usize>,
    /// 0-based coding DNA index of the first codon base within the feature DNA.
    pub dna_idx: usize,
}

/// Map a 0-based index in the feature's transcription-order DNA back to a 0-based top-strand
/// document position.
pub fn feature_dna_index_to_doc(f: &Feature, seq_len: usize, dna_idx: usize) -> Option<usize> {
    let mut pieces: Vec<(usize, usize)> = Vec::new();
    for seg in &f.segments {
        for (a, b) in sequtil::range_pieces(seg.start, seg.end, seq_len) {
            let (a, b) = (a.min(seq_len), b.min(seq_len));
            if b > a {
                pieces.push((a, b));
            }
        }
    }
    let total: usize = pieces.iter().map(|(a, b)| b - a).sum();
    if dna_idx >= total {
        return None;
    }
    let mut k = dna_idx;
    let mut reverse = f.directionality == 2;
    if reverse {
        k = total - 1 - dna_idx;
    }
    let mut acc = 0usize;
    for (a, b) in &pieces {
        let l = b - a;
        if k < acc + l {
            let within = k - acc; // 0-based from the 5' (left) end of the piece
            return Some(a + within);
        }
        acc += l;
    }
    None
}

/// Options for mutagenesis primer design.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MutagenesisOptions {
    /// Species whose most frequent codon is used for the new residue (`None` = minimal change).
    pub species: Option<CodonSpecies>,
    /// Skip the check that the stated reference residue matches the sequence ("Ignore WT").
    pub ignore_wt: bool,
}

impl Default for MutagenesisOptions {
    fn default() -> Self {
        MutagenesisOptions { species: None, ignore_wt: false }
    }
}

/// Check that `feature` can carry the mutation and work out the codon change (minimal-change codon).
pub fn plan_mutation(doc: &DnaDoc, feature: &Feature, pm: &ProteinMutation) -> Result<MutPlan, String> {
    plan_mutation_opts(doc, feature, pm, MutagenesisOptions::default())
}

/// Like [`plan_mutation`], choosing the new codon from a species' codon usage when `species` is
/// given (its most frequent codon for the new residue); `None` picks the minimal-change codon.
pub fn plan_mutation_with(doc: &DnaDoc, feature: &Feature, pm: &ProteinMutation, species: Option<CodonSpecies>) -> Result<MutPlan, String> {
    plan_mutation_opts(doc, feature, pm, MutagenesisOptions { species, ..MutagenesisOptions::default() })
}

/// Work out the codon change for a protein mutation with full options. With `ignore_wt` the
/// reference residue is not checked against the sequence: the mutation is applied at the given
/// position whatever residue is there (the label then uses the residue actually found).
pub fn plan_mutation_opts(doc: &DnaDoc, feature: &Feature, pm: &ProteinMutation, opts: MutagenesisOptions) -> Result<MutPlan, String> {
    let mut pm = pm.clone();
    if !(feature.is_cds() || feature.qualifier("translation").is_some() || feature.segments.iter().any(|s| s.translated)) {
        return Err(format!("{} is not a coding (CDS) feature — protein changes need a CDS.", feature.name));
    }
    let dna = crate::mutations::feature_dna(feature, &doc.seq, doc.len());
    let skip = feature.qualifier("codon_start").and_then(|v| v.trim().parse::<usize>().ok()).unwrap_or(1).saturating_sub(1);
    let frame = skip % 3;
    let proto = crate::mutations::translate_feature(feature, &dna);
    let prot_chars: Vec<char> = proto.chars().collect();
    let codon_index = pm.pos - 1;
    if codon_index >= prot_chars.len() {
        return Err(format!(
            "{} has {} residues ({}); {}{} is outside the protein.",
            feature.name,
            prot_chars.iter().take_while(|c| **c != '*').count(),
            if prot_chars.len() > 1 && *prot_chars.last().unwrap() == '*' { format!("{} aa + stop", prot_chars.len() - 1) } else { format!("{} aa", prot_chars.len()) },
            pm.from,
            pm.pos
        ));
    }
    let actual = prot_chars[codon_index];
    if actual != pm.from {
        if !opts.ignore_wt {
            return Err(format!("Residue {} of {} is {} ({}), not {} — check the reference residue (or tick Ignore WT to mutate this position anyway).", pm.pos, feature.name, actual, pm.label(), pm.from));
        }
        pm.from = actual;
    }
    let dna_idx = frame + 3 * codon_index;
    if dna_idx + 3 > dna.len() {
        return Err(format!("Codon {} of {} is incomplete.", pm.pos, feature.name));
    }
    let old_codon = [dna[dna_idx].to_ascii_uppercase(), dna[dna_idx + 1].to_ascii_uppercase(), dna[dna_idx + 2].to_ascii_uppercase()];
    let new_codon = best_codon_with(&old_codon, pm.to, opts.species).ok_or_else(|| format!("No codon for {}", pm.to))?;
    let mut codon_doc_pos = [0usize; 3];
    let mut edits = Vec::new();
    let mut c_positions = Vec::new();
    let reverse = feature.directionality == 2;
    for j in 0..3 {
        let dpos = feature_dna_index_to_doc(feature, doc.len(), dna_idx + j).ok_or_else(|| "Could not map the codon onto the sequence.".to_string())?;
        codon_doc_pos[j] = dpos;
        let old_top = doc.seq[dpos].to_ascii_uppercase();
        let new_top = if reverse { sequtil::complement_base(new_codon[j]) } else { new_codon[j] };
        if old_top != new_top {
            edits.push((dpos, old_top, new_top));
            c_positions.push(dna_idx + j + 1);
        }
    }
    Ok(MutPlan { mutation: pm, codon_doc_pos, old_codon, new_codon, edits, c_positions, dna_idx })
}

/// The document with the mutation applied (substitutions only, same length).
pub fn mutated_doc(doc: &DnaDoc, plan: &MutPlan) -> DnaDoc {
    let mut m = doc.clone();
    for &(pos, _, to) in &plan.edits {
        m.seq[pos] = to;
    }
    m
}

fn edit_str(plan: &MutPlan) -> String {
    plan.edits.iter().map(|&(_, from, to)| format!("{}{}>{}", plan.c_positions[0], from as char, to as char)).collect::<Vec<_>>().join(" ")
}

/// Gibson mutagenesis: whole-plasmid inverse PCR with back-to-back primers (the forward primer
/// carries the mutation and a 5' tail duplicating the last bases of the product), followed by
/// Gibson circularisation of the linear amplicon. Validated by in-silico PCR and by checking the
/// terminal homology and the assembled sequence against the mutated plasmid.
pub fn design_mutagenesis_gibson(doc: &DnaDoc, feature: &Feature, plan: &MutPlan) -> DesignResult {
    let mut res = DesignResult {
        strategy: Strategy::Gibson,
        enzyme: String::new(),
        title: format!("Gibson mutagenesis: {} {}", feature.name, plan.mutation.label()),
        primers: Vec::new(),
        programs: Vec::new(),
        steps: Vec::new(),
        validations: Vec::new(),
        ok: false,
        product_len: doc.len(),
        messages: Vec::new(),
        diagnostics: Vec::new(),
    };
    if !doc.is_circular() {
        res.messages.push("Whole-plasmid inverse PCR needs a circular plasmid template.".to_string());
        return res;
    }
    let len = doc.len();
    let mdoc = mutated_doc(doc, plan);
    let lo = plan.codon_doc_pos.iter().copied().min().unwrap();
    let hi = plan.codon_doc_pos.iter().copied().max().unwrap();
    if len < 120 {
        res.messages.push("The plasmid is too small for whole-plasmid mutagenesis primers.".to_string());
        return res;
    }
    let ov = GIBSON_OVERLAP.min(len / 6); // terminal homology for circularisation
    let flank3 = choose_anneal_len(|l| primer_tm(&slice_circ(&doc.seq, hi as isize + 1, l, true)), 24.min(len / 4));
    let flank5 = MUT_FLANK_5.min(len / 4);
    let a = lo as isize - flank5 as isize; // 5' start of the annealing part on the top strand
    let rev_len = choose_anneal_len(|l| primer_tm(&sequtil::revcomp(&slice_circ(&doc.seq, a - l as isize, l, true))), 24.min(len / 4));
    // forward primer: [overlap tail] [template a..lo] [mutated codon] [template hi+1..hi+1+flank3]
    let mut f_seq: Vec<u8> = Vec::new();
    f_seq.extend_from_slice(&slice_circ(&doc.seq, a - ov as isize, ov, true));
    f_seq.extend_from_slice(&slice_circ(&doc.seq, a, flank5, true));
    // the three codon bases in top-strand order (codon_doc_pos is in coding order, which is the
    // reverse of the top-strand order for a reverse-strand CDS)
    let mut codon_positions = plan.codon_doc_pos;
    codon_positions.sort_unstable();
    for pos in codon_positions {
        // take the (possibly mutated) base at this codon position
        let base = if (pos as isize) >= a && (pos as isize) < hi as isize + 1 + flank3 as isize { mdoc.seq[pos] } else { doc.seq[pos] };
        f_seq.push(base);
    }
    f_seq.extend_from_slice(&slice_circ(&doc.seq, hi as isize + 1, flank3, true));
    // reverse primer: reverse complement of the rev_len bases just upstream of a
    let r_seq = sequtil::revcomp(&slice_circ(&doc.seq, a - rev_len as isize, rev_len, true));
    let stem = short_name(&doc.stem());
    let fp = mk_primer(&format!("{}_Mut_F", stem), f_seq, &doc.display_name(), flank3, format!("{} ({} → {}), plus {} bp Gibson overlap", plan.mutation.label(), String::from_utf8_lossy(&plan.old_codon), String::from_utf8_lossy(&plan.new_codon), ov));
    let rp = mk_primer(&format!("{}_Mut_R", stem), r_seq, &doc.display_name(), rev_len, "back-to-back across the mutation (whole-plasmid PCR)".to_string());
    res.primers.push(fp.clone());
    res.primers.push(rp.clone());

    // --- in-silico PCR ---
    let ev = cloning::evaluate_pcr(doc, &fp.sequence, &rp.sequence, None);
    let expected_len = len + ov;
    let mut pcr_ok = false;
    let mut detail = ev.messages.join("; ");
    if let Some(p) = &ev.product {
        let circular = p.seq[..ov].eq_ignore_ascii_case(&p.seq[p.seq.len() - ov..]);
        let core = &p.seq[..p.seq.len() - ov];
        let same = cyclic_eq(core, &mdoc.seq);
        pcr_ok = ev.ok && p.seq.len() == expected_len && circular && same;
        detail = if pcr_ok {
            format!("{} bp linear amplicon ({} bp plasmid + {} bp terminal overlap); carries {} ({}, c.{})", p.seq.len(), len, ov, plan.mutation.label(), String::from_utf8_lossy(&plan.new_codon), edit_str(plan))
        } else if !same {
            "the amplicon does not match the mutated plasmid".to_string()
        } else if !circular {
            "the amplicon ends do not share the Gibson overlap".to_string()
        } else {
            format!("unexpected amplicon length {} bp (expected {} bp)", p.seq.len(), expected_len)
        };
    }
    res.validations.push(Validation { label: "In-silico PCR: whole-plasmid inverse PCR".to_string(), ok: pcr_ok, detail });
    let prog = PcrProgram::from_primer_tm(fp.tm, rp.tm, expected_len, 25, true);
    res.programs.push((format!("{} whole plasmid", doc.display_name()), prog.clone()));
    let mut asm_ok = false;
    let mut asm_detail = "PCR failed".to_string();
    if let Some(p) = &ev.product {
        let ov_ok = p.seq.len() >= 2 * ov && p.seq[..ov].eq_ignore_ascii_case(&p.seq[p.seq.len() - ov..]);
        let assembled = &p.seq[..p.seq.len().saturating_sub(ov)];
        asm_ok = pcr_ok && ov_ok && cyclic_eq(assembled, &mdoc.seq);
        asm_detail = if asm_ok {
            format!("{} bp terminal overlap → circular {} bp plasmid identical to the mutant ({}); {}", ov, assembled.len(), plan.mutation.label(), summary_changes(doc, &mdoc))
        } else {
            "circularisation does not reproduce the mutant plasmid".to_string()
        };
    }
    res.validations.push(Validation { label: "Gibson circularisation of the amplicon".to_string(), ok: asm_ok, detail: asm_detail });
    res.ok = pcr_ok && asm_ok;
    res.title = format!("Gibson mutagenesis: {} {} ({}: {} → {})", feature.name, plan.mutation.label(), short_name(&doc.stem()), String::from_utf8_lossy(&plan.old_codon), String::from_utf8_lossy(&plan.new_codon));

    res.steps = vec![
        format!("Design: codon {} ({}) → {} ({}) = {}; DNA change {}.", plan.mutation.pos, String::from_utf8_lossy(&plan.old_codon), plan.mutation.to, String::from_utf8_lossy(&plan.new_codon), plan.mutation.label(), edit_str(plan)),
        format!("PCR — whole-plasmid inverse PCR on {} with {} and {}: {} ({} bp amplicon).", doc.display_name(), fp.name, rp.name, prog.text(), expected_len),
        format!("Digest with DpnI (37 °C, 30 min) to remove the methylated template plasmid, then purify the amplicon (column or gel)."),
        format!("Gibson circularisation — incubate the amplicon (0.05–0.2 pmol) with Gibson master mix at 50 °C for 15–60 min, then hold at 4 °C; the {} bp terminal overlap ({}) circularises the plasmid.", ov, String::from_utf8_lossy(&slice_circ(&doc.seq, a - ov as isize, ov, true))),
        "Transform 2–5 µL into chemically competent E. coli, recover and plate on the selection antibiotic.".to_string(),
        format!("Verify clones by sequencing the whole {} ({} bp); the product carries {} and is otherwise identical to {}.", feature.name, len, plan.mutation.label(), doc.display_name()),
    ];
    res
}

/// Amino-acid / nucleotide change summary between the template and mutant (reuses the feature
/// mutation labels when the baseline is available on the mutated doc's copy of the feature).
fn summary_changes(doc: &DnaDoc, mdoc: &DnaDoc) -> String {
    // compare the feature translation of the mutant with its original on the template
    for mf in &mdoc.features {
        if let Some(f0) = doc.features.iter().find(|f| f.id == mf.id && f.name == mf.name) {
            let a = crate::mutations::translate_feature(f0, &crate::mutations::feature_dna(f0, &doc.seq, doc.len()));
            let b = crate::mutations::translate_feature(mf, &crate::mutations::feature_dna(mf, &mdoc.seq, mdoc.len()));
            if a != b {
                let labels: Vec<String> = crate::mutations::aa_changes(&a, &b, false).iter().map(|c| c.label()).collect();
                if !labels.is_empty() {
                    return format!("protein change {}", labels.join(", "));
                }
            }
        }
    }
    String::new()
}

/// Golden Gate mutagenesis: the plasmid is split into two fragments at a 4-nt overhang that
/// carries the mutated codon; both fragments are amplified with primers adding BsaI sites and
/// the overhangs, digested and ligated in one pot. Validated by in-silico PCR of both fragments
/// and by `cloning::evaluate_golden_gate` on the amplicons (product must equal the mutant).
pub fn design_mutagenesis_gg(doc: &DnaDoc, feature: &Feature, plan: &MutPlan, enzyme_name: &str) -> DesignResult {
    let mut res = DesignResult {
        strategy: Strategy::GoldenGate,
        enzyme: enzyme_name.to_string(),
        title: format!("Golden Gate mutagenesis: {} {}", feature.name, plan.mutation.label()),
        primers: Vec::new(),
        programs: Vec::new(),
        steps: Vec::new(),
        validations: Vec::new(),
        ok: false,
        product_len: doc.len(),
        messages: Vec::new(),
        diagnostics: Vec::new(),
    };
    let Some(enz) = type_iis(enzyme_name) else {
        res.messages.push(format!("{} is not a Type IIS enzyme leaving 5' overhangs.", enzyme_name));
        return res;
    };
    if !doc.is_circular() {
        res.messages.push("Two-fragment Golden Gate mutagenesis needs a circular plasmid template.".to_string());
        return res;
    }
    let len = doc.len();
    let mdoc = mutated_doc(doc, plan);
    let lo = plan.codon_doc_pos.iter().copied().min().unwrap();
    let hi = plan.codon_doc_pos.iter().copied().max().unwrap();
    if len < 240 {
        res.messages.push("The plasmid is too short to split into two Golden Gate fragments.".to_string());
        return res;
    }
    // Overhang 1 covers the mutated codon: a 4-nt window (on the mutant) containing lo..=hi.
    let mut s1 = lo.saturating_sub(1);
    if s1 + 3 < hi {
        s1 = lo;
    }
    if hi - s1 > 3 {
        res.messages.push("The mutated codon does not fit into one 4-nt overhang.".to_string());
        return res;
    }
    let oh1_mut: Vec<u8> = (0..4).map(|k| mdoc.seq[(s1 + k) % len].to_ascii_uppercase()).collect();
    let oh1_wt: Vec<u8> = (0..4).map(|k| doc.seq[(s1 + k) % len].to_ascii_uppercase()).collect();
    let pal = |oh: &[u8]| sequtil::revcomp(oh) == oh;
    if pal(&oh1_mut) {
        res.messages.push(format!("The mutant overhang {} is palindromic — try the other strand's codon or another enzyme.", String::from_utf8_lossy(&oh1_mut)));
        return res;
    }
    // Overhang 2: about half a plasmid away, not palindromic and different from overhang 1.
    let mut s2 = (s1 + len / 2) % len;
    let mut oh2: Vec<u8> = (0..4).map(|k| doc.seq[(s2 + k) % len].to_ascii_uppercase()).collect();
    for shift in 0..len / 2 {
        let cand_s = (s1 + len / 2 + shift) % len;
        let cand: Vec<u8> = (0..4).map(|k| doc.seq[(cand_s + k) % len].to_ascii_uppercase()).collect();
        if !pal(&cand) && cand != oh1_mut && cand != oh1_wt && sequtil::revcomp(&cand) != oh1_mut {
            s2 = cand_s;
            oh2 = cand;
            break;
        }
    }
    if pal(&oh2) || oh2 == oh1_mut {
        res.messages.push("No suitable second overhang found.".to_string());
        return res;
    }
    // fragments: F1 = mutant[s1..s2), F2 = template[s2..s1+len)
    let l1 = (s2 + len - s1) % len;
    if l1 < 60 || len - l1 < 60 {
        res.messages.push("The two fragments would be too short — choose another enzyme or split point.".to_string());
        return res;
    }
    let spacer = vec![b'A'; enz.spacer];
    let stem = short_name(&doc.stem());
    // F1: mutated overhang at its 5' start; F1's 3' end overhang is OH2.
    let a1 = choose_anneal_len(|l| primer_tm(&slice_circ(&doc.seq, s1 as isize + 4, l, true)), (l1 - 4).min(MAX_ANNEAL));
    let a1r = choose_anneal_len(|l| primer_tm(&sequtil::revcomp(&slice_circ(&doc.seq, s2 as isize - l as isize, l, true))), (l1 - 4).min(MAX_ANNEAL));
    let mut f1_f = Vec::new();
    f1_f.extend_from_slice(&enz.site);
    f1_f.extend_from_slice(&spacer);
    f1_f.extend_from_slice(&oh1_mut);
    f1_f.extend_from_slice(&slice_circ(&doc.seq, s1 as isize + 4, a1, true));
    let mut f1_r = Vec::new();
    f1_r.extend_from_slice(&enz.site);
    f1_r.extend_from_slice(&spacer);
    f1_r.extend_from_slice(&sequtil::revcomp(&oh2));
    f1_r.extend_from_slice(&sequtil::revcomp(&slice_circ(&doc.seq, s2 as isize - a1r as isize, a1r, true)));
    // F2: wild-type start at OH2; its 3' end overhang is the mutant OH1 (added through the reverse primer).
    let a2 = choose_anneal_len(|l| primer_tm(&slice_circ(&doc.seq, s2 as isize + 4, l, true)), (len - l1 - 4).min(MAX_ANNEAL));
    let a2r = choose_anneal_len(|l| primer_tm(&sequtil::revcomp(&slice_circ(&doc.seq, s1 as isize - l as isize, l, true))), (len - l1 - 4).min(MAX_ANNEAL));
    let mut f2_f = Vec::new();
    f2_f.extend_from_slice(&enz.site);
    f2_f.extend_from_slice(&spacer);
    f2_f.extend_from_slice(&oh2);
    f2_f.extend_from_slice(&slice_circ(&doc.seq, s2 as isize + 4, a2, true));
    let mut f2_r = Vec::new();
    f2_r.extend_from_slice(&enz.site);
    f2_r.extend_from_slice(&spacer);
    f2_r.extend_from_slice(&sequtil::revcomp(&oh1_mut));
    f2_r.extend_from_slice(&sequtil::revcomp(&slice_circ(&doc.seq, s1 as isize - a2r as isize, a2r, true)));

    let p1f = mk_primer(&format!("{}_MutA_F", stem), f1_f, &doc.display_name(), a1, format!("{} site + overhang {} (carries {})", enz.name, String::from_utf8_lossy(&oh1_mut), plan.mutation.label()));
    let p1r = mk_primer(&format!("{}_MutA_R", stem), f1_r, &doc.display_name(), a1r, format!("{} site + overhang {}", enz.name, String::from_utf8_lossy(&oh2)));
    let p2f = mk_primer(&format!("{}_MutB_F", stem), f2_f, &doc.display_name(), a2, format!("{} site + overhang {}", enz.name, String::from_utf8_lossy(&oh2)));
    let p2r = mk_primer(&format!("{}_MutB_R", stem), f2_r, &doc.display_name(), a2r, format!("{} site + overhang {} (carries {})", enz.name, String::from_utf8_lossy(&oh1_mut), plan.mutation.label()));
    for p in [&p1f, &p1r, &p2f, &p2r] {
        res.primers.push(p.clone());
    }

    // --- validate: in-silico PCR for both fragments, then Golden Gate on the amplicons ---
    let mut amplicons: Vec<DnaDoc> = Vec::new();
    let mut both_ok = true;
    let mut internal_site = false;
    let rc_site = sequtil::revcomp(&enz.site);
    let has_seq = |hay: &[u8], needle: &[u8]| hay.windows(needle.len()).any(|w| w.eq_ignore_ascii_case(needle));
    for (label, fp, rp, expected_len) in [("fragment A", &p1f, &p1r, l1), ("fragment B", &p2f, &p2r, len - l1)] {
        let ev = cloning::evaluate_pcr(doc, &fp.sequence, &rp.sequence, None);
        let mut ok = ev.ok && ev.product.is_some();
        let mut detail = match &ev.product {
            Some(p) => format!("{} bp amplicon ({})", p.seq.len(), doc.display_name()),
            None => ev.messages.join("; "),
        };
        if let Some(p) = &ev.product {
            let core_start = enz.site.len() + enz.spacer;
            let core_end = p.seq.len() - (enz.site.len() + enz.spacer + enz.oh_len);
            let body = &p.seq[core_start..core_end.max(core_start)];
            let f1_expected = slice_circ(&mdoc.seq, s1 as isize, l1, true);
            let f2_expected = slice_circ(&doc.seq, s2 as isize, len - l1, true);
            let want = if label == "fragment A" { &f1_expected } else { &f2_expected };
            if has_seq(body, &enz.site) || has_seq(body, &rc_site) {
                internal_site = true;
            }
            if !body.eq_ignore_ascii_case(want) {
                ok = false;
                detail = "the amplicon body does not match the designed fragment".to_string();
            } else if core_end - core_start != expected_len {
                ok = false;
                detail = format!("the amplicon body is {} bp, expected {} bp", core_end - core_start, expected_len);
            }
            let mut d = DnaDoc::new(0, &format!("{}.pcr", short_name(label)), p.seq.clone());
            d.topology = Topology::Linear;
            amplicons.push(d);
        }
        both_ok &= ok;
        res.validations.push(Validation { label: format!("In-silico PCR: {} ({} bp fragment)", label, expected_len), ok, detail });
        let prog = PcrProgram::from_primer_tm(fp.tm, rp.tm, expected_len, 30, false);
        res.programs.push((format!("{} {}", doc.stem(), label), prog));
    }
    let mut asm_ok = false;
    let mut asm_detail = "PCR failed".to_string();
    if both_ok && amplicons.len() == 2 {
        let refs: Vec<&DnaDoc> = amplicons.iter().collect();
        let check = cloning::evaluate_golden_gate(&refs, &enz.name);
        asm_ok = check.ok && check.product.as_ref().map(|p| cyclic_eq(&p.seq, &mdoc.seq)).unwrap_or(false);
        asm_detail = match &check.product {
            Some(p) if asm_ok => format!("{} bp circular product identical to the mutant plasmid ({}: {} → {})", p.seq.len(), plan.mutation.label(), String::from_utf8_lossy(&plan.old_codon), String::from_utf8_lossy(&plan.new_codon)),
            Some(p) if internal_site => format!("assembled {} bp, which differs from the {} bp mutant plasmid", p.seq.len(), len),
            Some(p) => format!("assembled {} bp, which differs from the {} bp mutant plasmid", p.seq.len(), len),
            None if internal_site => format!("an amplicon contains an internal {} site — choose another Type IIS enzyme", enz.name),
            None => check.messages.join("; "),
        };
    }
    if !asm_ok && internal_site {
        res.messages.push(format!("An amplicon contains an internal {} site: choose another Type IIS enzyme (e.g. BsmBI or BbsI) for this plasmid.", enz.name));
    }
    res.validations.push(Validation { label: format!("Golden Gate ({}) assembly of the two amplicons", enz.name), ok: asm_ok, detail: asm_detail });
    res.ok = both_ok && asm_ok;
    res.title = format!(
        "Golden Gate ({}) mutagenesis: {} {} ({}: {} → {}; overhangs {} / {})",
        enz.name,
        feature.name,
        plan.mutation.label(),
        short_name(&doc.stem()),
        String::from_utf8_lossy(&plan.old_codon),
        String::from_utf8_lossy(&plan.new_codon),
        String::from_utf8_lossy(&oh1_mut),
        String::from_utf8_lossy(&oh2)
    );
    let prog_a = res.programs[0].1.clone();
    let prog_b = res.programs[1].1.clone();
    res.steps = vec![
        format!("Design: codon {} ({}) → {} ({}) = {}; DNA change {}.", plan.mutation.pos, String::from_utf8_lossy(&plan.old_codon), plan.mutation.to, String::from_utf8_lossy(&plan.new_codon), plan.mutation.label(), edit_str(plan)),
        format!("PCR — fragment A ({} bp) from {} with {} and {}: {}.", l1, doc.display_name(), p1f.name, p1r.name, prog_a.text()),
        format!("PCR — fragment B ({} bp) from {} with {} and {}: {}.", len - l1, doc.display_name(), p2f.name, p2r.name, prog_b.text()),
        "Optional: digest both PCR mixes with DpnI (37 °C, 30 min) to remove the template plasmid, then purify the amplicons.".to_string(),
        format!("Golden Gate reaction — combine fragments A and B (30–50 fmol each) with {} and T4 DNA ligase: 30–50 cycles of 37 °C 2 min / 16 °C 2 min, then 60 °C 5 min and 80 °C 5 min; the overhang {} carries the mutation.", enz.name, String::from_utf8_lossy(&oh1_mut)),
        "Transform 2–5 µL into chemically competent E. coli, recover and plate on the selection antibiotic.".to_string(),
        format!("Verify clones by sequencing {} ({} bp); the product carries {} and is otherwise identical to {}.", feature.name, len, plan.mutation.label(), doc.display_name()),
    ];
    res
}

/// Designs for a mutation input such as `L72M`: Gibson (whole-plasmid inverse PCR) and Golden
/// Gate (two fragments, BsaI). Returns an error string when the input or the feature is invalid.
pub fn design_mutagenesis(doc: &DnaDoc, feature: &Feature, input: &str) -> Result<Vec<DesignResult>, String> {
    design_mutagenesis_with(doc, feature, input, None)
}

/// Design mutagenesis primers for one protein change, picking the new codon from `species`
/// (or the minimal-change codon when `species` is `None`).
pub fn design_mutagenesis_with(doc: &DnaDoc, feature: &Feature, input: &str, species: Option<CodonSpecies>) -> Result<Vec<DesignResult>, String> {
    design_mutagenesis_opts(doc, feature, input, MutagenesisOptions { species, ..MutagenesisOptions::default() })
}

/// Design mutagenesis primers for one protein change with full options (species codon usage,
/// Ignore WT).
pub fn design_mutagenesis_opts(doc: &DnaDoc, feature: &Feature, input: &str, opts: MutagenesisOptions) -> Result<Vec<DesignResult>, String> {
    let pm = parse_protein_mutation(input)?;
    let plan = plan_mutation_opts(doc, feature, &pm, opts)?;
    let gibson = design_mutagenesis_gibson(doc, feature, &plan);
    // Golden Gate: BsaI first; when it cannot be used (for example an internal BsaI site in the
    // plasmid, a palindromic overhang or too small a plasmid) try the other 4-nt-overhang Type IIS
    // enzymes and keep the first validated design.
    let mut gg_ok: Option<DesignResult> = None;
    let mut gg_first_fail: Option<DesignResult> = None;
    for enzyme in ["BsaI", "BsmBI", "BbsI", "PaqCI", "BtgZI"] {
        if type_iis(enzyme).map(|t| t.oh_len == 4).unwrap_or(false) == false {
            continue;
        }
        let r = design_mutagenesis_gg(doc, feature, &plan, enzyme);
        if r.ok {
            gg_ok = Some(r);
            break;
        }
        if gg_first_fail.is_none() {
            gg_first_fail = Some(r);
        }
    }
    let gg = gg_ok.or(gg_first_fail).unwrap_or_else(|| design_mutagenesis_gg(doc, feature, &plan, "BsaI"));
    Ok(vec![gibson, gg])
}

/// Parse a batch of protein changes: `L72M`, `L72M, E45K`, `L72M; R100*` or several per line.
/// Returns the changes in input order without duplicates.
pub fn parse_mutation_list(input: &str) -> Result<Vec<ProteinMutation>, String> {
    let mut out: Vec<ProteinMutation> = Vec::new();
    for tok in input.split(|c: char| c.is_whitespace() || matches!(c, ',' | ';' | '，' | '；' | '/')).filter(|t| !t.is_empty()) {
        let pm = parse_protein_mutation(tok).map_err(|e| format!("{} — in \"{}\"", e.replace(&format!("\"{}\"", tok.trim()), &format!("\"{}\"", tok.trim())), tok))?;
        if !out.iter().any(|x| x.pos == pm.pos && x.from == pm.from && x.to == pm.to) {
            out.push(pm);
        }
    }
    if out.is_empty() {
        return Err("Enter at least one protein change such as L72M.".to_string());
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Feature, Topology};

    fn gfp() -> DnaDoc {
        let path = format!("{}/assets/samples/3. Sequence library/Reporter genes/RepA.dna", env!("CARGO_MANIFEST_DIR"));
        crate::samples::load_file(std::path::Path::new(&path), 1).expect("RepA sample")
    }

    #[test]
    fn mutation_input_parsing() {
        let m = parse_protein_mutation("L72M").unwrap();
        assert_eq!(m, ProteinMutation { from: 'L', pos: 72, to: 'M' });
        assert_eq!(m.label(), "L72M");
        assert_eq!(parse_protein_mutation(" p.R100* ").unwrap().to, '*');
        assert_eq!(parse_protein_mutation("*12Q").unwrap().from, '*');
        assert!(parse_protein_mutation("").is_err());
        assert!(parse_protein_mutation("L72").is_err());
        assert!(parse_protein_mutation("X72M").is_err());
        assert!(parse_protein_mutation("L0M").is_err());
        assert!(parse_protein_mutation("L72L").is_err());
    }

    #[test]
    fn minimal_change_codons() {
        assert_eq!(best_codon(b"CTT", 'M').unwrap(), *b"ATG");
        // Leu → Val: CTT → GTT (1 base)
        assert_eq!(best_codon(b"CTT", 'V').unwrap(), *b"GTT");
        // silent-ish choices: Glu GAA → Asp GAT (1 base)
        assert_eq!(best_codon(b"GAA", 'D').unwrap(), *b"GAT");
        let mut best = None;
        for c in ["TTA", "TTG", "CTT", "CTC", "CTA", "CTG"] {
            let b = best_codon(c.as_bytes(), 'M').unwrap();
            let d = (0..3).filter(|&i| b[i] != c.as_bytes()[i]).count();
            best = Some(best.map_or(d, |x: usize| x.max(d)));
        }
        assert!(best.unwrap() >= 2, "Met is always 2–3 bases from a Leu codon");
    }

    #[test]
    fn plan_mutation_for_gfp_l72_and_reverse_strand_support() {
        let d = gfp();
        let f = d.features.iter().find(|f| f.is_cds()).expect("GFP CDS");
        let prot = crate::mutations::translate_feature(f, &crate::mutations::feature_dna(f, &d.seq, d.len()));
        assert_eq!(prot.chars().nth(1), Some('S'), "GFP starts M S K G E E…");
        let lpos = prot.chars().position(|c| c == 'L').expect("GFP has Leu residues") + 1;
        let input = format!("L{}M", lpos);
        let pm = parse_protein_mutation(&input).unwrap();
        let plan = plan_mutation(&d, f, &pm).unwrap();
        assert_eq!(&plan.new_codon, b"ATG");
        let mdoc = mutated_doc(&d, &plan);
        let prot2 = crate::mutations::translate_feature(f, &crate::mutations::feature_dna(f, &mdoc.seq, mdoc.len()));
        assert_eq!(prot2.chars().nth(lpos - 1), Some('M'));
        assert_eq!(prot2.chars().filter(|c| *c == '*').count(), 1);
        assert_eq!(prot.chars().zip(prot2.chars()).filter(|(a, b)| a != b).count(), 1, "only residue {} changes", lpos);
        // a residue that is not L at that position is rejected with a helpful message
        let err = plan_mutation(&d, f, &parse_protein_mutation(&format!("A{}M", lpos)).unwrap()).unwrap_err();
        assert!(err.contains(&format!("Residue {}", lpos)) && err.contains('L'), "{}", err);
        assert!(plan_mutation(&d, f, &parse_protein_mutation("L9999M").unwrap()).is_err());
        // a non-CDS feature is refused
        let mut d2 = d.clone();
        let mut prom = Feature::new(0, "prom", "promoter", 0, 20, 1, "#2d74d4");
        d2.add_feature(prom.clone());
        prom = d2.features.last().unwrap().clone();
        assert!(plan_mutation(&d2, &prom, &pm).unwrap_err().contains("not a coding"));
        // reverse-strand CDS: map DNA indices to the top strand correctly
        let mut rd = DnaDoc::new(5, "rev.dna", Vec::new());
        let cds = b"ATGAAACCCGGGTTTTAA"; // M K P G F *
        let top = sequtil::revcomp(cds);
        rd.seq = top;
        rd.topology = Topology::Circular;
        let mut rf = Feature::new(0, "revgene", "CDS", 0, cds.len(), 2, "#2b8f54");
        rd.add_feature(rf.clone());
        rf = rd.features.pop().unwrap();
        let pm = parse_protein_mutation("K2L").unwrap();
        let plan = plan_mutation(&rd, &rf, &pm).unwrap();
        let mdoc = mutated_doc(&rd, &plan);
        let p2 = crate::mutations::translate_feature(&rf, &crate::mutations::feature_dna(&rf, &mdoc.seq, mdoc.len()));
        assert!(p2.starts_with("MLPGF"), "{}", p2);
    }

    const PLASMID: &str = "ATGGCTGCTGAATTTGGCCATAAAACGTAGCTAGCTAGCTAGGATCCGGTACCAAGCTTGCATGCCTGCAGGTCGACTCTAGAGGATCCCCGGGTACCGAGCTCGAATTCGTAATCATGGTCATAGCTGTTTCCTGTGTGAAATTGTTATCCGCTCACAATTCCACACAACATACGAGCCGGAAGCATAAAGTGTAAAGCCTGGGGTGCCTAATGAGTGAGCTAACTCACATTAATTGCGTTGCGCTCACTGCCCGCTTTCCAGTCGGGAAACCTGTCGTGCCAGCTGCATTAATGAATCGGCCAACGCGCGGGGAGAGGCGGTTTGCGTATTGGGCGCTCTTCCGCTTCCTCGCTCACTGACTCGCTGCGCTCGGTCGTTCGGCTGCGGCGAGCGGTATCAGCTCACTCAAAGGCGGTAATACGGTTATCCACAGAATCAGGGGATAACGCAGGAAAGAACATGTGAGCAAAAGGCCAGCAAAAGGCCAGGAACCGTAAAAAGGCCGCGTTGCTGGCGTTTTTCCATAGGCTCCGCCCCCCTGACGAGCATCACAAAAATCGACGCTCAAGTCAGAGGTGGCGAAACCCGACAGGACTATAAAGATACCAGGCGTTTCCCCCTGGAAGCTCCCTCGTGCGCTCTCCTGTTCCGACCCTGCCGCTTACCGGATACCTGTCCGCCTTTCTCCCTTCGGGAAGCGTGGCGCTTTCTCA";

    fn plasmid_doc() -> (DnaDoc, Feature) {
        let mut d = DnaDoc::new(9, "pTest.dna", PLASMID.as_bytes().to_vec());
        d.topology = Topology::Circular;
        let f = Feature::new(0, "geneA", "CDS", 0, 120, 1, "#2b8f54"); // ATG GCT GCT GAA TTT GGC CAT AAA ACG TAG = MAAEFGHK*
        d.add_feature(f);
        let f = d.features[0].clone();
        (d, f)
    }

    #[test]
    fn mutagenesis_primers_for_a3v_are_designed_and_validated_by_pcr_and_assembly() {
        let (d, f) = plasmid_doc();
        let results = design_mutagenesis(&d, &f, "A3V").unwrap();
        assert_eq!(results.len(), 2);
        // --- Gibson: whole-plasmid inverse PCR + circularisation ---
        let g = &results[0];
        assert_eq!(g.strategy, Strategy::Gibson);
        assert!(g.ok, "gibson design must validate: {:#?}", g.validations);
        assert_eq!(g.primers.len(), 2);
        assert!(g.primers[0].tail.len() >= GIBSON_OVERLAP, "overlap tail: {}", g.primers[0].sequence);
        assert!(g.primers[0].note.contains("A3V"));
        assert!(g.validations.iter().all(|v| v.ok) && g.validations.len() == 2);
        assert!(g.validations[1].detail.contains("A3V"), "{}", g.validations[1].detail);
        assert!(!g.steps.is_empty() && g.steps.len() >= 5);
        let txt = g.protocol_text();
        assert!(txt.contains("Primers (5' -> 3'):") && txt.contains("Workflow:") && txt.contains("[OK]"));
        // the PCR programme uses the primer Tm
        assert!(g.programs[0].1.anneal_c >= 50.0 && g.programs[0].1.anneal_c <= 72.0);
        assert!(g.programs[0].1.extend_s >= 30);
        // --- Golden Gate: two fragments with the mutation in the overhang ---
        let gg = &results[1];
        assert_eq!(gg.strategy, Strategy::GoldenGate);
        assert!(gg.ok, "golden gate design must validate: {:#?}", gg.validations);
        assert_eq!(gg.primers.len(), 4);
        assert!(gg.primers[0].sequence.starts_with("GGTCTCA"), "BsaI site + spacer: {}", gg.primers[0].sequence);
        assert!(gg.primers[0].note.contains("A3V"), "{}", gg.primers[0].note);
        assert_eq!(gg.validations.len(), 3);
        assert!(gg.validations.iter().all(|v| v.ok));
        assert!(gg.validations[2].detail.contains("A3V"), "{}", gg.validations[2].detail);
    }

    #[test]
    fn every_missense_residue_of_the_test_cds_can_be_designed() {
        let (d, f) = plasmid_doc();
        let prot = crate::mutations::translate_feature(&f, &crate::mutations::feature_dna(&f, &d.seq, d.len()));
        // mutate residue 2 (A) → D, 4 (E) → K, 5 (F) → L, 7 (H) → R with both strategies
        for (input, _) in [("A2D", 'D'), ("E4K", 'K'), ("F5L", 'L'), ("H7R", 'R')] {
            let rs = design_mutagenesis(&d, &f, input).unwrap_or_else(|e| panic!("{}: {}", input, e));
            for r in &rs {
                assert!(r.ok, "{} / {:?}: {:#?}", input, r.strategy, r.validations);
            }
        }
        // stop codon read-through: *9? (protein has 9 residues + stop at position 10)
        let pm = parse_protein_mutation("*10Q").unwrap();
        let plan = plan_mutation(&d, &f, &pm).unwrap();
        assert_eq!(String::from_utf8_lossy(&plan.new_codon), "CAG", "TAG → CAG is a one-base change");
        let _ = prot;
        let rs = design_mutagenesis(&d, &f, "*10Q").unwrap();
        for r in &rs {
            assert!(r.ok, "stop-loss: {:?}: {:#?}", r.strategy, r.validations);
        }
    }

    #[test]
    fn gibson_and_golden_gate_assembly_primers_validate_from_substrates() {
        // --- Golden Gate: two parts with built-in BsaI sites assemble into a product; the
        // primers re-amplify each fragment from its part and the amplicons re-assemble. ---
        // part A: [GGTCTC A AATG][fragment A][GAGACC ...]; part B: [GGTCTC A GCTT][fragment B][GAGACC]
        // Site on the bottom strand is written as its reverse complement "GAGACC" on the top strand.
        let frag_a = b"ACGTACGTACGTACGTACGTTTGGAAACCCTTTAAGGCCGGTTAACCGGTTAACCGGTT"; // 56 bp
        let frag_b = b"TTGGCCAATTGGCCAAGGTTAACCGGTTAACCGGTTACGTACGTACGTACGTACGTACGT"; // 58 bp
        let mk = |name: &str, oh: &str, frag: &[u8]| -> DnaDoc {
            // BsaI top cut is 7 nt from the site start (site 6 + 1 spacer); the fragment starts with its overhang
            let mut s = Vec::new();
            s.extend_from_slice(b"GGTCTCA");
            s.extend_from_slice(frag);
            s.extend_from_slice(b"GAGACC"); // reverse-complement of GGTCTC (bottom-strand site)
            let mut d = DnaDoc::new(0, name, s);
            d.topology = Topology::Linear;
            let _ = oh;
            d
        };
        // jump: fragment B's end overhang to fragment A's start overhang: the linear part has 2 sites;
        // BsaI cuts: top cut at 7, second cut at len(part)-11 (top strand) → fragment = [7 .. len-11]
        // that fragment starts with the first 4 bases of the fragment body and its end overhang is
        // whatever the next fragment's start overhang is: make them match: B starts with TTGG (frag_b[0..4])
        // and A ends with ...? For a linear part the end overhang comes from the reversed site: it equals
        // the 4 bases before GAGACC? Let's build so that end_oh(A) = TTGG = start_oh(B) and end_oh(B) = ACGT = start_oh(A).
        // BsaI geometry for a linear part [GGTCTCA][body][GAGACC]: top cut 7, second top cut at
        // len-11 → the fragment is body[..n-5]; its start overhang is body[0..4] and its end
        // overhang is the top-strand 4-mer body[n-5..n-1]. Make A's end overhang equal B's start
        // overhang (TTGG) and B's end overhang equal A's start overhang (ACGT).
        let a_doc = {
            let mut body = frag_a.to_vec();
            let n = body.len();
            body[n - 5..n - 1].copy_from_slice(b"TTGG");
            mk("partA", "ACGT", &body)
        };
        let b_doc = {
            let mut body = frag_b.to_vec();
            let n = body.len();
            body[n - 5..n - 1].copy_from_slice(b"ACGT");
            mk("partB", "TTGG", &body)
        };
        let ev = cloning::evaluate_golden_gate(&[&a_doc, &b_doc], "BsaI");
        if !ev.ok {
            // the geometry of hand-written parts may differ; report clearly
            panic!("fixture assembly failed: {:?}", ev.messages);
        }
        let res = design_gg_primers(&ev, &[&a_doc, &b_doc], "BsaI");
        assert!(res.ok, "GG primers must validate: {:#?}", res.validations);
        assert_eq!(res.primers.len(), 4, "two fragments × two primers");
        assert!(res.primers.iter().all(|p| p.sequence.starts_with("GGTCTCA")));
        assert_eq!(res.validations.len(), 3);
        assert!(res.validations.iter().all(|v| v.ok), "{:#?}", res.validations);
        assert_eq!(res.product_len, (frag_a.len() - 5) + (frag_b.len() - 5), "product len");
        assert!(res.protocol_text().contains("Golden Gate reaction"));
    }

    #[test]
    fn gibson_primers_validate_with_homology_assembly() {
        // backbone (circular) 300 bp, insert with 25 bp arms at both ends matching the backbone cut
        let base: Vec<u8> = PLASMID.as_bytes()[..300].iter().map(|b| b.to_ascii_uppercase()).collect();
        let mut bb = DnaDoc::new(1, "bb.dna", base.clone());
        bb.topology = Topology::Circular;
        // cut after position 120; arm1 = backbone[120..145], arm2 = backbone[145..170]... insert =
        // arm_left + core + arm_right where the overlap with the backbone 3' end (backbone[120-a..120]) etc.
        let pos = 120usize;
        // the insert's 5' arm matches the backbone's 3' end (bases before the cut); its 3' arm
        // matches the backbone's 5' start (bases after the cut)
        let arm_l = base[pos - 24..pos].to_vec();
        let arm_r = base[pos..pos + 24].to_vec();
        let core = b"TTGGCCAATTGGCCAAGGTTAACCGGTTAACCGGTTAACCGGTTAACCGGTTAACCGGTTAACC".to_vec();
        let mut ins_seq = Vec::new();
        ins_seq.extend_from_slice(&arm_l);
        ins_seq.extend_from_slice(&core);
        ins_seq.extend_from_slice(&arm_r);
        let mut ins = DnaDoc::new(2, "insert.dna", ins_seq);
        ins.topology = Topology::Linear;
        let opts = HomologyOptions::default();
        let ev = crate::homology::evaluate_homology(&bb, &[&ins], opts);
        assert!(ev.ok, "{:?}", ev.messages);
        let res = design_gibson_primers(&ev, &bb, &[&ins], opts);
        assert!(res.ok, "Gibson primers must validate: {:#?}", res.validations);
        assert_eq!(res.primers.len(), 4, "backbone F/R + insert F/R");
        assert_eq!(res.validations.len(), 3);
        assert!(res.validations.iter().all(|v| v.ok), "{:#?}", res.validations);
        // insert forward primer carries the upstream arm as its 5' tail
        let inf = res.primers.iter().find(|p| p.name.starts_with("insert") && p.name.ends_with("_F")).unwrap();
        assert!(inf.tail.len() >= 24 && inf.sequence.starts_with(String::from_utf8_lossy(&arm_l).as_ref()), "{}", inf.sequence);
        let inr = res.primers.iter().find(|p| p.name.starts_with("insert") && p.name.ends_with("_R")).unwrap();
        assert!(inr.sequence.starts_with(String::from_utf8_lossy(&sequtil::revcomp(&arm_r)).as_ref()), "{}", inr.sequence);
        assert!(res.protocol_text().contains("Gibson assembly —"));
        // an unevaluated (failed) design returns no primers and the messages
        let bad = crate::homology::evaluate_homology(&bb, &[&DnaDoc::new(3, "junk.dna", b"AAAA".to_vec())], opts);
        let res_bad = design_gibson_primers(&bad, &bb, &[&DnaDoc::new(3, "junk.dna", b"AAAA".to_vec())], opts);
        assert!(!res_bad.ok && res_bad.primers.is_empty() && !res_bad.messages.is_empty());
    }

    #[test]
    fn cyclic_equality_helper() {
        assert!(cyclic_eq(b"ABCD", b"CDAB"));
        assert!(cyclic_eq(b"abcd", b"CDAB"));
        assert!(!cyclic_eq(b"ABCD", b"ABDC"));
        assert!(!cyclic_eq(b"ABC", b"ABCD"));
    }

    #[test]
    fn reverse_strand_cds_mutagenesis_validates_on_the_megfp_plasmid() {
        // RepA is on the bottom strand of pDemo1: the codon sits on the top strand as
        // CAG (rc of CTG) and becomes CAT; both designs must validate in silico.
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/samples/1. Annotation basics/pDemo1 - Reporter plasmid.dna");
        let d = crate::samples::load_file(&root, 1).unwrap();
        let f = d.features.iter().find(|f| f.is_cds() && f.name == "RepA").expect("RepA CDS").clone();
        assert_eq!(f.directionality, 2, "RepA is on the reverse strand");
        let res = design_mutagenesis(&d, &f, "L8M").unwrap();
        assert_eq!(res.len(), 2);
        for r in &res {
            assert!(
                r.ok,
                "{}: {:?} {:?}",
                r.title,
                r.messages,
                r.validations.iter().filter(|v| !v.ok).map(|v| (&v.label, &v.detail)).collect::<Vec<_>>()
            );
        }
        // the Gibson forward primer carries the mutated codon CAT on the top strand
        assert!(res[0].primers.iter().any(|p| p.sequence.contains("CAT") && p.note.contains("CTG → ATG")), "{:?}", res[0].primers);
    }

}
