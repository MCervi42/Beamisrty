// SPDX-License-Identifier: AGPL-3.0-or-later
//! Klipper through Moonraker's HTTP API.
//!
//! Jobs are uploaded as a file and started on the printer, so a Wi-Fi drop
//! does not interrupt a running job. Status is polled twice a second.

use crate::{DriverError, Event, Machine, MachineStatus, Result};
use serde_json::{json, Value};
use std::time::{Duration, Instant};

const POLL_INTERVAL: Duration = Duration::from_millis(500);

pub struct Moonraker {
    base: String,
    agent: ureq::Agent,
    last_poll: Instant,
    last_state: String,
    job_running: bool,
    /// Heaters and sensors to report, by Klipper object name.
    sensors: Vec<String>,
    /// Macros to announce once after connecting.
    pending_macros: Option<Vec<String>>,
    pending_laser_macros: Option<Vec<String>>,
    pending_printing: Option<Vec<String>>,
    /// The head mode to announce (read after connecting and restarts).
    pending_head: Option<Option<bool>>,
    /// The axis limits last announced.
    limits: Option<[f64; 4]>,
    /// Klipper's own state (ready, startup, shutdown, error).
    klippy: String,
    /// Time of the newest console line seen; `None` before the first read,
    /// so the backlog isn't replayed.
    console_since: Option<f64>,
    /// A job found running when connecting, to announce (paused?).
    pending_found: Option<bool>,
}

impl Moonraker {
    /// Connects and returns a description like "Klipper ready on voron".
    pub fn connect(url: &str) -> Result<(Self, String)> {
        let base = normalize_url(url)?;
        let agent = http_agent(Duration::from_secs(5));
        let mut m = Self {
            base,
            agent,
            last_poll: Instant::now() - POLL_INTERVAL,
            last_state: String::new(),
            job_running: false,
            sensors: Vec::new(),
            pending_macros: None,
            pending_laser_macros: None,
            pending_printing: None,
            pending_head: None,
            limits: None,
            klippy: String::new(),
            console_since: None,
            pending_found: None,
        };
        let info = m.get("/printer/info")?;
        // A job already running (the app was closed during it): take it over.
        if let Ok(v) = m.get("/printer/objects/query?print_stats") {
            let st = v["result"]["status"]["print_stats"]["state"]
                .as_str()
                .unwrap_or("");
            if st == "printing" || st == "paused" {
                m.job_running = true;
                m.last_state = st.to_string();
                m.pending_found = Some(st == "paused");
            }
        }
        m.refresh_objects();
        m.pending_head = Some(m.head_mode());
        let r = &info["result"];
        let state = r["state"].as_str().unwrap_or("unknown");
        m.klippy = state.to_string();
        let host = r["hostname"].as_str().unwrap_or("printer");
        if state != "ready" {
            let msg = r["state_message"].as_str().unwrap_or("");
            m.last_state = state.to_string();
            return Ok((m, format!("Klipper on {host} is {state}: {msg}")));
        }
        Ok((m, format!("Klipper ready on {host}")))
    }

    /// Reads the printer's sensors and macros again (after a restart they
    /// can change: e.g. a swappable head's laser mode adds Beamistry's).
    fn refresh_objects(&mut self) {
        if let Ok(list) = self.get("/printer/objects/list") {
            let objects: Vec<String> = list["result"]["objects"]
                .as_array()
                .map(|a| {
                    a.iter()
                        .filter_map(|o| o.as_str().map(str::to_string))
                        .collect()
                })
                .unwrap_or_default();
            let (sensors, macros) = classify_objects(&objects);
            self.sensors = sensors;
            // Which macros are about printing: by name, and by what they do.
            let bodies = self
                .get("/printer/objects/query?configfile=settings")
                .ok()
                .map(|v| v["result"]["status"]["configfile"]["settings"].clone())
                .unwrap_or_default();
            let printing = macros
                .iter()
                .filter(|m| {
                    let body = bodies[format!("gcode_macro {}", m.to_lowercase())]["gcode"]
                        .as_str()
                        .unwrap_or("");
                    is_printing_macro(m, body)
                })
                .cloned()
                .collect();
            self.pending_printing = Some(printing);
            self.pending_macros = Some(macros);
            self.pending_laser_macros = Some(laser_macros(&objects));
        }
    }

    /// Laser or printer mode, from Beamistry's mode file (Moonraker serves
    /// it even when Klipper can't start).
    fn head_mode(&mut self) -> Option<bool> {
        let url = format!(
            "{}/server/files/config/{}",
            self.base,
            beamistry_klipper::shared::MODE_FILE
        );
        let text = self
            .agent
            .get(&url)
            .call()
            .ok()?
            .body_mut()
            .read_to_string()
            .ok()?;
        Some(beamistry_klipper::shared::is_laser_mode(&text))
    }

