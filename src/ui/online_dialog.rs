//! Online Tools dialog: NCBI BLAST searches (nucleotide and protein), the SWISS-MODEL
//! homology-modelling hand-off and sequence downloads from NCBI / UniProt.
//!
//! Network work runs on worker threads with `curl` via [`genecraft::online`]; the dialog polls
//! their channels and never blocks the UI thread.

use super::dialogs::{field_label, modal, status_box};
use super::theme;
use super::Action;
use eframe::egui::{self, Align, Layout, RichText, Sense, Stroke, Ui};
use genecraft::i18n::{t, tf};
use genecraft::model::DnaDoc;
use genecraft::online::{
    self, BlastOptions, BlastProgress, BlastReport, DownloadSource, QueryKind, SearchDb, SearchResults, DATABASES, DOWNLOAD_SOURCES, PROGRAMS, SEARCH_DBS,
};
use genecraft::sequtil;
use genecraft::upgrade::SystemRunner;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Longest query sent to NCBI BLAST from here (residues).
pub const MAX_QUERY_LEN: usize = 100_000;
/// Queries up to this many characters are put into the NCBI web-form URL; longer ones are
/// copied to the clipboard instead so the link stays a reasonable length.
pub const BROWSER_URL_QUERY_LIMIT: usize = 2000;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum OnlineTab {
    Blast,
    SwissModel,
    Download,
    Search,
    Interpro,
}

impl OnlineTab {
    pub fn from_name(s: &str) -> OnlineTab {
        match s {
            "swissmodel" | "swiss_model" | "swiss" | "model" | "homology_model" => OnlineTab::SwissModel,
            "download" | "downloads" | "fetch" | "download_sequence" | "ncbi_download" => OnlineTab::Download,
            "search" | "database" | "databases" | "database_search" | "uniprot" | "rcsb" | "rcsb_pdb" | "addgene" => OnlineTab::Search,
            "interpro" | "interpro_domains" | "domains" | "pfam" | "domain_search" => OnlineTab::Interpro,
            _ => OnlineTab::Blast,
        }
    }
}

// ---------------------------------------------------------------------
// Background jobs
// ---------------------------------------------------------------------

enum BlastMsg {
    Submitted { rid: String, rtoe: u64 },
    Waiting { rid: String, #[allow(dead_code)] waited_secs: u64 },
    Done(Result<BlastReport, String>),
}

/// A BLAST search running on a worker thread. Dropping it cancels the search.
pub struct BlastJob {
    rx: Receiver<BlastMsg>,
    cancel: Arc<AtomicBool>,
    pub program_idx: usize,
    pub database_idx: usize,
    pub rid: Option<String>,
    pub rtoe: u64,
    pub started: Instant,
}

impl Drop for BlastJob {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

enum DownloadMsg {
    Started { accession: String },
    Record { source: DownloadSource, accession: String, text: String },
    Failed { accession: String, error: String },
    Finished,
}

/// A batch of sequence downloads running on a worker thread. Dropping it stops the batch
/// after the request in flight.
pub struct DownloadJob {
    rx: Receiver<DownloadMsg>,
    cancel: Arc<AtomicBool>,
    pub total: usize,
    pub done: usize,
    pub current: String,
}

impl Drop for DownloadJob {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

fn spawn_blast_job(program_idx: usize, database_idx: usize, query: String) -> BlastJob {
    let (tx, rx) = mpsc::channel::<BlastMsg>();
    let cancel = Arc::new(AtomicBool::new(false));
    let c2 = cancel.clone();
    let program = PROGRAMS[program_idx].code.to_string();
    let database = DATABASES[database_idx].code.to_string();
    std::thread::spawn(move || {
        let runner = SystemRunner;
        let opts = BlastOptions::default();
        let res = online::run_blast(&runner, &program, &database, &query, &opts, &c2, &|p| {
            let msg = match p {
                BlastProgress::Submitted { rid, rtoe } => BlastMsg::Submitted { rid, rtoe },
                BlastProgress::Waiting { rid, waited_secs } => BlastMsg::Waiting { rid, waited_secs },
            };
            let _ = tx.send(msg);
        });
        let _ = tx.send(BlastMsg::Done(res));
    });
    BlastJob { rx, cancel, program_idx, database_idx, rid: None, rtoe: 0, started: Instant::now() }
}

fn spawn_download_job(source: DownloadSource, accessions: Vec<String>) -> DownloadJob {
    let (tx, rx) = mpsc::channel::<DownloadMsg>();
    let cancel = Arc::new(AtomicBool::new(false));
    let c2 = cancel.clone();
    let total = accessions.len();
    std::thread::spawn(move || {
        let runner = SystemRunner;
        for acc in accessions {
            if c2.load(Ordering::Relaxed) {
                break;
            }
            let _ = tx.send(DownloadMsg::Started { accession: acc.clone() });
            match online::download_record(&runner, source, &acc) {
                Ok(text) => {
                    let _ = tx.send(DownloadMsg::Record { source, accession: acc, text });
                }
                Err(error) => {
                    let _ = tx.send(DownloadMsg::Failed { accession: acc, error });
                }
            }
        }
        let _ = tx.send(DownloadMsg::Finished);
    });
    DownloadJob { rx, cancel, total, done: 0, current: String::new() }
}

/// Most hits a database search asks for.
pub const SEARCH_ROWS: usize = 20;

/// A database search running on a worker thread. Dropping it ignores the late answer.
pub struct SearchJob {
    rx: Receiver<Result<SearchResults, String>>,
    cancel: Arc<AtomicBool>,
}

impl Drop for SearchJob {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

fn spawn_search_job(db: SearchDb, query: String, rows: usize) -> SearchJob {
    let (tx, rx) = mpsc::channel();
    let cancel = Arc::new(AtomicBool::new(false));
    let c2 = cancel.clone();
    std::thread::spawn(move || {
        let runner = SystemRunner;
        let res = online::search(&runner, db, &query, rows);
        if !c2.load(Ordering::Relaxed) {
            let _ = tx.send(res);
        }
    });
    SearchJob { rx, cancel }
}

/// Take the answer of a finished search (or the stop of the worker) into the dialog state.
fn poll_search(st: &mut OnlineState) {
    let mut done: Option<Result<SearchResults, String>> = None;
    let mut clear = false;
    if let Some(job) = st.search_job.as_ref() {
        match job.rx.try_recv() {
            Ok(res) => {
                done = Some(res);
                clear = true;
            }
            Err(TryRecvError::Empty) => {}
            Err(TryRecvError::Disconnected) => {
                clear = true;
                done = Some(Err(t("The search stopped unexpectedly.").to_string()));
            }
        }
    }
    if clear {
        st.search_job = None;
    }
    if let Some(res) = done {
        match res {
            Ok(r) => {
                st.search_results = Some(r);
                st.search_error = None;
            }
            Err(e) => {
                st.search_error = Some(e);
                st.search_results = None;
            }
        }
    }
}

fn start_search(st: &mut OnlineState) {
    let q = st.search_query.trim().to_string();
    if q.is_empty() || st.search_job.is_some() {
        return;
    }
    let db = SEARCH_DBS[st.search_db.min(SEARCH_DBS.len() - 1)].0;
    st.search_error = None;
    st.search_results = None;
    st.search_job = Some(spawn_search_job(db, q, SEARCH_ROWS));
}

/// An InterPro domain lookup running on a worker thread. Dropping it ignores the late answer.
pub struct InterproJob {
    rx: Receiver<Result<Vec<online::DomainHit>, String>>,
    cancel: Arc<AtomicBool>,
}

impl Drop for InterproJob {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

fn spawn_interpro_job(accession: String) -> InterproJob {
    let (tx, rx) = mpsc::channel();
    let cancel = Arc::new(AtomicBool::new(false));
    let c2 = cancel.clone();
    std::thread::spawn(move || {
        let runner = SystemRunner;
        let res = online::interpro_lookup(&runner, &accession);
        if !c2.load(Ordering::Relaxed) {
            let _ = tx.send(res);
        }
    });
    InterproJob { rx, cancel }
}

/// Take the answer of a finished InterPro lookup (or the stop of the worker) into the state.
fn poll_interpro(st: &mut OnlineState) {
    let mut done: Option<Result<Vec<online::DomainHit>, String>> = None;
    let mut clear = false;
    if let Some(job) = st.interpro_job.as_ref() {
        match job.rx.try_recv() {
            Ok(res) => {
                done = Some(res);
                clear = true;
            }
            Err(TryRecvError::Empty) => {}
            Err(TryRecvError::Disconnected) => {
                clear = true;
                done = Some(Err(t("The search stopped unexpectedly.").to_string()));
            }
        }
    }
    if clear {
        st.interpro_job = None;
    }
    if let Some(res) = done {
        match res {
            Ok(hits) => {
                st.interpro_hits = Some(hits);
                st.interpro_error = None;
            }
            Err(e) => {
                st.interpro_error = Some(e);
                st.interpro_hits = None;
            }
        }
    }
}

fn start_interpro(st: &mut OnlineState) {
    let acc = st.interpro_acc.trim().to_ascii_uppercase();
    if acc.is_empty() || st.interpro_job.is_some() {
        return;
    }
    st.interpro_error = None;
    st.interpro_hits = None;
    st.interpro_job = Some(spawn_interpro_job(acc));
}

// ---------------------------------------------------------------------
// State
// ---------------------------------------------------------------------

#[derive(Clone, Debug)]
pub struct LogLine {
    pub text: String,
    pub ok: bool,
}

pub struct OnlineState {
    pub tab: OnlineTab,
    pub program_idx: usize,
    pub database_idx: usize,
    /// nucleotide query source: 0 whole document, 1 selection, 2 pasted
    pub nt_source: usize,
    /// protein query source: 0..n_cds = CDS feature, n_cds = pasted
    pub prot_source: usize,
    /// pasted sequence for BLAST queries
    pub pasted: String,
    pub job: Option<BlastJob>,
    pub report: Option<BlastReport>,
    /// "blastp vs nr" — shown above a finished report
    pub report_title: String,
    pub report_kind: QueryKind,
    pub selected_hit: usize,
    pub error: Option<String>,
    pub browser_note: Option<String>,
    /// SWISS-MODEL protein source: 0..n_cds = CDS feature, n_cds = pasted
    pub sm_source: usize,
    pub sm_pasted: String,
    pub sm_note: Option<String>,
    /// index into `DOWNLOAD_SOURCES`
    pub dl_source: usize,
    pub dl_accessions: String,
    pub dl_job: Option<DownloadJob>,
    pub dl_log: Vec<LogLine>,
    pub dl_error: Option<String>,
    /// index into `SEARCH_DBS`
    pub search_db: usize,
    pub search_query: String,
    pub search_job: Option<SearchJob>,
    pub search_results: Option<SearchResults>,
    pub search_error: Option<String>,
    /// InterPro domain lookup: UniProt accession, running job, hits and error.
    pub interpro_acc: String,
    pub interpro_job: Option<InterproJob>,
    pub interpro_hits: Option<Vec<online::DomainHit>>,
    pub interpro_error: Option<String>,
    /// True once the accession was typed or set by an action (an automatic fill never overwrites it).
    pub interpro_filled: bool,
}

impl Default for OnlineState {
    fn default() -> Self {
        Self::new()
    }
}

impl OnlineState {
    pub fn new() -> Self {
        Self::with_tab(OnlineTab::Blast)
    }

