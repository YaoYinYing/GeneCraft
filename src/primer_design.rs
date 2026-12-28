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
use crate::i18n::{t, tf};
use crate::sequtil;

/// Annealing part of a primer: target Tm and length bounds.
pub const TARGET_TM: f64 = 60.0;
pub const MIN_ANNEAL: usize = 16;
pub const MAX_ANNEAL: usize = 30;
/// Gibson terminal homology (whole-plasmid circularisation) and flank lengths.
pub const GIBSON_OVERLAP: usize = 25;
pub const MUT_FLANK_5: usize = 15;
/// Mutagenesis designer: changes whose codons lie within this many bases on the template (first
/// codon base of the first change to the last codon base of the last) are proximal and can be
/// merged into one reaction — one primer pair carries them all.
pub const MERGE_WINDOW_BP: usize = 18;
/// Longest mutagenesis primer accepted for a merged reaction (bases).
pub const MAX_MUT_PRIMER: usize = 90;
/// Matching bases a Golden Gate primer keeps at its 3' end beyond a merged change.
pub const MIN_3P_EXACT: usize = 12;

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
    /// For mutagenesis primers: 0-based positions in `sequence` of the bases that differ from
    /// the template (the carried mutation). Empty when the primer matches its template exactly.
    pub mismatches: Vec<usize>,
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
    /// The primer sequence with its mismatched bases wrapped in `{{…}}` markup (printed in red).
    pub fn marked_sequence(&self) -> String {
        let mut out = String::new();
        for (i, ch) in self.sequence.chars().enumerate() {
            if self.mismatches.contains(&i) {
                out.push_str("{{");
                out.push(ch);
                out.push_str("}}");
            } else {
                out.push(ch);
            }
        }
        out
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

/// A piece of a printed line: plain text, a key value (`[[…]]` in templates — the only spans
/// highlighted in printed protocols) or a mutated base (`{{…}}`, printed in red).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    Plain,
    Key,
    Mutation,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MarkedRun {
    pub text: String,
    pub mark: Mark,
}

fn push_run(cur: &mut String, mark: Mark, out: &mut Vec<MarkedRun>) {
    if !cur.is_empty() {
        out.push(MarkedRun { text: std::mem::take(cur), mark });
    }
}

/// Split the `[[key]]` (key value) and `{{mutation}}` (mismatched base) markup of a template
/// line into runs. Unclosed markers stay plain text.
pub fn parse_marked(s: &str) -> Vec<MarkedRun> {
    let mut out: Vec<MarkedRun> = Vec::new();
    let mut mark = Mark::Plain;
    let mut cur = String::new();
    let mut rest = s;
    while !rest.is_empty() {
        let next = match mark {
            Mark::Plain => rest.char_indices().find(|&(i, _)| rest[i..].starts_with("[[") || rest[i..].starts_with("{{")).map(|(i, _)| i),
            Mark::Key => rest.find("]]"),
            Mark::Mutation => rest.find("}}"),
        };
        match (mark, next) {
            (Mark::Plain, Some(i)) => {
                cur.push_str(&rest[..i]);
                push_run(&mut cur, Mark::Plain, &mut out);
                mark = if rest[i..].starts_with("[[") { Mark::Key } else { Mark::Mutation };
                rest = &rest[i + 2..];
            }
            (Mark::Plain, None) => {
                cur.push_str(rest);
                rest = "";
            }
            (m, Some(i)) => {
                cur.push_str(&rest[..i]);
                push_run(&mut cur, m, &mut out);
                mark = Mark::Plain;
                rest = &rest[i + 2..];
            }
            (_, None) => {
                cur.push_str(rest);
                rest = "";
            }
        }
    }
    push_run(&mut cur, mark, &mut out);
    out
}

/// The text of a marked line without its markup.
pub fn strip_marks(s: &str) -> String {
    parse_marked(s).into_iter().map(|r| r.text).collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Strategy {
    Gibson,
    GoldenGate,
}

impl Strategy {
    pub fn label(self) -> &'static str {
        match self {
            Strategy::Gibson => t("Gibson assembly"),
            Strategy::GoldenGate => t("Golden Gate"),
        }
    }
}

/// Which kind of cloning workflow a design describes (drawn by the process diagram).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProcessKind {
    GibsonAssembly,
    GoldenGateAssembly,
    GibsonMutagenesis,
    GoldenGateMutagenesis,
}

impl ProcessKind {
    pub fn is_mutagenesis(self) -> bool {
        matches!(self, ProcessKind::GibsonMutagenesis | ProcessKind::GoldenGateMutagenesis)
    }
    pub fn uses_enzyme(self) -> bool {
        matches!(self, ProcessKind::GoldenGateAssembly | ProcessKind::GoldenGateMutagenesis)
    }
}

/// One fragment of a cloning workflow, in product order.
#[derive(Clone, Debug, PartialEq)]
pub struct ProcessFragment {
    /// Short label for the diagram (for example `pUC19 backbone`, `GFP insert`, `Fragment A`).
    pub label: String,
    /// Template the fragment is amplified from.
    pub template: String,
    /// Whether the template is a circular plasmid (drawn as a ring).
    pub template_circular: bool,
    /// Length of the fragment in the assembled product (bp).
    pub length: usize,
    /// PCR product length including primer tails and sites (0 when not amplified).
    pub amplicon_len: usize,
    /// Forward primer name.
    pub forward: String,
    /// Reverse primer name.
    pub reverse: String,
    /// 5' junction of the fragment in product order: the homology arm (Gibson) or overhang
    /// (Golden Gate; for circularisation the terminal overlap is both the start and the end).
    pub start_overlap: String,
    /// 3' junction of the fragment in product order.
    pub end_overlap: String,
    /// Mutation carried by this fragment: (protein change such as `L8M`, codon change
    /// `CTG → ATG`).
    pub mutation: Option<(String, String)>,
}

/// Structured description of the cloning workflow behind a design — the data drawn as the
/// cloning-process SVG, the figures in the PDF / Word protocol and the diagram preview.
#[derive(Clone, Debug, PartialEq)]
pub struct CloningProcess {
    pub kind: ProcessKind,
    /// Type IIS enzyme of a Golden Gate design (empty otherwise).
    pub enzyme: String,
    pub fragments: Vec<ProcessFragment>,
    /// Name of the final product (for example `pUC19-GFP` or `pUC19 (L8M)`).
    pub product_name: String,
    pub product_len: usize,
    pub circular: bool,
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
    /// Marked description of the codon change of a mutagenesis design (`[[…]]` around the key
    /// values); `None` for assembly designs.
    pub design: Option<String>,
    /// Structured workflow for the cloning-process diagram; `None` when nothing was designed.
    pub process: Option<CloningProcess>,
}

impl DesignResult {
    /// The key numbers of the design as `(label, marked runs)`: product size, primers with
    /// their Tm, and the annealing / extension conditions of every PCR programme. Only the runs
    /// marked [`Mark::Key`] are highlighted in the printed PDF / Word protocol (constrained
    /// highlighting): the values one sets on the PCR machine or checks on the tube.
    pub fn key_parameter_lines(&self) -> Vec<(String, Vec<MarkedRun>)> {
        let mut out: Vec<(String, Vec<MarkedRun>)> = Vec::new();
        if self.product_len > 0 {
            let n = self.product_len.to_string();
            let v = if self.strategy == Strategy::Gibson {
                tf("[[{} bp]] (circular, Gibson)", &[&n])
            } else {
                tf("[[{} bp]] (circular)", &[&n])
            };
            out.push((t("Product size").to_string(), parse_marked(&v)));
        }
        if !self.enzyme.is_empty() {
            let v = tf("[[{}]] (37 °C digest, 50 °C ligation in one pot)", &[&self.enzyme]);
            out.push((t("Type IIS enzyme").to_string(), parse_marked(&v)));
        }
        if let Some(d) = &self.design {
            out.push((t("Design").to_string(), parse_marked(d)));
        }
        for p in &self.primers {
            let v = tf(
                "{} nt · [[annealing {} nt]] · [[Tm {} °C]] · GC {}% · {}",
                &[&p.len().to_string(), &p.anneal_len.to_string(), &format!("{:.1}", p.tm), &format!("{:.0}", p.gc), &p.sequence],
            );
            out.push((tf("Primer {}", &[&p.name]), parse_marked(&v)));
        }
        for (name, prog) in &self.programs {
            out.push((tf("PCR · {}", &[name]), parse_marked(&program_marked(prog))));
        }
        out
    }

    /// The key numbers of the design, as plain `(parameter, value)` pairs.
    pub fn key_parameters(&self) -> Vec<(String, String)> {
        self.key_parameter_lines()
            .into_iter()
            .map(|(k, runs)| (k, runs.into_iter().map(|r| r.text).collect()))
            .collect()
    }

    /// Plain-text protocol for copying: key parameters, primers, PCR programmes, workflow and
    /// validation.
    pub fn protocol_text(&self) -> String {
        let mut s = String::new();
        s.push_str(&format!("{}\n{}\n\n", self.title, "=".repeat(self.title.chars().count())));
        let keys = self.key_parameters();
        if !keys.is_empty() {
            s.push_str(&format!("{}:\n", t("Key parameters")));
            for (k, v) in &keys {
                s.push_str(&format!("  {}: {}\n", k, v));
            }
            s.push('\n');
        }
        s.push_str(&format!("{}:\n", t("Primers (5' -> 3')")));
        for p in &self.primers {
            let stats = tf(
                "{} nt; annealing {} nt, Tm {} °C, GC {}%",
                &[&p.len().to_string(), &p.anneal_len.to_string(), &format!("{:.1}", p.tm), &format!("{:.0}", p.gc)],
            );
            let tail = if p.note.is_empty() { String::new() } else { format!("  [{}]", p.note) };
            s.push_str(&format!("  {:<22} {}  ({}){}\n", p.name, p.sequence, stats, tail));
        }
        if !self.programs.is_empty() {
            s.push_str(&format!("\n{}:\n", t("PCR programmes")));
            for (name, prog) in &self.programs {
                s.push_str(&format!("  {}: {}\n", name, prog.text()));
            }
        }
        s.push_str(&format!("\n{}:\n", t("Workflow")));
        for (i, step) in self.steps.iter().enumerate() {
            s.push_str(&format!("  {}. {}\n", i + 1, step));
        }
        if !self.validations.is_empty() {
            s.push_str(&format!("\n{}:\n", t("In-silico validation")));
            for v in &self.validations {
                s.push_str(&format!("  [{}] {} — {}\n", if v.ok { t("OK") } else { t("FAILED") }, v.label, v.detail));
            }
        }
        for m in &self.messages {
            s.push_str(&format!("\n{}: {}", t("Note"), m));
        }
        s
    }
}

