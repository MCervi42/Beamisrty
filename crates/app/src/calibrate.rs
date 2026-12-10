// SPDX-License-Identifier: AGPL-3.0-or-later
//! Laser offset calibration: where does the beam land compared with where
//! the machine thinks it is? On a printer with a swapped-in laser head the
//! answer is rarely "exactly where the nozzle was".
//!
//! 1. With the print head fitted, move to a point and mark it (nozzle on
//!    masking tape). 2. Fit the laser and burn a target with millimetre
//!    scales at the same point. 3. Read where the mark sits on the scales.

use beamistry_core::{Document, LayerMode, PALETTE};
use beamistry_drivers::Command;
use egui::{RichText, Ui};
use kurbo::Affine;

use crate::app::{App, Phase};
use crate::i18n::{tf, tr};
use crate::theme;

#[derive(Debug, Clone)]
pub struct OffsetCal {
    pub x: f64,
    pub y: f64,
    pub power: f64,
    pub speed: f64,
    /// Where the mark sits on the target's scales, mm (right and up are +).
    pub mark_x: f64,
    pub mark_y: f64,
}

impl OffsetCal {
    pub fn new(app: &App) -> Self {
        let c = app.world_center_of_bed();
        Self {
            x: c.x.round(),
            y: c.y.round(),
            power: 25.0,
            speed: 1200.0,
            mark_x: 0.0,
            mark_y: 0.0,
        }
    }

    /// The offset this measurement gives: the beam is where the mark isn't.
    pub fn result(&self) -> [f64; 2] {
        [-self.mark_x, -self.mark_y]
    }
}

/// G-code that burns the target at (x, y) with no offset applied.
fn target_gcode(app: &App, c: &OffsetCal) -> String {
    let mut doc = Document::new();
    let l = doc.layer_for_color(PALETTE[0]);
    if let Some(layer) = doc.layer_mut(l) {
        layer.mode = LayerMode::Line;
        layer.settings.power_pct = c.power;
        layer.settings.speed_mm_min = c.speed;
        layer.settings.passes = 1;
    }
    let mut p = beamistry_core::make::offset_target();
    p.apply_affine(Affine::translate((c.x, c.y)));
    let _ = doc.add_shape(l, p);
    let tp = beamistry_plan::plan(&doc, &beamistry_plan::PlanOptions::default());
    let mut opts = app.gcode_options();
    opts.laser_offset = [0.0, 0.0];
    beamistry_gcode::write(&tp, &opts)
}

fn step(ui: &mut Ui, n: u32, title: &str, body: &str) {
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(egui::vec2(22.0, 22.0), egui::Sense::hover());
        ui.painter()
            .circle_filled(r.center(), 10.0, theme::accent());
        ui.painter().text(
            r.center(),
            egui::Align2::CENTER_CENTER,
            n.to_string(),
            egui::FontId::proportional(12.0),
            theme::accent_text(),
        );
        ui.label(RichText::new(title).strong());
    });
    ui.label(RichText::new(body).color(theme::muted()));
}

