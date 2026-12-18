// SPDX-License-Identifier: AGPL-3.0-or-later
//! A small drawing kit for the explanations: a soft stage to draw on,
//! wood seen from above and from the side, the laser head with its beam,
//! burn marks, dimensions and captions. Shapes are shaded with gentle
//! gradients and soft shadows, so the pictures read like small product
//! renders in both the dark and the light theme.

use egui::epaint::{Mesh, Shadow};
use egui::{pos2, vec2, Align2, Color32, CornerRadius, FontId, Painter, Pos2, Rect, Shape, Stroke};

use crate::theme;

pub const TAU: f32 = std::f32::consts::TAU;

/// Seconds for the animations, or a fixed moment when they're off.
pub fn time(p: &Painter) -> f32 {
    if theme::animations_on() {
        (p.ctx().input(|i| i.time) % 3600.0) as f32
    } else {
        1.3
    }
}

/// 0 → 1 → 0 over `period` seconds, eased.
pub fn wave(t: f32, period: f32) -> f32 {
    0.5 - 0.5 * (t / period * TAU).cos()
}

/// 0 → 1 over `period` seconds, then again.
pub fn saw(t: f32, period: f32) -> f32 {
    (t / period).fract()
}

/// Smooth start and stop.
pub fn ease(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

pub fn mix(a: Color32, b: Color32, k: f32) -> Color32 {
    let k = k.clamp(0.0, 1.0);
    let m = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * k).round() as u8;
    Color32::from_rgba_premultiplied(
        m(a.r(), b.r()),
        m(a.g(), b.g()),
        m(a.b(), b.b()),
        m(a.a(), b.a()),
    )
}

pub fn lerp_pos(a: Pos2, b: Pos2, k: f32) -> Pos2 {
    a + (b - a) * k
}

// ---------- Colours ----------

/// Plywood, top: light and dark ends of its shading, and its grain.
pub const WOOD_HI: Color32 = Color32::from_rgb(0xec, 0xd2, 0xab);
pub const WOOD_LO: Color32 = Color32::from_rgb(0xd5, 0xb0, 0x80);
pub const WOOD_GRAIN: Color32 = Color32::from_rgba_premultiplied(0x15, 0x0e, 0x07, 0x30);
/// The cut edge of plywood: lighter and darker plies.
pub const PLY_A: Color32 = Color32::from_rgb(0xe6, 0xc8, 0x9b);
pub const PLY_B: Color32 = Color32::from_rgb(0xcf, 0xa8, 0x76);
/// A burn on wood, darkest.
pub const BURN: Color32 = Color32::from_rgb(0x3a, 0x22, 0x12);
/// The laser's colour where it meets the surface.
pub const HOT: Color32 = Color32::from_rgb(0xff, 0xf3, 0xe2);

pub fn beam_color() -> Color32 {
    theme::accent()
}

/// Text on the stage.
pub fn ink() -> Color32 {
    theme::text()
}

pub fn soft_ink() -> Color32 {
    theme::muted()
}

/// Thin lines on the stage: guides, dimension lines.
pub fn hairline() -> Color32 {
    if theme::is_dark() {
        Color32::from_white_alpha(70)
    } else {
        Color32::from_black_alpha(70)
    }
}

/// A burn of strength 0–1: from a faint scorch to deep brown.
pub fn burn(k: f32) -> Color32 {
    let k = k.clamp(0.0, 1.0);
    let scorch = Color32::from_rgb(0xb8, 0x8a, 0x55);
    mix(scorch, BURN, k.powf(0.8))
}

// ---------- Basic shapes ----------

/// Points round a rounded rectangle, clockwise from the top-left.
pub fn round_rect_points(r: Rect, rad: f32) -> Vec<Pos2> {
    let rad = rad.min(r.width() * 0.5).min(r.height() * 0.5).max(0.0);
    let mut pts = Vec::with_capacity(32);
    let corners = [
        (pos2(r.right() - rad, r.top() + rad), -0.25),
        (pos2(r.right() - rad, r.bottom() - rad), 0.0),
        (pos2(r.left() + rad, r.bottom() - rad), 0.25),
        (pos2(r.left() + rad, r.top() + rad), 0.5),
    ];
    for (c, start) in corners {
        for k in 0..=6 {
            let a = (start + 0.25 * k as f32 / 6.0) * TAU;
            pts.push(c + vec2(a.cos(), a.sin()) * rad);
        }
    }
    pts
}

