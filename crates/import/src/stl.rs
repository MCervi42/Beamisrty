// SPDX-License-Identifier: AGPL-3.0-or-later
//! STL import (binary and ASCII), as a 2D shape: the outline seen from
//! above (everything the part covers), or a cross-section at a height.
//! Units are taken as millimetres, as CAD programs export them.

use crate::ImportError;
use kurbo::{BezPath, Point};

/// A triangle mesh: three corners per triangle.
#[derive(Debug, Clone, Default)]
pub struct Mesh {
    pub tris: Vec<[[f64; 3]; 3]>,
}

impl Mesh {
    /// Lowest and highest Z.
    pub fn z_range(&self) -> (f64, f64) {
        let mut lo = f64::INFINITY;
        let mut hi = f64::NEG_INFINITY;
        for t in &self.tris {
            for v in t {
                lo = lo.min(v[2]);
                hi = hi.max(v[2]);
            }
        }
        (lo, hi)
    }

    /// Width and depth of the part, mm.
    pub fn size_xy(&self) -> (f64, f64) {
        let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
        for t in &self.tris {
            for v in t {
                x0 = x0.min(v[0]);
                x1 = x1.max(v[0]);
                y0 = y0.min(v[1]);
                y1 = y1.max(v[1]);
            }
        }
        (x1 - x0, y1 - y0)
    }
}

/// Reads binary or ASCII STL.
pub fn parse_stl(data: &[u8]) -> Result<Mesh, ImportError> {
    let ascii = data.len() >= 5
        && data[..5].eq_ignore_ascii_case(b"solid")
        && std::str::from_utf8(&data[..data.len().min(4096)]).is_ok_and(|s| s.contains("facet"));
    let mesh = if ascii {
        parse_ascii(&String::from_utf8_lossy(data))
    } else {
        parse_binary(data)?
    };
    if mesh.tris.is_empty() {
        return Err(ImportError::Empty);
    }
    Ok(mesh)
}

fn parse_binary(d: &[u8]) -> Result<Mesh, ImportError> {
    if d.len() < 84 {
        return Err(ImportError::Other("not an STL file".into()));
    }
    let n = u32::from_le_bytes([d[80], d[81], d[82], d[83]]) as usize;
    if d.len() < 84 + n * 50 {
        return Err(ImportError::Other("the STL file is cut short".into()));
    }
    let f = |o: usize| f32::from_le_bytes([d[o], d[o + 1], d[o + 2], d[o + 3]]) as f64;
    let tris = (0..n)
        .map(|i| {
            let b = 84 + i * 50 + 12;
            let v = |k: usize| [f(b + k * 12), f(b + k * 12 + 4), f(b + k * 12 + 8)];
            [v(0), v(1), v(2)]
        })
        .collect();
    Ok(Mesh { tris })
}

fn parse_ascii(s: &str) -> Mesh {
    let mut tris = Vec::new();
    let mut cur: Vec<[f64; 3]> = Vec::new();
    for line in s.lines() {
        let mut w = line.split_whitespace();
        if w.next() == Some("vertex") {
            let v: Vec<f64> = w.filter_map(|x| x.parse().ok()).collect();
            if v.len() == 3 {
                cur.push([v[0], v[1], v[2]]);
                if cur.len() == 3 {
                    tris.push([cur[0], cur[1], cur[2]]);
                    cur.clear();
                }
            }
        }
    }
    Mesh { tris }
}

/// Everything the part covers seen from above: the union of its triangles
/// projected onto the bed.
pub fn silhouette(mesh: &Mesh) -> BezPath {
    let polys: Vec<Vec<[f64; 2]>> = mesh
        .tris
        .iter()
        .filter_map(|t| {
            let mut p: Vec<[f64; 2]> = t.iter().map(|v| [v[0], v[1]]).collect();
            let area = (p[1][0] - p[0][0]) * (p[2][1] - p[0][1])
                - (p[2][0] - p[0][0]) * (p[1][1] - p[0][1]);
            // Side faces cover nothing; the rest all turn the same way, so
            // overlaps add up instead of cancelling.
            if area.abs() < 1e-9 {
                return None;
            }
            if area < 0.0 {
                p.swap(1, 2);
            }
            Some(p)
        })
        .collect();
    beamistry_core::geom::union_polygons(&polys)
}

