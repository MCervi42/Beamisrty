// SPDX-License-Identifier: AGPL-3.0-or-later
//! DXF import (ASCII DXF, as written by CAD programs and Inkscape).
//!
//! Reads LINE, LWPOLYLINE (with arcs), POLYLINE/VERTEX, CIRCLE, ARC, ELLIPSE
//! and SPLINE from the ENTITIES section, in the units set by `$INSUNITS`,
//! and follows INSERTs into blocks (position, scale, rotation, arrays,
//! nested). Colours come from the entity or its layer. Text isn't imported.

use crate::{nearest_palette, ImportError};
use beamistry_core::Document;
use kurbo::{Affine, BezPath, Point};
use std::collections::HashMap;
use std::f64::consts::TAU;

/// AutoCAD colour index → RGB for the basic colours; others count as black.
fn aci(c: i32) -> [u8; 3] {
    match c {
        1 => [255, 0, 0],
        2 => [255, 255, 0],
        3 => [0, 255, 0],
        4 => [0, 255, 255],
        5 => [0, 0, 255],
        6 => [255, 0, 255],
        _ => [0, 0, 0],
    }
}

struct Entity {
    kind: String,
    codes: Vec<(i32, String)>,
}

impl Entity {
    fn f(&self, code: i32) -> Option<f64> {
        self.codes
            .iter()
            .find(|(c, _)| *c == code)?
            .1
            .trim()
            .parse()
            .ok()
    }
    fn all(&self, code: i32) -> Vec<f64> {
        self.codes
            .iter()
            .filter(|(c, _)| *c == code)
            .filter_map(|(_, v)| v.trim().parse().ok())
            .collect()
    }
    fn i(&self, code: i32) -> Option<i32> {
        self.codes
            .iter()
            .find(|(c, _)| *c == code)?
            .1
            .trim()
            .parse()
            .ok()
    }
}

fn pairs(text: &str) -> Vec<(i32, String)> {
    let lines: Vec<&str> = text.lines().collect();
    lines
        .chunks(2)
        .filter_map(|c| {
            Some((
                c.first()?.trim().parse().ok()?,
                c.get(1)?.trim_end().to_string(),
            ))
        })
        .collect()
}

fn unit_scale(code: i32) -> f64 {
    match code {
        1 => 25.4,
        2 => 304.8,
        5 => 10.0,
        6 => 1000.0,
        8 => 0.0000254,
        9 => 0.0254,
        _ => 1.0, // 4 = mm, 0 = unitless: treat as mm
    }
}

/// Arc points from `a` to `b` with a DXF bulge (tan of a quarter of the angle).
fn bulge_points(a: Point, b: Point, bulge: f64) -> Vec<Point> {
    if bulge.abs() < 1e-9 {
        return vec![b];
    }
    let theta = 4.0 * bulge.atan();
    let chord = a.distance(b);
    let r = chord / (2.0 * (theta / 2.0).sin());
    let mid = a.midpoint(b);
    let dir = (b - a) / chord;
    let normal = kurbo::Vec2::new(-dir.y, dir.x);
    let h = r * (theta / 2.0).cos();
    let center = mid + normal * h;
    let a0 = (a.y - center.y).atan2(a.x - center.x);
    let steps = ((theta.abs() * r.abs() / 0.1).ceil() as usize).clamp(4, 512);
    (1..=steps)
        .map(|i| {
            let t = a0 + theta * i as f64 / steps as f64;
            Point::new(center.x + r.abs() * t.cos(), center.y + r.abs() * t.sin())
        })
        .collect()
}

fn polyline(pts: &[Point], bulges: &[f64], closed: bool) -> BezPath {
    let mut p = BezPath::new();
    let Some(&first) = pts.first() else { return p };
    p.move_to(first);
    let n = pts.len();
    let segs = if closed { n } else { n.saturating_sub(1) };
    for i in 0..segs {
        let a = pts[i];
        let b = pts[(i + 1) % n];
        for q in bulge_points(a, b, bulges.get(i).copied().unwrap_or(0.0)) {
            p.line_to(q);
        }
    }
    if closed {
        p.close_path();
    }
    p
}

fn arc(center: Point, r: f64, a0: f64, a1: f64) -> BezPath {
    let mut sweep = a1 - a0;
    while sweep <= 0.0 {
        sweep += TAU;
    }
    let steps = ((sweep * r / 0.1).ceil() as usize).clamp(8, 2048);
    let mut p = BezPath::new();
    for i in 0..=steps {
        let t = a0 + sweep * i as f64 / steps as f64;
        let q = Point::new(center.x + r * t.cos(), center.y + r * t.sin());
        if i == 0 {
            p.move_to(q);
        } else {
            p.line_to(q);
        }
    }
    p
}

