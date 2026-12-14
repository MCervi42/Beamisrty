// SPDX-License-Identifier: AGPL-3.0-or-later
//! The first start: the safety notes to acknowledge, then an offer of a
//! short guided tour. The tour points at each part of the app in turn and
//! can be taken again from Help or Settings › General.

use egui::{vec2, Color32, Rect, RichText, Stroke, Ui};

use crate::app::{App, Phase};
use crate::i18n::{tf, tr};
use crate::theme;

/// Raised when the safety notes change enough to show them again.
pub const ACK_VERSION: u32 = 1;

const ISSUES: &str = "https://github.com/MCervi42/Beamistry/issues";
const PULLS: &str = "https://github.com/MCervi42/Beamistry/pulls";

/// Remembers where a part of the window is, for the tour to point at.
pub fn mark(ctx: &egui::Context, key: &'static str, rect: Rect) {
    ctx.data_mut(|d| d.insert_temp(egui::Id::NULL.with(("tour", key)), rect));
}

fn marked(ctx: &egui::Context, key: &'static str) -> Option<Rect> {
    ctx.data(|d| d.get_temp(egui::Id::NULL.with(("tour", key))))
}

/// The tour in progress.
#[derive(Debug, Default)]
pub struct Tour {
    /// The step shown, if the tour is on.
    pub step: Option<usize>,
    /// The page the user was on, to go back to at the end.
    back_to: Option<Phase>,
    dock_was_open: bool,
}

struct Step {
    phase: Option<Phase>,
    target: &'static str,
    title: &'static str,
    text: &'static str,
    dock: bool,
}

const STEPS: [Step; 10] = [
    Step {
        phase: None,
        target: "phase-bar",
        title: "Five steps, left to right",
        text: "Machine, Material, Design, Prepare, Run. Each step shows what's done and what's left; click one to go there.",
        dock: false,
    },
    Step {
        phase: Some(Phase::Machine),
        target: "page",
        title: "1 · Machine",
        text: "Add your Klipper printer. The setup assistant finds it on the network, asks how the laser is wired, and sets the laser up in Klipper with backups. Swappable heads switch between printer and laser mode here.",
        dock: false,
    },
    Step {
        phase: Some(Phase::Material),
        target: "page",
        title: "2 · Material",
        text: "Pick what you're working with and its thickness. Its operations (cut, score, engrave…) bring power, speed and passes to your layers; make your own and test them with Tools › Material test grid.",
        dock: false,
    },
    Step {
        phase: Some(Phase::Design),
        target: "toolbar",
        title: "3 · Design: tools",
        text: "Draw rectangles, ellipses, polygons, lines and text, or import SVG, DXF, PDF, images and more (File › Import, or drop a file). Make › has boxes, inserts, gears and tests.",
        dock: false,
    },
    Step {
        phase: Some(Phase::Design),
        target: "canvas",
        title: "The bed",
        text: "The canvas is your machine's real bed. Drag to move, right-click for copy, paste, group and matrix. Number boxes take sums like 90-20.3.",
        dock: false,
    },
    Step {
        phase: Some(Phase::Design),
        target: "side",
        title: "Layers and settings",
        text: "Each colour is a layer with its own operation: cut, score or engrave, power, speed, passes, line width. The checklist at the top says what's left before Prepare.",
        dock: false,
    },
    Step {
        phase: Some(Phase::Prepare),
        target: "side",
        title: "4 · Prepare, at the machine",
        text: "Home, place the job on the material (as drawn, at the laser, on the bed or at a point), frame it, focus, and tick the checklist. The lights at the top unlock Start.",
        dock: false,
    },
    Step {
        phase: Some(Phase::Prepare),
        target: "canvas",
        title: "Click the job",
        text: "Corners and middles of the shapes light up under the mouse. Click one to send the laser there with the pointer on, or to move the job onto a mark on your material.",
        dock: false,
    },
    Step {
        phase: Some(Phase::Prepare),
        target: "dock",
        title: "Machine panel (J)",
        text: "Move X, Y and Z, the pointer, homing, motors off, fans and macros, on every page with a canvas. Float it or attach it to a side.",
        dock: true,
    },
    Step {
        phase: Some(Phase::Run),
        target: "menu",
        title: "5 · Run, and from your phone",
        text: "Run shows the progress and has Pause and Stop. Tools › Phone control lets you do Prepare and Run from your phone at the laser. Help › Take the tour shows this again.",
        dock: false,
    },
];

