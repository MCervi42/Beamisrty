// SPDX-License-Identifier: AGPL-3.0-or-later
//! Everything around the canvas: menus, toolbar, side panels, dialogs.

use beamistry_core::{LayerMode, PALETTE};
use egui::{
    vec2, Align, CornerRadius, Key, KeyboardShortcut, Layout, Margin, Modifiers, RichText, Sense,
    Stroke, StrokeKind, Ui, Vec2,
};
use kurbo::Affine;
use std::time::{Duration, Instant};

use crate::app::{App, Link, Tool};
use crate::i18n::{tf, tr};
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
                let logo = theme::logo(ui.ctx());
                let r = ui
                    .add(egui::Image::new((logo.id(), vec2(22.0, 22.0))).sense(Sense::click()))
                    .on_hover_text(tr("About Beamistry"));
                if theme::glow_on() {
                    theme::glow(
                        ui.painter(),
                        r.rect.center() + vec2(0.0, 2.0),
                        16.0,
                        theme::accent().gamma_multiply(0.25),
                    );
                }
                if r.clicked() {
                    app.settings_open = true;
                    app.settings_tab = crate::settings::Tab::About;
                }
                ui.label(theme::wordmark(14.0));
                ui.add_space(10.0);
                ui.menu_button(tr("File"), |ui| {
                    if menu_item(ui, tr("New project"), None, true) {
                        app.new_project();
                    }
                    if menu_item(ui, tr("Open project…"), Some((cmd, Key::O)), true) {
                        app.open_project();
                    }
                    if menu_item(ui, tr("Save project"), Some((cmd, Key::S)), true) {
                        app.save_project(false);
                    }
                    if menu_item(ui, tr("Save project as…"), Some((cmd_shift, Key::S)), true) {
                        app.save_project(true);
                    }
                    if menu_item(ui, tr("Project info and notes…"), None, true) {
                        app.project_info_open = true;
                    }
                    ui.separator();
                    if menu_item(ui, tr("Import…"), Some((cmd, Key::I)), true) {
                        app.import();
                    }
                    if menu_item(ui, tr("Import PCB (Gerber)…"), None, true) {
                        app.pcb = Some(Default::default());
                    }
                    if menu_item(ui, tr("Export G-code…"), Some((cmd, Key::E)), true) {
                        app.export_gcode();
                    }
                    if menu_item(ui, tr("Export SVG…"), None, true) {
                        crate::templates::export(app, false);
                    }
                    if menu_item(ui, tr("Export DXF…"), None, true) {
                        crate::templates::export(app, true);
                    }
                    ui.separator();
                    ui.menu_button(tr("New from template"), |ui| {
                        let names = crate::templates::list();
                        if names.is_empty() {
                            ui.label(RichText::new(tr("No templates yet: use File › Save as template.")).color(theme::muted()));
                        }
                        for n in names {
                            ui.horizontal_wrapped(|ui| {
                                if ui.button(&n).clicked() {
                                    crate::templates::open(app, &n);
                                    ui.close();
                                }
                                if ui.small_button("×").on_hover_text(tr("Delete this template")).clicked() {
                                    crate::templates::delete(app, &n);
                                }
                            });
                        }
                    });
                    if menu_item(ui, tr("Save as template…"), None, true) {
                        app.template_name = Some(app.job_name());
                    }
                });
                ui.menu_button(tr("Edit"), |ui| {
                    let can_undo = app.history.can_undo();
                    let can_redo = app.history.can_redo();
                    let has_sel = !app.selection.is_empty();
                    if menu_item(ui, tr("Undo"), Some((cmd, Key::Z)), can_undo) {
                        app.undo();
                    }
                    if menu_item(ui, tr("Redo"), Some((cmd_shift, Key::Z)), can_redo) {
                        app.redo();
                    }
                    ui.separator();
                    if menu_item(ui, crate::i18n::clip_cut(), Some((cmd, Key::X)), has_sel) {
                        app.cut_selection();
                        ui.ctx().copy_text(tr("Beamistry shapes").into());
                    }
                    if menu_item(ui, tr("Copy"), Some((cmd, Key::C)), has_sel) {
                        app.copy_selection();
                        ui.ctx().copy_text(tr("Beamistry shapes").into());
                    }
                    if menu_item(ui, tr("Paste"), Some((cmd, Key::V)), !app.clipboard.is_empty()) {
                        app.paste();
                    }
                    if menu_item(ui, tr("Duplicate"), Some((cmd, Key::D)), has_sel) {
                        app.duplicate_selection();
                    }
                    if menu_item(
                        ui,
                        tr("Delete"),
                        Some((Modifiers::NONE, Key::Delete)),
                        has_sel,
                    ) {
                        app.delete_selection();
                    }
                    if menu_item(ui, tr("Select all"), Some((cmd, Key::A)), true) {
                        app.selection = app.doc.shape_ids();
                    }
                });
                ui.menu_button(tr("Arrange"), |ui| {
                    let has_sel = !app.selection.is_empty();
                    if menu_item(ui, tr("Rotate 90° clockwise"), None, has_sel) {
                        app.transform_selection_about_center(Affine::rotate(
                            -std::f64::consts::FRAC_PI_2,
                        ));
                    }
                    if menu_item(ui, tr("Rotate 90° counter-clockwise"), None, has_sel) {
                        app.transform_selection_about_center(Affine::rotate(
                            std::f64::consts::FRAC_PI_2,
                        ));
                    }
                    if menu_item(ui, tr("Flip horizontal"), None, has_sel) {
                        app.transform_selection_about_center(Affine::FLIP_X);
                    }
                    if menu_item(ui, tr("Flip vertical"), None, has_sel) {
                        app.transform_selection_about_center(Affine::FLIP_Y);
                    }
                    ui.separator();
                    if menu_item(ui, tr("Move to bed centre"), None, has_sel) {
                        if let Some(b) = app.selection_bounds() {
                            let d = app.world_center_of_bed() - b.center();
                            app.transform_selection(Affine::translate(d));
                        }
                    }
                    if menu_item(ui, tr("Move to origin"), None, has_sel) {
                        if let Some(b) = app.selection_bounds() {
                            app.transform_selection(Affine::translate((-b.x0, -b.y0)));
                        }
                    }
                    ui.separator();
                    if menu_item(ui, tr("Group"), Some((cmd, Key::G)), app.selection.len() >= 2) {
                        app.group_selection();
                    }
                    if menu_item(ui, tr("Ungroup"), Some((cmd_shift, Key::G)), app.selection_grouped()) {
                        app.ungroup_selection();
                    }
                    ui.menu_button(tr("Align"), |ui| {
                        for a in crate::edit::Align::ALL {
                            if menu_item(ui, tr(a.label()), None, has_sel) {
                                crate::edit::align(app, a);
                            }
                        }
                        ui.separator();
                        let three = app.selection.len() >= 3;
                        if menu_item(ui, tr("Distribute horizontally"), None, three) {
                            crate::edit::distribute(app, true);
                        }
                        if menu_item(ui, tr("Distribute vertically"), None, three) {
                            crate::edit::distribute(app, false);
                        }
                    })
                    .response
                    .on_hover_text(tr("One shape lines up with the bed; several line up with each other."));
                    let two = app.selection.len() >= 2;
                    for (op, key) in [
                        (beamistry_core::geom::BoolOp::Union, None),
                        (beamistry_core::geom::BoolOp::Subtract, None),
                        (beamistry_core::geom::BoolOp::Intersect, None),
                        (beamistry_core::geom::BoolOp::Exclude, None),
                    ] {
                        if menu_item(ui, tr(op.label()), key, two) {
                            crate::edit::boolean(app, op);
                        }
                    }
                    if menu_item(ui, tr("Offset…"), None, has_sel) {
                        app.edit.offset = Some(Default::default());
                    }
                    if menu_item(ui, tr("Matrix of copies…"), None, has_sel) {
                        app.edit.array = Some(Default::default());
                    }
                    if menu_item(ui, tr("Arrange on material…"), None, app.doc.shape_count() > 0) {
                        app.edit.nest = Some(Default::default());
                    }
                    let image = app
                        .selection
                        .iter()
                        .copied()
                        .find(|id| app.doc.shape(*id).is_some_and(|s| s.image.is_some()));
                    if menu_item(ui, tr("Trace image…"), None, image.is_some()) {
                        app.edit.trace = image.map(crate::edit::TraceDialog::new);
                    }
                });
                ui.menu_button(tr("View"), |ui| {
                    if menu_item(ui, tr("Zoom to fit"), Some((Modifiers::NONE, Key::F)), true) {
                        app.canvas.fit_requested = true;
                    }
                    if menu_item(
                        ui,
                        tr("Toggle preview"),
                        Some((Modifiers::NONE, Key::P)),
                        true,
                    ) {
                        app.preview = !app.preview;
                    }
                    ui.separator();
                    let sn = &mut app.settings.snap;
                    ui.checkbox(&mut sn.objects, tr("Snap to shapes and bed"));
                    ui.checkbox(&mut sn.guides, tr("Snap to guides"));
                    ui.horizontal_wrapped(|ui| {
                        ui.checkbox(&mut sn.grid, tr("Snap to grid"));
                        ui.add_enabled(
                            sn.grid,
                            crate::calc::drag(&mut sn.grid_mm).range(0.05..=100.0).speed(0.1).suffix(" mm"),
                        );
                    });
                    ui.label(RichText::new(tr("Hold Alt while dragging to place freely.")).small().color(theme::muted()));
                    ui.separator();
                    if menu_item(ui, tr("Clear guides"), None, !app.doc.guides.is_empty()) {
                        app.doc.guides.clear();
                        app.rev += 1;
                    }
                    ui.label(RichText::new(tr("Drag from the rulers to add guides; drag a guide off the bed to remove it.")).small().color(theme::muted()));
                });
                ui.menu_button(tr("Make"), |ui| {
                    use crate::make_ui::{Kind, MakeDialog};
                    for (k, label) in [
                        (Kind::Box, "Finger-joint box…"),
                        (Kind::Carton, "Cardboard box…"),
                        (Kind::Foam, "Foam insert…"),
                        (Kind::Gear, "Gear…"),
                        (Kind::Hinge, "Living hinge…"),
                        (Kind::Shape, "Shapes…"),
                    ] {
                        if menu_item(ui, tr(label), None, true) {
                            app.make = Some(MakeDialog::new(k, app.thickness()));
                        }
                    }
                    ui.separator();
                    for (k, label) in [(Kind::Qr, "QR code…"), (Kind::Barcode, "Barcode…"), (Kind::Serials, "Serial numbers…")] {
                        if menu_item(ui, tr(label), None, true) {
                            app.make = Some(MakeDialog::new(k, app.thickness()));
                        }
                    }
                    ui.separator();
                    for (k, label) in [(Kind::Kerf, "Kerf test…"), (Kind::Fit, "Press-fit comb…"), (Kind::Ruler, "Scale ruler…")] {
                        if menu_item(ui, tr(label), None, true) {
                            app.make = Some(MakeDialog::new(k, app.thickness()));
                        }
                    }
                });
                ui.menu_button(tr("Tools"), |ui| {
                    if menu_item(ui, tr("Phone control…"), None, true) {
                        app.phone_open = true;
                    }
                    ui.separator();
                    if menu_item(ui, tr("Laser test…"), None, true) {
                        crate::laser_test::open(app);
                    }
                    if menu_item(ui, tr("Power by direction…"), None, true) {
                        crate::beam_dir::open(app);
                    }
                    if menu_item(ui, tr("Position the material…"), None, app.doc.output_bounds().is_some()) {
                        crate::position_guide::open(app);
                    }
                    ui.separator();
                    if menu_item(ui, tr("Material test grid…"), None, true) {
                        app.tools = Some(crate::tools::ToolDialog::grid(app));
                    }
                    if menu_item(ui, tr("PCB dot-size test…"), None, true) {
                        app.tools = Some(crate::tools::ToolDialog::dots());
                    }
                    if menu_item(ui, tr("Focus calibration…"), None, true) {
                        app.focus_cal = Some(crate::focus_cal::FocusCal::new(app));
                    }
                    if menu_item(ui, tr("Raster speed test (Klipper)…"), None, true) {
                        app.tools = Some(crate::tools::ToolDialog::raster());
                    }
                    if app.swappable_head() {
                        ui.separator();
                        let laser = app.laser_config_loaded();
                        let can = app.is_connected() && !app.job_running && app.head_task.is_none();
                        if menu_item(ui, tr("Back to printer mode…"), None, can && laser) {
                            app.head_confirm = Some(false);
                        }
                        if menu_item(ui, tr("Switch to laser mode…"), None, can && !laser) {
                            app.head_confirm = Some(true);
                        }
                    }
                    ui.separator();
                    if menu_item(ui, tr("Laser offset calibration…"), None, true) {
                        app.offset_cal = Some(crate::calibrate::OffsetCal::new(app));
                    }
                });
                if ui.button(tr("Settings")).clicked() {
                    app.settings_open = true;
                }
                ui.menu_button(tr("Help"), |ui| {
                    if menu_item(ui, tr("How Beamistry works"), None, true) {
                        app.settings.intro_hidden = false;
                        crate::workflow::go(app, crate::app::Phase::Machine);
                    }
                    if menu_item(ui, tr("About Beamistry"), None, true) {
                        app.about_open = true;
                    }
                });

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    connection_pill(app, ui);
                    // The pointer is on: always visible, one click turns it off.
                    if let Some((until, power)) = app.pointer {
                        let left = until.saturating_duration_since(std::time::Instant::now()).as_secs();
                        let text = tf(
                            "Laser on {} · {} · turn off",
                            &[&format!("{power:.1} %"), &format!("{}:{:02}", left / 60, left % 60)],
                        );
                        if ui
                            .add(theme::danger_button(&text))
                            .on_hover_text(tr("The low-power pointer is on. Click to turn the laser off."))
                            .clicked()
                        {
                            app.laser_off_now();
                        }
                    }
                    if let crate::update::State::Available { version, .. }
                    | crate::update::State::Ready { version } = app.updater.state()
                    {
                        if ui
                            .add(theme::primary_button(&crate::i18n::tf(
                                "Update {}",
                                &[&version],
                            )))
                            .on_hover_text(tr("A new version of Beamistry is available"))
                            .clicked()
                        {
                            app.settings_open = true;
                            app.settings_tab = crate::settings::Tab::About;
                        }
                    }
                });
            });
        });
}

