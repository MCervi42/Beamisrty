// SPDX-License-Identifier: GPL-3.0-or-later
//! The boot screen: a laser engraves the logo line by line, sparks fly,
//! then the name and version fade in. Click or press any key to skip.

use std::time::Instant;

use egui::{pos2, vec2, Align2, Color32, FontId, Pos2, Rect, Stroke};

use crate::i18n::tr;
use crate::theme;

/// Engraving the logo.
const REVEAL: f32 = 1.25;
/// Total time before fading out.
const HOLD: f32 = 2.6;
const FADE: f32 = 0.45;
/// Back-and-forth sweeps of the beam while engraving.
const SWEEPS: f32 = 14.0;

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

/// Triangle wave 0→1→0 with period 1.
fn tri(x: f32) -> f32 {
    let f = x.rem_euclid(1.0);
    if f < 0.5 {
        f * 2.0
    } else {
        2.0 - f * 2.0
    }
}

/// Cheap repeatable noise in 0..1.
fn hash(n: u32) -> f32 {
    let mut x = n.wrapping_mul(0x9E37_79B9) ^ 0x85EB_CA6B;
    x ^= x >> 15;
    x = x.wrapping_mul(0x2C1B_3C6D);
    x ^= x >> 12;
    (x & 0xFFFF) as f32 / 65535.0
}

