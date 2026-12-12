// SPDX-License-Identifier: AGPL-3.0-or-later
//! Geometry, document model, undo history and machine profiles.
//!
//! Units: millimetres, Y axis pointing up (machine coordinates).
//! Importers convert from their own units exactly once.

use kurbo::{Affine, BezPath, Point, Rect, Shape as _};
use serde::{Deserialize, Serialize};
use slotmap::{new_key_type, SlotMap};

pub mod cards;
pub mod carton;
pub mod devices;
pub mod export;
pub mod font;
pub mod geom;
pub mod image;
mod machine;
pub mod make;
pub mod materials;
pub mod placement;
pub mod project;
pub mod testgen;
pub mod text;
pub use devices::{Device, DeviceControl, DeviceKind, MacroTrigger, UserMacro, ZAxis};
pub use image::{DitherKind, ImageData, ImageMode, ImageSettings};
pub use machine::{
    direction_factor, Connection, DirectionPower, Firmware, KlipperSetup, LaserFrame, LaserOutput,
    LaserZHoming, MachineProfile, ZHomingKind, FRAME_MARGIN_MM,
};
pub use materials::{MaterialChoice, MaterialOp, Operation};

new_key_type! {
    /// Stable ID of a layer. The UI refers to layers by ID only.
    pub struct LayerId;
    /// Stable ID of a shape.
    pub struct ShapeId;
}

/// Current version of the `.olp` project file format.
pub const FILE_FORMAT_VERSION: u32 = 1;
/// File extension for Beamistry projects.
pub const PROJECT_EXTENSION: &str = "olp";

/// Layer colours offered in the palette. Each colour is one layer.
pub const PALETTE: [[u8; 3]; 15] = [
    [36, 99, 235],
    [220, 38, 38],
    [22, 163, 74],
    [202, 138, 4],
    [147, 51, 234],
    [8, 145, 178],
    [219, 39, 119],
    [234, 88, 12],
    [101, 163, 13],
    [79, 70, 229],
    [13, 148, 136],
    [190, 18, 60],
    [120, 113, 108],
    [161, 98, 7],
    [71, 85, 105],
];

/// How a layer is processed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LayerMode {
    /// Follow the outline of each shape (cutting or scoring).
    Line,
    /// Engrave the inside of closed shapes with back-and-forth lines.
    Fill,
}

impl LayerMode {
    pub fn label(self) -> &'static str {
        match self {
            LayerMode::Line => "Line",
            LayerMode::Fill => "Fill",
        }
    }
}

/// Speed, power and passes for one layer.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct CutSettings {
    /// Feed rate while the laser is on, in mm/min.
    pub speed_mm_min: f64,
    /// Laser power, 0.0 to 100.0 percent of the machine's maximum.
    pub power_pct: f64,
    /// Number of times the layer is run.
    pub passes: u32,
    /// Distance between fill lines, in mm (Fill mode only).
    #[serde(default = "default_interval")]
    pub interval_mm: f64,
}

fn default_interval() -> f64 {
    0.1
}

impl Default for CutSettings {
    fn default() -> Self {
        // Deliberately gentle defaults: a low-power score, not a cut.
        Self {
            speed_mm_min: 1000.0,
            power_pct: 20.0,
            passes: 1,
            interval_mm: default_interval(),
        }
    }
}

