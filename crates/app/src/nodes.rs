// SPDX-License-Identifier: AGPL-3.0-or-later
//! The node tool: edit the points and curve handles of a shape.
//!
//! Click a shape to edit it. Drag points and handles; Shift-click or drag a
//! box to pick several points; double-click a line to add a point; Delete
//! removes points. The bar at the top of the canvas closes, breaks and
//! straightens paths.

use beamistry_core::ShapeId;
use egui::{
    pos2, vec2, Color32, CursorIcon, Painter, PointerButton, Pos2, Rect, Stroke, StrokeKind, Ui,
};
use kurbo::{BezPath, CubicBez, Line, ParamCurve, ParamCurveNearest, PathEl, Point, QuadBez};

use crate::app::App;
use crate::i18n::tr;
use crate::{snap, theme};

/// A point that can be dragged: an element's end point, or one of its
/// curve handles (element, 0 or 1).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Grip {
    Node(usize),
    Ctrl(usize, usize),
}

#[derive(Debug, Clone, Default)]
pub struct NodeState {
    pub shape: Option<ShapeId>,
    pub selected: Vec<usize>,
    drag: Option<NodeDrag>,
}

#[derive(Debug, Clone, Copy)]
enum NodeDrag {
    Grip {
        grip: Grip,
        start: Point,
        applied: kurbo::Vec2,
    },
    Marquee {
        start: Point,
    },
}

const GRIP_PX: f32 = 7.0;

fn end(el: &PathEl) -> Option<Point> {
    match *el {
        PathEl::MoveTo(p) | PathEl::LineTo(p) | PathEl::QuadTo(_, p) | PathEl::CurveTo(_, _, p) => {
            Some(p)
        }
        PathEl::ClosePath => None,
    }
}

fn ctrls(el: &PathEl) -> Vec<Point> {
    match *el {
        PathEl::QuadTo(a, _) => vec![a],
        PathEl::CurveTo(a, b, _) => vec![a, b],
        _ => vec![],
    }
}

/// Start of each element's segment (the previous end point), and the start
/// of its subpath.
fn starts(els: &[PathEl]) -> Vec<(Point, Point)> {
    let mut out = Vec::with_capacity(els.len());
    let (mut last, mut sub) = (Point::ORIGIN, Point::ORIGIN);
    for el in els {
        out.push((last, sub));
        match *el {
            PathEl::MoveTo(p) => {
                sub = p;
                last = p;
            }
            PathEl::ClosePath => last = sub,
            _ => last = end(el).unwrap_or(last),
        }
    }
    out
}

/// Which node a control point hangs from: the first handle of a curve
/// belongs to the previous point, the second to its own end point.
fn ctrl_anchor(els: &[PathEl], st: &[(Point, Point)], i: usize, k: usize) -> Point {
    match els[i] {
        PathEl::CurveTo(_, _, p) if k == 1 => p,
        _ => st[i].0,
    }
}

fn grip_pos(els: &[PathEl], g: Grip) -> Option<Point> {
    match g {
        Grip::Node(i) => els.get(i).and_then(end),
        Grip::Ctrl(i, k) => els.get(i).and_then(|e| ctrls(e).get(k).copied()),
    }
}

fn set_grip(els: &mut [PathEl], g: Grip, p: Point) {
    match g {
        Grip::Node(i) => match &mut els[i] {
            PathEl::MoveTo(q)
            | PathEl::LineTo(q)
            | PathEl::QuadTo(_, q)
            | PathEl::CurveTo(_, _, q) => *q = p,
            PathEl::ClosePath => {}
        },
        Grip::Ctrl(i, k) => match &mut els[i] {
            PathEl::QuadTo(a, _) => *a = p,
            PathEl::CurveTo(a, b, _) => {
                if k == 0 {
                    *a = p
                } else {
                    *b = p
                }
            }
            _ => {}
        },
    }
}

