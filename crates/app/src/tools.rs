// SPDX-License-Identifier: GPL-3.0-or-later
//! Tools menu: test patterns for dialling in a machine and material.
//!
//! The material grid and the dot-size test become ordinary designs (one layer
//! per test cell). The focus and raster speed tests are ready-made G-code, as
//! they move Z or stress the machine in ways a design can't express.

use egui::{vec2, DragValue, RichText, Ui};
use openlaser_core::{testgen, LayerMode, Operation};
use openlaser_drivers::Command;

use crate::app::{App, Phase};
use crate::i18n::tr;
use crate::theme;

pub enum ToolDialog {
    Grid(testgen::GridParams),
    Dots {
        from: f64,
        to: f64,
        steps: usize,
        speed: f64,
        power: f64,
    },
    Focus {
        range: f64,
        step: f64,
        speed: f64,
        power: f64,
    },
    Raster {
        speed_min: f64,
        speed_max: f64,
        steps: usize,
        dot_mm: f64,
        power: f64,
    },
}

impl ToolDialog {
    /// Material grid centred on the chosen material's engrave preset.
    pub fn grid(app: &App) -> Self {
        let mut p = testgen::GridParams::default();
        let watts = app.settings.profile().laser_watts;
        if let Some(s) = app
            .material()
            .and_then(|m| m.settings_for(Operation::Engrave, watts, app.thickness()))
        {
            p.speed_min = (s.speed_mm_min * 0.5).round();
            p.speed_max = (s.speed_mm_min * 1.5).round();
            p.power_min = (s.power_pct * 0.5).round().max(5.0);
            p.power_max = (s.power_pct * 1.5).round().min(100.0);
            p.interval_mm = s.interval_mm;
        }
        Self::Grid(p)
    }

    pub fn dots() -> Self {
        Self::Dots {
            from: 0.04,
            to: 0.16,
            steps: 7,
            speed: 1500.0,
            power: 60.0,
        }
    }

    pub fn focus(_app: &App) -> Self {
        Self::Focus {
            range: 3.0,
            step: 0.5,
            speed: 1500.0,
            power: 50.0,
        }
    }

    pub fn raster() -> Self {
        Self::Raster {
            speed_min: 1000.0,
            speed_max: 8000.0,
            steps: 8,
            dot_mm: 0.2,
            power: 40.0,
        }
    }

    fn title(&self) -> &'static str {
        match self {
            Self::Grid(_) => "Material test grid",
            Self::Dots { .. } => "PCB dot-size test",
            Self::Focus { .. } => "Focus test",
            Self::Raster { .. } => "Raster speed test",
        }
    }

    fn help(&self) -> &'static str {
        match self {
            Self::Grid(_) => {
                "Squares at every combination of speed and power, each on its own layer. \
                 Run it on a scrap of the material and copy the best square's settings."
            }
            Self::Dots { .. } => {
                "Filled squares at different line intervals. The largest interval that still \
                 clears the paint completely is about your laser's dot size: enter it as \
                 \"Laser dot size\" in PCB mode."
            }
            Self::Focus { .. } => {
                "Short lines, each with the head at a different height around the current \
                 focus height. The thinnest, sharpest line is in focus: add its offset to the \
                 focus height in Settings › Machine."
            }
            Self::Raster { .. } => {
                "Rows of on/off dots at rising speeds, the hardest pattern to stream. Where the \
                 head stutters or the dots smear, the machine can't keep up: engrave images \
                 slower than that, or with a larger interval. Mostly useful with Klipper."
            }
        }
    }

    /// True for tests that are a design; false for ready-made G-code.
    fn is_design(&self) -> bool {
        matches!(self, Self::Grid(_) | Self::Dots { .. })
    }
}

fn steps(from: f64, to: f64, n: usize) -> Vec<f64> {
    let n = n.max(2);
    (0..n)
        .map(|i| ((from + (to - from) * i as f64 / (n - 1) as f64) * 1000.0).round() / 1000.0)
        .collect()
}

fn row(
    ui: &mut Ui,
    label: &str,
    v: &mut f64,
    range: std::ops::RangeInclusive<f64>,
    speed: f64,
    suffix: &str,
) {
    let lbl = ui.label(label);
    ui.add(DragValue::new(v).range(range).speed(speed).suffix(suffix))
        .labelled_by(lbl.id);
    ui.end_row();
}

