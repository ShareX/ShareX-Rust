//! macOS: the user's UI language as .NET's `CultureInfo.CurrentUICulture` has it there. .NET on Apple systems reads
//! the current `NSLocale` (`DetectDefaultAppleLocaleName` in `pal_locale.m`), not the `LANG` family of variables,
//! which an app started from Finder or the Dock doesn't get (#1417).

/// The current locale's name: its language, script and country (`en-FR`, `zh-Hant-CN`), or its identifier when the
/// language or the country is missing.
pub fn system_language() -> String {
    let locale = objc2_foundation::NSLocale::currentLocale();
    let language = locale.languageCode().to_string();
    let script = locale.scriptCode().map(|s| s.to_string());
    // .NET reads `countryCode`; `regionCode` replaces it from macOS 13 (ShareX needs 13.4) with the same value.
    let country = locale.regionCode().map(|c| c.to_string());
    let identifier = locale.localeIdentifier().to_string();
    locale_name(&language, script.as_deref(), country.as_deref(), &identifier)
}

/// `DetectDefaultAppleLocaleName`: `language-country` when both are known, else the locale identifier without its
/// keywords (`de@calendar=japanese` is `de`), with `_` turned into `-` as a culture name has it. Nothing at all gives
/// English. Unlike .NET, a Chinese locale's script is kept between them (`zh-Hant-CN`, D170): Traditional Chinese
/// with a region whose default script is Simplified (Chinese, Traditional with the region China mainland or
/// Singapore) would otherwise show Simplified Chinese (#1569). Other languages' scripts are left out, so a regional
/// catalog (`pt-BR`) is still found.
fn locale_name(language: &str, script: Option<&str>, country: Option<&str>, identifier: &str) -> String {
    let name = match country {
        Some(country) if !language.is_empty() && !country.is_empty() => match script.filter(|s| !s.is_empty() && language.eq_ignore_ascii_case("zh")) {
            Some(script) => format!("{language}-{script}-{country}"),
            None => format!("{language}-{country}"),
        },
        _ => identifier.split('@').next().unwrap_or_default().replace('_', "-"),
    };
    if name.is_empty() { "en".into() } else { name }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_locale_gives_language_and_country() {
        assert_eq!(locale_name("en", None, Some("FR"), "en_FR"), "en-FR");
        // The script stays (#1569): Traditional Chinese in China mainland is not Simplified.
        assert_eq!(locale_name("zh", Some("Hant"), Some("TW"), "zh-Hant_TW"), "zh-Hant-TW");
        assert_eq!(locale_name("zh", Some("Hant"), Some("CN"), "zh-Hant_CN"), "zh-Hant-CN");
        assert_eq!(locale_name("zh", Some("Hans"), Some("CN"), "zh-Hans_CN"), "zh-Hans-CN");
        assert_eq!(locale_name("pt", Some("Latn"), Some("BR"), "pt_BR"), "pt-BR");
        // Without a country (a language-only locale), the identifier.
        assert_eq!(locale_name("de", None, None, "de"), "de");
        assert_eq!(locale_name("zh", Some("Hant"), None, "zh-Hant"), "zh-Hant");
        // Keywords on a language-only locale are left out, so the language still matches a catalog.
        assert_eq!(locale_name("de", None, None, "de@calendar=japanese"), "de");
        assert_eq!(locale_name("", None, None, "@calendar=japanese"), "en");
        assert_eq!(locale_name("", None, None, ""), "en");
    }

    /// The real locale: some name on any Mac.
    #[test]
    fn the_system_language_is_read() {
        assert!(!system_language().is_empty());
    }
}
