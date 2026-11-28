//! Values legacy ShareX saved encrypted in `UploadersConfig.json` (`JsonEncrypt`, `DPAPIEncryptedStringValueProvider`).
//!
//! ShareX on Windows saves every `[JsonEncrypt]` field of `UploadersConfig` (FTP passwords, API keys, OAuth tokens and
//! others) as `$DPAPIEncrypted$` followed by the base64 of `ProtectedData.Protect(UTF-8 value, no entropy,
//! CurrentUser)`. Loading such a file:
//!
//! - On Windows the value is decrypted with the same call, as ShareX does.
//! - When it cannot be decrypted (another user or computer, or not Windows), it is emptied in memory, as ShareX sets
//!   it to null, so an encrypted blob is never sent as a credential. An upload to a destination whose credential this
//!   is fails with a message that asks for it again ([`refusal`]).
//!
//! Saving puts the original encrypted value back for every value the user did not change ([`LegacySecrets`]), so the
//! file stays readable by ShareX on Windows and a password is not written in plain text where it was encrypted.
//! Neither the values nor the encrypted blobs are logged.

use crate::UploadersConfig;
use base64::Engine as _;
use serde_json::Value;
use sha2::{Digest, Sha256};

/// The tag `DPAPIEncryptedStringValueProvider` puts before the base64 of the encrypted value.
pub const PREFIX: &str = "$DPAPIEncrypted$";

/// Whether a settings value is one legacy ShareX saved encrypted.
pub fn is_protected(value: &str) -> bool {
    value.starts_with(PREFIX)
}

/// The encrypted bytes of a protected value: the base64 after [`PREFIX`] (`Convert.FromBase64String`, which skips
/// white space). `None` when the value is not protected, the base64 is invalid or there is nothing after the tag.
pub fn payload(value: &str) -> Option<Vec<u8>> {
    let encoded: String = value.strip_prefix(PREFIX)?.chars().filter(|c| !c.is_whitespace()).collect();
    let bytes = base64::engine::general_purpose::STANDARD.decode(encoded).ok()?;
    (!bytes.is_empty()).then_some(bytes)
}

/// The text of a protected value (`DPAPI.Decrypt`), on Windows for the user that saved it. `None` when it cannot be
/// read here: not Windows, another user or computer, or a damaged value.
pub fn unprotect(value: &str) -> Option<String> {
    let blob = payload(value)?;
    String::from_utf8(crate::sys::dpapi_unprotect(&blob)?).ok()
}

/// A protected value found in a settings file.
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Found {
    /// The JSON pointer of the value.
    pub pointer: String,
    /// The value as it is in the file, tag included.
    pub blob: String,
    /// Whether it was decrypted (else it was emptied).
    pub readable: bool,
}

/// Replaces every protected string in `value` with its text from `unprotect`, or with an empty string when that
/// gives none, and lists them. Only strings that start with [`PREFIX`] are touched.
pub(crate) fn unprotect_tree(value: &mut Value, unprotect: &dyn Fn(&str) -> Option<String>) -> Vec<Found> {
    let mut found = Vec::new();
    walk(value, &mut String::new(), unprotect, &mut found);
    found
}

fn walk(value: &mut Value, pointer: &mut String, unprotect: &dyn Fn(&str) -> Option<String>, found: &mut Vec<Found>) {
    match value {
        Value::String(s) if is_protected(s) => {
            let text = unprotect(s);
            let readable = text.is_some();
            let blob = std::mem::replace(s, text.unwrap_or_default());
            found.push(Found { pointer: pointer.clone(), blob, readable });
        }
        Value::Array(items) => {
            for (i, item) in items.iter_mut().enumerate() {
                let len = pointer.len();
                pointer.push('/');
                pointer.push_str(&i.to_string());
                walk(item, pointer, unprotect, found);
                pointer.truncate(len);
            }
        }
        Value::Object(map) => {
            for (key, item) in map.iter_mut() {
                let len = pointer.len();
                pointer.push('/');
                pointer.push_str(&key.replace('~', "~0").replace('/', "~1"));
                walk(item, pointer, unprotect, found);
                pointer.truncate(len);
            }
        }
        _ => {}
    }
}

