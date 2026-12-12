// SPDX-License-Identifier: AGPL-3.0-or-later
//! Follow-up passes: extra runs over a layer's shapes after its own passes,
//! with their own settings (a low-power clean-up after engraving, an
//! outline around a fill, a defocused polish). Shared by the layer panel
//! and the material editor.

use beamistry_core::{AirMode, FollowUp, LayerMode};
use egui::{vec2, RichText, Ui};

use crate::i18n::tr;
use crate::theme;

/// Edits the list; returns true when anything changed.
pub fn editor(
    ui: &mut Ui,
    salt: impl std::hash::Hash + std::fmt::Debug + Copy,
    list: &mut Vec<FollowUp>,
    has_z: bool,
) -> bool {
    let mut changed = false;
    ui.label(RichText::new(tr("Then")).strong()).on_hover_text(tr(
        "Extra passes over the same shapes after these settings, each with its own: clean-up, outline, polish…",
    ));
    let mut remove = None;
    for (k, f) in list.iter_mut().enumerate() {
        egui::Frame::new()
            .fill(theme::surface())
            .stroke(egui::Stroke::new(1.0, theme::border()))
            .corner_radius(theme::radius())
            .inner_margin(egui::Margin::same(8))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal_wrapped(|ui| {
                    changed |= ui
                        .checkbox(&mut f.enabled, "")
                        .on_hover_text(tr("Untick to skip this pass without losing its settings"))
                        .changed();
                    changed |= ui
                        .add(
                            egui::TextEdit::singleline(&mut f.name)
                                .desired_width(140.0)
                                .hint_text(tr("Name this pass"))
                                .id_salt(("fu-name", salt, k)),
                        )
                        .changed();
                    changed |= ui
                        .selectable_value(&mut f.mode, LayerMode::Fill, tr("Fill"))
                        .on_hover_text(tr("Goes over the areas line by line"))
                        .changed();
                    changed |= ui
                        .selectable_value(&mut f.mode, LayerMode::Line, tr("Line"))
                        .on_hover_text(tr("Follows the outlines"))
                        .changed();
                    if ui.small_button("×").on_hover_text(tr("Remove")).clicked() {
                        remove = Some(k);
                    }
                });
                if !f.enabled {
                    return;
                }
                egui::Grid::new(("fu-grid", salt, k))
                    .num_columns(4)
                    .spacing(vec2(8.0, 6.0))
                    .show(ui, |ui| {
                        let l = ui.label(tr("Power"));
                        changed |= ui
                            .add(
                                crate::calc::drag(&mut f.power_pct)
                                    .range(0.1..=100.0)
                                    .speed(0.5)
                                    .suffix(" %"),
                            )
                            .labelled_by(l.id)
                            .changed();
                        let l = ui.label(tr("Speed"));
                        changed |= ui
                            .add(
                                crate::calc::drag(&mut f.speed_mm_min)
                                    .range(1.0..=60_000.0)
                                    .speed(10.0),
                            )
                            .labelled_by(l.id)
                            .on_hover_text("mm/min")
                            .changed();
                        ui.end_row();
                        let l = ui.label(tr("Passes"));
                        changed |= ui
                            .add(crate::calc::drag(&mut f.passes).range(1..=50))
                            .labelled_by(l.id)
                            .changed();
                        if f.mode == LayerMode::Fill {
                            let l = ui.label(tr("Interval"));
                            changed |= ui
                                .add(
                                    crate::calc::drag(&mut f.interval_mm)
                                        .range(0.01..=2.0)
                                        .speed(0.005)
                                        .suffix(" mm"),
                                )
                                .labelled_by(l.id)
                                .on_hover_text(tr("Distance between fill lines"))
                                .changed();
                        }
                        ui.end_row();
                        if f.mode == LayerMode::Fill {
                            let l = ui.label(tr("Angle"));
                            changed |= ui
                                .add(
                                    crate::calc::drag(&mut f.angle_offset_deg)
                                        .range(-180.0..=180.0)
                                        .speed(1.0)
                                        .suffix("°"),
                                )
                                .labelled_by(l.id)
                                .on_hover_text(tr(
                                    "Turned against the layer's own fill lines: 90° crosses them",
                                ))
                                .changed();
                        }
                        if has_z {
                            let l = ui.label(tr("Focus"));
                            changed |= ui
                                .add(
                                    crate::calc::drag(&mut f.z_offset_mm)
                                        .range(-20.0..=20.0)
                                        .speed(0.1)
                                        .suffix(" mm"),
                                )
                                .labelled_by(l.id)
                                .on_hover_text(tr(
                                    "Focus offset: + lifts the laser (softer, wider)",
                                ))
                                .changed();
                        }
                        ui.end_row();
                    });
                if f.mode == LayerMode::Fill {
                    ui.horizontal_wrapped(|ui| {
                        changed |= ui
                            .checkbox(&mut f.crosshatch, tr("Cross-hatch"))
                            .on_hover_text(tr(
                                "A second fill at right angles: darker, more even results.",
                            ))
                            .changed();
                        changed |= ui
                            .selectable_value(&mut f.bidirectional, true, tr("Both ways"))
                            .changed();
                        changed |= ui
                            .selectable_value(&mut f.bidirectional, false, tr("One way"))
                            .changed();
                        ui.label(tr("Overscan"));
                        changed |= ui
                            .add(
                                crate::calc::drag(&mut f.overscan_mm)
                                    .range(0.0..=20.0)
                                    .speed(0.1)
                                    .suffix(" mm"),
                            )
                            .changed();
                    });
                } else {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(tr("Line width"));
                        changed |= ui
                            .add(
                                crate::calc::drag(&mut f.line_width_mm)
                                    .range(0.0..=20.0)
                                    .speed(0.02)
                                    .suffix(" mm"),
                            )
                            .on_hover_text(tr("0 = one line"))
                            .changed();
                        if f.line_width_mm > 0.1 {
                            for side in beamistry_core::LineSide::ALL {
                                changed |= ui
                                    .selectable_value(&mut f.line_side, side, tr(side.label()))
                                    .changed();
                            }
                        }
                    });
                }
                ui.horizontal_wrapped(|ui| {
                    ui.label(tr("Air"));
                    for (m, t) in [
                        (AirMode::Machine, tr("As set")),
                        (AirMode::On, tr("On")),
                        (AirMode::Off, tr("Off")),
                    ] {
                        changed |= ui.selectable_value(&mut f.air, m, t).changed();
                    }
                });
            });
        ui.add_space(4.0);
    }
    if let Some(k) = remove {
        list.remove(k);
        changed = true;
    }
    if ui
        .small_button(tr("+ Add a pass"))
        .on_hover_text(tr(
            "Another run over the same shapes with its own settings: a clean-up, an outline, a polish… Name it and set it up.",
        ))
        .clicked()
    {
        let name = crate::i18n::tf("Pass {}", &[&(list.len() + 2)]);
        list.push(FollowUp::blank(&name));
        changed = true;
    }
    changed
}