impl CutSettings {
    /// Clamps values into safe, valid ranges.
    pub fn sanitized(self) -> Self {
        Self {
            speed_mm_min: self.speed_mm_min.max(1.0),
            power_pct: self.power_pct.clamp(0.0, 100.0),
            passes: self.passes.clamp(1, 100),
            interval_mm: self.interval_mm.clamp(0.01, 10.0),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Layer {
    pub name: String,
    /// Display colour (RGB). Shapes are assigned to layers by colour.
    pub color: [u8; 3],
    pub mode: LayerMode,
    pub settings: CutSettings,
    /// Disabled layers stay in the document but are not sent to the machine.
    pub enabled: bool,
    /// How images on this layer are engraved.
    #[serde(default)]
    pub image: ImageSettings,
    /// How Fill layers are filled.
    #[serde(default)]
    pub fill: FillSettings,
    /// Kerf, order, tabs, lead-in and air for Line layers.
    #[serde(default)]
    pub cut: CutOptions,
    /// Focus offset for this layer, mm: + moves the laser up (out of
    /// focus: softer, wider marks, e.g. for polishing). Needs a Z axis.
    #[serde(default)]
    pub z_offset_mm: f64,
    /// Devices set to a level while this layer runs (fans, lights…).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub outputs: Vec<OutputLevel>,
    /// The material operation this layer's settings came from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub op_id: Option<String>,
    /// Extra passes over the same shapes after the layer's own, each with
    /// its own settings: a low-power clean-up after engraving, a score
    /// around a fill, a defocused polish…
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub follow_ups: Vec<FollowUp>,
}

/// A pass over a layer's shapes after its own passes, with other settings.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct FollowUp {
    pub name: String,
    pub enabled: bool,
    /// Outlines (Line) or areas (Fill): a Fill layer can be outlined
    /// afterwards, and the other way round.
    pub mode: LayerMode,
    pub power_pct: f64,
    pub speed_mm_min: f64,
    pub passes: u32,
    /// Distance between fill lines, mm (Fill).
    pub interval_mm: f64,
    /// Turn the fill lines by this much against the layer's own, degrees:
    /// cleaning across the first lines lifts more residue.
    pub angle_offset_deg: f64,
    /// Focus offset, mm (+ = laser higher, softer and wider). Needs Z.
    pub z_offset_mm: f64,
    pub air: AirMode,
    /// Fill: a second set of lines at right angles.
    pub crosshatch: bool,
    /// Fill: burn in both directions (faster) or one (more even).
    pub bidirectional: bool,
    /// Fill: run-up past each line with the laser off, mm.
    pub overscan_mm: f64,
    /// Line: how wide the line is, lines side by side (0: one line).
    pub line_width_mm: f64,
    pub line_side: LineSide,
}

impl Default for FollowUp {
    fn default() -> Self {
        Self::clean_up()
    }
}

impl FollowUp {
    /// Low power and fast, at right angles: lifts soot and residue left by
    /// an engraving without marking deeper.
    pub fn clean_up() -> Self {
        Self {
            name: "Clean-up".into(),
            enabled: true,
            mode: LayerMode::Fill,
            power_pct: 10.0,
            speed_mm_min: 6000.0,
            passes: 1,
            interval_mm: 0.2,
            angle_offset_deg: 90.0,
            z_offset_mm: 0.0,
            air: AirMode::On,
            crosshatch: false,
            bidirectional: true,
            overscan_mm: 0.0,
            line_width_mm: 0.0,
            line_side: LineSide::Centre,
        }
    }

    /// A new pass for the user to set up: one outline, moderate settings.
    pub fn blank(name: &str) -> Self {
        Self {
            name: name.into(),
            mode: LayerMode::Line,
            power_pct: 20.0,
            speed_mm_min: 1000.0,
            interval_mm: 0.1,
            angle_offset_deg: 0.0,
            air: AirMode::Machine,
            ..Self::clean_up()
        }
    }

    /// A crisp outline around an engraved area.
    pub fn outline() -> Self {
        Self {
            name: "Outline".into(),
            mode: LayerMode::Line,
            power_pct: 30.0,
            speed_mm_min: 1500.0,
            angle_offset_deg: 0.0,
            air: AirMode::Machine,
            ..Self::clean_up()
        }
    }

    /// Out of focus and gentle: evens out and polishes the surface.
    pub fn polish() -> Self {
        Self {
            name: "Polish".into(),
            power_pct: 12.0,
            speed_mm_min: 5000.0,
            angle_offset_deg: 45.0,
            z_offset_mm: 3.0,
            ..Self::clean_up()
        }
    }

    /// The layer as this pass runs it: same shapes, these settings.
    pub fn as_layer(&self, base: &Layer) -> Layer {
        let mut l = base.clone();
        l.mode = self.mode;
        l.settings = CutSettings {
            speed_mm_min: self.speed_mm_min,
            power_pct: self.power_pct,
            passes: self.passes,
            interval_mm: self.interval_mm,
        };
        l.fill.angle_deg = base.fill.angle_deg + self.angle_offset_deg;
        l.fill.crosshatch = self.crosshatch;
        l.fill.bidirectional = self.bidirectional;
        l.fill.overscan_mm = self.overscan_mm;
        l.z_offset_mm = self.z_offset_mm;
        // Retrace the outlines as drawn: no kerf, tabs, lead-in or overcut.
        l.cut = CutOptions {
            air: self.air,
            inside_first: base.cut.inside_first,
            line_width_mm: self.line_width_mm,
            line_side: self.line_side,
            ..CutOptions::default()
        };
        l.follow_ups = Vec::new();
        l
    }

    /// "10 % · 6000 mm/min · ×2 · Z +3".
    pub fn summary(&self) -> String {
        let mut s = format!("{:.0} % · {:.0} mm/min", self.power_pct, self.speed_mm_min);
        if self.passes > 1 {
            s.push_str(&format!(" · ×{}", self.passes));
        }
        if self.z_offset_mm.abs() > 1e-9 {
            s.push_str(&format!(" · Z {:+}", self.z_offset_mm));
        }
        s
    }
}

impl Layer {
    /// The layer's own run, then each switched-on follow-up, in order.
    pub fn runs(&self) -> Vec<Layer> {
        let mut out = vec![Layer {
            follow_ups: Vec::new(),
            ..self.clone()
        }];
        out.extend(
            self.follow_ups
                .iter()
                .filter(|f| f.enabled)
                .map(|f| f.as_layer(self)),
        );
        out
    }
}

/// A device (by its name in the machine's device list) at a level.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OutputLevel {
    pub device: String,
    /// 0–100 %.
    pub level_pct: f64,
}

/// Where a wide line goes, against the drawn outline.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LineSide {
    /// Half on each side of the outline.
    #[default]
    Centre,
    /// All outside the shape: the shape keeps its size inside.
    Outside,
    /// All inside the shape.
    Inside,
}

impl LineSide {
    pub const ALL: [LineSide; 3] = [LineSide::Centre, LineSide::Outside, LineSide::Inside];

    pub fn label(self) -> &'static str {
        match self {
            LineSide::Centre => "On the line",
            LineSide::Outside => "Outside",
            LineSide::Inside => "Inside",
        }
    }

    /// Offsets (mm, + is outwards) of the lines for a line `width` wide,
    /// `step` apart. One line (0) when the width is no more than a step.
    pub fn offsets(self, width: f64, step: f64) -> Vec<f64> {
        let step = step.max(0.01);
        if width <= step + 1e-9 {
            return vec![0.0];
        }
        let n = (width / step).round().max(1.0) as usize;
        // Lines across [lo, hi], evenly, ends included.
        let (lo, hi) = match self {
            LineSide::Centre => (-(width - step) / 2.0, (width - step) / 2.0),
            LineSide::Outside => (0.0, width - step),
            LineSide::Inside => (-(width - step), 0.0),
        };
        if n <= 1 {
            return vec![(lo + hi) / 2.0];
        }
        (0..n)
            .map(|i| lo + (hi - lo) * i as f64 / (n - 1) as f64)
            .collect()
    }
}

