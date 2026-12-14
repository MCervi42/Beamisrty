// SPDX-License-Identifier: AGPL-3.0-or-later
//! The guided flow: the phase bar, status lights, Prepare and Run.
//!
//! Like a cockpit: the phase bar shows where you are in the job, status
//! lights show what is ready at a glance, and a checklist gates the one
//! irreversible action, firing the laser. Every step stays reachable.

use beamistry_core::Connection;
use beamistry_drivers::Command;
use egui::{pos2, vec2, Align2, Color32, FontId, Margin, RichText, Sense, Stroke, Ui};

use crate::app::{App, Link, Phase};
use crate::i18n::{tf, tr};
use crate::panels::format_duration;
use crate::{controls, theme};

/// Moves to a phase, tidying up what the previous one left behind.
pub fn go(app: &mut App, phase: Phase) {
    if phase == Phase::Device && app.phase != Phase::Device {
        app.last_flow_phase = app.phase;
    }
    if phase == Phase::Design {
        app.preview = false;
        app.job_preview.t = f32::MAX;
        app.job_preview.playing = false;
    }
    app.phase = phase;
}

fn phase_state(app: &mut App, p: Phase) -> (bool, String) {
    match p {
        Phase::Machine => {
            if app.settings.has_machine() {
                let prof = app.settings.profile();
                match app.head_mode_label() {
                    Some(mode) => (true, format!("{} · {mode}", prof.name)),
                    None => (true, format!("{} · {}", prof.name, prof.firmware.label())),
                }
            } else {
                (false, tr("Choose your machine").into())
            }
        }
        Phase::Material => match &app.doc.material {
            Some(m) => (true, format!("{} · {} mm", m.name, m.thickness_mm)),
            None => (false, tr("Optional").into()),
        },
        Phase::Design => {
            let n = app.doc.shape_count();
            if n == 0 {
                (false, tr("Import or draw").into())
            } else {
                let layers = app.doc.used_layers().len();
                (true, tf("{} shapes · {} layers", &[&n, &layers]))
            }
        }
        Phase::Prepare => {
            let n = app.checklist_items().len();
            let done = app.checklist.iter().take(n).filter(|&&c| c).count();
            let ok = app.is_connected() && blockers(app).is_empty();
            let list = tf("Checklist {}/{}", &[&done, &n]);
            if app.is_connected() {
                (ok, list)
            } else {
                (ok, format!("{} · {list}", tr("Not connected")))
            }
        }
        Phase::Device => (app.is_connected(), String::new()),
        Phase::Run => {
            if app.job_running {
                let p = app.status.progress.unwrap_or(0.0) * 100.0;
                (false, tf("Running · {}%", &[&format!("{p:.0}")]))
            } else if app.job_done {
                (true, tr("Finished").to_string())
            } else {
                (false, tr("Not started").to_string())
            }
        }
    }
}

