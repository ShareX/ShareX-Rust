//! Generates the `Key` constants from the rust-i18n locale files in `locales/<catalog>/<lang>.yml`, and checks the
//! files, so a mistake in one fails the build instead of showing English or a raw key at run time.
//!
//! Each catalog becomes a module of `Key` constants named exactly like the RESX entries of the ShareX project it came
//! from, so code can be cross-referenced with the original ShareX sources. The strings themselves are compiled in by
//! `rust_i18n::i18n!` in `lib.rs`, from the same files.

use std::{
    collections::{BTreeMap, BTreeSet},
    env, fs,
    path::Path,
};

/// Rust module name and the ShareX project the catalog's strings came from (`<Project>/Localization/Strings.resx`).
const CATALOGS: &[(&str, &str)] = &[
    ("avalonia", "ShareX.Avalonia"),
    ("helpers", "ShareX.HelpersLib"),
    ("history", "ShareX.HistoryLib"),
    ("image_editor", "ShareX.ImageEditor"),
    ("image_effects", "ShareX.ImageEffectsLib"),
    ("main", "ShareX"),
    ("photo_editor", "ShareX.PhotoEditor"),
    ("screen_capture", "ShareX.ScreenCaptureLib"),
    ("tools", "ShareX.Tools"),
    ("uploaders", "ShareX.UploadersLib"),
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

    let mut out = String::new();
    out.push_str("/// Language codes with translations (index 0 is English).\n");
    out.push_str("pub static LANGUAGES: &[&str] = &[\"en\"");
    for lang in &languages {
        out.push_str(&format!(", {lang:?}"));
    }
    out.push_str("];\n\n");
    out.push_str("/// Catalog names, indexed by each catalog module's `CATALOG`.\n");
    out.push_str(&format!("pub(crate) static CATALOG_NAMES: &[&str] = &{:?};\n\n", CATALOGS.iter().map(|(c, _)| *c).collect::<Vec<_>>()));

    for (catalog_index, (catalog, project)) in CATALOGS.iter().enumerate() {
        let english = &catalogs[catalog]["en"];
        out.push_str(&format!(
            "/// Strings of `{project}/Localization`, in `locales/{catalog}/`.\n#[allow(non_upper_case_globals)]\npub mod {catalog} {{\n    use super::Key;\n    pub const CATALOG: usize = {catalog_index};\n"
        ));
        for (name, text) in english {
            let doc = text.replace('\n', " ").replace('\r', "");
            out.push_str(&format!("    /// {doc:?}\n    pub const {name}: Key = Key(\"{catalog}.{name}\");\n"));
        }
        out.push_str("}\n\n");
    }

    fs::write(Path::new(&env::var("OUT_DIR").unwrap()).join("strings.rs"), out).unwrap();
}
