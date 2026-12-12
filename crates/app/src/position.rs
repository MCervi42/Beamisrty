// SPDX-License-Identifier: AGPL-3.0-or-later
//! Positioning: where the job runs, moving the laser to useful points,
//! framing, and marking the material on the bed.

use beamistry_core::placement::{Anchor, NamedPoint, PlaceMode};

use egui::{pos2, vec2, Color32, Rect, RichText, Sense, Stroke, StrokeKind, Ui};
use kurbo::Point;

use crate::app::App;
use crate::i18n::{tf, tr};
use crate::theme;

/// A 3 × 3 grid of dots on a small box. Returns the dot clicked, if any.
/// `selected` is drawn filled.
pub fn anchor_grid(
    ui: &mut Ui,
    id: &str,
    selected: Option<Anchor>,
    enabled: bool,
) -> Option<Anchor> {
    let size = vec2(96.0, 64.0);
    let (rect, _) = ui.allocate_exact_size(size + vec2(16.0, 16.0), Sense::hover());
    let inner = rect.shrink(8.0);
    let p = ui.painter_at(rect);
    let line = if enabled {
        theme::muted()
    } else {
        theme::border()
    };
    p.rect_stroke(inner, 3.0, Stroke::new(1.2, line), StrokeKind::Middle);
    let mut clicked = None;
    for a in Anchor::ALL {
        let (fx, fy) = a.fractions();
        let c = pos2(
            inner.left() + inner.width() * fx as f32,
            inner.bottom() - inner.height() * fy as f32,
        );
        let hit = Rect::from_center_size(c, vec2(18.0, 18.0));
        let resp = ui
            .interact(
                hit,
                ui.scope_id().with((id, a as u8)),
                if enabled {
                    Sense::click()
                } else {
                    Sense::hover()
                },
            )
            .on_hover_text(tr(a.label()));
        let on = selected == Some(a);
        let hover = resp.hovered() && enabled;
        let r = if on {
            6.0
        } else if hover {
            5.0
        } else {
            3.5
        };
        let fill = if on {
            theme::accent()
        } else if hover {
            theme::text()
        } else {
            line
        };
        p.circle_filled(c, r, fill);
        if resp.clicked() {
            clicked = Some(a);
        }
    }
    clicked
}

fn fmt_point(p: Point) -> String {
    format!("X {:.1}  Y {:.1}", p.x, p.y)
}

/// "Where does the job go?" and moving the laser.
/// How the user places the job (the job itself only knows "as on the bed"
/// or "at a point").
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PlaceMethod {
    /// Where it sits on the canvas.
    #[default]
    AsDrawn,
    /// One of its points at the laser.
    AtLaser,
    /// In a corner or the middle of the bed or material.
    OnBed,
    /// One of its points at typed or saved coordinates.
    Exact,
}

impl PlaceMethod {
    const ALL: [PlaceMethod; 4] = [
        PlaceMethod::AsDrawn,
        PlaceMethod::AtLaser,
        PlaceMethod::OnBed,
        PlaceMethod::Exact,
    ];

    fn label(self) -> &'static str {
        match self {
            PlaceMethod::AsDrawn => "As drawn",
            PlaceMethod::AtLaser => "At the laser",
            PlaceMethod::OnBed => "On the bed",
            PlaceMethod::Exact => "Exact point",
        }
    }

    fn tip(self) -> &'static str {
        match self {
            PlaceMethod::AsDrawn => "The job runs where it sits on the canvas. Put the material under it.",
            PlaceMethod::AtLaser => "Move the laser (with the pointer) to a spot on your material, then put a corner or the middle of the job there. Best for offcuts.",
            PlaceMethod::OnBed => "One click: the job in a corner or the middle of the bed, or of the marked material.",
            PlaceMethod::Exact => "Type where a point of the job goes, or use a saved spot (a jig, a fence corner).",
        }
    }
}

