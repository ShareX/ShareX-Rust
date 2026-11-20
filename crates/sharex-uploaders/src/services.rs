//! The built-in uploaders this port has: Imgur, Pomf, Uguu, Hastebin, the shared folder, the URL shorteners
//! without accounts or with a self-hosted server, and custom uploaders.

use crate::config::{ImgurThumbnailType, LocalhostAccount, PushbulletSettings, UploadersConfig};
use crate::custom::{CustomUploaderDestinationType, Input, Interaction};
use crate::http::{self, Body, Job, Method, Multipart};
use crate::result::UploadResult;
use crate::url;
use base64::Engine as _;
use serde_json::Value;
use sharex_l10n::{tr, uploaders as s};
use std::path::Path;
use std::sync::Arc;

/// Imgur's client ID (`APIKeys.ImgurClientID`); like ShareX's source, the port has none built in.
const IMGUR_CLIENT_ID: &str = "";

fn json(text: &str) -> Option<Value> {
    serde_json::from_str(text).ok()
}

fn str_at<'a>(v: &'a Value, key: &str) -> Option<&'a str> {
    v.get(key).and_then(Value::as_str).filter(|s| !s.is_empty())
}

/// Sends a file as `multipart/form-data` (`SendRequestFile`).
fn send_file(job: &Job, result: &mut UploadResult, url: &str, headers: &[(String, String)], form_name: &str, file_name: &str, data: Arc<[u8]>, args: Vec<(String, String)>) -> bool {
    let body = Body::Multipart(Multipart::new(args).file(form_name, file_name, data));
    match http::request(job, &mut result.errors, Method::Post, url, headers, body) {
        Some(r) => {
            result.response = r.text.clone();
            result.is_success = r.is_success();
            result.response_info = Some(r);
            result.is_success
        }
        None => false,
    }
}

pub fn imgur(job: &Job, config: &UploadersConfig, data: Arc<[u8]>, file_name: &str) -> UploadResult {
    let mut result = UploadResult::default();
    if config.imgur_account_type.name() == "User" {
        // Signing in to Imgur needs OAuth, which the port does not have yet.
        result.errors.push(tr(s::Uploader_Authorization_information_missing).into());
        return result;
    }
    let headers = vec![("Authorization".to_string(), format!("Client-ID {IMGUR_CLIENT_ID}"))];
    let form = if sharex_core::files::is_video_file(Path::new(file_name)) { "video" } else { "image" };
    send_file(job, &mut result, "https://api.imgur.com/3/upload", &headers, form, file_name, data, Vec::new());
    let Some(response) = json(&result.response) else { return result };
    let success = response.get("success").and_then(Value::as_bool).unwrap_or(false);
    let image = response.get("data");
    match image.filter(|_| success) {
        Some(image) if str_at(image, "link").is_some() => {
            let id = str_at(image, "id").unwrap_or_default();
            result.url = if config.imgur_direct_link {
                match str_at(image, "gifv").filter(|_| config.imgur_use_gifv) {
                    Some(gifv) => gifv.to_string(),
                    // WebM uploads give a link ending with a dot.
                    None => str_at(image, "link").unwrap_or_default().trim_end_matches('.').to_string(),
                }
            } else {
                format!("https://imgur.com/{id}")
            };
            let thumb = match config.imgur_thumbnail_type {
                ImgurThumbnailType::Small_Square => "s",
                ImgurThumbnailType::Big_Square => "b",
                ImgurThumbnailType::Small_Thumbnail => "t",
                ImgurThumbnailType::Medium_Thumbnail => "m",
                ImgurThumbnailType::Large_Thumbnail => "l",
                ImgurThumbnailType::Huge_Thumbnail => "h",
            };
            result.thumbnail_url = format!("https://i.imgur.com/{id}{thumb}.jpg");
            result.deletion_url = format!("https://imgur.com/delete/{}", str_at(image, "deletehash").unwrap_or_default());
        }
        _ => {
            let status = response.get("status").map(|v| v.to_string()).unwrap_or_default();
            let error = image.and_then(|d| d.get("error")).map(|e| match e {
                Value::String(s) => s.clone(),
                other => other.get("message").and_then(Value::as_str).map(str::to_string).unwrap_or_else(|| other.to_string()),
            });
            if let Some(error) = error {
                result.errors.insert(0, tr(s::Imgur_Upload_failed).replace("{0}", &status).replace("{1}", &error));
            }
        }
    }
    result
}

