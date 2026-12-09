// SPDX-License-Identifier: AGPL-3.0-or-later
//! Macros built from cards, for people who don't speak G-code: "Home all
//! axes", "Move to X 10 Y 10", "Set Cooling fan to 60 %", "Wait 2 seconds",
//! "Repeat 3 times". Cards turn into G-code for Klipper or GRBL; the result
//! is what runs, so macros made of cards work everywhere macros do.

use std::fmt::Write as _;

use serde::{Deserialize, Serialize};

use crate::devices::Device;
use crate::machine::Firmware;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Axes {
    #[default]
    All,
    Xy,
    Z,
}

/// Where Park goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Spot {
    #[default]
    FrontLeft,
    FrontRight,
    BackLeft,
    BackRight,
    Centre,
}

impl Spot {
    pub const ALL: [Spot; 5] = [
        Spot::FrontLeft,
        Spot::FrontRight,
        Spot::BackLeft,
        Spot::BackRight,
        Spot::Centre,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Spot::FrontLeft => "front left",
            Spot::FrontRight => "front right",
            Spot::BackLeft => "back left",
            Spot::BackRight => "back right",
            Spot::Centre => "the centre",
        }
    }
}

/// One step of a macro.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Card {
    Home {
        axes: Axes,
    },
    /// Move to a position; axes left as None stay where they are.
    Move {
        x: Option<f64>,
        y: Option<f64>,
        z: Option<f64>,
        speed: f64,
        relative: bool,
    },
    /// Move to a corner or the middle of the bed.
    Park {
        spot: Spot,
    },
    /// Move Z to focus on the material, plus an offset.
    Focus {
        offset: f64,
    },
    LaserOff,
    /// A fan, light, pump… at a level (0 = off).
    Device {
        device: String,
        level_pct: f64,
    },
    Wait {
        seconds: f64,
    },
    /// Wait until all moves are finished.
    Finish,
    /// Heat (or cool) a heater; optionally wait until it's there.
    Heat {
        heater: String,
        target: f64,
        wait: bool,
    },
    /// Wait until a sensor is below (or above) a temperature.
    WaitTemp {
        sensor: String,
        below: bool,
        value: f64,
    },
    /// Show a message on the printer's screen and in the console.
    Message {
        text: String,
    },
    Pause,
    /// Do the cards inside this many times.
    Repeat {
        times: u32,
        cards: Vec<Card>,
    },
    /// Run a printer macro (Klipper) by name.
    RunMacro {
        name: String,
    },
    /// Any G-code, for the rest.
    Gcode {
        code: String,
    },
}

/// Card kinds, for the palette: (group, label, a fresh card).
pub fn palette() -> Vec<(&'static str, &'static str, Card)> {
    vec![
        ("Move", "Home", Card::Home { axes: Axes::All }),
        (
            "Move",
            "Move to",
            Card::Move {
                x: Some(10.0),
                y: Some(10.0),
                z: None,
                speed: 3000.0,
                relative: false,
            },
        ),
        (
            "Move",
            "Move by",
            Card::Move {
                x: Some(10.0),
                y: None,
                z: None,
                speed: 3000.0,
                relative: true,
            },
        ),
        (
            "Move",
            "Park",
            Card::Park {
                spot: Spot::FrontLeft,
            },
        ),
        ("Move", "Go to focus", Card::Focus { offset: 0.0 }),
        ("Laser & devices", "Laser off", Card::LaserOff),
        (
            "Laser & devices",
            "Set a device",
            Card::Device {
                device: String::new(),
                level_pct: 100.0,
            },
        ),
        ("Time", "Wait", Card::Wait { seconds: 2.0 }),
        ("Time", "Finish moves", Card::Finish),
        (
            "Temperature",
            "Heat",
            Card::Heat {
                heater: "extruder".into(),
                target: 0.0,
                wait: false,
            },
        ),
        (
            "Temperature",
            "Wait for temperature",
            Card::WaitTemp {
                sensor: "temperature_sensor chamber".into(),
                below: true,
                value: 40.0,
            },
        ),
        (
            "Messages & flow",
            "Show a message",
            Card::Message {
                text: "Hello".into(),
            },
        ),
        ("Messages & flow", "Pause", Card::Pause),
        (
            "Messages & flow",
            "Repeat",
            Card::Repeat {
                times: 2,
                cards: Vec::new(),
            },
        ),
        (
            "Messages & flow",
            "Run a printer macro",
            Card::RunMacro {
                name: String::new(),
            },
        ),
        (
            "Advanced",
            "G-code",
            Card::Gcode {
                code: "M400".into(),
            },
        ),
    ]
}

