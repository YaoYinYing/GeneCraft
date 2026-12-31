//! Modal dialogs: state structs, shared modal helpers, feature/primer editors,
//! common-feature detection and small utility dialogs.

use genecraft::i18n::{t as tr, tf};
use super::theme;
use super::{
    Action, BaseEditData, FeatureDraft, LinearizeData, NewDocData, PrimerDraft,
};
use eframe::egui::{self, Align, Color32, FontId, Layout, ScrollArea, Sense, Stroke, Ui, Vec2};
use genecraft::features_db::{self, Detection};
use genecraft::model::{self, DnaDoc, Feature};
use genecraft::primer_analysis::{self, SiteMatch};
use genecraft::sequtil;

// =====================================================================
// Dialog enum & state structs
// =====================================================================

pub enum Dialog {
    None,
    Feature(FeatureEditState),
    Primer(PrimerEditState),
    Detect(DetectState),
    FeatureDb(Box<super::feature_db_dialog::FeatureDbState>),
    Cloning(super::cloning_dialogs::CloningState),
    Pcr(super::cloning_dialogs::PcrState),
    GoldenGate(super::cloning_dialogs::GgState),
    Gibson(super::homology_dialog::GibsonState),
    PrimerDesign(Box<super::primer_design_dialog::PrimerDesignState>),
    PrimerOrder(Box<super::order_dialog::OrderState>),
    ProteinTools(Box<super::protein_tools_dialog::ProteinToolsState>),
    Gateway(super::gateway_dialog::GatewayState),
    RevTrans(super::revtrans_dialog::RevTransState),
    Recipe(Box<super::recipe_dialog::RecipeState>),
    Probe(Box<super::probe_dialog::ProbeState>),
    Oligo(Box<super::oligo_dialog::OligoState>),
    Media(Box<super::media_dialog::MediaState>),
    Props(super::props_dialog::PropsState),
    Crispr(super::crispr_dialog::CrisprState),
    PrimerDb(Box<super::primer_db_dialog::PrimerDbState>),
    Online(Box<super::online_dialog::OnlineState>),
    MapExport(Box<super::map_export_dialog::MapExportState>),
    Gel(super::cloning_dialogs::GelDialogState),
    Align(super::align_dialog::AlignState),
    Phylo(Box<super::phylo_dialog::PhyloState>),
    Orf(super::analysis_dialogs::OrfState),
    Codon(super::analysis_dialogs::CodonState),
    Fold(super::analysis_dialogs::FoldState),
    MolView(Box<super::molview::MolViewState>),
    Portal(super::portal_dialog::PortalState),
    Biosamples(super::biosamples_dialog::BiosamplesState),
    SnapGeneSync(Box<super::snapgene_sync_dialog::SnapGeneSyncState>),
    Upgrade(super::upgrade_dialog::UpgradeState),
    Assemble(super::assemble_dialog::AssembleState),
    Prefs,
    /// Reagent Library (catalogs, My Reagents, project snapshots); state lives on `App::reagents`.
    ReagentLibrary,
    IconSheet,
    BaseEdit(BaseEditState),
    NewDoc(NewDocState),
    Linearize(LinearizeState),
    About,
    Shortcuts,
    Unsaved(UnsavedState),
}

/// What to do once the unsaved-changes question has been answered.
#[derive(Clone, Debug, PartialEq)]
pub enum UnsavedAfter {
    CloseDoc(u64),
    CloseOtherDocs(u64),
    CloseAll,
    Exit,
}

/// "Save changes?" question shown before a modified document is closed or GeneCraft quits.
#[derive(Clone, Debug)]
pub struct UnsavedState {
    pub doc_id: u64,
    pub name: String,
    pub after: UnsavedAfter,
}

/// Modal question for a document with unsaved changes. Buttons push [`Action::UnsavedSave`] or
/// [`Action::UnsavedDiscard`]; closing the dialog keeps everything as it is.
pub fn unsaved_dialog(ctx: &egui::Context, st: &UnsavedState, actions: &mut Vec<Action>) -> bool {
    let mut closed = false;
    let (_, xclosed) = modal_icon(ctx, "unsaved_dialog", Some(super::icons::Icon::Warning), tr("Unsaved Changes"), 500.0, |ui| {
        ui.label(egui::RichText::new(tf("Do you want to save the changes you made to {}?", &[&st.name])).font(theme::bold(13.0)).color(theme::TEXT()));
        ui.add_space(4.0);
        ui.label(egui::RichText::new(tr("Your changes will be lost if you don't save them.")).size(12.0).color(theme::TEXT_MUTED()));
        ui.add_space(14.0);
        ui.horizontal(|ui| {
            if theme::primary_button(ui, tr("Save")).clicked() {
                actions.push(Action::UnsavedSave);
                closed = true;
            }
            ui.add_space(6.0);
            if theme::soft_button(ui, tr("Don't Save")).clicked() {
                actions.push(Action::UnsavedDiscard);
                closed = true;
            }
            theme::right_row(ui, |ui| {
                if theme::soft_button(ui, tr("Cancel")).clicked() {
                    closed = true;
                }
            });
        });
    });
    !(closed || xclosed)
}

pub struct FeatureEditState {
    pub id: Option<u32>,
    pub name: String,
    pub ftype: String,
    pub start: String,
    pub end: String,
    pub dir: u8,
    pub color: String,
    pub note: String,
    pub gene: String,
    pub product: String,
    pub translate: bool,
    pub error: String,
}

impl FeatureEditState {
    pub fn new(doc: &DnaDoc, id: Option<u32>) -> Self {
        let len = doc.len().max(1);
        if let Some(fid) = id {
            if let Some(f) = doc.feature(fid) {
                let (s, e) = f.span();
                let end = if e > len { e - len } else { e };
                return FeatureEditState {
                    id: Some(fid),
                    name: f.name.clone(),
                    ftype: f.ftype.clone(),
                    start: (s + 1).to_string(),
                    end: end.max(1).to_string(),
                    dir: f.directionality,
                    color: f.color(),
                    note: f.note(),
                    gene: f.qualifier("gene").map(sequtil::html_to_text).unwrap_or_default(),
                    product: f.product(),
                    translate: f.is_cds(),
                    error: String::new(),
                };
            }
        }
        let (s, e) = doc.selection.unwrap_or((0, len));
        let s = s.min(len.saturating_sub(1));
        let e = e.clamp(s + 1, len);
        FeatureEditState {
            id: None,
            name: String::new(),
            ftype: "CDS".to_string(),
            start: (s + 1).to_string(),
            end: e.to_string(),
            dir: 1,
            color: model::default_color_for_type("CDS").to_string(),
            note: String::new(),
            gene: String::new(),
            product: String::new(),
            translate: true,
            error: String::new(),
        }
    }
}

pub struct PrimerEditState {
    pub id: Option<u32>,
    pub name: String,
    pub sequence: String,
    pub description: String,
    pub error: String,
    /// Mutagenesis primer: allow a mismatched 5' alignment on the map instead of a plain 5' tail.
    pub mutagenesis: bool,
}

impl PrimerEditState {
    pub fn new(doc: &DnaDoc, id: Option<u32>) -> Self {
        if let Some(pid) = id {
            if let Some(p) = doc.primers.iter().find(|p| p.id == pid) {
                return PrimerEditState {
                    id: Some(pid),
                    name: p.name.clone(),
                    sequence: p.sequence.clone(),
                    description: p.description.clone(),
                    error: String::new(),
                    mutagenesis: p.mutagenesis,
                };
            }
        }
        let seq = doc
            .selection
            .map(|(s, e)| {
                let (s, e) = (s.min(doc.len()), e.min(doc.len()));
                // respect the sequence view's strand: when the reverse complement is displayed,
                // the selected fragment reads 5'->3' on the bottom strand
                let bases = if doc.seq_show_rc { sequtil::revcomp(&doc.seq[s..e]) } else { doc.seq[s..e].to_vec() };
                String::from_utf8_lossy(&bases).to_string()
            })
            .unwrap_or_default();
        PrimerEditState {
            id: None,
            name: String::new(),
            sequence: if seq.len() >= 8 && seq.len() <= 60 { seq } else { String::new() },
            description: String::new(),
            error: String::new(),
            mutagenesis: false,
        }
    }
}

impl PrimerEditState {
    /// Add-primer state for the "New Primer from Selection" flow: the dragged sequence fragment is
    /// loaded as the primer (whatever its length) together with a free default name. When the
    /// sequence view shows the reverse complement (bottom strand 5'->3'), the fragment is loaded in
    /// that orientation, so it anneals to the top strand and is used as a reverse primer.
    pub fn new_from_selection(doc: &DnaDoc) -> Self {
        let len = doc.len();
        let seq = doc
            .selection
            .map(|(s, e)| {
                let (s, e) = (s.min(len), e.min(len));
                let bases = if doc.seq_show_rc { sequtil::revcomp(&doc.seq[s..e]) } else { doc.seq[s..e].to_vec() };
                String::from_utf8_lossy(&bases).to_string()
            })
            .unwrap_or_default();
        let mut n = doc.primers.len() + 1;
        loop {
            let candidate = format!("Primer {}", n);
            if !doc.primers.iter().any(|p| p.name == candidate) {
                break;
            }
            n += 1;
        }
        PrimerEditState {
            id: None,
            name: format!("Primer {}", n),
            sequence: seq,
            description: String::new(),
            error: String::new(),
            mutagenesis: false,
        }
    }
}

pub struct DetectState {
    pub threshold_pct: f64,
    pub results: Vec<Detection>,
    pub selected: Vec<bool>,
    pub dirty: bool,
}

impl DetectState {
    pub fn new() -> Self {
        DetectState {
            threshold_pct: 90.0,
            results: Vec::new(),
            selected: Vec::new(),
            dirty: true,
        }
    }
}

#[derive(Clone, Debug)]
pub enum BaseMode {
    Insert { pos: usize },
    Replace { start: usize, end: usize },
}

pub struct BaseEditState {
    pub mode: BaseMode,
    pub text: String,
    pub error: String,
}

pub struct NewDocState {
    pub name: String,
    pub rna: bool,
    pub circular: bool,
    pub single: bool,
    pub sequence: String,
    pub error: String,
}

pub struct LinearizeState {
    pub pos: String,
    pub error: String,
}

// =====================================================================
// Modal window helpers
// =====================================================================

/// Draws a dimmed backdrop and a centred, borderless-title modal window with a custom header.
/// `add` receives the body area; the returned bool is true when the dialog asked to close.
///
/// Uses egui's own [`egui::Modal`] layer (foreground, with a modal input barrier) so the
/// dialog itself always receives clicks while everything behind it is blocked.
pub fn modal<R>(ctx: &egui::Context, id: &str, title: &str, width: f32, add: impl FnOnce(&mut Ui) -> R) -> (R, bool) {
    modal_icon(ctx, id, None, title, width, add)
}