/// De Boor evaluation of a B-spline.
fn spline(degree: usize, knots: &[f64], ctrl: &[Point], closed: bool) -> BezPath {
    let mut p = BezPath::new();
    let n = ctrl.len();
    if n < 2 {
        return p;
    }
    if degree == 0 || knots.len() != n + degree + 1 {
        // No usable knot vector: fall back to the control polygon.
        return polyline(ctrl, &[], closed);
    }
    let (t0, t1) = (knots[degree], knots[n]);
    let steps = (n * 16).clamp(32, 4000);
    for s in 0..=steps {
        let t = (t0 + (t1 - t0) * s as f64 / steps as f64)
            .min(t1 - 1e-12)
            .max(t0);
        let mut k = degree;
        while k < n - 1 && t >= knots[k + 1] {
            k += 1;
        }
        let mut d: Vec<Point> = (0..=degree).map(|j| ctrl[j + k - degree]).collect();
        for r in 1..=degree {
            for j in (r..=degree).rev() {
                let i = j + k - degree;
                let denom = knots[i + degree + 1 - r] - knots[i];
                let alpha = if denom.abs() < 1e-12 {
                    0.0
                } else {
                    (t - knots[i]) / denom
                };
                d[j] = d[j - 1].lerp(d[j], alpha);
            }
        }
        if s == 0 {
            p.move_to(d[degree]);
        } else {
            p.line_to(d[degree]);
        }
    }
    if closed {
        p.close_path();
    }
    p
}

/// Named blocks from the BLOCKS section: base point and entities.
struct Block {
    base: Point,
    entities: Vec<Entity>,
}

/// Everything an entity list needs: units, layer colours and blocks.
struct Ctx<'a> {
    scale: f64,
    layers: &'a HashMap<String, i32>,
    blocks: &'a HashMap<String, Block>,
}

/// Splits a run of group-code pairs into entities (each starts at a 0).
fn split_entities(pairs: &[(i32, String)]) -> Vec<Entity> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < pairs.len() {
        if pairs[i].0 == 0 {
            let mut e = Entity {
                kind: pairs[i].1.trim().to_string(),
                codes: Vec::new(),
            };
            i += 1;
            while i < pairs.len() && pairs[i].0 != 0 {
                e.codes.push(pairs[i].clone());
                i += 1;
            }
            out.push(e);
        } else {
            i += 1;
        }
    }
    out
}

/// The sections of the file, by name.
fn sections(pairs: &[(i32, String)]) -> HashMap<String, Vec<Entity>> {
    let mut out: HashMap<String, Vec<Entity>> = HashMap::new();
    let mut i = 0;
    while i < pairs.len() {
        if pairs[i].0 == 0
            && pairs[i].1.trim() == "SECTION"
            && i + 1 < pairs.len()
            && pairs[i + 1].0 == 2
        {
            let name = pairs[i + 1].1.trim().to_string();
            let start = i + 2;
            let mut end = start;
            while end < pairs.len() && !(pairs[end].0 == 0 && pairs[end].1.trim() == "ENDSEC") {
                end += 1;
            }
            out.insert(name, split_entities(&pairs[start..end]));
            i = end + 1;
        } else {
            i += 1;
        }
    }
    out
}

/// The entity's colour: its own, or its layer's (BYLAYER, 256), or white.
fn color_of(e: &Entity, ctx: &Ctx, inherited: i32) -> i32 {
    match e.i(62) {
        Some(0) => inherited, // BYBLOCK
        Some(c) if c != 256 => c,
        _ => e
            .codes
            .iter()
            .find(|(c, _)| *c == 8)
            .and_then(|(_, l)| ctx.layers.get(l.trim()).copied())
            .map(|c| c.abs())
            .unwrap_or(inherited),
    }
}

