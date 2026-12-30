//! Shared right-click context menus used by the map, sequence view, tables and project panels.

use genecraft::i18n::{t as tr, tf};
use eframe::egui;
use genecraft::enzymes::EnzymeRow;
use genecraft::model::DnaDoc;

use super::theme;
use super::Action;

fn short(s: &str, max: usize) -> String {
    if s.chars().count() > max {
        let mut t: String = s.chars().take(max.saturating_sub(1)).collect();
        t.push('…');
        t
    } else {
        s.to_string()
    }
}

/// Top-strand sequence covered by a feature (segments concatenated in order).
fn feature_sequence(doc: &DnaDoc, f: &genecraft::model::Feature) -> String {
    let len = doc.len();
    let mut out: Vec<u8> = Vec::new();
    for &(_seg, a, b) in &f.pieces(len) {
        let a = a.min(len);
        let b = b.min(len);
        if a < b {
            out.extend_from_slice(&doc.seq[a..b]);
        }
    }
    String::from_utf8_lossy(&out).to_string()
}

/// Context menu for a feature (map, sequence view and Features table).
pub fn feature_menu(ui: &mut egui::Ui, doc: &mut DnaDoc, fid: u32, actions: &mut Vec<Action>) {
    let Some(f) = doc.feature(fid).cloned() else {
        return;
    };
    let (s, e) = f.span();
    theme::menu_header(ui, &short(&f.name, 36));
    ui.add(egui::Label::new(egui::RichText::new(format!("{} · {}–{} · {} bp", f.ftype, s + 1, e, f.total_len())).size(10.5).color(theme::TEXT_MUTED())));
    ui.separator();
    if theme::menu_item(ui, tr("Edit Feature…")) {
        actions.push(Action::EditFeature(Some(fid)));
    }
    if theme::menu_item(ui, tr("Duplicate Feature")) {
        actions.push(Action::DuplicateFeature(fid));
    }
    if theme::menu_item(ui, tr("Delete Feature")) {
        actions.push(Action::DeleteFeature(fid));
    }
    ui.separator();
    if theme::menu_item(ui, tr("Copy Sequence")) {
        let seq = feature_sequence(doc, &f);
        actions.push(Action::CopyText { text: seq, label: format!("{} sequence", f.name) });
    }
    if theme::menu_item(ui, tr("Copy Name")) {
        actions.push(Action::CopyText { text: f.name.clone(), label: "feature name".into() });
    }
    ui.separator();
    let mut vis = f.visible;
    if theme::menu_toggle(ui, tr("Visible"), &mut vis) {
        if let Some(fm) = doc.feature_mut(fid) {
            fm.visible = vis;
        }
    }
}

/// Context menu for a primer (map, sequence view and Primers table).
pub fn primer_menu(ui: &mut egui::Ui, doc: &mut DnaDoc, pid: u32, actions: &mut Vec<Action>) {
    let Some(pr) = doc.primers.iter().find(|p| p.id == pid).cloned() else {
        return;
    };
    theme::menu_header(ui, &short(&pr.name, 36));
    ui.add(egui::Label::new(
        egui::RichText::new(format!("{} nt · Tm {:.1}°C · GC {:.0}%", pr.len(), pr.tm(), pr.gc())).size(10.5).color(theme::TEXT_MUTED()),
    ));
    ui.separator();
    if theme::menu_item(ui, tr("Edit Primer…")) {
        actions.push(Action::EditPrimer(Some(pid)));
    }
    if theme::menu_item(ui, tr("Duplicate Primer")) {
        actions.push(Action::DuplicatePrimer(pid));
    }
    if theme::menu_item(ui, tr("Add to Primer Database")) {
        actions.push(Action::QuickAddPrimerToDb(pid));
    }
    if theme::menu_item(ui, tr("Delete Primer")) {
        actions.push(Action::DeletePrimer(pid));
    }
    ui.separator();
    if theme::menu_item(ui, tr("Copy Sequence")) {
        actions.push(Action::CopyText { text: pr.sequence.clone(), label: "primer sequence".into() });
    }
    if theme::menu_item(ui, tr("Copy Name")) {
        actions.push(Action::CopyText { text: pr.name.clone(), label: "primer name".into() });
    }
    ui.separator();
    if theme::menu_item(ui, tr("Use as Forward Primer in PCR…")) {
        actions.push(Action::OpenPcrDialogWith { fwd: Some(pid), rev: None });
    }
    if theme::menu_item(ui, tr("Use as Reverse Primer in PCR…")) {
        actions.push(Action::OpenPcrDialogWith { fwd: None, rev: Some(pid) });
    }
    ui.separator();
    let mut vis = pr.visible;
    if theme::menu_toggle(ui, tr("Visible"), &mut vis) {
        if let Some(pm) = doc.primer_mut(pid) {
            pm.visible = vis;
        }
    }
}

