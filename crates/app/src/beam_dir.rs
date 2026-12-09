// SPDX-License-Identifier: AGPL-3.0-or-later
//! Direction power: most diode lasers make a rectangular spot, so lines
//! along its long side cut deeper (or burn darker) than lines across it.
//! This window explains it, runs a test (a square at each power), and saves
//! the power each direction needs; jobs then lower the power on the
//! stronger direction, smoothly for the angles in between.

use egui::{pos2, vec2, Color32, RichText, Sense, Stroke, Ui};

use beamistry_core::DirectionPower;

use crate::app::{App, Phase};
use crate::i18n::{tf, tr};
use crate::theme;

#[derive(Debug, Clone)]
pub struct BeamDir {
    pub from: f64,
    pub to: f64,
    pub steps: usize,
    pub speed: f64,
    pub passes: u32,
    pub x_pct: f64,
    pub y_pct: f64,
    /// Turned off for the test; turned back on when saving.
    pub was_on: bool,
}

pub fn open(app: &mut App) {
    let d = app.settings.profile().direction_power.clone();
    app.beam_dir = Some(BeamDir {
        from: 6.0,
        to: 18.0,
        steps: 7,
        speed: 600.0,
        passes: 1,
        x_pct: d.x_pct,
        y_pct: d.y_pct,
        was_on: d.enabled,
    });
}

/// The powers the test uses.
pub fn powers(b: &BeamDir) -> Vec<f64> {
    let n = b.steps.clamp(2, 15);
    (0..n)
        .map(|i| {
            let v = b.from + (b.to - b.from) * i as f64 / (n - 1) as f64;
            (v * 10.0).round() / 10.0
        })
        .collect()
}

/// A rectangular spot and two lines: along its long side the cut is deep,
/// across it shallow.
pub fn picture(p: &egui::Painter, r: egui::Rect) {
    let c = r.center();
    let spot = egui::Rect::from_center_size(c, vec2(8.0, 22.0));
    // Lines: vertical (along the spot's long side) strong, horizontal weak.
    let accent = theme::accent();
    p.line_segment(
        [pos2(c.x, r.top() + 6.0), pos2(c.x, r.bottom() - 6.0)],
        Stroke::new(4.0, accent),
    );
    p.line_segment(
        [pos2(r.left() + 10.0, c.y), pos2(r.right() - 10.0, c.y)],
        Stroke::new(4.0, accent.gamma_multiply(0.45)),
    );
    p.rect_filled(spot, 2.0, Color32::from_rgb(255, 236, 214));
    p.rect_stroke(
        spot,
        2.0,
        Stroke::new(1.0, accent),
        egui::StrokeKind::Outside,
    );
    let font = egui::FontId::proportional(10.5);
    p.text(
        pos2(c.x + 8.0, r.top() + 4.0),
        egui::Align2::LEFT_TOP,
        tr("deeper"),
        font.clone(),
        theme::text(),
    );
    p.text(
        pos2(r.left() + 5.0, r.bottom() - 4.0),
        egui::Align2::LEFT_BOTTOM,
        tr("shallower"),
        font,
        theme::muted(),
    );
}

pub fn window(app: &mut App, ctx: &egui::Context) {
    let Some(mut b) = app.beam_dir.take() else {
        return;
    };
    let mut open = true;
    let mut close = false;
    theme::dialog(ctx, tr("Power by direction"))
        .open(&mut open)
        .show(ctx, |ui| {
            ui.set_max_width(theme::fit_width(ctx, 520.0));
            theme::fit_body(ui, |ui| close = body(app, &mut b, ui));
        });
    if !open || close {
        // Closed without saving: back as it was.
        if !close && b.was_on {
            app.settings.profile_mut().direction_power.enabled = true;
        }
        return;
    }
    app.beam_dir = Some(b);
}

