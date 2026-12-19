//! Interactive 3D molecule viewer for folded RNA models.
//!
//! A small, command-driven viewer in the spirit of patinae (`zmactep/patinae`): drag to
//! rotate, scroll to zoom, double-click to reset, plus a command line
//! (`rotate x 30`, `zoom 1.2`, `style spheres`, `color element`, `spin on`, `reset`) so a
//! view can be reproduced exactly.

use genecraft::i18n::t as tr;
use super::dialogs::modal_icon;
use super::icons::Icon;
use super::theme;
use eframe::egui::{self, Align, Align2, Color32, FontId, Layout, Pos2, RichText, Sense, Stroke, Ui, Vec2};
use genecraft::rnafold::{self, FoldResult};
use genecraft::structure3d::{self, BondKind, Molecule};

pub const DEFAULT_YAW: f32 = 0.52;
pub const DEFAULT_PITCH: f32 = -0.32;
const DEFAULT_ROLL: f32 = 0.0;

/// How the model is drawn.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MolStyle {
    /// Backbone tube through the phosphate beads, coloured by base.
    Trace,
    /// Ball-and-stick.
    Stick,
    /// Space-filling spheres.
    Spheres,
}

impl MolStyle {
    pub fn label(self) -> &'static str {
        match self {
            MolStyle::Trace => "Trace",
            MolStyle::Stick => "Stick",
            MolStyle::Spheres => "Spheres",
        }
    }
}

/// How atoms and bonds are coloured.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MolColor {
    Base,
    Element,
}

impl MolColor {
    pub fn label(self) -> &'static str {
        match self {
            MolColor::Base => "Base",
            MolColor::Element => "Element",
        }
    }
}

#[derive(Debug)]
pub struct MolViewState {
    pub mol: Molecule,
    pub title: String,
    /// Folded sequence, upper-case RNA letters (T shown as U).
    pub seq: Vec<u8>,
    pub dot_bracket: String,
    pub pairs: usize,
    pub yaw: f32,
    pub pitch: f32,
    pub roll: f32,
    pub zoom: f32,
    pub style: MolStyle,
    pub color: MolColor,
    pub spin: bool,
    pub command: String,
    /// Command history / feedback: (ok, message), newest last.
    pub log: Vec<(bool, String)>,
    pub pdb: String,
}

impl MolViewState {
    /// Run the whole folding pipeline on a sequence: fold → build 3D model → cache PDB.
    pub fn from_sequence(name: &str, seq: &[u8]) -> Self {
        let fold = rnafold::fold(seq);
        Self::from_fold(name, seq, &fold)
    }

    /// Build the viewer from an existing fold result (step 2 of the pipeline: 3D model).
    pub fn from_fold(name: &str, seq: &[u8], fold: &FoldResult) -> Self {
        let title = format!("{} · RNA model", name);
        let mol = structure3d::build_molecule(&title, seq, fold);
        let pdb = mol.to_pdb();
        let folded: Vec<u8> = seq
            .iter()
            .take(fold.len)
            .map(|&b| match b.to_ascii_uppercase() {
                b'T' => b'U',
                c => c,
            })
            .collect();
        MolViewState {
            mol,
            title,
            seq: folded,
            dot_bracket: fold.dot_bracket_string(),
            pairs: fold.pair_count(),
            yaw: DEFAULT_YAW,
            pitch: DEFAULT_PITCH,
            roll: DEFAULT_ROLL,
            zoom: 1.0,
            style: MolStyle::Stick,
            color: MolColor::Base,
            spin: false,
            command: String::new(),
            log: Vec::new(),
            pdb,
        }
    }

    pub fn reset_view(&mut self) {
        self.yaw = DEFAULT_YAW;
        self.pitch = DEFAULT_PITCH;
        self.roll = DEFAULT_ROLL;
        self.zoom = 1.0;
    }

    /// Execute a viewer command and record the outcome in the log.
    pub fn run(&mut self, cmd: &str) {
        let res = self.exec_command(cmd);
        let ok = res.is_ok();
        let msg = match res {
            Ok(m) => m,
            Err(e) => e,
        };
        self.log.push((ok, msg));
        if self.log.len() > 20 {
            self.log.remove(0);
        }
    }

