// SPDX-License-Identifier: AGPL-3.0-or-later
//! Swappable heads that share pins (Hermit Crab and similar).
//!
//! When the laser head replaces the print head on the same connector, the
//! laser reuses the print head's pins: its heater output, its fans. Klipper
//! can't give one pin to two sections, and with the print head off its
//! thermistor reads as disconnected. So the printer runs in one of two modes:
//!
//! - **Printer mode:** the user's config exactly as written.
//! - **Laser mode:** the print-head sections that share pins (and the ones
//!   that depend on them) are commented out with the [`OFF_MARK`] prefix,
//!   and `openlaser.cfg` is included.
//!
//! The switch is a reversible text transform: laser mode only adds the
//! prefix to whole sections, printer mode only removes it. Anything else the
//! user edits in between is kept. `printer.cfg` includes
//! [`MODE_FILE`], which holds the `openlaser.cfg` include in laser mode and
//! nothing in printer mode.

use std::collections::{BTreeMap, BTreeSet};

use beamistry_core::{KlipperSetup, ZHomingKind};

use crate::{normalize_pin, PrinterFacts};

/// Included from `printer.cfg`; switches `openlaser.cfg` on and off.
pub const MODE_FILE: &str = "openlaser-mode.cfg";
pub const MODE_INCLUDE_LINE: &str = "[include openlaser-mode.cfg]";
/// Prefix for lines Beamistry turned off for laser mode.
pub const OFF_MARK: &str = "#OL# ";
/// Marker for the autosave block Klipper's SAVE_CONFIG writes.
const AUTOSAVE_MARK: &str = "#*# <---------------------- SAVE_CONFIG ---------------------->";

/// The mode file's text.
pub fn mode_file(laser: bool) -> String {
    if laser {
        format!(
            "# Written by Beamistry: LASER MODE.\n# The print head's sections are turned off (lines starting with {}).\n# Switch back to printer mode from Beamistry; don't edit this file.\n[include openlaser.cfg]\n",
            OFF_MARK.trim()
        )
    } else {
        "# Written by Beamistry: PRINTER MODE.\n# Switch to laser mode from Beamistry; don't edit this file.\n".to_string()
    }
}

/// Whether a mode file says laser mode.
pub fn is_laser_mode(mode_file: &str) -> bool {
    mode_file.lines().any(|l| {
        l.split('#')
            .next()
            .unwrap_or("")
            .trim()
            .eq_ignore_ascii_case(crate::INCLUDE_LINE)
    })
}

/// Sections a laser head may take over: print-head parts only. Steppers,
/// the bed heater, probes and the MCU are never turned off.
fn swappable(section: &str) -> bool {
    let kind = section.split_whitespace().next().unwrap_or("");
    kind.starts_with("extruder")
        || matches!(
            kind,
            "fan"
                | "heater_fan"
                | "fan_generic"
                | "temperature_fan"
                | "output_pin"
                | "heater_generic"
                | "temperature_sensor"
                | "neopixel"
                | "led"
                | "dotstar"
        )
}

/// Sections a clean laser mode turns off: everything that is only there
/// for printing. Boards, motors, drivers, input shaping, the heated bed
/// (see `laser_bed`), macros and the web interface's sections stay.
fn print_only(section: &str, setup: &KlipperSetup) -> bool {
    if section.contains("openlaser") {
        return false;
    }
    let mut words = section.split_whitespace();
    let kind = words.next().unwrap_or("");
    let name = words.collect::<Vec<_>>().join(" ");
    if kind.starts_with("extruder") {
        return true;
    }
    if kind == "fan_generic" {
        return name != setup.exhaust_fan;
    }
    let z = &setup.laser_z;
    let probe_replaced = match z.kind {
        ZHomingKind::AsPrinter => false,
        ZHomingKind::Switch => !z.switch_pin.trim().is_empty(),
        ZHomingKind::Sensor => true,
        ZHomingKind::Probe => !z.probe_sensor_pin.trim().is_empty(),
    };
    if probe_replaced
        && matches!(
            kind,
            "probe"
                | "bltouch"
                | "smart_effector"
                | "probe_eddy_current"
                | "beacon"
                | "cartographer"
                | "scanner"
        )
    {
        return true;
    }
    matches!(
        kind,
        "fan"
            | "heater_fan"
            | "heater_generic"
            | "bed_mesh"
            | "z_tilt"
            | "z_tilt_ng"
            | "quad_gantry_level"
            | "screws_tilt_adjust"
            | "bed_screws"
            | "bed_tilt"
            | "axis_twist_compensation"
            | "z_thermal_adjust"
            | "firmware_retraction"
            | "filament_switch_sensor"
            | "filament_motion_sensor"
            | "hall_filament_width_sensor"
            | "tsl1401cl_filament_width_sensor"
    )
}

/// What switching to laser mode turns off.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct HeadPlan {
    /// Sections turned off in laser mode.
    pub off: Vec<String>,
    /// (section, pin): a laser pin used by something that can't be turned off.
    pub blocked: Vec<(String, String)>,
    /// Lists in other sections that name a turned-off section, e.g. a
    /// controller fan watching the extruder. Laser mode overrides them with
    /// what's left (see [`overrides`]).
    pub mentions: Vec<Mention>,
}

/// A list option that names turned-off sections.
#[derive(Debug, Clone, PartialEq)]
pub struct Mention {
    pub section: String,
    pub key: String,
    /// The list without the turned-off names (may be empty).
    pub remaining: Vec<String>,
}

