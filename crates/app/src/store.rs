// SPDX-License-Identifier: AGPL-3.0-or-later
//! Where the settings live: `settings.json` next to eframe's own state.
//!
//! Written within a second of any change (not only every 30 s and on quit
//! like eframe's state), so machines, materials and history survive a
//! crash, a forced quit, or an update that starts the new version while
//! this one is still closing. The write is atomic (a temporary file, then a
//! rename), and the file as it was when Beamistry started is kept as
//! `settings.json.bak`.
//!
//! Reading is forgiving: a value this version can't read (say, written by a
//! newer one) loses only that value or that one list entry, never every
//! material and machine. An unreadable file is copied aside before
//! anything is written over it.
//!
//! When another copy of Beamistry changes the file, this one takes those
//! changes over rather than writing its own older state back.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use serde_json::{Map, Value};

use crate::app::Settings;

pub const FILE: &str = "settings.json";

pub struct Store {
    path: PathBuf,
    /// What's on disk as far as this copy knows: what it read or wrote.
    last_text: String,
    last_mtime: Option<SystemTime>,
    last_check: Instant,
    /// The start-of-session backup is made before the first write.
    backed_up: bool,
}

/// What loading found, besides the settings.
#[derive(Debug, Default, PartialEq)]
pub struct LoadNote {
    /// Values that couldn't be read and were left at their defaults.
    pub dropped: Vec<String>,
    /// Where the unreadable original was copied.
    pub saved_aside: Option<PathBuf>,
}

impl Store {
    /// The settings file in Beamistry's data folder.
    pub fn default_path() -> Option<PathBuf> {
        eframe::storage_dir("Beamistry").map(|d| d.join(FILE))
    }

    /// Opens the store at `path`. Returns the settings found there, or
    /// `None` if there's no file yet (then the caller migrates eframe's).
    pub fn open(path: PathBuf) -> (Self, Option<Settings>, LoadNote) {
        let mut store = Self {
            path,
            last_text: String::new(),
            last_mtime: None,
            last_check: Instant::now(),
            backed_up: false,
        };
        let mut note = LoadNote::default();
        let settings = match std::fs::read_to_string(&store.path) {
            Ok(text) => {
                store.last_mtime = mtime(&store.path);
                let (s, dropped) = parse(&text);
                if !dropped.is_empty() {
                    note.saved_aside = save_aside(&store.path);
                    note.dropped = dropped;
                } else {
                    store.last_text = text;
                }
                Some(s)
            }
            Err(_) => None,
        };
        (store, settings, note)
    }

    /// Call often: at most once a second, picks up another copy's changes
    /// or writes this one's.
    pub fn tick(&mut self, settings: &mut Settings) {
        if self.last_check.elapsed() < Duration::from_secs(1) {
            return;
        }
        self.sync(settings);
    }

    /// Writes now if anything changed (before quitting or relaunching).
    pub fn sync(&mut self, settings: &mut Settings) {
        self.last_check = Instant::now();
        // Another copy wrote the file: take its version.
        let disk_mtime = mtime(&self.path);
        if disk_mtime.is_some() && disk_mtime != self.last_mtime {
            if let Ok(text) = std::fs::read_to_string(&self.path) {
                self.last_mtime = disk_mtime;
                if text != self.last_text {
                    let (s, dropped) = parse(&text);
                    if dropped.is_empty() {
                        *settings = s;
                        self.last_text = text;
                        return;
                    }
                }
            }
        }
        let Ok(text) = serde_json::to_string_pretty(&*settings) else {
            return;
        };
        if text == self.last_text {
            return;
        }
        if let Err(e) = self.write(&text) {
            log::warn!("could not save settings to {}: {e}", self.path.display());
            return;
        }
        self.last_text = text;
        self.last_mtime = mtime(&self.path);
    }

    fn write(&mut self, text: &str) -> std::io::Result<()> {
        if let Some(dir) = self.path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        if !self.backed_up {
            if self.path.exists() {
                std::fs::copy(&self.path, self.path.with_extension("json.bak"))?;
            }
            self.backed_up = true;
        }
        let tmp = self.path.with_extension("json.tmp");
        std::fs::write(&tmp, text)?;
        std::fs::rename(&tmp, &self.path)
    }
}

/// The app's name before it became Beamistry: its data folder.
pub const OLD_APP_ID: &str = "OpenLaser";

