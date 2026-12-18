// SPDX-License-Identifier: AGPL-3.0-or-later
//! Settings: a page with sections on the left, a search box, and a reset
//! button for each section.

use beamistry_core::devices::MACRO_VARIABLES;
use beamistry_core::placement::{Anchor, PlaceMode};
use beamistry_core::{
    Connection, Device, DeviceControl, DeviceKind, Firmware, MacroTrigger, UserMacro,
};
use egui::{vec2, Color32, RichText, Sense, Stroke, Ui};

use crate::app::{App, Phase};
use crate::i18n::tr;
use crate::i18n::{t, Lang};
use crate::theme::{self, Accent};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    General,
    Appearance,
    Editing,
    Machine,
    Devices,
    Macros,
    Jobs,
    Connection,
    Updates,
    About,
}

impl Tab {
    const ALL: [Tab; 10] = [
        Tab::General,
        Tab::Appearance,
        Tab::Editing,
        Tab::Machine,
        Tab::Devices,
        Tab::Macros,
        Tab::Jobs,
        Tab::Connection,
        Tab::Updates,
        Tab::About,
    ];

    fn title(self) -> &'static str {
        match self {
            Tab::General => t("General"),
            Tab::Appearance => t("Appearance"),
            Tab::Machine => t("Machine"),
            Tab::Devices => t("Devices"),
            Tab::Macros => t("Macros"),
            Tab::Jobs => t("Jobs and safety"),
            Tab::Editing => t("Editing"),
            Tab::Connection => t("Connection and phone"),
            Tab::Updates => t("Updates"),
            Tab::About => t("About"),
        }
    }

    fn hint(self) -> &'static str {
        match self {
            Tab::General => t("Language and start-up"),
            Tab::Appearance => t("Theme, colour and size"),
            Tab::Machine => t("Work area, laser, connection, Z"),
            Tab::Devices => t("Fans, lights, air assist"),
            Tab::Macros => t("G-code buttons"),
            Tab::Jobs => t("Checklist, jogging, placement"),
            Tab::Editing => t("Nudging, pasting, undo, zoom, panels"),
            Tab::Connection => t("Reconnecting, backups, phone control"),
            Tab::Updates => t("New versions"),
            Tab::About => t("Version and licence"),
        }
    }

    /// Words the search box matches (English and the current language).
    fn keywords(self) -> &'static [&'static str] {
        match self {
            Tab::General => &[
                "language", "english", "russian", "chinese", "start", "open", "welcome",
            ],
            Tab::Appearance => &[
                "theme",
                "dark",
                "light",
                "accent",
                "colour",
                "color",
                "scale",
                "size",
                "zoom",
                "density",
                "compact",
                "rounding",
                "corner",
                "glow",
                "animation",
                "boot",
                "splash",
                "grid",
                "ruler",
                "origin",
                "table",
                "bed",
                "wood",
                "blueprint",
                "travel",
                "hint",
                "warning",
                "badge",
                "midnight",
                "carbon",
                "contrast",
                "paper",
            ],
            Tab::Machine => &[
                "bed",
                "work area",
                "size",
                "watts",
                "power",
                "laser",
                "speed",
                "travel",
                "s max",
                "url",
                "moonraker",
                "klipper",
                "z",
                "focus",
                "height",
                "lift",
                "pointer",
                "frame",
                "name",
            ],
            Tab::Devices => &[
                "fan", "light", "led", "air", "exhaust", "pump", "relay", "output", "pin",
            ],
            Tab::Macros => &[
                "macro", "gcode", "g-code", "button", "variable", "start", "end",
            ],
            Tab::Jobs => &[
                "history",
                "log",
                "hours",
                "checklist",
                "confirm",
                "jog",
                "step",
                "z step",
                "placement",
                "anchor",
                "position",
                "pointer",
                "safety",
            ],
            Tab::Editing => &[
                "nudge",
                "arrow",
                "paste",
                "copy",
                "duplicate",
                "undo",
                "zoom",
                "wheel",
                "scroll",
                "tooltip",
                "panel",
                "dock",
                "machine panel",
                "attach",
            ],
            Tab::Connection => &[
                "reconnect",
                "connection",
                "backup",
                "phone",
                "port",
                "pointer",
                "continue",
                "interrupted",
                "resume",
            ],
            Tab::Updates => &[
                "update",
                "version",
                "release",
                "pre-release",
                "beta",
                "skip",
            ],
            Tab::About => &["version", "licence", "license", "about", "github"],
        }
    }

    fn matches(self, q: &str) -> bool {
        let q = q.trim().to_lowercase();
        q.is_empty()
            || self.title().to_lowercase().contains(&q)
            || self.hint().to_lowercase().contains(&q)
            || self
                .keywords()
                .iter()
                .any(|k| k.contains(&q) || q.contains(k))
    }
}

pub fn window(app: &mut App, ctx: &egui::Context) {
    if !app.settings_open {
        return;
    }
    let mut open = true;
    let screen = ctx.content_rect();
    crate::theme::window(ctx, t("Settings"))
        .open(&mut open)
        .vscroll(false)
        .default_size(vec2(920.0, 660.0).min(screen.size() - vec2(40.0, 60.0)))
        .pivot(egui::Align2::CENTER_CENTER)
        .default_pos(screen.center())
        .collapsible(false)
        .show(ctx, |ui| {
            ui.horizontal_top(|ui| {
                // Sections.
                ui.vertical(|ui| {
                    ui.set_width(200.0);
                    let id = ui.scope_id().with("settings-search");
                    let mut q: String = ui.data_mut(|d| d.get_temp(id).unwrap_or_default());
                    ui.add(
                        egui::TextEdit::singleline(&mut q)
                            .hint_text(t("Search settings"))
                            .desired_width(192.0)
                            .margin(egui::Margin::symmetric(8, 5)),
                    );
                    ui.data_mut(|d| d.insert_temp(id, q.clone()));
                    ui.add_space(8.0);
                    let shown: Vec<Tab> =
                        Tab::ALL.into_iter().filter(|tab| tab.matches(&q)).collect();
                    if !shown.is_empty() && !shown.contains(&app.settings_tab) {
                        app.settings_tab = shown[0];
                    }
                    for tab in &shown {
                        let on = app.settings_tab == *tab;
                        if side_item(ui, *tab, on).on_hover_text(tab.hint()).clicked() {
                            app.settings_tab = *tab;
                        }
                    }
                    if shown.is_empty() {
                        ui.label(RichText::new(t("Nothing matches")).color(theme::muted()));
                    }
                    ui.add_space(10.0);
                    if ui
                        .add(
                            egui::Button::new(RichText::new(t("Settings explained…")).size(12.0))
                                .frame(false),
                        )
                        .on_hover_text(t("Every setting with a picture and a short explanation"))
                        .clicked()
                    {
                        app.explain_open = true;
                    }
                });
                ui.add_space(6.0);
                ui.separator();
                ui.add_space(6.0);
                // The chosen section.
                ui.vertical(|ui| {
                    let tab = app.settings_tab;
                    ui.horizontal(|ui| {
                        let (r, _) = ui.allocate_exact_size(vec2(30.0, 30.0), Sense::hover());
                        tab_icon(ui.painter(), r, tab);
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 0.0;
                            ui.label(
                                RichText::new(tab.title())
                                    .size(19.0)
                                    .strong()
                                    .color(theme::text()),
                            );
                            ui.label(RichText::new(tab.hint()).size(12.0).color(theme::muted()));
                        });
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if resettable(tab)
                                && ui
                                    .small_button(t("Reset section"))
                                    .on_hover_text(t("Put this section back to the defaults"))
                                    .clicked()
                            {
                                reset(app, tab);
                            }
                        });
                    });
                    ui.add_space(8.0);
                    egui::ScrollArea::vertical()
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width() - 10.0);
                            match tab {
                                Tab::General => general(app, ui),
                                Tab::Appearance => appearance(app, ui),
                                Tab::Machine => machine(app, ui),
                                Tab::Devices => devices(app, ui),
                                Tab::Macros => macros(app, ui),
                                Tab::Jobs => jobs(app, ui),
                                Tab::Editing => editing(app, ui),
                                Tab::Connection => connection(app, ui),
                                Tab::Updates => updates(app, ui),
                                Tab::About => about(app, ui),
                            }
                            ui.add_space(12.0);
                        });
                });
            });
        });
    if !open {
        app.settings_open = false;
    }
}

fn resettable(tab: Tab) -> bool {
    matches!(
        tab,
        Tab::Appearance | Tab::Jobs | Tab::General | Tab::Editing | Tab::Connection
    )
}

fn reset(app: &mut App, tab: Tab) {
    let d = crate::app::Settings::default();
    let s = &mut app.settings;
    match tab {
        Tab::General => {
            s.start_in_design = d.start_in_design;
        }
        Tab::Appearance => s.appearance = d.appearance,
        Tab::Jobs => {
            s.confirm_start = d.confirm_start;
            s.safety_prompts = d.safety_prompts;
            s.show_print_macros = d.show_print_macros;
            s.jog_step_mm = d.jog_step_mm;
            s.jog_feed_mm_min = d.jog_feed_mm_min;
            s.z_step_mm = d.z_step_mm;
            s.placement = d.placement;
        }
        Tab::Editing => {
            s.nudge_mm = d.nudge_mm;
            s.nudge_big_mm = d.nudge_big_mm;
            s.paste_offset_mm = d.paste_offset_mm;
            s.undo_steps = d.undo_steps;
            s.zoom_speed = d.zoom_speed;
            s.invert_zoom = d.invert_zoom;
            s.tooltip_delay_s = d.tooltip_delay_s;
            s.dock_side = d.dock_side;
            s.snap = d.snap;
        }
        Tab::Connection => {
            s.auto_reconnect = d.auto_reconnect;
            s.reconnect_s = d.reconnect_s;
            s.pointer_minutes = d.pointer_minutes;
            s.continue_back = d.continue_back;
            s.backups_keep = d.backups_keep;
        }
        _ => {}
    }
}