/// Air assist for one layer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum AirMode {
    /// Whatever the machine does for the whole job.
    #[default]
    Machine,
    On,
    Off,
}

/// Cutting options for Line layers.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CutOptions {
    /// Beam width, mm. Closed outlines move out by half of it (holes move
    /// in), so parts come out the size they were drawn. 0 = off.
    pub kerf_mm: f64,
    /// Cut shapes that sit inside others first (holes before the outline
    /// around them), so parts don't shift once they're free.
    pub inside_first: bool,
    /// Small uncut bridges per outer outline, so parts stay in the sheet.
    pub tabs: u32,
    pub tab_width_mm: f64,
    /// Start this far away, on the waste side, so the start mark isn't on
    /// the part. 0 = off.
    pub lead_in_mm: f64,
    /// Keep cutting this far past the start, to be sure the cut closes.
    pub overcut_mm: f64,
    pub air: AirMode,
    /// How wide the burnt line is, mm: wider than the beam is done with
    /// lines side by side. 0 = one line (the beam's own width).
    pub line_width_mm: f64,
    /// Distance between those lines, mm (about the spot size).
    pub line_step_mm: f64,
    pub line_side: LineSide,
}

impl Default for CutOptions {
    fn default() -> Self {
        Self {
            kerf_mm: 0.0,
            inside_first: true,
            tabs: 0,
            tab_width_mm: 0.5,
            lead_in_mm: 0.0,
            overcut_mm: 0.0,
            air: AirMode::Machine,
            line_width_mm: 0.0,
            line_step_mm: 0.1,
            line_side: LineSide::Centre,
        }
    }
}

/// Which shapes are filled together.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum FillGrouping {
    /// All shapes in one sweep: fastest for shapes side by side (text).
    #[default]
    Together,
    /// Finish each shape (with its holes) before the next: less travel
    /// between shapes far apart.
    ShapeByShape,
}

/// Options for Fill layers.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct FillSettings {
    /// Direction of the fill lines, degrees counter-clockwise from the X axis.
    pub angle_deg: f64,
    /// A second fill at right angles to the first.
    pub crosshatch: bool,
    /// Burn in both directions (faster) or only left to right (more even on
    /// machines with backlash).
    pub bidirectional: bool,
    /// Run-up before and after each line with the laser off, mm.
    pub overscan_mm: f64,
    pub grouping: FillGrouping,
}

impl Default for FillSettings {
    fn default() -> Self {
        Self {
            angle_deg: 0.0,
            crosshatch: false,
            bidirectional: true,
            overscan_mm: 0.0,
            grouping: FillGrouping::Together,
        }
    }
}

impl Layer {
    pub fn new(color: [u8; 3]) -> Self {
        Self {
            name: format!("C{:02}", palette_index(color).map_or(0, |i| i + 1)),
            color,
            mode: LayerMode::Line,
            settings: CutSettings::default(),
            enabled: true,
            image: ImageSettings::default(),
            fill: FillSettings::default(),
            cut: CutOptions::default(),
            z_offset_mm: 0.0,
            outputs: Vec::new(),
            op_id: None,
            follow_ups: Vec::new(),
        }
    }
}

/// Index of a colour in [`PALETTE`], if it is one.
pub fn palette_index(color: [u8; 3]) -> Option<usize> {
    PALETTE.iter().position(|&c| c == color)
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Shape {
    pub layer: LayerId,
    /// Outline in millimetres, Y up. For images: the placement rectangle.
    pub path: BezPath,
    /// Pixels, when this shape is a bitmap image.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image: Option<ImageData>,
    /// The text and font, when this shape is editable text. `path` holds its
    /// outline, so the shape still works where the font isn't installed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<text::TextData>,
    /// Shapes with the same group move and get selected together.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<u32>,
    /// A rectangle drawn with the rectangle tool: its size and corner
    /// radius stay editable, as in CAD.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rect: Option<RectData>,
}

/// An editable rectangle: `w` × `h` mm with rounded corners, placed by
/// `transform` (moves and rotations only; scaling changes `w` and `h`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RectData {
    pub w: f64,
    pub h: f64,
    /// Corner radius, mm (0 = sharp corners).
    pub radius: f64,
    pub transform: [f64; 6],
}

impl RectData {
    pub fn new(r: Rect, radius: f64) -> Self {
        let mut d = Self {
            w: r.width(),
            h: r.height(),
            radius,
            transform: Affine::translate((r.x0, r.y0)).as_coeffs(),
        };
        d.radius = d.radius.clamp(0.0, d.max_radius());
        d
    }

    /// The largest radius that fits: half the shorter side.
    pub fn max_radius(&self) -> f64 {
        (self.w.min(self.h) / 2.0).max(0.0)
    }

    pub fn path(&self) -> BezPath {
        let r = self.radius.clamp(0.0, self.max_radius());
        let mut p = if r <= 1e-6 {
            primitives::rect(Rect::new(0.0, 0.0, self.w, self.h))
        } else {
            kurbo::RoundedRect::new(0.0, 0.0, self.w, self.h, r).to_path(0.01)
        };
        p.apply_affine(Affine::new(self.transform));
        p
    }