/// A Pomf-compatible host (`Pomf`).
pub fn pomf(job: &Job, config: &UploadersConfig, data: Arc<[u8]>, file_name: &str) -> UploadResult {
    let mut result = UploadResult::default();
    let Some(upload_url) = config.pomf_uploader.upload_url.clone().filter(|u| !u.is_empty()) else {
        result.errors.push("Pomf: the upload URL is not configured.".into());
        return result;
    };
    if send_file(job, &mut result, &upload_url, &[], "files[]", file_name, data, Vec::new()) {
        if let Some(response) = json(&result.response) {
            let success = response.get("success").and_then(Value::as_bool).unwrap_or(false);
            if let Some(url) = response.get("files").and_then(|f| f.get(0)).and_then(|f| str_at(f, "url")).filter(|_| success) {
                let result_url = config.pomf_uploader.result_url.clone().unwrap_or_default();
                result.url = if !url::has_prefix(url) && !result_url.is_empty() { url::combine(&url::fix_prefix(&result_url), url) } else { url.to_string() };
            }
        }
    }
    result
}

pub fn uguu(job: &Job, data: Arc<[u8]>, file_name: &str) -> UploadResult {
    let mut result = UploadResult::default();
    if send_file(job, &mut result, "https://uguu.se/upload.php?output=text", &[], "files[]", file_name, data, Vec::new()) {
        result.url = result.response.trim().to_string();
    }
    result
}

pub fn hastebin(job: &Job, config: &UploadersConfig, text: &str, file_name: &str) -> UploadResult {
    let mut result = UploadResult::default();
    if text.is_empty() {
        return result;
    }
    let domain = if config.hastebin_custom_domain.is_empty() { "https://hastebin.com".to_string() } else { config.hastebin_custom_domain.clone() };
    let response = http::request(job, &mut result.errors, Method::Post, &url::combine(&domain, "documents"), &[], Body::Bytes(text.as_bytes().to_vec(), None));
    let Some(response) = response.filter(|r| r.is_success()) else { return result };
    result.response = response.text.clone();
    result.is_success = true;
    if let Some(key) = json(&response.text).as_ref().and_then(|v| str_at(v, "key").map(str::to_string)) {
        let mut url = url::combine(&domain, &key);
        let mut syntax = config.hastebin_syntax_highlighting.clone();
        if config.hastebin_use_file_extension {
            let ext = sharex_history::stats::file_name_extension(file_name);
            if !ext.is_empty() && !ext.eq_ignore_ascii_case("txt") {
                syntax = ext.to_lowercase();
            }
        }
        if !syntax.is_empty() {
            url.push('.');
            url.push_str(&syntax);
        }
        result.url = url;
    }
    result
}

/// Expands `%ProgramFiles%`-style variables and `~` (`FileHelpers.ExpandFolderVariables`).
fn expand_folder(path: &str) -> String {
    sharex_core::paths::expand_folder_variables(path)
}

impl LocalhostAccount {
    fn root(&self) -> &str {
        self.localhost_root.as_deref().unwrap_or("")
    }

    fn sub_folder(&self) -> String {
        sharex_core::name_parser::NameParser::parse_with(sharex_core::name_parser::NameParserType::Url, &self.sub_folder_path.as_deref().unwrap_or("").replace("%host", &expand_folder(self.root())))
    }

