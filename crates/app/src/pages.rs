// SPDX-License-Identifier: GPL-3.0-or-later
//! Full-page steps: choosing the machine and the material.

use egui::{vec2, Align, CornerRadius, DragValue, Layout, Margin, RichText, Sense, Stroke, Ui};
use openlaser_core::materials::{self, Material};
use openlaser_core::{Connection, Firmware, Operation};

use crate::app::{App, Phase};
use crate::i18n::tr;
use crate::setup_wizard::{self, Wizard};
use crate::{theme, workflow};

/// Centres page content in a readable column.
fn page(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    egui::Frame::new().fill(theme::bg()).show(ui, |ui| {
        ui.set_min_size(ui.available_size());
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let w = ui.available_width().min(1040.0);
                let pad = ((ui.available_width() - w) / 2.0).max(16.0);
                ui.add_space(24.0);
                ui.horizontal(|ui| {
                    ui.add_space(pad);
                    ui.allocate_ui_with_layout(
                        vec2(w - 32.0, 0.0),
                        Layout::top_down(Align::Min),
                        |ui| {
                            ui.set_max_width(w - 32.0);
                            add(ui);
                        },
                    );
                });
                ui.add_space(32.0);
            });
    });
}

fn choice_card(
    ui: &mut Ui,
    width: f32,
    selected: bool,
    add: impl FnOnce(&mut Ui),
) -> egui::Response {
    let frame = egui::Frame::new()
        .fill(if selected {
            theme::surface_hi()
        } else {
            theme::surface()
        })
        .stroke(Stroke::new(
            if selected { 1.5 } else { 1.0 },
            if selected {
                theme::accent()
            } else {
                theme::border()
            },
        ))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::same(14));
    let resp = frame
        .show(ui, |ui| {
            ui.set_width(width - 28.0);
            ui.set_min_height(96.0);
            ui.vertical(|ui| {
                ui.set_max_width(width - 28.0);
                add(ui);
            });
        })
        .response;
    ui.interact(resp.rect, resp.id.with("click"), Sense::click())
}

// ---- machine ----------------------------------------------------------------

