//! Issue #386 part 1 for `UploadersConfig` and the account and settings classes nested in it: the Rust structs
//! and the legacy C# classes have the same fields, except those in the shared allowlist
//! (`sharex-core/tests/data/legacy-field-allowlist.txt`). The extractor is shared with the sharex-core test.

#[path = "../../../sharex-core/tests/support/legacy_cs.rs"]
mod legacy_cs;

use serde_json::Value;
use sharex_uploaders::UploadersConfig;
use sharex_uploaders::oauth::legacy_file_guard;

const ALLOWLIST: &str = include_str!("../../../sharex-core/tests/data/legacy-field-allowlist.txt");

/// Rust load and save as the legacy file is written, with its credentials.
fn rt(v: Value) -> Result<Value, String> {
    let _guard = legacy_file_guard();
    let parsed: UploadersConfig = serde_json::from_value(v).map_err(|e| e.to_string())?;
    serde_json::to_value(&parsed).map_err(|e| e.to_string())
}

#[test]
fn uploaders_config_fields_match_the_legacy_classes() {
    let Some(legacy) = legacy_cs::legacy_root(env!("CARGO_MANIFEST_DIR")) else {
        eprintln!("legacy_fields: SKIPPED, no legacy/ folder next to the workspace (run scripts/fetch-legacy.sh)");
        return;
    };
    let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let default = {
        let _guard = legacy_file_guard();
        serde_json::to_value(UploadersConfig::default()).unwrap()
    };
    let mut roots = vec![("UploadersConfig", "ShareX.UploadersLib", default, false)];
    // The legacy fixtures, loaded and saved by Rust, hold the accounts and lists the default leaves empty.
    for name in ["UploadersConfig.json", "UploadersConfig.accounts.json"] {
        if let Some(v) = legacy_cs::fixture_json(&fixtures.join(name), &rt) {
            roots.push(("UploadersConfig", "ShareX.UploadersLib", v, true));
        }
    }
    let problems = legacy_cs::check(&legacy, ALLOWLIST, &roots, &|_, v| rt(v));
    assert!(problems.is_empty(), "\n{}\n", problems.join("\n\n"));
}
