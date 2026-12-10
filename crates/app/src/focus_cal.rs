// SPDX-License-Identifier: AGPL-3.0-or-later
//! Focus calibration: find exactly where the laser focuses.
//!
//! With a Z axis: a ladder of short lines, each at a different height,
//! first coarse, then fine around the best one; the winner becomes the
//! machine's focus height.
//!
//! Without one: the slope test. Prop a strip of material on a block so it
//! rises along its length, burn one long line with a scale, and find where
//! the line is thinnest: that point's height is where the laser focuses.

use beamistry_drivers::Command;
use beamistry_plan::{Op, Toolpath};
use egui::{pos2, vec2, Color32, RichText, Stroke, Ui};
use kurbo::{PathEl, Point};

use crate::app::{App, Phase};
use crate::i18n::{tf, tr};
use crate::theme;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Method {
    Ladder,
    Slope,
}

#[derive(Debug, Clone)]
pub struct FocusCal {
    pub method: Method,
    /// Ladder: centre offset, half range and step (mm).
    pub centre: f64,
    pub range: f64,
    pub step: f64,
    pub fine: bool,
    /// Ladder: the offset of the thinnest line.
    pub best: f64,
    pub power: f64,
    pub speed: f64,
    /// Slope: strip length on the bed and how high its far end is propped.
    pub length: f64,
    pub raise: f64,
    /// Slope: where the line is thinnest, mm from the low end.
    pub at: f64,
    /// Slope: Z when the test was burned (machines with Z).
    pub z_at_test: Option<f64>,
    /// Slope: distance from the laser to the bed now (machines without Z).
    pub lens_to_bed: f64,
}

impl FocusCal {
    pub fn new(app: &App) -> Self {
        let z = app.settings.profile().z.present;
        Self {
            method: if z { Method::Ladder } else { Method::Slope },
            centre: 0.0,
            range: 5.0,
            step: 1.0,
            fine: false,
            best: 0.0,
            power: 30.0,
            speed: 1500.0,
            length: 100.0,
            raise: 10.0,
            at: 50.0,
            z_at_test: None,
            lens_to_bed: 0.0,
        }
    }

    fn offsets(&self) -> Vec<f64> {
        let step = self.step.max(0.05);
        let n = (self.range / step).round() as i32;
        (-n..=n)
            .map(|i| ((self.centre + i as f64 * step) * 100.0).round() / 100.0)
            .collect()
    }

    /// Slope: how far above the bed the laser focuses.
    pub fn focus_above_bed(&self) -> f64 {
        if self.length <= 0.0 {
            return 0.0;
        }
        (self.at / self.length).clamp(0.0, 1.0) * self.raise
    }
}

/// The slope test: one long line with a millimetre scale, starting at the
/// low end of the strip.
fn slope_gcode(app: &App, c: &FocusCal) -> String {
    let start = app.world_center_of_bed() - kurbo::Vec2::new(c.length / 2.0, 0.0);
    let power = (c.power / 100.0).clamp(0.0, 1.0);
    let cut = |to: Point| Op::Cut {
        to,
        power,
        speed_mm_min: c.speed,
        color: [0, 0, 0],
    };
    let mut ops = vec![
        Op::Travel { to: start },
        cut(start + kurbo::Vec2::new(c.length, 0.0)),
    ];
    let mut x = 0.0;
    while x <= c.length + 1e-9 {
        let long = (x as i64) % 10 == 0;
        let p = start + kurbo::Vec2::new(x, -2.0);
        ops.push(Op::Travel { to: p });
        ops.push(cut(p + kurbo::Vec2::new(
            0.0,
            if long { -4.0 } else { -2.0 },
        )));
        if long {
            let label = beamistry_core::font::text_path(
                &format!("{x:.0}"),
                p + kurbo::Vec2::new(-1.5, -9.0),
                2.5,
            );
            for el in label.elements() {
                match el {
                    PathEl::MoveTo(q) => ops.push(Op::Travel { to: *q }),
                    PathEl::LineTo(q) => ops.push(cut(*q)),
                    _ => {}
                }
            }
        }
        x += 5.0;
    }
    let tp = Toolpath {
        ops,
        ..Default::default()
    };
    let mut opts = app.gcode_options();
    opts.focus_height_mm = None; // leave Z where it is
    beamistry_gcode::write(&tp, &opts)
}

fn ladder_gcode(app: &App, c: &FocusCal) -> String {
    let prof = app.settings.profile();
    let opts = app.gcode_options();
    let focus = prof.z.focus_z(app.thickness());
    beamistry_gcode::focus_test(&opts, focus, &c.offsets(), c.power, c.speed)
}

