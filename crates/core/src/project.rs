// SPDX-License-Identifier: AGPL-3.0-or-later
//! Project files (`.beamistry`; `.openlaser` from before the rename): everything needed to pick a job up again,
//! on this computer or another: the design (shapes, text, images, layers,
//! guides), the material with its settings, the machine it was made for,
//! where the job goes on the bed, the view and the user's notes.
//!
//! Older projects (`.olp`, just the design) still open.

use serde::{Deserialize, Serialize};

use crate::machine::MachineProfile;
use crate::materials::UserMaterial;
use crate::placement::Placement;
use crate::Document;

/// The file extension for projects.
pub const EXTENSION: &str = "beamistry";
/// Projects saved before the rename to Beamistry (still opened).
pub const LEGACY_EXTENSION: &str = "openlaser";
/// The older, design-only extension (still opened).
pub const OLD_EXTENSION: &str = crate::PROJECT_EXTENSION;

const FORMAT: &str = "beamistry-project";
/// The format name before the rename.
const LEGACY_FORMAT: &str = "openlaser-project";
const VERSION: u32 = 2;

/// Canvas view: pan (screen points) and zoom (points per mm).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ViewState {
    pub pan: [f32; 2],
    pub zoom: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Project {
    pub format: String,
    pub version: u32,
    /// Beamistry version that saved it.
    pub app_version: String,
    /// Seconds since 1970 (UTC).
    pub saved: u64,
    pub doc: Document,
    /// The project's material, with the settings it used (including
    /// changes not saved to the library).
    pub materials: Vec<UserMaterial>,
    /// The machine it was made for.
    pub machine: Option<MachineProfile>,
    pub placement: Option<Placement>,
    /// The marked material on the bed: two opposite corners x0, y0, x1, y1 (mm).
    pub material_area: Option<[f64; 4]>,
    pub view: Option<ViewState>,
    pub notes: String,
}

impl Default for Project {
    fn default() -> Self {
        Self {
            format: FORMAT.into(),
            version: VERSION,
            app_version: String::new(),
            saved: 0,
            doc: Document::new(),
            materials: Vec::new(),
            machine: None,
            placement: None,
            material_area: None,
            view: None,
            notes: String::new(),
        }
    }
}

impl Project {
    pub fn to_json(&self) -> Result<String, String> {
        let p = Project {
            format: FORMAT.into(),
            version: VERSION,
            ..self.clone()
        };
        serde_json::to_string_pretty(&p).map_err(|e| e.to_string())
    }

    /// Reads a project, or an older design-only file.
    pub fn from_json(text: &str) -> Result<Project, String> {
        let v: serde_json::Value =
            serde_json::from_str(text).map_err(|e| format!("not a project file ({e})"))?;
        let format = v.get("format").and_then(|f| f.as_str());
        if format == Some(FORMAT) || format == Some(LEGACY_FORMAT) {
            let p: Project =
                serde_json::from_value(v).map_err(|e| format!("damaged project file ({e})"))?;
            if p.version > VERSION {
                return Err(format!(
                    "this project was saved by a newer Beamistry ({}); update to open it",
                    if p.app_version.is_empty() {
                        "unknown version"
                    } else {
                        &p.app_version
                    }
                ));
            }
            // The design's own checks (format version) still apply.
            Document::from_json(&serde_json::to_string(&p.doc).map_err(|e| e.to_string())?)
                .map_err(|e| e.to_string())?;
            return Ok(p);
        }
        let doc = Document::from_json(text).map_err(|e| e.to_string())?;
        Ok(Project {
            doc,
            ..Default::default()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{primitives, PALETTE};
    use kurbo::Rect;

    #[test]
    fn round_trip_keeps_everything() {
        let mut doc = Document::new();
        let l = doc.layer_for_color(PALETTE[2]);
        doc.add_shape(l, primitives::rect(Rect::new(0.0, 0.0, 10.0, 10.0)))
            .unwrap();
        doc.guides.push(crate::Guide::X(50.0));
        let mut m = UserMaterial {
            name: "Ply".into(),
            ..Default::default()
        };
        m.ops.push(crate::MaterialOp {
            name: "Polish".into(),
            ..Default::default()
        });
        let p = Project {
            app_version: "0.1.7".into(),
            saved: 1,
            doc,
            materials: vec![m],
            machine: Some(MachineProfile::default()),
            placement: Some(Placement::default()),
            material_area: Some([10.0, 10.0, 200.0, 100.0]),
            view: Some(ViewState {
                pan: [1.0, 2.0],
                zoom: 3.0,
            }),
            notes: "Second batch: slower".into(),
            ..Default::default()
        };
        let text = p.to_json().unwrap();
        let back = Project::from_json(&text).unwrap();
        assert_eq!(back.to_json().unwrap(), text);
        assert_eq!(back.notes, "Second batch: slower");
        assert_eq!(back.materials[0].ops.len(), 4);
        assert_eq!(back.doc.guides.len(), 1);
    }

    #[test]
    fn old_design_files_open() {
        let doc = Document::new();
        let p = Project::from_json(&doc.to_json().unwrap()).unwrap();
        assert_eq!(p.doc.to_json().unwrap(), doc.to_json().unwrap());
        assert!(p.materials.is_empty() && p.machine.is_none());
        assert!(Project::from_json("{\"format\":\"openlaser-project\",\"version\":99}").is_err());
        // Saved before the rename.
        let old = Project::default()
            .to_json()
            .unwrap()
            .replace("beamistry-project", "openlaser-project");
        assert!(Project::from_json(&old).is_ok());
        assert!(Project::from_json("nonsense").is_err());
    }
}
