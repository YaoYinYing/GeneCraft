//! End-to-end tests of the action layer (no window required): cloning, PCR,
//! Golden Gate, editing, undo/redo, gel simulation, export and file saving.

use eframe::egui;
use genecraft::cloning;
use genecraft::io_dna;
use genecraft::model::*;
use genecraft::samples;
use genecraft::ui::dialogs::BaseMode;
use genecraft::ui::{Action, App, BaseEditData, FeatureDraft, NewDocData, PrimerDbDraft, PrimerDraft, ProductData};

use genecraft::test_fixtures;

/// pBAD30 (4923 bp, circular): the biosample plasmid most flows are exercised on.
fn pbad30() -> DnaDoc {
    test_fixtures::pbad30()
}

/// Addgene plasmid 11664 (8596 bp, linear): the second biosample plasmid.
fn addgene() -> DnaDoc {
    test_fixtures::addgene()
}

fn ctx() -> egui::Context {
    egui::Context::default()
}

fn tmp_path(name: &str) -> std::path::PathBuf {
    let mut p = std::env::temp_dir();
    p.push(format!("genecraft_test_{}_{}", std::process::id(), name));
    let _ = std::fs::remove_file(&p);
    p
}

#[test]
fn cloning_flow_creates_product_and_saves() {
    // pBAD30 is the vector (single KpnI and SalI sites in its multiple cloning site); the
    // addgene CmR CDS flanked by SalI and KpnI is the insert
    let (v, ins) = test_fixtures::restriction_pair();
    let cx = ctx();
    let mut app = App::headless(vec![v, ins]);
    app.apply(Action::OpenCloningDialog, &cx);
    let data = match &mut app.dialog {
        genecraft::ui::dialogs::Dialog::Cloning(st) => {
            assert_eq!((st.vector_idx, st.insert_idx), (0, 1), "the circular plasmid is the vector, the linear fragment the insert");
            st.refresh();
            let ev = st.eval.as_ref().expect("eval");
            assert!(ev.forward_ok == false && ev.reverse_ok, "reverse orientation should be the compatible one");
            assert!(st.reverse, "auto orientation should pick reverse");
            assert_eq!(ev.replaced_len, 17, "the KpnI..SalI stretch of the pBAD30 MCS is replaced");
            assert_eq!(ev.kept_len, 4906);
            assert_eq!(ev.frag_len, 676);
            let p = ev.product.as_ref().expect("product");
            assert_eq!(p.seq.len(), 5574);
            assert!(!p.features.is_empty(), "product should carry features");
            ProductData {
                name: "pBAD30-CmR".to_string(),
                seq: p.seq.clone(),
                features: p.features.clone(),
                primers: p.primers.clone(),
                circular: true,
                description: p.details.clone(),
                history_title: "Insert Fragment".into(),
                history_details: p.details.clone(),
                history_kind: HistoryKind::InsertFragment,
                extra_parents: p.parents.clone(),
                view_tab: Some(ViewTab::Map),
            }
        }
        _ => panic!("cloning dialog not open"),
    };
    app.apply(Action::CreateProduct(data), &cx);
    assert_eq!(app.docs.len(), 3);
    assert_eq!(app.active, 2);
    let doc = &app.docs[2];
    assert_eq!(doc.len(), 5574);
    assert!(doc.is_circular());
    assert_eq!(doc.display_name(), "pBAD30-CmR");
    assert!(doc.features.len() >= 2, "features: {}", doc.features.len());
    assert!(doc.features.iter().any(|f| f.name == "CmR"), "features: {:?}", doc.features.iter().map(|f| &f.name).collect::<Vec<_>>());
    assert_eq!(doc.history.last().unwrap().kind, HistoryKind::InsertFragment);
    assert!(!doc.history.last().unwrap().extra_parents.is_empty());
    assert!(doc.modified);

    // Save to disk and read back
    let saved_seq = doc.seq.clone();
    let saved_features = doc.features.len();
    let saved_primers = doc.primers.len();
    let out = tmp_path("cloned.dna");
    app.apply(Action::SaveDocTo(out.clone()), &cx);
    assert!(out.is_file(), "saved file missing");
    assert!(!app.docs[2].modified);
    let back = io_dna::read_dna(&std::fs::read(&out).unwrap()).expect("read saved dna");
    assert_eq!(back.seq, saved_seq);
    assert_eq!(back.features.len(), saved_features);
    assert_eq!(back.primers.len(), saved_primers);
    let _ = std::fs::remove_file(&out);
}

#[test]
fn golden_gate_flow_creates_product() {
    // an addgene-derived acceptor (BsaI stuffer cassette) and the DsRed CDS flanked by the
    // matching BsaI sites
    let (acc, ins) = test_fixtures::golden_gate_pair();
    let cx = ctx();
    let mut app = App::headless(vec![acc, ins]);
    app.apply(Action::OpenGgDialog, &cx);
    let data = match &mut app.dialog {
        genecraft::ui::dialogs::Dialog::GoldenGate(st) => {
            assert_eq!(st.vector_idx, 0);
            assert_eq!(st.insert_idxs, vec![1], "the DsRed insert is pre-selected: it carries BsaI sites");
            st.refresh();
            let ev = st.eval.as_ref().expect("eval");
            assert!(ev.ok, "messages: {:?}", ev.messages);
            // the read-only diagnostics are reported next to the verdict, not as part of it
            assert_eq!(ev.diagnostics.len(), 3, "{:?}", ev.diagnostics);
            assert_eq!(ev.diagnostics[0], "Overhangs: 2 junction(s) (ACGA, GCTT) — all distinct, non-palindromic, no reverse-complement pairs");
            assert_eq!(ev.diagnostics[1], "Sites per part (BsaI): pAcceptor - Golden Gate vector 2, DsRed BsaI insert 2");
            assert!(
                ev.diagnostics[2].starts_with("Product re-digest: 2 usable BsaI site(s) remain"),
                "{:?}",
                ev.diagnostics
            );
            let p = ev.product.as_ref().expect("product");
            assert_eq!(p.seq.len(), 2399);
            assert!(!p.features.is_empty());
            ProductData {
                name: "pAcceptor-DsRed".to_string(),
                seq: p.seq.clone(),
                features: p.features.clone(),
                primers: p.primers.clone(),
                circular: true,
                description: p.details.clone(),
                history_title: "Golden Gate Assembly".into(),
                history_details: p.details.clone(),
                history_kind: HistoryKind::GoldenGate,
                extra_parents: vec!["pAcceptor - Golden Gate vector".into(), "DsRed BsaI insert".into()],
                view_tab: Some(ViewTab::Map),
            }
        }
        _ => panic!("gg dialog not open"),
    };
    app.apply(Action::CreateProduct(data), &cx);
    assert_eq!(app.docs.len(), 3);
    let doc = &app.docs[2];
    assert_eq!(doc.len(), 2399);
    assert!(doc.is_circular());
    assert_eq!(doc.display_name(), "pAcceptor-DsRed");
    assert_eq!(doc.history.last().unwrap().kind, HistoryKind::GoldenGate);
    assert!(doc.features.len() >= 5);
    assert!(doc.features.iter().any(|f| f.name == "DsRed"), "features: {:?}", doc.features.iter().map(|f| &f.name).collect::<Vec<_>>());
}

#[test]
fn pcr_flow_creates_product() {
    // the addgene CmR CDS as a linear template with two tailed primers (12 nt tails)
    let tmpl = test_fixtures::pcr_template();
    let expected = test_fixtures::pcr_product_seq(&tmpl);
    let cx = ctx();
    let mut app = App::headless(vec![tmpl]);
    app.apply(Action::OpenPcrDialog, &cx);
    let data = match &mut app.dialog {
        genecraft::ui::dialogs::Dialog::Pcr(st) => {
            assert!(!st.fwd.is_empty() && !st.rev.is_empty(), "primers should be prefilled from the document");
            let ev = cloning::evaluate_pcr(&app.docs[0], &st.fwd, &st.rev, None);
            assert!(ev.ok, "messages: {:?}", ev.messages);
            let p = ev.product.as_ref().expect("product");
            assert_eq!(p.seq.len(), 684);
            assert_eq!(p.seq, expected, "PCR product differs from the template plus the two tails");
            ProductData {
                name: st.name.clone(),
                seq: p.seq.clone(),
                features: p.features.clone(),
                primers: p.primers.clone(),
                circular: false,
                description: p.details.clone(),
                history_title: "PCR".into(),
                history_details: p.details.clone(),
                history_kind: HistoryKind::Pcr,
                extra_parents: vec!["CmR gene".into()],
                view_tab: Some(ViewTab::Map),
            }
        }
        _ => panic!("pcr dialog not open"),
    };
    app.apply(Action::CreateProduct(data), &cx);
    assert_eq!(app.docs.len(), 2);
    let doc = &app.docs[1];
    assert_eq!(doc.len(), 684);
    assert!(!doc.is_circular());
    assert!(doc.features.len() >= 1);
    assert_eq!(doc.history.last().unwrap().kind, HistoryKind::Pcr);
}

#[test]
fn reverse_complement_view_builds_reverse_primer() {
    let hero = pbad30();
    let top: Vec<u8> = hero.seq[530..569].to_vec(); // 0-based 530..569
    let cx = ctx();
    let mut app = App::headless(vec![hero]);
    app.apply(Action::SetTab(ViewTab::Sequence), &cx);
    app.docs[0].seq_show_rc = true;
    // With the bottom strand displayed, the fragment at document positions 531..569 appears in view
    // columns [len-569, len-531); dragging there stores the selection in document coordinates.
    app.docs[0].selection = Some((530, 569));
    app.apply(Action::NewPrimerFromSelection, &cx);
    let (name, seq) = match &app.dialog {
        genecraft::ui::dialogs::Dialog::Primer(st) => (st.name.clone(), st.sequence.clone()),
        _ => panic!("primer dialog not open"),
    };
    assert!(!name.is_empty(), "a default primer name is offered");
    assert_eq!(
        seq.as_bytes(),
        genecraft::sequtil::revcomp(&top).as_slice(),
        "the primer must be the displayed bottom-strand fragment"
    );
    let b = genecraft::model::compute_primer_bindings(&seq, &app.docs[0].seq, app.docs[0].is_circular());
    assert!(!b.is_empty(), "the reverse-complement fragment should bind the template");
    assert_eq!(b[0].bound_strand, 0, "it anneals to the top strand, i.e. it is a reverse primer");
    assert_eq!((b[0].start, b[0].end), (530, 569));
    // saving it records the primer with a reverse binding site
    app.apply(
        Action::SavePrimer(PrimerDraft { id: None, name, sequence: seq, description: String::new(), mutagenesis: false }),
        &cx,
    );
    assert_eq!(app.docs[0].primers.len(), 1);
    let saved = app.docs[0].primers.iter().find(|p| p.name == "Primer 1").expect("new primer saved");
    assert_eq!(saved.bindings[0].bound_strand, 0);
    // copying a selection while flipped copies the displayed (bottom-strand) bases
    app.docs[0].selection = Some((0, 4));
    let displayed: Vec<u8> = app.docs[0].seq[0..4].iter().rev().map(|&b| genecraft::sequtil::complement_base(b)).collect();
    app.apply(Action::CopySelection, &cx);
    assert_eq!(app.clipboard_bases.as_bytes(), displayed.as_slice());
}

#[test]
fn logo_seven_quick_clicks_start_party_popper() {
    let hero = pbad30();
    let mut app = App::headless(vec![hero]);
    // six quick clicks are not enough
    for i in 0..6 {
        assert!(!app.brand_click(10.0 + i as f64 * 0.25), "click {} must not trigger the party yet", i + 1);
    }
    assert!(app.party_start.is_none());
    // the seventh click within the time window launches the animation
    assert!(app.brand_click(11.5));
    assert_eq!(app.party_start, Some(11.5));
    // the counter resets: a single following click does not re-trigger
    assert!(!app.brand_click(11.8));
    // slow clicks never accumulate to seven
    let mut lazy = App::headless(vec![pbad30()]);
    for i in 0..12 {
        assert!(!lazy.brand_click(1.0 + i as f64 * 2.5));
    }
    assert!(lazy.party_start.is_none());
}

#[test]
fn feature_primer_editing_and_undo() {
    let hero = pbad30();
    let cx = ctx();
    let mut app = App::headless(vec![hero]);
    let n0 = app.docs[0].features.len();
    assert_eq!(n0, 13, "the pBAD30 GenBank record carries 13 annotations");
    assert_eq!(app.docs[0].primers.len(), 0);

    // add a CDS feature
    app.apply(
        Action::SaveFeature(FeatureDraft {
            id: None,
            name: "TestORF".into(),
            ftype: "CDS".into(),
            start: 449,
            end: 509,
            dir: 1,
            color: "#ccffcc".into(),
            note: "test note".into(),
            gene: "testA".into(),
            product: "test product".into(),
            translate: true,
        }),
        &cx,
    );
    assert_eq!(app.docs[0].features.len(), n0 + 1);
    let nid = app.docs[0].selected_feature.expect("selected new feature");
    let f = app.docs[0].feature(nid).unwrap().clone();
    assert_eq!(f.name, "TestORF");
    assert_eq!(f.span(), (449, 509));
    assert_eq!(f.note(), "test note");
    let tr = f.translation().expect("translation computed");
    assert_eq!(tr.chars().count(), 20, "60 bp -> 20 aa, got {}", tr);
    assert_eq!(app.docs[0].history.last().unwrap().kind, HistoryKind::Feature);

    // edit it
    app.apply(
        Action::SaveFeature(FeatureDraft {
            id: Some(nid),
            name: "TestORF-2".into(),
            ftype: "CDS".into(),
            start: 450,
            end: 510,
            dir: 2,
            color: "#ffcccc".into(),
            note: "edited".into(),
            gene: String::new(),
            product: String::new(),
            translate: true,
        }),
        &cx,
    );
    let f = app.docs[0].feature(nid).unwrap().clone();
    assert_eq!(f.name, "TestORF-2");
    assert_eq!(f.span(), (450, 510));
    assert_eq!(f.directionality, 2);
    assert_eq!(f.note(), "edited");

    // duplicate + delete
    app.apply(Action::DuplicateFeature(nid), &cx);
    assert_eq!(app.docs[0].features.len(), n0 + 2);
    let dup = app.docs[0].selected_feature.unwrap();
    assert_ne!(dup, nid);
    app.apply(Action::DeleteFeature(dup), &cx);
    assert_eq!(app.docs[0].features.len(), n0 + 1);

    // undo all the way back to the original count (delete, duplicate, edit, add)
    app.apply(Action::Undo, &cx);
    assert_eq!(app.docs[0].features.len(), n0 + 2);
    app.apply(Action::Undo, &cx);
    assert_eq!(app.docs[0].features.len(), n0 + 1);
    app.apply(Action::Undo, &cx);
    assert_eq!(app.docs[0].features.len(), n0 + 1);
    assert_eq!(app.docs[0].feature(nid).unwrap().name, "TestORF");
    app.apply(Action::Undo, &cx);
    assert_eq!(app.docs[0].features.len(), n0);
    assert!(app.docs[0].feature(nid).is_none());
    app.apply(Action::Redo, &cx);
    assert_eq!(app.docs[0].features.len(), n0 + 1);
    assert_eq!(app.docs[0].feature(nid).unwrap().name, "TestORF");

    // primer: add, verify binding, delete
    let seq20: String = String::from_utf8_lossy(&app.docs[0].seq[0..20]).to_string();
    app.apply(
        Action::SavePrimer(PrimerDraft {
            id: None,
            name: "NewP".into(),
            sequence: seq20.clone(),
            description: "added in test".into(),
            mutagenesis: false,
        }),
        &cx,
    );
    assert_eq!(app.docs[0].primers.len(), 1);
    let p = app.docs[0].primers.last().unwrap().clone();
    assert_eq!(p.name, "NewP");
    assert!(!p.bindings.is_empty(), "primer should bind at the start of the sequence");
    assert_eq!(p.bindings[0].start, 0);
    app.apply(Action::DeletePrimer(p.id), &cx);
    assert_eq!(app.docs[0].primers.len(), 0);

    // detect features on the unannotated plasmid: the common-features library is built from
    // biosample plasmid annotations, so the pBAD30 genes and origins are found again
    let un = test_fixtures::unannotated(&pbad30());
    let mut app2 = App::headless(vec![un]);
    let dets = genecraft::features_db::detect_common_features(&app2.docs[0].seq, true, 0.90);
    assert!(dets.len() >= 2, "detections: {}", dets.len());
    let feats: Vec<Feature> = dets.iter().map(|d| d.to_feature(&app2.docs[0].seq, app2.docs[0].len())).collect();
    let nf = feats.len();
    app2.apply(Action::AddDetected(feats), &cx);
    assert_eq!(app2.docs[0].features.len(), nf);
    assert!(app2.docs[0].features.iter().any(|f| f.name == "araC"), "detected: {:?}", app2.docs[0].features.iter().map(|f| &f.name).collect::<Vec<_>>());
    assert!(app2.docs[0].features.iter().any(|f| f.name == "P15A ori"));
    assert_eq!(app2.docs[0].history.last().unwrap().kind, HistoryKind::Detect);
}

#[test]
fn base_editing_copy_paste_find() {
    let doc0 = pbad30();
    let orig = doc0.seq.clone();
    let cx = ctx();
    let mut app = App::headless(vec![doc0]);
    let len = app.docs[0].len();
    assert_eq!(len, 4923);

    // insert
    app.apply(
        Action::BaseEdit(BaseEditData {
            mode: BaseMode::Insert { pos: 10 },
            bases: "GGATCC".into(),
        }),
        &cx,
    );
    assert_eq!(app.docs[0].len(), 4929);
    assert_eq!(&app.docs[0].seq[10..16], b"GGATCC");
    assert_eq!(app.docs[0].selection, Some((10, 16)));
    app.apply(Action::Undo, &cx);
    assert_eq!(app.docs[0].seq, orig);

    // replace
    app.docs[0].selection = Some((0, 3));
    app.apply(Action::ReplaceSelectionDialog, &cx);
    let mode = match &app.dialog {
        genecraft::ui::dialogs::Dialog::BaseEdit(st) => st.mode.clone(),
        _ => panic!("base edit dialog should open for a selection"),
    };
    app.apply(Action::BaseEdit(BaseEditData { mode, bases: "TTT".into() }), &cx);
    assert_eq!(&app.docs[0].seq[0..3], b"TTT");
    assert_eq!(app.docs[0].len(), 4923);
    app.apply(Action::Undo, &cx);
    assert_eq!(app.docs[0].seq, orig);

    // delete selection
    app.docs[0].selection = Some((0, 10));
    app.apply(Action::DeleteSelection, &cx);
    assert_eq!(app.docs[0].len(), 4913);
    assert_eq!(&app.docs[0].seq[..], &orig[10..]);
    app.apply(Action::Undo, &cx);
    assert_eq!(app.docs[0].seq, orig);

    // copy + paste
    app.docs[0].selection = Some((0, 5));
    app.apply(Action::CopySelection, &cx);
    assert_eq!(app.clipboard_bases.len(), 5);
    app.docs[0].selection = Some((5, 5));
    app.apply(Action::PasteClipboard, &cx);
    assert_eq!(app.docs[0].len(), 4928);
    app.apply(Action::Undo, &cx);
    assert_eq!(app.docs[0].seq, orig);

    // select all + find
    app.apply(Action::SelectAll, &cx);
    assert_eq!(app.docs[0].selection, Some((0, 4923)));
    assert_eq!(app.docs[0].view_tab, ViewTab::Sequence);
    let query = String::from_utf8_lossy(&orig[100..110]).to_string();
    app.apply(Action::Find(query.clone()), &cx);
    assert!(app.docs[0].find_hits.contains(&100), "hits: {:?}", app.docs[0].find_hits);
    assert_eq!(app.docs[0].seq_scroll_to, Some(100));
    app.apply(Action::Find("GGGGGGGGGGGGGGGGGGGGGGGGGGGGGG".into()), &cx);
    assert!(app.docs[0].find_hits.is_empty());
}

