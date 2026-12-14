// SPDX-License-Identifier: AGPL-3.0-or-later
//! Phone control, the app's side: starts and stops the page server with the
//! setting, tells it the state, and carries out what the phone asks.

use beamistry_core::placement::{Anchor, PlaceMode};
use beamistry_drivers::Command;
use kurbo::Shape as _;
use serde_json::{json, Value};

use crate::app::{App, Link, NoticeKind, Phase};
use crate::i18n::tr;
use crate::remote::{Cmd, Remote};

/// Once a frame: start or stop the server, run commands, refresh the state.
pub fn tick(app: &mut App, ctx: &egui::Context) {
    let want = app.settings.phone_control;
    let port = app.settings.phone_port;
    if app.settings.phone_key.len() < 8 {
        app.settings.phone_key = crate::remote::new_token();
    }
    let running = app
        .remote
        .as_ref()
        .is_some_and(|r| r.port == port && r.token == app.settings.phone_key);
    if !want || !running {
        app.remote = None;
    }
    if want && app.remote.is_none() && app.remote_error.as_ref().is_none_or(|(p, _)| *p != port) {
        match Remote::start(port, app.settings.phone_key.clone(), ctx.clone()) {
            Ok(r) => {
                app.remote = Some(r);
                app.remote_error = None;
            }
            Err(e) => app.remote_error = Some((port, e)),
        }
    }
    if !want {
        app.remote_error = None;
    }
    let Some(r) = &app.remote else { return };
    let cmds = r.take();
    for c in cmds {
        apply(app, c);
    }
    // The page's words, again whenever the language changes.
    let lang = format!("{:?}", app.settings.language);
    if app.remote.as_ref().is_some_and(|r| r.texts_lang != lang) {
        let t = texts();
        if let Some(r) = &mut app.remote {
            r.set_texts(lang, t);
        }
    }
    let wants = app.remote.as_ref().is_some_and(Remote::wants_state);
    if wants {
        let v = state(app);
        if let Some(r) = &mut app.remote {
            r.set_state(v);
        }
    }
    // Keep the state fresh while a phone is looking.
    if app.remote.as_ref().is_some_and(Remote::phone_connected) {
        ctx.request_repaint_after(std::time::Duration::from_millis(300));
    }
}

fn homed_xy(app: &App) -> bool {
    app.status
        .homed
        .as_deref()
        .is_some_and(|h| h.contains('x') && h.contains('y'))
}

