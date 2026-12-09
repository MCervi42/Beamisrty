// SPDX-License-Identifier: AGPL-3.0-or-later
//! Text: editable text shapes, outlines from system fonts (TrueType and
//! OpenType, via `skrifa`) or the built-in single-line font, and a system
//! font finder.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use kurbo::{Affine, BezPath, Point};
use serde::{Deserialize, Serialize};
use skrifa::instance::{LocationRef, Size};
use skrifa::outline::{DrawSettings, OutlinePen};
use skrifa::raw::FileRef;
use skrifa::string::StringId;
use skrifa::{FontRef, MetadataProvider};

/// Name of the built-in single-stroke font: fast to score, no fill.
pub const SINGLE_LINE: &str = "Beamistry Single Line";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum TextAlign {
    #[default]
    Left,
    Center,
    Right,
}

/// An editable text shape. The outline is rebuilt from this when it changes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TextData {
    pub content: String,
    /// Font family, or [`SINGLE_LINE`].
    pub family: String,
    /// Style within the family, e.g. "Regular", "Bold".
    pub style: String,
    /// Height of capital letters, mm.
    pub height_mm: f64,
    /// Extra space between letters, mm (negative tightens).
    pub letter_spacing_mm: f64,
    /// Distance between lines as a multiple of the height.
    pub line_spacing: f64,
    pub align: TextAlign,
    /// Placement: maps the text's own coordinates (baseline of the first
    /// line at 0,0, mm, Y up) onto the bed. Kept in step with moves, scales
    /// and rotations of the shape.
    pub transform: [f64; 6],
}

impl Default for TextData {
    fn default() -> Self {
        Self {
            content: "Text".into(),
            family: SINGLE_LINE.into(),
            style: "Regular".into(),
            height_mm: 10.0,
            letter_spacing_mm: 0.0,
            line_spacing: 1.6,
            align: TextAlign::Left,
            transform: Affine::IDENTITY.as_coeffs(),
        }
    }
}

impl TextData {
    pub fn affine(&self) -> Affine {
        Affine::new(self.transform)
    }
}

/// Font file bytes, shared.
#[derive(Clone)]
pub struct FontBytes {
    pub data: Arc<Vec<u8>>,
    /// Face index inside a collection (.ttc).
    pub index: u32,
}

/// The outline for `t`, placed with its transform. With `font` = `None` (or
/// a font that can't be read) the built-in single-line font is used.
pub fn outline(t: &TextData, font: Option<&FontBytes>) -> BezPath {
    let local = match font.and_then(|f| FontRef::from_index(&f.data, f.index).ok()) {
        Some(face) => outline_face(t, &face),
        None => outline_single_line(t),
    };
    let mut p = local;
    p.apply_affine(t.affine());
    p
}

fn lines(t: &TextData) -> impl Iterator<Item = (usize, &str)> {
    t.content.lines().enumerate()
}

fn line_shift(align: TextAlign, width: f64) -> f64 {
    match align {
        TextAlign::Left => 0.0,
        TextAlign::Center => -width / 2.0,
        TextAlign::Right => -width,
    }
}

fn outline_single_line(t: &TextData) -> BezPath {
    let h = t.height_mm.max(0.1);
    let mut out = BezPath::new();
    for (i, line) in lines(t) {
        let n = line.chars().count();
        let w = crate::font::text_width(line, h) + t.letter_spacing_mm * n.saturating_sub(1) as f64;
        let x0 = line_shift(t.align, w);
        let y = -(i as f64) * h * t.line_spacing;
        // Letter spacing: place each character on its own.
        let advance = crate::font::text_width("00", h) - crate::font::text_width("0", h);
        for (k, c) in line.chars().enumerate() {
            let x = x0 + k as f64 * (advance + t.letter_spacing_mm);
            let g = crate::font::text_path(&c.to_string(), Point::new(x, y), h);
            out.extend(g.elements().iter().copied());
        }
    }
    out
}

struct Builder<'a> {
    path: &'a mut BezPath,
    scale: f64,
    dx: f64,
    dy: f64,
}