/// One line that says where the job will run.
fn place_summary(app: &App) -> String {
    let pl = &app.settings.placement;
    match (pl.mode, pl.point) {
        (PlaceMode::Bed, _) => tr("Runs where it sits on the canvas.").to_string(),
        (PlaceMode::AtPoint, Some([x, y])) => tf(
            "Its {} at X {} Y {}.",
            &[
                &tr(pl.anchor.label()),
                &format!("{x:.1}"),
                &format!("{y:.1}"),
            ],
        ),
        (PlaceMode::AtPoint, None) => tr("Not placed yet.").to_string(),
    }
}

pub fn placement_card(app: &mut App, ui: &mut Ui) {
    let connected = app.is_connected();
    let laser = app.laser_xy();
    let saved = app.settings.profile().saved_points.clone();
    // The method follows the placement when it was changed elsewhere.
    if app.settings.placement.mode == PlaceMode::Bed {
        app.place_method = PlaceMethod::AsDrawn;
    } else if app.place_method == PlaceMethod::AsDrawn {
        app.place_method = PlaceMethod::Exact;
    }
    theme::card().show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            ui.label(RichText::new(tr("Where does the job go?")).strong());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .small_button(tr("Guide…"))
                    .on_hover_text(tr("A guide: what size of material to use, where to put it, and checking it under the laser."))
                    .clicked()
                {
                    crate::position_guide::open(app);
                }
            });
        });
        ui.label(RichText::new(place_summary(app)).color(theme::accent()));
        ui.add_space(4.0);
        // The four ways, as tabs.
        ui.horizontal_wrapped(|ui| {
            for m in PlaceMethod::ALL {
                if ui
                    .selectable_label(app.place_method == m, tr(m.label()))
                    .on_hover_text(tr(m.tip()))
                    .clicked()
                {
                    app.place_method = m;
                    let pl = &mut app.settings.placement;
                    pl.mode = if m == PlaceMethod::AsDrawn {
                        PlaceMode::Bed
                    } else {
                        PlaceMode::AtPoint
                    };
                    if m == PlaceMethod::AtLaser {
                        if let Some(p) = laser {
                            pl.point = Some([p.x, p.y]);
                        }
                    }
                }
            }
        });
        ui.label(RichText::new(tr(app.place_method.tip())).color(theme::muted()).size(12.0));
        ui.add_space(4.0);
        let job = app.doc.output_bounds();
        let bed = app.settings.profile().bed_rect();
        let material = app.material_rect();
        match app.place_method {
            PlaceMethod::AsDrawn => {}
            PlaceMethod::AtLaser => {
                ui.horizontal(|ui| {
                    let pl = &mut app.settings.placement;
                    let picked = anchor_grid(ui, "at-laser", Some(pl.anchor), true);
                    ui.vertical(|ui| {
                        ui.label(RichText::new(tr("Which point of the job goes at the laser")).size(12.0));
                        if let Some(a) = picked {
                            pl.anchor = a;
                            if let Some(p) = laser {
                                pl.point = Some([p.x, p.y]);
                            }
                        }
                        if ui
                            .add_enabled(laser.is_some(), theme::primary_button(tr("Put it at the laser now")))
                            .on_hover_text(tr("After moving the laser again, press this to follow it."))
                            .on_disabled_hover_text(tr("Connect so Beamistry knows where the laser is"))
                            .clicked()
                        {
                            pl.point = laser.map(|p| [p.x, p.y]);
                        }
                        if let Some(p) = laser {
                            ui.label(RichText::new(tf("Laser now: {}", &[&fmt_point(p)])).monospace().size(11.5).color(theme::muted()));
                        }
                    });
                });
                crate::controls::pointer_row(app, ui);
            }
            PlaceMethod::OnBed => {
                if let Some(j) = job {
                    let pl = &mut app.settings.placement;
                    ui.horizontal(|ui| {
                        let quick = anchor_grid(ui, "quick-place", None, true);
                        ui.vertical(|ui| {
                            ui.label(RichText::new(tr("Click a corner or the middle of the bed")).size(12.0));
                            let mut centre_of = None;
                            ui.horizontal_wrapped(|ui| {
                                if ui.button(tr("Middle of the bed")).clicked() {
                                    centre_of = Some(bed);
                                }
                                if let Some(m) = material {
                                    if ui.button(tr("Middle of the material")).clicked() {
                                        centre_of = Some(m);
                                    }
                                }
                            });
                            if let Some(area) = centre_of {
                                pl.anchor = Anchor::Center;
                                pl.point = Some([area.center().x, area.center().y]);
                            }
                            if let Some(a) = quick {
                                let area = material.unwrap_or(bed);
                                let spot = crate::quickbar::spot_on_bed(area, a, j.size());
                                let p = a.point(spot);
                                pl.anchor = a;
                                pl.point = Some([p.x, p.y]);
                            }
                            if material.is_some() {
                                ui.label(RichText::new(tr("Corners are of the marked material.")).size(11.5).color(theme::muted()));
                            }
                        });
                    });
                }
            }
            PlaceMethod::Exact => {
                let pl = &mut app.settings.placement;
                ui.horizontal(|ui| {
                    if let Some(a) = anchor_grid(ui, "anchor", Some(pl.anchor), true) {
                        pl.anchor = a;
                    }
                    ui.vertical(|ui| {
                        ui.label(
                            RichText::new(tf("The job's {} goes at:", &[&tr(pl.anchor.label())]))
                                .size(12.0),
                        );
                        let mut pt = pl.point.unwrap_or([0.0, 0.0]);
                        let before = pt;
                        ui.horizontal_wrapped(|ui| {
                            ui.label("X");
                            ui.add(crate::calc::drag(&mut pt[0]).speed(0.5).suffix(" mm"));
                            ui.label("Y");
                            ui.add(crate::calc::drag(&mut pt[1]).speed(0.5).suffix(" mm"));
                        });
                        if pt != before {
                            pl.point = Some(pt);
                        }
                        if !saved.is_empty() {
                            ui.menu_button(tr("Saved points"), |ui| {
                                for sp in &saved {
                                    if ui.button(format!("{}  ({:.1}, {:.1})", sp.name, sp.x, sp.y)).clicked() {
                                        pl.point = Some([sp.x, sp.y]);
                                        ui.close();
                                    }
                                }
                            });
                        }
                    });
                });
                save_point_row(app, ui);
            }
        }

        // Moving the laser: rarely needed here, so folded away.
        egui::CollapsingHeader::new(tr("Move the laser to…"))
            .id_salt("move-laser-to")
            .default_open(false)
            .show(ui, |ui| {
                ui.add_enabled_ui(connected && !app.job_running, |ui| {
                    ui.horizontal(|ui| {
                        let target = app.placed_bounds();
                        ui.vertical(|ui| {
                            ui.label(RichText::new(tr("The job's…")).color(theme::muted()).size(12.0));
                            if let Some(a) = anchor_grid(ui, "goto", None, target.is_some()) {
                                if let Some(b) = target {
                                    app.move_to(a.point(b));
                                }
                            }
                        });
                        ui.add_space(6.0);
                        ui.vertical(|ui| {
                            ui.label(RichText::new(tr("Coordinates")).color(theme::muted()).size(12.0));
                            let id = ui.scope_id().with("goto-xy");
                            let mut xy: [f64; 2] = ui.data_mut(|d| d.get_temp(id).unwrap_or([0.0, 0.0]));
                            ui.horizontal_wrapped(|ui| {
                                ui.label("X");
                                ui.add(crate::calc::drag(&mut xy[0]).speed(0.5));
                                ui.label("Y");
                                ui.add(crate::calc::drag(&mut xy[1]).speed(0.5));
                            });
                            ui.data_mut(|d| d.insert_temp(id, xy));
                            if ui.button(tr("Go")).clicked() {
                                app.move_to(Point::new(xy[0], xy[1]));
                            }
                        });
                    });
                });
            });
        ui.label(
            RichText::new(tr("Tip: click a corner or the middle of a shape on the canvas for quick actions there."))
                .color(theme::muted())
                .size(11.5),
        );
    });
}