/// The settings as `UploadersConfig.json` holds them, OAuth secrets included (as `save` writes them).
pub(crate) fn legacy_value(config: &UploadersConfig) -> serde_json::Result<Value> {
    let _legacy = crate::oauth::legacy_file_guard();
    serde_json::to_value(config)
}

/// The encrypted values of the loaded `UploadersConfig.json`, kept so that saving writes them back unchanged. Holds
/// the encrypted blobs and digests of the values, never the values; its `Debug` shows neither.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct LegacySecrets {
    entries: Vec<Entry>,
}

#[derive(Clone, PartialEq, Eq)]
struct Entry {
    pointer: String,
    blob: String,
    readable: bool,
    /// The digest of the value as loaded (the decrypted text, or empty).
    value: [u8; 32],
    /// For a value inside a list (an FTP account), the digest of its list item without the value, so that a blob is
    /// never put back into another account after the list changed.
    item: Option<[u8; 32]>,
}

impl std::fmt::Debug for LegacySecrets {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LegacySecrets")
            .field("protected", &self.entries.len())
            .field("unreadable", &self.unreadable().collect::<Vec<_>>())
            .finish()
    }
}

fn digest(bytes: &[u8]) -> [u8; 32] {
    Sha256::digest(bytes).into()
}

/// The pointer of the parent of `pointer` and its last token (unescaped).
fn split_pointer(pointer: &str) -> Option<(&str, String)> {
    let (parent, last) = pointer.rsplit_once('/')?;
    Some((parent, last.replace("~1", "/").replace("~0", "~")))
}

/// The digest of the list item that holds `pointer`, without the value, when the value is inside a list.
fn item_digest(normalized: &Value, pointer: &str) -> Option<[u8; 32]> {
    let tokens: Vec<&str> = pointer.split('/').skip(1).collect();
    // The deepest array on the path: the item is the element of it the value is in.
    let mut current = normalized;
    let mut item_end = None;
    for (i, token) in tokens.iter().enumerate() {
        let is_array = current.is_array();
        current = match current {
            Value::Array(items) => items.get(token.parse::<usize>().ok()?)?,
            Value::Object(map) => map.get(&token.replace("~1", "/").replace("~0", "~"))?,
            _ => return None,
        };
        if is_array {
            item_end = Some(i + 1);
        }
    }
    let end = item_end?;
    let item_pointer: String = tokens[..end].iter().map(|t| format!("/{t}")).collect();
    let mut item = normalized.pointer(&item_pointer)?.clone();
    let rest = &tokens[end..];
    if rest.is_empty() {
        // The value is the list item itself.
        return Some(digest(b""));
    }
    let inner = format!("/{}", rest.join("/"));
    let (parent, key) = split_pointer(&inner)?;
    let target = if parent.is_empty() { Some(&mut item) } else { item.pointer_mut(parent) };
    match target {
        Some(Value::Object(map)) => {
            map.remove(&key);
        }
        Some(Value::Array(items)) => {
            if let Some(slot) = key.parse::<usize>().ok().and_then(|i| items.get_mut(i)) {
                *slot = Value::Null;
            }
        }
        _ => return None,
    }
    Some(digest(&serde_json::to_vec(&item).ok()?))
}

impl LegacySecrets {
    /// Records the values `found` in the file, from the loaded settings serialized as they are saved
    /// (`normalized`). A value the settings did not keep is dropped: it cannot be written back.
    pub(crate) fn build(normalized: &Value, found: Vec<Found>) -> Self {
        let entries = found
            .into_iter()
            .filter_map(|f| {
                let value = normalized.pointer(&f.pointer)?.as_str()?;
                Some(Entry {
                    value: digest(value.as_bytes()),
                    item: item_digest(normalized, &f.pointer),
                    pointer: f.pointer,
                    blob: f.blob,
                    readable: f.readable,
                })
            })
            .collect();
        Self { entries }
    }

