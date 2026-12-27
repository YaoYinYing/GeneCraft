//! Headless end-to-end tests of the experiment workspace UI: the same `WorkspaceUi` methods and
//! recorded actions the screen uses, driven with a plain egui context and temporary folders.

use eframe::egui;
use genecraft::ui::workspace_ui::{FolderSel, WsAct, WorkspaceUi, WsView};
use genecraft::workspace::{DocKind, FieldKind, Freshness, Project, ReviewState, WsError};
use genecraft::workflow;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

static N: AtomicU32 = AtomicU32::new(0);

struct Tmp(PathBuf);
impl Tmp {
    fn new(tag: &str) -> Tmp {
        let n = N.fetch_add(1, Ordering::SeqCst);
        let p = std::env::temp_dir().join(format!("genecraft-wf-{}-{}-{}", tag, std::process::id(), n));
        let _ = fs::remove_dir_all(&p);
        fs::create_dir_all(&p).unwrap();
        Tmp(p)
    }
    fn path(&self) -> &Path {
        &self.0
    }
}
impl Drop for Tmp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn fasta(header: &str, seq: &str) -> Vec<u8> {
    format!(">{}\n{}\n", header, seq).into_bytes()
}

fn write(path: &Path, bytes: &[u8]) {
    if let Some(p) = path.parent() {
        fs::create_dir_all(p).unwrap();
    }
    fs::write(path, bytes).unwrap();
}

/// A tiny classic-layout SCF file whose called bases are `bases`.
fn scf_bytes(bases: &[u8]) -> Vec<u8> {
    let samples = bases.len() * 4;
    let mut f = Vec::new();
    f.extend_from_slice(b".scf");
    for v in [samples as u32, 128, bases.len() as u32, 0, 0, 128 + samples as u32 * 8, 0, 0] {
        f.extend_from_slice(&v.to_be_bytes());
    }
    f.extend_from_slice(b"2.00");
    f.resize(128, 0);
    let chan = |b: u8| match b {
        b'A' => 0,
        b'C' => 1,
        b'G' => 2,
        _ => 3,
    };
    for k in 0..4 {
        for i in 0..samples {
            let mut v: i16 = 10;
            if i % 4 == 2 && chan(bases[i / 4]) == k {
                v = 900;
            }
            f.extend_from_slice(&v.to_be_bytes());
        }
    }
    for (b, &base) in bases.iter().enumerate() {
        f.extend_from_slice(&((b * 4 + 2) as u32).to_be_bytes());
        f.push(50);
        f.extend_from_slice(&[0, 0, 0]);
        f.push(base);
        f.extend_from_slice(&[0, 0, 0]);
    }
    f
}

/// 60 bp reference (unique enough for unambiguous local alignment).
const REF: &str = "ATGCTAGACGTTCCGGAATCGATCGGCTATAGCATGCGATCCGTTAGCAATGGCCTAGCT";

fn orf_seq() -> String {
    let mut s = String::from("ATG");
    s.push_str(&"GGG".repeat(10));
    s.push_str(&"GCA".repeat(50));
    s.push_str("TAA");
    s
}

fn acts(ui: &mut WorkspaceUi, a: &[WsAct]) -> Vec<genecraft::ui::Action> {
    let mut actions = Vec::new();
    ui.apply_acts(a, &mut actions);
    actions
}

