// SPDX-License-Identifier: GPL-3.0-or-later
//! Settings: a page with sections on the left, a search box, and a reset
//! button for each section.

use egui::{vec2, DragValue, RichText, Sense, Stroke, Ui};
use openlaser_core::devices::MACRO_VARIABLES;
use openlaser_core::placement::{Anchor, PlaceMode};
use openlaser_core::{
    Connection, Device, DeviceControl, DeviceKind, Firmware, MacroTrigger, UserMacro,
};

use crate::app::{App, Phase};
use crate::i18n::tr;
use crate::i18n::{t, Lang};
use crate::theme::{self, Accent, ThemeMode};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    General,
    Appearance,
    Machine,
    Devices,
    Macros,
    Jobs,
    About,
}

impl Tab {
    const ALL: [Tab; 7] = [
        Tab::General,
        Tab::Appearance,
        Tab::Machine,
        Tab::Devices,
        Tab::Macros,
        Tab::Jobs,
        Tab::About,
    ];

    fn title(self) -> &'static str {
        match self {
            Tab::General => t("General"),
            Tab::Appearance => t("Appearance"),
            Tab::Machine => t("Machine"),
            Tab::Devices => t("Devices"),
            Tab::Macros => t("Macros"),
            Tab::Jobs => t("Jobs and safety"),
            Tab::About => t("About"),
        }
    }

    fn hint(self) -> &'static str {
        match self {
            Tab::General => t("Language and start-up"),
            Tab::Appearance => t("Theme, colour and size"),
            Tab::Machine => t("Work area, laser, connection, Z"),
            Tab::Devices => t("Fans, lights, air assist"),
            Tab::Macros => t("G-code buttons"),
            Tab::Jobs => t("Checklist, jogging, placement"),
            Tab::About => t("Version and licence"),
        }
    }

    /// Words the search box matches (English and the current language).
    fn keywords(self) -> &'static [&'static str] {
        match self {
            Tab::General => &[
                "language", "english", "russian", "chinese", "start", "open", "welcome",
            ],
            Tab::Appearance => &[
                "theme", "dark", "light", "accent", "colour", "color", "scale", "size", "zoom",
            ],
            Tab::Machine => &[
                "bed",
                "work area",
                "size",
                "watts",
                "power",
                "laser",
                "speed",
                "travel",
                "s max",
                "$30",
                "port",
                "baud",
                "serial",
                "url",
                "moonraker",
                "klipper",
                "grbl",
                "z",
                "focus",
                "height",
                "lift",
                "pointer",
                "frame",
                "name",
            ],
            Tab::Devices => &[
                "fan", "light", "led", "air", "exhaust", "pump", "relay", "output", "pin",
            ],
            Tab::Macros => &[
                "macro", "gcode", "g-code", "button", "variable", "start", "end",
            ],
            Tab::Jobs => &[
                "checklist",
                "confirm",
                "jog",
                "step",
                "z step",
                "placement",
                "anchor",
                "position",
                "pointer",
                "safety",
            ],
            Tab::About => &["version", "licence", "license", "about", "github"],
        }
    }

    fn matches(self, q: &str) -> bool {
        let q = q.trim().to_lowercase();
        q.is_empty()
            || self.title().to_lowercase().contains(&q)
            || self.hint().to_lowercase().contains(&q)
            || self
                .keywords()
                .iter()
                .any(|k| k.contains(&q) || q.contains(k))
    }
}

