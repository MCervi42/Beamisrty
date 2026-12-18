// SPDX-License-Identifier: AGPL-3.0-or-later
//! The pictures in the explanations: one per setting, drawn with the kit
//! in [`crate::art`]. Each takes the stage rectangle and the time, so most
//! of them move a little: the head travels, the beam pulses, a value
//! sweeps through its range.

use egui::{pos2, vec2, Align2, Color32, Painter, Pos2, Rect, Shape, Stroke};

use crate::art::{self, *};
use crate::i18n::tr;

/// The stage without its margins, and room for captions at the bottom.
fn inner(r: Rect) -> Rect {
    r.shrink2(vec2(14.0, 12.0))
}

/// `n` panels side by side, with gaps.
fn panels(r: Rect, n: usize, gap: f32) -> Vec<Rect> {
    let w = (r.width() - gap * (n as f32 - 1.0)) / n as f32;
    (0..n)
        .map(|i| {
            Rect::from_min_size(
                pos2(r.left() + i as f32 * (w + gap), r.top()),
                vec2(w, r.height()),
            )
        })
        .collect()
}

/// A panel's drawing area and the point for its caption below.
fn with_caption(r: Rect) -> (Rect, Pos2) {
    let pic = Rect::from_min_max(r.min, pos2(r.right(), r.bottom() - 18.0));
    (pic, pos2(r.center().x, r.bottom() - 15.0))
}

/// Which of `n` items is shown now, `each` seconds apiece.
fn cycle(t: f32, n: usize, each: f32) -> usize {
    ((t / each) as usize) % n
}

fn line(p: &Painter, a: Pos2, b: Pos2, w: f32, c: Color32) {
    p.line_segment([a, b], Stroke::new(w, c));
}

// ---------------------------------------------------------------- Layers

/// Three lines at rising power; the head goes over each in turn.
pub fn power(p: &Painter, r: Rect, t: f32) {
    let r = inner(r);
    let board = Rect::from_min_max(
        pos2(r.left() + 46.0, r.top() + 4.0),
        r.right_bottom() - vec2(0.0, 4.0),
    );
    wood_top(p, board);
    let levels = [(0.2, "20 %"), (0.55, "55 %"), (1.0, "100 %")];
    let active = cycle(t, 3, 2.2);
    let k = ease(saw(t, 2.2) * 1.25);
    for (i, (pw, label)) in levels.iter().enumerate() {
        let y = board.top() + board.height() * (0.24 + 0.26 * i as f32);
        let a = pos2(board.left() + 16.0, y);
        let b = pos2(board.right() - 16.0, y);
        let width = 1.5 + 3.0 * pw;
        let done = if i == active { k } else { 1.0 };
        let end = lerp_pos(a, b, done);
        stroke_path(p, &[a, end], width, burn(*pw));
        pill_text(
            p,
            pos2(r.left(), y),
            Align2::LEFT_CENTER,
            label,
            if i == active { ink() } else { soft_ink() },
        );
        if i == active && done < 1.0 {
            spot(p, end, *pw);
            head_top(p, end + vec2(0.0, -0.5), 20.0, true);
        }
    }
}

/// Slow and fast: the slow line is darker and wider.
pub fn speed(p: &Painter, r: Rect, t: f32) {
    let r = inner(r);
    let board = Rect::from_min_max(
        pos2(r.left() + 46.0, r.top() + 6.0),
        r.right_bottom() - vec2(0.0, 6.0),
    );
    wood_top(p, board);
    let rows = [(tr("Slow"), 1.0, 4.5, 4.2), (tr("Fast"), 0.35, 1.6, 1.4)];
    for (i, (label, dark, width, period)) in rows.iter().enumerate() {
        let y = board.top() + board.height() * (0.32 + 0.38 * i as f32);
        let a = pos2(board.left() + 16.0, y);
        let b = pos2(board.right() - 16.0, y);
        let k = saw(t, *period);
        let end = lerp_pos(a, b, k);
        stroke_path(p, &[a, end], *width, burn(*dark));
        stroke_path(p, &[end, b], *width, burn(*dark).gamma_multiply(0.25));
        spot(p, end, *dark);
        // Motion streaks behind the fast one.
        if i == 1 {
            for s in 1..4 {
                let q = end - vec2(6.0 * s as f32, 0.0);
                if q.x > a.x {
                    p.circle_filled(q, 1.5, beam_color().gamma_multiply(0.25 / s as f32));
                }
            }
        }
        pill_text(p, pos2(r.left(), y), Align2::LEFT_CENTER, label, ink());
    }
}

/// Grooves cut by one, two and three passes; three go through.
pub fn passes(p: &Painter, r: Rect, t: f32) {
    let r = inner(r);
    let cols = panels(r, 3, 10.0);
    let active = cycle(t, 3, 1.8);
    for (i, c) in cols.iter().enumerate() {
        let (pic, cap) = with_caption(*c);
        let slab = Rect::from_min_max(pos2(pic.left(), pic.bottom() - 34.0), pic.right_bottom());
        wood_side(p, slab);
        let depth = slab.height() * (i as f32 + 1.0) / 3.0;
        let mid = pos2(slab.center().x, slab.top());
        art::groove(p, mid, 5.0, depth);
        if i == 2 {
            // Through: light shows underneath.
            line(
                p,
                pos2(mid.x - 1.5, slab.bottom()),
                pos2(mid.x + 1.5, slab.bottom()),
                2.0,
                beam_color().gamma_multiply(0.6),
            );
        }
        let pulse = 0.6 + 0.4 * wave(t, 0.6);
        let tip = pos2(mid.x, slab.top() - 26.0);
        head(p, tip, 0.55, i == active);
        if i == active {
            beam(
                p,
                tip,
                mid + vec2(0.0, depth.min(slab.height() - 1.0)),
                pulse,
            );
        }
        let n = format!("{}×", i + 1);
        caption_on_in(p, cap, c.width(), &n, i == active);
    }
}

/// Fill lines far apart and close together.
pub fn interval(p: &Painter, r: Rect, t: f32) {
    let r = inner(r);
    let cols = panels(r, 2, 14.0);
    for (i, c) in cols.iter().enumerate() {
        let (pic, cap) = with_caption(*c);
        wood_top(p, pic);
        let center = pic.center();
        let rad = pic.height() * 0.38;
        let gap = if i == 0 { 7.0 } else { 2.6 };
        let lines = hatch_circle(center, rad, 0.0, gap);
        let n = lines.len();
        let scan = (saw(t, 3.0) * n as f32) as usize;
        for (k, [a, b]) in lines.iter().enumerate() {
            let col = if i == 1 && k > scan {
                burn(0.7).gamma_multiply(0.25)
            } else {
                burn(0.75)
            };
            line(p, *a, *b, if i == 0 { 2.2 } else { 1.8 }, col);
        }
        if i == 1 && scan < n {
            let [a, b] = lines[scan];
            spot(p, lerp_pos(a, b, saw(t * n as f32, 3.0)), 0.6);
        }
        if i == 0 && lines.len() > 3 {
            let mid = lines.len() / 2;
            let x = center.x + rad + 8.0;
            let ya = lines[mid][0].y;
            let yb = lines[mid + 1][0].y;
            line(
                p,
                pos2(lines[mid][1].x, ya),
                pos2(x + 4.0, ya),
                0.8,
                hairline(),
            );
            line(
                p,
                pos2(lines[mid + 1][1].x, yb),
                pos2(x + 4.0, yb),
                0.8,
                hairline(),
            );
            dim(p, pos2(x, ya - 9.0), pos2(x, ya), "", ink());
            arrow_head(p, pos2(x, yb), vec2(0.0, -1.0), 5.0, ink());
            line(p, pos2(x, yb), pos2(x, yb + 9.0), 1.0, ink());
        }
        caption_in(
            p,
            cap,
            c.width(),
            if i == 0 {
                tr("Wide: lines show")
            } else {
                tr("About the spot size: solid")
            },
        );
    }
}