    fn get(&mut self, path: &str) -> Result<Value> {
        let url = format!("{}{}", self.base, path);
        Ok(self.agent.get(&url).call()?.body_mut().read_json()?)
    }

    fn post(&mut self, path: &str, body: Value) -> Result<Value> {
        let url = format!("{}{}", self.base, path);
        Ok(self
            .agent
            .post(&url)
            .send_json(body)?
            .body_mut()
            .read_json()?)
    }

    fn script(&mut self, script: &str) -> Result<()> {
        self.post("/printer/gcode/script", json!({ "script": script }))?;
        Ok(())
    }

    fn upload(&mut self, name: &str, gcode: &str) -> Result<()> {
        upload(&self.agent, &self.base, "gcodes", name, gcode.as_bytes())
    }
}

impl Machine for Moonraker {
    fn poll(&mut self, events: &mut Vec<Event>) -> Result<()> {
        if self.last_poll.elapsed() < POLL_INTERVAL {
            return Ok(());
        }
        self.last_poll = Instant::now();
        if let Some(macros) = self.pending_macros.take() {
            events.push(Event::Macros(macros));
        }
        if let Some(m) = self.pending_laser_macros.take() {
            events.push(Event::LaserMacros(m));
        }
        if let Some(m) = self.pending_printing.take() {
            events.push(Event::PrintingMacros(m));
        }
        if let Some(mode) = self.pending_head.take() {
            events.push(Event::HeadMode(mode));
        }
        if let Some(paused) = self.pending_found.take() {
            events.push(Event::JobFound(paused));
        }
        let mut query =
            String::from("/printer/objects/query?webhooks&print_stats&toolhead&virtual_sdcard");
        for s in &self.sensors {
            query.push('&');
            query.push_str(&encode(s));
        }
        let v = match self.get(&query) {
            Ok(v) => v,
            Err(_) => {
                // An object from before a restart may be gone (a mode switch
                // turns sections off), or its name may upset the query: keep
                // only the sensors that answer on their own, and ask for the
                // basics this time.
                let basic = match self
                    .get("/printer/objects/query?webhooks&print_stats&toolhead&virtual_sdcard")
                {
                    Ok(v) => v,
                    Err(e) => {
                        // Klipper restarting or stopped (Moonraker answers 400
                        // or 503 then): stay connected while Moonraker is up.
                        let info = self.get("/server/info").map_err(|_| e)?;
                        let state = info["result"]["klippy_state"]
                            .as_str()
                            .unwrap_or("startup")
                            .to_string();
                        if state != self.klippy {
                            events.push(Event::Log(format!("Klipper is {state}")));
                            self.klippy = state.clone();
                        }
                        events.push(Event::Status(MachineStatus {
                            state,
                            ..Default::default()
                        }));
                        return Ok(());
                    }
                };
                let sensors = std::mem::take(&mut self.sensors);
                self.sensors = sensors
                    .into_iter()
                    .filter(|s| {
                        self.get(&format!("/printer/objects/query?{}", encode(s)))
                            .is_ok()
                    })
                    .collect();
                basic
            }
        };
        let st = &v["result"]["status"];
        // Klipper itself: ready, or stopped (shutdown, config error, starting).
        let klippy = st["webhooks"]["state"]
            .as_str()
            .unwrap_or("ready")
            .to_string();
        if klippy != self.klippy {
            let msg = st["webhooks"]["state_message"]
                .as_str()
                .unwrap_or("")
                .trim();
            if klippy != "ready" && !msg.is_empty() {
                events.push(Event::Error(format!("Klipper is {klippy}: {msg}")));
            } else {
                events.push(Event::Log(format!("Klipper is {klippy}")));
            }
            // A restart may follow a mode switch.
            events.push(Event::HeadMode(self.head_mode()));
            if klippy == "ready" {
                // Back after a restart: objects and macros may have changed.
                self.refresh_objects();
                if let Some(macros) = self.pending_macros.take() {
                    events.push(Event::Macros(macros));
                }
                if let Some(m) = self.pending_laser_macros.take() {
                    events.push(Event::LaserMacros(m));
                }
            }
            self.klippy = klippy.clone();
        }
        if klippy != "ready" {
            events.push(Event::Status(MachineStatus {
                state: klippy,
                ..Default::default()
            }));
            return Ok(());
        }
        let state = st["print_stats"]["state"]
            .as_str()
            .unwrap_or("unknown")
            .to_string();
        let position = st["toolhead"]["position"].as_array().and_then(|a| {
            let n: Vec<f64> = a.iter().filter_map(Value::as_f64).collect();
            (n.len() >= 3).then(|| [n[0], n[1], n[2]])
        });
        let printing = state == "printing" || state == "paused";
        let progress = printing
            .then(|| st["virtual_sdcard"]["progress"].as_f64())
            .flatten();
        // Started elsewhere (Mainsail, the printer's screen) or found again.
        if printing && !self.job_running {
            self.job_running = true;
            events.push(Event::JobFound(state == "paused"));
        }
        if self.job_running && !printing {
            self.job_running = false;
            if state == "complete" {
                events.push(Event::JobFinished);
            } else {
                events.push(Event::Log(format!("Job ended: {state}")));
                events.push(Event::JobEnded(state.clone()));
            }
        }
        if state != self.last_state {
            events.push(Event::Log(format!("Printer state: {state}")));
            self.last_state = state.clone();
        }
        let homed = st["toolhead"]["homed_axes"].as_str().map(str::to_string);
        // Where the head can go (position_min and position_max).
        let axis = |k: &str| -> Option<(f64, f64)> {
            let a = st["toolhead"][k].as_array()?;
            Some((a.first()?.as_f64()?, a.get(1)?.as_f64()?))
        };
        if let (Some((x0, y0)), Some((x1, y1))) = (axis("axis_minimum"), axis("axis_maximum")) {
            let l = [x0, y0, x1, y1];
            if self.limits != Some(l) {
                self.limits = Some(l);
                events.push(Event::AxisLimits(l));
            }
        }
        let temps = self
            .sensors
            .iter()
            .filter_map(|name| {
                let o = &st[name.as_str()];
                Some(crate::Temperature {
                    name: name.clone(),
                    actual: o["temperature"].as_f64()?,
                    target: o["target"].as_f64(),
                })
            })
            .collect();
        let sd = &st["virtual_sdcard"];
        let job_file = sd["file_path"]
            .as_str()
            .filter(|p| !p.is_empty())
            .map(|p| crate::JobFile {
                // Klipper gives the full path; the part after gcodes/ is the
                // name Moonraker knows it by.
                path: p.rsplit_once("/gcodes/").map_or(p, |(_, f)| f).to_string(),
                position: sd["file_position"].as_u64().unwrap_or(0),
                size: sd["file_size"].as_u64().unwrap_or(0),
            });
        events.push(Event::Status(MachineStatus {
            state,
            position,
            progress,
            homed,
            temps,
            job_file,
        }));
        // The printer's replies (RESPOND, errors, probe results) for the
        // console. Older Moonraker versions may not have this: ignore.
        if let Ok(v) = self.get("/server/gcode_store?count=50") {
            for line in new_responses(&v, &mut self.console_since) {
                let req = beamistry_klipper::SWITCH_REQUEST;
                if let Some(i) = line.find(req) {
                    let mode = &line[i + req.len()..];
                    events.push(Event::SwitchRequest(mode.trim().starts_with("laser")));
                }
                events.push(Event::Log(format!("< {line}")));
            }
        }
        Ok(())
    }

