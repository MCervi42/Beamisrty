// SPDX-License-Identifier: AGPL-3.0-or-later
//! Writes toolpaths as G-code for a given firmware.

pub mod sim;

use beamistry_plan::{Op, Toolpath};
use std::fmt::Write as _;

pub use beamistry_core::Firmware as Dialect;
use beamistry_core::MachineProfile;

#[derive(Debug, Clone)]
pub struct GcodeOptions {
    pub dialect: Dialect,
    /// S value that means 100 % power (GRBL `$30`, default 1000).
    pub s_max: f64,
    /// Feed rate for travel moves, in mm/min (Klipper only; GRBL uses rapids).
    pub travel_speed_mm_min: f64,
    /// Material thickness, used for focusing.
    pub thickness_mm: f64,
    /// Z that focuses on the bare bed, if Beamistry should move Z to focus.
    pub focus_height_mm: Option<f64>,
    /// Feed for Z moves (GRBL), mm/min.
    pub z_feed_mm_min: f64,
    /// Lift Z by this much at the end (GRBL; Klipper does it in OPENLASER_END).
    pub end_lift_mm: f64,
    /// Extra lines after the start sequence (devices, macros).
    pub start_lines: Vec<String>,
    /// Extra lines after the laser is off at the end (devices, macros).
    pub end_lines: Vec<String>,
    /// Lines that switch air assist on and off, for layers that set it.
    pub air_on: Vec<String>,
    pub air_off: Vec<String>,
    /// Where the beam lands relative to the machine's position (X, Y):
    /// subtracted from every move so the beam goes where it's drawn.
    pub laser_offset: [f64; 2],
    /// The machine's devices, for layers that set fans and other outputs.
    pub devices: Vec<beamistry_core::devices::Device>,
    /// The machine has a Z axis Beamistry may move (for layer focus offsets).
    pub z_moves: bool,
    /// Klipper: probe the material at the job's centre and focus from it,
    /// with this offset (focus minus probe trigger height).
    pub probe_offset_mm: Option<f64>,
    /// Power factors for moves along X and along Y (a rectangular laser
    /// spot cuts stronger one way); None leaves the power as it is.
    pub direction_power: Option<[f64; 2]>,
}

impl GcodeOptions {
    pub fn for_profile(profile: &MachineProfile) -> Self {
        Self {
            dialect: profile.firmware,
            s_max: profile.s_max,
            travel_speed_mm_min: profile.travel_speed_mm_min,
            thickness_mm: 0.0,
            focus_height_mm: (profile.z.present && profile.z.auto_focus)
                .then_some(profile.z.focus_height_mm),
            z_feed_mm_min: profile.z.feed_mm_min,
            end_lift_mm: if profile.z.present {
                profile.z.end_lift_mm
            } else {
                0.0
            },
            start_lines: Vec::new(),
            end_lines: Vec::new(),
            air_on: profile.air_lines(true),
            air_off: profile.air_lines(false),
            laser_offset: profile.laser_offset_mm,
            devices: profile.devices.clone(),
            z_moves: profile.z.present,
            direction_power: profile.direction_power.factors(),
            probe_offset_mm: (profile.firmware == Dialect::Klipper)
                .then(|| profile.z.probe())
                .flatten(),
        }
    }

    /// Options for a job on this machine with material `thickness_mm` thick,
    /// including the machine's job-start and job-end devices and macros.
    pub fn for_job(profile: &MachineProfile, thickness_mm: f64) -> Self {
        Self {
            thickness_mm,
            start_lines: profile.job_hooks(true, thickness_mm),
            end_lines: profile.job_hooks(false, thickness_mm),
            ..Self::for_profile(profile)
        }
    }
}

impl Default for GcodeOptions {
    fn default() -> Self {
        Self {
            dialect: Dialect::Grbl,
            s_max: 1000.0,
            travel_speed_mm_min: 6000.0,
            thickness_mm: 0.0,
            focus_height_mm: None,
            z_feed_mm_min: 600.0,
            end_lift_mm: 0.0,
            start_lines: Vec::new(),
            end_lines: Vec::new(),
            air_on: Vec::new(),
            air_off: Vec::new(),
            laser_offset: [0.0, 0.0],
            devices: Vec::new(),
            z_moves: false,
            probe_offset_mm: None,
            direction_power: None,
        }
    }
}