/// The cross-section at height `z`: where a plane cuts the part.
pub fn section(mesh: &Mesh, z: f64) -> BezPath {
    // Each triangle crossing the plane gives one segment.
    let mut segs: Vec<(Point, Point)> = Vec::new();
    for t in &mesh.tris {
        let mut pts = Vec::with_capacity(2);
        for k in 0..3 {
            let (a, b) = (t[k], t[(k + 1) % 3]);
            let (da, db) = (a[2] - z, b[2] - z);
            if (da < 0.0) != (db < 0.0) {
                let s = da / (da - db);
                pts.push(Point::new(
                    a[0] + (b[0] - a[0]) * s,
                    a[1] + (b[1] - a[1]) * s,
                ));
            }
        }
        if pts.len() == 2 && pts[0].distance(pts[1]) > 1e-9 {
            segs.push((pts[0], pts[1]));
        }
    }
    chain(segs)
}

/// Joins segments that share ends into outlines.
fn chain(mut segs: Vec<(Point, Point)>) -> BezPath {
    let key = |p: Point| ((p.x * 1e4).round() as i64, (p.y * 1e4).round() as i64);
    let mut starts: std::collections::HashMap<(i64, i64), Vec<usize>> = Default::default();
    for (i, s) in segs.iter().enumerate() {
        starts.entry(key(s.0)).or_default().push(i);
        starts.entry(key(s.1)).or_default().push(i);
    }
    let mut used = vec![false; segs.len()];
    let mut path = BezPath::new();
    for i in 0..segs.len() {
        if used[i] {
            continue;
        }
        used[i] = true;
        let (a, mut end) = segs[i];
        let mut pts = vec![a, end];
        loop {
            let next = starts
                .get(&key(end))
                .and_then(|l| l.iter().copied().find(|&j| !used[j]));
            let Some(j) = next else { break };
            used[j] = true;
            let (p, q) = segs[j];
            end = if key(p) == key(end) { q } else { p };
            pts.push(end);
            if key(end) == key(a) {
                break;
            }
        }
        path.move_to(pts[0]);
        for p in &pts[1..] {
            path.line_to(*p);
        }
        if key(*pts.last().expect("two points")) == key(a) {
            path.close_path();
        }
    }
    segs.clear();
    path
}

#[cfg(test)]
mod tests {
    use super::*;
    use kurbo::Shape;

    /// A 10 × 20 × 5 mm box as 12 triangles, ASCII.
    fn cube() -> String {
        let v = |x: f64, y: f64, z: f64| [x * 10.0, y * 20.0, z * 5.0];
        let quads = [
            [v(0., 0., 0.), v(1., 0., 0.), v(1., 1., 0.), v(0., 1., 0.)],
            [v(0., 0., 1.), v(1., 0., 1.), v(1., 1., 1.), v(0., 1., 1.)],
            [v(0., 0., 0.), v(1., 0., 0.), v(1., 0., 1.), v(0., 0., 1.)],
            [v(0., 1., 0.), v(1., 1., 0.), v(1., 1., 1.), v(0., 1., 1.)],
            [v(0., 0., 0.), v(0., 1., 0.), v(0., 1., 1.), v(0., 0., 1.)],
            [v(1., 0., 0.), v(1., 1., 0.), v(1., 1., 1.), v(1., 0., 1.)],
        ];
        let mut s = String::from("solid cube\n");
        for q in quads {
            for t in [[q[0], q[1], q[2]], [q[0], q[2], q[3]]] {
                s.push_str("facet normal 0 0 0\nouter loop\n");
                for p in t {
                    s.push_str(&format!("vertex {} {} {}\n", p[0], p[1], p[2]));
                }
                s.push_str("endloop\nendfacet\n");
            }
        }
        s + "endsolid cube\n"
    }

    #[test]
    fn outline_and_section_of_a_box() {
        let m = parse_stl(cube().as_bytes()).unwrap();
        assert_eq!(m.tris.len(), 12);
        assert_eq!(m.z_range(), (0.0, 5.0));
        let top = silhouette(&m);
        assert!((top.area().abs() - 200.0).abs() < 0.01, "{}", top.area());
        let cut = section(&m, 2.5);
        assert!((cut.area().abs() - 200.0).abs() < 0.01, "{}", cut.area());
        assert!(matches!(
            cut.elements().last(),
            Some(kurbo::PathEl::ClosePath)
        ));
        // Binary: same box.
        let mut bin = vec![0u8; 80];
        bin.extend((m.tris.len() as u32).to_le_bytes());
        for t in &m.tris {
            bin.extend([0u8; 12]);
            for v in t {
                for c in v {
                    bin.extend((*c as f32).to_le_bytes());
                }
            }
            bin.extend([0u8; 2]);
        }
        assert_eq!(parse_stl(&bin).unwrap().tris.len(), 12);
        assert!(parse_stl(b"nope").is_err());
    }
}
