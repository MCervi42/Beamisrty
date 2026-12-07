// SPDX-License-Identifier: GPL-3.0-or-later
//! Materials: the user's own, with their own settings for cutting,
//! scoring and engraving. OpenLaser ships none: every laser, lens and batch
//! of material differs, so settings come from the user's own tests.

use serde::{Deserialize, Serialize};

use crate::{CutSettings, LayerMode};

/// What a layer is meant to do to the material.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Operation {
    /// Cut all the way through.
    Cut,
    /// Mark a line on the surface.
    Score,
    /// Fill an area.
    Engrave,
}

impl Operation {
    pub const ALL: [Operation; 3] = [Operation::Cut, Operation::Score, Operation::Engrave];

    pub fn label(self) -> &'static str {
        match self {
            Operation::Cut => "Cut",
            Operation::Score => "Score",
            Operation::Engrave => "Engrave",
        }
    }

    pub fn mode(self) -> LayerMode {
        match self {
            Operation::Engrave => LayerMode::Fill,
            _ => LayerMode::Line,
        }
    }
}

/// Settings for one operation of a material.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct OpSettings {
    /// This material can be used for this operation.
    pub enabled: bool,
    pub power_pct: f64,
    pub speed_mm_min: f64,
    pub passes: u32,
    /// Line interval for fills, mm.
    pub interval_mm: f64,
}

impl Default for OpSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            power_pct: 50.0,
            speed_mm_min: 1000.0,
            passes: 1,
            interval_mm: 0.1,
        }
    }
}

impl OpSettings {
    pub fn cut_settings(&self) -> CutSettings {
        CutSettings {
            speed_mm_min: self.speed_mm_min,
            power_pct: self.power_pct,
            passes: self.passes,
            interval_mm: self.interval_mm,
        }
        .sanitized()
    }

    pub fn from_cut(c: &CutSettings) -> Self {
        Self {
            enabled: true,
            power_pct: c.power_pct,
            speed_mm_min: c.speed_mm_min,
            passes: c.passes,
            interval_mm: c.interval_mm,
        }
    }
}

/// A material the user made, with their own settings: there are no
/// built-in presets, because every laser, lens and batch differs.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct UserMaterial {
    /// Unique and stable, so projects can refer to it.
    pub id: String,
    pub name: String,
    /// Usual thickness, mm (can be changed per job).
    pub thickness_mm: f64,
    pub notes: String,
    pub cut: OpSettings,
    pub score: OpSettings,
    pub engrave: OpSettings,
}

impl Default for UserMaterial {
    fn default() -> Self {
        Self {
            id: new_id(),
            name: String::new(),
            thickness_mm: 3.0,
            notes: String::new(),
            cut: OpSettings {
                enabled: true,
                power_pct: 100.0,
                speed_mm_min: 300.0,
                passes: 2,
                interval_mm: 0.1,
            },
            score: OpSettings {
                enabled: true,
                power_pct: 40.0,
                speed_mm_min: 1500.0,
                passes: 1,
                interval_mm: 0.1,
            },
            engrave: OpSettings {
                enabled: true,
                power_pct: 40.0,
                speed_mm_min: 3000.0,
                passes: 1,
                interval_mm: 0.1,
            },
        }
    }
}

impl UserMaterial {
    pub fn op(&self, op: Operation) -> &OpSettings {
        match op {
            Operation::Cut => &self.cut,
            Operation::Score => &self.score,
            Operation::Engrave => &self.engrave,
        }
    }

    pub fn op_mut(&mut self, op: Operation) -> &mut OpSettings {
        match op {
            Operation::Cut => &mut self.cut,
            Operation::Score => &mut self.score,
            Operation::Engrave => &mut self.engrave,
        }
    }

    /// Layer settings for `op`, if the material has that operation.
    pub fn settings(&self, op: Operation) -> Option<CutSettings> {
        let o = self.op(op);
        o.enabled.then(|| o.cut_settings())
    }
}

/// A new unique id.
pub fn new_id() -> String {
    use std::sync::atomic::{AtomicU64, Ordering};
    static N: AtomicU64 = AtomicU64::new(0);
    let t = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos() as u64);
    format!("m{:x}{:x}", t, N.fetch_add(1, Ordering::Relaxed))
}

/// What a materials file looks like (for sharing and backups).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MaterialFile {
    pub format: String,
    pub version: u32,
    pub materials: Vec<UserMaterial>,
}

const FORMAT: &str = "openlaser-materials";

/// Materials as a file to save or share.
pub fn export(materials: &[UserMaterial]) -> String {
    serde_json::to_string_pretty(&MaterialFile {
        format: FORMAT.into(),
        version: 1,
        materials: materials.to_vec(),
    })
    .expect("materials serialize")
}

/// Reads a materials file. Materials whose id is already in `existing` get a
/// new id, so importing never overwrites.
pub fn import(text: &str, existing: &[UserMaterial]) -> Result<Vec<UserMaterial>, String> {
    let f: MaterialFile =
        serde_json::from_str(text).map_err(|e| format!("not an OpenLaser materials file ({e})"))?;
    if f.format != FORMAT {
        return Err("not an OpenLaser materials file".into());
    }
    Ok(f.materials
        .into_iter()
        .map(|mut m| {
            if m.id.is_empty() || existing.iter().any(|e| e.id == m.id) {
                m.id = new_id();
            }
            m
        })
        .collect())
}

/// The material chosen for a project.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MaterialChoice {
    /// Library id, or empty for a custom material.
    pub id: String,
    pub name: String,
    pub thickness_mm: f64,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disabled_operations_have_no_settings() {
        let mut m = UserMaterial {
            name: "Birch ply".into(),
            ..Default::default()
        };
        assert!(m.settings(Operation::Cut).is_some());
        m.cut.enabled = false;
        assert!(m.settings(Operation::Cut).is_none());
        m.engrave.speed_mm_min = 2500.0;
        assert_eq!(m.settings(Operation::Engrave).unwrap().speed_mm_min, 2500.0);
    }

    #[test]
    fn export_import_round_trip_without_overwriting() {
        let a = UserMaterial {
            name: "Slate".into(),
            ..Default::default()
        };
        let text = export(std::slice::from_ref(&a));
        let fresh = import(&text, &[]).unwrap();
        assert_eq!(fresh, vec![a.clone()]);
        let again = import(&text, std::slice::from_ref(&a)).unwrap();
        assert_ne!(again[0].id, a.id, "a second import gets its own id");
        assert_eq!(again[0].name, "Slate");
        assert!(import("{}", &[]).is_err());
        assert!(new_id() != new_id());
    }
}