/// A sidebar entry: a coloured icon and the section's name.
fn side_item(ui: &mut Ui, tab: Tab, on: bool) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(vec2(196.0, 32.0), Sense::click());
    let p = ui.painter();
    if on {
        p.rect_filled(r, 8.0, theme::accent());
    } else if resp.hovered() {
        p.rect_filled(r, 8.0, theme::surface_hi());
    }
    let icon = egui::Rect::from_min_size(r.min + vec2(6.0, 5.0), vec2(22.0, 22.0));
    tab_icon(p, icon, tab);
    let color = if on {
        theme::accent_text()
    } else {
        theme::text()
    };
    crate::theme::text_elided(
        p,
        egui::pos2(icon.right() + 10.0, r.center().y),
        egui::Align2::LEFT_CENTER,
        tab.title(),
        egui::FontId::proportional(13.5),
        color,
        r.right() - icon.right() - 14.0,
    );
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, tab.title()));
    resp
}

/// A section's icon: a rounded tile in its own colour with a white symbol.
fn tab_icon(p: &egui::Painter, r: egui::Rect, tab: Tab) {
    let n = Tab::ALL.iter().position(|x| *x == tab).unwrap_or(0);
    let (top, bottom) = crate::help::icon_colors(n);
    let rad = r.width() * 0.26;
    crate::art::shadow(p, r, rad, 3.0);
    crate::art::round_grad(p, r, rad, top, bottom);
    let c = r.center();
    let s = r.width() / 22.0;
    let w = Color32::WHITE;
    let st = Stroke::new(1.6 * s, w);
    let pt = |x: f32, y: f32| c + vec2(x * s, y * s);
    match tab {
        Tab::General => {
            // A gear.
            for k in 0..8 {
                let a = k as f32 / 8.0 * std::f32::consts::TAU;
                let d = vec2(a.cos(), a.sin());
                p.line_segment([c + d * 5.0 * s, c + d * 7.5 * s], Stroke::new(2.4 * s, w));
            }
            p.circle_stroke(c, 5.0 * s, Stroke::new(2.0 * s, w));
            p.circle_filled(c, 1.6 * s, w);
        }
        Tab::Appearance => {
            p.circle_stroke(c, 6.5 * s, st);
            let half: Vec<egui::Pos2> = (0..=16)
                .map(|k| {
                    let a = -std::f32::consts::FRAC_PI_2 + k as f32 / 16.0 * std::f32::consts::PI;
                    c + vec2(a.cos(), a.sin()) * 6.5 * s
                })
                .collect();
            p.add(egui::Shape::convex_polygon(half, w, Stroke::NONE));
        }
        Tab::Editing => {
            // A pencil.
            p.line_segment([pt(-5.0, 5.0), pt(4.0, -4.0)], Stroke::new(3.2 * s, w));
            p.add(egui::Shape::convex_polygon(
                vec![pt(-6.5, 6.5), pt(-6.2, 3.6), pt(-3.6, 6.2)],
                w,
                Stroke::NONE,
            ));
            p.line_segment(
                [pt(4.6, -4.6), pt(6.0, -6.0)],
                Stroke::new(3.2 * s, w.gamma_multiply(0.7)),
            );
        }
        Tab::Machine => {
            // The laser head and its beam.
            p.rect_filled(
                egui::Rect::from_center_size(pt(0.0, -3.0), vec2(9.0 * s, 7.0 * s)),
                1.5 * s,
                w,
            );
            p.line_segment([pt(0.0, 1.0), pt(0.0, 6.5)], Stroke::new(1.8 * s, w));
            p.line_segment([pt(-5.0, 7.0), pt(5.0, 7.0)], Stroke::new(1.4 * s, w));
        }
        Tab::Devices => {
            // A fan.
            for k in 0..3 {
                let a = k as f32 / 3.0 * std::f32::consts::TAU;
                let d = vec2(a.cos(), a.sin());
                let n = vec2(-d.y, d.x);
                p.add(egui::Shape::convex_polygon(
                    vec![
                        c + d * 1.5 * s,
                        c + d * 6.5 * s + n * 2.5 * s,
                        c + d * 7.0 * s - n * 1.5 * s,
                    ],
                    w,
                    Stroke::NONE,
                ));
            }
            p.circle_filled(c, 2.0 * s, w);
        }
        Tab::Macros => {
            // A play button: things that run.
            p.add(egui::Shape::convex_polygon(
                vec![pt(-3.5, -5.5), pt(5.5, 0.0), pt(-3.5, 5.5)],
                w,
                Stroke::NONE,
            ));
        }
        Tab::Jobs => {
            // A shield with a tick.
            let shield = vec![
                pt(0.0, -7.0),
                pt(6.0, -4.5),
                pt(5.0, 2.5),
                pt(0.0, 7.0),
                pt(-5.0, 2.5),
                pt(-6.0, -4.5),
            ];
            p.add(egui::Shape::convex_polygon(shield, w, Stroke::NONE));
            let tick = Stroke::new(1.6 * s, bottom);
            p.line_segment([pt(-2.5, 0.0), pt(-0.5, 2.2)], tick);
            p.line_segment([pt(-0.5, 2.2), pt(3.0, -2.5)], tick);
        }
        Tab::Connection => {
            // Signal arcs.
            for (k, rad) in [3.0f32, 6.0, 9.0].iter().enumerate() {
                let o = pt(0.0, 5.0);
                let arc: Vec<egui::Pos2> = (0..=12)
                    .map(|i| {
                        let a = -std::f32::consts::FRAC_PI_2 + (i as f32 / 12.0 - 0.5) * 1.6;
                        o + vec2(a.cos(), a.sin()) * *rad * s
                    })
                    .collect();
                if k > 0 {
                    p.add(egui::Shape::line(arc, st));
                }
            }
            p.circle_filled(pt(0.0, 5.0), 1.6 * s, w);
        }
        Tab::Updates => {
            // An arrow down into a tray.
            p.line_segment([pt(0.0, -6.5), pt(0.0, 2.5)], st);
            p.line_segment([pt(-3.5, -1.0), pt(0.0, 2.5)], st);
            p.line_segment([pt(3.5, -1.0), pt(0.0, 2.5)], st);
            p.add(egui::Shape::line(
                vec![pt(-6.0, 2.5), pt(-6.0, 6.5), pt(6.0, 6.5), pt(6.0, 2.5)],
                st,
            ));
        }
        Tab::About => {
            p.circle_filled(pt(0.0, -5.0), 1.5 * s, w);
            p.line_segment([pt(0.0, -2.0), pt(0.0, 6.0)], Stroke::new(2.2 * s, w));
        }
    }
}

/// A section's title above its group of settings.
fn section(ui: &mut Ui, text: &str) {
    ui.add_space(6.0);
    ui.label(
        RichText::new(text)
            .size(12.5)
            .strong()
            .color(theme::muted()),
    );
    ui.add_space(2.0);
}

/// A rounded group of settings, like a card.
fn group_frame() -> egui::Frame {
    egui::Frame::new()
        .fill(theme::surface())
        .stroke(Stroke::new(1.0, theme::border()))
        .corner_radius(10)
        .inner_margin(egui::Margin::symmetric(14, 6))
}

/// Free-form content in a rounded group.
fn group(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    group_frame().show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.add_space(4.0);
        add(ui);
        ui.add_space(4.0);
    });
    ui.add_space(6.0);
}

/// One setting: its name on the left (with the ⓘ when there's an
/// explanation), the control on the right and a line of help under it.
/// Rows in a group are divided by hairlines.
fn row_x(
    ui: &mut Ui,
    label: &str,
    topic: Option<&str>,
    add: impl FnOnce(&mut Ui) -> egui::Response,
    help: &str,
) {
    let key = ui.scope_id().with("rows");
    let n: usize = ui.data(|d| d.get_temp(key).unwrap_or(0));
    ui.data_mut(|d| d.insert_temp(key, n + 1));
    if n > 0 {
        ui.add(egui::Separator::default().spacing(8.0).horizontal());
    } else {
        ui.add_space(4.0);
    }
    ui.horizontal_top(|ui| {
        let lw = (ui.available_width() * 0.34).clamp(120.0, 210.0);
        let l = ui
            .allocate_ui_with_layout(
                vec2(lw, 0.0),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    ui.set_width(lw);
                    ui.add_space(3.0);
                    match topic {
                        Some(id) => crate::help::label(ui, label, id),
                        None => ui.add(egui::Label::new(label).wrap()),
                    }
                },
            )
            .inner;
        ui.vertical(|ui| {
            let r = add(ui).labelled_by(l.id);
            if let Some(id) = topic {
                use crate::help::Explain;
                r.explain(id);
            }
            if !help.is_empty() {
                ui.add(
                    egui::Label::new(RichText::new(help).color(theme::muted()).size(11.5)).wrap(),
                );
            }
        });
    });
    ui.add_space(4.0);
}