    /// After moving, scaling or rotating by `t`; `None` if `t` skews it
    /// (then it's an ordinary outline).
    pub fn after(&self, t: Affine) -> Option<Self> {
        let [a, b, c, d, e, f] = (t * Affine::new(self.transform)).as_coeffs();
        let sx = a.hypot(b);
        let sy = c.hypot(d);
        if sx < 1e-9 || sy < 1e-9 || (a * c + b * d).abs() > 1e-6 * sx * sy {
            return None;
        }
        Some(Self {
            w: self.w * sx,
            h: self.h * sy,
            radius: self.radius.clamp(0.0, (self.w * sx).min(self.h * sy) / 2.0),
            transform: [a / sx, b / sx, c / sy, d / sy, e, f],
        })
    }
}

impl Shape {
    /// Moves, scales or rotates the shape, keeping text placement in step.
    pub fn apply(&mut self, t: Affine) {
        if let Some(r) = &self.rect {
            self.rect = r.after(t);
            if let Some(r) = &self.rect {
                self.path = r.path();
                return;
            }
        }
        self.path.apply_affine(t);
        if let Some(text) = &mut self.text {
            text.transform = (t * text.affine()).as_coeffs();
        }
    }

    /// Where an image is drawn: the bounding box of its outline. Images
    /// stay upright; rotating one turns its frame, not the pixels.
    pub fn image_rect(&self) -> Option<Rect> {
        self.image.as_ref().map(|_| self.path.bounding_box())
    }
}

#[derive(Debug, thiserror::Error)]
pub enum DocError {
    #[error("unknown layer")]
    UnknownLayer,
    #[error("file format version {0} is newer than this build supports ({FILE_FORMAT_VERSION})")]
    TooNew(u32),
    #[error("invalid project file: {0}")]
    Json(#[from] serde_json::Error),
}

/// The design being edited: layers, in run order, and shapes.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Document {
    pub version: u32,
    /// The material the job is for, if chosen.
    #[serde(default)]
    pub material: Option<MaterialChoice>,
    layers: SlotMap<LayerId, Layer>,
    /// Run order of layers, first to last.
    layer_order: Vec<LayerId>,
    shapes: SlotMap<ShapeId, Shape>,
    /// Guide lines for lining things up (not burned).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub guides: Vec<Guide>,
}

/// A guide line across the bed: vertical at `x`, or horizontal at `y`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum Guide {
    /// A vertical line at this X, mm.
    X(f64),
    /// A horizontal line at this Y, mm.
    Y(f64),
}

impl Document {
    pub fn new() -> Self {
        Self {
            version: FILE_FORMAT_VERSION,
            ..Default::default()
        }
    }

    // ---- layers -------------------------------------------------------

    /// Adds a layer at the end of the run order.
    pub fn add_layer(&mut self, layer: Layer) -> LayerId {
        let id = self.layers.insert(layer);
        self.layer_order.push(id);
        id
    }

    /// The layer for a colour, created with default settings if missing.
    pub fn layer_for_color(&mut self, color: [u8; 3]) -> LayerId {
        if let Some((id, _)) = self.layers.iter().find(|(_, l)| l.color == color) {
            return id;
        }
        self.add_layer(Layer::new(color))
    }

    pub fn layer(&self, id: LayerId) -> Option<&Layer> {
        self.layers.get(id)
    }

    pub fn layer_mut(&mut self, id: LayerId) -> Option<&mut Layer> {
        self.layers.get_mut(id)
    }

