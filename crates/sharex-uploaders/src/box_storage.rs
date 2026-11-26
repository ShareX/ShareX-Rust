//! Box API v2.0 OAuth 2.0 file uploader (`ShareX.UploadersLib/FileUploaders/Box.cs`).

use crate::config::{BoxFileEntry, BoxShareAccessLevel, UploadersConfig};
use crate::http::{self, Body, Job, Method, Multipart};
use crate::oauth::{OAuth2Info, OAuth2Token};
use crate::result::UploadResult;
use crate::url;
use serde::{Deserialize, Serialize};
use sharex_l10n::{tr, uploaders as s};
use std::sync::Arc;

pub const AUTHORIZE_URL: &str = "https://www.box.com/api/oauth2/authorize";
pub const TOKEN_URL: &str = "https://www.box.com/api/oauth2/token";
pub const API_BASE: &str = "https://api.box.com";
pub const UPLOAD_BASE: &str = "https://upload.box.com";

fn de_null_default<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Default + serde::Deserialize<'de>,
{
    Ok(Option::<T>::deserialize(deserializer)?.unwrap_or_default())
}

/// `BoxFileInfo` (`Box.cs`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct BoxFileInfo {
    #[serde(deserialize_with = "de_null_default")]
    pub entries: Vec<BoxFileEntry>,
}

/// Builds Box's OAuth 2.0 authorization URL (`Box.GetAuthorizationURLAsync`).
pub fn authorization_url(client_id: &str) -> String {
    authorization_url_with(client_id, AUTHORIZE_URL)
}

pub fn authorization_url_with(client_id: &str, authorize_url: &str) -> String {
    url::with_query(
        authorize_url,
        &[("response_type".into(), "code".into()), ("client_id".into(), client_id.into())],
    )
}

/// Exchanges a Box authorization `code` for an access token via multipart form data (`Box.GetAccessTokenAsync`).
pub fn exchange_code(job: &Job, errors: &mut Vec<String>, info: &mut OAuth2Info, code: &str) -> bool {
    exchange_code_at(job, errors, info, code, TOKEN_URL)
}

/// Exchanges a Box authorization `code` against a configurable token endpoint, for tests.
pub fn exchange_code_at(
    job: &Job,
    errors: &mut Vec<String>,
    info: &mut OAuth2Info,
    code: &str,
    token_url: &str,
) -> bool {
    let form = Multipart::new(vec![
        ("grant_type".into(), "authorization_code".into()),
        ("code".into(), code.into()),
        ("client_id".into(), info.client_id.clone()),
        ("client_secret".into(), info.client_secret.clone()),
    ]);
    let Some(resp) = http::request(job, errors, Method::Post, token_url, &[], Body::Multipart(form)) else {
        return false;
    };
    if !resp.is_success() {
        return false;
    }
    let Ok(mut token) = serde_json::from_str::<OAuth2Token>(&resp.text) else {
        return false;
    };
    if token.access_token.is_empty() {
        return false;
    }
    if token.expires_in > 0 {
        token.update_expire_date();
    }
    info.token = Some(token);
    true
}

/// Refreshes an expired Box access token via multipart form data (`Box.RefreshAccessTokenAsync`).
pub fn refresh_token(job: &Job, errors: &mut Vec<String>, info: &mut OAuth2Info) -> bool {
    refresh_token_at(job, errors, info, TOKEN_ENDPOINT_OR_DEFAULT)
}

const TOKEN_ENDPOINT_OR_DEFAULT: &str = TOKEN_URL;

/// Refreshes an expired Box access token against a configurable token endpoint, for tests.
pub fn refresh_token_at(
    job: &Job,
    errors: &mut Vec<String>,
    info: &mut OAuth2Info,
    token_url: &str,
) -> bool {
    let existing_refresh = match info.token.as_ref().map(|t| t.refresh_token.as_str()) {
        Some(rt) if !rt.is_empty() => rt.to_string(),
        _ => return false,
    };
    if info.client_id.is_empty() || info.client_secret.is_empty() {
        return false;
    }
    let form = Multipart::new(vec![
        ("grant_type".into(), "refresh_token".into()),
        ("refresh_token".into(), existing_refresh.clone()),
        ("client_id".into(), info.client_id.clone()),
        ("client_secret".into(), info.client_secret.clone()),
    ]);
    let Some(resp) = http::request(job, errors, Method::Post, token_url, &[], Body::Multipart(form)) else {
        return false;
    };
    if !resp.is_success() {
        return false;
    }
    let Ok(mut token) = serde_json::from_str::<OAuth2Token>(&resp.text) else {
        return false;
    };
    if token.access_token.is_empty() {
        return false;
    }
    if token.expires_in > 0 {
        token.update_expire_date();
    }
    if token.refresh_token.is_empty() {
        token.refresh_token = existing_refresh;
    }
    info.token = Some(token);
    true
}