pub fn machine_page(app: &mut App, ui: &mut Ui) {
    page(ui, |ui| {
        if app.wizard.is_some() {
            // Focus on the assistant: one task on screen at a time.
            ui.heading(RichText::new(tr("Machine setup")).size(22.0));
            ui.add_space(12.0);
            setup_wizard::show(app, ui);
            return;
        }
        ui.heading(RichText::new(tr("Which machine are you using?")).size(22.0));
        ui.label(
            RichText::new(tr(
                "Pick a saved machine, or add one. You can change this at any time.",
            ))
            .color(theme::muted()),
        );
        ui.add_space(16.0);

        let cols = 3;
        let gap = 12.0;
        let card_w = (ui.available_width() - gap * (cols as f32 - 1.0)) / cols as f32;
        let mut use_idx = None;
        let mut edit_idx = None;
        let mut add_kind = None;
        let n = app.settings.profiles.len();
        let rows = (n + 2).div_ceil(cols); // profiles, then the two "add" cards
        let mut i = 0;
        for _ in 0..rows {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                for _ in 0..cols {
                    if i < n {
                        let p = app.settings.profiles[i].clone();
                        let active = i == app.settings.active_profile;
                        let idx = i;
                        let resp = choice_card(ui, card_w, active, |ui| {
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(&p.name).strong().size(15.0));
                                if active {
                                    ui.label(
                                        RichText::new(tr("IN USE"))
                                            .size(10.5)
                                            .color(theme::accent())
                                            .strong(),
                                    );
                                }
                            });
                            ui.label(
                                RichText::new(format!(
                                    "{} · {:.0} × {:.0} mm · {:.0} W laser",
                                    p.firmware.label(),
                                    p.bed_width_mm,
                                    p.bed_height_mm,
                                    p.laser_watts
                                ))
                                .color(theme::muted()),
                            );
                            let conn = match &p.connection {
                                Connection::Serial { port, .. } => {
                                    if port.is_empty() {
                                        "USB port not set".into()
                                    } else {
                                        port.clone()
                                    }
                                }
                                Connection::Moonraker { url } => url.clone(),
                            };
                            ui.label(RichText::new(conn).color(theme::muted()).size(12.0));
                            if p.firmware == Firmware::Klipper && p.klipper.is_none() {
                                ui.label(
                                    RichText::new(tr("Laser not set up yet"))
                                        .color(theme::warn())
                                        .size(12.0),
                                );
                            }
                            ui.add_space(4.0);
                            ui.horizontal(|ui| {
                                if !active && ui.add(theme::primary_button(tr("Use"))).clicked() {
                                    use_idx = Some(idx);
                                }
                                if ui.button(tr("Edit")).clicked() {
                                    edit_idx = Some(idx);
                                }
                            });
                        });
                        if resp.clicked() {
                            use_idx = Some(idx);
                        }
                    } else if i == n
                        && add_card(
                            ui,
                            card_w,
                            "Add a Klipper printer",
                            "3D printer or toolchanger with a laser, through Moonraker",
                        )
                        .clicked()
                    {
                        add_kind = Some(Firmware::Klipper);
                    } else if i == n + 1
                        && add_card(
                            ui,
                            card_w,
                            "Add a GRBL laser",
                            "Diode laser engraver over USB",
                        )
                        .clicked()
                    {
                        add_kind = Some(Firmware::Grbl);
                    }
                    i += 1;
                }
            });
            ui.add_space(gap);
        }

        if let Some(idx) = use_idx {
            app.settings.active_profile = idx;
            if app.is_connected() {
                app.disconnect();
            }
        }
        if let Some(idx) = edit_idx {
            app.wizard = Some(Wizard::edit(
                idx,
                app.settings.profiles[idx].clone(),
                ui.ctx().clone(),
            ));
        }
        if let Some(kind) = add_kind {
            app.wizard = Some(Wizard::new_machine(kind, ui.ctx().clone()));
        }

        if app.settings.has_machine() {
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui
                    .add(theme::primary_button(tr("Continue: choose material ›")))
                    .clicked()
                {
                    workflow::go(app, Phase::Material);
                }
                ui.checkbox(
                    &mut app.settings.start_in_design,
                    "Next time, open straight into Design",
                );
            });
        }
    });
}

fn add_card(ui: &mut Ui, width: f32, title: &str, sub: &str) -> egui::Response {
    let resp = egui::Frame::new()
        .stroke(Stroke::new(1.0, theme::border()))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::same(14))
        .show(ui, |ui| {
            ui.set_width(width - 28.0);
            ui.set_min_height(96.0);
            ui.vertical(|ui| {
                ui.label(
                    RichText::new(format!("+  {title}"))
                        .strong()
                        .size(15.0)
                        .color(theme::accent()),
                );
                ui.label(RichText::new(sub).color(theme::muted()));
            });
        })
        .response;
    let resp = ui.interact(resp.rect, resp.id.with("add"), Sense::click());
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp.on_hover_text(title.to_string())
}

// ---- material ---------------------------------------------------------------