impl Tour {
    pub fn start(app: &mut App) {
        app.tour.back_to = Some(app.phase);
        app.tour.dock_was_open = app.settings.dock_open;
        app.tour.step = Some(0);
        app.settings.tour_offered = true;
    }

    fn finish(app: &mut App) {
        app.tour.step = None;
        app.settings.dock_open = app.tour.dock_was_open;
        if let Some(p) = app.tour.back_to.take() {
            app.phase = p;
        }
    }
}

/// The safety notes on first start, the tour offer, and the tour itself.
pub fn show(app: &mut App, ctx: &egui::Context) {
    if app.settings.ack_version < ACK_VERSION {
        acknowledge(app, ctx);
        return;
    }
    if !app.settings.tour_offered {
        offer(app, ctx);
        return;
    }
    tour(app, ctx);
}

/// The safety notes and the "not everything is tested yet" note.
pub fn notes(ui: &mut Ui) {
    let point = |ui: &mut Ui, t: &str| {
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("•").color(theme::accent()));
            ui.label(t);
        });
    };
    ui.label(RichText::new(tr("Laser safety")).strong());
    point(
        ui,
        tr("Wear safety glasses rated for your laser's wavelength, and so must anyone nearby."),
    );
    point(
        ui,
        tr("Never leave a running laser. Keep a fire extinguisher close and the area clear."),
    );
    point(ui, tr("Some materials give off toxic or corrosive fumes (PVC, vinyl, some plastics): never laser them. Vent the fumes outside."));
    point(
        ui,
        tr("Start at low power and check the position with the pointer before a real job."),
    );
    ui.add_space(8.0);
    ui.label(RichText::new(tr("Not everything is tested yet")).strong());
    ui.label(tr(
        "Beamistry is young. Some features haven't been tried on every machine yet (phone control, continuing an interrupted job, some Klipper setups). If something goes wrong or looks odd, please tell us: open an issue on GitHub with what you did, your Beamistry version and Klipper's log. If you can fix it, a pull request with the full fix is very welcome.",
    ));
    ui.horizontal_wrapped(|ui| {
        ui.hyperlink_to(tr("Report a problem (GitHub Issues)"), ISSUES);
        ui.label("·");
        ui.hyperlink_to(tr("Propose a fix (pull request)"), PULLS);
    });
    ui.add_space(8.0);
    ui.label(
        RichText::new(tr(
            "Beamistry is free software under the GNU AGPL, given as it is, without any warranty. You are responsible for your machine and what it does.",
        ))
        .color(theme::muted())
        .size(12.0),
    );
}

fn acknowledge(app: &mut App, ctx: &egui::Context) {
    let id = egui::Id::NULL.with("ack-ticked");
    let mut ticked: bool = ctx.data(|d| d.get_temp(id).unwrap_or(false));
    egui::Modal::new(egui::Id::NULL.with("safety-ack")).show(ctx, |ui| {
        ui.set_max_width(520.0);
        ui.heading(tr("Before you start"));
        ui.add_space(6.0);
        notes(ui);
        ui.add_space(10.0);
        ui.checkbox(&mut ticked, tr("I have read this and I understand"));
        ui.add_space(4.0);
        if ui
            .add_enabled(ticked, theme::primary_button(tr("Continue")))
            .clicked()
        {
            app.settings.ack_version = ACK_VERSION;
            app.save_settings_now();
        }
    });
    ctx.data_mut(|d| d.insert_temp(id, ticked));
}

fn offer(app: &mut App, ctx: &egui::Context) {
    egui::Modal::new(egui::Id::NULL.with("tour-offer")).show(ctx, |ui| {
        ui.set_max_width(440.0);
        ui.heading(tr("A quick tour?"));
        ui.label(tr(
            "A minute, ten short stops: where everything is and how a job goes from design to the laser. You can take it again any time from Help › Take the tour.",
        ));
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if ui.add(theme::primary_button(tr("Show me around"))).clicked() {
                Tour::start(app);
            }
            if ui.button(tr("Not now")).clicked() {
                app.settings.tour_offered = true;
            }
        });
    });
}

