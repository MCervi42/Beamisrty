// SPDX-License-Identifier: AGPL-3.0-or-later
//! Runs G-code the way the machine will, for the job preview: every move
//! with where it goes, whether the laser is on and at what power, how fast
//! the head really moves (acceleration and corners, like Klipper's
//! planner), and what air assist, fans and other devices are doing.
//!
//! It reads the G-code Beamistry writes for GRBL and Klipper, and ordinary
//! G-code: G0/G1 with X Y Z F S, G90/G91, M3/M4/M5, M7/M8/M9, M106/M107,
//! SET_FAN_SPEED, SET_PIN, SET_LED, and the job's start and end macros.

use beamistry_core::devices::{Device, DeviceControl, DeviceKind};

use crate::{Dialect, GcodeOptions};

/// What a move does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MoveKind {
    /// A fast move with the laser off (G0).
    Travel,
    /// A move with the laser on.
    Burn,
    /// A working move with the laser off or at zero power (overscan, gaps).
    Dark,
    /// Z only (focus).
    Z,
}

impl MoveKind {
    pub const ALL: [Self; 4] = [Self::Burn, Self::Dark, Self::Travel, Self::Z];

    pub fn label(self) -> &'static str {
        match self {
            Self::Travel => "Travel",
            Self::Burn => "Laser on",
            Self::Dark => "Laser off (overscan, gaps)",
            Self::Z => "Focus moves (Z)",
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Move {
    pub from: [f32; 2],
    pub to: [f32; 2],
    pub z: f32,
    pub kind: MoveKind,
    /// Laser power, 0–1 of the machine's maximum.
    pub power: f32,
    /// Commanded speed, mm/min.
    pub feed: f32,
    /// Start and end time, s.
    pub t0: f32,
    pub t1: f32,
    /// Speed at the start, the fastest reached, and at the end, mm/s.
    pub v0: f32,
    pub vc: f32,
    pub v1: f32,
    /// The G-code line (0-based).
    pub line: u32,
    /// The design's op this move comes from, if known.
    pub op: Option<u32>,
    pub air: bool,
    /// Index into [`Sim::states`]: device levels during this move.
    pub state: u32,
}

impl Move {
    pub fn length(&self) -> f32 {
        let (dx, dy) = (self.to[0] - self.from[0], self.to[1] - self.from[1]);
        (dx * dx + dy * dy).sqrt()
    }

    /// How far along the move the head is at time `t`, 0–1, following its
    /// speed profile (speeding up, cruising, slowing down).
    pub fn fraction_at(&self, t: f32, accel: f32) -> f32 {
        let len = self.length();
        let dt = (t - self.t0).clamp(0.0, (self.t1 - self.t0).max(0.0));
        if len <= 1e-6 || self.t1 <= self.t0 {
            return if t >= self.t1 {
                1.0
            } else {
                dt / (self.t1 - self.t0).max(1e-6)
            };
        }
        let a = accel.max(1.0);
        let t_acc = ((self.vc - self.v0) / a).max(0.0);
        let t_dec = ((self.vc - self.v1) / a).max(0.0);
        let t_cruise = (self.t1 - self.t0 - t_acc - t_dec).max(0.0);
        let d = if dt <= t_acc {
            self.v0 * dt + 0.5 * a * dt * dt
        } else if dt <= t_acc + t_cruise {
            let d_acc = self.v0 * t_acc + 0.5 * a * t_acc * t_acc;
            d_acc + self.vc * (dt - t_acc)
        } else {
            let d_acc = self.v0 * t_acc + 0.5 * a * t_acc * t_acc;
            let d_cruise = self.vc * t_cruise;
            let u = dt - t_acc - t_cruise;
            d_acc + d_cruise + self.vc * u - 0.5 * a * u * u
        };
        (d / len).clamp(0.0, 1.0)
    }

    /// The head's speed at time `t`, mm/s.
    pub fn speed_at(&self, t: f32, accel: f32) -> f32 {
        let a = accel.max(1.0);
        let dt = (t - self.t0).max(0.0);
        let t_acc = ((self.vc - self.v0) / a).max(0.0);
        let t_dec = ((self.vc - self.v1) / a).max(0.0);
        let left = (self.t1 - t).max(0.0);
        if dt < t_acc {
            self.v0 + a * dt
        } else if left < t_dec {
            self.v1 + a * left
        } else {
            self.vc
        }
    }

    pub fn at(&self, t: f32, accel: f32) -> [f32; 2] {
        let k = self.fraction_at(t, accel);
        [
            self.from[0] + (self.to[0] - self.from[0]) * k,
            self.from[1] + (self.to[1] - self.from[1]) * k,
        ]
    }
}

/// Something that changed at a moment: a device, air assist, a macro.
#[derive(Debug, Clone)]
pub struct Event {
    pub t: f32,
    pub line: u32,
    pub text: String,
}

/// How the machine moves, for timing.
#[derive(Debug, Clone)]
pub struct SimConfig {
    pub dialect: Dialect,
    pub s_max: f64,
    /// mm/s².
    pub accel: f64,
    /// Speed through a right-angle corner, mm/s (Klipper's
    /// `square_corner_velocity`).
    pub corner_speed: f64,
    pub travel_feed: f64,
    pub air_on: Vec<String>,
    pub air_off: Vec<String>,
    /// The start macro switches air assist on (Klipper with an air pin).
    pub start_air: bool,
    pub devices: Vec<Device>,
    pub laser_offset: [f64; 2],
}

impl SimConfig {
    pub fn new(opts: &GcodeOptions, accel: f64, start_air: bool) -> Self {
        Self {
            dialect: opts.dialect,
            s_max: opts.s_max.max(1.0),
            accel: accel.max(10.0),
            corner_speed: 5.0,
            travel_feed: opts.travel_speed_mm_min,
            air_on: opts.air_on.iter().map(|l| clean(l).to_string()).collect(),
            air_off: opts.air_off.iter().map(|l| clean(l).to_string()).collect(),
            start_air,
            // Air assist has its own row.
            devices: opts
                .devices
                .iter()
                .filter(|d| d.kind != DeviceKind::AirAssist)
                .cloned()
                .collect(),
            laser_offset: opts.laser_offset,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct Totals {
    pub time: f32,
    pub burn_time: f32,
    pub dark_time: f32,
    pub travel_time: f32,
    pub z_time: f32,
    pub burn_mm: f32,
    pub dark_mm: f32,
    pub travel_mm: f32,
    /// Lowest and highest laser power used, 0–1.
    pub power: (f32, f32),
    /// Lowest and highest working speed, mm/min.
    pub feed: (f32, f32),
    /// Highest speed actually reached while burning, mm/min.
    pub peak_burn_speed: f32,
    /// Times the laser switches on.
    pub laser_switches: u32,
}

#[derive(Debug, Clone, Default)]
pub struct Sim {
    pub moves: Vec<Move>,
    /// Device names, then their levels (0–1) for each change.
    pub device_names: Vec<String>,
    pub states: Vec<Vec<f32>>,
    pub events: Vec<Event>,
    pub totals: Totals,
    pub accel: f32,
    /// The G-code and where each line starts.
    pub text: String,
    line_starts: Vec<u32>,
}

impl Sim {
    pub fn line_count(&self) -> usize {
        self.line_starts.len()
    }

    pub fn line(&self, i: usize) -> &str {
        let Some(&s) = self.line_starts.get(i) else {
            return "";
        };
        let e = self
            .line_starts
            .get(i + 1)
            .map_or(self.text.len(), |&e| e as usize);
        self.text[s as usize..e].trim_end_matches(['\n', '\r'])
    }

    /// The move running at time `t` (the last one if past the end).
    pub fn index_at(&self, t: f32) -> usize {
        self.moves
            .partition_point(|m| m.t1 < t)
            .min(self.moves.len().saturating_sub(1))
    }

    /// The first move on or after a G-code byte offset (job progress
    /// reported by the printer).
    pub fn index_at_byte(&self, byte: usize) -> usize {
        let line = self
            .line_starts
            .partition_point(|&s| (s as usize) <= byte)
            .saturating_sub(1) as u32;
        self.moves
            .partition_point(|m| m.line < line)
            .min(self.moves.len().saturating_sub(1))
    }

    /// Where the head is at time `t`.
    pub fn head_at(&self, t: f32) -> Option<([f32; 2], &Move)> {
        let m = self.moves.get(self.index_at(t))?;
        Some((m.at(t, self.accel), m))
    }
}

/// The part of a line before its comment, trimmed.
fn clean(line: &str) -> &str {
    line.split(';').next().unwrap_or("").trim()
}

/// A word's number: `X12.5` → 12.5.
fn word(words: &[&str], letter: char) -> Option<f64> {
    words.iter().find_map(|w| {
        let mut c = w.chars();
        let first = c.next()?;
        if first.eq_ignore_ascii_case(&letter) {
            c.as_str().parse().ok()
        } else {
            None
        }
    })
}

/// `KEY=value` from an extended (Klipper) command.
fn param<'a>(words: &[&'a str], key: &str) -> Option<&'a str> {
    words.iter().find_map(|w| {
        let (k, v) = w.split_once('=')?;
        k.eq_ignore_ascii_case(key).then_some(v)
    })
}

/// The level a line sets a device to, if it's that device's command.
fn device_level(d: &Device, code: &str, words: &[&str]) -> Option<f64> {
    let cmd = words.first()?.to_ascii_uppercase();
    match &d.control {
        DeviceControl::KlipperFan { name } => (cmd == "SET_FAN_SPEED"
            && param(words, "FAN").is_some_and(|f| f.eq_ignore_ascii_case(name)))
        .then(|| param(words, "SPEED").and_then(|v| v.parse().ok()))
        .flatten(),
        DeviceControl::KlipperPartFan => match cmd.as_str() {
            "M106" => Some(word(words, 'S').unwrap_or(255.0) / 255.0),
            "M107" => Some(0.0),
            _ => None,
        },
        DeviceControl::KlipperPin { name, .. } => (cmd == "SET_PIN"
            && param(words, "PIN").is_some_and(|p| p.eq_ignore_ascii_case(name)))
        .then(|| param(words, "VALUE").and_then(|v| v.parse().ok()))
        .flatten(),
        DeviceControl::KlipperLed { name } => (cmd == "SET_LED"
            && param(words, "LED").is_some_and(|p| p.eq_ignore_ascii_case(name)))
        .then(|| {
            ["RED", "GREEN", "BLUE", "WHITE"]
                .iter()
                .filter_map(|k| param(words, k).and_then(|v| v.parse::<f64>().ok()))
                .fold(0.0, f64::max)
        }),
        DeviceControl::GrblCoolant { mist } => match cmd.as_str() {
            "M7" if *mist => Some(1.0),
            "M8" if !*mist => Some(1.0),
            "M9" => Some(0.0),
            _ => None,
        },
        DeviceControl::Gcode { .. } => {
            if code.eq_ignore_ascii_case(clean(&d.command(0.0))) {
                Some(0.0)
            } else {
                // The "on" command with its level filled in: compare the
                // command word, and take the first number as the level.
                let on = d.command(1.0);
                let on_cmd = clean(&on).split_whitespace().next()?.to_ascii_uppercase();
                (on_cmd == cmd).then_some(1.0)
            }
        }
    }
}

/// Runs the G-code. `op_lines` (from [`crate::write_mapped`]) ties moves
/// back to the design's ops.
pub fn simulate(gcode: &str, cfg: &SimConfig, op_lines: Option<&[u32]>) -> Sim {
    let mut sim = Sim {
        text: gcode.to_string(),
        accel: cfg.accel as f32,
        device_names: cfg.devices.iter().map(|d| d.name.clone()).collect(),
        ..Default::default()
    };
    let mut start = 0u32;
    for l in gcode.split_inclusive('\n') {
        sim.line_starts.push(start);
        start += l.len() as u32;
    }
    let mut levels = vec![0.0f32; cfg.devices.len()];
    sim.states.push(levels.clone());

    let (mut x, mut y, mut z) = (0.0f64, 0.0f64, 0.0f64);
    let mut absolute = true;
    let mut feed = cfg.travel_feed;
    let mut s = 0.0f64;
    // M3/M4 on, M5 off. In GRBL laser mode the beam only fires on G1-G3.
    let mut spindle = false;
    let mut air = false;
    let mut first_move = true;
    let mut op_cursor = 0usize;
    let mut pending: Vec<(u32, String)> = Vec::new();
    let off = cfg.laser_offset;

    for (n, raw) in gcode.lines().enumerate() {
        let n = n as u32;
        let code = clean(raw);
        let comment = raw.split_once(';').map(|(_, c)| c.trim()).unwrap_or("");
        if code.is_empty() {
            continue;
        }
        let words: Vec<&str> = code.split_whitespace().collect();
        let cmd = words[0].to_ascii_uppercase();
        let mut state_changed = false;
        // Air assist: its own lines, the coolant codes, or the comment.
        let air_line = cfg.air_on.iter().any(|l| l.eq_ignore_ascii_case(code))
            || (cmd == "M8" && cfg.air_on.is_empty())
            || comment.eq_ignore_ascii_case("air assist on");
        let air_off_line = cfg.air_off.iter().any(|l| l.eq_ignore_ascii_case(code))
            || (cmd == "M9" && cfg.air_off.is_empty())
            || comment.eq_ignore_ascii_case("air assist off");
        if air_line && !air {
            air = true;
            pending.push((n, "Air assist on".into()));
        } else if air_off_line && air {
            air = false;
            pending.push((n, "Air assist off".into()));
        }
        for (i, d) in cfg.devices.iter().enumerate() {
            if let Some(level) = device_level(d, code, &words) {
                let level = level.clamp(0.0, 1.0) as f32;
                if (levels[i] - level).abs() > 1e-4 {
                    levels[i] = level;
                    state_changed = true;
                    pending.push((n, format!("{} {:.0} %", d.name, level * 100.0)));
                }
            }
        }
        match cmd.as_str() {
            "G90" => absolute = true,
            "G91" => absolute = false,
            "M3" | "M4" => {
                spindle = true;
                if let Some(v) = word(&words, 'S') {
                    s = v;
                }
            }
            "M5" => spindle = false,
            "M2" | "M30" => spindle = false,
            c if c.starts_with("OPENLASER_START") => {
                // Switches on what runs during every job.
                for (i, d) in cfg.devices.iter().enumerate() {
                    if d.during_job {
                        levels[i] = d.job_level.clamp(0.01, 1.0) as f32;
                        state_changed = true;
                    }
                }
                if cfg.start_air {
                    air = true;
                }
                pending.push((n, "Job start: tool, focus, air assist".into()));
            }
            c if c.starts_with("OPENLASER_END") => {
                spindle = false;
                air = false;
                levels.iter_mut().for_each(|l| *l = 0.0);
                state_changed = true;
                pending.push((n, "Job end".into()));
            }
            "G0" | "G00" | "G1" | "G01" => {
                if let Some(f) = word(&words, 'F') {
                    feed = f;
                }
                if let Some(v) = word(&words, 'S') {
                    s = v;
                }
                let mut nx = x;
                let mut ny = y;
                let mut nz = z;
                if let Some(v) = word(&words, 'X') {
                    nx = if absolute { v } else { x + v };
                }
                if let Some(v) = word(&words, 'Y') {
                    ny = if absolute { v } else { y + v };
                }
                if let Some(v) = word(&words, 'Z') {
                    nz = if absolute { v } else { z + v };
                }
                let xy_moved = (nx - x).abs() > 1e-9 || (ny - y).abs() > 1e-9;
                let z_moved = (nz - z).abs() > 1e-9;
                if !xy_moved && !z_moved {
                    continue;
                }
                let rapid = cmd == "G0" || cmd == "G00";
                // Where the head is before the job is unknown: a first fast
                // move just puts it there.
                if first_move {
                    first_move = false;
                    if rapid && absolute {
                        x = nx;
                        y = ny;
                    }
                }
                let xy_moved = (nx - x).abs() > 1e-9 || (ny - y).abs() > 1e-9;
                let power = (s / cfg.s_max).clamp(0.0, 1.0);
                let kind = if !xy_moved && z_moved {
                    MoveKind::Z
                } else if rapid {
                    MoveKind::Travel
                } else if spindle && power > 0.0 {
                    MoveKind::Burn
                } else {
                    MoveKind::Dark
                };
                let speed = if rapid && cfg.dialect == Dialect::Grbl {
                    cfg.travel_feed
                } else {
                    feed
                };
                if state_changed || sim.states.last() != Some(&levels) {
                    sim.states.push(levels.clone());
                }
                // Which op: the op map's lines go up with the ops.
                let op = op_lines.and_then(|map| {
                    while op_cursor < map.len() && map[op_cursor] < n {
                        op_cursor += 1;
                    }
                    (op_cursor < map.len() && map[op_cursor] == n).then_some(op_cursor as u32)
                });
                let p = |vx: f64, vy: f64| [(vx + off[0]) as f32, (vy + off[1]) as f32];
                let mv = Move {
                    from: p(x, y),
                    to: p(nx, ny),
                    z: nz as f32,
                    kind,
                    power: if kind == MoveKind::Burn {
                        power as f32
                    } else {
                        0.0
                    },
                    feed: speed as f32,
                    t0: 0.0,
                    t1: 0.0,
                    v0: 0.0,
                    vc: 0.0,
                    v1: 0.0,
                    line: n,
                    op,
                    air,
                    state: (sim.states.len() - 1) as u32,
                };
                for (line, text) in pending.drain(..) {
                    sim.events.push(Event {
                        t: f32::NAN,
                        line,
                        text,
                    });
                }
                if kind == MoveKind::Burn
                    && sim
                        .moves
                        .last()
                        .is_none_or(|m: &Move| m.kind != MoveKind::Burn)
                {
                    sim.totals.laser_switches += 1;
                }
                sim.moves.push(mv);
                x = nx;
                y = ny;
                z = nz;
                continue;
            }
            _ => {}
        }
        if state_changed {
            sim.states.push(levels.clone());
        }
    }
    for (line, text) in pending.drain(..) {
        sim.events.push(Event {
            t: f32::NAN,
            line,
            text,
        });
    }
    plan_times(&mut sim, cfg);
    sim
}

/// Speeds and times with acceleration, the way Klipper's look-ahead does:
/// each corner has a top speed from its angle, then a backward and a
/// forward pass keep every speed change within the acceleration.
fn plan_times(sim: &mut Sim, cfg: &SimConfig) {
    let a = cfg.accel;
    // Klipper: junction_deviation from square_corner_velocity.
    let jd = cfg.corner_speed.powi(2) * (2f64.sqrt() - 1.0) / a;
    let n = sim.moves.len();
    if n == 0 {
        return;
    }
    let len: Vec<f64> = sim
        .moves
        .iter()
        .map(|m| {
            let xy = m.length() as f64;
            if m.kind == MoveKind::Z {
                0.0
            } else {
                xy
            }
        })
        .collect();
    let vmax: Vec<f64> = sim
        .moves
        .iter()
        .map(|m| (m.feed as f64 / 60.0).max(0.1))
        .collect();
    // Top speed at the start of each move (the corner before it).
    let mut entry_max = vec![0.0f64; n];
    for i in 1..n {
        let (p, c) = (&sim.moves[i - 1], &sim.moves[i]);
        if p.kind == MoveKind::Z || c.kind == MoveKind::Z || len[i - 1] < 1e-9 || len[i] < 1e-9 {
            continue;
        }
        let d0 = [
            (p.to[0] - p.from[0]) as f64 / len[i - 1],
            (p.to[1] - p.from[1]) as f64 / len[i - 1],
        ];
        let d1 = [
            (c.to[0] - c.from[0]) as f64 / len[i],
            (c.to[1] - c.from[1]) as f64 / len[i],
        ];
        let cos_theta = -(d0[0] * d1[0] + d0[1] * d1[1]);
        let v2 = if cos_theta > 0.999_999 {
            0.0
        } else if cos_theta < -0.999_999 {
            f64::INFINITY
        } else {
            let sin_half = (0.5 * (1.0 - cos_theta)).sqrt();
            let r = jd * sin_half / (1.0 - sin_half);
            a * r
        };
        entry_max[i] = v2.sqrt().min(vmax[i]).min(vmax[i - 1]);
    }
    // Backward: each move must be able to slow down for the next.
    let mut entry = entry_max.clone();
    let mut next_entry = 0.0f64;
    for i in (0..n).rev() {
        let reach = (next_entry.powi(2) + 2.0 * a * len[i]).sqrt();
        entry[i] = entry[i].min(reach);
        next_entry = entry[i];
    }
    // Forward: and speed up only as fast as it can.
    for i in 0..n {
        let reach = (entry[i].powi(2) + 2.0 * a * len[i]).sqrt();
        if i + 1 < n {
            entry[i + 1] = entry[i + 1].min(reach);
        }
    }
    let mut t = 0.0f64;
    let mut tot = Totals {
        power: (f32::MAX, 0.0),
        feed: (f32::MAX, 0.0),
        laser_switches: sim.totals.laser_switches,
        ..Default::default()
    };
    for i in 0..n {
        let v0 = entry[i];
        let v1 = if i + 1 < n { entry[i + 1] } else { 0.0 };
        let l = len[i];
        let z_prev = if i > 0 {
            sim.moves[i - 1].z
        } else {
            sim.moves[i].z
        };
        let m = &mut sim.moves[i];
        let (dt, vc) = if m.kind == MoveKind::Z {
            // Z: distance over speed, it's small.
            let dz = (z_prev - m.z).abs() as f64;
            (dz / vmax[i].max(0.1), vmax[i])
        } else {
            let mut vc = vmax[i];
            let d_acc = (vc * vc - v0 * v0) / (2.0 * a);
            let d_dec = (vc * vc - v1 * v1) / (2.0 * a);
            if d_acc + d_dec > l {
                vc = ((2.0 * a * l + v0 * v0 + v1 * v1) / 2.0)
                    .sqrt()
                    .max(v0.max(v1));
            }
            let d_acc = ((vc * vc - v0 * v0) / (2.0 * a)).max(0.0);
            let d_dec = ((vc * vc - v1 * v1) / (2.0 * a)).max(0.0);
            let cruise = (l - d_acc - d_dec).max(0.0);
            let dt = (vc - v0).max(0.0) / a + (vc - v1).max(0.0) / a + cruise / vc.max(1e-6);
            (dt, vc)
        };
        let m = &mut sim.moves[i];
        m.t0 = t as f32;
        t += dt;
        m.t1 = t as f32;
        m.v0 = v0 as f32;
        m.vc = vc as f32;
        m.v1 = v1 as f32;
        let l = l as f32;
        match m.kind {
            MoveKind::Burn => {
                tot.burn_time += dt as f32;
                tot.burn_mm += l;
                tot.power.0 = tot.power.0.min(m.power);
                tot.power.1 = tot.power.1.max(m.power);
                tot.feed.0 = tot.feed.0.min(m.feed);
                tot.feed.1 = tot.feed.1.max(m.feed);
                tot.peak_burn_speed = tot.peak_burn_speed.max(vc as f32 * 60.0);
            }
            MoveKind::Dark => {
                tot.dark_time += dt as f32;
                tot.dark_mm += l;
            }
            MoveKind::Travel => {
                tot.travel_time += dt as f32;
                tot.travel_mm += l;
            }
            MoveKind::Z => tot.z_time += dt as f32,
        }
    }
    tot.time = t as f32;
    if tot.power.0 > tot.power.1 {
        tot.power = (0.0, 0.0);
    }
    if tot.feed.0 > tot.feed.1 {
        tot.feed = (0.0, 0.0);
    }
    sim.totals = tot;
    // Events happen when the move after them starts.
    for e in &mut sim.events {
        let i = sim.moves.partition_point(|m| m.line < e.line);
        e.t = sim.moves.get(i).map_or(t as f32, |m| m.t0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg(dialect: Dialect) -> SimConfig {
        SimConfig {
            dialect,
            s_max: 1000.0,
            accel: 1000.0,
            corner_speed: 5.0,
            travel_feed: 6000.0,
            air_on: vec!["M8".into()],
            air_off: vec!["M9".into()],
            start_air: false,
            devices: Vec::new(),
            laser_offset: [0.0, 0.0],
        }
    }

    #[test]
    fn grbl_moves_power_and_air() {
        let g = "G90\nM4 S0\nG0 X10 Y0\nM8 ; air assist on\nG1 X20 Y0 S500 F600\nG1 X20 Y10 S0\nG0 X0 Y0\nM9\n";
        let sim = simulate(g, &cfg(Dialect::Grbl), None);
        let kinds: Vec<_> = sim.moves.iter().map(|m| m.kind).collect();
        assert_eq!(
            kinds,
            [
                MoveKind::Travel,
                MoveKind::Burn,
                MoveKind::Dark,
                MoveKind::Travel
            ]
        );
        let burn = &sim.moves[1];
        assert!((burn.power - 0.5).abs() < 1e-6);
        assert!(burn.air && !sim.moves[0].air);
        assert_eq!(sim.line(burn.line as usize), "G1 X20 Y0 S500 F600");
        assert_eq!(sim.totals.burn_mm, 10.0);
        assert_eq!(sim.events[0].text, "Air assist on");
    }

    #[test]
    fn times_follow_acceleration() {
        // 100 mm at 6000 mm/min (100 mm/s), 1000 mm/s²: 0.1 s up, 0.1 s
        // down (5 mm each), 90 mm cruising (0.9 s): 1.1 s.
        let g = "G1 X0 Y0 F6000\nM3 S1000\nG1 X100 Y0\n";
        let sim = simulate(g, &cfg(Dialect::Klipper), None);
        let m = sim.moves.last().unwrap();
        assert!((m.t1 - m.t0 - 1.1).abs() < 1e-3, "{}", m.t1 - m.t0);
        // Halfway in time is halfway along.
        let mid = m.at((m.t0 + m.t1) / 2.0, sim.accel);
        assert!((mid[0] - 50.0).abs() < 0.01);
        assert!((m.speed_at(m.t0 + 0.05, sim.accel) - 50.0).abs() < 0.01);
    }

    #[test]
    fn corners_slow_down_straight_lines_dont() {
        let straight = simulate(
            "G1 X0 Y0 F6000\nM3 S500\nG1 X50 Y0\nG1 X100 Y0\n",
            &cfg(Dialect::Klipper),
            None,
        );
        let corner = simulate(
            "G1 X0 Y0 F6000\nM3 S500\nG1 X50 Y0\nG1 X50 Y50\n",
            &cfg(Dialect::Klipper),
            None,
        );
        let v = |s: &Sim| s.moves.last().unwrap().v0;
        assert!((v(&straight) - 100.0).abs() < 1e-3);
        // A right angle at 5 mm/s square corner velocity.
        assert!((v(&corner) - 5.0).abs() < 0.1, "{}", v(&corner));
        assert!(corner.totals.time > straight.totals.time);
    }

    #[test]
    fn klipper_devices_and_macros() {
        let mut c = cfg(Dialect::Klipper);
        c.devices = vec![Device {
            name: "Exhaust".into(),
            kind: DeviceKind::Exhaust,
            control: DeviceControl::KlipperFan {
                name: "exhaust".into(),
            },
            during_job: true,
            job_level: 0.8,
        }];
        c.start_air = true;
        let g = "M5\nOPENLASER_START THICKNESS=3\nG0 X5 Y5 F6000\nSET_FAN_SPEED FAN=exhaust SPEED=0.400 ; Exhaust 40 %\nM3 S250\nG1 X10 Y5 F1200\nOPENLASER_END\n";
        let sim = simulate(g, &c, None);
        assert_eq!(sim.device_names, ["Exhaust"]);
        let level = |m: &Move| sim.states[m.state as usize][0];
        assert!((level(&sim.moves[0]) - 0.8).abs() < 1e-6, "on for the job");
        assert!((level(&sim.moves[1]) - 0.4).abs() < 1e-6, "then 40 %");
        assert!(sim.moves.iter().all(|m| m.air));
        assert_eq!(sim.moves[1].kind, MoveKind::Burn);
        assert!((sim.moves[1].power - 0.25).abs() < 1e-6);
        assert!(sim.events.iter().any(|e| e.text == "Exhaust 40 %"));
    }

    #[test]
    fn written_jobs_map_back_to_their_ops() {
        use beamistry_plan::{Op, Toolpath};
        use kurbo::Point;
        let tp = Toolpath {
            ops: vec![
                Op::Travel {
                    to: Point::new(1.0, 1.0),
                },
                Op::Cut {
                    to: Point::new(5.0, 1.0),
                    power: 0.5,
                    speed_mm_min: 600.0,
                    color: [255, 0, 0],
                },
                Op::Cut {
                    to: Point::new(5.0, 5.0),
                    power: 0.5,
                    speed_mm_min: 600.0,
                    color: [255, 0, 0],
                },
                Op::Travel {
                    to: Point::new(0.0, 0.0),
                },
            ],
            ..Default::default()
        };
        for dialect in [Dialect::Grbl, Dialect::Klipper] {
            let opts = GcodeOptions {
                dialect,
                ..Default::default()
            };
            let (g, map) = crate::write_mapped(&tp, &opts);
            assert_eq!(map.len(), 4);
            let sim = simulate(&g, &SimConfig::new(&opts, 1000.0, false), Some(&map));
            let ops: Vec<_> = sim.moves.iter().map(|m| m.op).collect();
            // The first travel starts the job (no line drawn), the rest map.
            assert_eq!(ops.last(), Some(&Some(3)), "{g}");
            assert!(
                ops.contains(&Some(1)) && ops.contains(&Some(2)),
                "{dialect:?}: {ops:?}"
            );
            for m in &sim.moves {
                if let Some(op) = m.op {
                    assert!(sim.line(map[op as usize] as usize).starts_with('G'));
                }
            }
        }
    }
}
