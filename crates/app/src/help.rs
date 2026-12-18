// SPDX-License-Identifier: AGPL-3.0-or-later
//! Explanations for settings: a card with a moving picture, a few plain
//! sentences and a tip, shown when the pointer rests on a setting or on the
//! small ⓘ beside its name. All of them can also be read in one place,
//! Help › Settings explained.

use egui::{vec2, Color32, Painter, Rect, Response, RichText, Sense, Stroke, Ui};

use crate::app::App;
use crate::i18n::tr;
use crate::{art, pics, theme};

pub type Pic = fn(&Painter, Rect, f32);

pub struct Topic {
    pub title: &'static str,
    pub body: &'static str,
    pub tip: Option<&'static str>,
    pub pic: Option<Pic>,
}

/// The topics by group, in the order Settings explained lists them.
pub fn groups() -> Vec<(&'static str, &'static [&'static str])> {
    vec![
        (
            tr("Burning"),
            &["power", "speed", "passes", "air", "focus_offset"],
        ),
        (
            tr("Fills"),
            &[
                "interval",
                "angle",
                "crosshatch",
                "direction",
                "grouping",
                "overscan",
            ],
        ),
        (
            tr("Cuts and lines"),
            &[
                "line_width",
                "line_spacing",
                "kerf",
                "inside_first",
                "tabs",
                "lead_in",
                "overcut",
            ],
        ),
        (
            tr("Pictures"),
            &["image_mode", "min_power", "threshold", "gamma"],
        ),
        (
            tr("Machine"),
            &[
                "watts",
                "work_area",
                "bed_origin",
                "laser_offset",
                "travel",
                "accel",
                "pointer",
                "framing",
                "focus_height",
                "thickness",
                "probe",
            ],
        ),
        (tr("Jobs"), &["anchor", "continue"]),
    ]
}

/// The explanation with this id.
pub fn topic(id: &str) -> Option<Topic> {
    let t = |title, body, tip: Option<&'static str>, pic: Pic| Topic {
        title,
        body,
        tip,
        pic: Some(pic),
    };
    Some(match id {
        "power" => t(
            tr("Power"),
            tr("How strong the laser is, in % of its full power. More power burns darker and cuts deeper, but also wider, with more smoke and charring."),
            Some(tr("Start low on a scrap and go up in steps of about 10 %. The material presets are a good start.")),
            pics::power,
        ),
        "speed" => t(
            tr("Speed"),
            tr("How fast the head moves while the laser is on. Slower gives the beam more time on each spot: darker and deeper. Faster: lighter marks and a shorter job."),
            Some(tr("Power and speed work together: half the speed burns about as much as twice the power.")),
            pics::speed,
        ),
        "passes" => t(
            tr("Passes"),
            tr("How many times the laser goes over the same path. Each pass cuts a little deeper, so thick material is cut in a few quick passes instead of one slow one that burns the edges."),
            Some(tr("For cutting, 2–3 faster passes usually give cleaner edges than one slow pass.")),
            pics::passes,
        ),
        "interval" => t(
            tr("Line interval"),
            tr("For fills and pictures: how far apart the lines are. About the size of the laser's spot gives an even, solid fill. Wider and the lines show; closer is darker and slower."),
            Some(tr("0.1 mm suits most diode lasers (254 lines per inch).")),
            pics::interval,
        ),
        "angle" => t(
            tr("Fill angle"),
            tr("Which way the fill lines run. 0° is left to right, 90° is up and down. Turn it to follow the wood's grain or the long side of a shape."),
            Some(tr("45° hides small steps on round edges.")),
            pics::angle,
        ),
        "crosshatch" => t(
            tr("Cross-hatch"),
            tr("Fills the shape a second time with lines at right angles to the first. Darker and more even, with no visible line direction, but it takes twice as long."),
            None,
            pics::crosshatch,
        ),
        "direction" => t(
            tr("Direction"),
            tr("Both ways burns on the way back too: about twice as fast. One way always burns in the same direction: slower, but edges line up even when the machine has a little play (backlash)."),
            Some(tr("If edges look jagged or doubled, try One way.")),
            pics::direction,
        ),
        "grouping" => t(
            tr("Fill shapes"),
            tr("Together sweeps over all the shapes at once: best for text and shapes side by side. One by one finishes each shape before the next: less travel when shapes are far apart."),
            None,
            pics::grouping,
        ),
        "overscan" => t(
            tr("Overscan"),
            tr("The head runs a little past each end of a line with the laser off. It is already at full speed when it burns, so the ends of the lines don't come out darker."),
            Some(tr("2–5 mm is plenty for most machines. The design needs that much room around it.")),
            pics::overscan,
        ),
        "line_width" => t(
            tr("Line width"),
            tr("Makes a line wider than the beam: it is burnt as several lines side by side. For text, it gives each letter a bold outline instead of a fill. 0 = one line, as wide as the beam."),
            None,
            pics::line_width,
        ),
        "line_spacing" => t(
            tr("Line spacing"),
            tr("The distance between the lines that build up a wide line. About the size of the spot, so they just overlap, gives a solid result; closer is more even but slower."),
            None,
            pics::line_spacing,
        ),
        "kerf" => t(
            tr("Kerf"),
            tr("The beam burns away a thin strip of material as it cuts: that strip is the kerf. Beamistry moves outlines out and holes in by half of it, so parts come out the size you drew."),
            Some(tr("Measure it once with Make › Kerf test. It matters for parts that fit together, like boxes and joints.")),
            pics::kerf,
        ),
        "inside_first" => t(
            tr("Holes before outlines"),
            tr("Cuts the shapes inside a part first, then its outline. Once a part is cut free it can drop or shift, and a hole cut after that would land in the wrong place."),
            None,
            pics::inside_first,
        ),
        "tabs" => t(
            tr("Tabs"),
            tr("Small bridges left uncut on each part's outline, so parts stay in the sheet until the job is done. Snap them out afterwards and sand the little nub."),
            Some(tr("2–4 tabs of about 0.5 mm hold most small parts.")),
            pics::tabs,
        ),
        "lead_in" => t(
            tr("Lead-in"),
            tr("Starts the cut a little outside the part, on the waste side, and runs into the outline. The small mark where the laser starts ends up on the waste instead of on the part's edge."),
            None,
            pics::lead_in,
        ),
        "overcut" => t(
            tr("Overcut"),
            tr("Keeps cutting a little past where the cut started, so its end overlaps its start and the part is sure to come free."),
            None,
            pics::overcut,
        ),
        "air" => t(
            tr("Air assist"),
            tr("A stream of air at the beam blows smoke and flames away. Cuts come out cleaner and less charred. For engraving it's often better off: it can blow dust and soot into the surface."),
            None,
            pics::air,
        ),
        "focus_offset" => t(
            tr("Focus offset"),
            tr("Lifts the laser out of focus for this layer. The spot gets wider and softer: good for shading, polishing or light marks. 0 = sharp, in focus."),
            None,
            pics::focus_offset,
        ),
        "image_mode" => t(
            tr("Image mode"),
            tr("How a picture becomes laser marks. Dither uses dots at one power, like a newspaper photo. Grayscale changes the power with the brightness. Threshold makes every pixel black or white."),
            Some(tr("Photos: Dither on diode lasers, Grayscale on wood and leather. Logos: Threshold.")),
            pics::image_modes,
        ),
        "min_power" => t(
            tr("Min power"),
            tr("In Grayscale, the power for the lightest grey that still burns. Power rises from here up to the layer's power for black. Below it the wood doesn't mark at all, so light greys would be lost."),
            None,
            pics::min_power,
        ),
        "threshold" => t(
            tr("Threshold"),
            tr("Pixels darker than this are burnt, lighter ones are left. Higher burns more of the picture, lower burns less."),
            None,
            pics::threshold,
        ),
        "gamma" => t(
            tr("Gamma"),
            tr("Bends the middle greys without changing black and white. Above 1 opens up dark areas so their detail shows; below 1 makes the mid-tones deeper."),
            None,
            pics::gamma,
        ),
        "watts" => t(
            tr("Laser power"),
            tr("The laser's optical output in watts, as written on the module: not the power it draws from the wall. Material presets are scaled to it, so a stronger laser gets a lower %."),
            None,
            pics::watts,
        ),
        "work_area" => t(
            tr("Work area"),
            tr("How far the laser can reach: width × depth in mm. The canvas shows it as the bed, and jobs that don't fit are stopped before they start."),
            None,
            pics::work_area,
        ),
        "bed_origin" => t(
            tr("Work area starts at"),
            tr("Where the bed's front-left corner is, measured from the machine's 0,0. When the head can go past the bed at its endstops, the numbers are negative."),
            Some(tr("The bed and axes guide in Calibrations measures it for you.")),
            pics::bed_origin,
        ),
        "laser_offset" => t(
            tr("Laser offset"),
            tr("How far from the printer's reported position the beam actually lands. Toolchangers and lasers mounted beside the nozzle need it, or every job lands a little off."),
            Some(tr("Measure it with Tools › Laser offset calibration.")),
            pics::laser_offset,
        ),
        "travel" => t(
            tr("Travel speed"),
            tr("How fast the head moves between shapes with the laser off. Faster saves time; too fast can make some machines lose steps."),
            None,
            pics::travel,
        ),
        "accel" => t(
            tr("Acceleration"),
            tr("How quickly the head speeds up and slows down: Klipper's max_accel. With the machine's real value, job times and the preview match what happens."),
            None,
            pics::accel,
        ),
        "pointer" => t(
            tr("Pointer power"),
            tr("A very low power that shows a dot on the material without marking it. Used for framing and to see where the laser is."),
            Some(tr("Diode lasers: about 0.5–2 %. Check on scrap that it leaves no mark.")),
            pics::pointer,
        ),
        "framing" => t(
            tr("Framing"),
            tr("The head goes round the job's outline so you can see where it will land before burning, with the pointer on or with the laser off."),
            None,
            pics::framing,
        ),
        "focus_height" => t(
            tr("Focus height"),
            tr("The Z height where the beam is sharpest on the bare bed. Beamistry adds the material's thickness, so the focus sits on top of the material."),
            Some(tr("Find it with the focus test in Calibrations.")),
            pics::focus_height,
        ),
        "thickness" => t(
            tr("Material thickness"),
            tr("How thick the material is. With a Z axis, the laser is lifted by this much so the beam stays in focus on the surface."),
            Some(tr("Measure with calipers: plywood is often thinner or thicker than its name says.")),
            pics::thickness,
        ),
        "probe" => t(
            tr("Probe offset"),
            tr("The difference between the focus height and the height where the probe triggers. With it, the probe touches the material and the laser focuses on that exact spot: no thickness to measure."),
            None,
            pics::probe,
        ),
        "anchor" => t(
            tr("Anchor point"),
            tr("Which point of the job goes on the chosen spot: a corner, the middle of an edge or the centre. With the bottom-left corner, the job grows up and to the right from the laser."),
            None,
            pics::anchor,
        ),
        "continue" => t(
            tr("Continuing a job"),
            tr("After a stop, a job can carry on where it left off. It starts a few moves earlier, because the printer reads ahead and the last moves before the stop may not have been burnt."),
            None,
            pics::continue_job,
        ),
        _ => return None,
    })
}

