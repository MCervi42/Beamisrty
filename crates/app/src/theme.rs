// SPDX-License-Identifier: GPL-3.0-or-later
//! Design tokens and the egui style built from them.
//!
//! Every colour, radius and spacing the app uses comes from here. Themes,
//! accent colour, density, rounding and the look of the work table are all
//! switchable at run time and saved with the settings.

use egui::{
    epaint::Shadow, Color32, CornerRadius, FontFamily, FontId, Margin, Mesh, Pos2, Rect, Stroke,
    TextStyle, Vec2,
};
use serde::{Deserialize, Serialize};
use std::sync::RwLock;

const fn rgb(r: u8, g: u8, b: u8) -> Color32 {
    Color32::from_rgb(r, g, b)
}

/// Built-in looks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ThemePreset {
    /// Neutral dark grey.
    #[default]
    Graphite,
    /// Deep blue-black.
    Midnight,
    /// Near-black, for dark workshops and OLED screens.
    Carbon,
    /// Black and white with strong outlines.
    HighContrast,
    /// Cool light grey.
    Daylight,
    /// Warm, paper-like light.
    Paper,
    /// Graphite or Daylight, following the operating system.
    System,
}

impl ThemePreset {
    pub const ALL: [ThemePreset; 7] = [
        ThemePreset::Graphite,
        ThemePreset::Midnight,
        ThemePreset::Carbon,
        ThemePreset::HighContrast,
        ThemePreset::Daylight,
        ThemePreset::Paper,
        ThemePreset::System,
    ];

    pub fn label(self) -> &'static str {
        match self {
            ThemePreset::Graphite => "Graphite",
            ThemePreset::Midnight => "Midnight",
            ThemePreset::Carbon => "Carbon",
            ThemePreset::HighContrast => "High contrast",
            ThemePreset::Daylight => "Daylight",
            ThemePreset::Paper => "Paper",
            ThemePreset::System => "Same as system",
        }
    }

    /// The palette, with `light_os` deciding what System means.
    pub fn palette(self, light_os: bool) -> Palette {
        match self {
            ThemePreset::Graphite => GRAPHITE,
            ThemePreset::Midnight => MIDNIGHT,
            ThemePreset::Carbon => CARBON,
            ThemePreset::HighContrast => CONTRAST,
            ThemePreset::Daylight => DAYLIGHT,
            ThemePreset::Paper => PAPER,
            ThemePreset::System => {
                if light_os {
                    DAYLIGHT
                } else {
                    GRAPHITE
                }
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Accent {
    #[default]
    Orange,
    Blue,
    Green,
    Purple,
    Pink,
    Teal,
    Red,
    Yellow,
    /// The colour in [`Appearance::custom_accent`].
    Custom,
}

impl Accent {
    pub const ALL: [Accent; 8] = [
        Accent::Orange,
        Accent::Red,
        Accent::Yellow,
        Accent::Green,
        Accent::Teal,
        Accent::Blue,
        Accent::Purple,
        Accent::Pink,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Accent::Orange => "Laser orange",
            Accent::Blue => "Blue",
            Accent::Green => "Green",
            Accent::Purple => "Purple",
            Accent::Pink => "Pink",
            Accent::Teal => "Teal",
            Accent::Red => "Red",
            Accent::Yellow => "Yellow",
            Accent::Custom => "Custom",
        }
    }

    /// The accent colour and the text colour that reads on it.
    pub fn colors(self, custom: [u8; 3]) -> (Color32, Color32) {
        let c = match self {
            Accent::Orange => rgb(0xff, 0x7a, 0x1a),
            Accent::Blue => rgb(0x2f, 0x7b, 0xf6),
            Accent::Green => rgb(0x2f, 0xbf, 0x71),
            Accent::Purple => rgb(0x8b, 0x5c, 0xf6),
            Accent::Pink => rgb(0xe8, 0x4a, 0x8f),
            Accent::Teal => rgb(0x14, 0xb8, 0xa6),
            Accent::Red => rgb(0xef, 0x44, 0x44),
            Accent::Yellow => rgb(0xf5, 0xc4, 0x1b),
            Accent::Custom => rgb(custom[0], custom[1], custom[2]),
        };
        (c, readable_on(c))
    }
}

/// Black or white text, whichever reads better on `c`.
pub fn readable_on(c: Color32) -> Color32 {
    let l = 0.2126 * c.r() as f32 + 0.7152 * c.g() as f32 + 0.0722 * c.b() as f32;
    if l > 150.0 {
        rgb(0x14, 0x10, 0x0a)
    } else {
        Color32::WHITE
    }
}

/// How tightly controls are packed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Density {
    Compact,
    #[default]
    Comfortable,
    Spacious,
}

/// The surface of the work table on the canvas.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum BedStyle {
    /// Light, like a honeycomb bed under a white sheet.
    #[default]
    Light,
    /// Birch plywood, with a hint of grain.
    Wood,
    /// Dark, easy on the eyes.
    Dark,
    /// White lines on blue, like a drawing.
    Blueprint,
}

