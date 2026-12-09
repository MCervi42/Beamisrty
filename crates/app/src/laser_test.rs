// SPDX-License-Identifier: AGPL-3.0-or-later
//! Laser test: fire the laser on purpose, at a power you choose, to check
//! it works, find the spot, or see how a material reacts. Two ways:
//!
//! - **Dot:** the head stays still and the laser fires for a short time.
//! - **Line:** the head moves a few millimetres with the laser on (some GRBL
//!   boards in laser mode only fire while moving, so this works everywhere).
//!
//! Firing needs a tick that the user is protected and something safe is
//! under the head. The G-code that will be sent is shown.

use egui::{vec2, RichText, Ui};

use beamistry_core::Firmware;

use crate::app::App;
use crate::i18n::{tf, tr};
use crate::theme;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Dot,
    Line,
    /// Stays on at a low power until turned off: for finding points.
    Pointer,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dir {
    PlusX,
    MinusX,
    PlusY,
    MinusY,
}

#[derive(Debug, Clone)]
pub struct LaserTest {
    pub kind: Kind,
    /// 0–100 %.
    pub power: f64,
    pub dot_ms: f64,
    pub line_mm: f64,
    pub line_speed: f64,
    pub dir: Dir,
    pub air: bool,
    /// The user confirmed glasses and a safe surface (each time it opens).
    pub safe: bool,
    pub show_code: bool,
    /// Pointer: turns itself off after this many minutes.
    pub pointer_minutes: f64,
}

impl Default for LaserTest {
    fn default() -> Self {
        Self {
            kind: Kind::Dot,
            power: 5.0,
            dot_ms: 200.0,
            line_mm: 10.0,
            line_speed: 600.0,
            dir: Dir::PlusX,
            air: false,
            safe: false,
            show_code: false,
            pointer_minutes: 5.0,
        }
    }
}

/// Longest dot: a test, not a job.
pub const MAX_DOT_MS: f64 = 3000.0;
/// The pointer stays at low power: enough to see, too little to burn most
/// things.
pub const MAX_POINTER_POWER: f64 = 5.0;

/// An S value with up to two decimals: low powers like 0.2 % of S255 must
/// not round to the same whole number (Klipper and GRBL take decimals).
pub fn s_value(power_pct: f64, s_max: f64) -> String {
    let s = format!("{:.2}", power_pct / 100.0 * s_max);
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s.is_empty() || s == "-0" {
        "0".into()
    } else {
        s.to_string()
    }
}

/// A power for labels: "0.2 %", "5 %".
pub fn pct_label(p: f64) -> String {
    let s = format!("{p:.1}");
    format!("{} %", s.trim_end_matches('0').trim_end_matches('.'))
}

/// The pointer's G-code: laser on at a low power (stays on).
pub fn pointer_on_gcode(power: f64, firmware: Firmware, s_max: f64) -> String {
    let s = s_value(power.clamp(0.1, MAX_POINTER_POWER), s_max);
    if firmware == Firmware::Klipper {
        format!("OPENLASER_POWER STATE=1\nM3 S{s}")
    } else {
        // GRBL: G1 mode; in laser mode ($32=1) some boards still only light
        // it while moving.
        format!("G1 F1000\nM3 S{s}")
    }
}

/// Turns the laser off: after a test, the pointer, or any time.
pub fn off_gcode(firmware: Firmware) -> &'static str {
    if firmware == Firmware::Klipper {
        "M5\nOPENLASER_POWER STATE=0"
    } else {
        "M5"
    }
}

pub fn open(app: &mut App) {
    let mut t = app.laser_test.take().unwrap_or_default();
    t.safe = false;
    app.laser_test = Some(t);
}