fn apply(app: &mut App, c: Cmd) {
    let idle = app.is_connected() && !app.job_running;
    match c {
        Cmd::Connect => {
            if app.link == Link::Disconnected {
                app.connect();
            }
        }
        Cmd::HomeAll if idle => app.home_all(),
        Cmd::HomeX if idle => {
            app.run_now("G28 X".into());
        }
        Cmd::HomeY if idle => {
            app.run_now("G28 Y".into());
        }
        Cmd::Jog { dx, dy, step } if idle => {
            app.settings.jog_step_mm = step.clamp(0.01, 200.0);
            app.jog(dx.signum(), dy.signum());
        }
        Cmd::Z { dz } if idle => {
            app.keep_pointer();
            app.jog_z(dz.clamp(-50.0, 50.0));
        }
        Cmd::MoveTo { x, y } if idle => app.move_to(kurbo::Point::new(x, y)),
        Cmd::PointerOn { power } if idle => {
            app.pointer_on(power.clamp(0.0, 5.0), app.settings.pointer_minutes)
        }
        Cmd::LaserOff => app.laser_off_now(),
        Cmd::Frame { pointer } if idle => {
            app.frame_pointer = pointer;
            app.frame();
        }
        Cmd::FrameMaterial if idle => app.frame_material(),
        Cmd::PlaceHere => match app.laser_xy() {
            Some(p) => {
                let pl = &mut app.settings.placement;
                pl.mode = PlaceMode::AtPoint;
                pl.point = Some([p.x, p.y]);
                app.info(tr("The job is placed at the laser."));
            }
            None => app.error(tr("The machine hasn't reported its position yet.")),
        },
        Cmd::PlaceCentre => {
            let c = app.settings.profile().bed_rect().center();
            let pl = &mut app.settings.placement;
            pl.mode = PlaceMode::AtPoint;
            pl.anchor = Anchor::Center;
            pl.point = Some([c.x, c.y]);
        }
        Cmd::Check { index, done } => {
            let n = app.checklist_items().len();
            if index < n {
                if app.checklist.len() < n {
                    app.checklist.resize(n, false);
                }
                app.checklist[index] = done;
            }
        }
        Cmd::Start if idle => {
            // The same lights as on the computer: red ones stop the start.
            match crate::workflow::blockers(app).first() {
                Some(b) => {
                    let b = b.clone();
                    app.error(b);
                }
                None => app.start_job_checked(),
            }
        }
        Cmd::Pause if app.job_running && !app.paused => {
            app.machine.send(Command::Pause);
            app.paused = true;
        }
        Cmd::Resume if app.job_running && app.paused => {
            app.machine.send(Command::Resume);
            app.paused = false;
        }
        Cmd::Stop => {
            app.machine.send(Command::Stop);
            app.job_running = false;
            app.paused = false;
            app.pointer = None;
        }
        Cmd::EmergencyStop => {
            app.machine.send(Command::EmergencyStop);
            app.job_running = false;
            app.paused = false;
            app.pointer = None;
        }
        Cmd::FirmwareRestart => app.machine.send(Command::FirmwareRestart),
        Cmd::MotorsOff if idle => app.motors_off(false),
        Cmd::Mode { laser } if idle && app.swappable_head() => app.switch_head(laser),
        Cmd::Macro { name } if idle => {
            // Only macros the printer has, as listed.
            if app.printer_macros.contains(&name) {
                app.run_now(name);
            }
        }
        Cmd::UserMacro { index } if idle => app.run_user_macro(index, true),
        Cmd::Continue { back } if idle => app.continue_job(back.min(500)),
        Cmd::ForgetJob => app.settings.last_job = None,
        Cmd::Focus if idle => app.move_to_focus(),
        Cmd::ProbeFocus if idle => app.probe_focus_here(),
        Cmd::LaserTo { x, y, pointer } if idle => {
            let power = app.settings.profile().pointer_power_pct;
            if pointer && power > 0.0 {
                app.pointer_on(power, app.settings.pointer_minutes);
            }
            app.move_to(kurbo::Point::new(x, y));
        }
        Cmd::PointToLaser { x, y } => match app.laser_xy() {
            Some(l) if !app.job_running => {
                crate::bed_points::shift_job(app, kurbo::Point::new(x, y), l);
                app.info(tr("The job moved: that point is now at the laser."));
            }
            _ => app.error(tr("The machine hasn't reported its position yet.")),
        },
        Cmd::PlaceAt { x, y } if !app.job_running => {
            let pl = &mut app.settings.placement;
            pl.mode = PlaceMode::AtPoint;
            pl.point = Some([x, y]);
            app.place_method = crate::position::PlaceMethod::Exact;
        }
        Cmd::NudgeJob { dx, dy } if !app.job_running => {
            if let Some(b) = app.placed_bounds() {
                let pl = &mut app.settings.placement;
                let at = pl.anchor.point(b);
                pl.mode = PlaceMode::AtPoint;
                pl.point = Some([
                    at.x + dx.clamp(-500.0, 500.0),
                    at.y + dy.clamp(-500.0, 500.0),
                ]);
                if app.place_method == crate::position::PlaceMethod::AsDrawn {
                    app.place_method = crate::position::PlaceMethod::Exact;
                }
            }
        }
        Cmd::Anchor { index } if !app.job_running => {
            if let Some(&a) = Anchor::ALL.get(index) {
                // Keep the job where it is: the new anchor's point now.
                let b = app.placed_bounds();
                let pl = &mut app.settings.placement;
                if let (PlaceMode::AtPoint, Some(b)) = (pl.mode, b) {
                    let p = a.point(b);
                    pl.point = Some([p.x, p.y]);
                }
                pl.anchor = a;
            }
        }
        Cmd::PlaceSaved { index } if !app.job_running => {
            if let Some(sp) = app.settings.profile().saved_points.get(index).cloned() {
                let pl = &mut app.settings.placement;
                pl.mode = PlaceMode::AtPoint;
                pl.point = Some([sp.x, sp.y]);
                app.place_method = crate::position::PlaceMethod::Exact;
            }
        }
        Cmd::FrameOutline if idle => app.frame_outline(),
        Cmd::Layer {
            index,
            power,
            speed,
            passes,
            enabled,
        } if !app.job_running => {
            let id = app.doc.layers().nth(index).map(|(id, _)| id);
            if let Some(id) = id {
                app.checkpoint();
                if let Some(l) = app.doc.layer_mut(id) {
                    if let Some(p) = power {
                        l.settings.power_pct = p.clamp(0.0, 100.0);
                    }
                    if let Some(v) = speed {
                        l.settings.speed_mm_min = v.clamp(1.0, 100_000.0);
                    }
                    if let Some(n) = passes {
                        l.settings.passes = n.clamp(1, 100);
                    }
                    if let Some(e) = enabled {
                        l.enabled = e;
                    }
                }
                app.touched();
            }
        }
        Cmd::Device { index, level } if app.is_connected() => {
            app.set_device(index, level.clamp(0.0, 1.0));
        }
        Cmd::SpeedFactor { percent } if app.is_connected() => {
            let p = percent.clamp(10.0, 300.0).round();
            app.speed_factor = p;
            app.machine.send(Command::RunLines(format!("M220 S{p}")));
        }
        Cmd::ZStep { mm } => app.settings.z_step_mm = mm.clamp(0.01, 50.0),
        _ => app.error(tr("Not now: connect first, or wait for the job.")),
    }
}

