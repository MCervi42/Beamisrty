// SPDX-License-Identifier: AGPL-3.0-or-later
//! G-code import (`.nc`, `.gcode`, `.ngc`, `.tap`, `.cnc`): the toolpath of
//! a CAM program or another laser program, back as outlines.
//!
//! G1/G2/G3 moves draw, G0 moves don't. Arcs by centre (I, J) or radius
//! (R), absolute and relative coordinates (G90/G91), millimetres and inches
//! (G21/G20). Z is ignored: every cut lands on one layer per tool (T).

use crate::{nearest_palette, ImportError};
use beamistry_core::{Document, PALETTE};
use kurbo::{BezPath, Point};
use std::f64::consts::TAU;

#[derive(Clone, Copy, PartialEq)]
enum Motion {
    Rapid,
    Line,
    Cw,
    Ccw,
}

/// The words of one line, without comments: letter and number.
fn words(line: &str) -> Vec<(char, f64)> {
    let mut clean = String::new();
    let mut paren = 0;
    for c in line.chars() {
        match c {
            ';' if paren == 0 => break,
            '(' => paren += 1,
            ')' => paren = (paren - 1).max(0),
            _ if paren == 0 => clean.push(c),
            _ => {}
        }
    }
    let b: Vec<char> = clean.chars().filter(|c| !c.is_whitespace()).collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        let l = b[i].to_ascii_uppercase();
        let mut j = i + 1;
        while j < b.len() && (b[j].is_ascii_digit() || matches!(b[j], '.' | '-' | '+')) {
            j += 1;
        }
        if l.is_ascii_alphabetic() {
            if let Ok(v) = b[i + 1..j].iter().collect::<String>().parse::<f64>() {
                out.push((l, v));
            }
        }
        i = j.max(i + 1);
    }
    out
}

fn arc(from: Point, to: Point, center: Point, cw: bool) -> Vec<Point> {
    let r = from.distance(center);
    let a0 = (from.y - center.y).atan2(from.x - center.x);
    let a1 = (to.y - center.y).atan2(to.x - center.x);
    let mut sweep = a1 - a0;
    if cw {
        if sweep >= -1e-9 {
            sweep -= TAU;
        }
    } else if sweep <= 1e-9 {
        sweep += TAU;
    }
    let steps = ((sweep.abs() * r / 0.1).ceil() as usize).clamp(4, 4000);
    let mut pts: Vec<Point> = (1..steps)
        .map(|i| {
            let a = a0 + sweep * i as f64 / steps as f64;
            Point::new(center.x + r * a.cos(), center.y + r * a.sin())
        })
        .collect();
    pts.push(to);
    pts
}

/// The centre of an arc given by its radius (R): negative R takes the long
/// way round.
fn center_from_radius(from: Point, to: Point, r: f64, cw: bool) -> Option<Point> {
    let d = from.distance(to);
    if d < 1e-9 || r.abs() < d / 2.0 - 1e-6 {
        return None;
    }
    let h = (r * r - d * d / 4.0).max(0.0).sqrt();
    let mid = from.midpoint(to);
    let dir = (to - from) / d;
    let left = kurbo::Vec2::new(-dir.y, dir.x);
    // Short arc: the centre is right of the travel direction for CW.
    let side = if cw == (r > 0.0) { -1.0 } else { 1.0 };
    Some(mid + left * (h * side))
}

