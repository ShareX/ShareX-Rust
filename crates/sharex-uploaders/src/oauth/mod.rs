//! OAuth 1.0a and OAuth 2.0 foundation (`ShareX.UploadersLib/OAuth/`):
//! data models, PKCE, RFC 5849 signing, RFC 6749 token exchange and refresh,
//! loopback browser sign-in, and out-of-settings secret storage (R008 §3.9).
#![allow(non_camel_case_types)]

pub mod coordinator;
pub mod listener;
pub mod oauth1;
pub mod oauth2;
pub mod pasted;
pub mod refreshed;
pub mod secrets;

use crate::crypto;
use secrets::{SecretError, SecretStore};
use serde::{Deserialize, Serialize};
use sharex_core::named_enum;
use sharex_l10n::{tr, uploaders as s};

pub use coordinator::RefreshCoordinator;
pub use listener::{LoopbackListener, OAuthCallback, OAuthListenerError, authorize_in_browser};
pub use oauth2::{OAuth2ClientConfig, google_oauth2_config};
pub use refreshed::{OAuthAccount, RefreshedOAuth, store_refreshed_token};
pub use secrets::{FileSecretStore, MemorySecretStore, PlatformSecretStore};

named_enum! {
    /// `OAuthInfo.OAuthInfoSignatureMethod`.
    pub enum OAuth1SignatureMethod {
        HMAC_SHA1,
        RSA_SHA1,
    }
}

thread_local! {
    static WRITING_LEGACY_FILE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// `skip_serializing_if` of every OAuth secret: true (hide) unless the legacy `UploadersConfig.json` is being written.
pub(crate) fn hide_secret<T>(_: &T) -> bool {
    !WRITING_LEGACY_FILE.with(|c| c.get())
}

/// While alive on this thread, OAuth secrets and tokens serialize like C# ShareX writes them. Held only while saving
/// `UploadersConfig.json`, which must stay readable by C# ShareX in the same settings folder (SC-01).
pub struct LegacyFileGuard(bool);

pub fn legacy_file_guard() -> LegacyFileGuard {
    LegacyFileGuard(WRITING_LEGACY_FILE.with(|c| c.replace(true)))
}

impl Drop for LegacyFileGuard {
    fn drop(&mut self) {
        WRITING_LEGACY_FILE.with(|c| c.set(self.0));
    }
}

/// Formats a secret string without revealing its contents.
pub(crate) fn redact_str(s: &str) -> &'static str {
    if s.is_empty() { "" } else { "<redacted>" }
}

/// OAuth 1.0a credentials (`ShareX.UploadersLib/OAuth/OAuthInfo.cs`).
///
/// Secret fields (`consumer_secret`, `consumer_private_key`, `auth_secret`, `auth_verifier`, `user_secret`)
/// are marked `#[serde(skip_serializing_if = "hide_secret")]` so serializing settings never writes secrets to disk (R008 §3.9),
/// while legacy `UploadersConfig.json` files containing inline secrets can still be deserialized and migrated
/// into a [`SecretStore`].
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct OAuthInfo {
    pub description: String,
    #[serde(rename = "OAuthVersion")]
    pub oauth_version: String,
    pub consumer_key: String,
    #[serde(skip_serializing_if = "hide_secret")]
    pub consumer_secret: String,
    #[serde(skip_serializing_if = "hide_secret")]
    pub consumer_private_key: String,
    pub signature_method: OAuth1SignatureMethod,
    pub auth_token: String,
    #[serde(skip_serializing_if = "hide_secret")]
    pub auth_secret: String,
    #[serde(skip_serializing_if = "hide_secret")]
    pub auth_verifier: String,
    pub user_token: String,
    #[serde(skip_serializing_if = "hide_secret")]
    pub user_secret: String,
    /// Reference key in [`SecretStore`] holding this account's secrets (R008 §3.9).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub secret_ref: Option<String>,
}

impl std::fmt::Debug for OAuthInfo {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OAuthInfo")
            .field("description", &self.description)
            .field("oauth_version", &self.oauth_version)
            .field("consumer_key", &self.consumer_key)
            .field("consumer_secret", &redact_str(&self.consumer_secret))
            .field("consumer_private_key", &redact_str(&self.consumer_private_key))
            .field("signature_method", &self.signature_method)
            .field("auth_token", &self.auth_token)
            .field("auth_secret", &redact_str(&self.auth_secret))
            .field("auth_verifier", &redact_str(&self.auth_verifier))
            .field("user_token", &self.user_token)
            .field("user_secret", &redact_str(&self.user_secret))
            .field("secret_ref", &self.secret_ref)
            .finish()
    }
}

