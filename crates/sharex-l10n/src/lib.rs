//! ShareX UI strings.
//!
//! The strings come from the original RESX catalogs (`catalogs/<Project>/Strings*.resx` in this crate), so every
//! translation of ShareX is available, plus the strings that exist only in the Rust app (`resx/<catalog>/Strings.resx`
//! in this crate, and their translations in `Strings.<lang>.resx` beside it). A language without its own translation
//! of a Rust-only key shows the translated ShareX string the key stands in for, if there is one (`merge::FALLBACKS`),
//! and English otherwise. Keys keep their RESX names:
//! `image_editor::AnnotationToolbar_NewEllipsis`.
//!
//! ```
//! use sharex_l10n::{tr, image_editor};
//! assert_eq!(tr(image_editor::AnnotationToolbar_NewEllipsis), "New...");
//! ```

use std::cmp::Ordering as CmpOrdering;
use std::sync::atomic::{AtomicUsize, Ordering};

/// A string in one of the catalogs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Key {
    catalog: usize,
    index: usize,
}

include!(concat!(env!("OUT_DIR"), "/strings.rs"));

// The build script's rules for the Rust-only keys, compiled here only for their tests.
#[cfg(test)]
#[allow(dead_code)]
mod merge;

static LANGUAGE: AtomicUsize = AtomicUsize::new(0);

fn slot_str(blob: &'static str, slots: &[u8], slot: usize) -> Option<&'static str> {
    let base = slot * 8;
    let start = u32::from_le_bytes(slots.get(base..base + 4)?.try_into().ok()?) as usize;
    let len = u32::from_le_bytes(slots.get(base + 4..base + 8)?.try_into().ok()?) as usize;
    (len != 0).then(|| &blob[start..start + len])
}

/// Whether `code` is a Traditional Chinese locale that has no catalog of its own (#1518): `zh-HK`, `zh-MO` and `zh-Hant`
/// with or without a region (`zh-Hant-US`). A script decides before a region: `zh-Hans-HK` is Simplified, `zh-Hant-CN`
/// Traditional. `zh-TW` is a catalog, so [`set_language`] finds it before this is asked.
fn is_traditional_chinese(code: &str) -> bool {
    let mut parts = code.split(['-', '_']);
    if !parts.next().is_some_and(|base| base.eq_ignore_ascii_case("zh")) {
        return false;
    }
    let parts: Vec<&str> = parts.collect();
    // A script is four letters; a four-digit subtag is a variant (`zh-HK-1994`).
    match parts.iter().find(|p| p.len() == 4 && p.bytes().all(|b| b.is_ascii_alphabetic())) {
        Some(script) => script.eq_ignore_ascii_case("Hant"),
        None => parts.iter().any(|p| p.eq_ignore_ascii_case("HK") || p.eq_ignore_ascii_case("MO")),
    }
}

/// Selects the UI language by code (`de`, `pt-BR`, ...). Falls back to the base language (`pt` for `pt-XX`),
/// then English. Returns the code that was selected. A Traditional Chinese locale without a catalog (`zh-HK`, `zh-MO`,
/// `zh-Hant-*`) gets `zh-TW`, not the first Chinese catalog, which is Simplified (D170); other `zh` codes (`zh`,
/// `zh-SG`, `zh-Hans`) still get `zh-CN`.
pub fn set_language(code: &str) -> &'static str {
    let find = |c: &str| LANGUAGES.iter().position(|l| l.eq_ignore_ascii_case(c));
    let index = find(code)
        .or_else(|| is_traditional_chinese(code).then(|| find("zh-TW")).flatten())
        .or_else(|| code.split(['-', '_']).next().and_then(find))
        .or_else(|| {
            let base = code.split(['-', '_']).next()?;
            LANGUAGES.iter().position(|l| l.split('-').next().is_some_and(|b| b.eq_ignore_ascii_case(base)))
        })
        .unwrap_or(0);
    LANGUAGE.store(index, Ordering::Relaxed);
    LANGUAGES[index]
}

