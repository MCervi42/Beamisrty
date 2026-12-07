// SPDX-License-Identifier: GPL-3.0-or-later
//! Things to make: finger-jointed boxes, QR codes, barcodes, gears, living
//! hinges, simple shapes, and test pieces for dialling in fits (kerf test,
//! press-fit comb, scale ruler).
//!
//! Generators return shapes tagged with what the laser should do with them;
//! the app puts each kind on its own layer. Units are mm, Y up, with the
//! result's lower-left corner at 0,0.

use kurbo::{BezPath, Point, Rect, Shape as _};
use serde::{Deserialize, Serialize};

use crate::font::{text_path, text_width};
use crate::geom::{self, BoolOp};

/// What the laser does with a generated shape.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Role {
    /// Cut through (Line layer).
    Cut,
    /// Mark a line (Line layer, low power): labels, guides.
    Score,
    /// Fill the area (Fill layer): QR codes, barcodes.
    Engrave,
}

pub type Parts = Vec<(Role, BezPath)>;

fn rect(x0: f64, y0: f64, x1: f64, y1: f64) -> BezPath {
    Rect::new(x0, y0, x1, y1).to_path(0.01)
}

fn bounds(parts: &Parts) -> Option<Rect> {
    parts
        .iter()
        .map(|(_, p)| p.bounding_box())
        .reduce(|a, b| a.union(b))
}

/// Moves everything so the lower-left corner is at 0,0.
fn to_origin(mut parts: Parts) -> Parts {
    if let Some(b) = bounds(&parts) {
        let t = kurbo::Affine::translate((-b.x0, -b.y0));
        for (_, p) in &mut parts {
            p.apply_affine(t);
        }
    }
    parts
}

/// Single-line text centred on `x`, baseline at `y`.
fn label(text: &str, x: f64, y: f64, h: f64) -> BezPath {
    text_path(text, Point::new(x - text_width(text, h) / 2.0, y), h)
}

// ---- box ---------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BoxParams {
    pub width: f64,
    pub depth: f64,
    pub height: f64,
    /// The sizes are inside (what fits in) rather than outside.
    pub inside: bool,
    pub thickness: f64,
    /// Target finger width; adjusted so each edge has a whole, odd number.
    pub finger: f64,
    pub lid: bool,
    /// Score each panel's name on it.
    pub labels: bool,
}

impl Default for BoxParams {
    fn default() -> Self {
        Self {
            width: 100.0,
            depth: 70.0,
            height: 50.0,
            inside: true,
            thickness: 3.0,
            finger: 10.0,
            lid: true,
            labels: true,
        }
    }
}

/// Finger pattern along an edge: even segments are "high" (material out
/// to the edge) when `starts_high`, odd segments otherwise.
fn notches(len: f64, finger: f64, starts_high: bool) -> Vec<(f64, f64)> {
    let mut n = ((len / finger.max(1.0)).round() as usize).max(3);
    if n.is_multiple_of(2) {
        n += 1;
    }
    let seg = len / n as f64;
    (0..n)
        .filter(|i| (i % 2 == 0) != starts_high)
        .map(|i| (i as f64 * seg, (i + 1) as f64 * seg))
        .collect()
}

#[derive(Clone, Copy)]
enum Edge {
    Free,
    /// Fingers starting high (A) or low (B).
    A,
    B,
}