/// Width of the cards.
const CARD_W: f32 = 320.0;

/// The card: picture, title, words and tip.
pub fn card(ui: &mut Ui, t: &Topic, width: f32) {
    egui::Frame::new().inner_margin(4).show(ui, |ui| {
        ui.set_width(width);
        if let Some(pic) = t.pic {
            let h = (width * 0.47).round();
            let (r, _) = ui.allocate_exact_size(vec2(width, h), Sense::hover());
            let p = ui.painter_at(r.expand(2.0));
            art::stage(&p, r);
            let time = art::time(&p);
            pic(&p.with_clip_rect(r.shrink(1.0)), r, time);
            if theme::animations_on() {
                ui.ctx().request_repaint();
            }
            ui.add_space(10.0);
        }
        ui.label(
            RichText::new(t.title)
                .size(15.0)
                .strong()
                .color(theme::text()),
        );
        ui.add_space(2.0);
        ui.add(
            egui::Label::new(
                RichText::new(t.body)
                    .size(12.5)
                    .color(theme::text().gamma_multiply(0.88)),
            )
            .wrap(),
        );
        if let Some(tip) = t.tip {
            ui.add_space(8.0);
            egui::Frame::new()
                .fill(theme::accent().gamma_multiply(0.10))
                .corner_radius(8)
                .inner_margin(egui::Margin::symmetric(10, 7))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal_top(|ui| {
                        let (r, _) = ui.allocate_exact_size(vec2(14.0, 16.0), Sense::hover());
                        bulb(ui.painter(), r.center());
                        ui.add(
                            egui::Label::new(
                                RichText::new(tip)
                                    .size(12.0)
                                    .color(theme::text().gamma_multiply(0.85)),
                            )
                            .wrap(),
                        );
                    });
                });
        }
    });
}

