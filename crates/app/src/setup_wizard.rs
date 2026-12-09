// SPDX-License-Identifier: AGPL-3.0-or-later
//! Machine setup assistant.
//!
//! GRBL: connection, then machine size and power.
//! Klipper: connection › read the printer › how the laser head is fitted ›
//! its wiring › focus › safety › review the generated config › install with
//! backup › verify (or roll back) › the calibrations to do next.

use std::sync::mpsc::{channel, Receiver};
use std::time::Duration;

use beamistry_core::{Connection, Firmware, KlipperSetup, MachineProfile};
use beamistry_drivers::discover::Found;
use beamistry_drivers::setup::{Installed, KlipperState, PrinterConfig, Setup};
use beamistry_klipper::{self as kl, Level, PauseHooks, PrinterFacts};
use egui::{vec2, Color32, DragValue, RichText, Ui};

use crate::app::{App, Phase};
use crate::i18n::{tf, tr};
use crate::{theme, workflow};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    Connection,
    Machine,
    Analyse,
    Head,
    Laser,
    Focus,
    Safety,
    Review,
    Install,
    Done,
}

impl Step {
    fn label(self) -> &'static str {
        match self {
            Step::Connection => "Connection",
            Step::Machine => "Machine",
            Step::Analyse => "Printer",
            Step::Head => "Laser head",
            Step::Laser => "Wiring",
            Step::Focus => "Focus",
            Step::Safety => "Safety",
            Step::Review => "Review",
            Step::Install => "Install",
            Step::Done => "Done",
        }
    }
}

/// A taken-over install, the bed size Klipper reports, and the files that
/// needed repairing.
type AdoptResult = Result<(kl::recover::Recovered, Option<(f64, f64)>, Vec<String>), String>;

type InstallResult = Result<(Installed, KlipperState, Vec<(String, bool)>), String>;

enum TaskResult {
    Found(Vec<Found>),
    /// The printer is in laser mode from an earlier install.
    InLaserMode,
    /// Took over an existing install.
    Adopted(Box<AdoptResult>),
    Read(Result<PrinterConfig, String>),
    Installed(InstallResult),
    RolledBack(Result<KlipperState, String>),
}

pub struct Wizard {
    /// Index in the saved profiles, or `None` for a new machine.
    pub index: Option<usize>,
    pub draft: MachineProfile,
    pub step: Step,
    ctx: egui::Context,
    task: Option<(String, Receiver<TaskResult>)>,
    pub printer: Option<PrinterConfig>,
    pub facts: Option<PrinterFacts>,
    add_include: bool,
    installed: Option<Installed>,
    state: Option<KlipperState>,
    checks: Option<Vec<(String, bool)>>,
    error: Option<String>,
    /// Swappable head: the laser head is fitted right now.
    pub(crate) laser_fitted: bool,
    /// The install was into laser mode.
    installed_laser: bool,
    /// Printers found on the network (`Some` once a search has finished).
    pub(crate) found: Option<Vec<Found>>,
    /// A new Klipper machine searches once by itself.
    pub(crate) searched: bool,
    /// Reading found the printer in laser mode.
    pub(crate) in_laser_mode: bool,
    /// Taken over from an older openlaser.cfg: the answers need a check.
    adopted_partial: bool,
    /// Config files repaired while taking over.
    repaired: Vec<String>,
    /// The heated-bed question has an answer (always, when editing).
    bed_answered: bool,
}

impl Wizard {
    pub fn new_machine(kind: Firmware, ctx: egui::Context) -> Self {
        let mut draft = MachineProfile {
            firmware: kind,
            ..Default::default()
        };
        if kind == Firmware::Klipper {
            draft.name = "My Klipper printer".into();
            draft.connection = Connection::Moonraker { url: String::new() };
            draft.klipper = Some(KlipperSetup::default());
            draft.z.present = true;
        } else {
            draft.name = "My laser".into();
        }
        Self::make(None, draft, ctx)
    }

    pub fn edit(index: usize, profile: MachineProfile, ctx: egui::Context) -> Self {
        let mut draft = profile;
        if draft.firmware == Firmware::Klipper && draft.klipper.is_none() {
            draft.klipper = Some(KlipperSetup::default());
        }
        Self::make(Some(index), draft, ctx)
    }

    fn make(index: Option<usize>, draft: MachineProfile, ctx: egui::Context) -> Self {
        Self {
            index,
            draft,
            step: Step::Connection,
            ctx,
            task: None,
            printer: None,
            facts: None,
            add_include: true,
            installed: None,
            state: None,
            checks: None,
            error: None,
            laser_fitted: true,
            installed_laser: false,
            found: None,
            searched: false,
            in_laser_mode: false,
            adopted_partial: false,
            repaired: Vec::new(),
            bed_answered: index.is_some(),
        }
    }

    fn steps(&self) -> &'static [Step] {
        match self.draft.firmware {
            Firmware::Grbl => &[Step::Connection, Step::Machine, Step::Done],
            Firmware::Klipper => &[
                Step::Connection,
                Step::Analyse,
                Step::Head,
                Step::Laser,
                Step::Focus,
                Step::Safety,
                Step::Review,
                Step::Install,
                Step::Done,
            ],
        }
    }

    fn url(&self) -> String {
        match &self.draft.connection {
            Connection::Moonraker { url } => url.clone(),
            Connection::Serial { .. } => String::new(),
        }
    }

    fn spawn(&mut self, label: &str, job: impl FnOnce() -> TaskResult + Send + 'static) {
        let (tx, rx) = channel();
        let ctx = self.ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(job());
            ctx.request_repaint();
        });
        self.error = None;
        self.task = Some((label.to_string(), rx));
    }

    fn poll(&mut self) {
        let Some((_, rx)) = &self.task else { return };
        let Ok(result) = rx.try_recv() else { return };
        self.task = None;
        match result {
            TaskResult::Found(list) => {
                // One printer: fill it in straight away.
                if let [only] = list.as_slice() {
                    self.draft.connection = Connection::Moonraker {
                        url: only.address.clone(),
                    };
                    if let Some(h) = &only.host {
                        if self.draft.name == "My Klipper printer" {
                            self.draft.name = h.clone();
                        }
                    }
                }
                self.found = Some(list);
            }
            TaskResult::InLaserMode => {
                self.in_laser_mode = true;
            }
            TaskResult::Adopted(result) => match *result {
                Ok((r, bed, repaired)) => {
                    self.repaired = repaired;
                    self.in_laser_mode = false;
                    let laser_mode = r.setup.shared_pins;
                    self.draft.klipper = Some(r.setup);
                    if let Some(z) = r.z {
                        self.draft.z = z;
                    }
                    if let Some((w, h)) = bed {
                        self.draft.bed_width_mm = w;
                        self.draft.bed_height_mm = h;
                    }
                    self.installed_laser = laser_mode;
                    self.adopted_partial = r.partial;
                    self.step = Step::Done;
                }
                Err(e) => {
                    self.error = Some(e);
                }
            },
            TaskResult::Read(Ok(cfg)) => {
                self.in_laser_mode = false;
                let facts = kl::analyse(&cfg.settings, Some(&cfg.toolhead));
                if let Some((w, h)) = facts.bed_size() {
                    self.draft.bed_width_mm = w;
                    self.draft.bed_height_mm = h;
                }
                // Where it starts: below 0 when the head goes past the
                // endstop (position_min), so the canvas uses real coordinates.
                if let Some((x0, y0, _, _)) = facts.travel {
                    self.draft.bed_x0_mm = x0;
                    self.draft.bed_y0_mm = y0;
                }
                // The printer's acceleration, for job times and the preview.
                if let Some(a) = facts
                    .sections
                    .get("printer")
                    .and_then(|p| p.get("max_accel"))
                    .and_then(|v| v.trim().parse::<f64>().ok())
                    .filter(|a| *a > 0.0)
                {
                    self.draft.accel_mm_s2 = a;
                }
                self.add_include = !kl::has_include(&cfg.printer_cfg);
                self.facts = Some(facts);
                self.printer = Some(cfg);
                self.step = Step::Analyse;
            }
            TaskResult::Installed(Ok((installed, state, checks))) => {
                if !state.ready && state.message.contains("pwm_tool") {
                    self.error = Some(
                        tr("This Klipper is too old for Fast mode (pwm_tool). Undo the install, then \
                         update Klipper, or choose Compatible mode in Laser wiring.")
                            .into(),
                    );
                }
                self.installed = Some(installed);
                self.state = Some(state);
                self.checks = Some(checks);
            }
            TaskResult::RolledBack(Ok(state)) => {
                self.installed = None;
                self.checks = None;
                self.error = Some(format!(
                    "Your previous configuration was restored. Klipper is {}.",
                    state.state
                ));
                self.state = None;
            }
            TaskResult::Read(Err(e))
            | TaskResult::Installed(Err(e))
            | TaskResult::RolledBack(Err(e)) => {
                self.error = Some(e);
            }
        }
    }

    fn generated(&self) -> Option<String> {
        let facts = self.facts.as_ref()?;
        let setup = self.draft.klipper.as_ref()?;
        Some(kl::generate(
            setup,
            &self.draft.z,
            facts,
            env!("CARGO_PKG_VERSION"),
        ))
    }

    fn issues(&self) -> Vec<kl::Issue> {
        match (&self.draft.klipper, &self.facts) {
            (Some(s), Some(f)) => kl::validate(s, &self.draft.z, f),
            _ => Vec::new(),
        }
    }
}

