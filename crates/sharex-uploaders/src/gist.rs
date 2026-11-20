//! GitHub Gist OAuth 2.0 text uploader (`ShareX.UploadersLib/TextUploaders/GitHubGist.cs`).

use crate::config::UploadersConfig;
use crate::http::{self, Body, Job, Method, Multipart};
use crate::oauth::{OAuth2Info, OAuth2Token};
use crate::result::UploadResult;
use crate::url;
use serde::{Deserialize, Serialize};
use sharex_l10n::{tr, uploaders as s};
use std::collections::BTreeMap;

pub const DEFAULT_API_URL: &str = "https://api.github.com";
pub const AUTHORIZE_URL: &str = "https://github.com/login/oauth/authorize";
pub const ACCESS_TOKEN_URL: &str = "https://github.com/login/oauth/access_token";
pub const SHAREX_CALLBACK_URL: &str = "https://getsharex.com/callback/";

#[derive(Serialize)]
struct GistUpload<'a> {
    description: &'a str,
    public: bool,
    files: BTreeMap<&'a str, GistUploadFile<'a>>,
}

#[derive(Serialize)]
struct GistUploadFile<'a> {
    content: &'a str,
}

#[derive(Deserialize)]
struct GistResponse {
    html_url: Option<String>,
    files: Option<BTreeMap<String, GistResponseFile>>,
}

#[derive(Deserialize)]
struct GistResponseFile {
    raw_url: Option<String>,
}

/// Builds GitHub's OAuth 2.0 authorization URL for the `gist` scope (`GitHubGist.GetAuthorizationURLAsync`).
pub fn authorization_url(client_id: &str) -> String {
    authorization_url_with(client_id, AUTHORIZE_URL, SHAREX_CALLBACK_URL)
}

pub fn authorization_url_with(client_id: &str, authorize_url: &str, redirect_uri: &str) -> String {
    url::with_query(
        authorize_url,
        &[
            ("client_id".into(), client_id.into()),
            ("redirect_uri".into(), redirect_uri.into()),
            ("scope".into(), "gist".into()),
        ],
    )
}

/// Exchanges a GitHub OAuth authorization `code` for an access token (`GitHubGist.GetAccessTokenAsync`).
pub fn exchange_code(job: &Job, errors: &mut Vec<String>, info: &mut OAuth2Info, code: &str) -> bool {
    exchange_code_at(job, errors, info, code, ACCESS_TOKEN_URL)
}

pub fn exchange_code_at(job: &Job, errors: &mut Vec<String>, info: &mut OAuth2Info, code: &str, token_url: &str) -> bool {
    let form = Multipart::new(vec![
        ("client_id".into(), info.client_id.clone()),
        ("client_secret".into(), info.client_secret.clone()),
        ("code".into(), code.into()),
    ]);
    let headers = vec![("Accept".to_string(), "application/json".to_string())];
    let Some(resp) = http::request(job, errors, Method::Post, token_url, &headers, Body::Multipart(form)) else {
        return false;
    };
    if !resp.is_success() {
        return false;
    }
    let Ok(token) = serde_json::from_str::<OAuth2Token>(&resp.text) else {
        return false;
    };
    if token.access_token.is_empty() {
        return false;
    }
    info.token = Some(token);
    true
}

/// Uploads `text` as `file_name` to GitHub Gist (`GitHubGist.UploadTextCoreAsync`).
pub fn upload(job: &Job, config: &UploadersConfig, text: &str, file_name: &str) -> UploadResult {
    upload_with_auth(job, config, config.gist_oauth2_info.as_ref(), text, file_name, None)
}

/// Uploads to GitHub Gist with an explicit [`OAuth2Info`] and optional API base URL override.
pub fn upload_with_auth(
    job: &Job,
    config: &UploadersConfig,
    auth: Option<&OAuth2Info>,
    text: &str,
    file_name: &str,
    api_override: Option<&str>,
) -> UploadResult {
    let mut result = UploadResult::default();
    let Some(access_token) = auth.and_then(|a| a.token.as_ref()).map(|t| t.access_token.as_str()).filter(|t| !t.is_empty()) else {
        result.errors.push(tr(s::UploaderErrors_Service_login_is_required).replace("{0}", "GitHub Gist"));
        return result;
    };
    if text.is_empty() || file_name.is_empty() {
        return result;
    }

    let base = api_override
        .filter(|u| !u.is_empty())
        .or_else(|| (!config.gist_custom_url.is_empty()).then_some(config.gist_custom_url.as_str()))
        .unwrap_or(DEFAULT_API_URL);
    let endpoint = url::combine(base, "gists");

    let mut files = BTreeMap::new();
    files.insert(file_name, GistUploadFile { content: text });
    let payload = GistUpload { description: "", public: config.gist_publish_public, files };
    let body = serde_json::to_vec(&payload).unwrap_or_default();
    let headers = vec![
        ("Authorization".to_string(), format!("token {access_token}")),
        ("Accept".to_string(), "application/json".to_string()),
    ];

    let Some(resp) = http::request(
        job,
        &mut result.errors,
        Method::Post,
        &endpoint,
        &headers,
        Body::Bytes(body, Some("application/json".into())),
    ) else {
        return result;
    };
    result.response = resp.text.clone();
    result.is_success = resp.is_success();
    if !resp.is_success() {
        return result;
    }

    if let Ok(parsed) = serde_json::from_str::<GistResponse>(&resp.text) {
        if config.gist_raw_url {
            if let Some(files_map) = parsed.files {
                let raw = files_map
                    .get(file_name)
                    .and_then(|f| f.raw_url.as_deref())
                    .or_else(|| files_map.values().next().and_then(|f| f.raw_url.as_deref()));
                if let Some(raw_url) = raw {
                    result.url = raw_url.to_string();
                }
            }
        } else if let Some(html_url) = parsed.html_url {
            result.url = html_url;
        }
    }
    result
}
