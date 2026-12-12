// SPDX-License-Identifier: AGPL-3.0-or-later
//! Materials: the user's own, with their own settings for cutting,
//! scoring and engraving. Beamistry ships none: every laser, lens and batch
//! of material differs, so settings come from the user's own tests.

use serde::{Deserialize, Serialize};

use crate::{AirMode, CutSettings, Layer, LayerMode, OutputLevel};

/// The three built-in operations. Materials can have any number of their
/// own besides (polishing, photo engraving, marking…); these are the ones
/// the app reaches for by itself (cutting outlines, scoring labels,
/// engraving fills).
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

    /// The id of the material operation that plays this part.
    pub fn id(self) -> &'static str {
        match self {
            Operation::Cut => "cut",
            Operation::Score => "score",
            Operation::Engrave => "engrave",
        }
    }

    pub fn mode(self) -> LayerMode {
        match self {
            Operation::Engrave => LayerMode::Fill,
            _ => LayerMode::Line,
        }
    }
}

/// Settings for one operation (old format, read when loading older files).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct OpSettings {
    pub enabled: bool,
    pub power_pct: f64,
    pub speed_mm_min: f64,
    pub passes: u32,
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

/// One way of working a material: a name the user chooses ("Cut",
/// "Polish", "Photo") and everything the laser and machine do for it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MaterialOp {
    /// Stable id: "cut", "score" and "engrave" for the built-in parts,
    /// generated for the user's own.
    pub id: String,
    pub name: String,
    /// Outlines (Line) or areas (Fill).
    pub mode: LayerMode,
    /// Untick when this material can't be worked this way.
    pub enabled: bool,
    pub power_pct: f64,
    pub speed_mm_min: f64,
    pub passes: u32,
    /// Distance between fill lines, mm (Fill).
    pub interval_mm: f64,
    /// Focus offset, mm: + lifts the laser out of focus (softer, wider).
    pub z_offset_mm: f64,
    pub air: AirMode,
    /// Fans, lights and other devices, at a level while this runs.
    pub outputs: Vec<OutputLevel>,
    /// Beam width for kerf compensation, mm (Line).
    pub kerf_mm: f64,
    /// Fill direction, crosshatch, overscan… (Fill).
    pub fill: crate::FillSettings,
    /// Inside first, tabs, lead-in, overcut, line width… (Line). Its kerf
    /// and air are the fields above.
    pub cut: crate::CutOptions,
    /// Pictures: dithering, contrast… (Fill).
    pub image: crate::ImageSettings,
    pub notes: String,
    /// Passes after this one with other settings (clean-up, outline…).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub follow_ups: Vec<crate::FollowUp>,
}

impl Default for MaterialOp {
    fn default() -> Self {
        Self {
            id: new_id(),
            name: String::new(),
            mode: LayerMode::Line,
            enabled: true,
            power_pct: 50.0,
            speed_mm_min: 1000.0,
            passes: 1,
            interval_mm: 0.1,
            z_offset_mm: 0.0,
            air: AirMode::Machine,
            outputs: Vec::new(),
            kerf_mm: 0.0,
            fill: crate::FillSettings::default(),
            cut: crate::CutOptions::default(),
            image: crate::ImageSettings::default(),
            notes: String::new(),
            follow_ups: Vec::new(),
        }
    }
}

impl MaterialOp {
    fn builtin(op: Operation, power: f64, speed: f64, passes: u32) -> Self {
        Self {
            id: op.id().into(),
            name: op.label().into(),
            mode: op.mode(),
            power_pct: power,
            speed_mm_min: speed,
            passes,
            ..Default::default()
        }
    }

    fn from_legacy(op: Operation, o: &OpSettings) -> Self {
        Self {
            enabled: o.enabled,
            interval_mm: o.interval_mm,
            ..Self::builtin(op, o.power_pct, o.speed_mm_min, o.passes)
        }
    }

