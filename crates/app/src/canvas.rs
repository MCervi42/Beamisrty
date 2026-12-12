// SPDX-License-Identifier: AGPL-3.0-or-later
//! The design canvas: the bed, the shapes, and mouse interaction.

use beamistry_core::{hit_test, primitives, ShapeId};
use egui::{
    pos2, vec2, Align2, Color32, CursorIcon, FontId, Painter, PointerButton, Pos2, Rect, Sense,
    Shape, Stroke, StrokeKind, Ui, Vec2,
};
use kurbo::{Affine, BezPath, PathEl, Point};

use crate::app::{App, Tool};
use crate::theme;

/// Pan and zoom. Screen position of a point in mm:
/// x = left + pan.x + x_mm * zoom, y = bottom - pan.y - y_mm * zoom (Y up).
#[derive(Debug, Clone, Copy)]
pub struct View {
    pub pan: Vec2,
    /// Screen points per millimetre.
    pub zoom: f32,
}

impl Default for View {
    fn default() -> Self {
        Self {
            pan: vec2(40.0, 40.0),
            zoom: 1.5,
        }
    }
}

impl View {
    pub fn to_screen(self, r: Rect, p: Point) -> Pos2 {
        pos2(
            r.left() + self.pan.x + p.x as f32 * self.zoom,
            r.bottom() - self.pan.y - p.y as f32 * self.zoom,
        )
    }

    pub fn to_world(self, r: Rect, s: Pos2) -> Point {
        Point::new(
            ((s.x - r.left() - self.pan.x) / self.zoom) as f64,
            ((r.bottom() - self.pan.y - s.y) / self.zoom) as f64,
        )
    }

    /// Zooms by `factor`, keeping the point under `anchor` still.
    pub fn zoom_at(&mut self, r: Rect, anchor: Pos2, factor: f32) {
        let before = self.to_world(r, anchor);
        self.zoom = (self.zoom * factor).clamp(0.05, 400.0);
        let after = self.to_screen(r, before);
        self.pan.x += anchor.x - after.x;
        self.pan.y -= anchor.y - after.y;
    }

    /// Shows the whole of `target` (mm) in the canvas with a margin.
    pub fn fit(&mut self, r: Rect, target: kurbo::Rect) {
        let margin = 48.0;
        let w = (target.width() as f32).max(1.0);
        let h = (target.height() as f32).max(1.0);
        self.zoom = ((r.width() - 2.0 * margin) / w)
            .min((r.height() - 2.0 * margin) / h)
            .clamp(0.05, 400.0);
        let c = target.center();
        self.pan.x = r.width() / 2.0 - c.x as f32 * self.zoom;
        self.pan.y = r.height() / 2.0 - c.y as f32 * self.zoom;
    }
}

#[derive(Debug, Clone, Copy, Default)]
enum Drag {
    #[default]
    None,
    Pan,
    Move {
        /// Pointer position where the move started.
        start: Point,
        /// Selection bounds when the move started.
        bounds: kurbo::Rect,
        /// Total move applied so far.
        applied: kurbo::Vec2,
    },
    /// Uniform scale about `anchor` (the corner opposite the handle).
    Scale {
        anchor: Point,
        start: Point,
        /// Scale applied so far, X and Y.
        applied: (f64, f64),
    },
    Marquee {
        start: Point,
    },
    Create {
        start: Point,
    },
}

/// GPU textures for image shapes, keyed by the pixel buffer's address, so
/// moved or duplicated images share one texture.
#[derive(Default)]
pub struct Textures(
    std::collections::HashMap<usize, egui::TextureHandle>,
    /// Engraving results, keyed by image and settings.
    pub(crate) std::collections::HashMap<u64, egui::TextureHandle>,
);

impl std::fmt::Debug for Textures {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} textures", self.0.len())
    }
}

#[derive(Debug, Default)]
pub struct CanvasState {
    pub(crate) textures: Textures,
    /// Where the right-click menu was opened, mm.
    menu_at: Option<Point>,
    /// The job's point the right-click menu was opened on.
    pub menu_point: Option<crate::bed_points::KeyPoint>,
    drag: Drag,
    pub fit_requested: bool,
    initialized: bool,
    pub cursor_mm: Option<Point>,
    hovered: Option<ShapeId>,
    /// Zoom to this area (mm) on the next frame.
    pub fit_to: Option<kurbo::Rect>,
    /// The node tool's shape and selected points.
    pub nodes: crate::nodes::NodeState,
    /// Snap lines to show while dragging.
    pub snap_hints: Vec<crate::snap::Hint>,
    pub guide_drag: Option<crate::snap::GuideDrag>,
    /// The line tool's points so far (click by click).
    pub line_pts: Vec<Point>,
    /// The last measurement, shown until the next one.
    pub measure: Option<(Point, Point)>,
}

impl CanvasState {
    pub fn hovered_shape(&self) -> Option<ShapeId> {
        self.hovered
    }
}

const HANDLE: f32 = 7.0;
const PICK_PX: f32 = 6.0;

