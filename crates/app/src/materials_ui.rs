// SPDX-License-Identifier: GPL-3.0-or-later
//! The user's materials: the Material step, the editor window, and the
//! slicer-style material bar in Design.

use egui::{vec2, DragValue, RichText, Ui};
use openlaser_core::materials::{self, OpSettings, UserMaterial};
use openlaser_core::Operation;

use crate::app::{App, Phase};
use crate::i18n::{tf, tr};
use crate::theme;

/// The table of Cut / Score / Engrave settings. Returns true if anything
/// changed.
pub fn op_table(ui: &mut Ui, id: &str, m: &mut UserMaterial, compact: bool) -> bool {
    let mut changed = false;
    egui::Grid::new(id)
        .num_columns(6)
        .spacing(vec2(if compact { 6.0 } else { 14.0 }, 6.0))
        .show(ui, |ui| {
            for h in ["", "Power", "Speed", "Passes", "Interval"] {
                ui.label(RichText::new(tr(h)).color(theme::muted()).size(11.5));
            }
            ui.end_row();
            for op in Operation::ALL {
                let o: &mut OpSettings = m.op_mut(op);
                changed |= ui
                    .checkbox(&mut o.enabled, tr(op.label()))
                    .on_hover_text(tr("Untick if this material can't be used for this"))
                    .changed();
                ui.add_enabled_ui(o.enabled, |ui| {
                    changed |= ui
                        .add(
                            DragValue::new(&mut o.power_pct)
                                .range(0.1..=100.0)
                                .speed(0.5)
                                .suffix(" %"),
                        )
                        .changed();
                });
                ui.add_enabled_ui(o.enabled, |ui| {
                    changed |= ui
                        .add(
                            DragValue::new(&mut o.speed_mm_min)
                                .range(1.0..=60_000.0)
                                .speed(10.0)
                                .suffix(if compact { "" } else { " mm/min" }),
                        )
                        .on_hover_text("mm/min")
                        .changed();
                });
                ui.add_enabled_ui(o.enabled, |ui| {
                    changed |= ui
                        .add(DragValue::new(&mut o.passes).range(1..=50))
                        .changed();
                });
                ui.add_enabled_ui(o.enabled && op == Operation::Engrave, |ui| {
                    if op == Operation::Engrave {
                        changed |= ui
                            .add(
                                DragValue::new(&mut o.interval_mm)
                                    .range(0.01..=2.0)
                                    .speed(0.005)
                                    .suffix(" mm"),
                            )
                            .on_hover_text(tr("Distance between fill lines"))
                            .changed();
                    } else {
                        ui.label("");
                    }
                });
                ui.end_row();
            }
        });
    changed
}

/// Name, thickness, notes and the settings table.
fn editor(ui: &mut Ui, m: &mut UserMaterial) {
    egui::Grid::new("mat-edit-head")
        .num_columns(2)
        .spacing(vec2(12.0, 8.0))
        .show(ui, |ui| {
            let l = ui.label(tr("Name"));
            ui.add(
                egui::TextEdit::singleline(&mut m.name)
                    .hint_text(tr("e.g. Birch plywood 3 mm"))
                    .desired_width(260.0),
            )
            .labelled_by(l.id);
            ui.end_row();
            let l = ui.label(tr("Thickness"));
            ui.add(
                DragValue::new(&mut m.thickness_mm)
                    .range(0.0..=100.0)
                    .speed(0.1)
                    .suffix(" mm"),
            )
            .labelled_by(l.id)
            .on_hover_text(tr(
                "Usual thickness. Can be changed for each job; the focus height follows it.",
            ));
            ui.end_row();
            let l = ui.label(tr("Notes"));
            ui.add(
                egui::TextEdit::multiline(&mut m.notes)
                    .desired_rows(2)
                    .desired_width(260.0)
                    .hint_text(tr("Supplier, lens, air assist, results…")),
            )
            .labelled_by(l.id);
            ui.end_row();
        });
    ui.add_space(8.0);
    op_table(ui, "mat-edit-ops", m, false);
}