    pub fn with_tab(tab: OnlineTab) -> Self {
        OnlineState {
            tab,
            program_idx: 0,
            database_idx: 0,
            nt_source: 0,
            prot_source: usize::MAX,
            pasted: String::new(),
            job: None,
            report: None,
            report_title: String::new(),
            report_kind: QueryKind::Nucleotide,
            selected_hit: 0,
            error: None,
            browser_note: None,
            sm_source: usize::MAX,
            sm_pasted: String::new(),
            sm_note: None,
            dl_source: 0,
            dl_accessions: String::new(),
            dl_job: None,
            dl_log: Vec::new(),
            dl_error: None,
            search_db: 0,
            search_query: String::new(),
            search_job: None,
            search_results: None,
            search_error: None,
            interpro_acc: String::new(),
            interpro_job: None,
            interpro_hits: None,
            interpro_error: None,
            interpro_filled: false,
        }
    }

    pub fn blast_kind(&self) -> QueryKind {
        PROGRAMS[self.program_idx.min(PROGRAMS.len() - 1)].query
    }

    /// Keep every source choice valid for `doc` (e.g. after the selection was cleared).
    pub fn normalize(&mut self, doc: Option<&DnaDoc>) {
        if !self.interpro_filled && self.interpro_acc.trim().is_empty() {
            if let Some(d) = doc {
                if let Some(acc) = online::uniprot_accession_of(d) {
                    self.interpro_acc = acc;
                }
            }
        }
        if self.program_idx >= PROGRAMS.len() {
            self.program_idx = 0;
        }
        if self.database_idx >= DATABASES.len() {
            self.database_idx = 0;
        }
        if self.dl_source >= DOWNLOAD_SOURCES.len() {
            self.dl_source = 0;
        }
        let has_sel = doc
            .map(|d| d.selection.map(|(a, b)| a < b && b <= d.len()).unwrap_or(false))
            .unwrap_or(false);
        let nt_valid = match self.nt_source {
            0 => doc.is_some(),
            1 => has_sel,
            2 => true,
            _ => false,
        };
        if !nt_valid {
            self.nt_source = if doc.is_some() { 0 } else { 2 };
        }
        let n_cds = cds_count(doc);
        if self.prot_source > n_cds {
            self.prot_source = default_cds_choice(doc);
        }
        if self.sm_source > n_cds {
            self.sm_source = default_cds_choice(doc);
        }
    }

    /// The nucleotide query sequence selected by the source picker (not validated).
    fn nucleotide_text(&self, doc: Option<&DnaDoc>) -> String {
        match (self.nt_source, doc) {
            (1, Some(d)) => match d.selection {
                Some((a, b)) if a < b && b <= d.len() => String::from_utf8_lossy(&d.seq[a..b]).to_string(),
                _ => String::new(),
            },
            (2, _) => clean_nucleotide(&self.pasted),
            (_, Some(d)) => String::from_utf8_lossy(&d.seq).to_string(),
            _ => String::new(),
        }
    }

    /// The BLAST query for the current program and source.
    pub fn resolve_blast_query(&self, doc: Option<&DnaDoc>) -> Result<String, String> {
        if self.blast_kind() == QueryKind::Nucleotide {
            let is_pasted = self.nt_source == 2 || doc.is_none();
            let q = if is_pasted { clean_nucleotide(&self.pasted) } else { self.nucleotide_text(doc) };
            if q.is_empty() {
                Err(if is_pasted {
                    t("Paste a nucleotide sequence first.").to_string()
                } else {
                    t("The query sequence is empty.").to_string()
                })
            } else {
                Ok(q)
            }
        } else {
            let n_cds = cds_count(doc);
            if self.prot_source < n_cds {
                cds_protein(doc.unwrap(), self.prot_source).ok_or_else(|| t("The selected CDS has no translation.").to_string())
            } else {
                let q = clean_protein(&self.pasted);
                if q.is_empty() {
                    Err(t("Paste a protein sequence first.").to_string())
                } else {
                    Ok(q)
                }
            }
        }
    }

