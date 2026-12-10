// SPDX-License-Identifier: AGPL-3.0-or-later
//! Extras around the laser: board outputs (fans, lights, air, relays), the
//! Z axis used for focus, and user macros.

use serde::{Deserialize, Serialize};

/// What a device is for. Decides its icon, wording and default behaviour.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeviceKind {
    Fan,
    Light,
    AirAssist,
    Exhaust,
    /// Anything switched on and off: a relay, a pump, a buzzer.
    Relay,
}

impl DeviceKind {
    pub const ALL: [DeviceKind; 5] = [
        DeviceKind::Fan,
        DeviceKind::Light,
        DeviceKind::AirAssist,
        DeviceKind::Exhaust,
        DeviceKind::Relay,
    ];

    pub fn label(self) -> &'static str {
        match self {
            DeviceKind::Fan => "Fan",
            DeviceKind::Light => "Light",
            DeviceKind::AirAssist => "Air assist",
            DeviceKind::Exhaust => "Exhaust",
            DeviceKind::Relay => "Switch",
        }
    }
}

/// How the firmware switches a device.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum DeviceControl {
    /// Klipper `[fan_generic NAME]`: `SET_FAN_SPEED`.
    KlipperFan { name: String },
    /// Klipper `[fan]` (the part-cooling fan): `M106`/`M107`.
    KlipperPartFan,
    /// Klipper `[output_pin NAME]`: `SET_PIN`.
    KlipperPin { name: String, pwm: bool },
    /// Klipper `[led]`, `[neopixel]`, `[dotstar]`…: `SET_LED`.
    KlipperLed { name: String },
    /// Any G-code. `{level}` is 0–1, `{percent}` 0–100, `{s255}` 0–255.
    Gcode { on: String, off: String },
    /// A kind this version can't drive (older profiles' GRBL coolant):
    /// does nothing, and is dropped when the profile loads.
    #[serde(other)]
    Unsupported,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Device {
    pub name: String,
    pub kind: DeviceKind,
    pub control: DeviceControl,
    /// Switch on automatically for every job, and off at the end.
    pub during_job: bool,
    /// Level used during jobs, 0–1 (only for dimmable devices).
    pub job_level: f64,
}

impl Device {
    /// Whether the device takes levels between off and full.
    pub fn dimmable(&self) -> bool {
        match &self.control {
            DeviceControl::KlipperFan { .. }
            | DeviceControl::KlipperPartFan
            | DeviceControl::KlipperLed { .. } => true,
            DeviceControl::KlipperPin { pwm, .. } => *pwm,
            DeviceControl::Unsupported => false,
            DeviceControl::Gcode { on, .. } => {
                on.contains("{level}") || on.contains("{percent}") || on.contains("{s255}")
            }
        }
    }

    /// G-code that sets the device to `level` (0 = off, 1 = full).
    pub fn command(&self, level: f64) -> String {
        let level = if self.dimmable() {
            level.clamp(0.0, 1.0)
        } else if level > 0.0 {
            1.0
        } else {
            0.0
        };
        let v = format!("{:.3}", level);
        match &self.control {
            DeviceControl::KlipperFan { name } => format!("SET_FAN_SPEED FAN={name} SPEED={v}"),
            DeviceControl::KlipperPartFan => {
                if level > 0.0 {
                    format!("M106 S{}", (level * 255.0).round())
                } else {
                    "M107".into()
                }
            }
            DeviceControl::KlipperPin { name, .. } => format!("SET_PIN PIN={name} VALUE={v}"),
            DeviceControl::KlipperLed { name } => {
                format!("SET_LED LED={name} RED={v} GREEN={v} BLUE={v}")
            }
            DeviceControl::Unsupported => String::new(),
            DeviceControl::Gcode { on, off } => {
                if level > 0.0 {
                    on.replace("{level}", &v)
                        .replace("{percent}", &format!("{:.0}", level * 100.0))
                        .replace("{s255}", &format!("{:.0}", level * 255.0))
                } else {
                    off.clone()
                }
            }
        }
    }
}

/// The Z axis, used to focus the laser on the material.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ZAxis {
    /// The machine has a motorised Z axis that Beamistry may move.
    pub present: bool,
    /// Z position (mm) at which the laser is focused on the bare bed.
    pub focus_height_mm: f64,
    /// Move to focus height + material thickness at the start of each job.
    pub auto_focus: bool,
    /// Lift Z by this much at the end of a job (0 for none).
    pub end_lift_mm: f64,
    /// Speed for Z moves, mm/min.
    pub feed_mm_min: f64,
    /// A probe (BLTouch or similar) on the laser head finds the material's
    /// surface at the start of each job, instead of trusting the thickness.
    pub probe_focus: bool,
    /// Focus Z minus the Z where the probe triggers, both on the bare bed.
    /// Found by the probe calibration; `None` until then.
    pub probe_offset_mm: Option<f64>,
}

impl Default for ZAxis {
    fn default() -> Self {
        Self {
            present: false,
            focus_height_mm: 20.0,
            auto_focus: true,
            end_lift_mm: 10.0,
            feed_mm_min: 600.0,
            probe_focus: false,
            probe_offset_mm: None,
        }
    }
}