pub fn window(app: &mut App, ctx: &egui::Context) {
    if !app.settings_open {
        return;
    }
    let mut open = true;
    let screen = ctx.content_rect();
    egui::Window::new(t("Settings"))
        .open(&mut open)
        .default_size(vec2(860.0, 600.0).min(screen.size() - vec2(40.0, 60.0)))
        .pivot(egui::Align2::CENTER_CENTER)
        .default_pos(screen.center())
        .collapsible(false)
        .show(ctx, |ui| {
            ui.horizontal_top(|ui| {
                // Sections.
                ui.vertical(|ui| {
                    ui.set_width(190.0);
                    let id = ui.scope_id().with("settings-search");
                    let mut q: String = ui.data_mut(|d| d.get_temp(id).unwrap_or_default());
                    ui.add(
                        egui::TextEdit::singleline(&mut q)
                            .hint_text(t("Search settings"))
                            .desired_width(180.0),
                    );
                    ui.data_mut(|d| d.insert_temp(id, q.clone()));
                    ui.add_space(6.0);
                    let shown: Vec<Tab> =
                        Tab::ALL.into_iter().filter(|tab| tab.matches(&q)).collect();
                    if !shown.is_empty() && !shown.contains(&app.settings_tab) {
                        app.settings_tab = shown[0];
                    }
                    for tab in &shown {
                        let on = app.settings_tab == *tab;
                        let resp = ui.add(
                            egui::Button::selectable(on, RichText::new(tab.title()).size(14.0))
                                .min_size(vec2(180.0, 30.0)),
                        );
                        if resp.on_hover_text(tab.hint()).clicked() {
                            app.settings_tab = *tab;
                        }
                    }
                    if shown.is_empty() {
                        ui.label(RichText::new(t("Nothing matches")).color(theme::muted()));
                    }
                });
                ui.separator();
                // The chosen section.
                ui.vertical(|ui| {
                    let tab = app.settings_tab;
                    ui.horizontal(|ui| {
                        ui.heading(tab.title());
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if resettable(tab)
                                && ui
                                    .small_button(t("Reset section"))
                                    .on_hover_text(t("Put this section back to the defaults"))
                                    .clicked()
                            {
                                reset(app, tab);
                            }
                        });
                    });
                    ui.label(RichText::new(tab.hint()).color(theme::muted()));
                    ui.separator();
                    egui::ScrollArea::vertical()
                        .auto_shrink([false, false])
                        .show(ui, |ui| match tab {
                            Tab::General => general(app, ui),
                            Tab::Appearance => appearance(app, ui),
                            Tab::Machine => machine(app, ui),
                            Tab::Devices => devices(app, ui),
                            Tab::Macros => macros(app, ui),
                            Tab::Jobs => jobs(app, ui),
                            Tab::About => about(app, ui),
                        });
                });
            });
        });
    if !open {
        app.settings_open = false;
    }
}

fn resettable(tab: Tab) -> bool {
    matches!(tab, Tab::Appearance | Tab::Jobs | Tab::General)
}

fn reset(app: &mut App, tab: Tab) {
    let d = crate::app::Settings::default();
    let s = &mut app.settings;
    match tab {
        Tab::General => {
            s.start_in_design = d.start_in_design;
        }
        Tab::Appearance => s.appearance = d.appearance,
        Tab::Jobs => {
            s.confirm_start = d.confirm_start;
            s.jog_step_mm = d.jog_step_mm;
            s.jog_feed_mm_min = d.jog_feed_mm_min;
            s.z_step_mm = d.z_step_mm;
            s.placement = d.placement;
        }
        _ => {}
    }
}

/// A row in a two-column settings grid, with an optional explanation below.
fn row(ui: &mut Ui, label: &str, add: impl FnOnce(&mut Ui) -> egui::Response, help: &str) {
    let l = ui.label(label);
    ui.vertical(|ui| {
        add(ui).labelled_by(l.id);
        if !help.is_empty() {
            ui.label(RichText::new(help).color(theme::muted()).size(11.5));
        }
    });
    ui.end_row();
}

fn grid(ui: &mut Ui, id: &str, add: impl FnOnce(&mut Ui)) {
    egui::Grid::new(id)
        .num_columns(2)
        .spacing(vec2(16.0, 10.0))
        .min_col_width(150.0)
        .show(ui, add);
}