/// Moves node `i` by `d`, taking its handles along. In a closed subpath
/// whose last point repeats the first, both move together.
fn move_node(els: &mut [PathEl], i: usize, d: kurbo::Vec2) {
    let Some(p) = els.get(i).and_then(end) else {
        return;
    };
    set_grip(els, Grip::Node(i), p + d);
    if let PathEl::CurveTo(_, b, _) = &mut els[i] {
        *b += d;
    }
    if let Some(PathEl::CurveTo(a, _, _)) = els.get_mut(i + 1) {
        *a += d;
    }
    if matches!(els[i], PathEl::MoveTo(_)) {
        // Find this subpath's last element before its close.
        let mut j = i + 1;
        while j < els.len() && !matches!(els[j], PathEl::MoveTo(_) | PathEl::ClosePath) {
            j += 1;
        }
        if j < els.len() && matches!(els[j], PathEl::ClosePath) && j > i + 1 {
            let last = j - 1;
            if els[last].end_point_eq(p) {
                set_grip(els, Grip::Node(last), p + d);
                if let PathEl::CurveTo(_, b, _) = &mut els[last] {
                    *b += d;
                }
            }
        }
    }
}

trait EndEq {
    fn end_point_eq(&self, p: Point) -> bool;
}
impl EndEq for PathEl {
    fn end_point_eq(&self, p: Point) -> bool {
        end(self).is_some_and(|q| q.distance(p) < 1e-6)
    }
}

/// Picks the grip under `pos`, handles first.
fn grip_at(app: &App, r: Rect, els: &[PathEl], pos: Pos2) -> Option<Grip> {
    let v = &app.view;
    for (i, el) in els.iter().enumerate() {
        for (k, c) in ctrls(el).into_iter().enumerate() {
            if v.to_screen(r, c).distance(pos) <= GRIP_PX {
                return Some(Grip::Ctrl(i, k));
            }
        }
    }
    els.iter()
        .enumerate()
        .find(|(_, el)| end(el).is_some_and(|p| v.to_screen(r, p).distance(pos) <= GRIP_PX))
        .map(|(i, _)| Grip::Node(i))
}

/// The segment nearest to `w`: (element index, parameter, distance).
fn nearest_segment(els: &[PathEl], w: Point) -> Option<(usize, f64, f64)> {
    let st = starts(els);
    let mut best: Option<(usize, f64, f64)> = None;
    for (i, el) in els.iter().enumerate() {
        let (a, sub) = st[i];
        let n = match *el {
            PathEl::LineTo(p) => Line::new(a, p).nearest(w, 1e-6),
            PathEl::QuadTo(c, p) => QuadBez::new(a, c, p).nearest(w, 1e-6),
            PathEl::CurveTo(c1, c2, p) => CubicBez::new(a, c1, c2, p).nearest(w, 1e-6),
            PathEl::ClosePath if a.distance(sub) > 1e-9 => Line::new(a, sub).nearest(w, 1e-6),
            _ => continue,
        };
        let d = n.distance_sq.sqrt();
        if best.is_none_or(|b| d < b.2) {
            best = Some((i, n.t, d));
        }
    }
    best
}

/// Splits segment `i` at `t`, adding a point. Returns the new node's index.
fn insert_at(els: &mut Vec<PathEl>, i: usize, t: f64) -> usize {
    let st = starts(els);
    let (a, sub) = st[i];
    match els[i] {
        PathEl::LineTo(p) => {
            let m = Line::new(a, p).eval(t);
            els.insert(i, PathEl::LineTo(m));
            i
        }
        PathEl::QuadTo(c, p) => {
            let q = QuadBez::new(a, c, p);
            let (l, rr) = (q.subsegment(0.0..t), q.subsegment(t..1.0));
            els[i] = PathEl::QuadTo(rr.p1, rr.p2);
            els.insert(i, PathEl::QuadTo(l.p1, l.p2));
            i
        }
        PathEl::CurveTo(c1, c2, p) => {
            let cb = CubicBez::new(a, c1, c2, p);
            let (l, rr) = (cb.subsegment(0.0..t), cb.subsegment(t..1.0));
            els[i] = PathEl::CurveTo(rr.p1, rr.p2, rr.p3);
            els.insert(i, PathEl::CurveTo(l.p1, l.p2, l.p3));
            i
        }
        PathEl::ClosePath => {
            let m = Line::new(a, sub).eval(t);
            els.insert(i, PathEl::LineTo(m));
            i
        }
        PathEl::MoveTo(_) => i,
    }
}