/// Like [`modal`], with an optional SVG icon shown before the title.
pub fn modal_icon<R>(ctx: &egui::Context, id: &str, icon: Option<super::icons::Icon>, title: &str, width: f32, add: impl FnOnce(&mut Ui) -> R) -> (R, bool) {
    let mut out: Option<R> = None;
    let mut closed = false;
    // The modal is centred on the screen, so it can be at most the screen height minus a small
    // margin. Taller dialogs (a PCR product with the full diagnostics list, for example) scroll
    // their body instead of pushing the title and the buttons off the top and bottom of the window.
    let max_height = (ctx.screen_rect().height() - 28.0).max(200.0);
    let modal = egui::Modal::new(egui::Id::new(("modal_win", id)))
        .backdrop_color(Color32::from_black_alpha(80))
        .frame(
            egui::Frame::NONE
                .fill(theme::BG_PANEL())
                .corner_radius(12)
                .stroke(Stroke::new(1.0, theme::BORDER()))
                .shadow(ctx.style().visuals.window_shadow),
        );
    modal.show(ctx, |ui| {
        ui.set_width(width);
        ui.set_max_height(max_height);
        // header
        egui::Frame::NONE
            .fill(theme::lit(0xf1, 0xf5, 0xfa))
            .corner_radius(egui::CornerRadius { nw: 12, ne: 12, sw: 0, se: 0 })
            .inner_margin(egui::Margin::symmetric(16, 11))
            .show(ui, |ui| {
                    ui.set_width(width - 32.0);
                    ui.horizontal(|ui| {
                        if let Some(ic) = icon {
                            let (ir, _) = ui.allocate_exact_size(Vec2::splat(17.0), Sense::hover());
                            super::icons::paint(ui.painter(), egui::Rect::from_center_size(ir.center(), Vec2::splat(17.0)), ic, theme::ACCENT());
                            ui.add_space(1.0);
                        }
                        ui.label(egui::RichText::new(title).font(theme::bold(14.5)).color(theme::TEXT()));
                        theme::right_row(ui, |ui| {
                            let close = egui::Button::new(egui::RichText::new("✕").size(13.0).color(theme::TEXT_MUTED()))
                                .fill(Color32::TRANSPARENT)
                                .stroke(Stroke::NONE)
                                .corner_radius(6);
                            if ui.add(close).on_hover_text(tr("Close")).clicked() {
                                closed = true;
                            }
                        });
                    });
                });
            // body: scrolls when it is taller than the space left under the header
            egui::Frame::NONE
                .inner_margin(theme::margin(16, 14, 16, 14))
                .show(ui, |ui| {
                    let body_height = ui.available_height();
                    ui.set_width(width - 32.0);
                    egui::ScrollArea::vertical()
                        .id_salt(("modal_body", id))
                        .max_height(body_height)
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            out = Some(add(ui));
                        });
                });
        });
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            closed = true;
        }
        (out.unwrap_or_else(|| unreachable!()), closed)
    }

    pub fn field_label(ui: &mut Ui, text: &str) {
        ui.label(egui::RichText::new(text).size(12.0).color(theme::TEXT_MUTED()));
    }

    pub fn footer_row(ui: &mut Ui, cancel: &mut bool, ok_label: &str, ok_enabled: bool, ok_clicked: &mut bool) {
        ui.add_space(10.0);
        theme::hline(ui, theme::BORDER_SOFT());
        ui.add_space(8.0);
        theme::right_row(ui, |ui| {
            let btn = egui::Button::new(egui::RichText::new(ok_label).color(Color32::WHITE).font(theme::bold(12.5)))
                .fill(if ok_enabled { theme::ACCENT() } else { theme::lit(0xb9, 0xc6, 0xd6) })
                .stroke(Stroke::new(1.0, if ok_enabled { theme::ACCENT_DARK() } else { theme::lit(0xb9, 0xc6, 0xd6) }))
                .corner_radius(6)
                .min_size(Vec2::new(96.0, 28.0));
            if ui.add_enabled(ok_enabled, btn).clicked() {
                *ok_clicked = true;
            }
            ui.add_space(6.0);
            if theme::soft_button(ui, tr("Cancel")).clicked() {
                *cancel = true;
            }
        });
    }

    pub fn status_box(ui: &mut Ui, ready: bool, title: &str, lines: &[String]) {
        let (bg, border, fg) = if ready {
            (theme::GREEN_SOFT(), theme::GREEN_BORDER(), theme::lit(0x1c, 0x5e, 0x37))
        } else {
            (theme::AMBER_SOFT(), theme::AMBER_BORDER(), theme::lit(0x5c, 0x44, 0x00))
        };
        egui::Frame::NONE
            .fill(bg)
            .stroke(Stroke::new(1.0, border))
            .corner_radius(7)
            .inner_margin(egui::Margin::symmetric(12, 9))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(egui::RichText::new(title).font(theme::bold(12.5)).color(fg));
                for l in lines {
                    ui.add(egui::Label::new(egui::RichText::new(l).size(11.0).color(fg)).wrap());
                }
            });
    }

    /// An amber warning line with the warning icon (diagnostics, gel and probe results).
    pub fn warning_row(ui: &mut Ui, text: &str) {
        ui.add_space(4.0);
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 5.0;
            let (ir, _) = ui.allocate_exact_size(Vec2::splat(13.0), Sense::hover());
            super::icons::paint(ui.painter(), egui::Rect::from_center_size(ir.center(), Vec2::splat(13.0)), super::icons::Icon::Warning, theme::AMBER());
            ui.add(egui::Label::new(egui::RichText::new(text).size(11.0).color(theme::AMBER())).wrap());
        });
    }

    // =====================================================================
    // Feature dialog
    // =====================================================================

    pub fn feature_dialog(ctx: &egui::Context, st: &mut FeatureEditState, doc: &DnaDoc, actions: &mut Vec<Action>) -> bool {
        let title = if st.id.is_some() { "Edit Feature" } else { "Add Feature" };
        let mut closed = false;
        let mut save = false;
        let mut cancel = false;
        let (_, xclosed) = modal(ctx, "feature_dialog", title, 520.0, |ui| {
            ui.horizontal(|ui| {
                field_label(ui, "Name");
                ui.add_space(70.0);
                theme::text_edit(ui, &mut st.name, "e.g. mEGFP, AmpR, T7 promoter", 330.0);
            });
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                field_label(ui, "Type");
                ui.add_space(74.0);
                egui::ComboBox::from_id_salt("feat_type_combo")
                    .width(180.0)
                    .selected_text(egui::RichText::new(st.ftype.clone()).size(12.5))
                    .show_ui(ui, |ui| {
                        for t in model::FEATURE_TYPES {
                            if ui.selectable_value(&mut st.ftype, t.to_string(), egui::RichText::new(*t).size(12.5)).changed() {
                                st.color = model::default_color_for_type(t).to_string();
                                st.dir = match *t {
                                    "CDS" | "gene" | "mRNA" | "promoter" | "terminator" | "rep_origin" | "primer_bind" => 1,
                                    _ => 0,
                                };
                                st.translate = *t == "CDS";
                            }
                        }
                    });
                ui.add_space(8.0);
                ui.checkbox(&mut st.translate, egui::RichText::new("Translate CDS").size(12.0));
            });
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                field_label(ui, "Color");
                ui.add_space(58.0);
                ui.scope(|ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    for c in model::FEATURE_PALETTE {
                        let (r, resp) = ui.allocate_exact_size(Vec2::splat(15.0), Sense::click());
                        let col = theme::cb(model::parse_hex_color(c));
                        ui.painter().rect_filled(r, 3.0, col);
                        let sel = st.color.eq_ignore_ascii_case(c);
                        ui.painter().rect_stroke(
                            r,
                            3.0,
                            Stroke::new(if sel { 2.0 } else { 1.0 }, if sel { theme::ACCENT() } else { theme::lit(0x8a, 0x95, 0xa3) }),
                            egui::StrokeKind::Inside,
                        );
                        if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                            st.color = c.to_string();
                        }
                    }
                });
            });
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                field_label(ui, "Location");
                ui.add_space(46.0);
                theme::text_edit(ui, &mut st.start, "start", 60.0);
                ui.label(egui::RichText::new("to").size(12.0).color(theme::TEXT_MUTED()));
                theme::text_edit(ui, &mut st.end, "end", 60.0);
                ui.label(egui::RichText::new(format!("1–{} bp", doc.len())).size(11.0).color(theme::TEXT_FAINT()));
                ui.add_space(4.0);
                egui::ComboBox::from_id_salt("feat_dir_combo")
                    .width(96.0)
                    .selected_text(egui::RichText::new(match st.dir { 1 => "→ Forward", 2 => "← Reverse", 3 => "↔ Both", _ => "• None" }).size(12.0))
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut st.dir, 1, "→ Forward");
                        ui.selectable_value(&mut st.dir, 2, "← Reverse");
                        ui.selectable_value(&mut st.dir, 3, "↔ Both");
                        ui.selectable_value(&mut st.dir, 0, "• None");
                    });
            });
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                field_label(ui, "Gene");
                ui.add_space(68.0);
                theme::text_edit(ui, &mut st.gene, "optional gene name", 330.0);
            });
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                field_label(ui, "Product");
                ui.add_space(56.0);
                theme::text_edit(ui, &mut st.product, "optional product description", 330.0);
            });
            ui.add_space(6.0);
            ui.horizontal_top(|ui| {
                field_label(ui, "Note");
                ui.add_space(68.0);
                ui.add(
                    egui::TextEdit::multiline(&mut st.note)
                        .hint_text("description shown in tooltips and the feature table")
                        .desired_width(330.0)
                        .desired_rows(2)
                        .font(FontId::proportional(12.0)),
                );
            });
            if !st.error.is_empty() {
                ui.add_space(4.0);
                ui.label(egui::RichText::new(&st.error).size(12.0).color(theme::RED()));
            }
            footer_row(ui, &mut cancel, if st.id.is_some() { "Save Changes" } else { "Add Feature" }, true, &mut save);
        });
        if xclosed || cancel {
            closed = true;
        }
        if save {
            let name = st.name.trim().to_string();
            let s: Result<usize, _> = st.start.trim().parse::<usize>();
            let e: Result<usize, _> = st.end.trim().parse::<usize>();
            let len = doc.len();
            match (s, e) {
                (Ok(sv), Ok(ev)) if sv >= 1 && ev >= 1 && sv <= len && ev <= len => {
                    if sv > ev && !doc.is_circular() {
                        st.error = "Start must not be greater than end on a linear sequence".to_string();
                    } else if name.is_empty() {
                        st.error = "Please enter a name for the feature".to_string();
                    } else {
                        let (start, end) = if sv <= ev { (sv - 1, ev) } else { (sv - 1, len + ev) };
                        actions.push(Action::SaveFeature(FeatureDraft {
                            id: st.id,
                            name,
                            ftype: st.ftype.clone(),
                            start,
                            end,
                            dir: st.dir,
                            color: st.color.clone(),
                            note: st.note.trim().to_string(),
                            gene: st.gene.trim().to_string(),
                            product: st.product.trim().to_string(),
                            translate: st.translate && st.ftype == "CDS",
                        }));
                        closed = true;
                    }
                }
                _ => {
                    st.error = format!("Please enter valid 1-based coordinates between 1 and {}", len);
                }
            }
        }
        !closed
    }

    // =====================================================================
    // Primer dialog
    // =====================================================================

    fn stat_tile(ui: &mut Ui, caption: &str, value: &str, color: Color32) {
        egui::Frame::NONE
            .fill(theme::lit(255, 255, 255))
            .stroke(Stroke::new(1.0, theme::BORDER_SOFT()))
            .corner_radius(6)
            .inner_margin(egui::Margin::symmetric(7, 5))
            .show(ui, |ui| {
                ui.set_width(70.0);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 1.0;
                    ui.label(egui::RichText::new(value).font(theme::bold(13.5)).color(color));
                    ui.label(egui::RichText::new(caption).size(10.0).color(theme::TEXT_MUTED()));
                });
            });
    }

    /// Small caption/value row used by the primer dialog's analysis cards.
    fn analysis_row(ui: &mut Ui, caption: &str, text: &str, warn: bool) {
        let col = if warn { theme::lit(0x9a, 0x5b, 0x00) } else { theme::TEXT() };
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            ui.add_sized([72.0, 15.0], egui::Label::new(egui::RichText::new(caption).size(10.5).color(theme::TEXT_MUTED())));
            ui.add(egui::Label::new(egui::RichText::new(text).size(11.0).color(col)).wrap());
        });
    }

    /// One specificity hit as a single line, e.g. `35–44 · → forward · 1 mismatch (1 in the 3' terminal 5 nt)`.
    fn site_match_line(m: &SiteMatch, probe_len: usize, template_len: usize) -> String {
        let dir = if m.strand == 1 { "→ forward" } else { "← reverse" };
        let mm = if m.mismatches == 1 { "1 mismatch".to_string() } else { format!("{} mismatches", m.mismatches) };
        let end = m.pos + probe_len;
        let span = if end > template_len && template_len > 0 {
            format!("{}–{}↻ (wraps)", m.pos + 1, end - template_len)
        } else {
            format!("{}–{}", m.pos + 1, end)
        };
        if m.anchor_mismatches > 0 {
            format!("{} · {} · {} ({} in the 3' terminal 5 nt)", span, dir, mm, m.anchor_mismatches)
        } else {
            format!("{} · {} · {}", span, dir, mm)
        }
    }

    pub fn primer_dialog(ctx: &egui::Context, st: &mut PrimerEditState, doc: &DnaDoc, actions: &mut Vec<Action>) -> bool {
        let title = if st.id.is_some() { "Edit Primer" } else { "Add Primer" };
        let mut closed = false;
        let clean = sequtil::clean_seq_text(&st.sequence);
        let invalid = st.sequence.chars().any(|c| !c.is_whitespace() && !"ACGTUacgtu".contains(c));
        let valid = !clean.is_empty() && !invalid;
        let bindings = if clean.len() >= 4 && clean.len() <= doc.len() && !invalid {
            model::compute_primer_bindings_ex(&String::from_utf8_lossy(&clean), &doc.seq, doc.is_circular(), st.mutagenesis)
        } else {
            Vec::new()
        };
        // Secondary structure, dimer and specificity checks for the sequence as typed.
        let clean_str = if valid && clean.len() >= 4 { Some(String::from_utf8_lossy(&clean).to_uppercase()) } else { None };
        let hp = clean_str.as_deref().and_then(primer_analysis::hairpin);
        let sd = clean_str.as_deref().map(primer_analysis::self_dimer);
        // strongest hetero-dimer with another saved primer of this document
        let xd: Option<(String, primer_analysis::DimerReport)> = clean_str.as_deref().and_then(|p| {
            doc.primers
                .iter()
                .filter(|other| Some(other.id) != st.id)
                .filter_map(|other| {
                    let r = primer_analysis::cross_dimer(p, &other.sequence);
                    r.any().then(|| (other.name.clone(), r))
                })
                .min_by(|a, b| a.1.dg().partial_cmp(&b.1.dg()).unwrap_or(std::cmp::Ordering::Equal))
        });
        // scan the annealed 3' part (not a 5' tail) against the template
        let spec = clean_str.as_deref().map(|p| {
            let probe = match bindings.first() {
                Some(b) => primer_analysis::annealed_part(p, p.len().saturating_sub(b.annealed.len())),
                None => p,
            };
            primer_analysis::specificity(probe, &doc.seq, doc.is_circular())
        });
        let editing_id = st.id;
        let has_other_primers = doc.primers.iter().any(|o| Some(o.id) != editing_id);
        // a new or renamed primer may not take the name of another primer of this document
        let name_clash: Option<String> = {
            let want = st.name.trim();
            if want.is_empty() {
                None
            } else {
                doc.primers
                    .iter()
                    .find(|p| Some(p.id) != editing_id && p.name.trim().eq_ignore_ascii_case(want))
                    .map(|p| tf("A primer named “{}” already exists in this document — choose another name.", &[p.name.trim()]))
            }
        };
        let has_selection = doc.selection.map(|(s, e)| e > s && e <= doc.len()).unwrap_or(false);
        let ctrl_enter = ctx.input(|i| i.modifiers.command && i.key_pressed(egui::Key::Enter));
        let mut save = false;
        let mut cancel = false;
        // The form grows with binding sites and specificity rows. It scrolls inside a viewport sized
        // to the window, while the error line and the Save / Cancel footer stay pinned below it, so
        // Save and Cancel are always on screen without scrolling.
        let form_max_h = (ctx.screen_rect().height() - 250.0).clamp(240.0, 680.0);
        let (_, xclosed) = modal(ctx, "primer_dialog", title, 690.0, |ui| {
            ui.set_width(650.0);
            ScrollArea::vertical()
                .id_salt("primer_dialog_scroll")
                .max_height(form_max_h)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                ui.set_width(650.0);
                // ---- name (full width) ----
                ui.horizontal(|ui| {
                    ui.add_sized([62.0, 20.0], egui::Label::new(egui::RichText::new("Name").size(12.0).color(theme::TEXT_MUTED())));
                    if theme::text_edit(ui, &mut st.name, "e.g. GFP_FOR", 572.0).changed() {
                        st.error.clear();
                    }
                });
                if let Some(msg) = &name_clash {
                    ui.horizontal(|ui| {
                        ui.add_space(66.0);
                        ui.add(egui::Label::new(egui::RichText::new(msg).size(11.0).color(theme::lit(0x9a, 0x5b, 0x00))).wrap());
                    });
                }
                ui.add_space(8.0);
                ui.horizontal_top(|ui| {
                    // ================= left column: sequence, tools, description =================
                    ui.vertical(|ui| {
                        ui.set_width(340.0);
                        ui.label(egui::RichText::new("Sequence (5'→3')").font(theme::bold(12.0)).color(theme::TEXT()));
                        ui.add_space(3.0);
                        ui.add(
                            egui::TextEdit::multiline(&mut st.sequence)
                                .hint_text("5'→3' primer sequence, e.g. ATGGTGAGCAAGGGCGAGGAG")
                                .desired_width(336.0)
                                .desired_rows(4)
                                .font(theme::mono(12.5)),
                        );
                        ui.add_space(5.0);
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            let rc_btn = ui.add_enabled(!clean.is_empty() && !invalid, egui::Button::new(egui::RichText::new("⇄ Reverse Complement").size(11.5)));
                            if rc_btn.on_hover_text("Replace the sequence with its reverse complement").clicked() {
                                st.sequence = sequtil::revcomp_str(&String::from_utf8_lossy(&clean));
                            }
                            let sel_btn = ui.add_enabled(has_selection, egui::Button::new(egui::RichText::new(tr("From Selection")).size(11.5)));
                            if sel_btn
                                .on_hover_text(if doc.seq_show_rc {
                                    "Use the bases currently selected in the Sequence view (reverse-complemented, as the bottom strand is shown)"
                                } else {
                                    "Use the bases currently selected in the Sequence view"
                                })
                                .clicked()
                            {
                                if let Some((s, e)) = doc.selection {
                                    let (s, e) = (s.min(doc.len()), e.min(doc.len()));
                                    let bases = if doc.seq_show_rc { sequtil::revcomp(&doc.seq[s..e]) } else { doc.seq[s..e].to_vec() };
                                    st.sequence = String::from_utf8_lossy(&bases).to_string();
                                }
                            }
                            if ui.add_enabled(!st.sequence.is_empty(), egui::Button::new(egui::RichText::new(tr("Clear")).size(11.5))).clicked() {
                                st.sequence.clear();
                            }
                        });
                        ui.add_space(4.0);
                        ui.label(egui::RichText::new("Spaces and numbers in the sequence are ignored.").size(10.5).color(theme::TEXT_FAINT()));
                        ui.add_space(10.0);
                        ui.label(egui::RichText::new("Description").font(theme::bold(12.0)).color(theme::TEXT()));
                        ui.add_space(3.0);
                        ui.add(
                            egui::TextEdit::multiline(&mut st.description)
                                .hint_text("optional — purpose, target, notes")
                                .desired_width(336.0)
                                .desired_rows(2)
                                .font(FontId::proportional(12.0)),
                        );
                        ui.add_space(8.0);
                        // role hint derived from where the primer binds (shown for new primers too)
                        if valid && !bindings.is_empty() {
                            let fwd = bindings[0].bound_strand == 1;
                            let role = if fwd {
                                "Anneals to the bottom strand and extends rightward — a Forward primer."
                            } else {
                                "Anneals to the top strand and extends leftward — a Reverse primer."
                            };
                            let pid = st.id;
                            egui::Frame::NONE
                                .fill(theme::ACCENT_SOFT2())
                                .stroke(Stroke::new(1.0, theme::lit(0xc9, 0xdc, 0xf5)))
                                .corner_radius(6)
                                .inner_margin(egui::Margin::symmetric(9, 6))
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    ui.add(egui::Label::new(egui::RichText::new(role).size(11.0).color(theme::ACCENT_DARK())).wrap());
                                    ui.add_space(3.0);
                                    if let Some(pid) = pid {
                                        let label = if fwd { "Use in PCR as Forward Primer…" } else { "Use in PCR as Reverse Primer…" };
                                        if ui.add(egui::Button::new(egui::RichText::new(label).size(11.0))).on_hover_text("Opens the PCR dialog with the saved primer loaded").clicked() {
                                            actions.push(Action::OpenPcrDialogWith {
                                                fwd: if fwd { Some(pid) } else { None },
                                                rev: if fwd { None } else { Some(pid) },
                                            });
                                        }
                                    } else {
                                        ui.label(egui::RichText::new("Save it to use it directly from the PCR dialog.").size(10.5).color(theme::TEXT_MUTED()));
                                    }
                                });
                        }
                    });
                    ui.add_space(14.0);
                    // ================= right column: live properties + binding map =================
                    ui.vertical(|ui| {
                        ui.set_width(292.0);
                        // --- properties card ---
                        egui::Frame::NONE
                            .fill(theme::BG_SOFT())
                            .stroke(Stroke::new(1.0, theme::BORDER_SOFT()))
                            .corner_radius(8)
                            .inner_margin(egui::Margin::symmetric(11, 9))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.label(egui::RichText::new("Properties").font(theme::bold(12.0)).color(theme::TEXT()));
                                ui.add_space(6.0);
                                if !valid {
                                    let (msg, col) = if clean.is_empty() {
                                        ("Enter a primer sequence to see its length, Tm, GC content and binding sites.", theme::TEXT_MUTED())
                                    } else {
                                        ("Primer sequence may only contain A, C, G and T.", theme::RED())
                                    };
                                    ui.add(egui::Label::new(egui::RichText::new(msg).size(11.5).color(col)).wrap());
                                    ui.add_space(38.0);
                                } else {
                                    let tm = sequtil::tm_default(&clean);
                                    let gc = sequtil::gc_content(&clean);
                                    let n = clean.len();
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing.x = 5.0;
                                        let tm_col = if tm < 50.0 || tm > 68.0 { theme::lit(0x9a, 0x5b, 0x00) } else { theme::TEXT() };
                                        stat_tile(ui, "Length", &format!("{} nt", n), theme::TEXT());
                                        stat_tile(ui, "Tm (NN)", &format!("{:.1}°C", tm), tm_col);
                                        stat_tile(ui, "GC content", &format!("{:.0}%", gc), theme::TEXT());
                                    });
                                    ui.add_space(7.0);
                                    let last = clean.last().map(|b| (*b as char).to_ascii_uppercase()).unwrap_or(' ');
                                    let gc_clamp = last == 'G' || last == 'C';
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing.x = 6.0;
                                        ui.label(egui::RichText::new("3' base").size(11.0).color(theme::TEXT_MUTED()));
                                        ui.label(egui::RichText::new(last.to_string()).font(theme::mono_bold(11.5)).color(theme::TEXT()));
                                        if gc_clamp {
                                            theme::badge(ui, "G/C clamp", theme::lit(0xdd, 0xf3, 0xe4), theme::lit(0x1c, 0x6b, 0x3f));
                                        } else {
                                            theme::badge(ui, "A/T end", theme::lit(0xfb, 0xf0, 0xd5), theme::lit(0x8a, 0x5a, 0x00));
                                        }
                                    });
                                    ui.add_space(6.0);
                                    ui.checkbox(&mut st.mutagenesis, egui::RichText::new("Mutagenesis primer").size(11.0))
                                        .on_hover_text("Align the primer's 5' part to the template allowing up to 3 mismatches — mismatched bases are shown in red in the binding site below and on the map.");
                                    ui.add_space(5.0);
                                    let mut notes: Vec<(&str, Color32)> = Vec::new();
                                    if tm < 50.0 {
                                        notes.push(("Tm below 50 °C — lengthen the primer or add G/C bases at the 3' end.", theme::AMBER()));
                                    } else if tm > 68.0 {
                                        notes.push(("Tm above 68 °C — the primer may form secondary structures.", theme::AMBER()));
                                    } else {
                                        notes.push(("Tm is within the typical 50–68 °C PCR annealing range.", theme::lit(0x1c, 0x6b, 0x3f)));
                                    }
                                    if !gc_clamp {
                                        notes.push(("Ends in A/T — a 3' G or C (GC clamp) gives stronger priming.", theme::TEXT_MUTED()));
                                    }
                                    if n < 18 {
                                        notes.push(("Short primer (under 18 nt) — check specificity on the template.", theme::TEXT_MUTED()));
                                    }
                                    for (t, c) in notes {
                                        ui.horizontal_top(|ui| {
                                            ui.spacing_mut().item_spacing.x = 5.0;
                                            ui.label(egui::RichText::new("•").size(11.0).color(c));
                                            ui.add(egui::Label::new(egui::RichText::new(t).size(11.0).color(c)).wrap());
                                        });
                                    }
                                }
                            });
                        if clean_str.is_some() {
                            // --- hairpin & dimer card ---
                            egui::Frame::NONE
                                .fill(theme::BG_SOFT())
                                .stroke(Stroke::new(1.0, theme::BORDER_SOFT()))
                                .corner_radius(8)
                                .inner_margin(egui::Margin::symmetric(11, 9))
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    ui.label(egui::RichText::new("Hairpin & dimers").font(theme::bold(12.0)).color(theme::TEXT()));
                                    ui.add_space(5.0);
                                    match &hp {
                                        Some(h) => analysis_row(ui, "Hairpin", &h.text(), h.strong()),
                                        None => analysis_row(ui, "Hairpin", "none detected", false),
                                    }
                                    if let Some(r) = &sd {
                                        analysis_row(ui, "Self-dimer", &r.text(), r.strong());
                                    }
                                    match &xd {
                                        Some((name, r)) => analysis_row(ui, "Hetero-dimer", &format!("with {}: {}", name, r.text()), r.strong()),
                                        None if has_other_primers => analysis_row(ui, "Hetero-dimer", "none detected with the other saved primers", false),
                                        None => {}
                                    }
                                    ui.add_space(3.0);
                                    ui.add(
                                        egui::Label::new(
                                            egui::RichText::new("ΔG at 37 °C by nearest-neighbour stacking; stretches of 4 bp or more are scored and a 3' end paired over 5 nt or more is flagged as extendable.")
                                                .size(10.0)
                                                .color(theme::TEXT_FAINT()),
                                        )
                                        .wrap(),
                                    );
                                });
                            ui.add_space(8.0);
                        }
                        // --- binding card ---
                        egui::Frame::NONE
                            .fill(theme::BG_SOFT())
                            .stroke(Stroke::new(1.0, theme::BORDER_SOFT()))
                            .corner_radius(8)
                            .inner_margin(egui::Margin::symmetric(11, 9))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.label(egui::RichText::new(format!("Binding to {}", doc.display_name())).font(theme::bold(12.0)).color(theme::TEXT()));
                                ui.add_space(5.0);
                                if !valid {
                                    ui.add(egui::Label::new(egui::RichText::new("Binding sites on the template appear here once a valid sequence is entered.").size(11.0).color(theme::TEXT_MUTED())).wrap());
                                } else if clean.len() < 4 {
                                    ui.label(egui::RichText::new("Enter at least 4 bases.").size(11.0).color(theme::TEXT_MUTED()));
                                } else if bindings.is_empty() {
                                    ui.add(egui::Label::new(egui::RichText::new("No exact binding site on this template.").size(11.5).color(theme::AMBER())).wrap());
                                    ui.add_space(2.0);
                                    if spec.as_ref().is_some_and(|s| !s.end_mismatch.is_empty()) {
                                        ui.add(egui::Label::new(egui::RichText::new("Its 3' end still maps with a mismatch — a mutagenesis primer with a mutated 3' base binds here (sites below).").size(10.5).color(theme::TEXT_MUTED())).wrap());
                                    } else {
                                        ui.add(egui::Label::new(egui::RichText::new("A primer binds where its 3' end matches the template for at least 8 nt.").size(10.5).color(theme::TEXT_MUTED())).wrap());
                                    }
                                } else {
                                    let full = String::from_utf8_lossy(&clean).to_uppercase();
                                    for (bi, b) in bindings.iter().take(4).enumerate() {
                                        if bi > 0 {
                                            ui.add_space(4.0);
                                            theme::hline(ui, theme::BORDER_SOFT());
                                            ui.add_space(4.0);
                                        }
                                        ui.horizontal(|ui| {
                                            let (txt, col) = if b.bound_strand == 1 {
                                                ("→ forward · top strand", theme::lit(0x1c, 0x6b, 0x3f))
                                            } else {
                                                ("← reverse · bottom strand", theme::PURPLE())
                                            };
                                            ui.label(egui::RichText::new(txt).font(theme::bold(11.0)).color(col));
                                            theme::right_row(ui, |ui| {
                                                ui.label(egui::RichText::new(format!("{}–{}", b.start + 1, b.end.min(doc.len()))).font(theme::mono(11.0)).color(theme::TEXT()));
                                            });
                                        });
                                        let tail = clean.len().saturating_sub(b.annealed.len());
                                        let mm = &b.mismatches;
                                        let mut info = if mm.is_empty() {
                                            format!("anneals {} nt · Tm {:.1}°C", b.annealed.len(), b.tm)
                                        } else {
                                            format!(
                                                "aligns {} nt · {} mismatch{} · Tm {:.1}°C",
                                                b.annealed.len(),
                                                mm.len(),
                                                if mm.len() == 1 { "" } else { "es" },
                                                b.tm
                                            )
                                        };
                                        if tail > 0 {
                                            info.push_str(&format!(" · 5' tail {} nt", tail));
                                        }
                                        ui.label(egui::RichText::new(info).size(11.0).color(theme::TEXT_MUTED()));
                                        if !mm.is_empty() {
                                            let pos: Vec<String> = b.mismatch_positions(doc.len()).iter().map(|p| (p + 1).to_string()).collect();
                                            ui.add(
                                                egui::Label::new(
                                                    egui::RichText::new(format!(
                                                        "Mismatch{} at template position {} — red below.",
                                                        if mm.len() == 1 { "" } else { "es" },
                                                        pos.join(", ")
                                                    ))
                                                    .size(10.5)
                                                    .color(theme::RED()),
                                                )
                                                .wrap(),
                                            );
                                        }
                                        // primer sequence: grey 5' tail, accent aligned part, red mismatched bases
                                        let mm_idx: std::collections::HashSet<usize> = b.mismatch_primer_indices(full.len()).into_iter().collect();
                                        let mut runs: Vec<(Color32, String)> = Vec::new();
                                        for (i, ch) in full.chars().enumerate() {
                                            let col = if mm_idx.contains(&i) {
                                                theme::RED()
                                            } else if i < tail {
                                                theme::TEXT_FAINT()
                                            } else {
                                                theme::ACCENT_DARK()
                                            };
                                            match runs.last_mut() {
                                                Some((c, run)) if *c == col => run.push(ch),
                                                _ => runs.push((col, ch.to_string())),
                                            }
                                        }
                                        ui.horizontal_wrapped(|ui| {
                                            ui.spacing_mut().item_spacing.x = 0.0;
                                            ui.spacing_mut().item_spacing.y = 0.0;
                                            for (c, run) in runs {
                                                ui.label(egui::RichText::new(run).font(theme::mono(10.5)).color(c));
                                            }
                                        });
                                    }
                                    if bindings.len() > 4 {
                                        ui.add_space(2.0);
                                        ui.label(egui::RichText::new(format!("+ {} more binding site(s)", bindings.len() - 4)).size(10.5).color(theme::TEXT_FAINT()));
                                    }
                                }
                                if let Some(sp) = &spec {
                                    ui.add_space(6.0);
                                    theme::hline(ui, theme::BORDER_SOFT());
                                    ui.add_space(5.0);
                                    ui.horizontal(|ui| {
                                        ui.label(egui::RichText::new("Specificity").font(theme::bold(11.5)).color(theme::TEXT()));
                                        theme::right_row(ui, |ui| {
                                            let (txt, col) = if sp.unique() {
                                                ("unique on this template", theme::lit(0x1c, 0x6b, 0x3f))
                                            } else {
                                                ("check sites", theme::lit(0x9a, 0x5b, 0x00))
                                            };
                                            ui.label(egui::RichText::new(txt).size(10.5).color(col));
                                        });
                                    });
                                    ui.add(
                                        egui::Label::new(
                                            egui::RichText::new(format!(
                                                "3' probe of {} nt, both strands, up to {} mismatches{}",
                                                sp.probe_len,
                                                primer_analysis::MAX_OFF_TARGET_MISMATCHES,
                                                if doc.is_circular() { " (circular)" } else { "" }
                                            ))
                                            .size(10.0)
                                            .color(theme::TEXT_FAINT()),
                                        )
                                        .wrap(),
                                    );
                                    ui.add_space(3.0);
                                    if sp.exact.len() > 1 {
                                        analysis_row(ui, "Exact sites", &format!("{} — the primer's 3' end matches more than one place", sp.exact.len()), true);
                                    }
                                    for m in sp.near.iter().take(3) {
                                        analysis_row(ui, "Near match", &site_match_line(m, sp.probe_len, doc.len()), true);
                                    }
                                    if sp.near.len() > 3 {
                                        ui.label(egui::RichText::new(format!("+ {} more near match(es)", sp.near.len() - 3)).size(10.5).color(theme::TEXT_MUTED()));
                                    }
                                    for m in sp.end_mismatch.iter().take(3) {
                                        analysis_row(ui, "3' mismatch", &site_match_line(m, sp.probe_len, doc.len()), true);
                                    }
                                    if sp.end_mismatch.len() > 3 {
                                        ui.label(egui::RichText::new(format!("+ {} more 3' mismatch site(s)", sp.end_mismatch.len() - 3)).size(10.5).color(theme::TEXT_MUTED()));
                                    }
                                    if sp.exact.len() <= 1 && sp.near.is_empty() && sp.end_mismatch.is_empty() {
                                        let msg = if sp.exact.is_empty() {
                                            "No match of the primer's 3' end within 3 mismatches."
                                        } else {
                                            "No other site matches the primer's 3' end within 3 mismatches."
                                        };
                                        ui.label(egui::RichText::new(msg).size(11.0).color(theme::TEXT_MUTED()));
                                    } else if sp.near.is_empty() && sp.end_mismatch.is_empty() && sp.exact.len() == 1 {
                                        ui.label(egui::RichText::new("No near matches or 3' end mismatches.").size(10.5).color(theme::TEXT_MUTED()));
                                    }
                                }
                            });
                    });
                });
            });
        if !st.error.is_empty() {
            ui.add_space(6.0);
            ui.label(egui::RichText::new(&st.error).size(12.0).color(theme::RED()));
        }
        let ok = !clean.is_empty() && !invalid && !st.name.trim().is_empty();
        if ctrl_enter && ok {
            save = true;
        }
        footer_row(ui, &mut cancel, if st.id.is_some() { "Save Changes" } else { "Add Primer" }, ok, &mut save);
    });
    if xclosed || cancel {
        closed = true;
    }
    if save && !closed {
        if st.name.trim().is_empty() {
            st.error = "Please enter a name for the primer".to_string();
            return true;
        }
        if clean.len() < 4 {
            st.error = "Primer sequence is too short".to_string();
            return true;
        }
        if let Some(msg) = &name_clash {
            st.error = msg.clone();
            return true;
        }
        actions.push(Action::SavePrimer(PrimerDraft {
            id: st.id,
            name: st.name.trim().to_string(),
            sequence: String::from_utf8_lossy(&clean).to_string(),
            description: st.description.trim().to_string(),
            mutagenesis: st.mutagenesis,
        }));
        closed = true;
    }
    !closed
}