    /// Names of [`MaterialOp::presets`], in the same order.
    pub const PRESET_NAMES: [&'static str; 6] = [
        "Polish",
        "Photo engrave",
        "Deep engrave",
        "Mark (no cut)",
        "Fast cut",
        "Custom",
    ];

    /// Ready-made starting points for new operations.
    pub fn presets() -> Vec<MaterialOp> {
        let p = |name: &str, mode, power, speed, passes, z, interval| MaterialOp {
            name: name.into(),
            mode,
            power_pct: power,
            speed_mm_min: speed,
            passes,
            z_offset_mm: z,
            interval_mm: interval,
            ..Default::default()
        };
        vec![
            p("Polish", LayerMode::Fill, 12.0, 6000.0, 1, 3.0, 0.2),
            p("Photo engrave", LayerMode::Fill, 35.0, 4000.0, 1, 0.0, 0.08),
            p("Deep engrave", LayerMode::Fill, 70.0, 1500.0, 3, 0.0, 0.1),
            p("Mark (no cut)", LayerMode::Line, 20.0, 2500.0, 1, 0.0, 0.1),
            p("Fast cut", LayerMode::Line, 100.0, 600.0, 1, 0.0, 0.1),
            p("Custom", LayerMode::Line, 50.0, 1000.0, 1, 0.0, 0.1),
        ]
    }

    pub fn cut_settings(&self) -> CutSettings {
        CutSettings {
            speed_mm_min: self.speed_mm_min,
            power_pct: self.power_pct,
            passes: self.passes,
            interval_mm: self.interval_mm,
        }
        .sanitized()
    }

    /// Gives a layer this operation's settings.
    pub fn apply_to(&self, layer: &mut Layer) {
        layer.settings = self.cut_settings();
        layer.mode = self.mode;
        layer.cut = crate::CutOptions {
            kerf_mm: if self.mode == LayerMode::Line {
                self.kerf_mm
            } else {
                layer.cut.kerf_mm
            },
            air: self.air,
            ..self.cut
        };
        layer.fill = self.fill;
        layer.image = self.image;
        layer.z_offset_mm = self.z_offset_mm;
        layer.outputs = self.outputs.clone();
        layer.follow_ups = self.follow_ups.clone();
        layer.op_id = Some(self.id.clone());
    }

    /// Takes a layer's settings (keeps id, name and notes).
    pub fn take_from(&mut self, layer: &Layer) {
        let s = &layer.settings;
        self.power_pct = s.power_pct;
        self.speed_mm_min = s.speed_mm_min;
        self.passes = s.passes;
        self.interval_mm = s.interval_mm;
        self.mode = layer.mode;
        self.air = layer.cut.air;
        if layer.mode == LayerMode::Line {
            self.kerf_mm = layer.cut.kerf_mm;
        }
        self.cut = layer.cut;
        self.fill = layer.fill;
        self.image = layer.image;
        self.z_offset_mm = layer.z_offset_mm;
        self.outputs = layer.outputs.clone();
        self.follow_ups = layer.follow_ups.clone();
    }

    /// One-line summary: "40 % · 3000 mm/min · ×2 · Z +3".
    pub fn summary(&self) -> String {
        let mut s = format!("{:.0} % · {:.0} mm/min", self.power_pct, self.speed_mm_min);
        if self.passes > 1 {
            s.push_str(&format!(" · ×{}", self.passes));
        }
        if self.z_offset_mm.abs() > 1e-9 {
            s.push_str(&format!(" · Z {:+}", self.z_offset_mm));
        }
        let more = self.follow_ups.iter().filter(|f| f.enabled).count();
        if more > 0 {
            s.push_str(&format!(" · +{more}"));
        }
        s
    }
}

