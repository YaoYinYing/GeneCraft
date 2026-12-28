//! Biosamples dialog (Actions → Biosamples…): browse the sample files of the DNALinux/biosamples
//! reference collection — pinned as the git submodule `third_party/biosamples`, never vendored
//! into this repository — and open one as a document.

use super::dialogs::modal;
use super::theme;
use super::Action;
use eframe::egui::{self, Align, Layout};
use genecraft::biosamples::{self, BioSample};
use genecraft::i18n::{t as tr, tf};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::Duration;

pub struct BiosamplesState {
    /// Collection folder in use (`None` until one is found, chosen or fetched).
    pub dir: Option<PathBuf>,
    pub folder_input: String,
    pub format: &'static str,
    pub samples: Vec<BioSample>,
    pub selected: Option<usize>,
    /// First lines of the selected sample and its path on disk.
    pub preview: Option<(String, PathBuf)>,
    pub preview_for: Option<usize>,
    pub msg: String,
    pub msg_err: bool,
    /// A background download of the collection (archive first, git only as fallback), while it runs.
    pub fetching: Option<Receiver<Result<PathBuf, String>>>,
}

impl Default for BiosamplesState {
    fn default() -> Self {
        Self::new()
    }
}

impl BiosamplesState {
    pub fn new() -> Self {
        let mut s = Self::empty();
        s.adopt(biosamples::find_dir());
        s
    }

    /// A state bound to a specific collection folder.
    pub fn with_dir(dir: PathBuf) -> Self {
        let mut s = Self::empty();
        s.adopt(Some(dir));
        s
    }

    fn empty() -> Self {
        BiosamplesState {
            dir: None,
            folder_input: String::new(),
            format: biosamples::FORMATS[0].0,
            samples: Vec::new(),
            selected: None,
            preview: None,
            preview_for: None,
            msg: String::new(),
            msg_err: false,
            fetching: None,
        }
    }

    pub fn adopt(&mut self, dir: Option<PathBuf>) {
        self.dir = dir;
        self.folder_input = self.dir.as_ref().map(|d| d.display().to_string()).unwrap_or_default();
        self.reload();
    }

    pub fn reload(&mut self) {
        let Some(dir) = &self.dir else {
            self.samples.clear();
            return;
        };
        self.samples = biosamples::list(dir);
        if !self.samples.iter().any(|s| s.format == self.format) {
            if let Some(s) = self.samples.first() {
                self.format = s.format;
            }
        }
        self.selected = None;
        self.preview = None;
        self.preview_for = None;
    }

    /// Indices into `samples` of the active format, in list order.
    pub fn visible(&self) -> Vec<usize> {
        self.samples.iter().enumerate().filter(|(_, s)| s.format == self.format).map(|(i, _)| i).collect()
    }
}

fn human_size(n: u64) -> String {
    if n >= 1 << 20 {
        format!("{:.1} MB", n as f64 / (1 << 20) as f64)
    } else if n >= 1024 {
        format!("{:.1} KB", n as f64 / 1024.0)
    } else {
        format!("{} B", n)
    }
}

/// First lines of a file, read without loading the whole file (some genomes are very large).
/// Binary samples — chromatograms (ABI/SCF) and SnapGene documents — hold no text, so a short
/// summary of their contents is shown instead of raw bytes.
fn head_preview(path: &Path) -> String {
    let mut buf = vec![0u8; 1024];
    let n = std::fs::File::open(path).and_then(|mut f| f.read(&mut buf)).unwrap_or(0);
    buf.truncate(n);
    // SnapGene documents and chromatograms are binary even when their first kilobyte is mostly
    // letters (the header bytes already tell them apart)
    let known_binary = genecraft::io_dna::is_dna_file(&buf) || genecraft::trace::is_abi(&buf) || genecraft::trace::is_scf(&buf);
    if known_binary || looks_binary(&buf) {
        return binary_summary(path).unwrap_or_else(|| tr("Binary file — no text preview.").to_string());
    }
    let text = String::from_utf8_lossy(&buf);
    let mut out = String::new();
    for l in text.lines().take(9) {
        out.push_str(l.trim_end());
        out.push('\n');
    }
    out.trim_end().to_string()
}

