// SPDX-License-Identifier: AGPL-3.0-or-later
//! Machine controls shared by the Prepare and Run steps.

use beamistry_drivers::Command;
use egui::{vec2, CornerRadius, Key, Margin, RichText, Ui};

use crate::app::{App, Link, Phase};
use crate::i18n::{tf, tr};
use crate::icons::{self, Icon};
use crate::theme;

/// The active machine, with Connect/Disconnect.
pub fn connection_card(app: &mut App, ui: &mut Ui) {
    theme::card().show(ui, |ui| {
        ui.set_width(ui.available_width());
        let p = app.settings.profile().clone();
        ui.horizontal(|ui| {
            theme::label_fit(ui, RichText::new(&p.name).strong(), 150.0);
            ui.label(
                RichText::new(p.firmware.label())
                    .color(theme::muted())
                    .size(11.5),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.small_button(tr("Change")).clicked() {
                    app.phase = Phase::Machine;
                }
            });
        });
        let target = match p.connection.url() {
            "" => tr("No address set").to_string(),
            url => url.to_string(),
        };
        theme::label_fit(
            ui,
            RichText::new(target).color(theme::muted()).size(12.0),
            0.0,
        );
        ui.add_space(4.0);
        match app.link.clone() {
            Link::Connected(d) => {
                ui.horizontal(|ui| {
                    theme::label_fit(ui, RichText::new(d).color(theme::ok()), 110.0);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button(tr("Disconnect")).clicked() {
                            app.disconnect();
                        }
                    });
                });
            }
            Link::Connecting => {
                ui.horizontal_wrapped(|ui| {
                    ui.spinner();
                    ui.label(tr("Connecting…"));
                });
            }
            Link::Disconnected => {
                if ui.add(theme::primary_button(tr("Connect"))).clicked() {
                    app.connect();
                }
            }
        }
    });
}

/// Jog pad, home and position read-out.
/// Moving the head: X/Y pad, Z up and down beside it, the steps, the
/// position. Used on the Device page and in the bed corner guide.
pub fn jog_pad(app: &mut App, ui: &mut Ui) {
    let connected = app.is_connected();
    let z_present = app.settings.profile().z.present;
    ui.add_enabled_ui(connected && !app.job_running, |ui| {
        ui.horizontal_top(|ui| {
            // X and Y.
            egui::Grid::new(ui.scope_id().with("jog-xy"))
                .spacing(vec2(4.0, 4.0))
                .show(ui, |ui| {
                    let jog_btn = |ui: &mut Ui, icon: Icon, tip: &str| {
                        icons::button(ui, icon, false, 34.0, tip).clicked()
                    };
                    for cells in [
                        [(135, -1.0, 1.0), (90, 0.0, 1.0), (45, 1.0, 1.0)],
                        [(180, -1.0, 0.0), (-1, 0.0, 0.0), (0, 1.0, 0.0)],
                        [(225, -1.0, -1.0), (270, 0.0, -1.0), (315, 1.0, -1.0)],
                    ] {
                        for (deg, dx, dy) in cells {
                            if deg < 0 {
                                if jog_btn(ui, Icon::Home, "Home X and Y") {
                                    app.home_xy();
                                }
                            } else if jog_btn(ui, Icon::Arrow(deg), jog_tip(dx, dy)) {
                                app.jog(dx, dy);
                            }
                        }
                        ui.end_row();
                    }
                });
            // Z beside it, the same size.
            if z_present {
                ui.add_space(6.0);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 4.0;
                    if icons::button(ui, Icon::Arrow(90), false, 34.0, "Z up").clicked() {
                        app.jog_z(app.settings.z_step_mm);
                    }
                    ui.add_sized([34.0, 34.0], egui::Label::new(RichText::new("Z").strong()));
                    if icons::button(ui, Icon::Arrow(270), false, 34.0, "Z down").clicked() {
                        app.jog_z(-app.settings.z_step_mm);
                    }
                });
            }
            ui.add_space(10.0);
            ui.vertical(|ui| {
                let small = |t: &str| RichText::new(t).color(theme::muted()).size(11.5);
                ui.label(small(tr("Step X/Y (mm)")));
                ui.horizontal_wrapped(|ui| {
                    for s in [0.1, 1.0, 10.0, 50.0] {
                        ui.selectable_value(&mut app.settings.jog_step_mm, s, format!("{s}"));
                    }
                });
                if z_present {
                    ui.label(small(tr("Step Z (mm)")));
                    ui.horizontal_wrapped(|ui| {
                        for s in [0.1, 1.0, 5.0, 10.0] {
                            ui.selectable_value(&mut app.settings.z_step_mm, s, format!("{s}"));
                        }
                    });
                }
                let lbl = ui.label(small(tr("Speed")));
                ui.add(
                    crate::calc::drag(&mut app.settings.jog_feed_mm_min)
                        .range(10.0..=20_000.0)
                        .speed(10.0)
                        .suffix(" mm/min"),
                )
                .labelled_by(lbl.id);
            });
        });
    });
    if let Some([x, y, z]) = app.status.position {
        ui.add_space(4.0);
        let off = app.settings.profile().laser_offset_mm;
        let text = if off == [0.0, 0.0] {
            format!("X {x:.2}   Y {y:.2}   Z {z:.2}")
        } else {
            // The laser's spot, where the offset puts it.
            format!("X {:.2}   Y {:.2}   Z {z:.2}", x + off[0], y + off[1])
        };
        ui.label(RichText::new(text).monospace().color(theme::muted()));
    }
}

