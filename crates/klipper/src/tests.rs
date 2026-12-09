// SPDX-License-Identifier: AGPL-3.0-or-later
use super::*;
use serde_json::json;

/// A Voron-like printer with Mainsail macros and a toolchanger.
fn voron() -> Value {
    json!({
        "mcu": {"serial": "/dev/serial/by-id/x"},
        "mcu toolhead": {"canbus_uuid": "abc"},
        "printer": {"kinematics": "corexy"},
        "stepper_x": {"step_pin": "PF13", "dir_pin": "!PF12", "position_max": 350.0, "position_min": 0.0},
        "stepper_y": {"step_pin": "PG0", "dir_pin": "PG1", "position_max": 350.0},
        "stepper_z": {"step_pin": "PF11", "position_max": 340.0},
        "fan": {"pin": "toolhead:PA1"},
        "heater_bed": {"heater_pin": "PA3", "sensor_pin": "PF3"},
        "probe": {"pin": "^toolhead:PB6"},
        "fan_generic exhaust": {"pin": "PD13"},
        "virtual_sdcard": {"path": "~/printer_data/gcodes"},
        "pause_resume": {},
        "toolchanger": {},
        "tool T0": {"tool_number": 0},
        "tool T1": {"tool_number": 1},
        "gcode_macro pause": {"rename_existing": "PAUSE_BASE", "gcode": "PAUSE_BASE"},
        "gcode_macro resume": {"rename_existing": "RESUME_BASE", "gcode": "RESUME_BASE"},
        "gcode_macro cancel_print": {"rename_existing": "CANCEL_PRINT_BASE", "gcode": "CANCEL_PRINT_BASE"},
        "gcode_macro t0": {"gcode": "SELECT_TOOL T=0"},
        "gcode_macro t1": {"gcode": "SELECT_TOOL T=1"}
    })
}

fn plain() -> Value {
    json!({
        "mcu": {},
        "printer": {"kinematics": "cartesian"},
        "stepper_x": {"position_max": 220},
        "stepper_y": {"position_max": "220"},
        "virtual_sdcard": {"path": "x"},
        "fan": {"pin": "PA8"}
    })
}

fn validate_(s: &KlipperSetup, f: &PrinterFacts) -> Vec<Issue> {
    validate(
        s,
        &ZAxis {
            present: true,
            ..Default::default()
        },
        f,
    )
}

fn generate_(s: &KlipperSetup, f: &PrinterFacts, v: &str) -> String {
    generate(
        s,
        &ZAxis {
            present: true,
            ..Default::default()
        },
        f,
        v,
    )
}

fn setup(pin: &str) -> KlipperSetup {
    KlipperSetup {
        laser_pin: pin.into(),
        ..Default::default()
    }
}

#[test]
fn reads_basic_facts() {
    let f = analyse(&voron(), None);
    assert_eq!(f.kinematics.as_deref(), Some("corexy"));
    assert_eq!(f.bed_size(), Some((350.0, 350.0)));
    assert_eq!(f.z_max, Some(340.0));
    assert!(f.has_probe && f.has_toolchanger && f.has_pause_resume && f.has_virtual_sdcard);
    assert_eq!(f.tools, vec![0, 1]);
    assert_eq!(f.generic_fans, vec!["exhaust".to_string()]);
    assert!(f.mcus.contains(&"toolhead".to_string()));
    assert!(!f.already_installed);
}

#[test]
fn toolhead_limits_win_over_stepper_sections() {
    let th =
        json!({"axis_minimum": [-5.0, 0.0, 0.0, 0.0], "axis_maximum": [300.0, 310.0, 250.0, 0.0]});
    let f = analyse(&voron(), Some(&th));
    assert_eq!(f.bed_size(), Some((305.0, 310.0)));
    assert_eq!(f.z_max, Some(250.0));
}

