//! Sign-in and token refresh of a destination instance's own OAuth 2.0 account (R008 §3.1, §3.9, ShareX#80).
//!
//! An instance's account lives only in its secret entry (`instance.secret_ref`): `<ConfigKey>.client_secret`,
//! `.access_token`, `.refresh_token` and `.expire_date`. Its settings JSON keeps just `{"Client_ID": ...}` under the
//! account key, so no token appears in `FileTypeRoutes.json`. Nothing here reads or writes `UploadersConfig.json` or
//! another instance's entry.
//!
//! Sign-in is split in two so a UI can run the slow half off its thread: [`authorize_instance`] talks to the browser
//! and the provider and touches no store, [`commit_sign_in`] writes the result to the instance's entry.

use crate::config::UploadersConfig;
use crate::http::Job;
use crate::instance_secrets::{
    instance_secret_key, load_instance_secrets, oauth_keys_for, oauth2_slot_mut, seal_instance,
};
use crate::instances::DestinationInstance;
use crate::oauth::listener::{OAuthListenerError, authorize_in_browser};
use crate::oauth::oauth2::{self, OAuth2ClientConfig};
use crate::oauth::secrets::SecretStore;
use crate::oauth::{OAuth2Info, OAuth2Token};
use crate::{box_storage, dropbox, gcs, gist, google_drive, imgur, onedrive, youtube};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::sync::Mutex;
use std::time::Duration;

/// Held while this module reads and changes an instance's secret entry, so a refresh finishing late, a sign-in and a
/// sign-out in this process never interleave their read-modify-write of one entry.
static ENTRY_LOCK: Mutex<()> = Mutex::new(());

fn entry_guard() -> std::sync::MutexGuard<'static, ()> {
    ENTRY_LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

/// The `UploadersConfig` key of the signed-in user's name an uploader shows next to its account, if it has one.
fn user_info_key(uploader: &str) -> Option<&'static str> {
    match uploader {
        "GoogleDrive" => Some("GoogleDriveUserInfo"),
        "YouTube" => Some("YouTubeUserInfo"),
        "GoogleCloudStorage" => Some("GoogleCloudStorageUserInfo"),
        _ => None,
    }
}

/// Replaces the stored user info with the new account's (or an empty one), so the previous account's name never stays
/// next to other tokens. An empty object, not a missing key: a missing key lets the legacy account's name show through.
fn set_user_info(settings: &mut Value, uploader: &str, who: &str) {
    if let (Some(key), Value::Object(map)) = (user_info_key(uploader), settings) {
        map.insert(key.to_string(), json!({ "name": who }));
    }
}

/// The authorization and token endpoints and scope an OAuth 2.0 uploader signs in with, as the Rust uploaders already
/// use them (the uploaders' own `oauth2_config()` where there is one, else their authorize and token constants).
/// `None` for an uploader with no OAuth 2.0 account (Flickr and Photobucket are OAuth 1.0a and are not handled here).
pub fn oauth2_client_config_for(uploader: &str) -> Option<OAuth2ClientConfig> {
    let plain = |authorization: &str, token: String, scope: &str| OAuth2ClientConfig {
        authorization_endpoint: authorization.into(),
        token_endpoint: token,
        user_info_endpoint: None,
        scope: scope.into(),
        pkce: None,
        extra_auth_params: Vec::new(),
        extra_token_params: Vec::new(),
    };
    Some(match uploader {
        "Dropbox" => plain(dropbox::AUTHORIZE_URL, format!("{}/oauth2/token", dropbox::API_BASE), ""),
        "Imgur" => plain(
            &format!("{}/oauth2/authorize", imgur::IMGUR_API_BASE),
            format!("{}/oauth2/token", imgur::IMGUR_API_BASE),
            "",
        ),
        "Gist" => plain(gist::AUTHORIZE_URL, gist::ACCESS_TOKEN_URL.into(), "gist"),
        "Box" => plain(box_storage::AUTHORIZE_URL, box_storage::TOKEN_URL.into(), ""),
        "OneDrive" => onedrive::oauth2_config(),
        "GoogleDrive" => google_drive::oauth2_config(),
        "YouTube" => youtube::oauth2_config(),
        "GoogleCloudStorage" => gcs::oauth2_config(),
        _ => return None,
    })
}

