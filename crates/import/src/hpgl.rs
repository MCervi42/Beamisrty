// SPDX-License-Identifier: AGPL-3.0-or-later
//! HPGL import (`.plt`, `.hpgl`, `.hgl`): the plotter and cutter format
//! many CAD and sign programs export.
//!
//! Reads pen up/down (PU, PD), absolute and relative moves (PA, PR),
//! circles (CI), arcs (AA, AR), rectangles (EA, ER, RA, RR) and pen
//! numbers (SP: one layer per pen). 40 plotter units = 1 mm.

use crate::{nearest_palette, ImportError};
use beamistry_core::{Document, PALETTE};
use kurbo::{BezPath, Point};
use std::f64::consts::TAU;

const MM_PER_UNIT: f64 = 0.025;

struct Pen {
    pos: Point,
    down: bool,
    absolute: bool,
    pen: usize,
    cur: Vec<Point>,
    out: Vec<(usize, Vec<Point>, bool)>,
}

impl Pen {
    fn finish(&mut self) {
        if self.cur.len() >= 2 {
            let pts = std::mem::take(&mut self.cur);
            self.out.push((self.pen, pts, false));
        }
        self.cur.clear();
    }

    fn go(&mut self, to: Point) {
        if self.down {
            if self.cur.is_empty() {
                self.cur.push(self.pos);
            }
            self.cur.push(to);
        }
        self.pos = to;
    }

    fn closed(&mut self, pts: Vec<Point>) {
        self.finish();
        if pts.len() >= 3 {
            self.out.push((self.pen, pts, true));
        }
    }
}

fn nums(args: &str) -> Vec<f64> {
    args.split([',', ' '])
        .filter_map(|v| v.trim().parse().ok())
        .collect()
}

fn arc_pts(center: Point, from: Point, sweep_deg: f64) -> Vec<Point> {
    let r = from.distance(center);
    let a0 = (from.y - center.y).atan2(from.x - center.x);
    let sweep = sweep_deg.to_radians();
    let steps = ((sweep.abs() * r / 0.1).ceil() as usize).clamp(4, 2000);
    (1..=steps)
        .map(|i| {
            let a = a0 + sweep * i as f64 / steps as f64;
            Point::new(center.x + r * a.cos(), center.y + r * a.sin())
        })
        .collect()
}

pub fn import_hpgl(text: &str) -> Result<Document, ImportError> {
    let mut p = Pen {
        pos: Point::ORIGIN,
        down: false,
        absolute: true,
        pen: 1,
        cur: Vec::new(),
        out: Vec::new(),
    };
    let mut saw = false;
    // Commands are two letters followed by numbers, ended by ; or the next
    // command (newlines too).
    let clean: String = text.chars().filter(|c| *c != '\r').collect();
    let mut i = 0;
    let b = clean.as_bytes();
    while i + 1 < b.len() {
        if !(b[i].is_ascii_alphabetic() && b[i + 1].is_ascii_alphabetic()) {
            i += 1;
            continue;
        }
        let cmd = clean[i..i + 2].to_ascii_uppercase();
        let mut j = i + 2;
        // Text label (LB) runs to the terminator: skip it.
        if cmd == "LB" {
            while j < b.len() && b[j] != 3 && b[j] != b'\n' {
                j += 1;
            }
            i = j + 1;
            continue;
        }
        while j < b.len() && !b[j].is_ascii_alphabetic() && b[j] != b';' {
            j += 1;
        }
        let args = nums(&clean[i + 2..j]);
        let u = |v: f64| v * MM_PER_UNIT;
        let pairs: Vec<Point> = args
            .chunks(2)
            .filter(|c| c.len() == 2)
            .map(|c| Point::new(u(c[0]), u(c[1])))
            .collect();
        let target = |p: &Pen, q: Point| {
            if p.absolute {
                q
            } else {
                p.pos + q.to_vec2()
            }
        };
        match cmd.as_str() {
            "IN" | "DF" => {
                p.finish();
                p.absolute = true;
                p.down = false;
                saw = true;
            }
            "SP" => {
                p.finish();
                p.pen = args.first().map_or(1, |v| (*v as usize).max(1));
                saw = true;
            }
            "PU" | "PD" | "PA" | "PR" => {
                saw = true;
                match cmd.as_str() {
                    "PU" => {
                        p.finish();
                        p.down = false;
                    }
                    "PD" => p.down = true,
                    "PA" => p.absolute = true,
                    _ => p.absolute = false,
                }
                for q in pairs {
                    let t = target(&p, q);
                    p.go(t);
                }
            }
            "CI" => {
                saw = true;
                let r = u(args.first().copied().unwrap_or(0.0)).abs();
                if r > 0.0 {
                    let c = p.pos;
                    let steps = ((TAU * r / 0.1).ceil() as usize).clamp(16, 2000);
                    let pts = (0..steps)
                        .map(|k| {
                            let a = TAU * k as f64 / steps as f64;
                            Point::new(c.x + r * a.cos(), c.y + r * a.sin())
                        })
                        .collect();
                    let was = std::mem::take(&mut p.cur);
                    p.closed(pts);
                    p.cur = was;
                }
            }
            "AA" | "AR" if args.len() >= 3 => {
                saw = true;
                let q = Point::new(u(args[0]), u(args[1]));
                let center = if cmd == "AA" { q } else { p.pos + q.to_vec2() };
                for pt in arc_pts(center, p.pos, args[2]) {
                    p.go(pt);
                }
            }
            "EA" | "ER" | "RA" | "RR" if args.len() >= 2 => {
                saw = true;
                let q = Point::new(u(args[0]), u(args[1]));
                let other = if cmd.ends_with('A') {
                    q
                } else {
                    p.pos + q.to_vec2()
                };
                let a = p.pos;
                p.closed(vec![
                    a,
                    Point::new(other.x, a.y),
                    other,
                    Point::new(a.x, other.y),
                ]);
            }
            _ => {}
        }
        i = j;
    }
    p.finish();
    if !saw {
        return Err(ImportError::Other("not an HPGL file".into()));
    }
    if p.out.is_empty() {
        return Err(ImportError::Empty);
    }
    let mut doc = Document::new();
    for (pen, pts, closed) in p.out {
        let mut path = BezPath::new();
        path.move_to(pts[0]);
        for q in &pts[1..] {
            path.line_to(*q);
        }
        if closed {
            path.close_path();
        }
        let color = nearest_palette(PALETTE[(pen - 1) % PALETTE.len()]);
        let layer = doc.layer_for_color(color);
        doc.add_shape(layer, path).expect("layer exists");
    }
    Ok(doc)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn square_circle_and_pens() {
        let t = "IN;SP1;PU0,0;PD400,0,400,400,0,400,0,0;PU;SP2;PA800,200;CI200;SP3;PR40,0;PD40,0,0,40;PU;";
        let doc = import_hpgl(t).unwrap();
        assert_eq!(doc.shape_count(), 3);
        assert_eq!(doc.used_layers().len(), 3, "one layer per pen");
        let b = doc.bounds().unwrap();
        // Square 10 mm; circle at (20,5) radius 5.
        assert!(
            (b.x0 - 0.0).abs() < 1e-6 && (b.x1 - 25.0).abs() < 0.01,
            "{b:?}"
        );
        assert!(import_hpgl("hello world").is_err());
    }
}