/// True when the first bytes of a file are mostly NULs or control characters rather than text.
fn looks_binary(buf: &[u8]) -> bool {
    if buf.is_empty() {
        return false;
    }
    let odd = buf.iter().filter(|&&b| b == 0 || b == 0x7f || (b < 0x20 && !matches!(b, b'\n' | b'\r' | b'\t' | 0x0c))).count();
    odd * 20 > buf.len()
}

/// Summary of a binary sample: a sequencing trace lists its called bases and counts, a SnapGene
/// document its length, features and primers. `None` for binary files of any other kind.
fn binary_summary(path: &Path) -> Option<String> {
    let bytes = std::fs::read(path).ok()?;
    let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    if genecraft::trace::is_abi(&bytes) || genecraft::trace::is_scf(&bytes) {
        let doc = genecraft::io_seq::read_any(&bytes, &name).ok()?;
        let mut bases: String = doc.seq.iter().take(60).map(|&b| b as char).collect();
        if doc.seq.len() > 60 {
            bases.push('…');
        }
        let first = tf("First called bases: {}", &[&bases]);
        return Some(format!("{}\n{}", doc.notes.description, first));
    }
    if genecraft::io_dna::is_dna_file(&bytes) {
        let doc = genecraft::io_dna::read_dna(&bytes).ok()?;
        let kind = tr("SnapGene DNA document");
        let mut text = tf(
            "{} · {} bp · {} feature(s) · {} primer(s)",
            &[kind, &genecraft::sequtil::fmt_int(doc.len()), &doc.features.len().to_string(), &doc.primers.len().to_string()],
        );
        let desc = doc.notes.description.trim();
        if !desc.is_empty() {
            text.push('\n');
            text.push_str(desc);
        }
        return Some(text);
    }
    None
}