/// Saves the draft into the settings and makes it the active machine.
fn save(app: &mut App) {
    let Some(w) = app.wizard.as_ref() else { return };
    let draft = w.draft.clone();
    match w.index {
        Some(i) if i < app.settings.profiles.len() => {
            app.settings.profiles[i] = draft;
            app.settings.active_profile = i;
        }
        _ => {
            app.settings.profiles.push(draft);
            app.settings.active_profile = app.settings.profiles.len() - 1;
        }
    }
}

pub fn show(app: &mut App, ui: &mut Ui) {
    let Some(w) = app.wizard.as_mut() else { return };
    w.poll();
    let steps = w.steps();
    let current = steps.iter().position(|&s| s == w.step).unwrap_or(0);
    let editing = w.index.is_some();
    let fw = w.draft.firmware;
    let step = w.step;

    theme::card().show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new(if editing {
                    tr("Edit machine")
                } else {
                    tr("Add a machine")
                })
                .strong()
                .size(16.0),
            );
            ui.label(RichText::new(fw.label()).color(theme::muted()));
        });
        // Step indicator.
        ui.horizontal_wrapped(|ui| {
            for (i, s) in steps.iter().enumerate() {
                let color = if i < current {
                    theme::ok()
                } else if i == current {
                    theme::accent()
                } else {
                    theme::muted()
                };
                ui.label(
                    RichText::new(format!("{}. {}", i + 1, tr(s.label())))
                        .color(color)
                        .size(12.0),
                );
                if i + 1 < steps.len() {
                    ui.label(RichText::new("›").color(theme::muted()));
                }
            }
        });
        ui.separator();
        ui.add_space(4.0);

        match step {
            Step::Connection => connection_step(app, ui),
            Step::Machine => machine_step(app, ui),
            Step::Analyse => analyse_step(app, ui),
            Step::Head => head_step(app, ui),
            Step::Laser => laser_step(app, ui),
            Step::Focus => focus_step(app, ui),
            Step::Safety => safety_step(app, ui),
            Step::Review => review_step(app, ui),
            Step::Install => install_step(app, ui),
            Step::Done => done_step(app, ui),
        }

        if let Some(w) = app.wizard.as_ref() {
            if let Some((label, _)) = &w.task {
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spinner();
                    ui.label(label);
                });
            }
            if let Some(e) = &w.error {
                ui.add_space(6.0);
                ui.label(RichText::new(e).color(theme::danger()));
            }
        }
        let show_backups = app.wizard.as_ref().is_some_and(|w| {
            w.error
                .as_deref()
                .is_some_and(|e| e.contains("can't load its configuration"))
                || w.state.as_ref().is_some_and(|s| !s.ready)
        });
        if show_backups {
            let url = app.wizard.as_ref().map(|w| w.url()).unwrap_or_default();
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                let busy = app.repair_task.is_some();
                if ui
                    .add_enabled(!busy, egui::Button::new(tr("Repair config files")))
                    .on_hover_text(tr(REPAIR_HELP))
                    .clicked()
                {
                    app.repair_at(url.clone());
                }
                ui.label(
                    RichText::new(tr("Try this first if Beamistry set the printer up: it fixes what older versions got wrong and keeps everything else."))
                        .color(theme::muted())
                        .size(12.0),
                );
            });
            ui.add_space(6.0);
            crate::backups::panel(app, ui, &url);
        }
        ui.add_space(8.0);
        ui.separator();
        ui.horizontal_wrapped(|ui| {
            if ui.button(tr("Cancel")).clicked() {
                app.wizard = None;
            }
        });
    });
}

fn field(ui: &mut Ui, label: &str, add: impl FnOnce(&mut Ui) -> egui::Response) -> egui::Response {
    let lbl = ui.label(label);
    let r = add(ui).labelled_by(lbl.id);
    ui.end_row();
    r
}

/// What "Repair config files" fixes (also its tooltip on the Device page).
pub const REPAIR_HELP: &str = "Fixes config files written by older Beamistry versions, which can stop Klipper with \
     \"Option 'z_offset' in section 'probe' must be specified\" (laser mode hid the SAVE_CONFIG block) or \
     \"Option 'maximum_mcu_duration' … must have maximum of 3.0\". Keeps the mode and everything else, \
     backs the files up first and restarts Klipper.";

const SEARCH_LABEL: &str = "Looking for printers on the network…";

