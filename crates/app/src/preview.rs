// SPDX-License-Identifier: AGPL-3.0-or-later
//! The job preview: the G-code run as the machine will run it, drawn on the
//! bed and played back like a slicer's preview.
//!
//! - **Colour by** layer, laser power (PWM), set speed, real speed (with
//!   acceleration), move type, air assist or time, with a legend that shows
//!   what each colour means and how much of the job it takes.
//! - **Timeline** at the bottom: play, pause, speed, drag to any moment;
//!   layer colours along it and marks where devices switch.
//! - **Head card:** where the head is, laser on or off and at what power,
//!   real and set speed, air assist, fans and other devices, the layer.
//! - **G-code:** the lines around the current move; click one to go there.
//!
//! Keys while previewing: Space plays or pauses, ←/→ step a move
//! (Shift: 5 seconds), Home/End.

use std::collections::HashSet;
use std::sync::mpsc::Receiver;
use std::sync::Arc;
use std::time::Instant;

use beamistry_gcode::sim::{Move, MoveKind, Sim, SimConfig};
use egui::{
    pos2, vec2, Align2, Color32, FontId, Pos2, Rect, RichText, Sense, Shape, Stroke, Ui, Vec2,
};
use kurbo::Point;

use crate::app::{App, Phase};
use crate::i18n::{tf, tr};
use crate::theme;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scheme {
    Layer,
    Power,
    Speed,
    RealSpeed,
    MoveType,
    Air,
    Time,
}

impl Scheme {
    pub const ALL: [Self; 7] = [
        Self::Layer,
        Self::Power,
        Self::Speed,
        Self::RealSpeed,
        Self::MoveType,
        Self::Air,
        Self::Time,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Layer => "Layer",
            Self::Power => "Laser power (PWM)",
            Self::Speed => "Set speed",
            Self::RealSpeed => "Real speed",
            Self::MoveType => "Move type",
            Self::Air => "Air assist",
            Self::Time => "Time",
        }
    }

    pub fn help(self) -> &'static str {
        match self {
            Self::Layer => "Each layer in its own colour, images as they will burn.",
            Self::Power => "How strongly the laser fires on each move: the S value, as a share of full power.",
            Self::Speed => "The speed each move asks for (F).",
            Self::RealSpeed => "The top speed the head really reaches, slowed by acceleration and corners. Short moves and small details never reach the set speed.",
            Self::MoveType => "Laser on, laser off (overscan and gaps), travel between shapes, and focus moves.",
            Self::Air => "Where air assist blows.",
            Self::Time => "Early moves dark, late ones bright: the order things happen in.",
        }
    }
}

/// One layer's share of the job.
#[derive(Debug, Clone)]
pub struct LayerInfo {
    pub color: [u8; 3],
    pub name: String,
    pub time: f32,
    pub burn_mm: f32,
}

/// The simulated job and what the preview needs alongside it.
pub struct Built {
    pub sim: Sim,
    /// For each move, its layer (index into `layers`), or `u16::MAX`.
    pub move_layer: Vec<u16>,
    pub layers: Vec<LayerInfo>,
    /// Moves that engrave an image, and which image.
    pub rasters: Vec<(std::ops::Range<usize>, beamistry_core::ShapeId)>,
    /// Layer bands along the timeline: start, end, layer.
    pub bands: Vec<(f32, f32, u16)>,
    /// Shift from G-code to canvas coordinates.
    pub shift: [f32; 2],
    pub has_z: bool,
}

pub struct State {
    built: Option<Arc<Built>>,
    key: u64,
    task: Option<(u64, Receiver<Arc<Built>>)>,
    /// The moment shown, seconds into the job.
    pub t: f32,
    pub playing: bool,
    pub speed: f32,
    pub scheme: Scheme,
    pub show_travel: bool,
    pub show_dark: bool,
    pub show_ghost: bool,
    pub show_gcode: bool,
    pub follow: bool,
    pub legend_open: bool,
    /// The legend in Prepare and Run (closed at first: placing comes first).
    pub legend_open_placing: bool,
    /// Go to this share of the job when next drawn (0–1).
    pub fraction: Option<f32>,
    pub hidden_layers: HashSet<u16>,
    hidden_kinds: HashSet<MoveKind>,
    last_frame: Option<Instant>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            built: None,
            key: 0,
            task: None,
            t: f32::MAX,
            playing: false,
            speed: 10.0,
            scheme: Scheme::Layer,
            show_travel: true,
            show_dark: false,
            show_ghost: true,
            show_gcode: false,
            follow: false,
            legend_open: true,
            legend_open_placing: false,
            fraction: None,
            hidden_layers: HashSet::new(),
            hidden_kinds: HashSet::new(),
            last_frame: None,
        }
    }
}

impl State {
    /// The preview is being worked out in the background.
    pub fn building(&self) -> bool {
        self.task.is_some()
    }
}

const SPEEDS: [f32; 7] = [1.0, 2.0, 5.0, 10.0, 50.0, 200.0, 1000.0];

fn hash_of(parts: &impl std::hash::Hash) -> u64 {
    use std::hash::Hasher;
    let mut h = std::collections::hash_map::DefaultHasher::new();
    parts.hash(&mut h);
    h.finish()
}

/// The built preview for the current design, building it in the
/// background when the design, placement or machine changed.
pub fn built(app: &mut App) -> Option<Arc<Built>> {
    let placing = matches!(app.phase, Phase::Prepare | Phase::Run);
    let rev = app.rev;
    let offset = if placing { app.job_offset() } else { None };
    let opts = app.gcode_options();
    let prof = app.settings.profile();
    let accel = prof.accel_mm_s2;
    let start_air = prof.firmware == beamistry_core::Firmware::Klipper
        && prof
            .klipper
            .as_ref()
            .is_some_and(|k| !k.air_assist_pin.trim().is_empty());
    let key = hash_of(&(
        rev,
        offset.map(|o| (o.x.to_bits(), o.y.to_bits())),
        format!("{opts:?}"),
        accel.to_bits(),
        start_air,
    ));
    if let Some((k, rx)) = &app.job_preview.task {
        if let Ok(b) = rx.try_recv() {
            let k = *k;
            app.job_preview.task = None;
            if k == key {
                app.job_preview.key = k;
                app.job_preview.built = Some(b);
            }
        }
    }
    let state = &app.job_preview;
    if state.key != key && state.task.as_ref().is_none_or(|(k, _)| *k != key) {
        let planned = app.planned();
        if planned.rev != rev {
            // The plan is still being made; the preview follows it.
            return app.job_preview.built.clone();
        }
        let tp = planned.toolpath.clone();
        let names: Vec<([u8; 3], String)> = app
            .doc
            .layers()
            .map(|(_, l)| (l.color, l.name.clone()))
            .collect();
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let tp = match offset {
                Some(o) => beamistry_plan::translate(&tp, o),
                None => tp,
            };
            let _ = tx.send(Arc::new(build(
                &tp, &opts, accel, start_air, &names, offset,
            )));
        });
        app.job_preview.task = Some((key, rx));
    }
    app.job_preview.built.clone()
}

