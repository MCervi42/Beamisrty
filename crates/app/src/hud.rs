// SPDX-License-Identifier: GPL-3.0-or-later
//! What's drawn over the canvas to show what is going on: status pills
//! (laser on, paused, not homed…), the problems chip and list, red hatching
//! where the job leaves the bed, warning badges on shapes, and a card with
//! a shape's layer settings when pointing at it.

use egui::{pos2, vec2, Align2, Color32, FontId, Painter, Pos2, Rect, Sense, Shape, Stroke, Ui};
use kurbo::{Point, Shape as _};

use crate::app::{App, Phase};
use crate::i18n::{tf, tr};
use crate::issues::{self, Level};
use crate::theme;

fn level_color(l: Level) -> Color32 {
    match l {
        Level::Error => theme::danger(),
        Level::Warning => theme::warn(),
        Level::Info => theme::selection(),
    }
}

/// A painted warning triangle with "!" (the bundled font has no ⚠).
pub fn warn_icon(p: &Painter, c: Pos2, size: f32, color: Color32) {
    let h = size * 0.9;
    let pts = vec![
        c + vec2(0.0, -h * 0.55),
        c + vec2(size * 0.55, h * 0.45),
        c + vec2(-size * 0.55, h * 0.45),
    ];
    p.add(Shape::convex_polygon(pts, color, Stroke::NONE));
    let ink = theme::readable_on(color);
    p.line_segment(
        [c + vec2(0.0, -h * 0.18), c + vec2(0.0, h * 0.14)],
        Stroke::new(size * 0.12, ink),
    );
    p.circle_filled(c + vec2(0.0, h * 0.30), size * 0.07, ink);
}

/// A painted check mark in a circle.
fn ok_icon(p: &Painter, c: Pos2, size: f32, color: Color32) {
    p.circle_filled(c, size * 0.5, color);
    let ink = theme::readable_on(color);
    let s = Stroke::new(size * 0.12, ink);
    p.line_segment(
        [
            c + vec2(-size * 0.22, 0.0),
            c + vec2(-size * 0.05, size * 0.18),
        ],
        s,
    );
    p.line_segment(
        [
            c + vec2(-size * 0.05, size * 0.18),
            c + vec2(size * 0.24, -size * 0.18),
        ],
        s,
    );
}

/// A rounded pill with an optional dot, drawn at `at` (anchored by `align`).
fn pill(
    p: &Painter,
    at: Pos2,
    align: Align2,
    text: &str,
    color: Color32,
    dot: Option<f32>,
) -> Rect {
    let font = FontId::proportional(11.5);
    let galley = p.layout_no_wrap(text.to_string(), font, theme::text());
    let lead = if dot.is_some() { 16.0 } else { 0.0 };
    let size = vec2(galley.size().x + 20.0 + lead, 24.0);
    let rect = align.anchor_size(at, size);
    p.rect_filled(
        rect.translate(vec2(0.0, 2.0)),
        12.0,
        Color32::from_black_alpha(50),
    );
    p.rect_filled(rect, 12.0, theme::panel().gamma_multiply(0.94));
    p.rect_stroke(
        rect,
        12.0,
        Stroke::new(1.0, color.gamma_multiply(0.7)),
        egui::StrokeKind::Inside,
    );
    if let Some(pulse) = dot {
        let c = pos2(rect.left() + 13.0, rect.center().y);
        if theme::glow_on() {
            theme::glow(
                p,
                c,
                9.0 + 4.0 * pulse,
                color.gamma_multiply(0.35 + 0.4 * pulse),
            );
        }
        p.circle_filled(c, 4.0, color);
    }
    p.galley(
        pos2(
            rect.left() + 10.0 + lead,
            rect.center().y - galley.size().y / 2.0,
        ),
        galley,
        theme::text(),
    );
    rect
}

/// 0..1, repeating once a second (still when animations are off).
fn pulse(ui: &Ui) -> f32 {
    if !theme::animations_on() {
        return 0.6;
    }
    ui.ctx()
        .request_repaint_after(std::time::Duration::from_millis(33));
    let t = ui.input(|i| i.time) as f32;
    0.5 + 0.5 * (t * std::f32::consts::TAU).sin()
}

