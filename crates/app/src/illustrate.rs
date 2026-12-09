// SPDX-License-Identifier: AGPL-3.0-or-later
//! Small drawings that explain a choice at a glance, and the tiles that
//! show them: a picture, a title and one line of explanation. Used where a
//! new user has to pick between options whose names alone say little
//! (layer modes, Z homing, box styles, fold lines).

use egui::{
    pos2, vec2, Color32, Painter, Pos2, Rect, Response, RichText, Sense, Shape, Stroke, Ui,
};

use crate::theme;

/// A drawing into a rectangle.
pub type Draw<'a> = &'a dyn Fn(&Painter, Rect);
/// A drawing kept in a list.
pub type BoxedDraw<'a> = Box<dyn Fn(&Painter, Rect) + 'a>;

/// A selectable tile with a drawing on top. Hovering lifts it a little;
/// the selected one has the accent border.
pub fn tile(
    ui: &mut Ui,
    width: f32,
    selected: bool,
    draw: Draw,
    title: &str,
    desc: &str,
) -> Response {
    let pic_h = (width * 0.42).clamp(44.0, 84.0);
    // Picture over words, even inside a row of tiles.
    let builder = egui::UiBuilder::new()
        .sense(Sense::click())
        .layout(egui::Layout::top_down(egui::Align::Min));
    ui.scope_builder(builder, |ui| {
        let hovered = ui.response().hovered();
        let time = if theme::animations_on() { 0.15 } else { 0.0 };
        let lift =
            ui.ctx()
                .animate_bool_with_time(ui.scope_id().with("lift"), hovered || selected, time);
        let stroke = if selected {
            Stroke::new(1.5, theme::accent())
        } else {
            Stroke::new(1.0, lerp(theme::border(), theme::border_hi(), lift))
        };
        egui::Frame::new()
            .fill(if selected {
                theme::surface_hi()
            } else {
                theme::surface()
            })
            .stroke(stroke)
            .corner_radius(8)
            .inner_margin(10)
            .show(ui, |ui| {
                ui.set_width(width - 20.0);
                let (pic, _) = ui.allocate_exact_size(vec2(width - 20.0, pic_h), Sense::hover());
                let p = ui.painter_at(pic.expand(2.0));
                p.rect_filled(pic, 6.0, theme::bg().gamma_multiply(0.6));
                draw(&p, pic.shrink(8.0).translate(vec2(0.0, -2.0 * lift)));
                ui.add_space(6.0);
                let color = if selected {
                    theme::accent()
                } else {
                    theme::text()
                };
                ui.add(egui::Label::new(RichText::new(title).strong().color(color)).wrap());
                if !desc.is_empty() {
                    ui.add(
                        egui::Label::new(RichText::new(desc).size(11.5).color(theme::muted()))
                            .wrap(),
                    );
                }
            });
    })
    .response
}

/// Tiles in rows that fit the width; returns the index clicked.
pub fn tiles(ui: &mut Ui, min_w: f32, items: &[(bool, Draw, &str, &str)]) -> Option<usize> {
    let gap = 8.0;
    let avail = ui.available_width();
    let cols = ((avail + gap) / (min_w + gap))
        .floor()
        .clamp(1.0, items.len() as f32) as usize;
    let w = (avail - gap * (cols as f32 - 1.0)) / cols as f32;
    let mut clicked = None;
    for (row, chunk) in items.chunks(cols).enumerate() {
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for (i, (sel, draw, title, desc)) in chunk.iter().enumerate() {
                if tile(ui, w, *sel, *draw, title, desc).clicked() {
                    clicked = Some(row * cols + i);
                }
            }
        });
        ui.add_space(gap);
    }
    clicked
}

fn lerp(a: Color32, b: Color32, k: f32) -> Color32 {
    let m = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * k) as u8;
    Color32::from_rgba_unmultiplied(
        m(a.r(), b.r()),
        m(a.g(), b.g()),
        m(a.b(), b.b()),
        m(a.a(), b.a()),
    )
}

