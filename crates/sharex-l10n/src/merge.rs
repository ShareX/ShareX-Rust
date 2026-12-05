//! How each language gets the keys that exist only in the Rust app. `build.rs` includes this file, and the crate's
//! tests include it too, so the rules are tested without a build script.

use std::collections::BTreeMap;

/// Catalog name -> key -> text, for one language.
pub type Catalogs = BTreeMap<String, BTreeMap<String, String>>;

/// A Rust-only key that stands in for a translated ShareX string, because the ShareX text names something only Windows
/// has. A language with no translation of the Rust key shows the ShareX string's translation instead of English.
pub struct Fallback {
    pub catalog: &'static str,
    pub key: &'static str,
    pub from_catalog: &'static str,
    pub from_key: &'static str,
    /// Text replaced in the ShareX translation (a file name that is right on Windows only). A translation that
    /// does not contain it is not used.
    pub replace: Option<(&'static str, &'static str)>,
}

const fn fallback(catalog: &'static str, key: &'static str, from_catalog: &'static str, from_key: &'static str) -> Fallback {
    Fallback { catalog, key, from_catalog, from_key, replace: None }
}

/// Every Rust-only key that stands in for a translated ShareX string (DIFFERENCES.md D001, D009, D133 and D134).
/// Keys for windows ShareX doesn't have, and the playback errors of D129 (the ShareX text tells the user to install
/// Windows components), stay English until they are translated.
pub const FALLBACKS: &[Fallback] = &[
    fallback("main", "StartScreen_RunAtLogin", "main", "ApplicationSettingsForm_cbStartWithWindows_Text"),
    fallback("main", "ApplicationSettingsWindow_System", "main", "MainMenuBuilder_ToolCategorySystem"),
    fallback(
        "main",
        "ApplicationSettingsWindow_StartupDisabledInSystemSettings",
        "main",
        "ApplicationSettingsForm_cbStartWithWindows_DisabledByUser_Text",
    ),
    Fallback {
        replace: Some(("ffmpeg.exe", "ffmpeg")),
        ..fallback("screen_capture", "FFmpegOptionsWindow_Browse_for_ffmpeg_Unix", "screen_capture", "FFmpegOptionsWindow_Browse_for_ffmpeg")
    },
    Fallback {
        replace: Some(("ffmpeg.exe", "ffmpeg")),
        ..fallback("screen_capture", "FFmpegOptionsWindow_Path_to_ffmpeg_Unix", "screen_capture", "FFmpegOptionsWindow_Path_to_ffmpeg")
    },
    fallback(
        "screen_capture",
        "FFmpegOptionsWindow_Device_enumeration_failed_Unix",
        "screen_capture",
        "FFmpegOptionsWindow_Device_enumeration_failed",
    ),
    fallback("screen_capture", "FFmpegOptionsWindow_No_devices_found_Unix", "screen_capture", "FFmpegOptionsWindow_No_devices_found"),
    fallback("screen_capture", "FFmpegOptionsWindow_One_device_found_Unix", "screen_capture", "FFmpegOptionsWindow_One_device_found"),
    fallback(
        "screen_capture",
        "FFmpegOptionsWindow_Multiple_devices_found_Unix",
        "screen_capture",
        "FFmpegOptionsWindow_Multiple_devices_found",
    ),
];

fn get<'a>(catalogs: &'a Catalogs, catalog: &str, key: &str) -> Option<&'a String> {
    catalogs.get(catalog).and_then(|m| m.get(key)).filter(|v| !v.is_empty())
}