/// Removes nodes, keeping the rest of each subpath connected.
fn delete_nodes(els: &[PathEl], del: &[usize]) -> Vec<PathEl> {
    let mut out: Vec<PathEl> = Vec::with_capacity(els.len());
    let mut pending_move = false;
    for (i, el) in els.iter().enumerate() {
        let gone = del.contains(&i);
        match *el {
            PathEl::MoveTo(p) => {
                if gone {
                    pending_move = true;
                } else {
                    pending_move = false;
                    out.push(PathEl::MoveTo(p));
                }
            }
            PathEl::ClosePath => {
                if !pending_move {
                    out.push(PathEl::ClosePath);
                }
                pending_move = false;
            }
            _ if gone => {}
            _ => {
                let p = end(el).expect("drawing element");
                if pending_move {
                    out.push(PathEl::MoveTo(p));
                    pending_move = false;
                } else {
                    out.push(*el);
                }
            }
        }
    }
    clean(out)
}

/// Drops subpaths with fewer than two points.
fn clean(els: Vec<PathEl>) -> Vec<PathEl> {
    let mut out = Vec::new();
    let mut sub: Vec<PathEl> = Vec::new();
    let flush = |sub: &mut Vec<PathEl>, out: &mut Vec<PathEl>| {
        let points = sub.iter().filter(|e| end(e).is_some()).count();
        if points >= 2 {
            out.append(sub);
        }
        sub.clear();
    };
    for el in els {
        if matches!(el, PathEl::MoveTo(_)) {
            flush(&mut sub, &mut out);
        }
        sub.push(el);
        if matches!(el, PathEl::ClosePath) {
            flush(&mut sub, &mut out);
        }
    }
    flush(&mut sub, &mut out);
    out
}

/// Subpath ranges: (start index of MoveTo, end index exclusive, closed).
fn subpaths(els: &[PathEl]) -> Vec<(usize, usize, bool)> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < els.len() {
        if !matches!(els[i], PathEl::MoveTo(_)) {
            i += 1;
            continue;
        }
        let s = i;
        i += 1;
        while i < els.len() && !matches!(els[i], PathEl::MoveTo(_) | PathEl::ClosePath) {
            i += 1;
        }
        let closed = i < els.len() && matches!(els[i], PathEl::ClosePath);
        if closed {
            i += 1;
        }
        out.push((s, i, closed));
    }
    out
}

/// Closes the open subpaths that contain a selected node (or all of them
/// when none is selected).
fn close_paths(els: &[PathEl], sel: &[usize]) -> Vec<PathEl> {
    let mut out = Vec::new();
    for (s, e, closed) in subpaths(els) {
        out.extend_from_slice(&els[s..e]);
        if !closed && (sel.is_empty() || sel.iter().any(|&i| (s..e).contains(&i))) {
            out.push(PathEl::ClosePath);
        }
    }
    out
}