/// A rounded rectangle filled with a vertical gradient.
pub fn round_grad(p: &Painter, r: Rect, rad: f32, top: Color32, bottom: Color32) {
    let pts = round_rect_points(r, rad);
    let col = |q: Pos2| mix(top, bottom, (q.y - r.top()) / r.height().max(1.0));
    let mut m = Mesh::default();
    m.colored_vertex(r.center(), col(r.center()));
    for q in &pts {
        m.colored_vertex(*q, col(*q));
    }
    let n = pts.len() as u32;
    for i in 0..n {
        m.add_triangle(0, 1 + i, 1 + (i + 1) % n);
    }
    p.add(m);
    // A hairline in the edge colour keeps the outline smooth.
    p.add(Shape::closed_line(
        pts,
        Stroke::new(0.8, mix(top, bottom, 0.5).gamma_multiply(0.6)),
    ));
}

/// A horizontal gradient in a plain rectangle.
pub fn grad_h(p: &Painter, r: Rect, left: Color32, right: Color32) {
    let mut m = Mesh::default();
    m.colored_vertex(r.left_top(), left);
    m.colored_vertex(r.right_top(), right);
    m.colored_vertex(r.left_bottom(), left);
    m.colored_vertex(r.right_bottom(), right);
    m.add_triangle(0, 1, 2);
    m.add_triangle(1, 3, 2);
    p.add(m);
}

/// A soft shadow under `r`, as if lit from above.
pub fn shadow(p: &Painter, r: Rect, rad: f32, depth: f32) {
    let alpha = if theme::is_dark() { 150 } else { 45 };
    let s = Shadow {
        offset: [0, (depth * 0.6) as i8],
        blur: (depth * 2.0).min(60.0) as u8,
        spread: 0,
        color: Color32::from_black_alpha(alpha),
    };
    p.add(s.as_shape(r, CornerRadius::same(rad as u8)));
}

/// A soft glow: bright in the middle, fading out.
pub fn glow(p: &Painter, c: Pos2, radius: f32, color: Color32) {
    theme::glow(p, c, radius, color);
}

/// A polyline with round, soft edges: a burn mark or a drawn line.
pub fn stroke_path(p: &Painter, pts: &[Pos2], width: f32, color: Color32) {
    if pts.len() < 2 {
        return;
    }
    p.add(Shape::line(pts.to_vec(), Stroke::new(width, color)));
    // Round the ends.
    if width > 2.0 {
        p.circle_filled(pts[0], width * 0.5, color);
        p.circle_filled(pts[pts.len() - 1], width * 0.5, color);
    }
}

/// A dashed polyline.
pub fn dashed(p: &Painter, pts: &[Pos2], width: f32, color: Color32, dash: f32, gap: f32) {
    p.extend(Shape::dashed_line(
        pts,
        Stroke::new(width, color),
        dash,
        gap,
    ));
}

/// A small arrow head at `tip`, pointing along `dir`.
pub fn arrow_head(p: &Painter, tip: Pos2, dir: egui::Vec2, size: f32, color: Color32) {
    let d = dir.normalized();
    let n = vec2(-d.y, d.x);
    p.add(Shape::convex_polygon(
        vec![
            tip,
            tip - d * size + n * size * 0.55,
            tip - d * size - n * size * 0.55,
        ],
        color,
        Stroke::NONE,
    ));
}

/// A line with an arrow at the end.
pub fn arrow(p: &Painter, from: Pos2, to: Pos2, width: f32, color: Color32) {
    let d = to - from;
    if d.length() < 1.0 {
        return;
    }
    let head = (width * 3.5).max(5.0);
    p.line_segment(
        [from, to - d.normalized() * head * 0.6],
        Stroke::new(width, color),
    );
    arrow_head(p, to, d, head, color);
}

/// A dimension: a thin line with end ticks and a label in the middle.
pub fn dim(p: &Painter, a: Pos2, b: Pos2, label: &str, color: Color32) {
    let d = (b - a).normalized();
    let n = vec2(-d.y, d.x);
    let s = Stroke::new(1.0, color);
    p.line_segment([a, b], s);
    arrow_head(p, a, -d, 5.0, color);
    arrow_head(p, b, d, 5.0, color);
    p.line_segment([a - n * 4.0, a + n * 4.0], s);
    p.line_segment([b - n * 4.0, b + n * 4.0], s);
    if !label.is_empty() {
        let mid = lerp_pos(a, b, 0.5);
        let horizontal = d.x.abs() >= d.y.abs();
        let (pos, align) = if horizontal {
            (mid - vec2(0.0, 4.0), Align2::CENTER_BOTTOM)
        } else {
            (mid + vec2(6.0, 0.0), Align2::LEFT_CENTER)
        };
        pill_text(p, pos, align, label, color);
    }
}