pub fn window(app: &mut App, ctx: &egui::Context) {
    let Some(mut c) = app.offset_cal.take() else {
        return;
    };
    let mut open = true;
    let connected = app.is_connected();
    let current = app.settings.profile().laser_offset_mm;
    let mut action = None;
    crate::theme::dialog(ctx, tr("Laser offset"))
        .open(&mut open)
        .pivot(egui::Align2::CENTER_CENTER)
        .default_pos(ctx.content_rect().center())
        .collapsible(false)
        .resizable(false)
        .default_width(460.0)
        .show(ctx, |ui| crate::theme::fit_body(ui, |ui| {
            ui.label(tf("Now: X {} mm, Y {} mm", &[&format!("{:+.2}", current[0]), &format!("{:+.2}", current[1])]));
            ui.add_space(8.0);
            step(ui, 1, tr("Mark the point with the print head"), tr("With the print head fitted, move to the point. Lower the nozzle onto masking tape (or push a pin through paper) to leave a small mark."));
            ui.horizontal_wrapped(|ui| {
                let l = ui.label("X");
                ui.add(crate::calc::drag(&mut c.x).speed(1.0).suffix(" mm")).labelled_by(l.id);
                let l = ui.label("Y");
                ui.add(crate::calc::drag(&mut c.y).speed(1.0).suffix(" mm")).labelled_by(l.id);
                if ui.add_enabled(connected, egui::Button::new(tr("Move there"))).on_disabled_hover_text(tr("Connect to the machine first")).clicked() {
                    action = Some("move");
                }
            });
            ui.add_space(8.0);
            step(ui, 2, tr("Burn the target with the laser"), tr("Fit the laser head and burn the target at the same point. It's a cross with millimetre scales; keep the mark visible (low power on tape is enough)."));
            ui.horizontal_wrapped(|ui| {
                let l = ui.label(tr("Power"));
                ui.add(crate::calc::drag(&mut c.power).range(1.0..=100.0).suffix(" %")).labelled_by(l.id);
                let l = ui.label(tr("Speed"));
                ui.add(crate::calc::drag(&mut c.speed).range(50.0..=20000.0).speed(10.0).suffix(" mm/min")).labelled_by(l.id);
            });
            ui.horizontal_wrapped(|ui| {
                if ui.add_enabled(connected, theme::primary_button(tr("Burn target"))).on_disabled_hover_text(tr("Connect to the machine first")).clicked() {
                    action = Some("burn");
                }
                if ui.button(tr("Save G-code…")).clicked() {
                    action = Some("save");
                }
            });
            ui.add_space(8.0);
            step(ui, 3, tr("Read where the mark is"), tr("Find the nozzle mark on the scales: how far right (or left, minus) and up (or down, minus) of the cross's centre is it?"));
            ui.horizontal_wrapped(|ui| {
                let l = ui.label(tr("Mark at X"));
                ui.add(crate::calc::drag(&mut c.mark_x).range(-12.0..=12.0).speed(0.05).suffix(" mm")).labelled_by(l.id);
                let l = ui.label("Y");
                ui.add(crate::calc::drag(&mut c.mark_y).range(-12.0..=12.0).speed(0.05).suffix(" mm")).labelled_by(l.id);
            });
            let r = c.result();
            ui.label(RichText::new(tf("Laser offset: X {} mm, Y {} mm", &[&format!("{:+.2}", r[0]), &format!("{:+.2}", r[1])])).strong().color(theme::accent()));
            ui.horizontal_wrapped(|ui| {
                if ui.add(theme::primary_button(tr("Save offset"))).clicked() {
                    action = Some("apply");
                }
                if ui.button(tr("Reset to 0")).clicked() {
                    action = Some("reset");
                }
            });
            ui.label(RichText::new(tr("Jobs, framing and moves then send the machine to where the beam lands where you drew. With a toolchanger that already has tool offsets set in Klipper, leave this at 0.")).small().color(theme::muted()));
        }));
    match action {
        Some("move") => {
            let f = app.settings.profile().travel_speed_mm_min;
            app.machine.send(Command::RunLines(format!(
                "G90\nG0 X{:.3} Y{:.3} F{f:.0}",
                c.x, c.y
            )));
        }
        Some("burn") => {
            let g = target_gcode(app, &c);
            app.machine.send(Command::RunJob {
                name: "laser_offset_target".into(),
                gcode: g,
            });
            app.job_running = true;
            app.job_done = false;
            app.job_started = Some(std::time::Instant::now());
            app.phase = Phase::Run;
        }
        Some("save") => {
            let g = target_gcode(app, &c);
            if let Some(path) = rfd::FileDialog::new()
                .add_filter("G-code", &["gcode", "nc"])
                .set_file_name("laser_offset_target.gcode")
                .save_file()
            {
                match std::fs::write(&path, g) {
                    Ok(()) => app.info(tr("G-code saved")),
                    Err(e) => app.error(tf("Could not write the file: {}", &[&e])),
                }
            }
        }
        Some("apply") => {
            app.settings.profile_mut().laser_offset_mm = c.result();
            app.info(tr("Laser offset saved."));
        }
        Some("reset") => {
            app.settings.profile_mut().laser_offset_mm = [0.0, 0.0];
            c.mark_x = 0.0;
            c.mark_y = 0.0;
        }
        _ => {}
    }
    if open {
        app.offset_cal = Some(c);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mark_right_and_up_means_beam_left_and_down() {
        let c = OffsetCal {
            x: 0.0,
            y: 0.0,
            power: 10.0,
            speed: 1000.0,
            mark_x: 3.5,
            mark_y: -1.0,
        };
        assert_eq!(c.result(), [-3.5, 1.0]);
    }
}