/// Status pills along the top of the canvas.
pub fn status_pills(app: &App, ui: &Ui, r: Rect) {
    let p = ui.painter();
    let mut pills: Vec<(String, Color32, Option<f32>)> = Vec::new();
    let running = app.job_running;
    if running && app.paused {
        pills.push((tr("PAUSED").into(), theme::warn(), Some(0.3)));
    } else if running {
        let k = pulse(ui);
        let pct = app
            .status
            .progress
            .map(|p| format!("  {:.0}%", p * 100.0))
            .unwrap_or_default();
        pills.push((format!("{}{pct}", tr("LASER ON")), theme::danger(), Some(k)));
    }
    let placing = matches!(app.phase, Phase::Prepare | Phase::Run);
    if app.preview && !running {
        pills.push((tr("PREVIEW").into(), theme::selection(), None));
    }
    if placing {
        if !app.is_connected() {
            pills.push((tr("NOT CONNECTED").into(), theme::muted(), Some(0.0)));
        } else {
            let st = app.status.state.to_ascii_lowercase();
            if st.contains("alarm") || st.contains("error") || st.contains("shutdown") {
                pills.push((
                    tf("MACHINE: {}", &[&app.status.state.to_uppercase()]),
                    theme::danger(),
                    Some(pulse(ui)),
                ));
            } else if let Some(h) = &app.status.homed {
                let h = h.to_ascii_lowercase();
                if !(h.contains('x') && h.contains('y')) {
                    pills.push((tr("NOT HOMED").into(), theme::warn(), Some(0.0)));
                }
            }
            if app.swappable_head() {
                if app.laser_config_loaded() {
                    pills.push((tr("LASER MODE").into(), theme::accent(), Some(0.0)));
                } else {
                    pills.push((tr("PRINTER MODE").into(), theme::warn(), Some(0.0)));
                }
            }
        }
    }
    if pills.is_empty() {
        return;
    }
    // Lay out centred along the top.
    let font = FontId::proportional(11.5);
    let widths: Vec<f32> = pills
        .iter()
        .map(|(t, _, d)| {
            p.layout_no_wrap(t.clone(), font.clone(), Color32::WHITE)
                .size()
                .x
                + 20.0
                + if d.is_some() { 16.0 } else { 0.0 }
        })
        .collect();
    let total: f32 = widths.iter().sum::<f32>() + 8.0 * (pills.len() as f32 - 1.0);
    // Centred, but clear of the problems chip at the top left.
    let mut x = (r.center().x - total / 2.0).max(r.left() + 180.0);
    for ((text, color, dot), w) in pills.iter().zip(widths) {
        pill(
            p,
            pos2(x, r.top() + 12.0),
            Align2::LEFT_TOP,
            text,
            *color,
            *dot,
        );
        x += w + 8.0;
    }
}

/// Bounding boxes in world mm of `ids`, moved by `off`.
fn boxes(app: &App, ids: &[beamistry_core::ShapeId], off: kurbo::Vec2) -> Vec<kurbo::Rect> {
    ids.iter()
        .filter_map(|id| app.doc.shape(*id))
        .map(|s| s.path.bounding_box() + off)
        .collect()
}

/// Red hatching over the parts of the job that are off the bed, and
/// badges on shapes with problems.
pub fn problems_on_bed(app: &mut App, p: &Painter, r: Rect) {
    let placing = matches!(app.phase, Phase::Prepare | Phase::Run);
    let off = if placing {
        app.job_offset().unwrap_or_default()
    } else {
        kurbo::Vec2::ZERO
    };
    let prof = app.settings.profile();
    let bed = kurbo::Rect::new(0.0, 0.0, prof.bed_width_mm, prof.bed_height_mm);
    let v = app.view;
    let look = theme::canvas_look();
    let list = issues::current(app).to_vec();
    let to_screen = |b: kurbo::Rect| {
        Rect::from_two_pos(
            v.to_screen(r, Point::new(b.x0, b.y0)),
            v.to_screen(r, Point::new(b.x1, b.y1)),
        )
    };
    let bed_s = to_screen(bed);
    for issue in &list {
        let color = level_color(issue.level);
        let bxs = boxes(app, &issue.shapes, off);
        if issue.level == Level::Error {
            // Hatch what's outside the bed.
            for b in &bxs {
                let s = to_screen(*b).expand(2.0);
                let parts = [
                    Rect::from_min_max(s.min, pos2(s.max.x, bed_s.min.y.min(s.max.y))),
                    Rect::from_min_max(pos2(s.min.x, bed_s.max.y.max(s.min.y)), s.max),
                    Rect::from_min_max(
                        pos2(s.min.x, s.min.y.max(bed_s.min.y)),
                        pos2(bed_s.min.x.min(s.max.x), s.max.y.min(bed_s.max.y)),
                    ),
                    Rect::from_min_max(
                        pos2(bed_s.max.x.max(s.min.x), s.min.y.max(bed_s.min.y)),
                        pos2(s.max.x, s.max.y.min(bed_s.max.y)),
                    ),
                ];
                for part in parts {
                    if part.width() <= 0.5 || part.height() <= 0.5 {
                        continue;
                    }
                    hatch(p, part, color);
                }
                p.rect_stroke(
                    s,
                    2.0,
                    Stroke::new(1.0, color.gamma_multiply(0.8)),
                    egui::StrokeKind::Middle,
                );
            }
        }
        if look.issue_badges && issue.level != Level::Info {
            for b in &bxs {
                let s = to_screen(*b);
                let c = s.right_top() + vec2(8.0, -8.0);
                p.circle_filled(c, 10.0, theme::panel());
                warn_icon(p, c, 15.0, color);
            }
        }
    }
}