/// A little light bulb for tips.
fn bulb(p: &Painter, c: egui::Pos2) {
    let a = theme::accent();
    theme::glow(p, c - vec2(0.0, 1.5), 8.0, a.gamma_multiply(0.35));
    p.circle_filled(c - vec2(0.0, 2.0), 4.2, a);
    p.rect_filled(
        Rect::from_center_size(c + vec2(0.0, 3.6), vec2(4.0, 2.6)),
        1.0,
        a.gamma_multiply(0.75),
    );
}

/// The ⓘ beside a setting's name.
pub fn info_icon(p: &Painter, c: egui::Pos2, hot: bool) {
    let col = if hot {
        theme::accent()
    } else {
        theme::muted().gamma_multiply(0.8)
    };
    if hot {
        theme::glow(p, c, 10.0, theme::accent().gamma_multiply(0.25));
    }
    p.circle_stroke(c, 5.5, Stroke::new(1.1, col));
    p.circle_filled(c + vec2(0.0, -2.6), 0.9, col);
    p.line_segment(
        [c + vec2(0.0, -0.8), c + vec2(0.0, 2.9)],
        Stroke::new(1.3, col),
    );
}

/// Adds the explanation to anything that can be hovered.
pub trait Explain {
    fn explain(self, id: &str) -> Self;
}

