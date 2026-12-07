// SPDX-License-Identifier: GPL-3.0-or-later
//! Binary masks: painting Gerber primitives, distance transforms, and
//! tracing mask outlines back into closed paths.

use crate::gerber::{Layer, Polarity, Prim};
use kurbo::{BezPath, Point, Rect};

/// A grid of on/off pixels over an area of the board. Row 0 is the bottom.
#[derive(Debug, Clone)]
pub struct Mask {
    pub w: usize,
    pub h: usize,
    /// Pixel size in mm.
    pub res: f64,
    /// World position of the bottom-left corner of pixel (0, 0).
    pub origin: Point,
    pub data: Vec<bool>,
}

impl Mask {
    pub fn new(area: Rect, res: f64) -> Self {
        let w = ((area.width() / res).ceil() as usize).max(1);
        let h = ((area.height() / res).ceil() as usize).max(1);
        Self {
            w,
            h,
            res,
            origin: area.origin(),
            data: vec![false; w * h],
        }
    }

    pub fn same_size(&self) -> Self {
        Self {
            data: vec![false; self.w * self.h],
            ..self.clone()
        }
    }

    #[inline]
    pub fn get(&self, x: usize, y: usize) -> bool {
        self.data[y * self.w + x]
    }

    pub fn count(&self) -> usize {
        self.data.iter().filter(|&&b| b).count()
    }

    /// Area of the set pixels, mm².
    pub fn area(&self) -> f64 {
        self.count() as f64 * self.res * self.res
    }

    fn center_y(&self, row: usize) -> f64 {
        self.origin.y + (row as f64 + 0.5) * self.res
    }

    /// Sets pixels whose centres lie in [x0, x1) on `row`.
    fn span(&mut self, row: usize, x0: f64, x1: f64, value: bool) {
        let a = ((x0 - self.origin.x) / self.res - 0.5).ceil().max(0.0) as usize;
        let b = (((x1 - self.origin.x) / self.res - 0.5).ceil()).min(self.w as f64);
        if b <= 0.0 {
            return;
        }
        let b = b as usize;
        if a < b {
            self.data[row * self.w + a..row * self.w + b].fill(value);
        }
    }

    fn rows(&self, y0: f64, y1: f64) -> std::ops::Range<usize> {
        let a = ((y0 - self.origin.y) / self.res - 0.5).ceil().max(0.0) as usize;
        let b = (((y1 - self.origin.y) / self.res - 0.5).ceil()).clamp(0.0, self.h as f64) as usize;
        a..b.max(a)
    }

    pub fn paint_circle(&mut self, c: Point, r: f64, value: bool) {
        for row in self.rows(c.y - r, c.y + r + 1e-9) {
            let dy = self.center_y(row) - c.y;
            let d = r * r - dy * dy;
            if d >= 0.0 {
                let hw = d.sqrt();
                self.span(row, c.x - hw, c.x + hw, value);
            }
        }
    }

    /// Fills a polygon (even-odd).
    pub fn paint_polygon(&mut self, pts: &[Point], value: bool) {
        if pts.len() < 3 {
            return;
        }
        let (mut y0, mut y1) = (f64::INFINITY, f64::NEG_INFINITY);
        for p in pts {
            y0 = y0.min(p.y);
            y1 = y1.max(p.y);
        }
        let mut xs = Vec::new();
        for row in self.rows(y0, y1) {
            let y = self.center_y(row);
            xs.clear();
            for i in 0..pts.len() {
                let (a, b) = (pts[i], pts[(i + 1) % pts.len()]);
                if (a.y > y) != (b.y > y) {
                    xs.push(a.x + (y - a.y) / (b.y - a.y) * (b.x - a.x));
                }
            }
            xs.sort_by(f64::total_cmp);
            for pair in xs.chunks_exact(2) {
                self.span(row, pair[0], pair[1], value);
            }
        }
    }

    pub fn paint_capsule(&mut self, a: Point, b: Point, r: f64, value: bool) {
        self.paint_circle(a, r, value);
        self.paint_circle(b, r, value);
        let d = b - a;
        let len = d.hypot();
        if len > 1e-9 {
            let n = kurbo::Vec2::new(-d.y, d.x) * (r / len);
            self.paint_polygon(&[a + n, b + n, b - n, a - n], value);
        }
    }

