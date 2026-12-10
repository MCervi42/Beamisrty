// SPDX-License-Identifier: AGPL-3.0-or-later
//! Step-by-step material positioning.
//!
//! 1. How big a piece the job needs: the minimum, and a recommended size
//!    with a margin all round.
//! 2. The piece the user actually has, and its thickness.
//! 3. Where it goes on the bed, with exact coordinates for one corner and a
//!    button that moves the laser there.
//! 4. Checking all four corners under the laser (or tracing the outline).
//! 5. Focus and hold-down.
//! 6. Framing the job, then done.
//!
//! The marked material area and the job's placement are kept in step with
//! the guide, so the canvas always shows the plan.

use beamistry_core::placement::{Anchor, PlaceMode};
use egui::{vec2, Color32, RichText, Sense, Stroke, StrokeKind, Ui};
use kurbo::{Point, Rect, Size};

use crate::app::App;
use crate::i18n::{tf, tr};
use crate::theme;

/// Where the piece goes on the bed.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Spot {
    /// A spot on the bed: a corner, an edge or the middle.
    Bed(Anchor),
    /// Centred on the job where it is now.
    AroundJob,
    /// Its bottom-left corner at typed coordinates.
    Corner([f64; 2]),
}

#[derive(Debug, Clone)]
pub struct Guide {
    pub step: usize,
    /// Margin all round for the recommended size, mm.
    pub margin: f64,
    /// The piece the user has, mm.
    pub piece: [f64; 2],
    pub spot: Spot,
    /// Corners confirmed under the laser: bottom-left, bottom-right,
    /// top-right, top-left.
    pub checked: [bool; 4],
}

pub const STEPS: [&str; 6] = [
    "Material size",
    "Your piece",
    "Place it",
    "Check the corners",
    "Focus and hold-down",
    "Frame and go",
];

const CORNERS: [Anchor; 4] = [
    Anchor::BottomLeft,
    Anchor::BottomRight,
    Anchor::TopRight,
    Anchor::TopLeft,
];

impl Guide {
    pub fn new(app: &App) -> Self {
        let margin = 5.0;
        let piece = job_rect(app).map_or([100.0, 100.0], |j| {
            let r = recommended(j.size(), margin);
            [r.width, r.height]
        });
        // Material already marked: start from it.
        let (piece, spot) = match app.material_rect() {
            Some(m) => (
                [round1(m.width()), round1(m.height())],
                Spot::Corner([m.x0, m.y0]),
            ),
            None => (piece, Spot::Bed(Anchor::BottomLeft)),
        };
        Self {
            step: 0,
            margin,
            piece,
            spot,
            checked: [false; 4],
        }
    }

    pub fn piece_size(&self) -> Size {
        Size::new(self.piece[0], self.piece[1])
    }
}

fn round1(v: f64) -> f64 {
    (v * 10.0).round() / 10.0
}

/// The job's box on the machine: placed if a point is chosen, else as drawn.
fn job_rect(app: &App) -> Option<Rect> {
    app.placed_bounds().or_else(|| app.doc.output_bounds())
}

/// The recommended piece: the job plus a margin all round, rounded up to
/// whole millimetres.
pub fn recommended(job: Size, margin: f64) -> Size {
    Size::new(
        (job.width + 2.0 * margin).ceil(),
        (job.height + 2.0 * margin).ceil(),
    )
}

/// Where the piece lies on the bed.
pub fn material_spot(spot: Spot, bed: Rect, piece: Size, job: Option<Rect>) -> Rect {
    match spot {
        Spot::Bed(a) => crate::quickbar::spot_on_bed(bed, a, piece),
        Spot::AroundJob => {
            let c = job.map_or(bed.center(), |j| j.center());
            Rect::from_center_size(c, piece)
        }
        Spot::Corner([x, y]) => Rect::from_origin_size((x, y), piece),
    }
}