    fn home(&mut self) -> Result<()> {
        // X and Y only: homing Z with a laser tool mounted can be unsafe.
        self.script("G28 X Y")
    }

    fn jog(&mut self, dx: f64, dy: f64, feed: f64, keep_laser: bool) -> Result<()> {
        // The pointer stays on: Beamistry's M3 sets the pin, and moves
        // don't change it.
        let off = if keep_laser { "" } else { "M5\n" };
        self.script(&format!("{off}G91\nG0 X{dx:.3} Y{dy:.3} F{feed:.0}\nG90"))
    }

    fn run_job(&mut self, name: &str, gcode: &str) -> Result<()> {
        let file = format!("{}.gcode", sanitize(name));
        self.upload(&file, gcode)?;
        self.post("/printer/print/start", json!({ "filename": file }))?;
        self.job_running = true;
        Ok(())
    }

    fn pause(&mut self) -> Result<()> {
        // OPENLASER_PAUSE turns the laser off first. Without the Beamistry
        // config, fall back to M5 and Moonraker's own pause.
        if self.script("OPENLASER_PAUSE").is_err() {
            let _ = self.script("M5");
            self.post("/printer/print/pause", json!({}))?;
        }
        Ok(())
    }

    fn resume(&mut self) -> Result<()> {
        // OPENLASER_RESUME restores the laser power after the toolhead is back.
        if self.script("OPENLASER_RESUME").is_err() {
            self.post("/printer/print/resume", json!({}))?;
        }
        Ok(())
    }

