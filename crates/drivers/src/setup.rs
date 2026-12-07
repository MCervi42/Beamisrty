// SPDX-License-Identifier: GPL-3.0-or-later
//! Installing OpenLaser's Klipper config through Moonraker, with a backup
//! and automatic rollback if Klipper doesn't come back up.
//!
//! These calls block; run them on a background thread.

use crate::moonraker::{http_agent, normalize_url};
use crate::{DriverError, Result};
use serde_json::{json, Value};
use std::time::{Duration, Instant};

/// What the printer reports about its configuration.
#[derive(Debug, Clone)]
pub struct PrinterConfig {
    /// `configfile.settings`: every section Klipper loaded, parsed.
    pub settings: Value,
    /// `toolhead`: travel limits and homed axes.
    pub toolhead: Value,
    /// The text of `printer.cfg`.
    pub printer_cfg: String,
    /// Text of an existing `openlaser.cfg`, if any.
    pub openlaser_cfg: Option<String>,
}

/// Result of an install, needed to roll it back.
#[derive(Debug, Clone)]
pub struct Installed {
    /// Backup of `printer.cfg` (path inside the config root).
    pub printer_backup: String,
    /// Backup of the previous `openlaser.cfg`, if there was one.
    pub openlaser_backup: Option<String>,
    pub include_added: bool,
}

/// Klipper's state after a restart.
#[derive(Debug, Clone, PartialEq)]
pub struct KlipperState {
    pub ready: bool,
    pub state: String,
    pub message: String,
}

pub struct Setup {
    base: String,
    agent: ureq::Agent,
}

impl Setup {
    pub fn new(url: &str) -> Result<Self> {
        Ok(Self {
            base: normalize_url(url)?,
            agent: http_agent(Duration::from_secs(10)),
        })
    }

    fn get_json(&self, path: &str) -> Result<Value> {
        let url = format!("{}{}", self.base, path);
        Ok(self.agent.get(&url).call()?.body_mut().read_json()?)
    }

    fn get_text(&self, path: &str) -> Result<String> {
        let url = format!("{}{}", self.base, path);
        Ok(self.agent.get(&url).call()?.body_mut().read_to_string()?)
    }

    fn post(&self, path: &str, body: Value) -> Result<Value> {
        let url = format!("{}{}", self.base, path);
        Ok(self
            .agent
            .post(&url)
            .send_json(body)?
            .body_mut()
            .read_json()?)
    }

    /// Reads the printer's parsed config and the config files.
    pub fn read(&self) -> Result<PrinterConfig> {
        let v = self.get_json("/printer/objects/query?configfile=settings&toolhead")?;
        let status = &v["result"]["status"];
        let settings = status["configfile"]["settings"].clone();
        if !settings.is_object() {
            return Err(DriverError::Other(
                "the printer did not report its configuration; is Klipper running?".into(),
            ));
        }
        Ok(PrinterConfig {
            settings,
            toolhead: status["toolhead"].clone(),
            printer_cfg: self.get_text("/server/files/config/printer.cfg")?,
            openlaser_cfg: self
                .get_text(&format!(
                    "/server/files/config/{}",
                    openlaser_klipper_name()
                ))
                .ok(),
        })
    }

    fn copy(&self, source: &str, dest: &str) -> Result<()> {
        self.post(
            "/server/files/copy",
            json!({ "source": format!("config/{source}"), "dest": format!("config/{dest}") }),
        )?;
        Ok(())
    }

    fn upload_config(&self, name: &str, text: &str) -> Result<()> {
        crate::moonraker::upload(&self.agent, &self.base, "config", name, text.as_bytes())
    }