/// PCR programme conditions as a marked line: the annealing and extension conditions and the
/// cycle count are the key values highlighted in the printed protocol.
pub fn program_marked(prog: &PcrProgram) -> String {
    tf(
        "[[annealing {} °C]] for {} s · [[extension {} °C for {} s]] · [[{} cycles]] · final extension {} s",
        &[
            &fmt_c(prog.anneal_c),
            &prog.anneal_s.to_string(),
            &fmt_c(prog.extend_c),
            &prog.extend_s.to_string(),
            &prog.cycles.to_string(),
            &prog.final_extend_s.to_string(),
        ],
    )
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
        mismatches: Vec::new(),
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
        title: t("Gibson assembly primers").to_string(),
        primers: Vec::new(),
        programs: Vec::new(),
        steps: Vec::new(),
        validations: Vec::new(),
        ok: false,
        product_len: 0,
        messages: Vec::new(),
        diagnostics: Vec::new(),
        design: None,
        process: None,
    };
    let Some(product) = &eval.product else {
        res.messages.extend(eval.messages.iter().cloned());
        if res.messages.is_empty() {
            res.messages.push(t("The assembly could not be evaluated.").to_string());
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
    // fragments in product order for the cloning-process diagram
    let mut fragments: Vec<ProcessFragment> = Vec::new();

    // --- backbone ---
    match product.linearization {
        crate::homology::Linearization::Circular { pos } => {
            let vlen = vector.len();
            let a = choose_anneal_len(|l| primer_tm(&slice_circ(&vector.seq, pos as isize, l, true)), vlen.min(MAX_ANNEAL));
            let f_seq = slice_circ(&vector.seq, pos as isize, a, true);
            let r_seq = sequtil::revcomp(&slice_circ(&vector.seq, pos as isize - a as isize, a, true));
            let fname = format!("{}_F", short_name(&vname));
            let rname = format!("{}_R", short_name(&vname));
            let fp = mk_primer(&fname, f_seq, &vname, a, tf("linearises the vector at nt {}", &[&(pos + 1).to_string()]));
            let rp = mk_primer(&rname, r_seq, &vname, a, tf("linearises the vector at nt {}", &[&pos.to_string()]));
            let mut expected = vector.seq.clone();
            expected.rotate_left(pos % vlen.max(1));
            amplicons.push((tf("{} backbone ({})", &[&vname, &vlen.to_string()]), (*vector).clone(), fp, rp, expected));
            if !junctions.is_empty() {
                let start = junctions.get(n).or_else(|| junctions.last()).map(|j| j.sequence.clone()).unwrap_or_default();
                let end = junctions.first().map(|j| j.sequence.clone()).unwrap_or_default();
                fragments.push(ProcessFragment {
                    label: tf("{} backbone", &[&vname]),
                    template: vname.clone(),
                    template_circular: vector.is_circular(),
                    length: vlen,
                    amplicon_len: vlen,
                    forward: String::new(),
                    reverse: String::new(),
                    start_overlap: start,
                    end_overlap: end,
                    mutation: None,
                });
            }
        }
        crate::homology::Linearization::Linear => {
            res.messages.push(tf("{} is already linear: use it directly as the backbone (no PCR needed).", &[&vname]));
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
            res.messages.push(tf("{} is too short to amplify ({} bp).", &[&name, &len.to_string()]));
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
            tf("5' arm {} bp to {} ({})", &[&prefix.to_string(), &junctions[k].left, &junctions[k].sequence]),
        );
        let rp = mk_primer(
            &format!("{}_R", base),
            r_seq,
            &name,
            a_r,
            tf("5' arm {} bp to {} ({})", &[&suffix.to_string(), &junctions[k + 1].right, &junctions[k + 1].sequence]),
        );
        amplicons.push((tf("{} insert ({})", &[&name, &len.to_string()]), ins.clone(), fp, rp, ins.seq.clone()));
        fragments.push(ProcessFragment {
            label: tf("{} insert", &[&name]),
            template: name.clone(),
            template_circular: ins.is_circular(),
            length: len,
            amplicon_len: len,
            forward: String::new(),
            reverse: String::new(),
            start_overlap: junctions[k].sequence.clone(),
            end_overlap: junctions[k + 1].sequence.clone(),
            mutation: None,
        });
    }

    // --- validate: in-silico PCR then re-assembly from the amplicons ---
    let mut amplicon_docs: Vec<DnaDoc> = Vec::new();
    for (ai, (aname, tmpl, fp, rp, expected)) in amplicons.iter().enumerate() {
        res.primers.push(fp.clone());
        res.primers.push(rp.clone());
        if let Some(f) = fragments.get_mut(ai) {
            f.forward = fp.name.clone();
            f.reverse = rp.name.clone();
        }
        let ev = cloning::evaluate_pcr(tmpl, &fp.sequence, &rp.sequence, None);
        let ok = ev.ok && ev.product.as_ref().map(|p| p.seq.eq_ignore_ascii_case(expected)).unwrap_or(false);
        let detail = match &ev.product {
            Some(p) if ok => tf("{} bp amplicon from {}", &[&p.seq.len().to_string(), &tmpl.display_name()]),
            Some(p) => tf("unexpected product ({} bp, expected {} bp)", &[&p.seq.len().to_string(), &expected.len().to_string()]),
            None => ev.messages.join("; "),
        };
        res.validations.push(Validation { label: tf("In-silico PCR: {}", &[aname]), ok, detail });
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
            Some(p) if ok => tf("{} bp circular product identical to the designed assembly", &[&p.seq.len().to_string()]),
            Some(p) => tf("assembled {} bp, which differs from the designed {} bp product", &[&p.seq.len().to_string(), &product.seq.len().to_string()]),
            None => check.messages.join("; "),
        };
        res.validations.push(Validation { label: t("Gibson assembly of the PCR products").to_string(), ok, detail });
        res.ok = ok && res.validations.iter().all(|v| v.ok);
    } else {
        res.validations.push(Validation {
            label: t("Gibson assembly of the PCR products").to_string(),
            ok: false,
            detail: t("not every amplicon passed the in-silico PCR").to_string(),
        });
        res.ok = false;
    }

    // --- workflow ---
    let mut steps: Vec<String> = Vec::new();
    for (i, (aname, _, fp, rp, expected)) in amplicons.iter().enumerate() {
        let prog = &res.programs[i].1;
        steps.push(tf(
            "PCR — amplify {} with {} and {}: {} (amplicon {} bp).",
            &[aname, &fp.name, &rp.name, &prog.text(), &(expected.len() + fp.tail.len() + rp.tail.len()).to_string()],
        ));
    }
    steps.push(t("Purify the PCR products (spin column or gel) and measure their concentration.").to_string());
    let jtxt: Vec<String> = junctions.iter().map(|j| tf("{} → {} ({} bp, {})", &[&j.left, &j.right, &j.overlap.to_string(), &j.sequence])).collect();
    steps.push(tf(
        "Gibson assembly — combine the backbone and inserts at a 1:2 vector:insert molar ratio (0.02–0.1 pmol backbone) with Gibson master mix: 50 °C for 15–60 min, then hold at 4 °C. Homology arms: {}.",
        &[&jtxt.join("; ")],
    ));
    steps.push(t("Transform 2–5 µL of the reaction into chemically competent E. coli (heat shock 42 °C, 45 s), recover in SOC for 1 h and plate on the selection antibiotic.").to_string());
    let pname = product_name(eval, &vname);
    steps.push(tf("Verify clones by colony PCR or sequencing; expected product: {} ({} bp, circular).", &[&pname, &product.seq.len().to_string()]));
    res.steps = steps;
    res.title = tf("Gibson assembly: {} ({} bp)", &[&pname, &product.seq.len().to_string()]);
    res.process = Some(CloningProcess {
        kind: ProcessKind::GibsonAssembly,
        enzyme: String::new(),
        fragments,
        product_name: pname,
        product_len: product.seq.len(),
        circular: true,
    });
    res
}

fn product_name(eval: &HomologyEval, _vector: &str) -> String {
    if eval.fragment_names.len() <= 1 {
        t("product").to_string()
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
        title: tf("Golden Gate ({}) assembly primers", &[enzyme_name]),
        primers: Vec::new(),
        programs: Vec::new(),
        steps: Vec::new(),
        validations: Vec::new(),
        ok: false,
        product_len: 0,
        messages: Vec::new(),
        diagnostics: Vec::new(),
        design: None,
        process: None,
    };
    // Read-only facts from the assembly evaluation shown beside the validation report.
    res.diagnostics = eval.diagnostics.clone();
    let Some(enz) = type_iis(enzyme_name) else {
        res.messages.push(tf("{} is not a Type IIS enzyme leaving 5' overhangs.", &[enzyme_name]));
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
    res.title = tf("Golden Gate ({}) assembly: {} bp circular product", &[&enz.name, &product.seq.len().to_string()]);

    // fragments in product order
    let frags: Vec<&cloning::GgFragment> = product.order.iter().map(|&i| &eval.fragments[i]).collect();
    if frags.is_empty() {
        res.messages.push(t("The assembly has no fragments.").to_string());
        return res;
    }
    let spacer = vec![b'N'; enz.spacer]; // filled with A: any base works between site and overhang
    let spacer: Vec<u8> = spacer.iter().map(|_| b'A').collect();
    let mut amplicons: Vec<(String, DnaDoc, DesignedPrimer, DesignedPrimer, Vec<u8>)> = Vec::new();
    let mut fragments: Vec<ProcessFragment> = Vec::new();
    for (fi, f) in frags.iter().enumerate() {
        let part = parts[f.part_idx];
        let plen = part.seq.len();
        let circular = part.is_circular();
        let len = f.seq.len();
        let fname = format!("{}_frag{}", short_name(&part.display_name()), fi + 1);
        // the fragment sequence must be a contiguous slice of its part (wrapping if circular)
        let slice_ok = (0..len).all(|k| base_at(&part.seq, f.src_start as isize + k as isize, circular) == f.seq[k].to_ascii_uppercase());
        if !slice_ok || len < MIN_ANNEAL + 12 {
            res.messages.push(tf("{} ({} bp) is not a plain slice of {}; prepare it directly instead of by PCR.", &[&fname, &len.to_string(), &part.display_name()]));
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
            tf("{} site + {} overhang", &[&enz.name, &start_oh]),
        );
        let rp = mk_primer(
            &format!("{}_R", short_name(&part.display_name())),
            r_seq,
            &part.display_name(),
            a_r,
            tf("{} site + {} overhang", &[&enz.name, &end_oh]),
        );
        let mut expected = f.seq.clone();
        expected.make_ascii_uppercase();
        amplicons.push((tf("{} fragment {} ({} bp)", &[&part.display_name(), &(fi + 1).to_string(), &len.to_string()]), (*part).clone(), fp, rp, expected));
        fragments.push(ProcessFragment {
            label: tf("{} fragment {}", &[&part.display_name(), &(fi + 1).to_string()]),
            template: part.display_name(),
            template_circular: part.is_circular(),
            length: len,
            amplicon_len: len + 2 * (enz.site.len() + enz.spacer),
            forward: String::new(),
            reverse: String::new(),
            start_overlap: start_oh,
            end_overlap: end_oh,
            mutation: None,
        });
    }
    if amplicons.len() != frags.len() {
        res.validations.push(Validation { label: t("Golden Gate of the amplicons").to_string(), ok: false, detail: t("not every fragment could be assigned primers").to_string() });
        return res;
    }

    let mut amplicon_docs: Vec<DnaDoc> = Vec::new();
    for (ai, (aname, tmpl, fp, rp, expected)) in amplicons.iter().enumerate() {
        res.primers.push(fp.clone());
        res.primers.push(rp.clone());
        if let Some(f) = fragments.get_mut(ai) {
            f.forward = fp.name.clone();
            f.reverse = rp.name.clone();
        }
        let ev = cloning::evaluate_pcr(tmpl, &fp.sequence, &rp.sequence, None);
        let mut ok = ev.ok && ev.product.is_some();
        let mut detail = match &ev.product {
            Some(p) => tf("{} bp amplicon (+{} bp of {} sites and spacers)", &[&p.seq.len().to_string(), &(fp.tail.len() + rp.tail.len()).to_string(), &enz.name]),
            None => ev.messages.join("; "),
        };
        if let Some(p) = &ev.product {
            // the amplicon must contain the fragment between its two sites and start/end as designed
            let core_start = enz.site.len() + enz.spacer;
            let core_end = p.seq.len() - (enz.site.len() + enz.spacer + enz.oh_len);
            if core_end <= core_start || !p.seq[core_start..core_end].eq_ignore_ascii_case(expected) {
                ok = false;
                detail = t("the amplicon body does not match the fragment").to_string();
            }
        }
        res.validations.push(Validation { label: tf("In-silico PCR: {}", &[aname]), ok, detail });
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
            Some(p) if ok => tf("{} bp circular product identical to the designed assembly ({} fragments)", &[&p.seq.len().to_string(), &check.product.as_ref().unwrap().order.len().to_string()]),
            Some(p) => tf("assembled {} bp, which differs from the designed {} bp product", &[&p.seq.len().to_string(), &product.seq.len().to_string()]),
            None => check.messages.join("; "),
        };
        res.validations.push(Validation { label: tf("Golden Gate ({}) assembly of the PCR products", &[&enz.name]), ok, detail });
    } else {
        res.validations.push(Validation { label: tf("Golden Gate ({}) assembly of the PCR products", &[&enz.name]), ok: false, detail: t("not every amplicon passed the in-silico PCR").to_string() });
    }
    res.ok = res.validations.iter().all(|v| v.ok) && !res.validations.is_empty();

    // workflow
    let mut steps: Vec<String> = Vec::new();
    for (i, (aname, _, fp, rp, expected)) in amplicons.iter().enumerate() {
        let prog = &res.programs[i].1;
        steps.push(tf("PCR — amplify {} with {} and {}: {}.", &[aname, &fp.name, &rp.name, &prog.text()]));
        let _ = expected;
    }
    steps.push(t("Optional: digest the PCR mix with DpnI (37 °C, 30 min) to remove the plasmid template, then purify the amplicons and measure their concentration.").to_string());
    steps.push(tf(
        "Golden Gate reaction — equimolar pool of all fragments (30–50 fmol each) in T4 DNA ligase buffer with {} and T4 DNA ligase: 30–50 cycles of 37 °C 2 min / 16 °C 2 min (or 37 °C 60 min), then 60 °C 5 min and 80 °C 5 min.",
        &[&enz.name],
    ));
    steps.push(t("Transform 2–5 µL into chemically competent E. coli, recover and plate on the selection antibiotic.").to_string());
    steps.push(tf(
        "Verify clones by colony PCR or sequencing; expected product: {} bp circular plasmid built from {} fragments (overhangs: {}).",
        &[
            &product.seq.len().to_string(),
            &frags.len().to_string(),
            &frags.iter().map(|f| f.start_oh.to_ascii_uppercase()).collect::<Vec<_>>().join(" · "),
        ],
    ));
    res.steps = steps;
    let product_name: String = frags.iter().map(|f| parts[f.part_idx].display_name()).collect::<Vec<_>>().join(" + ");
    res.process = Some(CloningProcess {
        kind: ProcessKind::GoldenGateAssembly,
        enzyme: enz.name.clone(),
        fragments,
        product_name,
        product_len: product.seq.len(),
        circular: true,
    });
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
    let from = chars.next().ok_or_else(|| t("Enter a protein change such as L72M.").to_string())?;
    let rest: String = chars.collect();
    let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
    let to_s: String = rest[digits.len()..].to_string();
    if digits.is_empty() || to_s.chars().count() != 1 {
        return Err(tf("\"{}\" is not a protein change — use the form L72M (reference residue, position, new residue).", &[input.trim()]));
    }
    let from = from.to_ascii_uppercase();
    let to = to_s.chars().next().unwrap().to_ascii_uppercase();
    let aa_ok = |c: char| c == '*' || "ACDEFGHIKLMNPQRSTVWY".contains(c);
    if !aa_ok(from) || !aa_ok(to) {
        return Err(tf("\"{}\" contains an unknown amino-acid letter (use one-letter codes, * for a stop).", &[input.trim()]));
    }
    let pos: usize = digits.parse().map_err(|_| tf("\"{}\": the position is too large.", &[input.trim()]))?;
    if pos == 0 {
        return Err(t("Residue positions start at 1.").to_string());
    }
    if from == to {
        return Err(tf("{} is the same residue — nothing to mutate.", &[&format!("{}{}", from, pos)]));
    }
    Ok(ProteinMutation { from, pos, to })
}

