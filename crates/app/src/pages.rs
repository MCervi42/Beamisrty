// SPDX-License-Identifier: AGPL-3.0-or-later
//! Full-page steps: choosing the machine and the material.

use beamistry_core::{Connection, Firmware};
use egui::{vec2, Align, CornerRadius, Layout, Margin, RichText, Sense, Stroke, Ui};

use crate::app::{App, Phase};
use crate::i18n::{tf, tr};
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
    // The card's click is registered before its contents, so buttons on
    // the card get their own clicks (a click sense added afterwards would
    // sit on top of them and swallow them).
    ui.scope_builder(egui::UiBuilder::new().sense(Sense::click()), |ui| {
        frame.show(ui, |ui| {
            ui.set_width(width - 28.0);
            ui.set_min_height(96.0);
            ui.vertical(|ui| {
                ui.set_max_width(width - 28.0);
                add(ui);
            });
        });
    })
    .response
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

        intro(app, ui);

        // Three cards a row, two on a narrow window.
        let cols = if ui.available_width() < 820.0 { 2 } else { 3 };
        let gap = 12.0;
        let card_w = (ui.available_width() - gap * (cols as f32 - 1.0)) / cols as f32;
        let mut use_idx = None;
        let mut edit_idx = None;
        let mut delete_idx = None;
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
                        let head = active
                            .then(|| app.head_mode_label().map(|m| (m, app.laser_config_loaded())))
                            .flatten();
                        let resp = choice_card(ui, card_w, active, |ui| {
                            ui.horizontal(|ui| {
                                theme::label_fit(
                                    ui,
                                    RichText::new(&p.name).strong().size(15.0),
                                    if active { 70.0 } else { 0.0 },
                                );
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
                                    "{} · {:.0} × {:.0} mm · {:.0} W",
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
                                        tr("USB port not set").into()
                                    } else {
                                        port.clone()
                                    }
                                }
                                Connection::Moonraker { url } => url.clone(),
                            };
                            theme::label_fit(ui, RichText::new(conn).color(theme::muted()).size(12.0), 0.0);
                            if let Some((mode, laser)) = head {
                                {
                                    ui.label(
                                        RichText::new(tf("Head: {}", &[&mode]))
                                            .color(if laser { theme::accent() } else { theme::ok() })
                                            .strong()
                                            .size(12.0),
                                    );
                                }
                            }
                            if p.firmware == Firmware::Klipper && p.klipper.is_none() {
                                ui.label(
                                    RichText::new(tr("Laser not set up yet"))
                                        .color(theme::warn())
                                        .size(12.0),
                                );
                            }
                            ui.add_space(4.0);
                            ui.horizontal_wrapped(|ui| {
                                if !active && ui.add(theme::primary_button(tr("Use"))).clicked() {
                                    use_idx = Some(idx);
                                }
                                if ui.button(tr("Edit")).clicked() {
                                    edit_idx = Some(idx);
                                }
                                if ui
                                    .button(tr("Delete"))
                                    .on_hover_text(tr("Remove this machine from Beamistry"))
                                    .clicked()
                                {
                                    delete_idx = Some(idx);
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
                            tr("Add a Klipper machine (recommended)"),
                            tr("Printer, toolchanger or laser running Klipper, through Moonraker. Full setup assistant, safety in the firmware, camera, macros."),
                        )
                        .clicked()
                    {
                        add_kind = Some(Firmware::Klipper);
                    } else if i == n + 1
                        && add_card(
                            ui,
                            card_w,
                            tr("Add a GRBL laser"),
                            tr("Diode laser engravers on GRBL, over USB"),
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
        if let Some(idx) = delete_idx {
            app.machine_delete = Some(idx);
        }
        delete_machine_dialog(app, ui.ctx());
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
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add(theme::primary_button(tr("Continue: choose material ›")))
                    .clicked()
                {
                    workflow::go(app, Phase::Material);
                }
                ui.checkbox(
                    &mut app.settings.start_in_design,
                    tr("Next time, open straight into Design"),
                );
            });
        }
    });
}

