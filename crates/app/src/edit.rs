// SPDX-License-Identifier: AGPL-3.0-or-later
//! Arrange and shape commands: weld/subtract/intersect/exclude, offset,
//! align and distribute, grid and circular arrays, and image tracing.

use beamistry_core::geom::{self, BoolOp, Corners};
use beamistry_core::ShapeId;
use egui::{RichText, Ui};
use kurbo::{Affine, BezPath, Point, Rect, Shape as _};

use crate::app::App;
use crate::i18n::{tf, tr};
use crate::theme;

#[derive(Debug, Default)]
pub struct EditState {
    pub offset: Option<OffsetDialog>,
    pub array: Option<ArrayDialog>,
    pub trace: Option<TraceDialog>,
    pub nest: Option<NestDialog>,
}

// ---- booleans -------------------------------------------------------------

fn shapes_for_geometry(app: &App) -> Vec<ShapeId> {
    app.selection
        .iter()
        .copied()
        .filter(|id| app.doc.shape(*id).is_some_and(|s| s.image.is_none()))
        .collect()
}

/// Combines the selected shapes. Subtract cuts the others out of the
/// largest one.
pub fn boolean(app: &mut App, op: BoolOp) {
    let mut ids = shapes_for_geometry(app);
    if ids.len() < 2 {
        app.error(tr("Select two or more shapes (not images) first."));
        return;
    }
    let area = |id: &ShapeId| {
        app.doc
            .shape(*id)
            .map_or(0.0, |s| s.path.bounding_box().area())
    };
    if op == BoolOp::Subtract {
        let (k, _) = ids
            .iter()
            .enumerate()
            .max_by(|a, b| area(a.1).total_cmp(&area(b.1)))
            .expect("two or more");
        ids.swap(0, k);
    }
    let layer = app.doc.shape(ids[0]).map(|s| s.layer).expect("exists");
    let paths: Vec<BezPath> = ids
        .iter()
        .filter_map(|id| app.doc.shape(*id))
        .map(|s| s.path.clone())
        .collect();
    let refs: Vec<&BezPath> = paths.iter().collect();
    let result = geom::boolean(&refs, op);
    app.checkpoint();
    for id in &ids {
        app.doc.remove_shape(*id);
    }
    app.selection.clear();
    match result {
        Some(p) => {
            if let Ok(id) = app.doc.add_shape(layer, p) {
                app.selection = vec![id];
            }
            app.info(tf("{} done.", &[&tr(op.label())]));
        }
        None => app.info(tr("Nothing was left: the shapes don't overlap that way.")),
    }
    app.touched();
}

// ---- offset ---------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct OffsetDialog {
    pub distance: f64,
    pub outward: bool,
    pub corners: Corners,
    pub keep: bool,
}

impl Default for OffsetDialog {
    fn default() -> Self {
        Self {
            distance: 2.0,
            outward: true,
            corners: Corners::Round,
            keep: true,
        }
    }
}

fn apply_offset(app: &mut App, d: &OffsetDialog) {
    let ids = shapes_for_geometry(app);
    if ids.is_empty() {
        app.error(tr("Select one or more shapes (not images) first."));
        return;
    }
    let dist = if d.outward { d.distance } else { -d.distance };
    let mut made = Vec::new();
    let mut lost = 0;
    let jobs: Vec<(beamistry_core::LayerId, BezPath)> = ids
        .iter()
        .filter_map(|id| app.doc.shape(*id))
        .map(|s| (s.layer, s.path.clone()))
        .collect();
    app.checkpoint();
    for (layer, path) in jobs {
        match geom::offset(&path, dist, d.corners) {
            Some(p) => {
                if let Ok(id) = app.doc.add_shape(layer, p) {
                    made.push(id);
                }
            }
            None => lost += 1,
        }
    }
    if !d.keep {
        for id in &ids {
            app.doc.remove_shape(*id);
        }
    }
    app.selection = made;
    if lost > 0 {
        app.info(tf("{} shapes were too small to shrink that far.", &[&lost]));
    }
    app.touched();
}