/// The strip of steps under the menu bar. The buttons on the right come
/// first; the steps share what's left and get more compact on a narrow
/// window (no subtitle, then the number only).
pub fn phase_bar(app: &mut App, ui: &mut Ui) {
    egui::Panel::top("phases")
        .frame(
            egui::Frame::new()
                .fill(theme::panel())
                .inner_margin(Margin::symmetric(16, 8))
                .stroke(Stroke::new(1.0, theme::border())),
        )
        .show(ui, |ui| {
            crate::welcome::mark(ui.ctx(), "phase-bar", ui.max_rect());
            let current = app.phase;
            let states: Vec<(bool, String)> =
                Phase::ALL.into_iter().map(|p| phase_state(app, p)).collect();
            let connected = app.is_connected();
            let back = app.last_flow_phase;
            let (left, right) = egui::Sides::new().shrink_left().height(44.0).show(
                ui,
                |ui| {
                    let mut to = None;
                    let current_i = Phase::ALL.iter().position(|&p| p == current).unwrap_or(0);
                    let n = Phase::ALL.len() as f32;
                    let avail = ui.available_width();
                    let gap = if avail > 900.0 { 28.0 } else { 10.0 };
                    let even = ((avail - gap * (n - 1.0) - 48.0) / n).clamp(30.0, 168.0);
                    // The current step gets the room its words need (up to a
                    // point); the others share what's left.
                    let text_w = |t: &str, size: f32| {
                        ui.fonts_mut(|f| {
                            f.layout_no_wrap(t.to_string(), egui::FontId::proportional(size), Color32::WHITE)
                                .size()
                                .x
                        })
                    };
                    // Every step keeps room for its name; the current one also
                    // for its subtitle; what's left is shared out.
                    let total = avail - gap * (n - 1.0) - 48.0;
                    let mins: Vec<f32> = Phase::ALL
                        .iter()
                        .map(|p| (text_w(p.label(), 13.5) + 46.0).max(64.0))
                        .collect();
                    let (_, cur_sub) = &states[current_i];
                    let cur_want = (text_w(cur_sub, 11.0) + 46.0).max(mins[current_i]).min(280.0);
                    let mut widths: Vec<f32> = vec![even; Phase::ALL.len()];
                    let need: f32 = mins.iter().sum();
                    if need <= total {
                        widths.clone_from(&mins);
                        let mut extra = total - need;
                        let give = (cur_want - mins[current_i]).clamp(0.0, extra);
                        widths[current_i] += give;
                        extra -= give;
                        let others = n - 1.0;
                        for (i, w) in widths.iter_mut().enumerate() {
                            if i != current_i {
                                *w = (*w + extra / others).min(168.0f32.max(*w));
                            }
                        }
                    }
                    for (i, p) in Phase::ALL.into_iter().enumerate() {
                        let width = widths[i];
                        if i > 0 {
                            let (r, _) = ui.allocate_exact_size(vec2(gap, 36.0), Sense::hover());
                            let color = if i <= current_i {
                                theme::accent().gamma_multiply(0.6)
                            } else {
                                theme::border()
                            };
                            ui.painter().line_segment(
                                [
                                    pos2(r.left() + 2.0, r.center().y),
                                    pos2(r.right() - 2.0, r.center().y),
                                ],
                                Stroke::new(1.5, color),
                            );
                        }
                        let (done, sub) = &states[i];
                        if phase_button(ui, width, i + 1, p.label(), sub, p == current, *done)
                            .clicked()
                        {
                            to = Some(p);
                        }
                    }
                    to
                },
                |ui| {
                    let mut to = None;
                    let on_device = current == Phase::Device;
                    // Opens or closes the machine controls over the canvas.
                    if matches!(current, Phase::Design | Phase::Prepare | Phase::Run)
                        && app.settings.has_machine()
                    {
                        let (ok, total) = readiness(app);
                        let open = app.settings.dock_open;
                        if ui
                            .add(
                                egui::Button::new(tf("Controls {}/{}", &[&ok, &total]))
                                    .selected(open)
                                    .min_size(vec2(0.0, 32.0)),
                            )
                            .on_hover_text(tr("Machine controls: move X, Y and Z, pointer, homing, motors, devices and macros, and how ready the job is (J)"))
                            .clicked()
                        {
                            app.settings.dock_open = !open;
                        }
                    }
                    let dot = if connected { theme::ok() } else { theme::muted() };
                    // Leading spaces leave room for the status dot.
                    let label = RichText::new(format!("    {}", tr("Device"))).color(if on_device { theme::accent() } else { theme::text() });
                    let resp = ui
                        .add(egui::Button::new(label).selected(on_device).min_size(vec2(84.0, 32.0)))
                        .on_hover_text(tr("The machine's own page: temperatures, homing, macros, devices, console"));
                    ui.painter().circle_filled(resp.rect.left_center() + vec2(10.0, 0.0), 4.0, dot);
                    if resp.clicked() {
                        to = Some(if on_device { back } else { Phase::Device });
                    }
                    let (r, _) = ui.allocate_exact_size(vec2(9.0, 32.0), Sense::hover());
                    ui.painter().vline(r.center().x, r.y_range(), Stroke::new(1.0, theme::border()));
                    if current == Phase::Device {
                        return to;
                    }
                    // On a narrow window the buttons show only the arrows.
                    let narrow = ui.ctx().content_rect().width() < 1180.0;
                    if let Some(next) = current.next() {
                        let text = if narrow {
                            "›".to_string()
                        } else {
                            crate::i18n::tf("Next: {} ›", &[&next.label()])
                        };
                        if current != Phase::Prepare
                            && ui
                                .add(theme::primary_button(&text).min_size(vec2(32.0, 0.0)))
                                .on_hover_text(crate::i18n::tf("Next: {} ›", &[&next.label()]))
                                .clicked()
                        {
                            to = Some(next);
                        }
                    }
                    if let Some(prev) = current.prev() {
                        let text = if narrow { "‹".to_string() } else { format!("‹ {}", prev.label()) };
                        if ui
                            .add(egui::Button::new(text).min_size(vec2(32.0, 0.0)))
                            .on_hover_text(format!("‹ {}", prev.label()))
                            .clicked()
                        {
                            to = Some(prev);
                        }
                    }
                    to
                },
            );
            if let Some(p) = left.or(right) {
                go(app, p);
            }
        });
}