/// Works out which sections laser mode turns off: the ones using a laser
/// pin, and the ones that depend on those.
pub fn head_plan(setup: &KlipperSetup, facts: &PrinterFacts) -> HeadPlan {
    let mut plan = HeadPlan::default();
    let mut off: BTreeSet<String> = BTreeSet::new();
    for raw in [
        &setup.laser_pin,
        &setup.power_pin,
        &setup.air_assist_pin,
        &setup.door_pin,
        &setup.flame_pin,
    ] {
        let Some(pin) = normalize_pin(raw) else {
            continue;
        };
        for u in facts.used_pins.iter().filter(|u| u.pin == pin) {
            if u.section.contains("openlaser") {
                continue;
            }
            if swappable(&u.section) {
                off.insert(u.section.clone());
            } else {
                plan.blocked
                    .push((u.section.clone(), raw.trim().to_string()));
            }
        }
    }
    if setup.clean_laser {
        off.extend(
            facts
                .sections
                .keys()
                .filter(|n| print_only(n, setup))
                .cloned(),
        );
    }
    if !setup.laser_bed {
        off.extend(
            facts
                .sections
                .keys()
                .filter(|n| *n == "heater_bed")
                .cloned(),
        );
    }
    // Sections that depend on turned-off ones, until nothing changes.
    loop {
        let before = off.len();
        for (name, opts) in &facts.sections {
            if off.contains(name) || name.contains("openlaser") {
                continue;
            }
            let mut words = name.split_whitespace();
            let kind = words.next().unwrap_or("");
            let target = words.collect::<Vec<_>>().join(" ");
            // `[tmc2209 extruder]`, `[verify_heater extruder]`, ...
            let named_after = !target.is_empty() && off.contains(&target) && !swappable(name);
            // `[heater_fan x]` watches one heater, `extruder` by default.
            let fan_heater = kind == "heater_fan" && {
                let h = opts.get("heater").map_or("extruder", |h| h.as_str()).trim();
                off.contains(h)
            };
            // An extruder sharing a heater or stepper with a turned-off one.
            let shares = kind.starts_with("extruder")
                && ["shared_heater", "extruder"]
                    .iter()
                    .any(|k| opts.get(*k).is_some_and(|v| off.contains(v.trim())));
            if named_after || fan_heater || shares {
                off.insert(name.clone());
            }
        }
        if off.len() == before {
            break;
        }
    }
    // Lists that name a turned-off heater or stepper. Klipper's
    // configfile.settings includes defaults, so a [controller_fan] that
    // watches the extruder by default shows up here too.
    for (name, opts) in &facts.sections {
        if off.contains(name) || name.contains("openlaser") {
            continue;
        }
        for key in ["heater", "heaters", "stepper"] {
            if let Some(v) = opts.get(key) {
                let items: Vec<String> = v
                    .split(',')
                    .map(|x| x.trim().to_string())
                    .filter(|x| !x.is_empty())
                    .collect();
                if items.iter().any(|x| off.contains(x)) {
                    plan.mentions.push(Mention {
                        section: name.clone(),
                        key: key.to_string(),
                        remaining: items.into_iter().filter(|x| !off.contains(x)).collect(),
                    });
                }
            }
        }
    }
    off.extend(z_homing_off(setup, facts));
    plan.off = off.into_iter().collect();
    plan
}

/// Separates section and option in an `off` entry that turns off one
/// option line rather than a whole section: `stepper_z>position_endstop`.
pub const OPTION_SEP: char = '>';

/// "[stepper_z] position_endstop" or "[extruder]", for messages.
pub fn describe_off(entry: &str) -> String {
    match entry.split_once(OPTION_SEP) {
        Some((sec, opt)) => format!("[{sec}] {opt}"),
        None => format!("[{entry}]"),
    }
}

/// The printer's probe section, if it has one Beamistry can use.
pub fn probe_section(facts: &PrinterFacts) -> Option<&'static str> {
    ["bltouch", "probe"]
        .into_iter()
        .find(|s| facts.sections.contains_key(*s))
}

/// The printer's Z endstop pin as configured.
pub fn printer_z_endstop(facts: &PrinterFacts) -> Option<&str> {
    facts
        .sections
        .get("stepper_z")
        .and_then(|o| o.get("endstop_pin"))
        .map(|s| s.trim())
}

fn uses_probe_endstop(facts: &PrinterFacts) -> bool {
    printer_z_endstop(facts).is_some_and(|p| p.to_lowercase().contains("z_virtual_endstop"))
}

/// What laser mode turns off so Beamistry's Z homing can take over: the
/// endstop lines of `[stepper_z]`, the printer's own homing sections and,
/// for a probe with its own pins, the printer's probe.
fn z_homing_off(setup: &KlipperSetup, facts: &PrinterFacts) -> Vec<String> {
    let z = &setup.laser_z;
    let mut out = Vec::new();
    let line = |o: &str| format!("stepper_z{OPTION_SEP}{o}");
    match z.kind {
        ZHomingKind::AsPrinter => return out,
        ZHomingKind::Switch => {
            if !z.switch_pin.trim().is_empty() {
                out.push(line("endstop_pin"));
            }
            out.push(line("position_endstop"));
        }
        ZHomingKind::Sensor => {
            out.push(line("endstop_pin"));
            out.push(line("position_endstop"));
            // Klipper allows one probe: the laser head's replaces the
            // printer's.
            for p in ["bltouch", "probe"] {
                if facts.sections.contains_key(p) {
                    out.push(p.to_string());
                }
            }
        }
        ZHomingKind::Probe => {
            out.push(line("endstop_pin"));
            out.push(line("position_endstop"));
            if !z.probe_sensor_pin.trim().is_empty() {
                for p in ["bltouch", "probe"] {
                    if facts.sections.contains_key(p) {
                        out.push(p.to_string());
                    }
                }
            }
        }
    }
    for s in ["safe_z_home", "homing_override"] {
        if facts.sections.contains_key(s) {
            out.push(s.to_string());
        }
    }
    out
}

