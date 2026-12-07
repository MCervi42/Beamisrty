// SPDX-License-Identifier: GPL-3.0-or-later
//! The Make window: generators for boxes, gears, hinges, shapes, QR codes,
//! barcodes and serial numbers, and test pieces for kerf, fit and scale.
//! Each shows a live preview and adds its result to the design.

use egui::{pos2, vec2, Color32, DragValue, RichText, Sense, Stroke, Ui};
use kurbo::{Affine, BezPath, Point, Shape as _};
use openlaser_core::make::{self, BoxParams, GearParams, HingeParams, Parts, QrLevel, Role};
use openlaser_core::{LayerMode, Operation, PALETTE};

use crate::app::{App, Phase};
use crate::i18n::{tf, tr};
use crate::theme;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Box,
    Gear,
    Hinge,
    Shape,
    Qr,
    Barcode,
    Serials,
    Kerf,
    Fit,
    Ruler,
}

impl Kind {
    const GROUPS: [(&'static str, &'static [Kind]); 3] = [
        ("Make", &[Kind::Box, Kind::Gear, Kind::Hinge, Kind::Shape]),
        ("Mark", &[Kind::Qr, Kind::Barcode, Kind::Serials]),
        ("Test pieces", &[Kind::Kerf, Kind::Fit, Kind::Ruler]),
    ];