fn row_n(ui: &mut Ui, label: &str, v: &mut usize, range: std::ops::RangeInclusive<usize>) {
    let lbl = ui.label(label);
    ui.add(DragValue::new(v).range(range)).labelled_by(lbl.id);
    ui.end_row();
}

fn form(d: &mut ToolDialog, ui: &mut Ui) {
    egui::Grid::new("tool-form")
        .num_columns(2)
        .spacing(vec2(12.0, 8.0))
        .show(ui, |ui| match d {
            ToolDialog::Grid(p) => {
                row(
                    ui,
                    tr("Slowest speed"),
                    &mut p.speed_min,
                    10.0..=60_000.0,
                    10.0,
                    " mm/min",
                );
                row(
                    ui,
                    tr("Fastest speed"),
                    &mut p.speed_max,
                    10.0..=60_000.0,
                    10.0,
                    " mm/min",
                );
                row_n(ui, "Speed steps", &mut p.speed_steps, 1..=10);
                row(
                    ui,
                    tr("Lowest power"),
                    &mut p.power_min,
                    1.0..=100.0,
                    0.5,
                    " %",
                );
                row(
                    ui,
                    tr("Highest power"),
                    &mut p.power_max,
                    1.0..=100.0,
                    0.5,
                    " %",
                );
                row_n(ui, "Power steps", &mut p.power_steps, 1..=10);
                ui.label(tr("Squares"));
                ui.horizontal(|ui| {
                    ui.selectable_value(&mut p.mode, LayerMode::Fill, tr("Filled (engrave)"));
                    ui.selectable_value(&mut p.mode, LayerMode::Line, tr("Outline (cut)"));
                });
                ui.end_row();
                if p.mode == LayerMode::Fill {
                    row(
                        ui,
                        tr("Line interval"),
                        &mut p.interval_mm,
                        0.01..=2.0,
                        0.005,
                        " mm",
                    );
                }
                let lbl = ui.label(tr("Passes"));
                ui.add(DragValue::new(&mut p.passes).range(1..=20))
                    .labelled_by(lbl.id);
                ui.end_row();
                row(
                    ui,
                    tr("Square size"),
                    &mut p.cell_mm,
                    2.0..=50.0,
                    0.5,
                    " mm",
                );
                row(
                    ui,
                    tr("Label power"),
                    &mut p.label_power,
                    1.0..=100.0,
                    0.5,
                    " %",
                );
            }
            ToolDialog::Dots {
                from,
                to,
                steps,
                speed,
                power,
            } => {
                row(ui, tr("Smallest interval"), from, 0.01..=1.0, 0.005, " mm");
                row(ui, tr("Largest interval"), to, 0.01..=1.0, 0.005, " mm");
                row_n(ui, "Squares", steps, 2..=12);
                row(ui, tr("Speed"), speed, 10.0..=60_000.0, 10.0, " mm/min");
                row(ui, tr("Power"), power, 1.0..=100.0, 0.5, " %");
            }
            ToolDialog::Focus {
                range,
                step,
                speed,
                power,
            } => {
                row(ui, tr("Range ±"), range, 0.5..=10.0, 0.1, " mm");
                row(ui, tr("Step"), step, 0.1..=2.0, 0.05, " mm");
                row(ui, tr("Speed"), speed, 10.0..=60_000.0, 10.0, " mm/min");
                row(ui, tr("Power"), power, 1.0..=100.0, 0.5, " %");
            }
            ToolDialog::Raster {
                speed_min,
                speed_max,
                steps,
                dot_mm,
                power,
            } => {
                row(
                    ui,
                    tr("Slowest speed"),
                    speed_min,
                    100.0..=60_000.0,
                    10.0,
                    " mm/min",
                );
                row(
                    ui,
                    tr("Fastest speed"),
                    speed_max,
                    100.0..=60_000.0,
                    10.0,
                    " mm/min",
                );
                row_n(ui, "Rows", steps, 2..=12);
                row(ui, tr("Dot length"), dot_mm, 0.05..=2.0, 0.01, " mm");
                row(ui, tr("Power"), power, 1.0..=100.0, 0.5, " %");
            }
        });
}