    /// Parse and apply one command line. See [`help_text`] for the language.
    pub fn exec_command(&mut self, cmd: &str) -> Result<String, String> {
        let t: Vec<&str> = cmd.split_whitespace().collect();
        let Some(&head) = t.first() else {
            return Err("Type 'help' for the list of commands".to_string());
        };
        match head.to_ascii_lowercase().as_str() {
            "help" | "?" => Ok(help_text()),
            "rotate" | "turn" => {
                if t.len() < 3 {
                    return Err("usage: rotate x|y|z <degrees>".to_string());
                }
                let axis = t[1].to_ascii_lowercase();
                let deg: f32 = t[2].parse().map_err(|_| format!("'{}' is not a number", t[2]))?;
                if !deg.is_finite() {
                    return Err("The angle must be a finite number".to_string());
                }
                let r = deg.to_radians();
                match axis.as_str() {
                    "x" => self.pitch += r,
                    "y" => self.yaw += r,
                    "z" => self.roll += r,
                    _ => return Err(format!("Unknown axis '{}' (use x, y or z)", t[1])),
                }
                Ok(format!("Rotated {} by {}°", axis, deg))
            }
            "zoom" => {
                let Some(arg) = t.get(1) else {
                    return Err("usage: zoom <factor> or zoom reset".to_string());
                };
                if arg.eq_ignore_ascii_case("reset") {
                    self.zoom = 1.0;
                    return Ok("Zoom reset to 1.00×".to_string());
                }
                let f: f32 = arg.parse().map_err(|_| format!("'{}' is not a number", arg))?;
                if !(f.is_finite() && f > 0.0) {
                    return Err("The zoom factor must be a positive number".to_string());
                }
                self.zoom = (self.zoom * f).clamp(0.3, 8.0);
                Ok(format!("Zoom {:.2}×", self.zoom))
            }
            "style" | "repr" | "representation" => match t.get(1).map(|s| s.to_ascii_lowercase()).as_deref() {
                Some("trace") | Some("tube") | Some("cartoon") => {
                    self.style = MolStyle::Trace;
                    Ok("Style: trace".to_string())
                }
                Some("stick") | Some("sticks") | Some("lines") => {
                    self.style = MolStyle::Stick;
                    Ok("Style: stick".to_string())
                }
                Some("spheres") | Some("sphere") | Some("balls") | Some("ball") | Some("cpk") => {
                    self.style = MolStyle::Spheres;
                    Ok("Style: spheres".to_string())
                }
                _ => Err("usage: style trace|stick|spheres".to_string()),
            },
            "color" | "colour" => match t.get(1).map(|s| s.to_ascii_lowercase()).as_deref() {
                Some("base") | Some("bases") | Some("residue") | Some("residues") => {
                    self.color = MolColor::Base;
                    Ok("Colour: base".to_string())
                }
                Some("element") | Some("elements") | Some("atom") | Some("atoms") => {
                    self.color = MolColor::Element;
                    Ok("Colour: element".to_string())
                }
                _ => Err("usage: color base|element".to_string()),
            },
            "spin" | "rock" | "movie" => match t.get(1).map(|s| s.to_ascii_lowercase()).as_deref() {
                Some("on") | Some("1") | Some("true") | Some("start") => {
                    self.spin = true;
                    Ok("Spin on".to_string())
                }
                Some("off") | Some("0") | Some("false") | Some("stop") => {
                    self.spin = false;
                    Ok("Spin off".to_string())
                }
                None => {
                    self.spin = !self.spin;
                    Ok(if self.spin { "Spin on".to_string() } else { "Spin off".to_string() })
                }
                _ => Err("usage: spin on|off".to_string()),
            },
            "reset" | "home" => {
                self.reset_view();
                self.spin = false;
                Ok("View reset".to_string())
            }
            other => Err(format!("Unknown command '{}' (try 'help')", other)),
        }
    }
}

pub fn help_text() -> String {
    "rotate x|y|z <deg> · zoom <factor>|reset · style trace|stick|spheres · color base|element · spin on|off · reset · help".to_string()
}

// ---------------------------------------------------------------------
// Geometry / colour helpers
// ---------------------------------------------------------------------

fn base_rgb(b: u8) -> Color32 {
    match b.to_ascii_uppercase() {
        b'A' => Color32::from_rgb(0x4a, 0xde, 0x80),
        b'U' | b'T' => Color32::from_rgb(0xf8, 0x71, 0x71),
        b'G' => Color32::from_rgb(0xfb, 0xbf, 0x24),
        b'C' => Color32::from_rgb(0x60, 0xa5, 0xfa),
        _ => Color32::from_rgb(0x94, 0xa3, 0xb8),
    }
}

