// SPDX-License-Identifier: GPL-3.0-or-later
//! Everything around the canvas: menus, toolbar, side panels, dialogs.

use egui::{
    vec2, Align, CornerRadius, DragValue, Key, KeyboardShortcut, Layout, Margin, Modifiers,
    RichText, Sense, Stroke, StrokeKind, Ui, Vec2,
};
use kurbo::Affine;
use openlaser_core::{LayerMode, PALETTE};
use std::time::{Duration, Instant};

use crate::app::{App, Link, Tool};
use crate::icons::{self, Icon};
use crate::theme;

fn shortcut_text(ui: &Ui, mods: Modifiers, key: Key) -> String {
    ui.ctx().format_shortcut(&KeyboardShortcut::new(mods, key))
}

fn menu_item(ui: &mut Ui, label: &str, shortcut: Option<(Modifiers, Key)>, enabled: bool) -> bool {
    let mut b = egui::Button::new(label);
    if let Some((m, k)) = shortcut {
        b = b.shortcut_text(shortcut_text(ui, m, k));
    }
    ui.add_enabled(enabled, b).clicked()
}

// ---- top ------------------------------------------------------------------

pub fn menu_bar(app: &mut App, ui: &mut Ui) {
    let cmd = Modifiers::COMMAND;
    let cmd_shift = Modifiers::COMMAND | Modifiers::SHIFT;
    egui::Panel::top("menu")
        .frame(
            egui::Frame::new()
                .fill(theme::bg())
                .inner_margin(Margin::symmetric(8, 4)),
        )
        .show(ui, |ui| {
            egui::MenuBar::new().ui(ui, |ui| {
                ui.label(RichText::new("OpenLaser").strong().color(theme::accent()));
                ui.add_space(8.0);
                ui.menu_button("File", |ui| {
                    if menu_item(ui, "New project", None, true) {
                        app.new_project();
                    }
                    if menu_item(ui, "Open project…", Some((cmd, Key::O)), true) {
                        app.open_project();
                    }
                    if menu_item(ui, "Save project", Some((cmd, Key::S)), true) {
                        app.save_project(false);
                    }
                    if menu_item(ui, "Save project as…", Some((cmd_shift, Key::S)), true) {
                        app.save_project(true);
                    }
                    ui.separator();
                    if menu_item(ui, "Import…", Some((cmd, Key::I)), true) {
                        app.import();
                    }
                    if menu_item(ui, "Import PCB (Gerber)…", None, true) {
                        app.pcb = Some(Default::default());
                    }
                    if menu_item(ui, "Export G-code…", Some((cmd, Key::E)), true) {
                        app.export_gcode();
                    }
                });
                ui.menu_button("Edit", |ui| {
                    let can_undo = app.history.can_undo();
                    let can_redo = app.history.can_redo();
                    let has_sel = !app.selection.is_empty();
                    if menu_item(ui, "Undo", Some((cmd, Key::Z)), can_undo) {
                        app.undo();
                    }
                    if menu_item(ui, "Redo", Some((cmd_shift, Key::Z)), can_redo) {
                        app.redo();
                    }
                    ui.separator();
                    if menu_item(ui, "Duplicate", Some((cmd, Key::D)), has_sel) {
                        app.duplicate_selection();
                    }
                    if menu_item(ui, "Delete", Some((Modifiers::NONE, Key::Delete)), has_sel) {
                        app.delete_selection();
                    }
                    if menu_item(ui, "Select all", Some((cmd, Key::A)), true) {
                        app.selection = app.doc.shape_ids();
                    }
                });
                ui.menu_button("Arrange", |ui| {
                    let has_sel = !app.selection.is_empty();
                    if menu_item(ui, "Rotate 90° clockwise", None, has_sel) {
                        app.transform_selection_about_center(Affine::rotate(
                            -std::f64::consts::FRAC_PI_2,
                        ));
                    }
                    if menu_item(ui, "Rotate 90° counter-clockwise", None, has_sel) {
                        app.transform_selection_about_center(Affine::rotate(
                            std::f64::consts::FRAC_PI_2,
                        ));
                    }
                    if menu_item(ui, "Flip horizontal", None, has_sel) {
                        app.transform_selection_about_center(Affine::FLIP_X);
                    }
                    if menu_item(ui, "Flip vertical", None, has_sel) {
                        app.transform_selection_about_center(Affine::FLIP_Y);
                    }
                    ui.separator();
                    if menu_item(ui, "Move to bed centre", None, has_sel) {
                        if let Some(b) = app.selection_bounds() {
                            let d = app.world_center_of_bed() - b.center();
                            app.transform_selection(Affine::translate(d));
                        }
                    }
                    if menu_item(ui, "Move to origin", None, has_sel) {
                        if let Some(b) = app.selection_bounds() {
                            app.transform_selection(Affine::translate((-b.x0, -b.y0)));
                        }
                    }
                });
                ui.menu_button("View", |ui| {
                    if menu_item(ui, "Zoom to fit", Some((Modifiers::NONE, Key::F)), true) {
                        app.canvas.fit_requested = true;
                    }
                    if menu_item(ui, "Toggle preview", Some((Modifiers::NONE, Key::P)), true) {
                        app.preview = !app.preview;
                    }
                });
                ui.menu_button("Tools", |ui| {
                    if menu_item(ui, "Material test grid…", None, true) {
                        app.tools = Some(crate::tools::ToolDialog::grid(app));
                    }
                    if menu_item(ui, "PCB dot-size test…", None, true) {
                        app.tools = Some(crate::tools::ToolDialog::dots());
                    }
                    let z = app.settings.profile().z.present;
                    if ui
                        .add_enabled(z, egui::Button::new("Focus test…"))
                        .on_disabled_hover_text(
                            "Needs a machine with a Z axis (Settings › Machine)",
                        )
                        .clicked()
                    {
                        app.tools = Some(crate::tools::ToolDialog::focus(app));
                    }
                    if menu_item(ui, "Raster speed test (Klipper)…", None, true) {
                        app.tools = Some(crate::tools::ToolDialog::raster());
                    }
                });
                if ui.button("Settings").clicked() {
                    app.settings_open = true;
                }
                ui.menu_button("Help", |ui| {
                    if menu_item(ui, "About OpenLaser", None, true) {
                        app.about_open = true;
                    }
                });

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    connection_pill(app, ui);
                });
            });
        });
}