fn build(
    tp: &beamistry_plan::Toolpath,
    opts: &beamistry_gcode::GcodeOptions,
    accel: f64,
    start_air: bool,
    names: &[([u8; 3], String)],
    offset: Option<kurbo::Vec2>,
) -> Built {
    let (g, map) = beamistry_gcode::write_mapped(tp, opts);
    let cfg = SimConfig::new(opts, accel, start_air);
    let sim = beamistry_gcode::sim::simulate(&g, &cfg, Some(&map));
    let mut layers: Vec<LayerInfo> = Vec::new();
    let mut move_layer = Vec::with_capacity(sim.moves.len());
    let mut last_op_layer = u16::MAX;
    for m in &sim.moves {
        let layer = match m.op.and_then(|o| tp.ops.get(o as usize)) {
            Some(beamistry_plan::Op::Cut { color, .. }) => {
                let i = layers
                    .iter()
                    .position(|l| l.color == *color)
                    .unwrap_or_else(|| {
                        let name = names
                            .iter()
                            .find(|(c, _)| c == color)
                            .map(|(_, n)| n.clone())
                            .unwrap_or_else(|| {
                                format!("#{:02x}{:02x}{:02x}", color[0], color[1], color[2])
                            });
                        layers.push(LayerInfo {
                            color: *color,
                            name,
                            time: 0.0,
                            burn_mm: 0.0,
                        });
                        layers.len() - 1
                    });
                i as u16
            }
            // Travel and other lines go with the layer before them.
            _ => last_op_layer,
        };
        last_op_layer = layer;
        if let Some(l) = layers.get_mut(layer as usize) {
            l.time += m.t1 - m.t0;
            if m.kind == MoveKind::Burn {
                l.burn_mm += m.length();
            }
        }
        move_layer.push(layer);
    }
    // Images: op ranges to move ranges.
    let mut rasters = Vec::new();
    for span in &tp.rasters {
        let first = sim
            .moves
            .iter()
            .position(|m| m.op.is_some_and(|o| span.ops.contains(&(o as usize))));
        let last = sim
            .moves
            .iter()
            .rposition(|m| m.op.is_some_and(|o| span.ops.contains(&(o as usize))));
        if let (Some(a), Some(b)) = (first, last) {
            rasters.push((a..b + 1, span.shape));
        }
    }
    let mut bands: Vec<(f32, f32, u16)> = Vec::new();
    for (m, &l) in sim.moves.iter().zip(&move_layer) {
        if m.kind != MoveKind::Burn || l == u16::MAX {
            continue;
        }
        match bands.last_mut() {
            Some(b) if b.2 == l && m.t0 - b.1 < 2.0 => b.1 = m.t1,
            _ => bands.push((m.t0, m.t1, l)),
        }
    }
    let has_z = sim.moves.iter().any(|m| m.kind == MoveKind::Z);
    // The G-code is where the job really runs; the canvas shows it there
    // too (in Design the job isn't placed yet, so the two are the same).
    let _ = offset;
    let shift = [0.0, 0.0];
    Built {
        sim,
        move_layer,
        layers,
        rasters,
        bands,
        shift,
        has_z,
    }
}

// ---- colours ---------------------------------------------------------------

/// Blue → cyan → green → yellow → red, like a slicer's legend.
fn ramp(k: f32) -> Color32 {
    const STOPS: [(f32, [u8; 3]); 5] = [
        (0.0, [0x2b, 0x5c, 0xd6]),
        (0.25, [0x1f, 0xb8, 0xd8]),
        (0.5, [0x3c, 0xc8, 0x5a]),
        (0.75, [0xf2, 0xc1, 0x3d]),
        (1.0, [0xe8, 0x4d, 0x3d]),
    ];
    let k = k.clamp(0.0, 1.0);
    let i = STOPS.iter().position(|(s, _)| *s >= k).unwrap_or(4).max(1);
    let (a, b) = (STOPS[i - 1], STOPS[i]);
    let u = (k - a.0) / (b.0 - a.0);
    let m = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * u) as u8;
    Color32::from_rgb(m(a.1[0], b.1[0]), m(a.1[1], b.1[1]), m(a.1[2], b.1[2]))
}

/// Ramps snap to steps so long runs of moves draw as one line.
fn step(k: f32) -> f32 {
    (k * 24.0).round() / 24.0
}

fn kind_color(k: MoveKind) -> Color32 {
    match k {
        MoveKind::Burn => theme::accent(),
        MoveKind::Dark => Color32::from_rgb(0x7a, 0x8b, 0xa8),
        MoveKind::Travel => theme::travel(),
        MoveKind::Z => Color32::from_rgb(0xa8, 0x6b, 0xe8),
    }
}

const AIR_ON: Color32 = Color32::from_rgb(0x2b, 0xb8, 0xe8);
const AIR_OFF: Color32 = Color32::from_rgb(0xe8, 0x8a, 0x2b);

/// The (min, max) a ramp spans for the scheme.
fn range(b: &Built, s: Scheme) -> (f32, f32) {
    let t = &b.sim.totals;
    match s {
        Scheme::Power => t.power,
        Scheme::Speed => t.feed,
        Scheme::RealSpeed => (0.0, t.feed.1.max(t.peak_burn_speed)),
        Scheme::Time => (0.0, t.time),
        _ => (0.0, 1.0),
    }
}

