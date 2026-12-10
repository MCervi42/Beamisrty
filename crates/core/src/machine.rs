// SPDX-License-Identifier: AGPL-3.0-or-later
//! Machine profiles: what the machine is and how to reach it.

use serde::{Deserialize, Serialize};

use crate::devices::{expand_macro, Device, MacroTrigger, MacroVars, UserMacro, ZAxis};

/// Which firmware the machine runs. Beamistry is Klipper-only for now;
/// profiles saved for other firmware load as Klipper.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Firmware {
    /// Klipper with `klipper/openlaser.cfg` installed.
    #[serde(other)]
    Klipper,
}

impl Firmware {
    pub fn label(self) -> &'static str {
        "Klipper"
    }
}

/// How to reach the machine: Moonraker's HTTP API.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Connection {
    /// Moonraker HTTP API, e.g. `http://voron.local:7125`.
    Moonraker { url: String },
}

impl<'de> Deserialize<'de> for Connection {
    /// Older profiles may hold a USB serial connection (GRBL): they load
    /// with an empty address, to be set again.
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(tag = "kind", rename_all = "snake_case")]
        enum Any {
            Moonraker {
                url: String,
            },
            #[serde(other)]
            Other,
        }
        Ok(match Any::deserialize(d)? {
            Any::Moonraker { url } => Connection::Moonraker { url },
            Any::Other => Connection::Moonraker { url: String::new() },
        })
    }
}

