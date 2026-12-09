// SPDX-License-Identifier: AGPL-3.0-or-later
//! Bitmap images for engraving.
//!
//! An image is a shape whose outline is its placement rectangle, so moving,
//! scaling, selecting and undo work exactly as for vector shapes. The pixels
//! are kept as 8-bit grayscale and saved base64-encoded in the project file.

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::sync::Arc;

/// Grayscale pixels, row 0 at the top. 0 = black (burn), 255 = white.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ImageData {
    pub width: u32,
    pub height: u32,
    #[serde(serialize_with = "ser_b64", deserialize_with = "de_b64")]
    pub gray: Arc<Vec<u8>>,
}

impl ImageData {
    pub fn new(width: u32, height: u32, gray: Vec<u8>) -> Self {
        assert_eq!(gray.len(), (width * height) as usize, "pixel count");
        Self {
            width,
            height,
            gray: Arc::new(gray),
        }
    }

    /// Brightness at a relative position (u, v in 0..1, v = 0 at the top),
    /// bilinearly interpolated.
    pub fn sample(&self, u: f64, v: f64) -> f64 {
        let (w, h) = (self.width as f64, self.height as f64);
        let x = (u * w - 0.5).clamp(0.0, w - 1.0);
        let y = (v * h - 0.5).clamp(0.0, h - 1.0);
        let (x0, y0) = (x.floor() as u32, y.floor() as u32);
        let (x1, y1) = ((x0 + 1).min(self.width - 1), (y0 + 1).min(self.height - 1));
        let (fx, fy) = (x - x0 as f64, y - y0 as f64);
        let px = |x: u32, y: u32| self.gray[(y * self.width + x) as usize] as f64;
        let top = px(x0, y0) * (1.0 - fx) + px(x1, y0) * fx;
        let bottom = px(x0, y1) * (1.0 - fx) + px(x1, y1) * fx;
        top * (1.0 - fy) + bottom * fy
    }
}

/// How an image layer turns brightness into laser power.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ImageMode {
    /// Power follows darkness: smooth shades on wood and leather.
    Grayscale,
    /// Dots at full power: crisp photos on most materials.
    Dither,
    /// Black or white only, at a brightness cut-off.
    Threshold,
}

impl ImageMode {
    pub const ALL: [ImageMode; 3] = [
        ImageMode::Dither,
        ImageMode::Grayscale,
        ImageMode::Threshold,
    ];

    pub fn label(self) -> &'static str {
        match self {
            ImageMode::Grayscale => "Grayscale",
            ImageMode::Dither => "Dither",
            ImageMode::Threshold => "Threshold",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ImageSettings {
    pub mode: ImageMode,
    /// Engrave the light parts instead of the dark ones.
    pub invert: bool,
    /// Grayscale: power for the lightest pixels that still burn, %.
    pub min_power_pct: f64,
    /// Threshold: brightness (0–255) below which pixels burn.
    pub threshold: u8,
    /// Extra travel at both ends of each line so the head is at full speed
    /// while burning, mm.
    pub overscan_mm: f64,
    /// −100 (darker) to 100 (lighter).
    pub brightness: f64,
    /// −100 (flatter) to 100 (punchier).
    pub contrast: f64,
    /// Mid-tone curve: above 1 lightens shadows, below 1 darkens them.
    pub gamma: f64,
    /// Dot pattern for Dither mode.
    pub dither: DitherKind,
    /// Burn in both directions.
    pub bidirectional: bool,
}

/// Dot patterns for dithering.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DitherKind {
    /// Fine, even grain: a good default for photos.
    #[default]
    FloydSteinberg,
    /// Smoother gradients, slightly softer.
    Jarvis,
    /// Like Jarvis, a little sharper.
    Stucki,
    /// High contrast, keeps highlights clean: good for light materials.
    Atkinson,
    /// Regular cross-hatch-like grid: predictable, good for tiles and slate.
    Ordered,
}

impl DitherKind {
    pub const ALL: [DitherKind; 5] = [
        DitherKind::FloydSteinberg,
        DitherKind::Jarvis,
        DitherKind::Stucki,
        DitherKind::Atkinson,
        DitherKind::Ordered,
    ];

    pub fn label(self) -> &'static str {
        match self {
            DitherKind::FloydSteinberg => "Floyd–Steinberg",
            DitherKind::Jarvis => "Jarvis",
            DitherKind::Stucki => "Stucki",
            DitherKind::Atkinson => "Atkinson",
            DitherKind::Ordered => "Ordered",
        }
    }

    pub fn hint(self) -> &'static str {
        match self {
            DitherKind::FloydSteinberg => "Fine, even grain. A good default for photos.",
            DitherKind::Jarvis => "Smoother gradients, slightly softer.",
            DitherKind::Stucki => "Smooth like Jarvis, a little sharper.",
            DitherKind::Atkinson => "High contrast with clean highlights. Good on light woods.",
            DitherKind::Ordered => "A regular dot grid. Predictable; good on tiles and slate.",
        }
    }
}