fn hatch(p: &Painter, rect: Rect, color: Color32) {
    let p = p.with_clip_rect(rect.intersect(p.clip_rect()));
    p.rect_filled(rect, 0.0, color.gamma_multiply(0.10));
    let step = 7.0;
    let mut d = -rect.height();
    while d < rect.width() {
        let a = pos2(rect.left() + d, rect.bottom());
        let b = pos2(rect.left() + d + rect.height(), rect.top());
        p.line_segment([a, b], Stroke::new(1.2, color.gamma_multiply(0.55)));
        d += step;
    }
}

/// The problems chip, top left; click it for the list. Clicking a problem
/// selects its shapes and zooms to them.
pub fn issues_chip(app: &mut App, ui: &mut Ui, r: Rect) {
    let list = issues::current(app).to_vec();
    let worst = list.first().map(|i| i.level);
    let serious = list.iter().filter(|i| i.level != Level::Info).count();
    let (text, color) = match worst {
        None => (tr("Ready to burn").to_string(), theme::ok()),
        Some(Level::Info) => (tf("{} notes", &[&list.len()]), theme::selection()),
        Some(l) => (
            if serious == 1 {
                tr("1 problem").to_string()
            } else {
                tf("{} problems", &[&serious])
            },
            level_color(l),
        ),
    };
    if app.doc.shape_count() == 0 {
        return;
    }
    let font = FontId::proportional(12.0);
    let galley = ui
        .painter()
        .layout_no_wrap(text.clone(), font, theme::text());
    let size = vec2(galley.size().x + 58.0, 28.0);
    let rect = Rect::from_min_size(r.min + vec2(12.0, 12.0), size);
    let resp = ui
        .interact(rect, ui.scope_id().with("issues-chip"), Sense::click())
        .on_hover_text(tr("Problems that could spoil the job. Click for details."));
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &text));
    let p = ui.painter();
    p.rect_filled(
        rect.translate(vec2(0.0, 2.0)),
        14.0,
        Color32::from_black_alpha(60),
    );
    let fill = if resp.hovered() {
        theme::surface_hi()
    } else {
        theme::panel()
    };
    p.rect_filled(rect, 14.0, fill);
    p.rect_stroke(
        rect,
        14.0,
        Stroke::new(1.2, color.gamma_multiply(0.8)),
        egui::StrokeKind::Inside,
    );
    let ic = pos2(rect.left() + 16.0, rect.center().y);
    match worst {
        None | Some(Level::Info) => ok_icon(p, ic, 16.0, color),
        Some(_) => {
            if theme::glow_on() {
                theme::glow(p, ic, 14.0, color.gamma_multiply(0.4));
            }
            warn_icon(p, ic, 16.0, color)
        }
    }
    p.galley(
        pos2(rect.left() + 30.0, rect.center().y - galley.size().y / 2.0),
        galley,
        theme::text(),
    );
    // A little caret.
    let cx = rect.right() - 10.0;
    let cy = rect.center().y;
    let dir = if app.issues_open { -1.0 } else { 1.0 };
    p.add(Shape::convex_polygon(
        vec![
            pos2(cx - 3.5, cy - 1.5 * dir),
            pos2(cx + 3.5, cy - 1.5 * dir),
            pos2(cx, cy + 2.5 * dir),
        ],
        theme::muted(),
        Stroke::NONE,
    ));
    if resp.clicked() {
        app.issues_open = !app.issues_open;
    }
    if !app.issues_open || list.is_empty() {
        return;
    }
    let area = Rect::from_min_size(
        rect.left_bottom() + vec2(0.0, 6.0),
        vec2(340.0, r.height() * 0.6),
    );
    let mut pick = None;
    ui.scope_builder(egui::UiBuilder::new().max_rect(area), |ui| {
        theme::card().show(ui, |ui| {
            ui.set_width(316.0);
            egui::ScrollArea::vertical()
                .max_height(area.height() - 30.0)
                .show(ui, |ui| {
                    for (i, issue) in list.iter().enumerate() {
                        let c = level_color(issue.level);
                        let resp = ui
                            .horizontal(|ui| {
                                let (ir, _) =
                                    ui.allocate_exact_size(vec2(18.0, 18.0), Sense::hover());
                                if issue.level == Level::Info {
                                    ui.painter().circle_filled(ir.center(), 4.0, c);
                                } else {
                                    warn_icon(ui.painter(), ir.center(), 15.0, c);
                                }
                                ui.vertical(|ui| {
                                    ui.label(egui::RichText::new(&issue.title).strong());
                                    ui.label(
                                        egui::RichText::new(&issue.detail)
                                            .small()
                                            .color(theme::muted()),
                                    );
                                });
                            })
                            .response;
                        let resp = ui.interact(
                            resp.rect,
                            ui.scope_id().with(("issue", i)),
                            Sense::click(),
                        );
                        if !issue.shapes.is_empty() {
                            if resp.hovered() {
                                ui.painter().rect_stroke(
                                    resp.rect.expand(3.0),
                                    theme::radius(),
                                    Stroke::new(1.0, c.gamma_multiply(0.6)),
                                    egui::StrokeKind::Middle,
                                );
                                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                            }
                            if resp.on_hover_text(tr("Select and show")).clicked() {
                                pick = Some(issue.shapes.clone());
                            }
                        }
                        ui.add_space(4.0);
                    }
                });
        });
    });
    if let Some(ids) = pick {
        let placing = matches!(app.phase, Phase::Prepare | Phase::Run);
        let off = if placing {
            app.job_offset().unwrap_or_default()
        } else {
            kurbo::Vec2::ZERO
        };
        let bx = boxes(app, &ids, off);
        if let Some(b) = bx.iter().copied().reduce(|a, b| a.union(b)) {
            app.canvas.fit_to = Some(b.inflate(10.0, 10.0));
        }
        if !placing {
            app.selection = ids;
        }
    }
}