/// The fill turns from 0° to 90° and back.
pub fn angle(p: &Painter, r: Rect, t: f32) {
    let r = inner(r);
    let board = Rect::from_center_size(r.center(), vec2(r.height() * 1.25, r.height()));
    wood_top(p, board);
    let sq = board.shrink(16.0);
    let a = ease(wave(t, 5.0)) * std::f32::consts::FRAC_PI_2;
    // Screen y goes down; turn counter-clockwise as on the canvas.
    let clip = p.with_clip_rect(sq);
    for [s, e] in hatch_rect(sq.expand(20.0), -a, 4.0) {
        line(&clip, s, e, 2.0, burn(0.75));
    }
    // The angle, on the right.
    let o = pos2(board.right() + 18.0, board.bottom() - 14.0);
    let len = 44.0;
    line(p, o, o + vec2(len, 0.0), 1.0, hairline());
    let dir = vec2(a.cos(), -a.sin());
    art::arrow(p, o, o + dir * len, 1.6, beam_color());
    let arc: Vec<Pos2> = (0..=16)
        .map(|k| {
            let b = a * k as f32 / 16.0;
            o + vec2(b.cos(), -b.sin()) * 22.0
        })
        .collect();
    p.add(Shape::line(
        arc,
        Stroke::new(1.2, beam_color().gamma_multiply(0.8)),
    ));
    pill_text(
        p,
        o + vec2(30.0, -40.0),
        Align2::LEFT_CENTER,
        &format!("{:.0}°", a.to_degrees()),
        ink(),
    );
}

/// One fill against two at right angles.
pub fn crosshatch(p: &Painter, r: Rect, _t: f32) {
    let r = inner(r);
    let cols = panels(r, 2, 14.0);
    for (i, c) in cols.iter().enumerate() {
        let (pic, cap) = with_caption(*c);
        wood_top(p, pic);
        let center = pic.center();
        let rad = pic.height() * 0.38;
        for [a, b] in hatch_circle(center, rad, 0.0, 4.5) {
            line(p, a, b, 1.8, burn(0.6));
        }
        if i == 1 {
            for [a, b] in hatch_circle(center, rad, std::f32::consts::FRAC_PI_2, 4.5) {
                line(p, a, b, 1.8, burn(0.6).gamma_multiply(0.85));
            }
        }
        caption_in(
            p,
            cap,
            c.width(),
            if i == 0 {
                tr("One fill")
            } else {
                tr("Cross-hatch: darker, even")
            },
        );
    }
}

/// Lines in a zig-zag both ways, or always left to right.
pub fn direction(p: &Painter, r: Rect, t: f32) {
    let r = inner(r);
    let cols = panels(r, 2, 14.0);
    for (i, c) in cols.iter().enumerate() {
        let (pic, cap) = with_caption(*c);
        wood_top(p, pic);
        let area = pic.shrink2(vec2(18.0, 14.0));
        let rows = 5;
        let mut path: Vec<(Pos2, Pos2, bool)> = Vec::new(); // from, to, burning
        for k in 0..rows {
            let y = area.top() + area.height() * k as f32 / (rows - 1) as f32;
            let (a, b) = if i == 0 && k % 2 == 1 {
                (pos2(area.right(), y), pos2(area.left(), y))
            } else {
                (pos2(area.left(), y), pos2(area.right(), y))
            };
            if let Some(last) = path.last().map(|s| s.1) {
                path.push((last, a, false));
            }
            path.push((a, b, true));
        }
        // Draw.
        for (a, b, on) in &path {
            if *on {
                line(p, *a, *b, 2.2, burn(0.7));
                let mid = lerp_pos(*a, *b, 0.55);
                arrow_head(p, mid, *b - *a, 6.0, Color32::from_white_alpha(200));
            } else {
                dashed(p, &[*a, *b], 1.0, hairline(), 3.0, 3.0);
            }
        }
        // The head, following the path at a steady speed.
        let lens: Vec<f32> = path.iter().map(|(a, b, _)| (*b - *a).length()).collect();
        let total: f32 = lens.iter().sum();
        let mut d = saw(t, 4.5) * total;
        for (k, (a, b, on)) in path.iter().enumerate() {
            if d <= lens[k] {
                let q = lerp_pos(*a, *b, d / lens[k].max(1e-3));
                if *on {
                    spot(p, q, 0.7);
                } else {
                    p.circle_filled(q, 2.5, hairline());
                }
                break;
            }
            d -= lens[k];
        }
        caption_in(
            p,
            cap,
            c.width(),
            if i == 0 {
                tr("Both ways: faster")
            } else {
                tr("One way: edges line up")
            },
        );
    }
}

/// Two shapes apart: swept together, or one after the other.
pub fn grouping(p: &Painter, r: Rect, _t: f32) {
    let r = inner(r);
    let cols = panels(r, 2, 14.0);
    for (i, c) in cols.iter().enumerate() {
        let (pic, cap) = with_caption(*c);
        wood_top(p, pic);
        let a = Rect::from_center_size(
            pic.left_center() + vec2(pic.width() * 0.25, 0.0),
            vec2(28.0, 40.0),
        );
        let b = Rect::from_center_size(
            pic.left_center() + vec2(pic.width() * 0.75, 0.0),
            vec2(28.0, 40.0),
        );
        let ys: Vec<f32> = (0..6).map(|k| a.top() + 3.0 + k as f32 * 7.0).collect();
        for y in &ys {
            line(p, pos2(a.left(), *y), pos2(a.right(), *y), 2.0, burn(0.7));
            line(p, pos2(b.left(), *y), pos2(b.right(), *y), 2.0, burn(0.7));
        }
        let travel = beam_color().gamma_multiply(0.8);
        if i == 0 {
            for y in &ys {
                dashed(
                    p,
                    &[pos2(a.right() + 2.0, *y), pos2(b.left() - 2.0, *y)],
                    1.0,
                    travel,
                    3.0,
                    3.0,
                );
            }
        } else {
            let from = pos2(a.right() + 2.0, *ys.last().unwrap());
            let to = pos2(b.left() - 2.0, ys[0]);
            dashed(p, &[from, to], 1.2, travel, 4.0, 3.0);
            art::arrow_head(p, to, to - from, 6.0, travel);
            badge(p, a.center_top() - vec2(0.0, 10.0), "1", beam_color());
            badge(p, b.center_top() - vec2(0.0, 10.0), "2", beam_color());
        }
        caption_in(
            p,
            cap,
            c.width(),
            if i == 0 {
                tr("Together")
            } else {
                tr("One by one")
            },
        );
    }
}

/// The head runs past each end of the line with the laser off.
pub fn overscan(p: &Painter, r: Rect, t: f32) {
    let r = inner(r);
    let board = r.shrink2(vec2(0.0, 6.0));
    wood_top(p, board);
    let shape = Rect::from_center_size(
        board.center(),
        vec2(board.width() * 0.5, board.height() * 0.62),
    );
    let os = 34.0;
    // Lines done.
    let rows = 7;
    let k_line = cycle(t, rows, 1.0);
    for k in 0..rows {
        let y = shape.top() + shape.height() * (k as f32 + 0.5) / rows as f32;
        let a = pos2(shape.left(), y);
        let b = pos2(shape.right(), y);
        if k < k_line {
            line(p, a, b, 2.4, burn(0.8));
        }
        if k == k_line {
            // Back and forth over shape + overscan.
            let s = saw(t, 1.0);
            let x0 = shape.left() - os;
            let x1 = shape.right() + os;
            let (from, to) = if k % 2 == 0 { (x0, x1) } else { (x1, x0) };
            let x = from + (to - from) * s;
            let burnt_to = x.clamp(shape.left(), shape.right());
            let start = if k % 2 == 0 {
                shape.left()
            } else {
                shape.right()
            };
            if (k % 2 == 0 && x > shape.left()) || (k % 2 == 1 && x < shape.right()) {
                line(p, pos2(start, y), pos2(burnt_to, y), 2.4, burn(0.8));
            }
            dashed(
                p,
                &[pos2(x0, y), pos2(shape.left(), y)],
                1.0,
                beam_color().gamma_multiply(0.7),
                3.0,
                3.0,
            );
            dashed(
                p,
                &[pos2(shape.right(), y), pos2(x1, y)],
                1.0,
                beam_color().gamma_multiply(0.7),
                3.0,
                3.0,
            );
            let inside = x >= shape.left() && x <= shape.right();
            if inside {
                spot(p, pos2(x, y), 0.8);
            }
            head_top(p, pos2(x, y), 18.0, inside);
        }
    }
    // Edges of the shape, and the overscan marked.
    p.rect_stroke(
        shape,
        0.0,
        Stroke::new(1.0, design_line().gamma_multiply(0.7)),
        egui::StrokeKind::Middle,
    );
    let yd = board.bottom() - 9.0;
    dim(
        p,
        pos2(shape.left() - os, yd),
        pos2(shape.left(), yd),
        "",
        ink(),
    );
    dim(
        p,
        pos2(shape.right(), yd),
        pos2(shape.right() + os, yd),
        "",
        ink(),
    );
    pill_text(
        p,
        pos2(shape.right() + os * 0.5, yd - 4.0),
        Align2::CENTER_BOTTOM,
        tr("laser off"),
        ink(),
    );
}