    /// All layers in run order, including empty ones.
    pub fn layers(&self) -> impl Iterator<Item = (LayerId, &Layer)> + '_ {
        self.layer_order.iter().map(|&id| (id, &self.layers[id]))
    }

    /// Layers that hold at least one shape, in run order.
    pub fn used_layers(&self) -> Vec<(LayerId, &Layer)> {
        self.layers()
            .filter(|(id, _)| self.shapes.values().any(|s| s.layer == *id))
            .collect()
    }

    /// Moves a layer one step earlier (`up = true`) or later in the run order.
    pub fn move_layer(&mut self, id: LayerId, up: bool) {
        let Some(i) = self.layer_order.iter().position(|&l| l == id) else {
            return;
        };
        let j = if up { i.checked_sub(1) } else { Some(i + 1) };
        if let Some(j) = j.filter(|&j| j < self.layer_order.len()) {
            self.layer_order.swap(i, j);
        }
    }

    // ---- shapes -------------------------------------------------------

    pub fn add_shape(&mut self, layer: LayerId, path: BezPath) -> Result<ShapeId, DocError> {
        if !self.layers.contains_key(layer) {
            return Err(DocError::UnknownLayer);
        }
        Ok(self.shapes.insert(Shape {
            layer,
            path,
            image: None,
            text: None,
            group: None,
            rect: None,
        }))
    }

    /// Adds an editable rectangle (size and corner radius).
    pub fn add_rect(&mut self, layer: LayerId, rect: RectData) -> Result<ShapeId, DocError> {
        if !self.layers.contains_key(layer) {
            return Err(DocError::UnknownLayer);
        }
        Ok(self.shapes.insert(Shape {
            layer,
            path: rect.path(),
            image: None,
            text: None,
            group: None,
            rect: Some(rect),
        }))
    }

    /// Changes an editable rectangle's size or corner radius.
    pub fn set_rect(&mut self, id: ShapeId, rect: RectData) {
        if let Some(s) = self.shapes.get_mut(id) {
            s.path = rect.path();
            s.rect = Some(rect);
        }
    }

    /// Adds editable text with its outline already built.
    pub fn add_text(
        &mut self,
        layer: LayerId,
        text: text::TextData,
        outline: BezPath,
    ) -> Result<ShapeId, DocError> {
        if !self.layers.contains_key(layer) {
            return Err(DocError::UnknownLayer);
        }
        Ok(self.shapes.insert(Shape {
            layer,
            path: outline,
            image: None,
            text: Some(text),
            group: None,
            rect: None,
        }))
    }

    /// Replaces a text shape's text and outline.
    pub fn set_text(&mut self, id: ShapeId, text: text::TextData, outline: BezPath) {
        if let Some(s) = self.shapes.get_mut(id) {
            s.text = Some(text);
            s.path = outline;
        }
    }

    /// Adds a bitmap image placed in `rect` (mm).
    pub fn add_image(
        &mut self,
        layer: LayerId,
        rect: Rect,
        image: ImageData,
    ) -> Result<ShapeId, DocError> {
        if !self.layers.contains_key(layer) {
            return Err(DocError::UnknownLayer);
        }
        Ok(self.shapes.insert(Shape {
            layer,
            path: primitives::rect(rect),
            image: Some(image),
            text: None,
            group: None,
            rect: None,
        }))
    }

    /// Adds everything from `other`, keeping its layer settings. A layer with
    /// the same colour and name is reused. Returns the new shape IDs.
    pub fn append(&mut self, other: &Document) -> Vec<ShapeId> {
        let mut map = std::collections::HashMap::new();
        for (id, l) in other.layers() {
            let existing = self
                .layers()
                .find(|(_, mine)| mine.color == l.color && mine.name == l.name)
                .map(|(mid, _)| mid);
            let mine = existing.unwrap_or_else(|| self.add_layer(l.clone()));
            map.insert(id, mine);
        }
        let mut groups = std::collections::HashMap::new();
        let mut next = self.next_group();
        other
            .shapes()
            .filter_map(|(_, s)| {
                let layer = *map.get(&s.layer)?;
                let group = s.group.map(|g| {
                    *groups.entry(g).or_insert_with(|| {
                        next += 1;
                        next - 1
                    })
                });
                Some(self.shapes.insert(Shape {
                    layer,
                    path: s.path.clone(),
                    image: s.image.clone(),
                    text: s.text.clone(),
                    group,
                    rect: s.rect.clone(),
                }))
            })
            .collect()
    }

    /// A group number no shape uses yet.
    pub fn next_group(&self) -> u32 {
        self.shapes
            .values()
            .filter_map(|s| s.group)
            .max()
            .map_or(1, |g| g + 1)
    }

    /// Puts the shapes in one new group. Returns its number.
    pub fn group(&mut self, ids: &[ShapeId]) -> u32 {
        let g = self.next_group();
        if ids.len() < 2 {
            return g; // a group of one is no group
        }
        for id in ids {
            if let Some(s) = self.shapes.get_mut(*id) {
                s.group = Some(g);
            }
        }
        g
    }

    pub fn ungroup(&mut self, ids: &[ShapeId]) {
        for id in ids {
            if let Some(s) = self.shapes.get_mut(*id) {
                s.group = None;
            }
        }
    }

    /// The shapes plus every shape grouped with them.
    pub fn with_groups(&self, ids: &[ShapeId]) -> Vec<ShapeId> {
        let groups: std::collections::HashSet<u32> = ids
            .iter()
            .filter_map(|id| self.shapes.get(*id)?.group)
            .collect();
        if groups.is_empty() {
            return ids.to_vec();
        }
        let mut out = ids.to_vec();
        for (id, s) in &self.shapes {
            if s.group.is_some_and(|g| groups.contains(&g)) && !out.contains(&id) {
                out.push(id);
            }
        }
        out
    }

    /// Whether any shape on the layer is an image.
    pub fn layer_has_images(&self, layer: LayerId) -> bool {
        self.shapes
            .values()
            .any(|s| s.layer == layer && s.image.is_some())
    }

    pub fn shape(&self, id: ShapeId) -> Option<&Shape> {
        self.shapes.get(id)
    }

    pub fn shape_mut(&mut self, id: ShapeId) -> Option<&mut Shape> {
        self.shapes.get_mut(id)
    }

    /// Replaces a shape's outline. Text becomes a plain path (its outline
    /// no longer matches the text).
    pub fn set_path(&mut self, id: ShapeId, path: BezPath) {
        if let Some(s) = self.shapes.get_mut(id) {
            if s.image.is_none() {
                s.path = path;
                s.text = None;
                s.rect = None;
            }
        }
    }

    pub fn remove_shape(&mut self, id: ShapeId) -> Option<Shape> {
        self.shapes.remove(id)
    }

    pub fn shapes(&self) -> impl Iterator<Item = (ShapeId, &Shape)> + '_ {
        self.shapes.iter()
    }

    pub fn shape_ids(&self) -> Vec<ShapeId> {
        self.shapes.keys().collect()
    }

    pub fn shapes_on(&self, layer: LayerId) -> impl Iterator<Item = &Shape> + '_ {
        self.shapes.values().filter(move |s| s.layer == layer)
    }

    pub fn shape_count(&self) -> usize {
        self.shapes.len()
    }

    /// Moves shapes to another layer.
    pub fn set_layer(&mut self, ids: &[ShapeId], layer: LayerId) {
        if !self.layers.contains_key(layer) {
            return;
        }
        for &id in ids {
            if let Some(s) = self.shapes.get_mut(id) {
                s.layer = layer;
            }
        }
    }

    /// Applies a transform to the given shapes.
    pub fn transform(&mut self, ids: &[ShapeId], t: Affine) {
        for &id in ids {
            if let Some(s) = self.shapes.get_mut(id) {
                s.apply(t);
            }
        }
    }

    /// Copies shapes, offset by (dx, dy). Returns the new IDs.
    pub fn duplicate(&mut self, ids: &[ShapeId], dx: f64, dy: f64) -> Vec<ShapeId> {
        let t = Affine::translate((dx, dy));
        let copies: Vec<Shape> = ids
            .iter()
            .filter_map(|&id| self.shapes.get(id).cloned())
            .collect();
        // Copies of a group form a new group of their own.
        let mut groups = std::collections::HashMap::new();
        let mut next = self.next_group();
        copies
            .into_iter()
            .map(|mut s| {
                s.apply(t);
                s.group = s.group.map(|g| {
                    *groups.entry(g).or_insert_with(|| {
                        next += 1;
                        next - 1
                    })
                });
                self.shapes.insert(s)
            })
            .collect()
    }

    /// Copies of shapes with their layers, for the clipboard.
    pub fn copy_out(&self, ids: &[ShapeId]) -> Vec<(Shape, Layer)> {
        ids.iter()
            .filter_map(|&id| {
                let s = self.shapes.get(id)?;
                Some((s.clone(), self.layers.get(s.layer)?.clone()))
            })
            .collect()
    }

    /// Puts copied shapes in, moved by (dx, dy). A layer of the same colour
    /// is used if there is one; otherwise the copied layer comes too.
    /// Groups among them become new groups.
    pub fn paste(&mut self, items: &[(Shape, Layer)], dx: f64, dy: f64) -> Vec<ShapeId> {
        let t = Affine::translate((dx, dy));
        let mut groups = std::collections::HashMap::new();
        let mut next = self.next_group();
        items
            .iter()
            .map(|(shape, layer)| {
                let id = match self.layers.iter().find(|(_, l)| l.color == layer.color) {
                    Some((id, _)) => id,
                    None => self.add_layer(layer.clone()),
                };
                let mut s = shape.clone();
                s.layer = id;
                s.apply(t);
                s.group = s.group.map(|g| {
                    *groups.entry(g).or_insert_with(|| {
                        next += 1;
                        next - 1
                    })
                });
                self.shapes.insert(s)
            })
            .collect()
    }

    /// Bounding box of all shapes, or `None` for an empty document.
    pub fn bounds(&self) -> Option<Rect> {
        self.bounds_of(&self.shape_ids())
    }

    /// Bounding box of the given shapes.
    pub fn bounds_of(&self, ids: &[ShapeId]) -> Option<Rect> {
        ids.iter()
            .filter_map(|&id| self.shapes.get(id))
            .map(|s| s.path.bounding_box())
            .reduce(|a, b| a.union(b))
    }

    /// Bounding box of the shapes that will be sent to the machine.
    pub fn output_bounds(&self) -> Option<Rect> {
        self.shapes
            .values()
            .filter(|s| self.layers.get(s.layer).is_some_and(|l| l.enabled))
            .map(|s| s.path.bounding_box())
            .reduce(|a, b| a.union(b))
    }

    /// Moves every shape by (dx, dy) millimetres.
    pub fn translate_all(&mut self, dx: f64, dy: f64) {
        let ids = self.shape_ids();
        self.transform(&ids, Affine::translate((dx, dy)));
    }

    // ---- files --------------------------------------------------------

    /// Serializes to the `.olp` JSON format.
    pub fn to_json(&self) -> Result<String, DocError> {
        Ok(serde_json::to_string_pretty(self)?)
    }

    pub fn from_json(text: &str) -> Result<Self, DocError> {
        let doc: Document = serde_json::from_str(text)?;
        if doc.version > FILE_FORMAT_VERSION {
            return Err(DocError::TooNew(doc.version));
        }
        Ok(doc)
    }
}