// =====================================================================
// Detect common features dialog
// =====================================================================

pub fn detect_dialog(ctx: &egui::Context, st: &mut DetectState, doc: &DnaDoc, user_db: &[features_db::DbFeature], actions: &mut Vec<Action>) -> bool {
    let mut closed = false;
    let mut add = false;
    let mut cancel = false;
    let mut open_interpro = false;
    if st.dirty {
        st.results = features_db::detect_common_features_with(&doc.seq, doc.is_circular(), st.threshold_pct / 100.0, user_db);
        st.selected = vec![true; st.results.len()];
        st.dirty = false;
    }
    let len = doc.len();
    let (_, xclosed) = modal(ctx, "detect_dialog", tr("Detect Common Features"), 760.0, |ui| {
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new("Threshold for feature detection by DNA match:").size(12.5).color(theme::TEXT()));
            if ui.add(egui::Slider::new(&mut st.threshold_pct, 70.0..=100.0).suffix("%").fixed_decimals(0)).changed() {
                st.dirty = true;
            }
        });
        ui.add_space(6.0);
        ui.label(egui::RichText::new(format!("Add detected features to {} ({} bp):", doc.display_name(), sequtil::fmt_int(len))).font(theme::bold(12.5)).color(theme::TEXT()));
        ui.add_space(4.0);
        let selected_count = st.selected.iter().filter(|s| **s).count();
        egui::Frame::NONE.fill(theme::BG_SOFT()).stroke(Stroke::new(1.0, theme::BORDER_SOFT())).corner_radius(7).show(ui, |ui| {
            egui::Frame::NONE.fill(theme::lit(0xe9, 0xf5, 0xec)).inner_margin(egui::Margin::symmetric(10, 5)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(
                    egui::RichText::new(format!("{} common feature{} detected in this sequence", st.results.len(), if st.results.len() == 1 { "" } else { "s" }))
                        .font(theme::bold(12.0))
                        .color(theme::lit(0x1c, 0x5e, 0x37)),
                );
            });
            ScrollArea::vertical().id_salt("detect_scroll").max_height(380.0).auto_shrink([false, false]).show(ui, |ui| {
                for (i, d) in st.results.iter().enumerate() {
                    let row_bg = if i % 2 == 0 { theme::lit(255, 255, 255) } else { theme::lit(0xf6, 0xf8, 0xfa) };
                    egui::Frame::NONE.fill(row_bg).inner_margin(egui::Margin::symmetric(10, 6)).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            ui.checkbox(&mut st.selected[i], "");
                            let (r, _) = ui.allocate_exact_size(Vec2::splat(13.0), Sense::hover());
                            ui.painter().rect_filled(r, 3.0, theme::cb(model::parse_hex_color(&d.color)));
                            ui.painter().rect_stroke(r, 3.0, Stroke::new(1.0, theme::lit(0x70, 0x7b, 0x89)), egui::StrokeKind::Inside);
                            ui.allocate_ui_with_layout(Vec2::new(190.0, 20.0), Layout::left_to_right(Align::Center), |ui| {
                                ui.label(egui::RichText::new(&d.name).font(theme::bold(12.5)).color(theme::TEXT()));
                            });
                            theme::badge(ui, &d.ftype, theme::lit(0xea, 0xef, 0xf5), theme::lit(0x3d, 0x4a, 0x5c));
                            let end_disp = if d.end > len { d.end - len } else { d.end };
                            ui.label(
                                egui::RichText::new(if d.end > len { format!("{}–{} ↻", d.start + 1, end_disp) } else { format!("{}–{}", d.start + 1, end_disp) })
                                    .monospace()
                                    .size(11.5)
                                    .color(theme::TEXT_MUTED()),
                            );
                            ui.label(egui::RichText::new(if d.reverse { "←" } else { "→" }).font(theme::bold(13.0)).color(if d.reverse { theme::RED() } else { theme::GREEN() }));
                            ui.label(egui::RichText::new(format!("{} bp", d.end - d.start)).size(11.5).color(theme::TEXT_MUTED()));
                            theme::right_row(ui, |ui| {
                                ui.label(
                                    egui::RichText::new(format!("{:.1}%", d.identity * 100.0))
                                        .font(theme::bold(11.5))
                                        .color(if d.identity >= 0.999 { theme::GREEN() } else { theme::AMBER() }),
                                );
                            });
                        });
                        if d.ftype == "CDS" && !d.translation.is_empty() {
                            ui.horizontal(|ui| {
                                ui.add_space(26.0);
                                let tr: String = d.translation.chars().take(70).collect();
                                ui.label(egui::RichText::new(format!("{}…", tr)).font(theme::mono(10.0)).color(theme::TEXT_FAINT()));
                            });
                        }
                    });
                }
                if st.results.is_empty() {
                    ui.add_space(24.0);
                    ui.vertical_centered(|ui| {
                        ui.label(egui::RichText::new("No common features detected at this threshold.").size(12.5).color(theme::TEXT_MUTED()));
                        ui.label(egui::RichText::new("Try lowering the threshold.").size(11.5).color(theme::TEXT_FAINT()));
                        ui.add_space(6.0);
                        if theme::soft_button(ui, tr("Search InterPro domains online…")).clicked() {
                            open_interpro = true;
                        }
                    });
                    ui.add_space(24.0);
                }
            });
        });
        ui.add_space(8.0);
        theme::right_row(ui, |ui| {
            let ok = selected_count > 0;
            let label = format!("Add {} Feature{}", selected_count, if selected_count == 1 { "" } else { "s" });
            let btn = egui::Button::new(egui::RichText::new(label).color(Color32::WHITE).font(theme::bold(12.5)))
                .fill(if ok { theme::ACCENT() } else { theme::lit(0xb9, 0xc6, 0xd6) })
                .stroke(Stroke::new(1.0, if ok { theme::ACCENT_DARK() } else { theme::lit(0xb9, 0xc6, 0xd6) }))
                .corner_radius(6)
                .min_size(Vec2::new(140.0, 28.0));
            if ui.add_enabled(ok, btn).clicked() {
                add = true;
            }
            ui.add_space(6.0);
            if theme::soft_button(ui, tr("Cancel")).clicked() {
                cancel = true;
            }
            theme::left_row(ui, |ui| {
                ui.label(egui::RichText::new(format!("{} of {} selected", selected_count, st.results.len())).size(11.5).color(theme::TEXT_MUTED()));
            });
        });
    });
    if xclosed || cancel {
        closed = true;
    }
    if open_interpro && !closed {
        actions.push(Action::OpenInterpro { accession: genecraft::online::uniprot_accession_of(doc) });
        closed = true;
    }
    if add && !closed {
        let mut feats: Vec<Feature> = Vec::new();
        for (i, d) in st.results.iter().enumerate() {
            if st.selected[i] {
                feats.push(d.to_feature(&doc.seq, len));
            }
        }
        if !feats.is_empty() {
            actions.push(Action::AddDetected(feats));
        }
        closed = true;
    }
    !closed
}

