//! Secret isolation for destination instances (R008 §3.9): credentials are moved out of
//! `FileTypeRoutes.json` into a [`SecretStore`] and put back in memory only while an upload runs.
//!
//! A secret is addressed by a path: a dotted JSON path inside the instance settings (`"SecretAccessKey"`,
//! `"CheveretoUploader.APIKey"`), or `"<ConfigKey>.<field>"` for the OAuth accounts of `UploadersConfig`
//! (`"DropboxOAuth2Info.access_token"`), whose secret fields never serialize.

use crate::config::UploadersConfig;
use crate::instances::DestinationInstance;
use crate::oauth::secrets::{SecretError, SecretStore};
use crate::oauth::{OAuth2Info, OAuth2Token, OAuthInfo};
use serde_json::Value;
use std::collections::BTreeMap;

/// Setting names that hold a credential, matched at any depth of an instance's settings.
pub const SECRET_KEYS: &[&str] = &[
    "SecretAccessKey",
    "UserAPIKey",
    "APIKey",
    "Password",
    "PastePassword",
    "UserKey",
    "Auth_token",
    "B2ApplicationKey",
    "AzureStorageAccountAccessKey",
    "OwnCloudPassword",
    "SeafileAuthToken",
    "SeafileEncryptedLibraryPassword",
    "SeafileSharePassword",
    "ImmichAPIKey",
    "VgymeUserKey",
    "Paste_eeUserKey",
    "UpasteUserKey",
    "OneTimeSecretAPIKey",
    "PuushAPIKey",
    "MegaPassword",
    "MegaSessionID",
    "MegaMasterKey",
    "MediaFirePassword",
    "SendSpacePassword",
    "StreamablePassword",
    "SulAPIKey",
    "LocalhostrPassword",
    "EmailPassword",
    "FirebaseWebAPIKey",
    "YourlsSignature",
    "YourlsPassword",
    "PolrAPIKey",
    "ZeroWidthShortenerToken",
    "Client_Secret",
];

const OAUTH2_KEYS: &[&str] = &[
    "ImgurOAuth2Info",
    "GistOAuth2Info",
    "DropboxOAuth2Info",
    "OneDriveV2OAuth2Info",
    "GoogleDriveOAuth2Info",
    "BoxOAuth2Info",
    "YouTubeOAuth2Info",
    "GoogleCloudStorageOAuth2Info",
];
const OAUTH1_KEYS: &[&str] = &["FlickrOAuthInfo", "PhotobucketOAuthInfo"];

/// The `UploadersConfig` OAuth account keys an uploader signs in with.
pub fn oauth_keys_for(uploader: &str) -> &'static [&'static str] {
    match uploader {
        "Imgur" => &["ImgurOAuth2Info"],
        "Gist" => &["GistOAuth2Info"],
        "Dropbox" => &["DropboxOAuth2Info"],
        "OneDrive" => &["OneDriveV2OAuth2Info"],
        "GoogleDrive" => &["GoogleDriveOAuth2Info"],
        "Box" => &["BoxOAuth2Info"],
        "YouTube" => &["YouTubeOAuth2Info"],
        "GoogleCloudStorage" => &["GoogleCloudStorageOAuth2Info"],
        "Flickr" => &["FlickrOAuthInfo"],
        "Photobucket" => &["PhotobucketOAuthInfo"],
        _ => &[],
    }
}

fn is_oauth_path(path: &str) -> bool {
    path.split_once('.').is_some_and(|(k, _)| OAUTH2_KEYS.contains(&k) || OAUTH1_KEYS.contains(&k))
}

fn oauth2_slot<'a>(cfg: &'a mut UploadersConfig, key: &str) -> Option<&'a mut Option<OAuth2Info>> {
    Some(match key {
        "ImgurOAuth2Info" => &mut cfg.imgur_oauth2_info,
        "GistOAuth2Info" => &mut cfg.gist_oauth2_info,
        "DropboxOAuth2Info" => &mut cfg.dropbox_oauth2_info,
        "OneDriveV2OAuth2Info" => &mut cfg.onedrive_v2_oauth2_info,
        "GoogleDriveOAuth2Info" => &mut cfg.google_drive_oauth2_info,
        "BoxOAuth2Info" => &mut cfg.box_oauth2_info,
        "YouTubeOAuth2Info" => &mut cfg.youtube_oauth2_info,
        "GoogleCloudStorageOAuth2Info" => &mut cfg.google_cloud_storage_oauth2_info,
        _ => return None,
    })
}