// ---- align and distribute -------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Align {
    Left,
    CenterX,
    Right,
    Top,
    CenterY,
    Bottom,
}

impl Align {
    pub const ALL: [Align; 6] = [
        Align::Left,
        Align::CenterX,
        Align::Right,
        Align::Top,
        Align::CenterY,
        Align::Bottom,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Align::Left => "Align left",
            Align::CenterX => "Align centres horizontally",
            Align::Right => "Align right",
            Align::Top => "Align top",
            Align::CenterY => "Align centres vertically",
            Align::Bottom => "Align bottom",
        }
    }
}

/// Lines up the selected shapes with each other, or a single shape with
/// the bed.
pub fn align(app: &mut App, a: Align) {
    let ids = app.selection.clone();
    if ids.is_empty() {
        return;
    }
    let target = if ids.len() == 1 {
        let p = app.settings.profile();
        p.bed_rect()
    } else {
        match app.doc.bounds_of(&ids) {
            Some(b) => b,
            None => return,
        }
    };
    app.checkpoint();
    for id in ids {
        let Some(b) = app.doc.bounds_of(&[id]) else {
            continue;
        };
        let d = match a {
            Align::Left => (target.x0 - b.x0, 0.0),
            Align::CenterX => (target.center().x - b.center().x, 0.0),
            Align::Right => (target.x1 - b.x1, 0.0),
            Align::Top => (0.0, target.y1 - b.y1),
            Align::CenterY => (0.0, target.center().y - b.center().y),
            Align::Bottom => (0.0, target.y0 - b.y0),
        };
        app.doc.transform(&[id], Affine::translate(d));
    }
    app.touched();
}

/// Spaces the selected shapes so the gaps between them are equal.
pub fn distribute(app: &mut App, horizontal: bool) {
    let mut items: Vec<(ShapeId, Rect)> = app
        .selection
        .iter()
        .filter_map(|&id| Some((id, app.doc.bounds_of(&[id])?)))
        .collect();
    if items.len() < 3 {
        app.error(tr("Select three or more shapes to distribute."));
        return;
    }
    let key = |r: &Rect| if horizontal { r.x0 } else { r.y0 };
    items.sort_by(|a, b| key(&a.1).total_cmp(&key(&b.1)));
    let size = |r: &Rect| if horizontal { r.width() } else { r.height() };
    let first = items[0].1;
    let last = items[items.len() - 1].1;
    let span = if horizontal {
        last.x1 - first.x0
    } else {
        last.y1 - first.y0
    };
    let total: f64 = items.iter().map(|(_, r)| size(r)).sum();
    let gap = (span - total) / (items.len() - 1) as f64;
    app.checkpoint();
    let mut at = if horizontal { first.x0 } else { first.y0 };
    for (id, r) in items {
        let d = at - key(&r);
        app.doc.transform(
            &[id],
            Affine::translate(if horizontal { (d, 0.0) } else { (0.0, d) }),
        );
        at += size(&r) + gap;
    }
    app.touched();
}

// ---- arrays ---------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct ArrayDialog {
    pub circular: bool,
    pub cols: u32,
    pub rows: u32,
    /// Gap between copies, mm.
    pub gap_x: f64,
    pub gap_y: f64,
    pub count: u32,
    pub radius: f64,
    /// Degrees covered; 360 spreads copies all the way round.
    pub span: f64,
    pub rotate: bool,
    /// The gaps are distances between the copies' starts (pitch), not
    /// the space between them.
    pub pitch: bool,
}

impl Default for ArrayDialog {
    fn default() -> Self {
        Self {
            circular: false,
            cols: 3,
            rows: 2,
            gap_x: 5.0,
            gap_y: 5.0,
            count: 8,
            radius: 40.0,
            span: 360.0,
            rotate: true,
            pitch: false,
        }
    }
}

