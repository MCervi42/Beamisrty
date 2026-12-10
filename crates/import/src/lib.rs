// SPDX-License-Identifier: AGPL-3.0-or-later
//! Importers: SVG, DXF, HPGL, G-code, STL and bitmaps.

use beamistry_core::{Document, PALETTE};
use kurbo::{BezPath, Point};
use usvg::tiny_skia_path::PathSegment;

/// SVG user units are CSS pixels at 96 per inch.
const MM_PER_PX: f64 = 25.4 / 96.0;

mod dxf;
mod gcode;
mod hpgl;
pub mod stl;
pub use dxf::import_dxf;
pub use gcode::import_gcode;
pub use hpgl::import_hpgl;

#[derive(Debug, thiserror::Error)]
pub enum ImportError {
    #[error("could not read SVG: {0}")]
    Svg(#[from] usvg::Error),
    #[error("could not read image: {0}")]
    Image(#[from] image::ImageError),
    #[error("the file contains no paths to import")]
    Empty,
    #[error("{0}")]
    Other(String),
}

/// Largest image side kept, in pixels. Bigger images are scaled down: a
/// laser can't resolve more detail than this at sensible sizes.
const MAX_SIDE: u32 = 2400;

/// Decodes a PNG, JPEG, BMP or GIF into grayscale. Returns the pixels and a
/// suggested size in mm (0.1 mm per pixel, i.e. 254 dpi, before scaling).
pub fn import_image(data: &[u8]) -> Result<(beamistry_core::ImageData, f64, f64), ImportError> {
    let img = image::load_from_memory(data)?;
    // Transparent pixels count as white (not burned).
    let rgba = img.to_rgba8();
    let (mut w, mut h) = rgba.dimensions();
    let mut gray: Vec<u8> = rgba
        .pixels()
        .map(|p| {
            let [r, g, b, a] = p.0;
            let l = 0.299 * r as f64 + 0.587 * g as f64 + 0.114 * b as f64;
            let a = a as f64 / 255.0;
            (l * a + 255.0 * (1.0 - a)).round() as u8
        })
        .collect();
    let (mm_w, mm_h) = (w as f64 * 0.1, h as f64 * 0.1);
    if w.max(h) > MAX_SIDE {
        let k = MAX_SIDE as f64 / w.max(h) as f64;
        let (nw, nh) = (
            ((w as f64 * k).round() as u32).max(1),
            ((h as f64 * k).round() as u32).max(1),
        );
        let src = image::GrayImage::from_raw(w, h, gray).expect("size matches");
        let small = image::imageops::resize(&src, nw, nh, image::imageops::FilterType::Triangle);
        gray = small.into_raw();
        w = nw;
        h = nh;
    }
    Ok((beamistry_core::ImageData::new(w, h, gray), mm_w, mm_h))
}

/// Imports an SVG. Each shape goes to the layer of the palette colour nearest
/// its stroke colour (fill colour for shapes with no stroke).
///
/// Coordinates are converted to millimetres with Y up, so the SVG's
/// bottom-left corner lands at the origin.
///
/// Text is only imported if it was converted to paths in the drawing app;
/// font loading comes later.
pub fn import_svg(data: &[u8]) -> Result<Document, ImportError> {
    let tree = usvg::Tree::from_data(data, &usvg::Options::default())?;
    let height_mm = tree.size().height() as f64 * MM_PER_PX;

    let mut paths: Vec<([u8; 3], BezPath)> = Vec::new();
    collect(tree.root(), height_mm, &mut paths);
    if paths.is_empty() {
        return Err(ImportError::Empty);
    }

    let mut doc = Document::new();
    for (color, path) in paths {
        let layer = doc.layer_for_color(nearest_palette(color));
        doc.add_shape(layer, path).expect("layer was just created");
    }
    Ok(doc)
}

fn collect(group: &usvg::Group, height_mm: f64, out: &mut Vec<([u8; 3], BezPath)>) {
    for node in group.children() {
        match node {
            usvg::Node::Group(g) => collect(g, height_mm, out),
            usvg::Node::Path(p) => {
                if !p.is_visible() {
                    continue;
                }
                let paint = p
                    .stroke()
                    .map(|s| s.paint())
                    .or_else(|| p.fill().map(|f| f.paint()));
                let color = match paint {
                    Some(usvg::Paint::Color(c)) => [c.red, c.green, c.blue],
                    _ => [0, 0, 0],
                };
                let Some(abs) = p.data().clone().transform(p.abs_transform()) else {
                    continue;
                };
                let path = to_bezpath(&abs, height_mm);
                if !path.elements().is_empty() {
                    out.push((color, path));
                }
            }
            usvg::Node::Text(t) => collect(t.flattened(), height_mm, out),
            usvg::Node::Image(_) => {} // bitmaps arrive in Phase 1
        }
    }
}

/// The palette colour closest to `c` (squared RGB distance).
pub fn nearest_palette(c: [u8; 3]) -> [u8; 3] {
    *PALETTE
        .iter()
        .min_by_key(|p| {
            (0..3)
                .map(|i| (p[i] as i32 - c[i] as i32).pow(2))
                .sum::<i32>()
        })
        .expect("palette is not empty")
}

fn to_bezpath(src: &usvg::tiny_skia_path::Path, height_mm: f64) -> BezPath {
    let pt = |p: usvg::tiny_skia_path::Point| {
        Point::new(p.x as f64 * MM_PER_PX, height_mm - p.y as f64 * MM_PER_PX)
    };
    let mut out = BezPath::new();
    for seg in src.segments() {
        match seg {
            PathSegment::MoveTo(p) => out.move_to(pt(p)),
            PathSegment::LineTo(p) => out.line_to(pt(p)),
            PathSegment::QuadTo(a, p) => out.quad_to(pt(a), pt(p)),
            PathSegment::CubicTo(a, b, p) => out.curve_to(pt(a), pt(b), pt(p)),
            PathSegment::Close => out.close_path(),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const SQUARE_MM: &str = r##"<svg xmlns="http://www.w3.org/2000/svg"
        width="100mm" height="50mm" viewBox="0 0 100 50">
        <rect x="10" y="10" width="20" height="20" fill="none" stroke="#ff0000"/>
        <circle cx="70" cy="25" r="10" fill="none" stroke="#0000ff"/>
      </svg>"##;

    #[test]
    fn converts_to_mm_with_y_up() {
        let doc = import_svg(SQUARE_MM.as_bytes()).unwrap();
        let b = doc.bounds().unwrap();
        // The rect spans y=10..30 from the top of a 50 mm page,
        // which is y=20..40 measured up from the bottom.
        assert!((b.x0 - 10.0).abs() < 0.01, "{b:?}");
        assert!((b.y0 - 15.0).abs() < 0.01, "{b:?}"); // circle bottom: 50-35
        assert!((b.x1 - 80.0).abs() < 0.01, "{b:?}");
        assert!((b.y1 - 40.0).abs() < 0.01, "{b:?}");
    }

    #[test]
    fn groups_layers_by_colour() {
        let doc = import_svg(SQUARE_MM.as_bytes()).unwrap();
        let colors: Vec<_> = doc.layers().map(|(_, l)| l.color).collect();
        assert_eq!(colors.len(), 2);
        assert!(colors.contains(&nearest_palette([255, 0, 0])));
        assert!(colors.contains(&nearest_palette([0, 0, 255])));
        assert_ne!(nearest_palette([255, 0, 0]), nearest_palette([0, 0, 255]));
    }

    #[test]
    fn png_import_with_transparency() {
        let mut img = image::RgbaImage::new(4, 2);
        img.put_pixel(0, 0, image::Rgba([0, 0, 0, 255])); // black
        img.put_pixel(1, 0, image::Rgba([0, 0, 0, 0])); // transparent: white
        let mut buf = Vec::new();
        image::DynamicImage::ImageRgba8(img)
            .write_to(&mut std::io::Cursor::new(&mut buf), image::ImageFormat::Png)
            .unwrap();
        let (data, w, h) = import_image(&buf).unwrap();
        assert_eq!((data.width, data.height), (4, 2));
        assert_eq!(data.gray[0], 0);
        assert_eq!(data.gray[1], 255);
        assert!((w - 0.4).abs() < 1e-9 && (h - 0.2).abs() < 1e-9);
    }

    #[test]
    fn empty_svg_is_an_error() {
        let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10"/>"#;
        assert!(matches!(
            import_svg(svg.as_bytes()),
            Err(ImportError::Empty)
        ));
    }
}
