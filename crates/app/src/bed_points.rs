// SPDX-License-Identifier: AGPL-3.0-or-later
//! Points on the job you can click in Prepare and Run: corners, edge
//! middles and centres of the shapes and of the whole job, and the sharp
//! corners of outlines. Clicking one offers what you'd want to do there at
//! the machine: send the laser with the pointer on, put that point at the
//! laser, frame the shape, save the spot.

use beamistry_core::placement::NamedPoint;
use beamistry_core::placement::PlaceMode;
use egui::{vec2, Rect, RichText, Stroke, Ui};
use kurbo::{Point, Shape as _};

use crate::app::App;
use crate::i18n::{tf, tr};
use crate::theme;

/// A point worth clicking.
#[derive(Debug, Clone, PartialEq)]
pub struct KeyPoint {
    /// Where it is on the bed, mm (as the job will run).
    pub at: Point,
    /// What it is: "Corner", "Middle"…
    pub what: &'static str,
    /// Of what: a shape's box (as it will run), or the whole job's.
    pub of: kurbo::Rect,
    pub whole_job: bool,
}

/// The cache: design revision, placement offset, points.
#[derive(Debug, Default)]
pub struct Points {
    key: Option<(u64, [i64; 2])>,
    list: Vec<KeyPoint>,
    /// The point whose menu is open, and where on screen.
    pub open: Option<(KeyPoint, egui::Pos2)>,
}

fn box_points(r: kurbo::Rect, whole_job: bool, out: &mut Vec<KeyPoint>) {
    let mid = |a: f64, b: f64| (a + b) / 2.0;
    let mut push = |x: f64, y: f64, what| {
        out.push(KeyPoint {
            at: Point::new(x, y),
            what,
            of: r,
            whole_job,
        });
    };
    push(r.x0, r.y0, "Corner");
    push(r.x1, r.y0, "Corner");
    push(r.x1, r.y1, "Corner");
    push(r.x0, r.y1, "Corner");
    push(mid(r.x0, r.x1), mid(r.y0, r.y1), "Middle");
    push(mid(r.x0, r.x1), r.y0, "Edge middle");
    push(mid(r.x0, r.x1), r.y1, "Edge middle");
    push(r.x0, mid(r.y0, r.y1), "Edge middle");
    push(r.x1, mid(r.y0, r.y1), "Edge middle");
}

/// Sharp corners of an outline (turns over 30°), at most `max`.
fn sharp_corners(path: &kurbo::BezPath, max: usize) -> Vec<Point> {
    let f = beamistry_core::geom::flatten(path, 0.05);
    let mut out = Vec::new();
    for ring in f.closed.iter().chain(f.open.iter()) {
        let n = ring.len();
        if n < 3 {
            continue;
        }
        let closed = f.closed.iter().any(|r| std::ptr::eq(r, ring));
        for i in 0..n {
            if !closed && (i == 0 || i == n - 1) {
                out.push(ring[i]);
                continue;
            }
            let a = ring[(i + n - 1) % n];
            let b = ring[i];
            let c = ring[(i + 1) % n];
            let (u, v) = (b - a, c - b);
            if u.hypot() < 1e-6 || v.hypot() < 1e-6 {
                continue;
            }
            let cos = u.dot(v) / (u.hypot() * v.hypot());
            if cos < 30f64.to_radians().cos() {
                out.push(b);
            }
            if out.len() >= max {
                return out;
            }
        }
    }
    out
}

/// The points of the job as it will run (cached).
pub fn points(app: &mut App) -> &[KeyPoint] {
    let off = app.job_offset().unwrap_or_default();
    let key = (app.rev, [(off.x * 1000.0) as i64, (off.y * 1000.0) as i64]);
    if app.bed_points.key != Some(key) {
        let mut list = Vec::new();
        if let Some(b) = app.doc.output_bounds() {
            box_points(b + off, true, &mut list);
        }
        let t = kurbo::Affine::translate(off);
        let mut shapes = 0;
        for (_, s) in app.doc.shapes() {
            if !app.doc.layer(s.layer).is_some_and(|l| l.enabled) {
                continue;
            }
            shapes += 1;
            if shapes > 400 {
                break;
            }
            let path = t * s.path.clone();
            let r = path.bounding_box();
            box_points(r, false, &mut list);
            if s.image.is_none() {
                for p in sharp_corners(&path, 64) {
                    list.push(KeyPoint {
                        at: p,
                        what: "Corner",
                        of: r,
                        whole_job: false,
                    });
                }
            }
        }
        app.bed_points.key = Some(key);
        app.bed_points.list = list;
    }
    &app.bed_points.list
}