// =====================================================================
// Base edit dialog (insert / replace)
// =====================================================================

pub fn base_dialog(ctx: &egui::Context, st: &mut BaseEditState, doc: &DnaDoc, actions: &mut Vec<Action>) -> bool {
    let mut closed = false;
    let mut ok = false;
    let mut cancel = false;
    let (title, info) = match st.mode {
        BaseMode::Insert { pos } => ("Insert Bases", format!("Insert bases before position {} of {} ({} bp).", pos + 1, doc.display_name(), doc.len())),
        BaseMode::Replace { start, end } => ("Replace Bases", format!("Replace bases {}–{} ({} bp) of {}.", start + 1, end, end - start, doc.display_name())),
    };
    let clean = sequtil::clean_seq_text(&st.text);
    let (_, xclosed) = modal(ctx, "base_dialog", title, 520.0, |ui| {
        ui.label(egui::RichText::new(&info).size(12.0).color(theme::TEXT_MUTED()));
        ui.add_space(6.0);
        ui.add(
            egui::TextEdit::multiline(&mut st.text)
                .hint_text("Enter bases, e.g. ATGGTGAGCAAGGGCGAGGAG — spaces and numbers are ignored")
                .desired_width(480.0)
                .desired_rows(4)
                .font(theme::mono(12.5)),
        );
        ui.add_space(4.0);
        ui.label(egui::RichText::new(format!("{} bases entered  ·  GC {:.1}%", clean.len(), sequtil::gc_content(&clean))).size(11.5).color(theme::TEXT_MUTED()));
        if !st.error.is_empty() {
            ui.label(egui::RichText::new(&st.error).size(12.0).color(theme::RED()));
        }
        let enabled = !clean.is_empty();
        let label = match st.mode { BaseMode::Insert { .. } => "Insert", BaseMode::Replace { .. } => "Replace" };
        footer_row(ui, &mut cancel, label, enabled, &mut ok);
    });
    if xclosed || cancel {
        closed = true;
    }
    if ok && !closed {
        let s = String::from_utf8_lossy(&clean).to_string();
        actions.push(Action::BaseEdit(BaseEditData { mode: st.mode.clone(), bases: s }));
        closed = true;
    }
    !closed
}

