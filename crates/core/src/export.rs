// SPDX-License-Identifier: AGPL-3.0-or-later
//! Saving designs for other programs: SVG (Inkscape, browsers, other laser
//! software) and DXF (CAD). Vectors only; images are left out.

use std::fmt::Write as _;

use crate::{geom, Document, LayerMode};

/// What an export left out.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Skipped {
    pub images: usize,
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// The design as SVG, in millimetres. Each layer is a group named after it;
/// Line layers are outlines in the layer colour, Fill layers are filled.
/// `bed` sets the page size (width, height); otherwise the page fits the
/// design.
pub fn to_svg(doc: &Document, bed: Option<(f64, f64)>) -> (String, Skipped) {
    let mut skipped = Skipped::default();
    let b = doc.bounds().unwrap_or_default();
    let (x0, y0, w, h) = match bed {
        Some((w, h)) => (0.0, 0.0, w, h),
        None => (b.x0, b.y0, b.width().max(1.0), b.height().max(1.0)),
    };
    let mut s = String::new();
    let _ = writeln!(s, r#"<?xml version="1.0" encoding="UTF-8"?>"#);
    let _ = writeln!(
        s,
        r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:inkscape="http://www.inkscape.org/namespaces/inkscape" width="{w}mm" height="{h}mm" viewBox="0 0 {w} {h}">"#
    );
    let _ = writeln!(s, "  <!-- Made with Beamistry. 1 unit = 1 mm. -->");
    // SVG's Y goes down; the bed's goes up.
    let _ = writeln!(
        s,
        r#"  <g transform="matrix(1 0 0 -1 {} {})">"#,
        0.0 - x0,
        h + y0
    );
    for (id, layer) in doc.layers() {
        let shapes: Vec<_> = doc.shapes_on(id).collect();
        if shapes.is_empty() {
            continue;
        }
        let [r, g, bl] = layer.color;
        let color = format!("#{r:02x}{g:02x}{bl:02x}");
        let style = match layer.mode {
            LayerMode::Line => format!("fill:none;stroke:{color};stroke-width:0.1"),
            LayerMode::Fill => format!("fill:{color};fill-rule:evenodd;stroke:none"),
        };
        let _ = writeln!(
            s,
            r#"    <g id="{}" inkscape:label="{}" inkscape:groupmode="layer" style="{style}">"#,
            esc(&layer.name),
            esc(&layer.name)
        );
        for sh in shapes {
            if sh.image.is_some() {
                skipped.images += 1;
                continue;
            }
            let _ = writeln!(s, r#"      <path d="{}"/>"#, sh.path.to_svg());
        }
        let _ = writeln!(s, "    </g>");
    }
    let _ = writeln!(s, "  </g>");
    let _ = writeln!(s, "</svg>");
    (s, skipped)
}

/// AutoCAD colour index nearest to an RGB colour (the basic seven).
fn aci([r, g, b]: [u8; 3]) -> u8 {
    const BASIC: [(u8, [u8; 3]); 7] = [
        (1, [255, 0, 0]),
        (2, [255, 255, 0]),
        (3, [0, 255, 0]),
        (4, [0, 255, 255]),
        (5, [0, 0, 255]),
        (6, [255, 0, 255]),
        (7, [0, 0, 0]),
    ];
    BASIC
        .iter()
        .min_by_key(|(_, c)| {
            let d = |a: u8, b: u8| (a as i32 - b as i32).pow(2);
            d(r, c[0]) + d(g, c[1]) + d(b, c[2])
        })
        .map_or(7, |(i, _)| *i)
}

/// Layer names DXF accepts: letters, digits, `-` and `_`.
fn dxf_name(s: &str) -> String {
    let n: String = s
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    if n.is_empty() {
        "0".into()
    } else {
        n
    }
}

/// The design as DXF (R12, millimetres): one polyline per outline or line,
/// on layers named after Beamistry's. Curves become short straight lines.
pub fn to_dxf(doc: &Document) -> (String, Skipped) {
    let mut skipped = Skipped::default();
    let mut s = String::new();
    let mut pair = |code: i32, v: &str| {
        let _ = writeln!(s, "{code}\n{v}");
    };
    pair(0, "SECTION");
    pair(2, "HEADER");
    pair(9, "$ACADVER");
    pair(1, "AC1009");
    pair(9, "$INSUNITS");
    pair(70, "4");
    pair(0, "ENDSEC");
    pair(0, "SECTION");
    pair(2, "TABLES");
    pair(0, "TABLE");
    pair(2, "LAYER");
    let layers: Vec<_> = doc.layers().collect();
    pair(70, &layers.len().to_string());
    for (_, l) in &layers {
        pair(0, "LAYER");
        pair(2, &dxf_name(&l.name));
        pair(70, "0");
        pair(62, &aci(l.color).to_string());
        pair(6, "CONTINUOUS");
    }
    pair(0, "ENDTAB");
    pair(0, "ENDSEC");
    pair(0, "SECTION");
    pair(2, "ENTITIES");
    for (id, l) in &layers {
        let name = dxf_name(&l.name);
        for sh in doc.shapes_on(*id) {
            if sh.image.is_some() {
                skipped.images += 1;
                continue;
            }
            let f = geom::flatten(&sh.path, 0.01);
            let polys = f
                .closed
                .iter()
                .map(|c| (c, true))
                .chain(f.open.iter().map(|c| (c, false)));
            for (pts, closed) in polys {
                pair(0, "POLYLINE");
                pair(8, &name);
                pair(66, "1");
                pair(70, if closed { "1" } else { "0" });
                for p in pts {
                    pair(0, "VERTEX");
                    pair(8, &name);
                    pair(10, &format!("{:.4}", p.x));
                    pair(20, &format!("{:.4}", p.y));
                }
                pair(0, "SEQEND");
                pair(8, &name);
            }
        }
    }
    pair(0, "ENDSEC");
    pair(0, "EOF");
    (s, skipped)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{primitives, PALETTE};
    use kurbo::Rect;

    fn doc() -> Document {
        let mut d = Document::new();
        let l = d.layer_for_color(PALETTE[1]);
        d.add_shape(l, primitives::rect(Rect::new(10.0, 10.0, 30.0, 20.0)))
            .unwrap();
        d
    }

    #[test]
    fn svg_is_in_mm_with_y_flipped() {
        let (s, k) = to_svg(&doc(), Some((100.0, 50.0)));
        assert!(s.contains(r#"width="100mm" height="50mm""#));
        assert!(s.contains("matrix(1 0 0 -1 0 50)"));
        assert!(s.contains("stroke:#dc2626"));
        assert_eq!(k.images, 0);
        let (fit, _) = to_svg(&doc(), None);
        assert!(fit.contains(r#"width="20mm" height="10mm""#), "{fit}");
    }

    #[test]
    fn dxf_has_a_closed_polyline() {
        let (d, _) = to_dxf(&doc());
        assert!(d.contains("POLYLINE") && d.contains("SEQEND") && d.trim_end().ends_with("EOF"));
        assert!(d.contains("70\n1\n"), "closed flag");
        assert_eq!(d.matches("VERTEX").count(), 4);
        let _ = d.lines().count();
        let b = doc().bounds().unwrap();
        assert!(b.area() > 0.0);
    }
}
