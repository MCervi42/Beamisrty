// SPDX-License-Identifier: AGPL-3.0-or-later
//! Installing Beamistry's Klipper config through Moonraker, with a backup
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
    /// Other files changed (swappable head): (file, backup).
    pub other_backups: Vec<(String, String)>,
}

/// How to install for a swappable head.
#[derive(Debug, Clone)]
pub struct SharedInstall {
    /// The laser head is fitted now: install straight into laser mode.
    pub laser_now: bool,
    /// Print-head sections laser mode turns off.
    pub head_sections: Vec<String>,
    /// `openlaser-frame.cfg` (the laser's coordinates; comments only until
    /// the bed guide has measured them).
    pub frame_cfg: String,
}

/// What writing the laser's coordinates did.
#[derive(Debug, Clone)]
pub struct FrameWrite {
    pub state: KlipperState,
    /// Klipper didn't start with them, so the previous files were put back.
    pub rolled_back: bool,
}

/// Files Beamistry backed up at one moment, restorable together.
#[derive(Debug, Clone, PartialEq)]
pub struct BackupSet {
    /// Seconds since 1970.
    pub stamp: u64,
    /// (original file, backup file)
    pub files: Vec<(String, String)>,
}

/// Result of switching a swappable head between printer and laser mode.
#[derive(Debug, Clone)]
pub struct ModeSwitch {
    pub laser: bool,
    pub state: KlipperState,
    /// The switch failed and the previous files were put back.
    pub rolled_back: bool,
    /// Files changed (relative to the config folder).
    pub changed: Vec<String>,
    /// Something to tell the user, if any.
    pub note: Option<String>,
}