/// A material the user made, with their own settings: there are no
/// built-in presets, because every laser, lens and batch differs.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(from = "RawMaterial")]
pub struct UserMaterial {
    /// Unique and stable, so projects can refer to it.
    pub id: String,
    pub name: String,
    /// Usual thickness, mm (can be changed per job).
    pub thickness_mm: f64,
    pub notes: String,
    /// What can be done with it, in the order shown.
    pub ops: Vec<MaterialOp>,
}

/// Reads both the current format and the older one with fixed
/// cut / score / engrave settings.
#[derive(Deserialize)]
#[serde(default)]
struct RawMaterial {
    id: String,
    name: String,
    thickness_mm: f64,
    notes: String,
    ops: Option<Vec<MaterialOp>>,
    cut: Option<OpSettings>,
    score: Option<OpSettings>,
    engrave: Option<OpSettings>,
}

impl Default for RawMaterial {
    fn default() -> Self {
        Self {
            id: String::new(),
            name: String::new(),
            thickness_mm: 3.0,
            notes: String::new(),
            ops: None,
            cut: None,
            score: None,
            engrave: None,
        }
    }
}

impl From<RawMaterial> for UserMaterial {
    fn from(r: RawMaterial) -> Self {
        let ops = match r.ops {
            Some(ops) => ops,
            None if r.cut.is_some() || r.score.is_some() || r.engrave.is_some() => [
                (Operation::Cut, r.cut),
                (Operation::Score, r.score),
                (Operation::Engrave, r.engrave),
            ]
            .into_iter()
            .map(|(op, o)| MaterialOp::from_legacy(op, &o.unwrap_or_default()))
            .collect(),
            None => UserMaterial::default().ops,
        };
        Self {
            id: if r.id.is_empty() { new_id() } else { r.id },
            name: r.name,
            thickness_mm: r.thickness_mm,
            notes: r.notes,
            ops,
        }
    }
}

impl Default for UserMaterial {
    fn default() -> Self {
        Self {
            id: new_id(),
            name: String::new(),
            thickness_mm: 3.0,
            notes: String::new(),
            ops: vec![
                MaterialOp::builtin(Operation::Cut, 100.0, 300.0, 2),
                MaterialOp::builtin(Operation::Score, 40.0, 1500.0, 1),
                MaterialOp::builtin(Operation::Engrave, 40.0, 3000.0, 1),
            ],
        }
    }
}

impl UserMaterial {
    pub fn op_by_id(&self, id: &str) -> Option<&MaterialOp> {
        self.ops.iter().find(|o| o.id == id)
    }

    pub fn op_by_id_mut(&mut self, id: &str) -> Option<&mut MaterialOp> {
        self.ops.iter_mut().find(|o| o.id == id)
    }

    /// The operation playing a built-in part, if it's usable. When the
    /// built-in one was deleted, the first usable one of the same kind
    /// (outline or fill) stands in.
    pub fn op(&self, op: Operation) -> Option<&MaterialOp> {
        match self.op_by_id(op.id()) {
            Some(o) => Some(o).filter(|o| o.enabled),
            None => self.ops_for(op.mode()).next(),
        }
    }

    /// Layer settings for a built-in part, if the material has it.
    pub fn settings(&self, op: Operation) -> Option<CutSettings> {
        self.op(op).map(|o| o.cut_settings())
    }