/// Klipper's state words, in the interface language.
fn machine_state_label(state: &str) -> &str {
    match state.to_ascii_lowercase().as_str() {
        "" | "ready" | "standby" | "idle" => tr("Connected"),
        "printing" | "run" => tr("Running"),
        "paused" | "hold" => tr("Paused"),
        "complete" => tr("Done"),
        "cancelled" => tr("Stopped"),
        "error" | "shutdown" | "alarm" => tr("Error"),
        "startup" => tr("Starting"),
        "home" => tr("Homing"),
        _ => state,
    }
}

fn connection_pill(app: &App, ui: &mut Ui) {
    let (dot, text) = match &app.link {
        Link::Disconnected => (theme::muted(), tr("Not connected").to_string()),
        Link::Connecting => (theme::warn(), tr("Connecting…").to_string()),
        Link::Connected(_) => {
            let state = machine_state_label(&app.status.state).to_string();
            match app.head_mode_label() {
                Some(mode) => (theme::ok(), format!("{state} · {mode}")),
                None => (theme::ok(), state),
            }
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
                (
                    Tool::Polygon,
                    Icon::Polygon,
                    "Polygon or star (G): drag it out; corners in the side panel",
                ),
                (
                    Tool::Line,
                    Icon::Line,
                    "Line (L): drag for a straight line, or click point by point; double-click or Enter to finish, click the first point to close",
                ),
                (
                    Tool::Text,
                    Icon::Text,
                    "Text (T): click where the text starts",
                ),
                (
                    Tool::Node,
                    Icon::Node,
                    "Edit points (N): drag points and handles, double-click a line to add a point",
                ),
                (
                    Tool::Measure,
                    Icon::Measure,
                    "Measure (M): drag between two points for the distance and angle",
                ),
            ] {
                if icons::button(ui, icon, app.tool == tool && !app.preview, size, tr(tip))
                    .clicked()
                {
                    if tool == Tool::Node && app.tool != Tool::Node {
                        app.canvas.nodes.shape = app.selection.first().copied();
                        app.canvas.nodes.selected.clear();
                    }
                    app.tool = tool;
                    app.preview = false;
                }
            }
            ui.add_space(4.0);
            ui.separator();
            ui.add_space(4.0);
            if icons::button(
                ui,
                Icon::Preview,
                app.preview,
                size,
                tr("Preview toolpath (P)"),
            )
            .clicked()
            {
                app.preview = !app.preview;
            }
            if icons::button(ui, Icon::Fit, false, size, tr("Zoom to fit (F)")).clicked() {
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
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 16.0;
                    let muted = |t: String| RichText::new(t).color(theme::muted()).size(12.0);
                    ui.label(muted(format!("{:.0}%", app.view.zoom / 3.7795 * 100.0)))
                        .on_hover_text(tr("Zoom (100% ≈ real size on a 96 dpi screen)"));
                    if let Some(c) = app.canvas.cursor_mm {
                        ui.label(muted(format!("X {:>7.2}  Y {:>7.2} mm", c.x, c.y)));
                    }
                    if !app.selection.is_empty() {
                        ui.label(muted(tf("{} selected", &[&app.selection.len()])));
                    }
                });
            });
        });
}