impl Default for OAuthInfo {
    fn default() -> Self {
        Self {
            description: tr(s::OAuthInfo_New_account).to_string(),
            oauth_version: "1.0".into(),
            consumer_key: String::new(),
            consumer_secret: String::new(),
            consumer_private_key: String::new(),
            signature_method: OAuth1SignatureMethod::HMAC_SHA1,
            auth_token: String::new(),
            auth_secret: String::new(),
            auth_verifier: String::new(),
            user_token: String::new(),
            user_secret: String::new(),
            secret_ref: None,
        }
    }
}

#[derive(Serialize, Deserialize, Default)]
struct OAuth1Secrets {
    consumer_secret: String,
    consumer_private_key: String,
    auth_secret: String,
    auth_verifier: String,
    user_secret: String,
}

impl OAuthInfo {
    pub fn new(consumer_key: impl Into<String>, consumer_secret: impl Into<String>) -> Self {
        Self { consumer_key: consumer_key.into(), consumer_secret: consumer_secret.into(), ..Self::default() }
    }

    pub fn with_user_token(
        consumer_key: impl Into<String>,
        consumer_secret: impl Into<String>,
        user_token: impl Into<String>,
        user_secret: impl Into<String>,
    ) -> Self {
        Self {
            consumer_key: consumer_key.into(),
            consumer_secret: consumer_secret.into(),
            user_token: user_token.into(),
            user_secret: user_secret.into(),
            ..Self::default()
        }
    }

    /// `OAuthInfo.CheckOAuth`.
    pub fn is_authorized(&self) -> bool {
        let has_consumer = !self.consumer_key.is_empty()
            && match self.signature_method {
                OAuth1SignatureMethod::HMAC_SHA1 => !self.consumer_secret.is_empty(),
                OAuth1SignatureMethod::RSA_SHA1 => !self.consumer_private_key.is_empty(),
            };
        has_consumer && !self.user_token.is_empty() && !self.user_secret.is_empty()
    }

    pub fn has_inline_secrets(&self) -> bool {
        !self.consumer_secret.is_empty()
            || !self.consumer_private_key.is_empty()
            || !self.auth_secret.is_empty()
            || !self.auth_verifier.is_empty()
            || !self.user_secret.is_empty()
    }

    /// Returns a copy with all secret fields cleared, suitable for diagnostics or settings serialization.
    pub fn redacted_for_settings(&self) -> Self {
        let mut copy = self.clone();
        copy.consumer_secret.clear();
        copy.consumer_private_key.clear();
        copy.auth_secret.clear();
        copy.auth_verifier.clear();
        copy.user_secret.clear();
        copy
    }

    /// Persists all OAuth 1.0a secrets to `store` under `key` and sets `secret_ref`.
    pub fn save_secrets(&mut self, store: &dyn SecretStore, key: &str) -> Result<(), SecretError> {
        let payload = OAuth1Secrets {
            consumer_secret: self.consumer_secret.clone(),
            consumer_private_key: self.consumer_private_key.clone(),
            auth_secret: self.auth_secret.clone(),
            auth_verifier: self.auth_verifier.clone(),
            user_secret: self.user_secret.clone(),
        };
        let json = serde_json::to_string(&payload).map_err(|e| SecretError::Backend(e.to_string()))?;
        store.set(key, &json)?;
        self.secret_ref = Some(key.to_string());
        Ok(())
    }

    /// Loads OAuth 1.0a secrets from `store` using `self.secret_ref` (if set). Returns `Ok(true)` if loaded.
    pub fn load_secrets(&mut self, store: &dyn SecretStore) -> Result<bool, SecretError> {
        let Some(key) = self.secret_ref.clone() else { return Ok(false) };
        self.load_secrets_from(store, &key)
    }