#[test]
fn pins_are_normalised() {
    assert_eq!(normalize_pin("^!pa1").as_deref(), Some("mcu:PA1"));
    assert_eq!(
        normalize_pin(" toolhead:^gpio5 ").as_deref(),
        Some("toolhead:GPIO5")
    );
    assert_eq!(normalize_pin("probe:z_virtual_endstop"), None);
    assert_eq!(normalize_pin(""), None);
}

#[test]
fn used_pin_is_an_error() {
    let f = analyse(&voron(), None);
    let issues = validate_(&setup("toolhead:pa1"), &f);
    assert!(issues
        .iter()
        .any(|i| i.level == Level::Error && i.message.contains("[fan]")));
}

#[test]
fn unknown_mcu_is_an_error() {
    let f = analyse(&plain(), None);
    let issues = validate_(&setup("ebb:PB3"), &f);
    assert!(issues
        .iter()
        .any(|i| i.level == Level::Error && i.message.contains("'ebb'")));
}

#[test]
fn free_pin_on_plain_printer_has_no_errors() {
    let f = analyse(&plain(), None);
    let issues = validate_(&setup("PA0"), &f);
    assert!(issues.iter().all(|i| i.level != Level::Error), "{issues:?}");
}

#[test]
fn toolchanger_without_tool_warns() {
    let f = analyse(&voron(), None);
    let issues = validate_(&setup("PD15"), &f);
    assert!(issues
        .iter()
        .any(|i| i.level == Level::Warning && i.message.contains("toolchanger")));
}

#[test]
fn foreign_m3_is_a_conflict_but_ours_is_not() {
    let mut s = plain();
    s["gcode_macro m3"] = json!({"gcode": "SET_SPINDLE"});
    assert_eq!(analyse(&s, None).conflicting_macros, vec!["M3"]);
    s["gcode_macro m3"] = json!({"gcode": "SET_PIN PIN=openlaser_laser VALUE=1"});
    assert!(analyse(&s, None).conflicting_macros.is_empty());
}

#[test]
fn pause_hook_detection() {
    assert_eq!(analyse(&plain(), None).pause_hooks, PauseHooks::Wrappers);
    assert_eq!(
        analyse(&voron(), None).pause_hooks,
        PauseHooks::ClientMacros {
            user_defined: false,
            configured: false
        }
    );
    let mut v = voron();
    v["gcode_macro _client_variable"] = json!({"variable_user_pause_macro": "\"\"", "gcode": ""});
    assert_eq!(
        analyse(&v, None).pause_hooks,
        PauseHooks::ClientMacros {
            user_defined: true,
            configured: false
        }
    );
    assert!(manual_steps(&analyse(&v, None)).is_some());
    let mut c = plain();
    c["gcode_macro pause"] = json!({"rename_existing": "BASE_PAUSE", "gcode": "BASE_PAUSE"});
    assert_eq!(
        analyse(&c, None).pause_hooks,
        PauseHooks::Manual {
            pause_ok: false,
            cancel_ok: true
        }
    );
}

#[test]
fn generated_config_has_safety_and_requested_parts() {
    let f = analyse(&voron(), None);
    let s = KlipperSetup {
        laser_pin: "PD15".into(),
        air_assist_pin: "PD14".into(),
        exhaust_fan: "exhaust".into(),
        door_pin: "^PG11".into(),
        laser_tool: Some(1),
        ..Default::default()
    };
    assert!(validate_(&s, &f).iter().all(|i| i.level != Level::Error));
    let cfg = generate_(&s, &f, "0.1.0");
    for needle in [
        "[pwm_tool openlaser_laser]",
        "maximum_mcu_duration: 2",
        "pin: PD15",
        "shutdown_value: 0",
        "[output_pin openlaser_air]",
        "[gcode_button openlaser_door]",
        "T1 ; pick up the laser tool",
        "G0 Z{z} F600",
        "params.FOCUS|default(20.000)",
        "SET_FAN_SPEED FAN=exhaust SPEED=1",
        "[gcode_macro _CLIENT_VARIABLE]",
        "variable_user_pause_macro : \"_OPENLASER_SAFE_OFF\"",
        "[gcode_macro OPENLASER_RESUME]",
    ] {
        assert!(cfg.contains(needle), "missing {needle:?} in:\n{cfg}");
    }
    // Mainsail already wraps PAUSE: we must not define it again.
    assert!(!cfg.contains("[gcode_macro PAUSE]"));
    // Always declared (Klipper merges repeated sections).
    assert!(cfg.contains("[pause_resume]"));
}

