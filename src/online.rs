//! Online tools: NCBI BLAST searches (nucleotide and protein), SWISS-MODEL homology-modelling
//! hand-off and sequence downloads from NCBI / UniProt.
//!
//! All network access goes through `curl` (the same external helper the self-upgrade uses), so
//! the application needs no TLS library. Everything that can be done without a network is a
//! pure function — URL builders, the NCBI BLAST URL-API response parsers (put response, search
//! status, XML report), report formatting — and is covered by unit tests with canned NCBI
//! responses passed through a mock [`Runner`].

use crate::upgrade::{describe_curl_error, Runner};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// NCBI BLAST URL API endpoint (`CMD=Put|Get|Delete`).
pub const BLAST_CGI: &str = "https://blast.ncbi.nlm.nih.gov/Blast.cgi";
/// SWISS-MODEL interactive modelling page.
pub const SWISS_MODEL_INTERACTIVE: &str = "https://swissmodel.expasy.org/interactive";
/// UniProt BLAST page.
pub const UNIPROT_BLAST: &str = "https://www.uniprot.org/blast";
/// AlphaFold Protein Structure Database.
pub const ALPHAFOLD_DB: &str = "https://alphafold.ebi.ac.uk/";
/// NCBI E-utilities `efetch` endpoint.
pub const EFETCH_CGI: &str = "https://eutils.ncbi.nlm.nih.gov/entrez/eutils/efetch.fcgi";
/// UniProt REST API (FASTA entries).
pub const UNIPROT_REST: &str = "https://rest.uniprot.org/uniprotkb/";

// ---------------------------------------------------------------------
// BLAST programs and databases
// ---------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QueryKind {
    Nucleotide,
    Protein,
}

impl QueryKind {
    pub fn unit(self) -> &'static str {
        match self {
            QueryKind::Nucleotide => "nt",
            QueryKind::Protein => "aa",
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct BlastProgram {
    pub code: &'static str,
    /// What is searched, as an English key for the translator.
    pub description: &'static str,
    pub query: QueryKind,
    /// Whether the searched database holds proteins (blastp, blastx) or nucleotides.
    pub protein_db: bool,
    pub default_db: &'static str,
}

/// The BLAST programs offered in the dialog (nucleotide queries first, then protein queries).
pub const PROGRAMS: &[BlastProgram] = &[
    BlastProgram {
        code: "megablast",
        description: "nucleotide → nucleotide, closely related sequences (fast)",
        query: QueryKind::Nucleotide,
        protein_db: false,
        default_db: "core_nt",
    },
    BlastProgram {
        code: "blastn",
        description: "nucleotide → nucleotide, more dissimilar sequences",
        query: QueryKind::Nucleotide,
        protein_db: false,
        default_db: "core_nt",
    },
    BlastProgram {
        code: "blastx",
        description: "translated nucleotide → protein",
        query: QueryKind::Nucleotide,
        protein_db: true,
        default_db: "nr",
    },
    BlastProgram {
        code: "blastp",
        description: "protein → protein",
        query: QueryKind::Protein,
        protein_db: true,
        default_db: "nr",
    },
    BlastProgram {
        code: "tblastn",
        description: "protein → translated nucleotide",
        query: QueryKind::Protein,
        protein_db: false,
        default_db: "core_nt",
    },
    BlastProgram {
        code: "tblastx",
        description: "translated nucleotide → translated nucleotide",
        query: QueryKind::Nucleotide,
        protein_db: false,
        default_db: "core_nt",
    },
];

#[derive(Clone, Copy, Debug)]
pub struct BlastDb {
    pub code: &'static str,
    /// One-line description (English key for the translator).
    pub description: &'static str,
    pub protein: bool,
}

/// Databases offered for each kind of BLAST search.
pub const DATABASES: &[BlastDb] = &[
    BlastDb { code: "core_nt", description: "standard nucleotide collection (core)", protein: false },
    BlastDb { code: "nt", description: "all GenBank + EMBL + DDBJ + PDB nucleotide sequences", protein: false },
    BlastDb { code: "nr", description: "non-redundant protein sequences", protein: true },
    BlastDb { code: "refseq_protein", description: "NCBI Reference Proteins (RefSeq)", protein: true },
    BlastDb { code: "swissprot", description: "UniProtKB/Swiss-Prot curated protein sequences", protein: true },
    BlastDb { code: "pdb", description: "Protein Data Bank 3-D structures", protein: true },
];

/// Index of the database with this code (falls back to the first database of the right kind).
pub fn db_index(code: &str, protein: bool) -> usize {
    DATABASES
        .iter()
        .position(|d| d.code == code && d.protein == protein)
        .or_else(|| DATABASES.iter().position(|d| d.protein == protein))
        .unwrap_or(0)
}

/// Index of the program with this code (0 when unknown).
pub fn program_index(code: &str) -> usize {
    PROGRAMS.iter().position(|p| p.code == code).unwrap_or(0)
}

// ---------------------------------------------------------------------
// URL builders
// ---------------------------------------------------------------------

/// Percent-encode a query-string component (everything except unreserved characters).
pub fn encode_component(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for &b in s.as_bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            b' ' => out.push_str("%20"),
            _ => out.push_str(&format!("%{:02X}", b)),
        }
    }
    out
}

/// The NCBI BLAST web form with the program and database selected (no query).
pub fn browser_form_url(program: &str, database: &str) -> String {
    format!(
        "{}?PROGRAM={}&DATABASE={}&PAGE_TYPE=BlastSearch&LINK_LOC=blasthome",
        BLAST_CGI,
        encode_component(program),
        encode_component(database)
    )
}

/// The NCBI BLAST web form with the program, database and query filled in.
pub fn browser_search_url(program: &str, database: &str, query: &str) -> String {
    format!("{}&QUERY={}", browser_form_url(program, database), encode_component(query))
}

/// URL polled for the status of a submitted search (`Status=READY|WAITING|FAILED|UNKNOWN`).
pub fn status_url(rid: &str) -> String {
    format!("{}?CMD=Get&FORMAT_OBJECT=SearchInfo&RID={}", BLAST_CGI, encode_component(rid))
}

/// URL of the XML report of a finished search.
pub fn result_xml_url(rid: &str) -> String {
    format!("{}?CMD=Get&FORMAT_TYPE=XML&RID={}", BLAST_CGI, encode_component(rid))
}

/// URL that asks NCBI to forget a search (used when the user cancels).
pub fn delete_url(rid: &str) -> String {
    format!("{}?CMD=Delete&RID={}", BLAST_CGI, encode_component(rid))
}

/// NCBI `efetch` URL returning a GenBank record (nucleotide) or FASTA (protein).
pub fn efetch_url(accession: &str, protein: bool) -> String {
    if protein {
        format!("{}?db=protein&id={}&rettype=fasta&retmode=text&tool=genecraft", EFETCH_CGI, encode_component(accession))
    } else {
        format!("{}?db=nuccore&id={}&rettype=gb&retmode=text&tool=genecraft", EFETCH_CGI, encode_component(accession))
    }
}

/// UniProt REST URL for the FASTA entry of an accession.
pub fn uniprot_fasta_url(accession: &str) -> String {
    format!("{}{}.fasta", UNIPROT_REST, encode_component(accession))
}

// ---------------------------------------------------------------------
// NCBI BLAST URL API responses
// ---------------------------------------------------------------------

/// A submitted BLAST search: its request id and NCBI's estimated seconds until it is done.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BlastTicket {
    pub rid: String,
    pub rtoe: u64,
}

/// Find an HTML error message in a BLAST page, e.g.
/// `<li class="error"><p class="error">Message ID#7 Error: Unrecognized program name: …`.
fn html_error_message(text: &str) -> Option<String> {
    for marker in ["class=\"error\"", "class='error'"] {
        let mut search_from = 0;
        while let Some(rel) = text[search_from..].find(marker) {
            let i = search_from + rel;
            search_from = i + marker.len();
            let rest = &text[i + marker.len()..];
            let Some(gt) = rest.find('>') else { continue };
            let mut t = rest[gt + 1..].trim_start();
            // the message sits inside a nested tag such as <p class="error">…</p>
            while t.starts_with('<') {
                match t.find('>') {
                    Some(j) => t = t[j + 1..].trim_start(),
                    None => break,
                }
            }
            let end = t.find('<').unwrap_or(t.len().min(300));
            let msg = t[..end].split_whitespace().collect::<Vec<_>>().join(" ");
            if !msg.is_empty() {
                return Some(msg);
            }
        }
    }
    None
}

/// Read the `RID` and `RTOE` values from the `QBlastInfoBegin … QBlastInfoEnd` block of a
/// `CMD=Put` response.
pub fn parse_put_response(text: &str) -> Result<BlastTicket, String> {
    if let Some(i) = text.find("QBlastInfoBegin") {
        let rest = &text[i + "QBlastInfoBegin".len()..];
        let block = match rest.find("QBlastInfoEnd") {
            Some(j) => &rest[..j],
            None => rest,
        };
        let mut rid: Option<String> = None;
        let mut rtoe: u64 = 0;
        for line in block.lines() {
            if let Some((k, v)) = line.split_once('=') {
                let k = k.trim();
                let v = v.trim();
                if k.eq_ignore_ascii_case("RID") && !v.is_empty() {
                    rid = Some(v.to_string());
                } else if k.eq_ignore_ascii_case("RTOE") {
                    rtoe = v.parse().unwrap_or(0);
                }
            }
        }
        if let Some(rid) = rid {
            return Ok(BlastTicket { rid, rtoe });
        }
    }
    if let Some(msg) = html_error_message(text) {
        return Err(format!("NCBI BLAST refused the search: {}", msg));
    }
    Err("NCBI BLAST did not return a request id.".to_string())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BlastState {
    Waiting,
    Ready,
    Failed,
    Unknown,
}

/// Read `Status=…` from a `FORMAT_OBJECT=SearchInfo` response.
pub fn parse_search_info(text: &str) -> BlastState {
    let low = text.to_ascii_lowercase();
    if low.contains("status=ready") {
        BlastState::Ready
    } else if low.contains("status=waiting") {
        BlastState::Waiting
    } else if low.contains("status=failed") {
        BlastState::Failed
    } else {
        BlastState::Unknown
    }
}

/// One BLAST hit (the best-scoring HSP of the hit is kept for the alignment).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BlastHit {
    pub num: usize,
    pub accession: String,
    pub id: String,
    pub definition: String,
    pub length: usize,
    pub evalue: f64,
    pub bit_score: f64,
    pub identity: usize,
    pub positives: usize,
    pub gaps: usize,
    pub align_len: usize,
    pub query_from: usize,
    pub query_to: usize,
    pub hit_from: usize,
    pub hit_to: usize,
    pub qseq: String,
    pub hseq: String,
    pub midline: String,
    /// Number of HSPs the hit has (the fields above describe the best one).
    pub hsp_count: usize,
}

impl BlastHit {
    /// Percent identity over the alignment.
    pub fn identity_pct(&self) -> f64 {
        if self.align_len == 0 {
            0.0
        } else {
            self.identity as f64 * 100.0 / self.align_len as f64
        }
    }
    /// Share of the query covered by the alignment, in percent.
    pub fn query_cover_pct(&self, query_len: usize) -> f64 {
        if query_len == 0 || self.query_to < self.query_from {
            return 0.0;
        }
        ((self.query_to - self.query_from + 1) as f64 * 100.0 / query_len as f64).min(100.0)
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct BlastReport {
    pub program: String,
    pub database: String,
    pub query_len: usize,
    pub hits: Vec<BlastHit>,
    /// Message from NCBI (for example "No hits found").
    pub message: String,
}

#[derive(Default)]
struct HspDraft {
    evalue: f64,
    bit_score: f64,
    identity: usize,
    positives: usize,
    gaps: usize,
    align_len: usize,
    query_from: usize,
    query_to: usize,
    hit_from: usize,
    hit_to: usize,
    qseq: String,
    hseq: String,
    midline: String,
}

fn text_decode(e: &quick_xml::events::BytesText) -> String {
    let raw = e.decode().map(|c| c.into_owned()).unwrap_or_default();
    quick_xml::escape::unescape(&raw).map(|c| c.into_owned()).unwrap_or(raw)
}

fn compact(s: &str) -> String {
    s.chars().filter(|c| !c.is_whitespace()).collect()
}

fn apply_hsp(hit: &mut BlastHit, d: HspDraft) {
    hit.hsp_count += 1;
    // keep the best-scoring HSP for the alignment shown in the dialog
    if hit.hsp_count == 1 || d.bit_score > hit.bit_score {
        hit.evalue = d.evalue;
        hit.bit_score = d.bit_score;
        hit.identity = d.identity;
        hit.positives = d.positives;
        hit.gaps = d.gaps;
        hit.align_len = d.align_len;
        hit.query_from = d.query_from;
        hit.query_to = d.query_to;
        hit.hit_from = d.hit_from;
        hit.hit_to = d.hit_to;
        hit.qseq = d.qseq;
        hit.hseq = d.hseq;
        hit.midline = d.midline;
    }
}

/// Parse the XML report (`FORMAT_TYPE=XML`) of a finished NCBI BLAST search.
pub fn parse_blast_xml(xml: &str) -> Result<BlastReport, String> {
    use quick_xml::events::Event;
    use quick_xml::Reader;

    if !xml.contains("<BlastOutput") {
        return Err("The response is not a BLAST XML report (the search may still be running).".to_string());
    }
    let mut reader = Reader::from_str(xml);
    let mut stack: Vec<(String, String)> = Vec::new();
    let mut report = BlastReport::default();
    let mut hits: Vec<BlastHit> = Vec::new();
    let mut hit: Option<BlastHit> = None;
    let mut hsp: Option<HspDraft> = None;
    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) => {
                let name = String::from_utf8_lossy(e.name().as_ref()).to_string();
                match name.as_str() {
                    "Hit" => hit = Some(BlastHit::default()),
                    "Hsp" => hsp = Some(HspDraft::default()),
                    _ => {}
                }
                stack.push((name, String::new()));
            }
            Ok(Event::Text(t)) => {
                if let Some((_, buf)) = stack.last_mut() {
                    buf.push_str(&text_decode(&t));
                }
            }
            Ok(Event::CData(c)) => {
                if let Some((_, buf)) = stack.last_mut() {
                    buf.push_str(&String::from_utf8_lossy(c.as_ref()));
                }
            }
            Ok(Event::GeneralRef(r)) => {
                if let Some((_, buf)) = stack.last_mut() {
                    let name = String::from_utf8_lossy(r.as_ref()).to_string();
                    if name.starts_with('#') {
                        if let Ok(c) = r.xml10_content() {
                            buf.push_str(&c);
                        }
                    } else if let Some(c) = quick_xml::escape::resolve_xml_entity(&name) {
                        buf.push_str(c);
                    }
                }
            }
            Ok(Event::End(_)) => {
                let Some((name, raw)) = stack.pop() else { continue };
                let text = raw.trim().to_string();
                match name.as_str() {
                    "Hit" => {
                        if let Some(h) = hit.take() {
                            hits.push(h);
                        }
                    }
                    "Hsp" => {
                        if let (Some(h), Some(d)) = (hit.as_mut(), hsp.take()) {
                            apply_hsp(h, d);
                        }
                    }
                    "BlastOutput_program" => report.program = text,
                    "BlastOutput_db" => report.database = text,
                    "BlastOutput_query-len" => report.query_len = text.parse().unwrap_or(0),
                    "Iteration_query-len" => {
                        if report.query_len == 0 {
                            report.query_len = text.parse().unwrap_or(0);
                        }
                    }
                    "Iteration_message" | "BlastOutput_message_text" => {
                        if report.message.is_empty() && !text.is_empty() {
                            report.message = text;
                        }
                    }
                    _ => {
                        if let Some(d) = hsp.as_mut() {
                            match name.as_str() {
                                "Hsp_evalue" => d.evalue = text.parse().unwrap_or(0.0),
                                "Hsp_bit-score" => d.bit_score = text.parse().unwrap_or(0.0),
                                "Hsp_identity" => d.identity = text.parse().unwrap_or(0),
                                "Hsp_positive" => d.positives = text.parse().unwrap_or(0),
                                "Hsp_gaps" => d.gaps = text.parse().unwrap_or(0),
                                "Hsp_align-len" => d.align_len = text.parse().unwrap_or(0),
                                "Hsp_query-from" => d.query_from = text.parse().unwrap_or(0),
                                "Hsp_query-to" => d.query_to = text.parse().unwrap_or(0),
                                "Hsp_hit-from" => d.hit_from = text.parse().unwrap_or(0),
                                "Hsp_hit-to" => d.hit_to = text.parse().unwrap_or(0),
                                "Hsp_qseq" => d.qseq = compact(&text).to_ascii_uppercase(),
                                "Hsp_hseq" => d.hseq = compact(&text).to_ascii_uppercase(),
                                // The midline is positional: its blanks mark mismatches, so it
                                // must not be trimmed or compacted (only XML line breaks go).
                                "Hsp_midline" => d.midline = raw.trim_matches(|c| c == '\r' || c == '\n').to_string(),
                                _ => {}
                            }
                        } else if let Some(h) = hit.as_mut() {
                            match name.as_str() {
                                "Hit_num" => h.num = text.parse().unwrap_or(0),
                                "Hit_id" => h.id = text,
                                "Hit_def" => h.definition = text,
                                "Hit_accession" => h.accession = text,
                                "Hit_len" => h.length = text.parse().unwrap_or(0),
                                _ => {}
                            }
                        }
                    }
                }
            }
            Ok(Event::Eof) => break,
            Err(e) => return Err(format!("Could not read the BLAST XML report: {}", e)),
            _ => {}
        }
    }
    report.hits = hits;
    Ok(report)
}

