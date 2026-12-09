// SPDX-License-Identifier: AGPL-3.0-or-later
//! Folding boxes cut from one piece of card or cardboard: the flat layout
//! (a "dieline") with the outline to cut and the lines to fold.
//!
//! Styles: a shipping box with flaps top and bottom (or an open top), a
//! tuck-end box like most retail packaging, a one-piece mailer that locks
//! without glue, a tray (with an optional matching lid), and a plain
//! sleeve. Sizes are inside sizes; each panel is made one board thickness
//! bigger so the folded box ends up that size inside.
//!
//! Units are mm, Y up, the lower-left corner at 0,0 (like the other Make
//! generators).

use kurbo::{Affine, BezPath, Point, Rect, RoundedRect, RoundedRectRadii, Shape as _};
use serde::{Deserialize, Serialize};

use crate::geom::{self, BoolOp};
use crate::make::{Parts, Role};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum CartonStyle {
    /// Four sides glued into a tube, flaps that close top and bottom.
    #[default]
    Shipping,
    /// Tuck-in lids top and bottom, dust flaps on the sides.
    TuckEnd,
    /// One piece, no glue: base, double side walls that lock with tabs,
    /// a hinged lid that tucks in at the front.
    Mailer,
    /// An open tray with corner tabs; a matching lid if asked.
    Tray,
    /// Four sides glued into a tube, open at both ends.
    Sleeve,
}

impl CartonStyle {
    pub const ALL: [Self; 5] = [
        Self::Shipping,
        Self::TuckEnd,
        Self::Mailer,
        Self::Tray,
        Self::Sleeve,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Shipping => "Shipping box (flaps)",
            Self::TuckEnd => "Tuck-end box",
            Self::Mailer => "Mailer box (no glue)",
            Self::Tray => "Tray",
            Self::Sleeve => "Sleeve",
        }
    }

    pub fn help(self) -> &'static str {
        match self {
            Self::Shipping => "Four sides glued with the side flap; the flaps close the top and bottom, taped shut. Untick the top flaps for an open box.",
            Self::TuckEnd => "Like most retail packaging: glued once at the side, the lids tuck in top and bottom with dust flaps behind them.",
            Self::Mailer => "No glue or tape: the side walls fold over twice and lock with tabs into the base; the lid tucks in at the front.",
            Self::Tray => "An open tray: the corner tabs are glued inside the short walls. Add a matching lid that slides over it.",
            Self::Sleeve => "A tube open at both ends, glued with the side flap: a band around another box, a slip cover.",
        }
    }

    /// Whether the style has a glue flap.
    pub fn glued_side(self) -> bool {
        matches!(self, Self::Shipping | Self::TuckEnd | Self::Sleeve)
    }
}

/// How fold lines are made.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum FoldStyle {
    /// A line at low power (the material's Score settings): best for card
    /// and folding boxboard.
    #[default]
    Score,
    /// Short cuts with gaps: folds easily in thick corrugated board.
    Perforated,
}

/// Where the lids sit on a tuck-end box.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum TuckKind {
    /// Top lid at the back, bottom lid at the front (the usual one).
    #[default]
    Reverse,
    /// Both lids on the back panel.
    Straight,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CartonParams {
    pub style: CartonStyle,
    /// Inside sizes, mm.
    pub length: f64,
    pub width: f64,
    pub height: f64,
    /// Board thickness, mm.
    pub board: f64,
    /// Width of the glued side flap, mm.
    pub glue_flap: f64,
    /// How far the tuck flap goes in, mm.
    pub tuck: f64,
    pub tuck_kind: TuckKind,
    /// Shipping box: flaps on top (off = open top).
    pub top_flaps: bool,
    /// Tuck-end box: a finger notch in the front to open it.
    pub thumb_notch: bool,
    /// Tuck-end box and sleeve: a window in the front panel.
    pub window: bool,
    /// Window border, mm.
    pub window_margin: f64,
    /// Tray: also make a lid that fits over it.
    pub lid: bool,
    /// Tray lid height, mm.
    pub lid_height: f64,
    pub fold: FoldStyle,
    /// Perforated folds: cut and gap lengths, mm.
    pub perf_cut: f64,
    pub perf_gap: f64,
}