fn color_of(b: &Built, s: Scheme, i: usize, m: &Move, (lo, hi): (f32, f32)) -> Color32 {
    let norm = |v: f32| {
        if hi - lo < 1e-6 {
            1.0
        } else {
            step((v - lo) / (hi - lo))
        }
    };
    match (s, m.kind) {
        (_, MoveKind::Travel) => theme::travel(),
        (Scheme::MoveType, k) => kind_color(k),
        (_, MoveKind::Dark) => kind_color(MoveKind::Dark),
        (Scheme::Layer, _) => b
            .layers
            .get(b.move_layer[i] as usize)
            .map_or(theme::accent(), |l| theme::on_bed(theme::color32(l.color))),
        (Scheme::Power, _) => ramp(norm(m.power)),
        (Scheme::Speed, _) => ramp(norm(m.feed)),
        (Scheme::RealSpeed, _) => ramp(norm(m.vc * 60.0)),
        (Scheme::Air, _) => {
            if m.air {
                AIR_ON
            } else {
                AIR_OFF
            }
        }
        (Scheme::Time, _) => ramp(norm(m.t0)),
    }
}

// ---- drawing on the bed ------------------------------------------------------

/// Draws the job up to the current moment (and faintly what's still to
/// come), and the head.
pub fn draw(app: &mut App, ctx: &egui::Context, p: &egui::Painter, r: Rect) {
    let built_now = built(app);
    if app.job_preview.task.is_some() {
        ctx.request_repaint_after(std::time::Duration::from_millis(80));
    }
    let Some(b) = built_now else {
        p.text(
            r.center(),
            Align2::CENTER_CENTER,
            tr("Preparing the preview…"),
            FontId::proportional(14.0),
            theme::muted(),
        );
        return;
    };
    let moves = &b.sim.moves;
    if moves.is_empty() {
        return;
    }
    advance(app, ctx, &b);
    let st = &app.job_preview;
    let (show_travel, show_dark, show_ghost) = (st.show_travel, st.show_dark, st.show_ghost);
    let hidden_kinds = st.hidden_kinds.clone();
    let hidden_layers = st.hidden_layers.clone();
    let t = st.t.min(b.sim.totals.time);
    let cur = b.sim.index_at(t);
    let view = app.view;
    let accel = b.sim.accel;
    let to_screen = |q: [f32; 2]| {
        view.to_screen(
            r,
            Point::new((q[0] + b.shift[0]) as f64, (q[1] + b.shift[1]) as f64),
        )
    };
    let rg = range(&b, st.scheme);
    let scheme = st.scheme;
    let shown = |i: usize, m: &Move| -> bool {
        let kind_ok = match m.kind {
            MoveKind::Travel => show_travel,
            MoveKind::Dark => show_dark,
            _ => true,
        } && !hidden_kinds.contains(&m.kind);
        kind_ok && !hidden_layers.contains(&b.move_layer[i])
    };

    // Images, in the Layer scheme: the burned picture, revealed as it goes.
    let mut in_image = vec![false; 0];
    if scheme == Scheme::Layer {
        in_image = vec![false; moves.len()];
        let mut live = HashSet::new();
        let mut done_ids = HashSet::new();
        for (range, id) in &b.rasters {
            if b.move_layer
                .get(range.start)
                .is_some_and(|l| hidden_layers.contains(l))
            {
                continue;
            }
            in_image[range.clone()].iter_mut().for_each(|v| *v = true);
            if cur < range.start || !done_ids.insert(*id) {
                continue;
            }
            let Some((tex, rect)) = crate::canvas::result_texture(app, ctx, *id, &mut live) else {
                continue;
            };
            let screen = Rect::from_two_pos(
                view.to_screen(r, Point::new(rect.x0, rect.y1)),
                view.to_screen(r, Point::new(rect.x1, rect.y0)),
            );
            let clip = if cur >= range.end {
                screen
            } else {
                let y = to_screen(moves[cur].to).y;
                Rect::from_min_max(
                    screen.min,
                    pos2(screen.max.x, y.clamp(screen.min.y, screen.max.y)),
                )
            };
            let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
            p.with_clip_rect(clip.intersect(p.clip_rect()))
                .image(tex, screen, uv, Color32::WHITE);
        }
        app.canvas.textures.1.retain(|k, _| live.contains(k));
    }

    // Lines, joined into runs of one colour and width; points closer than
    // a pixel are merged so huge jobs stay quick to draw.
    let mut run: Vec<Pos2> = Vec::new();
    let mut run_style = (Color32::TRANSPARENT, 0.0f32);
    let flush = |run: &mut Vec<Pos2>, style: (Color32, f32)| {
        if run.len() > 1 {
            p.add(Shape::line(
                std::mem::take(run),
                Stroke::new(style.1, style.0),
            ));
        }
        run.clear();
    };
    let width = |k: MoveKind| match k {
        MoveKind::Burn => 1.6,
        MoveKind::Dark => 0.8,
        _ => 0.7,
    };
    let emit = |a: Pos2,
                bpt: Pos2,
                style: (Color32, f32),
                run: &mut Vec<Pos2>,
                run_style: &mut (Color32, f32)| {
        let joined = run.last().is_some_and(|l| l.distance(a) < 0.75);
        if style != *run_style || !joined {
            flush(run, *run_style);
            *run_style = style;
            run.push(a);
        }
        // Points closer than a pixel: move the run's end instead of adding
        // one (its first point stays put).
        let near = run.last().is_some_and(|l| l.distance(bpt) < 0.75);
        if near && run.len() > 1 {
            if let Some(l) = run.last_mut() {
                *l = bpt;
            }
        } else {
            run.push(bpt);
        }
    };
    let clip = r.expand(4.0);
    for (i, m) in moves.iter().enumerate().take(cur) {
        if !shown(i, m) || in_image.get(i).copied().unwrap_or(false) {
            continue;
        }
        let (a, bp) = (to_screen(m.from), to_screen(m.to));
        if !clip.intersects(Rect::from_two_pos(a, bp)) {
            flush(&mut run, run_style);
            continue;
        }
        let mut c = color_of(&b, scheme, i, m, rg);
        if m.kind == MoveKind::Travel {
            c = c.gamma_multiply(0.6);
        }
        emit(a, bp, (c, width(m.kind)), &mut run, &mut run_style);
    }
    // The move under way, up to the head.
    let m = &moves[cur];
    let head = to_screen(m.at(t, accel));
    if shown(cur, m) && !in_image.get(cur).copied().unwrap_or(false) {
        let c = color_of(&b, scheme, cur, m, rg);
        emit(
            to_screen(m.from),
            head,
            (c, width(m.kind)),
            &mut run,
            &mut run_style,
        );
    }
    flush(&mut run, run_style);
    // What's still to come, faint.
    if show_ghost {
        for (i, m) in moves.iter().enumerate().skip(cur + 1) {
            if m.kind != MoveKind::Burn || !shown(i, m) || in_image.get(i).copied().unwrap_or(false)
            {
                continue;
            }
            let (a, bp) = (to_screen(m.from), to_screen(m.to));
            if !clip.intersects(Rect::from_two_pos(a, bp)) {
                continue;
            }
            let c = color_of(&b, scheme, i, m, rg).gamma_multiply(0.22);
            emit(a, bp, (c, 1.0), &mut run, &mut run_style);
        }
        flush(&mut run, run_style);
    }
    // The head: a ring; with the laser on, a glowing spot as bright as
    // the power.
    if app.job_preview.t < b.sim.totals.time {
        let on = m.kind == MoveKind::Burn;
        if on {
            let k = 0.35 + 0.65 * m.power;
            theme::glow(
                p,
                head,
                10.0 + 14.0 * k,
                theme::accent().gamma_multiply(0.55 * k),
            );
            p.circle_filled(head, 2.5, Color32::from_rgb(255, 240, 220));
        }
        p.circle_stroke(
            head,
            7.0,
            Stroke::new(1.5, if on { theme::accent() } else { theme::text() }),
        );
        p.line_segment(
            [head + vec2(-11.0, 0.0), head + vec2(-8.0, 0.0)],
            Stroke::new(1.0, theme::text()),
        );
        p.line_segment(
            [head + vec2(8.0, 0.0), head + vec2(11.0, 0.0)],
            Stroke::new(1.0, theme::text()),
        );
        p.line_segment(
            [head + vec2(0.0, -11.0), head + vec2(0.0, -8.0)],
            Stroke::new(1.0, theme::text()),
        );
        p.line_segment(
            [head + vec2(0.0, 8.0), head + vec2(0.0, 11.0)],
            Stroke::new(1.0, theme::text()),
        );
        if app.job_preview.follow && app.job_preview.playing && !r.shrink(60.0).contains(head) {
            app.view.pan += r.center() - head;
        }
    }
}

