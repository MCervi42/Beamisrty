// SPDX-License-Identifier: AGPL-3.0-or-later
//! The macro builder: macros made of cards that read like sentences
//! ("Move to X 10 Y 10", "Set Cooling fan to 60 %", "Wait 2 seconds"),
//! picked from a palette, stacked top to bottom, and turned into G-code for
//! Klipper. No G-code knowledge needed; the code is there to look
//! at, copy as a Klipper macro, or run straight away.

use beamistry_core::cards::{self, Axes, Card, Spot};
use beamistry_core::devices::{MacroTrigger, UserMacro};
use egui::{pos2, vec2, Color32, Painter, Rect, RichText, Stroke, Ui};

use crate::app::App;
use crate::i18n::{tf, tr};
use crate::theme;

#[derive(Debug, Clone)]
pub struct MacroEditor {
    /// Which macro of the machine it edits, or None for a new one.
    pub index: Option<usize>,
    pub name: String,
    pub trigger: MacroTrigger,
    pub confirm: bool,
    pub cards: Vec<Card>,
    /// Where new cards go: the path to a Repeat card, or the top.
    pub target: Vec<usize>,
    /// Editing the machine's start (true) or end (false) code instead of
    /// a macro.
    pub job_code: Option<bool>,
}

impl MacroEditor {
    pub fn new() -> Self {
        Self {
            index: None,
            name: tr("My macro").into(),
            trigger: MacroTrigger::Manual,
            confirm: false,
            cards: Vec::new(),
            target: Vec::new(),
            job_code: None,
        }
    }

    /// Edits the G-code that runs before (`start`) or after every job.
    pub fn job(start: bool, cards: &[Card]) -> Self {
        Self {
            name: if start {
                tr("Before every job")
            } else {
                tr("After every job")
            }
            .into(),
            cards: cards.to_vec(),
            job_code: Some(start),
            ..Self::new()
        }
    }

    pub fn edit(index: usize, m: &UserMacro) -> Self {
        let cards = m.cards.clone().unwrap_or_else(|| {
            if m.gcode.trim().is_empty() {
                Vec::new()
            } else {
                vec![Card::Gcode {
                    code: m.gcode.clone(),
                }]
            }
        });
        Self {
            index: Some(index),
            name: m.name.clone(),
            trigger: m.trigger,
            confirm: m.confirm,
            cards,
            target: Vec::new(),
            job_code: None,
        }
    }
}

fn group_color(group: &str) -> Color32 {
    match group {
        "Move" => Color32::from_rgb(0x2f, 0x7b, 0xf6),
        "Laser & devices" => Color32::from_rgb(0xff, 0x7a, 0x1a),
        "Time" => Color32::from_rgb(0x8b, 0x5c, 0xf6),
        "Temperature" => Color32::from_rgb(0xef, 0x44, 0x44),
        "Messages & flow" => Color32::from_rgb(0x14, 0xb8, 0xa6),
        _ => Color32::from_rgb(0x6b, 0x72, 0x80),
    }
}