/// The selected language code.
pub fn language() -> &'static str {
    LANGUAGES[LANGUAGE.load(Ordering::Relaxed)]
}

/// The string for `key` in the selected language, or English when it has no translation.
pub fn tr(key: Key) -> &'static str {
    let key_count = CATALOG_KEY_COUNTS[key.catalog];
    let catalog_base = CATALOG_SLOT_OFFSETS[key.catalog];
    let lang = LANGUAGE.load(Ordering::Relaxed);
    if lang < LANGUAGES.len()
        && let Some(s) = slot_str(STRINGS_BLOB, STRINGS_SLOTS, catalog_base + lang * key_count + key.index)
    {
        return s;
    }
    slot_str(STRINGS_BLOB, STRINGS_SLOTS, catalog_base + key.index).unwrap_or("")
}

/// Looks a string up by its RESX name in a catalog (`helpers::CATALOG`), for names built at run time like
/// ShareX's `EnumExtensions.GetLocalizedDescription` (`"{EnumType}_{Value}"`).
pub fn tr_name(catalog: usize, name: &str) -> Option<&'static str> {
    let key_count = *CATALOG_KEY_COUNTS.get(catalog)?;
    let name_base = CATALOG_NAME_OFFSETS[catalog];
    let mut lo = 0usize;
    let mut hi = key_count;
    while lo < hi {
        let mid = lo + (hi - lo) / 2;
        let mid_name = slot_str(NAMES_BLOB, NAMES_SLOTS, name_base + mid).unwrap_or("");
        match mid_name.cmp(name) {
            CmpOrdering::Less => lo = mid + 1,
            CmpOrdering::Greater => hi = mid,
            CmpOrdering::Equal => {
                let s = tr(Key { catalog, index: mid });
                return (!s.is_empty()).then_some(s);
            }
        }
    }
    None
}