#[test]
fn plain_printer_gets_wrappers_and_pause_resume() {
    let mut p = plain();
    p.as_object_mut().unwrap().remove("pause_resume");
    let f = analyse(&p, None);
    let cfg = generate_(&setup("PA0"), &f, "0.1.0");
    assert!(cfg.contains("[pause_resume]"));
    assert!(cfg.contains("[gcode_macro PAUSE]\n"));
    assert!(cfg.contains("rename_existing: BASE_CANCEL_PRINT"));
    // Generated sections are all distinct.
    let headers: Vec<_> = cfg.lines().filter(|l| l.starts_with('[')).collect();
    let unique: BTreeSet<_> = headers.iter().collect();
    assert_eq!(headers.len(), unique.len());
}

#[test]
fn include_goes_before_first_section_and_keeps_save_config() {
    let cfg = "# My printer\n\n[mcu]\nserial: x\n\n#*# <---------------------- SAVE_CONFIG ---------------------->\n#*# [probe]\n#*# z_offset = 1\n";
    let out = add_include(cfg);
    assert!(out.starts_with("# My printer\n\n[include openlaser.cfg]\n\n[mcu]"));
    assert!(out.ends_with("#*# z_offset = 1\n"));
    assert!(has_include(&out));
    assert_eq!(add_include(&out), out, "adding twice changes nothing");
    assert!(!has_include("# [include openlaser.cfg]\n"));
}

/// Installing twice must give the same config: our own macros are not "the user's".
#[test]
fn reinstall_is_stable() {
    for printer in [voron(), plain()] {
        let s = setup("PD15");
        let first = analyse(&printer, None);
        let cfg = generate_(&s, &first, "0.1.0");
        // Simulate Klipper loading the generated sections.
        let mut loaded = printer.clone();
        let mut current: Option<String> = None;
        let mut desc = String::new();
        let mut gcode = String::new();
        let flush = |name: &Option<String>, desc: &str, gcode: &str, loaded: &mut Value| {
            if let Some(n) = name {
                loaded[n.to_lowercase()] = json!({"description": desc, "gcode": gcode});
            }
        };
        for line in cfg.lines() {
            if line.starts_with('[') {
                flush(&current, &desc, &gcode, &mut loaded);
                current = Some(line.trim_matches(['[', ']']).to_string());
                desc.clear();
                gcode.clear();
            } else if let Some(d) = line.strip_prefix("description: ") {
                desc = d.to_string();
            } else if line.starts_with("  ") {
                gcode.push_str(line);
            }
        }
        flush(&current, &desc, &gcode, &mut loaded);
        let second = analyse(&loaded, None);
        assert!(
            second.conflicting_macros.is_empty(),
            "{:?}",
            second.conflicting_macros
        );
        assert_eq!(
            generate_(&s, &second, "0.1.0"),
            cfg,
            "config changed on reinstall"
        );
        assert!(manual_steps(&second).is_none());
    }
}

