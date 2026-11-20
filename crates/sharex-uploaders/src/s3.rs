//! Amazon S3 (and S3-compatible services) and Lambda file uploaders
//! (`ShareX.UploadersLib/FileUploaders/AmazonS3.cs`, `Lambda.cs`).

use crate::config::{AmazonS3Settings, LambdaSettings, UploadersConfig};
use crate::crypto::{hex_lower, hmac_sha256, sha256_hex, unix_now_secs, utc_parts};
use crate::http::{self, Body, Job, Method, Multipart};
use crate::result::UploadResult;
use crate::services::invalid_config;
use crate::url;
use sharex_core::name_parser::{NameParser, NameParserType};
use sharex_l10n::{tr, uploaders as s};
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;

const DEFAULT_REGION: &str = "us-east-1";
const SIGNATURE_ALGORITHM: &str = "AWS4-HMAC-SHA256";
const UNSIGNED_PAYLOAD: &str = "UNSIGNED-PAYLOAD";
const DEFAULT_PART_SIZE: usize = 100 * 1024 * 1024;
const MINIMUM_PART_SIZE: usize = 5 * 1024 * 1024;
const MAXIMUM_PART_COUNT: usize = 10_000;
const LAMBDA_UPLOAD_ENDPOINT: &str = "https://lbda.net/api/upload";

/// Request host/URI decomposition (`AmazonS3RequestData`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RequestData {
    pub scheme: String,
    pub host: String,
    pub canonical_uri: String,
}

/// An entry returned by S3 `ListObjectsV2` (`AmazonS3ObjectInfo`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct S3ObjectInfo {
    pub key: String,
    pub is_folder: bool,
    pub size: Option<u64>,
    pub last_modified: Option<String>,
}

/// Extracts the scheme prefix (`"http://"` or `"https://"`) if present.
fn endpoint_scheme_and_host(endpoint: &str) -> (&str, &str) {
    let trimmed = endpoint.trim().trim_end_matches('/');
    if let Some(rest) = trimmed.strip_prefix("https://") {
        ("https://", rest)
    } else if let Some(rest) = trimmed.strip_prefix("http://") {
        ("http://", rest)
    } else {
        ("", trimmed)
    }
}

/// Resolves the AWS region from explicit `settings.region` or an `*.amazonaws.com` endpoint (`AmazonS3.GetRegion`).
pub fn resolve_region(settings: &AmazonS3Settings) -> String {
    if let Some(region) = settings.region.as_deref().map(str::trim).filter(|r| !r.is_empty()) {
        return region.to_string();
    }
    let endpoint = settings.endpoint.as_deref().unwrap_or("");
    let (_, without_scheme) = endpoint_scheme_and_host(endpoint);
    let Some(aws_idx) = without_scheme.find(".amazonaws.com") else {
        return DEFAULT_REGION.into();
    };
    let mut service_and_region = without_scheme[..aws_idx].to_string();
    if let Some(rest) = service_and_region.strip_prefix("s3-") {
        service_and_region = format!("s3.{rest}");
    }
    match service_and_region.rfind('.') {
        Some(sep) => service_and_region[sep + 1..].to_string(),
        None => DEFAULT_REGION.into(),
    }
}

/// Builds virtual-hosted or path-style S3 request data (`AmazonS3.CreateRequestData`).
pub fn create_request_data(settings: &AmazonS3Settings, upload_path: &str) -> RequestData {
    let bucket = settings.bucket.as_deref().unwrap_or("");
    let endpoint_raw = settings.endpoint.as_deref().unwrap_or("");
    let is_path_style = settings.use_path_style || bucket.contains('.');
    let (scheme, endpoint) = endpoint_scheme_and_host(endpoint_raw);
    let host = if is_path_style { endpoint.to_string() } else { format!("{bucket}.{endpoint}") };
    let path = if is_path_style { url::combine(bucket, upload_path) } else { upload_path.to_string() };
    let path_with_slash = if path.starts_with('/') { path } else { format!("/{path}") };
    let canonical_uri = url::url_encode(&path_with_slash, true);
    RequestData { scheme: scheme.to_string(), host, canonical_uri }
}