fn connection_pill(app: &App, ui: &mut Ui) {
    let (dot, text) = match &app.link {
        Link::Disconnected => (theme::muted(), "Not connected".to_string()),
        Link::Connecting => (theme::warn(), "Connecting…".to_string()),
        Link::Connected(_) => {
            let state = if app.status.state.is_empty() {
                "Connected".to_string()
            } else {
                app.status.state.clone()
            };
            (theme::ok(), state)
        }
    };
    egui::Frame::new()
        .fill(theme::surface())
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::symmetric(10, 3))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(Vec2::splat(8.0), Sense::hover());
                ui.painter().circle_filled(r.center(), 4.0, dot);
                ui.label(RichText::new(text).size(12.0));
            });
        });
}

// ---- left -----------------------------------------------------------------

pub fn toolbar(app: &mut App, ui: &mut Ui) {
    egui::Panel::left("tools")
        .resizable(false)
        .exact_size(52.0)
        .frame(
            egui::Frame::new()
                .fill(theme::panel())
                .inner_margin(Margin::symmetric(8, 10))
                .stroke(Stroke::new(1.0, theme::border())),
        )
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 6.0;
            let size = 36.0;
            for (tool, icon, tip) in [
                (Tool::Select, Icon::Select, "Select and move (V)"),
                (Tool::Rect, Icon::Rect, "Rectangle (R)"),
                (Tool::Ellipse, Icon::Ellipse, "Ellipse (E)"),
            ] {
                if icons::button(ui, icon, app.tool == tool && !app.preview, size, tip).clicked() {
                    app.tool = tool;
                    app.preview = false;
                }
            }
            ui.add_space(4.0);
            ui.separator();
            ui.add_space(4.0);
            if icons::button(ui, Icon::Preview, app.preview, size, "Preview toolpath (P)").clicked()
            {
                app.preview = !app.preview;
            }
            if icons::button(ui, Icon::Fit, false, size, "Zoom to fit (F)").clicked() {
                app.canvas.fit_requested = true;
            }
        });
}

// ---- bottom ---------------------------------------------------------------