    fn label(self) -> &'static str {
        match self {
            Kind::Box => "Finger-joint box",
            Kind::Gear => "Gear",
            Kind::Hinge => "Living hinge",
            Kind::Shape => "Shapes",
            Kind::Qr => "QR code",
            Kind::Barcode => "Barcode",
            Kind::Serials => "Serial numbers",
            Kind::Kerf => "Kerf test",
            Kind::Fit => "Press-fit comb",
            Kind::Ruler => "Scale ruler",
        }
    }

    fn help(self) -> &'static str {
        match self {
            Kind::Box => "A box with interlocking fingers, laid out flat. Set the kerf (from the kerf test) so the joints are snug.",
            Kind::Gear => "An involute spur gear. Gears that mesh need the same module; their centres sit the sum of their pitch radii apart.",
            Kind::Hinge => "Staggered cuts that let plywood or acrylic bend. Closer lines bend tighter but are weaker.",
            Kind::Shape => "Rounded rectangles, polygons and stars.",
            Kind::Qr => "Engraved as a fill. Keep modules at least 0.5 mm, and test-scan before cutting many.",
            Kind::Barcode => "Code 128, any plain text or number. Bars are engraved; the frame shows the quiet zone.",
            Kind::Serials => "Numbered labels in a grid: tags, keyrings, batches.",
            Kind::Kerf => "Cut the strip, push the pieces together and measure them. OpenLaser works out the kerf.",
            Kind::Fit => "Slots of rising width. Push a scrap of the material into each: the snug one is the joint width to aim for.",
            Kind::Ruler => "Check the machine's scale and backlash: measure the square with calipers, and check the circle is round.",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShapeKind {
    Rounded,
    Polygon,
    Star,
}

pub struct MakeDialog {
    pub kind: Kind,
    pub box_p: BoxParams,
    pub box_kerf: f64,
    pub gear: GearParams,
    pub hinge: HingeParams,
    pub shape: ShapeKind,
    pub sides: u32,
    pub size: f64,
    pub inner: f64,
    pub height: f64,
    pub radius: f64,
    pub qr_text: String,
    pub qr_size: f64,
    pub qr_level: QrLevel,
    pub qr_quiet: u32,
    pub qr_invert: bool,
    pub bc_text: String,
    pub bc_module: f64,
    pub bc_height: f64,
    pub bc_human: bool,
    pub prefix: String,
    pub start: u32,
    pub count: u32,
    pub digits: u32,
    pub suffix: String,
    pub text_h: f64,
    pub cols: u32,
    pub pitch_x: f64,
    pub pitch_y: f64,
    pub own_font: bool,
    pub kerf_n: u32,
    pub kerf_piece: f64,
    pub kerf_measured: f64,
    pub fit_from: f64,
    pub fit_to: f64,
    pub fit_step: f64,
    pub ruler: f64,
}

impl MakeDialog {
    pub fn new(kind: Kind, thickness: f64) -> Self {
        let t = if thickness > 0.0 { thickness } else { 3.0 };
        Self {
            kind,
            box_p: BoxParams {
                thickness: t,
                finger: (t * 3.0).max(6.0),
                ..Default::default()
            },
            box_kerf: 0.1,
            gear: GearParams::default(),
            hinge: HingeParams::default(),
            shape: ShapeKind::Rounded,
            sides: 6,
            size: 40.0,
            inner: 16.0,
            height: 25.0,
            radius: 5.0,
            qr_text: "https://".into(),
            qr_size: 30.0,
            qr_level: QrLevel::Medium,
            qr_quiet: 2,
            qr_invert: false,
            bc_text: "OL-0001".into(),
            bc_module: 0.3,
            bc_height: 12.0,
            bc_human: true,
            prefix: "No. ".into(),
            start: 1,
            count: 12,
            digits: 3,
            suffix: String::new(),
            text_h: 5.0,
            cols: 4,
            pitch_x: 35.0,
            pitch_y: 12.0,
            own_font: false,
            kerf_n: 10,
            kerf_piece: 5.0,
            kerf_measured: 0.0,
            fit_from: (t - 0.3).max(0.1),
            fit_to: t + 0.2,
            fit_step: 0.05,
            ruler: 100.0,
        }
    }

    fn serial(&self, i: u32) -> String {
        format!(
            "{}{:0w$}{}",
            self.prefix,
            self.start + i,
            self.suffix,
            w = self.digits as usize
        )
    }

    /// What the current generator makes (serial numbers excepted: text).
    fn parts(&self) -> Option<Parts> {
        Some(match self.kind {
            Kind::Box => make::finger_box(&self.box_p),
            Kind::Gear => make::gear(&self.gear),
            Kind::Hinge => make::living_hinge(&self.hinge),
            Kind::Shape => vec![(
                Role::Cut,
                match self.shape {
                    ShapeKind::Rounded => make::rounded_rect(self.size, self.height, self.radius),
                    ShapeKind::Polygon => make::polygon(self.sides, self.size / 2.0),
                    ShapeKind::Star => make::star(self.sides, self.size / 2.0, self.inner / 2.0),
                },
            )],
            Kind::Qr => make::qr_code(
                &self.qr_text,
                self.qr_size,
                self.qr_level,
                self.qr_quiet,
                self.qr_invert,
            )?,
            Kind::Barcode => {
                make::barcode(&self.bc_text, self.bc_module, self.bc_height, self.bc_human)?
            }
            Kind::Serials => {
                let mut p = BezPath::new();
                for i in 0..self.count.min(500) {
                    let (c, r) = (i % self.cols.max(1), i / self.cols.max(1));
                    let at = Point::new(c as f64 * self.pitch_x, -(r as f64) * self.pitch_y);
                    p.extend(
                        openlaser_core::font::text_path(&self.serial(i), at, self.text_h)
                            .elements()
                            .iter()
                            .copied(),
                    );
                }
                vec![(Role::Score, p)]
            }
            Kind::Kerf => make::kerf_test(self.kerf_n, self.kerf_piece, 20.0),
            Kind::Fit => make::fit_comb(self.fit_from, self.fit_to, self.fit_step, 10.0),
            Kind::Ruler => make::scale_ruler(self.ruler),
        })
    }
}

fn num(
    ui: &mut Ui,
    label: &str,
    v: &mut f64,
    range: std::ops::RangeInclusive<f64>,
    speed: f64,
    suffix: &str,
) {
    let l = ui.label(label);
    ui.add(DragValue::new(v).range(range).speed(speed).suffix(suffix))
        .labelled_by(l.id);
    ui.end_row();
}

fn int(ui: &mut Ui, label: &str, v: &mut u32, range: std::ops::RangeInclusive<u32>) {
    let l = ui.label(label);
    ui.add(DragValue::new(v).range(range)).labelled_by(l.id);
    ui.end_row();
}

fn text(ui: &mut Ui, label: &str, v: &mut String) {
    let l = ui.label(label);
    ui.add(egui::TextEdit::singleline(v).desired_width(200.0))
        .labelled_by(l.id);
    ui.end_row();
}

fn form(d: &mut MakeDialog, ui: &mut Ui) {
    egui::Grid::new("make-form")
        .num_columns(2)
        .spacing(vec2(12.0, 7.0))
        .show(ui, |ui| match d.kind {
            Kind::Box => {
                let b = &mut d.box_p;
                num(ui, tr("Width"), &mut b.width, 10.0..=1000.0, 0.5, " mm");
                num(ui, tr("Depth"), &mut b.depth, 10.0..=1000.0, 0.5, " mm");
                num(ui, tr("Height"), &mut b.height, 5.0..=1000.0, 0.5, " mm");
                ui.label(tr("Sizes are"));
                ui.horizontal(|ui| {
                    ui.selectable_value(&mut b.inside, true, tr("Inside"));
                    ui.selectable_value(&mut b.inside, false, tr("Outside"));
                });
                ui.end_row();
                num(
                    ui,
                    tr("Material thickness"),
                    &mut b.thickness,
                    0.5..=20.0,
                    0.05,
                    " mm",
                );
                num(
                    ui,
                    tr("Finger width"),
                    &mut b.finger,
                    2.0..=100.0,
                    0.5,
                    " mm",
                );
                num(ui, tr("Kerf"), &mut d.box_kerf, 0.0..=1.0, 0.005, " mm");
                ui.label("");
                ui.checkbox(&mut b.lid, tr("Lid"));
                ui.end_row();
                ui.label("");
                ui.checkbox(&mut b.labels, tr("Score panel names"));
                ui.end_row();
            }
            Kind::Gear => {
                let g = &mut d.gear;
                int(ui, tr("Teeth"), &mut g.teeth, 6..=300);
                num(ui, tr("Module"), &mut g.module, 0.3..=20.0, 0.05, " mm");
                num(
                    ui,
                    tr("Pressure angle"),
                    &mut g.pressure_deg,
                    14.5..=30.0,
                    0.5,
                    "°",
                );
                num(ui, tr("Bore"), &mut g.bore, 0.0..=500.0, 0.1, " mm");
                num(ui, tr("Backlash"), &mut g.backlash, 0.0..=1.0, 0.01, " mm");
                ui.label(tr("Size"));
                ui.label(tf(
                    "Pitch Ø {} mm, outside Ø {} mm",
                    &[
                        &format!("{:.1}", g.module * g.teeth as f64),
                        &format!("{:.1}", g.module * (g.teeth as f64 + 2.0)),
                    ],
                ));
                ui.end_row();
            }
            Kind::Hinge => {
                let h = &mut d.hinge;
                num(ui, tr("Width"), &mut h.width, 5.0..=1000.0, 0.5, " mm");
                num(ui, tr("Height"), &mut h.height, 5.0..=1000.0, 0.5, " mm");
                num(
                    ui,
                    tr("Line spacing"),
                    &mut h.spacing,
                    0.5..=10.0,
                    0.05,
                    " mm",
                );
                num(ui, tr("Cut length"), &mut h.cut, 2.0..=200.0, 0.5, " mm");
                num(ui, tr("Bridge"), &mut h.bridge, 0.5..=20.0, 0.1, " mm");
                ui.label("");
                ui.checkbox(&mut h.frame, tr("Score the hinge area"));
                ui.end_row();
            }
            Kind::Shape => {
                ui.label(tr("Shape"));
                ui.horizontal(|ui| {
                    ui.selectable_value(&mut d.shape, ShapeKind::Rounded, tr("Rounded rectangle"));
                    ui.selectable_value(&mut d.shape, ShapeKind::Polygon, tr("Polygon"));
                    ui.selectable_value(&mut d.shape, ShapeKind::Star, tr("Star"));
                });
                ui.end_row();
                match d.shape {
                    ShapeKind::Rounded => {
                        num(ui, tr("Width"), &mut d.size, 1.0..=2000.0, 0.5, " mm");
                        num(ui, tr("Height"), &mut d.height, 1.0..=2000.0, 0.5, " mm");
                        num(
                            ui,
                            tr("Corner radius"),
                            &mut d.radius,
                            0.0..=1000.0,
                            0.1,
                            " mm",
                        );
                    }
                    ShapeKind::Polygon => {
                        int(ui, tr("Sides"), &mut d.sides, 3..=64);
                        num(ui, tr("Diameter"), &mut d.size, 1.0..=2000.0, 0.5, " mm");
                    }
                    ShapeKind::Star => {
                        int(ui, tr("Points"), &mut d.sides, 3..=64);
                        num(
                            ui,
                            tr("Outer diameter"),
                            &mut d.size,
                            1.0..=2000.0,
                            0.5,
                            " mm",
                        );
                        num(
                            ui,
                            tr("Inner diameter"),
                            &mut d.inner,
                            0.5..=2000.0,
                            0.5,
                            " mm",
                        );
                    }
                }
            }
            Kind::Qr => {
                text(ui, tr("Text or link"), &mut d.qr_text);
                num(ui, tr("Size"), &mut d.qr_size, 5.0..=500.0, 0.5, " mm");
                ui.label(tr("Error correction"));
                ui.horizontal(|ui| {
                    for (l, v) in [
                        ("L", QrLevel::Low),
                        ("M", QrLevel::Medium),
                        ("Q", QrLevel::Quartile),
                        ("H", QrLevel::High),
                    ] {
                        ui.selectable_value(&mut d.qr_level, v, l).on_hover_text(tr(
                            "Higher survives more damage but needs more modules",
                        ));
                    }
                });
                ui.end_row();
                int(ui, tr("Quiet zone"), &mut d.qr_quiet, 0..=8);
                ui.label("");
                ui.checkbox(
                    &mut d.qr_invert,
                    tr("Engrave the light squares (dark materials)"),
                );
                ui.end_row();
            }
            Kind::Barcode => {
                text(ui, tr("Text"), &mut d.bc_text);
                num(
                    ui,
                    tr("Narrowest bar"),
                    &mut d.bc_module,
                    0.1..=2.0,
                    0.01,
                    " mm",
                );
                num(ui, tr("Height"), &mut d.bc_height, 3.0..=200.0, 0.5, " mm");
                ui.label("");
                ui.checkbox(&mut d.bc_human, tr("Text under the bars"));
                ui.end_row();
            }
            Kind::Serials => {
                text(ui, tr("Before the number"), &mut d.prefix);
                int(ui, tr("First number"), &mut d.start, 0..=999_999);
                int(ui, tr("How many"), &mut d.count, 1..=500);
                int(ui, tr("Digits"), &mut d.digits, 1..=8);
                text(ui, tr("After the number"), &mut d.suffix);
                num(
                    ui,
                    tr("Text height"),
                    &mut d.text_h,
                    1.0..=100.0,
                    0.1,
                    " mm",
                );
                int(ui, tr("Columns"), &mut d.cols, 1..=50);
                num(
                    ui,
                    tr("Column spacing"),
                    &mut d.pitch_x,
                    1.0..=500.0,
                    0.5,
                    " mm",
                );
                num(
                    ui,
                    tr("Row spacing"),
                    &mut d.pitch_y,
                    1.0..=500.0,
                    0.5,
                    " mm",
                );
                ui.label("");
                ui.checkbox(
                    &mut d.own_font,
                    tr("Use the text tool's font (otherwise the fast single-line font)"),
                );
                ui.end_row();
                ui.label(tr("Example"));
                ui.label(
                    RichText::new(format!(
                        "{} … {}",
                        d.serial(0),
                        d.serial(d.count.saturating_sub(1))
                    ))
                    .monospace(),
                );
                ui.end_row();
            }
            Kind::Kerf => {
                int(ui, tr("Pieces"), &mut d.kerf_n, 2..=40);
                num(
                    ui,
                    tr("Piece width"),
                    &mut d.kerf_piece,
                    1.0..=50.0,
                    0.5,
                    " mm",
                );
                num(
                    ui,
                    tr("Measured total"),
                    &mut d.kerf_measured,
                    0.0..=2000.0,
                    0.01,
                    " mm",
                );
                ui.label(tr("Kerf"));
                if d.kerf_measured > 0.0 {
                    let k = make::kerf_from(d.kerf_n, d.kerf_piece, d.kerf_measured);
                    ui.label(
                        RichText::new(format!("{k:.3} mm"))
                            .strong()
                            .color(theme::accent()),
                    );
                } else {
                    ui.label(
                        RichText::new(tf(
                            "Cut it, then enter the width of all {} pieces pushed together",
                            &[&d.kerf_n],
                        ))
                        .small()
                        .color(theme::muted()),
                    );
                }
                ui.end_row();
            }
            Kind::Fit => {
                num(
                    ui,
                    tr("Narrowest slot"),
                    &mut d.fit_from,
                    0.1..=50.0,
                    0.01,
                    " mm",
                );
                num(
                    ui,
                    tr("Widest slot"),
                    &mut d.fit_to,
                    0.1..=50.0,
                    0.01,
                    " mm",
                );
                num(ui, tr("Step"), &mut d.fit_step, 0.01..=1.0, 0.005, " mm");
            }
            Kind::Ruler => {
                num(ui, tr("Size"), &mut d.ruler, 20.0..=500.0, 1.0, " mm");
            }
        });
}

/// Paints parts scaled into `rect`: cuts red, scores blue, engraves filled.
fn preview(ui: &mut Ui, parts: &Parts) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 230.0), Sense::hover());
    let p = ui.painter_at(rect);
    p.rect_filled(rect, theme::card_radius(), theme::bed());
    let Some(b) = parts
        .iter()
        .map(|(_, q)| q.bounding_box())
        .reduce(|a, b| a.union(b))
    else {
        return;
    };
    let pad = 14.0;
    let s = ((rect.width() - 2.0 * pad) as f64 / b.width().max(1e-6))
        .min((rect.height() - 2.0 * pad - 14.0) as f64 / b.height().max(1e-6));
    let off = vec2(
        rect.center().x - (b.width() * s / 2.0) as f32,
        rect.center().y + (b.height() * s / 2.0) as f32 - 7.0,
    );
    let to = |q: Point| {
        pos2(
            off.x + ((q.x - b.x0) * s) as f32,
            off.y - ((q.y - b.y0) * s) as f32,
        )
    };
    for (role, path) in parts {
        let f = openlaser_core::geom::flatten(path, 0.5 / s.max(1e-6));
        let color = match role {
            Role::Cut => theme::on_bed(theme::color32(PALETTE[2])),
            Role::Score => theme::on_bed(theme::color32(PALETTE[1])),
            Role::Engrave => theme::on_bed(Color32::from_rgb(40, 40, 40)),
        };
        if *role == Role::Engrave {
            // Even-odd fill via a horizontal scan of the outline: draw as
            // thin filled rows for the preview.
            let rings: Vec<Vec<Point>> = f.closed.clone();
            let rows = (b.height() * s) as usize;
            for y in 0..rows {
                let wy = b.y0 + (y as f64 + 0.5) / s;
                let mut xs: Vec<f64> = Vec::new();
                for r in &rings {
                    for i in 0..r.len() {
                        let (a, c) = (r[i], r[(i + 1) % r.len()]);
                        if (a.y > wy) != (c.y > wy) {
                            xs.push(a.x + (wy - a.y) * (c.x - a.x) / (c.y - a.y));
                        }
                    }
                }
                xs.sort_by(f64::total_cmp);
                for pair in xs.chunks(2) {
                    if let [x0, x1] = pair {
                        p.line_segment(
                            [to(Point::new(*x0, wy)), to(Point::new(*x1, wy))],
                            Stroke::new(1.0, color),
                        );
                    }
                }
            }
            continue;
        }
        for ring in &f.closed {
            let mut pts: Vec<egui::Pos2> = ring.iter().map(|q| to(*q)).collect();
            pts.push(pts[0]);
            p.add(egui::Shape::line(pts, Stroke::new(1.2, color)));
        }
        for line in &f.open {
            p.add(egui::Shape::line(
                line.iter().map(|q| to(*q)).collect(),
                Stroke::new(1.2, color),
            ));
        }
    }
    p.text(
        rect.left_bottom() + vec2(10.0, -6.0),
        egui::Align2::LEFT_BOTTOM,
        format!("{:.1} × {:.1} mm", b.width(), b.height()),
        egui::FontId::proportional(11.0),
        theme::grid_label(),
    );
}

