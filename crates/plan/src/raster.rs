// SPDX-License-Identifier: GPL-3.0-or-later
//! Raster engraving of bitmap images.

use kurbo::{Point, Rect};
use openlaser_core::{CutSettings, ImageData, ImageMode, ImageSettings};

use crate::Op;

/// Largest raster, in dots, so a mistyped interval can't exhaust memory.
const MAX_DOTS: f64 = 25_000_000.0;

/// Laser power (0–1) for each dot, row 0 at the top.
pub fn dots(
    img: &ImageData,
    rect: Rect,
    cut: &CutSettings,
    s: &ImageSettings,
) -> (usize, usize, f64, Vec<f64>) {
    let mut step = cut.interval_mm.max(0.01);
    let area = rect.width() * rect.height();
    if area / (step * step) > MAX_DOTS {
        step = (area / MAX_DOTS).sqrt();
    }
    let nx = ((rect.width() / step).round() as usize).max(1);
    let ny = ((rect.height() / step).round() as usize).max(1);
    // Darkness 0..1 at every dot.
    let mut d = vec![0f64; nx * ny];
    for y in 0..ny {
        let v = (y as f64 + 0.5) / ny as f64;
        for x in 0..nx {
            let u = (x as f64 + 0.5) / nx as f64;
            let b = img.sample(u, v) / 255.0;
            d[y * nx + x] = if s.invert { b } else { 1.0 - b };
        }
    }
    let max = cut.power_pct / 100.0;
    match s.mode {
        ImageMode::Threshold => {
            let t = 1.0 - s.threshold as f64 / 255.0;
            for v in &mut d {
                *v = if *v > t { max } else { 0.0 };
            }
        }
        ImageMode::Grayscale => {
            let min = (s.min_power_pct / 100.0).min(max);
            for v in &mut d {
                *v = if *v < 1.0 / 255.0 {
                    0.0
                } else {
                    min + (max - min) * *v
                };
            }
        }
        ImageMode::Dither => {
            // Floyd–Steinberg error diffusion.
            for y in 0..ny {
                for x in 0..nx {
                    let i = y * nx + x;
                    let old = d[i];
                    let new = if old >= 0.5 { 1.0 } else { 0.0 };
                    let err = old - new;
                    d[i] = new;
                    let mut spread = |dx: isize, dy: usize, w: f64| {
                        let xx = x as isize + dx;
                        if xx >= 0 && (xx as usize) < nx && y + dy < ny {
                            d[(y + dy) * nx + xx as usize] += err * w;
                        }
                    };
                    spread(1, 0, 7.0 / 16.0);
                    spread(-1, 1, 3.0 / 16.0);
                    spread(0, 1, 5.0 / 16.0);
                    spread(1, 1, 1.0 / 16.0);
                }
            }
            for v in &mut d {
                *v = if *v >= 0.5 { max } else { 0.0 };
            }
        }
    }
    (nx, ny, step, d)
}

