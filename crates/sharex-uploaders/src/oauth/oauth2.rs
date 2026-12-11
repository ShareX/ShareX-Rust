//! OAuth 2.0 authorization code, PKCE, token refresh, and user-info helpers
//! (`ShareX.UploadersLib/OAuth/GoogleOAuth2.cs`, RFC 6749, RFC 7636).

use crate::http::{self, Body, Job, Method, ResponseInfo};
use crate::oauth::{OAuth2ChallengeMethod, OAuth2Info, OAuth2ProofKey, OAuth2Token, OAuthUserInfo};
use crate::url;
use sharex_l10n::{tr, uploaders as s};

pub const GOOGLE_AUTHORIZATION_ENDPOINT: &str = "https://accounts.google.com/o/oauth2/v2/auth";
pub const GOOGLE_TOKEN_ENDPOINT: &str = "https://oauth2.googleapis.com/token";
pub const GOOGLE_USER_INFO_ENDPOINT: &str = "https://www.googleapis.com/oauth2/v3/userinfo";

/// Provider endpoints and options for an OAuth 2.0 client.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OAuth2ClientConfig {
    pub authorization_endpoint: String,
    pub token_endpoint: String,
    pub user_info_endpoint: Option<String>,
    pub scope: String,
    /// When set, generates and sends RFC 7636 PKCE (`code_challenge`, `code_challenge_method`, `code_verifier`).
    pub pkce: Option<OAuth2ChallengeMethod>,
    /// Extra query parameters appended to the authorization URL (e.g. `access_type=offline`, `prompt=consent`).
    pub extra_auth_params: Vec<(String, String)>,
    /// Extra form parameters appended to token exchange / refresh requests.
    pub extra_token_params: Vec<(String, String)>,
}

/// Standard Google OAuth 2.0 configuration (`GoogleOAuth2.cs`), used by Google Drive, YouTube, and GCS.
pub fn google_oauth2_config(scope: impl Into<String>) -> OAuth2ClientConfig {
    OAuth2ClientConfig {
        authorization_endpoint: GOOGLE_AUTHORIZATION_ENDPOINT.into(),
        token_endpoint: GOOGLE_TOKEN_ENDPOINT.into(),
        user_info_endpoint: Some(GOOGLE_USER_INFO_ENDPOINT.into()),
        scope: scope.into(),
        pkce: Some(OAuth2ChallengeMethod::Sha256),
        extra_auth_params: Vec::new(),
        extra_token_params: Vec::new(),
    }
}

/// Google's API host, which Google Drive, YouTube and GCS call by default.
const GOOGLE_API_BASE: &str = "https://www.googleapis.com";

/// [`google_oauth2_config`] with the token and user-info endpoints under `api_base` when it is not Google's own API
/// host, so tests can point a Google uploader at a local server.
pub(crate) fn google_oauth2_config_at(scope: &str, api_base: &str) -> OAuth2ClientConfig {
    let mut cfg = google_oauth2_config(scope);
    if api_base != GOOGLE_API_BASE {
        cfg.token_endpoint = format!("{}/token", api_base.trim_end_matches('/'));
        cfg.user_info_endpoint = Some(format!("{}/oauth2/v3/userinfo", api_base.trim_end_matches('/')));
    }
    cfg
}

/// Builds the browser authorization URL (`response_type=code`), populating `info.proof` if PKCE is configured.
pub fn build_authorization_url(
    info: &mut OAuth2Info,
    config: &OAuth2ClientConfig,
    redirect_uri: Option<&str>,
    state: Option<&str>,
) -> String {
    if let Some(method) = config.pkce
        && info.proof.is_none()
    {
        info.proof = Some(OAuth2ProofKey::generate(method));
    }

    let mut args = vec![
        ("response_type".to_string(), "code".to_string()),
        ("client_id".to_string(), info.client_id.clone()),
    ];
    if let Some(uri) = redirect_uri.filter(|u| !u.is_empty()) {
        args.push(("redirect_uri".to_string(), uri.to_string()));
    }
    if let Some(st) = state.filter(|s| !s.is_empty()) {
        args.push(("state".to_string(), st.to_string()));
    }
    if !config.scope.is_empty() {
        args.push(("scope".to_string(), config.scope.clone()));
    }
    if let Some(proof) = &info.proof {
        args.push(("code_challenge".to_string(), proof.code_challenge.clone()));
        args.push(("code_challenge_method".to_string(), proof.challenge_method().to_string()));
    }
    for (k, v) in &config.extra_auth_params {
        args.push((k.clone(), v.clone()));
    }
    url::with_query(&config.authorization_endpoint, &args)
}

/// Parses an OAuth 2.0 JSON token response, rejecting empty or `$DPAPIEncrypted$`-prefixed tokens.
pub(crate) fn parse_token_response(text: &str) -> Option<OAuth2Token> {
    let token = serde_json::from_str::<OAuth2Token>(text).ok()?;
    if token.access_token.is_empty()
        || crate::legacy_secrets::is_protected(&token.access_token)
        || crate::legacy_secrets::is_protected(&token.refresh_token)
    {
        return None;
    }
    Some(token)
}

/// Reads the token from a successful token-endpoint response and dates its expiry when it has one.
pub(crate) fn token_from_response(resp: &ResponseInfo) -> Option<OAuth2Token> {
    if !resp.is_success() {
        return None;
    }
    let mut token = parse_token_response(&resp.text)?;
    if token.expires_in > 0 {
        token.update_expire_date();
    }
    Some(token)
}

