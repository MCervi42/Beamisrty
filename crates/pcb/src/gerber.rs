// SPDX-License-Identifier: AGPL-3.0-or-later
//! A Gerber (RS-274X / X2) reader for copper and outline layers.
//!
//! Supports what PCB tools such as KiCad, EasyEDA and Altium export for
//! copper: standard apertures (C, R, O, P), aperture macros with expressions
//! (primitives 1, 4, 5, 7, 20, 21), block apertures (AB), step and repeat
//! (SR), linear and circular interpolation (multi and single quadrant),
//! regions, dark/clear polarity and aperture mirroring, rotation and
//! scaling (LM, LR, LS). Everything becomes three simple primitives in
//! millimetres: circles, capsules and polygons.

use kurbo::Point;
use std::collections::HashMap;
use std::f64::consts::TAU;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Polarity {
    Dark,
    Clear,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Prim {
    Circle {
        c: Point,
        r: f64,
    },
    /// A line with round ends: every point within `r` of the segment a–b.
    Capsule {
        a: Point,
        b: Point,
        r: f64,
    },
    Polygon(Vec<Point>),
}

impl Prim {
    /// Through any affine map that keeps circles round (mirror, rotate,
    /// uniform scale, move): `k` scales the radii.
    fn map(&self, m: impl Fn(Point) -> Point, k: f64) -> Prim {
        match self {
            Prim::Circle { c, r } => Prim::Circle { c: m(*c), r: r * k },
            Prim::Capsule { a, b, r } => Prim::Capsule {
                a: m(*a),
                b: m(*b),
                r: r * k,
            },
            Prim::Polygon(p) => Prim::Polygon(p.iter().map(|q| m(*q)).collect()),
        }
    }

    fn translate(&self, d: kurbo::Vec2) -> Prim {
        match self {
            Prim::Circle { c, r } => Prim::Circle { c: *c + d, r: *r },
            Prim::Capsule { a, b, r } => Prim::Capsule {
                a: *a + d,
                b: *b + d,
                r: *r,
            },
            Prim::Polygon(p) => Prim::Polygon(p.iter().map(|q| *q + d).collect()),
        }
    }

    pub fn bounds(&self) -> kurbo::Rect {
        match self {
            Prim::Circle { c, r } => kurbo::Rect::new(c.x - r, c.y - r, c.x + r, c.y + r),
            Prim::Capsule { a, b, r } => kurbo::Rect::from_points(*a, *b).inflate(*r, *r),
            Prim::Polygon(p) => p.iter().fold(
                kurbo::Rect::new(
                    f64::INFINITY,
                    f64::INFINITY,
                    f64::NEG_INFINITY,
                    f64::NEG_INFINITY,
                ),
                |r, q| kurbo::Rect::new(r.x0.min(q.x), r.y0.min(q.y), r.x1.max(q.x), r.y1.max(q.y)),
            ),
        }
    }
}

/// Primitives in drawing order, each with its polarity.
#[derive(Debug, Clone, Default)]
pub struct Layer {
    pub prims: Vec<(Prim, Polarity)>,
}

impl Layer {
    pub fn bounds(&self) -> Option<kurbo::Rect> {
        self.prims
            .iter()
            .filter(|(_, p)| *p == Polarity::Dark)
            .map(|(prim, _)| prim.bounds())
            .reduce(|a, b| a.union(b))
    }

    /// Mirrors left to right about the vertical line `x = axis`.
    pub fn mirror_x(&mut self, axis: f64) {
        let m = |p: Point| Point::new(2.0 * axis - p.x, p.y);
        for (prim, _) in &mut self.prims {
            *prim = match prim {
                Prim::Circle { c, r } => Prim::Circle { c: m(*c), r: *r },
                Prim::Capsule { a, b, r } => Prim::Capsule {
                    a: m(*a),
                    b: m(*b),
                    r: *r,
                },
                Prim::Polygon(p) => Prim::Polygon(p.iter().map(|q| m(*q)).collect()),
            };
        }
    }
}

#[derive(Debug, thiserror::Error, PartialEq)]
pub enum GerberError {
    #[error("not a Gerber file: {0}")]
    Format(String),
    #[error("aperture D{0} is used but never defined")]
    UnknownAperture(u32),
    #[error("the file draws nothing")]
    Empty,
}

#[derive(Debug, Clone)]
enum Aperture {
    Circle(f64),
    Rect(f64, f64),
    Obround(f64, f64),
    Polygon { d: f64, n: u32, rot: f64 },
    Macro(Vec<(Prim, Polarity)>),
}

#[derive(Clone, Copy, PartialEq)]
enum Interp {
    Linear,
    Cw,
    Ccw,
}

struct State {
    int_digits_x: u32,
    dec_x: u32,
    dec_y: u32,
    scale: f64, // to mm
    apertures: HashMap<u32, Aperture>,
    macros: HashMap<String, Vec<String>>,
    current: Option<u32>,
    pos: Point,
    interp: Interp,
    polarity: Polarity,
    region: Option<Vec<Vec<Point>>>,
    out: Layer,
    /// G74: arcs within one quadrant, I and J without signs.
    single_quadrant: bool,
    /// Open step and repeat: where it starts, copies in X and Y, spacing.
    step_repeat: Option<(usize, u32, u32, f64, f64)>,
    /// Open block apertures: D code and where their drawing starts.
    blocks: Vec<(u32, usize)>,
    /// Aperture mirroring (X, Y), rotation (degrees) and scale (LM, LR, LS).
    ap_mirror: (bool, bool),
    ap_rot: f64,
    ap_scale: f64,
}

/// Reads a Gerber file.
pub fn parse(text: &str) -> Result<Layer, GerberError> {
    let mut st = State {
        int_digits_x: 4,
        dec_x: 6,
        dec_y: 6,
        scale: 1.0,
        apertures: HashMap::new(),
        macros: HashMap::new(),
        current: None,
        pos: Point::ORIGIN,
        interp: Interp::Linear,
        polarity: Polarity::Dark,
        region: None,
        out: Layer::default(),
        single_quadrant: false,
        step_repeat: None,
        blocks: Vec::new(),
        ap_mirror: (false, false),
        ap_rot: 0.0,
        ap_scale: 1.0,
    };
    let _ = st.int_digits_x;
    let mut rest = text;
    let mut saw_any = false;
    while let Some(c) = rest.chars().next() {
        if c.is_whitespace() {
            rest = &rest[c.len_utf8()..];
            continue;
        }
        if c == '%' {
            let end = rest[1..]
                .find('%')
                .ok_or_else(|| GerberError::Format("unterminated % block".into()))?;
            extended(&mut st, &rest[1..1 + end])?;
            rest = &rest[end + 2..];
            saw_any = true;
        } else {
            let end = rest.find('*').unwrap_or(rest.len());
            let word: String = rest[..end].chars().filter(|c| !c.is_whitespace()).collect();
            rest = if end < rest.len() {
                &rest[end + 1..]
            } else {
                ""
            };
            if word == "M02" || word == "M00" {
                break;
            }
            command(&mut st, &word)?;
            saw_any = true;
        }
    }
    if !saw_any {
        return Err(GerberError::Format("no Gerber commands found".into()));
    }
    close_step_repeat(&mut st);
    if st.out.prims.is_empty() {
        return Err(GerberError::Empty);
    }
    Ok(st.out)
}

fn extended(st: &mut State, block: &str) -> Result<(), GerberError> {
    let block = block.trim();
    if let Some(fs) = block.strip_prefix("FS") {
        // e.g. LAX46Y46*
        let fs = fs.trim_end_matches('*');
        let x = fs
            .find('X')
            .ok_or_else(|| GerberError::Format("bad FS".into()))?;
        let y = fs
            .find('Y')
            .ok_or_else(|| GerberError::Format("bad FS".into()))?;
        let digits = |s: &str| -> Result<(u32, u32), GerberError> {
            let d: Vec<u32> = s.chars().take(2).filter_map(|c| c.to_digit(10)).collect();
            if d.len() == 2 {
                Ok((d[0], d[1]))
            } else {
                Err(GerberError::Format("bad FS".into()))
            }
        };
        let (ix, dx) = digits(&fs[x + 1..])?;
        let (_, dy) = digits(&fs[y + 1..])?;
        st.int_digits_x = ix;
        st.dec_x = dx;
        st.dec_y = dy;
    } else if let Some(mo) = block.strip_prefix("MO") {
        st.scale = if mo.starts_with("IN") { 25.4 } else { 1.0 };
    } else if let Some(lp) = block.strip_prefix("LP") {
        st.polarity = if lp.starts_with('C') {
            Polarity::Clear
        } else {
            Polarity::Dark
        };
    } else if let Some(am) = block.strip_prefix("AM") {
        let mut parts = am.split('*').map(str::trim).filter(|s| !s.is_empty());
        let name = parts.next().unwrap_or_default().to_string();
        let body: Vec<String> = parts.map(str::to_string).collect();
        st.macros.insert(name, body);
    } else if let Some(ad) = block.strip_prefix("AD") {
        aperture_def(st, ad.trim_end_matches('*'))?;
    } else if let Some(sr) = block.strip_prefix("SR") {
        close_step_repeat(st);
        let sr = sr.trim_end_matches('*');
        let val = |k: char| -> Option<f64> {
            let i = sr.find(k)?;
            let rest = &sr[i + 1..];
            let end = rest
                .find(|c: char| c.is_ascii_alphabetic())
                .unwrap_or(rest.len());
            rest[..end].parse().ok()
        };
        let (nx, ny) = (
            val('X').unwrap_or(1.0) as u32,
            val('Y').unwrap_or(1.0) as u32,
        );
        if nx > 1 || ny > 1 {
            st.step_repeat = Some((
                st.out.prims.len(),
                nx.min(500),
                ny.min(500),
                val('I').unwrap_or(0.0) * st.scale,
                val('J').unwrap_or(0.0) * st.scale,
            ));
        }
    } else if let Some(ab) = block.strip_prefix("AB") {
        let ab = ab.trim_end_matches('*').trim();
        match ab.strip_prefix('D').and_then(|n| n.parse().ok()) {
            Some(n) => st.blocks.push((n, st.out.prims.len())),
            None => {
                if let Some((n, start)) = st.blocks.pop() {
                    let prims: Vec<(Prim, Polarity)> = st.out.prims.drain(start..).collect();
                    st.apertures.insert(n, Aperture::Macro(prims));
                }
            }
        }
    } else if let Some(lm) = block.strip_prefix("LM") {
        let lm = lm.trim_end_matches('*');
        st.ap_mirror = match lm {
            "X" => (true, false),
            "Y" => (false, true),
            "XY" => (true, true),
            _ => (false, false),
        };
    } else if let Some(lr) = block.strip_prefix("LR") {
        st.ap_rot = lr.trim_end_matches('*').parse().unwrap_or(0.0);
    } else if let Some(ls) = block.strip_prefix("LS") {
        st.ap_scale = ls.trim_end_matches('*').parse().unwrap_or(1.0);
    }
    // Attributes (TF, TA, TO, TD), image settings and others don't change geometry.
    Ok(())
}

fn aperture_def(st: &mut State, ad: &str) -> Result<(), GerberError> {
    let ad = ad
        .strip_prefix('D')
        .ok_or_else(|| GerberError::Format("bad AD".into()))?;
    let num_end = ad.find(|c: char| !c.is_ascii_digit()).unwrap_or(ad.len());
    let num: u32 = ad[..num_end]
        .parse()
        .map_err(|_| GerberError::Format("bad AD".into()))?;
    let rest = &ad[num_end..];
    let (name, params) = rest.split_once(',').unwrap_or((rest, ""));
    let vals: Vec<f64> = params
        .split('X')
        .filter_map(|v| v.trim().parse().ok())
        .collect();
    let v = |i: usize| vals.get(i).copied().unwrap_or(0.0) * st.scale;
    let ap = match name {
        "C" => Aperture::Circle(v(0)),
        "R" => Aperture::Rect(v(0), v(1)),
        "O" => Aperture::Obround(v(0), v(1)),
        "P" => Aperture::Polygon {
            d: v(0),
            n: vals.get(1).copied().unwrap_or(4.0) as u32,
            rot: vals.get(2).copied().unwrap_or(0.0),
        },
        m => {
            let body = st
                .macros
                .get(m)
                .ok_or_else(|| GerberError::Format(format!("unknown aperture macro {m}")))?;
            Aperture::Macro(eval_macro(body, &vals, st.scale))
        }
    };
    st.apertures.insert(num, ap);
    Ok(())
}

fn coord(s: &str, dec: u32, scale: f64) -> Option<f64> {
    let v = if s.contains('.') {
        s.parse::<f64>().ok()?
    } else {
        s.parse::<i64>().ok()? as f64 / 10f64.powi(dec as i32)
    };
    Some(v * scale)
}

fn command(st: &mut State, word: &str) -> Result<(), GerberError> {
    if word.is_empty() || word.starts_with("G04") {
        return Ok(());
    }
    // Split into letter+number fields, e.g. G01X100Y200D01.
    let mut fields: Vec<(char, &str)> = Vec::new();
    let bytes = word.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let letter = bytes[i] as char;
        let start = i + 1;
        let mut j = start;
        while j < bytes.len()
            && (bytes[j].is_ascii_digit()
                || bytes[j] == b'-'
                || bytes[j] == b'+'
                || bytes[j] == b'.')
        {
            j += 1;
        }
        if letter.is_ascii_alphabetic() {
            fields.push((letter.to_ascii_uppercase(), &word[start..j]));
        }
        i = j.max(i + 1);
    }
    let mut target = st.pos;
    let mut center_off = (0.0, 0.0);
    let mut d: Option<u32> = None;
    for (l, v) in &fields {
        match l {
            'G' => match v.parse::<u32>().unwrap_or(0) {
                1 => st.interp = Interp::Linear,
                2 => st.interp = Interp::Cw,
                3 => st.interp = Interp::Ccw,
                36 => st.region = Some(Vec::new()),
                37 => finish_region(st),
                74 => st.single_quadrant = true,
                75 => st.single_quadrant = false,
                _ => {}
            },
            'X' => target.x = coord(v, st.dec_x, st.scale).unwrap_or(target.x),
            'Y' => target.y = coord(v, st.dec_y, st.scale).unwrap_or(target.y),
            'I' => center_off.0 = coord(v, st.dec_x, st.scale).unwrap_or(0.0),
            'J' => center_off.1 = coord(v, st.dec_y, st.scale).unwrap_or(0.0),
            'D' => d = v.parse().ok(),
            _ => {}
        }
    }
    match d {
        Some(n) if n >= 10 => st.current = Some(n),
        Some(1) => draw(st, target, center_off)?,
        Some(2) => {
            if let Some(region) = st.region.as_mut() {
                region.push(vec![target]);
            }
            st.pos = target;
        }
        Some(3) => {
            flash(st, target)?;
            st.pos = target;
        }
        _ => {
            // Coordinates without D: deprecated modal D01.
            if target != st.pos && fields.iter().any(|(l, _)| *l == 'X' || *l == 'Y') {
                draw(st, target, center_off)?;
            }
        }
    }
    Ok(())
}

