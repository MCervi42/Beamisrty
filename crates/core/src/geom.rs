// SPDX-License-Identifier: AGPL-3.0-or-later
//! Shape geometry: booleans (union, subtract, intersect, exclude), offsets,
//! containment and simplification.
//!
//! Curves are flattened to short lines first (0.01 mm by default), which is
//! far finer than any laser spot.

use i_overlay::core::fill_rule::FillRule;
use i_overlay::core::overlay_rule::OverlayRule;
use i_overlay::float::simplify::SimplifyShape;
use i_overlay::float::single::SingleFloatOverlay;
use i_overlay::mesh::float::outline::offset::OutlineOffset;
use i_overlay::mesh::float::stroke::offset::StrokeOffset;
use i_overlay::mesh::float::style::{LineCap, LineJoin, OutlineStyle, StrokeStyle};
use kurbo::{BezPath, PathEl, Point};
use serde::{Deserialize, Serialize};

/// Default flattening tolerance, mm.
pub const TOLERANCE: f64 = 0.01;

type Contour = Vec<[f64; 2]>;
type Shapes = Vec<Vec<Contour>>;

/// A path split into closed outlines and open lines.
#[derive(Debug, Clone, Default)]
pub struct Flat {
    pub closed: Vec<Vec<Point>>,
    pub open: Vec<Vec<Point>>,
}

/// Splits a path into subpaths and replaces curves with short lines. A
/// subpath counts as closed if it has a close command or its ends meet.
pub fn flatten(path: &BezPath, tolerance: f64) -> Flat {
    let mut out = Flat::default();
    let mut cur: Vec<Point> = Vec::new();
    let finish = |pts: &mut Vec<Point>, closed: bool, out: &mut Flat| {
        if pts.len() >= 2 {
            let meet = pts.len() > 2 && pts[0].distance(pts[pts.len() - 1]) < 1e-3;
            let mut p = std::mem::take(pts);
            if closed || meet {
                if p.len() > 1 && p[0].distance(p[p.len() - 1]) < 1e-9 {
                    p.pop();
                }
                if p.len() >= 3 {
                    out.closed.push(p);
                }
            } else {
                out.open.push(p);
            }
        } else {
            pts.clear();
        }
    };
    kurbo::flatten(path.iter(), tolerance, |el| match el {
        PathEl::MoveTo(p) => {
            finish(&mut cur, false, &mut out);
            cur.push(p);
        }
        PathEl::LineTo(p) => {
            if cur.last().is_none_or(|l| l.distance(p) > 1e-9) {
                cur.push(p)
            }
        }
        PathEl::ClosePath => finish(&mut cur, true, &mut out),
        _ => {}
    });
    finish(&mut cur, false, &mut out);
    out
}

fn to_contour(pts: &[Point]) -> Contour {
    pts.iter().map(|p| [p.x, p.y]).collect()
}

/// The filled area of a path (even-odd, so holes in letters stay holes),
/// normalized: outer outlines counter-clockwise, holes clockwise.
fn region(path: &BezPath, tolerance: f64) -> Shapes {
    let f = flatten(path, tolerance);
    let contours: Vec<Contour> = f.closed.iter().map(|c| to_contour(c)).collect();
    if contours.is_empty() {
        return Vec::new();
    }
    contours.simplify_shape(FillRule::EvenOdd)
}

fn flat_contours(shapes: &Shapes) -> Vec<Contour> {
    shapes.iter().flatten().cloned().collect()
}

/// Shapes back to a path: one closed subpath per outline.
pub fn shapes_to_path(shapes: &[Vec<Vec<[f64; 2]>>]) -> BezPath {
    let mut p = BezPath::new();
    for shape in shapes {
        for c in shape {
            if c.len() < 3 {
                continue;
            }
            p.move_to((c[0][0], c[0][1]));
            for q in &c[1..] {
                p.line_to((q[0], q[1]));
            }
            p.close_path();
        }
    }
    p
}

/// Everything covered by any of the polygons (all turning the same way),
/// as outlines with holes.
pub fn union_polygons(polys: &[Vec<[f64; 2]>]) -> BezPath {
    if polys.is_empty() {
        return BezPath::new();
    }
    let shapes = polys.to_vec().simplify_shape(FillRule::NonZero);
    shapes_to_path(&shapes)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum BoolOp {
    /// Everything covered by any shape (weld).
    Union,
    /// The first shape minus all the others.
    Subtract,
    /// Only where all shapes overlap.
    Intersect,
    /// Where an odd number of shapes overlap: overlaps become holes.
    Exclude,
}

impl BoolOp {
    pub fn label(self) -> &'static str {
        match self {
            BoolOp::Union => "Weld (union)",
            BoolOp::Subtract => "Subtract",
            BoolOp::Intersect => "Intersect",
            BoolOp::Exclude => "Exclude overlaps",
        }
    }
}