fn row(ui: &mut Ui, label: &str, add: impl FnOnce(&mut Ui) -> egui::Response, help: &str) {
    row_x(ui, label, None, add, help);
}

/// A row with an explanation (see [`crate::help`]).
fn rowh(
    ui: &mut Ui,
    label: &str,
    topic: &str,
    add: impl FnOnce(&mut Ui) -> egui::Response,
    help: &str,
) {
    row_x(ui, label, Some(topic), add, help);
}

/// A group of rows.
fn grid(ui: &mut Ui, id: &str, add: impl FnOnce(&mut Ui)) {
    group_frame().show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.push_id(id, |ui| {
            let key = ui.scope_id().with("rows");
            ui.data_mut(|d| d.insert_temp(key, 0usize));
            add(ui);
        });
    });
    ui.add_space(6.0);
}

fn general(app: &mut App, ui: &mut Ui) {
    grid(ui, "general", |ui| {
        let s = &mut app.settings;
        row(
            ui,
            t("Language"),
            |ui| {
                let r = egui::ComboBox::from_id_salt("lang")
                    .selected_text(s.language.native_name())
                    .show_ui(ui, |ui| {
                        for l in Lang::ALL {
                            ui.selectable_value(&mut s.language, l, l.native_name());
                        }
                    });
                r.response
            },
            t("Some texts may still be in English while translations are completed."),
        );
        row(
            ui,
            t("When Beamistry opens"),
            |ui| {
                ui.vertical(|ui| {
                    ui.radio_value(
                        &mut s.start_in_design,
                        false,
                        t("Start at Machine (guided)"),
                    );
                    ui.radio_value(&mut s.start_in_design, true, t("Go straight to Design"));
                })
                .response
            },
            "",
        );
    });
    ui.add_space(10.0);
    section(ui, t("Help"));
    group(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            if ui.button(t("Take the tour")).clicked() {
                app.settings_open = false;
                crate::welcome::Tour::start(app);
            }
            if ui.button(t("Read the safety notes again")).clicked() {
                app.settings_open = false;
                app.settings.ack_version = 0;
            }
            if ui.button(t("Settings explained…")).clicked() {
                app.explain_open = true;
            }
        });
        ui.label(
            RichText::new(t(
                "Point at a setting, or at the small i beside its name, to see what it does.",
            ))
            .size(11.5)
            .color(theme::muted()),
        );
    });
}

/// A clickable tile with a little painted preview.
fn preview_tile(
    ui: &mut Ui,
    selected: bool,
    label: &str,
    size: egui::Vec2,
    paint: impl FnOnce(&egui::Painter, egui::Rect),
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(size + vec2(0.0, 20.0), Sense::click());
    let art = egui::Rect::from_min_size(rect.min, size);
    let p = ui.painter_at(rect);
    let r = theme::card_radius();
    paint(&p.with_clip_rect(art), art);
    let stroke = if selected {
        Stroke::new(2.0, theme::accent())
    } else if resp.hovered() {
        Stroke::new(1.0, theme::border_hi())
    } else {
        Stroke::new(1.0, theme::border())
    };
    p.rect_stroke(art, r, stroke, egui::StrokeKind::Inside);
    if selected && theme::glow_on() {
        p.rect_stroke(
            art.expand(2.0),
            r + 2,
            Stroke::new(3.0, theme::accent().gamma_multiply(0.25)),
            egui::StrokeKind::Outside,
        );
    }
    p.text(
        egui::pos2(art.center().x, art.bottom() + 4.0),
        egui::Align2::CENTER_TOP,
        label,
        egui::FontId::proportional(12.0),
        if selected {
            theme::text()
        } else {
            theme::muted()
        },
    );
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, selected, label));
    resp
}

fn appearance(app: &mut App, ui: &mut Ui) {
    use crate::theme::{BedStyle, Density, ThemePreset};
    let light_os = ui.ctx().system_theme() == Some(egui::Theme::Light);
    let a = &mut app.settings.appearance;
    let (accent, _) = a.accent.colors(a.custom_accent);

    section(ui, t("Theme"));
    group(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(12.0, 12.0);
            for preset in ThemePreset::ALL {
                let pal = preset.palette(light_os);
                let resp = preview_tile(
                    ui,
                    a.theme == preset,
                    t(preset.label()),
                    vec2(132.0, 82.0),
                    |p, r| {
                        // A tiny window: panel, side bar, canvas with a bed, a button.
                        p.rect_filled(r, 0.0, pal.bg);
                        let side = egui::Rect::from_min_max(
                            egui::pos2(r.right() - 40.0, r.top()),
                            r.right_bottom(),
                        );
                        p.rect_filled(side, 0.0, pal.panel);
                        let top = egui::Rect::from_min_max(
                            r.left_top(),
                            egui::pos2(r.right(), r.top() + 14.0),
                        );
                        p.rect_filled(top, 0.0, pal.panel);
                        p.circle_filled(egui::pos2(r.left() + 8.0, r.top() + 7.0), 3.0, accent);
                        let bed = egui::Rect::from_min_size(
                            egui::pos2(r.left() + 10.0, r.top() + 22.0),
                            vec2(72.0, 50.0),
                        );
                        p.rect_filled(bed, 2.0, pal.bed);
                        p.rect_stroke(
                            bed.shrink(12.0),
                            0.0,
                            Stroke::new(1.5, accent),
                            egui::StrokeKind::Middle,
                        );
                        for k in 0..3 {
                            let row = egui::Rect::from_min_size(
                                egui::pos2(side.left() + 6.0, side.top() + 20.0 + k as f32 * 12.0),
                                vec2(28.0, 7.0),
                            );
                            p.rect_filled(row, 2.0, pal.surface_hi);
                        }
                        let btn = egui::Rect::from_min_size(
                            egui::pos2(side.left() + 6.0, side.bottom() - 16.0),
                            vec2(28.0, 9.0),
                        );
                        p.rect_filled(btn, 2.0, accent);
                    },
                );
                if resp.clicked() {
                    a.theme = preset;
                }
            }
        });
    });

    ui.add_space(14.0);
    section(ui, t("Accent colour"));
    group(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            for acc in Accent::ALL {
                let (c, _) = acc.colors(a.custom_accent);
                let on = a.accent == acc;
                let (rect, resp) = ui.allocate_exact_size(vec2(30.0, 30.0), Sense::click());
                let p = ui.painter();
                if on && theme::glow_on() {
                    theme::glow(p, rect.center(), 22.0, c.gamma_multiply(0.6));
                }
                p.circle_filled(rect.center(), 11.0, c);
                if on {
                    p.circle_stroke(rect.center(), 14.0, Stroke::new(2.0, theme::text()));
                }
                let resp = resp.on_hover_text(t(acc.label()));
                resp.widget_info(|| {
                    egui::WidgetInfo::selected(egui::Role::Button, true, on, acc.label())
                });
                if resp.clicked() {
                    a.accent = acc;
                }
            }
            ui.add_space(8.0);
            let mut c = a.custom_accent;
            let custom_on = a.accent == Accent::Custom;
            let r = ui
                .color_edit_button_srgb(&mut c)
                .on_hover_text(t("Any colour you like"));
            if r.changed() {
                a.custom_accent = c;
                a.accent = Accent::Custom;
            }
            if ui.selectable_label(custom_on, t("Custom")).clicked() {
                a.accent = Accent::Custom;
            }
        });
    });

    ui.add_space(14.0);
    section(ui, t("Interface"));
    grid(ui, "look-ui", |ui| {
        row(
            ui,
            t("Interface size"),
            |ui| {
                ui.horizontal_wrapped(|ui| {
                    for (v, l) in [(0.9, "S"), (1.0, "M"), (1.15, "L"), (1.3, "XL")] {
                        if ui.selectable_label((a.scale - v).abs() < 0.01, l).clicked() {
                            a.scale = v;
                        }
                    }
                    ui.add(
                        egui::Slider::new(&mut a.scale, 0.75..=1.75)
                            .step_by(0.05)
                            .show_value(false),
                    )
                })
                .inner
            },
            "",
        );
        row(
            ui,
            t("Density"),
            |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.selectable_value(&mut a.density, Density::Compact, t("Compact"));
                    ui.selectable_value(&mut a.density, Density::Comfortable, t("Comfortable"));
                    ui.selectable_value(&mut a.density, Density::Spacious, t("Spacious"))
                })
                .inner
            },
            t("Compact fits more on small screens; Spacious is easier on touch screens."),
        );
        row(
            ui,
            t("Corner rounding"),
            |ui| {
                ui.add(
                    egui::Slider::new(&mut a.rounding, 0.0..=14.0)
                        .step_by(1.0)
                        .suffix(" px"),
                )
            },
            "",
        );
        row(
            ui,
            t("Glow"),
            |ui| {
                ui.checkbox(
                    &mut a.glow,
                    t("Soft glow on the laser, running jobs and main buttons"),
                )
            },
            "",
        );
        row(
            ui,
            t("Animations"),
            |ui| {
                ui.checkbox(
                    &mut a.animations,
                    t("Laser pulse, progress and other motion"),
                )
            },
            "",
        );
        row(
            ui,
            t("Boot screen"),
            |ui| {
                ui.checkbox(
                    &mut a.splash,
                    t("Show the boot screen when Beamistry starts"),
                )
            },
            "",
        );
    });

    ui.add_space(14.0);
    section(ui, t("Work table"));
    group(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(12.0, 12.0);
            for bed in BedStyle::ALL {
                let [b, _, gmin, gmaj, _] = bed.colors();
                let resp = preview_tile(
                    ui,
                    a.canvas.bed == bed,
                    t(bed.label()),
                    vec2(96.0, 64.0),
                    |p, r| {
                        p.rect_filled(r, 0.0, b);
                        let mut x = r.left() + 6.0;
                        let mut k = 0;
                        while x < r.right() {
                            let c = if k % 4 == 0 { gmaj } else { gmin };
                            p.line_segment(
                                [egui::pos2(x, r.top()), egui::pos2(x, r.bottom())],
                                Stroke::new(1.0, c),
                            );
                            x += 8.0;
                            k += 1;
                        }
                        let mut y = r.top() + 6.0;
                        k = 0;
                        while y < r.bottom() {
                            let c = if k % 4 == 0 { gmaj } else { gmin };
                            p.line_segment(
                                [egui::pos2(r.left(), y), egui::pos2(r.right(), y)],
                                Stroke::new(1.0, c),
                            );
                            y += 8.0;
                            k += 1;
                        }
                        if bed == BedStyle::Wood {
                            for g in 0..5 {
                                let y0 = r.top() + 8.0 + g as f32 * 12.0;
                                let pts: Vec<egui::Pos2> = (0..=12)
                                    .map(|i| {
                                        let x = r.left() + i as f32 * r.width() / 12.0;
                                        egui::pos2(x, y0 + (i as f32 * 0.9 + g as f32).sin() * 2.0)
                                    })
                                    .collect();
                                p.add(egui::Shape::line(
                                    pts,
                                    Stroke::new(
                                        1.0,
                                        Color32::from_rgba_unmultiplied(150, 110, 60, 40),
                                    ),
                                ));
                            }
                        }
                        p.circle_stroke(r.center(), 12.0, Stroke::new(1.5, accent));
                    },
                );
                if resp.clicked() {
                    a.canvas.bed = bed;
                }
            }
        });
    });
    let c = &mut a.canvas;
    grid(ui, "look-canvas", |ui| {
        row(
            ui,
            t("Grid"),
            |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.checkbox(&mut c.grid, t("Show"));
                    ui.add_enabled_ui(c.grid, |ui| {
                        ui.selectable_value(&mut c.grid_mm, 0.0, t("Auto"));
                        for v in [1.0, 5.0, 10.0] {
                            ui.selectable_value(&mut c.grid_mm, v, format!("{v} mm"));
                        }
                    })
                    .response
                })
                .inner
            },
            "",
        );
        row(
            ui,
            t("Rulers"),
            |ui| ui.checkbox(&mut c.rulers, t("Millimetre scale along the bed edges")),
            "",
        );
        row(
            ui,
            t("Origin"),
            |ui| {
                ui.checkbox(
                    &mut c.origin_marker,
                    t("X and Y arrows at the machine's 0,0"),
                )
            },
            "",
        );
        row(
            ui,
            t("Preview"),
            |ui| {
                ui.vertical(|ui| {
                    ui.checkbox(&mut c.show_travel, t("Show moves with the laser off"));
                    ui.checkbox(&mut c.order_numbers, t("Number the order layers run in"))
                })
                .inner
            },
            "",
        );
        row(
            ui,
            t("Hints"),
            |ui| {
                ui.vertical(|ui| {
                    ui.checkbox(
                        &mut c.hover_info,
                        t("Layer and settings when pointing at a shape"),
                    );
                    ui.checkbox(
                        &mut c.issue_badges,
                        t("Warning badges on shapes with problems"),
                    )
                })
                .inner
            },
            "",
        );
    });
}

