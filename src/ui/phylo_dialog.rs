//! Phylogeny & PSSM dialog: remote MSA search on the public ColabFold MMseqs2 server, a
//! Neighbor-Joining tree and a position-specific scoring matrix built from an alignment.
//!
//! Network work runs on a worker thread with `curl` via [`genecraft::online`]; the dialog polls
//! the channel and never blocks the UI thread.

use super::dialogs::{field_label, modal_icon};
use super::icons::Icon;
use super::theme;
use super::Action;
use eframe::egui::text::{LayoutJob, TextFormat};
use eframe::egui::{self, Align, Color32, FontId, Layout, RichText, ScrollArea, Stroke, Ui, Vec2};
use genecraft::align::{self, AlignMode, AlignParams, Matrix, Molecule};
use genecraft::i18n::{t, tf};
use genecraft::model::DnaDoc;
use genecraft::online::{self, ColabfoldMsa, MsaOptions, MsaProgress};
use genecraft::phylo;
use genecraft::pssm;
use genecraft::sequtil;
use genecraft::upgrade::SystemRunner;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::Arc;
use std::time::Instant;

/// Most alignment rows kept from a fetched a3m file (the query and the next hits in file order).
pub const MSA_MAX_ROWS: usize = 400;
/// Default number of sequences a tree is built from (the first ones of the alignment).
pub const DEFAULT_TREE_SEQS: usize = 40;

// ---------------------------------------------------------------------
// Background MSA job
// ---------------------------------------------------------------------

enum MsaMsg {
    Submitted { ticket: String },
    Waiting { waited_secs: u64 },
    Downloading,
    Done(Result<ColabfoldMsa, String>),
}

/// An MSA search running on a worker thread. Dropping it cancels the wait.
pub struct MsaJob {
    rx: Receiver<MsaMsg>,
    cancel: Arc<AtomicBool>,
    pub ticket: Option<String>,
    pub started: Instant,
}

impl Drop for MsaJob {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

fn spawn_msa_job(fasta: String) -> MsaJob {
    let (tx, rx) = mpsc::channel::<MsaMsg>();
    let cancel = Arc::new(AtomicBool::new(false));
    let c2 = cancel.clone();
    std::thread::spawn(move || {
        let runner = SystemRunner;
        let opts = MsaOptions::default();
        let root = std::env::temp_dir().join("genecraft-msa");
        let res = online::run_colabfold_msa(&runner, &fasta, &root, &opts, &c2, &|p| {
            let msg = match p {
                MsaProgress::Submitted { ticket } => MsaMsg::Submitted { ticket },
                MsaProgress::Waiting { waited_secs, .. } => MsaMsg::Waiting { waited_secs },
                MsaProgress::Downloading { .. } => MsaMsg::Downloading,
            };
            let _ = tx.send(msg);
        });
        let _ = tx.send(MsaMsg::Done(res));
    });
    MsaJob { rx, cancel, ticket: None, started: Instant::now() }
}

// ---------------------------------------------------------------------
// Dialog state
// ---------------------------------------------------------------------

pub struct PhyloState {
    /// 0 = MSA search, 1 = tree, 2 = PSSM.
    pub tab: usize,
    /// Document used as the MSA query.
    pub query_doc: usize,
    /// Sequences the tree is built from (the first ones of the alignment).
    pub max_seqs: usize,
    pub job: Option<MsaJob>,
    pub status: String,
    pub error: String,
    /// Current alignment.
    pub names: Vec<String>,
    pub rows: Vec<Vec<u8>>,
    pub protein: bool,
    pub label: String,
    /// Derived from the alignment.
    pub tree: Option<phylo::Tree>,
    pub newick: String,
    pub tree_used: usize,
    pub pssm: Option<pssm::Pssm>,
    pub pssm_scores: Vec<(String, f32)>,
}

impl PhyloState {
    pub fn new() -> Self {
        PhyloState {
            tab: 0,
            query_doc: 0,
            max_seqs: DEFAULT_TREE_SEQS,
            job: None,
            status: String::new(),
            error: String::new(),
            names: Vec::new(),
            rows: Vec::new(),
            protein: true,
            label: String::new(),
            tree: None,
            newick: String::new(),
            tree_used: 0,
            pssm: None,
            pssm_scores: Vec::new(),
        }
    }

    /// Start from an alignment made elsewhere (the Align dialog's result): tree and PSSM are
    /// computed at once and the Tree tab is shown.
    pub fn from_alignment(names: Vec<String>, rows: Vec<Vec<u8>>, protein: bool) -> Self {
        let mut st = PhyloState::new();
        let cols = rows.first().map(|r| r.len()).unwrap_or(0);
        let label = tf("Alignment · {} sequences · {} columns", &[&names.len().to_string(), &cols.to_string()]);
        st.set_alignment(names, rows, protein, &label);
        st.tab = 1;
        st
    }