/// From one copy to the next, across and down.
fn steps(d: &ArrayDialog, b: Rect) -> (f64, f64) {
    if d.pitch {
        (d.gap_x, d.gap_y)
    } else {
        (b.width() + d.gap_x, b.height() + d.gap_y)
    }
}

/// How many columns and rows fit in `area`, going right and down from the
/// selection `b`.
fn fit_counts(d: &ArrayDialog, b: Rect, area: Rect) -> (u32, u32) {
    let (px, py) = steps(d, b);
    let n = |room: f64, size: f64, step: f64| -> u32 {
        if step <= 1e-6 || room < size - 1e-6 {
            return 1;
        }
        (((room - size) / step).floor() as i64 + 1).clamp(1, 200) as u32
    };
    (
        n(area.x1 - b.x0, b.width(), px),
        n(b.y1 - area.y0, b.height(), py),
    )
}

fn apply_array(app: &mut App, d: &ArrayDialog) {
    let ids = app.selection.clone();
    let Some(b) = app.doc.bounds_of(&ids) else {
        return;
    };
    app.checkpoint();
    let mut all = ids.clone();
    if !d.circular {
        let (px, py) = steps(d, b);
        for r in 0..d.rows.max(1) {
            for c in 0..d.cols.max(1) {
                if r == 0 && c == 0 {
                    continue;
                }
                // Rows go down from the original, like reading a page.
                all.extend(app.doc.duplicate(&ids, c as f64 * px, -(r as f64) * py));
            }
        }
    } else {
        let n = d.count.max(2);
        let centre = b.center() - kurbo::Vec2::new(0.0, d.radius);
        let full = (d.span - 360.0).abs() < 1e-6;
        let step = if full {
            d.span / n as f64
        } else {
            d.span / (n - 1) as f64
        };
        for k in 1..n {
            // Clockwise, starting at the top.
            let a = -(step * k as f64).to_radians();
            let copies = app.doc.duplicate(&ids, 0.0, 0.0);
            let around = Affine::translate(centre.to_vec2())
                * Affine::rotate(a)
                * Affine::translate(-centre.to_vec2());
            let t = if d.rotate {
                around
            } else {
                let moved = around * b.center();
                Affine::translate(moved - b.center())
            };
            app.doc.transform(&copies, t);
            all.extend(copies);
        }
    }
    app.selection = all;
    app.touched();
}

// ---- nesting ----------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct NestDialog {
    pub gap: f64,
    /// Kept clear along the edges of the bed or material, mm.
    pub margin: f64,
    pub rotate: bool,
    /// Into the marked material area rather than the whole bed.
    pub material: bool,
    /// How many of each part in all (1: just the parts there are).
    pub copies: u32,
    /// As many copies as fit.
    pub fill: bool,
}

impl Default for NestDialog {
    fn default() -> Self {
        Self {
            gap: 3.0,
            margin: 3.0,
            rotate: true,
            material: true,
            copies: 1,
            fill: false,
        }
    }
}

/// Parts to place: shapes grouped together, and shapes inside another
/// part's box (holes, engraving), each move as one. Largest first.
fn nest_units(app: &App, ids: &[ShapeId]) -> Vec<(Rect, Vec<ShapeId>)> {
    let mut seen = std::collections::HashSet::new();
    let mut units: Vec<(Rect, Vec<ShapeId>)> = Vec::new();
    for &id in ids {
        if seen.contains(&id) {
            continue;
        }
        let members = app.doc.with_groups(&[id]);
        seen.extend(members.iter().copied());
        if let Some(r) = app.doc.bounds_of(&members) {
            units.push((r, members));
        }
    }
    units.sort_by(|a, b| b.0.area().total_cmp(&a.0.area()));
    let mut out: Vec<(Rect, Vec<ShapeId>)> = Vec::new();
    for (r, members) in units {
        let inside = |g: &Rect| {
            g.x0 <= r.x0 + 1e-6 && g.y0 <= r.y0 + 1e-6 && g.x1 >= r.x1 - 1e-6 && g.y1 >= r.y1 - 1e-6
        };
        match out.iter_mut().find(|(g, _)| inside(g)) {
            Some((_, m)) => m.extend(members),
            None => out.push((r, members)),
        }
    }
    out
}