fn phase_button(
    ui: &mut Ui,
    width: f32,
    n: usize,
    title: &str,
    sub: &str,
    current: bool,
    done: bool,
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(width, 40.0), Sense::click());
    let resp = resp.on_hover_text(if sub.is_empty() {
        title.to_string()
    } else {
        format!("{title}\n{sub}")
    });
    let p = ui.painter();
    let rad = theme::card_radius();
    if current {
        if theme::glow_on() {
            p.rect_filled(
                rect.expand(1.0),
                rad + 1,
                theme::accent().gamma_multiply(0.08),
            );
        }
        p.rect_filled(rect, rad, theme::surface_hi());
        p.rect_stroke(
            rect,
            rad,
            Stroke::new(1.0, theme::accent().gamma_multiply(0.45)),
            egui::StrokeKind::Inside,
        );
        // Accent bar under the active step.
        let bar = egui::Rect::from_center_size(
            pos2(rect.center().x, rect.bottom() + 7.0),
            vec2((rect.width() - 24.0).max(12.0), 2.5),
        );
        p.rect_filled(bar, 1.5, theme::accent());
    } else if resp.hovered() {
        p.rect_filled(rect, rad, theme::surface());
    }
    // Number only when there's no room for words.
    let compact = width < 64.0;
    let c = if compact {
        rect.center()
    } else {
        pos2(rect.left() + 18.0, rect.center().y)
    };
    if current && theme::glow_on() {
        theme::glow(p, c, 22.0, theme::accent().gamma_multiply(0.45));
    }
    let (fill, ring, text) = if current {
        (theme::accent(), theme::accent(), theme::accent_text())
    } else if done {
        (theme::ok().gamma_multiply(0.25), theme::ok(), theme::ok())
    } else {
        (Color32::TRANSPARENT, theme::border(), theme::muted())
    };
    p.circle(c, 11.0, fill, Stroke::new(1.5, ring));
    if done && !current {
        // A check mark.
        let s = Stroke::new(2.0, theme::ok());
        p.line_segment([c + vec2(-5.0, 0.0), c + vec2(-1.5, 4.0)], s);
        p.line_segment([c + vec2(-1.5, 4.0), c + vec2(5.0, -4.0)], s);
    } else {
        p.text(
            c,
            Align2::CENTER_CENTER,
            n.to_string(),
            FontId::proportional(12.0),
            text,
        );
    }
    if compact {
        return resp;
    }
    let x = rect.left() + 36.0;
    let room = rect.right() - x - 6.0;
    // Without room for the subtitle, the title sits in the middle.
    let with_sub = width >= 120.0 && !sub.is_empty();
    theme::text_elided(
        p,
        pos2(
            x,
            if with_sub {
                rect.top() + 12.0
            } else {
                rect.center().y
            },
        ),
        Align2::LEFT_CENTER,
        title,
        FontId::proportional(13.0),
        if current {
            theme::text()
        } else {
            theme::muted()
        },
        room,
    );
    if with_sub {
        theme::text_elided(
            p,
            pos2(x, rect.top() + 28.0),
            Align2::LEFT_CENTER,
            sub,
            FontId::proportional(11.0),
            theme::muted(),
            room,
        );
    }
    resp
}

// ---- status lights ------------------------------------------------------

#[derive(Clone, Copy, PartialEq)]
enum Light {
    Ok,
    Advisory,
    Blocking,
    Off,
}

struct Lamp {
    label: &'static str,
    light: Light,
    tip: String,
}