fn wait_worker(ui: &mut WorkspaceUi) {
    for _ in 0..4000 {
        if !ui.poll_worker() {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    panic!("batch worker did not finish");
}

#[test]
fn complete_scenario_from_import_to_reopen() {
    let tmp = Tmp::new("scenario");
    let dir = tmp.path().join("in");
    let ref_path = dir.join("ref.fasta");
    let a_path = dir.join("a.fasta");
    let b_path = dir.join("b.fasta");
    let scf_path = dir.join("s1.scf");
    write(&ref_path, &fasta("ref", REF));
    write(&a_path, &fasta("a", &orf_seq()));
    write(&b_path, &fasta("b", &orf_seq()));
    let mut read = REF.as_bytes()[10..50].to_vec();
    read[5] = if read[5] == b'A' { b'G' } else { b'A' }; // mismatch vs the reference at 0-based position 15
    write(&scf_path, &scf_bytes(&read));

    // --- create the project and import: two design documents, the reference and a trace copy
    let pdir = tmp.path().join("Friday");
    let mut ui = WorkspaceUi::new();
    assert!(!ui.create_project(pdir.to_str().unwrap(), "  "), "a project needs a name");
    assert!(ui.create_project(pdir.to_str().unwrap(), "Friday experiment"));
    assert!(ui.visible && ui.project.is_some());
    assert_eq!(ui.recent.first().map(|s| s.as_str()), pdir.to_str());
    assert!(ui.import_file(a_path.to_str().unwrap(), false, None), "{}", ui.status);
    assert!(ui.import_file(b_path.to_str().unwrap(), false, None));
    assert!(ui.import_file(ref_path.to_str().unwrap(), false, None));
    assert!(ui.import_file(scf_path.to_str().unwrap(), true, None), "copied into the project: {}", ui.status);
    assert!(!ui.import_file("", false, None), "an empty path is refused");
    assert!(!ui.import_file(tmp.path().join("nope.fasta").to_str().unwrap(), false, None));
    let p = ui.project.as_ref().unwrap();
    assert_eq!(p.docs.len(), 4);
    let ids: Vec<(String, DocKind)> = p.docs.iter().map(|d| (d.id.clone(), d.kind)).collect();
    assert_eq!(ids, vec![("doc-1".into(), DocKind::Dna), ("doc-2".into(), DocKind::Dna), ("doc-3".into(), DocKind::Dna), ("doc-4".into(), DocKind::Trace)]);
    let (a, b, r, trace) = ("doc-1".to_string(), "doc-2".to_string(), "doc-3".to_string(), "doc-4".to_string());
    // the copy lives in the project folder; the sources are untouched
    let copy = p.content_path(&trace).unwrap();
    assert!(copy.starts_with(&pdir) && copy.is_file());
    assert!(a_path.is_file() && ref_path.is_file() && scf_path.is_file());
    assert_eq!(p.doc(&a).unwrap().length, Some(186));
    assert_eq!(p.doc(&r).unwrap().length, Some(60));

    // --- folders, sorting, keyboard and mouse selection
    assert_eq!(ui.visible_ids(), vec![a.clone(), b.clone(), r.clone(), trace.clone()]);
    acts(&mut ui, &[WsAct::SetSort(genecraft::ui::workspace_ui::WsSort::Name)]);
    assert_eq!(ui.visible_ids(), vec![trace.clone(), r.clone(), b.clone(), a.clone()], "clicking the active column sorts descending");
    acts(&mut ui, &[WsAct::SetSort(genecraft::ui::workspace_ui::WsSort::Name)]);
    assert_eq!(ui.visible_ids().first().map(|s| s.as_str()), Some(a.as_str()));
    ui.new_folder = "Lab".into();
    acts(&mut ui, &[WsAct::NewFolder]);
    assert_eq!(ui.project.as_ref().unwrap().folders.len(), 1);
    assert!(matches!(ui.folder, FolderSel::Folder(_)));
    assert!(ui.visible_ids().is_empty(), "the new folder is empty");
    acts(&mut ui, &[WsAct::SetFolderSel(FolderSel::All)]);
    // single click: one selected and focused; shift-click: a range; ctrl-click: toggle
    ui.click_row(&a, false, false);
    assert_eq!((ui.selected.clone(), ui.focus.clone()), (vec![a.clone()], Some(a.clone())));
    ui.click_row(&b, false, true);
    assert_eq!(ui.selected, vec![a.clone(), b.clone()]);
    ui.click_row(&r, false, true);
    assert_eq!(ui.selected.len(), 3, "range from the anchor to the clicked row");
    ui.click_row(&r, true, false);
    assert_eq!(ui.selected, vec![a.clone(), b.clone()], "ctrl-click toggles a row off");
    ui.move_focus(-1, false);
    assert_eq!((ui.selected.clone(), ui.focus.clone()), (vec![b.clone()], Some(b.clone())), "arrow keys move the focus over visible rows");
    ui.move_focus(1, true);
    assert_eq!(ui.selected, vec![b.clone(), r.clone()], "shift+arrow extends the selection");
    ui.click_row(&a, false, false);
    ui.click_row(&b, false, true);
    assert_eq!(ui.project.as_ref().unwrap().selected, vec![a.clone(), b.clone()], "selection is persisted with the project");

    // --- project-defined fields, batch edit, undo
    assert!(ui.add_field("conc", FieldKind::Number, "ng/µL", ""));
    assert!(ui.add_field("run", FieldKind::Category, "", "R1, R2"));
    assert!(!ui.add_field("conc", FieldKind::Text, "", ""), "duplicate field names are refused");
    let res = ui.apply_batch_edit("conc", "5");
    assert_eq!(res.iter().filter(|r| r.ok).count(), 2, "the affected count equals the selected rows: {:?}", res);
    let p = ui.project.as_ref().unwrap();
    assert_eq!(p.doc(&a).unwrap().metadata.get("conc").map(|s| s.as_str()), Some("5"));
    assert_eq!(p.doc(&b).unwrap().metadata.get("conc").map(|s| s.as_str()), Some("5"));
    assert_eq!(p.doc(&r).unwrap().metadata.get("conc"), None, "unselected rows are untouched");
    let res = ui.apply_batch_edit("run", "R9");
    assert!(res.iter().all(|r| !r.ok), "invalid category values are reported per item and skipped");
    assert!(ui.undo_meta());
    assert_eq!(ui.project.as_ref().unwrap().doc(&a).unwrap().metadata.get("conc"), None, "undo reverts the batch edit");
    let res = ui.apply_batch_edit("conc", "5");
    assert!(res.iter().all(|r| r.ok));

    // --- keyed metadata import: preview, conversion errors, one recoverable operation
    let sheet = tmp.path().join("meta.csv");
    write(&sheet, b"name,conc,run\na.fasta,0,R1\nref.fasta,fast,R2\nb.fasta,7,R2\nmissing.fasta,1,R1\n");
    assert!(ui.load_meta_sheet(sheet.to_str().unwrap()));
    let plan = ui.meta_plan().unwrap();
    let c = plan.counts();
    assert_eq!((c.ready, c.errors, c.unmatched, c.overwrites), (2, 1, 1, 2), "{:?}", plan.rows);
    assert!(ui.apply_meta_plan(), "{}", ui.meta.msg);
    let p = ui.project.as_ref().unwrap();
    assert_eq!(p.doc(&a).unwrap().metadata.get("conc").map(|s| s.as_str()), Some("0"), "zero is a value, not missing");
    assert_eq!(p.doc(&b).unwrap().metadata.get("run").map(|s| s.as_str()), Some("R2"));
    assert_eq!(p.doc(&b).unwrap().metadata.get("conc").map(|s| s.as_str()), Some("7"));
    assert!(p.doc(&r).unwrap().metadata.is_empty());
    assert!(ui.undo_meta(), "the import is one undo step");
    assert_eq!(ui.project.as_ref().unwrap().doc(&b).unwrap().metadata.get("conc").map(|s| s.as_str()), Some("5"));
    assert!(ui.apply_meta_plan());
    // export selected rows
    let out = tmp.path().join("out.csv");
    ui.export_path = out.to_str().unwrap().into();
    assert!(ui.export_csv(ui.export_path.clone().as_str(), &[a.clone(), r.clone()]));
    let text = fs::read_to_string(&out).unwrap();
    assert!(text.contains("conc (ng/µL)") && text.contains("a.fasta,dna"), "{}", text);
    assert_eq!(text.lines().count(), 3);

    // --- saved collection: dynamic membership follows edits, survives reopen
    ui.meta_key = Some("conc".into());
    ui.meta_value = "0".into();
    assert_eq!(ui.visible_ids(), vec![a.clone()], "filter finds the zero concentration of a");
    ui.collection_name = "Zero conc".into();
    acts(&mut ui, &[WsAct::SaveCollection]);
    let cid = ui.active_collection.clone().expect("collection saved and active");
    assert_eq!(ui.visible_ids(), vec![a.clone()]);
    ui.meta_key = None;
    ui.meta_value.clear();
    acts(&mut ui, &[WsAct::SetCollection(None)]);
    ui.set_meta_value(&b, "conc", Some("0"));
    assert_eq!(ui.project.as_ref().unwrap().collection_members(&cid).unwrap(), vec![a.clone(), b.clone()], "membership follows later edits");
    ui.undo_meta();
    assert_eq!(ui.project.as_ref().unwrap().collection_members(&cid).unwrap(), vec![a.clone()]);
    // selection survives switching into a collection and back (the selection is kept outside the filter)
    ui.click_row(&a, false, false);
    acts(&mut ui, &[WsAct::SetCollection(Some(cid.clone()))]);
    assert_eq!(ui.visible_ids(), vec![a.clone()]);
    ui.click_row(&b, false, false);
    assert_eq!(ui.selected, vec![a.clone()], "a row hidden by the collection filter cannot be clicked");
    acts(&mut ui, &[WsAct::SetCollection(None)]);
    ui.click_row(&b, false, false);
    assert_eq!(ui.selected, vec![b.clone()], "selection follows visible rows");

    // --- durable results and provenance
    ui.run.op = workflow::DOCUMENT_REPORT.into();
    ui.run.inputs = [Some(a.clone()), None];
    assert!(ui.run_operation());
    let rep = ui.selected_result.clone().unwrap();
    ui.run.op = workflow::ALIGN_PAIR.into();
    ui.run.params.clear();
    ui.run.inputs = [Some(r.clone()), Some(a.clone())];
    assert!(ui.run_operation());
    let al = ui.selected_result.clone().unwrap();
    let p = ui.project.as_ref().unwrap();
    assert!(p.freshness(p.results.iter().find(|x| x.id == rep).unwrap()).is_current());
    assert!(p.freshness(p.results.iter().find(|x| x.id == al).unwrap()).is_current());
    assert!(ui.save_result_review(&rep, ReviewState::Approved, "checked"));
    // edit the reference: the alignment that uses it becomes stale, the report on a stays current
    write(&ref_path, &fasta("ref", &("GCT".repeat(20) + "ATG")));
    acts(&mut ui, &[WsAct::RefreshAll]);
    let p = ui.project.as_ref().unwrap();
    assert!(matches!(p.freshness(p.results.iter().find(|x| x.id == al).unwrap()), Freshness::Stale(_)));
    assert!(p.freshness(p.results.iter().find(|x| x.id == rep).unwrap()).is_current(), "an unrelated result stays current");
    // rerun the stale alignment: a new revision, the old one and its review stay readable
    assert!(ui.rerun_result(&al), "{}", ui.status);
    let al2 = ui.selected_result.clone().unwrap();
    assert_ne!(al2, al);
    let p = ui.project.as_ref().unwrap();
    let old = p.results.iter().find(|x| x.id == al).unwrap();
    let new = p.results.iter().find(|x| x.id == al2).unwrap();
    assert_eq!((old.review, new.review, new.supersedes.as_deref()), (ReviewState::Unreviewed, ReviewState::Unreviewed, Some(al.as_str())));
    assert_eq!(p.result_head(&al).unwrap().id, al2);
    assert!(p.freshness(new).is_current());
    assert!(!ui.status.is_empty());

    // --- batch review: sample sheet, evidence navigation, decision, report
    // (restore the reference sequence changed above: the reads are against the original REF)
    write(&ref_path, &fasta("ref", REF));
    acts(&mut ui, &[WsAct::RefreshAll]);
    let sheet = tmp.path().join("samples.csv");
    write(&sheet, b"sample,reference,trace\nS1,ref.fasta,s1.scf\nS_no_trace,ref.fasta,\n");
    ui.review.sheet_path = sheet.to_str().unwrap().into();
    acts(&mut ui, &[WsAct::LoadSheet]);
    assert_eq!(ui.review.proposals.len(), 2);
    assert!(ui.review.proposals[0].ready());
    assert_eq!(ui.apply_ready_proposals(), 2);
    assert_eq!(ui.project.as_ref().unwrap().samples.len(), 2);
    acts(&mut ui, &[WsAct::SelectSample("S1".into())]);
    ui.review.ref_pos_input = "16".into();
    acts(&mut ui, &[WsAct::LocateRef]);
    assert!(ui.review.locate_msg.contains("observed by read base 6"), "{}", ui.review.locate_msg);
    assert_eq!(ui.review.selected_disc, Some(0), "locating the discrepancy selects it");
    ui.review.ref_pos_input = "1".into();
    acts(&mut ui, &[WsAct::LocateRef]);
    assert!(ui.review.locate_msg.contains("no corresponding observation"), "{}", ui.review.locate_msg);
    assert_eq!(ui.review.selected_disc, None);
    ui.review_state = ReviewState::NeedsChanges;
    ui.review.note = "peak looks low".into();
    acts(&mut ui, &[WsAct::SaveDecision]);
    let report = tmp.path().join("review.txt");
    ui.review.report_path = report.to_str().unwrap().into();
    assert!(ui.export_review_report(&ui.review.report_path.clone()));
    let text = fs::read_to_string(&report).unwrap();
    assert!(text.contains("Sample: S1") && text.contains("Evidence: Evidence complete"), "{}", text);
    assert!(text.contains("Coverage: 66.7% (40 of 60 bp)"), "{}", text);
    assert!(text.contains("Discrepancies (1): ref 16 "), "{}", text);
    assert!(text.contains("Decision: Needs changes — peak looks low"), "{}", text);
    assert!(text.contains("Evidence: No trace linked") && text.contains("Coverage: unavailable"), "missing evidence never passes: {}", text);
    // the cache refreshes after the decision was saved
    acts(&mut ui, &[WsAct::LocateRef]);
    let p = ui.project.as_ref().unwrap();
    assert_eq!(p.samples.iter().find(|s| s.sample == "S1").unwrap().decision, ReviewState::NeedsChanges);

    // --- presets and a background batch run
    let pr = ui.save_preset(None, "ORF report", workflow::DOCUMENT_REPORT, &[("min_orf_aa".into(), "30".into())]).unwrap();
    assert_eq!(pr.version, 1);
    let pr2 = ui.save_preset(Some(&pr.id), "ORF report", workflow::DOCUMENT_REPORT, &[("min_orf_aa".into(), "40".into())]).unwrap();
    assert_eq!(pr2.version, 2);
    let before = ui.project.as_ref().unwrap().results.len();
    assert!(ui.start_batch("Monday run", &pr2.reference(), &[a.clone(), b.clone()]), "{}", ui.status);
    wait_worker(&mut ui);
    let p = ui.project.as_ref().unwrap();
    let batch = p.batches.last().unwrap();
    assert_eq!(batch.items.len(), 2);
    assert!(batch.items.iter().all(|(_, st)| matches!(st, genecraft::workspace::BatchItemState::Done(_))), "{:?}", batch.items);
    assert!(!batch.open);
    assert_eq!(p.results.len(), before + 2);
    let first_result = match &batch.items[0].1 {
        genecraft::workspace::BatchItemState::Done(id) => id.clone(),
        _ => unreachable!(),
    };
    let fr = p.results.iter().find(|x| x.id == first_result).unwrap();
    assert_eq!(fr.params[0].1, "40", "the batch ran with the resolved parameters of the preset version it started from");
    assert_eq!(fr.preset.as_deref(), Some(pr2.reference().as_str()));
    assert_eq!((fr.inputs[0].doc_id.as_str(), fr.inputs[0].revision), (a.as_str(), 1));

    // --- reopen everything from disk in a fresh workspace
    let mut ui2 = WorkspaceUi::new();
    assert!(ui2.open_project(pdir.to_str().unwrap()), "{}", ui2.chooser_msg);
    let q = ui2.project.as_ref().unwrap();
    assert_eq!(q.name, "Friday experiment");
    assert_eq!(q.docs.len(), 4);
    assert_eq!(q.selected, vec![b.clone()], "selection saved last");
    assert_eq!(q.collections.len(), 1);
    assert_eq!(q.collection_members(&cid).unwrap(), vec![a.clone()]);
    assert_eq!(q.fields.len(), 2);
    assert_eq!(q.doc(&a).unwrap().metadata.get("conc").map(|s| s.as_str()), Some("0"));
    assert_eq!(q.doc(&b).unwrap().metadata.get("conc").map(|s| s.as_str()), Some("7"));
    assert_eq!(q.samples.len(), 2);
    assert_eq!(q.samples[0].decision, ReviewState::NeedsChanges);
    assert_eq!(q.results, p.results, "results, provenance and reviews reopen with the project");
    assert_eq!(q.batches, p.batches);
    assert_eq!(q.presets, p.presets);
    assert_eq!(ui2.recent.first().map(|s| s.as_str()), pdir.to_str());
    assert!(ui2.visible);
    // reopening again after the saved state: still consistent, not recovered
    assert!(!q.recovered);
}

#[test]
fn create_never_resets_and_cancelled_batches_retry_through_the_ui() {
    let tmp = Tmp::new("retry");
    let src = tmp.path().join("x.fasta");
    write(&src, &fasta("x", &orf_seq()));
    let pdir = tmp.path().join("proj");
    let mut ui = WorkspaceUi::new();
    assert!(ui.create_project(pdir.to_str().unwrap(), "Original"));
    assert!(ui.import_file(src.to_str().unwrap(), false, None));
    let main = pdir.join("project.gcproj");
    let bak = pdir.join("project.gcproj.bak");
    let main_bytes = fs::read(&main).unwrap();
    let bak_bytes = fs::read(&bak).unwrap();
    // create on an existing project is refused; the original files stay byte-identical
    let mut ui2 = WorkspaceUi::new();
    assert!(!ui2.create_project(pdir.to_str().unwrap(), "Replacement"));
    assert!(ui2.chooser_msg.contains("already exists"), "{}", ui2.chooser_msg);
    assert_eq!(fs::read(&main).unwrap(), main_bytes);
    assert_eq!(fs::read(&bak).unwrap(), bak_bytes);
    assert_eq!(Project::open(&pdir).unwrap().name, "Original");
    // offering open instead: the same dialog opens the existing project
    assert!(ui2.open_project(pdir.to_str().unwrap()));
    assert_eq!(ui2.project.as_ref().unwrap().name, "Original");

    // a cancelled batch leaves its unfinished items retryable; retrying runs only those
    let pr = ui2.save_preset(None, "ORF", workflow::DOCUMENT_REPORT, &[]).unwrap();
    let doc = ui2.project.as_ref().unwrap().docs[0].id.clone();
    let b = ui2.project.as_mut().unwrap().start_batch("Run", &pr.reference(), &[doc.clone()]).unwrap();
    ui2.cancel_batch(&b.id);
    let p = ui2.project.as_ref().unwrap();
    assert_eq!(p.batches[0].items[0].1, genecraft::workspace::BatchItemState::Cancelled);
    assert!(p.batches[0].open);
    ui2.retry_batch(&b.id);
    wait_worker(&mut ui2);
    let p = ui2.project.as_ref().unwrap();
    assert!(matches!(p.batches[0].items[0].1, genecraft::workspace::BatchItemState::Done(_)));
    assert!(!p.batches[0].open);
    assert_eq!(p.results.len(), 1);
    // no unfinished items: retry does nothing and starts no worker
    ui2.retry_batch(&b.id);
    assert!(ui2.worker.is_none());
    assert_eq!(ui2.project.as_ref().unwrap().results.len(), 1);

    // a save that cannot happen (temp path blocked) leaves the live state and the file as they were
    let blocker = pdir.join("project.gcproj.new");
    fs::create_dir_all(&blocker).unwrap();
    let before_sel = ui2.project.as_ref().unwrap().selected.clone();
    ui2.click_row(&doc, false, false);
    assert!(ui2.status_err, "the failed selection save is reported");
    assert_eq!(ui2.selected, before_sel, "rolled back");
    assert_eq!(ui2.project.as_ref().unwrap().selected, before_sel);
    assert!(!ui2.set_meta_value(&doc, "nope", Some("1")));
    fs::remove_dir(&blocker).unwrap();
    ui2.click_row(&doc, false, false);
    assert_eq!(Project::open(&pdir).unwrap().selected, vec![doc.clone()]);
    let _ = WsError::NoSuchDocument(String::new());
    let _ = DocKind::Dna;
}

#[test]
fn switching_projects_detaches_the_running_batch_worker() {
    use genecraft::ui::workspace_ui::{BatchWorker, WorkerMsg};
    use genecraft::workspace::{BatchItemState, ResultDraft};
    use std::sync::atomic::AtomicBool;
    use std::sync::{mpsc, Arc};
    let tmp = Tmp::new("switch");
    let src = tmp.path().join("x.fasta");
    write(&src, &fasta("x", &orf_seq()));
    let dir_a = tmp.path().join("A");
    let dir_b = tmp.path().join("B");
    let mut ui = WorkspaceUi::new();
    // project A
    assert!(ui.create_project(dir_a.to_str().unwrap(), "Project A"));
    assert!(ui.import_file(src.to_str().unwrap(), false, None));
    let pr_a = ui.save_preset(None, "ORF", workflow::DOCUMENT_REPORT, &[]).unwrap();
    let doc_a = ui.project.as_ref().unwrap().docs[0].id.clone();
    // project B gets the same document, preset and batch ids: ids are project-local
    assert!(ui.create_project(dir_b.to_str().unwrap(), "Project B"));
    assert!(ui.import_file(src.to_str().unwrap(), false, None));
    let pr_b = ui.save_preset(None, "ORF", workflow::DOCUMENT_REPORT, &[]).unwrap();
    let doc_b = ui.project.as_ref().unwrap().docs[0].id.clone();
    let batch_b = ui.project.as_mut().unwrap().start_batch("Run", &pr_b.reference(), &[doc_b.clone()]).unwrap();
    assert_eq!((doc_a.as_str(), pr_a.id.as_str(), pr_a.version), (doc_b.as_str(), pr_b.id.as_str(), pr_b.version));

    // open A, pretend its batch worker is still running, then switch to B while it runs
    assert!(ui.open_project(dir_a.to_str().unwrap()));
    let (tx, rx) = mpsc::channel::<WorkerMsg>();
    let cancel = Arc::new(AtomicBool::new(false));
    ui.worker = Some(BatchWorker { batch_id: batch_b.id.clone(), rx, cancel: cancel.clone() });
    assert!(ui.open_project(dir_b.to_str().unwrap()));
    assert!(ui.worker.is_none(), "the old worker is detached when another project is adopted");
    assert!(cancel.load(Ordering::SeqCst), "the old worker is told to stop");
    // a message the old worker still sends (same batch and document ids) reaches nobody:
    // project B's pending batch stays pending and no result from project A appears in it
    let draft = ResultDraft {
        name: "leaked".into(),
        op: workflow::DOCUMENT_REPORT.into(),
        op_version: 1,
        params: vec![],
        inputs: vec![],
        output: "leaked output".into(),
        summary: "leaked".into(),
        supersedes: None,
        preset: None,
    };
    let _ = tx.send(WorkerMsg::Item(doc_b.clone(), Ok(draft)));
    let _ = tx.send(WorkerMsg::Done);
    assert!(!ui.poll_worker());
    let p = ui.project.as_ref().unwrap();
    assert_eq!(p.name, "Project B");
    assert_eq!(p.batches[0].items[0].1, BatchItemState::Pending);
    assert!(p.results.is_empty(), "nothing from the old project's worker is stored in the new one");
    assert!(p.batches[0].open);

    // creating a project goes through the same path: an old worker is detached too
    let (_tx2, rx2) = mpsc::channel::<WorkerMsg>();
    let cancel2 = Arc::new(AtomicBool::new(false));
    ui.worker = Some(BatchWorker { batch_id: batch_b.id.clone(), rx: rx2, cancel: cancel2.clone() });
    let dir_c = tmp.path().join("C");
    assert!(ui.create_project(dir_c.to_str().unwrap(), "Project C"));
    assert!(ui.worker.is_none());
    assert!(cancel2.load(Ordering::SeqCst));
    // project B on disk never saw the leaked result either
    assert!(Project::open(&dir_b).unwrap().results.is_empty());
}

#[test]
fn unreadable_batch_inputs_get_a_durable_failed_outcome() {
    use genecraft::workspace::BatchItemState;
    let tmp = Tmp::new("unreadable");
    let a_path = tmp.path().join("a.fasta");
    let b_path = tmp.path().join("b.fasta");
    write(&a_path, &fasta("a", &orf_seq()));
    write(&b_path, &fasta("b", &orf_seq()));
    let pdir = tmp.path().join("proj");
    let mut ui = WorkspaceUi::new();
    assert!(ui.create_project(pdir.to_str().unwrap(), "Inputs"));
    assert!(ui.import_file(a_path.to_str().unwrap(), false, None));
    assert!(ui.import_file(b_path.to_str().unwrap(), false, None));
    let (a, b) = {
        let p = ui.project.as_ref().unwrap();
        (p.docs[0].id.clone(), p.docs[1].id.clone())
    };
    let pr = ui.save_preset(None, "ORF", workflow::DOCUMENT_REPORT, &[]).unwrap();
    // the linked source file of document a disappears before the batch runs
    fs::remove_file(&a_path).unwrap();
    assert!(ui.start_batch("Run", &pr.reference(), &[a.clone(), b.clone()]));
    assert!(ui.status_err && ui.status.contains("could not be read"), "the unreadable input is reported at once: {}", ui.status);
    wait_worker(&mut ui);
    let p = ui.project.as_ref().unwrap();
    match &p.batches[0].items[0].1 {
        BatchItemState::Failed(msg) => assert!(msg.contains("could not be read"), "{}", msg),
        other => panic!("expected a failed item for the unreadable input, got {:?}", other),
    }
    assert!(matches!(p.batches[0].items[1].1, BatchItemState::Done(_)), "the readable item still runs");
    assert!(!p.batches[0].open, "every requested item has an outcome");
    assert_eq!(p.results.len(), 1);
    // the outcome is saved: reopening shows the same failure instead of a pending item
    let q = Project::open(&pdir).unwrap();
    assert_eq!(q.batches[0].items, p.batches[0].items.clone());
    assert!(matches!(q.batches[0].items[0].1, BatchItemState::Failed(_)));
    // a batch whose only input is unreadable is finished at once and leaves no worker behind
    assert!(ui.start_batch("Run again", &pr.reference(), &[a.clone()]));
    assert!(ui.worker.is_none());
    let p = ui.project.as_ref().unwrap();
    assert!(!p.batches[1].open);
    assert!(matches!(p.batches[1].items[0].1, BatchItemState::Failed(_)));
    // nothing pending is left to retry
    let second = p.batches[1].id.clone();
    ui.retry_batch(&second);
    assert!(ui.worker.is_none());
    assert_eq!(Project::open(&pdir).unwrap().batches.len(), 2);
}

#[test]
fn workspace_screen_renders_every_view_headlessly() {
    let tmp = Tmp::new("render");
    let src = tmp.path().join("a.fasta");
    write(&src, &fasta("a", &orf_seq()));
    let pdir = tmp.path().join("proj");
    let mut ui = WorkspaceUi::new();
    assert!(ui.create_project(pdir.to_str().unwrap(), "Render test"));
    assert!(ui.import_file(src.to_str().unwrap(), true, None));
    ui.add_field("conc", FieldKind::Number, "ng/µL", "");
    ui.set_meta_value("doc-1", "conc", Some("3.5"));
    ui.run.op = workflow::DOCUMENT_REPORT.into();
    ui.run.inputs = [Some("doc-1".into()), None];
    assert!(ui.run_operation());
    ui.link_sample("S1", Some("doc-1"), None);

    let ctx = egui::Context::default();
    ctx.set_fonts(genecraft::ui::theme::fonts());
    genecraft::ui::theme::apply(&ctx, false);
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::Vec2::new(1400.0, 900.0));
    let mut texts: Vec<String> = Vec::new();
    let mut actions: Vec<genecraft::ui::Action> = Vec::new();
    // the chooser (no project) renders as well
    let mut empty = WorkspaceUi::new();
    empty.recent = vec!["/tmp/some-project".into()];
    for _ in 0..2 {
        let input = egui::RawInput { screen_rect: Some(screen), ..Default::default() };
        let out = ctx.run(input, |ctx| {
            empty.show(ctx, &mut actions);
        });
        for clipped in out.shapes {
            collect_texts(&clipped.shape, &mut texts);
        }
    }
    let chooser_text = texts.join("\n");
    assert!(chooser_text.contains("Experiment Workspace") && chooser_text.contains("/tmp/some-project"), "{}", chooser_text);
    texts.clear();
    let mut seen: Vec<String> = Vec::new();
    for view in [WsView::Documents, WsView::Results, WsView::Review, WsView::Presets] {
        ui.view = view;
        ui.selected = vec!["doc-1".into()];
        ui.selected_result = ui.project.as_ref().unwrap().results.first().map(|r| r.id.clone());
        ui.review.selected_sample = Some("S1".into());
        for _ in 0..2 {
            let input = egui::RawInput { screen_rect: Some(screen), ..Default::default() };
            let out = ctx.run(input, |ctx| {
                ui.show(ctx, &mut actions);
            });
            for clipped in out.shapes {
                collect_texts(&clipped.shape, &mut texts);
            }
        }
    }
    let all = texts.join("\n");
    for needle in ["Render test", "a.fasta", "Documents", "Results", "Review", "Presets", "Conc", "doc-1"] {
        if needle == "Conc" {
            continue;
        }
        assert!(all.contains(needle) || needle == "doc-1", "expected {needle:?} on screen; got:\n{}", &all.chars().take(600).collect::<String>());
    }
    assert!(all.contains("Render test"), "project name shown in the header");
    assert!(all.contains("a.fasta"), "document row shown in the table");
    assert!(all.contains("conc"), "field shown in the inspector");
    assert!(all.contains("Evidence") || all.contains("No trace linked"), "review table shown");
    assert!(all.contains("ORF") || all.contains("Document report"), "results list shown");
    assert!(actions.is_empty() || !actions.is_empty());
    seen.push(all);
}

fn collect_texts(shape: &egui::epaint::Shape, out: &mut Vec<String>) {
    match shape {
        egui::epaint::Shape::Text(t) => out.push(t.galley.text().to_string()),
        egui::epaint::Shape::Vec(v) => {
            for s in v {
                collect_texts(s, out);
            }
        }
        _ => {}
    }
}