/// Formats a number with up to 3 decimals and no trailing zeros.
fn num(v: f64) -> String {
    let s = format!("{:.3}", v);
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" {
        "0".into()
    } else {
        s.into()
    }
}

fn shifted(op: &Op, off: [f64; 2]) -> Op {
    let d = kurbo::Vec2::new(-off[0], -off[1]);
    match *op {
        Op::Travel { to } => Op::Travel { to: to + d },
        Op::Cut {
            to,
            power,
            speed_mm_min,
            color,
        } => Op::Cut {
            to: to + d,
            power,
            speed_mm_min,
            color,
        },
    }
}

pub fn write(path: &Toolpath, opts: &GcodeOptions) -> String {
    write_sections(&[(None, path)], opts)
}

/// Device levels and focus offsets set between layers.
fn write_marks(
    w: &mut String,
    path: &Toolpath,
    i: usize,
    opts: &GcodeOptions,
    laser_on: &mut bool,
    z_off: &mut f64,
) {
    use beamistry_plan::Mark;
    for (_, m) in path.marks.iter().filter(|(at, _)| *at == i) {
        if *laser_on {
            let _ = writeln!(w, "M5");
            *laser_on = false;
        }
        match m {
            Mark::Output { device, .. } | Mark::Restore { device } if !device.is_empty() => {
                let Some(d) = opts.devices.iter().find(|d| &d.name == device) else {
                    let _ = writeln!(
                        w,
                        "; layer wants {device}, but this machine has no such device"
                    );
                    continue;
                };
                let level = match m {
                    Mark::Output { level, .. } => *level,
                    _ if d.during_job => d.job_level.max(0.01),
                    _ => 0.0,
                };
                let _ = writeln!(w, "{} ; {device} {:.0} %", d.command(level), level * 100.0);
            }
            Mark::Z(off) => {
                let delta = off - *z_off;
                if delta.abs() < 1e-9 {
                    continue;
                }
                if opts.z_moves {
                    let _ = writeln!(w, "G91");
                    let _ = writeln!(
                        w,
                        "G0 Z{} F{} ; focus offset {:+} mm",
                        num(delta),
                        num(opts.z_feed_mm_min),
                        off
                    );
                    let _ = writeln!(w, "G90");
                } else {
                    let _ = writeln!(
                        w,
                        "; layer wants focus {off:+} mm, but this machine has no Z axis"
                    );
                }
                *z_off = *off;
            }
            _ => {}
        }
    }
}

/// Middle of everything the laser burns, in design coordinates.
fn job_centre(sections: &[(Option<f64>, &Toolpath)]) -> Option<kurbo::Point> {
    let mut b: Option<kurbo::Rect> = None;
    for (_, tp) in sections {
        let mut prev: Option<kurbo::Point> = None;
        for op in &tp.ops {
            if let Op::Cut { to, .. } = *op {
                for p in prev.into_iter().chain([to]) {
                    b = Some(b.map_or(kurbo::Rect::from_points(p, p), |r| r.union_pt(p)));
                }
            }
            prev = Some(op.to());
        }
    }
    b.map(|r| r.center())
}

/// Like [`write`], with several toolpaths; each may first move Z to a height.
pub fn write_sections(sections: &[(Option<f64>, &Toolpath)], opts: &GcodeOptions) -> String {
    write_inner(sections, opts, None)
}

/// Like [`write`], and for each op the (0-based) line that moves it, so a
/// preview can tie the G-code back to the design (images, layers).
pub fn write_mapped(path: &Toolpath, opts: &GcodeOptions) -> (String, Vec<u32>) {
    let mut map = Vec::with_capacity(path.ops.len());
    let g = write_inner(&[(None, path)], opts, Some(&mut map));
    (g, map)
}

/// Counts lines as the text grows, without rescanning it.
struct LineCounter {
    scanned: usize,
    lines: u32,
}

impl LineCounter {
    fn now(&mut self, g: &str) -> u32 {
        self.lines += g.as_bytes()[self.scanned..]
            .iter()
            .filter(|&&b| b == b'\n')
            .count() as u32;
        self.scanned = g.len();
        self.lines
    }
}