fn arc_points(from: Point, to: Point, center: Point, cw: bool) -> Vec<Point> {
    let r = from.distance(center);
    let a0 = (from.y - center.y).atan2(from.x - center.x);
    let a1 = (to.y - center.y).atan2(to.x - center.x);
    let mut sweep = a1 - a0;
    if cw {
        if sweep >= 0.0 {
            sweep -= TAU;
        }
    } else if sweep <= 0.0 {
        sweep += TAU;
    }
    let steps = ((sweep.abs() * r / 0.05).ceil() as usize).clamp(4, 2000);
    (1..=steps)
        .map(|i| {
            let a = a0 + sweep * i as f64 / steps as f64;
            Point::new(center.x + r * a.cos(), center.y + r * a.sin())
        })
        .collect()
}

fn draw(st: &mut State, to: Point, off: (f64, f64)) -> Result<(), GerberError> {
    let from = st.pos;
    let pts = match st.interp {
        Interp::Linear => vec![to],
        Interp::Cw | Interp::Ccw => {
            let cw = st.interp == Interp::Cw;
            let center = if st.single_quadrant {
                single_quadrant_center(from, to, off, cw)
            } else {
                Point::new(from.x + off.0, from.y + off.1)
            };
            if st.single_quadrant && from.distance(to) < 1e-9 {
                vec![to]
            } else {
                arc_points(from, to, center, cw)
            }
        }
    };
    st.pos = to;
    if let Some(region) = st.region.as_mut() {
        if region.is_empty() {
            region.push(vec![from]);
        }
        region.last_mut().expect("contour exists").extend(pts);
        return Ok(());
    }
    let n = st.current.ok_or(GerberError::UnknownAperture(0))?;
    let ap = st
        .apertures
        .get(&n)
        .cloned()
        .ok_or(GerberError::UnknownAperture(n))?;
    let mut prev = from;
    for p in pts {
        stroke(st, &ap, prev, p);
        prev = p;
    }
    Ok(())
}

