// SPDX-License-Identifier: GPL-3.0-or-later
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

use openlaser_core::KlipperSetup;

use crate::{normalize_pin, PrinterFacts};

/// Included from `printer.cfg`; switches `openlaser.cfg` on and off.
pub const MODE_FILE: &str = "openlaser-mode.cfg";
pub const MODE_INCLUDE_LINE: &str = "[include openlaser-mode.cfg]";
/// Prefix for lines OpenLaser turned off for laser mode.
pub const OFF_MARK: &str = "#OL# ";
/// Marker for the autosave block Klipper's SAVE_CONFIG writes.
const AUTOSAVE_MARK: &str = "#*# <---------------------- SAVE_CONFIG ---------------------->";

/// The mode file's text.
pub fn mode_file(laser: bool) -> String {
    if laser {
        format!(
            "# Written by OpenLaser: LASER MODE.\n# The print head's sections are turned off (lines starting with {}).\n# Switch back to printer mode from OpenLaser; don't edit this file.\n[include openlaser.cfg]\n",
            OFF_MARK.trim()
        )
    } else {
        "# Written by OpenLaser: PRINTER MODE.\n# Switch to laser mode from OpenLaser; don't edit this file.\n".to_string()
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

/// What switching to laser mode turns off.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct HeadPlan {
    /// Sections turned off in laser mode.
    pub off: Vec<String>,
    /// (section, pin): a laser pin used by something that can't be turned off.
    pub blocked: Vec<(String, String)>,
    /// Sections that mention a turned-off section in a list the user must
    /// edit by hand (e.g. a controller fan watching several heaters).
    pub mentions: Vec<String>,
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
    // Lists that mention a turned-off heater need a hand edit.
    for (name, opts) in &facts.sections {
        if off.contains(name) {
            continue;
        }
        for key in ["heater", "heaters", "stepper"] {
            if let Some(v) = opts.get(key) {
                if v.split(',').any(|x| off.contains(x.trim())) {
                    plan.mentions.push(name.clone());
                }
            }
        }
    }
    plan.off = off.into_iter().collect();
    plan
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
    if !laser {
        return text
            .split_inclusive('\n')
            .map(|l| l.strip_prefix(OFF_MARK).unwrap_or(l))
            .collect();
    }
    let off: BTreeSet<String> = off.iter().map(|s| normalize_section(s)).collect();
    let mut out = String::with_capacity(text.len() + 256);
    let mut current: Option<String> = None;
    let mut in_autosave = false;
    for line in text.split_inclusive('\n') {
        if line.starts_with(OFF_MARK) {
            out.push_str(line);
            continue;
        }
        let bare = line.trim_end_matches(['\r', '\n']);
        if bare.starts_with(AUTOSAVE_MARK) {
            in_autosave = true;
            current = None;
        } else if in_autosave {
            if let Some(rest) = bare.strip_prefix("#*#") {
                if let Some(h) = header(rest.trim()) {
                    current = Some(h);
                }
            }
        } else if let Some(h) = header(bare) {
            current = Some(h);
        }
        let mark =
            current.as_ref().is_some_and(|c| off.contains(c)) && !bare.starts_with(AUTOSAVE_MARK);
        if mark {
            out.push_str(OFF_MARK);
        }
        out.push_str(line);
    }
    out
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

/// Makes printer.cfg include the mode file instead of `openlaser.cfg`
/// directly (an earlier normal install may have added that).
pub fn use_mode_include(printer_cfg: &str) -> String {
    let mut out = String::with_capacity(printer_cfg.len() + 64);
    let mut have = has_mode_include(printer_cfg);
    for line in printer_cfg.split_inclusive('\n') {
        let code = line.split('#').next().unwrap_or("").trim();
        if code.eq_ignore_ascii_case(crate::INCLUDE_LINE) {
            if !have {
                out.push_str(MODE_INCLUDE_LINE);
                out.push('\n');
                have = true;
            }
            continue;
        }
        out.push_str(line);
    }
    if have {
        return out;
    }
    // Same placement as the normal include: before the first section.
    crate::add_include(&out).replacen(crate::INCLUDE_LINE, MODE_INCLUDE_LINE, 1)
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
        assert!(
            laser.contains("#OL# #*# [extruder]\n#OL# #*# control = pid\n#OL# #*# pid_kp = 26.2")
        );
        assert!(
            laser.contains("\n#*# [bed_mesh default]\n#*# version = 1"),
            "mesh kept"
        );
        assert!(laser.contains("\n#*# <---------------------- SAVE_CONFIG"));
        // Switching twice changes nothing more; switching back restores exactly.
        assert_eq!(switch_text(&laser, &off, true), laser);
        assert_eq!(switch_text(&laser, &off, false), PRINTER);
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
        let fresh = use_mode_include("[printer]\nkinematics: corexy\n");
        assert!(fresh.starts_with(MODE_INCLUDE_LINE), "{fresh}");
        assert_eq!(use_mode_include(&fresh), fresh);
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