impl Connection {
    pub fn url(&self) -> &str {
        match self {
            Connection::Moonraker { url } => url,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MachineProfile {
    pub name: String,
    pub firmware: Firmware,
    pub connection: Connection,
    /// Work area width in mm.
    pub bed_width_mm: f64,
    /// Work area height in mm.
    pub bed_height_mm: f64,
    /// Where the work area starts: the lowest X and Y the machine reaches.
    /// Negative when the head can go past 0 (Klipper's `position_min`).
    pub bed_x0_mm: f64,
    pub bed_y0_mm: f64,
    /// The bed was measured by hand (bed corner guide or typed in): the
    /// printer's travel limits no longer replace it.
    pub bed_calibrated: bool,
    /// Runs before every job (after the machine's own start), as cards:
    /// moves, devices, waits, Klipper macros, typed G-code.
    pub job_start: Vec<crate::cards::Card>,
    /// Runs after every job, before the machine's own end.
    pub job_end: Vec<crate::cards::Card>,
    /// Power by direction, for lasers whose spot is longer one way.
    pub direction_power: DirectionPower,
    /// S value that means 100 % power (1000 for Beamistry's Klipper macros).
    pub s_max: f64,
    /// Speed for moves with the laser off, in mm/min.
    pub travel_speed_mm_min: f64,
    /// How fast the head speeds up and slows down, mm/s² (Klipper's
    /// `max_accel`). For job times and the preview.
    pub accel_mm_s2: f64,
    /// Optical output of the laser in watts (not electrical input).
    pub laser_watts: f64,
    /// Answers from the Klipper setup assistant, kept so the config can be
    /// regenerated after an update.
    pub klipper: Option<KlipperSetup>,
    /// The Z axis, if the machine has one Beamistry may move.
    pub z: ZAxis,
    /// Fans, lights and other outputs the user wants buttons for.
    pub devices: Vec<Device>,
    /// User macros.
    pub macros: Vec<UserMacro>,
    /// Saved positions on this machine (jig corners, fixtures).
    pub saved_points: Vec<crate::placement::NamedPoint>,
    /// Laser power for a visible "pointer" while framing, %. 0 = frame with
    /// the laser off. Diode lasers usually show a dot at 0.5–2 %.
    pub pointer_power_pct: f64,
    /// How fast framing goes round the job, mm/min (with the pointer or
    /// with the laser off).
    pub frame_speed_mm_min: f64,
    /// Where the beam lands relative to the position the machine reports,
    /// mm (X, Y). For heads swapped onto a printer: the laser is rarely
    /// exactly where the nozzle was. Found with Tools › Laser offset.
    pub laser_offset_mm: [f64; 2],
    /// A camera picture address (JPEG snapshot), if not the printer's own.
    pub camera_url: String,
}

impl MachineProfile {
    /// The work area in machine coordinates.
    pub fn bed_rect(&self) -> kurbo::Rect {
        kurbo::Rect::new(
            self.bed_x0_mm,
            self.bed_y0_mm,
            self.bed_x0_mm + self.bed_width_mm,
            self.bed_y0_mm + self.bed_height_mm,
        )
    }

    /// Values for macro variables with this machine and a material thickness.
    /// What cards in a macro need to know about this machine.
    pub fn card_target(&self) -> crate::cards::Target<'_> {
        crate::cards::Target {
            firmware: self.firmware,
            devices: &self.devices,
            bed: (self.bed_width_mm, self.bed_height_mm),
            travel: self.travel_speed_mm_min,
            z_feed: self.z.feed_mm_min,
        }
    }

    /// A macro's G-code for this machine (cards are turned into G-code
    /// now, so device changes are picked up), with variables filled in.
    pub fn macro_code(&self, m: &crate::devices::UserMacro, thickness_mm: f64) -> String {
        let raw = match &m.cards {
            Some(cards) => crate::cards::compile(cards, &self.card_target()),
            None => m.gcode.clone(),
        };
        expand_macro(&raw, &self.macro_vars(thickness_mm))
    }

    pub fn macro_vars(&self, thickness_mm: f64) -> MacroVars {
        MacroVars {
            thickness: thickness_mm,
            focus_z: self.z.focus_z(thickness_mm),
            focus_height: self.z.focus_height_mm,
            bed_w: self.bed_width_mm,
            bed_h: self.bed_height_mm,
            travel: self.travel_speed_mm_min,
        }
    }

    /// G-code that runs automatically at the start (`start = true`) or end of a job:
    /// devices marked "during job" and macros with a matching trigger.
    /// Commands that switch air assist on or off: the Klipper air pin and
    /// any air-assist devices.
    pub fn air_lines(&self, on: bool) -> Vec<String> {
        let mut out = Vec::new();
        if let Some(k) = &self.klipper {
            if !k.air_assist_pin.trim().is_empty() && self.firmware == Firmware::Klipper {
                out.push(format!("SET_PIN PIN=openlaser_air VALUE={}", u8::from(on)));
            }
        }
        out.extend(
            self.devices
                .iter()
                .filter(|d| d.kind == crate::devices::DeviceKind::AirAssist)
                .map(|d| d.command(if on { d.job_level.max(0.01) } else { 0.0 })),
        );
        out
    }

    pub fn job_hooks(&self, start: bool, thickness_mm: f64) -> Vec<String> {
        let vars = self.macro_vars(thickness_mm);
        let mut out: Vec<String> = self
            .devices
            .iter()
            .filter(|d| d.during_job)
            .map(|d| d.command(if start { d.job_level.max(0.01) } else { 0.0 }))
            .collect();
        // The machine's start or end code.
        let cards = if start {
            &self.job_start
        } else {
            &self.job_end
        };
        if !cards.is_empty() {
            let code = crate::cards::compile(cards, &self.card_target());
            out.extend(
                expand_macro(&code, &vars)
                    .lines()
                    .map(|l| l.trim().to_string())
                    .filter(|l| !l.is_empty()),
            );
        }
        let want = if start {
            MacroTrigger::JobStart
        } else {
            MacroTrigger::JobEnd
        };
        for m in self.macros.iter().filter(|m| m.trigger == want) {
            out.extend(
                self.macro_code(m, vars.thickness)
                    .lines()
                    .map(|l| l.trim().to_string())
                    .filter(|l| !l.is_empty()),
            );
        }
        out
    }
}

/// Most diode lasers make a rectangular spot, not a round one: lines along
/// the spot's long side get more energy per point and cut deeper (or burn
/// darker) than lines across it. This evens it out by lowering the power on
/// the stronger direction, smoothly for the angles in between.
///
/// Measured with the direction test: the lowest power that cuts through
/// (or marks the same) along X, and along Y.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DirectionPower {
    pub enabled: bool,
    /// Power needed along X and along Y, % (only their ratio matters).
    pub x_pct: f64,
    pub y_pct: f64,
}

impl Default for DirectionPower {
    fn default() -> Self {
        Self {
            enabled: false,
            x_pct: 10.0,
            y_pct: 10.0,
        }
    }
}

impl DirectionPower {
    /// Power factors for moves along X and along Y (the weaker direction
    /// gets 1, the stronger one less), or None when off or even.
    pub fn factors(&self) -> Option<[f64; 2]> {
        let (x, y) = (self.x_pct, self.y_pct);
        if !self.enabled || x <= 0.0 || y <= 0.0 || (x - y).abs() < 1e-9 {
            return None;
        }
        let m = x.max(y);
        Some([x / m, y / m])
    }
}

/// The power factor for a move by (dx, dy): X's along X, Y's along Y, and
/// in between by the angle (cos² and sin² weights, so it's smooth).
pub fn direction_factor(f: [f64; 2], dx: f64, dy: f64) -> f64 {
    let l2 = dx * dx + dy * dy;
    if l2 < 1e-18 {
        return 1.0;
    }
    (f[0] * dx * dx + f[1] * dy * dy) / l2
}

/// How the laser is wired to a Klipper printer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct KlipperSetup {
    /// MCU pin driving the laser's PWM/TTL input, e.g. `PB7` or `toolhead:gpio5`.
    pub laser_pin: String,
    /// Use the MCU's hardware PWM for this pin (check the board's pinout).
    pub hardware_pwm: bool,
    /// PWM frequency in Hz.
    pub pwm_hz: f64,
    /// Optional on/off pin for an air-assist pump. Empty for none.
    pub air_assist_pin: String,
    /// Optional `fan_generic` name used as exhaust fan. Empty for none.
    pub exhaust_fan: String,
    /// Optional enclosure door switch pin; opening it stops the laser. Empty for none.
    pub door_pin: String,
    /// On a toolchanger: the tool number of the laser.
    pub laser_tool: Option<u32>,
    /// How Klipper drives the laser pin.
    pub output: LaserOutput,
    /// The laser fires on a low signal (active-low / inverted TTL).
    pub inverted: bool,
    /// Optional output that switches the laser's power supply, e.g. a spare
    /// heater or fan output on the laser's tool board. On only during jobs.
    /// Empty for none (the laser is powered all the time).
    pub power_pin: String,
    /// Seconds to wait after switching the power on, so the laser driver is
    /// ready before the first move.
    pub power_delay_s: f64,
    /// The laser head replaces the print head and reuses its pins (Hermit
    /// Crab and similar manual swaps). Beamistry then switches the printer
    /// between a printer mode and a laser mode.
    pub shared_pins: bool,
    /// Print-head sections turned off in laser mode (worked out by the setup
    /// assistant in printer mode), e.g. `extruder`, `heater_fan hotend_fan`.
    pub head_sections: Vec<String>,
    /// Optional flame (fire) sensor input. When it triggers, Klipper turns
    /// the laser off and pauses the job by itself. Empty for none.
    pub flame_pin: String,
    /// Klipper temperature sensor watched during jobs, e.g.
    /// `temperature_sensor chamber`. Empty for none.
    pub watch_sensor: String,
    /// Above this temperature (°C) Klipper turns the laser off and pauses.
    /// 0 = off.
    pub watch_max_c: f64,
    /// Swappable head: how Z homes while the laser head is fitted.
    pub laser_z: LaserZHoming,
    /// Swappable head: laser mode turns off everything that is only for
    /// printing (extruder, fans, bed mesh, probes, filament sensors, ...)
    /// and keeps just the boards, motors and drivers.
    pub clean_laser: bool,
    /// Swappable head: keep the heated bed in laser mode. Off: the bed
    /// heater, its sensor checks and its fan are turned off in laser mode.
    pub laser_bed: bool,
    /// Swappable head: the laser's own coordinates, measured with the bed
    /// guide. Laser mode then puts X 0 Y 0 on the bed's front-left corner.
    pub frame: Option<LaserFrame>,
}