fn write_inner(
    sections: &[(Option<f64>, &Toolpath)],
    opts: &GcodeOptions,
    mut map: Option<&mut Vec<u32>>,
) -> String {
    let mut counter = LineCounter {
        scanned: 0,
        lines: 0,
    };
    let mut g = String::new();
    let w = &mut g;
    match opts.dialect {
        Dialect::Grbl => {
            let _ = writeln!(w, "; Generated by Beamistry for GRBL (laser mode $32=1)");
            let _ = writeln!(w, "G21 ; millimetres");
            let _ = writeln!(w, "G90 ; absolute coordinates");
            let _ = writeln!(w, "M4 S0 ; dynamic laser power, off for now");
            if let Some(f) = opts.focus_height_mm {
                let z = f + opts.thickness_mm.max(0.0);
                let _ = writeln!(
                    w,
                    "G0 Z{} F{} ; focus: {} + material {} mm",
                    num(z),
                    num(opts.z_feed_mm_min),
                    num(f),
                    num(opts.thickness_mm)
                );
            }
        }
        Dialect::Klipper => {
            let _ = writeln!(w, "; Generated by Beamistry for Klipper");
            let _ = writeln!(
                w,
                "; Requires klipper/openlaser.cfg. Home and set focus before running."
            );
            let _ = writeln!(w, "M5 ; laser off");
            let _ = writeln!(w, "G21");
            let _ = writeln!(w, "G90");
            let focus = opts
                .focus_height_mm
                .map(|f| format!(" FOCUS={}", num(f)))
                .unwrap_or_default();
            let _ = writeln!(
                w,
                "OPENLASER_START THICKNESS={}{focus} ; tool, focus, air assist",
                num(opts.thickness_mm.max(0.0))
            );
            if let (Some(off), Some(c)) = (opts.probe_offset_mm, job_centre(sections)) {
                let _ = writeln!(
                    w,
                    "OPENLASER_PROBE_FOCUS X={} Y={} OFFSET={} ; touch the material, then focus",
                    num(c.x),
                    num(c.y),
                    num(off)
                );
            }
        }
    }

    for l in &opts.start_lines {
        let _ = writeln!(w, "{l}");
    }

    let mut last_s: Option<f64> = None;
    let mut last_f: Option<f64> = None;
    // Where the head is, for the direction of each cut.
    let mut pos: Option<kurbo::Point> = None;
    let mut laser_on = false; // Klipper only

    for (z, path) in sections {
        if let Some(z) = z {
            if laser_on {
                let _ = writeln!(w, "M5");
                laser_on = false;
            }
            let _ = writeln!(w, "G0 Z{} F{}", num(*z), num(opts.z_feed_mm_min));
        }
        let mut z_off = 0.0;
        for (i, op) in path.ops.iter().enumerate() {
            write_marks(w, path, i, opts, &mut laser_on, &mut z_off);
            for (_, on) in path.air.iter().filter(|(at, _)| *at == i) {
                let lines = if *on { &opts.air_on } else { &opts.air_off };
                if !lines.is_empty() && laser_on {
                    let _ = writeln!(w, "M5");
                    laser_on = false;
                }
                for l in lines {
                    let _ = writeln!(w, "{l} ; air assist {}", if *on { "on" } else { "off" });
                }
            }
            let op = &shifted(op, opts.laser_offset);
            let prev = pos;
            pos = Some(match *op {
                Op::Travel { to } | Op::Cut { to, .. } => to,
            });
            match *op {
                Op::Travel { to } => match opts.dialect {
                    Dialect::Grbl => {
                        let _ = writeln!(w, "G0 X{} Y{}", num(to.x), num(to.y));
                    }
                    Dialect::Klipper => {
                        if laser_on {
                            let _ = writeln!(w, "M5");
                            laser_on = false;
                        }
                        let f = opts.travel_speed_mm_min;
                        let _ = writeln!(w, "G0 X{} Y{} F{}", num(to.x), num(to.y), num(f));
                        last_f = Some(f);
                    }
                },
                Op::Cut {
                    to,
                    power,
                    speed_mm_min,
                    ..
                } => {
                    let mut power = power;
                    if let (Some(f), Some(from)) = (opts.direction_power, prev) {
                        let d = to - from;
                        power *= beamistry_core::direction_factor(f, d.x, d.y);
                    }
                    let s = match opts.direction_power {
                        // In steps of 0.5 %, so curves don't change the
                        // power on every little segment.
                        Some(_) => {
                            let step = (opts.s_max / 200.0).max(1.0);
                            ((power.clamp(0.0, 1.0) * opts.s_max) / step).round() * step
                        }
                        None => (power.clamp(0.0, 1.0) * opts.s_max).round(),
                    };
                    let mut line = format!("G1 X{} Y{}", num(to.x), num(to.y));
                    match opts.dialect {
                        Dialect::Grbl => {
                            if last_s != Some(s) {
                                let _ = write!(line, " S{}", num(s));
                            }
                        }
                        Dialect::Klipper => {
                            if !laser_on || last_s != Some(s) {
                                let _ = writeln!(w, "M3 S{}", num(s));
                                laser_on = true;
                            }
                        }
                    }
                    last_s = Some(s);
                    if last_f != Some(speed_mm_min) {
                        let _ = write!(line, " F{}", num(speed_mm_min));
                        last_f = Some(speed_mm_min);
                    }
                    if let Some(m) = map.as_deref_mut() {
                        m.push(counter.now(w));
                    }
                    let _ = writeln!(w, "{line}");
                    continue;
                }
            }
            if let Some(m) = map.as_deref_mut() {
                // A travel: its line is the last one written.
                m.push(counter.now(w).saturating_sub(1));
            }
        }
        write_marks(w, path, path.ops.len(), opts, &mut laser_on, &mut z_off);
    }

    let _ = writeln!(w, "M5 ; laser off");
    for l in &opts.end_lines {
        let _ = writeln!(w, "{l}");
    }
    match opts.dialect {
        Dialect::Grbl => {
            if opts.end_lift_mm > 0.0 {
                let _ = writeln!(w, "G91");
                let _ = writeln!(w, "G0 Z{} ; lift", num(opts.end_lift_mm));
                let _ = writeln!(w, "G90");
            }
            let _ = writeln!(w, "M2 ; end of program");
        }
        Dialect::Klipper => {
            let _ = writeln!(w, "OPENLASER_END");
        }
    }
    g
}