/// A little white glyph for each kind of card.
fn icon(p: &Painter, r: Rect, card: &Card) {
    let c = r.center();
    let s = r.width() * 0.32;
    let w = Stroke::new(1.6, Color32::WHITE);
    match card {
        Card::Home { .. } => {
            p.add(egui::Shape::convex_polygon(
                vec![
                    c + vec2(0.0, -s),
                    c + vec2(s, 0.0),
                    c + vec2(s * 0.7, 0.0),
                    c + vec2(s * 0.7, s),
                    c + vec2(-s * 0.7, s),
                    c + vec2(-s * 0.7, 0.0),
                    c + vec2(-s, 0.0),
                ],
                Color32::TRANSPARENT,
                w,
            ));
        }
        Card::Move { .. } | Card::Park { .. } => {
            p.line_segment([c + vec2(-s, 0.0), c + vec2(s, 0.0)], w);
            p.line_segment([c + vec2(0.0, -s), c + vec2(0.0, s)], w);
            for d in [
                vec2(1.0, 0.0),
                vec2(-1.0, 0.0),
                vec2(0.0, 1.0),
                vec2(0.0, -1.0),
            ] {
                let tip = c + d * s;
                let n = vec2(-d.y, d.x) * s * 0.35;
                p.line_segment([tip, tip - d * s * 0.35 + n], w);
                p.line_segment([tip, tip - d * s * 0.35 - n], w);
            }
        }
        Card::Focus { .. } => {
            p.circle_stroke(c, s * 0.7, w);
            p.circle_filled(c, 2.0, Color32::WHITE);
            p.line_segment([c + vec2(-s, 0.0), c + vec2(-s * 0.5, 0.0)], w);
            p.line_segment([c + vec2(s, 0.0), c + vec2(s * 0.5, 0.0)], w);
        }
        Card::LaserOff => {
            p.circle_stroke(c, s * 0.85, w);
            p.line_segment(
                [c + vec2(-s * 0.6, -s * 0.6), c + vec2(s * 0.6, s * 0.6)],
                w,
            );
        }
        Card::Device { .. } => {
            p.circle_stroke(c, s * 0.25, w);
            for k in 0..3 {
                let a = k as f32 * std::f32::consts::TAU / 3.0;
                let d = vec2(a.cos(), a.sin());
                p.line_segment([c + d * s * 0.3, c + d * s + vec2(-d.y, d.x) * s * 0.35], w);
            }
        }
        Card::Wait { .. } | Card::Finish => {
            p.circle_stroke(c, s * 0.9, w);
            p.line_segment([c, c + vec2(0.0, -s * 0.6)], w);
            p.line_segment([c, c + vec2(s * 0.45, 0.0)], w);
        }
        Card::Heat { .. } | Card::WaitTemp { .. } => {
            p.rect_stroke(
                Rect::from_center_size(c - vec2(0.0, s * 0.3), vec2(s * 0.5, s * 1.3)),
                s * 0.25,
                w,
                egui::StrokeKind::Middle,
            );
            p.circle_filled(c + vec2(0.0, s * 0.6), s * 0.38, Color32::WHITE);
        }
        Card::Message { .. } => {
            p.rect_stroke(
                Rect::from_center_size(c - vec2(0.0, s * 0.15), vec2(s * 1.8, s * 1.2)),
                3.0,
                w,
                egui::StrokeKind::Middle,
            );
            p.line_segment(
                [c + vec2(-s * 0.3, s * 0.45), c + vec2(-s * 0.55, s * 0.9)],
                w,
            );
        }
        Card::Pause => {
            for x in [-0.35, 0.35] {
                p.rect_filled(
                    Rect::from_center_size(c + vec2(s * x, 0.0), vec2(s * 0.35, s * 1.5)),
                    1.0,
                    Color32::WHITE,
                );
            }
        }
        Card::Repeat { .. } => {
            let pts: Vec<egui::Pos2> = (0..=20)
                .map(|i| {
                    let a = 0.6 + i as f32 / 20.0 * 5.0;
                    c + vec2(a.cos(), a.sin()) * s * 0.85
                })
                .collect();
            let tip = *pts.last().expect("points");
            p.add(egui::Shape::line(pts, w));
            p.circle_filled(tip, 2.5, Color32::WHITE);
        }
        Card::RunMacro { .. } => {
            p.add(egui::Shape::convex_polygon(
                vec![
                    c + vec2(-s * 0.6, -s),
                    c + vec2(s, 0.0),
                    c + vec2(-s * 0.6, s),
                ],
                Color32::WHITE,
                Stroke::NONE,
            ));
        }
        Card::Gcode { .. } => {
            p.text(
                c,
                egui::Align2::CENTER_CENTER,
                "G",
                egui::FontId::monospace(s * 1.8),
                Color32::WHITE,
            );
        }
    }
}

enum Act {
    Up,
    Down,
    Copy,
    Delete,
    Target,
}

fn optional_num(ui: &mut Ui, label: &str, v: &mut Option<f64>) {
    let mut on = v.is_some();
    if ui.checkbox(&mut on, label).changed() {
        *v = if on { Some(0.0) } else { None };
    }
    if let Some(x) = v {
        ui.add(crate::calc::drag(x).speed(0.5).suffix(" mm"));
    }
}

