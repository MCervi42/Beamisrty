// SPDX-License-Identifier: AGPL-3.0-or-later
//! Icons drawn with the painter: no icon font or image files to license.

use egui::{vec2, Color32, Painter, Rect, Response, Sense, Shape, Stroke, Ui, Vec2};

use crate::theme;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    Select,
    Rect,
    Ellipse,
    Text,
    /// The node tool: a curve with points.
    Node,
    Preview,
    Fit,
    /// Arrow pointing at an angle in degrees (0 = right, 90 = up).
    Arrow(i32),
    Home,
    /// Two overlapping sheets: duplicate.
    Copy,
    /// A zig-zag line with points: the line tool.
    Line,
    /// A hexagon: the polygon and star tool.
    Polygon,
    /// A ruler: measuring.
    Measure,
}

/// Paints `icon` centred in `rect`.
pub fn paint(p: &Painter, rect: Rect, icon: Icon, color: Color32) {
    let c = rect.center();
    let s = rect.width().min(rect.height()) * 0.5; // half-size of the drawing area
    let stroke = Stroke::new(1.6, color);
    let at = |x: f32, y: f32| c + vec2(x * s, y * s);
    match icon {
        Icon::Copy => {
            let r1 = Rect::from_min_max(at(-0.6, -0.6), at(0.25, 0.25));
            let r2 = Rect::from_min_max(at(-0.25, -0.25), at(0.6, 0.6));
            p.rect_stroke(r1, 1.5, Stroke::new(1.3, color), egui::StrokeKind::Middle);
            p.rect_filled(r2, 1.5, theme::surface());
            p.rect_stroke(r2, 1.5, Stroke::new(1.3, color), egui::StrokeKind::Middle);
        }
        Icon::Text => {
            p.line_segment([at(-0.55, -0.6), at(0.55, -0.6)], Stroke::new(2.0, color));
            p.line_segment([at(0.0, -0.6), at(0.0, 0.65)], Stroke::new(2.0, color));
            p.line_segment([at(-0.2, 0.65), at(0.2, 0.65)], stroke);
        }
        Icon::Select => {
            let pts = vec![
                at(-0.45, -0.7),
                at(-0.45, 0.45),
                at(-0.15, 0.17),
                at(0.08, 0.68),
                at(0.28, 0.58),
                at(0.06, 0.08),
                at(0.45, 0.08),
            ];
            p.add(Shape::convex_polygon(
                pts.clone(),
                Color32::TRANSPARENT,
                Stroke::NONE,
            ));
            p.add(Shape::closed_line(pts, stroke));
        }
        Icon::Rect => {
            p.rect_stroke(
                Rect::from_center_size(c, Vec2::splat(s * 1.25)),
                2.0,
                stroke,
                egui::StrokeKind::Middle,
            );
        }
        Icon::Ellipse => {
            p.add(Shape::ellipse_stroke(c, vec2(s * 0.72, s * 0.55), stroke));
        }
        Icon::Line => {
            let pts = vec![
                at(-0.65, 0.5),
                at(-0.15, -0.45),
                at(0.2, 0.3),
                at(0.65, -0.55),
            ];
            p.add(Shape::line(pts.clone(), stroke));
            for q in pts {
                p.circle_filled(q, 2.2, color);
            }
        }
        Icon::Polygon => {
            let pts: Vec<egui::Pos2> = (0..6)
                .map(|i| {
                    let a = std::f32::consts::TAU * i as f32 / 6.0 + std::f32::consts::FRAC_PI_6;
                    at(0.68 * a.cos(), 0.68 * a.sin())
                })
                .collect();
            p.add(Shape::closed_line(pts, stroke));
        }
        Icon::Measure => {
            let (a, b) = (at(-0.7, 0.35), at(0.7, -0.35));
            let d = (b - a).normalized();
            let n = vec2(-d.y, d.x);
            p.line_segment([a, b], stroke);
            for k in 0..=4 {
                let q = a + (b - a) * (k as f32 / 4.0);
                let len = if k % 2 == 0 { 0.28 } else { 0.16 };
                p.line_segment([q, q + n * s * len], Stroke::new(1.2, color));
            }
        }
        Icon::Node => {
            let (a, b) = (at(-0.65, 0.5), at(0.65, -0.45));
            p.add(egui::epaint::CubicBezierShape::from_points_stroke(
                [a, at(-0.6, -0.5), at(0.1, 0.6), b],
                false,
                Color32::TRANSPARENT,
                stroke,
            ));
            p.line_segment([at(0.1, 0.6), at(-0.05, -0.05)], Stroke::new(1.0, color));
            for q in [a, b] {
                p.rect_filled(
                    egui::Rect::from_center_size(q, vec2(s * 0.32, s * 0.32)),
                    1.0,
                    color,
                );
            }
            p.circle_stroke(at(0.1, 0.6), s * 0.14, Stroke::new(1.0, color));
        }
        Icon::Preview => {
            // A path with a travel move and a cut.
            let a = at(-0.65, 0.45);
            let b = at(-0.15, -0.45);
            let d = at(0.65, -0.1);
            p.extend(Shape::dashed_line(
                &[a, b],
                Stroke::new(1.3, color),
                2.5,
                2.0,
            ));
            p.line_segment([b, d], stroke);
            p.circle_filled(d, 2.6, color);
        }
        Icon::Fit => {
            let k = 0.6;
            let l = 0.32;
            for (sx, sy) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
                let corner = at(sx * k, sy * k);
                p.line_segment([corner, corner + vec2(-sx * l * s, 0.0)], stroke);
                p.line_segment([corner, corner + vec2(0.0, -sy * l * s)], stroke);
            }
            p.circle_stroke(c, s * 0.18, stroke);
        }
        Icon::Arrow(deg) => {
            // A line with an open arrowhead: unambiguous at every angle.
            let a = (deg as f32).to_radians();
            let dir = vec2(a.cos(), -a.sin());
            let side = vec2(-dir.y, dir.x);
            let tip = c + dir * s * 0.62;
            let tail = c - dir * s * 0.62;
            let head = s * 0.42;
            let stroke = Stroke::new(1.8, color);
            p.line_segment([tail, tip], stroke);
            p.add(Shape::line(
                vec![
                    tip - dir * head + side * head * 0.8,
                    tip,
                    tip - dir * head - side * head * 0.8,
                ],
                stroke,
            ));
        }
        Icon::Home => {
            let roof = vec![at(-0.6, -0.05), at(0.0, -0.62), at(0.6, -0.05)];
            p.add(Shape::line(roof, stroke));
            p.add(Shape::line(
                vec![
                    at(-0.42, -0.2),
                    at(-0.42, 0.55),
                    at(0.42, 0.55),
                    at(0.42, -0.2),
                ],
                stroke,
            ));
        }
    }
}

