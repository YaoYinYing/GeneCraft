//! Model Context Protocol (MCP) server for GeneCraft.
//!
//! `genecraft --mcp` (or `genecraft mcp`) speaks MCP over stdin/stdout — newline-delimited
//! JSON-RPC 2.0 messages — so AI agents can open sequence files and call GeneCraft's analyses
//! and bench calculators natively. Supported methods: `initialize`, `ping`, `tools/list` and
//! `tools/call`; notifications (for example `notifications/initialized`) are accepted without a
//! reply. Documents opened with `open_file` stay in memory for the life of the process.

use crate::json::{parse_json, Json};
use crate::model::DnaDoc;
use std::io::{BufRead, Write};

/// MCP protocol revisions this server speaks (the client's revision is echoed when listed).
pub const PROTOCOL_VERSIONS: [&str; 3] = ["2025-06-18", "2025-03-26", "2024-11-05"];
/// Server name reported in `initialize`.
pub const SERVER_NAME: &str = "genecraft";

/// The MCP server: the documents opened in this process and the tool implementations.
pub struct McpServer {
    docs: Vec<DnaDoc>,
    next_doc_id: u64,
    /// The user's own common-feature entries, re-read before every detection.
    feature_db: crate::features_db::PersonalFeatureDb,
}

impl Default for McpServer {
    fn default() -> Self {
        Self::new()
    }
}

// ---------------------------------------------------------------------------
// JSON helpers
// ---------------------------------------------------------------------------

fn obj(pairs: Vec<(&str, Json)>) -> Json {
    Json::Obj(pairs.into_iter().map(|(k, v)| (k.to_string(), v)).collect())
}

fn s(x: &str) -> Json {
    Json::Str(x.to_string())
}

fn num(x: f64) -> Json {
    Json::Num(x)
}

/// Serialise a [`Json`] value (compact, no whitespace).
pub fn to_json(v: &Json) -> String {
    let mut out = String::new();
    write_json(v, &mut out);
    out
}

fn write_json(v: &Json, out: &mut String) {
    match v {
        Json::Null => out.push_str("null"),
        Json::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        Json::Num(n) => {
            if n.is_finite() && n.fract() == 0.0 && n.abs() < 1e15 {
                out.push_str(&format!("{}", *n as i64));
            } else if n.is_finite() {
                out.push_str(&format!("{}", n));
            } else {
                out.push_str("null");
            }
        }
        Json::Str(x) => {
            out.push('"');
            for c in x.chars() {
                match c {
                    '"' => out.push_str("\\\""),
                    '\\' => out.push_str("\\\\"),
                    '\n' => out.push_str("\\n"),
                    '\r' => out.push_str("\\r"),
                    '\t' => out.push_str("\\t"),
                    c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
                    c => out.push(c),
                }
            }
            out.push('"');
        }
        Json::Arr(a) => {
            out.push('[');
            for (i, x) in a.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                write_json(x, out);
            }
            out.push(']');
        }
        Json::Obj(o) => {
            out.push('{');
            for (i, (k, x)) in o.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                write_json(&Json::Str(k.clone()), out);
                out.push(':');
                write_json(x, out);
            }
            out.push('}');
        }
    }
}

fn arg<'a>(args: Option<&'a Json>, key: &str) -> Option<&'a Json> {
    match args {
        Some(Json::Obj(_)) => args.and_then(|a| a.get(key)).filter(|v| !matches!(v, Json::Null)),
        _ => None,
    }
}

fn arg_str<'a>(args: Option<&'a Json>, key: &str) -> Option<&'a str> {
    arg(args, key).and_then(|v| v.as_str())
}

fn arg_f64(args: Option<&Json>, key: &str) -> Option<f64> {
    match arg(args, key) {
        Some(Json::Num(n)) => Some(*n),
        Some(Json::Str(x)) => x.trim().parse::<f64>().ok(),
        _ => None,
    }
}

fn arg_bool(args: Option<&Json>, key: &str) -> Option<bool> {
    match arg(args, key) {
        Some(Json::Bool(b)) => Some(*b),
        Some(Json::Str(x)) => match x.trim().to_ascii_lowercase().as_str() {
            "true" | "1" | "yes" => Some(true),
            "false" | "0" | "no" => Some(false),
            _ => None,
        },
        _ => None,
    }
}

// ---------------------------------------------------------------------------
// Tool schemas
// ---------------------------------------------------------------------------

