//! ShareX theme tokens.
//!
//! The values mirror `ShareX.Avalonia/Theming/ShareXTheme.axaml` (colors) and `ControlStyles.axaml` /
//! `CompactMode.axaml` (spacing). The crate has no UI dependency: colors are plain RGBA values so the
//! same tokens serve the GPUI views and the CPU renderer.

pub mod accent;
pub mod choice;

pub use accent::AccentPalette;
pub use choice::{accent_color, theme_kind, ThemeChoice};

/// `ApplicationThemeOptions.DefaultAccentColorHex`.
pub const DEFAULT_ACCENT: Rgba8 = Rgba8::rgb(0x09AAFF);

/// An sRGB color with straight alpha.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Rgba8 {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Rgba8 {
    pub const TRANSPARENT: Rgba8 = Rgba8::argb(0x00000000);
    pub const WHITE: Rgba8 = Rgba8::rgb(0xFFFFFF);
    pub const BLACK: Rgba8 = Rgba8::rgb(0x000000);

    /// An opaque color from `0xRRGGBB`.
    pub const fn rgb(hex: u32) -> Self {
        Self { r: (hex >> 16) as u8, g: (hex >> 8) as u8, b: hex as u8, a: 0xFF }
    }

    /// A color from `0xAARRGGBB`, the order XAML uses.
    pub const fn argb(hex: u32) -> Self {
        Self { r: (hex >> 16) as u8, g: (hex >> 8) as u8, b: hex as u8, a: (hex >> 24) as u8 }
    }

    pub const fn with_alpha(self, a: u8) -> Self {
        Self { a, ..self }
    }

    /// Parses `#RGB`, `#ARGB`, `#RRGGBB` or `#AARRGGBB` (the XAML and ShareX settings formats).
    pub fn parse(text: &str) -> Option<Self> {
        let hex = text.trim().strip_prefix('#')?;
        // Only ASCII hex digits, so the byte slices below stay on character boundaries.
        if !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        let digit = |i: usize| u8::from_str_radix(&hex[i..i + 1], 16).ok().map(|d| d * 17);
        let byte = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).ok();
        Some(match hex.len() {
            3 => Self { r: digit(0)?, g: digit(1)?, b: digit(2)?, a: 0xFF },
            4 => Self { a: digit(0)?, r: digit(1)?, g: digit(2)?, b: digit(3)? },
            6 => Self { r: byte(0)?, g: byte(2)?, b: byte(4)?, a: 0xFF },
            8 => Self { a: byte(0)?, r: byte(2)?, g: byte(4)?, b: byte(6)? },
            _ => return None,
        })
    }

    /// `#AARRGGBB`, as ShareX stores colors.
    pub fn to_hex_argb(self) -> String {
        format!("#{:02X}{:02X}{:02X}{:02X}", self.a, self.r, self.g, self.b)
    }

    /// `0xRRGGBBAA`, the order GPUI's `rgba()` takes.
    pub const fn to_u32_rgba(self) -> u32 {
        (self.r as u32) << 24 | (self.g as u32) << 16 | (self.b as u32) << 8 | self.a as u32
    }

    /// Relative luminance in 0..1 (Rec. 709 weights on gamma-encoded values, as ShareX uses).
    pub fn luminance(self) -> f32 {
        (0.2126 * self.r as f32 + 0.7152 * self.g as f32 + 0.0722 * self.b as f32) / 255.0
    }
}

/// Light or dark ShareX theme.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ThemeKind {
    #[default]
    Dark,
    Light,
}

/// The `ShareX.Color.*` / `ShareX.Brush.*` resources of one theme.
#[derive(Clone, Debug, PartialEq)]
pub struct Palette {
    pub kind: ThemeKind,

    pub accent_start: Rgba8,
    pub accent_end: Rgba8,
    pub accent_foreground: Rgba8,
    pub accent_text: Rgba8,
    pub accent_border: Rgba8,
    pub accent_icon: Rgba8,
    /// `SystemAccentColorLight1`: the hovered primary button.
    pub accent_light1: Rgba8,
    /// `SystemAccentColorDark1`: the pressed primary button.
    pub accent_dark1: Rgba8,
    pub link: Rgba8,

    pub text: Rgba8,
    pub text_secondary: Rgba8,
    pub status_success: Rgba8,
    pub status_error: Rgba8,

    pub background_main: Rgba8,
    pub background_panel: Rgba8,
    pub background_popup: Rgba8,
    pub background_menu: Rgba8,
    pub background_toolbar: Rgba8,