    /// Paints a Gerber layer: dark primitives set pixels, clear ones reset them.
    pub fn paint_layer(&mut self, layer: &Layer) {
        for (prim, pol) in &layer.prims {
            let v = *pol == Polarity::Dark;
            match prim {
                Prim::Circle { c, r } => self.paint_circle(*c, *r, v),
                Prim::Capsule { a, b, r } => self.paint_capsule(*a, *b, *r, v),
                Prim::Polygon(p) => self.paint_polygon(p, v),
            }
        }
    }

    /// Fills enclosed areas: everything not reachable from the border
    /// without crossing a set pixel becomes set. Turns a drawn board outline
    /// into the board area.
    pub fn fill_enclosed(&mut self) {
        let mut outside = vec![false; self.w * self.h];
        let mut stack: Vec<usize> = Vec::new();
        let push = |i: usize, stack: &mut Vec<usize>, outside: &mut Vec<bool>, data: &Vec<bool>| {
            if !data[i] && !outside[i] {
                outside[i] = true;
                stack.push(i);
            }
        };
        for x in 0..self.w {
            push(x, &mut stack, &mut outside, &self.data);
            push(
                (self.h - 1) * self.w + x,
                &mut stack,
                &mut outside,
                &self.data,
            );
        }
        for y in 0..self.h {
            push(y * self.w, &mut stack, &mut outside, &self.data);
            push(
                y * self.w + self.w - 1,
                &mut stack,
                &mut outside,
                &self.data,
            );
        }
        while let Some(i) = stack.pop() {
            let (x, y) = (i % self.w, i / self.w);
            if x > 0 {
                push(i - 1, &mut stack, &mut outside, &self.data);
            }
            if x + 1 < self.w {
                push(i + 1, &mut stack, &mut outside, &self.data);
            }
            if y > 0 {
                push(i - self.w, &mut stack, &mut outside, &self.data);
            }
            if y + 1 < self.h {
                push(i + self.w, &mut stack, &mut outside, &self.data);
            }
        }
        for (d, o) in self.data.iter_mut().zip(outside) {
            *d = !o;
        }
    }

    /// Distance in mm from every pixel centre to the nearest set pixel
    /// centre (exact Euclidean, Felzenszwalb & Huttenlocher).
    pub fn distance_to_set(&self) -> Vec<f32> {
        edt(self.w, self.h, |i| self.data[i], self.res)
    }

    /// Distance in mm from every pixel to the nearest unset pixel.
    pub fn distance_to_unset(&self) -> Vec<f32> {
        edt(self.w, self.h, |i| !self.data[i], self.res)
    }

    /// Traces the outlines of the set pixels as closed paths in world mm.
    /// Filling them with the even-odd rule reproduces the mask exactly.
    pub fn contours(&self) -> Vec<BezPath> {
        trace(self)
    }
}

const INF: f32 = 1e20;

fn edt(w: usize, h: usize, seed: impl Fn(usize) -> bool, res: f64) -> Vec<f32> {
    let mut f: Vec<f32> = (0..w * h)
        .map(|i| if seed(i) { 0.0 } else { INF })
        .collect();
    let n = w.max(h);
    let mut buf = vec![0f32; n];
    let mut out = vec![0f32; n];
    let mut v = vec![0usize; n];
    let mut z = vec![0f32; n + 1];
    // Columns, then rows: squared distances in pixels.
    for x in 0..w {
        for y in 0..h {
            buf[y] = f[y * w + x];
        }
        edt_1d(&buf[..h], &mut out[..h], &mut v, &mut z);
        for y in 0..h {
            f[y * w + x] = out[y];
        }
    }
    for y in 0..h {
        buf[..w].copy_from_slice(&f[y * w..y * w + w]);
        edt_1d(&buf[..w], &mut out[..w], &mut v, &mut z);
        f[y * w..y * w + w].copy_from_slice(&out[..w]);
    }
    let r = res as f32;
    f.iter_mut().for_each(|d| *d = d.sqrt() * r);
    f
}