/// Opens the path at node `n`: a closed subpath becomes open, starting and
/// ending there; an open one splits in two.
fn break_at(els: &[PathEl], n: usize) -> Vec<PathEl> {
    let mut out = Vec::new();
    for (s, e, closed) in subpaths(els) {
        if !(s..e).contains(&n) || matches!(els[n], PathEl::MoveTo(_)) && !closed {
            out.extend_from_slice(&els[s..e]);
            continue;
        }
        let p = end(&els[n]).expect("node");
        let body: Vec<PathEl> = els[s + 1..e]
            .iter()
            .copied()
            .filter(|e| !matches!(e, PathEl::ClosePath))
            .collect();
        let k = n - (s + 1); // index of the node within body (if not the MoveTo)
        if closed {
            let start = end(&els[s]).expect("move");
            let mut seq: Vec<PathEl> = Vec::new();
            if n == s {
                seq.push(PathEl::MoveTo(start));
                seq.extend(body.iter().copied());
                if !body.last().is_some_and(|l| l.end_point_eq(start)) {
                    seq.push(PathEl::LineTo(start));
                }
            } else {
                seq.push(PathEl::MoveTo(p));
                seq.extend(body[k + 1..].iter().copied());
                if !body.last().is_some_and(|l| l.end_point_eq(start)) {
                    seq.push(PathEl::LineTo(start));
                }
                seq.extend(body[..=k].iter().copied());
            }
            out.extend(seq);
        } else {
            out.push(els[s]);
            out.extend(body[..=k].iter().copied());
            out.push(PathEl::MoveTo(p));
            out.extend(body[k + 1..].iter().copied());
        }
    }
    clean(out)
}

/// Makes the segments ending at the selected nodes straight, or curved.
fn set_kind(els: &[PathEl], sel: &[usize], curve: bool) -> Vec<PathEl> {
    let st = starts(els);
    els.iter()
        .enumerate()
        .map(|(i, el)| {
            if !sel.contains(&i) {
                return *el;
            }
            let a = st[i].0;
            match (*el, curve) {
                (PathEl::QuadTo(_, p) | PathEl::CurveTo(_, _, p), false) => PathEl::LineTo(p),
                (PathEl::LineTo(p), true) => {
                    PathEl::CurveTo(a.lerp(p, 1.0 / 3.0), a.lerp(p, 2.0 / 3.0), p)
                }
                _ => *el,
            }
        })
        .collect()
}

fn path_of(app: &App) -> Option<(ShapeId, Vec<PathEl>)> {
    let id = app.canvas.nodes.shape?;
    let s = app.doc.shape(id)?;
    if s.image.is_some() {
        return None;
    }
    Some((id, s.path.elements().to_vec()))
}

fn store(app: &mut App, id: ShapeId, els: Vec<PathEl>) {
    let had_text = app.doc.shape(id).is_some_and(|s| s.text.is_some());
    app.doc.set_path(id, BezPath::from_vec(els));
    if had_text {
        app.info(tr("The text is now a path, so its points can be edited."));
    }
}