/// Copies the data folder from before the rename (settings, window state,
/// templates) the first time Beamistry starts. The old folder is left as it
/// was, so going back to an older version still finds everything.
pub fn migrate_old_folder() -> Option<PathBuf> {
    let new = eframe::storage_dir("Beamistry")?;
    let old = eframe::storage_dir(OLD_APP_ID)?;
    migrate_folder(&old, &new).then_some(new)
}

fn migrate_folder(old: &Path, new: &Path) -> bool {
    let has_data = |d: &Path| d.join(FILE).exists() || d.join("app.ron").exists();
    if has_data(new) || !has_data(old) {
        return false;
    }
    copy_dir(old, new).is_ok()
}

fn copy_dir(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_dir(&entry.path(), &target)?;
        } else {
            std::fs::copy(entry.path(), target)?;
        }
    }
    Ok(())
}

fn mtime(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()
}

/// Copies an unreadable settings file aside, so nothing is lost.
fn save_aside(path: &Path) -> Option<PathBuf> {
    let stamp = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let aside = path.with_file_name(format!("settings-unreadable-{stamp}.json"));
    std::fs::copy(path, &aside).ok().map(|_| aside)
}

/// Reads the settings, keeping everything that can be read. Returns what
/// had to be dropped (empty when all of it was fine).
pub fn parse(text: &str) -> (Settings, Vec<String>) {
    let (mut s, dropped) = parse_raw(text);
    // Outputs this version can't drive (GRBL coolant) go.
    for p in &mut s.profiles {
        p.devices
            .retain(|d| d.control != beamistry_core::DeviceControl::Unsupported);
    }
    (s, dropped)
}

fn parse_raw(text: &str) -> (Settings, Vec<String>) {
    if let Ok(s) = serde_json::from_str::<Settings>(text) {
        return (s, Vec::new());
    }
    let Ok(Value::Object(found)) = serde_json::from_str::<Value>(text) else {
        return (Settings::default(), vec!["the whole file".into()]);
    };
    let Ok(Value::Object(mut good)) = serde_json::to_value(Settings::default()) else {
        return (Settings::default(), vec!["the whole file".into()]);
    };
    let mut dropped = Vec::new();
    let reads = |m: &Map<String, Value>| {
        serde_json::from_value::<Settings>(Value::Object(m.clone())).is_ok()
    };
    for (key, value) in found {
        let before = good.insert(key.clone(), value.clone());
        if reads(&good) {
            continue;
        }
        // A list: keep the entries that can be read.
        if let Value::Array(items) = value {
            let mut kept = Vec::new();
            for (i, item) in items.into_iter().enumerate() {
                kept.push(item);
                good.insert(key.clone(), Value::Array(kept.clone()));
                if !reads(&good) {
                    kept.pop();
                    dropped.push(format!("{key}[{i}]"));
                }
            }
            good.insert(key.clone(), Value::Array(kept));
            continue;
        }
        match before {
            Some(v) => good.insert(key.clone(), v),
            None => good.remove(&key),
        };
        dropped.push(key);
    }
    let settings = serde_json::from_value(Value::Object(good)).unwrap_or_default();
    (settings, dropped)
}

#[cfg(test)]
mod tests {
    use super::*;
    use beamistry_core::materials::UserMaterial;

    fn material(name: &str) -> UserMaterial {
        UserMaterial {
            id: beamistry_core::materials::new_id(),
            name: name.into(),
            thickness_mm: 3.0,
            notes: String::new(),
            ops: Vec::new(),
        }
    }

    fn sample() -> Settings {
        Settings {
            materials: vec![material("Birch 3 mm"), material("Card")],
            profiles: vec![beamistry_core::MachineProfile {
                klipper: Some(Default::default()),
                ..Default::default()
            }],
            history: vec![Default::default()],
            jog_step_mm: 5.0,
            ..Default::default()
        }
    }