/// One entity as a path (in mm), or None for kinds that draw nothing.
fn entity_path(entities: &[Entity], k: &mut usize, scale: f64) -> Option<BezPath> {
    let e = &entities[*k];
    let pt = |x: f64, y: f64| Point::new(x * scale, y * scale);
    match e.kind.as_str() {
        "LINE" => {
            let mut p = BezPath::new();
            p.move_to(pt(e.f(10).unwrap_or(0.0), e.f(20).unwrap_or(0.0)));
            p.line_to(pt(e.f(11).unwrap_or(0.0), e.f(21).unwrap_or(0.0)));
            Some(p)
        }
        "LWPOLYLINE" => {
            // Vertices are 10/20 pairs; a 42 bulge belongs to the vertex before it.
            let mut pts = Vec::new();
            let mut bulges = Vec::new();
            let mut x = None;
            for (c, v) in &e.codes {
                let v: f64 = v.trim().parse().unwrap_or(0.0);
                match c {
                    10 => x = Some(v),
                    20 => {
                        if let Some(xx) = x.take() {
                            pts.push(pt(xx, v));
                            bulges.push(0.0);
                        }
                    }
                    42 => {
                        if let Some(b) = bulges.last_mut() {
                            *b = v;
                        }
                    }
                    _ => {}
                }
            }
            Some(polyline(&pts, &bulges, e.i(70).unwrap_or(0) & 1 == 1))
        }
        "POLYLINE" => {
            let closed = e.i(70).unwrap_or(0) & 1 == 1;
            let mut pts = Vec::new();
            let mut bulges = Vec::new();
            while *k + 1 < entities.len() && entities[*k + 1].kind == "VERTEX" {
                *k += 1;
                let v = &entities[*k];
                pts.push(pt(v.f(10).unwrap_or(0.0), v.f(20).unwrap_or(0.0)));
                bulges.push(v.f(42).unwrap_or(0.0));
            }
            Some(polyline(&pts, &bulges, closed))
        }
        "CIRCLE" => {
            let c = pt(e.f(10).unwrap_or(0.0), e.f(20).unwrap_or(0.0));
            let mut p = arc(c, e.f(40).unwrap_or(0.0) * scale, 0.0, TAU);
            p.close_path();
            Some(p)
        }
        "ARC" => {
            let c = pt(e.f(10).unwrap_or(0.0), e.f(20).unwrap_or(0.0));
            Some(arc(
                c,
                e.f(40).unwrap_or(0.0) * scale,
                e.f(50).unwrap_or(0.0).to_radians(),
                e.f(51).unwrap_or(360.0).to_radians(),
            ))
        }
        "ELLIPSE" => {
            let c = pt(e.f(10).unwrap_or(0.0), e.f(20).unwrap_or(0.0));
            let major = kurbo::Vec2::new(e.f(11).unwrap_or(1.0), e.f(21).unwrap_or(0.0)) * scale;
            let ratio = e.f(40).unwrap_or(1.0);
            let (t0, mut t1) = (e.f(41).unwrap_or(0.0), e.f(42).unwrap_or(TAU));
            while t1 <= t0 {
                t1 += TAU;
            }
            let minor = kurbo::Vec2::new(-major.y, major.x) * ratio;
            let steps = 256;
            let mut p = BezPath::new();
            for s in 0..=steps {
                let t = t0 + (t1 - t0) * s as f64 / steps as f64;
                let q = c + major * t.cos() + minor * t.sin();
                if s == 0 {
                    p.move_to(q);
                } else {
                    p.line_to(q);
                }
            }
            if (t1 - t0 - TAU).abs() < 1e-6 {
                p.close_path();
            }
            Some(p)
        }
        "SPLINE" => {
            let degree = e.i(71).unwrap_or(3).max(1) as usize;
            let knots = e.all(40);
            let xs = e.all(10);
            let ys = e.all(20);
            let ctrl: Vec<Point> = xs.iter().zip(&ys).map(|(x, y)| pt(*x, *y)).collect();
            let closed = e.i(70).unwrap_or(0) & 1 == 1;
            Some(spline(degree, &knots, &ctrl, closed))
        }
        _ => None,
    }
}

