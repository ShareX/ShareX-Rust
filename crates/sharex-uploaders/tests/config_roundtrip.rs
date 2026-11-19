//! A ShareX `UploadersConfig.json` reads and writes back unchanged.

#[test]
fn reference_config_round_trips() {
    let text = include_str!("fixtures/UploadersConfig.json");
    let original: serde_json::Value = serde_json::from_str(text.trim_start_matches('\u{feff}')).unwrap();
    let config: sharex_uploaders::UploadersConfig = serde_json::from_value(original.clone()).unwrap();
    let written = serde_json::to_value(&config).unwrap();
    let (a, b) = (original.as_object().unwrap(), written.as_object().unwrap());
    for (k, v) in a {
        assert_eq!(Some(v), b.get(k), "{k}");
    }
    assert_eq!(a.len(), b.len());
}
