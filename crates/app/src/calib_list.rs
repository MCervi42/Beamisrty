// SPDX-License-Identifier: AGPL-3.0-or-later
//! The calibrations worth doing before real work, in order, with what each
//! is for and whether it's done. Shown at the end of the machine setup and
//! in Settings › Machine.

use egui::{RichText, Ui};

use beamistry_core::Firmware;

use crate::app::App;
use crate::i18n::tr;
use crate::theme;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Calib {
    LaserTest,
    BedAxes,
    Focus,
    Offset,
    Direction,
    Material,
}

impl Calib {
    fn title(self) -> &'static str {
        match self {
            Calib::LaserTest => "Test the laser",
            Calib::BedAxes => "Bed and axes",
            Calib::Focus => "Focus",
            Calib::Offset => "Laser offset",
            Calib::Direction => "Power by direction",
            Calib::Material => "Material test grid",
        }
    }

    fn why(self) -> &'static str {
        match self {
            Calib::LaserTest => {
                "A dot, a short line and the pointer: checks the laser fires, turns off and goes to the power asked."
            }
            Calib::BedAxes => {
                "Finds where the bed really is with the laser's dot. With a swappable head it also measures the axes and puts X 0 Y 0 on the bed's corner."
            }
            Calib::Focus => "A ramp test: the Z height where the beam is sharpest.",
            Calib::Offset => {
                "How far the laser's spot is from the nozzle, so jobs land where you place them."
            }
            Calib::Direction => {
                "If lines along X and Y cut differently (most diode lasers), evens them out."
            }
            Calib::Material => {
                "Speed and power for each material you use: one grid per material."
            }
        }
    }

    pub fn open(self, app: &mut App) {
        match self {
            Calib::LaserTest => crate::laser_test::open(app),
            Calib::BedAxes => crate::bed_cal::open(app),
            Calib::Focus => app.focus_cal = Some(crate::focus_cal::FocusCal::new(app)),
            Calib::Offset => app.offset_cal = Some(crate::calibrate::OffsetCal::new(app)),
            Calib::Direction => crate::beam_dir::open(app),
            Calib::Material => app.tools = Some(crate::tools::ToolDialog::grid(app)),
        }
    }
}

/// The calibrations for this machine, with whether each is done (`None`:
/// can't tell).
pub fn list(p: &beamistry_core::MachineProfile) -> Vec<(Calib, Option<bool>)> {
    let swappable = p.klipper.as_ref().is_some_and(|k| k.shared_pins);
    let mut v = vec![(Calib::LaserTest, None)];
    let bed_done = if swappable {
        p.klipper
            .as_ref()
            .is_some_and(|k| k.frame.as_ref().is_some_and(|f| f.complete()))
    } else {
        p.bed_calibrated
    };
    v.push((Calib::BedAxes, Some(bed_done)));
    if p.z.present {
        v.push((Calib::Focus, None));
    }
    // A laser beside the print head: its spot is offset from the nozzle.
    if p.firmware == Firmware::Klipper && !swappable {
        v.push((Calib::Offset, Some(p.laser_offset_mm != [0.0, 0.0])));
    }
    v.push((Calib::Direction, Some(p.direction_power.enabled)));
    v.push((Calib::Material, None));
    v
}

/// A round badge: the step's number, or a tick once done.
fn badge(ui: &mut Ui, n: usize, done: bool) {
    let (r, _) = ui.allocate_exact_size(egui::vec2(24.0, 24.0), egui::Sense::hover());
    let p = ui.painter();
    let c = r.center();
    if done {
        p.circle_filled(c, 11.0, theme::ok());
        let s = egui::Stroke::new(2.0, theme::readable_on(theme::ok()));
        p.line_segment([c + egui::vec2(-5.0, 0.0), c + egui::vec2(-1.5, 4.0)], s);
        p.line_segment([c + egui::vec2(-1.5, 4.0), c + egui::vec2(5.5, -4.5)], s);
    } else {
        p.circle_stroke(c, 10.5, egui::Stroke::new(1.5, theme::accent()));
        p.text(
            c,
            egui::Align2::CENTER_CENTER,
            n.to_string(),
            egui::FontId::proportional(12.0),
            theme::accent(),
        );
    }
}

/// The list with a Start button on each. Returns the one to start, so a
/// caller can save or close what it shows first.
pub fn show(p: &beamistry_core::MachineProfile, ui: &mut Ui) -> Option<Calib> {
    let mut start = None;
    let items = list(p);
    for (i, (c, done)) in items.iter().enumerate() {
        theme::card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                badge(ui, i + 1, *done == Some(true));
                ui.vertical(|ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new(tr(c.title())).strong());
                        if *done == Some(true) {
                            ui.label(RichText::new(tr("done")).color(theme::ok()).size(12.0));
                        }
                    });
                    ui.add(
                        egui::Label::new(
                            RichText::new(tr(c.why())).color(theme::muted()).size(12.0),
                        )
                        .wrap(),
                    );
                    let label = if *done == Some(true) {
                        tr("Again")
                    } else {
                        tr("Start")
                    };
                    if ui.button(label).clicked() {
                        start = Some(*c);
                    }
                });
            });
        });
        ui.add_space(4.0);
    }
    start
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn list_fits_the_machine() {
        let mut p = beamistry_core::MachineProfile {
            firmware: Firmware::Klipper,
            klipper: Some(Default::default()),
            ..Default::default()
        };
        p.z.present = true;
        let names: Vec<Calib> = list(&p).into_iter().map(|(c, _)| c).collect();
        assert!(names.contains(&Calib::Offset));
        p.klipper.as_mut().unwrap().shared_pins = true;
        let l = list(&p);
        assert!(!l.iter().any(|(c, _)| *c == Calib::Offset));
        assert_eq!(l[1], (Calib::BedAxes, Some(false)));
        assert_eq!(l[0].0, Calib::LaserTest);
    }
}