fn apply_nest(app: &mut App, d: &NestDialog) {
    let ids = if app.selection.is_empty() {
        app.doc.shape_ids()
    } else {
        app.doc.with_groups(&app.selection)
    };
    let base = nest_units(app, &ids);
    if base.is_empty() {
        return;
    }
    let prof = app.settings.profile();
    let bed = prof.bed_rect();
    let area = match (d.material, app.material_rect()) {
        (true, Some(m)) => m,
        _ => bed,
    }
    .inset(-d.margin.max(0.0));
    if area.width() <= 0.0 || area.height() <= 0.0 {
        app.error(tr("The margin leaves no room."));
        return;
    }
    app.checkpoint();
    // Copies to try: a set number of each part, or enough to fill the area.
    let extra = if d.fill {
        let one_set: f64 = base
            .iter()
            .map(|(r, _)| (r.width() + d.gap) * (r.height() + d.gap))
            .sum();
        let sets = (area.area() / one_set.max(1e-6)).ceil() as usize + 1;
        (sets * base.len()).saturating_sub(base.len()).min(600)
    } else {
        (d.copies.max(1) as usize - 1) * base.len()
    };
    let mut groups: Vec<(Rect, Vec<ShapeId>, bool)> =
        base.iter().map(|(r, m)| (*r, m.clone(), false)).collect();
    for k in 0..extra {
        let (r, members) = &base[k % base.len()];
        let copy = app.doc.duplicate(members, 0.0, 0.0);
        groups.push((*r, copy, true));
    }
    let boxes: Vec<Rect> = groups.iter().map(|(r, _, _)| *r).collect();
    let places = beamistry_core::make::nest(&boxes, area, d.gap, d.rotate);
    let mut left = 0;
    let mut placed = 0;
    let mut selection = Vec::new();
    for ((r, members, is_copy), place) in groups.iter().zip(places) {
        let Some(p) = place else {
            if *is_copy {
                for id in members {
                    app.doc.remove_shape(*id);
                }
            } else {
                left += 1;
            }
            continue;
        };
        let mut t = Affine::translate(p.offset);
        if p.turned {
            let c = Point::new(r.x0, r.y0).to_vec2();
            t = t
                * Affine::translate(c)
                * Affine::rotate(std::f64::consts::FRAC_PI_2)
                * Affine::translate(-c);
        }
        app.doc.transform(members, t);
        placed += 1;
        selection.extend(members.iter().copied());
    }
    app.selection = selection;
    app.touched();
    if left > 0 {
        app.error(tf(
            "{} parts didn't fit and stayed where they were.",
            &[&left],
        ));
    } else {
        app.info(tf("{} parts placed.", &[&placed]));
    }
}

// ---- image tracing ------------------------------------------------------

#[derive(Debug, Clone)]
pub struct TraceDialog {
    pub shape: ShapeId,
    /// Pixels darker than this are traced (0–255).
    pub threshold: u8,
    pub invert: bool,
    /// How much detail to drop, pixels.
    pub smooth: f64,
    /// Smooth curves instead of straight lines.
    pub curves: bool,
    /// Ignore specks smaller than this many pixels.
    pub speckle: f64,
    pub preview: Option<(u64, BezPath)>,
}

impl TraceDialog {
    pub fn new(shape: ShapeId) -> Self {
        Self {
            shape,
            threshold: 128,
            invert: false,
            smooth: 1.0,
            curves: true,
            speckle: 6.0,
            preview: None,
        }
    }
    fn key(&self) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        (
            self.threshold,
            self.invert,
            self.smooth.to_bits(),
            self.curves,
            self.speckle.to_bits(),
        )
            .hash(&mut h);
        h.finish()
    }
}