/// One property of a tool's input schema: name, JSON type, description, required.
#[derive(Clone, Copy)]
struct P(&'static str, &'static str, &'static str, bool);

fn schema(props: &[P]) -> Json {
    let mut properties: Vec<(String, Json)> = Vec::new();
    let mut required: Vec<Json> = Vec::new();
    for p in props {
        properties.push((p.0.to_string(), obj(vec![("type", s(p.1)), ("description", s(p.2))])));
        if p.3 {
            required.push(s(p.0));
        }
    }
    let mut pairs = vec![("type", s("object")), ("properties", Json::Obj(properties))];
    if !required.is_empty() {
        pairs.push(("required", Json::Arr(required)));
    }
    obj(pairs)
}

fn tool_defs() -> Vec<(&'static str, &'static str, Json)> {
    let doc = P("doc", "integer", "Document number from open_file or list_documents; defaults to the most recently opened document", false);
    vec![
        (
            "open_file",
            "Open a sequence file (GenBank, EMBL, FASTA, FASTQ, SnapGene .dna, SCF/ABI trace or plain sequence) and make it the active document. Returns its document number and a summary.",
            schema(&[P("path", "string", "Path of the file to open", true)]),
        ),
        ("list_documents", "List the documents open in this session (number, name, length, topology, features, primers).", schema(&[])),
        (
            "close_document",
            "Close a document opened in this session.",
            schema(&[P("doc", "integer", "Document number to close (default: the active document)", false)]),
        ),
        (
            "get_sequence",
            "Return the DNA sequence of a document, optionally a 1-based inclusive range (start..end).",
            schema(&[doc, P("start", "integer", "First base, 1-based (default 1)", false), P("end", "integer", "Last base, 1-based inclusive (default: sequence length)", false)]),
        ),
        (
            "get_features",
            "List the annotated features of a document: name, type, location (1-based), strand and length.",
            schema(&[doc]),
        ),
        (
            "get_primers",
            "List the primers of a document with their sequence, length, Tm and binding sites.",
            schema(&[doc]),
        ),
        (
            "detect_common_features",
            "Detect common features (promoters, origins, CDS, terminators, ...) by DNA match against the built-in database and your own Common Feature Database entries.",
            schema(&[doc, P("threshold", "number", "Minimum identity, 0 to 1 (default 0.9)", false)]),
        ),
        (
            "find_orfs",
            "Find open reading frames on both strands of a document.",
            schema(&[
                doc,
                P("min_aa", "integer", "Minimum protein length in amino acids (default 50)", false),
                P("require_start", "boolean", "Only ORFs that begin with a start codon (default true)", false),
                P("include_reverse", "boolean", "Also scan the reverse-complement strand (default true)", false),
            ]),
        ),
        (
            "restriction_sites",
            "Find the sites of one restriction enzyme in a document.",
            schema(&[doc, P("enzyme", "string", "Enzyme name, for example EcoRI or BsaI", true)]),
        ),
        (
            "pcr",
            "Simulate a PCR on a document with a forward and a reverse primer (5'→3'): product length, template region, primer Tm and annealing lengths.",
            schema(&[
                doc,
                P("forward", "string", "Forward primer, 5'→3'", true),
                P("reverse", "string", "Reverse primer, 5'→3'", true),
                P("include_product", "boolean", "Also return the product sequence (default false)", false),
            ]),
        ),
        (
            "primer_tm",
            "Melting temperature of a primer or oligo by one of GeneCraft's Tm models (santalucia, santalucia_ln, breslauer86, gc, wallace).",
            schema(&[
                P("sequence", "string", "Primer sequence, 5'→3'", true),
                P("model", "string", "Tm model code (default santalucia)", false),
                P("na_mm", "number", "Na⁺ concentration in mM (default 50)", false),
                P("primer_nm", "number", "Primer concentration in nM (default 250)", false),
            ]),
        ),
        (
            "reverse_translate",
            "Back-translate a protein sequence with GeneCraft's preferred-codon table (E. coli, human or yeast).",
            schema(&[P("protein", "string", "Protein sequence, one-letter codes", true), P("table", "string", "ecoli (default), human or yeast", false)]),
        ),
        (
            "pcr_master_mix",
            "PCR master mix volumes for a reaction volume (µL), number of reactions and overage (%): buffer, dNTPs, primers, polymerase, water and the separate template DNA.",
            schema(&[
                P("volume_ul", "number", "Reaction volume in µL, at least 10 (default 25)", false),
                P("reactions", "integer", "Number of reactions (default 1)", false),
                P("overage_pct", "number", "Extra percentage for pipetting loss (default 10)", false),
            ]),
        ),
        (
            "ligation_setup",
            "T4 DNA ligase reaction recipe for a vector and an insert: pmol, insert ng for the chosen molar ratio, µL of DNA, buffer, ligase and water.",
            schema(&[
                P("vector_bp", "integer", "Vector length in bp", true),
                P("insert_bp", "integer", "Insert length in bp", true),
                P("vector_ng", "number", "Vector DNA in the reaction, ng (default 50)", false),
                P("ratio", "number", "Insert : vector molar ratio (default 3)", false),
                P("vector_stock", "number", "Vector stock concentration, ng/µL (default 50)", false),
                P("insert_stock", "number", "Insert stock concentration, ng/µL (default 50)", false),
                P("reaction_ul", "number", "Reaction volume in µL (default 20)", false),
            ]),
        ),
        (
            "agarose_gel",
            "Horizontal agarose gel recipe for fragments between min_bp and max_bp: agarose percentage and grams, buffer stock and water, ethidium bromide, loading buffer and running voltage.",
            schema(&[
                P("min_bp", "integer", "Smallest fragment in bp", true),
                P("max_bp", "integer", "Largest fragment in bp", true),
                P("gel_ml", "number", "Gel volume in mL (default 50)", false),
                P("buffer", "string", "tae (default), tbe or tpe", false),
                P("electrode_cm", "number", "Distance between the electrodes in cm (default 20)", false),
            ]),
        ),
        (
            "oligo_calculator",
            "Molecular mass, pmol per µg, mass of the amount and resuspension volume of an oligonucleotide.",
            schema(&[
                P("sequence", "string", "Oligo sequence, 5'→3'", true),
                P("nmol", "number", "Amount of the dry oligo in nmol (default 25)", false),
                P("target_um", "number", "Target stock concentration in µM (default 100)", false),
            ]),
        ),
        (
            "probe_tm",
            "Melting temperature of a DNA oligonucleotide probe (Bolton–McCarthy/Baldino, Guessmer or Wallace rule) with the hybridization and wash temperatures.",
            schema(&[
                P("sequence", "string", "Probe sequence, 5'→3'", true),
                P("model", "string", "baldino (default), guessmer or wallace", false),
                P("na_m", "number", "Na⁺ concentration in M (default 0.5)", false),
                P("mismatch_pct", "number", "Mismatched base pairs, % (default 0)", false),
            ]),
        ),
        (
            "medium_recipe",
            "Bench medium recipe scaled to a volume (Appendix 2): LB, 2×YT, SOB, SOC, Terrific Broth, NZCYM, NZYM, NZM, M9 minimal or GYT, optionally with agar.",
            schema(&[
                P("medium", "string", "Medium name or short name: LB, 2xyt, SOB, SOC, TB, NZCYM, NZYM, NZM, M9 or GYT", true),
                P("volume_ml", "number", "Volume in mL (default 1000)", false),
                P("agar", "string", "none (default), plates (15 g/L) or top (7 g/L)", false),
            ]),
        ),
    ]
}

// ---------------------------------------------------------------------------
// Server
// ---------------------------------------------------------------------------

enum CallError {
    UnknownTool,
    Failed(String),
}

fn failed(msg: impl Into<String>) -> CallError {
    CallError::Failed(msg.into())
}

fn text_result(text: String, is_error: bool) -> Json {
    obj(vec![
        ("content", Json::Arr(vec![obj(vec![("type", s("text")), ("text", Json::Str(text))])])),
        ("isError", Json::Bool(is_error)),
    ])
}

fn ok_response(id: Json, result: Json) -> String {
    to_json(&obj(vec![("jsonrpc", s("2.0")), ("id", id), ("result", result)]))
}

fn err_response(id: Json, code: i64, message: &str) -> String {
    to_json(&obj(vec![("jsonrpc", s("2.0")), ("id", id), ("error", obj(vec![("code", num(code as f64)), ("message", s(message))]))]))
}

impl McpServer {
    pub fn new() -> Self {
        McpServer { docs: Vec::new(), next_doc_id: 1, feature_db: crate::features_db::PersonalFeatureDb::load(crate::features_db::PersonalFeatureDb::default_path()) }
    }

    /// Handle one JSON-RPC message (a line of text). Returns the response line, or `None` when
    /// the message was a notification and needs no answer.
    pub fn handle_line(&mut self, line: &str) -> Option<String> {
        let msg = match parse_json(line) {
            Ok(v) => v,
            Err(e) => return Some(err_response(Json::Null, -32700, &format!("Parse error: {}", e))),
        };
        let Some(id) = msg.get("id").cloned() else {
            // notifications (initialized, cancelled, ...) need no reply
            return None;
        };
        let method = msg.get("method").and_then(|m| m.as_str()).unwrap_or("").to_string();
        let params = msg.get("params");
        let result = match method.as_str() {
            "initialize" => {
                let requested = params.and_then(|p| p.get("protocolVersion")).and_then(|v| v.as_str()).unwrap_or("");
                let version = if PROTOCOL_VERSIONS.contains(&requested) { requested } else { PROTOCOL_VERSIONS[0] };
                obj(vec![
                    ("protocolVersion", s(version)),
                    ("capabilities", obj(vec![("tools", obj(vec![("listChanged", Json::Bool(false))]))])),
                    ("serverInfo", obj(vec![("name", s(SERVER_NAME)), ("version", s(env!("CARGO_PKG_VERSION")))])),
                    (
                        "instructions",
                        s("GeneCraft DNA analysis and cloning workbench. Open sequence files with open_file, then use the analysis tools (features, ORFs, restriction sites, PCR, common features) and the bench calculators (PCR master mix, ligation, agarose gel, oligo, probe Tm, media)."),
                    ),
                ])
            }
            "ping" => obj(vec![]),
            "tools/list" => {
                let tools: Vec<Json> = tool_defs()
                    .into_iter()
                    .map(|(name, desc, input)| obj(vec![("name", s(name)), ("description", s(desc)), ("inputSchema", input)]))
                    .collect();
                obj(vec![("tools", Json::Arr(tools))])
            }
            "tools/call" => {
                let name = params.and_then(|p| p.get("name")).and_then(|v| v.as_str()).unwrap_or("");
                let args = params.and_then(|p| p.get("arguments"));
                match self.call_tool(name, args) {
                    Ok(text) => text_result(text, false),
                    Err(CallError::UnknownTool) => return Some(err_response(id, -32602, &format!("Unknown tool: {}", name))),
                    Err(CallError::Failed(msg)) => text_result(format!("error: {}", msg), true),
                }
            }
            other => return Some(err_response(id, -32601, &format!("Method not found: {}", other))),
        };
        Some(ok_response(id, result))
    }

    /// Serve the protocol on `reader` / `writer` (one JSON message per line) until EOF.
    pub fn serve<R: BufRead, W: Write>(&mut self, reader: R, writer: &mut W) -> std::io::Result<()> {
        for line in reader.lines() {
            let line = line?;
            if line.trim().is_empty() {
                continue;
            }
            if let Some(resp) = self.handle_line(&line) {
                writeln!(writer, "{}", resp)?;
                writer.flush()?;
            }
        }
        Ok(())
    }

    // ---- helpers ---------------------------------------------------------

    fn doc_index(&self, id: u64) -> Option<usize> {
        self.docs.iter().position(|d| d.doc_id == id)
    }

    /// The document chosen by the `doc` argument (a number or a name), or the most recently
    /// opened one.
    fn pick_doc(&self, args: Option<&Json>) -> Result<usize, CallError> {
        match arg(args, "doc") {
            None => self.docs.len().checked_sub(1).ok_or_else(|| failed("No document is open; call open_file first.")),
            Some(Json::Num(n)) => self.doc_index(*n as u64).ok_or_else(|| failed(format!("No document with number {}.", *n as u64))),
            Some(Json::Str(x)) => {
                let x = x.trim();
                if let Ok(n) = x.parse::<u64>() {
                    if let Some(i) = self.doc_index(n) {
                        return Ok(i);
                    }
                }
                self.docs
                    .iter()
                    .position(|d| d.display_name().eq_ignore_ascii_case(x) || d.filename.eq_ignore_ascii_case(x))
                    .ok_or_else(|| failed(format!("No document named {:?}.", x)))
            }
            _ => Err(failed("The \"doc\" argument must be a document number or name.")),
        }
    }

    fn call_tool(&mut self, name: &str, args: Option<&Json>) -> Result<String, CallError> {
        match name {
            "open_file" => self.tool_open_file(args),
            "list_documents" => Ok(self.tool_list_documents()),
            "close_document" => self.tool_close_document(args),
            "get_sequence" => self.tool_get_sequence(args),
            "get_features" => self.tool_get_features(args),
            "get_primers" => self.tool_get_primers(args),
            "detect_common_features" => self.tool_detect_common_features(args),
            "find_orfs" => self.tool_find_orfs(args),
            "restriction_sites" => self.tool_restriction_sites(args),
            "pcr" => self.tool_pcr(args),
            "primer_tm" => tool_primer_tm(args),
            "reverse_translate" => tool_reverse_translate(args),
            "pcr_master_mix" => tool_pcr_master_mix(args),
            "ligation_setup" => tool_ligation_setup(args),
            "agarose_gel" => tool_agarose_gel(args),
            "oligo_calculator" => tool_oligo_calculator(args),
            "probe_tm" => tool_probe_tm(args),
            "medium_recipe" => tool_medium_recipe(args),
            _ => Err(CallError::UnknownTool),
        }
    }

    // ---- document tools --------------------------------------------------

    fn tool_open_file(&mut self, args: Option<&Json>) -> Result<String, CallError> {
        let path = arg_str(args, "path").ok_or_else(|| failed("Missing \"path\"."))?;
        let id = self.next_doc_id;
        let mut doc = crate::samples::load_file(std::path::Path::new(path), id).map_err(|e| failed(e))?;
        doc.sync_feature_references();
        self.next_doc_id += 1;
        let text = format!(
            "Opened document {}: {} — {} bp, {}, {} features, {} primers{}",
            id,
            doc.display_name(),
            crate::sequtil::fmt_int(doc.len()),
            if doc.is_circular() { "circular" } else { "linear" },
            doc.features.len(),
            doc.primers.len(),
            if doc.trace.is_some() { ", sequencing trace" } else { "" }
        );
        self.docs.push(doc);
        Ok(text)
    }

    fn tool_list_documents(&self) -> String {
        if self.docs.is_empty() {
            return "No documents are open.".to_string();
        }
        let active = self.docs.len() - 1;
        self.docs
            .iter()
            .enumerate()
            .map(|(i, d)| {
                format!(
                    "{}: {} — {} bp, {}, {} features, {} primers{}",
                    d.doc_id,
                    d.display_name(),
                    crate::sequtil::fmt_int(d.len()),
                    if d.is_circular() { "circular" } else { "linear" },
                    d.features.len(),
                    d.primers.len(),
                    if i == active { " [active]" } else { "" }
                )
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    fn tool_close_document(&mut self, args: Option<&Json>) -> Result<String, CallError> {
        let i = self.pick_doc(args)?;
        let d = self.docs.remove(i);
        Ok(format!("Closed document {} ({}).", d.doc_id, d.display_name()))
    }

    fn tool_get_sequence(&self, args: Option<&Json>) -> Result<String, CallError> {
        let i = self.pick_doc(args)?;
        let doc = &self.docs[i];
        let n = doc.len();
        if n == 0 {
            return Ok(String::new());
        }
        let start = arg_f64(args, "start").map(|v| v as i64).unwrap_or(1);
        let end = arg_f64(args, "end").map(|v| v as i64).unwrap_or(n as i64);
        if start < 1 || end < start {
            return Err(failed(format!("Invalid range: start {} and end {} (1-based, start <= end).", start, end)));
        }
        let (start0, end0) = ((start - 1) as usize, end as usize);
        if doc.is_circular() {
            let len = end0.saturating_sub(start0);
            if len == 0 {
                return Ok(String::new());
            }
            if len > n {
                return Err(failed(format!("The range is longer than the {} bp circular sequence.", n)));
            }
            let s = start0 % n;
            let mut v = Vec::with_capacity(len);
            for k in 0..len {
                v.push(doc.seq[(s + k) % n]);
            }
            Ok(String::from_utf8_lossy(&v).to_string())
        } else {
            if end0 > n {
                return Err(failed(format!("The sequence is {} bp long; end {} is out of range.", n, end)));
            }
            Ok(String::from_utf8_lossy(&doc.seq[start0..end0]).to_string())
        }
    }

    fn tool_get_features(&self, args: Option<&Json>) -> Result<String, CallError> {
        let i = self.pick_doc(args)?;
        let doc = &self.docs[i];
        if doc.features.is_empty() {
            return Ok("No features annotated.".to_string());
        }
        let n = doc.len();
        let mut out = vec!["name\ttype\tstart\tend\tstrand\tlength".to_string()];
        for f in &doc.features {
            let (s0, e0) = f.span();
            let strand = match f.directionality {
                1 => "+",
                2 => "-",
                3 => "both",
                _ => ".",
            };
            let end_disp = if e0 > n { e0 - n } else { e0 };
            let wrap = if e0 > n { " ↻" } else { "" };
            out.push(format!("{}\t{}\t{}\t{}{}\t{}\t{} bp", f.name, f.ftype, s0 + 1, end_disp, wrap, strand, e0.saturating_sub(s0)));
        }
        Ok(out.join("\n"))
    }

    fn tool_get_primers(&self, args: Option<&Json>) -> Result<String, CallError> {
        let i = self.pick_doc(args)?;
        let doc = &self.docs[i];
        if doc.primers.is_empty() {
            return Ok("No primers annotated.".to_string());
        }
        let mut out = vec!["name\tsequence\tlength\tTm (C)\tbindings".to_string()];
        for p in &doc.primers {
            let bindings = if p.bindings.is_empty() {
                "-".to_string()
            } else {
                p.bindings
                    .iter()
                    .map(|b| {
                        // bound_strand 1: primer matches the top strand (forward); 0: anneals to the top strand (reverse)
                        let strand = if b.bound_strand == 1 { "+" } else { "-" };
                        format!("{}..{}({})", b.start + 1, b.end, strand)
                    })
                    .collect::<Vec<_>>()
                    .join(", ")
            };
            out.push(format!("{}\t{}\t{} nt\t{:.1}\t{}", p.name, p.sequence, p.len(), p.tm(), bindings));
        }
        Ok(out.join("\n"))
    }

    // ---- analysis tools --------------------------------------------------

    fn tool_detect_common_features(&mut self, args: Option<&Json>) -> Result<String, CallError> {
        let i = self.pick_doc(args)?;
        let threshold = arg_f64(args, "threshold").unwrap_or(0.9);
        if !(0.0..=1.0).contains(&threshold) {
            return Err(failed("The threshold must be between 0 and 1."));
        }
        // re-read the user's own entries so edits made in the app are picked up
        self.feature_db = crate::features_db::PersonalFeatureDb::load(crate::features_db::PersonalFeatureDb::default_path());
        let doc = &self.docs[i];
        let dets = crate::features_db::detect_common_features_with(&doc.seq, doc.is_circular(), threshold, &self.feature_db.items);
        if dets.is_empty() {
            return Ok("No common features detected.".to_string());
        }
        let mut out = vec!["name\ttype\tstart\tend\tstrand\tidentity".to_string()];
        for d in &dets {
            let end_disp = if d.end > doc.len() { d.end - doc.len() } else { d.end };
            let wrap = if d.end > doc.len() { " ↻" } else { "" };
            // the strand the feature is annotated on (a reverse match flips the entry's orientation)
            let dir = if d.reverse {
                match d.dir_original {
                    1 => 2,
                    2 => 1,
                    x => x,
                }
            } else {
                d.dir_original
            };
            let strand = match dir {
                1 => "+",
                2 => "-",
                3 => "both",
                _ => ".",
            };
            out.push(format!("{}\t{}\t{}\t{}{}\t{}\t{:.1}%", d.name, d.ftype, d.start + 1, end_disp, wrap, strand, d.identity * 100.0));
        }
        Ok(out.join("\n"))
    }

    fn tool_find_orfs(&self, args: Option<&Json>) -> Result<String, CallError> {
        let i = self.pick_doc(args)?;
        let doc = &self.docs[i];
        let opts = crate::orf::OrfOptions {
            min_aa: arg_f64(args, "min_aa").map(|v| v.max(1.0) as usize).unwrap_or(50),
            require_start: arg_bool(args, "require_start").unwrap_or(true),
            include_reverse: arg_bool(args, "include_reverse").unwrap_or(true),
        };
        let orfs = crate::orf::find_orfs(&doc.seq, &opts);
        if orfs.is_empty() {
            return Ok("No ORFs found.".to_string());
        }
        let mut out = vec!["start\tend\tstrand\tframe\tlength\tprotein".to_string()];
        for o in &orfs {
            out.push(format!(
                "{}\t{}\t{}\t{}\t{} aa\t{}",
                o.start + 1,
                o.end,
                if o.strand >= 0 { "+" } else { "-" },
                o.frame,
                o.protein.len(),
                String::from_utf8_lossy(&o.protein)
            ));
        }
        Ok(out.join("\n"))
    }

    fn tool_restriction_sites(&self, args: Option<&Json>) -> Result<String, CallError> {
        let i = self.pick_doc(args)?;
        let name = arg_str(args, "enzyme").ok_or_else(|| failed("Missing \"enzyme\"."))?;
        let enz = crate::enzymes::enzyme_by_name(name).ok_or_else(|| failed(format!("Unknown enzyme {:?}.", name)))?;
        let doc = &self.docs[i];
        let hits = crate::enzymes::find_sites(&doc.seq, enz, doc.is_circular());
        let mut out = vec![format!("{} recognizes {} and cuts {} time(s) in {}:", enz.name, enz.site, hits.len(), doc.display_name())];
        for h in &hits {
            out.push(format!("{} site at base {}, cuts at {} / {} ({})", enz.name, h.pos + 1, h.top_cut, h.bottom_cut, if h.reverse { "bottom strand" } else { "top strand" }));
        }
        Ok(out.join("\n"))
    }

    fn tool_pcr(&self, args: Option<&Json>) -> Result<String, CallError> {
        let i = self.pick_doc(args)?;
        let fwd = arg_str(args, "forward").ok_or_else(|| failed("Missing \"forward\" primer."))?;
        let rev = arg_str(args, "reverse").ok_or_else(|| failed("Missing \"reverse\" primer."))?;
        let doc = &self.docs[i];
        let ev = crate::cloning::evaluate_pcr(doc, fwd, rev, None);
        if !ev.ok || ev.product.is_none() {
            let mut msg = "PCR failed:".to_string();
            for m in &ev.messages {
                msg.push_str("\n- ");
                msg.push_str(m);
            }
            return Ok(msg);
        }
        let wrap = ev.region_end <= ev.region_start;
        let mut out = vec![
            format!("Product: {} bp ({} bp of template + {} bp of 5' tails)", ev.product_len, ev.product_len.saturating_sub(ev.fwd_tail_len + ev.rev_tail_len), ev.fwd_tail_len + ev.rev_tail_len),
            format!(
                "Template region: {}–{}{} (1-based)",
                ev.region_start + 1,
                if wrap { ev.region_end + doc.len() } else { ev.region_end },
                if wrap { " ↻ wraps the origin" } else { "" }
            ),
            format!("Forward primer: anneals {} nt, tail {} nt, Tm {:.1} °C", ev.fwd_anneal_len, ev.fwd_tail_len, ev.fwd_tm),
            format!("Reverse primer: anneals {} nt, tail {} nt, Tm {:.1} °C", ev.rev_anneal_len, ev.rev_tail_len, ev.rev_tm),
        ];
        if arg_bool(args, "include_product").unwrap_or(false) {
            if let Some(p) = &ev.product {
                out.push(format!("Product sequence:\n{}", String::from_utf8_lossy(&p.seq)));
            }
        }
        Ok(out.join("\n"))
    }
}

// ---- stateless tools: primers and bench calculators -------------------------

fn tool_primer_tm(args: Option<&Json>) -> Result<String, CallError> {
    let raw = arg_str(args, "sequence").ok_or_else(|| failed("Missing \"sequence\"."))?;
    let seq = crate::sequtil::clean_seq_text(raw);
    if seq.is_empty() {
        return Err(failed("The sequence has no A, C, G or T bases."));
    }
    let model = match arg_str(args, "model") {
        Some(code) => crate::sequtil::TmModel::from_code(code).ok_or_else(|| failed(format!("Unknown Tm model {:?}; use santalucia, santalucia_ln, breslauer86, gc or wallace.", code)))?,
        None => crate::sequtil::TmModel::default(),
    };
    let na_mm = arg_f64(args, "na_mm").unwrap_or(50.0);
    let primer_nm = arg_f64(args, "primer_nm").unwrap_or(250.0);
    if !(na_mm > 0.0) || !(primer_nm > 0.0) {
        return Err(failed("The Na⁺ and primer concentrations must be above zero."));
    }
    let tm = model.tm(&seq, na_mm, primer_nm);
    Ok(format!(
        "Tm: {:.1} °C\nlength: {} nt\nGC content: {:.1} %\nmodel: {} ({})\nconditions: {:.1} mM Na⁺, {:.1} nM primer",
        tm,
        seq.len(),
        crate::sequtil::gc_content(&seq),
        model.label(),
        model.code(),
        na_mm,
        primer_nm
    ))
}

fn tool_reverse_translate(args: Option<&Json>) -> Result<String, CallError> {
    let protein = arg_str(args, "protein").ok_or_else(|| failed("Missing \"protein\"."))?;
    let table = match arg_str(args, "table").map(|t| t.trim().to_ascii_lowercase().replace([' ', '-'], "_")) {
        None => crate::revtrans::BackTable::Ecoli,
        Some(t) if t == "ecoli" || t == "e_coli" || t == "e.coli" => crate::revtrans::BackTable::Ecoli,
        Some(t) if t == "human" => crate::revtrans::BackTable::Human,
        Some(t) if t == "yeast" || t == "s_cerevisiae" => crate::revtrans::BackTable::Yeast,
        Some(other) => return Err(failed(format!("Unknown codon table {:?}; use ecoli, human or yeast.", other))),
    };
    let r = crate::revtrans::reverse_translate(protein, table, None).map_err(|e| failed(e))?;
    let mut out = format!("{} amino acids → {} bp, GC {:.1} %, codon table {}\nDNA:\n{}", r.residues, r.dna.len(), r.gc, table.label(), String::from_utf8_lossy(&r.dna));
    for w in &r.warnings {
        out.push_str("\nnote: ");
        out.push_str(w);
    }
    Ok(out)
}

fn tool_pcr_master_mix(args: Option<&Json>) -> Result<String, CallError> {
    let volume_ul = arg_f64(args, "volume_ul").unwrap_or(25.0);
    let reactions = arg_f64(args, "reactions").unwrap_or(1.0);
    if reactions < 0.0 || reactions > 10_000.0 {
        return Err(failed("The number of reactions must be between 1 and 10000."));
    }
    let overage = arg_f64(args, "overage_pct").unwrap_or(10.0);
    let m = crate::recipe::pcr_master_mix(volume_ul, reactions as usize, overage).map_err(|e| failed(e))?;
    let mut out = format!(
        "PCR master mix — {} µL per reaction, {} reactions, {}% overage (total for {} reactions)",
        crate::recipe::fmt_ul(m.volume_ul),
        m.reactions,
        crate::recipe::fmt_ul(m.overage_pct),
        crate::recipe::fmt_ul(m.mix_reactions)
    );
    out.push_str("\nComponent\tPer reaction (µL)\tTotal (µL)");
    for c in &m.components {
        if c.separate {
            out.push_str(&format!("\n{}\t{} (added to each tube)\t{}", c.name, crate::recipe::fmt_ul(c.per_rxn), crate::recipe::fmt_ul(c.total)));
        } else {
            out.push_str(&format!("\n{}\t{}\t{}", c.name, crate::recipe::fmt_ul(c.per_rxn), crate::recipe::fmt_ul(c.total)));
        }
    }
    out.push_str(&format!("\nPipette {} µL of the master mix into each tube, then add {} µL of template DNA.", crate::recipe::fmt_ul(m.mix_per_rxn), crate::recipe::fmt_ul(crate::recipe::TEMPLATE_UL)));
    out.push_str(&format!("\nMaster mix total: {} µL", crate::recipe::fmt_ul(m.mix_total)));
    if !m.small.is_empty() {
        let list: Vec<String> = m.small.iter().map(|(n, v)| format!("{} {} µL", n, crate::recipe::fmt_ul(*v))).collect();
        out.push_str(&format!("\nBelow 1 µL per reaction: {} — prepare the master mix as a whole instead of tube by tube.", list.join(", ")));
    }
    Ok(out)
}

fn tool_ligation_setup(args: Option<&Json>) -> Result<String, CallError> {
    let vector_bp = arg_f64(args, "vector_bp").ok_or_else(|| failed("Missing \"vector_bp\"."))?;
    let insert_bp = arg_f64(args, "insert_bp").ok_or_else(|| failed("Missing \"insert_bp\"."))?;
    if vector_bp < 1.0 || insert_bp < 1.0 {
        return Err(failed("vector_bp and insert_bp must be whole numbers above zero."));
    }
    let input = crate::recipe::LigationInput {
        vector_bp: vector_bp as usize,
        insert_bp: insert_bp as usize,
        vector_ng: arg_f64(args, "vector_ng").unwrap_or(50.0),
        ratio: arg_f64(args, "ratio").unwrap_or(3.0),
        vector_stock: arg_f64(args, "vector_stock").unwrap_or(50.0),
        insert_stock: arg_f64(args, "insert_stock").unwrap_or(50.0),
        reaction_ul: arg_f64(args, "reaction_ul").unwrap_or(20.0),
    };
    let r = crate::recipe::ligation_setup(&input).map_err(|e| failed(e))?;
    let mut out = format!(
        "Ligation — {:.0} bp vector + {:.0} bp insert, {} ng vector, {}:1 insert : vector molar ratio, {} µL reaction",
        input.vector_bp as f64,
        input.insert_bp as f64,
        crate::recipe::fmt_ul(r.vector_ng),
        crate::recipe::fmt_ul(input.ratio),
        crate::recipe::fmt_ul(r.reaction_ul)
    );
    out.push_str("\nComponent\tVolume (µL)\tDNA");
    out.push_str(&format!("\nVector DNA ({} bp)\t{}\t{:.2} ng ({} pmol)", crate::sequtil::fmt_int(input.vector_bp), crate::recipe::fmt_ul(r.vector_ul), r.vector_ng, crate::recipe::fmt_pmol(r.vector_pmol)));
    out.push_str(&format!("\nInsert DNA ({} bp)\t{}\t{:.2} ng ({} pmol)", crate::sequtil::fmt_int(input.insert_bp), crate::recipe::fmt_ul(r.insert_ul), r.insert_ng, crate::recipe::fmt_pmol(r.insert_pmol)));
    out.push_str(&format!("\n10× T4 DNA ligase buffer\t{}\t", crate::recipe::fmt_ul(r.buffer_ul)));
    out.push_str(&format!("\nT4 DNA ligase (400 U/µL)\t{}\t", crate::recipe::fmt_ul(r.ligase_ul)));
    out.push_str(&format!("\nNuclease-free water\t{}\tto {} µL", crate::recipe::fmt_ul(r.water_ul), crate::recipe::fmt_ul(r.reaction_ul)));
    if let Some(c) = r.vector_dilute_to {
        out.push_str(&format!("\nThe vector volume is below 1 µL: dilute the vector stock to about {:.1} ng/µL so that 1 µL delivers {:.2} ng.", c, r.vector_ng));
    }
    if let Some(c) = r.insert_dilute_to {
        out.push_str(&format!("\nThe insert volume is below 1 µL: dilute the insert stock to about {:.1} ng/µL so that 1 µL delivers {:.2} ng.", c, r.insert_ng));
    }
    if r.overfill_ul > 0.0 {
        out.push_str(&format!("\nWarning: the DNA, buffer and ligase exceed the reaction volume by {} µL.", crate::recipe::fmt_ul(r.overfill_ul)));
    }
    Ok(out)
}

fn tool_agarose_gel(args: Option<&Json>) -> Result<String, CallError> {
    let min_bp = arg_f64(args, "min_bp").ok_or_else(|| failed("Missing \"min_bp\"."))?;
    let max_bp = arg_f64(args, "max_bp").ok_or_else(|| failed("Missing \"max_bp\"."))?;
    let buffer = match arg_str(args, "buffer").map(|b| b.trim().to_ascii_lowercase()) {
        None => crate::recipe::GelBuffer::Tae,
        Some(b) if b == "tae" => crate::recipe::GelBuffer::Tae,
        Some(b) if b == "tbe" => crate::recipe::GelBuffer::Tbe,
        Some(b) if b == "tpe" => crate::recipe::GelBuffer::Tpe,
        Some(other) => return Err(failed(format!("Unknown buffer {:?}; use tae, tbe or tpe.", other))),
    };
    let input = crate::recipe::AgaroseGelInput {
        min_bp: min_bp.max(0.0) as u32,
        max_bp: max_bp.max(0.0) as u32,
        gel_ml: arg_f64(args, "gel_ml").unwrap_or(50.0),
        buffer,
        electrode_cm: arg_f64(args, "electrode_cm").unwrap_or(20.0),
    };
    let r = crate::recipe::agarose_gel(&input).map_err(|e| failed(e))?;
    let mut out = format!(
        "Agarose gel — fragments {}–{} bp, {} mL gel, {}",
        crate::sequtil::fmt_int(input.min_bp as usize),
        crate::sequtil::fmt_int(input.max_bp as usize),
        crate::recipe::fmt_ul(r.gel_ml),
        r.buffer.name()
    );
    out.push_str(&format!("\nAgarose powder: {} g ({:.1} %, resolves {}–{} bp)", crate::recipe::fmt_ul(r.agarose_g), r.percent, crate::sequtil::fmt_int(r.range_bp.0 as usize), crate::sequtil::fmt_int(r.range_bp.1 as usize)));
    out.push_str(&format!("\n{}: {} mL, diluted to {} mL with water (water {} mL)", r.buffer.stock_name(), crate::recipe::fmt_ul(r.stock_ml), crate::recipe::fmt_ul(r.gel_ml), crate::recipe::fmt_ul(r.water_ml)));
    out.push_str(&format!("\nEthidium bromide (10 mg/mL): {} µL (0.5 µg/mL final, add at 55 °C)", crate::recipe::fmt_ul(r.etbr_ul)));
    out.push_str(&format!("\n6× loading buffer: 0.2 volumes of each sample ({} µL per 10 µL sample)", crate::recipe::fmt_ul(10.0 * crate::recipe::LOADING_BUFFER_VOLUMES)));
    out.push_str(&format!(
        "\nRunning voltage: {}–{} V (1–5 V/cm between electrodes {} cm apart)",
        crate::recipe::fmt_ul(r.volts_low),
        crate::recipe::fmt_ul(r.volts_high),
        crate::recipe::fmt_ul(r.electrode_cm)
    ));
    for w in &r.warnings {
        let msg = match w {
            crate::recipe::GelWarning::NotCovered => format!("Warning: no single agarose percentage resolves both fragment sizes ({:.1} % resolves {}–{} bp).", r.percent, crate::sequtil::fmt_int(r.range_bp.0 as usize), crate::sequtil::fmt_int(r.range_bp.1 as usize)),
            crate::recipe::GelWarning::AboveRange => "Warning: fragments longer than about 60 kb need pulsed-field gel electrophoresis (PFGE).".to_string(),
            crate::recipe::GelWarning::BelowRange => "Warning: fragments shorter than about 100 bp are better resolved on polyacrylamide gels.".to_string(),
            crate::recipe::GelWarning::Fragile => format!("Warning: a {:.1} % agarose gel is fragile; pour it on a supporting 1 % agarose gel.", r.percent),
            crate::recipe::GelWarning::Borate => "Warning: borate in TBE inhibits ligation; use TAE to recover or ligate fragments.".to_string(),
        };
        out.push('\n');
        out.push_str(&msg);
    }
    Ok(out)
}

fn tool_oligo_calculator(args: Option<&Json>) -> Result<String, CallError> {
    let raw = arg_str(args, "sequence").ok_or_else(|| failed("Missing \"sequence\"."))?;
    let seq = crate::oligo::parse_oligo(raw).map_err(|e| failed(e))?;
    let r = crate::oligo::oligo_stats(&seq, arg_f64(args, "nmol").unwrap_or(25.0), arg_f64(args, "target_um").unwrap_or(100.0)).map_err(|e| failed(e))?;
    Ok(format!(
        "Length: {} nt\nG+C content: {:.1} %\nMolecular mass: {} Da\npmol per µg: {:.1}\nMass: {:.1} µg for {} nmol\nResuspension volume: {} µL for {} µM",
        r.length,
        r.gc_pct,
        crate::sequtil::fmt_int(r.mw.round() as usize),
        r.pmol_per_ug,
        r.mass_ug,
        crate::recipe::fmt_ul(arg_f64(args, "nmol").unwrap_or(25.0)),
        crate::recipe::fmt_ul(r.resuspend_ul),
        crate::recipe::fmt_ul(arg_f64(args, "target_um").unwrap_or(100.0))
    ))
}

fn tool_probe_tm(args: Option<&Json>) -> Result<String, CallError> {
    let raw = arg_str(args, "sequence").ok_or_else(|| failed("Missing \"sequence\"."))?;
    let seq = crate::probe::parse_probe(raw).map_err(|e| failed(e))?;
    let model = match arg_str(args, "model").map(|m| m.trim().to_ascii_lowercase()) {
        None => crate::probe::ProbeTmModel::Baldino,
        Some(m) if m == "baldino" || m == "bolton" || m == "bolton-mccarthy" => crate::probe::ProbeTmModel::Baldino,
        Some(m) if m == "guessmer" || m == "hall" => crate::probe::ProbeTmModel::Guessmer,
        Some(m) if m == "wallace" => crate::probe::ProbeTmModel::Wallace,
        Some(other) => return Err(failed(format!("Unknown probe Tm model {:?}; use baldino, guessmer or wallace.", other))),
    };
    let r = crate::probe::probe_tm(&seq, arg_f64(args, "na_m").unwrap_or(0.5), arg_f64(args, "mismatch_pct").unwrap_or(0.0), model).map_err(|e| failed(e))?;
    let mut out = format!(
        "Probe Tm: {:.1} °C ({})\nlength: {} nt\nG+C content: {:.1} %\nHybridize at: {:.1}–{:.1} °C (5–12 °C below Tm)\nWash at: {:.1} °C (5 °C below Tm)",
        r.tm,
        r.model.label(),
        r.length,
        r.gc_pct,
        r.hybridize_low,
        r.hybridize_high,
        r.wash
    );
    for w in &r.warnings {
        let msg = match w {
            crate::probe::ProbeWarning::BaldinoSalt => "The Bolton–McCarthy equation is stated for Na⁺ concentrations of 0.5 M or less.",
            crate::probe::ProbeWarning::GcRange => "The equation is stated for a G+C content between 30 % and 70 %.",
            crate::probe::ProbeWarning::GuessmerSalt => "The guessmer formula is stated for Na⁺ concentrations of 1.0 M or less.",
            crate::probe::ProbeWarning::WallaceLength => "The Wallace rule applies to perfect duplexes 15–20 nucleotides long.",
            crate::probe::ProbeWarning::WallaceMismatch => "The Wallace rule assumes a perfect duplex and makes no allowance for mismatches.",
            crate::probe::ProbeWarning::WallaceSalt => "The Wallace rule assumes high ionic strength (1 M NaCl or 6× SSC).",
        };
        out.push_str("\nWarning: ");
        out.push_str(msg);
    }
    Ok(out)
}

fn tool_medium_recipe(args: Option<&Json>) -> Result<String, CallError> {
    let query = arg_str(args, "medium").ok_or_else(|| failed("Missing \"medium\"."))?;
    let q = query.trim().to_ascii_lowercase().replace([' ', '_', '-'], "");
    let alias: Option<usize> = match q.as_str() {
        "lb" | "lbmedium" | "luria" | "luriabertani" => Some(0),
        "2xyt" | "2×yt" | "yt" | "2yt" => Some(1),
        "sob" => Some(2),
        "soc" => Some(3),
        "tb" | "terrific" | "terrificbroth" => Some(4),
        "nzcym" => Some(5),
        "nzym" => Some(6),
        "nzm" => Some(7),
        "m9" | "m9minimal" => Some(8),
        "gyt" => Some(9),
        _ => None,
    };
    let idx = alias
        .or_else(|| crate::media::MEDIA.iter().position(|m| m.name.to_ascii_lowercase().replace([' ', '×'], "").starts_with(&q)))
        .ok_or_else(|| failed(format!("Unknown medium {:?}; use LB, 2xyt, SOB, SOC, TB, NZCYM, NZYM, NZM, M9 or GYT.", query)))?;
    let agar = match arg_str(args, "agar").map(|a| a.trim().to_ascii_lowercase()) {
        None => crate::media::Agar::None,
        Some(a) if a == "none" || a.is_empty() => crate::media::Agar::None,
        Some(a) if a == "plates" || a == "plate" => crate::media::Agar::Plates,
        Some(a) if a == "top" || a == "topagar" || a == "topagarose" => crate::media::Agar::Top,
        Some(other) => return Err(failed(format!("Unknown agar choice {:?}; use none, plates or top.", other))),
    };
    let volume_ml = arg_f64(args, "volume_ml").unwrap_or(1000.0);
    let rows = crate::media::medium_recipe(idx, volume_ml, agar).map_err(|e| failed(e))?;
    let mut out = format!("{} — {} mL{}", crate::media::MEDIA[idx].name, crate::recipe::fmt_ul(volume_ml), if agar == crate::media::Agar::None { String::new() } else { format!(", {}", agar.label()) });
    out.push_str("\nComponent\tAmount");
    for r in &rows {
        out.push_str(&format!("\n{}\t{} {}", r.name, crate::recipe::fmt_ul(r.amount), r.unit));
    }
    Ok(out)
}

// ---------------------------------------------------------------------------
// stdio entry point
// ---------------------------------------------------------------------------

/// Run the MCP server on stdin/stdout until the client closes the pipe. Returns the exit code.
pub fn serve_stdio() -> i32 {
    // Same default Tm model as the app: whatever the user saved in Settings → Primer Tm.
    let st = crate::settings::load();
    if let Some(m) = crate::sequtil::TmModel::from_code(&st.tm_model) {
        crate::sequtil::set_tm_model(m);
    }
    let mut server = McpServer::new();
    let stdin = std::io::stdin();
    let stdout = std::io::stdout();
    let mut out = stdout.lock();
    let res = server.serve(stdin.lock(), &mut out);
    match res {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("genecraft mcp: {}", e);
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(id: u32, method: &str, params: &str) -> String {
        if params.is_empty() {
            format!("{{\"jsonrpc\":\"2.0\",\"id\":{},\"method\":\"{}\"}}", id, method)
        } else {
            format!("{{\"jsonrpc\":\"2.0\",\"id\":{},\"method\":\"{}\",\"params\":{}}}", id, method, params)
        }
    }

    fn call(server: &mut McpServer, id: u32, name: &str, args: &str) -> Json {
        let line = request(id, "tools/call", &format!("{{\"name\":\"{}\",\"arguments\":{}}}", name, args));
        let resp = server.handle_line(&line).expect("a response");
        parse_json(&resp).expect("valid JSON response")
    }

    fn text_of(resp: &Json) -> String {
        resp.get("result").and_then(|r| r.get("content")).and_then(|c| c.as_arr()).and_then(|a| a.first()).and_then(|c| c.get("text")).and_then(|t| t.as_str()).unwrap_or("").to_string()
    }

    fn is_error(resp: &Json) -> bool {
        resp.get("result").and_then(|r| r.get("isError")).and_then(|b| b.as_bool()).unwrap_or(false)
    }

    fn tmp_file(tag: &str, content: &str) -> std::path::PathBuf {
        let mut p = std::env::temp_dir();
        p.push(format!("genecraft_mcp_{}_{}.gb", std::process::id(), tag));
        std::fs::write(&p, content).unwrap();
        p
    }

    #[test]
    fn initialize_tools_list_ping_and_protocol_errors() {
        let mut s = McpServer::new();
        // initialize echoes a supported protocol version and names the server
        let resp = s.handle_line(&request(1, "initialize", "{\"protocolVersion\":\"2024-11-05\",\"capabilities\":{},\"clientInfo\":{\"name\":\"test\",\"version\":\"1\"}}")).unwrap();
        let v = parse_json(&resp).unwrap();
        assert_eq!(v.get("jsonrpc").and_then(|x| x.as_str()), Some("2.0"));
        assert_eq!(v.get("id").and_then(|x| x.as_u64()), Some(1));
        assert_eq!(v.get("result").and_then(|r| r.get("protocolVersion")).and_then(|x| x.as_str()), Some("2024-11-05"));
        assert_eq!(v.get("result").and_then(|r| r.get("serverInfo")).and_then(|i| i.get("name")).and_then(|x| x.as_str()), Some("genecraft"));
        assert_eq!(v.get("result").and_then(|r| r.get("serverInfo")).and_then(|i| i.get("version")).and_then(|x| x.as_str()), Some(env!("CARGO_PKG_VERSION")));
        assert!(v.get("result").and_then(|r| r.get("capabilities")).and_then(|c| c.get("tools")).is_some());
        // an unknown requested version falls back to the newest supported one
        let resp = s.handle_line(&request(2, "initialize", "{\"protocolVersion\":\"1999-01-01\"}")).unwrap();
        assert_eq!(parse_json(&resp).unwrap().get("result").and_then(|r| r.get("protocolVersion")).and_then(|x| x.as_str()), Some(PROTOCOL_VERSIONS[0]));
        // notifications get no answer
        assert_eq!(s.handle_line("{\"jsonrpc\":\"2.0\",\"method\":\"notifications/initialized\"}"), None);
        // ping
        let resp = s.handle_line(&request(3, "ping", "")).unwrap();
        assert!(parse_json(&resp).unwrap().get("result").is_some());
        // tools/list: every tool has a name, a description and an object input schema
        let resp = s.handle_line(&request(4, "tools/list", "")).unwrap();
        let v = parse_json(&resp).unwrap();
        let tools = v.get("result").and_then(|r| r.get("tools")).and_then(|t| t.as_arr()).expect("tools array");
        assert_eq!(tools.len(), tool_defs().len());
        let names: Vec<&str> = tools.iter().filter_map(|t| t.get("name").and_then(|n| n.as_str())).collect();
        for want in ["open_file", "list_documents", "get_sequence", "get_features", "get_primers", "detect_common_features", "find_orfs", "restriction_sites", "pcr", "primer_tm", "reverse_translate", "pcr_master_mix", "ligation_setup", "agarose_gel", "oligo_calculator", "probe_tm", "medium_recipe"] {
            assert!(names.contains(&want), "missing tool {} in {:?}", want, names);
        }
        for t in tools {
            assert!(t.get("description").and_then(|d| d.as_str()).map(|d| !d.is_empty()).unwrap_or(false));
            assert_eq!(t.get("inputSchema").and_then(|s| s.get("type")).and_then(|x| x.as_str()), Some("object"));
        }
        // unknown method -> -32601, bad JSON -> -32700 with a null id, unknown tool -> -32602
        let v = parse_json(&s.handle_line(&request(5, "no/such/method", "")).unwrap()).unwrap();
        assert_eq!(v.get("error").and_then(|e| e.get("code")).and_then(|c| c.as_i64()), Some(-32601));
        let v = parse_json(&s.handle_line("{not json").unwrap()).unwrap();
        assert_eq!(v.get("id"), Some(&Json::Null));
        assert_eq!(v.get("error").and_then(|e| e.get("code")).and_then(|c| c.as_i64()), Some(-32700));
        let v = parse_json(&s.handle_line(&request(6, "tools/call", "{\"name\":\"nope\",\"arguments\":{}}")).unwrap()).unwrap();
        assert_eq!(v.get("error").and_then(|e| e.get("code")).and_then(|c| c.as_i64()), Some(-32602));
    }

    #[test]
    fn document_tools_open_query_and_close() {
        let mut srv = McpServer::new();
        // no document yet: tool errors are reported as isError results
        let r = call(&mut srv, 1, "get_sequence", "{}");
        assert!(is_error(&r));
        assert!(text_of(&r).contains("No document is open"));
        // open the pBAD30 fixture written as GenBank
        let doc = crate::test_fixtures::pbad30();
        let path = tmp_file("pbad30", &crate::io_seq::write_genbank(&doc));
        let r = call(&mut srv, 2, "open_file", &format!("{{\"path\":{}}}", to_json(&s(path.to_string_lossy().as_ref()))));
        let t = text_of(&r);
        assert!(!is_error(&r), "{}", t);
        assert!(t.contains("Opened document 1") && t.contains("4,923 bp") && t.contains("circular"), "{}", t);
        // sequence: whole and a 1-based range
        let r = call(&mut srv, 3, "get_sequence", "{}");
        assert_eq!(text_of(&r).len(), 4923);
        let r = call(&mut srv, 4, "get_sequence", "{\"start\":1,\"end\":12}");
        assert_eq!(text_of(&r), String::from_utf8_lossy(&doc.seq[..12]).to_string());
        let r = call(&mut srv, 5, "get_sequence", "{\"start\":0}");
        assert!(is_error(&r));
        // features and primers
        let t = text_of(&call(&mut srv, 6, "get_features", "{}"));
        assert!(t.contains("araC\tCDS") && t.contains("+") && t.contains("-"), "{}", t);
        assert_eq!(t.lines().count(), 1 + doc.features.len(), "{}", t);
        assert_eq!(text_of(&call(&mut srv, 7, "get_primers", "{}")), "No primers annotated.");
        // detect common features finds the built-in entries on the annotated plasmid
        let t = text_of(&call(&mut srv, 8, "detect_common_features", "{}"));
        assert!(t.contains("araC") && t.contains("P15A ori"), "{}", t);
        // restriction sites for EcoRI: one site, 1-based
        let t = text_of(&call(&mut srv, 9, "restriction_sites", "{\"enzyme\":\"EcoRI\"}"));
        assert!(t.contains("recognizes GAATTC and cuts 1 time"), "{}", t);
        let r = call(&mut srv, 10, "restriction_sites", "{\"enzyme\":\"nopeI\"}");
        assert!(is_error(&r) && text_of(&r).contains("Unknown enzyme"));
        // ORFs on both strands
        let t = text_of(&call(&mut srv, 11, "find_orfs", "{\"min_aa\":100}"));
        assert!(t.lines().next().unwrap().starts_with("start\tend\tstrand"), "{}", t);
        assert!(t.lines().count() > 1, "{}", t);
        // PCR with a forward primer at the start and a reverse primer 1 kb in
        let fwd = String::from_utf8_lossy(&doc.seq[..20]).to_string();
        let rev = String::from_utf8_lossy(&crate::sequtil::revcomp(&doc.seq[1000..1020])).to_string();
        let r = call(&mut srv, 12, "pcr", &format!("{{\"forward\":{},\"reverse\":{},\"include_product\":true}}", to_json(&s(&fwd)), to_json(&s(&rev))));
        let t = text_of(&r);
        assert!(!is_error(&r), "{}", t);
        assert!(t.contains("Product: 1020 bp"), "{}", t);
        assert!(t.contains("Product sequence:") && t.contains(&fwd), "{}", t);
        // list / close
        let t = text_of(&call(&mut srv, 13, "list_documents", "{}"));
        assert!(t.contains("1: ") && t.contains("4,923 bp") && t.contains("[active]"), "{}", t);
        let t = text_of(&call(&mut srv, 14, "close_document", "{}"));
        assert!(t.contains("Closed document 1"), "{}", t);
        assert_eq!(text_of(&call(&mut srv, 15, "list_documents", "{}")), "No documents are open.");
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn analysis_and_bench_calculator_tools() {
        let mut s = McpServer::new();
        // primer_tm: 20-mer 50 % GC with the default SantaLucia model and the GC formula
        let t = text_of(&call(&mut s, 1, "primer_tm", "{\"sequence\":\"ACGTACGTACGTACGTACGT\"}"));
        assert!(t.contains("Tm: ") && t.contains("50.0 %") && t.contains("santalucia"), "{}", t);
        let t = text_of(&call(&mut s, 2, "primer_tm", "{\"sequence\":\"ACGTACGTACGTACGTACGT\",\"model\":\"gc\"}"));
        // 81.5 + 16.6·log10(0.05) + 0.41·50 − 675/20 = 46.65 °C
        assert!(t.contains("46.7 °C"), "{}", t);
        assert!(is_error(&call(&mut s, 3, "primer_tm", "{\"sequence\":\"ACGT\",\"model\":\"nope\"}")));
        // reverse_translate araC peptide start
        let t = text_of(&call(&mut s, 4, "reverse_translate", "{\"protein\":\"MAEAQNDPL\"}"));
        assert!(t.contains("9 amino acids → 27 bp") && t.contains("DNA:\nATG"), "{}", t);
        // PCR master mix 25 µL × 1 + 10 % overage → 18.75 µL water per reaction
        let t = text_of(&call(&mut s, 5, "pcr_master_mix", "{}"));
        assert!(t.contains("10× PCR buffer\t2.5\t2.8") && t.contains("Nuclease-free water\t18.75"), "{}", t);
        assert!(t.contains("Pipette 24 µL of the master mix into each tube, then add 1 µL of template DNA."), "{}", t);
        assert!(is_error(&call(&mut s, 6, "pcr_master_mix", "{\"volume_ul\":5}")));
        // ligation: 50 ng of a 4923 bp vector + 140 bp insert at 3:1 → 4.27 ng insert, 0.085 µL
        let t = text_of(&call(&mut s, 7, "ligation_setup", "{\"vector_bp\":4923,\"insert_bp\":140}"));
        assert!(t.contains("4.27 ng") && t.contains("0.085") && t.contains("0.0154 pmol") && t.contains("dilute the insert stock to about 4.3 ng/µL"), "{}", t);
        // agarose gel 500–3000 bp, 50 mL TAE → 0.9 %, 0.45 g, 1 mL 50× TAE, 49 mL water, 2.5 µL EtBr, 20–100 V
        let t = text_of(&call(&mut s, 8, "agarose_gel", "{\"min_bp\":500,\"max_bp\":3000}"));
        assert!(t.contains("Agarose powder: 0.45 g (0.9 %") && t.contains("50× TAE stock: 1 mL") && t.contains("Ethidium bromide (10 mg/mL): 2.5 µL") && t.contains("20–100 V"), "{}", t);
        let t = text_of(&call(&mut s, 9, "agarose_gel", "{\"min_bp\":500,\"max_bp\":3000,\"buffer\":\"tbe\"}"));
        assert!(t.contains("5× TBE stock: 5 mL") && t.contains("Warning: borate in TBE"), "{}", t);
        // oligo calculator: 20-mer ACGT×5, 25 nmol, 100 µM → 6179 Da, 250 µL
        let t = text_of(&call(&mut s, 10, "oligo_calculator", "{\"sequence\":\"ACGTACGTACGTACGTACGT\"}"));
        assert!(t.contains("Molecular mass: 6,179 Da") && t.contains("Resuspension volume: 250 µL") && t.contains("pmol per µg: 161.8"), "{}", t);
        // probe Tm: 20-mer at 0.5 M Na⁺ Baldino → 63.3 °C, hybridize 51.3–58.3 °C, wash 58.3 °C
        let t = text_of(&call(&mut s, 11, "probe_tm", "{\"sequence\":\"ACGTACGTACGTACGTACGT\"}"));
        assert!(t.contains("63.3 °C") && t.contains("51.3–58.3 °C") && t.contains("58.3 °C"), "{}", t);
        let t = text_of(&call(&mut s, 12, "probe_tm", "{\"sequence\":\"ACGTACGTACGTACGTACGT\",\"model\":\"wallace\"}"));
        assert!(t.contains("60.0 °C") && t.contains("Warning: The Wallace rule assumes high ionic strength"), "{}", t);
        // medium recipe: 500 mL LB → 5 g tryptone; SOC with plates adds agar
        let t = text_of(&call(&mut s, 13, "medium_recipe", "{\"medium\":\"LB\",\"volume_ml\":500}"));
        assert!(t.contains("LB medium — 500 mL") && t.contains("Tryptone\t5 g") && t.contains("NaCl\t5 g"), "{}", t);
        let t = text_of(&call(&mut s, 14, "medium_recipe", "{\"medium\":\"SOC\",\"volume_ml\":100,\"agar\":\"plates\"}"));
        assert!(t.contains("Glucose (1 M)\t2 mL") && t.contains("Agar (plates)\t1.5 g"), "{}", t);
        assert!(is_error(&call(&mut s, 15, "medium_recipe", "{\"medium\":\"PDA\"}")));
    }

    #[test]
    fn serve_answers_one_line_per_request_and_skips_notifications() {
        let mut s = McpServer::new();
        let input = format!(
            "{}\n{}\n{}\n{}\n",
            request(1, "initialize", "{\"protocolVersion\":\"2025-03-26\"}"),
            "{\"jsonrpc\":\"2.0\",\"method\":\"notifications/initialized\"}",
            request(2, "tools/list", ""),
            request(3, "ping", "")
        );
        let mut out: Vec<u8> = Vec::new();
        s.serve(std::io::Cursor::new(input.into_bytes()), &mut out).unwrap();
        let text = String::from_utf8(out).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 3, "one response per request, none for the notification: {:?}", lines);
        for l in &lines {
            assert!(parse_json(l).is_ok(), "each line is JSON: {}", l);
        }
        assert_eq!(parse_json(lines[0]).unwrap().get("id").and_then(|x| x.as_u64()), Some(1));
        assert_eq!(parse_json(lines[1]).unwrap().get("result").and_then(|r| r.get("tools")).and_then(|t| t.as_arr()).map(|a| a.len()), Some(tool_defs().len()));
    }
}