/// Exchanges an authorization `code` for an [`OAuth2Token`] (`grant_type=authorization_code`).
pub fn exchange_code(
    job: &Job,
    errors: &mut Vec<String>,
    info: &mut OAuth2Info,
    config: &OAuth2ClientConfig,
    code: &str,
    redirect_uri: Option<&str>,
) -> bool {
    let mut args = vec![
        ("code".to_string(), code.to_string()),
        ("client_id".to_string(), info.client_id.clone()),
        ("grant_type".to_string(), "authorization_code".to_string()),
    ];
    if !info.client_secret.is_empty() {
        args.push(("client_secret".to_string(), info.client_secret.clone()));
    }
    if let Some(uri) = redirect_uri.filter(|u| !u.is_empty()) {
        args.push(("redirect_uri".to_string(), uri.to_string()));
    }
    if let Some(proof) = &info.proof {
        args.push(("code_verifier".to_string(), proof.code_verifier.clone()));
    }
    for (k, v) in &config.extra_token_params {
        args.push((k.clone(), v.clone()));
    }

    let headers = vec![("Accept".to_string(), "application/json".to_string())];
    let Some(resp) = http::request(
        job,
        errors,
        Method::Post,
        &config.token_endpoint,
        &headers,
        Body::form(&args),
    ) else {
        return false;
    };
    let Some(token) = token_from_response(&resp) else {
        return false;
    };
    info.token = Some(token);
    info.proof = None;
    true
}

/// Refreshes an expired access token using `refresh_token`, preserving the existing `refresh_token` if the
/// server omits a replacement (`GoogleOAuth2.RefreshAccessTokenAsync`).
pub fn refresh_token(
    job: &Job,
    errors: &mut Vec<String>,
    info: &mut OAuth2Info,
    config: &OAuth2ClientConfig,
) -> bool {
    let Some(existing_refresh) = info.refresh_token_value() else {
        return false;
    };
    if info.client_id.is_empty() {
        return false;
    }

    let mut args = vec![
        ("refresh_token".to_string(), existing_refresh.clone()),
        ("client_id".to_string(), info.client_id.clone()),
        ("grant_type".to_string(), "refresh_token".to_string()),
    ];
    if !info.client_secret.is_empty() {
        args.push(("client_secret".to_string(), info.client_secret.clone()));
    }
    for (k, v) in &config.extra_token_params {
        args.push((k.clone(), v.clone()));
    }

    let headers = vec![("Accept".to_string(), "application/json".to_string())];
    let Some(resp) = http::request(
        job,
        errors,
        Method::Post,
        &config.token_endpoint,
        &headers,
        Body::form(&args),
    ) else {
        return false;
    };
    let Some(mut token) = token_from_response(&resp) else {
        return false;
    };
    if token.refresh_token.is_empty() {
        token.refresh_token = existing_refresh;
    }
    info.token = Some(token);
    true
}

/// Verifies `info` is authorized and refreshes the token if expired (`CheckAuthorizationAsync`).
/// Adds localized login or refresh errors to `errors` on failure.
pub fn ensure_authorized(
    job: &Job,
    errors: &mut Vec<String>,
    info: &mut OAuth2Info,
    config: &OAuth2ClientConfig,
    service_name: Option<&str>,
) -> bool {
    if !info.is_authorized() {
        let msg = match service_name {
            Some(name) if !name.is_empty() => tr(s::UploaderErrors_Service_login_is_required).replace("{0}", name),
            _ => tr(s::UploaderErrors_Login_is_required).to_string(),
        };
        errors.push(msg);
        return false;
    }
    if info.token.as_ref().is_some_and(OAuth2Token::is_expired)
        && !refresh_token(job, errors, info, config)
    {
        errors.push(tr(s::UploaderErrors_Refresh_access_token_failed).to_string());
        return false;
    }
    true
}

/// The bearer header of `service`'s sign-in, refreshed if it expired, or `None` with a login error in `errors`.
pub(crate) fn authorized_bearer(
    job: &Job,
    errors: &mut Vec<String>,
    auth: Option<&mut OAuth2Info>,
    config: &OAuth2ClientConfig,
    service: &str,
) -> Option<(String, String)> {
    let Some(info) = auth else {
        errors.push(tr(s::UploaderErrors_Service_login_is_required).replace("{0}", service));
        return None;
    };
    if !ensure_authorized(job, errors, info, config, Some(service)) {
        return None;
    }
    info.bearer_header()
}

/// Fetches OpenID Connect / Google user profile info using the current bearer token (`GoogleOAuth2.GetUserInfoAsync`).
pub fn fetch_user_info(
    job: &Job,
    errors: &mut Vec<String>,
    info: &OAuth2Info,
    user_info_endpoint: &str,
) -> Option<OAuthUserInfo> {
    let auth_header = info.bearer_header()?;
    let resp = http::request(job, errors, Method::Get, user_info_endpoint, &[auth_header], Body::None)?;
    resp.json_if_success()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_token_response_rejects_dpapi_prefixed_tokens() {
        assert!(parse_token_response(r#"{"access_token":"$DPAPIEncrypted$AQAA","refresh_token":"rt"}"#).is_none());
        assert!(parse_token_response(r#"{"access_token":"at","refresh_token":"$DPAPIEncrypted$AQAA"}"#).is_none());
        let ok = parse_token_response(r#"{"access_token":"at","refresh_token":"rt"}"#).unwrap();
        assert_eq!(ok.access_token, "at");
        assert_eq!(ok.refresh_token, "rt");
    }
}