/// A thin line, and a wide one made of lines side by side.
pub fn line_width(p: &Painter, r: Rect, _t: f32) {
    let r = inner(r);
    let cols = panels(r, 2, 14.0);
    for (i, c) in cols.iter().enumerate() {
        let (pic, cap) = with_caption(*c);
        wood_top(p, pic);
        let center = pic.center();
        let rad = pic.height() * 0.3;
        if i == 0 {
            p.add(Shape::closed_line(
                ellipse(center, rad, rad, 48),
                Stroke::new(1.6, burn(0.8)),
            ));
        } else {
            for k in 0..6 {
                let rr = rad - 6.0 + k as f32 * 2.4;
                p.add(Shape::closed_line(
                    ellipse(center, rr, rr, 64),
                    Stroke::new(1.6, burn(0.75)),
                ));
            }
            let a = pos2(center.x + rad - 7.0, center.y);
            let b = pos2(center.x + rad + 7.0, center.y);
            dim(
                p,
                a + vec2(0.0, -rad - 4.0),
                b + vec2(0.0, -rad - 4.0),
                "",
                ink(),
            );
            line(p, a, a + vec2(0.0, -rad - 8.0), 0.7, hairline());
            line(p, b, b + vec2(0.0, -rad - 8.0), 0.7, hairline());
        }
        caption_in(
            p,
            cap,
            c.width(),
            if i == 0 {
                tr("0: one line")
            } else {
                tr("Wider: lines side by side")
            },
        );
    }
}

/// Lines close-up, with the spot drawn on each: they overlap.
pub fn line_spacing(p: &Painter, r: Rect, t: f32) {
    let r = inner(r);
    let board = r.shrink2(vec2(10.0, 6.0));
    wood_top(p, board);
    let gap = 9.0;
    let n = 6;
    let x0 = board.left() + 30.0;
    let x1 = board.right() - 70.0;
    let top = board.center().y - gap * (n as f32 - 1.0) * 0.5;
    let k = saw(t, 2.5);
    for i in 0..n {
        let y = top + i as f32 * gap;
        line(p, pos2(x0, y), pos2(x1, y), 5.0, burn(0.55));
        p.circle_stroke(
            pos2(x0 + (x1 - x0) * k, y),
            6.0,
            Stroke::new(1.0, beam_color().gamma_multiply(0.7)),
        );
    }
    let x = x1 + 18.0;
    line(p, pos2(x1 + 4.0, top), pos2(x + 6.0, top), 0.7, hairline());
    line(
        p,
        pos2(x1 + 4.0, top + gap),
        pos2(x + 6.0, top + gap),
        0.7,
        hairline(),
    );
    arrow_head(p, pos2(x, top), vec2(0.0, 1.0), 5.0, ink());
    line(p, pos2(x, top - 10.0), pos2(x, top), 1.0, ink());
    arrow_head(p, pos2(x, top + gap), vec2(0.0, -1.0), 5.0, ink());
    line(p, pos2(x, top + gap), pos2(x, top + gap + 10.0), 1.0, ink());
    pill_text(
        p,
        pos2(x + 8.0, top + gap * 0.5),
        Align2::LEFT_CENTER,
        tr("spacing"),
        ink(),
    );
}

/// A square part cut from the sheet: without kerf the cut is centred on
/// the drawn line and the part comes out small; with it, the cut moves
/// out and the part's edge is on the line.
pub fn kerf(p: &Painter, r: Rect, t: f32) {
    let r = inner(r);
    let cols = panels(r, 2, 14.0);
    let pulse = 0.5 + 0.5 * wave(t, 1.6);
    for (i, c) in cols.iter().enumerate() {
        let (pic, cap) = with_caption(*c);
        wood_top(p, pic);
        let side = (pic.height() * 0.62).min(pic.width() * 0.5);
        let drawn = Rect::from_center_size(pic.center(), vec2(side, side));
        let kerf_w = (side * 0.12).max(6.0);
        let mid = if i == 0 {
            drawn
        } else {
            drawn.expand(kerf_w * 0.5)
        };
        let outer = mid.expand(kerf_w * 0.5);
        let part = mid.shrink(kerf_w * 0.5);
        // The cut: a dark ring between outer and part.
        art::round_grad(
            p,
            outer,
            4.0,
            Color32::from_rgb(0x2a, 0x18, 0x0c),
            Color32::from_rgb(0x12, 0x0a, 0x04),
        );
        // The part, lifted a little.
        shadow(p, part, 2.0, 4.0);
        art::round_grad(p, part, 2.0, WOOD_HI, WOOD_LO);
        // The line you drew.
        let pts = vec![
            drawn.left_top(),
            drawn.right_top(),
            drawn.right_bottom(),
            drawn.left_bottom(),
            drawn.left_top(),
        ];
        dashed(
            p,
            &pts,
            1.4,
            design_line().gamma_multiply(0.6 + 0.4 * pulse),
            4.0,
            3.0,
        );
        let (txt, col) = if i == 0 {
            ("19.8 mm", Color32::from_rgb(0xe5, 0x48, 0x4d))
        } else {
            ("20.0 mm", Color32::from_rgb(0x30, 0xb4, 0x55))
        };
        pill_text(p, part.center(), Align2::CENTER_CENTER, txt, col);
        caption_in(
            p,
            cap,
            c.width(),
            if i == 0 {
                tr("Off: part a little small")
            } else {
                tr("On: edge on your line")
            },
        );
    }
}

/// A part with a hole: the hole is cut first.
pub fn inside_first(p: &Painter, r: Rect, t: f32) {
    let r = inner(r);
    let board = r.shrink2(vec2(30.0, 2.0));
    wood_top(p, board);
    let part = Rect::from_center_size(
        board.center(),
        vec2(board.width() * 0.5, board.height() * 0.64),
    );
    let hole_c = part.center();
    let hole_r = part.height() * 0.22;
    let hole = ellipse(hole_c, hole_r, hole_r, 48);
    let outline = round_rect_points(part, 10.0);
    let mut outline_closed = outline.clone();
    outline_closed.push(outline[0]);
    let k = saw(t, 4.0) * 2.2;
    let draw_part = |pts: &[Pos2], frac: f32| {
        let n = ((pts.len() - 1) as f32 * frac.clamp(0.0, 1.0)) as usize;
        if n >= 1 {
            stroke_path(p, &pts[..=n], 2.4, BURN);
        }
        if frac > 0.0 && frac < 1.0 {
            spot(p, pts[n], 0.8);
        }
        p.add(Shape::line(
            pts.to_vec(),
            Stroke::new(1.0, design_line().gamma_multiply(0.35)),
        ));
    };
    draw_part(&hole, k);
    draw_part(&outline_closed, k - 1.0);
    badge(p, hole_c, "1", beam_color());
    badge(p, part.left_top() + vec2(2.0, 2.0), "2", beam_color());
}