/// Draws a list of entities, following INSERTs into blocks (nested up to
/// 16 deep) with their position, scale, rotation and arrays.
fn emit(
    entities: &[Entity],
    ctx: &Ctx,
    t: Affine,
    color: i32,
    depth: usize,
    out: &mut Vec<([u8; 3], BezPath)>,
) {
    let mut k = 0;
    while k < entities.len() {
        let e = &entities[k];
        let c = color_of(e, ctx, color);
        if e.kind == "INSERT" {
            if let Some(b) = e
                .codes
                .iter()
                .find(|(c, _)| *c == 2)
                .and_then(|(_, n)| ctx.blocks.get(n.trim()))
            {
                if depth < 16 {
                    let s = ctx.scale;
                    let at = Point::new(e.f(10).unwrap_or(0.0) * s, e.f(20).unwrap_or(0.0) * s);
                    let (sx, sy) = (e.f(41).unwrap_or(1.0), e.f(42).unwrap_or(1.0));
                    let rot = e.f(50).unwrap_or(0.0).to_radians();
                    let cols = e.i(70).unwrap_or(1).max(1);
                    let rows = e.i(71).unwrap_or(1).max(1);
                    let (dx, dy) = (e.f(44).unwrap_or(0.0) * s, e.f(45).unwrap_or(0.0) * s);
                    let base = Point::new(b.base.x * s, b.base.y * s);
                    for r in 0..rows.min(1000) {
                        for col in 0..cols.min(1000) {
                            // Array spacing runs along the rotated axes.
                            let off =
                                Affine::rotate(rot) * Point::new(col as f64 * dx, r as f64 * dy);
                            let place = Affine::translate(at.to_vec2() + off.to_vec2())
                                * Affine::rotate(rot)
                                * Affine::scale_non_uniform(sx, sy)
                                * Affine::translate(-base.to_vec2());
                            emit(&b.entities, ctx, t * place, c, depth + 1, out);
                        }
                    }
                }
            }
            k += 1;
            continue;
        }
        if let Some(mut p) =
            entity_path(entities, &mut k, ctx.scale).filter(|p| !p.elements().is_empty())
        {
            p.apply_affine(t);
            out.push((aci(c), p));
        }
        k += 1;
    }
}

pub fn import_dxf(text: &str) -> Result<Document, ImportError> {
    let pairs = pairs(text);
    if !pairs.iter().any(|(c, v)| *c == 0 && v.trim() == "SECTION") {
        return Err(ImportError::Other(
            "not a DXF file (binary DXF isn't supported)".into(),
        ));
    }
    // Units from the header.
    let mut scale = 1.0;
    for w in pairs.windows(3) {
        if w[0].0 == 9 && w[0].1.trim() == "$INSUNITS" {
            if let Ok(u) = w[1].1.trim().parse() {
                scale = unit_scale(u);
            }
        }
    }
    let secs = sections(&pairs);
    // Layer colours (TABLES › LAYER): for entities drawn BYLAYER.
    let mut layers = HashMap::new();
    for e in secs.get("TABLES").map(Vec::as_slice).unwrap_or_default() {
        if e.kind == "LAYER" {
            if let (Some(name), Some(c)) = (e.codes.iter().find(|(c, _)| *c == 2), e.i(62)) {
                layers.insert(name.1.trim().to_string(), c);
            }
        }
    }
    // Blocks: BLOCK … ENDBLK.
    let mut blocks = HashMap::new();
    let mut cur: Option<(String, Block)> = None;
    for e in secs.get("BLOCKS").map(Vec::as_slice).unwrap_or_default() {
        match e.kind.as_str() {
            "BLOCK" => {
                let name = e
                    .codes
                    .iter()
                    .find(|(c, _)| *c == 2)
                    .map(|(_, n)| n.trim().to_string())
                    .unwrap_or_default();
                let base = Point::new(e.f(10).unwrap_or(0.0), e.f(20).unwrap_or(0.0));
                cur = Some((
                    name,
                    Block {
                        base,
                        entities: Vec::new(),
                    },
                ));
            }
            "ENDBLK" => {
                if let Some((n, b)) = cur.take() {
                    blocks.insert(n, b);
                }
            }
            _ => {
                if let Some((_, b)) = cur.as_mut() {
                    b.entities.push(Entity {
                        kind: e.kind.clone(),
                        codes: e.codes.clone(),
                    });
                }
            }
        }
    }
    let ctx = Ctx {
        scale,
        layers: &layers,
        blocks: &blocks,
    };
    let mut out: Vec<([u8; 3], BezPath)> = Vec::new();
    let entities = secs.get("ENTITIES").map(Vec::as_slice).unwrap_or_default();
    emit(entities, &ctx, Affine::IDENTITY, 7, 0, &mut out);
    if out.is_empty() {
        return Err(ImportError::Empty);
    }
    let mut doc = Document::new();
    for (color, path) in out {
        let layer = doc.layer_for_color(nearest_palette(color));
        doc.add_shape(layer, path).expect("layer exists");
    }
    Ok(doc)
}

#[cfg(test)]
mod tests {
    use super::*;
    use kurbo::Shape;

