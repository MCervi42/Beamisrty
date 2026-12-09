// SPDX-License-Identifier: AGPL-3.0-or-later
//! Test patterns for dialling in a machine: a speed × power grid for any
//! material, and a line-interval test for PCB resist removal.
//!
//! Each test cell gets its own layer with its own settings, so the result is
//! an ordinary design that previews, frames and runs like any other.

use kurbo::{Point, Rect};

use crate::{font, primitives, CutSettings, Document, Layer, LayerMode};

/// A colour for cell `i` of `n`, spread around the colour wheel.
fn cell_color(i: usize, n: usize) -> [u8; 3] {
    let h = i as f64 / n.max(1) as f64 * 6.0;
    let x = 1.0 - (h % 2.0 - 1.0).abs();
    let (r, g, b) = match h as u32 {
        0 => (1.0, x, 0.0),
        1 => (x, 1.0, 0.0),
        2 => (0.0, 1.0, x),
        3 => (0.0, x, 1.0),
        4 => (x, 0.0, 1.0),
        _ => (1.0, 0.0, x),
    };
    let c = |v: f64| (40.0 + v * 170.0) as u8;
    [c(r), c(g), c(b)]
}

fn steps(min: f64, max: f64, n: usize) -> Vec<f64> {
    let n = n.max(1);
    if n == 1 {
        return vec![min];
    }
    (0..n)
        .map(|i| (min + (max - min) * i as f64 / (n - 1) as f64).round())
        .collect()
}

fn label_layer(doc: &mut Document, speed: f64, power: f64) -> crate::LayerId {
    doc.add_layer(Layer {
        name: "Labels".into(),
        color: [60, 60, 60],
        mode: LayerMode::Line,
        settings: CutSettings {
            speed_mm_min: speed,
            power_pct: power,
            passes: 1,
            ..Default::default()
        },
        enabled: true,
        image: Default::default(),
        fill: Default::default(),
        cut: Default::default(),
        z_offset_mm: 0.0,
        outputs: Vec::new(),
        op_id: None,
        follow_ups: Vec::new(),
    })
}

/// Parameters for the speed × power grid.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GridParams {
    pub speed_min: f64,
    pub speed_max: f64,
    pub speed_steps: usize,
    pub power_min: f64,
    pub power_max: f64,
    pub power_steps: usize,
    /// Fill squares (engrave) or square outlines (cut/score).
    pub mode: LayerMode,
    pub passes: u32,
    pub interval_mm: f64,
    pub cell_mm: f64,
    pub gap_mm: f64,
    /// Settings for the labels.
    pub label_speed: f64,
    pub label_power: f64,
}

impl Default for GridParams {
    fn default() -> Self {
        Self {
            speed_min: 1000.0,
            speed_max: 5000.0,
            speed_steps: 5,
            power_min: 20.0,
            power_max: 100.0,
            power_steps: 5,
            mode: LayerMode::Fill,
            passes: 1,
            interval_mm: 0.1,
            cell_mm: 8.0,
            gap_mm: 3.0,
            label_speed: 2000.0,
            label_power: 30.0,
        }
    }
}

/// Speeds across, powers up, each square on its own layer and labelled.
pub fn material_grid(p: &GridParams) -> Document {
    let mut doc = Document::new();
    let speeds = steps(p.speed_min, p.speed_max, p.speed_steps);
    let powers = steps(p.power_min, p.power_max, p.power_steps);
    let n = speeds.len() * powers.len();
    let text = 2.5;
    let left = font::text_width("100%", text) + 3.0;
    let pitch = p.cell_mm + p.gap_mm;
    let labels = label_layer(&mut doc, p.label_speed, p.label_power);
    let mut i = 0;
    for (row, &power) in powers.iter().enumerate() {
        let y = row as f64 * pitch;
        let tag = format!("{power:.0}%");
        let w = font::text_width(&tag, text);
        let _ = doc.add_shape(
            labels,
            font::text_path(
                &tag,
                Point::new(left - 2.0 - w, y + (p.cell_mm - text) / 2.0),
                text,
            ),
        );
        for (col, &speed) in speeds.iter().enumerate() {
            let layer = doc.add_layer(Layer {
                name: format!("{speed:.0} mm/min, {power:.0}%"),
                color: cell_color(i, n),
                mode: p.mode,
                settings: CutSettings {
                    speed_mm_min: speed,
                    power_pct: power,
                    passes: p.passes,
                    interval_mm: p.interval_mm,
                }
                .sanitized(),
                enabled: true,
                image: Default::default(),
                fill: Default::default(),
                cut: Default::default(),
                z_offset_mm: 0.0,
                outputs: Vec::new(),
                op_id: None,
                follow_ups: Vec::new(),
            });
            let x = left + col as f64 * pitch;
            let _ = doc.add_shape(
                layer,
                primitives::rect(Rect::new(x, y, x + p.cell_mm, y + p.cell_mm)),
            );
            i += 1;
        }
    }
    // Speeds along the top, then a title.
    let top = powers.len() as f64 * pitch;
    for (col, &speed) in speeds.iter().enumerate() {
        let tag = format!("{speed:.0}");
        let w = font::text_width(&tag, text);
        let x = left + col as f64 * pitch + (p.cell_mm - w) / 2.0;
        let _ = doc.add_shape(labels, font::text_path(&tag, Point::new(x, top), text));
    }
    let _ = doc.add_shape(
        labels,
        font::text_path(
            "SPEED MM/MIN, POWER %",
            Point::new(left, top + text + 3.0),
            text,
        ),
    );
    doc
}