pub fn show(app: &mut App, ui: &mut Ui) {
    let (resp, painter) = ui.allocate_painter(ui.available_size(), Sense::click_and_drag());
    let r = resp.rect;
    painter.rect_filled(r, 0.0, theme::bg());

    if !app.canvas.initialized || app.canvas.fit_requested {
        app.view.fit(r, app.fit_target());
        app.canvas.initialized = true;
        app.canvas.fit_requested = false;
    }
    if let Some(t) = app.canvas.fit_to.take() {
        app.view.fit(r, t);
    }

    handle_zoom_and_scroll(app, ui, &resp);
    let hover = resp.hover_pos();
    app.canvas.cursor_mm = hover.map(|h| app.view.to_world(r, h));

    if !app.preview {
        handle_pointer(app, ui, &resp);
    } else if resp.dragged_by(PointerButton::Primary)
        || resp.dragged_by(PointerButton::Middle)
        || resp.dragged_by(PointerButton::Secondary)
    {
        let d = resp.drag_delta();
        app.view.pan += vec2(d.x, -d.y);
    }

    draw_bed(app, &painter, r);
    let placing = matches!(
        app.phase,
        crate::app::Phase::Prepare | crate::app::Phase::Run
    );
    if app.preview {
        if placing {
            crate::position::draw_material(app, &painter, r);
        }
        crate::preview::draw(app, ui.ctx(), &painter, r);
        if placing {
            crate::position::draw_overlays(app, &painter, r);
        }
    } else {
        let result = app.show_image_result;
        draw_images(app, ui.ctx(), &painter, r, result);
        draw_shapes(app, &painter, r);
        if let Some(t) = crate::edit::trace_preview(app) {
            draw_path(&painter, &app.view, r, t, Stroke::new(1.5, theme::accent()));
        }
        if app.tool == Tool::Node {
            crate::nodes::draw(app, ui, &painter, r);
        } else {
            draw_selection(app, &painter, r);
        }
        draw_drag_feedback(app, &painter, r, ui);
    }
    crate::snap::draw_guides(app, &painter, r);
    crate::snap::draw_hints(app, &painter, r);
    crate::hud::problems_on_bed(app, &painter, r);
    draw_machine_head(app, ui, &painter, r);
    draw_notice(app, &painter, r);
    crate::hud::status_pills(app, ui, r);
    crate::hud::issues_chip(app, ui, r);
    crate::hud::hover_card(app, ui, r);
    if app.tool == Tool::Node && !app.preview {
        crate::nodes::bar(app, ui, r);
    }
    crate::quickbar::place_bar(app, ui, r);
    crate::quickbar::view_bar(app, ui, r);
    if app.preview {
        crate::preview::overlays(app, ui, r);
    }

    // Points of the job: hover shows them, a click offers actions there.
    if placing && app.preview {
        let near = resp
            .hover_pos()
            .and_then(|h| crate::bed_points::near(app, r, h));
        if let Some(k) = &near {
            crate::bed_points::draw_hover(app, &painter, r, k);
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        if resp.clicked() {
            if let (Some(k), Some(at)) = (near.clone(), resp.interact_pointer_pos()) {
                app.bed_points.open = Some((k, at));
            }
        }
        if resp.secondary_clicked() {
            app.canvas.menu_point = near;
        }
    }
    // Right-click menu: copy and paste in Design; move the laser, place
    // the job, mark the material.
    if placing || app.phase == crate::app::Phase::Design {
        if resp.secondary_clicked() {
            app.canvas.menu_at = resp.interact_pointer_pos().map(|p| app.view.to_world(r, p));
            if !placing {
                app.canvas.menu_point = None;
            }
        }
        if let Some(at) = app.canvas.menu_at {
            resp.context_menu(|ui| crate::position::canvas_menu(app, ui, at));
        }
    }
}

fn handle_zoom_and_scroll(app: &mut App, ui: &Ui, resp: &egui::Response) {
    let Some(hover) = resp.hover_pos() else {
        return;
    };
    let r = resp.rect;
    let (pinch, wheel_lines, trackpad) = ui.input(|i| {
        let mut lines = 0.0;
        let mut pan = Vec2::ZERO;
        for e in &i.events {
            if let egui::Event::MouseWheel {
                unit,
                delta,
                source,
                modifiers,
                ..
            } = e
            {
                if modifiers.command || modifiers.ctrl {
                    continue; // egui turns these into zoom_delta
                }
                match (source, unit) {
                    (egui::MouseWheelSource::Trackpad, _) | (_, egui::MouseWheelUnit::Point) => {
                        pan += *delta
                    }
                    _ => lines += delta.y,
                }
            }
        }
        (i.zoom_delta(), lines, pan)
    });
    // Mouse wheel zooms, trackpad scroll pans, pinch zooms.
    let dir = if app.settings.invert_zoom { -1.0 } else { 1.0 };
    let factor =
        pinch * (wheel_lines * 0.12 * app.settings.zoom_speed.clamp(0.1, 5.0) as f32 * dir).exp();
    if (factor - 1.0).abs() > 1e-4 {
        app.view.zoom_at(r, hover, factor);
    }
    if trackpad != Vec2::ZERO {
        app.view.pan += vec2(trackpad.x, -trackpad.y);
    }
}

fn handle_pointer(app: &mut App, ui: &Ui, resp: &egui::Response) {
    let r = resp.rect;
    let (shift, space, press_origin) = ui.input(|i| {
        (
            i.modifiers.shift,
            i.key_down(egui::Key::Space),
            i.pointer.press_origin(),
        )
    });

    // Hover feedback.
    app.canvas.hovered = match (app.tool, resp.hover_pos()) {
        (Tool::Select, Some(h)) => pick(app, app.view.to_world(r, h)),
        _ => None,
    };

    // Panning: middle or right drag, or space + drag.
    if resp.dragged_by(PointerButton::Middle)
        || resp.dragged_by(PointerButton::Secondary)
        || (space && resp.dragged_by(PointerButton::Primary))
    {
        let d = resp.drag_delta();
        app.view.pan += vec2(d.x, -d.y);
        app.canvas.drag = Drag::Pan;
        ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
        return;
    }

    if crate::snap::handle_guides(app, ui, resp, |a, w| {
        pick(a, w).is_some() || a.selection_bounds().is_some_and(|b| b.contains(w))
    }) {
        return;
    }
    if app.tool == Tool::Node {
        crate::nodes::pointer(app, ui, resp, pick);
        return;
    }

    let snap_off = crate::snap::suspended(ui);

    if resp.drag_started_by(PointerButton::Primary) {
        let origin = press_origin.unwrap_or_default();
        let w = app.view.to_world(r, origin);
        app.canvas.drag = match app.tool {
            Tool::Rect | Tool::Ellipse | Tool::Polygon | Tool::Measure => Drag::Create {
                start: crate::snap::snap_point(app, w, &[], &[], snap_off).0,
            },
            // A drag draws one straight line, unless points are being clicked.
            Tool::Line if app.canvas.line_pts.is_empty() => Drag::Create {
                start: crate::snap::snap_point(app, w, &[], &[], snap_off).0,
            },
            Tool::Text | Tool::Node | Tool::Line => Drag::None,
            Tool::Select => start_select_drag(app, r, origin, w, shift),
        };
        if matches!(app.canvas.drag, Drag::Move { .. } | Drag::Scale { .. }) {
            app.checkpoint();
        }
    }

    if resp.dragged_by(PointerButton::Primary) {
        if let Some(pos) = resp.interact_pointer_pos() {
            let w = app.view.to_world(r, pos);
            match &mut app.canvas.drag {
                Drag::Move {
                    start,
                    bounds,
                    applied,
                } => {
                    let (start, bounds, done) = (*start, *bounds, *applied);
                    let raw = w - start;
                    let sel = app.selection.clone();
                    let (adj, hints) = crate::snap::snap_box(app, bounds + raw, &sel, snap_off);
                    let total = raw + adj;
                    app.doc.transform(&sel, Affine::translate(total - done));
                    app.canvas.snap_hints = hints;
                    if let Drag::Move { applied, .. } = &mut app.canvas.drag {
                        *applied = total;
                    }
                    app.rev += 1;
                }
                Drag::Create { .. } => {
                    app.canvas.snap_hints = crate::snap::snap_point(app, w, &[], &[], snap_off).1;
                }
                Drag::Scale {
                    anchor,
                    start,
                    applied,
                } => {
                    // Proportional, unless "Keep proportions" is off (Shift
                    // swaps it for the drag).
                    let free = app.keep_ratio == shift;
                    let (fx, fy) = if free {
                        let d0 = *start - *anchor;
                        let d1 = w - *anchor;
                        let k = |a: f64, b: f64| {
                            if a.abs() < 1e-6 {
                                1.0
                            } else {
                                (b / a).max(0.01)
                            }
                        };
                        (k(d0.x, d1.x), k(d0.y, d1.y))
                    } else {
                        let f = (w.distance(*anchor) / start.distance(*anchor).max(1e-9)).max(0.01);
                        (f, f)
                    };
                    let step = (fx / applied.0, fy / applied.1);
                    *applied = (fx, fy);
                    let a = anchor.to_vec2();
                    let t = Affine::translate(a)
                        * Affine::scale_non_uniform(step.0, step.1)
                        * Affine::translate(-a);
                    let sel = app.selection.clone();
                    app.doc.transform(&sel, t);
                    app.rev += 1;
                }
                _ => {}
            }
        }
    }

    if resp.drag_stopped() {
        let end = resp
            .interact_pointer_pos()
            .or(resp.hover_pos())
            .map(|p| app.view.to_world(r, p));
        match (app.canvas.drag, end) {
            (Drag::Marquee { start }, Some(end)) => finish_marquee(app, start, end, shift),
            (Drag::Create { start }, Some(end)) => {
                let end = crate::snap::snap_point(app, end, &[], &[], snap_off).0;
                finish_create(app, start, end, shift)
            }
            (Drag::Move { .. } | Drag::Scale { .. }, _) => app.touched(),
            _ => {}
        }
        app.canvas.drag = Drag::None;
        app.canvas.snap_hints.clear();
    }

    if app.tool == Tool::Line {
        line_clicks(app, ui, resp, r, snap_off);
    } else if !app.canvas.line_pts.is_empty() {
        app.canvas.line_pts.clear();
    }

    if resp.clicked_by(PointerButton::Primary) && app.tool == Tool::Text {
        let w = app
            .view
            .to_world(r, resp.interact_pointer_pos().unwrap_or_default());
        app.add_text_at(w);
        return;
    }

    if resp.clicked_by(PointerButton::Primary) && app.tool == Tool::Select {
        let w = app
            .view
            .to_world(r, resp.interact_pointer_pos().unwrap_or_default());
        match pick(app, w) {
            Some(id) if shift => {
                // A grouped shape comes and goes with its group.
                let members = app.doc.with_groups(&[id]);
                if app.selection.contains(&id) {
                    app.selection.retain(|s| !members.contains(s));
                } else {
                    app.selection.extend(members);
                }
            }
            Some(id) => app.selection = app.doc.with_groups(&[id]),
            None if !shift => app.selection.clear(),
            None => {}
        }
        if let Some(&id) = app.selection.last() {
            app.selected_layer = app.doc.shape(id).map(|s| s.layer);
        }
    }

    // Cursor feedback.
    let cursor = match app.tool {
        Tool::Rect | Tool::Ellipse | Tool::Polygon | Tool::Line | Tool::Measure => {
            CursorIcon::Crosshair
        }
        Tool::Text => CursorIcon::Text,
        Tool::Node => CursorIcon::Default,
        Tool::Select => match resp.hover_pos() {
            Some(h) if handle_at(app, r, h).is_some() => CursorIcon::ResizeNwSe,
            Some(_) if app.canvas.hovered.is_some() => CursorIcon::Move,
            _ => CursorIcon::Default,
        },
    };
    if resp.hovered() {
        ui.ctx().set_cursor_icon(cursor);
    }
}

fn start_select_drag(app: &mut App, r: Rect, origin: Pos2, w: Point, shift: bool) -> Drag {
    if let Some(anchor) = handle_at(app, r, origin) {
        return Drag::Scale {
            anchor,
            start: w,
            applied: (1.0, 1.0),
        };
    }
    if let Some(id) = pick(app, w) {
        if !app.selection.contains(&id) {
            let members = app.doc.with_groups(&[id]);
            if shift {
                app.selection.extend(members);
            } else {
                app.selection = members;
            }
        }
        return move_drag(app, w);
    }
    if let Some(b) = app.selection_bounds() {
        if b.contains(w) {
            return move_drag(app, w);
        }
    }
    Drag::Marquee { start: w }
}

fn move_drag(app: &App, w: Point) -> Drag {
    Drag::Move {
        start: w,
        bounds: app.selection_bounds().unwrap_or_default(),
        applied: kurbo::Vec2::ZERO,
    }
}

/// If `pos` is on a selection corner handle, returns the opposite corner.
fn handle_at(app: &App, r: Rect, pos: Pos2) -> Option<Point> {
    let b = app.selection_bounds()?;
    let corners = [
        (Point::new(b.x0, b.y0), Point::new(b.x1, b.y1)),
        (Point::new(b.x1, b.y0), Point::new(b.x0, b.y1)),
        (Point::new(b.x1, b.y1), Point::new(b.x0, b.y0)),
        (Point::new(b.x0, b.y1), Point::new(b.x1, b.y0)),
    ];
    corners
        .into_iter()
        .find(|(c, _)| app.view.to_screen(r, *c).distance(pos) <= HANDLE + 3.0)
        .map(|(_, opposite)| opposite)
}

/// The shape under `w`: an outline within a few pixels wins, otherwise the
/// smallest closed shape containing the point.
fn pick(app: &App, w: Point) -> Option<ShapeId> {
    let tol = (PICK_PX / app.view.zoom) as f64;
    let mut inside: Option<(ShapeId, f64)> = None;
    for (id, s) in app.doc.shapes() {
        let bb = kurbo::Shape::bounding_box(&s.path).inflate(tol, tol);
        if !bb.contains(w) {
            continue;
        }
        let (d, is_inside) = hit_test(&s.path, w, tol * 0.25);
        if d <= tol {
            return Some(id);
        }
        if is_inside {
            let area = bb.area();
            if inside.is_none_or(|(_, a)| area < a) {
                inside = Some((id, area));
            }
        }
    }
    inside.map(|(id, _)| id)
}

fn finish_marquee(app: &mut App, start: Point, end: Point, shift: bool) {
    let rect = kurbo::Rect::from_points(start, end);
    // Dragging right selects shapes fully inside; dragging left selects any it touches.
    let crossing = end.x < start.x;
    let hits: Vec<ShapeId> = app
        .doc
        .shapes()
        .filter(|(_, s)| {
            let b = kurbo::Shape::bounding_box(&s.path);
            if crossing {
                b.intersect(rect).area() > 0.0 || rect.contains(b.center())
            } else {
                rect.contains(b.origin()) && rect.contains(Point::new(b.x1, b.y1))
            }
        })
        .map(|(id, _)| id)
        .collect();
    if !shift {
        app.selection.clear();
    }
    for id in hits {
        if !app.selection.contains(&id) {
            app.selection.push(id);
        }
    }
    app.selection = app.doc.with_groups(&app.selection);
}

/// The line tool, point by point: a click adds a point, a click on the
/// first point closes the shape, a double-click or Enter finishes it, Esc
/// drops it.
fn line_clicks(app: &mut App, ui: &Ui, resp: &egui::Response, r: Rect, snap_off: bool) {
    let (enter, esc) = ui.input(|i| {
        (
            i.key_pressed(egui::Key::Enter),
            i.key_pressed(egui::Key::Escape),
        )
    });
    if esc {
        app.canvas.line_pts.clear();
        return;
    }
    let finish = |app: &mut App, close: bool| {
        let pts = std::mem::take(&mut app.canvas.line_pts);
        if pts.len() >= 2 {
            let mut p = kurbo::BezPath::new();
            p.move_to(pts[0]);
            for q in &pts[1..] {
                p.line_to(*q);
            }
            if close && pts.len() >= 3 {
                p.close_path();
            }
            app.add_shape(p);
        }
    };
    if enter {
        finish(app, false);
        return;
    }
    if resp.double_clicked_by(PointerButton::Primary) {
        // The double-click's first click added the last point already.
        finish(app, false);
        return;
    }
    if resp.clicked_by(PointerButton::Primary) {
        let Some(pos) = resp.interact_pointer_pos() else {
            return;
        };
        let mut w = crate::snap::snap_point(app, app.view.to_world(r, pos), &[], &[], snap_off).0;
        let shift = ui.input(|i| i.modifiers.shift);
        if let (true, Some(&last)) = (shift, app.canvas.line_pts.last()) {
            w = angle_snap(last, w);
        }
        // Clicking the first point again closes the shape.
        if let Some(&first) = app.canvas.line_pts.first() {
            let near = app.view.to_screen(r, first).distance(pos) < 8.0;
            if near && app.canvas.line_pts.len() >= 3 {
                finish(app, true);
                return;
            }
        }
        if app
            .canvas
            .line_pts
            .last()
            .is_none_or(|l| l.distance(w) > 1e-6)
        {
            app.canvas.line_pts.push(w);
        }
    }
}

/// Holds a line to 15° steps (Shift).
fn angle_snap(from: Point, to: Point) -> Point {
    let d = to - from;
    let step = std::f64::consts::PI / 12.0;
    let a = (d.y.atan2(d.x) / step).round() * step;
    let len = d.hypot();
    Point::new(from.x + len * a.cos(), from.y + len * a.sin())
}

/// A regular polygon or star filling `rect` (corners on the ellipse that
/// fits it), first corner at the top.
pub fn polygon_path(rect: kurbo::Rect, sides: u32, star: bool, inner: f64) -> kurbo::BezPath {
    let n = sides.clamp(3, 64) as usize;
    let c = rect.center();
    let (rx, ry) = (rect.width() / 2.0, rect.height() / 2.0);
    let count = if star { n * 2 } else { n };
    let mut p = kurbo::BezPath::new();
    for i in 0..count {
        let a = std::f64::consts::FRAC_PI_2 + std::f64::consts::TAU * i as f64 / count as f64;
        let k = if star && i % 2 == 1 {
            inner.clamp(0.05, 0.95)
        } else {
            1.0
        };
        let q = Point::new(c.x + rx * k * a.cos(), c.y + ry * k * a.sin());
        if i == 0 {
            p.move_to(q);
        } else {
            p.line_to(q);
        }
    }
    p.close_path();
    p
}

fn finish_create(app: &mut App, start: Point, end: Point, shift: bool) {
    match app.tool {
        Tool::Measure => {
            app.canvas.measure = (start.distance(end) > 1e-6).then_some((start, end));
            return;
        }
        Tool::Line => {
            let end = if shift { angle_snap(start, end) } else { end };
            if start.distance(end) >= 0.5 {
                let mut p = kurbo::BezPath::new();
                p.move_to(start);
                p.line_to(end);
                app.add_shape(p);
            }
            return;
        }
        _ => {}
    }
    let mut end = end;
    if shift {
        let d = (end.x - start.x).abs().max((end.y - start.y).abs());
        end = Point::new(
            start.x + d * (end.x - start.x).signum(),
            start.y + d * (end.y - start.y).signum(),
        );
    }
    let rect = kurbo::Rect::from_points(start, end);
    if rect.width() < 0.5 || rect.height() < 0.5 {
        return;
    }
    match app.tool {
        Tool::Ellipse => app.add_shape(primitives::ellipse(rect)),
        Tool::Polygon => app.add_shape(polygon_path(
            rect,
            app.settings.poly_sides,
            app.settings.poly_star,
            app.settings.star_inner,
        )),
        _ => app.add_rect(rect),
    }
}

// ---- drawing ------------------------------------------------------------

/// Grid spacing that keeps lines at least ~8 px apart.
fn grid_step(zoom: f32) -> (f64, f64) {
    for (minor, major) in [
        (1.0, 10.0),
        (5.0, 50.0),
        (10.0, 50.0),
        (10.0, 100.0),
        (50.0, 500.0),
    ] {
        if minor as f32 * zoom >= 8.0 {
            return (minor, major);
        }
    }
    (100.0, 1000.0)
}

fn draw_bed(app: &App, p: &Painter, r: Rect) {
    let prof = app.settings.profile();
    let (w, h) = (prof.bed_width_mm, prof.bed_height_mm);
    // The work area may start below 0 (a head that goes past the endstop).
    let (x0, y0) = (prof.bed_x0_mm, prof.bed_y0_mm);
    let (x1, y1) = (x0 + w, y0 + h);
    // Grid and ruler lines on whole multiples of the step, so 0 lines up.
    let first = |lo: f64, step: f64| (lo / step).ceil() * step;
    let v = &app.view;
    let look = theme::canvas_look();
    let bed = Rect::from_two_pos(
        v.to_screen(r, Point::new(x0, y0)),
        v.to_screen(r, Point::new(x1, y1)),
    );
    // A soft shadow lifts the bed off the background.
    p.add(
        egui::epaint::Shadow {
            offset: [0, 6],
            blur: 28,
            spread: 2,
            color: Color32::from_black_alpha(if theme::is_dark() { 140 } else { 45 }),
        }
        .as_shape(bed, 3),
    );
    p.rect_filled(bed, 2.0, theme::bed());
    let bp = p.with_clip_rect(bed.intersect(p.clip_rect()));

    if look.bed == theme::BedStyle::Wood {
        // Wavy grain, fixed to the bed so it moves with it.
        let grain = Color32::from_rgba_unmultiplied(140, 98, 50, 34);
        let mut y = y0 + 3.0;
        let mut k = 0u32;
        while y < y1 {
            let seed = (k.wrapping_mul(2_654_435_761) >> 16) as f64 / 65_536.0;
            let pts: Vec<Pos2> = (0..=48)
                .map(|i| {
                    let x = x0 + w * i as f64 / 48.0;
                    let wob = (x / w * 7.0 + seed * 9.0).sin() * 1.6
                        + (x / w * 23.0 + seed * 3.0).sin() * 0.5;
                    v.to_screen(r, Point::new(x, y + wob))
                })
                .collect();
            bp.add(Shape::line(pts, Stroke::new(1.0, grain)));
            y += 4.0 + seed * 7.0;
            k += 1;
        }
    }

    let (mut minor, mut major) = grid_step(v.zoom);
    if look.grid_mm > 0.0 {
        minor = look.grid_mm;
        major = if minor >= 10.0 {
            minor * 5.0
        } else {
            minor * 10.0
        };
    }
    let lines = |step: f64, color: Color32| {
        if step * (v.zoom as f64) < 4.0 {
            return; // too dense to be useful
        }
        let mut x = first(x0, step);
        while x <= x1 + 1e-9 {
            let a = v.to_screen(r, Point::new(x, y0));
            let b = v.to_screen(r, Point::new(x, y1));
            bp.line_segment([a, b], Stroke::new(1.0, color));
            x += step;
        }
        let mut y = first(y0, step);
        while y <= y1 + 1e-9 {
            let a = v.to_screen(r, Point::new(x0, y));
            let b = v.to_screen(r, Point::new(x1, y));
            bp.line_segment([a, b], Stroke::new(1.0, color));
            y += step;
        }
    };
    if look.grid {
        lines(minor, theme::grid_minor());
        lines(major, theme::grid_major());
    }
    // Below 0: shaded and hatched, so it's clear these coordinates are
    // negative (often past the edge of the table).
    let neg = |rx0: f64, ry0: f64, rx1: f64, ry1: f64, label: &str| {
        if rx1 - rx0 <= 0.0 || ry1 - ry0 <= 0.0 {
            return;
        }
        let rr = Rect::from_two_pos(
            v.to_screen(r, Point::new(rx0, ry0)),
            v.to_screen(r, Point::new(rx1, ry1)),
        );
        let tint = theme::warn();
        bp.rect_filled(rr, 0.0, tint.gamma_multiply(0.10));
        let hp = bp.with_clip_rect(rr.intersect(bp.clip_rect()));
        let gap = 9.0;
        let mut k = -rr.height();
        while k < rr.width() {
            let a = pos2(rr.left() + k, rr.bottom());
            let b = pos2(rr.left() + k + rr.height(), rr.top());
            hp.line_segment([a, b], Stroke::new(1.0, tint.gamma_multiply(0.18)));
            k += gap;
        }
        if rr.width() > 30.0 && rr.height() > 16.0 {
            hp.text(
                rr.center(),
                Align2::CENTER_CENTER,
                label,
                FontId::proportional(11.0),
                tint.gamma_multiply(0.8),
            );
        }
    };
    if x0 < 0.0 {
        neg(x0, y0, x1.min(0.0), y1, "X < 0");
    }
    if y0 < 0.0 {
        neg(x0.max(0.0), y0, x1, y1.min(0.0), "Y < 0");
    }
    if x0 < 0.0 || y0 < 0.0 {
        // The 0 lines themselves, clearly.
        let zero = Stroke::new(1.2, theme::warn().gamma_multiply(0.55));
        if x0 < 0.0 && x1 > 0.0 {
            bp.line_segment(
                [
                    v.to_screen(r, Point::new(0.0, y0)),
                    v.to_screen(r, Point::new(0.0, y1)),
                ],
                zero,
            );
        }
        if y0 < 0.0 && y1 > 0.0 {
            bp.line_segment(
                [
                    v.to_screen(r, Point::new(x0, 0.0)),
                    v.to_screen(r, Point::new(x1, 0.0)),
                ],
                zero,
            );
        }
    }
    p.rect_stroke(
        bed,
        2.0,
        Stroke::new(1.0, theme::bed_border()),
        StrokeKind::Outside,
    );

    // Rulers along the bottom and left edges, outside the bed.
    let font = FontId::proportional(10.5);
    let tick = theme::muted().gamma_multiply(0.7);
    if look.rulers {
        let mut step = minor;
        while step * (v.zoom as f64) < 5.0 {
            step *= 2.0;
        }
        let mut x = first(x0, step);
        let mut i = 0usize;
        while x <= x1 + 1e-9 {
            let s = v.to_screen(r, Point::new(x, y0));
            let long = (x / major).fract().abs() < 1e-6 || (x / major).fract() > 1.0 - 1e-6;
            let len = if long {
                7.0
            } else if i.is_multiple_of(5) {
                4.5
            } else {
                2.5
            };
            p.line_segment(
                [s + vec2(0.0, 1.0), s + vec2(0.0, 1.0 + len)],
                Stroke::new(1.0, tick),
            );
            x += step;
            i += 1;
        }
        let mut y = first(y0, step);
        i = 0;
        while y <= y1 + 1e-9 {
            let s = v.to_screen(r, Point::new(x0, y));
            let long = (y / major).fract().abs() < 1e-6 || (y / major).fract() > 1.0 - 1e-6;
            let len = if long {
                7.0
            } else if i.is_multiple_of(5) {
                4.5
            } else {
                2.5
            };
            p.line_segment(
                [s - vec2(1.0, 0.0), s - vec2(1.0 + len, 0.0)],
                Stroke::new(1.0, tick),
            );
            y += step;
            i += 1;
        }
    }
    let gap = if look.rulers { 10.0 } else { 6.0 };
    let mut x = first(x0, major);
    while x <= x1 + 1e-9 {
        // 0 is labelled by the origin marker.
        if look.origin_marker && x.abs() < 1e-9 {
            x += major;
            continue;
        }
        let s = v.to_screen(r, Point::new(x, y0));
        p.text(
            s + vec2(0.0, gap),
            Align2::CENTER_TOP,
            format!("{x:.0}"),
            font.clone(),
            theme::muted(),
        );
        x += major;
    }
    let mut y = first(y0, major);
    while y <= y1 + 1e-9 {
        if y.abs() < 1e-9 {
            y += major;
            continue;
        }
        let s = v.to_screen(r, Point::new(x0, y));
        p.text(
            s - vec2(gap, 0.0),
            Align2::RIGHT_CENTER,
            format!("{y:.0}"),
            font.clone(),
            theme::muted(),
        );
        y += major;
    }
    // Bed size, top right.
    // The size always shows; a long machine name is cut short.
    let size = if x0 != 0.0 || y0 != 0.0 {
        format!("{w:.0} × {h:.0} mm · X {x0:.0}…{x1:.0}  Y {y0:.0}…{y1:.0}")
    } else {
        format!("{w:.0} × {h:.0} mm")
    };
    let size_r = theme::text_elided(
        p,
        bed.right_top() + vec2(0.0, -6.0),
        Align2::RIGHT_BOTTOM,
        &size,
        font.clone(),
        theme::muted(),
        f32::INFINITY,
    );
    theme::text_elided(
        p,
        size_r.left_bottom() + vec2(-4.0, 0.0),
        Align2::RIGHT_BOTTOM,
        &format!("{} ·", prof.name),
        font.clone(),
        theme::muted(),
        (bed.width() * 0.45 - size_r.width()).max(0.0),
    );

    // Where 0,0 is, and which way X and Y go.
    let o = v.to_screen(r, Point::ORIGIN);
    if look.origin_marker {
        let len = 34.0;
        let arrow = |dir: Vec2, color: Color32, label: &str| {
            let tip = o + dir * len;
            let s = Stroke::new(2.0, color);
            p.line_segment([o, tip], s);
            let n = vec2(-dir.y, dir.x);
            p.add(Shape::convex_polygon(
                vec![tip + dir * 6.0, tip + n * 4.0, tip - n * 4.0],
                color,
                Stroke::NONE,
            ));
            p.text(
                tip + dir * 12.0,
                Align2::CENTER_CENTER,
                label,
                FontId::proportional(11.0),
                color,
            );
        };
        arrow(vec2(1.0, 0.0), theme::danger(), "X");
        arrow(vec2(0.0, -1.0), theme::ok(), "Y");
        if theme::glow_on() {
            theme::glow(p, o, 14.0, theme::accent().gamma_multiply(0.5));
        }
        p.circle(o, 4.5, theme::accent(), Stroke::new(1.5, theme::bed()));
        p.text(
            o + vec2(-6.0, 6.0),
            Align2::RIGHT_TOP,
            "0,0",
            FontId::proportional(10.5),
            theme::accent(),
        );
    } else {
        p.circle_filled(o, 3.5, theme::accent());
    }
}

/// Screen-space polylines for a path, flattened to sub-pixel accuracy.
fn screen_polylines(v: &View, r: Rect, path: &BezPath) -> Vec<(Vec<Pos2>, bool)> {
    let tol = (0.35 / v.zoom) as f64;
    let mut out: Vec<(Vec<Pos2>, bool)> = Vec::new();
    let mut cur: Vec<Pos2> = Vec::new();
    kurbo::flatten(path.iter(), tol.max(1e-4), |el| match el {
        PathEl::MoveTo(q) => {
            if cur.len() > 1 {
                out.push((std::mem::take(&mut cur), false));
            }
            cur.clear();
            cur.push(v.to_screen(r, q));
        }
        PathEl::LineTo(q) => cur.push(v.to_screen(r, q)),
        PathEl::ClosePath if cur.len() > 1 => {
            out.push((std::mem::take(&mut cur), true));
        }
        _ => {}
    });
    if cur.len() > 1 {
        out.push((cur, false));
    }
    out
}

fn draw_path(p: &Painter, v: &View, r: Rect, path: &BezPath, stroke: Stroke) {
    for (pts, closed) in screen_polylines(v, r, path) {
        if closed {
            p.add(Shape::closed_line(pts, stroke));
        } else {
            p.add(Shape::line(pts, stroke));
        }
    }
}

/// Most dots computed for an on-screen result preview.
const PREVIEW_DOTS: f64 = 600_000.0;

/// A texture of what will burn for an image shape (dark = burned).
pub(crate) fn result_texture(
    app: &mut App,
    ctx: &egui::Context,
    id: ShapeId,
    live: &mut std::collections::HashSet<u64>,
) -> Option<(egui::TextureId, kurbo::Rect)> {
    use std::hash::{Hash, Hasher};
    let s = app.doc.shape(id)?;
    let (img, rect) = (s.image.as_ref()?, s.image_rect()?);
    let layer = app.doc.layer(s.layer)?;
    let mut h = std::collections::hash_map::DefaultHasher::new();
    (std::sync::Arc::as_ptr(&img.gray) as usize).hash(&mut h);
    format!(
        "{:?}{:?}{:.4}{:.4}",
        layer.image,
        layer.settings,
        rect.width(),
        rect.height()
    )
    .hash(&mut h);
    let key = h.finish();
    live.insert(key);
    let tex = app.canvas.textures.1.entry(key).or_insert_with(|| {
        let (w, hgt, px) = beamistry_plan::raster::preview(
            img,
            rect,
            &layer.settings.sanitized(),
            &layer.image,
            PREVIEW_DOTS,
        );
        ctx.load_texture(
            format!("result-{key}"),
            egui::ColorImage::from_gray([w, hgt], &px),
            egui::TextureOptions::NEAREST,
        )
    });
    Some((tex.id(), rect))
}

fn draw_images(app: &mut App, ctx: &egui::Context, p: &Painter, r: Rect, result: bool) {
    let mut live = std::collections::HashSet::new();
    let mut live_results = std::collections::HashSet::new();
    let ids: Vec<ShapeId> = app
        .doc
        .shapes()
        .filter(|(_, s)| s.image.is_some())
        .map(|(id, _)| id)
        .collect();
    let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
    for id in ids {
        let Some(s) = app.doc.shape(id) else { continue };
        let (Some(img), Some(rect)) = (s.image.clone(), s.image_rect()) else {
            continue;
        };
        let layer_on = app.doc.layer(s.layer).is_none_or(|l| l.enabled);
        let tint = if layer_on {
            Color32::WHITE
        } else {
            Color32::from_white_alpha(80)
        };
        let screen = Rect::from_two_pos(
            app.view.to_screen(r, Point::new(rect.x0, rect.y1)),
            app.view.to_screen(r, Point::new(rect.x1, rect.y0)),
        );
        if result {
            if let Some((tex, _)) = result_texture(app, ctx, id, &mut live_results) {
                p.image(tex, screen, uv, tint);
                continue;
            }
        }
        let key = std::sync::Arc::as_ptr(&img.gray) as usize;
        live.insert(key);
        let tex = app.canvas.textures.0.entry(key).or_insert_with(|| {
            let pixels =
                egui::ColorImage::from_gray([img.width as usize, img.height as usize], &img.gray);
            ctx.load_texture(format!("image-{key}"), pixels, egui::TextureOptions::LINEAR)
        });
        p.image(tex.id(), screen, uv, tint);
    }
    app.canvas.textures.0.retain(|k, _| live.contains(k));
    if result {
        app.canvas
            .textures
            .1
            .retain(|k, _| live_results.contains(k));
    }
}

fn draw_shapes(app: &App, p: &Painter, r: Rect) {
    for (id, s) in app.doc.shapes() {
        let Some(layer) = app.doc.layer(s.layer) else {
            continue;
        };
        let mut color = theme::on_bed(theme::color32(layer.color));
        if !layer.enabled {
            color = color.gamma_multiply(0.3);
        }
        let selected = app.selection.contains(&id);
        let hovered = app.canvas.hovered == Some(id);
        let width = if selected || hovered { 2.0 } else { 1.25 };
        draw_path(p, &app.view, r, &s.path, Stroke::new(width, color));
        if selected {
            // A thin bright overlay shows selection without hiding the layer colour.
            let pts = screen_polylines(&app.view, r, &s.path);
            for (pts, closed) in pts {
                let mut pts = pts;
                if closed {
                    pts.push(pts[0]);
                }
                p.extend(Shape::dashed_line(
                    &pts,
                    Stroke::new(1.0, theme::selection()),
                    4.0,
                    4.0,
                ));
            }
        }
    }
}

fn draw_selection(app: &App, p: &Painter, r: Rect) {
    let Some(b) = app.selection_bounds() else {
        return;
    };
    let v = &app.view;
    let rect = Rect::from_two_pos(
        v.to_screen(r, Point::new(b.x0, b.y0)),
        v.to_screen(r, Point::new(b.x1, b.y1)),
    )
    .expand(2.0);
    p.rect_stroke(
        rect,
        0.0,
        Stroke::new(1.0, theme::selection()),
        StrokeKind::Middle,
    );
    for c in [
        rect.left_top(),
        rect.right_top(),
        rect.left_bottom(),
        rect.right_bottom(),
    ] {
        let h = Rect::from_center_size(c, Vec2::splat(HANDLE));
        p.rect_filled(h, 1.5, Color32::WHITE);
        p.rect_stroke(
            h,
            1.5,
            Stroke::new(1.2, theme::selection()),
            StrokeKind::Middle,
        );
    }
    // Dimension lines: width below, height to the right.
    let col = theme::selection();
    let s = Stroke::new(1.0, col.gamma_multiply(0.8));
    let font = FontId::proportional(11.0);
    let tag = |at: Pos2, align: Align2, text: String| {
        let g = p.layout_no_wrap(text, font.clone(), theme::readable_on(col));
        let tr = align.anchor_size(at, g.size() + vec2(10.0, 4.0));
        p.rect_filled(tr, 4.0, col);
        p.galley(tr.min + vec2(5.0, 2.0), g, theme::readable_on(col));
    };
    let y = rect.bottom() + 14.0;
    p.line_segment([pos2(rect.left(), y), pos2(rect.right(), y)], s);
    for x in [rect.left(), rect.right()] {
        p.line_segment([pos2(x, y - 4.0), pos2(x, y + 4.0)], s);
    }
    tag(
        pos2(rect.center().x, y),
        Align2::CENTER_CENTER,
        format!("{:.1} mm", b.width()),
    );
    let x = rect.right() + 14.0;
    p.line_segment([pos2(x, rect.top()), pos2(x, rect.bottom())], s);
    for y in [rect.top(), rect.bottom()] {
        p.line_segment([pos2(x - 4.0, y), pos2(x + 4.0, y)], s);
    }
    tag(
        pos2(x, rect.center().y),
        Align2::CENTER_CENTER,
        format!("{:.1} mm", b.height()),
    );
    // Position of the bottom-left corner.
    p.text(
        rect.left_top() + vec2(0.0, -6.0),
        Align2::LEFT_BOTTOM,
        format!("X {:.1}  Y {:.1}", b.x0, b.y0),
        FontId::proportional(10.5),
        col,
    );
}

/// A measurement: the line, its length, X and Y distances and angle.
fn draw_measure(p: &Painter, v: &View, r: Rect, a: Point, b: Point) {
    let (sa, sb) = (v.to_screen(r, a), v.to_screen(r, b));
    let col = theme::accent();
    p.line_segment([sa, sb], Stroke::new(1.5, col));
    for q in [sa, sb] {
        p.circle_filled(q, 3.0, col);
    }
    // The X and Y legs, dashed.
    let corner = v.to_screen(r, Point::new(b.x, a.y));
    for (x, y) in [(sa, corner), (corner, sb)] {
        p.extend(Shape::dashed_line(
            &[x, y],
            Stroke::new(1.0, theme::muted()),
            4.0,
            3.0,
        ));
    }
    let d = b - a;
    let ang = d.y.atan2(d.x).to_degrees();
    let text = format!(
        "{:.2} mm\nX {:.2}  Y {:.2}\n{:.1}°",
        d.hypot(),
        d.x.abs(),
        d.y.abs(),
        ang
    );
    let at = sb + vec2(12.0, 12.0);
    let galley = p.layout_no_wrap(text, FontId::monospace(11.5), theme::text());
    let bg = Rect::from_min_size(at, galley.size()).expand(5.0);
    p.rect_filled(bg, 5.0, theme::surface().gamma_multiply(0.95));
    p.rect_stroke(bg, 5.0, Stroke::new(1.0, col), StrokeKind::Inside);
    p.galley(at, galley, theme::text());
}

/// The line tool's points so far, with a rubber band to the pointer, and
/// the last measurement.
fn draw_tool_extras(app: &App, p: &Painter, r: Rect, ui: &Ui) {
    let v = &app.view;
    if app.tool == Tool::Measure {
        if let (Some((a, b)), Drag::None) = (app.canvas.measure, app.canvas.drag) {
            draw_measure(p, v, r, a, b);
        }
    }
    if app.tool != Tool::Line || app.canvas.line_pts.is_empty() {
        return;
    }
    let col = theme::color32(app.current_color);
    let pts: Vec<Pos2> = app
        .canvas
        .line_pts
        .iter()
        .map(|q| v.to_screen(r, *q))
        .collect();
    p.add(Shape::line(pts.clone(), Stroke::new(1.5, col)));
    for q in &pts {
        p.circle_filled(*q, 3.0, col);
    }
    if let Some(pos) = ui.input(|i| i.pointer.latest_pos()) {
        let last = *pts.last().expect("not empty");
        p.extend(Shape::dashed_line(
            &[last, pos],
            Stroke::new(1.0, col),
            5.0,
            3.0,
        ));
        if pts.len() >= 3 && pts[0].distance(pos) < 8.0 {
            p.circle_stroke(pts[0], 7.0, Stroke::new(1.5, theme::accent()));
        }
    }
}

fn draw_drag_feedback(app: &App, p: &Painter, r: Rect, ui: &Ui) {
    draw_tool_extras(app, p, r, ui);
    let Some(pos) = ui.input(|i| i.pointer.latest_pos()) else {
        return;
    };
    let v = &app.view;
    let cur = v.to_world(r, pos);
    match app.canvas.drag {
        Drag::Marquee { start } => {
            let rect = Rect::from_two_pos(v.to_screen(r, start), pos);
            let crossing = cur.x < start.x;
            p.rect_filled(rect, 0.0, theme::selection().gamma_multiply(0.08));
            if crossing {
                let pts = [
                    rect.left_top(),
                    rect.right_top(),
                    rect.right_bottom(),
                    rect.left_bottom(),
                    rect.left_top(),
                ];
                p.extend(Shape::dashed_line(
                    &pts,
                    Stroke::new(1.0, theme::selection()),
                    5.0,
                    3.0,
                ));
            } else {
                p.rect_stroke(
                    rect,
                    0.0,
                    Stroke::new(1.0, theme::selection()),
                    StrokeKind::Middle,
                );
            }
        }
        Drag::Create { start } if matches!(app.tool, Tool::Measure | Tool::Line) => {
            let shift = ui.input(|i| i.modifiers.shift);
            let end = if app.tool == Tool::Line && shift {
                angle_snap(start, cur)
            } else {
                cur
            };
            if app.tool == Tool::Measure {
                draw_measure(p, v, r, start, end);
            } else {
                let mut path = kurbo::BezPath::new();
                path.move_to(start);
                path.line_to(end);
                draw_path(
                    p,
                    v,
                    r,
                    &path,
                    Stroke::new(1.5, theme::color32(app.current_color)),
                );
                p.text(
                    pos + vec2(12.0, 12.0),
                    Align2::LEFT_TOP,
                    format!("{:.1} mm", start.distance(end)),
                    FontId::proportional(11.0),
                    theme::grid_label(),
                );
            }
        }
        Drag::Create { start } => {
            let rect = kurbo::Rect::from_points(start, cur);
            let path = match app.tool {
                Tool::Ellipse => primitives::ellipse(rect),
                Tool::Polygon => polygon_path(
                    rect,
                    app.settings.poly_sides,
                    app.settings.poly_star,
                    app.settings.star_inner,
                ),
                _ if rect.width() > 0.0 && rect.height() > 0.0 => {
                    beamistry_core::RectData::new(rect, app.settings.rect_radius_mm).path()
                }
                _ => primitives::rect(rect),
            };
            draw_path(
                p,
                v,
                r,
                &path,
                Stroke::new(1.5, theme::color32(app.current_color)),
            );
            p.text(
                pos + vec2(12.0, 12.0),
                Align2::LEFT_TOP,
                format!("{:.1} × {:.1} mm", rect.width(), rect.height()),
                FontId::proportional(11.0),
                theme::grid_label(),
            );
        }
        _ => {}
    }
}

fn draw_machine_head(app: &App, ui: &Ui, p: &Painter, r: Rect) {
    if !app.is_connected() {
        return;
    }
    let Some(Point { x, y }) = app.laser_xy() else {
        return;
    };
    let c = app.view.to_screen(r, Point::new(x, y));
    let firing = app.job_running && !app.paused;
    let color = if firing { theme::danger() } else { theme::ok() };
    let pulse = if theme::animations_on() {
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(33));
        0.5 + 0.5 * (ui.input(|i| i.time) as f32 * 6.0).sin()
    } else {
        0.6
    };
    if theme::glow_on() {
        let k = if firing { 0.55 + 0.35 * pulse } else { 0.25 };
        theme::glow(
            p,
            c,
            if firing { 34.0 } else { 20.0 },
            color.gamma_multiply(k),
        );
    }
    if firing {
        p.circle_filled(c, 3.0, Color32::from_rgb(255, 236, 214));
    }
    // Head outline and crosshair with a gap in the middle.
    let s = Stroke::new(1.5, color);
    p.circle_stroke(c, 7.0, s);
    for d in [
        vec2(1.0, 0.0),
        vec2(-1.0, 0.0),
        vec2(0.0, 1.0),
        vec2(0.0, -1.0),
    ] {
        p.line_segment([c + d * 10.0, c + d * 16.0], s);
    }
    // Where it is, in a small label.
    let label = format!("{x:.1}, {y:.1}");
    let g = p.layout_no_wrap(label, FontId::monospace(10.5), theme::text());
    let lr = Rect::from_min_size(c + vec2(14.0, 10.0), g.size() + vec2(10.0, 4.0));
    p.rect_filled(lr, 4.0, theme::panel().gamma_multiply(0.9));
    p.rect_stroke(
        lr,
        4.0,
        Stroke::new(1.0, color.gamma_multiply(0.6)),
        StrokeKind::Inside,
    );
    p.galley(lr.min + vec2(5.0, 2.0), g, theme::text());
}

