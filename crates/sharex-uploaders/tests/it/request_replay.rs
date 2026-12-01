//! Source-verified C# wire request replay integration tests (issue #386 Part 2).
//!
//! Runs Rust `s3::upload_with_part_size`, `imgur::upload_with_auth`, and custom uploader paths
//! against an isolated `127.0.0.1` TCP HTTP sink using dummy credentials, verifying wire
//! parity against the JSON fixtures under `tests/fixtures/replay/`.

use base64::Engine as _;
use indexmap::IndexMap;
use serde::Deserialize;
use sharex_uploaders::config::{AccountType, AmazonS3Settings, AmazonS3StorageClass, ImgurAlbumData, UploadersConfig};
use sharex_uploaders::crypto::{hex_lower, hmac_sha256, sha256_hex};
use sharex_uploaders::custom::{CustomUploaderBody, CustomUploaderDestinationType, HttpMethod};
use sharex_uploaders::oauth::{OAuth2Info, OAuth2Token};
use sharex_uploaders::{CustomUploaderItem, DataKind, Destinations, Interaction, Job, NoInteraction, imgur, s3};
use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};

const S3_REPLAY_PART_SIZE: usize = 100 * 1024 * 1024;
const TRANSPORT_ALLOWLIST: &[&str] = &[
    "host",
    "content-length",
    "content-type",
    "user-agent",
    "cache-control",
    "connection",
    "accept",
    "accept-encoding",
];

#[derive(Deserialize)]
struct ReplayFixture {
    scenario: String,
    provenance: Provenance,
    runs: Vec<ReplayRun>,
}

#[derive(Deserialize)]
struct Provenance {
    kind: String,
    sources: Vec<String>,
}