    pub border: Rgba8,
    pub control_background: Rgba8,
    pub control_background_hover: Rgba8,
    pub control_border: Rgba8,
    pub control_background_disabled: Rgba8,
    pub separator: Rgba8,

    pub task_cancel_background: Rgba8,
    pub task_cancel_border: Rgba8,
    pub task_continue_background: Rgba8,
    pub task_continue_border: Rgba8,
    pub task_foreground: Rgba8,

    pub overlay_soft: Rgba8,
    pub overlay_modal: Rgba8,

    /// The two colors of `ShareX.Brush.Checkered` (30px tiles of 15px squares) and `Checkered.Small` (8/4px).
    pub checker_base: Rgba8,
    pub checker_alt: Rgba8,
}

impl Palette {
    pub fn get(kind: ThemeKind) -> Palette {
        match kind {
            ThemeKind::Dark => Self::dark(),
            ThemeKind::Light => Self::light(),
        }
    }

    pub fn is_dark(&self) -> bool {
        self.kind == ThemeKind::Dark
    }

    /// ShareX Dark with the default accent.
    pub fn dark() -> Palette {
        Self::dark_base().with_accent(DEFAULT_ACCENT)
    }

    /// ShareX Light with the default accent.
    pub fn light() -> Palette {
        Self::light_base().with_accent(DEFAULT_ACCENT)
    }

    /// The theme `kind` with the colors derived from `accent` (`ThemeManager.ApplyAccentColor`).
    pub fn with_kind_and_accent(kind: ThemeKind, accent: Rgba8) -> Palette {
        match kind {
            ThemeKind::Dark => Self::dark_base(),
            ThemeKind::Light => Self::light_base(),
        }
        .with_accent(accent)
    }

    /// The theme backgrounds that accent colored text and indicators are drawn on (`ThemeManager.AccentSurfaceKeys`).
    pub fn accent_surfaces(&self) -> [Rgba8; 7] {
        [
            self.background_main,
            self.background_panel,
            self.background_popup,
            self.background_menu,
            self.background_toolbar,
            self.control_background,
            self.control_background_hover,
        ]
    }

    /// Replaces the accent colors with the ones derived from `accent` for this theme's surfaces.
    pub fn with_accent(mut self, accent: Rgba8) -> Palette {
        let a = AccentPalette::new(accent, &self.accent_surfaces()).expect("a palette always has surfaces");
        self.accent_start = a.fill_start;
        self.accent_end = a.fill_end;
        self.accent_foreground = a.on_fill;
        self.accent_text = a.text;
        self.accent_border = a.border;
        self.accent_icon = a.icon();
        self.accent_light1 = a.fill_light[0];
        self.accent_dark1 = a.fill_dark[0];
        self.link = a.text;
        self
    }

    /// ShareX Dark before the accent colors are derived (`with_accent` fills them in).
    fn dark_base() -> Palette {
        let accent = DEFAULT_ACCENT;
        Palette {
            kind: ThemeKind::Dark,
            accent_start: accent,
            accent_end: accent,
            accent_foreground: accent,
            accent_text: accent,
            accent_border: accent,
            accent_icon: accent,
            accent_light1: accent,
            accent_dark1: accent,
            link: accent,

            text: Rgba8::rgb(0xD8DADB),
            text_secondary: Rgba8::rgb(0xD8DADB),
            status_success: Rgba8::rgb(0x79B58A),
            status_error: Rgba8::rgb(0xD07C7C),

            background_main: Rgba8::rgb(0x272727),
            background_panel: Rgba8::rgb(0x242424),
            background_popup: Rgba8::rgb(0x2E2E2E),
            background_menu: Rgba8::rgb(0x2B2B2B),
            background_toolbar: Rgba8::rgb(0x222222),

            border: Rgba8::rgb(0x1F1F1F),
            control_background: Rgba8::rgb(0x2E2E2E),
            control_background_hover: Rgba8::rgb(0x3A3A3A),
            control_border: Rgba8::rgb(0x1F1F1F),
            control_background_disabled: Rgba8::rgb(0x383838),
            separator: Rgba8::rgb(0x333333),

            task_cancel_background: Rgba8::rgb(0xDC2626),
            task_cancel_border: Rgba8::rgb(0xEF4444),
            task_continue_background: Rgba8::rgb(0x10B981),
            task_continue_border: Rgba8::rgb(0x13DD9A),
            task_foreground: Rgba8::rgb(0xFFFFFF),

            overlay_soft: Rgba8::argb(0x30000000),
            overlay_modal: Rgba8::argb(0x80000000),

            checker_base: Rgba8::rgb(0x272727),
            checker_alt: Rgba8::rgb(0x2E2E2E),
        }
    }