/// A part held in the sheet by small bridges.
pub fn tabs(p: &Painter, r: Rect, _t: f32) {
    let r = inner(r);
    let board = r.shrink2(vec2(6.0, 2.0));
    wood_top(p, board);
    let part = Rect::from_min_size(
        board.left_top() + vec2(24.0, 18.0),
        vec2(board.width() * 0.46, board.height() - 36.0),
    );
    let mut pts = round_rect_points(part, 8.0);
    pts.push(pts[0]);
    // Walk the outline; leave a gap at four places along it.
    let lens: Vec<f32> = pts.windows(2).map(|w| (w[1] - w[0]).length()).collect();
    let total: f32 = lens.iter().sum();
    let gaps = [0.12, 0.38, 0.62, 0.88].map(|f| f * total);
    let in_gap = |d: f32| gaps.iter().any(|g| (d - g).abs() < 5.0);
    let mut d = 0.0;
    let mut run: Vec<Pos2> = Vec::new();
    let mut tab = pts[0];
    for (i, l) in lens.iter().enumerate() {
        let steps = (l / 1.0).ceil().max(1.0) as usize;
        for k in 0..steps {
            let f = k as f32 / steps as f32;
            let q = lerp_pos(pts[i], pts[i + 1], f);
            let dd = d + l * f;
            if in_gap(dd) {
                if run.len() > 1 {
                    stroke_path(p, &run, 2.6, BURN);
                }
                run.clear();
                if (dd - gaps[0]).abs() < 0.6 {
                    tab = q;
                }
            } else {
                run.push(q);
            }
        }
        d += l;
    }
    if run.len() > 1 {
        stroke_path(p, &run, 2.6, BURN);
    }
    // A magnifier on one tab.
    let lens_c = pos2(board.right() - 60.0, board.center().y);
    let lens_r = 40.0;
    line(
        p,
        tab,
        lens_c - (lens_c - tab).normalized() * lens_r,
        1.0,
        hairline(),
    );
    shadow(
        p,
        Rect::from_center_size(lens_c, vec2(lens_r * 2.0, lens_r * 2.0)),
        lens_r,
        10.0,
    );
    p.circle_filled(lens_c, lens_r, WOOD_HI);
    let lp = p.with_clip_rect(Rect::from_center_size(
        lens_c,
        vec2(lens_r * 2.0, lens_r * 2.0),
    ));
    // Inside the lens: a cut line with a bridge.
    for (x0, x1) in [
        (lens_c.x - 60.0, lens_c.x - 9.0),
        (lens_c.x + 9.0, lens_c.x + 60.0),
    ] {
        line(&lp, pos2(x0, lens_c.y), pos2(x1, lens_c.y), 7.0, BURN);
    }
    p.circle_stroke(
        lens_c,
        lens_r,
        Stroke::new(2.0, Color32::from_white_alpha(200)),
    );
    p.circle_stroke(
        lens_c,
        lens_r + 1.0,
        Stroke::new(1.0, Color32::from_black_alpha(60)),
    );
    pill_text(
        p,
        lens_c + vec2(0.0, 16.0),
        Align2::CENTER_TOP,
        tr("tab"),
        ink(),
    );
}

/// The cut starts off the part and runs in.
pub fn lead_in(p: &Painter, r: Rect, t: f32) {
    let r = inner(r);
    let board = r.shrink2(vec2(30.0, 2.0));
    wood_top(p, board);
    let c = board.center() + vec2(10.0, 0.0);
    let rad = board.height() * 0.32;
    let start = c + vec2(-rad, 0.0);
    let lead_from = start + vec2(-26.0, -18.0);
    let mut path = vec![lead_from, lerp_pos(lead_from, start, 0.5), start];
    path.extend((1..=64).map(|k| {
        let a = std::f32::consts::PI + k as f32 / 64.0 * art::TAU;
        c + vec2(a.cos(), a.sin()) * rad
    }));
    let k = (saw(t, 4.0) * 1.15).min(1.0);
    let n = ((path.len() - 1) as f32 * k) as usize;
    p.add(Shape::line(
        ellipse(c, rad, rad, 64),
        Stroke::new(1.0, design_line().gamma_multiply(0.4)),
    ));
    if n >= 1 {
        stroke_path(p, &path[..=n], 2.4, BURN);
    }
    if k < 1.0 {
        spot(p, path[n], 0.8);
    }
    p.circle_filled(lead_from, 3.0, beam_color());
    pill_text(
        p,
        lead_from + vec2(-4.0, -4.0),
        Align2::RIGHT_BOTTOM,
        tr("start, on the waste"),
        ink(),
    );
}

/// The cut runs on past where it started.
pub fn overcut(p: &Painter, r: Rect, t: f32) {
    let r = inner(r);
    let board = r.shrink2(vec2(30.0, 2.0));
    wood_top(p, board);
    let c = board.center();
    let rad = board.height() * 0.32;
    let ring = ellipse(c, rad, rad, 64);
    stroke_path(p, &ring, 2.4, BURN);
    let extra: Vec<Pos2> = (0..=12)
        .map(|k| {
            let a = k as f32 / 64.0 * art::TAU;
            c + vec2(a.cos(), a.sin()) * rad
        })
        .collect();
    let pulse = 0.5 + 0.5 * wave(t, 1.6);
    p.add(Shape::line(
        extra.clone(),
        Stroke::new(5.0, beam_color().gamma_multiply(0.25 + 0.3 * pulse)),
    ));
    p.add(Shape::line(extra.clone(), Stroke::new(2.0, beam_color())));
    p.circle_filled(ring[0], 3.0, ink());
    pill_text(
        p,
        ring[0] + vec2(8.0, 0.0),
        Align2::LEFT_CENTER,
        tr("start"),
        ink(),
    );
    pill_text(
        p,
        *extra.last().unwrap() + vec2(8.0, 6.0),
        Align2::LEFT_TOP,
        tr("overcut"),
        ink(),
    );
}

/// Smoke over the cut, and blown away by air.
pub fn air(p: &Painter, r: Rect, t: f32) {
    let r = inner(r);
    let cols = panels(r, 2, 14.0);
    for (i, c) in cols.iter().enumerate() {
        let (pic, cap) = with_caption(*c);
        let slab = Rect::from_min_max(pos2(pic.left(), pic.bottom() - 22.0), pic.right_bottom());
        wood_side(p, slab);
        let at = pos2(slab.center().x, slab.top());
        art::groove(p, at, 4.0, 8.0);
        let tip = pos2(at.x, slab.top() - 30.0);
        // Smoke puffs drifting up (left) or away (right).
        for k in 0..7 {
            let life = saw(t + k as f32 * 0.37, 2.6);
            let (dx, dy) = if i == 0 {
                ((k as f32 * 1.7).sin() * 10.0 * life, -46.0 * life)
            } else {
                (54.0 * life, -10.0 * life - 4.0)
            };
            let q = at + vec2(dx, dy - 2.0);
            let col = Color32::from_rgba_unmultiplied(150, 150, 155, ((1.0 - life) * 110.0) as u8);
            p.circle_filled(q, 4.0 + 7.0 * life, col);
        }
        if i == 0 {
            // A small flame.
            let f = 0.7 + 0.3 * wave(t, 0.25);
            p.add(Shape::convex_polygon(
                vec![
                    at + vec2(-4.0, 0.0),
                    at + vec2(0.0, -12.0 * f),
                    at + vec2(4.0, 0.0),
                ],
                Color32::from_rgb(0xff, 0x9a, 0x2e),
                Stroke::NONE,
            ));
        } else {
            // Air from the nozzle.
            for k in 0..3 {
                let s = saw(t * 1.6 + k as f32 * 0.33, 1.0);
                let a = tip + vec2(-8.0 + 3.0 * k as f32, 2.0 + s * 18.0);
                line(
                    p,
                    a,
                    a + vec2(4.0, 6.0),
                    1.4,
                    Color32::from_rgba_unmultiplied(120, 190, 255, ((1.0 - s) * 200.0) as u8),
                );
            }
        }
        head(p, tip, 0.55, true);
        beam(p, tip, at, 0.8);
        caption_in(
            p,
            cap,
            c.width(),
            if i == 0 {
                tr("Off: smoke and flames")
            } else {
                tr("On: cleaner cut")
            },
        );
    }
}