/// A side view of the slope set-up: bed, block, propped strip, laser.
fn slope_diagram(ui: &mut Ui, c: &FocusCal) {
    let (r, _) = ui.allocate_exact_size(
        vec2(ui.available_width().min(460.0), 150.0),
        egui::Sense::hover(),
    );
    let p = ui.painter_at(r);
    p.rect_filled(r, theme::card_radius(), theme::bg());
    let bed_y = r.bottom() - 26.0;
    let x0 = r.left() + 40.0;
    let x1 = r.right() - 60.0;
    let rise = 34.0;
    p.line_segment(
        [pos2(r.left() + 16.0, bed_y), pos2(r.right() - 16.0, bed_y)],
        Stroke::new(2.0, theme::muted()),
    );
    p.text(
        pos2((r.left() + r.right()) / 2.0, bed_y + 4.0),
        egui::Align2::CENTER_TOP,
        tr("bed"),
        egui::FontId::proportional(10.5),
        theme::muted(),
    );
    // Block under the far end.
    let block = egui::Rect::from_min_max(pos2(x1 - 6.0, bed_y - rise), pos2(x1 + 20.0, bed_y));
    p.rect_filled(block, 2.0, Color32::from_rgb(0x8c, 0x6a, 0x3f));
    p.text(
        block.center_bottom() + vec2(0.0, 4.0),
        egui::Align2::CENTER_TOP,
        format!("{:.0} mm", c.raise),
        egui::FontId::proportional(10.5),
        theme::text(),
    );
    // The strip.
    let a = pos2(x0, bed_y);
    let b = pos2(x1 + 14.0, bed_y - rise);
    p.line_segment(
        [a, b],
        Stroke::new(5.0, Color32::from_rgb(0xe8, 0xd1, 0xaa)),
    );
    // Where it's thinnest.
    let k = (c.at / c.length.max(1.0)).clamp(0.0, 1.0) as f32;
    let m = a + (b - a) * k;
    // The beam converging on the focus point.
    let focus_y = m.y;
    let lens = pos2(m.x, r.top() + 18.0);
    let half = 14.0;
    p.add(egui::Shape::convex_polygon(
        vec![
            lens + vec2(-half, 0.0),
            lens + vec2(half, 0.0),
            pos2(m.x, focus_y),
        ],
        theme::accent().gamma_multiply(0.25),
        Stroke::NONE,
    ));
    p.rect_filled(
        egui::Rect::from_center_size(lens - vec2(0.0, 8.0), vec2(36.0, 14.0)),
        3.0,
        theme::surface_hi(),
    );
    if theme::glow_on() {
        theme::glow(&p, m, 14.0, theme::accent().gamma_multiply(0.7));
    }
    p.circle_filled(m, 3.0, theme::accent());
    let dim_x = m.x - 24.0;
    p.line_segment(
        [pos2(dim_x, bed_y), pos2(dim_x, focus_y)],
        Stroke::new(1.0, theme::accent()),
    );
    for y in [bed_y, focus_y] {
        p.line_segment(
            [pos2(dim_x - 4.0, y), pos2(dim_x + 4.0, y)],
            Stroke::new(1.0, theme::accent()),
        );
    }
    p.text(
        pos2(dim_x - 6.0, (bed_y + focus_y) / 2.0 - 8.0),
        egui::Align2::RIGHT_CENTER,
        format!("{:.2} mm", c.focus_above_bed()),
        egui::FontId::proportional(11.0),
        theme::accent(),
    );
    p.text(
        m + vec2(0.0, 10.0),
        egui::Align2::CENTER_TOP,
        format!("{:.0}", c.at),
        egui::FontId::proportional(10.5),
        theme::accent(),
    );
}