/// The codon table: amino acid → codons.
pub fn codons_for(aa: char) -> &'static [&'static str] {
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
            CodonSpecies::Ecoli => t("E. coli"),
            CodonSpecies::Human => t("Human"),
            CodonSpecies::Mouse => t("Mouse"),
            CodonSpecies::Rat => t("Rat"),
            CodonSpecies::Yeast => t("S. cerevisiae"),
            CodonSpecies::Pombe => t("S. pombe"),
            CodonSpecies::Fly => t("D. melanogaster"),
            CodonSpecies::Zebrafish => t("Zebrafish"),
            CodonSpecies::Worm => t("C. elegans"),
            CodonSpecies::Arabidopsis => t("A. thaliana"),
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
        return Err(tf("{} is not a coding (CDS) feature — protein changes need a CDS.", &[&feature.name]));
    }
    let dna = crate::mutations::feature_dna(feature, &doc.seq, doc.len());
    let skip = feature.qualifier("codon_start").and_then(|v| v.trim().parse::<usize>().ok()).unwrap_or(1).saturating_sub(1);
    let frame = skip % 3;
    let proto = crate::mutations::translate_feature(feature, &dna);
    let prot_chars: Vec<char> = proto.chars().collect();
    let codon_index = pm.pos - 1;
    if codon_index >= prot_chars.len() {
        let n_res = prot_chars.iter().take_while(|c| **c != '*').count().to_string();
        let shape = if prot_chars.len() > 1 && *prot_chars.last().unwrap() == '*' {
            tf("{} aa + stop", &[&(prot_chars.len() - 1).to_string()])
        } else {
            tf("{} aa", &[&prot_chars.len().to_string()])
        };
        return Err(tf(
            "{} has {} residues ({}); {} is outside the protein.",
            &[&feature.name, &n_res, &shape, &format!("{}{}", pm.from, pm.pos)],
        ));
    }
    let actual = prot_chars[codon_index];
    if actual != pm.from {
        if !opts.ignore_wt {
            return Err(tf(
                "Residue {} of {} is {} ({}), not {} — check the reference residue (or tick Ignore WT to mutate this position anyway).",
                &[&pm.pos.to_string(), &feature.name, &actual.to_string(), &pm.label(), &pm.from.to_string()],
            ));
        }
        pm.from = actual;
    }
    let dna_idx = frame + 3 * codon_index;
    if dna_idx + 3 > dna.len() {
        return Err(tf("Codon {} of {} is incomplete.", &[&pm.pos.to_string(), &feature.name]));
    }
    let old_codon = [dna[dna_idx].to_ascii_uppercase(), dna[dna_idx + 1].to_ascii_uppercase(), dna[dna_idx + 2].to_ascii_uppercase()];
    let new_codon = best_codon_with(&old_codon, pm.to, opts.species).ok_or_else(|| tf("No codon for {}", &[&pm.to.to_string()]))?;
    let mut codon_doc_pos = [0usize; 3];
    let mut edits = Vec::new();
    let mut c_positions = Vec::new();
    let reverse = feature.directionality == 2;
    for j in 0..3 {
        let dpos = feature_dna_index_to_doc(feature, doc.len(), dna_idx + j).ok_or_else(|| t("Could not map the codon onto the sequence.").to_string())?;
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

/// One mutagenesis reaction: the protein changes it introduces. Usually a single change; when
/// several changes are proximal (their codons fit into the same primer — see
/// [`MERGE_WINDOW_BP`]) they are merged into one set and designed together, so one primer pair
/// (Gibson whole-plasmid PCR) or one two-fragment Golden Gate reaction installs them all.
#[derive(Clone, Debug)]
pub struct MutSet {
    /// The changes, ordered by their first codon base on the template.
    pub plans: Vec<MutPlan>,
}

impl MutSet {
    /// A set holding one change.
    pub fn single(plan: MutPlan) -> MutSet {
        MutSet { plans: vec![plan] }
    }

    /// True when several protein changes are made in this one reaction.
    pub fn merged(&self) -> bool {
        self.plans.len() > 1
    }

    /// The protein change labels in order, e.g. `K56F` or `L45F + Q48W`.
    pub fn label(&self) -> String {
        self.plans.iter().map(|p| p.mutation.label()).collect::<Vec<_>>().join(" + ")
    }

    /// Compact protein change labels for primer names: `L45F_Q48W`.
    pub fn tag(&self) -> String {
        self.plans.iter().map(|p| p.mutation.label()).collect::<Vec<_>>().join("_")
    }

    /// Codon changes old → new, e.g. `AAA → TTC` or `AAA → TTC, CAG → TGG`.
    pub fn codon_changes(&self) -> String {
        self.plans
            .iter()
            .map(|p| format!("{} → {}", String::from_utf8_lossy(&p.old_codon), String::from_utf8_lossy(&p.new_codon)))
            .collect::<Vec<_>>()
            .join(", ")
    }

    /// Template span of all codons: (first base, last base), 0-based doc positions.
    pub fn span(&self) -> (usize, usize) {
        let lo = self.plans.iter().flat_map(|p| p.codon_doc_pos).min().unwrap_or(0);
        let hi = self.plans.iter().flat_map(|p| p.codon_doc_pos).max().unwrap_or(0);
        (lo, hi)
    }

    /// All top-strand substitutions, sorted by template position.
    pub fn edits(&self) -> Vec<(usize, u8, u8)> {
        let mut e: Vec<(usize, u8, u8)> = self.plans.iter().flat_map(|p| p.edits.iter().copied()).collect();
        e.sort_by_key(|x| x.0);
        e.dedup();
        e
    }

    /// The template with every change of the set applied (substitutions only, same length).
    pub fn mutated_doc(&self, doc: &DnaDoc) -> DnaDoc {
        let mut m = doc.clone();
        for (pos, _, to) in self.edits() {
            m.seq[pos] = to;
        }
        m
    }

    /// DNA changes in coding order, each at its own coding position: `166A>T 167A>T 168A>C`.
    pub fn edit_str(&self) -> String {
        let mut out: Vec<String> = Vec::new();
        for p in &self.plans {
            for (i, &(_, from, to)) in p.edits.iter().enumerate() {
                let c = p.c_positions.get(i).or_else(|| p.c_positions.first()).copied().unwrap_or(0);
                out.push(format!("{}{}>{}", c, from as char, to as char));
            }
        }
        out.join(" ")
    }

    /// Marked description of the codon changes for the report, one clause per change:
    /// `codon 45 (AAA) → F ([[TTC]]) = [[L45F]]; codon 48 (CAG) → W ([[TGG]]) = [[Q48W]]; DNA
    /// change [[166A>T …]]` (`[[…]]` spans are the key values highlighted in the PDF / Word
    /// protocol).
    pub fn design_text(&self) -> String {
        if self.plans.len() == 1 {
            let p = &self.plans[0];
            let old_s = String::from_utf8_lossy(&p.old_codon);
            let new_s = String::from_utf8_lossy(&p.new_codon);
            return tf(
                "codon {} ({}) → {} ([[{}]]) = [[{}]]; DNA change [[{}]]",
                &[&p.mutation.pos.to_string(), &old_s, &p.mutation.to.to_string(), &new_s, &p.mutation.label(), &self.edit_str()],
            );
        }
        let mut parts: Vec<String> = Vec::new();
        for p in &self.plans {
            let old_s = String::from_utf8_lossy(&p.old_codon);
            let new_s = String::from_utf8_lossy(&p.new_codon);
            parts.push(tf(
                "codon {} ({}) → {} ([[{}]]) = [[{}]]",
                &[&p.mutation.pos.to_string(), &old_s, &p.mutation.to.to_string(), &new_s, &p.mutation.label()],
            ));
        }
        parts.push(tf("DNA change [[{}]]", &[&self.edit_str()]));
        parts.join("; ")
    }
}

/// Primer-name stem of a set: `{stem}_Mut` for a single change (as before) and
/// `{stem}_Mut_L45F_Q48W` for changes merged into one reaction, so the primers of different
/// reactions keep different names.
fn primer_stem(doc_stem: &str, set: &MutSet) -> String {
    if set.merged() {
        format!("{}_Mut_{}", doc_stem, set.tag())
    } else {
        format!("{}_Mut", doc_stem)
    }
}

/// Gibson mutagenesis: whole-plasmid inverse PCR with back-to-back primers (the forward primer
/// carries the mutation and a 5' tail duplicating the last bases of the product), followed by
/// Gibson circularisation of the linear amplicon. Validated by in-silico PCR and by checking the
/// terminal homology and the assembled sequence against the mutated plasmid. A merge of several
/// proximal changes puts them all into the middle of the same forward primer, so one primer
/// pair and one reaction install them together.
pub fn design_mutagenesis_gibson(doc: &DnaDoc, feature: &Feature, set: &MutSet) -> DesignResult {
    let mut res = DesignResult {
        strategy: Strategy::Gibson,
        enzyme: String::new(),
        title: format!("Gibson mutagenesis: {} {}", feature.name, set.label()),
        primers: Vec::new(),
        programs: Vec::new(),
        steps: Vec::new(),
        validations: Vec::new(),
        ok: false,
        product_len: doc.len(),
        messages: Vec::new(),
        diagnostics: Vec::new(),
        design: None,
        process: None,
    };
    if !doc.is_circular() {
        res.messages.push(t("Whole-plasmid inverse PCR needs a circular plasmid template.").to_string());
        return res;
    }
    let len = doc.len();
    let mdoc = set.mutated_doc(doc);
    let (lo, hi) = set.span();
    if len < 120 {
        res.messages.push(t("The plasmid is too small for whole-plasmid mutagenesis primers.").to_string());
        return res;
    }
    let ov = GIBSON_OVERLAP.min(len / 6); // terminal homology for circularisation
    let flank3 = choose_anneal_len(|l| primer_tm(&slice_circ(&doc.seq, hi as isize + 1, l, true)), 24.min(len / 4));
    let flank5 = MUT_FLANK_5.min(len / 4);
    let a = lo as isize - flank5 as isize; // 5' start of the annealing part on the top strand
    let rev_len = choose_anneal_len(|l| primer_tm(&sequtil::revcomp(&slice_circ(&doc.seq, a - l as isize, l, true))), 24.min(len / 4));
    // forward primer: [overlap tail] [template a..lo] [template lo..=hi with the mutations]
    // [template hi+1..hi+1+flank3]
    let mut f_seq: Vec<u8> = Vec::new();
    f_seq.extend_from_slice(&slice_circ(&doc.seq, a - ov as isize, ov, true));
    f_seq.extend_from_slice(&slice_circ(&doc.seq, a, flank5, true));
    let mid_start = f_seq.len();
    let mid_wt = slice_circ(&doc.seq, lo as isize, hi - lo + 1, true);
    let mid_mut = slice_circ(&mdoc.seq, lo as isize, hi - lo + 1, true);
    f_seq.extend_from_slice(&mid_mut);
    // the bases that differ from the template come from the mutated codon(s): remember where
    // they sit in the primer so the interface and the printed protocol can highlight them
    let mismatches: Vec<usize> = (0..mid_mut.len())
        .filter(|&k| mid_mut[k].to_ascii_uppercase() != mid_wt[k].to_ascii_uppercase())
        .map(|k| mid_start + k)
        .collect();
    f_seq.extend_from_slice(&slice_circ(&doc.seq, hi as isize + 1, flank3, true));
    // reverse primer: reverse complement of the rev_len bases just upstream of a
    let r_seq = sequtil::revcomp(&slice_circ(&doc.seq, a - rev_len as isize, rev_len, true));
    let stem = short_name(&doc.stem());
    let pstem = primer_stem(&stem, set);
    let label = set.label();
    let codon_s = set.codon_changes();
    let note = if set.merged() {
        tf("{} ({}), plus {} bp Gibson overlap", &[&label, &codon_s, &ov.to_string()])
    } else {
        tf(
            "{} ({} → {}), plus {} bp Gibson overlap",
            &[&label, &String::from_utf8_lossy(&set.plans[0].old_codon), &String::from_utf8_lossy(&set.plans[0].new_codon), &ov.to_string()],
        )
    };
    let mut fp = mk_primer(&format!("{}_F", pstem), f_seq, &doc.display_name(), flank3, note);
    fp.mismatches = mismatches;
    let rp = mk_primer(&format!("{}_R", pstem), r_seq, &doc.display_name(), rev_len, t("back-to-back across the mutation (whole-plasmid PCR)").to_string());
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
            tf(
                "{} bp linear amplicon ({} bp plasmid + {} bp terminal overlap); carries {} ({}, c.{})",
                &[&p.seq.len().to_string(), &len.to_string(), &ov.to_string(), &label, &codon_s, &set.edit_str()],
            )
        } else if !same {
            t("the amplicon does not match the mutated plasmid").to_string()
        } else if !circular {
            t("the amplicon ends do not share the Gibson overlap").to_string()
        } else {
            tf("unexpected amplicon length {} bp (expected {} bp)", &[&p.seq.len().to_string(), &expected_len.to_string()])
        };
    }
    res.validations.push(Validation { label: t("In-silico PCR: whole-plasmid inverse PCR").to_string(), ok: pcr_ok, detail });
    let prog = PcrProgram::from_primer_tm(fp.tm, rp.tm, expected_len, 25, true);
    res.programs.push((tf("{} whole plasmid", &[&doc.display_name()]), prog.clone()));
    let mut asm_ok = false;
    let mut asm_detail = t("PCR failed").to_string();
    if let Some(p) = &ev.product {
        let ov_ok = p.seq.len() >= 2 * ov && p.seq[..ov].eq_ignore_ascii_case(&p.seq[p.seq.len() - ov..]);
        let assembled = &p.seq[..p.seq.len().saturating_sub(ov)];
        asm_ok = pcr_ok && ov_ok && cyclic_eq(assembled, &mdoc.seq);
        asm_detail = if asm_ok {
            tf(
                "{} bp terminal overlap → circular {} bp plasmid identical to the mutant ({}); {}",
                &[&ov.to_string(), &assembled.len().to_string(), &label, &summary_changes(doc, &mdoc)],
            )
        } else {
            t("circularisation does not reproduce the mutant plasmid").to_string()
        };
    }
    res.validations.push(Validation { label: t("Gibson circularisation of the amplicon").to_string(), ok: asm_ok, detail: asm_detail });
    res.ok = pcr_ok && asm_ok;
    res.title = if set.merged() {
        tf("Gibson mutagenesis: {} {} ({}: {})", &[&feature.name, &label, &short_name(&doc.stem()), &codon_s])
    } else {
        tf(
            "Gibson mutagenesis: {} {} ({}: {} → {})",
            &[
                &feature.name,
                &label,
                &short_name(&doc.stem()),
                &String::from_utf8_lossy(&set.plans[0].old_codon),
                &String::from_utf8_lossy(&set.plans[0].new_codon),
            ],
        )
    };

    let design = set.design_text();
    let thermo = slice_circ(&doc.seq, a - ov as isize, ov, true);
    let thermo_s = String::from_utf8_lossy(&thermo).to_string();
    res.steps = vec![
        format!("{}.", tf("Design: {}", &[&strip_marks(&design)])),
        tf(
            "PCR — whole-plasmid inverse PCR on {} with {} and {}: {} ({} bp amplicon).",
            &[&doc.display_name(), &fp.name, &rp.name, &prog.text(), &expected_len.to_string()],
        ),
        t("Digest with DpnI (37 °C, 30 min) to remove the methylated template plasmid, then purify the amplicon (column or gel).").to_string(),
        tf(
            "Gibson circularisation — incubate the amplicon (0.05–0.2 pmol) with Gibson master mix at 50 °C for 15–60 min, then hold at 4 °C; the {} bp terminal overlap ({}) circularises the plasmid.",
            &[&ov.to_string(), &thermo_s],
        ),
        t("Transform 2–5 µL into chemically competent E. coli, recover and plate on the selection antibiotic.").to_string(),
        tf(
            "Verify clones by sequencing the whole {} ({} bp); the product carries {} and is otherwise identical to {}.",
            &[&feature.name, &len.to_string(), &label, &doc.display_name()],
        ),
    ];
    res.design = Some(design);
    res.process = Some(CloningProcess {
        kind: ProcessKind::GibsonMutagenesis,
        enzyme: String::new(),
        fragments: vec![ProcessFragment {
            label: tf("{} (whole plasmid)", &[&doc.display_name()]),
            template: doc.display_name(),
            template_circular: doc.is_circular(),
            length: len,
            amplicon_len: expected_len,
            forward: fp.name.clone(),
            reverse: rp.name.clone(),
            start_overlap: thermo_s.clone(),
            end_overlap: thermo_s,
            mutation: Some((label.clone(), codon_s.clone())),
        }],
        product_name: tf("{} ({})", &[&doc.display_name(), &label]),
        product_len: len,
        circular: true,
    });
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
                    return tf("protein change {}", &[&labels.join(", ")]);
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
/// When several proximal changes are merged into one reaction, the overhang is placed on one of
/// them (the anchor) and the other changes are carried as mismatched bases in the 3' annealing
/// part of the fragment A forward primer (changes downstream of the overhang) or of the
/// fragment B reverse primer (changes upstream of it); the anchor is tried in turn until a
/// design validates.
pub fn design_mutagenesis_gg(doc: &DnaDoc, feature: &Feature, set: &MutSet, enzyme_name: &str) -> DesignResult {
    let n = set.plans.len().max(1);
    let mut first: Option<DesignResult> = None;
    for anchor in 0..n {
        let r = design_mutagenesis_gg_anchor(doc, feature, set, enzyme_name, anchor);
        if r.ok {
            return r;
        }
        if first.is_none() {
            first = Some(r);
        }
    }
    first.unwrap_or_else(|| design_mutagenesis_gg_anchor(doc, feature, set, enzyme_name, 0))
}