fn request_url(data: &RequestData, canonical_query: &str) -> String {
    let base = url::fix_prefix(&url::combine(&format!("{}{}", data.scheme, data.host), &data.canonical_uri));
    if canonical_query.is_empty() { base } else { format!("{base}?{canonical_query}") }
}

/// Builds the object key for `file_name` (`AmazonS3.GetUploadPath`).
pub fn get_upload_path(settings: &AmazonS3Settings, file_name: &str) -> String {
    let prefix = settings.object_prefix.as_deref().unwrap_or("").trim_matches('/');
    let parsed_prefix = NameParser::parse_with(NameParserType::FilePath, prefix);
    let p = Path::new(file_name);
    let strip_ext = (settings.remove_extension_image && sharex_core::files::is_image_file(p))
        || (settings.remove_extension_text && sharex_core::files::is_text_file(p))
        || (settings.remove_extension_video && sharex_core::files::is_video_file(p));
    let final_name = if strip_ext {
        p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| file_name.to_string())
    } else {
        file_name.to_string()
    };
    url::combine(&parsed_prefix, &final_name)
}

/// Builds the public URL for `upload_path` (`AmazonS3.GenerateURL`).
pub fn generate_url(settings: &AmazonS3Settings, upload_path: &str) -> String {
    let endpoint = settings.endpoint.as_deref().unwrap_or("");
    let bucket = settings.bucket.as_deref().unwrap_or("");
    if endpoint.is_empty() || bucket.is_empty() {
        return String::new();
    }
    let encoded_path = url::url_encode(upload_path, true);
    let base = if settings.use_custom_cname {
        if let Some(domain) = settings.custom_domain.as_deref().filter(|d| !d.is_empty()) {
            url::fix_prefix(domain)
        } else {
            url::fix_prefix(&url::combine(endpoint, bucket))
        }
    } else {
        url::fix_prefix(&url::combine(endpoint, bucket))
    };
    url::combine(&base, &encoded_path)
}

/// Computes AWS Signature Version 4 headers at `utc_secs` (`AmazonS3.CreateSignedRequestHeaders`).
/// Returns headers ready for `http::request` (`Host` and `Content-Type` are signed, then omitted
/// because `http::send` sets them from the URL and `Body`).
#[allow(clippy::too_many_arguments)]
pub fn create_signed_headers(
    method: Method,
    data: &RequestData,
    canonical_query: &str,
    hashed_payload: &str,
    content_type: Option<&str>,
    extra_headers: &[(String, String)],
    access_key: &str,
    secret_key: &str,
    region: &str,
    utc_secs: i64,
) -> Vec<(String, String)> {
    let (y, m, d, h, mi, sec, _) = utc_parts(utc_secs);
    let credential_date = format!("{y:04}{m:02}{d:02}");
    let timestamp = format!("{credential_date}T{h:02}{mi:02}{sec:02}Z");
    let scope = format!("{credential_date}/{region}/s3/aws4_request");
    let credential = format!("{access_key}/{scope}");

    let mut headers: BTreeMap<String, String> = BTreeMap::new();
    for (k, v) in extra_headers {
        headers.insert(k.to_ascii_lowercase(), v.trim().to_string());
    }
    headers.insert("host".into(), data.host.clone());
    if let Some(ct) = content_type.filter(|c| !c.is_empty()) {
        headers.insert("content-type".into(), ct.trim().to_string());
    }
    headers.insert("x-amz-date".into(), timestamp.clone());
    headers.insert("x-amz-content-sha256".into(), hashed_payload.to_string());

    let mut canonical_headers = String::new();
    let mut signed_headers = String::new();
    for (i, (k, v)) in headers.iter().enumerate() {
        canonical_headers.push_str(k);
        canonical_headers.push(':');
        canonical_headers.push_str(v);
        canonical_headers.push('\n');
        if i > 0 {
            signed_headers.push(';');
        }
        signed_headers.push_str(k);
    }

    let canonical_request = format!(
        "{}\n{}\n{}\n{}\n{}\n{}",
        method.as_str(),
        data.canonical_uri,
        canonical_query,
        canonical_headers,
        signed_headers,
        hashed_payload
    );
    let string_to_sign = format!("{SIGNATURE_ALGORITHM}\n{timestamp}\n{scope}\n{}", sha256_hex(canonical_request.as_bytes()));

    let date_key = hmac_sha256(format!("AWS4{secret_key}").as_bytes(), credential_date.as_bytes());
    let date_region_key = hmac_sha256(&date_key, region.as_bytes());
    let date_region_service_key = hmac_sha256(&date_region_key, b"s3");
    let signing_key = hmac_sha256(&date_region_service_key, b"aws4_request");
    let signature = hex_lower(&hmac_sha256(&signing_key, string_to_sign.as_bytes()));

    let authorization = format!("{SIGNATURE_ALGORITHM} Credential={credential},SignedHeaders={signed_headers},Signature={signature}");

    let mut out = Vec::with_capacity(headers.len());
    for (k, v) in headers {
        if k != "host" && k != "content-type" {
            out.push((k, v));
        }
    }
    out.push(("Authorization".into(), authorization));
    out
}