    /// The protein sequence handed to SWISS-MODEL / UniProt BLAST / AlphaFold.
    pub fn resolve_sm_protein(&self, doc: Option<&DnaDoc>) -> Result<String, String> {
        let n_cds = cds_count(doc);
        if self.sm_source < n_cds {
            cds_protein(doc.unwrap(), self.sm_source).ok_or_else(|| t("The selected CDS has no translation.").to_string())
        } else {
            let q = clean_protein(&self.sm_pasted);
            if q.is_empty() {
                Err(t("Paste a protein sequence first.").to_string())
            } else {
                Ok(q)
            }
        }
    }
}

// ---------------------------------------------------------------------
// Sequence text helpers
// ---------------------------------------------------------------------

/// Lines of a pasted sequence, without FASTA header (`>`) and comment (`;`) lines.
fn seq_lines(text: &str) -> impl Iterator<Item = &str> {
    text.lines().filter(|l| {
        let l = l.trim_start();
        !(l.starts_with('>') || l.starts_with(';'))
    })
}

/// Letters of a pasted nucleotide sequence: upper case, U → T, IUPAC nucleotide codes only.
pub fn clean_nucleotide(text: &str) -> String {
    seq_lines(text)
        .flat_map(|l| l.chars())
        .filter(|c| c.is_ascii_alphabetic())
        .map(|c| c.to_ascii_uppercase())
        .map(|c| if c == 'U' { 'T' } else { c })
        .filter(|c| "ACGTNRYSWKMBDHV".contains(*c))
        .collect()
}

/// Letters of a pasted protein sequence: upper case amino acid letters only.
pub fn clean_protein(text: &str) -> String {
    seq_lines(text)
        .flat_map(|l| l.chars())
        .filter(|c| c.is_ascii_alphabetic())
        .map(|c| c.to_ascii_uppercase())
        .collect()
}

/// Number of CDS features in `doc`.
pub fn cds_count(doc: Option<&DnaDoc>) -> usize {
    doc.map(|d| super::props_dialog::cds_indices(d).len()).unwrap_or(0)
}

/// Default protein source before the user picks one: the selected CDS, else the longest CDS,
/// else "Pasted sequence".
fn default_cds_choice(doc: Option<&DnaDoc>) -> usize {
    let Some(d) = doc else { return 0 };
    let cds = super::props_dialog::cds_indices(d);
    if cds.is_empty() {
        return 0;
    }
    if let Some(fi) = d.selected_feature.and_then(|id| d.features.iter().position(|f| f.id == id && f.is_cds())) {
        if let Some(pos) = cds.iter().position(|&i| i == fi) {
            return pos;
        }
    }
    cds.iter()
        .copied()
        .enumerate()
        .max_by_key(|&(_, i)| {
            let (s, e) = d.features[i].span();
            e.saturating_sub(s)
        })
        .map(|(pos, _)| pos)
        .unwrap_or(0)
}

/// Translation of the `i`-th CDS feature (stop codon trimmed), `None` when it is empty.
fn cds_protein(doc: &DnaDoc, i: usize) -> Option<String> {
    let cds = super::props_dialog::cds_indices(doc);
    let &fi = cds.get(i)?;
    let f = doc.features.get(fi)?;
    let p = f.compute_translation(&doc.seq, doc.len());
    let p = p.trim_end_matches('*').trim();
    if p.is_empty() {
        None
    } else {
        Some(p.to_string())
    }
}

fn cds_label(doc: &DnaDoc, i: usize, fallback: &str) -> String {
    let cds = super::props_dialog::cds_indices(doc);
    match cds.get(i).and_then(|&fi| doc.features.get(fi)) {
        Some(f) => {
            let name = if f.name.is_empty() { "CDS".to_string() } else { f.name.clone() };
            let aa = f.compute_translation(&doc.seq, doc.len()).trim_end_matches('*').len();
            tf("{} (CDS, {} aa)", &[&name, &aa.to_string()])
        }
        None => fallback.to_string(),
    }
}

/// (stored index, label) choices for a nucleotide query.
pub fn nt_source_options(doc: Option<&DnaDoc>) -> Vec<(usize, String)> {
    let mut v = Vec::new();
    if let Some(d) = doc {
        v.push((0, tf("Whole sequence ({} bp)", &[&sequtil::fmt_int(d.len())])));
        if let Some((a, b)) = d.selection {
            if a < b && b <= d.len() {
                v.push((1, tf("Selection {}-{} ({} bp)", &[&(a + 1).to_string(), &b.to_string(), &sequtil::fmt_int(b - a)])));
            }
        }
    }
    v.push((2, t("Pasted sequence").to_string()));
    v
}

/// (stored index, label) choices for a protein query: each CDS, then "Pasted sequence".
pub fn protein_source_options(doc: Option<&DnaDoc>) -> Vec<(usize, String)> {
    let mut v = Vec::new();
    if let Some(d) = doc {
        for i in 0..cds_count(Some(d)) {
            v.push((i, cds_label(d, i, "CDS")));
        }
    }
    let pasted_idx = doc.map(|d| cds_count(Some(d))).unwrap_or(0);
    v.push((pasted_idx, t("Pasted sequence").to_string()));
    v
}

fn preview(s: &str, n: usize) -> String {
    let mut out: String = s.chars().take(n).collect();
    if s.chars().count() > n {
        out.push('…');
    }
    out
}

// ---------------------------------------------------------------------
// Polling the background jobs
// ---------------------------------------------------------------------

fn poll_blast(st: &mut OnlineState) {
    let mut done: Option<Result<BlastReport, String>> = None;
    if let Some(job) = st.job.as_mut() {
        loop {
            match job.rx.try_recv() {
                Ok(BlastMsg::Submitted { rid, rtoe }) => {
                    job.rid = Some(rid);
                    job.rtoe = rtoe;
                }
                Ok(BlastMsg::Waiting { rid, .. }) => {
                    if job.rid.is_none() {
                        job.rid = Some(rid);
                    }
                }
                Ok(BlastMsg::Done(r)) => {
                    done = Some(r);
                    break;
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    done = Some(Err(t("The BLAST search stopped unexpectedly.").to_string()));
                    break;
                }
            }
        }
    }
    if let Some(r) = done {
        let meta = st.job.take().map(|j| (j.program_idx, j.database_idx));
        match r {
            Ok(report) => {
                if let Some((p, d)) = meta {
                    st.report_title = format!("{} vs {}", PROGRAMS[p].code, DATABASES[d].code);
                    st.report_kind = PROGRAMS[p].query;
                }
                st.report = Some(report);
                st.selected_hit = 0;
                st.error = None;
                st.browser_note = None;
            }
            Err(e) => {
                st.error = Some(e);
            }
        }
    }
}

fn push_log(st: &mut OnlineState, text: String, ok: bool) {
    st.dl_log.push(LogLine { text, ok });
    if st.dl_log.len() > 40 {
        st.dl_log.remove(0);
    }
}

fn poll_downloads(st: &mut OnlineState, actions: &mut Vec<Action>) {
    let mut logs: Vec<(String, bool)> = Vec::new();
    let mut open: Vec<(DownloadSource, String, String)> = Vec::new();
    let mut finished = false;
    let mut current: Option<String> = None;
    let mut done_inc = 0usize;
    if let Some(job) = st.dl_job.as_mut() {
        loop {
            match job.rx.try_recv() {
                Ok(DownloadMsg::Started { accession }) => {
                    job.current = accession.clone();
                    current = Some(accession);
                }
                Ok(DownloadMsg::Record { source, accession, text }) => {
                    done_inc += 1;
                    let n = online::record_length(source, &text);
                    let line = match source {
                        DownloadSource::NcbiNucleotide => {
                            tf("Downloaded {} — {} bp (opened in a new tab)", &[&accession, &sequtil::fmt_int(n)])
                        }
                        _ => tf("Downloaded {} — {} aa (opened in a new tab)", &[&accession, &sequtil::fmt_int(n)]),
                    };
                    logs.push((line, true));
                    open.push((source, accession, text));
                }
                Ok(DownloadMsg::Failed { accession, error }) => {
                    done_inc += 1;
                    logs.push((tf("Could not download {}: {}", &[&accession, &error]), false));
                }
                Ok(DownloadMsg::Finished) => {
                    finished = true;
                    break;
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    finished = true;
                    logs.push((t("The download stopped unexpectedly.").to_string(), false));
                    break;
                }
            }
        }
        job.done += done_inc;
    }
    if let Some(c) = current {
        st.dl_current_set(c);
    }
    for (line, ok) in logs {
        push_log(st, line, ok);
    }
    for (source, accession, text) in open {
        actions.push(Action::OpenDownloaded { accession, source: source.code().to_string(), text });
    }
    if finished {
        st.dl_job = None;
    }
}

impl OnlineState {
    fn dl_current_set(&mut self, c: String) {
        if let Some(job) = self.dl_job.as_mut() {
            job.current = c;
        }
    }
}

// ---------------------------------------------------------------------
// Dialog
// ---------------------------------------------------------------------

fn tab_button(ui: &mut Ui, label: &str, selected: bool) -> bool {
    let text = RichText::new(label).size(12.5).color(if selected { theme::ACCENT_DARK() } else { theme::TEXT_MUTED() });
    let btn = egui::Button::new(text)
        .fill(if selected { theme::ACCENT_SOFT() } else { theme::BG_PANEL() })
        .stroke(Stroke::new(1.0_f32, if selected { theme::ACCENT() } else { theme::BORDER_SOFT() }))
        .corner_radius(6);
    ui.add(btn).clicked() && !selected
}

fn multiline_edit(ui: &mut Ui, value: &mut String, hint: &str, rows: usize) {
    let te = egui::TextEdit::multiline(value)
        .hint_text(RichText::new(hint).color(theme::TEXT_FAINT()).font(theme::mono(12.0)))
        .desired_width(f32::INFINITY)
        .desired_rows(rows)
        .font(theme::mono(12.0))
        .margin(egui::Margin::symmetric(8, 6));
    ui.add(te);
}

pub fn online_dialog(ctx: &egui::Context, st: &mut OnlineState, doc: Option<&DnaDoc>, actions: &mut Vec<Action>, interpro_consent: bool) -> bool {
    st.normalize(doc);
    poll_blast(st);
    poll_downloads(st, actions);
    poll_search(st);
    poll_interpro(st);
    if st.job.is_some() || st.dl_job.is_some() || st.search_job.is_some() || st.interpro_job.is_some() {
        ctx.request_repaint_after(Duration::from_millis(120));
    }
    let mut closed = false;
    let (_, xclosed) = modal(ctx, "online_dialog", t("Online Tools"), 980.0, |ui| {
        // ---- tabs ----
        ui.horizontal(|ui| {
            if tab_button(ui, t("NCBI BLAST"), st.tab == OnlineTab::Blast) {
                st.tab = OnlineTab::Blast;
            }
            if tab_button(ui, t("SWISS-MODEL"), st.tab == OnlineTab::SwissModel) {
                st.tab = OnlineTab::SwissModel;
            }
            if tab_button(ui, t("Download Sequence"), st.tab == OnlineTab::Download) {
                st.tab = OnlineTab::Download;
            }
            if tab_button(ui, t("Database Search"), st.tab == OnlineTab::Search) {
                st.tab = OnlineTab::Search;
            }
            if tab_button(ui, t("InterPro Domains"), st.tab == OnlineTab::Interpro) {
                st.tab = OnlineTab::Interpro;
            }
            theme::right_row(ui, |ui| {
                ui.label(RichText::new(t("Requires an internet connection")).size(11.0).color(theme::TEXT_FAINT()));
            });
        });
        ui.add_space(8.0);
        match st.tab {
            OnlineTab::Blast => blast_tab(ui, st, doc, actions),
            OnlineTab::SwissModel => swiss_tab(ui, st, doc, actions),
            OnlineTab::Download => download_tab(ui, st, actions),
            OnlineTab::Search => search_tab(ui, st, actions),
            OnlineTab::Interpro => interpro_tab(ui, st, interpro_consent, actions),
        }
        ui.add_space(8.0);
        theme::hline(ui, theme::BORDER_SOFT());
        ui.add_space(6.0);
        // a fixed-height row: a centred layout in an unbounded row would keep the modal at the
        // height of its tallest tab (the BLAST report) after switching to a shorter tab
        ui.allocate_ui_with_layout(egui::vec2(ui.available_width(), 30.0), Layout::right_to_left(Align::Center), |ui| {
            if theme::primary_button(ui, t("Close")).clicked() {
                closed = true;
            }
        });
    });
    !(closed || xclosed)
}

// ---------------------------------------------------------------------
// NCBI BLAST tab
// ---------------------------------------------------------------------

fn blast_tab(ui: &mut Ui, st: &mut OnlineState, doc: Option<&DnaDoc>, actions: &mut Vec<Action>) {
    st.normalize(doc);
    let busy = st.job.is_some();
    let kind = st.blast_kind();

    ui.add_enabled_ui(!busy, |ui| {
        ui.horizontal(|ui| {
            field_label(ui, t("Program"));
            let mut pidx = st.program_idx;
            egui::ComboBox::from_id_salt("online_program_combo")
                .width(132.0)
                .selected_text(RichText::new(PROGRAMS[pidx].code).font(theme::mono(12.0)).color(theme::TEXT()))
                .show_ui(ui, |ui| {
                    for (i, p) in PROGRAMS.iter().enumerate() {
                        ui.selectable_value(&mut pidx, i, RichText::new(format!("{} — {}", p.code, t(p.description))).size(12.0));
                    }
                });
            if pidx != st.program_idx {
                st.program_idx = pidx;
                let np = &PROGRAMS[pidx];
                if DATABASES[st.database_idx].protein != np.protein_db {
                    st.database_idx = online::db_index(np.default_db, np.protein_db);
                }
                st.error = None;
            }
            ui.add_space(10.0);
            field_label(ui, t("Database"));
            let pdb = PROGRAMS[st.program_idx].protein_db;
            let mut didx = st.database_idx;
            egui::ComboBox::from_id_salt("online_database_combo")
                .width(150.0)
                .selected_text(RichText::new(DATABASES[didx].code).font(theme::mono(12.0)).color(theme::TEXT()))
                .show_ui(ui, |ui| {
                    for (i, d) in DATABASES.iter().enumerate() {
                        if d.protein != pdb {
                            continue;
                        }
                        ui.selectable_value(&mut didx, i, RichText::new(format!("{} — {}", d.code, t(d.description))).size(12.0));
                    }
                });
            if didx != st.database_idx {
                st.database_idx = didx;
                st.error = None;
            }
            ui.add_space(10.0);
            field_label(ui, t("Query"));
            let opts = if kind == QueryKind::Nucleotide { nt_source_options(doc) } else { protein_source_options(doc) };
            let cur = if kind == QueryKind::Nucleotide { st.nt_source } else { st.prot_source };
            let cur_label = opts.iter().find(|(i, _)| *i == cur).map(|(_, l)| l.clone()).unwrap_or_default();
            let mut picked: Option<usize> = None;
            egui::ComboBox::from_id_salt("online_query_source")
                .width(250.0)
                .selected_text(RichText::new(cur_label).size(12.0))
                .show_ui(ui, |ui| {
                    for (i, label) in &opts {
                        if ui.selectable_label(cur == *i, RichText::new(label).size(12.0)).clicked() {
                            picked = Some(*i);
                        }
                    }
                });
            if let Some(i) = picked {
                if kind == QueryKind::Nucleotide {
                    st.nt_source = i;
                } else {
                    st.prot_source = i;
                }
                st.error = None;
                st.browser_note = None;
            }
        });
        let n_cds = cds_count(doc);
        let is_pasted = if kind == QueryKind::Nucleotide { st.nt_source == 2 || doc.is_none() } else { st.prot_source >= n_cds };
        if is_pasted {
            ui.add_space(6.0);
            let hint = match kind {
                QueryKind::Nucleotide => t("Paste a nucleotide sequence (FASTA header lines are ignored)"),
                QueryKind::Protein => t("Paste a protein sequence in one-letter code (FASTA header lines are ignored)"),
            };
            multiline_edit(ui, &mut st.pasted, hint, 3);
            ui.add_space(2.0);
        }
    });

    ui.add_space(6.0);
    let resolved = st.resolve_blast_query(doc);
    match &resolved {
        Ok(q) => {
            ui.horizontal(|ui| {
                let count = if kind == QueryKind::Nucleotide {
                    tf("Nucleotide query: {} nt", &[&sequtil::fmt_int(q.len())])
                } else {
                    tf("Protein query: {} aa", &[&sequtil::fmt_int(q.len())])
                };
                ui.label(RichText::new(count).font(theme::bold(12.0)).color(theme::TEXT()));
                ui.add(egui::Label::new(RichText::new(preview(q, 64)).font(theme::mono(11.5)).color(theme::TEXT_MUTED())).truncate());
            });
        }
        Err(e) => {
            ui.label(RichText::new(e.clone()).size(12.0).color(theme::TEXT_MUTED()));
        }
    }
    ui.add_space(8.0);

    let mut run = false;
    let mut open_browser = false;
    let mut cancel = false;
    ui.horizontal(|ui| {
        if busy {
            if theme::soft_button(ui, t("Cancel Search")).clicked() {
                cancel = true;
            }
            ui.add_space(6.0);
            ui.label(RichText::new(t("The search runs in the background; cancel to stop waiting.")).size(11.5).color(theme::TEXT_FAINT()));
        } else {
            ui.add_enabled_ui(resolved.is_ok(), |ui| {
                if theme::primary_button(ui, t("Run BLAST")).clicked() {
                    run = true;
                }
            });
            ui.add_space(6.0);
            ui.add_enabled_ui(resolved.is_ok(), |ui| {
                if theme::soft_button(ui, t("Open in NCBI BLAST Website")).clicked() {
                    open_browser = true;
                }
            });
        }
    });
    if cancel {
        st.job = None;
        st.error = None;
        st.browser_note = None;
    }
    if let Ok(q) = &resolved {
        if run {
            st.browser_note = None;
            if q.len() > MAX_QUERY_LEN {
                st.error = Some(tf(
                    "The query is too long for an online search ({} residues; the limit is {}).",
                    &[&sequtil::fmt_int(q.len()), &sequtil::fmt_int(MAX_QUERY_LEN)],
                ));
            } else {
                st.report = None;
                st.selected_hit = 0;
                st.error = None;
                st.job = Some(spawn_blast_job(st.program_idx, st.database_idx, q.clone()));
            }
        }
        if open_browser {
            let program = PROGRAMS[st.program_idx].code;
            let database = DATABASES[st.database_idx].code;
            if q.len() <= BROWSER_URL_QUERY_LIMIT {
                actions.push(Action::OpenUrl(online::browser_search_url(program, database, q)));
                st.browser_note = None;
            } else {
                actions.push(Action::CopyText { text: q.clone(), label: "query sequence".into() });
                actions.push(Action::OpenUrl(online::browser_form_url(program, database)));
                st.browser_note = Some(tf(
                    "The query is too long for a link ({} residues), so it was copied to the clipboard — paste it into the query box on the NCBI BLAST page.",
                    &[&sequtil::fmt_int(q.len())],
                ));
            }
        }
    }

    ui.add_space(8.0);
    if let Some(job) = &st.job {
        egui::Frame::NONE
            .fill(theme::BG_SOFT())
            .stroke(Stroke::new(1.0_f32, theme::BORDER_SOFT()))
            .corner_radius(8)
            .inner_margin(egui::Margin::symmetric(12, 9))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.add(egui::Spinner::new().size(14.0));
                    ui.add_space(4.0);
                    match &job.rid {
                        None => {
                            ui.label(RichText::new(t("Submitting the search to NCBI…")).size(12.5).color(theme::TEXT()));
                        }
                        Some(rid) => {
                            ui.label(RichText::new(tf("Search submitted — request {}", &[rid])).font(theme::bold(12.5)).color(theme::TEXT()));
                        }
                    }
                });
                if job.rid.is_some() {
                    let est = if job.rtoe >= 90 {
                        tf("about {} min", &[&((job.rtoe + 59) / 60).to_string()])
                    } else {
                        tf("about {} s", &[&job.rtoe.to_string()])
                    };
                    let elapsed = tf("{} s", &[&job.started.elapsed().as_secs().to_string()]);
                    ui.label(
                        RichText::new(tf("NCBI estimated wait: {} · elapsed {}", &[&est, &elapsed]))
                            .size(11.5)
                            .color(theme::TEXT_MUTED()),
                    );
                    ui.label(
                        RichText::new(t("Large searches can take several minutes. The result appears here as soon as NCBI finishes."))
                            .size(11.5)
                            .color(theme::TEXT_FAINT()),
                    );
                }
            });
        ui.add_space(8.0);
    }
    if let Some(err) = &st.error {
        ui.add(egui::Label::new(RichText::new(err).size(12.0).color(theme::RED())).wrap());
        ui.add_space(6.0);
    }
    if let Some(note) = &st.browser_note {
        status_box(ui, true, t("Query copied to the clipboard"), &[note.clone()]);
        ui.add_space(6.0);
    }
    report_panel(ui, st, actions);
}

fn report_panel(ui: &mut Ui, st: &mut OnlineState, actions: &mut Vec<Action>) {
    if st.job.is_some() {
        return;
    }
    let Some(rep) = st.report.clone() else { return };
    ui.horizontal(|ui| {
        let title = if st.report_title.is_empty() { "BLAST".to_string() } else { st.report_title.clone() };
        ui.label(RichText::new(title).font(theme::mono_bold(13.0)).color(theme::TEXT()));
        let qdesc = if st.report_kind == QueryKind::Nucleotide {
            tf("query {} nt · {} hit(s)", &[&sequtil::fmt_int(rep.query_len), &rep.hits.len().to_string()])
        } else {
            tf("query {} aa · {} hit(s)", &[&sequtil::fmt_int(rep.query_len), &rep.hits.len().to_string()])
        };
        ui.label(RichText::new(qdesc).size(12.0).color(theme::TEXT_MUTED()));
        theme::right_row(ui, |ui| {
            if theme::soft_button(ui, t("Copy Results")).clicked() {
                actions.push(Action::CopyText { text: online::format_report_text(&rep), label: "BLAST results".into() });
            }
        });
    });
    ui.add_space(6.0);
    if rep.hits.is_empty() {
        let msg = if rep.message.is_empty() { t("No significant similarity found.").to_string() } else { rep.message.clone() };
        status_box(ui, false, &msg, &[t("Try a different program or database, or a longer query.").to_string()]);
        return;
    }
    if st.selected_hit >= rep.hits.len() {
        st.selected_hit = 0;
    }
    let mut new_sel: Option<usize> = None;
    ui.horizontal_top(|ui| {
        // ---- hit list ----
        egui::Frame::NONE
            .fill(theme::BG_SOFT())
            .stroke(Stroke::new(1.0_f32, theme::BORDER_SOFT()))
            .corner_radius(8)
            .inner_margin(egui::Margin::symmetric(8, 8))
            .show(ui, |ui| {
                ui.set_width(390.0);
                ui.set_min_height(354.0);
                // the frame sits in a horizontal row: lay the hits out top to bottom
                ui.with_layout(Layout::top_down(Align::LEFT), |ui| {
                    egui::ScrollArea::vertical().id_salt("online_hits").max_height(354.0).auto_shrink([false, false]).show(ui, |ui| {
                        for (i, h) in rep.hits.iter().enumerate() {
                            let sel = st.selected_hit == i;
                            let bg = if sel { theme::ACCENT_SOFT() } else { theme::BG_PANEL() };
                            let stroke = if sel { theme::ACCENT() } else { theme::BORDER_SOFT() };
                            let row = egui::Frame::NONE
                                .fill(bg)
                                .stroke(Stroke::new(1.0_f32, stroke))
                                .corner_radius(6)
                                .inner_margin(egui::Margin::symmetric(8, 6))
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    ui.horizontal(|ui| {
                                        let num = if h.num > 0 { h.num } else { i + 1 };
                                        ui.label(RichText::new(format!("#{}", num)).font(theme::bold(12.0)).color(theme::ACCENT_DARK()));
                                        ui.label(RichText::new(&h.accession).font(theme::mono_bold(12.0)).color(theme::TEXT()));
                                        theme::right_row(ui, |ui| {
                                            ui.label(
                                                RichText::new(format!("E {}", online::format_evalue(h.evalue)))
                                                    .font(theme::mono(11.0))
                                                    .color(theme::TEXT_MUTED()),
                                            );
                                        });
                                    });
                                    ui.add(egui::Label::new(RichText::new(&h.definition).size(11.5).color(theme::TEXT_MUTED())).truncate());
                                    let idp = format!("{:.0}", h.identity_pct());
                                    let cov = format!("{:.0}", h.query_cover_pct(rep.query_len));
                                    let bits = format!("{:.1}", h.bit_score);
                                    let line = tf("{} % identity · {} % query cover · bit score {}", &[&idp, &cov, &bits]);
                                    ui.add(egui::Label::new(RichText::new(line).size(11.0).color(theme::TEXT_FAINT())).truncate());
                                });
                            let rr = row.response.rect;
                            let click = ui.interact(rr, ui.id().with(("online_hit_row", i)), Sense::click());
                            if click.clicked() {
                                new_sel = Some(i);
                            }
                            if click.hovered() && !sel {
                                ui.painter().rect_stroke(rr, 6.0, Stroke::new(1.0_f32, theme::BORDER_SOFT()), egui::StrokeKind::Inside);
                            }
                            ui.add_space(4.0);
                        }
                    });
                });
            });
        ui.add_space(10.0);
        // ---- selected hit details ----
        let idx = st.selected_hit.min(rep.hits.len() - 1);
        let h = &rep.hits[idx];
        ui.allocate_ui_with_layout(egui::vec2(ui.available_width(), 370.0), Layout::top_down(Align::LEFT), |ui| {
            ui.set_min_height(370.0);
            hit_details(ui, h, idx, rep.query_len);
        });
    });
    if let Some(i) = new_sel {
        st.selected_hit = i;
    }
}

