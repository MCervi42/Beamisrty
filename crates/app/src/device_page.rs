// SPDX-License-Identifier: GPL-3.0-or-later
//! The Device page: the machine's own controls, like the Device tab in
//! slicers. Status, temperatures, homing, the printer's macros, devices,
//! console, and a link to the printer's web interface.

use beamistry_core::{Connection, Firmware};
use beamistry_drivers::Command;
use egui::{vec2, DragValue, RichText, Ui};

use crate::app::{App, Link};
use crate::i18n::{tf, tr};
use crate::{controls, theme, workflow};

/// Mainsail/Fluidd usually run on the same host as Moonraker, on port 80.
fn web_ui_url(moonraker: &str) -> String {
    let u = moonraker.trim().trim_end_matches('/');
    let u = if u.starts_with("http") {
        u.to_string()
    } else {
        format!("http://{u}")
    };
    u.strip_suffix(":7125").map(str::to_string).unwrap_or(u)
}

pub fn show(app: &mut App, ui: &mut Ui) {
    egui::Frame::new().fill(theme::bg()).show(ui, |ui| {
        ui.set_min_size(ui.available_size());
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                egui::Frame::new()
                    .inner_margin(20)
                    .show(ui, |ui| page(app, ui));
            });
    });
}

fn page(app: &mut App, ui: &mut Ui) {
    let prof = app.settings.profile().clone();
    let connected = app.is_connected();
    // Name and state on one line (a long name is cut short), the buttons
    // on the next, so neither covers the other.
    ui.horizontal(|ui| {
        theme::label_fit(ui, RichText::new(&prof.name).size(22.0).strong(), 220.0);
        ui.label(RichText::new(prof.firmware.label()).color(theme::muted()));
        let state = if app.status.state.is_empty() {
            "-".to_string()
        } else {
            app.status.state.clone()
        };
        ui.label(
            RichText::new(tf("State: {}", &[&state])).color(if connected {
                theme::ok()
            } else {
                theme::muted()
            }),
        );
    });
    ui.add_space(4.0);
    ui.horizontal_wrapped(|ui| {
        if ui
            .button(tf("‹ Back to {}", &[&app.last_flow_phase.label()]))
            .clicked()
        {
            let back = app.last_flow_phase;
            workflow::go(app, back);
        }
        {
            if ui
                .add_enabled(connected, theme::danger_button(tr("EMERGENCY STOP")))
                .on_hover_text(tr(
                    "Halts the firmware at once (Klipper M112). Restart the firmware afterwards.",
                ))
                .clicked()
            {
                app.machine.send(Command::EmergencyStop);
                app.job_running = false;
                app.error(tr("Emergency stop sent."));
            }
            if let Connection::Moonraker { url } = &prof.connection {
                if ui
                    .button(tr("Open web interface"))
                    .on_hover_text(tr("Mainsail or Fluidd, in your browser"))
                    .clicked()
                {
                    ui.ctx().open_url(egui::OpenUrl::new_tab(web_ui_url(url)));
                }
                if ui
                    .add_enabled(connected, egui::Button::new(tr("Restart firmware")))
                    .clicked()
                {
                    app.machine.send(Command::FirmwareRestart);
                }
            }
        }
    });
    ui.add_space(12.0);

    if !matches!(app.link, Link::Connected(_)) {
        controls::connection_card(app, ui);
        return;
    }

    let col_w = ((ui.available_width() - 16.0) / 2.0).max(320.0);
    ui.horizontal_top(|ui| {
        ui.allocate_ui_with_layout(
            vec2(col_w, 0.0),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                ui.set_max_width(col_w);
                if app.swappable_head() {
                    controls::head_card(app, ui);
                    ui.add_space(10.0);
                }
                if let beamistry_core::Connection::Moonraker { url } = prof.connection.clone() {
                    theme::card().show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        crate::backups::panel(app, ui, &url);
                    });
                    ui.add_space(10.0);
                }
                if crate::webcam::available(app) {
                    theme::section_label(ui, tr("Camera"));
                    let w = ui.available_width();
                    crate::webcam::show(app, ui, w);
                    ui.add_space(10.0);
                }
                if prof.firmware == Firmware::Klipper {
                    theme::section_label(ui, tr("Temperatures"));
                    temperatures(app, ui);
                    ui.add_space(10.0);
                }
                theme::section_label(ui, tr("Position"));
                controls::position_card(app, ui);
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .button(tr("Laser test…"))
                        .on_hover_text(tr("Fire the laser on purpose: a dot or a short line at a power you choose"))
                        .clicked()
                    {
                        crate::laser_test::open(app);
                    }
                    if ui.button(tr("Home all")).clicked() {
                        app.run_now(if prof.firmware == Firmware::Grbl {
                            "$H".into()
                        } else {
                            "G28".into()
                        });
                    }
                    if let Some(h) = &app.status.homed {
                        ui.label(
                            RichText::new(tf(
                                "Homed: {}",
                                &[&if h.is_empty() { tr("none") } else { h.as_str() }],
                            ))
                            .color(theme::muted()),
                        );
                    }
                });
                ui.add_space(10.0);
                theme::section_label(ui, tr("Z and focus"));
                controls::z_card(app, ui);
            },
        );
        ui.allocate_ui_with_layout(
            vec2(col_w, 0.0),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                ui.set_max_width(col_w);
                theme::section_label(ui, tr("Devices"));
                controls::devices_card(app, ui);
                ui.add_space(10.0);
                theme::section_label(ui, tr("Macros"));
                controls::macros_card(app, ui);
                ui.add_space(10.0);
                theme::section_label(ui, tr("Console"));
                controls::console(app, ui);
            },
        );
    });
}

fn temperatures(app: &mut App, ui: &mut Ui) {
    let temps = app.status.temps.clone();
    theme::card().show(ui, |ui| {
        ui.set_width(ui.available_width());
        if temps.is_empty() {
            ui.label(RichText::new(tr("No heaters reported.")).color(theme::muted()));
            return;
        }
        egui::Grid::new("temps")
            .num_columns(3)
            .spacing(vec2(16.0, 6.0))
            .show(ui, |ui| {
                for t in &temps {
                    let name = t
                        .name
                        .trim_start_matches("temperature_sensor ")
                        .trim_start_matches("heater_generic ");
                    let lbl = ui.label(name);
                    ui.label(RichText::new(format!("{:.1} °C", t.actual)).strong());
                    if let Some(target) = t.target {
                        let mut v = target;
                        let r = ui
                            .add(
                                DragValue::new(&mut v)
                                    .range(0.0..=350.0)
                                    .suffix(" °C target"),
                            )
                            .labelled_by(lbl.id);
                        if r.lost_focus() || r.drag_stopped() {
                            let heater = t.name.trim_start_matches("heater_generic ");
                            app.run_now(format!(
                                "SET_HEATER_TEMPERATURE HEATER={heater} TARGET={v:.0}"
                            ));
                        }
                    } else {
                        ui.label("");
                    }
                    ui.end_row();
                }
            });
        ui.add_space(4.0);
        if ui
            .button(tr("Cool down: all heaters off"))
            .on_hover_text(tr("Useful before laser jobs on a toolchanger"))
            .clicked()
        {
            app.run_now("TURN_OFF_HEATERS".into());
        }
    });
}

#[cfg(test)]
mod tests {
    #[test]
    fn web_ui_address() {
        assert_eq!(super::web_ui_url("voron.local:7125"), "http://voron.local");
        assert_eq!(super::web_ui_url("http://10.0.0.5"), "http://10.0.0.5");
    }
}