    /// Loads OAuth 1.0a secrets from `store` under `key`.
    pub fn load_secrets_from(&mut self, store: &dyn SecretStore, key: &str) -> Result<bool, SecretError> {
        let Some(raw) = store.get(key)? else { return Ok(false) };
        let payload: OAuth1Secrets = serde_json::from_str(&raw).map_err(|e| SecretError::Corrupted(e.to_string()))?;
        self.consumer_secret = payload.consumer_secret;
        self.consumer_private_key = payload.consumer_private_key;
        self.auth_secret = payload.auth_secret;
        self.auth_verifier = payload.auth_verifier;
        self.user_secret = payload.user_secret;
        self.secret_ref = Some(key.to_string());
        Ok(true)
    }

    /// Deletes stored secrets from `store` and clears in-memory secret fields.
    pub fn delete_secrets(&mut self, store: &dyn SecretStore) -> Result<(), SecretError> {
        if let Some(key) = self.secret_ref.take() {
            store.delete(&key)?;
        }
        self.consumer_secret.clear();
        self.consumer_private_key.clear();
        self.auth_secret.clear();
        self.auth_verifier.clear();
        self.user_secret.clear();
        Ok(())
    }
}

/// PKCE challenge method (`OAuth2ChallengeMethod`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OAuth2ChallengeMethod {
    Plain,
    Sha256,
}

impl OAuth2ChallengeMethod {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Plain => "plain",
            Self::Sha256 => "S256",
        }
    }
}

/// RFC 7636 PKCE proof key (`OAuth2ProofKey.cs`).
#[derive(Clone, PartialEq, Eq)]
pub struct OAuth2ProofKey {
    pub code_verifier: String,
    pub code_challenge: String,
    pub method: OAuth2ChallengeMethod,
}

impl std::fmt::Debug for OAuth2ProofKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OAuth2ProofKey")
            .field("code_verifier", &"<redacted>")
            .field("code_challenge", &self.code_challenge)
            .field("method", &self.method)
            .finish()
    }
}

impl OAuth2ProofKey {
    /// Generates a new PKCE proof key from 32 CSPRNG bytes.
    pub fn generate(method: OAuth2ChallengeMethod) -> Self {
        let verifier = crypto::base64url_encode(&crypto::random_bytes(32));
        Self::from_verifier(verifier, method)
    }

    /// Builds a PKCE proof key from an explicit `code_verifier` (useful for RFC 7636 test vectors).
    pub fn from_verifier(code_verifier: impl Into<String>, method: OAuth2ChallengeMethod) -> Self {
        let code_verifier = code_verifier.into();
        let code_challenge = match method {
            OAuth2ChallengeMethod::Plain => code_verifier.clone(),
            OAuth2ChallengeMethod::Sha256 => crypto::base64url_encode(&crypto::sha256(code_verifier.as_bytes())),
        };
        Self { code_verifier, code_challenge, method }
    }

    pub fn challenge_method(&self) -> &'static str {
        self.method.as_str()
    }
}

/// Reads a nullable string so a JSON `null` becomes `None` (and is written back as `null`), unlike a missing key,
/// which takes the container default.
fn null_option_string<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    Option::<String>::deserialize(d)
}

/// OAuth 2.0 token (`OAuth2Token.cs`).
///
/// `access_token` and `refresh_token` are skipped during serialization so they stay out of settings JSON
/// (R008 §3.9) while still deserializing from token endpoint responses and legacy `UploadersConfig.json`.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct OAuth2Token {
    #[serde(skip_serializing_if = "hide_secret")]
    pub access_token: String,
    #[serde(skip_serializing_if = "hide_secret")]
    pub refresh_token: String,
    pub expires_in: i64,
    /// ShareX writes `null` for the strings the token endpoint did not return, so `None` is a JSON `null` and
    /// round-trips as one (SC-01). A missing key reads as `Some("")`, as it always has.
    #[serde(deserialize_with = "null_option_string")]
    pub token_type: Option<String>,
    /// See `token_type`.
    #[serde(deserialize_with = "null_option_string")]
    pub scope: Option<String>,
    #[serde(rename = "ExpireDate", default, skip_serializing_if = "Option::is_none")]
    pub expire_date: Option<String>,
}

impl std::fmt::Debug for OAuth2Token {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OAuth2Token")
            .field("access_token", &redact_str(&self.access_token))
            .field("refresh_token", &redact_str(&self.refresh_token))
            .field("expires_in", &self.expires_in)
            .field("token_type", &self.token_type)
            .field("scope", &self.scope)
            .field("expire_date", &self.expire_date)
            .finish()
    }
}