    fn dxf(entities: &str, units: i32) -> String {
        format!(
            "0\nSECTION\n2\nHEADER\n9\n$INSUNITS\n70\n{units}\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n{entities}0\nENDSEC\n0\nEOF\n"
        )
    }

    #[test]
    fn line_circle_and_units() {
        let e = "0\nLINE\n8\n0\n62\n1\n10\n0\n20\n0\n11\n1\n21\n0\n0\nCIRCLE\n8\n0\n10\n2\n20\n2\n40\n0.5\n";
        let doc = import_dxf(&dxf(e, 1)).unwrap(); // inches
        let b = doc.bounds().unwrap();
        assert!((b.x1 - 2.5 * 25.4).abs() < 0.01, "{b:?}");
        assert_eq!(doc.shape_count(), 2);
        assert_eq!(
            doc.used_layers().len(),
            2,
            "red line and default circle on different layers"
        );
    }

    #[test]
    fn lwpolyline_with_bulge_makes_a_semicircle() {
        // From (0,0) to (10,0) with bulge 1 = half circle of radius 5.
        let e = "0\nLWPOLYLINE\n90\n2\n70\n0\n10\n0\n20\n0\n42\n1\n10\n10\n20\n0\n";
        let doc = import_dxf(&dxf(e, 4)).unwrap();
        let b = doc.bounds().unwrap();
        assert!((b.height() - 5.0).abs() < 0.05, "{b:?}");
    }

    #[test]
    fn closed_polyline_and_spline() {
        let e = "0\nPOLYLINE\n70\n1\n0\nVERTEX\n10\n0\n20\n0\n0\nVERTEX\n10\n5\n20\n0\n0\nVERTEX\n10\n5\n20\n5\n0\nSEQEND\n\
                 0\nSPLINE\n71\n2\n70\n0\n40\n0\n40\n0\n40\n0\n40\n1\n40\n1\n40\n1\n10\n0\n20\n10\n10\n5\n20\n20\n10\n10\n20\n10\n";
        let doc = import_dxf(&dxf(e, 4)).unwrap();
        assert_eq!(doc.shape_count(), 2);
        let tri = doc
            .shapes()
            .find(|(_, s)| matches!(s.path.elements().last(), Some(kurbo::PathEl::ClosePath)))
            .map(|(_, s)| s.path.area().abs())
            .expect("closed polyline");
        assert!((tri - 12.5).abs() < 0.01, "closed triangle area {tri}");
        let b = doc.bounds().unwrap();
        assert!(
            b.y1 > 14.0 && b.y1 < 15.1,
            "quadratic spline peaks at 15: {b:?}"
        );
    }

    #[test]
    fn binary_or_garbage_is_rejected() {
        assert!(import_dxf("hello").is_err());
    }

    #[test]
    fn blocks_are_inserted_with_scale_rotation_and_arrays() {
        let tables = "0\nSECTION\n2\nTABLES\n0\nLAYER\n2\nCUT\n62\n1\n0\nENDSEC\n";
        let blocks = "0\nSECTION\n2\nBLOCKS\n0\nBLOCK\n2\nHOLE\n10\n0\n20\n0\n\
                      0\nCIRCLE\n8\nCUT\n10\n0\n20\n0\n40\n1\n0\nENDBLK\n0\nENDSEC\n";
        let ents = "0\nSECTION\n2\nENTITIES\n\
                    0\nINSERT\n2\nHOLE\n10\n10\n20\n10\n41\n2\n42\n2\n70\n3\n71\n2\n44\n10\n45\n20\n0\nENDSEC\n";
        let text = format!(
            "0\nSECTION\n2\nHEADER\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n{tables}{blocks}{ents}0\nEOF\n"
        );
        let doc = import_dxf(&text).unwrap();
        // 3 columns × 2 rows of circles, radius 2 (scaled).
        assert_eq!(doc.shape_count(), 6);
        let b = doc.bounds().unwrap();
        assert!(
            (b.x0 - 8.0).abs() < 0.01 && (b.x1 - 32.0).abs() < 0.01,
            "{b:?}"
        );
        assert!(
            (b.y0 - 8.0).abs() < 0.01 && (b.y1 - 32.0).abs() < 0.01,
            "{b:?}"
        );
        // BYLAYER: the CUT layer is red.
        assert_eq!(doc.used_layers()[0].1.color, nearest_palette([255, 0, 0]));
    }
}
