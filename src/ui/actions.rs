//! Action handling: every state change requested by the UI goes through `App::apply`.

use super::app::App;
use super::cloning_dialogs::{CloningState, GelDialogState, GgState, PcrState};
use super::dialogs::{
    self, BaseEditState, BaseMode, DetectState, Dialog, FeatureEditState, LinearizeState, NewDocState, PrimerEditState,
};
use super::files::{FileDialogState, FileMode};
use super::*;
use eframe::egui;
use genecraft::model::{self, DnaDoc, Feature, HistoryKind, Primer, Segment, Strandedness, Topology, ViewTab};
use genecraft::i18n::tf;
use genecraft::{cloning, enzymes, io_dna, io_seq, primer_db, samples, sequtil};
use std::path::PathBuf;

fn sanitize_file_stem(name: &str) -> String {
    let mut s: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.' {
                c
            } else if c.is_alphanumeric() {
                c
            } else {
                '_'
            }
        })
        .collect();
    while s.contains("__") {
        s = s.replace("__", "_");
    }
    let s = s.trim_matches('_').trim_matches('.').to_string();
    if s.is_empty() {
        "product".to_string()
    } else {
        s
    }
}

fn range_label(start: usize, end: usize, len: usize) -> String {
    if end > len {
        format!("{}–{} (wraps origin)", start + 1, end - len)
    } else {
        format!("{}–{}", start + 1, end)
    }
}

fn refresh_cds_translation(doc: &mut DnaDoc, id: u32, translate: bool, seq: &[u8]) {
    let len = seq.len();
    if let Some(f) = doc.feature_mut(id) {
        f.remove_qualifier("translation");
        if translate && f.ftype == "CDS" {
            let tr = f.compute_translation(seq, len);
            if !tr.is_empty() {
                f.set_qualifier("translation", &tr);
            }
        }
    }
}

fn apply_feature_draft(doc: &mut DnaDoc, d: FeatureDraft) {
    doc.push_undo();
    let len = doc.len();
    let seq = doc.seq.clone();
    let label = range_label(d.start, d.end, len);
    if let Some(id) = d.id {
        let old = doc.feature(id).cloned();
        let old_segs = old.as_ref().map(|f| f.segments.clone()).unwrap_or_default();
        let old_span = old.as_ref().map(|f| f.span()).unwrap_or((0, 0));
        let old_dir = old.as_ref().map(|f| f.directionality).unwrap_or(0);
        let old_ftype = old.as_ref().map(|f| f.ftype.clone()).unwrap_or_default();
        // An origin-wrapping feature is edited as "start..end" with the 1-based end past the origin;
        // turn that back into the virtual end coordinate.
        let new_end = if d.end <= d.start && d.end > 0 && doc.is_circular() { d.end + len } else { d.end };
        // Biological geometry: the annotated stretch, the strand and the type. Display fields
        // (name, colour, translated flag) do not change what the feature annotates.
        let same_span = old_span == (d.start, new_end) && old_dir == d.dir && old_ftype == d.ftype;
        let geom_changed = !same_span;
        let joined_or_wrapped = old_segs.len() != 1 || old_segs.iter().any(|s| s.end > len);
        if let Some(f) = doc.feature_mut(id) {
            f.name = d.name.clone();
            f.ftype = d.ftype.clone();
            f.directionality = d.dir;
            if same_span && joined_or_wrapped {
                // Keep the joined / origin-wrapping segment list: a metadata edit (rename,
                // recolour, note, ...) must not flatten it. Only the colour follows the form.
                for seg in f.segments.iter_mut() {
                    seg.color = d.color.clone();
                }
            } else {
                f.segments = vec![Segment {
                    name: String::new(),
                    start: d.start,
                    end: new_end,
                    color: d.color.clone(),
                    seg_type: "standard".to_string(),
                    translated: d.translate && d.ftype == "CDS",
                }];
            }
            // gene, product, note and translation are edited through the form; every other
            // qualifier is kept, unless the feature was moved to a different stretch of sequence
            // (then codon_start no longer describes a reading frame and is dropped).
            f.qualifiers.retain(|(k, _)| {
                !["gene", "product", "note", "translation"].contains(&k.as_str())
                    && !(geom_changed && k.eq_ignore_ascii_case("codon_start"))
            });
            if !d.gene.is_empty() {
                f.set_qualifier("gene", &d.gene);
            }
            if !d.product.is_empty() {
                f.set_qualifier("product", &d.product);
            }
            if !d.note.is_empty() {
                f.set_qualifier("note", &d.note);
            }
            f.visible = true;
            if geom_changed {
                // the feature is re-annotated on the current sequence: its new baseline is now
                f.ref_seq = Some(genecraft::mutations::feature_dna(f, &seq, len));
            }
        }
        refresh_cds_translation(doc, id, d.translate, &seq);
        doc.push_history(None, "Edit Feature", &format!("{} — {} at {}", d.name, d.ftype, label), HistoryKind::Feature);
        doc.selected_feature = Some(id);
    } else {
        let mut f = Feature::new(0, &d.name, &d.ftype, d.start, d.end, d.dir, &d.color);
        f.segments[0].translated = d.translate && d.ftype == "CDS";
        if !d.gene.is_empty() {
            f.set_qualifier("gene", &d.gene);
        }
        if !d.product.is_empty() {
            f.set_qualifier("product", &d.product);
        }
        if !d.note.is_empty() {
            f.set_qualifier("note", &d.note);
        }
        let id = doc.add_feature(f);
        refresh_cds_translation(doc, id, d.translate, &seq);
        doc.push_history(None, "Add Feature", &format!("{} — {} at {}", d.name, d.ftype, label), HistoryKind::Feature);
        doc.selected_feature = Some(id);
    }
}

fn apply_primer_draft(doc: &mut DnaDoc, d: PrimerDraft) {
    doc.push_undo();
    let seq = doc.seq.clone();
    let circ = doc.is_circular();
    if let Some(id) = d.id {
        let sq = d.sequence.clone();
        let bindings = model::compute_primer_bindings_ex(&sq, &seq, circ, d.mutagenesis);
        if let Some(p) = doc.primer_mut(id) {
            p.name = d.name.clone();
            p.sequence = d.sequence.to_ascii_uppercase();
            p.description = d.description.clone();
            p.bindings = bindings;
            p.visible = true;
            p.mutagenesis = d.mutagenesis;
        }
        doc.push_history(None, "Edit Primer", &format!("{} ({} nt)", d.name, d.sequence.len()), HistoryKind::Primer);
        doc.selected_primer = Some(id);
    } else {
        let mut p = Primer::new(0, &d.name, &d.sequence);
        p.description = d.description.clone();
        p.mutagenesis = d.mutagenesis;
        p.bindings = model::compute_primer_bindings_ex(&d.sequence, &seq, circ, d.mutagenesis);
        let id = doc.add_primer(p);
        doc.push_history(None, "Add Primer", &format!("{} ({} nt)", d.name, d.sequence.len()), HistoryKind::Primer);
        doc.selected_primer = Some(id);
    }
}

impl App {
    fn normalize_active(&mut self) {
        if self.docs.is_empty() {
            self.active = 0;
        } else if self.active >= self.docs.len() {
            self.active = self.docs.len() - 1;
        }
    }

    pub(crate) fn open_path(&mut self, path: PathBuf) {
        self.remember_dir(&path);
        // an already open file (saved in place or imported earlier) is activated, not opened twice
        if let Some(i) = self.docs.iter().position(|d| d.path.as_deref() == Some(path.as_path()) || d.imported_from.as_deref() == Some(path.as_path())) {
            self.active = i;
            if self.docs[i].trace.is_some() {
                self.docs[i].view_tab = ViewTab::Trace;
            }
            self.set_status(format!("Activated {}", path.display()), 0);
            return;
        }
        let id = self.alloc_doc_id();
        match samples::load_file(&path, id) {
            Ok(mut d) => {
                let name = d.display_name();
                let len = d.len();
                if d.trace.is_some() {
                    d.view_tab = ViewTab::Trace;
                }
                d.sync_feature_references();
                self.docs.push(d);
                self.active = self.docs.len() - 1;
                self.enzyme_cache = None;
                self.find_buf.clear();
                self.set_status(format!("Opened {} ({} bp)", name, sequtil::fmt_int(len)), 1);
            }
            Err(e) => self.set_status(e, 2),
        }
    }

    fn create_product(&mut self, data: ProductData) {
        let id = self.alloc_doc_id();
        let stem = sanitize_file_stem(&data.name);
        let filename = format!("{}.dna", stem);
        let len = data.seq.len();
        let mut doc = DnaDoc::new(id, &filename, data.seq.clone());
        doc.topology = if data.circular { Topology::Circular } else { Topology::Linear };
        doc.strandedness = Strandedness::Double;
        for mut f in data.features {
            f.id = 0;
            doc.add_feature(f);
        }
        for mut p in data.primers {
            p.id = 0;
            p.bindings.clear();
            doc.add_primer(p);
        }
        doc.recompute_all_bindings();
        doc.notes.custom_label = data.name.clone();
        doc.notes.use_custom_label = true;
        doc.notes.description = data.description.clone();
        doc.notes.created = sequtil::now_timestamp();
        doc.notes.modified = doc.notes.created.clone();
        let hid = doc.push_history(None, &data.history_title, &data.history_details, data.history_kind);
        if let Some(node) = doc.history.iter_mut().find(|h| h.id == hid) {
            node.extra_parents = data.extra_parents.clone();
        }
        doc.view_tab = data.view_tab.unwrap_or(ViewTab::Map);
        doc.modified = true;
        doc.sync_feature_references();
        self.docs.push(doc);
        self.active = self.docs.len() - 1;
        self.enzyme_cache = None;
        self.find_buf.clear();
        self.set_status(format!("Created {} ({} bp)", data.name, sequtil::fmt_int(len)), 1);
    }