/// Moves time on while playing, or follows the real job.
fn advance(app: &mut App, ctx: &egui::Context, b: &Built) {
    let total = b.sim.totals.time;
    let now = Instant::now();
    // A running job: show where the printer is.
    if app.job_running && app.phase == Phase::Run {
        if let Some(pr) = app.status.progress {
            let byte = (pr.clamp(0.0, 1.0) * b.sim.text.len() as f64) as usize;
            let i = b.sim.index_at_byte(byte);
            app.job_preview.t = b.sim.moves.get(i).map_or(total, |m| m.t0);
            app.job_preview.playing = false;
        }
    }
    let st = &mut app.job_preview;
    if let Some(f) = st.fraction.take() {
        st.t = f.clamp(0.0, 1.0) * total;
    }
    if st.t > total {
        st.t = total;
    }
    if st.playing {
        let dt = st
            .last_frame
            .map_or(0.0, |l| (now - l).as_secs_f32().min(0.1));
        st.t = (st.t + dt * st.speed).min(total);
        if st.t >= total {
            st.playing = false;
        }
        ctx.request_repaint();
    }
    st.last_frame = Some(now);
}

// ---- overlays -----------------------------------------------------------------

#[derive(Clone, Copy)]
enum Glyph {
    Play,
    Pause,
    Start,
    End,
    Open,
    Closed,
}

/// The bundled font has no media symbols: these are drawn.
fn paint_glyph(p: &egui::Painter, c: Pos2, g: Glyph, size: f32, color: Color32) {
    let s = size / 2.0;
    let tri = |pts: Vec<Pos2>| p.add(Shape::convex_polygon(pts, color, Stroke::NONE));
    match g {
        Glyph::Play => {
            tri(vec![
                c + vec2(-s * 0.6, -s),
                c + vec2(s, 0.0),
                c + vec2(-s * 0.6, s),
            ]);
        }
        Glyph::Pause => {
            for dx in [-s * 0.45, s * 0.45] {
                p.rect_filled(
                    Rect::from_center_size(c + vec2(dx, 0.0), vec2(s * 0.5, s * 2.0)),
                    1.0,
                    color,
                );
            }
        }
        Glyph::Start | Glyph::End => {
            let d = if matches!(g, Glyph::End) { 1.0 } else { -1.0 };
            tri(vec![
                c + vec2(-s * 0.7 * d, -s * 0.8),
                c + vec2(s * 0.5 * d, 0.0),
                c + vec2(-s * 0.7 * d, s * 0.8),
            ]);
            p.rect_filled(
                Rect::from_center_size(c + vec2(s * 0.75 * d, 0.0), vec2(s * 0.35, s * 1.6)),
                1.0,
                color,
            );
        }
        Glyph::Open => {
            tri(vec![
                c + vec2(-s * 0.7, -s * 0.35),
                c + vec2(s * 0.7, -s * 0.35),
                c + vec2(0.0, s * 0.45),
            ]);
        }
        Glyph::Closed => {
            tri(vec![
                c + vec2(-s * 0.35, -s * 0.7),
                c + vec2(s * 0.45, 0.0),
                c + vec2(-s * 0.35, s * 0.7),
            ]);
        }
    }
}

/// A button with a drawn symbol.
fn glyph_button(ui: &mut Ui, g: Glyph, size: Vec2, tip: &str) -> egui::Response {
    let resp = ui
        .add(egui::Button::new("").min_size(size))
        .on_hover_text(tip);
    let color = if resp.hovered() {
        theme::text()
    } else {
        theme::text().gamma_multiply(0.85)
    };
    paint_glyph(ui.painter(), resp.rect.center(), g, 10.0, color);
    resp
}

fn card(ui: &mut Ui, rect: Rect, add: impl FnOnce(&mut Ui)) {
    ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
        egui::Frame::new()
            .fill(theme::panel().gamma_multiply(0.97))
            .stroke(Stroke::new(1.0, theme::border()))
            .corner_radius(10)
            .inner_margin(10)
            .shadow(egui::Shadow {
                offset: [0, 4],
                blur: 14,
                spread: 0,
                color: Color32::from_black_alpha(60),
            })
            .show(ui, |ui| {
                ui.set_width(rect.width() - 22.0);
                add(ui);
            });
    });
}

