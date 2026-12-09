// SPDX-License-Identifier: AGPL-3.0-or-later
//! Raster engraving of bitmap images.

use beamistry_core::{CutSettings, DitherKind, ImageData, ImageMode, ImageSettings};
use kurbo::{Point, Rect};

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
    dots_capped(img, rect, cut, s, MAX_DOTS)
}

/// Like [`dots`], with a coarser grid if there would be more than `max_dots`.
pub fn dots_capped(
    img: &ImageData,
    rect: Rect,
    cut: &CutSettings,
    s: &ImageSettings,
    max_dots: f64,
) -> (usize, usize, f64, Vec<f64>) {
    let mut step = cut.interval_mm.max(0.01);
    let area = rect.width() * rect.height();
    if area / (step * step) > max_dots {
        step = (area / max_dots).sqrt();
    }
    let nx = ((rect.width() / step).round() as usize).max(1);
    let ny = ((rect.height() / step).round() as usize).max(1);
    // Darkness 0..1 at every dot, after the image adjustments.
    let neutral = s.is_neutral();
    let mut d = vec![0f64; nx * ny];
    for y in 0..ny {
        let v = (y as f64 + 0.5) / ny as f64;
        for x in 0..nx {
            let u = (x as f64 + 0.5) / nx as f64;
            let mut b = img.sample(u, v) / 255.0;
            if !neutral {
                b = s.adjust(b);
            }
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
            dither(&mut d, nx, ny, s.dither);
            for v in &mut d {
                *v = if *v >= 0.5 { max } else { 0.0 };
            }
        }
    }
    (nx, ny, step, d)
}

/// Turns darkness values into 0 or 1 in place.
fn dither(d: &mut [f64], nx: usize, ny: usize, kind: DitherKind) {
    // (dx, dy, weight) and divisor for each error-diffusion pattern.
    let (kernel, div): (&[(isize, usize, f64)], f64) = match kind {
        DitherKind::FloydSteinberg => {
            (&[(1, 0, 7.0), (-1, 1, 3.0), (0, 1, 5.0), (1, 1, 1.0)], 16.0)
        }
        DitherKind::Jarvis => (
            &[
                (1, 0, 7.0),
                (2, 0, 5.0),
                (-2, 1, 3.0),
                (-1, 1, 5.0),
                (0, 1, 7.0),
                (1, 1, 5.0),
                (2, 1, 3.0),
                (-2, 2, 1.0),
                (-1, 2, 3.0),
                (0, 2, 5.0),
                (1, 2, 3.0),
                (2, 2, 1.0),
            ],
            48.0,
        ),
        DitherKind::Stucki => (
            &[
                (1, 0, 8.0),
                (2, 0, 4.0),
                (-2, 1, 2.0),
                (-1, 1, 4.0),
                (0, 1, 8.0),
                (1, 1, 4.0),
                (2, 1, 2.0),
                (-2, 2, 1.0),
                (-1, 2, 2.0),
                (0, 2, 4.0),
                (1, 2, 2.0),
                (2, 2, 1.0),
            ],
            42.0,
        ),
        // Atkinson spreads only 6/8 of the error: highlights stay clean.
        DitherKind::Atkinson => (
            &[
                (1, 0, 1.0),
                (2, 0, 1.0),
                (-1, 1, 1.0),
                (0, 1, 1.0),
                (1, 1, 1.0),
                (0, 2, 1.0),
            ],
            8.0,
        ),
        DitherKind::Ordered => {
            const BAYER: [[u8; 8]; 8] = [
                [0, 32, 8, 40, 2, 34, 10, 42],
                [48, 16, 56, 24, 50, 18, 58, 26],
                [12, 44, 4, 36, 14, 46, 6, 38],
                [60, 28, 52, 20, 62, 30, 54, 22],
                [3, 35, 11, 43, 1, 33, 9, 41],
                [51, 19, 59, 27, 49, 17, 57, 25],
                [15, 47, 7, 39, 13, 45, 5, 37],
                [63, 31, 55, 23, 61, 29, 53, 21],
            ];
            for y in 0..ny {
                for x in 0..nx {
                    let t = (BAYER[y % 8][x % 8] as f64 + 0.5) / 64.0;
                    let v = &mut d[y * nx + x];
                    *v = if *v > t { 1.0 } else { 0.0 };
                }
            }
            return;
        }
    };
    // Serpentine: every other row right to left, mirroring the pattern, so
    // the grain doesn't drift in one direction.
    for y in 0..ny {
        let rtl = y % 2 == 1;
        for i in 0..nx {
            let x = if rtl { nx - 1 - i } else { i };
            let idx = y * nx + x;
            let old = d[idx];
            let new = if old >= 0.5 { 1.0 } else { 0.0 };
            let err = (old - new) / div;
            d[idx] = new;
            for &(dx, dy, w) in kernel {
                let dx = if rtl { -dx } else { dx };
                let xx = x as isize + dx;
                if xx >= 0 && (xx as usize) < nx && y + dy < ny {
                    d[(y + dy) * nx + xx as usize] += err * w;
                }
            }
        }
    }
}

