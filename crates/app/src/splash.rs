// SPDX-License-Identifier: AGPL-3.0-or-later
//! The boot screen, kept quiet: a thin beam drops onto a dark bed, traces
//! the logo's arc, switches off with one soft pulse, and the name settles
//! in. Click or press any key to skip.

use std::f32::consts::PI;
use std::time::Instant;

use egui::{pos2, vec2, Align2, Color32, FontId, Pos2, Rect, Stroke};

use crate::i18n::tr;
use crate::theme;

/// The beam comes down.
const DROP: f32 = 0.45;
/// It traces the arc.
const TRACE: f32 = 0.85;
/// The name appears.
const NAME: f32 = DROP + TRACE - 0.15;
/// Total time before fading out.
const HOLD: f32 = 2.5;
const FADE: f32 = 0.4;
/// The arc: from this angle to its mirror (radians, 0 = right, up is -).
const ARC_FROM: f32 = PI * 1.18;
const ARC_TO: f32 = PI * 1.82;

#[derive(Debug, Clone)]
pub struct Splash {
    start: Instant,
    /// Skipped at this time (starts the fade early).
    skipped: Option<f32>,
    /// Fixed time, for screenshots.
    frozen: Option<f32>,
}

impl Splash {
    pub fn new() -> Self {
        Self {
            start: Instant::now(),
            skipped: None,
            frozen: None,
        }
    }

    /// A still frame at `t` seconds, for screenshots.
    #[cfg(test)]
    pub fn frozen(t: f32) -> Self {
        Self {
            start: Instant::now(),
            skipped: None,
            frozen: Some(t),
        }
    }

    fn time(&self) -> f32 {
        self.frozen
            .unwrap_or_else(|| self.start.elapsed().as_secs_f32())
    }

    /// How far it has faded out: 0 = fully shown, 1 = gone.
    fn fade(&self, t: f32) -> f32 {
        let from = self.skipped.unwrap_or(HOLD).min(HOLD);
        ((t - from) / FADE).clamp(0.0, 1.0)
    }
}

