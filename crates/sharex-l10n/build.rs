//! Generates string tables from the RESX catalogs of the ShareX projects (`<Project>/Localization/Strings[.<lang>].resx`),
//! plus the English keys that exist only in the Rust app (`resx/<catalog>/Strings.resx` in this crate).
//!
//! Each catalog becomes a module of `Key` constants named exactly like the RESX entries, so code can be
//! cross-referenced with the original ShareX sources. Every language gets a table with one slot per key, and
//! every catalog a sorted name table for lookups by name (enum descriptions: `AfterCaptureTasks_DoOCR`).

use std::{
    collections::{BTreeMap, HashMap},
    env, fs,
    path::Path,
};

/// Rust module name and the ShareX project whose `Localization` folder holds the catalog.
const CATALOGS: &[(&str, &str)] = &[
    ("avalonia", "ShareX.Avalonia"),
    ("helpers", "ShareX.HelpersLib"),
    ("history", "ShareX.HistoryLib"),
    ("image_editor", "ShareX.ImageEditor"),
    ("image_effects", "ShareX.ImageEffectsLib"),
    ("main", "ShareX"),
    ("photo_editor", "ShareX.PhotoEditor"),
    ("pixel_editor", "ShareX.PixelEditor"),
    ("screen_capture", "ShareX.ScreenCaptureLib"),
    ("tools", "ShareX.Tools"),
    ("uploaders", "ShareX.UploadersLib"),
];

fn parse(path: &Path) -> BTreeMap<String, String> {
    let text = fs::read_to_string(path).unwrap();
    let text = text.trim_start_matches('\u{feff}');
    let doc = roxmltree::Document::parse(text).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let mut map = BTreeMap::new();
    for data in doc.descendants().filter(|n| n.has_tag_name("data")) {
        if data.attribute("type").is_some() {
            continue;
        }
        let Some(name) = data.attribute("name") else { continue };
        let value = data.children().find(|n| n.has_tag_name("value")).and_then(|v| v.text()).unwrap_or("");
        map.insert(name.to_string(), value.to_string());
    }
    map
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
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../legacy");

    // language -> catalog -> map
    let mut languages: BTreeMap<String, BTreeMap<String, BTreeMap<String, String>>> = BTreeMap::new();
    let mut english: BTreeMap<String, BTreeMap<String, String>> = BTreeMap::new();

    for (catalog, project) in CATALOGS {
        let dir = repo.join(project).join("Localization");
        println!("cargo:rerun-if-changed={}", dir.display());
        for entry in fs::read_dir(&dir).unwrap_or_else(|e| panic!("{}: {e}", dir.display())) {
            let path = entry.unwrap().path();
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            let Some(stem) = name.strip_suffix(".resx") else { continue };
            let map = parse(&path);
            match stem.strip_prefix("Strings.") {
                Some(lang) => {
                    languages.entry(lang.to_string()).or_default().insert(catalog.to_string(), map);
                }
                None if stem == "Strings" => {
                    english.insert(catalog.to_string(), map);
                }
                None => {}
            }
        }
    }

    // Keys that exist only in the Rust app, on top of the legacy catalogs: this crate's
    // `resx/<catalog>/Strings.resx`, in the same RESX format. English only: every other language gets no entry
    // for them and falls back to the English slot in `tr`.
    let extra = Path::new(env!("CARGO_MANIFEST_DIR")).join("resx");
    println!("cargo:rerun-if-changed={}", extra.display());
    // Fail on anything in `resx/` that would otherwise be ignored without a word: a folder that is not a catalog name
    // (a typo) or a file that is not `Strings.resx` (a translation, which this source does not read).
    if let Ok(folders) = std::fs::read_dir(&extra) {
        for folder in folders.flatten() {
            let name = folder.file_name().to_string_lossy().into_owned();
            if !CATALOGS.iter().any(|(catalog, _)| *catalog == name) {
                panic!("{}: not a catalog name (expected one of the catalogs in CATALOGS)", folder.path().display());
            }
            for file in std::fs::read_dir(folder.path()).into_iter().flatten().flatten() {
                if file.file_name() != "Strings.resx" {
                    panic!("{}: only Strings.resx (English) is read from resx/<catalog>/", file.path().display());
                }
            }
        }
    }
    for (catalog, _) in CATALOGS {
        let path = extra.join(catalog).join("Strings.resx");
        if !path.exists() {
            continue;
        }
        for (name, value) in parse(&path) {
            if english.entry((*catalog).to_string()).or_default().insert(name.clone(), value).is_some() {
                panic!("{}: key {name:?} already exists in the legacy {catalog} catalog", path.display());
            }
        }
    }

    let mut out = String::new();
    out.push_str("/// Language codes with translations, in table order (index 0 is English).\n");
    out.push_str("pub static LANGUAGES: &[&str] = &[\"en\"");
    for lang in languages.keys() {
        out.push_str(&format!(", {lang:?}"));
    }
    out.push_str("];\n\n");

    for (catalog_index, (catalog, project)) in CATALOGS.iter().enumerate() {
        let en = &english[*catalog];
        out.push_str(&format!(
            "/// Strings of `{project}/Localization`.\n#[allow(non_upper_case_globals)]\npub mod {catalog} {{\n    use super::Key;\n    pub const CATALOG: usize = {catalog_index};\n"
        ));
        for (index, (name, value)) in en.iter().enumerate() {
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
        let en = &english[*catalog];
        catalog_key_counts.push(en.len());
        catalog_name_offsets.push(name_slot_offset);
        for name in en.keys() {
            push_slot(&mut names_blob, &mut names_pool, &mut names_slots, Some(name.as_str()));
        }
        name_slot_offset += en.len();
    }

    // String tables packed as [catalog][language][index] slots into a deduplicated UTF-8 blob, avoiding ~400k static
    // `&str` pointer relocations and keeping `strings.rs` small for fast compilation.
    let mut strings_blob = String::new();
    let mut strings_pool: HashMap<String, (u32, u32)> = HashMap::new();
    let mut strings_slots: Vec<u8> = Vec::new();
    let mut catalog_slot_offsets: Vec<usize> = Vec::with_capacity(CATALOGS.len());
    let mut slot_offset = 0usize;
    let lang_count = 1 + languages.len();
    for (catalog, _) in CATALOGS {
        let en = &english[*catalog];
        catalog_slot_offsets.push(slot_offset);
        for value in en.values() {
            push_slot(&mut strings_blob, &mut strings_pool, &mut strings_slots, Some(value.as_str()));
        }
        for lang_map in languages.values() {
            let translated = lang_map.get(*catalog);
            for name in en.keys() {
                let value = translated.and_then(|m| m.get(name)).filter(|v| !v.is_empty()).map(String::as_str);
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
