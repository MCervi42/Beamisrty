// SPDX-License-Identifier: AGPL-3.0-or-later
//! The bed and axes guide, done once while setting a machine up.
//!
//! With a swappable head in laser mode it measures everything with the
//! laser's low-power dot: how far X and Y really go (past Klipper's limits
//! if needed), then the bed's four corners. Beamistry then writes the
//! laser's own coordinates to Klipper (`openlaser-frame.cfg`): X 0 Y 0 on
//! the bed's front-left corner, the measured travel as the limits, so the
//! area outside the bed is the negative part.
//!
//! Otherwise (a laser that's always fitted) it finds the four corners
//! and Beamistry uses them as the work area.

use std::sync::mpsc::{channel, Receiver};
use std::time::Duration;

use egui::{pos2, vec2, RichText, Sense, Stroke, Ui};

use beamistry_core::{Connection, LaserFrame};
use beamistry_drivers::setup::{FrameWrite, Setup};

use crate::app::App;
use crate::i18n::{tf, tr};
use crate::icons::{self, Icon};
use crate::theme;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stage {
    Start,
    Home,
    XEnds,
    YEnds,
    Corner(usize),
    Result,
}

/// What Klipper's config says, read when the guide opens.
#[derive(Debug, Clone, Default)]
struct ReadBack {
    /// position_endstop of X and Y.
    endstop: Option<[f64; 2]>,
    /// position_min / position_max of X and Y.
    limits: Option<[[f64; 2]; 2]>,
    /// The printer's [safe_z_home] point.
    z_home: Option<[f64; 2]>,
}

pub struct BedCal {
    stage: Stage,
    /// Measure the axes and write the laser's coordinates to Klipper.
    full: bool,
    power: f64,
    safe: bool,
    /// The user has read the warning about moving past the limits.
    past_limits_ok: bool,
    step_mm: f64,
    /// [min, max] of X, then Y.
    ends: [[Option<f64>; 2]; 2],
    /// Front left, front right, back right, back left.
    corners: [Option<[f64; 2]>; 4],
    /// Only the front-left corner is found; the others come from the bed
    /// size typed in.
    by_size: bool,
    /// The bed's width and depth, for `by_size`.
    size: [f64; 2],
    /// The measured axis ends stop moves in the corner steps.
    barriers: bool,
    /// A move was cut short by the measured ends.
    stopped: bool,
    /// Where the head was right after homing.
    home_pos: Option<[f64; 2]>,
    waiting_home: bool,
    /// Home was pressed in this guide (needed before measuring).
    homed_here: bool,
    /// Moved past the limits: Klipper's position is shifted until homing.
    moved_free: bool,
    read: Option<Receiver<Result<ReadBack, String>>>,
    back: Option<ReadBack>,
    read_error: Option<String>,
    writing: Option<Receiver<Result<FrameWrite, String>>>,
    written: Option<Result<FrameWrite, String>>,
}

impl BedCal {
    /// Screenshots: jump to a step (0 X axis, 1..=4 a corner, 5 the end).
    #[cfg(test)]
    pub fn show_step(&mut self, n: usize) {
        self.past_limits_ok = true;
        self.stage = match n {
            0 => Stage::XEnds,
            1..=4 => Stage::Corner(n - 1),
            _ => Stage::Result,
        };
    }

    fn stages(&self) -> Vec<Stage> {
        let mut v = vec![Stage::Start, Stage::Home];
        if self.full {
            v.extend([Stage::XEnds, Stage::YEnds]);
        }
        let n = if self.by_size { 1 } else { 4 };
        v.extend((0..n).map(Stage::Corner));
        v.push(Stage::Result);
        v
    }
}

fn url(app: &App) -> Option<String> {
    match &app.settings.profile().connection {
        Connection::Moonraker { url } if !url.is_empty() => Some(url.clone()),
        _ => None,
    }
}

/// The axes can be measured: Klipper, a swappable head, and its laser
/// config has the guide's macro.
fn can_measure_axes(app: &App) -> bool {
    let p = app.settings.profile();
    p.klipper.as_ref().is_some_and(|k| k.shared_pins)
}

/// The installed laser config has the guide's macro. Unknown (Klipper
/// hasn't listed its macros yet) counts as yes.
fn has_free_jog(app: &App) -> bool {
    app.laser_macros
        .as_ref()
        .is_none_or(|m| m.iter().any(|m| m == "OPENLASER_FREE_JOG"))
}

pub fn open(app: &mut App) {
    let full = can_measure_axes(app);
    let mut c = BedCal {
        stage: Stage::Start,
        full,
        power: 0.5,
        safe: false,
        past_limits_ok: false,
        step_mm: 10.0,
        ends: [[None; 2]; 2],
        corners: [None; 4],
        by_size: false,
        size: {
            let p = app.settings.profile();
            [p.bed_width_mm, p.bed_height_mm]
        },
        barriers: true,
        stopped: false,
        home_pos: None,
        waiting_home: false,
        homed_here: false,
        moved_free: false,
        read: None,
        back: None,
        read_error: None,
        writing: None,
        written: None,
    };
    if full {
        if let Some(url) = url(app) {
            let (tx, rx) = channel();
            std::thread::spawn(move || {
                let r = Setup::new(&url)
                    .and_then(|s| s.read())
                    .map(|cfg| read_back(&cfg.settings))
                    .map_err(|e| e.to_string());
                let _ = tx.send(r);
            });
            c.read = Some(rx);
        }
    }
    app.bed_cal = Some(c);
}