/// The `(old, new)` codon strings of a single-change set (`AAA`, `TTC`), for the report phrases
/// that keep the `AAA → TTC` arrow form.
fn single_codons(set: &MutSet) -> (String, String) {
    let p = &set.plans[0];
    (String::from_utf8_lossy(&p.old_codon).to_string(), String::from_utf8_lossy(&p.new_codon).to_string())
}

/// One Golden Gate mutagenesis attempt with the overhang anchored on `set.plans[anchor_idx]`.
fn design_mutagenesis_gg_anchor(doc: &DnaDoc, feature: &Feature, set: &MutSet, enzyme_name: &str, anchor_idx: usize) -> DesignResult {
    let mut res = DesignResult {
        strategy: Strategy::GoldenGate,
        enzyme: enzyme_name.to_string(),
        title: format!("Golden Gate mutagenesis: {} {}", feature.name, set.label()),
        primers: Vec::new(),
        programs: Vec::new(),
        steps: Vec::new(),
        validations: Vec::new(),
        ok: false,
        product_len: doc.len(),
        messages: Vec::new(),
        diagnostics: Vec::new(),
        design: None,
        process: None,
    };
    let Some(enz) = type_iis(enzyme_name) else {
        res.messages.push(tf("{} is not a Type IIS enzyme leaving 5' overhangs.", &[enzyme_name]));
        return res;
    };
    if !doc.is_circular() {
        res.messages.push(t("Two-fragment Golden Gate mutagenesis needs a circular plasmid template.").to_string());
        return res;
    }
    let len = doc.len();
    let mdoc = set.mutated_doc(doc);
    if len < 240 || set.plans.is_empty() {
        res.messages.push(t("The plasmid is too short to split into two Golden Gate fragments.").to_string());
        return res;
    }
    let anchor = &set.plans[anchor_idx.min(set.plans.len() - 1)];
    let lo = anchor.codon_doc_pos.iter().copied().min().unwrap();
    let hi = anchor.codon_doc_pos.iter().copied().max().unwrap();
    // Overhang 1 covers the anchor's mutated codon: a 4-nt window (on the mutant) containing lo..=hi.
    let mut s1 = lo.saturating_sub(1);
    if s1 + 3 < hi {
        s1 = lo;
    }
    if hi - s1 > 3 {
        res.messages.push(t("The mutated codon does not fit into one 4-nt overhang.").to_string());
        return res;
    }
    let oh1_mut: Vec<u8> = (0..4).map(|k| mdoc.seq[(s1 + k) % len].to_ascii_uppercase()).collect();
    let oh1_wt: Vec<u8> = (0..4).map(|k| doc.seq[(s1 + k) % len].to_ascii_uppercase()).collect();
    let pal = |oh: &[u8]| sequtil::revcomp(oh) == oh;
    if pal(&oh1_mut) {
        res.messages.push(tf("The mutant overhang {} is palindromic — try the other strand's codon or another enzyme.", &[&String::from_utf8_lossy(&oh1_mut)]));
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
        res.messages.push(t("No suitable second overhang found.").to_string());
        return res;
    }
    // fragments: F1 = mutant[s1..s2), F2 = template[s2..s1+len)
    let l1 = (s2 + len - s1) % len;
    if l1 < 60 || len - l1 < 60 {
        res.messages.push(t("The two fragments would be too short — choose another enzyme or split point.").to_string());
        return res;
    }
    let spacer = vec![b'A'; enz.spacer];
    let stem = short_name(&doc.stem());
    let pstem = primer_stem(&stem, set);
    let label = set.label();
    let codon_s = set.codon_changes();
    let oh1_s = String::from_utf8_lossy(&oh1_mut).to_string();
    let oh2_s = String::from_utf8_lossy(&oh2).to_string();
    let tail_off = enz.site.len() + enz.spacer;
    // changes merged into this reaction that are not part of the overhang: downstream of the
    // overhang they are carried by the forward primer of fragment A, upstream of it by the
    // reverse primer of fragment B, as mismatched bases of the 3' annealing part — which must
    // keep MIN_3P_EXACT matching bases at the 3' end so the primer still anneals
    let edits = set.edits();
    let oh_end = s1 + 4;
    let down_max = edits.iter().map(|e| e.0).filter(|&p| p >= oh_end).max();
    let up_min = edits.iter().map(|e| e.0).filter(|&p| p < s1).min();
    let max1 = (l1 - 4).min(MAX_ANNEAL);
    let max2 = (len - l1 - 4).min(MAX_ANNEAL);
    let mut a1 = choose_anneal_len(|l| primer_tm(&slice_circ(&doc.seq, s1 as isize + 4, l, true)), max1);
    let a1r = choose_anneal_len(|l| primer_tm(&sequtil::revcomp(&slice_circ(&doc.seq, s2 as isize - l as isize, l, true))), max1);
    let a2 = choose_anneal_len(|l| primer_tm(&slice_circ(&doc.seq, s2 as isize + 4, l, true)), max2);
    let mut a2r = choose_anneal_len(|l| primer_tm(&sequtil::revcomp(&slice_circ(&doc.seq, s1 as isize - l as isize, l, true))), max2);
    let too_far = || t("A merged change is too close to the 3' end of the Golden Gate primer — use the Gibson reaction for this set.").to_string();
    if let Some(last) = down_max {
        let need = last - oh_end + 1 + MIN_3P_EXACT;
        if need > max1 {
            res.messages.push(too_far());
            return res;
        }
        a1 = a1.max(need);
    }
    if let Some(first) = up_min {
        let need = (s1 - first) + MIN_3P_EXACT;
        if need > max2 {
            res.messages.push(too_far());
            return res;
        }
        a2r = a2r.max(need);
    }
    // F1 forward: site + mutated overhang at its 5' start + fragment A start (with any merged
    // change downstream of the overhang applied); F1's 3' end overhang is OH2.
    let a1_wt = slice_circ(&doc.seq, s1 as isize + 4, a1, true);
    let a1_mut = slice_circ(&mdoc.seq, s1 as isize + 4, a1, true);
    let mut f1_f = Vec::new();
    f1_f.extend_from_slice(&enz.site);
    f1_f.extend_from_slice(&spacer);
    f1_f.extend_from_slice(&oh1_mut);
    f1_f.extend_from_slice(&a1_mut);
    let mut f1_r = Vec::new();
    f1_r.extend_from_slice(&enz.site);
    f1_r.extend_from_slice(&spacer);
    f1_r.extend_from_slice(&sequtil::revcomp(&oh2));
    f1_r.extend_from_slice(&sequtil::revcomp(&slice_circ(&doc.seq, s2 as isize - a1r as isize, a1r, true)));
    // F2 forward: wild-type start at OH2; F2 reverse: its 3' end overhang is the mutant OH1, and
    // its annealing part carries any merged change upstream of the overhang.
    let a2r_wt = slice_circ(&doc.seq, s1 as isize - a2r as isize, a2r, true);
    let a2r_mut = slice_circ(&mdoc.seq, s1 as isize - a2r as isize, a2r, true);
    let mut f2_f = Vec::new();
    f2_f.extend_from_slice(&enz.site);
    f2_f.extend_from_slice(&spacer);
    f2_f.extend_from_slice(&oh2);
    f2_f.extend_from_slice(&slice_circ(&doc.seq, s2 as isize + 4, a2, true));
    let mut f2_r = Vec::new();
    f2_r.extend_from_slice(&enz.site);
    f2_r.extend_from_slice(&spacer);
    f2_r.extend_from_slice(&sequtil::revcomp(&oh1_mut));
    f2_r.extend_from_slice(&sequtil::revcomp(&a2r_mut));

    // mismatched bases: the mutation(s) in the two overhang tails (forward primer of fragment A
    // and reverse primer of fragment B) and, for merged changes, in their annealing parts
    let part_name = |part: &str| if set.merged() { format!("{}_{}", pstem, part) } else { format!("{}{}", pstem, part) };
    let mut p1f = mk_primer(&part_name("A_F"), f1_f, &doc.display_name(), a1, tf("{} site + overhang {} (carries {})", &[&enz.name, &oh1_s, &label]));
    let mut mm1f: Vec<usize> = (0..4).filter(|&k| oh1_mut[k] != oh1_wt[k]).map(|k| tail_off + k).collect();
    mm1f.extend((0..a1).filter(|&k| a1_mut[k].to_ascii_uppercase() != a1_wt[k].to_ascii_uppercase()).map(|k| tail_off + 4 + k));
    p1f.mismatches = mm1f;
    let p1r = mk_primer(&part_name("A_R"), f1_r, &doc.display_name(), a1r, tf("{} site + overhang {}", &[&enz.name, &oh2_s]));
    let p2f = mk_primer(&part_name("B_F"), f2_f, &doc.display_name(), a2, tf("{} site + overhang {}", &[&enz.name, &oh2_s]));
    let mut p2r = mk_primer(&part_name("B_R"), f2_r, &doc.display_name(), a2r, tf("{} site + overhang {} (carries {})", &[&enz.name, &oh1_s, &label]));
    let mut mm2r: Vec<usize> = (0..4).filter(|&k| oh1_mut[3 - k] != oh1_wt[3 - k]).map(|k| tail_off + k).collect();
    mm2r.extend((0..a2r).filter(|&k| a2r_mut[a2r - 1 - k].to_ascii_uppercase() != a2r_wt[a2r - 1 - k].to_ascii_uppercase()).map(|k| tail_off + 4 + k));
    mm2r.sort_unstable();
    p2r.mismatches = mm2r;
    for p in [&p1f, &p1r, &p2f, &p2r] {
        res.primers.push(p.clone());
    }

    // --- validate: in-silico PCR for both fragments, then Golden Gate on the amplicons ---
    let mut amplicons: Vec<DnaDoc> = Vec::new();
    let mut both_ok = true;
    let mut internal_site = false;
    let rc_site = sequtil::revcomp(&enz.site);
    let has_seq = |hay: &[u8], needle: &[u8]| hay.windows(needle.len()).any(|w| w.eq_ignore_ascii_case(needle));
    for (label_f, fp, rp, expected_len) in [(t("fragment A"), &p1f, &p1r, l1), (t("fragment B"), &p2f, &p2r, len - l1)] {
        let ev = cloning::evaluate_pcr(doc, &fp.sequence, &rp.sequence, None);
        let mut ok = ev.ok && ev.product.is_some();
        let mut detail = match &ev.product {
            Some(p) => tf("{} bp amplicon ({})", &[&p.seq.len().to_string(), &doc.display_name()]),
            None => ev.messages.join("; "),
        };
        if let Some(p) = &ev.product {
            let core_start = enz.site.len() + enz.spacer;
            let core_end = p.seq.len() - (enz.site.len() + enz.spacer + enz.oh_len);
            let body = &p.seq[core_start..core_end.max(core_start)];
            let f1_expected = slice_circ(&mdoc.seq, s1 as isize, l1, true);
            let f2_expected = slice_circ(&mdoc.seq, s2 as isize, len - l1, true);
            let want = if label_f == t("fragment A") { &f1_expected } else { &f2_expected };
            if has_seq(body, &enz.site) || has_seq(body, &rc_site) {
                internal_site = true;
            }
            if !body.eq_ignore_ascii_case(want) {
                ok = false;
                detail = t("the amplicon body does not match the designed fragment").to_string();
            } else if core_end - core_start != expected_len {
                ok = false;
                detail = tf("the amplicon body is {} bp, expected {} bp", &[&(core_end - core_start).to_string(), &expected_len.to_string()]);
            }
            let mut d = DnaDoc::new(0, &format!("{}.pcr", short_name(label_f)), p.seq.clone());
            d.topology = Topology::Linear;
            amplicons.push(d);
        }
        both_ok &= ok;
        res.validations.push(Validation { label: tf("In-silico PCR: {} ({} bp fragment)", &[label_f, &expected_len.to_string()]), ok, detail });
        let prog = PcrProgram::from_primer_tm(fp.tm, rp.tm, expected_len, 30, false);
        res.programs.push((format!("{} {}", doc.stem(), label_f), prog));
    }
    let mut asm_ok = false;
    let mut asm_detail = t("PCR failed").to_string();
    if both_ok && amplicons.len() == 2 {
        let refs: Vec<&DnaDoc> = amplicons.iter().collect();
        let check = cloning::evaluate_golden_gate(&refs, &enz.name);
        asm_ok = check.ok && check.product.as_ref().map(|p| cyclic_eq(&p.seq, &mdoc.seq)).unwrap_or(false);
        asm_detail = match &check.product {
            Some(p) if asm_ok => {
                if set.merged() {
                    tf("{} bp circular product identical to the mutant plasmid ({}: {})", &[&p.seq.len().to_string(), &label, &codon_s])
                } else {
                    let (o, n) = single_codons(set);
                    tf("{} bp circular product identical to the mutant plasmid ({}: {} → {})", &[&p.seq.len().to_string(), &label, &o, &n])
                }
            }
            Some(p) if internal_site => tf("assembled {} bp, which differs from the {} bp mutant plasmid", &[&p.seq.len().to_string(), &len.to_string()]),
            Some(p) => tf("assembled {} bp, which differs from the {} bp mutant plasmid", &[&p.seq.len().to_string(), &len.to_string()]),
            None if internal_site => tf("an amplicon contains an internal {} site — choose another Type IIS enzyme", &[&enz.name]),
            None => check.messages.join("; "),
        };
    }
    if !asm_ok && internal_site {
        res.messages.push(tf("An amplicon contains an internal {} site: choose another Type IIS enzyme (e.g. BsmBI or BbsI) for this plasmid.", &[&enz.name]));
    }
    res.validations.push(Validation { label: tf("Golden Gate ({}) assembly of the two amplicons", &[&enz.name]), ok: asm_ok, detail: asm_detail });
    res.ok = both_ok && asm_ok;
    res.title = if set.merged() {
        tf(
            "Golden Gate ({}) mutagenesis: {} {} ({}: {}; overhangs {} / {})",
            &[&enz.name, &feature.name, &label, &short_name(&doc.stem()), &codon_s, &oh1_s, &oh2_s],
        )
    } else {
        let (o, n) = single_codons(set);
        tf(
            "Golden Gate ({}) mutagenesis: {} {} ({}: {} → {}; overhangs {} / {})",
            &[&enz.name, &feature.name, &label, &short_name(&doc.stem()), &o, &n, &oh1_s, &oh2_s],
        )
    };
    let prog_a = res.programs[0].1.clone();
    let prog_b = res.programs[1].1.clone();
    let frag_a = t("fragment A").to_string();
    let frag_b = t("fragment B").to_string();
    let design = set.design_text();
    let step5 = if set.merged() {
        tf(
            "Golden Gate reaction — combine fragments A and B (30–50 fmol each) with {} and T4 DNA ligase: 30–50 cycles of 37 °C 2 min / 16 °C 2 min, then 60 °C 5 min and 80 °C 5 min; the overhang {} and the mismatched primer bases carry {}.",
            &[&enz.name, &oh1_s, &label],
        )
    } else {
        tf(
            "Golden Gate reaction — combine fragments A and B (30–50 fmol each) with {} and T4 DNA ligase: 30–50 cycles of 37 °C 2 min / 16 °C 2 min, then 60 °C 5 min and 80 °C 5 min; the overhang {} carries the mutation.",
            &[&enz.name, &oh1_s],
        )
    };
    res.steps = vec![
        format!("{}.", tf("Design: {}", &[&strip_marks(&design)])),
        tf("PCR — fragment A ({} bp) from {} with {} and {}: {}.", &[&l1.to_string(), &doc.display_name(), &p1f.name, &p1r.name, &prog_a.text()]),
        tf("PCR — fragment B ({} bp) from {} with {} and {}: {}.", &[&(len - l1).to_string(), &doc.display_name(), &p2f.name, &p2r.name, &prog_b.text()]),
        t("Optional: digest both PCR mixes with DpnI (37 °C, 30 min) to remove the template plasmid, then purify the amplicons.").to_string(),
        step5,
        t("Transform 2–5 µL into chemically competent E. coli, recover and plate on the selection antibiotic.").to_string(),
        tf(
            "Verify clones by sequencing {} ({} bp); the product carries {} and is otherwise identical to {}.",
            &[&feature.name, &len.to_string(), &label, &doc.display_name()],
        ),
    ];
    res.design = Some(design);
    let extra = 2 * (enz.site.len() + enz.spacer);
    res.process = Some(CloningProcess {
        kind: ProcessKind::GoldenGateMutagenesis,
        enzyme: enz.name.clone(),
        fragments: vec![
            ProcessFragment {
                label: frag_a,
                template: doc.display_name(),
                template_circular: doc.is_circular(),
                length: l1,
                amplicon_len: l1 + extra,
                forward: p1f.name.clone(),
                reverse: p1r.name.clone(),
                start_overlap: oh1_s.clone(),
                end_overlap: oh2_s.clone(),
                mutation: Some((label.clone(), codon_s.clone())),
            },
            ProcessFragment {
                label: frag_b,
                template: doc.display_name(),
                template_circular: doc.is_circular(),
                length: len - l1,
                amplicon_len: len - l1 + extra,
                forward: p2f.name.clone(),
                reverse: p2r.name.clone(),
                start_overlap: oh2_s.clone(),
                end_overlap: oh1_s.clone(),
                mutation: None,
            },
        ],
        product_name: tf("{} ({})", &[&doc.display_name(), &label]),
        product_len: len,
        circular: true,
    });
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
    design_mutagenesis_set(doc, feature, &MutSet::single(plan))
}