    /// Carry on with what the user asked for once the unsaved-changes question was answered.
    fn resume_after_unsaved(&mut self, after: dialogs::UnsavedAfter, ctx: &egui::Context) {
        let next = match after {
            dialogs::UnsavedAfter::CloseDoc(id) => Action::CloseDoc(id),
            dialogs::UnsavedAfter::CloseOtherDocs(id) => Action::CloseOtherDocs(id),
            dialogs::UnsavedAfter::CloseAll => Action::CloseAllDocs,
            dialogs::UnsavedAfter::Exit => Action::Exit,
        };
        self.apply(next, ctx);
    }

    fn save_doc_to(&mut self, path: PathBuf) {
        self.remember_dir(&path);
        let Some(doc) = self.active_mut() else {
            return;
        };
        // The destination must be a .dna document. The original file of an imported document
        // and any existing file in another format are never overwritten; the check lives here
        // (not only in the file picker) so every route to Save goes through it.
        let is_native_dest = path.extension().map(|e| e.eq_ignore_ascii_case("dna")).unwrap_or(false);
        if !is_native_dest {
            self.set_status(format!("Save destination must be a .dna file: {}", path.display()), 2);
            return;
        }
        if doc.imported_from.as_deref() == Some(path.as_path()) {
            self.set_status(
                format!("{} is the original import and is never overwritten; save to a new .dna file instead", path.display()),
                2,
            );
            return;
        }
        let own_path = doc.path.as_deref() == Some(path.as_path());
        if !own_path {
            if let Ok(meta) = std::fs::metadata(&path) {
                let existing_native = meta.is_file() && std::fs::read(&path).map(|b| io_dna::is_dna_file(&b)).unwrap_or(false);
                if !existing_native {
                    self.set_status(format!("Refusing to overwrite {}: it is not a .dna document. Choose a new file name", path.display()), 2);
                    return;
                }
            }
        }
        let bytes = io_dna::write_dna(doc);
        match sequtil::atomic_write(&path, &bytes) {
            Ok(_) => {
                let fname = path
                    .file_name()
                    .map(|s| s.to_string_lossy().to_string())
                    .unwrap_or_else(|| doc.filename.clone());
                doc.path = Some(path.clone());
                doc.filename = fname;
                doc.modified = false;
                let details = format!("Saved {}", path.display());
                doc.push_history(None, "Saved", &details, HistoryKind::File);
                self.set_status(format!("Saved {}", path.display()), 1);
            }
            Err(e) => self.set_status(format!("Could not save {}: {}", path.display(), e), 2),
        }
    }

    fn export_content(&mut self, path: PathBuf, kind: &str, content: String) {
        self.remember_dir(&path);
        match std::fs::write(&path, content) {
            Ok(_) => self.set_status(format!("Exported {} file {}", kind, path.display()), 1),
            Err(e) => self.set_status(format!("Could not write {}: {}", path.display(), e), 2),
        }
    }

    fn delete_selection(&mut self) {
        let Some(doc) = self.active_mut() else { return };
        let Some((s, e)) = doc.selection else {
            self.set_status("Select bases in the Sequence view first", 0);
            return;
        };
        let len = doc.len();
        let (s, e) = (s.min(len), e.min(len));
        if e <= s {
            self.set_status("Select bases in the Sequence view first", 0);
            return;
        }
        doc.push_undo();
        doc.delete_range(s, e);
        doc.recompute_all_bindings();
        doc.selection = None;
        doc.push_history(None, "Delete Bases", &format!("Deleted {} bp ({}–{})", e - s, s + 1, e), HistoryKind::Edit);
        self.set_status(format!("Deleted {} bp ({}–{})", e - s, s + 1, e), 1);
    }

    fn copy_selection(&mut self, ctx: &egui::Context, cut: bool) {
        let sel: Option<(usize, usize, String)> = match self.active_ref() {
            Some(doc) => {
                let len = doc.len();
                doc.selection.and_then(|(s, e)| {
                    let (s, e) = (s.min(len), e.min(len));
                    if e > s {
                        // copy what is displayed: the bottom strand when the reverse complement is shown
                        let bases = if doc.seq_show_rc { sequtil::revcomp(&doc.seq[s..e]) } else { doc.seq[s..e].to_vec() };
                        Some((s, e, String::from_utf8_lossy(&bases).to_string()))
                    } else {
                        None
                    }
                })
            }
            None => None,
        };
        let Some((s, e, text)) = sel else {
            self.set_status("Select bases first (drag in the Sequence view or press Ctrl+A)", 0);
            return;
        };
        ctx.copy_text(text.clone());
        self.clipboard_bases = text;
        if cut {
            let mut ended = false;
            if let Some(doc) = self.active_mut() {
                doc.push_undo();
                doc.delete_range(s, e);
                doc.recompute_all_bindings();
                doc.selection = None;
                doc.push_history(None, "Cut Bases", &format!("Cut {} bp ({}–{})", e - s, s + 1, e), HistoryKind::Edit);
                ended = true;
            }
            if ended {
                self.set_status(format!("Cut {} bp to clipboard", e - s), 1);
            }
        } else {
            self.set_status(format!("Copied {} bp to clipboard", e - s), 1);
        }
    }

    fn paste_clipboard(&mut self, ctx: &egui::Context) {
        let pasted: Option<String> = ctx.input(|i| {
            i.events.iter().find_map(|ev| match ev {
                egui::Event::Paste(s) => Some(s.clone()),
                _ => None,
            })
        });
        let raw = pasted.filter(|s| !sequtil::clean_seq_text(s).is_empty()).unwrap_or_else(|| self.clipboard_bases.clone());
        let bases = sequtil::clean_seq_text(&raw);
        if bases.is_empty() {
            self.set_status("Clipboard contains no DNA bases to paste", 2);
            return;
        }
        let Some(doc) = self.active_mut() else { return };
        let len = doc.len();
        let pos = doc.selection.map(|(_, e)| e.min(len)).unwrap_or(len);
        doc.push_undo();
        doc.insert_bases(pos, &bases);
        doc.recompute_all_bindings();
        doc.selection = Some((pos, pos + bases.len()));
        doc.push_history(
            None,
            "Paste Bases",
            &format!("Inserted {} bp at position {}", bases.len(), pos + 1),
            HistoryKind::Edit,
        );
        let n = bases.len();
        self.set_status(format!("Pasted {} bp at position {}", n, pos + 1), 1);
    }

    /// Search hits belong to the sequence revision they were found on: when an edit, undo, redo,
    /// rotation or any other change has altered a document's sequence since then, recompute the
    /// hits (or clear them when nothing matches any more) so Find Next never jumps to a stale site.
    pub fn refresh_find_hits(&mut self) {
        for doc in self.docs.iter_mut() {
            let sig = model::seq_signature(&doc.seq);
            if doc.find_sig == sig {
                continue;
            }
            doc.find_sig = sig;
            let clean = sequtil::clean_seq_text(&doc.find_text);
            if clean.is_empty() {
                doc.find_hits.clear();
                doc.find_index = 0;
            } else {
                doc.find_hits = sequtil::find_iupac(&doc.seq, &clean, doc.is_circular());
                if doc.find_index >= doc.find_hits.len() {
                    doc.find_index = 0;
                }
            }
        }
    }

    fn apply_find(&mut self, q: String) {
        let clean = sequtil::clean_seq_text(&q);
        let Some(doc) = self.active_mut() else { return };
        doc.find_text = q.clone();
        doc.find_hits = if clean.is_empty() {
            Vec::new()
        } else {
            sequtil::find_iupac(&doc.seq, &clean, doc.is_circular())
        };
        doc.find_index = 0;
        doc.find_sig = model::seq_signature(&doc.seq);
        if let Some(&h) = doc.find_hits.first() {
            doc.seq_scroll_to = Some(h);
        }
        let n = doc.find_hits.len();
        let qshow = q.trim().to_string();
        if clean.is_empty() {
            self.set_status("Find cleared", 0);
        } else if n == 0 {
            self.set_status(format!("No matches for \"{}\" on the top strand", qshow), 2);
        } else {
            if doc.view_tab != ViewTab::Sequence {
                doc.view_tab = ViewTab::Sequence;
            }
            self.set_status(format!("{} match{} for \"{}\"", n, if n == 1 { "" } else { "es" }, qshow), 1);
        }
    }

    fn find_next(&mut self, dir: i32) {
        let Some(doc) = self.active_mut() else { return };
        let n = doc.find_hits.len();
        if n == 0 {
            let missing = doc.find_text.trim().to_string();
            if !missing.is_empty() {
                self.set_status(format!("No matches for \"{}\"", missing), 2);
            }
            return;
        }
        let cur = doc.find_index.min(n - 1) as i32;
        let next = (cur + dir).rem_euclid(n as i32) as usize;
        doc.find_index = next;
        let pos = doc.find_hits[next];
        doc.seq_scroll_to = Some(pos);
        doc.view_tab = ViewTab::Sequence;
        let total = doc.find_hits.len();
        self.set_status(format!("Match {} of {}", next + 1, total), 1);
    }