/// Axis travel and bed corners measured with the laser's dot, in the
/// printer's coordinates at the time (the toolhead position while the dot
/// was on each point). Laser mode moves the origin to the bed's front-left
/// corner and uses the travel measured here as its limits.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LaserFrame {
    /// Where X and Y home (Klipper's `position_endstop` when measured).
    pub endstop: [f64; 2],
    /// How far the head really goes: [min, max] for X, then Y.
    pub travel: [[f64; 2]; 2],
    /// Bed corners: front left, front right, back right, back left.
    pub corners: [[f64; 2]; 4],
    /// Where the printer's own `[safe_z_home]` homed Z when measured, so
    /// laser mode can keep homing on the same spot.
    pub z_home: Option<[f64; 2]>,
}

impl Default for LaserFrame {
    fn default() -> Self {
        Self {
            endstop: [0.0, 0.0],
            travel: [[0.0, 0.0], [0.0, 0.0]],
            corners: [[0.0, 0.0]; 4],
            z_home: None,
        }
    }
}

/// Room left at the far end of each axis, mm: the head stops short of
/// where it was pushed.
pub const FRAME_MARGIN_MM: f64 = 0.5;

impl LaserFrame {
    /// The bed as the largest rectangle inside the four corners:
    /// (x0, y0, x1, y1) in the measuring coordinates.
    pub fn bed(&self) -> Option<(f64, f64, f64, f64)> {
        let [fl, fr, br, bl] = self.corners;
        let x0 = fl[0].max(bl[0]);
        let x1 = fr[0].min(br[0]);
        let y0 = fl[1].max(fr[1]);
        let y1 = bl[1].min(br[1]);
        (x1 - x0 >= 10.0 && y1 - y0 >= 10.0).then_some((x0, y0, x1, y1))
    }