/// Text on a small rounded backing, so it reads over anything.
pub fn pill_text(p: &Painter, pos: Pos2, align: Align2, text: &str, color: Color32) -> Rect {
    let font = FontId::proportional(10.5);
    let galley = p.layout_no_wrap(text.to_string(), font, color);
    let size = galley.size() + vec2(10.0, 4.0);
    let r = align.anchor_size(pos, size);
    let back = if theme::is_dark() {
        Color32::from_rgba_unmultiplied(24, 26, 30, 215)
    } else {
        Color32::from_rgba_unmultiplied(250, 250, 252, 225)
    };
    p.rect_filled(r, size.y * 0.5, back);
    p.galley(r.min + vec2(5.0, 2.0), galley, color);
    r
}

/// A caption no wider than `max_w`: the type gets a little smaller if
/// needed (long words in some languages).
pub fn caption_in(p: &Painter, pos: Pos2, max_w: f32, text: &str) {
    caption_sized(p, pos, max_w, text, soft_ink(), 11.0);
}

/// A caption that stands out (the one being shown), no wider than `max_w`.
pub fn caption_on_in(p: &Painter, pos: Pos2, max_w: f32, text: &str, on: bool) {
    let color = if on { ink() } else { soft_ink() };
    caption_sized(p, pos, max_w, text, color, if on { 11.5 } else { 11.0 });
}

fn caption_sized(p: &Painter, pos: Pos2, max_w: f32, text: &str, color: Color32, size: f32) {
    let mut s = size;
    let mut g = p.layout_no_wrap(text.to_string(), FontId::proportional(s), color);
    while g.size().x > max_w - 4.0 && s > 8.5 {
        s -= 0.5;
        g = p.layout_no_wrap(text.to_string(), FontId::proportional(s), color);
    }
    let r = Align2::CENTER_TOP.anchor_size(pos, g.size());
    p.galley(r.min, g, color);
}

/// A numbered badge, like the order of cuts.
pub fn badge(p: &Painter, c: Pos2, n: &str, color: Color32) {
    p.circle_filled(c + vec2(0.0, 1.0), 8.0, Color32::from_black_alpha(50));
    p.circle_filled(c, 8.0, color);
    p.text(
        c,
        Align2::CENTER_CENTER,
        n,
        FontId::proportional(10.5),
        theme::readable_on(color),
    );
}

// ---------- The stage ----------

/// The background the pictures sit on: a soft gradient with a light from
/// above, like a product photo.
pub fn stage(p: &Painter, r: Rect) {
    let (top, bottom) = if theme::is_dark() {
        (
            Color32::from_rgb(0x30, 0x33, 0x3a),
            Color32::from_rgb(0x1b, 0x1d, 0x22),
        )
    } else {
        (
            Color32::from_rgb(0xfd, 0xfd, 0xfe),
            Color32::from_rgb(0xe9, 0xe9, 0xee),
        )
    };
    round_grad(p, r, 10.0, top, bottom);
    let light = if theme::is_dark() {
        Color32::from_white_alpha(18)
    } else {
        Color32::from_white_alpha(120)
    };
    let p2 = p.with_clip_rect(r.shrink(1.0));
    glow(&p2, pos2(r.center().x, r.top()), r.width() * 0.55, light);
    // A crisp highlight along the top edge.
    let edge = if theme::is_dark() {
        Color32::from_white_alpha(22)
    } else {
        Color32::from_white_alpha(200)
    };
    p.line_segment(
        [
            pos2(r.left() + 10.0, r.top() + 0.8),
            pos2(r.right() - 10.0, r.top() + 0.8),
        ],
        Stroke::new(1.0, edge),
    );
    let outline = if theme::is_dark() {
        Color32::from_white_alpha(14)
    } else {
        Color32::from_black_alpha(18)
    };
    p.rect_stroke(r, 10.0, Stroke::new(1.0, outline), egui::StrokeKind::Inside);
}

// ---------- Materials ----------