fn encode_path(p: &str) -> String {
    p.split('/')
        .map(|seg| {
            seg.bytes()
                .map(|b| match b {
                    b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                        (b as char).to_string()
                    }
                    _ => format!("%{b:02X}"),
                })
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join("/")
}

/// Backups and other files Beamistry shouldn't treat as part of the config.
fn is_backup(path: &str) -> bool {
    path.contains("openlaser-backup") || path.contains(".backup-") || path.ends_with(".bkp")
}

/// How many backup sets to keep on the printer (the oldest, the config from
/// before Beamistry changed anything, is always kept too). 0 keeps all.
/// The app sets it from its settings.
pub static KEEP_BACKUPS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(10);

/// Which backup sets to delete to keep the newest `keep` (newest first in,
/// as `backup_sets` gives them). The oldest is never deleted.
pub fn sets_to_prune(sets: &[BackupSet], keep: usize) -> Vec<BackupSet> {
    if keep == 0 || sets.len() <= keep + 1 {
        return Vec::new();
    }
    sets[keep..sets.len() - 1].to_vec()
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
        let info = self.state()?;
        if info.state == "error" {
            return Err(DriverError::Other(format!(
                "Klipper can't load its configuration, so it can't be read:\n{}\n\nFix printer.cfg \
                 first. If Beamistry changed it, restore one of its backups (below).",
                info.message
            )));
        }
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

    fn delete_file(&self, path: &str) -> Result<()> {
        let url = format!("{}/server/files/config/{}", self.base, encode_path(path));
        self.agent.delete(&url).call()?;
        Ok(())
    }

    /// Deletes every file of a backup set.
    pub fn delete_set(&self, set: &BackupSet) -> Result<()> {
        for (_, backup) in &set.files {
            self.delete_file(backup)?;
        }
        Ok(())
    }

    /// Deletes older backup sets, keeping the newest `keep` and the oldest.
    /// Returns how many sets were deleted.
    pub fn prune_backups(&self, keep: usize) -> Result<usize> {
        let sets = self.backup_sets()?;
        let old = sets_to_prune(&sets, keep);
        for set in &old {
            self.delete_set(set)?;
        }
        Ok(old.len())
    }

    /// Pruning after a change, by the app's setting; a failure here
    /// doesn't fail the change.
    fn tidy(&self) {
        let keep = KEEP_BACKUPS.load(std::sync::atomic::Ordering::Relaxed);
        if keep > 0 {
            let _ = self.prune_backups(keep);
        }
    }

    fn upload_config(&self, name: &str, text: &str) -> Result<()> {
        crate::moonraker::upload(&self.agent, &self.base, "config", name, text.as_bytes())
    }

    /// Backs up, writes `openlaser.cfg`, and adds the include line if asked.
    pub fn install(
        &self,
        cfg: &str,
        add_include: bool,
        shared: Option<&SharedInstall>,
        current: &PrinterConfig,
    ) -> Result<Installed> {
        let stamp = timestamp();
        let printer_backup = format!("printer.cfg.openlaser-backup-{stamp}");
        self.copy("printer.cfg", &printer_backup)?;
        let mut other_backups = Vec::new();
        let openlaser_backup = match current.openlaser_cfg {
            Some(_) => {
                let b = format!("{}.openlaser-backup-{stamp}", openlaser_klipper_name());
                self.copy(openlaser_klipper_name(), &b)?;
                Some(b)
            }
            None => None,
        };
        self.upload_config(openlaser_klipper_name(), cfg)?;
        let mut include_added = false;
        if let Some(sh_opts) = shared {
            // Swappable head: printer.cfg includes the mode file (at its end)
            // and the print head's sections are switched to match the head
            // that's fitted now, all before one restart.
            use beamistry_klipper::shared as sh;
            let laser = sh_opts.laser_now;
            let files = self.config_files()?;
            if files.contains_key(sh::MODE_FILE) {
                let b = format!("{}.openlaser-backup-{stamp}", sh::MODE_FILE);
                self.copy(sh::MODE_FILE, &b)?;
                other_backups.push((sh::MODE_FILE.to_string(), b));
            }
            let printer = sh::switch_text(
                &sh::use_mode_include(&current.printer_cfg),
                &sh_opts.head_sections,
                laser,
            );
            if printer != current.printer_cfg {
                self.upload_config("printer.cfg", &printer)?;
                include_added = true;
            }
            for path in sh::loaded_files(&files) {
                if path == "printer.cfg"
                    || path == openlaser_klipper_name()
                    || path == sh::MODE_FILE
                {
                    continue;
                }
                let Some(old) = files.get(&path) else {
                    continue;
                };
                let new = sh::switch_text(old, &sh_opts.head_sections, laser);
                if &new != old {
                    let b = format!("{path}.openlaser-backup-{stamp}");
                    self.copy(&path, &b)?;
                    other_backups.push((path.clone(), b));
                    self.upload_config(&path, &new)?;
                }
            }
            let frame = beamistry_klipper::frame::FRAME_FILE;
            if files.contains_key(frame) {
                let b = format!("{frame}.openlaser-backup-{stamp}");
                self.copy(frame, &b)?;
                other_backups.push((frame.to_string(), b));
            }
            self.upload_config(frame, &sh_opts.frame_cfg)?;
            self.upload_config(sh::MODE_FILE, &sh::mode_file(laser))?;
        } else if add_include && !beamistry_klipper::has_include(&current.printer_cfg) {
            self.upload_config(
                "printer.cfg",
                &beamistry_klipper::add_include(&current.printer_cfg),
            )?;
            include_added = true;
        }
        self.tidy();
        Ok(Installed {
            printer_backup,
            openlaser_backup,
            include_added,
            other_backups,
        })
    }

    /// Every `.cfg` file in the config folder (backups left out).
    pub fn config_files(&self) -> Result<std::collections::BTreeMap<String, String>> {
        let v = self.get_json("/server/files/list?root=config")?;
        let mut out = std::collections::BTreeMap::new();
        for f in v["result"].as_array().into_iter().flatten() {
            let Some(path) = f["path"].as_str() else {
                continue;
            };
            if !path.ends_with(".cfg") || is_backup(path) {
                continue;
            }
            let text = self.get_text(&format!("/server/files/config/{}", encode_path(path)))?;
            out.insert(path.to_string(), text);
        }
        Ok(out)
    }

    /// Repairs config files an older version switched to laser mode in a
    /// way that made Klipper drop the SAVE_CONFIG block ("Option 'z_offset'
    /// in section 'probe' must be specified"). Backs up and rewrites only
    /// the files that need it; returns their names. Restarts Klipper if
    /// anything changed.
    pub fn repair(&self) -> Result<Vec<String>> {
        use beamistry_klipper::shared;
        let files = self.config_files()?;
        let stamp = timestamp();
        let mut fixed = Vec::new();
        for (path, old) in &files {
            let new = shared::repair(old);
            if &new != old {
                self.copy(path, &format!("{path}.openlaser-backup-{stamp}"))?;
                self.upload_config(path, &new)?;
                fixed.push(path.clone());
            }
        }
        if !fixed.is_empty() {
            self.restart_and_wait(Duration::from_secs(60))?;
            self.tidy();
        }
        Ok(fixed)
    }

    /// Takes over a printer Beamistry is already installed on: the answers
    /// from its `openlaser.cfg`, and the bed size from Klipper.
    pub fn adopt(&self) -> Result<(beamistry_klipper::recover::Recovered, Option<(f64, f64)>)> {
        let cfg = self
            .get_text(&format!(
                "/server/files/config/{}",
                openlaser_klipper_name()
            ))
            .map_err(|_| {
                DriverError::Other(
                    "Beamistry isn't installed on this printer (no openlaser.cfg).".into(),
                )
            })?;
        let files = self.config_files()?;
        let r = beamistry_klipper::recover::recover(&cfg, &files).ok_or_else(|| {
            DriverError::Other("openlaser.cfg doesn't look like Beamistry's own file.".into())
        })?;
        let bed = self
            .get_json("/printer/objects/query?toolhead=axis_minimum,axis_maximum")
            .ok()
            .and_then(|v| {
                let t = &v["result"]["status"]["toolhead"];
                let x =
                    t["axis_maximum"][0].as_f64()? - t["axis_minimum"][0].as_f64().unwrap_or(0.0);
                let y =
                    t["axis_maximum"][1].as_f64()? - t["axis_minimum"][1].as_f64().unwrap_or(0.0);
                Some((x, y))
            });
        Ok((r, bed))
    }

    /// Whether the printer is in laser mode (`None` if not set up for a
    /// swappable head).
    pub fn laser_mode(&self) -> Option<bool> {
        let t = self
            .get_text(&format!(
                "/server/files/config/{}",
                beamistry_klipper::shared::MODE_FILE
            ))
            .ok()?;
        Some(beamistry_klipper::shared::is_laser_mode(&t))
    }

    /// Switches a swappable head between printer mode and laser mode:
    /// turns the print head's sections off or on in every loaded config
    /// file, switches the mode file, restarts Klipper, and puts everything
    /// back if Klipper doesn't come up.
    pub fn switch_mode(&self, laser: bool, head_sections: &[String]) -> Result<ModeSwitch> {
        use beamistry_klipper::shared;
        let files = self.config_files()?;
        let stamp = timestamp();
        let mut backups: Vec<(String, String)> = Vec::new();
        let mut changed = Vec::new();
        for path in shared::loaded_files(&files) {
            if path == openlaser_klipper_name() || path == shared::MODE_FILE {
                continue;
            }
            let Some(old) = files.get(&path) else {
                continue;
            };
            let new = shared::switch_text(old, head_sections, laser);
            if &new != old {
                let backup = format!("{path}.openlaser-backup-{stamp}");
                self.copy(&path, &backup)?;
                backups.push((path.clone(), backup));
                self.upload_config(&path, &new)?;
                changed.push(path);
            }
        }
        let mode_backup = if files.contains_key(shared::MODE_FILE) {
            let b = format!("{}.openlaser-backup-{stamp}", shared::MODE_FILE);
            self.copy(shared::MODE_FILE, &b)?;
            Some(b)
        } else {
            None
        };
        self.upload_config(shared::MODE_FILE, &shared::mode_file(laser))?;
        let state = self.restart_and_wait(Duration::from_secs(60))?;
        // The switch's own copies only serve to undo it if Klipper doesn't
        // start: once it does, switching back is the undo, so they go.
        let drop_copies = || {
            for (_, b) in &backups {
                let _ = self.delete_file(b);
            }
            if let Some(b) = &mode_backup {
                let _ = self.delete_file(b);
            }
        };
        if state.ready {
            drop_copies();
            return Ok(ModeSwitch {
                laser,
                state,
                rolled_back: false,
                changed,
                note: None,
            });
        }
        // Back in printer mode with the laser head still on: the hotend
        // thermistor reads as missing. The config is right; the head isn't.
        let msg = state.message.to_lowercase();
        if !laser && (msg.contains("adc out of range") || msg.contains("thermistor")) {
            drop_copies();
            return Ok(ModeSwitch {
                laser,
                state,
                rolled_back: false,
                changed,
                note: Some(
                    "Printer mode is on, but Klipper can't read the hotend temperature. Put the print \
                     head back on, then press Restart firmware."
                        .into(),
                ),
            });
        }
        for (path, backup) in &backups {
            self.copy(backup, path)?;
        }
        match mode_backup {
            Some(b) => self.copy(&b, shared::MODE_FILE)?,
            None => self.upload_config(shared::MODE_FILE, &shared::mode_file(!laser))?,
        }
        let after = self.restart_and_wait(Duration::from_secs(60))?;
        Ok(ModeSwitch {
            laser: !laser,
            state: after,
            rolled_back: true,
            changed,
            note: Some(format!(
                "Klipper didn't start in {} mode ({}). The previous config was put back.",
                if laser { "laser" } else { "printer" },
                state.message
            )),
        })
    }

    /// Writes the laser's coordinates (`openlaser-frame.cfg`), makes sure
    /// `openlaser.cfg` includes it, and restarts Klipper. If Klipper doesn't
    /// come up, the previous files are put back.
    pub fn write_frame(&self, frame_cfg: &str) -> Result<FrameWrite> {
        use beamistry_klipper::frame::{with_frame_include, FRAME_FILE};
        let files = self.config_files()?;
        let main = openlaser_klipper_name();
        let Some(old_main) = files.get(main) else {
            return Err(DriverError::Other(
                "Beamistry isn't installed on this printer (no openlaser.cfg).".into(),
            ));
        };
        let stamp = timestamp();
        let mut backups = Vec::new();
        let new_main = with_frame_include(old_main);
        if &new_main != old_main {
            let b = format!("{main}.openlaser-backup-{stamp}");
            self.copy(main, &b)?;
            backups.push((main.to_string(), Some(b)));
            self.upload_config(main, &new_main)?;
        }
        if files.contains_key(FRAME_FILE) {
            let b = format!("{FRAME_FILE}.openlaser-backup-{stamp}");
            self.copy(FRAME_FILE, &b)?;
            backups.push((FRAME_FILE.to_string(), Some(b)));
        } else {
            backups.push((FRAME_FILE.to_string(), None));
        }
        self.upload_config(FRAME_FILE, frame_cfg)?;
        let state = self.restart_and_wait(Duration::from_secs(60))?;
        if state.ready {
            self.tidy();
            return Ok(FrameWrite {
                state,
                rolled_back: false,
            });
        }
        for (path, backup) in &backups {
            match backup {
                Some(b) => self.copy(b, path)?,
                // There was none: an empty one is the same as before.
                None => self.upload_config(path, "# Beamistry: not measured yet.\n")?,
            }
        }
        let after = self.restart_and_wait(Duration::from_secs(60))?;
        Ok(FrameWrite {
            state: KlipperState {
                message: format!(
                    "{} (then restored: Klipper is {})",
                    state.message, after.state
                ),
                ..state
            },
            rolled_back: true,
        })
    }

    /// Klipper's state right now.
    pub fn state(&self) -> Result<KlipperState> {
        let v = self.get_json("/printer/info")?;
        let r = &v["result"];
        Ok(KlipperState {
            ready: r["state"] == "ready",
            state: r["state"].as_str().unwrap_or("").to_string(),
            message: r["state_message"].as_str().unwrap_or("").trim().to_string(),
        })
    }

    /// Backups Beamistry made, newest first, grouped by when they were made.
    pub fn backup_sets(&self) -> Result<Vec<BackupSet>> {
        let v = self.get_json("/server/files/list?root=config")?;
        let mut sets: std::collections::BTreeMap<u64, Vec<(String, String)>> = Default::default();
        for f in v["result"].as_array().into_iter().flatten() {
            let Some(path) = f["path"].as_str() else {
                continue;
            };
            // name.openlaser-backup-STAMP (and the older name.backup-STAMP)
            let split = path
                .rsplit_once(".openlaser-backup-")
                .or_else(|| path.rsplit_once(".backup-"));
            let Some((orig, stamp)) = split else { continue };
            let Ok(stamp) = stamp.parse::<u64>() else {
                continue;
            };
            sets.entry(stamp)
                .or_default()
                .push((orig.to_string(), path.to_string()));
        }
        Ok(sets
            .into_iter()
            .rev()
            .map(|(stamp, mut files)| {
                files.sort();
                BackupSet { stamp, files }
            })
            .collect())
    }

    /// Puts every file of a backup set back and restarts Klipper.
    pub fn restore(&self, set: &BackupSet) -> Result<KlipperState> {
        for (orig, backup) in &set.files {
            self.copy(backup, orig)?;
        }
        self.restart_and_wait(Duration::from_secs(60))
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
        for (file, backup) in &installed.other_backups {
            self.copy(backup, file)?;
        }
        self.restart_and_wait(Duration::from_secs(40))
    }
}

fn openlaser_klipper_name() -> &'static str {
    beamistry_klipper::CONFIG_FILE
}