/// G-code for the tests that are G-code.
fn gcode(app: &App, d: &ToolDialog) -> Option<String> {
    let opts = app.gcode_options();
    match *d {
        ToolDialog::Focus {
            range,
            step,
            speed,
            power,
        } => {
            let prof = app.settings.profile();
            let focus = prof.z.focus_z(app.thickness());
            let n = (range / step.max(0.05)).round() as i64;
            let offsets: Vec<f64> = (-n..=n).map(|i| i as f64 * step).collect();
            Some(openlaser_gcode::focus_test(
                &opts, focus, &offsets, power, speed,
            ))
        }
        ToolDialog::Raster {
            speed_min,
            speed_max,
            steps: n,
            dot_mm,
            power,
        } => {
            let speeds: Vec<f64> = steps(speed_min, speed_max, n)
                .into_iter()
                .map(f64::round)
                .collect();
            Some(openlaser_gcode::raster_speed_test(
                &opts, &speeds, dot_mm, power,
            ))
        }
        _ => None,
    }
}

fn design(d: &ToolDialog) -> Option<openlaser_core::Document> {
    match d {
        ToolDialog::Grid(p) => Some(testgen::material_grid(p)),
        ToolDialog::Dots {
            from,
            to,
            steps: n,
            speed,
            power,
        } => Some(testgen::dot_test(&steps(*from, *to, *n), *speed, *power)),
        _ => None,
    }
}

pub fn window(app: &mut App, ctx: &egui::Context) {
    let Some(d) = app.tools.as_ref() else { return };
    let title = d.title();
    let mut open = true;
    let mut action: Option<&'static str> = None;
    egui::Window::new(title)
        .open(&mut open)
        .collapsible(false)
        .resizable(false)
        .default_width(420.0)
        .pivot(egui::Align2::CENTER_CENTER)
        .default_pos(ctx.content_rect().center())
        .show(ctx, |ui| {
            let connected = app.is_connected();
            let Some(d) = app.tools.as_mut() else { return };
            ui.label(RichText::new(d.help()).color(theme::muted()));
            ui.add_space(8.0);
            form(d, ui);
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if d.is_design() {
                    if ui
                        .add(egui::Button::new(
                            RichText::new(tr("Add to design")).strong(),
                        ))
                        .clicked()
                    {
                        action = Some("add");
                    }
                } else {
                    if ui
                        .add_enabled(
                            connected,
                            egui::Button::new(RichText::new(tr("Run now")).strong()),
                        )
                        .on_disabled_hover_text(tr("Connect to the machine first"))
                        .clicked()
                    {
                        action = Some("run");
                    }
                    if ui.button(tr("Save G-code…")).clicked() {
                        action = Some("save");
                    }
                }
            });
        });
    match action {
        Some("add") => {
            if let Some(doc) = app.tools.as_ref().and_then(design) {
                app.merge_doc(doc, true);
                app.phase = Phase::Design;
                app.tools = None;
            }
        }
        Some("run") => {
            let name = title.to_string();
            if let Some(g) = app.tools.as_ref().and_then(|d| gcode(app, d)) {
                app.machine.send(Command::RunJob { name, gcode: g });
                app.job_running = true;
                app.job_done = false;
                app.paused = false;
                app.job_started = Some(std::time::Instant::now());
                app.job_estimate_s = 0.0;
                app.phase = Phase::Run;
                app.log(format!("{title} started"));
                app.tools = None;
            }
        }
        Some("save") => {
            if let Some(g) = app.tools.as_ref().and_then(|d| gcode(app, d)) {
                let file = format!("{}.gcode", title.to_lowercase().replace(' ', "_"));
                if let Some(path) = rfd::FileDialog::new()
                    .add_filter("G-code", &["gcode", "nc"])
                    .set_file_name(file)
                    .save_file()
                {
                    match std::fs::write(&path, g) {
                        Ok(()) => app.info(tr("G-code saved")),
                        Err(e) => app.error(format!("Could not write the file: {e}")),
                    }
                }
            }
        }
        _ => {}
    }
    if !open {
        app.tools = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_are_inclusive_and_rounded() {
        assert_eq!(steps(0.04, 0.16, 4), vec![0.04, 0.08, 0.12, 0.16]);
    }

    #[test]
    fn designs_and_gcode_are_produced() {
        assert!(design(&ToolDialog::dots()).is_some());
        assert!(design(&ToolDialog::Grid(Default::default())).is_some());
        assert!(design(&ToolDialog::raster()).is_none());
    }
}
