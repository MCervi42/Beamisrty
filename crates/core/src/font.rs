// SPDX-License-Identifier: AGPL-3.0-or-later
//! A tiny single-stroke font for labels the laser can score in one pass:
//! test-grid values, titles. Upper-case letters, digits and a few symbols;
//! lower case is drawn as upper case.

use kurbo::{BezPath, Point};

/// Glyphs on a 4 × 6 grid, baseline at 0. Strokes are separated by `;`.
fn glyph(c: char) -> &'static str {
    match c.to_ascii_uppercase() {
        '0' => "1,0 3,0 4,1 4,5 3,6 1,6 0,5 0,1 1,0; 0.5,0.5 3.5,5.5",
        '1' => "1,5 2,6 2,0; 1,0 3,0",
        '2' => "0,5 1,6 3,6 4,5 4,4 0,0 4,0",
        '3' => "0,6 4,6 2,3.5 3,3.5 4,2.5 4,1 3,0 1,0 0,1",
        '4' => "3,0 3,6 0,2 4,2",
        '5' => "4,6 0,6 0,3.5 3,3.5 4,2.5 4,1 3,0 0,0",
        '6' => "4,6 1,6 0,5 0,1 1,0 3,0 4,1 4,2.5 3,3.5 0,3.5",
        '7' => "0,6 4,6 1.5,0",
        '8' => "1,3.5 0,4.5 0,5 1,6 3,6 4,5 4,4.5 3,3.5 1,3.5 0,2.5 0,1 1,0 3,0 4,1 4,2.5 3,3.5",
        '9' => "4,2.5 1,2.5 0,3.5 0,5 1,6 3,6 4,5 4,1 3,0 0,0",
        '.' => "1.5,0 2.5,0 2.5,1 1.5,1 1.5,0",
        ',' => "2,0.5 1.5,-0.8",
        ':' => "2,0.8 2,1.3; 2,4.2 2,4.7",
        '%' => "0,6 1,6 1,5 0,5 0,6; 3,1 4,1 4,0 3,0 3,1; 0,0 4,6",
        '-' => "1,3 3,3",
        '+' => "1,3 3,3; 2,2 2,4",
        '/' => "0,0 4,6",
        '(' => "2.5,6 1.5,5 1.5,1 2.5,0",
        ')' => "1.5,6 2.5,5 2.5,1 1.5,0",
        '=' => "1,2 3,2; 1,4 3,4",
        'A' => "0,0 0,4 2,6 4,4 4,0; 0,3 4,3",
        'B' => "0,0 0,6 3,6 4,5 4,4 3,3 0,3; 3,3 4,2 4,1 3,0 0,0",
        'C' => "4,6 1,6 0,5 0,1 1,0 4,0",
        'D' => "0,0 0,6 3,6 4,5 4,1 3,0 0,0",
        'E' => "4,6 0,6 0,0 4,0; 0,3 3,3",
        'F' => "4,6 0,6 0,0; 0,3 3,3",
        'G' => "4,5 3,6 1,6 0,5 0,1 1,0 3,0 4,1 4,3 2,3",
        'H' => "0,0 0,6; 4,0 4,6; 0,3 4,3",
        'I' => "1,6 3,6; 2,6 2,0; 1,0 3,0",
        'J' => "4,6 4,1 3,0 1,0 0,1",
        'K' => "0,0 0,6; 4,6 0,2; 1.5,3.5 4,0",
        'L' => "0,6 0,0 4,0",
        'M' => "0,0 0,6 2,3 4,6 4,0",
        'N' => "0,0 0,6 4,0 4,6",
        'O' => "1,0 3,0 4,1 4,5 3,6 1,6 0,5 0,1 1,0",
        'P' => "0,0 0,6 3,6 4,5 4,4 3,3 0,3",
        'Q' => "1,0 3,0 4,1 4,5 3,6 1,6 0,5 0,1 1,0; 2.5,1.5 4,0",
        'R' => "0,0 0,6 3,6 4,5 4,4 3,3 0,3; 2,3 4,0",
        'S' => "4,5 3,6 1,6 0,5 0,4 1,3 3,3 4,2 4,1 3,0 1,0 0,1",
        'T' => "0,6 4,6; 2,6 2,0",
        'U' => "0,6 0,1 1,0 3,0 4,1 4,6",
        'V' => "0,6 2,0 4,6",
        'W' => "0,6 1,0 2,4 3,0 4,6",
        'X' => "0,0 4,6; 0,6 4,0",
        'Y' => "0,6 2,3 4,6; 2,3 2,0",
        'Z' => "0,6 4,6 0,0 4,0",
        _ => "",
    }
}

const ADVANCE: f64 = 5.5;
const CAP: f64 = 6.0;

/// Width of `text` at `height` (cap height), mm.
pub fn text_width(text: &str, height: f64) -> f64 {
    let n = text.chars().count() as f64;
    if n == 0.0 {
        0.0
    } else {
        (n * ADVANCE - (ADVANCE - 4.0)) * height / CAP
    }
}

/// Single-stroke paths for `text`, with the baseline's left end at `origin`.
pub fn text_path(text: &str, origin: Point, height: f64) -> BezPath {
    let k = height / CAP;
    let mut path = BezPath::new();
    for (i, c) in text.chars().enumerate() {
        let x0 = origin.x + i as f64 * ADVANCE * k;
        for stroke in glyph(c).split(';') {
            let pts: Vec<Point> = stroke
                .split_whitespace()
                .filter_map(|p| {
                    let (x, y) = p.split_once(',')?;
                    Some(Point::new(
                        x0 + x.parse::<f64>().ok()? * k,
                        origin.y + y.parse::<f64>().ok()? * k,
                    ))
                })
                .collect();
            if pts.len() >= 2 {
                path.move_to(pts[0]);
                for p in &pts[1..] {
                    path.line_to(*p);
                }
            }
        }
    }
    path
}

#[cfg(test)]
mod tests {
    use super::*;
    use kurbo::Shape;

    #[test]
    fn every_supported_glyph_parses() {
        for c in "0123456789.,:%-+/()=ABCDEFGHIJKLMNOPQRSTUVWXYZ".chars() {
            let p = text_path(&c.to_string(), Point::ORIGIN, 6.0);
            assert!(!p.elements().is_empty(), "{c}");
            let b = p.bounding_box();
            assert!(b.x0 >= -0.01 && b.x1 <= 4.01 && b.y1 <= 6.01, "{c}: {b:?}");
        }
    }

    #[test]
    fn width_matches_drawing() {
        let p = text_path("1000", Point::ORIGIN, 3.0);
        assert!(p.bounding_box().x1 <= text_width("1000", 3.0) + 1e-9);
    }
}