#[derive(Deserialize)]
struct ReplayRun {
    name: String,
    input: ReplayInput,
    responses: Vec<MockResponse>,
    requests: Vec<ExpectedRequest>,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum ReplayInput {
    S3 {
        access_key_id: String,
        secret_access_key: String,
        region: String,
        use_path_style: bool,
        bucket: String,
        object_prefix: String,
        storage_class: String,
        set_public_acl: bool,
        signed_payload: bool,
        use_multipart_upload: bool,
        file_name: String,
        data_base64: String,
    },
    Imgur {
        account_type: String,
        client_id: String,
        access_token: Option<String>,
        album_id: Option<String>,
        file_name: String,
        data_base64: String,
    },
    Custom {
        method: String,
        path: String,
        parameters: Vec<(String, String)>,
        headers: Vec<(String, String)>,
        body_kind: String,
        arguments: Vec<(String, String)>,
        file_form_name: String,
        file_name: String,
        data_base64: String,
        url_expr: String,
    },
}

#[derive(Deserialize)]
struct MockResponse {
    status: String,
    headers: Vec<(String, String)>,
    body: String,
}

#[derive(Deserialize)]
struct ExpectedRequest {
    method: String,
    path: String,
    query: String,
    headers: Vec<(String, String)>,
    body: ExpectedBody,
    #[serde(default)]
    s3_sigv4: Option<ExpectedSigV4>,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum ExpectedBody {
    Empty,
    RawBytesBase64 { data_base64: String },
    S3CompleteXml { xml: String },
    Multipart { boundary: String, parts: Vec<ExpectedPart> },
}

#[derive(Deserialize, Debug, PartialEq, Eq)]
struct ExpectedPart {
    name: String,
    filename: Option<String>,
    content_type: Option<String>,
    data_base64: String,
}

#[derive(Deserialize)]
struct ExpectedSigV4 {
    access_key_id: String,
    secret_access_key: String,
    region: String,
    signed_headers: String,
    #[serde(default)]
    expected_payload_sha256: Option<String>,
}

#[derive(Clone, Debug)]
struct CapturedRequest {
    method: String,
    path: String,
    query: String,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

#[derive(Debug, PartialEq, Eq)]
struct ParsedMultipartPart {
    name: String,
    filename: Option<String>,
    content_type: Option<String>,
    body: Vec<u8>,
}

fn decode_b64(encoded: &str) -> Vec<u8> {
    base64::engine::general_purpose::STANDARD.decode(encoded).expect("valid fixture base64")
}

fn serve_replay(responses: Vec<MockResponse>) -> (String, String, Arc<Mutex<Vec<CapturedRequest>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback replay sink");
    let addr = listener.local_addr().expect("loopback local_addr");
    let authority = addr.to_string();
    let base_url = format!("http://{authority}");
    let captured = Arc::new(Mutex::new(Vec::new()));
    let store = captured.clone();

    std::thread::spawn(move || {
        for resp in responses {
            let (mut stream, _) = listener.accept().expect("accept request");
            let mut reader = BufReader::new(stream.try_clone().expect("clone stream"));

            let mut request_line = String::new();
            reader.read_line(&mut request_line).expect("read request line");
            let trimmed_line = request_line.trim_end_matches(['\r', '\n']);
            let mut line_parts = trimmed_line.splitn(3, ' ');
            let method = line_parts.next().unwrap_or("").to_string();
            let target = line_parts.next().unwrap_or("");
            let (path, query) = match target.split_once('?') {
                Some((p, q)) => (p.to_string(), q.to_string()),
                None => (target.to_string(), String::new()),
            };

            let mut headers = Vec::new();
            let mut content_length = 0usize;
            loop {
                let mut line = String::new();
                reader.read_line(&mut line).expect("read header line");
                if line == "\r\n" || line == "\n" || line.is_empty() {
                    break;
                }
                let trimmed = line.trim_end_matches(['\r', '\n']);
                if let Some((name, value)) = trimmed.split_once(':') {
                    let value = value.trim().to_string();
                    if name.eq_ignore_ascii_case("content-length") {
                        content_length = value.parse::<usize>().expect("valid content-length");
                    }
                    headers.push((name.trim().to_string(), value));
                }
            }

            let mut body = vec![0u8; content_length];
            if content_length > 0 {
                reader.read_exact(&mut body).expect("read exact body bytes");
            }

            store.lock().unwrap().push(CapturedRequest { method, path, query, headers, body });

            let mut raw = format!(
                "HTTP/1.1 {}\r\nContent-Length: {}\r\nConnection: close\r\n",
                resp.status,
                resp.body.len()
            );
            for (k, v) in resp.headers {
                raw.push_str(&format!("{k}: {v}\r\n"));
            }
            raw.push_str("\r\n");
            raw.push_str(&resp.body);
            stream.write_all(raw.as_bytes()).expect("write mock reply");
        }
    });

    (base_url, authority, captured)
}

fn find_header<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
    headers.iter().find(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v.as_str())
}

fn verify_s3_sigv4(cap: &CapturedRequest, expected: &ExpectedSigV4) -> Result<(), String> {
    let payload_sha256 = sha256_hex(&cap.body);
    let header_sha256 = find_header(&cap.headers, "x-amz-content-sha256")
        .ok_or_else(|| "missing x-amz-content-sha256 header".to_string())?;
    if header_sha256 != payload_sha256 {
        return Err(format!("x-amz-content-sha256 mismatch: header={header_sha256}, body={payload_sha256}"));
    }
    if let Some(exp_hash) = &expected.expected_payload_sha256
        && header_sha256 != exp_hash
    {
        return Err(format!("payload hash {header_sha256} != fixture {exp_hash}"));
    }

    let amz_date = find_header(&cap.headers, "x-amz-date").ok_or_else(|| "missing x-amz-date header".to_string())?;
    if amz_date.len() != 16 || !amz_date.ends_with('Z') {
        return Err(format!("invalid x-amz-date format: {amz_date}"));
    }
    let cred_date = &amz_date[..8];

    let auth = find_header(&cap.headers, "Authorization").ok_or_else(|| "missing Authorization header".to_string())?;
    let rest = auth
        .strip_prefix("AWS4-HMAC-SHA256 ")
        .ok_or_else(|| format!("unexpected Authorization scheme: {auth}"))?;
    let mut parts = BTreeMap::new();
    for item in rest.split(',') {
        let (k, v) = item
            .split_once('=')
            .ok_or_else(|| format!("malformed Authorization segment: {item}"))?;
        parts.insert(k.trim(), v.trim());
    }

    let credential = parts.get("Credential").ok_or("missing Credential")?;
    let signed_headers = parts.get("SignedHeaders").ok_or("missing SignedHeaders")?;
    let signature = parts.get("Signature").ok_or("missing Signature")?;

    let expected_scope = format!("{cred_date}/{}/s3/aws4_request", expected.region);
    let expected_credential = format!("{}/{expected_scope}", expected.access_key_id);
    if *credential != expected_credential {
        return Err(format!("Credential mismatch: got={credential}, expected={expected_credential}"));
    }
    if *signed_headers != expected.signed_headers {
        return Err(format!("SignedHeaders mismatch: got={signed_headers}, expected={}", expected.signed_headers));
    }

    let mut canonical_headers = String::new();
    for h_name in signed_headers.split(';') {
        let val = find_header(&cap.headers, h_name)
            .ok_or_else(|| format!("signed header '{h_name}' missing from captured request"))?;
        canonical_headers.push_str(h_name);
        canonical_headers.push(':');
        canonical_headers.push_str(val.trim());
        canonical_headers.push('\n');
    }

    let canonical_request = format!(
        "{}\n{}\n{}\n{}\n{}\n{}",
        cap.method, cap.path, cap.query, canonical_headers, signed_headers, payload_sha256
    );
    let string_to_sign = format!(
        "AWS4-HMAC-SHA256\n{amz_date}\n{expected_scope}\n{}",
        sha256_hex(canonical_request.as_bytes())
    );

    let date_key = hmac_sha256(format!("AWS4{}", expected.secret_access_key).as_bytes(), cred_date.as_bytes());
    let region_key = hmac_sha256(&date_key, expected.region.as_bytes());
    let service_key = hmac_sha256(&region_key, b"s3");
    let signing_key = hmac_sha256(&service_key, b"aws4_request");
    let expected_sig = hex_lower(&hmac_sha256(&signing_key, string_to_sign.as_bytes()));

    if *signature != expected_sig {
        return Err(format!("SigV4 signature mismatch: got={signature}, computed={expected_sig}"));
    }
    Ok(())
}

fn parse_s3_complete_xml(xml: &str) -> Result<Vec<(u32, String)>, String> {
    let doc = roxmltree::Document::parse(xml).map_err(|e| format!("invalid XML: {e}"))?;
    let root = doc.root_element();
    if root.tag_name().name() != "CompleteMultipartUpload" {
        return Err(format!("unexpected root element: {}", root.tag_name().name()));
    }
    let mut parts = Vec::new();
    for node in root.children().filter(|n| n.is_element()) {
        if node.tag_name().name() != "Part" {
            return Err(format!("unexpected child element: {}", node.tag_name().name()));
        }
        let num = node
            .children()
            .find(|n| n.has_tag_name("PartNumber"))
            .and_then(|n| n.text())
            .ok_or("missing <PartNumber>")?
            .trim()
            .parse::<u32>()
            .map_err(|e| format!("invalid PartNumber: {e}"))?;
        let etag = node
            .children()
            .find(|n| n.has_tag_name("ETag"))
            .and_then(|n| n.text())
            .ok_or("missing <ETag>")?
            .to_string();
        parts.push((num, etag));
    }
    Ok(parts)
}

fn split_once_bytes<'a>(haystack: &'a [u8], needle: &[u8]) -> Option<(&'a [u8], &'a [u8])> {
    haystack.windows(needle.len()).position(|w| w == needle).map(|idx| (&haystack[..idx], &haystack[idx + needle.len()..]))
}

fn parse_quoted_attr(header: &str, key: &str) -> Option<String> {
    let marker = format!("{key}=\"");
    let start = header.find(&marker)? + marker.len();
    let rest = &header[start..];
    let mut out = String::new();
    let mut chars = rest.chars();
    while let Some(c) = chars.next() {
        match c {
            '"' => return Some(out),
            '\\' => out.push(chars.next()?),
            other => out.push(other),
        }
    }
    None
}

fn parse_multipart(body: &[u8], boundary: &str) -> Result<Vec<ParsedMultipartPart>, String> {
    let first_marker = format!("--{boundary}\r\n");
    let delim = format!("\r\n--{boundary}");
    let mut rest = body
        .strip_prefix(first_marker.as_bytes())
        .ok_or_else(|| format!("multipart body missing opening boundary --{boundary}"))?;
    let mut parts = Vec::new();

    loop {
        let (part_head_bytes, after_head) =
            split_once_bytes(rest, b"\r\n\r\n").ok_or("multipart part missing header terminator")?;
        let part_head = std::str::from_utf8(part_head_bytes).map_err(|e| format!("non-utf8 part headers: {e}"))?;

        let mut name = None;
        let mut filename = None;
        let mut content_type = None;
        for line in part_head.split("\r\n") {
            let Some((k, v)) = line.split_once(':') else { continue };
            let v = v.trim();
            if k.eq_ignore_ascii_case("content-disposition") {
                name = parse_quoted_attr(v, "name");
                filename = parse_quoted_attr(v, "filename");
            } else if k.eq_ignore_ascii_case("content-type") {
                content_type = Some(v.to_string());
            }
        }

        let (part_body, tail) = split_once_bytes(after_head, delim.as_bytes())
            .ok_or_else(|| format!("multipart part missing boundary terminator --{boundary}"))?;
        parts.push(ParsedMultipartPart {
            name: name.ok_or("multipart part missing Content-Disposition name")?,
            filename,
            content_type,
            body: part_body.to_vec(),
        });

        if let Some(after_crlf) = tail.strip_prefix(b"\r\n") {
            rest = after_crlf;
        } else if tail.starts_with(b"--") {
            break;
        } else {
            return Err("malformed multipart boundary suffix".into());
        }
    }

    Ok(parts)
}

fn build_golden_multipart(boundary: &str, parts: &[ExpectedPart]) -> Vec<u8> {
    let mut out = Vec::new();
    for p in parts {
        out.extend_from_slice(format!("--{boundary}\r\nContent-Disposition: form-data; name=\"{}\"", p.name).as_bytes());
        if let Some(fname) = &p.filename {
            out.extend_from_slice(format!("; filename=\"{fname}\"").as_bytes());
        }
        out.extend_from_slice(b"\r\n");
        if let Some(ct) = &p.content_type {
            out.extend_from_slice(format!("Content-Type: {ct}\r\n").as_bytes());
        }
        out.extend_from_slice(b"\r\n");
        out.extend_from_slice(&decode_b64(&p.data_base64));
        out.extend_from_slice(b"\r\n");
    }
    out.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());
    out
}