pub fn import_gcode(text: &str) -> Result<Document, ImportError> {
    let mut pos = Point::ORIGIN;
    let mut motion = Motion::Rapid;
    let mut absolute = true;
    let mut scale = 1.0;
    let mut tool = 1usize;
    let mut cur: Vec<Point> = Vec::new();
    let mut out: Vec<(usize, Vec<Point>)> = Vec::new();
    let mut saw = false;
    let flush = |cur: &mut Vec<Point>, out: &mut Vec<(usize, Vec<Point>)>, tool: usize| {
        if cur.len() >= 2 {
            out.push((tool, std::mem::take(cur)));
        }
        cur.clear();
    };
    for line in text.lines() {
        let w = words(line);
        if w.is_empty() {
            continue;
        }
        let (mut x, mut y, mut i, mut j, mut r) = (None, None, None, None, None);
        for &(l, v) in &w {
            match l {
                'G' => {
                    saw = true;
                    match (v * 10.0).round() as i32 {
                        0 => motion = Motion::Rapid,
                        10 => motion = Motion::Line,
                        20 => motion = Motion::Cw,
                        30 => motion = Motion::Ccw,
                        200 => scale = 25.4,
                        210 => scale = 1.0,
                        900 => absolute = true,
                        910 => absolute = false,
                        _ => {}
                    }
                }
                'T' => {
                    flush(&mut cur, &mut out, tool);
                    tool = (v as usize).max(1);
                }
                'X' => x = Some(v),
                'Y' => y = Some(v),
                'I' => i = Some(v),
                'J' => j = Some(v),
                'R' => r = Some(v),
                'M' => saw = true,
                _ => {}
            }
        }
        if x.is_none() && y.is_none() {
            continue;
        }
        let to = if absolute {
            Point::new(
                x.map_or(pos.x, |v| v * scale),
                y.map_or(pos.y, |v| v * scale),
            )
        } else {
            pos + kurbo::Vec2::new(x.unwrap_or(0.0) * scale, y.unwrap_or(0.0) * scale)
        };
        match motion {
            Motion::Rapid => {
                flush(&mut cur, &mut out, tool);
            }
            Motion::Line => {
                if cur.is_empty() {
                    cur.push(pos);
                }
                cur.push(to);
            }
            Motion::Cw | Motion::Ccw => {
                let cw = motion == Motion::Cw;
                let center = match (i, j, r) {
                    (_, _, Some(r)) => center_from_radius(pos, to, r * scale, cw),
                    _ => Some(
                        pos + kurbo::Vec2::new(i.unwrap_or(0.0) * scale, j.unwrap_or(0.0) * scale),
                    ),
                };
                if cur.is_empty() {
                    cur.push(pos);
                }
                match center {
                    Some(c) => cur.extend(arc(pos, to, c, cw)),
                    None => cur.push(to),
                }
            }
        }
        pos = to;
    }
    flush(&mut cur, &mut out, tool);
    if !saw {
        return Err(ImportError::Other("not a G-code file".into()));
    }
    if out.is_empty() {
        return Err(ImportError::Empty);
    }
    let mut doc = Document::new();
    for (tool, pts) in out {
        let mut path = BezPath::new();
        path.move_to(pts[0]);
        for q in &pts[1..] {
            path.line_to(*q);
        }
        if pts.len() > 2 && pts[0].distance(pts[pts.len() - 1]) < 1e-3 {
            path.close_path();
        }
        let color = nearest_palette(PALETTE[(tool - 1) % PALETTE.len()]);
        let layer = doc.layer_for_color(color);
        doc.add_shape(layer, path).expect("layer exists");
    }
    Ok(doc)
}

#[cfg(test)]
mod tests {
    use super::*;
    use kurbo::Shape;

    #[test]
    fn lines_arcs_units_and_tools() {
        let g = "G21 G90 (mm)\nG0 X0 Y0\nG1 X10 Y0 F500 ; cut\nG1 X10 Y10\nG1 X0 Y10\nG1 X0 Y0\n\
                 T2\nG0 X30 Y5\nG2 X40 Y5 I5 J0\nG2 X30 Y5 R5\nG20\nG0 X0 Y1\nG91\nG1 X1\n";
        let doc = import_gcode(g).unwrap();
        assert_eq!(doc.shape_count(), 3);
        assert_eq!(doc.used_layers().len(), 2, "a layer per tool");
        let square = doc
            .shapes()
            .filter(|(_, s)| matches!(s.path.elements().last(), Some(kurbo::PathEl::ClosePath)))
            .map(|(_, s)| s.path.area().abs())
            .fold(0.0, f64::max);
        assert!((square - 100.0).abs() < 0.5, "{square}");
        let b = doc.bounds().unwrap();
        // The inch move ends at X 25.4.
        assert!(
            (b.x1 - 40.0).abs() < 0.01 && (b.y1 - 25.4).abs() < 0.01,
            "{b:?}"
        );
        assert!(import_gcode("just text").is_err());
    }

    #[test]
    fn radius_arcs_take_the_short_way() {
        let c = center_from_radius(Point::new(0.0, 0.0), Point::new(10.0, 0.0), 5.0, true).unwrap();
        assert!(c.distance(Point::new(5.0, 0.0)) < 1e-9);
        let c = center_from_radius(Point::new(0.0, 0.0), Point::new(6.0, 0.0), 5.0, true).unwrap();
        assert!(c.y < 0.0, "CW short arc bulges up, centre below: {c:?}");
    }
}
