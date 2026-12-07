// SPDX-License-Identifier: GPL-3.0-or-later
//! The Settings window: appearance, machine extras, macros, workflow.

use egui::{vec2, DragValue, RichText, Sense, Stroke, Ui};
use openlaser_core::devices::MACRO_VARIABLES;
use openlaser_core::{Device, DeviceControl, DeviceKind, Firmware, MacroTrigger, UserMacro};

use crate::app::App;
use crate::theme::{self, Accent, ThemeMode};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Appearance,
    Machine,
    Macros,
    Workflow,
}

pub fn window(app: &mut App, ctx: &egui::Context) {
    if !app.settings_open {
        return;
    }
    let mut open = true;
    egui::Window::new("Settings")
        .open(&mut open)
        .default_size(vec2(640.0, 520.0))
        .collapsible(false)
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                for (t, label) in [
                    (Tab::Appearance, "Appearance"),
                    (Tab::Machine, "Machine"),
                    (Tab::Macros, "Macros"),
                    (Tab::Workflow, "Workflow"),
                ] {
                    ui.selectable_value(&mut app.settings_tab, t, label);
                }
            });
            ui.separator();
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| match app.settings_tab {
                    Tab::Appearance => appearance(app, ui),
                    Tab::Machine => machine(app, ui),
                    Tab::Macros => macros(app, ui),
                    Tab::Workflow => workflow(app, ui),
                });
        });
    if !open {
        app.settings_open = false;
    }
}

fn appearance(app: &mut App, ui: &mut Ui) {
    let a = &mut app.settings.appearance;
    theme::section_label(ui, "Theme");
    ui.horizontal(|ui| {
        ui.selectable_value(&mut a.mode, ThemeMode::Dark, "Dark");
        ui.selectable_value(&mut a.mode, ThemeMode::Light, "Light");
        ui.selectable_value(&mut a.mode, ThemeMode::System, "Same as system");
    });
    ui.add_space(10.0);
    theme::section_label(ui, "Accent colour");
    ui.horizontal(|ui| {
        for acc in Accent::ALL {
            let (color, _) = acc.colors();
            let (rect, resp) = ui.allocate_exact_size(vec2(32.0, 32.0), Sense::click());
            let resp = resp.on_hover_text(acc.label());
            let p = ui.painter();
            p.circle_filled(rect.center(), 12.0, color);
            if a.accent == acc {
                p.circle_stroke(rect.center(), 15.0, Stroke::new(2.0, theme::text()));
            }
            if resp.clicked() {
                a.accent = acc;
            }
        }
    });
    ui.add_space(10.0);
    theme::section_label(ui, "Interface size");
    let lbl = ui.label("Scale");
    let mut pct = a.scale * 100.0;
    let r = ui
        .add(
            egui::Slider::new(&mut pct, 75.0..=150.0)
                .step_by(5.0)
                .suffix(" %"),
        )
        .labelled_by(lbl.id);
    // Apply when the drag ends: resizing while dragging moves the slider
    // out from under the pointer.
    if r.drag_stopped() || (r.changed() && !r.dragged()) {
        a.scale = pct / 100.0;
    }
}