fn ink() -> Color32 {
    theme::text().gamma_multiply(0.85)
}

fn faint() -> Color32 {
    theme::muted().gamma_multiply(0.7)
}

/// A rounded rectangle, a circle and a star-ish triangle: the sample shape.
fn sample_shape(r: Rect) -> Vec<Vec<Pos2>> {
    let s = r.height().min(r.width() * 0.5);
    let c = r.center();
    let body = Rect::from_center_size(c, vec2(s * 1.8, s * 0.9));
    let rr = |x: f32, y: f32| {
        pos2(
            body.left() + body.width() * x,
            body.top() + body.height() * y,
        )
    };
    let tri = vec![rr(0.62, 0.15), rr(0.92, 0.85), rr(0.32, 0.85)];
    let circle: Vec<Pos2> = (0..=32)
        .map(|i| {
            let a = i as f32 / 32.0 * std::f32::consts::TAU;
            pos2(body.left() + body.height() * 0.45, c.y)
                + vec2(a.cos(), a.sin()) * body.height() * 0.4
        })
        .collect();
    vec![tri, circle]
}

/// Line mode: the beam follows the outlines.
pub fn line_mode(p: &Painter, r: Rect) {
    for mut s in sample_shape(r) {
        s.push(s[0]);
        p.add(Shape::line(s, Stroke::new(1.8, theme::accent())));
    }
}

/// Fill mode: the beam sweeps back and forth inside.
pub fn fill_mode(p: &Painter, r: Rect) {
    let shapes = sample_shape(r);
    let bounds = shapes
        .iter()
        .flatten()
        .fold(Rect::NOTHING, |b, q| b.union(Rect::from_min_max(*q, *q)));
    let mut y = bounds.top() + 1.5;
    while y < bounds.bottom() {
        // Even-odd spans of the outlines on this row.
        let mut xs: Vec<f32> = Vec::new();
        for s in &shapes {
            for i in 0..s.len() {
                let (a, b) = (s[i], s[(i + 1) % s.len()]);
                if (a.y > y) != (b.y > y) {
                    xs.push(a.x + (y - a.y) / (b.y - a.y) * (b.x - a.x));
                }
            }
        }
        xs.sort_by(f32::total_cmp);
        for [x0, x1] in xs.as_chunks::<2>().0 {
            p.line_segment(
                [pos2(*x0, y), pos2(*x1, y)],
                Stroke::new(1.2, theme::accent().gamma_multiply(0.8)),
            );
        }
        y += 3.0;
    }
}

/// A bed and a head above it; returns the head's bottom centre.
fn bed_and_head(p: &Painter, r: Rect, head_x: f32, head_bottom: f32) -> Pos2 {
    let bed_y = r.bottom() - 4.0;
    p.line_segment(
        [pos2(r.left(), bed_y), pos2(r.right(), bed_y)],
        Stroke::new(3.0, faint()),
    );
    let head = Rect::from_min_max(
        pos2(head_x - 14.0, r.top()),
        pos2(head_x + 14.0, head_bottom),
    );
    p.rect_filled(head, 3.0, theme::surface_hi());
    p.rect_stroke(head, 3.0, Stroke::new(1.2, ink()), egui::StrokeKind::Inside);
    pos2(head_x, head_bottom)
}

/// Z homing as with the print head: the nozzle on the bed's switch.
pub fn z_as_printer(p: &Painter, r: Rect) {
    let tip = bed_and_head(p, r, r.center().x, r.bottom() - 18.0);
    p.add(Shape::convex_polygon(
        vec![
            tip + vec2(-5.0, 0.0),
            tip + vec2(5.0, 0.0),
            tip + vec2(0.0, 7.0),
        ],
        ink(),
        Stroke::NONE,
    ));
    let sw = Rect::from_center_size(pos2(tip.x, r.bottom() - 7.0), vec2(14.0, 6.0));
    p.rect_filled(sw, 1.5, theme::accent());
}