/// What's wrong with the piece, if anything: too small, too tight, or off
/// the bed.
pub fn fit_problems(
    job: Size,
    piece: Size,
    margin: f64,
    bed: Rect,
    at: Rect,
) -> Vec<(bool, String)> {
    let mut out = Vec::new();
    let short_w = job.width - piece.width;
    let short_h = job.height - piece.height;
    if short_w > 0.0 || short_h > 0.0 {
        let turned = piece.height >= job.width && piece.width >= job.height;
        out.push((
            true,
            if turned {
                tr("The piece is too small this way round, but it fits turned 90°: turn the design or the piece.").to_string()
            } else {
                tf(
                    "The piece is too small: {} mm short in width, {} mm in height.",
                    &[
                        &format!("{:.1}", short_w.max(0.0)),
                        &format!("{:.1}", short_h.max(0.0)),
                    ],
                )
            },
        ));
    } else if piece.width < job.width + 2.0 * margin - 0.05
        || piece.height < job.height + 2.0 * margin - 0.05
    {
        out.push((
            false,
            tr("It fits, but with less margin than recommended: place and check it carefully.")
                .to_string(),
        ));
    }
    let inside = at.x0 >= bed.x0 - 0.01
        && at.y0 >= bed.y0 - 0.01
        && at.x1 <= bed.x1 + 0.01
        && at.y1 <= bed.y1 + 0.01;
    if !inside {
        out.push((
            true,
            tr("At this spot the piece hangs off the bed.").to_string(),
        ));
    }
    out
}

/// Keeps the canvas in step: the marked material and, unless the job
/// stays where it is, the job centred on the piece.
fn apply(app: &mut App, g: &Guide, at: Rect) {
    app.settings.material_area = Some([at.x0, at.y0, at.x1, at.y1]);
    if g.spot != Spot::AroundJob {
        let pl = &mut app.settings.placement;
        pl.mode = PlaceMode::AtPoint;
        pl.anchor = Anchor::Center;
        pl.point = Some([at.center().x, at.center().y]);
    }
}

fn mm(v: f64) -> String {
    format!("{v:.1}")
}

pub fn open(app: &mut App) {
    if app.doc.output_bounds().is_none() {
        return app.error(tr(
            "Add something to the design first: the guide sizes the material from the job.",
        ));
    }
    app.position_guide = Some(Guide::new(app));
}

pub fn window(app: &mut App, ctx: &egui::Context) {
    let Some(mut g) = app.position_guide.take() else {
        return;
    };
    let mut open = true;
    let bed = {
        let p = app.settings.profile();
        p.bed_rect()
    };
    let job = job_rect(app);
    let connected = app.is_connected();
    let has_z = app.settings.profile().z.present;
    let mut close = false;
    crate::theme::dialog(ctx, tr("Position the material"))
        .open(&mut open)
        .collapsible(false)
        .resizable(false)
        .pivot(egui::Align2::CENTER_CENTER)
        .default_pos(ctx.content_rect().center())
        .show(ctx, |ui| {
            crate::theme::fit_body(ui, |ui| {
                ui.set_width(crate::theme::fit_width(ui.ctx(), 520.0));
                steps_header(ui, g.step);
                ui.add_space(8.0);
                let Some(j) = job else {
                    ui.label(tr("The design is empty."));
                    return;
                };
                let piece = g.piece_size();
                let at = material_spot(g.spot, bed, piece, job);
                // The job as it will run: centred on the piece unless it stays.
                let job_at = if g.spot == Spot::AroundJob {
                    j
                } else {
                    Rect::from_center_size(at.center(), j.size())
                };
                let problems = fit_problems(j.size(), piece, g.margin, bed, at);
                let blocked = problems.iter().any(|(bad, _)| *bad);
                if g.step >= 2 {
                    apply(app, &g, at);
                }
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.set_width(300.0);
                        match g.step {
                            0 => step_size(ui, &mut g, j.size()),
                            1 => step_piece(app, ui, &mut g, j.size(), &problems),
                            2 => step_place(app, ui, &mut g, at, connected, &problems),
                            3 => step_corners(app, ui, &mut g, at, connected),
                            4 => step_focus(app, ui, connected, has_z),
                            _ => step_frame(app, ui, connected, job_at, at),
                        }
                    });
                    ui.add_space(8.0);
                    mini_map(ui, bed, at, job_at, g.step >= 2, matches!(g.step, 2 | 3));
                });
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if g.step > 0 && ui.button(tr("Back")).clicked() {
                        g.step -= 1;
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if g.step + 1 < STEPS.len() {
                            let stop = blocked && (1..=2).contains(&g.step);
                            if ui
                                .add_enabled(!stop, theme::primary_button(tr("Next")))
                                .on_disabled_hover_text(tr("Fix the problem above first."))
                                .clicked()
                            {
                                g.step += 1;
                            }
                        } else if ui.add(theme::primary_button(tr("Done"))).clicked() {
                            close = true;
                        }
                        ui.label(
                            RichText::new(tf("Step {} of {}", &[&(g.step + 1), &STEPS.len()]))
                                .size(12.0)
                                .color(theme::muted()),
                        );
                    });
                });
            })
        });
    if close {
        app.info(tr("Material placed: the canvas shows it on the bed."));
    } else if open {
        app.position_guide = Some(g);
    }
}