fn connection_step(app: &mut App, ui: &mut Ui) {
    let ports = app.serial_ports.clone();
    let mut refresh = false;
    let Some(w) = app.wizard.as_mut() else { return };
    let mut next = false;
    let mut search = false;
    let mut picked: Option<Found> = None;
    egui::Grid::new("wiz-conn").num_columns(2).spacing(vec2(12.0, 8.0)).show(ui, |ui| {
        field(ui, tr("Name"), |ui| ui.text_edit_singleline(&mut w.draft.name));
        match &mut w.draft.connection {
            Connection::Serial { port, baud } => {
                let lbl = ui.label(tr("USB port"));
                ui.horizontal(|ui| {
                    egui::ComboBox::from_id_salt("wiz-port")
                        .width(220.0)
                        .selected_text(if port.is_empty() { "Choose…" } else { port.as_str() })
                        .show_ui(ui, |ui| {
                            if ports.is_empty() {
                                ui.label(RichText::new(tr("No serial ports found. Is the laser plugged in?")).color(theme::muted()));
                            }
                            for p in &ports {
                                ui.selectable_value(port, p.clone(), p);
                            }
                        })
                        .response
                        .labelled_by(lbl.id);
                    if ui.small_button(tr("Refresh")).clicked() {
                        refresh = true;
                    }
                });
                ui.end_row();
                let lbl = ui.label(tr("Baud rate"));
                egui::ComboBox::from_id_salt("wiz-baud")
                    .selected_text(baud.to_string())
                    .show_ui(ui, |ui| {
                        for b in [115_200, 250_000, 230_400, 57_600] {
                            ui.selectable_value(baud, b, b.to_string());
                        }
                    })
                    .response
                    .labelled_by(lbl.id);
                ui.end_row();
            }
            Connection::Moonraker { url } => {
                field(ui, tr("Printer address"), |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.add(
                            egui::TextEdit::singleline(url)
                                .hint_text(tr("voron.local or 192.168.1.50:7125"))
                                .desired_width(260.0),
                        );
                        if ui
                            .add_enabled(w.task.is_none(), egui::Button::new(tr("Find printers")))
                            .on_hover_text(tr(
                                "Looks for Klipper printers (Moonraker) on this computer's network: \
                                 by name, by announcement, and by trying each address. Takes a few seconds.",
                            ))
                            .clicked()
                        {
                            search = true;
                        }
                    })
                    .response
                });
                if let Some(list) = &w.found {
                    ui.label("");
                    ui.vertical(|ui| {
                        if list.is_empty() {
                            ui.label(
                                RichText::new(tr(
                                    "No printers found. Check the printer is on and on the same network, \
                                     or type its address. On a Mac, allow Beamistry in System Settings › \
                                     Privacy & Security › Local Network.",
                                ))
                                .color(theme::warn())
                                .size(12.0),
                            );
                        }
                        for f in list {
                            let chosen = *url == f.address;
                            ui.horizontal_wrapped(|ui| {
                                if ui.selectable_label(chosen, f.label()).clicked() {
                                    picked = Some(f.clone());
                                }
                                let (state, color) = match f.klippy_state.as_str() {
                                    "ready" => (tr("ready"), theme::ok()),
                                    "" => (tr("unknown"), theme::muted()),
                                    _ => (f.klippy_state.as_str(), theme::warn()),
                                };
                                ui.label(RichText::new(format!("Klipper: {state}")).color(color).size(12.0));
                            });
                        }
                    });
                    ui.end_row();
                }
            }
        }
        field(ui, tr("Laser output power"), |ui| {
            ui.add(DragValue::new(&mut w.draft.laser_watts).range(0.5..=200.0).speed(0.5).suffix(" W"))
                .on_hover_text(tr("Optical output, not electrical input. A '40 W' diode module is usually 5 to 10 W optical."))
        });
    });
    // A new Klipper machine with no address yet: look straight away.
    let empty =
        matches!(&w.draft.connection, Connection::Moonraker { url } if url.trim().is_empty());
    if empty && !w.searched && w.index.is_none() && w.task.is_none() {
        search = true;
    }
    if search {
        w.searched = true;
        w.found = None;
        w.spawn(tr(SEARCH_LABEL), || {
            TaskResult::Found(beamistry_drivers::discover::scan(Duration::from_secs(4)))
        });
    }
    if let Some(f) = picked {
        w.draft.connection = Connection::Moonraker {
            url: f.address.clone(),
        };
        if let Some(h) = f.host {
            if w.draft.name == "My Klipper printer" {
                w.draft.name = h;
            }
        }
    }
    ui.add_space(6.0);
    match w.draft.firmware {
        Firmware::Grbl => {
            if ui.add(theme::primary_button(tr("Next"))).clicked() {
                next = true;
            }
            if next {
                w.step = Step::Machine;
            }
        }
        Firmware::Klipper => {
            ui.label(
                RichText::new(
                    tr("Beamistry reads the printer's configuration to find free pins, tools, and how \
                     pause and cancel work. Nothing is changed until you approve it."),
                )
                .color(theme::muted()),
            );
            let url = w.url();
            let busy = w.task.is_some();
            if ui
                .add_enabled(
                    !url.trim().is_empty() && !busy,
                    theme::primary_button(tr("Read printer")),
                )
                .clicked()
            {
                w.spawn(tr("Reading the printer's configuration…"), move || {
                    let s = match Setup::new(&url) {
                        Ok(s) => s,
                        Err(e) => return TaskResult::Read(Err(e.to_string())),
                    };
                    // In laser mode the print head's sections are off, so the
                    // assistant would see a different printer: ask first.
                    if s.laser_mode() == Some(true) {
                        return TaskResult::InLaserMode;
                    }
                    TaskResult::Read(s.read().map_err(|e| e.to_string()))
                });
            }
            if w.in_laser_mode {
                let url = w.url();
                let mut back = false;
                let mut adopt = false;
                ui.add_space(6.0);
                theme::card().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(RichText::new(tr("This printer is in laser mode")).strong().color(theme::warn()));
                    ui.label(tr(
                        "An earlier Beamistry setup switched it to laser mode, so the print head's \
                         sections are turned off and the assistant can't see the whole printer.",
                    ));
                    ui.label(
                        RichText::new(tr(
                            "If that setup works, add it as it is. To change the setup, Beamistry turns \
                             the print head's sections back on (printer mode), reads the printer, and you \
                             finish the steps as usual; at the end, pick the head that's fitted and, with \
                             the laser head on, it goes straight back to laser mode. In between, Klipper may \
                             say it can't read the hotend temperature: expected with the laser head fitted.",
                        ))
                        .color(theme::muted())
                        .size(12.0),
                    );
                    ui.horizontal_wrapped(|ui| {
                        adopt = ui
                            .add_enabled(w.task.is_none(), theme::primary_button(tr("Add it as it is")))
                            .on_hover_text(tr(
                                "Keeps laser mode and the installed setup: Beamistry reads its answers \
                                 from openlaser.cfg. For an install that worked but was never added here.",
                            ))
                            .clicked();
                        back = ui
                            .add_enabled(w.task.is_none(), egui::Button::new(tr("Switch to printer mode and set up again")))
                            .clicked();
                    });
                });
                if adopt {
                    let url = url.clone();
                    w.spawn(tr("Reading the installed setup…"), move || {
                        TaskResult::Adopted(Box::new(
                            Setup::new(&url)
                                .and_then(|s| {
                                    // Files an older version switched badly
                                    // are fixed first (same mode).
                                    let repaired = s.repair()?;
                                    let (r, bed) = s.adopt()?;
                                    Ok((r, bed, repaired))
                                })
                                .map_err(|e| e.to_string()),
                        ))
                    });
                }
                if back {
                    w.spawn(
                        tr("Switching to printer mode and reading the printer…"),
                        move || {
                            TaskResult::Read(
                                Setup::new(&url)
                                    .and_then(|s| {
                                        // Printer mode only puts back what laser
                                        // mode turned off: no section list needed.
                                        let ms = s.switch_mode(false, &[])?;
                                        if ms.rolled_back {
                                            return Err(beamistry_drivers::DriverError::Other(
                                                ms.note.unwrap_or_default(),
                                            ));
                                        }
                                        s.read()
                                    })
                                    .map_err(|e| e.to_string()),
                            )
                        },
                    );
                }
            }
        }
    }
    let mut save_now = false;
    if let Some(w) = app.wizard.as_ref() {
        if w.index.is_some() && ui.button(tr("Save name and connection only")).clicked() {
            save_now = true;
        }
    }
    if save_now {
        save(app);
        app.wizard = None;
    }
    if refresh {
        app.serial_ports = beamistry_drivers::list_serial_ports();
    }
}

fn machine_step(app: &mut App, ui: &mut Ui) {
    let Some(w) = app.wizard.as_mut() else { return };
    egui::Grid::new("wiz-machine")
        .num_columns(2)
        .spacing(vec2(12.0, 8.0))
        .show(ui, |ui| {
            field(ui, tr("Work area width"), |ui| {
                ui.add(
                    DragValue::new(&mut w.draft.bed_width_mm)
                        .range(10.0..=3000.0)
                        .suffix(" mm"),
                )
            });
            field(ui, tr("Work area height"), |ui| {
                ui.add(
                    DragValue::new(&mut w.draft.bed_height_mm)
                        .range(10.0..=3000.0)
                        .suffix(" mm"),
                )
            });
            field(ui, tr("Max power S value"), |ui| {
                ui.add(DragValue::new(&mut w.draft.s_max).range(1.0..=100_000.0))
                    .on_hover_text(tr(
                        "GRBL's $30 setting, usually 1000. Send $$ in the console to check.",
                    ))
            });
            field(ui, tr("Travel speed"), |ui| {
                ui.add(
                    DragValue::new(&mut w.draft.travel_speed_mm_min)
                        .range(10.0..=60_000.0)
                        .speed(10.0)
                        .suffix(" mm/min"),
                )
            });
        });
    ui.checkbox(
        &mut w.draft.z.present,
        tr("Has a motorised Z axis (Beamistry moves it to focus)"),
    );
    if w.draft.z.present {
        ui.horizontal_wrapped(|ui| {
            let l = ui.label(tr("Focus height"));
            ui.add(
                DragValue::new(&mut w.draft.z.focus_height_mm)
                    .range(0.0..=300.0)
                    .speed(0.1)
                    .suffix(" mm"),
            )
            .labelled_by(l.id);
        });
    }
    let air = beamistry_core::DeviceControl::GrblCoolant { mist: false };
    let mut has_air = w.draft.devices.iter().any(|d| d.control == air);
    if ui
        .checkbox(
            &mut has_air,
            tr("Air assist pump on the coolant output (M8)"),
        )
        .changed()
    {
        if has_air {
            w.draft.devices.push(beamistry_core::Device {
                name: "Air assist".into(),
                kind: beamistry_core::DeviceKind::AirAssist,
                control: air,
                during_job: true,
                job_level: 1.0,
            });
        } else {
            w.draft.devices.retain(|d| d.control != air);
        }
    }
    ui.label(
        RichText::new(tr(
            "Make sure laser mode is on: send $32=1 once from the console.",
        ))
        .color(theme::muted())
        .size(12.0),
    );
    ui.add_space(6.0);
    ui.horizontal_wrapped(|ui| {
        if ui.button(tr("Back")).clicked() {
            w.step = Step::Connection;
        }
        if ui.add(theme::primary_button(tr("Save machine"))).clicked() {
            w.step = Step::Done;
        }
    });
}