impl Default for OAuth2Token {
    fn default() -> Self {
        Self {
            access_token: String::new(),
            refresh_token: String::new(),
            expires_in: 0,
            token_type: Some(String::new()),
            scope: Some(String::new()),
            expire_date: None,
        }
    }
}

impl OAuth2Token {
    /// Updates `expire_date` to `now + (expires_in - 10)` in UTC ISO 8601 (`OAuth2Token.UpdateExpireDate`).
    pub fn update_expire_date(&mut self) {
        self.update_expire_date_at(crypto::unix_now_secs());
    }

    pub fn update_expire_date_at(&mut self, now_unix: i64) {
        let exp = now_unix.saturating_add(self.expires_in.saturating_sub(10));
        self.expire_date = Some(format_iso8601_utc(exp));
    }

    /// Returns the parsed UTC expiration timestamp in Unix seconds, if valid and non-zero.
    pub fn expire_date_unix(&self) -> Option<i64> {
        let s = self.expire_date.as_deref()?;
        let ts = parse_iso8601_utc(s)?;
        // Treat C#'s DateTime.MinValue ("0001-01-01T00:00:00...") as unset/expired.
        (ts > 0).then_some(ts)
    }

    /// `OAuth2Token.IsExpired`: `true` if `expire_date` is unset/min or in the past.
    pub fn is_expired(&self) -> bool {
        self.is_expired_at(crypto::unix_now_secs())
    }

    pub fn is_expired_at(&self, now_unix: i64) -> bool {
        match self.expire_date_unix() {
            Some(exp) => now_unix > exp,
            None => true,
        }
    }
}

/// OAuth 2.0 client & token state (`OAuth2Info.cs`).
///
/// `client_secret` and token secrets are skipped on serialization so settings files contain only non-secret
/// metadata and a [`SecretStore`] reference (`secret_ref`).
#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct OAuth2Info {
    #[serde(rename = "Client_ID")]
    pub client_id: String,
    #[serde(rename = "Client_Secret", skip_serializing_if = "hide_secret")]
    pub client_secret: String,
    #[serde(rename = "Token", default, skip_serializing_if = "Option::is_none")]
    pub token: Option<OAuth2Token>,
    /// Ephemeral PKCE verifier/challenge used during an interactive authorization flow (never persisted).
    #[serde(skip)]
    pub proof: Option<OAuth2ProofKey>,
    /// The `Proof` object C# ShareX keeps in the file for the life of the account (it creates it once when it builds
    /// the OneDrive client and clears it only on Disconnect), carried through unchanged (SC-01). It
    /// holds the PKCE verifier, so it is a secret: written only to the legacy file, kept in the secret store, and
    /// never shown by `Debug`.
    #[serde(rename = "Proof", deserialize_with = "keep_null_proof", skip_serializing_if = "skip_proof")]
    pub legacy_proof: Option<LegacyProof>,
    /// Reference key in [`SecretStore`] holding this account's secrets (R008 §3.9).
    #[serde(rename = "SecretRef", default, skip_serializing_if = "Option::is_none")]
    pub secret_ref: Option<String>,
}

impl std::fmt::Debug for OAuth2Info {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OAuth2Info")
            .field("client_id", &self.client_id)
            .field("client_secret", &redact_str(&self.client_secret))
            .field("token", &self.token)
            .field("proof", &self.proof)
            .field("legacy_proof", &self.legacy_proof)
            .field("secret_ref", &self.secret_ref)
            .finish()
    }
}

/// A JSON `null` is kept as `Some(null)`, so C#'s `"Proof": null` survives; a missing key stays `None`.
fn keep_null_proof<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<LegacyProof>, D::Error> {
    serde_json::Value::deserialize(d).map(|v| Some(LegacyProof(v)))
}

fn skip_proof(p: &Option<LegacyProof>) -> bool {
    p.is_none() || hide_secret(p)
}

/// An opaque legacy `OAuth2Info.Proof` value; `Debug` never prints it.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct LegacyProof(pub serde_json::Value);

impl std::fmt::Debug for LegacyProof {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("LegacyProof(<redacted>)")
    }
}

#[derive(Serialize, Deserialize, Default)]
struct OAuth2Secrets {
    client_secret: String,
    access_token: String,
    refresh_token: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    legacy_proof: Option<serde_json::Value>,
}