fn save_point_row(app: &mut App, ui: &mut Ui) {
    let Some([x, y]) = app.settings.placement.point else {
        return;
    };
    let id = ui.scope_id().with("save-point-name");
    let mut name: String = ui.data_mut(|d| d.get_temp(id).unwrap_or_default());
    ui.horizontal(|ui| {
        ui.add(
            egui::TextEdit::singleline(&mut name)
                .hint_text(tr("Name, e.g. Jig corner"))
                .desired_width(140.0),
        );
        if ui
            .add_enabled(!name.trim().is_empty(), egui::Button::new(tr("Save point")))
            .on_hover_text(tr("Keep this spot for later jobs on this machine."))
            .clicked()
        {
            let i = app.settings.active_profile;
            let pts = &mut app.settings.profiles[i].saved_points;
            pts.retain(|p| p.name != name.trim());
            pts.push(NamedPoint {
                name: name.trim().to_string(),
                x,
                y,
            });
            name.clear();
        }
    });
    ui.data_mut(|d| d.insert_temp(id, name));
}

/// Framing and the material area.
pub fn frame_card(app: &mut App, ui: &mut Ui) {
    let can = app.is_connected() && !app.job_running;
    let pointer = app.settings.profile().pointer_power_pct;
    theme::card().show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.label(
            RichText::new(tr("Show where the job will run, on the machine."))
                .color(theme::muted()),
        );
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(can, egui::Button::new(tr("Frame box")))
                .on_hover_text(tr("Go around the job's outline box."))
                .clicked()
            {
                app.frame();
            }
            if ui
                .add_enabled(can, egui::Button::new(tr("Trace outline")))
                .on_hover_text(tr("Go around the real shape of the job (round jobs, angled parts)."))
                .clicked()
            {
                app.frame_outline();
            }
        });
        if pointer > 0.0 {
            ui.checkbox(
                &mut app.frame_pointer,
                tf("Visible pointer ({} % power)", &[&format!("{pointer:.1}")]),
            )
            .on_hover_text(tr("The laser stays on at very low power so you can see the path. It may mark light materials."));
        } else {
            ui.label(
                RichText::new(tr("Frames with the laser off. A visible low-power pointer can be set in Settings › Machine."))
                    .color(theme::muted())
                    .size(11.5),
            );
        }
        ui.horizontal_wrapped(|ui| {
            let l = ui.label(tr("Framing speed"));
            ui.add(
                crate::calc::drag(&mut app.settings.profile_mut().frame_speed_mm_min)
                    .range(60.0..=30_000.0)
                    .speed(20.0)
                    .suffix(" mm/min"),
            )
            .labelled_by(l.id)
            .on_hover_text(tr("How fast the head goes round the job while framing. Slower makes the pointer's line easier to follow."));
        });
        if let Some(p) = app.material_problem() {
            ui.label(RichText::new(p).color(theme::warn()));
        }

        ui.separator();
        ui.label(RichText::new(tr("Material on the bed")).strong());
        let laser = app.laser_xy();
        let area = app.settings.material_area;
        match app.material_rect() {
            Some(m) => {
                ui.label(
                    RichText::new(format!(
                        "{:.1} × {:.1} mm, from ({:.1}, {:.1})",
                        m.width(),
                        m.height(),
                        m.x0,
                        m.y0
                    ))
                    .color(theme::muted()),
                );
            }
            None => {
                ui.label(
                    RichText::new(tr("Not marked. Mark two opposite corners to see the material on the canvas and check the job fits."))
                        .color(theme::muted())
                        .size(12.0),
                );
            }
        }
        ui.horizontal_wrapped(|ui| {
            let corner = |a: Option<[f64; 4]>, first: bool, p: Point| -> [f64; 4] {
                match (a, first) {
                    (Some([_, _, x1, y1]), true) => [p.x, p.y, x1, y1],
                    (Some([x0, y0, _, _]), false) => [x0, y0, p.x, p.y],
                    (None, _) => [p.x, p.y, p.x, p.y],
                }
            };
            if ui
                .add_enabled(laser.is_some(), egui::Button::new(tr("Corner 1 = laser")))
                .on_disabled_hover_text(tr("Connect so Beamistry knows where the laser is"))
                .clicked()
            {
                app.settings.material_area = Some(corner(area, true, laser.unwrap_or_default()));
            }
            if ui
                .add_enabled(laser.is_some(), egui::Button::new(tr("Corner 2 = laser")))
                .clicked()
            {
                app.settings.material_area = Some(corner(area, false, laser.unwrap_or_default()));
            }
            if ui
                .add_enabled(can && area.is_some(), egui::Button::new(tr("Frame material")))
                .clicked()
            {
                app.frame_material();
            }
            if area.is_some() && ui.small_button(tr("Clear")).clicked() {
                app.settings.material_area = None;
            }
        });
    });
}