/// A panel `w` × `h` with joints on bottom, right, top, left edges.
fn panel(w: f64, h: f64, t: f64, finger: f64, edges: [Edge; 4]) -> BezPath {
    let base = rect(0.0, 0.0, w, h);
    let mut cuts: Vec<BezPath> = Vec::new();
    for (k, e) in edges.iter().enumerate() {
        let high = match e {
            Edge::Free => continue,
            Edge::A => true,
            Edge::B => false,
        };
        let len = if k % 2 == 0 { w } else { h };
        for (a, b) in notches(len, finger, high) {
            // Slightly past the edge, so the cut is clean.
            let e = 0.01;
            cuts.push(match k {
                0 => rect(a, -e, b, t),
                1 => rect(w - t, a, w + e, b),
                2 => rect(a, h - t, b, h + e),
                _ => rect(-e, a, t, b),
            });
        }
    }
    if cuts.is_empty() {
        return base;
    }
    let mut all: Vec<&BezPath> = vec![&base];
    all.extend(cuts.iter());
    geom::boolean(&all, BoolOp::Subtract).unwrap_or(base)
}

/// A finger-jointed box, laid out flat: bottom, (lid), front, back, sides.
pub fn finger_box(p: &BoxParams) -> Parts {
    let t = p.thickness.max(0.5);
    let (w, d, h) = if p.inside {
        (
            p.width + 2.0 * t,
            p.depth + 2.0 * t,
            p.height + if p.lid { 2.0 * t } else { t },
        )
    } else {
        (p.width, p.depth, p.height)
    };
    let f = p.finger;
    let top = if p.lid { Edge::A } else { Edge::Free };
    let gap = 5.0;
    let mut out: Parts = Vec::new();
    let place = |path: BezPath, x: f64, y: f64, name: &str, out: &mut Parts| {
        let mut path = path;
        path.apply_affine(kurbo::Affine::translate((x, y)));
        let b = path.bounding_box();
        out.push((Role::Cut, path));
        if p.labels {
            let lh = (b.height() * 0.12).clamp(2.0, 6.0);
            out.push((
                Role::Score,
                label(name, b.center().x, b.center().y - lh / 2.0, lh),
            ));
        }
    };
    // Front and back: W × H.
    place(
        panel(w, h, t, f, [Edge::A, Edge::A, top, Edge::A]),
        0.0,
        0.0,
        "FRONT",
        &mut out,
    );
    place(
        panel(w, h, t, f, [Edge::A, Edge::A, top, Edge::A]),
        w + gap,
        0.0,
        "BACK",
        &mut out,
    );
    // Sides: D × H.
    place(
        panel(d, h, t, f, [Edge::A, Edge::B, top, Edge::B]),
        0.0,
        h + gap,
        "LEFT",
        &mut out,
    );
    place(
        panel(d, h, t, f, [Edge::A, Edge::B, top, Edge::B]),
        d + gap,
        h + gap,
        "RIGHT",
        &mut out,
    );
    // Bottom (and lid): W × D.
    place(
        panel(w, d, t, f, [Edge::B; 4]),
        0.0,
        2.0 * (h + gap),
        "BOTTOM",
        &mut out,
    );
    if p.lid {
        place(
            panel(w, d, t, f, [Edge::B; 4]),
            w + gap,
            2.0 * (h + gap),
            "LID",
            &mut out,
        );
    }
    to_origin(out)
}

// ---- QR code and barcodes -----------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum QrLevel {
    Low,
    #[default]
    Medium,
    Quartile,
    High,
}