/// Combines closed shapes. `paths[0]` is the base for [`BoolOp::Subtract`].
/// Open lines are ignored. Returns None when nothing is left.
pub fn boolean(paths: &[&BezPath], op: BoolOp) -> Option<BezPath> {
    let regions: Vec<Shapes> = paths
        .iter()
        .map(|p| region(p, TOLERANCE))
        .filter(|r| !r.is_empty())
        .collect();
    if regions.is_empty() {
        return None;
    }
    let mut acc: Shapes = regions[0].clone();
    for r in &regions[1..] {
        let a = flat_contours(&acc);
        let b = flat_contours(r);
        let rule = match op {
            BoolOp::Union => OverlayRule::Union,
            BoolOp::Subtract => OverlayRule::Difference,
            BoolOp::Intersect => OverlayRule::Intersect,
            BoolOp::Exclude => OverlayRule::Xor,
        };
        acc = a.overlay(&b, rule, FillRule::NonZero);
        if acc.is_empty() && op != BoolOp::Exclude {
            if op == BoolOp::Union {
                continue;
            }
            return None;
        }
    }
    let path = shapes_to_path(&acc);
    (!path.elements().is_empty()).then_some(path)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Corners {
    /// Rounded corners: the true offset, best for cutting.
    #[default]
    Round,
    /// Sharp corners, extended.
    Sharp,
    /// Corners cut off flat.
    Bevel,
}

fn join(c: Corners) -> LineJoin<f64> {
    match c {
        Corners::Round => LineJoin::Round(0.05),
        Corners::Sharp => LineJoin::Miter(0.1 * std::f64::consts::PI),
        Corners::Bevel => LineJoin::Bevel,
    }
}

/// Grows (positive `distance`) or shrinks (negative) the filled area of a
/// path. Holes move the other way, as they should. Open lines become a
/// closed outline around the line, `|distance|` on each side.
pub fn offset(path: &BezPath, distance: f64, corners: Corners) -> Option<BezPath> {
    if distance.abs() < 1e-6 {
        return Some(path.clone());
    }
    let reg = region(path, TOLERANCE);
    let mut out: Shapes = Vec::new();
    if !reg.is_empty() {
        let style = OutlineStyle::new(distance).line_join(join(corners));
        out.extend(reg.outline(&style));
    }
    let f = flatten(path, TOLERANCE);
    for line in &f.open {
        let style = StrokeStyle::new(2.0 * distance.abs())
            .line_join(join(corners))
            .start_cap(if corners == Corners::Round {
                LineCap::Round(0.05)
            } else {
                LineCap::Butt
            })
            .end_cap(if corners == Corners::Round {
                LineCap::Round(0.05)
            } else {
                LineCap::Butt
            });
        out.extend(to_contour(line).stroke(style, false));
    }
    if out.is_empty() {
        return None;
    }
    // Overlapping results (several shapes, open lines) merge into one.
    let merged = flat_contours(&out).simplify_shape(FillRule::NonZero);
    let path = shapes_to_path(&merged);
    (!path.elements().is_empty()).then_some(path)
}

/// Signed area of a closed polyline: positive when counter-clockwise.
pub fn signed_area(c: &[Point]) -> f64 {
    let n = c.len();
    let mut a = 0.0;
    for i in 0..n {
        let (p, q) = (c[i], c[(i + 1) % n]);
        a += p.x * q.y - q.x * p.y;
    }
    a / 2.0
}

/// True if `p` is inside the closed polyline `c` (even-odd).
pub fn point_in(c: &[Point], p: Point) -> bool {
    let mut inside = false;
    let n = c.len();
    let mut j = n.wrapping_sub(1);
    for i in 0..n {
        let (a, b) = (c[i], c[j]);
        if (a.y > p.y) != (b.y > p.y) && p.x < (b.x - a.x) * (p.y - a.y) / (b.y - a.y) + a.x {
            inside = !inside;
        }
        j = i;
    }
    inside
}

/// Douglas–Peucker: drops points closer than `eps` to the simplified line.
pub fn simplify(points: &[Point], eps: f64) -> Vec<Point> {
    if points.len() < 3 {
        return points.to_vec();
    }
    let mut keep = vec![false; points.len()];
    keep[0] = true;
    keep[points.len() - 1] = true;
    let mut stack = vec![(0usize, points.len() - 1)];
    while let Some((a, b)) = stack.pop() {
        let (pa, pb) = (points[a], points[b]);
        let d = pb - pa;
        let len = d.hypot();
        let mut best = (0.0, 0usize);
        for (i, &p) in points.iter().enumerate().take(b).skip(a + 1) {
            let dist = if len < 1e-12 {
                p.distance(pa)
            } else {
                ((p - pa).cross(d)).abs() / len
            };
            if dist > best.0 {
                best = (dist, i);
            }
        }
        if best.0 > eps {
            keep[best.1] = true;
            stack.push((a, best.1));
            stack.push((best.1, b));
        }
    }
    points
        .iter()
        .zip(keep)
        .filter(|(_, k)| *k)
        .map(|(p, _)| *p)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use kurbo::{Rect, Shape};

    fn area(p: &BezPath) -> f64 {
        flatten(p, TOLERANCE)
            .closed
            .iter()
            .map(|c| signed_area(c))
            .sum::<f64>()
            .abs()
    }

    fn sq(x: f64, y: f64, s: f64) -> BezPath {
        Rect::new(x, y, x + s, y + s).to_path(0.01)
    }

    #[test]
    fn booleans_of_two_squares() {
        let (a, b) = (sq(0.0, 0.0, 10.0), sq(5.0, 5.0, 10.0));
        let u = boolean(&[&a, &b], BoolOp::Union).unwrap();
        assert!((area(&u) - 175.0).abs() < 1e-6);
        let s = boolean(&[&a, &b], BoolOp::Subtract).unwrap();
        assert!((area(&s) - 75.0).abs() < 1e-6);
        let i = boolean(&[&a, &b], BoolOp::Intersect).unwrap();
        assert!((area(&i) - 25.0).abs() < 1e-6);
        let x = boolean(&[&a, &b], BoolOp::Exclude).unwrap();
        assert!((area(&x).abs() - 150.0).abs() < 1e-6, "{}", area(&x));
        assert!(boolean(&[&a, &sq(50.0, 50.0, 1.0)], BoolOp::Intersect).is_none());
    }

    #[test]
    fn subtract_makes_a_hole() {
        let (a, b) = (sq(0.0, 0.0, 10.0), sq(3.0, 3.0, 4.0));
        let s = boolean(&[&a, &b], BoolOp::Subtract).unwrap();
        let f = flatten(&s, TOLERANCE);
        assert_eq!(f.closed.len(), 2, "outline and hole");
        // Shrinking the result grows the hole and shrinks the outline.
        let o = offset(&s, -1.0, Corners::Sharp).unwrap();
        assert!((area(&o) - (64.0 - 36.0)).abs() < 1e-3, "{}", area(&o));
    }

    #[test]
    fn offsets_grow_and_shrink() {
        let a = sq(0.0, 0.0, 10.0);
        let g = offset(&a, 1.0, Corners::Sharp).unwrap();
        assert!((area(&g) - 144.0).abs() < 1e-3);
        let r = offset(&a, 1.0, Corners::Round).unwrap();
        let expect = 100.0 + 40.0 + std::f64::consts::PI;
        assert!((area(&r) - expect).abs() < 0.1, "{}", area(&r));
        let s = offset(&a, -2.0, Corners::Sharp).unwrap();
        assert!((area(&s) - 36.0).abs() < 1e-3);
        assert!(
            offset(&a, -6.0, Corners::Sharp).is_none(),
            "shrunk to nothing"
        );
        // An open line becomes an outline around it.
        let mut l = BezPath::new();
        l.move_to((0.0, 0.0));
        l.line_to((10.0, 0.0));
        let o = offset(&l, 0.5, Corners::Bevel).unwrap();
        assert!((area(&o) - 10.0).abs() < 1e-3);
    }

    #[test]
    fn containment_and_simplify() {
        let c = vec![
            Point::new(0.0, 0.0),
            Point::new(10.0, 0.0),
            Point::new(10.0, 10.0),
            Point::new(0.0, 10.0),
        ];
        assert!(point_in(&c, Point::new(5.0, 5.0)));
        assert!(!point_in(&c, Point::new(15.0, 5.0)));
        assert!(signed_area(&c) > 0.0);
        let line: Vec<Point> = (0..=10)
            .map(|i| Point::new(i as f64, 0.001 * (i % 2) as f64))
            .collect();
        assert_eq!(simplify(&line, 0.01).len(), 2);
    }
}
