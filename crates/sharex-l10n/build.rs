//! Generates string tables from the RESX catalogs of the ShareX projects (`<Project>/Localization/Strings[.<lang>].resx`),
//! plus the English keys that exist only in the Rust app (`resx/<catalog>/Strings.resx` in this crate).
//!
//! Each catalog becomes a module of `Key` constants named exactly like the RESX entries, so code can be
//! cross-referenced with the original ShareX sources. Every language gets a table with one slot per key, and
//! every catalog a sorted name table for lookups by name (enum descriptions: `AfterCaptureTasks_DoOCR`).

use std::{collections::BTreeMap, env, fs, path::Path};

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

    // Names per catalog, sorted (BTreeMap order), for binary search.
    out.push_str("pub(crate) static NAMES: &[&[&str]] = &[\n");
    for (catalog, _) in CATALOGS {
        out.push_str("    &[");
        for name in english[*catalog].keys() {
            out.push_str(&format!("{name:?},"));
        }
        out.push_str("],\n");
    }
    out.push_str("];\n\n");

    // tables[catalog][language][index]
    out.push_str("pub(crate) static TABLES: &[&[&[Option<&str>]]] = &[\n");
    for (catalog, _) in CATALOGS {
        let en = &english[*catalog];
        out.push_str("    &[\n        &[");
        for value in en.values() {
            out.push_str(&format!("Some({value:?}),"));
        }
        out.push_str("],\n");
        for lang_map in languages.values() {
            out.push_str("        &[");
            let translated = lang_map.get(*catalog);
            for name in en.keys() {
                match translated.and_then(|m| m.get(name)).filter(|v| !v.is_empty()) {
                    Some(v) => out.push_str(&format!("Some({v:?}),")),
                    None => out.push_str("None,"),
                }
            }
            out.push_str("],\n");
        }
        out.push_str("    ],\n");
    }
    out.push_str("];\n");

    fs::write(Path::new(&env::var("OUT_DIR").unwrap()).join("strings.rs"), out).unwrap();
}