/// The spot in focus, and wider with the head lifted.
pub fn focus_offset(p: &Painter, r: Rect, _t: f32) {
    let r = inner(r);
    let cols = panels(r, 2, 14.0);
    for (i, c) in cols.iter().enumerate() {
        let (pic, cap) = with_caption(*c);
        let slab = Rect::from_min_max(pos2(pic.left(), pic.bottom() - 18.0), pic.right_bottom());
        wood_side(p, slab);
        let x = slab.center().x;
        let lift = if i == 0 { 0.0 } else { 16.0 };
        let lens = pos2(x, pic.top() + 30.0 - lift);
        let focus_y = slab.top() - lift;
        focus_cone(p, lens, focus_y, slab.top(), 10.0);
        head(p, lens, 0.5, true);
        let w = if i == 0 { 2.0 } else { 9.0 };
        art::glow(
            p,
            pos2(x, slab.top()),
            w * 2.5,
            beam_color().gamma_multiply(0.7),
        );
        p.add(Shape::ellipse_filled(
            pos2(x, slab.top()),
            vec2(w, 1.6),
            HOT,
        ));
        if i == 1 {
            dim(
                p,
                pos2(x + 26.0, focus_y),
                pos2(x + 26.0, slab.top()),
                "",
                ink(),
            );
        }
        caption_in(
            p,
            cap,
            c.width(),
            if i == 0 {
                tr("0: sharp")
            } else {
                tr("Lifted: wider, softer")
            },
        );
    }
}

// ---------------------------------------------------------------- Images

/// Brightness of the sample picture at (u, v) in 0..1: a lit sphere.
fn sample_tone(u: f32, v: f32) -> f32 {
    let dx = u - 0.5;
    let dy = v - 0.5;
    let d = (dx * dx + dy * dy).sqrt();
    if d > 0.42 {
        return 0.92;
    }
    let lx = u - 0.36;
    let ly = v - 0.34;
    let light = 1.0 - (lx * lx + ly * ly).sqrt() * 1.9;
    light.clamp(0.05, 0.95)
}

const BAYER: [[f32; 4]; 4] = [
    [0.0, 8.0, 2.0, 10.0],
    [12.0, 4.0, 14.0, 6.0],
    [3.0, 11.0, 1.0, 9.0],
    [15.0, 7.0, 13.0, 5.0],
];

/// The three ways a picture becomes marks, side by side.
pub fn image_modes(p: &Painter, r: Rect, t: f32) {
    let r = inner(r);
    let cols = panels(r, 3, 10.0);
    let active = cycle(t, 3, 2.4);
    let names = [tr("Dither"), tr("Grayscale"), tr("Threshold")];
    for (i, c) in cols.iter().enumerate() {
        let (pic, cap) = with_caption(*c);
        let s = pic.width().min(pic.height());
        let sq = Rect::from_center_size(pic.center(), vec2(s, s));
        wood_top(p, sq);
        let n = 26;
        let cell = s / n as f32;
        for y in 0..n {
            match i {
                0 => {
                    for x in 0..n {
                        let v =
                            sample_tone((x as f32 + 0.5) / n as f32, (y as f32 + 0.5) / n as f32);
                        if v < (BAYER[y % 4][x % 4] + 0.5) / 16.0 {
                            p.circle_filled(
                                sq.min + vec2((x as f32 + 0.5) * cell, (y as f32 + 0.5) * cell),
                                cell * 0.42,
                                BURN,
                            );
                        }
                    }
                }
                1 => {
                    let mut x = 0;
                    while x < n {
                        let v =
                            sample_tone((x as f32 + 0.5) / n as f32, (y as f32 + 0.5) / n as f32);
                        let k = (1.0 - v).clamp(0.0, 1.0);
                        if k > 0.1 {
                            let yy = sq.top() + (y as f32 + 0.5) * cell;
                            line(
                                p,
                                pos2(sq.left() + x as f32 * cell, yy),
                                pos2(sq.left() + (x + 1) as f32 * cell, yy),
                                cell * 0.9,
                                burn(k).gamma_multiply(0.25 + 0.75 * k),
                            );
                        }
                        x += 1;
                    }
                }
                _ => {
                    for x in 0..n {
                        let v =
                            sample_tone((x as f32 + 0.5) / n as f32, (y as f32 + 0.5) / n as f32);
                        if v < 0.5 {
                            let cr = Rect::from_min_size(
                                sq.min + vec2(x as f32 * cell, y as f32 * cell),
                                vec2(cell + 0.5, cell + 0.5),
                            );
                            p.rect_filled(cr, 0.0, BURN);
                        }
                    }
                }
            }
        }
        if i == active {
            p.rect_stroke(
                sq.expand(3.0),
                7.0,
                Stroke::new(2.0, beam_color()),
                egui::StrokeKind::Middle,
            );
        }
        caption_on_in(p, cap, c.width(), names[i], i == active);
    }
}

/// A grey ramp burnt without and with a minimum power.
pub fn min_power(p: &Painter, r: Rect, _t: f32) {
    let r = inner(r);
    let rows = [
        tr("0 %: light greys lost"),
        tr("Min power: every grey shows"),
    ];
    let ramp_r = Rect::from_min_size(r.min + vec2(0.0, 2.0), vec2(r.width(), 18.0));
    // The picture's greys.
    art::grad_h(p, ramp_r, Color32::from_gray(245), Color32::from_gray(20));
    p.rect_stroke(
        ramp_r,
        3.0,
        Stroke::new(1.0, hairline()),
        egui::StrokeKind::Middle,
    );
    for (i, label) in rows.iter().enumerate() {
        let top = ramp_r.bottom() + 14.0 + i as f32 * 46.0;
        let strip = Rect::from_min_size(pos2(r.left(), top), vec2(r.width(), 22.0));
        wood_top(p, strip);
        let steps = 40;
        for k in 0..steps {
            let v = k as f32 / (steps - 1) as f32; // darkness wanted
            let marked = if i == 0 {
                ((v - 0.35) / 0.65).max(0.0)
            } else {
                0.12 + 0.88 * v
            };
            if marked > 0.02 {
                let x0 = strip.left() + strip.width() * k as f32 / steps as f32;
                let cr = Rect::from_min_max(
                    pos2(x0, strip.top() + 3.0),
                    pos2(
                        x0 + strip.width() / steps as f32 + 0.6,
                        strip.bottom() - 3.0,
                    ),
                );
                p.rect_filled(cr, 0.0, burn(marked).gamma_multiply(0.3 + 0.7 * marked));
            }
        }
        p.text(
            pos2(strip.left(), strip.bottom() + 3.0),
            Align2::LEFT_TOP,
            label,
            egui::FontId::proportional(11.0),
            if i == 1 { ink() } else { soft_ink() },
        );
    }
}

/// The threshold slides along the greys; darker than it is burnt.
pub fn threshold(p: &Painter, r: Rect, t: f32) {
    let r = inner(r);
    let ramp_r = Rect::from_min_size(r.min + vec2(0.0, 8.0), vec2(r.width(), 26.0));
    art::grad_h(p, ramp_r, Color32::from_gray(245), Color32::from_gray(20));
    let k = 0.25 + 0.5 * ease(wave(t, 4.0));
    let x = ramp_r.left() + ramp_r.width() * k;
    let strip = Rect::from_min_size(
        pos2(r.left(), ramp_r.bottom() + 30.0),
        vec2(r.width(), 30.0),
    );
    wood_top(p, strip);
    let burnt = Rect::from_min_max(
        pos2(x, strip.top() + 4.0),
        pos2(strip.right() - 4.0, strip.bottom() - 4.0),
    );
    p.rect_filled(burnt, 2.0, BURN);
    line(
        p,
        pos2(x, ramp_r.top() - 6.0),
        pos2(x, strip.bottom() + 4.0),
        1.5,
        beam_color(),
    );
    arrow_head(
        p,
        pos2(x, ramp_r.top() - 2.0),
        vec2(0.0, 1.0),
        7.0,
        beam_color(),
    );
    pill_text(
        p,
        pos2(x - 6.0, ramp_r.bottom() + 15.0),
        Align2::RIGHT_CENTER,
        tr("not burnt"),
        soft_ink(),
    );
    pill_text(
        p,
        pos2(x + 6.0, ramp_r.bottom() + 15.0),
        Align2::LEFT_CENTER,
        tr("burnt"),
        ink(),
    );
}