impl Default for CartonParams {
    fn default() -> Self {
        Self {
            style: CartonStyle::Shipping,
            length: 120.0,
            width: 80.0,
            height: 60.0,
            board: 0.5,
            glue_flap: 15.0,
            tuck: 18.0,
            tuck_kind: TuckKind::Reverse,
            top_flaps: true,
            thumb_notch: true,
            window: false,
            window_margin: 15.0,
            lid: false,
            lid_height: 25.0,
            fold: FoldStyle::Score,
            perf_cut: 4.0,
            perf_gap: 2.0,
        }
    }
}

/// Outlines and folds while building.
#[derive(Default)]
struct Sheet {
    pieces: Vec<BezPath>,
    holes: Vec<BezPath>,
    folds: Vec<(Point, Point)>,
}

impl Sheet {
    fn piece(&mut self, p: BezPath) {
        self.pieces.push(p);
    }
    fn rect(&mut self, x0: f64, y0: f64, x1: f64, y1: f64) {
        self.piece(Rect::new(x0, y0, x1, y1).to_path(0.01));
    }
    fn poly(&mut self, pts: &[(f64, f64)]) {
        self.piece(poly(pts));
    }
    fn fold(&mut self, a: (f64, f64), b: (f64, f64)) {
        self.folds
            .push((Point::new(a.0, a.1), Point::new(b.0, b.1)));
    }
    fn hfold(&mut self, y: f64, x0: f64, x1: f64) {
        self.fold((x0, y), (x1, y));
    }
    fn vfold(&mut self, x: f64, y0: f64, y1: f64) {
        self.fold((x, y0), (x, y1));
    }

    fn finish(self, p: &CartonParams) -> Parts {
        let refs: Vec<&BezPath> = self.pieces.iter().collect();
        let outline = geom::boolean(&refs, BoolOp::Union).unwrap_or_default();
        let mut parts: Parts = vec![(Role::Cut, outline)];
        for h in self.holes {
            parts.push((Role::Cut, h));
        }
        let mut score = BezPath::new();
        let mut perf = BezPath::new();
        for (a, b) in self.folds {
            if (b - a).hypot() < 0.5 {
                continue;
            }
            match p.fold {
                FoldStyle::Score => {
                    score.move_to(a);
                    score.line_to(b);
                }
                FoldStyle::Perforated => dashes(&mut perf, a, b, p.perf_cut, p.perf_gap),
            }
        }
        if !score.elements().is_empty() {
            parts.push((Role::Score, score));
        }
        if !perf.elements().is_empty() {
            parts.push((Role::Cut, perf));
        }
        parts
    }
}

fn poly(pts: &[(f64, f64)]) -> BezPath {
    let mut b = BezPath::new();
    for (i, &(x, y)) in pts.iter().enumerate() {
        if i == 0 {
            b.move_to((x, y));
        } else {
            b.line_to((x, y));
        }
    }
    b.close_path();
    b
}

/// A rectangle with its two top corners (Y up) rounded.
fn tab(x0: f64, y0: f64, x1: f64, y1: f64, r: f64) -> BezPath {
    let r = r.min((x1 - x0) / 2.0).min(y1 - y0).max(0.0);
    // kurbo's corners are named for Y down: our top is its bottom.
    RoundedRect::from_rect(
        Rect::new(x0, y0, x1, y1),
        RoundedRectRadii::new(0.0, 0.0, r, r),
    )
    .to_path(0.05)
}

/// Cuts along a fold with gaps, the pattern centred on the line.
fn dashes(out: &mut BezPath, a: Point, b: Point, cut: f64, gap: f64) {
    let len = (b - a).hypot();
    let (cut, gap) = (cut.max(0.5), gap.max(0.5));
    let n = ((len + gap) / (cut + gap)).floor().max(1.0);
    let used = n * cut + (n - 1.0) * gap;
    let start = ((len - used) / 2.0).max(0.0);
    let dir = (b - a) / len;
    for i in 0..n as usize {
        let s = start + i as f64 * (cut + gap);
        let e = (s + cut).min(len);
        out.move_to(a + dir * s);
        out.line_to(a + dir * e);
    }
}