/// The pointer: the laser at a tiny power, to see where the head is when
/// placing material or checking a spot. Stays on while the head moves and
/// turns itself off 5 minutes after the last move.
pub fn pointer_row(app: &mut App, ui: &mut Ui) {
    let connected = app.is_connected();
    let id = ui.make_persistent_id("pointer-power");
    let default = {
        let p = app.settings.profile().pointer_power_pct;
        if p > 0.0 {
            p.min(crate::laser_test::MAX_POINTER_POWER)
        } else {
            0.5
        }
    };
    let mut power: f64 = ui.data_mut(|d| *d.get_persisted_mut_or(id, default));
    let on = app.pointer.map(|(_, p)| p);
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new(tr("Pointer")).strong());
        for p in [0.2, 0.5, 1.0, 2.0] {
            if ui
                .selectable_label((power - p).abs() < 0.01, crate::laser_test::pct_label(p))
                .clicked()
            {
                power = p;
                // Already on: change its power at once.
                if on.is_some() {
                    app.pointer_on(power, app.settings.pointer_minutes);
                }
            }
        }
        let can = connected && !app.job_running;
        match on {
            Some(_) => {
                if ui.add_enabled(can, theme::danger_button(tr("Pointer off"))).clicked() {
                    app.laser_off_now();
                }
            }
            None => {
                if ui
                    .add_enabled(can, theme::primary_button(tr("Turn the pointer on")))
                    .on_hover_text(tr("Wear laser glasses. The laser at a tiny power so you see where the head is; it stays on while you move and turns itself off 5 minutes after the last move."))
                    .on_disabled_hover_text(tr("Connect to the machine first."))
                    .clicked()
                {
                    app.pointer_on(power, app.settings.pointer_minutes);
                }
            }
        }
    });
    if on.is_some() {
        ui.label(
            RichText::new(tr("Laser on at pointer power: wear laser glasses."))
                .size(11.5)
                .color(theme::danger()),
        );
    }
    ui.data_mut(|d| d.insert_persisted(id, power));
}

/// The head's movement and focus in one card: X/Y and Z, steps, homing,
/// the laser test, the bed corner guide, and focusing.
pub fn motion_card(app: &mut App, ui: &mut Ui) {
    let connected = app.is_connected();
    theme::card().show(ui, |ui| {
        ui.set_width(ui.available_width());
        jog_pad(app, ui);
        ui.add_space(6.0);
        pointer_row(app, ui);
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            if ui.add_enabled(connected && !app.job_running, egui::Button::new(tr("Home all"))).clicked() {
                app.home_all();
            }
            if ui
                .button(tr("Laser test…"))
                .on_hover_text(tr("Fire the laser on purpose: a dot or a short line at a power you choose"))
                .clicked()
            {
                crate::laser_test::open(app);
            }
            if ui
                .button(tr("Bed and axes…"))
                .on_hover_text(tr("Step by step: find the bed's corners (and the axes' real travel) with the laser's dot"))
                .clicked()
            {
                crate::bed_cal::open(app);
            }
            if let Some(h) = &app.status.homed {
                ui.label(
                    RichText::new(tf("Homed: {}", &[&if h.is_empty() { tr("none") } else { h.as_str() }]))
                        .color(theme::muted()),
                );
            }
        });
        ui.separator();
        focus_section(app, ui);
    });
}

