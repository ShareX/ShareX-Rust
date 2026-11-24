//! `OAuth2Token.scope` and `token_type` in `UploadersConfig.json` round-trip the way C# ShareX writes them
//! (SC-01): a JSON `null` saves back as `null`, an empty string as `""`, a value as itself, and a missing
//! key keeps the empty-string default it has always had.

use serde_json::Value;
use sharex_uploaders::oauth::{OAuth2Info, OAuth2Token};

fn after_round_trip(input: &str, field: &str) -> Value {
    let token: OAuth2Token = serde_json::from_str(input).expect("OAuth2Token deserializes");
    let written = serde_json::to_string(&token).expect("OAuth2Token serializes");
    let written: Value = serde_json::from_str(&written).expect("the written JSON parses");
    written[field].clone()
}

#[test]
fn a_json_null_round_trips_as_null() {
    for field in ["scope", "token_type"] {
        let input = format!(r#"{{"{field}": null}}"#);
        assert_eq!(after_round_trip(&input, field), Value::Null, "{field}");
    }
}

#[test]
fn an_empty_string_round_trips_as_an_empty_string() {
    for field in ["scope", "token_type"] {
        let input = format!(r#"{{"{field}": ""}}"#);
        assert_eq!(after_round_trip(&input, field), Value::String(String::new()), "{field}");
    }
}

#[test]
fn a_value_round_trips_as_itself() {
    for field in ["scope", "token_type"] {
        let input = format!(r#"{{"{field}": "x"}}"#);
        assert_eq!(after_round_trip(&input, field), Value::String("x".into()), "{field}");
    }
}

#[test]
fn a_missing_key_keeps_its_empty_string_default() {
    for field in ["scope", "token_type"] {
        assert_eq!(after_round_trip("{}", field), Value::String(String::new()), "{field}");
    }
    assert_eq!(OAuth2Token::default().scope, Some(String::new()));
    assert_eq!(OAuth2Token::default().token_type, Some(String::new()));
}

#[test]
fn null_survives_inside_an_account() {
    let info: OAuth2Info =
        serde_json::from_str(r#"{"Client_ID":"c","Token":{"scope":null,"token_type":null}}"#).unwrap();
    let written = serde_json::to_value(&info).unwrap();
    assert_eq!(written["Token"]["scope"], Value::Null);
    assert_eq!(written["Token"]["token_type"], Value::Null);
}