fn timestamp() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    #[test]
    fn pruning_keeps_newest_and_oldest() {
        let sets: Vec<BackupSet> = (0..6)
            .rev()
            .map(|stamp| BackupSet {
                stamp,
                files: vec![],
            })
            .collect();
        let gone: Vec<u64> = super::sets_to_prune(&sets, 2)
            .iter()
            .map(|s| s.stamp)
            .collect();
        assert_eq!(gone, vec![3, 2, 1]);
        assert!(super::sets_to_prune(&sets, 0).is_empty());
        assert!(super::sets_to_prune(&sets, 5).is_empty());
    }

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
        if path == "/server/files/list?root=config" {
            let list: Vec<Value> = f.files.keys().map(|k| json!({"path": k})).collect();
            return Some(json!({ "result": list }).to_string());
        }
        if let Some(name) = path.strip_prefix("/server/files/config/") {
            return f.files.get(&name.replace("%20", " ")).cloned();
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
            let folder = body
                .split("name=\"path\"\r\n\r\n")
                .nth(1)
                .and_then(|r| r.split("\r\n").next());
            let name = match folder {
                Some(d) => format!("{d}/{name}"),
                None => name,
            };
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
            .install(
                "[output_pin openlaser_laser]\npin: PA0\n",
                true,
                None,
                &current,
            )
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

    #[test]
    fn repair_fixes_broken_save_config_and_backs_up() {
        let fake = Arc::new(Mutex::new(Fake::default()));
        // What older versions wrote in laser mode: Klipper then misses the
        // saved probe offset ("z_offset must be specified").
        let broken = "[mcu]\nserial: x\n#OL# [probe]\n#OL# pin: PB7\n\n#*# <---------------------- SAVE_CONFIG ---------------------->\n#OL# #*# [probe]\n#OL# #*# z_offset = 1.2\n";
        fake.lock()
            .unwrap()
            .files
            .insert("printer.cfg".into(), broken.into());
        let url = serve(fake.clone());
        let setup = Setup::new(&url).unwrap();
        assert_eq!(setup.repair().unwrap(), vec!["printer.cfg"]);
        {
            let f = fake.lock().unwrap();
            let p = &f.files["printer.cfg"];
            assert!(
                p.contains("#*# #OL# [probe]\n#*# #OL# z_offset = 1.2"),
                "{p}"
            );
            assert!(beamistry_klipper::shared::autosave_ok(p));
            let backup = f
                .files
                .iter()
                .find(|(k, _)| k.starts_with("printer.cfg.openlaser-backup-"))
                .expect("backup");
            assert_eq!(backup.1, broken);
        }
        // Nothing left to fix the second time.
        assert!(setup.repair().unwrap().is_empty());
    }

    #[test]
    fn swappable_head_install_and_mode_switch() {
        let fake = Arc::new(Mutex::new(Fake::default()));
        let printer = "[include heads/*.cfg]\n[mcu]\nserial: x\n\n[extruder]\nheater_pin: PC8\n\n#*# <---------------------- SAVE_CONFIG ---------------------->\n#*# [extruder]\n#*# pid_kp = 20\n";
        let fan = "[heater_fan hotend]\npin: PC6\n";
        {
            let mut f = fake.lock().unwrap();
            f.files.insert("printer.cfg".into(), printer.into());
            f.files.insert("heads/fans.cfg".into(), fan.into());
            f.files.insert("old.cfg".into(), "[extruder]\n".into()); // not included
        }
        let url = serve(fake.clone());
        let setup = Setup::new(&url).unwrap();
        let current = setup.read().unwrap();
        let off = vec!["extruder".to_string(), "heater_fan hotend".to_string()];
        let printer_mode = SharedInstall {
            laser_now: false,
            frame_cfg: String::new(),
            head_sections: off.clone(),
        };
        setup
            .install(
                "[pwm_tool openlaser_laser]\npin: PA0\n",
                true,
                Some(&printer_mode),
                &current,
            )
            .unwrap();
        {
            let f = fake.lock().unwrap();
            let p = &f.files["printer.cfg"];
            let inc = p
                .find("[include openlaser-mode.cfg]")
                .expect("mode include");
            assert!(
                inc > p.find("[extruder]").unwrap() && inc < p.find("#*# <---").unwrap(),
                "{p}"
            );
            assert!(!p.contains("[include openlaser.cfg]"));
        }
        assert_eq!(setup.laser_mode(), Some(false));

        let sw = setup.switch_mode(true, &off).unwrap();
        assert!(sw.state.ready && !sw.rolled_back);
        assert_eq!(sw.changed, vec!["printer.cfg", "heads/fans.cfg"]);
        {
            let f = fake.lock().unwrap();
            assert!(f.files["printer.cfg"].contains("#OL# [extruder]\n#OL# heater_pin: PC8"));
            assert!(f.files["printer.cfg"].contains("#*# #OL# pid_kp = 20"));
            assert_eq!(
                f.files["heads/fans.cfg"],
                "#OL# [heater_fan hotend]\n#OL# pin: PC6\n"
            );
            assert_eq!(
                f.files["old.cfg"], "[extruder]\n",
                "files Klipper doesn't load are left alone"
            );
            assert!(f
                .files
                .keys()
                .any(|k| k.starts_with("printer.cfg.openlaser-backup-")));
        }
        assert_eq!(setup.laser_mode(), Some(true));

        let back = setup.switch_mode(false, &off).unwrap();
        assert!(back.state.ready);
        let f = fake.lock().unwrap();
        assert_eq!(f.files["heads/fans.cfg"], fan);
        assert!(f.files["printer.cfg"].contains("\n[extruder]\nheater_pin: PC8"));
    }

    #[test]
    fn install_straight_into_laser_mode_and_restore_backups() {
        let fake = Arc::new(Mutex::new(Fake::default()));
        let printer = "[mcu]\nserial: x\n\n[extruder]\nheater_pin: PC8\n";
        let fan = "[heater_fan hotend]\npin: PC6\n";
        {
            let mut f = fake.lock().unwrap();
            f.files.insert("printer.cfg".into(), printer.into());
            f.files.insert("fans.cfg".into(), fan.into());
            f.files.insert(
                "printer.cfg".into(),
                format!("[include fans.cfg]\n{printer}"),
            );
        }
        let url = serve(fake.clone());
        let setup = Setup::new(&url).unwrap();
        let current = setup.read().unwrap();
        let laser = SharedInstall {
            laser_now: true,
            frame_cfg: String::new(),
            head_sections: vec!["extruder".into(), "heater_fan hotend".into()],
        };
        let inst = setup
            .install("[pwm_tool openlaser_laser]\n", true, Some(&laser), &current)
            .unwrap();
        {
            let f = fake.lock().unwrap();
            assert!(f.files["printer.cfg"].contains("#OL# [extruder]"));
            assert!(
                f.files["printer.cfg"].contains("[mcu]\nserial: x"),
                "mcu untouched"
            );
            assert_eq!(
                f.files["fans.cfg"],
                "#OL# [heater_fan hotend]\n#OL# pin: PC6\n"
            );
        }
        assert_eq!(setup.laser_mode(), Some(true));
        assert_eq!(inst.other_backups.len(), 1);

        // The backup set restores everything as it was.
        let sets = setup.backup_sets().unwrap();
        assert_eq!(sets.len(), 1);
        assert_eq!(
            sets[0]
                .files
                .iter()
                .map(|(o, _)| o.as_str())
                .collect::<Vec<_>>(),
            vec!["fans.cfg", "printer.cfg"]
        );
        setup.restore(&sets[0]).unwrap();
        let f = fake.lock().unwrap();
        assert_eq!(f.files["fans.cfg"], fan);
        assert_eq!(
            f.files["printer.cfg"],
            format!("[include fans.cfg]\n{printer}")
        );
    }

    #[test]
    fn write_frame_adds_the_include_and_backs_up() {
        let fake = Arc::new(Mutex::new(Fake::default()));
        fake.lock()
            .unwrap()
            .files
            .insert("openlaser.cfg".into(), "[gcode_macro M5]\ngcode:\n".into());
        let url = serve(fake.clone());
        let setup = Setup::new(&url).unwrap();
        let w = setup
            .write_frame("[stepper_x]\nposition_min: -18\n")
            .unwrap();
        assert!(w.state.ready && !w.rolled_back);
        let f = fake.lock().unwrap();
        assert!(f.files["openlaser.cfg"].ends_with("[include openlaser-frame.cfg]\n"));
        assert_eq!(
            f.files["openlaser-frame.cfg"],
            "[stepper_x]\nposition_min: -18\n"
        );
        assert!(f
            .files
            .keys()
            .any(|k| k.starts_with("openlaser.cfg.openlaser-backup-")));
    }
}