/// An action from the node bar or the keyboard.
pub fn act(app: &mut App, action: NodeAction) {
    let Some((id, els)) = path_of(app) else {
        return;
    };
    let sel = app.canvas.nodes.selected.clone();
    let new = match action {
        NodeAction::Delete if !sel.is_empty() => delete_nodes(&els, &sel),
        NodeAction::Close => close_paths(&els, &sel),
        NodeAction::Break => match sel.first() {
            Some(&n) => break_at(&els, n),
            None => return,
        },
        NodeAction::Straight => set_kind(&els, &sel, false),
        NodeAction::Curve => set_kind(&els, &sel, true),
        NodeAction::Delete => return,
    };
    app.checkpoint();
    app.canvas.nodes.selected.clear();
    if new.iter().filter(|e| end(e).is_some()).count() < 2 {
        app.doc.remove_shape(id);
        app.canvas.nodes.shape = None;
    } else {
        store(app, id, new);
    }
    app.touched();
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum NodeAction {
    Delete,
    Close,
    Break,
    Straight,
    Curve,
}

/// Pointer handling while the node tool is active.
pub fn pointer(
    app: &mut App,
    ui: &Ui,
    resp: &egui::Response,
    pick: impl Fn(&App, Point) -> Option<ShapeId>,
) {
    let r = resp.rect;
    let shift = ui.input(|i| i.modifiers.shift);
    let snap_off = snap::suspended(ui);
    let els = path_of(app).map(|(_, e)| e).unwrap_or_default();
    if app
        .canvas
        .nodes
        .shape
        .is_some_and(|id| app.doc.shape(id).is_none())
    {
        app.canvas.nodes = NodeState::default();
    }

    if let Some(h) = resp.hover_pos() {
        let on_grip = grip_at(app, r, &els, h).is_some();
        let w = app.view.to_world(r, h);
        let near_seg =
            nearest_segment(&els, w).is_some_and(|(_, _, d)| d * (app.view.zoom as f64) < 6.0);
        ui.ctx().set_cursor_icon(if on_grip {
            CursorIcon::Grab
        } else if near_seg {
            CursorIcon::Copy
        } else {
            CursorIcon::Default
        });
    }

    if resp.drag_started_by(PointerButton::Primary) {
        let origin = ui.input(|i| i.pointer.press_origin()).unwrap_or_default();
        let w = app.view.to_world(r, origin);
        match grip_at(app, r, &els, origin) {
            Some(g) => {
                if let Grip::Node(i) = g {
                    let st = &mut app.canvas.nodes;
                    if !st.selected.contains(&i) {
                        if !shift {
                            st.selected.clear();
                        }
                        st.selected.push(i);
                    }
                }
                app.checkpoint();
                app.canvas.nodes.drag = Some(NodeDrag::Grip {
                    grip: g,
                    start: grip_pos(&els, g).unwrap_or(w),
                    applied: kurbo::Vec2::ZERO,
                });
            }
            None => {
                app.canvas.nodes.drag = Some(NodeDrag::Marquee { start: w });
            }
        }
    }

    if resp.dragged_by(PointerButton::Primary) {
        if let (
            Some(pos),
            Some(NodeDrag::Grip {
                grip,
                start,
                applied,
            }),
        ) = (resp.interact_pointer_pos(), app.canvas.nodes.drag)
        {
            let w = app.view.to_world(r, pos);
            let origin = ui.input(|i| i.pointer.press_origin()).unwrap_or(pos);
            let target = start + (w - app.view.to_world(r, origin));
            let others: Vec<Point> = els
                .iter()
                .enumerate()
                .filter(|(i, _)| !matches!(grip, Grip::Node(n) if n == *i))
                .filter_map(|(_, e)| end(e))
                .collect();
            let exclude: Vec<ShapeId> = app.canvas.nodes.shape.into_iter().collect();
            let (target, hints) = snap::snap_point(app, target, &exclude, &others, snap_off);
            app.canvas.snap_hints = hints;
            let total = target - start;
            let step = total - applied;
            if let Some((id, mut e)) = path_of(app) {
                match grip {
                    Grip::Ctrl(..) => set_grip(&mut e, grip, target),
                    Grip::Node(_) => {
                        let sel = app.canvas.nodes.selected.clone();
                        for i in sel {
                            move_node(&mut e, i, step);
                        }
                    }
                }
                store(app, id, e);
                app.rev += 1;
            }
            app.canvas.nodes.drag = Some(NodeDrag::Grip {
                grip,
                start,
                applied: total,
            });
        }
    }

    if resp.drag_stopped() {
        if let Some(NodeDrag::Marquee { start }) = app.canvas.nodes.drag {
            if let Some(pos) = resp.interact_pointer_pos().or(resp.hover_pos()) {
                let end_w = app.view.to_world(r, pos);
                let rect = kurbo::Rect::from_points(start, end_w);
                let hits: Vec<usize> = els
                    .iter()
                    .enumerate()
                    .filter(|(_, e)| end(e).is_some_and(|p| rect.contains(p)))
                    .map(|(i, _)| i)
                    .collect();
                if !shift {
                    app.canvas.nodes.selected.clear();
                }
                app.canvas.nodes.selected.extend(hits);
            }
        } else {
            app.touched();
        }
        app.canvas.nodes.drag = None;
        app.canvas.snap_hints.clear();
    }

    if resp.double_clicked_by(PointerButton::Primary) {
        if let Some(pos) = resp.interact_pointer_pos() {
            let w = app.view.to_world(r, pos);
            if let Some((i, t, d)) = nearest_segment(&els, w) {
                if d * (app.view.zoom as f64) < 8.0 && grip_at(app, r, &els, pos).is_none() {
                    if let Some((id, mut e)) = path_of(app) {
                        app.checkpoint();
                        let n = insert_at(&mut e, i, t);
                        store(app, id, e);
                        app.canvas.nodes.selected = vec![n];
                        app.touched();
                    }
                }
            }
        }
    } else if resp.clicked_by(PointerButton::Primary) {
        if let Some(pos) = resp.interact_pointer_pos() {
            let w = app.view.to_world(r, pos);
            match grip_at(app, r, &els, pos) {
                Some(Grip::Node(i)) => {
                    let st = &mut app.canvas.nodes;
                    if shift {
                        if let Some(k) = st.selected.iter().position(|&s| s == i) {
                            st.selected.remove(k);
                        } else {
                            st.selected.push(i);
                        }
                    } else {
                        st.selected = vec![i];
                    }
                }
                Some(_) => {}
                None => {
                    let near = nearest_segment(&els, w)
                        .is_some_and(|(_, _, d)| d * (app.view.zoom as f64) < 6.0);
                    if !near {
                        let hit = pick(app, w)
                            .filter(|id| app.doc.shape(*id).is_some_and(|s| s.image.is_none()));
                        if hit != app.canvas.nodes.shape {
                            app.canvas.nodes = NodeState {
                                shape: hit,
                                ..Default::default()
                            };
                        } else {
                            app.canvas.nodes.selected.clear();
                        }
                        app.selection = hit.into_iter().collect();
                    }
                }
            }
        }
    }
}

/// Draws the edited shape's points and handles.
pub fn draw(app: &App, ui: &Ui, p: &Painter, r: Rect) {
    let Some((_, els)) = path_of(app) else {
        p.text(
            pos2(r.center().x, r.top() + 50.0),
            egui::Align2::CENTER_TOP,
            tr("Click a shape to edit its points"),
            egui::FontId::proportional(12.0),
            theme::muted(),
        );
        return;
    };
    let v = &app.view;
    let st = starts(&els);
    let sel = &app.canvas.nodes.selected;
    let acc = theme::accent();
    let hc = theme::selection();
    let few = els.len() <= 600;
    if few {
        for (i, el) in els.iter().enumerate() {
            for (k, c) in ctrls(el).into_iter().enumerate() {
                let a = ctrl_anchor(&els, &st, i, k);
                let (sa, sc) = (v.to_screen(r, a), v.to_screen(r, c));
                p.line_segment([sa, sc], Stroke::new(1.0, hc.gamma_multiply(0.7)));
                p.circle(sc, 3.5, theme::panel(), Stroke::new(1.2, hc));
            }
        }
    }
    for (i, el) in els.iter().enumerate() {
        let Some(pt) = end(el) else { continue };
        let s = v.to_screen(r, pt);
        let on = sel.contains(&i);
        let size = if on { 9.0 } else { 7.0 };
        let rect = Rect::from_center_size(s, vec2(size, size));
        let first = matches!(el, PathEl::MoveTo(_));
        if on && theme::glow_on() {
            theme::glow(p, s, 12.0, acc.gamma_multiply(0.5));
        }
        p.rect_filled(
            rect,
            if first { 4.5 } else { 1.0 },
            if on { acc } else { Color32::WHITE },
        );
        p.rect_stroke(
            rect,
            if first { 4.5 } else { 1.0 },
            Stroke::new(1.2, if on { acc } else { hc }),
            StrokeKind::Middle,
        );
    }
    // Marquee.
    if let Some(NodeDrag::Marquee { start }) = app.canvas.nodes.drag {
        if let Some(pos) = ui.input(|i| i.pointer.latest_pos()) {
            let rr = Rect::from_two_pos(v.to_screen(r, start), pos);
            p.rect_filled(rr, 0.0, hc.gamma_multiply(0.08));
            p.rect_stroke(rr, 0.0, Stroke::new(1.0, hc), StrokeKind::Middle);
        }
    }
}

/// The node bar over the canvas.
pub fn bar(app: &mut App, ui: &mut Ui, r: Rect) {
    if app.canvas.nodes.shape.is_none() {
        return;
    }
    let n = app.canvas.nodes.selected.len();
    let area = Rect::from_center_size(pos2(r.center().x, r.top() + 54.0), vec2(560.0, 34.0));
    let mut act_on = None;
    ui.scope_builder(
        egui::UiBuilder::new()
            .max_rect(area)
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
        |ui| {
            egui::Frame::new()
                .fill(theme::panel())
                .stroke(Stroke::new(1.0, theme::border_hi()))
                .corner_radius(theme::card_radius())
                .inner_margin(egui::Margin::symmetric(8, 4))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new(crate::i18n::tf("{} points selected", &[&n]))
                                .small()
                                .color(theme::muted()),
                        );
                        ui.separator();
                        for (a, label, enabled) in [
                            (NodeAction::Delete, tr("Delete"), n > 0),
                            (NodeAction::Straight, tr("Straight"), n > 0),
                            (NodeAction::Curve, tr("Curve"), n > 0),
                            (NodeAction::Break, tr("Break here"), n == 1),
                            (NodeAction::Close, tr("Close path"), true),
                        ] {
                            if ui.add_enabled(enabled, egui::Button::new(label)).clicked() {
                                act_on = Some(a);
                            }
                        }
                    });
                });
        },
    );
    if let Some(a) = act_on {
        act(app, a);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn square() -> Vec<PathEl> {
        vec![
            PathEl::MoveTo(Point::new(0.0, 0.0)),
            PathEl::LineTo(Point::new(10.0, 0.0)),
            PathEl::LineTo(Point::new(10.0, 10.0)),
            PathEl::LineTo(Point::new(0.0, 10.0)),
            PathEl::ClosePath,
        ]
    }

    fn points(els: &[PathEl]) -> Vec<Point> {
        els.iter().filter_map(end).collect()
    }

    #[test]
    fn delete_and_insert() {
        let d = delete_nodes(&square(), &[2]);
        assert_eq!(points(&d).len(), 3);
        assert!(matches!(d.last(), Some(PathEl::ClosePath)));
        // Deleting the start keeps the shape connected.
        let d = delete_nodes(&square(), &[0]);
        assert_eq!(
            points(&d),
            vec![
                Point::new(10.0, 0.0),
                Point::new(10.0, 10.0),
                Point::new(0.0, 10.0)
            ]
        );
        let mut e = square();
        let (i, t, _) = nearest_segment(&e, Point::new(5.0, -1.0)).unwrap();
        assert_eq!(i, 1);
        let n = insert_at(&mut e, i, t);
        assert_eq!(end(&e[n]), Some(Point::new(5.0, 0.0)));
        // The closing edge can take a point too.
        let mut e = square();
        let (i, t, _) = nearest_segment(&e, Point::new(-1.0, 5.0)).unwrap();
        insert_at(&mut e, i, t);
        assert_eq!(points(&e).len(), 5);
    }

    #[test]
    fn break_close_and_curves() {
        let b = break_at(&square(), 2);
        assert!(!b.iter().any(|e| matches!(e, PathEl::ClosePath)));
        assert_eq!(end(&b[0]), Some(Point::new(10.0, 10.0)));
        assert_eq!(points(&b).len(), 5, "opened ring repeats its start point");
        let c = close_paths(&b, &[]);
        assert!(matches!(c.last(), Some(PathEl::ClosePath)));
        let curved = set_kind(&square(), &[1], true);
        assert!(matches!(curved[1], PathEl::CurveTo(..)));
        let straight = set_kind(&curved, &[1], false);
        assert_eq!(straight, square());
        // Moving the start of a closed path moves its handles along.
        let mut e = curved.clone();
        move_node(&mut e, 0, kurbo::Vec2::new(1.0, 1.0));
        assert_eq!(end(&e[0]), Some(Point::new(1.0, 1.0)));
        if let PathEl::CurveTo(a, _, _) = e[1] {
            assert!((a - Point::new(10.0 / 3.0 + 1.0, 1.0)).hypot() < 1e-9);
        }
    }
}