fn general(app: &mut App, ui: &mut Ui) {
    grid(ui, "general", |ui| {
        let s = &mut app.settings;
        row(
            ui,
            t("Language"),
            |ui| {
                let r = egui::ComboBox::from_id_salt("lang")
                    .selected_text(s.language.native_name())
                    .show_ui(ui, |ui| {
                        for l in Lang::ALL {
                            ui.selectable_value(&mut s.language, l, l.native_name());
                        }
                    });
                r.response
            },
            t("Some texts may still be in English while translations are completed."),
        );
        row(
            ui,
            t("When OpenLaser opens"),
            |ui| {
                ui.vertical(|ui| {
                    ui.radio_value(
                        &mut s.start_in_design,
                        false,
                        t("Start at Machine (guided)"),
                    );
                    ui.radio_value(&mut s.start_in_design, true, t("Go straight to Design"));
                })
                .response
            },
            "",
        );
    });
}

fn appearance(app: &mut App, ui: &mut Ui) {
    let a = &mut app.settings.appearance;
    theme::section_label(ui, tr("Theme"));
    ui.horizontal(|ui| {
        ui.selectable_value(&mut a.mode, ThemeMode::Dark, tr("Dark"));
        ui.selectable_value(&mut a.mode, ThemeMode::Light, tr("Light"));
        ui.selectable_value(&mut a.mode, ThemeMode::System, tr("Same as system"));
    });
    ui.add_space(10.0);
    theme::section_label(ui, tr("Accent colour"));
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
    theme::section_label(ui, tr("Interface size"));
    let lbl = ui.label(tr("Scale"));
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
        ui.label(t("No machine yet."));
        if ui.button(t("Add a machine")).clicked() {
            app.settings_open = false;
            app.phase = Phase::Machine;
        }
        return;
    }
    // Which machine.
    ui.horizontal(|ui| {
        let l = ui.label(t("Machine"));
        let names: Vec<String> = app
            .settings
            .profiles
            .iter()
            .map(|p| p.name.clone())
            .collect();
        let cur = app.settings.active_profile;
        egui::ComboBox::from_id_salt("set-machine")
            .selected_text(names.get(cur).cloned().unwrap_or_default())
            .show_ui(ui, |ui| {
                for (n, name) in names.iter().enumerate() {
                    ui.selectable_value(&mut app.settings.active_profile, n, name);
                }
            })
            .response
            .labelled_by(l.id);
        if ui
            .button(t("Setup assistant…"))
            .on_hover_text(t(
                "Go through the machine setup again (Klipper: re-check and reinstall the config)",
            ))
            .clicked()
        {
            app.settings_open = false;
            app.phase = Phase::Machine;
        }
    });
    ui.add_space(8.0);
    let i = app.settings.active_profile;
    let ports = app.serial_ports.clone();
    let p = &mut app.settings.profiles[i];
    let fw = p.firmware;
    theme::section_label(ui, t("Machine"));
    grid(ui, "machine-basic", |ui| {
        row(
            ui,
            t("Name"),
            |ui| ui.add(egui::TextEdit::singleline(&mut p.name).desired_width(220.0)),
            "",
        );
        row(
            ui,
            t("Firmware"),
            |ui| {
                ui.label(
                    RichText::new(match fw {
                        Firmware::Grbl => "GRBL",
                        Firmware::Klipper => "Klipper",
                    })
                    .strong(),
                )
            },
            t("Change it with the setup assistant."),
        );
        row(
            ui,
            t("Work area"),
            |ui| {
                ui.horizontal(|ui| {
                    ui.add(
                        DragValue::new(&mut p.bed_width_mm)
                            .range(10.0..=3000.0)
                            .suffix(" mm"),
                    );
                    ui.label("×");
                    ui.add(
                        DragValue::new(&mut p.bed_height_mm)
                            .range(10.0..=3000.0)
                            .suffix(" mm"),
                    );
                })
                .response
            },
            t("Width × depth the laser can reach."),
        );
        row(
            ui,
            t("Laser power"),
            |ui| {
                ui.add(
                    DragValue::new(&mut p.laser_watts)
                        .range(0.5..=200.0)
                        .speed(0.1)
                        .suffix(" W"),
                )
            },
            t("Optical output (not the electrical input). Material presets scale with it."),
        );
        row(
            ui,
            t("Travel speed"),
            |ui| {
                ui.add(
                    DragValue::new(&mut p.travel_speed_mm_min)
                        .range(100.0..=60_000.0)
                        .speed(10.0)
                        .suffix(" mm/min"),
                )
            },
            t("Moves with the laser off, and framing."),
        );
        if fw == Firmware::Grbl {
            row(
                ui,
                t("Max power S value"),
                |ui| ui.add(DragValue::new(&mut p.s_max).range(1.0..=100_000.0)),
                t("Must match GRBL's $30 (usually 1000)."),
            );
        }
        row(
            ui,
            t("Pointer power"),
            |ui| ui.add(DragValue::new(&mut p.pointer_power_pct).range(0.0..=5.0).speed(0.05).suffix(" %")),
            t("Framing with the laser on at this power makes the path visible. 0 = laser off. Diode lasers show a dot at about 0.5–2 %."),
        );
    });

    ui.add_space(10.0);
    theme::section_label(ui, t("Connection"));
    grid(ui, "machine-conn", |ui| match &mut p.connection {
        Connection::Serial { port, baud } => {
            row(
                ui,
                t("Port"),
                |ui| {
                    egui::ComboBox::from_id_salt("set-port")
                        .selected_text(if port.is_empty() {
                            t("Choose…").to_string()
                        } else {
                            port.clone()
                        })
                        .show_ui(ui, |ui| {
                            for pt in &ports {
                                ui.selectable_value(port, pt.clone(), pt);
                            }
                        })
                        .response
                },
                "",
            );
            row(
                ui,
                t("Speed (baud)"),
                |ui| {
                    egui::ComboBox::from_id_salt("set-baud")
                        .selected_text(baud.to_string())
                        .show_ui(ui, |ui| {
                            for b in [9600u32, 57_600, 115_200, 230_400, 250_000] {
                                ui.selectable_value(baud, b, b.to_string());
                            }
                        })
                        .response
                },
                t("115200 for almost every GRBL board."),
            );
        }
        Connection::Moonraker { url } => {
            row(
                ui,
                t("Printer address"),
                |ui| {
                    ui.add(
                        egui::TextEdit::singleline(url)
                            .hint_text("http://voron.local")
                            .desired_width(260.0),
                    )
                },
                t("The address of Mainsail or Fluidd, e.g. http://192.168.1.50"),
            );
        }
    });

    ui.add_space(10.0);
    theme::section_label(ui, t("Z axis and focus"));
    {
        let z = &mut p.z;
        ui.checkbox(
            &mut z.present,
            t("This machine has a motorised Z axis OpenLaser may move"),
        );
        ui.add_enabled_ui(z.present, |ui| {
            grid(ui, "z", |ui| {
                row(
                    ui,
                    t("Focus height"),
                    |ui| ui.add(DragValue::new(&mut z.focus_height_mm).range(0.0..=500.0).speed(0.1).suffix(" mm")),
                    t("Z where the laser is sharpest on the bare bed. Material thickness is added."),
                );
                row(ui, t("Focus at job start"), |ui| ui.checkbox(&mut z.auto_focus, t("Move Z automatically")), "");
                row(ui, t("Lift after job"), |ui| ui.add(DragValue::new(&mut z.end_lift_mm).range(0.0..=100.0).suffix(" mm")), "");
                row(
                    ui,
                    t("Z speed"),
                    |ui| ui.add(DragValue::new(&mut z.feed_mm_min).range(10.0..=6000.0).speed(10.0).suffix(" mm/min")),
                    "",
                );
            });
        });
        if fw == Firmware::Klipper {
            ui.label(
                RichText::new(t("Klipper reads the focus height from each job, so changes apply without reinstalling."))
                    .color(theme::muted())
                    .size(12.0),
            );
        }
    }
    let saved = p.saved_points.clone();
    if !saved.is_empty() {
        ui.add_space(10.0);
        theme::section_label(ui, t("Saved points"));
        let mut remove = None;
        for (n, sp) in saved.iter().enumerate() {
            ui.horizontal(|ui| {
                ui.label(format!("{}  ({:.1}, {:.1})", sp.name, sp.x, sp.y));
                if ui.small_button(t("Remove")).clicked() {
                    remove = Some(n);
                }
            });
        }
        if let Some(n) = remove {
            app.settings.profiles[i].saved_points.remove(n);
        }
    }
}