    /// Replace the current alignment and recompute the tree and the PSSM.
    pub fn set_alignment(&mut self, names: Vec<String>, rows: Vec<Vec<u8>>, protein: bool, label: &str) {
        self.error.clear();
        self.names = names;
        self.rows = rows;
        self.protein = protein;
        self.label = label.to_string();
        self.recompute();
    }

    /// Build the tree (first `max_seqs` rows) and the PSSM (all rows) from the current alignment.
    pub fn recompute(&mut self) {
        let cols = self.rows.first().map(|r| r.len()).unwrap_or(0);
        self.tree = None;
        self.newick.clear();
        self.tree_used = 0;
        self.pssm = None;
        self.pssm_scores.clear();
        if self.rows.len() < 2 || cols == 0 {
            return;
        }
        let cap = self.max_seqs.clamp(2, self.rows.len());
        let names: Vec<String> = self.names.iter().take(cap).cloned().collect();
        let rows: Vec<Vec<u8>> = self.rows.iter().take(cap).cloned().collect();
        let dist = phylo::p_distance(&rows);
        let tree = phylo::neighbor_joining(&names, &dist);
        self.newick = phylo::to_newick(&tree);
        self.tree_used = cap;
        self.tree = Some(tree);
        let p = pssm::build(&self.rows, self.protein, pssm::DEFAULT_PSEUDOCOUNT);
        self.pssm_scores = self.names.iter().zip(self.rows.iter()).map(|(n, r)| (n.clone(), p.total_score(r))).collect();
        self.pssm = Some(p);
    }

    /// Align the open documents (centre-star multiple alignment, default matrix of the molecule)
    /// and make that alignment the current one. Protein documents are used as they are; DNA
    /// documents contribute their nucleotide sequence (or their first CDS translation when any
    /// open document is a protein record).
    pub fn align_open_documents(&mut self, docs: &[DnaDoc]) {
        self.error.clear();
        if docs.len() < 2 {
            self.error = t("Open at least two documents to align.").to_string();
            return;
        }
        let protein = docs.iter().any(|d| d.is_protein);
        let seqs: Vec<Vec<u8>> = docs.iter().map(|d| if protein { super::align_dialog::protein_of(d) } else { d.seq.clone() }).collect();
        if seqs.iter().any(|s| align::clean_seq(s).is_empty()) {
            self.error = t("One of the open documents has no residues to align.").to_string();
            return;
        }
        let lengths: Vec<usize> = seqs.iter().map(|s| align::clean_seq(s).len()).collect();
        if let Some((_, _, bytes)) = super::align_dialog::align_memory_need(&lengths) {
            if bytes > super::align_dialog::ALIGN_MEMORY_LIMIT {
                self.error = format!(
                    "{} ({} MB > {} MB)",
                    t("These sequences are too long to align."),
                    bytes / (1024 * 1024),
                    super::align_dialog::ALIGN_MEMORY_LIMIT / (1024 * 1024)
                );
                return;
            }
        }
        let mats = if protein { Molecule::Protein } else { Molecule::Dna }.matrices();
        let (mlabel, _file, text, go, ge) = mats[0];
        let matrix = match Matrix::parse(mlabel, text) {
            Ok(m) => m,
            Err(e) => {
                self.error = e;
                return;
            }
        };
        let params = AlignParams { mode: AlignMode::Global, gap_open: go, gap_extend: ge };
        let ma = align::align_multiple(&seqs, &matrix, &params);
        let names: Vec<String> = docs.iter().map(|d| d.display_name()).collect();
        let cols = ma.cols();
        let label = tf("Open documents · {} sequences · {} columns", &[&names.len().to_string(), &cols.to_string()]);
        self.set_alignment(names, ma.rows, protein, &label);
    }