fn steps_header(ui: &mut Ui, step: usize) {
    // Numbers for every step, the name only for the current one: fits on
    // one line in every language.
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        for (i, name) in STEPS.iter().enumerate() {
            let (fill, text) = if i == step {
                (theme::accent(), theme::accent_text())
            } else if i < step {
                (theme::surface_hi(), theme::text())
            } else {
                (theme::surface(), theme::muted())
            };
            let label = if i == step {
                format!("{}  {}", i + 1, tr(name))
            } else {
                (i + 1).to_string()
            };
            egui::Frame::new()
                .fill(fill)
                .corner_radius(theme::radius())
                .inner_margin(egui::Margin::symmetric(8, 3))
                .show(ui, |ui| {
                    ui.add(
                        egui::Label::new(RichText::new(label).size(12.0).color(text))
                            .wrap_mode(egui::TextWrapMode::Extend),
                    );
                })
                .response
                .on_hover_text(tr(name));
        }
    });
}

fn tip(ui: &mut Ui, text: &str) {
    ui.label(
        RichText::new(format!("· {text}"))
            .size(12.0)
            .color(theme::muted()),
    );
}

fn big(ui: &mut Ui, text: String) {
    ui.label(RichText::new(text).size(16.0).strong());
}

fn problems_list(ui: &mut Ui, problems: &[(bool, String)]) {
    for (bad, text) in problems {
        let c = if *bad { theme::danger() } else { theme::warn() };
        ui.label(RichText::new(text).color(c));
    }
}

fn step_size(ui: &mut Ui, g: &mut Guide, job: Size) {
    ui.label(tf(
        "The job measures {} × {} mm.",
        &[&mm(job.width), &mm(job.height)],
    ));
    ui.add_space(4.0);
    ui.label(tr("Smallest piece that works"));
    big(ui, format!("{} × {} mm", mm(job.width), mm(job.height)));
    ui.label(tr("Recommended piece"));
    let r = recommended(job, g.margin);
    big(ui, format!("{} × {} mm", mm(r.width), mm(r.height)));
    ui.horizontal_wrapped(|ui| {
        let l = ui.label(tr("Margin all round"));
        ui.add(
            crate::calc::drag(&mut g.margin)
                .range(0.0..=50.0)
                .speed(0.5)
                .suffix(" mm"),
        )
        .labelled_by(l.id);
    });
    ui.add_space(6.0);
    tip(
        ui,
        tr("A margin leaves room for small placement errors and for burnt, uneven edges."),
    );
    tip(
        ui,
        tr("Cut parts should not touch the edge of the piece: they may fall or tilt."),
    );
    tip(
        ui,
        tr("Use a flat piece: warped material goes out of focus."),
    );
    if ui.button(tr("Use the recommended size")).clicked() {
        g.piece = [r.width, r.height];
        g.step = 1;
    }
}

