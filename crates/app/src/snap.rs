// SPDX-License-Identifier: AGPL-3.0-or-later
//! Snapping (to the grid, other shapes, guides and the bed) and guide lines
//! dragged out of the rulers.

use beamistry_core::{Guide, ShapeId};
use egui::{pos2, Align2, Color32, FontId, Painter, Pos2, Rect, Stroke};
use kurbo::{Point, Shape as _};
use serde::{Deserialize, Serialize};

use crate::app::App;
use crate::theme;

/// What things snap to. Hold Alt while dragging to snap to nothing.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SnapSettings {
    pub grid: bool,
    /// Edges and centres of other shapes, and the bed.
    pub objects: bool,
    pub guides: bool,
    /// Grid step for snapping, mm.
    pub grid_mm: f64,
    /// How close counts, in screen pixels.
    pub distance_px: f32,
}

impl Default for SnapSettings {
    fn default() -> Self {
        Self {
            grid: false,
            objects: true,
            guides: true,
            grid_mm: 1.0,
            distance_px: 7.0,
        }
    }
}

/// A line shown while something is snapped, world mm.
#[derive(Debug, Clone, Copy)]
pub enum Hint {
    X(f64),
    Y(f64),
}

fn candidates(app: &App, exclude: &[ShapeId]) -> (Vec<f64>, Vec<f64>) {
    let s = &app.settings.snap;
    let (mut xs, mut ys) = (Vec::new(), Vec::new());
    if s.objects {
        let p = app.settings.profile();
        let bed = p.bed_rect();
        xs.extend([bed.x0, bed.center().x, bed.x1, 0.0]);
        ys.extend([bed.y0, bed.center().y, bed.y1, 0.0]);
        for (id, sh) in app.doc.shapes() {
            if exclude.contains(&id) {
                continue;
            }
            let b = sh.path.bounding_box();
            xs.extend([b.x0, b.center().x, b.x1]);
            ys.extend([b.y0, b.center().y, b.y1]);
        }
    }
    if s.guides {
        for g in &app.doc.guides {
            match *g {
                Guide::X(x) => xs.push(x),
                Guide::Y(y) => ys.push(y),
            }
        }
    }
    (xs, ys)
}

fn best(refs: &[f64], cands: &[f64], tol: f64) -> Option<(f64, f64)> {
    let mut out: Option<(f64, f64)> = None;
    for &r in refs {
        for &c in cands {
            let d = c - r;
            if d.abs() <= tol && out.is_none_or(|(od, _)| d.abs() < od.abs()) {
                out = Some((d, c));
            }
        }
    }
    out
}

fn grid(v: f64, step: f64) -> f64 {
    (v / step).round() * step
}

/// Snaps a moved box: returns the adjusted move and the lines to show.
/// `bounds` is where the box would be without snapping.
pub fn snap_box(
    app: &App,
    bounds: kurbo::Rect,
    exclude: &[ShapeId],
    off: bool,
) -> (kurbo::Vec2, Vec<Hint>) {
    let mut adj = kurbo::Vec2::ZERO;
    let mut hints = Vec::new();
    if off {
        return (adj, hints);
    }
    let s = &app.settings.snap;
    let tol = (s.distance_px / app.view.zoom) as f64;
    let (xs, ys) = candidates(app, exclude);
    let rx = [bounds.x0, bounds.center().x, bounds.x1];
    let ry = [bounds.y0, bounds.center().y, bounds.y1];
    match best(&rx, &xs, tol) {
        Some((d, c)) => {
            adj.x = d;
            hints.push(Hint::X(c));
        }
        None if s.grid && s.grid_mm > 0.0 => adj.x = grid(bounds.x0, s.grid_mm) - bounds.x0,
        None => {}
    }
    match best(&ry, &ys, tol) {
        Some((d, c)) => {
            adj.y = d;
            hints.push(Hint::Y(c));
        }
        None if s.grid && s.grid_mm > 0.0 => adj.y = grid(bounds.y0, s.grid_mm) - bounds.y0,
        None => {}
    }
    (adj, hints)
}

