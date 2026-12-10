// SPDX-License-Identifier: AGPL-3.0-or-later
//! PCB mode dialog: choose Gerber files, set the process, preview, and add
//! the result to the design as layers.

use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver};

use beamistry_core::{LayerMode, PALETTE};
use beamistry_pcb::{PcbFiles, PcbResult, PcbSettings, Process};
use egui::{pos2, vec2, Color32, DragValue, RichText, Sense, Shape, Stroke, Ui};
use kurbo::{Affine, BezPath, PathEl};

use crate::app::App;
use crate::i18n::{tf, tr};
use crate::theme;

/// Copper colour for the preview.
const COPPER: Color32 = Color32::from_rgb(0xc8, 0x7a, 0x3a);

pub struct PcbDialog {
    pub copper: Option<PathBuf>,
    pub outline: Option<PathBuf>,
    pub drills: Option<PathBuf>,
    pub silkscreen: Option<PathBuf>,
    pub settings: PcbSettings,
    pub bottom: bool,
    pub edge_pass: bool,
    pub copper_reference: bool,
    pub result: Option<PcbResult>,
    pub task: Option<Receiver<Result<PcbResult, String>>>,
    pub error: Option<String>,
}

impl Default for PcbDialog {
    fn default() -> Self {
        Self {
            copper: None,
            outline: None,
            drills: None,
            silkscreen: None,
            settings: PcbSettings::default(),
            bottom: false,
            edge_pass: true,
            copper_reference: true,
            result: None,
            task: None,
            error: None,
        }
    }
}

fn file_name(p: &Option<PathBuf>) -> String {
    p.as_ref()
        .and_then(|p| p.file_name())
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| tr("not chosen").into())
}

fn pick(filters: &[&str]) -> Option<PathBuf> {
    rfd::FileDialog::new()
        .add_filter("PCB files", filters)
        .add_filter("All files", &["*"])
        .pick_file()
}

pub fn window(app: &mut App, ctx: &egui::Context) {
    if app.pcb.is_none() {
        return;
    }
    let mut open = true;
    let mut add = false;
    crate::theme::dialog(ctx, tr("PCB mode"))
        .open(&mut open)
        .default_size(vec2(760.0, 600.0))
        .collapsible(false)
        .show(ctx, |ui| {
            crate::theme::fit_body(ui, |ui| {
                let Some(d) = app.pcb.as_mut() else { return };
                if let Some(rx) = &d.task {
                    if let Ok(r) = rx.try_recv() {
                        d.task = None;
                        match r {
                            Ok(res) => {
                                d.result = Some(res);
                                d.error = None;
                            }
                            Err(e) => d.error = Some(e),
                        }
                    }
                }
                ui.horizontal_top(|ui| {
                    ui.vertical(|ui| {
                        ui.set_width(330.0);
                        form(d, ui);
                    });
                    ui.separator();
                    ui.vertical(|ui| {
                        preview(d, ui);
                        if let Some(r) = &d.result {
                            let iso_time =
                                r.ablate_area_mm2 / (d.settings.spot_mm * 0.85) / 1500.0 * 60.0;
                            ui.label(tf(
                                "Board {} × {} mm · laser area {} mm² · {} drill marks",
                                &[
                                    &format!("{:.1}", r.board.width()),
                                    &format!("{:.1}", r.board.height()),
                                    &format!("{:.0}", r.ablate_area_mm2),
                                    &if d.settings.drill_marks {
                                        r.drill_count
                                    } else {
                                        0
                                    }
                                    .to_string(),
                                ],
                            ));
                            if !r.silk.is_empty() {
                                ui.label(
                                    RichText::new(tr(
                                        "Silkscreen: engraved on its own layer after etching",
                                    ))
                                    .color(theme::muted())
                                    .size(12.0),
                                );
                            }
                            ui.label(
                                RichText::new(tf(
                                    "Rough time per pass at 1500 mm/min: {}",
                                    &[&crate::panels::format_duration(iso_time)],
                                ))
                                .color(theme::muted())
                                .size(12.0),
                            );
                            ui.add_space(6.0);
                            if ui.add(theme::primary_button(tr("Add to design"))).clicked() {
                                add = true;
                            }
                        }
                    });
                });
            })
        });
    if add {
        add_to_design(app);
        app.pcb = None;
    } else if !open {
        app.pcb = None;
    }
}

