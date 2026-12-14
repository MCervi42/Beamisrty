// SPDX-License-Identifier: AGPL-3.0-or-later
//! The machine controls: one panel over the canvas on Design, Prepare and
//! Run, so moving the head (X, Y and Z together, as on a 3D printer), the
//! pointer, homing, motors off, devices and macros are always at hand. Its
//! title shows how ready the job is.

use egui::{vec2, Align2, RichText};

use crate::app::{App, Link, Phase};
use crate::i18n::{tf, tr};
use crate::{controls, theme, workflow};

/// Where the machine controls sit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub enum DockSide {
    /// A window over the canvas, moved anywhere.
    #[default]
    Floating,
    /// A panel along the left edge, next to the tools.
    Left,
    /// A panel along the right edge, next to the settings.
    Right,
}

impl DockSide {
    pub const ALL: [DockSide; 3] = [DockSide::Floating, DockSide::Left, DockSide::Right];

    pub fn label(self) -> &'static str {
        match self {
            DockSide::Floating => "Floating",
            DockSide::Left => "Attached left",
            DockSide::Right => "Attached right",
        }
    }
}

fn shown(app: &App) -> bool {
    matches!(app.phase, Phase::Design | Phase::Prepare | Phase::Run)
        && app.settings.has_machine()
        && app.settings.dock_open
}

/// Title row buttons: where the panel sits, and close.
fn place_row(app: &mut App, ui: &mut egui::Ui, title: &str) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(title).strong());
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui
                .small_button("×")
                .on_hover_text(tr("Close (J)"))
                .clicked()
            {
                app.settings.dock_open = false;
            }
            for (side, glyph, tip) in [
                (DockSide::Right, "›", tr("Attach to the right")),
                (DockSide::Floating, tr("Float"), tr("Float over the canvas")),
                (DockSide::Left, "‹", tr("Attach to the left")),
            ] {
                if app.settings.dock_side != side
                    && ui.small_button(glyph).on_hover_text(tip).clicked()
                {
                    app.settings.dock_side = side;
                }
            }
        });
    });
    ui.separator();
}

/// The panel attached to a side, before the canvas is laid out.
pub fn attached(app: &mut App, ui: &mut egui::Ui) {
    if !shown(app) || app.settings.dock_side == DockSide::Floating {
        return;
    }
    let (ok, total) = workflow::readiness(app);
    let title = tf("Machine · ready {}/{}", &[&ok, &total]);
    let panel = match app.settings.dock_side {
        DockSide::Left => egui::Panel::left("machine-dock-side"),
        _ => egui::Panel::right("machine-dock-side"),
    };
    panel
        .resizable(true)
        .default_size(310.0)
        .min_size(280.0)
        .max_size(420.0)
        .frame(
            egui::Frame::new()
                .fill(theme::panel())
                .inner_margin(egui::Margin::same(10))
                .stroke(egui::Stroke::new(1.0, theme::border())),
        )
        .show(ui, |ui| {
            crate::welcome::mark(ui.ctx(), "dock", ui.max_rect());
            place_row(app, ui, &title);
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| body(app, ui));
        });
}

/// Shows the dock over the canvas area `area` (when floating).
pub fn show(app: &mut App, ctx: &egui::Context, area: egui::Rect) {
    if !matches!(app.phase, Phase::Design | Phase::Prepare | Phase::Run)
        || !app.settings.has_machine()
    {
        return;
    }
    if app.settings.dock_side != DockSide::Floating {
        motors_off_dialog(app, ctx);
        return;
    }
    let mut open = app.settings.dock_open;
    let (ok, total) = workflow::readiness(app);
    let title = tf("Machine · ready {}/{}", &[&ok, &total]);
    let win = egui::Window::new(title)
        .id(egui::Id::unique("machine-dock"))
        .default_pos(area.left_bottom() + vec2(12.0, -12.0))
        .pivot(Align2::LEFT_BOTTOM)
        .default_width(300.0)
        .resizable(false)
        .collapsible(true)
        .constrain_to(area)
        .open(&mut open);
    let shown = win.show(ctx, |ui| {
        ui.set_width(300.0);
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(tr("Attach:"))
                    .color(theme::muted())
                    .size(12.0),
            );
            if ui
                .small_button("‹")
                .on_hover_text(tr("Attach to the left"))
                .clicked()
            {
                app.settings.dock_side = DockSide::Left;
            }
            if ui
                .small_button("›")
                .on_hover_text(tr("Attach to the right"))
                .clicked()
            {
                app.settings.dock_side = DockSide::Right;
            }
        });
        egui::ScrollArea::vertical()
            .max_height((area.height() - 80.0).max(200.0))
            .show(ui, |ui| body(app, ui));
    });
    if let Some(r) = shown {
        crate::welcome::mark(ctx, "dock", r.response.rect);
    }
    app.settings.dock_open = open && app.settings.dock_open;
    motors_off_dialog(app, ctx);
}