fn assert_semantic_headers(cap: &CapturedRequest, exp: &ExpectedRequest, expected_authority: &str, scenario: &str) {
    // 1. Verify transport-level Host and Content-Length invariants.
    let cap_host = find_header(&cap.headers, "Host").unwrap_or_else(|| panic!("{scenario}: missing Host header"));
    assert_eq!(cap_host, expected_authority, "{scenario}: Host mismatch");

    if let Some(len_str) = find_header(&cap.headers, "Content-Length") {
        let cap_len: usize = len_str.parse().unwrap_or_else(|e| panic!("{scenario}: invalid Content-Length '{len_str}': {e}"));
        assert_eq!(cap_len, cap.body.len(), "{scenario}: Content-Length does not match raw body byte count");
        if matches!(exp.body, ExpectedBody::Empty | ExpectedBody::RawBytesBase64 { .. })
            && let Some(exp_len_str) = find_header(&exp.headers, "Content-Length")
        {
            let exp_len: usize = exp_len_str.parse().expect("valid expected Content-Length");
            assert_eq!(cap_len, exp_len, "{scenario}: fixed-payload Content-Length mismatch");
        }
    } else {
        assert!(cap.body.is_empty(), "{scenario}: non-empty body missing Content-Length");
    }

    // 2. Verify Content-Type (allowing random boundary in multipart/form-data).
    let exp_ct = find_header(&exp.headers, "Content-Type");
    let cap_ct = find_header(&cap.headers, "Content-Type");
    match (exp_ct, cap_ct) {
        (Some(e), Some(c)) if e.to_ascii_lowercase().starts_with("multipart/form-data;") => {
            assert!(c.to_ascii_lowercase().starts_with("multipart/form-data; boundary="), "{scenario}: got Content-Type '{c}'");
        }
        (Some(e), Some(c)) => assert!(e.eq_ignore_ascii_case(c), "{scenario}: Content-Type expected '{e}', got '{c}'"),
        (None, None) => {}
        (e, c) => panic!("{scenario}: Content-Type mismatch expected={e:?}, got={c:?}"),
    }

    // 3. Verify all non-allowlisted headers match symmetrically (exact value, case-insensitive name).
    let sigv4_dynamic = |k: &str| {
        exp.s3_sigv4.is_some()
            && (k.eq_ignore_ascii_case("x-amz-date")
                || k.eq_ignore_ascii_case("authorization")
                || (matches!(exp.body, ExpectedBody::S3CompleteXml { .. }) && k.eq_ignore_ascii_case("x-amz-content-sha256")))
    };
    let is_allowlisted = |k: &str| {
        TRANSPORT_ALLOWLIST.iter().any(|a| k.eq_ignore_ascii_case(a)) || sigv4_dynamic(k)
    };

    let mut exp_map = BTreeMap::new();
    for (k, v) in &exp.headers {
        if !is_allowlisted(k) {
            exp_map.insert(k.to_ascii_lowercase(), v.trim().to_string());
        }
    }
    let mut cap_map = BTreeMap::new();
    for (k, v) in &cap.headers {
        if !is_allowlisted(k) {
            cap_map.insert(k.to_ascii_lowercase(), v.trim().to_string());
        }
    }
    assert_eq!(cap_map, exp_map, "{scenario}: semantic headers mismatch");
}