fn analyse_step(app: &mut App, ui: &mut Ui) {
    let Some(w) = app.wizard.as_mut() else { return };
    let Some(f) = w.facts.clone() else {
        w.step = Step::Connection;
        return;
    };
    ui.label(RichText::new(tr("Here's what Beamistry found:")).strong());
    ui.add_space(4.0);
    let yes_no = |b: bool| if b { "yes" } else { "no" };
    egui::Grid::new("facts")
        .num_columns(2)
        .spacing(vec2(16.0, 4.0))
        .striped(true)
        .show(ui, |ui| {
            let row = |ui: &mut Ui, k: &str, v: String| {
                ui.label(RichText::new(k).color(theme::muted()));
                ui.label(v);
                ui.end_row();
            };
            row(
                ui,
                tr("Kinematics"),
                f.kinematics.clone().unwrap_or_else(|| "unknown".into()),
            );
            row(
                ui,
                tr("Work area"),
                f.travel.map_or("unknown".into(), |(x0, y0, x1, y1)| {
                    format!(
                        "{:.0} × {:.0} mm (X {x0:.0}…{x1:.0}, Y {y0:.0}…{y1:.0})",
                        x1 - x0,
                        y1 - y0
                    )
                }),
            );
            row(
                ui,
                tr("Z travel"),
                f.z_max.map_or("unknown".into(), |z| format!("{z:.0} mm")),
            );
            row(ui, tr("Controller boards"), f.mcus.join(", "));
            row(
                ui,
                tr("Toolchanger"),
                if f.has_toolchanger {
                    let tools: Vec<String> = f.tools.iter().map(|t| format!("T{t}")).collect();
                    format!("yes ({})", tools.join(", "))
                } else {
                    "no".into()
                },
            );
            row(ui, tr("Probe"), yes_no(f.has_probe).into());
            row(
                ui,
                tr("Fans usable as exhaust"),
                if f.generic_fans.is_empty() {
                    "none".into()
                } else {
                    f.generic_fans.join(", ")
                },
            );
            row(
                ui,
                tr("Pause and cancel"),
                match &f.pause_hooks {
                    PauseHooks::Wrappers => "standard: Beamistry adds safe versions".into(),
                    PauseHooks::ClientMacros {
                        user_defined: false,
                        ..
                    } => "Mainsail/Fluidd macros: Beamistry hooks in automatically".into(),
                    PauseHooks::ClientMacros {
                        configured: true, ..
                    } => "Mainsail/Fluidd macros: already hooked in".into(),
                    PauseHooks::ClientMacros { .. } => {
                        "Mainsail/Fluidd macros: needs two lines from you".into()
                    }
                    PauseHooks::Manual { .. } => "custom macros: needs one line in each".into(),
                },
            );
            row(
                ui,
                tr("Beamistry already installed"),
                yes_no(f.already_installed).into(),
            );
        });
    egui::CollapsingHeader::new(tf("Pins already in use ({})", &[&f.used_pins.len()]))
        .default_open(false)
        .show(ui, |ui| {
            for u in &f.used_pins {
                ui.label(
                    RichText::new(format!("{:<18} [{}]", u.pin, u.section))
                        .monospace()
                        .size(11.5),
                );
            }
        });
    ui.add_space(6.0);
    ui.horizontal_wrapped(|ui| {
        if ui.button(tr("Back")).clicked() {
            w.step = Step::Connection;
        }
        if ui
            .add(theme::primary_button(tr("Next: laser head")))
            .clicked()
        {
            w.step = Step::Head;
        }
    });
}