/// A QR code `size` mm wide (quiet zone included), as filled squares.
/// `invert` engraves the light modules instead (for dark materials).
pub fn qr_code(text: &str, size: f64, level: QrLevel, quiet: u32, invert: bool) -> Option<Parts> {
    use qrcodegen::{QrCode, QrCodeEcc};
    let ecc = match level {
        QrLevel::Low => QrCodeEcc::Low,
        QrLevel::Medium => QrCodeEcc::Medium,
        QrLevel::Quartile => QrCodeEcc::Quartile,
        QrLevel::High => QrCodeEcc::High,
    };
    let qr = QrCode::encode_text(text, ecc).ok()?;
    let n = qr.size();
    let total = n + 2 * quiet as i32;
    let m = size / total as f64;
    let mut path = BezPath::new();
    // One rectangle per horizontal run of dark modules.
    for y in -(quiet as i32)..n + quiet as i32 {
        let mut x = -(quiet as i32);
        while x < n + quiet as i32 {
            let dark = |x: i32| {
                let on = (0..n).contains(&x) && (0..n).contains(&y) && qr.get_module(x, y);
                on != invert
            };
            if dark(x) {
                let s = x;
                while x < n + quiet as i32 && dark(x) {
                    x += 1;
                }
                let (x0, x1) = ((s + quiet as i32) as f64 * m, (x + quiet as i32) as f64 * m);
                // QR row 0 is the top.
                let y0 = (total - 1 - (y + quiet as i32)) as f64 * m;
                path.extend(rect(x0, y0, x1, y0 + m).elements().iter().copied());
            } else {
                x += 1;
            }
        }
    }
    // Merge touching runs so the fill has no seams.
    let merged = geom::boolean(&[&path, &BezPath::new()], BoolOp::Union).unwrap_or(path);
    Some(vec![(Role::Engrave, merged)])
}

/// Code 128 bar patterns (widths of bar, space, bar, space, bar, space).
const CODE128: [&str; 107] = [
    "212222", "222122", "222221", "121223", "121322", "131222", "122213", "122312", "132212",
    "221213", "221312", "231212", "112232", "122132", "122231", "113222", "123122", "123221",
    "223211", "221132", "221231", "213212", "223112", "312131", "311222", "321122", "321221",
    "312212", "322112", "322211", "212123", "212321", "232121", "111323", "131123", "131321",
    "112313", "132113", "132311", "211313", "231113", "231311", "112133", "112331", "132131",
    "113123", "113321", "133121", "313121", "211331", "231131", "213113", "213311", "213131",
    "311123", "311321", "331121", "312113", "312311", "332111", "314111", "221411", "431111",
    "111224", "111422", "121124", "121421", "141122", "141221", "112214", "112412", "122114",
    "122411", "142112", "142211", "241211", "221114", "413111", "241112", "134111", "111242",
    "121142", "121241", "114212", "124112", "124211", "411212", "421112", "421211", "212141",
    "214121", "412121", "111143", "111341", "131141", "114113", "114311", "411113", "411311",
    "113141", "114131", "311141", "411131", "211412", "211214", "211232", "2331112",
];

/// A Code 128 (set B) barcode: printable ASCII. `module` is the narrowest
/// bar, mm. The text is scored underneath when `human` is set.
pub fn barcode(text: &str, module: f64, height: f64, human: bool) -> Option<Parts> {
    if text.is_empty() || !text.chars().all(|c| (' '..='~').contains(&c)) {
        return None;
    }
    let mut codes = vec![104usize]; // Start B
    codes.extend(text.chars().map(|c| c as usize - 32));
    let check = codes
        .iter()
        .enumerate()
        .map(|(i, &c)| if i == 0 { c } else { c * i })
        .sum::<usize>()
        % 103;
    codes.push(check);
    codes.push(106); // Stop
    let quiet = 10.0 * module;
    let mut x = quiet;
    let mut bars = BezPath::new();
    for c in codes {
        for (i, w) in CODE128[c].chars().enumerate() {
            let w = w.to_digit(10).expect("digit") as f64 * module;
            if i % 2 == 0 {
                bars.extend(rect(x, 0.0, x + w, height).elements().iter().copied());
            }
            x += w;
        }
    }
    let mut out = vec![(Role::Engrave, bars)];
    let total = x + quiet;
    // The quiet zones are part of the code: a scored frame shows them.
    out.push((
        Role::Score,
        rect(0.0, if human { -height * 0.3 } else { 0.0 }, total, height),
    ));
    if human {
        let h = (height * 0.16).clamp(2.0, 6.0);
        out.push((Role::Score, label(text, total / 2.0, -h * 1.3, h)));
    }
    Some(to_origin(out))
}

