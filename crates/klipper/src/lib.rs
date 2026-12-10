// SPDX-License-Identifier: AGPL-3.0-or-later
//! Klipper setup assistant: reads a printer's configuration, checks the
//! user's answers against it, and writes a ready-to-use `openlaser.cfg`.
//!
//! Everything here is pure: it works on the JSON Klipper reports through
//! Moonraker (`configfile.settings`) and on config text, so it is fully
//! testable without a printer. The network side lives in
//! `beamistry_drivers::moonraker::setup`.

use beamistry_core::{Device, DeviceControl, DeviceKind, KlipperSetup, LaserOutput, ZAxis};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

pub mod frame;
pub mod recover;
pub mod shared;

pub const CONFIG_FILE: &str = "openlaser.cfg";
pub const INCLUDE_LINE: &str = "[include openlaser.cfg]";

/// One pin used by the printer's existing config.
#[derive(Debug, Clone, PartialEq)]
pub struct PinUse {
    /// Normalised as `mcu:PIN`, upper case, without `^ ~ !` modifiers.
    pub pin: String,
    pub section: String,
}

/// How a pause or cancel will turn the laser off.
#[derive(Debug, Clone, PartialEq)]
pub enum PauseHooks {
    /// No PAUSE/RESUME/CANCEL_PRINT macros: Beamistry defines safe wrappers.
    Wrappers,
    /// Mainsail/Fluidd client macros. Beamistry hooks in through
    /// `_CLIENT_VARIABLE`. `user_defined` means the user already has their own
    /// `_CLIENT_VARIABLE` section, which then needs two lines added by hand
    /// unless `configured` is already true.
    ClientMacros {
        user_defined: bool,
        configured: bool,
    },
    /// Custom macros: the user must add one line to each. `pause_ok` and
    /// `cancel_ok` say whether that is already done.
    Manual { pause_ok: bool, cancel_ok: bool },
}

/// What the assistant learned about the printer.
#[derive(Debug, Clone, PartialEq)]
pub struct PrinterFacts {
    pub kinematics: Option<String>,
    /// Travel limits in mm: (x_min, y_min, x_max, y_max).
    pub travel: Option<(f64, f64, f64, f64)>,
    pub z_max: Option<f64>,
    pub mcus: Vec<String>,
    pub used_pins: Vec<PinUse>,
    /// Lower-case macro names, e.g. `m3`, `pause`.
    pub macros: BTreeSet<String>,
    pub has_pause_resume: bool,
    pub has_virtual_sdcard: bool,
    pub has_probe: bool,
    pub has_toolchanger: bool,
    /// Tool numbers found (`[tool Tn]` sections or `Tn` macros).
    pub tools: Vec<u32>,
    /// `fan_generic` names, usable as exhaust fan.
    pub generic_fans: Vec<String>,
    /// A Beamistry config is already installed.
    pub already_installed: bool,
    /// Laser commands defined by something other tha Beamistry.
    pub conflicting_macros: Vec<String>,
    pub pause_hooks: PauseHooks,
    /// Fans, pins and LEDs the app could offer buttons for.
    pub outputs: Vec<DetectedOutput>,
    /// Every section with its options as text (lower-case names).
    pub sections: BTreeMap<String, BTreeMap<String, String>>,
}

/// A controllable output found in the printer's config.
#[derive(Debug, Clone, PartialEq)]
pub struct DetectedOutput {
    /// Section name as written, e.g. `fan_generic nevermore`.
    pub section: String,
    pub control: DeviceControl,
    pub suggested_kind: DeviceKind,
}

impl DetectedOutput {
    /// A device for this output, with a readable name.
    pub fn to_device(&self) -> Device {
        let name = match &self.control {
            DeviceControl::KlipperPartFan => "Part cooling fan".to_string(),
            DeviceControl::KlipperFan { name }
            | DeviceControl::KlipperPin { name, .. }
            | DeviceControl::KlipperLed { name } => title_case(name),
            _ => self.section.clone(),
        };
        Device {
            name,
            kind: self.suggested_kind,
            control: self.control.clone(),
            during_job: matches!(self.suggested_kind, DeviceKind::Exhaust | DeviceKind::Light),
            job_level: 1.0,
        }
    }
}

fn title_case(s: &str) -> String {
    s.split(['_', ' ', '-'])
        .filter(|w| !w.is_empty())
        .map(|w| {
            let mut c = w.chars();
            c.next().map_or(String::new(), |f| {
                f.to_uppercase().collect::<String>() + c.as_str()
            })
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn guess_kind(name: &str, default: DeviceKind) -> DeviceKind {
    let n = name.to_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| n.contains(w));
    if has(&[
        "light",
        "lamp",
        "led",
        "neopixel",
        "caselight",
        "chamber_led",
    ]) {
        DeviceKind::Light
    } else if has(&[
        "exhaust",
        "nevermore",
        "filter",
        "vent",
        "extract",
        "bentobox",
    ]) {
        DeviceKind::Exhaust
    } else if has(&["air", "pump", "compressor"]) {
        DeviceKind::AirAssist
    } else {
        default
    }
}

impl PrinterFacts {
    /// Work area from the travel limits, if known.
    pub fn bed_size(&self) -> Option<(f64, f64)> {
        self.travel.map(|(x0, y0, x1, y1)| (x1 - x0, y1 - y0))
    }

    /// The section that already uses `pin`, ignoring Beamistry's own sections.
    pub fn pin_owner(&self, pin: &str) -> Option<&str> {
        let want = normalize_pin(pin)?;
        self.used_pins
            .iter()
            .find(|u| u.pin == want && !u.section.contains("openlaser"))
            .map(|u| u.section.as_str())
    }
}

/// Normalises a pin to `mcu:PIN`. Returns `None` for virtual pins and empty input.
pub fn normalize_pin(raw: &str) -> Option<String> {
    let s: String = raw
        .trim()
        .trim_start_matches(['^', '~', '!', ' '])
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect();
    if s.is_empty() || s.contains("virtual_endstop") {
        return None;
    }
    let s = s.trim_start_matches(['^', '~', '!']);
    let (mcu, pin) = match s.split_once(':') {
        Some((m, p)) => (m.to_lowercase(), p.trim_start_matches(['^', '~', '!'])),
        None => ("mcu".to_string(), s),
    };
    if pin.is_empty() {
        return None;
    }
    Some(format!("{mcu}:{}", pin.to_uppercase()))
}

fn sections(settings: &Value) -> Vec<(String, &serde_json::Map<String, Value>)> {
    settings
        .as_object()
        .map(|o| {
            o.iter()
                .filter_map(|(k, v)| v.as_object().map(|m| (k.to_lowercase(), m)))
                .collect()
        })
        .unwrap_or_default()
}

fn get<'a>(m: &'a serde_json::Map<String, Value>, key: &str) -> Option<&'a Value> {
    m.iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(key))
        .map(|(_, v)| v)
}

