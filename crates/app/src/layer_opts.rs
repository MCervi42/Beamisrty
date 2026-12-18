// SPDX-License-Identifier: AGPL-3.0-or-later
//! Fill and cut options, as rows of a two-column grid: shared by the layer
//! panel, the material editor and follow-up passes.

use beamistry_core::{CutOptions, FillGrouping, FillSettings};
use egui::Ui;

use crate::help::{self, Explain};
use crate::i18n::tr;

/// Angle, cross-hatch, direction, grouping and overscan.
pub fn fill_rows(ui: &mut Ui, f: &mut FillSettings) {
    let lbl = help::label(ui, tr("Angle"), "angle");
    ui.horizontal_wrapped(|ui| {
        ui.add(
            crate::calc::drag(&mut f.angle_deg)
                .range(-180.0..=180.0)
                .speed(1.0)
                .suffix("°"),
        )
        .labelled_by(lbl.id)
        .explain("angle");
        for a in [0.0, 45.0, 90.0] {
            if ui.small_button(format!("{a:.0}°")).clicked() {
                f.angle_deg = a;
            }
        }
    });
    ui.end_row();
    ui.label("");
    ui.checkbox(&mut f.crosshatch, tr("Cross-hatch"))
        .explain("crosshatch");
    ui.end_row();
    help::label(ui, tr("Direction"), "direction");
    ui.horizontal_wrapped(|ui| {
        ui.selectable_value(&mut f.bidirectional, true, tr("Both ways"))
            .explain("direction");
        ui.selectable_value(&mut f.bidirectional, false, tr("One way"))
            .explain("direction");
    });
    ui.end_row();
    help::label(ui, tr("Fill shapes"), "grouping");
    ui.horizontal_wrapped(|ui| {
        ui.selectable_value(&mut f.grouping, FillGrouping::Together, tr("Together"))
            .explain("grouping");
        ui.selectable_value(
            &mut f.grouping,
            FillGrouping::ShapeByShape,
            tr("One by one"),
        )
        .explain("grouping");
    });
    ui.end_row();
    let lbl = help::label(ui, tr("Overscan"), "overscan");
    ui.add(
        crate::calc::drag(&mut f.overscan_mm)
            .range(0.0..=20.0)
            .speed(0.1)
            .suffix(" mm"),
    )
    .labelled_by(lbl.id)
    .explain("overscan");
    ui.end_row();
}

/// Line width, kerf (if `kerf`), order, tabs, lead-in and overcut.
pub fn cut_rows(ui: &mut Ui, salt: &str, c: &mut CutOptions, kerf: bool) {
    let lbl = help::label(ui, tr("Line width"), "line_width");
    ui.horizontal_wrapped(|ui| {
        ui.add(
            crate::calc::drag(&mut c.line_width_mm)
                .range(0.0..=20.0)
                .speed(0.02)
                .max_decimals(2)
                .suffix(" mm"),
        )
        .labelled_by(lbl.id)
        .explain("line_width");
        if c.line_width_mm > c.line_step_mm {
            egui::ComboBox::from_id_salt(("line-side", salt))
                .selected_text(tr(c.line_side.label()))
                .show_ui(ui, |ui| {
                    for side in beamistry_core::LineSide::ALL {
                        ui.selectable_value(&mut c.line_side, side, tr(side.label()));
                    }
                });
        }
    });
    ui.end_row();
    if c.line_width_mm > c.line_step_mm {
        let lbl = help::label(ui, tr("Line spacing"), "line_spacing");
        ui.add(
            crate::calc::drag(&mut c.line_step_mm)
                .range(0.02..=2.0)
                .speed(0.005)
                .max_decimals(3)
                .suffix(" mm"),
        )
        .labelled_by(lbl.id)
        .explain("line_spacing");
        ui.end_row();
    }
    if kerf {
        let lbl = help::label(ui, tr("Kerf"), "kerf");
        ui.add(
            crate::calc::drag(&mut c.kerf_mm)
                .range(0.0..=2.0)
                .speed(0.005)
                .max_decimals(3)
                .suffix(" mm"),
        )
        .labelled_by(lbl.id)
        .explain("kerf");
        ui.end_row();
    }
    help::label(ui, tr("Order"), "inside_first");
    ui.checkbox(&mut c.inside_first, tr("Holes before outlines"))
        .explain("inside_first");
    ui.end_row();
    let lbl = help::label(ui, tr("Tabs"), "tabs");
    ui.horizontal_wrapped(|ui| {
        ui.add(crate::calc::drag(&mut c.tabs).range(0..=50))
            .labelled_by(lbl.id)
            .explain("tabs");
        ui.add_enabled(
            c.tabs > 0,
            crate::calc::drag(&mut c.tab_width_mm)
                .range(0.05..=10.0)
                .speed(0.05)
                .suffix(" mm"),
        )
        .on_hover_text(tr("Width of each tab"));
    });
    ui.end_row();
    let lbl = help::label(ui, tr("Lead-in"), "lead_in");
    ui.add(
        crate::calc::drag(&mut c.lead_in_mm)
            .range(0.0..=10.0)
            .speed(0.05)
            .suffix(" mm"),
    )
    .labelled_by(lbl.id)
    .explain("lead_in");
    ui.end_row();
    let lbl = help::label(ui, tr("Overcut"), "overcut");
    ui.add(
        crate::calc::drag(&mut c.overcut_mm)
            .range(0.0..=10.0)
            .speed(0.05)
            .suffix(" mm"),
    )
    .labelled_by(lbl.id)
    .explain("overcut");
    ui.end_row();
}