    /// Bed width and height, mm.
    pub fn bed_size(&self) -> Option<(f64, f64)> {
        self.bed().map(|(x0, y0, x1, y1)| (x1 - x0, y1 - y0))
    }

    /// How far the bed's edges are from square to the axes, mm (the
    /// largest difference between two corners on one edge).
    pub fn skew_mm(&self) -> f64 {
        let [fl, fr, br, bl] = self.corners;
        [
            (fl[0] - bl[0]).abs(),
            (fr[0] - br[0]).abs(),
            (fl[1] - fr[1]).abs(),
            (bl[1] - br[1]).abs(),
        ]
        .into_iter()
        .fold(0.0, f64::max)
    }

    /// Klipper's (position_endstop, position_min, position_max) for one
    /// axis (0 = X, 1 = Y) in laser mode, with the bed's corner at 0.
    pub fn stepper(&self, axis: usize) -> Option<(f64, f64, f64)> {
        let (x0, y0, _, _) = self.bed()?;
        let origin = [x0, y0][axis];
        let [a, b] = self.travel[axis];
        let (lo, hi) = (a.min(b), a.max(b));
        let e = self.endstop[axis];
        if hi - lo < 10.0 || e < lo - 1.0 || e > hi + 1.0 {
            return None;
        }
        // The endstop end is exact; the far end keeps a little room.
        let min = if (e - lo).abs() <= 1.0 {
            e.min(lo)
        } else {
            lo + FRAME_MARGIN_MM
        };
        let max = if (e - hi).abs() <= 1.0 {
            e.max(hi)
        } else {
            hi - FRAME_MARGIN_MM
        };
        let r = |v: f64| (v * 1000.0).round() / 1000.0;
        Some((r(e - origin), r(min - origin), r(max - origin)))
    }

    /// Whether every number needed is there and makes sense.
    pub fn complete(&self) -> bool {
        self.stepper(0).is_some() && self.stepper(1).is_some()
    }
}

/// How Z homes in laser mode on a swappable head. The print head often
/// homes Z with its nozzle on a switch or with a probe on the print head;
/// neither is there when the laser head is fitted.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LaserZHoming {
    pub kind: ZHomingKind,
    /// Switch: the pin, e.g. `PG10`. Empty = the printer's own Z switch.
    pub switch_pin: String,
    /// Switch: Z where it triggers with the laser head, mm.
    pub position_endstop: f64,
    /// Where Z homes (X, Y); `None` = the middle of the bed.
    pub home_xy: Option<[f64; 2]>,
    /// Probe: BLTouch signal (white) pin. Empty = the printer's own probe.
    pub probe_sensor_pin: String,
    /// Probe: BLTouch servo (orange) pin.
    pub probe_control_pin: String,
    /// Probe: where the probe sits from the laser, mm (Klipper's offsets).
    pub probe_x_offset: f64,
    pub probe_y_offset: f64,
    /// Sensor: the pin of the inductive sensor (or other switch) on the
    /// laser head, with Klipper's `^` / `!` as needed, e.g. `^!PG15`.
    pub sensor_pin: String,
    /// Sensor: how far above Z 0 it triggers, mm (Klipper's `z_offset`).
    pub sensor_z_offset: f64,
}

