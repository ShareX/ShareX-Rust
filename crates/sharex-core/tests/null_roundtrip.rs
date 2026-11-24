//! `BrowserPath` in `ApplicationConfig.json` round-trips the way C# ShareX writes it (SC-01): a JSON
//! `null` saves back as `null`, an empty string as `""`, a value as itself, and a missing key keeps
//! the default it has always had. C# `ApplicationConfig.cs` leaves the string null until it is set.

use serde_json::Value;
use sharex_core::settings::ApplicationConfig;

/// Deserializes `input`, serializes the config back, and returns the `BrowserPath` value in the
/// written JSON.
fn browser_path_after_round_trip(input: &str) -> Value {
    let config: ApplicationConfig =
        serde_json::from_str(input).expect("ApplicationConfig deserializes");
    let output = serde_json::to_string(&config).expect("ApplicationConfig serializes");
    let output: Value = serde_json::from_str(&output).expect("the written JSON parses");
    output["BrowserPath"].clone()
}

#[test]
fn a_json_null_round_trips_as_null() {
    assert_eq!(
        browser_path_after_round_trip(r#"{"BrowserPath": null}"#),
        Value::Null
    );
}

#[test]
fn an_empty_string_round_trips_as_an_empty_string() {
    assert_eq!(
        browser_path_after_round_trip(r#"{"BrowserPath": ""}"#),
        Value::String(String::new())
    );
}

#[test]
fn a_value_round_trips_as_itself() {
    assert_eq!(
        browser_path_after_round_trip(r#"{"BrowserPath": "x"}"#),
        Value::String("x".into())
    );
}

#[test]
fn a_missing_key_keeps_the_default_empty_string() {
    // The behaviour before the null-preserving change, which a missing key keeps: the default
    // `browser_path` (`Some("")`, `ApplicationConfig::default`) saves as `""`.
    let config: ApplicationConfig = serde_json::from_str("{}").unwrap();
    assert_eq!(config.browser_path.as_deref(), Some(""));
    assert_eq!(
        browser_path_after_round_trip("{}"),
        Value::String(String::new())
    );
}

#[test]
fn a_null_config_round_trips_stably_with_its_other_fields() {
    let input = r#"{
        "BrowserPath": null,
        "ShowTray": false,
        "HistoryCheckURL": true,
        "HistorySaveOCRText": true,
        "TaskListViewColumnWidths": [11, 22],
        "ApplicationVersion": "18.0.1",
        "ProxySettings": {"Host": "proxy", "Port": 8080}
    }"#;
    let config: ApplicationConfig = serde_json::from_str(input).unwrap();
    let first = serde_json::to_string(&config).unwrap();
    let again: ApplicationConfig = serde_json::from_str(&first).unwrap();
    let second = serde_json::to_string(&again).unwrap();
    // Compared as values, like the other round-trip tests: `Value` equality ignores object key
    // order, which a flatten-captured field does not keep through a deserialize (serde_json
    // sorts `Map` keys; the values themselves must not drift).
    let (first, second): (Value, Value) = (
        serde_json::from_str(&first).unwrap(),
        serde_json::from_str(&second).unwrap(),
    );
    assert_eq!(first, second, "a second round trip drifts");
    assert_eq!(
        config, again,
        "the loaded config survives its own round trip"
    );
    assert_eq!(second["BrowserPath"], Value::Null);
    assert_eq!(second["HistoryCheckURL"], true);
    assert_eq!(second["HistorySaveOCRText"], true);
    assert_eq!(second["ProxySettings"]["Host"], "proxy");
}