fn step_piece(app: &mut App, ui: &mut Ui, g: &mut Guide, job: Size, problems: &[(bool, String)]) {
    ui.label(tr("Measure the piece you have and enter its size."));
    ui.add_space(4.0);
    egui::Grid::new("guide-piece")
        .num_columns(2)
        .spacing(vec2(12.0, 6.0))
        .show(ui, |ui| {
            let l = ui.label(tr("Width (X)"));
            ui.add(
                crate::calc::drag(&mut g.piece[0])
                    .range(1.0..=5000.0)
                    .speed(0.1)
                    .suffix(" mm"),
            )
            .labelled_by(l.id);
            ui.end_row();
            let l = ui.label(tr("Height (Y)"));
            ui.add(
                crate::calc::drag(&mut g.piece[1])
                    .range(1.0..=5000.0)
                    .speed(0.1)
                    .suffix(" mm"),
            )
            .labelled_by(l.id);
            ui.end_row();
            let l = ui.label(tr("Thickness"));
            let mut t = app.thickness();
            if ui
                .add(
                    crate::calc::drag(&mut t)
                        .range(0.0..=100.0)
                        .speed(0.05)
                        .suffix(" mm"),
                )
                .labelled_by(l.id)
                .changed()
            {
                app.set_thickness(t);
            }
            ui.end_row();
        });
    if ui.small_button(tr("Swap width and height")).clicked() {
        g.piece.swap(0, 1);
    }
    ui.add_space(4.0);
    if problems.iter().all(|(bad, _)| !bad) && g.piece[0] >= job.width && g.piece[1] >= job.height {
        let spare_w = g.piece[0] - job.width;
        let spare_h = g.piece[1] - job.height;
        ui.label(
            RichText::new(tf(
                "Fits, with {} mm spare in width and {} mm in height.",
                &[&mm(spare_w), &mm(spare_h)],
            ))
            .color(theme::ok()),
        );
    }
    problems_list(ui, problems);
    tip(ui, tr("Thickness sets the focus height for this job."));
}

fn step_place(
    app: &mut App,
    ui: &mut Ui,
    g: &mut Guide,
    at: Rect,
    connected: bool,
    problems: &[(bool, String)],
) {
    ui.label(tr("Where should the piece go?"));
    let mut choice = match g.spot {
        Spot::Bed(_) => 0,
        Spot::AroundJob => 1,
        Spot::Corner(_) => 2,
    };
    ui.horizontal_wrapped(|ui| {
        ui.selectable_value(&mut choice, 0, tr("A spot on the bed"));
        ui.selectable_value(&mut choice, 1, tr("Where the job is now"));
        ui.selectable_value(&mut choice, 2, tr("At coordinates"));
    });
    match (choice, g.spot) {
        (0, Spot::Bed(_)) | (1, Spot::AroundJob) | (2, Spot::Corner(_)) => {}
        (0, _) => g.spot = Spot::Bed(Anchor::BottomLeft),
        (1, _) => g.spot = Spot::AroundJob,
        _ => g.spot = Spot::Corner([round1(at.x0), round1(at.y0)]),
    }
    match &mut g.spot {
        Spot::Bed(a) => {
            ui.horizontal(|ui| {
                if let Some(n) = crate::position::anchor_grid(ui, "guide-spot", Some(*a), true) {
                    *a = n;
                }
                ui.label(
                    RichText::new(tr(
                        "Pick a corner to push the piece against your stops, or the middle.",
                    ))
                    .size(12.0)
                    .color(theme::muted()),
                );
            });
        }
        Spot::AroundJob => {
            tip(
                ui,
                tr("The piece is centred on the job as it sits on the canvas."),
            );
        }
        Spot::Corner(c) => {
            ui.horizontal_wrapped(|ui| {
                ui.label(tr("Bottom-left corner"));
                ui.add(
                    crate::calc::drag(&mut c[0])
                        .speed(0.1)
                        .prefix("X ")
                        .suffix(" mm"),
                );
                ui.add(
                    crate::calc::drag(&mut c[1])
                        .speed(0.1)
                        .prefix("Y ")
                        .suffix(" mm"),
                );
            });
            if let Some(p) = app.laser_xy() {
                if ui
                    .small_button(tr("Use the laser's position"))
                    .on_hover_text(tr(
                        "Jog the laser over the piece's bottom-left corner first.",
                    ))
                    .clicked()
                {
                    *c = [round1(p.x), round1(p.y)];
                }
            }
        }
    }
    ui.add_space(6.0);
    ui.label(tf(
        "Put the {} × {} mm piece with its bottom-left corner at:",
        &[&mm(at.width()), &mm(at.height())],
    ));
    big(ui, format!("X {} · Y {}", mm(at.x0), mm(at.y0)));
    crate::controls::pointer_row(app, ui);
    if ui
        .add_enabled(
            connected,
            theme::primary_button(tr("Move the laser to that corner")),
        )
        .on_disabled_hover_text(tr("Connect to the machine first."))
        .clicked()
    {
        app.move_to(Point::new(at.x0, at.y0));
    }
    tip(
        ui,
        tr("Bottom of the screen is the front of the machine (Y 0)."),
    );
    problems_list(ui, problems);
}