fn rect(r: kurbo::Rect) -> Value {
    json!([r.x0, r.y0, r.x1, r.y1])
}

/// The job's outline where it will run, as SVG path data (machine mm,
/// Y up), cached by design revision and placement.
fn outline(app: &mut App) -> Value {
    let Some(off) = app.job_offset() else {
        return Value::Null;
    };
    let key = (app.rev, [off.x, off.y]);
    if let Some((k, d)) = &app.remote_outline {
        if *k == key {
            return json!(d);
        }
    }
    let t = kurbo::Affine::translate(off);
    let mut d = String::new();
    for (_, s) in app.doc.shapes() {
        if !app.doc.layer(s.layer).is_some_and(|l| l.enabled) {
            continue;
        }
        let p = if s.image.is_some() {
            s.path.bounding_box().to_path(0.1)
        } else {
            s.path.clone()
        };
        // Coarse: the phone only needs the picture.
        let mut simple = kurbo::BezPath::new();
        kurbo::flatten(t * p, 0.2, |el| simple.push(el));
        d.push_str(&svg_short(&simple));
        if d.len() > 400_000 {
            d.clear();
            break;
        }
    }
    app.remote_outline = Some((key, d.clone()));
    json!(d)
}

/// Path data with one decimal.
fn svg_short(p: &kurbo::BezPath) -> String {
    use std::fmt::Write as _;
    let mut s = String::new();
    for el in p.elements() {
        match el {
            kurbo::PathEl::MoveTo(a) => {
                let _ = write!(s, "M{:.1} {:.1}", a.x, a.y);
            }
            kurbo::PathEl::LineTo(a) => {
                let _ = write!(s, "L{:.1} {:.1}", a.x, a.y);
            }
            kurbo::PathEl::ClosePath => s.push('Z'),
            _ => {}
        }
    }
    s
}

