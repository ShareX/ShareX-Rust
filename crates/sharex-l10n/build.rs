//! Reads the rust-i18n locale files in `locales/<catalog>/<lang>.yml` with rust-i18n's own loader, checks them, so a
//! mistake in one fails the build instead of showing English or a raw key at run time, and packs them into string
//! tables.
//!
//! Each catalog becomes a module of `Key` constants named exactly like the RESX entries the strings came from, so code
//! can be cross-referenced with the original ShareX sources. Every language gets a table with one slot per key, and
//! every catalog a sorted name table for lookups by name (enum descriptions: `AfterCaptureTasks_DoOCR`, and rust-i18n
//! keys: `helpers.AfterCaptureTasks_DoOCR`).

use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    env, fs,
    path::Path,
};

/// Rust module name and what the catalog holds: most began as the RESX catalog of a ShareX project
/// (`<Project>/Localization/Strings.resx`).
const CATALOGS: &[(&str, &str)] = &[
    ("helpers", "Strings of `ShareX.HelpersLib/Localization`"),
    ("history", "Strings of `ShareX.HistoryLib/Localization`"),
    ("image_editor", "Strings of `ShareX.ImageEditor/Localization`"),
    ("image_effects", "Strings of `ShareX.ImageEffectsLib/Localization`"),
    ("main", "Strings of `ShareX/Localization`"),
    ("photo_editor", "Strings of `ShareX.PhotoEditor/Localization`"),
    ("screen_capture", "Strings of `ShareX.ScreenCaptureLib/Localization`"),
    ("tools", "Strings of `ShareX.Tools/Localization`"),
    (
        "ui",
        "Strings of the shared controls in `sharex-ui` (message box buttons, the scroll bar menu, settings search), from \
         the C# app's own catalog (`ShareX.Avalonia/Localization`)",
    ),
    ("uploaders", "Strings of `ShareX.UploadersLib/Localization`"),
];

/// The `{0}`, `{1:N2}` ... placeholders of a string: a translation must have the same ones as English, or
/// `String.Format`-style formatting drops a value or shows a raw placeholder.
fn placeholders(s: &str) -> BTreeSet<&str> {
    let mut found = BTreeSet::new();
    let mut rest = s;
    while let Some(open) = rest.find('{') {
        rest = &rest[open..];
        let Some(close) = rest.find('}') else { break };
        let inner = &rest[1..close];
        let index = inner.split([':', ',']).next().unwrap_or("");
        if !index.is_empty() && index.bytes().all(|b| b.is_ascii_digit()) {
            found.insert(&rest[..=close]);
        }
        rest = &rest[1..];
    }
    found
}

fn push_slot(
    blob: &mut String,
    pool: &mut HashMap<String, (u32, u32)>,
    slots: &mut Vec<u8>,
    value: Option<&str>,
) {
    let (start, len) = match value {
        Some(s) if !s.is_empty() => {
            if let Some(&entry) = pool.get(s) {
                entry
            } else {
                let start = u32::try_from(blob.len()).expect("l10n string blob exceeds u32::MAX");
                let len = u32::try_from(s.len()).expect("l10n string exceeds u32::MAX");
                blob.push_str(s);
                pool.insert(s.to_owned(), (start, len));
                (start, len)
            }
        }
        _ => (0, 0),
    };
    slots.extend_from_slice(&start.to_le_bytes());
    slots.extend_from_slice(&len.to_le_bytes());
}