fn draw_notice(app: &App, p: &Painter, r: Rect) {
    let Some((msg, kind, at)) = &app.notice else {
        return;
    };
    let accent = match kind {
        crate::app::NoticeKind::Info => theme::accent(),
        crate::app::NoticeKind::Error => theme::danger(),
    };
    let galley = p.layout(
        msg.clone(),
        FontId::proportional(13.0),
        theme::text(),
        420.0,
    );
    let size = galley.size() + vec2(48.0, 20.0);
    // Slide up as it appears.
    let k = if theme::animations_on() {
        (at.elapsed().as_secs_f32() / 0.2).clamp(0.0, 1.0)
    } else {
        1.0
    };
    let rise = (1.0 - k) * 12.0;
    let rect = Rect::from_min_size(
        pos2(
            r.center().x - size.x / 2.0,
            r.bottom() - size.y - 22.0 + rise,
        ),
        size,
    );
    let rad = theme::card_radius();
    p.add(
        egui::epaint::Shadow {
            offset: [0, 6],
            blur: 20,
            spread: 0,
            color: Color32::from_black_alpha(90),
        }
        .as_shape(rect, rad),
    );
    p.rect_filled(rect, rad, theme::panel());
    p.rect_stroke(
        rect,
        rad,
        Stroke::new(1.0, accent.gamma_multiply(0.6)),
        StrokeKind::Inside,
    );
    let bar = Rect::from_min_size(rect.min + vec2(8.0, 8.0), vec2(3.0, rect.height() - 16.0));
    p.rect_filled(bar, 1.5, accent);
    if matches!(kind, crate::app::NoticeKind::Error) {
        crate::hud::warn_icon(p, pos2(rect.left() + 24.0, rect.center().y), 14.0, accent);
    } else {
        p.circle_filled(pos2(rect.left() + 24.0, rect.center().y), 4.0, accent);
    }
    p.galley(rect.min + vec2(36.0, 10.0), galley, theme::text());
}