// ---- right ----------------------------------------------------------------

/// The widest a side panel may get: long names never push the canvas
/// off the screen.
pub fn side_max(ui: &Ui) -> f32 {
    (ui.ctx().content_rect().width() * 0.42).clamp(320.0, 560.0)
}

pub fn right_panel(app: &mut App, ui: &mut Ui) {
    egui::Panel::right("side")
        .resizable(true)
        .default_size(340.0)
        .min_size(300.0)
        .max_size(side_max(ui))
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

/// Design at the computer, in three steps, each with whether it's done.
fn design_steps(app: &mut App, ui: &mut Ui) {
    let has = app.doc.shape_count() > 0;
    let fits = has && app.bounds_problem().is_none();
    let set = has && app.doc.output_bounds().is_some();
    let steps = [
        (
            has,
            tr("Import or draw the design"),
            tr("File › Import, drop a file, or the tools on the left"),
        ),
        (
            fits,
            tr("Size it and place it on the bed"),
            if has && !fits {
                tr("Part of it is outside the work area")
            } else {
                tr("Drag it on the bed; the bed is the machine's real work area")
            },
        ),
        (
            set,
            tr("Choose the material and what each layer does"),
            tr("Material below, then each layer: cut, score or engrave"),
        ),
    ];
    theme::card().show(ui, |ui| {
        ui.set_width(ui.available_width());
        for (i, (done, title, help)) in steps.iter().enumerate() {
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::hover());
                let p = ui.painter();
                if *done {
                    p.circle_filled(r.center(), 8.0, theme::ok());
                    let c = r.center();
                    let st = Stroke::new(1.8, theme::readable_on(theme::ok()));
                    p.line_segment([c + vec2(-4.0, 0.0), c + vec2(-1.0, 3.0)], st);
                    p.line_segment([c + vec2(-1.0, 3.0), c + vec2(4.5, -3.5)], st);
                } else {
                    p.circle_stroke(r.center(), 7.5, Stroke::new(1.3, theme::accent()));
                    p.text(
                        r.center(),
                        egui::Align2::CENTER_CENTER,
                        (i + 1).to_string(),
                        egui::FontId::proportional(11.0),
                        theme::accent(),
                    );
                }
                ui.vertical(|ui| {
                    ui.label(RichText::new(*title).strong().size(12.5));
                    ui.label(RichText::new(*help).size(11.0).color(if i == 1 && has && !fits {
                        theme::warn()
                    } else {
                        theme::muted()
                    }));
                });
            });
        }
        ui.label(
            RichText::new(tr("Then Prepare, at the machine: home, place the material, check the position, focus, start."))
                .size(11.0)
                .color(theme::muted()),
        );
    });
}

/// The layer colours: each colour is a layer. Picking one puts new shapes
/// on it, or moves the selection to it.
pub fn layer_palette(app: &mut App, ui: &mut Ui) {
    theme::card().show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.label(
            RichText::new(if app.selection.is_empty() {
                tr("Each colour is a layer. Pick one to draw on it.")
            } else {
                tr("Each colour is a layer. Pick one to move the selection to it.")
            })
            .size(12.0)
            .color(theme::muted()),
        );
        ui.add_space(2.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
            for color in PALETTE {
                let current = app.current_color == color;
                let (r, resp) = ui.allocate_exact_size(vec2(24.0, 24.0), Sense::click());
                let p = ui.painter();
                p.rect_filled(r.shrink(2.0), 4.0, theme::color32(color));
                p.rect_stroke(
                    r.shrink(2.0),
                    4.0,
                    Stroke::new(1.0, theme::border()),
                    StrokeKind::Inside,
                );
                if current {
                    p.rect_stroke(r, 5.0, Stroke::new(2.0, theme::text()), StrokeKind::Inside);
                } else if resp.hovered() {
                    p.rect_stroke(r, 5.0, Stroke::new(1.0, theme::muted()), StrokeKind::Inside);
                }
                let name = format!(
                    "C{:02}",
                    beamistry_core::palette_index(color).map_or(0, |i| i + 1)
                );
                let tip = if app.selection.is_empty() {
                    tf("Layer {}: draw new shapes on it", &[&name])
                } else {
                    tf("Layer {}: move the selection to it", &[&name])
                };
                if resp.on_hover_text(tip).clicked() {
                    app.set_selection_color(color);
                }
            }
        });
    });
}