fn check_auth(
    job: &Job,
    errors: &mut Vec<String>,
    auth: Option<&mut OAuth2Info>,
    token_url: &str,
) -> Option<(String, String)> {
    let Some(info) = auth else {
        errors.push(tr(s::UploaderErrors_Service_login_is_required).replace("{0}", "Box"));
        return None;
    };
    if !info.is_authorized() {
        errors.push(tr(s::UploaderErrors_Service_login_is_required).replace("{0}", "Box"));
        return None;
    }
    if info.token.as_ref().is_some_and(OAuth2Token::is_expired) && !refresh_token_at(job, errors, info, token_url) {
        errors.push(tr(s::UploaderErrors_Refresh_access_token_failed).into());
        return None;
    }
    info.bearer_header()
}

fn without_progress(job: &Job) -> Job {
    Job { progress: None, cancel: job.cancel.clone(), proxy: job.proxy.clone(), known_hosts: None }
}

/// Lists items inside a Box folder (`Box.GetFilesAsync`).
pub fn get_files(
    job: &Job,
    errors: &mut Vec<String>,
    auth: &mut OAuth2Info,
    folder_id: &str,
) -> Option<BoxFileInfo> {
    get_files_at(job, errors, auth, folder_id, API_BASE, TOKEN_URL)
}

/// Lists items inside a Box folder against configurable API and token URLs, for tests.
pub fn get_files_at(
    job: &Job,
    errors: &mut Vec<String>,
    auth: &mut OAuth2Info,
    folder_id: &str,
    api_base: &str,
    token_url: &str,
) -> Option<BoxFileInfo> {
    let bearer = check_auth(job, errors, Some(auth), token_url)?;
    let id = if folder_id.is_empty() { "0" } else { folder_id };
    let endpoint = format!("{}/2.0/folders/{}/items", api_base.trim_end_matches('/'), url::url_encode(id, false));
    let resp = http::request(job, errors, Method::Get, &endpoint, &[bearer], Body::None)?;
    if !resp.is_success() {
        return None;
    }
    serde_json::from_str(&resp.text).ok()
}

/// Creates a shared link on a Box file (`Box.CreateSharedLinkAsync`).
pub fn create_shared_link(
    job: &Job,
    errors: &mut Vec<String>,
    auth: &OAuth2Info,
    file_id: &str,
    access_level: BoxShareAccessLevel,
) -> Option<String> {
    create_shared_link_at(job, errors, auth, file_id, access_level, API_BASE)
}

/// Creates a shared link against a configurable API base URL, for tests.
pub fn create_shared_link_at(
    job: &Job,
    errors: &mut Vec<String>,
    auth: &OAuth2Info,
    file_id: &str,
    access_level: BoxShareAccessLevel,
    api_base: &str,
) -> Option<String> {
    let bearer = auth.bearer_header()?;
    let endpoint = format!("{}/2.0/files/{}", api_base.trim_end_matches('/'), url::url_encode(file_id, false));
    let access = access_level.name().to_ascii_lowercase();
    let body = serde_json::json!({
        "shared_link": {
            "access": access,
        }
    })
    .to_string()
    .into_bytes();
    let resp = http::request(
        job,
        errors,
        Method::Put,
        &endpoint,
        &[bearer],
        Body::Bytes(body, Some("application/json".into())),
    )?;
    if !resp.is_success() {
        return None;
    }
    let entry: BoxFileEntry = serde_json::from_str(&resp.text).ok()?;
    entry.shared_link.and_then(|s| s.url).filter(|u| !u.is_empty())
}

/// Uploads `data` as `file_name` to Box (`Box.UploadCoreAsync`).
pub fn upload(job: &Job, config: &UploadersConfig, data: Arc<[u8]>, file_name: &str) -> UploadResult {
    let mut auth = config.box_oauth2_info.clone();
    upload_with_auth(job, config, auth.as_mut(), data, file_name)
}

/// Uploads to Box with an explicit mutable [`OAuth2Info`] so refreshed tokens can be persisted.
pub fn upload_with_auth(
    job: &Job,
    config: &UploadersConfig,
    auth: Option<&mut OAuth2Info>,
    data: Arc<[u8]>,
    file_name: &str,
) -> UploadResult {
    upload_at(job, config, auth, data, file_name, UPLOAD_BASE, API_BASE, TOKEN_URL)
}