impl Builder<'_> {
    fn p(&self, x: f32, y: f32) -> Point {
        Point::new(
            self.dx + x as f64 * self.scale,
            self.dy + y as f64 * self.scale,
        )
    }
}

impl OutlinePen for Builder<'_> {
    fn move_to(&mut self, x: f32, y: f32) {
        let p = self.p(x, y);
        self.path.move_to(p);
    }
    fn line_to(&mut self, x: f32, y: f32) {
        let p = self.p(x, y);
        self.path.line_to(p);
    }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        let (a, b) = (self.p(x1, y1), self.p(x, y));
        self.path.quad_to(a, b);
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        let (a, b, c) = (self.p(x1, y1), self.p(x2, y2), self.p(x, y));
        self.path.curve_to(a, b, c);
    }
    fn close(&mut self) {
        self.path.close_path();
    }
}

fn outline_face(t: &TextData, face: &FontRef) -> BezPath {
    let loc = LocationRef::default();
    let m = face.metrics(Size::unscaled(), loc);
    let upem = m.units_per_em.max(1) as f64;
    let cap = m
        .cap_height
        .filter(|c| *c > 0.0)
        .map_or(upem * 0.7, |c| c as f64);
    let scale = t.height_mm.max(0.1) / cap;
    let charmap = face.charmap();
    let gm = face.glyph_metrics(Size::unscaled(), loc);
    let glyphs = face.outline_glyphs();
    let space = charmap
        .map(' ')
        .and_then(|g| gm.advance_width(g))
        .map_or(upem * 0.3, |a| a as f64);
    let advance = |c: char| -> (Option<skrifa::GlyphId>, f64) {
        match charmap.map(c) {
            Some(g) => (Some(g), gm.advance_width(g).map_or(space, |a| a as f64)),
            None => (None, space),
        }
    };
    let mut out = BezPath::new();
    for (i, line) in lines(t) {
        let n = line.chars().count();
        let width: f64 = line.chars().map(|c| advance(c).1 * scale).sum::<f64>()
            + t.letter_spacing_mm * n.saturating_sub(1) as f64;
        let mut x = line_shift(t.align, width);
        let y = -(i as f64) * t.height_mm * t.line_spacing;
        for c in line.chars() {
            let (g, adv) = advance(c);
            if let Some(glyph) = g.and_then(|g| glyphs.get(g)) {
                let mut b = Builder {
                    path: &mut out,
                    scale,
                    dx: x,
                    dy: y,
                };
                let _ = glyph.draw(DrawSettings::unhinted(Size::unscaled(), loc), &mut b);
            }
            x += adv * scale + t.letter_spacing_mm;
        }
    }
    out
}

/// One face of an installed font.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FontFace {
    pub family: String,
    pub style: String,
    pub path: PathBuf,
    pub index: u32,
}

/// Folders where fonts are installed on this computer.
pub fn font_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    let home = std::env::var_os("HOME").map(PathBuf::from);
    if cfg!(target_os = "macos") {
        dirs.push(PathBuf::from("/System/Library/Fonts"));
        dirs.push(PathBuf::from("/Library/Fonts"));
        if let Some(h) = &home {
            dirs.push(h.join("Library/Fonts"));
        }
    } else if cfg!(windows) {
        let windir = std::env::var_os("WINDIR").map_or(PathBuf::from("C:\\Windows"), PathBuf::from);
        dirs.push(windir.join("Fonts"));
        if let Some(local) = std::env::var_os("LOCALAPPDATA") {
            dirs.push(PathBuf::from(local).join("Microsoft\\Windows\\Fonts"));
        }
    } else {
        dirs.push(PathBuf::from("/usr/share/fonts"));
        dirs.push(PathBuf::from("/usr/local/share/fonts"));
        if let Some(h) = &home {
            dirs.push(h.join(".local/share/fonts"));
            dirs.push(h.join(".fonts"));
        }
    }
    dirs
}

fn name_of(face: &FontRef, id: StringId) -> Option<String> {
    face.localized_strings(id)
        .english_or_first()
        .map(|s| s.to_string())
        .filter(|s| !s.is_empty())
}