fn tour(app: &mut App, ctx: &egui::Context) {
    let Some(i) = app.tour.step else { return };
    let Some(step) = STEPS.get(i) else {
        Tour::finish(app);
        return;
    };
    if let Some(p) = step.phase {
        if app.phase != p {
            app.phase = p;
        }
    }
    if step.dock {
        app.settings.dock_open = true;
    } else if app.tour.dock_was_open != app.settings.dock_open && i > 0 {
        app.settings.dock_open = app.tour.dock_was_open;
    }
    let screen = ctx.content_rect();
    let target = marked(ctx, step.target).filter(|r| r.is_positive());
    // Dim everything but the part being shown.
    let dim = Color32::from_black_alpha(130);
    egui::Area::new(egui::Id::NULL.with("tour-dim"))
        .order(egui::Order::Foreground)
        .fixed_pos(screen.min)
        .interactable(false)
        .show(ctx, |ui| {
            ui.set_min_size(screen.size());
            let painter = ui.painter_at(screen);
            match target {
                Some(t) => {
                    let t = t.expand(4.0).intersect(screen);
                    for r in [
                        Rect::from_min_max(screen.min, egui::pos2(screen.max.x, t.min.y)),
                        Rect::from_min_max(egui::pos2(screen.min.x, t.max.y), screen.max),
                        Rect::from_min_max(
                            egui::pos2(screen.min.x, t.min.y),
                            egui::pos2(t.min.x, t.max.y),
                        ),
                        Rect::from_min_max(
                            egui::pos2(t.max.x, t.min.y),
                            egui::pos2(screen.max.x, t.max.y),
                        ),
                    ] {
                        painter.rect_filled(r, 0.0, dim);
                    }
                    painter.rect_stroke(
                        t,
                        8.0,
                        Stroke::new(2.5, theme::accent()),
                        egui::StrokeKind::Outside,
                    );
                }
                None => {
                    painter.rect_filled(screen, 0.0, dim);
                }
            }
        });
    // The card: beside the target where there's room, else in the middle.
    let size = vec2(380.0, 190.0);
    let pos = match target {
        Some(t) if screen.max.x - t.max.x > size.x + 30.0 => egui::pos2(
            t.max.x + 18.0,
            (t.center().y - size.y / 2.0).max(screen.min.y + 60.0),
        ),
        Some(t) if t.min.x - screen.min.x > size.x + 30.0 => egui::pos2(
            t.min.x - size.x - 18.0,
            (t.center().y - size.y / 2.0).max(screen.min.y + 60.0),
        ),
        Some(t) if screen.max.y - t.max.y > size.y + 30.0 => egui::pos2(
            (t.center().x - size.x / 2.0).max(screen.min.x + 20.0),
            t.max.y + 18.0,
        ),
        _ => screen.center() - size / 2.0,
    };
    let mut next = false;
    let mut back = false;
    let mut close = false;
    egui::Area::new(egui::Id::NULL.with("tour-card"))
        .order(egui::Order::Tooltip)
        .fixed_pos(pos)
        .constrain(true)
        .show(ctx, |ui| {
            egui::Frame::popup(ui.style())
                .inner_margin(egui::Margin::same(14))
                .stroke(Stroke::new(1.5, theme::accent()))
                .show(ui, |ui| {
                    ui.set_width(size.x - 28.0);
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(tf("{} of {}", &[&(i + 1), &STEPS.len()]))
                                .color(theme::muted())
                                .size(12.0),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.small_button(tr("End the tour")).clicked() {
                                close = true;
                            }
                        });
                    });
                    ui.label(RichText::new(tr(step.title)).strong().size(17.0));
                    ui.label(tr(step.text));
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        if i > 0 && ui.button(tr("‹ Back")).clicked() {
                            back = true;
                        }
                        let last = i + 1 == STEPS.len();
                        if ui
                            .add(theme::primary_button(if last {
                                tr("Done")
                            } else {
                                tr("Next ›")
                            }))
                            .clicked()
                        {
                            next = true;
                        }
                    });
                });
        });
    close |= ctx.input(|inp| inp.key_pressed(egui::Key::Escape));
    if close {
        Tour::finish(app);
    } else if next {
        if i + 1 >= STEPS.len() {
            Tour::finish(app);
        } else {
            app.tour.step = Some(i + 1);
        }
    } else if back {
        app.tour.step = Some(i - 1);
    }
}