/// Opens PCB mode with files sorted into copper, outline, drills and
/// silkscreen (Gerber X2 attributes or the usual names).
pub fn open_with(app: &mut App, paths: &[PathBuf]) {
    let d = app.pcb.get_or_insert_with(Default::default);
    sort_files(d, paths);
}

/// Puts each file where it belongs. Only the bottom copper: bottom side.
fn sort_files(d: &mut PcbDialog, paths: &[PathBuf]) {
    use beamistry_pcb::FileRole as R;
    let mut found: Vec<(R, PathBuf)> = Vec::new();
    for p in paths {
        let text = std::fs::read(p)
            .map(|b| String::from_utf8_lossy(&b[..b.len().min(64_000)]).into_owned())
            .unwrap_or_default();
        let name = p
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        found.push((beamistry_pcb::classify(&name, &text), p.clone()));
    }
    let get = |r: R| found.iter().find(|(f, _)| *f == r).map(|(_, p)| p.clone());
    let (top, bottom) = (get(R::TopCopper), get(R::BottomCopper));
    if top.is_some() || bottom.is_some() {
        d.bottom = top.is_none();
        d.copper = top.or(bottom);
    }
    if let Some(p) = get(R::Outline) {
        d.outline = Some(p);
    }
    if let Some(p) = get(R::Drill) {
        d.drills = Some(p);
    }
    let silk = if d.bottom {
        get(R::BottomSilk)
    } else {
        get(R::TopSilk)
    };
    if let Some(p) = silk {
        d.silkscreen = Some(p);
    }
    // A single file of unknown kind: most likely the copper.
    if paths.len() == 1 && d.copper.is_none() && found[0].0 == R::Other {
        d.copper = Some(paths[0].clone());
    }
    d.result = None;
}

fn form(d: &mut PcbDialog, ui: &mut Ui) {
    theme::section_label(ui, tr("Files from your PCB tool"));
    ui.horizontal_wrapped(|ui| {
        if ui
            .add(theme::primary_button(tr("Choose all the files…")))
            .on_hover_text(tr("Select the whole set your PCB tool exported (or its folder): Beamistry sorts out copper, outline, drills and silkscreen"))
            .clicked()
        {
            if let Some(files) = rfd::FileDialog::new()
                .add_filter("PCB files", &["gbr", "ger", "gtl", "gbl", "gko", "gm1", "gto", "gbo", "drl", "xln", "txt"])
                .add_filter("All files", &["*"])
                .pick_files()
            {
                sort_files(d, &files);
            }
        }
        if ui.button(tr("Folder…")).clicked() {
            if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                let files: Vec<PathBuf> = std::fs::read_dir(dir)
                    .map(|r| r.filter_map(|e| e.ok().map(|e| e.path())).filter(|p| p.is_file()).collect())
                    .unwrap_or_default();
                sort_files(d, &files);
            }
        }
    });
    ui.add_space(4.0);
    let row =
        |ui: &mut Ui, label: &str, path: &mut Option<PathBuf>, filters: &[&str], hint: &str| {
            ui.horizontal_wrapped(|ui| {
                let l = ui.label(RichText::new(label).strong());
                if ui
                    .button(tr("Choose…"))
                    .labelled_by(l.id)
                    .on_hover_text(hint)
                    .clicked()
                {
                    if let Some(p) = pick(filters) {
                        *path = Some(p);
                    }
                }
            });
            ui.label(
                RichText::new(file_name(path))
                    .color(theme::muted())
                    .size(12.0),
            );
        };
    row(
        ui,
        tr("Copper layer"),
        &mut d.copper,
        &["gbr", "gtl", "gbl", "ger", "pho", "art"],
        "e.g. board-F_Cu.gbr",
    );
    row(
        ui,
        tr("Board outline (optional)"),
        &mut d.outline,
        &["gbr", "gm1", "gko", "ger"],
        "e.g. board-Edge_Cuts.gbr",
    );
    row(
        ui,
        tr("Drill file (optional)"),
        &mut d.drills,
        &["drl", "xln", "txt", "exc"],
        "e.g. board.drl",
    );
    row(
        ui,
        tr("Silkscreen (optional)"),
        &mut d.silkscreen,
        &["gbr", "gto", "gbo", "ger"],
        tr("e.g. board-F_Silkscreen.gbr: labels and part outlines, engraved on their own layer"),
    );

    ui.add_space(8.0);
    theme::section_label(ui, tr("Process"));
    ui.horizontal_wrapped(|ui| {
        ui.selectable_value(&mut d.bottom, false, tr("Top side"));
        ui.selectable_value(&mut d.bottom, true, tr("Bottom side (mirrored)"));
    });
    for p in Process::ALL {
        ui.radio_value(&mut d.settings.process, p, tr(p.label()));
    }
    let s = &mut d.settings;
    egui::Grid::new("pcb-settings").num_columns(2).spacing(vec2(12.0, 6.0)).show(ui, |ui| {
        if s.process == Process::Isolation {
            let l = ui.label(tr("Isolation width"));
            ui.add(DragValue::new(&mut s.isolation_mm).range(0.1..=5.0).speed(0.01).suffix(" mm"))
                .labelled_by(l.id)
                .on_hover_text(tr("How much paint to remove around each trace and pad."));
            ui.end_row();
        }
        let l = ui.label(tr("Laser dot size"));
        ui.add(DragValue::new(&mut s.spot_mm).range(0.02..=0.5).speed(0.005).suffix(" mm"))
            .labelled_by(l.id)
            .on_hover_text(tr("Width of a single burned line. Measure it on a test piece: traces are kept exact by allowing for it."));
        ui.end_row();
        let l = ui.label(tr("Drill marks"));
        ui.checkbox(&mut s.drill_marks, tr("Leave a pilot hole in pads")).labelled_by(l.id);
        ui.end_row();
    });
    ui.checkbox(
        &mut d.edge_pass,
        tr("Extra pass along the edges (crisper traces)"),
    );
    ui.checkbox(
        &mut d.copper_reference,
        tr("Add copper outline as a reference layer (not cut)"),
    );
    ui.add_space(8.0);
    let ready = d.copper.is_some() && d.task.is_none();
    if ui
        .add_enabled(ready, theme::primary_button(tr("Generate preview")))
        .clicked()
    {
        start(d, ui.ctx().clone());
    }
    if d.task.is_some() {
        ui.horizontal_wrapped(|ui| {
            ui.spinner();
            ui.label(tr("Working out the laser paths…"));
        });
    }
    if let Some(e) = &d.error {
        ui.label(RichText::new(e).color(theme::danger()));
    }
    ui.add_space(6.0);
    ui.label(
        RichText::new(
            tr("Diode lasers can't remove copper. Spray the board with thin matte paint, let the laser \
             remove it where copper must go, then etch."),
        )
        .color(theme::muted())
        .size(12.0),
    );
}