/// The create / edit window.
pub fn editor_window(app: &mut App, ctx: &egui::Context) {
    let Some((mut m, is_new)) = app.material_edit.take() else {
        return;
    };
    let mut open = true;
    let mut save = false;
    let mut delete = false;
    egui::Window::new(if is_new {
        tr("New material")
    } else {
        tr("Edit material")
    })
    .open(&mut open)
    .collapsible(false)
    .resizable(false)
    .pivot(egui::Align2::CENTER_CENTER)
    .default_pos(ctx.content_rect().center())
    .show(ctx, |ui| {
        editor(ui, &mut m);
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            if ui
                .add_enabled(!m.name.trim().is_empty(), theme::primary_button(tr("Save")))
                .on_disabled_hover_text(tr("Give it a name first"))
                .clicked()
            {
                save = true;
            }
            if !is_new && ui.button(tr("Delete")).clicked() {
                delete = true;
            }
        });
    });
    if save {
        m.name = m.name.trim().to_string();
        match app.settings.materials.iter_mut().find(|x| x.id == m.id) {
            Some(x) => *x = m.clone(),
            None => app.settings.materials.push(m.clone()),
        }
        // Keep Design's copy in step if this is the chosen material.
        if app.material_draft.as_ref().is_some_and(|d| d.id == m.id) {
            app.material_draft = Some(m.clone());
        }
        if let Some(c) = app.doc.material.as_mut().filter(|c| c.id == m.id) {
            c.name = m.name.clone();
        }
        app.info(tf("Saved {}", &[&m.name]));
    } else if delete {
        app.settings.materials.retain(|x| x.id != m.id);
        app.info(tf("Deleted {}", &[&m.name]));
    } else if open {
        app.material_edit = Some((m, is_new));
    }
}

fn import(app: &mut App) {
    let Some(path) = rfd::FileDialog::new()
        .add_filter(tr("OpenLaser materials"), &["olmat", "json"])
        .pick_file()
    else {
        return;
    };
    match std::fs::read_to_string(&path)
        .map_err(|e| e.to_string())
        .and_then(|t| materials::import(&t, &app.settings.materials))
    {
        Ok(list) => {
            let n = list.len();
            app.settings.materials.extend(list);
            app.info(tf("Imported {} materials", &[&n]));
        }
        Err(e) => app.error(tf("Could not import: {}", &[&e])),
    }
}

fn export(app: &mut App) {
    if app.settings.materials.is_empty() {
        return;
    }
    let Some(path) = rfd::FileDialog::new()
        .add_filter(tr("OpenLaser materials"), &["olmat"])
        .set_file_name("materials.olmat")
        .save_file()
    else {
        return;
    };
    match std::fs::write(&path, materials::export(&app.settings.materials)) {
        Ok(()) => app.info(tr("Materials exported")),
        Err(e) => app.error(tf("Could not write the file: {}", &[&e])),
    }
}