fn devices(app: &mut App, ui: &mut Ui) {
    if !app.settings.has_machine() {
        ui.label(t("Add a machine first (Machine step)."));
        return;
    }
    let i = app.settings.active_profile;
    let fw = app.settings.profiles[i].firmware;
    ui.label(
        RichText::new(tr("Fans, lights, air assist and switches get buttons in Prepare. Ones marked Auto switch on for every job."))
            .color(theme::muted())
            .size(12.0),
    );
    let mut remove = None;
    let devices = &mut app.settings.profiles[i].devices;
    for (n, d) in devices.iter_mut().enumerate() {
        theme::card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let l = ui.label(tr("Name"));
                ui.add(egui::TextEdit::singleline(&mut d.name).desired_width(150.0))
                    .labelled_by(l.id);
                let l = ui.label(tr("Type"));
                egui::ComboBox::from_id_salt(("kind", n))
                    .selected_text(d.kind.label())
                    .show_ui(ui, |ui| {
                        for k in DeviceKind::ALL {
                            ui.selectable_value(&mut d.kind, k, k.label());
                        }
                    })
                    .response
                    .labelled_by(l.id);
                if ui.small_button(tr("Remove")).clicked() {
                    remove = Some(n);
                }
            });
            control_editor(ui, n, &mut d.control);
            ui.horizontal(|ui| {
                ui.checkbox(&mut d.during_job, tr("Auto: on during jobs"));
                if d.dimmable() && d.during_job {
                    let mut pct = d.job_level * 100.0;
                    let l = ui.label(tr("at"));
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
    ui.menu_button(tr("+ Add device"), |ui| {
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
                if ui.button(tr("Fan ([fan_generic])")).clicked() {
                    add(
                        "Exhaust",
                        DeviceKind::Exhaust,
                        DeviceControl::KlipperFan {
                            name: "exhaust".into(),
                        },
                    );
                }
                if ui.button(tr("Part cooling fan ([fan])")).clicked() {
                    add("Part fan", DeviceKind::Fan, DeviceControl::KlipperPartFan);
                }
                if ui.button(tr("Output pin ([output_pin])")).clicked() {
                    add(
                        "Light",
                        DeviceKind::Light,
                        DeviceControl::KlipperPin {
                            name: "caselight".into(),
                            pwm: true,
                        },
                    );
                }
                if ui.button(tr("LED strip ([led] / [neopixel])")).clicked() {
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
                if ui.button(tr("Air assist (M8, flood)")).clicked() {
                    add(
                        "Air assist",
                        DeviceKind::AirAssist,
                        DeviceControl::GrblCoolant { mist: false },
                    );
                }
                if ui.button(tr("Second output (M7, mist)")).clicked() {
                    add(
                        "Exhaust",
                        DeviceKind::Exhaust,
                        DeviceControl::GrblCoolant { mist: true },
                    );
                }
            }
        }
        if ui.button(tr("Custom G-code")).clicked() {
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
        DeviceControl::KlipperFan { name } => text_field(ui, tr("[fan_generic]"), name, "fan"),
        DeviceControl::KlipperPartFan => {
            ui.label(RichText::new(tr("Klipper part fan (M106/M107)")).color(theme::muted()));
        }
        DeviceControl::KlipperPin { name, pwm } => {
            text_field(ui, tr("[output_pin]"), name, "pin");
            ui.checkbox(pwm, tr("PWM (dimmable)"));
        }
        DeviceControl::KlipperLed { name } => text_field(ui, tr("[led] name"), name, "led"),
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
                ui.horizontal(|ui| text_field(ui, tr("On"), on, "on"));
                ui.horizontal(|ui| text_field(ui, tr("Off"), off, "off"));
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
        ui.label(tr("Add a machine first (Machine step)."));
        return;
    }
    let i = app.settings.active_profile;
    ui.label(
        RichText::new(tr("Macros are buttons that send G-code. They can also run at the start or end of every job."))
            .color(theme::muted()),
    );
    egui::CollapsingHeader::new(tr("Variables you can use"))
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
                let l = ui.label(tr("Name"));
                ui.add(
                    egui::TextEdit::singleline(&mut m.name)
                        .desired_width(160.0)
                        .id_salt(("mname", n)),
                )
                .labelled_by(l.id);
                let l = ui.label(tr("Runs"));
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
                ui.checkbox(&mut m.confirm, tr("Ask first"));
                if ui.small_button(tr("Remove")).clicked() {
                    remove = Some(n);
                }
            });
            let l = ui.label(tr("G-code"));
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
        if ui.button(tr("+ Add macro")).clicked() {
            list.push(UserMacro {
                name: "New macro".into(),
                gcode: "G0 X{bed_w} Y{bed_h} ; park in the far corner".into(),
                trigger: MacroTrigger::Manual,
                confirm: false,
            });
        }
        if ui.button(tr("+ Focus test example")).clicked() {
            list.push(UserMacro {
                name: "Go to focus".into(),
                gcode: "G90\nG0 Z{focus_z}".into(),
                trigger: MacroTrigger::Manual,
                confirm: false,
            });
        }
    });
}