/// The localized description of an enum value: `{type_name}_{value}` in the catalog of the library that defines
/// the enum (HelpersLib, ScreenCaptureLib, UploadersLib or ShareX), or `fallback`.
pub fn enum_description(type_name: &str, value: &str, fallback: &'static str) -> &'static str {
    let name = format!("{type_name}_{value}");
    [helpers::CATALOG, screen_capture::CATALOG, uploaders::CATALOG, main::CATALOG]
        .into_iter()
        .find_map(|c| tr_name(c, &name))
        .unwrap_or(fallback)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    // `LANGUAGE` is process-global, so tests that switch languages serialize on this lock.
    static LANG_LOCK: Mutex<()> = Mutex::new(());

    /// #1518: Traditional Chinese locales outside Taiwan get zh-TW, not the first Chinese catalog (zh-CN).
    #[test]
    fn traditional_chinese_locales_get_zh_tw() {
        let _guard = LANG_LOCK.lock().unwrap();
        for code in ["zh-HK", "zh-MO", "zh-Hant-US", "zh-Hant", "zh-TW", "zh-hk", "zh_HK", "zh-Hant-HK", "zh-Hant-CN", "zh-hant-sg"] {
            assert_eq!(set_language(code), "zh-TW", "{code}");
            assert_eq!(language(), "zh-TW", "{code}");
        }
        // Simplified, an unknown region and the bare language keep zh-CN, a script deciding before a region.
        for code in ["zh-SG", "zh-CN", "zh", "zh-Hans", "zh-Hans-HK", "zh-Hans-TW", "zh-US"] {
            assert_eq!(set_language(code), "zh-CN", "{code}");
        }
        // A four-digit subtag is a variant, not a script: the region decides.
        assert_eq!(set_language("zh-HK-1994"), "zh-TW");
        assert_eq!(set_language("zh-SG-1994"), "zh-CN");
        // Another language with a region of Hong Kong is not Chinese.
        assert_eq!(set_language("en-HK"), "en");
        set_language("en");
    }

    #[test]
    fn english_and_fallback() {
        let _guard = LANG_LOCK.lock().unwrap();
        set_language("en");
        assert_eq!(tr(image_editor::AnnotationToolbar_NewEllipsis), "New...");
        assert_eq!(set_language("de-DE"), "de");
        assert!(!tr(image_editor::AnnotationToolbar_NewEllipsis).is_empty());
        // Rust-only English keys have no translation in other languages and must fall back to English.
        assert_eq!(
            tr(main::MigrationReportWindow_Title),
            "Migration report"
        );
        set_language("en");
        assert_eq!(language(), "en");
    }

    #[test]
    fn rust_only_stand_ins_show_the_translated_sharex_string() {
        let _guard = LANG_LOCK.lock().unwrap();
        set_language("en");
        assert_eq!(tr(main::StartScreen_RunAtLogin), "Run ShareX when you log in");
        assert_eq!(tr(main::ApplicationSettingsWindow_System), "System");
        assert_eq!(tr(screen_capture::FFmpegOptionsWindow_Path_to_ffmpeg_Unix), "Path to ffmpeg");
        for language in ["de", "ja-JP", "ar-YE"] {
            assert_eq!(set_language(language), language);
            let pairs = [
                (main::StartScreen_RunAtLogin, main::ApplicationSettingsForm_cbStartWithWindows_Text),
                (main::ApplicationSettingsWindow_System, main::MainMenuBuilder_ToolCategorySystem),
                (
                    main::ApplicationSettingsWindow_StartupDisabledInSystemSettings,
                    main::ApplicationSettingsForm_cbStartWithWindows_DisabledByUser_Text,
                ),
                (screen_capture::FFmpegOptionsWindow_No_devices_found_Unix, screen_capture::FFmpegOptionsWindow_No_devices_found),
            ];
            for (rust_only, sharex) in pairs {
                assert_eq!(tr(rust_only), tr(sharex), "{language}");
            }
            assert_ne!(tr(main::StartScreen_RunAtLogin), "Run ShareX when you log in", "{language}");
            for (rust_only, sharex) in [
                (screen_capture::FFmpegOptionsWindow_Browse_for_ffmpeg_Unix, screen_capture::FFmpegOptionsWindow_Browse_for_ffmpeg),
                (screen_capture::FFmpegOptionsWindow_Path_to_ffmpeg_Unix, screen_capture::FFmpegOptionsWindow_Path_to_ffmpeg),
            ] {
                assert!(tr(sharex).contains("ffmpeg.exe"), "{language}");
                assert_eq!(tr(rust_only), tr(sharex).replace("ffmpeg.exe", "ffmpeg"), "{language}");
            }
            // Keys for windows ShareX doesn't have stay English until they are translated.
            assert_eq!(tr(main::MigrationReportWindow_Title), "Migration report", "{language}");
        }
        set_language("en");
    }

    #[test]
    fn names_of_icon_only_buttons_are_english_and_fall_back() {
        let _guard = LANG_LOCK.lock().unwrap();
        let names = [
            (main::AccessibleName_Accept, "Accept"),
            (main::AccessibleName_Dismiss, "Dismiss"),
            (main::AccessibleName_Remove, "Remove"),
            (main::AccessibleName_Increase, "Increase"),
            (main::AccessibleName_Decrease, "Decrease"),
        ];
        for language in ["en", "de-DE"] {
            set_language(language);
            for (key, english) in names {
                assert_eq!(tr(key), english, "{language}");
            }
        }
        set_language("en");
    }

    #[test]
    fn lookup_by_name_and_enum_description() {
        let _guard = LANG_LOCK.lock().unwrap();
        set_language("en");
        assert_eq!(
            tr_name(image_editor::CATALOG, "AnnotationToolbar_NewEllipsis"),
            Some("New...")
        );
        assert_eq!(tr_name(image_editor::CATALOG, "NonExistentKey_12345"), None);
        assert_eq!(tr_name(usize::MAX, "AnnotationToolbar_NewEllipsis"), None);
        assert_eq!(
            enum_description("AfterCaptureTasks", "DoOCR", "fallback"),
            tr(helpers::AfterCaptureTasks_DoOCR)
        );
        assert_eq!(
            enum_description("NoSuchEnum", "NoSuchValue", "fallback"),
            "fallback"
        );
    }
}
