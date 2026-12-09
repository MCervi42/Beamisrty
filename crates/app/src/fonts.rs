// SPDX-License-Identifier: AGPL-3.0-or-later
//! Installed fonts for the text tool: found once in the background, loaded
//! on first use.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;

use beamistry_core::text::{self, FontBytes, FontFace, TextData, SINGLE_LINE};

/// Fonts tried, in order, for new text.
const PREFERRED: &[&str] = &[
    "Helvetica",
    "Arial",
    "Segoe UI",
    "Inter",
    "Roboto",
    "Noto Sans",
    "DejaVu Sans",
    "Liberation Sans",
];

#[derive(Default)]
pub struct FontLibrary {
    faces: Vec<FontFace>,
    scanning: Option<Receiver<Vec<FontFace>>>,
    loaded: HashMap<(PathBuf, u32), FontBytes>,
}

impl FontLibrary {
    /// Starts looking for installed fonts in the background.
    pub fn scan() -> Self {
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            let _ = tx.send(text::system_fonts());
        });
        Self {
            scanning: Some(rx),
            ..Default::default()
        }
    }

    fn poll(&mut self) {
        if let Some(rx) = &self.scanning {
            if let Ok(faces) = rx.try_recv() {
                self.faces = faces;
                self.scanning = None;
            }
        }
    }

    pub fn is_scanning(&mut self) -> bool {
        self.poll();
        self.scanning.is_some()
    }

    /// Family names, the built-in single-line font first.
    pub fn families(&mut self) -> Vec<String> {
        self.poll();
        let mut out = vec![SINGLE_LINE.to_string()];
        for f in &self.faces {
            if out.last() != Some(&f.family) {
                out.push(f.family.clone());
            }
        }
        out
    }

    pub fn styles(&mut self, family: &str) -> Vec<String> {
        self.poll();
        if family == SINGLE_LINE {
            return vec!["Regular".into()];
        }
        self.faces
            .iter()
            .filter(|f| f.family == family)
            .map(|f| f.style.clone())
            .collect()
    }

    /// A good default family for new text.
    pub fn default_family(&mut self) -> String {
        self.poll();
        PREFERRED
            .iter()
            .find(|p| self.faces.iter().any(|f| f.family == **p))
            .map_or(SINGLE_LINE.to_string(), |p| p.to_string())
    }

    pub fn is_installed(&mut self, family: &str) -> bool {
        self.poll();
        family == SINGLE_LINE || self.faces.iter().any(|f| f.family == family)
    }

    /// The font file for a family and style (the family's first style if
    /// that one is missing).
    pub fn bytes(&mut self, family: &str, style: &str) -> Option<FontBytes> {
        self.poll();
        if family == SINGLE_LINE {
            return None;
        }
        let face = self
            .faces
            .iter()
            .find(|f| f.family == family && f.style == style)
            .or_else(|| self.faces.iter().find(|f| f.family == family))?
            .clone();
        let key = (face.path.clone(), face.index);
        if let Some(b) = self.loaded.get(&key) {
            return Some(b.clone());
        }
        let data = std::fs::read(&face.path).ok()?;
        let b = FontBytes {
            data: Arc::new(data),
            index: face.index,
        };
        self.loaded.insert(key, b.clone());
        Some(b)
    }

    /// The outline for a text shape.
    pub fn outline(&mut self, t: &TextData) -> kurbo::BezPath {
        let bytes = self.bytes(&t.family, &t.style);
        text::outline(t, bytes.as_ref())
    }
}