fn hit_details(ui: &mut Ui, h: &online::BlastHit, idx: usize, query_len: usize) {
    let num = if h.num > 0 { h.num } else { idx + 1 };
    ui.add(
        egui::Label::new(RichText::new(format!("#{}  {}  {}", num, h.accession, h.definition)).font(theme::bold(12.5)).color(theme::TEXT())).wrap(),
    );
    if !h.id.is_empty() {
        ui.add(egui::Label::new(RichText::new(&h.id).font(theme::mono(10.5)).color(theme::TEXT_FAINT())).truncate());
    }
    ui.add_space(4.0);
    let pct = |n: usize| {
        if h.align_len == 0 {
            "0 %".to_string()
        } else {
            format!("{:.0} %", n as f64 * 100.0 / h.align_len as f64)
        }
    };
    let bits = format!("{:.1}", h.bit_score);
    let ident = format!("{}/{} ({})", h.identity, h.align_len, pct(h.identity));
    let pos = format!("{}/{} ({})", h.positives, h.align_len, pct(h.positives));
    let qrange = format!("{} → {}", h.query_from, h.query_to);
    let hrange = format!("{} → {}", h.hit_from, h.hit_to);
    let cov = format!("{:.0} %", h.query_cover_pct(query_len));
    let rows: [(&str, String, &str, String); 5] = [
        (t("E-value"), online::format_evalue(h.evalue), t("Bit score"), bits),
        (t("Identities"), ident, t("Positives"), pos),
        (t("Gaps"), h.gaps.to_string(), t("Alignment length"), h.align_len.to_string()),
        (t("Query range"), qrange, t("Subject range"), hrange),
        (t("Subject length"), h.length.to_string(), t("Query cover"), cov),
    ];
    egui::Grid::new("online_hit_stats").num_columns(4).spacing([10.0, 4.0]).show(ui, |ui| {
        for (l1, v1, l2, v2) in rows {
            ui.label(RichText::new(l1).size(11.0).color(theme::TEXT_MUTED()));
            ui.label(RichText::new(v1).font(theme::mono_bold(11.5)).color(theme::TEXT()));
            ui.label(RichText::new(l2).size(11.0).color(theme::TEXT_MUTED()));
            ui.label(RichText::new(v2).font(theme::mono_bold(11.5)).color(theme::TEXT()));
            ui.end_row();
        }
    });
    if h.hsp_count > 1 {
        ui.label(
            RichText::new(tf("Best-scoring of {} alignments (HSPs) for this hit.", &[&h.hsp_count.to_string()]))
                .size(11.0)
                .color(theme::TEXT_FAINT()),
        );
    }
    ui.add_space(4.0);
    egui::Frame::NONE
        .fill(theme::BG_SOFT())
        .stroke(Stroke::new(1.0_f32, theme::BORDER_SOFT()))
        .corner_radius(7)
        .inner_margin(egui::Margin::symmetric(10, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.with_layout(Layout::top_down(Align::LEFT), |ui| {
                egui::ScrollArea::vertical().id_salt("online_alignment").max_height(190.0).auto_shrink([false, false]).show(ui, |ui| {
                    let text = online::format_alignment(h, 50);
                    let shown = if text.is_empty() { t("No alignment available.").to_string() } else { text };
                    ui.add(egui::Label::new(RichText::new(shown).font(theme::mono(11.0)).color(theme::TEXT())).wrap());
                });
            });
        });
}

// ---------------------------------------------------------------------
// SWISS-MODEL tab
// ---------------------------------------------------------------------