/// The legend, the head card, the G-code and the timeline over the bed.
pub fn overlays(app: &mut App, ui: &mut Ui, r: Rect) {
    let Some(b) = app.job_preview.built.clone() else {
        return;
    };
    if b.sim.moves.is_empty() {
        return;
    }
    keys(app, ui, &b);
    let placing = matches!(app.phase, Phase::Prepare | Phase::Run);
    // In Prepare and Run the bed is for placing: the head card shows once
    // something plays (or the job runs), the legend starts closed.
    let total = b.sim.totals.time;
    let st = &app.job_preview;
    let show_head = !placing || st.playing || app.job_running || st.t < total;
    let timeline_h = 58.0;
    // Legend, top left.
    let legend_w = 250.0f32.min(r.width() * 0.42);
    let legend = Rect::from_min_size(
        pos2(r.left() + 10.0, r.top() + 44.0),
        vec2(legend_w, (r.height() - 44.0 - timeline_h - 20.0).max(80.0)),
    );
    card(ui, legend, |ui| legend_ui(app, ui, &b));
    // Head and G-code, top right.
    let side_w = 236.0f32.min(r.width() * 0.4);
    if show_head && r.width() > legend_w + side_w + 160.0 {
        let side = Rect::from_min_size(
            pos2(r.right() - 10.0 - side_w, r.top() + 44.0),
            vec2(side_w, (r.height() - 44.0 - timeline_h - 20.0).max(80.0)),
        );
        card(ui, side, |ui| {
            egui::ScrollArea::vertical()
                .id_salt("preview-head-scroll")
                .max_height(side.height() - 24.0)
                .auto_shrink([false, true])
                .show(ui, |ui| head_ui(app, ui, &b));
        });
    }
    // Timeline, bottom.
    let bar = Rect::from_min_max(
        pos2(r.left() + 10.0, r.bottom() - timeline_h - 8.0),
        pos2(r.right() - 10.0, r.bottom() - 8.0),
    );
    card(ui, bar, |ui| timeline_ui(app, ui, &b));
}

fn keys(app: &mut App, ui: &Ui, b: &Built) {
    if ui.ctx().egui_wants_keyboard_input() {
        return;
    }
    let total = b.sim.totals.time;
    let (space, left, right, shift, home, end) = ui.input(|i| {
        (
            i.key_pressed(egui::Key::Space),
            i.key_pressed(egui::Key::ArrowLeft),
            i.key_pressed(egui::Key::ArrowRight),
            i.modifiers.shift,
            i.key_pressed(egui::Key::Home),
            i.key_pressed(egui::Key::End),
        )
    });
    let st = &mut app.job_preview;
    if space {
        toggle_play(st, total);
    }
    if left || right {
        st.playing = false;
        let t = st.t.min(total);
        st.t = if shift {
            (t + if right { 5.0 } else { -5.0 }).clamp(0.0, total)
        } else {
            step_move(b, t, if right { 1 } else { -1 })
        };
    }
    if home {
        st.t = 0.0;
        st.playing = false;
    }
    if end {
        st.t = total;
        st.playing = false;
    }
}

fn toggle_play(st: &mut State, total: f32) {
    if st.t >= total {
        st.t = 0.0;
    }
    st.playing = !st.playing;
    st.last_frame = None;
}

/// The end of the next (or start of the previous) move.
fn step_move(b: &Built, t: f32, dir: i32) -> f32 {
    let moves = &b.sim.moves;
    let i = b.sim.index_at(t);
    if dir > 0 {
        let m = &moves[i];
        if t < m.t1 - 1e-4 {
            m.t1
        } else {
            moves.get(i + 1).map_or(m.t1, |n| n.t1)
        }
    } else {
        let m = &moves[i];
        if t > m.t0 + 1e-4 {
            m.t0
        } else {
            i.checked_sub(1).map_or(0.0, |p| moves[p].t0)
        }
    }
}

pub fn clock(secs: f32) -> String {
    let s = secs.max(0.0);
    if s >= 3600.0 {
        format!(
            "{}:{:02}:{:02}",
            (s / 3600.0) as u32,
            ((s % 3600.0) / 60.0) as u32,
            (s % 60.0) as u32
        )
    } else {
        format!("{}:{:04.1}", (s / 60.0) as u32, s % 60.0)
    }
}

fn swatch(ui: &mut Ui, c: Color32) {
    let (r, _) = ui.allocate_exact_size(vec2(12.0, 12.0), Sense::hover());
    ui.painter().rect_filled(r.shrink(1.0), 3.0, c);
}

/// A row: swatch, name, time, and a bar for its share. Click hides it.
fn share_row(ui: &mut Ui, c: Color32, name: &str, time: f32, share: f32, hidden: bool) -> bool {
    let resp = ui
        .horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            swatch(ui, if hidden { c.gamma_multiply(0.25) } else { c });
            let w = ui.available_width();
            let name_w = (w - 96.0).max(40.0);
            let text = RichText::new(name).size(12.0).color(if hidden {
                theme::muted()
            } else {
                theme::text()
            });
            ui.allocate_ui_with_layout(
                vec2(name_w, 16.0),
                egui::Layout::left_to_right(egui::Align::Center),
                |ui| {
                    ui.set_width(name_w);
                    ui.add(egui::Label::new(text).truncate());
                },
            );
            ui.label(
                RichText::new(crate::panels::format_duration(time as f64))
                    .size(11.5)
                    .color(theme::muted()),
            );
            let (bar, _) = ui.allocate_exact_size(vec2(32.0, 6.0), Sense::hover());
            ui.painter().rect_filled(bar, 3.0, theme::border());
            let fill = Rect::from_min_size(
                bar.min,
                vec2(bar.width() * share.clamp(0.0, 1.0), bar.height()),
            );
            ui.painter()
                .rect_filled(fill, 3.0, if hidden { theme::muted() } else { c });
        })
        .response
        .interact(Sense::click())
        .on_hover_text(tr("Click to hide or show"));
    resp.clicked()
}