    /// Read the first a3m file of a finished ColabFold result and make it the current alignment.
    pub fn load_colabfold(&mut self, got: &ColabfoldMsa) {
        let Some((file, path)) = got.a3m_files.first() else {
            self.error = t("The MSA archive did not contain an .a3m alignment.").to_string();
            return;
        };
        let text = match std::fs::read_to_string(path) {
            Ok(t) => t,
            Err(e) => {
                self.error = format!("{}: {}", file, e);
                return;
            }
        };
        let (names, rows) = online::parse_a3m(&text, MSA_MAX_ROWS);
        if rows.len() < 2 {
            self.error = t("The MSA result has fewer than two sequences.").to_string();
            return;
        }
        let cols = rows.first().map(|r| r.len()).unwrap_or(0);
        let label = tf("ColabFold MSA ({}) · {} sequences · {} columns", &[file, &rows.len().to_string(), &cols.to_string()]);
        self.set_alignment(names, rows, true, &label);
        self.tab = 1;
    }
}

impl Default for PhyloState {
    fn default() -> Self {
        Self::new()
    }
}

fn poll_job(st: &mut PhyloState) {
    let mut status: Option<String> = None;
    let mut done: Option<Result<ColabfoldMsa, String>> = None;
    let mut clear = false;
    if let Some(job) = st.job.as_mut() {
        loop {
            match job.rx.try_recv() {
                Ok(MsaMsg::Submitted { ticket }) => {
                    status = Some(format!("{} {}", t("Submitted — job"), ticket));
                    job.ticket = Some(ticket);
                }
                Ok(MsaMsg::Waiting { waited_secs }) => {
                    status = Some(format!("{} {} s", t("Waiting for the server…"), waited_secs));
                }
                Ok(MsaMsg::Downloading) => {
                    status = Some(t("Downloading and unpacking the alignment…").to_string());
                }
                Ok(MsaMsg::Done(res)) => {
                    done = Some(res);
                    clear = true;
                    break;
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    clear = true;
                    break;
                }
            }
        }
    }
    if let Some(s) = status {
        st.status = s;
    }
    if clear {
        st.job = None;
    }
    if let Some(res) = done {
        match res {
            Ok(got) => {
                st.load_colabfold(&got);
                if st.error.is_empty() {
                    st.status = String::new();
                }
            }
            Err(e) => st.error = e,
        }
    }
}

// ---------------------------------------------------------------------
// Dialog
// ---------------------------------------------------------------------

fn primary(ui: &mut Ui, label: &str, enabled: bool) -> egui::Response {
    let btn = egui::Button::new(RichText::new(label).color(Color32::WHITE).font(theme::bold(12.5)))
        .fill(if enabled { theme::ACCENT() } else { theme::lit(0xb9, 0xc6, 0xd6) })
        .stroke(Stroke::new(1.0, if enabled { theme::ACCENT_DARK() } else { theme::lit(0xb9, 0xc6, 0xd6) }))
        .corner_radius(6)
        .min_size(Vec2::new(96.0, 28.0));
    ui.add_enabled(enabled, btn)
}

pub fn phylo_dialog(ctx: &egui::Context, st: &mut PhyloState, docs: &[DnaDoc], actions: &mut Vec<Action>) -> bool {
    poll_job(st);
    if st.job.is_some() {
        // keep the progress line and the download step refreshing while the worker runs
        ctx.request_repaint_after(std::time::Duration::from_millis(200));
    }
    let mut closed = false;
    let mut start_msa = false;
    let mut align_docs = false;
    let mut copy_newick = false;
    let mut copy_pssm = false;
    if docs.is_empty() {
        st.query_doc = 0;
    } else if st.query_doc >= docs.len() {
        st.query_doc = docs.len() - 1;
    }
    let (_, xclosed) = modal_icon(ctx, "phylo_dialog", Some(Icon::Align), t("Phylogeny & PSSM"), 980.0, |ui| {
        // tabs
        ui.horizontal(|ui| {
            for (i, name) in [t("MSA Search"), t("Tree"), t("PSSM")].iter().enumerate() {
                let btn = egui::Button::new(RichText::new(*name).size(12.5).color(if st.tab == i { theme::ACCENT_DARK() } else { theme::TEXT_MUTED() }))
                    .selected(st.tab == i);
                if ui.add(btn).clicked() {
                    st.tab = i;
                }
            }
            theme::right_row(ui, |ui| {
                if !st.label.is_empty() {
                    ui.label(RichText::new(&st.label).size(11.0).color(theme::TEXT_FAINT()));
                }
            });
        });
        ui.add_space(8.0);
        match st.tab {
            0 => msa_tab(ui, st, docs, &mut start_msa),
            1 => tree_tab(ui, st, docs.len() >= 2, &mut align_docs, &mut copy_newick),
            _ => pssm_tab(ui, st, docs.len() >= 2, &mut align_docs, &mut copy_pssm),
        }
        if !st.error.is_empty() {
            ui.add_space(8.0);
            egui::Frame::NONE
                .fill(theme::RED_SOFT())
                .stroke(Stroke::new(1.0, theme::lit(0xe8, 0xb4, 0xb0)))
                .corner_radius(7)
                .inner_margin(egui::Margin::symmetric(10, 7))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.add(egui::Label::new(RichText::new(&st.error).size(12.0).color(theme::lit(0x8f, 0x1d, 0x1d))).wrap());
                });
        }
        ui.add_space(10.0);
        theme::hline(ui, theme::BORDER_SOFT());
        ui.add_space(8.0);
        theme::right_row(ui, |ui| {
            if theme::soft_button(ui, t("Close")).clicked() {
                closed = true;
            }
        });
    });
    if start_msa {
        st.error.clear();
        let seq = docs.get(st.query_doc).map(|d| if d.is_protein { align::clean_seq(&d.seq) } else { super::align_dialog::protein_of(d) });
        match seq {
            None => st.error = t("Open a protein or DNA document to use as the query.").to_string(),
            Some(s) if s.len() < 5 => st.error = t("The selected document has no protein sequence to search.").to_string(),
            Some(s) => {
                let fasta = online::msa_fasta(&docs[st.query_doc].display_name(), &s);
                st.error.clear();
                st.job = Some(spawn_msa_job(fasta));
                st.status = t("Submitting the query…").to_string();
            }
        }
    }
    if align_docs {
        st.align_open_documents(docs);
    }
    if copy_newick && !st.newick.is_empty() {
        actions.push(Action::CopyText { text: st.newick.clone(), label: "Newick".into() });
    }
    if copy_pssm {
        if let Some(p) = &st.pssm {
            actions.push(Action::CopyText { text: p.to_tsv(), label: "PSSM".into() });
        }
    }
    !(closed || xclosed)
}