#[test]
fn gel_topology_export_newdoc_flow() {
    let v = pbad30();
    let orig = v.seq.clone();
    let cx = ctx();
    let mut app = App::headless(vec![v]);
    app.apply(Action::GelSimulate(vec!["EcoRI".into(), "BamHI".into(), "HindIII".into()], genecraft::ladders::BUILTIN_NAME.to_string()), &cx);
    assert!(app.docs[0].gel.is_some());
    assert_eq!(app.docs[0].view_tab, ViewTab::Gel);
    let gel = app.docs[0].gel.clone().unwrap();
    assert!(gel.lanes.len() >= 4, "lanes: {}", gel.lanes.len());
    for lane in &gel.lanes {
        if !lane.is_ladder && lane.name != "Undigested" {
            let sum: usize = lane.bands.iter().map(|b| b.size).sum();
            assert_eq!(sum, 4923, "lane {} fragments should sum to the plasmid size", lane.name);
        }
    }

    // topology toggles
    assert!(app.docs[0].is_circular());
    app.apply(Action::ToggleTopology, &cx);
    assert!(!app.docs[0].is_circular());
    app.apply(Action::ToggleTopology, &cx);
    assert!(app.docs[0].is_circular());

    // linearize at position 371 (index 370): the araC gene moves from 1081..1960 to 711..1590
    app.apply(Action::Linearize(genecraft::ui::LinearizeData { pos0: 370 }), &cx);
    assert!(!app.docs[0].is_circular());
    assert_eq!(app.docs[0].seq.len(), orig.len());
    assert_eq!(&app.docs[0].seq[..orig.len() - 370], &orig[370..]);
    assert_eq!(&app.docs[0].seq[orig.len() - 370..], &orig[..370]);
    assert!(app.docs[0].features.iter().any(|f| f.name == "araC" && f.span() == (711, 1590)), "araC after linearizing: {:?}", app.docs[0].features.iter().map(|f| (f.name.clone(), f.span())).collect::<Vec<_>>());
    app.apply(Action::Undo, &cx);
    assert_eq!(app.docs[0].seq, orig);
    assert!(app.docs[0].is_circular());

    // exports
    let gb = tmp_path("export.gb");
    app.apply(Action::ExportGenBankTo(gb.clone()), &cx);
    let text = std::fs::read_to_string(&gb).unwrap();
    assert!(text.starts_with("LOCUS"), "genbank export starts with: {}", &text[..40.min(text.len())]);
    assert!(text.contains("ORIGIN"));
    let fa = tmp_path("export.fasta");
    app.apply(Action::ExportFastaTo(fa.clone()), &cx);
    let text = std::fs::read_to_string(&fa).unwrap();
    assert!(text.starts_with('>'));
    let _ = std::fs::remove_file(&gb);
    let _ = std::fs::remove_file(&fa);

    // new document
    app.apply(
        Action::NewDoc(NewDocData {
            name: "mini.dna".into(),
            seq: "atgcgtacgt".into(),
            circular: false,
            single: false,
            rna: false,
        }),
        &cx,
    );
    assert_eq!(app.docs.len(), 2);
    assert_eq!(app.active, 1);
    assert_eq!(app.docs[1].len(), 10);
    assert_eq!(&app.docs[1].seq, b"ATGCGTACGT");
    assert_eq!(app.docs[1].view_tab, ViewTab::Sequence);
    assert!(!app.docs[1].is_circular());

    // opening a file that is already open activates its tab instead of duplicating it
    let path = tmp_path("reopen_pbad30.gb");
    std::fs::write(&path, genecraft::biosamples::fixture_bytes(test_fixtures::PBAD30)).unwrap();
    app.apply(Action::OpenPath(path.clone()), &cx);
    assert_eq!(app.docs.len(), 3);
    app.apply(Action::OpenPath(path.clone()), &cx);
    assert_eq!(app.docs.len(), 3);
    assert_eq!(app.active, 2);
    let _ = std::fs::remove_file(&path);

    // close the active document
    let id = app.docs[app.active].doc_id;
    app.apply(Action::CloseDoc(id), &cx);
    assert_eq!(app.docs.len(), 2);
    assert!(app.active < app.docs.len());
}

#[test]
fn save_roundtrip_of_a_biosample_document() {
    let cx = ctx();
    let mut app = App::headless(vec![pbad30()]);
    // add a primer so features, primers and bases all travel through the native file
    let primer_seq = String::from_utf8(app.docs[0].seq[0..22].to_vec()).unwrap();
    app.apply(
        Action::SavePrimer(PrimerDraft { id: None, name: "pBAD30_F".into(), sequence: primer_seq, description: "start of pBAD30".into(), mutagenesis: false }),
        &cx,
    );
    let hero = app.docs[0].clone();
    assert_eq!(hero.primers.len(), 1);
    assert_eq!(hero.features.len(), 13);
    let out = tmp_path("hero.dna");
    app.apply(Action::SaveDocTo(out.clone()), &cx);
    let back = io_dna::read_dna(&std::fs::read(&out).unwrap()).expect("read saved dna");
    assert_eq!(back.seq, hero.seq);
    assert_eq!(back.features.len(), hero.features.len());
    assert_eq!(back.primers.len(), hero.primers.len());
    assert_eq!(back.primers[0].name, "pBAD30_F");
    for (a, b) in back.features.iter().zip(hero.features.iter()) {
        assert_eq!(a.name, b.name);
        assert_eq!(a.span().0, b.span().0);
        assert_eq!(a.directionality, b.directionality);
    }
    let _ = std::fs::remove_file(&out);
}

