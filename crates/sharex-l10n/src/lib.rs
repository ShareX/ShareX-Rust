//! ShareX UI strings.
//!
//! The strings come from the original RESX catalogs (`legacy/<Project>/Localization/Strings*.resx`), so every
//! translation of ShareX is available, plus the English entries for strings that exist only in the Rust app
//! (`resx/<catalog>/Strings.resx` in this crate). Keys keep their RESX names:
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

static LANGUAGE: AtomicUsize = AtomicUsize::new(0);

fn slot_str(blob: &'static str, slots: &[u8], slot: usize) -> Option<&'static str> {
    let base = slot * 8;
    let start = u32::from_le_bytes(slots.get(base..base + 4)?.try_into().ok()?) as usize;
    let len = u32::from_le_bytes(slots.get(base + 4..base + 8)?.try_into().ok()?) as usize;
    (len != 0).then(|| &blob[start..start + len])
}

/// Selects the UI language by code (`de`, `pt-BR`, ...). Falls back to the base language (`pt` for `pt-XX`),
/// then English. Returns the code that was selected.
pub fn set_language(code: &str) -> &'static str {
    let find = |c: &str| LANGUAGES.iter().position(|l| l.eq_ignore_ascii_case(c));
    let index = find(code)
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