/// The flat layout, ready to cut.
pub fn carton(p: &CartonParams) -> Parts {
    let b = p.board.clamp(0.0, 10.0);
    // Panels: inside size plus one board thickness.
    let l = p.length.max(5.0) + b;
    let w = p.width.max(5.0) + b;
    let h = p.height.max(2.0) + b;
    let mut sheets = vec![match p.style {
        CartonStyle::Shipping => shipping(p, l, w, h, b),
        CartonStyle::TuckEnd => tuck_end(p, l, w, h, b),
        CartonStyle::Mailer => mailer(l, w, h, b),
        CartonStyle::Tray => tray(l, w, h, b),
        CartonStyle::Sleeve => sleeve(p, l, w, h, b),
    }];
    let mut parts: Parts = sheets.remove(0).finish(p);
    if p.style == CartonStyle::Tray && p.lid {
        // A lid that slides over the tray: its inside is the tray's outside
        // plus a little play.
        let play = 1.0 + b;
        let lid = tray(
            l + 2.0 * b + play,
            w + 2.0 * b + play,
            p.lid_height.max(5.0) + b,
            b,
        )
        .finish(p);
        let right = bounds(&parts).map_or(0.0, |r| r.x1);
        let left = bounds(&lid).map_or(0.0, |r| r.x0);
        let shift = Affine::translate((right - left + 10.0, 0.0));
        for (role, mut path) in lid {
            path.apply_affine(shift);
            parts.push((role, path));
        }
    }
    to_origin(parts)
}

fn bounds(parts: &Parts) -> Option<Rect> {
    parts
        .iter()
        .filter(|(_, p)| !p.elements().is_empty())
        .map(|(_, p)| p.bounding_box())
        .reduce(|a, b| a.union(b))
}

fn to_origin(mut parts: Parts) -> Parts {
    if let Some(r) = bounds(&parts) {
        let t = Affine::translate((-r.x0, -r.y0));
        for (_, p) in &mut parts {
            p.apply_affine(t);
        }
    }
    parts
}

/// Panel edges along the tube: glue flap, then L, W, L, W.
fn columns(g: f64, l: f64, w: f64) -> [f64; 5] {
    [g, g + l, g + l + w, g + 2.0 * l + w, g + 2.0 * l + 2.0 * w]
}

/// The four panels and the glue flap; returns the panel edges.
fn tube(s: &mut Sheet, p: &CartonParams, l: f64, w: f64, h: f64) -> [f64; 5] {
    let g = p.glue_flap.clamp(5.0, 60.0);
    let xs = columns(g, l, w);
    s.rect(xs[0], 0.0, xs[4], h);
    // The glue flap narrows towards its free edge.
    let taper = g.min(h / 4.0);
    s.poly(&[(0.0, taper), (g + 0.5, 0.0), (g + 0.5, h), (0.0, h - taper)]);
    for &x in &xs[..4] {
        s.vfold(x, 0.0, h);
    }
    xs
}

fn sleeve(p: &CartonParams, l: f64, w: f64, h: f64, _b: f64) -> Sheet {
    let mut s = Sheet::default();
    let xs = tube(&mut s, p, l, w, h);
    window(&mut s, p, xs[0], xs[1], 0.0, h);
    s
}

fn shipping(p: &CartonParams, l: f64, w: f64, h: f64, b: f64) -> Sheet {
    let mut s = Sheet::default();
    let xs = tube(&mut s, p, l, w, h);
    // Flaps half the width, so the long ones meet in the middle.
    let fh = w / 2.0;
    let slot = (2.0 * b).max(2.0);
    for i in 0..4 {
        let x0 = xs[i] + if i > 0 { slot / 2.0 } else { 0.0 };
        let x1 = xs[i + 1] - if i < 3 { slot / 2.0 } else { 0.0 };
        s.rect(x0, -fh, x1, 0.5);
        s.hfold(0.0, x0, x1);
        if p.top_flaps {
            s.rect(x0, h - 0.5, x1, h + fh);
            s.hfold(h, x0, x1);
        }
    }
    s
}