    /// Whether the loaded file had no encrypted value.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// How many encrypted values were loaded, and how many of them could not be read here.
    pub fn counts(&self) -> (usize, usize) {
        (self.entries.len(), self.entries.iter().filter(|e| !e.readable).count())
    }

    /// The JSON pointers of the encrypted values that could not be read here (emptied in memory).
    pub fn unreadable(&self) -> impl Iterator<Item = &str> {
        self.entries.iter().filter(|e| !e.readable).map(|e| e.pointer.as_str())
    }

    /// Puts the encrypted value back into `normalized` (the settings about to be saved) wherever the value is still
    /// the one that was loaded, in the same list item. A value the user changed is saved as it is now.
    pub(crate) fn restore(&self, normalized: &mut Value) {
        for e in &self.entries {
            let unchanged = normalized.pointer(&e.pointer).and_then(Value::as_str).is_some_and(|v| digest(v.as_bytes()) == e.value);
            if !unchanged || item_digest(normalized, &e.pointer) != e.item {
                continue;
            }
            if let Some(slot) = normalized.pointer_mut(&e.pointer) {
                *slot = Value::String(e.blob.clone());
            }
        }
    }
}

/// The destination (`FileDestination`, `ImageDestination`, `TextDestination`, `UrlShortenerType` or
/// `URLSharingServices` name) a top-level `UploadersConfig` key holding a `[JsonEncrypt]` value belongs to.
fn destination_of_key(key: &str) -> Option<&'static str> {
    const EXACT: &[(&str, &str)] = &[
        ("FTPAccountList", "FTP"),
        ("LocalhostAccountList", "SharedFolder"),
        ("ImageShackSettings", "ImageShack"),
        ("CheveretoUploader", "Chevereto"),
        ("PastebinSettings", "Pastebin"),
        ("PrivateBinSettings", "PrivateBin"),
        ("PushbulletSettings", "Pushbullet"),
        ("ImgFishSettings", "ImgFish"),
        ("LithiioSettings", "Lithiio"),
        ("PlikSettings", "Plik"),
        ("AmazonS3Settings", "AmazonS3"),
        ("LambdaSettings", "Lambda"),
        ("KuttSettings", "Kutt"),
    ];
    // Keys named after their destination (`MegaPassword`, `ImgurOAuth2Info`). Longer names first where one starts
    // with another.
    const PREFIXES: &[(&str, &str)] = &[
        ("Imgur", "Imgur"),
        ("Flickr", "Flickr"),
        ("Photobucket", "Photobucket"),
        ("Vgyme", "Vgyme"),
        ("Gist", "Gist"),
        ("Dropbox", "Dropbox"),
        ("OneDrive", "OneDrive"),
        ("GoogleDrive", "GoogleDrive"),
        ("GoogleCloudStorage", "GoogleCloudStorage"),
        ("Box", "Box"),
        ("YouTube", "YouTube"),
        ("Bitly", "BITLY"),
        ("Firebase", "FirebaseDynamicLinks"),
        ("Paste_ee", "Paste_ee"),
        ("Upaste", "Upaste"),
        ("OneTimeSecret", "OneTimeSecret"),
        ("Email", "Email"),
        ("Puush", "Puush"),
        ("SendSpace", "SendSpace"),
        ("Mega", "Mega"),
        ("Localhostr", "Localhostr"),
        ("MediaFire", "MediaFire"),
        ("Sul", "Sul"),
        ("Streamable", "Streamable"),
        ("AzureStorage", "AzureStorage"),
        ("OwnCloud", "OwnCloud"),
        ("Seafile", "Seafile"),
        ("Immich", "Immich"),
        ("B2", "BackblazeB2"),
        ("Yourls", "YOURLS"),
        ("Polr", "Polr"),
    ];
    EXACT
        .iter()
        .find(|(k, _)| *k == key)
        .or_else(|| PREFIXES.iter().find(|(p, _)| key.starts_with(p)))
        .map(|(_, d)| *d)
}