fn lamps(app: &App) -> Vec<Lamp> {
    let link = match app.link {
        Link::Connected(_) if app.swappable_head() && app.head_task.is_some() => (
            Light::Blocking,
            tr("Switching modes: wait for Klipper").to_string(),
        ),
        Link::Connected(_) if app.swappable_head() && !app.laser_config_loaded() => (
            Light::Blocking,
            tr("Printer mode: switch to laser mode (Machine, Head)").to_string(),
        ),
        Link::Connected(_) => (Light::Ok, tr("Connected").to_string()),
        Link::Connecting => (Light::Advisory, tr("Connecting").to_string()),
        Link::Disconnected => (Light::Blocking, tr("Not connected").to_string()),
    };
    let homed = match (&app.status.homed, app.settings.profile().firmware) {
        (Some(h), _) if h.contains('x') && h.contains('y') => {
            (Light::Ok, tr("X and Y are homed").to_string())
        }
        (Some(_), _) => (Light::Blocking, tr("Home X and Y first").to_string()),
        (None, _) => (Light::Advisory, tr("Waiting for the printer").to_string()),
    };
    let bounds = match (app.bounds_problem(), app.material_problem()) {
        (Some(p), _) => (Light::Blocking, p),
        (None, Some(m)) => (Light::Advisory, m),
        (None, None) => (Light::Ok, tr("The job fits the work area").to_string()),
    };
    let output = if app.doc.output_bounds().is_some() {
        (Light::Ok, tr("There is something to cut").to_string())
    } else {
        (
            Light::Blocking,
            "The design is empty or every layer is off".to_string(),
        )
    };
    let framed = if app.framed_rev == Some(app.rev) && app.framed_offset == app.job_offset() {
        (Light::Ok, tr("Framed on the material").to_string())
    } else {
        (
            Light::Advisory,
            "Recommended: run Frame to check placement".to_string(),
        )
    };
    let check = if app.checklist_complete() {
        (Light::Ok, tr("Checklist complete").to_string())
    } else if app.settings.confirm_start {
        (Light::Blocking, tr("Complete the checklist").to_string())
    } else {
        (
            Light::Advisory,
            "Checklist not done (not required in settings)".to_string(),
        )
    };
    let mut all = vec![
        ("Connection", link),
        ("Homed", homed),
        ("Fits the bed", bounds),
        ("Laser output", output),
        ("Framed", framed),
    ];
    if app.settings.safety_prompts {
        all.push(("Checklist", check));
    }
    all.into_iter()
        .map(|(label, (light, tip))| Lamp { label, light, tip })
        .collect()
}

/// How many of the readiness lights are green, of how many.
pub fn readiness(app: &App) -> (usize, usize) {
    let l = lamps(app);
    (l.iter().filter(|x| x.light == Light::Ok).count(), l.len())
}

/// The readiness lights as a row of small dots with names on hover: for
/// places with little room (the machine controls).
pub fn status_dots(app: &App, ui: &mut Ui) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 10.0;
        for lamp in lamps(app) {
            let fg = match lamp.light {
                Light::Ok => theme::ok(),
                Light::Advisory => theme::warn(),
                Light::Blocking => theme::danger(),
                Light::Off => theme::muted(),
            };
            let (r, resp) = ui.allocate_exact_size(vec2(9.0, 16.0), Sense::hover());
            ui.painter().circle_filled(r.center(), 4.0, fg);
            resp.on_hover_text(format!("{}: {}", tr(lamp.label), lamp.tip));
            ui.label(RichText::new(tr(lamp.label)).size(11.0).color(fg));
        }
    });
}

/// The readiness lights as (name, "ok"/"advisory"/"blocking"/"off", tip).
pub fn lamp_list(app: &App) -> Vec<(&'static str, &'static str, String)> {
    lamps(app)
        .into_iter()
        .map(|l| {
            let light = match l.light {
                Light::Ok => "ok",
                Light::Advisory => "advisory",
                Light::Blocking => "blocking",
                Light::Off => "off",
            };
            (tr(l.label), light, l.tip)
        })
        .collect()
}

/// What stops the job from starting, as short instructions.
pub fn blockers(app: &App) -> Vec<String> {
    lamps(app)
        .into_iter()
        .filter(|l| l.light == Light::Blocking)
        .map(|l| l.tip)
        .collect()
}