fn smooth(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

/// Fast start, gentle landing.
fn ease_out(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    1.0 - (1.0 - x).powi(3)
}

/// How much of the arc is traced at `t`, 0..1.
fn traced(t: f32) -> f32 {
    smooth((t - DROP) / TRACE)
}

/// The point on the arc at fraction `k`.
fn arc_point(center: Pos2, r: f32, k: f32) -> Pos2 {
    let a = ARC_FROM + (ARC_TO - ARC_FROM) * k;
    center + vec2(a.cos(), a.sin()) * r
}

/// Draws the boot screen over everything. Returns false once it's done.
pub fn show(splash: &mut Splash, ctx: &egui::Context) -> bool {
    let t = splash.time();
    if splash.frozen.is_none() {
        let skip = ctx.input(|i| {
            i.pointer.any_pressed()
                || i.events
                    .iter()
                    .any(|e| matches!(e, egui::Event::Key { pressed: true, .. }))
        });
        if skip && splash.skipped.is_none() {
            splash.skipped = Some(t);
        }
    }
    let fade = splash.fade(t);
    if fade >= 1.0 {
        return false;
    }
    let alpha = 1.0 - smooth(fade);
    let a = |c: Color32, k: f32| c.gamma_multiply((alpha * k).clamp(0.0, 1.0));

    let screen = ctx.content_rect();
    let layer = egui::LayerId::new(
        egui::Order::Foreground,
        egui::Id::unique("beamistry-splash"),
    );
    let p = ctx.layer_painter(layer);
    // Swallow clicks so they don't reach the app below.
    egui::Area::new(egui::Id::unique("beamistry-splash-block"))
        .order(egui::Order::Foreground)
        .fixed_pos(screen.min)
        .show(ctx, |ui| {
            ui.allocate_rect(screen, egui::Sense::click_and_drag());
        });

    let accent = theme::accent();
    let hot = Color32::from_rgb(255, 236, 214);
    let ink = Color32::from_rgb(0xf3, 0xf4, 0xf6);
    let muted = Color32::from_rgb(0x7d, 0x84, 0x90);
    // Always dark: the beam needs a dark room.
    p.rect_filled(screen, 0.0, a(Color32::from_rgb(0x0a, 0x0b, 0x0e), 1.0));

    let c = screen.center();
    let size = (screen.height() * 0.2).clamp(96.0, 150.0);
    // The spot the beam lands on, and the arc around it.
    let spot = c + vec2(0.0, -size * 0.1);
    let r = size * 0.62;
    let k = traced(t);
    let tracing = t >= DROP && k < 1.0;
    let drop = ease_out(t / DROP);
    // A very soft light pool: the only "effect" on the screen.
    theme::glow(&p, spot, size * 1.7, a(accent, 0.04 + 0.03 * k));

    // ---- the arc, drawn by the beam ----
    if k > 0.0 {
        let n = 64;
        let pts: Vec<Pos2> = (0..=n)
            .map(|i| arc_point(spot, r, k * i as f32 / n as f32))
            .collect();
        p.add(egui::Shape::line(pts, Stroke::new(2.5, a(accent, 1.0))));
    }
    // Where the beam is: dropping onto the left end, then along the arc.
    let head = if t < DROP {
        let end = arc_point(spot, r, 0.0);
        pos2(end.x, screen.top() + (end.y - screen.top()) * drop)
    } else {
        arc_point(spot, r, k)
    };
    // The beam: a hairline from above, on while it moves.
    let beam_on = if tracing {
        1.0
    } else if t < DROP {
        drop
    } else {
        1.0 - smooth((t - DROP - TRACE) / 0.25)
    };
    if beam_on > 0.0 {
        theme::gradient_v(
            &p,
            Rect::from_min_max(pos2(head.x - 0.5, screen.top()), pos2(head.x + 0.5, head.y)),
            a(accent, 0.0),
            a(accent, 0.7 * beam_on),
        );
        theme::glow(&p, head, 16.0, a(accent, 0.45 * beam_on));
        p.circle_filled(head, 1.8, a(hot, beam_on));
    }

    // ---- the centre spot: lights once the arc is done ----
    let lit = smooth((t - DROP - TRACE + 0.1) / 0.35);
    if lit > 0.0 {
        // One soft pulse, then steady.
        let pulse = (1.0 - ((t - DROP - TRACE) / 0.7).clamp(0.0, 1.0)) * lit;
        theme::glow(
            &p,
            spot,
            size * 0.55 * (1.0 + pulse),
            a(accent, 0.22 * lit + 0.2 * pulse),
        );
        p.circle_filled(spot, size * 0.075, a(hot, lit));
        // The beam's mark above the spot, short and fine.
        let mark = Rect::from_min_max(
            pos2(spot.x - 1.0, spot.y - r * 1.15),
            pos2(spot.x + 1.0, spot.y - size * 0.11),
        );
        theme::gradient_v(&p, mark, a(accent, 0.0), a(accent, 0.9 * lit));
    }

    // ---- name ----
    let kn = smooth((t - NAME) / 0.55);
    if kn > 0.0 {
        // The letters close in a little as they appear.
        let spacing = 3.0 + (1.0 - kn) * 6.0;
        let job = theme::wordmark_in(30.0, a(accent, kn), a(ink, kn), spacing);
        let galley = ctx.fonts_mut(|f| f.layout_job(job));
        let name_y = spot.y + size * 0.45 + (1.0 - kn) * 6.0;
        let at = pos2(c.x - galley.size().x / 2.0, name_y);
        p.galley(at, galley.clone(), Color32::WHITE);
        let kt = smooth((t - NAME - 0.2) / 0.5);
        p.text(
            pos2(c.x, at.y + galley.size().y + 8.0),
            Align2::CENTER_TOP,
            tr("Laser design and control for Klipper machines · GRBL too"),
            FontId::proportional(13.0),
            a(muted, kt),
        );
        // A hairline that fills while it starts.
        let bar = Rect::from_center_size(pos2(c.x, at.y + galley.size().y + 46.0), vec2(96.0, 1.0));
        p.rect_filled(bar, 0.0, a(Color32::from_rgb(0x26, 0x29, 0x30), kt));
        let fill = Rect::from_min_size(bar.min, vec2(bar.width() * smooth(t / HOLD), 1.0));
        p.rect_filled(fill, 0.0, a(accent, kt));
    }

    // Footer.
    p.text(
        pos2(c.x, screen.bottom() - 22.0),
        Align2::CENTER_BOTTOM,
        format!(
            "v{}  ·  {}",
            crate::update::current_version(),
            tr("click to skip")
        ),
        FontId::proportional(11.0),
        a(muted, 0.5 * smooth(t / 0.6)),
    );
    if splash.frozen.is_none() {
        ctx.request_repaint();
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_arc_is_traced_once() {
        assert_eq!(traced(0.0), 0.0);
        assert_eq!(traced(DROP), 0.0);
        assert!((traced(DROP + TRACE) - 1.0).abs() < 1e-6);
        let c = pos2(0.0, 0.0);
        // Symmetric, above the spot.
        let (l, rr) = (arc_point(c, 10.0, 0.0), arc_point(c, 10.0, 1.0));
        assert!((l.x + rr.x).abs() < 1e-4 && (l.y - rr.y).abs() < 1e-4);
        assert!(arc_point(c, 10.0, 0.5).y < l.y, "the arc bows upwards");
    }

    #[test]
    fn skipping_fades_out() {
        let mut s = Splash::frozen(0.3);
        assert_eq!(s.fade(0.3), 0.0);
        s.skipped = Some(0.3);
        assert!(s.fade(0.3 + FADE) >= 1.0);
        assert!(Splash::frozen(0.0).fade(HOLD + FADE) >= 1.0);
    }
}