/// Traces the dark (or light) areas of an image into outlines, in mm.
pub fn trace(img: &beamistry_core::image::ImageData, rect: Rect, d: &TraceDialog) -> BezPath {
    use beamistry_pcb::raster::Mask;
    let (w, h) = (img.width as usize, img.height as usize);
    // Work on at most ~1600 px on the long side.
    let step = ((w.max(h) as f64) / 1600.0).ceil().max(1.0) as usize;
    let (mw, mh) = (w.div_ceil(step), h.div_ceil(step));
    let mut m = Mask::new(Rect::new(0.0, 0.0, mw as f64, mh as f64), 1.0);
    for y in 0..mh {
        for x in 0..mw {
            let v = img.gray[(y * step).min(h - 1) * w + (x * step).min(w - 1)];
            let on = (v < d.threshold) != d.invert;
            // Mask row 0 is the bottom; image row 0 is the top.
            m.data[(mh - 1 - y) * mw + x] = on;
        }
    }
    let to_mm = Affine::translate((rect.x0, rect.y0))
        * Affine::scale_non_uniform(rect.width() / mw as f64, rect.height() / mh as f64);
    let mut out = BezPath::new();
    for c in m.contours() {
        let f = geom::flatten(&c, 0.1);
        for ring in f.closed {
            if geom::signed_area(&ring).abs() < d.speckle {
                continue;
            }
            let mut pts = ring.clone();
            pts.push(ring[0]);
            let mut s = geom::simplify(&pts, d.smooth.max(0.3));
            s.pop();
            if s.len() < 3 {
                continue;
            }
            let s: Vec<Point> = s.into_iter().map(|p| to_mm * p).collect();
            if d.curves {
                smooth_ring(&mut out, &s);
            } else {
                out.move_to(s[0]);
                for p in &s[1..] {
                    out.line_to(*p);
                }
                out.close_path();
            }
        }
    }
    out
}

/// A closed ring as smooth curves through its points, keeping sharp corners.
fn smooth_ring(out: &mut BezPath, s: &[Point]) {
    let n = s.len();
    let at = |i: isize| s[i.rem_euclid(n as isize) as usize];
    let corner = |i: isize| {
        let (a, b, c) = (at(i - 1), at(i), at(i + 1));
        let (u, v) = ((b - a).normalize(), (c - b).normalize());
        u.dot(v) < 0.5 // turns more than 60°
    };
    let tangent = |i: isize| {
        if corner(i) {
            kurbo::Vec2::ZERO
        } else {
            (at(i + 1) - at(i - 1)) / 6.0
        }
    };
    out.move_to(s[0]);
    for i in 0..n as isize {
        let (p0, p1) = (at(i), at(i + 1));
        out.curve_to(p0 + tangent(i), p1 - tangent(i + 1), p1);
    }
    out.close_path();
}

// ---- windows ----------------------------------------------------------------

fn num(ui: &mut Ui, label: &str, v: &mut f64, range: std::ops::RangeInclusive<f64>, suffix: &str) {
    ui.horizontal_wrapped(|ui| {
        let l = ui.label(label);
        ui.add(crate::calc::drag(v).range(range).speed(0.1).suffix(suffix))
            .labelled_by(l.id);
    });
}

fn count(ui: &mut Ui, label: &str, v: &mut u32, range: std::ops::RangeInclusive<u32>) {
    ui.horizontal_wrapped(|ui| {
        let l = ui.label(label);
        ui.add(crate::calc::drag(v).range(range)).labelled_by(l.id);
    });
}

pub fn windows(app: &mut App, ctx: &egui::Context) {
    offset_window(app, ctx);
    nest_window(app, ctx);
    array_window(app, ctx);
    trace_window(app, ctx);
}