fn jog_tip(dx: f64, dy: f64) -> &'static str {
    match (dx as i32, dy as i32) {
        (-1, 1) => "Jog up-left",
        (0, 1) => "Jog +Y",
        (1, 1) => "Jog up-right",
        (-1, 0) => "Jog -X",
        (1, 0) => "Jog +X",
        (-1, -1) => "Jog down-left",
        (0, -1) => "Jog -Y",
        _ => "Jog down-right",
    }
}

/// Machine messages and a command line.
pub fn console(app: &mut App, ui: &mut Ui) {
    let connected = app.is_connected();
    egui::CollapsingHeader::new(RichText::new(tr("Console")).strong())
        .default_open(false)
        .show(ui, |ui| {
            egui::Frame::new()
                .fill(theme::bg())
                .corner_radius(CornerRadius::same(6))
                .inner_margin(Margin::same(8))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    egui::ScrollArea::vertical()
                        .max_height(180.0)
                        .stick_to_bottom(true)
                        .show(ui, |ui| {
                            for line in &app.console {
                                ui.label(RichText::new(line).monospace().size(11.5));
                            }
                        });
                });
            ui.horizontal(|ui| {
                let resp = ui.add(
                    egui::TextEdit::singleline(&mut app.console_input)
                        .hint_text(tr("G-code or command"))
                        .desired_width(ui.available_width() - 60.0),
                );
                let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                let send = ui
                    .add_enabled(connected, egui::Button::new(tr("Send")))
                    .clicked();
                if (send || enter) && connected && !app.console_input.trim().is_empty() {
                    let line = std::mem::take(&mut app.console_input);
                    app.machine.send(Command::Send(line));
                    resp.request_focus();
                }
            });
        });
}

/// Material thickness, focus height and Z movement.
/// Material thickness and focus (inside the motion card).
pub fn focus_section(app: &mut App, ui: &mut Ui) {
    let connected = app.is_connected();
    let z = app.settings.profile().z.clone();
    {
        let mut t = app.thickness();
        ui.horizontal_wrapped(|ui| {
            let lbl = crate::help::label(ui, tr("Material thickness"), "thickness");
            if ui
                .add(
                    crate::calc::drag(&mut t)
                        .range(0.0..=100.0)
                        .speed(0.05)
                        .max_decimals(2)
                        .suffix(" mm"),
                )
                .labelled_by(lbl.id)
                .changed()
            {
                app.set_thickness(t);
            }
        });
        if !z.present {
            ui.label(
                RichText::new(tf(
                    "No motorised Z: raise the laser by hand so it focuses on the top of the {} mm material.",
                    &[&t],
                ))
                .color(theme::muted())
                .size(12.0),
            );
            return;
        }
        ui.label(
            RichText::new(tf(
                "Focus at Z {} mm  =  focus height {} + material {}",
                &[
                    &format!("{:.2}", z.focus_z(t)),
                    &format!("{:.2}", z.focus_height_mm),
                    &t,
                ],
            ))
            .strong(),
        );
        ui.label(
            RichText::new(if z.auto_focus {
                tr("Z moves there automatically when the job starts.")
            } else {
                tr("Automatic focus is off: move to focus before starting.")
            })
            .color(theme::muted())
            .size(12.0),
        );
        ui.add_space(4.0);
        ui.add_enabled_ui(connected && !app.job_running, |ui| {
            ui.horizontal_wrapped(|ui| {
                if ui.button(tr("Move to focus")).clicked() {
                    app.move_to_focus();
                }
                if ui
                    .button(tr("Focus is here"))
                    .on_hover_text(tr(
                        "Jog Z until the dot is sharpest on the material, then press this: \
                         Beamistry works out the focus height for you.",
                    ))
                    .clicked()
                {
                    app.set_focus_here();
                }
            });
        });
    }
}