// =====================================================================
// New document dialog
// =====================================================================

pub fn new_doc_dialog(ctx: &egui::Context, st: &mut NewDocState, actions: &mut Vec<Action>) -> bool {
    let mut closed = false;
    let mut create = false;
    let mut cancel = false;
    let clean = sequtil::clean_seq_text(&st.sequence);
    let (_, xclosed) = modal(ctx, "new_doc_dialog", tr("New DNA or RNA File"), 560.0, |ui| {
        ui.horizontal(|ui| {
            field_label(ui, "File name");
            ui.add_space(52.0);
            theme::text_edit(ui, &mut st.name, "e.g. my_construct.dna", 340.0);
        });
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            field_label(ui, "Molecule");
            ui.add_space(58.0);
            ui.radio_value(&mut st.rna, false, egui::RichText::new("DNA").size(12.5));
            ui.radio_value(&mut st.rna, true, egui::RichText::new("RNA").size(12.5));
        });
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            field_label(ui, "Topology");
            ui.add_space(56.0);
            ui.radio_value(&mut st.circular, true, egui::RichText::new("Circular").size(12.5));
            ui.radio_value(&mut st.circular, false, egui::RichText::new("Linear").size(12.5));
            ui.add_space(14.0);
            field_label(ui, "Strands");
            ui.radio_value(&mut st.single, false, egui::RichText::new("Double-stranded").size(12.5));
            ui.radio_value(&mut st.single, true, egui::RichText::new("Single-stranded").size(12.5));
        });
        ui.add_space(6.0);
        field_label(ui, "Sequence (optional — can also be typed or pasted later)");
        ui.add(
            egui::TextEdit::multiline(&mut st.sequence)
                .hint_text("ATGGTGAGCAAG…")
                .desired_width(520.0)
                .desired_rows(5)
                .font(theme::mono(12.0)),
        );
        ui.add_space(4.0);
        ui.label(egui::RichText::new(format!("{} bases  ·  GC {:.1}%", clean.len(), sequtil::gc_content(&clean))).size(11.5).color(theme::TEXT_MUTED()));
        if !st.error.is_empty() {
            ui.label(egui::RichText::new(&st.error).size(12.0).color(theme::RED()));
        }
        footer_row(ui, &mut cancel, "Create", true, &mut create);
    });
    if xclosed || cancel {
        closed = true;
    }
    if create && !closed {
        let mut name = st.name.trim().to_string();
        if name.is_empty() {
            name = "Untitled.dna".to_string();
        } else if !name.contains('.') {
            name.push_str(".dna");
        }
        actions.push(Action::NewDoc(NewDocData {
            name,
            seq: String::from_utf8_lossy(&clean).to_string(),
            circular: st.circular,
            single: st.single,
            rna: st.rna,
        }));
        closed = true;
    }
    !closed
}