/// Whether the value at `pointer` is one `destination` sends: under a key of that destination and, for a list of
/// accounts, in the account it uses (`FTPSelectedFile` after `config_for_kind`, `LocalhostSelectedFiles`).
fn belongs_to(config: &UploadersConfig, pointer: &str, destination: &str) -> bool {
    let mut tokens = pointer.split('/').skip(1);
    let Some(key) = tokens.next() else { return false };
    if !destination_of_key(key).is_some_and(|d| d.eq_ignore_ascii_case(destination)) {
        return false;
    }
    let selected = match key {
        "FTPAccountList" => config.ftp_selected_file,
        "LocalhostAccountList" => config.localhost_selected_files,
        _ => return true,
    };
    tokens.next().and_then(|t| t.parse::<i64>().ok()) == Some(i64::from(selected))
}

/// Why an upload to `destination` with `config` must not start: a credential of it is still encrypted (a blob
/// that reached the settings some other way, such as an instance sealed by an earlier build) or was encrypted and
/// could not be read here and has not been entered again. The message names the setting, never its value.
pub fn refusal(config: &UploadersConfig, destination: &str) -> Option<String> {
    let mut pending: Vec<&str> = config.legacy_secrets.unreadable().filter(|p| belongs_to(config, p, destination)).collect();
    let value = legacy_value(config).ok()?;
    let mut blobs = Vec::new();
    for (key, item) in value.as_object()? {
        if destination_of_key(key).is_some_and(|d| d.eq_ignore_ascii_case(destination)) {
            // Keys of destinations are plain names, so they need no pointer escaping.
            let mut item = item.clone();
            blobs.extend(unprotect_tree(&mut item, &|_| None).into_iter().map(|f| format!("/{key}{}", f.pointer)));
        }
    }
    let blob = blobs.into_iter().find(|p| belongs_to(config, p, destination));
    pending.retain(|p| value.pointer(p).and_then(Value::as_str).is_some_and(str::is_empty));
    let pointer = blob.as_deref().or(pending.first().copied())?;
    let field = split_pointer(pointer).map_or_else(String::new, |(_, last)| last);
    Some(format!(
        "The saved {field} of this destination was stored encrypted by ShareX and cannot be read here. Enter it again in the destination settings. Nothing was sent."
    ))
}