fn machine(app: &mut App, ui: &mut Ui) {
    if !app.settings.has_machine() {
        ui.label("Add a machine first (Machine step).");
        return;
    }
    let i = app.settings.active_profile;
    let fw = app.settings.profiles[i].firmware;
    ui.label(RichText::new(format!("For: {}", app.settings.profiles[i].name)).strong());
    ui.add_space(6.0);

    theme::section_label(ui, "Z axis and focus");
    {
        let z = &mut app.settings.profiles[i].z;
        ui.checkbox(
            &mut z.present,
            "This machine has a motorised Z axis OpenLaser may move",
        );
        ui.add_enabled_ui(z.present, |ui| {
            egui::Grid::new("z").num_columns(2).spacing(vec2(12.0, 6.0)).show(ui, |ui| {
                let l = ui.label("Focus height");
                ui.add(DragValue::new(&mut z.focus_height_mm).range(0.0..=500.0).speed(0.1).suffix(" mm"))
                    .labelled_by(l.id)
                    .on_hover_text("Z where the laser is sharpest on the bare bed. Material thickness is added.");
                ui.end_row();
                let l = ui.label("Focus at job start");
                ui.checkbox(&mut z.auto_focus, "Move Z automatically").labelled_by(l.id);
                ui.end_row();
                let l = ui.label("Lift after job");
                ui.add(DragValue::new(&mut z.end_lift_mm).range(0.0..=100.0).suffix(" mm")).labelled_by(l.id);
                ui.end_row();
                let l = ui.label("Z speed");
                ui.add(DragValue::new(&mut z.feed_mm_min).range(10.0..=6000.0).speed(10.0).suffix(" mm/min"))
                    .labelled_by(l.id);
                ui.end_row();
            });
        });
        if fw == Firmware::Klipper {
            ui.label(
                RichText::new("Klipper reads the focus height from each job, so changes apply without reinstalling.")
                    .color(theme::muted())
                    .size(12.0),
            );
        }
    }

    ui.add_space(12.0);
    theme::section_label(ui, "Devices");
    ui.label(
        RichText::new("Fans, lights, air assist and switches get buttons in Prepare. Ones marked Auto switch on for every job.")
            .color(theme::muted())
            .size(12.0),
    );
    let mut remove = None;
    let devices = &mut app.settings.profiles[i].devices;
    for (n, d) in devices.iter_mut().enumerate() {
        theme::card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let l = ui.label("Name");
                ui.add(egui::TextEdit::singleline(&mut d.name).desired_width(150.0))
                    .labelled_by(l.id);
                let l = ui.label("Type");
                egui::ComboBox::from_id_salt(("kind", n))
                    .selected_text(d.kind.label())
                    .show_ui(ui, |ui| {
                        for k in DeviceKind::ALL {
                            ui.selectable_value(&mut d.kind, k, k.label());
                        }
                    })
                    .response
                    .labelled_by(l.id);
                if ui.small_button("Remove").clicked() {
                    remove = Some(n);
                }
            });
            control_editor(ui, n, &mut d.control);
            ui.horizontal(|ui| {
                ui.checkbox(&mut d.during_job, "Auto: on during jobs");
                if d.dimmable() && d.during_job {
                    let mut pct = d.job_level * 100.0;
                    let l = ui.label("at");
                    if ui
                        .add(DragValue::new(&mut pct).range(1.0..=100.0).suffix(" %"))
                        .labelled_by(l.id)
                        .changed()
                    {
                        d.job_level = pct / 100.0;
                    }
                }
            });
        });
        ui.add_space(4.0);
    }
    if let Some(n) = remove {
        devices.remove(n);
    }
    ui.menu_button("+ Add device", |ui| {
        let mut add = |name: &str, kind: DeviceKind, control: DeviceControl| {
            devices.push(Device {
                name: name.into(),
                kind,
                control,
                during_job: matches!(kind, DeviceKind::AirAssist | DeviceKind::Exhaust),
                job_level: 1.0,
            });
        };
        match fw {
            Firmware::Klipper => {
                if ui.button("Fan ([fan_generic])").clicked() {
                    add(
                        "Exhaust",
                        DeviceKind::Exhaust,
                        DeviceControl::KlipperFan {
                            name: "exhaust".into(),
                        },
                    );
                }
                if ui.button("Part cooling fan ([fan])").clicked() {
                    add("Part fan", DeviceKind::Fan, DeviceControl::KlipperPartFan);
                }
                if ui.button("Output pin ([output_pin])").clicked() {
                    add(
                        "Light",
                        DeviceKind::Light,
                        DeviceControl::KlipperPin {
                            name: "caselight".into(),
                            pwm: true,
                        },
                    );
                }
                if ui.button("LED strip ([led] / [neopixel])").clicked() {
                    add(
                        "LEDs",
                        DeviceKind::Light,
                        DeviceControl::KlipperLed {
                            name: "leds".into(),
                        },
                    );
                }
            }
            Firmware::Grbl => {
                if ui.button("Air assist (M8, flood)").clicked() {
                    add(
                        "Air assist",
                        DeviceKind::AirAssist,
                        DeviceControl::GrblCoolant { mist: false },
                    );
                }
                if ui.button("Second output (M7, mist)").clicked() {
                    add(
                        "Exhaust",
                        DeviceKind::Exhaust,
                        DeviceControl::GrblCoolant { mist: true },
                    );
                }
            }
        }
        if ui.button("Custom G-code").clicked() {
            add(
                "Custom",
                DeviceKind::Relay,
                DeviceControl::Gcode {
                    on: "M106 P1 S{s255}".into(),
                    off: "M107 P1".into(),
                },
            );
        }
    });
}