/// The sentence for one card, with its settings inline.
fn sentence(ui: &mut Ui, card: &mut Card, devices: &[String], printer_macros: &[String]) {
    let small = |ui: &mut Ui, s: &str| {
        ui.label(RichText::new(s).strong());
    };
    match card {
        Card::Home { axes } => {
            small(ui, tr("Home"));
            egui::ComboBox::from_id_salt(ui.next_auto_id())
                .selected_text(match axes {
                    Axes::All => tr("all axes"),
                    Axes::Xy => tr("X and Y"),
                    Axes::Z => tr("Z only"),
                })
                .show_ui(ui, |ui| {
                    ui.selectable_value(axes, Axes::All, tr("all axes"));
                    ui.selectable_value(axes, Axes::Xy, tr("X and Y"));
                    ui.selectable_value(axes, Axes::Z, tr("Z only"));
                });
        }
        Card::Move {
            x,
            y,
            z,
            speed,
            relative,
        } => {
            small(
                ui,
                if *relative {
                    tr("Move by")
                } else {
                    tr("Move to")
                },
            );
            optional_num(ui, "X", x);
            optional_num(ui, "Y", y);
            optional_num(ui, "Z", z);
            ui.label(tr("at"));
            ui.add(
                crate::calc::drag(speed)
                    .range(10.0..=60_000.0)
                    .speed(10.0)
                    .suffix(" mm/min"),
            );
        }
        Card::Park { spot } => {
            small(ui, tr("Park at"));
            egui::ComboBox::from_id_salt(ui.next_auto_id())
                .selected_text(tr(spot.label()))
                .show_ui(ui, |ui| {
                    for s in Spot::ALL {
                        ui.selectable_value(spot, s, tr(s.label()));
                    }
                });
        }
        Card::Focus { offset } => {
            small(ui, tr("Go to focus height"));
            ui.label("+");
            ui.add(
                crate::calc::drag(offset)
                    .range(-30.0..=30.0)
                    .speed(0.1)
                    .suffix(" mm"),
            );
        }
        Card::LaserOff => small(ui, tr("Turn the laser off")),
        Card::Device { device, level_pct } => {
            small(ui, tr("Set"));
            egui::ComboBox::from_id_salt(ui.next_auto_id())
                .selected_text(if device.is_empty() {
                    tr("choose a device").to_string()
                } else {
                    device.clone()
                })
                .show_ui(ui, |ui| {
                    for d in devices {
                        ui.selectable_value(device, d.clone(), d);
                    }
                    if devices.is_empty() {
                        ui.label(
                            RichText::new(tr("Add devices in Settings › Devices"))
                                .color(theme::muted()),
                        );
                    }
                });
            ui.label(tr("to"));
            ui.add(egui::Slider::new(level_pct, 0.0..=100.0).suffix(" %"));
        }
        Card::Wait { seconds } => {
            small(ui, tr("Wait"));
            ui.add(crate::calc::drag(seconds).range(0.0..=3600.0).speed(0.1));
            ui.label(tr("seconds"));
        }
        Card::Finish => small(ui, tr("Wait until all moves are done")),
        Card::Heat {
            heater,
            target,
            wait,
        } => {
            small(ui, tr("Heat"));
            ui.add(
                egui::TextEdit::singleline(heater)
                    .desired_width(110.0)
                    .hint_text("extruder"),
            );
            ui.label(tr("to"));
            ui.add(crate::calc::drag(target).range(0.0..=400.0).suffix(" °C"));
            ui.checkbox(wait, tr("and wait"));
        }
        Card::WaitTemp {
            sensor,
            below,
            value,
        } => {
            small(ui, tr("Wait until"));
            ui.add(egui::TextEdit::singleline(sensor).desired_width(190.0));
            ui.label(tr("is"));
            ui.selectable_value(below, true, tr("below"));
            ui.selectable_value(below, false, tr("above"));
            ui.add(crate::calc::drag(value).range(-20.0..=400.0).suffix(" °C"));
        }
        Card::Message { text } => {
            small(ui, tr("Show"));
            ui.add(egui::TextEdit::singleline(text).desired_width(260.0));
        }
        Card::Pause => {
            small(ui, tr("Pause"));
            ui.label(
                RichText::new(tr("(resume from the app or the printer)")).color(theme::muted()),
            );
        }
        Card::Repeat { times, .. } => {
            small(ui, tr("Repeat"));
            ui.add(crate::calc::drag(times).range(1..=100));
            ui.label(tr("times:"));
        }
        Card::RunMacro { name } => {
            small(ui, tr("Run printer macro"));
            egui::ComboBox::from_id_salt(ui.next_auto_id())
                .selected_text(if name.is_empty() {
                    tr("choose…").to_string()
                } else {
                    name.clone()
                })
                .show_ui(ui, |ui| {
                    for m in printer_macros {
                        ui.selectable_value(name, m.clone(), m);
                    }
                    if printer_macros.is_empty() {
                        ui.label(
                            RichText::new(tr(
                                "Connect to a Klipper printer to list its macros, or type one",
                            ))
                            .color(theme::muted()),
                        );
                    }
                });
            ui.add(egui::TextEdit::singleline(name).desired_width(120.0));
        }
        Card::Gcode { code } => {
            small(ui, tr("G-code"));
            ui.add(
                egui::TextEdit::multiline(code)
                    .code_editor()
                    .desired_rows(2)
                    .desired_width(330.0),
            );
        }
    }
}