/// Reads the family and style names of every face in one font file.
pub fn faces_in(path: &Path) -> Vec<FontFace> {
    let Ok(data) = std::fs::read(path) else {
        return Vec::new();
    };
    let Ok(file) = FileRef::new(&data) else {
        return Vec::new();
    };
    file.fonts()
        .enumerate()
        .filter_map(|(index, face)| {
            let face = face.ok()?;
            // Typographic names first, then the legacy ones.
            let family = name_of(&face, StringId::TYPOGRAPHIC_FAMILY_NAME)
                .or_else(|| name_of(&face, StringId::FAMILY_NAME))?;
            let style = name_of(&face, StringId::TYPOGRAPHIC_SUBFAMILY_NAME)
                .or_else(|| name_of(&face, StringId::SUBFAMILY_NAME))
                .unwrap_or_else(|| "Regular".into());
            if family.starts_with('.') {
                return None; // hidden system faces on macOS
            }
            Some(FontFace {
                family,
                style,
                path: path.to_path_buf(),
                index: index as u32,
            })
        })
        .collect()
}

/// Every installed font face, sorted by family then style. Can take a
/// second or two: call it off the UI thread.
pub fn system_fonts() -> Vec<FontFace> {
    let mut out = Vec::new();
    let mut stack: Vec<(PathBuf, u32)> = font_dirs().into_iter().map(|d| (d, 0)).collect();
    while let Some((dir, depth)) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for e in entries.flatten() {
            let p = e.path();
            if p.is_dir() {
                if depth < 4 {
                    stack.push((p, depth + 1));
                }
                continue;
            }
            let ext = p
                .extension()
                .map(|e| e.to_string_lossy().to_lowercase())
                .unwrap_or_default();
            if matches!(ext.as_str(), "ttf" | "otf" | "ttc" | "otc") {
                out.extend(faces_in(&p));
            }
        }
    }
    out.sort_by(|a, b| {
        (a.family.to_lowercase(), style_rank(&a.style), &a.style).cmp(&(
            b.family.to_lowercase(),
            style_rank(&b.style),
            &b.style,
        ))
    });
    out.dedup_by(|a, b| a.family == b.family && a.style == b.style);
    out
}

/// Regular first, then bold, italic and the rest.
fn style_rank(style: &str) -> u8 {
    match style.to_lowercase().as_str() {
        "regular" | "book" | "roman" | "normal" => 0,
        "medium" => 1,
        "bold" => 2,
        "italic" | "oblique" => 3,
        "bold italic" | "bold oblique" => 4,
        _ => 5,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kurbo::Shape;

    #[test]
    fn single_line_text_has_height_alignment_and_lines() {
        let t = TextData {
            content: "AB\nC".into(),
            height_mm: 6.0,
            ..Default::default()
        };
        let p = outline(&t, None);
        let b = p.bounding_box();
        assert!((b.y1 - 6.0).abs() < 1e-6, "{b:?}");
        assert!(b.y0 < -6.0, "second line below the first: {b:?}");
        let centred = outline(
            &TextData {
                content: "AB".into(),
                align: TextAlign::Center,
                ..Default::default()
            },
            None,
        )
        .bounding_box();
        assert!((centred.x0 + centred.x1).abs() < 0.5, "{centred:?}");
    }

    #[test]
    fn transform_places_the_text() {
        let t = TextData {
            transform: Affine::translate((100.0, 50.0)).as_coeffs(),
            ..Default::default()
        };
        let b = outline(&t, None).bounding_box();
        assert!(b.x0 >= 100.0 && b.y0 >= 50.0 - 1e-9, "{b:?}");
    }

    #[test]
    fn system_font_outlines_when_one_is_installed() {
        // Uses whatever font the test machine has; skips when there is none.
        let Some(f) = system_fonts().into_iter().next() else {
            return;
        };
        let data = std::fs::read(&f.path).unwrap();
        let bytes = FontBytes {
            data: Arc::new(data),
            index: f.index,
        };
        let t = TextData {
            content: "Hi".into(),
            family: f.family.clone(),
            height_mm: 10.0,
            ..Default::default()
        };
        let p = outline(&t, Some(&bytes));
        let b = p.bounding_box();
        assert!(b.height() > 5.0 && b.height() < 20.0, "{} {b:?}", f.family);
    }
}
