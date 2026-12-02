//! Saved uploaders files compared with plain fixtures.

/// `text` with every `$DPAPIEncrypted$` string value replaced by the text it holds. On Windows a saved uploaders file
/// holds the values C# saves encrypted as `$DPAPIEncrypted$...` (encrypted for this user, so different on every
/// save); tests that compare a saved file with a plain fixture compare what those values hold instead. Elsewhere
/// nothing is encrypted and the text comes back as it is.
pub fn decrypted(text: &str) -> String {
    const PREFIX: &str = "\"$DPAPIEncrypted$";
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find(PREFIX) {
        let value_start = start + 1;
        let Some(len) = rest[value_start..].find('"') else { break };
        let value = &rest[value_start..value_start + len];
        let plain = sharex_uploaders::legacy_secrets::unprotect(value).expect("a value this user encrypted");
        out.push_str(&rest[..start]);
        out.push_str(&serde_json::to_string(&plain).unwrap());
        rest = &rest[value_start + len + 1..];
    }
    out.push_str(rest);
    out
}
