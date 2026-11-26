//! YouTube Data API v3 OAuth 2.0 video uploader (`ShareX.UploadersLib/FileUploaders/YouTube.cs`).

use crate::config::{UploadersConfig, YouTubeVideoPrivacy};
use crate::http::{self, Body, Job, Method};
use crate::oauth::oauth2::{self, GOOGLE_TOKEN_ENDPOINT, OAuth2ClientConfig};
use crate::oauth::{OAuth2Info, google_oauth2_config};
use crate::result::UploadResult;
use serde::{Deserialize, Serialize};
use sharex_l10n::{tr, uploaders as s};
use std::path::Path;
use std::sync::Arc;

pub const API_BASE: &str = "https://www.googleapis.com";
pub const SCOPE: &str = "https://www.googleapis.com/auth/youtube.upload https://www.googleapis.com/auth/userinfo.profile";

/// Returns the standard Google OAuth 2.0 client configuration for YouTube.
pub fn oauth2_config() -> OAuth2ClientConfig {
    google_oauth2_config(SCOPE)
}

fn oauth2_config_for(api_base: &str) -> OAuth2ClientConfig {
    let mut cfg = oauth2_config();
    if api_base != API_BASE {
        cfg.token_endpoint = format!("{}/token", api_base.trim_end_matches('/'));
        cfg.user_info_endpoint = Some(format!("{}/oauth2/v3/userinfo", api_base.trim_end_matches('/')));
    } else {
        cfg.token_endpoint = GOOGLE_TOKEN_ENDPOINT.into();
    }
    cfg
}

fn de_null_default<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Default + serde::Deserialize<'de>,
{
    Ok(Option::<T>::deserialize(deserializer)?.unwrap_or_default())
}

fn serialize_privacy_lowercase<S>(privacy: &YouTubeVideoPrivacy, serializer: S) -> Result<S::Ok, S::Error>
where
    S: serde::Serializer,
{
    serializer.serialize_str(&privacy.name().to_ascii_lowercase())
}

/// `YouTubeVideoUpload` (`YouTube.cs`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct YouTubeVideoUpload {
    pub snippet: YouTubeVideoSnippet,
    pub status: YouTubeVideoStatusUpload,
}

/// `YouTubeVideoResponse` (`YouTube.cs`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct YouTubeVideoResponse {
    #[serde(deserialize_with = "de_null_default")]
    pub id: String,
    pub snippet: Option<YouTubeVideoSnippet>,
    pub status: Option<YouTubeVideoStatus>,
}

/// `YouTubeVideoSnippet` (`YouTube.cs`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct YouTubeVideoSnippet {
    #[serde(deserialize_with = "de_null_default")]
    pub title: String,
    #[serde(deserialize_with = "de_null_default")]
    pub description: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tags: Option<Vec<String>>,
}

/// `YouTubeVideoStatus` (`YouTube.cs`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct YouTubeVideoStatus {
    #[serde(rename = "privacyStatus")]
    pub privacy_status: YouTubeVideoPrivacy,
    #[serde(rename = "uploadStatus", deserialize_with = "de_null_default")]
    pub upload_status: String,
    #[serde(rename = "failureReason", deserialize_with = "de_null_default")]
    pub failure_reason: String,
    #[serde(rename = "rejectionReason", deserialize_with = "de_null_default")]
    pub rejection_reason: String,
}

impl YouTubeVideoStatus {
    pub const UPLOAD_FAILED: &'static str = "failed";
    pub const UPLOAD_REJECTED: &'static str = "rejected";
}

/// `YouTubeVideoStatusUpload` (`YouTube.cs`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct YouTubeVideoStatusUpload {
    #[serde(rename = "privacyStatus", serialize_with = "serialize_privacy_lowercase")]
    pub privacy_status: YouTubeVideoPrivacy,
}

fn check_auth(
    job: &Job,
    errors: &mut Vec<String>,
    auth: Option<&mut OAuth2Info>,
    oauth_cfg: &OAuth2ClientConfig,
) -> Option<(String, String)> {
    let Some(info) = auth else {
        errors.push(tr(s::UploaderErrors_Service_login_is_required).replace("{0}", "YouTube"));
        return None;
    };
    if !oauth2::ensure_authorized(job, errors, info, oauth_cfg, Some("YouTube")) {
        return None;
    }
    info.bearer_header()
}