fn legend_ui(app: &mut App, ui: &mut Ui, b: &Built) {
    let placing = matches!(app.phase, Phase::Prepare | Phase::Run);
    let st = &mut app.job_preview;
    let open = if placing {
        st.legend_open_placing
    } else {
        st.legend_open
    };
    ui.horizontal(|ui| {
        let resp = ui
            .add(
                egui::Button::new(RichText::new(format!("     {}", tr("Preview"))).strong())
                    .frame(false),
            )
            .on_hover_text(tr("Colours, what they mean, and what to show"));
        paint_glyph(
            ui.painter(),
            pos2(resp.rect.left() + 9.0, resp.rect.center().y),
            if open { Glyph::Open } else { Glyph::Closed },
            10.0,
            theme::text(),
        );
        if resp.clicked() {
            if placing {
                st.legend_open_placing = !open;
            } else {
                st.legend_open = !open;
            }
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(
                RichText::new(clock(b.sim.totals.time))
                    .monospace()
                    .color(theme::muted()),
            );
        });
    });
    if !open {
        return;
    }
    ui.add_space(4.0);
    egui::ComboBox::from_id_salt("preview-scheme")
        .width(ui.available_width())
        .selected_text(tr(st.scheme.label()))
        .show_ui(ui, |ui| {
            for s in Scheme::ALL {
                ui.selectable_value(&mut st.scheme, s, tr(s.label()))
                    .on_hover_text(tr(s.help()));
            }
        });
    ui.add(
        egui::Label::new(
            RichText::new(tr(st.scheme.help()))
                .size(11.5)
                .color(theme::muted()),
        )
        .wrap(),
    );
    ui.add_space(6.0);
    egui::ScrollArea::vertical()
        .max_height((ui.available_height() - 4.0).max(60.0))
        .auto_shrink([false, true])
        .show(ui, |ui| {
            let total = b.sim.totals.time.max(1e-6);
            let tot = &b.sim.totals;
            match st.scheme {
                Scheme::Layer => {
                    for (i, l) in b.layers.iter().enumerate() {
                        let i = i as u16;
                        let hidden = st.hidden_layers.contains(&i);
                        let c = theme::on_bed(theme::color32(l.color));
                        if share_row(ui, c, &l.name, l.time, l.time / total, hidden)
                            && !st.hidden_layers.remove(&i)
                        {
                            st.hidden_layers.insert(i);
                        }
                    }
                }
                Scheme::MoveType | Scheme::Air => {
                    let rows: Vec<(MoveKind, f32)> = vec![
                        (MoveKind::Burn, tot.burn_time),
                        (MoveKind::Dark, tot.dark_time),
                        (MoveKind::Travel, tot.travel_time),
                        (MoveKind::Z, tot.z_time),
                    ];
                    if st.scheme == Scheme::Air {
                        let on: f32 = b
                            .sim
                            .moves
                            .iter()
                            .filter(|m| m.air)
                            .map(|m| m.t1 - m.t0)
                            .sum();
                        share_row(ui, AIR_ON, tr("Air on"), on, on / total, false);
                        share_row(
                            ui,
                            AIR_OFF,
                            tr("Air off"),
                            total - on,
                            (total - on) / total,
                            false,
                        );
                    } else {
                        for (k, time) in rows {
                            if time <= 0.0 && k == MoveKind::Z {
                                continue;
                            }
                            let hidden = st.hidden_kinds.contains(&k);
                            if share_row(
                                ui,
                                kind_color(k),
                                tr(k.label()),
                                time,
                                time / total,
                                hidden,
                            ) && !st.hidden_kinds.remove(&k)
                            {
                                st.hidden_kinds.insert(k);
                            }
                        }
                    }
                }
                s => {
                    // A colour ramp with its values.
                    let (lo, hi) = range(b, s);
                    let fmt = |v: f32| match s {
                        Scheme::Power => format!("{:.0} %", v * 100.0),
                        Scheme::Time => clock(v),
                        _ => format!("{v:.0} mm/min"),
                    };
                    let (bar, _) =
                        ui.allocate_exact_size(vec2(ui.available_width(), 12.0), Sense::hover());
                    let n = 48;
                    for k in 0..n {
                        let x0 = bar.left() + bar.width() * k as f32 / n as f32;
                        let x1 = bar.left() + bar.width() * (k + 1) as f32 / n as f32 + 0.5;
                        ui.painter().rect_filled(
                            Rect::from_min_max(pos2(x0, bar.top()), pos2(x1, bar.bottom())),
                            0.0,
                            ramp(k as f32 / (n - 1) as f32),
                        );
                    }
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(fmt(lo)).size(11.5));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(RichText::new(fmt(hi)).size(11.5));
                        });
                    });
                    if s == Scheme::RealSpeed && tot.burn_time > 0.0 {
                        // How much of the burning happens below the set
                        // speed: there the laser gives more energy per mm.
                        let slow: f32 = b
                            .sim
                            .moves
                            .iter()
                            .filter(|m| m.kind == MoveKind::Burn && m.vc * 60.0 < m.feed * 0.95)
                            .map(|m| m.t1 - m.t0)
                            .sum();
                        ui.add(
                            egui::Label::new(
                                RichText::new(tf(
                                    "Below the set speed for {} of the laser-on time (corners, short moves): burns darker there unless the firmware scales power with speed.",
                                    &[&format!("{:.0} %", slow / tot.burn_time * 100.0)],
                                ))
                                .size(11.5)
                                .color(theme::muted()),
                            )
                            .wrap(),
                        );
                    }
                }
            }
            ui.add_space(8.0);
            theme::section_label(ui, tr("Show"));
            ui.checkbox(&mut st.show_travel, tr("Travel moves"));
            ui.checkbox(&mut st.show_dark, tr("Laser-off moves (overscan)"));
            ui.checkbox(&mut st.show_ghost, tr("What's still to come, faint"));
            ui.checkbox(&mut st.follow, tr("Follow the head while playing"));
            ui.add_space(8.0);
            theme::section_label(ui, tr("Job"));
            egui::Grid::new("preview-stats")
                .num_columns(2)
                .spacing(vec2(10.0, 3.0))
                .show(ui, |ui| {
                    let d = |v: f32| crate::panels::format_duration(v as f64);
                    let rows = [
                        (tr("Total time"), d(tot.time)),
                        (
                            tr("Laser on"),
                            format!("{} · {:.0} mm", d(tot.burn_time), tot.burn_mm),
                        ),
                        (
                            tr("Travel"),
                            format!("{} · {:.0} mm", d(tot.travel_time), tot.travel_mm),
                        ),
                        (tr("Laser switches on"), tot.laser_switches.to_string()),
                        (tr("Moves"), b.sim.moves.len().to_string()),
                        (tr("G-code lines"), b.sim.line_count().to_string()),
                    ];
                    for (k, v) in rows {
                        ui.label(RichText::new(k).size(12.0).color(theme::muted()));
                        ui.label(RichText::new(v).size(12.0));
                        ui.end_row();
                    }
                });
        });
}

