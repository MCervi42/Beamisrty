// SPDX-License-Identifier: GPL-3.0-or-later
//! Design tokens and the egui style built from them.
//!
//! Every colour, radius and spacing the app uses comes from here. The
//! palette is switchable (dark/light, accent colour) at run time.

use egui::{Color32, CornerRadius, FontFamily, FontId, Margin, Stroke, TextStyle, Vec2};
use serde::{Deserialize, Serialize};
use std::sync::RwLock;

const fn rgb(r: u8, g: u8, b: u8) -> Color32 {
    Color32::from_rgb(r, g, b)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ThemeMode {
    Dark,
    Light,
    /// Follow the operating system.
    System,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Accent {
    Orange,
    Blue,
    Green,
    Purple,
    Pink,
    Teal,
}

impl Accent {
    pub const ALL: [Accent; 6] = [
        Accent::Orange,
        Accent::Blue,
        Accent::Green,
        Accent::Purple,
        Accent::Pink,
        Accent::Teal,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Accent::Orange => "Laser orange",
            Accent::Blue => "Blue",
            Accent::Green => "Green",
            Accent::Purple => "Purple",
            Accent::Pink => "Pink",
            Accent::Teal => "Teal",
        }
    }

    /// The accent colour and the text colour that reads on it.
    pub fn colors(self) -> (Color32, Color32) {
        let dark = rgb(0x1a, 0x0d, 0x02);
        match self {
            Accent::Orange => (rgb(0xff, 0x7a, 0x1a), dark),
            Accent::Blue => (rgb(0x2f, 0x7b, 0xf6), Color32::WHITE),
            Accent::Green => (rgb(0x2f, 0xbf, 0x71), rgb(0x04, 0x1a, 0x0d)),
            Accent::Purple => (rgb(0x8b, 0x5c, 0xf6), Color32::WHITE),
            Accent::Pink => (rgb(0xe8, 0x4a, 0x8f), Color32::WHITE),
            Accent::Teal => (rgb(0x14, 0xb8, 0xa6), rgb(0x02, 0x1a, 0x17)),
        }
    }
}

/// How the app looks. Saved with the settings.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Appearance {
    pub mode: ThemeMode,
    pub accent: Accent,
    /// Interface size, 1.0 = normal.
    pub scale: f32,
}

impl Default for Appearance {
    fn default() -> Self {
        Self {
            mode: ThemeMode::Dark,
            accent: Accent::Orange,
            scale: 1.0,
        }
    }
}

/// The colours of one theme.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Palette {
    pub dark: bool,
    pub bg: Color32,
    pub panel: Color32,
    pub surface: Color32,
    pub surface_hi: Color32,
    pub hover: Color32,
    pub active: Color32,
    pub border: Color32,
    pub border_hi: Color32,
    pub text: Color32,
    pub muted: Color32,
    pub accent: Color32,
    pub accent_text: Color32,
    pub danger: Color32,
    pub ok: Color32,
    pub warn: Color32,
    pub bed: Color32,
    pub bed_border: Color32,
    pub grid_minor: Color32,
    pub grid_major: Color32,
    pub grid_label: Color32,
    pub travel: Color32,
    pub selection: Color32,
}

const DARK: Palette = Palette {
    dark: true,
    bg: rgb(0x12, 0x14, 0x17),
    panel: rgb(0x1a, 0x1d, 0x21),
    surface: rgb(0x22, 0x26, 0x2b),
    surface_hi: rgb(0x2b, 0x30, 0x36),
    hover: rgb(0x36, 0x3c, 0x44),
    active: rgb(0x40, 0x47, 0x50),
    border: rgb(0x31, 0x36, 0x3d),
    border_hi: rgb(0x4a, 0x51, 0x5b),
    text: rgb(0xe7, 0xe9, 0xec),
    muted: rgb(0x97, 0x9e, 0xa8),
    accent: rgb(0xff, 0x7a, 0x1a),
    accent_text: rgb(0x1a, 0x0d, 0x02),
    danger: rgb(0xe5, 0x48, 0x4d),
    ok: rgb(0x2f, 0xbf, 0x71),
    warn: rgb(0xf2, 0xb4, 0x3a),
    bed: rgb(0xf3, 0xf1, 0xec),
    bed_border: rgb(0x8a, 0x86, 0x7e),
    grid_minor: rgb(0xe4, 0xe1, 0xda),
    grid_major: rgb(0xd0, 0xcc, 0xc3),
    grid_label: rgb(0x7c, 0x78, 0x70),
    travel: rgb(0xe5, 0x48, 0x4d),
    selection: rgb(0x1f, 0x8f, 0xff),
};