/// Puts generated parts in the design, centred on the bed, each kind on
/// its own layer (with the material's settings for new layers).
fn add_parts(app: &mut App, parts: Parts) -> Vec<openlaser_core::ShapeId> {
    let Some(b) = parts
        .iter()
        .map(|(_, q)| q.bounding_box())
        .reduce(|a, b| a.union(b))
    else {
        return Vec::new();
    };
    let centre = app.world_center_of_bed();
    let t = Affine::translate(centre - b.center());
    let mut ids = Vec::new();
    for (role, mut path) in parts {
        if path.elements().is_empty() {
            continue;
        }
        path.apply_affine(t);
        let (color, mode, op) = match role {
            Role::Cut => (PALETTE[2], LayerMode::Line, Operation::Cut),
            Role::Score => (PALETTE[1], LayerMode::Line, Operation::Score),
            Role::Engrave => (PALETTE[0], LayerMode::Fill, Operation::Engrave),
        };
        let fresh = !app.doc.layers().any(|(_, l)| l.color == color);
        let layer = app.doc.layer_for_color(color);
        if fresh {
            if let Some(l) = app.doc.layer_mut(layer) {
                l.mode = mode;
            }
            if let Some(s) = app.material().and_then(|m| m.settings(op)) {
                if let Some(l) = app.doc.layer_mut(layer) {
                    l.settings = s;
                }
            }
        }
        if let Ok(id) = app.doc.add_shape(layer, path) {
            ids.push(id);
        }
    }
    ids
}