/// How Z homes while the laser head is fitted (swappable heads).
fn z_homing_editor(
    ui: &mut Ui,
    z: &mut beamistry_core::LaserZHoming,
    printer_z: Option<&str>,
    has_probe: bool,
) -> egui::Response {
    use beamistry_core::ZHomingKind;
    ui.vertical(|ui| {
        {
            use crate::illustrate as il;
            let draws: [il::Draw; 4] =
                [&il::z_as_printer, &il::z_frame_switch, &il::z_sensor, &il::z_bltouch];
            let help = |k: ZHomingKind| match k {
                ZHomingKind::AsPrinter => tr("Nothing changes for Z"),
                ZHomingKind::Switch => tr("A switch the head presses"),
                ZHomingKind::Sensor => tr("Inductive sensor or switch that moves with the head"),
                ZHomingKind::Probe => tr("A probe pin that touches the bed"),
            };
            let items: Vec<(bool, il::Draw, &str, &str)> = ZHomingKind::ALL
                .iter()
                .zip(draws)
                .map(|(&k, d)| (z.kind == k, d, tr(k.label()), help(k)))
                .collect();
            if let Some(i) = il::tiles(ui, 150.0, &items) {
                z.kind = ZHomingKind::ALL[i];
            }
        }
        let note = |ui: &mut Ui, t: &str| {
            ui.label(RichText::new(t).color(theme::muted()).size(12.0));
        };
        match z.kind {
            ZHomingKind::AsPrinter => {
                note(ui, tr("Z homes in laser mode exactly as with the print head. Choose another way if \
                    the print head homes Z with its nozzle on a switch or with a probe that's on the print head."));
                if let Some(p) = printer_z {
                    note(ui, &tf("The printer's Z endstop: {}", &[&p]));
                }
            }
            ZHomingKind::Switch => {
                egui::Grid::new("z-switch").num_columns(2).spacing(vec2(8.0, 6.0)).show(ui, |ui| {
                    let l = ui.label(tr("Switch pin"));
                    ui.add(
                        egui::TextEdit::singleline(&mut z.switch_pin)
                            .hint_text(printer_z.map_or(tr("e.g. ^PG12"), |p| p))
                            .desired_width(160.0),
                    )
                    .labelled_by(l.id)
                    .on_hover_text(tr("Leave empty to use the printer's own Z switch, pressed by the laser head instead."));
                    ui.end_row();
                    let l = ui.label(tr("Triggers at Z"));
                    ui.add(DragValue::new(&mut z.position_endstop).range(-50.0..=500.0).speed(0.05).suffix(" mm"))
                        .labelled_by(l.id)
                        .on_hover_text(tr("Klipper's position_endstop with the laser head: the Z at which the switch clicks."));
                    ui.end_row();
                });
            }
            ZHomingKind::Sensor => {
                egui::Grid::new("z-sensor").num_columns(2).spacing(vec2(8.0, 6.0)).show(ui, |ui| {
                    let l = ui.label(tr("Sensor pin"));
                    ui.add(egui::TextEdit::singleline(&mut z.sensor_pin).hint_text(tr("e.g. ^PG15")).desired_width(160.0))
                        .labelled_by(l.id)
                        .on_hover_text(tr("The pin the sensor's signal wire goes to. ^ turns on the pull-up (needed for most NPN sensors); add ! if Klipper shows it triggered with nothing under it."));
                    ui.end_row();
                    let l = ui.label(tr("Sensor offset X / Y"));
                    ui.horizontal(|ui| {
                        ui.add(DragValue::new(&mut z.probe_x_offset).range(-100.0..=100.0).speed(0.1).suffix(" mm"))
                            .labelled_by(l.id);
                        ui.add(DragValue::new(&mut z.probe_y_offset).range(-100.0..=100.0).speed(0.1).suffix(" mm"));
                    })
                    .response
                    .on_hover_text(tr("Where the sensor is from the laser spot, as in Klipper: + X is to the right, + Y to the back."));
                    ui.end_row();
                    let l = ui.label(tr("Triggers at Z"));
                    ui.add(DragValue::new(&mut z.sensor_z_offset).range(-20.0..=50.0).speed(0.05).suffix(" mm"))
                        .labelled_by(l.id)
                        .on_hover_text(tr("Klipper's z_offset: the height above Z 0 at which the sensor triggers. Run PROBE_CALIBRATE in laser mode to measure it."));
                    ui.end_row();
                });
                offsets_picture(ui, z.probe_x_offset, z.probe_y_offset, tr("sensor"));
                note(ui, tr("The sensor becomes Klipper's probe in laser mode: it homes Z, and gantry levelling (QUAD_GANTRY_LEVEL) and bed meshes can use it. The printer's own probe is turned off until printer mode."));
            }
            ZHomingKind::Probe => {
                egui::Grid::new("z-probe").num_columns(2).spacing(vec2(8.0, 6.0)).show(ui, |ui| {
                    let hint = if has_probe { tr("empty = the printer's own probe") } else { tr("e.g. PG15") };
                    let l = ui.label(tr("Signal pin (white)"));
                    ui.add(egui::TextEdit::singleline(&mut z.probe_sensor_pin).hint_text(hint).desired_width(160.0))
                        .labelled_by(l.id);
                    ui.end_row();
                    let l = ui.label(tr("Servo pin (orange)"));
                    ui.add(egui::TextEdit::singleline(&mut z.probe_control_pin).hint_text(hint).desired_width(160.0))
                        .labelled_by(l.id);
                    ui.end_row();
                    let l = ui.label(tr("Probe offset X / Y"));
                    ui.horizontal(|ui| {
                        ui.add(DragValue::new(&mut z.probe_x_offset).range(-100.0..=100.0).speed(0.1).suffix(" mm"))
                            .labelled_by(l.id);
                        ui.add(DragValue::new(&mut z.probe_y_offset).range(-100.0..=100.0).speed(0.1).suffix(" mm"));
                    })
                    .response
                    .on_hover_text(tr("Where the probe pin is from the laser spot, as in Klipper: + X is to the right, + Y to the back."));
                    ui.end_row();
                });
                offsets_picture(ui, z.probe_x_offset, z.probe_y_offset, tr("probe"));
                if has_probe {
                    note(ui, tr("With the pins left empty, the printer's own probe section is used with these offsets: for a probe wired to the same connector on both heads."));
                }
            }
        }
        if z.kind != ZHomingKind::AsPrinter {
            ui.horizontal_wrapped(|ui| {
                let mut custom = z.home_xy.is_some();
                if ui
                    .checkbox(&mut custom, tr("Home Z at"))
                    .on_hover_text(tr("Where the probe or sensor touches the bed to home Z (Beamistry moves the head so the probe, not the laser, is there). Unticked: the middle of the bed."))
                    .changed()
                {
                    z.home_xy = custom.then_some([175.0, 175.0]);
                }
                if let Some(xy) = &mut z.home_xy {
                    ui.add(DragValue::new(&mut xy[0]).speed(0.5).prefix("X ").suffix(" mm"));
                    ui.add(DragValue::new(&mut xy[1]).speed(0.5).prefix("Y ").suffix(" mm"));
                } else {
                    note(ui, tr("the middle of the bed"));
                }
            });
        }
    })
    .response
}

/// A titled group of settings with a line of help under the title.
fn group(ui: &mut Ui, title: &str, help: &str, add: impl FnOnce(&mut Ui)) {
    theme::card().show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.label(RichText::new(title).strong().size(14.5));
        if !help.is_empty() {
            ui.add(egui::Label::new(RichText::new(help).color(theme::muted()).size(12.0)).wrap());
        }
        ui.add_space(4.0);
        add(ui);
    });
    ui.add_space(6.0);
}

/// Back and Next under a step.
fn nav(ui: &mut Ui, w: &mut Wizard, back: Step, next: Step, next_label: &str, ok: bool, why: &str) {
    ui.add_space(4.0);
    ui.horizontal_wrapped(|ui| {
        if ui.button(tr("Back")).clicked() {
            w.step = back;
        }
        let r = ui.add_enabled(ok, theme::primary_button(next_label));
        if r.clicked() {
            w.step = next;
        }
        if !ok && !why.is_empty() {
            ui.label(RichText::new(why).color(theme::warn()).size(12.0));
        }
    });
}

fn grid(ui: &mut Ui, id: &str, add: impl FnOnce(&mut Ui)) {
    egui::Grid::new(id)
        .num_columns(2)
        .spacing(vec2(12.0, 8.0))
        .show(ui, add);
}

/// How the laser is fitted: always, or swapped with the print head; and
/// for a swap, what laser mode keeps.
fn head_step(app: &mut App, ui: &mut Ui) {
    use crate::illustrate as il;
    let Some(w) = app.wizard.as_mut() else { return };
    let facts = w.facts.clone();
    let has_bed = facts
        .as_ref()
        .is_some_and(|f| f.sections.contains_key("heater_bed"));
    let Some(k) = w.draft.klipper.as_mut() else {
        return;
    };
    group(ui, tr("How is the laser fitted?"), "", |ui| {
        let items: [(bool, il::Draw, &str, &str); 2] = [
            (
                !k.shared_pins,
                &il::head_fixed,
                tr("Always fitted"),
                tr("Beside the print head, or a machine that's only a laser. The printer's config stays as it is."),
            ),
            (
                k.shared_pins,
                &il::head_swap,
                tr("Swapped with the print head"),
                tr("One mount, one connector (Hermit Crab and similar). Beamistry switches between printer mode and laser mode."),
            ),
        ];
        if let Some(i) = il::tiles(ui, 200.0, &items) {
            k.shared_pins = i == 1;
        }
    });
    if k.shared_pins {
        group(
            ui,
            tr("What does laser mode keep?"),
            tr("Klipper always starts from printer.cfg, so laser mode is built from it. A clean laser mode drops everything that's only for printing, so leftover extruder, fan and levelling settings can't get in the way."),
            |ui| {
                let items: [(bool, il::Draw, &str, &str); 2] = [
                    (
                        k.clean_laser,
                        &il::config_clean,
                        tr("Clean laser config (recommended)"),
                        tr("Only the boards, motors, drivers and your macros stay. The laser brings its own limits, Z homing and safety."),
                    ),
                    (
                        !k.clean_laser,
                        &il::config_added,
                        tr("Add the laser to the printer's config"),
                        tr("Everything stays except what shares a pin with the laser."),
                    ),
                ];
                if let Some(i) = il::tiles(ui, 200.0, &items) {
                    k.clean_laser = i == 0;
                }
            },
        );
        if has_bed {
            group(
                ui,
                tr("Use the heated bed in laser mode?"),
                tr("Lasers rarely need a hot bed. Turned off, Klipper doesn't heat or check it while the laser head is fitted."),
                |ui| {
                    let answered = w.bed_answered;
                    let items: [(bool, il::Draw, &str, &str); 2] = [
                        (
                            answered && !k.laser_bed,
                            &il::bed_cold,
                            tr("No, turn it off"),
                            tr("Heater, its checks and its fan are off in laser mode."),
                        ),
                        (
                            answered && k.laser_bed,
                            &il::bed_hot,
                            tr("Yes, keep it"),
                            tr("For a heated bed you still want to use, e.g. to keep material flat."),
                        ),
                    ];
                    if let Some(i) = il::tiles(ui, 200.0, &items) {
                        k.laser_bed = i == 1;
                        w.bed_answered = true;
                    }
                },
            );
        }
        let printer_z = facts
            .as_ref()
            .and_then(kl::shared::printer_z_endstop)
            .map(str::to_string);
        let has_probe = facts.as_ref().and_then(kl::shared::probe_section).is_some();
        group(
            ui,
            tr("Z homing with the laser head"),
            tr("The print head often homes Z with its nozzle or its own probe; neither is there with the laser fitted."),
            |ui| {
                z_homing_editor(ui, &mut k.laser_z, printer_z.as_deref(), has_probe);
            },
        );
    }
    if let Some(f) = &facts {
        if f.has_toolchanger || !f.tools.is_empty() {
            group(
                ui,
                tr("Toolchanger"),
                tr("The laser's tool number, so Beamistry picks it up before a job."),
                |ui| {
                    let text = k
                        .laser_tool
                        .map_or(tr("Not a tool").to_string(), |t| format!("T{t}"));
                    egui::ComboBox::from_id_salt("wiz-tool")
                        .selected_text(text)
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut k.laser_tool, None, tr("Not a tool"));
                            for t in &f.tools {
                                ui.selectable_value(&mut k.laser_tool, Some(*t), format!("T{t}"));
                            }
                        });
                },
            );
        }
    }
    let needs_bed = k.shared_pins && has_bed && !w.bed_answered;
    let issues = w.issues();
    show_issues(ui, &issues, false);
    nav(
        ui,
        w,
        Step::Analyse,
        Step::Laser,
        tr("Next: wiring"),
        !needs_bed,
        tr("Answer the heated-bed question first."),
    );
}