fn jobs(app: &mut App, ui: &mut Ui) {
    let s = &mut app.settings;
    theme::section_label(ui, t("Safety"));
    ui.checkbox(
        &mut s.confirm_start,
        t("Require the pre-start checklist before every job"),
    );
    ui.label(
        RichText::new(t("When off, Start asks for a confirmation instead."))
            .color(theme::muted())
            .size(11.5),
    );
    ui.add_space(10.0);
    theme::section_label(ui, t("Jogging"));
    grid(ui, "jog", |ui| {
        row(
            ui,
            t("Jog speed"),
            |ui| {
                ui.add(
                    DragValue::new(&mut s.jog_feed_mm_min)
                        .range(10.0..=20_000.0)
                        .speed(10.0)
                        .suffix(" mm/min"),
                )
            },
            "",
        );
        row(
            ui,
            t("Jog step"),
            |ui| {
                ui.horizontal(|ui| {
                    for v in [0.1, 1.0, 10.0, 50.0] {
                        ui.selectable_value(&mut s.jog_step_mm, v, format!("{v} mm"));
                    }
                })
                .response
            },
            "",
        );
        row(
            ui,
            t("Z step"),
            |ui| {
                ui.add(
                    DragValue::new(&mut s.z_step_mm)
                        .range(0.01..=50.0)
                        .speed(0.05)
                        .suffix(" mm"),
                )
            },
            "",
        );
    });
    ui.add_space(10.0);
    theme::section_label(ui, t("Where jobs go"));
    grid(ui, "place", |ui| {
        row(
            ui,
            t("Default"),
            |ui| {
                ui.vertical(|ui| {
                    ui.radio_value(&mut s.placement.mode, PlaceMode::Bed, t("As on the bed"));
                    ui.radio_value(
                        &mut s.placement.mode,
                        PlaceMode::AtPoint,
                        t("At a point (laser position, saved spot…)"),
                    );
                })
                .response
            },
            t("Can be changed for each job in Prepare."),
        );
        row(
            ui,
            t("Anchor point"),
            |ui| {
                egui::ComboBox::from_id_salt("anchor")
                    .selected_text(t(s.placement.anchor.label()))
                    .show_ui(ui, |ui| {
                        for a in Anchor::ALL {
                            ui.selectable_value(&mut s.placement.anchor, a, t(a.label()));
                        }
                    })
                    .response
            },
            t("Which point of the job goes at the chosen point."),
        );
    });
}