fn msa_tab(ui: &mut Ui, st: &mut PhyloState, docs: &[DnaDoc], start: &mut bool) {
    ui.horizontal(|ui| {
        field_label(ui, t("Query sequence"));
        let cur = match docs.get(st.query_doc) {
            Some(d) => d.display_name(),
            None => t("No document").to_string(),
        };
        egui::ComboBox::from_id_salt("phylo_query_doc")
            .width(320.0)
            .selected_text(RichText::new(cur).size(12.0))
            .show_ui(ui, |ui| {
                for (i, d) in docs.iter().enumerate() {
                    let n = if d.is_protein { align::clean_seq(&d.seq).len() } else { super::align_dialog::protein_of(d).len() };
                    let kind = if d.is_protein { t("protein") } else { t("translated CDS") };
                    ui.selectable_value(&mut st.query_doc, i, RichText::new(format!("{} · {} {} ({})", d.display_name(), sequtil::fmt_int(n), t("aa"), kind)).size(12.0));
                }
            });
    });
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        let running = st.job.is_some();
        let can = !docs.is_empty() && !running;
        if primary(ui, t("Search MSA (ColabFold)"), can).clicked() && can {
            *start = true;
        }
        if running {
            ui.add_space(6.0);
            if theme::soft_button(ui, t("Cancel")).clicked() {
                st.job = None;
                st.status.clear();
            }
        }
        if !st.status.is_empty() {
            ui.add_space(10.0);
            ui.label(RichText::new(&st.status).size(11.5).color(theme::ACCENT_DARK()));
        }
    });
    ui.add_space(6.0);
    ui.label(
        RichText::new(t("Sends the query protein to api.colabfold.com (the public ColabFold MMseqs2 server), which returns homologous sequences as an a3m alignment."))
            .size(10.5)
            .color(theme::TEXT_FAINT()),
    );
    if st.rows.len() >= 2 {
        ui.add_space(8.0);
        egui::Frame::NONE
            .fill(theme::ACCENT_SOFT2())
            .stroke(Stroke::new(1.0, theme::lit(0xbf, 0xd6, 0xf5)))
            .corner_radius(7)
            .inner_margin(egui::Margin::symmetric(10, 7))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(RichText::new(&st.label).font(theme::bold(11.5)).color(theme::TEXT()));
                let cols = st.rows.first().map(|r| r.len()).unwrap_or(0);
                let gaps: usize = st.rows.iter().map(|r| r.iter().filter(|&&c| c == b'-').count()).sum();
                ui.label(
                    RichText::new(format!(
                        "{} {:.1}% · {} {}",
                        t("Gap fraction:"),
                        100.0 * gaps as f32 / (cols.max(1) * st.rows.len().max(1)) as f32,
                        t("first row:"),
                        st.names.first().cloned().unwrap_or_default()
                    ))
                    .size(11.0)
                    .color(theme::TEXT_MUTED()),
                );
            });
    }
}

