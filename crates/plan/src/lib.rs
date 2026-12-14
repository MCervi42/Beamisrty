// SPDX-License-Identifier: AGPL-3.0-or-later
//! Turns a document into a firmware-neutral toolpath.
//!
//! The G-code writer, the preview and the time estimate all read the same
//! [`Toolpath`], so what the user previews is what the machine runs.

use beamistry_core::geom;
use beamistry_core::{
    AirMode, CutOptions, CutSettings, Document, FillGrouping, FillSettings, LayerMode, LineSide,
};
use kurbo::{BezPath, PathEl, Point};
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
    /// Air assist switched on (true) or off before the op at this index.
    #[serde(default)]
    pub air: Vec<(usize, bool)>,
    /// Device levels and focus offsets, before the op at this index (an
    /// index equal to the number of ops means "after the last one").
    #[serde(default)]
    pub marks: Vec<(usize, Mark)>,
}

/// Something set between layers.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub enum Mark {
    /// A device (by name) to a level, 0–1.
    Output { device: String, level: f64 },
    /// A device back to its usual level for jobs.
    Restore { device: String },
    /// Focus offset from the job's focus height, mm.
    Z(f64),
}

#[derive(Debug, Clone, Serialize)]
pub struct RasterSpan {
    pub ops: std::ops::Range<usize>,
    pub shape: beamistry_core::ShapeId,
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
    let mut air = Vec::new();
    let mut marks: Vec<(usize, Mark)> = Vec::new();
    let mut active: Vec<String> = Vec::new();
    let mut z_now = 0.0;
    let mut pos = Point::ORIGIN;