impl OAuth2Info {
    pub fn new(client_id: impl Into<String>, client_secret: impl Into<String>) -> Self {
        Self {
            client_id: client_id.into(),
            client_secret: client_secret.into(),
            token: None,
            proof: None,
            legacy_proof: None,
            secret_ref: None,
        }
    }

    /// `OAuth2Info.CheckOAuth`: `true` when client ID and access token are present.
    /// (Public PKCE clients may have an empty `client_secret`; confidential clients check it when required.)
    pub fn is_authorized(&self) -> bool {
        !self.client_id.is_empty()
            && self.token.as_ref().is_some_and(|t| !t.access_token.is_empty())
    }

    /// Strict legacy `OAuth2Info.CheckOAuth` requiring `client_id`, `client_secret`, and `token.access_token`.
    pub fn check_oauth(&self) -> bool {
        !self.client_secret.is_empty() && self.is_authorized()
    }

    /// The token's refresh token, when there is a non-empty one to refresh with.
    pub(crate) fn refresh_token_value(&self) -> Option<String> {
        self.token.as_ref().map(|t| t.refresh_token.as_str()).filter(|rt| !rt.is_empty()).map(str::to_string)
    }

    pub fn bearer_header(&self) -> Option<(String, String)> {
        let token = self.token.as_ref().filter(|t| !t.access_token.is_empty())?;
        Some(("Authorization".into(), format!("Bearer {}", token.access_token)))
    }

    pub fn has_inline_secrets(&self) -> bool {
        !self.client_secret.is_empty()
            || self.legacy_proof.as_ref().is_some_and(|p| !p.0.is_null())
            || self.token.as_ref().is_some_and(|t| !t.access_token.is_empty() || !t.refresh_token.is_empty())
    }

    /// Returns a copy with all secret fields cleared.
    pub fn redacted_for_settings(&self) -> Self {
        let mut copy = self.clone();
        copy.client_secret.clear();
        copy.proof = None;
        copy.legacy_proof = None;
        if let Some(t) = &mut copy.token {
            t.access_token.clear();
            t.refresh_token.clear();
        }
        copy
    }

    /// Persists `client_secret`, `access_token`, and `refresh_token` to `store` under `key` and sets `secret_ref`.
    pub fn save_secrets(&mut self, store: &dyn SecretStore, key: &str) -> Result<(), SecretError> {
        let (access_token, refresh_token) = match &self.token {
            Some(t) => (t.access_token.clone(), t.refresh_token.clone()),
            None => (String::new(), String::new()),
        };
        let payload = OAuth2Secrets {
            client_secret: self.client_secret.clone(),
            access_token,
            refresh_token,
            legacy_proof: self.legacy_proof.as_ref().filter(|p| !p.0.is_null()).map(|p| p.0.clone()),
        };
        let json = serde_json::to_string(&payload).map_err(|e| SecretError::Backend(e.to_string()))?;
        store.set(key, &json)?;
        self.secret_ref = Some(key.to_string());
        Ok(())
    }

    /// Loads secrets from `store` using `self.secret_ref` (if set). Returns `Ok(true)` if loaded.
    pub fn load_secrets(&mut self, store: &dyn SecretStore) -> Result<bool, SecretError> {
        let Some(key) = self.secret_ref.clone() else { return Ok(false) };
        self.load_secrets_from(store, &key)
    }

    /// Loads secrets from `store` under `key`.
    pub fn load_secrets_from(&mut self, store: &dyn SecretStore, key: &str) -> Result<bool, SecretError> {
        let Some(raw) = store.get(key)? else { return Ok(false) };
        let payload: OAuth2Secrets = serde_json::from_str(&raw).map_err(|e| SecretError::Corrupted(e.to_string()))?;
        self.client_secret = payload.client_secret;
        // A Proof read from the file wins (C# may have rewritten it); the store fills it in only when the file has none.
        if self.legacy_proof.is_none() {
            self.legacy_proof = payload.legacy_proof.map(LegacyProof);
        }
        if !payload.access_token.is_empty() || !payload.refresh_token.is_empty() {
            let token = self.token.get_or_insert_with(OAuth2Token::default);
            token.access_token = payload.access_token;
            token.refresh_token = payload.refresh_token;
        }
        self.secret_ref = Some(key.to_string());
        Ok(true)
    }