fn about(app: &mut App, ui: &mut Ui) {
    use crate::update::State;
    ui.label(
        RichText::new(format!("OpenLaser {}", crate::update::current_version()))
            .size(18.0)
            .strong(),
    );
    ui.label(t(
        "Free and open-source laser software. Licensed under the GNU GPL, version 3 or later.",
    ));
    ui.add_space(6.0);
    ui.hyperlink_to(
        t("Source code and releases"),
        "https://github.com/MCervi42/OpenLaser",
    );

    ui.add_space(12.0);
    theme::section_label(ui, t("Updates"));
    let s = &mut app.settings;
    ui.checkbox(
        &mut s.check_updates,
        t("Check for updates when OpenLaser starts"),
    );
    ui.checkbox(
        &mut s.update_prereleases,
        t("Include test versions (pre-releases)"),
    )
    .on_hover_text(t(
        "Newer features sooner, but less tested. Recommended while OpenLaser is young.",
    ));
    let pre = s.update_prereleases;
    ui.add_space(6.0);
    let state = app.updater.state();
    match &state {
        State::Idle | State::UpToDate | State::Failed(_) => {
            if let State::UpToDate = state {
                ui.label(RichText::new(t("You have the latest version.")).color(theme::ok()));
            }
            if let State::Failed(e) = &state {
                ui.label(
                    RichText::new(crate::i18n::tf("Update failed: {}", &[e]))
                        .color(theme::danger()),
                );
            }
            if ui.button(t("Check for updates")).clicked() {
                app.updater.check(pre);
            }
        }
        State::Checking => {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(t("Checking…"));
            });
        }
        State::Available {
            version,
            notes,
            page,
        } => {
            ui.label(
                RichText::new(crate::i18n::tf("OpenLaser {} is available.", &[version]))
                    .strong()
                    .color(theme::accent()),
            );
            if !notes.trim().is_empty() {
                egui::CollapsingHeader::new(t("What's new"))
                    .default_open(false)
                    .show(ui, |ui| {
                        egui::ScrollArea::vertical()
                            .max_height(160.0)
                            .show(ui, |ui| {
                                ui.label(RichText::new(notes).size(12.0));
                            });
                    });
            }
            let blocker = crate::update::self_update_blocker();
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(
                        blocker.is_none() && !app.job_running,
                        theme::primary_button(t("Update now")),
                    )
                    .on_hover_text(t("Downloads the new version, checks it, and installs it. Your settings and projects are kept."))
                    .clicked()
                {
                    app.updater.install();
                }
                if !page.is_empty() {
                    ui.hyperlink_to(t("Release page"), page);
                }
            });
            if let Some(b) = blocker {
                ui.label(RichText::new(b).color(theme::muted()).size(12.0));
            }
            if app.job_running {
                ui.label(
                    RichText::new(t("Finish the job first."))
                        .color(theme::muted())
                        .size(12.0),
                );
            }
        }
        State::Downloading {
            version,
            done,
            total,
        } => {
            ui.label(crate::i18n::tf("Downloading OpenLaser {}…", &[version]));
            let frac = if *total > 0 {
                *done as f32 / *total as f32
            } else {
                0.0
            };
            ui.add(
                egui::ProgressBar::new(frac)
                    .show_percentage()
                    .desired_width(320.0),
            );
        }
        State::Ready { version } => {
            ui.label(
                RichText::new(crate::i18n::tf(
                    "OpenLaser {} is installed. Restart to use it.",
                    &[version],
                ))
                .strong()
                .color(theme::ok()),
            );
            if ui
                .add_enabled(!app.job_running, theme::primary_button(t("Restart now")))
                .clicked()
            {
                match crate::update::relaunch() {
                    Ok(()) => ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close),
                    Err(e) => app.error(format!(
                        "Couldn't restart: {e}. Please start OpenLaser again."
                    )),
                }
            }
        }
    }

    ui.add_space(10.0);
    ui.label(
        RichText::new(t("Wear laser safety glasses rated for your laser's wavelength. Never leave a running laser unattended."))
            .color(theme::warn()),
    );
}