/// Builds the JSON metadata payload for a YouTube multipart/related upload.
pub fn build_metadata(file_name: &str, privacy: YouTubeVideoPrivacy) -> String {
    let title = Path::new(file_name)
        .file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_else(|| file_name.to_string());
    let payload = YouTubeVideoUpload {
        snippet: YouTubeVideoSnippet {
            title,
            description: String::new(),
            tags: None,
        },
        status: YouTubeVideoStatusUpload {
            privacy_status: privacy,
        },
    };
    serde_json::to_string(&payload).unwrap_or_default()
}

/// Uploads `data` as `file_name` to YouTube (`YouTube.UploadCoreAsync`).
pub fn upload(job: &Job, config: &UploadersConfig, data: Arc<[u8]>, file_name: &str) -> UploadResult {
    let mut auth = config.youtube_oauth2_info.clone();
    upload_with_auth(job, config, auth.as_mut(), data, file_name)
}

/// Uploads to YouTube with an explicit mutable [`OAuth2Info`] so refreshed tokens can be persisted.
pub fn upload_with_auth(
    job: &Job,
    config: &UploadersConfig,
    auth: Option<&mut OAuth2Info>,
    data: Arc<[u8]>,
    file_name: &str,
) -> UploadResult {
    upload_at(job, config, auth, data, file_name, API_BASE)
}

/// Uploads to YouTube against a configurable API base URL, for tests.
pub fn upload_at(
    job: &Job,
    config: &UploadersConfig,
    auth: Option<&mut OAuth2Info>,
    data: Arc<[u8]>,
    file_name: &str,
    api_base: &str,
) -> UploadResult {
    let oauth_cfg = oauth2_config_for(api_base);
    upload_with_oauth_at(job, config, auth, &oauth_cfg, data, file_name, api_base)
}