/// One reaction of a planned mutagenesis batch (see [`design_mutagenesis_batch`]): the protein
/// changes made together and their designs, or why a change could not be designed.
#[derive(Clone, Debug)]
pub struct MutReaction {
    /// Label of the reaction: the change label(s) made in it, e.g. `K56F` or `L45F + Q48W`.
    pub label: String,
    /// The protein changes made in this reaction: one, or several proximal changes merged.
    pub changes: Vec<ProteinMutation>,
    /// The designs of the reaction (Gibson whole-plasmid, then Golden Gate), or the reason the
    /// change could not be planned.
    pub outcome: Result<Vec<DesignResult>, String>,
}

impl MutReaction {
    /// True when several proximal changes were merged into this one reaction.
    pub fn merged(&self) -> bool {
        self.changes.len() > 1
    }
}

/// The mutagenesis designer: turns the user's input (`L45F, Q48W, K120R`) into the fewest
/// reactions. Proximal changes — codons within [`MERGE_WINDOW_BP`] bases on the template that
/// one primer pair can carry ([`MAX_MUT_PRIMER`] bases at most) — are merged into one reaction:
/// one Gibson primer pair or one Golden Gate pot installs them together. Every reaction is
/// designed for both strategies and validated in silico. Returns an error when the input text is
/// not a list of protein changes; a single change that cannot be planned (for example a wrong
/// reference residue) is reported in its own reaction entry.
pub fn design_mutagenesis_batch(doc: &DnaDoc, feature: &Feature, input: &str, opts: MutagenesisOptions) -> Result<Vec<MutReaction>, String> {
    let changes = parse_mutation_list(input)?;
    Ok(plan_mutagenesis(doc, feature, &changes, opts))
}