impl ZAxis {
    /// The Z position that focuses the laser on top of `thickness_mm` of material.
    pub fn focus_z(&self, thickness_mm: f64) -> f64 {
        self.focus_height_mm + thickness_mm.max(0.0)
    }

    /// The probe offset when probing is on and calibrated.
    pub fn probe(&self) -> Option<f64> {
        (self.present && self.probe_focus)
            .then_some(self.probe_offset_mm)
            .flatten()
    }

    /// The offset from probing the bare bed at `trigger_z`.
    pub fn offset_from_bed_probe(&self, trigger_z: f64) -> f64 {
        self.focus_height_mm - trigger_z
    }
}

/// When a user macro runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MacroTrigger {
    /// Only from its button.
    Manual,
    /// Automatically at the start of every job.
    JobStart,
    /// Automatically at the end of every job.
    JobEnd,
}

impl MacroTrigger {
    pub fn label(self) -> &'static str {
        match self {
            MacroTrigger::Manual => "Button only",
            MacroTrigger::JobStart => "At job start",
            MacroTrigger::JobEnd => "At job end",
        }
    }
}

/// A named piece of G-code with a button in the app.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UserMacro {
    pub name: String,
    /// G-code; may use the variables listed in [`MACRO_VARIABLES`]. For a
    /// macro made of cards, this is what the cards make.
    pub gcode: String,
    pub trigger: MacroTrigger,
    /// Ask before running from its button.
    pub confirm: bool,
    /// Made of cards (edited in the card builder) rather than typed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cards: Option<Vec<crate::cards::Card>>,
}

/// Variables a macro can use, with a description for the editor.
pub const MACRO_VARIABLES: [(&str, &str); 6] = [
    ("{thickness}", "material thickness, mm"),
    ("{focus_z}", "Z that focuses on the material, mm"),
    ("{focus_height}", "Z that focuses on the bare bed, mm"),
    ("{bed_w}", "work area width, mm"),
    ("{bed_h}", "work area height, mm"),
    ("{travel}", "travel speed, mm/min"),
];

/// Values substituted into macros.
#[derive(Debug, Clone, Copy, Default)]
pub struct MacroVars {
    pub thickness: f64,
    pub focus_z: f64,
    pub focus_height: f64,
    pub bed_w: f64,
    pub bed_h: f64,
    pub travel: f64,
}

/// Replaces `{variables}` in a macro. Unknown names are left as written.
pub fn expand_macro(gcode: &str, v: &MacroVars) -> String {
    let f = |x: f64| {
        let s = format!("{x:.3}");
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    };
    gcode
        .replace("{thickness}", &f(v.thickness))
        .replace("{focus_z}", &f(v.focus_z))
        .replace("{focus_height}", &f(v.focus_height))
        .replace("{bed_w}", &f(v.bed_w))
        .replace("{bed_h}", &f(v.bed_h))
        .replace("{travel}", &f(v.travel))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dev(control: DeviceControl) -> Device {
        Device {
            name: "x".into(),
            kind: DeviceKind::Fan,
            control,
            during_job: false,
            job_level: 1.0,
        }
    }

    #[test]
    fn klipper_commands() {
        let fan = dev(DeviceControl::KlipperFan {
            name: "exhaust".into(),
        });
        assert_eq!(fan.command(0.5), "SET_FAN_SPEED FAN=exhaust SPEED=0.500");
        let part = dev(DeviceControl::KlipperPartFan);
        assert_eq!(part.command(1.0), "M106 S255");
        assert_eq!(part.command(0.0), "M107");
        let relay = dev(DeviceControl::KlipperPin {
            name: "lamp".into(),
            pwm: false,
        });
        assert_eq!(
            relay.command(0.3),
            "SET_PIN PIN=lamp VALUE=1.000",
            "on/off pins snap to full"
        );
        let led = dev(DeviceControl::KlipperLed {
            name: "case".into(),
        });
        assert!(led.command(1.0).starts_with("SET_LED LED=case RED=1.000"));
    }

    #[test]
    fn old_and_custom_commands() {
        // A GRBL coolant output from an older profile loads as unsupported.
        let old: DeviceControl =
            serde_json::from_str(r#"{"type":"grbl_coolant","mist":false}"#).unwrap();
        assert_eq!(old, DeviceControl::Unsupported);
        let air = dev(old);
        assert_eq!(air.command(1.0), "");
        assert!(!air.dimmable());
        let c = dev(DeviceControl::Gcode {
            on: "M106 P1 S{s255}".into(),
            off: "M107 P1".into(),
        });
        assert!(c.dimmable());
        assert_eq!(c.command(0.5), "M106 P1 S128");
        assert_eq!(c.command(0.0), "M107 P1");
    }

    #[test]
    fn focus_adds_thickness() {
        let z = ZAxis {
            focus_height_mm: 22.5,
            ..Default::default()
        };
        assert_eq!(z.focus_z(3.0), 25.5);
        assert_eq!(z.focus_z(-1.0), 22.5);
    }

    #[test]
    fn macros_expand_variables() {
        let v = MacroVars {
            thickness: 3.0,
            focus_z: 25.5,
            bed_w: 350.0,
            ..Default::default()
        };
        assert_eq!(
            expand_macro("G0 Z{focus_z} ; {thickness} mm, {bed_w} wide {unknown}", &v),
            "G0 Z25.5 ; 3 mm, 350 wide {unknown}"
        );
    }
}