/// A card with the layer and its settings, next to the pointer.
pub fn hover_card(app: &App, ui: &Ui, _r: Rect) {
    if !theme::canvas_look().hover_info || app.preview {
        return;
    }
    let Some(id) = app.canvas.hovered_shape() else {
        return;
    };
    let Some(pos) = ui.input(|i| i.pointer.hover_pos()) else {
        return;
    };
    if ui.input(|i| i.pointer.any_down()) {
        return;
    }
    let Some(s) = app.doc.shape(id) else { return };
    let Some(l) = app.doc.layer(s.layer) else {
        return;
    };
    let b = s.path.bounding_box();
    let st = &l.settings;
    let mut lines = vec![format!(
        "{} · {}%  ·  {:.0} mm/min  ·  ×{}",
        tr(l.mode.label()),
        st.power_pct,
        st.speed_mm_min,
        st.passes
    )];
    lines.push(format!("{:.1} × {:.1} mm", b.width(), b.height()));
    if !l.enabled {
        lines.push(tr("Layer is off: won't burn").into());
    }
    let p = ui.ctx().layer_painter(egui::LayerId::new(
        egui::Order::Tooltip,
        ui.scope_id().with("hover-card"),
    ));
    let title = p.layout_no_wrap(l.name.clone(), FontId::proportional(12.5), theme::text());
    let body = p.layout_no_wrap(lines.join("\n"), FontId::proportional(11.0), theme::muted());
    let w = title.size().x.max(body.size().x) + 34.0;
    let h = title.size().y + body.size().y + 18.0;
    let mut rect = Rect::from_min_size(pos + vec2(18.0, 18.0), vec2(w, h));
    let screen = ui.ctx().content_rect();
    if rect.right() > screen.right() - 4.0 {
        rect = rect.translate(vec2(-(w + 36.0), 0.0));
    }
    if rect.bottom() > screen.bottom() - 4.0 {
        rect = rect.translate(vec2(0.0, -(h + 36.0)));
    }
    let rad = theme::card_radius();
    p.add(
        egui::epaint::Shadow {
            offset: [0, 4],
            blur: 14,
            spread: 0,
            color: Color32::from_black_alpha(70),
        }
        .as_shape(rect, rad),
    );
    p.rect_filled(rect, rad, theme::panel());
    p.rect_stroke(
        rect,
        rad,
        Stroke::new(1.0, theme::border_hi()),
        egui::StrokeKind::Inside,
    );
    let sw = Rect::from_min_size(
        rect.min + vec2(10.0, 10.0),
        vec2(10.0, title.size().y - 2.0),
    );
    p.rect_filled(sw, 3.0, theme::color32(l.color));
    p.galley(rect.min + vec2(26.0, 8.0), title.clone(), theme::text());
    p.galley(
        rect.min + vec2(10.0, 12.0 + title.size().y),
        body,
        theme::muted(),
    );
}