impl BedStyle {
    pub const ALL: [BedStyle; 4] = [
        BedStyle::Light,
        BedStyle::Wood,
        BedStyle::Dark,
        BedStyle::Blueprint,
    ];

    pub fn label(self) -> &'static str {
        match self {
            BedStyle::Light => "Light",
            BedStyle::Wood => "Wood",
            BedStyle::Dark => "Dark",
            BedStyle::Blueprint => "Blueprint",
        }
    }

    /// (bed, border, minor grid, major grid, labels)
    pub fn colors(self) -> [Color32; 5] {
        match self {
            BedStyle::Light => [
                rgb(0xf3, 0xf1, 0xec),
                rgb(0x8a, 0x86, 0x7e),
                rgb(0xe4, 0xe1, 0xda),
                rgb(0xd0, 0xcc, 0xc3),
                rgb(0x7c, 0x78, 0x70),
            ],
            BedStyle::Wood => [
                rgb(0xe8, 0xd1, 0xaa),
                rgb(0x8c, 0x6a, 0x3f),
                rgb(0xdc, 0xc3, 0x98),
                rgb(0xcb, 0xae, 0x80),
                rgb(0x7a, 0x5c, 0x36),
            ],
            BedStyle::Dark => [
                rgb(0x1e, 0x21, 0x27),
                rgb(0x4a, 0x51, 0x5b),
                rgb(0x26, 0x2a, 0x31),
                rgb(0x32, 0x37, 0x40),
                rgb(0x8a, 0x92, 0x9e),
            ],
            BedStyle::Blueprint => [
                rgb(0x10, 0x35, 0x63),
                rgb(0x6f, 0x9b, 0xd6),
                rgb(0x1a, 0x45, 0x7a),
                rgb(0x2b, 0x5a, 0x94),
                rgb(0xa9, 0xc8, 0xf0),
            ],
        }
    }
}

/// What the canvas shows.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CanvasLook {
    pub bed: BedStyle,
    pub grid: bool,
    /// Minor grid spacing, mm (0 = automatic with zoom).
    pub grid_mm: f64,
    pub rulers: bool,
    /// X/Y arrows at the machine's 0,0.
    pub origin_marker: bool,
    /// Moves with the laser off, in preview.
    pub show_travel: bool,
    /// Numbers showing the order layers run in, in preview.
    pub order_numbers: bool,
    /// Layer and settings when hovering a shape.
    pub hover_info: bool,
    /// Warning badges on shapes with problems.
    pub issue_badges: bool,
}

impl Default for CanvasLook {
    fn default() -> Self {
        Self {
            bed: BedStyle::Light,
            grid: true,
            grid_mm: 0.0,
            rulers: true,
            origin_marker: true,
            show_travel: true,
            order_numbers: true,
            hover_info: true,
            issue_badges: true,
        }
    }
}