#[test]
fn outputs_become_devices() {
    let mut v = voron();
    v["output_pin caselight"] = json!({"pin": "PE5", "pwm": true});
    v["neopixel sb_leds"] = json!({"pin": "toolhead:PD3"});
    let f = analyse(&v, None);
    let find = |section: &str| {
        f.outputs
            .iter()
            .find(|o| o.section == section)
            .cloned()
            .unwrap()
    };
    assert_eq!(find("fan").control, DeviceControl::KlipperPartFan);
    let exhaust = find("fan_generic exhaust").to_device();
    assert_eq!(exhaust.kind, DeviceKind::Exhaust);
    assert!(exhaust.during_job);
    let light = find("output_pin caselight").to_device();
    assert_eq!(light.kind, DeviceKind::Light);
    assert_eq!(light.name, "Caselight");
    assert_eq!(
        light.control,
        DeviceControl::KlipperPin {
            name: "caselight".into(),
            pwm: true
        }
    );
    assert_eq!(
        find("neopixel sb_leds").control,
        DeviceControl::KlipperLed {
            name: "sb_leds".into()
        }
    );
}

#[test]
fn laser_power_output_and_inverted_signal() {
    let f = analyse(&voron(), None);
    let s = KlipperSetup {
        laser_pin: "PD15".into(),
        inverted: true,
        power_pin: "PD14".into(),
        power_delay_s: 1.5,
        laser_tool: Some(1),
        ..Default::default()
    };
    let issues = validate_(&s, &f);
    assert!(issues.iter().all(|i| i.level != Level::Error), "{issues:?}");
    // With the power switched, the inverted signal is not a warning.
    assert!(
        issues.iter().all(|i| i.level != Level::Warning),
        "{issues:?}"
    );
    let cfg = generate_(&s, &f, "0.1.0");
    for needle in [
        "pin: !PD15",
        "[output_pin openlaser_power]",
        "SET_PIN PIN=openlaser_power VALUE=1",
        "G4 P1500",
        "SET_PIN PIN=openlaser_power VALUE=0",
    ] {
        assert!(cfg.contains(needle), "missing {needle:?} in:\n{cfg}");
    }
    // Power comes on in OPENLASER_START and before RESUME, never in M3.
    let start = &cfg[cfg.find("[gcode_macro OPENLASER_START]").unwrap()..];
    assert!(start[..start.find("\n\n[").unwrap()].contains("_OPENLASER_POWER_ON"));
    let resume = &cfg[cfg.find("[gcode_macro OPENLASER_RESUME]").unwrap()..];
    let (p, r) = (
        resume.find("_OPENLASER_POWER_ON").unwrap(),
        resume.find("  RESUME").unwrap(),
    );
    assert!(p < r, "power on before resuming");
    let m3 = &cfg[cfg.find("[gcode_macro M3]").unwrap()..];
    assert!(!m3[..m3.find("\n\n").unwrap()].contains("openlaser_power"));
    // SAFE_OFF cuts the power.
    let off = &cfg[cfg.find("[gcode_macro _OPENLASER_SAFE_OFF]").unwrap()..];
    assert!(off[..off.find("\n\n").unwrap()].contains("openlaser_power VALUE=0"));
}

#[test]
fn inverted_without_power_switch_warns_and_heater_pin_is_explained() {
    let f = analyse(&voron(), None);
    let s = KlipperSetup {
        laser_pin: "!PD15".into(),
        ..Default::default()
    };
    let issues = validate_(&s, &f);
    assert!(issues.iter().any(
        |i| i.level == Level::Warning && i.message.contains("can fire while the board starts")
    ));
    assert!(generate_(&s, &f, "x").contains("pin: !PD15"));

    let mut settings = voron();
    settings["extruder1"] = json!({"heater_pin": "PB3"});
    let f = analyse(&settings, None);
    let s = KlipperSetup {
        laser_pin: "PD15".into(),
        power_pin: "PB3".into(),
        ..Default::default()
    };
    assert!(validate_(&s, &f)
        .iter()
        .any(|i| i.level == Level::Error && i.message.contains("heater output of [extruder1]")));
}

#[test]
fn compatibility_mode_uses_output_pin_and_warns() {
    let f = analyse(&voron(), None);
    let s = KlipperSetup {
        laser_pin: "PD15".into(),
        output: beamistry_core::LaserOutput::OutputPin,
        ..Default::default()
    };
    let cfg = generate_(&s, &f, "x");
    assert!(cfg.contains("[output_pin openlaser_laser]") && cfg.contains("pwm: True"));
    assert!(!cfg.contains("maximum_mcu_duration"));
    assert!(validate_(&s, &f)
        .iter()
        .any(|i| i.message.contains("Compatibility mode")));
}