/// Everything the page shows.
pub fn state(app: &mut App) -> Value {
    let prof = app.settings.profile().clone();
    let link = match app.link {
        Link::Connected(_) => "connected",
        Link::Connecting => "connecting",
        Link::Disconnected => "disconnected",
    };
    let elapsed = app.job_started.map_or(0.0, |t| t.elapsed().as_secs_f64());
    let progress = app
        .status
        .progress
        .unwrap_or(if app.job_done { 1.0 } else { 0.0 });
    let remaining = if !app.job_running {
        0.0
    } else if progress > 0.02 {
        elapsed / progress * (1.0 - progress)
    } else {
        (app.job_estimate_s - elapsed).max(0.0)
    };
    let lamps: Vec<Value> = crate::workflow::lamp_list(app)
        .into_iter()
        .map(|(label, light, tip)| json!({"label": label, "light": light, "tip": tip}))
        .collect();
    let blockers = crate::workflow::blockers(app);
    let items = app.checklist_items();
    let checklist: Vec<Value> = items
        .iter()
        .enumerate()
        .map(|(i, t)| json!({"text": t, "done": app.checklist.get(i).copied().unwrap_or(false)}))
        .collect();
    let cont = app.can_continue_job().then(|| {
        app.settings
            .last_job
            .as_ref()
            .map(|j| json!({"file": j.file, "percent": (j.fraction() * 100.0).round()}))
    });
    let notice = app.notice.as_ref().map(|(t, k, at)| {
        json!({
            "text": t,
            "error": *k == NoticeKind::Error,
            "age": at.elapsed().as_secs_f64(),
        })
    });
    let log: Vec<String> = app.console.iter().rev().take(12).cloned().collect();
    let user_macros: Vec<Value> = prof
        .macros
        .iter()
        .map(|m| json!({"name": m.name, "confirm": m.confirm}))
        .collect();
    let job_bounds = app.placed_bounds();
    let outline = outline(app);
    let points: Vec<Value> = crate::bed_points::points(app)
        .iter()
        .take(400)
        .map(|k| json!([round2(k.at.x), round2(k.at.y), k.whole_job]))
        .collect();
    let layers: Vec<Value> = app
        .doc
        .layers()
        .enumerate()
        .filter(|(_, (id, _))| app.doc.shapes_on(*id).next().is_some())
        .map(|(i, (_, l))| {
            json!({
                "index": i,
                "name": l.name,
                "color": format!("#{:02x}{:02x}{:02x}", l.color[0], l.color[1], l.color[2]),
                "mode": tr(l.mode.label()),
                "power": l.settings.power_pct,
                "speed": l.settings.speed_mm_min,
                "passes": l.settings.passes,
                "enabled": l.enabled,
            })
        })
        .collect();
    let devices: Vec<Value> = prof
        .devices
        .iter()
        .enumerate()
        .map(|(i, d)| {
            json!({
                "index": i,
                "name": d.name,
                "kind": tr(d.kind.label()),
                "level": app.device_levels.get(&i).copied().unwrap_or(0.0),
                "dimmable": d.dimmable(),
            })
        })
        .collect();
    let temps: Vec<Value> = app
        .status
        .temps
        .iter()
        .map(|t| json!({"name": t.name, "actual": t.actual, "target": t.target}))
        .collect();
    let saved: Vec<Value> = prof
        .saved_points
        .iter()
        .map(|p| json!({"name": p.name, "x": p.x, "y": p.y}))
        .collect();
    let anchor = Anchor::ALL
        .iter()
        .position(|a| *a == app.settings.placement.anchor)
        .unwrap_or(6);
    let material = app
        .doc
        .material
        .as_ref()
        .map(|m| json!({"name": m.name, "thickness": m.thickness_mm}));
    let pos = app
        .laser_xy()
        .map(|p| json!([p.x, p.y, app.status.position.map_or(0.0, |q| q[2])]));
    json!({
        "lang": format!("{:?}", app.settings.language),
        "name": prof.name,
        "link": link,
        "state": app.status.state,
        "homed": homed_xy(app),
        "must_home": app.must_home.is_some(),
        "pos": pos,
        "phase": format!("{:?}", app.phase),
        "z": {
            "present": prof.z.present,
            "step": app.settings.z_step_mm,
            "probe": prof.z.probe().is_some(),
        },
        "job": {
            "name": app.job_name(),
            "has": app.doc.output_bounds().is_some(),
            "running": app.job_running,
            "paused": app.paused,
            "done": app.job_done,
            "progress": progress,
            "elapsed": elapsed,
            "remaining": remaining,
            "estimate": app.job_estimate_s,
            "bounds": job_bounds.map(rect),
            "outline": outline,
            "anchor": tr(app.settings.placement.anchor.label()),
            "anchor_index": anchor,
            "placed": app.settings.placement.mode == PlaceMode::AtPoint,
            "points": points,
            "size": job_bounds.map(|b| json!([b.width(), b.height()])),
        },
        "layers": layers,
        "material_info": material,
        "devices": devices,
        "temps": temps,
        "saved": saved,
        "speed_factor": app.speed_factor,
        "pointer_power": prof.pointer_power_pct,
        "bed": rect(prof.bed_rect()),
        "material": app.material_rect().map(rect),
        "lamps": lamps,
        "blockers": blockers,
        "checklist": {
            "on": app.settings.safety_prompts,
            "items": checklist,
        },
        "pointer": {
            "on": app.pointer.is_some(),
            "power": app.pointer.map(|p| p.1),
        },
        "frame_pointer": app.frame_pointer,
        "head": {
            "swappable": app.swappable_head(),
            "laser": app.laser_config_loaded(),
            "busy": app.head_task.is_some(),
        },
        "macros": {
            "user": user_macros,
            "printer": app.printer_macros,
        },
        "continue": cont.flatten(),
        "continue_back": app.settings.continue_back,
        "notice": notice,
        "log": log,
        "jog_step": app.settings.jog_step_mm,
        "running_phase": app.phase == Phase::Run,
    })
}