/// Uploads to Box against configurable upload, API, and token URLs, for tests.
#[allow(clippy::too_many_arguments)]
pub fn upload_at(
    job: &Job,
    config: &UploadersConfig,
    mut auth: Option<&mut OAuth2Info>,
    data: Arc<[u8]>,
    file_name: &str,
    upload_base: &str,
    api_base: &str,
    token_url: &str,
) -> UploadResult {
    let mut result = UploadResult::default();
    let Some(bearer) = check_auth(job, &mut result.errors, auth.as_deref_mut(), token_url) else {
        return result;
    };

    let folder_id = if config.box_selected_folder.id.is_empty() {
        "0"
    } else {
        config.box_selected_folder.id.as_str()
    };
    let form = Multipart::new(vec![("parent_id".into(), folder_id.to_string())]).file("filename", file_name, data);
    let upload_url = format!("{}/api/2.0/files/content", upload_base.trim_end_matches('/'));
    let Some(resp) = http::request(job, &mut result.errors, Method::Post, &upload_url, &[bearer], Body::Multipart(form)) else {
        return result;
    };

    result.response = resp.text.clone();
    let ok = resp.is_success();
    result.response_info = Some(resp);
    if !ok {
        return result;
    }

    let Ok(file_info) = serde_json::from_str::<BoxFileInfo>(&result.response) else {
        return result;
    };
    let Some(file_entry) = file_info.entries.into_iter().next() else {
        return result;
    };
    result.is_success = true;

    if config.box_share {
        if let Some(oauth) = auth.as_deref() {
            let meta_job = without_progress(job);
            if let Some(url) = create_shared_link_at(
                &meta_job,
                &mut result.errors,
                oauth,
                &file_entry.id,
                config.box_share_access_level,
                api_base,
            ) {
                result.url = url;
            }
        }
    } else {
        let parent_id = file_entry
            .parent
            .as_deref()
            .map(|p| p.id.as_str())
            .filter(|id| !id.is_empty())
            .unwrap_or(folder_id);
        result.url = format!("https://app.box.com/files/0/f/{parent_id}/1/f_{}", file_entry.id);
    }

    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read as _, Write as _};
    use std::net::TcpListener;
    use std::sync::Mutex;
    use std::thread;

    fn serve_sequence(responses: Vec<(&'static str, &'static str)>) -> (String, Arc<Mutex<Vec<String>>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let recorded = Arc::new(Mutex::new(Vec::new()));
        let rec = recorded.clone();
        thread::spawn(move || {
            for (status, body) in responses {
                let (mut stream, _) = listener.accept().unwrap();
                let mut buf = Vec::new();
                let mut tmp = [0u8; 4096];
                let mut content_length = None;
                let mut header_end = None;
                loop {
                    let n = stream.read(&mut tmp).unwrap();
                    if n == 0 {
                        break;
                    }
                    buf.extend_from_slice(&tmp[..n]);
                    if header_end.is_none()
                        && let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n")
                    {
                        header_end = Some(pos + 4);
                        let head = String::from_utf8_lossy(&buf[..pos]);
                        for line in head.lines() {
                            if let Some((k, v)) = line.split_once(':')
                                && k.eq_ignore_ascii_case("content-length")
                            {
                                content_length = v.trim().parse::<usize>().ok();
                            }
                        }
                    }
                    if let Some(end) = header_end
                        && buf.len() >= end + content_length.unwrap_or(0)
                    {
                        break;
                    }
                }
                rec.lock().unwrap().push(String::from_utf8_lossy(&buf).into_owned());
                let reply = format!(
                    "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = stream.write_all(reply.as_bytes());
            }
        });
        (format!("http://{addr}"), recorded)
    }

    #[test]
    fn box_oauth_get_files_upload_share_and_fallback_url() {
        assert_eq!(
            authorization_url("box-cid"),
            "https://www.box.com/api/oauth2/authorize?response_type=code&client_id=box-cid"
        );

        let (base, recorded) = serve_sequence(vec![
            // 1. Exchange code
            ("200 OK", r#"{"access_token":"box-tok-1","refresh_token":"box-ref-1","expires_in":3600,"token_type":"bearer"}"#),
            // 2. Get files
            ("200 OK", r#"{"entries":[{"type":"folder","id":"99","name":"Shots"}]}"#),
            // 3. Upload 1 with share=true -> upload + create_shared_link
            ("200 OK", r#"{"entries":[{"type":"file","id":"file-1","name":"shot.png","parent":{"type":"folder","id":"99","name":"Shots"}}]}"#),
            ("200 OK", r#"{"type":"file","id":"file-1","shared_link":{"url":"https://app.box.com/s/shared1"}}"#),
            // 4. Expired token refresh + upload 2 with share=false (fallback URL)
            ("200 OK", r#"{"access_token":"box-tok-2","refresh_token":"box-ref-2","expires_in":3600,"token_type":"bearer"}"#),
            ("200 OK", r#"{"entries":[{"type":"file","id":"file-2","name":"raw.bin","parent":{"type":"folder","id":"0","name":"All Files"}}]}"#),
        ]);

        let token_url = format!("{base}/token");
        let mut auth = OAuth2Info::new("box-cid", "box-sec");
        let mut errors = Vec::new();
        assert!(exchange_code_at(&Job::default(), &mut errors, &mut auth, "box-code", &token_url));
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(auth.token.as_ref().unwrap().access_token, "box-tok-1");

        let items = get_files_at(&Job::default(), &mut errors, &mut auth, "99", &base, &token_url).unwrap();
        assert_eq!(items.entries.len(), 1);
        assert_eq!(items.entries[0].id, "99");

        let cfg = UploadersConfig {
            box_selected_folder: BoxFileEntry {
                id: "99".into(),
                name: "Shots".into(),
                ..Default::default()
            },
            box_share: true,
            box_share_access_level: BoxShareAccessLevel::Collaborators,
            ..Default::default()
        };
        let res1 = upload_at(&Job::default(), &cfg, Some(&mut auth), Arc::from(b"PNGDATA".to_vec()), "shot.png", &base, &base, &token_url);
        assert!(res1.is_success && res1.errors.is_empty(), "{:?}", res1.errors);
        assert_eq!(res1.url, "https://app.box.com/s/shared1");

        // Expire token and disable sharing to verify refresh + app.box.com fallback URL.
        auth.token.as_mut().unwrap().expire_date = Some("2020-01-01T00:00:00Z".into());
        let cfg2 = UploadersConfig {
            box_selected_folder: BoxFileEntry {
                id: String::new(),
                ..Default::default()
            },
            box_share: false,
            ..Default::default()
        };
        let res2 = upload_at(&Job::default(), &cfg2, Some(&mut auth), Arc::from(b"RAW".to_vec()), "raw.bin", &base, &base, &token_url);
        assert!(res2.is_success && res2.errors.is_empty(), "{:?}", res2.errors);
        assert_eq!(res2.url, "https://app.box.com/files/0/f/0/1/f_file-2");
        assert_eq!(auth.token.as_ref().unwrap().access_token, "box-tok-2");

        let reqs = recorded.lock().unwrap();
        assert!(reqs[0].contains("multipart/form-data") && reqs[0].contains("grant_type") && reqs[0].contains("authorization_code"), "{}", reqs[0]);
        assert!(reqs[1].starts_with("GET /2.0/folders/99/items HTTP/1.1"), "{}", reqs[1]);
        assert!(reqs[2].starts_with("POST /api/2.0/files/content HTTP/1.1"), "{}", reqs[2]);
        assert!(reqs[2].contains("name=\"parent_id\"\r\n\r\n99\r\n"), "{}", reqs[2]);
        assert!(reqs[2].contains("name=\"filename\"; filename=\"shot.png\""), "{}", reqs[2]);
        assert!(reqs[3].starts_with("PUT /2.0/files/file-1 HTTP/1.1"), "{}", reqs[3]);
        assert!(reqs[3].contains(r#"{"shared_link":{"access":"collaborators"}}"#), "{}", reqs[3]);
        assert!(reqs[4].contains("grant_type") && reqs[4].contains("refresh_token") && reqs[4].contains("box-ref-1"), "{}", reqs[4]);
        assert!(reqs[5].contains("name=\"parent_id\"\r\n\r\n0\r\n"), "{}", reqs[5]);
    }

    #[test]
    fn box_config_roundtrip() {
        let cfg = UploadersConfig {
            box_selected_folder: BoxFileEntry {
                entry_type: "folder".into(),
                id: "12345".into(),
                sequence_id: Some("1".into()),
                etag: Some("0".into()),
                name: "ShareX".into(),
                shared_link: None,
                parent: None,
            },
            box_share: false,
            box_share_access_level: BoxShareAccessLevel::Company,
            ..Default::default()
        };
        let json = serde_json::to_value(&cfg).unwrap();
        assert_eq!(json["BoxSelectedFolder"]["type"], "folder");
        assert_eq!(json["BoxSelectedFolder"]["id"], "12345");
        assert_eq!(json["BoxShare"], false);
        assert_eq!(json["BoxShareAccessLevel"], "Company");
        let parsed: UploadersConfig = serde_json::from_value(json).unwrap();
        assert_eq!(parsed.box_selected_folder, cfg.box_selected_folder);
        assert!(!parsed.box_share);
        assert_eq!(parsed.box_share_access_level, BoxShareAccessLevel::Company);
    }
}