fn add(app: &mut App, d: &MakeDialog) {
    app.checkpoint();
    let ids = if d.kind == Kind::Serials && d.own_font {
        // Real text shapes, editable afterwards.
        let family = app.fonts.default_family();
        let layer = app.doc.layer_for_color(PALETTE[1]);
        let centre = app.world_center_of_bed();
        let rows = d.count.div_ceil(d.cols.max(1));
        let (w, h) = (d.cols.max(1) as f64 * d.pitch_x, rows as f64 * d.pitch_y);
        let origin = Point::new(centre.x - w / 2.0, centre.y + h / 2.0 - d.text_h);
        let mut ids = Vec::new();
        for i in 0..d.count.min(500) {
            let (c, r) = (i % d.cols.max(1), i / d.cols.max(1));
            let at = origin + kurbo::Vec2::new(c as f64 * d.pitch_x, -(r as f64) * d.pitch_y);
            let t = openlaser_core::text::TextData {
                content: d.serial(i),
                family: family.clone(),
                height_mm: d.text_h,
                transform: Affine::translate(at.to_vec2()).as_coeffs(),
                ..Default::default()
            };
            let outline = app.fonts.outline(&t);
            if let Ok(id) = app.doc.add_text(layer, t, outline) {
                ids.push(id);
            }
        }
        ids
    } else {
        match d.parts() {
            Some(p) => add_parts(app, p),
            None => Vec::new(),
        }
    };
    if d.kind == Kind::Box && d.box_kerf > 0.0 {
        let layer = app.doc.layer_for_color(PALETTE[2]);
        if let Some(l) = app.doc.layer_mut(layer) {
            l.cut.kerf_mm = d.box_kerf;
        }
    }
    app.selection = ids;
    app.touched();
    app.phase = Phase::Design;
    app.canvas.fit_requested = true;
}