fn verify_body(cap: &CapturedRequest, exp: &ExpectedBody, scenario: &str) {
    match exp {
        ExpectedBody::Empty => assert!(cap.body.is_empty(), "{scenario}: expected empty body, got {} bytes", cap.body.len()),
        ExpectedBody::RawBytesBase64 { data_base64 } => {
            let expected_bytes = decode_b64(data_base64);
            assert_eq!(cap.body, expected_bytes, "{scenario}: raw body bytes mismatch");
        }
        ExpectedBody::S3CompleteXml { xml } => {
            let cap_xml = std::str::from_utf8(&cap.body).expect("valid utf8 complete XML");
            let cap_parts = parse_s3_complete_xml(cap_xml).expect("valid captured CompleteMultipartUpload XML");
            let exp_parts = parse_s3_complete_xml(xml).expect("valid fixture CompleteMultipartUpload XML");
            assert_eq!(cap_parts, exp_parts, "{scenario}: semantic S3 CompleteMultipartUpload XML mismatch");
        }
        ExpectedBody::Multipart { boundary, parts } => {
            let ct = find_header(&cap.headers, "Content-Type").expect("multipart Content-Type");
            let cap_boundary = ct
                .split(';')
                .find_map(|seg| seg.trim().strip_prefix("boundary="))
                .expect("multipart boundary in Content-Type");
            let cap_parts = parse_multipart(&cap.body, cap_boundary).expect("parse captured multipart");

            let golden_wire = build_golden_multipart(boundary, parts);
            let exp_parts = parse_multipart(&golden_wire, boundary).expect("parse golden multipart");
            assert_eq!(cap_parts, exp_parts, "{scenario}: multipart parts mismatch");
        }
    }
}