fn tuck_end(p: &CartonParams, l: f64, w: f64, h: f64, b: f64) -> Sheet {
    let mut s = Sheet::default();
    let xs = tube(&mut s, p, l, w, h);
    let tk = p.tuck.clamp(5.0, w.max(5.0));
    let inset = b.max(1.0);
    let gap = b.max(1.0);
    // Dust flaps fold in under the lids: shorter than half the length.
    let dh = (l * 0.45).min(w).max(5.0);
    let (top_panel, bottom_panel) = match p.tuck_kind {
        TuckKind::Reverse => (2, 0),
        TuckKind::Straight => (2, 2),
    };
    for (top, panel) in [(true, top_panel), (false, bottom_panel)] {
        let (x0, x1) = (xs[panel], xs[panel + 1]);
        // Mirror the bottom end.
        let y = |v: f64| if top { h + v } else { -v };
        let base = if top { h } else { 0.0 };
        // Lid over the opening, then the tuck flap with rounded corners.
        s.rect(x0, y(-0.5).min(y(w)), x1, y(-0.5).max(y(w)));
        s.hfold(base, x0, x1);
        let mut t = tab(x0 + inset, 0.0, x1 - inset, tk + 0.5, tk * 0.6);
        let place = if top {
            Affine::translate((0.0, h + w - 0.5))
        } else {
            Affine::translate((0.0, -w + 0.5)) * Affine::FLIP_Y
        };
        t.apply_affine(place);
        s.piece(t);
        s.hfold(y(w), x0 + inset, x1 - inset);
        // Dust flaps on both side panels.
        for side in [1, 3] {
            let (d0, d1) = (xs[side] + gap / 2.0, xs[side + 1] - gap / 2.0);
            let taper = (dh * 0.35).min((d1 - d0) / 3.0);
            s.poly(&[
                (d0, y(-0.5)),
                (d1, y(-0.5)),
                (d1 - taper * 0.3, y(dh)),
                (d0 + taper, y(dh)),
            ]);
            s.hfold(base, d0, d1);
        }
    }
    // The free top edge of the front panel: a finger notch to open it.
    if p.thumb_notch {
        let free_top = 0; // the front panel never carries the top lid
        let (x0, x1) = (xs[free_top], xs[free_top + 1]);
        let r = ((x1 - x0) / 8.0).clamp(4.0, 12.0).min(h / 3.0);
        let c = Point::new((x0 + x1) / 2.0, h);
        let notch = kurbo::Circle::new(c, r).to_path(0.05);
        let body = std::mem::take(&mut s.pieces);
        let refs: Vec<&BezPath> = body.iter().collect();
        if let Some(u) = geom::boolean(&refs, BoolOp::Union) {
            s.pieces = vec![geom::boolean(&[&u, &notch], BoolOp::Subtract).unwrap_or(u)];
        } else {
            s.pieces = body;
        }
    }
    window(&mut s, p, xs[0], xs[1], 0.0, h);
    s
}

/// A window in the front panel, if asked and if it fits.
fn window(s: &mut Sheet, p: &CartonParams, x0: f64, x1: f64, y0: f64, y1: f64) {
    if !p.window {
        return;
    }
    let m = p.window_margin.max(3.0);
    let r = Rect::new(x0 + m, y0 + m, x1 - m, y1 - m);
    if r.width() > 5.0 && r.height() > 5.0 {
        s.holes.push(RoundedRect::from_rect(r, 3.0).to_path(0.05));
    }
}

/// Corner tabs on a wall end: they fold in against the next wall.
/// `dir` is -1 to the left of `x`, +1 to the right; the tab spans y0..y1.
fn ear(s: &mut Sheet, x: f64, dir: f64, y0: f64, y1: f64, reach: f64) {
    let taper = (reach * 0.3).min((y1 - y0) / 3.0);
    // Narrower at the free end, on the side away from the base.
    let (near, far) = if y0.abs() < y1.abs() {
        (y0, y1)
    } else {
        (y1, y0)
    };
    let far_in = if far > near { far - taper } else { far + taper };
    s.poly(&[
        (x - 0.5 * dir, near),
        (x + reach * dir, near),
        (x + reach * dir, far_in),
        (x - 0.5 * dir, far),
    ]);
    s.vfold(x, near.min(far), near.max(far));
}