/// The `UploadersConfig` account key of an OAuth 2.0 uploader (`"DropboxOAuth2Info"`), `None` for any other.
pub fn account_key_for(uploader: &str) -> Option<&'static str> {
    oauth2_client_config_for(uploader)?;
    oauth_keys_for(uploader).first().copied()
}

/// A client ID and secret copied from the legacy account of `uploader` (never its tokens), for an instance that has
/// none of its own. `None` when the legacy account has no client ID.
pub fn legacy_client_for(uploader: &str, config: &UploadersConfig) -> Option<(String, String)> {
    let key = account_key_for(uploader)?;
    let mut copy = config.clone();
    let info = oauth2_slot_mut(&mut copy, key)?.as_ref()?;
    (!info.client_id.is_empty()).then(|| (info.client_id.clone(), info.client_secret.clone()))
}

fn secret_of(secrets: &BTreeMap<String, String>, key: &str, field: &str) -> Option<String> {
    secrets.get(&format!("{key}.{field}")).cloned().filter(|v| !v.is_empty())
}

/// Whether the instance has a stored access token. Reads the store; a missing or unreadable entry is "not signed in".
pub fn is_signed_in(store: &dyn SecretStore, instance: &DestinationInstance) -> bool {
    let Some(key) = account_key_for(&instance.uploader) else { return false };
    load_instance_secrets(store, instance.secret_ref.as_deref())
        .map(|s| secret_of(&s, key, "access_token").is_some())
        .unwrap_or(false)
}