fn control_editor(ui: &mut Ui, n: usize, c: &mut DeviceControl) {
    let text_field = |ui: &mut Ui, label: &str, v: &mut String, id: &str| {
        let l = ui.label(label);
        ui.add(
            egui::TextEdit::singleline(v)
                .desired_width(220.0)
                .id_salt((id, n)),
        )
        .labelled_by(l.id);
    };
    ui.horizontal(|ui| match c {
        DeviceControl::KlipperFan { name } => text_field(ui, "[fan_generic]", name, "fan"),
        DeviceControl::KlipperPartFan => {
            ui.label(RichText::new("Klipper part fan (M106/M107)").color(theme::muted()));
        }
        DeviceControl::KlipperPin { name, pwm } => {
            text_field(ui, "[output_pin]", name, "pin");
            ui.checkbox(pwm, "PWM (dimmable)");
        }
        DeviceControl::KlipperLed { name } => text_field(ui, "[led] name", name, "led"),
        DeviceControl::GrblCoolant { mist } => {
            ui.label(
                RichText::new(if *mist {
                    "GRBL M7 / M9"
                } else {
                    "GRBL M8 / M9"
                })
                .color(theme::muted()),
            );
        }
        DeviceControl::Gcode { on, off } => {
            ui.vertical(|ui| {
                ui.horizontal(|ui| text_field(ui, "On", on, "on"));
                ui.horizontal(|ui| text_field(ui, "Off", off, "off"));
                ui.label(
                    RichText::new("In On you can use {level} (0-1), {percent} or {s255}.")
                        .color(theme::muted())
                        .size(11.5),
                );
            });
        }
    });
}

fn macros(app: &mut App, ui: &mut Ui) {
    if !app.settings.has_machine() {
        ui.label("Add a machine first (Machine step).");
        return;
    }
    let i = app.settings.active_profile;
    ui.label(
        RichText::new("Macros are buttons that send G-code. They can also run at the start or end of every job.")
            .color(theme::muted()),
    );
    egui::CollapsingHeader::new("Variables you can use")
        .default_open(false)
        .show(ui, |ui| {
            egui::Grid::new("vars").num_columns(2).show(ui, |ui| {
                for (v, d) in MACRO_VARIABLES {
                    ui.label(RichText::new(v).monospace());
                    ui.label(RichText::new(d).color(theme::muted()));
                    ui.end_row();
                }
            });
        });
    ui.add_space(6.0);
    let list = &mut app.settings.profiles[i].macros;
    let mut remove = None;
    for (n, m) in list.iter_mut().enumerate() {
        theme::card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let l = ui.label("Name");
                ui.add(
                    egui::TextEdit::singleline(&mut m.name)
                        .desired_width(160.0)
                        .id_salt(("mname", n)),
                )
                .labelled_by(l.id);
                let l = ui.label("Runs");
                egui::ComboBox::from_id_salt(("trig", n))
                    .selected_text(m.trigger.label())
                    .show_ui(ui, |ui| {
                        for t in [
                            MacroTrigger::Manual,
                            MacroTrigger::JobStart,
                            MacroTrigger::JobEnd,
                        ] {
                            ui.selectable_value(&mut m.trigger, t, t.label());
                        }
                    })
                    .response
                    .labelled_by(l.id);
                ui.checkbox(&mut m.confirm, "Ask first");
                if ui.small_button("Remove").clicked() {
                    remove = Some(n);
                }
            });
            let l = ui.label("G-code");
            ui.add(
                egui::TextEdit::multiline(&mut m.gcode)
                    .code_editor()
                    .desired_rows(3)
                    .desired_width(f32::INFINITY)
                    .id_salt(("mgcode", n)),
            )
            .labelled_by(l.id);
        });
        ui.add_space(4.0);
    }
    if let Some(n) = remove {
        list.remove(n);
    }
    ui.horizontal(|ui| {
        if ui.button("+ Add macro").clicked() {
            list.push(UserMacro {
                name: "New macro".into(),
                gcode: "G0 X{bed_w} Y{bed_h} ; park in the far corner".into(),
                trigger: MacroTrigger::Manual,
                confirm: false,
            });
        }
        if ui.button("+ Focus test example").clicked() {
            list.push(UserMacro {
                name: "Go to focus".into(),
                gcode: "G90\nG0 Z{focus_z}".into(),
                trigger: MacroTrigger::Manual,
                confirm: false,
            });
        }
    });
}

fn workflow(app: &mut App, ui: &mut Ui) {
    let s = &mut app.settings;
    ui.checkbox(
        &mut s.confirm_start,
        "Require the pre-start checklist before every job",
    );
    ui.checkbox(
        &mut s.start_in_design,
        "Open straight into Design (skip Machine and Material)",
    );
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        let l = ui.label("Default jog speed");
        ui.add(
            DragValue::new(&mut s.jog_feed_mm_min)
                .range(10.0..=20_000.0)
                .speed(10.0)
                .suffix(" mm/min"),
        )
        .labelled_by(l.id);
    });
}