/// Adds the Rust-only keys to one language's `translated` catalogs: the language's own translation (`own`, from
/// `resx/<catalog>/Strings.<lang>.resx`) where it has one, otherwise the translation of the ShareX string a key stands
/// in for (`fallbacks`), unless that is missing or still the English text (`english`). A key left out falls back to
/// its English text at run time.
pub fn fill(translated: &mut Catalogs, own: Catalogs, english: &Catalogs, fallbacks: &[Fallback]) {
    for (catalog, keys) in own {
        let map = translated.entry(catalog).or_default();
        for (key, value) in keys.into_iter().filter(|(_, v)| !v.is_empty()) {
            map.insert(key, value);
        }
    }
    for f in fallbacks {
        if get(translated, f.catalog, f.key).is_some() {
            continue;
        }
        let Some(value) = get(translated, f.from_catalog, f.from_key) else { continue };
        if get(english, f.from_catalog, f.from_key) == Some(value) {
            continue;
        }
        let value = match f.replace {
            None => value.clone(),
            Some((from, to)) if value.contains(from) => value.replace(from, to),
            Some(_) => continue,
        };
        translated.entry(f.catalog.to_string()).or_default().insert(f.key.to_string(), value);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn catalogs(entries: &[(&str, &str, &str)]) -> Catalogs {
        let mut c = Catalogs::new();
        for (catalog, key, value) in entries {
            c.entry(catalog.to_string()).or_default().insert(key.to_string(), value.to_string());
        }
        c
    }

    const STARTUP: Fallback = fallback("main", "RunAtLogin", "main", "StartWithWindows");
    const PATH: Fallback =
        Fallback { replace: Some(("ffmpeg.exe", "ffmpeg")), ..fallback("sc", "Path_Unix", "sc", "Path") };

    fn english() -> Catalogs {
        catalogs(&[
            ("main", "StartWithWindows", "Run ShareX when Windows starts"),
            ("main", "RunAtLogin", "Run ShareX when you log in"),
            ("sc", "Path", "Path to ffmpeg.exe"),
            ("sc", "Path_Unix", "Path to ffmpeg"),
        ])
    }

    #[test]
    fn a_rust_only_key_takes_the_translated_sharex_string_it_stands_in_for() {
        let mut de = catalogs(&[("main", "StartWithWindows", "ShareX beim Starten von Windows ausführen")]);
        fill(&mut de, Catalogs::new(), &english(), &[STARTUP]);
        assert_eq!(get(&de, "main", "RunAtLogin").unwrap(), "ShareX beim Starten von Windows ausführen");
    }

    #[test]
    fn the_languages_own_translation_wins_over_the_sharex_string() {
        let mut de = catalogs(&[("main", "StartWithWindows", "ShareX beim Starten von Windows ausführen")]);
        let own = catalogs(&[("main", "RunAtLogin", "ShareX bei der Anmeldung ausführen")]);
        fill(&mut de, own, &english(), &[STARTUP]);
        assert_eq!(get(&de, "main", "RunAtLogin").unwrap(), "ShareX bei der Anmeldung ausführen");
    }

    #[test]
    fn an_empty_own_translation_does_not_count() {
        let mut de = catalogs(&[("main", "StartWithWindows", "ShareX beim Starten von Windows ausführen")]);
        let own = catalogs(&[("main", "RunAtLogin", "")]);
        fill(&mut de, own, &english(), &[STARTUP]);
        assert_eq!(get(&de, "main", "RunAtLogin").unwrap(), "ShareX beim Starten von Windows ausführen");
    }

    #[test]
    fn a_sharex_string_left_in_english_or_missing_is_not_used() {
        let mut xx = catalogs(&[("main", "StartWithWindows", "Run ShareX when Windows starts")]);
        fill(&mut xx, Catalogs::new(), &english(), &[STARTUP]);
        assert_eq!(get(&xx, "main", "RunAtLogin"), None);

        let mut yy = Catalogs::new();
        fill(&mut yy, Catalogs::new(), &english(), &[STARTUP]);
        assert_eq!(get(&yy, "main", "RunAtLogin"), None);
    }

    #[test]
    fn the_windows_file_name_is_replaced_and_a_translation_without_it_is_not_used() {
        let mut ja = catalogs(&[("sc", "Path", "ffmpeg.exe のパス")]);
        fill(&mut ja, Catalogs::new(), &english(), &[PATH]);
        assert_eq!(get(&ja, "sc", "Path_Unix").unwrap(), "ffmpeg のパス");

        let mut xx = catalogs(&[("sc", "Path", "Pfad zu FFmpeg")]);
        fill(&mut xx, Catalogs::new(), &english(), &[PATH]);
        assert_eq!(get(&xx, "sc", "Path_Unix"), None);
    }
}