/// Buttons and sliders for fans, lights, air and switches.
pub fn devices_card(app: &mut App, ui: &mut Ui) {
    let devices = app.settings.profile().devices.clone();
    theme::card().show(ui, |ui| {
        ui.set_width(ui.available_width());
        if devices.is_empty() {
            ui.label(
                RichText::new(tr(
                    "No devices yet: add fans, lights or air assist in Settings.",
                ))
                .color(theme::muted()),
            );
        }
        let connected = app.is_connected();
        ui.add_enabled_ui(connected, |ui| {
            for (i, d) in devices.iter().enumerate() {
                let level = app.device_levels.get(&i).copied().unwrap_or(0.0);
                let on = level > 0.0;
                let mut lbl_id = None;
                ui.horizontal(|ui| {
                    let lbl = theme::label_fit(ui, RichText::new(&d.name).strong(), 150.0);
                    lbl_id = Some(lbl.id);
                    ui.label(
                        RichText::new(tr(d.kind.label()))
                            .color(theme::muted())
                            .size(11.5),
                    );
                    if d.during_job {
                        ui.label(RichText::new(tr("auto")).color(theme::accent()).size(10.5))
                            .on_hover_text(tr("Switches on for every job"));
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let mut want = on;
                        if ui
                            .toggle_value(&mut want, if on { tr("On") } else { tr("Off") })
                            .labelled_by(lbl.id)
                            .clicked()
                        {
                            app.set_device(i, if want { 1.0 } else { 0.0 });
                        }
                    });
                });
                if d.dimmable() {
                    let mut pct = level * 100.0;
                    // Leaves room for the value box beside the slider.
                    ui.spacing_mut().slider_width = (ui.available_width() - 84.0).max(80.0);
                    let r = ui.add(
                        egui::Slider::new(&mut pct, 0.0..=100.0)
                            .suffix(" %")
                            .max_decimals(0),
                    );
                    let r = match lbl_id {
                        Some(id) => r.labelled_by(id),
                        None => r,
                    };
                    if r.drag_stopped() || (r.changed() && !r.dragged()) {
                        app.set_device(i, pct / 100.0);
                    } else if r.changed() {
                        app.device_levels.insert(i, pct / 100.0);
                    }
                }
                ui.add_space(4.0);
            }
        });
        if ui.small_button(tr("Edit devices…")).clicked() {
            app.settings_tab = crate::settings::Tab::Devices;
            app.settings_open = true;
        }
    });
}

/// User macros, and the printer's own Klipper macros.
pub fn macros_card(app: &mut App, ui: &mut Ui) {
    let macros = app.settings.profile().macros.clone();
    let printer = app.printer_macros.clone();
    let connected = app.is_connected();
    theme::card().show(ui, |ui| {
        ui.set_width(ui.available_width());
        if macros.is_empty() && printer.is_empty() {
            ui.label(
                RichText::new(tr("No macros yet: add your own in Settings.")).color(theme::muted()),
            );
        }
        ui.add_enabled_ui(connected && !app.job_running, |ui| {
            ui.horizontal_wrapped(|ui| {
                for (i, m) in macros.iter().enumerate() {
                    let tip = format!("{}\n\n{}", tr(m.trigger.label()), m.gcode);
                    if ui
                        .add(egui::Button::new(&m.name).wrap())
                        .on_hover_text(tip)
                        .clicked()
                    {
                        app.run_user_macro(i, false);
                    }
                }
            });
            if !printer.is_empty() {
                egui::CollapsingHeader::new(tf("Printer macros ({})", &[&printer.len()]))
                    .default_open(false)
                    .show(ui, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            for m in &printer {
                                if ui.add(egui::Button::new(m).small().wrap()).clicked() {
                                    app.run_now(m.clone());
                                }
                            }
                        });
                    });
            }
        });
        let hidden = app
            .all_macros
            .len()
            .saturating_sub(app.printer_macros.len());
        if hidden > 0 {
            ui.label(
                RichText::new(tf(
                    "{} printing macros hidden (Settings › Jobs and safety)",
                    &[&hidden],
                ))
                .size(11.0)
                .color(theme::muted()),
            );
        }
        if ui.small_button(tr("Edit macros…")).clicked() {
            app.settings_tab = crate::settings::Tab::Macros;
            app.settings_open = true;
        }
    });
}