/// The G-code for one test.
pub fn gcode(
    t: &LaserTest,
    firmware: Firmware,
    s_max: f64,
    air_on: &[String],
    air_off: &[String],
) -> String {
    let s = s_value(t.power.clamp(0.0, 100.0), s_max);
    let mut g = Vec::<String>::new();
    let klipper = firmware == Firmware::Klipper;
    if klipper {
        g.push("OPENLASER_POWER STATE=1".into());
    }
    if t.air {
        g.extend(air_on.iter().cloned());
    }
    match t.kind {
        Kind::Dot => {
            let ms = t.dot_ms.clamp(10.0, MAX_DOT_MS);
            if klipper {
                g.push(format!("M3 S{s}"));
                g.push(format!("G4 P{ms:.0}"));
            } else {
                // GRBL: G1 mode so laser mode keeps the beam on; G4 in seconds.
                g.push("G1 F1000".into());
                g.push(format!("M3 S{s}"));
                g.push(format!("G4 P{:.3}", ms / 1000.0));
            }
            g.push("M5".into());
        }
        Kind::Pointer => {
            return pointer_on_gcode(t.power, firmware, s_max);
        }
        Kind::Line => {
            let d = t.line_mm.clamp(1.0, 100.0);
            let (dx, dy) = match t.dir {
                Dir::PlusX => (d, 0.0),
                Dir::MinusX => (-d, 0.0),
                Dir::PlusY => (0.0, d),
                Dir::MinusY => (0.0, -d),
            };
            g.push("G91".into());
            g.push(format!("M3 S{s}"));
            g.push(format!(
                "G1 X{dx:.3} Y{dy:.3} F{:.0}",
                t.line_speed.max(10.0)
            ));
            g.push("M5".into());
            g.push("G90".into());
        }
    }
    if t.air {
        g.extend(air_off.iter().cloned());
    }
    if klipper {
        g.push("OPENLASER_POWER STATE=0".into());
    }
    g.join("\n")
}

/// Turns the laser off now.
fn laser_off(app: &mut App) {
    app.laser_off_now();
}

pub fn window(app: &mut App, ctx: &egui::Context) {
    let Some(mut t) = app.laser_test.take() else {
        return;
    };
    let mut open = true;
    theme::dialog(ctx, tr("Laser test"))
        .open(&mut open)
        .show(ctx, |ui| {
            ui.set_max_width(theme::fit_width(ctx, 440.0));
            theme::fit_body(ui, |ui| body(app, &mut t, ui));
        });
    if open {
        app.laser_test = Some(t);
    }
}