fn machine(app: &mut App, ui: &mut Ui) {
    if !app.settings.has_machine() {
        ui.label(t("No machine yet."));
        if ui.button(t("Add a machine")).clicked() {
            app.settings_open = false;
            app.phase = Phase::Machine;
        }
        return;
    }
    // Which machine.
    ui.horizontal(|ui| {
        let l = ui.label(t("Machine"));
        let names: Vec<String> = app
            .settings
            .profiles
            .iter()
            .map(|p| p.name.clone())
            .collect();
        let cur = app.settings.active_profile;
        let combo_w = (ui.available_width() - 200.0).clamp(140.0, 320.0);
        ui.scope(|ui| {
            ui.set_max_width(combo_w);
            egui::ComboBox::from_id_salt("set-machine")
                .width(combo_w)
                .truncate()
                .selected_text(names.get(cur).cloned().unwrap_or_default())
                .show_ui(ui, |ui| {
                    for (n, name) in names.iter().enumerate() {
                        ui.selectable_value(&mut app.settings.active_profile, n, name);
                    }
                })
                .response
                .labelled_by(l.id)
                .on_hover_text(names.get(cur).cloned().unwrap_or_default());
        });
        if ui
            .button(t("Setup assistant…"))
            .on_hover_text(t(
                "Go through the machine setup again (Klipper: re-check and reinstall the config)",
            ))
            .clicked()
        {
            app.settings_open = false;
            app.phase = Phase::Machine;
        }
    });
    ui.add_space(8.0);
    // The calibrations, with what's done.
    let start_cal = egui::CollapsingHeader::new(RichText::new(t("Calibrations")).strong())
        .default_open(false)
        .show(ui, |ui| {
            ui.label(
                RichText::new(t("Worth doing once per machine, in this order."))
                    .color(theme::muted())
                    .size(12.0),
            );
            crate::calib_list::show(app.settings.profile(), ui)
        })
        .body_returned
        .flatten();
    if let Some(c) = start_cal {
        app.settings_open = false;
        c.open(app);
        return;
    }
    let i = app.settings.active_profile;
    let p = &mut app.settings.profiles[i];
    ui.add_space(10.0);
    section(ui, t("Machine"));
    grid(ui, "machine-basic", |ui| {
        row(
            ui,
            t("Name"),
            |ui| ui.add(egui::TextEdit::singleline(&mut p.name).desired_width(220.0)),
            "",
        );
        rowh(
            ui,
            t("Laser power"),
            "watts",
            |ui| {
                ui.add(
                    crate::calc::drag(&mut p.laser_watts)
                        .range(0.5..=200.0)
                        .speed(0.1)
                        .suffix(" W"),
                )
            },
            t("Optical output (not the electrical input). Material presets scale with it."),
        );
    });

    ui.add_space(10.0);
    section(ui, t("Work area"));
    grid(ui, "machine-area", |ui| {
        rowh(
            ui,
            t("Work area"),
            "work_area",
            |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.add(
                        crate::calc::drag(&mut p.bed_width_mm)
                            .range(10.0..=3000.0)
                            .suffix(" mm"),
                    );
                    ui.label("×");
                    ui.add(
                        crate::calc::drag(&mut p.bed_height_mm)
                            .range(10.0..=3000.0)
                            .suffix(" mm"),
                    );
                })
                .response
            },
            t("Width × depth the laser can reach."),
        );
        rowh(
            ui,
            t("Work area starts at"),
            "bed_origin",
            |ui| {
                let r = ui.horizontal_wrapped(|ui| {
                    ui.label("X");
                    let a = ui.add(crate::calc::drag(&mut p.bed_x0_mm).range(-1000.0..=1000.0).speed(0.5).suffix(" mm"));
                    ui.label("Y");
                    let b = ui.add(crate::calc::drag(&mut p.bed_y0_mm).range(-1000.0..=1000.0).speed(0.5).suffix(" mm"));
                    a.changed() || b.changed()
                });
                // Typed in by hand: the printer's limits no longer replace it.
                if r.inner {
                    p.bed_calibrated = true;
                }
                r.response
            },
            t("Where the bed's front-left corner is, in the laser's coordinates. Negative when the head goes past the bed at the endstops. Easiest to measure with the bed and axes guide (Calibrations, above)."),
        );
        rowh(
            ui,
            t("Laser offset"),
            "laser_offset",
            |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label("X");
                    ui.add(crate::calc::drag(&mut p.laser_offset_mm[0]).range(-200.0..=200.0).speed(0.05).suffix(" mm"));
                    ui.label("Y");
                    ui.add(crate::calc::drag(&mut p.laser_offset_mm[1]).range(-200.0..=200.0).speed(0.05).suffix(" mm"))
                })
                .inner
            },
            t("Where the beam lands compared with the position the machine reports. Measure it with Tools › Laser offset calibration."),
        );
    });

    ui.add_space(10.0);
    section(ui, t("Motion"));
    grid(ui, "machine-motion", |ui| {
        rowh(
            ui,
            t("Travel speed"),
            "travel",
            |ui| {
                ui.add(
                    crate::calc::drag(&mut p.travel_speed_mm_min)
                        .range(100.0..=60_000.0)
                        .speed(10.0)
                        .suffix(" mm/min"),
                )
            },
            t("Moves with the laser off."),
        );
        rowh(
            ui,
            t("Acceleration"),
            "accel",
            |ui| {
                ui.add(
                    crate::calc::drag(&mut p.accel_mm_s2)
                        .range(50.0..=50_000.0)
                        .speed(10.0)
                        .suffix(" mm/s²"),
                )
            },
            t("How fast the head speeds up: Klipper's max_accel. Makes job times and the preview match the machine."),
        );
    });

    ui.add_space(10.0);
    section(ui, t("Pointer and framing"));
    grid(ui, "machine-pointer", |ui| {
        rowh(
            ui,
            t("Pointer power"),
            "pointer",
            |ui| ui.add(crate::calc::drag(&mut p.pointer_power_pct).range(0.0..=5.0).speed(0.05).suffix(" %")),
            t("Framing with the laser on at this power makes the path visible. 0 = laser off. Diode lasers show a dot at about 0.5–2 %."),
        );
        rowh(
            ui,
            t("Framing speed"),
            "framing",
            |ui| ui.add(crate::calc::drag(&mut p.frame_speed_mm_min).range(60.0..=30_000.0).speed(20.0).suffix(" mm/min")),
            t("How fast the head goes round the job while framing, with the pointer or with the laser off."),
        );
    });

    ui.add_space(10.0);
    section(ui, t("Connection"));
    grid(ui, "machine-conn", |ui| {
        row(
            ui,
            t("Camera"),
            |ui| ui.add(egui::TextEdit::singleline(&mut p.camera_url).hint_text(t("from the printer")).desired_width(260.0)),
            t("A camera picture address (JPEG snapshot). Leave empty to use the printer's camera (Moonraker)."),
        );
        match &mut p.connection {
            Connection::Moonraker { url } => {
                row(
                    ui,
                    t("Printer address"),
                    |ui| {
                        ui.add(
                            egui::TextEdit::singleline(url)
                                .hint_text("http://voron.local")
                                .desired_width(260.0),
                        )
                    },
                    t("The address of Mainsail or Fluidd, e.g. http://192.168.1.50"),
                );
            }
        }
    });

    ui.add_space(10.0);
    section(ui, t("Z axis and focus"));
    {
        let z = &mut p.z;
        group(ui, |ui| {
            ui.checkbox(
                &mut z.present,
                t("This machine has a motorised Z axis Beamistry may move"),
            );
        });
        ui.add_enabled_ui(z.present, |ui| {
            grid(ui, "z", |ui| {
                rowh(
                    ui,
                    t("Focus height"),
                    "focus_height",
                    |ui| ui.add(crate::calc::drag(&mut z.focus_height_mm).range(0.0..=500.0).speed(0.1).suffix(" mm")),
                    t("Z where the laser is sharpest on the bare bed. Material thickness is added."),
                );
                row(ui, t("Focus at job start"), |ui| ui.checkbox(&mut z.auto_focus, t("Move Z automatically")), "");
                row(ui, t("Lift after job"), |ui| ui.add(crate::calc::drag(&mut z.end_lift_mm).range(0.0..=100.0).suffix(" mm")), "");
                row(
                    ui,
                    t("Z speed"),
                    |ui| ui.add(crate::calc::drag(&mut z.feed_mm_min).range(10.0..=6000.0).speed(10.0).suffix(" mm/min")),
                    "",
                );
            });
        });
        ui.label(
            RichText::new(t("Klipper reads the focus height from each job, so changes apply without reinstalling."))
                .color(theme::muted())
                .size(12.0),
        );
    }
    let mut calibrate_probe = false;
    {
        ui.add_space(10.0);
        section(ui, t("Probe on the laser head (BLTouch)"));
        let z = &mut p.z;
        group(ui, |ui| {
            ui.add_enabled_ui(z.present, |ui| {
            ui.checkbox(
                &mut z.probe_focus,
                t("Touch the material with the probe at the start of each job and focus on it"),
            )
            .on_hover_text(t("Works with warped or unmeasured material: no thickness needed. Needs a [bltouch] or [probe] section in printer.cfg."));
            ui.add_enabled_ui(z.probe_focus, |ui| {
                ui.horizontal_wrapped(|ui| {
                    let l = crate::help::label(ui, t("Probe offset"), "probe");
                    let mut off = z.probe_offset_mm.unwrap_or(0.0);
                    if ui
                        .add(crate::calc::drag(&mut off).range(-100.0..=100.0).speed(0.01).suffix(" mm"))
                        .labelled_by(l.id)
                        .on_hover_ui(|ui| crate::help::card(ui, &crate::help::topic("probe").unwrap(), 320.0))
                        .changed()
                    {
                        z.probe_offset_mm = Some(off);
                    }
                    if z.probe_offset_mm.is_none() {
                        ui.label(RichText::new(t("not calibrated")).color(theme::warn()).size(12.0));
                    }
                });
                calibrate_probe = ui
                    .button(t("Calibrate: probe the bare bed"))
                    .on_hover_text(t("Set the focus height first. With nothing on the bed, the probe touches it where the laser is, and the offset is worked out."))
                    .clicked();
                ui.label(
                    RichText::new(t("Reinstall the Klipper config after turning this on: it adds the probe macros."))
                        .color(theme::muted())
                        .size(12.0),
                );
            });
        });
        });
    }
    let saved = p.saved_points.clone();
    if !saved.is_empty() {
        ui.add_space(10.0);
        section(ui, t("Saved points"));
        let mut remove = None;
        group(ui, |ui| {
            for (n, sp) in saved.iter().enumerate() {
                ui.horizontal_wrapped(|ui| {
                    ui.label(format!("{}  ({:.1}, {:.1})", sp.name, sp.x, sp.y));
                    if ui.small_button(t("Remove")).clicked() {
                        remove = Some(n);
                    }
                });
            }
        });
        if let Some(n) = remove {
            app.settings.profiles[i].saved_points.remove(n);
        }
    }
    if calibrate_probe {
        app.probe_calibrate();
    }
    direction_power(app, ui);
}

