// SPDX-License-Identifier: AGPL-3.0-or-later
//! The user's materials: the Material step, the editor window, and the
//! slicer-style material bar in Design.

use beamistry_core::materials::{self, UserMaterial};
use beamistry_core::{AirMode, LayerMode, MaterialOp, OutputLevel};
use egui::{vec2, RichText, Ui};

use crate::app::{App, Phase};
use crate::help::{self, Explain};
use crate::i18n::{tf, tr};
use crate::theme;

/// The compact table of a material's operations (Design's material bar).
/// Returns true if anything changed.
pub fn op_table(ui: &mut Ui, id: &str, m: &mut UserMaterial, compact: bool) -> bool {
    let mut changed = false;
    egui::Grid::new(id)
        .num_columns(5)
        .spacing(vec2(if compact { 6.0 } else { 14.0 }, 6.0))
        .show(ui, |ui| {
            for (h, topic) in [
                ("", ""),
                ("Power", "power"),
                ("Speed", "speed"),
                ("Passes", "passes"),
                ("Interval", "interval"),
            ] {
                ui.label(RichText::new(tr(h)).color(theme::muted()).size(11.5))
                    .explain(topic);
            }
            ui.end_row();
            for (k, o) in m.ops.iter_mut().enumerate() {
                changed |= ui
                    .checkbox(&mut o.enabled, o.name.as_str())
                    .on_hover_text(format!("{} · {}", tr(o.mode.label()), o.summary()))
                    .changed();
                ui.add_enabled_ui(o.enabled, |ui| {
                    changed |= ui
                        .add(
                            crate::calc::drag(&mut o.power_pct)
                                .range(0.1..=100.0)
                                .speed(0.5)
                                .suffix(" %"),
                        )
                        .changed();
                });
                ui.add_enabled_ui(o.enabled, |ui| {
                    changed |= ui
                        .add(
                            crate::calc::drag(&mut o.speed_mm_min)
                                .range(1.0..=60_000.0)
                                .speed(10.0)
                                .suffix(if compact { "" } else { " mm/min" }),
                        )
                        .on_hover_text("mm/min")
                        .changed();
                });
                ui.add_enabled_ui(o.enabled, |ui| {
                    changed |= ui
                        .add(crate::calc::drag(&mut o.passes).range(1..=50))
                        .changed();
                });
                ui.add_enabled_ui(o.enabled && o.mode == LayerMode::Fill, |ui| {
                    if o.mode == LayerMode::Fill {
                        changed |= ui
                            .add(
                                crate::calc::drag(&mut o.interval_mm)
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
                let _ = k;
                ui.end_row();
            }
        });
    changed
}

enum OpAction {
    Up(usize),
    Down(usize),
    Duplicate(usize),
    Delete(usize),
}

/// One operation as a card with everything it sets.
fn op_card(
    ui: &mut Ui,
    k: usize,
    n: usize,
    o: &mut MaterialOp,
    devices: &[String],
) -> Option<OpAction> {
    let mut act = None;
    let frame = if o.enabled {
        theme::card()
    } else {
        theme::card().fill(theme::panel())
    };
    frame.show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            ui.checkbox(&mut o.enabled, "").on_hover_text(tr("Untick if this material can't be worked this way"));
            ui.add(egui::TextEdit::singleline(&mut o.name).desired_width(150.0).font(egui::TextStyle::Heading).id_salt(("opname", k)));
            ui.selectable_value(&mut o.mode, LayerMode::Line, tr("Line")).on_hover_text(tr("Follows outlines: cutting, scoring, marking"));
            ui.selectable_value(&mut o.mode, LayerMode::Fill, tr("Fill")).on_hover_text(tr("Fills areas line by line: engraving, polishing"));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .small_button(tr("Delete"))
                    .on_hover_text(tr("Remove this operation from the material"))
                    .clicked()
                {
                    act = Some(OpAction::Delete(k));
                }
                if ui.small_button(tr("Duplicate")).clicked() {
                    act = Some(OpAction::Duplicate(k));
                }
                if crate::icons::mini(ui, crate::icons::Icon::Arrow(270), k + 1 < n, tr("Move down")).clicked() {
                    act = Some(OpAction::Down(k));
                }
                if crate::icons::mini(ui, crate::icons::Icon::Arrow(90), k > 0, tr("Move up")).clicked() {
                    act = Some(OpAction::Up(k));
                }
            });
        });
        if !o.enabled {
            return;
        }
        egui::Grid::new(("op-grid", k)).num_columns(4).spacing(vec2(12.0, 6.0)).show(ui, |ui| {
            let l = help::label(ui, tr("Power"), "power");
            ui.add(crate::calc::drag(&mut o.power_pct).range(0.1..=100.0).speed(0.5).suffix(" %")).labelled_by(l.id).explain("power");
            let l = help::label(ui, tr("Speed"), "speed");
            ui.add(crate::calc::drag(&mut o.speed_mm_min).range(1.0..=60_000.0).speed(10.0).suffix(" mm/min")).labelled_by(l.id).explain("speed");
            ui.end_row();
            let l = help::label(ui, tr("Passes"), "passes");
            ui.add(crate::calc::drag(&mut o.passes).range(1..=50)).labelled_by(l.id).explain("passes");
            if o.mode == LayerMode::Fill {
                let l = help::label(ui, tr("Interval"), "interval");
                ui.add(crate::calc::drag(&mut o.interval_mm).range(0.01..=2.0).speed(0.005).suffix(" mm"))
                    .labelled_by(l.id)
                    .explain("interval");
            } else {
                let l = help::label(ui, tr("Kerf"), "kerf");
                ui.add(crate::calc::drag(&mut o.kerf_mm).range(0.0..=2.0).speed(0.005).max_decimals(3).suffix(" mm"))
                    .labelled_by(l.id)
                    .explain("kerf");
            }
            ui.end_row();
            let l = help::label(ui, tr("Focus offset"), "focus_offset");
            ui.add(crate::calc::drag(&mut o.z_offset_mm).range(-20.0..=40.0).speed(0.1).suffix(" mm"))
                .labelled_by(l.id)
                .explain("focus_offset");
            help::label(ui, tr("Air assist"), "air");
            ui.horizontal_wrapped(|ui| {
                ui.selectable_value(&mut o.air, AirMode::Machine, tr("As set"));
                ui.selectable_value(&mut o.air, AirMode::On, tr("On")).explain("air");
                ui.selectable_value(&mut o.air, AirMode::Off, tr("Off")).explain("air");
            });
            ui.end_row();
        });
        egui::CollapsingHeader::new(if o.mode == LayerMode::Fill {
            tr("Fill direction, cross-hatch, overscan…")
        } else {
            tr("Line width, tabs, lead-in, order…")
        })
        .id_salt(("op-more", k))
        .show(ui, |ui| {
            egui::Grid::new(("op-more-grid", k)).num_columns(2).spacing(vec2(12.0, 6.0)).show(ui, |ui| {
                if o.mode == LayerMode::Fill {
                    crate::layer_opts::fill_rows(ui, &mut o.fill);
                } else {
                    crate::layer_opts::cut_rows(ui, &format!("op{k}"), &mut o.cut, false);
                }
            });
        });
        // Fans, lights, pumps: any device at a level.
        let mut remove = None;
        for (j, out) in o.outputs.iter_mut().enumerate() {
            ui.horizontal(|ui| {
                ui.label(RichText::new(tr("Device")).color(theme::muted()));
                egui::ComboBox::from_id_salt(("op-dev", k, j))
                    .selected_text(if out.device.is_empty() { tr("Choose…").to_string() } else { out.device.clone() })
                    .width(140.0)
                    .show_ui(ui, |ui| {
                        for d in devices {
                            ui.selectable_value(&mut out.device, d.clone(), d);
                        }
                    });
                ui.add(egui::Slider::new(&mut out.level_pct, 0.0..=100.0).suffix(" %"));
                if ui.small_button("×").on_hover_text(tr("Remove")).clicked() {
                    remove = Some(j);
                }
            });
        }
        if let Some(j) = remove {
            o.outputs.remove(j);
        }
        ui.horizontal_wrapped(|ui| {
            if devices.is_empty() {
                ui.label(RichText::new(tr("Fans, lights and pumps added in Settings › Devices can be set here, e.g. cooling at 60 %.")).small().color(theme::muted()));
            } else if ui
                .small_button(tr("+ Fan or device level"))
                .on_hover_text(tr("e.g. a cooling fan at 60 % while this runs; it goes back afterwards"))
                .clicked()
            {
                o.outputs.push(OutputLevel { device: devices[0].clone(), level_pct: 100.0 });
            }
        });
        ui.add_space(4.0);
        crate::follow_ui::editor(ui, ("op", k), &mut o.follow_ups, true);
        ui.add(
            egui::TextEdit::singleline(&mut o.notes)
                .hint_text(tr("Notes for this operation"))
                .desired_width(f32::INFINITY)
                .id_salt(("opnotes", k)),
        );
    });
    act
}