    /// Backs up, writes `openlaser.cfg`, and adds the include line if asked.
    pub fn install(
        &self,
        cfg: &str,
        add_include: bool,
        current: &PrinterConfig,
    ) -> Result<Installed> {
        let stamp = timestamp();
        let printer_backup = format!("printer.cfg.openlaser-backup-{stamp}");
        self.copy("printer.cfg", &printer_backup)?;
        let openlaser_backup = match current.openlaser_cfg {
            Some(_) => {
                let b = format!("{}.backup-{stamp}", openlaser_klipper_name());
                self.copy(openlaser_klipper_name(), &b)?;
                Some(b)
            }
            None => None,
        };
        self.upload_config(openlaser_klipper_name(), cfg)?;
        let mut include_added = false;
        if add_include && !openlaser_klipper::has_include(&current.printer_cfg) {
            self.upload_config(
                "printer.cfg",
                &openlaser_klipper::add_include(&current.printer_cfg),
            )?;
            include_added = true;
        }
        Ok(Installed {
            printer_backup,
            openlaser_backup,
            include_added,
        })
    }

    /// Restarts Klipper and waits until it is ready or reports an error.
    pub fn restart_and_wait(&self, timeout: Duration) -> Result<KlipperState> {
        self.post("/printer/firmware_restart", json!({}))?;
        std::thread::sleep(Duration::from_secs(2));
        let started = Instant::now();
        let mut last = KlipperState {
            ready: false,
            state: "startup".into(),
            message: String::new(),
        };
        while started.elapsed() < timeout {
            if let Ok(v) = self.get_json("/printer/info") {
                let r = &v["result"];
                last = KlipperState {
                    ready: r["state"] == "ready",
                    state: r["state"].as_str().unwrap_or("").to_string(),
                    message: r["state_message"].as_str().unwrap_or("").trim().to_string(),
                };
                if last.state == "ready" || last.state == "error" || last.state == "shutdown" {
                    return Ok(last);
                }
            }
            std::thread::sleep(Duration::from_secs(1));
        }
        Ok(last)
    }

    /// Checks that the laser pin and macros were loaded.
    pub fn verify(&self) -> Result<Vec<(String, bool)>> {
        let v = self.get_json("/printer/objects/list")?;
        let objects: Vec<String> = v["result"]["objects"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|o| o.as_str().map(str::to_lowercase))
                    .collect()
            })
            .unwrap_or_default();
        let has = |name: &str| objects.iter().any(|o| o == name);
        Ok(vec![
            (
                "Laser pin loaded".into(),
                has("pwm_tool openlaser_laser") || has("output_pin openlaser_laser"),
            ),
            (
                "Laser commands (M3/M5) loaded".into(),
                has("gcode_macro m3") && has("gcode_macro m5"),
            ),
            (
                "Job start/end macros loaded".into(),
                has("gcode_macro openlaser_start"),
            ),
            ("Pause and resume available".into(), has("pause_resume")),
        ])
    }

    /// Restores the backups and restarts Klipper.
    pub fn rollback(&self, installed: &Installed) -> Result<KlipperState> {
        self.copy(&installed.printer_backup, "printer.cfg")?;
        if let Some(b) = &installed.openlaser_backup {
            self.copy(b, openlaser_klipper_name())?;
        }
        self.restart_and_wait(Duration::from_secs(40))
    }
}

fn openlaser_klipper_name() -> &'static str {
    openlaser_klipper::CONFIG_FILE
}