/// The `openlaser.cfg` sections for Z homing with the laser head (laser
/// mode only). Empty when Z homes as in printer mode.
pub fn z_homing_config(setup: &KlipperSetup, facts: &PrinterFacts) -> String {
    let z = &setup.laser_z;
    if z.kind == ZHomingKind::AsPrinter {
        return String::new();
    }
    // The probe (not the laser) lands on the chosen point, the middle of
    // the travel unless set. With a measured frame, openlaser-frame.cfg
    // replaces this with the bed's middle in the new coordinates.
    let target = z.home_xy.unwrap_or_else(|| {
        facts.travel.map_or([100.0, 100.0], |(x0, y0, x1, y1)| {
            [(x0 + x1) / 2.0, (y0 + y1) / 2.0]
        })
    });
    let [x, y] = crate::frame::home_point(z, target, facts.travel);
    let mut w = String::new();
    w.push_str(&format!(
        "# Laser mode: Z homes with the laser head ({}).\n",
        z.kind.label().to_lowercase()
    ));
    match z.kind {
        ZHomingKind::Switch => {
            w.push_str("[stepper_z]\n");
            if !z.switch_pin.trim().is_empty() {
                w.push_str(&format!("endstop_pin: {}\n", z.switch_pin.trim()));
            }
            w.push_str(&format!(
                "position_endstop: {}\n\n",
                fmt(z.position_endstop)
            ));
        }
        ZHomingKind::Probe => {
            let sensor = z.probe_sensor_pin.trim();
            if sensor.is_empty() {
                // The printer's own probe, with the laser head's offsets.
                let sec = probe_section(facts).unwrap_or("bltouch");
                w.push_str(&format!(
                    "[{sec}]\nx_offset: {}\ny_offset: {}\n\n",
                    fmt(z.probe_x_offset),
                    fmt(z.probe_y_offset)
                ));
            } else {
                let pull = if sensor.starts_with(['^', '~', '!']) {
                    ""
                } else {
                    "^"
                };
                w.push_str(&format!(
                    "[bltouch]\nsensor_pin: {pull}{sensor}\ncontrol_pin: {}\nx_offset: {}\ny_offset: {}\nz_offset: 0\n\n",
                    z.probe_control_pin.trim(),
                    fmt(z.probe_x_offset),
                    fmt(z.probe_y_offset)
                ));
            }
            w.push_str("[stepper_z]\nendstop_pin: probe:z_virtual_endstop\n\n");
        }
        ZHomingKind::Sensor => {
            // A probe section makes the sensor the Z endstop, and lets
            // QUAD_GANTRY_LEVEL / Z_TILT_ADJUST / meshes use it.
            w.push_str(&format!(
                "[probe]\npin: {}\nx_offset: {}\ny_offset: {}\nz_offset: {}\nspeed: 5\nlift_speed: 10\n\n",
                z.sensor_pin.trim(),
                fmt(z.probe_x_offset),
                fmt(z.probe_y_offset),
                fmt(z.sensor_z_offset)
            ));
            w.push_str("[stepper_z]\nendstop_pin: probe:z_virtual_endstop\n\n");
        }
        ZHomingKind::AsPrinter => {}
    }
    w.push_str(&format!(
        "[safe_z_home]\nhome_xy_position: {}, {}\nz_hop: 10\nz_hop_speed: 15\n\n",
        fmt(x),
        fmt(y)
    ));
    w
}