fn cuts_tab(app: &mut App, ui: &mut Ui) {
    let layers: Vec<_> = app
        .doc
        .used_layers()
        .into_iter()
        .map(|(id, l)| (id, l.clone()))
        .collect();

    design_steps(app, ui);
    ui.add_space(8.0);
    crate::materials_ui::design_bar(app, ui);
    ui.add_space(8.0);
    theme::section_label(ui, tr("Layers"));
    layer_palette(app, ui);
    ui.add_space(6.0);
    if layers.is_empty() {
        theme::card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(tr("No design yet")).strong());
            ui.label(
                RichText::new(tr(
                    "Import an SVG, or draw with the rectangle and ellipse tools on the left.",
                ))
                .color(theme::muted()),
            );
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                if ui.add(theme::primary_button(tr("Import SVG…"))).clicked() {
                    app.import();
                }
                if ui.button(tr("PCB from Gerber…")).clicked() {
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
            .corner_radius(CornerRadius::same(theme::card_radius()))
            .inner_margin(Margin::symmetric(10, 8));
        let resp = frame
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    let (r, _) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
                    ui.painter()
                        .rect_filled(r, 3.0, theme::color32(layer.color));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let mut enabled = layer.enabled;
                        if ui
                            .checkbox(&mut enabled, "")
                            .on_hover_text(tr("Send this layer to the machine"))
                            .changed()
                        {
                            app.checkpoint();
                            if let Some(l) = app.doc.layer_mut(*id) {
                                l.enabled = enabled;
                            }
                            app.touched();
                        }
                        // "+1" when follow-up passes run after this layer.
                        let more = layer.follow_ups.iter().filter(|f| f.enabled).count();
                        if more > 0 {
                            let names: Vec<&str> = layer
                                .follow_ups
                                .iter()
                                .filter(|f| f.enabled)
                                .map(|f| f.name.as_str())
                                .collect();
                            ui.label(
                                RichText::new(format!("+{more}"))
                                    .size(11.0)
                                    .color(theme::accent()),
                            )
                            .on_hover_text(names.join(", "));
                        }
                        ui.label(
                            RichText::new(format!(
                                "{:.0} mm/min · {:.0}%",
                                layer.settings.speed_mm_min, layer.settings.power_pct
                            ))
                            .size(11.5)
                            .color(theme::muted()),
                        );
                        ui.label(
                            RichText::new(tr(layer.mode.label()))
                                .size(11.0)
                                .color(theme::muted()),
                        );
                        // The name takes what's left, cut short with "…".
                        ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                            ui.add(
                                egui::Label::new(RichText::new(&layer.name).strong()).truncate(),
                            );
                        });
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

    text_card(app, ui);
    rect_card(app, ui);
    polygon_card(app, ui);

    if let Some(id) = app.selected_layer {
        if let Some(layer) = app.doc.layer(id).cloned() {
            ui.add_space(8.0);
            theme::section_label(ui, tr("Cut settings"));
            let mut l = layer.clone();
            let mut move_dir = None;
            let mut preset_op = None;
            let mut to_material = None;
            let device_names: Vec<String> = app
                .settings
                .profile()
                .devices
                .iter()
                .map(|d| d.name.clone())
                .collect();
            let has_z = app.settings.profile().z.present;
            let mut show_result = app.show_image_result;
            theme::card().show(ui, |ui| {
                ui.set_width(ui.available_width());
                // What the beam does, as two pictures.
                let line = |p: &egui::Painter, r: egui::Rect| crate::illustrate::line_mode(p, r);
                let fill = |p: &egui::Painter, r: egui::Rect| crate::illustrate::fill_mode(p, r);
                let modes: [(bool, crate::illustrate::Draw, &str, &str); 2] = [
                    (l.mode == LayerMode::Line, &line, tr("Line"), tr("Follows outlines: cutting, scoring, marking")),
                    (l.mode == LayerMode::Fill, &fill, tr("Fill"), tr("Fills areas line by line: engraving, polishing")),
                ];
                match crate::illustrate::tiles(ui, 120.0, &modes) {
                    Some(0) => l.mode = LayerMode::Line,
                    Some(1) => l.mode = LayerMode::Fill,
                    _ => {}
                }
                egui::Grid::new("cut-settings")
                    .num_columns(2)
                    .spacing(vec2(12.0, 8.0))
                    .show(ui, |ui| {
                        let lbl = ui.label(tr("Name"));
                        ui.add(egui::TextEdit::singleline(&mut l.name).desired_width(150.0))
                            .labelled_by(lbl.id);
                        ui.end_row();


                        if let Some(m) = app.material() {
                            ui.label(tr("Material"));
                            ui.horizontal_wrapped(|ui| {
                                for op in m.ops.iter().filter(|o| o.enabled) {
                                    let on = l.op_id.as_deref() == Some(op.id.as_str());
                                    if ui
                                        .add(egui::Button::selectable(on, op.name.as_str()).small())
                                        .on_hover_text(format!("{} · {}", op.name, op.summary()))
                                        .clicked()
                                    {
                                        preset_op = Some(op.id.clone());
                                    }
                                }
                                ui.menu_button("›", |ui| {
                                    ui.label(
                                        RichText::new(tr("Save this layer's settings to the material as:"))
                                            .color(theme::muted())
                                            .size(12.0),
                                    );
                                    for op in &m.ops {
                                        if ui.button(&op.name).clicked() {
                                            to_material = Some((Some(op.id.clone()), None));
                                            ui.close();
                                        }
                                    }
                                    ui.separator();
                                    ui.horizontal(|ui| {
                                        let id = ui.scope_id().with("new-op-name");
                                        let mut name: String = ui.data_mut(|d| d.get_temp(id).unwrap_or_default());
                                        ui.add(egui::TextEdit::singleline(&mut name).hint_text(tr("New operation, e.g. Polish")).desired_width(150.0));
                                        if ui.add_enabled(!name.trim().is_empty(), egui::Button::new(tr("Add"))).clicked() {
                                            to_material = Some((None, Some(name.trim().to_string())));
                                            name.clear();
                                            ui.close();
                                        }
                                        ui.data_mut(|d| d.insert_temp(id, name));
                                    });
                                })
                                .response
                                .on_hover_text(tr("Save this layer's settings to the material"));
                            });
                            ui.end_row();
                        }

                        let lbl = ui.label(tr("Speed"));
                        ui.add(
                            crate::calc::drag(&mut l.settings.speed_mm_min)
                                .range(1.0..=60_000.0)
                                .speed(10.0)
                                .suffix(" mm/min"),
                        )
                        .labelled_by(lbl.id);
                        ui.end_row();

                        let lbl = ui.label(tr("Power"));
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().slider_width = 110.0;
                            ui.add(
                                egui::Slider::new(&mut l.settings.power_pct, 0.0..=100.0)
                                    .show_value(false),
                            )
                            .labelled_by(lbl.id);
                            ui.add(
                                crate::calc::drag(&mut l.settings.power_pct)
                                    .range(0.0..=100.0)
                                    .max_decimals(1)
                                    .suffix(" %"),
                            )
                            .labelled_by(lbl.id);
                        });
                        ui.end_row();

                        let lbl = ui.label(tr("Passes"));
                        ui.add(crate::calc::drag(&mut l.settings.passes).range(1..=100))
                            .labelled_by(lbl.id);
                        ui.end_row();

                        let has_images = app.doc.layer_has_images(id);
                        if l.mode == LayerMode::Fill || has_images {
                            ui.label(tr("Line interval"));
                            ui.add(
                                crate::calc::drag(&mut l.settings.interval_mm)
                                    .range(0.01..=5.0)
                                    .speed(0.005)
                                    .max_decimals(3)
                                    .suffix(" mm"),
                            )
                            .on_hover_text(
                                tr("Distance between fill lines. 0.1 mm ≈ 254 lines per inch."),
                            );
                            ui.end_row();
                        }
                        let has_vectors = app.doc.shapes_on(id).any(|s| s.image.is_none());
                        if l.mode == LayerMode::Fill && has_vectors {
                            use beamistry_core::FillGrouping;
                            let lbl = ui.label(tr("Angle"));
                            ui.horizontal_wrapped(|ui| {
                                ui.add(
                                    crate::calc::drag(&mut l.fill.angle_deg)
                                        .range(-180.0..=180.0)
                                        .speed(1.0)
                                        .suffix("°"),
                                )
                                .labelled_by(lbl.id)
                                .on_hover_text(tr("Direction of the fill lines. 0° = left to right, 90° = up and down."));
                                for a in [0.0, 45.0, 90.0] {
                                    if ui.small_button(format!("{a:.0}°")).clicked() {
                                        l.fill.angle_deg = a;
                                    }
                                }
                            });
                            ui.end_row();
                            ui.label("");
                            ui.checkbox(&mut l.fill.crosshatch, tr("Cross-hatch"))
                                .on_hover_text(tr("A second fill at right angles: darker, more even results."));
                            ui.end_row();
                            ui.label(tr("Direction"));
                            ui.horizontal_wrapped(|ui| {
                                ui.selectable_value(&mut l.fill.bidirectional, true, tr("Both ways"))
                                    .on_hover_text(tr("Faster: burns on the way back too."));
                                ui.selectable_value(&mut l.fill.bidirectional, false, tr("One way"))
                                    .on_hover_text(tr("Slower, but sharper edges on machines with backlash."));
                            });
                            ui.end_row();
                            ui.label(tr("Fill shapes"));
                            ui.horizontal_wrapped(|ui| {
                                ui.selectable_value(&mut l.fill.grouping, FillGrouping::Together, tr("Together"))
                                    .on_hover_text(tr("One sweep over everything: best for text and shapes side by side."));
                                ui.selectable_value(&mut l.fill.grouping, FillGrouping::ShapeByShape, tr("One by one"))
                                    .on_hover_text(tr("Finish each shape before the next: less travel when shapes are far apart."));
                            });
                            ui.end_row();
                            let lbl = ui.label(tr("Overscan"));
                            ui.add(
                                crate::calc::drag(&mut l.fill.overscan_mm)
                                    .range(0.0..=20.0)
                                    .speed(0.1)
                                    .suffix(" mm"),
                            )
                            .labelled_by(lbl.id)
                            .on_hover_text(tr("Run-up past each line with the laser off, so edges aren't darker."));
                            ui.end_row();
                        }

                        if l.mode == LayerMode::Line && has_vectors {
                            let c = &mut l.cut;
                            let lbl = ui.label(tr("Line width"));
                            ui.horizontal_wrapped(|ui| {
                                ui.add(crate::calc::drag(&mut c.line_width_mm).range(0.0..=20.0).speed(0.02).max_decimals(2).suffix(" mm"))
                                    .labelled_by(lbl.id)
                                    .on_hover_text(tr("A thick outline: wider than the beam is burnt as lines side by side. For text, a bold outline of each letter instead of a fill. 0 = one line."));
                                if c.line_width_mm > c.line_step_mm {
                                    egui::ComboBox::from_id_salt("line-side")
                                        .selected_text(tr(c.line_side.label()))
                                        .show_ui(ui, |ui| {
                                            for side in beamistry_core::LineSide::ALL {
                                                ui.selectable_value(&mut c.line_side, side, tr(side.label()));
                                            }
                                        });
                                }
                            });
                            ui.end_row();
                            if c.line_width_mm > c.line_step_mm {
                                let lbl = ui.label(tr("Line spacing"));
                                ui.add(crate::calc::drag(&mut c.line_step_mm).range(0.02..=2.0).speed(0.005).max_decimals(3).suffix(" mm"))
                                    .labelled_by(lbl.id)
                                    .on_hover_text(tr("Distance between the lines that make the width: about the spot size. Smaller is more even but slower."));
                                ui.end_row();
                            }
                            let lbl = ui.label(tr("Kerf"));
                            ui.add(crate::calc::drag(&mut c.kerf_mm).range(0.0..=2.0).speed(0.005).max_decimals(3).suffix(" mm"))
                                .labelled_by(lbl.id)
                                .on_hover_text(tr("Width the beam burns away. Outlines move out and holes move in by half of it, so parts come out the size you drew. Measure it with Make › Kerf test. 0 = off."));
                            ui.end_row();
                            ui.label(tr("Order"));
                            ui.checkbox(&mut c.inside_first, tr("Holes before outlines"))
                                .on_hover_text(tr("Cuts shapes that sit inside others first, so a part doesn't move once it's cut free."));
                            ui.end_row();
                            let lbl = ui.label(tr("Tabs"));
                            ui.horizontal_wrapped(|ui| {
                                ui.add(crate::calc::drag(&mut c.tabs).range(0..=50))
                                    .labelled_by(lbl.id)
                                    .on_hover_text(tr("Small uncut bridges on each part's outline, so parts stay in the sheet. 0 = none."));
                                ui.add_enabled(c.tabs > 0, crate::calc::drag(&mut c.tab_width_mm).range(0.05..=10.0).speed(0.05).suffix(" mm"))
                                    .on_hover_text(tr("Width of each tab"));
                            });
                            ui.end_row();
                            let lbl = ui.label(tr("Lead-in"));
                            ui.add(crate::calc::drag(&mut c.lead_in_mm).range(0.0..=10.0).speed(0.05).suffix(" mm"))
                                .labelled_by(lbl.id)
                                .on_hover_text(tr("Start the cut this far away on the waste side, so the start mark isn't on the part. 0 = off."));
                            ui.end_row();
                            let lbl = ui.label(tr("Overcut"));
                            ui.add(crate::calc::drag(&mut c.overcut_mm).range(0.0..=10.0).speed(0.05).suffix(" mm"))
                                .labelled_by(lbl.id)
                                .on_hover_text(tr("Keep cutting this far past the start, so the cut is sure to close. Not used with tabs."));
                            ui.end_row();
                        }
                        {
                            use beamistry_core::AirMode;
                            ui.label(tr("Air assist"));
                            ui.horizontal_wrapped(|ui| {
                                ui.selectable_value(&mut l.cut.air, AirMode::Machine, tr("As set"))
                                    .on_hover_text(tr("Leave air assist as the machine's job settings have it."));
                                ui.selectable_value(&mut l.cut.air, AirMode::On, tr("On"));
                                ui.selectable_value(&mut l.cut.air, AirMode::Off, tr("Off"))
                                    .on_hover_text(tr("Off for engraving: less dust blown into the surface."));
                            });
                            ui.end_row();
                        }
                        {
                            let lbl = ui.label(tr("Focus offset"));
                            ui.add_enabled(has_z, crate::calc::drag(&mut l.z_offset_mm).range(-20.0..=40.0).speed(0.1).suffix(" mm"))
                                .labelled_by(lbl.id)
                                .on_hover_text(tr("+ lifts the laser out of focus for this layer: softer, wider marks (polishing, shading). 0 = in focus."))
                                .on_disabled_hover_text(tr("Needs a Z axis (Settings › Machine)"));
                            ui.end_row();
                            ui.label(tr("Devices"));
                            ui.vertical(|ui| {
                                let mut remove = None;
                                for (k, o) in l.outputs.iter_mut().enumerate() {
                                    ui.horizontal(|ui| {
                                        egui::ComboBox::from_id_salt(("layer-out", k))
                                            .selected_text(if o.device.is_empty() { tr("Choose…").to_string() } else { o.device.clone() })
                                            .width(110.0)
                                            .show_ui(ui, |ui| {
                                                for n in &device_names {
                                                    ui.selectable_value(&mut o.device, n.clone(), n);
                                                }
                                            });
                                        ui.add(crate::calc::drag(&mut o.level_pct).range(0.0..=100.0).speed(1.0).suffix(" %"));
                                        if ui.small_button("×").on_hover_text(tr("Remove")).clicked() {
                                            remove = Some(k);
                                        }
                                    });
                                }
                                if let Some(k) = remove {
                                    l.outputs.remove(k);
                                }
                                if device_names.is_empty() {
                                    ui.label(RichText::new(tr("Add fans and other devices in Settings › Devices to set them per layer.")).small().color(theme::muted()));
                                } else if ui
                                    .small_button(tr("+ Fan or device level"))
                                    .on_hover_text(tr("e.g. a cooling fan at 60 % while this layer runs; it goes back afterwards"))
                                    .clicked()
                                {
                                    l.outputs.push(beamistry_core::OutputLevel { device: device_names[0].clone(), level_pct: 100.0 });
                                }
                            });
                            ui.end_row();
                        }

                        if has_images {
                            use beamistry_core::ImageMode;
                            ui.label(tr("Image"));
                            ui.horizontal_wrapped(|ui| {
                                ui.selectable_value(&mut l.image.mode, ImageMode::Dither, tr("Dither"))
                                    .on_hover_text(tr("Dots at full power; best for diode lasers and photos"));
                                ui.selectable_value(&mut l.image.mode, ImageMode::Grayscale, tr("Grayscale"))
                                    .on_hover_text(tr("Power follows brightness; best for wood and leather"));
                                ui.selectable_value(&mut l.image.mode, ImageMode::Threshold, tr("Threshold"))
                                    .on_hover_text(tr("Black and white only; best for logos"));
                            });
                            ui.end_row();
                            match l.image.mode {
                                ImageMode::Grayscale => {
                                    let lbl = ui.label(tr("Min power"));
                                    ui.add(
                                        crate::calc::drag(&mut l.image.min_power_pct)
                                            .range(0.0..=100.0)
                                            .suffix(" %"),
                                    )
                                    .labelled_by(lbl.id)
                                    .on_hover_text(tr("Power for the lightest grey that still burns"));
                                    ui.end_row();
                                }
                                ImageMode::Threshold => {
                                    let lbl = ui.label(tr("Threshold"));
                                    ui.add(egui::Slider::new(&mut l.image.threshold, 1..=254))
                                        .labelled_by(lbl.id)
                                        .on_hover_text(tr("Pixels darker than this are burned"));
                                    ui.end_row();
                                }
                                ImageMode::Dither => {
                                    use beamistry_core::DitherKind;
                                    let lbl = ui.label(tr("Pattern"));
                                    egui::ComboBox::from_id_salt("dither-kind")
                                        .selected_text(tr(l.image.dither.label()))
                                        .show_ui(ui, |ui| {
                                            for k in DitherKind::ALL {
                                                ui.selectable_value(&mut l.image.dither, k, tr(k.label()))
                                                    .on_hover_text(tr(k.hint()));
                                            }
                                        })
                                        .response
                                        .labelled_by(lbl.id)
                                        .on_hover_text(tr(l.image.dither.hint()));
                                    ui.end_row();
                                }
                            }
                            let lbl = ui.label(tr("Brightness"));
                            ui.add(egui::Slider::new(&mut l.image.brightness, -100.0..=100.0).step_by(1.0))
                                .labelled_by(lbl.id);
                            ui.end_row();
                            let lbl = ui.label(tr("Contrast"));
                            ui.add(egui::Slider::new(&mut l.image.contrast, -100.0..=100.0).step_by(1.0))
                                .labelled_by(lbl.id);
                            ui.end_row();
                            let lbl = ui.label(tr("Gamma"));
                            ui.add(egui::Slider::new(&mut l.image.gamma, 0.2..=4.0).step_by(0.05))
                                .labelled_by(lbl.id)
                                .on_hover_text(tr("Above 1 opens up dark areas; below 1 deepens them."));
                            ui.end_row();
                            ui.label("");
                            ui.horizontal_wrapped(|ui| {
                                if ui.small_button(tr("Reset adjustments")).clicked() {
                                    l.image.brightness = 0.0;
                                    l.image.contrast = 0.0;
                                    l.image.gamma = 1.0;
                                }
                            });
                            ui.end_row();
                            ui.label("");
                            ui.checkbox(&mut l.image.invert, tr("Invert (burn light areas)"));
                            ui.end_row();
                            ui.label(tr("Direction"));
                            ui.horizontal_wrapped(|ui| {
                                ui.selectable_value(&mut l.image.bidirectional, true, tr("Both ways"));
                                ui.selectable_value(&mut l.image.bidirectional, false, tr("One way"))
                                    .on_hover_text(tr("Slower, but no offset between lines on machines with backlash."));
                            });
                            ui.end_row();
                            ui.label(tr("Show"));
                            ui.horizontal_wrapped(|ui| {
                                ui.selectable_value(&mut show_result, false, tr("Original"));
                                ui.selectable_value(&mut show_result, true, tr("Result"))
                                    .on_hover_text(tr("How the engraving will look with these settings."));
                            });
                            ui.end_row();
                            let lbl = ui.label(tr("Overscan"));
                            ui.add(
                                crate::calc::drag(&mut l.image.overscan_mm)
                                    .range(0.0..=20.0)
                                    .speed(0.1)
                                    .suffix(" mm"),
                            )
                            .labelled_by(lbl.id)
                            .on_hover_text(tr("Extra run-up beyond each line so the head is at full speed while burning"));
                            ui.end_row();
                        }

                        ui.label(tr("Output"));
                        ui.checkbox(&mut l.enabled, tr("Send to machine"));
                        ui.end_row();

                        ui.label(tr("Order"));
                        ui.horizontal_wrapped(|ui| {
                            if ui.small_button(tr("Run earlier")).clicked() {
                                move_dir = Some(true);
                            }
                            if ui.small_button(tr("Run later")).clicked() {
                                move_dir = Some(false);
                            }
                        });
                        ui.end_row();
                    });
                ui.add_space(6.0);
                crate::follow_ui::editor(ui, ("layer", id), &mut l.follow_ups, has_z);
            });
            app.show_image_result = show_result;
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
                app.apply_operation(id, &op);
            }
            if let Some((op, name)) = to_material {
                app.layer_to_material(id, op.as_deref(), name);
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
        theme::section_label(
            ui,
            &crate::i18n::tf("Selection · {}", &[&app.selection.len()]),
        );
        theme::card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            let (mut x, mut y, mut w, mut h) = (b.x0, b.y0, b.width(), b.height());
            let mut changed = None;
            egui::Grid::new("sel")
                .num_columns(4)
                .spacing(vec2(8.0, 8.0))
                .show(ui, |ui| {
                    let field = |ui: &mut Ui, v: &mut f64| {
                        ui.add(
                            crate::calc::drag(v)
                                .speed(0.5)
                                .max_decimals(2)
                                .suffix(" mm"),
                        )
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
                    let lock = app.keep_ratio;
                    ui.label("W");
                    if field(ui, &mut w) && w > 0.01 && b.width() > 1e-9 {
                        let f = w / b.width();
                        changed = Some(if lock {
                            scale_about(b.origin(), f)
                        } else {
                            scale_xy_about(b.origin(), f, 1.0)
                        });
                    }
                    ui.label("H");
                    if field(ui, &mut h) && h > 0.01 && b.height() > 1e-9 {
                        let f = h / b.height();
                        changed = Some(if lock {
                            scale_about(b.origin(), f)
                        } else {
                            scale_xy_about(b.origin(), 1.0, f)
                        });
                    }
                    ui.end_row();
                });
            ui.horizontal_wrapped(|ui| {
                ui.checkbox(&mut app.keep_ratio, tr("Keep proportions"))
                    .on_hover_text(tr("Untick to change width and height separately (stretch)"));
            });
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                if ui
                    .button(tr("Rotate left"))
                    .on_hover_text(tr("Rotate counter-clockwise"))
                    .clicked()
                {
                    app.transform_selection_about_center(Affine::rotate(
                        std::f64::consts::FRAC_PI_2,
                    ));
                }
                if ui
                    .button(tr("Rotate right"))
                    .on_hover_text(tr("Rotate clockwise"))
                    .clicked()
                {
                    app.transform_selection_about_center(Affine::rotate(
                        -std::f64::consts::FRAC_PI_2,
                    ));
                }
                if ui.button(tr("Flip H")).clicked() {
                    app.transform_selection_about_center(Affine::FLIP_X);
                }
                if ui.button(tr("Flip V")).clicked() {
                    app.transform_selection_about_center(Affine::FLIP_Y);
                }
            });
            ui.horizontal_wrapped(|ui| {
                if app.selection_grouped() {
                    ui.label(
                        RichText::new(tr("Grouped: moves as one"))
                            .size(12.0)
                            .color(theme::accent()),
                    );
                    if ui.small_button(tr("Ungroup")).clicked() {
                        app.ungroup_selection();
                    }
                } else if app.selection.len() >= 2
                    && ui
                        .small_button(tr("Group"))
                        .on_hover_text(tr(
                            "Keep these together: they select and move as one (Ctrl/Cmd+G)",
                        ))
                        .clicked()
                {
                    app.group_selection();
                }
            });
            ui.horizontal_wrapped(|ui| {
                if ui
                    .small_button(tr("Copy"))
                    .on_hover_text(tr("Ctrl/Cmd+C"))
                    .clicked()
                {
                    app.copy_selection();
                    ui.ctx().copy_text(tr("Beamistry shapes").into());
                }
                if ui
                    .add_enabled(
                        !app.clipboard.is_empty(),
                        egui::Button::new(tr("Paste")).small(),
                    )
                    .on_hover_text(tr("Ctrl/Cmd+V"))
                    .clicked()
                {
                    app.paste();
                }
                if ui
                    .small_button(tr("Duplicate"))
                    .on_hover_text(tr("Ctrl/Cmd+D"))
                    .clicked()
                {
                    app.duplicate_selection();
                }
                if ui
                    .small_button(tr("Matrix…"))
                    .on_hover_text(tr("Copies in rows and columns, like 3 × 3 or 10 × 2"))
                    .clicked()
                {
                    app.edit.array = Some(Default::default());
                }
                if ui
                    .small_button(tr("Arrange on material…"))
                    .on_hover_text(tr(
                        "Packs the parts close together, with as many copies as you ask for",
                    ))
                    .clicked()
                {
                    app.edit.nest = Some(Default::default());
                }
                if ui.small_button(tr("Delete")).clicked() {
                    app.delete_selection();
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
        theme::section_label(ui, tr("Job"));
        let problem = app.bounds_problem();
        let stats = app.planned().stats;
        let planning = app.planning();
        theme::card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new(format_duration(stats.est_seconds))
                        .size(18.0)
                        .strong(),
                );
                ui.label(RichText::new(tr("estimated")).color(theme::muted()));
                if planning {
                    ui.spinner().on_hover_text(tr("Calculating the toolpath…"));
                }
            });
            ui.label(
                RichText::new(tf(
                    "Laser on {} mm · travel {} mm",
                    &[
                        &format!("{:.0}", stats.cut_mm),
                        &format!("{:.0}", stats.travel_mm),
                    ],
                ))
                .color(theme::muted())
                .size(12.0),
            );
            if let Some(p) = problem {
                ui.add_space(4.0);
                ui.label(RichText::new(p.to_string()).color(theme::warn()));
            }
            if !app.preview {
                ui.add_space(6.0);
                if ui
                    .button(tr("Preview the job (P)"))
                    .on_hover_text(tr("Play the job as the machine will run it: moves, laser power, speeds, air assist and devices"))
                    .clicked()
                {
                    app.preview = true;
                }
            }
        });
    }
}

