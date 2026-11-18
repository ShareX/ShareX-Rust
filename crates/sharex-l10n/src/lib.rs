//! ShareX UI strings.
//!
//! The strings come from the original RESX catalogs (`resx/<catalog>/Strings*.resx`), so every translation of
//! ShareX is available. Keys keep their RESX names: `image_editor::AnnotationToolbar_NewEllipsis`.
//!
//! ```
//! use sharex_l10n::{tr, image_editor};
//! assert_eq!(tr(image_editor::AnnotationToolbar_NewEllipsis), "New...");
//! ```

use std::sync::atomic::{AtomicUsize, Ordering};

/// A string in one of the catalogs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Key {
    catalog: usize,
    index: usize,
}

include!(concat!(env!("OUT_DIR"), "/strings.rs"));

static LANGUAGE: AtomicUsize = AtomicUsize::new(0);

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
    let tables = TABLES[key.catalog];
    let lang = LANGUAGE.load(Ordering::Relaxed);
    tables
        .get(lang)
        .and_then(|t| t[key.index])
        .or(tables[0][key.index])
        .unwrap_or("")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn english_and_fallback() {
        assert_eq!(tr(image_editor::AnnotationToolbar_NewEllipsis), "New...");
        assert_eq!(set_language("de-DE"), "de");
        assert!(!tr(image_editor::AnnotationToolbar_NewEllipsis).is_empty());
        set_language("en");
    }
}