impl Default for LaserZHoming {
    fn default() -> Self {
        Self {
            kind: ZHomingKind::AsPrinter,
            switch_pin: String::new(),
            position_endstop: 0.0,
            home_xy: None,
            probe_sensor_pin: String::new(),
            probe_control_pin: String::new(),
            probe_x_offset: 0.0,
            probe_y_offset: 0.0,
            sensor_pin: String::new(),
            sensor_z_offset: 1.0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ZHomingKind {
    /// Exactly as in printer mode.
    #[default]
    AsPrinter,
    /// A plain endstop switch.
    Switch,
    /// A BLTouch (or other probe) on the laser head.
    Probe,
    /// An inductive sensor (or any switch) on the laser head: a Klipper
    /// `[probe]` that is also the Z endstop, and can level the gantry.
    Sensor,
}

impl ZHomingKind {
    pub const ALL: [Self; 4] = [Self::AsPrinter, Self::Switch, Self::Sensor, Self::Probe];

    pub fn label(self) -> &'static str {
        match self {
            Self::AsPrinter => "Same as printer mode",
            Self::Switch => "Endstop switch on the frame",
            Self::Sensor => "Inductive sensor / endstop on the laser head",
            Self::Probe => "BLTouch on the laser head",
        }
    }
}

/// How Klipper drives the laser's PWM pin.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum LaserOutput {
    /// `[pwm_tool]`: power changes are timed with the moves. Needs Klipper
    /// from 2024 or later. Required for image engraving.
    #[default]
    PwmTool,
    /// `[output_pin]`: works on any Klipper, but the power can change only
    /// about ten times a second, so images engrave badly.
    OutputPin,
}

impl LaserOutput {
    /// The config section name for the laser pin.
    pub fn section(self) -> &'static str {
        match self {
            Self::PwmTool => "pwm_tool openlaser_laser",
            Self::OutputPin => "output_pin openlaser_laser",
        }
    }
}

impl Default for KlipperSetup {
    fn default() -> Self {
        Self {
            laser_pin: String::new(),
            hardware_pwm: false,
            pwm_hz: 100.0,
            air_assist_pin: String::new(),
            exhaust_fan: String::new(),
            door_pin: String::new(),
            laser_tool: None,
            output: LaserOutput::PwmTool,
            inverted: false,
            power_pin: String::new(),
            power_delay_s: 1.0,
            shared_pins: false,
            head_sections: Vec::new(),
            flame_pin: String::new(),
            watch_sensor: String::new(),
            watch_max_c: 0.0,
            laser_z: LaserZHoming::default(),
            clean_laser: false,
            laser_bed: true,
            frame: None,
        }
    }
}

impl Default for MachineProfile {
    fn default() -> Self {
        Self {
            name: "My laser".into(),
            firmware: Firmware::Klipper,
            connection: Connection::Moonraker { url: String::new() },
            bed_width_mm: 400.0,
            bed_height_mm: 400.0,
            bed_x0_mm: 0.0,
            bed_y0_mm: 0.0,
            bed_calibrated: false,
            job_start: Vec::new(),
            job_end: Vec::new(),
            direction_power: DirectionPower::default(),
            s_max: 1000.0,
            travel_speed_mm_min: 6000.0,
            accel_mm_s2: 3000.0,
            laser_watts: 10.0,
            klipper: None,
            z: ZAxis::default(),
            devices: Vec::new(),
            macros: Vec::new(),
            saved_points: Vec::new(),
            pointer_power_pct: 0.0,
            frame_speed_mm_min: 3000.0,
            laser_offset_mm: [0.0, 0.0],
            camera_url: String::new(),
        }
    }
}

#[cfg(test)]
mod job_code_tests {
    use super::*;
    use crate::cards::Card;