/// Draws a list of cards (recursively for Repeat). Returns an action on a
/// card at a path.
fn card_list(
    ui: &mut Ui,
    cards: &mut [Card],
    path: &mut Vec<usize>,
    target: &[usize],
    devices: &[String],
    macros: &[String],
) -> Option<(Vec<usize>, Act)> {
    let mut out = None;
    let n = cards.len();
    for (k, card) in cards.iter_mut().enumerate() {
        path.push(k);
        let color = group_color(card.group());
        let frame = egui::Frame::new()
            .fill(theme::surface())
            .stroke(Stroke::new(1.0, color.gamma_multiply(0.55)))
            .corner_radius(theme::card_radius())
            .inner_margin(egui::Margin {
                left: 46,
                right: 8,
                top: 8,
                bottom: 8,
            });
        let resp = frame.show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.set_max_width(ui.available_width() - 110.0);
                    sentence(ui, card, devices, macros);
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.small_button("×").on_hover_text(tr("Remove")).clicked() {
                        out = Some((path.clone(), Act::Delete));
                    }
                    if crate::icons::mini(ui, crate::icons::Icon::Copy, true, tr("Duplicate"))
                        .clicked()
                    {
                        out = Some((path.clone(), Act::Copy));
                    }
                    if crate::icons::mini(
                        ui,
                        crate::icons::Icon::Arrow(270),
                        k + 1 < n,
                        tr("Move down"),
                    )
                    .clicked()
                    {
                        out = Some((path.clone(), Act::Down));
                    }
                    if crate::icons::mini(ui, crate::icons::Icon::Arrow(90), k > 0, tr("Move up"))
                        .clicked()
                    {
                        out = Some((path.clone(), Act::Up));
                    }
                });
            });
            if let Card::Repeat { cards: inner, .. } = card {
                let here = target == path.as_slice();
                ui.horizontal_wrapped(|ui| {
                    ui.add_space(10.0);
                    ui.vertical(|ui| {
                        if let Some(a) = card_list(ui, inner, path, target, devices, macros) {
                            out = Some(a);
                        }
                        let label = if here {
                            tr("New cards go in here")
                        } else {
                            tr("+ Add cards in here")
                        };
                        if ui.selectable_label(here, label).clicked() {
                            out = Some((path.clone(), Act::Target));
                        }
                    });
                });
            }
        });
        // Colour strip and icon on the left.
        let r = resp.response.rect;
        let strip = Rect::from_min_size(r.min, vec2(36.0, r.height()));
        let p = ui.painter();
        p.rect_filled(
            strip,
            egui::CornerRadius {
                nw: theme::card_radius(),
                sw: theme::card_radius(),
                ne: 0,
                se: 0,
            },
            color,
        );
        let ir = Rect::from_center_size(pos2(strip.center().x, r.top() + 20.0), vec2(26.0, 26.0));
        icon(p, ir, card);
        ui.add_space(4.0);
        path.pop();
    }
    out
}

fn list_at<'a>(cards: &'a mut Vec<Card>, path: &[usize]) -> Option<&'a mut Vec<Card>> {
    let mut list = cards;
    for &i in path {
        match list.get_mut(i)? {
            Card::Repeat { cards, .. } => list = cards,
            _ => return None,
        }
    }
    Some(list)
}

fn apply(e: &mut MacroEditor, path: Vec<usize>, act: Act) {
    if let Act::Target = act {
        e.target = if e.target == path { Vec::new() } else { path };
        return;
    }
    let (last, parent) = path.split_last().expect("card path");
    let Some(list) = list_at(&mut e.cards, parent) else {
        return;
    };
    let k = *last;
    match act {
        Act::Up if k > 0 => list.swap(k, k - 1),
        Act::Down if k + 1 < list.len() => list.swap(k, k + 1),
        Act::Copy => {
            let c = list[k].clone();
            list.insert(k + 1, c);
        }
        Act::Delete => {
            list.remove(k);
            // The target may have gone with it.
            if e.target.starts_with(&path) {
                e.target.clear();
            }
        }
        _ => {}
    }
}