fn hermit_crab() -> Value {
    let mut v = voron();
    v["extruder"] = json!({"step_pin": "PF11", "heater_pin": "PC8", "sensor_pin": "PF4"});
    v["heater_fan nozzle_cooling_fan"] = json!({"pin": "PC6"});
    v["tmc2209 extruder"] = json!({"uart_pin": "PF9"});
    v["controller_fan electronics"] = json!({"pin": "PD12", "heater": "heater_bed"});
    // Klipper reports defaults too: this one watches the extruder.
    v["controller_fan hotend_board"] =
        json!({"pin": "PD13", "heater": "extruder", "stepper": "stepper_x, extruder"});
    v
}

#[test]
fn swappable_head_turns_print_head_off_instead_of_erroring() {
    let f = analyse(&hermit_crab(), None);
    let mut s = KlipperSetup {
        laser_pin: "PA8".into(),
        power_pin: "PC8".into(),
        air_assist_pin: "PC6".into(),
        laser_tool: Some(1),
        ..Default::default()
    };
    // Without the option: the shared pins are errors.
    assert!(validate_(&s, &f)
        .iter()
        .any(|i| i.level == Level::Error && i.message.contains("[extruder]")));
    s.shared_pins = true;
    let issues = validate_(&s, &f);
    assert!(issues.iter().all(|i| i.level != Level::Error), "{issues:?}");
    let plan = shared::head_plan(&s, &f);
    assert_eq!(
        plan.off,
        vec![
            "extruder",
            "heater_fan nozzle_cooling_fan",
            "tmc2209 extruder"
        ],
        "the TMC driver of the extruder goes with it"
    );
    assert!(plan.blocked.is_empty());
    let cfg = generate_(&s, &f, "x");
    assert!(
        cfg.contains("[gcode_macro SAVE_CONFIG]")
            && cfg.contains("rename_existing: _OPENLASER_SAVE_CONFIG_BASE")
    );
}

#[test]
fn swappable_head_never_turns_off_steppers() {
    let f = analyse(&hermit_crab(), None);
    let s = KlipperSetup {
        laser_pin: "PF13".into(), // stepper_x step pin
        shared_pins: true,
        laser_tool: Some(1),
        ..Default::default()
    };
    let plan = shared::head_plan(&s, &f);
    assert!(plan.off.is_empty());
    assert_eq!(plan.blocked.len(), 1);
    assert!(validate_(&s, &f)
        .iter()
        .any(|i| i.level == Level::Error && i.message.contains("stepper_x")));
}

#[test]
fn safety_sensors_stop_the_laser_in_klipper() {
    let f = analyse(&voron(), None);
    let s = KlipperSetup {
        laser_pin: "PD15".into(),
        flame_pin: "^!PG12".into(),
        watch_sensor: "temperature_sensor chamber".into(),
        watch_max_c: 60.0,
        ..Default::default()
    };
    assert!(validate_(&s, &f).iter().all(|i| i.level != Level::Error));
    let cfg = generate_(&s, &f, "0.1.0");
    for needle in [
        "[gcode_button openlaser_flame]",
        "pin: ^!PG12",
        "[delayed_gcode _openlaser_watch]",
        "printer[\"temperature_sensor chamber\"].temperature",
        "t > 60.0",
        "[gcode_macro _OPENLASER_ALARM]",
        "_OPENLASER_SAFE_OFF",
    ] {
        assert!(cfg.contains(needle), "missing {needle}\n{cfg}");
    }
    // Same pin twice is an error.
    let clash = KlipperSetup {
        flame_pin: "PD15".into(),
        ..s
    };
    assert!(validate_(&clash, &f)
        .iter()
        .any(|i| i.level == Level::Error));
}

