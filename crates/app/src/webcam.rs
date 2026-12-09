// SPDX-License-Identifier: AGPL-3.0-or-later
//! The printer's camera, shown on the Device page and while a job runs.
//! Pictures are fetched a few times a second in the background, and only
//! while the camera is on screen.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;
use std::time::Duration;

use beamistry_core::Connection;
use egui::{vec2, Color32, RichText, Ui};

use crate::app::App;
use crate::i18n::tr;
use crate::theme;

enum Msg {
    Frame(egui::ColorImage),
    Error(String),
    Found(String),
}

#[derive(Default)]
pub struct Camera {
    /// The address the running fetcher was started for.
    key: Option<String>,
    rx: Option<Receiver<Msg>>,
    stop: Arc<AtomicBool>,
    /// When the picture was last on screen (ms since start).
    wanted: Arc<AtomicU64>,
    texture: Option<egui::TextureHandle>,
    error: Option<String>,
    source: Option<String>,
    started: Option<std::time::Instant>,
}

impl Drop for Camera {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

fn ms(start: std::time::Instant) -> u64 {
    start.elapsed().as_millis() as u64
}

impl Camera {
    fn start(&mut self, printer: Option<String>, manual: Option<String>) {
        self.stop.store(true, Ordering::Relaxed);
        let stop = Arc::new(AtomicBool::new(false));
        let wanted = Arc::new(AtomicU64::new(0));
        let t0 = std::time::Instant::now();
        let (tx, rx) = channel();
        let (s2, w2) = (stop.clone(), wanted.clone());
        std::thread::spawn(move || {
            let url = match manual {
                Some(u) => u,
                None => match printer
                    .as_deref()
                    .map(beamistry_drivers::moonraker::webcams)
                {
                    Some(Ok(list)) => match list.into_iter().next() {
                        Some(c) => c.snapshot_url,
                        None => {
                            let _ = tx.send(Msg::Error(tr("The printer has no camera set up (Mainsail/Fluidd › Settings › Webcams).").into()));
                            return;
                        }
                    },
                    Some(Err(e)) => {
                        let _ = tx.send(Msg::Error(format!(
                            "{}: {e}",
                            tr("Couldn't ask the printer for its cameras")
                        )));
                        return;
                    }
                    None => return,
                },
            };
            let _ = tx.send(Msg::Found(url.clone()));
            while !s2.load(Ordering::Relaxed) {
                if ms(t0).saturating_sub(w2.load(Ordering::Relaxed)) > 2000 {
                    std::thread::sleep(Duration::from_millis(250));
                    continue;
                }
                match beamistry_drivers::moonraker::snapshot(&url)
                    .map_err(|e| e.to_string())
                    .and_then(|b| image::load_from_memory(&b).map_err(|e| e.to_string()))
                {
                    Ok(img) => {
                        let img = img.thumbnail(1280, 960).into_rgba8();
                        let (w, h) = img.dimensions();
                        let ci = egui::ColorImage::from_rgba_unmultiplied(
                            [w as usize, h as usize],
                            img.as_raw(),
                        );
                        if tx.send(Msg::Frame(ci)).is_err() {
                            return;
                        }
                    }
                    Err(e) => {
                        if tx.send(Msg::Error(e)).is_err() {
                            return;
                        }
                        std::thread::sleep(Duration::from_secs(2));
                    }
                }
                std::thread::sleep(Duration::from_millis(200));
            }
        });
        self.stop = stop;
        self.wanted = wanted;
        self.rx = Some(rx);
        self.started = Some(t0);
        self.error = None;
        self.texture = None;
        self.source = None;
    }
}

/// Where to get pictures: a camera address set by hand, or the printer's.
fn sources(app: &App) -> (Option<String>, Option<String>) {
    let p = app.settings.profile();
    let manual = (!p.camera_url.trim().is_empty()).then(|| p.camera_url.trim().to_string());
    let printer = match &p.connection {
        Connection::Moonraker { url } if !url.trim().is_empty() => Some(url.clone()),
        _ => None,
    };
    (printer, manual)
}

/// Whether there's any camera to show for this machine.
pub fn available(app: &App) -> bool {
    let (p, m) = sources(app);
    p.is_some() || m.is_some()
}

/// The camera picture, `width` wide. Starts fetching when first shown.
pub fn show(app: &mut App, ui: &mut Ui, width: f32) {
    let (printer, manual) = sources(app);
    let key = format!("{printer:?}|{manual:?}");
    let cam = &mut app.camera;
    if cam.key.as_deref() != Some(&key) {
        cam.key = Some(key);
        cam.start(printer, manual);
    }
    if let Some(t0) = cam.started {
        cam.wanted.store(ms(t0), Ordering::Relaxed);
    }
    if let Some(rx) = &cam.rx {
        for m in rx.try_iter() {
            match m {
                Msg::Frame(ci) => {
                    cam.error = None;
                    match &mut cam.texture {
                        Some(t) => t.set(ci, egui::TextureOptions::LINEAR),
                        None => {
                            cam.texture = Some(ui.ctx().load_texture(
                                "camera",
                                ci,
                                egui::TextureOptions::LINEAR,
                            ))
                        }
                    }
                }
                Msg::Error(e) => cam.error = Some(e),
                Msg::Found(u) => cam.source = Some(u),
            }
        }
    }
    ui.ctx().request_repaint_after(Duration::from_millis(150));
    let h = width * 0.75;
    match &cam.texture {
        Some(t) => {
            let size = t.resolution_vec2();
            let s = (width / size.x).min(h / size.y);
            let r = ui
                .add(egui::Image::new((t.id(), size * s)).corner_radius(theme::radius()))
                .rect;
            // A pulsing LIVE tag.
            let p = ui.painter();
            let k = if theme::animations_on() {
                0.5 + 0.5 * (ui.input(|i| i.time) as f32 * 3.0).sin()
            } else {
                1.0
            };
            let tag = egui::Rect::from_min_size(r.left_top() + vec2(8.0, 8.0), vec2(48.0, 18.0));
            p.rect_filled(tag, 9.0, Color32::from_black_alpha(150));
            p.circle_filled(
                tag.left_center() + vec2(10.0, 0.0),
                3.5,
                theme::danger().gamma_multiply(0.4 + 0.6 * k),
            );
            p.text(
                tag.left_center() + vec2(18.0, 0.0),
                egui::Align2::LEFT_CENTER,
                "LIVE",
                egui::FontId::proportional(10.5),
                Color32::WHITE,
            );
        }
        None => {
            let (r, _) = ui.allocate_exact_size(vec2(width, h.min(180.0)), egui::Sense::hover());
            ui.painter().rect_filled(r, theme::radius(), theme::bg());
            let msg = cam
                .error
                .clone()
                .unwrap_or_else(|| tr("Connecting to the camera…").into());
            ui.painter().text(
                r.center(),
                egui::Align2::CENTER_CENTER,
                msg,
                egui::FontId::proportional(12.0),
                if cam.error.is_some() {
                    theme::warn()
                } else {
                    theme::muted()
                },
            );
        }
    }
    if let Some(src) = &cam.source {
        ui.label(RichText::new(src).small().color(theme::muted()));
    }
}