fn offset_window(app: &mut App, ctx: &egui::Context) {
    let Some(mut d) = app.edit.offset.take() else {
        return;
    };
    let mut open = true;
    let mut apply = false;
    crate::theme::dialog(ctx, tr("Offset"))
        .open(&mut open)
        .pivot(egui::Align2::CENTER_CENTER)
        .default_pos(ctx.content_rect().center())
        .resizable(false)
        .collapsible(false)
        .show(ctx, |ui| crate::theme::fit_body(ui, |ui| {
            ui.label(RichText::new(tr("Draws a new outline at a set distance from the selected shapes. Holes move the other way.")).small().color(theme::muted()));
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                ui.selectable_value(&mut d.outward, true, tr("Outward"));
                ui.selectable_value(&mut d.outward, false, tr("Inward"));
            });
            num(ui, tr("Distance"), &mut d.distance, 0.01..=500.0, " mm");
            ui.horizontal_wrapped(|ui| {
                ui.label(tr("Corners"));
                ui.selectable_value(&mut d.corners, Corners::Round, tr("Round"));
                ui.selectable_value(&mut d.corners, Corners::Sharp, tr("Sharp"));
                ui.selectable_value(&mut d.corners, Corners::Bevel, tr("Cut off"));
            });
            ui.checkbox(&mut d.keep, tr("Keep the original shapes"));
            ui.add_space(6.0);
            apply = ui.add(theme::primary_button(tr("Offset"))).clicked();
        }));
    if apply {
        apply_offset(app, &d);
        return;
    }
    if open {
        app.edit.offset = Some(d);
    }
}

fn nest_window(app: &mut App, ctx: &egui::Context) {
    let Some(mut d) = app.edit.nest.take() else {
        return;
    };
    let mut open = true;
    let mut apply = false;
    let has_area = app.material_rect().is_some();
    crate::theme::dialog(ctx, tr("Arrange on material"))
        .open(&mut open)
        .pivot(egui::Align2::CENTER_CENTER)
        .default_pos(ctx.content_rect().center())
        .resizable(false)
        .collapsible(false)
        .show(ctx, |ui| crate::theme::fit_body(ui, |ui| {
            ui.label(RichText::new(tr("Packs the selected parts (or all of them) close together to save material, and makes copies if you ask. Grouped shapes, holes and engraving inside a part move with it.")).small().color(theme::muted()));
            ui.add_space(6.0);
            num(ui, tr("Gap between parts"), &mut d.gap, 0.0..=50.0, " mm");
            num(ui, tr("Margin from the edge"), &mut d.margin, 0.0..=100.0, " mm");
            ui.checkbox(&mut d.rotate, tr("Parts may turn 90°"));
            ui.horizontal_wrapped(|ui| {
                ui.selectable_value(&mut d.fill, false, tr("Copies of each part"));
                ui.selectable_value(&mut d.fill, true, tr("As many as fit"));
            });
            if !d.fill {
                count(ui, tr("How many of each"), &mut d.copies, 1..=500);
            }
            ui.add_enabled(has_area, egui::Checkbox::new(&mut d.material, tr("Into the marked material area")))
                .on_disabled_hover_text(tr("Mark the material in Prepare (right-click the canvas) to nest into it"));
            ui.add_space(6.0);
            apply = ui.add(theme::primary_button(tr("Arrange"))).clicked();
        }));
    if apply {
        apply_nest(app, &d);
        return;
    }
    if open {
        app.edit.nest = Some(d);
    }
}