fn execute_replay(fixture_json: &str) {
    let fixture: ReplayFixture = serde_json::from_str(fixture_json).expect("valid replay fixture JSON");
    assert_eq!(fixture.provenance.kind, "source_verified_csharp_wire");
    assert!(!fixture.provenance.sources.is_empty());

    for run in fixture.runs {
        let label = format!("{}/{}", fixture.scenario, run.name);
        let (base_url, authority, captured) = serve_replay(run.responses);

        match run.input {
            ReplayInput::S3 {
                access_key_id,
                secret_access_key,
                region,
                use_path_style,
                bucket,
                object_prefix,
                storage_class,
                set_public_acl,
                signed_payload,
                use_multipart_upload,
                file_name,
                data_base64,
            } => {
                let settings = AmazonS3Settings {
                    access_key_id: Some(access_key_id),
                    secret_access_key: Some(secret_access_key),
                    endpoint: Some(base_url.clone()),
                    region: Some(region),
                    use_path_style,
                    bucket: Some(bucket),
                    object_prefix: Some(object_prefix),
                    storage_class: AmazonS3StorageClass::from_name(&storage_class).unwrap_or(AmazonS3StorageClass::STANDARD),
                    set_public_acl,
                    signed_payload,
                    use_multipart_upload,
                    ..Default::default()
                };
                let res = s3::upload_with_part_size(&Job::default(), &settings, Arc::from(decode_b64(&data_base64)), &file_name, S3_REPLAY_PART_SIZE);
                assert!(res.is_success && res.errors.is_empty(), "{label}: S3 upload failed: {:?}", res.errors);
            }
            ReplayInput::Imgur {
                account_type,
                client_id,
                access_token,
                album_id,
                file_name,
                data_base64,
            } => {
                let mut auth = OAuth2Info::new(&client_id, "csec-dummy");
                let acct = if account_type.eq_ignore_ascii_case("User") {
                    let mut tok = OAuth2Token {
                        access_token: access_token.expect("dummy token"),
                        refresh_token: "ref-dummy".into(),
                        expires_in: 3600,
                        ..Default::default()
                    };
                    tok.update_expire_date();
                    auth.token = Some(tok);
                    AccountType::User
                } else {
                    AccountType::Anonymous
                };
                let cfg = UploadersConfig {
                    imgur_account_type: acct,
                    imgur_upload_selected_album: album_id.is_some(),
                    imgur_selected_album: album_id.map(|id| ImgurAlbumData { id: Some(id), ..Default::default() }),
                    ..Default::default()
                };
                let res = imgur::upload_with_auth(&Job::default(), &cfg, Some(&mut auth), Arc::from(decode_b64(&data_base64)), &file_name, &base_url);
                assert!(res.is_success && res.errors.is_empty(), "{label}: Imgur upload failed: {:?}", res.errors);
            }
            ReplayInput::Custom {
                method,
                path,
                parameters,
                headers,
                body_kind,
                arguments,
                file_form_name,
                file_name,
                data_base64,
                url_expr,
            } => {
                let mut cfg = UploadersConfig::default();
                let item = CustomUploaderItem {
                    version: "18.0.1".into(),
                    name: label.clone(),
                    destination_type: CustomUploaderDestinationType::FileUploader,
                    request_method: HttpMethod::from_name(&method).expect("valid HTTP method"),
                    request_url: format!("{base_url}{path}"),
                    parameters: (!parameters.is_empty()).then(|| IndexMap::from_iter(parameters)),
                    headers: (!headers.is_empty()).then(|| IndexMap::from_iter(headers)),
                    body: CustomUploaderBody::from_name(&body_kind).expect("valid custom body kind"),
                    arguments: (!arguments.is_empty()).then(|| IndexMap::from_iter(arguments)),
                    file_form_name,
                    url: url_expr,
                    ..Default::default()
                };
                cfg.custom_uploaders_list.push(item);
                let destinations = Destinations {
                    image: String::new(),
                    image_file: String::new(),
                    text: String::new(),
                    text_file: String::new(),
                    file: "CustomFileUploader".into(),
                    url_shortener: String::new(),
                };
                let interaction: Arc<dyn Interaction> = Arc::new(NoInteraction);
                let res = sharex_uploaders::upload(
                    &Job::default(),
                    &cfg,
                    &destinations,
                    DataKind::File,
                    Arc::from(decode_b64(&data_base64)),
                    &file_name,
                    &interaction,
                );
                assert!(res.errors.is_empty(), "{label}: Custom upload failed: {:?}", res.errors);
            }
        }

        let captured = captured.lock().unwrap();
        assert_eq!(captured.len(), run.requests.len(), "{label}: request count mismatch");

        for (idx, (cap, exp)) in captured.iter().zip(run.requests.iter()).enumerate() {
            let step = format!("{label}[{idx}]");
            assert_eq!(cap.method, exp.method, "{step}: method mismatch");
            assert_eq!(cap.path, exp.path, "{step}: path mismatch");
            assert_eq!(cap.query, exp.query, "{step}: query mismatch");

            if let Some(sigv4) = &exp.s3_sigv4 {
                verify_s3_sigv4(cap, sigv4).unwrap_or_else(|e| panic!("{step}: SigV4 verification failed: {e}"));
            }

            assert_semantic_headers(cap, exp, &authority, &step);
            verify_body(cap, &exp.body, &step);
        }
    }
}