/// Power by direction: on or off, the numbers, and the test.
fn direction_power(app: &mut App, ui: &mut Ui) {
    ui.add_space(10.0);
    section(ui, t("Power by direction"));
    group_frame().show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal_top(|ui| {
            let (r, _) = ui.allocate_exact_size(egui::vec2(80.0, 66.0), egui::Sense::hover());
            let p = ui.painter_at(r);
            p.rect_filled(r, 6.0, theme::bg().gamma_multiply(0.6));
            crate::beam_dir::picture(&p, r);
            ui.vertical(|ui| {
                ui.add(egui::Label::new(RichText::new(t("For lasers that cut deeper along one axis than the other (a rectangular spot): the stronger direction gets less power, curves and diagonals in between.")).size(12.0).color(theme::muted())).wrap());
                let d = &mut app.settings.profile_mut().direction_power;
                ui.horizontal_wrapped(|ui| {
                    ui.checkbox(&mut d.enabled, t("On"));
                    ui.label(t("Along X"));
                    ui.add(crate::calc::drag(&mut d.x_pct).range(0.1..=100.0).speed(0.1).max_decimals(1).suffix(" %"));
                    ui.label(t("Along Y"));
                    ui.add(crate::calc::drag(&mut d.y_pct).range(0.1..=100.0).speed(0.1).max_decimals(1).suffix(" %"));
                });
                if let Some([fx, fy]) = d.factors() {
                    ui.label(RichText::new(crate::i18n::tf("X gets {}, Y gets {} of each layer's power.", &[&format!("{:.0} %", fx * 100.0), &format!("{:.0} %", fy * 100.0)])).size(12.0));
                }
            });
        });
        if ui.button(t("Measure it with the direction test…")).clicked() {
            crate::beam_dir::open(app);
        }
    });
}

fn devices(app: &mut App, ui: &mut Ui) {
    if !app.settings.has_machine() {
        ui.label(t("Add a machine first (Machine step)."));
        return;
    }
    let i = app.settings.active_profile;
    let fw = app.settings.profiles[i].firmware;
    ui.label(
        RichText::new(tr("Fans, lights, air assist and switches get buttons in Prepare. Ones marked Auto switch on for every job."))
            .color(theme::muted())
            .size(12.0),
    );
    let mut remove = None;
    let devices = &mut app.settings.profiles[i].devices;
    for (n, d) in devices.iter_mut().enumerate() {
        theme::card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let l = ui.label(tr("Name"));
                ui.add(egui::TextEdit::singleline(&mut d.name).desired_width(150.0))
                    .labelled_by(l.id);
                let l = ui.label(tr("Type"));
                egui::ComboBox::from_id_salt(("kind", n))
                    .selected_text(d.kind.label())
                    .show_ui(ui, |ui| {
                        for k in DeviceKind::ALL {
                            ui.selectable_value(&mut d.kind, k, tr(k.label()));
                        }
                    })
                    .response
                    .labelled_by(l.id);
                if ui.small_button(tr("Remove")).clicked() {
                    remove = Some(n);
                }
            });
            control_editor(ui, n, &mut d.control);
            ui.horizontal_wrapped(|ui| {
                ui.checkbox(&mut d.during_job, tr("Auto: on during jobs"));
                if d.dimmable() && d.during_job {
                    let mut pct = d.job_level * 100.0;
                    let l = ui.label(tr("at"));
                    if ui
                        .add(crate::calc::drag(&mut pct).range(1.0..=100.0).suffix(" %"))
                        .labelled_by(l.id)
                        .changed()
                    {
                        d.job_level = pct / 100.0;
                    }
                }
            });
        });
        ui.add_space(4.0);
    }
    if let Some(n) = remove {
        devices.remove(n);
    }
    ui.menu_button(tr("+ Add device"), |ui| {
        let mut add = |name: &str, kind: DeviceKind, control: DeviceControl| {
            devices.push(Device {
                name: name.into(),
                kind,
                control,
                during_job: matches!(kind, DeviceKind::AirAssist | DeviceKind::Exhaust),
                job_level: 1.0,
            });
        };
        match fw {
            Firmware::Klipper => {
                if ui.button(tr("Fan ([fan_generic])")).clicked() {
                    add(
                        "Exhaust",
                        DeviceKind::Exhaust,
                        DeviceControl::KlipperFan {
                            name: "exhaust".into(),
                        },
                    );
                }
                if ui.button(tr("Part cooling fan ([fan])")).clicked() {
                    add("Part fan", DeviceKind::Fan, DeviceControl::KlipperPartFan);
                }
                if ui.button(tr("Output pin ([output_pin])")).clicked() {
                    add(
                        "Light",
                        DeviceKind::Light,
                        DeviceControl::KlipperPin {
                            name: "caselight".into(),
                            pwm: true,
                        },
                    );
                }
                if ui.button(tr("LED strip ([led] / [neopixel])")).clicked() {
                    add(
                        "LEDs",
                        DeviceKind::Light,
                        DeviceControl::KlipperLed {
                            name: "leds".into(),
                        },
                    );
                }
            }
        }
        if ui.button(tr("Custom G-code")).clicked() {
            add(
                "Custom",
                DeviceKind::Relay,
                DeviceControl::Gcode {
                    on: "M106 P1 S{s255}".into(),
                    off: "M107 P1".into(),
                },
            );
        }
    });
}