    pub(crate) fn suggested_dna_name(&self, ext: &str) -> String {
        match self.active_ref() {
            Some(d) => format!("{}.{}", d.stem(), ext),
            None => format!("Untitled.{}", ext),
        }
    }

    /// Folder the next file dialog starts in: the folder of the last opened, saved or exported
    /// file, or the working directory when nothing has been remembered yet.
    pub fn current_dir(&self) -> PathBuf {
        if let Some(d) = &self.last_dir {
            if d.is_absolute() && d.is_dir() {
                return d.clone();
            }
        }
        std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
    }

    /// Remember the folder of a file the user opened, saved or exported (always stored as an
    /// absolute path, so it still works on the next launch from a different working directory).
    pub(crate) fn remember_dir(&mut self, path: &std::path::Path) {
        let mut dir = if path.is_dir() {
            Some(path.to_path_buf())
        } else {
            path.parent().filter(|p| !p.as_os_str().is_empty()).map(|p| p.to_path_buf())
        };
        if let Some(d) = dir.as_mut() {
            if d.is_relative() {
                if let Ok(cwd) = std::env::current_dir() {
                    *d = cwd.join(&*d);
                }
            }
        }
        if let Some(d) = dir {
            if d.is_dir() && self.last_dir.as_deref() != Some(d.as_path()) {
                self.last_dir = Some(d);
            }
        }
    }

    /// Open the file chooser for `mode`: the operating system's own dialog when one is available,
    /// otherwise the built-in file browser. `suggested` is the pre-filled name for save/export.
    pub fn begin_file_dialog(&mut self, mode: FileMode, suggested: String) {
        self.file_dialog = None;
        let dir = self.current_dir();
        if self.use_native_dialogs {
            if let Some(nd) = super::os_dialog::open(mode, &dir, &suggested) {
                self.native_dialog = Some(nd);
                return;
            }
        }
        self.file_dialog = Some(FileDialogState::new(mode, dir, suggested));
    }

    /// Save the primer database to its file (when it has one; tests keep it in memory only).
    fn save_primer_db(&mut self) -> Result<(), String> {
        if let Some(path) = &self.primer_db_path {
            primer_db::save_to(path, &self.primer_db)
                .map_err(|e| format!("Could not save the Primer Database to {}: {}", path.display(), e))?;
        }
        Ok(())
    }

    /// Point the primer database at `path` and load it from there. A missing file is an empty
    /// database; an unreadable one is reported and detaches the database from storage so it can
    /// never be silently overwritten later.
    pub fn set_primer_db_path(&mut self, path: PathBuf) {
        match primer_db::try_load_from(&path) {
            Ok(db) => {
                self.primer_db = db;
                self.primer_db_path = Some(path);
            }
            Err(e) => {
                self.primer_db = Vec::new();
                self.primer_db_path = None;
                self.set_status(format!("Could not read the Primer Database at {}: {}", path.display(), e), 2);
            }
        }
    }

    /// Collect the answer of a running system file dialog and turn it into an action.
    pub(crate) fn native_dialog_ui(&mut self, ctx: &egui::Context, actions: &mut Vec<Action>) {
        let Some(nd) = &self.native_dialog else { return };
        match nd.poll() {
            None => {
                ctx.request_repaint_after(std::time::Duration::from_millis(120));
            }
            Some(chosen) => {
                let mode = nd.mode;
                self.native_dialog = None;
                match chosen {
                    Some(path) => {
                        self.remember_dir(&path);
                        actions.push(super::files::action_for(mode, path));
                    }
                    None => {
                        // the dialog was cancelled: forget what was waiting for a successful save
                        if self.pending_after_save.is_some() {
                            self.pending_after_save = None;
                            self.unsaved_discarded.clear();
                        }
                    }
                }
            }
        }
    }

    /// Write the primer design results shown in the Auto Primer Design dialog to a PDF or Word
    /// protocol file.
    fn export_protocol_to(&mut self, p: PathBuf, is_pdf: bool) {
        let results = match &self.dialog {
            Dialog::PrimerDesign(st) => st.current_results(),
            _ => Vec::new(),
        };
        if results.is_empty() {
            self.set_status("Design primers first — there is no result to export", 0);
            return;
        }
        self.remember_dir(&p);
        let bytes = if is_pdf { genecraft::report::protocol_pdf(&results) } else { genecraft::report::protocol_docx(&results) };
        if let Some(parent) = p.parent() {
            if !parent.as_os_str().is_empty() {
                let _ = std::fs::create_dir_all(parent);
            }
        }
        match std::fs::write(&p, &bytes) {
            Ok(()) => self.set_status(tf("Exported {} protocol to {}", &[if is_pdf { "PDF" } else { "Word" }, &p.display().to_string()]), 1),
            Err(e) => self.set_status(format!("Could not write {}: {}", p.display(), e), 2),
        }
    }

    /// Write the cloning-process diagram of the primer designs shown in the Auto Primer Design
    /// dialog to a standalone SVG file.
    fn export_protocol_svg_to(&mut self, p: PathBuf) {
        let results = match &self.dialog {
            Dialog::PrimerDesign(st) => st.current_results(),
            _ => Vec::new(),
        };
        let Some(proc) = results.first().and_then(|r| r.process.as_ref()) else {
            self.set_status("Design primers first — there is no result to export", 0);
            return;
        };
        self.remember_dir(&p);
        if let Some(parent) = p.parent() {
            if !parent.as_os_str().is_empty() {
                let _ = std::fs::create_dir_all(parent);
            }
        }
        let svg = genecraft::cloning_svg::process_svg(proc);
        match std::fs::write(&p, svg) {
            Ok(()) => self.set_status(tf("Exported cloning process diagram to {}", &[&p.display().to_string()]), 1),
            Err(e) => self.set_status(format!("Could not write {}: {}", p.display(), e), 2),
        }
    }