/// A square button showing an icon. `selected` draws it as the active tool.
/// A small button with a painted icon (for glyphs the font doesn't have).
pub fn mini(ui: &mut Ui, icon: Icon, enabled: bool, tooltip: &str) -> Response {
    let (rect, resp) = ui.allocate_exact_size(
        Vec2::splat(20.0),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    let resp = resp.on_hover_text(tooltip);
    let fg = if !enabled {
        theme::muted().gamma_multiply(0.5)
    } else if resp.hovered() {
        theme::text()
    } else {
        theme::muted()
    };
    if enabled && resp.hovered() {
        ui.painter()
            .rect_filled(rect, theme::radius(), theme::surface_hi());
    }
    paint(ui.painter(), rect.shrink(4.0), icon, fg);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, tooltip));
    resp
}

pub fn button(ui: &mut Ui, icon: Icon, selected: bool, size: f32, tooltip: &str) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(size), Sense::click());
    let resp = resp.on_hover_text(tooltip);
    let (bg, fg) = if selected {
        (theme::accent().gamma_multiply(0.22), theme::accent())
    } else if resp.hovered() {
        (theme::surface_hi(), theme::text())
    } else {
        (Color32::TRANSPARENT, theme::muted())
    };
    let p = ui.painter();
    p.rect_filled(rect, theme::radius(), bg);
    if selected {
        p.rect_stroke(
            rect,
            theme::radius(),
            Stroke::new(1.0, theme::accent().gamma_multiply(0.6)),
            egui::StrokeKind::Inside,
        );
    }
    paint(p, rect.shrink(size * 0.22), icon, fg);
    resp
}
