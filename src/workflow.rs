//! Typed local workflow operations: one execution path for interactive runs, reruns, presets and
//! batch runs. An operation is described by its id, version, typed parameters and inputs; the
//! resolved parameters and the rendered text output are what a project stores as a result.

use crate::align::{self, AlignMode, AlignParams, Matrix};
use crate::orf::{self, OrfOptions};
use crate::sequtil;

pub const ALIGN_PAIR: &str = "align-pair";
pub const DOCUMENT_REPORT: &str = "document-report";
/// Version of the operation set; stored with every result so old results stay interpretable.
pub const OP_VERSION: u32 = 1;

/// One input document, read once before the operation runs (the work itself touches no files).
#[derive(Clone, Debug, PartialEq)]
pub struct RunInput {
    pub id: String,
    pub label: String,
    pub revision: u32,
    /// Content key the document had when it was read (used to detect late results).
    pub content_key: String,
    pub seq: Vec<u8>,
    pub protein: bool,
}

/// What an operation produced.
#[derive(Clone, Debug, PartialEq)]
pub struct OpOutput {
    /// Complete text output (stored with the result and shown when it is reopened).
    pub output: String,
    /// One-line summary for tables and comparisons.
    pub summary: String,
}

/// One exposed parameter of an operation.
pub struct ParamSpec {
    pub key: &'static str,
    pub label: &'static str,
    pub default: &'static str,
    /// Allowed values; empty means a free value validated by kind (see [`validate_params`]).
    pub choices: &'static [&'static str],
}

/// Description of an operation.
pub struct OpSpec {
    pub id: &'static str,
    pub name: &'static str,
    pub version: u32,
    /// Number of input documents.
    pub inputs: usize,
    pub input_hint: &'static str,
    pub params: &'static [ParamSpec],
}

const ALIGN_PARAMS: &[ParamSpec] = &[
    ParamSpec { key: "matrix", label: "Matrix", default: "NUC44", choices: &["NUC44", "BLOSUM62"] },
    ParamSpec { key: "mode", label: "Mode", default: "global", choices: &["global", "local"] },
    ParamSpec { key: "gap_open", label: "Gap open", default: "10", choices: &[] },
    ParamSpec { key: "gap_extend", label: "Gap extend", default: "1", choices: &[] },
];
const REPORT_PARAMS: &[ParamSpec] = &[
    ParamSpec { key: "min_orf_aa", label: "Minimum ORF length (aa)", default: "50", choices: &[] },
    ParamSpec { key: "include_reverse", label: "Scan reverse strand", default: "true", choices: &["true", "false"] },
];

pub static OPS: &[OpSpec] = &[
    OpSpec { id: ALIGN_PAIR, name: "Pairwise alignment", version: OP_VERSION, inputs: 2, input_hint: "Two sequence documents", params: ALIGN_PARAMS },
    OpSpec { id: DOCUMENT_REPORT, name: "Document report", version: OP_VERSION, inputs: 1, input_hint: "One sequence document", params: REPORT_PARAMS },
];

pub fn op_spec(op: &str) -> Option<&'static OpSpec> {
    OPS.iter().find(|o| o.id == op)
}
pub fn op_name(op: &str) -> Option<&'static str> {
    op_spec(op).map(|o| o.name)
}
pub fn op_version(op: &str) -> Option<u32> {
    op_spec(op).map(|o| o.version)
}
pub fn input_count(op: &str) -> Option<usize> {
    op_spec(op).map(|o| o.inputs)
}

/// Fill defaults, check every parameter against its spec and return the resolved parameters in
/// spec order. Unknown parameter names are an error, so a typo is never silently ignored.
pub fn validate_params(op: &str, params: &[(String, String)]) -> Result<Vec<(String, String)>, String> {
    let spec = op_spec(op).ok_or_else(|| format!("unknown operation {:?}", op))?;
    for (k, _) in params {
        if !spec.params.iter().any(|p| p.key == k) {
            return Err(format!("unknown parameter {:?} for {}", k, spec.name));
        }
    }
    let mut out = Vec::new();
    for p in spec.params {
        let v = params
            .iter()
            .find(|(k, _)| k == p.key)
            .map(|(_, v)| v.trim().to_string())
            .filter(|v| !v.is_empty())
            .unwrap_or_else(|| p.default.to_string());
        if !p.choices.is_empty() && !p.choices.contains(&v.as_str()) {
            return Err(format!("{} must be one of {}", p.label, p.choices.join(", ")));
        }
        match p.key {
            "gap_open" | "gap_extend" => {
                let n: i32 = v.parse().map_err(|_| format!("{} must be a whole number", p.label))?;
                if !(0..=1000).contains(&n) {
                    return Err(format!("{} must be between 0 and 1000", p.label));
                }
            }
            "min_orf_aa" => {
                let n: usize = v.parse().map_err(|_| format!("{} must be a whole number", p.label))?;
                if n == 0 || n > 100_000 {
                    return Err(format!("{} must be between 1 and 100000", p.label));
                }
            }
            _ => {}
        }
        out.push((p.key.to_string(), v));
    }
    Ok(out)
}