/// Sets the kerf on every Line layer.
fn use_kerf(app: &mut App, k: f64) {
    app.checkpoint();
    let ids: Vec<_> = app
        .doc
        .layers()
        .filter(|(_, l)| l.mode == LayerMode::Line)
        .map(|(id, _)| id)
        .collect();
    for id in ids {
        if let Some(l) = app.doc.layer_mut(id) {
            l.cut.kerf_mm = k;
        }
    }
    if let Some(d) = app.make.as_mut() {
        d.box_kerf = k;
    }
    app.touched();
    app.info(tf(
        "Kerf {} mm set on all Line layers.",
        &[&format!("{k:.3}")],
    ));
}

pub fn window(app: &mut App, ctx: &egui::Context) {
    let Some(mut d) = app.make.take() else { return };
    let mut open = true;
    let mut do_add = false;
    let mut kerf = None;
    egui::Window::new(tr("Make"))
        .open(&mut open)
        .collapsible(false)
        .resizable(false)
        .default_width(760.0)
        .pivot(egui::Align2::CENTER_CENTER)
        .default_pos(ctx.content_rect().center())
        .show(ctx, |ui| {
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    ui.set_width(170.0);
                    for (group, kinds) in Kind::GROUPS {
                        theme::section_label(ui, tr(group));
                        for &k in kinds {
                            if ui.selectable_label(d.kind == k, tr(k.label())).clicked() {
                                d.kind = k;
                            }
                        }
                        ui.add_space(8.0);
                    }
                });
                ui.separator();
                ui.vertical(|ui| {
                    ui.set_width(540.0);
                    ui.heading(tr(d.kind.label()));
                    ui.label(RichText::new(tr(d.kind.help())).color(theme::muted()));
                    ui.add_space(8.0);
                    form(&mut d, ui);
                    ui.add_space(8.0);
                    match d.parts() {
                        Some(parts) => preview(ui, &parts),
                        None => {
                            ui.label(RichText::new(tr("Can't make this: check the text (barcodes take plain letters, numbers and symbols).")).color(theme::danger()));
                        }
                    }
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        do_add = ui.add_enabled(d.parts().is_some(), theme::primary_button(tr("Add to design"))).clicked();
                        if d.kind == Kind::Kerf && d.kerf_measured > 0.0 {
                            let k = make::kerf_from(d.kerf_n, d.kerf_piece, d.kerf_measured);
                            if ui.button(tf("Use {} mm as kerf on all Line layers", &[&format!("{k:.3}")])).clicked() {
                                kerf = Some(k);
                            }
                        }
                        ui.label(RichText::new(tr("Red: cut · Blue: score · Black: engrave")).small().color(theme::muted()));
                    });
                });
            });
        });
    if let Some(k) = kerf {
        app.make = Some(d);
        use_kerf(app, k);
        return;
    }
    if do_add {
        add(app, &d);
    }
    if open && !do_add {
        app.make = Some(d);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_generator_makes_something() {
        for (_, kinds) in Kind::GROUPS {
            for &k in kinds {
                let d = MakeDialog::new(k, 3.0);
                let parts = d.parts().unwrap_or_else(|| panic!("{k:?}"));
                assert!(!parts.is_empty(), "{k:?}");
            }
        }
        let d = MakeDialog::new(Kind::Serials, 3.0);
        assert_eq!(d.serial(0), "No. 001");
    }
}