/// Printer mode / laser mode for a swappable head (Hermit Crab and similar).
pub fn head_card(app: &mut App, ui: &mut Ui) {
    if !app.swappable_head() {
        return;
    }
    let connected = app.is_connected();
    let laser = app.laser_config_loaded();
    let busy = app.head_task.is_some();
    theme::card().show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(tr("Head")).strong());
            let (text, color) = match (connected, laser) {
                (false, _) => (tr("unknown (not connected)"), theme::muted()),
                (true, true) => (tr("Laser mode"), theme::accent()),
                (true, false) => (tr("Printer mode"), theme::ok()),
            };
            ui.label(RichText::new(text).color(color).strong());
        });
        if busy {
            ui.horizontal_wrapped(|ui| {
                ui.spinner();
                ui.label(tr("Switching: Klipper restarts, about 10–30 s…"));
            });
            return;
        }
        let can = connected && !app.job_running;
        // Works with Klipper stopped, too: Moonraker still answers.
        let repairing = app.repair_task.is_some();
        ui.horizontal_wrapped(|ui| {
            if repairing {
                ui.spinner();
            }
            if ui
                .add_enabled(!app.job_running && !repairing, egui::Button::new(tr("Repair config files")).small())
                .on_hover_text(tr(crate::setup_wizard::REPAIR_HELP))
                .clicked()
            {
                app.repair_head();
            }
        });
        if laser {
            ui.label(
                RichText::new(tr("Put the print head back on first, then switch.")).color(theme::muted()).size(12.0),
            );
            if ui
                .add_enabled(can, egui::Button::new(tr("Switch to printer mode")))
                .clicked()
            {
                app.head_confirm = Some(false);
            }
        } else {
            ui.label(
                RichText::new(tr("Fit the laser head, then switch. The print head's sections are turned off until you switch back."))
                    .color(theme::muted())
                    .size(12.0),
            );
            if ui
                .add_enabled(can, theme::primary_button(tr("Switch to laser mode")))
                .clicked()
            {
                app.head_confirm = Some(true);
            }
        }
        ui.label(
            RichText::new(tr(
                "On the printer's screen (Mainsail, Fluidd, KlipperScreen), the macros \
                 OPENLASER_PRINTER_MODE and OPENLASER_LASER_MODE ask Beamistry to switch while it's \
                 connected. Klipper can't change its own config files, so Beamistry does it. \
                 Reinstall the laser config if they're missing.",
            ))
            .color(theme::muted())
            .size(11.0),
        );
    });
}

/// Confirmation before switching modes.
pub fn head_confirm_dialog(app: &mut App, ctx: &egui::Context) {
    let Some(to_laser) = app.head_confirm else {
        return;
    };
    let sections = app
        .settings
        .profile()
        .klipper
        .as_ref()
        .map(|k| k.head_sections.clone())
        .unwrap_or_default();
    let mut close = false;
    let mut go = false;
    egui::Modal::new(egui::Id::unique("head-confirm")).show(ctx, |ui| {
        ui.set_width(460.0);
        ui.heading(if to_laser { tr("Switch to laser mode?") } else { tr("Switch to printer mode?") });
        ui.add_space(6.0);
        let list = sections
            .iter()
            .map(|s| beamistry_klipper::shared::describe_off(s))
            .collect::<Vec<_>>()
            .join(", ");
        ui.label(if to_laser {
            crate::i18n::tf("These sections are turned off: {}. Klipper restarts.", &[&list])
        } else {
            crate::i18n::tf("These sections are turned back on: {}. Klipper restarts.", &[&list])
        });
        ui.label(
            RichText::new(tr("Every changed file is backed up first. If Klipper doesn't start, the previous config is put back."))
                .color(theme::muted())
                .size(12.0),
        );
        ui.add_space(8.0);
        ui.horizontal_wrapped(|ui| {
            if ui.button(tr("Cancel")).clicked() {
                close = true;
            }
            if ui.add(theme::primary_button(tr("Switch"))).clicked() {
                go = true;
            }
        });
    });
    if go {
        app.head_confirm = None;
        app.switch_head(to_laser);
    } else if close {
        app.head_confirm = None;
    }
}