/// Basic shapes.
pub mod primitives {
    use kurbo::{BezPath, Ellipse, Rect, Shape};

    pub fn rect(r: Rect) -> BezPath {
        r.abs().to_path(0.01)
    }

    pub fn ellipse(r: Rect) -> BezPath {
        Ellipse::from_rect(r.abs()).to_path(1e-4)
    }
}

/// Snapshot-based undo/redo.
///
/// Call [`History::checkpoint`] *before* each change. Designs are small,
/// so whole-document snapshots are simple and fast enough for now.
#[derive(Debug, Default)]
pub struct History {
    undo: Vec<Document>,
    redo: Vec<Document>,
    /// Most undo steps kept (0: the default, 200).
    pub limit: usize,
}

impl History {
    const LIMIT: usize = 200;

    pub fn checkpoint(&mut self, doc: &Document) {
        self.undo.push(doc.clone());
        let limit = if self.limit == 0 {
            Self::LIMIT
        } else {
            self.limit
        };
        while self.undo.len() > limit {
            self.undo.remove(0);
        }
        self.redo.clear();
    }

    pub fn undo(&mut self, doc: &mut Document) -> bool {
        match self.undo.pop() {
            Some(prev) => {
                self.redo.push(std::mem::replace(doc, prev));
                true
            }
            None => false,
        }
    }

