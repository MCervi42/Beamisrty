// SPDX-License-Identifier: GPL-3.0-or-later
//! Built-in material library with starting-point settings.
//!
//! The numbers are starting points for diode lasers, measured against a
//! 10 W optical-output reference and scaled by the machine's power. Every
//! laser, lens and batch of material differs: run a test grid before relying
//! on them.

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

/// Settings for one operation at the reference power and thickness.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Preset {
    pub op: Operation,
    pub speed_mm_min: f64,
    pub power_pct: f64,
    pub passes: u32,
    pub interval_mm: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Material {
    pub id: &'static str,
    pub name: &'static str,
    pub category: &'static str,
    pub thickness_mm: f64,
    /// Operations this material supports. A missing operation means a
    /// diode laser can't do it (for example cutting clear acrylic).
    pub presets: Vec<Preset>,
    pub note: &'static str,
}

/// Laser power the presets were written for, in watts of optical output.
pub const REFERENCE_WATTS: f64 = 10.0;

const fn p(op: Operation, speed: f64, power: f64, passes: u32, interval: f64) -> Preset {
    Preset {
        op,
        speed_mm_min: speed,
        power_pct: power,
        passes,
        interval_mm: interval,
    }
}

use Operation::{Cut, Engrave, Score};

/// The built-in library.
pub fn library() -> Vec<Material> {
    vec![
        Material {
            id: "plywood-basswood",
            name: "Basswood plywood",
            category: "Wood",
            thickness_mm: 3.0,
            presets: vec![
                p(Cut, 300.0, 100.0, 2, 0.1),
                p(Score, 1500.0, 40.0, 1, 0.1),
                p(Engrave, 3000.0, 30.0, 1, 0.1),
            ],
            note: "Use air assist when cutting to keep edges clean.",
        },
        Material {
            id: "mdf",
            name: "MDF",
            category: "Wood",
            thickness_mm: 3.0,
            presets: vec![
                p(Cut, 200.0, 100.0, 3, 0.1),
                p(Score, 1200.0, 45.0, 1, 0.1),
                p(Engrave, 2500.0, 35.0, 1, 0.1),
            ],
            note: "MDF smokes a lot. Good ventilation is essential.",
        },
        Material {
            id: "hardwood",
            name: "Hardwood (oak, walnut)",
            category: "Wood",
            thickness_mm: 5.0,
            presets: vec![
                p(Score, 1200.0, 50.0, 1, 0.1),
                p(Engrave, 2500.0, 40.0, 1, 0.1),
            ],
            note: "Engrave only: solid hardwood is too thick to cut with a diode.",
        },
        Material {
            id: "cardboard",
            name: "Cardboard",
            category: "Paper",
            thickness_mm: 2.0,
            presets: vec![
                p(Cut, 800.0, 80.0, 1, 0.1),
                p(Score, 3000.0, 20.0, 1, 0.1),
                p(Engrave, 4000.0, 15.0, 1, 0.15),
            ],
            note: "Catches fire easily. Never leave it unattended.",
        },
        Material {
            id: "paper",
            name: "Paper and card stock",
            category: "Paper",
            thickness_mm: 0.3,
            presets: vec![
                p(Cut, 1500.0, 30.0, 1, 0.1),
                p(Score, 4000.0, 10.0, 1, 0.1),
                p(Engrave, 5000.0, 8.0, 1, 0.15),
            ],
            note: "Hold it flat with magnets or a honeycomb bed.",
        },
        Material {
            id: "acrylic-black",
            name: "Acrylic, black or dark",
            category: "Plastic",
            thickness_mm: 3.0,
            presets: vec![
                p(Cut, 200.0, 100.0, 4, 0.1),
                p(Engrave, 2500.0, 40.0, 1, 0.1),
            ],
            note: "Blue diode light passes through clear and blue acrylic: those can't be cut.",
        },
        Material {
            id: "leather",
            name: "Leather (vegetable-tanned)",
            category: "Fabric",
            thickness_mm: 2.0,
            presets: vec![
                p(Cut, 400.0, 100.0, 2, 0.1),
                p(Score, 2000.0, 25.0, 1, 0.1),
                p(Engrave, 3000.0, 25.0, 1, 0.1),
            ],
            note: "Never laser chrome-tanned leather or anything with PVC: the fumes are toxic.",
        },
        Material {
            id: "felt",
            name: "Felt (wool or polyester)",
            category: "Fabric",
            thickness_mm: 2.0,
            presets: vec![
                p(Cut, 900.0, 70.0, 1, 0.1),
                p(Engrave, 4000.0, 15.0, 1, 0.15),
            ],
            note: "Polyester melts at the edge, which seals it.",
        },
        Material {
            id: "slate",
            name: "Slate",
            category: "Stone and metal",
            thickness_mm: 5.0,
            presets: vec![p(Engrave, 2000.0, 40.0, 1, 0.1)],
            note: "Engraving turns slate light grey. Wipe the dust off afterwards.",
        },
        Material {
            id: "pcb-paint",
            name: "PCB with paint resist",
            category: "PCB",
            thickness_mm: 1.6,
            presets: vec![p(Score, 1200.0, 40.0, 1, 0.1), p(Engrave, 1500.0, 50.0, 2, 0.07)],
            note: "Copper board sprayed with thin matte paint. The laser removes the paint, then you etch. Use PCB mode in Design.",
        },
        Material {
            id: "anodized-aluminium",
            name: "Anodized aluminium",
            category: "Stone and metal",
            thickness_mm: 1.0,
            presets: vec![p(Engrave, 1500.0, 80.0, 1, 0.08)],
            note: "Removes the anodized colour. Bare metal needs a fiber laser.",
        },
    ]
}