fn param<'a>(params: &'a [(String, String)], key: &str) -> &'a str {
    params.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str()).unwrap_or("")
}

/// Execute an operation on prepared inputs. Pure: no file access and no UI state, so interactive
/// runs, reruns and background batch items all execute exactly the same code.
pub fn run_op(op: &str, params: &[(String, String)], inputs: &[RunInput]) -> Result<OpOutput, String> {
    let resolved = validate_params(op, params)?;
    let spec = op_spec(op).ok_or_else(|| format!("unknown operation {:?}", op))?;
    if inputs.len() != spec.inputs {
        return Err(format!("{} needs {} input document(s)", spec.name, spec.inputs));
    }
    let header_params: Vec<String> = resolved.iter().map(|(k, v)| format!("{}={}", k, v)).collect();
    let header_inputs: Vec<String> = inputs.iter().map(|i| format!("{} (revision {})", i.label, i.revision)).collect();
    let header = format!("Inputs: {}\nParameters: {}\n", header_inputs.join(", "), header_params.join(" "));
    match op {
        ALIGN_PAIR => {
            let (a, b) = (&inputs[0], &inputs[1]);
            let name = param(&resolved, "matrix");
            let text = match name {
                "NUC44" => align::MATRIX_NUC44,
                "BLOSUM62" => align::MATRIX_BLOSUM62,
                other => return Err(format!("unknown matrix {:?}", other)),
            };
            let matrix = Matrix::parse(name, text)?;
            let mode = match param(&resolved, "mode") {
                "local" => AlignMode::Local,
                _ => AlignMode::Global,
            };
            let gap_open: i32 = param(&resolved, "gap_open").parse().unwrap_or(10);
            let gap_extend: i32 = param(&resolved, "gap_extend").parse().unwrap_or(1);
            let p = AlignParams { mode, gap_open, gap_extend };
            let al = align::align_pair(&a.seq, &b.seq, &matrix, &p);
            let mut out = format!("Pairwise alignment: {} vs {}\n{}", a.label, b.label, header);
            out.push_str(&al.summary(&matrix, mode, &p));
            out.push('\n');
            let match_line = al.match_line(&matrix);
            let width = 60usize;
            let mut ia = al.start_a + 1;
            let mut ib = al.start_b + 1;
            let mut c = 0usize;
            while c < al.a_aligned.len() {
                let end = (c + width).min(al.a_aligned.len());
                let la = String::from_utf8_lossy(&al.a_aligned[c..end]).into_owned();
                let lb = String::from_utf8_lossy(&al.b_aligned[c..end]).into_owned();
                let ml = String::from_utf8_lossy(&match_line[c..end]).into_owned();
                out.push_str(&format!("\n{:<6} {}\n       {}\n{:<6} {}\n", ia, la, ml, ib, lb));
                for &ch in &al.a_aligned[c..end] {
                    if ch != b'-' {
                        ia += 1;
                    }
                }
                for &ch in &al.b_aligned[c..end] {
                    if ch != b'-' {
                        ib += 1;
                    }
                }
                c = end;
            }
            let summary = format!("Identity {:.1}% ({}/{} paired), score {}", al.identity() * 100.0, al.identical, al.paired, al.score);
            Ok(OpOutput { output: out, summary })
        }
        DOCUMENT_REPORT => {
            let a = &inputs[0];
            let min_aa: usize = param(&resolved, "min_orf_aa").parse().unwrap_or(50);
            let include_reverse = param(&resolved, "include_reverse") == "true";
            let mut out = format!("Document report: {}\nInput: {} (revision {})\n{}", a.label, a.id, a.revision, header);
            if a.protein {
                out.push_str(&format!("\nProtein, {} aa\n", a.seq.len()));
                return Ok(OpOutput { output: out, summary: format!("{} aa", a.seq.len()) });
            }
            let gc = sequtil::gc_content(&a.seq);
            let orfs = orf::find_orfs(&a.seq, &OrfOptions { min_aa, require_start: true, include_reverse });
            out.push_str(&format!(
                "\nLength: {} bp\nGC content: {:.1}%\nORFs (min {} aa, reverse strand {}): {}\n",
                a.seq.len(),
                gc,
                min_aa,
                if include_reverse { "yes" } else { "no" },
                orfs.len()
            ));
            for o in orfs.iter().take(20) {
                out.push_str(&format!(
                    "  {} {} ({} aa{})\n",
                    if o.is_forward() { "+" } else { "-" },
                    o.range_label(),
                    o.len_aa(),
                    if o.has_stop { "" } else { ", no stop" }
                ));
            }
            if orfs.len() > 20 {
                out.push_str(&format!("  … {} more\n", orfs.len() - 20));
            }
            let summary = format!("{} bp · GC {:.1}% · {} ORFs", a.seq.len(), gc, orfs.len());
            Ok(OpOutput { output: out, summary })
        }
        other => Err(format!("unknown operation {:?}", other)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input(id: &str, label: &str, seq: &[u8]) -> RunInput {
        RunInput { id: id.into(), label: label.into(), revision: 1, content_key: "k".into(), seq: seq.to_vec(), protein: false }
    }

    #[test]
    fn parameters_are_resolved_and_validated() {
        assert_eq!(op_spec(ALIGN_PAIR).unwrap().inputs, 2);
        assert_eq!(input_count(DOCUMENT_REPORT), Some(1));
        assert_eq!(op_version(ALIGN_PAIR), Some(OP_VERSION));
        assert!(input_count("nope").is_none());
        // defaults are filled and returned in spec order
        let r = validate_params(ALIGN_PAIR, &[]).unwrap();
        assert_eq!(r, vec![("matrix".to_string(), "NUC44".to_string()), ("mode".to_string(), "global".to_string()), ("gap_open".to_string(), "10".to_string()), ("gap_extend".to_string(), "1".to_string())]);
        // provided values win; unknown names and out-of-range values are refused
        let r = validate_params(ALIGN_PAIR, &[("gap_open".into(), "8".into()), ("mode".into(), "local".into())]).unwrap();
        assert_eq!(param(&r, "gap_open"), "8");
        assert_eq!(param(&r, "mode"), "local");
        assert!(validate_params(ALIGN_PAIR, &[("gapopne".into(), "8".into())]).unwrap_err().contains("unknown parameter"));
        assert!(validate_params(ALIGN_PAIR, &[("matrix".into(), "PAM250".into())]).is_err());
        assert!(validate_params(ALIGN_PAIR, &[("gap_open".into(), "-1".into())]).is_err());
        assert!(validate_params(ALIGN_PAIR, &[("gap_open".into(), "ten".into())]).is_err());
        assert!(validate_params(DOCUMENT_REPORT, &[("min_orf_aa".into(), "0".into())]).is_err());
        assert!(validate_params(DOCUMENT_REPORT, &[("include_reverse".into(), "maybe".into())]).is_err());
        assert!(validate_params("no-such-op", &[]).is_err());
    }

    #[test]
    fn alignment_operation_reports_identity_and_rejects_wrong_arity() {
        let a = input("doc-1", "a.dna", b"ACGTACGTACGT");
        let b = input("doc-2", "b.dna", b"ACGTACGTACGT");
        let out = run_op(ALIGN_PAIR, &[], &[a.clone(), b.clone()]).unwrap();
        assert!(out.summary.contains("Identity 100.0%"), "{}", out.summary);
        assert!(out.output.contains("ACGTACGTACGT"));
        assert!(out.output.contains("matrix=NUC44"));
        assert!(out.output.contains("a.dna (revision 1)"));
        // a different sequence lowers the identity and the summary reflects it
        let c = input("doc-3", "c.dna", b"ACGTAAGTACGT");
        let diff = run_op(ALIGN_PAIR, &[], &[a.clone(), c]).unwrap();
        assert!(diff.summary.contains("Identity 91.7%"), "{}", diff.summary);
        assert_ne!(diff.output, out.output);
        // wrong number of inputs is an error, not a panic
        assert!(run_op(ALIGN_PAIR, &[], &[a.clone()]).is_err());
        assert!(run_op(ALIGN_PAIR, &[], &[a.clone(), b, a]).is_err());
    }

    #[test]
    fn document_report_counts_orfs_and_respects_its_parameters() {
        // ATG + 60 codons of GCA + TAA gives one ORF of 61 aa on the top strand
        let mut seq = b"ATG".to_vec();
        seq.extend(std::iter::repeat(b'G').take(3 * 10));
        seq.extend_from_slice(b"GCA".repeat(50).as_slice());
        seq.extend_from_slice(b"TAA");
        let doc = input("doc-1", "orf.dna", &seq);
        let p_fwd = vec![("min_orf_aa".to_string(), "50".to_string()), ("include_reverse".to_string(), "false".to_string())];
        let out = run_op(DOCUMENT_REPORT, &p_fwd, &[doc.clone()]).unwrap();
        assert!(out.output.contains(&format!("Length: {} bp", seq.len())));
        assert!(out.summary.contains("1 ORFs"), "{}", out.summary);
        assert!(out.summary.contains("GC "), "{}", out.summary);
        assert!(out.output.contains("reverse strand no"));
        // the reverse strand is scanned by default and can add ORFs
        let both = run_op(DOCUMENT_REPORT, &[], &[doc.clone()]).unwrap();
        assert!(both.output.contains("reverse strand yes"));
        // raising the minimum hides it
        let p_long = vec![("min_orf_aa".to_string(), "200".to_string()), ("include_reverse".to_string(), "false".to_string())];
        let none = run_op(DOCUMENT_REPORT, &p_long, &[doc.clone()]).unwrap();
        assert!(none.summary.contains("0 ORFs"), "{}", none.summary);
        assert!(run_op(DOCUMENT_REPORT, &[], &[doc.clone(), doc.clone()]).is_err());
        let mut prot = doc;
        prot.protein = true;
        let pout = run_op(DOCUMENT_REPORT, &[], &[prot]).unwrap();
        assert!(pout.summary.ends_with("aa"));
    }
}