/// The laser's signal and power wires.
fn laser_step(app: &mut App, ui: &mut Ui) {
    let Some(w) = app.wizard.as_mut() else { return };
    let Some(k) = w.draft.klipper.as_mut() else {
        return;
    };
    group(
        ui,
        tr("Laser signal"),
        tr("The wire that sets the laser's power (PWM or TTL). Pins are named as in your printer.cfg."),
        |ui| {
            grid(ui, "wiz-signal", |ui| {
                field(ui, tr("Laser PWM pin"), |ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut k.laser_pin)
                            .hint_text(tr("e.g. PB7 or toolhead:gpio5"))
                            .desired_width(220.0),
                    )
                    .on_hover_text(tr("The MCU pin wired to the laser's PWM or TTL input."))
                });
                field(ui, tr("Signal"), |ui| {
                    ui.checkbox(&mut k.inverted, tr("Inverted (laser fires on a low signal)"))
                        .on_hover_text(tr("Some diode modules are active-low. If the laser is fully on when it should be off, tick this."))
                });
                field(ui, tr("PWM frequency"), |ui| {
                    ui.add(DragValue::new(&mut k.pwm_hz).range(1.0..=20_000.0).speed(10.0).suffix(" Hz"))
                        .on_hover_text(tr("Check your laser module's manual. Many diode modules accept 1 to 5 kHz."))
                });
                field(ui, tr("Hardware PWM"), |ui| {
                    ui.checkbox(&mut k.hardware_pwm, tr("Pin supports hardware PWM"))
                        .on_hover_text(tr("How the board makes the laser's power signal (PWM) on this pin. Hardware PWM is made by the chip itself: steadier and fine at high frequencies. Software PWM works on any pin but loads the board above 100 Hz. Turn it on only if the pin is a hardware PWM pin (a timer channel; see your board's pinout); otherwise Klipper refuses to start. Most lasers work fine with it off at 100 Hz or less."))
                });
                field(ui, tr("Klipper mode"), |ui| {
                    use beamistry_core::LaserOutput;
                    ui.horizontal_wrapped(|ui| {
                        ui.selectable_value(&mut k.output, LaserOutput::PwmTool, tr("Fast (pwm_tool)"))
                            .on_hover_text(tr("Power changes are timed with the moves. Needs Klipper from 2024 or later. Required for engraving images and fills."));
                        ui.selectable_value(&mut k.output, LaserOutput::OutputPin, tr("Compatible"))
                            .on_hover_text(tr("For older Klipper only. Power can change about 10 times a second, so engraving is poor."));
                    })
                    .response
                });
            });
        },
    );
    group(
        ui,
        tr("Laser power supply"),
        tr("Optional. If a board output switches the laser's power (for example the heater output on the tool board), the laser has power only during jobs: the safest setup, especially for inverted lasers."),
        |ui| {
            grid(ui, "wiz-power", |ui| {
                field(ui, tr("Laser power"), |ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut k.power_pin)
                            .hint_text(tr("optional, e.g. toolhead:PA2"))
                            .desired_width(220.0),
                    )
                });
                if !k.power_pin.trim().is_empty() {
                    field(ui, tr("Wait after power-on"), |ui| {
                        ui.add(DragValue::new(&mut k.power_delay_s).range(0.0..=10.0).speed(0.05).suffix(" s"))
                            .on_hover_text(tr("Time for the laser driver to start after power-on."))
                    });
                }
            });
        },
    );
    let issues = w.issues();
    show_issues(ui, &issues, false);
    nav(ui, w, Step::Head, Step::Focus, tr("Next: focus"), true, "");
}

/// Z and focus.
fn focus_step(app: &mut App, ui: &mut Ui) {
    let Some(w) = app.wizard.as_mut() else { return };
    let z = &mut w.draft.z;
    group(
        ui,
        tr("Automatic focus"),
        tr("Beamistry moves Z so the laser is focused on the material's top, using the thickness you enter for each job."),
        |ui| {
            ui.checkbox(&mut z.auto_focus, tr("Move Z to focus at the start of each job"));
            if z.auto_focus {
                grid(ui, "wiz-focus", |ui| {
                    field(ui, tr("Focus height"), |ui| {
                        ui.add(DragValue::new(&mut z.focus_height_mm).range(0.0..=500.0).speed(0.1).suffix(" mm"))
                            .on_hover_text(tr("The Z position where the laser is sharpest on the bare bed. Not sure? Leave it: the focus calibration at the end finds it."))
                    });
                });
            }
        },
    );
    group(ui, tr("After the job"), "", |ui| {
        grid(ui, "wiz-lift", |ui| {
            field(ui, tr("Lift after job"), |ui| {
                ui.add(
                    DragValue::new(&mut z.end_lift_mm)
                        .range(0.0..=100.0)
                        .suffix(" mm"),
                )
                .on_hover_text(tr(
                    "Raises Z when the job ends, so the material comes out easily.",
                ))
            });
        });
    });
    let issues = w.issues();
    show_issues(ui, &issues, false);
    nav(
        ui,
        w,
        Step::Laser,
        Step::Safety,
        tr("Next: safety"),
        true,
        "",
    );
}

