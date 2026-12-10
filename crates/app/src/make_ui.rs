// SPDX-License-Identifier: AGPL-3.0-or-later
//! The Make window: generators for boxes, gears, hinges, shapes, QR codes,
//! barcodes and serial numbers, and test pieces for kerf, fit and scale.
//! Each shows a live preview and adds its result to the design.

use beamistry_core::carton::{CartonParams, CartonStyle, FoldStyle, TuckKind};
use beamistry_core::make::{
    self, BoxStyle, FoamParams, GearParams, HingeParams, Parts, Pocket, PocketShape, QrLevel, Role,
    StorageParams,
};
use beamistry_core::{LayerMode, Operation, PALETTE};
use egui::{pos2, vec2, Color32, RichText, Sense, Stroke, Ui};
use kurbo::{Affine, BezPath, Point, Shape as _};

use crate::app::{App, Phase};
use crate::i18n::{tf, tr};
use crate::theme;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Box,
    Carton,
    Foam,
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
        (
            "Make",
            &[
                Kind::Box,
                Kind::Carton,
                Kind::Foam,
                Kind::Gear,
                Kind::Hinge,
                Kind::Shape,
            ],
        ),
        ("Mark", &[Kind::Qr, Kind::Barcode, Kind::Serials]),
        ("Test pieces", &[Kind::Kerf, Kind::Fit, Kind::Ruler]),
    ];

    fn label(self) -> &'static str {
        match self {
            Kind::Box => "Boxes and storage",
            Kind::Carton => "Folding boxes (cardboard)",
            Kind::Foam => "Foam insert",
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
            Kind::Box => "Finger-jointed boxes, drawers, cubbies, trays with dividers and drawer bins, laid out flat. Set the kerf (from the kerf test) so the joints are snug.",
            Kind::Carton => "Boxes cut from one piece of card or cardboard and folded: cut lines and fold lines on their own layers. Sizes are inside sizes. Use the Score settings for folds, or perforated folds for thick corrugated board.",
            Kind::Foam => "A case insert cut from stacked foam sheets: each pocket goes as deep as you set, sheet by sheet. Add pockets by size, or from shapes you selected (traced tools, for example).",
            Kind::Gear => "An involute spur gear. Gears that mesh need the same module; their centres sit the sum of their pitch radii apart.",
            Kind::Hinge => "Staggered cuts that let plywood or acrylic bend. Closer lines bend tighter but are weaker.",
            Kind::Shape => "Rounded rectangles, polygons and stars.",
            Kind::Qr => "Engraved as a fill. Keep modules at least 0.5 mm, and test-scan before cutting many.",
            Kind::Barcode => "Code 128, any plain text or number. Bars are engraved; the frame shows the quiet zone.",
            Kind::Serials => "Numbered labels in a grid: tags, keyrings, batches.",
            Kind::Kerf => "Cut the strip, push the pieces together and measure them. Beamistry works out the kerf.",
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
    pub store: StorageParams,
    pub carton: CartonParams,
    pub foam: FoamParams,
    pub pockets: Vec<Pocket>,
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
            store: StorageParams {
                thickness: t,
                finger: (t * 3.0).max(6.0),
                ..Default::default()
            },
            carton: CartonParams {
                // Card and corrugated board are a few millimetres at most.
                board: if (0.1..=8.0).contains(&thickness) {
                    thickness
                } else {
                    0.5
                },
                ..Default::default()
            },
            foam: FoamParams::default(),
            pockets: vec![
                Pocket {
                    name: "A".into(),
                    shape: PocketShape::Rect {
                        w: 120.0,
                        h: 60.0,
                        r: 4.0,
                    },
                    x: 90.0,
                    y: 100.0,
                    depth: 20.0,
                    finger: true,
                },
                Pocket {
                    name: "B".into(),
                    shape: PocketShape::Circle { d: 50.0 },
                    x: 230.0,
                    y: 100.0,
                    depth: 10.0,
                    finger: false,
                },
            ],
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
            Kind::Box => {
                let p = make::storage(&self.store);
                if p.is_empty() {
                    return None;
                }
                p
            }
            Kind::Carton => beamistry_core::carton::carton(&self.carton),
            Kind::Foam => make::foam_insert(&self.foam, &self.pockets),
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
                        beamistry_core::font::text_path(&self.serial(i), at, self.text_h)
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
    ui.add(
        crate::calc::drag(v)
            .range(range)
            .speed(speed)
            .suffix(suffix),
    )
    .labelled_by(l.id);
    ui.end_row();
}