    fn remote_protocol(&self) -> &'static str {
        match self.other.get("RemoteProtocol").and_then(Value::as_str).unwrap_or("http") {
            "https" => "https://",
            "file" => "file://",
            "ftp" => "ftp://",
            _ => "http://",
        }
    }

    /// `GetLocalhostPath`.
    pub fn local_path(&self, file_name: &str) -> Option<std::path::PathBuf> {
        (!self.root().is_empty()).then(|| Path::new(&expand_folder(self.root())).join(self.sub_folder()).join(file_name))
    }

    /// `GetUriPath`.
    pub fn uri(&self, file_name: &str) -> String {
        if self.root().is_empty() {
            return String::new();
        }
        let name = if self.http_home_path_no_extension { Path::new(file_name).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default() } else { file_name.to_string() };
        let name = url::url_encode(&name, false);
        let sub = url::url_encode(&self.sub_folder(), true);
        let mut home = self.http_home_path.clone().unwrap_or_default();
        let mut auto_add = self.http_home_path_auto_add_sub_folder_path;
        if let Some(h) = home.strip_prefix('@') {
            home = h.to_string();
            auto_add = false;
        }
        let home = ["http://", "https://", "ftp://", "ftps://", "file://", "//"].iter().find_map(|p| home.strip_prefix(p).map(str::to_string)).unwrap_or(home);
        let home = sharex_core::name_parser::NameParser::parse_with(sharex_core::name_parser::NameParserType::Url, &home.replace("%host", &expand_folder(self.root())));
        let (mut path, protocol) = if home.is_empty() {
            let local = url::url_encode(&expand_folder(self.root()).replace('\\', "/"), true);
            (local, "file://")
        } else {
            (url::url_encode(&home, true), self.remote_protocol())
        };
        if self.port != 80 && self.port != 0 {
            path = format!("{path}:{}", self.port);
        }
        if auto_add {
            path = url::combine(&path, &sub);
        }
        path = url::combine(&path, &name);
        if !path.starts_with(protocol) {
            path = format!("{protocol}{path}");
        }
        path
    }
}

/// Copies the file to a shared folder (`SharedFolderUploader`).
pub fn shared_folder(job: &Job, account: Option<&LocalhostAccount>, data: &[u8], file_name: &str) -> UploadResult {
    let mut result = UploadResult::default();
    let Some(account) = account else {
        result.errors.push("Shared folder: no account is selected.".into());
        return result;
    };
    let Some(path) = account.local_path(file_name) else {
        result.errors.push("Shared folder: the localhost root is not configured.".into());
        return result;
    };
    if job.is_cancelled() {
        return result;
    }
    let written = path.parent().map(std::fs::create_dir_all).transpose().and_then(|_| std::fs::write(&path, data));
    match written {
        Ok(()) => {
            result.url = account.uri(&path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default());
            result.is_success = true;
            result.response = path.to_string_lossy().into_owned();
        }
        Err(e) => result.errors.push(format!("{}: {e}", path.display())),
    }
    result
}