/// Uploads to YouTube with explicit [`OAuth2ClientConfig`] and API base URL, for tests.
pub fn upload_with_oauth_at(
    job: &Job,
    config: &UploadersConfig,
    auth: Option<&mut OAuth2Info>,
    oauth_cfg: &OAuth2ClientConfig,
    data: Arc<[u8]>,
    file_name: &str,
    api_base: &str,
) -> UploadResult {
    let mut result = UploadResult::default();
    let Some(bearer) = check_auth(job, &mut result.errors, auth, oauth_cfg) else {
        return result;
    };

    let metadata = build_metadata(file_name, config.youtube_privacy_type);
    let upload_url = format!(
        "{}/upload/youtube/v3/videos?part=id,snippet,status",
        api_base.trim_end_matches('/')
    );
    let body = Body::multipart_related(metadata, file_name, data);
    let Some(resp) = http::request(job, &mut result.errors, Method::Post, &upload_url, &[bearer], body) else {
        return result;
    };

    result.set_response(&resp);
    let ok = resp.is_success();
    result.response_info = Some(resp);
    if !ok {
        return result;
    }

    let Ok(video) = serde_json::from_str::<YouTubeVideoResponse>(&result.response) else {
        return result;
    };
    if video.id.is_empty() {
        return result;
    }
    result.is_success = true;
    result.url = if config.youtube_use_shortened_link {
        format!("https://youtu.be/{}", video.id)
    } else {
        format!("https://www.youtube.com/watch?v={}", video.id)
    };

    if let Some(status) = video.status {
        match status.upload_status.as_str() {
            YouTubeVideoStatus::UPLOAD_FAILED => {
                result.errors.push(tr(s::YouTube_Upload_failed).replace("{0}", &status.failure_reason));
            }
            YouTubeVideoStatus::UPLOAD_REJECTED => {
                result.errors.push(tr(s::YouTube_Upload_rejected).replace("{0}", &status.rejection_reason));
            }
            _ => {}
        }
    }

    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::oauth::{OAuth2Token, OAuthUserInfo};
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

    fn valid_oauth(access_token: &str, refresh_token: &str, expire_date: &str) -> OAuth2Info {
        OAuth2Info {
            client_id: "yt-cid".into(),
            client_secret: "yt-sec".into(),
            token: Some(OAuth2Token {
                access_token: access_token.into(),
                refresh_token: refresh_token.into(),
                expires_in: 3600,
                token_type: Some("Bearer".into()),
                scope: Some(String::new()),
                expire_date: Some(expire_date.into()),
            }),
            proof: None,
            legacy_proof: None,
            secret_ref: None,
        }
    }

    #[test]
    fn youtube_upload_short_and_standard_links_plus_status_errors() {
        let cfg_oauth = oauth2_config();
        assert_eq!(cfg_oauth.scope, SCOPE);

        let (base, recorded) = serve_sequence(vec![
            // 1. Standard watch URL (includes lowercase privacyStatus + null description for deserialization coverage)
            ("200 OK", r#"{"id":"vid-1","snippet":{"title":"my.clip","description":null},"status":{"privacyStatus":"unlisted","uploadStatus":"uploaded"}}"#),
            // 2. Expired token refresh + shortened youtu.be URL + failed upload status
            ("200 OK", r#"{"access_token":"yt-tok-2","expires_in":3600,"token_type":"Bearer"}"#),
            ("200 OK", r#"{"id":"vid-2","status":{"uploadStatus":"failed","failureReason":"codec"}}"#),
            // 3. Rejected upload status
            ("200 OK", r#"{"id":"vid-3","status":{"uploadStatus":"rejected","rejectionReason":"duplicate"}}"#),
        ]);

        let mut auth = valid_oauth("yt-tok-1", "yt-ref-1", "2099-01-01T00:00:00Z");
        let cfg1 = UploadersConfig {
            youtube_privacy_type: YouTubeVideoPrivacy::Unlisted,
            youtube_use_shortened_link: false,
            ..Default::default()
        };
        let res1 = upload_at(&Job::default(), &cfg1, Some(&mut auth), Arc::from(b"MP4DATA".to_vec()), "my.clip.mp4", &base);
        assert!(res1.is_success && res1.errors.is_empty(), "{:?}", res1.errors);
        assert_eq!(res1.url, "https://www.youtube.com/watch?v=vid-1");

        // Expired token + shortened link + uploadStatus=failed
        auth.token.as_mut().unwrap().expire_date = Some("2020-01-01T00:00:00Z".into());
        let cfg2 = UploadersConfig {
            youtube_privacy_type: YouTubeVideoPrivacy::Private,
            youtube_use_shortened_link: true,
            ..Default::default()
        };
        let res2 = upload_at(&Job::default(), &cfg2, Some(&mut auth), Arc::from(b"VID2".to_vec()), "demo.webm", &base);
        assert!(res2.is_success);
        assert_eq!(res2.url, "https://youtu.be/vid-2");
        assert_eq!(res2.errors, vec![tr(s::YouTube_Upload_failed).replace("{0}", "codec")]);
        assert_eq!(auth.token.as_ref().unwrap().access_token, "yt-tok-2");

        // uploadStatus=rejected
        let res3 = upload_at(&Job::default(), &cfg2, Some(&mut auth), Arc::from(b"VID3".to_vec()), "dup.mp4", &base);
        assert_eq!(res3.url, "https://youtu.be/vid-3");
        assert_eq!(res3.errors, vec![tr(s::YouTube_Upload_rejected).replace("{0}", "duplicate")]);

        let reqs = recorded.lock().unwrap();
        assert!(reqs[0].starts_with("POST /upload/youtube/v3/videos?part=id,snippet,status HTTP/1.1"), "{}", reqs[0]);
        assert!(reqs[0].contains("multipart/related; boundary="), "{}", reqs[0]);
        assert!(reqs[0].contains(r#""title":"my.clip""#) && reqs[0].contains(r#""description":"""#), "{}", reqs[0]);
        assert!(reqs[0].contains(r#""privacyStatus":"unlisted""#), "{}", reqs[0]);
        assert!(reqs[1].starts_with("POST /token HTTP/1.1"), "{}", reqs[1]);
        assert!(reqs[2].contains(r#""title":"demo""#) && reqs[2].contains(r#""privacyStatus":"private""#), "{}", reqs[2]);
    }

    #[test]
    fn youtube_config_roundtrip() {
        let cfg = UploadersConfig {
            youtube_user_info: Some(OAuthUserInfo {
                sub: "123".into(),
                name: "Tester".into(),
                ..Default::default()
            }),
            youtube_privacy_type: YouTubeVideoPrivacy::Private,
            youtube_use_shortened_link: true,
            youtube_show_dialog: true,
            ..Default::default()
        };
        let json = serde_json::to_value(&cfg).unwrap();
        assert_eq!(json["YouTubeUserInfo"]["name"], "Tester");
        assert_eq!(json["YouTubePrivacyType"], "Private");
        assert_eq!(json["YouTubeUseShortenedLink"], true);
        assert_eq!(json["YouTubeShowDialog"], true);
        let parsed: UploadersConfig = serde_json::from_value(json).unwrap();
        assert_eq!(parsed.youtube_user_info, cfg.youtube_user_info);
        assert_eq!(parsed.youtube_privacy_type, YouTubeVideoPrivacy::Private);
        assert!(parsed.youtube_use_shortened_link);
        assert!(parsed.youtube_show_dialog);
    }
}