// ---- gear ------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GearParams {
    pub teeth: u32,
    /// Module: pitch diameter / teeth, mm. Gears that mesh share it.
    pub module: f64,
    pub pressure_deg: f64,
    pub bore: f64,
    /// Thinner teeth, so gears don't bind (mm at the pitch circle).
    pub backlash: f64,
}

impl Default for GearParams {
    fn default() -> Self {
        Self {
            teeth: 20,
            module: 2.0,
            pressure_deg: 20.0,
            bore: 5.0,
            backlash: 0.1,
        }
    }
}

fn inv(a: f64) -> f64 {
    a.tan() - a
}

/// An involute spur gear, centred at (r, r) where r is its outside radius.
pub fn gear(p: &GearParams) -> Parts {
    let z = p.teeth.max(6) as f64;
    let m = p.module.max(0.2);
    let alpha = p.pressure_deg.clamp(10.0, 35.0).to_radians();
    let rp = m * z / 2.0;
    let ra = rp + m;
    let rf = (rp - 1.25 * m).max(0.1);
    let rb = rp * alpha.cos();
    // Half the tooth's angular thickness at the pitch circle.
    let half = (std::f64::consts::PI * m / 2.0 - p.backlash.max(0.0)) / (2.0 * rp);
    let at = |r: f64, a: f64| Point::new(r * a.cos(), r * a.sin());
    let flank = |r: f64| if r <= rb { 0.0 } else { inv((rb / r).acos()) };
    let steps = 12;
    let r_start = rf.max(rb);
    let radii: Vec<f64> = (0..=steps)
        .map(|i| r_start + (ra - r_start) * i as f64 / steps as f64)
        .collect();
    let mut pts: Vec<Point> = Vec::new();
    for k in 0..z as usize {
        let c = 2.0 * std::f64::consts::PI * k as f64 / z;
        let base = half + inv(alpha);
        // Rising flank (clockwise side of the tooth).
        if rf < rb {
            pts.push(at(rf, c - base));
        }
        for &r in &radii {
            pts.push(at(r, c - base + flank(r)));
        }
        // Tip.
        let (t0, t1) = (c - base + flank(ra), c + base - flank(ra));
        for i in 1..4 {
            pts.push(at(ra, t0 + (t1 - t0) * i as f64 / 4.0));
        }
        for &r in radii.iter().rev() {
            pts.push(at(r, c + base - flank(r)));
        }
        if rf < rb {
            pts.push(at(rf, c + base));
        }
        // Root, to the next tooth.
        let next = 2.0 * std::f64::consts::PI * (k + 1) as f64 / z - base;
        let from = c + base;
        for i in 1..6 {
            pts.push(at(rf, from + (next - from) * i as f64 / 6.0));
        }
    }
    let mut path = BezPath::new();
    path.move_to(pts[0]);
    for q in &pts[1..] {
        path.line_to(*q);
    }
    path.close_path();
    let mut out = vec![(Role::Cut, path)];
    if p.bore > 0.0 && p.bore < 2.0 * rf {
        out.push((
            Role::Cut,
            kurbo::Circle::new(Point::ORIGIN, p.bore / 2.0).to_path(0.01),
        ));
    }
    // The pitch circle, scored: where gears touch; centres are rp1 + rp2 apart.
    out.push((
        Role::Score,
        kurbo::Circle::new(Point::ORIGIN, rp).to_path(0.01),
    ));
    let t = kurbo::Affine::translate((ra, ra));
    for (_, p) in &mut out {
        p.apply_affine(t);
    }
    out
}

/// Distance between the centres of two meshing gears.
pub fn gear_centres(module: f64, teeth_a: u32, teeth_b: u32) -> f64 {
    module * (teeth_a + teeth_b) as f64 / 2.0
}

