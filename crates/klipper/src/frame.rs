// SPDX-License-Identifier: AGPL-3.0-or-later
//! The laser's own coordinates in laser mode (swappable heads).
//!
//! The bed guide measures how far each axis really goes and where the
//! bed's corners are, with the laser's dot. [`frame_config`] turns that into
//! `openlaser-frame.cfg`: new `position_endstop` / `position_min` /
//! `position_max` for X and Y, so X 0 Y 0 is the bed's front-left corner,
//! and the Z homing point moved to match. `openlaser.cfg` includes it at
//! its very end, so it is only active in laser mode and wins over the
//! printer's own values.

use beamistry_core::{KlipperSetup, LaserZHoming, ZHomingKind};

/// Written by the bed guide; included at the end of `openlaser.cfg`.
pub const FRAME_FILE: &str = "openlaser-frame.cfg";
pub const FRAME_INCLUDE_LINE: &str = "[include openlaser-frame.cfg]";

fn fmt(v: f64) -> String {
    let s = format!("{v:.3}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" {
        "0".into()
    } else {
        s.to_string()
    }
}

/// Where the toolhead goes so that the probe or sensor lands on `target`
/// (Klipper's `home_xy_position` is the toolhead, not the probe), kept
/// inside the travel `limits` (x0, y0, x1, y1) when known.
pub fn home_point(
    z: &LaserZHoming,
    target: [f64; 2],
    limits: Option<(f64, f64, f64, f64)>,
) -> [f64; 2] {
    let [mut x, mut y] = target;
    if matches!(z.kind, ZHomingKind::Probe | ZHomingKind::Sensor) {
        x -= z.probe_x_offset;
        y -= z.probe_y_offset;
    }
    if let Some((x0, y0, x1, y1)) = limits {
        if x1 > x0 && y1 > y0 {
            x = x.clamp(x0, x1);
            y = y.clamp(y0, y1);
        }
    }
    [x, y]
}

/// The text of `openlaser-frame.cfg`. Only comments without a measured
/// frame.
pub fn frame_config(setup: &KlipperSetup) -> String {
    let mut w = String::new();
    w.push_str("# Beamistry: the laser's coordinates in laser mode.\n");
    w.push_str("# Written by the bed guide (Tools › Bed and axes); don't edit by hand.\n");
    let Some(f) = setup.frame.as_ref().filter(|f| f.complete()) else {
        w.push_str("# Not measured yet: laser mode uses the printer's own limits.\n");
        return w;
    };
    let (Some(sx), Some(sy), Some((bx0, by0, bx1, by1))) = (f.stepper(0), f.stepper(1), f.bed())
    else {
        return w;
    };
    w.push_str(&format!(
        "# X 0 Y 0 is the bed's front-left corner; the bed is {} × {} mm.\n",
        fmt(bx1 - bx0),
        fmt(by1 - by0)
    ));
    w.push_str("# The head can still go below 0 (outside the bed) as far as measured.\n\n");
    for (name, (e, min, max)) in [("stepper_x", sx), ("stepper_y", sy)] {
        w.push_str(&format!(
            "[{name}]\nposition_endstop: {}\nposition_min: {}\nposition_max: {}\n\n",
            fmt(e),
            fmt(min),
            fmt(max)
        ));
    }
    let z = &setup.laser_z;
    let limits = Some((sx.1, sy.1, sx.2, sy.2));
    let home = match z.kind {
        ZHomingKind::AsPrinter => f.z_home.map(|[x, y]| [x - bx0, y - by0]),
        _ => {
            let target = z.home_xy.unwrap_or([(bx1 - bx0) / 2.0, (by1 - by0) / 2.0]);
            Some(home_point(z, target, limits))
        }
    };
    if let Some([x, y]) = home {
        w.push_str(if z.kind == ZHomingKind::AsPrinter {
            "# Z homes on the same spot as before, in the new coordinates.\n"
        } else {
            "# Z homes with the probe over the chosen point (the middle of the bed unless set).\n"
        });
        w.push_str(&format!(
            "[safe_z_home]\nhome_xy_position: {}, {}\n\n",
            fmt(x),
            fmt(y)
        ));
    }
    w
}

/// `openlaser.cfg` with the frame include at its end (for files written
/// before the frame existed). Unchanged if it's already there.
pub fn with_frame_include(openlaser_cfg: &str) -> String {
    let has = openlaser_cfg.lines().any(|l| {
        l.split('#')
            .next()
            .unwrap_or("")
            .trim()
            .eq_ignore_ascii_case(FRAME_INCLUDE_LINE)
    });
    if has {
        return openlaser_cfg.to_string();
    }
    let mut out = openlaser_cfg.trim_end().to_string();
    out.push_str("\n\n# The laser's coordinates (bed guide). Keep it last.\n");
    out.push_str(FRAME_INCLUDE_LINE);
    out.push('\n');
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use beamistry_core::LaserFrame;

    fn frame() -> LaserFrame {
        LaserFrame {
            endstop: [-13.0, -44.0],
            travel: [[-13.0, 262.0], [-44.0, 240.0]],
            corners: [[5.0, 2.0], [240.0, 2.0], [240.0, 232.0], [5.0, 232.0]],
            z_home: Some([117.0, 117.0]),
        }
    }

    #[test]
    fn frame_file_moves_the_origin_and_the_z_home() {
        let mut s = KlipperSetup {
            shared_pins: true,
            ..Default::default()
        };
        assert!(frame_config(&s).contains("Not measured yet"));
        assert!(!frame_config(&s).contains("[stepper_x]"));
        s.frame = Some(frame());
        let t = frame_config(&s);
        assert!(t.contains(
            "[stepper_x]\nposition_endstop: -18\nposition_min: -18\nposition_max: 256.5\n"
        ));
        assert!(t.contains(
            "[stepper_y]\nposition_endstop: -46\nposition_min: -46\nposition_max: 237.5\n"
        ));
        // Same physical spot as the printer's safe_z_home.
        assert!(t.contains("home_xy_position: 112, 115"));
        // A sensor 30 mm right of the laser: the toolhead goes 30 mm left of
        // the bed's middle so the sensor lands on it.
        s.laser_z.kind = ZHomingKind::Sensor;
        s.laser_z.probe_x_offset = 30.0;
        s.laser_z.probe_y_offset = -10.0;
        let t = frame_config(&s);
        assert!(t.contains("home_xy_position: 87.5, 125"), "{t}");
    }

    #[test]
    fn home_point_stays_inside_the_travel() {
        let z = LaserZHoming {
            kind: ZHomingKind::Probe,
            probe_x_offset: 40.0,
            probe_y_offset: 0.0,
            ..Default::default()
        };
        assert_eq!(
            home_point(&z, [20.0, 50.0], Some((0.0, 0.0, 200.0, 200.0))),
            [0.0, 50.0]
        );
    }

    #[test]
    fn include_is_added_once() {
        let a = with_frame_include("[gcode_macro M5]\ngcode:\n");
        assert!(a.ends_with("[include openlaser-frame.cfg]\n"));
        assert_eq!(with_frame_include(&a), a);
    }
}