#[test]
fn replay_s3_single_put() {
    execute_replay(include_str!("../fixtures/replay/s3_single_put.json"));
}

#[test]
fn replay_s3_multipart() {
    execute_replay(include_str!("../fixtures/replay/s3_multipart.json"));
}

#[test]
fn replay_imgur_anonymous() {
    execute_replay(include_str!("../fixtures/replay/imgur_anonymous.json"));
}

#[test]
fn replay_imgur_user_album() {
    execute_replay(include_str!("../fixtures/replay/imgur_user_album.json"));
}

#[test]
fn replay_custom_multipart() {
    execute_replay(include_str!("../fixtures/replay/custom_multipart.json"));
}

#[test]
fn replay_custom_binary_put_and_post() {
    execute_replay(include_str!("../fixtures/replay/custom_binary.json"));
}

#[test]
fn sigv4_and_xml_verifiers_catch_mismatches() {
    let fixture: ReplayFixture = serde_json::from_str(include_str!("../fixtures/replay/s3_single_put.json")).unwrap();
    let run = &fixture.runs[0];
    let (base_url, authority, captured) = serve_replay(vec![MockResponse { status: "200 OK".into(), headers: Vec::new(), body: String::new() }]);
    let settings = AmazonS3Settings {
        access_key_id: Some("AKID_DUMMY".into()),
        secret_access_key: Some("SECRET_DUMMY".into()),
        endpoint: Some(base_url),
        region: Some("us-west-2".into()),
        use_path_style: true,
        bucket: Some("shots".into()),
        object_prefix: Some("uploads".into()),
        storage_class: AmazonS3StorageClass::STANDARD_IA,
        set_public_acl: true,
        signed_payload: true,
        ..Default::default()
    };
    let res = s3::upload_with_part_size(&Job::default(), &settings, Arc::from(b"test-sig".to_vec()), "pic 1.png", S3_REPLAY_PART_SIZE);
    assert!(res.is_success);

    let cap = captured.lock().unwrap()[0].clone();
    assert_eq!(find_header(&cap.headers, "Host").unwrap(), authority);
    let mut sigv4 = ExpectedSigV4 {
        access_key_id: "AKID_DUMMY".into(),
        secret_access_key: "SECRET_DUMMY".into(),
        region: "us-west-2".into(),
        signed_headers: run.requests[0].s3_sigv4.as_ref().unwrap().signed_headers.clone(),
        expected_payload_sha256: None,
    };
    verify_s3_sigv4(&cap, &sigv4).expect("unmodified captured request verifies");

    // Wrong secret must fail SigV4 check.
    sigv4.secret_access_key = "WRONG_SECRET".into();
    assert!(verify_s3_sigv4(&cap, &sigv4).is_err());

    // Tampered body must fail x-amz-content-sha256 check.
    sigv4.secret_access_key = "SECRET_DUMMY".into();
    let mut tampered = cap;
    tampered.body.push(0);
    assert!(verify_s3_sigv4(&tampered, &sigv4).is_err());

    // Semantic XML comparison accepts &quot; vs literal " and rejects mismatched PartNumber or ETag.
    let csharp_xml = parse_s3_complete_xml("<CompleteMultipartUpload><Part><PartNumber>1</PartNumber><ETag>\"etag-1\"</ETag></Part></CompleteMultipartUpload>").unwrap();
    let rust_xml = parse_s3_complete_xml("<CompleteMultipartUpload><Part><PartNumber>1</PartNumber><ETag>&quot;etag-1&quot;</ETag></Part></CompleteMultipartUpload>").unwrap();
    let bad_etag = parse_s3_complete_xml("<CompleteMultipartUpload><Part><PartNumber>1</PartNumber><ETag>&quot;etag-2&quot;</ETag></Part></CompleteMultipartUpload>").unwrap();
    assert_eq!(csharp_xml, rust_xml);
    assert_ne!(csharp_xml, bad_etag);
}