fn num(v: &serde_json::Value) -> Option<f64> {
    v.as_f64().or_else(|| v.as_str()?.trim().parse().ok())
}

fn pair(v: &serde_json::Value) -> Option<[f64; 2]> {
    if let Some(a) = v.as_array() {
        return Some([num(a.first()?)?, num(a.get(1)?)?]);
    }
    let (x, y) = v.as_str()?.split_once(',')?;
    Some([x.trim().parse().ok()?, y.trim().parse().ok()?])
}

fn read_back(settings: &serde_json::Value) -> ReadBack {
    let st = |a: &str, k: &str| num(&settings[a][k]);
    let endstop = match (
        st("stepper_x", "position_endstop"),
        st("stepper_y", "position_endstop"),
    ) {
        (Some(x), Some(y)) => Some([x, y]),
        _ => None,
    };
    let lim = |a: &str| Some([st(a, "position_min").unwrap_or(0.0), st(a, "position_max")?]);
    let limits = match (lim("stepper_x"), lim("stepper_y")) {
        (Some(x), Some(y)) => Some([x, y]),
        _ => None,
    };
    ReadBack {
        endstop,
        limits,
        z_home: pair(&settings["safe_z_home"]["home_xy_position"]),
    }
}

/// Where the point being measured is now. Measuring the axes: the
/// toolhead's true position (Klipper's own is shifted after moving past
/// the limits). Corners only: the laser's dot (the head plus its offset).
fn here(app: &App, c: &BedCal) -> Option<[f64; 2]> {
    if c.full {
        return app
            .free_pos
            .or_else(|| app.status.position.map(|[x, y, _]| [x, y]));
    }
    let [x, y, _] = app.status.position?;
    let off = app.settings.profile().laser_offset_mm;
    Some([x + off[0], y + off[1]])
}

/// The work area from corners (corners-only mode): the largest rectangle
/// inside them.
pub fn area(corners: &[[f64; 2]; 4]) -> Option<(f64, f64, f64, f64)> {
    let f = LaserFrame {
        corners: *corners,
        ..Default::default()
    };
    f.bed().map(|(x0, y0, x1, y1)| (x0, y0, x1 - x0, y1 - y0))
}

fn frame_of(c: &BedCal) -> Option<LaserFrame> {
    let [[Some(x0), Some(x1)], [Some(y0), Some(y1)]] = c.ends else {
        return None;
    };
    let corners = [c.corners[0]?, c.corners[1]?, c.corners[2]?, c.corners[3]?];
    let endstop = c.back.as_ref().and_then(|b| b.endstop).or(c.home_pos)?;
    Some(LaserFrame {
        endstop,
        travel: [[x0, x1], [y0, y1]],
        corners,
        z_home: c.back.as_ref().and_then(|b| b.z_home),
    })
}

pub fn window(app: &mut App, ctx: &egui::Context) {
    let Some(mut c) = app.bed_cal.take() else {
        return;
    };
    poll(app, &mut c);
    let mut open = true;
    let mut done = false;
    theme::dialog(ctx, tr("Bed and axes"))
        .open(&mut open)
        .show(ctx, |ui| {
            ui.set_max_width(theme::fit_width(ctx, 560.0));
            theme::fit_body(ui, |ui| done = body(app, &mut c, ui));
        });
    if c.read.is_some() || c.writing.is_some() {
        ctx.request_repaint_after(Duration::from_millis(200));
    }
    if (!open || done) && c.writing.is_none() {
        // Leaving the guide turns the pointer off.
        if app.pointer.is_some() {
            app.laser_off_now();
        }
        // Klipper's position is shifted after moving past the limits:
        // home X and Y so it's true again.
        if c.moved_free && !matches!(c.written, Some(Ok(_))) {
            app.run_now("G28 X Y\nOPENLASER_FREE_RESET".into());
            app.info(tr(
                "X and Y are homed again: moving past the limits had shifted the printer's position.",
            ));
        }
        app.free_pos = None;
        return;
    }
    app.bed_cal = Some(c);
}

fn poll(app: &mut App, c: &mut BedCal) {
    if let Some(rx) = &c.read {
        if let Ok(r) = rx.try_recv() {
            c.read = None;
            match r {
                Ok(b) => {
                    prefill_ends(c, &b);
                    c.back = Some(b);
                }
                Err(e) => c.read_error = Some(e),
            }
        }
    }
    if let Some(rx) = &c.writing {
        if let Ok(r) = rx.try_recv() {
            c.writing = None;
            if let Ok(w) = &r {
                if w.state.ready && !w.rolled_back {
                    if let Some(f) = frame_of(c) {
                        apply_frame(app, f);
                    }
                    app.free_pos = None;
                    c.moved_free = false;
                }
            }
            c.written = Some(r);
        }
    }
    // Homed: remember where (the endstop end of each axis). The guide's
    // home ends with a zero move that reports the position.
    if c.waiting_home {
        if let Some([x, y]) = app.free_pos {
            c.waiting_home = false;
            c.home_pos = Some([x, y]);
            if c.back.as_ref().is_none_or(|b| b.endstop.is_none()) {
                let b = ReadBack {
                    endstop: Some([x, y]),
                    limits: c.back.as_ref().and_then(|b| b.limits),
                    z_home: c.back.as_ref().and_then(|b| b.z_home),
                };
                prefill_ends(c, &b);
            }
        }
    }
}

