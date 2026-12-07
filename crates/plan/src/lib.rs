// SPDX-License-Identifier: GPL-3.0-or-later
//! Turns a document into a firmware-neutral toolpath.
//!
//! The G-code writer, the preview and the time estimate all read the same
//! [`Toolpath`], so what the user previews is what the machine runs.

use kurbo::{BezPath, PathEl, Point};
use openlaser_core::{CutSettings, Document, LayerMode};
use serde::Serialize;

pub mod raster;

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub enum Op {
    /// Move with the laser off.
    Travel { to: Point },
    /// Move with the laser on. `power` is 0.0..=1.0 of the machine maximum.
    Cut {
        to: Point,
        power: f64,
        speed_mm_min: f64,
        /// Display colour of the layer this move belongs to.
        color: [u8; 3],
    },
}

impl Op {
    pub fn to(&self) -> Point {
        match *self {
            Op::Travel { to } | Op::Cut { to, .. } => to,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Toolpath {
    pub ops: Vec<Op>,
}

#[derive(Debug, Clone, Copy)]
pub struct PlanOptions {
    /// Maximum distance between a curve and the straight lines that replace it, in mm.
    pub tolerance_mm: f64,
    /// Speed used to estimate travel time, in mm/min.
    pub travel_speed_mm_min: f64,
}

impl Default for PlanOptions {
    fn default() -> Self {
        Self {
            tolerance_mm: 0.02,
            travel_speed_mm_min: 6000.0,
        }
    }
}

/// Builds the toolpath for all enabled layers, in layer order.
pub fn plan(doc: &Document, opts: &PlanOptions) -> Toolpath {
    let mut ops = Vec::new();
    let mut pos = Point::ORIGIN;

    for (id, layer) in doc.layers() {
        if !layer.enabled {
            continue;
        }
        let settings = layer.settings.sanitized();
        let polylines: Vec<Polyline> = doc
            .shapes_on(id)
            .filter(|s| s.image.is_none())
            .flat_map(|s| flatten(&s.path, opts.tolerance_mm))
            .collect();
        let images: Vec<_> = doc
            .shapes_on(id)
            .filter_map(|s| Some((s.image.as_ref()?, s.image_rect()?)))
            .collect();
        if polylines.is_empty() && images.is_empty() {
            continue;
        }
        let cut = |to: Point| Op::Cut {
            to,
            power: settings.power_pct / 100.0,
            speed_mm_min: settings.speed_mm_min,
            color: layer.color,
        };
        for _ in 0..settings.passes {
            for (img, rect) in &images {
                raster::engrave(
                    img,
                    *rect,
                    &settings,
                    &layer.image,
                    layer.color,
                    &mut ops,
                    &mut pos,
                );
            }
            if polylines.is_empty() {
                continue;
            }
            match layer.mode {
                LayerMode::Line => {
                    for line in order_nearest(polylines.clone(), pos) {
                        ops.push(Op::Travel { to: line.points[0] });
                        ops.extend(line.points[1..].iter().map(|&p| cut(p)));
                        pos = *line.points.last().expect("polylines have 2+ points");
                    }
                }
                LayerMode::Fill => {
                    for (a, b) in hatch(&polylines, &settings) {
                        ops.push(Op::Travel { to: a });
                        ops.push(cut(b));
                        pos = b;
                    }
                }
            }
        }
    }
    Toolpath { ops }
}

/// Moves around a rectangle with the laser off, to show where a job will run.
pub fn frame(bounds: kurbo::Rect) -> Toolpath {
    let corners = [
        Point::new(bounds.x0, bounds.y0),
        Point::new(bounds.x1, bounds.y0),
        Point::new(bounds.x1, bounds.y1),
        Point::new(bounds.x0, bounds.y1),
        Point::new(bounds.x0, bounds.y0),
    ];
    Toolpath {
        ops: corners.iter().map(|&to| Op::Travel { to }).collect(),
    }
}

#[derive(Debug, Clone)]
struct Polyline {
    points: Vec<Point>,
    closed: bool,
}

/// Splits a path into subpaths and replaces curves with short lines.
fn flatten(path: &BezPath, tolerance: f64) -> Vec<Polyline> {
    let mut out: Vec<Polyline> = Vec::new();
    let mut current: Vec<Point> = Vec::new();
    let finish = |pts: &mut Vec<Point>, closed: bool, out: &mut Vec<Polyline>| {
        if pts.len() >= 2 {
            // A path that ends where it started is closed, even without an
            // explicit close command (kurbo's ellipses, many SVG exports).
            let ends_meet = pts.len() > 2 && pts[0].distance(pts[pts.len() - 1]) < 1e-3;
            out.push(Polyline {
                points: std::mem::take(pts),
                closed: closed || ends_meet,
            });
        } else {
            pts.clear();
        }
    };
    kurbo::flatten(path.iter(), tolerance, |el| match el {
        PathEl::MoveTo(p) => {
            finish(&mut current, false, &mut out);
            current.push(p);
        }
        PathEl::LineTo(p) => current.push(p),
        PathEl::ClosePath => {
            if let (Some(&first), Some(&last)) = (current.first(), current.last()) {
                if first.distance(last) > 1e-9 {
                    current.push(first);
                }
            }
            finish(&mut current, true, &mut out);
        }
        _ => {}
    });
    finish(&mut current, false, &mut out);
    out
}

/// Greedy nearest-neighbour ordering. Open lines may be reversed.
fn order_nearest(mut lines: Vec<Polyline>, mut pos: Point) -> Vec<Polyline> {
    let mut ordered = Vec::with_capacity(lines.len());
    while !lines.is_empty() {
        let mut best = (0, false, f64::INFINITY);
        for (i, l) in lines.iter().enumerate() {
            let d_start = pos.distance(l.points[0]);
            if d_start < best.2 {
                best = (i, false, d_start);
            }
            if !l.closed {
                let d_end = pos.distance(*l.points.last().expect("2+ points"));
                if d_end < best.2 {
                    best = (i, true, d_end);
                }
            }
        }
        let mut l = lines.swap_remove(best.0);
        if best.1 {
            l.points.reverse();
        }
        pos = *l.points.last().expect("2+ points");
        ordered.push(l);
    }
    ordered
}

/// Horizontal fill lines inside the closed outlines (even-odd rule, so holes
/// in letters stay empty). Every other line runs backwards to save travel.
fn hatch(polylines: &[Polyline], settings: &CutSettings) -> Vec<(Point, Point)> {
    let closed: Vec<&Polyline> = polylines.iter().filter(|p| p.closed).collect();
    let (mut y0, mut y1) = (f64::INFINITY, f64::NEG_INFINITY);
    for p in &closed {
        for q in &p.points {
            y0 = y0.min(q.y);
            y1 = y1.max(q.y);
        }
    }
    let step = settings.interval_mm;
    let mut segments = Vec::new();
    if y1.partial_cmp(&y0) != Some(std::cmp::Ordering::Greater) {
        return segments;
    }
    let mut y = y0 + step / 2.0;
    let mut forward = true;
    let mut xs: Vec<f64> = Vec::new();
    while y < y1 {
        xs.clear();
        for p in &closed {
            for w in p.points.windows(2) {
                let (a, b) = (w[0], w[1]);
                if (a.y > y) != (b.y > y) {
                    xs.push(a.x + (y - a.y) / (b.y - a.y) * (b.x - a.x));
                }
            }
        }
        xs.sort_by(f64::total_cmp);
        let mut line: Vec<(Point, Point)> = xs
            .chunks_exact(2)
            .filter(|c| c[1] - c[0] > 1e-6)
            .map(|c| (Point::new(c[0], y), Point::new(c[1], y)))
            .collect();
        if !forward {
            line.reverse();
            for s in &mut line {
                *s = (s.1, s.0);
            }
        }
        if !line.is_empty() {
            segments.extend(line);
            forward = !forward;
        }
        y += step;
    }
    segments
}

/// Lengths and a simple time estimate (no acceleration modelled yet).
#[derive(Debug, Clone, Copy, Default, Serialize)]
pub struct Stats {
    pub cut_mm: f64,
    pub travel_mm: f64,
    pub est_seconds: f64,
}

pub fn stats(path: &Toolpath, opts: &PlanOptions) -> Stats {
    let mut s = Stats::default();
    let mut pos = Point::ORIGIN;
    for op in &path.ops {
        let d = pos.distance(op.to());
        match *op {
            Op::Travel { .. } => {
                s.travel_mm += d;
                s.est_seconds += d / opts.travel_speed_mm_min * 60.0;
            }
            Op::Cut { speed_mm_min, .. } => {
                s.cut_mm += d;
                s.est_seconds += d / speed_mm_min * 60.0;
            }
        }
        pos = op.to();
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use kurbo::{Rect, Shape};
    use openlaser_core::PALETTE;

    fn doc_with_squares(offsets: &[(f64, f64)], mode: LayerMode, passes: u32) -> Document {
        let mut doc = Document::new();
        let l = doc.layer_for_color(PALETTE[0]);
        let layer = doc.layer_mut(l).unwrap();
        layer.mode = mode;
        layer.settings = CutSettings {
            speed_mm_min: 600.0,
            power_pct: 50.0,
            passes,
            interval_mm: 1.0,
        };
        for &(x, y) in offsets {
            doc.add_shape(l, Rect::new(x, y, x + 10.0, y + 10.0).to_path(0.1))
                .unwrap();
        }
        doc
    }

    fn count(tp: &Toolpath, cuts: bool) -> usize {
        tp.ops
            .iter()
            .filter(|o| matches!(o, Op::Cut { .. }) == cuts)
            .count()
    }

    #[test]
    fn square_is_one_travel_and_four_cuts() {
        let doc = doc_with_squares(&[(0.0, 0.0)], LayerMode::Line, 1);
        let tp = plan(&doc, &PlanOptions::default());
        assert!(matches!(tp.ops[0], Op::Travel { .. }));
        assert_eq!(count(&tp, true), 4);
        let s = stats(&tp, &PlanOptions::default());
        assert!((s.cut_mm - 40.0).abs() < 1e-6);
        // 40 mm at 600 mm/min = 4 s
        assert!((s.est_seconds - 4.0).abs() < 1e-6);
    }

    #[test]
    fn passes_repeat_the_layer() {
        let doc = doc_with_squares(&[(0.0, 0.0)], LayerMode::Line, 3);
        let tp = plan(&doc, &PlanOptions::default());
        assert_eq!(count(&tp, false), 3);
    }

    #[test]
    fn nearest_shape_goes_first() {
        let doc = doc_with_squares(&[(100.0, 100.0), (1.0, 1.0)], LayerMode::Line, 1);
        let tp = plan(&doc, &PlanOptions::default());
        assert!(
            tp.ops[0].to().x < 50.0,
            "expected the square near the origin first"
        );
    }

    #[test]
    fn disabled_layers_are_skipped() {
        let mut doc = doc_with_squares(&[(0.0, 0.0)], LayerMode::Line, 1);
        let id = doc.layers().next().unwrap().0;
        doc.layer_mut(id).unwrap().enabled = false;
        assert!(plan(&doc, &PlanOptions::default()).ops.is_empty());
    }

    #[test]
    fn fill_makes_one_line_per_interval_alternating() {
        let doc = doc_with_squares(&[(0.0, 0.0)], LayerMode::Fill, 1);
        let tp = plan(&doc, &PlanOptions::default());
        // 10 mm tall at 1 mm interval = 10 lines
        assert_eq!(count(&tp, true), 10);
        let Op::Travel { to: a } = tp.ops[0] else {
            panic!()
        };
        let Op::Travel { to: b } = tp.ops[2] else {
            panic!()
        };
        assert!(a.x < 1.0 && b.x > 9.0, "second line should run backwards");
        let s = stats(&tp, &PlanOptions::default());
        assert!((s.cut_mm - 100.0).abs() < 1e-6);
    }

    #[test]
    fn fill_leaves_holes_empty() {
        let mut doc = doc_with_squares(&[], LayerMode::Fill, 1);
        let l = doc.layers().next().unwrap().0;
        let mut ring = Rect::new(0.0, 0.0, 10.0, 10.0).to_path(0.1);
        ring.extend(Rect::new(3.0, 3.0, 7.0, 7.0).to_path(0.1));
        doc.add_shape(l, ring).unwrap();
        let tp = plan(&doc, &PlanOptions::default());
        for op in &tp.ops {
            if let Op::Cut { to, .. } = op {
                let p = *to;
                assert!(
                    !(p.x > 3.0 && p.x < 7.0 && p.y > 3.0 && p.y < 7.0),
                    "cut inside hole"
                );
            }
        }
    }

    #[test]
    fn circles_are_flattened_within_tolerance() {
        let mut doc = doc_with_squares(&[], LayerMode::Line, 1);
        let id = doc.layers().next().unwrap().0;
        doc.add_shape(id, kurbo::Circle::new((0.0, 0.0), 10.0).to_path(1e-4))
            .unwrap();
        let tp = plan(&doc, &PlanOptions::default());
        for op in &tp.ops {
            if let Op::Cut { to, .. } = op {
                let r = to.distance(Point::ORIGIN);
                assert!((r - 10.0).abs() < 0.03, "point off the circle: {r}");
            }
        }
    }

    #[test]
    fn frame_goes_around_and_back() {
        let tp = frame(Rect::new(1.0, 2.0, 3.0, 4.0));
        assert_eq!(tp.ops.len(), 5);
        assert_eq!(tp.ops[0].to(), tp.ops[4].to());
        assert_eq!(count(&tp, true), 0);
    }
}

#[cfg(test)]
mod fill_regressions {
    use super::*;
    use openlaser_core::{primitives, PALETTE};

    /// Ellipses end where they start without a close command: still fillable.
    #[test]
    fn ellipse_fill_produces_lines() {
        let mut doc = Document::new();
        let l = doc.layer_for_color(PALETTE[4]);
        doc.layer_mut(l).unwrap().mode = LayerMode::Fill;
        doc.layer_mut(l).unwrap().settings.interval_mm = 2.0;
        doc.add_shape(
            l,
            primitives::ellipse(kurbo::Rect::new(40.0, 40.0, 180.0, 120.0)),
        )
        .unwrap();
        let tp = plan(&doc, &PlanOptions::default());
        // 80 mm tall at 2 mm spacing: 40 lines, each a travel and a cut.
        assert_eq!(tp.ops.len(), 80);
    }
}