fn object_headers(settings: &AmazonS3Settings) -> Vec<(String, String)> {
    let mut headers = vec![("x-amz-storage-class".into(), settings.storage_class.name().to_string())];
    if settings.set_public_acl {
        headers.push(("x-amz-acl".into(), "public-read".into()));
    }
    headers
}

fn payload_hash(settings: &AmazonS3Settings, bytes: &[u8]) -> String {
    if settings.signed_payload { sha256_hex(bytes) } else { UNSIGNED_PAYLOAD.into() }
}

fn check_s3_config(settings: &AmazonS3Settings) -> Result<(&str, &str, &str, &str), String> {
    let access_key = settings.access_key_id.as_deref().unwrap_or("");
    let secret_key = settings.secret_access_key.as_deref().unwrap_or("");
    let endpoint = settings.endpoint.as_deref().unwrap_or("");
    let bucket = settings.bucket.as_deref().unwrap_or("");
    if access_key.is_empty() || secret_key.is_empty() || endpoint.is_empty() || bucket.is_empty() {
        return Err(invalid_config(sharex_core::destinations::FILE_DESTINATIONS.describe("AmazonS3")));
    }
    Ok((access_key, secret_key, endpoint, bucket))
}

/// Uploads `data` as `file_name` to Amazon S3 or an S3-compatible service (`AmazonS3.UploadCoreAsync`).
pub fn upload(job: &Job, config: &UploadersConfig, data: Arc<[u8]>, file_name: &str) -> UploadResult {
    upload_with_part_size(job, &config.amazon_s3_settings, data, file_name, DEFAULT_PART_SIZE)
}

/// Same as [`upload`] with a configurable multipart part size (for testing multipart uploads on small payloads).
pub fn upload_with_part_size(
    job: &Job,
    settings: &AmazonS3Settings,
    data: Arc<[u8]>,
    file_name: &str,
    default_part_size: usize,
) -> UploadResult {
    let mut result = UploadResult::default();
    let (access_key, secret_key, _, _) = match check_s3_config(settings) {
        Ok(v) => v,
        Err(e) => {
            result.errors.push(e);
            return result;
        }
    };
    let content_type = http::mime_type(file_name);
    let upload_path = get_upload_path(settings, file_name);
    let result_url = generate_url(settings, &upload_path);
    let req_data = create_request_data(settings, &upload_path);
    let region = resolve_region(settings);

    let ok = if settings.use_multipart_upload && !data.is_empty() {
        upload_multipart(job, settings, &req_data, &region, access_key, secret_key, &content_type, data, default_part_size, &mut result)
    } else {
        upload_single(job, settings, &req_data, &region, access_key, secret_key, &content_type, data, &mut result)
    };
    if ok {
        result.is_success = true;
        result.url = result_url;
    } else if !job.is_cancelled() && result.errors.is_empty() {
        result.errors.push(tr(s::AmazonS3_Upload_failed).into());
    }
    result
}