/// A switch fixed on the frame, pressed by the head.
pub fn z_frame_switch(p: &Painter, r: Rect) {
    let x = r.center().x - r.width() * 0.18;
    let bottom = bed_and_head(p, r, x, r.bottom() - 20.0);
    // The frame post with the switch.
    let post = Rect::from_min_max(
        pos2(x + 26.0, r.top() + 6.0),
        pos2(x + 32.0, r.bottom() - 4.0),
    );
    p.rect_filled(post, 1.0, faint());
    let sw = Rect::from_min_max(
        pos2(x + 14.0, bottom.y - 1.0),
        pos2(x + 26.0, bottom.y + 5.0),
    );
    p.rect_filled(sw, 1.5, theme::accent());
    arrow_down(p, pos2(x - 22.0, r.top() + 4.0), 14.0);
}

/// An inductive sensor beside the laser, sensing the bed.
pub fn z_sensor(p: &Painter, r: Rect) {
    let x = r.center().x - 10.0;
    let bottom = bed_and_head(p, r, x, r.bottom() - 22.0);
    beam(p, bottom, r.bottom() - 4.0);
    // The sensor: a cylinder on the side, a bit lower than the head.
    let s = Rect::from_min_max(
        pos2(x + 17.0, r.top() + 10.0),
        pos2(x + 27.0, r.bottom() - 14.0),
    );
    p.rect_filled(s, 2.0, theme::surface_hi());
    p.rect_stroke(
        s,
        2.0,
        Stroke::new(1.2, theme::accent()),
        egui::StrokeKind::Inside,
    );
    // Its field, as arcs towards the bed.
    for (i, rad) in [4.0f32, 7.0].into_iter().enumerate() {
        let c = pos2(s.center().x, s.bottom());
        let pts: Vec<Pos2> = (0..=12)
            .map(|k| {
                let a = std::f32::consts::PI * (0.15 + 0.7 * k as f32 / 12.0);
                c + vec2(a.cos(), a.sin()) * rad
            })
            .collect();
        p.add(Shape::line(
            pts,
            Stroke::new(1.0, theme::accent().gamma_multiply(0.9 - 0.35 * i as f32)),
        ));
    }
}

/// A BLTouch: a pin that drops and touches the bed.
pub fn z_bltouch(p: &Painter, r: Rect) {
    let x = r.center().x - 10.0;
    let bottom = bed_and_head(p, r, x, r.bottom() - 22.0);
    beam(p, bottom, r.bottom() - 4.0);
    let body = Rect::from_min_max(
        pos2(x + 17.0, r.top() + 12.0),
        pos2(x + 29.0, r.bottom() - 20.0),
    );
    p.rect_filled(body, 2.0, theme::surface_hi());
    p.rect_stroke(body, 2.0, Stroke::new(1.2, ink()), egui::StrokeKind::Inside);
    let pin_x = body.center().x;
    p.line_segment(
        [pos2(pin_x, body.bottom()), pos2(pin_x, r.bottom() - 5.0)],
        Stroke::new(2.0, theme::accent()),
    );
}

fn beam(p: &Painter, from: Pos2, to_y: f32) {
    p.line_segment(
        [from, pos2(from.x, to_y)],
        Stroke::new(1.5, theme::accent()),
    );
    theme::glow(
        p,
        pos2(from.x, to_y),
        7.0,
        theme::accent().gamma_multiply(0.6),
    );
}

fn arrow_down(p: &Painter, top: Pos2, len: f32) {
    let s = Stroke::new(1.2, faint());
    let tip = top + vec2(0.0, len);
    p.line_segment([top, tip], s);
    p.line_segment([tip, tip + vec2(-3.0, -4.0)], s);
    p.line_segment([tip, tip + vec2(3.0, -4.0)], s);
}