/// The end of each axis where its endstop is is known already.
fn prefill_ends(c: &mut BedCal, b: &ReadBack) {
    let Some(e) = b.endstop else { return };
    for axis in 0..2 {
        let at_max = b
            .limits
            .map(|l| (e[axis] - l[axis][1]).abs() < (e[axis] - l[axis][0]).abs())
            .unwrap_or(false);
        let slot = &mut c.ends[axis][usize::from(at_max)];
        if slot.is_none() {
            *slot = Some(e[axis]);
        }
    }
}

/// Saves the measured coordinates in the profile: from now on the bed is
/// at 0, 0 and the laser's dot is the toolhead.
fn apply_frame(app: &mut App, f: LaserFrame) {
    let Some((w, h)) = f.bed_size() else { return };
    let p = app.settings.profile_mut();
    p.bed_x0_mm = 0.0;
    p.bed_y0_mm = 0.0;
    p.bed_width_mm = (w * 10.0).round() / 10.0;
    p.bed_height_mm = (h * 10.0).round() / 10.0;
    p.bed_calibrated = true;
    p.laser_offset_mm = [0.0, 0.0];
    if let Some(k) = p.klipper.as_mut() {
        k.frame = Some(f);
    }
}

/// The bed seen from above, with the corner being found lit.
fn picture(ui: &mut Ui, c: &BedCal, highlight: Option<usize>, axis: Option<usize>) {
    let w = ui.available_width().min(300.0);
    let (r, _) = ui.allocate_exact_size(vec2(w, 132.0), Sense::hover());
    let p = ui.painter_at(r);
    p.rect_filled(r, 8.0, theme::bg().gamma_multiply(0.6));
    // The frame the head moves in, the bed inside it.
    let travel = egui::Rect::from_center_size(r.center() - vec2(0.0, 4.0), vec2(w * 0.72, 94.0));
    p.rect_stroke(
        travel,
        4.0,
        Stroke::new(1.0, theme::muted().gamma_multiply(0.5)),
        egui::StrokeKind::Inside,
    );
    let bed = travel
        .shrink2(vec2(w * 0.07, 12.0))
        .translate(vec2(w * 0.03, 4.0));
    p.rect_filled(bed, 3.0, theme::bed().gamma_multiply(0.8));
    p.rect_stroke(
        bed,
        3.0,
        Stroke::new(1.0, theme::bed_border()),
        egui::StrokeKind::Inside,
    );
    let font = egui::FontId::proportional(10.5);
    p.text(
        pos2(r.center().x, r.bottom() - 3.0),
        egui::Align2::CENTER_BOTTOM,
        tr("front (you)"),
        font.clone(),
        theme::muted(),
    );
    // The axis being measured, as an arrow across the frame.
    if let Some(a) = axis {
        let col = theme::accent();
        let (from, to) = if a == 0 {
            (
                pos2(travel.left() + 4.0, travel.center().y),
                pos2(travel.right() - 4.0, travel.center().y),
            )
        } else {
            (
                pos2(travel.center().x, travel.bottom() - 4.0),
                pos2(travel.center().x, travel.top() + 4.0),
            )
        };
        p.line_segment([from, to], Stroke::new(2.0, col));
        for (end, set) in [(from, c.ends[a][0].is_some()), (to, c.ends[a][1].is_some())] {
            p.circle_filled(end, 4.5, if set { theme::ok() } else { col });
        }
        p.text(
            pos2(travel.left() + 6.0, travel.top() + 4.0),
            egui::Align2::LEFT_TOP,
            if a == 0 { "X" } else { "Y" },
            egui::FontId::proportional(12.0),
            col,
        );
    }
    let pts = [
        bed.left_bottom(),
        bed.right_bottom(),
        bed.right_top(),
        bed.left_top(),
    ];
    for (i, at) in pts.iter().enumerate() {
        let hot = highlight == Some(i);
        if hot {
            theme::glow(&p, *at, 16.0, theme::accent().gamma_multiply(0.7));
        }
        let color = if hot {
            theme::accent()
        } else if c.corners[i].is_some() {
            theme::ok()
        } else {
            theme::muted()
        };
        p.circle_filled(*at, if hot { 5.0 } else { 4.0 }, color);
    }
    if c.full {
        p.text(
            bed.left_bottom() + vec2(4.0, -4.0),
            egui::Align2::LEFT_BOTTOM,
            "0, 0",
            egui::FontId::proportional(10.0),
            theme::muted(),
        );
    }
}

fn text(ui: &mut Ui, s: &str) {
    ui.add(egui::Label::new(RichText::new(s)).wrap());
}

fn note(ui: &mut Ui, s: &str, color: egui::Color32) {
    ui.add(egui::Label::new(RichText::new(s).color(color).size(12.5)).wrap());
}

/// Moves the head, past Klipper's limits if needed (measuring the axes),
/// with the pointer kept on.
/// A move cut to the measured ends of the axes (in the corner steps, once
/// both ends of an axis are known).
fn within_ends(c: &BedCal, pos: Option<[f64; 2]>, d: [f64; 2]) -> [f64; 2] {
    let Some(p) = pos else { return d };
    if !c.barriers || !matches!(c.stage, Stage::Corner(_)) {
        return d;
    }
    let mut out = d;
    for k in 0..2 {
        if let [Some(a), Some(b)] = c.ends[k] {
            let (lo, hi) = (a.min(b), a.max(b));
            let to = (p[k] + d[k]).clamp(lo, hi.max(lo));
            // Already past an end: only moves back in are allowed.
            out[k] = if p[k] < lo {
                d[k].max(0.0)
            } else if p[k] > hi {
                d[k].min(0.0)
            } else {
                to - p[k]
            };
        }
    }
    out
}