// ---------------------------------------------------------------------
// Formatting
// ---------------------------------------------------------------------

/// Compact e-value like `1.2e-30`, `0.004`, `0.0`.
pub fn format_evalue(e: f64) -> String {
    if e == 0.0 {
        return "0.0".to_string();
    }
    if e >= 0.01 {
        return format!("{:.2}", e);
    }
    let exp = e.abs().log10().floor() as i32;
    let mant = e / 10f64.powi(exp);
    format!("{:.1}e{}", mant, exp)
}

/// Plain-text alignment block for a hit, lines wrapped at 60 columns. Every column of the query
/// and subject is printed: the midline (and whichever strand is shorter) is padded with blanks,
/// never used to truncate the others, so mismatches shown as blanks stay visible.
pub fn format_alignment(hit: &BlastHit, width: usize) -> String {
    let width = width.max(10);
    let q = hit.qseq.as_bytes();
    let h = hit.hseq.as_bytes();
    let m = hit.midline.as_bytes();
    let n = q.len().max(h.len()).max(m.len());
    if n == 0 {
        return String::new();
    }
    let row = |r: &[u8], a: usize, b: usize| -> String {
        let lo = a.min(r.len());
        let hi = b.min(r.len());
        let mut line = String::from_utf8_lossy(&r[lo..hi]).to_string();
        for _ in line.len()..(b - a) {
            line.push(' ');
        }
        line
    };
    let mut out = String::new();
    let mut i = 0;
    while i < n {
        let j = (i + width).min(n);
        out.push_str(&format!("Query  {}\n", row(q, i, j)));
        out.push_str(&format!("       {}\n", row(m, i, j)));
        out.push_str(&format!("Sbjct  {}\n\n", row(h, i, j)));
        i = j;
    }
    out
}

/// Plain-text summary of a BLAST report (for "Copy results").
pub fn format_report_text(r: &BlastReport) -> String {
    let mut out = String::new();
    out.push_str(&format!("NCBI BLAST: {} vs {}\n", if r.program.is_empty() { "?" } else { &r.program }, if r.database.is_empty() { "?" } else { &r.database }));
    out.push_str(&format!("Query length: {} · {} hit(s)\n", r.query_len, r.hits.len()));
    if !r.message.is_empty() {
        out.push_str(&format!("{}\n", r.message));
    }
    for (i, h) in r.hits.iter().enumerate() {
        out.push_str(&format!(
            "\n#{}  {}  {}\n",
            if h.num > 0 { h.num } else { i + 1 },
            h.accession,
            h.definition
        ));
        out.push_str(&format!(
            "    E-value {} · bit score {:.1} · {}/{} identities ({:.0} %) · {} gaps · alignment {} · subject length {}\n",
            format_evalue(h.evalue),
            h.bit_score,
            h.identity,
            h.align_len,
            h.identity_pct(),
            h.gaps,
            h.align_len,
            h.length
        ));
        out.push_str(&format!("    Query {}-{}, Subject {}-{}\n", h.query_from, h.query_to, h.hit_from, h.hit_to));
        out.push_str(&format_alignment(h, 60));
    }
    out
}

// ---------------------------------------------------------------------
// Running requests through curl
// ---------------------------------------------------------------------

/// User-Agent sent with every request (NCBI asks clients to identify themselves).
pub fn user_agent() -> String {
    format!("GeneCraft/{}", crate::upgrade::current_version())
}

fn curl_get(runner: &dyn Runner, url: &str, max_time_secs: u32) -> Result<String, String> {
    let args: Vec<String> = vec![
        "-sS".to_string(),
        "-L".to_string(),
        "-m".to_string(),
        max_time_secs.to_string(),
        "-A".to_string(),
        user_agent(),
        url.to_string(),
    ];
    let out = runner.run("curl", &args)?;
    if out.status != 0 {
        return Err(describe_curl_error(out.status, &out.stderr));
    }
    Ok(out.stdout)
}

/// Form fields (`NAME=value`) of the `CMD=Put` request that submits a search. The URL API
/// takes megablast as `PROGRAM=blastn` with `MEGABLAST=on`; plain `PROGRAM=megablast` is
/// rejected ("Unrecognized program name"), even though the web form accepts it.
pub fn submit_form_fields(program: &str, database: &str, query: &str) -> Vec<(String, String)> {
    let mut v: Vec<(String, String)> = vec![("CMD".to_string(), "Put".to_string())];
    if program == "megablast" {
        v.push(("PROGRAM".to_string(), "blastn".to_string()));
        v.push(("MEGABLAST".to_string(), "on".to_string()));
    } else {
        v.push(("PROGRAM".to_string(), program.to_string()));
    }
    v.push(("DATABASE".to_string(), database.to_string()));
    v.push(("QUERY".to_string(), query.to_string()));
    v.push(("HITLIST_SIZE".to_string(), "50".to_string()));
    v.push(("TOOL".to_string(), "genecraft".to_string()));
    v
}

/// Arguments of the `curl` call that submits a search (`CMD=Put`, form-encoded POST).
pub fn submit_curl_args(program: &str, database: &str, query: &str) -> Vec<String> {
    let mut args: Vec<String> = vec![
        "-sS".to_string(),
        "-L".to_string(),
        "-m".to_string(),
        "90".to_string(),
        "-A".to_string(),
        user_agent(),
    ];
    for (k, val) in submit_form_fields(program, database, query) {
        args.push("--data-urlencode".to_string());
        args.push(format!("{}={}", k, val));
    }
    args.push(BLAST_CGI.to_string());
    args
}

/// Submit a BLAST search to the NCBI URL API; returns the request id and NCBI's estimated
/// seconds until the search finishes.
pub fn submit_blast(runner: &dyn Runner, program: &str, database: &str, query: &str) -> Result<BlastTicket, String> {
    let out = runner.run("curl", &submit_curl_args(program, database, query))?;
    if out.status != 0 {
        return Err(describe_curl_error(out.status, &out.stderr));
    }
    parse_put_response(&out.stdout)
}

/// Ask NCBI for the status of a submitted search.
pub fn blast_status(runner: &dyn Runner, rid: &str) -> Result<BlastState, String> {
    Ok(parse_search_info(&curl_get(runner, &status_url(rid), 30)?))
}

/// Fetch the XML report of a finished search.
pub fn blast_result_xml(runner: &dyn Runner, rid: &str) -> Result<String, String> {
    let body = curl_get(runner, &result_xml_url(rid), 180)?;
    if body.contains("<BlastOutput") {
        Ok(body)
    } else {
        Err("The BLAST report is not available yet.".to_string())
    }
}

/// Ask NCBI to drop a search (used when the user cancels waiting).
pub fn delete_blast(runner: &dyn Runner, rid: &str) {
    let _ = curl_get(runner, &delete_url(rid), 15);
}

/// Progress events of a running BLAST search.
#[derive(Clone, Debug, PartialEq)]
pub enum BlastProgress {
    Submitted { rid: String, rtoe: u64 },
    Waiting { rid: String, waited_secs: u64 },
}

#[derive(Clone, Debug)]
pub struct BlastOptions {
    /// How long to wait between status polls.
    pub poll_interval: Duration,
    /// Give up after this long.
    pub max_wait: Duration,
}

impl Default for BlastOptions {
    fn default() -> Self {
        BlastOptions { poll_interval: Duration::from_secs(6), max_wait: Duration::from_secs(15 * 60) }
    }
}

fn sleep_cancellable(total: Duration, cancel: &AtomicBool) {
    let start = Instant::now();
    while start.elapsed() < total {
        if cancel.load(Ordering::Relaxed) {
            return;
        }
        std::thread::sleep(Duration::from_millis(100).min(total.saturating_sub(start.elapsed())));
    }
}

/// Submit a BLAST search, wait for NCBI to finish it and return the parsed report.
/// `on_progress` is called when the search is submitted and after every status poll; `cancel`
/// stops the wait early (the search is deleted at NCBI).
pub fn run_blast(
    runner: &dyn Runner,
    program: &str,
    database: &str,
    query: &str,
    options: &BlastOptions,
    cancel: &AtomicBool,
    on_progress: &dyn Fn(BlastProgress),
) -> Result<BlastReport, String> {
    let ticket = submit_blast(runner, program, database, query)?;
    on_progress(BlastProgress::Submitted { rid: ticket.rid.clone(), rtoe: ticket.rtoe });
    let start = Instant::now();
    loop {
        sleep_cancellable(options.poll_interval, cancel);
        if cancel.load(Ordering::Relaxed) {
            delete_blast(runner, &ticket.rid);
            return Err("The BLAST search was cancelled.".to_string());
        }
        let waited = start.elapsed().as_secs();
        match blast_status(runner, &ticket.rid)? {
            BlastState::Ready => {
                let xml = blast_result_xml(runner, &ticket.rid)?;
                return parse_blast_xml(&xml);
            }
            BlastState::Failed => {
                return Err(format!("NCBI BLAST could not complete the search (request {}).", ticket.rid));
            }
            _ => {
                on_progress(BlastProgress::Waiting { rid: ticket.rid.clone(), waited_secs: waited });
                if start.elapsed() >= options.max_wait {
                    return Err(format!(
                        "Timed out waiting for NCBI BLAST (request {}). The search may still finish on the NCBI web site.",
                        ticket.rid
                    ));
                }
            }
        }
    }
}

// ---------------------------------------------------------------------
// Sequence downloads (NCBI efetch / UniProt REST)
// ---------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DownloadSource {
    NcbiNucleotide,
    NcbiProtein,
    UniProt,
    /// RCSB PDB structure entry (FASTA of its first polymer chain), from a database search.
    RcsbPdb,
    /// Addgene plasmid (GenBank record of its published full sequence), from a database search.
    Addgene,
}

pub const DOWNLOAD_SOURCES: &[(DownloadSource, &str)] = &[
    (DownloadSource::NcbiNucleotide, "NCBI Nucleotide (GenBank)"),
    (DownloadSource::NcbiProtein, "NCBI Protein (FASTA)"),
    (DownloadSource::UniProt, "UniProt (FASTA)"),
];

impl DownloadSource {
    /// Stable short name used in actions ("ncbi_nucleotide", "ncbi_protein", "uniprot").
    pub fn code(self) -> &'static str {
        match self {
            DownloadSource::NcbiNucleotide => "ncbi_nucleotide",
            DownloadSource::NcbiProtein => "ncbi_protein",
            DownloadSource::UniProt => "uniprot",
            DownloadSource::RcsbPdb => "rcsb_pdb",
            DownloadSource::Addgene => "addgene",
        }
    }
    pub fn from_code(code: &str) -> DownloadSource {
        match code {
            "ncbi_nucleotide" => DownloadSource::NcbiNucleotide,
            "ncbi_protein" => DownloadSource::NcbiProtein,
            "rcsb_pdb" | "rcsb" | "pdb" => DownloadSource::RcsbPdb,
            "addgene" => DownloadSource::Addgene,
            _ => DownloadSource::UniProt,
        }
    }
    /// Residue unit of the records this source returns ("bp" or "aa").
    pub fn unit(self) -> &'static str {
        match self {
            DownloadSource::NcbiNucleotide | DownloadSource::Addgene => "bp",
            _ => "aa",
        }
    }
}

/// URL that returns the record of `accession` from the given source.
pub fn download_url(source: DownloadSource, accession: &str) -> String {
    match source {
        DownloadSource::NcbiNucleotide => efetch_url(accession, false),
        DownloadSource::NcbiProtein => efetch_url(accession, true),
        DownloadSource::UniProt => uniprot_fasta_url(accession),
        DownloadSource::RcsbPdb => rcsb_fasta_url(accession),
        DownloadSource::Addgene => addgene_sequences_url(accession),
    }
}