fn start(d: &mut PcbDialog, ctx: egui::Context) {
    let read = |p: &Option<PathBuf>| -> Result<Option<String>, String> {
        match p {
            Some(p) => std::fs::read_to_string(p)
                .map(Some)
                .map_err(|e| format!("{}: {e}", p.display())),
            None => Ok(None),
        }
    };
    let files = (|| -> Result<PcbFiles, String> {
        Ok(PcbFiles {
            copper: read(&d.copper)?.ok_or(tr("Choose the copper layer"))?,
            outline: read(&d.outline)?,
            drills: read(&d.drills)?,
            silkscreen: read(&d.silkscreen)?,
        })
    })();
    let files = match files {
        Ok(f) => f,
        Err(e) => {
            d.error = Some(e);
            return;
        }
    };
    let settings = PcbSettings {
        mirror: d.bottom,
        ..d.settings
    };
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        let _ = tx.send(beamistry_pcb::build(&files, &settings).map_err(|e| e.to_string()));
        ctx.request_repaint();
    });
    d.task = Some(rx);
    d.result = None;
}

fn preview(d: &PcbDialog, ui: &mut Ui) {
    let size = vec2(ui.available_width().max(300.0), 380.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let p = ui.painter_at(rect);
    p.rect_filled(rect, 6.0, Color32::from_rgb(0x1d, 0x4a, 0x2c)); // board green
    let Some(r) = &d.result else {
        p.text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            tr("Choose the copper layer, then Generate preview"),
            egui::FontId::proportional(13.0),
            Color32::from_white_alpha(170),
        );
        return;
    };
    let b = r.board.inflate(1.0, 1.0);
    let scale =
        ((rect.width() - 16.0) as f64 / b.width()).min((rect.height() - 16.0) as f64 / b.height());
    let to = |pt: kurbo::Point| {
        pos2(
            rect.center().x + ((pt.x - b.center().x) * scale) as f32,
            rect.center().y - ((pt.y - b.center().y) * scale) as f32,
        )
    };
    let draw = |paths: &[BezPath], color: Color32, width: f32| {
        for path in paths {
            let mut pts = Vec::new();
            for el in path.elements() {
                match el {
                    PathEl::MoveTo(q) | PathEl::LineTo(q) => pts.push(to(*q)),
                    _ => {}
                }
            }
            if pts.len() > 1 {
                p.add(Shape::closed_line(pts, Stroke::new(width, color)));
            }
        }
    };
    draw(&r.copper, COPPER, 1.2);
    draw(&r.ablate, Color32::from_rgb(0xff, 0xd8, 0x4d), 0.8);
    draw(&r.silk, Color32::from_white_alpha(230), 0.8);
    let br = egui::Rect::from_two_pos(
        to(r.board.origin()),
        to(kurbo::Point::new(r.board.x1, r.board.y1)),
    );
    p.rect_stroke(
        br,
        0.0,
        Stroke::new(1.0, Color32::from_white_alpha(120)),
        egui::StrokeKind::Middle,
    );
    p.text(
        rect.left_bottom() + vec2(8.0, -8.0),
        egui::Align2::LEFT_BOTTOM,
        if d.result.as_ref().is_some_and(|r| !r.silk.is_empty()) {
            tr("copper (orange) · laser outline (yellow) · silkscreen (white)")
        } else {
            tr("copper (orange) · laser outline (yellow)")
        },
        egui::FontId::proportional(11.0),
        Color32::from_white_alpha(200),
    );
}