    fn release(&mut self) -> Result<()> {
        // A job runs from the printer's own copy: leave it be.
        if self.job_running || self.last_state == "printing" || self.last_state == "paused" {
            return Ok(());
        }
        self.script("M5")
    }

    fn continue_job(&mut self, file: &str, position: u64, back_lines: usize) -> Result<()> {
        let url = format!("{}/server/files/gcodes/{}", self.base, encode_path(file));
        let text = http_agent(Duration::from_secs(60))
            .get(&url)
            .call()?
            .body_mut()
            .with_config()
            .limit(512 * 1024 * 1024)
            .read_to_string()?;
        let rest = continue_gcode(&text, position as usize, back_lines)
            .ok_or_else(|| crate::DriverError::Other("Nothing left to run in that job.".into()))?;
        let stem = file.trim_end_matches(".gcode");
        let stem = stem.strip_suffix("-continue").unwrap_or(stem);
        let name = format!("{}-continue.gcode", stem.rsplit('/').next().unwrap_or(stem));
        self.upload(&name, &rest)?;
        self.post("/printer/print/start", json!({ "filename": name }))?;
        self.job_running = true;
        Ok(())
    }

    fn stop(&mut self) -> Result<()> {
        // Laser off first, then cancel (CANCEL_PRINT should also call M5).
        let off = self.script("M5");
        if self.job_running || self.last_state == "printing" || self.last_state == "paused" {
            self.post("/printer/print/cancel", json!({}))?;
        }
        off
    }

    fn send(&mut self, line: &str) -> Result<()> {
        self.script(line)
    }

    fn emergency_stop(&mut self) -> Result<()> {
        self.post("/printer/emergency_stop", json!({}))?;
        Ok(())
    }

    fn firmware_restart(&mut self) -> Result<()> {
        self.post("/printer/firmware_restart", json!({}))?;
        Ok(())
    }

    fn run_lines(&mut self, gcode: &str) -> Result<()> {
        // One script call, so Klipper runs the moves back to back.
        let script: Vec<&str> = gcode
            .lines()
            .map(|l| l.split(';').next().unwrap_or("").trim())
            .filter(|l| !l.is_empty())
            .collect();
        self.script(&script.join("\n"))
    }
}

/// An HTTP client with an overall timeout per request.
pub(crate) fn http_agent(timeout: Duration) -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(timeout))
        .build()
        .into()
}

/// Uploads a file to a Moonraker root (`gcodes` or `config`).
pub(crate) fn upload(
    agent: &ureq::Agent,
    base: &str,
    root: &str,
    name: &str,
    data: &[u8],
) -> Result<()> {
    let boundary = format!("----beamistry{}", fastrand_u64());
    let mut body = Vec::new();
    // A file in a subfolder goes up as folder ("path") plus file name.
    let (folder, file) = match name.rsplit_once('/') {
        Some((d, f)) => (Some(d), f),
        None => (None, name),
    };
    body.extend_from_slice(
        format!("--{boundary}\r\nContent-Disposition: form-data; name=\"root\"\r\n\r\n{root}\r\n")
            .as_bytes(),
    );
    if let Some(d) = folder {
        body.extend_from_slice(
            format!("--{boundary}\r\nContent-Disposition: form-data; name=\"path\"\r\n\r\n{d}\r\n")
                .as_bytes(),
        );
    }
    body.extend_from_slice(
        format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; \
             filename=\"{file}\"\r\nContent-Type: application/octet-stream\r\n\r\n"
        )
        .as_bytes(),
    );
    body.extend_from_slice(data);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    agent
        .post(format!("{base}/server/files/upload"))
        .header(
            "Content-Type",
            &format!("multipart/form-data; boundary={boundary}"),
        )
        .send(&body[..])?;
    Ok(())
}

/// Splits Klipper's object list into temperature objects and user macros.
/// Macros starting with `_` are internal by convention and left out.
pub fn classify_objects(objects: &[String]) -> (Vec<String>, Vec<String>) {
    let mut sensors = Vec::new();
    let mut macros = Vec::new();
    for o in objects {
        let lower = o.to_lowercase();
        if lower.starts_with("extruder")
            || lower == "heater_bed"
            || lower.starts_with("heater_generic ")
            || lower.starts_with("temperature_sensor ")
        {
            sensors.push(o.clone());
        } else if let Some(m) = o.strip_prefix("gcode_macro ") {
            let m = m.trim();
            let internal = m.starts_with('_')
                || matches!(m.to_uppercase().as_str(), "M3" | "M4" | "M5")
                || m.to_uppercase().starts_with("OPENLASER");
            if !internal {
                macros.push(m.to_string());
            }
        }
    }
    sensors.truncate(12);
    macros.sort();
    (sensors, macros)
}