#[allow(clippy::too_many_arguments)]
fn upload_single(
    job: &Job,
    settings: &AmazonS3Settings,
    req_data: &RequestData,
    region: &str,
    access_key: &str,
    secret_key: &str,
    content_type: &str,
    data: Arc<[u8]>,
    result: &mut UploadResult,
) -> bool {
    let hashed = payload_hash(settings, &data);
    let extra = object_headers(settings);
    let headers = create_signed_headers(
        Method::Put,
        req_data,
        "",
        &hashed,
        Some(content_type),
        &extra,
        access_key,
        secret_key,
        region,
        unix_now_secs(),
    );
    let url = request_url(req_data, "");
    let body = Body::Stream { data, content_type: Some(content_type.into()) };
    match http::request(job, &mut result.errors, Method::Put, &url, &headers, body) {
        Some(r) => {
            let ok = r.is_success();
            result.response = r.text.clone();
            result.response_info = Some(r);
            ok
        }
        None => false,
    }
}

#[allow(clippy::too_many_arguments)]
fn upload_multipart(
    job: &Job,
    settings: &AmazonS3Settings,
    req_data: &RequestData,
    region: &str,
    access_key: &str,
    secret_key: &str,
    content_type: &str,
    data: Arc<[u8]>,
    default_part_size: usize,
    result: &mut UploadResult,
) -> bool {
    let min_for_count = data.len().div_ceil(MAXIMUM_PART_COUNT);
    let part_size = default_part_size.max(min_for_count).max(1);
    let meta_job = Job { progress: None, cancel: job.cancel.clone(), proxy: job.proxy.clone() };

    // 1. Initiate multipart upload (`POST ?uploads=`).
    let empty_hash = payload_hash(settings, b"");
    let init_headers = create_signed_headers(
        Method::Post,
        req_data,
        "uploads=",
        &empty_hash,
        Some(content_type),
        &object_headers(settings),
        access_key,
        secret_key,
        region,
        unix_now_secs(),
    );
    let init_url = request_url(req_data, "uploads=");
    let Some(init_resp) = http::request(
        &meta_job,
        &mut result.errors,
        Method::Post,
        &init_url,
        &init_headers,
        Body::Bytes(Vec::new(), Some(content_type.into())),
    ) else {
        return false;
    };
    if !init_resp.is_success() {
        return false;
    }
    let Some(upload_id) = xml_element_text(&init_resp.text, "UploadId").filter(|id| !id.is_empty()) else {
        return false;
    };

    // 2. Upload parts sequentially (tracking ETag per part).
    let mut parts: Vec<(usize, String)> = Vec::new();
    let mut failed = false;
    for (idx, chunk) in data.chunks(part_size).enumerate() {
        if job.is_cancelled() {
            failed = true;
            break;
        }
        let part_num = idx + 1;
        let query = format!("partNumber={part_num}&uploadId={}", url::url_encode(&upload_id, false));
        let part_hash = payload_hash(settings, chunk);
        let headers = create_signed_headers(
            Method::Put,
            req_data,
            &query,
            &part_hash,
            Some(content_type),
            &[],
            access_key,
            secret_key,
            region,
            unix_now_secs(),
        );
        let part_url = request_url(req_data, &query);
        let body = Body::Stream { data: Arc::from(chunk.to_vec()), content_type: Some(content_type.into()) };
        match http::request(job, &mut result.errors, Method::Put, &part_url, &headers, body) {
            Some(r) if r.is_success() => match r.header("ETag").map(str::trim).filter(|e| !e.is_empty()) {
                Some(etag) => parts.push((part_num, etag.to_string())),
                None => {
                    failed = true;
                    break;
                }
            },
            _ => {
                failed = true;
                break;
            }
        }
    }

    if !failed {
        // 3. Complete multipart upload (`POST ?uploadId=...`).
        let mut xml = String::from("<CompleteMultipartUpload>");
        for (num, etag) in &parts {
            xml.push_str(&format!("<Part><PartNumber>{num}</PartNumber><ETag>{}</ETag></Part>", url::xml_encode(etag)));
        }
        xml.push_str("</CompleteMultipartUpload>");
        let complete_bytes = xml.into_bytes();
        let complete_hash = payload_hash(settings, &complete_bytes);
        let query = format!("uploadId={}", url::url_encode(&upload_id, false));
        let headers = create_signed_headers(
            Method::Post,
            req_data,
            &query,
            &complete_hash,
            Some("application/xml"),
            &[],
            access_key,
            secret_key,
            region,
            unix_now_secs(),
        );
        let complete_url = request_url(req_data, &query);
        if let Some(r) = http::request(
            &meta_job,
            &mut result.errors,
            Method::Post,
            &complete_url,
            &headers,
            Body::Bytes(complete_bytes, Some("application/xml".into())),
        ) && r.is_success()
            && !is_s3_error_xml(&r.text)
        {
            result.response = r.text.clone();
            result.response_info = Some(r);
            return true;
        }
    }

    // Abort the incomplete multipart upload (`DELETE ?uploadId=...`).
    let abort_query = format!("uploadId={}", url::url_encode(&upload_id, false));
    let abort_headers = create_signed_headers(
        Method::Delete,
        req_data,
        &abort_query,
        &empty_hash,
        None,
        &[],
        access_key,
        secret_key,
        region,
        unix_now_secs(),
    );
    let abort_url = request_url(req_data, &abort_query);
    let mut ignored = Vec::new();
    let _ = http::request(&Job::default(), &mut ignored, Method::Delete, &abort_url, &abort_headers, Body::None);
    false
}