/// Adds the result to the document: a Fill layer that clears, an optional
/// edge pass, and an optional copper reference layer that isn't cut.
fn add_to_design(app: &mut App) {
    let Some(d) = app.pcb.as_ref() else { return };
    let Some(r) = d.result.as_ref() else { return };
    let spot = d.settings.spot_mm;
    let (edge_pass, reference) = (d.edge_pass, d.copper_reference);
    let ablate = r.ablate.clone();
    let copper = r.copper.clone();
    let silk = r.silk.clone();
    let board = r.board;
    app.checkpoint();

    // Place the board 10 mm in from the origin.
    let place = Affine::translate((10.0, 10.0));
    // The chosen material's settings, if it has them; otherwise the layers
    // keep their defaults for the user to set.
    let mat = app.material();
    let mut new_ids = Vec::new();
    let mut add_layer = |app: &mut App,
                         color: [u8; 3],
                         name: &str,
                         mode: LayerMode,
                         op: beamistry_core::Operation,
                         enabled: bool,
                         paths: &[BezPath]| {
        let layer = app.doc.layer_for_color(color);
        if let Some(l) = app.doc.layer_mut(layer) {
            l.name = name.into();
            l.mode = mode;
            l.enabled = enabled;
            if let Some(s) = mat.as_ref().and_then(|m| m.settings(op)) {
                l.settings = s;
            }
            l.settings.interval_mm = (spot * 0.85).max(0.02);
        }
        // One shape per layer keeps the even-odd fill exact.
        let mut all = BezPath::new();
        for p in paths {
            all.extend(p.iter());
        }
        all.apply_affine(place);
        if let Ok(id) = app.doc.add_shape(layer, all) {
            new_ids.push(id);
        }
    };
    add_layer(
        app,
        PALETTE[9],
        "PCB clear",
        LayerMode::Fill,
        beamistry_core::Operation::Engrave,
        true,
        &ablate,
    );
    if edge_pass {
        add_layer(
            app,
            PALETTE[10],
            "PCB edges",
            LayerMode::Line,
            beamistry_core::Operation::Score,
            true,
            &ablate,
        );
    }
    if reference {
        add_layer(
            app,
            PALETTE[12],
            "PCB copper (reference)",
            LayerMode::Line,
            beamistry_core::Operation::Score,
            false,
            &copper,
        );
    }
    if !silk.is_empty() {
        add_layer(
            app,
            PALETTE[5],
            "PCB silkscreen",
            LayerMode::Fill,
            beamistry_core::Operation::Engrave,
            true,
            &silk,
        );
    }
    // One group: the board's layers move together.
    app.doc.group(&new_ids);
    app.selection = new_ids;
    app.touched();
    app.canvas.fit_requested = true;
    let _ = board.area();
    app.info(tr("PCB added: check the layers, then Prepare."));
}