/// Name, thickness, notes and the operations.
fn editor(ui: &mut Ui, m: &mut UserMaterial, devices: &[String]) {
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
            let l = help::label(ui, tr("Thickness"), "thickness");
            ui.add(
                crate::calc::drag(&mut m.thickness_mm)
                    .range(0.0..=100.0)
                    .speed(0.1)
                    .suffix(" mm"),
            )
            .labelled_by(l.id)
            .explain("thickness");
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
    theme::section_label(ui, tr("Operations"));
    ui.label(RichText::new(tr("Each is a way of working this material, with its own settings. Name them as you like: Cut, Polish, Photo…")).small().color(theme::muted()));
    let n = m.ops.len();
    let mut act = None;
    // The operations scroll; the Save button below stays in view on a
    // small window.
    let ops_h = (ui.ctx().content_rect().height() - 420.0).clamp(140.0, 430.0);
    egui::ScrollArea::vertical()
        .max_height(ops_h)
        .id_salt("ops-scroll")
        .show(ui, |ui| {
            for k in 0..n {
                if let Some(a) = op_card(ui, k, n, &mut m.ops[k], devices) {
                    act = Some(a);
                }
                ui.add_space(4.0);
            }
        });
    match act {
        Some(OpAction::Up(k)) if k > 0 => m.ops.swap(k, k - 1),
        Some(OpAction::Down(k)) if k + 1 < n => m.ops.swap(k, k + 1),
        Some(OpAction::Duplicate(k)) => {
            let mut c = m.ops[k].clone();
            c.id = materials::new_id();
            c.name = tf("{} (copy)", &[&c.name]);
            m.ops.insert(k + 1, c);
        }
        Some(OpAction::Delete(k)) => {
            m.ops.remove(k);
        }
        _ => {}
    }
    ui.menu_button(tr("+ Add operation"), |ui| {
        for (p, name) in MaterialOp::presets()
            .into_iter()
            .zip(MaterialOp::PRESET_NAMES)
        {
            if ui.button(tr(name)).on_hover_text(p.summary()).clicked() {
                let mut op = p.clone();
                op.name = tr(name).to_string();
                m.ops.push(op);
                ui.close();
            }
        }
    });
}