fn edt_1d(f: &[f32], d: &mut [f32], v: &mut [usize], z: &mut [f32]) {
    let n = f.len();
    if f.iter().all(|&x| x >= INF) {
        d.fill(INF);
        return;
    }
    let mut k = 0usize;
    // Start at the first finite sample.
    let first = f.iter().position(|&x| x < INF).expect("checked above");
    v[0] = first;
    z[0] = f32::NEG_INFINITY;
    z[1] = f32::INFINITY;
    for q in first + 1..n {
        if f[q] >= INF {
            continue;
        }
        loop {
            let p = v[k];
            let s =
                ((f[q] + (q * q) as f32) - (f[p] + (p * p) as f32)) / (2.0 * (q as f32 - p as f32));
            if s <= z[k] && k > 0 {
                k -= 1;
                continue;
            }
            if s <= z[k] {
                // k == 0 and the new parabola wins everywhere.
                v[0] = q;
                z[0] = f32::NEG_INFINITY;
                z[1] = f32::INFINITY;
                break;
            }
            k += 1;
            v[k] = q;
            z[k] = s;
            z[k + 1] = f32::INFINITY;
            break;
        }
    }
    let mut k = 0;
    for (q, dq) in d.iter_mut().enumerate() {
        while z[k + 1] < q as f32 {
            k += 1;
        }
        let p = v[k];
        let dx = q as f32 - p as f32;
        *dq = dx * dx + f[p];
    }
}

// Directions for boundary edges on the pixel-corner grid.
const RIGHT: u8 = 1;
const UP: u8 = 2;
const LEFT: u8 = 4;
const DOWN: u8 = 8;

fn trace(m: &Mask) -> Vec<BezPath> {
    let vw = m.w + 1;
    let vh = m.h + 1;
    let mut out_dirs = vec![0u8; vw * vh];
    let set = |x: isize, y: isize| {
        x >= 0
            && y >= 0
            && (x as usize) < m.w
            && (y as usize) < m.h
            && m.get(x as usize, y as usize)
    };
    // Boundary edges run counter-clockwise around set pixels (inside on the left).
    for y in 0..m.h {
        for x in 0..m.w {
            if !m.get(x, y) {
                continue;
            }
            let (xi, yi) = (x as isize, y as isize);
            if !set(xi, yi - 1) {
                out_dirs[y * vw + x] |= RIGHT; // bottom edge, (x,y) -> (x+1,y)
            }
            if !set(xi + 1, yi) {
                out_dirs[y * vw + x + 1] |= UP; // right edge
            }
            if !set(xi, yi + 1) {
                out_dirs[(y + 1) * vw + x + 1] |= LEFT; // top edge
            }
            if !set(xi - 1, yi) {
                out_dirs[(y + 1) * vw + x] |= DOWN; // left edge
            }
        }
    }
    let mut paths = Vec::new();
    let to_world = |vx: usize, vy: usize| {
        Point::new(
            m.origin.x + vx as f64 * m.res,
            m.origin.y + vy as f64 * m.res,
        )
    };
    for start in 0..out_dirs.len() {
        while out_dirs[start] != 0 {
            let (sx, sy) = (start % vw, start / vw);
            let (mut x, mut y) = (sx, sy);
            let mut pts: Vec<Point> = vec![to_world(x, y)];
            let mut prev_dir = 0u8;
            loop {
                let here = y * vw + x;
                let avail = out_dirs[here];
                if avail == 0 {
                    break;
                }
                // At a saddle (two ways out), turn left to keep loops tight.
                let dir = pick(avail, prev_dir);
                out_dirs[here] &= !dir;
                if prev_dir != 0 && dir != prev_dir {
                    pts.push(to_world(x, y));
                }
                match dir {
                    RIGHT => x += 1,
                    UP => y += 1,
                    LEFT => x -= 1,
                    _ => y -= 1,
                }
                prev_dir = dir;
                if x == sx && y == sy {
                    break;
                }
            }
            // Pixel steps on diagonals become straight lines, staying within
            // half a pixel of the exact edge.
            let pts = simplify_closed(&pts, m.res * 0.5);
            if pts.len() >= 3 {
                let mut path = BezPath::new();
                path.move_to(pts[0]);
                for q in &pts[1..] {
                    path.line_to(*q);
                }
                path.close_path();
                paths.push(path);
            }
        }
    }
    paths
}

/// Ramer–Douglas–Peucker for a closed loop: split at the point farthest
/// from the first, simplify both halves.
fn simplify_closed(pts: &[Point], tol: f64) -> Vec<Point> {
    if pts.len() < 4 {
        return pts.to_vec();
    }
    let far = (1..pts.len())
        .max_by(|&a, &b| pts[0].distance(pts[a]).total_cmp(&pts[0].distance(pts[b])))
        .expect("non-empty");
    let mut first: Vec<Point> = pts[..=far].to_vec();
    let mut second: Vec<Point> = pts[far..].to_vec();
    second.push(pts[0]);
    first = rdp(&first, tol);
    second = rdp(&second, tol);
    first.pop();
    second.pop();
    first.extend(second);
    first
}