// ---- living hinge -----------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct HingeParams {
    /// Size of the bending area: across the bend × along it.
    pub width: f64,
    pub height: f64,
    /// Distance between cut lines (smaller bends tighter, but is weaker).
    pub spacing: f64,
    /// Uncut bridge between cuts in a line.
    pub bridge: f64,
    /// Length of each cut.
    pub cut: f64,
    /// Score the outline of the area too.
    pub frame: bool,
}

impl Default for HingeParams {
    fn default() -> Self {
        Self {
            width: 40.0,
            height: 60.0,
            spacing: 1.5,
            bridge: 3.0,
            cut: 15.0,
            frame: true,
        }
    }
}

/// Staggered parallel cuts that let a stiff sheet bend.
pub fn living_hinge(p: &HingeParams) -> Parts {
    let mut path = BezPath::new();
    let pitch = p.cut.max(1.0) + p.bridge.max(0.5);
    let cols = (p.width / p.spacing.max(0.3)).floor() as usize;
    for i in 0..=cols {
        let x = i as f64 * p.spacing.max(0.3);
        // Every other line is shifted by half a pitch.
        let mut y = if i % 2 == 0 { -pitch / 2.0 } else { 0.0 } + p.bridge / 2.0;
        while y < p.height {
            let (a, b) = (y.max(0.0), (y + p.cut).min(p.height));
            // Lines that would leave a stub shorter than the bridge run
            // through to the edge, so the edge strips aren't held by a thread.
            if b - a > 0.5 {
                path.move_to((x, a));
                path.line_to((x, b));
            }
            y += pitch;
        }
    }
    let mut out = vec![(Role::Cut, path)];
    if p.frame {
        out.push((
            Role::Score,
            rect(0.0, 0.0, cols as f64 * p.spacing.max(0.3), p.height),
        ));
    }
    out
}

// ---- shapes ------------------------------------------------------------------

/// A regular polygon with `n` sides around a circle of radius `r`.
pub fn polygon(n: u32, r: f64) -> BezPath {
    star(n, r, r)
}

/// A star with `n` points between radii `inner` and `outer`.
pub fn star(n: u32, outer: f64, inner: f64) -> BezPath {
    let n = n.max(3);
    let star = (inner - outer).abs() > 1e-9;
    let k = if star { 2 * n } else { n };
    let mut p = BezPath::new();
    for i in 0..k {
        let a = std::f64::consts::FRAC_PI_2 + std::f64::consts::TAU * i as f64 / k as f64;
        let r = if star && i % 2 == 1 { inner } else { outer };
        let q = Point::new(outer + r * a.cos(), outer + r * a.sin());
        if i == 0 {
            p.move_to(q)
        } else {
            p.line_to(q)
        }
    }
    p.close_path();
    p
}

pub fn rounded_rect(w: f64, h: f64, r: f64) -> BezPath {
    kurbo::RoundedRect::new(0.0, 0.0, w, h, r.min(w / 2.0).min(h / 2.0)).to_path(0.01)
}

// ---- test pieces ----------------------------------------------------------

/// Kerf test: a strip cut into `n` pieces `piece` mm wide. Push the pieces
/// together and measure: kerf = (n × piece − measured) / n.
pub fn kerf_test(n: u32, piece: f64, height: f64) -> Parts {
    let n = n.clamp(2, 40);
    let w = n as f64 * piece;
    let mut cut = rect(0.0, 0.0, w, height);
    for i in 1..n {
        let x = i as f64 * piece;
        cut.move_to((x, 0.0));
        cut.line_to((x, height));
    }
    let h = (height * 0.18).clamp(2.0, 4.0);
    let mut score = BezPath::new();
    for i in 0..n {
        let c = (i as f64 + 0.5) * piece;
        let t = format!("{}", i + 1);
        if text_width(&t, h) < piece - 1.0 {
            score.extend(
                label(&t, c, height / 2.0 - h / 2.0, h)
                    .elements()
                    .iter()
                    .copied(),
            );
        }
    }
    vec![(Role::Cut, cut), (Role::Score, score)]
}