/// Snaps a single point (drawing, node editing). `extra` are more points to
/// snap to, such as the other nodes of the shape being edited.
pub fn snap_point(
    app: &App,
    p: Point,
    exclude: &[ShapeId],
    extra: &[Point],
    off: bool,
) -> (Point, Vec<Hint>) {
    if off {
        return (p, Vec::new());
    }
    let s = &app.settings.snap;
    let tol = (s.distance_px / app.view.zoom) as f64;
    let (mut xs, mut ys) = candidates(app, exclude);
    xs.extend(extra.iter().map(|q| q.x));
    ys.extend(extra.iter().map(|q| q.y));
    let mut out = p;
    let mut hints = Vec::new();
    match best(&[p.x], &xs, tol) {
        Some((_, c)) => {
            out.x = c;
            hints.push(Hint::X(c));
        }
        None if s.grid && s.grid_mm > 0.0 => out.x = grid(p.x, s.grid_mm),
        None => {}
    }
    match best(&[p.y], &ys, tol) {
        Some((_, c)) => {
            out.y = c;
            hints.push(Hint::Y(c));
        }
        None if s.grid && s.grid_mm > 0.0 => out.y = grid(p.y, s.grid_mm),
        None => {}
    }
    (out, hints)
}

/// Snap is off while Alt is held.
pub fn suspended(ui: &egui::Ui) -> bool {
    ui.input(|i| i.modifiers.alt)
}

/// Draws the snap lines across the canvas.
pub fn draw_hints(app: &App, p: &Painter, r: Rect) {
    let c = theme::accent();
    for h in &app.canvas.snap_hints {
        let (a, b) = match *h {
            Hint::X(x) => {
                let s = app.view.to_screen(r, Point::new(x, 0.0));
                (pos2(s.x, r.top()), pos2(s.x, r.bottom()))
            }
            Hint::Y(y) => {
                let s = app.view.to_screen(r, Point::new(0.0, y));
                (pos2(r.left(), s.y), pos2(r.right(), s.y))
            }
        };
        p.extend(egui::Shape::dashed_line(
            &[a, b],
            Stroke::new(1.0, c),
            5.0,
            4.0,
        ));
    }
}

// ---- guides ---------------------------------------------------------------

/// Guide being dragged: index into `doc.guides`, or a new one.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum GuideDrag {
    New(bool),
    Move(usize),
}

const GUIDE_PICK_PX: f32 = 5.0;

fn bed_rect(app: &App, r: Rect) -> Rect {
    let p = app.settings.profile();
    let bed = p.bed_rect();
    Rect::from_two_pos(
        app.view.to_screen(r, Point::new(bed.x0, bed.y0)),
        app.view.to_screen(r, Point::new(bed.x1, bed.y1)),
    )
}

/// Where a guide can be dragged out: just outside the bed's left edge
/// (vertical guides) and bottom edge (horizontal guides).
fn ruler_zone(app: &App, r: Rect, pos: Pos2) -> Option<bool> {
    let bed = bed_rect(app, r);
    let left = Rect::from_min_max(
        pos2(bed.left() - 40.0, bed.top()),
        pos2(bed.left() - 1.0, bed.bottom()),
    );
    let bottom = Rect::from_min_max(
        pos2(bed.left(), bed.bottom() + 1.0),
        pos2(bed.right(), bed.bottom() + 30.0),
    );
    if left.contains(pos) {
        Some(true) // vertical guide (X)
    } else if bottom.contains(pos) {
        Some(false) // horizontal guide (Y)
    } else {
        None
    }
}

fn guide_at(app: &App, r: Rect, pos: Pos2) -> Option<usize> {
    app.doc.guides.iter().position(|g| match *g {
        Guide::X(x) => (app.view.to_screen(r, Point::new(x, 0.0)).x - pos.x).abs() <= GUIDE_PICK_PX,
        Guide::Y(y) => (app.view.to_screen(r, Point::new(0.0, y)).y - pos.y).abs() <= GUIDE_PICK_PX,
    })
}