const LIGHT: Palette = Palette {
    dark: false,
    bg: rgb(0xe6, 0xe8, 0xec),
    panel: rgb(0xf6, 0xf7, 0xf9),
    surface: rgb(0xff, 0xff, 0xff),
    surface_hi: rgb(0xec, 0xee, 0xf2),
    hover: rgb(0xe2, 0xe5, 0xea),
    active: rgb(0xd6, 0xda, 0xe1),
    border: rgb(0xd3, 0xd7, 0xde),
    border_hi: rgb(0xb4, 0xba, 0xc4),
    text: rgb(0x1c, 0x20, 0x26),
    muted: rgb(0x5d, 0x65, 0x70),
    accent: rgb(0xff, 0x7a, 0x1a),
    accent_text: rgb(0x1a, 0x0d, 0x02),
    danger: rgb(0xd0, 0x33, 0x39),
    ok: rgb(0x1f, 0x9d, 0x5a),
    warn: rgb(0xb7, 0x7c, 0x0b),
    bed: rgb(0xfd, 0xfc, 0xf9),
    bed_border: rgb(0x9a, 0x95, 0x8c),
    grid_minor: rgb(0xec, 0xe9, 0xe3),
    grid_major: rgb(0xd8, 0xd4, 0xcb),
    grid_label: rgb(0x7c, 0x78, 0x70),
    travel: rgb(0xd0, 0x33, 0x39),
    selection: rgb(0x1f, 0x7a, 0xe0),
};

static CURRENT: RwLock<Palette> = RwLock::new(DARK);

fn p() -> Palette {
    *CURRENT.read().expect("palette lock")
}

macro_rules! tokens {
    ($($name:ident),*) => {
        $(pub fn $name() -> Color32 { p().$name })*
    };
}
tokens!(
    bg,
    panel,
    surface,
    surface_hi,
    border,
    text,
    muted,
    accent,
    accent_text,
    danger,
    ok,
    warn,
    bed,
    bed_border,
    grid_minor,
    grid_major,
    grid_label,
    travel,
    selection
);

pub const RADIUS: u8 = 6;
pub const CARD_RADIUS: u8 = 8;

