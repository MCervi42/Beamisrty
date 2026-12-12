// SPDX-License-Identifier: AGPL-3.0-or-later
//! Fill and cut options, as rows of a two-column grid: shared by the layer
//! panel, the material editor and follow-up passes.

use beamistry_core::{CutOptions, FillGrouping, FillSettings};
use egui::Ui;

use crate::i18n::tr;

/// Angle, cross-hatch, direction, grouping and overscan.
pub fn fill_rows(ui: &mut Ui, f: &mut FillSettings) {
    let lbl = ui.label(tr("Angle"));
    ui.horizontal_wrapped(|ui| {
        ui.add(
            crate::calc::drag(&mut f.angle_deg)
                .range(-180.0..=180.0)
                .speed(1.0)
                .suffix("°"),
        )
        .labelled_by(lbl.id)
        .on_hover_text(tr(
            "Direction of the fill lines. 0° = left to right, 90° = up and down.",
        ));
        for a in [0.0, 45.0, 90.0] {
            if ui.small_button(format!("{a:.0}°")).clicked() {
                f.angle_deg = a;
            }
        }
    });
    ui.end_row();
    ui.label("");
    ui.checkbox(&mut f.crosshatch, tr("Cross-hatch"))
        .on_hover_text(tr(
            "A second fill at right angles: darker, more even results.",
        ));
    ui.end_row();
    ui.label(tr("Direction"));
    ui.horizontal_wrapped(|ui| {
        ui.selectable_value(&mut f.bidirectional, true, tr("Both ways"))
            .on_hover_text(tr("Faster: burns on the way back too."));
        ui.selectable_value(&mut f.bidirectional, false, tr("One way"))
            .on_hover_text(tr("Slower, but sharper edges on machines with backlash."));
    });
    ui.end_row();
    ui.label(tr("Fill shapes"));
    ui.horizontal_wrapped(|ui| {
        ui.selectable_value(&mut f.grouping, FillGrouping::Together, tr("Together"))
            .on_hover_text(tr(
                "One sweep over everything: best for text and shapes side by side.",
            ));
        ui.selectable_value(
            &mut f.grouping,
            FillGrouping::ShapeByShape,
            tr("One by one"),
        )
        .on_hover_text(tr(
            "Finish each shape before the next: less travel when shapes are far apart.",
        ));
    });
    ui.end_row();
    let lbl = ui.label(tr("Overscan"));
    ui.add(
        crate::calc::drag(&mut f.overscan_mm)
            .range(0.0..=20.0)
            .speed(0.1)
            .suffix(" mm"),
    )
    .labelled_by(lbl.id)
    .on_hover_text(tr(
        "Run-up past each line with the laser off, so edges aren't darker.",
    ));
    ui.end_row();
}

/// Line width, kerf (if `kerf`), order, tabs, lead-in and overcut.
pub fn cut_rows(ui: &mut Ui, salt: &str, c: &mut CutOptions, kerf: bool) {
    let lbl = ui.label(tr("Line width"));
    ui.horizontal_wrapped(|ui| {
        ui.add(crate::calc::drag(&mut c.line_width_mm).range(0.0..=20.0).speed(0.02).max_decimals(2).suffix(" mm"))
            .labelled_by(lbl.id)
            .on_hover_text(tr("A thick outline: wider than the beam is burnt as lines side by side. For text, a bold outline of each letter instead of a fill. 0 = one line."));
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
        let lbl = ui.label(tr("Line spacing"));
        ui.add(crate::calc::drag(&mut c.line_step_mm).range(0.02..=2.0).speed(0.005).max_decimals(3).suffix(" mm"))
            .labelled_by(lbl.id)
            .on_hover_text(tr("Distance between the lines that make the width: about the spot size. Smaller is more even but slower."));
        ui.end_row();
    }
    if kerf {
        let lbl = ui.label(tr("Kerf"));
        ui.add(crate::calc::drag(&mut c.kerf_mm).range(0.0..=2.0).speed(0.005).max_decimals(3).suffix(" mm"))
            .labelled_by(lbl.id)
            .on_hover_text(tr("Width the beam burns away. Outlines move out and holes move in by half of it, so parts come out the size you drew. Measure it with Make › Kerf test. 0 = off."));
        ui.end_row();
    }
    ui.label(tr("Order"));
    ui.checkbox(&mut c.inside_first, tr("Holes before outlines"))
        .on_hover_text(tr(
            "Cuts shapes that sit inside others first, so a part doesn't move once it's cut free.",
        ));
    ui.end_row();
    let lbl = ui.label(tr("Tabs"));
    ui.horizontal_wrapped(|ui| {
        ui.add(crate::calc::drag(&mut c.tabs).range(0..=50))
            .labelled_by(lbl.id)
            .on_hover_text(tr(
                "Small uncut bridges on each part's outline, so parts stay in the sheet. 0 = none.",
            ));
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
    let lbl = ui.label(tr("Lead-in"));
    ui.add(crate::calc::drag(&mut c.lead_in_mm).range(0.0..=10.0).speed(0.05).suffix(" mm"))
        .labelled_by(lbl.id)
        .on_hover_text(tr("Start the cut this far away on the waste side, so the start mark isn't on the part. 0 = off."));
    ui.end_row();
    let lbl = ui.label(tr("Overcut"));
    ui.add(
        crate::calc::drag(&mut c.overcut_mm)
            .range(0.0..=10.0)
            .speed(0.05)
            .suffix(" mm"),
    )
    .labelled_by(lbl.id)
    .on_hover_text(tr(
        "Keep cutting this far past the start, so the cut is sure to close. Not used with tabs.",
    ));
    ui.end_row();
}