/// Deletes an object from S3 (`AmazonS3.DeleteObjectAsync`).
pub fn delete_object(job: &Job, settings: &AmazonS3Settings, object_key: &str) -> Result<(), String> {
    let (access_key, secret_key, _, _) = check_s3_config(settings)?;
    let req_data = create_request_data(settings, object_key.trim_start_matches('/'));
    let region = resolve_region(settings);
    let empty_hash = payload_hash(settings, b"");
    let headers = create_signed_headers(Method::Delete, &req_data, "", &empty_hash, None, &[], access_key, secret_key, &region, unix_now_secs());
    let mut errors = Vec::new();
    match http::request(job, &mut errors, Method::Delete, &request_url(&req_data, ""), &headers, Body::None) {
        Some(r) if r.is_success() => Ok(()),
        _ => Err(errors.join("\n")),
    }
}

/// Lists objects with `ListObjectsV2` (`AmazonS3.ListObjectsAsync`).
pub fn list_objects(job: &Job, settings: &AmazonS3Settings, prefix: &str, delimiter: &str) -> Result<Vec<S3ObjectInfo>, String> {
    let (access_key, secret_key, _, _) = check_s3_config(settings)?;
    let prefix = prefix.replace('\\', "/").trim_start_matches('/').to_string();
    let req_data = create_request_data(settings, "");
    let region = resolve_region(settings);
    let empty_hash = payload_hash(settings, b"");
    let mut objects = Vec::new();
    let mut continuation: Option<String> = None;

    loop {
        let mut params: BTreeMap<&str, String> = BTreeMap::new();
        params.insert("encoding-type", "url".into());
        params.insert("list-type", "2".into());
        if !prefix.is_empty() {
            params.insert("prefix", prefix.clone());
        }
        if !delimiter.is_empty() {
            params.insert("delimiter", delimiter.into());
        }
        if let Some(tok) = &continuation {
            params.insert("continuation-token", tok.clone());
        }
        let query = params
            .iter()
            .map(|(k, v)| format!("{}={}", url::url_encode(k, false), url::url_encode(v, false)))
            .collect::<Vec<_>>()
            .join("&");
        let headers = create_signed_headers(Method::Get, &req_data, &query, &empty_hash, None, &[], access_key, secret_key, &region, unix_now_secs());
        let mut errors = Vec::new();
        let Some(resp) = http::request(job, &mut errors, Method::Get, &request_url(&req_data, &query), &headers, Body::None) else {
            return Err(errors.join("\n"));
        };
        if !resp.is_success() {
            return Err(errors.join("\n"));
        }
        let doc = roxmltree::Document::parse(&resp.text).map_err(|e| format!("Invalid S3 ListBucketResult XML: {e}"))?;
        let root = doc.root_element();
        if root.tag_name().name() != "ListBucketResult" {
            return Err("Unexpected S3 list response root element.".into());
        }
        for node in root.children().filter(|n| n.is_element()) {
            match node.tag_name().name() {
                "CommonPrefixes" => {
                    if let Some(raw) = child_text(node, "Prefix") {
                        let key = url::url_decode(raw);
                        if !key.is_empty() {
                            objects.push(S3ObjectInfo { key, is_folder: true, size: None, last_modified: None });
                        }
                    }
                }
                "Contents" => {
                    if let Some(raw) = child_text(node, "Key") {
                        let key = url::url_decode(raw);
                        if !key.is_empty() {
                            let size = child_text(node, "Size").and_then(|s| s.parse::<u64>().ok());
                            let last_modified = child_text(node, "LastModified").map(str::to_string);
                            objects.push(S3ObjectInfo { key, is_folder: false, size, last_modified });
                        }
                    }
                }
                _ => {}
            }
        }
        let truncated = child_text(root, "IsTruncated").is_some_and(|v| v.eq_ignore_ascii_case("true"));
        if !truncated {
            break;
        }
        let next = child_text(root, "NextContinuationToken").filter(|s| !s.is_empty()).map(str::to_string);
        if next.is_none() {
            break;
        }
        continuation = next;
    }
    Ok(objects)
}

