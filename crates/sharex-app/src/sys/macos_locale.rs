//! macOS: the user's UI language as .NET's `CultureInfo.CurrentUICulture` has it there. .NET on Apple systems reads
//! the current `NSLocale` (`DetectDefaultAppleLocaleName` in `pal_locale.m`), not the `LANG` family of variables,
//! which an app started from Finder or the Dock doesn't get (#1417).

/// The current locale's name: its language and country (`en-FR`, `zh-CN`), or its identifier when either is missing.
pub fn system_language() -> String {
    let locale = objc2_foundation::NSLocale::currentLocale();
    let language = locale.languageCode().to_string();
    // .NET reads `countryCode`; `regionCode` replaces it from macOS 13 (ShareX needs 13.4) with the same value.
    let country = locale.regionCode().map(|c| c.to_string());
    let identifier = locale.localeIdentifier().to_string();
    locale_name(&language, country.as_deref(), &identifier)
}

/// `DetectDefaultAppleLocaleName`: `language-country` when both are known, else the locale identifier without its
/// keywords (`de@calendar=japanese` is `de`), with `_` turned into `-` as a culture name has it. Nothing at all gives
/// English.
fn locale_name(language: &str, country: Option<&str>, identifier: &str) -> String {
    let name = match country {
        Some(country) if !language.is_empty() && !country.is_empty() => format!("{language}-{country}"),
        _ => identifier.split('@').next().unwrap_or_default().replace('_', "-"),
    };
    if name.is_empty() { "en".into() } else { name }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_locale_gives_language_and_country() {
        assert_eq!(locale_name("en", Some("FR"), "en_FR"), "en-FR");
        assert_eq!(locale_name("zh", Some("TW"), "zh-Hant_TW"), "zh-TW");
        // Without a country (a language-only locale), the identifier.
        assert_eq!(locale_name("de", None, "de"), "de");
        // Keywords on a language-only locale are left out, so the language still matches a catalog.
        assert_eq!(locale_name("de", None, "de@calendar=japanese"), "de");
        assert_eq!(locale_name("", None, "@calendar=japanese"), "en");
        assert_eq!(locale_name("", None, ""), "en");
    }

    /// The real locale: some name on any Mac.
    #[test]
    fn the_system_language_is_read() {
        assert!(!system_language().is_empty());
    }
}