/// Gamma curves: how mid-tones bend.
pub fn gamma(p: &Painter, r: Rect, t: f32) {
    let r = inner(r);
    let g = Rect::from_min_size(
        pos2(r.left() + 20.0, r.top() + 4.0),
        vec2(r.height() - 12.0, r.height() - 12.0),
    );
    p.rect_filled(
        g,
        6.0,
        Color32::from_white_alpha(if crate::theme::is_dark() { 8 } else { 160 }),
    );
    for k in 1..4 {
        let f = k as f32 / 4.0;
        line(
            p,
            pos2(g.left() + g.width() * f, g.top()),
            pos2(g.left() + g.width() * f, g.bottom()),
            0.5,
            hairline().gamma_multiply(0.5),
        );
        line(
            p,
            pos2(g.left(), g.top() + g.height() * f),
            pos2(g.right(), g.top() + g.height() * f),
            0.5,
            hairline().gamma_multiply(0.5),
        );
    }
    let gm = 0.45 + 1.8 * ease(wave(t, 5.0));
    let curve = |gamma: f32| -> Vec<Pos2> {
        (0..=32)
            .map(|k| {
                let x = k as f32 / 32.0;
                let y = x.powf(1.0 / gamma);
                pos2(g.left() + g.width() * x, g.bottom() - g.height() * y)
            })
            .collect()
    };
    p.add(Shape::line(curve(1.0), Stroke::new(1.0, hairline())));
    p.add(Shape::line(curve(gm), Stroke::new(2.4, beam_color())));
    pill_text(
        p,
        g.right_bottom() + vec2(-6.0, -6.0),
        Align2::RIGHT_BOTTOM,
        &format!("{:.2}", gm),
        ink(),
    );
    // The tones, before and after.
    let right = Rect::from_min_max(
        pos2(g.right() + 22.0, g.top() + 6.0),
        pos2(r.right(), g.bottom() - 6.0),
    );
    let bars = 8;
    for row in 0..2 {
        let y = right.top() + row as f32 * (right.height() * 0.5 + 4.0);
        for k in 0..bars {
            let v = k as f32 / (bars - 1) as f32;
            let v = if row == 1 { v.powf(1.0 / gm) } else { v };
            let w = right.width() / bars as f32;
            let cr = Rect::from_min_size(
                pos2(right.left() + w * k as f32, y),
                vec2(w + 0.5, right.height() * 0.5 - 14.0),
            );
            p.rect_filled(cr, 0.0, Color32::from_gray((v * 235.0 + 10.0) as u8));
        }
        let label = if row == 0 { tr("before") } else { tr("after") };
        p.text(
            pos2(right.left(), y + right.height() * 0.5 - 12.0),
            Align2::LEFT_TOP,
            label,
            egui::FontId::proportional(10.5),
            soft_ink(),
        );
    }
}

// ---------------------------------------------------------------- Machine

/// The same % on a small and a big laser.
pub fn watts(p: &Painter, r: Rect, t: f32) {
    let r = inner(r);
    let cols = panels(r, 2, 14.0);
    for (i, c) in cols.iter().enumerate() {
        let (pic, cap) = with_caption(*c);
        let slab = Rect::from_min_max(pos2(pic.left(), pic.bottom() - 20.0), pic.right_bottom());
        wood_side(p, slab);
        let at = pos2(slab.center().x, slab.top());
        let depth = if i == 0 { 5.0 } else { 13.0 };
        art::groove(p, at, if i == 0 { 3.0 } else { 5.0 }, depth);
        let tip = pos2(at.x, slab.top() - 30.0);
        head(p, tip, if i == 0 { 0.5 } else { 0.68 }, true);
        beam(
            p,
            tip,
            at + vec2(0.0, depth),
            if i == 0 { 0.4 } else { 0.95 } * (0.8 + 0.2 * wave(t, 0.7)),
        );
        caption_in(
            p,
            cap,
            c.width(),
            if i == 0 {
                tr("5 W at 50 %")
            } else {
                tr("20 W at 50 %")
            },
        );
    }
}

/// A bed from above, with the reachable area and its size.
pub fn work_area(p: &Painter, r: Rect, t: f32) {
    let r = inner(r);
    let bed = Rect::from_center_size(
        r.center() + vec2(-8.0, -4.0),
        vec2(r.height() * 1.45, r.height() - 16.0),
    );
    art::bed_top(p, bed);
    let area = bed.shrink(10.0);
    dashed(
        p,
        &round_rect_points(area, 2.0)
            .into_iter()
            .chain(std::iter::once(area.left_top() + vec2(2.0, 0.0)))
            .collect::<Vec<_>>(),
        1.4,
        beam_color(),
        5.0,
        3.0,
    );
    // The head wandering round the area.
    let a = saw(t, 6.0) * art::TAU;
    let hp = area.center()
        + vec2(
            a.cos() * area.width() * 0.32,
            (a * 2.0).sin() * area.height() * 0.3,
        );
    head_top(p, hp, 18.0, false);
    dim(
        p,
        pos2(area.left(), bed.bottom() + 8.0),
        pos2(area.right(), bed.bottom() + 8.0),
        tr("width"),
        ink(),
    );
    dim(
        p,
        pos2(bed.right() + 10.0, area.bottom()),
        pos2(bed.right() + 10.0, area.top()),
        tr("depth"),
        ink(),
    );
}

/// The machine's 0,0 outside the bed, and the bed corner measured from it.
pub fn bed_origin(p: &Painter, r: Rect, t: f32) {
    let r = inner(r);
    let bed = Rect::from_min_max(
        pos2(r.left() + 70.0, r.top() + 4.0),
        pos2(r.right() - 30.0, r.bottom() - 26.0),
    );
    art::bed_top(p, bed);
    let origin = pos2(r.left() + 26.0, r.bottom() - 4.0);
    // The machine's axes from its 0,0.
    art::arrow(
        p,
        origin,
        origin + vec2(46.0, 0.0),
        1.4,
        Color32::from_rgb(0xe5, 0x48, 0x4d),
    );
    art::arrow(
        p,
        origin,
        origin + vec2(0.0, -46.0),
        1.4,
        Color32::from_rgb(0x34, 0xc7, 0x59),
    );
    p.circle_filled(origin, 3.0, ink());
    pill_text(p, origin + vec2(-4.0, 4.0), Align2::RIGHT_TOP, "0,0", ink());
    let corner = bed.left_bottom();
    let pulse = 0.5 + 0.5 * wave(t, 1.4);
    art::glow(
        p,
        corner,
        12.0,
        beam_color().gamma_multiply(0.4 + 0.4 * pulse),
    );
    p.circle_filled(corner, 3.5, beam_color());
    dashed(
        p,
        &[origin, pos2(corner.x, origin.y), corner],
        1.0,
        beam_color(),
        4.0,
        3.0,
    );
    pill_text(
        p,
        corner + vec2(8.0, -8.0),
        Align2::LEFT_BOTTOM,
        tr("bed corner"),
        ink(),
    );
}