/// Returns true when saved.
fn body(app: &mut App, b: &mut BeamDir, ui: &mut Ui) -> bool {
    ui.horizontal_top(|ui| {
        let (r, _) = ui.allocate_exact_size(vec2(110.0, 90.0), Sense::hover());
        let p = ui.painter_at(r);
        p.rect_filled(r, 8.0, theme::bg().gamma_multiply(0.6));
        picture(&p, r);
        ui.add(
            egui::Label::new(tr(
                "Most diode lasers make a rectangular spot, not a round one. Lines along its long side get more energy per point and cut deeper; lines across it cut less. Beamistry can even this out: it lowers the power on the stronger direction, and smoothly in between for curves and diagonals.",
            ))
            .wrap(),
        );
    });
    ui.add_space(8.0);
    theme::section_label(ui, tr("1  Run the test"));
    ui.label(
        RichText::new(tr("A square at each power, on a scrap of the material you care about. The top and bottom of each square are lines along X, the sides lines along Y."))
            .color(theme::muted())
            .size(12.0),
    );
    egui::Grid::new("beam-dir")
        .num_columns(2)
        .spacing(vec2(12.0, 6.0))
        .show(ui, |ui| {
            ui.label(tr("Power from"));
            ui.horizontal(|ui| {
                ui.add(
                    egui::DragValue::new(&mut b.from)
                        .range(0.5..=100.0)
                        .speed(0.5)
                        .suffix(" %"),
                );
                ui.label(tr("to"));
                ui.add(
                    egui::DragValue::new(&mut b.to)
                        .range(0.5..=100.0)
                        .speed(0.5)
                        .suffix(" %"),
                );
            });
            ui.end_row();
            ui.label(tr("Squares"));
            ui.add(egui::DragValue::new(&mut b.steps).range(2..=15));
            ui.end_row();
            ui.label(tr("Speed"));
            ui.add(
                egui::DragValue::new(&mut b.speed)
                    .range(10.0..=20_000.0)
                    .speed(10.0)
                    .suffix(" mm/min"),
            );
            ui.end_row();
            ui.label(tr("Passes"));
            ui.add(egui::DragValue::new(&mut b.passes).range(1..=20));
            ui.end_row();
        });
    let list = powers(b);
    ui.label(
        RichText::new(tf(
            "Powers: {}",
            &[&list
                .iter()
                .map(|p| format!("{p}"))
                .collect::<Vec<_>>()
                .join(", ")],
        ))
        .size(11.5)
        .color(theme::muted()),
    );
    if ui
        .add(theme::primary_button(tr("Add the test to the design")))
        .clicked()
    {
        let doc = beamistry_core::testgen::direction_test(&list, b.speed, b.passes);
        app.merge_doc(doc, true);
        let ids = app.selection.clone();
        app.doc.group(&ids);
        app.phase = Phase::Design;
        // The test must run without the correction.
        let d = &mut app.settings.profile_mut().direction_power;
        if d.enabled {
            d.enabled = false;
            app.info(tr(
                "Power by direction is off while you test; saving the result turns it back on.",
            ));
        }
    }
    ui.add_space(10.0);
    theme::section_label(ui, tr("2  Enter what you see"));
    ui.label(
        RichText::new(tr("For each direction, the lowest power that cut through (or, for marking, the square whose lines look right)."))
            .color(theme::muted())
            .size(12.0),
    );
    egui::Grid::new("beam-dir-result")
        .num_columns(2)
        .spacing(vec2(12.0, 6.0))
        .show(ui, |ui| {
            ui.label(tr("Along X (top and bottom)"));
            ui.add(
                egui::DragValue::new(&mut b.x_pct)
                    .range(0.1..=100.0)
                    .speed(0.1)
                    .max_decimals(1)
                    .suffix(" %"),
            );
            ui.end_row();
            ui.label(tr("Along Y (sides)"));
            ui.add(
                egui::DragValue::new(&mut b.y_pct)
                    .range(0.1..=100.0)
                    .speed(0.1)
                    .max_decimals(1)
                    .suffix(" %"),
            );
            ui.end_row();
        });
    let d = DirectionPower {
        enabled: true,
        x_pct: b.x_pct,
        y_pct: b.y_pct,
    };
    let summary = match d.factors() {
        Some([fx, _]) if fx < 1.0 => tf(
            "Lines along X will get {} of the power, lines along Y all of it.",
            &[&format!("{:.0} %", fx * 100.0)],
        ),
        Some([_, fy]) => tf(
            "Lines along Y will get {} of the power, lines along X all of it.",
            &[&format!("{:.0} %", fy * 100.0)],
        ),
        None => tr("Both directions are the same: nothing to correct.").to_string(),
    };
    ui.label(RichText::new(summary).strong());
    ui.label(
        RichText::new(tr("Set each material's power for the weaker direction (the higher number): the stronger one is turned down for you."))
            .size(11.5)
            .color(theme::muted()),
    );
    ui.add_space(8.0);
    let mut saved = false;
    ui.horizontal_wrapped(|ui| {
        if ui
            .add(theme::primary_button(tr("Save and turn on")))
            .clicked()
        {
            app.settings.profile_mut().direction_power = DirectionPower {
                enabled: d.factors().is_some(),
                ..d.clone()
            };
            app.info(tr("Power by direction saved for this machine."));
            saved = true;
        }
    });
    saved
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_powers_are_even_steps() {
        let b = BeamDir {
            from: 6.0,
            to: 18.0,
            steps: 7,
            speed: 600.0,
            passes: 1,
            x_pct: 10.0,
            y_pct: 10.0,
            was_on: false,
        };
        assert_eq!(powers(&b), [6.0, 8.0, 10.0, 12.0, 14.0, 16.0, 18.0]);
    }
}