/// Applies the appearance: picks the palette and rebuilds the egui style.
pub fn apply(ctx: &egui::Context, a: &Appearance) {
    let dark = match a.mode {
        ThemeMode::Dark => true,
        ThemeMode::Light => false,
        ThemeMode::System => ctx.system_theme() != Some(egui::Theme::Light),
    };
    let mut pal = if dark { DARK } else { LIGHT };
    let (acc, acc_text) = a.accent.colors();
    pal.accent = acc;
    pal.accent_text = acc_text;
    *CURRENT.write().expect("palette lock") = pal;

    ctx.set_theme(if dark {
        egui::Theme::Dark
    } else {
        egui::Theme::Light
    });
    ctx.set_zoom_factor(a.scale.clamp(0.75, 1.75));
    ctx.all_styles_mut(|style| {
        style.text_styles = [
            (
                TextStyle::Small,
                FontId::new(11.0, FontFamily::Proportional),
            ),
            (TextStyle::Body, FontId::new(13.0, FontFamily::Proportional)),
            (
                TextStyle::Button,
                FontId::new(13.0, FontFamily::Proportional),
            ),
            (
                TextStyle::Heading,
                FontId::new(15.0, FontFamily::Proportional),
            ),
            (
                TextStyle::Monospace,
                FontId::new(12.0, FontFamily::Monospace),
            ),
        ]
        .into();

        let s = &mut style.spacing;
        s.item_spacing = Vec2::new(8.0, 6.0);
        s.button_padding = Vec2::new(10.0, 4.0);
        s.interact_size = Vec2::new(40.0, 26.0);
        s.window_margin = Margin::same(14);
        s.menu_margin = Margin::same(6);
        s.slider_width = 150.0;

        let v = &mut style.visuals;
        *v = if dark {
            egui::Visuals::dark()
        } else {
            egui::Visuals::light()
        };
        v.panel_fill = pal.panel;
        v.window_fill = pal.panel;
        v.window_stroke = Stroke::new(1.0, pal.border);
        v.window_corner_radius = CornerRadius::same(10);
        v.menu_corner_radius = CornerRadius::same(8);
        v.extreme_bg_color = if dark { pal.bg } else { pal.surface };
        v.faint_bg_color = pal.surface;
        v.hyperlink_color = pal.accent;
        v.warn_fg_color = pal.warn;
        v.error_fg_color = pal.danger;
        v.selection.bg_fill = pal.accent.gamma_multiply(0.35);
        v.selection.stroke = Stroke::new(1.0, pal.accent);

        let r = CornerRadius::same(RADIUS);
        let w = &mut v.widgets;
        w.noninteractive.bg_fill = pal.panel;
        w.noninteractive.weak_bg_fill = pal.panel;
        w.noninteractive.bg_stroke = Stroke::new(1.0, pal.border);
        w.noninteractive.fg_stroke = Stroke::new(1.0, pal.text);
        w.noninteractive.corner_radius = r;

        w.inactive.bg_fill = pal.surface_hi;
        w.inactive.weak_bg_fill = pal.surface;
        w.inactive.bg_stroke = Stroke::new(1.0, pal.border);
        w.inactive.fg_stroke = Stroke::new(1.0, pal.text);
        w.inactive.corner_radius = r;

        w.hovered.bg_fill = pal.hover;
        w.hovered.weak_bg_fill = pal.surface_hi;
        w.hovered.bg_stroke = Stroke::new(1.0, pal.border_hi);
        w.hovered.fg_stroke = Stroke::new(1.5, pal.text);
        w.hovered.corner_radius = r;
        w.hovered.expansion = 0.0;

        w.active.bg_fill = pal.active;
        w.active.weak_bg_fill = pal.hover;
        w.active.bg_stroke = Stroke::new(1.0, pal.accent);
        w.active.fg_stroke = Stroke::new(1.5, pal.text);
        w.active.corner_radius = r;
        w.active.expansion = 0.0;

        w.open.weak_bg_fill = pal.surface_hi;
        w.open.corner_radius = r;
    });
}

/// A rounded card that groups related controls.
pub fn card() -> egui::Frame {
    egui::Frame::new()
        .fill(surface())
        .stroke(Stroke::new(1.0, border()))
        .corner_radius(CornerRadius::same(CARD_RADIUS))
        .inner_margin(Margin::same(12))
}

/// Small uppercase label above a group of controls.
pub fn section_label(ui: &mut egui::Ui, text: &str) {
    ui.label(
        egui::RichText::new(text.to_uppercase())
            .size(10.5)
            .color(muted())
            .strong(),
    );
}

/// A layer colour, as shown on the canvas.
pub fn color32(c: [u8; 3]) -> Color32 {
    Color32::from_rgb(c[0], c[1], c[2])
}

/// The main call-to-action button.
pub fn primary_button(text: &str) -> egui::Button<'static> {
    egui::Button::new(
        egui::RichText::new(text.to_string())
            .color(accent_text())
            .strong(),
    )
    .fill(accent())
    .stroke(Stroke::NONE)
}

/// A button for actions that stop or delete things.
pub fn danger_button(text: &str) -> egui::Button<'static> {
    egui::Button::new(
        egui::RichText::new(text.to_string())
            .color(Color32::WHITE)
            .strong(),
    )
    .fill(danger())
    .stroke(Stroke::NONE)
}