/// How the app looks. Saved with the settings.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Appearance {
    pub theme: ThemePreset,
    pub accent: Accent,
    pub custom_accent: [u8; 3],
    /// Interface size, 1.0 = normal.
    pub scale: f32,
    pub density: Density,
    /// Corner rounding, px.
    pub rounding: f32,
    /// Soft glows on the main buttons, the laser and running jobs.
    pub glow: bool,
    /// Moving things: the boot screen, the laser pulse, transitions.
    pub animations: bool,
    /// The boot screen when OpenLaser starts.
    pub splash: bool,
    pub canvas: CanvasLook,
}

impl Default for Appearance {
    fn default() -> Self {
        Self {
            theme: ThemePreset::Graphite,
            accent: Accent::Orange,
            custom_accent: [0x00, 0xc8, 0xff],
            scale: 1.0,
            density: Density::Comfortable,
            rounding: 7.0,
            glow: true,
            animations: true,
            splash: true,
            canvas: CanvasLook::default(),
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

const BED: [Color32; 5] = [
    rgb(0xf3, 0xf1, 0xec),
    rgb(0x8a, 0x86, 0x7e),
    rgb(0xe4, 0xe1, 0xda),
    rgb(0xd0, 0xcc, 0xc3),
    rgb(0x7c, 0x78, 0x70),
];

/// Order: bg, panel, surface, surface_hi, hover, active, border, border_hi,
/// text, muted.
const fn dark(c: [Color32; 10]) -> Palette {
    let [bg, panel, surface, surface_hi, hover, active, border, border_hi, text, muted] = c;
    Palette {
        dark: true,
        bg,
        panel,
        surface,
        surface_hi,
        hover,
        active,
        border,
        border_hi,
        text,
        muted,
        accent: rgb(0xff, 0x7a, 0x1a),
        accent_text: rgb(0x1a, 0x0d, 0x02),
        danger: rgb(0xe5, 0x48, 0x4d),
        ok: rgb(0x2f, 0xbf, 0x71),
        warn: rgb(0xf2, 0xb4, 0x3a),
        bed: BED[0],
        bed_border: BED[1],
        grid_minor: BED[2],
        grid_major: BED[3],
        grid_label: BED[4],
        travel: rgb(0xe5, 0x48, 0x4d),
        selection: rgb(0x1f, 0x8f, 0xff),
    }
}

const GRAPHITE: Palette = dark([
    rgb(0x12, 0x14, 0x17),
    rgb(0x1a, 0x1d, 0x21),
    rgb(0x22, 0x26, 0x2b),
    rgb(0x2b, 0x30, 0x36),
    rgb(0x36, 0x3c, 0x44),
    rgb(0x40, 0x47, 0x50),
    rgb(0x31, 0x36, 0x3d),
    rgb(0x4a, 0x51, 0x5b),
    rgb(0xe7, 0xe9, 0xec),
    rgb(0x97, 0x9e, 0xa8),
]);

const MIDNIGHT: Palette = dark([
    rgb(0x0a, 0x0e, 0x18),
    rgb(0x10, 0x16, 0x25),
    rgb(0x16, 0x1e, 0x33),
    rgb(0x1e, 0x28, 0x42),
    rgb(0x27, 0x33, 0x52),
    rgb(0x30, 0x3e, 0x62),
    rgb(0x23, 0x2e, 0x4a),
    rgb(0x3a, 0x49, 0x70),
    rgb(0xe6, 0xeb, 0xf5),
    rgb(0x8b, 0x97, 0xb3),
]);

const CARBON: Palette = dark([
    rgb(0x07, 0x07, 0x08),
    rgb(0x0f, 0x0f, 0x11),
    rgb(0x17, 0x17, 0x1a),
    rgb(0x20, 0x20, 0x24),
    rgb(0x2a, 0x2a, 0x2f),
    rgb(0x34, 0x34, 0x3a),
    rgb(0x24, 0x24, 0x29),
    rgb(0x3c, 0x3c, 0x44),
    rgb(0xee, 0xee, 0xf0),
    rgb(0x9a, 0x9a, 0xa2),
]);

const CONTRAST: Palette = {
    let mut p = dark([
        rgb(0x00, 0x00, 0x00),
        rgb(0x05, 0x05, 0x05),
        rgb(0x0e, 0x0e, 0x0e),
        rgb(0x1a, 0x1a, 0x1a),
        rgb(0x2a, 0x2a, 0x2a),
        rgb(0x3a, 0x3a, 0x3a),
        rgb(0x8a, 0x8a, 0x8a),
        rgb(0xff, 0xff, 0xff),
        rgb(0xff, 0xff, 0xff),
        rgb(0xd0, 0xd0, 0xd0),
    ]);
    p.warn = rgb(0xff, 0xd0, 0x40);
    p.danger = rgb(0xff, 0x55, 0x55);
    p.ok = rgb(0x40, 0xe0, 0x80);
    p
};

/// Order: bg, panel, surface, surface_hi, hover, active, border, border_hi,
/// text, muted.
const fn light(c: [Color32; 10]) -> Palette {
    let [bg, panel, surface, surface_hi, hover, active, border, border_hi, text, muted] = c;
    Palette {
        dark: false,
        bg,
        panel,
        surface,
        surface_hi,
        hover,
        active,
        border,
        border_hi,
        text,
        muted,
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
    }
}

const DAYLIGHT: Palette = light([
    rgb(0xe6, 0xe8, 0xec),
    rgb(0xf6, 0xf7, 0xf9),
    rgb(0xff, 0xff, 0xff),
    rgb(0xec, 0xee, 0xf2),
    rgb(0xe2, 0xe5, 0xea),
    rgb(0xd6, 0xda, 0xe1),
    rgb(0xd3, 0xd7, 0xde),
    rgb(0xb4, 0xba, 0xc4),
    rgb(0x1c, 0x20, 0x26),
    rgb(0x5d, 0x65, 0x70),
]);

const PAPER: Palette = light([
    rgb(0xe9, 0xe3, 0xd6),
    rgb(0xf6, 0xf1, 0xe6),
    rgb(0xfd, 0xfa, 0xf3),
    rgb(0xf0, 0xe9, 0xdb),
    rgb(0xe8, 0xdf, 0xcd),
    rgb(0xdd, 0xd2, 0xbc),
    rgb(0xdb, 0xd0, 0xbb),
    rgb(0xbd, 0xae, 0x92),
    rgb(0x2a, 0x24, 0x1b),
    rgb(0x6e, 0x63, 0x52),
]);

#[derive(Clone, Copy)]
struct Current {
    pal: Palette,
    rounding: f32,
    glow: bool,
    animations: bool,
    canvas: CanvasLook,
}

static CURRENT: RwLock<Current> = RwLock::new(Current {
    pal: GRAPHITE,
    rounding: 7.0,
    glow: true,
    animations: true,
    canvas: CanvasLook {
        bed: BedStyle::Light,
        grid: true,
        grid_mm: 0.0,
        rulers: true,
        origin_marker: true,
        show_travel: true,
        order_numbers: true,
        hover_info: true,
        issue_badges: true,
    },
});

fn cur() -> Current {
    *CURRENT.read().expect("theme lock")
}

fn p() -> Palette {
    cur().pal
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
    border_hi,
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

pub fn is_dark() -> bool {
    p().dark
}

/// Corner radius for buttons and fields.
pub fn radius() -> u8 {
    cur().rounding.clamp(0.0, 16.0).round() as u8
}

/// Corner radius for cards and panels.
pub fn card_radius() -> u8 {
    (cur().rounding.clamp(0.0, 16.0) * 1.3).round() as u8
}

pub fn glow_on() -> bool {
    cur().glow
}

pub fn animations_on() -> bool {
    cur().animations
}

pub fn canvas_look() -> CanvasLook {
    cur().canvas
}

/// A layer colour as drawn on the bed: lifted on dark beds so black and
/// dark blue layers stay visible.
pub fn on_bed(c: Color32) -> Color32 {
    let lum = |c: Color32| 0.2126 * c.r() as f32 + 0.7152 * c.g() as f32 + 0.0722 * c.b() as f32;
    let bed = cur().pal.bed;
    let bl = lum(bed);
    if (lum(c) - bl).abs() >= 55.0 {
        return c;
    }
    // Too close to the bed: push away from it, keeping the hue.
    let to = if bl > 128.0 { 0.0 } else { 255.0 };
    let k = 0.4;
    let m = |v: u8| (v as f32 + (to - v as f32) * k).round() as u8;
    Color32::from_rgb(m(c.r()), m(c.g()), m(c.b()))
}

/// Applies the appearance: picks the palette and rebuilds the egui style.
pub fn apply(ctx: &egui::Context, a: &Appearance) {
    let light_os = ctx.system_theme() == Some(egui::Theme::Light);
    let mut pal = a.theme.palette(light_os);
    let (acc, acc_text) = a.accent.colors(a.custom_accent);
    pal.accent = acc;
    pal.accent_text = acc_text;
    let [b, bb, gmin, gmaj, gl] = a.canvas.bed.colors();
    if a.canvas.bed != BedStyle::Light || pal.dark {
        pal.bed = b;
        pal.bed_border = bb;
        pal.grid_minor = gmin;
        pal.grid_major = gmaj;
        pal.grid_label = gl;
    }
    let dark = pal.dark;
    *CURRENT.write().expect("theme lock") = Current {
        pal,
        rounding: a.rounding,
        glow: a.glow,
        animations: a.animations,
        canvas: a.canvas,
    };

    ctx.set_theme(if dark {
        egui::Theme::Dark
    } else {
        egui::Theme::Light
    });
    ctx.set_zoom_factor(a.scale.clamp(0.75, 1.75));
    let (spacing, pad, height) = match a.density {
        Density::Compact => (Vec2::new(6.0, 4.0), Vec2::new(8.0, 3.0), 22.0),
        Density::Comfortable => (Vec2::new(8.0, 6.0), Vec2::new(10.0, 4.0), 26.0),
        Density::Spacious => (Vec2::new(10.0, 9.0), Vec2::new(12.0, 6.0), 30.0),
    };
    let rad = radius();
    let contrast = a.theme == ThemePreset::HighContrast;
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
        s.item_spacing = spacing;
        s.button_padding = pad;
        s.interact_size = Vec2::new(40.0, height);
        s.window_margin = Margin::same(16);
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
        v.window_stroke = Stroke::new(1.0, pal.border_hi.gamma_multiply(0.8));
        v.window_corner_radius = CornerRadius::same(card_radius().saturating_add(4));
        v.menu_corner_radius = CornerRadius::same(card_radius());
        v.window_shadow = Shadow {
            offset: [0, 12],
            blur: 40,
            spread: 0,
            color: Color32::from_black_alpha(if dark { 150 } else { 50 }),
        };
        v.popup_shadow = Shadow {
            offset: [0, 6],
            blur: 18,
            spread: 0,
            color: Color32::from_black_alpha(if dark { 120 } else { 40 }),
        };
        v.extreme_bg_color = if dark { pal.bg } else { pal.surface };
        v.faint_bg_color = pal.surface;
        v.hyperlink_color = pal.accent;
        v.warn_fg_color = pal.warn;
        v.error_fg_color = pal.danger;
        v.selection.bg_fill = pal.accent.gamma_multiply(0.35);
        v.selection.stroke = Stroke::new(1.0, pal.accent);
        v.slider_trailing_fill = true;

        let r = CornerRadius::same(rad);
        let line = if contrast { 1.5 } else { 1.0 };
        let w = &mut v.widgets;
        w.noninteractive.bg_fill = pal.panel;
        w.noninteractive.weak_bg_fill = pal.panel;
        w.noninteractive.bg_stroke = Stroke::new(line, pal.border);
        w.noninteractive.fg_stroke = Stroke::new(1.0, pal.text);
        w.noninteractive.corner_radius = r;

        w.inactive.bg_fill = pal.surface_hi;
        w.inactive.weak_bg_fill = pal.surface;
        w.inactive.bg_stroke = Stroke::new(line, pal.border);
        w.inactive.fg_stroke = Stroke::new(1.0, pal.text);
        w.inactive.corner_radius = r;

        w.hovered.bg_fill = pal.hover;
        w.hovered.weak_bg_fill = pal.surface_hi;
        w.hovered.bg_stroke = Stroke::new(line, pal.accent.gamma_multiply(0.7));
        w.hovered.fg_stroke = Stroke::new(1.5, pal.text);
        w.hovered.corner_radius = r;
        w.hovered.expansion = 0.0;

        w.active.bg_fill = pal.active;
        w.active.weak_bg_fill = pal.hover;
        w.active.bg_stroke = Stroke::new(line, pal.accent);
        w.active.fg_stroke = Stroke::new(1.5, pal.text);
        w.active.corner_radius = r;
        w.active.expansion = 0.0;

        w.open.weak_bg_fill = pal.surface_hi;
        w.open.corner_radius = r;
    });
}

/// A rounded card that groups related controls.
/// A dialog window that always fits on the screen: centred, never wider
/// or taller than the window, scrolling when the content is taller.
pub fn window<'a>(ctx: &egui::Context, title: impl Into<egui::WidgetText>) -> egui::Window<'a> {
    let screen = ctx.content_rect();
    egui::Window::new(title)
        .collapsible(false)
        .pivot(egui::Align2::CENTER_CENTER)
        .default_pos(screen.center())
        .constrain(true)
        .max_width((screen.width() - 32.0).max(200.0))
        .max_height((screen.height() - 56.0).max(200.0))
}

/// A dialog that sizes to its content (up to the screen); put the content
/// in [`fit_body`] so a tall one scrolls.
pub fn dialog<'a>(ctx: &egui::Context, title: impl Into<egui::WidgetText>) -> egui::Window<'a> {
    window(ctx, title).auto_sized()
}

/// A dialog's body: its natural height, scrolling once it would be taller
/// than the screen. (A window's own scrolling never grows past its first
/// height, so dialogs that size to their content use this instead.)
pub fn fit_body<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let max_h = (ui.ctx().content_rect().height() - 130.0).max(160.0);
    egui::ScrollArea::vertical()
        .max_height(max_h)
        .auto_shrink([true, true])
        .show(ui, add)
        .inner
}

/// A width for dialog content: `want`, or less on a small window.
pub fn fit_width(ctx: &egui::Context, want: f32) -> f32 {
    want.min(ctx.content_rect().width() - 64.0).max(240.0)
}

/// Paints one line of text, cut short with "…" if wider than `max_w`.
/// Returns the painted rectangle.
pub fn text_elided(
    p: &egui::Painter,
    pos: egui::Pos2,
    align: egui::Align2,
    text: &str,
    font: egui::FontId,
    color: Color32,
    max_w: f32,
) -> Rect {
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_string(), font, color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(max_w.max(8.0));
    let galley = p.layout_job(job);
    let rect = align.anchor_size(pos, galley.size());
    p.galley(rect.min, galley, color);
    rect
}

/// A one-line label cut short with "…" so that `reserve` points stay free
/// to its right (for buttons on the same row). Hovering shows it all.
pub fn label_fit(
    ui: &mut egui::Ui,
    text: impl Into<egui::WidgetText>,
    reserve: f32,
) -> egui::Response {
    let w = (ui.available_width() - reserve).max(24.0);
    ui.scope(|ui| {
        ui.set_max_width(w);
        ui.add(egui::Label::new(text).truncate())
    })
    .inner
}

pub fn card() -> egui::Frame {
    let dark = is_dark();
    egui::Frame::new()
        .fill(surface())
        .stroke(Stroke::new(1.0, border()))
        .corner_radius(CornerRadius::same(card_radius()))
        .inner_margin(Margin::same(12))
        .shadow(Shadow {
            offset: [0, 2],
            blur: 10,
            spread: 0,
            color: Color32::from_black_alpha(if dark { 60 } else { 18 }),
        })
}

/// A card that stands out (selected, or in use): accent outline and glow.
pub fn card_active() -> egui::Frame {
    let glow = glow_on();
    card().stroke(Stroke::new(1.5, accent())).shadow(Shadow {
        offset: [0, 0],
        blur: if glow { 18 } else { 0 },
        spread: 0,
        color: accent().gamma_multiply(if glow { 0.35 } else { 0.0 }),
    })
}

/// Small uppercase label above a group of controls.
pub fn section_label(ui: &mut egui::Ui, text: &str) {
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(Vec2::new(3.0, 11.0), egui::Sense::hover());
        ui.painter().rect_filled(r, 1.5, accent());
        ui.label(
            egui::RichText::new(text.to_uppercase())
                .size(10.5)
                .color(muted())
                .strong(),
        );
    });
}