pub fn find(id: &str) -> Option<Material> {
    library().into_iter().find(|m| m.id == id)
}

impl Material {
    pub fn preset(&self, op: Operation) -> Option<Preset> {
        self.presets.iter().copied().find(|p| p.op == op)
    }

    /// Starting-point settings for this material on a laser of `watts`
    /// optical output, for material `thickness_mm` thick.
    ///
    /// Speed scales with power. For cuts, extra thickness adds passes.
    pub fn settings_for(
        &self,
        op: Operation,
        watts: f64,
        thickness_mm: f64,
    ) -> Option<CutSettings> {
        let p = self.preset(op)?;
        let power_ratio = (watts / REFERENCE_WATTS).clamp(0.2, 4.0);
        let mut passes = p.passes;
        if op == Operation::Cut && self.thickness_mm > 0.0 {
            let t = (thickness_mm / self.thickness_mm).max(0.1);
            passes = ((p.passes as f64) * t).ceil().max(1.0) as u32;
        }
        Some(
            CutSettings {
                speed_mm_min: (p.speed_mm_min * power_ratio).round().clamp(50.0, 12_000.0),
                power_pct: p.power_pct,
                passes,
                interval_mm: p.interval_mm,
            }
            .sanitized(),
        )
    }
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
    fn ids_are_unique_and_every_material_has_presets() {
        let lib = library();
        let mut ids: Vec<_> = lib.iter().map(|m| m.id).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), lib.len());
        assert!(lib.iter().all(|m| !m.presets.is_empty()));
    }

    #[test]
    fn speed_scales_with_power() {
        let ply = find("plywood-basswood").unwrap();
        let at10 = ply.settings_for(Operation::Engrave, 10.0, 3.0).unwrap();
        let at20 = ply.settings_for(Operation::Engrave, 20.0, 3.0).unwrap();
        assert_eq!(at20.speed_mm_min, at10.speed_mm_min * 2.0);
        assert_eq!(at20.power_pct, at10.power_pct);
    }

    #[test]
    fn thicker_material_needs_more_cut_passes() {
        let ply = find("plywood-basswood").unwrap();
        let thin = ply.settings_for(Operation::Cut, 10.0, 3.0).unwrap();
        let thick = ply.settings_for(Operation::Cut, 10.0, 6.0).unwrap();
        assert_eq!(thin.passes, 2);
        assert_eq!(thick.passes, 4);
    }

    #[test]
    fn unsupported_operations_return_none() {
        let slate = find("slate").unwrap();
        assert!(slate.settings_for(Operation::Cut, 10.0, 5.0).is_none());
    }
}
