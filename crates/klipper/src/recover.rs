// SPDX-License-Identifier: AGPL-3.0-or-later
//! Getting the setup back from a printer Beamistry already installed on,
//! when the app has no machine for it (an install that was never finished
//! in the app, another computer, a reinstalled app).
//!
//! `openlaser.cfg` carries the answers in one comment line (from version
//! 0.2.1 on). Older files are read section by section; on a swappable head
//! the turned-off print-head parts are found from their `#OL#` marks.

use std::collections::{BTreeMap, BTreeSet};

use beamistry_core::{KlipperSetup, LaserOutput, ZAxis};
use serde::{Deserialize, Serialize};

use crate::shared::{OFF_MARK, OPTION_SEP};

/// Starts the comment line that carries the answers.
pub const SETUP_LINE: &str = "# OPENLASER-SETUP: ";

#[derive(Serialize, Deserialize)]
struct Saved {
    klipper: KlipperSetup,
    z: ZAxis,
}

/// The comment line for `openlaser.cfg`.
pub fn setup_line(setup: &KlipperSetup, z: &ZAxis) -> String {
    let json = serde_json::to_string(&Saved {
        klipper: setup.clone(),
        z: z.clone(),
    })
    .unwrap_or_default();
    format!("{SETUP_LINE}{json}")
}

/// What could be recovered.
#[derive(Debug, Clone, PartialEq)]
pub struct Recovered {
    pub setup: KlipperSetup,
    /// Only from files with the answers line.
    pub z: Option<ZAxis>,
    /// Read section by section from an older file: check the answers.
    pub partial: bool,
}

/// The setup from `openlaser.cfg` (and, for a swappable head, the other
/// config files). `None` if this isn't Beamistry's file.
pub fn recover(openlaser_cfg: &str, files: &BTreeMap<String, String>) -> Option<Recovered> {
    let mut found = None;
    for line in openlaser_cfg.lines() {
        if let Some(json) = line.strip_prefix(SETUP_LINE) {
            if let Ok(s) = serde_json::from_str::<Saved>(json) {
                found = Some(Recovered {
                    setup: s.klipper,
                    z: Some(s.z),
                    partial: false,
                });
            }
        }
    }
    let mut r = match found {
        Some(r) => r,
        None => from_sections(openlaser_cfg)?,
    };
    // A swappable head: what laser mode turned off, from the files
    // themselves (the truth, even if the answers are older).
    let marked = marked_sections(files);
    if !marked.is_empty() {
        r.setup.shared_pins = true;
        r.setup.head_sections = marked;
    }
    Some(r)
}

/// Reads an older `openlaser.cfg`: pins from Beamistry's own sections.
fn from_sections(cfg: &str) -> Option<Recovered> {
    let sections = parse(cfg);
    let (output, laser) = if let Some(s) = sections.get("pwm_tool openlaser_laser") {
        (LaserOutput::PwmTool, s)
    } else {
        (
            LaserOutput::OutputPin,
            sections.get("output_pin openlaser_laser")?,
        )
    };
    let mut setup = KlipperSetup {
        output,
        ..Default::default()
    };
    let pin = laser.get("pin").cloned().unwrap_or_default();
    setup.inverted = pin.contains('!');
    setup.laser_pin = pin.replace('!', "");
    setup.hardware_pwm = laser
        .get("hardware_pwm")
        .is_some_and(|v| v.eq_ignore_ascii_case("true"));
    if let Some(c) = laser.get("cycle_time").and_then(|v| v.parse::<f64>().ok()) {
        if c > 0.0 {
            setup.pwm_hz = (1.0 / c).round();
        }
    }
    let pin_of = |name: &str| {
        sections
            .get(name)
            .and_then(|s| s.get("pin"))
            .cloned()
            .unwrap_or_default()
    };
    setup.power_pin = pin_of("output_pin openlaser_power");
    setup.air_assist_pin = pin_of("output_pin openlaser_air");
    setup.door_pin = pin_of("gcode_button openlaser_door");
    setup.flame_pin = pin_of("gcode_button openlaser_flame");
    Some(Recovered {
        setup,
        z: None,
        partial: true,
    })
}

/// Sections and their single-line options (lower-case names).
fn parse(cfg: &str) -> BTreeMap<String, BTreeMap<String, String>> {
    let mut out: BTreeMap<String, BTreeMap<String, String>> = BTreeMap::new();
    let mut current = None;
    for line in cfg.lines() {
        let l = line.split('#').next().unwrap_or("").trim_end();
        if l.starts_with('[') && l.ends_with(']') {
            let name = l[1..l.len() - 1]
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
                .to_lowercase();
            out.entry(name.clone()).or_default();
            current = Some(name);
        } else if !l.starts_with([' ', '\t']) {
            if let (Some(c), Some((k, v))) = (&current, l.split_once([':', '='])) {
                out.get_mut(c)
                    .unwrap()
                    .insert(k.trim().to_lowercase(), v.trim().to_string());
            }
        }
    }
    out
}