    pub fn redo(&mut self, doc: &mut Document) -> bool {
        match self.redo.pop() {
            Some(next) => {
                self.undo.push(std::mem::replace(doc, next));
                true
            }
            None => false,
        }
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    pub fn clear(&mut self) {
        self.undo.clear();
        self.redo.clear();
    }
}

/// Distance from `p` to the outline of `path`, and whether `p` is inside it
/// (even-odd rule). Used for picking shapes with the mouse.
pub fn hit_test(path: &BezPath, p: Point, tolerance: f64) -> (f64, bool) {
    let mut best = f64::INFINITY;
    let mut crossings = 0;
    let mut start = Point::ORIGIN;
    let mut last = Point::ORIGIN;
    let seg = |a: Point, b: Point, best: &mut f64, crossings: &mut i32| {
        *best = best.min(dist_to_segment(p, a, b));
        if (a.y > p.y) != (b.y > p.y) {
            let x = a.x + (p.y - a.y) / (b.y - a.y) * (b.x - a.x);
            if x > p.x {
                *crossings += 1;
            }
        }
    };
    kurbo::flatten(path.iter(), tolerance, |el| match el {
        kurbo::PathEl::MoveTo(q) => {
            if last != start {
                seg(last, start, &mut best, &mut crossings);
            }
            start = q;
            last = q;
        }
        kurbo::PathEl::LineTo(q) => {
            seg(last, q, &mut best, &mut crossings);
            last = q;
        }
        kurbo::PathEl::ClosePath => {
            seg(last, start, &mut best, &mut crossings);
            last = start;
        }
        _ => {}
    });
    (best, crossings % 2 == 1)
}

fn dist_to_segment(p: Point, a: Point, b: Point) -> f64 {
    let ab = b - a;
    let len2 = ab.hypot2();
    if len2 == 0.0 {
        return p.distance(a);
    }
    let t = ((p - a).dot(ab) / len2).clamp(0.0, 1.0);
    p.distance(a + ab * t)
}

#[cfg(test)]
mod tests {

    #[test]
    fn groups_select_and_copy_together() {
        let mut d = Document::new();
        let l = d.layer_for_color(PALETTE[0]);
        let a = d
            .add_shape(l, primitives::rect(Rect::new(0.0, 0.0, 1.0, 1.0)))
            .unwrap();
        let b = d
            .add_shape(l, primitives::rect(Rect::new(2.0, 0.0, 3.0, 1.0)))
            .unwrap();
        let c = d
            .add_shape(l, primitives::rect(Rect::new(4.0, 0.0, 5.0, 1.0)))
            .unwrap();
        assert_eq!(d.with_groups(&[a]), vec![a]);
        let g = d.group(&[a, b]);
        let mut got = d.with_groups(&[b]);
        got.sort();
        let mut want = vec![a, b];
        want.sort();
        assert_eq!(got, want);
        assert_eq!(d.with_groups(&[c]), vec![c]);
        let copies = d.duplicate(&[a, b], 10.0, 0.0);
        let cg = d.shape(copies[0]).unwrap().group.unwrap();
        assert_ne!(cg, g, "copies get their own group");
        assert_eq!(d.shape(copies[1]).unwrap().group, Some(cg));
        d.ungroup(&[a, b]);
        assert_eq!(d.with_groups(&[a]), vec![a]);
    }

    use super::*;

    fn square(size: f64) -> BezPath {
        primitives::rect(Rect::new(0.0, 0.0, size, size))
    }

    #[test]
    fn layers_keep_run_order_and_can_move() {
        let mut doc = Document::new();
        let a = doc.add_layer(Layer::new(PALETTE[0]));
        let b = doc.add_layer(Layer::new(PALETTE[1]));
        assert_eq!(
            doc.layers().map(|(id, _)| id).collect::<Vec<_>>(),
            vec![a, b]
        );
        doc.move_layer(b, true);
        assert_eq!(
            doc.layers().map(|(id, _)| id).collect::<Vec<_>>(),
            vec![b, a]
        );
        doc.move_layer(b, true); // already first: no change
        assert_eq!(doc.layers().next().unwrap().0, b);
    }

    #[test]
    fn layer_for_color_reuses_layers() {
        let mut doc = Document::new();
        let a = doc.layer_for_color(PALETTE[2]);
        let b = doc.layer_for_color(PALETTE[2]);
        assert_eq!(a, b);
        assert_eq!(doc.layer(a).unwrap().name, "C03");
    }

    #[test]
    fn bounds_cover_all_shapes() {
        let mut doc = Document::new();
        let l = doc.layer_for_color(PALETTE[0]);
        doc.add_shape(l, square(10.0)).unwrap();
        let far = doc.add_shape(l, square(5.0)).unwrap();
        doc.transform(&[far], Affine::translate((20.0, 30.0)));
        assert_eq!(doc.bounds(), Some(Rect::new(0.0, 0.0, 25.0, 35.0)));
    }

    #[test]
    fn disabled_layers_are_left_out_of_output_bounds() {
        let mut doc = Document::new();
        let a = doc.layer_for_color(PALETTE[0]);
        let b = doc.layer_for_color(PALETTE[1]);
        doc.add_shape(a, square(10.0)).unwrap();
        let s = doc.add_shape(b, square(10.0)).unwrap();
        doc.transform(&[s], Affine::translate((100.0, 0.0)));
        doc.layer_mut(b).unwrap().enabled = false;
        assert_eq!(doc.output_bounds(), Some(Rect::new(0.0, 0.0, 10.0, 10.0)));
    }

    #[test]
    fn undo_and_redo() {
        let mut doc = Document::new();
        let mut h = History::default();
        let l = doc.layer_for_color(PALETTE[0]);
        h.checkpoint(&doc);
        doc.add_shape(l, square(10.0)).unwrap();
        assert_eq!(doc.shape_count(), 1);
        assert!(h.undo(&mut doc));
        assert_eq!(doc.shape_count(), 0);
        assert!(h.redo(&mut doc));
        assert_eq!(doc.shape_count(), 1);
        assert!(!h.redo(&mut doc));
    }