fn timestamp() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpListener;
    use std::sync::{Arc, Mutex};

    /// A tiny fake Moonraker: serves canned JSON and keeps uploaded files.
    #[derive(Default)]
    struct Fake {
        files: HashMap<String, String>,
        requests: Vec<String>,
    }

    fn serve(fake: Arc<Mutex<Fake>>) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { continue };
                let fake = fake.clone();
                std::thread::spawn(move || loop {
                    let mut reader = BufReader::new(stream.try_clone().unwrap());
                    let mut line = String::new();
                    if reader.read_line(&mut line).unwrap_or(0) == 0 {
                        return;
                    }
                    let mut len = 0usize;
                    loop {
                        let mut h = String::new();
                        reader.read_line(&mut h).unwrap();
                        if h == "\r\n" {
                            break;
                        }
                        if let Some(v) = h.to_lowercase().strip_prefix("content-length:") {
                            len = v.trim().parse().unwrap();
                        }
                    }
                    let mut body = vec![0; len];
                    reader.read_exact(&mut body).unwrap();
                    let body = String::from_utf8_lossy(&body).to_string();
                    let mut parts = line.split_whitespace();
                    let (method, path) = (parts.next().unwrap(), parts.next().unwrap().to_string());
                    let reply = handle(&mut fake.lock().unwrap(), method, &path, &body);
                    let (status, text) = match reply {
                        Some(t) => ("200 OK", t),
                        None => ("404 Not Found", "{}".into()),
                    };
                    let _ = write!(
                        stream,
                        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{text}",
                        text.len()
                    );
                });
            }
        });
        format!("http://{addr}")
    }

    fn handle(f: &mut Fake, method: &str, path: &str, body: &str) -> Option<String> {
        f.requests.push(format!("{method} {path}"));
        if path.starts_with("/printer/objects/query") {
            return Some(
                json!({"result": {"status": {
                    "configfile": {"settings": {"mcu": {}, "virtual_sdcard": {}}},
                    "toolhead": {"axis_minimum": [0.0, 0.0, 0.0, 0.0], "axis_maximum": [250.0, 210.0, 200.0, 0.0], "homed_axes": ""}
                }}})
                .to_string(),
            );
        }
        if let Some(name) = path.strip_prefix("/server/files/config/") {
            return f.files.get(name).cloned();
        }
        if path == "/server/files/copy" {
            let v: Value = serde_json::from_str(body).unwrap();
            let src = v["source"].as_str()?.strip_prefix("config/")?.to_string();
            let dst = v["dest"].as_str()?.strip_prefix("config/")?.to_string();
            let data = f.files.get(&src)?.clone();
            f.files.insert(dst, data);
            return Some("{\"result\":{}}".into());
        }
        if path == "/server/files/upload" {
            assert!(
                body.contains("name=\"root\"\r\n\r\nconfig\r\n"),
                "root field: {body}"
            );
            let name = body
                .split("filename=\"")
                .nth(1)?
                .split('"')
                .next()?
                .to_string();
            let content = body.split("application/octet-stream\r\n\r\n").nth(1)?;
            let content = &content[..content.rfind("\r\n--").unwrap()];
            f.files.insert(name, content.to_string());
            return Some("{\"result\":{}}".into());
        }
        if path == "/printer/firmware_restart" {
            return Some("{\"result\":\"ok\"}".into());
        }
        if path == "/printer/info" {
            return Some(
                json!({"result": {"state": "ready", "state_message": "Printer is ready"}})
                    .to_string(),
            );
        }
        if path == "/printer/objects/list" {
            return Some(
                json!({"result": {"objects": [
                "output_pin openlaser_laser", "gcode_macro M3", "gcode_macro M5",
                "gcode_macro OPENLASER_START", "pause_resume"]}})
                .to_string(),
            );
        }
        None
    }

    #[test]
    fn install_verify_and_rollback_against_fake_moonraker() {
        let fake = Arc::new(Mutex::new(Fake::default()));
        let original = "# printer\n[mcu]\nserial: x\n";
        fake.lock()
            .unwrap()
            .files
            .insert("printer.cfg".into(), original.into());
        let url = serve(fake.clone());

        let setup = Setup::new(&url).unwrap();
        let current = setup.read().unwrap();
        assert_eq!(current.printer_cfg, original);
        assert!(current.openlaser_cfg.is_none());
        assert_eq!(current.toolhead["axis_maximum"][0], 250.0);

        let installed = setup
            .install("[output_pin openlaser_laser]\npin: PA0\n", true, &current)
            .unwrap();
        assert!(installed.include_added);
        {
            let f = fake.lock().unwrap();
            assert_eq!(
                f.files["openlaser.cfg"],
                "[output_pin openlaser_laser]\npin: PA0\n"
            );
            assert!(f.files["printer.cfg"].contains("[include openlaser.cfg]\n\n[mcu]"));
            assert_eq!(f.files[&installed.printer_backup], original);
        }
        let state = setup.restart_and_wait(Duration::from_secs(10)).unwrap();
        assert!(state.ready);
        assert!(setup.verify().unwrap().iter().all(|(_, ok)| *ok));

        setup.rollback(&installed).unwrap();
        assert_eq!(fake.lock().unwrap().files["printer.cfg"], original);
    }
}