/// Canvas overlays in Prepare and Run: material, saved points, where the
/// job's anchor goes, and where the laser starts.
/// The material area, drawn under the job.
pub fn draw_material(app: &App, p: &egui::Painter, r: Rect) {
    let v = app.view;
    if let Some(m) = app.material_rect() {
        let a = v.to_screen(r, Point::new(m.x0, m.y1));
        let b = v.to_screen(r, Point::new(m.x1, m.y0));
        let rect = Rect::from_two_pos(a, b);
        p.rect_filled(
            rect,
            0.0,
            Color32::from_rgba_unmultiplied(196, 160, 110, 40),
        );
        p.rect_stroke(
            rect,
            0.0,
            Stroke::new(1.2, Color32::from_rgb(160, 120, 70)),
            StrokeKind::Middle,
        );
        p.text(
            rect.left_bottom() + vec2(4.0, -3.0),
            egui::Align2::LEFT_BOTTOM,
            crate::i18n::tf(
                "Material {} × {} mm",
                &[&format!("{:.0}", m.width()), &format!("{:.0}", m.height())],
            ),
            egui::FontId::proportional(11.5),
            Color32::from_rgb(140, 100, 50),
        );
    }
}

/// Canvas overlays in Prepare and Run: saved points, where the job's
/// anchor goes, and where the laser starts.
pub fn draw_overlays(app: &mut App, p: &egui::Painter, r: Rect) {
    let v = app.view;
    let font = egui::FontId::proportional(11.5);
    for sp in &app.settings.profile().saved_points {
        let c = v.to_screen(r, Point::new(sp.x, sp.y));
        p.line_segment([c, c - vec2(0.0, 14.0)], Stroke::new(1.2, theme::muted()));
        p.add(egui::Shape::convex_polygon(
            vec![
                c - vec2(0.0, 14.0),
                c - vec2(-9.0, 11.0),
                c - vec2(0.0, 8.0),
            ],
            theme::muted(),
            Stroke::NONE,
        ));
        theme::text_elided(
            p,
            c + vec2(4.0, -16.0),
            egui::Align2::LEFT_BOTTOM,
            &sp.name,
            font.clone(),
            theme::muted(),
            180.0,
        );
    }
    let pl = app.settings.placement;
    if pl.mode == PlaceMode::AtPoint {
        if let Some([x, y]) = pl.point {
            let c = v.to_screen(r, Point::new(x, y));
            let s = Stroke::new(1.5, theme::accent());
            p.line_segment([c - vec2(12.0, 0.0), c + vec2(12.0, 0.0)], s);
            p.line_segment([c - vec2(0.0, 12.0), c + vec2(0.0, 12.0)], s);
            p.circle_stroke(c, 6.0, s);
        } else if app.doc.output_bounds().is_some() {
            p.text(
                r.center_top() + vec2(0.0, 14.0),
                egui::Align2::CENTER_TOP,
                tr("Choose where the job goes (Position)"),
                egui::FontId::proportional(14.0),
                theme::warn(),
            );
        }
    }
    // Where the laser first fires.
    if let Some(off) = app.job_offset() {
        if let Some(start) = beamistry_plan::first_burn(&app.planned().toolpath) {
            let c = v.to_screen(r, start + off);
            p.circle_filled(c, 5.0, theme::ok());
            p.circle_stroke(c, 9.0, Stroke::new(1.2, theme::ok()));
            p.text(
                c + vec2(11.0, -2.0),
                egui::Align2::LEFT_BOTTOM,
                tr("Laser starts here"),
                font,
                theme::ok(),
            );
        }
    }
}