    /// The usable operations for a layer of this mode, best first.
    pub fn ops_for(&self, mode: LayerMode) -> impl Iterator<Item = &MaterialOp> {
        self.ops.iter().filter(move |o| o.enabled && o.mode == mode)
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

const FORMAT: &str = "beamistry-materials";
/// The format name before the rename.
const LEGACY_FORMAT: &str = "openlaser-materials";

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
        serde_json::from_str(text).map_err(|e| format!("not a Beamistry materials file ({e})"))?;
    if f.format != FORMAT && f.format != LEGACY_FORMAT {
        return Err("not a Beamistry materials file".into());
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
        m.op_by_id_mut("cut").unwrap().enabled = false;
        assert!(m.settings(Operation::Cut).is_none());
        m.op_by_id_mut("engrave").unwrap().speed_mm_min = 2500.0;
        assert_eq!(m.settings(Operation::Engrave).unwrap().speed_mm_min, 2500.0);
    }

    #[test]
    fn export_import_round_trip_without_overwriting() {
        let mut a = UserMaterial {
            name: "Slate".into(),
            ..Default::default()
        };
        a.ops.push(MaterialOp {
            name: "Polish".into(),
            z_offset_mm: 3.0,
            ..MaterialOp::presets()[0].clone()
        });
        let text = export(std::slice::from_ref(&a));
        let fresh = import(&text, &[]).unwrap();
        assert_eq!(fresh, vec![a.clone()]);
        let again = import(&text, std::slice::from_ref(&a)).unwrap();
        assert_ne!(again[0].id, a.id, "a second import gets its own id");
        assert_eq!(again[0].name, "Slate");
        assert!(import("{}", &[]).is_err());
        assert!(new_id() != new_id());
    }

    #[test]
    fn old_files_become_three_operations() {
        let old = r#"{"id":"m1","name":"Ply","thickness_mm":3.0,"notes":"",
            "cut":{"enabled":true,"power_pct":90.0,"speed_mm_min":350.0,"passes":2,"interval_mm":0.1},
            "score":{"enabled":false,"power_pct":30.0,"speed_mm_min":1500.0,"passes":1,"interval_mm":0.1},
            "engrave":{"enabled":true,"power_pct":35.0,"speed_mm_min":3000.0,"passes":1,"interval_mm":0.08}}"#;
        let m: UserMaterial = serde_json::from_str(old).unwrap();
        assert_eq!(m.ops.len(), 3);
        assert_eq!(m.settings(Operation::Cut).unwrap().power_pct, 90.0);
        assert!(m.settings(Operation::Score).is_none());
        assert_eq!(m.op(Operation::Engrave).unwrap().mode, LayerMode::Fill);
        assert_eq!(m.op(Operation::Engrave).unwrap().interval_mm, 0.08);
        // And it saves in the new format.
        let back: UserMaterial = serde_json::from_str(&serde_json::to_string(&m).unwrap()).unwrap();
        assert_eq!(back, m);
    }

    #[test]
    fn operations_carry_everything_to_layers() {
        let mut op = MaterialOp::presets()[0].clone();
        op.outputs.push(OutputLevel {
            device: "Cooling fan".into(),
            level_pct: 60.0,
        });
        op.air = AirMode::Off;
        let mut layer = Layer::new([0, 0, 0]);
        op.apply_to(&mut layer);
        assert_eq!(layer.mode, LayerMode::Fill);
        assert_eq!(layer.z_offset_mm, 3.0);
        assert_eq!(layer.outputs[0].level_pct, 60.0);
        assert_eq!(layer.op_id.as_deref(), Some(op.id.as_str()));
        let mut back = MaterialOp::default();
        back.take_from(&layer);
        assert_eq!(back.outputs, op.outputs);
        assert_eq!(back.air, AirMode::Off);
    }
}

#[cfg(test)]
mod delete_tests {
    use super::*;

    #[test]
    fn built_in_ops_can_be_deleted() {
        let mut m = UserMaterial::default();
        m.ops.retain(|o| o.id != "cut");
        let mut own = MaterialOp {
            name: "Slow cut".into(),
            ..Default::default()
        };
        own.speed_mm_min = 200.0;
        m.ops.push(own);
        // Score is the first outline left, so it plays the cut's part.
        assert_eq!(m.op(Operation::Cut).unwrap().id, "score");
        m.ops.retain(|o| o.id == "engrave");
        assert!(m.op(Operation::Cut).is_none());
        // Saved and loaded, an emptied material stays empty.
        m.ops.clear();
        let back: UserMaterial = serde_json::from_str(&serde_json::to_string(&m).unwrap()).unwrap();
        assert!(back.ops.is_empty());
    }
}