fn head_ui(app: &mut App, ui: &mut Ui, b: &Built) {
    let st = &app.job_preview;
    let t = st.t.min(b.sim.totals.time);
    let i = b.sim.index_at(t);
    let m = b.sim.moves[i];
    let pos = m.at(t, b.sim.accel);
    ui.horizontal(|ui| {
        ui.label(RichText::new(tr("Head")).strong());
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(
                RichText::new(format!("{} / {}", clock(t), clock(b.sim.totals.time)))
                    .monospace()
                    .size(11.5)
                    .color(theme::muted()),
            );
        });
    });
    ui.add_space(4.0);
    let on = m.kind == MoveKind::Burn && t < b.sim.totals.time;
    // Laser: a big, clear state with the power bar.
    egui::Frame::new()
        .fill(if on {
            theme::accent().gamma_multiply(0.15)
        } else {
            theme::surface()
        })
        .corner_radius(6)
        .inner_margin(8)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let (dot, _) = ui.allocate_exact_size(vec2(10.0, 10.0), Sense::hover());
                ui.painter().circle_filled(
                    dot.center(),
                    4.5,
                    if on { theme::accent() } else { theme::muted() },
                );
                ui.label(RichText::new(if on { tr("Laser on") } else { tr("Laser off") }).strong());
                if on {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(
                            RichText::new(format!("{:.0} %", m.power * 100.0))
                                .strong()
                                .color(theme::accent()),
                        );
                    });
                }
            });
            let (bar, _) = ui.allocate_exact_size(vec2(ui.available_width(), 6.0), Sense::hover());
            ui.painter().rect_filled(bar, 3.0, theme::border());
            if on {
                let fill = Rect::from_min_size(bar.min, vec2(bar.width() * m.power, bar.height()));
                ui.painter().rect_filled(fill, 3.0, theme::accent());
            }
            if on {
                let s = m.power as f64 * app.settings.profile().s_max;
                ui.label(
                    RichText::new(tf(
                        "PWM: S{} of {}",
                        &[
                            &format!("{s:.0}"),
                            &format!("{:.0}", app.settings.profile().s_max),
                        ],
                    ))
                    .size(11.5)
                    .color(theme::muted()),
                );
            }
        });
    ui.add_space(6.0);
    let speed = if t < b.sim.totals.time {
        m.speed_at(t, b.sim.accel) * 60.0
    } else {
        0.0
    };
    // Name and value side by side; long names are shortened, never the
    // value pushed out of the card.
    ui.scope(|ui| {
        let row = |ui: &mut Ui, k: &str, v: RichText| {
            kv(ui, k, v.size(12.0));
        };
        let shown = [pos[0] + b.shift[0], pos[1] + b.shift[1]];
        row(
            ui,
            "X",
            RichText::new(format!("{:.2}", shown[0])).monospace(),
        );
        row(
            ui,
            "Y",
            RichText::new(format!("{:.2}", shown[1])).monospace(),
        );
        if b.has_z {
            row(ui, "Z", RichText::new(format!("{:.2}", m.z)).monospace());
        }
        row(ui, tr("Speed"), RichText::new(format!("{speed:.0} mm/min")));
        row(
            ui,
            tr("Set to"),
            RichText::new(format!("{:.0} mm/min", m.feed)),
        );
        row(ui, tr("Move"), RichText::new(tr(m.kind.label())));
        if let Some(l) = b.layers.get(b.move_layer[i] as usize) {
            row(
                ui,
                tr("Layer"),
                RichText::new(&l.name).color(theme::on_bed(theme::color32(l.color))),
            );
        }
        row(
            ui,
            tr("Air assist"),
            if m.air {
                RichText::new(tr("On")).color(AIR_ON)
            } else {
                RichText::new(tr("Off")).color(theme::muted())
            },
        );
        if let Some(levels) = b.sim.states.get(m.state as usize) {
            for (name, level) in b.sim.device_names.iter().zip(levels) {
                let v = if *level > 0.0 {
                    format!("{:.0} %", level * 100.0)
                } else {
                    tr("Off").to_string()
                };
                kv(ui, name, RichText::new(v).size(12.0));
            }
        }
    });
    ui.add_space(8.0);
    let st = &mut app.job_preview;
    ui.horizontal(|ui| {
        ui.label(RichText::new(tr("G-code")).strong());
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let label = if st.show_gcode {
                tr("Hide")
            } else {
                tr("Show")
            };
            if ui.small_button(label).clicked() {
                st.show_gcode = !st.show_gcode;
            }
        });
    });
    if st.show_gcode {
        gcode_lines(st, ui, b, m.line as usize);
    } else {
        ui.label(
            RichText::new(tf(
                "Line {}: {}",
                &[&(m.line + 1), &b.sim.line(m.line as usize)],
            ))
            .monospace()
            .size(11.0)
            .color(theme::muted()),
        );
    }
}

/// A name on the left (shortened if long) and its value.
fn kv(ui: &mut Ui, k: &str, v: RichText) {
    ui.horizontal(|ui| {
        let w = ui.available_width();
        let key_w = (w * 0.4).min(110.0);
        ui.allocate_ui_with_layout(
            vec2(key_w, 16.0),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                ui.set_width(key_w);
                ui.add(
                    egui::Label::new(RichText::new(k).size(12.0).color(theme::muted())).truncate(),
                )
                .on_hover_text(k);
            },
        );
        ui.add(egui::Label::new(v).truncate());
    });
}

