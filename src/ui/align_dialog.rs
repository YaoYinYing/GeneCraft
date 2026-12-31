//! Align dialog: pairwise (Needleman–Wunsch / Smith–Waterman) and centre-star multiple
//! sequence alignment of the open documents, with a coloured, wrapped result view.

use genecraft::i18n::t as tr;
use super::dialogs::{field_label, modal};
use super::icons::{self, Icon};
use super::theme;
use super::{Action, dialogs};
use eframe::egui::text::{LayoutJob, TextFormat};
use eframe::egui::{self, Align, Color32, FontId, Layout, RichText, ScrollArea, Stroke, Ui, Vec2};
use genecraft::align::{self, AlignMode, AlignParams, Matrix, Molecule};
use genecraft::model::DnaDoc;
use genecraft::sequtil;

/// Per-row statistics shown under the summary box.
#[derive(Clone, Debug)]
pub struct RowStat {
    pub name: String,
    pub detail: String,
}

/// Finished alignment ready for display.
#[derive(Clone, Debug)]
pub struct AlignResult {
    pub names: Vec<String>,
    pub rows: Vec<Vec<u8>>,
    /// Consensus per column (`' '` where there is none).
    pub consensus: Vec<u8>,
    /// Pairwise only: `|` identity, `:` conservative, `.` transition, ` ` otherwise.
    pub match_line: Option<Vec<u8>>,
    pub summary: String,
    pub stats: Vec<RowStat>,
    pub pairwise: bool,
    pub local: bool,
    pub molecule: Molecule,
}

impl AlignResult {
    pub fn columns(&self) -> usize {
        self.rows.first().map(|r| r.len()).unwrap_or(0)
    }

    /// Aligned FASTA text (used by "Copy Alignment").
    pub fn copy_text(&self) -> String {
        align::to_fasta(&self.names, &self.rows, 60)
    }
}

/// Dialog state for the Align Sequences window.
pub struct AlignState {
    pub selected: Vec<bool>,
    pub molecule: Molecule,
    pub mode: AlignMode,
    pub matrix_idx: usize,
    pub gap_open: String,
    pub gap_extend: String,
    pub result: Option<AlignResult>,
    pub error: String,
}

/// Guess whether a sequence is DNA or protein from its letter composition.
pub fn guess_molecule(seq: &[u8]) -> Molecule {
    let letters: Vec<u8> = seq.iter().filter(|b| b.is_ascii_alphabetic()).map(|b| b.to_ascii_uppercase()).collect();
    if letters.is_empty() {
        return Molecule::Dna;
    }
    let dna_like = letters.iter().filter(|b| b"ACGTURYSWKMBDHVN".contains(b)).count();
    if (dna_like as f32) / (letters.len() as f32) >= 0.85 {
        Molecule::Dna
    } else {
        Molecule::Protein
    }
}

/// Protein sequence of a document. A protein record (a downloaded protein FASTA) is used as it
/// is. For a DNA document it is the translation of the first CDS feature large enough to align,
/// taken from the current sequence — the stored `translation` qualifier is kept up to date on
/// every edit, and the sequence itself is the final authority — or, without a CDS, the frame-1
/// translation up to the first stop codon.
pub fn protein_of(doc: &DnaDoc) -> Vec<u8> {
    if doc.is_protein {
        return align::clean_seq(&doc.seq);
    }
    let mut cds: Vec<&genecraft::model::Feature> = doc.features.iter().filter(|f| f.is_cds()).collect();
    cds.sort_by_key(|f| std::cmp::Reverse(f.total_len()));
    for f in &cds {
        let derived = f.compute_translation(&doc.seq, doc.len());
        if derived.chars().filter(|c| c.is_ascii_alphabetic()).count() >= 5 {
            return align::clean_seq(derived.as_bytes());
        }
        if let Some(t) = f.translation() {
            let c = align::clean_seq(t.as_bytes());
            if c.len() >= 5 {
                return c;
            }
        }
    }
    let prot = sequtil::translate_frame(&doc.seq, 0);
    let cut = prot.find('*').unwrap_or(prot.len());
    align::clean_seq(prot[..cut].as_bytes())
}