impl ImageSettings {
    /// Applies brightness, contrast and gamma to a brightness value 0..1.
    pub fn adjust(&self, v: f64) -> f64 {
        let mut v = v + self.brightness.clamp(-100.0, 100.0) / 200.0;
        let c = self.contrast.clamp(-99.0, 100.0) / 100.0;
        let factor = ((c + 1.0) * std::f64::consts::FRAC_PI_4).tan();
        v = (v - 0.5) * factor + 0.5;
        v = v.clamp(0.0, 1.0);
        let g = self.gamma.clamp(0.1, 10.0);
        v.powf(1.0 / g)
    }

    /// True when brightness, contrast and gamma leave the image as it is.
    pub fn is_neutral(&self) -> bool {
        self.brightness == 0.0 && self.contrast == 0.0 && (self.gamma - 1.0).abs() < 1e-9
    }
}

impl Default for ImageSettings {
    fn default() -> Self {
        Self {
            mode: ImageMode::Dither,
            invert: false,
            min_power_pct: 0.0,
            threshold: 128,
            overscan_mm: 2.5,
            brightness: 0.0,
            contrast: 0.0,
            gamma: 1.0,
            dither: DitherKind::FloydSteinberg,
            bidirectional: true,
        }
    }
}

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

pub fn base64_encode(data: &[u8]) -> String {
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let b = [
            chunk[0],
            *chunk.get(1).unwrap_or(&0),
            *chunk.get(2).unwrap_or(&0),
        ];
        let n = (b[0] as u32) << 16 | (b[1] as u32) << 8 | b[2] as u32;
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(B64[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

pub fn base64_decode(text: &str) -> Option<Vec<u8>> {
    let mut val = [0u8; 256];
    for (i, &c) in B64.iter().enumerate() {
        val[c as usize] = i as u8 + 1;
    }
    let clean: Vec<u8> = text.bytes().filter(|c| !c.is_ascii_whitespace()).collect();
    let mut out = Vec::with_capacity(clean.len() / 4 * 3);
    for chunk in clean.chunks(4) {
        let mut n = 0u32;
        let mut count: usize = 0;
        for &c in chunk {
            if c == b'=' {
                break;
            }
            let v = val[c as usize];
            if v == 0 {
                return None;
            }
            n = n << 6 | (v - 1) as u32;
            count += 1;
        }
        n <<= 6 * (4 - count);
        let bytes = [(n >> 16) as u8, (n >> 8) as u8, n as u8];
        out.extend_from_slice(&bytes[..count.saturating_sub(1)]);
    }
    Some(out)
}

fn ser_b64<S: Serializer>(v: &Arc<Vec<u8>>, s: S) -> Result<S::Ok, S::Error> {
    s.serialize_str(&base64_encode(v))
}

fn de_b64<'de, D: Deserializer<'de>>(d: D) -> Result<Arc<Vec<u8>>, D::Error> {
    let s = String::deserialize(d)?;
    base64_decode(&s)
        .map(Arc::new)
        .ok_or_else(|| serde::de::Error::custom("invalid base64 image data"))
}

#[cfg(test)]
mod adjust_tests {
    use super::*;

    #[test]
    fn neutral_adjustments_change_nothing() {
        let s = ImageSettings::default();
        assert!(s.is_neutral());
        for v in [0.0, 0.25, 0.5, 1.0] {
            assert!((s.adjust(v) - v).abs() < 1e-9);
        }
    }

    #[test]
    fn brightness_contrast_gamma_move_the_right_way() {
        let lighter = ImageSettings {
            brightness: 40.0,
            ..Default::default()
        };
        assert!(lighter.adjust(0.5) > 0.5);
        let punchy = ImageSettings {
            contrast: 50.0,
            ..Default::default()
        };
        assert!(punchy.adjust(0.3) < 0.3 && punchy.adjust(0.7) > 0.7);
        let g = ImageSettings {
            gamma: 2.0,
            ..Default::default()
        };
        assert!(g.adjust(0.25) > 0.25);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_round_trip() {
        for len in 0..10 {
            let data: Vec<u8> = (0..len).map(|i| (i * 37 + 5) as u8).collect();
            assert_eq!(base64_decode(&base64_encode(&data)).unwrap(), data);
        }
        assert_eq!(base64_encode(b"Man"), "TWFu");
        assert_eq!(base64_encode(b"Ma"), "TWE=");
    }

    #[test]
    fn sampling_interpolates() {
        let img = ImageData::new(2, 1, vec![0, 200]);
        assert_eq!(img.sample(0.0, 0.5), 0.0);
        assert_eq!(img.sample(1.0, 0.5), 200.0);
        assert!((img.sample(0.5, 0.5) - 100.0).abs() < 1e-9);
    }
}
