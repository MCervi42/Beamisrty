// SPDX-License-Identifier: AGPL-3.0-or-later
//! Exporting G-code: a summary of the job, a peek at the code, and where
//! it goes: a file, the printer's file list (Klipper), or the clipboard.

use std::sync::mpsc::{channel, Receiver};

use beamistry_core::{Connection, Firmware};
use egui::RichText;

use crate::app::App;
use crate::i18n::{tf, tr};
use crate::theme;

pub struct ExportDialog {
    pub name: String,
    gcode: String,
    lines: usize,
    est_s: f64,
    upload: Option<Receiver<Result<(), String>>>,
    uploaded: Option<Result<String, String>>,
}

impl ExportDialog {
    pub fn new(app: &mut App) -> Option<Self> {
        if app.doc.output_bounds().is_none() {
            app.error(tr(
                "Nothing to export: the design is empty or every layer is off.",
            ));
            return None;
        }
        let gcode = app.gcode();
        let est_s = app.fresh_planned().stats.est_seconds;
        Some(Self {
            name: app.job_name(),
            lines: gcode.lines().count(),
            gcode,
            est_s,
            upload: None,
            uploaded: None,
        })
    }
}

fn printer_url(app: &App) -> Option<String> {
    match &app.settings.profile().connection {
        Connection::Moonraker { url } if !url.trim().is_empty() => Some(url.clone()),
        _ => None,
    }
}

pub fn window(app: &mut App, ctx: &egui::Context) {
    let Some(mut d) = app.export.take() else {
        return;
    };
    if let Some(rx) = &d.upload {
        if let Ok(r) = rx.try_recv() {
            d.uploaded = Some(r.map(|_| format!("{}.gcode", d.name)));
            d.upload = None;
        }
    }
    let prof = app.settings.profile().clone();
    let printer = printer_url(app);
    let mut open = true;
    let mut action = None;
    crate::theme::dialog(ctx, tr("Export G-code"))
        .open(&mut open)
        .collapsible(false)
        .resizable(false)
        .pivot(egui::Align2::CENTER_CENTER)
        .default_pos(ctx.content_rect().center())
        .show(ctx, |ui| crate::theme::fit_body(ui, |ui| {
            ui.set_width(crate::theme::fit_width(ui.ctx(), 520.0));
            egui::Grid::new("export-sum").num_columns(2).spacing(egui::vec2(14.0, 6.0)).show(ui, |ui| {
                ui.label(RichText::new(tr("Machine")).color(theme::muted()));
                ui.label(format!(
                    "{} · {}",
                    prof.name,
                    match prof.firmware {
                        Firmware::Klipper => "Klipper",
                        Firmware::Grbl => "GRBL",
                    }
                ));
                ui.end_row();
                ui.label(RichText::new(tr("Estimated time")).color(theme::muted()));
                ui.label(crate::history::duration(d.est_s));
                ui.end_row();
                ui.label(RichText::new(tr("Size")).color(theme::muted()));
                ui.label(tf("{} lines · {} KB", &[&d.lines, &format!("{:.0}", d.gcode.len() as f64 / 1024.0)]));
                ui.end_row();
                let l = ui.label(RichText::new(tr("File name")).color(theme::muted()));
                ui.horizontal(|ui| {
                    ui.add(egui::TextEdit::singleline(&mut d.name).desired_width(260.0)).labelled_by(l.id);
                    ui.label(".gcode");
                });
                ui.end_row();
            });
            if prof.firmware == Firmware::Klipper {
                ui.label(RichText::new(tr("Made for Klipper with openlaser.cfg installed: it starts with OPENLASER_START and ends with OPENLASER_END, which handle the laser tool, focus and air.")).small().color(theme::muted()));
            } else {
                ui.label(RichText::new(tr("Made for GRBL in laser mode ($32=1): M4 dynamic power, S0–S$30.")).small().color(theme::muted()));
            }
            ui.add_space(6.0);
            egui::CollapsingHeader::new(tr("Show the G-code")).id_salt("export-peek").show(ui, |ui| {
                egui::ScrollArea::vertical().max_height(220.0).show(ui, |ui| {
                    let head: String = d.gcode.lines().take(400).collect::<Vec<_>>().join("\n");
                    ui.add(egui::Label::new(RichText::new(head).monospace().size(11.0)).selectable(true));
                    if d.lines > 400 {
                        ui.label(RichText::new(tf("… and {} more lines", &[&(d.lines - 400)])).color(theme::muted()));
                    }
                });
            });
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                if ui.add(theme::primary_button(tr("Save to this computer…"))).clicked() {
                    action = Some("save");
                }
                if printer.is_some() {
                    let busy = d.upload.is_some();
                    if ui
                        .add_enabled(!busy, egui::Button::new(if busy { tr("Sending…") } else { tr("Send to printer (don't start)") }))
                        .on_hover_text(tr("Puts the file in the printer's G-code files (Mainsail/Fluidd), to start from there later"))
                        .clicked()
                    {
                        action = Some("upload");
                    }
                }
                if ui.button(tr("Copy")).on_hover_text(tr("Copy all the G-code")).clicked() {
                    action = Some("copy");
                }
                if ui.button(tr("Refresh")).on_hover_text(tr("Make it again from the design as it is now")).clicked() {
                    action = Some("refresh");
                }
            });
            match &d.uploaded {
                Some(Ok(n)) => {
                    ui.label(RichText::new(tf("Sent: {} is in the printer's files.", &[n])).color(theme::ok()));
                }
                Some(Err(e)) => {
                    ui.label(RichText::new(format!("{}: {e}", tr("Couldn't send"))).color(theme::danger()));
                }
                None => {}
            }
        }));
    let file = |n: &str| {
        let n: String = n
            .chars()
            .map(|c| {
                if c.is_alphanumeric() || "-_. ".contains(c) {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        if n.trim().is_empty() {
            "openlaser_job".to_string()
        } else {
            n.trim().to_string()
        }
    };
    match action {
        Some("save") => {
            if let Some(path) = rfd::FileDialog::new()
                .add_filter("G-code", &["gcode", "nc", "gc"])
                .set_file_name(format!("{}.gcode", file(&d.name)))
                .save_file()
            {
                match std::fs::write(&path, &d.gcode) {
                    Ok(()) => app.info(tr("G-code exported")),
                    Err(e) => app.error(tf("Could not write the file: {}", &[&e])),
                }
            }
        }
        Some("upload") => {
            if let Some(url) = printer {
                let (tx, rx) = channel();
                let (name, g) = (format!("{}.gcode", file(&d.name)), d.gcode.clone());
                std::thread::spawn(move || {
                    let _ = tx.send(
                        beamistry_drivers::moonraker::upload_gcode(&url, &name, &g)
                            .map_err(|e| e.to_string()),
                    );
                });
                d.upload = Some(rx);
                d.uploaded = None;
            }
        }
        Some("copy") => {
            ctx.copy_text(d.gcode.clone());
            app.info(tr("G-code copied."));
        }
        Some("refresh") => {
            if let Some(n) = ExportDialog::new(app) {
                d = ExportDialog { name: d.name, ..n };
            }
        }
        _ => {}
    }
    if d.upload.is_some() {
        ctx.request_repaint_after(std::time::Duration::from_millis(200));
    }
    if open {
        app.export = Some(d);
    }
}