    /// Moves any inline secrets (e.g. imported from a legacy C# `UploadersConfig.json`) into `store`.
    pub fn migrate_inline_secrets(&mut self, store: &dyn SecretStore, key: &str) -> Result<bool, SecretError> {
        if !self.has_inline_secrets() {
            return Ok(false);
        }
        self.save_secrets(store, key)?;
        Ok(true)
    }

    /// Deletes stored secrets from `store` and clears in-memory secrets.
    pub fn delete_secrets(&mut self, store: &dyn SecretStore) -> Result<(), SecretError> {
        if let Some(key) = self.secret_ref.take() {
            store.delete(&key)?;
        }
        self.client_secret.clear();
        self.legacy_proof = None;
        if let Some(t) = &mut self.token {
            t.access_token.clear();
            t.refresh_token.clear();
        }
        Ok(())
    }
}

/// OpenID Connect / Google user info (`OAuthUserInfo.cs`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct OAuthUserInfo {
    pub sub: String,
    pub name: String,
    pub given_name: String,
    pub picture: String,
    pub locale: String,
}

fn format_iso8601_utc(unix_secs: i64) -> String {
    let (y, m, d, h, mi, s, _) = crypto::utc_parts(unix_secs);
    format!("{y:04}-{m:02}-{d:02}T{h:02}:{mi:02}:{s:02}Z")
}

/// Parses ISO 8601 timestamps (`YYYY-MM-DDTHH:MM:SS[.fff][Z|±HH:MM|±HHMM|±HH]`) into Unix seconds. An offset is
/// honoured, as Json.NET reads a `DateTime` written with one; a time without one is taken as UTC, and so is one whose
/// ending is not an offset.
pub(crate) fn parse_iso8601_utc(s: &str) -> Option<i64> {
    let s = s.trim();
    let utc = parse_iso8601_fields(s)?;
    let rest = s.get(19..).unwrap_or_default();
    let rest = rest.strip_prefix('.').map_or(rest, |r| r.trim_start_matches(|c: char| c.is_ascii_digit()));
    Some(utc - iso8601_offset_secs(rest).unwrap_or(0))
}

/// The offset ending a timestamp, in seconds east of UTC: `Z`, `±HH:MM`, `±HHMM` or `±HH`.
fn iso8601_offset_secs(rest: &str) -> Option<i64> {
    if rest.eq_ignore_ascii_case("z") {
        return Some(0);
    }
    let sign = match rest.as_bytes().first()? {
        b'+' => 1,
        b'-' => -1,
        _ => return None,
    };
    let body = &rest[1..];
    if !body.is_ascii() {
        return None;
    }
    let (hours, minutes) = match (body.len(), body.as_bytes().get(2)) {
        (2, _) => (body, "00"),
        (4, _) => (&body[..2], &body[2..]),
        (5, Some(b':')) => (&body[..2], &body[3..]),
        _ => return None,
    };
    let number = |t: &str| t.bytes().all(|b| b.is_ascii_digit()).then(|| t.parse::<i64>().ok()).flatten();
    let (hours, minutes) = (number(hours)?, number(minutes)?);
    (hours <= 23 && minutes <= 59).then_some(sign * (hours * 3600 + minutes * 60))
}