/// The page's words in the app's language.
fn texts() -> Value {
    let mut m = serde_json::Map::new();
    for k in crate::remote::page_words() {
        m.insert(k.into(), json!(tr(k)));
    }
    Value::Object(m)
}

fn round2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

/// The Phone control window: on/off, the address and its QR code.
pub fn window(app: &mut App, ctx: &egui::Context) {
    if !app.phone_open {
        return;
    }
    let mut open = true;
    crate::theme::dialog(ctx, tr("Phone control"))
        .open(&mut open)
        .pivot(egui::Align2::CENTER_CENTER)
        .default_pos(ctx.content_rect().center())
        .resizable(false)
        .collapsible(false)
        .show(ctx, |ui| {
            crate::theme::fit_body(ui, |ui| body(app, ui));
        });
    app.phone_open = open;
}

fn body(app: &mut App, ui: &mut egui::Ui) {
    use crate::theme;
    use egui::RichText;
    ui.set_max_width(420.0);
    ui.label(
        RichText::new(tr(
            "Run the job from your phone at the machine: home, move, pointer, frame, place the job, \
             the checklist, start, pause and stop. Make the design here first; keep Beamistry open.",
        ))
        .color(theme::muted()),
    );
    ui.add_space(6.0);
    ui.checkbox(
        &mut app.settings.phone_control,
        tr("Serve the phone page on this network"),
    );
    ui.horizontal(|ui| {
        ui.label(tr("Port"));
        ui.add(crate::calc::drag(&mut app.settings.phone_port).range(1024..=65535));
        if ui
            .button(tr("New key"))
            .on_hover_text(tr(
                "Makes a new address: phones with the old one can't control the laser any more.",
            ))
            .clicked()
        {
            app.settings.phone_key = crate::remote::new_token();
        }
    });
    if let Some((_, e)) = &app.remote_error {
        ui.label(
            RichText::new(format!("{}: {e}", tr("Couldn't start the phone page")))
                .color(theme::danger()),
        );
        ui.label(
            RichText::new(tr("Try another port."))
                .color(theme::muted())
                .size(12.0),
        );
    }
    let Some(r) = &app.remote else { return };
    let urls = r.urls();
    let seen = r.phone_connected();
    ui.add_space(6.0);
    if let Some(url) = urls.first() {
        if url.contains("localhost") {
            ui.label(
                RichText::new(tr(
                    "This computer has no network address: connect it to Wi-Fi or a cable.",
                ))
                .color(theme::warn()),
            );
        } else {
            ui.label(tr("Scan with the phone's camera, or type the address:"));
            ui.add_space(4.0);
            qr(ui, url, 200.0);
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(url).monospace());
                if ui.small_button(tr("Copy")).clicked() {
                    ui.ctx().copy_text(url.clone());
                }
            });
        }
    }
    ui.label(
        RichText::new(if seen {
            tr("A phone is connected.")
        } else {
            tr("No phone yet.")
        })
        .color(if seen { theme::ok() } else { theme::muted() }),
    );
    ui.label(
        RichText::new(tr(
            "The phone must be on the same network. If the page doesn't open, allow Beamistry \
             through the computer's firewall. The address has a secret key: share it only with \
             people who may run the laser.",
        ))
        .color(theme::muted())
        .size(12.0),
    );
}

/// Draws a QR code of `text`.
fn qr(ui: &mut egui::Ui, text: &str, size: f32) {
    use qrcodegen::{QrCode, QrCodeEcc};
    let Ok(code) = QrCode::encode_text(text, QrCodeEcc::Medium) else {
        return;
    };
    let n = code.size();
    let quiet = 2;
    let cells = (n + 2 * quiet) as f32;
    let (rect, _) = ui.allocate_exact_size(egui::vec2(size, size), egui::Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, 4.0, egui::Color32::WHITE);
    let cell = size / cells;
    for y in 0..n {
        for x in 0..n {
            if code.get_module(x, y) {
                let min =
                    rect.min + egui::vec2((x + quiet) as f32 * cell, (y + quiet) as f32 * cell);
                p.rect_filled(
                    egui::Rect::from_min_size(min, egui::vec2(cell + 0.5, cell + 0.5)),
                    0.0,
                    egui::Color32::BLACK,
                );
            }
        }
    }
}