/// Context menu for an enzyme (map label and Enzymes table row).
pub fn enzyme_menu(ui: &mut egui::Ui, doc: &mut DnaDoc, name: &str, rows: &[EnzymeRow], actions: &mut Vec<Action>) {
    let row = rows.iter().find(|r| r.enz.name == name);
    let n_sites = row.map(|r| r.sites.len()).unwrap_or(0);
    theme::menu_header(ui, &format!("{}  ·  {} site{}", name, n_sites, if n_sites == 1 { "" } else { "s" }));
    if let Some(r) = row {
        ui.add(egui::Label::new(
            egui::RichText::new(format!("5'-{} · {}", r.enz.site, r.enz.overhang_description())).size(10.5).color(theme::TEXT_MUTED()),
        ));
    }
    ui.separator();
    let hl = doc.selected_enzymes.iter().any(|e| e.eq_ignore_ascii_case(name));
    if theme::menu_item(ui, if hl { tr("Remove Highlight") } else { tr("Highlight Enzyme") }) {
        if hl {
            doc.selected_enzymes.retain(|e| !e.eq_ignore_ascii_case(name));
        } else {
            doc.selected_enzymes.push(name.to_string());
        }
    }
    let mut show_all = doc.seq_show_all_sites;
    if theme::menu_toggle(ui, tr("Show All Sites in Sequence"), &mut show_all) {
        doc.seq_show_all_sites = show_all;
    }
    if let Some(r) = row {
        if theme::menu_item(ui, tr("Copy Recognition Site")) {
            let pat = r.enz.site;
            actions.push(Action::CopyText { text: pat.to_string(), label: format!("{} site ({})", name, pat) });
        }
    }
    if theme::menu_item(ui, tr("Copy Enzyme Name")) {
        actions.push(Action::CopyText { text: name.to_string(), label: "enzyme name".into() });
    }
    ui.separator();
    if n_sites > 0 {
        if theme::menu_item(ui, &tf("Simulate Gel with {}", &[&short(name, 16)])) {
            actions.push(Action::GelSimulate(vec![name.to_string()], genecraft::ladders::BUILTIN_NAME.to_string()));
        }
        if let Some(pos) = row.and_then(|r| r.sites.first()).map(|s| s.pos) {
            if theme::menu_item(ui, tr("Go to First Site in Sequence")) {
                actions.push(Action::FocusPosition(pos));
            }
        }
    } else {
        theme::menu_item_enabled(ui, tr("Simulate Gel with this Enzyme"), false);
    }
}

/// Context menu for empty map space: display toggles and zoom.
pub fn map_display_menu(ui: &mut egui::Ui, doc: &mut DnaDoc, actions: &mut Vec<Action>) {
    theme::menu_header(ui, tr("Display Options"));
    let mp = &mut doc.map_view;
    theme::menu_toggle(ui, tr("Show Enzymes"), &mut mp.show_enzymes);
    theme::menu_toggle(ui, tr("Show Features"), &mut mp.show_features);
    theme::menu_toggle(ui, tr("Show Primers"), &mut mp.show_primers);
    theme::menu_toggle(ui, tr("Show Colors"), &mut mp.show_colors);
    theme::menu_toggle(ui, tr("Feature Labels"), &mut mp.show_feature_labels);
    theme::menu_toggle(ui, tr("Enzyme Labels"), &mut mp.show_enzyme_labels);
    theme::menu_toggle(ui, tr("Primer Labels"), &mut mp.show_primer_labels);
    ui.separator();
    if theme::menu_item(ui, tr("Zoom In")) {
        actions.push(Action::Zoom(1.14));
    }
    if theme::menu_item(ui, tr("Zoom Out")) {
        actions.push(Action::Zoom(0.88));
    }
    if theme::menu_item(ui, tr("Reset Zoom")) {
        actions.push(Action::ResetZoom);
    }
    if !doc.selected_enzymes.is_empty() {
        ui.separator();
        if theme::menu_item(ui, tr("Simulate Gel with Highlighted Enzymes")) {
            actions.push(Action::GelSimulate(doc.selected_enzymes.clone(), genecraft::ladders::BUILTIN_NAME.to_string()));
        }
    }
    ui.separator();
    if theme::menu_item(ui, tr("Simulate Gel…")) {
        actions.push(Action::OpenGelDialog);
    }
}

/// Context menu for empty sequence-view space: editing commands and zoom.
pub fn seq_bg_menu(ui: &mut egui::Ui, doc: &DnaDoc, actions: &mut Vec<Action>) {
    theme::menu_header(ui, tr("Sequence"));
    let has_sel = doc.selection.is_some();
    if theme::menu_item(ui, tr("Select All")) {
        actions.push(Action::SelectAll);
    }
    if theme::menu_item_enabled(ui, tr("Copy Selection"), has_sel) {
        actions.push(Action::CopySelection);
    }
    if theme::menu_item_enabled(ui, tr("Cut Selection"), has_sel) {
        actions.push(Action::CutSelection);
    }
    if theme::menu_item_enabled(ui, tr("Delete Selection"), has_sel) {
        actions.push(Action::DeleteSelection);
    }
    if theme::menu_item(ui, tr("Paste")) {
        actions.push(Action::PasteClipboard);
    }
    if theme::menu_item_enabled(ui, tr("Replace Selection…"), has_sel) {
        actions.push(Action::ReplaceSelectionDialog);
    }
    ui.separator();
    if has_sel {
        if theme::menu_item(ui, tr("New Feature from Selection…")) {
            actions.push(Action::EditFeature(None));
        }
        if theme::menu_item(ui, tr("New Primer from Selection…")) {
            actions.push(Action::NewPrimerFromSelection);
        }
    } else {
        if theme::menu_item(ui, tr("New Feature…")) {
            actions.push(Action::EditFeature(None));
        }
        if theme::menu_item(ui, tr("New Primer…")) {
            actions.push(Action::EditPrimer(None));
        }
    }
    ui.separator();
    if theme::menu_item(ui, tr("Zoom In")) {
        actions.push(Action::Zoom(1.12));
    }
    if theme::menu_item(ui, tr("Zoom Out")) {
        actions.push(Action::Zoom(0.89));
    }
    if theme::menu_item(ui, tr("Reset Zoom (100%)")) {
        actions.push(Action::ResetZoom);
    }
}