fn control_editor(ui: &mut Ui, n: usize, c: &mut DeviceControl) {
    let text_field = |ui: &mut Ui, label: &str, v: &mut String, id: &str| {
        let l = ui.label(label);
        ui.add(
            egui::TextEdit::singleline(v)
                .desired_width(220.0)
                .id_salt((id, n)),
        )
        .labelled_by(l.id);
    };
    ui.horizontal(|ui| match c {
        DeviceControl::KlipperFan { name } => text_field(ui, tr("[fan_generic]"), name, "fan"),
        DeviceControl::KlipperPartFan => {
            ui.label(RichText::new(tr("Klipper part fan (M106/M107)")).color(theme::muted()));
        }
        DeviceControl::KlipperPin { name, pwm } => {
            text_field(ui, tr("[output_pin]"), name, "pin");
            ui.checkbox(pwm, tr("PWM (dimmable)"));
        }
        DeviceControl::KlipperLed { name } => text_field(ui, tr("[led] name"), name, "led"),
        DeviceControl::Unsupported => {
            ui.label(RichText::new(tr("Not supported any more: delete it")).color(theme::warn()));
        }
        DeviceControl::Gcode { on, off } => {
            ui.vertical(|ui| {
                ui.horizontal(|ui| text_field(ui, tr("On"), on, "on"));
                ui.horizontal(|ui| text_field(ui, tr("Off"), off, "off"));
                ui.label(
                    RichText::new("In On you can use {level} (0-1), {percent} or {s255}.")
                        .color(theme::muted())
                        .size(11.5),
                );
            });
        }
    });
}

fn macros(app: &mut App, ui: &mut Ui) {
    if !app.settings.has_machine() {
        ui.label(tr("Add a machine first (Machine step)."));
        return;
    }
    let i = app.settings.active_profile;
    ui.label(
        RichText::new(tr("Macros are buttons that do several things at once. They can also run at the start or end of every job. Build them from cards (no G-code needed), or type G-code."))
            .color(theme::muted()),
    );
    ui.add_space(6.0);
    ui.horizontal_wrapped(|ui| {
        if ui
            .add(theme::primary_button(tr("+ New macro from cards")))
            .clicked()
        {
            app.macro_editor = Some(crate::macro_builder::MacroEditor::new());
        }
        if ui.button(tr("+ New G-code macro")).clicked() {
            app.settings.profiles[i].macros.push(UserMacro {
                name: "New macro".into(),
                gcode: "G0 X{bed_w} Y{bed_h} ; park in the far corner".into(),
                trigger: MacroTrigger::Manual,
                confirm: false,
                cards: None,
            });
        }
    });
    ui.add_space(6.0);
    let mut remove = None;
    let mut open_builder = None;
    let list = &mut app.settings.profiles[i].macros;
    for (n, m) in list.iter_mut().enumerate() {
        theme::card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            // Wraps on a narrow window instead of running under the buttons.
            ui.horizontal_wrapped(|ui| {
                let l = ui.label(tr("Name"));
                ui.add(
                    egui::TextEdit::singleline(&mut m.name)
                        .desired_width(160.0)
                        .id_salt(("mname", n)),
                )
                .labelled_by(l.id);
                let l = ui.label(tr("Runs"));
                egui::ComboBox::from_id_salt(("trig", n))
                    .selected_text(tr(m.trigger.label()))
                    .show_ui(ui, |ui| {
                        for t in [
                            MacroTrigger::Manual,
                            MacroTrigger::JobStart,
                            MacroTrigger::JobEnd,
                        ] {
                            ui.selectable_value(&mut m.trigger, t, tr(t.label()));
                        }
                    })
                    .response
                    .labelled_by(l.id);
                ui.checkbox(&mut m.confirm, tr("Ask first"));
                let label = if m.cards.is_some() {
                    tr("Edit cards…")
                } else {
                    tr("Turn into cards…")
                };
                if ui.small_button(label).clicked() {
                    open_builder = Some(n);
                }
                if ui.small_button(tr("Remove")).clicked() {
                    remove = Some(n);
                }
            });
            match &m.cards {
                Some(cards) => {
                    let names: Vec<String> = cards
                        .iter()
                        .take(6)
                        .map(|c| tr(c.group()).to_string())
                        .collect();
                    ui.label(
                        RichText::new(crate::i18n::tf(
                            "{} cards: {}",
                            &[&cards.len() as &dyn std::fmt::Display, &names.join(" · ")],
                        ))
                        .color(theme::muted())
                        .size(12.0),
                    );
                }
                None => {
                    let l = ui.label(tr("G-code"));
                    ui.add(
                        egui::TextEdit::multiline(&mut m.gcode)
                            .code_editor()
                            .desired_rows(3)
                            .desired_width(f32::INFINITY)
                            .id_salt(("mgcode", n)),
                    )
                    .labelled_by(l.id);
                }
            }
        });
        ui.add_space(4.0);
    }
    if let Some(n) = remove {
        list.remove(n);
    }
    if let Some(n) = open_builder {
        let m = app.settings.profiles[i].macros[n].clone();
        app.macro_editor = Some(crate::macro_builder::MacroEditor::edit(n, &m));
    }
    egui::CollapsingHeader::new(tr("Variables for G-code macros"))
        .default_open(false)
        .show(ui, |ui| {
            egui::Grid::new("vars").num_columns(2).show(ui, |ui| {
                for (v, d) in MACRO_VARIABLES {
                    ui.label(RichText::new(v).monospace());
                    ui.label(RichText::new(d).color(theme::muted()));
                    ui.end_row();
                }
            });
        });
}

/// The pre-start checklist: edit, reorder, add and remove items.
fn checklist_editor(app: &mut App, ui: &mut Ui) {
    ui.label(RichText::new(t("Checklist items")).strong());
    let mut items = app
        .settings
        .checklist_items
        .clone()
        .unwrap_or_else(crate::app::default_checklist);
    let mut changed = false;
    let mut act: Option<(usize, i32)> = None; // (row, -1 up / 1 down / 0 remove)
    let n = items.len();
    for (k, item) in items.iter_mut().enumerate() {
        ui.horizontal(|ui| {
            ui.label(RichText::new(format!("{}.", k + 1)).color(theme::muted()));
            changed |= ui
                .add(egui::TextEdit::singleline(item).desired_width(330.0))
                .changed();
            if crate::icons::mini(ui, crate::icons::Icon::Arrow(90), k > 0, t("Move up")).clicked()
            {
                act = Some((k, -1));
            }
            if crate::icons::mini(
                ui,
                crate::icons::Icon::Arrow(270),
                k + 1 < n,
                t("Move down"),
            )
            .clicked()
            {
                act = Some((k, 1));
            }
            if ui.small_button("×").on_hover_text(t("Remove")).clicked() {
                act = Some((k, 0));
            }
        });
    }
    match act {
        Some((k, 0)) => {
            items.remove(k);
            changed = true;
        }
        Some((k, d)) => {
            items.swap(k, (k as i32 + d) as usize);
            changed = true;
        }
        None => {}
    }
    ui.horizontal_wrapped(|ui| {
        if ui.button(t("Add item")).clicked() {
            items.push(String::new());
            changed = true;
        }
        if app.settings.checklist_items.is_some()
            && ui.button(t("Back to the built-in list")).clicked()
        {
            app.settings.checklist_items = None;
            app.checklist.iter_mut().for_each(|c| *c = false);
            changed = false;
        }
    });
    if app.is_toolchanger() {
        ui.label(
            RichText::new(t(
                "On toolchangers, a check that the other tools are parked is added too.",
            ))
            .color(theme::muted())
            .size(11.5),
        );
    }
    if changed {
        app.settings.checklist_items = Some(items);
        // A changed list is checked again from the start.
        app.checklist = vec![false; app.checklist_items().len()];
    }
}