fn free_move(app: &mut App, c: &mut BedCal, dx: f64, dy: f64) {
    if c.full {
        let f = app.settings.jog_feed_mm_min;
        let want = [dx * c.step_mm, dy * c.step_mm];
        let [mx, my] = within_ends(c, here(app, c), want);
        c.stopped = (mx - want[0]).abs() > 1e-6 || (my - want[1]).abs() > 1e-6;
        if mx.abs() < 1e-6 && my.abs() < 1e-6 {
            return;
        }
        app.keep_pointer();
        app.run_now(format!("OPENLASER_FREE_JOG X={mx:.3} Y={my:.3} F={f:.0}"));
        c.moved_free = true;
    } else {
        app.settings.jog_step_mm = c.step_mm;
        app.jog(dx, dy);
    }
}

/// Homes one axis. In the full guide that axis' shift from moves past the
/// limits is cleared too, and the true position asked for again.
fn home_axis(app: &mut App, c: &mut BedCal, axis: &str) {
    c.stopped = false;
    if c.full {
        let var = if axis == "X" { "off_x" } else { "off_y" };
        app.free_pos = None;
        app.run_now(format!(
            "G28 {axis}\nSET_GCODE_VARIABLE MACRO=OPENLASER_FREE_JOG VARIABLE={var} VALUE=0\nOPENLASER_FREE_JOG X=0 Y=0"
        ));
    } else {
        app.run_now(format!("G28 {axis}"));
    }
}

/// A box to type a value in by hand (the head needn't go there); sums
/// work too. Empty until a value is known. Returns the new value when one
/// was typed.
fn typed(
    ui: &mut Ui,
    salt: impl std::hash::Hash + std::fmt::Debug,
    value: Option<f64>,
) -> Option<f64> {
    let id = ui.scope_id().with(("typed", salt));
    let mut text: String = ui
        .data_mut(|d| d.get_temp::<String>(id))
        .unwrap_or_else(|| value.map(|v| format!("{v:.2}")).unwrap_or_default());
    let r = ui
        .add(
            egui::TextEdit::singleline(&mut text)
                .desired_width(70.0)
                .hint_text(tr("type")),
        )
        .on_hover_text(tr("Type the value if you already know it"));
    if r.has_focus() {
        ui.data_mut(|d| d.insert_temp(id, text.clone()));
    }
    if r.lost_focus() {
        ui.data_mut(|d| d.remove::<String>(id));
        return crate::calc::parse(&text);
    }
    None
}

/// Arrows, steps and Z, in one block.
fn move_pad(app: &mut App, c: &mut BedCal, ui: &mut Ui) {
    let can = app.is_connected() && !app.job_running;
    let z_present = app.settings.profile().z.present;
    ui.add_enabled_ui(can, |ui| {
        ui.horizontal_top(|ui| {
            egui::Grid::new("bed-cal-pad")
                .spacing(vec2(4.0, 4.0))
                .show(ui, |ui| {
                    for row in [
                        [(135, -1.0, 1.0), (90, 0.0, 1.0), (45, 1.0, 1.0)],
                        [(180, -1.0, 0.0), (-1, 0.0, 0.0), (0, 1.0, 0.0)],
                        [(225, -1.0, -1.0), (270, 0.0, -1.0), (315, 1.0, -1.0)],
                    ] {
                        for (deg, dx, dy) in row {
                            if deg < 0 {
                                ui.add_sized(
                                    [34.0, 34.0],
                                    egui::Label::new(RichText::new("XY").strong()),
                                );
                            } else if icons::button(ui, Icon::Arrow(deg), false, 34.0, tr("Move"))
                                .clicked()
                            {
                                free_move(app, c, dx, dy);
                            }
                        }
                        ui.end_row();
                    }
                });
            if z_present {
                ui.add_space(6.0);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 4.0;
                    if icons::button(ui, Icon::Arrow(90), false, 34.0, tr("Z up")).clicked() {
                        app.keep_pointer();
                        app.jog_z(app.settings.z_step_mm);
                    }
                    ui.add_sized([34.0, 34.0], egui::Label::new(RichText::new("Z").strong()));
                    if icons::button(ui, Icon::Arrow(270), false, 34.0, tr("Z down")).clicked() {
                        app.keep_pointer();
                        app.jog_z(-app.settings.z_step_mm);
                    }
                });
            }
            ui.add_space(10.0);
            ui.vertical(|ui| {
                let l = ui.label(
                    RichText::new(tr("Step (mm)"))
                        .color(theme::muted())
                        .size(11.5),
                );
                ui.horizontal_wrapped(|ui| {
                    for s in [0.1, 1.0, 10.0, 50.0] {
                        ui.selectable_value(&mut c.step_mm, s, format!("{s}"));
                    }
                })
                .response
                .labelled_by(l.id);
                ui.label(RichText::new(tr("Speed")).color(theme::muted()).size(11.5));
                ui.add(
                    crate::calc::drag(&mut app.settings.jog_feed_mm_min)
                        .range(10.0..=6000.0)
                        .speed(10.0)
                        .suffix(" mm/min"),
                );
            });
        });
    });
    ui.horizontal_wrapped(|ui| {
        for (axis, label) in [("X", tr("Home X")), ("Y", tr("Home Y"))] {
            if ui
                .add_enabled(can, egui::Button::new(label).small())
                .on_hover_text(tr(
                    "Back to a known position after the head ran into an end.",
                ))
                .clicked()
            {
                home_axis(app, c, axis);
            }
        }
        if c.full
            && matches!(c.stage, Stage::Corner(_))
            && c.ends.iter().any(|e| e[0].is_some() && e[1].is_some())
        {
            ui.checkbox(&mut c.barriers, tr("Stop at the measured ends"));
        }
    });
    if c.stopped {
        note(
            ui,
            tr("Stopped at the measured end of the axis."),
            theme::muted(),
        );
    }
    match here(app, c) {
        Some([x, y]) => {
            ui.label(
                RichText::new(format!("X {x:.2}   Y {y:.2}"))
                    .monospace()
                    .color(theme::muted()),
            );
        }
        None => note(
            ui,
            tr("The machine hasn't reported where the head is yet."),
            theme::warn(),
        ),
    }
}