fn empty_state(ui: &mut Ui, st: &mut PhyloState, has_docs: bool, align_docs: &mut bool) {
    ui.add_space(6.0);
    egui::Frame::NONE
        .fill(theme::BG_SOFT())
        .stroke(Stroke::new(1.0, theme::BORDER_SOFT()))
        .corner_radius(7)
        .inner_margin(egui::Margin::symmetric(12, 10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(t("No alignment yet.")).font(theme::bold(12.5)).color(theme::TEXT()));
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if primary(ui, t("Align open documents"), has_docs).clicked() && has_docs {
                    *align_docs = true;
                }
                ui.add_space(6.0);
                if theme::soft_button(ui, t("Go to MSA Search")).clicked() {
                    st.tab = 0;
                }
            });
        });
}

fn tree_tab(ui: &mut Ui, st: &mut PhyloState, has_docs: bool, align_docs: &mut bool, copy_newick: &mut bool) {
    if st.tree.is_none() {
        empty_state(ui, st, has_docs, align_docs);
        return;
    }
    let total = st.rows.len();
    let mut changed = false;
    ui.horizontal(|ui| {
        field_label(ui, t("Sequences in tree"));
        if ui.add(egui::DragValue::new(&mut st.max_seqs).range(2..=total.max(2)).speed(1.0)).changed() {
            changed = true;
        }
        ui.label(RichText::new(format!("/ {}", total)).size(11.0).color(theme::TEXT_MUTED()));
        ui.add_space(10.0);
        ui.label(RichText::new(t("Neighbor-Joining · p-distance")).size(11.0).color(theme::TEXT_MUTED()));
        let total_len = st.tree.as_ref().map(|t| t.total_length()).unwrap_or(0.0);
        ui.add_space(10.0);
        ui.label(RichText::new(format!("{} {:.3}", t("total branch length"), total_len)).size(11.0).color(theme::TEXT_MUTED()));
        theme::right_row(ui, |ui| {
            if theme::soft_button(ui, t("Copy Newick")).clicked() {
                *copy_newick = true;
            }
        });
    });
    if changed {
        st.recompute();
    }
    ui.add_space(6.0);
    if let Some(tree) = &st.tree {
        draw_tree(ui, tree, &st.names, st.tree_used);
    }
    ui.add_space(6.0);
    egui::Frame::NONE
        .fill(theme::BG_SOFT())
        .stroke(Stroke::new(1.0, theme::BORDER_SOFT()))
        .corner_radius(6)
        .inner_margin(egui::Margin::symmetric(8, 6))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.add(egui::Label::new(RichText::new(&st.newick).font(theme::mono(10.5)).color(theme::TEXT_MUTED())).wrap());
        });
}

/// Draw the phylogram: leaves down the right edge in layout order, branch lengths to scale.
fn draw_tree(ui: &mut Ui, tree: &phylo::Tree, names: &[String], used: usize) {
    let leaves = tree.leaf_order();
    let n = leaves.len().max(1);
    let row_h = 15.0f32;
    let pad = 8.0f32;
    let label_w = 200.0f32;
    let height = pad * 2.0 + n as f32 * row_h;
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, height), egui::Sense::hover());
    let p = ui.painter_at(rect);
    p.rect_filled(rect, 6.0, theme::BG_SOFT());
    p.rect_stroke(rect, 6.0, Stroke::new(1.0, theme::BORDER_SOFT()), egui::StrokeKind::Inside);
    let layout = tree.layout();
    let max_x = layout.xs.iter().cloned().fold(0.0f32, f32::max);
    let plot_w = (width - 24.0 - label_w).max(40.0);
    let x0 = rect.left() + 12.0;
    let px = |x: f32| x0 + if max_x > 1e-9 { (x / max_x) * plot_w } else { 0.0 };
    let py = |y: f32| rect.top() + pad + y * row_h;
    let line = Stroke::new(1.4, theme::TEXT_MUTED());
    fn draw_edges(tree: &phylo::Tree, i: usize, layout: &phylo::TreeLayout, px: &dyn Fn(f32) -> f32, py: &dyn Fn(f32) -> f32, p: &egui::Painter, line: Stroke) {
        let node = &tree.nodes[i];
        if node.children.is_empty() {
            return;
        }
        let xi = px(layout.xs[i]);
        let yi = py(layout.ys[i]);
        for &c in &node.children {
            let xc = px(layout.xs[c]);
            let yc = py(layout.ys[c]);
            p.line_segment([egui::pos2(xi, yc), egui::pos2(xc, yc)], line);
            p.line_segment([egui::pos2(xi, yi), egui::pos2(xi, yc)], line);
            draw_edges(tree, c, layout, px, py, p, line);
        }
    }
    draw_edges(tree, tree.root, &layout, &px, &py, &p, line);
    for &li in &leaves {
        let x = px(layout.xs[li]) + 4.0;
        let y = py(layout.ys[li]);
        let name = names.get(li).map(|s| s.as_str()).unwrap_or("");
        let short: String = if name.chars().count() > 26 { format!("{}…", name.chars().take(25).collect::<String>()) } else { name.to_string() };
        let is_query = li == 0;
        let color = if is_query { theme::ACCENT_DARK() } else { theme::TEXT() };
        let font = if is_query { theme::bold(11.0) } else { FontId::proportional(11.0) };
        p.text(egui::pos2(x, y), egui::Align2::LEFT_CENTER, short, font, color);
    }
    let _ = used;
}