/// The machine's start and end code: a summary of each, and the builder.
fn job_code_editor(app: &mut App, ui: &mut Ui) {
    section(ui, t("Start and end of every job"));
    ui.label(
        RichText::new(t("Your own steps before and after every job, for this machine: moves, fans and lights, waits, messages, your Klipper macros, or any G-code you type. Built from cards, like macros."))
            .color(theme::muted())
            .size(11.5),
    );
    ui.add_space(4.0);
    let prof = app.settings.profile().clone();
    for start in [true, false] {
        let cards = if start {
            &prof.job_start
        } else {
            &prof.job_end
        };
        theme::card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(if start {
                        t("Before every job")
                    } else {
                        t("After every job")
                    })
                    .strong(),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if !cards.is_empty() && ui.small_button(t("Clear")).clicked() {
                        let p = app.settings.profile_mut();
                        if start {
                            p.job_start.clear()
                        } else {
                            p.job_end.clear()
                        }
                    }
                    if ui
                        .button(if cards.is_empty() {
                            t("Add steps…")
                        } else {
                            t("Edit…")
                        })
                        .clicked()
                    {
                        app.macro_editor =
                            Some(crate::macro_builder::MacroEditor::job(start, cards));
                    }
                });
            });
            if cards.is_empty() {
                ui.label(
                    RichText::new(t("Nothing extra."))
                        .color(theme::muted())
                        .size(12.0),
                );
            } else {
                let code = beamistry_core::cards::compile(cards, &prof.card_target());
                let lines: Vec<&str> = code.lines().filter(|l| !l.trim().is_empty()).collect();
                let shown: String = lines.iter().take(4).copied().collect::<Vec<_>>().join("\n");
                ui.add(
                    egui::Label::new(
                        RichText::new(shown)
                            .monospace()
                            .size(11.0)
                            .color(theme::muted()),
                    )
                    .truncate(),
                );
                if lines.len() > 4 {
                    ui.label(
                        RichText::new(crate::i18n::tf(
                            "… and {} more lines",
                            &[&(lines.len() - 4)],
                        ))
                        .size(11.0)
                        .color(theme::muted()),
                    );
                }
            }
        });
        ui.add_space(4.0);
    }
    let triggered = prof
        .macros
        .iter()
        .filter(|m| m.trigger != beamistry_core::devices::MacroTrigger::Manual)
        .count();
    if triggered > 0 {
        ui.label(
            RichText::new(crate::i18n::tf(
                "Also runs: {} of your macros set to run at job start or end (Macros).",
                &[&triggered],
            ))
            .size(11.5)
            .color(theme::muted()),
        );
    }
}

fn jobs(app: &mut App, ui: &mut Ui) {
    let s = &mut app.settings;
    section(ui, t("Safety"));
    let mut prepared = group_frame().begin(ui);
    {
        let ui = &mut prepared.content_ui;
        ui.set_width(ui.available_width());
        ui.checkbox(
        &mut s.safety_prompts,
        t("Pre-start checklist and safety reminders"),
    )
    .on_hover_text(t("Off: no checklist in Prepare and no reminder before a job. Start starts the job at once. Klipper's own safety (door, flame, temperature) stays on."));
        if s.safety_prompts {
            ui.checkbox(
                &mut s.confirm_start,
                t("Require the pre-start checklist before every job"),
            );
            ui.label(
                RichText::new(t("When off, Start asks for a confirmation instead."))
                    .color(theme::muted())
                    .size(11.5),
            );
            ui.add_space(6.0);
            checklist_editor(app, ui);
        } else {
            ui.label(
            RichText::new(t(
                "Jobs start without a checklist or reminder. Stay with the machine while it runs.",
            ))
            .color(theme::warn())
            .size(11.5),
        );
        }
        ui.add_space(6.0);
        let s = &mut app.settings;
        if ui
        .checkbox(
            &mut s.show_print_macros,
            t("Show the printer's printing macros too"),
        )
        .on_hover_text(t("Macros about printing (extruder, filament, purge, heaters) are hidden from the macro buttons: they rarely make sense with a laser."))
        .changed()
    {
        app.filter_macros();
    }
    }
    prepared.end(ui);
    ui.add_space(10.0);
    job_code_editor(app, ui);
    let s = &mut app.settings;
    ui.add_space(10.0);
    section(ui, t("Jogging"));
    grid(ui, "jog", |ui| {
        row(
            ui,
            t("Jog speed"),
            |ui| {
                ui.add(
                    crate::calc::drag(&mut s.jog_feed_mm_min)
                        .range(10.0..=20_000.0)
                        .speed(10.0)
                        .suffix(" mm/min"),
                )
            },
            "",
        );
        row(
            ui,
            t("Jog step"),
            |ui| {
                ui.horizontal_wrapped(|ui| {
                    for v in [0.1, 1.0, 10.0, 50.0] {
                        ui.selectable_value(&mut s.jog_step_mm, v, format!("{v} mm"));
                    }
                })
                .response
            },
            "",
        );
        row(
            ui,
            t("Z step"),
            |ui| {
                ui.add(
                    crate::calc::drag(&mut s.z_step_mm)
                        .range(0.01..=50.0)
                        .speed(0.05)
                        .suffix(" mm"),
                )
            },
            "",
        );
    });
    ui.add_space(10.0);
    section(ui, t("Where jobs go"));
    grid(ui, "place", |ui| {
        row(
            ui,
            t("Default"),
            |ui| {
                ui.vertical(|ui| {
                    ui.radio_value(&mut s.placement.mode, PlaceMode::Bed, t("As on the bed"));
                    ui.radio_value(
                        &mut s.placement.mode,
                        PlaceMode::AtPoint,
                        t("At a point (laser position, saved spot…)"),
                    );
                })
                .response
            },
            t("Can be changed for each job in Prepare."),
        );
        rowh(
            ui,
            t("Anchor point"),
            "anchor",
            |ui| {
                egui::ComboBox::from_id_salt("anchor")
                    .selected_text(t(s.placement.anchor.label()))
                    .show_ui(ui, |ui| {
                        for a in Anchor::ALL {
                            ui.selectable_value(&mut s.placement.anchor, a, t(a.label()));
                        }
                    })
                    .response
            },
            t("Which point of the job goes at the chosen point."),
        );
    });
    ui.add_space(14.0);
    crate::history::section(app, ui);
}

fn updates(app: &mut App, ui: &mut Ui) {
    use crate::update::State;
    let s = &mut app.settings;
    ui.label(
        RichText::new(crate::i18n::tf(
            "This is Beamistry {}.",
            &[&crate::update::current_version()],
        ))
        .strong(),
    );
    ui.add_space(4.0);
    ui.checkbox(
        &mut s.check_updates,
        t("Check for updates when Beamistry starts"),
    );
    ui.checkbox(
        &mut s.update_prereleases,
        t("Include test versions (pre-releases)"),
    )
    .on_hover_text(t(
        "Newer features sooner, but less tested. Recommended while Beamistry is young.",
    ));
    ui.checkbox(
        &mut s.update_daily,
        t("Also check once a day while Beamistry is open"),
    );
    if !s.update_skip.is_empty() {
        ui.horizontal_wrapped(|ui| {
            ui.label(crate::i18n::tf("Skipping version {}.", &[&s.update_skip]));
            if ui.small_button(t("Don't skip")).clicked() {
                s.update_skip.clear();
            }
        });
    }
    if s.update_last > 0 {
        let ago = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs())
            .saturating_sub(s.update_last);
        let when = if ago < 3600 {
            crate::i18n::tf("{} min ago", &[&(ago / 60)])
        } else if ago < 86_400 {
            crate::i18n::tf("{} h ago", &[&(ago / 3600)])
        } else {
            crate::i18n::tf("{} days ago", &[&(ago / 86_400)])
        };
        ui.label(
            RichText::new(crate::i18n::tf("Last checked: {}", &[&when]))
                .color(theme::muted())
                .size(12.0),
        );
    }
    let pre = s.update_prereleases;
    ui.add_space(6.0);
    let state = app.updater.state();
    match &state {
        State::Idle | State::UpToDate | State::Failed(_) => {
            if let State::UpToDate = state {
                ui.label(RichText::new(t("You have the latest version.")).color(theme::ok()));
            }
            if let State::Failed(e) = &state {
                ui.label(
                    RichText::new(crate::i18n::tf("Update failed: {}", &[e]))
                        .color(theme::danger()),
                );
            }
            if ui.button(t("Check for updates")).clicked() {
                app.updater.check(pre);
                app.settings.update_last = crate::app::now_secs();
            }
        }
        State::Checking => {
            ui.horizontal_wrapped(|ui| {
                ui.spinner();
                ui.label(t("Checking…"));
            });
        }
        State::Available {
            version,
            notes,
            page,
        } => {
            ui.label(
                RichText::new(crate::i18n::tf("Beamistry {} is available.", &[version]))
                    .strong()
                    .color(theme::accent()),
            );
            if !notes.trim().is_empty() {
                egui::CollapsingHeader::new(t("What's new"))
                    .default_open(false)
                    .show(ui, |ui| {
                        egui::ScrollArea::vertical()
                            .max_height(160.0)
                            .show(ui, |ui| {
                                ui.label(RichText::new(notes).size(12.0));
                            });
                    });
            }
            let blocker = crate::update::self_update_blocker();
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(
                        blocker.is_none() && !app.job_running,
                        theme::primary_button(t("Update now")),
                    )
                    .on_hover_text(t("Downloads the new version, checks it, and installs it. Your settings and projects are kept."))
                    .clicked()
                {
                    app.updater.install();
                }
                if !page.is_empty() {
                    ui.hyperlink_to(t("Release page"), page);
                }
                if ui
                    .button(t("Skip this version"))
                    .on_hover_text(t("No reminder about this version; the next one will be offered."))
                    .clicked()
                {
                    app.settings.update_skip = version.clone();
                }
            });
            if let Some(b) = blocker {
                ui.label(RichText::new(b).color(theme::muted()).size(12.0));
            }
            if app.job_running {
                ui.label(
                    RichText::new(t("Finish the job first."))
                        .color(theme::muted())
                        .size(12.0),
                );
            }
        }
        State::Downloading {
            version,
            done,
            total,
        } => {
            ui.label(crate::i18n::tf("Downloading Beamistry {}…", &[version]));
            let frac = if *total > 0 {
                *done as f32 / *total as f32
            } else {
                0.0
            };
            ui.add(
                egui::ProgressBar::new(frac)
                    .show_percentage()
                    .desired_width(320.0),
            );
        }
        State::Ready { version } => {
            ui.label(
                RichText::new(crate::i18n::tf(
                    "Beamistry {} is installed. Restart to use it.",
                    &[version],
                ))
                .strong()
                .color(theme::ok()),
            );
            if ui
                .add_enabled(!app.job_running, theme::primary_button(t("Restart now")))
                .clicked()
            {
                // Saved first: the new copy reads the settings as it starts.
                app.save_settings_now();
                match crate::update::relaunch() {
                    Ok(()) => ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close),
                    Err(e) => app.error(format!(
                        "Couldn't restart: {e}. Please start Beamistry again."
                    )),
                }
            }
        }
    }

    ui.add_space(10.0);
    ui.horizontal_wrapped(|ui| {
        ui.hyperlink_to(
            t("All versions and what changed"),
            format!("{}/releases", crate::update::REPO_URL),
        );
    });
}

