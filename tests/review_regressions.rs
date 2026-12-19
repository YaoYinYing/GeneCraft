//! Regression tests for the independent code review of GeneCraft 1.9.0 (issue #1): imported
//! sources are never overwritten by Save, geometry and derived values follow edits, format round
//! trips keep their data, protein alignment and BLAST display use the right sequences, storage
//! errors are reported, and UI inputs never panic. Run with
//! `cargo test --test review_regressions`; every check is expected to pass.
use genecraft::{
    io_dna, io_seq,
    model::*,
    online, samples,
    ui::{
        align_dialog::protein_of,
        dialogs::{BaseMode, Dialog},
        Action, App, BaseEditData,
    },
};
fn doc() -> DnaDoc {
    let mut d = DnaDoc::new(1, "demo.dna", b"ATGGCTGCTGCTGCTGCT".to_vec());
    let mut f = Feature::new(1, "demo", "CDS", 0, d.len(), 1, "#002244");
    f.set_qualifier("translation", "MAAAAA");
    d.add_feature(f);
    d
}
fn replace(app: &mut App, start: usize, end: usize, bases: &str) {
    app.apply(
        Action::BaseEdit(BaseEditData {
            mode: BaseMode::Replace { start, end },
            bases: bases.into(),
        }),
        &egui::Context::default(),
    );
}
#[test]
fn preserve_import() {
    let p = std::env::temp_dir().join(format!("review-{}-input.fasta", std::process::id()));
    let original = b">one\nATG\n>two\nGCT\n";
    use std::io::Write;
    std::fs::File::create_new(&p)
        .unwrap()
        .write_all(original)
        .unwrap();
    let mut a = App::headless(vec![samples::load_file(&p, 1).unwrap()]);
    a.apply(Action::SaveDoc, &egui::Context::default());
    let b = std::fs::read(&p).unwrap();
    std::fs::remove_file(&p).unwrap();
    assert!(
        b == original,
        "SnapGene bytes in FASTA = {}",
        io_dna::is_dna_file(&b)
    );
}
#[test]
fn first_base() {
    let mut a = App::headless(vec![doc()]);
    replace(&mut a, 0, 1, "C");
    assert_eq!(a.docs[0].features[0].segments[0].start, 0);
}
#[test]
fn entire_feature() {
    let mut a = App::headless(vec![doc()]);
    replace(&mut a, 0, 18, "ATGGCTGCTGCTGCTGCT");
    assert_eq!(a.docs[0].features.len(), 1);
}
#[test]
fn current_protein() {
    let mut a = App::headless(vec![doc()]);
    replace(&mut a, 3, 6, "TTT");
    let d = &a.docs[0];
    assert_eq!(
        String::from_utf8(protein_of(d)).unwrap(),
        d.features[0].compute_translation(&d.seq, d.len())
    );
}
#[test]
fn retain_reference() {
    let mut d = doc();
    d.replace_range(3, 6, b"TTT");
    assert_eq!(d.mutated_feature_count(), 1);
    let mut back = io_dna::read_dna(&io_dna::write_dna(&d)).unwrap();
    back.sync_feature_references();
    assert_eq!(back.mutated_feature_count(), 1);
}
#[test]
fn wrapped_delete() {
    let mut d = doc();
    d.topology = Topology::Circular;
    d.features[0].segments[0].start = 15;
    d.features[0].segments[0].end = 21;
    d.delete_range(6, 7);
    assert_eq!(d.features[0].total_len(), 6);
}
#[test]
fn wrapped_export() {
    let mut d = doc();
    d.topology = Topology::Circular;
    d.features[0].segments[0].start = 15;
    d.features[0].segments[0].end = 21;
    let s = io_seq::write_genbank(&d);
    assert!(s.contains("join(16..18,1..3)"), "{}", s);
}
#[test]
fn long_translation() {
    let mut d = doc();
    d.seq = b"GCT".repeat(60);
    d.features[0].segments[0].end = 180;
    d.features[0].set_qualifier("translation", &"A".repeat(60));
    let s = io_seq::write_genbank(&d);
    let back = io_seq::read_any(s.as_bytes(), "test.gb").unwrap();
    assert_eq!(back.features[0].translation().unwrap().len(), 60);
}
#[test]
fn protein_input() {
    let d = online::protein_fasta_doc(">test\nMELPQFGK\n", "test.fa").unwrap();
    assert_eq!(protein_of(&d), d.seq);
}
#[test]
fn cancel_close_all() {
    let mut d = doc();
    d.modified = true;
    let mut e = d.clone();
    e.doc_id = 2;
    let mut a = App::headless(vec![d, e]);
    let c = egui::Context::default();
    a.apply(Action::CloseAllDocs, &c);
    a.apply(Action::UnsavedDiscard, &c);
    assert!(matches!(a.dialog, Dialog::Unsaved(_)));
    a.dialog = Dialog::None;
    assert!(a.docs.iter().all(|d| d.modified));
}
#[test]
fn search_after_edit() {
    let mut a = App::headless(vec![doc()]);
    a.apply(Action::Find("ATG".into()), &egui::Context::default());
    assert_eq!(a.docs[0].find_hits.len(), 1);
    replace(&mut a, 0, 3, "CCC");
    assert!(a.docs[0].find_hits.is_empty());
}
#[test]
fn reject_truncated() {
    let mut b = io_dna::write_dna(&doc());
    b.truncate(28);
    assert!(io_dna::read_dna(&b).is_err());
}
#[test]
fn metadata_only() {
    let mut d = doc();
    let f = &mut d.features[0];
    let id = f.id;
    let mut second = f.segments[0].clone();
    second.start = 12;
    f.segments[0].end = 6;
    f.segments.push(second);
    f.set_qualifier("codon_start", "2");
    let mut a = App::headless(vec![d]);
    let st = genecraft::ui::dialogs::FeatureEditState::new(&a.docs[0], Some(id));
    a.apply(
        Action::SaveFeature(genecraft::ui::FeatureDraft {
            id: Some(id),
            name: "renamed".into(),
            ftype: st.ftype,
            start: st.start.parse::<usize>().unwrap() - 1,
            end: st.end.parse().unwrap(),
            dir: st.dir,
            color: st.color,
            note: st.note,
            gene: st.gene,
            product: st.product,
            translate: st.translate,
        }),
        &egui::Context::default(),
    );
    let f = &a.docs[0].features[0];
    assert_eq!(
        (f.segments.len(), f.qualifier("codon_start").is_some()),
        (2, true)
    );
}
#[test]
fn xml_notes() {
    let mut d = doc();
    d.notes.comments = "A & B".into();
    let b = io_dna::read_dna(&io_dna::write_dna(&d)).unwrap();
    assert_eq!(b.notes.comments, d.notes.comments);
}
#[test]
fn database_error() {
    let mut a = App::headless(vec![doc()]);
    a.primer_db_path = Some(std::env::temp_dir());
    a.apply(
        Action::PrimerDbAdd(genecraft::ui::PrimerDbDraft {
            name: "demo".into(),
            sequence: "ACGT".into(),
            label: String::new(),
            note: String::new(),
        }),
        &egui::Context::default(),
    );
    assert_eq!(a.status_kind, 2, "{}", a.status);
}
#[test]
fn color_preserves_baseline() {
    let mut d = doc();
    d.replace_range(3, 6, b"TTT");
    assert_eq!(d.mutated_feature_count(), 1);
    let id = d.features[0].id;
    let mut a = App::headless(vec![d]);
    a.apply(
        Action::SaveFeature(genecraft::ui::FeatureDraft {
            id: Some(id),
            name: "demo".into(),
            ftype: "CDS".into(),
            start: 0,
            end: 18,
            dir: 1,
            color: "#ff0000".into(),
            note: String::new(),
            gene: String::new(),
            product: String::new(),
            translate: true,
        }),
        &egui::Context::default(),
    );
    assert_eq!(a.docs[0].mutated_feature_count(), 1);
}
#[test]
fn blast_columns() {
    let xml="<BlastOutput><Hit><Hsp><Hsp_qseq>ACGT</Hsp_qseq><Hsp_hseq>ATGT</Hsp_hseq><Hsp_midline>| ||</Hsp_midline></Hsp></Hit></BlastOutput>";
    let rep = online::parse_blast_xml(xml).unwrap();
    let s = online::format_alignment(&rep.hits[0], 60);
    assert!(
        s.contains("ACGT") && s.contains("| ||") && s.contains("ATGT"),
        "{}",
        s
    );
}
#[test]
fn invalid_color() {
    assert!(genecraft::ui::map_export_dialog::parse_hex_color("蓝").is_none());
}
#[test]
fn genbank_missing_translation() {
    let mut d = doc();
    d.features[0].remove_qualifier("translation");
    let s = io_seq::write_genbank(&d);
    let back = io_seq::read_any(s.as_bytes(), "test.gb").unwrap();
    assert_eq!(back.features[0].translation().as_deref(), Some("MAAAAA"));
}

