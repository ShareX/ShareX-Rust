//! Generates string tables from the RESX catalogs in `resx/<catalog>/Strings[.<lang>].resx`.
//!
//! Each catalog becomes a module of `Key` constants named exactly like the RESX entries, so code can be
//! cross-referenced with the original ShareX sources. Every language gets a table with one slot per key.

use std::{collections::BTreeMap, env, fs, path::Path};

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
        let value = data
            .children()
            .find(|n| n.has_tag_name("value"))
            .and_then(|v| v.text())
            .unwrap_or("");
        map.insert(name.to_string(), value.to_string());
    }
    map
}

fn main() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("resx");
    println!("cargo:rerun-if-changed={}", root.display());

    let mut catalogs: Vec<String> = fs::read_dir(&root)
        .unwrap()
        .filter_map(|e| e.ok())
        .filter(|e| e.path().is_dir())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    catalogs.sort();

    // language -> catalog -> map
    let mut languages: BTreeMap<String, BTreeMap<String, BTreeMap<String, String>>> = BTreeMap::new();
    let mut english: BTreeMap<String, BTreeMap<String, String>> = BTreeMap::new();

    for catalog in &catalogs {
        for entry in fs::read_dir(root.join(catalog)).unwrap() {
            let path = entry.unwrap().path();
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            let Some(stem) = name.strip_suffix(".resx") else { continue };
            let map = parse(&path);
            match stem.strip_prefix("Strings.") {
                Some(lang) => {
                    languages.entry(lang.to_string()).or_default().insert(catalog.clone(), map);
                }
                None => {
                    english.insert(catalog.clone(), map);
                }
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

    for (catalog_index, catalog) in catalogs.iter().enumerate() {
        let en = &english[catalog];
        out.push_str(&format!("/// Strings of the `{catalog}` catalog.\n#[allow(non_upper_case_globals)]\npub mod {catalog} {{\n    use super::Key;\n"));
        for (index, (name, value)) in en.iter().enumerate() {
            let doc = value.replace('\n', " ").replace('\r', "");
            out.push_str(&format!("    /// {doc:?}\n    pub const {name}: Key = Key {{ catalog: {catalog_index}, index: {index} }};\n"));
        }
        out.push_str("}\n\n");
    }

    // tables[catalog][language][index]
    out.push_str("pub(crate) static TABLES: &[&[&[Option<&str>]]] = &[\n");
    for catalog in &catalogs {
        let en = &english[catalog];
        out.push_str("    &[\n        &[");
        for value in en.values() {
            out.push_str(&format!("Some({value:?}),"));
        }
        out.push_str("],\n");
        for lang_map in languages.values() {
            out.push_str("        &[");
            let translated = lang_map.get(catalog);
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