fn elem_rgb(element: &str) -> Color32 {
    match element {
        "P" => Color32::from_rgb(0xf5, 0x9e, 0x0b),
        "C" => Color32::from_rgb(0x38, 0xbd, 0xf8),
        _ => Color32::from_rgb(0x94, 0xa3, 0xb8),
    }
}

fn with_alpha(c: Color32, a: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), (a.clamp(0.0, 1.0) * 255.0) as u8)
}

type Mat3 = [[f32; 3]; 3];

fn mul3(a: Mat3, b: Mat3) -> Mat3 {
    let mut r = [[0.0f32; 3]; 3];
    for i in 0..3 {
        for j in 0..3 {
            r[i][j] = a[i][0] * b[0][j] + a[i][1] * b[1][j] + a[i][2] * b[2][j];
        }
    }
    r
}

/// Rotation applied to model coordinates: roll around Z, then pitch around X, then yaw around Y.
pub fn rotation_matrix(yaw: f32, pitch: f32, roll: f32) -> Mat3 {
    let (sy, cy) = yaw.sin_cos();
    let (sp, cp) = pitch.sin_cos();
    let (sr, cr) = roll.sin_cos();
    let ry = [[cy, 0.0, sy], [0.0, 1.0, 0.0], [-sy, 0.0, cy]];
    let rx = [[1.0, 0.0, 0.0], [0.0, cp, -sp], [0.0, sp, cp]];
    let rz = [[cr, -sr, 0.0], [sr, cr, 0.0], [0.0, 0.0, 1.0]];
    mul3(rz, mul3(rx, ry))
}

enum Prim {
    Line { a: Pos2, b: Pos2, depth: f32, color: Color32, width: f32, dashed: bool },
    Ball { pos: Pos2, depth: f32, r: f32, color: Color32, alpha: f32 },
}

fn dashed_segment(p: &egui::Painter, a: Pos2, b: Pos2, width: f32, color: Color32, dash: f32) {
    let d = b - a;
    let len = d.length();
    if len < 0.5 {
        return;
    }
    let n = ((len / (dash * 2.0)).round() as usize).max(1);
    let dir = d / len;
    for i in 0..n {
        let t0 = (i as f32 * 2.0 * dash) / len;
        let t1 = ((i as f32 * 2.0 + 1.0) * dash / len).min(1.0);
        if t1 > t0 {
            p.line_segment([a + dir * (t0 * len), a + dir * (t1 * len)], Stroke::new(width, color));
        }
    }
}