/// A sheet of plywood from above, with a soft shadow and grain.
pub fn wood_top(p: &Painter, r: Rect) {
    shadow(p, r, 6.0, 10.0);
    round_grad(p, r, 5.0, WOOD_HI, WOOD_LO);
    let clip = p.with_clip_rect(r.shrink(1.0));
    let mut k = 0.0f32;
    let mut y = r.top() + 5.0;
    while y < r.bottom() {
        let pts: Vec<Pos2> = (0..=24)
            .map(|i| {
                let x = r.left() + r.width() * i as f32 / 24.0;
                pos2(x, y + ((x - r.left()) * 0.045 + k).sin() * 1.6)
            })
            .collect();
        clip.add(Shape::line(pts, Stroke::new(0.8, WOOD_GRAIN)));
        y += 6.5 + (k * 2.1).sin().abs() * 3.0;
        k += 1.7;
    }
    // Sheen from the top-left.
    clip.add(Shape::convex_polygon(
        vec![
            r.left_top(),
            r.left_top() + vec2(r.width() * 0.45, 0.0),
            r.left_top() + vec2(0.0, r.height() * 0.8),
        ],
        Color32::from_white_alpha(22),
        Stroke::NONE,
    ));
}

/// Plywood cut through, seen from the side: plies in two tones.
pub fn wood_side(p: &Painter, r: Rect) {
    shadow(p, r, 3.0, 8.0);
    let plies = 5;
    for i in 0..plies {
        let h = r.height() / plies as f32;
        let pr = Rect::from_min_size(pos2(r.left(), r.top() + h * i as f32), vec2(r.width(), h));
        let (a, b) = if i % 2 == 0 {
            (PLY_A, mix(PLY_A, PLY_B, 0.3))
        } else {
            (PLY_B, mix(PLY_B, PLY_A, 0.2))
        };
        grad_h(p, pr, a, b);
    }
    // The top surface, lit.
    p.line_segment(
        [r.left_top(), r.right_top()],
        Stroke::new(1.5, Color32::from_rgb(0xf6, 0xe3, 0xc4)),
    );
    p.rect_stroke(
        r,
        1.0,
        Stroke::new(0.8, Color32::from_black_alpha(40)),
        egui::StrokeKind::Inside,
    );
}

/// A V-shaped groove cut down into side-view wood, `depth` px deep.
pub fn groove(p: &Painter, top_mid: Pos2, half_w: f32, depth: f32) {
    if depth <= 0.5 {
        return;
    }
    let pts = vec![
        top_mid + vec2(-half_w, 0.0),
        top_mid + vec2(half_w, 0.0),
        top_mid + vec2(half_w * 0.25, depth),
        top_mid + vec2(-half_w * 0.25, depth),
    ];
    p.add(Shape::convex_polygon(pts, BURN, Stroke::NONE));
    // Charred walls.
    p.add(Shape::line(
        vec![
            top_mid + vec2(-half_w - 1.5, 0.0),
            top_mid + vec2(-half_w * 0.25 - 1.0, depth + 1.0),
            top_mid + vec2(half_w * 0.25 + 1.0, depth + 1.0),
            top_mid + vec2(half_w + 1.5, 0.0),
        ],
        Stroke::new(1.5, Color32::from_rgba_unmultiplied(0x4a, 0x2c, 0x14, 0x90)),
    ));
}

/// The bed of the machine seen from the side: a dark aluminium bar.
pub fn bed_side(p: &Painter, left: f32, right: f32, y: f32) {
    let r = Rect::from_min_max(pos2(left, y), pos2(right, y + 7.0));
    shadow(p, r, 2.0, 6.0);
    round_grad(
        p,
        r,
        2.0,
        Color32::from_rgb(0x9a, 0x9e, 0xa6),
        Color32::from_rgb(0x5c, 0x60, 0x68),
    );
}

/// The machine's bed from above: brushed aluminium with a honeycomb of
/// small holes.
pub fn bed_top(p: &Painter, r: Rect) {
    shadow(p, r, 6.0, 12.0);
    round_grad(
        p,
        r,
        6.0,
        Color32::from_rgb(0xc9, 0xcd, 0xd4),
        Color32::from_rgb(0x8d, 0x92, 0x9b),
    );
    let clip = p.with_clip_rect(r.shrink(3.0));
    let step = 7.0;
    let mut row = 0;
    let mut y = r.top() + 5.0;
    while y < r.bottom() {
        let mut x = r.left() + 5.0 + if row % 2 == 1 { step * 0.5 } else { 0.0 };
        while x < r.right() {
            clip.circle_filled(pos2(x, y), 1.3, Color32::from_black_alpha(55));
            clip.circle_filled(pos2(x, y + 0.6), 0.8, Color32::from_white_alpha(30));
            x += step;
        }
        y += step * 0.866;
        row += 1;
    }
    p.rect_stroke(
        r,
        6.0,
        Stroke::new(1.0, Color32::from_white_alpha(70)),
        egui::StrokeKind::Inside,
    );
}