/// The point under the mouse, if one is close (screen pixels).
pub fn near(app: &mut App, r: Rect, screen: egui::Pos2) -> Option<KeyPoint> {
    let view = app.view;
    let max = 9.0f32;
    points(app)
        .iter()
        .map(|k| (k, view.to_screen(r, k.at).distance(screen)))
        .filter(|(_, d)| *d <= max)
        // The whole job's points win a tie: they're the ones to align.
        .min_by(|a, b| {
            (a.1 - if a.0.whole_job { 2.0 } else { 0.0 })
                .total_cmp(&(b.1 - if b.0.whole_job { 2.0 } else { 0.0 }))
        })
        .map(|(k, _)| k.clone())
}

/// A ring on the point under the mouse.
pub fn draw_hover(app: &App, p: &egui::Painter, r: Rect, k: &KeyPoint) {
    let c = app.view.to_screen(r, k.at);
    p.circle_stroke(c, 7.0, Stroke::new(2.0, theme::accent()));
    p.circle_filled(c, 2.5, theme::accent());
    // The shape it belongs to, lightly.
    let a = app.view.to_screen(r, Point::new(k.of.x0, k.of.y1));
    let b = app.view.to_screen(r, Point::new(k.of.x1, k.of.y0));
    p.rect_stroke(
        Rect::from_two_pos(a, b),
        0.0,
        Stroke::new(1.0, theme::accent().gamma_multiply(0.5)),
        egui::StrokeKind::Middle,
    );
}

fn title(k: &KeyPoint) -> String {
    let what = tr(k.what);
    if k.whole_job {
        tf("{} of the job", &[&what])
    } else {
        tf("{} of a shape", &[&what])
    }
}

/// Moves the job so that `from` (a point of the job as it runs) lands on
/// `to`.
pub fn shift_job(app: &mut App, from: Point, to: Point) {
    let Some(b) = app.placed_bounds() else { return };
    let d = to - from;
    let pl = &mut app.settings.placement;
    let anchor_now = pl.anchor.point(b);
    pl.mode = PlaceMode::AtPoint;
    pl.point = Some([anchor_now.x + d.x, anchor_now.y + d.y]);
    if app.place_method == crate::position::PlaceMethod::AsDrawn {
        app.place_method = crate::position::PlaceMethod::Exact;
    }
}