pub fn status_bar(app: &mut App, ui: &mut Ui) {
    egui::Panel::bottom("status")
        .frame(
            egui::Frame::new()
                .fill(theme::panel())
                .inner_margin(Margin::symmetric(10, 6))
                .stroke(Stroke::new(1.0, theme::border())),
        )
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                for color in PALETTE {
                    let current = app.current_color == color;
                    let (r, resp) = ui.allocate_exact_size(vec2(22.0, 22.0), Sense::click());
                    let p = ui.painter();
                    p.rect_filled(r.shrink(2.0), 4.0, theme::color32(color));
                    if current {
                        p.rect_stroke(r, 5.0, Stroke::new(2.0, theme::text()), StrokeKind::Inside);
                    } else if resp.hovered() {
                        p.rect_stroke(r, 5.0, Stroke::new(1.0, theme::muted()), StrokeKind::Inside);
                    }
                    let tip = if app.selection.is_empty() {
                        "Draw new shapes on this layer"
                    } else {
                        "Move the selection to this layer"
                    };
                    if resp.on_hover_text(tip).clicked() {
                        app.set_selection_color(color);
                    }
                }

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 16.0;
                    let muted = |t: String| RichText::new(t).color(theme::muted()).size(12.0);
                    ui.label(muted(format!("{:.0}%", app.view.zoom / 3.7795 * 100.0)))
                        .on_hover_text("Zoom (100% ≈ real size on a 96 dpi screen)");
                    if let Some(c) = app.canvas.cursor_mm {
                        ui.label(muted(format!("X {:>7.2}  Y {:>7.2} mm", c.x, c.y)));
                    }
                    if !app.selection.is_empty() {
                        ui.label(muted(format!("{} selected", app.selection.len())));
                    }
                });
            });
        });
}

// ---- right ----------------------------------------------------------------

pub fn right_panel(app: &mut App, ui: &mut Ui) {
    egui::Panel::right("side")
        .resizable(true)
        .default_size(340.0)
        .min_size(300.0)
        .frame(
            egui::Frame::new()
                .fill(theme::panel())
                .inner_margin(Margin::same(12))
                .stroke(Stroke::new(1.0, theme::border())),
        )
        .show(ui, |ui| {
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| cuts_tab(app, ui));
        });
}

