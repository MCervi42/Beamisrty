// SPDX-License-Identifier: AGPL-3.0-or-later
//! PCB mode: turns Gerber copper, outline and drill files into laser shapes.
//!
//! Diode lasers can't remove copper, but they remove paint or toner resist
//! cleanly. The usual process: coat the board, let the laser remove the
//! resist where copper must go, then etch. This crate works out exactly where
//! the laser must go, allowing for the size of the laser dot.
//!
//! Method: draw the copper into a fine pixel mask, compute each pixel's
//! distance to copper, select the pixels to ablate, then trace them back
//! into closed paths that the normal Fill and Line layers run.

pub mod excellon;
pub mod gerber;
pub mod raster;

use kurbo::{Affine, BezPath, Point, Rect};
use raster::Mask;

/// What the laser removes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Process {
    /// Remove resist in a band around the copper. Fast; the rest of the
    /// board stays copper (unconnected), like a ground pour.
    Isolation,
    /// Remove all resist that isn't over copper, inside the board.
    FullClear,
    /// Remove resist over the copper instead (for negative processes, such
    /// as exposing a positive photoresist film).
    Copper,
}

impl Process {
    pub const ALL: [Process; 3] = [Process::Isolation, Process::FullClear, Process::Copper];

    pub fn label(self) -> &'static str {
        match self {
            Process::Isolation => "Isolation (fast)",
            Process::FullClear => "Clear all non-copper",
            Process::Copper => "Copper areas (negative)",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PcbSettings {
    pub process: Process,
    /// Width of the cleared band around copper (Isolation), mm.
    pub isolation_mm: f64,
    /// Diameter of the laser dot on the material, mm.
    pub spot_mm: f64,
    /// Bottom layer: mirror left to right.
    pub mirror: bool,
    /// Leave a small hole in the copper at each drill position, which
    /// centres the drill bit after etching.
    pub drill_marks: bool,
    /// Diameter of those drill marks, mm.
    pub drill_mark_mm: f64,
    /// Space around the copper when there is no board outline, mm.
    pub margin_mm: f64,
}

impl Default for PcbSettings {
    fn default() -> Self {
        Self {
            process: Process::Isolation,
            isolation_mm: 0.6,
            spot_mm: 0.08,
            mirror: false,
            drill_marks: true,
            drill_mark_mm: 0.4,
            margin_mm: 2.0,
        }
    }
}

/// Input files, already read as text.
#[derive(Debug, Clone, Default)]
pub struct PcbFiles {
    pub copper: String,
    pub outline: Option<String>,
    pub drills: Option<String>,
    /// Silkscreen (legend) Gerber, to engrave labels and outlines.
    pub silkscreen: Option<String>,
}

#[derive(Debug)]
pub struct PcbResult {
    /// Closed paths of the area the laser path covers. Fill them (even-odd)
    /// to ablate; trace them once for crisp edges.
    pub ablate: Vec<BezPath>,
    /// Copper outlines, for display.
    pub copper: Vec<BezPath>,
    /// Silkscreen areas (closed paths, fill even-odd), on the board only.
    pub silk: Vec<BezPath>,
    /// Board size in mm (output is placed with the board's corner at 0, 0).
    pub board: Rect,
    /// Area the laser covers, mm².
    pub ablate_area_mm2: f64,
    pub drill_count: usize,
    /// Pixel size used, mm.
    pub resolution_mm: f64,
}

#[derive(Debug, thiserror::Error)]
pub enum PcbError {
    #[error("copper layer: {0}")]
    Copper(gerber::GerberError),
    #[error("board outline: {0}")]
    Outline(gerber::GerberError),
    #[error("silkscreen: {0}")]
    Silkscreen(gerber::GerberError),
    #[error("the board is too large for the chosen dot size")]
    TooLarge,
}

/// Largest mask, in pixels, so memory stays reasonable.
const MAX_PIXELS: f64 = 16_000_000.0;

pub fn build(files: &PcbFiles, s: &PcbSettings) -> Result<PcbResult, PcbError> {
    let copper = gerber::parse(&files.copper).map_err(PcbError::Copper)?;
    let outline = match &files.outline {
        Some(t) => Some(gerber::parse(t).map_err(PcbError::Outline)?),
        None => None,
    };
    let silk_layer = match &files.silkscreen {
        Some(t) => Some(gerber::parse(t).map_err(PcbError::Silkscreen)?),
        None => None,
    };
    let drills = files
        .drills
        .as_deref()
        .map(excellon::parse)
        .unwrap_or_default();

    let copper_bounds = copper
        .bounds()
        .ok_or(PcbError::Copper(gerber::GerberError::Empty))?;
    let board = outline
        .as_ref()
        .and_then(|o| o.bounds())
        .unwrap_or_else(|| copper_bounds.inflate(s.margin_mm, s.margin_mm));
    // Work area: the board plus room for the isolation band.
    let pad = s.isolation_mm + s.spot_mm + 0.5;
    let area = board.union(copper_bounds).inflate(pad, pad);

    // Pixel size: fine enough for the laser dot, within the memory limit.
    let mut res = (s.spot_mm / 3.0).clamp(0.01, 0.05);
    let px = area.area() / (res * res);
    if px > MAX_PIXELS {
        res *= (px / MAX_PIXELS).sqrt();
    }
    if res > 0.1 {
        return Err(PcbError::TooLarge);
    }

    let mut cu = Mask::new(area, res);
    cu.paint_layer(&copper);
    if s.drill_marks {
        for d in &drills {
            cu.paint_circle(d.at, s.drill_mark_mm.min(d.diameter_mm) / 2.0, false);
        }
    }

    let mut board_mask = cu.same_size();
    match &outline {
        Some(o) => {
            board_mask.paint_layer(o);
            board_mask.fill_enclosed();
        }
        None => board_mask.paint_polygon(
            &[
                Point::new(board.x0, board.y0),
                Point::new(board.x1, board.y0),
                Point::new(board.x1, board.y1),
                Point::new(board.x0, board.y1),
            ],
            true,
        ),
    }

    // The laser path may come no closer to copper than half the dot, or it
    // would eat into the traces.
    let half = (s.spot_mm / 2.0) as f32;
    let mut ablate = cu.same_size();
    match s.process {
        Process::Isolation | Process::FullClear => {
            let d = cu.distance_to_set();
            let band = (s.spot_mm / 2.0 + s.isolation_mm) as f32;
            let board_d = board_mask.distance_to_unset();
            for (i, out) in ablate.data.iter_mut().enumerate() {
                let near_ok = d[i] > half;
                let inside_band = s.process == Process::FullClear || d[i] <= band;
                // Keep the dot inside the board too.
                let in_board = board_mask.data[i] && board_d[i] > half;
                *out = near_ok && inside_band && in_board;
            }
            // Drill marks: copper was removed there, so the laser clears them.
        }
        Process::Copper => {
            let d = cu.distance_to_unset();
            for (i, out) in ablate.data.iter_mut().enumerate() {
                *out = cu.data[i] && d[i] > half;
            }
        }
    }

    // Silkscreen: the legend's lines and pads, kept to the board.
    let mut silk = cu.same_size();
    if let Some(l) = &silk_layer {
        silk.paint_layer(l);
        for (i, v) in silk.data.iter_mut().enumerate() {
            *v = *v && board_mask.data[i];
        }
    }

    // Place the board's corner at the origin, mirrored for the bottom side.
    let to_origin = if s.mirror {
        Affine::translate((board.x1, -board.y0)) * Affine::FLIP_X
    } else {
        Affine::translate((-board.x0, -board.y0))
    };
    let place = |mut paths: Vec<BezPath>| {
        for p in &mut paths {
            p.apply_affine(to_origin);
        }
        paths
    };
    Ok(PcbResult {
        ablate_area_mm2: ablate.area(),
        ablate: place(ablate.contours()),
        copper: place(cu.contours()),
        silk: place(silk.contours()),
        board: Rect::new(0.0, 0.0, board.width(), board.height()),
        drill_count: drills.len(),
        resolution_mm: res,
    })
}

#[cfg(test)]
mod tests;

/// What a file from a PCB tool holds, from its Gerber X2 attributes or,
/// failing that, its name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileRole {
    TopCopper,
    BottomCopper,
    Outline,
    Drill,
    TopSilk,
    BottomSilk,
    /// Masks, paste, fabrication notes: not used here.
    Other,
}

/// Sorts a file: X2 `FileFunction` first (KiCad, Altium, EasyEDA write it),
/// then the usual names and extensions (KiCad `-F_Cu`, Protel `.GTL`…).
pub fn classify(name: &str, text: &str) -> FileRole {
    let head: String = text.chars().take(20_000).collect();
    if let Some(i) = head.find("FileFunction,") {
        let f = head[i + 13..]
            .split(['*', '\n', '%'])
            .next()
            .unwrap_or("")
            .to_ascii_lowercase();
        let bottom = f.contains(",bot");
        if f.starts_with("copper") {
            return if bottom {
                FileRole::BottomCopper
            } else {
                FileRole::TopCopper
            };
        }
        if f.starts_with("profile") {
            return FileRole::Outline;
        }
        if f.starts_with("legend") {
            return if bottom {
                FileRole::BottomSilk
            } else {
                FileRole::TopSilk
            };
        }
        if f.starts_with("plated") || f.starts_with("nonplated") || f.contains("drill") {
            return FileRole::Drill;
        }
        return FileRole::Other;
    }
    let n = name.to_ascii_lowercase();
    let ext = n.rsplit('.').next().unwrap_or("");
    let has = |k: &[&str]| k.iter().any(|s| n.contains(s));
    if has(&["mask", "paste", "fab", "courtyard", "adhes", "_user", "eco"]) {
        return FileRole::Other;
    }
    if ext == "drl" || ext == "xln" || head.starts_with("M48") || head.contains("\nM48") {
        return FileRole::Drill;
    }
    if has(&[
        "edge_cuts",
        "edge.cuts",
        "outline",
        "profile",
        "boardoutline",
    ]) || matches!(ext, "gko" | "gm1" | "gml" | "gm")
    {
        return FileRole::Outline;
    }
    if has(&[
        "f_silk",
        "f.silk",
        "topsilk",
        "top_silk",
        "silkscreen_top",
        "silk_top",
    ]) || ext == "gto"
    {
        return FileRole::TopSilk;
    }
    if has(&[
        "b_silk",
        "b.silk",
        "bottomsilk",
        "bottom_silk",
        "silkscreen_bot",
        "silk_bot",
    ]) || ext == "gbo"
    {
        return FileRole::BottomSilk;
    }
    if has(&[
        "f_cu",
        "f.cu",
        "toplayer",
        "top_layer",
        "copper_top",
        "top_copper",
    ]) || matches!(ext, "gtl" | "cmp")
    {
        return FileRole::TopCopper;
    }
    if has(&[
        "b_cu",
        "b.cu",
        "bottomlayer",
        "bottom_layer",
        "copper_bot",
        "bottom_copper",
    ]) || matches!(ext, "gbl" | "sol")
    {
        return FileRole::BottomCopper;
    }
    FileRole::Other
}

#[cfg(test)]
mod classify_tests {
    use super::*;