/// The client ID and secret the instance signs in with: its own (`Client_ID` in its settings, the secret in its entry),
/// else `fallback` (see [`legacy_client_for`]). Fails with a plain message when there is none.
pub fn resolve_client(
    store: &dyn SecretStore,
    instance: &DestinationInstance,
    fallback: Option<(String, String)>,
) -> Result<(String, String), String> {
    let key = account_key_for(&instance.uploader).ok_or_else(|| format!("{} does not sign in with OAuth 2.0.", instance.uploader))?;
    let secrets = load_instance_secrets(store, instance.secret_ref.as_deref())
        .map_err(|e| format!("The credentials of '{}' could not be read: {e}", instance.name))?;
    let id = instance
        .settings
        .get(key)
        .and_then(|o| o.get("Client_ID"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    if let Some(id) = id {
        // A secret typed into the settings JSON (`Client_Secret`) is newer than the one a sign-in stored.
        let secret = secret_of(&secrets, key, "Client_Secret").or_else(|| secret_of(&secrets, key, "client_secret")).unwrap_or_default();
        return Ok((id, secret));
    }
    fallback.filter(|(id, _)| !id.is_empty()).ok_or_else(|| {
        format!("'{}' has no Client_ID. Add {{\"{key}\": {{\"Client_ID\": \"...\", \"Client_Secret\": \"...\"}}}} to its settings, apply them, then sign in.", instance.name)
    })
}

/// A completed browser sign-in, not yet stored. Holds tokens: it has no `Debug` on purpose.
pub struct SignedIn {
    account_key: &'static str,
    info: OAuth2Info,
    /// The account's display name when the provider reports one (Google), else empty.
    pub who: String,
}

/// Runs the browser sign-in for `uploader` on a fresh account. Touches no store and no instance, so it can run on a
/// background thread. Cancel through `job.cancel`.
pub fn authorize_instance(
    job: &Job,
    uploader: &str,
    client: (String, String),
    config: &OAuth2ClientConfig,
    open_browser: impl FnOnce(&str),
    timeout: Duration,
) -> Result<SignedIn, String> {
    let account_key = account_key_for(uploader).ok_or_else(|| format!("{uploader} does not sign in with OAuth 2.0."))?;
    let mut info = OAuth2Info::new(client.0, client.1);
    let mut errors = Vec::new();
    match authorize_in_browser(job, &mut errors, &mut info, config, open_browser, timeout) {
        Ok(()) => {}
        Err(OAuthListenerError::Cancelled) => return Err("Sign-in was cancelled.".into()),
        Err(OAuthListenerError::Timeout) => return Err("Sign-in timed out waiting for the browser.".into()),
        Err(OAuthListenerError::AuthorizationFailed(m)) => {
            let detail = errors.first().cloned().unwrap_or(m);
            return Err(format!("Sign-in failed: {detail}"));
        }
        Err(e) => return Err(format!("Sign-in failed: {e}")),
    }
    if !info.is_authorized() {
        return Err("Sign-in failed: the provider returned no access token.".into());
    }
    let mut who = String::new();
    if let Some(endpoint) = config.user_info_endpoint.as_deref()
        && let Some(user) = oauth2::fetch_user_info(job, &mut errors, &info, endpoint)
    {
        who = user.name;
    }
    Ok(SignedIn { account_key, info, who })
}

fn account_extra(key: &str, info: &OAuth2Info) -> BTreeMap<String, String> {
    let token = info.token.clone().unwrap_or_default();
    let mut extra = BTreeMap::new();
    extra.insert(format!("{key}.client_secret"), info.client_secret.clone());
    extra.insert(format!("{key}.access_token"), token.access_token);
    extra.insert(format!("{key}.refresh_token"), token.refresh_token);
    extra.insert(format!("{key}.expire_date"), token.expire_date.unwrap_or_default());
    // The settings-JSON spelling is replaced by the canonical entry above.
    extra.insert(format!("{key}.Client_Secret"), String::new());
    extra
}

fn set_account_object(settings: &mut Value, key: &str, client_id: &str) {
    if !settings.is_object() {
        *settings = json!({});
    }
    if let Value::Object(map) = settings {
        map.insert(key.to_string(), json!({ "Client_ID": client_id }));
    }
}

/// Stores a completed sign-in as the instance's own account: tokens and client secret in its secret entry, only the
/// `Client_ID` in its settings. The instance stays (or becomes) sealed. All or nothing: on an error `instance` is
/// unchanged and the store was not written. Call it against the instance as it is now (not a copy taken before the
/// browser opened), so a settings change made meanwhile is kept.
pub fn commit_sign_in(store: &dyn SecretStore, instance: &mut DestinationInstance, signed: &SignedIn) -> Result<(), String> {
    if account_key_for(&instance.uploader) != Some(signed.account_key) {
        return Err("The instance changed while signing in. Nothing was stored.".into());
    }
    let mut candidate = instance.clone();
    set_account_object(&mut candidate.settings, signed.account_key, &signed.info.client_id);
    set_user_info(&mut candidate.settings, &candidate.uploader.clone(), &signed.who);
    let extra = account_extra(signed.account_key, &signed.info);
    let _guard = entry_guard();
    seal_instance(store, &mut candidate, Some(&extra))
        .map_err(|e| format!("The account of '{}' could not be stored securely: {e}. Nothing was changed.", instance.name))?;
    *instance = candidate;
    Ok(())
}

/// [`authorize_instance`] with explicit endpoints (tests point them at a mock), then [`commit_sign_in`]. Returns who
/// signed in, or an empty string. On any failure or timeout nothing is stored and `instance` is unchanged.
pub fn sign_in_instance_with_config(
    job: &Job,
    store: &dyn SecretStore,
    instance: &mut DestinationInstance,
    fallback_client: Option<(String, String)>,
    config: &OAuth2ClientConfig,
    open_browser: impl FnOnce(&str),
    timeout: Duration,
) -> Result<String, String> {
    let client = resolve_client(store, instance, fallback_client)?;
    let signed = authorize_instance(job, &instance.uploader, client, config, open_browser, timeout)?;
    commit_sign_in(store, instance, &signed)?;
    Ok(signed.who)
}

/// Signs `instance` in on its own with the real provider endpoints. See [`sign_in_instance_with_config`].
pub fn sign_in_instance(
    job: &Job,
    store: &dyn SecretStore,
    instance: &mut DestinationInstance,
    open_browser: impl FnOnce(&str),
    timeout: Duration,
) -> Result<String, String> {
    let config = oauth2_client_config_for(&instance.uploader).ok_or_else(|| format!("{} does not sign in with OAuth 2.0.", instance.uploader))?;
    sign_in_instance_with_config(job, store, instance, None, &config, open_browser, timeout)
}

/// Deletes this instance's tokens from its own secret entry. It keeps the account object, `Client_ID` and client
/// secret, so the instance stays sealed and can sign in again. Another instance and `UploadersConfig.json` are not touched.
pub fn sign_out_instance(store: &dyn SecretStore, instance: &mut DestinationInstance) -> Result<(), String> {
    let Some(key) = account_key_for(&instance.uploader) else { return Ok(()) };
    if instance.secret_ref.is_none() {
        return Ok(());
    }
    let mut extra = BTreeMap::new();
    for field in ["access_token", "refresh_token", "expire_date"] {
        extra.insert(format!("{key}.{field}"), String::new());
    }
    let mut candidate = instance.clone();
    set_user_info(&mut candidate.settings, &candidate.uploader.clone(), "");
    let _guard = entry_guard();
    seal_instance(store, &mut candidate, Some(&extra))
        .map_err(|e| format!("The account of '{}' could not be removed: {e}", instance.name))?;
    *instance = candidate;
    Ok(())
}

/// Uploaders that refresh an expired token themselves in C# ShareX. Dropbox and Gist do not (C# only checks the token
/// is present), so they are not refreshed here either.
fn refreshes_in_csharp(uploader: &str) -> bool {
    matches!(uploader, "Imgur" | "OneDrive" | "Box" | "GoogleDrive" | "YouTube" | "GoogleCloudStorage")
}

/// What a refresh before an upload did.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct RefreshReport {
    /// The upload uses a freshly refreshed token.
    pub refreshed: bool,
    /// Text for the user when the new token could not be stored (the provider may have invalidated the old refresh
    /// token, so the account may need a new sign-in). Put it in the upload result.
    pub warning: Option<String>,
}

/// Refreshes the sealed instance's expired token in `cfg` (the instance applied on top of the legacy config, in memory)
/// and writes the new token to that instance's own secret entry, so the next upload does not refresh again. Uploaders
/// refresh on a clone that is dropped after the upload, so without this a refreshed token (and a rotated refresh token)
/// would be lost. `Err` means the refresh itself failed; the upload then reports its own login error.
///
/// The write-back is a compare-and-swap (see `persist_token`): a sign-in, sign-out or removal that happened while the
/// refresh was running wins, and the refreshed token is dropped for the entry.
pub fn refresh_before_upload(job: &Job, store: &dyn SecretStore, instance: &DestinationInstance, cfg: &mut UploadersConfig) -> Result<RefreshReport, String> {
    refresh_before_upload_at(job, store, instance, cfg, None)
}

/// [`refresh_before_upload`] with an endpoint override for tests: the API base for Imgur, the token endpoint otherwise.
pub fn refresh_before_upload_at(
    job: &Job,
    store: &dyn SecretStore,
    instance: &DestinationInstance,
    cfg: &mut UploadersConfig,
    endpoint: Option<&str>,
) -> Result<RefreshReport, String> {
    let none = RefreshReport::default();
    let Some(secret_ref) = instance.secret_ref.as_deref() else { return Ok(none) };
    let uploader = instance.uploader.as_str();
    if !refreshes_in_csharp(uploader) {
        return Ok(none);
    }
    let Some(key) = account_key_for(uploader) else { return Ok(none) };
    let Some(Some(info)) = oauth2_slot_mut(cfg, key) else { return Ok(none) };
    let expired = info.token.as_ref().is_some_and(OAuth2Token::is_expired);
    let has_refresh = info.token.as_ref().is_some_and(|t| !t.refresh_token.is_empty());
    if !info.is_authorized() || !expired || !has_refresh {
        return Ok(none);
    }
    let started = info.token.as_ref().map(|t| t.refresh_token.clone()).unwrap_or_default();
    let mut fresh = info.clone();
    let mut errors = Vec::new();
    let ok = match uploader {
        "Imgur" => imgur::refresh_access_token_at(job, &mut errors, &mut fresh, endpoint.unwrap_or(imgur::IMGUR_API_BASE)),
        "Box" => box_storage::refresh_token_at(job, &mut errors, &mut fresh, endpoint.unwrap_or(box_storage::TOKEN_URL)),
        "OneDrive" => onedrive::refresh_token_at(job, &mut errors, &mut fresh, endpoint.unwrap_or(onedrive::TOKEN_ENDPOINT)),
        _ => {
            let mut config = oauth2_client_config_for(uploader).ok_or_else(|| "no OAuth 2.0 configuration".to_string())?;
            if let Some(e) = endpoint {
                config.token_endpoint = e.to_string();
            }
            oauth2::refresh_token(job, &mut errors, &mut fresh, &config)
        }
    };
    if !ok {
        return Err(format!("The access token of '{}' could not be refreshed.", instance.name));
    }
    // This upload uses the refreshed account whether or not it could be stored.
    let stored = persist_token(store, secret_ref, key, &started, &fresh);
    if let Some(slot) = oauth2_slot_mut(cfg, key) {
        *slot = Some(fresh);
    }
    let warning = stored.err().map(|e| {
        format!(
            "The account of '{}' was refreshed but the new token could not be stored ({e}). If its provider replaced the refresh token, sign in to this destination again.",
            instance.name
        )
    });
    Ok(RefreshReport { refreshed: true, warning })
}

/// Writes the token fields of `info` into the entry at `secret_ref`, and only those three fields, if the entry still holds
/// the refresh token this refresh started from. `Ok(false)`: the entry changed (a newer sign-in or sign-out) or is gone
/// (the instance was removed), so nothing is written and no entry is created.
fn persist_token(store: &dyn SecretStore, secret_ref: &str, key: &str, started: &str, info: &OAuth2Info) -> Result<bool, String> {
    let _guard = entry_guard();
    let fail = |e: &dyn std::fmt::Display| e.to_string();
    if store.get(secret_ref).map_err(|e| fail(&e))?.is_none() {
        return Ok(false);
    }
    let mut secrets = load_instance_secrets(store, Some(secret_ref)).map_err(|e| fail(&e))?;
    let current = secret_of(&secrets, key, "refresh_token").unwrap_or_default();
    if current != started {
        return Ok(false);
    }
    let token = info.token.clone().unwrap_or_default();
    for (field, value) in [
        ("access_token", token.access_token),
        ("refresh_token", token.refresh_token),
        ("expire_date", token.expire_date.unwrap_or_default()),
    ] {
        let path = format!("{key}.{field}");
        if value.is_empty() {
            secrets.remove(&path);
        } else {
            secrets.insert(path, value);
        }
    }
    let json = serde_json::to_string(&secrets).map_err(|e| fail(&e))?;
    store.set(secret_ref, &json).map_err(|e| fail(&e))?;
    Ok(true)
}

/// A copy of an instance's secret entry, to put back if the route table cannot be written after the entry was.
pub struct EntrySnapshot {
    key: String,
    raw: Option<String>,
}

/// Remembers the entry `instance` is (or would be) stored under. Take it before [`commit_sign_in`] or [`sign_out_instance`].
pub fn snapshot_entry(store: &dyn SecretStore, instance: &DestinationInstance) -> Result<EntrySnapshot, String> {
    let key = instance.secret_ref.clone().unwrap_or_else(|| instance_secret_key(&instance.uploader, &instance.id));
    let raw = store.get(&key).map_err(|e| format!("The credentials of '{}' could not be read: {e}", instance.name))?;
    Ok(EntrySnapshot { key, raw })
}

/// Puts the entry back exactly as it was when the snapshot was taken (deleting it if it did not exist).
pub fn restore_entry(store: &dyn SecretStore, snapshot: &EntrySnapshot) {
    let _guard = entry_guard();
    let result = match &snapshot.raw {
        Some(raw) => store.set(&snapshot.key, raw),
        None => store.delete(&snapshot.key),
    };
    if let Err(e) = result {
        log::warn!("The secret entry {} could not be restored: {e}", snapshot.key);
    }
}

/// The secret-store key a sealed instance of `uploader` with `id` is stored under (re-exported for callers and tests).
pub fn entry_key(uploader: &str, id: &str) -> String {
    instance_secret_key(uploader, id)
}
