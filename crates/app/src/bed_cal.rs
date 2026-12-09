// SPDX-License-Identifier: AGPL-3.0-or-later
//! Finding the bed's corners, step by step: home, turn on the low-power
//! pointer, move the laser's dot to the front-left corner, then to the
//! back-right one, and Beamistry uses those as the work area from then on.
//!
//! Useful when the printer's own numbers don't match where the bed really
//! is for the laser (a head that goes past the bed at the endstops, a laser
//! mounted beside the nozzle).

use egui::{pos2, vec2, Color32, RichText, Sense, Stroke, Ui};

use beamistry_core::Firmware;

use crate::app::App;
use crate::i18n::{tf, tr};
use crate::theme;

#[derive(Debug, Clone)]
pub struct BedCal {
    pub step: usize,
    /// Front-left and back-right corners, where the laser's dot was.
    pub corners: [Option<[f64; 2]>; 2],
    pub power: f64,
    pub safe: bool,
}

const STEPS: usize = 6;

pub fn open(app: &mut App) {
    app.bed_cal = Some(BedCal {
        step: 0,
        corners: [None, None],
        power: 0.5,
        safe: false,
    });
}

/// Where the laser's dot is now (the head's position plus the laser's
/// offset from the nozzle).
fn dot(app: &App) -> Option<[f64; 2]> {
    let [x, y, _] = app.status.position?;
    let off = app.settings.profile().laser_offset_mm;
    Some([x + off[0], y + off[1]])
}

/// The work area from two corners.
pub fn area(a: [f64; 2], b: [f64; 2]) -> Option<(f64, f64, f64, f64)> {
    let (x0, x1) = (a[0].min(b[0]), a[0].max(b[0]));
    let (y0, y1) = (a[1].min(b[1]), a[1].max(b[1]));
    (x1 - x0 >= 10.0 && y1 - y0 >= 10.0).then_some((x0, y0, x1 - x0, y1 - y0))
}

pub fn window(app: &mut App, ctx: &egui::Context) {
    let Some(mut c) = app.bed_cal.take() else {
        return;
    };
    let mut open = true;
    let mut done = false;
    theme::dialog(ctx, tr("Find the bed corners"))
        .open(&mut open)
        .show(ctx, |ui| {
            ui.set_max_width(theme::fit_width(ctx, 520.0));
            theme::fit_body(ui, |ui| done = body(app, &mut c, ui));
        });
    if !open || done {
        // Leaving the guide turns the pointer off.
        if app.pointer.is_some() {
            app.laser_off_now();
        }
        return;
    }
    app.bed_cal = Some(c);
}

/// The bed seen from above, with the corner to find (or both found).
fn picture(ui: &mut Ui, highlight: Option<usize>, c: &BedCal) {
    let w = ui.available_width().min(260.0);
    let (r, _) = ui.allocate_exact_size(vec2(w, 120.0), Sense::hover());
    let p = ui.painter_at(r);
    p.rect_filled(r, 8.0, theme::bg().gamma_multiply(0.6));
    let bed = egui::Rect::from_center_size(r.center(), vec2(w * 0.55, 76.0));
    p.rect_filled(bed, 3.0, theme::bed().gamma_multiply(0.8));
    p.rect_stroke(
        bed,
        3.0,
        Stroke::new(1.0, theme::bed_border()),
        egui::StrokeKind::Inside,
    );
    let font = egui::FontId::proportional(10.5);
    p.text(
        pos2(bed.center().x, r.bottom() - 4.0),
        egui::Align2::CENTER_BOTTOM,
        tr("front (you)"),
        font.clone(),
        theme::muted(),
    );
    p.text(
        pos2(bed.center().x, r.top() + 4.0),
        egui::Align2::CENTER_TOP,
        tr("back"),
        font,
        theme::muted(),
    );
    let corners = [bed.left_bottom(), bed.right_top()];
    for (i, at) in corners.iter().enumerate() {
        let found = c.corners[i].is_some();
        let hot = highlight == Some(i);
        if hot {
            theme::glow(&p, *at, 16.0, theme::accent().gamma_multiply(0.7));
        }
        let color = if hot {
            theme::accent()
        } else if found {
            theme::ok()
        } else {
            theme::muted()
        };
        p.circle_filled(*at, if hot { 5.0 } else { 4.0 }, color);
    }
}