fn stroke(st: &mut State, ap: &Aperture, a: Point, b: Point) {
    let pol = st.polarity;
    match ap {
        Aperture::Rect(w, h) => {
            // Sweep a rectangle: the convex hull of its corners at both ends.
            let (hw, hh) = (w / 2.0, h / 2.0);
            let mut pts = Vec::with_capacity(8);
            for c in [a, b] {
                for (dx, dy) in [(-hw, -hh), (hw, -hh), (hw, hh), (-hw, hh)] {
                    pts.push(Point::new(c.x + dx, c.y + dy));
                }
            }
            st.out.prims.push((Prim::Polygon(convex_hull(pts)), pol));
        }
        other => {
            let r = match other {
                Aperture::Circle(d) => d / 2.0,
                Aperture::Obround(w, h) => w.min(*h) / 2.0,
                Aperture::Polygon { d, .. } => d / 2.0,
                _ => 0.05,
            };
            st.out.prims.push((Prim::Capsule { a, b, r }, pol));
        }
    }
}

/// G74: I and J have no signs. The centre is the one of the four choices
/// that is the same distance from both ends with a sweep of 90° or less.
fn single_quadrant_center(from: Point, to: Point, off: (f64, f64), cw: bool) -> Point {
    let (i, j) = (off.0.abs(), off.1.abs());
    let mut best = (f64::INFINITY, Point::new(from.x + i, from.y + j));
    for (sx, sy) in [(1.0, 1.0), (-1.0, 1.0), (1.0, -1.0), (-1.0, -1.0)] {
        let c = Point::new(from.x + sx * i, from.y + sy * j);
        let a0 = (from.y - c.y).atan2(from.x - c.x);
        let a1 = (to.y - c.y).atan2(to.x - c.x);
        let mut sweep = a1 - a0;
        if cw {
            while sweep > 0.0 {
                sweep -= TAU;
            }
        } else {
            while sweep < 0.0 {
                sweep += TAU;
            }
        }
        if sweep.abs() > TAU / 4.0 + 1e-6 {
            continue;
        }
        let err = (from.distance(c) - to.distance(c)).abs();
        if err < best.0 {
            best = (err, c);
        }
    }
    best.1
}