/// Where the printer thinks it is, and where the beam lands.
pub fn laser_offset(p: &Painter, r: Rect, t: f32) {
    let r = inner(r);
    let board = r.shrink2(vec2(20.0, 2.0));
    wood_top(p, board);
    let nozzle = board.center() + vec2(-30.0, -6.0);
    let laser = nozzle + vec2(56.0, 22.0);
    // The toolhead outline, faint.
    let th = Rect::from_min_max(nozzle - vec2(26.0, 30.0), laser + vec2(22.0, 18.0));
    p.rect_filled(th, 10.0, Color32::from_black_alpha(28));
    p.rect_stroke(
        th,
        10.0,
        Stroke::new(1.0, Color32::from_black_alpha(60)),
        egui::StrokeKind::Middle,
    );
    // Reported position: crosshair.
    let s = Stroke::new(1.4, ink());
    p.line_segment([nozzle - vec2(9.0, 0.0), nozzle + vec2(9.0, 0.0)], s);
    p.line_segment([nozzle - vec2(0.0, 9.0), nozzle + vec2(0.0, 9.0)], s);
    p.circle_stroke(nozzle, 5.0, s);
    pill_text(
        p,
        nozzle + vec2(0.0, -14.0),
        Align2::CENTER_BOTTOM,
        tr("printer position"),
        ink(),
    );
    spot(p, laser, 0.6 + 0.3 * wave(t, 1.0));
    pill_text(
        p,
        laser + vec2(0.0, 12.0),
        Align2::CENTER_TOP,
        tr("beam"),
        ink(),
    );
    dashed(
        p,
        &[nozzle, pos2(laser.x, nozzle.y)],
        1.0,
        beam_color(),
        3.0,
        2.0,
    );
    dashed(
        p,
        &[pos2(laser.x, nozzle.y), laser],
        1.0,
        beam_color(),
        3.0,
        2.0,
    );
    p.text(
        pos2((nozzle.x + laser.x) * 0.5, nozzle.y - 2.0),
        Align2::CENTER_BOTTOM,
        "X",
        egui::FontId::proportional(10.5),
        beam_color(),
    );
    p.text(
        pos2(laser.x + 6.0, nozzle.y + 6.0),
        Align2::LEFT_TOP,
        "Y",
        egui::FontId::proportional(10.5),
        beam_color(),
    );
}

/// A quick move with the laser off between two shapes.
pub fn travel(p: &Painter, r: Rect, t: f32) {
    let r = inner(r);
    let board = r.shrink2(vec2(6.0, 2.0));
    wood_top(p, board);
    let a = board.left_center() + vec2(48.0, 10.0);
    let b = board.right_center() + vec2(-48.0, -10.0);
    p.add(Shape::closed_line(
        ellipse(a, 22.0, 22.0, 40),
        Stroke::new(2.2, BURN),
    ));
    p.add(Shape::closed_line(
        round_rect_points(Rect::from_center_size(b, vec2(44.0, 44.0)), 6.0),
        Stroke::new(2.2, BURN),
    ));
    let from = a + vec2(22.0, 0.0);
    let to = b - vec2(22.0, 0.0);
    dashed(p, &[from, to], 1.4, beam_color(), 5.0, 4.0);
    let k = ease(saw(t, 1.6) * 1.4);
    let hp = lerp_pos(from, to, k);
    for s in 1..5 {
        let q = lerp_pos(from, to, (k - 0.04 * s as f32).max(0.0));
        p.circle_filled(q, 7.0 - s as f32, Color32::from_black_alpha(25));
    }
    head_top(p, hp, 18.0, false);
    pill_text(
        p,
        lerp_pos(from, to, 0.5) + vec2(0.0, -14.0),
        Align2::CENTER_BOTTOM,
        tr("laser off"),
        ink(),
    );
}

/// Speed over time: slow and quick acceleration.
pub fn accel(p: &Painter, r: Rect, t: f32) {
    let r = inner(r);
    let g = Rect::from_min_max(
        pos2(r.left() + 16.0, r.top() + 4.0),
        pos2(r.right() - 4.0, r.bottom() - 18.0),
    );
    art::arrow(
        p,
        g.left_bottom(),
        g.right_bottom() + vec2(4.0, 0.0),
        1.0,
        hairline(),
    );
    art::arrow(
        p,
        g.left_bottom(),
        g.left_top() - vec2(0.0, 2.0),
        1.0,
        hairline(),
    );
    p.text(
        g.right_bottom() + vec2(0.0, 3.0),
        Align2::RIGHT_TOP,
        tr("time"),
        egui::FontId::proportional(10.5),
        soft_ink(),
    );
    p.text(
        g.left_top() + vec2(8.0, -2.0),
        Align2::LEFT_TOP,
        tr("speed"),
        egui::FontId::proportional(10.5),
        soft_ink(),
    );
    let top = g.top() + 22.0;
    let curve = |ramp: f32| -> Vec<Pos2> {
        let x0 = g.left() + 6.0;
        let x3 = g.right() - 12.0;
        vec![
            pos2(x0, g.bottom()),
            pos2(x0 + ramp, top),
            pos2(x3 - ramp, top),
            pos2(x3, g.bottom()),
        ]
    };
    let low = curve(g.width() * 0.32);
    let high = curve(g.width() * 0.08);
    p.add(Shape::line(low.clone(), Stroke::new(2.0, soft_ink())));
    p.add(Shape::line(high.clone(), Stroke::new(2.4, beam_color())));
    pill_text(
        p,
        low[1] + vec2(-10.0, 22.0),
        Align2::RIGHT_CENTER,
        tr("low"),
        soft_ink(),
    );
    pill_text(
        p,
        high[2] + vec2(-4.0, -6.0),
        Align2::RIGHT_BOTTOM,
        tr("high"),
        ink(),
    );
    // A dot riding the quick curve.
    let k = saw(t, 3.0);
    let lens: Vec<f32> = high.windows(2).map(|w| (w[1] - w[0]).length()).collect();
    let mut d = k * lens.iter().sum::<f32>();
    for (i, l) in lens.iter().enumerate() {
        if d <= *l {
            let q = lerp_pos(high[i], high[i + 1], d / l);
            art::glow(p, q, 8.0, beam_color().gamma_multiply(0.6));
            p.circle_filled(q, 3.0, HOT);
            break;
        }
        d -= l;
    }
}

/// A faint dot on the wood: visible, but no mark.
pub fn pointer(p: &Painter, r: Rect, t: f32) {
    let r = inner(r);
    let slab = Rect::from_min_max(pos2(r.left(), r.bottom() - 26.0), r.right_bottom());
    wood_side(p, slab);
    let at = pos2(slab.center().x, slab.top());
    let tip = pos2(at.x, r.top() + 46.0);
    head(p, tip, 0.8, true);
    let k = 0.6 + 0.4 * wave(t, 1.2);
    line(p, tip, at, 1.0, beam_color().gamma_multiply(0.35));
    art::glow(p, at, 12.0 * k, beam_color().gamma_multiply(0.55));
    p.circle_filled(at, 2.0, beam_color());
    pill_text(
        p,
        at + vec2(18.0, -16.0),
        Align2::LEFT_CENTER,
        tr("visible dot, no mark"),
        ink(),
    );
}

/// The head goes round the job's box.
pub fn framing(p: &Painter, r: Rect, t: f32) {
    let r = inner(r);
    let board = r.shrink2(vec2(30.0, 2.0));
    wood_top(p, board);
    let job = Rect::from_center_size(
        board.center(),
        vec2(board.width() * 0.56, board.height() * 0.62),
    );
    // A design inside: a heart-ish circle pair and a line.
    p.add(Shape::closed_line(
        ellipse(job.center() + vec2(-14.0, 0.0), 14.0, 14.0, 32),
        Stroke::new(1.4, design_line()),
    ));
    p.add(Shape::closed_line(
        ellipse(job.center() + vec2(14.0, 0.0), 14.0, 14.0, 32),
        Stroke::new(1.4, design_line()),
    ));
    let pts = vec![
        job.left_top(),
        job.right_top(),
        job.right_bottom(),
        job.left_bottom(),
        job.left_top(),
    ];
    dashed(p, &pts, 1.2, beam_color(), 5.0, 3.0);
    let lens: Vec<f32> = pts.windows(2).map(|w| (w[1] - w[0]).length()).collect();
    let mut d = saw(t, 3.5) * lens.iter().sum::<f32>();
    for (i, l) in lens.iter().enumerate() {
        if d <= *l {
            let q = lerp_pos(pts[i], pts[i + 1], d / l);
            art::glow(p, q, 10.0, beam_color().gamma_multiply(0.6));
            p.circle_filled(q, 2.0, beam_color());
            head_top(p, q, 16.0, false);
            break;
        }
        d -= l;
    }
}