// =====================================================================
// Linearize dialog
// =====================================================================

pub fn linearize_dialog(ctx: &egui::Context, st: &mut LinearizeState, doc: &DnaDoc, actions: &mut Vec<Action>) -> bool {
    let mut closed = false;
    let mut go = false;
    let mut cancel = false;
    let len = doc.len();
    let (_, xclosed) = modal(ctx, "linearize_dialog", tr("Linearize Circular DNA"), 460.0, |ui| {
        ui.add(
            egui::Label::new(
                egui::RichText::new(format!(
                    "{} is circular ({} bp). Choose the base that should become the new position 1 of the linear molecule.",
                    doc.display_name(),
                    sequtil::fmt_int(len)
                ))
                .size(12.0)
                .color(theme::TEXT_MUTED()),
            )
            .wrap(),
        );
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            field_label(ui, "New position 1 (base)");
            theme::text_edit(ui, &mut st.pos, "1", 90.0);
        });
        if !st.error.is_empty() {
            ui.label(egui::RichText::new(&st.error).size(12.0).color(theme::RED()));
        }
        let ok = matches!(st.pos.trim().parse::<usize>(), Ok(v) if v >= 1 && v <= len);
        footer_row(ui, &mut cancel, "Linearize", ok, &mut go);
    });
    if xclosed || cancel {
        closed = true;
    }
    if go && !closed {
        if let Ok(v) = st.pos.trim().parse::<usize>() {
            actions.push(Action::Linearize(LinearizeData { pos0: v.saturating_sub(1) }));
            closed = true;
        }
    }
    !closed
}

// =====================================================================
// About & shortcuts
// =====================================================================

/// About box. Returns `(keep_open, open_upgrade_dialog)`.
pub fn about_dialog(ctx: &egui::Context) -> (bool, bool) {
    let mut closed = false;
    let mut upgrade = false;
    let version = env!("CARGO_PKG_VERSION");
    let (_, xclosed) = modal(ctx, "about_dialog", tr("About GeneCraft"), 500.0, |ui| {
        ui.label(egui::RichText::new("GeneCraft").font(theme::bold(22.0)).color(theme::TEXT()));
        ui.label(egui::RichText::new(tf("Version {}  ·  native cross-platform DNA analysis and cloning workbench", &[version])).size(12.0).color(theme::TEXT_MUTED()));
        ui.add_space(10.0);
        ui.add(
            egui::Label::new(
                egui::RichText::new(tr(
                    "GeneCraft is a desktop application for viewing, annotating, editing and cloning DNA sequences. It opens native .dna documents, GenBank, EMBL, FASTA, SnapGene, UniProt, PIR and FASTQ files and SCF/ABI traces, draws plasmid maps and base-level sequence views, finds restriction sites, translates CDS features, detects common features, and simulates restriction cloning, PCR, Golden Gate assembly and agarose gels. It also finds ORFs, reports codon usage, assembles sequencing reads into contigs, predicts RNA secondary structure with a 3D molecule viewer, and can upgrade itself from GitHub Releases.",
                ))
                .size(12.5),
            )
            .wrap(),
        );
        ui.add_space(10.0);
        ui.label(egui::RichText::new(tr("Built with Rust and egui/eframe. Runs on Linux, Windows and macOS.")).size(12.0).color(theme::TEXT_MUTED()));
        ui.add_space(10.0);
        ui.label(
            egui::RichText::new(tr(
                "Restriction enzyme recognition sites and common feature sequences are standard published biological reference data. Sample documents are opened from your files or from the DNALinux/biosamples collection (MIT), pinned as the git submodule third_party/biosamples; the common-features library is derived from two of its plasmids.",
            ))
            .size(11.0)
            .color(theme::TEXT_FAINT()),
        );
        ui.add_space(10.0);
        theme::right_row(ui, |ui| {
            if theme::primary_button(ui, tr("Close")).clicked() {
                closed = true;
            }
            ui.add_space(6.0);
            if theme::soft_button(ui, tr("Check for Updates…")).clicked() {
                upgrade = true;
            }
        });
    });
    (!(closed || xclosed), upgrade)
}