/// Largest amount of alignment memory a single run may need (256 MiB).
pub const ALIGN_MEMORY_LIMIT: u64 = 256 * 1024 * 1024;

/// Traceback memory an alignment run will need: one byte per matrix cell, `(n + 1) * (m + 1)`,
/// for the largest pair that gets aligned. A pairwise alignment has the one pair; the
/// centre-star multiple alignment scores every pair first (to pick the centre), so its peak is
/// the largest pair among the inputs. Returns `(n, m, bytes)` of that pair, or `None` when there
/// are fewer than two sequences.
pub fn align_memory_need(lengths: &[usize]) -> Option<(usize, usize, u64)> {
    let mut best: Option<(usize, usize, u64)> = None;
    for i in 0..lengths.len() {
        for j in (i + 1)..lengths.len() {
            let cells = (lengths[i] as u64 + 1).saturating_mul(lengths[j] as u64 + 1);
            if best.map(|(_, _, b)| cells > b).unwrap_or(true) {
                best = Some((lengths[i], lengths[j], cells));
            }
        }
    }
    best
}

impl AlignState {
    pub fn new(docs: &[DnaDoc], active: usize) -> Self {
        // "Align open sequences": pre-tick every open document when there are only a few;
        // with many documents open start from just the active one.
        let mut selected = vec![docs.len() <= 6; docs.len()];
        if docs.len() > 6 {
            if let Some(s) = selected.get_mut(active) {
                *s = true;
            }
        }
        if !selected.iter().any(|&s| s) {
            if let Some(s) = selected.get_mut(active) {
                *s = true;
            }
        }
        // The molecule type is carried by the document itself: protein records (downloads) are
        // always proteins; for DNA documents the active sequence decides.
        let molecule = match docs.get(active) {
            Some(d) if d.is_protein => Molecule::Protein,
            Some(d) => guess_molecule(&d.seq),
            None => Molecule::Dna,
        };
        let mats = molecule.matrices();
        let (_, _, _, go, ge) = mats[0];
        AlignState {
            selected,
            molecule,
            mode: AlignMode::Global,
            matrix_idx: 0,
            gap_open: go.to_string(),
            gap_extend: ge.to_string(),
            result: None,
            error: String::new(),
        }
    }

    pub fn set_molecule(&mut self, m: Molecule) {
        if self.molecule != m {
            self.molecule = m;
            self.matrix_idx = 0;
            let mats = m.matrices();
            self.gap_open = mats[0].3.to_string();
            self.gap_extend = mats[0].4.to_string();
            self.result = None;
        }
    }

    /// Number of currently ticked sequences.
    pub fn picked_count(&self, docs_len: usize) -> usize {
        (0..docs_len).filter(|&i| self.selected.get(i).copied().unwrap_or(false)).count()
    }

