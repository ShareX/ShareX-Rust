//! Tests for Amazon S3 (AWS SigV4, single/multipart upload, ListObjectsV2, DeleteObject) and Lambda.

use sharex_uploaders::config::{AmazonS3Settings, AmazonS3StorageClass, LambdaSettings};
use sharex_uploaders::http::Method;
use sharex_uploaders::{Job, s3};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};

struct MockResp {
    status: &'static str,
    headers: Vec<(&'static str, String)>,
    body: String,
}

impl MockResp {
    fn ok(body: impl Into<String>) -> Self {
        Self { status: "200 OK", headers: Vec::new(), body: body.into() }
    }
    fn ok_etag(etag: &str) -> Self {
        Self { status: "200 OK", headers: vec![("ETag", etag.into())], body: String::new() }
    }
}

fn serve_sequence(responses: Vec<MockResp>) -> (String, Arc<Mutex<Vec<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let recorded = Arc::new(Mutex::new(Vec::new()));
    let store = recorded.clone();
    std::thread::spawn(move || {
        for resp in responses {
            let (mut stream, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut head = Vec::new();
            let mut length = 0usize;
            loop {
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                if let Some(v) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                    length = v.trim().parse().unwrap();
                }
                head.extend_from_slice(line.as_bytes());
                if line == "\r\n" {
                    break;
                }
            }
            let mut body = vec![0u8; length];
            reader.read_exact(&mut body).unwrap();
            head.extend(body);
            store.lock().unwrap().push(String::from_utf8_lossy(&head).into_owned());
            let mut raw = format!("HTTP/1.1 {}\r\nContent-Length: {}\r\nConnection: close\r\n", resp.status, resp.body.len());
            for (k, v) in resp.headers {
                raw.push_str(&format!("{k}: {v}\r\n"));
            }
            raw.push_str("\r\n");
            raw.push_str(&resp.body);
            stream.write_all(raw.as_bytes()).unwrap();
        }
    });
    (address, recorded)
}

#[test]
fn sigv4_matches_aws_official_put_object_vector() {
    // Official AWS S3 Signature Version 4 test vector (PUT Object, 2013-05-24T00:00:00Z = 1369353600):
    // https://docs.aws.amazon.com/AmazonS3/latest/API/sig-v4-header-based-auth.html
    let req_data = s3::RequestData {
        scheme: "https://".into(),
        host: "examplebucket.s3.amazonaws.com".into(),
        canonical_uri: "/test%24file.text".into(),
    };
    let payload_hash = sharex_uploaders::crypto::sha256_hex(b"Welcome to Amazon S3.");
    assert_eq!(payload_hash, "44ce7dd67c959e0d3524ffac1771dfbba87d2b6b4b4e99e42034a8b803f8b072");
    let extra = vec![
        ("date".into(), "Fri, 24 May 2013 00:00:00 GMT".into()),
        ("x-amz-storage-class".into(), "REDUCED_REDUNDANCY".into()),
    ];
    let headers = s3::create_signed_headers(
        Method::Put,
        &req_data,
        "",
        &payload_hash,
        None,
        &extra,
        "AKIAIOSFODNN7EXAMPLE",
        "wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY",
        "us-east-1",
        1_369_353_600,
    );
    let auth = headers.iter().find(|(k, _)| k == "Authorization").unwrap().1.as_str();
    assert_eq!(
        auth,
        "AWS4-HMAC-SHA256 Credential=AKIAIOSFODNN7EXAMPLE/20130524/us-east-1/s3/aws4_request,SignedHeaders=date;host;x-amz-content-sha256;x-amz-date;x-amz-storage-class,Signature=98ad721746da40c64f1a55b78f14c238d841ea1380cd77a1b5971af0ece108bd"
    );
}

#[test]
fn s3_region_and_url_helpers() {
    let settings = AmazonS3Settings {
        endpoint: Some("https://s3.eu-central-1.amazonaws.com".into()),
        bucket: Some("my-bucket".into()),
        ..Default::default()
    };
    assert_eq!(s3::resolve_region(&settings), "eu-central-1");
    assert_eq!(s3::generate_url(&settings, "shots/a b.png"), "https://s3.eu-central-1.amazonaws.com/my-bucket/shots/a%20b.png");

    let dash = AmazonS3Settings { endpoint: Some("s3-ap-southeast-2.amazonaws.com".into()), ..Default::default() };
    assert_eq!(s3::resolve_region(&dash), "ap-southeast-2");

    let custom = AmazonS3Settings {
        endpoint: Some("s3.amazonaws.com".into()),
        bucket: Some("bkt".into()),
        use_custom_cname: true,
        custom_domain: Some("cdn.example.com".into()),
        object_prefix: Some("img".into()),
        remove_extension_image: true,
        ..Default::default()
    };
    assert_eq!(s3::resolve_region(&custom), "us-east-1");
    let path = s3::get_upload_path(&custom, "shot.png");
    assert_eq!(path, "img/shot");
    assert_eq!(s3::generate_url(&custom, &path), "https://cdn.example.com/img/shot");
}

#[test]
fn s3_single_put_path_style_signed_payload() {
    let (address, recorded) = serve_sequence(vec![MockResp::ok("")]);
    let settings = AmazonS3Settings {
        access_key_id: Some("AKID".into()),
        secret_access_key: Some("SECRET".into()),
        endpoint: Some(address.clone()),
        region: Some("us-west-2".into()),
        use_path_style: true,
        bucket: Some("shots".into()),
        object_prefix: Some("uploads".into()),
        storage_class: AmazonS3StorageClass::STANDARD_IA,
        set_public_acl: true,
        signed_payload: true,
        ..Default::default()
    };

    let result = s3::upload_with_part_size(&Job::default(), &settings, Arc::from(b"image-data".to_vec()), "pic 1.png", 1024);
    assert!(result.errors.is_empty(), "{:?}", result.errors);
    assert!(result.is_success);
    assert_eq!(result.url, format!("{address}/shots/uploads/pic%201.png"));

    let reqs = recorded.lock().unwrap();
    assert_eq!(reqs.len(), 1);
    assert!(reqs[0].starts_with("PUT /shots/uploads/pic%201.png HTTP/1.1"), "{}", reqs[0]);
    let lower = reqs[0].to_ascii_lowercase();
    assert!(lower.contains("x-amz-storage-class: standard_ia"), "{}", reqs[0]);
    assert!(lower.contains("x-amz-acl: public-read"), "{}", reqs[0]);
    assert!(lower.contains("authorization: aws4-hmac-sha256 credential=akid/"), "{}", reqs[0]);
    assert!(reqs[0].contains("image-data"), "{}", reqs[0]);
}

#[test]
fn s3_multipart_upload_and_abort_on_failure() {
    // 1. Successful 2-part multipart upload: initiate -> part 1 -> part 2 -> complete.
    let (address, recorded) = serve_sequence(vec![
        MockResp::ok("<InitiateMultipartUploadResult><UploadId>up-123</UploadId></InitiateMultipartUploadResult>"),
        MockResp::ok_etag("\"etag-1\""),
        MockResp::ok_etag("\"etag-2\""),
        MockResp::ok("<CompleteMultipartUploadResult/>"),
    ]);
    let settings = AmazonS3Settings {
        access_key_id: Some("AKID".into()),
        secret_access_key: Some("SECRET".into()),
        endpoint: Some(address),
        use_path_style: true,
        bucket: Some("media".into()),
        object_prefix: Some(String::new()),
        use_multipart_upload: true,
        set_public_acl: false,
        ..Default::default()
    };
    let result = s3::upload_with_part_size(&Job::default(), &settings, Arc::from(b"0123456789".to_vec()), "big.bin", 6);
    assert!(result.errors.is_empty(), "{:?}", result.errors);
    assert!(result.is_success);
    let reqs = recorded.lock().unwrap();
    assert_eq!(reqs.len(), 4);
    assert!(reqs[0].starts_with("POST /media/big.bin?uploads= HTTP/1.1"), "{}", reqs[0]);
    assert!(reqs[1].starts_with("PUT /media/big.bin?partNumber=1&uploadId=up-123 HTTP/1.1"), "{}", reqs[1]);
    assert!(reqs[2].starts_with("PUT /media/big.bin?partNumber=2&uploadId=up-123 HTTP/1.1"), "{}", reqs[2]);
    assert!(reqs[3].starts_with("POST /media/big.bin?uploadId=up-123 HTTP/1.1"), "{}", reqs[3]);
    assert!(reqs[3].contains("<PartNumber>1</PartNumber><ETag>&quot;etag-1&quot;</ETag>"), "{}", reqs[3]);
    assert!(reqs[3].contains("<PartNumber>2</PartNumber><ETag>&quot;etag-2&quot;</ETag>"), "{}", reqs[3]);

    // 2. Failing part triggers DELETE abort.
    let (addr2, rec2) = serve_sequence(vec![
        MockResp::ok("<InitiateMultipartUploadResult><UploadId>up-fail</UploadId></InitiateMultipartUploadResult>"),
        MockResp { status: "500 Internal Server Error", headers: Vec::new(), body: "<Error/>".into() },
        MockResp::ok(""),
    ]);
    let s2 = AmazonS3Settings { endpoint: Some(addr2), ..settings };
    let failed = s3::upload_with_part_size(&Job::default(), &s2, Arc::from(b"abc".to_vec()), "bad.bin", 6);
    assert!(failed.is_error());
    let reqs2 = rec2.lock().unwrap();
    assert_eq!(reqs2.len(), 3);
    assert!(reqs2[2].starts_with("DELETE /media/bad.bin?uploadId=up-fail HTTP/1.1"), "{}", reqs2[2]);
}

#[test]
fn s3_list_objects_and_delete_and_lambda_upload() {
    let list_xml = r#"<ListBucketResult><IsTruncated>false</IsTruncated>
        <CommonPrefixes><Prefix>shots%2F2026%2F</Prefix></CommonPrefixes>
        <Contents><Key>shots%2Fhello+world.png</Key><Size>42</Size><LastModified>2026-11-20T00:00:00Z</LastModified></Contents>
    </ListBucketResult>"#;
    let (address, recorded) = serve_sequence(vec![MockResp::ok(list_xml), MockResp::ok(""), MockResp::ok(r#"{"url":"abc123.png"}"#)]);
    let settings = AmazonS3Settings {
        access_key_id: Some("AKID".into()),
        secret_access_key: Some("SECRET".into()),
        endpoint: Some(address.clone()),
        use_path_style: true,
        bucket: Some("bkt".into()),
        ..Default::default()
    };
    let objs = s3::list_objects(&Job::default(), &settings, "shots/", "/").unwrap();
    assert_eq!(objs.len(), 2);
    assert!(objs[0].is_folder && objs[0].key == "shots/2026/");
    assert!(!objs[1].is_folder && objs[1].key == "shots/hello world.png" && objs[1].size == Some(42));
    s3::delete_object(&Job::default(), &settings, "shots/hello world.png").unwrap();

    // Lambda uploader (including legacy λ.pw normalization).
    let lambda = LambdaSettings { user_api_key: "lam-key".into(), upload_url: "https://λ.pw/".into() };
    let lres = s3::lambda_upload_to(&Job::default(), &lambda, Arc::from(b"data".to_vec()), "f.png", &format!("{address}/api/upload"));
    assert!(lres.errors.is_empty(), "{:?}", lres.errors);
    assert_eq!(lres.url, "https://lbda.net/abc123.png");
    let reqs = recorded.lock().unwrap();
    assert!(reqs[2].starts_with("PUT /api/upload HTTP/1.1"), "{}", reqs[2]);
    assert!(reqs[2].contains("name=\"api_key\"\r\n\r\nlam-key\r\n"), "{}", reqs[2]);
}

#[test]
fn s3_tells_the_url_before_it_sends_the_file() {
    // `OnEarlyURLCopyRequested(resultURL)`: the URL is known, and told, before the request is made.
    let (address, recorded) = serve_sequence(vec![MockResp::ok("")]);
    let settings = AmazonS3Settings {
        access_key_id: Some("AKID".into()),
        secret_access_key: Some("SECRET".into()),
        endpoint: Some(address.clone()),
        region: Some("us-west-2".into()),
        use_path_style: true,
        bucket: Some("shots".into()),
        ..Default::default()
    };
    let told: Arc<Mutex<Vec<(String, usize)>>> = Arc::default();
    let (seen, requests) = (told.clone(), recorded.clone());
    let job = Job { early_url: Some(Arc::new(move |url: &str| seen.lock().unwrap().push((url.to_string(), requests.lock().unwrap().len())))), ..Job::default() };
    let result = s3::upload_with_part_size(&job, &settings, Arc::from(b"image-data".to_vec()), "early.png", 1024);
    assert!(result.is_success, "{:?}", result.errors);
    // Once, with the URL the upload ends with, while no request had reached the server yet.
    assert_eq!(*told.lock().unwrap(), [(result.url.clone(), 0)]);
    // Without a listener nothing is told.
    Job::default().early_url_known("https://example.com/x");
    let empty: Arc<Mutex<Vec<String>>> = Arc::default();
    let sink = empty.clone();
    let job = Job { early_url: Some(Arc::new(move |url: &str| sink.lock().unwrap().push(url.into()))), ..Job::default() };
    job.early_url_known("");
    assert!(empty.lock().unwrap().is_empty(), "an empty URL is not told");
}
