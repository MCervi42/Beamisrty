// SPDX-License-Identifier: GPL-3.0-or-later
//! Turns a document into a firmware-neutral toolpath.
//!
//! The G-code writer, the preview and the time estimate all read the same
//! [`Toolpath`], so what the user previews is what the machine runs.

use kurbo::{BezPath, PathEl, Point};
use openlaser_core::{CutSettings, Document, FillGrouping, FillSettings, LayerMode};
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
    /// Which ops engrave which image, so the preview can show the picture
    /// instead of thousands of short lines.
    pub rasters: Vec<RasterSpan>,
}

#[derive(Debug, Clone, Serialize)]
pub struct RasterSpan {
    pub ops: std::ops::Range<usize>,
    pub shape: openlaser_core::ShapeId,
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
    let mut rasters = Vec::new();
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
            .shapes()
            .filter(|(_, s)| s.layer == id)
            .filter_map(|(sid, s)| Some((sid, s.image.as_ref()?, s.image_rect()?)))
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
            for (sid, img, rect) in &images {
                let start = ops.len();
                raster::engrave(
                    img,
                    *rect,
                    &settings,
                    &layer.image,
                    layer.color,
                    &mut ops,
                    &mut pos,
                );
                rasters.push(RasterSpan {
                    ops: start..ops.len(),
                    shape: *sid,
                });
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
                    let f = &layer.fill;
                    let groups = match f.grouping {
                        FillGrouping::Together => vec![polylines.clone()],
                        FillGrouping::ShapeByShape => {
                            order_groups(group_by_overlap(&polylines), pos)
                        }
                    };
                    let mut angles = vec![f.angle_deg];
                    if f.crosshatch {
                        angles.push(f.angle_deg + 90.0);
                    }
                    let over = f.overscan_mm.max(0.0);
                    for group in &groups {
                        for &angle in &angles {
                            for (a, b) in hatch_at(group, &settings, f, angle) {
                                let dir = (b - a).normalize();
                                if over > 0.0 && dir.is_finite() {
                                    let lead = a - dir * over;
                                    ops.push(Op::Travel { to: lead });
                                    ops.push(Op::Cut {
                                        to: a,
                                        power: 0.0,
                                        speed_mm_min: settings.speed_mm_min,
                                        color: layer.color,
                                    });
                                    ops.push(cut(b));
                                    let tail = b + dir * over;
                                    ops.push(Op::Cut {
                                        to: tail,
                                        power: 0.0,
                                        speed_mm_min: settings.speed_mm_min,
                                        color: layer.color,
                                    });
                                    pos = tail;
                                } else {
                                    ops.push(Op::Travel { to: a });
                                    ops.push(cut(b));
                                    pos = b;
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    Toolpath { ops, rasters }
}

/// Moves around a rectangle with the laser off, to show where a job will run.
pub fn frame(bounds: kurbo::Rect) -> Toolpath {
    trace(&corners(bounds), None)
}

fn corners(b: kurbo::Rect) -> [Point; 4] {
    [
        Point::new(b.x0, b.y0),
        Point::new(b.x1, b.y0),
        Point::new(b.x1, b.y1),
        Point::new(b.x0, b.y1),
    ]
}

/// Goes around a closed loop of points. With `pointer` = (power 0–1,
/// speed mm/min) the laser stays on at that low power so the path is
/// visible on the material; otherwise it is off.
pub fn trace(points: &[Point], pointer: Option<(f64, f64)>) -> Toolpath {
    let mut ops = Vec::new();
    let Some(&first) = points.first() else {
        return Toolpath::default();
    };
    ops.push(Op::Travel { to: first });
    for &to in points[1..].iter().chain(std::iter::once(&first)) {
        ops.push(match pointer {
            Some((power, speed)) => Op::Cut {
                to,
                power,
                speed_mm_min: speed,
                color: [255, 0, 0],
            },
            None => Op::Travel { to },
        });
    }
    Toolpath {
        ops,
        ..Default::default()
    }
}

/// Rectangle frame, optionally with a pointer (see [`trace`]).
pub fn frame_box(bounds: kurbo::Rect, pointer: Option<(f64, f64)>) -> Toolpath {
    trace(&corners(bounds), pointer)
}

/// The tightest convex outline around everything the laser burns: shows
/// the real shape of a round or angled job, not just its box.
pub fn outline_points(path: &Toolpath) -> Vec<Point> {
    let mut pts: Vec<Point> = Vec::new();
    let mut pos = Point::ORIGIN;
    for op in &path.ops {
        if let Op::Cut { to, power, .. } = *op {
            if power > 0.0 {
                pts.push(pos);
                pts.push(to);
            }
        }
        pos = op.to();
    }
    convex_hull(pts)
}

/// Andrew's monotone chain; counter-clockwise, no repeated first point.
fn convex_hull(mut p: Vec<Point>) -> Vec<Point> {
    p.sort_by(|a, b| a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y)));
    p.dedup_by(|a, b| a.distance(*b) < 1e-9);
    if p.len() < 3 {
        return p;
    }
    let cross = |o: Point, a: Point, b: Point| (a - o).cross(b - o);
    let mut lower: Vec<Point> = Vec::new();
    for &q in &p {
        while lower.len() >= 2 && cross(lower[lower.len() - 2], lower[lower.len() - 1], q) <= 0.0 {
            lower.pop();
        }
        lower.push(q);
    }
    let mut upper: Vec<Point> = Vec::new();
    for &q in p.iter().rev() {
        while upper.len() >= 2 && cross(upper[upper.len() - 2], upper[upper.len() - 1], q) <= 0.0 {
            upper.pop();
        }
        upper.push(q);
    }
    lower.pop();
    upper.pop();
    lower.extend(upper);
    lower
}

/// The same toolpath moved by `by`.
pub fn translate(path: &Toolpath, by: kurbo::Vec2) -> Toolpath {
    if by == kurbo::Vec2::ZERO {
        return path.clone();
    }
    let ops = path
        .ops
        .iter()
        .map(|op| match *op {
            Op::Travel { to } => Op::Travel { to: to + by },
            Op::Cut {
                to,
                power,
                speed_mm_min,
                color,
            } => Op::Cut {
                to: to + by,
                power,
                speed_mm_min,
                color,
            },
        })
        .collect();
    Toolpath {
        ops,
        rasters: path.rasters.clone(),
    }
}

/// Where the laser first burns.
pub fn first_burn(path: &Toolpath) -> Option<Point> {
    let mut pos = Point::ORIGIN;
    for op in &path.ops {
        if let Op::Cut { power, .. } = *op {
            if power > 0.0 {
                return Some(pos);
            }
        }
        pos = op.to();
    }
    None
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

/// Groups closed outlines whose bounding boxes overlap, so a letter and its
/// holes stay together.
fn group_by_overlap(polylines: &[Polyline]) -> Vec<Vec<Polyline>> {
    let closed: Vec<&Polyline> = polylines.iter().filter(|p| p.closed).collect();
    let boxes: Vec<kurbo::Rect> = closed
        .iter()
        .map(|p| {
            p.points.iter().fold(
                kurbo::Rect::from_points(p.points[0], p.points[0]),
                |r, q| r.union_pt(*q),
            )
        })
        .collect();
    // Union-find.
    let mut parent: Vec<usize> = (0..closed.len()).collect();
    fn root(p: &mut [usize], mut i: usize) -> usize {
        while p[i] != i {
            p[i] = p[p[i]];
            i = p[i];
        }
        i
    }
    for i in 0..closed.len() {
        for j in i + 1..closed.len() {
            let (a, b) = (boxes[i], boxes[j]);
            let touch = a.x0 <= b.x1 && b.x0 <= a.x1 && a.y0 <= b.y1 && b.y0 <= a.y1;
            if touch {
                let (a, b) = (root(&mut parent, i), root(&mut parent, j));
                parent[a] = b;
            }
        }
    }
    let mut groups: std::collections::BTreeMap<usize, Vec<Polyline>> = Default::default();
    for (i, p) in closed.iter().enumerate() {
        let r = root(&mut parent, i);
        groups.entry(r).or_default().push((*p).clone());
    }
    groups.into_values().collect()
}

/// Orders groups nearest-first from `pos` (by bounding-box corner).
fn order_groups(mut groups: Vec<Vec<Polyline>>, mut pos: Point) -> Vec<Vec<Polyline>> {
    let corner = |g: &Vec<Polyline>| {
        let mut c = Point::new(f64::INFINITY, f64::INFINITY);
        for p in g {
            for q in &p.points {
                c.x = c.x.min(q.x);
                c.y = c.y.min(q.y);
            }
        }
        c
    };
    let mut out = Vec::with_capacity(groups.len());
    while !groups.is_empty() {
        let (i, _) = groups
            .iter()
            .enumerate()
            .map(|(i, g)| (i, corner(g).distance(pos)))
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .expect("non-empty");
        let g = groups.swap_remove(i);
        pos = corner(&g);
        out.push(g);
    }
    out
}

/// Fill lines at `angle_deg`: rotate the outlines so the lines are
/// horizontal, hatch, and rotate the lines back.
fn hatch_at(
    polylines: &[Polyline],
    settings: &CutSettings,
    fill: &FillSettings,
    angle_deg: f64,
) -> Vec<(Point, Point)> {
    let a = angle_deg.to_radians();
    if a.abs() < 1e-12 {
        return hatch(polylines, settings, fill.bidirectional);
    }
    let to = kurbo::Affine::rotate(-a);
    let back = kurbo::Affine::rotate(a);
    let rotated: Vec<Polyline> = polylines
        .iter()
        .map(|p| Polyline {
            points: p.points.iter().map(|q| to * *q).collect(),
            closed: p.closed,
        })
        .collect();
    hatch(&rotated, settings, fill.bidirectional)
        .into_iter()
        .map(|(p, q)| (back * p, back * q))
        .collect()
}

/// Horizontal fill lines inside the closed outlines (even-odd rule, so holes
/// in letters stay empty). With `bidirectional`, every other line runs
/// backwards to save travel.
fn hatch(
    polylines: &[Polyline],
    settings: &CutSettings,
    bidirectional: bool,
) -> Vec<(Point, Point)> {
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
            forward = !forward || !bidirectional;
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

    fn fill_doc(fill: FillSettings, offsets: &[(f64, f64)]) -> Document {
        let mut doc = doc_with_squares(offsets, LayerMode::Fill, 1);
        let id = doc.layers().next().unwrap().0;
        let l = doc.layer_mut(id).unwrap();
        l.settings.interval_mm = 1.0;
        l.fill = fill;
        doc
    }

    fn burns(tp: &Toolpath) -> Vec<(Point, Point)> {
        let mut out = Vec::new();
        let mut pos = Point::ORIGIN;
        for op in &tp.ops {
            if let Op::Cut { to, power, .. } = *op {
                if power > 0.0 {
                    out.push((pos, to));
                }
            }
            pos = op.to();
        }
        out
    }

    #[test]
    fn fill_at_90_degrees_runs_vertically() {
        let tp = plan(
            &fill_doc(
                FillSettings {
                    angle_deg: 90.0,
                    ..Default::default()
                },
                &[(0.0, 0.0)],
            ),
            &PlanOptions::default(),
        );
        let b = burns(&tp);
        assert_eq!(b.len(), 10);
        assert!(b
            .iter()
            .all(|(p, q)| (p.x - q.x).abs() < 1e-9 && (p.y - q.y).abs() > 9.0));
    }

    #[test]
    fn crosshatch_doubles_lines_and_unidirectional_keeps_direction() {
        let f = FillSettings {
            crosshatch: true,
            bidirectional: false,
            ..Default::default()
        };
        let b = burns(&plan(&fill_doc(f, &[(0.0, 0.0)]), &PlanOptions::default()));
        assert_eq!(b.len(), 20);
        let horizontal: Vec<_> = b.iter().filter(|(p, q)| (p.y - q.y).abs() < 1e-9).collect();
        assert_eq!(horizontal.len(), 10);
        assert!(
            horizontal.iter().all(|(p, q)| q.x > p.x),
            "all left to right"
        );
    }

    #[test]
    fn overscan_adds_unpowered_run_up() {
        let f = FillSettings {
            overscan_mm: 2.0,
            ..Default::default()
        };
        let tp = plan(&fill_doc(f, &[(0.0, 0.0)]), &PlanOptions::default());
        assert_eq!(tp.ops[0].to(), Point::new(-2.0, 0.5));
        assert_eq!(burns(&tp).len(), 10);
    }

    #[test]
    fn shape_by_shape_finishes_each_square_first() {
        let f = FillSettings {
            grouping: FillGrouping::ShapeByShape,
            ..Default::default()
        };
        let b = burns(&plan(
            &fill_doc(f, &[(0.0, 0.0), (20.0, 0.0)]),
            &PlanOptions::default(),
        ));
        // First 10 lines all in the first square, then the second.
        assert!(b[..10].iter().all(|(p, _)| p.x <= 10.0 + 1e-9));
        assert!(b[10..].iter().all(|(p, _)| p.x >= 20.0 - 1e-9));
        // Together: every line crosses both squares.
        let t = burns(&plan(
            &fill_doc(Default::default(), &[(0.0, 0.0), (20.0, 0.0)]),
            &PlanOptions::default(),
        ));
        assert_eq!(t.len(), 20);
        assert!(t[0].0.x < 10.0 && t[1].0.x >= 20.0 - 1e-9 || t[1].0.x < 10.0);
    }

    #[test]
    fn outline_of_a_circle_is_round_and_translate_moves_everything() {
        let mut doc = doc_with_squares(&[], LayerMode::Line, 1);
        let l = doc.layer_for_color(PALETTE[0]);
        doc.add_shape(l, kurbo::Circle::new((50.0, 50.0), 10.0).to_path(0.01))
            .unwrap();
        let tp = plan(&doc, &PlanOptions::default());
        let hull = outline_points(&tp);
        assert!(hull.len() > 8);
        assert!(hull
            .iter()
            .all(|p| (p.distance(Point::new(50.0, 50.0)) - 10.0).abs() < 0.1));
        let moved = translate(&tp, kurbo::Vec2::new(5.0, -5.0));
        assert_eq!(moved.ops.len(), tp.ops.len());
        assert_eq!(
            moved.ops[0].to(),
            tp.ops[0].to() + kurbo::Vec2::new(5.0, -5.0)
        );
        assert_eq!(first_burn(&tp), Some(tp.ops[0].to()));
    }

    #[test]
    fn pointer_frame_burns_at_low_power() {
        let tp = frame_box(Rect::new(0.0, 0.0, 10.0, 5.0), Some((0.01, 3000.0)));
        assert_eq!(tp.ops.len(), 5);
        assert!(tp.ops[1..]
            .iter()
            .all(|o| matches!(o, Op::Cut { power, .. } if (*power - 0.01).abs() < 1e-12)));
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