fn int(ui: &mut Ui, label: &str, v: &mut u32, range: std::ops::RangeInclusive<u32>) {
    let l = ui.label(label);
    ui.add(crate::calc::drag(v).range(range)).labelled_by(l.id);
    ui.end_row();
}

fn text(ui: &mut Ui, label: &str, v: &mut String) {
    let l = ui.label(label);
    ui.add(egui::TextEdit::singleline(v).desired_width(200.0))
        .labelled_by(l.id);
    ui.end_row();
}

fn form(d: &mut MakeDialog, ui: &mut Ui) {
    if d.kind == Kind::Carton {
        carton_pickers(&mut d.carton, ui);
    }
    egui::Grid::new("make-form")
        .num_columns(2)
        .spacing(vec2(12.0, 7.0))
        .show(ui, |ui| match d.kind {
            Kind::Box => {
                let b = &mut d.store;
                ui.label(tr("Style"));
                // A list rather than a row of buttons: a wrapped row inside
                // the grid ran over the next line in longer languages.
                egui::ComboBox::from_id_salt("box-style")
                    .selected_text(tr(b.style.label()))
                    .width(240.0)
                    .show_ui(ui, |ui| {
                        for st in BoxStyle::ALL {
                            ui.selectable_value(&mut b.style, st, tr(st.label()));
                        }
                    });
                ui.end_row();
                let fill = matches!(b.style, BoxStyle::Dividers | BoxStyle::Bins);
                num(
                    ui,
                    if fill {
                        tr("Drawer width (inside)")
                    } else {
                        tr("Width")
                    },
                    &mut b.width,
                    10.0..=2000.0,
                    0.5,
                    " mm",
                );
                num(
                    ui,
                    if fill {
                        tr("Drawer depth (inside)")
                    } else {
                        tr("Depth")
                    },
                    &mut b.depth,
                    10.0..=2000.0,
                    0.5,
                    " mm",
                );
                num(ui, tr("Height"), &mut b.height, 5.0..=1000.0, 0.5, " mm");
                if !fill {
                    ui.label(tr("Sizes are"));
                    ui.horizontal_wrapped(|ui| {
                        ui.selectable_value(&mut b.inside, true, tr("Inside"));
                        ui.selectable_value(&mut b.inside, false, tr("Outside"));
                    });
                    ui.end_row();
                }
                num(
                    ui,
                    tr("Material thickness"),
                    &mut b.thickness,
                    0.5..=20.0,
                    0.05,
                    " mm",
                );
                if b.style != BoxStyle::Dividers {
                    num(
                        ui,
                        tr("Finger width"),
                        &mut b.finger,
                        2.0..=100.0,
                        0.5,
                        " mm",
                    );
                }
                if b.style.has_grid() {
                    let r = if b.style == BoxStyle::Cubby {
                        tr("Shelves (rows)")
                    } else {
                        tr("Rows (front to back)")
                    };
                    int(ui, r, &mut b.rows, 1..=12);
                    int(ui, tr("Columns"), &mut b.cols, 1..=12);
                }
                if b.style == BoxStyle::Tray {
                    num(
                        ui,
                        tr("Divider height"),
                        &mut b.divider_pct,
                        20.0..=100.0,
                        1.0,
                        " %",
                    );
                }
                if b.style == BoxStyle::Bins {
                    num(
                        ui,
                        tr("Gap between bins"),
                        &mut b.bin_gap,
                        0.0..=20.0,
                        0.1,
                        " mm",
                    );
                }
                num(ui, tr("Kerf"), &mut d.box_kerf, 0.0..=1.0, 0.005, " mm");
                if matches!(
                    b.style,
                    BoxStyle::Open | BoxStyle::Tray | BoxStyle::Drawer | BoxStyle::Bins
                ) {
                    ui.label("");
                    ui.checkbox(
                        &mut b.handle,
                        if b.style == BoxStyle::Drawer {
                            tr("Handle slot in the front")
                        } else {
                            tr("Finger notch in the front")
                        },
                    );
                    ui.end_row();
                }
                ui.label("");
                ui.checkbox(&mut b.labels, tr("Score part names"));
                ui.end_row();
            }
            Kind::Foam => {
                let f = &mut d.foam;
                num(
                    ui,
                    tr("Insert width"),
                    &mut f.width,
                    20.0..=2000.0,
                    0.5,
                    " mm",
                );
                num(
                    ui,
                    tr("Insert depth"),
                    &mut f.depth,
                    20.0..=2000.0,
                    0.5,
                    " mm",
                );
                num(
                    ui,
                    tr("Sheet thickness"),
                    &mut f.layer_mm,
                    1.0..=100.0,
                    0.5,
                    " mm",
                );
                int(ui, tr("Sheets"), &mut f.layers, 1..=20);
                num(
                    ui,
                    tr("Corner radius"),
                    &mut f.corner_r,
                    0.0..=100.0,
                    0.5,
                    " mm",
                );
                num(
                    ui,
                    tr("Clearance"),
                    &mut f.clearance,
                    0.0..=10.0,
                    0.1,
                    " mm",
                );
                ui.label(tr("Total"));
                ui.label(format!("{:.1} mm", f.layer_mm * f.layers as f64));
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
                ui.horizontal_wrapped(|ui| {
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
                ui.horizontal_wrapped(|ui| {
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
            Kind::Carton => carton_form(&mut d.carton, ui),
        });
}

/// Box styles and fold lines as pictures: the actual flat layout of each
/// style, and what each kind of fold line looks like.
fn carton_pickers(c: &mut CartonParams, ui: &mut Ui) {
    use crate::illustrate::{self, Draw};
    theme::section_label(ui, tr("Style"));
    let layouts: Vec<_> = CartonStyle::ALL
        .iter()
        .map(|&style| {
            let p = CartonParams {
                style,
                lid: true,
                fold: FoldStyle::Score,
                ..c.clone()
            };
            beamistry_core::carton::carton(&p)
        })
        .collect();
    let draws: Vec<illustrate::BoxedDraw> = layouts
        .iter()
        .map(|parts| {
            Box::new(move |p: &egui::Painter, r: egui::Rect| illustrate::dieline(p, r, parts))
                as illustrate::BoxedDraw
        })
        .collect();
    let items: Vec<(bool, Draw, &str, &str)> = CartonStyle::ALL
        .iter()
        .zip(&draws)
        .map(|(&st, d)| {
            (
                c.style == st,
                d.as_ref() as Draw,
                tr(st.label()),
                tr(st.help()),
            )
        })
        .collect();
    if let Some(i) = illustrate::tiles(ui, 150.0, &items) {
        c.style = CartonStyle::ALL[i];
    }
    theme::section_label(ui, tr("Folds"));
    let score = |p: &egui::Painter, r: egui::Rect| illustrate::fold(p, r, false);
    let perf = |p: &egui::Painter, r: egui::Rect| illustrate::fold(p, r, true);
    let folds: [(bool, Draw, &str, &str); 2] = [
        (
            c.fold == FoldStyle::Score,
            &score,
            tr("Scored line"),
            tr("A line at low power (the material's Score settings): card and boxboard."),
        ),
        (
            c.fold == FoldStyle::Perforated,
            &perf,
            tr("Perforated"),
            tr("Short cuts with gaps: folds easily in thick corrugated board."),
        ),
    ];
    match illustrate::tiles(ui, 150.0, &folds) {
        Some(0) => c.fold = FoldStyle::Score,
        Some(1) => c.fold = FoldStyle::Perforated,
        _ => {}
    }
    ui.add_space(4.0);
}

fn carton_form(c: &mut CartonParams, ui: &mut Ui) {
    num(
        ui,
        tr("Length (inside)"),
        &mut c.length,
        10.0..=2000.0,
        0.5,
        " mm",
    );
    num(
        ui,
        tr("Width (inside)"),
        &mut c.width,
        10.0..=2000.0,
        0.5,
        " mm",
    );
    num(
        ui,
        tr("Height (inside)"),
        &mut c.height,
        5.0..=2000.0,
        0.5,
        " mm",
    );
    num(
        ui,
        tr("Board thickness"),
        &mut c.board,
        0.1..=10.0,
        0.05,
        " mm",
    );
    if c.style.glued_side() {
        num(
            ui,
            tr("Glue flap"),
            &mut c.glue_flap,
            5.0..=60.0,
            0.5,
            " mm",
        );
    }
    match c.style {
        CartonStyle::Shipping => {
            ui.label(tr("Top"));
            ui.checkbox(
                &mut c.top_flaps,
                tr("Flaps on top (untick for an open box)"),
            );
            ui.end_row();
        }
        CartonStyle::TuckEnd => {
            num(ui, tr("Tuck flap"), &mut c.tuck, 5.0..=200.0, 0.5, " mm");
            ui.label(tr("Lids"));
            ui.horizontal_wrapped(|ui| {
                ui.radio_value(
                    &mut c.tuck_kind,
                    TuckKind::Reverse,
                    tr("Back on top, front at the bottom"),
                );
                ui.radio_value(&mut c.tuck_kind, TuckKind::Straight, tr("Both on the back"));
            });
            ui.end_row();
            ui.label(tr("Front"));
            ui.checkbox(&mut c.thumb_notch, tr("Finger notch to open it"));
            ui.end_row();
        }
        CartonStyle::Tray => {
            ui.label(tr("Lid"));
            ui.checkbox(&mut c.lid, tr("A matching lid that slides over"));
            ui.end_row();
            if c.lid {
                num(
                    ui,
                    tr("Lid height"),
                    &mut c.lid_height,
                    5.0..=500.0,
                    0.5,
                    " mm",
                );
            }
        }
        _ => {}
    }
    if matches!(c.style, CartonStyle::TuckEnd | CartonStyle::Sleeve) {
        ui.label(tr("Window"));
        ui.horizontal_wrapped(|ui| {
            ui.checkbox(&mut c.window, tr("in the front panel"));
            if c.window {
                ui.label(tr("border"));
                ui.add(
                    crate::calc::drag(&mut c.window_margin)
                        .range(3.0..=200.0)
                        .speed(0.5)
                        .suffix(" mm"),
                );
            }
        });
        ui.end_row();
    }
    if c.fold == FoldStyle::Perforated {
        ui.label(tr("Cut / gap"));
        ui.horizontal(|ui| {
            ui.add(
                crate::calc::drag(&mut c.perf_cut)
                    .range(0.5..=50.0)
                    .speed(0.1)
                    .suffix(" mm"),
            );
            ui.add(
                crate::calc::drag(&mut c.perf_gap)
                    .range(0.5..=50.0)
                    .speed(0.1)
                    .suffix(" mm"),
            );
        });
        ui.end_row();
    }
    if let Some((w, h)) = beamistry_core::carton::flat_size(c) {
        ui.label(tr("Flat size"));
        ui.label(RichText::new(format!("{w:.0} × {h:.0} mm")).strong());
        ui.end_row();
    }
}

/// The foam insert's pockets. Returns true to add the selected shapes.
fn pockets_ui(d: &mut MakeDialog, ui: &mut Ui, has_sel: bool) -> bool {
    let mut add_sel = false;
    ui.add_space(6.0);
    theme::section_label(ui, tr("Pockets"));
    let max_depth = d.foam.layer_mm * d.foam.layers as f64;
    let mut remove = None;
    egui::ScrollArea::vertical().max_height(150.0).id_salt("pockets").show(ui, |ui| {
        egui::Grid::new("pocket-grid").num_columns(7).spacing(vec2(8.0, 4.0)).striped(true).show(ui, |ui| {
            for h in ["Name", "Size", "", "X", "Y", "Depth", ""] {
                ui.label(RichText::new(tr(h)).small().color(theme::muted()));
            }
            ui.end_row();
            for (k, p) in d.pockets.iter_mut().enumerate() {
                ui.add(egui::TextEdit::singleline(&mut p.name).desired_width(70.0).id_salt(("pn", k)));
                match &mut p.shape {
                    PocketShape::Rect { w, h, .. } => {
                        ui.add(crate::calc::drag(w).range(1.0..=2000.0).speed(0.5).suffix(" mm"));
                        ui.add(crate::calc::drag(h).range(1.0..=2000.0).speed(0.5).suffix(" mm"));
                    }
                    PocketShape::Circle { d } => {
                        ui.add(crate::calc::drag(d).range(1.0..=2000.0).speed(0.5).prefix("Ø ").suffix(" mm"));
                        ui.label("");
                    }
                    PocketShape::Path(q) => {
                        let b = q.bounding_box();
                        ui.label(RichText::new(format!("{:.0}×{:.0}", b.width(), b.height())).small());
                        ui.label(RichText::new(tr("shape")).small().color(theme::muted()));
                    }
                }
                ui.add(crate::calc::drag(&mut p.x).speed(0.5).suffix(" mm"));
                ui.add(crate::calc::drag(&mut p.y).speed(0.5).suffix(" mm"));
                ui.add(crate::calc::drag(&mut p.depth).range(0.5..=max_depth.max(0.5)).speed(0.5).suffix(" mm"))
                    .on_hover_text(tr("How deep the pocket goes; it's cut through every sheet down to that depth"));
                ui.horizontal_wrapped(|ui| {
                    ui.checkbox(&mut p.finger, "").on_hover_text(tr("Finger cut-out at the side"));
                    if ui.small_button("×").on_hover_text(tr("Remove")).clicked() {
                        remove = Some(k);
                    }
                });
                ui.end_row();
            }
        });
    });
    if let Some(k) = remove {
        d.pockets.remove(k);
    }
    ui.horizontal_wrapped(|ui| {
        let (cx, cy) = (d.foam.width / 2.0, d.foam.depth / 2.0);
        let depth = (max_depth - d.foam.layer_mm).max(d.foam.layer_mm);
        let n = d.pockets.len() + 1;
        if ui.small_button(tr("+ Rectangle")).clicked() {
            d.pockets.push(Pocket { name: format!("{n}"), shape: PocketShape::Rect { w: 60.0, h: 40.0, r: 3.0 }, x: cx, y: cy, depth, finger: true });
        }
        if ui.small_button(tr("+ Circle")).clicked() {
            d.pockets.push(Pocket { name: format!("{n}"), shape: PocketShape::Circle { d: 40.0 }, x: cx, y: cy, depth, finger: false });
        }
        add_sel = ui
            .add_enabled(has_sel, egui::Button::new(tr("+ From selected shapes")).small())
            .on_hover_text(tr("Each selected shape becomes a pocket, keeping their layout (trace a photo of your tools first)"))
            .on_disabled_hover_text(tr("Select shapes in the design first"))
            .clicked();
    });
    add_sel
}

/// Selected shapes become pockets, laid out as in the design, centred.
fn add_selected_pockets(app: &App, d: &mut MakeDialog) {
    let shapes: Vec<BezPath> = app
        .selection
        .iter()
        .filter_map(|id| app.doc.shape(*id))
        .filter(|s| s.image.is_none())
        .map(|s| s.path.clone())
        .collect();
    let Some(all) = shapes
        .iter()
        .map(|p| p.bounding_box())
        .reduce(|a, b| a.union(b))
    else {
        return;
    };
    let depth = (d.foam.layer_mm * (d.foam.layers.max(2) - 1) as f64).max(d.foam.layer_mm);
    for (k, mut p) in shapes.into_iter().enumerate() {
        let b = p.bounding_box();
        p.apply_affine(Affine::translate(-b.center().to_vec2()));
        d.pockets.push(Pocket {
            name: format!("S{}", k + 1),
            shape: PocketShape::Path(p),
            x: d.foam.width / 2.0 + (b.center().x - all.center().x),
            y: d.foam.depth / 2.0 + (b.center().y - all.center().y),
            depth,
            finger: false,
        });
    }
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
        let f = beamistry_core::geom::flatten(path, 0.5 / s.max(1e-6));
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
fn add_parts(app: &mut App, parts: Parts) -> Vec<beamistry_core::ShapeId> {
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
            Role::Cut => (PALETTE[1], LayerMode::Line, Operation::Cut),
            Role::Score => (PALETTE[0], LayerMode::Line, Operation::Score),
            Role::Engrave => (PALETTE[14], LayerMode::Fill, Operation::Engrave),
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
            let t = beamistry_core::text::TextData {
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
    // A made part stays together until the user ungroups it.
    app.doc.group(&ids);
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
    let mut from_selection = false;
    let has_sel = !app.selection.is_empty();
    crate::theme::dialog(ctx, tr("Make"))
        .open(&mut open)
        .collapsible(false)
        .resizable(false)
        .default_width(760.0)
        .pivot(egui::Align2::CENTER_CENTER)
        .default_pos(ctx.content_rect().center())
        .show(ctx, |ui| crate::theme::fit_body(ui, |ui| {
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
                    if d.kind == Kind::Foam {
                        from_selection |= pockets_ui(&mut d, ui, has_sel);
                    }
                    ui.add_space(8.0);
                    match d.parts() {
                        Some(parts) => preview(ui, &parts),
                        None => {
                            ui.label(RichText::new(tr("Can't make this: check the text (barcodes take plain letters, numbers and symbols).")).color(theme::danger()));
                        }
                    }
                    ui.add_space(8.0);
                    ui.horizontal_wrapped(|ui| {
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
        }));
    if from_selection {
        add_selected_pockets(app, &mut d);
    }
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