fn body(app: &mut App, ui: &mut egui::Ui) {
    workflow::status_dots(app, ui);
    ui.add_space(4.0);
    match app.link {
        Link::Connected(_) => {}
        Link::Connecting => {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(tr("Connecting…"));
            });
            return;
        }
        Link::Disconnected => {
            ui.label(RichText::new(tr("Not connected")).color(theme::muted()));
            if ui.add(theme::primary_button(tr("Connect"))).clicked() {
                app.connect();
            }
            return;
        }
    }
    if let Some(axes) = app.must_home {
        ui.label(
            RichText::new(tf(
                "Motors were off: home {} before moving.",
                &[&axes.to_uppercase()],
            ))
            .color(theme::warn())
            .size(12.0),
        );
    }
    controls::jog_pad(app, ui);
    ui.add_space(4.0);
    controls::pointer_row(app, ui);
    ui.add_space(4.0);
    let can = app.is_connected() && !app.job_running;
    ui.horizontal_wrapped(|ui| {
        if ui
            .add_enabled(can, egui::Button::new(tr("Home all")))
            .clicked()
        {
            app.home_all();
        }
        if ui
            .add_enabled(can, egui::Button::new(tr("Motors off…")))
            .on_hover_text(tr("To move the head by hand. Homing is needed afterwards."))
            .clicked()
        {
            app.motors_off_ask = true;
        }
        if let Some(h) = &app.status.homed {
            let ok = h.contains('x') && h.contains('y');
            ui.label(
                RichText::new(if ok {
                    tf("Homed: {}", &[&h.to_uppercase()])
                } else {
                    tr("Not homed").to_string()
                })
                .size(12.0)
                .color(if ok { theme::ok() } else { theme::warn() }),
            );
        }
    });
    if app.swappable_head() {
        let laser = app.laser_config_loaded();
        ui.horizontal_wrapped(|ui| {
            if app.head_task.is_some() {
                ui.spinner();
                ui.label(tr("Switching modes…"));
                return;
            }
            ui.label(
                RichText::new(if laser {
                    tr("Laser mode")
                } else {
                    tr("Printer mode")
                })
                .size(12.0)
                .color(if laser { theme::accent() } else { theme::ok() }),
            );
            let label = if laser {
                tr("Back to printer mode…")
            } else {
                tr("Switch to laser mode…")
            };
            if ui.add_enabled(can, egui::Button::new(label)).clicked() {
                app.head_confirm = Some(!laser);
            }
        });
    }
    ui.horizontal_wrapped(|ui| {
        let on = app.remote.is_some();
        let label = if on
            && app
                .remote
                .as_ref()
                .is_some_and(crate::remote::Remote::phone_connected)
        {
            tr("Phone connected")
        } else if on {
            tr("Phone page on")
        } else {
            tr("Phone control…")
        };
        if ui.small_button(label).clicked() {
            app.phone_open = true;
        }
    });
    let prof = app.settings.profile();
    let has_devices = !prof.devices.is_empty();
    let has_macros = !prof.macros.is_empty() || !app.printer_macros.is_empty();
    if has_devices {
        egui::CollapsingHeader::new(tr("Devices"))
            .id_salt("dock-devices")
            .default_open(false)
            .show(ui, |ui| controls::devices_card(app, ui));
    }
    if has_macros {
        egui::CollapsingHeader::new(tr("Macros"))
            .id_salt("dock-macros")
            .default_open(false)
            .show(ui, |ui| controls::macros_card(app, ui));
    }
}

/// Which motors to turn off, and what that means.
fn motors_off_dialog(app: &mut App, ctx: &egui::Context) {
    if !app.motors_off_ask {
        return;
    }
    let modal = egui::Modal::new(egui::Id::unique("motors-off")).show(ctx, |ui| {
        ui.set_width(380.0);
        ui.heading(tr("Turn the motors off?"));
        ui.add_space(4.0);
        ui.label(tr("Then the head moves freely by hand. Beamistry won't move anything or start a job until the machine is homed again, so the position is right."));
        ui.add_space(4.0);
        ui.label(
            RichText::new(tr("All motors: on many printers the bed or the gantry drops when Z lets go. Hold it, or turn off only X and Y."))
                .size(12.0)
                .color(theme::warn()),
        );
        ui.add_space(8.0);
        let mut choice = None;
        ui.horizontal_wrapped(|ui| {
            if ui.add(theme::primary_button(tr("X and Y only"))).clicked() {
                choice = Some(Some(false));
            }
            if ui.button(tr("All motors")).clicked() {
                choice = Some(Some(true));
            }
            if ui.button(tr("Cancel")).clicked() {
                choice = Some(None);
            }
        });
        choice
    });
    match modal.inner {
        Some(c) => {
            app.motors_off_ask = false;
            if let Some(all) = c {
                app.motors_off(all);
            }
        }
        None if modal.should_close() => app.motors_off_ask = false,
        None => {}
    }
}