/// Air, smoke, sensors and the buttons Beamistry shows.
fn safety_step(app: &mut App, ui: &mut Ui) {
    let Some(w) = app.wizard.as_mut() else { return };
    let facts = w.facts.clone();
    let Some(k) = w.draft.klipper.as_mut() else {
        return;
    };
    group(
        ui,
        tr("Air and smoke"),
        tr("Both switch on with each job. The exhaust keeps running a minute after it."),
        |ui| {
            grid(ui, "wiz-air", |ui| {
                field(ui, tr("Air assist pin"), |ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut k.air_assist_pin)
                            .hint_text(tr("optional"))
                            .desired_width(220.0),
                    )
                });
                if let Some(f) = &facts {
                    if !f.generic_fans.is_empty() {
                        let lbl = ui.label(tr("Exhaust fan"));
                        let text = if k.exhaust_fan.is_empty() {
                            tr("None").to_string()
                        } else {
                            k.exhaust_fan.clone()
                        };
                        egui::ComboBox::from_id_salt("wiz-fan")
                            .selected_text(text)
                            .show_ui(ui, |ui| {
                                ui.selectable_value(&mut k.exhaust_fan, String::new(), tr("None"));
                                for fan in &f.generic_fans {
                                    ui.selectable_value(&mut k.exhaust_fan, fan.clone(), fan);
                                }
                            })
                            .response
                            .labelled_by(lbl.id);
                        ui.end_row();
                    }
                }
            });
        },
    );
    group(
        ui,
        tr("Safety sensors"),
        tr("Klipper turns the laser off and pauses the job by itself when one trips, even if Beamistry has lost the connection. All optional."),
        |ui| {
            grid(ui, "wiz-safety", |ui| {
                field(ui, tr("Door switch pin"), |ui| {
                    ui.add(egui::TextEdit::singleline(&mut k.door_pin).hint_text(tr("optional, e.g. ^PG11")).desired_width(220.0))
                        .on_hover_text(tr("Opening the enclosure door turns the laser off and pauses the job."))
                });
                field(ui, tr("Flame sensor pin"), |ui| {
                    ui.add(egui::TextEdit::singleline(&mut k.flame_pin).hint_text(tr("optional, e.g. ^!PG12")).desired_width(220.0))
                        .on_hover_text(tr("A flame (IR) sensor module."))
                });
                let sensors: Vec<String> = facts
                    .as_ref()
                    .map(|f| {
                        f.sections
                            .keys()
                            .filter(|k| k.starts_with("temperature_sensor ") || k.starts_with("temperature_fan "))
                            .cloned()
                            .collect()
                    })
                    .unwrap_or_default();
                let lbl = ui.label(tr("Temperature limit"));
                ui.horizontal(|ui| {
                    let text = if k.watch_sensor.is_empty() { tr("None").to_string() } else { k.watch_sensor.clone() };
                    egui::ComboBox::from_id_salt("wiz-watch")
                        .selected_text(text)
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut k.watch_sensor, String::new(), tr("None"));
                            for s in &sensors {
                                ui.selectable_value(&mut k.watch_sensor, s.clone(), s);
                            }
                        })
                        .response
                        .labelled_by(lbl.id)
                        .on_hover_text(tr("A temperature sensor in the enclosure. Above the limit, Klipper turns the laser off and pauses."));
                    ui.add_enabled(!k.watch_sensor.is_empty(), DragValue::new(&mut k.watch_max_c).range(0.0..=150.0).suffix(" °C"));
                });
                ui.end_row();
            });
        },
    );
    if let Some(f) = &facts {
        if !f.outputs.is_empty() {
            group(
                ui,
                tr("Fans, lights and switches found on the printer"),
                tr("Tick the ones you want buttons for. Ones marked Auto switch on during jobs."),
                |ui| {
                    for o in &f.outputs {
                        let dev = o.to_device();
                        let mut have = w.draft.devices.iter().any(|d| d.control == dev.control);
                        let label =
                            format!("{}  ({}, {})", dev.name, tr(dev.kind.label()), o.section);
                        if ui.checkbox(&mut have, label).changed() {
                            if have {
                                w.draft.devices.push(dev);
                            } else {
                                w.draft.devices.retain(|d| d.control != o.control);
                            }
                        }
                    }
                },
            );
        }
    }
    let issues = w.issues();
    show_issues(ui, &issues, false);
    nav(
        ui,
        w,
        Step::Focus,
        Step::Review,
        tr("Next: review"),
        true,
        "",
    );
}

fn show_issues(ui: &mut Ui, issues: &[kl::Issue], all: bool) {
    for i in issues {
        if !all && i.level == Level::Info {
            continue;
        }
        let (tag, color) = match i.level {
            Level::Error => ("Fix", theme::danger()),
            Level::Warning => ("Note", theme::warn()),
            Level::Info => ("Info", theme::muted()),
        };
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(tag).strong().color(color));
            ui.label(RichText::new(&i.message).color(color));
        });
    }
}

fn review_step(app: &mut App, ui: &mut Ui) {
    let Some(w) = app.wizard.as_mut() else { return };
    // Remember which print-head sections laser mode turns off.
    if let (Some(k), Some(f)) = (w.draft.klipper.as_mut(), w.facts.as_ref()) {
        k.head_sections = if k.shared_pins {
            kl::shared::head_plan(k, f).off
        } else {
            Vec::new()
        };
    }
    let shared = w.draft.klipper.as_ref().is_some_and(|k| k.shared_pins);
    let issues = w.issues();
    let blocked = issues.iter().any(|i| i.level == Level::Error);
    let Some(cfg) = w.generated() else {
        w.step = Step::Connection;
        return;
    };
    show_issues(ui, &issues, true);
    if let Some(steps) = w.facts.as_ref().and_then(kl::manual_steps) {
        ui.add_space(6.0);
        ui.label(RichText::new(tr("One manual step")).strong());
        code_block(ui, &steps, 80.0);
    }
    ui.add_space(6.0);
    ui.label(RichText::new(format!("{} that will be written:", kl::CONFIG_FILE)).strong());
    code_block(ui, &cfg, 260.0);
    ui.add_space(6.0);
    let already = w.printer.as_ref().is_some_and(|p| {
        if shared {
            kl::shared::has_mode_include(&p.printer_cfg)
        } else {
            kl::has_include(&p.printer_cfg)
        }
    });
    if shared {
        ui.label(
            RichText::new(tr(
                "printer.cfg will include openlaser-mode.cfg (added at its end), which switches \
                 between printer mode and laser mode.",
            ))
            .color(theme::muted()),
        );
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(tr("Which head is fitted right now?")).strong());
            ui.radio_value(&mut w.laser_fitted, true, tr("Laser head"));
            ui.radio_value(&mut w.laser_fitted, false, tr("Print head"));
        });
        ui.label(
            RichText::new(tr(
                "Beamistry installs straight into the matching mode. With the wrong one, Klipper \
                 can't read the hotend temperature and stops (ADC out of range).",
            ))
            .color(theme::muted())
            .size(12.0),
        );
    } else if already {
        ui.label(
            RichText::new(tr("printer.cfg already includes openlaser.cfg.")).color(theme::muted()),
        );
    } else {
        ui.checkbox(
            &mut w.add_include,
            tr("Add [include openlaser.cfg] to printer.cfg"),
        );
    }
    ui.label(
        RichText::new(tr(
            "Installing backs up printer.cfg first, then restarts Klipper. If Klipper reports an \
             error, you can restore the backup with one click.",
        ))
        .color(theme::muted())
        .size(12.0),
    );
    ui.add_space(6.0);
    let mut save_file = false;
    ui.horizontal_wrapped(|ui| {
        if ui.button(tr("Back")).clicked() {
            w.step = Step::Safety;
        }
        let busy = w.task.is_some();
        if ui
            .add_enabled(
                !blocked && !busy,
                theme::primary_button(tr("Install on printer")),
            )
            .on_disabled_hover_text(tr("Fix the items marked Fix first"))
            .clicked()
        {
            let url = w.url();
            let add = w.add_include && !already;
            let current = w.printer.clone().expect("read before review");
            let shared_opts = w.draft.klipper.as_ref().filter(|k| k.shared_pins).map(|k| {
                beamistry_drivers::setup::SharedInstall {
                    frame_cfg: kl::frame::frame_config(k),
                    laser_now: w.laser_fitted,
                    head_sections: k.head_sections.clone(),
                }
            });
            w.installed_laser = shared_opts.as_ref().is_some_and(|o| o.laser_now);
            let text = cfg.clone();
            w.step = Step::Install;
            w.installed = None;
            w.state = None;
            w.checks = None;
            w.spawn(
                "Backing up, installing and restarting Klipper…",
                move || {
                    let run = || -> Result<_, beamistry_drivers::DriverError> {
                        let s = Setup::new(&url)?;
                        let installed = s.install(&text, add, shared_opts.as_ref(), &current)?;
                        let state = s.restart_and_wait(Duration::from_secs(45))?;
                        let printer_mode = shared_opts.as_ref().is_some_and(|o| !o.laser_now);
                        let checks = match (state.ready, printer_mode) {
                            (false, _) => Vec::new(),
                            (true, false) => s.verify()?,
                            (true, true) => vec![
                                ("Klipper accepted the configuration".to_string(), true),
                                (
                                    "Printer mode is on. When the laser head is fitted, switch to \
                                     laser mode on the Device page"
                                        .to_string(),
                                    true,
                                ),
                            ],
                        };
                        Ok((installed, state, checks))
                    };
                    TaskResult::Installed(run().map_err(|e| e.to_string()))
                },
            );
        }
        if ui
            .button(tr("Save file instead…"))
            .on_hover_text(tr("Install it yourself"))
            .clicked()
        {
            save_file = true;
        }
        if ui.button(tr("Copy")).clicked() {
            ui.ctx().copy_text(cfg.clone());
        }
    });
    if save_file {
        if let Some(path) = rfd::FileDialog::new()
            .set_file_name(kl::CONFIG_FILE)
            .save_file()
        {
            let _ = std::fs::write(path, &cfg);
        }
    }
}