/// Split a list typed by the user ("NC_005816.1, NM_005368 P42212") into valid accessions.
pub fn parse_accessions(text: &str) -> Vec<String> {
    text.split(|c: char| c == ',' || c == ';' || c.is_whitespace())
        .map(|s| s.trim())
        .filter(|s| !s.is_empty() && s.len() <= 64 && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.' || c == '-'))
        .map(|s| s.to_string())
        .collect()
}

/// Number of residues in a downloaded record: the bases of the ORIGIN section of a GenBank
/// record, or the sequence letters of a FASTA record (header lines skipped).
pub fn record_length(source: DownloadSource, text: &str) -> usize {
    match source {
        DownloadSource::NcbiNucleotide | DownloadSource::Addgene => {
            let start = text.find("\nORIGIN").map(|i| i + 7).or_else(|| text.find("ORIGIN").map(|i| i + 6));
            match start {
                Some(i) => {
                    let rest = &text[i..];
                    let body = rest.split("//").next().unwrap_or(rest);
                    body.chars().filter(|c| c.is_ascii_alphabetic()).count()
                }
                None => text.chars().filter(|c| c.is_ascii_alphabetic()).count(),
            }
        }
        _ => text
            .lines()
            .filter(|l| !l.trim_start().starts_with('>'))
            .flat_map(|l| l.chars())
            .filter(|c| c.is_ascii_alphabetic())
            .count(),
    }
}

/// First line of a server error body, shortened for display.
pub fn shorten_remote_error(text: &str) -> String {
    let t = text.trim();
    if t.is_empty() {
        return "The server returned an empty response.".to_string();
    }
    if t.starts_with('<') {
        return "The server returned an error page instead of a sequence record.".to_string();
    }
    let line = t.lines().next().unwrap_or("").trim();
    let mut s: String = line.chars().take(160).collect();
    if line.chars().count() > 160 {
        s.push('…');
    }
    s
}

/// Download the record text of `accession`; checks that the body really is a sequence record
/// (a FASTA header or a GenBank LOCUS line) so error messages are not mistaken for sequences.
pub fn download_record(runner: &dyn Runner, source: DownloadSource, accession: &str) -> Result<String, String> {
    match source {
        DownloadSource::RcsbPdb => return rcsb_download_record(runner, accession),
        DownloadSource::Addgene => return addgene_download_record(runner, accession),
        _ => {}
    }
    let url = download_url(source, accession);
    let body = curl_get(runner, &url, 90)?;
    let t = body.trim_start();
    match source {
        DownloadSource::NcbiNucleotide => {
            if t.starts_with("LOCUS") || t.contains("\nLOCUS") {
                Ok(body)
            } else {
                Err(shorten_remote_error(&body))
            }
        }
        DownloadSource::NcbiProtein | DownloadSource::UniProt => {
            if t.starts_with('>') {
                Ok(body)
            } else {
                Err(shorten_remote_error(&body))
            }
        }
        DownloadSource::RcsbPdb | DownloadSource::Addgene => unreachable!("handled above"),
    }
}

/// Build a document from a protein FASTA record. The sequence letters are kept as they are
/// (the nucleotide cleaner used by the FASTA reader would drop amino acids such as E, F, L,
/// P and Q).
pub fn protein_fasta_doc(text: &str, filename: &str) -> Result<crate::model::DnaDoc, String> {
    let mut header = String::new();
    let mut seq = String::new();
    let mut in_first = false;
    for line in text.lines() {
        let l = line.trim();
        if l.starts_with('>') {
            if in_first {
                break;
            }
            in_first = true;
            header = l[1..].trim().to_string();
        } else if in_first {
            seq.extend(l.chars().filter(|c| c.is_ascii_alphabetic()).map(|c| c.to_ascii_uppercase()));
        }
    }
    if !in_first {
        return Err("Not a FASTA file".to_string());
    }
    if seq.is_empty() {
        return Err("FASTA record has no sequence".to_string());
    }
    let mut doc = crate::model::DnaDoc::new(0, filename, seq.into_bytes());
    doc.topology = crate::model::Topology::Linear;
    doc.strandedness = crate::model::Strandedness::Single;
    doc.is_protein = true;
    doc.notes.dna_type = "Protein".to_string();
    let mut parts = header.splitn(2, char::is_whitespace);
    let first = parts.next().unwrap_or("").to_string();
    let rest = parts.next().unwrap_or("").trim().to_string();
    if !first.is_empty() {
        doc.notes.custom_label = first;
        doc.notes.use_custom_label = true;
    }
    if !rest.is_empty() {
        doc.notes.description = rest;
    }
    Ok(doc)
}

// ---------------------------------------------------------------------
// Database search: UniProt, RCSB PDB and Addgene
// ---------------------------------------------------------------------

/// Database searched from the Online Tools dialog.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SearchDb {
    UniProt,
    RcsbPdb,
    Addgene,
}

pub const SEARCH_DBS: &[(SearchDb, &str)] = &[
    (SearchDb::UniProt, "UniProt (proteins)"),
    (SearchDb::RcsbPdb, "RCSB PDB (structures)"),
    (SearchDb::Addgene, "Addgene (plasmids)"),
];

impl SearchDb {
    /// Stable short name used in actions and tests.
    pub fn code(self) -> &'static str {
        match self {
            SearchDb::UniProt => "uniprot",
            SearchDb::RcsbPdb => "rcsb_pdb",
            SearchDb::Addgene => "addgene",
        }
    }
    pub fn from_code(code: &str) -> SearchDb {
        match code {
            "rcsb_pdb" | "rcsb" | "pdb" => SearchDb::RcsbPdb,
            "addgene" => SearchDb::Addgene,
            _ => SearchDb::UniProt,
        }
    }
    /// The download source used to open a hit as a document.
    pub fn download_source(self) -> DownloadSource {
        match self {
            SearchDb::UniProt => DownloadSource::UniProt,
            SearchDb::RcsbPdb => DownloadSource::RcsbPdb,
            SearchDb::Addgene => DownloadSource::Addgene,
        }
    }
}

/// One search hit.
#[derive(Clone, Debug, PartialEq)]
pub struct SearchHit {
    /// Accession / PDB id / Addgene plasmid number: what to fetch to open it as a document.
    pub id: String,
    /// Protein name, structure title or plasmid name.
    pub title: String,
    /// Organism and length, chain count, or purpose and depositor.
    pub detail: String,
}

/// A page of search hits, plus how many hits the database reported in total.
#[derive(Clone, Debug, PartialEq)]
pub struct SearchResults {
    pub hits: Vec<SearchHit>,
    pub total: Option<usize>,
}

fn one_line(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

// ---- UniProt (REST search API, TSV) ----

/// UniProtKB search: accession, protein name, organism and length of the first `size` hits.
pub fn uniprot_search_url(query: &str, size: usize) -> String {
    format!(
        "https://rest.uniprot.org/uniprotkb/search?query={}&format=tsv&fields=accession,id,protein_name,organism_name,length&size={}",
        encode_component(query),
        size
    )
}

/// Parse the TSV of a UniProtKB search answer (header row + `accession, entry name, protein
/// name, organism, length`).
pub fn parse_uniprot_search(text: &str) -> Vec<SearchHit> {
    let mut out = Vec::new();
    for (i, line) in text.lines().enumerate() {
        if i == 0 {
            continue;
        }
        let f: Vec<&str> = line.split('\t').collect();
        if f.len() < 5 {
            continue;
        }
        let id = f[0].trim();
        if id.is_empty() {
            continue;
        }
        let title = one_line(f[2]);
        let detail = format!("{} · {} aa", one_line(f[3]), f[4].trim());
        out.push(SearchHit { id: id.to_string(), title: if title.is_empty() { f[1].trim().to_string() } else { title }, detail });
    }
    out
}

// ---- RCSB PDB (search API + GraphQL data API + FASTA) ----

pub const RCSB_SEARCH_URL: &str = "https://search.rcsb.org/rcsbsearch/v2/query";
pub const RCSB_GRAPHQL_URL: &str = "https://data.rcsb.org/graphql";

/// FASTA of a PDB entry (one record per polymer chain).
pub fn rcsb_fasta_url(id: &str) -> String {
    format!("https://www.rcsb.org/fasta/entry/{}", id)
}

/// JSON body of a full-text PDB search for the first `rows` entries.
pub fn rcsb_search_payload(query: &str, rows: usize) -> String {
    use crate::json::{to_json, Json};
    to_json(&Json::Obj(vec![
        (
            "query".into(),
            Json::Obj(vec![
                ("type".into(), Json::Str("terminal".into())),
                ("service".into(), Json::Str("full_text".into())),
                ("parameters".into(), Json::Obj(vec![("value".into(), Json::Str(query.into()))])),
            ]),
        ),
        ("return_type".into(), Json::Str("entry".into())),
        (
            "request_options".into(),
            Json::Obj(vec![("paginate".into(), Json::Obj(vec![("start".into(), Json::Num(0.0)), ("rows".into(), Json::Num(rows as f64))]))]),
        ),
    ]))
}

/// JSON body of the GraphQL query that asks for the titles and chain counts of `ids`.
pub fn rcsb_graphql_payload(ids: &[String]) -> String {
    use crate::json::{to_json, Json};
    let list: Vec<String> = ids.iter().map(|id| format!("\"{}\"", id.chars().filter(|c| c.is_ascii_alphanumeric()).collect::<String>())).collect();
    let q = format!("{{entries(entry_ids:[{}]){{rcsb_id struct{{title}} rcsb_entry_info{{polymer_entity_count}}}}}}", list.join(","));
    to_json(&Json::Obj(vec![("query".into(), Json::Str(q))]))
}

/// Parse the search answer: the ordered entry ids and the total hit count. The API answers an
/// empty body (HTTP 204) when nothing matched.
pub fn parse_rcsb_search(text: &str) -> Result<(Vec<String>, Option<usize>), String> {
    let t = text.trim();
    if t.is_empty() {
        return Ok((Vec::new(), Some(0)));
    }
    let v = crate::json::parse_json(t).map_err(|_| shorten_remote_error(t))?;
    let total = v.get("total_count").and_then(|x| x.as_u64()).map(|x| x as usize);
    let mut ids = Vec::new();
    if let Some(arr) = v.get("result_set").and_then(|x| x.as_arr()) {
        for item in arr {
            if let Some(id) = item.get("identifier").and_then(|x| x.as_str()) {
                ids.push(id.to_string());
            }
        }
    }
    Ok((ids, total))
}

/// Parse the GraphQL answer into `(id, title, polymer chain count)`.
pub fn parse_rcsb_graphql(text: &str) -> Vec<(String, String, usize)> {
    let mut out = Vec::new();
    if let Ok(v) = crate::json::parse_json(text.trim()) {
        if let Some(arr) = v.get("data").and_then(|d| d.get("entries")).and_then(|e| e.as_arr()) {
            for e in arr {
                let id = e.get("rcsb_id").and_then(|x| x.as_str()).unwrap_or("").to_string();
                let title = e.get("struct").and_then(|s| s.get("title")).and_then(|x| x.as_str()).unwrap_or("").to_string();
                let chains = e.get("rcsb_entry_info").and_then(|s| s.get("polymer_entity_count")).and_then(|x| x.as_u64()).unwrap_or(0) as usize;
                if !id.is_empty() {
                    out.push((id, title, chains));
                }
            }
        }
    }
    out
}

fn curl_post_json(runner: &dyn Runner, url: &str, body: &str) -> Result<String, String> {
    let args: Vec<String> = vec![
        "-sS".to_string(),
        "-L".to_string(),
        "-m".to_string(),
        "60".to_string(),
        "-A".to_string(),
        user_agent(),
        "-H".to_string(),
        "Content-Type: application/json".to_string(),
        "--data-raw".to_string(),
        body.to_string(),
        url.to_string(),
    ];
    let out = runner.run("curl", &args)?;
    if out.status != 0 {
        return Err(describe_curl_error(out.status, &out.stderr));
    }
    Ok(out.stdout)
}

/// Fine-grained structure search: `query` is a free-text term (PDB id, name, keyword).
/// Two calls: the search API returns the top entries, the GraphQL data API their titles.
pub fn rcsb_search(runner: &dyn Runner, query: &str, rows: usize) -> Result<SearchResults, String> {
    let body = curl_post_json(runner, RCSB_SEARCH_URL, &rcsb_search_payload(query, rows))?;
    let (ids, total) = parse_rcsb_search(&body)?;
    if ids.is_empty() {
        return Ok(SearchResults { hits: Vec::new(), total: total.or(Some(0)) });
    }
    let info = curl_post_json(runner, RCSB_GRAPHQL_URL, &rcsb_graphql_payload(&ids)).map(|g| parse_rcsb_graphql(&g)).unwrap_or_default();
    let hits = ids
        .iter()
        .map(|id| {
            let (title, chains) = info.iter().find(|(i, _, _)| i.eq_ignore_ascii_case(id)).map(|(_, t, c)| (t.clone(), *c)).unwrap_or_default();
            SearchHit { id: id.clone(), title: if title.is_empty() { id.clone() } else { title }, detail: format!("structure · {} chain(s)", chains) }
        })
        .collect();
    Ok(SearchResults { hits, total: total.or(Some(ids.len())) })
}

/// Download the FASTA of a PDB entry (first polymer chain) and check that it is a FASTA record.
pub fn rcsb_download_record(runner: &dyn Runner, id: &str) -> Result<String, String> {
    let id: String = id.trim().chars().filter(|c| c.is_ascii_alphanumeric()).collect::<String>().to_ascii_uppercase();
    if id.len() != 4 {
        return Err(format!("{:?} is not a 4-character PDB id.", id));
    }
    let body = curl_get(runner, &rcsb_fasta_url(&id), 60)?;
    if body.trim_start().starts_with('>') {
        Ok(body)
    } else {
        Err(shorten_remote_error(&body))
    }
}

// ---- Addgene (search page + file-collection API) ----

pub fn addgene_search_url(query: &str) -> String {
    format!("https://www.addgene.org/search/catalog/plasmids/?q={}", encode_component(query))
}

pub fn addgene_sequences_url(id: &str) -> String {
    format!("https://www.addgene.org/{}/sequences/", id)
}

/// JSON of the sequence files of one Addgene sequence object (holds `genbankUrl`).
pub fn addgene_file_collection_url(seq_id: &str) -> String {
    format!("https://www.addgene.org/api/get-sequence-file-collection/{}/", seq_id)
}

fn strip_tags(s: &str) -> String {
    let mut out = String::new();
    let mut in_tag = false;
    for ch in s.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => out.push(ch),
            _ => {}
        }
    }
    out.replace("&amp;", "&")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&#x27;", "'")
        .replace("&apos;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&nbsp;", " ")
}