    /// Run the alignment on the ticked documents; fills `result` or `error`.
    pub fn run(&mut self, docs: &[DnaDoc]) {
        self.error.clear();
        self.result = None;
        let picked: Vec<usize> = (0..docs.len()).filter(|&i| self.selected.get(i).copied().unwrap_or(false)).collect();
        if picked.len() < 2 {
            self.error = "Select at least two sequences to align.".to_string();
            return;
        }
        let go = match self.gap_open.trim().parse::<i32>() {
            Ok(v) if (0..=100).contains(&v) => v,
            _ => {
                self.error = "Gap open must be a whole number between 0 and 100.".to_string();
                return;
            }
        };
        let ge = match self.gap_extend.trim().parse::<i32>() {
            Ok(v) if (0..=100).contains(&v) => v,
            _ => {
                self.error = "Gap extend must be a whole number between 0 and 100.".to_string();
                return;
            }
        };
        let mats = self.molecule.matrices();
        let (label, _file, text, _dgo, _dge) = mats[self.matrix_idx.min(mats.len() - 1)];
        let matrix = match Matrix::parse(label, text) {
            Ok(m) => m,
            Err(e) => {
                self.error = e;
                return;
            }
        };
        let names: Vec<String> = picked.iter().map(|&i| docs[i].display_name()).collect();
        let protein = self.molecule == Molecule::Protein;
        let seqs: Vec<Vec<u8>> = picked
            .iter()
            .map(|&i| if protein { protein_of(&docs[i]) } else { docs[i].seq.clone() })
            .collect();
        if seqs.iter().any(|s| align::clean_seq(s).is_empty()) {
            self.error = "One of the selected sequences has no residues to align.".to_string();
            return;
        }
        // Memory preflight: the pairwise dynamic programming keeps one traceback byte per matrix
        // cell for every pair it aligns, and it runs on the UI thread. Refuse work that clearly
        // would not fit before allocating anything (see `align_memory_need`).
        let lengths: Vec<usize> = seqs.iter().map(|s| align::clean_seq(s).len()).collect();
        if let Some((na, nb, bytes)) = align_memory_need(&lengths) {
            if bytes > ALIGN_MEMORY_LIMIT {
                self.error = format!(
                    "These sequences are too long to align: {} and {} residues need about {} MB of alignment memory (the limit is {} MB). Shorten them or align smaller pieces.",
                    na,
                    nb,
                    bytes / (1024 * 1024),
                    ALIGN_MEMORY_LIMIT / (1024 * 1024)
                );
                return;
            }
        }
        let params = AlignParams { mode: self.mode, gap_open: go, gap_extend: ge };

        if picked.len() == 2 {
            let a = &seqs[0];
            let b = &seqs[1];
            let clean_a = align::clean_seq(a);
            let clean_b = align::clean_seq(b);
            let r = align::align_pair(a, b, &matrix, &params);
            if r.a_aligned.is_empty() {
                self.error = "No positive-scoring local alignment was found. Try Global mode or lower gap costs.".to_string();
                return;
            }
            let match_line = r.match_line(&matrix);
            let mut consensus = Vec::with_capacity(r.a_aligned.len());
            for (&x, &y) in r.a_aligned.iter().zip(r.b_aligned.iter()) {
                if x != b'-' && x == y {
                    consensus.push(x);
                } else {
                    consensus.push(b' ');
                }
            }
            let mut summary = r.summary(&matrix, self.mode, &params);
            if self.mode == AlignMode::Local {
                let la = r.a_aligned.iter().filter(|&&c| c != b'-').count();
                let lb = r.b_aligned.iter().filter(|&&c| c != b'-').count();
                summary.push_str(&format!(
                    " · local segment: {} {}-{} and {} {}-{}",
                    if self.molecule == Molecule::Dna { "nt" } else { "aa" },
                    r.start_a + 1,
                    r.start_a + la,
                    if self.molecule == Molecule::Dna { "nt" } else { "aa" },
                    r.start_b + 1,
                    r.start_b + lb
                ));
            }
            let gaps = |row: &[u8]| row.iter().filter(|&&c| c == b'-').count();
            let unit = if protein { "aa (translated)" } else { "residues" };
            let stats = vec![
                RowStat {
                    name: names[0].clone(),
                    detail: format!("{} {} · {} gap(s) · {:.1}% identity to {}", clean_a.len(), unit, gaps(&r.a_aligned), r.identity() * 100.0, names[1]),
                },
                RowStat {
                    name: names[1].clone(),
                    detail: format!("{} {} · {} gap(s) · {:.1}% identity to {}", clean_b.len(), unit, gaps(&r.b_aligned), r.identity() * 100.0, names[0]),
                },
            ];
            self.result = Some(AlignResult {
                names,
                rows: vec![r.a_aligned, r.b_aligned],
                consensus,
                match_line: Some(match_line),
                summary,
                stats,
                pairwise: true,
                local: self.mode == AlignMode::Local,
                molecule: self.molecule,
            });
        } else {
            // Multiple alignment: centre-star, always global.
            let mparams = AlignParams { mode: AlignMode::Global, gap_open: go, gap_extend: ge };
            let ma = align::align_multiple(&seqs, &matrix, &mparams);
            let cols = ma.cols();
            let conserved = ma.conserved_columns();
            let summary = format!(
                "Multiple alignment (centre-star) · {} · gap open {}, extend {} · {} sequences · {} columns · {} conserved column(s) ({:.0}%)",
                matrix.name,
                go,
                ge,
                names.len(),
                cols,
                conserved,
                100.0 * conserved as f32 / cols.max(1) as f32
            );
            let stats = (0..names.len())
                .map(|i| {
                    let (same, tot) = ma.row_identity(i);
                    let gaps = ma.rows.get(i).map(|r| r.iter().filter(|&&c| c == b'-').count()).unwrap_or(0);
                    let pct = if tot > 0 { same as f32 / tot as f32 * 100.0 } else { 0.0 };
                    RowStat {
                        name: names[i].clone(),
                        detail: format!(
                            "{} {} · {} gap(s) · {:.0}% identity to consensus",
                            align::clean_seq(&seqs[i]).len(),
                            if protein { "aa (translated)" } else { "residues" },
                            gaps,
                            pct
                        ),
                    }
                })
                .collect();
            self.result = Some(AlignResult {
                names,
                rows: ma.rows,
                consensus: ma.consensus,
                match_line: None,
                summary,
                stats,
                pairwise: false,
                local: false,
                molecule: self.molecule,
            });
        }
    }
}