/// The kerf from the kerf test's measurement.
pub fn kerf_from(n: u32, piece: f64, measured: f64) -> f64 {
    ((n as f64 * piece - measured) / n as f64).max(0.0)
}

/// Press-fit comb: slots from `from` to `to` mm wide, labelled. Slide a
/// scrap of the material into each; the snug one is your joint width.
pub fn fit_comb(from: f64, to: f64, step: f64, depth: f64) -> Parts {
    let step = step.max(0.01);
    let n = (((to - from) / step).round() as usize + 1).clamp(2, 40);
    let tooth = 6.0;
    let mut x = tooth;
    let mut slots = Vec::new();
    for i in 0..n {
        let w = from + i as f64 * step;
        slots.push((x, w));
        x += w + tooth;
    }
    let total_w = x;
    let body = 12.0;
    let total_h = body + depth;
    let base = rect(0.0, 0.0, total_w, total_h);
    let cutouts: Vec<BezPath> = slots
        .iter()
        .map(|&(x, w)| rect(x, body, x + w, total_h + 0.01))
        .collect();
    let mut all: Vec<&BezPath> = vec![&base];
    all.extend(cutouts.iter());
    let comb = geom::boolean(&all, BoolOp::Subtract).unwrap_or(base);
    let mut rotated = BezPath::new();
    for &(x, w) in &slots {
        let t = format!("{:.2}", w);
        let h = 2.2;
        let mut p = text_path(&t, Point::ORIGIN, h);
        let c = x + w / 2.0;
        p.apply_affine(
            kurbo::Affine::translate((c + h / 2.0, 1.0))
                * kurbo::Affine::rotate(std::f64::consts::FRAC_PI_2),
        );
        rotated.extend(p.elements().iter().copied());
    }
    vec![(Role::Cut, comb), (Role::Score, rotated)]
}

/// A ruler for checking the machine's scale: a square `size` mm with
/// millimetre ticks on two sides and a circle to check roundness.
pub fn scale_ruler(size: f64) -> Parts {
    let size = size.clamp(20.0, 500.0);
    let mut ticks = BezPath::new();
    let n = size.floor() as usize;
    for i in 0..=n {
        let v = i as f64;
        let len = if i % 10 == 0 {
            6.0
        } else if i % 5 == 0 {
            4.0
        } else {
            2.0
        };
        ticks.move_to((v, 0.0));
        ticks.line_to((v, len));
        ticks.move_to((0.0, v));
        ticks.line_to((len, v));
    }
    for i in (10..=n).step_by(10) {
        let t = format!("{i}");
        ticks.extend(label(&t, i as f64, 7.5, 2.5).elements().iter().copied());
        let mut p = text_path(&t, Point::ORIGIN, 2.5);
        p.apply_affine(
            kurbo::Affine::translate((7.5 + 2.5, i as f64 - text_width(&t, 2.5) / 2.0))
                * kurbo::Affine::rotate(std::f64::consts::FRAC_PI_2),
        );
        ticks.extend(p.elements().iter().copied());
    }
    let c = size / 2.0;
    let r = (size * 0.3).min(50.0);
    ticks.extend(
        kurbo::Circle::new((c + 3.0, c + 3.0), r)
            .to_path(0.01)
            .elements()
            .iter()
            .copied(),
    );
    let note = format!("{size:.0} MM");
    ticks.extend(
        label(&note, c + 3.0, c + 1.5, 3.0)
            .elements()
            .iter()
            .copied(),
    );
    vec![
        (Role::Cut, rect(0.0, 0.0, size, size)),
        (Role::Score, ticks),
    ]
}