/// A focus test: short lines, each at a different Z offset from the focus
/// height, labelled with the offset. The sharpest, thinnest line shows the
/// right focus: add its offset to the focus height.
pub fn focus_test(
    opts: &GcodeOptions,
    focus_z: f64,
    offsets: &[f64],
    power_pct: f64,
    speed: f64,
) -> String {
    use kurbo::{PathEl, Point};
    let power = (power_pct / 100.0).clamp(0.0, 1.0);
    let cut = |to: Point| Op::Cut {
        to,
        power,
        speed_mm_min: speed,
        color: [0, 0, 0],
    };
    let mut paths: Vec<(Option<f64>, Toolpath)> = Vec::new();
    for (i, &off) in offsets.iter().enumerate() {
        let y = 10.0 + i as f64 * 4.0;
        let mut ops = vec![
            Op::Travel {
                to: Point::new(22.0, y),
            },
            cut(Point::new(52.0, y)),
        ];
        // Label at the same height, so each line is self-contained.
        let tag = format!("{off:+.1}");
        let label = beamistry_core::font::text_path(&tag, Point::new(10.0, y - 1.0), 2.0);
        for el in label.elements() {
            match el {
                PathEl::MoveTo(p) => ops.push(Op::Travel { to: *p }),
                PathEl::LineTo(p) => ops.push(cut(*p)),
                _ => {}
            }
        }
        paths.push((
            Some(focus_z + off),
            Toolpath {
                ops,
                ..Default::default()
            },
        ));
    }
    let sections: Vec<(Option<f64>, &Toolpath)> = paths.iter().map(|(z, t)| (*z, t)).collect();
    let opts = GcodeOptions {
        start_lines: Vec::new(),
        end_lines: Vec::new(),
        ..opts.clone()
    };
    write_sections(&sections, &opts)
}