/// Appends raster moves for one image: back-and-forth lines, top to bottom,
/// with overscan at power 0 so the head is at speed while burning.
pub fn engrave(
    img: &ImageData,
    rect: Rect,
    cut: &CutSettings,
    s: &ImageSettings,
    color: [u8; 3],
    ops: &mut Vec<Op>,
    pos: &mut Point,
) {
    let (nx, ny, step, power) = dots(img, rect, cut, s);
    let speed = cut.speed_mm_min;
    let over = s.overscan_mm.max(0.0);
    let cut_to = |to: Point, p: f64| Op::Cut {
        to,
        power: p,
        speed_mm_min: speed,
        color,
    };
    let mut forward = true;
    for row in 0..ny {
        let line = &power[row * nx..(row + 1) * nx];
        let (Some(first), Some(last)) = (
            line.iter().position(|&p| p > 0.0),
            line.iter().rposition(|&p| p > 0.0),
        ) else {
            continue;
        };
        let y = rect.y1 - (row as f64 + 0.5) * step;
        let edge = |i: usize| rect.x0 + i as f64 * step; // left edge of dot i
                                                         // Runs of equal power between first and last burning dot.
        let mut runs: Vec<(f64, f64, f64)> = Vec::new(); // (x_start, x_end, power)
        let mut i = first;
        while i <= last {
            let p = line[i];
            let mut j = i;
            while j <= last && line[j] == p {
                j += 1;
            }
            runs.push((edge(i), edge(j), p));
            i = j;
        }
        let (start, end) = (edge(first) - over, edge(last + 1) + over);
        if forward {
            ops.push(Op::Travel {
                to: Point::new(start, y),
            });
            for &(a, b, p) in &runs {
                if a > start + 1e-9 && ops.last().is_some_and(|o| o.to().x < a - 1e-9) {
                    ops.push(cut_to(Point::new(a, y), 0.0));
                }
                ops.push(cut_to(Point::new(b, y), p));
            }
            ops.push(cut_to(Point::new(end, y), 0.0));
            *pos = Point::new(end, y);
        } else {
            ops.push(Op::Travel {
                to: Point::new(end, y),
            });
            for &(a, b, p) in runs.iter().rev() {
                if ops.last().is_some_and(|o| o.to().x > b + 1e-9) {
                    ops.push(cut_to(Point::new(b, y), 0.0));
                }
                ops.push(cut_to(Point::new(a, y), p));
            }
            ops.push(cut_to(Point::new(start, y), 0.0));
            *pos = Point::new(start, y);
        }
        forward = !forward;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn half_black() -> ImageData {
        // 4 × 2: left half black, right half white.
        ImageData::new(4, 2, vec![0, 0, 255, 255, 0, 0, 255, 255])
    }

    fn cut() -> CutSettings {
        CutSettings {
            speed_mm_min: 3000.0,
            power_pct: 50.0,
            passes: 1,
            interval_mm: 1.0,
        }
    }

    #[test]
    fn threshold_burns_only_dark_half_with_overscan() {
        let s = ImageSettings {
            mode: ImageMode::Threshold,
            overscan_mm: 2.0,
            ..Default::default()
        };
        let mut ops = Vec::new();
        let mut pos = Point::ORIGIN;
        engrave(
            &half_black(),
            Rect::new(0.0, 0.0, 4.0, 2.0),
            &cut(),
            &s,
            [0; 3],
            &mut ops,
            &mut pos,
        );
        let burning: Vec<_> = ops
            .iter()
            .filter_map(|o| match o {
                Op::Cut { to, power, .. } if *power > 0.0 => Some((*to, *power)),
                _ => None,
            })
            .collect();
        assert_eq!(burning.len(), 2, "one burning run per row: {ops:?}");
        assert!(burning.iter().all(|(_, p)| (*p - 0.5).abs() < 1e-9));
        // Starts 2 mm before the image, ends 2 mm after the dark half.
        assert_eq!(ops[0].to(), Point::new(-2.0, 1.5));
        assert!(ops.iter().any(|o| o.to().x == 4.0), "overscan past x = 2");
    }

    #[test]
    fn invert_burns_the_other_half() {
        let s = ImageSettings {
            mode: ImageMode::Threshold,
            invert: true,
            overscan_mm: 0.0,
            ..Default::default()
        };
        let (nx, _, _, p) = dots(&half_black(), Rect::new(0.0, 0.0, 4.0, 2.0), &cut(), &s);
        assert_eq!(nx, 4);
        assert_eq!(&p[..4], &[0.0, 0.0, 0.5, 0.5]);
    }

    #[test]
    fn dither_of_mid_gray_burns_about_half() {
        let img = ImageData::new(1, 1, vec![128]);
        let c = CutSettings {
            interval_mm: 0.1,
            ..cut()
        };
        let (_, _, _, p) = dots(
            &img,
            Rect::new(0.0, 0.0, 10.0, 10.0),
            &c,
            &ImageSettings::default(),
        );
        let on = p.iter().filter(|&&v| v > 0.0).count() as f64 / p.len() as f64;
        assert!((on - 0.5).abs() < 0.05, "{on}");
    }

    #[test]
    fn grayscale_maps_darkness_to_power() {
        let img = ImageData::new(3, 1, vec![0, 128, 255]);
        let s = ImageSettings {
            mode: ImageMode::Grayscale,
            min_power_pct: 10.0,
            ..Default::default()
        };
        let (_, _, _, p) = dots(&img, Rect::new(0.0, 0.0, 3.0, 1.0), &cut(), &s);
        assert!((p[0] - 0.5).abs() < 1e-9);
        assert!(p[1] > 0.1 && p[1] < 0.5);
        assert_eq!(p[2], 0.0);
    }
}