/// Ends a step and repeat: copies what was drawn since it started.
fn close_step_repeat(st: &mut State) {
    let Some((start, nx, ny, dx, dy)) = st.step_repeat.take() else {
        return;
    };
    let base: Vec<(Prim, Polarity)> = st.out.prims[start..].to_vec();
    for y in 0..ny {
        for x in 0..nx {
            if x == 0 && y == 0 {
                continue;
            }
            let d = kurbo::Vec2::new(x as f64 * dx, y as f64 * dy);
            st.out
                .prims
                .extend(base.iter().map(|(p, pol)| (p.translate(d), *pol)));
        }
    }
}

fn flash(st: &mut State, at: Point) -> Result<(), GerberError> {
    let before = st.out.prims.len();
    flash_plain(st, at)?;
    // LM / LR / LS turn the flashed aperture about its centre.
    let (mx, my) = st.ap_mirror;
    if mx || my || st.ap_rot != 0.0 || st.ap_scale != 1.0 {
        let (rot, k) = (st.ap_rot, st.ap_scale);
        let m = |p: Point| {
            let mut v = p - at;
            if mx {
                v.x = -v.x;
            }
            if my {
                v.y = -v.y;
            }
            let v = rotate(Point::new(v.x * k, v.y * k), rot);
            at + v.to_vec2()
        };
        for (p, _) in &mut st.out.prims[before..] {
            *p = p.map(m, k);
        }
    }
    Ok(())
}