/// The URL shorteners (`UrlShortenerType`).
pub fn shorten(job: &Job, config: &UploadersConfig, kind: &str, long_url: &str, interaction: &Arc<dyn Interaction>) -> UploadResult {
    let mut result = UploadResult { url: long_url.to_string(), ..Default::default() };
    if long_url.is_empty() {
        return result;
    }
    let get = |result: &mut UploadResult, url: &str, args: Vec<(String, String)>| -> Option<String> {
        let r = http::request(job, &mut result.errors, Method::Get, &url::with_query(url, &args), &[], Body::None)?;
        result.response = r.text.clone();
        r.is_success().then_some(r.text)
    };
    let a = |k: &str, v: &str| (k.to_string(), v.to_string());
    match kind {
        "ISGD" | "VGD" => {
            let api = if kind == "ISGD" { "http://is.gd/create.php" } else { "http://v.gd/create.php" };
            if let Some(text) = get(&mut result, api, vec![a("format", "simple"), a("url", long_url)]) {
                if !text.to_lowercase().starts_with("error:") {
                    result.shortened_url = text.trim().to_string();
                }
            }
        }
        "TINYURL" => {
            if let Some(text) = get(&mut result, "http://tinyurl.com/api-create.php", vec![a("url", long_url)]) {
                result.shortened_url = text.trim().to_string();
            }
        }
        "TURL" => {
            if let Some(text) = get(&mut result, "http://turl.ca/api.php", vec![a("url", long_url)]) {
                if let Some(code) = text.strip_prefix("SUCCESS:") {
                    result.shortened_url = format!("http://turl.ca/{code}");
                } else if let Some(e) = text.strip_prefix("ERROR:") {
                    result.errors.push(e.to_string());
                }
            }
        }
        "VURL" => {
            if let Some(text) = get(&mut result, "http://vurl.com/api.php", vec![a("url", long_url)]) {
                if !text.is_empty() && text != "Invalid URL" {
                    result.shortened_url = text;
                }
            }
        }
        "TwoGP" | "QRnet" => {
            let api = if kind == "TwoGP" { "http://2.gp/api/short" } else { "http://qr.net/api/short" };
            if let Some(text) = get(&mut result, api, vec![a("longurl", long_url)]) {
                if let Some(u) = json(&text).as_ref().and_then(|v| str_at(v, "url").map(str::to_string)) {
                    result.shortened_url = u;
                }
            }
        }
        "YOURLS" => {
            let mut args = Vec::new();
            if !config.yourls_signature.is_empty() {
                args.push(a("signature", &config.yourls_signature));
            } else if !config.yourls_username.is_empty() && !config.yourls_password.is_empty() {
                args.push(a("username", &config.yourls_username));
                args.push(a("password", &config.yourls_password));
            } else {
                result.errors.push(tr(s::Yourls_Credentials_missing).into());
                return result;
            }
            args.extend([a("action", "shorturl"), a("url", long_url), a("format", "simple")]);
            if let Some(r) = http::request(job, &mut result.errors, Method::Post, &config.yourls_api_url, &[], Body::Multipart(Multipart::new(args))) {
                result.response = r.text.clone();
                if r.is_success() {
                    result.shortened_url = r.text;
                }
            }
        }
        "Polr" => {
            let host = url::fix_prefix(&config.polr_api_hostname);
            let mut args = Vec::new();
            if !config.polr_api_key.is_empty() {
                args.push(a(if config.polr_use_api_v1 { "apikey" } else { "key" }, &config.polr_api_key));
            }
            if config.polr_use_api_v1 {
                args.push(a("action", "shorten"));
            }
            args.push(a("url", long_url));
            if config.polr_is_secret && !config.polr_use_api_v1 {
                args.push(a("is_secret", "true"));
            }
            if let Some(text) = get(&mut result, &host, args).filter(|t| !t.is_empty()) {
                result.shortened_url = text;
            }
        }
        "Kutt" => {
            let k = &config.kutt_settings;
            let host = match k.host.as_deref().filter(|h| !h.is_empty()) {
                Some(h) => url::fix_prefix(h),
                None => "https://kutt.it".to_string(),
            };
            let body = serde_json::json!({ "target": long_url, "password": k.password, "customurl": null, "reuse": k.reuse, "domain": k.domain });
            let headers = vec![("X-API-KEY".to_string(), k.api_key.clone().unwrap_or_default())];
            let r = http::request(job, &mut result.errors, Method::Post, &url::combine(&host, "/api/v2/links"), &headers, Body::Bytes(body.to_string().into_bytes(), Some("application/json".into())));
            if let Some(r) = r.filter(|r| r.is_success()) {
                result.response = r.text.clone();
                if let Some(link) = json(&r.text).as_ref().and_then(|v| str_at(v, "link").map(str::to_string)) {
                    result.shortened_url = link;
                }
            }
        }
        "ZeroWidthShortener" => {
            let api = if config.zero_width_shortener_url.is_empty() { "https://api.zws.im".to_string() } else { config.zero_width_shortener_url.clone() };
            let headers: Vec<(String, String)> =
                if config.zero_width_shortener_token.is_empty() { Vec::new() } else { vec![("Authorization".into(), format!("Bearer {}", config.zero_width_shortener_token))] };
            let body = serde_json::json!({ "url": long_url }).to_string();
            if let Some(r) = http::request(job, &mut result.errors, Method::Post, &api, &headers, Body::Bytes(body.into_bytes(), Some("application/json".into()))).filter(|r| r.is_success()) {
                result.response = r.text.clone();
                if let Some(v) = json(&r.text) {
                    result.shortened_url = match str_at(&v, "url").or_else(|| str_at(&v, "URL")) {
                        Some(u) => u.to_string(),
                        None => url::combine("https://zws.im", str_at(&v, "short").or_else(|| str_at(&v, "Short")).unwrap_or_default()),
                    };
                }
            }
        }
        "CustomURLShortener" => return custom(job, config, CustomUploaderDestinationType::URLShortener, config.custom_url_shortener_selected, None, "", long_url, interaction),
        other => result.errors.push(format!("The URL shortener {other} is not available in this version.")),
    }
    result
}