/// A printer macro that is about printing: its name says so (filament,
/// purge, print start…) or it drives the extruder or heats the hotend.
pub fn is_printing_macro(name: &str, body: &str) -> bool {
    let n = name.to_uppercase();
    const NAMES: [&str; 26] = [
        "PRINT_START",
        "START_PRINT",
        "PRINT_END",
        "END_PRINT",
        "FILAMENT",
        "PURGE",
        "PRIME",
        "NOZZLE",
        "EXTRUDE",
        "RETRACT",
        "HOTEND",
        "PREHEAT",
        "HEAT_SOAK",
        "BED_MESH",
        "LOAD",
        "M600",
        "M109",
        "M190",
        "M104",
        "M140",
        "M106",
        "M107",
        "PID",
        "PRESSURE_ADVANCE",
        "SET_PA",
        "SPOOL",
    ];
    if NAMES.iter().any(|k| n.contains(k)) {
        return true;
    }
    let b = body.to_uppercase();
    if b.contains("EXTRUDER")
        || b.contains("M104")
        || b.contains("M109")
        || b.contains("M83")
        || b.contains("M82")
    {
        return true;
    }
    // An extrusion move: G0/G1 with an E word.
    b.lines().any(|l| {
        let l = l.split(';').next().unwrap_or("").trim();
        (l.starts_with("G1 ")
            || l.starts_with("G0 ")
            || l.starts_with("G1E")
            || l.starts_with("G0E"))
            && l.split_whitespace().skip(1).any(|w| {
                w.starts_with('E')
                    && w[1..]
                        .chars()
                        .next()
                        .is_some_and(|c| c.is_ascii_digit() || c == '-' || c == '{' || c == '.')
            })
    })
}