fn code_block(ui: &mut Ui, text: &str, height: f32) {
    egui::Frame::new()
        .fill(theme::bg())
        .corner_radius(6)
        .inner_margin(8)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            egui::ScrollArea::vertical()
                .id_salt(height as i32)
                .min_scrolled_height(height)
                .max_height(height)
                .show(ui, |ui| {
                    ui.add(
                        egui::Label::new(RichText::new(text).monospace().size(11.5))
                            .selectable(true),
                    );
                });
        });
}

fn install_step(app: &mut App, ui: &mut Ui) {
    let Some(w) = app.wizard.as_mut() else { return };
    if w.task.is_some() {
        ui.label(tr(
            "Please wait. Klipper restarts, which takes a few seconds.",
        ));
        return;
    }
    match (&w.state, &w.checks) {
        (Some(state), Some(checks)) if state.ready => {
            ui.label(
                RichText::new(tr("Klipper restarted and is ready."))
                    .color(theme::ok())
                    .strong(),
            );
            for (name, ok) in checks {
                let (mark, color) = if *ok {
                    ("OK", theme::ok())
                } else {
                    ("Missing", theme::danger())
                };
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(mark).strong().color(color));
                    ui.label(name);
                });
            }
            let all_ok = checks.iter().all(|(_, ok)| *ok);
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(all_ok, theme::primary_button(tr("Finish")))
                    .clicked()
                {
                    w.step = Step::Done;
                }
                rollback_button(w, ui);
            });
        }
        (Some(state), _) => {
            ui.label(
                RichText::new(tf("Klipper is {} after the restart:", &[&state.state]))
                    .color(theme::danger())
                    .strong(),
            );
            if !state.message.is_empty() {
                code_block(ui, &state.message, 120.0);
            }
            let adc = state.message.to_lowercase().contains("adc out of range");
            let shared = w.draft.klipper.as_ref().is_some_and(|k| k.shared_pins);
            if adc && shared && !w.installed_laser {
                ui.label(
                    RichText::new(tr(
                        "The configuration is fine: Klipper stopped because it can't read the \
                         hotend temperature. That happens in printer mode while the laser head is \
                         fitted. Install in laser mode instead:",
                    ))
                    .color(theme::warn()),
                );
                if ui
                    .add(theme::primary_button(tr("Install in laser mode")))
                    .clicked()
                {
                    w.laser_fitted = true;
                    w.step = Step::Review;
                }
            } else if adc {
                ui.label(
                    RichText::new(tr(
                        "Klipper stopped because a temperature sensor reads out of range (usually \
                         an unplugged thermistor), not because of the laser config. If the laser \
                         head replaces the print head, go back and tick Swappable head.",
                    ))
                    .color(theme::warn()),
                );
            }
            ui.label(tr(
                "Check the pin names, then try again, or restore your previous configuration.",
            ));
            ui.horizontal_wrapped(|ui| {
                if ui.button(tr("Back to wiring")).clicked() {
                    w.step = Step::Laser;
                }
                rollback_button(w, ui);
            });
        }
        _ => {
            ui.horizontal_wrapped(|ui| {
                if ui.button(tr("Back to review")).clicked() {
                    w.step = Step::Review;
                }
                if w.installed.is_some() {
                    rollback_button(w, ui);
                }
            });
        }
    }
}

fn rollback_button(w: &mut Wizard, ui: &mut Ui) {
    let Some(installed) = w.installed.clone() else {
        return;
    };
    if ui
        .add(
            egui::Button::new(RichText::new(tr("Undo: restore backup")).color(Color32::WHITE))
                .fill(theme::danger()),
        )
        .clicked()
    {
        let url = w.url();
        w.spawn("Restoring your previous configuration…", move || {
            TaskResult::RolledBack(
                Setup::new(&url)
                    .and_then(|s| s.rollback(&installed))
                    .map_err(|e| e.to_string()),
            )
        });
    }
}

fn done_step(app: &mut App, ui: &mut Ui) {
    // The machine is saved as soon as it's ready, and from then on this page
    // follows the saved copy: the calibrations change it (bed, offsets...),
    // and the list shows what's done.
    let saved_at = app.wizard.as_ref().and_then(|w| w.index);
    match saved_at {
        Some(i) if i < app.settings.profiles.len() => {
            let p = app.settings.profiles[i].clone();
            if let Some(w) = app.wizard.as_mut() {
                w.draft = p;
            }
        }
        _ => {
            save(app);
            let i = app.settings.active_profile;
            if let Some(w) = app.wizard.as_mut() {
                w.index = Some(i);
            }
        }
    }
    let Some(w) = app.wizard.as_ref() else { return };
    ui.label(
        RichText::new(tf("{} is ready.", &[&w.draft.name]))
            .strong()
            .color(theme::ok()),
    );
    if !w.repaired.is_empty() {
        ui.label(
            RichText::new(tf(
                "Repaired {} (backed up first): an older version had hidden its SAVE_CONFIG values. Klipper was restarted.",
                &[&w.repaired.join(", ")],
            ))
            .color(theme::ok()),
        );
    }
    if w.adopted_partial {
        ui.label(
            RichText::new(tr(
                "Taken over from an older install: the pins were read from openlaser.cfg. Check them \
                 in Edit machine before the first job; focus height and Z settings start from defaults.",
            ))
            .color(theme::warn()),
        );
    }
    ui.add_space(6.0);
    ui.label(
        RichText::new(tr("Before the first real job"))
            .strong()
            .size(15.0),
    );
    ui.add(
        egui::Label::new(
            RichText::new(tr("These calibrations make jobs land in the right place at the right power. Do them in this order; each takes a few minutes, and you can come back to them any time from Settings › Machine."))
                .color(theme::muted()),
        )
        .wrap(),
    );
    ui.add_space(4.0);
    let draft = w.draft.clone();
    let start = crate::calib_list::show(&draft, ui);
    ui.add_space(6.0);
    let mut go_on = false;
    ui.horizontal_wrapped(|ui| {
        go_on = ui
            .add(theme::primary_button(tr("Use this machine and continue ›")))
            .clicked();
    });
    if let Some(c) = start {
        // The setup stays open on this page: do the next one when this
        // one is done.
        app.settings.active_profile = app
            .wizard
            .as_ref()
            .and_then(|w| w.index)
            .unwrap_or(app.settings.active_profile);
        if !app.is_connected() {
            app.connect();
        }
        c.open(app);
    } else if go_on {
        finish(app);
        workflow::go(app, Phase::Material);
    }
}

/// Saves the machine, closes the setup and connects to it.
fn finish(app: &mut App) {
    save(app);
    app.wizard = None;
    if !app.is_connected() {
        app.connect();
    }
}

/// The offsets drawn from above, so + and - are clear.
fn offsets_picture(ui: &mut egui::Ui, x: f64, y: f64, what: &str) {
    let w = ui.available_width().min(320.0);
    let (r, _) = ui.allocate_exact_size(vec2(w, 150.0), egui::Sense::hover());
    let p = ui.painter_at(r);
    p.rect_filled(r, 8.0, theme::bg().gamma_multiply(0.6));
    crate::illustrate::offsets_from_above(&p, r, x as f32, y as f32, what);
    ui.add(
        egui::Label::new(
            RichText::new(tr("Seen from above. Measure from the laser spot to the middle of the sensor: right and towards the back are plus, left and towards you are minus."))
                .size(11.5)
                .color(theme::muted()),
        )
        .wrap(),
    );
}