/// The lines around the current one; click a line to go there.
fn gcode_lines(st: &mut State, ui: &mut Ui, b: &Built, cur: usize) {
    let row_h = 14.0 + ui.spacing().item_spacing.y;
    let rows = ((ui.available_height() - 16.0) / row_h)
        .floor()
        .clamp(3.0, 21.0) as usize;
    let first = cur.saturating_sub(rows / 2);
    let last = (first + rows).min(b.sim.line_count());
    egui::Frame::new()
        .fill(theme::bg())
        .corner_radius(6)
        .inner_margin(6)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            for n in first..last {
                let here = n == cur;
                let text = RichText::new(format!("{:>6}  {}", n + 1, b.sim.line(n)))
                    .monospace()
                    .size(11.0)
                    .color(if here { theme::text() } else { theme::muted() });
                // The highlight goes under the text.
                let under = ui.painter().add(Shape::Noop);
                let resp = ui.add(egui::Label::new(text).truncate().sense(Sense::click()));
                if here {
                    let bg = resp.rect.expand2(vec2(4.0, 1.0));
                    let fill = theme::accent().gamma_multiply(0.22);
                    ui.painter().set(under, Shape::rect_filled(bg, 3.0, fill));
                }
                if resp.clicked() {
                    let i = b.sim.moves.partition_point(|m| (m.line as usize) < n);
                    if let Some(m) = b.sim.moves.get(i) {
                        st.t = m.t1;
                        st.playing = false;
                    }
                }
            }
        });
}

fn timeline_ui(app: &mut App, ui: &mut Ui, b: &Built) {
    let total = b.sim.totals.time;
    let running = app.job_running && app.phase == Phase::Run;
    let st = &mut app.job_preview;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        ui.add_enabled_ui(!running, |ui| {
            let small = vec2(28.0, 26.0);
            if glyph_button(ui, Glyph::Start, small, tr("Start (Home)")).clicked() {
                st.t = 0.0;
                st.playing = false;
            }
            let (play, tip) = if st.playing {
                (Glyph::Pause, tr("Pause (Space)"))
            } else {
                (Glyph::Play, tr("Play (Space)"))
            };
            if glyph_button(ui, play, vec2(38.0, 26.0), tip).clicked() {
                toggle_play(st, total);
            }
            if glyph_button(ui, Glyph::End, small, tr("End (End)")).clicked() {
                st.t = total;
                st.playing = false;
            }
            egui::ComboBox::from_id_salt("preview-speed")
                .width(64.0)
                .selected_text(format!("{}×", st.speed))
                .show_ui(ui, |ui| {
                    for s in SPEEDS {
                        ui.selectable_value(&mut st.speed, s, format!("{s}×"));
                    }
                })
                .response
                .on_hover_text(tr(
                    "Playback speed: 10× plays ten seconds of the job each second",
                ));
        });
        let time_w = 120.0;
        let w = (ui.available_width() - time_w - 6.0).max(60.0);
        let (track, resp) = ui.allocate_exact_size(vec2(w, 26.0), Sense::click_and_drag());
        let p = ui.painter_at(track.expand(6.0));
        let lane = Rect::from_min_max(
            pos2(track.left(), track.center().y - 4.0),
            pos2(track.right(), track.center().y + 4.0),
        );
        p.rect_filled(lane, 4.0, theme::surface());
        let x_of = |t: f32| lane.left() + lane.width() * (t / total.max(1e-6)).clamp(0.0, 1.0);
        // Layer bands along it.
        for (t0, t1, l) in &b.bands {
            if let Some(layer) = b.layers.get(*l as usize) {
                let c = theme::on_bed(theme::color32(layer.color));
                let rr = Rect::from_min_max(
                    pos2(x_of(*t0), lane.top()),
                    pos2(x_of(*t1).max(x_of(*t0) + 1.0), lane.bottom()),
                );
                p.rect_filled(rr, 0.0, c.gamma_multiply(0.75));
            }
        }
        // Done so far, darker.
        let tnow = st.t.min(total);
        let done = Rect::from_min_max(lane.min, pos2(x_of(tnow), lane.bottom()));
        p.rect_filled(done, 4.0, Color32::from_black_alpha(70));
        // Events: small ticks above.
        let mut hover_event = None;
        for e in &b.sim.events {
            let x = x_of(e.t);
            let tick = Rect::from_center_size(pos2(x, lane.top() - 5.0), vec2(2.0, 6.0));
            p.rect_filled(tick, 1.0, theme::text().gamma_multiply(0.6));
            if resp.hover_pos().is_some_and(|h| (h.x - x).abs() < 4.0) {
                hover_event = Some(e);
            }
        }
        // The handle.
        let hx = x_of(tnow);
        p.circle_filled(pos2(hx, lane.center().y), 7.0, theme::accent());
        p.circle_stroke(
            pos2(hx, lane.center().y),
            7.0,
            Stroke::new(2.0, theme::panel()),
        );
        if !running && (resp.dragged() || resp.clicked()) {
            if let Some(pt) = resp.interact_pointer_pos() {
                st.t = ((pt.x - lane.left()) / lane.width()).clamp(0.0, 1.0) * total;
                st.playing = false;
            }
        }
        let resp = match hover_event {
            Some(e) => resp.on_hover_text(format!("{} · {}", clock(e.t), tr_event(&e.text))),
            None => {
                if let Some(h) = resp.hover_pos() {
                    let th = ((h.x - lane.left()) / lane.width()).clamp(0.0, 1.0) * total;
                    resp.on_hover_text(clock(th))
                } else {
                    resp
                }
            }
        };
        let _ = resp;
        ui.label(
            RichText::new(format!("{} / {}", clock(tnow), clock(total)))
                .monospace()
                .size(12.0),
        );
    });
}

/// Event texts from the simulator, in the interface language where known.
fn tr_event(text: &str) -> String {
    match text {
        "Air assist on" => tr("Air assist on").to_string(),
        "Air assist off" => tr("Air assist off").to_string(),
        "Job end" => tr("Job end").to_string(),
        "Job start: tool, focus, air assist" => {
            tr("Job start: tool, focus, air assist").to_string()
        }
        _ => text.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ramp_ends_and_steps() {
        assert_eq!(ramp(0.0), Color32::from_rgb(0x2b, 0x5c, 0xd6));
        assert_eq!(ramp(1.0), Color32::from_rgb(0xe8, 0x4d, 0x3d));
        assert_eq!(step(0.51), step(0.5));
    }

    #[test]
    fn clock_formats() {
        assert_eq!(clock(5.25), "0:05.2");
        assert_eq!(clock(125.0), "2:05.0");
        assert_eq!(clock(3725.0), "1:02:05");
    }
}
