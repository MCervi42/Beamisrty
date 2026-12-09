// SPDX-License-Identifier: GPL-3.0-or-later
//! One-click controls over the canvas: show the whole bed, the design or
//! the selection, zoom in and out, and put the selection (or the whole
//! design) at the middle or a corner of the bed without typing numbers.

use beamistry_core::placement::Anchor;
use egui::{pos2, vec2, Rect, RichText, Stroke, Ui};
use kurbo::{Affine, Point};

use crate::app::{App, Phase, Tool};
use crate::i18n::tr;
use crate::theme;

/// Margin kept from the bed's edge when putting things in a corner, mm.
pub const EDGE_MM: f64 = 5.0;

fn bed(app: &App) -> kurbo::Rect {
    let p = app.settings.profile();
    kurbo::Rect::new(0.0, 0.0, p.bed_width_mm, p.bed_height_mm)
}

/// Where on the bed a box goes for an anchor: the middle, or a corner or
/// edge `EDGE_MM` in from the bed's edge.
pub fn spot_on_bed(bed: kurbo::Rect, a: Anchor, size: kurbo::Size) -> kurbo::Rect {
    let inner = bed.inset(-EDGE_MM);
    let (fx, fy) = a.fractions();
    let x0 = inner.x0 + (inner.width() - size.width) * fx;
    let y0 = inner.y0 + (inner.height() - size.height) * fy;
    kurbo::Rect::new(x0, y0, x0 + size.width, y0 + size.height)
}

/// Moves the selection (or, with nothing selected, the whole design) to a
/// spot on the bed.
pub fn put_on_bed(app: &mut App, a: Anchor) {
    let ids = if app.selection.is_empty() {
        app.doc.shape_ids()
    } else {
        app.selection.clone()
    };
    let Some(b) = app.doc.bounds_of(&ids) else {
        return;
    };
    let to = spot_on_bed(bed(app), a, b.size());
    app.checkpoint();
    app.doc.transform(
        &ids,
        Affine::translate(Point::new(to.x0, to.y0) - Point::new(b.x0, b.y0)),
    );
    app.touched();
}

fn pill_button(ui: &mut Ui, text: &str, tip: &str) -> bool {
    ui.add(egui::Button::new(RichText::new(text).size(12.0)).corner_radius(10.0))
        .on_hover_text(tip)
        .clicked()
}

/// The view bar, bottom right.
pub fn view_bar(app: &mut App, ui: &mut Ui, r: Rect) {
    // On a narrow canvas only the bed and zoom buttons stay.
    let narrow = r.width() < 600.0;
    // Above the preview's timeline when it shows.
    let lift = if app.preview { 72.0 } else { 0.0 };
    let area = Rect::from_min_max(
        pos2(r.right() - 400.0, r.bottom() - 46.0 - lift),
        pos2(r.right() - 10.0, r.bottom() - 10.0 - lift),
    );
    ui.scope_builder(
        egui::UiBuilder::new()
            .max_rect(area)
            .layout(egui::Layout::right_to_left(egui::Align::Center)),
        |ui| {
            egui::Frame::new()
                .fill(theme::panel().gamma_multiply(0.95))
                .stroke(Stroke::new(1.0, theme::border()))
                .corner_radius(16)
                .inner_margin(egui::Margin::symmetric(6, 4))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        if pill_button(ui, tr("Whole bed"), tr("Show the whole bed, centred")) {
                            app.canvas.fit_to = Some(bed(app));
                        }
                        if !narrow && pill_button(ui, tr("Design"), tr("Show the whole design")) {
                            app.canvas.fit_to = Some(
                                app.doc
                                    .bounds()
                                    .unwrap_or_else(|| bed(app))
                                    .inflate(5.0, 5.0),
                            );
                        }
                        if !narrow
                            && !app.selection.is_empty()
                            && pill_button(ui, tr("Selection"), tr("Zoom to the selected shapes"))
                        {
                            if let Some(b) = app.selection_bounds() {
                                app.canvas.fit_to = Some(b.inflate(5.0, 5.0));
                            }
                        }
                        ui.separator();
                        let c = r.center();
                        if pill_button(ui, "−", tr("Zoom out")) {
                            app.view.zoom_at(r, c, 1.0 / 1.25);
                        }
                        if pill_button(ui, "+", tr("Zoom in")) {
                            app.view.zoom_at(r, c, 1.25);
                        }
                    });
                });
        },
    );
}

/// "Put on the bed": a 3 × 3 grid for the selection (or the design), bottom
/// left. Only in Design with the select tool.
pub fn place_bar(app: &mut App, ui: &mut Ui, r: Rect) {
    if app.phase != Phase::Design
        || app.tool != Tool::Select
        || app.preview
        || app.doc.shape_count() == 0
    {
        return;
    }
    // On a narrow canvas only the grid shows (its middle dot centres).
    let compact = r.width() < 600.0;
    let area = Rect::from_min_size(
        pos2(r.left() + 10.0, r.bottom() - 112.0),
        vec2(if compact { 140.0 } else { 300.0 }, 102.0),
    );
    let mut pick = None;
    ui.scope_builder(egui::UiBuilder::new().max_rect(area), |ui| {
        egui::Frame::new()
            .fill(theme::panel().gamma_multiply(0.95))
            .stroke(Stroke::new(1.0, theme::border()))
            .corner_radius(theme::card_radius())
            .inner_margin(egui::Margin::symmetric(8, 4))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    pick = crate::position::anchor_grid(ui, "put-on-bed", None, true);
                    if compact {
                        return;
                    }
                    ui.vertical(|ui| {
                        ui.add(
                            egui::Label::new(
                                RichText::new(tr("Put on the bed")).strong().size(12.0),
                            )
                            .extend(),
                        );
                        ui.label(
                            RichText::new(if app.selection.is_empty() {
                                tr("the whole design")
                            } else {
                                tr("the selection")
                            })
                            .size(11.0)
                            .color(theme::muted()),
                        );
                        if ui
                            .add(theme::primary_button(tr("Centre")))
                            .on_hover_text(tr("Right in the middle of the bed"))
                            .clicked()
                        {
                            pick = Some(Anchor::Center);
                        }
                    });
                });
            });
    });
    if let Some(a) = pick {
        put_on_bed(app, a);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spots_keep_off_the_edge_and_centre_exactly() {
        let bed = kurbo::Rect::new(0.0, 0.0, 300.0, 200.0);
        let s = kurbo::Size::new(100.0, 50.0);
        let c = spot_on_bed(bed, Anchor::Center, s);
        assert_eq!(c.center(), Point::new(150.0, 100.0));
        let bl = spot_on_bed(bed, Anchor::BottomLeft, s);
        assert_eq!((bl.x0, bl.y0), (EDGE_MM, EDGE_MM));
        let tr = spot_on_bed(bed, Anchor::TopRight, s);
        assert_eq!((tr.x1, tr.y1), (300.0 - EDGE_MM, 200.0 - EDGE_MM));
    }
}