/// Handles dragging guides. Returns true when it used the pointer.
pub fn handle_guides(
    app: &mut App,
    ui: &egui::Ui,
    resp: &egui::Response,
    shape_at: impl Fn(&App, Point) -> bool,
) -> bool {
    let r = resp.rect;
    let hover = resp.hover_pos();
    if app.canvas.guide_drag.is_none() {
        if let Some(h) = hover {
            if ruler_zone(app, r, h).is_some() || guide_at(app, r, h).is_some() {
                let v = ruler_zone(app, r, h).unwrap_or_else(|| {
                    matches!(
                        guide_at(app, r, h).map(|i| app.doc.guides[i]),
                        Some(Guide::X(_))
                    )
                });
                ui.ctx().set_cursor_icon(if v {
                    egui::CursorIcon::ResizeHorizontal
                } else {
                    egui::CursorIcon::ResizeVertical
                });
            }
        }
    }
    if resp.drag_started_by(egui::PointerButton::Primary)
        && !ui.input(|i| i.key_down(egui::Key::Space))
    {
        let origin = ui.input(|i| i.pointer.press_origin()).unwrap_or_default();
        let on_shape = shape_at(app, app.view.to_world(r, origin));
        if let Some(i) = guide_at(app, r, origin).filter(|_| !on_shape) {
            app.canvas.guide_drag = Some(GuideDrag::Move(i));
        } else if let Some(vertical) = ruler_zone(app, r, origin) {
            app.canvas.guide_drag = Some(GuideDrag::New(vertical));
        }
    }
    let Some(drag) = app.canvas.guide_drag else {
        return false;
    };
    let pos = resp.interact_pointer_pos().or(hover);
    if let Some(pos) = pos {
        let w = app.view.to_world(r, pos);
        let snapped = |v: f64| {
            let s = app.settings.snap;
            if s.grid && s.grid_mm > 0.0 {
                grid(v, s.grid_mm)
            } else {
                (v * 10.0).round() / 10.0
            }
        };
        let idx = match drag {
            GuideDrag::New(v) => {
                app.doc.guides.push(if v {
                    Guide::X(snapped(w.x))
                } else {
                    Guide::Y(snapped(w.y))
                });
                let i = app.doc.guides.len() - 1;
                app.canvas.guide_drag = Some(GuideDrag::Move(i));
                i
            }
            GuideDrag::Move(i) => i,
        };
        if let Some(g) = app.doc.guides.get_mut(idx) {
            *g = match *g {
                Guide::X(_) => Guide::X(snapped(w.x)),
                Guide::Y(_) => Guide::Y(snapped(w.y)),
            };
        }
        if resp.drag_stopped() {
            // Dropped back onto the ruler or off the bed: remove it.
            let bed = bed_rect(app, r);
            if !bed.expand(2.0).contains(pos) && idx < app.doc.guides.len() {
                app.doc.guides.remove(idx);
            }
            app.canvas.guide_drag = None;
            app.rev += 1;
        }
    }
    if !ui.input(|i| i.pointer.any_down()) {
        app.canvas.guide_drag = None;
    }
    true
}

pub fn draw_guides(app: &App, p: &Painter, r: Rect) {
    let c = Color32::from_rgb(0x1f, 0xb6, 0xff);
    for (i, g) in app.doc.guides.iter().enumerate() {
        let active = app.canvas.guide_drag == Some(GuideDrag::Move(i));
        let s = Stroke::new(
            if active { 1.5 } else { 1.0 },
            c.gamma_multiply(if active { 1.0 } else { 0.75 }),
        );
        let (a, b, label, at, align) = match *g {
            Guide::X(x) => {
                let sx = app.view.to_screen(r, Point::new(x, 0.0)).x;
                (
                    pos2(sx, r.top()),
                    pos2(sx, r.bottom()),
                    format!("X {x:.1}"),
                    pos2(sx + 4.0, r.top() + 44.0),
                    Align2::LEFT_TOP,
                )
            }
            Guide::Y(y) => {
                let sy = app.view.to_screen(r, Point::new(0.0, y)).y;
                (
                    pos2(r.left(), sy),
                    pos2(r.right(), sy),
                    format!("Y {y:.1}"),
                    pos2(r.right() - 8.0, sy - 3.0),
                    Align2::RIGHT_BOTTOM,
                )
            }
        };
        p.line_segment([a, b], s);
        if active {
            p.text(at, align, label, FontId::proportional(11.0), c);
        }
    }
}