fn swiss_tab(ui: &mut Ui, st: &mut OnlineState, doc: Option<&DnaDoc>, actions: &mut Vec<Action>) {
    st.normalize(doc);
    ui.add(
        egui::Label::new(
            RichText::new(t(
                "SWISS-MODEL builds a three-dimensional homology model of a protein from its amino acid sequence. GeneCraft copies the protein sequence to the clipboard and opens the SWISS-MODEL modelling page in your browser — paste the sequence there and start the model.",
            ))
            .size(12.5)
            .color(theme::TEXT()),
        )
        .wrap(),
    );
    ui.add_space(8.0);
    let n_cds = cds_count(doc);
    ui.horizontal(|ui| {
        field_label(ui, t("Protein"));
        let opts = protein_source_options(doc);
        let cur = st.sm_source;
        let cur_label = opts.iter().find(|(i, _)| *i == cur).map(|(_, l)| l.clone()).unwrap_or_default();
        let mut picked: Option<usize> = None;
        egui::ComboBox::from_id_salt("online_sm_source")
            .width(280.0)
            .selected_text(RichText::new(cur_label).size(12.0))
            .show_ui(ui, |ui| {
                for (i, label) in &opts {
                    if ui.selectable_label(cur == *i, RichText::new(label).size(12.0)).clicked() {
                        picked = Some(*i);
                    }
                }
            });
        if let Some(i) = picked {
            st.sm_source = i;
            st.sm_note = None;
        }
    });
    if st.sm_source >= n_cds {
        ui.add_space(6.0);
        multiline_edit(ui, &mut st.sm_pasted, t("Paste a protein sequence in one-letter code (FASTA header lines are ignored)"), 4);
    }
    ui.add_space(6.0);
    let resolved = st.resolve_sm_protein(doc);
    match &resolved {
        Ok(p) => {
            ui.horizontal(|ui| {
                let count = tf("Protein: {} aa", &[&sequtil::fmt_int(p.len())]);
                ui.label(RichText::new(count).font(theme::bold(12.0)).color(theme::TEXT()));
                ui.add(egui::Label::new(RichText::new(preview(p, 64)).font(theme::mono(11.5)).color(theme::TEXT_MUTED())).truncate());
            });
        }
        Err(e) => {
            ui.label(RichText::new(e.clone()).size(12.0).color(theme::TEXT_MUTED()));
        }
    }
    ui.add_space(10.0);
    let mut go_sm = false;
    let mut go_uniprot = false;
    let mut go_af = false;
    ui.horizontal(|ui| {
        ui.add_enabled_ui(resolved.is_ok(), |ui| {
            if theme::primary_button(ui, t("Copy Sequence & Open SWISS-MODEL")).clicked() {
                go_sm = true;
            }
        });
    });
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        field_label(ui, t("Other services"));
        ui.add_enabled_ui(resolved.is_ok(), |ui| {
            if theme::soft_button(ui, t("UniProt BLAST (copy protein & open)")).clicked() {
                go_uniprot = true;
            }
        });
        ui.add_space(4.0);
        ui.add_enabled_ui(resolved.is_ok(), |ui| {
            if theme::soft_button(ui, t("AlphaFold DB (copy protein & open)")).clicked() {
                go_af = true;
            }
        });
    });
    if let Ok(p) = &resolved {
        let copy = |label: &str| Action::CopyText { text: p.clone(), label: label.to_string() };
        if go_sm {
            actions.push(copy("protein sequence"));
            actions.push(Action::OpenUrl(online::SWISS_MODEL_INTERACTIVE.to_string()));
            st.sm_note = Some(tf(
                "Copied {} aa to the clipboard. Paste the sequence into the SWISS-MODEL form in your browser (Ctrl+V, or ⌘V on macOS), pick a template and start the model.",
                &[&sequtil::fmt_int(p.len())],
            ));
        }
        if go_uniprot {
            actions.push(copy("protein sequence"));
            actions.push(Action::OpenUrl(online::UNIPROT_BLAST.to_string()));
            st.sm_note = Some(t(
                "Copied the protein sequence and opened UniProt BLAST. Paste the sequence into the query box there.",
            )
            .to_string());
        }
        if go_af {
            actions.push(copy("protein sequence"));
            actions.push(Action::OpenUrl(online::ALPHAFOLD_DB.to_string()));
            st.sm_note = Some(t(
                "Copied the protein sequence and opened AlphaFold DB. Paste it into the search box there to find a predicted structure.",
            )
            .to_string());
        }
    }
    ui.add_space(8.0);
    if let Some(note) = &st.sm_note {
        status_box(ui, true, t("Protein sequence copied to the clipboard"), &[note.clone()]);
        ui.add_space(8.0);
    }
    ui.add(
        egui::Label::new(
            RichText::new(t(
                "SWISS-MODEL, UniProt and AlphaFold are external services. Nothing is uploaded until you paste the sequence in your browser.",
            ))
            .size(11.0)
            .color(theme::TEXT_FAINT()),
        )
        .wrap(),
    );
}

// ---------------------------------------------------------------------
// Download tab
// ---------------------------------------------------------------------

fn download_tab(ui: &mut Ui, st: &mut OnlineState, _actions: &mut Vec<Action>) {
    let busy = st.dl_job.is_some();
    ui.add(
        egui::Label::new(
            RichText::new(t(
                "Download a sequence record by accession number and open it as a new document. Nucleotide records come from NCBI GenBank, protein records from NCBI or UniProt in FASTA format.",
            ))
            .size(12.5)
            .color(theme::TEXT()),
        )
        .wrap(),
    );
    ui.add_space(8.0);
    ui.add_enabled_ui(!busy, |ui| {
        ui.horizontal(|ui| {
            field_label(ui, t("Source"));
            let mut sidx = st.dl_source;
            egui::ComboBox::from_id_salt("online_dl_source")
                .width(240.0)
                .selected_text(RichText::new(t(DOWNLOAD_SOURCES[sidx].1)).size(12.0))
                .show_ui(ui, |ui| {
                    for (i, (_, label)) in DOWNLOAD_SOURCES.iter().enumerate() {
                        ui.selectable_value(&mut sidx, i, RichText::new(t(label)).size(12.0));
                    }
                });
            st.dl_source = sidx;
            ui.add_space(10.0);
            field_label(ui, t("Accession numbers"));
            if theme::text_edit(ui, &mut st.dl_accessions, t("e.g. NM_005368, NC_005816.1"), 300.0).changed() {
                st.dl_error = None;
            }
        });
    });
    let accs = online::parse_accessions(&st.dl_accessions);
    ui.add_space(4.0);
    if accs.is_empty() {
        ui.label(RichText::new(t("Separate several accessions with commas or spaces.")).size(11.5).color(theme::TEXT_MUTED()));
    } else {
        ui.add(
            egui::Label::new(
                RichText::new(tf("{} accession(s): {}", &[&accs.len().to_string(), &accs.join(", ")]))
                    .size(11.5)
                    .color(theme::TEXT_MUTED()),
            )
            .wrap(),
        );
    }
    ui.add_space(8.0);
    let mut go = false;
    let mut cancel = false;
    ui.horizontal(|ui| {
        if busy {
            if theme::soft_button(ui, t("Cancel")).clicked() {
                cancel = true;
            }
        } else {
            ui.add_enabled_ui(!accs.is_empty(), |ui| {
                if theme::primary_button(ui, t("Download")).clicked() {
                    go = true;
                }
            });
            ui.add_space(6.0);
            ui.label(
                RichText::new(t("Examples — nucleotide: NM_005368, NC_005816.1 · protein: NP_005359.1, P42212 (UniProt)"))
                    .size(11.0)
                    .color(theme::TEXT_FAINT()),
            );
        }
    });
    if cancel {
        st.dl_job = None;
    }
    if go && !accs.is_empty() {
        let source = DOWNLOAD_SOURCES[st.dl_source.min(DOWNLOAD_SOURCES.len() - 1)].0;
        st.dl_error = None;
        st.dl_log.clear();
        st.dl_job = Some(spawn_download_job(source, accs));
    }
    ui.add_space(8.0);
    if let Some(job) = &st.dl_job {
        egui::Frame::NONE
            .fill(theme::BG_SOFT())
            .stroke(Stroke::new(1.0_f32, theme::BORDER_SOFT()))
            .corner_radius(8)
            .inner_margin(egui::Margin::symmetric(12, 9))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.add(egui::Spinner::new().size(14.0));
                    let cur = if job.current.is_empty() { "…".to_string() } else { job.current.clone() };
                    let n = (job.done + 1).min(job.total.max(1));
                    ui.label(
                        RichText::new(tf("Downloading {} ({}/{})", &[&cur, &n.to_string(), &job.total.to_string()]))
                            .size(12.5)
                            .color(theme::TEXT()),
                    );
                });
            });
        ui.add_space(8.0);
    }
    if let Some(err) = &st.dl_error {
        ui.add(egui::Label::new(RichText::new(err).size(12.0).color(theme::RED())).wrap());
        ui.add_space(6.0);
    }
    if !st.dl_log.is_empty() {
        egui::Frame::NONE
            .fill(theme::BG_SOFT())
            .stroke(Stroke::new(1.0_f32, theme::BORDER_SOFT()))
            .corner_radius(8)
            .inner_margin(egui::Margin::symmetric(10, 8))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.with_layout(Layout::top_down(Align::LEFT), |ui| {
                    egui::ScrollArea::vertical().id_salt("online_dl_log").max_height(200.0).auto_shrink([false, true]).show(ui, |ui| {
                        for line in &st.dl_log {
                            let color = if line.ok { theme::GREEN() } else { theme::RED() };
                            ui.add(egui::Label::new(RichText::new(&line.text).size(12.0).color(color)).wrap());
                        }
                    });
                });
            });
    }
}