fn status_lights(app: &App, ui: &mut Ui) {
    let lamps = lamps(app);
    let cols = 3;
    let w = (ui.available_width() - 8.0 * (cols as f32 - 1.0)) / cols as f32;
    egui::Grid::new("lamps")
        .spacing(vec2(8.0, 8.0))
        .show(ui, |ui| {
            for (i, lamp) in lamps.iter().enumerate() {
                let (rect, resp) = ui.allocate_exact_size(vec2(w, 30.0), Sense::hover());
                resp.on_hover_text(&lamp.tip);
                let (bg, fg) = match lamp.light {
                    Light::Ok => (theme::ok().gamma_multiply(0.16), theme::ok()),
                    Light::Advisory => (theme::warn().gamma_multiply(0.16), theme::warn()),
                    Light::Blocking => (theme::danger().gamma_multiply(0.18), theme::danger()),
                    Light::Off => (theme::surface(), theme::muted()),
                };
                let p = ui.painter();
                p.rect_filled(rect, 5.0, bg);
                p.rect_stroke(
                    rect,
                    5.0,
                    Stroke::new(1.0, fg.gamma_multiply(0.6)),
                    egui::StrokeKind::Inside,
                );
                // A status dot, then the name in the interface language.
                let dot = pos2(rect.left() + 12.0, rect.center().y);
                if lamp.light != Light::Off && theme::glow_on() {
                    theme::glow(p, dot, 9.0, fg.gamma_multiply(0.5));
                }
                p.circle_filled(dot, 3.5, fg);
                theme::text_elided(
                    p,
                    pos2(rect.left() + 22.0, rect.center().y),
                    Align2::LEFT_CENTER,
                    tr(lamp.label),
                    FontId::proportional(12.0),
                    fg,
                    rect.width() - 28.0,
                );
                if (i + 1) % cols == 0 {
                    ui.end_row();
                }
            }
        });
}

// ---- side panel -----------------------------------------------------------

pub fn side_panel(app: &mut App, ui: &mut Ui) {
    egui::Panel::right("flight")
        .resizable(true)
        .default_size(360.0)
        .min_size(320.0)
        .max_size(crate::panels::side_max(ui))
        .frame(
            egui::Frame::new()
                .fill(theme::panel())
                .inner_margin(Margin::same(12))
                .stroke(Stroke::new(1.0, theme::border())),
        )
        .show(ui, |ui| {
            crate::welcome::mark(ui.ctx(), "side", ui.max_rect());
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| match app.phase {
                    Phase::Run => run_panel(app, ui),
                    _ => prepare_panel(app, ui),
                });
        });
}

fn prepare_panel(app: &mut App, ui: &mut Ui) {
    ui.heading(tr("Prepare the job"));
    ui.label(
        RichText::new(tr(
            "At the machine: work down the steps. Start unlocks when every light is green or amber. Moving, the pointer and macros are in the machine controls over the canvas.",
        ))
        .color(theme::muted()),
    );
    ui.add_space(8.0);
    status_lights(app, ui);
    if app.can_continue_job() {
        ui.add_space(8.0);
        continue_card(app, ui);
    }
    if !app.settings.dock_open
        && ui
            .small_button(tr("Show the machine controls (J)"))
            .clicked()
    {
        app.settings.dock_open = true;
    }

    ui.add_space(12.0);
    theme::section_label(ui, tr("1  Connect and home"));
    controls::connection_card(app, ui);
    if app.swappable_head() {
        ui.add_space(4.0);
        controls::head_card(app, ui);
    }
    focus_note(app, ui);
    ui.add_space(4.0);
    home_card(app, ui);

    ui.add_space(8.0);
    theme::section_label(ui, tr("2  Place the material"));
    crate::position::placement_card(app, ui);

    ui.add_space(8.0);
    theme::section_label(ui, tr("3  Check the position"));
    crate::position::frame_card(app, ui);

    if app.settings.profile().z.present {
        ui.add_space(8.0);
        theme::section_label(ui, tr("4  Focus"));
        theme::card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            controls::focus_section(app, ui);
        });
    }

    if app.settings.safety_prompts {
        ui.add_space(8.0);
        theme::section_label(ui, tr("Pre-start checklist"));
        theme::card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            let items = app.checklist_items();
            if app.checklist.len() < items.len() {
                app.checklist.resize(items.len(), false);
            }
            for (i, item) in items.iter().enumerate() {
                ui.checkbox(&mut app.checklist[i], item.as_str());
            }
        });
    }

    ui.add_space(12.0);
    let blocking = blockers(app);
    let stats = app.planned().stats;
    ui.add_enabled_ui(blocking.is_empty() && !app.job_running, |ui| {
        let btn = theme::primary_button(tr("Start job")).min_size(vec2(ui.available_width(), 40.0));
        if ui.add(btn).clicked() {
            app.request_start();
        }
    });
    ui.label(
        RichText::new(tf(
            "Estimated time: {}",
            &[&format_duration(stats.est_seconds)],
        ))
        .color(theme::muted())
        .size(12.0),
    );
    for b in blocking {
        ui.label(RichText::new(b).color(theme::danger()).size(12.0));
    }
    if ui
        .button(tr("Save G-code…"))
        .on_hover_text(tr(
            "Save the job as a G-code file, or send it to the printer to start later",
        ))
        .clicked()
    {
        app.export_gcode();
    }
    ui.add_space(8.0);
    controls::console(app, ui);
}