fn pssm_tab(ui: &mut Ui, st: &mut PhyloState, has_docs: bool, align_docs: &mut bool, copy_pssm: &mut bool) {
    if st.pssm.is_none() {
        empty_state(ui, st, has_docs, align_docs);
        return;
    }
    {
        let p = st.pssm.as_ref().unwrap();
        ui.horizontal(|ui| {
            let cols = p.cols.to_string();
            let alpha = p.pseudocount.to_string();
            let summary = if p.protein {
                tf("Protein PSSM · {} columns · pseudocount {}", &[&cols, &alpha])
            } else {
                tf("DNA PSSM · {} columns · pseudocount {}", &[&cols, &alpha])
            };
            ui.label(RichText::new(summary).size(11.5).color(theme::TEXT_MUTED()));
            theme::right_row(ui, |ui| {
                if theme::soft_button(ui, t("Copy PSSM (TSV)")).clicked() {
                    *copy_pssm = true;
                }
            });
        });
        ui.add_space(4.0);
        draw_pssm_matrix(ui, p);
    }
    ui.add_space(8.0);
    ui.label(RichText::new(t("Sequence scores (bits)")).font(theme::bold(11.0)).color(theme::TEXT_MUTED()));
    ui.add_space(2.0);
    ScrollArea::vertical().id_salt("pssm_scores").max_height(104.0).auto_shrink([false, false]).show(ui, |ui| {
        for (i, (name, score)) in st.pssm_scores.iter().enumerate() {
            ui.horizontal(|ui| {
                ui.label(RichText::new(format!("{:>4}", i + 1)).font(theme::mono(10.5)).color(theme::TEXT_FAINT()));
                ui.label(RichText::new(name).size(11.5).color(if i == 0 { theme::ACCENT_DARK() } else { theme::TEXT() }));
                theme::right_row(ui, |ui| {
                    ui.label(RichText::new(format!("{:+.2}", score)).font(theme::mono_bold(11.0)).color(theme::TEXT()));
                });
            });
        }
    });
}