fn search_tab(ui: &mut Ui, st: &mut OnlineState, _actions: &mut Vec<Action>) {
    let busy = st.search_job.is_some();
    let fetching = st.dl_job.is_some();
    ui.add(
        egui::Label::new(
            RichText::new(t(
                "Search UniProt, RCSB PDB and Addgene from the internet and open a hit as a new document: a protein record (UniProt FASTA), the first chain of a structure (PDB FASTA) or an Addgene plasmid (GenBank).",
            ))
            .size(12.5)
            .color(theme::TEXT()),
        )
        .wrap(),
    );
    ui.add_space(8.0);
    let cur = st.search_db.min(SEARCH_DBS.len() - 1);
    let mut new_db: Option<usize> = None;
    let mut go = false;
    ui.horizontal(|ui| {
        field_label(ui, t("Database"));
        egui::ComboBox::from_id_salt("online_search_db")
            .width(220.0)
            .selected_text(RichText::new(t(SEARCH_DBS[cur].1)).size(12.0))
            .show_ui(ui, |ui| {
                for (i, (_, label)) in SEARCH_DBS.iter().enumerate() {
                    if ui.selectable_value(&mut st.search_db, i, RichText::new(t(label)).size(12.0)).changed() {
                        new_db = Some(i);
                    }
                }
            });
        ui.add_space(10.0);
        field_label(ui, t("Search term"));
        let edit = theme::text_edit(ui, &mut st.search_query, t("e.g. green fluorescent protein, EGFP, 1B9C"), 300.0);
        if edit.changed() {
            st.search_error = None;
        }
        if edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) && !busy && !st.search_query.trim().is_empty() {
            go = true;
        }
        ui.add_space(10.0);
        if busy {
            if theme::soft_button(ui, t("Cancel")).clicked() {
                st.search_job = None;
            }
        } else {
            ui.add_enabled_ui(!st.search_query.trim().is_empty(), |ui| {
                if theme::primary_button(ui, t("Search")).clicked() {
                    go = true;
                }
            });
        }
    });
    if new_db.is_some() {
        st.search_results = None;
        st.search_error = None;
    }
    if go {
        start_search(st);
    }
    ui.add_space(8.0);
    if busy {
        ui.horizontal(|ui| {
            ui.add(egui::Spinner::new().size(14.0));
            ui.label(RichText::new(format!("{} {}…", t("Searching"), t(SEARCH_DBS[cur].1))).size(12.0).color(theme::TEXT()));
        });
    }
    if let Some(err) = &st.search_error {
        ui.add(egui::Label::new(RichText::new(err).size(12.0).color(theme::RED())).wrap());
        ui.add_space(6.0);
    }
    if let Some(res) = &st.search_results {
        let db = SEARCH_DBS[cur].0;
        let line = match res.total {
            Some(total) if total > res.hits.len() => tf("{} hit(s) of {}", &[&res.hits.len().to_string(), &total.to_string()]),
            _ => tf("{} hit(s)", &[&res.hits.len().to_string()]),
        };
        ui.horizontal(|ui| {
            ui.label(RichText::new(line).size(11.5).color(theme::TEXT_MUTED()));
            if fetching {
                theme::right_row(ui, |ui| {
                    ui.add(egui::Spinner::new().size(12.0));
                    ui.label(RichText::new(t("Fetching…")).size(11.5).color(theme::ACCENT_DARK()));
                });
            }
        });
        if res.hits.is_empty() {
            ui.add_space(4.0);
            ui.label(RichText::new(t("No hits.")).size(12.0).color(theme::TEXT_MUTED()));
        } else {
            let mut fetch: Option<String> = None;
            ui.add_space(4.0);
            egui::Frame::NONE
                .fill(theme::BG_SOFT())
                .stroke(Stroke::new(1.0_f32, theme::BORDER_SOFT()))
                .corner_radius(8)
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    egui::ScrollArea::vertical().id_salt("online_search_hits").max_height(240.0).auto_shrink([false, false]).show(ui, |ui| {
                        egui::Frame::NONE.inner_margin(egui::Margin::symmetric(10, 6)).show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.with_layout(Layout::top_down(Align::LEFT), |ui| {
                                for h in &res.hits {
                                    ui.horizontal(|ui| {
                                        theme::badge(ui, &h.id, theme::ACCENT_SOFT(), theme::ACCENT_DARK());
                                        ui.vertical(|ui| {
                                            ui.add(egui::Label::new(RichText::new(&h.title).font(theme::bold(12.0)).color(theme::TEXT())).truncate());
                                            if !h.detail.is_empty() {
                                                ui.add(egui::Label::new(RichText::new(&h.detail).size(11.0).color(theme::TEXT_MUTED())).truncate());
                                            }
                                        });
                                        theme::right_row(ui, |ui| {
                                            let can = !fetching && !busy;
                                            if ui.add_enabled(can, egui::Button::new(RichText::new(t("Open as New Document")).size(11.5))).clicked() {
                                                fetch = Some(h.id.clone());
                                            }
                                        });
                                    });
                                }
                            });
                        });
                    });
                });
            if let Some(id) = fetch {
                st.dl_log.clear();
                st.dl_error = None;
                st.dl_job = Some(spawn_download_job(db.download_source(), vec![id]));
            }
        }
        ui.add_space(6.0);
    }
    // the fetch reuses the download log and error lines
    if let Some(err) = &st.dl_error {
        ui.add(egui::Label::new(RichText::new(err).size(12.0).color(theme::RED())).wrap());
        ui.add_space(6.0);
    }
    if !st.dl_log.is_empty() {
        egui::Frame::NONE
            .fill(theme::BG_SOFT())
            .stroke(Stroke::new(1.0_f32, theme::BORDER_SOFT()))
            .corner_radius(8)
            .inner_margin(egui::Margin::symmetric(10, 8))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.with_layout(Layout::top_down(Align::LEFT), |ui| {
                    for line in &st.dl_log {
                        let color = if line.ok { theme::GREEN() } else { theme::RED() };
                        ui.add(egui::Label::new(RichText::new(&line.text).size(12.0).color(color)).wrap());
                    }
                });
            });
    }
}