// ---------- The laser ----------

/// The laser module from the front, its nozzle ending at `tip`.
/// `scale` 1 is about 34 px wide and 46 px tall.
pub fn head(p: &Painter, tip: Pos2, scale: f32, on: bool) {
    let w = 34.0 * scale;
    let h = 40.0 * scale;
    let body = Rect::from_min_max(
        pos2(tip.x - w * 0.5, tip.y - h - 8.0 * scale),
        pos2(tip.x + w * 0.5, tip.y - 8.0 * scale),
    );
    shadow(p, body, 6.0 * scale, 10.0 * scale);
    round_grad(
        p,
        body,
        6.0 * scale,
        Color32::from_rgb(0x4a, 0x4e, 0x57),
        Color32::from_rgb(0x1c, 0x1e, 0x23),
    );
    // Heatsink fins.
    let fins = 5;
    for i in 0..fins {
        let x = body.left() + w * (0.2 + 0.6 * i as f32 / (fins - 1) as f32);
        p.line_segment(
            [
                pos2(x, body.top() + 5.0 * scale),
                pos2(x, body.top() + h * 0.55),
            ],
            Stroke::new(1.6 * scale, Color32::from_black_alpha(90)),
        );
        p.line_segment(
            [
                pos2(x + 1.2 * scale, body.top() + 5.0 * scale),
                pos2(x + 1.2 * scale, body.top() + h * 0.55),
            ],
            Stroke::new(0.8 * scale, Color32::from_white_alpha(28)),
        );
    }
    // Top highlight.
    p.line_segment(
        [
            pos2(body.left() + 6.0 * scale, body.top() + 1.0),
            pos2(body.right() - 6.0 * scale, body.top() + 1.0),
        ],
        Stroke::new(1.0, Color32::from_white_alpha(60)),
    );
    // Status light.
    let led = pos2(body.right() - 7.0 * scale, body.bottom() - 7.0 * scale);
    let led_c = if on {
        beam_color()
    } else {
        Color32::from_rgb(0x3d, 0xd6, 0x6b)
    };
    glow(p, led, 6.0 * scale, led_c.gamma_multiply(0.6));
    p.circle_filled(led, 1.6 * scale, led_c);
    // The nozzle.
    let nz = vec![
        pos2(tip.x - 8.0 * scale, body.bottom()),
        pos2(tip.x + 8.0 * scale, body.bottom()),
        pos2(tip.x + 4.0 * scale, tip.y),
        pos2(tip.x - 4.0 * scale, tip.y),
    ];
    p.add(Shape::convex_polygon(
        nz,
        Color32::from_rgb(0x2a, 0x2c, 0x31),
        Stroke::new(0.8, Color32::from_white_alpha(30)),
    ));
}

/// The laser module seen from above: a rounded square with a lens.
pub fn head_top(p: &Painter, c: Pos2, size: f32, on: bool) {
    let r = Rect::from_center_size(c, vec2(size, size));
    shadow(p, r, size * 0.22, size * 0.5);
    round_grad(
        p,
        r,
        size * 0.22,
        Color32::from_rgb(0x50, 0x54, 0x5d),
        Color32::from_rgb(0x22, 0x24, 0x29),
    );
    p.circle_filled(c, size * 0.2, Color32::from_rgb(0x12, 0x13, 0x16));
    p.circle_stroke(
        c,
        size * 0.2,
        Stroke::new(1.0, Color32::from_white_alpha(40)),
    );
    if on {
        glow(p, c, size * 0.35, beam_color().gamma_multiply(0.8));
        p.circle_filled(c, size * 0.08, HOT);
    }
}

/// The beam from `from` down to `to`, glowing where it lands.
/// `power` 0–1 sets how bright it is.
pub fn beam(p: &Painter, from: Pos2, to: Pos2, power: f32) {
    if power <= 0.01 {
        return;
    }
    let c = beam_color();
    let k = power.clamp(0.0, 1.0);
    p.line_segment(
        [from, to],
        Stroke::new(6.0 * k + 2.0, c.gamma_multiply(0.18 * k)),
    );
    p.line_segment(
        [from, to],
        Stroke::new(2.5, c.gamma_multiply(0.55 + 0.4 * k)),
    );
    p.line_segment(
        [from, to],
        Stroke::new(1.0, HOT.gamma_multiply(0.6 + 0.4 * k)),
    );
    spot(p, to, power);
}

