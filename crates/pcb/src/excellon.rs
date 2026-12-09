// SPDX-License-Identifier: AGPL-3.0-or-later
//! Excellon drill files: hole positions and sizes.

use kurbo::Point;
use std::collections::HashMap;

#[derive(Debug, Clone, PartialEq)]
pub struct Drill {
    pub at: Point,
    pub diameter_mm: f64,
}

/// Reads drill holes. Slots (G85) and routing are ignored.
pub fn parse(text: &str) -> Vec<Drill> {
    let mut scale = 1.0; // mm per unit
    let mut int_scale = 1000.0; // divisor for numbers without a decimal point
    let mut tools: HashMap<u32, f64> = HashMap::new();
    let mut current = None;
    let mut pos = Point::ORIGIN;
    let mut out = Vec::new();
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with(';') {
            continue;
        }
        let upper = line.to_ascii_uppercase();
        if upper.starts_with("METRIC") {
            scale = 1.0;
            int_scale = 1000.0;
            continue;
        }
        if upper.starts_with("INCH") {
            scale = 25.4;
            int_scale = 10_000.0;
            continue;
        }
        if upper.starts_with("M71") {
            scale = 1.0;
            continue;
        }
        if upper.starts_with("M72") {
            scale = 25.4;
            continue;
        }
        if let Some(t) = upper.strip_prefix('T') {
            let digits: String = t.chars().take_while(|c| c.is_ascii_digit()).collect();
            let Ok(n) = digits.parse::<u32>() else {
                continue;
            };
            let rest = &t[digits.len()..];
            if let Some(c) = rest.find('C') {
                let dia: String = rest[c + 1..]
                    .chars()
                    .take_while(|ch| ch.is_ascii_digit() || *ch == '.')
                    .collect();
                if let Ok(d) = dia.parse::<f64>() {
                    tools.insert(n, d * scale);
                }
            } else {
                current = Some(n);
            }
            continue;
        }
        if upper.contains("G85") {
            continue;
        }
        if upper.starts_with('X') || upper.starts_with('Y') {
            let num = |key: char| -> Option<f64> {
                let i = upper.find(key)?;
                let s: String = upper[i + 1..]
                    .chars()
                    .take_while(|c| c.is_ascii_digit() || *c == '.' || *c == '-' || *c == '+')
                    .collect();
                let v = if s.contains('.') {
                    s.parse::<f64>().ok()?
                } else {
                    s.parse::<f64>().ok()? / int_scale
                };
                Some(v * scale)
            };
            pos = Point::new(num('X').unwrap_or(pos.x), num('Y').unwrap_or(pos.y));
            if let Some(d) = current.and_then(|t| tools.get(&t)) {
                out.push(Drill {
                    at: pos,
                    diameter_mm: *d,
                });
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kicad_style_file() {
        let f = "M48\n; DRILL file\nFMAT,2\nMETRIC\nT1C0.800\nT2C1.000\n%\nG90\nG05\nT1\nX10.16Y-5.08\nX12.7Y-5.08\nT2\nX20.0Y-10.0\nM30\n";
        let d = parse(f);
        assert_eq!(d.len(), 3);
        assert_eq!(
            d[0],
            Drill {
                at: Point::new(10.16, -5.08),
                diameter_mm: 0.8
            }
        );
        assert_eq!(d[2].diameter_mm, 1.0);
    }

    #[test]
    fn inch_without_decimals() {
        let f = "M48\nINCH,LZ\nT1C0.0320\n%\nT1\nX010000Y005000\nM30\n";
        let d = parse(f);
        assert_eq!(d.len(), 1);
        assert!((d[0].at.x - 25.4).abs() < 1e-9);
        assert!((d[0].diameter_mm - 0.8128).abs() < 1e-9);
    }
}