/// The warning before moving past the limits; true once accepted.
fn limits_warning(c: &mut BedCal, ui: &mut Ui) -> bool {
    egui::Frame::new()
        .fill(theme::warn().gamma_multiply(0.12))
        .stroke(Stroke::new(1.0, theme::warn()))
        .corner_radius(6)
        .inner_margin(8)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(tr("Careful: no limits here")).strong().color(theme::warn()));
            note(ui, tr("In this guide the head can move past the printer's limits, as far as you send it. If it runs into the frame, the belts skip, the motors grind, and parts can break. Near the ends, use 1 mm or 0.1 mm steps and stop as soon as the head is at the end or something touches."), theme::text());
            ui.checkbox(&mut c.past_limits_ok, tr("I understand, and I'll move carefully"));
        });
    c.past_limits_ok
}

/// Returns true when the guide is finished.
fn body(app: &mut App, c: &mut BedCal, ui: &mut Ui) -> bool {
    let connected = app.is_connected();
    let stages = c.stages();
    let idx = stages.iter().position(|s| *s == c.stage).unwrap_or(0);
    // Steps along the top.
    ui.horizontal_wrapped(|ui| {
        for (i, s) in stages.iter().enumerate() {
            let name = match s {
                Stage::Start => tr("Start"),
                Stage::Home => tr("Home"),
                Stage::XEnds => tr("X axis"),
                Stage::YEnds => tr("Y axis"),
                Stage::Corner(_) if *s == Stage::Corner(0) => tr("Corners"),
                Stage::Corner(_) => continue,
                Stage::Result => tr("Save"),
            };
            let active =
                i == idx || (matches!(s, Stage::Corner(0)) && matches!(c.stage, Stage::Corner(_)));
            let past = i < idx && !active;
            let color = if active {
                theme::accent()
            } else if past {
                theme::ok()
            } else {
                theme::muted()
            };
            ui.label(RichText::new(name).size(12.0).color(color));
            if *s != Stage::Result {
                ui.label(RichText::new("›").color(theme::muted()));
            }
        }
    });
    ui.separator();
    let mut can_next = true;
    let mut finished = false;
    match c.stage {
        Stage::Start => {
            picture(ui, c, None, None);
            if c.full {
                text(ui, tr("Done once, while setting the machine up. With the laser's faint dot you find how far each axis really goes, then the bed's four corners. Beamistry then writes the laser's own coordinates to Klipper: X 0 Y 0 on the bed's front-left corner, and the whole travel usable, so the part outside the bed is below 0."));
            } else {
                text(ui, tr("With the laser's faint dot you find the bed's four corners. From then on the canvas, the bed checks and placing use exactly that area."));
            }
            text(
                ui,
                tr("You'll need: the laser head fitted, laser glasses on, and about ten minutes."),
            );
            if can_measure_axes(app) {
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    ui.selectable_value(&mut c.full, true, tr("Axes and corners (recommended)"));
                    ui.selectable_value(&mut c.full, false, tr("Only the corners"));
                });
            }
            ui.checkbox(&mut c.by_size, tr("I know the bed size: find only the front-left corner"))
                .on_hover_text(tr("Measure one corner, type the bed's width and depth, and Beamistry works out the other three."));

            if !connected {
                note(ui, tr("Connect to the machine first."), theme::warn());
                can_next = false;
            } else if c.full && !app.laser_config_loaded() {
                note(
                    ui,
                    tr("Switch the printer to laser mode first (Device page)."),
                    theme::warn(),
                );
                can_next = false;
            } else if c.full && !has_free_jog(app) {
                note(ui, tr("The laser config on the printer is from an older Beamistry. Install it again (Settings › Machine › Edit, then Install), or measure only the corners."), theme::warn());
                can_next = false;
            }
            if c.full {
                if let Some(e) = &c.read_error {
                    note(
                        ui,
                        &tf("Couldn't read the printer's config: {}", &[e]),
                        theme::warn(),
                    );
                }
            }
        }
        Stage::Home => {
            text(ui, tr("Home the machine, then turn on the pointer: the laser at a tiny power, so you see its dot without burning. Raise the power a little if you can't see it."));
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(connected, theme::primary_button(tr("Home all")))
                    .clicked()
                {
                    app.free_pos = None;
                    c.moved_free = false;
                    c.home_pos = None;
                    c.waiting_home = c.full;
                    c.homed_here = true;
                    app.must_home = None;
                    app.run_now(if c.full {
                        "G28\nOPENLASER_FREE_RESET\nOPENLASER_FREE_JOG X=0 Y=0".into()
                    } else {
                        "G28".into()
                    });
                }
                if let Some([x, y]) = c.home_pos {
                    ui.label(
                        RichText::new(tf(
                            "Homed at X {} Y {}",
                            &[&format!("{x:.1}"), &format!("{y:.1}")],
                        ))
                        .color(theme::ok()),
                    );
                }
            });
            let homed = app
                .status
                .homed
                .as_deref()
                .is_some_and(|h| h.contains('x') && h.contains('y'));
            if !c.homed_here {
                note(
                    ui,
                    tr("Homing is needed first: everything is measured from it."),
                    theme::warn(),
                );
                can_next = false;
            } else if !homed || (c.full && c.home_pos.is_none()) {
                note(ui, tr("Waiting for X and Y to be homed…"), theme::muted());
                can_next = false;
            }
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.label(tr("Pointer power"));
                for p in [0.2, 0.5, 1.0, 2.0] {
                    ui.selectable_value(&mut c.power, p, format!("{p} %"));
                }
            });
            ui.checkbox(&mut c.safe, tr("I'm wearing laser glasses."));
            ui.horizontal_wrapped(|ui| {
                let on = app.pointer.is_some();
                if ui
                    .add_enabled(
                        connected && c.safe,
                        theme::primary_button(if on {
                            tr("Pointer on: change power")
                        } else {
                            tr("Turn the pointer on")
                        }),
                    )
                    .clicked()
                {
                    app.pointer_on(c.power, 15.0);
                }
                if ui
                    .add_enabled(on, theme::danger_button(tr("Laser off")))
                    .clicked()
                {
                    app.laser_off_now();
                }
            });
            note(ui, tr("The pointer stays on while you move the head, and turns itself off 5 minutes after the last move."), theme::muted());
        }
        Stage::XEnds | Stage::YEnds => {
            let axis = usize::from(c.stage == Stage::YEnds);
            picture(ui, c, None, Some(axis));
            text(
                ui,
                if axis == 0 {
                    tr("Move the head along X to each end of its travel: as far left and as far right as it can go without touching anything. The end with the endstop is already filled in from homing.")
                } else {
                    tr("Now Y: as far towards you and as far back as the head can go. The end with the endstop is already filled in from homing.")
                },
            );
            if limits_warning(c, ui) {
                move_pad(app, c, ui);
            }
            let pos = here(app, c).map(|p| p[axis]);
            let names = if axis == 0 {
                [tr("Left end"), tr("Right end")]
            } else {
                [tr("Front end"), tr("Back end")]
            };
            egui::Grid::new("bed-cal-ends")
                .num_columns(4)
                .spacing(vec2(10.0, 6.0))
                .show(ui, |ui| {
                    for (i, name) in names.iter().enumerate() {
                        ui.label(*name);
                        ui.label(
                            RichText::new(
                                c.ends[axis][i].map_or("—".into(), |v| format!("{v:.2} mm")),
                            )
                            .monospace()
                            .color(if c.ends[axis][i].is_some() {
                                theme::ok()
                            } else {
                                theme::muted()
                            }),
                        );
                        if ui
                            .add_enabled(pos.is_some(), egui::Button::new(tr("The head is here")))
                            .clicked()
                        {
                            c.ends[axis][i] = pos;
                        }
                        if let Some(v) = typed(ui, (axis, i), c.ends[axis][i]) {
                            c.ends[axis][i] = Some(v);
                        }
                        ui.end_row();
                    }
                });
            can_next = match c.ends[axis] {
                [Some(a), Some(b)] => (b - a).abs() >= 10.0,
                _ => false,
            };
            if let [Some(a), Some(b)] = c.ends[axis] {
                if (b - a).abs() < 10.0 {
                    note(
                        ui,
                        tr("The two ends are too close together."),
                        theme::warn(),
                    );
                }
            }
        }
        Stage::Corner(i) => {
            picture(ui, c, Some(i), None);
            let what = [
                if c.by_size {
                    tr("Put the dot on the bed's front-left corner (nearest you, on the left). The other corners come from the bed size below.")
                } else {
                    tr("Put the dot on the bed's front-left corner (nearest you, on the left).")
                },
                tr("Now the front-right corner."),
                tr("Now the back-right corner (far from you, on the right)."),
                tr("And the back-left corner."),
            ][i];
            text(ui, what);
            if c.full && !c.past_limits_ok {
                limits_warning(c, ui);
            } else {
                move_pad(app, c, ui);
            }
            let pos = here(app, c);
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(
                        pos.is_some(),
                        theme::primary_button(tr("The dot is on the corner")),
                    )
                    .clicked()
                {
                    c.corners[i] = pos;
                }
                if let Some([x, y]) = c.corners[i] {
                    ui.label(
                        RichText::new(tf(
                            "Saved: X {} Y {}",
                            &[&format!("{x:.1}"), &format!("{y:.1}")],
                        ))
                        .color(theme::ok()),
                    );
                }
            });
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(tr("Or type it:")).color(theme::muted()));
                let p = c.corners[i].or(pos).unwrap_or([0.0, 0.0]);
                ui.label("X");
                if let Some(v) = typed(ui, ("cx", i), c.corners[i].map(|q| q[0])) {
                    c.corners[i] = Some([v, p[1]]);
                }
                ui.label("Y");
                if let Some(v) = typed(ui, ("cy", i), c.corners[i].map(|q| q[1])) {
                    c.corners[i] = Some([c.corners[i].map_or(p[0], |q| q[0]), v]);
                }
            });
            can_next = c.corners[i].is_some();
            if c.by_size {
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(tr("Bed size")).strong());
                    ui.add(
                        crate::calc::drag(&mut c.size[0])
                            .range(10.0..=2000.0)
                            .speed(0.5)
                            .suffix(" mm"),
                    );
                    ui.label("×");
                    ui.add(
                        crate::calc::drag(&mut c.size[1])
                            .range(10.0..=2000.0)
                            .speed(0.5)
                            .suffix(" mm"),
                    );
                });
                note(
                    ui,
                    tr("Width along X, depth along Y. The bed is taken as square with the axes."),
                    theme::muted(),
                );
                if let Some([x, y]) = c.corners[0] {
                    let [w, h] = c.size;
                    c.corners[1] = Some([x + w, y]);
                    c.corners[2] = Some([x + w, y + h]);
                    c.corners[3] = Some([x, y + h]);
                    for (k, (lo, hi)) in [(0, (x, x + w)), (1, (y, y + h))] {
                        if let [Some(a), Some(b)] = c.ends[k] {
                            if lo < a.min(b) - 0.5 || hi > a.max(b) + 0.5 {
                                note(ui, tr("The bed goes past the measured ends of the axes: check the size and the corner."), theme::warn());
                            }
                        }
                    }
                }
            }
        }
        Stage::Result => {
            finished = result(app, c, ui);
            can_next = false;
        }
    }
    ui.add_space(8.0);
    ui.separator();
    ui.horizontal(|ui| {
        if idx > 0 && c.writing.is_none() && ui.button(tr("‹ Back")).clicked() {
            c.stage = stages[idx - 1];
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if idx + 1 < stages.len()
                && ui
                    .add_enabled(can_next, theme::primary_button(tr("Next ›")))
                    .clicked()
            {
                c.stage = stages[idx + 1];
            }
            if app.pointer.is_some() {
                ui.label(RichText::new(tr("Pointer on")).color(theme::danger()));
            }
        });
    });
    finished
}