/// The direction test: a square at each power, each on its own layer. The
/// square's top and bottom are lines along X, its sides lines along Y: the
/// lowest power at which each pair cuts through (or marks the same) is what
/// the direction power setting wants.
pub fn direction_test(powers: &[f64], speed: f64, passes: u32) -> Document {
    let mut doc = Document::new();
    let size = 10.0;
    let pitch = size + 5.0;
    let text = 2.5;
    // Labels faint and fast, so they don't cut thin material.
    let lowest = powers.iter().copied().fold(f64::MAX, f64::min).max(0.5);
    let labels = label_layer(&mut doc, speed * 2.0, lowest * 0.5);
    for (i, &power) in powers.iter().enumerate() {
        let x = i as f64 * pitch;
        let y = text + 2.5;
        let layer = doc.add_layer(Layer {
            name: format!("Direction test {power:.1}%"),
            color: cell_color(i, powers.len()),
            mode: LayerMode::Line,
            settings: CutSettings {
                speed_mm_min: speed,
                power_pct: power,
                passes: passes.max(1),
                interval_mm: 0.1,
            }
            .sanitized(),
            enabled: true,
            image: Default::default(),
            fill: Default::default(),
            cut: Default::default(),
            z_offset_mm: 0.0,
            outputs: Vec::new(),
            op_id: None,
            follow_ups: Vec::new(),
        });
        let _ = doc.add_shape(layer, primitives::rect(Rect::new(x, y, x + size, y + size)));
        let tag = if (power - power.round()).abs() < 1e-6 {
            format!("{power:.0}")
        } else {
            format!("{power:.1}")
        };
        let w = font::text_width(&tag, text);
        let _ = doc.add_shape(
            labels,
            font::text_path(&tag, Point::new(x + (size - w) / 2.0, 0.0), text),
        );
    }
    let top = text + 2.5 + size + 3.0;
    let _ = doc.add_shape(
        labels,
        font::text_path(
            "POWER %: X = TOP AND BOTTOM, Y = SIDES",
            Point::new(0.0, top),
            text,
        ),
    );
    doc
}

/// Filled squares at different line intervals. The smallest interval whose
/// square is completely clean is about the laser dot size: use it as "Laser
/// dot size" in PCB mode.
pub fn dot_test(intervals: &[f64], speed: f64, power: f64) -> Document {
    let mut doc = Document::new();
    let size = 6.0;
    let pitch = size + 4.0;
    let text = 2.0;
    let labels = label_layer(&mut doc, speed, power.min(60.0));
    for (i, &iv) in intervals.iter().enumerate() {
        let x = i as f64 * pitch;
        let layer = doc.add_layer(Layer {
            name: format!("Interval {iv} mm"),
            color: cell_color(i, intervals.len()),
            mode: LayerMode::Fill,
            settings: CutSettings {
                speed_mm_min: speed,
                power_pct: power,
                passes: 1,
                interval_mm: iv,
            }
            .sanitized(),
            enabled: true,
            image: Default::default(),
            fill: Default::default(),
            cut: Default::default(),
            z_offset_mm: 0.0,
            outputs: Vec::new(),
            op_id: None,
            follow_ups: Vec::new(),
        });
        let _ = doc.add_shape(
            layer,
            primitives::rect(Rect::new(x, text + 2.0, x + size, text + 2.0 + size)),
        );
        let tag = format!("{}", (iv * 1000.0).round() / 1000.0);
        let tag = tag.trim_start_matches('0').to_string();
        let w = font::text_width(&tag, text);
        let _ = doc.add_shape(
            labels,
            font::text_path(&tag, Point::new(x + (size - w) / 2.0, 0.0), text),
        );
    }
    let _ = doc.add_shape(
        labels,
        font::text_path("LINE INTERVAL MM", Point::new(0.0, text + size + 4.0), text),
    );
    doc
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn direction_test_has_a_square_per_power() {
        let d = direction_test(&[8.0, 10.0, 12.5], 600.0, 1);
        let layers: Vec<_> = d.layers().map(|(_, l)| l.settings.power_pct).collect();
        assert!(layers.contains(&8.0) && layers.contains(&12.5));
        assert_eq!(d.layers().count(), 4, "three squares and the labels");
    }

    #[test]
    fn grid_has_one_layer_per_cell_plus_labels() {
        let p = GridParams {
            speed_steps: 4,
            power_steps: 3,
            ..Default::default()
        };
        let doc = material_grid(&p);
        assert_eq!(doc.layers().count(), 4 * 3 + 1);
        let cell = doc
            .layers()
            .find(|(_, l)| l.name == "5000 mm/min, 100%")
            .expect("corner cell");
        assert_eq!(cell.1.settings.speed_mm_min, 5000.0);
        assert_eq!(cell.1.settings.power_pct, 100.0);
        let b = doc.bounds().unwrap();
        assert!(b.x0 >= 0.0 && b.y0 >= 0.0 && b.width() < 80.0, "{b:?}");
    }

    #[test]
    fn dot_test_layers_carry_their_interval() {
        let doc = dot_test(&[0.05, 0.08, 0.12], 1500.0, 50.0);
        let intervals: Vec<f64> = doc
            .layers()
            .filter(|(_, l)| l.mode == LayerMode::Fill)
            .map(|(_, l)| l.settings.interval_mm)
            .collect();
        assert_eq!(intervals, vec![0.05, 0.08, 0.12]);
    }
}