// ---------------------------------------------------------------------
// Colours
// ---------------------------------------------------------------------

fn residue_color(b: u8, molecule: Molecule) -> Color32 {
    match molecule {
        Molecule::Dna => match b.to_ascii_uppercase() {
            b'A' => theme::lit(0x12, 0x86, 0x42),
            b'C' => theme::lit(0x1d, 0x60, 0xd4),
            b'G' => theme::lit(0xa8, 0x63, 0x00),
            b'T' | b'U' => theme::lit(0xcf, 0x2c, 0x27),
            b'-' => theme::TEXT_FAINT(),
            _ => theme::lit(0x7a, 0x4a, 0xb8),
        },
        Molecule::Protein => match b.to_ascii_uppercase() {
            b'A' | b'V' | b'I' | b'L' | b'M' | b'F' | b'W' | b'Y' => theme::lit(0xa8, 0x63, 0x00),
            b'K' | b'R' | b'H' => theme::lit(0x1d, 0x60, 0xd4),
            b'D' | b'E' => theme::lit(0xcf, 0x2c, 0x27),
            b'S' | b'T' | b'N' | b'Q' | b'C' | b'G' | b'P' => theme::lit(0x12, 0x86, 0x42),
            _ => theme::TEXT_FAINT(),
        },
    }
}

fn primary(ui: &mut Ui, label: &str, enabled: bool) -> egui::Response {
    let btn = egui::Button::new(RichText::new(label).color(Color32::WHITE).font(theme::bold(12.5)))
        .fill(if enabled { theme::ACCENT() } else { theme::lit(0xb9, 0xc6, 0xd6) })
        .stroke(Stroke::new(1.0, if enabled { theme::ACCENT_DARK() } else { theme::lit(0xb9, 0xc6, 0xd6) }))
        .corner_radius(6)
        .min_size(Vec2::new(96.0, 28.0));
    ui.add_enabled(enabled, btn)
}

// ---------------------------------------------------------------------
// Result rendering
// ---------------------------------------------------------------------

/// Is column `c` variable (a mismatch in a pair, or not conserved across rows)?
fn column_variable(res: &AlignResult, c: usize) -> bool {
    if res.pairwise {
        let x = res.rows[0].get(c).copied().unwrap_or(b'-');
        let y = res.rows[1].get(c).copied().unwrap_or(b'-');
        x != b'-' && y != b'-' && x != y
    } else {
        let mut first: Option<u8> = None;
        for row in &res.rows {
            let ch = row.get(c).copied().unwrap_or(b'-');
            if ch == b'-' {
                continue;
            }
            match first {
                None => first = Some(ch),
                Some(f) if f != ch => return true,
                _ => {}
            }
        }
        false
    }
}