/// A fold: two panels meeting at a line, the line solid (scored) or
/// dashed (perforated).
pub fn fold(p: &Painter, r: Rect, perforated: bool) {
    let c = r.center();
    let w = r.width().min(r.height() * 2.2) * 0.42;
    let h = r.height() * 0.42;
    // The left panel flat, the right one tilted up, as if folding.
    let left = [
        pos2(c.x - w, c.y - h),
        pos2(c.x, c.y - h),
        pos2(c.x, c.y + h),
        pos2(c.x - w, c.y + h),
    ];
    let right = [
        pos2(c.x, c.y - h),
        pos2(c.x + w * 0.7, c.y - h * 1.25),
        pos2(c.x + w * 0.7, c.y + h * 0.75),
        pos2(c.x, c.y + h),
    ];
    for panel in [left.to_vec(), right.to_vec()] {
        p.add(Shape::convex_polygon(
            panel,
            theme::surface_hi(),
            Stroke::new(1.0, faint()),
        ));
    }
    let (a, b) = (pos2(c.x, c.y - h), pos2(c.x, c.y + h));
    if perforated {
        let n = 6;
        for i in 0..n {
            let t0 = i as f32 / n as f32;
            let t1 = t0 + 0.6 / n as f32;
            p.line_segment(
                [a.lerp(b, t0), a.lerp(b, t1)],
                Stroke::new(2.0, theme::danger()),
            );
        }
    } else {
        p.line_segment(
            [a, b],
            Stroke::new(2.0, Color32::from_rgb(0x3b, 0x82, 0xf6)),
        );
    }
}

/// A folding box's flat layout, scaled into `r`: cuts red, folds blue.
pub fn dieline(p: &Painter, r: Rect, parts: &beamistry_core::make::Parts) {
    use beamistry_core::make::Role;
    let mut b = kurbo::Rect::ZERO;
    let mut first = true;
    for (_, path) in parts {
        let bb = kurbo::Shape::bounding_box(path);
        b = if first { bb } else { b.union(bb) };
        first = false;
    }
    if first || b.width() <= 0.0 || b.height() <= 0.0 {
        return;
    }
    let k = (r.width() as f64 / b.width()).min(r.height() as f64 / b.height());
    let off = vec2(
        r.center().x - (b.width() * k) as f32 / 2.0,
        r.center().y - (b.height() * k) as f32 / 2.0,
    );
    // Y up in the layout, down on screen.
    let map = |q: kurbo::Point| {
        pos2(
            ((q.x - b.x0) * k) as f32 + off.x,
            ((b.y1 - q.y) * k) as f32 + off.y,
        )
    };
    for (role, path) in parts {
        let color = match role {
            Role::Cut => theme::danger(),
            Role::Score => Color32::from_rgb(0x3b, 0x82, 0xf6),
            Role::Engrave => ink(),
        };
        let mut pts: Vec<Pos2> = Vec::new();
        let flush = |pts: &mut Vec<Pos2>| {
            if pts.len() > 1 {
                p.add(Shape::line(std::mem::take(pts), Stroke::new(1.0, color)));
            }
            pts.clear();
        };
        kurbo::flatten(path, 0.5 / k.max(0.01), |el| match el {
            kurbo::PathEl::MoveTo(q) => {
                flush(&mut pts);
                pts.push(map(q));
            }
            kurbo::PathEl::LineTo(q) => pts.push(map(q)),
            kurbo::PathEl::ClosePath => {
                if let Some(&f) = pts.first() {
                    pts.push(f);
                }
                flush(&mut pts);
            }
            _ => {}
        });
        flush(&mut pts);
    }
}

// ---- the four steps, for new users ----------------------------------------