/// Formats the browser URL for a `SimpleURLSharingService` (`ShareX.UploadersLib/SharingServices`).
/// Returns `None` for services that are not browser-redirect sharers (`Email`, `Pushbullet`, `CustomURLSharingService`).
pub fn simple_share_url(kind: &str, target_url: &str) -> Option<String> {
    let encoded = url::url_encode(target_url, false);
    let formatted = match kind {
        "Facebook" => format!("https://www.facebook.com/sharer/sharer.php?u={encoded}"),
        "Reddit" => format!("http://www.reddit.com/submit?url={encoded}"),
        "Pinterest" => format!("http://pinterest.com/pin/create/button/?url={encoded}&media={encoded}"),
        "Tumblr" => format!("https://www.tumblr.com/share?v=3&u={encoded}"),
        "LinkedIn" => format!("https://www.linkedin.com/shareArticle?url={encoded}"),
        "StumbleUpon" => format!("http://www.stumbleupon.com/submit?url={encoded}"),
        "Delicious" => format!("https://delicious.com/save?v=5&url={encoded}"),
        "VK" => format!("http://vk.com/share.php?url={encoded}"),
        "GoogleImageSearch" => format!("https://lens.google.com/uploadbyurl?url={encoded}"),
        "BingVisualSearch" => format!("https://www.bing.com/images/search?view=detailv2&iss=sbi&q=imgurl:{encoded}"),
        _ => return None,
    };
    Some(formatted)
}

/// `Pushbullet.PushLinkAsync(url, "ShareX: URL share")`: pushes a link via Pushbullet's REST API.
pub fn pushbullet_push_link(job: &Job, settings: &PushbulletSettings, api_url: &str, target_url: &str) -> UploadResult {
    let mut result = UploadResult { url: target_url.to_string(), is_url_expected: false, ..Default::default() };
    let device_key = settings.current_device().and_then(|d| d.key.as_deref()).unwrap_or("");
    if settings.user_api_key.is_empty() || device_key.is_empty() {
        result.errors.push(invalid_config(sharex_core::destinations::URL_SHARING_SERVICES.describe("Pushbullet")));
        return result;
    }
    let token = base64::engine::general_purpose::STANDARD.encode(format!("{}:", settings.user_api_key));
    let headers = vec![("Authorization".to_string(), format!("Basic {token}"))];
    let args = vec![
        ("device_iden".to_string(), device_key.to_string()),
        ("type".to_string(), "link".to_string()),
        ("title".to_string(), "ShareX: URL share".to_string()),
        ("url".to_string(), target_url.to_string()),
        ("body".to_string(), target_url.to_string()),
    ];
    if let Some(r) = http::request(job, &mut result.errors, Method::Post, api_url, &headers, Body::Multipart(Multipart::new(args))) {
        result.response = r.text.clone();
        result.is_success = r.is_success();
        result.response_info = Some(r);
    }
    result
}