/// [`refusal`] as a failed upload.
pub(crate) fn refuse(config: &UploadersConfig, destination: &str) -> Option<crate::UploadResult> {
    refusal(config, destination).map(crate::UploadResult::error)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn fake(value: &str) -> Option<String> {
        // "Decrypts" only the blob whose base64 is "c2VjcmV0" ("secret").
        (payload(value)? == b"secret").then(|| "secret".to_string())
    }

    #[test]
    fn the_prefix_and_its_base64_are_read_like_dpapi_decrypt() {
        assert!(is_protected("$DPAPIEncrypted$AQAAANCMnd8BFdERjHoAwE"));
        assert!(!is_protected("password"));
        assert!(!is_protected(" $DPAPIEncrypted$AQAA"));
        assert_eq!(payload("$DPAPIEncrypted$c2VjcmV0"), Some(b"secret".to_vec()));
        assert_eq!(payload("$DPAPIEncrypted$c2Vj\r\ncmV0"), Some(b"secret".to_vec()));
        assert_eq!(payload("$DPAPIEncrypted$"), None);
        assert_eq!(payload("$DPAPIEncrypted$not base64!"), None);
        assert_eq!(payload("c2VjcmV0"), None);
        // Off Windows nothing can be decrypted; a damaged value never decrypts.
        assert_eq!(unprotect("$DPAPIEncrypted$!!!"), None);
        if !cfg!(windows) {
            assert_eq!(unprotect("$DPAPIEncrypted$AQAAANCMnd8BFdERjHoAwE="), None);
        }
    }

    #[test]
    fn protected_values_are_decrypted_or_emptied_and_listed() {
        let mut v = json!({
            "MegaPassword": "$DPAPIEncrypted$c2VjcmV0",
            "FTPAccountList": [{"Name": "a", "Password": "$DPAPIEncrypted$AAAA"}, {"Name": "b", "Password": "plain"}],
            "a/b~c": "$DPAPIEncrypted$AAAA",
            "Other": 1
        });
        let found = unprotect_tree(&mut v, &fake);
        assert_eq!(v["MegaPassword"], "secret");
        assert_eq!(v["FTPAccountList"][0]["Password"], "");
        assert_eq!(v["FTPAccountList"][1]["Password"], "plain");
        assert_eq!(v["a/b~c"], "");
        let mut pointers: Vec<(&str, bool)> = found.iter().map(|f| (f.pointer.as_str(), f.readable)).collect();
        pointers.sort();
        assert_eq!(pointers, [("/FTPAccountList/0/Password", false), ("/MegaPassword", true), ("/a~1b~0c", false)]);
        assert!(found.iter().all(|f| f.blob.starts_with(PREFIX)));
        assert_eq!(v.pointer("/a~1b~0c"), Some(&json!("")));
    }

    #[test]
    fn saving_puts_back_only_values_that_did_not_change() {
        let file = json!({
            "MegaPassword": "$DPAPIEncrypted$c2VjcmV0",
            "EmailPassword": "$DPAPIEncrypted$AAAA",
            "SendSpacePassword": "$DPAPIEncrypted$AAAB",
            "FTPAccountList": [{"Name": "a", "Password": "$DPAPIEncrypted$AAAC"}, {"Name": "b", "Password": ""}]
        });
        let mut loaded = file.clone();
        let found = unprotect_tree(&mut loaded, &fake);
        let record = LegacySecrets::build(&loaded, found);
        assert_eq!(record.counts(), (4, 3));

        // Nothing changed: the file is written back as it was.
        let mut same = loaded.clone();
        record.restore(&mut same);
        assert_eq!(same, file);

        // A password entered again is saved as entered; the others keep their encrypted value.
        let mut edited = loaded.clone();
        edited["EmailPassword"] = json!("new");
        edited["MegaPassword"] = json!("changed");
        record.restore(&mut edited);
        assert_eq!(edited["EmailPassword"], "new");
        assert_eq!(edited["MegaPassword"], "changed");
        assert_eq!(edited["SendSpacePassword"], file["SendSpacePassword"]);

        // The first FTP account was removed: its blob is not put into the account that moved up.
        let mut removed = loaded.clone();
        removed["FTPAccountList"].as_array_mut().unwrap().remove(0);
        record.restore(&mut removed);
        assert_eq!(removed["FTPAccountList"][0], json!({"Name": "b", "Password": ""}));
    }

    #[test]
    fn its_debug_shows_no_blob() {
        let mut v = json!({"MegaPassword": "$DPAPIEncrypted$AAAA"});
        let found = unprotect_tree(&mut v, &fake);
        let text = format!("{:?}", LegacySecrets::build(&v, found));
        assert!(!text.contains("AAAA") && !text.contains(PREFIX), "{text}");
        assert!(text.contains("/MegaPassword"), "{text}");
    }

    #[test]
    fn keys_map_to_the_destination_that_sends_them() {
        assert_eq!(destination_of_key("FTPAccountList"), Some("FTP"));
        assert_eq!(destination_of_key("MegaPassword"), Some("Mega"));
        assert_eq!(destination_of_key("B2ApplicationKey"), Some("BackblazeB2"));
        assert_eq!(destination_of_key("BitlyOAuth2Info"), Some("BITLY"));
        assert_eq!(destination_of_key("FirebaseWebAPIKey"), Some("FirebaseDynamicLinks"));
        assert_eq!(destination_of_key("LocalhostrPassword"), Some("Localhostr"));
        assert_eq!(destination_of_key("LocalhostAccountList"), Some("SharedFolder"));
        assert_eq!(destination_of_key("PastebinSettings"), Some("Pastebin"));
        assert_eq!(destination_of_key("Paste_eeUserKey"), Some("Paste_ee"));
        assert_eq!(destination_of_key("CustomUploadersList"), None);
    }

    #[test]
    fn a_destination_with_an_unreadable_credential_refuses_to_upload() {
        let file = json!({
            "MegaEmail": "a@b.c",
            "MegaPassword": "$DPAPIEncrypted$AQAAANCMnd8BFdERjHoAwE=",
            "FTPAccountList": [{"Name": "a", "Password": "x"}, {"Name": "b", "Password": "$DPAPIEncrypted$AQAA"}],
            "FTPSelectedFile": 0
        });
        let mut raw = file.clone();
        let found = unprotect_tree(&mut raw, &|_| None);
        let mut config: UploadersConfig = serde_json::from_value(raw).unwrap();
        config.legacy_secrets = LegacySecrets::build(&legacy_value(&config).unwrap(), found);

        let message = refusal(&config, "Mega").expect("Mega must refuse");
        assert!(message.contains("MegaPassword") && message.contains("again"), "{message}");
        assert!(!message.contains("AQAA"), "{message}");
        // Another destination, and the FTP account whose password is readable, upload as usual.
        assert_eq!(refusal(&config, "Pastebin"), None);
        assert_eq!(refusal(&config, "FTP"), None);
        // The FTP account with the unreadable password refuses.
        config.ftp_selected_file = 1;
        assert!(refusal(&config, "FTP").is_some_and(|m| m.contains("Password")));
        // Entering the password again lifts it.
        config.mega_password = "entered".into();
        assert_eq!(refusal(&config, "Mega"), None);
    }

    #[test]
    fn a_blob_that_reached_the_settings_otherwise_is_never_sent() {
        let mut config = UploadersConfig::default();
        config.pastebin_settings.user_key = Some("$DPAPIEncrypted$AQAA".into());
        let message = refusal(&config, "Pastebin").expect("Pastebin must refuse");
        assert!(message.contains("UserKey"), "{message}");
        assert!(refuse(&config, "pastebin").is_some(), "destination names are matched without case");
        assert_eq!(refusal(&config, "Mega"), None);
    }

    #[test]
    fn an_instance_on_the_legacy_account_refuses_like_the_legacy_destination() {
        let mut raw = json!({"MegaEmail": "a@b.c", "MegaPassword": "$DPAPIEncrypted$AQAA"});
        let found = unprotect_tree(&mut raw, &|_| None);
        let mut config: UploadersConfig = serde_json::from_value(raw).unwrap();
        config.legacy_secrets = LegacySecrets::build(&legacy_value(&config).unwrap(), found);
        let mut routes = crate::FileTypeRouteTable::default();
        // No secret store of its own: it uploads with the legacy account, so the unreadable password applies.
        let inst = routes.add_instance("My Mega", "Mega", json!({}), None).unwrap();
        let target = crate::RouteTarget::Instance { id: inst.id.clone(), name: inst.name.clone(), uploader: inst.uploader.clone() };
        let interaction: std::sync::Arc<dyn crate::Interaction> = std::sync::Arc::new(crate::NoInteraction);
        let r = crate::routes::upload_resolved(&crate::Job::default(), &config, &routes, &target, std::sync::Arc::from(&b"x"[..]), "x.png", &interaction);
        assert!(r.is_error() && r.errors_text().contains("MegaPassword"), "{}", r.errors_text());
    }

    /// The Windows round trip: a value encrypted by `ProtectedData.Protect(…, null, CurrentUser)` as ShareX writes it
    /// is read back by [`unprotect`].
    #[cfg(windows)]
    #[test]
    fn a_value_encrypted_like_sharex_on_windows_is_decrypted() {
        let blob = crate::sys::dpapi_protect("pässword".as_bytes()).expect("CryptProtectData");
        let value = format!("{PREFIX}{}", base64::engine::general_purpose::STANDARD.encode(blob));
        assert_eq!(unprotect(&value).as_deref(), Some("pässword"));
        assert_eq!(unprotect(&format!("{PREFIX}AQAAANCMnd8BFdERjHoAwE=")), None);
    }
}