/// The Material step: the user's materials, create, import and export.
pub fn page(app: &mut App, ui: &mut Ui) {
    ui.heading(RichText::new(tr("What are you working with?")).size(22.0));
    ui.label(
        RichText::new(tr(
            "Your materials, with the settings you found for them. Create one for each material \
             (and thickness) you use. Choosing one fills in every layer; you can still change \
             each layer in Design.",
        ))
        .color(theme::muted()),
    );
    ui.add_space(10.0);
    ui.horizontal(|ui| {
        if ui.add(theme::primary_button(tr("+ Create new"))).clicked() {
            app.material_edit = Some((
                UserMaterial {
                    name: String::new(),
                    ..Default::default()
                },
                true,
            ));
        }
        if ui.button(tr("Import…")).clicked() {
            import(app);
        }
        if ui
            .add_enabled(
                !app.settings.materials.is_empty(),
                egui::Button::new(tr("Export…")),
            )
            .on_hover_text(tr(
                "Save all your materials to a file, to back them up or share them",
            ))
            .clicked()
        {
            export(app);
        }
    });
    ui.add_space(10.0);

    if app.settings.materials.is_empty() {
        theme::card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(tr("No materials yet")).strong());
            ui.label(
                RichText::new(tr(
                    "Create your first one with + Create new. Tip: Tools › Material test grid helps \
                     find the right power and speed.",
                ))
                .color(theme::muted()),
            );
        });
    }

    let chosen = app.doc.material.as_ref().map(|m| m.id.clone());
    let mats = app.settings.materials.clone();
    let mut pick = None;
    for m in &mats {
        let selected = chosen.as_deref() == Some(&m.id);
        let frame = if selected {
            theme::card().stroke(egui::Stroke::new(1.5, theme::accent()))
        } else {
            theme::card()
        };
        frame.show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(RichText::new(&m.name).strong().size(15.0));
                    let ops: Vec<String> = Operation::ALL
                        .iter()
                        .filter_map(|&op| {
                            let o = m.op(op);
                            o.enabled.then(|| {
                                format!(
                                    "{} {:.0} % · {:.0} mm/min{}",
                                    tr(op.label()),
                                    o.power_pct,
                                    o.speed_mm_min,
                                    if o.passes > 1 {
                                        format!(" · ×{}", o.passes)
                                    } else {
                                        String::new()
                                    }
                                )
                            })
                        })
                        .collect();
                    ui.label(
                        RichText::new(format!("{} mm   {}", m.thickness_mm, ops.join("    ")))
                            .color(theme::muted())
                            .size(12.0),
                    );
                    if !m.notes.trim().is_empty() {
                        ui.label(
                            RichText::new(m.notes.trim())
                                .color(theme::muted())
                                .size(12.0)
                                .italics(),
                        );
                    }
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if selected {
                        ui.label(RichText::new(tr("In use")).color(theme::accent()).strong());
                    } else if ui.add(theme::primary_button(tr("Use"))).clicked() {
                        pick = Some(m.clone());
                    }
                    if ui.button(tr("Edit")).clicked() {
                        app.material_edit = Some((m.clone(), false));
                    }
                    if ui
                        .button(tr("Duplicate"))
                        .on_hover_text(tr("A copy to start a similar material from"))
                        .clicked()
                    {
                        let mut c = m.clone();
                        c.id = materials::new_id();
                        c.name = tf("{} (copy)", &[&m.name]);
                        app.material_edit = Some((c, true));
                    }
                });
            });
        });
        ui.add_space(6.0);
    }
    if let Some(m) = pick {
        let t = m.thickness_mm;
        app.apply_material(&m, t);
    }

    // Thickness for this job.
    if app.doc.material.is_some() {
        ui.add_space(6.0);
        let mut t = app.thickness();
        ui.horizontal(|ui| {
            let l = ui.label(tr("Thickness for this job"));
            if ui
                .add(
                    DragValue::new(&mut t)
                        .range(0.0..=100.0)
                        .speed(0.1)
                        .suffix(" mm"),
                )
                .labelled_by(l.id)
                .changed()
            {
                app.set_thickness(t);
            }
            if ui
                .button(tr("No material"))
                .on_hover_text(tr("Set each layer by hand"))
                .clicked()
            {
                app.checkpoint();
                app.doc.material = None;
                app.material_draft = None;
                app.touched();
            }
        });
    }

    ui.add_space(16.0);
    if ui
        .add(theme::primary_button(tr("Continue: design ›")))
        .clicked()
    {
        crate::workflow::go(app, Phase::Design);
    }
}