    #[test]
    fn duplicate_offsets_copies() {
        let mut doc = Document::new();
        let l = doc.layer_for_color(PALETTE[0]);
        let s = doc.add_shape(l, square(10.0)).unwrap();
        let copies = doc.duplicate(&[s], 5.0, 5.0);
        assert_eq!(doc.shape_count(), 2);
        assert_eq!(
            doc.bounds_of(&copies),
            Some(Rect::new(5.0, 5.0, 15.0, 15.0))
        );
    }

    #[test]
    fn paste_into_another_document() {
        let mut a = Document::new();
        let l = a.layer_for_color(PALETTE[2]);
        let s1 = a.add_shape(l, square(10.0)).unwrap();
        let s2 = a.add_shape(l, square(4.0)).unwrap();
        a.group(&[s1, s2]);
        let items = a.copy_out(&[s1, s2]);
        let mut b = Document::new();
        let ids = b.paste(&items, 20.0, 0.0);
        assert_eq!(b.shape_count(), 2);
        assert_eq!(b.bounds_of(&ids), Some(Rect::new(20.0, 0.0, 30.0, 10.0)));
        // The layer came along, and the pasted shapes are a group again.
        let sh = b.shape(ids[0]).unwrap();
        assert_eq!(b.layer(sh.layer).unwrap().color, PALETTE[2]);
        assert!(sh.group.is_some() && sh.group == b.shape(ids[1]).unwrap().group);
        let first = sh.group;
        // Pasting again in the same document makes a separate group.
        let again = b.paste(&items, 40.0, 0.0);
        assert_ne!(b.shape(again[0]).unwrap().group, first);
    }

    #[test]
    fn hit_test_outline_and_inside() {
        let p = square(10.0);
        let (d, inside) = hit_test(&p, Point::new(5.0, 5.0), 0.01);
        assert!(inside);
        assert!((d - 5.0).abs() < 1e-9);
        let (d, inside) = hit_test(&p, Point::new(10.2, 5.0), 0.01);
        assert!(!inside);
        assert!((d - 0.2).abs() < 1e-9);
    }

    #[test]
    fn images_survive_save_and_load() {
        let mut doc = Document::new();
        let l = doc.layer_for_color(PALETTE[0]);
        let img = ImageData::new(3, 2, vec![0, 50, 100, 150, 200, 250]);
        let id = doc
            .add_image(l, Rect::new(0.0, 0.0, 30.0, 20.0), img.clone())
            .unwrap();
        doc.transform(&[id], Affine::translate((5.0, 5.0)));
        let back = Document::from_json(&doc.to_json().unwrap()).unwrap();
        let s = back.shapes().next().unwrap().1;
        assert_eq!(s.image.as_ref(), Some(&img));
        assert_eq!(s.image_rect(), Some(Rect::new(5.0, 5.0, 35.0, 25.0)));
    }

    #[test]
    fn json_round_trip() {
        let mut doc = Document::new();
        let l = doc.layer_for_color(PALETTE[0]);
        doc.add_shape(l, square(10.0)).unwrap();
        let back = Document::from_json(&doc.to_json().unwrap()).unwrap();
        assert_eq!(back.shape_count(), 1);
        assert_eq!(back.bounds(), doc.bounds());
    }

    #[test]
    fn settings_are_clamped() {
        let s = CutSettings {
            speed_mm_min: -5.0,
            power_pct: 150.0,
            passes: 0,
            interval_mm: 0.0,
        }
        .sanitized();
        assert_eq!(s.power_pct, 100.0);
        assert_eq!(s.passes, 1);
        assert!(s.speed_mm_min > 0.0);
        assert!(s.interval_mm > 0.0);
    }
}

#[cfg(test)]
mod rect_tests {
    use super::*;

    #[test]
    fn rounded_rect_keeps_its_radius_through_moves_and_scales() {
        let mut d = Document::default();
        let l = d.layer_for_color([255, 0, 0]);
        let id = d
            .add_rect(l, RectData::new(Rect::new(10.0, 20.0, 50.0, 40.0), 5.0))
            .unwrap();
        let b = d.shape(id).unwrap().path.bounding_box();
        assert!((b.x0 - 10.0).abs() < 1e-6 && (b.y1 - 40.0).abs() < 1e-6);
        // Twice as wide: the corners stay 5 mm.
        let s = d.shapes.get_mut(id).unwrap();
        s.apply(
            Affine::translate((10.0, 20.0))
                * Affine::scale_non_uniform(2.0, 1.0)
                * Affine::translate((-10.0, -20.0)),
        );
        let r = s.rect.clone().unwrap();
        assert!((r.w - 80.0).abs() < 1e-9 && (r.h - 20.0).abs() < 1e-9 && r.radius == 5.0);
        // Rotating keeps it editable; a radius too big is clamped.
        s.apply(Affine::rotate(0.5));
        assert!(s.rect.is_some());
        let mut big = s.rect.clone().unwrap();
        big.radius = 50.0;
        d.set_rect(id, big);
        assert!(d.shape(id).unwrap().path.area().abs() > 0.0);
        // Skewing turns it into a plain outline.
        let s = d.shapes.get_mut(id).unwrap();
        s.apply(Affine::new([1.0, 0.0, 0.5, 1.0, 0.0, 0.0]));
        assert!(s.rect.is_none());
        // Editing nodes does too.
        let id2 = d
            .add_rect(l, RectData::new(Rect::new(0.0, 0.0, 5.0, 5.0), 1.0))
            .unwrap();
        d.set_path(id2, primitives::rect(Rect::new(0.0, 0.0, 1.0, 1.0)));
        assert!(d.shape(id2).unwrap().rect.is_none());
    }
}