fn cuts_tab(app: &mut App, ui: &mut Ui) {
    let layers: Vec<_> = app
        .doc
        .used_layers()
        .into_iter()
        .map(|(id, l)| (id, l.clone()))
        .collect();

    theme::section_label(ui, "Layers");
    if layers.is_empty() {
        theme::card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new("No design yet").strong());
            ui.label(
                RichText::new(
                    "Import an SVG, or draw with the rectangle and ellipse tools on the left.",
                )
                .color(theme::muted()),
            );
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                if ui.add(theme::primary_button("Import SVG…")).clicked() {
                    app.import();
                }
                if ui.button("PCB from Gerber…").clicked() {
                    app.pcb = Some(Default::default());
                }
            });
        });
    }
    if app
        .selected_layer
        .is_none_or(|s| !layers.iter().any(|(id, _)| *id == s))
    {
        app.selected_layer = layers.first().map(|(id, _)| *id);
    }

    for (id, layer) in &layers {
        let selected = app.selected_layer == Some(*id);
        let frame = egui::Frame::new()
            .fill(if selected {
                theme::surface_hi()
            } else {
                theme::surface()
            })
            .stroke(Stroke::new(
                1.0,
                if selected {
                    theme::accent().gamma_multiply(0.7)
                } else {
                    theme::border()
                },
            ))
            .corner_radius(CornerRadius::same(theme::CARD_RADIUS))
            .inner_margin(Margin::symmetric(10, 8));
        let resp = frame
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    let (r, _) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
                    ui.painter()
                        .rect_filled(r, 3.0, theme::color32(layer.color));
                    ui.label(RichText::new(&layer.name).strong());
                    ui.label(
                        RichText::new(layer.mode.label())
                            .size(11.0)
                            .color(theme::muted()),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let mut enabled = layer.enabled;
                        if ui
                            .checkbox(&mut enabled, "")
                            .on_hover_text("Send this layer to the machine")
                            .changed()
                        {
                            app.checkpoint();
                            if let Some(l) = app.doc.layer_mut(*id) {
                                l.enabled = enabled;
                            }
                            app.touched();
                        }
                        ui.label(
                            RichText::new(format!(
                                "{:.0} mm/min · {:.0}%",
                                layer.settings.speed_mm_min, layer.settings.power_pct
                            ))
                            .size(11.5)
                            .color(theme::muted()),
                        );
                    });
                });
            })
            .response;
        if ui
            .interact(
                resp.rect,
                ui.scope_id().with(("layer", *id)),
                Sense::click(),
            )
            .clicked()
        {
            app.selected_layer = Some(*id);
        }
        ui.add_space(4.0);
    }

    if let Some(id) = app.selected_layer {
        if let Some(layer) = app.doc.layer(id).cloned() {
            ui.add_space(8.0);
            theme::section_label(ui, "Cut settings");
            let mut l = layer.clone();
            let mut move_dir = None;
            let mut preset_op = None;
            theme::card().show(ui, |ui| {
                ui.set_width(ui.available_width());
                egui::Grid::new("cut-settings")
                    .num_columns(2)
                    .spacing(vec2(12.0, 8.0))
                    .show(ui, |ui| {
                        let lbl = ui.label("Name");
                        ui.add(egui::TextEdit::singleline(&mut l.name).desired_width(150.0))
                            .labelled_by(lbl.id);
                        ui.end_row();

                        ui.label("Mode");
                        ui.horizontal(|ui| {
                            ui.selectable_value(&mut l.mode, LayerMode::Line, "Line");
                            ui.selectable_value(&mut l.mode, LayerMode::Fill, "Fill");
                        });
                        ui.end_row();

                        if let Some(m) = app.material() {
                            ui.label("Preset");
                            ui.horizontal(|ui| {
                                for op in openlaser_core::Operation::ALL {
                                    let ok = m.preset(op).is_some();
                                    let tip = if ok {
                                        format!(
                                            "Starting settings to {} {}",
                                            op.label().to_lowercase(),
                                            m.name
                                        )
                                    } else {
                                        format!(
                                            "{} can't be {}d with a diode laser",
                                            m.name,
                                            op.label().to_lowercase()
                                        )
                                    };
                                    if ui
                                        .add_enabled(ok, egui::Button::new(op.label()).small())
                                        .on_hover_text(tip)
                                        .on_disabled_hover_text(format!(
                                            "Not possible on {}",
                                            m.name
                                        ))
                                        .clicked()
                                    {
                                        preset_op = Some(op);
                                    }
                                }
                            });
                            ui.end_row();
                        }

                        let lbl = ui.label("Speed");
                        ui.add(
                            DragValue::new(&mut l.settings.speed_mm_min)
                                .range(1.0..=60_000.0)
                                .speed(10.0)
                                .suffix(" mm/min"),
                        )
                        .labelled_by(lbl.id);
                        ui.end_row();

                        let lbl = ui.label("Power");
                        ui.horizontal(|ui| {
                            ui.spacing_mut().slider_width = 110.0;
                            ui.add(
                                egui::Slider::new(&mut l.settings.power_pct, 0.0..=100.0)
                                    .show_value(false),
                            )
                            .labelled_by(lbl.id);
                            ui.add(
                                DragValue::new(&mut l.settings.power_pct)
                                    .range(0.0..=100.0)
                                    .max_decimals(1)
                                    .suffix(" %"),
                            )
                            .labelled_by(lbl.id);
                        });
                        ui.end_row();

                        let lbl = ui.label("Passes");
                        ui.add(DragValue::new(&mut l.settings.passes).range(1..=100))
                            .labelled_by(lbl.id);
                        ui.end_row();

                        let has_images = app.doc.layer_has_images(id);
                        if l.mode == LayerMode::Fill || has_images {
                            ui.label("Line interval");
                            ui.add(
                                DragValue::new(&mut l.settings.interval_mm)
                                    .range(0.01..=5.0)
                                    .speed(0.005)
                                    .max_decimals(3)
                                    .suffix(" mm"),
                            )
                            .on_hover_text(
                                "Distance between fill lines. 0.1 mm ≈ 254 lines per inch.",
                            );
                            ui.end_row();
                        }

                        if has_images {
                            use openlaser_core::ImageMode;
                            ui.label("Image");
                            ui.horizontal(|ui| {
                                ui.selectable_value(&mut l.image.mode, ImageMode::Dither, "Dither")
                                    .on_hover_text("Dots at full power; best for diode lasers and photos");
                                ui.selectable_value(&mut l.image.mode, ImageMode::Grayscale, "Grayscale")
                                    .on_hover_text("Power follows brightness; best for wood and leather");
                                ui.selectable_value(&mut l.image.mode, ImageMode::Threshold, "Threshold")
                                    .on_hover_text("Black and white only; best for logos");
                            });
                            ui.end_row();
                            match l.image.mode {
                                ImageMode::Grayscale => {
                                    let lbl = ui.label("Min power");
                                    ui.add(
                                        DragValue::new(&mut l.image.min_power_pct)
                                            .range(0.0..=100.0)
                                            .suffix(" %"),
                                    )
                                    .labelled_by(lbl.id)
                                    .on_hover_text("Power for the lightest grey that still burns");
                                    ui.end_row();
                                }
                                ImageMode::Threshold => {
                                    let lbl = ui.label("Threshold");
                                    ui.add(egui::Slider::new(&mut l.image.threshold, 1..=254))
                                        .labelled_by(lbl.id)
                                        .on_hover_text("Pixels darker than this are burned");
                                    ui.end_row();
                                }
                                ImageMode::Dither => {}
                            }
                            ui.label("");
                            ui.checkbox(&mut l.image.invert, "Invert (burn light areas)");
                            ui.end_row();
                            let lbl = ui.label("Overscan");
                            ui.add(
                                DragValue::new(&mut l.image.overscan_mm)
                                    .range(0.0..=20.0)
                                    .speed(0.1)
                                    .suffix(" mm"),
                            )
                            .labelled_by(lbl.id)
                            .on_hover_text("Extra run-up beyond each line so the head is at full speed while burning");
                            ui.end_row();
                        }

                        ui.label("Output");
                        ui.checkbox(&mut l.enabled, "Send to machine");
                        ui.end_row();

                        ui.label("Order");
                        ui.horizontal(|ui| {
                            if ui.small_button("Run earlier").clicked() {
                                move_dir = Some(true);
                            }
                            if ui.small_button("Run later").clicked() {
                                move_dir = Some(false);
                            }
                        });
                        ui.end_row();
                    });
            });
            if l != layer {
                let now = Instant::now();
                let coalesce = app.last_layer_edit.is_some_and(|(lid, t)| {
                    lid == id && now.duration_since(t) < Duration::from_secs(1)
                });
                if !coalesce {
                    app.checkpoint();
                }
                app.last_layer_edit = Some((id, now));
                if let Some(target) = app.doc.layer_mut(id) {
                    *target = l;
                }
                app.touched();
            }
            if let Some(op) = preset_op {
                app.apply_operation(id, op);
            }
            if let Some(up) = move_dir {
                app.checkpoint();
                app.doc.move_layer(id, up);
                app.touched();
            }
        }
    }

    if let Some(b) = app.selection_bounds() {
        ui.add_space(8.0);
        theme::section_label(ui, &format!("Selection · {}", app.selection.len()));
        theme::card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            let (mut x, mut y, mut w, mut h) = (b.x0, b.y0, b.width(), b.height());
            let mut changed = None;
            egui::Grid::new("sel")
                .num_columns(4)
                .spacing(vec2(8.0, 8.0))
                .show(ui, |ui| {
                    let field = |ui: &mut Ui, v: &mut f64| {
                        ui.add(DragValue::new(v).speed(0.5).max_decimals(2).suffix(" mm"))
                            .changed()
                    };
                    ui.label("X");
                    if field(ui, &mut x) {
                        changed = Some(Affine::translate((x - b.x0, 0.0)));
                    }
                    ui.label("Y");
                    if field(ui, &mut y) {
                        changed = Some(Affine::translate((0.0, y - b.y0)));
                    }
                    ui.end_row();
                    ui.label("W");
                    if field(ui, &mut w) && w > 0.01 && b.width() > 1e-9 {
                        let f = w / b.width();
                        changed = Some(scale_about(b.origin(), f));
                    }
                    ui.label("H");
                    if field(ui, &mut h) && h > 0.01 && b.height() > 1e-9 {
                        let f = h / b.height();
                        changed = Some(scale_about(b.origin(), f));
                    }
                    ui.end_row();
                });
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                if ui
                    .button("Rotate left")
                    .on_hover_text("Rotate counter-clockwise")
                    .clicked()
                {
                    app.transform_selection_about_center(Affine::rotate(
                        std::f64::consts::FRAC_PI_2,
                    ));
                }
                if ui
                    .button("Rotate right")
                    .on_hover_text("Rotate clockwise")
                    .clicked()
                {
                    app.transform_selection_about_center(Affine::rotate(
                        -std::f64::consts::FRAC_PI_2,
                    ));
                }
                if ui.button("Flip H").clicked() {
                    app.transform_selection_about_center(Affine::FLIP_X);
                }
                if ui.button("Flip V").clicked() {
                    app.transform_selection_about_center(Affine::FLIP_Y);
                }
            });
            if let Some(t) = changed {
                app.transform_selection(t);
            }
        });
    }

    // Job summary.
    if app.doc.shape_count() > 0 {
        ui.add_space(8.0);
        theme::section_label(ui, "Job");
        let problem = app.bounds_problem();
        let stats = app.planned().stats;
        theme::card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(format_duration(stats.est_seconds))
                        .size(18.0)
                        .strong(),
                );
                ui.label(RichText::new("estimated").color(theme::muted()));
            });
            ui.label(
                RichText::new(format!(
                    "Laser on {:.0} mm · travel {:.0} mm",
                    stats.cut_mm, stats.travel_mm
                ))
                .color(theme::muted())
                .size(12.0),
            );
            if let Some(p) = problem {
                ui.add_space(4.0);
                ui.label(RichText::new(p.to_string()).color(theme::warn()));
            }
            if app.preview {
                ui.add_space(6.0);
                let lbl = ui.label("Preview progress");
                ui.add(egui::Slider::new(&mut app.preview_progress, 0.0..=1.0).show_value(false))
                    .labelled_by(lbl.id);
            }
        });
    }
}