fn array_window(app: &mut App, ctx: &egui::Context) {
    let Some(mut d) = app.edit.array.take() else {
        return;
    };
    let mut open = true;
    let mut apply = false;
    crate::theme::dialog(ctx, tr("Matrix of copies"))
        .open(&mut open)
        .pivot(egui::Align2::CENTER_CENTER)
        .default_pos(ctx.content_rect().center())
        .resizable(false)
        .collapsible(false)
        .show(ctx, |ui| {
            crate::theme::fit_body(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.selectable_value(&mut d.circular, false, tr("Grid"));
                    ui.selectable_value(&mut d.circular, true, tr("Circle"));
                });
                ui.add_space(4.0);
                if !d.circular {
                    count(ui, tr("Columns"), &mut d.cols, 1..=200);
                    count(ui, tr("Rows"), &mut d.rows, 1..=200);
                    ui.horizontal_wrapped(|ui| {
                        ui.selectable_value(&mut d.pitch, false, tr("Space between parts"));
                        ui.selectable_value(&mut d.pitch, true, tr("Distance from part to part"));
                    });
                    num(ui, tr("Across"), &mut d.gap_x, -500.0..=2000.0, " mm");
                    num(ui, tr("Down"), &mut d.gap_y, -500.0..=2000.0, " mm");
                    let sel = app.doc.bounds_of(&app.selection);
                    let area = app
                        .material_rect()
                        .unwrap_or_else(|| app.settings.profile().bed_rect());
                    if let Some(b) = sel {
                        let (px, py) = steps(&d, b);
                        let w = b.width() + px * f64::from(d.cols.max(1) - 1);
                        let h = b.height() + py * f64::from(d.rows.max(1) - 1);
                        ui.label(
                            RichText::new(tf(
                                "{} copies in all, {} × {} mm",
                                &[&(d.cols.max(1) * d.rows.max(1)), &format!("{w:.1}"), &format!("{h:.1}")],
                            ))
                            .small()
                            .color(theme::muted()),
                        );
                        let fits = b.x0 + w <= area.x1 + 1e-6 && b.y1 - h >= area.y0 - 1e-6;
                        if !fits {
                            ui.label(
                                RichText::new(if app.material_rect().is_some() {
                                    tr("Runs off the marked material.")
                                } else {
                                    tr("Runs off the bed.")
                                })
                                .small()
                                .color(theme::warn()),
                            );
                        }
                        if ui
                            .button(tr("As many as fit"))
                            .on_hover_text(tr("Columns and rows that fit on the material (or the bed), from the selection to the right and down"))
                            .clicked()
                        {
                            (d.cols, d.rows) = fit_counts(&d, b, area);
                        }
                    }
                } else {
                    count(ui, tr("Copies"), &mut d.count, 2..=360);
                    num(ui, tr("Radius"), &mut d.radius, 0.0..=2000.0, " mm");
                    num(ui, tr("Spread over"), &mut d.span, 1.0..=360.0, "°");
                    ui.checkbox(&mut d.rotate, tr("Turn each copy to face the centre"));
                    ui.label(
                        RichText::new(tr(
                            "The circle's centre is below the selection, by the radius.",
                        ))
                        .small()
                        .color(theme::muted()),
                    );
                }
                ui.add_space(6.0);
                apply = ui
                    .add_enabled(
                        !app.selection.is_empty(),
                        theme::primary_button(tr("Make copies")),
                    )
                    .clicked();
            })
        });
    if apply {
        apply_array(app, &d);
        return;
    }
    if open {
        app.edit.array = Some(d);
    }
}