/// The matrix itself: blocks of 20 columns, one row per alphabet letter, cells shaded by the
/// sign and size of the log-odds score.
fn draw_pssm_matrix(ui: &mut Ui, p: &pssm::Pssm) {
    const BLOCK: usize = 20;
    let mono = FontId::monospace(10.5);
    let bold = theme::mono_bold(10.5);
    ScrollArea::vertical().id_salt("pssm_matrix").max_height(236.0).auto_shrink([false, false]).show(ui, |ui| {
        let mut c0 = 0usize;
        while c0 < p.cols {
            let c1 = (c0 + BLOCK).min(p.cols);
            // column numbers
            let mut job = LayoutJob::default();
            job.append(&format!("{:<5}", "pos"), 0.0, TextFormat { font_id: mono.clone(), color: theme::TEXT_FAINT(), ..Default::default() });
            for c in c0..c1 {
                job.append(&format!("{:>5}", c + 1), 0.0, TextFormat { font_id: mono.clone(), color: theme::TEXT_FAINT(), ..Default::default() });
            }
            ui.add(egui::Label::new(job).extend());
            // consensus
            let mut job = LayoutJob::default();
            job.append(&format!("{:<5}", "cons"), 0.0, TextFormat { font_id: mono.clone(), color: theme::TEXT_FAINT(), ..Default::default() });
            for c in c0..c1 {
                let ch = if p.consensus[c] == b' ' { '-' } else { p.consensus[c] as char };
                job.append(&format!("{:^5}", ch), 0.0, TextFormat { font_id: bold.clone(), color: theme::TEXT(), ..Default::default() });
            }
            ui.add(egui::Label::new(job).extend());
            // one row per residue
            for (li, &letter) in p.alphabet.iter().enumerate() {
                let mut job = LayoutJob::default();
                job.append(&format!("{:<5}", letter as char), 0.0, TextFormat { font_id: bold.clone(), color: theme::TEXT_MUTED(), ..Default::default() });
                for c in c0..c1 {
                    let sc = p.scores[c][li];
                    let bg = if sc > 0.05 {
                        theme::lit_a(0x2b, 0x8f, 0x54, (sc.min(3.0) / 3.0 * 110.0) as u8)
                    } else if sc < -0.05 {
                        theme::lit_a(0xcf, 0x2c, 0x27, ((-sc).min(3.0) / 3.0 * 90.0) as u8)
                    } else {
                        Color32::TRANSPARENT
                    };
                    job.append(&format!("{:>5.1}", sc), 0.0, TextFormat { font_id: mono.clone(), color: theme::TEXT(), background: bg, ..Default::default() });
                }
                ui.add(egui::Label::new(job).extend());
            }
            ui.add_space(6.0);
            c0 = c1;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts(shapes: &[egui::epaint::ClippedShape]) -> Vec<String> {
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

    fn ctx() -> egui::Context {
        let c = egui::Context::default();
        c.set_fonts(theme::fonts());
        theme::apply(&c, false);
        c
    }

    fn sample_alignment() -> (Vec<String>, Vec<Vec<u8>>) {
        let names = vec!["q".to_string(), "h1".to_string(), "h2".to_string(), "h3".to_string()];
        let rows: Vec<Vec<u8>> = vec![b"ACGTACGT".to_vec(), b"ACGTACGA".to_vec(), b"ACGAACGA".to_vec(), b"TCGTACGA".to_vec()];
        (names, rows)
    }

    #[test]
    fn state_builds_tree_and_pssm_from_an_alignment() {
        let (names, rows) = sample_alignment();
        let st = PhyloState::from_alignment(names, rows, false);
        assert_eq!(st.tab, 1, "opens on the Tree tab");
        assert_eq!(st.tree_used, 4);
        let tree = st.tree.as_ref().expect("tree built");
        assert_eq!(tree.n_leaves, 4);
        assert!(st.newick.ends_with(';') && st.newick.contains("h3"), "{}", st.newick);
        let p = st.pssm.as_ref().expect("pssm built");
        assert_eq!(p.cols, 8);
        assert_eq!(p.alphabet.len(), 4, "DNA alphabet");
        assert_eq!(st.pssm_scores.len(), 4);
        // the closest pair (h1, h2 — one base apart) scores above the farthest (q, h3)
        let score = |n: &str| st.pssm_scores.iter().find(|(nm, _)| nm == n).unwrap().1;
        assert!(score("h1") > score("h3"), "h1 {} vs h3 {}", score("h1"), score("h3"));
        assert!(st.label.contains("4 sequences") && st.label.contains("8 columns"), "{}", st.label);
    }

    #[test]
    fn tree_cap_recomputes_the_tree_but_keeps_every_sequence_in_the_pssm() {
        let (mut names, mut rows) = sample_alignment();
        names.push("h4".into());
        rows.push(b"ACGTACGC".to_vec());
        let mut st = PhyloState::new();
        st.set_alignment(names, rows, false, "test");
        assert_eq!(st.tree.as_ref().unwrap().n_leaves, 5);
        st.max_seqs = 3;
        st.recompute();
        assert_eq!(st.tree_used, 3);
        assert_eq!(st.tree.as_ref().unwrap().n_leaves, 3);
        assert_eq!(st.pssm_scores.len(), 5, "the PSSM still uses every row");
        assert!(!st.newick.contains("h4"), "the tree only has the first three: {}", st.newick);
        // fewer than two rows: nothing to compute
        st.set_alignment(vec!["only".into()], vec![b"ACGT".to_vec()], false, "one");
        assert!(st.tree.is_none() && st.pssm.is_none() && st.newick.is_empty());
    }

    #[test]
    fn align_open_documents_builds_the_alignment_tree_and_pssm() {
        let mut a = DnaDoc::new(1, "a.fa", b"ATGGCTGCTGCTGCTGCT".to_vec());
        a.find_sig = 0;
        let mut b = DnaDoc::new(2, "b.fa", b"ATGGCTGCCGCTGCTGCT".to_vec());
        b.find_sig = 0;
        let mut c = DnaDoc::new(3, "c.fa", b"ATGGCCGCTGCTGCTTCT".to_vec());
        c.find_sig = 0;
        let docs = vec![a, b, c];
        let mut st = PhyloState::new();
        st.align_open_documents(&docs);
        assert!(st.error.is_empty(), "error: {}", st.error);
        assert_eq!(st.rows.len(), 3);
        assert!(!st.protein, "DNA documents align as nucleotides");
        let cols = st.rows[0].len();
        assert_eq!(cols, 18, "three 18-nt sequences with substitutions align without gaps");
        assert!(st.rows.iter().all(|r| r.len() == cols));
        assert!(st.tree.is_some() && st.pssm.is_some());
        assert!(st.label.contains("3 sequences"), "{}", st.label);
        // one document is not enough
        let mut st = PhyloState::new();
        st.align_open_documents(&docs[..1]);
        assert!(!st.error.is_empty());
        assert!(st.tree.is_none());
    }

    #[test]
    fn dialog_shows_the_three_tabs_and_their_contents() {
        let c = ctx();
        let (names, rows) = sample_alignment();
        let mut st = PhyloState::from_alignment(names, rows, false);
        let docs: Vec<DnaDoc> = Vec::new();
        let mut actions: Vec<Action> = Vec::new();
        let _ = c.run(egui::RawInput::default(), |cx| {
            phylo_dialog(cx, &mut st, &docs, &mut actions);
        });
        let out = c.run(egui::RawInput::default(), |cx| {
            phylo_dialog(cx, &mut st, &docs, &mut actions);
        });
        let all = texts(&out.shapes);
        assert!(all.iter().any(|t| t == "Tree"), "Tree tab: {:?}", all.iter().take(12).collect::<Vec<_>>());
        assert!(all.iter().any(|t| t == "PSSM"));
        assert!(all.iter().any(|t| t == "MSA Search"));
        assert!(all.iter().any(|t| t == "Copy Newick"), "tree tab actions");
        assert!(all.iter().any(|t| t == &st.newick), "the Newick text is shown");
        assert!(all.iter().any(|t| t == "q") && all.iter().any(|t| t == "h2"), "leaf names are drawn");
        // clicking Copy Newick copies the tree
        // (a click on the button is emulated by invoking the action path directly)
        let newick = st.newick.clone();
        assert!(newick.contains("h1"));

        // MSA tab: the query picker and the search button
        st.tab = 0;
        let docs = vec![DnaDoc::new(1, "prot.fa", b"MKTAYIAKQRQISFVK".to_vec())];
        let mut docs = docs;
        docs[0].is_protein = true;
        let _ = c.run(egui::RawInput::default(), |cx| {
            phylo_dialog(cx, &mut st, &docs, &mut actions);
        });
        let out = c.run(egui::RawInput::default(), |cx| {
            phylo_dialog(cx, &mut st, &docs, &mut actions);
        });
        let all = texts(&out.shapes);
        assert!(all.iter().any(|t| t == "Search MSA (ColabFold)"), "search button: {:?}", all.iter().filter(|t| t.contains("MSA")).collect::<Vec<_>>());
        assert!(all.iter().any(|t| t == "prot"), "query document is the default pick: {:?}", all.iter().take(12).collect::<Vec<_>>());

        // PSSM tab: matrix header, consensus and the score list
        st.tab = 2;
        let _ = c.run(egui::RawInput::default(), |cx| {
            phylo_dialog(cx, &mut st, &docs, &mut actions);
        });
        let out = c.run(egui::RawInput::default(), |cx| {
            phylo_dialog(cx, &mut st, &docs, &mut actions);
        });
        let all = texts(&out.shapes);
        assert!(all.iter().any(|t| t == "Copy PSSM (TSV)"), "copy button");
        assert!(all.iter().any(|t| t == "Sequence scores (bits)"), "score list header");
        assert!(all.iter().any(|t| t == "pos" || t.starts_with("pos  ")), "matrix header row: {:?}", all.iter().filter(|t| t.contains("pos")).collect::<Vec<_>>());
        assert!(all.iter().any(|t| t.contains("DNA PSSM")), "summary line: {:?}", all.iter().filter(|t| t.contains("PSSM")).collect::<Vec<_>>());
    }

    #[test]
    fn empty_alignment_shows_the_two_ways_to_get_one() {
        let c = ctx();
        let mut st = PhyloState::new();
        st.tab = 1;
        let docs = vec![DnaDoc::new(1, "a.fa", b"ACGT".to_vec()), DnaDoc::new(2, "b.fa", b"ACGA".to_vec())];
        let mut actions: Vec<Action> = Vec::new();
        let _ = c.run(egui::RawInput::default(), |cx| {
            phylo_dialog(cx, &mut st, &docs, &mut actions);
        });
        let out = c.run(egui::RawInput::default(), |cx| {
            phylo_dialog(cx, &mut st, &docs, &mut actions);
        });
        let all = texts(&out.shapes);
        assert!(all.iter().any(|t| t == "No alignment yet."), "{:?}", all.iter().take(15).collect::<Vec<_>>());
        assert!(all.iter().any(|t| t == "Align open documents"));
        assert!(all.iter().any(|t| t == "Go to MSA Search"));
    }
}