/// Layout job for a slice `b0..b1` of row `row_idx`, coloured per residue with variable
/// columns highlighted.
fn seq_job(res: &AlignResult, row_idx: usize, b0: usize, b1: usize, font: &FontId, highlight: Color32) -> LayoutJob {
    let mut job = LayoutJob::default();
    let row = &res.rows[row_idx];
    for c in b0..b1 {
        let ch = row.get(c).copied().unwrap_or(b'-');
        let mut text = [0u8; 1];
        text[0] = if ch == b' ' { b' ' } else { ch };
        let s = std::str::from_utf8(&text).unwrap_or(" ");
        let bg = if column_variable(res, c) { highlight } else { Color32::TRANSPARENT };
        job.append(
            s,
            0.0,
            TextFormat { font_id: font.clone(), color: residue_color(ch, res.molecule), background: bg, ..Default::default() },
        );
    }
    job
}

/// Layout job for the consensus row slice.
fn consensus_job(res: &AlignResult, b0: usize, b1: usize, font: &FontId) -> LayoutJob {
    let mut job = LayoutJob::default();
    for c in b0..b1 {
        let ch = res.consensus.get(c).copied().unwrap_or(b' ');
        let color = if ch.is_ascii_uppercase() {
            theme::TEXT()
        } else if ch.is_ascii_lowercase() {
            theme::TEXT_MUTED()
        } else {
            theme::TEXT_FAINT()
        };
        let ch = if ch == b' ' { b'-' } else { ch };
        let text = [ch];
        let s = std::str::from_utf8(&text).unwrap_or("-");
        job.append(s, 0.0, TextFormat { font_id: font.clone(), color, ..Default::default() });
    }
    job
}

/// Layout job for the pairwise match line slice.
fn match_job(res: &AlignResult, b0: usize, b1: usize, font: &FontId) -> LayoutJob {
    let mut job = LayoutJob::default();
    if let Some(ml) = &res.match_line {
        for c in b0..b1 {
            let ch = ml.get(c).copied().unwrap_or(b' ');
            let color = match ch {
                b'|' => theme::ACCENT_DARK(),
                b':' | b'.' => theme::TEXT_MUTED(),
                _ => Color32::TRANSPARENT,
            };
            let text = [ch];
            let s = std::str::from_utf8(&text).unwrap_or(" ");
            job.append(s, 0.0, TextFormat { font_id: font.clone(), color, ..Default::default() });
        }
    }
    job
}

/// Draw the wrapped, coloured alignment blocks.
fn draw_result(ui: &mut Ui, res: &AlignResult) {
    let cols = res.columns();
    if cols == 0 {
        return;
    }
    let block: usize = if res.pairwise { 80 } else { 72 };
    let name_w = 128.0f32;
    let num_w = 40.0f32;
    let row_h = 17.0f32;
    let mono = theme::mono(12.5);
    let mono_bold = theme::mono_bold(12.5);
    let small = FontId::monospace(9.5);
    let mismatch_bg = if res.pairwise { theme::lit_a(0xcf, 0x2c, 0x27, 34) } else { theme::lit_a(0xa8, 0x63, 0x00, 26) };

    ScrollArea::vertical().id_salt("align_result_scroll").max_height(296.0).auto_shrink([false, false]).show(ui, |ui| {
        ui.set_width(ui.available_width());
        let mut b0 = 0usize;
        while b0 < cols {
            let b1 = (b0 + block).min(cols);
            // ruler line: start position of every 10-residue group
            let mut ruler = String::new();
            let mut c = b0;
            while c < b1 {
                let lab = format!("{}", c + 1);
                ruler.push_str(&lab);
                if c + 10 <= b1 {
                    ruler.push_str(&" ".repeat(10usize.saturating_sub(lab.len())));
                    c += 10;
                } else {
                    c = b1;
                }
            }
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                ui.add_space(name_w + num_w);
                ui.label(RichText::new(ruler).font(small.clone()).color(theme::TEXT_FAINT()));
            });
            for r in 0..res.rows.len() {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    ui.allocate_ui_with_layout(Vec2::new(name_w, row_h), Layout::right_to_left(Align::Center), |ui| {
                        ui.add(egui::Label::new(RichText::new(&res.names[r]).font(theme::bold(11.5)).color(theme::TEXT())).truncate());
                    });
                    ui.allocate_ui_with_layout(Vec2::new(num_w, row_h), Layout::right_to_left(Align::Center), |ui| {
                        ui.label(RichText::new(format!("{}", b0 + 1)).font(small.clone()).color(theme::TEXT_FAINT()));
                    });
                    ui.add(egui::Label::new(seq_job(res, r, b0, b1, &mono, mismatch_bg)).extend());
                });
            }
            if res.pairwise {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    ui.add_space(name_w + num_w);
                    ui.add(egui::Label::new(match_job(res, b0, b1, &mono_bold)).extend());
                });
            } else {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    ui.allocate_ui_with_layout(Vec2::new(name_w, row_h), Layout::right_to_left(Align::Center), |ui| {
                        ui.label(RichText::new("Consensus").font(theme::bold(11.5)).color(theme::TEXT_MUTED()));
                    });
                    ui.add_space(num_w);
                    ui.add(egui::Label::new(consensus_job(res, b0, b1, &mono_bold)).extend());
                });
            }
            ui.add_space(9.0);
            b0 = b1;
        }
    });
}