/// Homing, with what it says now: the first thing at the machine.
fn home_card(app: &mut App, ui: &mut Ui) {
    let connected = app.is_connected();
    theme::card().show(ui, |ui| {
        ui.set_width(ui.available_width());
        let homed = app
            .status
            .homed
            .as_deref()
            .is_some_and(|h| h.contains('x') && h.contains('y'));
        ui.horizontal_wrapped(|ui| {
            let b = if homed {
                egui::Button::new(tr("Home again"))
            } else {
                theme::primary_button(tr("Home all"))
            };
            if ui
                .add_enabled(connected && !app.job_running, b)
                .on_hover_text(tr("Homes X, Y and Z so every position is exact"))
                .clicked()
            {
                app.home_all();
            }
            ui.label(
                RichText::new(if app.must_home.is_some() {
                    tr("The motors were off: home before anything moves")
                } else if homed {
                    tr("Homed")
                } else {
                    tr("Not homed yet")
                })
                .color(if homed && app.must_home.is_none() { theme::ok() } else { theme::warn() }),
            );
        });
        ui.horizontal_wrapped(|ui| {
            if ui
                .small_button(tr("Laser test…"))
                .on_hover_text(tr("Fire the laser on purpose: a dot or a short line at a power you choose"))
                .clicked()
            {
                crate::laser_test::open(app);
            }
            if ui
                .small_button(tr("Bed and axes…"))
                .on_hover_text(tr("Step by step: find the bed's corners (and the axes' real travel) with the laser's dot"))
                .clicked()
            {
                crate::bed_cal::open(app);
            }
        });
    });
}

fn focus_note(app: &App, ui: &mut Ui) {
    let prof = app.settings.profile();
    if matches!(prof.connection, Connection::Moonraker { .. }) && prof.klipper.is_none() {
        ui.label(
            RichText::new(tr(
                "This Klipper machine hasn't been through the setup assistant yet.",
            ))
            .color(theme::warn())
            .size(12.0),
        );
    }
}

/// An interrupted job: continue it from where it stopped.
pub fn continue_card(app: &mut App, ui: &mut Ui) {
    let Some(j) = app.settings.last_job.clone() else {
        return;
    };
    let homed = app
        .status
        .homed
        .as_deref()
        .is_some_and(|h| h.contains('x') && h.contains('y'));
    egui::Frame::new()
        .fill(theme::warn().gamma_multiply(0.12))
        .stroke(egui::Stroke::new(1.0, theme::warn()))
        .corner_radius(6)
        .inner_margin(10)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(tr("Unfinished job")).strong().color(theme::warn()));
            ui.label(tf(
                "{} stopped at {} %.",
                &[&j.file, &format!("{:.0}", j.fraction() * 100.0)],
            ));
            ui.label(
                RichText::new(tr(
                    "If the material hasn't moved, Beamistry can carry on from there: it runs the job's \
                     start (focus, air), moves to that spot with the laser off and continues. Home first \
                     if the printer was off.",
                ))
                .color(theme::muted())
                .size(12.0),
            );
            ui.horizontal_wrapped(|ui| {
                ui.label(tr("Start earlier by"));
                ui.add(crate::calc::drag(&mut app.settings.continue_back).range(0..=500))
                    .on_hover_text(tr(
                        "Cutting moves to do again: the printer reads a little ahead, so the last few \
                         may not have been cut. Engraving gets a little darker where it overlaps.",
                    ));
                ui.label(tr("moves"));
            });
            ui.horizontal_wrapped(|ui| {
                let can = app.is_connected() && homed;
                if ui
                    .add_enabled(can, theme::primary_button(tr("Continue the job")))
                    .on_disabled_hover_text(tr("Connect and home X and Y first."))
                    .clicked()
                {
                    app.continue_job(app.settings.continue_back);
                }
                if !homed && app.is_connected() && ui.button(tr("Home all")).clicked() {
                    app.home_all();
                }
                if ui.button(tr("Forget it")).clicked() {
                    app.settings.last_job = None;
                }
            });
        });
}