fn corner_name(a: Anchor) -> &'static str {
    match a {
        Anchor::BottomLeft => "Bottom-left",
        Anchor::BottomRight => "Bottom-right",
        Anchor::TopRight => "Top-right",
        _ => "Top-left",
    }
}

fn step_corners(app: &mut App, ui: &mut Ui, g: &mut Guide, at: Rect, connected: bool) {
    ui.label(tr(
        "Send the laser to each corner and check it sits just inside the piece.",
    ));
    ui.add_space(4.0);
    crate::controls::pointer_row(app, ui);
    ui.add_space(4.0);
    egui::Grid::new("guide-corners")
        .num_columns(3)
        .spacing(vec2(10.0, 6.0))
        .show(ui, |ui| {
            for (i, a) in CORNERS.iter().enumerate() {
                let p = a.point(at);
                ui.checkbox(&mut g.checked[i], tr(corner_name(*a)));
                ui.label(
                    RichText::new(format!("X {} · Y {}", mm(p.x), mm(p.y)))
                        .monospace()
                        .size(12.0),
                );
                if ui
                    .add_enabled(connected, egui::Button::new(tr("Go")))
                    .on_disabled_hover_text(tr("Connect to the machine first."))
                    .clicked()
                {
                    app.move_to(p);
                    g.checked[i] = true;
                }
                ui.end_row();
            }
        });
    ui.add_space(4.0);
    if ui
        .add_enabled(connected, egui::Button::new(tr("Trace the whole outline")))
        .on_hover_text(tr(
            "Runs the laser around the piece's edge, beam off or at pointer power.",
        ))
        .clicked()
    {
        app.frame_material();
    }
    let done = g.checked.iter().filter(|c| **c).count();
    let (text, color) = if done == 4 {
        (tr("All four corners checked."), theme::ok())
    } else {
        (
            tr("Tick each corner once the laser is over it."),
            theme::muted(),
        )
    };
    ui.label(RichText::new(text).color(color));
    tip(
        ui,
        tr("A corner off? Nudge the piece, not the numbers: the numbers match the job."),
    );
    tip(
        ui,
        tr("If the piece sits askew, square it against a stop or a straight edge."),
    );
}

fn step_focus(app: &mut App, ui: &mut Ui, connected: bool, has_z: bool) {
    ui.label(tf("Material thickness: {} mm.", &[&mm(app.thickness())]));
    ui.add_space(4.0);
    if has_z {
        if ui
            .add_enabled(connected, theme::primary_button(tr("Move to focus height")))
            .on_disabled_hover_text(tr("Connect to the machine first."))
            .clicked()
        {
            app.move_to_focus();
        }
        if app.settings.profile().z.probe().is_some()
            && ui
                .add_enabled(
                    connected,
                    egui::Button::new(tr("Probe the material and focus")),
                )
                .on_hover_text(tr(
                    "Touches the piece with the probe and sets the focus from what it finds.",
                ))
                .clicked()
        {
            app.probe_focus_here();
        }
    } else {
        tip(
            ui,
            tr("No Z axis: set the focus by hand with your gauge or spacer, on top of the piece."),
        );
    }
    ui.add_space(4.0);
    ui.label(tr("Before you start:"));
    tip(
        ui,
        tr("Hold the piece flat: tape, magnets or pins clear of the job's path."),
    );
    tip(
        ui,
        tr("Nothing under the piece that must not burn; leave the honeycomb or slats clear."),
    );
    tip(
        ui,
        tr("Air assist on for cutting; check the lens is clean."),
    );
}

