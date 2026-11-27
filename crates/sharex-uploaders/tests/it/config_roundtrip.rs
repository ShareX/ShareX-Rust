//! A ShareX `UploadersConfig.json` reads and writes back unchanged.

#[test]
fn reference_config_round_trips() {
    let text = include_str!("../fixtures/UploadersConfig.json");
    let original: serde_json::Value = serde_json::from_str(text.trim_start_matches('\u{feff}')).unwrap();
    let config: sharex_uploaders::UploadersConfig = serde_json::from_value(original.clone()).unwrap();
    let written = serde_json::to_value(&config).unwrap();
    let (a, b) = (original.as_object().unwrap(), written.as_object().unwrap());
    for (k, v) in a {
        assert_eq!(Some(v), b.get(k), "{k}");
    }
    assert_eq!(a.len(), b.len());
}

// SC-01 / SC-02: ShareX 18 files as C# writes them (UTF-8 BOM, CRLF, PascalCase, nulls, inline credentials, fields this
// port does not model) load and write back to the same JSON, so C# ShareX can keep using the folder.

use serde_json::Value;
use sharex_core::settings::{ApplicationConfig, HotkeysConfig};
use sharex_uploaders::custom::CustomUploaderItem;
use sharex_uploaders::oauth::legacy_file_guard;

pub const APPLICATION_CONFIG: &str = include_str!("../fixtures/ApplicationConfig.json");
pub const HOTKEYS_CONFIG: &str = include_str!("../fixtures/HotkeysConfig.json");
pub const UPLOADERS_ACCOUNTS: &str = include_str!("../fixtures/UploadersConfig.accounts.json");
pub const SXCU: &str = include_str!("../fixtures/Hosted.sxcu");

fn value(text: &str) -> Value {
    assert!(text.starts_with('\u{feff}'), "fixture lost its UTF-8 BOM");
    serde_json::from_str(text.trim_start_matches('\u{feff}')).unwrap()
}

fn first_difference(path: &str, a: &Value, b: &Value) -> Option<String> {
    match (a, b) {
        (Value::Object(x), Value::Object(y)) => {
            for (k, v) in x {
                match y.get(k) {
                    None => return Some(format!("{path}/{k} was dropped")),
                    Some(w) => {
                        if let Some(d) = first_difference(&format!("{path}/{k}"), v, w) {
                            return Some(d);
                        }
                    }
                }
            }
            y.keys().find(|k| !x.contains_key(*k)).map(|k| format!("{path}/{k} was added"))
        }
        (Value::Array(x), Value::Array(y)) => {
            if x.len() != y.len() {
                return Some(format!("{path} has {} items, was {}", y.len(), x.len()));
            }
            x.iter().zip(y).enumerate().find_map(|(i, (v, w))| first_difference(&format!("{path}/{i}"), v, w))
        }
        _ => (a != b).then(|| format!("{path}: {a} became {b}")),
    }
}

/// `original` with the `null`s at `null_strings` (JSON pointers) read as C# reads them: an unset `string` this port
/// keeps as an empty one. C# ShareX treats both the same; every other `null` must survive.
fn with_null_strings_empty(mut original: Value, null_strings: &[&str]) -> Value {
    for p in null_strings {
        let slot = original.pointer_mut(p).unwrap_or_else(|| panic!("fixture has no {p}"));
        assert!(slot.is_null(), "{p} is not null in the fixture");
        *slot = Value::String(String::new());
    }
    original
}

fn assert_same(name: &str, original: &Value, written: &Value) {
    if let Some(d) = first_difference("", original, written) {
        panic!("{name} does not round trip: {d}");
    }
}

// `RecentEffects` and `FavoriteEffects` were added to the fixture's `ImageEditorOptions` to match
// the current legacy C# writer (legacy/ShareX.ImageEditor/Integration/ImageEditorOptions.cs),
// which the Rust `EditorOptions` port mirrors. Likewise the top-level `ClipboardContentFormats`
// (an empty list): the clipboard formats page (PR #372) added it to the Rust port, and the legacy
// writer (legacy/ShareX/ApplicationConfig.cs) writes it on every save. `QuickTaskPresets` (the C# default presets)
// was added when the Quick task menu (#23) made it a typed field; the legacy writer writes it on every save too.
// `ImageEffectPresets`, `CaptureSettings.FFmpegOptions`, the `CaptureSettings.ScreenRecord*` options, and
// `ScreenRecordRegion` were added as those fields became typed on the Rust structs, matching the C# writer, and so were
// `ToolsSettings.ColorPickerOptions`, `MouseHighlighterOptions` and `BorderlessWindowSettings` (the Color picker, Mouse
// highlighter and Borderless window tools).
#[test]
fn application_config_fixture_round_trips_with_unknown_fields() {
    let original = value(APPLICATION_CONFIG);
    let config: ApplicationConfig = serde_json::from_value(original.clone()).unwrap();
    assert_eq!(config.default_task_settings.image_destination, "Dropbox");
    assert_eq!(config.application_version, "18.0.1");
    assert!(config.other.contains_key("ProxySettings"), "unmodelled top-level field was dropped on load");
    // `BrowserPath` null is kept as null on save (C# writes null until it is set).
    let expected = with_null_strings_empty(original, &[]);
    assert_same("ApplicationConfig.json", &expected, &serde_json::to_value(&config).unwrap());
}

#[test]
fn hotkeys_config_fixture_round_trips_with_per_hotkey_task_settings() {
    let original = value(HOTKEYS_CONFIG);
    let config: HotkeysConfig = serde_json::from_value(original.clone()).unwrap();
    assert_eq!(config.hotkeys.len(), 8);
    assert!(!config.hotkeys[1].task_settings.use_default_destinations);
    assert_eq!(config.hotkeys[2].task_settings.image_destination, "AmazonS3");
    assert!(config.hotkeys[2].task_settings.override_custom_uploader);
    assert_same("HotkeysConfig.json", &original, &serde_json::to_value(&config).unwrap());
}

#[test]
fn populated_uploaders_config_round_trips_with_inline_credentials() {
    let original = value(UPLOADERS_ACCOUNTS);
    let config: sharex_uploaders::UploadersConfig = serde_json::from_value(original.clone()).unwrap();
    assert_eq!(config.custom_uploaders_list.len(), 2);
    assert_eq!(config.localhost_account_list.len(), 1);
    assert!(config.other.contains_key("FutureUploadersSetting"));
    // The legacy file is written with its credentials, as C# ShareX does (SC-01).
    let written = {
        let _guard = legacy_file_guard();
        serde_json::to_value(&config).unwrap()
    };
    // `OAuth2Token.scope` is null when the token endpoint sent none, and stays null on save.
    let expected = with_null_strings_empty(original, &[]);
    assert_same("UploadersConfig.accounts.json", &expected, &written);
}

#[test]
fn sxcu_fixture_round_trips() {
    let item = CustomUploaderItem::from_json(SXCU).unwrap();
    assert_eq!(item.name, "Example image host");
    let written: Value = serde_json::from_str(&item.to_json()).unwrap();
    assert_same("Hosted.sxcu", &value(SXCU), &written);
}