fn flash_plain(st: &mut State, at: Point) -> Result<(), GerberError> {
    let n = st.current.ok_or(GerberError::UnknownAperture(0))?;
    let ap = st
        .apertures
        .get(&n)
        .cloned()
        .ok_or(GerberError::UnknownAperture(n))?;
    let pol = st.polarity;
    let flip = |p: Polarity| {
        if pol == Polarity::Clear {
            if p == Polarity::Dark {
                Polarity::Clear
            } else {
                Polarity::Dark
            }
        } else {
            p
        }
    };
    match ap {
        Aperture::Circle(d) => st.out.prims.push((Prim::Circle { c: at, r: d / 2.0 }, pol)),
        Aperture::Rect(w, h) => st.out.prims.push((Prim::Polygon(rect(at, w, h)), pol)),
        Aperture::Obround(w, h) => {
            let r = w.min(h) / 2.0;
            let (dx, dy) = if w >= h {
                ((w / 2.0 - r), 0.0)
            } else {
                (0.0, (h / 2.0 - r))
            };
            st.out.prims.push((
                Prim::Capsule {
                    a: Point::new(at.x - dx, at.y - dy),
                    b: Point::new(at.x + dx, at.y + dy),
                    r,
                },
                pol,
            ));
        }
        Aperture::Polygon { d, n, rot } => st
            .out
            .prims
            .push((Prim::Polygon(regular_polygon(at, d / 2.0, n, rot)), pol)),
        Aperture::Macro(prims) => {
            for (p, mp) in prims {
                st.out.prims.push((p.translate(at.to_vec2()), flip(mp)));
            }
        }
    }
    Ok(())
}