/// Value of a labelled field of an Addgene search result: `<span class="field-label">LABEL</span>`
/// followed by `<div class="col-sm-9 col-md-10">value</div>`.
fn addgene_field(item: &str, label: &str) -> Option<String> {
    let marker = format!(">{}</span>", label);
    let i = item.find(&marker)?;
    let rest = &item[i + marker.len()..];
    let j = rest.find("col-sm-9 col-md-10")?;
    let after = &rest[j..];
    let start = after.find('>')? + 1;
    let end = after[start..].find("</div>")? + start;
    let text = one_line(&strip_tags(&after[start..end]));
    if text.is_empty() {
        None
    } else {
        Some(text)
    }
}

/// Parse an Addgene plasmid search page: one hit per `<div id="Plasmids-NNN" class="search-result-item">`
/// (plasmid number, name, purpose and depositor), and the reported number of results.
pub fn parse_addgene_search(html: &str) -> SearchResults {
    let mut total = None;
    if let Some(i) = html.find(" results for") {
        let digits: String = html[..i].chars().rev().take_while(|c| c.is_ascii_digit() || *c == ',').collect::<String>().chars().rev().collect();
        let clean: String = digits.chars().filter(|c| c.is_ascii_digit()).collect();
        if let Ok(n) = clean.parse::<usize>() {
            total = Some(n);
        }
    }
    let mut hits = Vec::new();
    let marks: Vec<usize> = html.match_indices("class=\"search-result-item\"").map(|(i, _)| i).collect();
    for (k, &m) in marks.iter().enumerate() {
        let end = marks.get(k + 1).copied().unwrap_or(html.len());
        let body = &html[m..end];
        let head_key = "<div id=\"";
        let head_start = match html[..m].rfind(head_key) {
            Some(h) => h + head_key.len(),
            None => continue,
        };
        let raw_id = html[head_start..m].trim().trim_end_matches('"').trim();
        let id = match raw_id.strip_prefix("Plasmids-") {
            Some(s) if !s.is_empty() && s.chars().all(|c| c.is_ascii_digit()) => s.to_string(),
            _ => continue,
        };
        let link = format!("<a href=\"/{}/\">", id);
        let title = body
            .find(&link)
            .and_then(|i| {
                let after = &body[i + link.len()..];
                after.find("</a>").map(|e| one_line(&strip_tags(&after[..e])))
            })
            .filter(|t| !t.is_empty())
            .unwrap_or_else(|| format!("#{}", id));
        let mut parts: Vec<String> = Vec::new();
        if let Some(p) = addgene_field(body, "Purpose") {
            parts.push(p);
        }
        if let Some(d) = addgene_field(body, "Depositor") {
            parts.push(format!("deposited by {}", d));
        }
        hits.push(SearchHit { id, title, detail: parts.join(" · ") });
    }
    SearchResults { hits, total }
}

/// Sequence object id of the first sequence on a plasmid's `/sequences/` page
/// (`id="sequence-avatar-513020"`).
pub fn parse_addgene_sequence_id(html: &str) -> Option<String> {
    let key = "id=\"sequence-avatar-";
    let i = html.find(key)?;
    let rest = &html[i + key.len()..];
    let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
    if digits.is_empty() {
        None
    } else {
        Some(digits)
    }
}

/// `genbankUrl` from the file-collection API answer.
pub fn parse_addgene_collection(text: &str) -> Result<String, String> {
    let v = crate::json::parse_json(text.trim()).map_err(|_| shorten_remote_error(text))?;
    let url = v.get("genbankUrl").and_then(|x| x.as_str()).unwrap_or("");
    if url.starts_with("https://") {
        Ok(url.to_string())
    } else {
        Err(shorten_remote_error(text))
    }
}

/// Download the GenBank record of an Addgene plasmid by its plasmid number: the sequences page
/// names the first sequence object, the file-collection API gives its GenBank link and the link
/// is fetched.
pub fn addgene_download_record(runner: &dyn Runner, plasmid: &str) -> Result<String, String> {
    let id: String = plasmid.trim().trim_start_matches('#').chars().filter(|c| c.is_ascii_digit()).collect();
    if id.is_empty() {
        return Err(format!("{:?} is not an Addgene plasmid number.", plasmid));
    }
    let page = curl_get(runner, &addgene_sequences_url(&id), 60)?;
    let Some(seq_id) = parse_addgene_sequence_id(&page) else {
        return Err(format!("Addgene plasmid #{} has no sequence published.", id));
    };
    let coll = curl_get(runner, &addgene_file_collection_url(&seq_id), 60)?;
    let url = parse_addgene_collection(&coll)?;
    let body = curl_get(runner, &url, 90)?;
    if body.contains("LOCUS") {
        Ok(body)
    } else if body.trim() == "Not Found" {
        Err(format!("Addgene's file server answered Not Found for the GenBank file of plasmid #{}.", id))
    } else {
        Err(shorten_remote_error(&body))
    }
}

/// Run a database search: `rows` hits at most.
pub fn search(runner: &dyn Runner, db: SearchDb, query: &str, rows: usize) -> Result<SearchResults, String> {
    let q = query.trim();
    if q.is_empty() {
        return Err("Type a search term.".to_string());
    }
    match db {
        SearchDb::UniProt => {
            let body = curl_get(runner, &uniprot_search_url(q, rows), 60)?;
            if !body.starts_with("Entry\t") {
                return Err(shorten_remote_error(&body));
            }
            Ok(SearchResults { hits: parse_uniprot_search(&body), total: None })
        }
        SearchDb::RcsbPdb => rcsb_search(runner, q, rows),
        SearchDb::Addgene => {
            let page = curl_get(runner, &addgene_search_url(q), 60)?;
            if !page.contains("search-result-item") && !page.contains("results for") {
                return Err(shorten_remote_error(&page));
            }
            Ok(parse_addgene_search(&page))
        }
    }
}

// ---------------------------------------------------------------------
// InterPro / Pfam domain lookup (EBI InterPro API, by UniProt accession)
// ---------------------------------------------------------------------

/// Base URL of the EBI InterPro REST API.
pub const INTERPRO_API: &str = "https://www.ebi.ac.uk/interpro/api";

/// Entries (integrated InterPro entries and member databases such as Pfam) of the protein
/// with UniProt accession `accession`, one page of 100.
pub fn interpro_protein_url(accession: &str) -> String {
    format!("{}/entry/all/protein/uniprot/{}/?page_size=100", INTERPRO_API, accession.to_ascii_uppercase())
}

/// True for a UniProt accession (`P42212`, `Q8W4P9`, `A0A2N2AV28`): 6–10 upper-case letters and
/// digits, starting with a letter and ending with a digit.
pub fn is_uniprot_accession(s: &str) -> bool {
    let n = s.len();
    (6..=10).contains(&n)
        && s.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
        && s.chars().next().map(|c| c.is_ascii_uppercase()).unwrap_or(false)
        && s.chars().last().map(|c| c.is_ascii_digit()).unwrap_or(false)
}

/// UniProt accession in free text (`sp|P42212|GFP_AEQVI`, `P42212`, `… (P42212)`).
pub fn find_uniprot_accession(text: &str) -> Option<String> {
    for tok in text.split(|c: char| c.is_whitespace() || "|,;()[]:".contains(c)) {
        let t = tok.trim_matches(|c: char| !c.is_ascii_alphanumeric());
        if is_uniprot_accession(t) {
            return Some(t.to_string());
        }
    }
    None
}

/// UniProt accession of a document: from a protein record's label or file name
/// (`sp|P42212|GFP_AEQVI.fasta`) or from a `UniProtKB:`/`UniProt:` cross-reference of a feature.
pub fn uniprot_accession_of(doc: &crate::model::DnaDoc) -> Option<String> {
    if doc.is_protein {
        for t in [doc.notes.custom_label.as_str(), doc.filename.as_str(), doc.notes.description.as_str()] {
            if let Some(a) = find_uniprot_accession(t) {
                return Some(a);
            }
        }
    }
    for f in &doc.features {
        for (k, v) in &f.qualifiers {
            if k.eq_ignore_ascii_case("db_xref") {
                if let Some(rest) = v.strip_prefix("UniProtKB:").or_else(|| v.strip_prefix("UniProt:")) {
                    let a = rest.trim().to_ascii_uppercase();
                    if is_uniprot_accession(&a) {
                        return Some(a);
                    }
                }
            }
        }
    }
    None
}

/// One InterPro or member-database entry matching the protein.
#[derive(Clone, Debug, PartialEq)]
pub struct DomainHit {
    /// Entry accession: `IPR…` for an integrated entry, `PF…` (Pfam), `SM…` (SMART), …
    pub accession: String,
    /// Database the entry comes from: `interpro`, `pfam`, `smart`, `cdd`, `ssf`, …
    pub source: String,
    /// Entry type: `family`, `domain`, `homologous_superfamily`, …
    pub kind: String,
    pub name: String,
    /// Parent integrated InterPro entry of a member-database entry (empty for InterPro entries).
    pub integrated: String,
    /// 1-based inclusive residue ranges on the protein.
    pub ranges: Vec<(usize, usize)>,
    /// Best score reported for the entry (an E-value for profile databases).
    pub score: Option<f64>,
}

/// Parse one page of `/entry/all/protein/uniprot/{acc}/`: the hits (integrated InterPro entries
/// first, then member databases, by position) and the `next` page URL.
pub fn parse_interpro_entries(json: &str) -> Result<(Vec<DomainHit>, Option<String>), String> {
    let v = crate::json::parse_json(json.trim()).map_err(|_| shorten_remote_error(json))?;
    let next = v.get("next").and_then(|x| x.as_str()).map(|s| s.to_string());
    let mut out = Vec::new();
    if let Some(results) = v.get("results").and_then(|x| x.as_arr()) {
        for r in results {
            let Some(m) = r.get("metadata") else { continue };
            let accession = m.get("accession").and_then(|x| x.as_str()).unwrap_or("").to_string();
            if accession.is_empty() {
                continue;
            }
            let source = m.get("source_database").and_then(|x| x.as_str()).unwrap_or("").to_string();
            let kind = m.get("type").and_then(|x| x.as_str()).unwrap_or("").to_string();
            let name = m.get("name").and_then(|x| x.as_str()).unwrap_or("").to_string();
            let integrated = m.get("integrated").and_then(|x| x.as_str()).unwrap_or("").to_string();
            let mut ranges: Vec<(usize, usize)> = Vec::new();
            let mut score: Option<f64> = None;
            if let Some(prot) = r.get("proteins").and_then(|p| p.as_arr()).and_then(|a| a.first()) {
                if let Some(locs) = prot.get("entry_protein_locations").and_then(|l| l.as_arr()) {
                    for loc in locs {
                        if let Some(frags) = loc.get("fragments").and_then(|f| f.as_arr()) {
                            let mut start = usize::MAX;
                            let mut end = 0usize;
                            for fr in frags {
                                let s = fr.get("start").and_then(|x| x.as_u64()).unwrap_or(0) as usize;
                                let e = fr.get("end").and_then(|x| x.as_u64()).unwrap_or(0) as usize;
                                if s > 0 && e >= s {
                                    start = start.min(s);
                                    end = end.max(e);
                                }
                            }
                            if start != usize::MAX {
                                ranges.push((start, end));
                            }
                        }
                        if let Some(sc) = loc.get("score").and_then(|x| x.as_f64()) {
                            score = Some(score.map_or(sc, |cur: f64| cur.min(sc)));
                        }
                    }
                }
            }
            ranges.sort();
            out.push(DomainHit { accession, source, kind, name, integrated, ranges, score });
        }
    }
    sort_domain_hits(&mut out);
    Ok((out, next))
}

fn sort_domain_hits(hits: &mut [DomainHit]) {
    hits.sort_by(|a, b| {
        let ka = (a.source != "interpro", a.ranges.first().map(|r| r.0).unwrap_or(usize::MAX), a.accession.clone());
        let kb = (b.source != "interpro", b.ranges.first().map(|r| r.0).unwrap_or(usize::MAX), b.accession.clone());
        ka.cmp(&kb)
    });
}

/// Look the UniProt accession up in InterPro: every integrated entry and every member-database
/// entry (Pfam, SMART, CDD, SUPERFAMILY, …), following the `next` page links (at most 5 pages).
pub fn interpro_lookup(runner: &dyn Runner, accession: &str) -> Result<Vec<DomainHit>, String> {
    let acc = accession.trim().to_ascii_uppercase();
    if !is_uniprot_accession(&acc) {
        return Err(format!("{:?} is not a UniProt accession (for example P42212).", accession.trim()));
    }
    let mut url = interpro_protein_url(&acc);
    let mut hits = Vec::new();
    for _page in 0..5 {
        let body = curl_get(runner, &url, 60)?;
        if !body.trim_start().starts_with('{') {
            return Err(shorten_remote_error(&body));
        }
        let (page_hits, next) = parse_interpro_entries(&body)?;
        hits.extend(page_hits);
        match next {
            Some(n) if n.starts_with("https://www.ebi.ac.uk/interpro/api/") => url = n,
            _ => break,
        }
    }
    sort_domain_hits(&mut hits);
    Ok(hits)
}

/// Short label of an entry source database ("interpro" → "InterPro", "pfam" → "Pfam", …).
pub fn domain_source_label(source: &str) -> String {
    match source {
        "interpro" => "InterPro".to_string(),
        "pfam" => "Pfam".to_string(),
        "smart" => "SMART".to_string(),
        "cdd" => "CDD".to_string(),
        "ssf" => "SUPERFAMILY".to_string(),
        "prints" => "PRINTS".to_string(),
        "prosite" => "PROSITE".to_string(),
        "panther" => "PANTHER".to_string(),
        "cathgene3d" => "CATH-Gene3D".to_string(),
        "ncbifam" => "NCBIFAM".to_string(),
        "profile" => "PROSITE profile".to_string(),
        "hamap" => "HAMAP".to_string(),
        "pirsf" => "PIRSF".to_string(),
        "sfld" => "SFLD".to_string(),
        "antifam" => "AntiFam".to_string(),
        other => other.to_string(),
    }
}

// ---------------------------------------------------------------------
// ColabFold MMseqs2 MSA server (https://api.colabfold.com)
// ---------------------------------------------------------------------

/// Base URL of the public ColabFold MMseqs2 MSA server.
pub const COLABFOLD_API: &str = "https://api.colabfold.com";

/// URL that accepts a submitted query (form POST, `q` = FASTA, `mode=env`).
pub fn msa_ticket_url() -> String {
    format!("{}/ticket/msa", COLABFOLD_API)
}
/// URL that reports the status of a job.
pub fn msa_status_url(ticket: &str) -> String {
    format!("{}/ticket/{}", COLABFOLD_API, ticket)
}
/// URL of the result archive (a tar.gz with `uniref.a3m`, the ColabFold database hits, …).
pub fn msa_result_url(ticket: &str) -> String {
    format!("{}/result/download/{}", COLABFOLD_API, ticket)
}

/// A job ticket returned by the MSA server.
#[derive(Clone, Debug, PartialEq)]
pub struct MsaTicket {
    pub id: String,
}