    #[test]
    fn files_are_sorted_by_attribute_or_name() {
        let x2 = "%TF.FileFunction,Copper,L2,Bot*%\n%FSLAX46Y46*%";
        assert_eq!(classify("whatever.gbr", x2), FileRole::BottomCopper);
        assert_eq!(
            classify("a.gbr", "%TF.FileFunction,Profile,NP*%"),
            FileRole::Outline
        );
        assert_eq!(
            classify("a.gbr", "%TF.FileFunction,Legend,Top*%"),
            FileRole::TopSilk
        );
        assert_eq!(
            classify("a.gbr", "%TF.FileFunction,Soldermask,Top*%"),
            FileRole::Other
        );
        assert_eq!(classify("board-F_Cu.gbr", "G04*"), FileRole::TopCopper);
        assert_eq!(classify("board-Edge_Cuts.gm1", "G04*"), FileRole::Outline);
        assert_eq!(classify("BOARD.GTL", ""), FileRole::TopCopper);
        assert_eq!(classify("BOARD.GBO", ""), FileRole::BottomSilk);
        assert_eq!(classify("board.drl", ""), FileRole::Drill);
        assert_eq!(classify("board-PTH.txt", "M48\nMETRIC"), FileRole::Drill);
        assert_eq!(classify("board-F_Mask.gbr", ""), FileRole::Other);
    }
}