fn interpro_tab(ui: &mut Ui, st: &mut OnlineState, consent: bool, actions: &mut Vec<Action>) {
    let busy = st.interpro_job.is_some();
    ui.add(
        egui::Label::new(
            RichText::new(t(
                "Look up the protein domains of a UniProt accession in InterPro (Pfam, SMART, CDD, SUPERFAMILY and other member databases). Useful when Detect Common Features finds nothing in a sequence.",
            ))
            .size(12.5)
            .color(theme::TEXT()),
        )
        .wrap(),
    );
    ui.add_space(8.0);
    if !consent {
        egui::Frame::NONE
            .fill(theme::AMBER_SOFT())
            .stroke(Stroke::new(1.0_f32, theme::AMBER_BORDER()))
            .corner_radius(7)
            .inner_margin(egui::Margin::symmetric(10, 8))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.add(
                    egui::Label::new(
                        RichText::new(t(
                            "InterPro and Pfam are third-party services: their terms of use are an agreement you sign yourself. Allow the lookup in Preferences → Online services to use it.",
                        ))
                        .size(12.0)
                        .color(theme::TEXT()),
                    )
                    .wrap(),
                );
                ui.add_space(4.0);
                if theme::soft_button(ui, t("Open Preferences")).clicked() {
                    actions.push(Action::OpenPrefsDialog);
                }
            });
        ui.add_space(8.0);
    }
    let mut go = false;
    ui.add_enabled_ui(consent, |ui| {
        ui.horizontal(|ui| {
            field_label(ui, t("UniProt accession"));
            let edit = theme::text_edit(ui, &mut st.interpro_acc, "P42212", 120.0);
            if edit.changed() {
                st.interpro_filled = true;
                st.interpro_error = None;
            }
            if edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) && !busy && !st.interpro_acc.trim().is_empty() {
                go = true;
            }
            ui.add_space(10.0);
            if busy {
                if theme::soft_button(ui, t("Cancel")).clicked() {
                    st.interpro_job = None;
                }
            } else {
                ui.add_enabled_ui(!st.interpro_acc.trim().is_empty(), |ui| {
                    if theme::primary_button(ui, t("Search")).clicked() {
                        go = true;
                    }
                });
            }
            ui.add_space(8.0);
            ui.label(RichText::new(t("Example: P42212 (green fluorescent protein)")).size(10.5).color(theme::TEXT_FAINT()));
        });
    });
    if go && consent {
        start_interpro(st);
    }
    ui.add_space(8.0);
    if busy {
        ui.horizontal(|ui| {
            ui.add(egui::Spinner::new().size(14.0));
            ui.label(RichText::new(format!("{} InterPro…", t("Searching"))).size(12.0).color(theme::TEXT()));
        });
    }
    if let Some(err) = &st.interpro_error {
        ui.add(egui::Label::new(RichText::new(err).size(12.0).color(theme::RED())).wrap());
        ui.add_space(6.0);
    }
    if let Some(hits) = &st.interpro_hits {
        let acc = st.interpro_acc.trim().to_ascii_uppercase();
        ui.label(RichText::new(tf("{} domain hit(s) for {}", &[&hits.len().to_string(), &acc])).size(11.5).color(theme::TEXT_MUTED()));
        ui.add_space(4.0);
        if hits.is_empty() {
            ui.label(RichText::new(t("No hits.")).size(12.0).color(theme::TEXT_MUTED()));
        } else {
            egui::Frame::NONE
                .fill(theme::BG_SOFT())
                .stroke(Stroke::new(1.0_f32, theme::BORDER_SOFT()))
                .corner_radius(8)
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    egui::ScrollArea::vertical().id_salt("online_interpro_hits").max_height(250.0).auto_shrink([false, false]).show(ui, |ui| {
                        egui::Frame::NONE.inner_margin(egui::Margin::symmetric(10, 6)).show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.with_layout(Layout::top_down(Align::LEFT), |ui| {
                                for h in hits {
                                    ui.horizontal(|ui| {
                                        let src = online::domain_source_label(&h.source);
                                        let (bg, fg) = if h.source == "interpro" {
                                            (theme::ACCENT_SOFT(), theme::ACCENT_DARK())
                                        } else {
                                            (theme::BG_PANEL(), theme::TEXT_MUTED())
                                        };
                                        theme::badge(ui, &src, bg, fg);
                                        ui.label(RichText::new(&h.accession).font(theme::mono(11.0)).color(theme::TEXT_MUTED()));
                                        ui.label(RichText::new(&h.name).font(theme::bold(12.0)).color(theme::TEXT()));
                                    });
                                    let mut parts: Vec<String> = Vec::new();
                                    if !h.kind.is_empty() {
                                        parts.push(h.kind.clone());
                                    }
                                    if !h.ranges.is_empty() {
                                        parts.push(h.ranges.iter().map(|(s, e)| format!("{}–{}", s, e)).collect::<Vec<_>>().join(", "));
                                    }
                                    if let Some(sc) = h.score {
                                        parts.push(if sc > 0.0 && sc < 0.01 { format!("E = {:.1e}", sc) } else { format!("score {:.1}", sc) });
                                    }
                                    if !h.integrated.is_empty() {
                                        parts.push(format!("part of {}", h.integrated));
                                    }
                                    ui.horizontal(|ui| {
                                        ui.add_space(8.0);
                                        ui.add(egui::Label::new(RichText::new(parts.join(" · ")).size(11.0).color(theme::TEXT_MUTED())).truncate());
                                    });
                                }
                            });
                        });
                    });
                });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn collect_texts(shapes: &[egui::epaint::ClippedShape]) -> Vec<String> {
        fn walk(shape: &egui::Shape, out: &mut Vec<String>) {
            match shape {
                egui::Shape::Text(ts) => out.push(ts.galley.text().to_string()),
                egui::Shape::Vec(v) => {
                    for s in v {
                        walk(s, out);
                    }
                }
                _ => {}
            }
        }
        let mut out = Vec::new();
        for cs in shapes {
            walk(&cs.shape, &mut out);
        }
        out
    }

    fn text_rect(shapes: &[egui::epaint::ClippedShape], label: &str) -> Option<egui::Rect> {
        fn walk(shape: &egui::Shape, label: &str, out: &mut Option<egui::Rect>) {
            match shape {
                egui::Shape::Text(ts) => {
                    if ts.galley.text().trim() == label {
                        *out = Some(egui::Rect::from_min_size(ts.pos, ts.galley.size()));
                    }
                }
                egui::Shape::Vec(v) => {
                    for s in v {
                        walk(s, label, out);
                    }
                }
                _ => {}
            }
        }
        let mut out = None;
        for cs in shapes {
            walk(&cs.shape, label, &mut out);
        }
        out
    }
    use genecraft::model::Feature;
    use genecraft::online::BlastHit;

    fn gfp_doc() -> DnaDoc {
        // first 66 nt of the GFP CDS: ATG AGT AAA GGA GAA GAA CTT TTC ACT GGA GTT GTC CCA ATT CTT GTT GAA TTA GAT GGT GAT GTT
        let seq = b"ATGAGTAAAGGAGAAGAACTTTTCACTGGAGTTGTCCCAATTCTTGTTGAATTAGATGGTGATGTT";
        DnaDoc::new(1, "gfp_test.dna", seq.to_vec())
    }

    #[test]
    fn query_resolution_reads_whole_selection_cds_and_pasted() {
        let mut d = gfp_doc();
        let id = d.add_feature(Feature::new(0, "GFP", "CDS", 0, d.seq.len(), 1, "#00aa00"));
        let mut st = OnlineState::new();
        st.normalize(Some(&d));
        // megablast (default): whole sequence
        assert_eq!(st.blast_kind(), QueryKind::Nucleotide);
        assert_eq!(st.resolve_blast_query(Some(&d)).unwrap(), String::from_utf8_lossy(&d.seq).to_string());
        // selection
        d.selection = Some((3, 9));
        st.nt_source = 1;
        st.normalize(Some(&d));
        assert_eq!(st.resolve_blast_query(Some(&d)).unwrap(), "AGTAAA");
        // clearing the selection falls back to the whole sequence
        d.selection = None;
        st.normalize(Some(&d));
        assert_eq!(st.nt_source, 0);
        // pasted nucleotide: FASTA header ignored, U→T, non-IUPAC letters dropped
        st.nt_source = 2;
        st.pasted = ">my gene\nacgt uu n?z\nACGT".to_string();
        assert_eq!(st.resolve_blast_query(Some(&d)).unwrap(), "ACGTTTNACGT");
        st.pasted = "  >only a header\n".to_string();
        assert!(st.resolve_blast_query(Some(&d)).is_err());
        // without a document only a pasted sequence is offered
        let mut st2 = OnlineState::new();
        st2.normalize(None);
        assert_eq!(st2.nt_source, 2);
        st2.pasted = "CCCCAAAA".to_string();
        assert_eq!(st2.resolve_blast_query(None).unwrap(), "CCCCAAAA");

        // protein program: the CDS translation
        st.program_idx = online::program_index("blastp");
        assert_eq!(st.blast_kind(), QueryKind::Protein);
        st.prot_source = 0;
        let expected = d.features[0].compute_translation(&d.seq, d.len()).trim_end_matches('*').to_string();
        assert!(expected.starts_with("MSKGEELFTG"), "{}", expected);
        assert_eq!(st.resolve_blast_query(Some(&d)).unwrap(), expected);
        // an out-of-range protein source falls back to the default CDS; the pasted slot is
        // right after the last CDS
        st.prot_source = 5;
        st.normalize(Some(&d));
        assert_eq!(st.prot_source, 0, "falls back to the default CDS");
        st.prot_source = 1;
        st.normalize(Some(&d));
        assert_eq!(st.prot_source, 1);
        assert!(st.resolve_blast_query(Some(&d)).is_err());
        st.pasted = ">sp|X\nmSkG eel f*".to_string();
        assert_eq!(st.resolve_blast_query(Some(&d)).unwrap(), "MSKGEELF");
        let no_cds = DnaDoc::new(2, "plain.dna", b"ACGTACGT".to_vec());
        assert!(st.resolve_blast_query(Some(&no_cds)).unwrap() == "MSKGEELF");
        let _ = id;
        // option lists
        let nt = nt_source_options(Some(&d));
        assert_eq!(nt.iter().map(|(i, _)| *i).collect::<Vec<_>>(), vec![0, 2]);
        d.selection = Some((0, 4));
        let nt = nt_source_options(Some(&d));
        assert_eq!(nt.iter().map(|(i, _)| *i).collect::<Vec<_>>(), vec![0, 1, 2]);
        let prot = protein_source_options(Some(&d));
        assert_eq!(prot.len(), 2);
        assert!(prot[0].1.contains("GFP (CDS,"), "{}", prot[0].1);
        assert_eq!(prot[1].0, 1);
        let none = protein_source_options(None);
        assert_eq!(none.len(), 1);
        assert_eq!(none[0].0, 0);
    }

    #[test]
    fn swiss_model_protein_comes_from_the_same_sources() {
        let mut d = gfp_doc();
        d.add_feature(Feature::new(0, "GFP", "CDS", 0, d.seq.len(), 1, "#00aa00"));
        let mut st = OnlineState::with_tab(OnlineTab::SwissModel);
        st.normalize(Some(&d));
        assert!(st.resolve_sm_protein(Some(&d)).unwrap().starts_with("MSKGEELFTG"));
        st.sm_source = 1;
        assert!(st.resolve_sm_protein(Some(&d)).is_err());
        st.sm_pasted = "MV SK\tGEEL".to_string();
        assert_eq!(st.resolve_sm_protein(Some(&d)).unwrap(), "MVSKGEEL");
        // the two pasted buffers are separate
        assert!(st.pasted.is_empty());
        st.normalize(None);
        assert_eq!(st.sm_source, 0);
        assert_eq!(st.resolve_sm_protein(None).unwrap(), "MVSKGEEL");
    }

    #[test]
    fn default_protein_source_is_the_selected_or_longest_cds() {
        let mut d = gfp_doc();
        // short CDS first, long CDS second
        let short_id = d.add_feature(Feature::new(0, "short", "CDS", 0, 9, 1, "#00aa00"));
        let long_id = d.add_feature(Feature::new(0, "long", "CDS", 0, d.seq.len(), 1, "#00aa00"));
        let mut st = OnlineState::new();
        st.normalize(Some(&d));
        assert_eq!(st.prot_source, 1, "longest CDS is preferred");
        assert_eq!(st.sm_source, 1);
        assert!(st.resolve_blast_query(Some(&d)).is_ok());
        // the selected CDS wins when there is one
        d.selected_feature = Some(short_id);
        let mut st2 = OnlineState::with_tab(OnlineTab::SwissModel);
        st2.normalize(Some(&d));
        assert_eq!(st2.prot_source, 0);
        assert_eq!(st2.sm_source, 0);
        assert_eq!(st2.resolve_sm_protein(Some(&d)).unwrap(), "MSK");
        // a selection that is not a CDS is ignored
        let other = d.add_feature(Feature::new(0, "promoter", "promoter", 0, 20, 1, "#aa0000"));
        d.selected_feature = Some(other);
        st.normalize(Some(&d));
        assert_eq!(st.prot_source, 1);
        assert_eq!(st.sm_source, 1);
        let _ = long_id;
        // a document without CDS uses the pasted slot
        let plain = DnaDoc::new(2, "plain.dna", b"ACGTACGT".to_vec());
        let mut st3 = OnlineState::new();
        st3.normalize(Some(&plain));
        assert_eq!(st3.prot_source, 0);
        assert_eq!(st3.sm_source, 0);
        st3.pasted = "MKV".to_string();
        // nucleotide program: the whole document; protein program: the pasted protein
        assert_eq!(st3.resolve_blast_query(Some(&plain)).unwrap(), "ACGTACGT");
        st3.program_idx = online::program_index("blastp");
        assert_eq!(st3.resolve_blast_query(Some(&plain)).unwrap(), "MKV");
    }

    #[test]
    fn online_tab_names_map_to_tabs() {
        assert_eq!(OnlineTab::from_name("online"), OnlineTab::Blast);
        assert_eq!(OnlineTab::from_name("blast"), OnlineTab::Blast);
        assert_eq!(OnlineTab::from_name("swissmodel"), OnlineTab::SwissModel);
        assert_eq!(OnlineTab::from_name("swiss_model"), OnlineTab::SwissModel);
        assert_eq!(OnlineTab::from_name("download"), OnlineTab::Download);
        assert_eq!(OnlineTab::from_name("ncbi"), OnlineTab::Blast);
        assert_eq!(OnlineTab::from_name("search"), OnlineTab::Search);
        assert_eq!(OnlineTab::from_name("uniprot"), OnlineTab::Search);
        assert_eq!(OnlineTab::from_name("rcsb_pdb"), OnlineTab::Search);
        assert_eq!(OnlineTab::from_name("addgene"), OnlineTab::Search);
    }

    #[test]
    fn search_messages_fill_the_results_or_the_error() {
        let (tx, rx) = mpsc::channel::<Result<SearchResults, String>>();
        let mut st = OnlineState::with_tab(OnlineTab::Search);
        st.search_job = Some(SearchJob { rx, cancel: Arc::new(AtomicBool::new(false)) });
        poll_search(&mut st);
        assert!(st.search_job.is_some(), "no answer yet: the job stays");
        assert!(st.search_results.is_none());
        let res = SearchResults {
            hits: vec![online::SearchHit { id: "P42212".into(), title: "Green fluorescent protein".into(), detail: "Aequorea victoria · 238 aa".into() }],
            total: None,
        };
        tx.send(Ok(res)).unwrap();
        poll_search(&mut st);
        assert!(st.search_job.is_none());
        assert_eq!(st.search_results.as_ref().unwrap().hits[0].id, "P42212");
        assert!(st.search_error.is_none());
        // a failed search leaves the error and clears old hits
        let (tx2, rx2) = mpsc::channel::<Result<SearchResults, String>>();
        st.search_job = Some(SearchJob { rx: rx2, cancel: Arc::new(AtomicBool::new(false)) });
        tx2.send(Err("The search could not reach the database.".into())).unwrap();
        poll_search(&mut st);
        assert!(st.search_job.is_none());
        assert!(st.search_results.is_none());
        assert!(st.search_error.as_deref().unwrap().contains("could not reach"));
        // the worker vanishing without an answer is reported, not left spinning
        let (tx3, rx3) = mpsc::channel::<Result<SearchResults, String>>();
        st.search_job = Some(SearchJob { rx: rx3, cancel: Arc::new(AtomicBool::new(false)) });
        drop(tx3);
        poll_search(&mut st);
        assert!(st.search_job.is_none());
        assert!(st.search_error.as_deref().unwrap().contains("stopped unexpectedly"));
        // an empty query starts no job
        st.search_query = "   ".into();
        start_search(&mut st);
        assert!(st.search_job.is_none());
    }

    #[test]
    fn search_tab_lists_hits_and_a_click_starts_the_fetch() {
        let ctx = egui::Context::default();
        ctx.set_fonts(theme::fonts());
        theme::apply(&ctx, false);
        let mut st = OnlineState::with_tab(OnlineTab::Search);
        st.search_query = "gfp".into();
        st.search_results = Some(SearchResults {
            hits: vec![
                online::SearchHit { id: "P42212".into(), title: "Green fluorescent protein".into(), detail: "Aequorea victoria · 238 aa".into() },
                online::SearchHit { id: "Q8W4P9".into(), title: "Protein TRANSPARENT TESTA 9".into(), detail: "Arabidopsis thaliana · 837 aa".into() },
            ],
            total: Some(1506),
        });
        let mut actions: Vec<Action> = Vec::new();
        let frame = |st: &mut OnlineState, actions: &mut Vec<Action>, events: Vec<egui::Event>| {
            let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::Vec2::new(1280.0, 1000.0))), events, ..Default::default() };
            ctx.run(input, |cx| {
                online_dialog(cx, st, None, actions, false);
            })
        };
        let _ = frame(&mut st, &mut actions, Vec::new());
        let out = frame(&mut st, &mut actions, Vec::new());
        let texts = collect_texts(&out.shapes);
        assert!(texts.iter().any(|t| t == "Database Search"), "tab label: {:?}", texts.iter().filter(|t| t.contains("Search") || t.contains("Database")).collect::<Vec<_>>());
        assert!(texts.iter().any(|t| t == "P42212"), "hit id badge");
        assert!(texts.iter().any(|t| t == "Green fluorescent protein"), "hit title");
        assert!(texts.iter().any(|t| t == "2 hit(s) of 1506"), "summary line: {:?}", texts.iter().filter(|t| t.contains("hit(s)")).collect::<Vec<_>>());
        // clicking "Open as New Document" starts a download job for that hit
        let pos = text_rect(&out.shapes, "Open as New Document").expect("open button").center();
        let pointer = |pos: egui::Pos2, pressed: bool| egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE };
        let _ = frame(&mut st, &mut actions, vec![egui::Event::PointerMoved(pos), pointer(pos, true)]);
        let _ = frame(&mut st, &mut actions, vec![pointer(pos, false)]);
        let job = st.dl_job.as_ref().expect("fetch job started");
        assert_eq!(job.total, 1);
        assert_eq!(job.current, "");
    }

    fn fake_download_job(total: usize) -> (mpsc::Sender<DownloadMsg>, DownloadJob) {
        let (tx, rx) = mpsc::channel();
        (tx, DownloadJob { rx, cancel: Arc::new(AtomicBool::new(false)), total, done: 0, current: String::new() })
    }

    #[test]
    fn download_messages_open_records_and_log_failures() {
        let mut st = OnlineState::with_tab(OnlineTab::Download);
        let (tx, job) = fake_download_job(2);
        st.dl_job = Some(job);
        let gb = "LOCUS       NC_005816                96000 bp    DNA     circular BCT 01-JAN-2020\nORIGIN\n        1 atgc\n       21 ttaa\n//\n".to_string();
        tx.send(DownloadMsg::Started { accession: "NC_005816".into() }).unwrap();
        tx.send(DownloadMsg::Record { source: DownloadSource::NcbiNucleotide, accession: "NC_005816".into(), text: gb }).unwrap();
        tx.send(DownloadMsg::Started { accession: "BAD".into() }).unwrap();
        tx.send(DownloadMsg::Failed { accession: "BAD".into(), error: "Error: cannot get sequence".into() }).unwrap();
        tx.send(DownloadMsg::Finished).unwrap();
        let mut actions = Vec::new();
        poll_downloads(&mut st, &mut actions);
        assert!(st.dl_job.is_none());
        assert_eq!(actions.len(), 1);
        match &actions[0] {
            Action::OpenDownloaded { accession, source, text } => {
                assert_eq!(accession, "NC_005816");
                assert_eq!(source, "ncbi_nucleotide");
                assert!(text.starts_with("LOCUS"));
            }
            _ => panic!("expected OpenDownloaded"),
        }
        assert_eq!(st.dl_log.len(), 2);
        assert!(st.dl_log[0].ok);
        assert!(st.dl_log[0].text.contains("NC_005816") && st.dl_log[0].text.contains("8 bp"), "{}", st.dl_log[0].text);
        assert!(!st.dl_log[1].ok);
        assert!(st.dl_log[1].text.contains("could not download") || st.dl_log[1].text.contains("Could not download"), "{}", st.dl_log[1].text);
        assert!(st.dl_log[1].text.contains("BAD"));
    }

    #[test]
    fn blast_messages_fill_the_report_or_the_error() {
        let (tx, rx) = mpsc::channel();
        let mut st = OnlineState::new();
        st.job = Some(BlastJob {
            rx,
            cancel: Arc::new(AtomicBool::new(false)),
            program_idx: online::program_index("blastp"),
            database_idx: online::db_index("swissprot", true),
            rid: None,
            rtoe: 0,
            started: Instant::now(),
        });
        tx.send(BlastMsg::Submitted { rid: "ABC123".into(), rtoe: 12 }).unwrap();
        poll_blast(&mut st);
        let job = st.job.as_ref().unwrap();
        assert_eq!(job.rid.as_deref(), Some("ABC123"));
        assert_eq!(job.rtoe, 12);
        assert!(st.report.is_none());

        let report = BlastReport {
            program: "blastp".into(),
            database: "swissprot".into(),
            query_len: 64,
            hits: vec![BlastHit { num: 1, accession: "P42212".into(), evalue: 1e-30, bit_score: 120.0, align_len: 64, identity: 60, qseq: "MSK".into(), hseq: "MSK".into(), midline: "MSK".into(), ..Default::default() }],
            message: String::new(),
        };
        tx.send(BlastMsg::Done(Ok(report))).unwrap();
        poll_blast(&mut st);
        assert!(st.job.is_none());
        assert_eq!(st.report_title, "blastp vs swissprot");
        assert_eq!(st.report_kind, QueryKind::Protein);
        assert_eq!(st.report.as_ref().unwrap().hits.len(), 1);
        assert_eq!(st.selected_hit, 0);
        assert!(st.error.is_none());

        // a failed search leaves the error and no job
        let (tx2, rx2) = mpsc::channel();
        st.job = Some(BlastJob { rx: rx2, cancel: Arc::new(AtomicBool::new(false)), program_idx: 0, database_idx: 0, rid: None, rtoe: 0, started: Instant::now() });
        tx2.send(BlastMsg::Done(Err("Timed out waiting for NCBI BLAST".into()))).unwrap();
        poll_blast(&mut st);
        assert!(st.job.is_none());
        assert!(st.error.as_deref().unwrap().contains("Timed out"));
    }

    #[test]
    fn long_queries_are_previewed_with_an_ellipsis() {
        assert_eq!(preview("ACGTACGT", 4), "ACGT…");
        assert_eq!(preview("ACGT", 4), "ACGT");
        assert_eq!(preview("", 4), "");
        assert_eq!(clean_nucleotide(""), "");
        assert_eq!(clean_protein(">h\n abc def "), "ABCDEF");
    }
    #[test]
    fn interpro_messages_fill_the_hits_or_the_error() {
        // an empty accession is filled from a protein document once, never after a user edit
        let mut st = OnlineState::with_tab(OnlineTab::Interpro);
        let mut p = DnaDoc::new(1, "sp|P42212|GFP_AEQVI.fasta", b"MSKGEELFTG".to_vec());
        p.is_protein = true;
        p.notes.custom_label = "sp|P42212|GFP_AEQVI".to_string();
        st.normalize(Some(&p));
        assert_eq!(st.interpro_acc, "P42212", "the accession of the document is offered");
        st.interpro_acc = "Q8W4P9".to_string();
        st.interpro_filled = true;
        st.normalize(Some(&p));
        assert_eq!(st.interpro_acc, "Q8W4P9", "a typed accession is not overwritten");

        let (tx, rx) = mpsc::channel::<Result<Vec<online::DomainHit>, String>>();
        let mut st = OnlineState::with_tab(OnlineTab::Interpro);
        st.interpro_job = Some(InterproJob { rx, cancel: Arc::new(AtomicBool::new(false)) });
        poll_interpro(&mut st);
        assert!(st.interpro_job.is_some(), "no answer yet: the job stays");
        tx.send(Ok(vec![online::DomainHit {
            accession: "PF01353".into(),
            source: "pfam".into(),
            kind: "domain".into(),
            name: "GFP".into(),
            integrated: String::new(),
            ranges: vec![(1, 10)],
            score: Some(1e-5),
        }]))
        .unwrap();
        poll_interpro(&mut st);
        assert!(st.interpro_job.is_none());
        assert_eq!(st.interpro_hits.as_ref().unwrap().len(), 1);
        assert!(st.interpro_error.is_none());
        // a failed lookup leaves the error and clears old hits
        let (tx2, rx2) = mpsc::channel::<Result<Vec<online::DomainHit>, String>>();
        st.interpro_job = Some(InterproJob { rx: rx2, cancel: Arc::new(AtomicBool::new(false)) });
        tx2.send(Err("upstream error".into())).unwrap();
        poll_interpro(&mut st);
        assert!(st.interpro_job.is_none());
        assert!(st.interpro_hits.is_none());
        assert_eq!(st.interpro_error.as_deref(), Some("upstream error"));
    }

    #[test]
    fn interpro_tab_is_gated_by_consent_and_lists_hits() {
        let ctx = egui::Context::default();
        ctx.set_fonts(theme::fonts());
        theme::apply(&ctx, false);
        let mut st = OnlineState::with_tab(OnlineTab::Interpro);
        st.interpro_acc = "P42212".into();
        st.interpro_filled = true;
        let mut actions: Vec<Action> = Vec::new();
        let mut frame = |st: &mut OnlineState, actions: &mut Vec<Action>, consent: bool, events: Vec<egui::Event>| {
            let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::Vec2::new(1280.0, 1000.0))), events, ..Default::default() };
            ctx.run(input, |cx| {
                online_dialog(cx, st, None, actions, consent);
            })
        };
        // without consent the note points to Preferences and its button opens them
        let _ = frame(&mut st, &mut actions, false, Vec::new());
        let out = frame(&mut st, &mut actions, false, Vec::new());
        let texts = collect_texts(&out.shapes);
        assert!(texts.iter().any(|t| t == "InterPro Domains"), "tab label: {:?}", texts.iter().filter(|t| t.contains("InterPro")).collect::<Vec<_>>());
        assert!(texts.iter().any(|t| t.contains("terms of use are an agreement you sign yourself")), "consent note: {:?}", texts.iter().filter(|t| t.contains("InterPro")).collect::<Vec<_>>());
        let pos = text_rect(&out.shapes, "Open Preferences").expect("Open Preferences button").center();
        let pointer = |pos: egui::Pos2, pressed: bool| egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE };
        let _ = frame(&mut st, &mut actions, false, vec![egui::Event::PointerMoved(pos), pointer(pos, true)]);
        let _ = frame(&mut st, &mut actions, false, vec![pointer(pos, false)]);
        assert!(actions.iter().any(|a| matches!(a, Action::OpenPrefsDialog)), "Open Preferences pushes its action");

        // with consent and a finished lookup the hits are listed
        st.interpro_hits = Some(vec![
            online::DomainHit { accession: "IPR000786".into(), source: "interpro".into(), kind: "family".into(), name: "Green fluorescent protein, GFP".into(), integrated: String::new(), ranges: vec![(3, 238)], score: None },
            online::DomainHit { accession: "PF01353".into(), source: "pfam".into(), kind: "domain".into(), name: "Green fluorescent protein".into(), integrated: "IPR011584".into(), ranges: vec![(13, 227)], score: Some(2.8e-60) },
        ]);
        let _ = frame(&mut st, &mut actions, true, Vec::new());
        let out = frame(&mut st, &mut actions, true, Vec::new());
        let texts = collect_texts(&out.shapes);
        assert!(texts.iter().any(|t| t == "Pfam"), "source badge: {:?}", texts.iter().filter(|t| t.contains("Pfam") || t.contains("InterPro")).collect::<Vec<_>>());
        assert!(texts.iter().any(|t| t == "PF01353"), "member-database accession");
        assert!(texts.iter().any(|t| t == "Green fluorescent protein, GFP"), "InterPro entry name");
        assert!(texts.iter().any(|t| t == "2 domain hit(s) for P42212"), "{:?}", texts.iter().filter(|t| t.contains("hit(s)")).collect::<Vec<_>>());
        assert!(
            texts.iter().any(|t| t.contains("13–227") && t.contains("E = 2.8e-60") && t.contains("part of IPR011584")),
            "{:?}",
            texts.iter().filter(|t| t.contains("13–227")).collect::<Vec<_>>()
        );
        assert!(texts.iter().any(|t| t.contains("3–238")), "the InterPro range line: {:?}", texts.iter().filter(|t| t.contains("3–238")).collect::<Vec<_>>());
        assert!(!texts.iter().any(|t| t.contains("terms of use")), "the consent note disappears once consent is given");
    }

}