fn tray(l: f64, w: f64, h: f64, b: f64) -> Sheet {
    let mut s = Sheet::default();
    let gap = b.max(1.0);
    s.rect(0.0, 0.0, l, w);
    // Long walls (front, back) and short walls (left, right).
    s.rect(0.0, -h, l, 0.5);
    s.rect(0.0, w - 0.5, l, w + h);
    s.rect(-h, 0.0, 0.5, w);
    s.rect(l - 0.5, 0.0, l + h, w);
    s.hfold(0.0, 0.0, l);
    s.hfold(w, 0.0, l);
    s.vfold(0.0, 0.0, w);
    s.vfold(l, 0.0, w);
    // Corner tabs on the long walls, glued inside the short ones.
    let reach = (h * 0.9).min(w * 0.45).max(3.0);
    for (y0, y1) in [(-gap, -h), (w + gap, w + h)] {
        ear(&mut s, 0.0, -1.0, y0, y1, reach);
        ear(&mut s, l, 1.0, y0, y1, reach);
    }
    s
}

fn mailer(l: f64, w: f64, h: f64, b: f64) -> Sheet {
    let mut s = Sheet::default();
    let gap = b.max(1.0);
    // Base, front wall, back wall, lid (a little bigger), front tuck.
    s.rect(0.0, 0.0, l, w);
    s.rect(0.0, -h, l, 0.5);
    s.rect(0.0, w - 0.5, l, w + h);
    let lid0 = w + h;
    let lid1 = lid0 + w + b;
    s.rect(0.0, lid0 - 0.5, l, lid1);
    let inset = 2.0 * b.max(0.5);
    let mut t = tab(inset, 0.0, l - inset, h - b + 0.5, (h * 0.5).min(15.0));
    t.apply_affine(Affine::translate((0.0, lid1 - 0.5)));
    s.piece(t);
    s.hfold(0.0, 0.0, l);
    s.hfold(w, 0.0, l);
    s.hfold(lid0, 0.0, l);
    s.hfold(lid1, inset, l - inset);
    // Side walls: an outer wall, then an inner one folded back down, with
    // tabs that lock into slots in the base.
    let tab_w = (w / 4.0).clamp(8.0, 25.0);
    let tab_d = 2.0 * b + 1.0;
    for (sign, edge) in [(-1.0, 0.0), (1.0, l)] {
        let outer = edge + sign * h;
        let inner = edge + sign * (2.0 * h - b);
        s.rect(edge.min(outer) - 0.25, 0.0, edge.max(outer) + 0.25, w);
        s.rect(outer.min(inner), b, outer.max(inner), w - b);
        s.vfold(edge, 0.0, w);
        s.vfold(outer, b, w - b);
        for c in [w / 3.0, 2.0 * w / 3.0] {
            let far = inner + sign * tab_d;
            s.rect(
                inner.min(far) - 0.25,
                c - tab_w / 2.0,
                inner.max(far) + 0.25,
                c + tab_w / 2.0,
            );
            // The slot where the tab lands, just inside the base edge.
            let s0 = edge - sign * b;
            let s1 = s0 - sign * (tab_d + 0.5);
            s.holes.push(
                Rect::new(
                    s0.min(s1),
                    c - tab_w / 2.0 - 0.5,
                    s0.max(s1),
                    c + tab_w / 2.0 + 0.5,
                )
                .to_path(0.01),
            );
        }
    }
    // Ears on the front and back walls fold in between the side walls.
    let reach = (w * 0.4).min(h * 1.5).max(3.0);
    for (y0, y1) in [(-gap, -h + b), (w + gap, w + h - b)] {
        ear(&mut s, 0.0, -1.0, y0, y1, reach);
        ear(&mut s, l, 1.0, y0, y1, reach);
    }
    // Flaps on the lid's sides tuck inside the side walls.
    let fl = (h - 2.0 * b).max(3.0);
    for (x, dir) in [(0.0, -1.0), (l, 1.0)] {
        let (y0, y1) = (lid0 + gap, lid1 - gap);
        let taper = (fl * 0.5).min((y1 - y0) / 4.0);
        s.poly(&[
            (x - 0.5 * dir, y0),
            (x + fl * dir, y0 + taper),
            (x + fl * dir, y1 - taper),
            (x - 0.5 * dir, y1),
        ]);
        s.vfold(x, y0, y1);
    }
    s
}