/// What laser mode turned off, from the `#OL#` marks in the config files:
/// whole sections, and single option lines (`section>option`).
pub fn marked_sections(files: &BTreeMap<String, String>) -> Vec<String> {
    let mut out = BTreeSet::new();
    for text in files.values() {
        let mut current: Option<String> = None;
        let mut current_marked = false;
        let mut in_autosave = false;
        for line in text.lines() {
            // Marked at the start, or inside the SAVE_CONFIG prefix.
            let inner = line
                .strip_prefix("#*# ")
                .and_then(|r| r.strip_prefix(OFF_MARK))
                .map(|r| format!("#*# {r}"));
            let (marked, rest) = match (line.strip_prefix(OFF_MARK), &inner) {
                (Some(r), _) => (true, r),
                (None, Some(r)) => (true, r.as_str()),
                (None, None) => (false, line),
            };
            let mut body = rest;
            if body.starts_with("#*# <---") {
                in_autosave = true;
            }
            if in_autosave {
                body = body
                    .strip_prefix("#*#")
                    .map_or("", |b| b.strip_prefix(' ').unwrap_or(b));
            }
            let bare = body.split('#').next().unwrap_or("").trim_end();
            if bare.starts_with('[') && bare.ends_with(']') {
                let name = bare[1..bare.len() - 1]
                    .split_whitespace()
                    .collect::<Vec<_>>()
                    .join(" ")
                    .to_lowercase();
                if marked {
                    out.insert(name.clone());
                }
                current = Some(name);
                current_marked = marked;
                continue;
            }
            if marked && !current_marked && !bare.is_empty() && !bare.starts_with([' ', '\t']) {
                if let (Some(c), Some((k, _))) = (&current, bare.split_once([':', '='])) {
                    out.insert(format!("{c}{OPTION_SEP}{}", k.trim().to_lowercase()));
                }
            }
        }
    }
    out.into_iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shared::switch_text;

    #[test]
    fn answers_line_round_trips() {
        let mut setup = KlipperSetup {
            laser_pin: "toolhead:PA2".into(),
            shared_pins: true,
            ..Default::default()
        };
        setup.laser_z.kind = beamistry_core::ZHomingKind::Switch;
        let z = ZAxis {
            focus_height_mm: 31.5,
            ..Default::default()
        };
        let cfg = format!(
            "# Beamistry\n{}\n[pwm_tool openlaser_laser]\npin: x\n",
            setup_line(&setup, &z)
        );
        let r = recover(&cfg, &BTreeMap::new()).unwrap();
        assert!(!r.partial);
        assert_eq!(r.setup.laser_pin, "toolhead:PA2");
        assert_eq!(r.setup.laser_z.kind, beamistry_core::ZHomingKind::Switch);
        assert_eq!(r.z.unwrap().focus_height_mm, 31.5);
    }

    #[test]
    fn older_files_are_read_section_by_section() {
        let cfg = "\
[pwm_tool openlaser_laser]
pin: !PB7
hardware_pwm: True
cycle_time: 0.001000
value: 0

[output_pin openlaser_power]
pin: PA2

[output_pin openlaser_air]
pin: PC1 # pump

[gcode_button openlaser_door]
pin: ^PG9
press_gcode:
  _OPENLASER_SAFE_OFF
";
        let printer = "[stepper_z]\nendstop_pin: PG10\nposition_endstop: 0.5\n\n[extruder]\nheater_pin: PA2\n\n[fan]\npin: PC1\n";
        let laser = switch_text(
            printer,
            &[
                "extruder".into(),
                "fan".into(),
                "stepper_z>position_endstop".into(),
            ],
            true,
        );
        let mut files = BTreeMap::new();
        files.insert("printer.cfg".to_string(), laser);
        let r = recover(cfg, &files).unwrap();
        assert!(r.partial && r.z.is_none());
        let s = r.setup;
        assert_eq!(
            (s.laser_pin.as_str(), s.inverted, s.hardware_pwm),
            ("PB7", true, true)
        );
        assert_eq!(s.pwm_hz, 1000.0);
        assert_eq!(s.power_pin, "PA2");
        assert_eq!(s.air_assist_pin, "PC1");
        assert_eq!(s.door_pin, "^PG9");
        assert!(s.shared_pins);
        assert_eq!(
            s.head_sections,
            ["extruder", "fan", "stepper_z>position_endstop"]
        );
        // Not Beamistry's file.
        assert!(recover("[printer]\nkinematics: corexy\n", &BTreeMap::new()).is_none());
    }
}