pub fn window(app: &mut App, ctx: &egui::Context) {
    let Some(mut c) = app.focus_cal.take() else {
        return;
    };
    let mut open = true;
    let prof = app.settings.profile().clone();
    let connected = app.is_connected();
    let z_now = app.status.position.map(|p| p[2]);
    let mut action: Option<&str> = None;
    crate::theme::dialog(ctx, tr("Focus calibration"))
        .open(&mut open)
        .collapsible(false)
        .resizable(false)
        .pivot(egui::Align2::CENTER_CENTER)
        .default_pos(ctx.content_rect().center())
        .show(ctx, |ui| crate::theme::fit_body(ui, |ui| {
            ui.set_width(crate::theme::fit_width(ui.ctx(), 500.0));
            ui.horizontal_wrapped(|ui| {
                ui.selectable_value(&mut c.method, Method::Ladder, tr("Height ladder (Z axis)"));
                ui.selectable_value(&mut c.method, Method::Slope, tr("Slope test (any laser)"));
            });
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                let l = ui.label(tr("Power"));
                ui.add(crate::calc::drag(&mut c.power).range(1.0..=100.0).suffix(" %")).labelled_by(l.id);
                let l = ui.label(tr("Speed"));
                ui.add(crate::calc::drag(&mut c.speed).range(50.0..=20000.0).speed(10.0).suffix(" mm/min")).labelled_by(l.id);
            });
            ui.label(RichText::new(tr("Use a power that marks without cutting through: the thinnest, sharpest line shows the focus.")).small().color(theme::muted()));
            ui.add_space(6.0);
            match c.method {
                Method::Ladder => {
                    if !prof.z.present {
                        ui.label(RichText::new(tr("This needs a Z axis Beamistry can move (Settings › Machine). Use the slope test instead.")).color(theme::warn()));
                        return;
                    }
                    ui.label(tf(
                        "Burns {} short lines, each at a different height around the focus now ({} mm on the bed, plus the material).",
                        &[&c.offsets().len(), &format!("{:.2}", prof.z.focus_height_mm)],
                    ));
                    ui.horizontal_wrapped(|ui| {
                        ui.selectable_value(&mut c.fine, false, tr("Coarse"));
                        ui.selectable_value(&mut c.fine, true, tr("Fine"));
                        if !c.fine {
                            c.range = c.range.max(2.0);
                        }
                        let l = ui.label(tr("Around"));
                        ui.add(crate::calc::drag(&mut c.centre).speed(0.05).suffix(" mm")).labelled_by(l.id);
                        let l = ui.label("±");
                        ui.add(crate::calc::drag(&mut c.range).range(0.2..=15.0).speed(0.1).suffix(" mm")).labelled_by(l.id);
                        let l = ui.label(tr("step"));
                        ui.add(crate::calc::drag(&mut c.step).range(0.05..=5.0).speed(0.05).suffix(" mm")).labelled_by(l.id);
                    });
                    ui.horizontal_wrapped(|ui| {
                        if ui.add_enabled(connected, theme::primary_button(tr("Burn ladder"))).on_disabled_hover_text(tr("Connect to the machine first")).clicked() {
                            action = Some("burn-ladder");
                        }
                        if ui.button(tr("Save G-code…")).clicked() {
                            action = Some("save-ladder");
                        }
                    });
                    ui.add_space(6.0);
                    ui.label(RichText::new(tr("Which line is thinnest and sharpest? Each is labelled with its offset.")).strong());
                    ui.horizontal_wrapped(|ui| {
                        for o in c.offsets() {
                            if ui.selectable_label((c.best - o).abs() < 1e-6, format!("{o:+.2}")).clicked() {
                                c.best = o;
                            }
                        }
                    });
                    ui.horizontal_wrapped(|ui| {
                        if ui
                            .button(tr("Refine around it"))
                            .on_hover_text(tr("A second, finer ladder: ±1 mm in 0.2 mm steps around your pick"))
                            .clicked()
                        {
                            c.centre = c.best;
                            c.range = 1.0;
                            c.step = 0.2;
                            c.fine = true;
                        }
                        let new = prof.z.focus_height_mm + c.best;
                        if ui
                            .add(theme::primary_button(&tf("Save: focus height {} mm", &[&format!("{new:.2}")])))
                            .clicked()
                        {
                            action = Some("save-ladder-result");
                        }
                    });
                }
                Method::Slope => {
                    slope_diagram(ui, &c);
                    ui.label(tr("1. Lay a strip of scrap on the bed under the laser, running left to right. Put a block under its right end, so it rises evenly."));
                    ui.horizontal_wrapped(|ui| {
                        let l = ui.label(tr("Strip length (low end to block)"));
                        ui.add(crate::calc::drag(&mut c.length).range(30.0..=400.0).suffix(" mm")).labelled_by(l.id);
                        let l = ui.label(tr("Block height"));
                        ui.add(crate::calc::drag(&mut c.raise).range(1.0..=60.0).speed(0.1).suffix(" mm")).labelled_by(l.id);
                    });
                    ui.label(tr("2. Burn a line along it, with a scale. It starts at the low end, centred on the bed: move the strip to match (frame it first if you like)."));
                    ui.horizontal_wrapped(|ui| {
                        if ui.add_enabled(connected, theme::primary_button(tr("Burn the line"))).on_disabled_hover_text(tr("Connect to the machine first")).clicked() {
                            action = Some("burn-slope");
                        }
                        if ui.button(tr("Save G-code…")).clicked() {
                            action = Some("save-slope");
                        }
                    });
                    ui.label(tr("3. Where is the line thinnest? Read it off the scale."));
                    ui.horizontal_wrapped(|ui| {
                        let l = ui.label(tr("Thinnest at"));
                        ui.add(egui::Slider::new(&mut c.at, 0.0..=c.length).suffix(" mm")).labelled_by(l.id);
                    });
                    let zf = c.focus_above_bed();
                    ui.label(RichText::new(tf("The laser focuses {} mm above the bed.", &[&format!("{zf:.2}")])).strong().color(theme::accent()));
                    let t = app.thickness();
                    if prof.z.present {
                        let z = c.z_at_test.or(z_now);
                        match z {
                            Some(z) => {
                                let fh = z - zf;
                                ui.label(tf("Z was {} mm during the test, so the bed is in focus at Z {} mm.", &[&format!("{z:.2}"), &format!("{fh:.2}")]));
                                if ui.add(theme::primary_button(&tf("Save: focus height {} mm", &[&format!("{fh:.2}")]))).clicked() {
                                    action = Some("save-slope-result");
                                }
                            }
                            None => {
                                ui.label(RichText::new(tr("Connect so Beamistry knows the Z height of the test.")).color(theme::warn()));
                            }
                        }
                    } else {
                        ui.label(tf(
                            "For {} mm material, set the laser {} mm higher than it is now.",
                            &[&format!("{t:.1}"), &format!("{:+.2}", t - zf)],
                        ));
                        ui.horizontal_wrapped(|ui| {
                            let l = ui.label(tr("Laser to bed now (optional)"));
                            ui.add(crate::calc::drag(&mut c.lens_to_bed).range(0.0..=200.0).speed(0.1).suffix(" mm")).labelled_by(l.id);
                        });
                        if c.lens_to_bed > 0.0 {
                            ui.label(RichText::new(tf(
                                "Focus distance: {} mm from where you measured. Keep that gap to the top of the material.",
                                &[&format!("{:.2}", c.lens_to_bed - zf)],
                            ))
                            .strong());
                        }
                    }
                }
            }
        }));
    let save = |app: &mut App, name: &str, g: String| {
        if let Some(path) = rfd::FileDialog::new()
            .add_filter("G-code", &["gcode", "nc"])
            .set_file_name(name)
            .save_file()
        {
            match std::fs::write(&path, g) {
                Ok(()) => app.info(tr("G-code saved")),
                Err(e) => app.error(tf("Could not write the file: {}", &[&e])),
            }
        }
    };
    let run = |app: &mut App, name: &str, g: String| {
        app.machine.send(Command::RunJob {
            name: name.into(),
            gcode: g,
        });
        app.job_running = true;
        app.job_done = false;
        app.job_started = Some(std::time::Instant::now());
        app.phase = Phase::Run;
    };
    match action {
        Some("burn-ladder") => run(app, "focus_ladder", ladder_gcode(app, &c)),
        Some("save-ladder") => save(app, "focus_ladder.gcode", ladder_gcode(app, &c)),
        Some("burn-slope") => {
            c.z_at_test = z_now;
            run(app, "focus_slope", slope_gcode(app, &c))
        }
        Some("save-slope") => save(app, "focus_slope.gcode", slope_gcode(app, &c)),
        Some("save-ladder-result") => {
            let p = app.settings.profile_mut();
            p.z.focus_height_mm += c.best;
            let v = p.z.focus_height_mm;
            c.centre = 0.0;
            c.best = 0.0;
            app.info(tf("Focus height saved: {} mm.", &[&format!("{v:.2}")]));
        }
        Some("save-slope-result") => {
            if let Some(z) = c.z_at_test.or(z_now) {
                let v = z - c.focus_above_bed();
                app.settings.profile_mut().z.focus_height_mm = v;
                app.info(tf("Focus height saved: {} mm.", &[&format!("{v:.2}")]));
            }
        }
        _ => {}
    }
    if open {
        app.focus_cal = Some(c);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slope_maths_and_ladder_steps() {
        let mut c = FocusCal {
            method: Method::Slope,
            centre: 0.0,
            range: 2.0,
            step: 0.5,
            fine: false,
            best: 0.0,
            power: 20.0,
            speed: 1000.0,
            length: 100.0,
            raise: 10.0,
            at: 35.0,
            z_at_test: None,
            lens_to_bed: 0.0,
        };
        assert!((c.focus_above_bed() - 3.5).abs() < 1e-9);
        assert_eq!(
            c.offsets(),
            vec![-2.0, -1.5, -1.0, -0.5, 0.0, 0.5, 1.0, 1.5, 2.0]
        );
        c.centre = 1.2;
        c.range = 0.4;
        c.step = 0.2;
        assert_eq!(c.offsets(), vec![0.8, 1.0, 1.2, 1.4, 1.6]);
    }
}