fn run_panel(app: &mut App, ui: &mut Ui) {
    let progress = app
        .status
        .progress
        .unwrap_or(if app.job_done { 1.0 } else { 0.0 });
    let elapsed = app.job_started.map_or(0.0, |t| t.elapsed().as_secs_f64());
    if app.job_done {
        ui.heading(tr("Job complete"));
    } else if app.job_running {
        ui.heading(if app.paused {
            tr("Paused")
        } else {
            tr("Running")
        });
    } else {
        ui.heading(tr("No job running"));
    }
    ui.add_space(8.0);
    status_lights(app, ui);
    if app.can_continue_job() {
        ui.add_space(12.0);
        continue_card(app, ui);
    }
    ui.add_space(12.0);
    theme::card().show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.label(
            RichText::new(format!("{:.0}%", progress * 100.0))
                .size(32.0)
                .strong(),
        );
        if app.job_running || app.job_done {
            ui.add(egui::ProgressBar::new(progress as f32));
        } else {
            ui.label(RichText::new(tr("Start the job from Prepare.")).color(theme::muted()));
        }
        ui.add_space(6.0);
        let remaining = if progress > 0.02 {
            elapsed / progress * (1.0 - progress)
        } else {
            (app.job_estimate_s - elapsed).max(0.0)
        };
        egui::Grid::new("times")
            .num_columns(2)
            .spacing(vec2(16.0, 4.0))
            .show(ui, |ui| {
                ui.label(RichText::new(tr("Elapsed")).color(theme::muted()));
                ui.label(format_duration(elapsed));
                ui.end_row();
                ui.label(RichText::new(tr("Remaining")).color(theme::muted()));
                ui.label(if app.job_running {
                    format_duration(remaining)
                } else {
                    "-".into()
                });
                ui.end_row();
            });
    });
    ui.add_space(12.0);
    let w = ui.available_width();
    if app.job_running {
        let label = if app.paused {
            tr("Resume")
        } else {
            tr("Pause")
        };
        if ui
            .add(egui::Button::new(label).min_size(vec2(w, 36.0)))
            .clicked()
        {
            app.machine.send(if app.paused {
                Command::Resume
            } else {
                Command::Pause
            });
            app.paused = !app.paused;
        }
    }
    let stop = theme::danger_button(tr("STOP: laser off")).min_size(vec2(w, 44.0));
    if ui
        .add_enabled(app.is_connected(), stop)
        .on_hover_text(tr(
            "Stops at once and turns the laser off. The Esc key does the same while a job runs.",
        ))
        .clicked()
    {
        app.machine.send(Command::Stop);
        app.job_running = false;
        app.paused = false;
    }
    if crate::webcam::available(app) && app.is_connected() {
        ui.add_space(12.0);
        theme::section_label(ui, tr("Camera"));
        let w = ui.available_width();
        crate::webcam::show(app, ui, w);
    }
    if app.job_done {
        ui.add_space(12.0);
        ui.horizontal_wrapped(|ui| {
            if ui.add(theme::primary_button(tr("New design"))).clicked() {
                app.job_done = false;
                go(app, Phase::Design);
            }
            if ui.button(tr("Run again")).clicked() {
                app.job_done = false;
                go(app, Phase::Prepare);
            }
        });
    }
    ui.add_space(8.0);
    controls::console(app, ui);
}