fn valid_ticket(id: &str) -> bool {
    !id.is_empty() && id.len() <= 128 && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// Parse the JSON answer of a submitted job: `{"id": "...", "status": "PENDING"}`.
pub fn parse_msa_ticket(text: &str) -> Result<MsaTicket, String> {
    if let Ok(v) = crate::json::parse_json(text.trim()) {
        let id = v.get("id").and_then(|x| x.as_str()).unwrap_or("");
        if valid_ticket(id) {
            return Ok(MsaTicket { id: id.to_string() });
        }
    }
    Err(shorten_remote_error(text))
}

/// Status of an MSA job.
#[derive(Clone, Debug, PartialEq)]
pub enum MsaState {
    Pending,
    Running,
    Complete,
    Failed(String),
}

/// Parse the JSON status answer: `{"id": "...", "status": "RUNNING"}`.
pub fn parse_msa_status(text: &str) -> MsaState {
    let body = text.trim();
    if let Ok(v) = crate::json::parse_json(body) {
        let st = v.get("status").and_then(|x| x.as_str()).unwrap_or("").to_ascii_uppercase();
        return match st.as_str() {
            "PENDING" => MsaState::Pending,
            "RUNNING" => MsaState::Running,
            "COMPLETE" => MsaState::Complete,
            "RATELIMIT" => MsaState::Failed("the server is busy (rate limit), try again in a few minutes".to_string()),
            other => MsaState::Failed(if other.is_empty() { shorten_remote_error(body) } else { other.to_string() }),
        };
    }
    MsaState::Failed(shorten_remote_error(body))
}

/// FASTA text of a query for the MSA server (the name is cut at the first whitespace).
pub fn msa_fasta(name: &str, seq: &[u8]) -> String {
    let nm: String = name.trim().chars().map(|c| if c.is_whitespace() { '_' } else { c }).collect();
    let nm = if nm.is_empty() { "query".to_string() } else { nm };
    format!(">{}\n{}\n", nm, String::from_utf8_lossy(seq))
}

/// Arguments of the `curl` call that submits a query to the ColabFold MMseqs2 MSA server.
pub fn msa_submit_curl_args(fasta: &str) -> Vec<String> {
    vec![
        "-sS".to_string(),
        "-L".to_string(),
        "-m".to_string(),
        "60".to_string(),
        "-A".to_string(),
        user_agent(),
        "--data-urlencode".to_string(),
        format!("q={}", fasta),
        "--data-urlencode".to_string(),
        "mode=env".to_string(),
        msa_ticket_url(),
    ]
}

/// Submit a protein sequence to the ColabFold MMseqs2 MSA server.
pub fn msa_submit(runner: &dyn Runner, fasta: &str) -> Result<MsaTicket, String> {
    let out = runner.run("curl", &msa_submit_curl_args(fasta))?;
    if out.status != 0 {
        return Err(describe_curl_error(out.status, &out.stderr));
    }
    parse_msa_ticket(&out.stdout)
}

/// Ask the MSA server for the status of a job.
pub fn msa_status(runner: &dyn Runner, ticket: &str) -> Result<MsaState, String> {
    Ok(parse_msa_status(&curl_get(runner, &msa_status_url(ticket), 30)?))
}

/// Progress events of a running MSA search.
#[derive(Clone, Debug, PartialEq)]
pub enum MsaProgress {
    Submitted { ticket: String },
    Waiting { ticket: String, waited_secs: u64 },
    Downloading { ticket: String },
}

#[derive(Clone, Debug)]
pub struct MsaOptions {
    /// How long to wait between status polls.
    pub poll_interval: Duration,
    /// Give up after this long.
    pub max_wait: Duration,
}

impl Default for MsaOptions {
    fn default() -> Self {
        MsaOptions { poll_interval: Duration::from_secs(5), max_wait: Duration::from_secs(20 * 60) }
    }
}

/// The unpacked result of a finished MSA search: the directory and its `.a3m` files
/// (`uniref.a3m` first).
#[derive(Clone, Debug)]
pub struct ColabfoldMsa {
    pub ticket: String,
    pub dir: std::path::PathBuf,
    pub a3m_files: Vec<(String, std::path::PathBuf)>,
}

/// Submit a query, wait for the ColabFold MMseqs2 server to finish it, download the result
/// archive into `work_root/<ticket>/` and unpack it with the system `tar`. The archive is saved
/// with `curl -o` (it is binary, so it never passes through stdout). `cancel` stops the wait.
pub fn run_colabfold_msa(
    runner: &dyn Runner,
    fasta: &str,
    work_root: &std::path::Path,
    options: &MsaOptions,
    cancel: &AtomicBool,
    on_progress: &dyn Fn(MsaProgress),
) -> Result<ColabfoldMsa, String> {
    let ticket = msa_submit(runner, fasta)?;
    on_progress(MsaProgress::Submitted { ticket: ticket.id.clone() });
    let start = Instant::now();
    loop {
        sleep_cancellable(options.poll_interval, cancel);
        if cancel.load(Ordering::Relaxed) {
            return Err("The MSA search was cancelled.".to_string());
        }
        let waited = start.elapsed().as_secs();
        match msa_status(runner, &ticket.id)? {
            MsaState::Complete => break,
            MsaState::Failed(why) => {
                return Err(format!("The ColabFold MMseqs2 server could not complete the search (job {}): {}.", ticket.id, why));
            }
            _ => {
                on_progress(MsaProgress::Waiting { ticket: ticket.id.clone(), waited_secs: waited });
                if start.elapsed() >= options.max_wait {
                    return Err(format!("Timed out waiting for the ColabFold MMseqs2 server (job {}).", ticket.id));
                }
            }
        }
    }
    if cancel.load(Ordering::Relaxed) {
        return Err("The MSA search was cancelled.".to_string());
    }
    on_progress(MsaProgress::Downloading { ticket: ticket.id.clone() });
    let dir = work_root.join(&ticket.id);
    std::fs::create_dir_all(&dir).map_err(|e| format!("Could not create {}: {}", dir.display(), e))?;
    let tar = dir.join("msa.tar.gz");
    let args: Vec<String> = vec![
        "-sS".to_string(),
        "-L".to_string(),
        "-m".to_string(),
        "300".to_string(),
        "-A".to_string(),
        user_agent(),
        "-o".to_string(),
        tar.to_string_lossy().to_string(),
        msa_result_url(&ticket.id),
    ];
    let out = runner.run("curl", &args)?;
    if out.status != 0 {
        return Err(describe_curl_error(out.status, &out.stderr));
    }
    let tar_args: Vec<String> = vec!["-xzf".to_string(), tar.to_string_lossy().to_string(), "-C".to_string(), dir.to_string_lossy().to_string()];
    let out = runner.run("tar", &tar_args).map_err(|e| format!("Could not unpack the MSA archive: {}", e))?;
    if out.status != 0 {
        return Err(format!("Could not unpack the MSA archive: {}", out.stderr.trim()));
    }
    let mut a3m_files: Vec<(String, std::path::PathBuf)> = Vec::new();
    if let Ok(rd) = std::fs::read_dir(&dir) {
        for e in rd.flatten() {
            let p = e.path();
            if p.extension().map(|x| x.eq_ignore_ascii_case("a3m")).unwrap_or(false) {
                a3m_files.push((e.file_name().to_string_lossy().to_string(), p));
            }
        }
    }
    a3m_files.sort_by(|a, b| (a.0 != "uniref.a3m", a.0.clone()).cmp(&(b.0 != "uniref.a3m", b.0.clone())));
    if a3m_files.is_empty() {
        return Err("The MSA archive did not contain an .a3m alignment.".to_string());
    }
    Ok(ColabfoldMsa { ticket: ticket.id, dir, a3m_files })
}

/// Read an a3m alignment into aligned rows: lowercase letters are insertions and are dropped,
/// so every row has one column per query column (`'-'` for a gap). Names are the first token of
/// the FASTA header. Rows whose length differs from the query row are dropped; `max_rows`
/// (0 = no limit) caps the number of rows kept, the query first.
pub fn parse_a3m(text: &str, max_rows: usize) -> (Vec<String>, Vec<Vec<u8>>) {
    let mut names: Vec<String> = Vec::new();
    let mut rows: Vec<Vec<u8>> = Vec::new();
    let mut cur: Option<(String, Vec<u8>)> = None;
    let finish = |cur: &mut Option<(String, Vec<u8>)>, names: &mut Vec<String>, rows: &mut Vec<Vec<u8>>| {
        if let Some((name, row)) = cur.take() {
            if !row.is_empty() {
                names.push(name);
                rows.push(row);
            }
        }
    };
    for line in text.lines() {
        let line = line.trim_end_matches('\r');
        if let Some(rest) = line.strip_prefix('>') {
            finish(&mut cur, &mut names, &mut rows);
            let name = rest.trim().split_whitespace().next().unwrap_or("seq").to_string();
            cur = Some((name, Vec::new()));
        } else if let Some((_, row)) = cur.as_mut() {
            for &b in line.as_bytes() {
                if b == b'-' || b.is_ascii_uppercase() {
                    row.push(b);
                }
            }
        }
    }
    finish(&mut cur, &mut names, &mut rows);
    let cols = rows.first().map(|r| r.len()).unwrap_or(0);
    let mut out_names = Vec::new();
    let mut out_rows = Vec::new();
    if cols == 0 {
        return (out_names, out_rows);
    }
    for (n, r) in names.into_iter().zip(rows.into_iter()) {
        if r.len() != cols {
            continue;
        }
        out_names.push(n);
        out_rows.push(r);
        if max_rows > 0 && out_names.len() >= max_rows {
            break;
        }
    }
    (out_names, out_rows)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::upgrade::CmdOutput;
    use std::sync::Mutex;

    struct MockRunner {
        replies: Mutex<Vec<Result<CmdOutput, String>>>,
        calls: Mutex<Vec<Vec<String>>>,
    }

    impl MockRunner {
        fn new(replies: Vec<Result<CmdOutput, String>>) -> Self {
            MockRunner { replies: Mutex::new(replies), calls: Mutex::new(Vec::new()) }
        }
        fn calls(&self) -> Vec<Vec<String>> {
            self.calls.lock().unwrap().clone()
        }
    }

    impl Runner for MockRunner {
        fn run(&self, program: &str, args: &[String]) -> Result<CmdOutput, String> {
            assert_eq!(program, "curl");
            self.calls.lock().unwrap().push(args.to_vec());
            self.replies.lock().unwrap().remove(0)
        }
        fn which(&self, _program: &str) -> bool {
            true
        }
    }

    fn ok(body: &str) -> Result<CmdOutput, String> {
        Ok(CmdOutput { status: 0, stdout: body.to_string(), stderr: String::new() })
    }

    const PUT_HTML: &str = r#"<html><body>... <!--QBlastInfoBegin
    RID = J98VU3KT016
    RTOE = 1
QBlastInfoEnd
--> ...</body></html>"#;

    const SEARCH_WAITING: &str = "<p>QBlastInfoBegin\n\tStatus=WAITING\nQBlastInfoEnd</p>";
    const SEARCH_READY: &str = "<p>QBlastInfoBegin\n\tStatus=READY\nQBlastInfoEnd</p>";

    const RESULT_XML: &str = r#"<?xml version="1.0"?>
<!DOCTYPE BlastOutput PUBLIC "-//NCBI//NCBI BlastOutput/EN" "http://www.ncbi.nlm.nih.gov/dtd/NCBI_BlastOutput.dtd">
<BlastOutput>
  <BlastOutput_program>blastp</BlastOutput_program>
  <BlastOutput_version>BLASTP 2.16.0+</BlastOutput_version>
  <BlastOutput_db>swissprot</BlastOutput_db>
  <BlastOutput_query-ID>Query_1</BlastOutput_query-ID>
  <BlastOutput_query-def>lcl|Query_1</BlastOutput_query-def>
  <BlastOutput_query-len>64</BlastOutput_query-len>
  <BlastOutput_iterations>
    <Iteration>
      <Iteration_iter-num>1</Iteration_iter-num>
      <Iteration_query-ID>Query_1</Iteration_query-ID>
      <Iteration_query-def>lcl|Query_1</Iteration_query-def>
      <Iteration_query-len>64</Iteration_query-len>
      <Iteration_hits>
        <Hit>
          <Hit_num>1</Hit_num>
          <Hit_id>gi|123456|sp|P42212.1|GFP_AEQVI</Hit_id>
          <Hit_def>Green fluorescent protein OS=Aequorea victoria &amp; co OX=6100</Hit_def>
          <Hit_accession>P42212</Hit_accession>
          <Hit_len>238</Hit_len>
          <Hit_hsps>
            <Hsp>
              <Hsp_num>1</Hsp_num>
              <Hsp_bit-score>40.0</Hsp_bit-score>
              <Hsp_score>88</Hsp_score>
              <Hsp_evalue>0.001</Hsp_evalue>
              <Hsp_query-from>1</Hsp_query-from>
              <Hsp_query-to>30</Hsp_query-to>
              <Hsp_hit-from>1</Hsp_hit-from>
              <Hsp_hit-to>30</Hsp_hit-to>
              <Hsp_identity>20</Hsp_identity>
              <Hsp_positive>24</Hsp_positive>
              <Hsp_gaps>0</Hsp_gaps>
              <Hsp_align-len>30</Hsp_align-len>
              <Hsp_qseq>MSKGEELFTG</Hsp_qseq>
              <Hsp_hseq>MSKGEELFTG</Hsp_hseq>
              <Hsp_midline>MSKGEELFTG</Hsp_midline>
            </Hsp>
            <Hsp>
              <Hsp_num>2</Hsp_num>
              <Hsp_bit-score>120.5</Hsp_bit-score>
              <Hsp_score>301</Hsp_score>
              <Hsp_evalue>1.2e-30</Hsp_evalue>
              <Hsp_query-from>1</Hsp_query-from>
              <Hsp_query-to>64</Hsp_query-to>
              <Hsp_hit-from>1</Hsp_hit-from>
              <Hsp_hit-to>64</Hsp_hit-to>
              <Hsp_identity>60</Hsp_identity>
              <Hsp_positive>62</Hsp_positive>
              <Hsp_gaps>1</Hsp_gaps>
              <Hsp_align-len>64</Hsp_align-len>
              <Hsp_qseq>MSKGEELFTGVVPILVELDGDVNGHKFSVSGEGEGDATYGKLTLKFICTTGKLPVPWPTLVTTF</Hsp_qseq>
              <Hsp_hseq>MSKGEELFTGVVPILVELDGDVNGHKFSVSGEGEGDATYGKLTLKFICTTGKLPVPWPTLVTTF</Hsp_hseq>
              <Hsp_midline>MSKGEELFTGVVPILVELDGDVNGHKFSVSGEGEGDATYGKLTLKFICTTGKLPVPWPTLVTTF</Hsp_midline>
            </Hsp>
          </Hit_hsps>
        </Hit>
        <Hit>
          <Hit_num>2</Hit_num>
          <Hit_id>gi|999|sp|Q99999.1|TEST_X</Hit_id>
          <Hit_def>Unrelated protein</Hit_def>
          <Hit_accession>Q99999</Hit_accession>
          <Hit_len>100</Hit_len>
          <Hit_hsps>
            <Hsp>
              <Hsp_num>1</Hsp_num>
              <Hsp_bit-score>30.2</Hsp_bit-score>
              <Hsp_score>66</Hsp_score>
              <Hsp_evalue>4.0e-05</Hsp_evalue>
              <Hsp_query-from>10</Hsp_query-from>
              <Hsp_query-to>40</Hsp_query-to>
              <Hsp_hit-from>5</Hsp_hit-from>
              <Hsp_hit-to>35</Hsp_hit-to>
              <Hsp_identity>15</Hsp_identity>
              <Hsp_positive>20</Hsp_positive>
              <Hsp_gaps>2</Hsp_gaps>
              <Hsp_align-len>33</Hsp_align-len>
              <Hsp_qseq>ABC</Hsp_qseq>
              <Hsp_hseq>ABC</Hsp_hseq>
              <Hsp_midline>ABC</Hsp_midline>
            </Hsp>
          </Hit_hsps>
        </Hit>
      </Iteration_hits>
      <Iteration_stat>
        <Statistics>
          <Statistics_db-num>571000</Statistics_db-num>
        </Statistics>
      </Iteration_stat>
    </Iteration>
  </BlastOutput_iterations>
</BlastOutput>
"#;

    #[test]
    fn urls_are_encoded_and_built_for_every_service() {
        assert_eq!(encode_component("a b&c=d/e"), "a%20b%26c%3Dd%2Fe");
        assert_eq!(encode_component("ATGC-N_1.2~"), "ATGC-N_1.2~");
        let u = browser_search_url("blastp", "swissprot", "MSK GEEL");
        assert!(u.starts_with("https://blast.ncbi.nlm.nih.gov/Blast.cgi?PROGRAM=blastp&DATABASE=swissprot&PAGE_TYPE=BlastSearch"));
        assert!(u.ends_with("&QUERY=MSK%20GEEL"), "{}", u);
        assert_eq!(status_url("ABC123"), "https://blast.ncbi.nlm.nih.gov/Blast.cgi?CMD=Get&FORMAT_OBJECT=SearchInfo&RID=ABC123");
        assert!(result_xml_url("ABC123").contains("FORMAT_TYPE=XML&RID=ABC123"));
        assert!(delete_url("ABC123").contains("CMD=Delete&RID=ABC123"));
        assert!(efetch_url("NC_005816.1", false).contains("db=nuccore&id=NC_005816.1&rettype=gb&retmode=text"));
        assert!(efetch_url("P42212", true).contains("db=protein&id=P42212&rettype=fasta&retmode=text"));
        assert_eq!(uniprot_fasta_url("P42212"), "https://rest.uniprot.org/uniprotkb/P42212.fasta");
        assert_eq!(download_url(DownloadSource::UniProt, "P42212"), uniprot_fasta_url("P42212"));
        // every program points at an existing database kind and vice versa
        for p in PROGRAMS {
            let i = db_index(p.default_db, p.protein_db);
            assert_eq!(DATABASES[i].code, p.default_db, "default db of {}", p.code);
            assert_eq!(DATABASES[i].protein, p.protein_db);
        }
        // megablast is submitted to the URL API as blastn + MEGABLAST=on
        let f = submit_form_fields("megablast", "core_nt", "ACGT AC");
        assert!(f.contains(&("PROGRAM".to_string(), "blastn".to_string())));
        assert!(f.contains(&("MEGABLAST".to_string(), "on".to_string())));
        assert!(f.contains(&("QUERY".to_string(), "ACGT AC".to_string())));
        assert!(f.contains(&("DATABASE".to_string(), "core_nt".to_string())));
        assert!(f.contains(&("CMD".to_string(), "Put".to_string())));
        assert!(f.contains(&("TOOL".to_string(), "genecraft".to_string())));
        let f = submit_form_fields("blastn", "core_nt", "ACGT");
        assert!(f.contains(&("PROGRAM".to_string(), "blastn".to_string())));
        assert!(!f.iter().any(|(k, _)| k == "MEGABLAST"));
        assert!(submit_curl_args("blastp", "nr", "MSK").windows(2).any(|w| w[0] == "--data-urlencode" && w[1] == "PROGRAM=blastp"));
        assert_eq!(program_index("blastp"), 3);
        assert_eq!(program_index("nonsense"), 0);
        assert_eq!(PROGRAMS[program_index("blastn")].query, QueryKind::Nucleotide);
        assert_eq!(PROGRAMS[program_index("blastp")].query, QueryKind::Protein);
        assert_eq!(PROGRAMS[program_index("tblastn")].query, QueryKind::Protein);
        assert_eq!(PROGRAMS[program_index("blastx")].query, QueryKind::Nucleotide);
    }

    #[test]
    fn put_and_search_info_responses_are_parsed() {
        let t = parse_put_response(PUT_HTML).unwrap();
        assert_eq!(t.rid, "J98VU3KT016");
        assert_eq!(t.rtoe, 1);
        // a missing block or an error page is reported clearly
        let e = parse_put_response("<html><li class=\"error\">Invalid database name</li></html>").unwrap_err();
        assert!(e.contains("Invalid database name"), "{}", e);
        // the markup NCBI really sends: the message is nested inside a second error tag
        let real_err = "<ul><li class=\"error\"><p class=\"error\">Message ID#7 Error: Unrecognized program name: megablast</p></li></ul>";
        let e = parse_put_response(real_err).unwrap_err();
        assert!(e.contains("Message ID#7 Error: Unrecognized program name: megablast"), "{}", e);
        assert!(parse_put_response("<html>nothing</html>").is_err());

        assert_eq!(parse_search_info(SEARCH_WAITING), BlastState::Waiting);
        assert_eq!(parse_search_info(SEARCH_READY), BlastState::Ready);
        assert_eq!(parse_search_info("QBlastInfoBegin\n\tStatus=FAILED\nQBlastInfoEnd"), BlastState::Failed);
        assert_eq!(parse_search_info("QBlastInfoBegin\n\tStatus=UNKNOWN\nQBlastInfoEnd"), BlastState::Unknown);
        assert_eq!(parse_search_info("<html>???</html>"), BlastState::Unknown);
    }

    #[test]
    fn blast_xml_report_is_parsed_with_the_best_hsp_per_hit() {
        let r = parse_blast_xml(RESULT_XML).unwrap();
        assert_eq!(r.program, "blastp");
        assert_eq!(r.database, "swissprot");
        assert_eq!(r.query_len, 64);
        assert_eq!(r.hits.len(), 2);
        let h = &r.hits[0];
        assert_eq!(h.num, 1);
        assert_eq!(h.accession, "P42212");
        assert_eq!(h.definition, "Green fluorescent protein OS=Aequorea victoria & co OX=6100");
        assert_eq!(h.length, 238);
        assert_eq!(h.hsp_count, 2);
        // the second HSP has the higher bit score, so it describes the hit
        assert_eq!(h.bit_score, 120.5);
        assert_eq!(h.evalue, 1.2e-30);
        assert_eq!((h.identity, h.align_len, h.gaps), (60, 64, 1));
        assert_eq!((h.query_from, h.query_to, h.hit_from, h.hit_to), (1, 64, 1, 64));
        assert_eq!(h.qseq.len(), 64);
        assert!((h.identity_pct() - 93.75).abs() < 1e-9);
        assert!((h.query_cover_pct(64) - 100.0).abs() < 1e-9);
        let h2 = &r.hits[1];
        assert_eq!(h2.accession, "Q99999");
        assert_eq!(h2.hsp_count, 1);
        assert_eq!(h2.evalue, 4.0e-05);
        assert!((h2.query_cover_pct(64) - 48.4375).abs() < 1e-9);
        assert_eq!(h2.qseq, "ABC");
        // not an XML report
        assert!(parse_blast_xml("<!DOCTYPE html><html><body>still waiting</body></html>").is_err());
        // a report without hits still parses (with NCBI's message)
        let empty = "<BlastOutput><BlastOutput_program>blastn</BlastOutput_program><BlastOutput_iterations><Iteration><Iteration_message>No hits found</Iteration_message><Iteration_hits></Iteration_hits></Iteration></BlastOutput_iterations></BlastOutput>";
        let r = parse_blast_xml(empty).unwrap();
        assert!(r.hits.is_empty());
        assert_eq!(r.message, "No hits found");
        assert_eq!(r.program, "blastn");
    }

    #[test]
    fn formatting_helpers() {
        assert_eq!(format_evalue(1.2e-30), "1.2e-30");
        assert_eq!(format_evalue(4.0e-5), "4.0e-5");
        assert_eq!(format_evalue(0.001), "1.0e-3");
        assert_eq!(format_evalue(0.25), "0.25");
        assert_eq!(format_evalue(0.0), "0.0");
        let r = parse_blast_xml(RESULT_XML).unwrap();
        let text = format_report_text(&r);
        assert!(text.contains("NCBI BLAST: blastp vs swissprot"));
        assert!(text.contains("#1  P42212  Green fluorescent protein"));
        assert!(text.contains("E-value 1.2e-30"));
        assert!(text.contains("60/64 identities (94 %)"));
        assert!(text.contains("Query  MSKGEELFTG"));
        assert!(text.contains("Sbjct  MSKGEELFTG"));
        assert!(text.contains("Query 1-64, Subject 1-64"));
        // alignment is wrapped at the requested width
        let aln = format_alignment(&r.hits[0], 30);
        assert_eq!(aln.matches("Query  ").count(), 3);
        assert_eq!(aln.matches("Sbjct  ").count(), 3);
        // no gaps or sequences: an empty alignment block
        assert_eq!(format_alignment(&BlastHit::default(), 60), "");

        assert_eq!(parse_accessions("NC_005816.1, NM_005368; P42212\n bad!acc"), vec!["NC_005816.1", "NM_005368", "P42212"]);
        assert!(parse_accessions("  ,, ").is_empty());
        assert_eq!(shorten_remote_error("  <html>oops</html>"), "The server returned an error page instead of a sequence record.");
        assert_eq!(shorten_remote_error("Error: cannot get sequence"), "Error: cannot get sequence");
        assert!(shorten_remote_error("").contains("empty"));

        let gb = "LOCUS       NC_005816                96000 bp    DNA     circular BCT 01-JAN-2020\nORIGIN\n        1 atgc\n       21 ttaa\n//\n";
        assert_eq!(record_length(DownloadSource::NcbiNucleotide, gb), 8);
        let fasta = ">sp|P42212|GFP_AEQVI Green fluorescent protein\nMSKGEELFTG\nVVPILVELDG\n";
        assert_eq!(record_length(DownloadSource::UniProt, fasta), 20);
        assert_eq!(record_length(DownloadSource::NcbiProtein, fasta), 20);
        assert_eq!(DownloadSource::NcbiNucleotide.code(), "ncbi_nucleotide");
        assert_eq!(DownloadSource::from_code("uniprot"), DownloadSource::UniProt);
        assert_eq!(DownloadSource::from_code("ncbi_protein"), DownloadSource::NcbiProtein);
        assert_eq!(DownloadSource::from_code("ncbi_nucleotide"), DownloadSource::NcbiNucleotide);
        assert_eq!(DownloadSource::NcbiNucleotide.unit(), "bp");
        assert_eq!(DownloadSource::UniProt.unit(), "aa");
    }

    #[test]
    fn download_records_are_checked_against_error_bodies() {
        let gb = "LOCUS       NC_005816                96000 bp    DNA     circular BCT 01-JAN-2020\nORIGIN\n        1 atgc\n//\n";
        let runner = MockRunner::new(vec![ok(gb), ok("Error: cannot get sequence for id 123"), ok(">sp|P42212|GFP_AEQVI Green fluorescent protein\nMSKGEELFTG\n"), ok("  ")]);
        let r = download_record(&runner, DownloadSource::NcbiNucleotide, "NC_005816").unwrap();
        assert!(r.starts_with("LOCUS"));
        let e = download_record(&runner, DownloadSource::NcbiNucleotide, "BAD").unwrap_err();
        assert!(e.contains("Error: cannot get sequence"), "{}", e);
        let f = download_record(&runner, DownloadSource::UniProt, "P42212").unwrap();
        assert!(f.starts_with(">sp|P42212|"));
        let e = download_record(&runner, DownloadSource::NcbiProtein, "BAD").unwrap_err();
        assert!(e.contains("empty response"), "{}", e);
        let calls = runner.calls();
        assert!(calls[0].last().unwrap().contains("db=nuccore&id=NC_005816&rettype=gb"));
        assert!(calls[2].last().unwrap().ends_with("/uniprotkb/P42212.fasta"));
        assert!(calls[1].last().unwrap().contains("db=nuccore&id=BAD&rettype=gb"));
        assert!(calls[3].last().unwrap().contains("db=protein&id=BAD&rettype=fasta"));
    }

    #[test]
    fn protein_fasta_records_keep_every_amino_acid() {
        let fasta = ">sp|P42212|GFP_AEQVI Green fluorescent protein OS=Aequorea victoria\nMSKGEELFTG VVPILVELDG\nDVNGHKFSVS\n";
        let doc = protein_fasta_doc(fasta, "P42212.fasta").unwrap();
        assert_eq!(String::from_utf8_lossy(&doc.seq), "MSKGEELFTGVVPILVELDGDVNGHKFSVS");
        assert_eq!(doc.filename, "P42212.fasta");
        assert_eq!(doc.display_name(), "sp|P42212|GFP_AEQVI");
        assert_eq!(doc.notes.description, "Green fluorescent protein OS=Aequorea victoria");
        assert!(!doc.is_circular());
        assert!(protein_fasta_doc("MSKGEELFTG", "x.fasta").is_err());
        assert!(protein_fasta_doc(">empty header only", "x.fasta").is_err());
        let two = ">a\nMK\n>b\nVVV\n";
        assert_eq!(String::from_utf8_lossy(&protein_fasta_doc(two, "a.fasta").unwrap().seq), "MK");
    }

    #[test]
    fn run_blast_submits_polls_and_parses_the_report() {
        let runner = MockRunner::new(vec![ok(PUT_HTML), ok(SEARCH_WAITING), ok(SEARCH_READY), ok(RESULT_XML)]);
        let opts = BlastOptions { poll_interval: Duration::from_millis(0), max_wait: Duration::from_secs(60) };
        let cancel = AtomicBool::new(false);
        let seen = Mutex::new(Vec::new());
        let report = run_blast(&runner, "blastp", "swissprot", "MSKGEELFTG", &opts, &cancel, &|p| seen.lock().unwrap().push(p)).unwrap();
        assert_eq!(report.hits.len(), 2);
        let seen = seen.into_inner().unwrap();
        assert_eq!(seen.len(), 2, "submitted + one waiting poll: {:?}", seen);
        assert_eq!(seen[0], BlastProgress::Submitted { rid: "J98VU3KT016".to_string(), rtoe: 1 });
        assert!(matches!(seen[1], BlastProgress::Waiting { .. }));
        let calls = runner.calls();
        assert_eq!(calls.len(), 4);
        // the submit call posts the form fields
        let submit = &calls[0];
        assert!(submit.windows(2).any(|w| w[0] == "--data-urlencode" && w[1] == "CMD=Put"));
        assert!(submit.iter().any(|a| a == "PROGRAM=blastp"));
        assert!(submit.iter().any(|a| a == "DATABASE=swissprot"));
        assert!(submit.iter().any(|a| a == "QUERY=MSKGEELFTG"));
        assert_eq!(submit.last().unwrap(), BLAST_CGI);
        assert!(calls[1].last().unwrap().contains("FORMAT_OBJECT=SearchInfo&RID=J98VU3KT016"));
        assert!(calls[3].last().unwrap().contains("FORMAT_TYPE=XML&RID=J98VU3KT016"));
    }

    #[test]
    fn run_blast_reports_failures_timeouts_and_cancel() {
        let opts = BlastOptions { poll_interval: Duration::from_millis(0), max_wait: Duration::from_secs(0) };
        // curl cannot connect
        let runner = MockRunner::new(vec![Err("Could not run curl: No such file or directory".to_string())]);
        let e = run_blast(&runner, "blastn", "core_nt", "ATGC", &opts, &AtomicBool::new(false), &|_| {}).unwrap_err();
        assert!(e.contains("Could not run curl"), "{}", e);
        // curl exits with a network error
        let runner = MockRunner::new(vec![Ok(CmdOutput { status: 6, stdout: String::new(), stderr: "curl: (6) Could not resolve host: blast.ncbi.nlm.nih.gov".to_string() })]);
        let e = run_blast(&runner, "blastn", "core_nt", "ATGC", &opts, &AtomicBool::new(false), &|_| {}).unwrap_err();
        assert!(!e.is_empty());
        // NCBI reports the search as failed
        let runner = MockRunner::new(vec![ok(PUT_HTML), ok("QBlastInfoBegin\nStatus=FAILED\nQBlastInfoEnd")]);
        let e = run_blast(&runner, "blastn", "core_nt", "ATGC", &opts, &AtomicBool::new(false), &|_| {}).unwrap_err();
        assert!(e.contains("could not complete"), "{}", e);
        // the search never becomes ready: the zero max_wait turns the first poll into a timeout
        let runner = MockRunner::new(vec![ok(PUT_HTML), ok(SEARCH_WAITING)]);
        let e = run_blast(&runner, "blastn", "core_nt", "ATGC", &opts, &AtomicBool::new(false), &|_| {}).unwrap_err();
        assert!(e.contains("Timed out"), "{}", e);
        // already cancelled: stops before polling and asks NCBI to delete the search
        let runner = MockRunner::new(vec![ok(PUT_HTML), ok("deleted")]);
        let cancel = AtomicBool::new(true);
        let e = run_blast(&runner, "blastn", "core_nt", "ATGC", &opts, &cancel, &|_| {}).unwrap_err();
        assert!(e.contains("cancelled"), "{}", e);
        let calls = runner.calls();
        assert_eq!(calls.len(), 2);
        assert!(calls[1].last().unwrap().contains("CMD=Delete&RID=J98VU3KT016"));
    }

    struct MsaMockRunner {
        replies: Mutex<Vec<Result<CmdOutput, String>>>,
        calls: Mutex<Vec<(String, Vec<String>)>>,
    }

    impl MsaMockRunner {
        fn new(replies: Vec<Result<CmdOutput, String>>) -> Self {
            MsaMockRunner { replies: Mutex::new(replies), calls: Mutex::new(Vec::new()) }
        }
        fn calls(&self) -> Vec<(String, Vec<String>)> {
            self.calls.lock().unwrap().clone()
        }
    }

    impl Runner for MsaMockRunner {
        fn run(&self, program: &str, args: &[String]) -> Result<CmdOutput, String> {
            self.calls.lock().unwrap().push((program.to_string(), args.to_vec()));
            if program == "curl" {
                if let Some(pos) = args.iter().position(|a| a == "-o") {
                    if let Some(p) = args.get(pos + 1) {
                        let _ = std::fs::write(p, b"fake tar");
                    }
                }
            } else if program == "tar" {
                // emulate unpacking the archive into the -C directory
                if let Some(pos) = args.iter().position(|a| a == "-C") {
                    if let Some(d) = args.get(pos + 1) {
                        let d = std::path::Path::new(d);
                        let _ = std::fs::write(d.join("uniref.a3m"), b">query\nMKTAYIAK\n>hit1 desc\nMKkTAYIAK\n>hit2\nM-TAYIAQ\n");
                        let _ = std::fs::write(d.join("bfd.mgnify30.metaeuk30.smag30.a3m"), b">query\nMKTAYIAK\n");
                    }
                }
            }
            self.replies.lock().unwrap().remove(0)
        }
        fn which(&self, _program: &str) -> bool {
            true
        }
    }

    #[test]
    fn colabfold_msa_ticket_status_and_a3m_parsing() {
        // ticket JSON
        let t = parse_msa_ticket("{\"id\":\"5QT2BBe6\",\"status\":\"PENDING\"}").unwrap();
        assert_eq!(t.id, "5QT2BBe6");
        assert!(parse_msa_ticket("<html>error</html>").is_err());
        assert!(parse_msa_ticket("{\"id\":\"../etc\"}").is_err(), "path characters are rejected");
        // status JSON
        assert_eq!(parse_msa_status("{\"id\":\"x\",\"status\":\"PENDING\"}"), MsaState::Pending);
        assert_eq!(parse_msa_status("{\"id\":\"x\",\"status\":\"RUNNING\"}"), MsaState::Running);
        assert_eq!(parse_msa_status("{\"id\":\"x\",\"status\":\"COMPLETE\"}"), MsaState::Complete);
        assert!(matches!(parse_msa_status("{\"status\":\"ERROR\"}"), MsaState::Failed(_)));
        assert!(matches!(parse_msa_status("Job is not complete"), MsaState::Failed(_)));
        assert!(matches!(parse_msa_status("{\"status\":\"RATELIMIT\"}"), MsaState::Failed(w) if w.contains("rate limit")));
        // a3m: lowercase insertions dropped, first header token kept, mismatched lengths dropped
        let a3m = ">query some description\nMKTAYIAK\n>hit1 ref|X\nMKkTAYIAK\n>hit2\nM-TAYIAQ\n>bad\nMK\n";
        let (names, rows) = parse_a3m(a3m, 0);
        assert_eq!(names, vec!["query", "hit1", "hit2"]);
        assert_eq!(rows[0], b"MKTAYIAK".to_vec());
        assert_eq!(rows[1], b"MKTAYIAK".to_vec());
        assert_eq!(rows[2], b"M-TAYIAQ".to_vec());
        // the cap keeps the query first
        let (names, rows) = parse_a3m(a3m, 2);
        assert_eq!(names.len(), 2);
        assert_eq!(rows.len(), 2);
        assert_eq!(names[0], "query");
        assert!(parse_a3m("", 10).0.is_empty());
        // the FASTA header is one token
        assert_eq!(msa_fasta("my protein", b"MKTAY"), ">my_protein\nMKTAY\n");
    }

    #[test]
    fn colabfold_msa_job_runs_through_curl_and_tar() {
        let dir = std::env::temp_dir().join(format!("genecraft-msa-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let runner = MsaMockRunner::new(vec![
            ok("{\"id\":\"TICKET1\",\"status\":\"PENDING\"}"),
            ok("{\"id\":\"TICKET1\",\"status\":\"RUNNING\"}"),
            ok("{\"id\":\"TICKET1\",\"status\":\"COMPLETE\"}"),
            ok(""),
            ok(""),
        ]);
        let opts = MsaOptions { poll_interval: Duration::from_millis(1), max_wait: Duration::from_secs(30) };
        let events = std::cell::RefCell::new(Vec::new());
        let got = run_colabfold_msa(&runner, ">q\nMKTAYIAK\n", &dir, &opts, &AtomicBool::new(false), &|p| events.borrow_mut().push(p)).unwrap();
        let events = events.into_inner();
        assert_eq!(got.ticket, "TICKET1");
        assert_eq!(got.a3m_files.len(), 2);
        assert_eq!(got.a3m_files[0].0, "uniref.a3m", "uniref.a3m is listed first");
        assert!(got.a3m_files[1].0.starts_with("bfd."));
        assert!(matches!(events[0], MsaProgress::Submitted { .. }));
        assert!(events.iter().any(|e| matches!(e, MsaProgress::Waiting { .. })));
        assert!(matches!(events.last(), Some(MsaProgress::Downloading { .. })));
        // the download went to a file with curl -o, never through stdout, then tar -xzf unpacked it
        let calls = runner.calls();
        let curl_dl = calls.iter().find(|(p, a)| p == "curl" && a.iter().any(|x| x == "-o")).expect("curl -o download call");
        assert!(curl_dl.1.last().unwrap().ends_with("/result/download/TICKET1"), "{:?}", curl_dl.1);
        let tar_call = calls.iter().find(|(p, a)| p == "tar").expect("tar call");
        assert_eq!(tar_call.1[0], "-xzf");
        // the query went as a urlencoded form field to /ticket/msa
        let submit = &calls[0];
        assert!(submit.0 == "curl" && submit.1.last().unwrap().ends_with("/ticket/msa"));
        assert!(submit.1.windows(2).any(|w| w[0] == "--data-urlencode" && w[1] == "q=>q\nMKTAYIAK\n"));
        // the parsed alignment from the unpacked uniref.a3m has the query and both hits
        let text = std::fs::read_to_string(&got.a3m_files[0].1).unwrap();
        let (names, rows) = parse_a3m(&text, 100);
        assert_eq!(names, vec!["query", "hit1", "hit2"]);
        assert_eq!(rows.len(), 3);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn colabfold_msa_job_errors_are_reported() {
        let dir = std::env::temp_dir().join(format!("genecraft-msa-test-err-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let opts = MsaOptions { poll_interval: Duration::from_millis(1), max_wait: Duration::from_secs(30) };
        // the server reports a failure
        let runner = MsaMockRunner::new(vec![ok("{\"id\":\"T\",\"status\":\"PENDING\"}"), ok("{\"status\":\"ERROR\"}")]);
        let e = run_colabfold_msa(&runner, ">q\nMK\n", &dir, &opts, &AtomicBool::new(false), &|_| {}).unwrap_err();
        assert!(e.contains("could not complete"), "{}", e);
        // cancelled before the first poll
        let runner = MsaMockRunner::new(vec![ok("{\"id\":\"T\",\"status\":\"PENDING\"}")]);
        let e = run_colabfold_msa(&runner, ">q\nMK\n", &dir, &opts, &AtomicBool::new(true), &|_| {}).unwrap_err();
        assert!(e.contains("cancelled"), "{}", e);
        // timeout when it never completes
        let runner = MsaMockRunner::new(vec![ok("{\"id\":\"T\",\"status\":\"PENDING\"}"), ok("{\"status\":\"RUNNING\"}")]);
        let timeout = MsaOptions { poll_interval: Duration::from_millis(1), max_wait: Duration::from_millis(0) };
        let e = run_colabfold_msa(&runner, ">q\nMK\n", &dir, &timeout, &AtomicBool::new(false), &|_| {}).unwrap_err();
        assert!(e.contains("Timed out"), "{}", e);
        // the download fails with a network error
        let runner = MsaMockRunner::new(vec![
            ok("{\"id\":\"T\",\"status\":\"PENDING\"}"),
            ok("{\"status\":\"COMPLETE\"}"),
            Ok(CmdOutput { status: 6, stdout: String::new(), stderr: "curl: (6) Could not resolve host: api.colabfold.com".to_string() }),
        ]);
        let e = run_colabfold_msa(&runner, ">q\nMK\n", &dir, &opts, &AtomicBool::new(false), &|_| {}).unwrap_err();
        assert!(!e.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }
    #[test]
    fn uniprot_rcsb_and_addgene_answer_parsers() {
        // UniProt TSV: header + one row per hit
        let tsv = "Entry\tEntry Name\tProtein names\tOrganism\tLength\nP42212\tGFP_AEQVI\tGreen fluorescent protein\tAequorea victoria (Water jellyfish)\t238\nQ8W4P9\tTT9_ARATH\tProtein TRANSPARENT TESTA 9\tArabidopsis thaliana\t837\n";
        let hits = parse_uniprot_search(tsv);
        assert_eq!(hits.len(), 2);
        assert_eq!(hits[0].id, "P42212");
        assert_eq!(hits[0].title, "Green fluorescent protein");
        assert_eq!(hits[0].detail, "Aequorea victoria (Water jellyfish) · 238 aa");
        assert!(parse_uniprot_search("Entry\tEntry Name\tProtein names\tOrganism\tLength\n").is_empty());
        assert!(uniprot_search_url("green fluorescent", 25).contains("query=green%20fluorescent"));
        assert!(uniprot_search_url("x", 25).contains("format=tsv"));

        // RCSB: the request bodies are valid JSON with the expected fields
        let body = rcsb_search_payload("green fluorescent protein", 5);
        let v = crate::json::parse_json(&body).unwrap();
        assert_eq!(v.get("query").and_then(|q| q.get("parameters")).and_then(|p| p.get("value")).and_then(|x| x.as_str()), Some("green fluorescent protein"));
        assert_eq!(v.get("return_type").and_then(|x| x.as_str()), Some("entry"));
        assert_eq!(v.get("request_options").and_then(|r| r.get("paginate")).and_then(|p| p.get("rows")).and_then(|x| x.as_u64()), Some(5));
        let g = rcsb_graphql_payload(&["1B9C".to_string(), "2RH7".to_string()]);
        let gv = crate::json::parse_json(&g).unwrap();
        let q = gv.get("query").and_then(|x| x.as_str()).unwrap();
        assert!(q.contains("entry_ids:[\"1B9C\",\"2RH7\"]") && q.contains("struct{title}"), "{}", q);
        // RCSB: search answer (ids in order, total count), empty answer = no hits
        let sj = r#"{"query_id":"q","result_type":"entry","total_count":1506,"result_set":[{"identifier":"1B9C","score":1.0},{"identifier":"2RH7","score":0.9}]}"#;
        let (ids, total) = parse_rcsb_search(sj).unwrap();
        assert_eq!(ids, vec!["1B9C", "2RH7"]);
        assert_eq!(total, Some(1506));
        assert_eq!(parse_rcsb_search("").unwrap(), (Vec::new(), Some(0)));
        let gj = r#"{"data":{"entries":[{"rcsb_id":"1B9C","struct":{"title":"Green Fluorescent Protein Mutant"},"rcsb_entry_info":{"polymer_entity_count":1}}]}}"#;
        let info = parse_rcsb_graphql(gj);
        assert_eq!(info, vec![("1B9C".to_string(), "Green Fluorescent Protein Mutant".to_string(), 1)]);

        // Addgene search page
        let item = |id: &str, name: &str, purpose: &str, dep: &str| {
            format!(
                "<div id=\"Plasmids-{id}\" class=\"search-result-item\"><h2><span><a href=\"/{id}/\">{name}</a></span></h2>\
                 <div class=\"row\"><div class=\"col-sm-3 field\"><span class=\"field-label\">Purpose</span></div><div class=\"col-sm-9 col-md-10\">{purpose}</div></div>\
                 <div class=\"row\"><div class=\"col-sm-3 field\"><span class=\"field-label\">Depositor</span></div><div class=\"col-sm-9 col-md-10\"><a href = \"/X/\" >{dep}</a></div></div></div>"
            )
        };
        let html = format!(
            "<h1>Plasmids:\n 24,380 results for \"<span>EGFP</span>\"</h1><ol>{}{}</ol>",
            item("13031", "pcDNA3-EGFP", "Mammalian expression vector for cloning your gene fused to EGFP", "Doug Golenbock"),
            item("14430", "pEGFP-N1 &amp; co", "Empty backbone &quot;test&quot;", "Someone"),
        );
        let res = parse_addgene_search(&html);
        assert_eq!(res.total, Some(24380));
        assert_eq!(res.hits.len(), 2);
        assert_eq!(res.hits[0].id, "13031");
        assert_eq!(res.hits[0].title, "pcDNA3-EGFP");
        assert_eq!(res.hits[0].detail, "Mammalian expression vector for cloning your gene fused to EGFP · deposited by Doug Golenbock");
        assert_eq!(res.hits[1].title, "pEGFP-N1 & co", "HTML entities are decoded");
        assert!(res.hits[1].detail.starts_with("Empty backbone \"test\""));
        // sequence object id and the file-collection answer
        assert_eq!(parse_addgene_sequence_id("<a id=\"sequence-avatar-513020\" href=\"/browse/sequence/513020/\">"), Some("513020".to_string()));
        assert_eq!(parse_addgene_sequence_id("<p>no sequence</p>"), None);
        assert_eq!(parse_addgene_collection("{\"inProgress\":false,\"genbankUrl\":\"https://sequences.addgene.org/x.gbk\"}").unwrap(), "https://sequences.addgene.org/x.gbk");
        assert!(parse_addgene_collection("{\"inProgress\":true}").is_err());
    }

    #[test]
    fn rcsb_and_addgene_downloads_go_through_curl() {
        // RCSB: the entry FASTA is validated
        let runner = MockRunner::new(vec![ok(">1B9C_1|Chains A|GFP\nASKGEELFTG\n")]);
        let fasta = rcsb_download_record(&runner, "1b9c").unwrap();
        assert!(fasta.starts_with(">1B9C_1"));
        assert!(runner.calls()[0].last().unwrap().ends_with("/fasta/entry/1B9C"), "{:?}", runner.calls()[0]);
        assert!(rcsb_download_record(&MockRunner::new(vec![]), "12").unwrap_err().contains("4-character"));
        let runner = MockRunner::new(vec![ok("<html>error page</html>")]);
        assert!(rcsb_download_record(&runner, "1B9C").is_err());

        // Addgene: sequences page → file-collection API → GenBank link
        let seq_page = "<div id=\"sequence-avatar-513020\"><a href=\"/browse/sequence/513020/\">Analyze</a></div>";
        let runner = MockRunner::new(vec![
            ok(seq_page),
            ok("{\"seqObjectId\":\"513020\",\"inProgress\":false,\"genbankUrl\":\"https://sequences.addgene.org/x.gbk\"}"),
            ok("LOCUS       SYNTHETIC                5000 bp    DNA     circular SYN 01-JAN-2020\nORIGIN\n"),
        ]);
        let gb = addgene_download_record(&runner, "#13031").unwrap();
        assert!(gb.contains("LOCUS"));
        let calls = runner.calls();
        assert_eq!(calls.len(), 3);
        assert_eq!(calls[0].last().unwrap(), "https://www.addgene.org/13031/sequences/");
        assert_eq!(calls[1].last().unwrap(), "https://www.addgene.org/api/get-sequence-file-collection/513020/");
        assert_eq!(calls[2].last().unwrap(), "https://sequences.addgene.org/x.gbk");
        // the CDN answering Not Found is reported as such
        let runner = MockRunner::new(vec![
            ok(seq_page),
            ok("{\"genbankUrl\":\"https://sequences.addgene.org/x.gbk\"}"),
            ok("Not Found"),
        ]);
        let e = addgene_download_record(&runner, "13031").unwrap_err();
        assert!(e.contains("Not Found") && e.contains("13031"), "{}", e);
        // a plasmid without a published sequence
        let runner = MockRunner::new(vec![ok("<p>no sequence</p>")]);
        assert!(addgene_download_record(&runner, "13031").unwrap_err().contains("no sequence"));
    }

    #[test]
    fn search_dispatches_to_each_database() {
        // UniProt: one GET with the TSV query
        let runner = MockRunner::new(vec![ok("Entry\tEntry Name\tProtein names\tOrganism\tLength\nP42212\tGFP_AEQVI\tGreen fluorescent protein\tAequorea victoria\t238\n")]);
        let res = search(&runner, SearchDb::UniProt, "gfp", 5).unwrap();
        assert_eq!(res.hits.len(), 1);
        assert!(runner.calls()[0].last().unwrap().contains("rest.uniprot.org/uniprotkb/search"));
        // RCSB: search POST then GraphQL POST
        let runner = MockRunner::new(vec![
            ok("{\"total_count\":2,\"result_set\":[{\"identifier\":\"1B9C\"},{\"identifier\":\"2RH7\"}]}"),
            ok("{\"data\":{\"entries\":[{\"rcsb_id\":\"1B9C\",\"struct\":{\"title\":\"GFP\"},\"rcsb_entry_info\":{\"polymer_entity_count\":2}},{\"rcsb_id\":\"2RH7\",\"struct\":{\"title\":\"Renilla GFP\"},\"rcsb_entry_info\":{\"polymer_entity_count\":1}}]}}"),
        ]);
        let res = search(&runner, SearchDb::RcsbPdb, "gfp", 5).unwrap();
        assert_eq!(res.total, Some(2));
        assert_eq!(res.hits[0].title, "GFP");
        assert_eq!(res.hits[0].detail, "structure · 2 chain(s)");
        assert_eq!(res.hits[1].id, "2RH7");
        let calls = runner.calls();
        assert_eq!(calls.len(), 2);
        assert!(calls[0].contains(&"--data-raw".to_string()) && calls[0].last().unwrap() == RCSB_SEARCH_URL);
        assert_eq!(calls[1].last().unwrap(), RCSB_GRAPHQL_URL);
        // RCSB with no hits: the empty search answer stops after one call
        let runner = MockRunner::new(vec![ok("")]);
        let res = search(&runner, SearchDb::RcsbPdb, "zzzzzz", 5).unwrap();
        assert!(res.hits.is_empty());
        assert_eq!(runner.calls().len(), 1);
        // Addgene: one GET of the search page
        let runner = MockRunner::new(vec![ok("<h1>Plasmids: 1 results for \"x\"</h1><div id=\"Plasmids-7\" class=\"search-result-item\"><a href=\"/7/\">pX</a></div>")]);
        let res = search(&runner, SearchDb::Addgene, "x", 20).unwrap();
        assert_eq!(res.hits[0].id, "7");
        assert_eq!(res.total, Some(1));
        // an empty query never reaches the network
        let runner = MockRunner::new(vec![]);
        assert!(search(&runner, SearchDb::UniProt, "   ", 5).is_err());
        assert!(runner.calls().is_empty());
    }

    #[test]
    fn interpro_entries_are_parsed_into_domain_hits() {
        let json = r#"{"count":3,"next":null,"results":[
          {"metadata":{"accession":"PF01353","name":"Green fluorescent protein","source_database":"pfam","type":"domain","integrated":"IPR011584"},
           "proteins":[{"accession":"p42212","protein_length":238,"source_database":"reviewed","organism":"6100","entry_protein_locations":[{"fragments":[{"start":13,"end":227,"dc-status":"CONTINUOUS"}],"representative":false,"model":"PF01353","score":2.8e-60}]}]},
          {"metadata":{"accession":"IPR000786","name":"Green fluorescent protein, GFP","source_database":"interpro","type":"family","integrated":null},
           "proteins":[{"accession":"p42212","protein_length":238,"source_database":"reviewed","organism":"6100","entry_protein_locations":[{"fragments":[{"start":3,"end":27},{"start":28,"end":48}],"representative":false,"model":null,"score":null}]}]},
          {"metadata":{"accession":"SSF54511","name":"GFP-like","source_database":"ssf","type":"homologous_superfamily","integrated":"IPR009017"},
           "proteins":[{"accession":"p42212","protein_length":238,"source_database":"reviewed","organism":"6100","entry_protein_locations":[{"fragments":[{"start":2,"end":228}],"representative":false,"model":"0040194","score":1.42e-78}]}]}
        ]}"#;
        let (hits, next) = parse_interpro_entries(json).unwrap();
        assert!(next.is_none());
        assert_eq!(hits.len(), 3);
        // integrated InterPro entries come first, then member databases by position
        assert_eq!(hits[0].accession, "IPR000786");
        assert_eq!(hits[0].source, "interpro");
        assert_eq!(hits[0].kind, "family");
        assert_eq!(hits[0].ranges, vec![(3, 48)], "fragments of one location are joined to their span");
        assert_eq!(hits[0].score, None);
        // member databases follow by first position: SSF at 2, Pfam at 13
        assert_eq!(hits[1].accession, "SSF54511");
        assert_eq!(hits[2].accession, "PF01353");
        assert_eq!(hits[2].source, "pfam");
        assert_eq!(hits[2].integrated, "IPR011584");
        assert_eq!(hits[2].ranges, vec![(13, 227)]);
        assert!((hits[2].score.unwrap() - 2.8e-60).abs() < 1e-65);
        // the pagination link is returned
        let (_, next) = parse_interpro_entries(r#"{"count":3,"next":"https://www.ebi.ac.uk/interpro/api/entry/all/protein/uniprot/P42212/?page=2","results":[]}"#).unwrap();
        assert!(next.unwrap().ends_with("page=2"));
        // an HTML error page is an error, not an empty hit list
        assert!(parse_interpro_entries("<html>oops</html>").is_err());
        assert_eq!(domain_source_label("pfam"), "Pfam");
        assert_eq!(domain_source_label("interpro"), "InterPro");
    }

    #[test]
    fn interpro_lookup_validates_the_accession_and_follows_next_pages() {
        let page1 = r#"{"next":"https://www.ebi.ac.uk/interpro/api/entry/all/protein/uniprot/P42212/?page=2","results":[{"metadata":{"accession":"PF01353","name":"GFP","source_database":"pfam","type":"domain","integrated":"IPR011584"},"proteins":[{"entry_protein_locations":[{"fragments":[{"start":13,"end":227}],"score":2.8e-60}]}]}]}"#;
        let page2 = r#"{"next":null,"results":[{"metadata":{"accession":"IPR000786","name":"GFP family","source_database":"interpro","type":"family","integrated":null},"proteins":[{"entry_protein_locations":[{"fragments":[{"start":3,"end":238}]}]}]}]}"#;
        let runner = MockRunner::new(vec![ok(page1), ok(page2)]);
        let hits = interpro_lookup(&runner, " p42212 ").unwrap();
        assert_eq!(hits.len(), 2);
        assert_eq!(hits[0].accession, "IPR000786", "integrated entry first after merging pages");
        assert_eq!(hits[1].accession, "PF01353", "only member-database hit");
        let calls = runner.calls();
        assert_eq!(calls.len(), 2);
        assert!(calls[0].last().unwrap().contains("/entry/all/protein/uniprot/P42212/"), "{:?}", calls[0].last());
        assert!(calls[1].last().unwrap().ends_with("page=2"));
        // a non-accession never reaches the network
        let runner = MockRunner::new(vec![]);
        let e = interpro_lookup(&runner, "not an accession!").unwrap_err();
        assert!(e.contains("not a UniProt accession"), "{}", e);
        assert!(runner.calls().is_empty());
        // an error page is reported
        let runner = MockRunner::new(vec![ok("<html>upstream error</html>")]);
        assert!(interpro_lookup(&runner, "P42212").is_err());
    }

    #[test]
    fn uniprot_accessions_are_found_in_protein_records_and_feature_cross_references() {
        assert!(is_uniprot_accession("P42212"));
        assert!(is_uniprot_accession("A0A2N2AV28"));
        assert!(!is_uniprot_accession("P4221"), "too short");
        assert!(!is_uniprot_accession("p42212"), "lower case");
        assert!(!is_uniprot_accession("NC_005816"), "underscore");
        assert_eq!(find_uniprot_accession("sp|P42212|GFP_AEQVI"), Some("P42212".to_string()));
        assert_eq!(find_uniprot_accession("GFP (Q8W4P9)"), Some("Q8W4P9".to_string()));
        assert_eq!(find_uniprot_accession("no accession here"), None);
        // a protein document carries the accession in its label (downloaded UniProt FASTA)
        let mut p = crate::model::DnaDoc::new(1, "sp|P42212|GFP_AEQVI.fasta", b"MSKGEELFTG".to_vec());
        p.is_protein = true;
        p.notes.custom_label = "sp|P42212|GFP_AEQVI".to_string();
        assert_eq!(uniprot_accession_of(&p), Some("P42212".to_string()));
        // a DNA document: the feature's db_xref qualifier (UniProtKB:P42212)
        let gb = "LOCUS       TEST                     30 bp    DNA     linear   UNK 01-JAN-2020\nFEATURES             Location/Qualifiers\n     CDS             1..30\n                     /db_xref=\"UniProtKB:P42212\"\nORIGIN\n        1 atggctgctg ctgctgctgc tgctgctgct\n//\n";
        let doc = crate::io_seq::read_any(gb.as_bytes(), "x.gb").unwrap();
        assert_eq!(uniprot_accession_of(&doc), Some("P42212".to_string()));
        let plain = crate::model::DnaDoc::new(3, "plain.dna", b"ACGTACGTACGT".to_vec());
        assert_eq!(uniprot_accession_of(&plain), None);
    }

}