    for (id, base) in doc.layers() {
        if !base.enabled {
            continue;
        }
        // The layer's own passes, then its follow-ups (clean-up, outline…).
        for (k, layer) in base.runs().into_iter().enumerate() {
            let layer = &layer;
            // A follow-up that outlines doesn't burn the pictures again.
            let skip_images = k > 0 && layer.mode == LayerMode::Line;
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
                .filter(|_| !skip_images)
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
            let at = ops.len();
            for d in active
                .iter()
                .filter(|d| !layer.outputs.iter().any(|o| &o.device == *d))
            {
                marks.push((at, Mark::Restore { device: d.clone() }));
            }
            for o in &layer.outputs {
                marks.push((
                    at,
                    Mark::Output {
                        device: o.device.clone(),
                        level: (o.level_pct / 100.0).clamp(0.0, 1.0),
                    },
                ));
            }
            active = layer.outputs.iter().map(|o| o.device.clone()).collect();
            if (layer.z_offset_mm - z_now).abs() > 1e-9 {
                marks.push((at, Mark::Z(layer.z_offset_mm)));
                z_now = layer.z_offset_mm;
            }
            match layer.cut.air {
                AirMode::Machine => {}
                AirMode::On => air.push((ops.len(), true)),
                AirMode::Off => air.push((ops.len(), false)),
            }
            // A wide line is engraving: no kerf, tabs, lead-in or overcut on
            // each of its lines.
            let cut_opts = if layer.cut.line_width_mm > layer.cut.line_step_mm {
                CutOptions {
                    kerf_mm: 0.0,
                    tabs: 0,
                    lead_in_mm: 0.0,
                    overcut_mm: 0.0,
                    ..layer.cut
                }
            } else {
                layer.cut
            };
            let cuts = if layer.mode == LayerMode::Line {
                let paths: Vec<BezPath> = doc
                    .shapes_on(id)
                    .filter(|s| s.image.is_none())
                    .flat_map(|s| widen(&s.path, &layer.cut))
                    .collect();
                prepare_cuts(paths.iter(), &cut_opts, opts.tolerance_mm)
            } else {
                Vec::new()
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
                        for c in order_cuts(cuts.clone(), pos, layer.cut.inside_first) {
                            emit_cut(&c, &cut_opts, &cut, &mut ops, &mut pos);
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
    }
    let end = ops.len();
    for d in active {
        marks.push((end, Mark::Restore { device: d }));
    }
    if z_now.abs() > 1e-9 {
        marks.push((end, Mark::Z(0.0)));
    }
    Toolpath {
        ops,
        rasters,
        air,
        marks,
    }
}

/// One outline or line to cut, with how many closed outlines surround it.
#[derive(Debug, Clone)]
struct CutPath {
    /// For closed outlines, the first point is not repeated at the end.
    points: Vec<Point>,
    closed: bool,
    depth: usize,
}

/// Flattens the shapes of a Line layer, applies kerf compensation, and
/// works out what lies inside what.
/// A Line layer's wide line: the outline moved in and out, lines side by
/// side. Open lines get loops around them, up to half the width.
fn widen(path: &BezPath, o: &CutOptions) -> Vec<BezPath> {
    let offs = o.line_side.offsets(o.line_width_mm, o.line_step_mm);
    if offs.len() <= 1 && offs.first().is_none_or(|d| d.abs() < 1e-9) {
        return vec![path.clone()];
    }
    let f = geom::flatten(path, 0.01);
    let mut out = Vec::new();
    if !f.closed.is_empty() {
        let closed = geom::shapes_to_path(&[f
            .closed
            .iter()
            .map(|r| r.iter().map(|p| [p.x, p.y]).collect())
            .collect()]);
        // Sharp corners: every line keeps the shape's own corners, as the
        // lines of a bold letter do. Round ones drift further from the
        // shape with every line.
        for &d in &offs {
            if let Some(p) = geom::offset(&closed, d, geom::Corners::Sharp) {
                out.push(p);
            }
        }
    }
    // An open line (a single-line font, a drawn line): lines alongside it,
    // the same way, across the width.
    let centred = LineSide::Centre.offsets(o.line_width_mm, o.line_step_mm);
    for line in &f.open {
        for &d in &centred {
            let pts = offset_polyline(line, d);
            if pts.len() >= 2 {
                let mut p = BezPath::new();
                p.move_to(pts[0]);
                for q in &pts[1..] {
                    p.line_to(*q);
                }
                out.push(p);
            }
        }
    }
    out
}

/// A polyline moved sideways by `d` (+ to the left of its direction), with
/// sharp corners (cut off past four times `d`, so spikes don't shoot out).
fn offset_polyline(pts: &[Point], d: f64) -> Vec<Point> {
    let pts: Vec<Point> = pts
        .iter()
        .copied()
        .fold(Vec::new(), |mut v: Vec<Point>, p| {
            if v.last().is_none_or(|q| q.distance(p) > 1e-6) {
                v.push(p);
            }
            v
        });
    if pts.len() < 2 || d.abs() < 1e-9 {
        return pts;
    }
    let normal = |a: Point, b: Point| {
        let v = (b - a).normalize();
        kurbo::Vec2::new(-v.y, v.x)
    };
    let n = pts.len();
    let mut out = Vec::with_capacity(n);
    out.push(pts[0] + normal(pts[0], pts[1]) * d);
    for i in 1..n - 1 {
        let n1 = normal(pts[i - 1], pts[i]);
        let n2 = normal(pts[i], pts[i + 1]);
        let bis = n1 + n2;
        let len = bis.hypot();
        let cos = if len > 1e-9 { (bis / len).dot(n1) } else { 0.0 };
        if cos > 0.25 {
            out.push(pts[i] + bis / len * (d / cos));
        } else {
            // Too sharp a turn: cut the corner off.
            out.push(pts[i] + n1 * d);
            out.push(pts[i] + n2 * d);
        }
    }
    out.push(pts[n - 1] + normal(pts[n - 2], pts[n - 1]) * d);
    out
}

fn prepare_cuts<'a>(
    paths: impl Iterator<Item = &'a BezPath>,
    o: &CutOptions,
    tol: f64,
) -> Vec<CutPath> {
    let mut rings: Vec<Vec<Point>> = Vec::new();
    let mut open: Vec<Vec<Point>> = Vec::new();
    for path in paths {
        let f = geom::flatten(path, tol);
        rings.extend(f.closed);
        open.extend(f.open);
    }
    let boxes: Vec<kurbo::Rect> = rings.iter().map(|r| bbox(r)).collect();
    let depth_of = |p: Point, skip: Option<usize>, b: Option<kurbo::Rect>| {
        rings
            .iter()
            .enumerate()
            .filter(|(j, r)| {
                Some(*j) != skip
                    && b.is_none_or(|b| {
                        boxes[*j].contains(Point::new(b.x0, b.y0))
                            && boxes[*j].contains(Point::new(b.x1, b.y1))
                    })
                    && geom::point_in(r, p)
            })
            .count()
    };
    let mut out: Vec<CutPath> = Vec::new();
    for (i, r) in rings.iter().enumerate() {
        let depth = depth_of(r[0], Some(i), Some(boxes[i]));
        if o.kerf_mm > 0.0 {
            // Outlines of parts move out, holes move in: either way, away
            // from the material that's kept.
            let mut one = BezPath::new();
            one.move_to(r[0]);
            for p in &r[1..] {
                one.line_to(*p);
            }
            one.close_path();
            let d = if depth % 2 == 0 {
                o.kerf_mm / 2.0
            } else {
                -o.kerf_mm / 2.0
            };
            match geom::offset(&one, d, geom::Corners::Round) {
                Some(moved) => {
                    for m in geom::flatten(&moved, tol).closed {
                        out.push(CutPath {
                            points: m,
                            closed: true,
                            depth,
                        });
                    }
                    continue;
                }
                None if depth % 2 == 1 => continue, // a hole smaller than the beam
                None => {}
            }
        }
        out.push(CutPath {
            points: r.clone(),
            closed: true,
            depth,
        });
    }
    out.extend(open.into_iter().map(|l| CutPath {
        depth: depth_of(l[0], None, None),
        points: l,
        closed: false,
    }));
    out
}

fn bbox(pts: &[Point]) -> kurbo::Rect {
    pts.iter()
        .fold(kurbo::Rect::from_points(pts[0], pts[0]), |b, p| {
            b.union_pt(*p)
        })
}

/// Inside-first (deepest first), nearest-neighbour within each level.
/// Closed outlines start at their point nearest to the laser.
fn order_cuts(cuts: Vec<CutPath>, mut pos: Point, inside_first: bool) -> Vec<CutPath> {
    let max = if inside_first {
        cuts.iter().map(|c| c.depth).max().unwrap_or(0)
    } else {
        0
    };
    let mut levels: Vec<Vec<CutPath>> = vec![Vec::new(); max + 1];
    for c in cuts {
        let d = if inside_first { c.depth } else { 0 };
        levels[max - d].push(c);
    }
    let mut out = Vec::new();
    for mut level in levels {
        while !level.is_empty() {
            let mut best = (0, 0usize, false, f64::INFINITY);
            for (i, c) in level.iter().enumerate() {
                if c.closed {
                    for (k, p) in c.points.iter().enumerate() {
                        let d = pos.distance(*p);
                        if d < best.3 {
                            best = (i, k, false, d);
                        }
                    }
                } else {
                    let (a, b) = (c.points[0], *c.points.last().expect("2+ points"));
                    if pos.distance(a) < best.3 {
                        best = (i, 0, false, pos.distance(a));
                    }
                    if pos.distance(b) < best.3 {
                        best = (i, 0, true, pos.distance(b));
                    }
                }
            }
            let mut c = level.swap_remove(best.0);
            if c.closed {
                c.points.rotate_left(best.1);
                pos = c.points[0];
            } else {
                if best.2 {
                    c.points.reverse();
                }
                pos = *c.points.last().expect("2+ points");
            }
            out.push(c);
        }
    }
    out
}

/// The point `s` mm along a polyline, and the index of the segment it's on.
fn along(pts: &[Point], mut s: f64) -> (Point, usize) {
    for i in 0..pts.len() - 1 {
        let l = pts[i].distance(pts[i + 1]);
        if s <= l {
            let t = if l > 0.0 { s / l } else { 0.0 };
            return (pts[i].lerp(pts[i + 1], t), i);
        }
        s -= l;
    }
    (*pts.last().expect("points"), pts.len() - 2)
}

/// The part of a polyline between `a` and `b` mm along it.
fn span(pts: &[Point], a: f64, b: f64) -> Vec<Point> {
    let (pa, ia) = along(pts, a);
    let (pb, ib) = along(pts, b);
    let mut out = vec![pa];
    out.extend(pts[ia + 1..=ib].iter().copied());
    out.push(pb);
    out.dedup_by(|x, y| x.distance(*y) < 1e-9);
    out
}

fn emit_cut(
    c: &CutPath,
    o: &CutOptions,
    cut: &impl Fn(Point) -> Op,
    ops: &mut Vec<Op>,
    pos: &mut Point,
) {
    if !c.closed {
        ops.push(Op::Travel { to: c.points[0] });
        ops.extend(c.points[1..].iter().map(|&p| cut(p)));
        *pos = *c.points.last().expect("2+ points");
        return;
    }
    let mut ring = c.points.clone();
    if o.lead_in_mm > 0.0 && ring.len() >= 2 {
        // Start in the middle of the first side, away from corners.
        let mid = ring[0].midpoint(ring[1]);
        ring.insert(1, mid);
        ring.rotate_left(1);
    }
    ring.push(ring[0]);
    let perim: f64 = ring.windows(2).map(|w| w[0].distance(w[1])).sum();
    // The waste side: outside a part's outline, inside a hole.
    let lead_from = |at: Point, next: Point| -> Option<Point> {
        if o.lead_in_mm <= 0.0 {
            return None;
        }
        let d = (next - at).normalize();
        if !d.is_finite() {
            return None;
        }
        let mut n = kurbo::Vec2::new(-d.y, d.x);
        let probe = at.midpoint(next) + n * 0.01;
        let inside = geom::point_in(&c.points, probe);
        let want_inside = c.depth % 2 == 1;
        if inside != want_inside {
            n = -n;
        }
        Some(at + n * o.lead_in_mm)
    };
    let tabs = if c.depth.is_multiple_of(2) { o.tabs } else { 0 };
    let tab_w = o.tab_width_mm.max(0.0);
    if tabs > 0 && tab_w > 0.0 && perim > tabs as f64 * tab_w * 2.0 {
        // Cut between the tabs; tabs sit in the middle of equal stretches.
        let step = perim / tabs as f64;
        for k in 0..tabs {
            let a = k as f64 * step + tab_w / 2.0;
            let b = (k + 1) as f64 * step - tab_w / 2.0;
            let piece = span(&ring, a, b);
            if piece.len() < 2 {
                continue;
            }
            match (k, lead_from(piece[0], piece[1])) {
                (0, Some(l)) => {
                    ops.push(Op::Travel { to: l });
                    ops.push(cut(piece[0]));
                }
                _ => ops.push(Op::Travel { to: piece[0] }),
            }
            ops.extend(piece[1..].iter().map(|&p| cut(p)));
            *pos = *piece.last().expect("2+ points");
        }
        return;
    }
    match lead_from(ring[0], ring[1]) {
        Some(l) => {
            ops.push(Op::Travel { to: l });
            ops.push(cut(ring[0]));
        }
        None => ops.push(Op::Travel { to: ring[0] }),
    }
    ops.extend(ring[1..].iter().map(|&p| cut(p)));
    *pos = ring[0];
    if o.overcut_mm > 0.0 {
        let extra = span(&ring, 0.0, o.overcut_mm.min(perim));
        ops.extend(extra[1..].iter().map(|&p| cut(p)));
        *pos = *extra.last().expect("2+ points");
    }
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
        air: path.air.clone(),
        marks: path.marks.clone(),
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
            .as_chunks::<2>()
            .0
            .iter()
            .filter(|[a, b]| b - a > 1e-6)
            .map(|[a, b]| (Point::new(*a, y), Point::new(*b, y)))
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
    use beamistry_core::PALETTE;
    use kurbo::{Rect, Shape};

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
    fn wide_lines_are_lines_side_by_side() {
        use beamistry_core::LineSide;
        let mut doc = doc_with_squares(&[(0.0, 0.0)], LayerMode::Line, 1);
        let l = doc.layers().next().unwrap().0;
        let c = &mut doc.layer_mut(l).unwrap().cut;
        c.line_width_mm = 1.0;
        c.line_step_mm = 0.25;
        let travels = |doc: &Document| count(&plan(doc, &PlanOptions::default()), false);
        // Four rings, from 0.375 mm inside to 0.375 mm outside.
        assert_eq!(travels(&doc), 4);
        let tp = plan(&doc, &PlanOptions::default());
        let b = beamistry_core::geom::flatten(
            &{
                let mut p = BezPath::new();
                for o in &tp.ops {
                    let (Op::Cut { to, .. } | Op::Travel { to }) = o;
                    if p.elements().is_empty() {
                        p.move_to(*to)
                    } else {
                        p.line_to(*to)
                    }
                }
                p
            },
            0.01,
        );
        let all: Vec<Point> = b.open.into_iter().chain(b.closed).flatten().collect();
        let max = all.iter().map(|p| p.x).fold(f64::MIN, f64::max);
        let min = all.iter().map(|p| p.x).fold(f64::MAX, f64::min);
        assert!(
            (max - 10.375).abs() < 0.02 && (min + 0.375).abs() < 0.02,
            "{min} {max}"
        );
        // Outside: the inner ring is the drawn square.
        doc.layer_mut(l).unwrap().cut.line_side = LineSide::Outside;
        assert_eq!(
            LineSide::Outside.offsets(1.0, 0.25),
            vec![0.0, 0.25, 0.5, 0.75]
        );
        assert_eq!(travels(&doc), 4);
        // No more than a step: one line.
        assert_eq!(LineSide::Centre.offsets(0.1, 0.25), vec![0.0]);
    }

    #[test]
    fn open_lines_widen_alongside_themselves() {
        let line = [
            Point::new(0.0, 0.0),
            Point::new(10.0, 0.0),
            Point::new(10.0, 10.0),
        ];
        let left = super::offset_polyline(&line, 0.5);
        // Same direction, half a millimetre to the left, a sharp corner.
        assert_eq!(left.len(), 3);
        assert!((left[0] - Point::new(0.0, 0.5)).hypot() < 1e-9);
        assert!((left[1] - Point::new(9.5, 0.5)).hypot() < 1e-9);
        assert!((left[2] - Point::new(9.5, 10.0)).hypot() < 1e-9);
        let right = super::offset_polyline(&line, -0.5);
        assert!((right[1] - Point::new(10.5, -0.5)).hypot() < 1e-9);
    }

    #[test]
    fn follow_ups_run_after_the_layer_with_their_own_settings() {
        use beamistry_core::FollowUp;
        let mut doc = doc_with_squares(&[(0.0, 0.0)], LayerMode::Fill, 1);
        let base = plan(&doc, &PlanOptions::default());
        let id = doc.layers().next().unwrap().0;
        let layer = doc.layer_mut(id).unwrap();
        layer.cut.kerf_mm = 0.5;
        layer.cut.tabs = 3;
        layer.follow_ups = vec![
            FollowUp::clean_up(),
            FollowUp::outline(),
            FollowUp {
                enabled: false,
                ..FollowUp::polish()
            },
        ];
        let tp = plan(&doc, &PlanOptions::default());
        // The engraving first, exactly as before.
        assert_eq!(tp.ops[..base.ops.len()], base.ops[..]);
        let after = &tp.ops[base.ops.len()..];
        let powers: Vec<f64> = after
            .iter()
            .filter_map(|o| match o {
                Op::Cut { power, .. } if *power > 0.0 => Some(*power),
                _ => None,
            })
            .collect();
        // Clean-up at 10 %, at right angles: 10 mm square, 0.2 mm apart.
        let clean = powers.iter().filter(|p| (**p - 0.10).abs() < 1e-9).count();
        assert!((45..=55).contains(&clean), "{clean}");
        // Then the outline at 30 %: four sides, no tabs or kerf.
        let outline: Vec<_> = after
            .iter()
            .filter(|o| matches!(o, Op::Cut { power, .. } if (*power - 0.30).abs() < 1e-9))
            .collect();
        assert_eq!(outline.len(), 4);
        // The switched-off polish adds nothing.
        assert!(powers
            .iter()
            .all(|p| (*p - 0.10).abs() < 1e-9 || (*p - 0.30).abs() < 1e-9));
        // Air on for the clean-up only.
        assert!(tp.air.iter().any(|(i, on)| *i == base.ops.len() && *on));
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
    use beamistry_core::{primitives, PALETTE};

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

#[cfg(test)]
mod cut_options {
    use super::*;
    use beamistry_core::PALETTE;
    use kurbo::{Rect, Shape};

    /// A 40 mm square part with a 10 mm square hole.
    fn part(o: CutOptions) -> Toolpath {
        let mut doc = Document::new();
        let l = doc.layer_for_color(PALETTE[0]);
        doc.layer_mut(l).unwrap().cut = o;
        doc.add_shape(l, Rect::new(0.0, 0.0, 40.0, 40.0).to_path(0.1))
            .unwrap();
        doc.add_shape(l, Rect::new(15.0, 15.0, 25.0, 25.0).to_path(0.1))
            .unwrap();
        plan(&doc, &PlanOptions::default())
    }

    fn cut_points(tp: &Toolpath) -> Vec<Point> {
        tp.ops
            .iter()
            .filter(|o| matches!(o, Op::Cut { .. }))
            .map(|o| o.to())
            .collect()
    }

    #[test]
    fn hole_is_cut_before_the_outline() {
        let tp = part(CutOptions::default());
        let first = cut_points(&tp)[0];
        assert!(
            (15.0..=25.0).contains(&first.x) && (15.0..=25.0).contains(&first.y),
            "{first:?}"
        );
        let tp = part(CutOptions {
            inside_first: false,
            ..Default::default()
        });
        // Starting from 0,0 the outline is nearer, so it goes first.
        let first = cut_points(&tp)[0];
        assert!(!(15.0..=25.0).contains(&first.x) || !(15.0..=25.0).contains(&first.y));
    }

    #[test]
    fn kerf_grows_parts_and_shrinks_holes() {
        let tp = part(CutOptions {
            kerf_mm: 0.2,
            ..Default::default()
        });
        let pts = cut_points(&tp);
        let max_x = pts.iter().map(|p| p.x).fold(f64::MIN, f64::max);
        assert!((max_x - 40.1).abs() < 0.01, "{max_x}");
        let hole_max = pts
            .iter()
            .filter(|p| p.x < 30.0 && p.y < 30.0 && p.x > 10.0 && p.y > 10.0)
            .map(|p| p.x)
            .fold(f64::MIN, f64::max);
        assert!((hole_max - 24.9).abs() < 0.01, "{hole_max}");
    }

    #[test]
    fn tabs_leave_gaps_on_outlines_only() {
        let tp = part(CutOptions {
            tabs: 4,
            tab_width_mm: 2.0,
            ..Default::default()
        });
        // Hole: 1 travel. Outline: 4 pieces, 4 travels.
        let travels = tp
            .ops
            .iter()
            .filter(|o| matches!(o, Op::Travel { .. }))
            .count();
        assert_eq!(travels, 5);
        let cut_len: f64 = {
            let mut pos = Point::ORIGIN;
            let mut len = 0.0;
            for o in &tp.ops {
                if let Op::Cut { to, .. } = o {
                    len += pos.distance(*to);
                }
                pos = o.to();
            }
            len
        };
        assert!((cut_len - (160.0 - 8.0 + 40.0)).abs() < 0.01, "{cut_len}");
    }

    #[test]
    fn lead_in_starts_on_the_waste_side_and_overcut_goes_past() {
        let tp = part(CutOptions {
            lead_in_mm: 2.0,
            overcut_mm: 1.0,
            inside_first: true,
            ..Default::default()
        });
        let travels: Vec<Point> = tp
            .ops
            .iter()
            .filter_map(|o| match o {
                Op::Travel { to } => Some(*to),
                _ => None,
            })
            .collect();
        // Hole first: the lead-in starts inside the hole.
        let h = travels[0];
        assert!(
            h.x > 15.0 && h.x < 25.0 && h.y > 15.0 && h.y < 25.0,
            "{h:?}"
        );
        // Outline: the lead-in starts outside the part.
        let o = travels[1];
        assert!(o.x < 0.0 || o.y < 0.0 || o.x > 40.0 || o.y > 40.0, "{o:?}");
        let cuts = cut_points(&tp);
        assert!(cuts.len() > 10);
    }

    #[test]
    fn air_marks_follow_layers() {
        let mut doc = Document::new();
        let l = doc.layer_for_color(PALETTE[0]);
        doc.layer_mut(l).unwrap().cut.air = AirMode::On;
        doc.add_shape(l, Rect::new(0.0, 0.0, 5.0, 5.0).to_path(0.1))
            .unwrap();
        let tp = plan(&doc, &PlanOptions::default());
        assert_eq!(tp.air, vec![(0, true)]);
        let moved = translate(&tp, kurbo::Vec2::new(1.0, 1.0));
        assert_eq!(moved.air, tp.air);
    }
}