    /// ShareX Light before the accent colors are derived.
    fn light_base() -> Palette {
        let accent = DEFAULT_ACCENT;
        Palette {
            kind: ThemeKind::Light,
            accent_start: accent,
            accent_end: accent,
            accent_foreground: accent,
            accent_text: accent,
            accent_border: accent,
            accent_icon: accent,
            accent_light1: accent,
            accent_dark1: accent,
            link: accent,

            text: Rgba8::rgb(0x4E4E4E),
            text_secondary: Rgba8::rgb(0x4E4E4E),
            status_success: Rgba8::rgb(0x4F8A63),
            status_error: Rgba8::rgb(0xB85F66),

            background_main: Rgba8::rgb(0xF5F5F7),
            background_panel: Rgba8::rgb(0xFDFDFD),
            background_popup: Rgba8::rgb(0xFDFDFD),
            background_menu: Rgba8::rgb(0xF2F2F2),
            background_toolbar: Rgba8::rgb(0xFDFDFD),

            border: Rgba8::rgb(0xE5E5E8),
            control_background: Rgba8::rgb(0xF5F5F7),
            control_background_hover: Rgba8::rgb(0xEBEBEF),
            control_border: Rgba8::rgb(0xDBDBDF),
            control_background_disabled: Rgba8::rgb(0xAEAEB2),
            separator: Rgba8::rgb(0xE3E3E3),

            task_cancel_background: Rgba8::rgb(0xDC2626),
            task_cancel_border: Rgba8::rgb(0xEF4444),
            task_continue_background: Rgba8::rgb(0x10B981),
            task_continue_border: Rgba8::rgb(0x13DD9A),
            task_foreground: Rgba8::rgb(0xFFFFFF),

            overlay_soft: Rgba8::argb(0x30000000),
            overlay_modal: Rgba8::argb(0x80000000),

            checker_base: Rgba8::rgb(0xFFFFFF),
            checker_alt: Rgba8::rgb(0xEBEBEB),
        }
    }
}

/// Moves `from` toward `to` by `amount` (0..1) per channel, as `AccentPalette.Approach` does.
pub fn approach(from: Rgba8, to: Rgba8, amount: f32) -> Rgba8 {
    let mix = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * amount).round().clamp(0.0, 255.0) as u8;
    Rgba8 { r: mix(from.r, to.r), g: mix(from.g, to.g), b: mix(from.b, to.b), a: from.a }
}

/// Font families. `Segoe UI` is used where installed (Windows); elsewhere the bundled Inter, as Avalonia does.
pub mod fonts {
    pub const DEFAULT_FAMILY: &str = "Segoe UI";
    pub const FALLBACK_FAMILY: &str = "Inter";
    pub const MONOSPACE_FAMILIES: &[&str] = &["Cascadia Mono", "Consolas", "Courier New", "Monospace"];
    /// `ShareX.FontSize.Default`.
    pub const DEFAULT_SIZE: f32 = 13.0;
}

/// A XAML `Thickness`: left, top, right, bottom.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Thickness {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

impl Thickness {
    pub const fn all(v: f32) -> Self {
        Self { left: v, top: v, right: v, bottom: v }
    }
    pub const fn hv(h: f32, v: f32) -> Self {
        Self { left: h, top: v, right: h, bottom: v }
    }
    pub const fn ltrb(left: f32, top: f32, right: f32, bottom: f32) -> Self {
        Self { left, top, right, bottom }
    }
}

/// The `ShareX.Density.*` spacing resources. [`Density::blend`] interpolates between the default and compact
/// ends the way `ThemeManager` blends `ControlStyles.axaml` with `CompactMode.axaml`.
#[derive(Clone, Debug, PartialEq)]
pub struct Density {
    pub nav_min_width: f32,
    pub nav_panel_margin: Thickness,
    pub nav_button_height: f32,
    pub nav_button_padding: Thickness,
    pub nav_label_margin: Thickness,
    pub menu_padding: Thickness,
    pub menu_item_height: f32,
    pub menu_item_padding: Thickness,
    pub menu_separator_margin: Thickness,
    pub settings_page_margin: Thickness,
    pub settings_page_title_font_size: f32,
    pub settings_section_title_font_size: f32,
    pub settings_card_padding: Thickness,
    pub settings_control_min_height: f32,
    pub settings_window_width: f32,
}