pub fn shortcuts_dialog(ctx: &egui::Context) -> bool {
    let mut closed = false;
    let rows = [
        ("Ctrl+N", "New DNA or RNA file"),
        ("Ctrl+O", "Open file"),
        ("Ctrl+S", "Save"),
        ("Ctrl+W / ⌘W", "Close the active tab (asks before discarding changes)"),
        ("Ctrl+Z / Ctrl+Y", "Undo / Redo"),
        ("Ctrl+C / Ctrl+V", "Copy selected bases / paste bases at selection"),
        ("Ctrl+F", "Find DNA sequence"),
        ("F3 / Shift+F3", "Find next / previous match"),
        ("Ctrl+1 … Ctrl+6", "Switch view: Map, Sequence, Enzymes, Features, Primers, History"),
        ("Ctrl+A", "Select all bases"),
        ("Delete", "Delete selected bases"),
        ("Ctrl++ / Ctrl+-", "Zoom in / out"),
        ("Double-click", "Edit a feature, primer or band under the cursor"),
        ("Esc", "Close dialog / clear selection"),
    ];
    let (_, xclosed) = modal(ctx, "shortcuts_dialog", tr("Keyboard Shortcuts"), 480.0, |ui| {
        for (k, d) in rows {
            ui.horizontal(|ui| {
                ui.allocate_ui_with_layout(Vec2::new(150.0, 20.0), Layout::left_to_right(Align::Center), |ui| {
                    ui.label(egui::RichText::new(k).font(theme::mono_bold(11.5)).color(theme::ACCENT_DARK()));
                });
                ui.label(egui::RichText::new(tr(d)).size(12.0).color(theme::TEXT()));
            });
        }
        ui.add_space(10.0);
        theme::right_row(ui, |ui| {
            if theme::primary_button(ui, tr("Close")).clicked() {
                closed = true;
            }
        });
    });
    !(closed || xclosed)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_ctx() -> egui::Context {
        let ctx = egui::Context::default();
        ctx.set_fonts(theme::fonts());
        theme::apply(&ctx, false);
        ctx
    }

    /// Collect the text of every text shape emitted during a pass.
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

    fn frame(ctx: &egui::Context, st: &mut PrimerEditState, doc: &DnaDoc, actions: &mut Vec<Action>) -> egui::FullOutput {
        frame_ev(ctx, st, doc, actions, Vec::new())
    }

    fn frame_ev(ctx: &egui::Context, st: &mut PrimerEditState, doc: &DnaDoc, actions: &mut Vec<Action>, events: Vec<egui::Event>) -> egui::FullOutput {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(1280.0, 1000.0))),
            events,
            ..Default::default()
        };
        ctx.run(input, |ctx| {
            primer_dialog(ctx, st, doc, actions);
        })
    }

    fn pointer(pos: egui::Pos2, pressed: bool) -> egui::Event {
        egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE }
    }

    /// Draw the primer dialog in a window of an explicit size and report whether it stays open.
    fn frame_sized(ctx: &egui::Context, st: &mut PrimerEditState, doc: &DnaDoc, actions: &mut Vec<Action>, size: Vec2, events: Vec<egui::Event>) -> (egui::FullOutput, bool) {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
            events,
            ..Default::default()
        };
        let mut open = true;
        let out = ctx.run(input, |ctx| {
            open = primer_dialog(ctx, st, doc, actions);
        });
        (out, open)
    }

    /// Clip rectangle of the first shape that draws exactly `label` (text inside the dialog's
    /// scroll viewport is clipped to the viewport; the pinned footer only to the window).
    fn text_clip(shapes: &[egui::epaint::ClippedShape], label: &str) -> Option<egui::Rect> {
        fn walk(shape: &egui::Shape, label: &str, out: &mut Option<egui::Rect>) -> bool {
            match shape {
                egui::Shape::Text(ts) => {
                    if ts.galley.text().trim() == label {
                        *out = Some(egui::Rect::from_min_size(ts.pos, ts.galley.size()));
                        return true;
                    }
                    false
                }
                egui::Shape::Vec(v) => v.iter().any(|s| walk(s, label, out)),
                _ => false,
            }
        }
        for cs in shapes {
            let mut r = None;
            if walk(&cs.shape, label, &mut r) {
                return Some(cs.clip_rect);
            }
        }
        None
    }

    /// Render the primer dialog and then scroll its form down, returning every frame drawn: the
    /// form scrolls inside its viewport while the Save / Cancel footer stays pinned below it, so
    /// content further down is only drawn once scrolled into view.
    fn frames_scrolling(ctx: &egui::Context, st: &mut PrimerEditState, doc: &DnaDoc, actions: &mut Vec<Action>) -> Vec<egui::FullOutput> {
        let _ = frame(ctx, st, doc, actions);
        let mut outs = vec![frame(ctx, st, doc, actions)];
        let center = egui::Pos2::new(640.0, 500.0);
        for _ in 0..14 {
            outs.push(frame_ev(
                ctx,
                st,
                doc,
                actions,
                vec![
                    egui::Event::PointerMoved(center),
                    egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta: Vec2::new(0.0, -160.0), modifiers: egui::Modifiers::NONE },
                ],
            ));
        }
        outs
    }

    fn texts_of(outs: &[egui::FullOutput]) -> Vec<String> {
        outs.iter().flat_map(|o| texts(&o.shapes)).collect()
    }

    /// On-screen rectangle of a piece of text emitted during a pass (the last match wins).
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

    /// True when some text shape with exactly `label` is drawn in `color`.
    fn text_colored(shapes: &[egui::epaint::ClippedShape], label: &str, color: Color32) -> bool {
        fn walk(shape: &egui::Shape, label: &str, color: Color32) -> bool {
            match shape {
                egui::Shape::Text(ts) => {
                    ts.galley.text().trim() == label && ts.galley.job.sections.first().map(|s| s.format.color) == Some(color)
                }
                egui::Shape::Vec(v) => v.iter().any(|s| walk(s, label, color)),
                _ => false,
            }
        }
        shapes.iter().any(|cs| walk(&cs.shape, label, color))
    }

    fn click(ctx: &egui::Context, st: &mut PrimerEditState, doc: &DnaDoc, actions: &mut Vec<Action>, at: egui::Pos2) -> egui::FullOutput {
        let _ = frame_ev(ctx, st, doc, actions, vec![egui::Event::PointerMoved(at), pointer(at, true)]);
        frame_ev(ctx, st, doc, actions, vec![pointer(at, false)])
    }

    fn sample_doc() -> DnaDoc {
        crate::test_fixtures::primer_template()
    }

    fn new_state(seq: &str) -> PrimerEditState {
        PrimerEditState { id: None, name: "T".into(), sequence: seq.to_string(), description: String::new(), error: String::new(), mutagenesis: false }
    }

    #[test]
    fn primer_dialog_shows_hairpin_dimer_and_specificity_checks() {
        let ctx = test_ctx();
        let doc = sample_doc();
        let other = doc.primers[0].clone();
        // a new primer that is the reverse complement of a saved primer: it pairs with that
        // primer over its whole length and its 3' end maps back onto the template
        let seq = sequtil::revcomp_str(&other.sequence);
        let mut st = new_state(&seq);
        let mut actions: Vec<Action> = Vec::new();
        let outs = frames_scrolling(&ctx, &mut st, &doc, &mut actions);
        let all = texts_of(&outs);

        // hairpin & dimer card
        assert!(all.iter().any(|t| t == "Hairpin & dimers"), "the card is shown: {:?}", all.iter().filter(|t| t.contains("Hairpin") || t.contains("dimer")).collect::<Vec<_>>());
        let hp_txt = primer_analysis::hairpin(&seq).map(|h| h.text()).unwrap_or_else(|| "none detected".to_string());
        assert!(all.iter().any(|t| t == &hp_txt), "hairpin result `{}`: {:?}", hp_txt, all.iter().filter(|t| t.contains("stem") || t.contains("none detected")).collect::<Vec<_>>());
        let sd_txt = primer_analysis::self_dimer(&seq).text();
        assert!(all.iter().any(|t| t == &sd_txt), "self-dimer result `{}`: {:?}", sd_txt, all.iter().filter(|t| t.contains("kcal")).collect::<Vec<_>>());
        let xd = primer_analysis::cross_dimer(&seq, &other.sequence);
        assert!(xd.strong(), "the reverse complement pairs over the full length: {:?}", xd);
        let xd_txt = format!("with {}: {}", other.name, xd.text());
        assert!(all.iter().any(|t| t == &xd_txt), "hetero-dimer with {} (`{}`): {:?}", other.name, xd_txt, all.iter().filter(|t| t.contains("with ")).collect::<Vec<_>>());

        // specificity on the template: the probe length, the verdict and the hit lines
        assert!(all.iter().any(|t| t == "Specificity"), "specificity block: {:?}", all.iter().filter(|t| t.contains("Specificity")).collect::<Vec<_>>());
        let bindings = model::compute_primer_bindings(&seq, &doc.seq, doc.is_circular());
        let probe = match bindings.first() {
            Some(b) => primer_analysis::annealed_part(&seq, seq.len().saturating_sub(b.annealed.len())),
            None => seq.as_str(),
        };
        let sp = primer_analysis::specificity(probe, &doc.seq, doc.is_circular());
        let probe_line = format!(
            "3' probe of {} nt, both strands, up to {} mismatches{}",
            sp.probe_len,
            primer_analysis::MAX_OFF_TARGET_MISMATCHES,
            if doc.is_circular() { " (circular)" } else { "" }
        );
        assert!(all.iter().any(|t| t == &probe_line), "probe line `{}`: {:?}", probe_line, all.iter().filter(|t| t.contains("probe")).collect::<Vec<_>>());
        if sp.unique() {
            assert!(all.iter().any(|t| t == "unique on this template"), "unique verdict");
        }
        for m in sp.near.iter().take(3) {
            let line = site_match_line(m, sp.probe_len, doc.len());
            assert!(all.iter().any(|t| t == &line), "near match line `{}`", line);
        }
        for m in sp.end_mismatch.iter().take(3) {
            let line = site_match_line(m, sp.probe_len, doc.len());
            assert!(all.iter().any(|t| t == &line), "3' mismatch line `{}`", line);
        }
    }

    #[test]
    fn primer_dialog_maps_a_3_prime_terminal_mismatch_to_the_template() {
        let ctx = test_ctx();
        let doc = sample_doc();
        // a 20-nt window of the template whose last base is changed: no exact binding, but the 3'
        // end still maps onto that window with a terminal mismatch (a mutagenesis primer)
        let n = doc.len();
        let mut found = None;
        for p in 0..n.saturating_sub(20) {
            let mut w: Vec<u8> = doc.seq[p..p + 20].to_vec();
            w[19] = match w[19].to_ascii_uppercase() {
                b'A' => b'C',
                b'C' => b'G',
                b'G' => b'T',
                _ => b'A',
            };
            let seq = String::from_utf8_lossy(&w).to_uppercase();
            if seq.bytes().any(|c| !b"ACGT".contains(&c)) {
                continue;
            }
            if !model::compute_primer_bindings(&seq, &doc.seq, doc.is_circular()).is_empty() {
                continue;
            }
            let sp = primer_analysis::specificity(&seq, &doc.seq, doc.is_circular());
            if sp.exact.is_empty() && sp.end_mismatch.iter().take(3).any(|m| m.pos == p && m.strand == 1) {
                found = Some((seq, sp));
                break;
            }
        }
        let (seq, sp) = found.expect("a window with a clean 3'-terminal mismatch site");
        let mut st = new_state(&seq);
        let mut actions: Vec<Action> = Vec::new();
        let outs = frames_scrolling(&ctx, &mut st, &doc, &mut actions);
        let all = texts_of(&outs);
        assert!(all.iter().any(|t| t == "No exact binding site on this template."), "no exact binding is reported: {:?}", all.iter().filter(|t| t.contains("binding")).collect::<Vec<_>>());
        assert!(all.iter().any(|t| t.starts_with("Its 3' end still maps with a mismatch")), "3' mismatch mapping hint: {:?}", all.iter().filter(|t| t.contains("maps")).collect::<Vec<_>>());
        assert!(all.iter().any(|t| t == "3' mismatch"), "a 3' mismatch row: {:?}", all.iter().filter(|t| t.contains("mismatch")).collect::<Vec<_>>());
        for m in sp.end_mismatch.iter().take(3) {
            let line = site_match_line(m, sp.probe_len, doc.len());
            assert!(all.iter().any(|t| t == &line), "3' mismatch line `{}`: {:?}", line, all.iter().filter(|t| t.contains("mismatch")).collect::<Vec<_>>());
        }
        assert!(all.iter().any(|t| t == "check sites"), "not marked unique: {:?}", all.iter().filter(|t| t.contains("unique") || t.contains("check")).collect::<Vec<_>>());
    }

    #[test]
    fn primer_dialog_shows_mutagenesis_mismatches_in_red() {
        let ctx = test_ctx();
        let doc = sample_doc();
        let orig = doc.primers[0].sequence.clone();
        let mut seq = orig.clone().into_bytes();
        seq[9] = match seq[9] {
            b'A' => b'C',
            b'C' => b'G',
            b'G' => b'T',
            _ => b'A',
        };
        let mutated = String::from_utf8(seq).unwrap();
        let b_ref = model::compute_primer_bindings(&orig, &doc.seq, doc.is_circular())[0].clone();

        // as a mutagenesis primer the whole stretch aligns and the changed base is shown in red
        let mut st = new_state(&mutated);
        st.mutagenesis = true;
        let mut actions: Vec<Action> = Vec::new();
        let outs = frames_scrolling(&ctx, &mut st, &doc, &mut actions);
        let all = texts_of(&outs);
        assert!(all.iter().any(|t| t == "Mutagenesis primer"), "the checkbox is shown");
        let bindings = model::compute_primer_bindings_ex(&mutated, &doc.seq, doc.is_circular(), true);
        let b = bindings.iter().find(|b| b.start == b_ref.start).expect("the target site");
        let info = format!("aligns {} nt · {} mismatch · Tm {:.1}°C", b.annealed.len(), b.mismatches.len(), b.tm);
        assert!(all.iter().any(|t| t == &info), "the binding row names the mismatch: {:?}", all.iter().filter(|t| t.contains("align")).collect::<Vec<_>>());
        let pos_line = format!("Mismatch at template position {} — red below.", b.mismatch_positions(doc.len())[0] + 1);
        assert!(all.iter().any(|t| t == &pos_line), "the template position is named: {:?}", all.iter().filter(|t| t.contains("Mismatch")).collect::<Vec<_>>());
        let changed = &mutated[9..10];
        assert!(all.iter().any(|t| t == changed), "the mismatched base is its own run in the sequence line: {:?}", all.iter().filter(|t| t.len() <= 24 && t.contains(changed)).collect::<Vec<_>>());
        assert!(outs.iter().any(|o| text_colored(&o.shapes, changed, theme::RED())), "the mismatched base is drawn in red");
        assert!(outs.iter().any(|o| text_colored(&o.shapes, &mutated[..9], theme::ACCENT_DARK())), "the aligned bases before the mismatch keep the accent colour");
        assert!(outs.iter().any(|o| text_colored(&o.shapes, &mutated[10..], theme::ACCENT_DARK())), "the aligned bases after the mismatch keep the accent colour");

        // without the flag the primer keeps a plain 5' tail and no red base
        let mut st2 = new_state(&mutated);
        let mut actions2: Vec<Action> = Vec::new();
        let outs2 = frames_scrolling(&ctx, &mut st2, &doc, &mut actions2);
        let all2 = texts_of(&outs2);
        assert!(!all2.iter().any(|t| t.starts_with("aligns ")), "no mismatched alignment without the flag: {:?}", all2.iter().filter(|t| t.contains("anneal")).collect::<Vec<_>>());
        assert!(all2.iter().any(|t| t.contains("5' tail 10 nt")), "a plain 5' tail of 10 nt: {:?}", all2.iter().filter(|t| t.contains("tail")).collect::<Vec<_>>());
        assert!(!outs2.iter().any(|o| text_colored(&o.shapes, changed, theme::RED())), "no red base without the flag");
    }

    #[test]
    fn primer_dialog_refuses_a_name_that_already_exists() {
        let ctx = test_ctx();
        let doc = sample_doc();
        let existing = doc.primers[0].name.clone();
        let mut st = new_state("ACGTACGTACGTACGTACGT");
        st.name = format!("  {}  ", existing.to_lowercase());
        let mut actions: Vec<Action> = Vec::new();
        let _ = frame(&ctx, &mut st, &doc, &mut actions);
        let out = frame(&ctx, &mut st, &doc, &mut actions);
        let all = texts(&out.shapes);
        let msg = tf("A primer named “{}” already exists in this document — choose another name.", &[existing.trim()]);
        assert!(all.iter().any(|t| t == &msg), "the live warning names the existing primer: {:?}", all.iter().filter(|t| t.contains("already exists")).collect::<Vec<_>>());

        // clicking Add Primer keeps the dialog open with the error and saves nothing
        let add = text_rect(&out.shapes, "Add Primer").expect("the Add Primer button");
        let out = click(&ctx, &mut st, &doc, &mut actions, add.center());
        assert!(!actions.iter().any(|a| matches!(a, Action::SavePrimer(_))), "no primer is saved");
        assert_eq!(st.error, msg);
        assert!(texts(&out.shapes).iter().any(|t| t.contains("already exists")), "the error stays visible");

        // a different name saves normally (editing the name clears the old error)
        st.name = "Brand new primer".into();
        st.error.clear();
        let _ = frame(&ctx, &mut st, &doc, &mut actions);
        let out = frame(&ctx, &mut st, &doc, &mut actions);
        assert!(texts(&out.shapes).iter().all(|t| !t.contains("already exists")), "the warning is gone for a free name");
        let add = text_rect(&out.shapes, "Add Primer").expect("the Add Primer button");
        let _ = click(&ctx, &mut st, &doc, &mut actions, add.center());
        assert!(
            actions.iter().any(|a| matches!(a, Action::SavePrimer(d) if d.name == "Brand new primer" && d.id.is_none())),
            "the free name is saved: {:?}",
            actions.len()
        );
    }

    #[test]
    fn primer_dialog_keeps_save_and_cancel_on_screen_when_the_form_is_long() {
        let ctx = test_ctx();
        let doc = sample_doc();
        // a primer that is the reverse complement of a saved primer: the hairpin & dimers card, a
        // binding row and the specificity rows make the form much taller than a small window
        let other = doc.primers[0].clone();
        let seq = sequtil::revcomp_str(&other.sequence);
        let mut st = new_state(&seq);
        let mut actions: Vec<Action> = Vec::new();
        let small = Vec2::new(900.0, 520.0);
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, small);
        let _ = frame_sized(&ctx, &mut st, &doc, &mut actions, small, Vec::new());
        let (out, open) = frame_sized(&ctx, &mut st, &doc, &mut actions, small, Vec::new());
        assert!(open, "the dialog is open");

        // the long diagnostics scroll inside a viewport that fits the window
        let viewport = text_clip(&out.shapes, "Hairpin & dimers").expect("the hairpin card is drawn");
        assert!(viewport.height() <= 330.0, "the form scrolls inside its viewport: {:?}", viewport);
        assert!(viewport.bottom() < screen.bottom());

        // Save and Cancel are pinned below the viewport: fully on screen without scrolling,
        // clipped only by the window (never by the scroll viewport)
        for label in ["Add Primer", "Cancel"] {
            let r = text_rect(&out.shapes, label).unwrap_or_else(|| panic!("{} is drawn", label));
            assert!(screen.contains_rect(r), "{} stays on screen without scrolling: {:?} in {:?}", label, r, screen);
            let clip = text_clip(&out.shapes, label).unwrap_or_else(|| panic!("{} is drawn", label));
            assert!(clip.bottom() >= r.bottom() && clip.contains_rect(r), "{} is not clipped by the form viewport: {:?} vs {:?}", label, r, clip);
            assert!(r.top() >= viewport.bottom() - 2.0, "{} sits below the scrolled form: {:?} vs {:?}", label, r, viewport);
        }

        // Cancel really exits from its pinned place
        let cancel_r = text_rect(&out.shapes, "Cancel").unwrap();
        let _ = frame_sized(&ctx, &mut st, &doc, &mut actions, small, vec![egui::Event::PointerMoved(cancel_r.center()), pointer(cancel_r.center(), true)]);
        let (_, open) = frame_sized(&ctx, &mut st, &doc, &mut actions, small, vec![pointer(cancel_r.center(), false)]);
        assert!(!open, "clicking Cancel closes the dialog");
    }

    #[test]
    fn a_tall_modal_stays_inside_the_window_and_scrolls_its_body() {
        let ctx = test_ctx();
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(1280.0, 800.0));
        let run = |events: Vec<egui::Event>| -> egui::FullOutput {
            ctx.run(
                egui::RawInput { screen_rect: Some(screen), events, ..Default::default() },
                |ctx| {
                    modal(ctx, "tall_modal_test", "Tall Dialog", 600.0, |ui| {
                        for i in 0..80 {
                            ui.label(format!("Row {:03} of the long body", i));
                        }
                        let _ = theme::primary_button(ui, "Bottom Action");
                    });
                },
            )
        };
        let _ = run(Vec::new());
        let out = run(Vec::new());

        // the title stays on screen instead of being pushed above the window
        let title = text_rect(&out.shapes, "Tall Dialog").expect("the title is drawn");
        assert!(screen.contains_rect(title), "title inside the window: {:?} in {:?}", title, screen);
        let first = text_rect(&out.shapes, "Row 000 of the long body").expect("the first row is drawn");
        assert!(screen.contains_rect(first), "first row inside the window: {:?}", first);

        // the bottom of the body is out of reach without scrolling
        match text_rect(&out.shapes, "Bottom Action") {
            Some(r) => assert!(!screen.contains_rect(r), "the bottom action is off screen before scrolling: {:?}", r),
            None => {}
        }

        // wheel over the dialog scrolls the body until the bottom action is on screen
        let center = screen.center();
        let mut reached: Option<egui::Rect> = None;
        for _ in 0..40 {
            let out = run(vec![
                egui::Event::PointerMoved(center),
                egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta: Vec2::new(0.0, -160.0), modifiers: egui::Modifiers::NONE },
            ]);
            if let Some(r) = text_rect(&out.shapes, "Bottom Action") {
                if screen.contains_rect(r) {
                    reached = Some(r);
                    break;
                }
            }
        }
        let r = reached.expect("scrolling the body brings the bottom action on screen");
        assert!(r.bottom() <= screen.bottom(), "bottom action fully on screen: {:?}", r);
        // the header never left the window while scrolling
        let title_now = text_rect(&run(Vec::new()).shapes, "Tall Dialog").expect("the title is still drawn");
        assert!(screen.contains_rect(title_now), "title stays on screen while the body scrolls: {:?}", title_now);
    }

    #[test]
    fn site_match_line_describes_strand_mismatches_and_wrapping() {
        let near = SiteMatch { pos: 34, strand: 1, mismatches: 1, anchor_mismatches: 0 };
        assert_eq!(site_match_line(&near, 10, 56), "35–44 · → forward · 1 mismatch");
        let end = SiteMatch { pos: 34, strand: 0, mismatches: 2, anchor_mismatches: 1 };
        assert_eq!(site_match_line(&end, 10, 56), "35–44 · ← reverse · 2 mismatches (1 in the 3' terminal 5 nt)");
        let wrap = SiteMatch { pos: 36, strand: 1, mismatches: 1, anchor_mismatches: 0 };
        assert_eq!(site_match_line(&wrap, 10, 40), "37–6↻ (wraps) · → forward · 1 mismatch");
    }
}