fn child_text<'a>(node: roxmltree::Node<'a, 'a>, local_name: &str) -> Option<&'a str> {
    node.children()
        .find(|n| n.is_element() && n.tag_name().name() == local_name)
        .and_then(|n| n.text())
}

fn xml_element_text(xml: &str, local_name: &str) -> Option<String> {
    let doc = roxmltree::Document::parse(xml).ok()?;
    doc.descendants()
        .find(|n| n.is_element() && n.tag_name().name() == local_name)
        .and_then(|n| n.text())
        .map(|t| t.trim().to_string())
}

fn is_s3_error_xml(xml: &str) -> bool {
    if xml.trim().is_empty() {
        return false;
    }
    match roxmltree::Document::parse(xml) {
        Ok(doc) => doc.descendants().any(|n| n.is_element() && n.tag_name().name() == "Error"),
        Err(_) => true,
    }
}

/// Uploads to Lambda (`Lambda.cs`).
pub fn lambda_upload(job: &Job, config: &UploadersConfig, data: Arc<[u8]>, file_name: &str) -> UploadResult {
    lambda_upload_to(job, &config.lambda_settings, data, file_name, LAMBDA_UPLOAD_ENDPOINT)
}

/// Same as [`lambda_upload`] with a configurable endpoint for tests.
pub fn lambda_upload_to(job: &Job, settings: &LambdaSettings, data: Arc<[u8]>, file_name: &str, endpoint: &str) -> UploadResult {
    let mut result = UploadResult::default();
    if settings.user_api_key.is_empty() {
        result.errors.push(invalid_config(sharex_core::destinations::FILE_DESTINATIONS.describe("Lambda")));
        return result;
    }
    let base_url = if settings.upload_url == "https://λ.pw/" || settings.upload_url.is_empty() {
        "https://lbda.net/"
    } else {
        settings.upload_url.as_str()
    };
    let body = Body::Multipart(Multipart::new(vec![("api_key".into(), settings.user_api_key.clone())]).file("file", file_name, data));
    let Some(r) = http::request(job, &mut result.errors, Method::Put, endpoint, &[], body) else {
        result.errors.push(tr(s::Lambda_Upload_failed_check_API_key).into());
        return result;
    };
    result.response = r.text.clone();
    result.is_success = r.is_success();
    result.response_info = Some(r);
    if let Ok(v) = serde_json::from_str::<serde_json::Value>(&result.response) {
        if result.is_success {
            if let Some(path) = v.get("url").and_then(serde_json::Value::as_str) {
                result.url = format!("{base_url}{path}");
            }
        } else if let Some(errs) = v.get("errors").and_then(serde_json::Value::as_array) {
            for e in errs.iter().filter_map(serde_json::Value::as_str) {
                result.errors.push(e.to_string());
            }
        }
    }
    result
}

/// Ensures `MINIMUM_PART_SIZE` constant matches S3's 5 MiB minimum.
pub const S3_MIN_PART_SIZE: usize = MINIMUM_PART_SIZE;
