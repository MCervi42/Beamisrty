// SPDX-License-Identifier: AGPL-3.0-or-later
//! Restoring Klipper config files from the backups Beamistry makes before
//! every change (install, mode switch).

use std::sync::mpsc::{channel, Receiver};

use beamistry_drivers::setup::{BackupSet, KlipperState, Setup};
use egui::{RichText, Ui};

use crate::app::App;
use crate::i18n::{tf, tr};
use crate::theme;

enum Job {
    List(Result<Vec<BackupSet>, String>),
    Restored(Result<KlipperState, String>),
}

#[derive(Default)]
pub struct Backups {
    sets: Option<Vec<BackupSet>>,
    task: Option<Receiver<Job>>,
    confirm: Option<usize>,
    result: Option<Result<KlipperState, String>>,
    error: Option<String>,
}

fn when(stamp: u64) -> String {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let ago = now.saturating_sub(stamp);
    match ago {
        0..=89 => tr("just now").to_string(),
        90..=5399 => tf("{} min ago", &[&(ago / 60)]),
        5400..=172_799 => tf("{} h ago", &[&(ago / 3600)]),
        _ => tf("{} days ago", &[&(ago / 86_400)]),
    }
}

/// A collapsible list of backups with Restore buttons.
pub fn panel(app: &mut App, ui: &mut Ui, url: &str) {
    if url.is_empty() {
        return;
    }
    let b = &mut app.backups;
    if let Some(rx) = &b.task {
        if let Ok(job) = rx.try_recv() {
            b.task = None;
            match job {
                Job::List(Ok(sets)) => b.sets = Some(sets),
                Job::List(Err(e)) => b.error = Some(e),
                Job::Restored(r) => {
                    b.result = Some(r);
                    b.sets = None;
                }
            }
        } else {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(200));
        }
    }
    egui::CollapsingHeader::new(RichText::new(tr("Config backups")).strong())
        .default_open(true)
        .show(ui, |ui| {
            ui.label(
                RichText::new(tr(
                    "Beamistry copies every config file before changing it. Restoring puts all files \
                     of that moment back and restarts Klipper.",
                ))
                .color(theme::muted())
                .size(12.0),
            );
            if b.task.is_some() {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(tr("Working…"));
                });
                return;
            }
            if let Some(r) = &b.result {
                match r {
                    Ok(s) if s.ready => {
                        ui.label(RichText::new(tr("Restored. Klipper is ready.")).color(theme::ok()));
                    }
                    Ok(s) => {
                        ui.label(
                            RichText::new(tf("Restored, but Klipper is {}: {}", &[&s.state, &s.message]))
                                .color(theme::warn()),
                        );
                    }
                    Err(e) => {
                        ui.label(RichText::new(e).color(theme::danger()));
                    }
                }
            }
            if let Some(e) = &b.error {
                ui.label(RichText::new(e).color(theme::danger()));
            }
            let Some(sets) = b.sets.clone() else {
                if ui.button(tr("Show backups")).clicked() {
                    let (tx, rx) = channel();
                    let url = url.to_string();
                    std::thread::spawn(move || {
                        let r = Setup::new(&url)
                            .and_then(|s| s.backup_sets())
                            .map_err(|e| e.to_string());
                        let _ = tx.send(Job::List(r));
                    });
                    b.task = Some(rx);
                    b.error = None;
                }
                return;
            };
            if sets.is_empty() {
                ui.label(tr("No Beamistry backups on this printer."));
            } else {
                ui.label(
                    RichText::new(tr(
                        "Newest first. The oldest one is your config from before Beamistry changed anything.",
                    ))
                    .color(theme::muted())
                    .size(12.0),
                );
            }
            for (i, set) in sets.iter().enumerate().take(12) {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(when(set.stamp)).strong());
                    let names: Vec<&str> = set.files.iter().map(|(o, _)| o.as_str()).collect();
                    ui.label(RichText::new(names.join(", ")).color(theme::muted()).size(12.0));
                    if b.confirm == Some(i) {
                        if ui
                            .add(theme::primary_button(tr("Yes, restore")))
                            .clicked()
                        {
                            let (tx, rx) = channel();
                            let url = url.to_string();
                            let set = set.clone();
                            std::thread::spawn(move || {
                                let r = Setup::new(&url)
                                    .and_then(|s| s.restore(&set))
                                    .map_err(|e| e.to_string());
                                let _ = tx.send(Job::Restored(r));
                            });
                            b.task = Some(rx);
                            b.confirm = None;
                        }
                        if ui.button(tr("Cancel")).clicked() {
                            b.confirm = None;
                        }
                    } else if ui.button(tr("Restore")).clicked() {
                        b.confirm = Some(i);
                    }
                });
            }
        });
}