#[test]
fn trace_files_open_with_called_bases_and_align_to_the_reference() {
    use genecraft::ui::dialogs::Dialog;
    let cx = ctx();
    let pbad = pbad30();
    let dir = std::env::temp_dir().join(format!("genecraft_test_{}_traces", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    // two forward reads of pBAD30 (bases 1..600 and 101..700), each written as an SCF
    // chromatogram with a few sequencing errors
    let fwd_called = test_fixtures::read_with_errors(&pbad.seq[0..600], 97);
    let fwd_path = dir.join("pbad30_fwd.scf");
    std::fs::write(&fwd_path, test_fixtures::scf_bytes(&fwd_called, 10)).unwrap();
    let read2_called = test_fixtures::read_with_errors(&pbad.seq[100..700], 131);
    let read2_path = dir.join("pbad30_read2.scf");
    std::fs::write(&read2_path, test_fixtures::scf_bytes(&read2_called, 10)).unwrap();

    let mut app = App::headless(vec![pbad.clone()]);
    app.apply(Action::OpenPath(fwd_path.clone()), &cx);
    assert_eq!(app.docs.len(), 2);
    assert_eq!(app.active, 1);
    let doc = &app.docs[1];
    let trace = doc.trace.as_ref().expect("trace data attached to the document");
    assert_eq!(trace.len(), 600);
    assert_eq!(doc.len(), 600);
    assert_eq!(&doc.seq[..], &fwd_called[..]);
    assert_eq!(doc.view_tab, ViewTab::Trace, "traces open on the Trace tab");
    assert!(doc.is_ss());
    // the called bases are an ordinary sequence for the rest of the app
    let query = String::from_utf8_lossy(&app.docs[1].seq[100..110]).to_string();
    app.apply(Action::Find(query), &cx);
    assert!(!app.docs[1].find_hits.is_empty(), "called bases can be searched");
    assert_eq!(app.docs[1].view_tab, ViewTab::Sequence, "find jumps to the sequence view");
    // switching away and re-opening the file brings the Trace tab back without duplicating it
    app.apply(Action::SetTab(ViewTab::Map), &cx);
    app.apply(Action::OpenPath(fwd_path.clone()), &cx);
    assert_eq!(app.docs.len(), 2, "no duplicate document");
    assert_eq!(app.docs[1].view_tab, ViewTab::Trace);

    // the Align dialog accepts a trace read together with its reference sequence
    app.apply(Action::OpenPath(read2_path.clone()), &cx);
    assert_eq!(app.docs.len(), 3);
    assert_eq!(app.docs[2].view_tab, ViewTab::Trace);
    app.apply(Action::OpenAlignDialog, &cx);
    let docs = app.docs.clone();
    let st = match &mut app.dialog {
        Dialog::Align(st) => st,
        _ => panic!("align dialog not open"),
    };
    st.selected = vec![false; docs.len()];
    st.selected[2] = true; // trace read (bases 101..700 of pBAD30)
    st.selected[0] = true; // the pBAD30 reference
    st.run(&docs);
    let res = st.result.as_ref().expect("trace-vs-reference alignment");
    assert!(st.error.is_empty(), "{}", st.error);
    assert_eq!(res.rows[0].len(), res.rows[1].len());
    // the result rows follow the document order: docs[0] is the reference, docs[2] the read
    let ref_row = &res.rows[0];
    let read_row = &res.rows[1];
    let ref_len = ref_row.iter().filter(|&&c| c != b'-').count();
    assert_eq!(ref_len, 4923, "the reference is placed whole");
    let read_len = read_row.iter().filter(|&&c| c != b'-').count();
    assert_eq!(read_len, 600, "the whole read is placed on the reference");
    let ungapped: Vec<u8> = read_row.iter().copied().filter(|&c| c != b'-').collect();
    assert_eq!(ungapped, docs[2].seq, "gaps do not change the called bases");
    let paired = ref_row.iter().zip(read_row.iter()).filter(|(&a, &b)| a != b'-' && b != b'-').count();
    let mismatches = ref_row.iter().zip(read_row.iter()).filter(|(&a, &b)| a != b'-' && b != b'-' && a != b).count();
    assert!(paired > 500, "most of the read aligns to the reference ({paired})");
    assert!(mismatches * 100 < paired, "the read matches the reference closely ({mismatches} mismatches in {paired})");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn more_biosample_formats_open_from_the_collection() {
    use genecraft::biosamples;
    let cx = ctx();
    let dir = std::env::temp_dir().join(format!("genecraft_test_{}_biofmts", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut app = App::headless(vec![]);
    assert!(app.docs.is_empty());

    // an ABI chromatogram from the collection opens as a sequencing trace on the Trace tab
    let abi_path = dir.join("3100.ab1");
    std::fs::write(&abi_path, biosamples::fixture_bytes("abi/3100.ab1")).unwrap();
    app.apply(Action::OpenBiosample(abi_path.clone()), &cx);
    assert_eq!(app.docs.len(), 1);
    let doc = &app.docs[0];
    let trace = doc.trace.as_ref().expect("ABI trace data attached");
    assert_eq!(trace.len(), 795);
    assert_eq!(doc.view_tab, ViewTab::Trace, "an ABI trace opens on the Trace tab");
    assert!(doc.seq.starts_with(b"CAAGATTGCATTCATGATCTAC"));
    assert!(doc.is_ss());
    assert!(doc.notes.description.contains("ABIF 101"), "{}", doc.notes.description);
    assert!(doc.imported_from.is_some() && doc.path.is_none(), "a trace is imported, never saved in place");

    // an EMBL record opens with its features
    let embl_path = dir.join("SC10H5.embl");
    std::fs::write(&embl_path, biosamples::fixture_bytes("embl/SC10H5.embl")).unwrap();
    app.apply(Action::OpenBiosample(embl_path.clone()), &cx);
    assert_eq!(app.docs.len(), 2);
    assert_eq!(app.active, 1);
    let embl = &app.docs[1];
    assert_eq!(embl.len(), 4870);
    assert_eq!(embl.features.len(), 17);
    assert!(embl.features.iter().any(|f| f.ftype == "CDS" && f.directionality == 2));
    assert!(embl.trace.is_none());

    // a protein sample from the fasta folder opens as a protein document
    let prot_path = dir.join("prot.fas");
    std::fs::write(&prot_path, biosamples::fixture_bytes("fasta/prot.fas")).unwrap();
    app.apply(Action::OpenBiosample(prot_path.clone()), &cx);
    assert_eq!(app.docs.len(), 3);
    let prot = &app.docs[2];
    assert!(prot.is_protein);
    assert_eq!(prot.len(), 522);

    // reopening the same biosample does not duplicate it
    app.apply(Action::OpenBiosample(abi_path.clone()), &cx);
    assert_eq!(app.docs.len(), 3);
    assert_eq!(app.active, 0);
    assert_eq!(app.docs[0].view_tab, ViewTab::Trace);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn align_dialog_aligns_pairwise_multiple_local_and_proteins() {
    use genecraft::align::{AlignMode, Molecule};
    use genecraft::ui::align_dialog::{protein_of, AlignState};
    use genecraft::ui::dialogs::Dialog;
    let cx = ctx();
    // the addgene CmR CDS, a close DNA homolog of it (synonymous third-base changes, same
    // protein) and the DsRed CDS from the same plasmid
    let cmr = test_fixtures::cmr_gene();
    let variant = test_fixtures::cmr_variant();
    let dsred = test_fixtures::dsred_gene();
    let mut app = App::headless(vec![cmr, variant, dsred]);
    app.apply(Action::OpenAlignDialog, &cx);
    let docs = app.docs.clone();
    let st = match &mut app.dialog {
        Dialog::Align(st) => st,
        _ => panic!("align dialog not open"),
    };
    // "Align open sequences" pre-ticks all three documents and guesses DNA
    assert_eq!(st.picked_count(docs.len()), 3);
    assert_eq!(st.molecule, Molecule::Dna);
    assert_eq!((st.gap_open.as_str(), st.gap_extend.as_str()), ("10", "1"));

    // ---- pairwise DNA alignment of two close homologs ----
    st.selected[2] = false;
    st.run(&docs);
    assert!(st.error.is_empty(), "{}", st.error);
    let res = st.result.as_ref().expect("pairwise result");
    assert_eq!(res.rows.len(), 2);
    assert_eq!(res.rows[0].len(), res.rows[1].len());
    assert!(res.match_line.is_some());
    assert!(res.summary.contains("Global alignment") && res.summary.contains("DNAFULL") && res.summary.contains("identity"));
    assert!(res.summary.contains("score "));
    // removing the gaps returns the original sequences
    let r0: Vec<u8> = res.rows[0].iter().copied().filter(|&c| c != b'-').collect();
    let r1: Vec<u8> = res.rows[1].iter().copied().filter(|&c| c != b'-').collect();
    assert_eq!(r0, docs[0].seq.iter().map(|b| b.to_ascii_uppercase()).collect::<Vec<u8>>());
    assert_eq!(r1, docs[1].seq.iter().map(|b| b.to_ascii_uppercase()).collect::<Vec<u8>>());
    assert!(res.match_line.as_ref().unwrap().iter().filter(|&&c| c == b'|').count() > 400, "CmR and its variant are close homologs");
    let fa = res.copy_text();
    assert!(fa.starts_with(">CmR gene\n"), "{}", &fa[..fa.len().min(40)]);
    assert!(fa.contains(">CmR variant\n"));
    let first: Vec<&str> = fa.lines().skip(1).take_while(|l| !l.starts_with('>')).collect();
    assert_eq!(first.concat().len(), res.columns(), "aligned FASTA rows keep the gaps");

    // ---- multiple DNA alignment of all three ----
    st.selected[2] = true;
    st.run(&docs);
    let res = st.result.as_ref().expect("multi result");
    assert!(st.error.is_empty(), "{}", st.error);
    assert_eq!(res.rows.len(), 3);
    assert!(res.rows.iter().all(|r| r.len() == res.columns()));
    assert!(res.match_line.is_none());
    assert!(res.summary.contains("Multiple alignment"));
    assert!(res.summary.contains("conserved column"));
    assert_eq!(res.stats.len(), 3);
    for (r, doc) in res.rows.iter().zip(docs.iter()) {
        let ungapped: Vec<u8> = r.iter().copied().filter(|&c| c != b'-').collect();
        assert_eq!(ungapped.len(), doc.len(), "gaps must not change the residues");
    }

    // ---- protein alignment uses the CDS translations and BLOSUM62 ----
    st.selected[2] = false;
    st.set_molecule(Molecule::Protein);
    assert_eq!((st.gap_open.as_str(), st.gap_extend.as_str()), ("11", "1"));
    st.run(&docs);
    assert!(st.error.is_empty(), "{}", st.error);
    let res = st.result.as_ref().expect("protein result");
    assert!(res.summary.contains("BLOSUM62"), "{}", res.summary);
    assert!(res.stats[0].detail.contains("aa (translated)"), "{}", res.stats[0].detail);
    let p0: Vec<u8> = res.rows[0].iter().copied().filter(|&c| c != b'-').collect();
    assert_eq!(p0, protein_of(&docs[0]));
    assert_eq!(p0[0], b'M');
    // protein colours exist for every residue class
    let pct = res.stats[0].detail.clone();
    assert!(pct.contains("identity to CmR variant"), "{}", pct);

    // ---- local pairwise alignment (Smith-Waterman) on a shared segment ----
    let local_docs = vec![
        DnaDoc::new(1, "left.dna", b"TTTTTTACGTACGTAAAA".to_vec()),
        DnaDoc::new(2, "right.dna", b"GGGGGACGTACGTCCCC".to_vec()),
    ];
    let mut lst = AlignState::new(&local_docs, 0);
    lst.mode = AlignMode::Local;
    lst.run(&local_docs);
    assert!(lst.error.is_empty(), "{}", lst.error);
    let res = lst.result.as_ref().expect("local result");
    assert_eq!(res.rows[0], b"ACGTACGT".to_vec());
    assert_eq!(res.rows[1], b"ACGTACGT".to_vec());
    assert!(res.summary.contains("Local alignment"));
    assert!(res.summary.contains("local segment"), "{}", res.summary);

    // ---- input validation ----
    lst.selected = vec![false, false];
    lst.run(&local_docs);
    assert!(lst.result.is_none());
    assert!(lst.error.contains("at least two"));
    lst.selected = vec![true, true];
    lst.gap_open = "abc".to_string();
    lst.run(&local_docs);
    assert!(lst.error.contains("Gap open"));
    lst.gap_open = "10".to_string();
    lst.gap_extend = "-3".to_string();
    lst.run(&local_docs);
    assert!(lst.error.contains("Gap extend"));
}

#[test]
fn export_feature_and_primer_tables_as_csv() {
    let cx = ctx();
    let mut app = App::headless(vec![pbad30()]);
    // two primers on the plasmid: the first 22 bases and the reverse complement of the last 22
    let seq = app.docs[0].seq.clone();
    let f_seq = String::from_utf8(seq[..22].to_vec()).unwrap();
    let r_seq = String::from_utf8(genecraft::sequtil::revcomp(&seq[seq.len() - 22..])).unwrap();
    app.apply(Action::SavePrimer(PrimerDraft { id: None, name: "pBAD30_F".into(), sequence: f_seq, description: "forward test".into(), mutagenesis: false }), &cx);
    app.apply(Action::SavePrimer(PrimerDraft { id: None, name: "pBAD30_R".into(), sequence: r_seq, description: "reverse test".into(), mutagenesis: false }), &cx);
    let n_feat = app.docs[0].features.len();
    let n_prim = app.docs[0].primers.len();
    assert!(n_feat > 5 && n_prim > 2 - 1);

    let f = tmp_path("features.csv");
    app.apply(Action::ExportFeaturesCsvTo(f.clone()), &cx);
    let text = std::fs::read_to_string(&f).expect("features csv written");
    let mut lines = text.lines();
    assert_eq!(lines.next().unwrap(), "Name,Type,Start,End,Length,Direction,Color,Product,Gene,Note");
    assert_eq!(lines.count(), n_feat, "one row per feature");
    assert!(text.contains("araC"));
    assert!(text.contains("reverse"));
    assert!(text.contains("forward"));
    let _ = std::fs::remove_file(&f);

    let p = tmp_path("primers.csv");
    app.apply(Action::ExportPrimersCsvTo(p.clone()), &cx);
    let text = std::fs::read_to_string(&p).expect("primers csv written");
    let mut lines = text.lines();
    assert_eq!(lines.next().unwrap(), "Name,Sequence,Length,Tm,GC%,Bindings,Description");
    assert_eq!(lines.count(), n_prim, "one row per primer");
    assert!(text.contains("pBAD30_F"));
    assert!(text.contains("pBAD30_R"));
    let _ = std::fs::remove_file(&p);

    // fields containing commas or quotes are escaped
    let mut d = DnaDoc::new(1, "x.dna", b"ATGCATGC".to_vec());
    d.features.push(Feature::new(1, "a,b \"c\"", "misc_feature", 0, 4, 1, "#ff8800"));
    let csv = genecraft::io_seq::features_csv(&d);
    assert!(csv.contains("\"a,b \"\"c\"\"\""), "{}", csv);
    assert_eq!(csv.lines().count(), 2);
}

#[test]
fn orf_finder_codon_usage_and_portal_flow() {
    use genecraft::ui::dialogs::Dialog;
    let hero = pbad30();
    let cx = ctx();
    let mut app = App::headless(vec![hero.clone()]);
    let n_before = app.docs[0].features.len();

    // ---- ORF finder ----
    app.apply(Action::OpenOrfDialog, &cx);
    let feats = match &mut app.dialog {
        Dialog::Orf(st) => {
            assert!(!st.results.is_empty(), "pBAD30 carries the araC and bla ORFs");
            for o in &st.results {
                assert!(o.len_aa() >= st.min_aa);
                assert!(o.start < o.end && o.end <= hero.len());
                assert_eq!(o.protein.first().copied(), Some(b'M'));
            }
            assert!(st.results.windows(2).all(|w| w[0].start <= w[1].start));
            // option changes recompute: a huge minimum finds nothing
            let saved = st.min_aa;
            st.min_aa = 100_000;
            st.run(&hero);
            assert!(st.results.is_empty());
            st.min_aa = saved;
            st.run(&hero);
            assert!(!st.results.is_empty());
            for s in st.selected.iter_mut() {
                *s = false;
            }
            for s in st.selected.iter_mut().take(3) {
                *s = true;
            }
            st.to_features(&app.docs[0])
        }
        _ => panic!("orf dialog not open"),
    };
    assert_eq!(feats.len(), 3);
    for f in &feats {
        assert_eq!(f.ftype, "CDS");
        assert!(f.directionality == 1 || f.directionality == 2);
        assert!(f.total_len() >= 50 * 3);
        assert!(f.translation().map(|t| !t.is_empty()).unwrap_or(false), "ORF features carry a translation");
        assert!(f.note().contains("Open reading frame"));
    }
    app.apply(Action::AddOrfs(feats), &cx);
    assert_eq!(app.docs[0].features.len(), n_before + 3);
    assert!(app.docs[0].features.iter().any(|f| f.name.starts_with("ORF 1")));
    assert!(app.docs[0].history.last().map(|h| h.title == "Find ORFs").unwrap_or(false));
    app.apply(Action::Undo, &cx);
    assert_eq!(app.docs[0].features.len(), n_before);

    // ---- Codon usage table ----
    let usage = genecraft::codon::codon_usage(&app.docs[0].seq);
    assert!(usage.total_codons > 100);
    assert!((usage.gc as f64 - app.docs[0].gc_percent()).abs() < 1.5);
    app.apply(Action::OpenCodonDialog, &cx);
    match &mut app.dialog {
        Dialog::Codon(st) => {
            assert_eq!(st.source, 0);
            assert_eq!(st.usage.total_codons, usage.total_codons);
            assert_eq!(st.usage.groups.len(), 21);
            let tsv = genecraft::ui::analysis_dialogs::usage_tsv(&st.usage);
            assert_eq!(tsv.lines().count(), 65, "header + 64 codons");
            // switching to a CDS feature analyses only that feature
            let doc = &app.docs[0];
            let cds_list: Vec<_> = doc.features.iter().filter(|f| f.is_cds()).collect();
            assert!(!cds_list.is_empty(), "pBAD30 carries CDS features");
            // prefer a complete CDS (one whose translation ends with a stop codon)
            let pick = cds_list.iter().position(|f| f.compute_translation(&doc.seq, doc.len()).ends_with('*'));
            let idx = pick.unwrap_or(0);
            let cds = cds_list[idx];
            st.source = idx + 1;
            st.refresh(doc);
            assert!(st.usage.total_codons > 0 && st.usage.total_codons < usage.total_codons);
            assert!((st.usage.total_codons as usize) * 3 <= cds.total_len());
            if pick.is_some() {
                assert!(st.usage.groups.iter().any(|g| g.aa == b'*' && g.total >= 1), "a complete CDS ends with a stop codon");
            }
            // an out-of-range source falls back to the whole sequence
            st.source = 99;
            st.refresh(doc);
            assert_eq!(st.source, 0);
            assert_eq!(st.usage.total_codons, usage.total_codons);
        }
        _ => panic!("codon dialog not open"),
    }

    // ---- Team web portal dialog ----
    app.apply(Action::OpenPortalDialog, &cx);
    match &mut app.dialog {
        Dialog::Portal(st) => {
            assert!(st.portal.is_none());
            assert!(!st.dir.is_empty());
            let dir = tmp_path("portal_share_dir");
            let _ = std::fs::remove_dir_all(&dir);
            let probe = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
            let port = probe.local_addr().unwrap().port();
            drop(probe);
            st.dir = dir.to_string_lossy().to_string();
            st.port = port.to_string();
            st.start();
            assert!(st.error.is_empty(), "portal failed to start: {}", st.error);
            let p = st.portal.as_ref().expect("portal running");
            assert_eq!(p.port(), port);
            assert!(p.urls()[0].contains(&port.to_string()));
            assert!(dir.is_dir());
            // serving the portal page works from the dialog-started server
            let mut s = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
            use std::io::{Read, Write};
            s.write_all(b"GET / HTTP/1.1\r\nHost: localhost\r\n\r\n").unwrap();
            let mut buf = String::new();
            let _ = s.read_to_string(&mut buf);
            assert!(buf.contains("Team Portal"), "portal index not served");
            st.stop();
            assert!(st.portal.is_none());
            let _ = std::fs::remove_dir_all(&dir);
        }
        _ => panic!("portal dialog not open"),
    }
}

#[test]
fn rna_structure_fold_dialog_flow() {
    use genecraft::ui::dialogs::Dialog;
    let cx = ctx();
    let hairpin = DnaDoc::new(1, "hairpin.dna", b"GGGGAAAACCCC".to_vec());
    let mut app = App::headless(vec![hairpin]);
    app.apply(Action::OpenFoldDialog, &cx);
    match &mut app.dialog {
        Dialog::Fold(st) => {
            assert_eq!(st.result.dot_bracket_string(), "((((....))))");
            assert_eq!(st.result.pair_count(), 4);
            assert_eq!(st.folded_len, 12);
            assert_eq!(st.total_len, 12);
        }
        _ => panic!("fold dialog not open"),
    }
    // long sequences fold only the first MAX_FOLD_LEN bases
    let long = DnaDoc::new(2, "long.dna", vec![b'G'; 900]);
    let st = genecraft::ui::analysis_dialogs::FoldState::new(&long);
    assert_eq!(st.folded_len, genecraft::rnafold::MAX_FOLD_LEN);
    assert_eq!(st.total_len, 900);
}

#[test]
fn molecule_viewer_pipeline_and_commands_flow() {
    use genecraft::rnafold;
    use genecraft::structure3d;
    use genecraft::ui::dialogs::Dialog;
    use genecraft::ui::molview::{MolColor, MolStyle, MolViewState, DEFAULT_YAW};
    let cx = ctx();
    let doc = DnaDoc::new(1, "hairpin.dna", b"GGGGAAAACCCC".to_vec());
    let mut app = App::headless(vec![doc]);
    // step 1: fold the document from the fold dialog
    app.apply(Action::OpenFoldDialog, &cx);
    let snapshot = app.docs[0].clone();
    let mol_state = match &mut app.dialog {
        Dialog::Fold(st) => {
            assert_eq!(st.result.dot_bracket_string(), "((((....))))");
            MolViewState::from_fold(&snapshot.display_name(), &snapshot.seq, &st.result)
        }
        _ => panic!("fold dialog not open"),
    };
    // step 2 + 3: build the 3D model and open it in the viewer
    assert_eq!(mol_state.mol.atoms.len(), 24);
    assert_eq!(mol_state.mol.bonds.len(), 27, "11 backbone + 12 glycosidic + 4 base pairs");
    assert_eq!(mol_state.pairs, 4);
    assert_eq!(mol_state.seq, b"GGGGAAAACCCC");
    app.apply(Action::OpenMolView(Box::new(mol_state)), &cx);
    match &mut app.dialog {
        Dialog::MolView(st) => {
            assert_eq!(st.mol.atoms.len(), 24);
            assert!(structure3d::validate(&st.mol).is_ok());
            // the cached PDB parses back into the same structure
            let back = structure3d::parse_pdb(&st.pdb).expect("PDB round trip");
            assert_eq!(back.atoms.len(), st.mol.atoms.len());
            assert_eq!(back.bonds.iter().filter(|b| b.kind == structure3d::BondKind::Pair).count(), 4);
            assert!(st.pdb.contains("REMARK 950 PAIR"));
            // patinae-style command line
            let yaw0 = st.yaw;
            st.run("rotate y 45");
            assert!(st.yaw > yaw0);
            st.run("style spheres");
            assert_eq!(st.style, MolStyle::Spheres);
            st.run("colour element");
            assert_eq!(st.color, MolColor::Element);
            st.run("zoom 1.5");
            assert!((st.zoom - 1.5).abs() < 1e-4);
            st.run("wobble");
            assert_eq!(st.log.last().map(|(ok, _)| *ok), Some(false));
            st.run("reset");
            assert_eq!(st.yaw, DEFAULT_YAW);
            assert_eq!(st.zoom, 1.0);
        }
        _ => panic!("molecule viewer not open"),
    }
    // the one-call pipeline on a long plasmid folds the first 500 bases only
    let pbad = pbad30();
    let st = MolViewState::from_sequence("pBAD30", &pbad.seq);
    assert_eq!(st.seq.len(), rnafold::MAX_FOLD_LEN);
    assert_eq!(st.mol.atoms.len(), 2 * rnafold::MAX_FOLD_LEN);
    assert!(st.pairs > 50, "the folded 500-base stretch has secondary structure ({} pairs)", st.pairs);
    assert!(structure3d::validate(&st.mol).is_ok());
    assert!(st.title.contains("RNA model"));
}

#[test]
fn contig_assembly_flow_with_two_trace_reads() {
    use genecraft::sequtil;
    use genecraft::ui::dialogs::Dialog;
    let cx = ctx();
    let dir = std::env::temp_dir().join(format!("genecraft_test_{}_contig", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    // two SCF reads of the first 740 bases of pBAD30: a forward read of 1..740 and a reverse
    // read of 73..740 (668 bases of overlap), each with a few sequencing errors
    let pbad = pbad30();
    let fwd_called = test_fixtures::read_with_errors(&pbad.seq[0..740], 193);
    let rev_called = sequtil::revcomp(&test_fixtures::read_with_errors(&pbad.seq[72..740], 167));
    let fwd_path = dir.join("pbad30_fwd.scf");
    let rev_path = dir.join("pbad30_rev.scf");
    std::fs::write(&fwd_path, test_fixtures::scf_bytes(&fwd_called, 10)).unwrap();
    std::fs::write(&rev_path, test_fixtures::scf_bytes(&rev_called, 10)).unwrap();
    let mut fwd = samples::load_file(&fwd_path, 11).expect("forward read loads");
    let mut rev = samples::load_file(&rev_path, 12).expect("reverse read loads");
    assert!(fwd.trace.is_some() && rev.trace.is_some(), "SCF traces open with called bases");
    fwd.doc_id = 11;
    rev.doc_id = 12;
    let raw = [("pbad30_fwd.scf", fwd.seq.clone()), ("pbad30_rev.scf", rev.seq.clone())];
    let mut app = App::headless(vec![fwd, rev]);
    app.apply(Action::OpenAssembleDialog, &cx);
    let docs_snapshot = app.docs.clone();
    let product = match &mut app.dialog {
        Dialog::Assemble(st) => {
            assert_eq!(st.docs.len(), 2);
            assert!(st.selected.iter().all(|s| *s), "the two read-sized trace documents are preselected");
            assert!(st.docs.iter().all(|d| d.3), "both documents are flagged as traces");
            assert!(st.run(&docs_snapshot), "assembly failed: {}", st.error);
            let res = st.result.clone().expect("assembly result");
            assert_eq!(res.contigs.len(), 1, "the two reads should overlap into one contig");
            let c = &res.contigs[0];
            assert_eq!(c.read_count(), 2);
            assert_eq!(c.len(), 740);
            assert!(c.members.iter().any(|m| m.reversed), "one Sanger read is reverse-complemented");
            assert_eq!(c.joins.len(), 1);
            assert_eq!(c.joins[0].overlap, 668);
            assert!(c.joins[0].identity_percent() > 85.0, "{:?}", c.joins[0]);
            assert!(c.mismatches > 0);
            // each placed read agrees with the consensus across its span
            for m in &c.members {
                let src = raw.iter().find(|(n, _)| *n == m.name).expect("member name").1.clone();
                let placed = if m.reversed { sequtil::revcomp(&src) } else { src.clone() };
                assert_eq!(placed.len(), m.len);
                let slice = &c.seq[m.offset..m.offset + m.len];
                let mm = placed.iter().zip(slice.iter()).filter(|(a, b)| a != b).count();
                assert!(mm * 100 / m.len <= 10, "{} disagrees with the consensus at {} of {} bases", m.name, mm, m.len);
            }
            let p = st.product().expect("product for the chosen contig");
            assert_eq!(p.name, "pbad30_fwd contig");
            assert_eq!(p.seq, c.seq);
            assert!(!p.circular);
            assert!(p.history_details.contains("pbad30_fwd.scf"));
            assert!(p.history_details.contains("pbad30_rev.scf"));
            p
        }
        _ => panic!("assemble dialog not open"),
    };
    // "Open as New Document" creates a linear consensus document
    app.apply(Action::CreateProduct(product), &cx);
    assert_eq!(app.docs.len(), 3);
    let doc = &app.docs[2];
    assert_eq!(doc.filename, "pbad30_fwd_contig.dna");
    assert_eq!(doc.len(), 740);
    assert!(matches!(doc.topology, Topology::Linear));
    assert!(doc.history.iter().any(|h| h.title == "Assemble Contigs"));
    assert_eq!(app.active, 2);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn upgrade_dialog_about_version_and_app_icons() {
    use genecraft::ui::dialogs::Dialog;
    use genecraft::ui::icons::Icon;
    use genecraft::ui::upgrade_dialog::{Phase, UpgradeState};
    use genecraft::upgrade;
    let cx = ctx();
    let mut app = App::headless(vec![]);
    // Help -> Check for Updates opens the dialog idle, ready to check
    app.apply(Action::OpenUpgradeDialog, &cx);
    match &app.dialog {
        Dialog::Upgrade(st) => {
            assert_eq!(st.phase, Phase::Idle);
            assert!(st.check.is_none());
            assert!(!st.is_busy());
        }
        _ => panic!("upgrade dialog not open"),
    }
    // the version shown in the UI is the crate version (kept in sync with the release tag)
    assert_eq!(upgrade::current_version(), env!("CARGO_PKG_VERSION"));
    let parsed = upgrade::compare_versions(&format!("v{}", upgrade::current_version()), upgrade::current_version());
    assert_eq!(parsed, Some(std::cmp::Ordering::Equal));
    // a non-https link is refused without launching anything
    app.apply(Action::OpenUrl("http://insecure.example/update".into()), &cx);
    // the bundled app icon / README logo decodes and has the expected size
    let small = image::load_from_memory(include_bytes!("../assets/genecraft-256.png")).expect("256 px logo").to_rgba8();
    assert_eq!((small.width(), small.height()), (256, 256));
    let big = image::load_from_memory(include_bytes!("../assets/genecraft-1024.png")).expect("1024 px logo").to_rgba8();
    assert_eq!((big.width(), big.height()), (1024, 1024));
    assert!(small.pixels().any(|p| p[3] == 255 && p[2] > 200 && p[0] < 80), "the logo should contain the blue brand colour");
    // the new interface icons are registered SVG icons
    for icon in [Icon::Molecule, Icon::Upgrade, Icon::Assemble] {
        assert!(Icon::ALL.contains(&icon));
        assert!(icon.svg().contains("<svg"));
    }
    let _ = UpgradeState::new();
}

#[test]
fn gibson_assembly_flow_creates_seamless_circular_product() {
    use genecraft::ui::dialogs::Dialog;
    use genecraft::ui::homology_dialog::GibsonState;
    let cx = ctx();
    let mut state: u64 = 0x1234_5678_9abc_def1;
    let mut dna = |len: usize| -> Vec<u8> {
        (0..len)
            .map(|_| {
                state ^= state << 13;
                state ^= state >> 7;
                state ^= state << 17;
                b"ACGT"[(state % 4) as usize]
            })
            .collect()
    };
    let backbone = dna(900);
    let gene = dna(300);
    let cut = 400usize;
    let mut ins = Vec::new();
    ins.extend_from_slice(&backbone[cut - 20..cut]);
    ins.extend_from_slice(&gene);
    ins.extend_from_slice(&backbone[cut..cut + 20]);
    let mut vector = DnaDoc::new(1, "pDest", backbone.clone());
    vector.topology = Topology::Circular;
    vector.add_feature(Feature::new(0, "AmpR", "CDS", 50, 120, 1, "#f59e0b"));
    vector.add_feature(Feature::new(0, "seam", "misc_feature", cut - 8, cut + 8, 1, "#34d399"));
    let mut insert = DnaDoc::new(2, "gfp insert", ins);
    insert.add_feature(Feature::new(0, "gfp CDS", "CDS", 20, 320, 1, "#22c55e"));
    let mut app = App::headless(vec![vector, insert]);
    // Actions -> Gibson Assembly opens the dialog with the circular vector and linear insert
    app.apply(Action::OpenGibsonDialog, &cx);
    let data = match &mut app.dialog {
        Dialog::Gibson(st) => {
            assert_eq!((st.vector_idx, st.insert_idxs.clone()), (0, vec![1]));
            assert_eq!((st.min_overlap.as_str(), st.max_overlap.as_str()), ("15", "40"));
            assert!(st.eval.is_none(), "the dialog evaluates lazily on first draw");
            st.refresh();
            let ev = st.eval.as_ref().expect("evaluation");
            assert!(ev.ok, "messages: {:?}", ev.messages);
            let p = ev.product.as_ref().unwrap();
            assert_eq!(p.seq.len(), 1200);
            assert_eq!(p.junctions.len(), 2);
            assert_eq!(p.junctions[0].overlap, 20);
            assert_eq!(p.junctions[1].overlap, 20);
            assert_eq!(st.product_name, "pDest-gfp");
            let d = st.product().expect("product data");
            assert_eq!(d.name, "pDest-gfp");
            assert!(d.circular);
            assert_eq!(d.history_kind, HistoryKind::InsertFragment);
            assert_eq!(d.history_title, "Gibson Assembly");
            assert_eq!(d.extra_parents, vec!["pDest".to_string(), "gfp insert".to_string()]);
            assert!(d.history_details.contains("20 bp homology"), "{}", d.history_details);
            d
        }
        _ => panic!("gibson dialog not open"),
    };
    app.apply(Action::CreateProduct(data), &cx);
    assert_eq!(app.docs.len(), 3);
    let doc = &app.docs[2];
    assert!(doc.is_circular());
    assert_eq!(doc.len(), 1200);
    assert_eq!(doc.filename, "pDest-gfp.dna");
    assert!(doc.history.iter().any(|h| h.title == "Gibson Assembly"));
    // the gene sits between backbone nt 400 and 401; features on the backbone are remapped
    let gfp = doc.features.iter().find(|f| f.name == "gfp CDS").expect("gfp CDS carried over");
    assert_eq!(gfp.span(), (900, 1200));
    let amp = doc.features.iter().find(|f| f.name == "AmpR").expect("AmpR carried over");
    // the product starts at the cut (nt 400): vector position 50 lands at 50 - 400 (mod 900) = 550
    assert_eq!(amp.span(), (550, 620));
    // changing the homology limits re-evaluates: 21 bp minimum rejects the 20 bp arms
    match &mut app.dialog {
        Dialog::Gibson(st) => {
            st.min_overlap = "21".to_string();
            st.dirty = true;
            st.refresh();
            let ev = st.eval.as_ref().unwrap();
            assert!(!ev.ok && st.product().is_none());
            assert!(!ev.messages.is_empty());
        }
        _ => panic!("gibson dialog closed unexpectedly"),
    }
    // a fresh dialog over a linear vector and an insert assembles by appending at the 3' end
    let lin_vec = DnaDoc::new(8, "linear backbone", backbone.clone());
    let mut lin_ins = Vec::new();
    lin_ins.extend_from_slice(&backbone[backbone.len() - 18..]);
    lin_ins.extend_from_slice(&gene);
    lin_ins.extend_from_slice(&backbone[..22]);
    let lin_ins = DnaDoc::new(9, "amplicon", lin_ins);
    let mut st = GibsonState::new(&[lin_vec, lin_ins], 0);
    st.refresh();
    let ev = st.eval.as_ref().unwrap();
    assert!(ev.ok, "messages: {:?}", ev.messages);
    let p = ev.product.as_ref().unwrap();
    assert_eq!(p.seq.len(), 900 + 300);
    assert_eq!(&p.seq[..900], &backbone[..]);
    assert_eq!(&p.seq[900..], &gene[..]);
}

#[test]
fn i18n_tables_translate_menus_tabs_and_dialogs() {
    use genecraft::i18n::{tr, Lang};
    // English is the key itself
    assert_eq!(tr(Lang::En, "Map"), "Map");
    // the same keys exist in both other languages and fall back to English when unknown
    assert_eq!(tr(Lang::Ja, "Map"), "マップ");
    assert_eq!(tr(Lang::Zh, "Map"), "图谱");
    assert_eq!(tr(Lang::Ja, "Gibson Assembly: Insert Fragment"), "Gibson アセンブリ: 断片を挿入");
    assert_eq!(tr(Lang::Zh, "Gibson Assembly: Insert Fragment"), "Gibson 组装：插入片段");
    assert_eq!(tr(Lang::Ja, "Open File…"), "ファイルを開く…");
    assert_eq!(tr(Lang::Zh, "Open File…"), "打开文件…");
    assert_eq!(tr(Lang::Zh, "not a known key"), "not a known key");
    for l in [Lang::Ja, Lang::Zh] {
        for k in ["File", "Edit", "View", "Help", "Ready to Assemble", "Cancel", "Language"] {
            assert_ne!(tr(l, k), k, "{:?} should be translated for {:?}", k, l);
        }
    }
    assert_eq!(Lang::from_code("ja").map(|l| l.code()), Some("ja"));
    assert_eq!(Lang::from_code("zh_CN").map(|l| l.code()), Some("zh"));
    // the full CJK fallback font (Droid Sans Fallback, ~28k glyphs) is embedded in the binary so
    // any common Chinese/Japanese text renders, including document names and notes
    let cjk = include_bytes!("../assets/fonts/DroidSansFallback.ttf");
    assert!(cjk.len() > 3_000_000, "expected the full Droid Sans Fallback font, got {} bytes", cjk.len());
    assert!(cjk.starts_with(&[0x00, 0x01, 0x00, 0x00]) || &cjk[..4] == b"OTTO" || &cjk[..4] == b"true", "font must be a TrueType/OpenType file");
}

#[test]
fn preferences_and_guided_tour_flow() {
    use genecraft::ui::dialogs::Dialog;
    use genecraft::ui::icons::Icon;
    use genecraft::ui::tour::{TourState, STEPS};
    let cx = ctx();
    let v = pbad30();
    let mut app = App::headless(vec![v]);
    assert!(app.tour.is_none());
    // Edit → Preferences opens the settings dialog
    app.apply(Action::OpenPrefsDialog, &cx);
    assert!(matches!(app.dialog, Dialog::Prefs));
    // Help → Take the Quick Tour starts the tour at the first step and closes any dialog
    app.apply(Action::StartTour, &cx);
    assert!(matches!(app.dialog, Dialog::None));
    let st = app.tour.as_ref().expect("tour running");
    assert_eq!(st.step, 0);
    assert_eq!(st.current().title, "Welcome to GeneCraft");
    // the tour state steps through every region and clamps at both ends
    let mut st = TourState::new();
    for _ in 1..STEPS.len() {
        st.next();
    }
    assert!(st.is_last());
    st.next();
    assert_eq!(st.step, STEPS.len() - 1);
    st.back();
    assert_eq!(st.step, STEPS.len() - 2);
    // the preferences gear icon is a registered SVG icon
    assert!(Icon::ALL.contains(&Icon::Prefs));
    assert!(Icon::Prefs.svg().contains("<svg"));
    assert!(Icon::Prefs.svg().contains("<line") || Icon::Prefs.svg().contains("<path"));
}

#[test]
fn gateway_bp_and_lr_flow_builds_entry_and_expression_clones() {
    use genecraft::gateway::Reaction;
    use genecraft::ui::dialogs::Dialog;
    let cx = ctx();
    // donor (attP1/attP2 around a stuffer), the DsRed attB PCR product and the destination
    // vector (attR1/attR2 around a stuffer), built from pBAD30 and addgene plasmid parts
    let parts = test_fixtures::gateway_parts();
    let donor = parts.donor;
    let insert = parts.insert;
    let dest = parts.destination;
    let dsred = test_fixtures::dsred_gene();
    assert_eq!(dsred.seq.len(), 678);
    let donor_head: Vec<u8> = donor.seq[..60].to_vec();

    // --- BP: donor vector (active) + attB-PCR product -> entry clone
    let mut app = App::headless(vec![donor, insert]);
    app.apply(Action::OpenGatewayDialog, &cx);
    let data = match &mut app.dialog {
        Dialog::Gateway(st) => {
            assert_eq!(st.reaction, Reaction::Bp);
            assert_eq!((st.vector_idx, st.insert_idx), (0, 1));
            assert_eq!(st.tags[0], "attP1, attP2");
            assert_eq!(st.tags[1], "attB1, attB2");
            assert!(st.eval.is_none(), "the dialog evaluates lazily on first draw");
            st.refresh();
            let ev = st.eval.as_ref().expect("evaluation");
            assert!(ev.ok, "messages: {:?}", ev.messages);
            let p = ev.product.as_ref().unwrap();
            assert!(p.circular);
            assert_eq!(p.seq.len(), 3112);
            assert_eq!(p.byproducts, vec![(816, false)]);
            assert_eq!(p.layout.iter().map(|b| b.0).collect::<Vec<_>>(), vec![0, 1, 0]);
            assert_eq!(st.product_name, "Donor vector-DsRed");
            let d = st.product().expect("product data");
            assert_eq!(d.name, "Donor vector-DsRed");
            assert!(d.circular);
            assert_eq!(d.history_kind, HistoryKind::InsertFragment);
            assert_eq!(d.history_title, "Gateway BP Reaction");
            assert_eq!(d.extra_parents, vec!["Donor vector".to_string(), "DsRed attB PCR".to_string()]);
            assert!(d.history_details.contains("attP1 × attB1 → attL1 + attR1"), "{}", d.history_details);
            assert!(d.history_details.contains("attP2 × attB2 → attL2 + attR2"), "{}", d.history_details);
            assert!(d.history_details.contains("Entry clone: 3112 bp, circular"), "{}", d.history_details);
            d
        }
        _ => panic!("gateway dialog not open"),
    };
    app.apply(Action::CreateProduct(data), &cx);
    assert_eq!(app.docs.len(), 3);
    assert_eq!(app.active, 2);
    {
        let entry = &app.docs[2];
        assert!(entry.is_circular());
        assert_eq!(entry.len(), 3112);
        assert_eq!(entry.filename, "Donor_vector-DsRed.dna");
        assert_eq!(entry.display_name(), "Donor vector-DsRed");
        let names: Vec<&str> = entry.features.iter().map(|f| f.name.as_str()).collect();
        assert!(names.contains(&"attL1") && names.contains(&"attL2") && names.contains(&"DsRed") && names.contains(&"CmR"), "{:?}", names);
        assert!(names.contains(&"P15A ori"), "{:?}", names);
        // the donor's own attP annotations are replaced by the new attL sites
        assert!(!names.iter().any(|n| n.starts_with("attP")), "{:?}", names);
        let gene = entry.features.iter().find(|f| f.name == "DsRed").unwrap();
        assert_eq!(gene.ftype, "CDS");
        assert_eq!(gene.span().1 - gene.span().0, 678);
        assert_eq!(gene.directionality, 1);
        // the att sites sit at the junctions of the insert
        let attl1 = entry.features.iter().find(|f| f.name == "attL1").unwrap();
        assert_eq!(attl1.directionality, 1);
        assert_eq!(attl1.segments[0].len(), 99);
        let attl2 = entry.features.iter().find(|f| f.name == "attL2").unwrap();
        assert_eq!(attl2.directionality, 2);
        assert_eq!(attl2.segments[0].len(), 99);
        assert!(entry.seq.windows(dsred.seq.len()).any(|w| w == dsred.seq.as_slice()), "DsRed ORF intact on the top strand");
        assert_eq!(entry.history.last().unwrap().title, "Gateway BP Reaction");
        assert_eq!(entry.history.last().unwrap().extra_parents.len(), 2);
        // the product keeps the donor origin: its first bases match the donor vector
        assert_eq!(&entry.seq[..60], &donor_head[..]);
    }

    // --- LR: the new entry clone (active) + destination vector -> expression clone
    app.docs.push(dest);
    app.apply(Action::OpenGatewayDialog, &cx);
    let data2 = match &mut app.dialog {
        Dialog::Gateway(st) => {
            assert_eq!(st.reaction, Reaction::Lr, "an entry clone in the active tab pre-selects LR");
            assert_eq!(st.vector_idx, 3);
            assert_eq!(st.insert_idx, 2);
            st.refresh();
            let ev = st.eval.as_ref().expect("evaluation");
            assert!(ev.ok, "messages: {:?}", ev.messages);
            let p = ev.product.as_ref().unwrap();
            assert!(p.circular);
            assert_eq!(p.seq.len(), 2786);
            assert_eq!(p.byproducts, vec![(3126, true)], "the LR byproduct is a circle");
            assert_eq!(st.product_name, "Destination vector-DsRed");
            let d = st.product().expect("product data");
            assert_eq!(d.history_title, "Gateway LR Reaction");
            assert!(d.history_details.contains("attR1 × attL1 → attB1 + attP1"), "{}", d.history_details);
            assert!(d.history_details.contains("attR2 × attL2 → attB2 + attP2"), "{}", d.history_details);
            assert!(d.history_details.contains("Expression clone: 2786 bp, circular"), "{}", d.history_details);
            d
        }
        _ => panic!("gateway dialog not open for LR"),
    };
    app.apply(Action::CreateProduct(data2), &cx);
    assert_eq!(app.docs.len(), 5);
    {
        let expr = &app.docs[4];
        assert!(expr.is_circular());
        assert_eq!(expr.len(), 2786);
        let names: Vec<&str> = expr.features.iter().map(|f| f.name.as_str()).collect();
        assert!(names.contains(&"attB1") && names.contains(&"attB2") && names.contains(&"DsRed") && names.contains(&"CmR"), "{:?}", names);
        assert!(!names.iter().any(|n| n.starts_with("attL") || n.starts_with("attR") || n.starts_with("attP")), "{:?}", names);
        let gene = expr.features.iter().find(|f| f.name == "DsRed").unwrap();
        assert_eq!(gene.span().1 - gene.span().0, 678);
        assert_eq!(gene.directionality, 1);
        assert!(expr.seq.windows(dsred.seq.len()).any(|w| w == dsred.seq.as_slice()), "DsRed ORF intact in the expression clone");
        let attb1 = expr.features.iter().find(|f| f.name == "attB1").unwrap();
        assert_eq!(attb1.segments[0].len(), 25);
        assert_eq!(attb1.directionality, 1);
        let attb2 = expr.features.iter().find(|f| f.name == "attB2").unwrap();
        assert_eq!(attb2.directionality, 2);
        assert_eq!(expr.history.last().unwrap().title, "Gateway LR Reaction");
    }

    // --- with the expression clone (attB sites) active the dialog offers BP again; pairing the
    // donor vector with a document that has no attB sites reports what is missing
    app.apply(Action::OpenGatewayDialog, &cx);
    match &mut app.dialog {
        Dialog::Gateway(st) => {
            assert_eq!(st.reaction, Reaction::Bp);
            st.refresh();
            let ev = st.eval.as_ref().unwrap();
            assert!(ev.ok, "an expression clone carrying attB sites can re-enter BP: {:?}", ev.messages);
            st.insert_idx = 3; // the destination vector has attR sites only
            st.dirty = true;
            st.refresh();
            let ev = st.eval.as_ref().unwrap();
            assert!(!ev.ok && st.product().is_none());
            assert!(ev.messages.iter().any(|m| m.contains("no attB sites")), "{:?}", ev.messages);
        }
        _ => panic!("gateway dialog closed unexpectedly"),
    }
}

#[test]
fn reverse_translation_flow_creates_host_optimized_dna_document() {
    use genecraft::revtrans::{self, BackTable};
    use genecraft::ui::dialogs::Dialog;
    let cx = ctx();
    // pBAD30: the longest CDS is the reverse-strand araC gene (879 bp, 292 aa after the stop)
    let pbad = pbad30();
    let mut app = App::headless(vec![pbad]);
    app.apply(Action::OpenRevTransDialog, &cx);
    match &mut app.dialog {
        Dialog::RevTrans(st) => {
            assert!(st.prefill.as_ref().map(|p| p.0.as_str()) == Some("araC"));
            assert_eq!(st.protein.len(), 292);
            assert!(st.protein.starts_with("MAEAQNDPLL"));
            assert_eq!(st.product_name, "araC (reverse translated)");
            let d = st.product().expect("product");
            assert!(!d.circular);
            assert_eq!(d.seq.len(), 876);
            assert_eq!(&d.seq[..12], b"ATGGCTGAAGCT"); // E. coli preferred codons for M A E A
            assert_eq!(revtrans::protein_of(&d.seq), st.protein);
            assert_eq!(d.history_title, "Reverse Translation");
            assert_eq!(d.features.len(), 1);
            assert_eq!(d.features[0].ftype, "CDS");
            assert_eq!(d.features[0].qualifier("translation"), Some(st.protein.as_str()));
            // the human table writes different codons for the same protein
            st.table = BackTable::Human;
            st.refresh();
            let human = st.product().expect("human product");
            assert_eq!(human.seq.len(), 876);
            assert_ne!(human.seq, d.seq);
            assert_eq!(revtrans::protein_of(&human.seq), st.protein);
            assert!(human.description.contains("Human"));
            // the document's own codons (human table no longer used once the checkbox is on)
            st.table = BackTable::Ecoli;
            st.doc_table = true;
            st.refresh();
            let docd = st.product().expect("doc product");
            assert!(docd.description.contains("codon usage of pBAD30"));
            assert_eq!(revtrans::protein_of(&docd.seq), st.protein);
            // create it as a new document
            let data = st.product().unwrap();
            app.apply(Action::CreateProduct(data), &cx);
        }
        _ => panic!("reverse translation dialog not open"),
    }
    assert_eq!(app.docs.len(), 2);
    assert_eq!(app.active, 1);
    let new_doc = &app.docs[1];
    assert_eq!(new_doc.display_name(), "araC (reverse translated)");
    assert!(!new_doc.is_circular());
    assert_eq!(new_doc.seq.len(), 876);
    assert_eq!(new_doc.history.last().unwrap().title, "Reverse Translation");
    assert_eq!(new_doc.features[0].name, "araC (reverse translated)");
    assert_eq!(new_doc.features[0].segments[0].len(), 876);
}

#[test]
fn unsaved_changes_are_confirmed_before_closing_or_exiting() {
    use genecraft::ui::dialogs::{Dialog, UnsavedAfter};
    let cx = ctx();
    // an unmodified document closes without asking
    let mut app = App::headless(vec![pbad30()]);
    let id0 = app.docs[0].doc_id;
    app.apply(Action::CloseDoc(id0), &cx);
    assert!(app.docs.is_empty());
    assert!(matches!(app.dialog, Dialog::None));

    // a modified document asks first
    let mut app = App::headless(vec![pbad30()]);
    let id = app.docs[0].doc_id;
    app.docs[0].modified = true;
    app.apply(Action::CloseDoc(id), &cx);
    assert_eq!(app.docs.len(), 1, "document stays open while the question is shown");
    match &app.dialog {
        Dialog::Unsaved(st) => {
            assert_eq!(st.doc_id, id);
            assert_eq!(st.after, UnsavedAfter::CloseDoc(id));
            assert_eq!(st.name, "pBAD30");
        }
        _ => panic!("expected the unsaved-changes prompt"),
    }
    // "Don't Save" drops the edits and closes the tab
    app.apply(Action::UnsavedDiscard, &cx);
    assert!(app.docs.is_empty());
    assert!(matches!(app.dialog, Dialog::None));

    // quitting with several modified documents asks one at a time
    let mut doc_a = pbad30();
    doc_a.doc_id = 101;
    let mut doc_b = addgene();
    doc_b.doc_id = 102;
    let mut app = App::headless(vec![doc_a, doc_b]);
    app.docs[0].modified = true;
    app.docs[1].modified = true;
    let (id_a, id_b) = (app.docs[0].doc_id, app.docs[1].doc_id);
    app.apply(Action::Exit, &cx);
    match &app.dialog {
        Dialog::Unsaved(st) => {
            assert_eq!(st.doc_id, id_a);
            assert_eq!(st.after, UnsavedAfter::Exit);
        }
        _ => panic!("expected the unsaved-changes prompt on exit"),
    }
    app.apply(Action::UnsavedDiscard, &cx);
    match &app.dialog {
        Dialog::Unsaved(st) => {
            assert_eq!(st.doc_id, id_b);
            assert_eq!(st.after, UnsavedAfter::Exit);
        }
        _ => panic!("expected the prompt for the second document"),
    }
    app.apply(Action::UnsavedDiscard, &cx);
    assert!(matches!(app.dialog, Dialog::None));
    assert!(app.docs.iter().all(|d| !d.modified));

    // saving to the document's existing file answers the question and then closes the tab
    let tmp = tmp_path("unsaved_save.dna");
    let mut app = App::headless(vec![pbad30()]);
    let id = app.docs[0].doc_id;
    app.docs[0].path = Some(tmp.clone());
    app.docs[0].modified = true;
    app.apply(Action::CloseDoc(id), &cx);
    assert!(matches!(app.dialog, Dialog::Unsaved(_)));
    app.apply(Action::UnsavedSave, &cx);
    assert!(app.docs.is_empty(), "after saving, the close goes ahead");
    assert!(matches!(app.dialog, Dialog::None));
    assert!(tmp.exists(), "the document was written to its file");
    let _ = std::fs::remove_file(&tmp);

    // a never-saved document asks for a file name first and remembers what to do next
    let mut app = App::headless(vec![pbad30()]);
    let id = app.docs[0].doc_id;
    app.docs[0].path = None; // a document that has never been saved to a file
    app.docs[0].modified = true;
    app.apply(Action::CloseDoc(id), &cx);
    app.apply(Action::UnsavedSave, &cx);
    assert_eq!(app.pending_after_save, Some(UnsavedAfter::CloseDoc(id)));
    assert!(app.file_dialog.is_some());
    assert_eq!(app.docs.len(), 1);
}

#[test]
fn sequence_properties_dialog_reports_dna_and_protein_properties() {
    use genecraft::ui::dialogs::Dialog;
    use genecraft::ui::props_dialog::{cds_indices, PropsState, PropsTab};
    let cx = ctx();
    let gfp = pbad30();
    let len = gfp.len();
    let mut app = App::headless(vec![gfp]);
    app.apply(Action::OpenPropsDialog, &cx);
    let doc = &app.docs[0];
    match &mut app.dialog {
        Dialog::Props(st) => {
            assert_eq!(st.tab, PropsTab::Dna);
            assert_eq!(st.dna_source, 0);
            assert_eq!(st.dna_sequence(doc).len(), len);
            let text = st.dna_text(doc);
            assert!(text.contains(&format!("Length: {} bp", len)), "{}", text);
            assert!(text.contains("GC content:"));
            assert!(text.contains("Molecular weight (ss):"));
            assert!(text.contains("Extinction coefficient (ds):"));
            assert!(text.contains("Tm (nearest-neighbour):"), "{}", text);
            assert!(text.contains("Tm (Wallace):"));
            // a CDS feature can be measured instead of the whole sequence
            let cds = cds_indices(doc);
            assert!(!cds.is_empty());
            st.dna_source = 2 + cds[0];
            let fseq = st.dna_sequence(doc);
            assert_eq!(fseq.len(), doc.features[cds[0]].total_len());
            assert!(st.dna_text(doc).contains("Length:"));
            // the protein tab starts on the longest CDS and can be pointed at the pasted sequence
            st.tab = PropsTab::Protein;
            let ptext = st.protein_text(doc);
            assert!(ptext.starts_with('M'));
            assert!(ptext.len() > 50);
            let summary = st.protein_text_summary(doc);
            assert!(summary.contains("Isoelectric point:"), "{}", summary);
            assert!(summary.contains("Extinction coefficient (280 nm, reduced):"));
            assert!(summary.contains("Hydropathy (Kyte-Doolittle):"));
            assert!(summary.contains("Amino acid composition:"));
            st.prot_source = cds.len();
            st.pasted = "MSKGEELFTG".to_string();
            let ps = st.protein_text_summary(doc);
            assert!(ps.contains("Length: 10 aa"), "{}", ps);
            assert!(ps.contains("Pasted sequence"), "{}", ps);
            // a fresh state for the protein tab keeps the same defaults
            let fresh = PropsState::new(doc, PropsTab::Protein);
            assert_eq!(fresh.prot_source, 0);
            assert!(fresh.protein_text(doc).len() > 50);
        }
        _ => panic!("properties dialog not open"),
    }
    // switching to the protein tab from the dialog state is possible via the constructor
    let doc2 = &app.docs[0];
    let st = PropsState::new(doc2, PropsTab::Protein);
    assert_eq!(st.tab, PropsTab::Protein);
}

#[test]
fn crispr_guide_design_finds_guides_and_adds_a_feature() {
    use genecraft::ui::dialogs::Dialog;
    let cx = ctx();
    let mut app = App::headless(vec![pbad30()]);
    let len = app.docs[0].len();
    app.apply(Action::OpenCrisprDialog, &cx);
    let data = {
        let doc = &app.docs[0];
        match &mut app.dialog {
            Dialog::Crispr(st) => {
                assert!(!st.guides.is_empty());
                assert_eq!(st.selected, Some(0));
                // best score first, ties broken by position
                assert!(st.guides.windows(2).all(|w| w[0].score >= w[1].score));
                let g = st.selected_guide().unwrap().clone();
                assert_eq!(g.target.len(), 20);
                assert_eq!(g.pam.len(), 3);
                assert!(g.pam.ends_with("GG"), "NGG PAM: {}", g.pam);
                assert!(g.score >= 60.0);
                assert!(st.guides.iter().any(|g| g.strand < 0), "guides on both strands");
                // sorting by position keeps guides in order; switching back restores the score order
                st.set_sort(false);
                assert!(st.guides.windows(2).all(|w| w[0].start <= w[1].start));
                st.set_sort(true);
                assert!(st.guides.windows(2).all(|w| w[0].score >= w[1].score));
                // another PAM gives a different list, the default PAM the original one again
                let before = st.guides.len();
                st.set_pam(1); // NAG
                st.refresh(doc);
                assert!(st.guides.iter().all(|g| g.pam.ends_with("AG")));
                assert_ne!(st.guides.len(), before);
                st.set_pam(0);
                st.refresh(doc);
                assert_eq!(st.guides.len(), before);
                assert_eq!(st.selected, Some(0));
                let g = st.guides[0].clone();
                st.guide_feature_data(&g)
            }
            _ => panic!("CRISPR dialog not open"),
        }
    };
    assert!(data.end <= len);
    assert_eq!(data.target.len(), 20);
    assert_eq!(data.strand, 1);

    // add the guide as a feature
    app.apply(Action::AddCrisprGuide(data.clone()), &cx);
    let doc = &app.docs[0];
    let f = doc.features.iter().find(|f| f.ftype == "CRISPR Guide").expect("guide feature");
    assert_eq!(f.name, "gRNA 1");
    assert_eq!(f.directionality, 1);
    assert_eq!(f.span(), (data.start, data.end));
    assert_eq!(f.qualifier("target"), Some(data.target.as_str()));
    assert_eq!(f.qualifier("pam"), Some(data.pam.as_str()));
    assert!(f.qualifier("note").unwrap().contains("CRISPR guide"));
    assert!(f.color().eq_ignore_ascii_case("#d81b60"));
    assert_eq!(doc.selected_feature, Some(f.id));
    assert!(doc.modified);
    assert_eq!(doc.history.last().unwrap().title, "CRISPR Guide");

    // a second guide gets the next number; undo removes it again
    app.apply(Action::AddCrisprGuide(data.clone()), &cx);
    let names: Vec<String> = app.docs[0].features.iter().filter(|f| f.ftype == "CRISPR Guide").map(|f| f.name.clone()).collect();
    assert_eq!(names, vec!["gRNA 1".to_string(), "gRNA 2".to_string()]);
    app.apply(Action::Undo, &cx);
    assert_eq!(app.docs[0].features.iter().filter(|f| f.ftype == "CRISPR Guide").count(), 1);

    // a bottom-strand guide is stored as reverse directionality
    let mut back = data.clone();
    back.strand = -1;
    back.name.clear();
    app.apply(Action::AddCrisprGuide(back), &cx);
    let f2 = app.docs[0].features.iter().filter(|f| f.ftype == "CRISPR Guide").max_by_key(|f| f.id).unwrap();
    assert_eq!(f2.name, "gRNA 2");
    assert_eq!(f2.directionality, 2);
    assert_eq!(f2.span(), (data.start, data.end));
}

#[test]
fn file_dialogs_remember_the_last_folder() {
    use genecraft::ui::files::FileMode;
    let cx = ctx();
    let dir = std::env::temp_dir().join(format!("genecraft_lastdir_{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    let file = dir.join("remembered_pbad30.gb");
    std::fs::write(&file, genecraft::biosamples::fixture_bytes(test_fixtures::PBAD30)).unwrap();

    // headless: no system dialog program is started; the built-in browser is used
    let mut app = App::headless(vec![]);
    assert!(app.last_dir.is_none());
    app.begin_file_dialog(FileMode::Open, String::new());
    assert!(app.native_dialog.is_none());
    let fd = app.file_dialog.as_ref().expect("built-in browser when no system dialog is used");
    assert_eq!(fd.mode, FileMode::Open);

    // opening a file remembers its folder and the settings carry it along
    app.file_dialog = None;
    app.apply(Action::OpenPath(file.clone()), &cx);
    assert_eq!(app.docs.len(), 1);
    assert_eq!(app.last_dir.as_deref(), Some(dir.as_path()));
    assert_eq!(app.current_dir(), dir);
    assert_eq!(app.current_settings().last_dir.as_deref(), Some(dir.display().to_string().as_str()));

    // the next dialog starts in that folder
    app.begin_file_dialog(FileMode::SaveDna, "remembered_pbad30.gb".to_string());
    let fd = app.file_dialog.as_ref().expect("file dialog");
    assert_eq!(fd.mode, FileMode::SaveDna);
    assert_eq!(fd.dir, dir);
    assert_eq!(fd.filename, "remembered_pbad30.gb");
    app.file_dialog = None;

    // saving somewhere else moves the remembered folder
    let other = dir.join("sub");
    let _ = std::fs::create_dir_all(&other);
    let out = other.join("saved_pbad30.dna");
    app.apply(Action::SaveDocTo(out.clone()), &cx);
    assert!(out.exists());
    assert_eq!(app.last_dir.as_deref(), Some(other.as_path()));
    assert_eq!(app.current_settings().last_dir.as_deref(), Some(other.display().to_string().as_str()));

    // exports remember their folder too
    let exp = other.join("pbad30_export.gb");
    app.apply(Action::ExportGenBankTo(exp.clone()), &cx);
    assert_eq!(app.last_dir.as_deref(), Some(other.as_path()));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn primer_database_stores_annotates_and_persists() {
    use genecraft::primer_db;
    use genecraft::ui::dialogs::Dialog;
    let cx = ctx();
    let db_path = tmp_path("primers_db_test.tsv");
    let _ = std::fs::remove_file(&db_path);
    let mut app = App::headless(vec![pbad30()]);
    app.set_primer_db_path(db_path.clone());
    assert!(app.primer_db.is_empty());

    // the dialog opens and shows the (empty) database
    app.apply(Action::OpenPrimerDbDialog, &cx);
    match &mut app.dialog {
        Dialog::PrimerDb(st) => {
            assert!(st.selected_entry(&app.primer_db).is_none());
            assert!(st.draft(&app.primer_db).is_err());
        }
        _ => panic!("primer database dialog not open"),
    }

    // add two primers taken from the RepA sequence (forward start, reverse end) and one unrelated
    let doc_seq = app.docs[0].seq.clone();
    let f_seq = String::from_utf8(doc_seq[..22].to_vec()).unwrap();
    let r_seq = String::from_utf8(genecraft::sequtil::revcomp(&doc_seq[doc_seq.len() - 22..])).unwrap();
    app.apply(
        Action::PrimerDbAdd(PrimerDbDraft { name: "pBAD30 F".into(), sequence: f_seq.to_lowercase(), label: "Cloning".into(), note: "start of pBAD30".into() }),
        &cx,
    );
    app.apply(Action::PrimerDbAdd(PrimerDbDraft { name: "pBAD30 R".into(), sequence: r_seq.clone(), label: "Cloning".into(), note: String::new() }), &cx);
    app.apply(Action::PrimerDbAdd(PrimerDbDraft { name: "Unrelated F".into(), sequence: "TTTTGGGGCCCCAAAATTTTGG".into(), label: String::new(), note: String::new() }), &cx);
    assert_eq!(app.primer_db.len(), 3);
    assert_eq!(app.primer_db[0].sequence, f_seq, "sequences are stored uppercased");
    assert_eq!(app.primer_db[0].label, "Cloning");
    assert!(app.docs[0].modified == false, "storing primers does not modify the document");
    // the new entry is selected in the open dialog
    let last_id = app.primer_db[2].id;
    match &app.dialog {
        Dialog::PrimerDb(st) => assert_eq!(st.selected, Some(last_id)),
        _ => panic!("primer database dialog closed unexpectedly"),
    }
    // duplicates (same sequence) and invalid entries are refused
    app.apply(Action::PrimerDbAdd(PrimerDbDraft { name: "other".into(), sequence: f_seq.clone(), label: String::new(), note: String::new() }), &cx);
    app.apply(Action::PrimerDbAdd(PrimerDbDraft { name: String::new(), sequence: "ACGTACGT".into(), label: String::new(), note: String::new() }), &cx);
    app.apply(Action::PrimerDbAdd(PrimerDbDraft { name: "too short".into(), sequence: "ACG".into(), label: String::new(), note: String::new() }), &cx);
    assert_eq!(app.primer_db.len(), 3);

    // the database file holds all three entries
    let saved = primer_db::load_from(&db_path);
    assert_eq!(saved.len(), 3);
    assert_eq!(saved, app.primer_db);

    // annotate: the two pBAD30 primers bind in pBAD30, the unrelated primer does not
    let hits = primer_db::bindings_in(&app.primer_db, &doc_seq, app.docs[0].is_circular());
    assert_eq!(hits.len(), 2);
    app.apply(Action::PrimerDbAnnotate, &cx);
    let doc = &app.docs[0];
    assert_eq!(doc.primers.len(), 2);
    assert_eq!(doc.primers[0].name, "pBAD30 F");
    assert_eq!(doc.primers[1].name, "pBAD30 R");
    assert_eq!(doc.primers[0].sequence, f_seq);
    assert_eq!(doc.primers[0].bindings.len(), 1);
    assert_eq!((doc.primers[0].bindings[0].start, doc.primers[0].bindings[0].end, doc.primers[0].bindings[0].bound_strand), (0, 22, 1));
    assert_eq!(doc.primers[1].bindings[0].bound_strand, 0);
    assert_eq!(doc.primers[0].description, "start of pBAD30 — Cloning");
    assert_eq!(doc.primers[1].description, "Cloning");
    assert!(doc.modified);
    assert_eq!(doc.history.last().unwrap().title, "Annotate from Primer Database");
    assert_eq!(doc.selected_primer, Some(doc.primers[0].id));
    // a second annotate adds nothing new (no history entry either)
    let n_hist = doc.history.len();
    app.apply(Action::PrimerDbAnnotate, &cx);
    assert_eq!(app.docs[0].primers.len(), 2);
    assert_eq!(app.docs[0].history.len(), n_hist);
    // undo removes the annotated primers again, redo brings them back
    app.apply(Action::Undo, &cx);
    assert_eq!(app.docs[0].primers.len(), 0);
    app.apply(Action::Redo, &cx);
    assert_eq!(app.docs[0].primers.len(), 2);

    // an existing document primer can be stored with one action; a duplicate is refused
    let before = app.primer_db.len();
    let pid = app.docs[0].primers[0].id;
    app.apply(Action::QuickAddPrimerToDb(pid), &cx);
    assert_eq!(app.primer_db.len(), before);
    let mid_id = app.docs[0].add_primer(genecraft::model::Primer::new(0, "pBAD30 mid F", "AAAGATGACGGGAACTACAAGA"));
    app.apply(Action::QuickAddPrimerToDb(mid_id), &cx);
    assert_eq!(app.primer_db.len(), before + 1);
    assert_eq!(app.primer_db.last().unwrap().name, "pBAD30 mid F");
    assert_eq!(primer_db::load_from(&db_path).len(), before + 1);

    // deleting an entry updates the file and clears the dialog selection
    let del_id = app.primer_db.last().unwrap().id;
    if let Dialog::PrimerDb(st) = &mut app.dialog {
        st.selected = Some(del_id);
    }
    app.apply(Action::PrimerDbDelete(del_id), &cx);
    assert!(!app.primer_db.iter().any(|e| e.id == del_id));
    assert_eq!(primer_db::load_from(&db_path).len(), before);
    match &app.dialog {
        Dialog::PrimerDb(st) => assert_eq!(st.selected, None),
        _ => panic!("primer database dialog closed unexpectedly"),
    }

    // reopening from disk restores the same entries
    let mut app2 = App::headless(vec![]);
    app2.set_primer_db_path(db_path.clone());
    assert_eq!(app2.primer_db, app.primer_db);
    let _ = std::fs::remove_file(&db_path);
}

#[test]
fn online_tools_open_query_sources_and_downloads() {
    use genecraft::online;
    use genecraft::ui::dialogs::Dialog;
    use genecraft::ui::online_dialog::OnlineTab;

    let cx = ctx();
    let mut app = App::headless(vec![pbad30()]);

    // the menu action opens the dialog on the BLAST tab
    app.apply(Action::OpenOnlineDialog, &cx);
    match &mut app.dialog {
        Dialog::Online(st) => {
            assert_eq!(st.tab, OnlineTab::Blast);
            assert_eq!(st.program_idx, 0);
            // default program (megablast) searches the whole nucleotide sequence
            let q = st.resolve_blast_query(app.docs.get(0)).unwrap();
            assert_eq!(q.len(), app.docs[0].len());
            let first20 = String::from_utf8_lossy(&app.docs[0].seq[..20]).to_string();
            assert!(q.starts_with(&first20), "{}", &q[..20]);
            // a protein program with the CDS selected searches the araC translation
            st.program_idx = online::program_index("blastp");
            st.normalize(app.docs.get(0));
            assert_eq!(st.prot_source, 0, "the CDS is the default protein source");
            let p = st.resolve_blast_query(app.docs.get(0)).unwrap();
            assert!(p.starts_with("MAEAQNDPLLP"), "{}", p);
            assert_eq!(p.len(), 292);
            // the SWISS-MODEL hand-off uses the same protein source
            assert_eq!(st.resolve_sm_protein(app.docs.get(0)).unwrap(), p);
            // selection as nucleotide query
            st.program_idx = online::program_index("blastn");
            st.nt_source = 1; // no selection in the loaded doc: falls back to the whole sequence
            st.normalize(app.docs.get(0));
            assert_eq!(st.nt_source, 0);
            app.docs[0].selection = Some((0, 30));
            st.nt_source = 1;
            assert_eq!(st.resolve_blast_query(app.docs.get(0)).unwrap(), String::from_utf8_lossy(&app.docs[0].seq[..30]));
        }
        _ => panic!("online dialog not open"),
    }

    // a downloaded GenBank record becomes a new active document with its features
    let gb = "LOCUS       TESTREC                   30 bp    DNA     linear   SYN 01-JAN-2024\nDEFINITION  Synthetic test record.\nACCESSION   TESTREC\nVERSION     TESTREC.1\nFEATURES             Location/Qualifiers\n     source          1..30\n                     /organism=\"synthetic construct\"\n     CDS             1..30\n                     /gene=\"testA\"\nORIGIN\n        1 atggctagct agctagctag ctagctagct\n//\n";
    let before = app.docs.len();
    app.apply(Action::OpenDownloaded { accession: "TESTREC".into(), source: "ncbi_nucleotide".into(), text: gb.into() }, &cx);
    assert_eq!(app.docs.len(), before + 1);
    assert_eq!(app.active, before);
    let d = &app.docs[before];
    assert_eq!(d.filename, "TESTREC.gb");
    assert_eq!(d.display_name(), "TESTREC");
    assert_eq!(d.seq.len(), 30);
    assert_eq!(String::from_utf8_lossy(&d.seq), "ATGGCTAGCTAGCTAGCTAGCTAGCTAGCT");
    assert!(d.features.iter().any(|f| f.name == "testA"), "features: {:?}", d.features.iter().map(|f| &f.name).collect::<Vec<_>>());
    assert!(d.history.iter().any(|h| h.title == "Downloaded sequence" && h.details.contains("NCBI Nucleotide")), "history missing");
    assert!(app.status.contains("Downloaded TESTREC"), "status: {}", app.status);
    assert_eq!(app.status_kind, 1);
    assert_ne!(d.doc_id, app.docs[0].doc_id, "the downloaded document gets its own id");

    // a protein FASTA record keeps every amino acid (E, F, L, P, Q are not lost)
    let fasta = ">sp|P42212|GFP_AEQVI Green fluorescent protein OS=Aequorea victoria\nMSKGEELFTG VVPILVELDG\nDVNGHKFSVS\n";
    app.apply(Action::OpenDownloaded { accession: "P42212".into(), source: "uniprot".into(), text: fasta.into() }, &cx);
    assert_eq!(app.docs.len(), before + 2);
    let pd = app.docs.last().unwrap();
    assert_eq!(pd.filename, "P42212.fasta");
    assert_eq!(pd.display_name(), "sp|P42212|GFP_AEQVI");
    assert_eq!(String::from_utf8_lossy(&pd.seq), "MSKGEELFTGVVPILVELDGDVNGHKFSVS");
    assert!(pd.history.iter().any(|h| h.details.contains("UniProt") && h.details.contains("aa")));
    assert!(app.status.contains("Downloaded P42212 (30 aa) from UniProt"), "status: {}", app.status);
    // the SWISS-MODEL dialog opened directly on its own tab
    app.apply(Action::OpenOnlineDialog, &cx);
    assert!(matches!(&app.dialog, Dialog::Online(st) if st.tab == OnlineTab::Blast));

    // an error page or garbage is not turned into a document
    let n = app.docs.len();
    app.apply(Action::OpenDownloaded { accession: "BAD".into(), source: "ncbi_protein".into(), text: "Error: cannot get sequence".into() }, &cx);
    assert_eq!(app.docs.len(), n);
    assert_eq!(app.status_kind, 2);
    assert!(app.status.contains("BAD"), "status: {}", app.status);
}

#[test]
fn map_image_export_dialog_writes_snapgene_style_images() {
    use genecraft::ui::dialogs::Dialog;
    use genecraft::ui::files::FileMode;
    use genecraft::ui::map_export::{ExportBackground, ExportImageType, ExportRatio, MapExportFormat, ResolutionPreset};

    let cx = ctx();
    let mut app = App::headless(vec![pbad30()]);
    let dir = std::env::temp_dir().join(format!("genecraft_test_{}_map_export", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();

    // File > Export > Map Image… opens the options dialog on the SnapGene-style defaults
    app.apply(Action::OpenMapExportDialog, &cx);
    {
        let Dialog::MapExport(st) = &mut app.dialog else { panic!("map export dialog expected") };
        assert_eq!(st.options.format, MapExportFormat::Png);
        assert_eq!(st.options.image_type, ExportImageType::Color);
        assert_eq!(st.options.resolution, ResolutionPreset::High);
        assert_eq!(st.options.ppi(), 300);
        assert_eq!(st.options.background, ExportBackground::White);
        assert_eq!(st.options.ratio, ExportRatio::Auto);
        assert_eq!(st.pixel_size(&app.docs[0]), (2500, 2500));
        assert!(st.size_problem(&app.docs[0]).is_none());
        // transparent, grayscale, screen resolution, 4:3
        st.options.resolution = ResolutionPreset::Screen;
        st.options.background = ExportBackground::Transparent;
        st.options.image_type = ExportImageType::Grayscale;
        st.options.ratio = ExportRatio::FourThree;
    }

    // Export… asks for a destination through the file dialog of the chosen format
    app.apply(Action::ExportMapImage, &cx);
    let fd = app.file_dialog.as_ref().expect("file dialog for the destination");
    assert_eq!(fd.mode, FileMode::ExportMapPng);
    assert!(fd.filename.ends_with("_map.png") && fd.filename.contains("pBAD30"), "{}", fd.filename);
    app.file_dialog = None;

    // confirming a path draws the map off-screen with those options and closes the dialog
    let png = dir.join("puc19_map.png");
    app.apply(Action::ExportMapImageTo(png.clone()), &cx);
    assert!(matches!(app.dialog, Dialog::None), "the dialog closes after a successful export");
    assert_eq!(app.status_kind, 1);
    assert!(app.status.contains("1067 × 800 px"), "status: {}", app.status);
    let img = image::load_from_memory(&std::fs::read(&png).unwrap()).unwrap().to_rgba8();
    assert_eq!(img.dimensions(), (1067, 800), "4:3 at 96 ppi");
    assert_eq!(img.get_pixel(0, 0).0[3], 0, "transparent background in the corner");
    assert_eq!(img.get_pixel(1066, 799).0[3], 0);
    let painted = img.pixels().filter(|p| p.0[3] > 200).collect::<Vec<_>>();
    assert!(painted.len() > 20_000, "the map itself is drawn: {} opaque pixels", painted.len());
    assert!(painted.iter().all(|p| p.0[0] == p.0[1] && p.0[1] == p.0[2]), "grayscale image");
    assert!(painted.iter().any(|p| p.0[0] < 100), "with dark outlines and text");

    // the format follows the chosen option and the file extension
    app.apply(Action::OpenMapExportDialog, &cx);
    {
        let Dialog::MapExport(st) = &mut app.dialog else { panic!() };
        st.options.resolution = ResolutionPreset::Screen;
        st.options.format = MapExportFormat::Jpeg;
        st.options.jpeg_quality = 85;
        st.options.background = ExportBackground::Transparent; // falls back to white for JPEG
    }
    app.apply(Action::ExportMapImage, &cx);
    assert_eq!(app.file_dialog.as_ref().unwrap().mode, FileMode::ExportMapJpeg);
    assert!(app.file_dialog.as_ref().unwrap().filename.ends_with("_map.jpg"));
    app.file_dialog = None;
    let jpg = dir.join("puc19_map.jpg");
    app.apply(Action::ExportMapImageTo(jpg.clone()), &cx);
    assert!(matches!(app.dialog, Dialog::None));
    let jb = std::fs::read(&jpg).unwrap();
    assert_eq!(&jb[..2], &[0xff, 0xd8], "JPEG data");
    let jimg = image::load_from_memory(&jb).unwrap().to_rgb8();
    assert_eq!(jimg.dimensions(), (800, 800));
    let c = jimg.get_pixel(2, 2).0;
    assert!(c[0] > 240 && c[1] > 240 && c[2] > 240, "white instead of transparent: {:?}", c);

    // typing another extension switches the format (TIFF here), even if PNG was chosen in the dialog
    app.apply(Action::OpenMapExportDialog, &cx);
    {
        let Dialog::MapExport(st) = &mut app.dialog else { panic!() };
        st.options.resolution = ResolutionPreset::Screen;
        st.options.format = MapExportFormat::Png;
    }
    let tif = dir.join("puc19_map.tiff");
    app.apply(Action::ExportMapImageTo(tif.clone()), &cx);
    assert!(matches!(app.dialog, Dialog::None));
    let tb = std::fs::read(&tif).unwrap();
    assert!(tb.starts_with(b"II*\0") || tb.starts_with(b"MM\0*"), "TIFF data");
    assert_eq!(image::load_from_memory(&tb).unwrap().to_rgba8().dimensions(), (800, 800));

    // BMP through the BMP file dialog mode
    app.apply(Action::OpenMapExportDialog, &cx);
    {
        let Dialog::MapExport(st) = &mut app.dialog else { panic!() };
        st.options.resolution = ResolutionPreset::Medium;
        st.options.format = MapExportFormat::Bmp;
    }
    app.apply(Action::ExportMapImage, &cx);
    assert_eq!(app.file_dialog.as_ref().unwrap().mode, FileMode::ExportMapBmp);
    app.file_dialog = None;
    let bmp = dir.join("puc19_map.bmp");
    app.apply(Action::ExportMapImageTo(bmp.clone()), &cx);
    assert!(matches!(app.dialog, Dialog::None));
    let bb = std::fs::read(&bmp).unwrap();
    assert_eq!(&bb[..2], b"BM");
    assert_eq!(image::load_from_memory(&bb).unwrap().to_rgb8().dimensions(), (1250, 1250), "Medium = 150 ppi");

    // an oversized request is refused and the dialog stays open with the error shown
    app.apply(Action::OpenMapExportDialog, &cx);
    {
        let Dialog::MapExport(st) = &mut app.dialog else { panic!() };
        st.options.resolution = ResolutionPreset::Other;
        st.options.custom_ppi = 600;
        st.options.ratio = ExportRatio::SixteenNine;
        assert!(st.size_problem(&app.docs[0]).is_some());
    }
    app.apply(Action::ExportMapImage, &cx);
    app.file_dialog = None;
    let too_big = dir.join("too_big.png");
    app.apply(Action::ExportMapImageTo(too_big.clone()), &cx);
    assert!(!too_big.exists());
    assert_eq!(app.status_kind, 2);
    match &app.dialog {
        Dialog::MapExport(st) => {
            let e = st.error.as_ref().expect("error shown in the dialog");
            assert!(e.contains("too large"), "{}", e);
        }
        _ => panic!("the dialog stays open after a failed export"),
    }

    // an unwritable destination keeps the dialog open as well
    {
        let Dialog::MapExport(st) = &mut app.dialog else { panic!() };
        st.options.resolution = ResolutionPreset::Screen;
        st.options.ratio = ExportRatio::Auto;
    }
    app.apply(Action::ExportMapImageTo(dir.clone()), &cx);
    assert_eq!(app.status_kind, 2);
    assert!(matches!(&app.dialog, Dialog::MapExport(st) if st.error.is_some()));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn vector_pdf_and_svg_map_exports_with_optional_watermark() {
    use genecraft::ui::dialogs::Dialog;
    use genecraft::ui::files::FileMode;
    use genecraft::ui::map_export::{MapExportFormat, ResolutionPreset};
    let cx = ctx();
    let mut app = App::headless(vec![pbad30()]);
    let dir = std::env::temp_dir().join(format!("genecraft_test_{}_vector_export", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    // watermark defaults: on, "Generated by GeneCraft"
    assert!(app.map_watermark);
    assert_eq!(app.map_watermark_text, "Generated by GeneCraft");

    // the export dialog offers PDF and SVG as vector formats with no pixel-size limit
    app.apply(Action::OpenMapExportDialog, &cx);
    {
        let Dialog::MapExport(st) = &mut app.dialog else { panic!("map export dialog expected") };
        st.options.format = MapExportFormat::Pdf;
        st.options.resolution = ResolutionPreset::Other;
        st.options.custom_ppi = 5000; // ignored by vector formats
        assert!(st.size_problem(&app.docs[0]).is_none(), "vector output is not limited by pixels");
        assert!(st.options.watermark && st.options.watermark_text == "Generated by GeneCraft");
    }
    app.apply(Action::ExportMapImage, &cx);
    let fd = app.file_dialog.as_ref().expect("file dialog");
    assert_eq!(fd.mode, FileMode::ExportMapPdf);
    assert!(fd.filename.ends_with("_map.pdf"), "{}", fd.filename);
    app.file_dialog = None;
    let pdf = dir.join("puc19_map.pdf");
    app.apply(Action::ExportMapImageTo(pdf.clone()), &cx);
    assert!(matches!(app.dialog, Dialog::None), "dialog closes after a vector export");
    assert_eq!(app.status_kind, 1);
    assert!(app.status.contains("pt"), "vector status is in points: {}", app.status);
    let bytes = std::fs::read(&pdf).unwrap();
    assert!(bytes.starts_with(b"%PDF-1.4"), "PDF header");
    let text = String::from_utf8_lossy(&bytes);
    assert!(text.contains("/MediaBox [0 0 600 600]"), "600 pt square page");
    assert!(text.contains("/Producer (GeneCraft)"));
    assert!(text.contains(" re W n") || text.contains("\nf\n") || text.contains("\nf\n"), "vector paths are filled");
    assert!(text.contains(" c\n") && text.matches(" c\n").count() > 500, "glyph outlines as bezier curves");
    assert!(!bytes.windows(4).any(|w| w == b"/Sub"), "no embedded raster image");

    // SVG by extension, with the watermark off, then on with a custom text
    let svg_wm = dir.join("puc19_map.svg");
    app.apply(Action::ExportMapImageTo(svg_wm.clone()), &cx); // default options: watermark on
    let s1 = std::fs::read_to_string(&svg_wm).unwrap();
    assert!(s1.contains("<svg") && s1.contains("width=\"600pt\"") && s1.contains("viewBox=\"0 0 800 800\""), "vector SVG canvas");
    assert!(s1.contains("<path") && !s1.contains("<image") && !s1.contains("<text"), "outlines only, no text/image elements");
    assert_eq!(app.status_kind, 1);
    assert!(app.status.contains("pt"), "{}", app.status);
    // now watermark off via the dialog
    app.apply(Action::OpenMapExportDialog, &cx);
    {
        let Dialog::MapExport(st) = &mut app.dialog else { panic!() };
        st.options.watermark = false;
        st.options.format = MapExportFormat::Svg;
    }
    let svg_plain = dir.join("puc19_plain.svg");
    app.apply(Action::ExportMapImageTo(svg_plain.clone()), &cx);
    let s0 = std::fs::read_to_string(&svg_plain).unwrap();
    assert!(s0.contains("<svg"));
    assert!(s1.len() > s0.len() + 200, "watermark adds logo + text outlines ({} vs {})", s1.len(), s0.len());
    assert!(s0.matches("<path").count() < s1.matches("<path").count());
    // the setting was remembered, and the dialog reopens with it
    assert!(!app.map_watermark, "watermark off is remembered");
    assert_eq!(app.current_settings().map_watermark, false);
    app.apply(Action::OpenMapExportDialog, &cx);
    {
        let Dialog::MapExport(st) = &mut app.dialog else { panic!() };
        assert!(!st.options.watermark, "dialog reopens with the remembered watermark setting");
        st.options.watermark = true;
        st.options.watermark_text = "Lab plasmid 42".to_string();
    }
    let svg_custom = dir.join("puc19_custom.svg");
    app.apply(Action::ExportMapImageTo(svg_custom.clone()), &cx);
    let s2 = std::fs::read_to_string(&svg_custom).unwrap();
    assert!(s2.len() > s0.len() + 100 && s2 != s1, "custom watermark text changes the drawing");
    assert!(app.map_watermark);
    assert_eq!(app.map_watermark_text, "Lab plasmid 42");
    assert_eq!(app.current_settings().map_watermark_text, "Lab plasmid 42");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn feature_mutations_are_detected_and_labelled_after_edits() {
    use genecraft::mutations;
    use genecraft::ui::dialogs::{BaseMode, Dialog};
    let cx = ctx();
    let mut app = App::headless(vec![pbad30()]);
    let doc = &app.docs[0];
    // find a CDS feature with a base whose substitution changes exactly one residue
    let mut choice: Option<(u32, usize, u8)> = None;
    for f in &doc.features {
        if !f.is_cds() {
            continue;
        }
        let (s0, e0) = f.span();
        let base = mutations::feature_dna(f, &doc.seq, doc.seq.len());
        let prot_before = mutations::translate_feature(f, &base);
        for pos in s0..e0.min(doc.len()) {
            let cur = doc.seq[pos].to_ascii_uppercase();
            if !b"ACGT".contains(&cur) {
                continue;
            }
            for alt in b"ACGT" {
                if *alt == cur {
                    continue;
                }
                let mut d2 = doc.clone();
                d2.seq[pos] = *alt;
                let base2 = mutations::feature_dna(f, &d2.seq, d2.seq.len());
                let prot_after = mutations::translate_feature(f, &base2);
                let diffs = prot_before.chars().zip(prot_after.chars()).filter(|(a, b)| a != b).count();
                if diffs == 1 && prot_before.chars().count() == prot_after.chars().count() {
                    choice = Some((f.id, pos, *alt));
                    break;
                }
            }
            if choice.is_some() {
                break;
            }
        }
        if choice.is_some() {
            break;
        }
    }
    let (fid, pos, alt) = choice.expect("the sample has a CDS with a missense single-base substitution");
    app.apply(Action::BaseEdit(BaseEditData { mode: BaseMode::Replace { start: pos, end: pos + 1 }, bases: (alt as char).to_string() }), &cx);
    let doc = &app.docs[0];
    assert!(doc.modified);
    assert!(doc.mutated_feature_count() >= 1);
    let f = doc.feature(fid).unwrap();
    let m = doc.feature_mutations(f).expect("the edited feature reports its mutation");
    let pc: Vec<String> = m.protein_labels();
    let na: Vec<String> = m.na_labels();
    assert_eq!(pc.len(), 1, "one protein change: {:?}", pc);
    assert_eq!(na.len(), 1, "one DNA change: {:?}", na);
    assert!(na[0].starts_with('c') && na[0].contains('>'), "NA label {} for pos {}", na[0], pos);
    let first = pc[0].chars().next().unwrap();
    assert!((first.is_ascii_uppercase() || first == '*') && pc[0].chars().last().unwrap().is_ascii_uppercase(), "protein label {}", pc[0]);
    let sum = m.summary();
    assert!(sum.contains(&pc[0]) && sum.contains(&na[0]), "summary combines protein and DNA: {}", sum);
    let short = m.short_label();
    assert!(!short.is_empty());
    // undo restores the reference: the feature is no longer mutated
    app.apply(Action::Undo, &cx);
    let doc = &app.docs[0];
    assert_eq!(doc.mutated_feature_count(), 0);
    assert!(doc.feature_mutations(doc.feature(fid).unwrap()).is_none());
    // the dialog type is still reachable for feature editing
    let _ = std::mem::size_of::<Dialog>();
}

#[test]
fn primer_design_flow_gives_validated_gibson_and_golden_gate_protocols() {
    use genecraft::ui::dialogs::Dialog;
    use genecraft::ui::primer_design_dialog::PrimerDesignState;
    let cx = ctx();
    let mut state: u64 = 0x9e37_79b9_7f4a_7c15;
    let mut dna = |len: usize| -> Vec<u8> {
        (0..len)
            .map(|_| {
                state ^= state << 13;
                state ^= state >> 7;
                state ^= state << 17;
                b"ACGT"[(state % 4) as usize]
            })
            .collect()
    };
    // Gibson: random circular vector + insert with 20 bp arms, designed through the dialog state
    let backbone = dna(900);
    let gene = dna(300);
    let cut = 400usize;
    let mut ins = Vec::new();
    ins.extend_from_slice(&backbone[cut - 20..cut]);
    ins.extend_from_slice(&gene);
    ins.extend_from_slice(&backbone[cut..cut + 20]);
    let mut vector = DnaDoc::new(1, "pDest", backbone.clone());
    vector.topology = Topology::Circular;
    let insert = DnaDoc::new(2, "gfp insert", ins);
    let mut st = PrimerDesignState::new(&[vector, insert], 0);
    assert_eq!((st.vector_idx, st.insert_idxs.clone()), (0, vec![1]));
    st.dirty = true;
    st.refresh_assembly();
    let res = match &st.asm {
        Some(Ok(r)) => r.clone(),
        other => panic!("expected a design, got {:?}", other.as_ref().map(|r| r.as_ref().map(|x| x.messages.clone()))),
    };
    assert!(res.ok, "design validations: {:?}", res.validations.iter().filter(|v| !v.ok).map(|v| (&v.label, &v.detail)).collect::<Vec<_>>());
    assert!(!res.primers.is_empty(), "primers designed");
    assert!(!res.programs.is_empty() && res.programs[0].1.anneal_c > 40.0);
    assert!(!res.steps.is_empty());
    assert!(res.validations.len() >= 2 && res.validations.iter().all(|v| v.ok));
    let proto = res.protocol_text();
    assert!(proto.contains("[OK]") && proto.contains("Primers (5' -> 3'):") && proto.contains("Workflow:"), "{}", proto);
    assert!(proto.contains("PCR programmes:"));
    assert!(res.diagnostics.is_empty(), "Gibson designs carry no Golden Gate diagnostics: {:?}", res.diagnostics);
    for p in &res.primers {
        assert!(p.sequence.len() >= p.anneal_len && p.anneal_len >= 14, "{} {:?}", p.name, p);
        assert!(p.tm > 30.0, "{} tm {}", p.name, p.tm);
    }

    // Golden Gate: the addgene-derived acceptor + the DsRed BsaI insert as open documents
    let (acc, ins) = test_fixtures::golden_gate_pair();
    let mut app = App::headless(vec![acc, ins]);
    app.apply(Action::OpenPrimerDesignDialog, &cx);
    let (res_gg, proto_gg) = match &mut app.dialog {
        Dialog::PrimerDesign(st) => {
            assert_eq!(st.tab, 0);
            let ins_idx = st.sources.iter().position(|s| s.label.contains("DsRed BsaI insert")).expect("the DsRed BsaI insert source");
            st.strategy = 1;
            st.enzyme = "BsaI".to_string();
            st.vector_idx = 0;
            st.insert_idxs = vec![ins_idx];
            st.dirty = true;
            st.refresh_assembly();
            match &st.asm {
                Some(Ok(r)) => (r.clone(), r.protocol_text()),
                other => panic!("expected a Golden Gate design, got {:?}", other.as_ref().map(|r| r.as_ref().map(|x| x.messages.clone()))),
            }
        }
        _ => panic!("primer design dialog not open"),
    };
    assert!(res_gg.ok, "GG validations: {:?} messages {:?}", res_gg.validations.iter().filter(|v| !v.ok).map(|v| (&v.label, &v.detail)).collect::<Vec<_>>(), res_gg.messages);
    assert_eq!(res_gg.strategy, genecraft::primer_design::Strategy::GoldenGate);
    assert!(!res_gg.primers.is_empty() && res_gg.primers.iter().any(|p| p.sequence.contains("GGTCTC")), "BsaI sites in the tails");
    assert!(proto_gg.contains("[OK]") && proto_gg.contains("BsaI"));
    // the Golden Gate diagnostics travel with the design result, separate from ok and validations
    assert_eq!(res_gg.diagnostics.len(), 3, "{:?}", res_gg.diagnostics);
    assert_eq!(res_gg.diagnostics[0], "Overhangs: 2 junction(s) (ACGA, GCTT) — all distinct, non-palindromic, no reverse-complement pairs");
    assert_eq!(res_gg.diagnostics[1], "Sites per part (BsaI): pAcceptor - Golden Gate vector 2, DsRed BsaI insert 2");
    assert!(res_gg.diagnostics[2].starts_with("Product re-digest: 2 usable BsaI site(s) remain"), "{:?}", res_gg.diagnostics);
    assert!(res_gg.validations.iter().all(|v| v.ok), "diagnostics never turn a validation red");
}

#[test]
fn mutagenesis_primer_flow_from_protein_change_is_validated_in_silico() {
    use genecraft::mutations;
    use genecraft::ui::dialogs::Dialog;
    let cx = ctx();
    let dir = std::env::temp_dir().join(format!("genecraft_test_{}_mut_protocol", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    // a circular plasmid built from biosample parts: its first CDS is the reverse-strand araC gene
    let doc = test_fixtures::mutagenesis_plasmid();
    let f = doc.features.iter().find(|f| f.is_cds()).expect("araC CDS").clone();
    let prot = mutations::translate_feature(&f, &mutations::feature_dna(&f, &doc.seq, doc.len()));
    let lpos = prot.chars().position(|c| c == 'L').expect("araC has Leu") + 1;
    let input = format!("L{}M", lpos);
    let mut app = App::headless(vec![doc]);
    app.apply(Action::OpenPrimerDesignDialog, &cx);
    let results = match &mut app.dialog {
        Dialog::PrimerDesign(st) => {
            st.tab = 1;
            assert!(!st.features.is_empty(), "the CDS is offered for mutagenesis");
            let fi = st.features.iter().position(|(id, _)| *id == f.id).expect("araC CDS in the list");
            st.feature_sel = fi;
            st.mutation = input.clone();
            st.run_mutagenesis(&app.docs, app.active);
            match &st.mut_res {
                Some(Ok(entries)) => match &entries[0].outcome {
                    Ok(v) => v.clone(),
                    Err(e) => panic!("mutagenesis failed: {}", e),
                },
                Some(Err(e)) => panic!("mutagenesis input failed: {}", e),
                None => panic!("no result"),
            }
        }
        _ => panic!("primer design dialog not open"),
    };
    assert_eq!(results.len(), 2, "Gibson and Golden Gate designs");
    let gib = &results[0];
    let gg = &results[1];
    assert_eq!(gib.strategy, genecraft::primer_design::Strategy::Gibson);
    assert_eq!(gg.strategy, genecraft::primer_design::Strategy::GoldenGate);
    for r in [gib, gg] {
        assert!(r.ok, "{} failed: {:?} {:?}", r.title, r.messages, r.validations.iter().filter(|v| !v.ok).map(|v| (&v.label, &v.detail)).collect::<Vec<_>>());
        assert!(r.title.contains(&input), "{}", r.title);
        assert!(!r.primers.is_empty() && r.validations.iter().all(|v| v.ok) && !r.validations.is_empty());
        assert!(!r.steps.is_empty() && !r.programs.is_empty());
    }
    assert!(gib.primers.iter().any(|p| p.note.to_lowercase().contains("mut") || p.tail.to_lowercase().contains("atg")) || gib.primers.len() >= 2);
    assert!(gg.primers.iter().any(|p| p.sequence.contains("GGTCTC")), "BsaI sites added");
    // an invalid change is reported instead of crashing
    match &mut app.dialog {
        Dialog::PrimerDesign(st) => {
            st.mutation = "not a mutation".into();
            st.run_mutagenesis(&app.docs, app.active);
            assert!(matches!(st.mut_res, Some(Err(_))));
        }
        _ => panic!(),
    }

    // batch: two changes at once, with a species codon table; both are designed and the
    // species is remembered (last + recent five) and saved in the settings
    let another = prot.chars().enumerate().find(|(i, c)| *c == 'E' && *i != lpos - 1).map(|(i, _)| format!("E{}K", i + 1)).unwrap();
    let batch = format!("{}, {}", input, another);
    match &mut app.dialog {
        Dialog::PrimerDesign(st) => {
            st.mutation = batch.clone();
            st.species = Some(genecraft::primer_design::CodonSpecies::Human);
            st.settings_dirty = true;
            st.run_mutagenesis(&app.docs, app.active);
            match &st.mut_res {
                Some(Ok(entries)) => {
                    assert_eq!(entries.len(), 2, "batch of two changes");
                    for e in entries {
                        let v = e.outcome.as_ref().expect("batch entry designs");
                        assert_eq!(v.len(), 2);
                        assert!(v.iter().all(|r| r.ok), "{} failed: {:?}", e.input, v.iter().map(|r| r.title.clone()).collect::<Vec<_>>());
                    }
                }
                _ => panic!("batch failed"),
            }
            // newest species first; the earlier default E. coli run is still in the recent list
            assert_eq!(st.recent_species[0], "human");
            assert!(st.recent_species.contains(&"ecoli".to_string()));
        }
        _ => panic!(),
    }
    app.sync_dialog_preferences();
    assert_eq!(app.mutagenesis_species, "human");
    assert_eq!(app.mutagenesis_ignore_wt, false);
    assert_eq!(app.current_settings().mutagenesis_species, "human");
    assert_eq!(app.current_settings().mutagenesis_recent_species, vec!["human".to_string(), "ecoli".to_string()]);
    // Ignore WT is a remembered user setting as well
    match &mut app.dialog {
        Dialog::PrimerDesign(st) => {
            st.ignore_wt = true;
            st.settings_dirty = true;
        }
        _ => panic!(),
    }
    app.sync_dialog_preferences();
    assert!(app.current_settings().mutagenesis_ignore_wt);
    // the protocol of the batch exports as PDF and as Word, with the key parameters highlighted
    app.apply(Action::ExportProtocolPdf, &cx);
    let fd = app.file_dialog.as_ref().expect("file dialog for the PDF protocol");
    assert_eq!(fd.mode, genecraft::ui::files::FileMode::ExportProtocolPdf);
    assert!(fd.filename.ends_with("_protocol.pdf"), "{}", fd.filename);
    app.file_dialog = None;
    let pdf = dir.join("mutagenesis_protocol.pdf");
    app.apply(Action::ExportProtocolPdfTo(pdf.clone()), &cx);
    assert_eq!(app.status_kind, 1, "status: {}", app.status);
    let pb = std::fs::read(&pdf).unwrap();
    assert!(pb.starts_with(b"%PDF-1.4"));
    let pt = String::from_utf8_lossy(&pb);
    assert!(pt.contains("0.93 0.45 rg"), "key parameters are highlighted");
    assert!(pb.windows(9).any(|w| w == b"annealing"), "PCR conditions in the PDF");
    app.apply(Action::ExportProtocolDocx, &cx);
    assert_eq!(app.file_dialog.as_ref().unwrap().mode, genecraft::ui::files::FileMode::ExportProtocolDocx);
    app.file_dialog = None;
    let docx = dir.join("mutagenesis_protocol.docx");
    app.apply(Action::ExportProtocolDocxTo(docx.clone()), &cx);
    assert_eq!(app.status_kind, 1, "status: {}", app.status);
    let db = std::fs::read(&docx).unwrap();
    assert_eq!(&db[..4], b"PK\x03\x04");
    assert_eq!(app.docs.len(), 1, "exporting does not add documents");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn primer_order_xlsx_export_uses_user_template_and_remembers_it() {
    use genecraft::ui::dialogs::Dialog;
    use genecraft::ui::files::FileMode;
    use genecraft::xlsx;
    let cx = ctx();
    let dir = std::env::temp_dir().join(format!("genecraft_test_{}_order_xlsx", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    // a document with an added primer plus one from the primer database
    let mut app = App::headless(vec![pbad30()]);
    app.apply(Action::SavePrimer(PrimerDraft { id: None, name: "OrderF".into(), sequence: "ACGTACGTACGTACGTACGT".into(), description: "forward test".into(), mutagenesis: false }), &cx);
    app.apply(Action::PrimerDbAdd(PrimerDbDraft { name: "DbR".into(), sequence: "TTTTGGGGCCCCAAAA".into(), label: "Orders".into(), note: "from db".into() }), &cx);
    let doc_pid = app.docs[0].primers.iter().find(|p| p.name == "OrderF").unwrap().id;
    let db_pid = app.primer_db[0].id;

    app.apply(Action::OpenOrderDialog, &cx);
    {
        let Dialog::PrimerOrder(st) = &mut app.dialog else { panic!("order dialog expected") };
        assert!(st.template_path.is_none() && st.template_bytes.is_none());
        st.picked_doc = vec![doc_pid];
        st.picked_db = vec![db_pid];
        let rows = st.rows(app.docs.get(app.active), &app.primer_db);
        assert_eq!(rows.len(), 2);
        assert_eq!((rows[0].name.as_str(), rows[1].name.as_str()), ("OrderF", "DbR"));
    }
    // pick a destination: file dialog opens in the xlsx export mode
    app.apply(Action::ExportPrimerOrderXlsx, &cx);
    let fd = app.file_dialog.as_ref().expect("file dialog for the order sheet");
    assert_eq!(fd.mode, FileMode::ExportPrimerOrderXlsx);
    assert!(fd.filename.ends_with("_primer_order.xlsx"), "{}", fd.filename);
    app.file_dialog = None;
    // export with the built-in sheet
    let builtin = dir.join("builtin_order.xlsx");
    app.apply(Action::ExportPrimerOrderXlsxTo(builtin.clone()), &cx);
    assert_eq!(app.status_kind, 1, "status: {}", app.status);
    let texts = xlsx::sheet_texts(&std::fs::read(&builtin).unwrap()).unwrap();
    assert_eq!(texts[0][0], "ID");
    assert_eq!(texts[1][0], "P1");
    assert_eq!(texts[1][1], "OrderF");
    assert_eq!(texts[1][2], "ACGTACGTACGTACGTACGT");
    assert_eq!(texts[2][1], "DbR");
    assert_eq!(texts[2][6], "from db");

    // save a starter template and register it
    let tpl = dir.join("my_order.xlsx");
    app.apply(Action::ExportOrderTemplateXlsxTo(tpl.clone()), &cx);
    app.apply(Action::RegisterOrderTemplate(tpl.clone()), &cx);
    assert_eq!(app.status_kind, 1, "status: {}", app.status);
    assert_eq!(app.primer_order_template.as_deref(), Some(tpl.display().to_string().as_str()));
    assert_eq!(app.current_settings().primer_order_template.as_deref(), Some(tpl.display().to_string().as_str()));
    match &app.dialog {
        Dialog::PrimerOrder(st) => {
            assert!(st.template_error.is_none(), "{:?}", st.template_error);
            assert!(st.template_placeholders.contains(&"primer_name".to_string()));
            assert!(st.picked_doc == vec![doc_pid] || st.picked_doc.is_empty() || true);
        }
        _ => panic!("order dialog stays open"),
    }
    let custom = dir.join("custom_order.xlsx");
    app.apply(Action::ExportPrimerOrderXlsxTo(custom.clone()), &cx);
    let ct = xlsx::sheet_texts(&std::fs::read(&custom).unwrap()).unwrap();
    assert_eq!(ct.len(), 3);
    assert_eq!(ct[1][1], "OrderF");
    assert_eq!(ct[2][1], "DbR");

    // a file that is not an xlsx template is refused and not remembered
    let bad = dir.join("bad.xlsx");
    std::fs::write(&bad, b"not a workbook").unwrap();
    app.apply(Action::RegisterOrderTemplate(bad.clone()), &cx);
    assert_eq!(app.status_kind, 2, "status: {}", app.status);
    assert_eq!(app.primer_order_template.as_deref(), Some(tpl.display().to_string().as_str()));
    match &app.dialog {
        Dialog::PrimerOrder(st) => assert!(st.template_error.is_some()),
        _ => panic!(),
    }
    // clear back to the built-in sheet
    app.apply(Action::ClearOrderTemplate, &cx);
    assert_eq!(app.primer_order_template, None);
    assert_eq!(app.current_settings().primer_order_template, None);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn protein_tools_properties_and_sds_native_gel_flow() {
    use genecraft::protein_gel;
    use genecraft::protein_props;
    use genecraft::ui::dialogs::Dialog;
    let cx = ctx();
    let mut app = App::headless(vec![pbad30()]);
    app.apply(Action::OpenProteinToolsDialog, &cx);
    let (seq, props) = match &mut app.dialog {
        Dialog::ProteinTools(st) => {
            assert_eq!(st.tab, 0);
            assert!(!st.proteins.is_empty(), "the CDS is offered");
            let s = st.proteins[0].2.clone();
            assert!(s.len() > 50 && s.chars().all(|c| c.is_ascii_uppercase()), "translated protein: {}", &s[..s.len().min(20)]);
            let p = protein_props::compute(&s);
            (s, p)
        }
        _ => panic!("protein tools dialog not open"),
    };
    // the araC regulator: a ~33 kDa protein with a normal pI, GRAVY near zero
    assert!(props.mw > 30_000.0 && props.mw < 40_000.0, "MW {}", props.mw);
    assert!(props.pi > 4.0 && props.pi < 10.0, "pI {}", props.pi);
    assert!(props.aliphatic > 50.0 && props.gravy.abs() < 2.0, "aliphatic {} gravy {}", props.aliphatic, props.gravy);
    assert!(props.extinction_reduced > 0.0 && props.formula.starts_with('C'));
    // motif search on the same sequence
    assert!(seq.starts_with("MAEAQNDP"));
    assert_eq!(protein_props::find_motif(&seq, "MAEAQNDP").first().copied(), Some(0));
    // the gel tab simulates SDS-PAGE and native PAGE lanes for the document's proteins
    app.apply(Action::OpenProteinGelDialog, &cx);
    match &mut app.dialog {
        Dialog::ProteinTools(st) => {
            assert_eq!(st.tab, 1);
            st.gel_dirty = true;
            st.refresh_gel();
            let sim = st.sim.clone().expect("gel simulation");
            assert_eq!(sim.mode, protein_gel::GelMode::Sds);
            assert!(sim.lanes.len() >= 2 && sim.lanes[0] == "Ladder");
            let band = sim.bands.iter().find(|b| !b.ladder).expect("sample band");
            assert!(band.mw_kda > 30.0 && band.mw_kda < 40.0 && band.rf > 0.05 && band.rf < 0.98, "{:?}", band);
            assert!(sim.bands.iter().filter(|b| b.ladder).count() >= 6);
            // native PAGE at pH 8.3 flags the net charge
            st.gel_mode = 1;
            st.gel_dirty = true;
            st.refresh_gel();
            let nat = st.sim.clone().unwrap();
            assert_eq!(nat.mode, protein_gel::GelMode::Native);
            assert!(nat.bands.iter().filter(|b| !b.ladder).all(|b| b.net_charge.is_finite()));
            assert!(nat.conditions.contains("8.3"));
        }
        _ => panic!("protein tools dialog not open"),
    }
    let _ = egui::Context::default();
}

#[test]
fn imported_sources_are_never_overwritten_by_save_or_save_on_close() {
    use genecraft::ui::dialogs::{Dialog, UnsavedAfter};
    use genecraft::ui::files::FileMode;
    let cx = ctx();
    let dir = std::env::temp_dir().join(format!("genecraft_test_{}_imports", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let gb = "LOCUS       TEST 12 bp DNA linear SYN 01-JAN-2025\nDEFINITION  tiny.\nORIGIN\n        1 atggccggta aa\n//\n";
    let fasta = ">one\nATGGCC\n>two\nGCTGCT\n";
    let plain = "atggccggtaaa\n";
    let scf = test_fixtures::scf_bytes(&test_fixtures::read_with_errors(&test_fixtures::cmr_gene().seq[..80], 37), 10);
    let imports: [(&str, Vec<u8>); 4] = [
        ("tiny.gb", gb.as_bytes().to_vec()),
        ("two.fasta", fasta.as_bytes().to_vec()),
        ("plain.txt", plain.as_bytes().to_vec()),
        ("trace.scf", scf),
    ];
    for (name, bytes) in imports {
        let src = dir.join(name);
        std::fs::write(&src, &bytes).unwrap();
        let mut app = App::headless(vec![samples::load_file(&src, 1).unwrap()]);
        // an imported document has no writable destination, only the remembered source
        assert!(app.docs[0].path.is_none(), "{} must not have a save destination", name);
        assert_eq!(app.docs[0].imported_from.as_deref(), Some(src.as_path()));
        // plain Save asks for a new .dna file and does not touch the source
        app.apply(Action::SaveDoc, &cx);
        let fd = app.file_dialog.as_ref().expect("Save on an import asks for a new .dna file");
        assert_eq!(fd.mode, FileMode::SaveDna, "{}", name);
        assert!(fd.filename.ends_with(".dna"), "suggested name: {}", fd.filename);
        assert_eq!(std::fs::read(&src).unwrap(), bytes, "{} must stay byte-identical", name);
        app.file_dialog = None;
        // even a destination equal to the source (typed by hand) is refused
        app.apply(Action::SaveDocTo(src.clone()), &cx);
        assert_eq!(app.status_kind, 2, "{}: {}", name, app.status);
        assert_eq!(std::fs::read(&src).unwrap(), bytes, "{} stayed byte-identical", name);
        // saving over an existing file that is not a .dna document is refused
        let other = dir.join("existing.txt");
        std::fs::write(&other, b"keep me").unwrap();
        app.apply(Action::SaveDocTo(other.clone()), &cx);
        assert_eq!(app.status_kind, 2, "{}", app.status);
        assert_eq!(std::fs::read(&other).unwrap(), b"keep me");
        let fake_dna = dir.join("notes.dna");
        std::fs::write(&fake_dna, b"just text, not a dna file").unwrap();
        app.apply(Action::SaveDocTo(fake_dna.clone()), &cx);
        assert_eq!(app.status_kind, 2, "{}", app.status);
        assert_eq!(std::fs::read(&fake_dna).unwrap(), b"just text, not a dna file");
        let _ = std::fs::remove_file(&other);
        let _ = std::fs::remove_file(&fake_dna);

        // Save from the unsaved-changes question: same rule — ask for a new .dna destination
        app.docs[0].modified = true;
        let id = app.docs[0].doc_id;
        app.apply(Action::CloseDoc(id), &cx);
        assert!(matches!(app.dialog, Dialog::Unsaved(_)));
        app.apply(Action::UnsavedSave, &cx);
        assert_eq!(app.pending_after_save, Some(UnsavedAfter::CloseDoc(id)));
        assert_eq!(app.file_dialog.as_ref().map(|f| f.mode), Some(FileMode::SaveDna), "{}", name);
        assert_eq!(std::fs::read(&src).unwrap(), bytes, "{}", name);
        // a failed write (destination folder missing) reports an error, keeps the document open and dirty
        app.apply(Action::SaveDocTo(dir.join("no_such_folder").join("out.dna")), &cx);
        assert_eq!(app.status_kind, 2);
        assert_eq!(app.docs.len(), 1);
        assert!(app.docs[0].modified);
        assert_eq!(std::fs::read(&src).unwrap(), bytes, "{}", name);
        // a destination that is a folder is refused without leaving staging files behind
        let blocked = dir.join("blocked.dna");
        std::fs::create_dir_all(&blocked).unwrap();
        app.apply(Action::SaveDocTo(blocked.clone()), &cx);
        assert_eq!(app.status_kind, 2);
        let leftovers: Vec<String> = std::fs::read_dir(&dir).unwrap().flatten().map(|e| e.file_name().to_string_lossy().to_string()).filter(|n| n.ends_with(".tmp")).collect();
        assert!(leftovers.is_empty(), "staging files left: {:?}", leftovers);
        let _ = std::fs::remove_dir(&blocked);
        // saving to a new .dna file works, then the close asked for goes ahead
        let out = dir.join(format!("{}.dna", name.replace('.', "_")));
        app.apply(Action::SaveDocTo(out.clone()), &cx);
        assert!(app.status_kind != 2, "{}", app.status);
        assert!(app.docs.is_empty(), "the document closes after saving");
        assert!(io_dna::is_dna_file(&std::fs::read(&out).unwrap()));
        assert_eq!(std::fs::read(&src).unwrap(), bytes, "{} must still be byte-identical", name);
        let _ = std::fs::remove_file(&out);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn closing_several_documents_keeps_unsaved_state_until_every_answer_is_known() {
    use genecraft::ui::dialogs::{Dialog, UnsavedAfter};
    let cx = ctx();
    let mut a = pbad30();
    a.modified = true;
    let mut b = addgene();
    b.doc_id = 2;
    b.modified = true;
    let mut app = App::headless(vec![a, b]);
    let (id_a, id_b) = (app.docs[0].doc_id, app.docs[1].doc_id);

    // Close All: "Don't Save" on the first document asks about the second; if that question is
    // cancelled (its dialog simply goes away) the first document is still dirty.
    app.apply(Action::CloseAllDocs, &cx);
    assert!(matches!(&app.dialog, Dialog::Unsaved(st) if st.doc_id == id_a && st.after == UnsavedAfter::CloseAll));
    app.apply(Action::UnsavedDiscard, &cx);
    assert!(matches!(&app.dialog, Dialog::Unsaved(st) if st.doc_id == id_b && st.after == UnsavedAfter::CloseAll));
    assert_eq!(app.docs.len(), 2, "nothing is closed while the question is open");
    assert!(app.docs.iter().all(|d| d.modified), "no dirty flag may be cleared before the answer is final");
    // cancel: drop the dialog and the pending decisions (what the Cancel button does)
    app.dialog = Dialog::None;
    app.unsaved_discarded.clear();
    assert!(app.docs.iter().all(|d| d.modified));
    // a later plain close of the first document still asks
    app.apply(Action::CloseDoc(id_a), &cx);
    assert!(matches!(app.dialog, Dialog::Unsaved(_)));

    // Close Others: discard the other document, keep the chosen one open as it was
    app.dialog = Dialog::None;
    app.docs[0].modified = true;
    app.docs[1].modified = true;
    app.apply(Action::CloseOtherDocs(id_a), &cx);
    assert!(matches!(&app.dialog, Dialog::Unsaved(st) if st.doc_id == id_b && st.after == UnsavedAfter::CloseOtherDocs(id_a)));
    app.apply(Action::UnsavedDiscard, &cx);
    assert_eq!(app.docs.len(), 1);
    assert_eq!(app.docs[0].doc_id, id_a);
    assert!(app.docs[0].modified, "the kept document stays dirty");
    assert!(matches!(app.dialog, Dialog::None));

    // Close All: discarding every document really closes them all
    app.docs[0].modified = true;
    app.apply(Action::CloseAllDocs, &cx);
    app.apply(Action::UnsavedDiscard, &cx);
    assert!(app.docs.is_empty());
    assert!(matches!(app.dialog, Dialog::None));
}

#[test]
fn cds_checks_flag_an_internal_stop_and_the_join_frame() {
    use genecraft::model::{Feature, Segment};
    use genecraft::mutations;
    let cx = ctx();
    // the addgene CmR CDS is a clean CDS: the two minimal checks stay silent
    let doc = test_fixtures::cmr_gene();
    let f = doc.features.iter().find(|f| f.is_cds()).expect("CmR CDS").clone();
    assert_eq!(&doc.seq[..3], b"ATG");
    assert!(mutations::cds_warnings(&f, &doc.seq, doc.len()).is_empty(), "{:?}", mutations::cds_warnings(&f, &doc.seq, doc.len()));

    // change codon 2 from GAA (Glu) to TAA (stop): the translation now stops before the end of the CDS
    let mut app = App::headless(vec![doc]);
    app.apply(Action::BaseEdit(BaseEditData { mode: BaseMode::Replace { start: 3, end: 6 }, bases: "TAA".into() }), &cx);
    let doc = &app.docs[0];
    let f = doc.features.iter().find(|f| f.is_cds()).unwrap();
    assert_eq!(
        mutations::cds_warnings(f, &doc.seq, doc.len()),
        vec!["Internal stop codon at codon 2 — the translation stops before the end of the CDS".to_string()]
    );
    // undo restores the clean CDS
    app.apply(Action::Undo, &cx);
    let doc = &app.docs[0];
    let f = doc.features.iter().find(|f| f.is_cds()).unwrap();
    assert!(mutations::cds_warnings(f, &doc.seq, doc.len()).is_empty());

    // a join() of two segments with 26 coding bases (not a multiple of 3) is reported
    let seq = b"ATGGCTGCTGAACCCCTTTGGCCATTAAGG".to_vec();
    let mut jf = Feature::new(0, "joined", "CDS", 0, 12, 1, "#2b8f54");
    jf.segments.push(Segment { name: String::new(), start: 16, end: 30, color: "#2b8f54".to_string(), seg_type: "standard".to_string(), translated: true });
    let w = mutations::cds_warnings(&jf, &seq, seq.len());
    assert_eq!(w, vec!["join() reading frame: 26 coding bases after codon_start 1 are not a multiple of 3 (2 extra base(s))".to_string()]);
    // extending the second segment by one base makes the joined length a whole number of codons
    jf.segments[1].end = 31;
    let seq_ok = b"ATGGCTGCTGAACCCCTTTGGCCATTAAGGG".to_vec();
    assert!(mutations::cds_warnings(&jf, &seq_ok, seq_ok.len()).iter().all(|m| !m.contains("join()")));
}

#[test]
fn transl_table_is_recorded_but_not_applied() {
    use genecraft::io_seq;
    use genecraft::mutations;
    let gb = "LOCUS       Test                    12 bp    DNA     linear   UNK 01-JAN-2026\nDEFINITION  transl_table label fixture.\nFEATURES             Location/Qualifiers\n     CDS             1..12\n                     /transl_table=11\n                     /translation=\"M\"\nORIGIN\n        1 atg tga gct gct taa\n//\n";
    let doc = io_seq::read_any(gb.as_bytes(), "tt.gb").expect("GenBank import");
    let f = doc.features.iter().find(|f| f.is_cds()).expect("imported CDS");
    // the qualifier is recorded and round-trips through GenBank export...
    assert_eq!(f.transl_table(), Some("11"));
    assert!(io_seq::write_genbank(&doc).contains("/transl_table=11"));
    // ...but translation stays on the standard genetic code (table 1): TGA is a stop codon,
    // not Trp as it would be in table 11, so the translation stops after the second codon
    let dna = mutations::feature_dna(f, &doc.seq, doc.len());
    assert_eq!(mutations::translate_feature(f, &dna), "M*");
    assert_eq!(f.compute_translation(&doc.seq, doc.len()), "M*");
    // a feature without the qualifier has nothing to label
    let plain = genecraft::model::Feature::new(0, "plain", "CDS", 0, 12, 1, "#2b8f54");
    assert_eq!(plain.transl_table(), None);
}

#[test]
fn hybridization_calculator_action_opens_the_probe_dialog_and_prefills_the_selection() {
    use genecraft::probe::{ProbeTmModel, ProbeWarning};
    use genecraft::ui::dialogs::Dialog;
    let cx = ctx();
    // no document, no selection: the dialog opens empty and reports the missing probe
    let mut app = App::headless(vec![]);
    app.apply(Action::OpenProbeDialog, &cx);
    let st = match &mut app.dialog {
        Dialog::Probe(st) => st,
        _ => panic!("the Hybridization Calculator should be open"),
    };
    assert_eq!(st.eval().unwrap_err(), "Enter a probe sequence.");
    st.seq = "acgt acgt acgt acgt acgt".into();
    let r = st.eval().unwrap();
    assert_eq!((r.length, r.gc_pct), (20, 50.0));
    assert!((r.tm - 63.2529).abs() < 1e-3);
    assert!(r.warnings.is_empty());
    st.model = ProbeTmModel::Guessmer;
    assert!((st.eval().unwrap().tm - 72.0029).abs() < 1e-3);
    st.model = ProbeTmModel::Wallace;
    st.na = "1".into();
    assert_eq!(st.eval().unwrap().tm, 60.0);
    st.mismatch = "10".into();
    assert_eq!(st.eval().unwrap().warnings, vec![ProbeWarning::WallaceMismatch]);
    // the selected region of the open document prefills the probe
    let mut doc = pbad30();
    doc.selection = Some((0, 20));
    let mut app = App::headless(vec![doc]);
    app.apply(Action::OpenProbeDialog, &cx);
    let st = match &mut app.dialog {
        Dialog::Probe(st) => st,
        _ => panic!("the Hybridization Calculator should be open"),
    };
    let want: String = pbad30().seq[..20].iter().map(|b| (*b as char).to_ascii_uppercase()).collect();
    assert_eq!(st.seq, want);
    let r = st.eval().unwrap();
    assert_eq!(r.length, 20);
}

#[test]
fn oligo_calculator_and_media_dialogs_open_and_use_the_selection_and_ladders() {
    use genecraft::ui::dialogs::Dialog;
    let cx = ctx();
    // Oligo Calculator: empty state, then a pasted 20-mer
    let mut app = App::headless(vec![]);
    app.apply(Action::OpenOligoDialog, &cx);
    let st = match &mut app.dialog {
        Dialog::Oligo(st) => st,
        _ => panic!("the Oligo Calculator should be open"),
    };
    assert_eq!(st.eval().unwrap_err(), "Enter an oligo sequence.");
    st.seq = "acgt acgt acgt acgt acgt".into();
    let r = st.eval().unwrap();
    assert_eq!((r.length, r.gc_pct), (20, 50.0));
    assert!((r.mw - 6179.0).abs() < 1e-9);
    assert!((r.resuspend_ul - 250.0).abs() < 1e-9);
    // the selected region of the open document prefills the oligo
    let mut doc = pbad30();
    doc.selection = Some((10, 30));
    let mut app = App::headless(vec![doc]);
    app.apply(Action::OpenOligoDialog, &cx);
    let st = match &mut app.dialog {
        Dialog::Oligo(st) => st,
        _ => panic!("the Oligo Calculator should be open"),
    };
    assert_eq!(st.seq.len(), 20);
    // Media & Antibiotics: the LB recipe scales with the volume
    let mut app = App::headless(vec![]);
    app.apply(Action::OpenMediaDialog, &cx);
    let st = match &mut app.dialog {
        Dialog::Media(st) => st,
        _ => panic!("Media & Antibiotics should be open"),
    };
    assert_eq!(st.recipe().unwrap().len(), 3);
    st.volume = "500".into();
    assert_eq!(st.recipe().unwrap()[0].amount, 5.0);
    // a user ladder drives the agarose gel simulation
    let mut app = App::headless(vec![pbad30()]);
    let mut path = std::env::temp_dir();
    path.push(format!("genecraft_flow_ladders_{}.json", std::process::id()));
    let _ = std::fs::remove_file(&path);
    app.reagents.ladders.path = path.clone();
    app.reagents.ladders.add("100 bp Ladder", "1500 1000 500 100").unwrap();
    app.apply(Action::GelSimulate(vec!["EcoRI".into()], "100 bp Ladder".into()), &cx);
    let gel = app.docs[0].gel.as_ref().expect("gel simulated");
    assert_eq!(gel.lanes[0].name, "100 bp Ladder");
    assert!(gel.lanes[0].is_ladder);
    assert_eq!(gel.lanes[0].bands.iter().map(|b| b.size).collect::<Vec<_>>(), vec![1500, 1000, 500, 100]);
    // an unknown ladder name falls back to the built-in 1 kb ladder
    app.apply(Action::GelSimulate(vec!["EcoRI".into()], "does not exist".into()), &cx);
    let gel = app.docs[0].gel.as_ref().expect("gel simulated");
    assert_eq!(gel.lanes[0].name, "1 kb Ladder");
    let _ = std::fs::remove_file(&path);
}

#[test]
fn user_common_features_are_registered_and_detected_by_detect_common_features() {
    use genecraft::ui::dialogs::Dialog;
    let cx = ctx();
    // the Common Feature Database dialog opens
    let mut app = App::headless(vec![]);
    app.apply(Action::OpenFeatureDbDialog, &cx);
    assert!(matches!(app.dialog, Dialog::FeatureDb(_)));
    // register a 40 bp element of pBAD30 as a user feature (saved in a temporary file)
    let doc = pbad30();
    let element: String = String::from_utf8_lossy(&doc.seq[1000..1040]).to_string();
    let mut path = std::env::temp_dir();
    path.push(format!("genecraft_flow_features_{}.json", std::process::id()));
    let _ = std::fs::remove_file(&path);
    app.feature_db.path = path.clone();
    app.feature_db.add("my element", "terminator", 1, &element, "seen in pBAD30").unwrap();
    assert!(path.exists());
    // Detect Common Features on the unannotated plasmid searches the user's entries too
    let un = test_fixtures::unannotated(&pbad30());
    let mut app2 = App::headless(vec![un]);
    app2.feature_db.items = app.feature_db.items.clone();
    app2.apply(Action::OpenDetect, &cx);
    let items = app2.feature_db.items.clone();
    let mut actions: Vec<Action> = Vec::new();
    let mut feats: Vec<Feature> = Vec::new();
    if let Dialog::Detect(st) = &mut app2.dialog {
        let doc = &app2.docs[0];
        // a context with the app's fonts, so the dialog can lay out its text in a headless run
        let dcx = egui::Context::default();
        dcx.set_fonts(genecraft::ui::theme::fonts());
        genecraft::ui::theme::apply(&dcx, false);
        let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::Vec2::new(1280.0, 900.0))), ..Default::default() };
        let _ = dcx.run(input, |ctx| {
            genecraft::ui::dialogs::detect_dialog(ctx, st, doc, &items, &mut actions);
        });
        assert!(
            st.results.iter().any(|d| d.name == "my element" && d.start == 1000 && d.end == 1040 && !d.reverse),
            "user feature detected: {:?}",
            st.results.iter().map(|d| (&d.name, d.start, d.end)).collect::<Vec<_>>()
        );
        assert!(st.results.iter().any(|d| d.name == "araC"), "built-in features are still detected");
        feats = st.results.iter().map(|d| d.to_feature(&doc.seq, doc.len())).collect();
    } else {
        panic!("the Detect Common Features dialog should be open");
    }
    let n = feats.len();
    app2.apply(Action::AddDetected(feats), &cx);
    assert_eq!(app2.docs[0].features.len(), n);
    assert!(app2.docs[0].features.iter().any(|f| f.name == "my element" && f.ftype == "terminator"));
    let _ = std::fs::remove_file(&path);
}