fn scale_xy_about(o: kurbo::Point, fx: f64, fy: f64) -> Affine {
    Affine::translate(o.to_vec2())
        * Affine::scale_non_uniform(fx, fy)
        * Affine::translate(-o.to_vec2())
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
            ui.heading(tr("Start the job?"));
            ui.add_space(6.0);
            ui.label(tr("The laser will fire. Before you start:"));
            for item in [
                "Wear safety glasses rated for your laser",
                "Turn on ventilation or air assist",
                "Stay with the machine the whole time",
            ] {
                ui.label(format!("•  {}", tr(item)));
            }
            ui.add_space(6.0);
            let est = app.planned().stats.est_seconds;
            ui.label(
                RichText::new(tf("Estimated time: {}", &[&format_duration(est)]))
                    .color(theme::muted()),
            );
            ui.add_space(10.0);
            let mut decision = None;
            ui.horizontal_wrapped(|ui| {
                if ui.add(theme::primary_button(tr("Start job"))).clicked() {
                    decision = Some(true);
                }
                if ui.button(tr("Cancel")).clicked() {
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
            ui.heading(tf("Run \"{}\"?", &[&name]));
            ui.add_space(8.0);
            let mut decision = None;
            ui.horizontal_wrapped(|ui| {
                if ui.add(theme::primary_button(tr("Run"))).clicked() {
                    decision = Some(true);
                }
                if ui.button(tr("Cancel")).clicked() {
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
            ui.heading(tr("Beamistry"));
            ui.label(tf("Version {}", &[&crate::update::current_version()]));
            ui.add_space(6.0);
            ui.label(tr(
                "Laser design and control built for Klipper machines: printers with a laser head, toolchangers and Klipper lasers.",
            ));
            ui.horizontal_wrapped(|ui| {
                ui.label(tr("Developed by"));
                ui.hyperlink_to("MCervi42", "https://github.com/MCervi42");
            });
            ui.horizontal_wrapped(|ui| {
                ui.hyperlink_to(tr("Source code"), crate::update::REPO_URL);
                ui.label("·");
                ui.hyperlink_to(tr("Releases"), format!("{}/releases", crate::update::REPO_URL));
                ui.label("·");
                ui.hyperlink_to(tr("Report a problem"), format!("{}/issues", crate::update::REPO_URL));
            });
            ui.label(RichText::new(tr("Licensed under AGPL-3.0-or-later.")).color(theme::muted()));
            ui.add_space(8.0);
            ui.button(tr("Close")).clicked()
        });
        if modal.inner || modal.should_close() {
            app.about_open = false;
        }
    }
}

/// Corners and star shape for the polygon tool.
fn polygon_card(app: &mut App, ui: &mut Ui) {
    if app.tool != crate::app::Tool::Polygon {
        return;
    }
    ui.add_space(8.0);
    theme::section_label(ui, tr("Polygon"));
    theme::card().show(ui, |ui| {
        ui.set_width(ui.available_width());
        let st = &mut app.settings;
        egui::Grid::new("poly-card")
            .num_columns(2)
            .spacing(vec2(10.0, 6.0))
            .show(ui, |ui| {
                let l = ui.label(tr("Corners"));
                ui.add(egui::Slider::new(&mut st.poly_sides, 3..=32))
                    .labelled_by(l.id);
                ui.end_row();
                let l = ui.label(tr("Shape"));
                ui.horizontal(|ui| {
                    ui.selectable_value(&mut st.poly_star, false, tr("Polygon"));
                    ui.selectable_value(&mut st.poly_star, true, tr("Star"));
                })
                .response
                .labelled_by(l.id);
                ui.end_row();
                if st.poly_star {
                    let l = ui.label(tr("Inner points"));
                    ui.add(egui::Slider::new(&mut st.star_inner, 0.1..=0.9).fixed_decimals(2))
                        .labelled_by(l.id)
                        .on_hover_text(tr(
                            "How far in the star's inner corners sit, as a part of its size",
                        ));
                    ui.end_row();
                }
            });
        ui.label(
            RichText::new(tr(
                "Drag on the bed to draw it. Shift keeps it as wide as tall.",
            ))
            .size(11.5)
            .color(theme::muted()),
        );
    });
}

/// Size and corner radius of a selected rectangle, or the radius new
/// rectangles get while the rectangle tool is on.
fn rect_card(app: &mut App, ui: &mut Ui) {
    let sel = match app.selection[..] {
        [id] => app
            .doc
            .shape(id)
            .and_then(|s| s.rect.clone())
            .map(|r| (id, r)),
        _ => None,
    };
    if sel.is_none() && app.tool != crate::app::Tool::Rect {
        return;
    }
    ui.add_space(8.0);
    theme::section_label(ui, tr("Rectangle"));
    theme::card().show(ui, |ui| {
        ui.set_width(ui.available_width());
        match sel {
            Some((id, orig)) => {
                let mut r = orig.clone();
                egui::Grid::new("rect-card")
                    .num_columns(2)
                    .spacing(vec2(10.0, 6.0))
                    .show(ui, |ui| {
                        let l = ui.label(tr("Width"));
                        ui.add(crate::calc::drag(&mut r.w).range(0.1..=5000.0).speed(0.2).suffix(" mm"))
                            .labelled_by(l.id);
                        ui.end_row();
                        let l = ui.label(tr("Height"));
                        ui.add(crate::calc::drag(&mut r.h).range(0.1..=5000.0).speed(0.2).suffix(" mm"))
                            .labelled_by(l.id);
                        ui.end_row();
                        let l = ui.label(tr("Corner radius"));
                        let max = r.max_radius();
                        ui.add(crate::calc::drag(&mut r.radius).range(0.0..=max).speed(0.1).suffix(" mm"))
                            .labelled_by(l.id)
                            .on_hover_text(tr("Rounds all four corners, as a fillet in CAD. At most half the shorter side."));
                        ui.end_row();
                    });
                ui.horizontal_wrapped(|ui| {
                    for v in [0.0, 1.0, 2.0, 5.0] {
                        if ui.small_button(format!("R{v}")).clicked() {
                            r.radius = v;
                        }
                    }
                    if ui.small_button(tr("Round ends")).on_hover_text(tr("Half the shorter side: a slot or a circle")).clicked() {
                        r.radius = r.max_radius();
                    }
                });
                r.radius = r.radius.clamp(0.0, r.max_radius());
                if r != orig {
                    app.settings.rect_radius_mm = r.radius;
                    app.edit_rect(id, r);
                }
            }
            None => {
                let l = ui.label(tr("Corner radius for new rectangles"));
                ui.add(
                    crate::calc::drag(&mut app.settings.rect_radius_mm)
                        .range(0.0..=500.0)
                        .speed(0.1)
                        .suffix(" mm"),
                )
                .labelled_by(l.id);
            }
        }
    });
}

/// Editing for a single selected text shape.
fn text_card(app: &mut App, ui: &mut Ui) {
    use beamistry_core::text::{TextAlign, SINGLE_LINE};
    let [id] = app.selection[..] else { return };
    let Some(orig) = app.doc.shape(id).and_then(|s| s.text.clone()) else {
        return;
    };
    let mut t = orig.clone();
    let families = app.fonts.families();
    let styles = app.fonts.styles(&t.family);
    let scanning = app.fonts.is_scanning();
    let installed = app.fonts.is_installed(&t.family);
    let focus = std::mem::take(&mut app.focus_text);
    ui.add_space(8.0);
    theme::section_label(ui, tr("Text"));
    theme::card().show(ui, |ui| {
        ui.set_width(ui.available_width());
        let edit = ui.add(
            egui::TextEdit::multiline(&mut t.content)
                .desired_rows(2)
                .desired_width(f32::INFINITY)
                .hint_text(tr("Type your text")),
        );
        if focus {
            edit.request_focus();
            // Select everything so typing replaces the placeholder.
            if let Some(mut state) = egui::TextEdit::load_state(ui.ctx(), edit.id) {
                let n = t.content.chars().count();
                state.cursor.set_char_range(Some(egui::text::CCursorRange::two(
                    egui::text::CCursor::new(0),
                    egui::text::CCursor::new(n),
                )));
                state.store(ui.ctx(), edit.id);
            }
        }
        ui.add_space(6.0);
        egui::Grid::new("text-props")
            .num_columns(2)
            .spacing(vec2(12.0, 8.0))
            .show(ui, |ui| {
                let lbl = ui.label(tr("Font"));
                ui.horizontal(|ui| {
                    egui::ComboBox::from_id_salt("text-font")
                        .selected_text(&t.family)
                        .width(170.0)
                        .height(360.0)
                        .show_ui(ui, |ui| {
                            let filter_id = egui::Id::unique("font-filter");
                            let mut filter: String =
                                ui.data_mut(|d| d.get_temp(filter_id).unwrap_or_default());
                            let search = ui.add(
                                egui::TextEdit::singleline(&mut filter)
                                    .hint_text(tr("Type to search fonts"))
                                    .desired_width(160.0),
                            );
                            // Typing goes straight into the search.
                            if !search.has_focus() && !ui.ctx().memory(|m| m.focused().is_some()) {
                                search.request_focus();
                            }
                            ui.data_mut(|d| d.insert_temp(filter_id, filter.clone()));
                            let words: Vec<String> =
                                filter.to_lowercase().split_whitespace().map(str::to_string).collect();
                            let matches: Vec<&String> = families
                                .iter()
                                .filter(|x| {
                                    let x = x.to_lowercase();
                                    words.iter().all(|w| x.contains(w.as_str()))
                                })
                                .collect();
                            if matches.is_empty() {
                                ui.label(RichText::new(tr("No fonts match")).color(theme::muted()));
                            }
                            if search.lost_focus()
                                && ui.input(|i| i.key_pressed(egui::Key::Enter))
                            {
                                if let Some(first) = matches.first() {
                                    t.family = (*first).clone();
                                    ui.data_mut(|d| d.insert_temp(filter_id, String::new()));
                                    ui.close();
                                }
                            }
                            for fam in matches {
                                let tip = if fam == SINGLE_LINE {
                                    tr("Built-in single-stroke font: one pass per letter, best for scoring on Line layers.")
                                } else {
                                    ""
                                };
                                let r = ui.selectable_value(&mut t.family, fam.clone(), fam);
                                if !tip.is_empty() {
                                    r.on_hover_text(tip);
                                }
                            }
                        })
                        .response
                        .labelled_by(lbl.id);
                    if scanning {
                        ui.spinner().on_hover_text(tr("Looking for installed fonts…"));
                    }
                });
                ui.end_row();
                if styles.len() > 1 {
                    let lbl = ui.label(tr("Style"));
                    egui::ComboBox::from_id_salt("text-style")
                        .selected_text(&t.style)
                        .show_ui(ui, |ui| {
                            for st in &styles {
                                ui.selectable_value(&mut t.style, st.clone(), st);
                            }
                        })
                        .response
                        .labelled_by(lbl.id);
                    ui.end_row();
                }
                let lbl = ui.label(tr("Height"));
                ui.add(
                    crate::calc::drag(&mut t.height_mm)
                        .range(0.5..=500.0)
                        .speed(0.1)
                        .suffix(" mm"),
                )
                .labelled_by(lbl.id)
                .on_hover_text(tr("Height of capital letters."));
                ui.end_row();
                let lbl = ui.label(tr("Letter spacing"));
                ui.add(
                    crate::calc::drag(&mut t.letter_spacing_mm)
                        .range(-20.0..=50.0)
                        .speed(0.05)
                        .suffix(" mm"),
                )
                .labelled_by(lbl.id);
                ui.end_row();
                let lbl = ui.label(tr("Line spacing"));
                ui.add(
                    crate::calc::drag(&mut t.line_spacing)
                        .range(0.5..=5.0)
                        .speed(0.01)
                        .suffix("×"),
                )
                .labelled_by(lbl.id);
                ui.end_row();
                ui.label(tr("Align"));
                ui.horizontal_wrapped(|ui| {
                    ui.selectable_value(&mut t.align, TextAlign::Left, tr("Left"));
                    ui.selectable_value(&mut t.align, TextAlign::Center, tr("Centre"));
                    ui.selectable_value(&mut t.align, TextAlign::Right, tr("Right"));
                });
                ui.end_row();
            });
        if !installed && !scanning {
            ui.label(
                RichText::new(tf(
                    "\"{}\" isn't installed on this computer. The saved outline is kept; editing uses the built-in font.",
                    &[&t.family],
                ))
                .color(theme::warn())
                .size(12.0),
            );
        }
        if t.family == SINGLE_LINE {
            t.style = "Regular".into();
        } else if !styles.is_empty() && !styles.contains(&t.style) {
            t.style = styles[0].clone();
        }
    });
    if t.family != orig.family {
        // Keep the style list in step with the new family.
        let st = app.fonts.styles(&t.family);
        if !st.contains(&t.style) {
            t.style = st.first().cloned().unwrap_or_else(|| "Regular".into());
        }
    }
    if t != orig {
        app.edit_text(id, t);
    }
}
