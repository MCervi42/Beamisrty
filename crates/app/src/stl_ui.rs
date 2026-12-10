// SPDX-License-Identifier: AGPL-3.0-or-later
//! Importing an STL: the outline seen from above, or a cross-section at a
//! height, with a picture of the result before it's added.

use beamistry_import::stl::{section, silhouette, Mesh};
use egui::{vec2, RichText, Sense, Stroke};
use kurbo::{BezPath, Shape};

use crate::app::App;
use crate::i18n::{tf, tr};
use crate::theme;

pub struct StlImport {
    mesh: Mesh,
    name: String,
    /// Cut through at a height instead of the outline from above.
    section: bool,
    z: f64,
    /// The last result and what it was made from.
    shape: Option<(bool, f64, BezPath)>,
}

pub fn open(app: &mut App, mesh: Mesh, path: &std::path::Path) {
    let (lo, hi) = mesh.z_range();
    app.stl = Some(StlImport {
        name: path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default(),
        mesh,
        section: false,
        z: ((lo + hi) / 2.0 * 10.0).round() / 10.0,
        shape: None,
    });
}

fn result(s: &mut StlImport) -> &BezPath {
    let fresh = s
        .shape
        .as_ref()
        .is_some_and(|(sec, z, _)| *sec == s.section && (!s.section || (*z - s.z).abs() < 1e-9));
    if !fresh {
        let p = if s.section {
            section(&s.mesh, s.z)
        } else {
            silhouette(&s.mesh)
        };
        s.shape = Some((s.section, s.z, p));
    }
    &s.shape.as_ref().expect("just made").2
}

fn draw(ui: &mut egui::Ui, path: &BezPath) {
    let (r, _) =
        ui.allocate_exact_size(vec2(ui.available_width().min(380.0), 220.0), Sense::hover());
    let p = ui.painter_at(r);
    p.rect_filled(r, 6.0, theme::bed());
    let b = path.bounding_box();
    if b.width() <= 0.0 || b.height() <= 0.0 {
        return;
    }
    let k = ((r.width() - 20.0) as f64 / b.width()).min((r.height() - 20.0) as f64 / b.height());
    let map = |q: kurbo::Point| {
        egui::pos2(
            r.center().x + ((q.x - b.center().x) * k) as f32,
            r.center().y - ((q.y - b.center().y) * k) as f32,
        )
    };
    let flat = beamistry_core::geom::flatten(path, 0.05);
    let stroke = Stroke::new(1.5, theme::accent());
    for c in flat.closed.iter() {
        let mut pts: Vec<egui::Pos2> = c.iter().map(|q| map(*q)).collect();
        pts.push(pts[0]);
        p.add(egui::Shape::line(pts, stroke));
    }
    for c in flat.open.iter() {
        p.add(egui::Shape::line(
            c.iter().map(|q| map(*q)).collect(),
            stroke,
        ));
    }
}

pub fn window(app: &mut App, ctx: &egui::Context) {
    let Some(mut s) = app.stl.take() else { return };
    let mut open = true;
    let mut add = false;
    theme::dialog(ctx, tr("Import a 3D part (STL)"))
        .open(&mut open)
        .show(ctx, |ui| {
            ui.set_max_width(theme::fit_width(ctx, 420.0));
            theme::fit_body(ui, |ui| {
                let (lo, hi) = s.mesh.z_range();
                let (w, d) = s.mesh.size_xy();
                ui.label(
                    RichText::new(tf(
                        "{}: {} × {} mm, {} mm tall",
                        &[
                            &s.name,
                            &format!("{w:.1}"),
                            &format!("{d:.1}"),
                            &format!("{:.1}", hi - lo),
                        ],
                    ))
                    .color(theme::muted()),
                );
                ui.horizontal_wrapped(|ui| {
                    ui.selectable_value(&mut s.section, false, tr("Outline from above"))
                        .on_hover_text(tr("Everything the part covers on the bed: for cutting its shape or a pocket"));
                    ui.selectable_value(&mut s.section, true, tr("Cross-section"))
                        .on_hover_text(tr("Where a level cut at one height goes through the part"));
                });
                if s.section {
                    ui.horizontal(|ui| {
                        let l = ui.label(tr("At height"));
                        ui.add(
                            egui::Slider::new(&mut s.z, lo..=hi)
                                .suffix(" mm")
                                .step_by(0.1),
                        )
                        .labelled_by(l.id);
                    });
                }
                let path = result(&mut s).clone();
                draw(ui, &path);
                let empty = path.elements().is_empty();
                if empty {
                    ui.label(RichText::new(tr("Nothing at this height.")).color(theme::warn()));
                }
                ui.label(
                    RichText::new(tr("STL has no units: Beamistry reads it as millimetres, as CAD programs export it."))
                        .size(11.5)
                        .color(theme::muted()),
                );
                ui.add_space(4.0);
                add = ui
                    .add_enabled(!empty, theme::primary_button(tr("Add to design")))
                    .clicked();
            });
        });
    if add {
        let path = result(&mut s).clone();
        let mut doc = beamistry_core::Document::new();
        let layer = doc.layer_for_color(beamistry_core::PALETTE[1]);
        // Bottom-left corner at 0, 0.
        let b = path.bounding_box();
        let mut path = path;
        path.apply_affine(kurbo::Affine::translate((-b.x0, -b.y0)));
        let _ = doc.add_shape(layer, path);
        app.merge_doc(doc, false);
        return;
    }
    if open {
        app.stl = Some(s);
    }
}