fn oauth2_ref<'a>(cfg: &'a UploadersConfig, key: &str) -> Option<&'a Option<OAuth2Info>> {
    Some(match key {
        "ImgurOAuth2Info" => &cfg.imgur_oauth2_info,
        "GistOAuth2Info" => &cfg.gist_oauth2_info,
        "DropboxOAuth2Info" => &cfg.dropbox_oauth2_info,
        "OneDriveV2OAuth2Info" => &cfg.onedrive_v2_oauth2_info,
        "GoogleDriveOAuth2Info" => &cfg.google_drive_oauth2_info,
        "BoxOAuth2Info" => &cfg.box_oauth2_info,
        "YouTubeOAuth2Info" => &cfg.youtube_oauth2_info,
        "GoogleCloudStorageOAuth2Info" => &cfg.google_cloud_storage_oauth2_info,
        _ => return None,
    })
}

fn oauth1_slot<'a>(cfg: &'a mut UploadersConfig, key: &str) -> Option<&'a mut Option<OAuthInfo>> {
    Some(match key {
        "FlickrOAuthInfo" => &mut cfg.flickr_oauth_info,
        "PhotobucketOAuthInfo" => &mut cfg.photobucket_oauth_info,
        _ => return None,
    })
}

fn oauth1_ref<'a>(cfg: &'a UploadersConfig, key: &str) -> Option<&'a Option<OAuthInfo>> {
    Some(match key {
        "FlickrOAuthInfo" => &cfg.flickr_oauth_info,
        "PhotobucketOAuthInfo" => &cfg.photobucket_oauth_info,
        _ => return None,
    })
}

/// The non-serializing OAuth secrets of the accounts `uploader` uses, read from the in-memory config.
pub fn config_oauth_secrets(uploader: &str, config: &UploadersConfig) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    let mut put = |key: &str, field: &str, value: &str| {
        if !value.is_empty() {
            out.insert(format!("{key}.{field}"), value.to_string());
        }
    };
    for key in oauth_keys_for(uploader) {
        if let Some(Some(info)) = oauth2_ref(config, key) {
            put(key, "client_secret", &info.client_secret);
            if let Some(t) = &info.token {
                put(key, "access_token", &t.access_token);
                put(key, "refresh_token", &t.refresh_token);
            }
        }
        if let Some(Some(info)) = oauth1_ref(config, key) {
            put(key, "consumer_secret", &info.consumer_secret);
            put(key, "consumer_private_key", &info.consumer_private_key);
            put(key, "auth_secret", &info.auth_secret);
            put(key, "auth_verifier", &info.auth_verifier);
            put(key, "user_secret", &info.user_secret);
        }
    }
    out
}

/// Names (case-insensitive, contains) of a custom uploader's headers, arguments and parameters that carry a credential.
const SENSITIVE_NAME_PARTS: &[&str] = &["authorization", "api-key", "api_key", "apikey", "token", "secret", "password", "passwd", "signature"];

fn is_sensitive_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    SENSITIVE_NAME_PARTS.iter().any(|p| lower.contains(p))
}

/// The maps of a custom uploader whose sensitive entries are credentials.
fn is_custom_map(name: &str) -> bool {
    ["Headers", "Arguments", "Parameters"].iter().any(|n| n.eq_ignore_ascii_case(name))
}

/// Removes every credential from `settings` and returns them by path (non-empty ones only). The keys are removed, not
/// blanked: a settings merge over the legacy config then keeps the legacy value instead of overwriting it with "".
pub fn extract_instance_secrets(settings: &mut Value) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    walk(settings, "", false, &mut out);
    out
}

fn walk(value: &mut Value, prefix: &str, custom_map: bool, out: &mut BTreeMap<String, String>) {
    let Value::Object(map) = value else { return };
    let keys: Vec<String> = map.keys().cloned().collect();
    for k in keys {
        let path = if prefix.is_empty() { k.clone() } else { format!("{prefix}.{k}") };
        // A name with a dot cannot be addressed by a dotted path; it stays where it is.
        let secret = !k.contains('.') && (SECRET_KEYS.contains(&k.as_str()) || (custom_map && is_sensitive_name(&k)));
        let Some(v) = map.get_mut(&k) else { continue };
        if secret {
            if let Value::String(text) = v {
                let text = std::mem::take(text);
                if !text.is_empty() {
                    out.insert(path, text);
                }
                map.remove(&k);
            }
        } else if v.is_object() {
            walk(v, &path, is_custom_map(&k), out);
        }
    }
}