// ---------------------------------------------------------------------
// Dialog
// ---------------------------------------------------------------------

pub fn align_dialog(ctx: &egui::Context, st: &mut AlignState, docs: &[DnaDoc], actions: &mut Vec<Action>) -> bool {
    let mut closed = false;
    let mut run_now = false;
    if st.selected.len() != docs.len() {
        st.selected.resize(docs.len(), false);
    }
    let n_selected = st.picked_count(docs.len());
    let (_, xclosed) = modal(ctx, "align_dialog", tr("Align Sequences"), 940.0, |ui| {
        // intro
        ui.horizontal(|ui| {
            icons::icon(ui, Icon::Align, 18.0, theme::ACCENT());
            ui.label(
                RichText::new("Pick two or more open sequences. Two sequences are aligned pairwise; three or more are aligned as a multiple alignment.")
                    .size(12.0)
                    .color(theme::TEXT_MUTED()),
            );
        });
        ui.add_space(8.0);

        // sequence picker
        egui::Frame::NONE
            .fill(theme::BG_SOFT())
            .stroke(Stroke::new(1.0, theme::BORDER_SOFT()))
            .corner_radius(7)
            .inner_margin(egui::Margin::symmetric(10, 8))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label(RichText::new("SEQUENCES TO ALIGN").font(theme::bold(10.5)).color(theme::TEXT_MUTED()));
                    theme::right_row(ui, |ui| {
                        ui.label(RichText::new(format!("{} selected", n_selected)).size(10.5).color(theme::TEXT_FAINT()));
                    });
                });
                ui.add_space(2.0);
                ScrollArea::vertical().id_salt("align_pick").max_height(108.0).auto_shrink([false, true]).show(ui, |ui| {
                    for (i, doc) in docs.iter().enumerate() {
                        ui.horizontal(|ui| {
                            ui.checkbox(&mut st.selected[i], RichText::new(doc.display_name()).size(12.5).color(theme::TEXT()));
                            ui.label(
                                RichText::new(format!("· {} {} · {} feature(s)", sequtil::fmt_int(doc.len()), if doc.is_ss() { "nt" } else { "bp" }, doc.features.len()))
                                    .size(11.0)
                                    .color(theme::TEXT_FAINT()),
                            );
                        });
                    }
                });
            });
        ui.add_space(8.0);

        // options
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.y = 6.0;
            field_label(ui, "Molecule");
            let mut new_mol = None;
            for m in [Molecule::Dna, Molecule::Protein] {
                let tip = match m {
                    Molecule::Dna => "Align the nucleotide sequences",
                    Molecule::Protein => "Align proteins: each sequence is translated (annotated CDS translation, or frame 1 up to the first stop)",
                };
                if ui
                    .add(egui::Button::new(RichText::new(m.label()).size(12.0)).selected(st.molecule == m))
                    .on_hover_text(tip)
                    .clicked()
                {
                    new_mol = Some(m);
                }
            }
            if let Some(m) = new_mol {
                st.set_molecule(m);
            }
            ui.add_space(10.0);
            field_label(ui, "Mode");
            for md in [AlignMode::Global, AlignMode::Local] {
                let tip = match md {
                    AlignMode::Global => "Needleman–Wunsch: align the complete sequences end to end",
                    AlignMode::Local => "Smith–Waterman: best-scoring local segment (pairwise); multiple alignments are always global",
                };
                if ui
                    .add(egui::Button::new(RichText::new(md.label()).size(12.0)).selected(st.mode == md))
                    .on_hover_text(tip)
                    .clicked()
                {
                    st.mode = md;
                }
            }
            ui.add_space(10.0);
            field_label(ui, "Matrix");
            let mats = st.molecule.matrices();
            let cur = st.matrix_idx.min(mats.len() - 1);
            egui::ComboBox::from_id_salt("align_matrix_combo")
                .width(104.0)
                .selected_text(RichText::new(mats[cur].0).size(12.0))
                .show_ui(ui, |ui| {
                    for (k, m) in mats.iter().enumerate() {
                        if ui.selectable_value(&mut st.matrix_idx, k, RichText::new(m.0).size(12.0)).changed() {
                            st.gap_open = m.3.to_string();
                            st.gap_extend = m.4.to_string();
                        }
                    }
                });
            ui.add_space(10.0);
            field_label(ui, "Gap open");
            theme::text_edit(ui, &mut st.gap_open, "10", 42.0);
            field_label(ui, "Extend");
            theme::text_edit(ui, &mut st.gap_extend, "1", 42.0);
        });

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

        // result
        if let Some(res) = &st.result {
            ui.add_space(10.0);
            egui::Frame::NONE
                .fill(theme::ACCENT_SOFT2())
                .stroke(Stroke::new(1.0, theme::lit(0xbf, 0xd6, 0xf5)))
                .corner_radius(7)
                .inner_margin(egui::Margin::symmetric(10, 7))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.add(egui::Label::new(RichText::new(&res.summary).font(theme::bold(11.5)).color(theme::TEXT())).wrap());
                    for s in &res.stats {
                        ui.add(
                            egui::Label::new(
                                RichText::new(format!("{} — {}", s.name, s.detail)).size(11.0).color(theme::TEXT_MUTED()),
                            )
                            .wrap(),
                        );
                    }
                });
            ui.add_space(6.0);
            egui::Frame::NONE
                .fill(theme::BG_PANEL())
                .stroke(Stroke::new(1.0, theme::BORDER_SOFT()))
                .corner_radius(7)
                .inner_margin(egui::Margin::symmetric(10, 8))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    draw_result(ui, res);
                });
        }

        // footer
        ui.add_space(10.0);
        theme::hline(ui, theme::BORDER_SOFT());
        ui.add_space(8.0);
        let has_result = st.result.is_some();
        theme::right_row(ui, |ui| {
            // "Align" stays available after a run so changed sequences or options can be re-aligned.
            if primary(ui, "Align", n_selected >= 2).clicked() && n_selected >= 2 {
                run_now = true;
            }
            ui.add_space(6.0);
            if theme::soft_button(ui, if has_result { "Close" } else { "Cancel" }).clicked() {
                closed = true;
            }
            if has_result {
                ui.add_space(6.0);
                if theme::soft_button(ui, "Copy Alignment").on_hover_text("Copy the aligned rows as FASTA to the clipboard").clicked() {
                    if let Some(r) = &st.result {
                        actions.push(Action::CopyText { text: r.copy_text(), label: "alignment".into() });
                    }
                }
                ui.add_space(6.0);
                if theme::soft_button(ui, tr("Tree & PSSM…")).on_hover_text("Build a Neighbor-Joining tree and a PSSM from this alignment").clicked() {
                    if let Some(r) = &st.result {
                        if r.rows.len() >= 2 {
                            actions.push(Action::OpenPhylo { names: r.names.clone(), rows: r.rows.clone(), protein: r.molecule == Molecule::Protein });
                        }
                    }
                }
            }
        });
    });
    if run_now {
        st.run(docs);
    }
    let _ = dialogs::field_label;
    !(closed || xclosed)
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn memory_preflight_refuses_alignments_that_cannot_fit() {
        // the traceback table alone: 50 000 x 50 000 is about 2.33 GiB
        assert_eq!(align_memory_need(&[50_000, 50_000]), Some((50_000, 50_000, 50_001u64 * 50_001)));
        assert!(align_memory_need(&[10]).is_none());
        // the largest pair is reported for several sequences
        let (a, b, cells) = align_memory_need(&[100, 4000, 2000]).unwrap();
        assert_eq!((a, b), (4000, 2000));
        assert_eq!(cells, 4001u64 * 2001);

        let cx = egui::Context::default();
        let big = |id: u64, n: usize| {
            let mut d = DnaDoc::new(id, &format!("big{}.dna", id), vec![b'A'; n]);
            d.find_sig = 0;
            d
        };
        let docs = vec![big(1, 20_000), big(2, 20_000)];
        let mut st = AlignState::new(&docs, 0);
        st.run(&docs);
        assert!(st.result.is_none());
        assert!(st.error.contains("too long"), "error: {}", st.error);
        assert!(st.error.contains("256 MB"), "error: {}", st.error);

        // short sequences still align normally
        let mut a = DnaDoc::new(1, "a.dna", b"ATGGCTGCTGCTGCTGCT".to_vec());
        a.find_sig = 0;
        let mut b = DnaDoc::new(2, "b.dna", b"ATGGCTGCCGCTGCTGCT".to_vec());
        b.find_sig = 0;
        let small = vec![a, b];
        let mut st2 = AlignState::new(&small, 0);
        st2.run(&small);
        assert!(st2.error.is_empty(), "error: {}", st2.error);
        assert!(st2.result.is_some());
        drop(cx);
    }

    #[test]
    fn tree_and_pssm_button_hands_the_alignment_over() {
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
        let ctx = egui::Context::default();
        ctx.set_fonts(theme::fonts());
        theme::apply(&ctx, false);
        let mut a = DnaDoc::new(1, "a.fa", b"ATGGCTGCTGCTGCTGCT".to_vec());
        a.find_sig = 0;
        let mut b = DnaDoc::new(2, "b.fa", b"ATGGCCGCTGCTGCTGCT".to_vec());
        b.find_sig = 0;
        let docs = vec![a, b];
        let mut st = AlignState::new(&docs, 0);
        st.run(&docs);
        assert!(st.result.is_some(), "the sample aligns");
        let mut actions: Vec<Action> = Vec::new();
        let frame = |st: &mut AlignState, actions: &mut Vec<Action>, events: Vec<egui::Event>| {
            let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(1280.0, 1000.0))), events, ..Default::default() };
            ctx.run(input, |cx| {
                align_dialog(cx, st, &docs, actions);
            })
        };
        let _ = frame(&mut st, &mut actions, Vec::new());
        let out = frame(&mut st, &mut actions, Vec::new());
        let pos = text_rect(&out.shapes, tr("Tree & PSSM…")).expect("Tree & PSSM button in the footer").center();
        let pointer = |pos: egui::Pos2, pressed: bool| egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE };
        let _ = frame(&mut st, &mut actions, vec![egui::Event::PointerMoved(pos), pointer(pos, true)]);
        let _ = frame(&mut st, &mut actions, vec![pointer(pos, false)]);
        let found = actions.iter().find_map(|act| match act {
            Action::OpenPhylo { names, rows, protein } => Some((names.clone(), rows.clone(), *protein)),
            _ => None,
        });
        let (names, rows, protein) = found.expect("the button pushes Action::OpenPhylo");
        assert_eq!(names, st.result.as_ref().unwrap().names);
        assert_eq!(rows, st.result.as_ref().unwrap().rows);
        assert!(!protein, "DNA documents");
    }
}