/// The material bar at the top of Design's layer panel, like a slicer's
/// filament profile: choose, edit inline, Save / Revert / Save as new.
pub fn design_bar(app: &mut App, ui: &mut Ui) {
    theme::section_label(ui, tr("Material"));
    theme::card().show(ui, |ui| {
        ui.set_width(ui.available_width());
        let mats = app.settings.materials.clone();
        let current = app
            .doc
            .material
            .as_ref()
            .map(|m| (m.id.clone(), m.name.clone()));
        let modified = app.material_modified();
        ui.horizontal(|ui| {
            let text = match &current {
                Some((_, n)) if modified => format!("{n} *"),
                Some((_, n)) => n.clone(),
                None => tr("None (set layers by hand)").to_string(),
            };
            let mut pick: Option<Option<UserMaterial>> = None;
            let combo = egui::ComboBox::from_id_salt("design-material")
                .selected_text(RichText::new(text).color(if modified {
                    theme::warn()
                } else {
                    theme::text()
                }))
                .width(200.0)
                .show_ui(ui, |ui| {
                    if ui
                        .selectable_label(current.is_none(), tr("None (set layers by hand)"))
                        .clicked()
                    {
                        pick = Some(None);
                    }
                    for m in &mats {
                        let on = current.as_ref().is_some_and(|(id, _)| *id == m.id);
                        if ui.selectable_label(on, &m.name).clicked() {
                            pick = Some(Some(m.clone()));
                        }
                    }
                    ui.separator();
                    if ui.button(tr("+ Create new")).clicked() {
                        app.material_edit = Some((
                            UserMaterial {
                                name: String::new(),
                                ..Default::default()
                            },
                            true,
                        ));
                    }
                });
            combo.response.widget_info(|| {
                egui::WidgetInfo::labeled(egui::Role::ComboBox, true, tr("Material"))
            });

            match pick {
                Some(Some(m)) => {
                    let t = m.thickness_mm;
                    app.apply_material(&m, t);
                }
                Some(None) => {
                    app.checkpoint();
                    app.doc.material = None;
                    app.material_draft = None;
                    app.touched();
                }
                None => {}
            }
            if current.is_some() {
                let mut t = app.thickness();
                if ui
                    .add(
                        DragValue::new(&mut t)
                            .range(0.0..=100.0)
                            .speed(0.1)
                            .suffix(" mm"),
                    )
                    .on_hover_text(tr("Material thickness for this job"))
                    .changed()
                {
                    app.set_thickness(t);
                }
            }
        });
        if current.is_none() {
            if mats.is_empty() {
                ui.label(
                    RichText::new(tr("No materials yet. Create one to reuse your settings."))
                        .color(theme::muted())
                        .size(12.0),
                );
            }
            return;
        }
        // Make sure there's a draft to edit.
        if app.material_draft.as_ref().map(|d| &d.id) != current.as_ref().map(|c| &c.0) {
            app.material_draft = app.saved_material().cloned();
        }
        let Some(mut draft) = app.material_draft.clone() else {
            ui.label(
                RichText::new(tr("This project's material isn't in your library."))
                    .color(theme::warn()),
            );
            return;
        };
        egui::CollapsingHeader::new(tr("Settings"))
            .id_salt("design-material-settings")
            .default_open(true)
            .show(ui, |ui| {
                if op_table(ui, "design-mat-ops", &mut draft, true) {
                    app.material_draft = Some(draft.clone());
                }
            });
        if modified {
            ui.horizontal(|ui| {
                ui.label(RichText::new(tr("Modified")).color(theme::warn()).strong());
                if ui
                    .add(theme::primary_button(tr("Save")))
                    .on_hover_text(tr("Save these settings to the material"))
                    .clicked()
                {
                    app.save_material_draft();
                }
                if ui.button(tr("Revert")).clicked() {
                    app.revert_material_draft();
                }
                if ui
                    .button(tr("Save as new…"))
                    .on_hover_text(tr(
                        "Keep the original as it was and save these settings as a new material",
                    ))
                    .clicked()
                {
                    // The project switches to the new one; rename it in the editor.
                    app.save_material_draft_as(tf("{} (copy)", &[&draft.name]));
                    if let Some(m) = app.material() {
                        app.material_edit = Some((m, false));
                    }
                }
            });
        }
        ui.horizontal(|ui| {
            if ui
                .small_button(tr("Apply to all layers"))
                .on_hover_text(tr("Fill layers engrave, line layers cut (or score)"))
                .clicked()
            {
                let t = app.thickness();
                app.apply_material(&draft, t);
            }
            if ui.small_button(tr("Edit…")).clicked() {
                app.material_edit = Some((draft.clone(), false));
            }
        });
    });
}