impl Density {
    pub fn default_spacing() -> Self {
        Self {
            nav_min_width: 210.0,
            nav_panel_margin: Thickness::ltrb(6.0, 6.0, 6.0, 0.0),
            nav_button_height: 30.0,
            nav_button_padding: Thickness::hv(8.0, 2.0),
            nav_label_margin: Thickness::ltrb(7.0, 0.0, 0.0, 0.0),
            menu_padding: Thickness::hv(6.0, 2.0),
            menu_item_height: 28.0,
            menu_item_padding: Thickness::hv(7.0, 2.0),
            menu_separator_margin: Thickness::hv(6.0, 2.0),
            settings_page_margin: Thickness::ltrb(28.0, 24.0, 28.0, 32.0),
            settings_page_title_font_size: 24.0,
            settings_section_title_font_size: 15.0,
            settings_card_padding: Thickness::all(12.0),
            settings_control_min_height: 32.0,
            settings_window_width: 950.0,
        }
    }

    pub fn compact() -> Self {
        Self {
            nav_min_width: 180.0,
            nav_panel_margin: Thickness::ltrb(4.0, 4.0, 4.0, 0.0),
            nav_button_height: 24.0,
            nav_button_padding: Thickness::hv(6.0, 0.0),
            nav_label_margin: Thickness::ltrb(5.0, 0.0, 0.0, 0.0),
            menu_padding: Thickness::all(2.0),
            menu_item_height: 22.0,
            menu_item_padding: Thickness::hv(5.0, 0.0),
            menu_separator_margin: Thickness::hv(4.0, 2.0),
            settings_page_margin: Thickness::ltrb(18.0, 12.0, 18.0, 16.0),
            settings_page_title_font_size: 19.0,
            settings_section_title_font_size: 14.0,
            settings_card_padding: Thickness::hv(10.0, 6.0),
            settings_control_min_height: 26.0,
            settings_window_width: 840.0,
        }
    }

    /// `amount` 0 is the default spacing, 1 the compact end.
    pub fn blend(amount: f32) -> Self {
        let (a, b) = (Self::default_spacing(), Self::compact());
        let t = amount.clamp(0.0, 1.0);
        let f = |x: f32, y: f32| x + (y - x) * t;
        let th = |x: Thickness, y: Thickness| Thickness {
            left: f(x.left, y.left),
            top: f(x.top, y.top),
            right: f(x.right, y.right),
            bottom: f(x.bottom, y.bottom),
        };
        Self {
            nav_min_width: f(a.nav_min_width, b.nav_min_width),
            nav_panel_margin: th(a.nav_panel_margin, b.nav_panel_margin),
            nav_button_height: f(a.nav_button_height, b.nav_button_height),
            nav_button_padding: th(a.nav_button_padding, b.nav_button_padding),
            nav_label_margin: th(a.nav_label_margin, b.nav_label_margin),
            menu_padding: th(a.menu_padding, b.menu_padding),
            menu_item_height: f(a.menu_item_height, b.menu_item_height),
            menu_item_padding: th(a.menu_item_padding, b.menu_item_padding),
            menu_separator_margin: th(a.menu_separator_margin, b.menu_separator_margin),
            settings_page_margin: th(a.settings_page_margin, b.settings_page_margin),
            settings_page_title_font_size: f(a.settings_page_title_font_size, b.settings_page_title_font_size),
            settings_section_title_font_size: f(a.settings_section_title_font_size, b.settings_section_title_font_size),
            settings_card_padding: th(a.settings_card_padding, b.settings_card_padding),
            settings_control_min_height: f(a.settings_control_min_height, b.settings_control_min_height),
            settings_window_width: f(a.settings_window_width, b.settings_window_width),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_xaml_colors() {
        assert_eq!(Rgba8::parse("#80000000"), Some(Rgba8::argb(0x80000000)));
        assert_eq!(Rgba8::parse("#ef4444"), Some(Rgba8::rgb(0xEF4444)));
        assert_eq!(Rgba8::parse("#fff"), Some(Rgba8::WHITE));
        assert_eq!(Rgba8::argb(0x80102030).to_hex_argb(), "#80102030");
    }

    #[test]
    fn blend_ends() {
        assert_eq!(Density::blend(0.0), Density::default_spacing());
        assert_eq!(Density::blend(1.0), Density::compact());
    }
}