fn step_frame(app: &mut App, ui: &mut Ui, connected: bool, job: Rect, at: Rect) {
    ui.label(tr("Last check: trace the job's outline on the piece."));
    let m = (job.x0 - at.x0)
        .min(at.x1 - job.x1)
        .min(job.y0 - at.y0)
        .min(at.y1 - job.y1);
    ui.label(tf("Smallest margin to the edge: {} mm.", &[&mm(m)]));
    ui.add_space(4.0);
    if ui
        .add_enabled(connected, theme::primary_button(tr("Frame the job")))
        .on_disabled_hover_text(tr("Connect to the machine first."))
        .clicked()
    {
        app.frame();
    }
    tip(
        ui,
        tr("The frame should stay inside the piece on every side."),
    );
    tip(
        ui,
        tr("Then go to Run: the checklist there covers the rest."),
    );
}

/// A small top-down view: bed, piece, job and the corner to aim for.
fn mini_map(ui: &mut Ui, bed: Rect, piece: Rect, job: Rect, show_piece: bool, mark_corner: bool) {
    let size = vec2(190.0, 164.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let p = ui.painter_at(rect);
    // Room for the "front" label under the bed.
    let area = egui::Rect::from_min_max(rect.min, rect.max - vec2(0.0, 14.0)).shrink(6.0);
    let s = (area.width() as f64 / bed.width()).min(area.height() as f64 / bed.height()) as f32;
    let origin = egui::pos2(
        area.center().x - bed.width() as f32 * s / 2.0,
        area.center().y + bed.height() as f32 * s / 2.0,
    );
    let to = |q: Point| egui::pos2(origin.x + q.x as f32 * s, origin.y - q.y as f32 * s);
    let r =
        |b: Rect| egui::Rect::from_two_pos(to(Point::new(b.x0, b.y0)), to(Point::new(b.x1, b.y1)));
    p.rect_filled(r(bed), 3.0, theme::bed());
    p.rect_stroke(
        r(bed),
        3.0,
        Stroke::new(1.0, theme::bed_border()),
        StrokeKind::Inside,
    );
    if show_piece {
        p.rect_filled(
            r(piece),
            1.0,
            Color32::from_rgba_unmultiplied(0xc8, 0x9b, 0x5f, 200),
        );
    }
    p.rect_stroke(
        r(job),
        0.0,
        Stroke::new(1.2, theme::accent()),
        StrokeKind::Middle,
    );
    if mark_corner {
        p.circle_filled(to(Point::new(piece.x0, piece.y0)), 3.5, theme::danger());
    }
    p.text(
        egui::pos2(area.center().x, origin.y + 3.0),
        egui::Align2::CENTER_TOP,
        tr("front"),
        egui::FontId::proportional(10.0),
        theme::muted(),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_and_fit() {
        let job = Size::new(100.0, 100.0);
        assert_eq!(recommended(job, 5.0), Size::new(110.0, 110.0));
        let bed = Rect::new(0.0, 0.0, 300.0, 200.0);
        let ok = material_spot(
            Spot::Bed(Anchor::BottomLeft),
            bed,
            Size::new(110.0, 110.0),
            None,
        );
        assert!(fit_problems(job, ok.size(), 5.0, bed, ok).is_empty());
        // Tight but usable.
        let tight = Rect::from_origin_size((10.0, 10.0), (104.0, 104.0));
        let p = fit_problems(job, tight.size(), 5.0, bed, tight);
        assert!(p.len() == 1 && !p[0].0);
        // Too small, and off the bed.
        let small = Rect::from_origin_size((250.0, 10.0), (90.0, 120.0));
        let p = fit_problems(job, small.size(), 5.0, bed, small);
        assert_eq!(p.iter().filter(|(bad, _)| *bad).count(), 2);
        // Typed corner and centring on the job.
        let c = material_spot(
            Spot::Corner([102.0, 110.0]),
            bed,
            Size::new(108.6, 110.4),
            None,
        );
        assert_eq!((c.x0, c.y0), (102.0, 110.0));
        let j = Rect::new(20.0, 20.0, 60.0, 40.0);
        let a = material_spot(Spot::AroundJob, bed, Size::new(50.0, 30.0), Some(j));
        assert_eq!(a.center(), j.center());
    }
}