/// A grayscale picture of what will burn (dark = more power), for the
/// canvas. At most `max_dots` pixels.
pub fn preview(
    img: &ImageData,
    rect: Rect,
    cut: &CutSettings,
    s: &ImageSettings,
    max_dots: f64,
) -> (usize, usize, Vec<u8>) {
    let (nx, ny, _, p) = dots_capped(img, rect, cut, s, max_dots);
    let max = (cut.power_pct / 100.0).max(1e-9);
    let px = p
        .iter()
        .map(|v| (255.0 * (1.0 - (v / max).clamp(0.0, 1.0))).round() as u8)
        .collect();
    (nx, ny, px)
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
        forward = !forward || !s.bidirectional;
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
    fn every_dither_keeps_mid_gray_near_half() {
        let img = ImageData::new(1, 1, vec![128]);
        let c = CutSettings {
            interval_mm: 0.1,
            ..cut()
        };
        for kind in DitherKind::ALL {
            let s = ImageSettings {
                dither: kind,
                ..Default::default()
            };
            let (_, _, _, p) = dots(&img, Rect::new(0.0, 0.0, 10.0, 10.0), &c, &s);
            let on = p.iter().filter(|&&v| v > 0.0).count() as f64 / p.len() as f64;
            // Atkinson drops some error on purpose, so it runs lighter.
            let tol = if kind == DitherKind::Atkinson {
                0.2
            } else {
                0.06
            };
            assert!((on - 0.5).abs() < tol, "{kind:?}: {on}");
        }
    }

    #[test]
    fn preview_is_dark_where_it_burns_and_capped() {
        let s = ImageSettings {
            mode: ImageMode::Threshold,
            ..Default::default()
        };
        let (w, h, px) = preview(
            &half_black(),
            Rect::new(0.0, 0.0, 4.0, 2.0),
            &cut(),
            &s,
            1e6,
        );
        assert_eq!((w, h), (4, 2));
        assert_eq!(&px[..4], &[0, 0, 255, 255]);
        let c = CutSettings {
            interval_mm: 0.01,
            ..cut()
        };
        let (w, h, _) = preview(
            &half_black(),
            Rect::new(0.0, 0.0, 100.0, 100.0),
            &c,
            &s,
            10_000.0,
        );
        assert!(w * h <= 10_500, "{w}x{h}");
    }

    #[test]
    fn one_way_raster_always_runs_left_to_right() {
        let s = ImageSettings {
            mode: ImageMode::Threshold,
            bidirectional: false,
            overscan_mm: 0.0,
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
        let travels: Vec<_> = ops
            .iter()
            .filter(|o| matches!(o, Op::Travel { .. }))
            .map(|o| o.to().x)
            .collect();
        assert_eq!(travels, vec![0.0, 0.0]);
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
