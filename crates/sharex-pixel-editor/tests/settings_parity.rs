//! The settings file against C#: `scripts/pixel-editor-parity/SettingsScenarios.cs` saves the C# defaults and a
//! hand-edited file after `Load` (with `Normalize`), and the Rust settings must read them to the same values and write
//! the same property names. The window state is the window crate's and is left out here.

mod common;

use common::GoldenFile;
use serde_json::Value;
use sharex_pixel_editor::settings::EditorSettings;

fn keys(v: &Value) -> Vec<String> {
    let mut keys: Vec<String> = v.as_object().unwrap().keys().filter(|k| *k != "WindowState").cloned().collect();
    keys.sort();
    keys
}

#[test]
fn settings_match_csharp() {
    let mut g = GoldenFile::load("editor_settings");
    let defaults = Value::Object(g.take_object("defaults"));
    let read: EditorSettings = serde_json::from_value(defaults.clone()).unwrap();
    assert_eq!(read, EditorSettings::default(), "the C# defaults read as the Rust defaults");
    let written = serde_json::to_value(EditorSettings::default()).unwrap();
    assert_eq!(keys(&written), keys(&defaults), "the same property names as C#");
    // Every value the Rust side writes reads back in C#'s shape (numbers compare as numbers).
    for key in keys(&defaults) {
        let (c, r) = (&defaults[&key], &written[&key]);
        let same = match (c.as_f64(), r.as_f64()) {
            (Some(a), Some(b)) => a == b,
            _ => c == r,
        };
        assert!(same, "{key}: C# writes {c}, Rust writes {r}");
    }

    let edited = g.take_object("edited");
    let mut mine: EditorSettings = serde_json::from_str(edited["input"].as_str().unwrap()).unwrap();
    mine.normalize();
    // Both sides read through the Rust deserializer, so this proves reading and normalizing match. The written file
    // differs in one way: a `null` colour C# keeps as `null` is written back as `""` (both parse to the default).
    let mut theirs: EditorSettings = serde_json::from_value(edited["saved"].clone()).unwrap();
    // The golden file is read through `serde_json::Value`, whose objects sort their keys, so the shortcuts' order is
    // compared by the unit tests (which read from text) instead.
    mine.shortcuts.sort();
    theirs.shortcuts.sort();
    assert_eq!(mine, theirs, "a hand-edited file normalizes as in C#");
    g.finish();
}