fn body(app: &mut App, t: &mut LaserTest, ui: &mut Ui) {
    let prof = app.settings.profile().clone();
    let mut opts = app.gcode_options();
    // Klipper's air assist pin is switched by the job macros; here directly.
    if opts.air_on.is_empty()
        && prof
            .klipper
            .as_ref()
            .is_some_and(|k| !k.air_assist_pin.trim().is_empty())
    {
        opts.air_on = vec!["SET_PIN PIN=openlaser_air VALUE=1".into()];
        opts.air_off = vec!["SET_PIN PIN=openlaser_air VALUE=0".into()];
    }
    ui.add(
        egui::Label::new(
            RichText::new(tr(
                "Fire the laser on purpose to check it works, find the spot, or see how a material reacts. Start low.",
            ))
            .color(theme::muted()),
        )
        .wrap(),
    );
    ui.add_space(8.0);
    // Dot or line, as pictures.
    {
        let dot = |p: &egui::Painter, r: egui::Rect| {
            let c = r.center();
            theme::glow(p, c, 14.0, theme::accent().gamma_multiply(0.6));
            p.circle_filled(c, 3.0, egui::Color32::from_rgb(255, 236, 214));
            p.line_segment(
                [egui::pos2(c.x, r.top()), c],
                egui::Stroke::new(1.5, theme::accent()),
            );
        };
        let line = |p: &egui::Painter, r: egui::Rect| {
            let (a, b) = (
                egui::pos2(r.left() + 8.0, r.center().y),
                egui::pos2(r.right() - 8.0, r.center().y),
            );
            p.line_segment([a, b], egui::Stroke::new(2.5, theme::accent()));
            p.line_segment(
                [egui::pos2(b.x, r.top()), b],
                egui::Stroke::new(1.5, theme::accent().gamma_multiply(0.8)),
            );
            theme::glow(p, b, 10.0, theme::accent().gamma_multiply(0.6));
        };
        let pointer = |p: &egui::Painter, r: egui::Rect| {
            let c = r.center();
            p.circle_stroke(
                c,
                9.0,
                egui::Stroke::new(1.0, theme::accent().gamma_multiply(0.5)),
            );
            p.circle_filled(c, 2.0, theme::accent());
            for (a, b) in [
                ((-16.0, 0.0), (-11.0, 0.0)),
                ((11.0, 0.0), (16.0, 0.0)),
                ((0.0, -16.0), (0.0, -11.0)),
                ((0.0, 11.0), (0.0, 16.0)),
            ] {
                p.line_segment(
                    [c + vec2(a.0, a.1), c + vec2(b.0, b.1)],
                    egui::Stroke::new(1.0, theme::accent()),
                );
            }
        };
        let items: [(bool, crate::illustrate::Draw, &str, &str); 3] = [
            (
                t.kind == Kind::Dot,
                &dot,
                tr("Dot"),
                tr("The head stays still; the laser fires briefly"),
            ),
            (
                t.kind == Kind::Line,
                &line,
                tr("Line"),
                tr("The head moves a little with the laser on"),
            ),
            (
                t.kind == Kind::Pointer,
                &pointer,
                tr("Pointer"),
                tr("Stays on at a tiny power while you jog: for finding points"),
            ),
        ];
        match crate::illustrate::tiles(ui, 150.0, &items) {
            Some(0) => t.kind = Kind::Dot,
            Some(1) => t.kind = Kind::Line,
            Some(2) => {
                t.kind = Kind::Pointer;
                t.power = t.power.clamp(0.1, 0.5);
            }
            _ => {}
        }
    }
    egui::Grid::new("laser-test")
        .num_columns(2)
        .spacing(vec2(12.0, 8.0))
        .show(ui, |ui| {
            ui.label(tr("Power"));
            ui.horizontal(|ui| {
                let max = if t.kind == Kind::Pointer {
                    MAX_POINTER_POWER
                } else {
                    100.0
                };
                ui.add(
                    egui::Slider::new(&mut t.power, 0.1..=max)
                        .logarithmic(true)
                        .suffix(" %")
                        .max_decimals(1)
                        .min_decimals(1),
                );
            });
            ui.end_row();
            ui.label("");
            ui.horizontal_wrapped(|ui| {
                let presets: &[f64] = if t.kind == Kind::Pointer {
                    &[0.2, 0.5, 1.0, 2.0, 5.0]
                } else {
                    &[0.5, 1.0, 5.0, 10.0, 25.0, 50.0, 100.0]
                };
                for &p in presets {
                    if ui
                        .selectable_label((t.power - p).abs() < 0.01, pct_label(p))
                        .clicked()
                    {
                        t.power = p;
                    }
                }
            });
            ui.end_row();
            ui.label("");
            ui.label(
                RichText::new(tf(
                    "S{} of {}",
                    &[&s_value(t.power, prof.s_max), &format!("{:.0}", prof.s_max)],
                ))
                .size(12.0)
                .color(theme::muted()),
            );
            ui.end_row();
            match t.kind {
                Kind::Dot => {
                    ui.label(tr("Time"));
                    ui.add(
                        egui::DragValue::new(&mut t.dot_ms)
                            .range(10.0..=MAX_DOT_MS)
                            .speed(5.0)
                            .suffix(" ms"),
                    );
                    ui.end_row();
                }
                Kind::Pointer => {
                    ui.label(tr("Turns off after"));
                    ui.add(
                        egui::DragValue::new(&mut t.pointer_minutes)
                            .range(0.5..=30.0)
                            .speed(0.1)
                            .suffix(" min"),
                    );
                    ui.end_row();
                }
                Kind::Line => {
                    ui.label(tr("Length"));
                    ui.add(
                        egui::DragValue::new(&mut t.line_mm)
                            .range(1.0..=100.0)
                            .speed(0.5)
                            .suffix(" mm"),
                    );
                    ui.end_row();
                    ui.label(tr("Speed"));
                    ui.add(
                        egui::DragValue::new(&mut t.line_speed)
                            .range(10.0..=20000.0)
                            .speed(10.0)
                            .suffix(" mm/min"),
                    );
                    ui.end_row();
                    ui.label(tr("Direction"));
                    ui.horizontal_wrapped(|ui| {
                        ui.selectable_value(&mut t.dir, Dir::PlusX, "+X");
                        ui.selectable_value(&mut t.dir, Dir::MinusX, "-X");
                        ui.selectable_value(&mut t.dir, Dir::PlusY, "+Y");
                        ui.selectable_value(&mut t.dir, Dir::MinusY, "-Y");
                    });
                    ui.end_row();
                }
            }
            if !opts.air_on.is_empty() {
                ui.label(tr("Air assist"));
                ui.checkbox(&mut t.air, tr("On during the test"));
                ui.end_row();
            }
        });
    ui.add_space(8.0);
    // What stops firing.
    let blocker: Option<&str> = if !app.is_connected() {
        Some(tr("Connect to the machine first."))
    } else if app.job_running {
        Some(tr("A job is running."))
    } else if app.swappable_head() && !app.laser_config_loaded() {
        Some(tr(
            "The printer is in printer mode: switch it to laser mode first (Device page › Head).",
        ))
    } else if t.kind == Kind::Line
        && app
            .status
            .homed
            .as_deref()
            .is_some_and(|h| !h.contains('x') || !h.contains('y'))
        && prof.firmware == Firmware::Klipper
    {
        Some(tr("Home X and Y first: Klipper only moves homed axes."))
    } else {
        None
    };
    egui::Frame::new()
        .fill(theme::warn().gamma_multiply(0.12))
        .corner_radius(6)
        .inner_margin(8)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.checkbox(
                &mut t.safe,
                tr("I'm wearing laser glasses, and something safe to mark is under the head (focus at the material's height)."),
            );
        });
    ui.add_space(8.0);
    let code = gcode(t, prof.firmware, prof.s_max, &opts.air_on, &opts.air_off);
    ui.horizontal_wrapped(|ui| {
        let can = blocker.is_none() && t.safe;
        let label = match t.kind {
            Kind::Dot => tf(
                "Fire {} for {} ms",
                &[&format!("{:.1} %", t.power), &format!("{:.0}", t.dot_ms)],
            ),
            Kind::Line => tf(
                "Burn a {} mm line at {}",
                &[&format!("{:.0}", t.line_mm), &format!("{:.1} %", t.power)],
            ),
            Kind::Pointer => tf("Pointer on at {}", &[&format!("{:.1} %", t.power)]),
        };
        if ui
            .add_enabled(can, theme::primary_button(&label))
            .on_disabled_hover_text(blocker.unwrap_or(tr("Tick the safety check first.")))
            .clicked()
        {
            if t.kind == Kind::Pointer {
                app.pointer_on(t.power, t.pointer_minutes);
            } else {
                app.run_now(code.clone());
                app.info(tr("Laser test sent."));
            }
        }
        if ui
            .add_enabled(app.is_connected(), theme::danger_button(tr("Laser off")))
            .on_hover_text(tr("Sends M5 at once"))
            .clicked()
        {
            laser_off(app);
        }
    });
    if let Some(b) = blocker {
        ui.label(RichText::new(b).size(12.0).color(theme::warn()));
    }
    ui.add_space(6.0);
    egui::CollapsingHeader::new(tr("G-code that will be sent"))
        .default_open(t.show_code)
        .show(ui, |ui| {
            ui.add(egui::Label::new(RichText::new(&code).monospace().size(11.5)).wrap());
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn klipper_dot_and_grbl_line() {
        let t = LaserTest {
            power: 10.0,
            dot_ms: 250.0,
            ..Default::default()
        };
        let g = gcode(&t, Firmware::Klipper, 1000.0, &[], &[]);
        assert_eq!(
            g,
            "OPENLASER_POWER STATE=1\nM3 S100\nG4 P250\nM5\nOPENLASER_POWER STATE=0"
        );
        let t = LaserTest {
            kind: Kind::Line,
            power: 50.0,
            line_mm: 10.0,
            dir: Dir::MinusY,
            air: true,
            ..Default::default()
        };
        let g = gcode(&t, Firmware::Grbl, 1000.0, &["M8".into()], &["M9".into()]);
        assert_eq!(g, "M8\nG91\nM3 S500\nG1 X0.000 Y-10.000 F600\nM5\nG90\nM9");
        // A dot never lasts longer than the limit.
        let t = LaserTest {
            dot_ms: 60_000.0,
            ..Default::default()
        };
        assert!(gcode(&t, Firmware::Grbl, 1000.0, &[], &[]).contains("G4 P3.000"));
    }
}

#[cfg(test)]
mod low_power_tests {
    use super::*;

    #[test]
    fn low_powers_stay_apart() {
        assert_eq!(pct_label(0.2), "0.2 %");
        assert_eq!(pct_label(0.5), "0.5 %");
        assert_eq!(pct_label(5.0), "5 %");
        assert_eq!(s_value(0.2, 255.0), "0.51");
        assert_eq!(s_value(0.5, 255.0), "1.28");
        assert_eq!(s_value(100.0, 255.0), "255");
        assert!(pointer_on_gcode(0.2, Firmware::Klipper, 255.0).ends_with("M3 S0.51"));
        assert_ne!(
            pointer_on_gcode(0.2, Firmware::Klipper, 255.0),
            pointer_on_gcode(0.5, Firmware::Klipper, 255.0)
        );
    }
}