fn set_path(settings: &mut Value, path: &str, value: String) {
    let mut cur = settings;
    let mut parts = path.split('.').peekable();
    while let Some(part) = parts.next() {
        if !cur.is_object() {
            return;
        }
        let map = cur.as_object_mut().unwrap();
        if parts.peek().is_none() {
            map.insert(part.to_string(), Value::String(value));
            return;
        }
        cur = map.entry(part.to_string()).or_insert_with(|| Value::Object(Default::default()));
    }
}

/// A settings snapshot with every credential moved out, and those credentials.
pub fn snapshot_with_secrets_from_config(uploader: &str, config: &UploadersConfig) -> (Value, BTreeMap<String, String>) {
    let mut settings = crate::instances::snapshot_settings_from_config(uploader, config);
    let mut secrets = extract_instance_secrets(&mut settings);
    secrets.extend(config_oauth_secrets(uploader, config));
    (settings, secrets)
}

/// The secret-store key of an instance.
pub fn instance_secret_key(uploader: &str, instance_id: &str) -> String {
    format!("instance:{}:{instance_id}", uploader.to_ascii_lowercase())
}

/// Stores `secrets` for an instance; `None` when there are none.
pub fn save_instance_secrets(
    store: &dyn SecretStore,
    uploader: &str,
    instance_id: &str,
    secrets: &BTreeMap<String, String>,
) -> Result<Option<String>, SecretError> {
    if secrets.is_empty() {
        return Ok(None);
    }
    let key = instance_secret_key(uploader, instance_id);
    let json = serde_json::to_string(secrets).map_err(|e| SecretError::Backend(e.to_string()))?;
    store.set(&key, &json)?;
    Ok(Some(key))
}

/// Loads an instance's secrets; entries that are not strings are read as their JSON text.
pub fn load_instance_secrets(store: &dyn SecretStore, secret_ref: Option<&str>) -> Result<BTreeMap<String, String>, SecretError> {
    let Some(key) = secret_ref else { return Ok(BTreeMap::new()) };
    let Some(raw) = store.get(key)? else { return Ok(BTreeMap::new()) };
    let value: Value = serde_json::from_str(&raw).map_err(|e| SecretError::Corrupted(e.to_string()))?;
    let Value::Object(map) = value else { return Ok(BTreeMap::new()) };
    Ok(map
        .into_iter()
        .map(|(k, v)| match v {
            Value::String(s) => (k, s),
            other => (k, other.to_string()),
        })
        .collect())
}

/// Moves the credentials of `settings` into the store (merged with any already stored) and returns the key.
pub fn store_settings_secrets(
    store: &dyn SecretStore,
    uploader: &str,
    instance_id: &str,
    existing_ref: Option<&str>,
    settings: &mut Value,
    extra: Option<&BTreeMap<String, String>>,
) -> Result<Option<String>, SecretError> {
    let mut all = load_instance_secrets(store, existing_ref)?;
    // Blank setting names are kept: a new value replaces the stored one only when it is not empty.
    all.extend(extract_instance_secrets(settings));
    if let Some(extra) = extra {
        all.extend(extra.iter().map(|(k, v)| (k.clone(), v.clone())));
    }
    save_instance_secrets(store, uploader, instance_id, &all)
}