/// Right-click menu on the canvas in Prepare and Run.
pub fn canvas_menu(app: &mut App, ui: &mut Ui, at: Point) {
    if let Some(k) = app.canvas.menu_point.clone() {
        if crate::bed_points::menu(app, ui, &k) {
            ui.close();
        }
        return;
    }
    ui.label(
        RichText::new(fmt_point(at))
            .monospace()
            .color(theme::muted()),
    );
    if app.phase == crate::app::Phase::Design {
        let has_sel = !app.selection.is_empty();
        ui.horizontal(|ui| {
            if ui
                .add_enabled(has_sel, egui::Button::new(crate::i18n::clip_cut()))
                .clicked()
            {
                app.cut_selection();
                ui.ctx().copy_text(tr("Beamistry shapes").into());
                ui.close();
            }
            if ui
                .add_enabled(has_sel, egui::Button::new(tr("Copy")))
                .clicked()
            {
                app.copy_selection();
                ui.ctx().copy_text(tr("Beamistry shapes").into());
                ui.close();
            }
            if ui
                .add_enabled(
                    !app.clipboard.is_empty(),
                    egui::Button::new(tr("Paste here")),
                )
                .clicked()
            {
                app.paste_at(at);
                ui.close();
            }
        });
        if has_sel {
            if ui.button(tr("Duplicate")).clicked() {
                app.duplicate_selection();
                ui.close();
            }
            if app.selection_grouped() {
                if ui.button(tr("Ungroup")).clicked() {
                    app.ungroup_selection();
                    ui.close();
                }
            } else if app.selection.len() >= 2 && ui.button(tr("Group")).clicked() {
                app.group_selection();
                ui.close();
            }
            if ui.button(tr("Matrix…")).clicked() {
                app.edit.array = Some(Default::default());
                ui.close();
            }
            if ui.button(tr("Delete")).clicked() {
                app.delete_selection();
                ui.close();
            }
        }
        ui.separator();
    }
    let can = app.is_connected() && !app.job_running;
    if ui
        .add_enabled(can, egui::Button::new(tr("Move the laser here")))
        .clicked()
    {
        app.move_to(at);
        ui.close();
    }
    let anchor = app.settings.placement.anchor;
    if ui
        .button(tf("Put the job's {} here", &[&tr(anchor.label())]))
        .clicked()
    {
        app.settings.placement.mode = PlaceMode::AtPoint;
        app.settings.placement.point = Some([at.x, at.y]);
        ui.close();
    }
    ui.separator();
    let area = app.settings.material_area;
    if ui.button(tr("Material corner 1 here")).clicked() {
        app.settings.material_area = Some(match area {
            Some([_, _, x1, y1]) => [at.x, at.y, x1, y1],
            None => [at.x, at.y, at.x, at.y],
        });
        ui.close();
    }
    if ui.button(tr("Material corner 2 here")).clicked() {
        app.settings.material_area = Some(match area {
            Some([x0, y0, _, _]) => [x0, y0, at.x, at.y],
            None => [at.x, at.y, at.x, at.y],
        });
        ui.close();
    }
}