/// Where the beam meets the surface: a hot point in a glow.
pub fn spot(p: &Painter, at: Pos2, power: f32) {
    let k = power.clamp(0.0, 1.0);
    glow(
        p,
        at,
        8.0 + 14.0 * k,
        beam_color().gamma_multiply(0.35 + 0.5 * k),
    );
    glow(p, at, 4.0 + 4.0 * k, HOT.gamma_multiply(0.9));
    p.circle_filled(at, 1.2 + 1.3 * k, HOT);
}

/// The beam from the side as a cone: wide at the lens, narrowest at the
/// focus, then wide again. Returns nothing; draws over `top`..`bottom`.
pub fn focus_cone(p: &Painter, lens: Pos2, focus_y: f32, bottom_y: f32, half_w: f32) {
    let c = beam_color();
    let waist = 1.2;
    let at = |y: f32| -> f32 {
        let total = (focus_y - lens.y).max(1.0);
        waist + (half_w - waist) * ((focus_y - y).abs() / total)
    };
    let pts_l: Vec<Pos2> = [lens.y, focus_y, bottom_y]
        .iter()
        .map(|y| pos2(lens.x - at(*y), *y))
        .collect();
    let pts_r: Vec<Pos2> = [lens.y, focus_y, bottom_y]
        .iter()
        .map(|y| pos2(lens.x + at(*y), *y))
        .collect();
    // Fill as two quads.
    for i in 0..2 {
        let quad = vec![pts_l[i], pts_r[i], pts_r[i + 1], pts_l[i + 1]];
        p.add(Shape::convex_polygon(
            quad,
            c.gamma_multiply(0.22),
            Stroke::NONE,
        ));
    }
    p.add(Shape::line(pts_l, Stroke::new(1.0, c.gamma_multiply(0.8))));
    p.add(Shape::line(pts_r, Stroke::new(1.0, c.gamma_multiply(0.8))));
    p.line_segment(
        [lens, pos2(lens.x, bottom_y)],
        Stroke::new(0.8, HOT.gamma_multiply(0.5)),
    );
}

/// A shape's outline drawn as on the canvas: a thin blue line.
pub fn design_line() -> Color32 {
    Color32::from_rgb(0x2f, 0x7c, 0xf6)
}

/// Points round an ellipse.
pub fn ellipse(c: Pos2, rx: f32, ry: f32, n: usize) -> Vec<Pos2> {
    (0..=n)
        .map(|i| {
            let a = i as f32 / n as f32 * TAU;
            c + vec2(a.cos() * rx, a.sin() * ry)
        })
        .collect()
}

/// Fill lines across a circle of radius `rad` at `angle` (radians),
/// `gap` px apart. Returns each line's two ends.
pub fn hatch_circle(c: Pos2, rad: f32, angle: f32, gap: f32) -> Vec<[Pos2; 2]> {
    let d = vec2(angle.cos(), angle.sin());
    let n = vec2(-d.y, d.x);
    let mut out = Vec::new();
    let mut o = -rad + gap * 0.5;
    while o < rad {
        let half = (rad * rad - o * o).max(0.0).sqrt();
        let m = c + n * o;
        out.push([m - d * half, m + d * half]);
        o += gap;
    }
    out
}

/// Fill lines across a rectangle at `angle`, `gap` px apart.
pub fn hatch_rect(r: Rect, angle: f32, gap: f32) -> Vec<[Pos2; 2]> {
    let d = vec2(angle.cos(), angle.sin());
    let n = vec2(-d.y, d.x);
    let c = r.center();
    let reach = r.size().length() * 0.5;
    let mut out = Vec::new();
    let mut o = -reach;
    while o <= reach {
        let m = c + n * o;
        // Clip the line m + d*s to the rectangle.
        let (mut s0, mut s1) = (-reach * 2.0, reach * 2.0);
        for (pos, dir, lo, hi) in [
            (m.x, d.x, r.left(), r.right()),
            (m.y, d.y, r.top(), r.bottom()),
        ] {
            if dir.abs() < 1e-6 {
                if pos < lo || pos > hi {
                    s0 = 1.0;
                    s1 = 0.0;
                }
            } else {
                let a = (lo - pos) / dir;
                let b = (hi - pos) / dir;
                s0 = s0.max(a.min(b));
                s1 = s1.min(a.max(b));
            }
        }
        if s1 > s0 {
            out.push([m + d * s0, m + d * s1]);
        }
        o += gap;
    }
    out
}