/// Focus height on the bare bed, and raised by the material.
pub fn focus_height(p: &Painter, r: Rect, _t: f32) {
    let r = inner(r);
    let cols = panels(r, 2, 14.0);
    for (i, c) in cols.iter().enumerate() {
        let (pic, cap) = with_caption(*c);
        let bed_y = pic.bottom() - 8.0;
        art::bed_side(p, pic.left(), pic.right(), bed_y);
        let surface = if i == 1 {
            let slab = Rect::from_min_max(
                pos2(pic.left() + 12.0, bed_y - 16.0),
                pos2(pic.right() - 12.0, bed_y),
            );
            wood_side(p, slab);
            slab.top()
        } else {
            bed_y
        };
        let x = pic.center().x - 6.0;
        let lens = pos2(x, surface - 42.0);
        focus_cone(p, lens, surface, surface, 9.0);
        head(p, lens, 0.5, true);
        art::glow(p, pos2(x, surface), 6.0, beam_color().gamma_multiply(0.8));
        dim(p, pos2(x + 30.0, bed_y), pos2(x + 30.0, lens.y), "", ink());
        if i == 1 {
            dim(
                p,
                pos2(pic.left() + 6.0, bed_y),
                pos2(pic.left() + 6.0, surface),
                "",
                beam_color(),
            );
        }
        caption_in(
            p,
            cap,
            c.width(),
            if i == 0 {
                tr("Bare bed: focus height")
            } else {
                tr("+ material thickness")
            },
        );
    }
}

/// The probe touches the material; the laser focuses there.
pub fn probe(p: &Painter, r: Rect, t: f32) {
    let r = inner(r);
    let bed_y = r.bottom() - 6.0;
    art::bed_side(p, r.left(), r.right(), bed_y);
    let slab = Rect::from_min_max(
        pos2(r.left() + 20.0, bed_y - 22.0),
        pos2(r.right() - 20.0, bed_y),
    );
    wood_side(p, slab);
    let x = r.center().x - 30.0;
    let lens = pos2(x, slab.top() - 44.0);
    // The probe beside the laser, its pin dropping to the surface.
    let body = Rect::from_min_size(pos2(x + 24.0, lens.y - 34.0), vec2(14.0, 26.0));
    shadow(p, body, 3.0, 6.0);
    art::round_grad(
        p,
        body,
        3.0,
        Color32::from_rgb(0xf2, 0xf2, 0xf4),
        Color32::from_rgb(0xb4, 0xb6, 0xbc),
    );
    let drop = ease(wave(t, 2.4));
    let pin_end = pos2(
        body.center().x,
        body.bottom() + (slab.top() - body.bottom()) * (0.55 + 0.45 * drop),
    );
    line(p, pos2(body.center().x, body.bottom()), pin_end, 2.0, ink());
    if drop > 0.97 {
        art::glow(
            p,
            pin_end,
            10.0,
            Color32::from_rgb(0x34, 0xc7, 0x59).gamma_multiply(0.8),
        );
    }
    focus_cone(p, lens, slab.top(), slab.top(), 9.0);
    head(p, lens, 0.55, true);
    art::glow(
        p,
        pos2(x, slab.top()),
        6.0,
        beam_color().gamma_multiply(0.8),
    );
    dim(
        p,
        pos2(
            body.right() + 22.0,
            body.bottom() + (slab.top() - body.bottom()) * 0.55,
        ),
        pos2(body.right() + 22.0, slab.top()),
        "",
        beam_color(),
    );
    pill_text(
        p,
        pos2(body.right() + 30.0, slab.top() - 14.0),
        Align2::LEFT_CENTER,
        tr("offset"),
        ink(),
    );
}

/// The laser stays put; the job moves so each anchor point lands on it.
pub fn anchor(p: &Painter, r: Rect, t: f32) {
    let r = inner(r);
    let board = r.shrink2(vec2(20.0, 0.0));
    wood_top(p, board);
    let laser = board.center();
    let size = vec2(76.0, 50.0);
    let i = cycle(t, 9, 1.4);
    let prev = (i + 8) % 9;
    let k = ease((saw(t, 1.4) * 3.0).min(1.0));
    let off = |n: usize| -> egui::Vec2 {
        let (cx, cy) = (n % 3, n / 3);
        vec2(size.x * cx as f32 * 0.5, size.y * cy as f32 * 0.5)
    };
    let o = off(prev) + (off(i) - off(prev)) * k;
    let job = Rect::from_min_size(laser - o, size);
    p.rect_filled(job, 4.0, Color32::from_white_alpha(40));
    p.rect_stroke(
        job,
        4.0,
        Stroke::new(1.2, design_line()),
        egui::StrokeKind::Middle,
    );
    p.add(Shape::closed_line(
        ellipse(job.center(), 14.0, 14.0, 32),
        Stroke::new(1.6, BURN),
    ));
    for n in 0..9 {
        let q = job.min + off(n);
        let on = n == i;
        p.circle_filled(
            q,
            if on { 4.0 } else { 2.5 },
            if on { beam_color() } else { design_line() },
        );
    }
    spot(p, laser, 0.5);
    let s = Stroke::new(1.0, ink().gamma_multiply(0.7));
    p.line_segment([laser - vec2(14.0, 0.0), laser - vec2(6.0, 0.0)], s);
    p.line_segment([laser + vec2(6.0, 0.0), laser + vec2(14.0, 0.0)], s);
    p.line_segment([laser - vec2(0.0, 14.0), laser - vec2(0.0, 6.0)], s);
    p.line_segment([laser + vec2(0.0, 6.0), laser + vec2(0.0, 14.0)], s);
}

/// A job stopped part-way, and where continuing starts again.
pub fn continue_job(p: &Painter, r: Rect, t: f32) {
    let r = inner(r);
    let board = r.shrink2(vec2(6.0, 2.0));
    wood_top(p, board);
    let area = board.shrink2(vec2(26.0, 16.0));
    let rows = 7;
    let stop_row = 4;
    let back_row = 3;
    for k in 0..rows {
        let y = area.top() + area.height() * k as f32 / (rows - 1) as f32;
        let a = pos2(area.left(), y);
        let b = pos2(area.right(), y);
        let col = if k <= stop_row {
            burn(0.8)
        } else {
            design_line().gamma_multiply(0.35)
        };
        if k == stop_row {
            let stop = lerp_pos(a, b, 0.45);
            line(p, a, stop, 2.2, col);
            line(p, stop, b, 1.0, design_line().gamma_multiply(0.35));
            // The stop.
            let red = Color32::from_rgb(0xe5, 0x48, 0x4d);
            p.circle_filled(stop, 6.0, red);
            line(
                p,
                stop - vec2(2.5, 2.5),
                stop + vec2(2.5, 2.5),
                1.4,
                Color32::WHITE,
            );
            line(
                p,
                stop + vec2(-2.5, 2.5),
                stop + vec2(2.5, -2.5),
                1.4,
                Color32::WHITE,
            );
        } else if k < stop_row {
            line(p, a, b, 2.2, col);
        } else {
            line(p, a, b, 1.0, col);
        }
    }
    let y_back = area.top() + area.height() * back_row as f32 / (rows - 1) as f32;
    let start = pos2(area.left(), y_back);
    let pulse = 0.5 + 0.5 * wave(t, 1.2);
    art::glow(
        p,
        start,
        14.0,
        beam_color().gamma_multiply(0.3 + 0.5 * pulse),
    );
    p.circle_filled(start, 4.0, beam_color());
    pill_text(
        p,
        start + vec2(-8.0, 0.0),
        Align2::RIGHT_CENTER,
        tr("again"),
        ink(),
    );
}

/// Material thickness: the head lifts by it.
pub fn thickness(p: &Painter, r: Rect, _t: f32) {
    let r = inner(r);
    let bed_y = r.bottom() - 6.0;
    art::bed_side(p, r.left(), r.right(), bed_y);
    let slab = Rect::from_min_max(
        pos2(r.left() + 30.0, bed_y - 26.0),
        pos2(r.right() - 60.0, bed_y),
    );
    wood_side(p, slab);
    let x = slab.center().x;
    let lens = pos2(x, slab.top() - 40.0);
    focus_cone(p, lens, slab.top(), slab.top(), 9.0);
    head(p, lens, 0.6, true);
    art::glow(
        p,
        pos2(x, slab.top()),
        7.0,
        beam_color().gamma_multiply(0.8),
    );
    dim(
        p,
        pos2(slab.right() + 16.0, bed_y),
        pos2(slab.right() + 16.0, slab.top()),
        tr("thickness"),
        ink(),
    );
}