fn editing(app: &mut App, ui: &mut Ui) {
    let s = &mut app.settings;
    section(ui, t("Moving and copying"));
    grid(ui, "editing", |ui| {
        row(
            ui,
            t("Arrow keys move by"),
            |ui| {
                ui.horizontal(|ui| {
                    ui.add(
                        crate::calc::drag(&mut s.nudge_mm)
                            .range(0.01..=100.0)
                            .speed(0.05)
                            .suffix(" mm"),
                    );
                    ui.label(t("with Shift"));
                    ui.add(
                        crate::calc::drag(&mut s.nudge_big_mm)
                            .range(0.1..=500.0)
                            .speed(0.5)
                            .suffix(" mm"),
                    )
                })
                .inner
            },
            "",
        );
        row(
            ui,
            t("Each paste lands"),
            |ui| {
                ui.add(
                    crate::calc::drag(&mut s.paste_offset_mm)
                        .range(0.0..=100.0)
                        .speed(0.1)
                        .suffix(" mm"),
                )
            },
            t("from the copied shapes, so copies don't hide each other. 0 = on top."),
        );
        row(
            ui,
            t("Undo steps"),
            |ui| ui.add(crate::calc::drag(&mut s.undo_steps).range(10..=1000)),
            t("More steps use more memory with big designs."),
        );
    });
    ui.add_space(10.0);
    section(ui, t("Snapping"));
    grid(ui, "snapping", |ui| {
        row(
            ui,
            t("Snap to"),
            |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.checkbox(&mut s.snap.grid, t("Grid"));
                    ui.checkbox(&mut s.snap.objects, t("Shapes and the bed"));
                    ui.checkbox(&mut s.snap.guides, t("Guides"))
                })
                .inner
            },
            "",
        );
        row(
            ui,
            t("Grid step"),
            |ui| {
                ui.add(
                    crate::calc::drag(&mut s.snap.grid_mm)
                        .range(0.1..=100.0)
                        .speed(0.1)
                        .suffix(" mm"),
                )
            },
            "",
        );
        row(
            ui,
            t("Snap distance"),
            |ui| {
                ui.add(
                    crate::calc::drag(&mut s.snap.distance_px)
                        .range(1.0..=40.0)
                        .speed(0.2)
                        .suffix(" px"),
                )
            },
            t("How close the pointer must come, on screen."),
        );
    });
    ui.add_space(10.0);
    section(ui, t("View"));
    grid(ui, "view", |ui| {
        row(
            ui,
            t("Wheel zoom speed"),
            |ui| {
                ui.horizontal(|ui| {
                    ui.add(egui::Slider::new(&mut s.zoom_speed, 0.2..=3.0).max_decimals(1));
                    ui.checkbox(&mut s.invert_zoom, t("Reverse"))
                })
                .inner
            },
            "",
        );
        row(
            ui,
            t("Tooltips after"),
            |ui| {
                ui.add(
                    egui::Slider::new(&mut s.tooltip_delay_s, 0.0..=2.0)
                        .suffix(" s")
                        .max_decimals(1),
                )
            },
            "",
        );
        row(
            ui,
            t("Machine panel (J)"),
            |ui| {
                egui::ComboBox::from_id_salt("dock-side")
                    .selected_text(t(s.dock_side.label()))
                    .show_ui(ui, |ui| {
                        for d in crate::dock::DockSide::ALL {
                            ui.selectable_value(&mut s.dock_side, d, t(d.label()));
                        }
                    })
                    .response
            },
            t("A window over the canvas, or a panel at the side."),
        );
    });
}

fn connection(app: &mut App, ui: &mut Ui) {
    let s = &mut app.settings;
    section(ui, t("Connection"));
    grid(ui, "conn", |ui| {
        row(
            ui,
            t("When the connection drops"),
            |ui| {
                ui.horizontal(|ui| {
                    ui.checkbox(&mut s.auto_reconnect, t("Reconnect by itself for"));
                    ui.add_enabled(
                        s.auto_reconnect,
                        crate::calc::drag(&mut s.reconnect_s)
                            .range(10..=3600)
                            .suffix(" s"),
                    )
                })
                .inner
            },
            t("Klipper restarts (setup, mode switches) drop the connection for a moment."),
        );
        row(
            ui,
            t("Pointer turns off after"),
            |ui| {
                ui.add(
                    crate::calc::drag(&mut s.pointer_minutes)
                        .range(0.5..=120.0)
                        .speed(0.1)
                        .suffix(" min"),
                )
            },
            t("So it isn't left on by mistake."),
        );
    });
    ui.add_space(10.0);
    section(ui, t("Jobs and backups on the printer"));
    grid(ui, "printer-files", |ui| {
        rowh(
            ui,
            t("Continuing a job starts"),
            "continue",
            |ui| {
                ui.horizontal(|ui| {
                    ui.add(crate::calc::drag(&mut s.continue_back).range(0..=500));
                    ui.label(t("moves earlier"))
                })
                .inner
            },
            t("The printer reads a little ahead, so the last moves before a stop may not have been cut."),
        );
        row(
            ui,
            t("Config backups kept"),
            |ui| ui.add(crate::calc::drag(&mut s.backups_keep).range(0..=100)),
            t("The oldest, your config from before Beamistry, always stays. 0 keeps everything."),
        );
    });
    ui.add_space(10.0);
    section(ui, t("Phone control"));
    let mut qr = false;
    group(ui, |ui| {
        ui.checkbox(
            &mut s.phone_control,
            t("Serve the phone page on this network"),
        );
        ui.horizontal(|ui| {
            ui.label(t("Port"));
            ui.add(crate::calc::drag(&mut s.phone_port).range(1024..=65535));
            qr = ui.button(t("Show the QR code…")).clicked();
        });
    });
    if qr {
        app.phone_open = true;
    }
}

fn about(app: &mut App, ui: &mut Ui) {
    ui.label(
        RichText::new(format!("Beamistry {}", crate::update::current_version()))
            .size(18.0)
            .strong(),
    );
    ui.label(t(
        "Laser design and control built for Klipper machines: printers with a laser head, toolchangers and Klipper lasers.",
    ));
    ui.label(t(
        "Free and open-source. Licensed under the GNU Affero GPL (AGPL), version 3 or later: anything built from it, also when offered over a network, must stay open too.",
    ));
    ui.add_space(6.0);
    ui.horizontal_wrapped(|ui| {
        ui.label(t("Developed by"));
        ui.hyperlink_to("MCervi42", "https://github.com/MCervi42");
    });
    ui.add_space(4.0);
    ui.horizontal_wrapped(|ui| {
        ui.hyperlink_to(t("Source code"), crate::update::REPO_URL);
        ui.label("·");
        ui.hyperlink_to(
            t("Releases"),
            format!("{}/releases", crate::update::REPO_URL),
        );
        ui.label("·");
        ui.hyperlink_to(
            t("Report a problem or suggest an idea"),
            format!("{}/issues", crate::update::REPO_URL),
        );
        ui.label("·");
        ui.hyperlink_to(t("Licence"), "https://www.gnu.org/licenses/gpl-3.0.html");
    });

    ui.add_space(12.0);
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new(t("Updates have their own section.")).color(theme::muted()));
        if ui.small_button(t("Updates")).clicked() {
            app.settings_tab = Tab::Updates;
        }
    });
    ui.add_space(10.0);
    crate::welcome::notes(ui);
}