fn fmt(v: f64) -> String {
    let s = format!("{v:.3}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// Problems with the Z homing answers, as (is_error, message).
pub fn z_homing_issues(setup: &KlipperSetup, facts: &PrinterFacts) -> Vec<(bool, String)> {
    let z = &setup.laser_z;
    let mut out = Vec::new();
    match z.kind {
        ZHomingKind::AsPrinter => {
            if uses_probe_endstop(facts) {
                out.push((
                    false,
                    "The printer homes Z with a probe. If that probe is on the print head, choose how \
                     Z homes with the laser head (Laser wiring, Z homing), or homing will fail in laser mode."
                        .to_string(),
                ));
            }
        }
        ZHomingKind::Switch => {
            let pin = z.switch_pin.trim();
            if pin.is_empty() && uses_probe_endstop(facts) {
                out.push((
                    true,
                    "The printer homes Z with a probe, so there is no Z switch to reuse: enter the pin \
                     of the switch the laser head uses."
                        .to_string(),
                ));
            } else if !pin.is_empty() && crate::normalize_pin(pin).is_none() {
                out.push((
                    true,
                    format!("'{pin}' is not a valid pin name for the Z switch."),
                ));
            }
        }
        ZHomingKind::Sensor => {
            let pin = z.sensor_pin.trim();
            if pin.is_empty() {
                out.push((
                    true,
                    "Enter the pin of the sensor on the laser head (e.g. ^PG15; add ! if it reads \
                     triggered when nothing is under it)."
                        .to_string(),
                ));
            } else if crate::normalize_pin(pin).is_none() {
                out.push((
                    true,
                    format!("'{pin}' is not a valid pin name for the sensor."),
                ));
            }
        }
        ZHomingKind::Probe => {
            let s = z.probe_sensor_pin.trim();
            let c = z.probe_control_pin.trim();
            if s.is_empty() != c.is_empty() {
                out.push((
                    true,
                    "Enter both BLTouch pins (signal and servo), or neither to use the printer's own probe."
                        .to_string(),
                ));
            } else if s.is_empty() && probe_section(facts).is_none() {
                out.push((
                    true,
                    "The printer has no [bltouch] or [probe] section: enter the pins of the laser head's BLTouch."
                        .to_string(),
                ));
            }
            for (label, p) in [("signal", s), ("servo", c)] {
                if !p.is_empty() && crate::normalize_pin(p).is_none() {
                    out.push((
                        true,
                        format!("'{p}' is not a valid pin name for the BLTouch {label} pin."),
                    ));
                }
            }
        }
    }
    if z.kind != ZHomingKind::AsPrinter && out.iter().all(|(e, _)| !e) {
        out.push((
            false,
            "In laser mode Z homes the way chosen in Laser wiring; values saved with SAVE_CONFIG \
             (probe offset, Z endstop position, mesh) are left out until printer mode."
                .to_string(),
        ));
    }
    out
}

/// Config lines for laser mode that take turned-off names out of other
/// sections' lists. They work because the mode file is included at the end
/// of printer.cfg, after the user's own sections.
pub fn overrides(plan: &HeadPlan) -> String {
    let mut out = String::new();
    for m in &plan.mentions {
        out.push_str(&format!(
            "# Laser mode: [{}] no longer watches what's turned off.\n[{}]\n{}: {}\n\n",
            m.section,
            m.section,
            m.key,
            m.remaining.join(", ")
        ));
    }
    out
}

/// Puts `line` at the end of a config, before the SAVE_CONFIG block.
fn insert_at_end(cfg: &str, line: &str) -> String {
    let (main, autosave) = match cfg.find(AUTOSAVE_MARK) {
        Some(i) => cfg.split_at(i),
        None => (cfg, ""),
    };
    let mut out = main.trim_end().to_string();
    if !out.is_empty() {
        out.push_str("\n\n");
    }
    out.push_str("# Added by Beamistry: printer mode / laser mode. Keep it last.\n");
    out.push_str(line);
    out.push('\n');
    if !autosave.is_empty() {
        out.push('\n');
        out.push_str(autosave);
    }
    out
}

fn normalize_section(header: &str) -> String {
    header
        .trim()
        .trim_start_matches('[')
        .trim_end_matches(']')
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

/// A config section header at the start of a line: `[name]`.
fn header(line: &str) -> Option<String> {
    let l = line.split('#').next().unwrap_or("").trim_end();
    (l.starts_with('[') && l.ends_with(']')).then(|| normalize_section(l))
}

/// Switches one config file's text. Laser mode comments out (with
/// [`OFF_MARK`]) every line of the `off` sections, including their saved
/// values in the SAVE_CONFIG block; printer mode removes every [`OFF_MARK`].
pub fn switch_text(text: &str, off: &[String], laser: bool) -> String {
    // Start from printer mode every time: this also repairs files switched
    // by older versions, which put the mark in front of SAVE_CONFIG lines.
    let text = unmark(text);
    if !laser {
        return text;
    }
    let text = text.as_str();
    // Whole sections, and single options ("section>option").
    let mut options: BTreeSet<(String, String)> = BTreeSet::new();
    let mut whole: BTreeSet<String> = BTreeSet::new();
    for o in off {
        match o.split_once(OPTION_SEP) {
            Some((sec, opt)) => {
                options.insert((normalize_section(sec), opt.trim().to_lowercase()));
            }
            None => {
                whole.insert(normalize_section(o));
            }
        }
    }
    let off = whole;
    let mut out = String::with_capacity(text.len() + 256);
    let mut current: Option<String> = None;
    let mut in_autosave = false;
    // Inside a turned-off option (its value can go on over several lines).
    let mut in_option = false;
    for line in text.split_inclusive('\n') {
        if line.starts_with(OFF_MARK) {
            out.push_str(line);
            continue;
        }
        let bare = line.trim_end_matches(['\r', '\n']);
        let mut is_header = false;
        if bare.starts_with(AUTOSAVE_MARK) {
            in_autosave = true;
            current = None;
        } else if in_autosave {
            if let Some(rest) = bare.strip_prefix("#*#") {
                if let Some(h) = header(rest.trim()) {
                    current = Some(h);
                    is_header = true;
                }
            }
        } else if let Some(h) = header(bare) {
            current = Some(h);
            is_header = true;
        }
        // The option part of the line, without the SAVE_CONFIG prefix.
        let body = if in_autosave {
            bare.strip_prefix("#*#")
                .map(|r| r.strip_prefix(' ').unwrap_or(r))
                .unwrap_or("")
        } else {
            bare
        };
        if is_header {
            in_option = false;
        } else if !body.is_empty() && !body.starts_with([' ', '\t']) && !body.starts_with('#') {
            // A new option starts here.
            let key = body
                .split([':', '='])
                .next()
                .unwrap_or("")
                .trim()
                .to_lowercase();
            in_option = current
                .as_ref()
                .is_some_and(|c| options.contains(&(c.clone(), key)));
        } else if body.trim().is_empty() {
            in_option = false;
        }
        let mark = (current.as_ref().is_some_and(|c| off.contains(c)) || in_option)
            && !bare.starts_with(AUTOSAVE_MARK);
        if !mark {
            out.push_str(line);
        } else if in_autosave {
            // Every line of the SAVE_CONFIG block must start with "#*# ", or
            // Klipper drops the whole block (and with it values like the
            // probe's z_offset). The mark goes after that prefix, which makes
            // the line a comment inside the block.
            let rest = line.strip_prefix("#*#").unwrap_or(line);
            let rest = rest.strip_prefix(' ').unwrap_or(rest);
            if rest.trim().is_empty() {
                out.push_str(line);
            } else {
                out.push_str(AUTOSAVE_PREFIX);
                out.push_str(OFF_MARK);
                out.push_str(rest);
            }
        } else {
            out.push_str(OFF_MARK);
            out.push_str(line);
        }
    }
    out
}

/// Starts every line of Klipper's SAVE_CONFIG block.
const AUTOSAVE_PREFIX: &str = "#*# ";

/// The laser's `maximum_mcu_duration`, s. Klipper allows at most 3 for
/// `[pwm_tool]`; versions before 0.2.3 wrote 5, which halts Klipper.
pub const MCU_DURATION: f64 = 2.0;

/// Everything [`repair_autosave`] fixes, plus values older versions wrote
/// that Klipper refuses.
pub fn repair(text: &str) -> String {
    repair_values(&repair_autosave(text))
}

/// `maximum_mcu_duration` above Klipper's limit in Beamistry's laser
/// section, set back to [`MCU_DURATION`].
pub fn repair_values(text: &str) -> String {
    let mut section = String::new();
    let mut out = String::with_capacity(text.len());
    for line in text.split_inclusive('\n') {
        let body = line.trim_end_matches(['\n', '\r']);
        let t = body.trim();
        if let Some(name) = t.strip_prefix('[').and_then(|r| r.split_once(']')) {
            section = name.0.trim().to_string();
        }
        if section == "pwm_tool openlaser_laser" {
            if let Some((key, value)) = t.split_once([':', '=']) {
                let too_big = value
                    .split('#')
                    .next()
                    .and_then(|v| v.trim().parse::<f64>().ok())
                    .is_some_and(|v| v > 3.0);
                if key.trim() == "maximum_mcu_duration" && too_big {
                    out.push_str(&format!("maximum_mcu_duration: {MCU_DURATION}"));
                    out.push_str(&line[body.len()..]);
                    continue;
                }
            }
        }
        out.push_str(line);
    }
    out
}

/// Removes every laser-mode mark, wherever it is: at the start of a line,
/// after the SAVE_CONFIG prefix, or (from older versions) in front of it.
pub fn unmark(text: &str) -> String {
    text.split_inclusive('\n')
        .map(|l| {
            let l = l.strip_prefix(OFF_MARK).unwrap_or(l);
            match l
                .strip_prefix(AUTOSAVE_PREFIX)
                .and_then(|r| r.strip_prefix(OFF_MARK))
            {
                Some(rest) => format!("{AUTOSAVE_PREFIX}{rest}"),
                None => l.to_string(),
            }
        })
        .collect()
}

/// Fixes marks older versions put in front of SAVE_CONFIG lines
/// (`#OL# #*# ...` becomes `#*# #OL# ...`), without changing the mode.
pub fn repair_autosave(text: &str) -> String {
    let bad = format!("{OFF_MARK}{}", AUTOSAVE_PREFIX.trim_end());
    text.split_inclusive('\n')
        .map(|l| match l.strip_prefix(&bad) {
            Some(rest) => {
                let rest = rest.strip_prefix(' ').unwrap_or(rest);
                if rest.trim().is_empty() {
                    format!("{}{}", AUTOSAVE_PREFIX.trim_end(), rest)
                } else {
                    format!("{AUTOSAVE_PREFIX}{OFF_MARK}{rest}")
                }
            }
            None => l.to_string(),
        })
        .collect()
}

/// Whether Klipper would read this file's SAVE_CONFIG block (the same
/// checks as Klipper's configfile.py), so saved values aren't lost.
pub fn autosave_ok(text: &str) -> bool {
    let Some(pos) = text.find(AUTOSAVE_MARK) else {
        return !text.contains("\n#*# ");
    };
    let regular = &text[..pos];
    let block = text[pos + AUTOSAVE_MARK.len()..].trim();
    if regular.contains("\n#*# ") || block.contains(AUTOSAVE_MARK) {
        return false;
    }
    block.is_empty()
        || block
            .split('\n')
            .all(|l| l.starts_with("#*#") && (l.len() < 4 || l.starts_with(AUTOSAVE_PREFIX)))
}

/// Section names (normalized) defined in a config file's text, outside the
/// SAVE_CONFIG block.
pub fn sections_in(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    for line in text.lines() {
        if line.starts_with(AUTOSAVE_MARK) {
            break;
        }
        if let Some(h) = header(line) {
            out.push(h);
        }
    }
    out
}

/// Whether printer.cfg includes the mode file.
pub fn has_mode_include(printer_cfg: &str) -> bool {
    printer_cfg.lines().any(|l| {
        l.split('#')
            .next()
            .unwrap_or("")
            .trim()
            .eq_ignore_ascii_case(MODE_INCLUDE_LINE)
    })
}

/// Makes printer.cfg include the mode file at its end (after the user's
/// sections, so laser-mode settings win), instead of `openlaser.cfg`
/// directly. Moves an include that's somewhere else.
pub fn use_mode_include(printer_cfg: &str) -> String {
    let mut kept = String::with_capacity(printer_cfg.len() + 64);
    let mut skip_comment = false;
    for line in printer_cfg.split_inclusive('\n') {
        let code = line.split('#').next().unwrap_or("").trim();
        // Written as OpenLaser before the rename.
        if line.starts_with("# Added by Beamistry: printer mode / laser mode")
            || line.starts_with("# Added by OpenLaser: printer mode / laser mode")
        {
            skip_comment = true;
            continue;
        }
        if code.eq_ignore_ascii_case(crate::INCLUDE_LINE)
            || code.eq_ignore_ascii_case(MODE_INCLUDE_LINE)
        {
            skip_comment = false;
            continue;
        }
        if skip_comment && line.trim().is_empty() {
            continue;
        }
        skip_comment = false;
        kept.push_str(line);
    }
    insert_at_end(&kept, MODE_INCLUDE_LINE)
}

/// `[include …]` patterns in a file, relative to that file's folder.
fn include_patterns(text: &str) -> Vec<String> {
    text.lines()
        .filter_map(|l| {
            let l = l.split('#').next().unwrap_or("").trim();
            let inner = l.strip_prefix('[')?.strip_suffix(']')?.trim();
            let rest = inner.strip_prefix("include")?;
            rest.starts_with(char::is_whitespace)
                .then(|| rest.trim().to_string())
        })
        .collect()
}

/// Shell-style match of `*` and `?` (as Klipper's include globs).
fn glob_match(pattern: &str, path: &str) -> bool {
    fn m(p: &[u8], s: &[u8]) -> bool {
        match (p.first(), s.first()) {
            (None, None) => true,
            (Some(b'*'), _) => m(&p[1..], s) || (!s.is_empty() && m(p, &s[1..])),
            (Some(b'?'), Some(_)) => m(&p[1..], &s[1..]),
            (Some(a), Some(b)) if a == b => m(&p[1..], &s[1..]),
            _ => false,
        }
    }
    m(pattern.as_bytes(), path.as_bytes())
}

fn join(dir: &str, rel: &str) -> String {
    let mut parts: Vec<&str> = if dir.is_empty() {
        vec![]
    } else {
        dir.split('/').collect()
    };
    for seg in rel.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            s => parts.push(s),
        }
    }
    parts.join("/")
}

/// The config files Klipper loads, starting from `printer.cfg`: every file
/// reached through `[include]`, in the order found. `files` maps paths
/// (relative to the config folder) to their text.
pub fn loaded_files(files: &BTreeMap<String, String>) -> Vec<String> {
    let mut out = vec!["printer.cfg".to_string()];
    let mut i = 0;
    while i < out.len() {
        let file = out[i].clone();
        i += 1;
        let Some(text) = files.get(&file) else {
            continue;
        };
        let dir = file.rsplit_once('/').map_or("", |(d, _)| d);
        for pat in include_patterns(text) {
            let full = join(dir, &pat);
            for path in files.keys() {
                if glob_match(&full, path) && !out.contains(path) {
                    out.push(path.clone());
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const PRINTER: &str = "\
[include mainsail.cfg]
[include heads/*.cfg]

[stepper_x]
step_pin: PF13

[extruder]
step_pin: PF11
heater_pin: PC8
sensor_pin: PF4
control: pid

[heater_fan nozzle_cooling_fan]
pin: PC6

[tmc2209 extruder]
uart_pin: PF9

[fan]
pin: PA8

#*# <---------------------- SAVE_CONFIG ---------------------->
#*# DO NOT EDIT THIS BLOCK OR BELOW. The contents are auto-generated.
#*#
#*# [extruder]
#*# control = pid
#*# pid_kp = 26.2
#*#
#*# [bed_mesh default]
#*# version = 1
";

    #[test]
    fn laser_mode_comments_whole_sections_and_their_saved_values() {
        let off = vec![
            "extruder".to_string(),
            "heater_fan nozzle_cooling_fan".into(),
            "tmc2209 extruder".into(),
        ];
        let laser = switch_text(PRINTER, &off, true);
        assert!(laser.contains("#OL# [extruder]\n#OL# step_pin: PF11\n#OL# heater_pin: PC8"));
        assert!(laser.contains("#OL# [heater_fan nozzle_cooling_fan]\n#OL# pin: PC6"));
        assert!(laser.contains("#OL# [tmc2209 extruder]"));
        assert!(
            laser.contains("\n[stepper_x]\nstep_pin: PF13"),
            "others untouched"
        );
        assert!(laser.contains("\n[fan]\npin: PA8"));
        // Saved values: marked inside the block, which Klipper still reads.
        assert!(
            laser.contains("#*# #OL# [extruder]\n#*# #OL# control = pid\n#*# #OL# pid_kp = 26.2"),
            "{laser}"
        );
        assert!(autosave_ok(&laser), "Klipper keeps the SAVE_CONFIG block");
        assert!(
            laser.contains("\n#*# [bed_mesh default]\n#*# version = 1"),
            "mesh kept"
        );
        assert!(laser.contains("\n#*# <---------------------- SAVE_CONFIG"));
        // Switching twice changes nothing more; switching back restores exactly.
        assert_eq!(switch_text(&laser, &off, true), laser);
        assert_eq!(switch_text(&laser, &off, false), PRINTER);
    }

    const VORON_Z: &str = "\
[stepper_z]
step_pin: PF11
endstop_pin: PG10
position_endstop: -0.5
  # a comment under it
position_max: 330

[safe_z_home]
home_xy_position: 205, 350
z_hop: 10

[probe]
pin: ^PG15
z_offset: 1.0

#*# <---------------------- SAVE_CONFIG ---------------------->
#*# DO NOT EDIT THIS BLOCK OR BELOW. The contents are auto-generated.
#*#
#*# [stepper_z]
#*# position_endstop = 0.715
#*#
#*# [probe]
#*# z_offset = 1.235
";

    fn voron_facts() -> PrinterFacts {
        let mut f = crate::analyse(&serde_json::json!({}), None);
        let mut z = BTreeMap::new();
        z.insert("endstop_pin".to_string(), "PG10".to_string());
        z.insert("position_endstop".to_string(), "-0.5".to_string());
        f.sections.insert("stepper_z".into(), z);
        f.sections.insert("safe_z_home".into(), BTreeMap::new());
        f.sections.insert("probe".into(), BTreeMap::new());
        f.travel = Some((0.0, 0.0, 350.0, 350.0));
        f
    }

    #[test]
    fn laser_mode_z_switch_turns_off_single_lines() {
        let mut setup = KlipperSetup::default();
        setup.laser_z.kind = ZHomingKind::Switch;
        setup.laser_z.position_endstop = 3.2;
        let facts = voron_facts();
        let off = z_homing_off(&setup, &facts);
        assert_eq!(off, ["stepper_z>position_endstop", "safe_z_home"]);
        let laser = switch_text(VORON_Z, &off, true);
        // Only the option, in the file and in the saved values.
        assert!(
            laser.contains("endstop_pin: PG10\n#OL# position_endstop: -0.5\n"),
            "{laser}"
        );
        assert!(
            laser.contains("#OL#   # a comment under it\nposition_max: 330"),
            "{laser}"
        );
        assert!(laser.contains("#*# #OL# position_endstop = 0.715"));
        assert!(autosave_ok(&laser));
        assert!(laser.contains("#OL# [safe_z_home]\n#OL# home_xy_position"));
        assert!(laser.contains("\n[probe]\npin: ^PG15"), "the probe stays");
        assert!(laser.contains("#*# z_offset = 1.235") && !laser.contains("#OL# #*# z_offset"));
        // And all of it comes back.
        assert_eq!(switch_text(&laser, &off, false), VORON_Z);
        let cfg = z_homing_config(&setup, &facts);
        assert!(
            cfg.contains("[stepper_z]\nposition_endstop: 3.2\n"),
            "{cfg}"
        );
        assert!(
            !cfg.contains("endstop_pin"),
            "the printer's own switch is kept: {cfg}"
        );
        assert!(
            cfg.contains("[safe_z_home]\nhome_xy_position: 175, 175\n"),
            "{cfg}"
        );
    }

    /// The probe's z_offset is only in the SAVE_CONFIG block. Older versions
    /// marked saved lines in front of "#*#", Klipper dropped the whole block,
    /// and stopped with "Option 'z_offset' in section 'probe' must be
    /// specified". Switching again repairs such a file.
    #[test]
    fn repair_lowers_mcu_duration_only_for_the_laser() {
        let old = "[pwm_tool openlaser_laser]\npin: PA0\nmaximum_mcu_duration: 5\n\n[output_pin x]\nmaximum_mcu_duration: 5\n";
        let fixed = repair(old);
        assert_eq!(
            fixed,
            "[pwm_tool openlaser_laser]\npin: PA0\nmaximum_mcu_duration: 2\n\n[output_pin x]\nmaximum_mcu_duration: 5\n"
        );
        assert_eq!(repair(&fixed), fixed, "nothing left to fix");
        assert_eq!(
            repair_values("[pwm_tool openlaser_laser]\nmaximum_mcu_duration: 3\n")
                .lines()
                .last(),
            Some("maximum_mcu_duration: 3")
        );
    }

    #[test]
    fn toolhead_sensor_becomes_the_probe_in_laser_mode() {
        let mut setup = KlipperSetup::default();
        setup.laser_z.kind = ZHomingKind::Sensor;
        setup.laser_z.sensor_pin = "^PG15".into();
        setup.laser_z.probe_y_offset = 20.0;
        setup.laser_z.sensor_z_offset = 1.5;
        let facts = voron_facts();
        assert!(facts.sections.contains_key("probe"));
        let cfg = z_homing_config(&setup, &facts);
        assert!(
            cfg.contains("[probe]\npin: ^PG15\nx_offset: 0\ny_offset: 20\nz_offset: 1.5\n"),
            "{cfg}"
        );
        assert!(cfg.contains("endstop_pin: probe:z_virtual_endstop"));
        assert!(cfg.contains("[safe_z_home]"));
        let off = z_homing_off(&setup, &facts);
        assert!(
            off.contains(&"probe".to_string()),
            "the printer's probe is turned off"
        );
        assert!(off.iter().any(|o| o.ends_with("endstop_pin")));
        assert!(z_homing_issues(&setup, &facts).iter().all(|(e, _)| !e));
        setup.laser_z.sensor_pin.clear();
        assert!(z_homing_issues(&setup, &facts).iter().any(|(e, _)| *e));
    }

    #[test]
    fn saved_probe_offset_survives_laser_mode() {
        let printer = "\
[probe]
pin: ^PG15

[extruder]
heater_pin: PA2

#*# <---------------------- SAVE_CONFIG ---------------------->
#*# DO NOT EDIT THIS BLOCK OR BELOW. The contents are auto-generated.
#*#
#*# [extruder]
#*# pid_kp = 26.2
#*#
#*# [probe]
#*# z_offset = 1.235
";
        let off = vec!["extruder".to_string()];
        let laser = switch_text(printer, &off, true);
        assert!(autosave_ok(&laser), "{laser}");
        assert!(laser.contains("#*# [probe]\n#*# z_offset = 1.235"));
        // A file switched by an older version: the block is broken...
        let old = laser.replace("#*# #OL# ", "#OL# #*# ");
        assert!(!autosave_ok(&old));
        // ...a repair keeps laser mode and fixes the block...
        assert_eq!(repair_autosave(&old), laser);
        assert_eq!(repair_autosave(&laser), laser, "nothing to repair");
        // ...and switching (either way) puts it right.
        assert_eq!(switch_text(&old, &off, true), laser);
        assert_eq!(switch_text(&old, &off, false), printer);
        assert!(autosave_ok(printer) && autosave_ok("[printer]\n"));
    }

    #[test]
    fn laser_mode_z_with_a_bltouch_on_the_laser_head() {
        let mut setup = KlipperSetup::default();
        setup.laser_z.kind = ZHomingKind::Probe;
        setup.laser_z.probe_sensor_pin = "PG15".into();
        setup.laser_z.probe_control_pin = "PB6".into();
        setup.laser_z.probe_x_offset = -25.0;
        setup.laser_z.home_xy = Some([100.0, 120.0]);
        let facts = voron_facts();
        let off = z_homing_off(&setup, &facts);
        assert!(
            off.contains(&"probe".to_string()),
            "the print head's probe goes: {off:?}"
        );
        let laser = switch_text(VORON_Z, &off, true);
        assert!(laser.contains("#OL# endstop_pin: PG10\n#OL# position_endstop: -0.5"));
        assert!(laser.contains("#OL# [probe]\n#OL# pin: ^PG15"));
        let cfg = z_homing_config(&setup, &facts);
        assert!(cfg.contains("[bltouch]\nsensor_pin: ^PG15\ncontrol_pin: PB6\nx_offset: -25\ny_offset: 0\nz_offset: 0"), "{cfg}");
        assert!(cfg.contains("[stepper_z]\nendstop_pin: probe:z_virtual_endstop"));
        // The probe (25 mm left of the laser) lands on 100, 120.
        assert!(cfg.contains("home_xy_position: 125, 120"), "{cfg}");
        assert!(z_homing_issues(&setup, &facts).iter().all(|(e, _)| !e));
        // Using the printer's own probe: only the offsets change.
        setup.laser_z.probe_sensor_pin.clear();
        setup.laser_z.probe_control_pin.clear();
        let cfg = z_homing_config(&setup, &facts);
        assert!(
            cfg.contains("[probe]\nx_offset: -25\ny_offset: 0\n"),
            "{cfg}"
        );
        assert!(!z_homing_off(&setup, &facts).contains(&"probe".to_string()));
        // One pin only, or no probe anywhere: errors.
        setup.laser_z.probe_sensor_pin = "PG15".into();
        assert!(z_homing_issues(&setup, &facts).iter().any(|(e, _)| *e));
        setup.laser_z.probe_sensor_pin.clear();
        let mut bare = voron_facts();
        bare.sections.remove("probe");
        assert!(z_homing_issues(&setup, &bare).iter().any(|(e, _)| *e));
    }

    #[test]
    fn z_switch_needs_a_pin_when_the_printer_homes_on_a_probe() {
        let mut setup = KlipperSetup::default();
        let mut facts = voron_facts();
        facts
            .sections
            .get_mut("stepper_z")
            .unwrap()
            .insert("endstop_pin".into(), "probe:z_virtual_endstop".into());
        // Left as in printer mode: a warning that homing may fail.
        let i = z_homing_issues(&setup, &facts);
        assert!(i.len() == 1 && !i[0].0);
        setup.laser_z.kind = ZHomingKind::Switch;
        assert!(z_homing_issues(&setup, &facts).iter().any(|(e, _)| *e));
        setup.laser_z.switch_pin = "^PG12".into();
        assert!(z_homing_issues(&setup, &facts).iter().all(|(e, _)| !e));
        assert!(z_homing_config(&setup, &facts).contains("endstop_pin: ^PG12"));
        assert_eq!(
            describe_off("stepper_z>position_endstop"),
            "[stepper_z] position_endstop"
        );
    }

    #[test]
    fn edits_made_in_laser_mode_survive_switching_back() {
        let off = vec!["extruder".to_string()];
        let laser = switch_text(PRINTER, &off, true);
        let edited = laser.replace("step_pin: PF13", "step_pin: PF14");
        let back = switch_text(&edited, &off, false);
        assert!(back.contains("step_pin: PF14"));
        assert!(back.contains("\n[extruder]\nstep_pin: PF11"));
    }

    #[test]
    fn mode_file_and_include() {
        assert!(is_laser_mode(&mode_file(true)));
        assert!(!is_laser_mode(&mode_file(false)));
        let cfg = "[include mainsail.cfg]\n[include openlaser.cfg]\n[printer]\n";
        let out = use_mode_include(cfg);
        assert!(has_mode_include(&out));
        assert!(!out.contains("[include openlaser.cfg]"), "{out}");
        assert!(
            out.trim_end().ends_with(MODE_INCLUDE_LINE),
            "at the end: {out}"
        );
        // Before the SAVE_CONFIG block, and moved there from the top.
        let out = use_mode_include(&format!("{MODE_INCLUDE_LINE}\n{PRINTER}"));
        let inc = out.find(MODE_INCLUDE_LINE).unwrap();
        assert!(
            inc > out.find("[fan]").unwrap() && inc < out.find("#*# <---").unwrap(),
            "{out}"
        );
        assert_eq!(out.matches(MODE_INCLUDE_LINE).count(), 1);
        assert_eq!(use_mode_include(&out), out, "stable");
    }

    #[test]
    fn includes_are_followed_with_globs_and_folders() {
        let mut files = BTreeMap::new();
        files.insert("printer.cfg".into(), PRINTER.into());
        files.insert("mainsail.cfg".into(), "[pause_resume]\n".into());
        files.insert(
            "heads/laser.cfg".into(),
            "[include ../extra/fans.cfg]\n".into(),
        );
        files.insert("heads/print.cfg".into(), String::new());
        files.insert("extra/fans.cfg".into(), String::new());
        files.insert("old/unused.cfg".into(), String::new());
        let got = loaded_files(&files);
        assert_eq!(
            got,
            vec![
                "printer.cfg",
                "mainsail.cfg",
                "heads/laser.cfg",
                "heads/print.cfg",
                "extra/fans.cfg"
            ]
        );
        assert_eq!(
            sections_in(PRINTER),
            vec![
                "include mainsail.cfg",
                "include heads/*.cfg",
                "stepper_x",
                "extruder",
                "heater_fan nozzle_cooling_fan",
                "tmc2209 extruder",
                "fan",
            ]
        );
    }
}