impl Card {
    /// The palette group this card belongs to (for colours).
    pub fn group(&self) -> &'static str {
        match self {
            Card::Home { .. } | Card::Move { .. } | Card::Park { .. } | Card::Focus { .. } => {
                "Move"
            }
            Card::LaserOff | Card::Device { .. } => "Laser & devices",
            Card::Wait { .. } | Card::Finish => "Time",
            Card::Heat { .. } | Card::WaitTemp { .. } => "Temperature",
            Card::Message { .. } | Card::Pause | Card::Repeat { .. } | Card::RunMacro { .. } => {
                "Messages & flow"
            }
            Card::Gcode { .. } => "Advanced",
        }
    }
}

/// What the cards need to know about the machine.
pub struct Target<'a> {
    pub firmware: Firmware,
    pub devices: &'a [Device],
    pub bed: (f64, f64),
    pub travel: f64,
    pub z_feed: f64,
}

fn n(v: f64) -> String {
    let s = format!("{v:.3}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

fn compile_into(out: &mut String, cards: &[Card], t: &Target, depth: usize) {
    let klipper = t.firmware == Firmware::Klipper;
    for c in cards {
        match c {
            Card::Home { axes } => {
                let line = match (klipper, axes) {
                    (true, Axes::All) => "G28",
                    (true, Axes::Xy) => "G28 X Y",
                    (true, Axes::Z) => "G28 Z",
                    (false, _) => "$H",
                };
                let _ = writeln!(out, "{line}");
            }
            Card::Move {
                x,
                y,
                z,
                speed,
                relative,
            } => {
                let mut line = String::from("G0");
                for (a, v) in [("X", x), ("Y", y), ("Z", z)] {
                    if let Some(v) = v {
                        let _ = write!(line, " {a}{}", n(*v));
                    }
                }
                if line == "G0" {
                    continue;
                }
                let f = if z.is_some() && x.is_none() && y.is_none() {
                    t.z_feed
                } else {
                    *speed
                };
                let _ = write!(line, " F{}", n(f));
                if *relative {
                    let _ = writeln!(out, "G91\n{line}\nG90");
                } else {
                    let _ = writeln!(out, "G90\n{line}");
                }
            }
            Card::Park { spot } => {
                let (w, h) = t.bed;
                let m = 5.0;
                let (x, y) = match spot {
                    Spot::FrontLeft => (m, m),
                    Spot::FrontRight => (w - m, m),
                    Spot::BackLeft => (m, h - m),
                    Spot::BackRight => (w - m, h - m),
                    Spot::Centre => (w / 2.0, h / 2.0),
                };
                let _ = writeln!(out, "G90\nG0 X{} Y{} F{}", n(x), n(y), n(t.travel));
            }
            Card::Focus { offset } => {
                // {focus_z} is filled in when the macro runs.
                let _ = writeln!(out, "G90\nG0 Z{{focus_z}} F{}", n(t.z_feed));
                if offset.abs() > 1e-9 {
                    let _ = writeln!(out, "G91\nG0 Z{} F{}\nG90", n(*offset), n(t.z_feed));
                }
            }
            Card::LaserOff => {
                let _ = writeln!(out, "M5");
            }
            Card::Device { device, level_pct } => {
                match t.devices.iter().find(|d| &d.name == device) {
                    Some(d) => {
                        let _ = writeln!(out, "{}", d.command(level_pct / 100.0));
                    }
                    None => {
                        let _ = writeln!(out, "; no device called \"{device}\" on this machine");
                    }
                }
            }
            Card::Wait { seconds } => {
                // Klipper's G4 takes milliseconds; GRBL's takes seconds.
                if klipper {
                    let _ = writeln!(out, "G4 P{}", (seconds.max(0.0) * 1000.0).round());
                } else {
                    let _ = writeln!(out, "G4 P{}", n(seconds.max(0.0)));
                }
            }
            Card::Finish => {
                let _ = writeln!(out, "{}", if klipper { "M400" } else { "G4 P0" });
            }
            Card::Heat {
                heater,
                target,
                wait,
            } => {
                if klipper {
                    let _ = writeln!(
                        out,
                        "SET_HEATER_TEMPERATURE HEATER={heater} TARGET={}",
                        n(*target)
                    );
                    if *wait && *target > 0.0 {
                        let _ = writeln!(
                            out,
                            "TEMPERATURE_WAIT SENSOR={heater} MINIMUM={}",
                            n(target - 2.0)
                        );
                    }
                } else {
                    let _ = writeln!(out, "; heaters aren't controlled on GRBL");
                }
            }
            Card::WaitTemp {
                sensor,
                below,
                value,
            } => {
                if klipper {
                    let which = if *below { "MAXIMUM" } else { "MINIMUM" };
                    let _ = writeln!(
                        out,
                        "TEMPERATURE_WAIT SENSOR=\"{sensor}\" {which}={}",
                        n(*value)
                    );
                } else {
                    let _ = writeln!(out, "; temperatures aren't read on GRBL");
                }
            }
            Card::Message { text } => {
                let clean: String = text
                    .chars()
                    .filter(|c| !matches!(c, '"' | '\n' | '\r' | ';'))
                    .collect();
                if klipper {
                    let _ = writeln!(out, "M117 {clean}\nRESPOND MSG=\"{clean}\"");
                } else {
                    let _ = writeln!(out, "(MSG,{clean})");
                }
            }
            Card::Pause => {
                let _ = writeln!(out, "{}", if klipper { "PAUSE" } else { "M0" });
            }
            Card::Repeat { times, cards } => {
                for _ in 0..(*times).clamp(1, 100) {
                    if depth < 4 {
                        compile_into(out, cards, t, depth + 1);
                    }
                }
            }
            Card::RunMacro { name } => {
                let name: String = name
                    .chars()
                    .filter(|c| c.is_ascii_alphanumeric() || *c == '_')
                    .collect();
                if !name.is_empty() {
                    let _ = writeln!(out, "{}", name.to_uppercase());
                }
            }
            Card::Gcode { code } => {
                for l in code.lines() {
                    if !l.trim().is_empty() {
                        let _ = writeln!(out, "{}", l.trim());
                    }
                }
            }
        }
    }
}

/// The G-code the cards make.
pub fn compile(cards: &[Card], t: &Target) -> String {
    let mut out = String::new();
    compile_into(&mut out, cards, t, 0);
    out.trim_end().to_string()
}

/// G-code (with variables already filled in) as a Klipper `[gcode_macro]`,
/// to paste into printer.cfg.
pub fn klipper_macro(name: &str, gcode: &str) -> String {
    let id: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_uppercase()
            } else {
                '_'
            }
        })
        .collect();
    let id = if id.trim_matches('_').is_empty() {
        "MY_MACRO".to_string()
    } else {
        id
    };
    let mut s = format!("[gcode_macro {id}]\ndescription: {name} (made with Beamistry)\ngcode:\n");
    for l in gcode.lines() {
        let _ = writeln!(s, "  {l}");
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::devices::{DeviceControl, DeviceKind};

    fn target(fw: Firmware, devices: &[Device]) -> Target<'_> {
        Target {
            firmware: fw,
            devices,
            bed: (300.0, 200.0),
            travel: 6000.0,
            z_feed: 600.0,
        }
    }

    #[test]
    fn cards_become_gcode_for_each_firmware() {
        let fan = Device {
            name: "Cooling".into(),
            kind: DeviceKind::Fan,
            control: DeviceControl::KlipperFan {
                name: "cool".into(),
            },
            during_job: false,
            job_level: 1.0,
        };
        let cards = vec![
            Card::Home { axes: Axes::All },
            Card::Move {
                x: Some(10.0),
                y: Some(20.5),
                z: None,
                speed: 3000.0,
                relative: false,
            },
            Card::Device {
                device: "Cooling".into(),
                level_pct: 60.0,
            },
            Card::Repeat {
                times: 2,
                cards: vec![Card::Wait { seconds: 1.5 }],
            },
            Card::Park {
                spot: Spot::BackRight,
            },
            Card::Message {
                text: "Done \"now\"".into(),
            },
            Card::Pause,
        ];
        let devs = [fan];
        let k = compile(&cards, &target(Firmware::Klipper, &devs));
        assert!(k.starts_with("G28\nG90\nG0 X10 Y20.5 F3000"), "{k}");
        assert!(k.contains("SET_FAN_SPEED FAN=cool SPEED=0.600"));
        assert_eq!(k.matches("G4 P1500").count(), 2);
        assert!(k.contains("G0 X295 Y195 F6000"));
        assert!(k.contains("RESPOND MSG=\"Done now\""));
        assert!(k.ends_with("PAUSE"));
        let g = compile(&cards, &target(Firmware::Grbl, &devs));
        assert!(g.starts_with("$H"));
        assert_eq!(g.matches("G4 P1.5").count(), 2, "GRBL waits in seconds");
        assert!(g.contains("(MSG,Done now)") && g.ends_with("M0"));
        let m = klipper_macro("Cool down", &k);
        assert!(m.starts_with("[gcode_macro COOL_DOWN]") && m.contains("\n  G28\n"));
    }

    #[test]
    fn cards_save_and_load() {
        let cards = vec![Card::Repeat {
            times: 3,
            cards: vec![Card::Focus { offset: 1.5 }, Card::LaserOff],
        }];
        let g = compile(&cards, &target(Firmware::Klipper, &[]));
        assert_eq!(g.matches("G0 Z{focus_z} F600").count(), 3);
        assert_eq!(g.matches("G0 Z1.5 F600").count(), 3);
        let j = serde_json::to_string(&cards).unwrap();
        let back: Vec<Card> = serde_json::from_str(&j).unwrap();
        assert_eq!(back, cards);
        assert_eq!(palette().len(), 16);
    }
}