    fn temp() -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "beamistry-store-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir.join(FILE)
    }

    #[test]
    fn old_data_folder_is_copied_once() {
        let base = temp().parent().unwrap().to_path_buf();
        let (old, new) = (base.join("OpenLaser"), base.join("Beamistry"));
        std::fs::create_dir_all(old.join("templates")).unwrap();
        std::fs::write(old.join(FILE), "{}").unwrap();
        std::fs::write(old.join("templates/a.olp"), "x").unwrap();
        assert!(migrate_folder(&old, &new));
        assert!(new.join(FILE).exists() && new.join("templates/a.olp").exists());
        assert!(old.join(FILE).exists(), "the old folder is kept");
        std::fs::write(new.join(FILE), "{\"jog_step_mm\": 3.0}").unwrap();
        assert!(
            !migrate_folder(&old, &new),
            "never over Beamistry's own data"
        );
        assert!(std::fs::read_to_string(new.join(FILE))
            .unwrap()
            .contains("3.0"));
    }

    #[test]
    fn round_trip_and_backup() {
        let path = temp();
        let (mut store, found, _) = Store::open(path.clone());
        assert!(found.is_none());
        let mut s = sample();
        store.sync(&mut s);
        let (_, back, note) = Store::open(path.clone());
        let back = back.unwrap();
        assert_eq!(note, LoadNote::default());
        assert_eq!(back.materials, s.materials);
        assert_eq!(back.jog_step_mm, 5.0);
        // The next session backs the file up before its first change.
        let (mut store, _, _) = Store::open(path.clone());
        s.materials.pop();
        store.sync(&mut s);
        let bak = std::fs::read_to_string(path.with_extension("json.bak")).unwrap();
        assert!(bak.contains("Card"));
        assert!(!std::fs::read_to_string(&path).unwrap().contains("\"Card\""));
    }

    /// Everything the app keeps (machines with Klipper, devices, macros,
    /// materials) goes through JSON unchanged.
    #[test]
    fn full_settings_survive_json() {
        let mut app = crate::app::App::with_parts(
            Settings::default(),
            beamistry_drivers::MachineHandle::spawn(|| {}),
        );
        crate::screenshot_tests::machines(&mut app);
        crate::screenshot_tests::sample(&mut app);
        app.settings.materials.push(material("Felt"));
        let text = serde_json::to_string_pretty(&app.settings).unwrap();
        let (back, dropped) = parse(&text);
        assert!(dropped.is_empty(), "{dropped:?}");
        assert_eq!(serde_json::to_string_pretty(&back).unwrap(), text);
        assert!(!back.profiles.is_empty() && !back.materials.is_empty());
    }

    #[test]
    fn one_bad_value_keeps_the_rest() {
        let s = sample();
        let mut v = serde_json::to_value(&s).unwrap();
        // A newer version's material that this one can't read, and a
        // field with the wrong type.
        v["materials"][1]["thickness_mm"] = Value::String("thick".into());
        v["jog_step_mm"] = Value::String("x".into());
        let (back, dropped) = parse(&v.to_string());
        assert_eq!(back.materials.len(), 1);
        assert_eq!(back.materials[0].name, "Birch 3 mm");
        assert_eq!(back.profiles.len(), 1);
        assert_eq!(back.jog_step_mm, Settings::default().jog_step_mm);
        assert_eq!(dropped, vec!["jog_step_mm", "materials[1]"]);
        // Unknown fields from a newer version are simply ignored.
        v["materials"][1]["thickness_mm"] = 2.0.into();
        v["jog_step_mm"] = 1.0.into();
        v["something_new"] = 1.into();
        assert!(parse(&v.to_string()).1.is_empty());
    }

    #[test]
    fn unreadable_file_is_copied_aside() {
        let path = temp();
        std::fs::write(&path, "{ not json").unwrap();
        let (mut store, s, note) = Store::open(path.clone());
        assert!(s.is_some());
        let aside = note.saved_aside.expect("copied aside");
        assert_eq!(std::fs::read_to_string(aside).unwrap(), "{ not json");
        let mut s = sample();
        store.sync(&mut s);
        assert!(std::fs::read_to_string(&path).unwrap().contains("Birch"));
    }

    #[test]
    fn another_copys_changes_are_taken_over() {
        let path = temp();
        let (mut a, _, _) = Store::open(path.clone());
        let mut sa = sample();
        a.sync(&mut sa);
        let (mut b, sb, _) = Store::open(path.clone());
        let mut sb = sb.unwrap();
        // The other copy (say, the updated version) adds a material.
        std::thread::sleep(Duration::from_millis(20));
        sb.materials.push(material("Felt"));
        b.sync(&mut sb);
        // Make sure the timestamps differ on coarse file systems.
        let later = SystemTime::now() + Duration::from_secs(2);
        let f = std::fs::File::options().write(true).open(&path).unwrap();
        f.set_modified(later).unwrap();
        a.sync(&mut sa);
        assert_eq!(sa.materials.len(), 3, "took the other copy's version");
        assert!(std::fs::read_to_string(&path).unwrap().contains("Felt"));
    }
}