/// The flat size, for checking it fits the material.
pub fn flat_size(p: &CartonParams) -> Option<(f64, f64)> {
    bounds(&carton(p)).map(|r| (r.width(), r.height()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn count(parts: &Parts, role: Role) -> usize {
        parts.iter().filter(|(r, _)| *r == role).count()
    }

    fn cut_outline(parts: &Parts) -> &BezPath {
        &parts.iter().find(|(r, _)| *r == Role::Cut).unwrap().1
    }

    fn subpaths(p: &BezPath) -> usize {
        p.elements()
            .iter()
            .filter(|e| matches!(e, kurbo::PathEl::MoveTo(_)))
            .count()
    }

    #[test]
    fn every_style_is_one_piece_with_folds() {
        for style in CartonStyle::ALL {
            let p = CartonParams {
                style,
                ..Default::default()
            };
            let parts = carton(&p);
            let outline = cut_outline(&parts);
            assert_eq!(subpaths(outline), 1, "{style:?}: one outline");
            assert_eq!(count(&parts, Role::Score), 1, "{style:?}: folds");
            let b = bounds(&parts).unwrap();
            assert!(b.x0.abs() < 1e-6 && b.y0.abs() < 1e-6, "at the origin");
            assert!(
                outline.area().abs() > 120.0 * 80.0,
                "{style:?}: bigger than the base"
            );
        }
    }

    #[test]
    fn shipping_box_size_and_open_top() {
        let p = CartonParams::default();
        let (w, h) = flat_size(&p).unwrap();
        // Glue flap + 2 × (120.5 + 80.5) wide; flaps 40.25 + 60.5 + 40.25 tall.
        assert!((w - (15.0 + 402.0)).abs() < 0.01, "{w}");
        assert!((h - (40.25 + 60.5 + 40.25)).abs() < 0.01, "{h}");
        let open = CartonParams {
            top_flaps: false,
            ..p
        };
        let (_, h2) = flat_size(&open).unwrap();
        assert!((h2 - (40.25 + 60.5)).abs() < 0.01);
    }

    #[test]
    fn perforated_folds_are_dashed_cuts() {
        let p = CartonParams {
            style: CartonStyle::Sleeve,
            fold: FoldStyle::Perforated,
            ..Default::default()
        };
        let parts = carton(&p);
        assert_eq!(count(&parts, Role::Score), 0);
        let dashes = &parts.last().unwrap().1;
        // Four folds 60.5 mm long, 4 mm cuts with 2 mm gaps: 10 each.
        assert_eq!(subpaths(dashes), 40);
    }

    #[test]
    fn tuck_end_has_notch_window_and_both_lids() {
        let p = CartonParams {
            style: CartonStyle::TuckEnd,
            window: true,
            ..Default::default()
        };
        let parts = carton(&p);
        assert_eq!(count(&parts, Role::Cut), 2, "outline and window");
        let plain = carton(&CartonParams {
            thumb_notch: false,
            ..p.clone()
        });
        assert!(
            cut_outline(&parts).area().abs() < cut_outline(&plain).area().abs(),
            "notch cut away"
        );
        // Lids (80.5) and tucks (18) above and below the 60.5 body.
        let (_, h) = flat_size(&p).unwrap();
        assert!((h - (2.0 * (80.5 + 18.0) + 60.5)).abs() < 0.01, "{h}");
        // Straight tuck: same height, lids on one panel.
        let s = flat_size(&CartonParams {
            tuck_kind: TuckKind::Straight,
            ..p
        })
        .unwrap();
        assert!((s.1 - h).abs() < 0.01);
    }

    #[test]
    fn mailer_has_lock_slots_and_tray_lid_fits_over() {
        let p = CartonParams {
            style: CartonStyle::Mailer,
            ..Default::default()
        };
        let parts = carton(&p);
        assert_eq!(count(&parts, Role::Cut), 1 + 4, "outline and four slots");
        let tray = CartonParams {
            style: CartonStyle::Tray,
            lid: true,
            ..Default::default()
        };
        let parts = carton(&tray);
        let outlines: Vec<_> = parts.iter().filter(|(r, _)| *r == Role::Cut).collect();
        assert_eq!(outlines.len(), 2, "tray and lid");
        let a = outlines[0].1.bounding_box();
        let b = outlines[1].1.bounding_box();
        assert!(b.x0 > a.x1, "side by side");
        assert!(b.height() < a.height(), "a shallower lid");
    }
}