#[test]
fn probe_macros_only_with_a_probe() {
    let setup = KlipperSetup::default();
    let mut z = ZAxis::default();
    let mut facts = analyse(&voron(), None);
    facts.has_probe = false;
    let cfg = generate(&setup, &z, &facts, "test");
    assert!(!cfg.contains("OPENLASER_PROBE_FOCUS"));
    facts.has_probe = true;
    z.probe_offset_mm = Some(-2.25);
    let cfg = generate(&setup, &z, &facts, "test");
    let m = &cfg[cfg.find("[gcode_macro OPENLASER_PROBE_FOCUS]").unwrap()..];
    assert!(m.contains("cfg.bltouch if 'bltouch' in cfg"));
    assert!(m.contains("G0 X{x - pr.x_offset} Y{y - pr.y_offset}"));
    assert!(m.contains("PROBE\n  _OPENLASER_PROBE_FOCUS_Z OFFSET={params.OFFSET|default(-2.250)}"));
    assert!(cfg.contains("RESPOND MSG=\"OPENLASER_PROBE_Z={printer.probe.last_z_result}\""));
}

#[test]
fn clean_laser_mode_keeps_only_the_machine() {
    let mut v = voron();
    v["extruder"] = json!({"heater_pin": "toolhead:PA2", "sensor_pin": "toolhead:PA3"});
    v["tmc2209 extruder"] = json!({"uart_pin": "toolhead:PA4"});
    v["heater_fan hotend_fan"] = json!({"pin": "toolhead:PA0", "heater": "extruder"});
    v["verify_heater heater_bed"] = json!({});
    v["bed_mesh"] = json!({});
    v["bed_mesh default"] = json!({});
    v["quad_gantry_level"] = json!({});
    v["filament_switch_sensor runout"] = json!({"switch_pin": "PG12"});
    v["tmc2209 stepper_x"] = json!({"uart_pin": "PC4"});
    v["controller_fan drivers"] = json!({"pin": "PD12"});
    let f = analyse(&v, None);
    let mut s = setup("toolhead:PA2");
    s.shared_pins = true;
    s.exhaust_fan = "exhaust".into();
    // Not clean: only what shares a pin, the bed stays.
    let off = shared::head_plan(&s, &f).off;
    assert!(off.contains(&"extruder".to_string()));
    assert!(!off.contains(&"bed_mesh".to_string()));
    assert!(!off.contains(&"heater_bed".to_string()));
    // Clean, without the bed.
    s.clean_laser = true;
    s.laser_bed = false;
    let off = shared::head_plan(&s, &f).off;
    for gone in [
        "extruder",
        "tmc2209 extruder",
        "heater_fan hotend_fan",
        "fan",
        "bed_mesh",
        "bed_mesh default",
        "quad_gantry_level",
        "filament_switch_sensor runout",
        "heater_bed",
        "verify_heater heater_bed",
    ] {
        assert!(off.contains(&gone.to_string()), "{gone} stays: {off:?}");
    }
    for kept in [
        "stepper_x",
        "tmc2209 stepper_x",
        "controller_fan drivers",
        "fan_generic exhaust",
        "printer",
        "mcu",
        "probe",
        "virtual_sdcard",
        "gcode_macro pause",
    ] {
        assert!(!off.contains(&kept.to_string()), "{kept} is off: {off:?}");
    }
    // The bed guide's macro and the frame include are in laser mode's file.
    let cfg = generate_(&s, &f, "t");
    assert!(cfg.contains("[gcode_macro OPENLASER_FREE_JOG]"));
    assert!(cfg.contains("enable_force_move: True"));
    assert!(cfg.trim_end().ends_with("[include openlaser-frame.cfg]"));
    // Not for a laser that's always fitted.
    let cfg = generate_(&setup("PB7"), &f, "t");
    assert!(!cfg.contains("FREE_JOG") && !cfg.contains("openlaser-frame"));
}
