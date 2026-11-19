//! ShareX UI building blocks for GPUI: the theme global, icons, and controls styled like the Avalonia
//! ShareX controls (`ShareX.Avalonia/Theming/ControlStyles.axaml`).

pub mod controls;
pub mod dialog;
pub mod fields;
pub mod flyout;
pub mod form;
pub mod settings;
pub mod icon;
pub mod menu;
pub mod tooltip;
pub mod vector;

pub use icon::{icon, Icon};

use gpui::{App, Global, Hsla, Rgba};
use sharex_icons::IconPack;
use sharex_theme::{Palette, Rgba8, ThemeKind};

/// The current theme, as a GPUI global.
#[derive(Clone, Debug)]
pub struct Theme {
    pub palette: Palette,
    pub icon_pack: IconPack,
    /// The UI font family: Segoe UI where available, otherwise Inter.
    pub font_family: &'static str,
    /// The font's natural line spacing relative to its size, which Avalonia uses for `TextBlock` lines
    /// (Segoe UI: (2210 + 514) / 2048; Inter: 1.21).
    pub line_height: f32,
}

impl Global for Theme {}

impl Theme {
    pub fn new(kind: ThemeKind) -> Self {
        let font_family = default_font_family();
        let line_height = if font_family == "Segoe UI" { 2724.0 / 2048.0 } else { 1.21 };
        Self { palette: Palette::get(kind), icon_pack: IconPack::Modern, font_family, line_height }
    }

    pub fn get(cx: &App) -> &Theme {
        cx.global::<Theme>()
    }

    pub fn init(cx: &mut App, kind: ThemeKind) {
        cx.set_global(Theme::new(kind));
    }
}

/// `ShareX.FontFamily.Default`: `Segoe UI, Inter`.
fn default_font_family() -> &'static str {
    if cfg!(target_os = "windows") { "Segoe UI" } else { "Inter" }
}

/// Converts a theme color to a GPUI color.
pub fn rgba8(c: Rgba8) -> Rgba {
    Rgba { r: c.r as f32 / 255.0, g: c.g as f32 / 255.0, b: c.b as f32 / 255.0, a: c.a as f32 / 255.0 }
}

pub fn hsla(c: Rgba8) -> Hsla {
    rgba8(c).into()
}

/// `ShareX.Brush.Accent`: the accent gradient from the top-left to the bottom-right corner.
pub fn accent_gradient(p: &Palette) -> gpui::Background {
    gpui::linear_gradient(135.0, gpui::linear_color_stop(hsla(p.accent_start), 0.0), gpui::linear_color_stop(hsla(p.accent_end), 1.0))
        .color_space(gpui::ColorSpace::Srgb)
}