/// Shares `target_url` with a `URLSharingServices` destination (`ShareX.UploadersLib/SharingServices`).
pub fn share_url(job: &Job, config: &UploadersConfig, kind: &str, target_url: &str, interaction: &Arc<dyn Interaction>) -> UploadResult {
    let mut result = UploadResult { url: target_url.to_string(), is_url_expected: false, ..Default::default() };
    if target_url.is_empty() {
        return result;
    }
    if let Some(share_link) = simple_share_url(kind, target_url) {
        sharex_core::shell::open_url(&share_link);
        result.is_success = true;
        return result;
    }
    match kind {
        "CustomURLSharingService" => {
            custom(job, config, CustomUploaderDestinationType::URLSharingService, config.custom_url_sharing_service_selected, None, "", target_url, interaction)
        }
        "Pushbullet" => pushbullet_push_link(job, &config.pushbullet_settings, "https://api.pushbullet.com/v2/pushes", target_url),
        other => {
            let name = sharex_core::destinations::URL_SHARING_SERVICES.describe(other);
            result.errors.push(format!("{name}: this URL sharing service is not available in this version yet."));
            result
        }
    }
}

/// Uploads with the selected custom uploader of a kind (`CustomImageUploader`, `CustomFileUploader`, ...).
#[allow(clippy::too_many_arguments)]
pub fn custom(
    job: &Job,
    config: &UploadersConfig,
    kind: CustomUploaderDestinationType,
    selected: i32,
    data: Option<Arc<[u8]>>,
    file_name: &str,
    input: &str,
    interaction: &Arc<dyn Interaction>,
) -> UploadResult {
    let mut result = UploadResult::default();
    if kind == CustomUploaderDestinationType::URLSharingService {
        result.is_url_expected = false;
    }
    let Some(item) = config.custom_uploader(selected) else {
        let name = match kind {
            k if k == CustomUploaderDestinationType::ImageUploader => sharex_core::destinations::IMAGE_DESTINATIONS.describe("CustomImageUploader"),
            k if k == CustomUploaderDestinationType::TextUploader => sharex_core::destinations::TEXT_DESTINATIONS.describe("CustomTextUploader"),
            k if k == CustomUploaderDestinationType::URLShortener => sharex_core::destinations::URL_SHORTENERS.describe("CustomURLShortener"),
            k if k == CustomUploaderDestinationType::URLSharingService => sharex_core::destinations::URL_SHARING_SERVICES.describe("CustomURLSharingService"),
            _ => sharex_core::destinations::FILE_DESTINATIONS.describe("CustomFileUploader"),
        };
        result.errors.push(invalid_config(name));
        return result;
    };
    let shortener = kind == CustomUploaderDestinationType::URLShortener || kind == CustomUploaderDestinationType::URLSharingService;
    if shortener {
        result.url = input.to_string();
    }
    let input = Input { file_name, input };
    if let Some(response) = item.send(job, &input, data, interaction, &mut result) {
        item.parse_response(&mut result, &response, &input, kind == CustomUploaderDestinationType::URLShortener, interaction);
    }
    result
}

/// `GetInvalidConfigResult`.
pub fn invalid_config(service: &str) -> String {
    tr(sharex_l10n::main::WorkerTask_GetInvalidConfigResult__0__configuration_is_invalid_or_missing__Please_check__Destination_settings__window_to_configure_it_)
        .replace("{0}", service)
}