fn finish_region(st: &mut State) {
    if let Some(contours) = st.region.take() {
        for c in contours {
            if c.len() >= 3 {
                st.out.prims.push((Prim::Polygon(c), st.polarity));
            }
        }
    }
}

fn rect(c: Point, w: f64, h: f64) -> Vec<Point> {
    let (hw, hh) = (w / 2.0, h / 2.0);
    vec![
        Point::new(c.x - hw, c.y - hh),
        Point::new(c.x + hw, c.y - hh),
        Point::new(c.x + hw, c.y + hh),
        Point::new(c.x - hw, c.y + hh),
    ]
}

fn regular_polygon(c: Point, r: f64, n: u32, rot_deg: f64) -> Vec<Point> {
    let n = n.clamp(3, 64);
    (0..n)
        .map(|i| {
            let a = rot_deg.to_radians() + TAU * i as f64 / n as f64;
            Point::new(c.x + r * a.cos(), c.y + r * a.sin())
        })
        .collect()
}

fn rotate(p: Point, deg: f64) -> Point {
    if deg == 0.0 {
        return p;
    }
    let (s, c) = deg.to_radians().sin_cos();
    Point::new(p.x * c - p.y * s, p.x * s + p.y * c)
}

fn convex_hull(mut pts: Vec<Point>) -> Vec<Point> {
    pts.sort_by(|a, b| a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y)));
    pts.dedup();
    if pts.len() < 3 {
        return pts;
    }
    let cross =
        |o: Point, a: Point, b: Point| (a.x - o.x) * (b.y - o.y) - (a.y - o.y) * (b.x - o.x);
    let mut lower: Vec<Point> = Vec::new();
    for &p in &pts {
        while lower.len() >= 2 && cross(lower[lower.len() - 2], lower[lower.len() - 1], p) <= 0.0 {
            lower.pop();
        }
        lower.push(p);
    }
    let mut upper: Vec<Point> = Vec::new();
    for &p in pts.iter().rev() {
        while upper.len() >= 2 && cross(upper[upper.len() - 2], upper[upper.len() - 1], p) <= 0.0 {
            upper.pop();
        }
        upper.push(p);
    }
    lower.pop();
    upper.pop();
    lower.extend(upper);
    lower
}