/// Returns true when the guide is finished.
fn body(app: &mut App, c: &mut BedCal, ui: &mut Ui) -> bool {
    let prof = app.settings.profile().clone();
    let connected = app.is_connected();
    // Steps along the top.
    ui.horizontal_wrapped(|ui| {
        let names = [
            tr("Start"),
            tr("Home"),
            tr("Pointer"),
            tr("Front left"),
            tr("Back right"),
            tr("Use"),
        ];
        for (i, n) in names.iter().enumerate() {
            let color = if i == c.step {
                theme::accent()
            } else if i < c.step {
                theme::ok()
            } else {
                theme::muted()
            };
            ui.label(
                RichText::new(format!("{}. {n}", i + 1))
                    .size(12.0)
                    .color(color),
            );
            if i + 1 < STEPS {
                ui.label(RichText::new("›").color(theme::muted()));
            }
        }
    });
    ui.separator();
    let text = |ui: &mut Ui, s: &str| {
        ui.add(egui::Label::new(RichText::new(s)).wrap());
    };
    let mut can_next = true;
    let mut finished = false;
    match c.step {
        0 => {
            picture(ui, None, c);
            text(ui, tr("Beamistry needs to know where the bed really is for the laser. You'll move the laser's dot to two corners of the bed: front left, then back right. From then on the canvas, the bed checks and placing use exactly that area."));
            text(
                ui,
                tr("You'll need: the laser head fitted, laser glasses on, and a few minutes."),
            );
            if !connected {
                ui.label(RichText::new(tr("Connect to the machine first.")).color(theme::warn()));
                can_next = false;
            }
        }
        1 => {
            text(ui, tr("Home the machine so its positions are known."));
            if ui
                .add_enabled(connected, egui::Button::new(tr("Home all")))
                .clicked()
            {
                app.run_now(if prof.firmware == Firmware::Grbl {
                    "$H".into()
                } else {
                    "G28".into()
                });
            }
            let homed = app
                .status
                .homed
                .as_deref()
                .is_some_and(|h| h.contains('x') && h.contains('y'));
            if prof.firmware == Firmware::Klipper && !homed {
                ui.label(
                    RichText::new(tr("Waiting for X and Y to be homed…")).color(theme::muted()),
                );
                can_next = false;
            }
        }
        2 => {
            text(ui, tr("Turn on the pointer: the laser at a tiny power, so you can see its dot without burning. If you can't see it, raise the power a little."));
            ui.horizontal_wrapped(|ui| {
                ui.label(tr("Power"));
                for p in [0.2, 0.5, 1.0, 2.0] {
                    ui.selectable_value(&mut c.power, p, format!("{p} %"));
                }
            });
            ui.checkbox(&mut c.safe, tr("I'm wearing laser glasses."));
            ui.horizontal_wrapped(|ui| {
                let on = app.pointer.is_some();
                if ui
                    .add_enabled(
                        connected && c.safe,
                        theme::primary_button(if on {
                            tr("Pointer on: change power")
                        } else {
                            tr("Turn the pointer on")
                        }),
                    )
                    .clicked()
                {
                    app.pointer_on(c.power, 10.0);
                }
                if ui
                    .add_enabled(on, theme::danger_button(tr("Laser off")))
                    .clicked()
                {
                    app.laser_off_now();
                }
            });
            text(
                ui,
                tr("You can also go on without it and use your eye or a marker on the nozzle."),
            );
        }
        3 | 4 => {
            let i = c.step - 3;
            picture(ui, Some(i), c);
            text(
                ui,
                if i == 0 {
                    tr("Move the dot to the bed's front-left corner (the one nearest you, on the left), then press the button.")
                } else {
                    tr("Now move the dot to the back-right corner (far from you, on the right), then press the button.")
                },
            );
            crate::controls::jog_pad(app, ui);
            ui.add_space(6.0);
            let here = dot(app);
            ui.horizontal_wrapped(|ui| {
                let label = if i == 0 {
                    tr("This is the front-left corner")
                } else {
                    tr("This is the back-right corner")
                };
                if ui
                    .add_enabled(here.is_some(), theme::primary_button(label))
                    .clicked()
                {
                    c.corners[i] = here;
                }
                if let Some([x, y]) = c.corners[i] {
                    ui.label(
                        RichText::new(tf(
                            "Saved: X {} Y {}",
                            &[&format!("{x:.1}"), &format!("{y:.1}")],
                        ))
                        .color(theme::ok()),
                    );
                }
            });
            if here.is_none() {
                ui.label(
                    RichText::new(tr("The machine hasn't reported where the head is yet."))
                        .color(theme::warn()),
                );
            }
            can_next = c.corners[i].is_some();
        }
        _ => {
            picture(ui, None, c);
            match c.corners {
                [Some(a), Some(b)] => {
                    match area(a, b) {
                        Some((x0, y0, w, h)) => {
                            egui::Grid::new("bed-cal-result")
                                .num_columns(2)
                                .spacing(vec2(12.0, 4.0))
                                .show(ui, |ui| {
                                    ui.label(tr("X"));
                                    ui.label(format!("{x0:.1} … {:.1} mm", x0 + w));
                                    ui.end_row();
                                    ui.label(tr("Y"));
                                    ui.label(format!("{y0:.1} … {:.1} mm", y0 + h));
                                    ui.end_row();
                                    ui.label(tr("Bed"));
                                    ui.label(RichText::new(format!("{w:.1} × {h:.1} mm")).strong());
                                    ui.end_row();
                                });
                            if x0 < 0.0 || y0 < 0.0 {
                                text(ui, tr("Part of the bed is below 0: that's fine, the canvas shows it shaded."));
                            }
                            ui.add_space(6.0);
                            if ui
                                .add(theme::primary_button(tr("Use these as the bed")))
                                .clicked()
                            {
                                let p = app.settings.profile_mut();
                                p.bed_x0_mm = x0;
                                p.bed_y0_mm = y0;
                                p.bed_width_mm = w;
                                p.bed_height_mm = h;
                                p.bed_calibrated = true;
                                app.info(tr(
                                    "Bed corners saved: the canvas now shows the real bed.",
                                ));
                                finished = true;
                            }
                        }
                        None => {
                            ui.label(RichText::new(tr("The two corners are too close together: check them and try again.")).color(theme::warn()));
                        }
                    }
                }
                _ => {
                    ui.label(RichText::new(tr("Both corners are needed.")).color(theme::warn()));
                }
            }
            can_next = false;
        }
    }
    ui.add_space(8.0);
    ui.separator();
    ui.horizontal(|ui| {
        if c.step > 0 && ui.button(tr("‹ Back")).clicked() {
            c.step -= 1;
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if c.step + 1 < STEPS
                && ui
                    .add_enabled(can_next, theme::primary_button(tr("Next ›")))
                    .clicked()
            {
                c.step += 1;
            }
            if app.pointer.is_some() {
                ui.label(
                    RichText::new(tr("Pointer on")).color(Color32::from_rgb(0xe8, 0x4d, 0x3d)),
                );
            }
        });
    });
    finished
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn area_from_corners_in_any_order() {
        assert_eq!(
            area([-13.0, -44.0], [244.0, 227.0]),
            Some((-13.0, -44.0, 257.0, 271.0))
        );
        assert_eq!(
            area([244.0, 227.0], [-13.0, -44.0]),
            Some((-13.0, -44.0, 257.0, 271.0))
        );
        assert_eq!(area([0.0, 0.0], [5.0, 200.0]), None);
    }
}