fn as_text(v: Option<&Value>) -> String {
    match v {
        Some(Value::String(s)) => s.clone(),
        Some(v @ (Value::Number(_) | Value::Bool(_))) => v.to_string(),
        _ => String::new(),
    }
}

/// Reads `configfile.settings` (and optionally `toolhead`) as reported by Klipper.
pub fn analyse(settings: &Value, toolhead: Option<&Value>) -> PrinterFacts {
    let secs = sections(settings);
    let has = |name: &str| secs.iter().any(|(k, _)| k == name);
    let sec = |name: &str| secs.iter().find(|(k, _)| k == name).map(|(_, m)| *m);

    let kinematics = sec("printer")
        .map(|m| as_text(get(m, "kinematics")))
        .filter(|s| !s.is_empty());

    let num = |m: Option<&serde_json::Map<String, Value>>, key: &str| {
        m.and_then(|m| get(m, key)).and_then(|v| {
            v.as_f64()
                .or_else(|| v.as_str().and_then(|s| s.trim().parse().ok()))
        })
    };
    // Prefer the live toolhead limits; fall back to the stepper sections.
    let travel = toolhead
        .and_then(|t| {
            let max = t.get("axis_maximum")?.as_array()?;
            let min = t.get("axis_minimum")?.as_array()?;
            Some((
                min.first()?.as_f64()?,
                min.get(1)?.as_f64()?,
                max.first()?.as_f64()?,
                max.get(1)?.as_f64()?,
            ))
        })
        .or_else(|| {
            let (x, y) = (sec("stepper_x"), sec("stepper_y"));
            Some((
                num(x, "position_min").unwrap_or(0.0),
                num(y, "position_min").unwrap_or(0.0),
                num(x, "position_max")?,
                num(y, "position_max")?,
            ))
        });
    let z_max = toolhead
        .and_then(|t| t.get("axis_maximum")?.as_array()?.get(2)?.as_f64())
        .or_else(|| num(sec("stepper_z"), "position_max"));

    let mut mcus = Vec::new();
    let mut used_pins = Vec::new();
    let mut macros = BTreeSet::new();
    let mut tools = BTreeSet::new();
    let mut generic_fans = Vec::new();
    let mut outputs = Vec::new();
    for (name, m) in &secs {
        if name == "mcu" {
            mcus.push("mcu".to_string());
        } else if let Some(n) = name.strip_prefix("mcu ") {
            mcus.push(n.trim().to_string());
        }
        if let Some(n) = name.strip_prefix("gcode_macro ") {
            let n = n.trim().to_lowercase();
            if let Some(t) = n.strip_prefix('t').and_then(|d| d.parse::<u32>().ok()) {
                tools.insert(t);
            }
            macros.insert(n);
        }
        if let Some(n) = name.strip_prefix("tool ") {
            let from_name = n.trim().trim_start_matches(['t', 'T']).parse::<u32>().ok();
            let from_key = num(Some(m), "tool_number").map(|v| v as u32);
            if let Some(t) = from_key.or(from_name) {
                tools.insert(t);
            }
        }
        if let Some(n) = name.strip_prefix("fan_generic ") {
            generic_fans.push(n.trim().to_string());
            outputs.push(DetectedOutput {
                section: name.clone(),
                control: DeviceControl::KlipperFan {
                    name: n.trim().to_string(),
                },
                suggested_kind: guess_kind(n, DeviceKind::Fan),
            });
        } else if name == "fan" {
            outputs.push(DetectedOutput {
                section: name.clone(),
                control: DeviceControl::KlipperPartFan,
                suggested_kind: DeviceKind::Fan,
            });
        } else if let Some(n) = name.strip_prefix("output_pin ") {
            let n = n.trim();
            if !n.starts_with("openlaser") {
                let pwm = get(m, "pwm").is_some_and(|v| {
                    v.as_bool() == Some(true) || as_text(Some(v)).eq_ignore_ascii_case("true")
                });
                outputs.push(DetectedOutput {
                    section: name.clone(),
                    control: DeviceControl::KlipperPin {
                        name: n.to_string(),
                        pwm,
                    },
                    suggested_kind: guess_kind(n, DeviceKind::Relay),
                });
            }
        } else if let Some((kind, n)) = name.split_once(' ') {
            if matches!(kind, "led" | "neopixel" | "dotstar" | "pca9533" | "pca9632") {
                outputs.push(DetectedOutput {
                    section: name.clone(),
                    control: DeviceControl::KlipperLed {
                        name: n.trim().to_string(),
                    },
                    suggested_kind: DeviceKind::Light,
                });
            }
        }
        for (key, value) in m.iter() {
            let key = key.to_lowercase();
            if key == "pin" || key.ends_with("_pin") || key == "pins" {
                for raw in as_text(Some(value)).split(',') {
                    if let Some(pin) = normalize_pin(raw) {
                        used_pins.push(PinUse {
                            pin,
                            section: name.clone(),
                        });
                    }
                }
            }
        }
    }

    // A macro's gcode plus its description: Beamistry's own macros say so in either.
    let macro_text = |name: &str| {
        sec(&format!("gcode_macro {name}"))
            .map(|m| {
                format!(
                    "{}\n{}",
                    as_text(get(m, "gcode")),
                    as_text(get(m, "description"))
                )
                .to_lowercase()
            })
            .unwrap_or_default()
    };
    let already_installed =
        has(LaserOutput::PwmTool.section()) || has(LaserOutput::OutputPin.section());
    // Ours: they call OPENLASER_* macros, or say Beamistry (OpenLaser
    // before the rename) in their description.
    let ours = |name: &str| {
        let t = macro_text(name);
        t.contains("openlaser") || t.contains("beamistry")
    };
    let conflicting_macros: Vec<String> = ["m3", "m4", "m5"]
        .iter()
        .filter(|m| macros.contains(**m) && !ours(m))
        .map(|m| m.to_uppercase())
        .collect();

    // How will PAUSE and CANCEL_PRINT turn the laser off?
    let defines = |name: &str| macros.contains(name) && !ours(name);
    let client = sec("gcode_macro pause")
        .map(|m| as_text(get(m, "rename_existing")).eq_ignore_ascii_case("pause_base"))
        .unwrap_or(false);
    let pause_hooks = if !defines("pause") && !defines("cancel_print") && !defines("resume") {
        PauseHooks::Wrappers
    } else if client {
        let cv = sec("gcode_macro _client_variable");
        let configured = cv.is_some_and(|m| {
            as_text(get(m, "variable_user_pause_macro"))
                .to_lowercase()
                .contains("openlaser")
                && as_text(get(m, "variable_user_cancel_macro"))
                    .to_lowercase()
                    .contains("openlaser")
        });
        // A _CLIENT_VARIABLE written by Beamistry itself is not the user's.
        let user_defined = cv.is_some() && !ours("_client_variable");
        PauseHooks::ClientMacros {
            user_defined,
            configured,
        }
    } else {
        let ok = |name: &str| !defines(name) || macro_text(name).contains("_openlaser_safe_off");
        PauseHooks::Manual {
            pause_ok: ok("pause"),
            cancel_ok: ok("cancel_print"),
        }
    };

    PrinterFacts {
        kinematics,
        travel,
        z_max,
        mcus,
        used_pins,
        has_pause_resume: has("pause_resume"),
        has_virtual_sdcard: has("virtual_sdcard"),
        has_probe: secs.iter().any(|(k, _)| {
            k == "probe"
                || k == "bltouch"
                || k.starts_with("probe_eddy_current")
                || k.starts_with("beacon")
                || k.starts_with("cartographer")
                || k == "tool_probe_endstop"
        }),
        has_toolchanger: has("toolchanger") || secs.iter().any(|(k, _)| k.starts_with("tool ")),
        tools: tools.into_iter().collect(),
        generic_fans,
        already_installed,
        conflicting_macros,
        macros,
        pause_hooks,
        outputs,
        sections: secs
            .iter()
            .map(|(k, m)| {
                let opts = m
                    .iter()
                    .map(|(ok, ov)| (ok.to_lowercase(), as_text(Some(ov))))
                    .collect();
                (k.clone(), opts)
            })
            .collect(),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    Info,
    Warning,
    /// Must be fixed before installing.
    Error,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Issue {
    pub level: Level,
    pub message: String,
}

fn issue(level: Level, message: impl Into<String>) -> Issue {
    Issue {
        level,
        message: message.into(),
    }
}

/// Checks the answers against the printer. Errors block installing.
pub fn validate(setup: &KlipperSetup, z: &ZAxis, facts: &PrinterFacts) -> Vec<Issue> {
    let mut out = Vec::new();
    if setup.laser_pin.trim().is_empty() {
        out.push(issue(
            Level::Error,
            "Choose the pin the laser's PWM (TTL) wire is connected to.",
        ));
    } else if normalize_pin(&setup.laser_pin).is_none() {
        out.push(issue(
            Level::Error,
            format!("'{}' is not a valid pin name.", setup.laser_pin),
        ));
    }
    let mut check_pin = |label: &str, pin: &str| {
        if pin.trim().is_empty() {
            return;
        }
        if let Some(owner) = facts.pin_owner(pin) {
            if setup.shared_pins
                && shared::head_plan(setup, facts)
                    .off
                    .iter()
                    .any(|o| o == owner)
            {
                return; // turned off in laser mode: listed below
            }
            out.push(issue(
                Level::Error,
                format!(
                    "The {label} pin {pin} is already used by [{owner}]. If the laser is wired to \
                     that output, comment out or delete that section first."
                ),
            ));
        }
        let mcu = normalize_pin(pin).and_then(|p| p.split_once(':').map(|(m, _)| m.to_string()));
        if let Some(m) = mcu {
            if !facts.mcus.is_empty() && !facts.mcus.iter().any(|x| x.eq_ignore_ascii_case(&m)) {
                out.push(issue(
                    Level::Error,
                    format!("The {label} pin {pin} refers to an MCU named '{m}' that the printer doesn't have."),
                ));
            }
        }
    };
    check_pin("laser", &setup.laser_pin);
    check_pin("air assist", &setup.air_assist_pin);
    check_pin("door switch", &setup.door_pin);
    check_pin("flame sensor", &setup.flame_pin);
    check_pin("laser power", &setup.power_pin);

    let pins: Vec<_> = [
        &setup.laser_pin,
        &setup.air_assist_pin,
        &setup.door_pin,
        &setup.power_pin,
        &setup.flame_pin,
    ]
    .iter()
    .filter_map(|p| normalize_pin(p))
    .collect();
    let unique: BTreeSet<_> = pins.iter().collect();
    if unique.len() != pins.len() {
        out.push(issue(
            Level::Error,
            "The laser signal, laser power, air assist, door switch and flame sensor must all use different pins.",
        ));
    }

    if setup.shared_pins {
        let plan = shared::head_plan(setup, facts);
        if plan.off.is_empty() {
            out.push(issue(
                Level::Info,
                "Swappable head: none of the laser's pins are used by the print head, so no mode \
                 switching is needed. You can untick the option.",
            ));
        } else {
            out.push(issue(
                Level::Info,
                format!(
                    "Swappable head: in laser mode Beamistry turns these off, and turns them \
                     back on in printer mode: {}. Switch modes from the Device page after swapping \
                     the head. SAVE_CONFIG is blocked in laser mode so saved values can't be lost.",
                    plan.off
                        .iter()
                        .map(|s| shared::describe_off(s))
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
            ));
        }
        if setup.clean_laser {
            out.push(issue(
                Level::Info,
                "Clean laser mode: only the boards, motors and drivers, input shaping and your macros \
                 stay on in laser mode. Everything that is only for printing (extruder, fans, bed \
                 mesh, filament sensors, levelling) is off until printer mode.",
            ));
        }
        if !setup.laser_bed && facts.sections.contains_key("heater_bed") {
            out.push(issue(
                Level::Info,
                "The heated bed is off in laser mode (heater, its checks and its fan).",
            ));
        }
        if setup.frame.as_ref().is_none_or(|f| !f.complete()) {
            out.push(issue(
                Level::Info,
                "After installing, run the bed guide (Tools › Bed and axes) in laser mode: it measures \
                 how far the head really goes and puts X 0 Y 0 on the bed's front-left corner.",
            ));
        }
        for (error, message) in shared::z_homing_issues(setup, facts) {
            out.push(issue(
                if error { Level::Error } else { Level::Info },
                message,
            ));
        }
        for m in &plan.mentions {
            out.push(issue(
                Level::Info,
                format!(
                    "In laser mode, [{}] {} becomes \"{}\" (the turned-off parts are left out).",
                    m.section,
                    m.key,
                    if m.remaining.is_empty() {
                        "none".to_string()
                    } else {
                        m.remaining.join(", ")
                    }
                ),
            ));
        }
    }

    // Laser power on a heater (or other) output.
    let has_power = !setup.power_pin.trim().is_empty();
    if has_power {
        if let Some(owner) = facts.pin_owner(&setup.power_pin) {
            if is_heater(owner) && !setup.shared_pins {
                out.push(issue(
                    Level::Error,
                    format!(
                        "{} is the heater output of [{owner}]. If the laser head replaces the print \
                         head on the same connector (Hermit Crab and similar), tick \"Swappable head\": \
                         Beamistry then switches between printer and laser mode. Otherwise one output \
                         can't do two jobs: comment out [{owner}] first.",
                        setup.power_pin.trim()
                    ),
                ));
            }
        }
        out.push(issue(
            Level::Info,
            "Laser power: the output turns on at the start of each job and off at the end, on pause, \
             cancel, door opening and any Klipper error. Heater outputs switch the negative (-) wire \
             and are fused: check the laser module's current is within the output's rating.",
        ));
        if !(0.0..=10.0).contains(&setup.power_delay_s) {
            out.push(issue(
                Level::Error,
                "The power-on delay must be between 0 and 10 seconds.",
            ));
        }
    }
    let inverted = setup.inverted || setup.laser_pin.trim().starts_with('!');
    if inverted {
        out.push(issue(
            if has_power { Level::Info } else { Level::Warning },
            if has_power {
                "Inverted laser signal: the laser has no power while the board starts, because the \
                 power output is off until a job starts. Good."
            } else {
                "An inverted (active-low) laser can fire while the board starts up or restarts, \
                 before Klipper controls the pin. Switch the laser's power with a board output \
                 (Laser power, above), or fit a pull-up resistor on the signal wire. Never leave the \
                 laser powered and unattended."
            },
        ));
    }
    if setup.output == LaserOutput::OutputPin {
        out.push(issue(
            Level::Warning,
            "Compatibility mode: Klipper can change the laser power only about 10 times a second, so \
             images and fills engrave badly. Use it only if your Klipper is older than 2024 and \
             can't be updated.",
        ));
    }

    if !(1.0..=20_000.0).contains(&setup.pwm_hz) {
        out.push(issue(
            Level::Error,
            "PWM frequency must be between 1 Hz and 20 kHz.",
        ));
    } else if setup.pwm_hz > 100.0 && !setup.hardware_pwm {
        out.push(issue(
            Level::Warning,
            "Software PWM above 100 Hz loads the MCU. If Klipper reports 'Timer too close', lower \
             the frequency or turn on hardware PWM (only on pins that support it).",
        ));
    }
    if !setup.exhaust_fan.is_empty() && !facts.generic_fans.iter().any(|f| f == &setup.exhaust_fan)
    {
        out.push(issue(
            Level::Error,
            format!(
                "There is no [fan_generic {}] on this printer.",
                setup.exhaust_fan
            ),
        ));
    }
    for m in &facts.conflicting_macros {
        out.push(issue(
            Level::Error,
            format!(
                "Your config already defines {m}. Beamistry needs M3, M4 and M5 for the laser: \
                 remove or rename yours first."
            ),
        ));
    }
    if !facts.has_virtual_sdcard {
        out.push(issue(
            Level::Error,
            "[virtual_sdcard] is missing. Moonraker needs it to run uploaded jobs.",
        ));
    }
    if facts.has_toolchanger && setup.laser_tool.is_none() {
        out.push(issue(
            Level::Warning,
            "This is a toolchanger: choose the laser's tool number so Beamistry can pick it up.",
        ));
    }
    if let Some(t) = setup.laser_tool {
        if !facts.tools.is_empty() && !facts.tools.contains(&t) {
            out.push(issue(
                Level::Warning,
                format!("No tool T{t} was found in the config."),
            ));
        }
    }
    if z.auto_focus {
        if z.focus_height_mm <= 0.0 {
            out.push(issue(
                Level::Error,
                "Enter the Z height at which the laser is focused on the bed.",
            ));
        } else if facts.z_max.is_some_and(|max| z.focus_height_mm > max) {
            out.push(issue(
                Level::Error,
                "The focus height is above the Z axis maximum.",
            ));
        }
    }
    match &facts.pause_hooks {
        PauseHooks::ClientMacros {
            user_defined: true,
            configured: false,
        } => out.push(issue(
            Level::Warning,
            "Pausing from Mainsail or Fluidd won't turn the laser off until you add two lines to \
             your _CLIENT_VARIABLE macro (shown on the next step). Beamistry's own Pause and Stop \
             buttons are safe either way.",
        )),
        PauseHooks::Manual { pause_ok, cancel_ok } if !(*pause_ok && *cancel_ok) => out.push(issue(
            Level::Warning,
            "You have custom PAUSE or CANCEL_PRINT macros. Add `_OPENLASER_SAFE_OFF` as their first \
             line so they turn the laser off. Beamistry's own Pause and Stop buttons are safe either way.",
        )),
        _ => {}
    }
    if facts.already_installed {
        out.push(issue(
            Level::Info,
            "A Beamistry config is already installed. Installing updates it.",
        ));
    }
    out
}

fn is_heater(section: &str) -> bool {
    let s = section.to_lowercase();
    s.starts_with("extruder") || s.starts_with("heater_generic") || s == "heater_bed"
}

/// The laser pin as written in the config: one leading `!` when inverted.
fn laser_pin_spec(setup: &KlipperSetup) -> String {
    let raw = setup.laser_pin.trim();
    let bare = raw.trim_start_matches('!');
    if setup.inverted || raw.starts_with('!') {
        format!("!{bare}")
    } else {
        bare.to_string()
    }
}

/// Lines the user must add by hand, if any (shown with a copy button).
pub fn manual_steps(facts: &PrinterFacts) -> Option<String> {
    match &facts.pause_hooks {
        PauseHooks::ClientMacros {
            user_defined: true,
            configured: false,
        } => Some(
            "# In your [gcode_macro _CLIENT_VARIABLE] section, set:\n\
             variable_user_pause_macro : \"_OPENLASER_SAFE_OFF\"\n\
             variable_user_cancel_macro: \"_OPENLASER_SAFE_OFF\""
                .into(),
        ),
        PauseHooks::Manual {
            pause_ok,
            cancel_ok,
        } if !(*pause_ok && *cancel_ok) => Some(
            "# Add this as the first line of the gcode: in your PAUSE and CANCEL_PRINT macros:\n\
             _OPENLASER_SAFE_OFF"
                .into(),
        ),
        _ => None,
    }
}

/// Writes `openlaser.cfg`.
/// Macros for a probe (BLTouch or similar) on the laser head: touch the
/// material and focus on it, or report the trigger height for calibration.
///
/// Klipper renders a macro's template before running any of it, so the
/// probe result is read by a second macro that runs after `PROBE`.
fn probe_macros(w: &mut String, z: &ZAxis) {
    let offset = z.probe_offset_mm.unwrap_or(0.0);
    let go_over = |w: &mut String| {
        let _ = writeln!(w, "  {{% set cfg = printer.configfile.settings %}}");
        let _ = writeln!(
            w,
            "  {{% set pr = cfg.bltouch if 'bltouch' in cfg else cfg.probe if 'probe' in cfg else none %}}"
        );
        let _ = writeln!(w, "  {{% if pr is none %}}");
        let _ = writeln!(
            w,
            "    {{action_raise_error(\"Beamistry: no [bltouch] or [probe] section in printer.cfg\")}}"
        );
        let _ = writeln!(w, "  {{% endif %}}");
        let _ = writeln!(
            w,
            "  {{% set x = params.X|default(printer.toolhead.position.x)|float %}}"
        );
        let _ = writeln!(
            w,
            "  {{% set y = params.Y|default(printer.toolhead.position.y)|float %}}"
        );
        let _ = writeln!(w, "  G90");
        let _ = writeln!(
            w,
            "  G0 X{{x - pr.x_offset}} Y{{y - pr.y_offset}} F6000 ; probe over the point"
        );
        let _ = writeln!(w, "  PROBE");
    };
    let _ = writeln!(w, "[gcode_macro OPENLASER_PROBE_FOCUS]");
    let _ = writeln!(
        w,
        "description: Beamistry: touch the material with the probe at X, Y and focus on it. OFFSET=focus minus probe trigger height"
    );
    let _ = writeln!(w, "gcode:");
    go_over(w);
    let _ = writeln!(
        w,
        "  _OPENLASER_PROBE_FOCUS_Z OFFSET={{params.OFFSET|default({offset:.3})}}"
    );
    let _ = writeln!(w);
    let _ = writeln!(w, "[gcode_macro _OPENLASER_PROBE_FOCUS_Z]");
    let _ = writeln!(w, "gcode:");
    let _ = writeln!(w, "  {{% set z = printer.probe.last_z_result|float %}}");
    let _ = writeln!(w, "  RESPOND MSG=\"OPENLASER_PROBE_Z={{z}}\"");
    let _ = writeln!(w, "  G90");
    let _ = writeln!(
        w,
        "  G0 Z{{z + params.OFFSET|float}} F{:.0} ; focus on the surface",
        z.feed_mm_min
    );
    let _ = writeln!(w);
    let _ = writeln!(w, "[gcode_macro OPENLASER_PROBE_REPORT]");
    let _ = writeln!(
        w,
        "description: Beamistry: probe at X, Y and report the trigger height (calibration)"
    );
    let _ = writeln!(w, "gcode:");
    go_over(w);
    let _ = writeln!(w, "  _OPENLASER_PROBE_SAY");
    let _ = writeln!(w);
    let _ = writeln!(w, "[gcode_macro _OPENLASER_PROBE_SAY]");
    let _ = writeln!(w, "gcode:");
    let _ = writeln!(
        w,
        "  RESPOND MSG=\"OPENLASER_PROBE_Z={{printer.probe.last_z_result}}\""
    );
    let _ = writeln!(w);
}

pub fn generate(setup: &KlipperSetup, z: &ZAxis, facts: &PrinterFacts, version: &str) -> String {
    let mut c = String::new();
    let w = &mut c;
    let pin = |p: &str| p.trim().to_string();
    let _ = writeln!(w, "# Beamistry laser support for Klipper");
    let _ = writeln!(
        w,
        "# This file ADDS the laser to your printer's config. It is not a printer config"
    );
    let _ = writeln!(w, "# on its own: never use it instead of printer.cfg.");
    let _ = writeln!(
        w,
        "# Generated by Beamistry {version}. Re-run the setup assistant to change it;"
    );
    let _ = writeln!(
        w,
        "# hand edits are overwritten. Put your own additions in another file."
    );
    // The answers, so another computer (or a later setup) can take the
    // printer over without installing again.
    let _ = writeln!(w, "{}", recover::setup_line(setup, z));
    let _ = writeln!(w, "#");
    let _ = writeln!(
        w,
        "# SAFETY: shutdown_value 0 turns the laser off on any Klipper error."
    );
    let _ = writeln!(
        w,
        "# Every way a job can stop (end, pause, cancel, door) calls _OPENLASER_SAFE_OFF."
    );
    let _ = writeln!(w);

    let power = !setup.power_pin.trim().is_empty();
    if setup.output == LaserOutput::PwmTool {
        let _ = writeln!(
            w,
            "# pwm_tool: power changes are timed with the moves (needed for engraving)."
        );
    } else {
        let _ = writeln!(
            w,
            "# Compatibility mode: output_pin changes at most ~10 times a second."
        );
    }
    let _ = writeln!(w, "[{}]", setup.output.section());
    let _ = writeln!(w, "pin: {}", laser_pin_spec(setup));
    if setup.output == LaserOutput::OutputPin {
        let _ = writeln!(w, "pwm: True");
    }
    if setup.hardware_pwm {
        let _ = writeln!(w, "hardware_pwm: True");
    }
    let _ = writeln!(w, "cycle_time: {:.6}", 1.0 / setup.pwm_hz.max(1.0));
    let _ = writeln!(w, "value: 0");
    let _ = writeln!(w, "shutdown_value: 0");
    if setup.output == LaserOutput::PwmTool {
        let _ = writeln!(
            w,
            "# If the host stops answering, the board turns the laser off within {} s.",
            shared::MCU_DURATION
        );
        let _ = writeln!(w, "maximum_mcu_duration: {}", shared::MCU_DURATION);
    }
    let _ = writeln!(w);

    if power {
        let _ = writeln!(
            w,
            "# Laser power supply: on only during jobs, off on any error."
        );
        let _ = writeln!(w, "[output_pin openlaser_power]");
        let _ = writeln!(w, "pin: {}", pin(&setup.power_pin));
        let _ = writeln!(w, "value: 0");
        let _ = writeln!(w, "shutdown_value: 0");
        let _ = writeln!(w);
        let _ = writeln!(w, "[gcode_macro _OPENLASER_POWER_ON]");
        let _ = writeln!(
            w,
            "description: Beamistry: laser power on, then wait for the driver"
        );
        let _ = writeln!(w, "gcode:");
        let _ = writeln!(w, "  SET_PIN PIN=openlaser_laser VALUE=0");
        let _ = writeln!(w, "  SET_PIN PIN=openlaser_power VALUE=1");
        let _ = writeln!(
            w,
            "  G4 P{}",
            (setup.power_delay_s.clamp(0.0, 10.0) * 1000.0).round()
        );
        let _ = writeln!(w);
    }
    if setup.shared_pins {
        let ov = shared::overrides(&shared::head_plan(setup, facts));
        if !ov.is_empty() {
            let _ = write!(w, "{ov}");
        }
        let zh = shared::z_homing_config(setup, facts);
        if !zh.is_empty() {
            let _ = write!(w, "{zh}");
        }
        let _ = writeln!(
            w,
            "# Laser mode on a swappable head: the print head's sections are off, so"
        );
        let _ = writeln!(
            w,
            "# SAVE_CONFIG would drop their saved values. Switch back to printer mode first."
        );
        let _ = writeln!(w, "[gcode_macro SAVE_CONFIG]");
        let _ = writeln!(w, "description: Beamistry: blocked in laser mode");
        let _ = writeln!(w, "rename_existing: _OPENLASER_SAVE_CONFIG_BASE");
        let _ = writeln!(w, "gcode:");
        let _ = writeln!(
            w,
            "  {{action_raise_error(\"Beamistry: SAVE_CONFIG is off in laser mode. Switch to printer mode in Beamistry first, then save.\")}}"
        );
        let _ = writeln!(w);
    }
    let _ = writeln!(w, "[gcode_macro OPENLASER_POWER]");
    let _ = writeln!(
        w,
        "description: Beamistry: laser power supply on or off. STATE=1 or 0"
    );
    let _ = writeln!(w, "gcode:");
    let _ = writeln!(w, "  {{% if params.STATE|default(0)|int == 1 %}}");
    if power {
        let _ = writeln!(w, "    _OPENLASER_POWER_ON");
    } else {
        let _ = writeln!(
            w,
            "    {{action_respond_info(\"Beamistry: the laser is always powered\")}}"
        );
    }
    let _ = writeln!(w, "  {{% else %}}");
    let _ = writeln!(w, "    _OPENLASER_SAFE_OFF");
    let _ = writeln!(w, "  {{% endif %}}");
    let _ = writeln!(w);

    if !setup.air_assist_pin.trim().is_empty() {
        let _ = writeln!(w, "[output_pin openlaser_air]");
        let _ = writeln!(w, "pin: {}", pin(&setup.air_assist_pin));
        let _ = writeln!(w, "value: 0");
        let _ = writeln!(w, "shutdown_value: 0");
        let _ = writeln!(w);
    }

    if !setup.door_pin.trim().is_empty() {
        let _ = writeln!(
            w,
            "# Opening the door turns the laser off and pauses the job."
        );
        let _ = writeln!(w, "[gcode_button openlaser_door]");
        let _ = writeln!(w, "pin: {}", pin(&setup.door_pin));
        let _ = writeln!(w, "press_gcode:");
        let _ = writeln!(w, "  _OPENLASER_SAFE_OFF");
        let _ = writeln!(w, "  {{% if printer.print_stats.state == \"printing\" %}}");
        let _ = writeln!(w, "    PAUSE");
        let _ = writeln!(w, "  {{% endif %}}");
        let _ = writeln!(w);
    }

    if !setup.flame_pin.trim().is_empty() {
        let _ = writeln!(
            w,
            "# A flame sensor: fire turns the laser off and pauses the job."
        );
        let _ = writeln!(w, "[gcode_button openlaser_flame]");
        let _ = writeln!(w, "pin: {}", pin(&setup.flame_pin));
        let _ = writeln!(w, "press_gcode:");
        let _ = writeln!(w, "  _OPENLASER_ALARM REASON=\"flame sensor\"");
        let _ = writeln!(w);
    }
    let sensor = setup.watch_sensor.trim();
    if !sensor.is_empty() && setup.watch_max_c > 0.0 {
        let _ = writeln!(
            w,
            "# Watches {sensor} once a second while a job runs: above {:.0} °C the laser goes off and the job pauses.",
            setup.watch_max_c
        );
        let _ = writeln!(w, "[delayed_gcode _openlaser_watch]");
        let _ = writeln!(w, "initial_duration: 5");
        let _ = writeln!(w, "gcode:");
        let _ = writeln!(
            w,
            "  {{% set t = printer[\"{sensor}\"].temperature|float %}}"
        );
        let _ = writeln!(
            w,
            "  {{% if printer.print_stats.state == \"printing\" and t > {:.1} %}}",
            setup.watch_max_c
        );
        let _ = writeln!(
            w,
            "    _OPENLASER_ALARM REASON=\"{sensor} at {{t|round(1)}} C\""
        );
        let _ = writeln!(w, "  {{% endif %}}");
        let _ = writeln!(w, "  UPDATE_DELAYED_GCODE ID=_openlaser_watch DURATION=1");
        let _ = writeln!(w);
    }
    if !setup.flame_pin.trim().is_empty() || (!sensor.is_empty() && setup.watch_max_c > 0.0) {
        let _ = writeln!(w, "[gcode_macro _OPENLASER_ALARM]");
        let _ = writeln!(w, "description: Beamistry: a safety sensor tripped");
        let _ = writeln!(w, "gcode:");
        let _ = writeln!(w, "  _OPENLASER_SAFE_OFF");
        let _ = writeln!(w, "  {{% if printer.print_stats.state == \"printing\" %}}");
        let _ = writeln!(w, "    PAUSE");
        let _ = writeln!(w, "  {{% endif %}}");
        let _ = writeln!(w, "  RESPOND TYPE=error MSG=\"Beamistry safety stop: {{params.REASON|default('sensor')}}. Laser off.\"");
        let _ = writeln!(w);
    }

    // Always present: the pause wrappers need it, and Klipper merges a section
    // that appears in more than one file, so this never conflicts.
    let _ = writeln!(w, "[pause_resume]");
    let _ = writeln!(w);

    // Laser power commands. M3 remembers the power so RESUME can restore it.
    let _ = writeln!(w, "[gcode_macro M3]");
    let _ = writeln!(w, "description: Beamistry: laser on at power S (0-1000)");
    let _ = writeln!(w, "variable_power: 0");
    let _ = writeln!(w, "gcode:");
    let _ = writeln!(w, "  {{% set s = params.S|default(0)|float %}}");
    let _ = writeln!(
        w,
        "  {{% set v = ([[s / 1000.0, 0.0]|max, 1.0]|min)|round(4) %}}"
    );
    let _ = writeln!(
        w,
        "  SET_GCODE_VARIABLE MACRO=M3 VARIABLE=power VALUE={{v}}"
    );
    let _ = writeln!(w, "  SET_PIN PIN=openlaser_laser VALUE={{v}}");
    let _ = writeln!(w);
    let _ = writeln!(w, "[gcode_macro M4]");
    let _ = writeln!(
        w,
        "description: Beamistry: same as M3 (Klipper has no dynamic power mode)"
    );
    let _ = writeln!(w, "gcode:");
    let _ = writeln!(w, "  M3 {{rawparams}}");
    let _ = writeln!(w);
    let _ = writeln!(w, "[gcode_macro M5]");
    let _ = writeln!(w, "description: Beamistry: laser off");
    let _ = writeln!(w, "gcode:");
    let _ = writeln!(w, "  SET_PIN PIN=openlaser_laser VALUE=0");
    let _ = writeln!(w);

    let _ = writeln!(w, "[gcode_macro _OPENLASER_SAFE_OFF]");
    let _ = writeln!(
        w,
        "description: Beamistry: laser, laser power and air assist off"
    );
    let _ = writeln!(w, "gcode:");
    let _ = writeln!(w, "  SET_PIN PIN=openlaser_laser VALUE=0");
    if power {
        let _ = writeln!(w, "  SET_PIN PIN=openlaser_power VALUE=0");
    }
    if !setup.air_assist_pin.trim().is_empty() {
        let _ = writeln!(w, "  SET_PIN PIN=openlaser_air VALUE=0");
    }
    let _ = writeln!(w);

    // Job start: tool, focus, air, exhaust.
    let _ = writeln!(w, "[gcode_macro OPENLASER_START]");
    let _ = writeln!(
        w,
        "description: Beamistry: prepare for a laser job. THICKNESS=material mm, FOCUS=focus height mm"
    );
    let _ = writeln!(w, "gcode:");
    let _ = writeln!(
        w,
        "  {{% set thickness = params.THICKNESS|default(0)|float %}}"
    );
    let _ = writeln!(
        w,
        "  {{% set focus = params.FOCUS|default({:.3})|float %}}",
        z.focus_height_mm
    );
    let _ = writeln!(w, "  M5");
    let _ = writeln!(w, "  {{% if 'x' not in printer.toolhead.homed_axes or 'y' not in printer.toolhead.homed_axes %}}");
    let _ = writeln!(
        w,
        "    {{action_raise_error(\"Beamistry: home X and Y before starting a laser job\")}}"
    );
    let _ = writeln!(w, "  {{% endif %}}");
    if let Some(t) = setup.laser_tool {
        let _ = writeln!(w, "  T{t} ; pick up the laser tool");
    }
    if z.auto_focus {
        let _ = writeln!(w, "  {{% if 'z' not in printer.toolhead.homed_axes %}}");
        let _ = writeln!(
            w,
            "    {{action_raise_error(\"Beamistry: home Z so the laser can be focused\")}}"
        );
        let _ = writeln!(w, "  {{% endif %}}");
        let _ = writeln!(w, "  {{% set z = focus + thickness %}}");
        let _ = writeln!(w, "  G90");
        let _ = writeln!(w, "  G0 Z{{z}} F600 ; focus on the material surface");
    }
    if !setup.air_assist_pin.trim().is_empty() {
        let _ = writeln!(w, "  SET_PIN PIN=openlaser_air VALUE=1");
    }
    if !setup.exhaust_fan.is_empty() {
        let _ = writeln!(w, "  SET_FAN_SPEED FAN={} SPEED=1", setup.exhaust_fan);
    }
    if power {
        let _ = writeln!(w, "  _OPENLASER_POWER_ON");
    }
    let _ = writeln!(w);

    if facts.has_probe || z.probe_focus {
        probe_macros(w, z);
    }

    let _ = writeln!(w, "[gcode_macro OPENLASER_END]");
    let _ = writeln!(w, "description: Beamistry: finish a laser job");
    let _ = writeln!(w, "gcode:");
    let _ = writeln!(w, "  _OPENLASER_SAFE_OFF");
    if z.end_lift_mm > 0.0 {
        let _ = writeln!(
            w,
            "  {{% set z = printer.toolhead.position.z + {:.1} %}}",
            z.end_lift_mm
        );
        let _ = writeln!(w, "  {{% set zmax = printer.toolhead.axis_maximum.z %}}");
        let _ = writeln!(w, "  G90");
        let _ = writeln!(w, "  G0 Z{{[z, zmax]|min}} F600");
    }
    if !setup.exhaust_fan.is_empty() {
        let _ = writeln!(
            w,
            "  # The exhaust keeps running for a minute to clear the smoke."
        );
        let _ = writeln!(
            w,
            "  UPDATE_DELAYED_GCODE ID=_openlaser_exhaust_off DURATION=60"
        );
        let _ = writeln!(w);
        let _ = writeln!(w, "[delayed_gcode _openlaser_exhaust_off]");
        let _ = writeln!(w, "gcode:");
        let _ = writeln!(w, "  SET_FAN_SPEED FAN={} SPEED=0", setup.exhaust_fan);
    }
    let _ = writeln!(w);

    // Pause/resume used by Beamistry's own buttons: always safe, and resume
    // restores the power only after the toolhead is back in place.
    let _ = writeln!(w, "[gcode_macro OPENLASER_PAUSE]");
    let _ = writeln!(w, "description: Beamistry: pause with the laser off");
    let _ = writeln!(w, "gcode:");
    let _ = writeln!(w, "  _OPENLASER_SAFE_OFF");
    let _ = writeln!(w, "  PAUSE");
    let _ = writeln!(w);
    let _ = writeln!(w, "[gcode_macro OPENLASER_RESUME]");
    let _ = writeln!(
        w,
        "description: Beamistry: resume and restore the laser power"
    );
    let _ = writeln!(w, "gcode:");
    let _ = writeln!(
        w,
        "  {{% set power = printer['gcode_macro M3'].power|float %}}"
    );
    if power {
        let _ = writeln!(w, "  _OPENLASER_POWER_ON ; while still paused");
    }
    let _ = writeln!(w, "  RESUME");
    if !setup.air_assist_pin.trim().is_empty() {
        let _ = writeln!(w, "  SET_PIN PIN=openlaser_air VALUE=1");
    }
    let _ = writeln!(w, "  M3 S{{(power * 1000)|round(0)|int}}");
    let _ = writeln!(w);

    if setup.shared_pins {
        free_jog(w);
        mode_buttons(w);
    }

    match &facts.pause_hooks {
        PauseHooks::Wrappers => {
            for (name, base) in [
                ("PAUSE", "BASE_PAUSE"),
                ("CANCEL_PRINT", "BASE_CANCEL_PRINT"),
            ] {
                let _ = writeln!(w, "[gcode_macro {name}]");
                let _ = writeln!(
                    w,
                    "description: Beamistry: {} with the laser off",
                    name.to_lowercase().replace('_', " ")
                );
                let _ = writeln!(w, "rename_existing: {base}");
                let _ = writeln!(w, "gcode:");
                let _ = writeln!(w, "  _OPENLASER_SAFE_OFF");
                let _ = writeln!(w, "  {base} {{rawparams}}");
                let _ = writeln!(w);
            }
        }
        PauseHooks::ClientMacros {
            user_defined: false,
            ..
        } => {
            let _ = writeln!(
                w,
                "# Hooks Beamistry into the Mainsail/Fluidd PAUSE and CANCEL_PRINT macros."
            );
            let _ = writeln!(w, "[gcode_macro _CLIENT_VARIABLE]");
            let _ = writeln!(w, "description: Beamistry: client macro settings");
            let _ = writeln!(w, "variable_user_pause_macro : \"_OPENLASER_SAFE_OFF\"");
            let _ = writeln!(w, "variable_user_cancel_macro: \"_OPENLASER_SAFE_OFF\"");
            let _ = writeln!(w, "gcode:");
            let _ = writeln!(w);
        }
        _ => {
            let _ = writeln!(
                w,
                "# Your PAUSE and CANCEL_PRINT macros must call _OPENLASER_SAFE_OFF."
            );
            let _ = writeln!(w, "# The setup assistant shows the exact lines to add.");
            let _ = writeln!(w);
        }
    }
    if setup.shared_pins {
        let _ = writeln!(
            w,
            "# The laser's coordinates (written by the bed guide). Keep it last."
        );
        let _ = writeln!(w, "{}", frame::FRAME_INCLUDE_LINE);
    }
    c
}

/// Buttons on the printer (Mainsail, Fluidd, KlipperScreen) that ask
/// Beamistry to switch modes. Klipper can't edit its own config files, so
/// the switch is done by Beamistry while it's connected; these only ask.
fn mode_buttons(w: &mut String) {
    for (name, mode, what) in [
        ("OPENLASER_PRINTER_MODE", "printer", "back to printer mode"),
        ("OPENLASER_LASER_MODE", "laser", "to laser mode"),
    ] {
        let _ = writeln!(w, "[gcode_macro {name}]");
        let _ = writeln!(
            w,
            "description: Beamistry: switch {what} (Beamistry must be connected)"
        );
        let _ = writeln!(w, "gcode:");
        let _ = writeln!(w, "  M5");
        let _ = writeln!(w, "  {{action_respond_info(\"{SWITCH_REQUEST}{mode}\")}}");
        let _ = writeln!(w);
    }
}

/// What the mode buttons print, followed by `printer` or `laser`.
pub const SWITCH_REQUEST: &str = "BEAMISTRY_SWITCH=";

/// A setup-only move that can go past the axis limits, so the bed guide
/// can find how far the head really goes. When a move would leave the
/// limits, Klipper is told the head is somewhere else first
/// (SET_KINEMATIC_POSITION), and the shift is kept in `off_x` / `off_y` so
/// the true position can be reported. Home again afterwards.
fn free_jog(w: &mut String) {
    let lines = [
        "# Bed guide: moves past the axis limits need SET_KINEMATIC_POSITION.",
        "[force_move]",
        "enable_force_move: True",
        "",
        "[gcode_macro OPENLASER_FREE_JOG]",
        "description: Beamistry bed guide: move X/Y by X= Y= mm, past the limits if needed. Home again after.",
        "variable_off_x: 0.0",
        "variable_off_y: 0.0",
        "gcode:",
        "  {% set dx = params.X|default(0)|float %}",
        "  {% set dy = params.Y|default(0)|float %}",
        "  {% set f = params.F|default(1200)|float %}",
        "  {% set th = printer.toolhead %}",
        "  {% set p = th.position %}",
        "  {% set me = printer['gcode_macro OPENLASER_FREE_JOG'] %}",
        "  {% set lx = th.axis_minimum.x + 1 %}",
        "  {% set hx = th.axis_maximum.x - 1 %}",
        "  {% set ly = th.axis_minimum.y + 1 %}",
        "  {% set hy = th.axis_maximum.y - 1 %}",
        "  {% set sx = (p.x - ((lx + hx) / 2 - dx)) if (p.x + dx < lx or p.x + dx > hx) else 0.0 %}",
        "  {% set sy = (p.y - ((ly + hy) / 2 - dy)) if (p.y + dy < ly or p.y + dy > hy) else 0.0 %}",
        "  {% if sx != 0.0 or sy != 0.0 %}",
        "    SET_KINEMATIC_POSITION X={p.x - sx} Y={p.y - sy} Z={p.z}",
        "    SET_GCODE_VARIABLE MACRO=OPENLASER_FREE_JOG VARIABLE=off_x VALUE={me.off_x|float + sx}",
        "    SET_GCODE_VARIABLE MACRO=OPENLASER_FREE_JOG VARIABLE=off_y VALUE={me.off_y|float + sy}",
        "  {% endif %}",
        "  G91",
        "  G1 X{dx} Y{dy} F{f}",
        "  G90",
        "  M400",
        "  RESPOND MSG=\"OPENLASER_TRUE_XY={(p.x + dx + me.off_x|float)|round(3)},{(p.y + dy + me.off_y|float)|round(3)}\"",
        "",
        "[gcode_macro OPENLASER_FREE_RESET]",
        "description: Beamistry bed guide: after homing, positions are true again",
        "gcode:",
        "  SET_GCODE_VARIABLE MACRO=OPENLASER_FREE_JOG VARIABLE=off_x VALUE=0",
        "  SET_GCODE_VARIABLE MACRO=OPENLASER_FREE_JOG VARIABLE=off_y VALUE=0",
        "",
    ];
    for l in lines {
        let _ = writeln!(w, "{l}");
    }
}

/// Whether `printer.cfg` already includes the Beamistry config.
pub fn has_include(printer_cfg: &str) -> bool {
    printer_cfg.lines().any(|l| {
        let l = l.split('#').next().unwrap_or("").trim().to_lowercase();
        l == INCLUDE_LINE
    })
}

/// Adds the include line before the first section, keeping the header
/// comments and the SAVE_CONFIG block untouched.
pub fn add_include(printer_cfg: &str) -> String {
    if has_include(printer_cfg) {
        return printer_cfg.to_string();
    }
    let mut out = String::with_capacity(printer_cfg.len() + 64);
    let mut inserted = false;
    for line in printer_cfg.split_inclusive('\n') {
        if !inserted && line.trim_start().starts_with('[') {
            out.push_str(INCLUDE_LINE);
            out.push_str("\n\n");
            inserted = true;
        }
        out.push_str(line);
    }
    if !inserted {
        if !out.is_empty() && !out.ends_with('\n') {
            out.push('\n');
        }
        out.push_str(INCLUDE_LINE);
        out.push('\n');
    }
    out
}

#[cfg(test)]
mod tests;
