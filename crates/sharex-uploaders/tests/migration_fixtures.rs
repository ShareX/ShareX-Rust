//! SC-01 / SC-02: migrating the ShareX 18 fixtures never touches the legacy `UploadersConfig.json`, never puts a
//! credential in the routes table, and reports what it created.

use serde_json::Value;
use sharex_core::settings::{ApplicationConfig, HotkeysConfig};
use sharex_uploaders::UploadersConfig;
use sharex_uploaders::instances::{has_inline_secrets, migrate_from_legacy_with_secrets};
use sharex_uploaders::oauth::legacy_file_guard;
use sharex_uploaders::oauth::secrets::MemorySecretStore;

const APPLICATION: &str = include_str!("fixtures/ApplicationConfig.json");
const HOTKEYS: &str = include_str!("fixtures/HotkeysConfig.json");
const UPLOADERS: &[(&str, &str)] = &[
    ("UploadersConfig.json", include_str!("fixtures/UploadersConfig.json")),
    ("UploadersConfig.accounts.json", include_str!("fixtures/UploadersConfig.accounts.json")),
];

const FAKE_SECRETS: &[&str] = &[
    "FAKE-ACCESS-TOKEN",
    "FAKE-REFRESH-TOKEN",
    "FAKE-DROPBOX-CLIENT-SECRET",
    "FAKE-IMGUR-SECRET",
    "FAKE-IMGUR-ACCESS",
    "FAKE-S3-SECRET-ACCESS-KEY",
    "FAKE-SHARE-PASSWORD",
    "FAKE-CUSTOM-BEARER",
    "FAKE-PROXY-PASSWORD",
];

fn parse(text: &str) -> Value {
    serde_json::from_str(text.trim_start_matches('\u{feff}')).unwrap()
}

fn load(uploaders: &str) -> (ApplicationConfig, HotkeysConfig, UploadersConfig, Value) {
    let original = parse(uploaders);
    (
        serde_json::from_value(parse(APPLICATION)).unwrap(),
        serde_json::from_value(parse(HOTKEYS)).unwrap(),
        serde_json::from_value(original.clone()).unwrap(),
        original,
    )
}

fn legacy_json(uploaders: &UploadersConfig) -> Value {
    // The legacy file is written with its credentials, as C# ShareX does.
    let _guard = legacy_file_guard();
    serde_json::to_value(uploaders).unwrap()
}

#[test]
fn migration_leaves_the_legacy_uploaders_config_unchanged() {
    for (name, text) in UPLOADERS {
        let (app, hotkeys, uploaders, original) = load(text);
        let before = legacy_json(&uploaders);
        let store = MemorySecretStore::new();
        let _ = migrate_from_legacy_with_secrets(&app, &hotkeys, &uploaders, Some(&store));
        let after = legacy_json(&uploaders);
        assert_eq!(before, after, "{name} changed by migration");
        // The credentials are still in the legacy file for C# ShareX.
        let credentials = after.to_string();
        assert_eq!(credentials.contains("FAKE-ACCESS-TOKEN"), original.to_string().contains("FAKE-ACCESS-TOKEN"), "{name}");
    }
}

#[test]
fn migrated_table_holds_no_credentials() {
    for (name, text) in UPLOADERS {
        let (app, hotkeys, uploaders, _) = load(text);
        let store = MemorySecretStore::new();
        let migrated = migrate_from_legacy_with_secrets(&app, &hotkeys, &uploaders, Some(&store));
        let json = serde_json::to_string(&migrated.table).unwrap();
        for secret in FAKE_SECRETS {
            assert!(!json.contains(secret), "{name}: '{secret}' is in the routes table");
        }
        assert!(migrated.table.instances.iter().all(|i| !has_inline_secrets(&i.settings)), "{name}");
    }
}

/// A summary line without the generated instance id.
fn without_id(line: &str) -> String {
    match line.rfind(" (") {
        Some(i) if line.ends_with(')') => line[..i].to_string(),
        _ => line.to_string(),
    }
}

#[test]
fn migration_report_lists_the_expected_instances_and_routes() {
    let (app, hotkeys, uploaders, _) = load(UPLOADERS[1].1);
    let store = MemorySecretStore::new();
    let migrated = migrate_from_legacy_with_secrets(&app, &hotkeys, &uploaders, Some(&store));
    let report = &migrated.report;
    let instances: Vec<String> = report.created_instances.iter().map(|l| without_id(l)).collect();
    assert_eq!(
        instances,
        [
            "My text host [CustomUploader]",
            "My image host [CustomUploader]",
            "NAS share [SharedFolder]",
            "Imgur [Imgur]",
            "Dropbox [Dropbox]",
            "Amazon S3 [AmazonS3]",
            "Pastebin [Pastebin]",
        ]
    );
    assert_eq!(report.created_routes, ["Images -> Dropbox", "Text -> My text host", "Other files -> NAS share"]);
    assert_eq!(
        report.hotkey_overrides,
        [
            "Hotkey #1 (RectangleRegion): 3 override(s)",
            "Hotkey #2 (RectangleRegion): 1 override(s)",
            "Hotkey #3 (ScreenRecorder): 1 override(s)",
        ]
    );
    assert!(report.unmapped.is_empty(), "{:?}", report.unmapped);
    let summary = report.format_summary();
    assert!(summary.starts_with("Instances created (7):\n"), "{summary}");
    assert!(summary.contains("Routes created (3):\n  - Images -> Dropbox\n"), "{summary}");
    assert!(summary.contains("Hotkey route overrides (3):\n"), "{summary}");
    assert!(!summary.contains("Unmapped"), "{summary}");
    // Every instance holds its credentials in the store, none inline.
    for inst in migrated.table.instances.iter().filter(|i| matches!(i.uploader.as_str(), "AmazonS3" | "Dropbox" | "SharedFolder")) {
        assert!(inst.secret_ref.is_some(), "{} has no secret_ref", inst.name);
    }
}

#[test]
fn the_plain_reference_config_migrates_without_instances_of_its_own() {
    // No custom uploaders or shared folders: only the destinations the hotkeys and defaults name get an instance.
    let (app, hotkeys, uploaders, _) = load(UPLOADERS[0].1);
    let migrated = migrate_from_legacy_with_secrets(&app, &hotkeys, &uploaders, Some(&MemorySecretStore::new()));
    assert!(migrated.report.created_instances.iter().all(|l| !l.contains("[CustomUploader]") && !l.contains("[SharedFolder]")));
}
