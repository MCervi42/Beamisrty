// SPDX-License-Identifier: AGPL-3.0-or-later
//! Project templates (a starting layout, layers and settings you reuse) and
//! exporting designs as SVG or DXF.

use std::path::PathBuf;

use beamistry_core::Document;
use egui::RichText;

use crate::app::App;
use crate::i18n::{tf, tr};
use crate::theme;

/// Where templates are kept: Beamistry's data folder.
pub fn dir() -> Option<PathBuf> {
    let d = eframe::storage_dir("Beamistry")?.join("templates");
    std::fs::create_dir_all(&d).ok()?;
    Some(d)
}

/// Template names, sorted.
pub fn list() -> Vec<String> {
    let Some(d) = dir() else { return Vec::new() };
    let mut out: Vec<String> = std::fs::read_dir(d)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let p = e.path();
            if p.extension()? != beamistry_core::PROJECT_EXTENSION {
                return None;
            }
            Some(p.file_stem()?.to_string_lossy().into_owned())
        })
        .collect();
    out.sort_by_key(|s| s.to_lowercase());
    out
}

fn file_name(name: &str) -> String {
    name.chars()
        .map(|c| {
            if c.is_alphanumeric() || " -_".contains(c) {
                c
            } else {
                '_'
            }
        })
        .collect::<String>()
        .trim()
        .to_string()
}

pub fn save(app: &mut App, name: &str) {
    let name = file_name(name);
    if name.is_empty() {
        return app.error(tr("Give the template a name."));
    }
    let Some(d) = dir() else {
        return app.error(tr("Couldn't find a folder for templates."));
    };
    let path = d.join(format!("{name}.{}", beamistry_core::PROJECT_EXTENSION));
    match app
        .doc
        .to_json()
        .map_err(|e| e.to_string())
        .and_then(|j| std::fs::write(&path, j).map_err(|e| e.to_string()))
    {
        Ok(()) => app.info(tf("Saved as template \"{}\".", &[&name])),
        Err(e) => app.error(format!("{}: {e}", tr("Couldn't save the template"))),
    }
}

/// Starts a new, unsaved project from a template.
pub fn open(app: &mut App, name: &str) {
    let Some(d) = dir() else { return };
    let path = d.join(format!("{name}.{}", beamistry_core::PROJECT_EXTENSION));
    match std::fs::read_to_string(&path)
        .map_err(|e| e.to_string())
        .and_then(|t| Document::from_json(&t).map_err(|e| e.to_string()))
    {
        Ok(doc) => {
            app.new_project();
            app.doc = doc;
            app.rev += 1;
            app.saved_rev = app.rev;
            app.canvas.fit_requested = true;
            app.info(tf("New project from \"{}\".", &[&name]));
        }
        Err(e) => app.error(format!("{}: {e}", tr("Couldn't open the template"))),
    }
}

pub fn delete(app: &mut App, name: &str) {
    if let Some(d) = dir() {
        let _ =
            std::fs::remove_file(d.join(format!("{name}.{}", beamistry_core::PROJECT_EXTENSION)));
        app.info(tf("Template \"{}\" deleted.", &[&name]));
    }
}

/// The "Save as template" name box.
pub fn window(app: &mut App, ctx: &egui::Context) {
    let Some(mut name) = app.template_name.take() else {
        return;
    };
    let mut open = true;
    let mut go = false;
    crate::theme::dialog(ctx, tr("Save as template"))
        .open(&mut open)
        .pivot(egui::Align2::CENTER_CENTER)
        .default_pos(ctx.content_rect().center())
        .collapsible(false)
        .resizable(false)
        .show(ctx, |ui| crate::theme::fit_body(ui, |ui| {
            ui.label(RichText::new(tr("Saves the layers, their settings, the material and any shapes, to start new projects from.")).color(theme::muted()));
            ui.add_space(6.0);
            let r = ui.add(egui::TextEdit::singleline(&mut name).hint_text(tr("e.g. Coasters 3 mm birch")).desired_width(280.0));
            r.request_focus();
            go = ui.add(theme::primary_button(tr("Save template"))).clicked()
                || (r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)));
        }));
    if go {
        save(app, &name);
        return;
    }
    if open {
        app.template_name = Some(name);
    }
}

/// Saves the design as SVG or DXF.
pub fn export(app: &mut App, dxf: bool) {
    if app.doc.shape_count() == 0 {
        return app.error(tr("Nothing to export: the design is empty."));
    }
    let (ext, label) = if dxf { ("dxf", "DXF") } else { ("svg", "SVG") };
    let Some(path) = rfd::FileDialog::new()
        .add_filter(label, &[ext])
        .set_file_name(format!("{}.{ext}", app.job_name()))
        .save_file()
    else {
        return;
    };
    let (text, skipped) = if dxf {
        beamistry_core::export::to_dxf(&app.doc)
    } else {
        let p = app.settings.profile();
        beamistry_core::export::to_svg(&app.doc, Some((p.bed_width_mm, p.bed_height_mm)))
    };
    match std::fs::write(&path, text) {
        Ok(()) if skipped.images > 0 => app.info(tf(
            "Saved. {} images were left out: only vectors are exported.",
            &[&skipped.images],
        )),
        Ok(()) => app.info(tf("Saved as {}.", &[&label])),
        Err(e) => app.error(format!("Could not write the file: {e}")),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn template_names_are_safe() {
        assert_eq!(super::file_name(" Box/3mm: birch "), "Box_3mm_ birch");
    }
}