fn rdp(pts: &[Point], tol: f64) -> Vec<Point> {
    if pts.len() < 3 {
        return pts.to_vec();
    }
    let (a, b) = (pts[0], pts[pts.len() - 1]);
    let ab = b - a;
    let len = ab.hypot();
    let dist = |p: Point| {
        if len < 1e-12 {
            p.distance(a)
        } else {
            ((p - a).cross(ab)).abs() / len
        }
    };
    let (idx, dmax) = pts[1..pts.len() - 1]
        .iter()
        .enumerate()
        .map(|(i, p)| (i + 1, dist(*p)))
        .fold((0, 0.0), |acc, x| if x.1 > acc.1 { x } else { acc });
    if dmax <= tol {
        return vec![a, b];
    }
    let mut left = rdp(&pts[..=idx], tol);
    let right = rdp(&pts[idx..], tol);
    left.pop();
    left.extend(right);
    left
}

fn pick(avail: u8, prev: u8) -> u8 {
    let left_of = |d: u8| match d {
        RIGHT => UP,
        UP => LEFT,
        LEFT => DOWN,
        _ => RIGHT,
    };
    if prev != 0 && avail & left_of(prev) != 0 {
        return left_of(prev);
    }
    for d in [RIGHT, UP, LEFT, DOWN] {
        if avail & d != 0 {
            return d;
        }
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;
    use kurbo::Shape;

    fn mask(w: f64, h: f64) -> Mask {
        Mask::new(Rect::new(0.0, 0.0, w, h), 0.1)
    }

    #[test]
    fn circle_area_is_close() {
        let mut m = mask(10.0, 10.0);
        m.paint_circle(Point::new(5.0, 5.0), 3.0, true);
        let expect = std::f64::consts::PI * 9.0;
        assert!((m.area() - expect).abs() / expect < 0.02, "{}", m.area());
    }

    #[test]
    fn distance_transform_matches_geometry() {
        let mut m = mask(10.0, 10.0);
        m.paint_polygon(
            &[
                Point::new(0.0, 0.0),
                Point::new(1.0, 0.0),
                Point::new(1.0, 10.0),
                Point::new(0.0, 10.0),
            ],
            true,
        );
        let d = m.distance_to_set();
        // Pixel centre at x = 5.05 is 4.1 mm from the last set centre (0.95).
        let x = 50;
        assert!((d[50 * m.w + x] - 4.1).abs() < 1e-3, "{}", d[50 * m.w + x]);
    }

    #[test]
    fn contours_reproduce_the_mask() {
        let mut m = mask(10.0, 10.0);
        m.paint_circle(Point::new(5.0, 5.0), 3.0, true);
        m.paint_circle(Point::new(5.0, 5.0), 1.0, false); // a hole
        let paths = m.contours();
        assert_eq!(paths.len(), 2, "outer and hole");
        let total: f64 = paths.iter().map(|p| p.area().abs()).sum::<f64>();
        let outer = paths.iter().map(|p| p.area().abs()).fold(0.0, f64::max);
        let hole = total - outer;
        // Simplification moves edges by under half a pixel.
        let perimeter = 2.0 * std::f64::consts::PI * 4.0;
        assert!(
            (outer - hole - m.area()).abs() < perimeter * m.res * 0.5,
            "even-odd area matches"
        );
        let points: usize = paths.iter().map(|p| p.elements().len()).sum();
        assert!(points < 400, "simplified: {points} points");
    }

    #[test]
    fn enclosed_area_is_filled() {
        let mut m = mask(10.0, 10.0);
        let r = [
            Point::new(2.0, 2.0),
            Point::new(8.0, 2.0),
            Point::new(8.0, 8.0),
            Point::new(2.0, 8.0),
        ];
        for i in 0..4 {
            m.paint_capsule(r[i], r[(i + 1) % 4], 0.1, true);
        }
        m.fill_enclosed();
        assert!(m.get(50, 50), "inside is board");
        assert!(!m.get(5, 5), "outside stays empty");
    }
}