impl Explain for Response {
    fn explain(self, id: &str) -> Response {
        match topic(id) {
            Some(t) => self.on_hover_ui(|ui| card(ui, &t, CARD_W)),
            None => self,
        }
    }
}

/// A setting's name with the ⓘ after it; hovering either shows the card.
pub fn label(ui: &mut Ui, text: &str, id: &str) -> Response {
    let (l, icon) = ui
        .horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            let l = ui.label(text);
            let (r, icon) = ui.allocate_exact_size(vec2(13.0, 13.0), Sense::hover());
            (l, (r, icon))
        })
        .inner;
    let (r, icon) = icon;
    let hot = l.hovered() || icon.hovered();
    info_icon(ui.painter(), r.center(), hot);
    let id_str = id;
    let resp = l.union(icon);
    resp.explain(id_str)
}

// ---------------------------------------------------------------- The window

/// Help › Settings explained: every explanation, by group, with search.
pub fn window(app: &mut App, ctx: &egui::Context) {
    if !app.explain_open {
        return;
    }
    let mut open = true;
    let screen = ctx.content_rect();
    theme::window(ctx, tr("Settings explained"))
        .open(&mut open)
        .default_size(vec2(780.0, 560.0).min(screen.size() - vec2(40.0, 60.0)))
        .vscroll(false)
        .show(ctx, |ui| {
            let qid = ui.scope_id().with("explain-search");
            let mut q: String = ui.data_mut(|d| d.get_temp(qid).unwrap_or_default());
            let narrow = ui.available_width() < 640.0;
            let list_w = if narrow { 190.0 } else { 220.0 };
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    ui.set_width(list_w);
                    ui.add(egui::TextEdit::singleline(&mut q).hint_text(tr("Search")).desired_width(list_w - 8.0));
                    ui.add_space(6.0);
                    egui::ScrollArea::vertical().id_salt("explain-list").auto_shrink([false, false]).show(ui, |ui| {
                        let ql = q.to_lowercase();
                        for (group, ids) in groups() {
                            let shown: Vec<(&str, Topic)> = ids
                                .iter()
                                .filter_map(|id| topic(id).map(|t| (*id, t)))
                                .filter(|(_, t)| ql.is_empty() || t.title.to_lowercase().contains(&ql) || t.body.to_lowercase().contains(&ql))
                                .collect();
                            if shown.is_empty() {
                                continue;
                            }
                            ui.add_space(6.0);
                            ui.label(RichText::new(group.to_uppercase()).size(10.5).strong().color(theme::muted()));
                            for (id, t) in shown {
                                let on = app.explain_topic == id;
                                let r = ui.add(egui::Button::selectable(on, t.title).min_size(vec2(list_w - 14.0, 26.0)));
                                if r.clicked() {
                                    app.explain_topic = id;
                                }
                            }
                        }
                    });
                });
                ui.separator();
                ui.vertical(|ui| {
                    if let Some(t) = topic(app.explain_topic) {
                        let w = (ui.available_width() - 12.0).clamp(280.0, 520.0);
                        egui::ScrollArea::vertical().id_salt("explain-card").auto_shrink([false, false]).show(ui, |ui| {
                            card(ui, &t, w);
                            ui.add_space(8.0);
                            ui.label(RichText::new(tr("Point at a setting, or at the small i beside its name, to see its explanation where you use it.")).size(11.5).color(theme::muted()));
                        });
                    }
                });
            });
            ui.data_mut(|d| d.insert_temp(qid, q));
        });
    if !open {
        app.explain_open = false;
    }
}

/// Colours for the setting icons in the Settings window's side bar.
pub fn icon_colors(n: usize) -> (Color32, Color32) {
    const C: [(u8, u8, u8); 10] = [
        (0x8e, 0x8e, 0x93),
        (0x5e, 0x5c, 0xe6),
        (0xff, 0x9f, 0x0a),
        (0xff, 0x45, 0x3a),
        (0x30, 0xd1, 0x58),
        (0x64, 0xd2, 0xff),
        (0xff, 0x37, 0x5f),
        (0x0a, 0x84, 0xff),
        (0x8e, 0x8e, 0x93),
        (0x63, 0x63, 0x66),
    ];
    let (r, g, b) = C[n % C.len()];
    let top = Color32::from_rgb(
        r.saturating_add(28),
        g.saturating_add(28),
        b.saturating_add(28),
    );
    let bottom = Color32::from_rgb(
        r.saturating_sub(18),
        g.saturating_sub(18),
        b.saturating_sub(18),
    );
    (top, bottom)
}