pub fn window(app: &mut App, ctx: &egui::Context) {
    let Some(mut e) = app.macro_editor.take() else {
        return;
    };
    let mut open = true;
    let prof = app.settings.profile().clone();
    let devices: Vec<String> = prof.devices.iter().map(|d| d.name.clone()).collect();
    let printer_macros = app.printer_macros.clone();
    let mut action: Option<&str> = None;
    let code = cards::compile(&e.cards, &prof.card_target());
    let list_h = (ctx.content_rect().height() - 330.0).clamp(220.0, 460.0);
    let title = match e.job_code {
        Some(true) => tr("Before every job"),
        Some(false) => tr("After every job"),
        None => tr("Macro builder"),
    };
    crate::theme::window(ctx, title)
        .open(&mut open)
        .collapsible(false)
        .resizable(false)
        .pivot(egui::Align2::CENTER_CENTER)
        .default_pos(ctx.content_rect().center())
        .show(ctx, |ui| {
            ui.set_width(crate::theme::fit_width(ui.ctx(), 860.0));
            if let Some(start) = e.job_code {
                ui.label(
                    RichText::new(if start {
                        tr("Runs at the start of every job, after the machine's own start (on Klipper: after OPENLASER_START, so the laser is ready and focused). Build it from cards, or add a G-code card for anything else, including your Klipper macros.")
                    } else {
                        tr("Runs at the end of every job, before the machine's own end. Build it from cards, or add a G-code card for anything else, including your Klipper macros.")
                    })
                    .color(theme::muted()),
                );
                ui.label(
                    RichText::new(tr("Variables like {thickness} and {focus_z} work in G-code cards."))
                        .size(11.5)
                        .color(theme::muted()),
                );
            } else {
            ui.horizontal(|ui| {
                let l = ui.label(tr("Name"));
                ui.add(egui::TextEdit::singleline(&mut e.name).desired_width(200.0).font(egui::TextStyle::Heading)).labelled_by(l.id);
                let l = ui.label(tr("Runs"));
                egui::ComboBox::from_id_salt("mb-trigger")
                    .selected_text(tr(e.trigger.label()))
                    .show_ui(ui, |ui| {
                        for t in [MacroTrigger::Manual, MacroTrigger::JobStart, MacroTrigger::JobEnd] {
                            ui.selectable_value(&mut e.trigger, t, tr(t.label()));
                        }
                    })
                    .response
                    .labelled_by(l.id);
                ui.checkbox(&mut e.confirm, tr("Ask before running"));
            });
            }
            ui.add_space(6.0);
            ui.horizontal_top(|ui| {
                // Palette.
                ui.vertical(|ui| {
                    ui.set_width(190.0);
                    egui::ScrollArea::vertical().max_height(list_h + 30.0).id_salt("mb-palette").show(ui, |ui| {
                    let mut group = "";
                    for (g, label, card) in cards::palette() {
                        if g != group {
                            ui.add_space(4.0);
                            theme::section_label(ui, tr(g));
                            group = g;
                        }
                        let color = group_color(g);
                        let (r, resp) = ui.allocate_exact_size(vec2(180.0, 26.0), egui::Sense::click());
                        let p = ui.painter();
                        p.rect_filled(r, 13.0, if resp.hovered() { color } else { color.gamma_multiply(0.85) });
                        icon(p, Rect::from_center_size(pos2(r.left() + 14.0, r.center().y), vec2(20.0, 20.0)), &card);
                        p.text(pos2(r.left() + 28.0, r.center().y), egui::Align2::LEFT_CENTER, tr(label), egui::FontId::proportional(12.5), Color32::WHITE);
                        let resp = resp.on_hover_text(tr("Add this card"));
                        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tr(label)));
                        if resp.clicked() {
                            if let Some(list) = list_at(&mut e.cards, &e.target.clone()) {
                                list.push(card);
                            } else {
                                e.target.clear();
                                e.cards.push(card);
                            }
                        }
                    }
                    });
                });
                // A divider as tall as the lists (a Separator would take
                // all the height there is).
                let (line, _) = ui.allocate_exact_size(vec2(9.0, list_h + 40.0), egui::Sense::hover());
                ui.painter().line_segment([line.center_top(), line.center_bottom()], Stroke::new(1.0, theme::border()));
                // The macro.
                ui.vertical(|ui| {
                    ui.set_width(630.0);
                    egui::ScrollArea::vertical().max_height(list_h).id_salt("mb-cards").show(ui, |ui| {
                        if e.cards.is_empty() {
                            theme::card().show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.label(RichText::new(tr("Click cards on the left to build your macro.")).strong());
                                ui.label(RichText::new(tr("They run from top to bottom, like a recipe. Change the values right on each card.")).color(theme::muted()));
                            });
                        }
                        let mut path = Vec::new();
                        let target = e.target.clone();
                        if let Some((p, a)) = card_list(ui, &mut e.cards, &mut path, &target, &devices, &printer_macros) {
                            apply(&mut e, p, a);
                        }
                    });
                    ui.add_space(6.0);
                    egui::CollapsingHeader::new(tr("G-code it makes")).id_salt("mb-code").show(ui, |ui| {
                        egui::ScrollArea::vertical().max_height(140.0).id_salt("mb-code-s").show(ui, |ui| {
                            ui.add(egui::Label::new(RichText::new(if code.is_empty() { "—".to_string() } else { code.clone() }).monospace().size(11.0)).selectable(true));
                        });
                    });
                });
            });
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                if ui.add(theme::primary_button(tr("Save macro"))).clicked() {
                    action = Some("save");
                }
                if ui
                    .add_enabled(app.is_connected() && !e.cards.is_empty(), egui::Button::new(tr("Run now")))
                    .on_disabled_hover_text(tr("Connect to the machine first"))
                    .clicked()
                {
                    action = Some("run");
                }
                if ui
                    .button(tr("Copy as Klipper macro"))
                    .on_hover_text(tr("A [gcode_macro] to paste into printer.cfg, so it also shows in Mainsail/Fluidd"))
                    .clicked()
                {
                    action = Some("copy");
                }
                if !e.target.is_empty() {
                    ui.label(RichText::new(tr("New cards go into the selected Repeat")).color(theme::accent()));
                }
            });
        });
    let finished = |e: &MacroEditor| UserMacro {
        name: e.name.trim().to_string(),
        gcode: code.clone(),
        trigger: e.trigger,
        confirm: e.confirm,
        cards: Some(e.cards.clone()),
    };
    if let (Some(start), Some("save")) = (e.job_code, action) {
        let p = app.settings.profile_mut();
        if start {
            p.job_start = e.cards.clone();
        } else {
            p.job_end = e.cards.clone();
        }
        app.info(if start {
            tr("Saved: runs before every job.")
        } else {
            tr("Saved: runs after every job.")
        });
        return;
    }
    match action {
        Some("save") => {
            let m = finished(&e);
            let p = app.settings.profile_mut();
            match e.index.filter(|i| *i < p.macros.len()) {
                Some(i) => p.macros[i] = m,
                None => {
                    p.macros.push(m);
                    e.index = Some(p.macros.len() - 1);
                }
            }
            app.info(tf("Macro \"{}\" saved.", &[&e.name]));
            return;
        }
        Some("run") => {
            let m = finished(&e);
            let g = app.settings.profile().macro_code(&m, app.thickness());
            app.run_now(g);
        }
        Some("copy") => {
            let m = finished(&e);
            let g = app.settings.profile().macro_code(&m, app.thickness());
            ctx.copy_text(cards::klipper_macro(&e.name, &g));
            app.info(tr("Klipper macro copied. Paste it into printer.cfg (or a file it includes) and restart Klipper."));
        }
        _ => {}
    }
    if open {
        app.macro_editor = Some(e);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nested_card_actions() {
        let mut e = MacroEditor::new();
        e.cards = vec![
            Card::LaserOff,
            Card::Repeat {
                times: 2,
                cards: vec![Card::Pause, Card::Finish],
            },
        ];
        apply(&mut e, vec![1, 0], Act::Down);
        assert!(matches!(&e.cards[1], Card::Repeat { cards, .. } if cards[0] == Card::Finish));
        apply(&mut e, vec![1], Act::Target);
        assert_eq!(e.target, vec![1]);
        list_at(&mut e.cards, &[1]).unwrap().push(Card::LaserOff);
        apply(&mut e, vec![1], Act::Delete);
        assert_eq!(e.cards.len(), 1);
        assert!(e.target.is_empty(), "target went with the deleted card");
        apply(&mut e, vec![0], Act::Copy);
        assert_eq!(e.cards.len(), 2);
    }
}