/// Draw the interactive 3D canvas and handle drag / scroll / double-click interaction.
pub fn mol_canvas(ui: &mut Ui, st: &mut MolViewState, height: f32) -> egui::Response {
    let width = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, height), Sense::click_and_drag());

    // ---- interaction ----
    if resp.dragged() {
        let d = resp.drag_delta();
        st.yaw += d.x * 0.011;
        st.pitch += d.y * 0.011;
    }
    if resp.hovered() {
        let scroll = ui.input(|i| i.smooth_scroll_delta.y);
        if scroll.abs() > 0.0 {
            st.zoom = (st.zoom * (scroll * 0.0016).exp()).clamp(0.3, 8.0);
        }
    }
    if resp.double_clicked() {
        st.reset_view();
    }
    if st.spin {
        let dt = ui.input(|i| i.stable_dt).min(0.1);
        st.yaw += dt * 0.7;
        ui.ctx().request_repaint();
    }
    if resp.hovered() {
        ui.ctx().set_cursor_icon(if resp.dragged() { egui::CursorIcon::Grabbing } else { egui::CursorIcon::Grab });
    }

    // ---- painting ----
    let p = ui.painter_at(rect);
    p.rect_filled(rect, 10.0, Color32::from_rgb(0x0c, 0x13, 0x26));
    // subtle vignette: a slightly lighter panel behind the molecule (flat, no gradients needed)
    let inner = rect.shrink(1.0);
    p.rect_stroke(inner, 9.0, Stroke::new(18.0, Color32::from_rgba_unmultiplied(0x1e, 0x32, 0x5e, 42)), egui::StrokeKind::Inside);

    let (centre, radius) = st.mol.center_and_radius();
    let m = rotation_matrix(st.yaw, st.pitch, st.roll);
    let focal = radius * 3.4;
    let scale = (rect.height() * 0.44) / radius * st.zoom;
    let cx = rect.center().x;
    let cy = rect.center().y + 2.0;
    let project = |pos: [f32; 3]| -> (Pos2, f32, f32) {
        let q = [pos[0] - centre[0], pos[1] - centre[1], pos[2] - centre[2]];
        let r = [
            m[0][0] * q[0] + m[0][1] * q[1] + m[0][2] * q[2],
            m[1][0] * q[0] + m[1][1] * q[1] + m[1][2] * q[2],
            m[2][0] * q[0] + m[2][1] * q[1] + m[2][2] * q[2],
        ];
        let k = (focal / (focal - r[2]).max(focal * 0.25)).clamp(0.5, 2.0);
        (Pos2::new(cx + r[0] * k * scale, cy - r[1] * k * scale), r[2], k)
    };
    let depth_alpha = |z: f32| -> f32 { (1.0 + 0.42 * (z / radius).clamp(-1.0, 1.0)).clamp(0.3, 1.0) };

    // colours
    let residue_color = |res_name: &str, element: &str| -> Color32 {
        match st.color {
            MolColor::Base => base_rgb(res_name.as_bytes().first().copied().unwrap_or(b'N')),
            MolColor::Element => elem_rgb(element),
        }
    };

    let atoms = &st.mol.atoms;
    let mut prims: Vec<Prim> = Vec::new();
    let (ball_p, ball_c1) = match st.style {
        MolStyle::Trace => (1.9, 0.0),
        MolStyle::Stick => (2.3, 1.8),
        MolStyle::Spheres => (4.7, 3.8),
    };
    let sphere_boost = if st.style == MolStyle::Spheres { 0.7 + 0.3 * st.zoom.min(2.0) } else { 1.0 };

    for b in &st.mol.bonds {
        let (Some(a), Some(c)) = (atoms.get(b.a), atoms.get(b.b)) else { continue };
        let (pa, za, ka) = project(a.pos);
        let (pb, zb, kb) = project(c.pos);
        let z = (za + zb) * 0.5;
        let al = depth_alpha(z);
        let (width, dashed, color) = match (st.style, b.kind) {
            (MolStyle::Trace, BondKind::Backbone) => (4.4, false, residue_color(&a.res_name, &a.element)),
            (MolStyle::Trace, BondKind::Pair) => (1.0, true, Color32::from_rgb(0xcb, 0xd5, 0xe1)),
            (MolStyle::Trace, BondKind::Base) => continue,
            (MolStyle::Stick, BondKind::Backbone) => (3.0, false, residue_color(&a.res_name, &a.element)),
            (MolStyle::Stick, BondKind::Base) => (2.6, false, residue_color(&a.res_name, &a.element)),
            (MolStyle::Stick, BondKind::Pair) => (1.3, true, Color32::from_rgb(0xe2, 0xe8, 0xf0)),
            (MolStyle::Spheres, BondKind::Pair) => (1.0, true, Color32::from_rgb(0xcb, 0xd5, 0xe1)),
            (MolStyle::Spheres, _) => (1.6, false, residue_color(&a.res_name, &a.element)),
        };
        let w = width * if b.kind == BondKind::Pair { 1.0 } else { 0.5 * (ka + kb) };
        let alpha = if st.style == MolStyle::Trace && b.kind == BondKind::Backbone { 0.55 + 0.45 * al } else { al };
        prims.push(Prim::Line { a: pa, b: pb, depth: z, color: with_alpha(color, alpha), width: w, dashed });
    }
    for a in atoms {
        let is_p = a.name == "P";
        let base_r = if is_p { ball_p } else { ball_c1 };
        if base_r <= 0.0 {
            continue;
        }
        let (pos, z, k) = project(a.pos);
        let r = base_r * k * sphere_boost;
        let col = residue_color(&a.res_name, &a.element);
        let _ = is_p;
        prims.push(Prim::Ball { pos, depth: z, r, color: col, alpha: depth_alpha(z) });
    }
    prims.sort_by(|a, b| {
        let za = match a {
            Prim::Line { depth, .. } => *depth,
            Prim::Ball { depth, .. } => *depth,
        };
        let zb = match b {
            Prim::Line { depth, .. } => *depth,
            Prim::Ball { depth, .. } => *depth,
        };
        za.partial_cmp(&zb).unwrap_or(std::cmp::Ordering::Equal)
    });
    for prim in &prims {
        match prim {
            Prim::Line { a, b, color, width, dashed, .. } => {
                if *dashed {
                    dashed_segment(&p, *a, *b, *width, *color, 3.2);
                } else {
                    p.line_segment([*a, *b], Stroke::new(*width, *color));
                }
            }
            Prim::Ball { pos, r, color, alpha, .. } => {
                p.circle_filled(*pos, *r, with_alpha(*color, *alpha));
                // specular highlight for a glossy ball look
                if st.style == MolStyle::Spheres {
                    p.circle_filled(
                        *pos + Vec2::new(-*r * 0.3, -*r * 0.32),
                        *r * 0.36,
                        Color32::from_rgba_unmultiplied(255, 255, 255, (70.0 * alpha) as u8),
                    );
                } else {
                    p.circle_filled(
                        *pos + Vec2::new(-*r * 0.28, -*r * 0.28),
                        (*r * 0.4).max(0.5),
                        Color32::from_rgba_unmultiplied(255, 255, 255, (48.0 * alpha) as u8),
                    );
                }
            }
        }
    }

    // ---- overlays ----
    let ink = Color32::from_rgba_unmultiplied(0xe8, 0xee, 0xf8, 235);
    let dim = Color32::from_rgba_unmultiplied(0x9a, 0xaa, 0xc4, 200);
    p.text(rect.left_top() + Vec2::new(14.0, 11.0), Align2::LEFT_TOP, &st.title, FontId::proportional(12.5), ink);
    p.text(
        rect.left_top() + Vec2::new(14.0, 28.0),
        Align2::LEFT_TOP,
        format!(
            "{} nt · {} atoms · {} bonds · {} base pairs",
            st.seq.len(),
            st.mol.atoms.len(),
            st.mol.bonds.len(),
            st.pairs
        ),
        FontId::proportional(10.5),
        dim,
    );
    let style_name = format!("{} · {} · {:.2}×", st.style.label(), st.color.label(), st.zoom);
    p.text(rect.right_top() + Vec2::new(-14.0, 11.0), Align2::RIGHT_TOP, style_name, FontId::monospace(10.5), dim);
    p.text(
        rect.left_bottom() + Vec2::new(14.0, -10.0),
        Align2::LEFT_BOTTOM,
        "drag to rotate · scroll to zoom · double-click to reset",
        FontId::proportional(10.0),
        Color32::from_rgba_unmultiplied(0x80, 0x92, 0xb0, 170),
    );
    // legend: four base colours bottom-right
    if st.color == MolColor::Base {
        let mut x = rect.right() - 14.0;
        for (label, b) in [("C", b'C'), ("G", b'G'), ("U", b'U'), ("A", b'A')] {
            let t = p.layout_no_wrap(label.to_string(), FontId::monospace(10.0), dim);
            let w = t.size().x;
            x -= w;
            p.galley(Pos2::new(x, rect.bottom() - 24.0), t, dim);
            x -= 12.0;
            p.circle_filled(Pos2::new(x + 4.0, rect.bottom() - 19.0), 3.6, base_rgb(b));
            x -= 8.0;
        }
    }

    // rounded border on top
    p.rect_stroke(rect, 10.0, Stroke::new(1.0, Color32::from_rgba_unmultiplied(0x3b, 0x4c, 0x6e, 150)), egui::StrokeKind::Inside);
    resp
}