pub fn material_page(app: &mut App, ui: &mut Ui) {
    let lib = materials::library();
    let watts = app.settings.profile().laser_watts;
    page(ui, |ui| {
        ui.heading(RichText::new(tr("What are you working with?")).size(22.0));
        ui.label(
            RichText::new(format!(
                "Pick a material to fill in starting settings for your {watts:.0} W laser. \
                 You can fine-tune every layer afterwards."
            ))
            .color(theme::muted()),
        );
        ui.add_space(12.0);

        let mut cats: Vec<&'static str> = lib.iter().map(|m| m.category).collect();
        cats.dedup();
        ui.horizontal_wrapped(|ui| {
            if ui
                .selectable_label(app.material_category.is_none(), "All")
                .clicked()
            {
                app.material_category = None;
            }
            for c in cats {
                if ui
                    .selectable_label(app.material_category == Some(c), c)
                    .clicked()
                {
                    app.material_category = Some(c);
                }
            }
        });
        ui.add_space(12.0);

        let chosen_id = app.doc.material.as_ref().map(|m| m.id.clone());
        let shown: Vec<&Material> = lib
            .iter()
            .filter(|m| app.material_category.is_none_or(|c| c == m.category))
            .collect();
        let cols = 4;
        let gap = 10.0;
        let card_w = (ui.available_width() - gap * (cols as f32 - 1.0)) / cols as f32;
        let mut pick: Option<Material> = None;
        for row in shown.chunks(cols) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                for m in row {
                    let selected = chosen_id.as_deref() == Some(m.id);
                    let resp = choice_card(ui, card_w, selected, |ui| {
                        ui.label(RichText::new(m.name).strong());
                        ui.label(
                            RichText::new(format!("{} · {} mm", m.category, m.thickness_mm))
                                .color(theme::muted())
                                .size(12.0),
                        );
                        let ops: Vec<&str> = Operation::ALL
                            .iter()
                            .filter(|op| m.preset(**op).is_some())
                            .map(|op| op.label())
                            .collect();
                        ui.label(
                            RichText::new(ops.join(" · "))
                                .color(theme::accent())
                                .size(12.0),
                        );
                    });
                    if resp.on_hover_text(m.note).clicked() {
                        pick = Some((*m).clone());
                    }
                }
            });
            ui.add_space(gap);
        }
        if let Some(m) = pick {
            let t = m.thickness_mm;
            app.apply_material(&m, t);
        }

        if let Some(m) = app.material() {
            ui.add_space(8.0);
            theme::card().show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label(RichText::new(m.name).strong().size(16.0));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.button(tr("Clear material")).clicked() {
                            app.checkpoint();
                            app.doc.material = None;
                            app.touched();
                        }
                    });
                });
                ui.label(RichText::new(m.note).color(theme::muted()));
                ui.add_space(6.0);
                let mut thickness = app
                    .doc
                    .material
                    .as_ref()
                    .map_or(m.thickness_mm, |c| c.thickness_mm);
                ui.horizontal(|ui| {
                    let lbl = ui.label(tr("Thickness"));
                    let r = ui
                        .add(
                            DragValue::new(&mut thickness)
                                .range(0.1..=50.0)
                                .speed(0.1)
                                .suffix(" mm"),
                        )
                        .labelled_by(lbl.id);
                    if r.changed() {
                        if let Some(c) = app.doc.material.as_mut() {
                            c.thickness_mm = thickness;
                        }
                        app.rev += 1;
                    }
                    if r.drag_stopped() || r.lost_focus() {
                        app.apply_material(&m, thickness);
                    }
                });
                ui.add_space(6.0);
                egui::Grid::new("presets")
                    .striped(true)
                    .spacing(vec2(24.0, 6.0))
                    .show(ui, |ui| {
                        for h in ["Operation", "Speed", "Power", "Passes"] {
                            ui.label(RichText::new(h).color(theme::muted()).size(12.0));
                        }
                        ui.end_row();
                        for op in Operation::ALL {
                            match m.settings_for(op, watts, thickness) {
                                Some(s) => {
                                    ui.label(op.label());
                                    ui.label(format!("{:.0} mm/min", s.speed_mm_min));
                                    ui.label(format!("{:.0} %", s.power_pct));
                                    ui.label(s.passes.to_string());
                                }
                                None => {
                                    ui.label(RichText::new(op.label()).color(theme::muted()));
                                    ui.label(
                                        RichText::new(tr("not with a diode laser"))
                                            .color(theme::muted()),
                                    );
                                    ui.label("");
                                    ui.label("");
                                }
                            }
                            ui.end_row();
                        }
                    });
                ui.add_space(6.0);
                ui.label(
                    RichText::new(
                        tr("These are starting points. Test on a scrap piece first: every laser, lens \
                         and batch of material is different."),
                    )
                    .color(theme::warn())
                    .size(12.0),
                );
            });
        }

        ui.add_space(16.0);
        ui.horizontal(|ui| {
            if ui
                .add(theme::primary_button(tr("Continue: design ›")))
                .clicked()
            {
                workflow::go(app, Phase::Design);
            }
            if app.doc.material.is_none() && ui.button(tr("Skip: I'll set it up myself")).clicked()
            {
                workflow::go(app, Phase::Design);
            }
        });
    });
}