/// Where the beam is at time `t`, as a fraction of the logo (x, y).
fn beam(t: f32) -> (f32, f32) {
    let p = (t / REVEAL).clamp(0.0, 1.0);
    (tri(p * SWEEPS * 0.5), p)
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
        egui::Id::unique("openlaser-splash"),
    );
    let p = ctx.layer_painter(layer);
    // Swallow clicks so they don't reach the app below.
    egui::Area::new(egui::Id::unique("openlaser-splash-block"))
        .order(egui::Order::Foreground)
        .fixed_pos(screen.min)
        .show(ctx, |ui| {
            ui.allocate_rect(screen, egui::Sense::click_and_drag());
        });

    let accent = theme::accent();
    // Always dark: the beam needs a dark room to glow.
    let top = Color32::from_rgb(0x0b, 0x0d, 0x12);
    let bottom = Color32::from_rgb(0x15, 0x11, 0x0e);
    theme::gradient_v(&p, screen, a(top, 1.0), a(bottom, 1.0));

    // A faint bed grid that fades towards the edges.
    let c = screen.center();
    let step = 28.0;
    let reach = screen.width().max(screen.height()) * 0.55;
    let grid = |d: f32| {
        let k = (1.0 - d / reach).clamp(0.0, 1.0);
        a(Color32::from_rgb(0x2a, 0x2f, 0x38), 0.55 * k * k)
    };
    let mut x = c.x - (c.x - screen.left()).div_euclid(step) * step;
    while x <= screen.right() {
        p.line_segment(
            [pos2(x, screen.top()), pos2(x, screen.bottom())],
            Stroke::new(1.0, grid((x - c.x).abs())),
        );
        x += step;
    }
    let mut y = c.y - (c.y - screen.top()).div_euclid(step) * step;
    while y <= screen.bottom() {
        p.line_segment(
            [pos2(screen.left(), y), pos2(screen.right(), y)],
            Stroke::new(1.0, grid((y - c.y).abs())),
        );
        y += step;
    }
    // Warm light under the logo.
    theme::glow(&p, c - vec2(0.0, 40.0), 360.0, a(accent, 0.10));

    // ---- the logo, engraved line by line ----
    let size = (screen.height() * 0.26).clamp(120.0, 200.0);
    let logo = Rect::from_center_size(c - vec2(0.0, size * 0.32), vec2(size, size));
    let tex = theme::logo(ctx);
    let (bx, by) = beam(t);
    let row_h = 1.0 / (SWEEPS * 0.5) / 2.0;
    let engraving = t < REVEAL;
    // Rows done.
    let done = if engraving { by } else { 1.0 };
    if done > 0.0 {
        let r = Rect::from_min_max(
            logo.min,
            pos2(logo.right(), logo.top() + logo.height() * done),
        );
        p.image(
            tex.id(),
            r,
            Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, done)),
            a(Color32::WHITE, 1.0),
        );
    }
    if engraving {
        // The row being burned, up to the beam.
        let going_right = ((t / REVEAL) * SWEEPS * 0.5).rem_euclid(1.0) < 0.5;
        let (x0, x1) = if going_right { (0.0, bx) } else { (bx, 1.0) };
        let y1 = (by + row_h).min(1.0);
        let r = Rect::from_min_max(
            pos2(
                logo.left() + logo.width() * x0,
                logo.top() + logo.height() * by,
            ),
            pos2(
                logo.left() + logo.width() * x1,
                logo.top() + logo.height() * y1,
            ),
        );
        p.image(
            tex.id(),
            r,
            Rect::from_min_max(pos2(x0, by), pos2(x1, y1)),
            a(Color32::WHITE, 1.0),
        );
        // The burn line glows hot just behind the beam.
        let line_y = logo.top() + logo.height() * by;
        theme::gradient_h(
            &p,
            Rect::from_min_max(
                pos2(logo.left(), line_y - 1.0),
                pos2(logo.right(), line_y + 1.0),
            ),
            a(accent, if going_right { 0.0 } else { 0.8 }),
            a(accent, if going_right { 0.8 } else { 0.0 }),
        );
        let head = pos2(logo.left() + logo.width() * bx, line_y);
        // The beam from above, the glow, and a white-hot centre.
        theme::gradient_v(
            &p,
            Rect::from_min_max(
                pos2(head.x - 0.75, screen.top()),
                pos2(head.x + 0.75, head.y),
            ),
            a(accent, 0.0),
            a(accent, 0.55),
        );
        theme::glow(&p, head, 46.0, a(accent, 0.55));
        theme::glow(&p, head, 14.0, a(Color32::from_rgb(255, 230, 200), 0.95));
        p.circle_filled(head, 2.2, a(Color32::WHITE, 1.0));
        sparks(&p, t, logo, alpha, accent);
    } else {
        // A pulse of light when the engraving finishes.
        let k = 1.0 - ((t - REVEAL) / 0.6).clamp(0.0, 1.0);
        if k > 0.0 {
            theme::glow(&p, logo.center(), size * 1.1, a(accent, 0.35 * k));
            sparks(&p, t, logo, alpha * k, accent);
        }
    }
    // Corner marks around the logo, like a frame on the bed.
    let frame = logo.expand(18.0);
    let mark = 14.0;
    let fs = Stroke::new(1.5, a(accent, 0.7 * smooth(t / 0.4)));
    for (corner, dx, dy) in [
        (frame.left_top(), 1.0, 1.0),
        (frame.right_top(), -1.0, 1.0),
        (frame.left_bottom(), 1.0, -1.0),
        (frame.right_bottom(), -1.0, -1.0),
    ] {
        p.line_segment([corner, corner + vec2(mark * dx, 0.0)], fs);
        p.line_segment([corner, corner + vec2(0.0, mark * dy)], fs);
    }

    // ---- name, version, loading ----
    let k = smooth((t - REVEAL + 0.1) / 0.5);
    let rise = (1.0 - k) * 10.0;
    let name_y = frame.bottom() + 30.0 + rise;
    let mut job = egui::text::LayoutJob::default();
    let font = FontId::proportional(40.0);
    job.append(
        "Open",
        0.0,
        egui::TextFormat {
            font_id: font.clone(),
            color: a(Color32::from_rgb(0xf2, 0xf3, 0xf5), k),
            ..Default::default()
        },
    );
    job.append(
        "Laser",
        0.0,
        egui::TextFormat {
            font_id: font,
            color: a(accent, k),
            ..Default::default()
        },
    );
    let galley = ctx.fonts_mut(|f| f.layout_job(job));
    let at = pos2(c.x - galley.size().x / 2.0, name_y);
    if theme::glow_on() {
        theme::glow(
            &p,
            pos2(c.x, name_y + galley.size().y / 2.0),
            galley.size().x * 0.6,
            a(accent, 0.10 * k),
        );
    }
    p.galley(at, galley.clone(), Color32::WHITE);
    let muted = Color32::from_rgb(0x8e, 0x95, 0xa1);
    let k2 = smooth((t - REVEAL - 0.15) / 0.5);
    p.text(
        pos2(c.x, at.y + galley.size().y + 6.0),
        Align2::CENTER_TOP,
        tr("Laser design and control for Klipper machines · GRBL too"),
        FontId::proportional(14.0),
        a(muted, k2),
    );

    // Loading bar with what's happening.
    let bar_w = 220.0;
    let bar = Rect::from_center_size(pos2(c.x, at.y + galley.size().y + 52.0), vec2(bar_w, 3.0));
    let prog = smooth(t / HOLD);
    p.rect_filled(bar, 1.5, a(Color32::from_rgb(0x2a, 0x2e, 0x36), k2));
    let fill = Rect::from_min_size(bar.min, vec2(bar_w * prog, bar.height()));
    theme::gradient_h(&p, fill, a(accent, 0.3 * k2), a(accent, k2));
    theme::glow(
        &p,
        pos2(fill.right(), fill.center().y),
        10.0,
        a(accent, 0.6 * k2),
    );
    let steps = [
        tr("Warming up the laser"),
        tr("Loading fonts"),
        tr("Reading materials"),
        tr("Looking for the machine"),
        tr("Ready"),
    ];
    let i = ((prog * steps.len() as f32) as usize).min(steps.len() - 1);
    p.text(
        pos2(c.x, bar.bottom() + 10.0),
        Align2::CENTER_TOP,
        steps[i],
        FontId::proportional(11.5),
        a(muted, k2 * 0.9),
    );

    // Footer.
    p.text(
        pos2(c.x, screen.bottom() - 24.0),
        Align2::CENTER_BOTTOM,
        format!(
            "v{}  ·  GPL-3.0  ·  {}",
            crate::update::current_version(),
            tr("click to skip")
        ),
        FontId::proportional(11.0),
        a(muted, 0.6 * smooth(t / 0.6)),
    );
    if splash.frozen.is_none() {
        ctx.request_repaint();
    }
    true
}