pub fn biosamples_dialog(ctx: &egui::Context, st: &mut BiosamplesState, actions: &mut Vec<Action>) -> bool {
    // poll a running GitHub fetch
    if let Some(rx) = &st.fetching {
        match rx.try_recv() {
            Ok(Ok(dir)) => {
                st.fetching = None;
                st.adopt(Some(dir));
                st.msg = tr("Fetched the biosamples collection from GitHub.").to_string();
                st.msg_err = false;
            }
            Ok(Err(e)) => {
                st.fetching = None;
                st.msg = e;
                st.msg_err = true;
            }
            Err(TryRecvError::Empty) => {
                ctx.request_repaint_after(Duration::from_millis(200));
            }
            Err(TryRecvError::Disconnected) => {
                st.fetching = None;
            }
        }
    }
    let mut closed = false;
    let mut open_path: Option<PathBuf> = None;
    let (_, xclosed) = modal(ctx, "biosamples_dialog", tr("Biosamples"), 760.0, |ui| {
        ui.set_width(728.0);
        ui.add(
            egui::Label::new(
                egui::RichText::new(tr("Sample files from the DNALinux/biosamples collection (pinned as the git submodule third_party/biosamples)."))
                    .size(11.0)
                    .color(theme::TEXT_MUTED()),
            )
            .wrap(),
        );
        ui.add_space(6.0);
        if let Some(dir) = st.dir.clone() {
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new(tr("Sample folder")).size(11.5).color(theme::TEXT_MUTED()));
                theme::text_edit(ui, &mut st.folder_input, "/path/to/biosamples", 360.0);
                if theme::soft_button(ui, tr("Use Folder")).clicked() {
                    let p = PathBuf::from(st.folder_input.trim());
                    if biosamples::is_collection(&p) {
                        st.adopt(Some(p));
                        st.msg.clear();
                    } else {
                        st.msg = tr("That folder does not hold a biosamples collection (no formats folder with sample files was found).").to_string();
                        st.msg_err = true;
                    }
                }
                if theme::soft_button(ui, tr("Refresh")).clicked() {
                    st.reload();
                }
            });
            ui.add_space(2.0);
            ui.label(egui::RichText::new(format!("{} · {}", dir.display(), tf("{} sample file(s)", &[&st.samples.len().to_string()]))).size(10.5).color(theme::TEXT_FAINT()));
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                for (folder, label, _) in biosamples::FORMATS {
                    let n = st.samples.iter().filter(|s| s.format == *folder).count();
                    if ui.selectable_label(st.format == *folder, format!("{} ({})", label, n)).clicked() {
                        st.format = folder;
                        st.selected = None;
                        st.preview_for = None;
                    }
                }
            });
            ui.add_space(4.0);
            ui.horizontal_top(|ui| {
                // ---- list of samples of the active format ----
                ui.allocate_ui_with_layout(egui::vec2(340.0, 300.0), Layout::top_down(Align::Min), |ui| {
                    egui::ScrollArea::vertical().id_salt("biosamples_list").max_height(300.0).auto_shrink([false, false]).show(ui, |ui| {
                        let vis = st.visible();
                        if vis.is_empty() {
                            ui.label(egui::RichText::new(tr("No sample files of this format in the collection.")).size(11.5).color(theme::TEXT_MUTED()));
                        }
                        for i in vis {
                            let s = &st.samples[i];
                            let label = format!("{}  ({})", s.name, human_size(s.size));
                            if ui.selectable_label(st.selected == Some(i), label).clicked() {
                                st.selected = Some(i);
                            }
                        }
                    });
                });
                ui.add_space(10.0);
                // ---- preview of the selected sample ----
                ui.allocate_ui_with_layout(egui::vec2(370.0, 300.0), Layout::top_down(Align::Min), |ui| {
                    ui.set_width(370.0);
                    match st.selected {
                        Some(i) => {
                            let s = st.samples[i].clone();
                            let path = biosamples::sample_path(&dir, &s);
                            if st.preview_for != Some(i) {
                                st.preview_for = Some(i);
                                st.preview = Some((head_preview(&path), path.clone()));
                            }
                            ui.label(egui::RichText::new(format!("{}  ·  {}", s.name, human_size(s.size))).font(theme::bold(12.5)).color(theme::TEXT()));
                            ui.label(egui::RichText::new(format!("{}/{}", s.format, s.rel)).size(11.0).color(theme::TEXT_FAINT()));
                            ui.add_space(6.0);
                            egui::ScrollArea::vertical().id_salt("biosamples_preview").max_height(240.0).auto_shrink([false, false]).show(ui, |ui| {
                                if let Some((text, _)) = &st.preview {
                                    ui.label(egui::RichText::new(text.as_str()).monospace().size(10.5).color(theme::TEXT_MUTED()));
                                }
                            });
                            open_path = Some(path);
                        }
                        None => {
                            ui.label(egui::RichText::new(tr("Select a sample to preview its first lines.")).size(11.5).color(theme::TEXT_MUTED()));
                        }
                    }
                });
            });
        } else {
            ui.add_space(8.0);
            ui.add(
                egui::Label::new(
                    egui::RichText::new(tr("The biosamples folder was not found. Fetch the collection from GitHub (the pinned archive is downloaded — no git needed), point GENECRAFT_BIOSAMPLES_DIR at a copy, or check out the git submodule when building from source."))
                        .size(11.5)
                        .color(theme::TEXT_MUTED()),
                )
                .wrap(),
            );
            ui.add_space(8.0);
            let busy = st.fetching.is_some();
            if ui.add_enabled(!busy, egui::Button::new(tr("Fetch from GitHub"))).clicked() {
                let (tx, rx) = mpsc::channel();
                st.fetching = Some(rx);
                st.msg = tr("Fetching the biosamples collection from GitHub…").to_string();
                st.msg_err = false;
                let dest = genecraft::settings::config_dir().join("biosamples");
                std::thread::spawn(move || {
                    let _ = tx.send(biosamples::fetch(&dest));
                });
            }
        }
        if !st.msg.is_empty() {
            ui.add_space(5.0);
            ui.label(egui::RichText::new(&st.msg).size(11.5).color(if st.msg_err { theme::RED() } else { theme::TEXT_MUTED() }));
        }
        ui.add_space(8.0);
        theme::hline(ui, theme::BORDER_SOFT());
        ui.add_space(6.0);
        theme::right_row(ui, |ui| {
            if let Some(p) = &open_path {
                if theme::primary_button(ui, tr("Open as Document")).clicked() {
                    actions.push(Action::OpenBiosample(p.clone()));
                    closed = true;
                }
            } else {
                let _ = ui.add_enabled(false, egui::Button::new(tr("Open as Document")));
            }
            ui.add_space(6.0);
            if theme::soft_button(ui, tr("Close")).clicked() {
                closed = true;
            }
        });
    });
    !(closed || xclosed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::Vec2;
    use std::fs;
    use std::sync::atomic::{AtomicU32, Ordering};

    static N: AtomicU32 = AtomicU32::new(0);

    struct Tmp(PathBuf);
    impl Tmp {
        fn path(&self) -> &Path {
            &self.0
        }
        fn new(tag: &str) -> Tmp {
            let n = N.fetch_add(1, Ordering::SeqCst);
            let p = std::env::temp_dir().join(format!("genecraft-bioui-{}-{}-{}", tag, std::process::id(), n));
            let _ = fs::remove_dir_all(&p);
            fs::create_dir_all(&p).unwrap();
            Tmp(p)
        }
    }
    impl Drop for Tmp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn write(path: &Path, bytes: &[u8]) {
        if let Some(p) = path.parent() {
            fs::create_dir_all(p).unwrap();
        }
        fs::write(path, bytes).unwrap();
    }

    fn test_ctx() -> egui::Context {
        let ctx = egui::Context::default();
        ctx.set_fonts(theme::fonts());
        theme::apply(&ctx, false);
        ctx
    }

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

    fn frame(ctx: &egui::Context, st: &mut BiosamplesState, actions: &mut Vec<Action>, events: Vec<egui::Event>) -> (egui::FullOutput, bool) {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(1280.0, 900.0))),
            events,
            ..Default::default()
        };
        let mut open = true;
        let out = ctx.run(input, |ctx| {
            open = biosamples_dialog(ctx, st, actions);
        });
        (out, open)
    }

    fn click(ctx: &egui::Context, st: &mut BiosamplesState, actions: &mut Vec<Action>, at: egui::Pos2) -> (egui::FullOutput, bool) {
        let press = egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed: true, modifiers: egui::Modifiers::NONE };
        let release = egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed: false, modifiers: egui::Modifiers::NONE };
        let _ = frame(ctx, st, actions, vec![egui::Event::PointerMoved(at), press]);
        frame(ctx, st, actions, vec![release])
    }

    #[test]
    fn biosamples_dialog_lists_samples_previews_and_opens_one() {
        let tmp = Tmp::new("dlg");
        let dir = tmp.path().join("biosamples");
        write(&dir.join("formats/fasta/alpha.fasta"), b">alpha sample\nACGTACGTACGTACGT\n");
        write(&dir.join("formats/fasta/beta.fna"), b">beta\nGGGGCCCCAAAATTTT\n");
        write(&dir.join("formats/genbank/plasmid.gbk"), b"LOCUS       P 12 bp DNA circular\nORIGIN\n        1 acgtacgtacgt\n//\n");
        let ctx = test_ctx();
        let mut st = BiosamplesState::with_dir(dir.clone());
        let mut actions: Vec<Action> = Vec::new();
        let _ = frame(&ctx, &mut st, &mut actions, Vec::new());
        let (out, open) = frame(&ctx, &mut st, &mut actions, Vec::new());
        assert!(open);
        let all = texts(&out.shapes);
        assert!(all.iter().any(|t| t.starts_with("FASTA (2)")), "format tab with its count: {:?}", all);
        assert!(all.iter().any(|t| t.starts_with("GenBank (1)")), "format tab with its count: {:?}", all);
        assert!(
            all.iter().any(|t| t.starts_with("SnapGene (0)")) && all.iter().any(|t| t.starts_with("ABI trace (0)")),
            "the other sample formats get their own tabs: {:?}",
            all
        );
        assert!(all.iter().any(|t| t.starts_with("alpha.fasta")), "the sample is listed: {:?}", all);
        assert!(all.iter().any(|t| t.starts_with("beta.fna")));
        assert!(!all.iter().any(|t| t.starts_with("plasmid.gbk")), "the GenBank file belongs to the other format tab");
        assert!(all.iter().any(|t| t == "Select a sample to preview its first lines."));

        // selecting a sample shows its first lines and enables opening it
        let r = text_rect(&out.shapes, "alpha.fasta  (31 B)").expect("the alpha.fasta row");
        let (out, _) = click(&ctx, &mut st, &mut actions, r.center());
        assert_eq!(st.selected, Some(0));
        let all = texts(&out.shapes);
        assert!(all.iter().any(|t| t.contains(">alpha sample")), "first lines previewed: {:?}", all.iter().filter(|t| t.contains("alpha")).collect::<Vec<_>>());

        // the GenBank tab shows its own sample
        let r = text_rect(&out.shapes, "GenBank (1)").expect("the GenBank tab");
        let (out, _) = click(&ctx, &mut st, &mut actions, r.center());
        assert_eq!(st.format, "genbank");
        let all = texts(&out.shapes);
        assert!(all.iter().any(|t| t.starts_with("plasmid.gbk")), "the GenBank sample is listed: {:?}", all);
        let r = text_rect(&out.shapes, "plasmid.gbk  (66 B)").expect("the plasmid row");
        let (out, _) = click(&ctx, &mut st, &mut actions, r.center());
        let r = text_rect(&out.shapes, "Open as Document").expect("the open button");
        let (_, open) = click(&ctx, &mut st, &mut actions, r.center());
        assert!(!open, "opening a sample closes the dialog");
        assert!(
            actions.iter().any(|a| matches!(a, Action::OpenBiosample(p) if p.ends_with("formats/genbank/plasmid.gbk"))),
            "the action opens the chosen sample file: {:?}",
            actions.len()
        );

        // a folder that is not a collection is refused with an explanation
        st.folder_input = tmp.path().join("nope").display().to_string();
        let (out, _) = frame(&ctx, &mut st, &mut actions, Vec::new());
        let r = text_rect(&out.shapes, "Use Folder").expect("the Use Folder button");
        let (out, _) = click(&ctx, &mut st, &mut actions, r.center());
        assert!(st.msg_err && st.msg.contains("does not hold a biosamples collection"), "{}", st.msg);
        assert!(texts(&out.shapes).iter().any(|t| t.contains("does not hold a biosamples collection")));
    }

    #[test]
    fn biosamples_dialog_without_a_folder_offers_the_github_fetch() {
        let ctx = test_ctx();
        let mut st = BiosamplesState::empty();
        let mut actions: Vec<Action> = Vec::new();
        let _ = frame(&ctx, &mut st, &mut actions, Vec::new());
        let (out, open) = frame(&ctx, &mut st, &mut actions, Vec::new());
        assert!(open);
        let all = texts(&out.shapes);
        assert!(all.iter().any(|t| t.starts_with("The biosamples folder was not found")), "{:?}", all);
        assert!(all.iter().any(|t| t == "Fetch from GitHub"), "the fetch button is offered: {:?}", all);
        assert!(st.dir.is_none() && st.samples.is_empty(), "nothing can be opened yet");
        // Close closes the dialog
        let r = text_rect(&out.shapes, "Close").expect("the Close button");
        let (_, open) = click(&ctx, &mut st, &mut actions, r.center());
        assert!(!open);
    }

    #[test]
    fn binary_samples_preview_a_summary_instead_of_raw_bytes() {
        // an ABI chromatogram: the preview describes the trace and shows the first called bases
        let abi = genecraft::biosamples::fixture_path("abi/3730.ab1");
        let p = head_preview(&abi);
        let trace = genecraft::trace::parse_abi(&genecraft::biosamples::fixture_bytes("abi/3730.ab1")).unwrap();
        let first12: String = trace.bases.iter().take(12).map(|&b| b as char).collect();
        assert!(p.starts_with("Sanger sequencing trace (ABIF 101 (3730)): 1165 called bases from 16302 samples."), "{}", p);
        assert!(p.contains(&format!("First called bases: {}", first12)), "{}", p);
        assert!(!p.contains('\u{fffd}') && !p.chars().any(|c| c.is_control() && c != '\n'), "no raw bytes in the preview: {:?}", p);

        // a SnapGene document: its length, features, primers and description
        let dna = genecraft::biosamples::fixture_path("snapgene/pFA-KanMX4.dna");
        let p = head_preview(&dna);
        assert!(p.starts_with("SnapGene DNA document · 3,941 bp · 9 feature(s) · 0 primer(s)"), "{}", p);
        assert!(p.contains("kanMX"), "the description follows: {}", p);
        assert!(!p.chars().any(|c| c.is_control() && c != '\n'), "no raw bytes in the preview: {:?}", p);

        // text samples still show their first lines, and other binary files say so
        let fa = genecraft::biosamples::fixture_path("fasta/NC_005816.fna");
        assert!(head_preview(&fa).starts_with('>'), "text previews are unchanged");
        assert!(looks_binary(&[0u8, 1, 2, 3, b'A', b'B', 0, 0]));
        assert!(!looks_binary(b">alpha sample\nACGTACGT\n"));
        assert!(!looks_binary(b""));
    }
}