/// "How it works" for new users: the four steps, with pictures. Always
/// there until a machine is added; closable after that.
fn intro(app: &mut App, ui: &mut Ui) {
    let first = !app.settings.has_machine();
    if app.settings.intro_hidden && !first {
        return;
    }
    use crate::illustrate as il;
    let steps: [(il::Draw, &str, &str); 4] = [
        (&il::step_machine, tr("1  Machine"), tr("Add your Klipper printer or GRBL laser once. Beamistry sets the laser up in Klipper for you.")),
        (&il::step_material, tr("2  Material"), tr("Pick what you're cutting: power, speed and passes for each kind of line come with it.")),
        (&il::step_design, tr("3  Design"), tr("Import SVG, DXF or images, draw, write text, or make boxes and gears from the Make menu.")),
        (&il::step_run, tr("4  Prepare and run"), tr("Place the job on the bed, frame it, go through the checklist, and start.")),
    ];
    theme::card().show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            ui.label(RichText::new(tr("How Beamistry works")).strong().size(15.0));
            if !first {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.small_button(tr("Hide")).clicked() {
                        app.settings.intro_hidden = true;
                    }
                });
            }
        });
        ui.add_space(6.0);
        let gap = 10.0;
        let cols = if ui.available_width() < 700.0 { 2 } else { 4 };
        let w = (ui.available_width() - gap * (cols as f32 - 1.0)) / cols as f32;
        for row in steps.chunks(cols) {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                for (draw, title, text) in row {
                    ui.allocate_ui_with_layout(
                        vec2(w, 0.0),
                        egui::Layout::top_down(egui::Align::Min),
                        |ui| {
                            ui.set_width(w);
                            let (pic, _) = ui.allocate_exact_size(vec2(w, 64.0), Sense::hover());
                            let p = ui.painter_at(pic);
                            p.rect_filled(pic, 8.0, theme::bg().gamma_multiply(0.6));
                            draw(&p, pic.shrink2(vec2(w * 0.25, 10.0)));
                            ui.add_space(4.0);
                            ui.label(RichText::new(*title).strong());
                            ui.add(
                                egui::Label::new(
                                    RichText::new(*text).size(12.0).color(theme::muted()),
                                )
                                .wrap(),
                            );
                        },
                    );
                }
            });
            ui.add_space(gap);
        }
    });
    ui.add_space(14.0);
}

/// Asks before removing a saved machine.
fn delete_machine_dialog(app: &mut App, ctx: &egui::Context) {
    let Some(idx) = app.machine_delete else {
        return;
    };
    let Some(name) = app.settings.profiles.get(idx).map(|p| p.name.clone()) else {
        app.machine_delete = None;
        return;
    };
    let modal = egui::Modal::new(egui::Id::unique("delete-machine")).show(ctx, |ui| {
        ui.set_width(theme::fit_width(ctx, 380.0));
        ui.heading(tf("Delete \"{}\"?", &[&name]));
        ui.add_space(6.0);
        ui.add(
            egui::Label::new(
                RichText::new(tr(
                    "Its settings, devices, macros and saved points are removed from Beamistry. \
                     Nothing on the machine itself changes: a Klipper printer keeps its config.",
                ))
                .color(theme::muted()),
            )
            .wrap(),
        );
        ui.add_space(10.0);
        let mut decision = None;
        ui.horizontal_wrapped(|ui| {
            if ui.add(theme::danger_button(tr("Delete"))).clicked() {
                decision = Some(true);
            }
            if ui.button(tr("Cancel")).clicked() {
                decision = Some(false);
            }
        });
        decision
    });
    match modal.inner {
        Some(true) => {
            app.machine_delete = None;
            app.delete_machine(idx);
            app.info(tf("Deleted {}", &[&name]));
        }
        Some(false) => app.machine_delete = None,
        None if modal.should_close() => app.machine_delete = None,
        None => {}
    }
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
    page(ui, |ui| crate::materials_ui::page(app, ui));
}