fn scale_about(o: kurbo::Point, f: f64) -> Affine {
    Affine::translate(o.to_vec2()) * Affine::scale(f) * Affine::translate(-o.to_vec2())
}

pub fn format_duration(secs: f64) -> String {
    let s = secs.round() as u64;
    if s >= 3600 {
        format!("{}h {:02}m", s / 3600, (s % 3600) / 60)
    } else if s >= 60 {
        format!("{}m {:02}s", s / 60, s % 60)
    } else {
        format!("{s}s")
    }
}

// ---- dialogs --------------------------------------------------------------

pub fn dialogs(app: &mut App, ctx: &egui::Context) {
    if app.confirm_job_open {
        let modal = egui::Modal::new(egui::Id::unique("confirm-job")).show(ctx, |ui| {
            ui.set_width(360.0);
            ui.heading("Start the job?");
            ui.add_space(6.0);
            ui.label("The laser will fire. Before you start:");
            for item in [
                "Wear safety glasses rated for your laser",
                "Turn on ventilation or air assist",
                "Stay with the machine the whole time",
            ] {
                ui.label(format!("•  {item}"));
            }
            ui.add_space(6.0);
            let est = app.planned().stats.est_seconds;
            ui.label(
                RichText::new(format!("Estimated time: {}", format_duration(est)))
                    .color(theme::muted()),
            );
            ui.add_space(10.0);
            let mut decision = None;
            ui.horizontal(|ui| {
                if ui.add(theme::primary_button("Start job")).clicked() {
                    decision = Some(true);
                }
                if ui.button("Cancel").clicked() {
                    decision = Some(false);
                }
            });
            decision
        });
        match modal.inner {
            Some(true) => {
                app.confirm_job_open = false;
                app.start_job();
            }
            Some(false) => app.confirm_job_open = false,
            None if modal.should_close() => app.confirm_job_open = false,
            None => {}
        }
    }

    if let Some(idx) = app.confirm_macro {
        let name = app
            .settings
            .profile()
            .macros
            .get(idx)
            .map(|m| m.name.clone())
            .unwrap_or_default();
        let modal = egui::Modal::new(egui::Id::unique("confirm-macro")).show(ctx, |ui| {
            ui.set_width(320.0);
            ui.heading(format!("Run \"{name}\"?"));
            ui.add_space(8.0);
            let mut decision = None;
            ui.horizontal(|ui| {
                if ui.add(theme::primary_button("Run")).clicked() {
                    decision = Some(true);
                }
                if ui.button("Cancel").clicked() {
                    decision = Some(false);
                }
            });
            decision
        });
        match modal.inner {
            Some(true) => {
                app.confirm_macro = None;
                app.run_user_macro(idx, true);
            }
            Some(false) => app.confirm_macro = None,
            None if modal.should_close() => app.confirm_macro = None,
            None => {}
        }
    }

    if app.about_open {
        let modal = egui::Modal::new(egui::Id::unique("about")).show(ctx, |ui| {
            ui.set_width(340.0);
            ui.heading("OpenLaser");
            ui.label(format!("Version {}", env!("CARGO_PKG_VERSION")));
            ui.add_space(6.0);
            ui.label("Free, open-source laser software for GRBL lasers and Klipper machines.");
            ui.label(RichText::new("Licensed under GPL-3.0-or-later.").color(theme::muted()));
            ui.add_space(8.0);
            ui.button("Close").clicked()
        });
        if modal.inner || modal.should_close() {
            app.about_open = false;
        }
    }
}
