// SPDX-License-Identifier: AGPL-3.0-or-later
//! Job history: what ran, when, for how long, on what, and how it ended,
//! plus the machine's total laser time.

use egui::{RichText, Ui};
use serde::{Deserialize, Serialize};

use crate::app::App;
use crate::i18n::{tf, tr};
use crate::theme;

/// The most jobs kept.
const KEEP: usize = 300;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct JobRecord {
    pub name: String,
    pub machine: String,
    pub material: Option<String>,
    /// Seconds since 1970 (UTC) when it started.
    pub started: u64,
    pub seconds: f64,
    pub finished: bool,
}

impl Default for JobRecord {
    fn default() -> Self {
        Self {
            name: String::new(),
            machine: String::new(),
            material: None,
            started: 0,
            seconds: 0.0,
            finished: false,
        }
    }
}

fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// Call every frame: notices jobs starting and ending.
pub fn track(app: &mut App) {
    match (app.history_open.is_some(), app.job_running) {
        (false, true) => {
            app.history_open = Some(JobRecord {
                name: app.job_name(),
                machine: app.settings.profile().name.clone(),
                material: app
                    .doc
                    .material
                    .as_ref()
                    .map(|m| format!("{} · {} mm", m.name, m.thickness_mm)),
                started: now(),
                ..Default::default()
            });
        }
        (true, false) => {
            if let Some(mut r) = app.history_open.take() {
                r.seconds = now().saturating_sub(r.started) as f64;
                r.finished = app.job_done;
                if r.seconds >= 1.0 {
                    app.settings.history.insert(0, r);
                    app.settings.history.truncate(KEEP);
                }
            }
        }
        _ => {}
    }
}

/// "3 h 12 min" or "42 s".
/// Same style as job estimates elsewhere in the app.
pub fn duration(s: f64) -> String {
    crate::panels::format_duration(s.max(0.0))
}

/// Local-ish date and time from seconds since 1970 (shown in UTC).
pub fn when(t: u64) -> String {
    // Civil date from days (Howard Hinnant's algorithm).
    let days = (t / 86_400) as i64;
    let secs = t % 86_400;
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!(
        "{y:04}-{m:02}-{d:02} {:02}:{:02}",
        secs / 3600,
        (secs % 3600) / 60
    )
}

fn csv(records: &[JobRecord]) -> String {
    let mut out = String::from("started_utc,job,machine,material,seconds,result\n");
    let q = |s: &str| format!("\"{}\"", s.replace('"', "\"\""));
    for r in records {
        out.push_str(&format!(
            "{},{},{},{},{:.0},{}\n",
            when(r.started),
            q(&r.name),
            q(&r.machine),
            q(r.material.as_deref().unwrap_or("")),
            r.seconds,
            if r.finished { "finished" } else { "stopped" }
        ));
    }
    out
}

/// The history section of Settings › Jobs.
pub fn section(app: &mut App, ui: &mut Ui) {
    theme::section_label(ui, tr("Job history"));
    let machine = app.settings.profile().name.clone();
    let total: f64 = app
        .settings
        .history
        .iter()
        .filter(|r| r.machine == machine)
        .map(|r| r.seconds)
        .sum();
    let done = app
        .settings
        .history
        .iter()
        .filter(|r| r.machine == machine && r.finished)
        .count();
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(duration(total))
                .strong()
                .size(18.0)
                .color(theme::accent()),
        );
        theme::label_fit(
            ui,
            RichText::new(tf(
                "laser time on {} · {} jobs finished",
                &[&machine, &done],
            ))
            .color(theme::muted()),
            0.0,
        );
    });
    ui.add_space(4.0);
    if app.settings.history.is_empty() {
        ui.label(RichText::new(tr("Jobs you run appear here.")).color(theme::muted()));
        return;
    }
    egui::ScrollArea::vertical()
        .max_height(260.0)
        .id_salt("history")
        .show(ui, |ui| {
            egui::Grid::new("history-grid")
                .num_columns(5)
                .striped(true)
                .spacing(egui::vec2(14.0, 6.0))
                .show(ui, |ui| {
                    // Name and material get a share of the width each and
                    // are cut short; hovering shows them in full.
                    // Fixed caps: sizing from the available width fed back
                    // into a wider window every frame.
                    let name_w = 200.0;
                    let mat_w = 160.0;
                    let cell = |ui: &mut Ui, text: &str, w: f32, tip: &str| {
                        ui.scope(|ui| {
                            ui.set_max_width(w);
                            ui.add(egui::Label::new(text).truncate()).on_hover_text(tip);
                        });
                    };
                    for h in [
                        tr("Started (UTC)"),
                        tr("Job"),
                        tr("Material"),
                        tr("Time"),
                        tr("Result"),
                    ] {
                        ui.label(RichText::new(h).small().color(theme::muted()));
                    }
                    ui.end_row();
                    for r in &app.settings.history {
                        ui.label(RichText::new(when(r.started)).monospace().small());
                        cell(ui, &r.name, name_w, &format!("{}\n{}", r.name, r.machine));
                        let m = r.material.as_deref().unwrap_or("—");
                        cell(ui, m, mat_w, m);
                        ui.label(duration(r.seconds));
                        if r.finished {
                            ui.label(RichText::new(tr("Finished")).color(theme::ok()));
                        } else {
                            ui.label(RichText::new(tr("Stopped")).color(theme::warn()));
                        }
                        ui.end_row();
                    }
                });
        });
    ui.horizontal_wrapped(|ui| {
        if ui
            .button(tr("Copy as CSV"))
            .on_hover_text(tr("Paste into a spreadsheet"))
            .clicked()
        {
            ui.ctx().copy_text(csv(&app.settings.history));
            app.info(tr("History copied."));
        }
        if ui.button(tr("Clear history")).clicked() {
            app.settings.history.clear();
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_and_durations() {
        assert_eq!(when(0), "1970-01-01 00:00");
        assert_eq!(when(1_765_000_000), "2025-12-06 05:46");
        assert_eq!(duration(42.0), "42s");
        assert_eq!(duration(3725.0), "1h 02m");
        let c = csv(&[JobRecord {
            name: "a\"b".into(),
            finished: true,
            ..Default::default()
        }]);
        assert!(c.contains("\"a\"\"b\"") && c.contains("finished"));
    }
}