fn trace_window(app: &mut App, ctx: &egui::Context) {
    let Some(mut d) = app.edit.trace.take() else {
        return;
    };
    let Some((img, rect)) = app
        .doc
        .shape(d.shape)
        .and_then(|s| Some((s.image.clone()?, s.image_rect()?)))
    else {
        return;
    };
    let mut open = true;
    let mut apply = false;
    crate::theme::dialog(ctx, tr("Trace image"))
        .open(&mut open)
        .pivot(egui::Align2::CENTER_CENTER)
        .default_pos(ctx.content_rect().center())
        .resizable(false)
        .collapsible(false)
        .show(ctx, |ui| {
            crate::theme::fit_body(ui, |ui| {
                ui.label(
                RichText::new(tr(
                    "Turns the dark parts of the picture into outlines you can cut, score or fill.",
                ))
                .small()
                .color(theme::muted()),
            );
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    let l = ui.label(tr("Threshold"));
                    ui.add(egui::Slider::new(&mut d.threshold, 1..=254))
                        .labelled_by(l.id);
                });
                ui.checkbox(&mut d.invert, tr("Trace the light parts instead"));
                ui.horizontal_wrapped(|ui| {
                    let l = ui.label(tr("Simplify"));
                    ui.add(egui::Slider::new(&mut d.smooth, 0.3..=6.0).step_by(0.1))
                        .labelled_by(l.id);
                });
                ui.horizontal_wrapped(|ui| {
                    let l = ui.label(tr("Ignore specks under"));
                    ui.add(
                        crate::calc::drag(&mut d.speckle)
                            .range(0.0..=5000.0)
                            .suffix(" px²"),
                    )
                    .labelled_by(l.id);
                });
                ui.checkbox(&mut d.curves, tr("Smooth curves"));
                let key = d.key();
                if d.preview.as_ref().is_none_or(|(k, _)| *k != key) {
                    d.preview = Some((key, trace(&img, rect, &d)));
                }
                let n = d
                    .preview
                    .as_ref()
                    .map_or(0, |(_, p)| geom::flatten(p, 0.5).closed.len());
                ui.label(
                    RichText::new(tf("{} outlines", &[&n]))
                        .small()
                        .color(theme::muted()),
                );
                ui.add_space(6.0);
                apply = ui
                    .add_enabled(n > 0, theme::primary_button(tr("Add outlines")))
                    .clicked();
            })
        });
    if apply {
        if let Some((_, p)) = d.preview.take() {
            app.checkpoint();
            let layer = app.doc.layer_for_color(app.current_color);
            if let Ok(id) = app.doc.add_shape(layer, p) {
                app.selection = vec![id];
            }
            app.touched();
            app.info(tr("Outlines added on the current colour's layer. The picture is still there; delete it if you don't need it."));
        }
        return;
    }
    if open {
        app.edit.trace = Some(d);
    }
}

/// The traced outline while the trace window is open, for the canvas.
pub fn trace_preview(app: &App) -> Option<&BezPath> {
    app.edit.trace.as_ref()?.preview.as_ref().map(|(_, p)| p)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn traces_a_dark_square() {
        let (w, h) = (40u32, 20u32);
        let mut g = vec![255u8; (w * h) as usize];
        for y in 5..15 {
            for x in 10..30 {
                g[(y * w + x) as usize] = 0;
            }
        }
        let img = beamistry_core::image::ImageData::new(w, h, g);
        let rect = Rect::new(0.0, 0.0, 40.0, 20.0);
        let d = TraceDialog {
            curves: false,
            ..TraceDialog::new(ShapeId::default())
        };
        let p = trace(&img, rect, &d);
        let f = geom::flatten(&p, 0.01);
        assert_eq!(f.closed.len(), 1);
        let a = geom::signed_area(&f.closed[0]).abs();
        assert!((a - 200.0).abs() < 1.0, "{a}");
        let b = p.bounding_box();
        // Image row 5 from the top is y = 15 from the bottom.
        assert!(
            (b.y1 - 15.0).abs() < 1e-6 && (b.x0 - 10.0).abs() < 1e-6,
            "{b:?}"
        );
    }
}

#[cfg(test)]
mod matrix_tests {
    use super::{fit_counts, ArrayDialog};
    use kurbo::Rect;

    #[test]
    fn as_many_as_fit() {
        let d = ArrayDialog::default(); // 5 mm gaps
                                        // A 20 × 10 part at the bed's back-left corner of a 100 × 100 bed.
        let b = Rect::new(0.0, 90.0, 20.0, 100.0);
        let area = Rect::new(0.0, 0.0, 100.0, 100.0);
        // Across: 20 + 25k ≤ 100 → 4; down: 10 + 15k ≤ 100 → 7.
        assert_eq!(fit_counts(&d, b, area), (4, 7));
        let pitch = ArrayDialog {
            pitch: true,
            gap_x: 50.0,
            gap_y: 50.0,
            ..Default::default()
        };
        assert_eq!(fit_counts(&pitch, b, area), (2, 2));
    }
}