/// A gantry over a bed.
pub fn step_machine(p: &Painter, r: Rect) {
    let bed = Rect::from_min_max(
        pos2(r.left() + 6.0, r.bottom() - 10.0),
        pos2(r.right() - 6.0, r.bottom() - 4.0),
    );
    p.rect_filled(bed, 1.5, faint());
    let rail_y = r.top() + 8.0;
    p.line_segment(
        [pos2(r.left() + 6.0, rail_y), pos2(r.right() - 6.0, rail_y)],
        Stroke::new(2.0, ink()),
    );
    for x in [r.left() + 6.0, r.right() - 6.0] {
        p.line_segment(
            [pos2(x, rail_y), pos2(x, bed.top())],
            Stroke::new(2.0, ink()),
        );
    }
    let head = Rect::from_center_size(pos2(r.center().x, rail_y + 8.0), vec2(16.0, 14.0));
    p.rect_filled(head, 2.0, theme::accent());
    beam(p, pos2(head.center().x, head.bottom()), bed.top());
}

/// A sheet of material with its grain.
pub fn step_material(p: &Painter, r: Rect) {
    let c = r.center();
    let pts = [
        c + vec2(-28.0, -6.0),
        c + vec2(10.0, -18.0),
        c + vec2(30.0, 2.0),
        c + vec2(-8.0, 16.0),
    ];
    p.add(Shape::convex_polygon(
        pts.to_vec(),
        Color32::from_rgb(0xc8, 0x9b, 0x62),
        Stroke::new(1.0, ink()),
    ));
    for i in 1..4 {
        let t = i as f32 / 4.0;
        p.line_segment(
            [pts[0].lerp(pts[3], t), pts[1].lerp(pts[2], t)],
            Stroke::new(0.8, Color32::from_rgb(0x9a, 0x6f, 0x3d)),
        );
    }
}

/// Shapes on a canvas.
pub fn step_design(p: &Painter, r: Rect) {
    line_mode(p, r.shrink2(vec2(r.width() * 0.12, 4.0)));
}

/// The beam at work, with a finished cut.
pub fn step_run(p: &Painter, r: Rect) {
    let bed_y = r.bottom() - 6.0;
    let c = r.center();
    let done: Vec<Pos2> = (0..=20)
        .map(|i| {
            let a = std::f32::consts::PI * (1.0 + i as f32 / 20.0 * 0.75);
            pos2(c.x, bed_y) + vec2(a.cos(), a.sin() * 0.45) * (r.width() * 0.32)
        })
        .collect();
    let head = *done.last().unwrap_or(&c);
    p.add(Shape::line(done, Stroke::new(2.0, theme::accent())));
    p.line_segment(
        [pos2(head.x, r.top()), head],
        Stroke::new(1.5, theme::accent().gamma_multiply(0.8)),
    );
    theme::glow(p, head, 10.0, theme::accent().gamma_multiply(0.7));
    p.circle_filled(head, 2.0, Color32::from_rgb(255, 236, 214));
}