/// Like [`design_mutagenesis_batch`] for already parsed protein changes: plan every change,
/// merge proximal changes into the fewest reactions, and design each reaction.
pub fn plan_mutagenesis(doc: &DnaDoc, feature: &Feature, changes: &[ProteinMutation], opts: MutagenesisOptions) -> Vec<MutReaction> {
    let mut errors: Vec<MutReaction> = Vec::new();
    let mut plans: Vec<MutPlan> = Vec::new();
    for pm in changes {
        match plan_mutation_opts(doc, feature, pm, opts) {
            Ok(p) => {
                if let Some(q) = plans.iter().find(|q| q.mutation.pos == p.mutation.pos) {
                    // two different changes at one residue cannot be made together; the same
                    // change listed twice (after the Ignore WT check) is simply skipped
                    if q.mutation.to != p.mutation.to {
                        errors.push(MutReaction {
                            label: p.mutation.label(),
                            changes: vec![p.mutation.clone()],
                            outcome: Err(tf(
                                "Residue {} is already changed by {} — give one change per residue.",
                                &[&p.mutation.pos.to_string(), &q.mutation.label()],
                            )),
                        });
                    }
                    continue;
                }
                plans.push(p);
            }
            Err(e) => errors.push(MutReaction { label: pm.label(), changes: vec![pm.clone()], outcome: Err(e) }),
        }
    }
    // template order, then the fewest reactions: greedy left-to-right clustering that adds each
    // change to the open reaction while the merged design stays valid (a span constraint like
    // this is monotone, so greedy gives the minimum number of reactions)
    plans.sort_by_key(|p| p.codon_doc_pos.iter().copied().min().unwrap_or(0));
    let mut clusters: Vec<MutSet> = Vec::new();
    for plan in plans {
        if let Some(cur) = clusters.last_mut() {
            let mut cand = cur.clone();
            cand.plans.push(plan.clone());
            if can_merge(doc, feature, &cand) {
                *cur = cand;
                continue;
            }
        }
        clusters.push(MutSet::single(plan));
    }
    // listed in protein order (a reverse-strand gene reads against the template order)
    clusters.sort_by_key(|s| s.plans.iter().map(|p| p.mutation.pos).min().unwrap_or(0));
    let mut out: Vec<MutReaction> = clusters
        .into_iter()
        .map(|mut set| {
            // changes of one reaction are listed in protein order (5' -> 3' of the coding gene)
            set.plans.sort_by_key(|p| p.mutation.pos);
            let outcome = design_mutagenesis_set(doc, feature, &set);
            MutReaction { changes: set.plans.iter().map(|p| p.mutation.clone()).collect(), label: set.label(), outcome }
        })
        .collect();
    out.extend(errors);
    out
}

/// True when the changes of `set` can be made in one reaction: their codons stay within the
/// merge window and the merged whole-plasmid Gibson design validates with primers no longer
/// than [`MAX_MUT_PRIMER`] bases.
fn can_merge(doc: &DnaDoc, feature: &Feature, set: &MutSet) -> bool {
    let (lo, hi) = set.span();
    if hi < lo || hi - lo + 1 > MERGE_WINDOW_BP {
        return false;
    }
    let g = design_mutagenesis_gibson(doc, feature, set);
    g.ok && g.primers.first().map(|p| p.len() <= MAX_MUT_PRIMER).unwrap_or(false)
}

/// The two strategy designs of one reaction: Gibson whole-plasmid inverse PCR, and Golden Gate
/// with the first 4-nt-overhang Type IIS enzyme whose design validates.
fn design_mutagenesis_set(doc: &DnaDoc, feature: &Feature, set: &MutSet) -> Result<Vec<DesignResult>, String> {
    let gibson = design_mutagenesis_gibson(doc, feature, set);
    // Golden Gate: BsaI first; when it cannot be used (for example an internal BsaI site in the
    // plasmid, a palindromic overhang or too small a plasmid) try the other 4-nt-overhang Type IIS
    // enzymes and keep the first validated design.
    let mut gg_ok: Option<DesignResult> = None;
    let mut gg_first_fail: Option<DesignResult> = None;
    for enzyme in ["BsaI", "BsmBI", "BbsI", "PaqCI", "BtgZI"] {
        if !type_iis(enzyme).map(|t| t.oh_len == 4).unwrap_or(false) {
            continue;
        }
        let r = design_mutagenesis_gg(doc, feature, set, enzyme);
        if r.ok {
            gg_ok = Some(r);
            break;
        }
        if gg_first_fail.is_none() {
            gg_first_fail = Some(r);
        }
    }
    let gg = gg_ok.or(gg_first_fail).unwrap_or_else(|| design_mutagenesis_gg(doc, feature, set, "BsaI"));
    Ok(vec![gibson, gg])
}