fn chip(ui: &mut Ui, active: bool, text: &str) -> egui::Response {
    let (fill, stroke, fg) = if active {
        (theme::ACCENT_SOFT(), theme::ACCENT(), theme::ACCENT_DARK())
    } else {
        (theme::BG_SOFT(), theme::BORDER(), theme::TEXT_MUTED())
    };
    let btn = egui::Button::new(RichText::new(text).font(if active { theme::bold(11.5) } else { FontId::proportional(11.5) }).color(fg))
        .fill(fill)
        .stroke(Stroke::new(1.0, stroke))
        .corner_radius(5);
    ui.add(btn)
}

/// The modal "Molecule Viewer" dialog: pipeline strip, 3D canvas, style controls, command line.
pub fn mol_dialog(ctx: &egui::Context, st: &mut MolViewState) -> (bool, Option<String>) {
    let mut close = false;
    let mut copy_pdb = false;
    let (_, xclosed) = modal_icon(ctx, "mol_dialog", Some(Icon::Molecule), tr("Molecule Viewer"), 840.0, |ui| {
        ui.horizontal(|ui| {
            ui.label(RichText::new(&st.title).font(theme::bold(12.5)).color(theme::TEXT()));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                theme::badge(ui, &format!("{} bonds", st.mol.bonds.len()), theme::lit(0xea, 0xef, 0xf5), theme::lit(0x3d, 0x4a, 0x5c));
                ui.add_space(4.0);
                theme::badge(ui, &format!("{} atoms", st.mol.atoms.len()), theme::ACCENT_SOFT(), theme::ACCENT_DARK());
                ui.add_space(4.0);
                theme::badge(ui, &format!("{} nt folded", st.seq.len()), theme::GREEN_SOFT(), theme::GREEN());
            });
        });
        ui.add_space(6.0);
        // the folding pipeline, as three connected steps
        ui.horizontal(|ui| {
            theme::badge(ui, "1 · Fold", theme::GREEN_SOFT(), theme::GREEN());
            ui.label(RichText::new("→").size(12.0).color(theme::TEXT_FAINT()));
            theme::badge(ui, &format!("2 · Build 3D ({} pairs)", st.pairs), theme::ACCENT_SOFT(), theme::ACCENT_DARK());
            ui.label(RichText::new("→").size(12.0).color(theme::TEXT_FAINT()));
            theme::badge(ui, "3 · View / export PDB", theme::lit(0xea, 0xef, 0xf5), theme::lit(0x3d, 0x4a, 0x5c));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(RichText::new("coarse-grained, 2 beads per nucleotide").size(10.5).color(theme::TEXT_FAINT()));
            });
        });
        ui.add_space(8.0);
        mol_canvas(ui, st, 330.0);
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new("Style").size(11.5).color(theme::TEXT_MUTED()));
            for s in [MolStyle::Trace, MolStyle::Stick, MolStyle::Spheres] {
                if chip(ui, st.style == s, s.label()).clicked() {
                    st.style = s;
                }
            }
            ui.add_space(10.0);
            ui.label(RichText::new("Colour").size(11.5).color(theme::TEXT_MUTED()));
            for c in [MolColor::Base, MolColor::Element] {
                if chip(ui, st.color == c, c.label()).clicked() {
                    st.color = c;
                }
            }
            ui.add_space(10.0);
            if ui.checkbox(&mut st.spin, RichText::new("Spin").size(12.0)).changed() && st.spin {
                st.log.push((true, "Spin on".to_string()));
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if theme::soft_button(ui, "Reset view").clicked() {
                    st.reset_view();
                }
            });
        });
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new("›").font(theme::mono_bold(14.0)).color(theme::ACCENT()));
            let edit = egui::TextEdit::singleline(&mut st.command)
                .hint_text(RichText::new(format!("command — {}", help_text())).color(theme::TEXT_FAINT()))
                .desired_width(ui.available_width())
                .font(theme::mono(12.0))
                .margin(egui::Margin::symmetric(7, 4));
            let r = ui.add(edit);
            if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                let cmd = st.command.trim().to_string();
                if !cmd.is_empty() {
                    st.run(&cmd);
                    st.command.clear();
                }
                r.request_focus();
            }
        });
        ui.add_space(3.0);
        match st.log.last() {
            Some((true, msg)) => ui.label(RichText::new(format!("✓ {}", msg)).size(11.0).color(theme::TEXT_MUTED())),
            Some((false, msg)) => ui.label(RichText::new(format!("✕ {}", msg)).size(11.0).color(theme::RED())),
            None => ui.label(RichText::new("Try: rotate y 45 · style spheres · color element · spin on").size(11.0).color(theme::TEXT_FAINT())),
        };
        ui.add_space(6.0);
        let fw = ui.available_width();
        ui.allocate_ui_with_layout(Vec2::new(fw, 30.0), Layout::right_to_left(Align::Center), |ui| {
            if theme::primary_button(ui, tr("Close")).clicked() {
                close = true;
            }
            ui.add_space(6.0);
            if theme::soft_button(ui, "Copy PDB").on_hover_text("Copy the PDB text of this model to the clipboard").clicked() {
                copy_pdb = true;
            }
        });
    });
    let copied = if copy_pdb {
        ctx.copy_text(st.pdb.clone());
        Some(format!("Copied PDB ({} atoms)", st.mol.atoms.len()))
    } else {
        None
    };
    (!(close || xclosed), copied)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state() -> MolViewState {
        MolViewState::from_sequence("test", b"GGGGAAAACCCC")
    }

    #[test]
    fn pipeline_builds_viewer_state_from_sequence() {
        let st = state();
        assert_eq!(st.seq, b"GGGGAAAACCCC");
        assert_eq!(st.dot_bracket, "((((....))))");
        assert_eq!(st.pairs, 4);
        assert_eq!(st.mol.atoms.len(), 24);
        assert!(st.pdb.contains("ATOM  "));
        assert!(st.pdb.contains("REMARK 950 PAIR"));
        assert_eq!(st.style, MolStyle::Stick);
        assert_eq!(st.zoom, 1.0);
    }

    #[test]
    fn commands_change_the_view_and_report_errors() {
        let mut st = state();
        let yaw0 = st.yaw;
        assert!(st.exec_command("rotate y 90").unwrap().contains("y"));
        assert!((st.yaw - (yaw0 + std::f32::consts::FRAC_PI_2)).abs() < 1e-4);
        let pitch0 = st.pitch;
        st.exec_command("rotate x -45").unwrap();
        assert!((st.pitch - (pitch0 - std::f32::consts::FRAC_PI_4)).abs() < 1e-4);
        let roll0 = st.roll;
        st.exec_command("turn z 30").unwrap();
        assert!(st.roll > roll0);
        st.exec_command("zoom 2").unwrap();
        assert!((st.zoom - 2.0).abs() < 1e-5);
        st.exec_command("zoom 100").unwrap();
        assert_eq!(st.zoom, 8.0);
        st.exec_command("zoom reset").unwrap();
        assert_eq!(st.zoom, 1.0);
        st.exec_command("style spheres").unwrap();
        assert_eq!(st.style, MolStyle::Spheres);
        st.exec_command("repr trace").unwrap();
        assert_eq!(st.style, MolStyle::Trace);
        st.exec_command("colour element").unwrap();
        assert_eq!(st.color, MolColor::Element);
        st.exec_command("spin on").unwrap();
        assert!(st.spin);
        st.exec_command("spin").unwrap();
        assert!(!st.spin);
        st.exec_command("reset").unwrap();
        assert_eq!((st.yaw, st.pitch, st.roll, st.zoom), (DEFAULT_YAW, DEFAULT_PITCH, DEFAULT_ROLL, 1.0));
        assert!(st.exec_command("help").unwrap().contains("rotate"));
        // errors do not change state
        assert!(st.exec_command("").is_err());
        assert!(st.exec_command("rotate w 10").is_err());
        assert!(st.exec_command("rotate x banana").is_err());
        assert!(st.exec_command("zoom -3").is_err());
        assert!(st.exec_command("style ribbon").is_err());
        assert!(st.exec_command("frobnicate").is_err());
        let (yaw, zoom) = (st.yaw, st.zoom);
        st.run("nope");
        assert_eq!(st.log.last().map(|(ok, _)| *ok), Some(false));
        assert_eq!((st.yaw, st.zoom), (yaw, zoom));
        st.run("rotate y 10");
        assert_eq!(st.log.last().map(|(ok, _)| *ok), Some(true));
        assert_eq!(st.log.len(), 2);
    }

    #[test]
    fn rotation_matrix_is_orthonormal_and_deterministic() {
        let m = rotation_matrix(0.5, -0.3, 0.2);
        for i in 0..3 {
            let row = [m[i][0], m[i][1], m[i][2]];
            let len = (row[0] * row[0] + row[1] * row[1] + row[2] * row[2]).sqrt();
            assert!((len - 1.0).abs() < 1e-4);
        }
        // yaw by 90° maps +x onto -z
        let r = rotation_matrix(std::f32::consts::FRAC_PI_2, 0.0, 0.0);
        // yaw by 90° turns +x towards the viewer (+z) and brings +z to -x
        assert!(r[0][0].abs() < 1e-5 && (r[0][2] - 1.0).abs() < 1e-5);
        assert!((r[2][0] + 1.0).abs() < 1e-5 && r[2][2].abs() < 1e-5);
    }

    #[test]
    fn base_colours_are_distinct() {
        let cols = [base_rgb(b'A'), base_rgb(b'U'), base_rgb(b'G'), base_rgb(b'C')];
        for i in 0..4 {
            for j in i + 1..4 {
                assert_ne!(cols[i], cols[j]);
            }
        }
        assert_eq!(base_rgb(b'T'), base_rgb(b'U'));
    }
}