/// What can be done at a point: the menu.
pub fn menu(app: &mut App, ui: &mut Ui, k: &KeyPoint) -> bool {
    let mut done = false;
    let can = app.is_connected() && !app.job_running;
    let laser = app.laser_xy();
    let power = app.settings.profile().pointer_power_pct;
    ui.label(RichText::new(title(k)).strong());
    ui.label(
        RichText::new(format!("X {:.2}   Y {:.2}", k.at.x, k.at.y))
            .monospace()
            .color(theme::muted()),
    );
    if let Some(l) = laser {
        ui.label(
            RichText::new(tf(
                "From the laser: {} mm across, {} mm up",
                &[
                    &format!("{:+.1}", k.at.x - l.x),
                    &format!("{:+.1}", k.at.y - l.y),
                ],
            ))
            .size(11.5)
            .color(theme::muted()),
        );
    }
    ui.separator();
    if power > 0.0
        && ui
            .add_enabled(can, theme::primary_button(tr("Laser here, pointer on")))
            .on_hover_text(tr(
                "Go there with the visible pointer, to check it against the material.",
            ))
            .clicked()
    {
        app.pointer_on(power, app.settings.pointer_minutes);
        app.move_to(k.at);
        done = true;
    }
    if ui
        .add_enabled(can, egui::Button::new(tr("Laser here")))
        .clicked()
    {
        app.move_to(k.at);
        done = true;
    }
    if ui
        .add_enabled(laser.is_some(), egui::Button::new(tr("Move the job so this point is at the laser")))
        .on_hover_text(tr("Put the laser on a mark on your material first: the job moves so this point lands on it."))
        .on_disabled_hover_text(tr("Connect so Beamistry knows where the laser is"))
        .clicked()
    {
        if let Some(l) = laser {
            shift_job(app, k.at, l);
        }
        done = true;
    }
    if ui
        .add_enabled(
            can,
            egui::Button::new(if k.whole_job {
                tr("Frame the job")
            } else {
                tr("Frame this shape")
            }),
        )
        .clicked()
    {
        app.frame_rect(k.of);
        done = true;
    }
    ui.separator();
    if ui
        .button(tr("Save as a point"))
        .on_hover_text(tr(
            "Keep this spot for placing later jobs (Exact point › Saved points).",
        ))
        .clicked()
    {
        let i = app.settings.active_profile;
        let pts = &mut app.settings.profiles[i].saved_points;
        let name = tf("Point {}", &[&(pts.len() + 1)]);
        pts.push(NamedPoint {
            name,
            x: k.at.x,
            y: k.at.y,
        });
        app.info(tr("Saved. Rename it in Prepare › Exact point."));
        done = true;
    }
    if ui.button(tr("Copy the coordinates")).clicked() {
        ui.ctx().copy_text(format!("{:.2}, {:.2}", k.at.x, k.at.y));
        done = true;
    }
    if ui.button(tr("Material corner here")).on_hover_text(tr("Marks a corner of the material: the first click one corner, the next the opposite one.")).clicked() {
        let p = k.at;
        app.settings.material_area = Some(match app.settings.material_area {
            Some([x0, y0, x1, y1]) if (x0 - x1).abs() < 1e-9 && (y0 - y1).abs() < 1e-9 => [x0, y0, p.x, p.y],
            _ => [p.x, p.y, p.x, p.y],
        });
        done = true;
    }
    done
}

/// The menu of the clicked point, as a small floating panel.
pub fn popup(app: &mut App, ctx: &egui::Context) {
    let Some((k, at)) = app.bed_points.open.clone() else {
        return;
    };
    let resp = egui::Area::new(egui::Id::unique("bed-point-menu"))
        .order(egui::Order::Foreground)
        .fixed_pos(at + vec2(10.0, 10.0))
        .constrain(true)
        .show(ctx, |ui| {
            egui::Frame::menu(ui.style())
                .show(ui, |ui| {
                    ui.set_max_width(280.0);
                    menu(app, ui, &k)
                })
                .inner
        });
    let done = resp.inner;
    let rect = resp.response.rect;
    let clicked_away = ctx.input(|i| {
        i.pointer.any_pressed() && i.pointer.interact_pos().is_some_and(|p| !rect.contains(p))
    });
    let esc = ctx.input(|i| i.key_pressed(egui::Key::Escape));
    // The click that opened it doesn't count as clicking away.
    let fresh = ctx.input(|i| {
        i.pointer
            .interact_pos()
            .is_some_and(|p| p.distance(at) < 1.0)
    });
    if done || esc || (clicked_away && !fresh) {
        app.bed_points.open = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn box_and_corner_points() {
        let mut v = Vec::new();
        box_points(kurbo::Rect::new(0.0, 0.0, 10.0, 20.0), true, &mut v);
        assert_eq!(v.len(), 9);
        assert!(v
            .iter()
            .any(|k| k.at == Point::new(5.0, 10.0) && k.what == "Middle"));
        let tri = kurbo::BezPath::from_vec(vec![
            kurbo::PathEl::MoveTo(Point::new(0.0, 0.0)),
            kurbo::PathEl::LineTo(Point::new(10.0, 0.0)),
            kurbo::PathEl::LineTo(Point::new(5.0, 8.0)),
            kurbo::PathEl::ClosePath,
        ]);
        let c = sharp_corners(&tri, 10);
        assert_eq!(c.len(), 3, "{c:?}");
        // A circle has no sharp corners.
        let circle = kurbo::Circle::new((0.0, 0.0), 10.0).to_path(0.01);
        assert!(sharp_corners(&circle, 10).is_empty());
    }
}