    #[test]
    fn start_and_end_cards_run_with_the_job() {
        let p = MachineProfile {
            job_start: vec![
                Card::Gcode {
                    code: "M117 Cutting {thickness} mm".into(),
                },
                Card::RunMacro {
                    name: "LIGHTS_ON".into(),
                },
            ],
            job_end: vec![Card::Gcode {
                code: "M117 Done".into(),
            }],
            ..Default::default()
        };
        let start = p.job_hooks(true, 3.0);
        assert!(start.iter().any(|l| l == "M117 Cutting 3 mm"), "{start:?}");
        assert!(start.iter().any(|l| l == "LIGHTS_ON"), "{start:?}");
        assert_eq!(p.job_hooks(false, 3.0), ["M117 Done"]);
    }

    #[test]
    fn direction_power_lowers_the_stronger_direction() {
        let d = DirectionPower {
            enabled: true,
            x_pct: 15.0,
            y_pct: 10.0,
        };
        let f = d.factors().unwrap();
        assert_eq!(f[0], 1.0);
        assert!((f[1] - 2.0 / 3.0).abs() < 1e-9);
        assert!((direction_factor(f, 5.0, 0.0) - 1.0).abs() < 1e-9);
        assert!((direction_factor(f, 0.0, -5.0) - 2.0 / 3.0).abs() < 1e-9);
        // 45°: halfway.
        assert!((direction_factor(f, 3.0, 3.0) - 5.0 / 6.0).abs() < 1e-9);
        assert!(DirectionPower {
            enabled: false,
            ..d.clone()
        }
        .factors()
        .is_none());
        assert!(DirectionPower { y_pct: 15.0, ..d }.factors().is_none());
    }
}

#[cfg(test)]
mod frame_tests {
    use super::*;

    #[test]
    fn frame_puts_the_bed_corner_at_zero() {
        // Endstops at X -13, Y -44; the head reaches X 262 and Y 240; the
        // bed's corners are a little out of square.
        let f = LaserFrame {
            endstop: [-13.0, -44.0],
            travel: [[-13.0, 262.0], [240.0, -44.0]],
            corners: [[5.0, 2.0], [240.0, 2.5], [240.5, 232.0], [5.5, 231.0]],
            z_home: None,
        };
        assert_eq!(f.bed(), Some((5.5, 2.5, 240.0, 231.0)));
        assert!((f.skew_mm() - 1.0).abs() < 1e-9);
        let (e, min, max) = f.stepper(0).unwrap();
        assert_eq!((e, min), (-18.5, -18.5));
        assert!((max - (262.0 - 0.5 - 5.5)).abs() < 1e-9);
        let (e, min, max) = f.stepper(1).unwrap();
        assert_eq!((e, min), (-46.5, -46.5));
        assert!((max - (240.0 - 0.5 - 2.5)).abs() < 1e-9);
        assert!(f.complete());
        // An endstop at the far (max) end works the same way.
        let g = LaserFrame {
            endstop: [300.0, 0.0],
            travel: [[-5.0, 300.0], [0.0, 300.0]],
            corners: [[10.0, 10.0], [290.0, 10.0], [290.0, 290.0], [10.0, 290.0]],
            z_home: None,
        };
        assert_eq!(g.stepper(0), Some((290.0, -14.5, 290.0)));
        assert!(LaserFrame::default().stepper(0).is_none());
    }
}

#[cfg(test)]
mod legacy_tests {
    use super::*;

    #[test]
    fn old_grbl_profiles_load_as_klipper() {
        let p: MachineProfile = serde_json::from_str(
            r#"{"name":"Old","firmware":"grbl","connection":{"kind":"serial","port":"COM3","baud":115200}}"#,
        )
        .unwrap();
        assert_eq!(p.firmware, Firmware::Klipper);
        assert_eq!(p.connection, Connection::Moonraker { url: String::new() });
        assert_eq!(p.name, "Old");
        let k: MachineProfile = serde_json::from_str(
            r#"{"firmware":"klipper","connection":{"kind":"moonraker","url":"http://v.local"}}"#,
        )
        .unwrap();
        assert_eq!(k.connection.url(), "http://v.local");
    }
}