/// Seen from above: the laser spot, and the sensor or probe where its X/Y
/// offset puts it, with the offsets measured out. + X is right, + Y is
/// towards the back (up in the picture), as in Klipper.
pub fn offsets_from_above(p: &Painter, r: Rect, dx: f32, dy: f32, what: &str) {
    let font = egui::FontId::proportional(10.5);
    let text = |at: Pos2, align: egui::Align2, s: &str, c: Color32| {
        p.text(at, align, s, font.clone(), c);
    };
    // Orientation in the corners, out of the drawing's way.
    text(
        r.left_top() + vec2(8.0, 6.0),
        egui::Align2::LEFT_TOP,
        crate::i18n::tr("back"),
        faint(),
    );
    text(
        r.left_bottom() + vec2(8.0, -6.0),
        egui::Align2::LEFT_BOTTOM,
        crate::i18n::tr("front (you)"),
        faint(),
    );
    let area = r.shrink2(vec2(44.0, 24.0));
    // Scale so the larger offset fits, with the spot in the middle.
    let reach = dx.abs().max(dy.abs()).max(10.0);
    let k = (area.width().min(area.height()) * 0.42) / reach;
    let spot = area.center();
    let sensor = spot + vec2(dx * k, -dy * k);
    let axis = Stroke::new(1.0, faint());
    p.line_segment(
        [pos2(area.left(), spot.y), pos2(area.right(), spot.y)],
        axis,
    );
    p.line_segment(
        [pos2(spot.x, area.top()), pos2(spot.x, area.bottom())],
        axis,
    );
    text(
        pos2(area.right(), spot.y - 2.0),
        egui::Align2::RIGHT_BOTTOM,
        "+X",
        faint(),
    );
    text(
        pos2(spot.x - 4.0, area.top()),
        egui::Align2::RIGHT_TOP,
        "+Y",
        faint(),
    );
    // The offsets: along X, then along Y, each with its value.
    let corner = pos2(sensor.x, spot.y);
    let dim = Stroke::new(1.2, theme::accent().gamma_multiply(0.7));
    if dx.abs() > 0.01 {
        p.line_segment([spot, corner], dim);
        text(
            pos2((spot.x + corner.x) / 2.0, spot.y + 4.0),
            egui::Align2::CENTER_TOP,
            &format!("X {dx:+.1}"),
            theme::text(),
        );
    }
    if dy.abs() > 0.01 {
        p.line_segment([corner, sensor], dim);
        let (off, align) = if dx >= 0.0 {
            (5.0, egui::Align2::LEFT_CENTER)
        } else {
            (-5.0, egui::Align2::RIGHT_CENTER)
        };
        text(
            pos2(corner.x + off, (corner.y + sensor.y) / 2.0),
            align,
            &format!("Y {dy:+.1}"),
            theme::text(),
        );
    }
    // The laser spot, and the sensor with its name on the far side.
    theme::glow(p, spot, 10.0, theme::accent().gamma_multiply(0.6));
    p.circle_filled(spot, 3.5, theme::accent());
    let laser_left = dx >= 0.0;
    text(
        spot + vec2(if laser_left { -6.0 } else { 6.0 }, 4.0),
        if laser_left {
            egui::Align2::RIGHT_TOP
        } else {
            egui::Align2::LEFT_TOP
        },
        crate::i18n::tr("laser"),
        theme::accent(),
    );
    p.circle_filled(sensor, 7.0, theme::surface_hi());
    p.circle_stroke(sensor, 7.0, Stroke::new(1.5, theme::text()));
    // On the outer side, away from the spot; straight above or below it,
    // on the left (the Y value is on the right).
    let (off, align) = if dx > 0.01 {
        (vec2(11.0, 0.0), egui::Align2::LEFT_CENTER)
    } else {
        (vec2(-11.0, 0.0), egui::Align2::RIGHT_CENTER)
    };
    text(sensor + off, align, what, theme::text());
}

/// A laser head always fitted beside the print head.
pub fn head_fixed(p: &Painter, r: Rect) {
    let x = r.center().x - 12.0;
    let tip = bed_and_head(p, r, x, r.bottom() - 18.0);
    p.add(Shape::convex_polygon(
        vec![
            tip + vec2(-5.0, 0.0),
            tip + vec2(5.0, 0.0),
            tip + vec2(0.0, 7.0),
        ],
        ink(),
        Stroke::NONE,
    ));
    let laser = Rect::from_min_max(
        pos2(x + 16.0, r.top() + 6.0),
        pos2(x + 30.0, r.bottom() - 22.0),
    );
    p.rect_filled(laser, 2.0, theme::surface_hi());
    p.rect_stroke(
        laser,
        2.0,
        Stroke::new(1.2, theme::accent()),
        egui::StrokeKind::Inside,
    );
    beam(p, pos2(laser.center().x, laser.bottom()), r.bottom() - 4.0);
}