/// Sparks thrown off where the beam hits.
fn sparks(p: &egui::Painter, t: f32, logo: Rect, alpha: f32, accent: Color32) {
    const RATE: f32 = 90.0; // per second
    const LIFE: f32 = 0.55;
    let first = ((t - LIFE) * RATE).max(0.0) as u32;
    let last = (t.min(REVEAL) * RATE) as u32;
    let hot = Color32::from_rgb(255, 220, 160);
    for n in first..=last {
        let born = n as f32 / RATE;
        let age = t - born;
        if !(0.0..LIFE).contains(&age) {
            continue;
        }
        let (bx, by) = beam(born);
        let origin = pos2(
            logo.left() + logo.width() * bx,
            logo.top() + logo.height() * by,
        );
        let ang = -std::f32::consts::FRAC_PI_2 + (hash(n) - 0.5) * 2.6;
        let speed = 90.0 + hash(n ^ 0xabc) * 230.0;
        let v = vec2(ang.cos(), ang.sin()) * speed;
        let g = 520.0;
        let pos: Pos2 = origin + v * age + vec2(0.0, 0.5 * g * age * age);
        let life = 1.0 - age / LIFE;
        let c = lerp(accent, hot, life).gamma_multiply(alpha * life);
        let tail = pos - (v + vec2(0.0, g * age)) * 0.018;
        p.line_segment([tail, pos], Stroke::new(1.3, c));
    }
}

fn lerp(a: Color32, b: Color32, k: f32) -> Color32 {
    let m = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * k) as u8;
    Color32::from_rgb(m(a.r(), b.r()), m(a.g(), b.g()), m(a.b(), b.b()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn beam_covers_the_logo() {
        assert_eq!(beam(0.0), (0.0, 0.0));
        let (_, y) = beam(REVEAL);
        assert!((y - 1.0).abs() < 1e-6);
        for i in 0..200 {
            let (x, y) = beam(i as f32 * 0.01);
            assert!((0.0..=1.0).contains(&x) && (0.0..=1.0).contains(&y));
        }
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