/// The laser offset target: a cross with millimetre scales (±12 mm),
/// centred on 0,0. Burn it where the nozzle made a mark, then read where
/// the mark sits on the scales.
pub fn offset_target() -> BezPath {
    let mut p = BezPath::new();
    let reach = 12.0;
    p.move_to((-reach, 0.0));
    p.line_to((reach, 0.0));
    p.move_to((0.0, -reach));
    p.line_to((0.0, reach));
    for i in -12i32..=12 {
        if i == 0 {
            continue;
        }
        let v = i as f64;
        let len = if i % 10 == 0 {
            3.0
        } else if i % 5 == 0 {
            2.0
        } else {
            1.0
        };
        p.move_to((v, 0.0));
        p.line_to((v, -len));
        p.move_to((0.0, v));
        p.line_to((-len, v));
    }
    for i in [-10i32, -5, 5, 10] {
        let t = format!("{}", i.abs());
        p.extend(label(&t, i as f64, -5.5, 1.6).elements().iter().copied());
        let w = text_width(&t, 1.6);
        p.extend(
            text_path(&t, Point::new(-4.0 - w, i as f64 - 0.8), 1.6)
                .elements()
                .iter()
                .copied(),
        );
    }
    // Which way is plus.
    p.extend(
        text_path("X+", Point::new(reach + 1.0, -0.8), 1.6)
            .elements()
            .iter()
            .copied(),
    );
    p.extend(
        text_path("Y+", Point::new(-1.5, reach + 1.0), 1.6)
            .elements()
            .iter()
            .copied(),
    );
    p
}

// ---- nesting ---------------------------------------------------------------

/// Where one part goes: move it by `offset` after turning it 90° about its
/// lower-left corner if `turned`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Placement {
    pub offset: kurbo::Vec2,
    pub turned: bool,
}

