//! Which theme and accent apply, from the settings and what the system reports
//! (`ThemeManager.ApplyConfiguredSettings`, `ApplicationThemeOptions.AccentColor`).

use crate::{Palette, Rgba8, ThemeKind, DEFAULT_ACCENT};

/// `ThemeManager.IsLightTheme`: a theme name is light when it contains "Light" in any case; anything else, an empty
/// name included, is dark.
pub fn theme_kind(name: &str) -> ThemeKind {
    if name.to_ascii_lowercase().contains("light") { ThemeKind::Light } else { ThemeKind::Dark }
}

/// `ApplicationThemeOptions.AccentColor`: the saved `AccentColorHex`, or the default accent when it does not parse or
/// is fully transparent. The reference also reads named colors (`Red`); the app only ever saves hex.
pub fn accent_color(hex: &str) -> Rgba8 {
    Rgba8::parse(hex).filter(|c| c.a > 0).unwrap_or(DEFAULT_ACCENT)
}

/// The theme settings (`ApplicationThemeOptions`) and the system's colors (`PlatformColorValues`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ThemeChoice<'a> {
    /// `Theme`: `Dark` or `Light`.
    pub theme: &'a str,
    pub use_system_theme: bool,
    /// `AccentColorHex`.
    pub accent_hex: &'a str,
    pub use_system_accent_color: bool,
    /// The system's light or dark preference, `None` where it cannot be read.
    pub system_kind: Option<ThemeKind>,
    /// The system's accent color, `None` where it cannot be read.
    pub system_accent: Option<Rgba8>,
}

impl ThemeChoice<'_> {
    /// `MapSystemTheme` or `MapConfiguredTheme`: the system's preference while following it and the system reports
    /// one, otherwise the configured theme.
    pub fn kind(&self) -> ThemeKind {
        match self.system_kind {
            Some(kind) if self.use_system_theme => kind,
            _ => theme_kind(self.theme),
        }
    }

    /// The system's accent while following it and the system reports a visible one, otherwise the configured accent.
    pub fn accent(&self) -> Rgba8 {
        match self.system_accent {
            Some(c) if self.use_system_accent_color && c.a > 0 => c,
            _ => accent_color(self.accent_hex),
        }
    }

    pub fn palette(&self) -> Palette {
        Palette::with_kind_and_accent(self.kind(), self.accent())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn choice() -> ThemeChoice<'static> {
        ThemeChoice {
            theme: "Dark",
            use_system_theme: false,
            accent_hex: "#09AAFF",
            use_system_accent_color: false,
            system_kind: Some(ThemeKind::Light),
            system_accent: Some(Rgba8::rgb(0x0078D4)),
        }
    }

    #[test]
    fn theme_names() {
        assert_eq!(theme_kind("Dark"), ThemeKind::Dark);
        assert_eq!(theme_kind("Light"), ThemeKind::Light);
        assert_eq!(theme_kind("light"), ThemeKind::Light);
        assert_eq!(theme_kind("ShareXLight"), ThemeKind::Light);
        assert_eq!(theme_kind(""), ThemeKind::Dark);
        assert_eq!(theme_kind("Blue"), ThemeKind::Dark);
    }

    #[test]
    fn accent_parsing_falls_back_to_the_default() {
        assert_eq!(accent_color("#FF0078D4"), Rgba8::rgb(0x0078D4));
        assert_eq!(accent_color("#0078D4"), Rgba8::rgb(0x0078D4));
        // Translucent accents keep their alpha here; the palette makes them opaque.
        assert_eq!(accent_color("#800078D4"), Rgba8::argb(0x800078D4));
        assert_eq!(accent_color("#000078D4"), DEFAULT_ACCENT);
        // Not hex, and not ASCII: no panic on a character boundary.
        assert_eq!(accent_color("#é12"), DEFAULT_ACCENT);
        assert_eq!(accent_color("#+12"), DEFAULT_ACCENT);
        assert_eq!(accent_color("nonsense"), DEFAULT_ACCENT);
        assert_eq!(accent_color(""), DEFAULT_ACCENT);
    }

    #[test]
    fn configured_theme_and_accent() {
        let c = choice();
        assert_eq!(c.kind(), ThemeKind::Dark);
        assert_eq!(c.accent(), DEFAULT_ACCENT);
        assert_eq!(c.palette(), Palette::dark());
    }

    #[test]
    fn system_theme_is_followed_when_reported() {
        let c = ThemeChoice { use_system_theme: true, ..choice() };
        assert_eq!(c.kind(), ThemeKind::Light);
        // Nothing reported: the configured theme.
        assert_eq!(ThemeChoice { system_kind: None, ..c }.kind(), ThemeKind::Dark);
    }

    #[test]
    fn system_accent_is_followed_when_visible() {
        let c = ThemeChoice { use_system_accent_color: true, ..choice() };
        assert_eq!(c.accent(), Rgba8::rgb(0x0078D4));
        assert_eq!(c.palette().accent_icon, Rgba8::rgb(0x0078D4));
        assert_eq!(ThemeChoice { system_accent: None, ..c }.accent(), DEFAULT_ACCENT);
        assert_eq!(ThemeChoice { system_accent: Some(Rgba8::TRANSPARENT), ..c }.accent(), DEFAULT_ACCENT);
    }
}