/// One mount, two heads that swap.
pub fn head_swap(p: &Painter, r: Rect) {
    let x = r.center().x;
    let bottom = bed_and_head(p, r, x - 16.0, r.bottom() - 20.0);
    beam(p, bottom, r.bottom() - 4.0);
    // The print head, waiting at the side.
    let spare = Rect::from_min_max(
        pos2(x + 12.0, r.top() + 10.0),
        pos2(x + 34.0, r.bottom() - 24.0),
    );
    p.rect_stroke(
        spare,
        3.0,
        Stroke::new(1.0, faint()),
        egui::StrokeKind::Inside,
    );
    let s = Stroke::new(1.3, theme::accent());
    let y = r.top() + 4.0;
    p.line_segment([pos2(x - 6.0, y), pos2(x + 20.0, y)], s);
    p.line_segment([pos2(x + 20.0, y), pos2(x + 16.0, y - 3.0)], s);
    p.line_segment([pos2(x - 6.0, y), pos2(x - 2.0, y + 3.0)], s);
}

/// Laser mode on top of the printer's config: everything stays.
pub fn config_added(p: &Painter, r: Rect) {
    config_lines(p, r, &[true, true, true, true, true]);
}

/// Clean laser mode: only the machine's own lines stay.
pub fn config_clean(p: &Painter, r: Rect) {
    config_lines(p, r, &[true, false, true, false, false]);
}

fn config_lines(p: &Painter, r: Rect, on: &[bool]) {
    let page = Rect::from_center_size(r.center(), vec2(r.height() * 0.9, r.height() - 4.0));
    p.rect_stroke(
        page,
        3.0,
        Stroke::new(1.0, faint()),
        egui::StrokeKind::Inside,
    );
    let n = on.len() as f32;
    for (i, &keep) in on.iter().enumerate() {
        let y = page.top() + 6.0 + (page.height() - 12.0) * (i as f32 + 0.5) / n;
        let w = page.width() * if i % 2 == 0 { 0.7 } else { 0.55 };
        let c = if keep {
            ink()
        } else {
            faint().gamma_multiply(0.45)
        };
        p.line_segment(
            [pos2(page.left() + 6.0, y), pos2(page.left() + 6.0 + w, y)],
            Stroke::new(2.0, c),
        );
    }
    // The laser's own part, added at the end.
    let y = page.bottom() - 3.0;
    p.line_segment(
        [pos2(page.left() + 6.0, y), pos2(page.right() - 8.0, y)],
        Stroke::new(2.0, theme::accent()),
    );
}

/// A bed with heat waves (on) or without (off).
pub fn bed_heat(p: &Painter, r: Rect, on: bool) {
    let bed = Rect::from_min_max(
        pos2(r.left() + r.width() * 0.2, r.bottom() - 12.0),
        pos2(r.right() - r.width() * 0.2, r.bottom() - 5.0),
    );
    p.rect_filled(
        bed,
        2.0,
        if on {
            theme::warn().gamma_multiply(0.8)
        } else {
            faint()
        },
    );
    if on {
        for k in 0..3 {
            let x = bed.left() + bed.width() * (0.25 + 0.25 * k as f32);
            let pts: Vec<Pos2> = (0..=10)
                .map(|i| {
                    let t = i as f32 / 10.0;
                    pos2(
                        x + (t * 9.0).sin() * 3.0,
                        bed.top() - 4.0 - t * (r.height() - 24.0),
                    )
                })
                .collect();
            p.add(Shape::line(pts, Stroke::new(1.3, theme::warn())));
        }
    } else {
        let c = pos2(bed.center().x, r.top() + (bed.top() - r.top()) / 2.0);
        p.circle_stroke(c, 9.0, Stroke::new(1.3, faint()));
        p.line_segment(
            [c + vec2(-6.0, 6.0), c + vec2(6.0, -6.0)],
            Stroke::new(1.3, faint()),
        );
    }
}

pub fn bed_hot(p: &Painter, r: Rect) {
    bed_heat(p, r, true);
}

pub fn bed_cold(p: &Painter, r: Rect) {
    bed_heat(p, r, false);
}
