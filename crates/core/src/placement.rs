// SPDX-License-Identifier: AGPL-3.0-or-later
//! Where a job runs on the machine.
//!
//! Either exactly where the design sits on the bed, or with one of nine
//! anchor points of the job (corners, edge middles, centre) at a chosen
//! point: the laser's current position, a saved point, typed coordinates, or
//! a click on the canvas.

use kurbo::{Point, Rect, Vec2};
use serde::{Deserialize, Serialize};

/// A point of the job's outline box.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Anchor {
    TopLeft,
    Top,
    TopRight,
    Left,
    Center,
    Right,
    #[default]
    BottomLeft,
    Bottom,
    BottomRight,
}

impl Anchor {
    /// In reading order: top row first.
    pub const ALL: [Anchor; 9] = [
        Anchor::TopLeft,
        Anchor::Top,
        Anchor::TopRight,
        Anchor::Left,
        Anchor::Center,
        Anchor::Right,
        Anchor::BottomLeft,
        Anchor::Bottom,
        Anchor::BottomRight,
    ];

    /// (column, row) fractions: 0 = left/bottom, 1 = right/top.
    pub fn fractions(self) -> (f64, f64) {
        match self {
            Anchor::TopLeft => (0.0, 1.0),
            Anchor::Top => (0.5, 1.0),
            Anchor::TopRight => (1.0, 1.0),
            Anchor::Left => (0.0, 0.5),
            Anchor::Center => (0.5, 0.5),
            Anchor::Right => (1.0, 0.5),
            Anchor::BottomLeft => (0.0, 0.0),
            Anchor::Bottom => (0.5, 0.0),
            Anchor::BottomRight => (1.0, 0.0),
        }
    }

    pub fn point(self, r: Rect) -> Point {
        let (fx, fy) = self.fractions();
        Point::new(r.x0 + r.width() * fx, r.y0 + r.height() * fy)
    }

    pub fn label(self) -> &'static str {
        match self {
            Anchor::TopLeft => "top-left corner",
            Anchor::Top => "top edge, middle",
            Anchor::TopRight => "top-right corner",
            Anchor::Left => "left edge, middle",
            Anchor::Center => "centre",
            Anchor::Right => "right edge, middle",
            Anchor::BottomLeft => "bottom-left corner",
            Anchor::Bottom => "bottom edge, middle",
            Anchor::BottomRight => "bottom-right corner",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum PlaceMode {
    /// Exactly where the design sits on the canvas bed.
    #[default]
    Bed,
    /// The anchor point of the job goes at a chosen point.
    AtPoint,
}

#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Placement {
    pub mode: PlaceMode,
    pub anchor: Anchor,
    /// The chosen point (machine coordinates, mm), once set.
    pub point: Option<[f64; 2]>,
}

impl Placement {
    /// How far to move the job from where it was designed. `None` when the
    /// point hasn't been chosen yet.
    pub fn offset(&self, bounds: Rect) -> Option<Vec2> {
        match self.mode {
            PlaceMode::Bed => Some(Vec2::ZERO),
            PlaceMode::AtPoint => {
                let [x, y] = self.point?;
                Some(Point::new(x, y) - self.anchor.point(bounds))
            }
        }
    }
}

/// A saved position, e.g. the corner of a jig.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NamedPoint {
    pub name: String,
    pub x: f64,
    pub y: f64,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bed_mode_keeps_the_job_where_it_is() {
        let p = Placement::default();
        assert_eq!(
            p.offset(Rect::new(10.0, 10.0, 20.0, 20.0)),
            Some(Vec2::ZERO)
        );
    }

    #[test]
    fn anchor_lands_on_the_point() {
        let b = Rect::new(10.0, 10.0, 30.0, 20.0);
        let mut p = Placement {
            mode: PlaceMode::AtPoint,
            anchor: Anchor::Center,
            point: None,
        };
        assert_eq!(p.offset(b), None, "no point chosen yet");
        p.point = Some([100.0, 50.0]);
        let moved = b + p.offset(b).unwrap();
        assert_eq!(Anchor::Center.point(moved), Point::new(100.0, 50.0));
        p.anchor = Anchor::TopRight;
        let moved = b + p.offset(b).unwrap();
        assert_eq!(Point::new(moved.x1, moved.y1), Point::new(100.0, 50.0));
    }
}