// ---- aperture macros ----------------------------------------------------

fn eval_macro(body: &[String], params: &[f64], scale: f64) -> Vec<(Prim, Polarity)> {
    let mut vars: HashMap<u32, f64> = params
        .iter()
        .enumerate()
        .map(|(i, v)| (i as u32 + 1, *v))
        .collect();
    let mut out = Vec::new();
    for stmt in body {
        let stmt = stmt.trim();
        if stmt.is_empty()
            || stmt.starts_with('0') && !stmt.starts_with("0.") && stmt.split(',').count() == 1
            || stmt.starts_with("0 ")
        {
            continue; // comment
        }
        if let Some(def) = stmt.strip_prefix('$') {
            if let Some((n, e)) = def.split_once('=') {
                if let (Ok(n), Some(v)) = (n.trim().parse(), expr(e, &vars)) {
                    vars.insert(n, v);
                }
            }
            continue;
        }
        let a: Vec<f64> = stmt
            .split(',')
            .map(|e| expr(e, &vars).unwrap_or(0.0))
            .collect();
        let g = |i: usize| a.get(i).copied().unwrap_or(0.0);
        let pol = if g(1) == 0.0 {
            Polarity::Clear
        } else {
            Polarity::Dark
        };
        let p = |x: f64, y: f64| Point::new(x * scale, y * scale);
        let prim = match g(0) as u32 {
            1 => {
                let c = rotate(p(g(3), g(4)), g(5));
                Prim::Circle {
                    c,
                    r: g(2) * scale / 2.0,
                }
            }
            4 => {
                let n = g(2) as usize;
                let rot = g(4 + 2 * (n + 1) - 1 + 1);
                let pts: Vec<Point> = (0..=n)
                    .map(|i| rotate(p(g(3 + 2 * i), g(4 + 2 * i)), rot))
                    .collect();
                Prim::Polygon(pts)
            }
            5 => {
                let c = p(g(3), g(4));
                let pts = regular_polygon(c, g(5) * scale / 2.0, g(2) as u32, 0.0);
                Prim::Polygon(pts.into_iter().map(|q| rotate(q, g(6))).collect())
            }
            20 => {
                let (w, s, e, rot) = (g(2) * scale, p(g(3), g(4)), p(g(5), g(6)), g(7));
                let dir = (e - s).normalize();
                let n = kurbo::Vec2::new(-dir.y, dir.x) * (w / 2.0);
                let pts = [s + n, e + n, e - n, s - n].map(|q| rotate(q, rot));
                Prim::Polygon(pts.to_vec())
            }
            21 => {
                let pts = rect(p(g(4), g(5)), g(2) * scale, g(3) * scale);
                Prim::Polygon(pts.into_iter().map(|q| rotate(q, g(6))).collect())
            }
            7 => {
                // Thermal: a ring cut by a cross. Four ring quarters.
                let c = p(g(1), g(2));
                let (ro, ri, gap, rot) =
                    (g(3) * scale / 2.0, g(4) * scale / 2.0, g(5) * scale, g(6));
                if ro <= ri || ri < 0.0 {
                    continue;
                }
                for q in 0..4 {
                    let (a_in, a_out) = (
                        ((gap / 2.0) / ri.max(1e-9)).min(1.0).asin(),
                        ((gap / 2.0) / ro).min(1.0).asin(),
                    );
                    let base = TAU / 4.0 * q as f64;
                    let steps = 16;
                    let mut pts = Vec::new();
                    for s in 0..=steps {
                        let a = base + a_out + (TAU / 4.0 - 2.0 * a_out) * s as f64 / steps as f64;
                        pts.push(Point::new(ro * a.cos(), ro * a.sin()));
                    }
                    for s in (0..=steps).rev() {
                        let a = base + a_in + (TAU / 4.0 - 2.0 * a_in) * s as f64 / steps as f64;
                        pts.push(Point::new(ri * a.cos(), ri * a.sin()));
                    }
                    // Thermals are always dark.
                    out.push((
                        Prim::Polygon(
                            pts.into_iter()
                                .map(|q| rotate(q + c.to_vec2(), rot))
                                .collect(),
                        ),
                        Polarity::Dark,
                    ));
                }
                continue;
            }
            _ => continue, // unknown primitives
        };
        out.push((prim, pol));
    }
    out
}