/// Packs parts (by their bounding boxes) into `area`, `gap` mm apart, in
/// rows from the bottom-left; tallest first. Parts may turn 90° when
/// `rotate` is set. Parts that don't fit get None.
pub fn nest(parts: &[Rect], area: Rect, gap: f64, rotate: bool) -> Vec<Option<Placement>> {
    let mut order: Vec<usize> = (0..parts.len()).collect();
    // Lay parts flat (wider than tall) so rows stay low, tallest first.
    let size = |i: usize, turned: bool| {
        let r = parts[i];
        if turned {
            (r.height(), r.width())
        } else {
            (r.width(), r.height())
        }
    };
    let flat = |i: usize| rotate && parts[i].height() > parts[i].width();
    order.sort_by(|&a, &b| size(b, flat(b)).1.total_cmp(&size(a, flat(a)).1));
    let mut out = vec![None; parts.len()];
    let (mut x, mut y, mut row_h) = (area.x0, area.y0, 0.0f64);
    for i in order {
        let mut turned = flat(i);
        let (mut w, mut h) = size(i, turned);
        if rotate && w > area.width() && h <= area.width() {
            turned = !turned;
            (w, h) = size(i, turned);
        }
        if x + w > area.x1 + 1e-9 && x > area.x0 {
            x = area.x0;
            y += row_h + gap;
            row_h = 0.0;
        }
        if x + w > area.x1 + 1e-9 || y + h > area.y1 + 1e-9 {
            continue;
        }
        let r = parts[i];
        // A 90° turn about the lower-left corner moves the box to the left
        // of that corner: (x0 - h, y0) .. (x0, y0 + w).
        let origin = if turned {
            Point::new(r.x0 - r.height(), r.y0)
        } else {
            Point::new(r.x0, r.y0)
        };
        out[i] = Some(Placement {
            offset: Point::new(x, y) - origin,
            turned,
        });
        x += w + gap;
        row_h = row_h.max(h);
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn nesting_packs_rows_and_turns_tall_parts() {
        let parts = vec![
            Rect::new(0.0, 0.0, 10.0, 30.0),
            Rect::new(50.0, 50.0, 70.0, 60.0),
            Rect::new(0.0, 0.0, 500.0, 5.0),
        ];
        let area = Rect::new(0.0, 0.0, 100.0, 100.0);
        let p = nest(&parts, area, 2.0, true);
        assert!(p[0].unwrap().turned, "tall part lies flat");
        assert!(p[2].is_none(), "too long for the area");
        let b = p[1].unwrap();
        assert!(!b.turned);
        let placed = parts[1] + b.offset;
        assert!(
            area.contains(Point::new(placed.x0, placed.y0))
                && area.contains(Point::new(placed.x1, placed.y1))
        );
    }

    use super::*;

    fn area(p: &BezPath) -> f64 {
        geom::flatten(p, 0.01)
            .closed
            .iter()
            .map(|c| geom::signed_area(c))
            .sum::<f64>()
            .abs()
    }

    #[test]
    fn box_panels_interlock() {
        let p = BoxParams {
            width: 60.0,
            depth: 40.0,
            height: 30.0,
            inside: false,
            thickness: 3.0,
            finger: 10.0,
            lid: true,
            labels: false,
        };
        let parts = finger_box(&p);
        assert_eq!(parts.iter().filter(|(r, _)| *r == Role::Cut).count(), 6);
        // A side and its mating front edge: the fingers of one fill the
        // slots of the other, so along a shared edge the removed lengths
        // add up to the edge length.
        let n = notches(30.0, 10.0, true);
        let m = notches(30.0, 10.0, false);
        let sum: f64 = n.iter().chain(m.iter()).map(|(a, b)| b - a).sum();
        assert!((sum - 30.0).abs() < 1e-9);
        assert!(n.len() + m.len() == 3);
        // Panels lose material at the joints but stay one piece.
        for (_, path) in &parts {
            assert_eq!(geom::flatten(path, 0.01).closed.len(), 1);
        }
    }

    #[test]
    fn qr_and_barcode() {
        let q = qr_code("https://example.com", 30.0, QrLevel::Medium, 2, false).unwrap();
        let b = q[0].1.bounding_box();
        assert!(b.width() <= 30.0 + 1e-6 && b.width() > 20.0);
        let inv = qr_code("hi", 30.0, QrLevel::Low, 2, true).unwrap();
        assert!(area(&inv[0].1) > 0.0);
        let bc = barcode("OL-0042", 0.3, 15.0, true).unwrap();
        assert_eq!(bc[0].0, Role::Engrave);
        assert!(barcode("é", 0.3, 10.0, false).is_none());
        // Start B + 7 chars + check + stop: 10 symbols of 11 modules + 2.
        let bars_w = bc[0].1.bounding_box().width();
        assert!(
            (bars_w - (10.0 * 11.0 + 2.0) * 0.3).abs() < 0.31,
            "{bars_w}"
        );
    }

    #[test]
    fn gear_has_the_right_size() {
        let g = gear(&GearParams {
            teeth: 20,
            module: 2.0,
            ..Default::default()
        });
        let b = g[0].1.bounding_box();
        assert!((b.width() - 44.0).abs() < 0.2, "{}", b.width());
        assert_eq!(gear_centres(2.0, 20, 10), 30.0);
        assert_eq!(geom::flatten(&g[0].1, 0.01).closed.len(), 1);
    }

    #[test]
    fn tests_and_shapes() {
        assert!((kerf_from(10, 5.0, 48.5) - 0.15).abs() < 1e-9);
        let k = kerf_test(10, 5.0, 20.0);
        assert!((k[0].1.bounding_box().width() - 50.0).abs() < 1e-9);
        let c = fit_comb(2.8, 3.2, 0.05, 10.0);
        assert_eq!(geom::flatten(&c[0].1, 0.01).closed.len(), 1);
        let h = living_hinge(&HingeParams::default());
        assert!(!h[0].1.elements().is_empty());
        let s = star(5, 10.0, 4.0);
        assert_eq!(s.elements().len(), 11);
        assert!(!scale_ruler(100.0).is_empty());
    }
}