/// A raster speed test: for each speed, a 40 mm row of on/off dots, the
/// worst case for streaming. Where the head starts to stutter or the dots
/// smear, the machine (or Klipper's command rate) can't keep up: engrave
/// images below that speed, or use a larger line interval.
pub fn raster_speed_test(
    opts: &GcodeOptions,
    speeds: &[f64],
    dot_mm: f64,
    power_pct: f64,
) -> String {
    use kurbo::{PathEl, Point};
    let power = (power_pct / 100.0).clamp(0.0, 1.0);
    let dot = dot_mm.max(0.02);
    let dots = (40.0 / dot).round() as usize;
    let mut ops = Vec::new();
    for (i, &speed) in speeds.iter().enumerate() {
        let y = 10.0 + i as f64 * 5.0;
        let x0 = 30.0;
        ops.push(Op::Travel {
            to: Point::new(x0 - 3.0, y),
        });
        ops.push(Op::Cut {
            to: Point::new(x0, y),
            power: 0.0,
            speed_mm_min: speed,
            color: [0; 3],
        });
        for d in 0..dots {
            let p = if d % 2 == 0 { power } else { 0.0 };
            ops.push(Op::Cut {
                to: Point::new(x0 + (d + 1) as f64 * dot, y),
                power: p,
                speed_mm_min: speed,
                color: [0; 3],
            });
        }
        ops.push(Op::Cut {
            to: Point::new(x0 + dots as f64 * dot + 3.0, y),
            power: 0.0,
            speed_mm_min: speed,
            color: [0; 3],
        });
        let label =
            beamistry_core::font::text_path(&format!("{speed:.0}"), Point::new(5.0, y - 1.0), 2.0);
        for el in label.elements() {
            match el {
                PathEl::MoveTo(p) => ops.push(Op::Travel { to: *p }),
                PathEl::LineTo(p) => ops.push(Op::Cut {
                    to: *p,
                    power: power.min(0.6),
                    speed_mm_min: 1000.0,
                    color: [0; 3],
                }),
                _ => {}
            }
        }
    }
    let opts = GcodeOptions {
        start_lines: Vec::new(),
        end_lines: Vec::new(),
        ..opts.clone()
    };
    write(
        &Toolpath {
            ops,
            ..Default::default()
        },
        &opts,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use kurbo::Point;

    fn square_path() -> Toolpath {
        let cut = |x, y| Op::Cut {
            to: Point::new(x, y),
            power: 0.5,
            speed_mm_min: 600.0,
            color: [0, 0, 0],
        };
        Toolpath {
            ops: vec![
                Op::Travel {
                    to: Point::new(0.0, 0.0),
                },
                cut(10.0, 0.0),
                cut(10.0, 10.0),
                Op::Travel {
                    to: Point::new(20.0, 0.0),
                },
                cut(30.0, 0.0),
            ],
            ..Default::default()
        }
    }

    #[test]
    fn grbl_output() {
        let g = write(&square_path(), &GcodeOptions::default());
        assert!(g.contains("M4 S0"));
        assert!(g.contains("G1 X10 Y0 S500 F600\n"));
        // modal S and F are not repeated
        assert!(g.contains("G1 X10 Y10\n"));
        assert!(g.contains("G0 X20 Y0\n"));
        assert!(g.trim_end().ends_with("M2 ; end of program"));
    }

    #[test]
    fn klipper_switches_laser_around_cuts() {
        let opts = GcodeOptions {
            dialect: Dialect::Klipper,
            ..Default::default()
        };
        let g = write(&square_path(), &opts);
        let lines: Vec<&str> = g.lines().collect();
        let travel2 = lines.iter().position(|l| l.starts_with("G0 X20")).unwrap();
        assert_eq!(lines[travel2 - 1], "M5", "laser must be off before travel");
        assert_eq!(
            lines[travel2 + 1],
            "M3 S500",
            "laser back on before cutting"
        );
        assert!(g.contains("M5 ; laser off\nOPENLASER_END"));
        assert!(g.contains("OPENLASER_START THICKNESS=0"));
    }

    #[test]
    fn every_program_ends_with_laser_off() {
        for dialect in [Dialect::Grbl, Dialect::Klipper] {
            let opts = GcodeOptions {
                dialect,
                ..Default::default()
            };
            let g = write(&Toolpath::default(), &opts);
            assert!(g.contains("M5"));
        }
    }

    #[test]
    fn probe_focus_at_the_job_centre() {
        let mut opts = GcodeOptions {
            dialect: Dialect::Klipper,
            probe_offset_mm: Some(-1.5),
            direction_power: None,
            ..Default::default()
        };
        let g = write(&square_path(), &opts);
        let probe = g
            .find("OPENLASER_PROBE_FOCUS X=15 Y=5 OFFSET=-1.5")
            .expect(&g);
        assert!(g.find("OPENLASER_START").unwrap() < probe);
        opts.dialect = Dialect::Grbl;
        assert!(!write(&square_path(), &opts).contains("PROBE"));
        let mut p = MachineProfile::default();
        p.z.present = true;
        p.z.probe_focus = true;
        assert_eq!(
            GcodeOptions::for_profile(&p).probe_offset_mm,
            None,
            "not calibrated"
        );
        p.z.probe_offset_mm = Some(2.0);
        p.firmware = Dialect::Klipper;
        assert_eq!(GcodeOptions::for_profile(&p).probe_offset_mm, Some(2.0));
    }

    #[test]
    fn focus_and_hooks() {
        let mut opts = GcodeOptions {
            thickness_mm: 3.0,
            focus_height_mm: Some(20.0),
            end_lift_mm: 5.0,
            start_lines: vec!["M8".into()],
            end_lines: vec!["M9".into()],
            ..Default::default()
        };
        let g = write(&square_path(), &opts);
        assert!(g.contains("G0 Z23 F600 ; focus: 20 + material 3 mm"));
        let first_move = g.find("G0 X0").unwrap();
        assert!(
            g.find("M8").unwrap() < first_move,
            "start lines before the first move"
        );
        let off = g.rfind("M5 ; laser off").unwrap();
        assert!(
            g.rfind("M9").unwrap() > off,
            "end lines after the laser is off"
        );
        assert!(g.contains("G0 Z5 ; lift"));
        opts.dialect = Dialect::Klipper;
        let k = write(&square_path(), &opts);
        assert!(k.contains("OPENLASER_START THICKNESS=3 FOCUS=20"));
    }

    #[test]
    fn focus_test_moves_z_per_line() {
        let g = focus_test(
            &GcodeOptions::default(),
            20.0,
            &[-1.0, 0.0, 1.0],
            50.0,
            1000.0,
        );
        let z: Vec<&str> = g.lines().filter(|l| l.starts_with("G0 Z")).collect();
        assert_eq!(z, vec!["G0 Z19 F600", "G0 Z20 F600", "G0 Z21 F600"]);
        assert!(g.contains("G1 X52 Y10 S500 F1000"));
        let k = focus_test(
            &GcodeOptions {
                dialect: Dialect::Klipper,
                ..Default::default()
            },
            20.0,
            &[0.0, 1.0],
            50.0,
            1000.0,
        );
        let lines: Vec<&str> = k.lines().collect();
        let second = lines.iter().position(|l| *l == "G0 Z21 F600").unwrap();
        assert_eq!(lines[second - 1], "M5", "laser off before moving Z");
    }

    #[test]
    fn raster_test_alternates_power() {
        let g = raster_speed_test(&GcodeOptions::default(), &[1000.0, 6000.0], 0.5, 50.0);
        assert!(g.contains("F6000"));
        let on = g
            .lines()
            .filter(|l| l.ends_with(" S500") || l.contains(" S500 "))
            .count();
        let off = g
            .lines()
            .filter(|l| l.ends_with(" S0") || l.contains(" S0 "))
            .count();
        assert!(on >= 80 && off >= 80, "{on} on, {off} off");
    }

    #[test]
    fn number_formatting() {
        assert_eq!(num(1.0), "1");
        assert_eq!(num(1.25), "1.25");
        assert_eq!(num(0.0004), "0");
        assert_eq!(num(-0.0001), "0");
    }

    #[test]
    fn laser_offset_and_air_marks() {
        let mut tp = square_path();
        tp.air = vec![(1, true), (3, false)];
        let opts = GcodeOptions {
            laser_offset: [1.5, -2.0],
            air_on: vec!["M8".into()],
            air_off: vec!["M9".into()],
            ..Default::default()
        };
        let g = write(&tp, &opts);
        assert!(g.contains("G0 X-1.5 Y2"), "{g}");
        assert!(g.contains("G1 X8.5 Y2"), "{g}");
        let on = g.find("M8").unwrap();
        let off = g.find("M9").unwrap();
        assert!(on < off);
    }

    #[test]
    fn layer_devices_and_focus_offsets() {
        use beamistry_core::devices::{Device, DeviceControl, DeviceKind};
        use beamistry_core::{Document, OutputLevel, PALETTE};
        let mut doc = Document::new();
        let a = doc.layer_for_color(PALETTE[0]);
        let b = doc.layer_for_color(PALETTE[1]);
        {
            let l = doc.layer_mut(a).unwrap();
            l.outputs.push(OutputLevel {
                device: "Cooling".into(),
                level_pct: 60.0,
            });
            l.z_offset_mm = 3.0;
        }
        for id in [a, b] {
            doc.add_shape(
                id,
                kurbo::Shape::to_path(&kurbo::Rect::new(0.0, 0.0, 5.0, 5.0), 0.1),
            )
            .unwrap();
        }
        let tp = beamistry_plan::plan(&doc, &beamistry_plan::PlanOptions::default());
        let opts = GcodeOptions {
            dialect: Dialect::Klipper,
            z_moves: true,
            devices: vec![Device {
                name: "Cooling".into(),
                kind: DeviceKind::Fan,
                control: DeviceControl::KlipperFan {
                    name: "cool".into(),
                },
                during_job: false,
                job_level: 1.0,
            }],
            ..Default::default()
        };
        let g = write(&tp, &opts);
        let on = g.find("SET_FAN_SPEED FAN=cool SPEED=0.600").expect(&g);
        let off = g.find("SET_FAN_SPEED FAN=cool SPEED=0.000").expect(&g);
        assert!(
            on < off,
            "set for the first layer, back to off for the second"
        );
        let up = g.find("G0 Z3 F").expect(&g);
        let down = g.find("G0 Z-3 F").expect(&g);
        assert!(up < off && off < down || up < down, "{g}");
        // Without a Z axis, only a note.
        let g2 = write(
            &tp,
            &GcodeOptions {
                z_moves: false,
                ..opts
            },
        );
        assert!(!g2.contains("G0 Z3") && g2.contains("no Z axis"));
    }
}

#[cfg(test)]
mod direction_tests {
    use super::*;
    use beamistry_plan::{Op, Toolpath};
    use kurbo::Point;

    /// A square: lines along Y get less power than lines along X.
    #[test]
    fn direction_power_lowers_y_lines() {
        let cut = |x, y| Op::Cut {
            to: Point::new(x, y),
            power: 0.15,
            speed_mm_min: 600.0,
            color: [0, 0, 0],
        };
        let tp = Toolpath {
            ops: vec![
                Op::Travel {
                    to: Point::new(0.0, 0.0),
                },
                cut(10.0, 0.0),
                cut(10.0, 10.0),
                cut(0.0, 10.0),
                cut(0.0, 0.0),
            ],
            ..Default::default()
        };
        let opts = GcodeOptions {
            dialect: Dialect::Grbl,
            direction_power: Some([1.0, 10.0 / 15.0]),
            ..Default::default()
        };
        let g = write(&tp, &opts);
        let lines: Vec<&str> = g.lines().filter(|l| l.starts_with("G1 X")).collect();
        assert!(lines[0].contains("S150"), "{g}");
        assert!(lines[1].contains("S100"), "{g}");
        assert!(lines[2].contains("S150"), "{g}");
        assert!(lines[3].contains("S100"), "{g}");
        // Off: the same power everywhere.
        let plain = write(
            &tp,
            &GcodeOptions {
                dialect: Dialect::Grbl,
                ..Default::default()
            },
        );
        let with_s = plain
            .lines()
            .filter(|l| l.starts_with("G1") && l.contains(" S"))
            .count();
        assert_eq!(with_s, 1, "{plain}");
    }
}

#[cfg(test)]
mod frame_speed_tests {
    use super::*;

    #[test]
    fn laser_off_frame_runs_at_its_own_speed_with_s0() {
        let tp =
            beamistry_plan::frame_box(kurbo::Rect::new(0.0, 0.0, 10.0, 5.0), Some((0.0, 900.0)));
        for fw in [
            beamistry_core::Firmware::Klipper,
            beamistry_core::Firmware::Grbl,
        ] {
            let p = beamistry_core::MachineProfile {
                firmware: fw,
                ..Default::default()
            };
            let g = write(&tp, &GcodeOptions::for_profile(&p));
            assert!(g.contains("F900"), "{g}");
            for l in g
                .lines()
                .filter(|l| l.contains(" S") && !l.starts_with(';'))
            {
                assert!(l.contains("S0"), "laser on in a laser-off frame: {l}");
            }
        }
    }
}