/// Evaluates a macro expression: numbers, `$n`, + - x / and parentheses.
fn expr(s: &str, vars: &HashMap<u32, f64>) -> Option<f64> {
    let toks: Vec<char> = s.chars().filter(|c| !c.is_whitespace()).collect();
    let mut i = 0;
    let v = sum(&toks, &mut i, vars)?;
    (i == toks.len()).then_some(v)
}

fn sum(t: &[char], i: &mut usize, vars: &HashMap<u32, f64>) -> Option<f64> {
    let mut v = product(t, i, vars)?;
    while *i < t.len() && (t[*i] == '+' || t[*i] == '-') {
        let op = t[*i];
        *i += 1;
        let r = product(t, i, vars)?;
        v = if op == '+' { v + r } else { v - r };
    }
    Some(v)
}

fn product(t: &[char], i: &mut usize, vars: &HashMap<u32, f64>) -> Option<f64> {
    let mut v = atom(t, i, vars)?;
    while *i < t.len() && matches!(t[*i], 'x' | 'X' | '/') {
        let op = t[*i];
        *i += 1;
        let r = atom(t, i, vars)?;
        v = if op == '/' { v / r } else { v * r };
    }
    Some(v)
}

fn atom(t: &[char], i: &mut usize, vars: &HashMap<u32, f64>) -> Option<f64> {
    match t.get(*i)? {
        '-' => {
            *i += 1;
            Some(-atom(t, i, vars)?)
        }
        '+' => {
            *i += 1;
            atom(t, i, vars)
        }
        '(' => {
            *i += 1;
            let v = sum(t, i, vars)?;
            (t.get(*i) == Some(&')')).then(|| *i += 1)?;
            Some(v)
        }
        '$' => {
            *i += 1;
            let start = *i;
            while *i < t.len() && t[*i].is_ascii_digit() {
                *i += 1;
            }
            let n: u32 = t[start..*i].iter().collect::<String>().parse().ok()?;
            Some(vars.get(&n).copied().unwrap_or(0.0))
        }
        _ => {
            let start = *i;
            while *i < t.len() && (t[*i].is_ascii_digit() || t[*i] == '.') {
                *i += 1;
            }
            t[start..*i].iter().collect::<String>().parse().ok()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expressions() {
        let vars: HashMap<u32, f64> = [(1, 0.25), (2, 2.0)].into();
        assert_eq!(expr("$1+$1", &vars), Some(0.5));
        assert_eq!(expr("-$2x(1+2)/3", &vars), Some(-2.0));
        assert_eq!(expr("1.5", &vars), Some(1.5));
    }
}