/// An object name made safe for a query string.
fn encode(name: &str) -> String {
    name.bytes()
        .map(|b| match b {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'_' | b'-' | b'.' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// Beamistry's own macros among Klipper's objects, upper case.
pub fn laser_macros(objects: &[String]) -> Vec<String> {
    objects
        .iter()
        .filter_map(|o| o.strip_prefix("gcode_macro "))
        .map(|m| m.trim().to_uppercase())
        .filter(|m| m.starts_with("OPENLASER") || m.starts_with("_OPENLASER"))
        .collect()
}

/// A camera the printer knows about.
#[derive(Debug, Clone, PartialEq)]
pub struct Webcam {
    pub name: String,
    /// Full address of a single JPEG picture.
    pub snapshot_url: String,
}

/// A webcam address as the printer gives it (often relative, served by the
/// printer's web server) made absolute.
pub fn resolve_webcam_url(printer: &str, url: &str) -> Option<String> {
    let url = url.trim();
    if url.is_empty() {
        return None;
    }
    if url.starts_with("http://") || url.starts_with("https://") {
        return Some(url.to_string());
    }
    let base = normalize_url(printer).ok()?;
    let (scheme, rest) = base.split_once("://")?;
    let host = rest.split('/').next().unwrap_or(rest);
    // Moonraker's own port (7125) doesn't serve the camera; the web server does.
    let host = host.strip_suffix(":7125").unwrap_or(host);
    let path = if url.starts_with('/') {
        url.to_string()
    } else {
        format!("/{url}")
    };
    Some(format!("{scheme}://{host}{path}"))
}

/// The printer's cameras (Moonraker's webcam list).
pub fn webcams(printer: &str) -> Result<Vec<Webcam>> {
    let base = normalize_url(printer)?;
    let agent = http_agent(Duration::from_secs(4));
    let v: Value = agent
        .get(&format!("{base}/server/webcams/list"))
        .call()?
        .body_mut()
        .read_json()?;
    Ok(v["result"]["webcams"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter(|w| w["enabled"].as_bool() != Some(false))
                .filter_map(|w| {
                    let snap = w["snapshot_url"].as_str().unwrap_or("");
                    Some(Webcam {
                        name: w["name"].as_str().unwrap_or("Camera").to_string(),
                        snapshot_url: resolve_webcam_url(printer, snap)?,
                    })
                })
                .collect()
        })
        .unwrap_or_default())
}

/// Puts a G-code file in the printer's gcodes folder without starting it.
pub fn upload_gcode(printer: &str, name: &str, gcode: &str) -> Result<()> {
    let base = normalize_url(printer)?;
    let agent = http_agent(Duration::from_secs(60));
    upload(&agent, &base, "gcodes", name, gcode.as_bytes())
}

/// One picture from a camera, as JPEG (or whatever it serves).
pub fn snapshot(url: &str) -> Result<Vec<u8>> {
    let agent = http_agent(Duration::from_secs(4));
    let mut resp = agent.get(url).call()?;
    Ok(resp
        .body_mut()
        .with_config()
        .limit(16 * 1024 * 1024)
        .read_to_vec()?)
}

pub(crate) fn normalize_url(url: &str) -> Result<String> {
    let url = url.trim().trim_end_matches('/');
    if url.is_empty() {
        return Err(DriverError::Other("enter the printer address first".into()));
    }
    Ok(
        if url.starts_with("http://") || url.starts_with("https://") {
            url.to_string()
        } else {
            format!("http://{url}")
        },
    )
}

fn encode_path(p: &str) -> String {
    p.split('/').map(encode).collect::<Vec<_>>().join("/")
}

/// A job's G-code from `position` (bytes) on, made to run by itself: the
/// start of the file (setup, focus), then a move with the laser off to
/// where the head was, Z, air and speed as they were, the laser as it was,
/// and the rest. `back_lines` moves earlier than `position`, as Klipper
/// reads ahead of the moves. `None` if nothing is left to do.
pub fn continue_gcode(text: &str, position: usize, back_lines: usize) -> Option<String> {
    let is_move = |l: &str| {
        let l = l.trim_start();
        l.starts_with("G0 ") || l.starts_with("G1 ") || l.starts_with("M3") || l.starts_with("M4")
    };
    let lines: Vec<&str> = text.lines().collect();
    // Line index at the byte position.
    let mut at = lines.len();
    let mut offset = 0usize;
    for (i, l) in lines.iter().enumerate() {
        if offset + l.len() >= position {
            at = i;
            break;
        }
        offset += l.len() + 1;
    }
    let header_end = lines.iter().position(|l| is_move(l))?;
    // Back up over `back_lines` moves.
    let mut start = at.max(header_end);
    let mut backed = 0;
    while start > header_end && backed < back_lines {
        start -= 1;
        if lines[start].trim_start().starts_with("G1 ") {
            backed += 1;
        }
    }
    let rest = &lines[start..];
    let end = lines
        .iter()
        .rposition(|l| l.trim_start().starts_with("M5 ; laser off"));
    // Only the end is left: nothing to continue.
    if !rest.iter().any(|l| l.trim_start().starts_with("G1 ")) || end.is_some_and(|e| start >= e) {
        return None;
    }
    // The state just before `start`.
    let word = |l: &str, k: char| -> Option<f64> {
        l.split(';')
            .next()?
            .split_whitespace()
            .find_map(|w| w.strip_prefix(k).and_then(|v| v.parse().ok()))
    };
    let (mut x, mut y, mut z) = (None, None, None);
    let (mut f, mut travel_f, mut s) = (None, None, None);
    let mut laser = false;
    let mut air: Option<&str> = None;
    for l in &lines[header_end..start] {
        let code = l.split(';').next().unwrap_or("").trim();
        if code.starts_with("G0 ") || code.starts_with("G1 ") {
            if let Some(v) = word(l, 'X') {
                x = Some(v);
            }
            if let Some(v) = word(l, 'Y') {
                y = Some(v);
            }
            if let Some(v) = word(l, 'Z') {
                z = Some(v);
            }
            if let Some(v) = word(l, 'F') {
                f = Some(v);
                if code.starts_with("G0 ") && word(l, 'Z').is_none() {
                    travel_f = Some(v);
                }
            }
        } else if code.starts_with("M3") || code.starts_with("M4") {
            laser = true;
            s = word(l, 'S').or(s);
        } else if code.starts_with("M5") {
            laser = false;
        }
        if l.contains("; air assist") {
            air = Some(l);
        }
    }
    let num = |v: f64| {
        let t = format!("{v:.3}");
        t.trim_end_matches('0').trim_end_matches('.').to_string()
    };
    let mut out = String::new();
    for l in &lines[..header_end] {
        out.push_str(l);
        out.push('\n');
    }
    out.push_str("; Beamistry: continuing an interrupted job\n");
    out.push_str("M5\n");
    if let Some(z) = z {
        out.push_str(&format!("G0 Z{}\n", num(z)));
    }
    if let Some(a) = air {
        out.push_str(a);
        out.push('\n');
    }
    if let (Some(x), Some(y)) = (x, y) {
        let tf = travel_f.or(f).unwrap_or(3000.0);
        out.push_str(&format!("G0 X{} Y{} F{}\n", num(x), num(y), num(tf)));
    }
    if let Some(f) = f {
        out.push_str(&format!("G1 F{}\n", num(f)));
    }
    if laser {
        out.push_str(&format!("M3 S{}\n", num(s.unwrap_or(0.0))));
    }
    for l in rest {
        out.push_str(l);
        out.push('\n');
    }
    Some(out)
}

fn sanitize(name: &str) -> String {
    let s: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    if s.is_empty() {
        "openlaser_job".into()
    } else {
        s
    }
}

/// A cheap unique-enough number for the multipart boundary.
fn fastrand_u64() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(42)
}

#[cfg(test)]
mod tests {
    #[test]
    fn continuing_a_job() {
        let g = "; Generated by Beamistry for Klipper\nM5 ; laser off\nG21\nG90\nOPENLASER_START THICKNESS=3 ; tool\n\
G0 X10 Y10 F6000\nM3 S500\nG1 X20 Y10 F1200\nG1 X20 Y20\nG1 X10 Y20\nM5\nG0 X50 Y50 F6000\nM3 S300\nG1 X60 Y50 F600\nG1 X60 Y60\nM5 ; laser off\nOPENLASER_END\n";
        // Klipper had read up to the start of "G1 X10 Y20".
        let pos = g.find("G1 X10 Y20").unwrap();
        let c = super::continue_gcode(g, pos, 0).unwrap();
        assert!(c.starts_with("; Generated by Beamistry"), "{c}");
        assert!(c.contains("OPENLASER_START THICKNESS=3"));
        // Back to where the head was, laser off, then the laser as it was.
        let tail = &c[c.find("continuing").unwrap()..];
        assert!(
            tail.contains("M5\nG0 X20 Y20 F6000\nG1 F1200\nM3 S500\nG1 X10 Y20\nM5\nG0 X50 Y50"),
            "{tail}"
        );
        assert!(!tail.contains("G1 X20 Y10"));
        // One move further back.
        let c = super::continue_gcode(g, pos, 1).unwrap();
        let tail = &c[c.find("continuing").unwrap()..];
        assert!(
            tail.contains("G0 X20 Y10 F6000\nG1 F1200\nM3 S500\nG1 X20 Y20\n"),
            "{tail}"
        );
        // At the end there's nothing left.
        assert!(
            super::continue_gcode(g, g.find("M5 ; laser off\nOPENLASER_END").unwrap(), 0).is_none()
        );
    }

    use super::*;

    #[test]
    fn webcam_urls_resolve() {
        assert_eq!(
            resolve_webcam_url("voron.local:7125", "/webcam/?action=snapshot").as_deref(),
            Some("http://voron.local/webcam/?action=snapshot")
        );
        assert_eq!(
            resolve_webcam_url("http://10.0.0.5", "webcam/snap").as_deref(),
            Some("http://10.0.0.5/webcam/snap")
        );
        assert_eq!(
            resolve_webcam_url("x", "http://cam/a.jpg").as_deref(),
            Some("http://cam/a.jpg")
        );
        assert!(resolve_webcam_url("x", "").is_none());
    }

    #[test]
    fn urls_get_a_scheme() {
        assert_eq!(
            normalize_url("voron.local:7125/").unwrap(),
            "http://voron.local:7125"
        );
        assert_eq!(normalize_url("https://x").unwrap(), "https://x");
        assert!(normalize_url("  ").is_err());
    }

    #[test]
    fn objects_are_classified() {
        let objs: Vec<String> = [
            "extruder",
            "extruder1",
            "heater_bed",
            "temperature_sensor chamber",
            "gcode_macro PRINT_START",
            "gcode_macro _helper",
            "gcode_macro M3",
            "gcode_macro OPENLASER_START",
            "fan",
            "toolhead",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        let (s, m) = classify_objects(&objs);
        assert_eq!(
            s,
            vec![
                "extruder",
                "extruder1",
                "heater_bed",
                "temperature_sensor chamber"
            ]
        );
        assert_eq!(m, vec!["PRINT_START"]);
    }

    #[test]
    fn file_names_are_safe() {
        assert_eq!(sanitize("my sign v2!"), "my_sign_v2_");
        assert_eq!(sanitize(""), "openlaser_job");
    }
}

/// Responses newer than `since` from a `/server/gcode_store` reply, oldest
/// first. The first call only notes where the store ends.
pub fn new_responses(v: &Value, since: &mut Option<f64>) -> Vec<String> {
    let Some(items) = v["result"]["gcode_store"].as_array() else {
        return Vec::new();
    };
    let newest = items
        .iter()
        .filter_map(|i| i["time"].as_f64())
        .fold(f64::NEG_INFINITY, f64::max);
    let Some(after) = *since else {
        *since = Some(if newest.is_finite() { newest } else { 0.0 });
        return Vec::new();
    };
    let out = items
        .iter()
        .filter(|i| i["time"].as_f64().is_some_and(|t| t > after))
        .filter(|i| i["type"].as_str() == Some("response"))
        .filter_map(|i| i["message"].as_str())
        .map(|m| {
            m.trim()
                .trim_start_matches("// ")
                .trim_start_matches("echo: ")
                .to_string()
        })
        .filter(|m| !m.is_empty())
        .collect();
    if newest.is_finite() {
        *since = Some(newest.max(after));
    }
    out
}

/// The trigger height from an `OPENLASER_PROBE_Z=…` console line.
/// Where the dot really is after a move past the limits (setup guide):
/// `OPENLASER_TRUE_XY=x,y` from the OPENLASER_FREE_JOG macro.
pub fn true_xy(line: &str) -> Option<[f64; 2]> {
    let key = "OPENLASER_TRUE_XY=";
    let rest = &line[line.find(key)? + key.len()..];
    let (x, y) = rest.split_whitespace().next()?.split_once(',')?;
    Some([x.parse().ok()?, y.parse().ok()?])
}

pub fn probe_z(line: &str) -> Option<f64> {
    let rest = &line[line.find("OPENLASER_PROBE_Z=")? + "OPENLASER_PROBE_Z=".len()..];
    rest.split_whitespace().next()?.parse().ok()
}

#[cfg(test)]
mod console_tests {
    use super::*;

    #[test]
    fn only_new_responses() {
        let store = |items: Value| json!({"result": {"gcode_store": items}});
        let mut since = None;
        let first = store(json!([{"message": "old", "time": 10.0, "type": "response"}]));
        assert!(
            new_responses(&first, &mut since).is_empty(),
            "backlog skipped"
        );
        let next = store(json!([
            {"message": "old", "time": 10.0, "type": "response"},
            {"message": "PROBE", "time": 11.0, "type": "command"},
            {"message": "// probe at 5.000,5.000 is z=1.234", "time": 12.0, "type": "response"},
            {"message": "echo: OPENLASER_PROBE_Z=1.234", "time": 12.5, "type": "response"}
        ]));
        let got = new_responses(&next, &mut since);
        assert_eq!(
            got,
            ["probe at 5.000,5.000 is z=1.234", "OPENLASER_PROBE_Z=1.234"]
        );
        assert!(new_responses(&next, &mut since).is_empty(), "not repeated");
        assert_eq!(probe_z(&got[1]), Some(1.234));
        assert_eq!(probe_z("< OPENLASER_PROBE_Z=-0.5"), Some(-0.5));
        assert_eq!(probe_z("nothing"), None);
    }
}

#[cfg(test)]
mod laser_macro_tests {
    #[test]
    fn own_macros_are_found_even_though_hidden() {
        let o = vec![
            "gcode_macro OPENLASER_FREE_JOG".to_string(),
            "gcode_macro openlaser_power".to_string(),
            "gcode_macro PRINT_START".to_string(),
        ];
        assert_eq!(
            super::laser_macros(&o),
            vec![
                "OPENLASER_FREE_JOG".to_string(),
                "OPENLASER_POWER".to_string()
            ]
        );
        assert!(super::classify_objects(&o).1 == vec!["PRINT_START".to_string()]);
    }
}

#[cfg(test)]
mod printing_macro_tests {
    use super::is_printing_macro;

    #[test]
    fn printing_macros_are_spotted() {
        assert!(is_printing_macro("PRINT_START", ""));
        assert!(is_printing_macro("Load_Filament", ""));
        assert!(is_printing_macro("CLEAN", "G1 X10 Y10\nG1 E-2 F1800"));
        assert!(is_printing_macro(
            "WARM",
            "SET_HEATER_TEMPERATURE HEATER=extruder TARGET=200"
        ));
        assert!(is_printing_macro("TIP", "M109 S{temp}"));
        assert!(!is_printing_macro("PARK", "G90\nG1 X10 Y300 F6000"));
        assert!(!is_printing_macro(
            "LIGHTS_ON",
            "SET_PIN PIN=caselight VALUE=1"
        ));
        assert!(!is_printing_macro("QUAD_GANTRY_LEVEL", ""));
    }
}
