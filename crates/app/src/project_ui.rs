// SPDX-License-Identifier: AGPL-3.0-or-later
//! Saving and opening whole projects, and the Project info window (notes
//! and what the file holds).

use beamistry_core::project::{Project, ViewState};
use egui::{RichText, Ui};

use crate::app::App;
use crate::i18n::{tf, tr};
use crate::theme;

/// Everything about the current project, ready to save.
pub fn build(app: &mut App) -> Project {
    Project {
        app_version: crate::update::current_version().to_string(),
        saved: std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs()),
        doc: app.doc.clone(),
        materials: app.material().into_iter().collect(),
        machine: app
            .settings
            .has_machine()
            .then(|| app.settings.profile().clone()),
        placement: Some(app.settings.placement),
        material_area: app.settings.material_area,
        view: Some(ViewState {
            pan: [app.view.pan.x, app.view.pan.y],
            zoom: app.view.zoom,
        }),
        notes: app.project_notes.clone(),
        ..Default::default()
    }
}

/// Opens a project: the design, its material (added to the library when
/// it's new here), the machine, placement, view and notes.
pub fn apply(app: &mut App, p: Project, path: std::path::PathBuf) {
    app.doc = p.doc;
    app.history.clear();
    app.selection.clear();
    app.project_path = Some(path);
    app.project_notes = p.notes;
    if let Some(pl) = p.placement {
        app.settings.placement = pl;
    }
    app.settings.material_area = p.material_area.or(app.settings.material_area);
    match p.view {
        Some(v) => {
            app.view.pan = egui::vec2(v.pan[0], v.pan[1]);
            app.view.zoom = v.zoom;
        }
        None => app.canvas.fit_requested = true,
    }
    // The material: new ones join the library; changed ones open as
    // unsaved edits, so nothing in the library is overwritten.
    let mut added = Vec::new();
    for m in p.materials {
        match app.settings.materials.iter().find(|x| x.id == m.id) {
            None => {
                added.push(m.name.clone());
                app.settings.materials.push(m.clone());
                app.material_draft = Some(m);
            }
            Some(lib) if *lib != m => app.material_draft = Some(m),
            Some(_) => app.material_draft = Some(m),
        }
    }
    // The machine: switch to it if it's here, or offer to add it.
    if let Some(mach) = p.machine {
        match app
            .settings
            .profiles
            .iter()
            .position(|x| x.name == mach.name)
        {
            Some(i) if i != app.settings.active_profile && !app.job_running => {
                if app.is_connected() {
                    app.disconnect();
                }
                app.settings.active_profile = i;
            }
            Some(_) => {}
            None => app.project_machine = Some(mach),
        }
    }
    app.rev += 1;
    app.saved_rev = app.rev;
    if added.is_empty() {
        app.info(tr("Project opened"));
    } else {
        app.info(tf(
            "Project opened. Added its material to your library: {}",
            &[&added.join(", ")],
        ));
    }
}

fn summary(app: &mut App, ui: &mut Ui) {
    let layers = app.doc.used_layers().len();
    egui::Grid::new("proj-sum")
        .num_columns(2)
        .spacing(egui::vec2(14.0, 5.0))
        .show(ui, |ui| {
            let mut row = |k: &str, v: String| {
                ui.label(RichText::new(k).color(theme::muted()));
                ui.label(v);
                ui.end_row();
            };
            row(
                tr("File"),
                app.project_path
                    .as_ref()
                    .map_or(tr("Not saved yet").to_string(), |p| p.display().to_string()),
            );
            row(
                tr("Design"),
                tf("{} shapes on {} layers", &[&app.doc.shape_count(), &layers]),
            );
            row(
                tr("Material"),
                app.doc
                    .material
                    .as_ref()
                    .map_or(tr("None").to_string(), |m| {
                        format!("{} · {} mm", m.name, m.thickness_mm)
                    }),
            );
            row(tr("Machine"), app.settings.profile().name.clone());
        });
}

/// File › Project info: notes and what's in the project.
pub fn window(app: &mut App, ctx: &egui::Context) {
    if let Some(m) = app.project_machine.clone() {
        let mut keep = true;
        crate::theme::dialog(ctx, tr("Machine from the project"))
            .collapsible(false)
            .resizable(false)
            .pivot(egui::Align2::CENTER_CENTER)
            .default_pos(ctx.content_rect().center())
            .show(ctx, |ui| crate::theme::fit_body(ui, |ui| {
                ui.label(tf("This project was made for \"{}\", which isn't set up here.", &[&m.name]));
                ui.label(RichText::new(tr("Adding it brings its bed size, connection, devices and macros. You can change it afterwards.")).color(theme::muted()));
                ui.horizontal_wrapped(|ui| {
                    if ui.add(theme::primary_button(tr("Add this machine"))).clicked() {
                        app.settings.profiles.push(m.clone());
                        app.settings.active_profile = app.settings.profiles.len() - 1;
                        keep = false;
                    }
                    if ui.button(tr("Keep using mine")).clicked() {
                        keep = false;
                    }
                });
            }));
        if !keep {
            app.project_machine = None;
        }
    }
    if !app.project_info_open {
        return;
    }
    let mut open = true;
    crate::theme::dialog(ctx, tr("Project info"))
        .open(&mut open)
        .collapsible(false)
        .resizable(false)
        .pivot(egui::Align2::CENTER_CENTER)
        .default_pos(ctx.content_rect().center())
        .show(ctx, |ui| crate::theme::fit_body(ui, |ui| {
            ui.set_width(crate::theme::fit_width(ui.ctx(), 460.0));
            summary(app, ui);
            ui.add_space(8.0);
            theme::section_label(ui, tr("Notes"));
            if ui
                .add(
                    egui::TextEdit::multiline(&mut app.project_notes)
                        .desired_rows(5)
                        .desired_width(f32::INFINITY)
                        .hint_text(tr("Anything to remember: settings that worked, the customer, the next batch…")),
                )
                .changed()
            {
                app.rev += 1;
            }
            ui.add_space(6.0);
            ui.label(
                RichText::new(tr(
                    "A project file (.beamistry) keeps the design with its images and text, the layers, guides, the material and its settings, the machine, where the job goes on the bed, the view and these notes.",
                ))
                .small()
                .color(theme::muted()),
            );
        }));
    if !open {
        app.project_info_open = false;
    }
}