/// A layer colour, as shown in the interface.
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
    .stroke(Stroke::new(1.0, accent().gamma_multiply(0.8)))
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

/// Fills `rect` with a vertical gradient.
pub fn gradient_v(p: &egui::Painter, rect: Rect, top: Color32, bottom: Color32) {
    let mut m = Mesh::default();
    m.colored_vertex(rect.left_top(), top);
    m.colored_vertex(rect.right_top(), top);
    m.colored_vertex(rect.left_bottom(), bottom);
    m.colored_vertex(rect.right_bottom(), bottom);
    m.add_triangle(0, 1, 2);
    m.add_triangle(1, 3, 2);
    p.add(m);
}

/// Fills `rect` with a horizontal gradient.
pub fn gradient_h(p: &egui::Painter, rect: Rect, left: Color32, right: Color32) {
    let mut m = Mesh::default();
    m.colored_vertex(rect.left_top(), left);
    m.colored_vertex(rect.right_top(), right);
    m.colored_vertex(rect.left_bottom(), left);
    m.colored_vertex(rect.right_bottom(), right);
    m.add_triangle(0, 1, 2);
    m.add_triangle(1, 3, 2);
    p.add(m);
}

/// A soft radial glow: bright in the middle, fading to nothing at `radius`.
pub fn glow(p: &egui::Painter, center: Pos2, radius: f32, color: Color32) {
    const N: usize = 32;
    let mut m = Mesh::default();
    m.colored_vertex(center, color);
    for i in 0..=N {
        let a = i as f32 / N as f32 * std::f32::consts::TAU;
        m.colored_vertex(center + radius * Vec2::angled(a), Color32::TRANSPARENT);
    }
    for i in 1..=N as u32 {
        m.add_triangle(0, i, i + 1);
    }
    p.add(m);
}

/// The OpenLaser logo, loaded once.
pub fn logo(ctx: &egui::Context) -> egui::TextureHandle {
    let id = egui::Id::unique("openlaser-logo");
    if let Some(t) = ctx.data(|d| d.get_temp::<egui::TextureHandle>(id)) {
        return t;
    }
    let png = include_bytes!("../assets/icon-256.png");
    let img = image::load_from_memory(png)
        .map(|i| i.into_rgba8())
        .unwrap_or_else(|_| image::RgbaImage::new(1, 1));
    let (w, h) = img.dimensions();
    let ci = egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], img.as_raw());
    let t = ctx.load_texture("openlaser-logo", ci, egui::TextureOptions::LINEAR);
    ctx.data_mut(|d| d.insert_temp(id, t.clone()));
    t
}

/// The wordmark: "Open" in text colour, "Laser" in the accent.
pub fn wordmark(size: f32) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob::default();
    let font = FontId::proportional(size);
    job.append(
        "Open",
        0.0,
        egui::TextFormat {
            font_id: font.clone(),
            color: text(),
            ..Default::default()
        },
    );
    job.append(
        "Laser",
        0.0,
        egui::TextFormat {
            font_id: font,
            color: accent(),
            ..Default::default()
        },
    );
    job
}