    /// Apply one UI action. Called after all panels have been drawn for the frame.
    pub fn apply(&mut self, action: Action, ctx: &egui::Context) {
        match action {
            Action::OpenPath(p) => self.open_path(p),
            Action::OpenFileDialog => {
                self.begin_file_dialog(FileMode::Open, String::new());
            }
            Action::CloseDoc(id) => {
                if let Some(i) = self.docs.iter().position(|d| d.doc_id == id) {
                    if self.docs[i].modified {
                        // ask before throwing changes away
                        self.dialog = Dialog::Unsaved(dialogs::UnsavedState {
                            doc_id: id,
                            name: self.docs[i].display_name(),
                            after: dialogs::UnsavedAfter::CloseDoc(id),
                        });
                        return;
                    }
                    let name = self.docs[i].display_name();
                    self.docs.remove(i);
                    if i < self.active {
                        self.active = self.active.saturating_sub(1);
                    }
                    self.normalize_active();
                    self.enzyme_cache = None;
                    self.set_status(format!("Closed {}", name), 0);
                }
            }
            Action::UnsavedSave => {
                let Dialog::Unsaved(st) = &self.dialog else { return };
                let st = st.clone();
                self.dialog = Dialog::None;
                if let Some(i) = self.docs.iter().position(|d| d.doc_id == st.doc_id) {
                    self.active = i;
                }
                if let Some(path) = self.active_ref().and_then(|d| d.path.clone()) {
                    self.save_doc_to(path);
                    if self.active_ref().map(|d| !d.modified).unwrap_or(false) {
                        self.resume_after_unsaved(st.after, ctx);
                    }
                } else {
                    // no file name yet: ask for one, then continue after a successful save
                    let sug = self.suggested_dna_name("dna");
                    self.begin_file_dialog(FileMode::SaveDna, sug);
                    self.pending_after_save = Some(st.after);
                }
            }
            Action::UnsavedDiscard => {
                let Dialog::Unsaved(st) = &self.dialog else { return };
                let st = st.clone();
                self.dialog = Dialog::None;
                match st.after {
                    dialogs::UnsavedAfter::CloseDoc(_) => {
                        if let Some(d) = self.docs.iter_mut().find(|d| d.doc_id == st.doc_id) {
                            d.modified = false;
                        }
                        self.resume_after_unsaved(st.after, ctx);
                    }
                    _ => {
                        // Closing several documents at once: remember the decision and let the
                        // close operation ask about the next unsaved tab. The document stays
                        // marked as modified until the whole operation completes, so cancelling
                        // the question afterwards leaves every unsaved tab dirty.
                        if !self.unsaved_discarded.contains(&st.doc_id) {
                            self.unsaved_discarded.push(st.doc_id);
                        }
                        self.resume_after_unsaved(st.after, ctx);
                    }
                }
            }
            Action::SetActive(id) => {
                if let Some(i) = self.docs.iter().position(|d| d.doc_id == id) {
                    self.active = i;
                    self.find_buf = self.docs[i].find_text.clone();
                }
            }
            Action::NewDocDialog => {
                self.dialog = Dialog::NewDoc(NewDocState {
                    name: "Untitled.dna".to_string(),
                    rna: false,
                    circular: true,
                    single: false,
                    sequence: String::new(),
                    error: String::new(),
                });
            }
            Action::NewDoc(data) => {
                let id = self.alloc_doc_id();
                let seqb: Vec<u8> = data.seq.bytes().map(|b| b.to_ascii_uppercase()).collect();
                let mut doc = DnaDoc::new(id, &data.name, seqb);
                doc.topology = if data.circular { Topology::Circular } else { Topology::Linear };
                doc.strandedness = if data.single { Strandedness::Single } else { Strandedness::Double };
                doc.notes.dna_type = if data.rna { "RNA".to_string() } else { "Synthetic".to_string() };
                let len = doc.len();
                doc.view_tab = if len > 0 { ViewTab::Sequence } else { ViewTab::Map };
                doc.push_history(None, "New File", &format!("Created {} ({} bp)", data.name, len), HistoryKind::File);
                doc.sync_feature_references();
                self.docs.push(doc);
                self.active = self.docs.len() - 1;
                self.enzyme_cache = None;
                self.find_buf.clear();
                self.set_status(format!("Created {} ({} bp)", data.name, sequtil::fmt_int(len)), 1);
            }
            Action::SaveDoc => {
                if let Some(doc) = self.active_ref() {
                    if let Some(p) = doc.path.clone() {
                        self.save_doc_to(p);
                    } else {
                        // a save started from the menu is not the continuation of a close prompt
                        self.pending_after_save = None;
                        let sug = self.suggested_dna_name("dna");
                        self.begin_file_dialog(FileMode::SaveDna, sug);
                    }
                }
            }
            Action::SaveDocAs => {
                if !self.docs.is_empty() {
                    self.pending_after_save = None;
                    let sug = self.suggested_dna_name("dna");
                    self.begin_file_dialog(FileMode::SaveDna, sug);
                }
            }
            Action::SaveDocTo(p) => {
                self.save_doc_to(p);
                // Only a successful save answers the unsaved-changes question. A failed write
                // keeps the pending close so the user can pick another destination and retry.
                if self.active_ref().map(|d| !d.modified).unwrap_or(false) {
                    if let Some(after) = self.pending_after_save.take() {
                        self.resume_after_unsaved(after, ctx);
                    }
                }
            }
            Action::ExportGenBank => {
                if !self.docs.is_empty() {
                    let sug = self.suggested_dna_name("gb");
                    self.begin_file_dialog(FileMode::ExportGenBank, sug);
                }
            }
            Action::OpenWorkspace => {
                self.workspace.open_workspace();
            }
            Action::OpenMapExportDialog => {
                if !self.docs.is_empty() {
                    self.dialog = Dialog::MapExport(Box::new(super::map_export_dialog::MapExportState::from_settings(&self.current_settings())));
                }
            }
            Action::ExportMapImage => {
                // the options dialog asked for a destination: show the file dialog for the chosen format
                if let Some(doc) = self.active_ref() {
                    let opts = match &self.dialog {
                        Dialog::MapExport(st) => st.options.clone(),
                        _ => super::map_export::MapExportOptions::default(),
                    };
                    let mode = FileMode::for_map_format(opts.format);
                    let ext = mode.map_ext().unwrap_or("png");
                    let sug = format!("{}_map.{}", doc.stem(), ext);
                    self.begin_file_dialog(mode, sug);
                }
            }
            Action::ExportMapImageTo(p) => {
                self.remember_dir(&p);
                let Some(doc) = self.active_ref().cloned() else { return };
                let mut opts = match &self.dialog {
                    Dialog::MapExport(st) => st.options.clone(),
                    _ => super::map_export::MapExportOptions::default(),
                };
                // the file extension decides the format, so typing another extension switches it
                if let Some(f) = super::map_export::MapExportFormat::from_extension(&p) {
                    opts.format = f;
                }
                match super::map_export::export_to_file(&doc, &opts, &p) {
                    Ok((w, h)) => {
                        if matches!(self.dialog, Dialog::MapExport(_)) {
                            self.dialog = Dialog::None;
                        }
                        // remember the watermark preference (on/off and text) for next time
                        self.map_watermark = opts.watermark;
                        self.map_watermark_text = opts.watermark_text.clone();
                        let unit = if opts.format.is_vector() { "pt" } else { "px" };
                        let detail = format!("{} ({} × {} {})", p.display(), w, h, unit);
                        self.set_status(tf("Saved map image to {}", &[&detail]), 1);
                    }
                    Err(e) => {
                        if let Dialog::MapExport(st) = &mut self.dialog {
                            st.error = Some(e.clone());
                        }
                        self.set_status(e, 2);
                    }
                }
            }
            Action::ExportFasta => {
                if !self.docs.is_empty() {
                    let sug = self.suggested_dna_name("fasta");
                    self.begin_file_dialog(FileMode::ExportFasta, sug);
                }
            }
            Action::ExportFeaturesCsv => {
                if !self.docs.is_empty() {
                    let sug = self.suggested_dna_name("features.csv");
                    self.begin_file_dialog(FileMode::ExportFeaturesCsv, sug);
                }
            }
            Action::ExportPrimersCsv => {
                if !self.docs.is_empty() {
                    let sug = self.suggested_dna_name("primers.csv");
                    self.begin_file_dialog(FileMode::ExportPrimersCsv, sug);
                }
            }
            Action::ExportFeaturesCsvTo(p) => {
                if let Some(doc) = self.active_ref() {
                    let text = io_seq::features_csv(doc);
                    self.export_content(p, "features CSV", text);
                }
            }
            Action::ExportPrimersCsvTo(p) => {
                if let Some(doc) = self.active_ref() {
                    let text = io_seq::primers_csv(doc);
                    self.export_content(p, "primers CSV", text);
                }
            }
            Action::ExportGenBankTo(p) => {
                if let Some(doc) = self.active_ref() {
                    let text = io_seq::write_genbank(doc);
                    self.export_content(p, "GenBank", text);
                }
            }
            Action::ExportFastaTo(p) => {
                if let Some(doc) = self.active_ref() {
                    let text = io_seq::write_fasta(doc);
                    self.export_content(p, "FASTA", text);
                }
            }
            Action::ToggleTopology => {
                let Some(doc) = self.active_mut() else { return };
                doc.push_undo();
                if doc.is_circular() {
                    doc.topology = Topology::Linear;
                    doc.push_history(None, "Change Topology", "Changed topology from circular to linear", HistoryKind::Topology);
                    self.set_status("Changed topology to linear", 1);
                } else {
                    doc.topology = Topology::Circular;
                    doc.recompute_all_bindings();
                    doc.push_history(None, "Change Topology", "Changed topology from linear to circular", HistoryKind::Topology);
                    self.set_status("Changed topology to circular", 1);
                }
            }
            Action::LinearizeDialog => {
                if let Some(doc) = self.active_ref() {
                    if doc.is_circular() {
                        self.dialog = Dialog::Linearize(LinearizeState { pos: "1".to_string(), error: String::new() });
                    } else {
                        self.set_status("This sequence is already linear", 0);
                    }
                }
            }
            Action::Linearize(data) => {
                let Some(doc) = self.active_mut() else { return };
                if !doc.is_circular() {
                    self.set_status("This sequence is already linear", 0);
                    return;
                }
                doc.push_undo();
                let pos1 = data.pos0.min(doc.len().saturating_sub(1));
                cloning::linearize_in_place(doc, pos1);
                doc.recompute_all_bindings();
                doc.push_history(None, "Linearize", &format!("Linearized at position {}", pos1 + 1), HistoryKind::Topology);
                self.set_status(format!("Linearized at position {}", pos1 + 1), 1);
            }
            Action::Exit => {
                if let Some((doc_id, name)) = self.first_unsaved(|_| true) {
                    self.dialog = Dialog::Unsaved(dialogs::UnsavedState {
                        doc_id,
                        name,
                        after: dialogs::UnsavedAfter::Exit,
                    });
                } else {
                    // every document was saved or explicitly discarded: let the window close
                    for d in self.docs.iter_mut() {
                        d.modified = false;
                    }
                    self.unsaved_discarded.clear();
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            }
            Action::Undo => {
                let Some(doc) = self.active_mut() else { return };
                if doc.undo() {
                    doc.push_history(None, "Undo", "Reverted the last change", HistoryKind::Edit);
                    self.set_status("Undo", 0);
                } else {
                    self.set_status("Nothing to undo", 0);
                }
            }
            Action::Redo => {
                let Some(doc) = self.active_mut() else { return };
                if doc.redo() {
                    doc.push_history(None, "Redo", "Re-applied the last undone change", HistoryKind::Edit);
                    self.set_status("Redo", 0);
                } else {
                    self.set_status("Nothing to redo", 0);
                }
            }
            Action::CopySelection => self.copy_selection(ctx, false),
            Action::CutSelection => self.copy_selection(ctx, true),
            Action::PasteClipboard => self.paste_clipboard(ctx),
            Action::SelectAll => {
                let Some(doc) = self.active_mut() else { return };
                let len = doc.len();
                doc.selection = if len > 0 { Some((0, len)) } else { None };
                if doc.view_tab != ViewTab::Sequence {
                    doc.view_tab = ViewTab::Sequence;
                }
                self.set_status(format!("Selected all {} bp", len), 0);
            }
            Action::ClearSelection => {
                if let Some(doc) = self.active_mut() {
                    doc.selection = None;
                }
            }
            Action::DeleteSelection => self.delete_selection(),
            Action::InsertBasesDialog => {
                if let Some(doc) = self.active_ref() {
                    let len = doc.len();
                    let pos = doc.selection.map(|(_, e)| e.min(len)).unwrap_or(len);
                    self.dialog = Dialog::BaseEdit(BaseEditState { mode: BaseMode::Insert { pos }, text: String::new(), error: String::new() });
                }
            }
            Action::ReplaceSelectionDialog => {
                if let Some(doc) = self.active_ref() {
                    let len = doc.len();
                    match doc.selection {
                        Some((s, e)) if e > s && e <= len => {
                            let text = String::from_utf8_lossy(&doc.seq[s..e]).to_string();
                            self.dialog = Dialog::BaseEdit(BaseEditState { mode: BaseMode::Replace { start: s, end: e }, text, error: String::new() });
                        }
                        _ => self.set_status("Select the bases to replace in the Sequence view first", 0),
                    }
                }
            }
            Action::BaseEdit(data) => {
                let bases: Vec<u8> = data.bases.bytes().map(|b| b.to_ascii_uppercase()).collect();
                if bases.is_empty() {
                    self.set_status("No bases entered", 2);
                    return;
                }
                let Some(doc) = self.active_mut() else { return };
                match data.mode {
                    BaseMode::Insert { pos } => {
                        let pos = pos.min(doc.len());
                        doc.push_undo();
                        doc.insert_bases(pos, &bases);
                        doc.recompute_all_bindings();
                        doc.selection = Some((pos, pos + bases.len()));
                        doc.push_history(None, "Insert Bases", &format!("Inserted {} bp at position {}", bases.len(), pos + 1), HistoryKind::Edit);
                        self.set_status(format!("Inserted {} bp at position {}", bases.len(), pos + 1), 1);
                    }
                    BaseMode::Replace { start, end } => {
                        let len = doc.len();
                        let (start, end) = (start.min(len), end.min(len));
                        doc.push_undo();
                        doc.replace_range(start, end, &bases);
                        doc.recompute_all_bindings();
                        doc.selection = Some((start, (start + bases.len()).min(doc.len())));
                        doc.push_history(
                            None,
                            "Replace Bases",
                            &format!("Replaced {} bp at {}–{} with {} bp", end.saturating_sub(start), start + 1, end, bases.len()),
                            HistoryKind::Edit,
                        );
                        self.set_status(format!("Replaced {} bp with {} bp", end.saturating_sub(start), bases.len()), 1);
                    }
                }
            }
            Action::Find(q) => self.apply_find(q),
            Action::FindNext(d) => self.find_next(d),
            Action::EditFeature(id) => {
                if let Some(doc) = self.active_ref() {
                    let st = FeatureEditState::new(doc, id);
                    self.dialog = Dialog::Feature(st);
                }
            }
            Action::SaveFeature(draft) => {
                let Some(doc) = self.active_mut() else { return };
                let name = draft.name.clone();
                let is_edit = draft.id.is_some();
                apply_feature_draft(doc, draft);
                self.set_status(format!("{} feature {}", if is_edit { "Updated" } else { "Added" }, name), 1);
            }
            Action::DeleteFeature(id) => {
                let Some(doc) = self.active_mut() else { return };
                if let Some(f) = doc.feature(id).cloned() {
                    doc.push_undo();
                    doc.features.retain(|x| x.id != id);
                    if doc.selected_feature == Some(id) {
                        doc.selected_feature = None;
                    }
                    doc.push_history(None, "Delete Feature", &format!("{} — {}", f.name, f.ftype), HistoryKind::Feature);
                    self.set_status(format!("Deleted feature {}", f.name), 1);
                }
            }
            Action::DuplicateFeature(id) => {
                let Some(doc) = self.active_mut() else { return };
                if let Some(mut f) = doc.feature(id).cloned() {
                    doc.push_undo();
                    f.name = format!("{} copy", f.name);
                    f.id = 0;
                    let new_id = doc.add_feature(f);
                    let name = doc.feature(new_id).map(|x| x.name.clone()).unwrap_or_default();
                    doc.selected_feature = Some(new_id);
                    doc.push_history(None, "Duplicate Feature", &name, HistoryKind::Feature);
                    self.set_status(format!("Duplicated feature as {}", name), 1);
                }
            }
            Action::AddDetected(feats) => {
                let Some(doc) = self.active_mut() else { return };
                let n = feats.len();
                if n == 0 {
                    return;
                }
                doc.push_undo();
                let mut names: Vec<String> = Vec::new();
                for f in feats {
                    names.push(f.name.clone());
                    doc.add_feature(f);
                }
                let details = format!("Added {} feature(s): {}", n, names.join(", "));
                doc.push_history(None, "Detect Common Features", &details, HistoryKind::Detect);
                doc.selected_feature = None;
                self.set_status(format!("Added {} detected feature(s)", n), 1);
            }
            Action::OpenDetect => {
                if !self.docs.is_empty() {
                    self.dialog = Dialog::Detect(DetectState::new());
                }
            }
            Action::EditPrimer(id) => {
                if let Some(doc) = self.active_ref() {
                    let st = PrimerEditState::new(doc, id);
                    self.dialog = Dialog::Primer(st);
                }
            }
            Action::SavePrimer(draft) => {
                let Some(doc) = self.active_mut() else { return };
                let name = draft.name.clone();
                let is_edit = draft.id.is_some();
                apply_primer_draft(doc, draft);
                self.set_status(format!("{} primer {}", if is_edit { "Updated" } else { "Added" }, name), 1);
            }
            Action::DeletePrimer(id) => {
                let Some(doc) = self.active_mut() else { return };
                if let Some(p) = doc.primers.iter().find(|p| p.id == id).cloned() {
                    doc.push_undo();
                    doc.primers.retain(|x| x.id != id);
                    if doc.selected_primer == Some(id) {
                        doc.selected_primer = None;
                    }
                    doc.push_history(None, "Delete Primer", &p.name, HistoryKind::Primer);
                    self.set_status(format!("Deleted primer {}", p.name), 1);
                }
            }
            Action::SetTab(t) => {
                if let Some(doc) = self.active_mut() {
                    doc.view_tab = t;
                }
            }
            Action::FocusPosition(pos) => {
                let Some(doc) = self.active_mut() else { return };
                let len = doc.len();
                let pos = pos.min(len.saturating_sub(1));
                doc.view_tab = ViewTab::Sequence;
                doc.seq_scroll_to = Some(pos);
                doc.selection = Some((pos, (pos + 1).min(len)));
                self.set_status(format!("Jumped to position {}", pos + 1), 0);
            }
            Action::Zoom(f) => {
                if let Some(doc) = self.active_mut() {
                    if doc.view_tab == ViewTab::Map {
                        doc.map_view.zoom = (doc.map_view.zoom * f).clamp(0.6, 2.2);
                    } else {
                        doc.zoom = (doc.zoom * f).clamp(0.65, 2.0);
                    }
                }
            }
            Action::ResetZoom => {
                if let Some(doc) = self.active_mut() {
                    doc.zoom = 1.0;
                    doc.map_view.zoom = 1.0;
                    doc.map_view.pan = egui::Vec2::ZERO;
                }
            }
            Action::OpenGelDialog => {
                if let Some(doc) = self.active_ref() {
                    let rows = enzymes::analyze_all(&doc.seq, doc.is_circular());
                    let st = GelDialogState::new(doc, &rows);
                    self.dialog = Dialog::Gel(st);
                }
            }
            Action::GelSimulate(enzymes_used, ladder_name) => {
                let ladder = self.reagents.ladders.find(&ladder_name);
                let Some(doc) = self.active_mut() else { return };
                if enzymes_used.is_empty() {
                    self.set_status("Choose at least one enzyme", 0);
                    return;
                }
                doc.selected_enzymes = enzymes_used.clone();
                let gel = cloning::simulate_gel(doc, &enzymes_used, &ladder);
                let lanes = gel.lanes.len();
                doc.gel = Some(gel);
                doc.view_tab = ViewTab::Gel;
                self.set_status(format!("Simulated gel with {} lane(s)", lanes), 1);
            }
            Action::OpenCloningDialog => {
                if !self.docs.is_empty() {
                    self.dialog = Dialog::Cloning(CloningState::new(&self.docs, self.active));
                }
            }
            Action::OpenPcrDialog => {
                if let Some(doc) = self.active_ref() {
                    let st = PcrState::new(doc);
                    self.dialog = Dialog::Pcr(st);
                }
            }
            Action::OpenGgDialog => {
                if !self.docs.is_empty() {
                    self.dialog = Dialog::GoldenGate(GgState::new(&self.docs, self.active));
                }
            }
            Action::OpenPrimerDbDialog => {
                self.dialog = Dialog::PrimerDb(Box::new(super::primer_db_dialog::PrimerDbState::new()));
            }
            Action::OpenReagentLibraryDialog => {
                self.reagents.reload();
                self.reagents.set_project(self.workspace.project.as_ref().map(|p| p.dir.clone()));
                self.reagents.focus_search = true;
                self.dialog = Dialog::ReagentLibrary;
            }
            Action::OpenReagentPrefsDialog => {
                self.prefs_tab = super::prefs_dialog::PrefsTab::Reagents;
                self.dialog = Dialog::Prefs;
            }
            Action::OpenOnlineDialog => {
                self.dialog = Dialog::Online(Box::new(super::online_dialog::OnlineState::new()));
            }
            Action::OpenDownloaded { accession, source, text } => {
                let src = genecraft::online::DownloadSource::from_code(&source);
                let genbank = matches!(src, genecraft::online::DownloadSource::NcbiNucleotide | genecraft::online::DownloadSource::Addgene);
                let filename = if genbank { format!("{}.gb", accession) } else { format!("{}.fasta", accession) };
                let parsed = if genbank {
                    io_seq::read_any(text.as_bytes(), &filename)
                } else {
                    genecraft::online::protein_fasta_doc(&text, &filename)
                };
                match parsed {
                    Ok(mut d) => {
                        d.doc_id = self.alloc_doc_id();
                        d.path = None;
                        d.filename = filename.clone();
                        d.modified = false;
                        let len = d.len();
                        let origin = match src {
                            genecraft::online::DownloadSource::NcbiNucleotide => "NCBI Nucleotide",
                            genecraft::online::DownloadSource::NcbiProtein => "NCBI Protein",
                            genecraft::online::DownloadSource::UniProt => "UniProt",
                            genecraft::online::DownloadSource::RcsbPdb => "RCSB PDB",
                            genecraft::online::DownloadSource::Addgene => "Addgene",
                        };
                        let details = format!("Downloaded {} from {} ({} {})", accession, origin, sequtil::fmt_int(len), src.unit());
                        d.push_history(None, "Downloaded sequence", &details, HistoryKind::File);
                        d.sync_feature_references();
                        self.docs.push(d);
                        self.active = self.docs.len() - 1;
                        self.enzyme_cache = None;
                        self.find_buf.clear();
                        self.set_status(format!("Downloaded {} ({} {}) from {}", accession, sequtil::fmt_int(len), src.unit(), origin), 1);
                    }
                    Err(e) => self.set_status(format!("Could not open {}: {}", accession, e), 2),
                }
            }
            Action::OpenInterpro { accession } => {
                let mut st = super::online_dialog::OnlineState::with_tab(super::online_dialog::OnlineTab::Interpro);
                if let Some(a) = accession {
                    st.interpro_acc = a;
                    st.interpro_filled = true;
                }
                self.dialog = Dialog::Online(Box::new(st));
            }
            Action::OpenAlignDialog => {
                if !self.docs.is_empty() {
                    self.dialog = Dialog::Align(super::align_dialog::AlignState::new(&self.docs, self.active));
                }
            }
            Action::OpenPhyloDialog => {
                self.dialog = Dialog::Phylo(Box::new(super::phylo_dialog::PhyloState::new()));
            }
            Action::OpenPhylo { names, rows, protein } => {
                self.dialog = Dialog::Phylo(Box::new(super::phylo_dialog::PhyloState::from_alignment(names, rows, protein)));
            }
            Action::OpenOrfDialog => {
                if let Some(doc) = self.active_ref() {
                    self.dialog = Dialog::Orf(super::analysis_dialogs::OrfState::new(doc));
                }
            }
            Action::OpenCodonDialog => {
                if let Some(doc) = self.active_ref() {
                    self.dialog = Dialog::Codon(super::analysis_dialogs::CodonState::new(doc));
                }
            }
            Action::OpenFoldDialog => {
                if let Some(doc) = self.active_ref() {
                    self.dialog = Dialog::Fold(super::analysis_dialogs::FoldState::new(doc));
                }
            }
            Action::OpenPortalDialog => {
                let ai = self.active.min(self.docs.len().saturating_sub(1));
                self.dialog = Dialog::Portal(super::portal_dialog::PortalState::new(&self.docs, ai));
            }
            Action::OpenBiosamplesDialog => {
                self.dialog = Dialog::Biosamples(super::biosamples_dialog::BiosamplesState::new());
            }
            Action::OpenSnapGeneSyncDialog => {
                self.dialog = Dialog::SnapGeneSync(Box::new(super::snapgene_sync_dialog::SnapGeneSyncState::new()));
            }
            Action::SyncSnapGeneData(dir) => {
                let db = match &self.dialog {
                    Dialog::SnapGeneSync(st) => st.db.clone(),
                    _ => genecraft::snapgene_sync::db_path(),
                };
                let lib = genecraft::snapgene_sync::library_dir();
                match genecraft::snapgene_sync::sync(&dir, &db, &lib, &self.primer_db) {
                    Ok(rep) => {
                        if !rep.primers_added.is_empty() {
                            self.primer_db.extend(rep.primers_added.iter().cloned());
                            let _ = self.save_primer_db();
                        }
                        let summary = if rep.changed() == 0 {
                            tf("Everything is already up to date ({} file(s) checked).", &[&(rep.skipped + rep.unreadable).to_string()])
                        } else {
                            tf(
                                "Imported {} new and updated {} changed file(s) into {}; {} primer(s) added to the primer database.",
                                &[&rep.imported.to_string(), &rep.updated.to_string(), &rep.library.display().to_string(), &rep.primers_added.len().to_string()],
                            )
                        };
                        self.set_status(&summary, 1);
                        if let Dialog::SnapGeneSync(st) = &mut self.dialog {
                            st.reload();
                            st.msg = summary;
                            st.msg_err = false;
                        }
                    }
                    Err(e) => {
                        self.set_status(&e, 2);
                        if let Dialog::SnapGeneSync(st) = &mut self.dialog {
                            st.msg = e;
                            st.msg_err = true;
                        }
                    }
                }
            }
            Action::OpenBiosample(path) => {
                self.open_path(path.clone());
            }
            Action::OpenMolView(st) => {
                self.dialog = Dialog::MolView(st);
            }
            Action::OpenUpgradeDialog => {
                self.dialog = Dialog::Upgrade(super::upgrade_dialog::UpgradeState::new());
            }
            Action::OpenGibsonDialog => {
                let ai = self.active.min(self.docs.len().saturating_sub(1));
                self.dialog = Dialog::Gibson(super::homology_dialog::GibsonState::new(&self.docs, ai));
            }
            Action::OpenPrimerDesignDialog => {
                let ai = self.active.min(self.docs.len().saturating_sub(1));
                let mut st = super::primer_design_dialog::PrimerDesignState::new(&self.docs, ai);
                st.apply_preferences(&self.mutagenesis_species, &self.mutagenesis_recent_species, self.mutagenesis_ignore_wt);
                self.dialog = Dialog::PrimerDesign(Box::new(st));
            }
            Action::ExportProtocolPdf | Action::ExportProtocolDocx => {
                let is_pdf = matches!(action, Action::ExportProtocolPdf);
                let (has_results, stem) = match &self.dialog {
                    Dialog::PrimerDesign(st) => {
                        let res = st.current_results();
                        let stem = res.first().map(|r| protocol_stem(&r.title)).unwrap_or_else(|| "primer_design_protocol".to_string());
                        (!res.is_empty(), stem)
                    }
                    _ => (false, String::new()),
                };
                if !has_results {
                    self.set_status("Design primers first — there is no result to export", 0);
                } else if is_pdf {
                    self.begin_file_dialog(FileMode::ExportProtocolPdf, format!("{}_protocol.pdf", stem));
                } else {
                    self.begin_file_dialog(FileMode::ExportProtocolDocx, format!("{}_protocol.docx", stem));
                }
            }
            Action::ExportProtocolPdfTo(p) => self.export_protocol_to(p, true),
            Action::ExportProtocolDocxTo(p) => self.export_protocol_to(p, false),
            Action::ExportProtocolSvg => {
                let (has_results, stem) = match &self.dialog {
                    Dialog::PrimerDesign(st) => {
                        let res = st.current_results();
                        let stem = res.first().map(|r| protocol_stem(&r.title)).unwrap_or_else(|| "cloning_process".to_string());
                        (res.iter().any(|r| r.process.is_some()), stem)
                    }
                    _ => (false, String::new()),
                };
                if !has_results {
                    self.set_status("Design primers first — there is no result to export", 0);
                } else {
                    self.begin_file_dialog(FileMode::ExportProtocolSvg, format!("{}_cloning.svg", stem));
                }
            }
            Action::ExportProtocolSvgTo(p) => self.export_protocol_svg_to(p),
            Action::OpenOrderDialog => {
                self.dialog = Dialog::PrimerOrder(Box::new(super::order_dialog::OrderState::new(self.primer_order_template.clone())));
            }
            Action::OpenProteinGelDialog | Action::OpenProteinToolsDialog => {
                let ai = self.active.min(self.docs.len().saturating_sub(1));
                let mut st = super::protein_tools_dialog::ProteinToolsState::new(self.docs.get(ai));
                if matches!(action, Action::OpenProteinGelDialog) {
                    st.tab = 1;
                }
                self.dialog = Dialog::ProteinTools(Box::new(st));
            }
            Action::PickOrderTemplate => {
                self.begin_file_dialog(FileMode::OpenOrderTemplate, String::new());
            }
            Action::RegisterOrderTemplate(p) => {
                let path = p.display().to_string();
                let mut error: Option<String> = None;
                let mut placeholders: Vec<String> = Vec::new();
                match std::fs::read(&p) {
                    Ok(bytes) => match genecraft::xlsx::template_placeholders(&bytes) {
                        Ok(list) if list.is_empty() => {
                            error = Some(tf("{} has no placeholder row — put placeholders such as {{primer_name}} and {{primer_seq}} into the cells of one row.", &[&path]));
                        }
                        Ok(list) => placeholders = list,
                        Err(e) => error = Some(e),
                    },
                    Err(e) => error = Some(tf("Could not read {}: {}", &[&path, &e.to_string()])),
                }
                if let Dialog::PrimerOrder(st) = &mut self.dialog {
                    st.template_path = Some(path.clone());
                    st.template_error = None;
                    if let Some(e) = &error {
                        st.template_bytes = None;
                        st.template_placeholders.clear();
                        st.template_error = Some(e.clone());
                    } else {
                        st.load_template(&path);
                    }
                }
                match error {
                    None => {
                        self.remember_dir(&p);
                        self.primer_order_template = Some(path);
                        self.set_status(tf("Registered primer order template ({} placeholder(s))", &[&placeholders.len().to_string()]), 1);
                    }
                    Some(e) => {
                        self.set_status(e, 2);
                    }
                }
            }
            Action::ClearOrderTemplate => {
                self.primer_order_template = None;
                if let Dialog::PrimerOrder(st) = &mut self.dialog {
                    st.clear_template();
                }
                self.set_status("Using the built-in primer order sheet", 1);
            }
            Action::ExportPrimerOrderXlsx => {
                let ai = self.active.min(self.docs.len().saturating_sub(1));
                let sug = self.active_ref().map(|d| format!("{}_primer_order.xlsx", d.stem())).unwrap_or_else(|| "primer_order.xlsx".to_string());
                let n = match &self.dialog {
                    Dialog::PrimerOrder(st) => st.rows(self.docs.get(ai), &self.primer_db).len(),
                    _ => 0,
                };
                if n == 0 {
                    self.set_status("Pick at least one primer to order", 0);
                } else {
                    self.begin_file_dialog(FileMode::ExportPrimerOrderXlsx, sug);
                }
            }
            Action::ExportPrimerOrderXlsxTo(p) => {
                self.remember_dir(&p);
                let ai = self.active.min(self.docs.len().saturating_sub(1));
                let (rows, template) = match &self.dialog {
                    Dialog::PrimerOrder(st) => (st.rows(self.docs.get(ai), &self.primer_db), st.template_bytes.clone()),
                    _ => (Vec::new(), None),
                };
                if rows.is_empty() {
                    self.set_status("Pick at least one primer to order", 0);
                    return;
                }
                match genecraft::xlsx::export_order(template.as_deref(), &rows, &p) {
                    Ok(n) => {
                        if let Dialog::PrimerOrder(st) = &mut self.dialog {
                            st.error = None;
                            st.last_export = Some(p.display().to_string());
                        }
                        self.set_status(tf("Exported {} primer(s) to {}", &[&n.to_string(), &p.display().to_string()]), 1);
                    }
                    Err(e) => {
                        if let Dialog::PrimerOrder(st) = &mut self.dialog {
                            st.error = Some(e.clone());
                        }
                        self.set_status(e, 2);
                    }
                }
            }
            Action::ExportOrderTemplateXlsx => {
                self.begin_file_dialog(FileMode::ExportOrderTemplateXlsx, "primer_order_template.xlsx".to_string());
            }
            Action::ExportOrderTemplateXlsxTo(p) => {
                self.remember_dir(&p);
                let bytes = genecraft::xlsx::default_template();
                match std::fs::write(&p, &bytes) {
                    Ok(()) => self.set_status(tf("Saved starter order template to {}", &[&p.display().to_string()]), 1),
                    Err(e) => self.set_status(format!("Could not write {}: {}", p.display(), e), 2),
                }
            }
            Action::OpenGatewayDialog => {
                let ai = self.active.min(self.docs.len().saturating_sub(1));
                self.dialog = Dialog::Gateway(super::gateway_dialog::GatewayState::new(&self.docs, ai));
            }
            Action::OpenRevTransDialog => {
                let st = super::revtrans_dialog::RevTransState::new(self.active_ref());
                self.dialog = Dialog::RevTrans(st);
            }
            Action::OpenRecipeDialog => {
                let st = super::recipe_dialog::RecipeState::new(self.active_ref());
                self.dialog = Dialog::Recipe(Box::new(st));
            }
            Action::OpenProbeDialog => {
                // the selected region, when there is one, is the probe
                let sel = self.active_ref().and_then(|doc| {
                    let (s, e) = doc.selection?;
                    let (s, e) = (s.min(doc.len()), e.min(doc.len()));
                    (e > s).then(|| String::from_utf8_lossy(&doc.seq[s..e]).to_ascii_uppercase())
                });
                let st = super::probe_dialog::ProbeState::new(sel.as_deref().unwrap_or(""));
                self.dialog = Dialog::Probe(Box::new(st));
            }
            Action::OpenOligoDialog => {
                // the selected region, when there is one, is the oligo
                let sel = self.active_ref().and_then(|doc| {
                    let (s, e) = doc.selection?;
                    let (s, e) = (s.min(doc.len()), e.min(doc.len()));
                    (e > s).then(|| String::from_utf8_lossy(&doc.seq[s..e]).to_ascii_uppercase())
                });
                let st = super::oligo_dialog::OligoState::new(sel.as_deref().unwrap_or(""));
                self.dialog = Dialog::Oligo(Box::new(st));
            }
            Action::OpenMediaDialog => {
                self.dialog = Dialog::Media(Box::new(super::media_dialog::MediaState::new()));
            }
            Action::OpenFeatureDbDialog => {
                self.dialog = Dialog::FeatureDb(Box::new(super::feature_db_dialog::FeatureDbState::new()));
            }
            Action::OpenPropsDialog => {
                if let Some(doc) = self.active_ref() {
                    self.dialog = Dialog::Props(super::props_dialog::PropsState::new(doc, super::props_dialog::PropsTab::Dna));
                }
            }
            Action::OpenCrisprDialog => {
                if let Some(doc) = self.active_ref() {
                    let mut st = super::crispr_dialog::CrisprState::new();
                    st.refresh(doc);
                    self.dialog = Dialog::Crispr(st);
                }
            }
            Action::AddCrisprGuide(data) => {
                let Some(doc) = self.active_mut() else { return };
                let len = doc.len();
                if len == 0 || data.start >= len || data.end <= data.start {
                    return;
                }
                doc.push_undo();
                let n_existing = doc.features.iter().filter(|f| f.ftype.eq_ignore_ascii_case("CRISPR Guide")).count();
                let name = if data.name.trim().is_empty() { format!("gRNA {}", n_existing + 1) } else { data.name.trim().to_string() };
                let color = "#d81b60";
                let dir: u8 = if data.strand >= 0 { 1 } else { 2 };
                let end = data.end.min(len);
                let mut f = model::Feature::new(0, &name, "CRISPR Guide", data.start, end, dir, color);
                if data.end > len {
                    // protospacer wraps round the origin of a circular sequence
                    f.segments[0].end = len;
                    f.segments.push(model::Segment {
                        name: String::new(),
                        start: 0,
                        end: data.end - len,
                        color: color.to_string(),
                        seg_type: "standard".to_string(),
                        translated: false,
                    });
                }
                let strand_txt = if data.strand >= 0 { "top (+)" } else { "bottom (-)" };
                let note = format!(
                    "CRISPR guide ({} strand, PAM {}): 5'-{}-{}-3'; GC {:.0} %, score {:.0}, {} off-target(s) in this sequence.",
                    strand_txt, data.pam, data.target, data.pam, data.gc, data.score, data.off_targets
                );
                f.set_qualifier("target", &data.target);
                f.set_qualifier("pam", &data.pam);
                f.set_qualifier("note", &note);
                let id = doc.add_feature(f);
                let details = format!("Added CRISPR guide {}: 5'-{}-{}-3' at {}-{} ({} strand)", name, data.target, data.pam, data.start + 1, if data.end > len { data.end - len } else { data.end }, strand_txt);
                doc.push_history(None, "CRISPR Guide", &details, HistoryKind::Feature);
                doc.selected_feature = Some(id);
                self.set_status(format!("Added CRISPR guide {}", name), 1);
            }
            Action::OpenPrefsDialog => {
                self.dialog = Dialog::Prefs;
            }
            Action::StartTour => {
                self.dialog = Dialog::None;
                self.tour = Some(super::tour::TourState::new());
            }
            Action::OpenAssembleDialog => {
                let ai = self.active.min(self.docs.len().saturating_sub(1));
                self.dialog = Dialog::Assemble(super::assemble_dialog::AssembleState::new(&self.docs, ai));
            }
            Action::OpenUrl(url) => {
                match open_in_browser(&url) {
                    Ok(()) => self.set_status("Opened the page in your web browser", 1),
                    Err(e) => self.set_status(format!("Could not open a web browser: {}", e), 2),
                }
            }
            Action::AddOrfs(feats) => {
                let Some(doc) = self.active_mut() else { return };
                let n = feats.len();
                if n == 0 {
                    return;
                }
                doc.push_undo();
                let mut names: Vec<String> = Vec::new();
                for f in feats {
                    names.push(f.name.clone());
                    doc.add_feature(f);
                }
                let details = format!("Added {} open reading frame(s): {}", n, names.join(", "));
                doc.push_history(None, "Find ORFs", &details, HistoryKind::Detect);
                doc.selected_feature = None;
                self.set_status(format!("Added {} ORF feature(s)", n), 1);
            }
            Action::CreateProduct(data) => self.create_product(data),
            Action::CopyText { text, label } => {
                let cleaned = sequtil::clean_seq_text(&text);
                if !cleaned.is_empty() && cleaned.len() == text.len() {
                    self.clipboard_bases = String::from_utf8_lossy(&cleaned).to_string();
                }
                ctx.copy_text(text);
                self.set_status(format!("Copied {}", label), 1);
            }
            Action::NewPrimerFromSelection => {
                if let Some(doc) = self.active_ref() {
                    let st = PrimerEditState::new_from_selection(doc);
                    self.dialog = Dialog::Primer(st);
                }
            }
            Action::DuplicatePrimer(id) => {
                let Some(doc) = self.active_mut() else { return };
                if let Some(mut p) = doc.primers.iter().find(|p| p.id == id).cloned() {
                    doc.push_undo();
                    p.name = format!("{} copy", p.name);
                    p.id = 0;
                    let new_id = doc.add_primer(p);
                    let name = doc.primers.iter().find(|x| x.id == new_id).map(|x| x.name.clone()).unwrap_or_default();
                    doc.selected_primer = Some(new_id);
                    doc.selected_feature = None;
                    doc.push_history(None, "Duplicate Primer", &name, HistoryKind::Primer);
                    self.set_status(format!("Duplicated primer as {}", name), 1);
                }
            }
            Action::QuickAddPrimerToDb(pid) => {
                let Some(pr) = self.active_ref().and_then(|d| d.primers.iter().find(|p| p.id == pid)).cloned() else { return };
                if let Err(e) = primer_db::validate(&pr.name, &pr.sequence) {
                    self.set_status(e, 2);
                    return;
                }
                if let Some(existing) = primer_db::find_by_sequence(&self.primer_db, &pr.sequence) {
                    let name = existing.name.clone();
                    self.set_status(format!("{} is already in the Primer Database", name), 1);
                    return;
                }
                let id = primer_db::next_id(&self.primer_db);
                let entry = primer_db::DbPrimer::new(id, &pr.name, &pr.sequence, "", &pr.description);
                let name = entry.name.clone();
                self.primer_db.push(entry);
                if let Err(e) = self.save_primer_db() {
                    // storage failed: take the entry back out and say so instead of claiming success
                    self.primer_db.retain(|x| x.id != id);
                    self.set_status(e, 2);
                    return;
                }
                self.set_status(format!("Added {} to the Primer Database", name), 1);
            }
            Action::PrimerDbAdd(d) => {
                if let Err(e) = primer_db::validate(&d.name, &d.sequence) {
                    self.set_status(e, 2);
                    return;
                }
                if let Some(existing) = primer_db::find_by_sequence(&self.primer_db, &d.sequence) {
                    let name = existing.name.clone();
                    self.set_status(format!("{} is already in the Primer Database", name), 1);
                    return;
                }
                let id = primer_db::next_id(&self.primer_db);
                let entry = primer_db::DbPrimer::new(id, &d.name, &d.sequence, &d.label, &d.note);
                let name = entry.name.clone();
                self.primer_db.push(entry);
                if let Err(e) = self.save_primer_db() {
                    // storage failed: roll the list back and keep the form filled so the user can
                    // retry; the status line reports what went wrong
                    self.primer_db.retain(|x| x.id != id);
                    if let Dialog::PrimerDb(st) = &mut self.dialog {
                        st.show_add = true;
                        st.name = d.name.clone();
                        st.sequence = d.sequence.clone();
                        st.label = d.label.clone();
                        st.note = d.note.clone();
                        st.error = e.clone();
                    }
                    self.set_status(e, 2);
                    return;
                }
                if let Dialog::PrimerDb(st) = &mut self.dialog {
                    st.selected = Some(id);
                    st.error.clear();
                }
                self.set_status(format!("Added {} to the Primer Database", name), 1);
            }
            Action::PrimerDbDelete(id) => {
                let before = self.primer_db.len();
                let saved = self.primer_db.clone();
                let name = self.primer_db.iter().find(|e| e.id == id).map(|e| e.name.clone()).unwrap_or_default();
                self.primer_db.retain(|e| e.id != id);
                if self.primer_db.len() != before {
                    if let Err(e) = self.save_primer_db() {
                        self.primer_db = saved;
                        self.set_status(e, 2);
                        return;
                    }
                    if let Dialog::PrimerDb(st) = &mut self.dialog {
                        if st.selected == Some(id) {
                            st.selected = None;
                        }
                    }
                    self.set_status(format!("Removed {} from the Primer Database", name), 1);
                }
            }
            Action::PrimerDbAnnotate => {
                let db = self.primer_db.clone();
                let Some(doc) = self.active_mut() else { return };
                let hits = primer_db::bindings_in(&db, &doc.seq, doc.is_circular());
                let mut to_add: Vec<primer_db::DbPrimer> = Vec::new();
                for h in &hits {
                    // skip primers the document already carries (same sequence)
                    let already = doc.primers.iter().any(|p| primer_db::clean_primer_sequence(&p.sequence) == h.sequence);
                    if !already {
                        if let Some(e) = db.iter().find(|e| e.id == h.entry_id) {
                            to_add.push(e.clone());
                        }
                    }
                }
                if to_add.is_empty() {
                    if hits.is_empty() {
                        self.set_status("No database primer binds in this sequence", 0);
                    } else {
                        self.set_status("Every binding database primer is already in this document", 0);
                    }
                    return;
                }
                doc.push_undo();
                let mut names: Vec<String> = Vec::new();
                let mut first_id = None;
                for e in &to_add {
                    let mut p = model::Primer::new(0, &e.name, &e.sequence);
                    let mut note = e.note.clone();
                    if !e.label.is_empty() {
                        if !note.is_empty() {
                            note.push_str(" — ");
                        }
                        note.push_str(&e.label);
                    }
                    p.description = note;
                    let id = doc.add_primer(p);
                    if first_id.is_none() {
                        first_id = Some(id);
                    }
                    names.push(e.name.clone());
                }
                doc.selected_primer = first_id;
                let n = names.len();
                let details = format!("Added {} primer(s) from the Primer Database: {}", n, names.join(", "));
                doc.push_history(None, "Annotate from Primer Database", &details, HistoryKind::Primer);
                self.set_status(format!("Annotated {} primer(s) from the Primer Database", n), 1);
            }
            Action::OpenPcrDialogWith { fwd, rev } => {
                if let Some(doc) = self.active_ref() {
                    let mut st = PcrState::new(doc);
                    if let Some(id) = fwd {
                        if let Some((i, p)) = doc.primers.iter().enumerate().find(|(_, p)| p.id == id) {
                            st.fwd = p.sequence.clone();
                            st.fwd_primer_idx = Some(i);
                        }
                    }
                    if let Some(id) = rev {
                        if let Some((i, p)) = doc.primers.iter().enumerate().find(|(_, p)| p.id == id) {
                            st.rev = p.sequence.clone();
                            st.rev_primer_idx = Some(i);
                        }
                    }
                    st.dirty = true;
                    self.dialog = Dialog::Pcr(st);
                }
            }
            Action::CloseOtherDocs(id) => {
                if let Some((doc_id, name)) = self.first_unsaved(|d| d.doc_id != id) {
                    self.dialog = Dialog::Unsaved(dialogs::UnsavedState {
                        doc_id,
                        name,
                        after: dialogs::UnsavedAfter::CloseOtherDocs(id),
                    });
                } else {
                    self.docs.retain(|d| d.doc_id == id);
                    self.active = 0;
                    self.enzyme_cache = None;
                    self.unsaved_discarded.clear();
                    self.set_status("Closed other documents", 0);
                }
            }
            Action::CloseAllDocs => {
                if let Some((doc_id, name)) = self.first_unsaved(|_| true) {
                    self.dialog = Dialog::Unsaved(dialogs::UnsavedState {
                        doc_id,
                        name,
                        after: dialogs::UnsavedAfter::CloseAll,
                    });
                } else {
                    self.docs.clear();
                    self.active = 0;
                    self.enzyme_cache = None;
                    self.unsaved_discarded.clear();
                    self.set_status("Closed all documents", 0);
                }
            }
            Action::AboutDialog => self.dialog = Dialog::About,
            Action::ShortcutsDialog => self.dialog = Dialog::Shortcuts,
            Action::Status(msg) => self.set_status(msg, 0),
        }
        self.refresh_find_hits();
        self.normalize_active();
    }

    /// The first document with unsaved changes (not counting documents already marked
    /// "Don't Save" in the running close operation) together with its display name.
    fn first_unsaved(&self, pred: impl Fn(&DnaDoc) -> bool) -> Option<(u64, String)> {
        self.docs
            .iter()
            .find(|d| d.modified && pred(d) && !self.unsaved_discarded.contains(&d.doc_id))
            .map(|d| (d.doc_id, d.display_name()))
    }
}

// Re-exported so `super::dialogs` helpers that take a base mode remain reachable from here.
#[allow(dead_code)]
fn _mode_is_clone(m: &BaseMode) -> BaseMode {
    m.clone()
}

/// Open an https URL in the system web browser (best effort, never waits).
fn open_in_browser(url: &str) -> Result<(), String> {
    if !url.starts_with("https://") {
        return Err("only https links can be opened".to_string());
    }
    use std::process::{Command, Stdio};
    let mut cmd = if cfg!(target_os = "macos") {
        let mut c = Command::new("open");
        c.arg(url);
        c
    } else if cfg!(target_os = "windows") {
        let mut c = Command::new("cmd");
        c.args(["/C", "start", "", url]);
        c
    } else {
        let mut c = Command::new("xdg-open");
        c.arg(url);
        c
    };
    cmd.stdout(Stdio::null()).stderr(Stdio::null()).spawn().map(|_| ()).map_err(|e| e.to_string())
}

/// A safe file-name stem taken from a design title (letters, digits, `-` and `_` only).
fn protocol_stem(title: &str) -> String {
    let mut out = String::new();
    for c in title.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c);
        } else if matches!(c, ' ' | '-' | '_' | ':') && !out.ends_with('_') {
            out.push('_');
        }
        if out.len() >= 48 {
            break;
        }
    }
    let s = out.trim_matches('_').to_string();
    if s.is_empty() { "primer_design_protocol".to_string() } else { s }
}