/// The date and time fields of a timestamp (its first 19 characters) as Unix seconds, ignoring what follows.
fn parse_iso8601_fields(s: &str) -> Option<i64> {
    let s = s.trim();
    // The fields are ASCII, so slicing them never cuts a character.
    if s.len() < 19 || !s.as_bytes()[..19].is_ascii() {
        return None;
    }
    let b = s.as_bytes();
    if b[4] != b'-' || b[7] != b'-' || (b[10] != b'T' && b[10] != b' ') || b[13] != b':' || b[16] != b':' {
        return None;
    }
    let year: i64 = s[0..4].parse().ok()?;
    let month: u32 = s[5..7].parse().ok()?;
    let day: u32 = s[8..10].parse().ok()?;
    let hour: u32 = s[11..13].parse().ok()?;
    let minute: u32 = s[14..16].parse().ok()?;
    let second: u32 = s[17..19].parse().ok()?;
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) || hour > 23 || minute > 59 || second > 59 {
        return None;
    }
    let y = year - if month <= 2 { 1 } else { 0 };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = (y - era * 400) as u64;
    let mp = if month > 2 { month - 3 } else { month + 9 } as u64;
    let doy = (153 * mp + 2) / 5 + day as u64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe as i64 - 719_468;
    Some(days * 86_400 + hour as i64 * 3600 + minute as i64 * 60 + second as i64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn oauth_debug_redacts_all_secrets() {
        let oauth1 = OAuthInfo {
            consumer_key: "ck-visible".into(),
            consumer_secret: "CS-SECRET-1".into(),
            consumer_private_key: "PRIV-KEY-1".into(),
            auth_token: "at-visible".into(),
            auth_secret: "AS-SECRET-1".into(),
            auth_verifier: "AV-SECRET-1".into(),
            user_token: "ut-visible".into(),
            user_secret: "US-SECRET-1".into(),
            ..OAuthInfo::default()
        };
        let dbg1 = format!("{oauth1:?}");
        assert!(dbg1.contains("ck-visible") && dbg1.contains("ut-visible"));
        for s in ["CS-SECRET-1", "PRIV-KEY-1", "AS-SECRET-1", "AV-SECRET-1", "US-SECRET-1"] {
            assert!(!dbg1.contains(s), "leaked {s} in {dbg1}");
        }

        let oauth2 = OAuth2Info {
            client_id: "cid-visible".into(),
            client_secret: "CLIENT-SECRET-2".into(),
            token: Some(OAuth2Token {
                access_token: "ACCESS-TOKEN-2".into(),
                refresh_token: "REFRESH-TOKEN-2".into(),
                expires_in: 3600,
                ..OAuth2Token::default()
            }),
            proof: Some(OAuth2ProofKey::from_verifier("PKCE-VERIFIER-2", OAuth2ChallengeMethod::Sha256)),
            legacy_proof: Some(LegacyProof(serde_json::json!({"code_verifier": "LEGACY-VERIFIER-2"}))),
            secret_ref: Some("oauth2:GoogleDrive:i1".into()),
        };
        let dbg2 = format!("{oauth2:?}");
        assert!(dbg2.contains("cid-visible") && dbg2.contains("oauth2:GoogleDrive:i1"));
        for s in ["CLIENT-SECRET-2", "ACCESS-TOKEN-2", "REFRESH-TOKEN-2", "PKCE-VERIFIER-2", "LEGACY-VERIFIER-2"] {
            assert!(!dbg2.contains(s), "leaked {s} in {dbg2}");
        }
    }

    #[test]
    fn an_expire_date_with_an_offset_is_read_at_that_offset() {
        // 2026-12-10T12:00:00Z.
        let utc = 1_796_904_000;
        assert_eq!(parse_iso8601_utc("2026-12-10T12:00:00Z"), Some(utc));
        assert_eq!(parse_iso8601_utc("2026-12-10T12:00:00.1234567Z"), Some(utc));
        assert_eq!(parse_iso8601_utc("2026-12-10T12:00:00"), Some(utc));
        assert_eq!(parse_iso8601_utc("2026-12-10T13:00:00+01:00"), Some(utc));
        assert_eq!(parse_iso8601_utc("2026-12-10T13:30:00.5+0130"), Some(utc));
        assert_eq!(parse_iso8601_utc("2026-12-10T07:00:00.1234567-05:00"), Some(utc));
        assert_eq!(parse_iso8601_utc("2026-12-10T14:00:00+02"), Some(utc));
        // An ending that is not an offset is ignored, as before.
        assert_eq!(parse_iso8601_utc("2026-12-10T12:00:00+1:00"), Some(utc));
        assert_eq!(parse_iso8601_utc("2026-12-10T12:00:00 UTC"), Some(utc));
        assert_eq!(parse_iso8601_utc("2026-12-10T12:00:00+é1"), Some(utc));
        assert_eq!(parse_iso8601_utc("2026-12-10T12:00:0é"), None, "no panic inside a character");

        // A token C# saved in another zone's local time expires at the right moment.
        let token = OAuth2Token { expire_date: Some("2026-12-10T13:00:00+01:00".into()), ..OAuth2Token::default() };
        assert_eq!(token.expire_date_unix(), Some(utc));
        assert!(!token.is_expired_at(utc));
        assert!(token.is_expired_at(utc + 1));
        // `DateTime.MinValue` with an offset is still unset.
        let min = OAuth2Token { expire_date: Some("0001-01-01T00:00:00+01:00".into()), ..OAuth2Token::default() };
        assert_eq!(min.expire_date_unix(), None);
    }
}