fn main() {
    let locales = Path::new(env!("CARGO_MANIFEST_DIR")).join("locales");
    println!("cargo:rerun-if-changed={}", locales.display());

    // Fail on anything in `locales/` that would otherwise be ignored or misread without a word: a folder that is not a
    // catalog name (a typo), or a file that is not `<lang>.yml`.
    let catalog_names: BTreeSet<&str> = CATALOGS.iter().map(|(c, _)| *c).collect();
    for entry in fs::read_dir(&locales).unwrap_or_else(|e| panic!("{}: {e}", locales.display())) {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        if !path.is_dir() || !catalog_names.contains(name.as_str()) {
            panic!("{}: locales/ holds only one folder per catalog, named as in CATALOGS", path.display());
        }
        println!("cargo:rerun-if-changed={}", path.display());
        for file in fs::read_dir(&path).unwrap() {
            let file = file.unwrap().path();
            let file_name = file.file_name().unwrap().to_string_lossy().into_owned();
            let ok = file_name.strip_suffix(".yml").is_some_and(|lang| !lang.is_empty() && !lang.contains('.'));
            if !file.is_file() || !ok {
                panic!("{}: only <lang>.yml files are read from locales/<catalog>/", file.display());
            }
        }
    }

    // catalog -> language -> name -> text, each catalog loaded on its own so a key in the wrong folder is caught.
    let mut catalogs: BTreeMap<&str, BTreeMap<String, BTreeMap<String, String>>> = BTreeMap::new();
    for (catalog, _) in CATALOGS {
        let dir = locales.join(catalog);
        let loaded = rust_i18n_support::try_load_locales(dir.to_str().unwrap(), |_| false, true)
            .unwrap_or_else(|e| panic!("{}: {e}", dir.display()));
        let prefix = format!("{catalog}.");
        let mut by_lang = BTreeMap::new();
        for (lang, messages) in loaded {
            let mut names = BTreeMap::new();
            for (key, text) in messages {
                let Some(name) = key.strip_prefix(&prefix) else {
                    panic!("locales/{catalog}/{lang}.yml: {key:?} is not under the {catalog:?} key");
                };
                if name.is_empty() || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
                    panic!("locales/{catalog}/{lang}.yml: {key:?} is not a RESX-style name");
                }
                names.insert(name.to_string(), text);
            }
            by_lang.insert(lang, names);
        }
        catalogs.insert(catalog, by_lang);
    }

    // The languages are the ones the main catalog has; a file for any other language is a typo in its name.
    let main = &catalogs["main"];
    if !main.contains_key("en") {
        panic!("locales/main/en.yml is missing");
    }
    let languages: Vec<&String> = main.keys().filter(|l| *l != "en").collect();
    for (catalog, by_lang) in &catalogs {
        let Some(english) = by_lang.get("en") else { panic!("locales/{catalog}/en.yml is missing") };
        for (lang, names) in by_lang.iter().filter(|(l, _)| *l != "en") {
            if !main.contains_key(lang) {
                panic!("locales/{catalog}/{lang}.yml: ShareX has no {lang:?} language; name the file after one in locales/main/");
            }
            for (name, text) in names {
                let Some(en) = english.get(name) else {
                    panic!("locales/{catalog}/{lang}.yml: {name:?} is not a key of locales/{catalog}/en.yml");
                };
                if !text.is_empty() && placeholders(text) != placeholders(en) {
                    panic!(
                        "locales/{catalog}/{lang}.yml: {name:?} has the placeholders {:?}, but English has {:?}",
                        placeholders(text),
                        placeholders(en)
                    );
                }
            }
        }
    }

    // language (English left out) -> catalog -> name -> text, and catalog -> English name -> text.
    let mut english: BTreeMap<&str, &BTreeMap<String, String>> = BTreeMap::new();
    let mut translated: BTreeMap<&str, BTreeMap<&str, &BTreeMap<String, String>>> = BTreeMap::new();
    for (catalog, by_lang) in &catalogs {
        for (lang, names) in by_lang {
            match lang.as_str() {
                "en" => {
                    english.insert(catalog, names);
                }
                lang => {
                    translated.entry(lang).or_default().insert(catalog, names);
                }
            }
        }
    }
    for lang in &languages {
        translated.entry(lang.as_str()).or_default();
    }

    let mut out = String::new();
    out.push_str("/// Language codes with translations, in table order (index 0 is English).\n");
    out.push_str("pub static LANGUAGES: &[&str] = &[\"en\"");
    for lang in translated.keys() {
        out.push_str(&format!(", {lang:?}"));
    }
    out.push_str("];\n\n");
    out.push_str("/// Catalog names, indexed by each catalog module's `CATALOG`: the first part of a rust-i18n key.\n");
    out.push_str(&format!(
        "pub(crate) static CATALOG_NAMES: &[&str] = &{:?};\n\n",
        CATALOGS.iter().map(|(c, _)| *c).collect::<Vec<_>>()
    ));

    for (catalog_index, (catalog, about)) in CATALOGS.iter().enumerate() {
        out.push_str(&format!(
            "/// {about}, in `locales/{catalog}/`.\n#[allow(non_upper_case_globals)]\npub mod {catalog} {{\n    use super::Key;\n    pub const CATALOG: usize = {catalog_index};\n"
        ));
        for (index, (name, value)) in english[catalog].iter().enumerate() {
            let doc = value.replace('\n', " ").replace('\r', "");
            out.push_str(&format!("    /// {doc:?}\n    pub const {name}: Key = Key {{ catalog: {catalog_index}, index: {index} }};\n"));
        }
        out.push_str("}\n\n");
    }

    // Names per catalog, sorted (BTreeMap order), packed into a deduplicated UTF-8 blob + (start, len) u32 LE slots.
    let mut names_blob = String::new();
    let mut names_pool: HashMap<String, (u32, u32)> = HashMap::new();
    let mut names_slots: Vec<u8> = Vec::new();
    let mut catalog_key_counts: Vec<usize> = Vec::with_capacity(CATALOGS.len());
    let mut catalog_name_offsets: Vec<usize> = Vec::with_capacity(CATALOGS.len());
    let mut name_slot_offset = 0usize;
    for (catalog, _) in CATALOGS {
        let en = english[catalog];
        catalog_key_counts.push(en.len());
        catalog_name_offsets.push(name_slot_offset);
        for name in en.keys() {
            push_slot(&mut names_blob, &mut names_pool, &mut names_slots, Some(name.as_str()));
        }
        name_slot_offset += en.len();
    }

    // String tables packed as [catalog][language][index] slots into a deduplicated UTF-8 blob, avoiding ~400k static
    // `&str` pointer relocations and keeping `strings.rs` small for fast compilation. Nothing is built at run time:
    // rust-i18n's own `i18n!` backend fills a hash map of every language on the first lookup (19 ms and 11 MB measured
    // on Windows x64, release, 10 Dec 2026), this table costs neither.
    let mut strings_blob = String::new();
    let mut strings_pool: HashMap<String, (u32, u32)> = HashMap::new();
    let mut strings_slots: Vec<u8> = Vec::new();
    let mut catalog_slot_offsets: Vec<usize> = Vec::with_capacity(CATALOGS.len());
    let mut slot_offset = 0usize;
    let lang_count = 1 + translated.len();
    for (catalog, _) in CATALOGS {
        let en = english[catalog];
        catalog_slot_offsets.push(slot_offset);
        for value in en.values() {
            push_slot(&mut strings_blob, &mut strings_pool, &mut strings_slots, Some(value.as_str()));
        }
        for lang_map in translated.values() {
            let names = lang_map.get(catalog);
            for name in en.keys() {
                let value = names.and_then(|m| m.get(name)).filter(|v| !v.is_empty()).map(String::as_str);
                push_slot(&mut strings_blob, &mut strings_pool, &mut strings_slots, value);
            }
        }
        slot_offset += lang_count * en.len();
    }

    out.push_str(&format!("pub(crate) const CATALOG_KEY_COUNTS: &[usize] = &{catalog_key_counts:?};\n"));
    out.push_str(&format!("pub(crate) const CATALOG_SLOT_OFFSETS: &[usize] = &{catalog_slot_offsets:?};\n"));
    out.push_str(&format!("pub(crate) const CATALOG_NAME_OFFSETS: &[usize] = &{catalog_name_offsets:?};\n"));
    out.push_str("pub(crate) static STRINGS_BLOB: &str = include_str!(concat!(env!(\"OUT_DIR\"), \"/strings.txt\"));\n");
    out.push_str("pub(crate) static STRINGS_SLOTS: &[u8] = include_bytes!(concat!(env!(\"OUT_DIR\"), \"/strings_slots.bin\"));\n");
    out.push_str("pub(crate) static NAMES_BLOB: &str = include_str!(concat!(env!(\"OUT_DIR\"), \"/names.txt\"));\n");
    out.push_str("pub(crate) static NAMES_SLOTS: &[u8] = include_bytes!(concat!(env!(\"OUT_DIR\"), \"/names_slots.bin\"));\n");

    let out_dir = Path::new(&env::var("OUT_DIR").unwrap()).to_path_buf();
    fs::write(out_dir.join("strings.txt"), strings_blob).unwrap();
    fs::write(out_dir.join("strings_slots.bin"), strings_slots).unwrap();
    fs::write(out_dir.join("names.txt"), names_blob).unwrap();
    fs::write(out_dir.join("names_slots.bin"), names_slots).unwrap();
    fs::write(out_dir.join("strings.rs"), out).unwrap();
}