/// The create / edit window.
pub fn editor_window(app: &mut App, ctx: &egui::Context) {
    let Some((mut m, is_new)) = app.material_edit.take() else {
        return;
    };
    let mut open = true;
    let mut save = false;
    let mut delete = false;
    let devices: Vec<String> = app
        .settings
        .profile()
        .devices
        .iter()
        .map(|d| d.name.clone())
        .collect();
    crate::theme::window(
        ctx,
        if is_new {
            tr("New material")
        } else {
            tr("Edit material")
        },
    )
    .open(&mut open)
    .vscroll(false)
    .collapsible(false)
    .resizable(false)
    .pivot(egui::Align2::CENTER_CENTER)
    .default_pos(ctx.content_rect().center())
    .show(ctx, |ui| {
        ui.set_width(crate::theme::fit_width(ui.ctx(), 560.0));
        editor(ui, &mut m, &devices);
        ui.add_space(10.0);
        ui.horizontal_wrapped(|ui| {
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
        .add_filter(tr("Beamistry materials"), &["beammat", "olmat", "json"])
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
        .add_filter(tr("Beamistry materials"), &["beammat"])
        .set_file_name("materials.beammat")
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
    ui.horizontal_wrapped(|ui| {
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
            theme::card_active()
        } else {
            theme::card()
        };
        frame.show(ui, |ui| {
            ui.set_width(ui.available_width());
            // Buttons first (right), so a long name or summary never runs
            // under them: the text takes what's left.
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
                ui.add_space(8.0);
                ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                    ui.add(egui::Label::new(RichText::new(&m.name).strong().size(15.0)).truncate());
                    let ops: Vec<String> = m
                        .ops
                        .iter()
                        .filter(|o| o.enabled)
                        .map(|o| format!("{} {}", o.name, o.summary()))
                        .collect();
                    ui.add(
                        egui::Label::new(
                            RichText::new(format!("{} mm   {}", m.thickness_mm, ops.join("    ")))
                                .color(theme::muted())
                                .size(12.0),
                        )
                        .wrap(),
                    );
                    if !m.notes.trim().is_empty() {
                        ui.add(
                            egui::Label::new(
                                RichText::new(m.notes.trim())
                                    .color(theme::muted())
                                    .size(12.0)
                                    .italics(),
                            )
                            .truncate(),
                        );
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
        ui.horizontal_wrapped(|ui| {
            let l = help::label(ui, tr("Thickness for this job"), "thickness");
            if ui
                .add(
                    crate::calc::drag(&mut t)
                        .range(0.0..=100.0)
                        .speed(0.1)
                        .suffix(" mm"),
                )
                .labelled_by(l.id)
                .explain("thickness")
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
            // ComboBox::width is only a minimum: cap the room so a long
            // name is cut short instead of widening the panel.
            let combo_w = (ui.available_width() - 110.0).clamp(90.0, 380.0);
            let combo = ui
                .scope(|ui| {
                    ui.set_max_width(combo_w);
                    egui::ComboBox::from_id_salt("design-material")
                        .selected_text(RichText::new(text).color(if modified {
                            theme::warn()
                        } else {
                            theme::text()
                        }))
                        .width(combo_w)
                        .truncate()
                        .show_ui(ui, |ui| {
                            if ui
                                .selectable_label(
                                    current.is_none(),
                                    tr("None (set layers by hand)"),
                                )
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
                        })
                })
                .inner;
            combo.response.widget_info(|| {
                egui::WidgetInfo::labeled(egui::Role::ComboBox, true, tr("Material"))
            });
            if let Some((_, n)) = &current {
                combo.response.clone().on_hover_text(n);
            }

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
                        crate::calc::drag(&mut t)
                            .range(0.0..=100.0)
                            .speed(0.1)
                            .suffix(" mm"),
                    )
                    .explain("thickness")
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
            ui.horizontal_wrapped(|ui| {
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
        ui.horizontal_wrapped(|ui| {
            if ui
                .small_button(tr("Apply to all layers"))
                .on_hover_text(tr(
                    "Each layer gets its operation (or, for new layers: Fill engraves, Line cuts)",
                ))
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