/// Parse a batch of protein changes: `L72M`, `L72M, E45K`, `L72M; R100*` or several per line.
/// Returns the changes in input order without duplicates.
pub fn parse_mutation_list(input: &str) -> Result<Vec<ProteinMutation>, String> {
    let mut out: Vec<ProteinMutation> = Vec::new();
    for tok in input.split(|c: char| c.is_whitespace() || matches!(c, ',' | ';' | '，' | '；' | '/')).filter(|t| !t.is_empty()) {
        let pm = parse_protein_mutation(tok).map_err(|e| tf("{} — in \"{}\"", &[&e, tok]))?;
        if !out.iter().any(|x| x.pos == pm.pos && x.from == pm.from && x.to == pm.to) {
            out.push(pm);
        }
    }
    if out.is_empty() {
        return Err(t("Enter at least one protein change such as L72M.").to_string());
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Feature, Topology};

    /// A circular 3.9 kb plasmid whose first CDS is the reverse-strand pBAD30 araC gene.
    fn gfp() -> DnaDoc {
        crate::test_fixtures::mutagenesis_plasmid()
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
    fn plan_mutation_for_arac_and_reverse_strand_support() {
        let d = gfp();
        let f = d.features.iter().find(|f| f.is_cds()).expect("araC CDS");
        let prot = crate::mutations::translate_feature(f, &crate::mutations::feature_dna(f, &d.seq, d.len()));
        assert!(prot.starts_with("MAEAQNDPLL"), "araC starts M A E A Q N D P L L…");
        let lpos = prot.chars().position(|c| c == 'L').expect("araC has Leu residues") + 1;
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
    fn reverse_strand_cds_mutagenesis_validates_on_the_arac_gene() {
        // araC is on the bottom strand of the plasmid: the codon sits on the top strand as
        // CAG (rc of CTG) and becomes CAT; both designs must validate in silico.
        let d = gfp();
        let f = d.features.iter().find(|f| f.is_cds() && f.name == "araC").expect("araC CDS").clone();
        assert_eq!(f.directionality, 2, "araC is on the reverse strand");
        let coding = crate::mutations::feature_dna(&f, &d.seq, d.len());
        let prot = crate::mutations::translate_feature(&f, &coding);
        let pos = (0..prot.chars().count())
            .find(|&i| prot.chars().nth(i) == Some('L') && &coding[i * 3..i * 3 + 3] == b"CTG")
            .expect("a Leu encoded by CTG");
        let input = format!("L{}M", pos + 1);
        let res = design_mutagenesis(&d, &f, &input).unwrap();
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

    #[test]
    fn mutagenesis_primers_mark_their_mismatched_bases() {
        let (d, f) = plasmid_doc();
        let results = design_mutagenesis(&d, &f, "A3V").unwrap();
        // Gibson: only the forward primer carries the mutation (GCT → GTT: one base)
        let g = &results[0];
        let gf = &g.primers[0];
        let gr = &g.primers[1];
        assert_eq!(gf.mismatches.len(), 1, "{:?}", gf.mismatches);
        assert!(gr.mismatches.is_empty());
        let i = gf.mismatches[0];
        assert_eq!(gf.sequence.as_bytes()[i], b'T');
        assert!(i >= GIBSON_OVERLAP && i < GIBSON_OVERLAP + MUT_FLANK_5 + 3, "inside the mutated codon after the overlap tail: {}", i);
        assert!(gf.marked_sequence().contains("{{T}}"), "{}", gf.marked_sequence());
        assert!(!gf.marked_sequence().contains("{{C}}"));
        assert_eq!(strip_marks(&gf.marked_sequence()), gf.sequence);
        // Golden Gate: the mutated overhang sits in the forward primer of fragment A and in the
        // reverse primer of fragment B (both strands)
        let gg = &results[1];
        let with_mm: Vec<_> = gg.primers.iter().filter(|p| !p.mismatches.is_empty()).collect();
        assert_eq!(with_mm.len(), 2, "forward of fragment A and reverse of fragment B");
        assert!(with_mm[0].name.ends_with("_MutA_F") && with_mm[1].name.ends_with("_MutB_R"));
        assert_eq!(with_mm[0].sequence.as_bytes()[with_mm[0].mismatches[0]], b'T');
        assert_eq!(with_mm[1].sequence.as_bytes()[with_mm[1].mismatches[0]], b'A', "the other strand reads A");
        for p in &with_mm {
            assert_eq!(p.mismatches.len(), 1, "{}: {:?}", p.name, p.mismatches);
            let idx = p.mismatches[0];
            assert!(idx >= 7 && idx < 11, "inside site + spacer + overhang: {}", idx);
        }
        // the design description marks the key values (mutation label, codon change, DNA change)
        let design = g.design.as_ref().expect("design text");
        assert!(design.contains("[[A3V]]") && design.contains("[[GTT]]") && design.contains("[[8C>T]]"), "{}", design);
        assert!(g.steps[0].starts_with("Design: codon 3 (GCT) → V (GTT) = A3V; DNA change 8C>T."), "{}", g.steps[0]);
    }

    #[test]
    fn designs_carry_the_cloning_process_for_the_diagram_and_report() {
        let (d, f) = plasmid_doc();
        let res = design_mutagenesis(&d, &f, "A3V").unwrap();
        let g = res[0].process.as_ref().expect("gibson process");
        assert_eq!(g.kind, ProcessKind::GibsonMutagenesis);
        assert_eq!(g.fragments.len(), 1);
        assert_eq!(g.product_len, d.len());
        assert!(g.circular);
        assert_eq!(g.fragments[0].mutation.as_ref().unwrap().0, "A3V");
        assert_eq!(g.fragments[0].mutation.as_ref().unwrap().1, "GCT → GTT");
        assert_eq!(g.fragments[0].amplicon_len, d.len() + GIBSON_OVERLAP.min(d.len() / 6));
        assert_eq!(g.fragments[0].forward, res[0].primers[0].name);
        assert_eq!(g.fragments[0].reverse, res[0].primers[1].name);
        assert_eq!(g.fragments[0].start_overlap, g.fragments[0].end_overlap);
        assert_eq!(g.fragments[0].start_overlap.len(), GIBSON_OVERLAP.min(d.len() / 6));
        let gg = res[1].process.as_ref().expect("gg process");
        assert_eq!(gg.kind, ProcessKind::GoldenGateMutagenesis);
        assert_eq!(gg.enzyme, "BsaI");
        assert_eq!(gg.fragments.len(), 2);
        assert_eq!(gg.fragments[0].start_overlap, gg.fragments[1].end_overlap);
        assert_eq!(gg.fragments[0].end_overlap, gg.fragments[1].start_overlap);
        assert!(gg.fragments[0].mutation.is_some() && gg.fragments[1].mutation.is_none());
        assert_eq!(gg.fragments[0].length + gg.fragments[1].length, d.len());
        assert_eq!(gg.fragments[0].forward, res[1].primers[0].name);
        assert_eq!(gg.fragments[0].reverse, res[1].primers[1].name);
        assert_eq!(gg.fragments[1].forward, res[1].primers[2].name);
        assert_eq!(gg.fragments[1].reverse, res[1].primers[3].name);
    }

    #[test]
    fn key_parameters_mark_only_the_key_values() {
        let (d, f) = plasmid_doc();
        let res = &design_mutagenesis(&d, &f, "A3V").unwrap()[0];
        let lines = res.key_parameter_lines();
        let plain = res.key_parameters();
        assert_eq!(lines.len(), plain.len());
        for ((k, runs), (pk, pv)) in lines.iter().zip(plain.iter()) {
            assert_eq!(k, pk);
            assert_eq!(&runs.iter().map(|r| r.text.as_str()).collect::<String>(), pv);
        }
        // product size: only the value is marked
        let (_, size_runs) = &lines[0];
        assert_eq!(size_runs.iter().filter(|r| r.mark == Mark::Key).map(|r| r.text.as_str()).collect::<Vec<_>>().join(""), format!("{} bp", d.len()));
        // primer line: annealing length and Tm are marked, the name and sequence are not
        let (pk, pruns) = &lines[2];
        assert!(pk.starts_with("Primer "), "{}", pk);
        let marked: Vec<&str> = pruns.iter().filter(|r| r.mark == Mark::Key).map(|r| r.text.as_str()).collect();
        assert!(marked.iter().any(|m| m.starts_with("annealing ")) && marked.iter().any(|m| m.starts_with("Tm ")), "{:?}", marked);
        assert!(marked.iter().all(|m| m.chars().count() <= 22), "not the whole line: {:?}", marked);
        assert!(!marked.join("").contains(res.primers[0].sequence.as_str()), "the sequence is never part of the highlight");
        // PCR programme: annealing, extension and cycles are marked
        let (_, pr) = lines.iter().find(|(k, _)| k.starts_with("PCR")).unwrap();
        let mk: Vec<&str> = pr.iter().filter(|r| r.mark == Mark::Key).map(|r| r.text.as_str()).collect();
        assert!(mk.iter().any(|m| m.contains("annealing")) && mk.iter().any(|m| m.contains("extension")) && mk.iter().any(|m| m.contains("cycles")), "{:?}", mk);
        // plain text output has no markup
        let txt = res.protocol_text();
        assert!(!txt.contains("[[") && !txt.contains("{{"));
    }

    #[test]
    fn design_output_is_translated_in_japanese_and_chinese() {
        let (d, f) = plasmid_doc();
        let en = design_mutagenesis(&d, &f, "A3V").unwrap();
        crate::i18n::with_lang(crate::i18n::Lang::Ja, || {
            let ja = design_mutagenesis(&d, &f, "A3V").unwrap();
            assert!(ja[0].title.starts_with("Gibson 変異導入"), "{}", ja[0].title);
            assert!(ja[0].steps.iter().any(|s| s.starts_with("設計: コドン")), "{:?}", ja[0].steps[0]);
            assert!(ja[0].validations.iter().any(|v| v.label.contains("インシリコ PCR")), "{:?}", ja[0].validations.iter().map(|v| &v.label).collect::<Vec<_>>());
            for (a, b) in ja[0].primers.iter().zip(en[0].primers.iter()) {
                assert_eq!(a.name, b.name);
                assert_eq!(a.sequence, b.sequence);
                assert_eq!(a.mismatches, b.mismatches);
            }
            assert_eq!(ja[0].key_parameter_lines()[0].0, "産物サイズ");
            assert!(ja[0].protocol_text().contains("主要パラメーター:"), "{}", ja[0].protocol_text());
            // markup survives translation: the key values are still marked
            let design = ja[0].key_parameter_lines().into_iter().find(|(k, _)| k == "設計").expect("設計 line");
            assert!(design.1.iter().any(|r| r.mark == Mark::Key && r.text == "A3V"), "{:?}", design.1);
            let (_, pr) = ja[0].key_parameter_lines().into_iter().find(|(k, _)| k.starts_with("PCR")).unwrap();
            assert!(pr.iter().filter(|r| r.mark == Mark::Key).count() >= 3, "{:?}", pr);
            assert!(ja[0].process.is_some() && ja[1].process.is_some());
            let err = parse_protein_mutation("nonsense").unwrap_err();
            assert!(err.contains("タンパク質変異ではありません"), "{}", err);
            // a merged reaction is translated too
            let merged = design_mutagenesis_batch(&d, &f, "A2V, E4K", MutagenesisOptions::default()).unwrap();
            let md = merged[0].outcome.as_ref().unwrap();
            let des = md[0].design.as_ref().unwrap();
            assert!(des.contains("コドン 2（GCT）→ V（[[GTT]]）= [[A2V]]; コドン 4（GAA）→ K（[[AAA]]）= [[E4K]]; DNA 変化 [[5C>T 10G>A]]"), "{}", des);
            assert!(md[0].title.starts_with("Gibson 変異導入") && md[0].title.contains("A2V + E4K"), "{}", md[0].title);
        });
        crate::i18n::with_lang(crate::i18n::Lang::Zh, || {
            let zh = design_mutagenesis(&d, &f, "A3V").unwrap();
            assert!(zh[0].title.starts_with("Gibson 诱变"), "{}", zh[0].title);
            assert!(zh[1].title.starts_with("Golden Gate (BsaI) 诱变"), "{}", zh[1].title);
            assert!(zh[0].steps.iter().any(|s| s.contains("全质粒反向 PCR")), "{:?}", zh[0].steps);
            assert_eq!(zh[0].key_parameter_lines()[0].0, "产物大小");
            let merged = design_mutagenesis_batch(&d, &f, "A2V, E4K", MutagenesisOptions::default()).unwrap();
            let md = merged[0].outcome.as_ref().unwrap();
            let des = md[0].design.as_ref().unwrap();
            assert!(des.contains("密码子 2（GCT）→ V（[[GTT]]）= [[A2V]]; 密码子 4（GAA）→ K（[[AAA]]）= [[E4K]]; DNA 改变 [[5C>T 10G>A]]"), "{}", des);
            assert!(md[0].title.starts_with("Gibson 诱变") && md[0].title.contains("A2V + E4K"), "{}", md[0].title);
            assert!(md[1].title.starts_with("Golden Gate (BsaI) 诱变"), "{}", md[1].title);
        });
        // English is the default and unchanged
        assert!(en[0].title.starts_with("Gibson mutagenesis"));
        assert!(en[0].protocol_text().contains("Key parameters:"));
    }


    #[test]
    fn dna_change_text_uses_each_changed_base_own_position() {
        // A2W: GCT → TGG changes all three codon bases; each base is reported at its own position
        // (the printed protocol used to repeat the first position three times: 4G>T 4C>G 4T>G)
        let (d, f) = plasmid_doc();
        let res = design_mutagenesis(&d, &f, "A2W").unwrap();
        let design = res[0].design.as_ref().expect("design text");
        assert!(design.contains("DNA change [[4G>T 5C>G 6T>G]]"), "{}", design);
        assert!(res[0].steps[0].contains("DNA change 4G>T 5C>G 6T>G."), "{}", res[0].steps[0]);
        assert!(res[1].steps[0].contains("DNA change 4G>T 5C>G 6T>G."), "{}", res[1].steps[0]);
        assert!(res[0].validations[0].detail.contains("c.4G>T 5C>G 6T>G"), "{}", res[0].validations[0].detail);
        // every changed base sits at its own primer position and is marked
        let fp = &res[0].primers[0];
        assert_eq!(fp.mismatches.len(), 3, "{:?}", fp.mismatches);
        assert!(res[0].protocol_text().contains("4G>T 5C>G 6T>G"));
    }

    #[test]
    fn proximal_changes_merge_into_one_reaction_with_one_primer_pair() {
        let (d, f) = plasmid_doc();
        // A2V (codon 2, positions 3..6) and E4K (codon 4, positions 9..12) are two codons apart
        let rs = design_mutagenesis_batch(&d, &f, "A2V, E4K", MutagenesisOptions::default()).unwrap();
        assert_eq!(rs.len(), 1, "one reaction for two proximal changes: {:?}", rs.iter().map(|r| &r.label).collect::<Vec<_>>());
        let r = &rs[0];
        assert!(r.merged(), "the reaction merges two changes");
        assert_eq!(r.label, "A2V + E4K");
        assert_eq!(r.changes.iter().map(|c| c.label()).collect::<Vec<_>>(), vec!["A2V", "E4K"]);
        let designs = r.outcome.as_ref().expect("designs");
        assert_eq!(designs.len(), 2, "Gibson and Golden Gate designs for the one reaction");
        let g = &designs[0];
        assert!(g.ok, "merged Gibson design must validate: {:#?}", g.validations);
        assert_eq!(g.primers.len(), 2, "one primer pair carries both changes");
        assert!(g.primers[0].name.ends_with("_Mut_A2V_E4K_F") && g.primers[1].name.ends_with("_Mut_A2V_E4K_R"), "{} / {}", g.primers[0].name, g.primers[1].name);
        assert_eq!(g.primers[0].mismatches.len(), 2, "both changed bases are marked in the forward primer: {:?}", g.primers[0].mismatches);
        assert!(g.primers[1].mismatches.is_empty());
        assert!(g.title.contains("A2V + E4K") && g.title.contains("GCT → GTT, GAA → AAA"), "{}", g.title);
        assert!(g.primers[0].note.contains("A2V + E4K") && g.primers[0].note.contains("GCT → GTT, GAA → AAA"), "{}", g.primers[0].note);
        let design = g.design.as_ref().expect("design text");
        assert!(design.contains("codon 2 (GCT) → V ([[GTT]]) = [[A2V]]; codon 4 (GAA) → K ([[AAA]]) = [[E4K]]; DNA change [[5C>T 10G>A]]"), "{}", design);
        assert!(g.steps[0].starts_with("Design: codon 2 (GCT) → V (GTT) = A2V; codon 4 (GAA) → K (AAA) = E4K; DNA change 5C>T 10G>A."), "{}", g.steps[0]);
        let proc = g.process.as_ref().expect("process");
        assert_eq!(proc.fragments[0].mutation, Some(("A2V + E4K".to_string(), "GCT → GTT, GAA → AAA".to_string())));
        assert!(proc.product_name.contains("(A2V + E4K)"), "{}", proc.product_name);
        // Golden Gate: the overhang sits on A2V and E4K travels in the 3' annealing part of fragment A's forward primer
        let gg = &designs[1];
        assert!(gg.ok, "merged Golden Gate design must validate: {:#?} messages {:?}", gg.validations, gg.messages);
        assert_eq!(gg.primers.len(), 4);
        assert!(gg.primers[0].name.ends_with("_Mut_A2V_E4K_A_F"), "{}", gg.primers[0].name);
        assert_eq!(gg.primers[0].mismatches.len(), 2, "{:?}", gg.primers[0].mismatches);
        assert_eq!(gg.primers[3].mismatches.len(), 1, "fragment B's reverse primer carries only the overhang change: {:?}", gg.primers[3].mismatches);
        assert!(gg.title.contains("A2V + E4K") && gg.title.contains("GCT → GTT, GAA → AAA"), "{}", gg.title);
        // the merged product is exactly the doubly mutated plasmid
        let pms = parse_mutation_list("A2V, E4K").unwrap();
        let set = MutSet { plans: pms.iter().map(|pm| plan_mutation(&d, &f, pm).unwrap()).collect() };
        let mdoc = set.mutated_doc(&d);
        let prot = crate::mutations::translate_feature(&f, &crate::mutations::feature_dna(&f, &mdoc.seq, mdoc.len()));
        assert!(prot.starts_with("MVAK"), "{}", prot);
    }

    #[test]
    fn mutagenesis_designer_minimises_the_reactions_of_a_batch() {
        let (d, f) = plasmid_doc();
        // A2V, E4K, F5L span 12 bp and go into one reaction; K8R is 21 bp from A2V and gets its own
        let rs = design_mutagenesis_batch(&d, &f, "A2V, E4K, F5L, K8R", MutagenesisOptions::default()).unwrap();
        assert_eq!(rs.len(), 2, "two reactions for four changes: {:?}", rs.iter().map(|r| (&r.label, r.merged())).collect::<Vec<_>>());
        assert_eq!(rs[0].label, "A2V + E4K + F5L");
        assert_eq!(rs[0].changes.len(), 3);
        assert_eq!(rs[1].label, "K8R");
        assert!(!rs[1].merged());
        for r in &rs {
            let ds = r.outcome.as_ref().expect("designs");
            assert_eq!(ds.len(), 2);
            for x in ds {
                assert!(x.ok, "{} failed: {:?} {:#?}", x.title, x.messages, x.validations);
            }
        }
        // distant changes stay separate reactions
        let rs = design_mutagenesis_batch(&d, &f, "A2V, K8R", MutagenesisOptions::default()).unwrap();
        assert_eq!(rs.len(), 2);
        assert!(rs.iter().all(|r| !r.merged()));
        // the input order does not matter: the designer works in template order
        let rs2 = design_mutagenesis_batch(&d, &f, "K8R, E4K, A2V", MutagenesisOptions::default()).unwrap();
        assert_eq!(rs2.iter().map(|r| r.label.clone()).collect::<Vec<_>>(), vec!["A2V + E4K".to_string(), "K8R".to_string()]);
        // a single change is one reaction, with the same designs as before
        let one = design_mutagenesis_batch(&d, &f, "A3V", MutagenesisOptions::default()).unwrap();
        assert_eq!(one.len(), 1);
        assert!(!one[0].merged() && one[0].label == "A3V");
        let plain = design_mutagenesis(&d, &f, "A3V").unwrap();
        let via_batch = one[0].outcome.as_ref().unwrap();
        for (a, b) in plain.iter().zip(via_batch.iter()) {
            assert_eq!(a.primers.iter().map(|p| &p.name).collect::<Vec<_>>(), b.primers.iter().map(|p| &p.name).collect::<Vec<_>>());
            assert_eq!(a.title, b.title);
        }
    }

    #[test]
    fn proximal_changes_merge_on_a_reverse_strand_cds() {
        let d = gfp();
        let f = d.features.iter().find(|f| f.is_cds() && f.name == "araC").expect("araC CDS").clone();
        assert_eq!(f.directionality, 2);
        // araC: M A E A Q N D P L L P G … — L9M and P11A are one codon apart; E27K is far away
        let rs = design_mutagenesis_batch(&d, &f, "L9M, P11A, E27K", MutagenesisOptions::default()).unwrap();
        assert_eq!(rs.len(), 2, "{:?}", rs.iter().map(|r| &r.label).collect::<Vec<_>>());
        assert_eq!(rs[0].label, "L9M + P11A", "{:?}", rs[0].changes);
        assert!(rs[0].merged());
        let ds = rs[0].outcome.as_ref().unwrap();
        for x in ds {
            assert!(x.ok, "{} failed: {:?} {:#?}", x.title, x.messages, x.validations);
        }
        let pms = parse_mutation_list("L9M, P11A").unwrap();
        let set = MutSet { plans: pms.iter().map(|pm| plan_mutation(&d, &f, pm).unwrap()).collect() };
        let mdoc = set.mutated_doc(&d);
        let prot = crate::mutations::translate_feature(&f, &crate::mutations::feature_dna(&f, &mdoc.seq, mdoc.len()));
        assert!(prot.starts_with("MAEAQNDPMLAG"), "{}", &prot[..12]);
        let separate = rs[1].outcome.as_ref().unwrap();
        for x in separate {
            assert!(x.ok, "{} failed: {:?} {:#?}", x.title, x.messages, x.validations);
        }
    }

    #[test]
    fn mutagenesis_designer_reports_bad_changes_per_entry() {
        let (d, f) = plasmid_doc();
        let rs = design_mutagenesis_batch(&d, &f, "A2V, G2V, A2D, E4K", MutagenesisOptions::default()).unwrap();
        // G2V (residue 2 is A) is an error entry; A2D conflicts with A2V; E4K merges with A2V
        assert_eq!(rs.len(), 3, "{:?}", rs.iter().map(|r| (&r.label, r.outcome.is_ok())).collect::<Vec<_>>());
        assert_eq!(rs[0].label, "A2V + E4K");
        assert!(rs[0].outcome.is_ok());
        let e1 = rs[1].outcome.as_ref().unwrap_err();
        assert!(e1.contains("Ignore WT") && e1.contains("not G"), "{}", e1);
        let e2 = rs[2].outcome.as_ref().unwrap_err();
        assert!(e2.contains("one change per residue") && e2.contains("A2V"), "{}", e2);
        // an unparsable list is a list error
        assert!(design_mutagenesis_batch(&d, &f, "A2V, nonsense", MutagenesisOptions::default()).is_err());
    }

}