/// The last step: what was found, and saving it.
fn result(app: &mut App, c: &mut BedCal, ui: &mut Ui) -> bool {
    picture(ui, c, None, None);
    let corners = match c.corners {
        [Some(a), Some(b), Some(d), Some(e)] => [a, b, d, e],
        _ => {
            note(ui, tr("All four corners are needed."), theme::warn());
            return false;
        }
    };
    let grid = |ui: &mut Ui, rows: &[(&str, String)]| {
        egui::Grid::new(ui.next_auto_id())
            .num_columns(2)
            .spacing(vec2(12.0, 4.0))
            .show(ui, |ui| {
                for (k, v) in rows {
                    ui.label(RichText::new(*k).color(theme::muted()));
                    ui.label(RichText::new(v).strong());
                    ui.end_row();
                }
            });
    };
    let skew = LaserFrame {
        corners,
        ..Default::default()
    }
    .skew_mm();
    if skew > 1.0 {
        note(
            ui,
            &tf(
                "The bed is {} mm out of square with the axes: Beamistry uses the largest rectangle inside the corners. Turn the bed (or the frame) a little if you want the whole bed.",
                &[&format!("{skew:.1}")],
            ),
            theme::warn(),
        );
    }
    if !c.full {
        let Some((x0, y0, w, h)) = area(&corners) else {
            note(
                ui,
                tr("The corners are too close together: check them and try again."),
                theme::warn(),
            );
            return false;
        };
        grid(
            ui,
            &[
                (tr("Bed"), format!("{w:.1} × {h:.1} mm")),
                (tr("X"), format!("{x0:.1} … {:.1} mm", x0 + w)),
                (tr("Y"), format!("{y0:.1} … {:.1} mm", y0 + h)),
            ],
        );
        if x0 < 0.0 || y0 < 0.0 {
            note(
                ui,
                tr("Part of the bed is below 0: that's fine, the canvas shows it shaded."),
                theme::muted(),
            );
        }
        ui.add_space(6.0);
        if ui
            .add(theme::primary_button(tr("Use these as the bed")))
            .clicked()
        {
            let p = app.settings.profile_mut();
            p.bed_x0_mm = x0;
            p.bed_y0_mm = y0;
            p.bed_width_mm = w;
            p.bed_height_mm = h;
            p.bed_calibrated = true;
            app.info(tr("Bed corners saved: the canvas now shows the real bed."));
            return true;
        }
        return false;
    }
    let Some(frame) = frame_of(c).filter(|f| f.complete()) else {
        note(ui, tr("Something doesn't add up: check that both ends of each axis are saved and that the bed lies inside them."), theme::warn());
        return false;
    };
    let (Some((w, h)), Some(sx), Some(sy)) = (frame.bed_size(), frame.stepper(0), frame.stepper(1))
    else {
        return false;
    };
    grid(
        ui,
        &[
            (tr("Bed"), format!("{w:.1} × {h:.1} mm, from X 0 Y 0")),
            (tr("X can go"), format!("{:.1} … {:.1} mm", sx.1, sx.2)),
            (tr("Y can go"), format!("{:.1} … {:.1} mm", sy.1, sy.2)),
            (tr("Homes at"), format!("X {:.1}  Y {:.1}", sx.0, sy.0)),
        ],
    );
    if let Some(b) = c.back.as_ref().and_then(|b| b.limits) {
        note(
            ui,
            &tf(
                "Before: the printer allowed X {} … {} and Y {} … {} (its own coordinates).",
                &[
                    &format!("{:.1}", b[0][0]),
                    &format!("{:.1}", b[0][1]),
                    &format!("{:.1}", b[1][0]),
                    &format!("{:.1}", b[1][1]),
                ],
            ),
            theme::muted(),
        );
    }
    let mut setup = app.settings.profile().klipper.clone().unwrap_or_default();
    setup.frame = Some(frame.clone());
    let cfg = beamistry_klipper::frame::frame_config(&setup);
    egui::CollapsingHeader::new(tr("What will be written to Klipper"))
        .default_open(false)
        .show(ui, |ui| {
            ui.add(egui::Label::new(RichText::new(&cfg).monospace().size(11.5)).selectable(true));
        });
    note(ui, tr("Only laser mode uses these coordinates; printer mode stays exactly as it was. Klipper restarts, and if it doesn't start with them, the previous files are put back."), theme::muted());
    ui.add_space(6.0);
    let busy = c.writing.is_some();
    match &c.written {
        Some(Ok(w)) if w.state.ready && !w.rolled_back => {
            note(ui, tr("Saved. Klipper restarted with the laser's coordinates: home the machine once more to finish."), theme::ok());
            let homed = app
                .status
                .homed
                .as_deref()
                .is_some_and(|h| h.contains('x') && h.contains('y'));
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(
                        app.is_connected() && !homed,
                        theme::primary_button(tr("Home all")),
                    )
                    .clicked()
                {
                    app.home_all();
                }
                if homed {
                    ui.label(RichText::new(tr("Homed in the new coordinates.")).color(theme::ok()));
                }
            });
            let mut done = false;
            if ui
                .add_enabled(homed, theme::primary_button(tr("Done")))
                .clicked()
            {
                app.info(tr(
                    "The laser's coordinates are saved: X 0 Y 0 is the bed's front-left corner.",
                ));
                done = true;
            }
            return done;
        }
        Some(Ok(w)) => {
            note(ui, &tf("Klipper didn't start with the new coordinates, so the previous files were put back: {}", &[&w.state.message]), theme::danger());
        }
        Some(Err(e)) => note(ui, e, theme::danger()),
        None => {}
    }
    ui.horizontal_wrapped(|ui| {
        if ui
            .add_enabled(
                !busy && url(app).is_some(),
                theme::primary_button(tr("Write to the printer")),
            )
            .clicked()
        {
            if app.pointer.is_some() {
                app.laser_off_now();
            }
            let url = url(app).unwrap_or_default();
            let (tx, rx) = channel();
            std::thread::spawn(move || {
                let r = Setup::new(&url)
                    .and_then(|s| s.write_frame(&cfg))
                    .map_err(|e| e.to_string());
                let _ = tx.send(r);
            });
            c.writing = Some(rx);
            c.written = None;
        }
        if busy {
            ui.spinner();
            ui.label(tr("Writing and restarting Klipper…"));
        }
    });
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn area_from_four_corners() {
        let c = [
            [-13.0, -44.0],
            [244.0, -44.0],
            [244.0, 227.0],
            [-13.0, 227.0],
        ];
        assert_eq!(area(&c), Some((-13.0, -44.0, 257.0, 271.0)));
        assert_eq!(
            area(&[[0.0, 0.0], [5.0, 0.0], [5.0, 200.0], [0.0, 200.0]]),
            None
        );
    }

    fn test_cal() -> BedCal {
        BedCal {
            stage: Stage::Start,
            full: true,
            power: 0.5,
            safe: false,
            past_limits_ok: false,
            step_mm: 1.0,
            ends: [[None; 2]; 2],
            corners: [None; 4],
            by_size: false,
            size: [200.0, 200.0],
            barriers: true,
            stopped: false,
            home_pos: None,
            waiting_home: false,
            homed_here: false,
            moved_free: false,
            read: None,
            back: None,
            read_error: None,
            writing: None,
            written: None,
        }
    }

    #[test]
    fn klipper_settings_are_read() {
        let s = serde_json::json!({
            "stepper_x": {"position_endstop": -13.0, "position_min": -13.0, "position_max": 250.0},
            "stepper_y": {"position_endstop": "-44", "position_max": 235.0},
            "safe_z_home": {"home_xy_position": [117.0, 117.0]}
        });
        let b = read_back(&s);
        assert_eq!(b.endstop, Some([-13.0, -44.0]));
        assert_eq!(b.limits, Some([[-13.0, 250.0], [0.0, 235.0]]));
        assert_eq!(b.z_home, Some([117.0, 117.0]));
        let mut c = test_cal();
        prefill_ends(&mut c, &b);
        assert_eq!(c.ends, [[Some(-13.0), None], [Some(-44.0), None]]);
    }

    #[test]
    fn measured_ends_stop_corner_moves() {
        let mut c = test_cal();
        c.ends = [[Some(-10.0), Some(250.0)], [Some(0.0), Some(230.0)]];
        c.stage = Stage::Corner(1);
        // 10 mm right from 245 stops at 250; down past 0 stops at 0.
        let d = super::within_ends(&c, Some([245.0, 5.0]), [10.0, -10.0]);
        assert!((d[0] - 5.0).abs() < 1e-9 && (d[1] + 5.0).abs() < 1e-9);
        // While measuring the axes, nothing is stopped.
        c.stage = Stage::XEnds;
        assert_eq!(
            super::within_ends(&c, Some([245.0, 5.0]), [10.0, 0.0]),
            [10.0, 0.0]
        );
        c.stage = Stage::Corner(0);
        c.barriers = false;
        assert_eq!(
            super::within_ends(&c, Some([245.0, 5.0]), [10.0, 0.0]),
            [10.0, 0.0]
        );
    }
}