fn apply_oauth_slot(cfg: &mut UploadersConfig, base: &UploadersConfig, key: &str, obj: &Value, secrets: &BTreeMap<String, String>) {
    let get = |field: &str| secrets.get(&format!("{key}.{field}")).cloned();
    if oauth2_slot(cfg, key).is_some() {
        let mut info: OAuth2Info = serde_json::from_value(obj.clone()).unwrap_or_default();
        let base_info = oauth2_ref(base, key).and_then(|b| b.as_ref()).filter(|b| b.client_id == info.client_id);
        match get("client_secret").or_else(|| base_info.map(|b| b.client_secret.clone()).filter(|s| !s.is_empty())) {
            Some(s) => info.client_secret = s,
            None => {}
        }
        let access = get("access_token").or_else(|| base_info.and_then(|b| b.token.as_ref().map(|t| t.access_token.clone())).filter(|s| !s.is_empty()));
        let refresh = get("refresh_token").or_else(|| base_info.and_then(|b| b.token.as_ref().map(|t| t.refresh_token.clone())).filter(|s| !s.is_empty()));
        if access.is_some() || refresh.is_some() {
            let token = info.token.get_or_insert_with(OAuth2Token::default);
            if let Some(a) = access {
                token.access_token = a;
            }
            if let Some(r) = refresh {
                token.refresh_token = r;
            }
        }
        if let Some(slot) = oauth2_slot(cfg, key) {
            *slot = Some(info);
        }
    } else if oauth1_slot(cfg, key).is_some() {
        let mut info: OAuthInfo = serde_json::from_value(obj.clone()).unwrap_or_default();
        let base_info = oauth1_ref(base, key).and_then(|b| b.as_ref()).filter(|b| b.consumer_key == info.consumer_key);
        let mut set = |field: &str, target: &mut String, from_base: Option<&String>| {
            if let Some(v) = get(field).or_else(|| from_base.cloned().filter(|s| !s.is_empty())) {
                *target = v;
            }
        };
        set("consumer_secret", &mut info.consumer_secret, base_info.map(|b| &b.consumer_secret));
        set("consumer_private_key", &mut info.consumer_private_key, base_info.map(|b| &b.consumer_private_key));
        set("auth_secret", &mut info.auth_secret, base_info.map(|b| &b.auth_secret));
        set("auth_verifier", &mut info.auth_verifier, base_info.map(|b| &b.auth_verifier));
        set("user_secret", &mut info.user_secret, base_info.map(|b| &b.user_secret));
        if let Some(slot) = oauth1_slot(cfg, key) {
            *slot = Some(info);
        }
    }
}

/// Applies a destination instance on top of `base`, hydrating its secrets from `store` in memory only so each
/// instance (including two accounts of the same OAuth service) uploads with its own credentials.
pub fn apply_instance_to_config_with_secrets(
    base: &UploadersConfig,
    instance: &DestinationInstance,
    store: Option<&dyn SecretStore>,
) -> (UploadersConfig, Option<usize>) {
    let secrets = store
        .and_then(|s| load_instance_secrets(s, instance.secret_ref.as_deref()).ok())
        .unwrap_or_default();
    let mut inst = instance.clone();
    let mut oauth_secrets = BTreeMap::new();
    for (path, value) in secrets {
        if is_oauth_path(&path) {
            oauth_secrets.insert(path, value);
        } else {
            set_path(&mut inst.settings, &path, value);
        }
    }
    let (mut cfg, idx) = crate::instances::apply_instance_settings(base, &inst);
    // The settings merge round-trips the config through JSON, which drops OAuth secrets: restore every account
    // from `base`, then let the instance's own accounts replace the ones it carries.
    for key in OAUTH2_KEYS {
        if let (Some(slot), Some(b)) = (oauth2_slot(&mut cfg, key), oauth2_ref(base, key)) {
            *slot = b.clone();
        }
    }
    for key in OAUTH1_KEYS {
        if let (Some(slot), Some(b)) = (oauth1_slot(&mut cfg, key), oauth1_ref(base, key)) {
            *slot = b.clone();
        }
    }
    for key in oauth_keys_for(&inst.uploader) {
        if let Some(obj) = inst.settings.get(*key).filter(|v| v.is_object()) {
            apply_oauth_slot(&mut cfg, base, key, obj, &oauth_secrets);
        }
    }
    (cfg, idx)
}

/// Moves an instance's credentials out of its settings into `store` and points `secret_ref` at them (R008 §3.9).
/// `extra` are credentials that never serialize with the settings (OAuth accounts). Credentials already stored for the
/// instance are kept unless a new non-empty value replaces them.
pub fn seal_instance(
    store: &dyn SecretStore,
    instance: &mut DestinationInstance,
    extra: Option<&BTreeMap<String, String>>,
) -> Result<(), SecretError> {
    let existing = instance.secret_ref.clone();
    let key = store_settings_secrets(store, &instance.uploader, &instance.id, existing.as_deref(), &mut instance.settings, extra)?;
    instance.secret_ref = key.or(existing);
    Ok(())
}

/// Whether any credential is still inline in `settings` (used to pin R008 §3.9 in tests and on save).
pub fn has_inline_secrets(settings: &Value) -> bool {
    let mut copy = settings.clone();
    !extract_instance_secrets(&mut copy).is_empty()
}
