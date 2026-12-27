//! Document data model: DNA documents, features, primers, notes and history.

use crate::sequtil::{self, range_pieces};
use crate::trace::TraceData;

/// Cheap signature of a nucleotide sequence (FNV-1a over the upper-cased bases). Cached search
/// hits record the signature of the sequence they were computed on; a different signature means
/// the sequence was edited (or restored by undo, rotated, ...) and the hits must be recomputed.
pub fn seq_signature(seq: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for &b in seq {
        h ^= b.to_ascii_uppercase() as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Topology {
    Circular,
    Linear,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Strandedness {
    Double,
    Single,
}

/// A single (possibly named) segment of a feature, in 0-based half-open coordinates.
/// `end` may exceed the sequence length for features that wrap the origin of a circular molecule.
#[derive(Clone, Debug, PartialEq)]
pub struct Segment {
    pub name: String,
    pub start: usize,
    pub end: usize,
    pub color: String,
    pub seg_type: String,
    pub translated: bool,
}

impl Segment {
    pub fn len(&self) -> usize {
        self.end.saturating_sub(self.start)
    }
    pub fn contains(&self, pos: usize, seq_len: usize) -> bool {
        range_pieces(self.start, self.end, seq_len)
            .iter()
            .any(|&(a, b)| pos >= a && pos < b)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Feature {
    pub id: u32,
    pub name: String,
    pub ftype: String,
    /// 0 = no direction, 1 = forward, 2 = reverse, 3 = both
    pub directionality: u8,
    pub segments: Vec<Segment>,
    /// qualifiers (name, value); e.g. note, gene, product, translation, codon_start, transl_table
    pub qualifiers: Vec<(String, String)>,
    pub visible: bool,
    /// DNA of the feature as annotated (transcription order, 5'→3'); edits to the document
    /// sequence inside the feature are reported as mutations relative to it (see `mutations`).
    pub ref_seq: Option<Vec<u8>>,
}

impl Feature {
    pub fn new(id: u32, name: &str, ftype: &str, start: usize, end: usize, dir: u8, color: &str) -> Self {
        Feature {
            id,
            name: name.to_string(),
            ftype: ftype.to_string(),
            directionality: dir,
            segments: vec![Segment {
                name: String::new(),
                start,
                end,
                color: color.to_string(),
                seg_type: "standard".to_string(),
                translated: ftype == "CDS",
            }],
            qualifiers: Vec::new(),
            visible: true,
            ref_seq: None,
        }
    }

    pub fn color(&self) -> String {
        self.segments
            .first()
            .map(|s| s.color.clone())
            .unwrap_or_else(|| "#99ccff".to_string())
    }

    /// Overall span (min start, max end) - end may exceed seq_len for origin-spanning features.
    pub fn span(&self) -> (usize, usize) {
        if self.segments.is_empty() {
            return (0, 0);
        }
        let s = self.segments.iter().map(|x| x.start).min().unwrap_or(0);
        let e = self.segments.iter().map(|x| x.end).max().unwrap_or(0);
        (s, e)
    }

    pub fn total_len(&self) -> usize {
        self.segments.iter().map(|s| s.len()).sum()
    }

    pub fn qualifier(&self, key: &str) -> Option<&str> {
        self.qualifiers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(key))
            .map(|(_, v)| v.as_str())
    }

    pub fn set_qualifier(&mut self, key: &str, value: &str) {
        if let Some(q) = self.qualifiers.iter_mut().find(|(k, _)| k.eq_ignore_ascii_case(key)) {
            q.1 = value.to_string();
        } else {
            self.qualifiers.push((key.to_string(), value.to_string()));
        }
    }

    pub fn remove_qualifier(&mut self, key: &str) {
        self.qualifiers.retain(|(k, _)| !k.eq_ignore_ascii_case(key));
    }

    /// Note text without HTML.
    pub fn note(&self) -> String {
        self.qualifier("note")
            .map(sequtil::html_to_text)
            .unwrap_or_default()
    }

    pub fn product(&self) -> String {
        self.qualifier("product")
            .map(sequtil::html_to_text)
            .unwrap_or_default()
    }

    pub fn translation(&self) -> Option<String> {
        self.qualifier("translation").map(|t| {
            t.chars()
                .filter(|c| c.is_ascii_alphabetic() || *c == '*')
                .collect::<String>()
        })
    }

    pub fn is_cds(&self) -> bool {
        self.ftype == "CDS"
    }

    /// The `transl_table` qualifier value, when the feature carries one. The value is recorded
    /// with the feature and written back on export, but GeneCraft always translates with the
    /// standard genetic code (table 1); the UI therefore labels it as recorded, not applied.
    pub fn transl_table(&self) -> Option<&str> {
        self.qualifier("transl_table").map(str::trim).filter(|v| !v.is_empty())
    }

    /// Human readable direction label.
    pub fn direction_label(&self) -> &'static str {
        match self.directionality {
            1 => "forward",
            2 => "reverse",
            3 => "both",
            _ => "none",
        }
    }

    /// Return non-wrapping pieces for every segment.
    pub fn pieces(&self, seq_len: usize) -> Vec<(usize, usize, usize)> {
        let mut out = Vec::new();
        for (i, seg) in self.segments.iter().enumerate() {
            for (a, b) in range_pieces(seg.start, seg.end, seq_len) {
                out.push((i, a, b));
            }
        }
        out
    }

    /// Is this feature visible as an annotation at the given position?
    pub fn covers(&self, pos: usize, seq_len: usize) -> bool {
        self.segments.iter().any(|s| s.contains(pos, seq_len))
    }

    /// Translate a CDS feature from the document sequence (forward or reverse strand).
    pub fn compute_translation(&self, seq: &[u8], seq_len: usize) -> String {
        if self.segments.is_empty() || seq.is_empty() {
            return String::new();
        }
        let skip = self
            .qualifier("codon_start")
            .and_then(|v| v.trim().parse::<usize>().ok())
            .unwrap_or(1)
            .saturating_sub(1);
        // gather sequence of feature in transcription order
        let mut dna: Vec<u8> = Vec::new();
        for seg in &self.segments {
            for (a, b) in range_pieces(seg.start, seg.end, seq_len) {
                dna.extend_from_slice(&seq[a..b]);
            }
        }
        if self.directionality == 2 {
            dna = sequtil::revcomp(&dna);
        }
        let frame = skip % 3;
        // translate until stop codon (inclusive), then stop
        let mut out = String::new();
        let mut i = frame;
        while i + 3 <= dna.len() {
            let aa = sequtil::codon_aa([
                dna[i].to_ascii_uppercase(),
                dna[i + 1].to_ascii_uppercase(),
                dna[i + 2].to_ascii_uppercase(),
            ]);
            out.push(aa);
            i += 3;
            if aa == '*' {
                break;
            }
        }
        out
    }
}

/// A primer binding site on the template (top-strand coordinates, 0-based half-open).
#[derive(Clone, Debug, PartialEq)]
pub struct Binding {
    pub start: usize,
    pub end: usize,
    /// 0 = primer anneals to top strand (primer is reverse-complement), 1 = anneals to bottom strand (primer matches top strand)
    pub bound_strand: u8,
    pub annealed: String,
    pub tm: f32,
    /// 0-based offsets inside the aligned window (`start + offset` is the template base) where the
    /// primer differs from the template. Empty for an exact binding; filled for a mutagenesis
    /// primer whose 5' part is aligned with mismatches.
    pub mismatches: Vec<usize>,
}

impl Binding {
    /// True when the primer's 5' part is aligned with mismatches (a mutagenesis primer).
    pub fn has_mismatches(&self) -> bool {
        !self.mismatches.is_empty()
    }
    /// 0-based positions in the primer sequence (5'→3', cleaned uppercase) that differ from the
    /// template at this binding site, ascending. Empty for an exact binding.
    pub fn mismatch_primer_indices(&self, primer_len: usize) -> Vec<usize> {
        let t = self.annealed.len();
        if t == 0 || primer_len < t {
            return Vec::new();
        }
        let tail = primer_len - t;
        let mut v: Vec<usize> = self
            .mismatches
            .iter()
            .map(|&o| if self.bound_strand == 1 { tail + o } else { primer_len - 1 - o })
            .filter(|&i| i < primer_len)
            .collect();
        v.sort_unstable();
        v
    }
    /// 0-based template positions (top strand, wrapped on a circular template) of the mismatched
    /// bases: `(start + offset) % template_len`.
    pub fn mismatch_positions(&self, template_len: usize) -> Vec<usize> {
        if template_len == 0 {
            return Vec::new();
        }
        self.mismatches.iter().map(|&o| (self.start + o) % template_len).collect()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Primer {
    pub id: u32,
    pub name: String,
    pub sequence: String,
    pub description: String,
    pub visible: bool,
    pub bindings: Vec<Binding>,
    pub date_added: String,
    /// A mutagenesis primer: its 5' part may be aligned to the template with mismatches (up to
    /// [`MAX_BINDING_MISMATCHES`]) instead of being a plain 5' tail; mismatches show in red.
    pub mutagenesis: bool,
}

impl Primer {
    pub fn new(id: u32, name: &str, sequence: &str) -> Self {
        Primer {
            id,
            name: name.to_string(),
            sequence: sequence.to_ascii_uppercase(),
            description: String::new(),
            visible: true,
            bindings: Vec::new(),
            date_added: sequtil::now_timestamp(),
            mutagenesis: false,
        }
    }
    /// Binding sites of this primer on `template`, honouring its mutagenesis flag.
    pub fn bindings_on(&self, template: &[u8], circular: bool) -> Vec<Binding> {
        compute_primer_bindings_ex(&self.sequence, template, circular, self.mutagenesis)
    }
    pub fn tm(&self) -> f64 {
        sequtil::tm_default(self.sequence.as_bytes())
    }
    pub fn gc(&self) -> f64 {
        sequtil::gc_content(self.sequence.as_bytes())
    }
    pub fn len(&self) -> usize {
        self.sequence.len()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Notes {
    pub uuid: String,
    pub dna_type: String,
    pub custom_label: String,
    pub use_custom_label: bool,
    pub description: String,
    pub created: String,
    pub modified: String,
    pub created_by: String,
    pub organism: String,
    pub sequence_class: String,
    pub comments: String,
}

impl Default for Notes {
    fn default() -> Self {
        Notes {
            uuid: String::new(),
            dna_type: "Synthetic".to_string(),
            custom_label: String::new(),
            use_custom_label: false,
            description: String::new(),
            created: String::new(),
            modified: String::new(),
            created_by: String::new(),
            organism: String::new(),
            sequence_class: "UNA".to_string(),
            comments: String::new(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HistoryKind {
    File,
    Feature,
    Primer,
    Edit,
    Topology,
    InsertFragment,
    Pcr,
    GoldenGate,
    Detect,
    Export,
}

#[derive(Clone, Debug, PartialEq)]
pub struct HistoryNode {
    pub id: u32,
    pub parent: Option<u32>,
    pub title: String,
    pub details: String,
    pub time: String,
    pub kind: HistoryKind,
    /// Additional ancestor documents referenced by this step (e.g. vector + insert files)
    pub extra_parents: Vec<String>,
}

impl HistoryNode {
    pub fn to_text(&self) -> String {
        if self.details.is_empty() {
            self.title.clone()
        } else {
            format!("{} — {}", self.title, self.details)
        }
    }
}

/// Everything that undo/redo restores.
#[derive(Clone, Debug, PartialEq)]
pub struct DocSnapshot {
    pub seq: Vec<u8>,
    pub topology: Topology,
    pub strandedness: Strandedness,
    pub features: Vec<Feature>,
    pub primers: Vec<Primer>,
    pub notes: Notes,
    pub history: Vec<HistoryNode>,
    pub next_feature_id: u32,
    pub next_primer_id: u32,
    pub next_history_id: u32,
}

#[derive(Clone, Debug)]
pub struct DnaDoc {
    pub doc_id: u64,
    /// Writable destination of a native `.dna` document. `None` for new documents and for
    /// documents imported from other formats (see `imported_from`), which must be saved to a new
    /// `.dna` file and never overwrite their source.
    pub path: Option<std::path::PathBuf>,
    /// Source file of a document opened from a non-native format (GenBank, EMBL, FASTA, UniProt,
    /// PIR, FASTQ, plain text, SCF/ABI trace). Kept for messages; never a save destination.
    pub imported_from: Option<std::path::PathBuf>,
    /// True when the sequence is a protein (a protein FASTA record from a download): it is then
    /// passed to protein alignment as it is instead of being translated as DNA.
    pub is_protein: bool,
    /// Data blocks of the native `.dna` file that GeneCraft does not interpret (for example the
    /// original enzyme cache, per-base metadata and sticky-end descriptions), kept verbatim in
    /// file order. They are written back unchanged while the sequence they were read with is
    /// still the same — their coordinates are then still valid — and dropped after a sequence
    /// edit, so a lossy conversion never happens silently on an untouched document.
    pub opaque_blocks: Vec<(u8, Vec<u8>)>,
    /// Signature of the sequence the document was read with from a native file; `None` for new
    /// or imported documents.
    pub loaded_seq_sig: Option<u64>,
    pub filename: String,
    pub seq: Vec<u8>,
    pub topology: Topology,
    pub strandedness: Strandedness,
    pub features: Vec<Feature>,
    pub primers: Vec<Primer>,
    pub notes: Notes,
    pub history: Vec<HistoryNode>,
    pub next_feature_id: u32,
    pub next_primer_id: u32,
    pub next_history_id: u32,
    pub modified: bool,
    pub undo_stack: Vec<DocSnapshot>,
    pub redo_stack: Vec<DocSnapshot>,
    // view state
    pub view_tab: ViewTab,
    pub zoom: f32,
    pub map_view: MapPrefs,
    pub seq_scroll_to: Option<usize>,
    pub selected_feature: Option<u32>,
    pub selected_primer: Option<u32>,
    pub selected_enzymes: Vec<String>,
    pub enzyme_set: String,
    pub selection: Option<(usize, usize)>, // 0-based half-open base selection
    pub find_text: String,
    pub find_hits: Vec<usize>,
    pub find_index: usize,
    /// Signature of the sequence the search hits were computed on (see `seq_signature`).
    pub find_sig: u64,
    pub seq_show_all_sites: bool,
    /// Sequence view draws the reverse complement (bottom strand 5'->3') instead of the top strand.
    pub seq_show_rc: bool,
    pub gel: Option<GelState>,
    pub history_text_mode: bool,
    /// Sanger sequencing trace when the document was opened from an SCF or ABI chromatogram file.
    pub trace: Option<TraceData>,
    /// Trace view: left-most visible base (fractional) and number of bases across the canvas.
    pub trace_start: f32,
    pub trace_span: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ViewTab {
    Map,
    Sequence,
    Enzymes,
    Features,
    Primers,
    History,
    Gel,
    Trace,
}

impl ViewTab {
    pub fn label(&self) -> &'static str {
        let en = match self {
            ViewTab::Map => "Map",
            ViewTab::Sequence => "Sequence",
            ViewTab::Enzymes => "Enzymes",
            ViewTab::Features => "Features",
            ViewTab::Primers => "Primers",
            ViewTab::History => "History",
            ViewTab::Gel => "Gel",
            ViewTab::Trace => "Trace",
        };
        crate::i18n::t(en)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct MapPrefs {
    pub show_enzymes: bool,
    pub show_features: bool,
    pub show_primers: bool,
    pub show_translations: bool,
    pub show_colors: bool,
    pub show_sequence: bool,
    pub show_feature_labels: bool,
    pub show_enzyme_labels: bool,
    pub show_primer_labels: bool,
    pub pan: egui::Vec2,
    pub zoom: f32,
    /// True when the Display Options card on the map is folded to a small button.
    pub options_minimized: bool,
}

impl Default for MapPrefs {
    fn default() -> Self {
        MapPrefs {
            show_enzymes: true,
            show_features: true,
            show_primers: true,
            show_translations: false,
            show_colors: true,
            show_sequence: false,
            show_feature_labels: true,
            show_enzyme_labels: true,
            show_primer_labels: true,
            pan: egui::Vec2::ZERO,
            zoom: 1.0,
            options_minimized: false,
        }
    }
}

/// A fragment lane for the in-app agarose gel simulation.
#[derive(Clone, Debug, PartialEq)]
pub struct GelBand {
    pub size: usize,
    pub label: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct GelLane {
    pub name: String,
    pub bands: Vec<GelBand>,
    pub is_ladder: bool,
    pub color: egui::Color32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct GelState {
    pub lanes: Vec<GelLane>,
    pub title: String,
}

impl DnaDoc {
    pub fn new(doc_id: u64, filename: &str, seq: Vec<u8>) -> Self {
        let mut notes = Notes::default();
        notes.created = sequtil::now_timestamp();
        notes.modified = notes.created.clone();
        let mut doc = DnaDoc {
            doc_id,
            path: None,
            imported_from: None,
            is_protein: false,
            opaque_blocks: Vec::new(),
            loaded_seq_sig: None,
            filename: filename.to_string(),
            seq: seq.iter().map(|b| b.to_ascii_uppercase()).collect(),
            topology: Topology::Linear,
            strandedness: Strandedness::Double,
            features: Vec::new(),
            primers: Vec::new(),
            notes,
            history: Vec::new(),
            next_feature_id: 1,
            next_primer_id: 1,
            next_history_id: 1,
            modified: false,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            view_tab: ViewTab::Map,
            zoom: 1.0,
            map_view: MapPrefs::default(),
            seq_scroll_to: None,
            selected_feature: None,
            selected_primer: None,
            selected_enzymes: vec!["EcoRI".into(), "BamHI".into(), "HindIII".into()],
            enzyme_set: "Unique 6+ Cutters".to_string(),
            selection: None,
            find_text: String::new(),
            find_hits: Vec::new(),
            find_index: 0,
            find_sig: 0,
            seq_show_all_sites: false,
            seq_show_rc: false,
            gel: None,
            history_text_mode: false,
            trace: None,
            trace_start: 0.0,
            trace_span: 0.0,
        };
        doc.push_history(None, "Opened", &doc.filename.clone(), HistoryKind::File);
        doc
    }

    pub fn len(&self) -> usize {
        self.seq.len()
    }
    pub fn is_circular(&self) -> bool {
        self.topology == Topology::Circular
    }
    pub fn is_ss(&self) -> bool {
        self.strandedness == Strandedness::Single
    }

    /// Name shown in tabs, maps and labels.
    pub fn display_name(&self) -> String {
        if self.notes.use_custom_label && !self.notes.custom_label.trim().is_empty() {
            self.notes.custom_label.trim().to_string()
        } else {
            let f = &self.filename;
            let stem = f.rsplit('/').next().unwrap_or(f);
            for ext in [
                ".dna", ".gb", ".gbk", ".gbff", ".genbank", ".gp", ".fa", ".fasta", ".fna", ".faa", ".ffn", ".fas", ".seq", ".fst", ".embl", ".imgt", ".pir", ".fastq", ".fq",
                ".ab1", ".fsa", ".txt", ".rna", ".prot",
            ] {
                if stem.to_ascii_lowercase().ends_with(ext) {
                    return stem[..stem.len() - ext.len()].to_string();
                }
            }
            stem.to_string()
        }
    }

    pub fn stem(&self) -> String {
        let f = &self.filename;
        let name = f.rsplit('/').next().unwrap_or(f);
        match name.rfind('.') {
            Some(i) if i > 0 => name[..i].to_string(),
            _ => name.to_string(),
        }
    }

    pub fn gc_percent(&self) -> f64 {
        sequtil::gc_content(&self.seq)
    }

    // ---- Undo / redo ----

    pub fn snapshot(&self) -> DocSnapshot {
        DocSnapshot {
            seq: self.seq.clone(),
            topology: self.topology,
            strandedness: self.strandedness,
            features: self.features.clone(),
            primers: self.primers.clone(),
            notes: self.notes.clone(),
            history: self.history.clone(),
            next_feature_id: self.next_feature_id,
            next_primer_id: self.next_primer_id,
            next_history_id: self.next_history_id,
        }
    }

    pub fn restore(&mut self, s: DocSnapshot) {
        self.seq = s.seq;
        self.topology = s.topology;
        self.strandedness = s.strandedness;
        self.features = s.features;
        self.primers = s.primers;
        self.notes = s.notes;
        self.history = s.history;
        self.next_feature_id = s.next_feature_id;
        self.next_primer_id = s.next_primer_id;
        self.next_history_id = s.next_history_id;
        self.selection = None;
        if let Some(id) = self.selected_feature {
            if !self.features.iter().any(|f| f.id == id) {
                self.selected_feature = None;
            }
        }
        if let Some(id) = self.selected_primer {
            if !self.primers.iter().any(|p| p.id == id) {
                self.selected_primer = None;
            }
        }
    }

    /// Record the current state on the undo stack before a mutation. Clears redo.
    pub fn push_undo(&mut self) {
        let snap = self.snapshot();
        self.undo_stack.push(snap);
        if self.undo_stack.len() > 64 {
            self.undo_stack.remove(0);
        }
        self.redo_stack.clear();
        self.modified = true;
    }

    pub fn undo(&mut self) -> bool {
        if let Some(prev) = self.undo_stack.pop() {
            let cur = self.snapshot();
            self.redo_stack.push(cur);
            self.restore(prev);
            self.modified = true;
            true
        } else {
            false
        }
    }

    pub fn redo(&mut self) -> bool {
        if let Some(next) = self.redo_stack.pop() {
            let cur = self.snapshot();
            self.undo_stack.push(cur);
            self.restore(next);
            self.modified = true;
            true
        } else {
            false
        }
    }

    // ---- History ----

    pub fn push_history(&mut self, parent: Option<u32>, title: &str, details: &str, kind: HistoryKind) -> u32 {
        let id = self.next_history_id.max(1);
        self.next_history_id = id + 1;
        let parent = parent.or_else(|| self.history.last().map(|h| h.id));
        self.history.push(HistoryNode {
            id,
            parent,
            title: title.to_string(),
            details: details.to_string(),
            time: sequtil::now_timestamp(),
            kind,
            extra_parents: Vec::new(),
        });
        id
    }

    pub fn last_history_id(&self) -> Option<u32> {
        self.history.last().map(|h| h.id)
    }

    // ---- Feature helpers ----

    pub fn feature(&self, id: u32) -> Option<&Feature> {
        self.features.iter().find(|f| f.id == id)
    }
    pub fn feature_mut(&mut self, id: u32) -> Option<&mut Feature> {
        self.features.iter_mut().find(|f| f.id == id)
    }
    pub fn primer_mut(&mut self, id: u32) -> Option<&mut Primer> {
        self.primers.iter_mut().find(|p| p.id == id)
    }

    pub fn add_feature(&mut self, mut f: Feature) -> u32 {
        let id = self.next_feature_id.max(1);
        self.next_feature_id = id + 1;
        f.id = id;
        // a feature starts with no mutations: its baseline is the sequence it is annotated on
        if f.ref_seq.is_none() && !f.segments.is_empty() && !self.seq.is_empty() {
            f.ref_seq = Some(crate::mutations::feature_dna(&f, &self.seq, self.seq.len()));
        }
        self.features.push(f);
        id
    }

    pub fn add_primer(&mut self, mut p: Primer) -> u32 {
        let id = self.next_primer_id.max(1);
        self.next_primer_id = id + 1;
        p.id = id;
        if p.bindings.is_empty() {
            p.bindings = p.bindings_on(&self.seq, self.is_circular());
        }
        self.primers.push(p);
        id
    }

    /// Delete bases in [start, end) adjusting feature/primers coordinates.
    pub fn delete_range(&mut self, start: usize, end: usize) {
        self.edit_range(start, end, &[]);
    }

    /// Insert bases at position, shifting downstream annotations.
    pub fn insert_bases(&mut self, pos: usize, bases: &[u8]) {
        self.edit_range(pos, pos, bases);
    }

    /// Replace bases in [start, end) with new bases.
    pub fn replace_range(&mut self, start: usize, end: usize, bases: &[u8]) {
        self.edit_range(start, end, bases);
    }

    /// One sequence edit: replace `[start, end)` with `bases`. Annotations are transformed in a
    /// single step, so a replacement never passes through the intermediate "deleted" state:
    ///  - equal-length substitutions keep every coordinate as it is (replacing bases with the
    ///    identical bases is a no-op);
    ///  - boundaries before `start` keep their index, boundaries at or after `end` move by the
    ///    length change, and boundaries strictly inside the edited interval collapse onto the
    ///    replacement (a start to its first base, an end to just after its last base);
    ///  - an origin-wrapping segment on a circular sequence is split at the origin, transformed
    ///    piecewise and joined again, so the part after the origin is never lost.
    fn edit_range(&mut self, start: usize, end: usize, bases: &[u8]) {
        let len = self.len();
        let start = start.min(len);
        let end = end.max(start).min(len);
        let ins: Vec<u8> = bases.iter().map(|b| b.to_ascii_uppercase()).collect();
        let nb = ins.len();
        let d = end - start;
        if nb == 0 && d == 0 {
            return;
        }
        if nb == d {
            if self.seq[start..end] == ins[..] {
                return;
            }
            self.seq[start..end].copy_from_slice(&ins);
        } else {
            self.seq.splice(start..end, ins.iter().copied());
            let new_len = self.seq.len();
            let delta = nb as isize - d as isize;
            let circular = self.is_circular();
            let mut doomed: Vec<usize> = Vec::new();
            for (fi, f) in self.features.iter_mut().enumerate() {
                let mut kept: Vec<Segment> = Vec::with_capacity(f.segments.len());
                for seg in f.segments.iter() {
                    match transform_segment(seg, start, end, nb, delta, len, new_len, circular) {
                        Some((ns, ne)) => {
                            let mut s2 = seg.clone();
                            s2.start = ns;
                            s2.end = ne;
                            kept.push(s2);
                        }
                        None => {}
                    }
                }
                if kept.is_empty() {
                    doomed.push(fi);
                } else {
                    f.segments = kept;
                }
            }
            for fi in doomed.into_iter().rev() {
                self.features.remove(fi);
            }
            for p in self.primers.iter_mut() {
                p.bindings.retain_mut(|b| {
                    let ns = map_start_boundary(b.start, start, end, delta);
                    let ne = map_end_boundary(b.end, start, end, delta, nb);
                    b.start = ns;
                    b.end = ne;
                    ne > ns
                });
            }
            // re-detect primer bindings when short primers might now bind differently
            let circ_now = self.is_circular();
            for p in self.primers.iter_mut() {
                if p.bindings.is_empty() {
                    let sq = p.sequence.clone();
                    p.bindings = compute_primer_bindings_ex(&sq, &self.seq, circ_now, p.mutagenesis);
                }
            }
        }
        // The stored translation of a CDS is a derived value: once the sequence changes it has
        // to describe the current sequence again (export, the sequence view and the protein
        // alignment all read this qualifier).
        self.refresh_derived_translations();
        self.adjust_history_after_edit(start, end);
    }

    /// Recompute the `translation` qualifier of every feature that carries one from the current
    /// sequence (features without a stored translation are left alone; readers derive them).
    pub fn refresh_derived_translations(&mut self) {
        let seq = self.seq.clone();
        let len = seq.len();
        for f in self.features.iter_mut() {
            if f.qualifier("translation").is_some() {
                let tr = f.compute_translation(&seq, len);
                if tr.is_empty() {
                    f.remove_qualifier("translation");
                } else {
                    f.set_qualifier("translation", &tr);
                }
            }
        }
    }

    fn adjust_history_after_edit(&mut self, _start: usize, _end: usize) {
        // History stores descriptive text, nothing coordinate based to fix.
    }

    /// Rotate a circular sequence so that `pos` becomes the new base 1 (0-based index 0).
    pub fn rotate_to(&mut self, pos: usize) {
        let len = self.len();
        if len == 0 {
            return;
        }
        let p = pos % len;
        if p == 0 {
            return;
        }
        let seq = self.seq.clone();
        let mut rotated = seq[p..].to_vec();
        rotated.extend_from_slice(&seq[..p]);
        self.seq = rotated;
        let map = |x: usize| -> usize { (x + len - p) % len };
        for f in self.features.iter_mut() {
            for seg in f.segments.iter_mut() {
                let s = seg.start % len;
                let e = seg.end.min(seg.start + seg.len());
                let elen = seg.len();
                // map start; preserve length
                seg.start = map(s);
                seg.end = seg.start + elen;
            }
        }
        for pr in self.primers.iter_mut() {
            for b in pr.bindings.iter_mut() {
                let l = b.end.saturating_sub(b.start);
                b.start = map(b.start % len);
                b.end = b.start + l;
            }
        }
    }

    /// Circularize a linear sequence: joins ends, optionally with extra bases between them.
    pub fn set_topology(&mut self, t: Topology) {
        self.topology = t;
    }

    /// All primer binding sites computed by matching the primer sequence against the template.
    pub fn recompute_all_bindings(&mut self) {
        let seq = self.seq.clone();
        let circular = self.is_circular();
        for p in self.primers.iter_mut() {
            p.bindings = compute_primer_bindings_ex(&p.sequence, &seq, circular, p.mutagenesis);
        }
    }
}

/// Where a boundary at position `p` lands after an edit that replaced `[start, end)` with `nb`
/// bases (`delta = nb - (end - start)`), for a boundary that starts a range (left side): a
/// boundary inside the edited interval moves to the first new base.
fn map_start_boundary(p: usize, start: usize, end: usize, delta: isize) -> usize {
    if p <= start {
        p
    } else if p >= end {
        (p as isize + delta).max(0) as usize
    } else {
        start
    }
}

/// Same as [`map_start_boundary`] for a boundary that ends a range (right side): a boundary
/// inside the edited interval moves to just after the last new base.
fn map_end_boundary(p: usize, start: usize, end: usize, delta: isize, nb: usize) -> usize {
    if p <= start {
        p
    } else if p >= end {
        (p as isize + delta).max(0) as usize
    } else {
        start + nb
    }
}

/// Transform one feature segment across an edit (`[start, end)` replaced by `nb` bases, sequence
/// length `len` → `new_len`). `None` means the segment no longer covers any base.
fn transform_segment(
    seg: &Segment,
    start: usize,
    end: usize,
    nb: usize,
    delta: isize,
    len: usize,
    new_len: usize,
    circular: bool,
) -> Option<(usize, usize)> {
    let s = seg.start.min(len);
    if circular && seg.end > len && seg.start < len {
        // The segment wraps the origin: [s, len) + [0, seg.end - len). Transform both pieces and
        // join them again when both survive.
        let a = (
            map_start_boundary(s, start, end, delta),
            map_end_boundary(len, start, end, delta, nb),
        );
        let b = (
            map_start_boundary(0, start, end, delta),
            map_end_boundary(seg.end - len, start, end, delta, nb),
        );
        let a_ok = a.1 > a.0;
        let b_ok = b.1 > b.0;
        return match (a_ok, b_ok) {
            (true, true) => {
                let ns = a.0.min(new_len.saturating_sub(1));
                let total = (new_len.saturating_sub(ns)) + b.1;
                let span = total.min(new_len).max(1);
                Some((ns, ns + span))
            }
            (true, false) => Some(a),
            (false, true) => Some(b),
            (false, false) => None,
        };
    }
    let e = seg.end.min(len);
    if e <= s {
        return None;
    }
    let ns = map_start_boundary(s, start, end, delta);
    let ne = map_end_boundary(e, start, end, delta, nb);
    if ne > ns {
        Some((ns, ne))
    } else {
        None
    }
}

/// Most mismatches a mutagenesis primer may carry inside its aligned region (5' of the exact 3'
/// stretch) and still be shown as binding the template at that site.
pub const MAX_BINDING_MISMATCHES: usize = 3;

/// Find binding sites for a primer on a template (linear/circular), both strands.
/// Handles primers with 5' extensions by annealing the longest 3'-terminal suffix that matches.
/// Mismatches are never allowed; see [`compute_primer_bindings_ex`].
pub fn compute_primer_bindings(primer_seq: &str, template: &[u8], circular: bool) -> Vec<Binding> {
    compute_primer_bindings_ex(primer_seq, template, circular, false)
}

/// Like [`compute_primer_bindings`]; with `allow_mismatches` (a mutagenesis primer) the alignment
/// is extended beyond the exact 3'-terminal stretch toward the primer's 5' end while it carries at
/// most [`MAX_BINDING_MISMATCHES`] mismatched bases, and those positions are recorded in
/// [`Binding::mismatches`].
pub fn compute_primer_bindings_ex(primer_seq: &str, template: &[u8], circular: bool, allow_mismatches: bool) -> Vec<Binding> {
    let p: Vec<u8> = primer_seq
        .bytes()
        .map(|b| b.to_ascii_uppercase())
        .filter(|b| matches!(b, b'A' | b'C' | b'G' | b'T'))
        .collect();
    if p.len() < 4 || template.is_empty() || p.len() > template.len() {
        return Vec::new();
    }
    let n = template.len();
    let m = p.len();
    let min_k = 8.min(m);
    for k in (min_k..=m).rev() {
        let suffix = &p[m - k..];
        let rc = sequtil::revcomp(suffix);
        let tm = sequtil::tm_default(suffix) as f32;
        let mut candidates: Vec<Binding> = Vec::new();
        if circular {
            for i in 0..n {
                let top_match = (0..k).all(|j| template[(i + j) % n].eq_ignore_ascii_case(&suffix[j]));
                let rev_match = (0..k).all(|j| template[(i + j) % n].eq_ignore_ascii_case(&rc[j]));
                if top_match {
                    candidates.push(Binding {
                        start: i,
                        end: i + k,
                        bound_strand: 1,
                        annealed: String::from_utf8_lossy(suffix).to_string(),
                        tm,
                        mismatches: Vec::new(),
                    });
                }
                if rev_match {
                    candidates.push(Binding {
                        start: i,
                        end: i + k,
                        bound_strand: 0,
                        annealed: String::from_utf8_lossy(&rc).to_string(),
                        tm,
                        mismatches: Vec::new(),
                    });
                }
            }
            candidates.sort_by_key(|b| (b.start % n, b.bound_strand, b.start));
        } else {
            for i in 0..=(n - k) {
                if template[i..i + k].iter().zip(suffix.iter()).all(|(a, b)| a.eq_ignore_ascii_case(b)) {
                    candidates.push(Binding {
                        start: i,
                        end: i + k,
                        bound_strand: 1,
                        annealed: String::from_utf8_lossy(suffix).to_string(),
                        tm,
                        mismatches: Vec::new(),
                    });
                }
                if template[i..i + k].iter().zip(rc.iter()).all(|(a, b)| a.eq_ignore_ascii_case(b)) {
                    candidates.push(Binding {
                        start: i,
                        end: i + k,
                        bound_strand: 0,
                        annealed: String::from_utf8_lossy(&rc).to_string(),
                        tm,
                        mismatches: Vec::new(),
                    });
                }
            }
            candidates.sort_by_key(|b| (b.start, b.bound_strand));
        }
        candidates.dedup_by_key(|b| (b.start, b.end, b.bound_strand));
        if !candidates.is_empty() {
            if allow_mismatches {
                for b in &mut candidates {
                    extend_binding_mismatches(&p, template, circular, b);
                }
            }
            return candidates;
        }
    }
    Vec::new()
}

/// Extend an exact 3'-suffix binding toward the primer's 5' end over mismatches: the aligned
/// window grows while the mismatched bases stay at most [`MAX_BINDING_MISMATCHES`] and the primer
/// has bases (and a linear template room) left. On success `annealed` becomes the primer's
/// aligned part over the wider window, `mismatches` lists the template offsets from `start` that
/// differ, and `tm` describes the exact 3'-terminal stretch that primes.
fn extend_binding_mismatches(p: &[u8], template: &[u8], circular: bool, b: &mut Binding) {
    let n = template.len();
    let m = p.len();
    let k0 = b.annealed.len();
    if n == 0 || k0 == 0 || k0 >= m || m > n {
        return;
    }
    let strand = b.bound_strand;
    let (s0, e0) = (b.start, b.end);
    let mut offsets: Vec<usize> = Vec::new();
    let mut e_star = 0usize;
    for e in 1..=(m - k0) {
        // the e-th base added upstream of the exact suffix and the template base it faces
        let primer_idx = m - k0 - e;
        let (tpos, primer_base) = if strand == 1 {
            if !circular && e > s0 {
                break;
            }
            let tp = if circular { (s0 + n - (e % n)) % n } else { s0 - e };
            (tp, p[primer_idx])
        } else {
            if !circular && e0 + e > n {
                break;
            }
            let tp = if circular { (e0 + e - 1) % n } else { e0 + e - 1 };
            (tp, sequtil::complement_base(p[primer_idx]))
        };
        if template[tpos].to_ascii_uppercase() != primer_base {
            if offsets.len() == MAX_BINDING_MISMATCHES {
                break;
            }
            offsets.push(e);
        }
        e_star = e;
    }
    if e_star == 0 || offsets.is_empty() {
        return;
    }
    let t = k0 + e_star;
    let suffix = &p[m - t..];
    b.annealed = if strand == 1 {
        String::from_utf8_lossy(suffix).to_string()
    } else {
        String::from_utf8_lossy(&sequtil::revcomp(suffix)).to_string()
    };
    // window offsets from the new start: for strand 1 the first extension step is nearest the
    // exact suffix (offset e_star - 1), for strand 0 the window grows to the right
    let mut mm: Vec<usize> = if strand == 1 {
        offsets.iter().map(|&e| e_star - e).collect()
    } else {
        offsets.iter().map(|&e| k0 + e - 1).collect()
    };
    mm.sort_unstable();
    b.mismatches = mm;
    if strand == 1 {
        b.start = if circular { (s0 + n - (e_star % n)) % n } else { s0 - e_star };
    }
    b.end = b.start + t;
    b.tm = sequtil::tm_default(&p[m - k0..m]) as f32;
}

/// Default feature colors by type (hex strings).
pub fn default_color_for_type(ftype: &str) -> &'static str {
    match ftype {
        "CDS" | "gene" | "mRNA" | "tRNA" | "rRNA" | "ncRNA" | "misc_RNA" => "#ccffcc",
        "promoter" => "#ffffff",
        "terminator" => "#ffd6a5",
        "rep_origin" => "#ffff00",
        "primer_bind" => "#a020f0",
        "protein_bind" => "#31849b",
        "polyA_signal" => "#d9d9d9",
        "enhancer" => "#ffb3ba",
        "LTR" | "repeat_region" => "#e0c3fc",
        "sig_peptide" | "mat_peptide" | "transit_peptide" => "#b5ead7",
        "misc_feature" => "#99ccff",
        "regulatory" | "RBS" => "#c7f9cc",
        "oriT" => "#ffe066",
        _ => "#99ccff",
    }
}

/// All standard feature types offered in the Add/Edit Feature dialog.
pub const FEATURE_TYPES: &[&str] = &[
    "CDS",
    "promoter",
    "terminator",
    "rep_origin",
    "protein_bind",
    "primer_bind",
    "misc_feature",
    "gene",
    "mRNA",
    "tRNA",
    "rRNA",
    "ncRNA",
    "misc_RNA",
    "regulatory",
    "RBS",
    "enhancer",
    "polyA_signal",
    "LTR",
    "repeat_region",
    "sig_peptide",
    "mat_peptide",
    "transit_peptide",
    "intron",
    "exon",
    "oriT",
    "misc_signal",
    "misc_recomb",
    "mobile_element",
    "source",
    "unsure",
];

/// Palette offered for feature colors.
pub const FEATURE_PALETTE: &[&str] = &[
    "#ccffcc", "#99ccff", "#ffff00", "#ffffff", "#993366", "#a020f0", "#31849b", "#ffb3ba",
    "#ffd6a5", "#b5ead7", "#e0c3fc", "#c7f9cc", "#ff6b6b", "#4dabf7", "#51cf66", "#fcc419",
    "#ff922b", "#845ef7", "#20c997", "#868e96", "#f783ac", "#d9480f",
];

/// Parse "#rrggbb" into Color32; fallback light blue.
pub fn parse_hex_color(s: &str) -> egui::Color32 {
    let h = s.trim().trim_start_matches('#');
    if h.len() == 6 {
        if let (Ok(r), Ok(g), Ok(b)) = (
            u8::from_str_radix(&h[0..2], 16),
            u8::from_str_radix(&h[2..4], 16),
            u8::from_str_radix(&h[4..6], 16),
        ) {
            return egui::Color32::from_rgb(r, g, b);
        }
    }
    egui::Color32::from_rgb(0x99, 0xcc, 0xff)
}

/// Darken/lighten a hex color by factor (0..1 darker).
pub fn darken_hex(s: &str, factor: f32) -> String {
    let c = parse_hex_color(s);
    let f = |v: u8| ((v as f32) * factor).round().clamp(0.0, 255.0) as u8;
    format!("#{:02x}{:02x}{:02x}", f(c.r()), f(c.g()), f(c.b()))
}

/// Perceived luminance of a hex color (0..1).
pub fn hex_luminance(s: &str) -> f32 {
    let c = parse_hex_color(s);
    (0.299 * c.r() as f32 + 0.587 * c.g() as f32 + 0.114 * c.b() as f32) / 255.0
}

/// Text color that reads on a given fill color.
pub fn text_on(hex: &str) -> egui::Color32 {
    if hex_luminance(hex) > 0.55 {
        egui::Color32::from_rgb(0x22, 0x2a, 0x33)
    } else {
        egui::Color32::WHITE
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> DnaDoc {
        crate::test_fixtures::primer_template()
    }

    fn flip(b: u8) -> u8 {
        match b {
            b'A' => b'C',
            b'C' => b'G',
            b'G' => b'T',
            _ => b'A',
        }
    }

    #[test]
    fn mutagenesis_primers_align_with_mismatches_when_flagged() {
        let doc = sample();
        let circ = doc.is_circular();
        let orig = doc.primers[0].sequence.clone();
        let full = compute_primer_bindings(&orig, &doc.seq, circ);
        assert_eq!(full.len(), 1, "{:?}", full);
        let (s_ref, e_ref, strand) = (full[0].start, full[0].end, full[0].bound_strand);
        assert_eq!(strand, 1, "P1.FOR is a forward primer");
        assert_eq!(e_ref - s_ref, orig.len());

        // one changed base in the middle: without the flag only the exact 3' suffix binds
        let mut seq = orig.clone().into_bytes();
        seq[9] = flip(seq[9]);
        let mutated = String::from_utf8(seq).unwrap();
        let exact = compute_primer_bindings(&mutated, &doc.seq, circ);
        assert!(exact.iter().all(|b| !b.has_mismatches()));
        let e = exact.iter().find(|b| b.end == e_ref && b.bound_strand == 1).expect("the exact 3' suffix still binds");
        assert_eq!((e.start, e.annealed.len()), (s_ref + 10, 12), "only the 12 nt 3' of the change are exact");

        // with the flag the whole primer aligns and the changed base is the mismatch
        let mm = compute_primer_bindings_ex(&mutated, &doc.seq, circ, true);
        let b = mm.iter().find(|b| b.start == s_ref).expect("the target site");
        assert_eq!((b.end, b.bound_strand), (e_ref, 1), "the whole homologous stretch is aligned");
        assert!(b.has_mismatches());
        assert_eq!(b.mismatches, vec![9], "one mismatch at primer offset 9");
        assert_eq!(b.annealed, mutated, "the aligned part is the whole primer");
        assert_eq!(b.mismatch_positions(doc.len()), vec![s_ref + 9]);
        assert_eq!(b.mismatch_primer_indices(mutated.len()), vec![9]);
        assert_eq!(b.tm, sequtil::tm_default(mutated[10..].as_bytes()) as f32, "Tm describes the exact 3' stretch");
    }

    #[test]
    fn reverse_mutagenesis_primers_extend_to_the_right() {
        let doc = sample();
        let circ = doc.is_circular();
        let orig = doc.primers.iter().find(|p| p.name.contains("REV")).expect("a reverse primer in the sample").sequence.clone();
        let full = compute_primer_bindings(&orig, &doc.seq, circ);
        assert_eq!(full.len(), 1, "{:?}", full);
        let (s_ref, e_ref, strand) = (full[0].start, full[0].end, full[0].bound_strand);
        assert_eq!(strand, 0, "P1.REV is a reverse primer");
        let mut seq = orig.clone().into_bytes();
        seq[9] = flip(seq[9]);
        let mutated = String::from_utf8(seq).unwrap();

        // without the flag only the exact 3'-terminal 12 nt bind (the left end of the window)
        let exact = compute_primer_bindings(&mutated, &doc.seq, circ);
        let e = exact.iter().find(|b| b.start == s_ref && b.bound_strand == 0).expect("the exact 3' suffix still binds");
        assert_eq!(e.end, s_ref + 12);
        assert!(!e.has_mismatches());

        // with the flag the window grows to the right over the mismatch
        let mm = compute_primer_bindings_ex(&mutated, &doc.seq, circ, true);
        let b = mm.iter().find(|b| b.start == s_ref && b.bound_strand == 0).expect("the target site");
        assert_eq!(b.end, e_ref, "the window now covers the whole primer");
        assert_eq!(b.mismatches, vec![12], "the mismatch sits 12 nt from the window start");
        assert_eq!(b.annealed, String::from_utf8_lossy(&sequtil::revcomp(mutated.as_bytes())).to_string());
        assert_eq!(b.mismatch_positions(doc.len()), vec![s_ref + 12]);
        assert_eq!(b.mismatch_primer_indices(mutated.len()), vec![9], "primer index 9 (the changed base)");
    }

    #[test]
    fn mismatched_extension_stops_at_the_mismatch_limit() {
        let doc = sample();
        let circ = doc.is_circular();
        let orig = doc.primers[0].sequence.clone();
        let full = compute_primer_bindings(&orig, &doc.seq, circ);
        let (s_ref, e_ref) = (full[0].start, full[0].end);
        // four changed bases in the 5' part (indices 2, 4, 6, 8): only three are crossed
        let mut seq = orig.clone().into_bytes();
        for i in [2usize, 4, 6, 8] {
            seq[i] = flip(seq[i]);
        }
        let mutated = String::from_utf8(seq).unwrap();
        let mm = compute_primer_bindings_ex(&mutated, &doc.seq, circ, true);
        let b = mm.iter().find(|b| b.end == e_ref && b.bound_strand == 1).expect("the site");
        assert_eq!(b.mismatches.len(), MAX_BINDING_MISMATCHES, "{:?}", b.mismatches);
        assert_eq!(b.mismatch_primer_indices(mutated.len()), vec![4, 6, 8]);
        assert_eq!(b.start, s_ref + 3, "the extension stops before the fourth mismatch at primer index 2");
        assert_eq!(b.annealed.len(), orig.len() - 3);
        assert_eq!(b.mismatch_positions(doc.len()), vec![s_ref + 4, s_ref + 6, s_ref + 8], "the template positions of primer indices 4, 6 and 8");
    }
}
