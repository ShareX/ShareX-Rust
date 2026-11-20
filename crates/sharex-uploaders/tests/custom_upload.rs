//! Uploads to a local server with a custom uploader and checks the request and the parsed result.

use sharex_uploaders::custom::{CustomUploaderBody, CustomUploaderDestinationType};
use sharex_uploaders::{CustomUploaderItem, DataKind, Destinations, Interaction, Job, NoInteraction, UploadersConfig};
use indexmap::IndexMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};

/// Serves one request and returns what it received.
fn serve_once(response_body: &'static str) -> (String, Arc<Mutex<Vec<u8>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let received = Arc::new(Mutex::new(Vec::new()));
    let store = received.clone();
    std::thread::spawn(move || {
        let (stream, _) = listener.accept().unwrap();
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
        let mut body = vec![0; length];
        reader.read_exact(&mut body).unwrap();
        head.extend(body);
        *store.lock().unwrap() = head;
        let mut stream = stream;
        write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{response_body}", response_body.len()).unwrap();
    });
    (address, received)
}

#[test]
fn custom_image_upload() {
    let (address, received) = serve_once(r#"{"data":{"link":"https://i.example/abc.png","delete":"https://example/del/abc"}}"#);
    let mut config = UploadersConfig::default();
    config.custom_uploaders_list.push(CustomUploaderItem {
        version: "18.0.0".into(),
        name: "Local".into(),
        destination_type: CustomUploaderDestinationType::ImageUploader,
        request_url: format!("{address}/upload"),
        parameters: Some(IndexMap::from([("key".to_string(), "k 1".to_string())])),
        headers: Some(IndexMap::from([("Authorization".to_string(), "Bearer {base64:a:b}".to_string())])),
        body: CustomUploaderBody::MultipartFormData,
        arguments: Some(IndexMap::from([("title".to_string(), "{filename}".to_string())])),
        file_form_name: "file".into(),
        url: "{json:data.link}".into(),
        deletion_url: "{json:data.delete}".into(),
        ..Default::default()
    });
    let destinations = Destinations {
        image: "CustomImageUploader".into(),
        image_file: String::new(),
        text: String::new(),
        text_file: String::new(),
        file: String::new(),
        url_shortener: String::new(),
    };
    let progress = Arc::new(Mutex::new(0u64));
    let p = progress.clone();
    let job = Job { progress: Some(Arc::new(move |pr| *p.lock().unwrap() = pr.position)), ..Default::default() };
    let interaction: Arc<dyn Interaction> = Arc::new(NoInteraction);
    let data: Arc<[u8]> = Arc::from(vec![7u8; 5000]);
    let result = sharex_uploaders::upload(&job, &config, &destinations, DataKind::Image, data, "shot 1.png", &interaction);
    assert!(result.errors.is_empty(), "{:?}", result.errors);
    assert_eq!(result.url, "https://i.example/abc.png");
    assert_eq!(result.deletion_url, "https://example/del/abc");
    assert_eq!(*progress.lock().unwrap(), 5000);
    let request = String::from_utf8_lossy(&received.lock().unwrap()).into_owned();
    assert!(request.starts_with("POST /upload?key=k+1 HTTP/1.1"), "{request}");
    assert!(request.contains("authorization: Bearer YTpi") || request.contains("Authorization: Bearer YTpi"));
    assert!(request.contains("name=\"title\"\r\n\r\nshot 1.png\r\n"));
    assert!(request.contains("name=\"file\"; filename=\"shot 1.png\"\r\nContent-Type: image/png"));
}

#[test]
fn missing_custom_uploader() {
    let config = UploadersConfig::default();
    let destinations = Destinations {
        image: "CustomImageUploader".into(),
        image_file: String::new(),
        text: String::new(),
        text_file: String::new(),
        file: String::new(),
        url_shortener: String::new(),
    };
    let interaction: Arc<dyn Interaction> = Arc::new(NoInteraction);
    let result = sharex_uploaders::upload(&Job::default(), &config, &destinations, DataKind::Image, Arc::from(vec![1u8]), "a.png", &interaction);
    assert!(result.is_error());
    assert!(result.errors_text().contains("Destination settings"));
}

#[test]
fn null_text_fields_read_as_empty() {
    let json = r#"{"Name":"x","RequestURL":"https://example.com","URL":"{json:url}","ThumbnailURL":null,"DeletionURL":null}"#;
    let item: sharex_uploaders::CustomUploaderItem = serde_json::from_str(json).unwrap();
    assert_eq!(item.url, "{json:url}");
    assert_eq!(item.thumbnail_url, "");
    assert_eq!(item.deletion_url, "");
}

#[test]
fn uploader_filter_overrides_default_destination() {
    let (address, received) = serve_once(r#"{"success":true,"files":[{"url":"https://pomf.example/clip.mp4"}]}"#);
    let mut config = UploadersConfig::default();
    config.pomf_uploader.upload_url = Some(format!("{address}/pomf"));

    // Default image destination is Imgur (unconfigured); filter routes `.webp` to Pomf (file uploader).
    let destinations = Destinations {
        image: "Imgur".into(),
        image_file: "Dropbox".into(),
        text: "Hastebin".into(),
        text_file: "Dropbox".into(),
        file: "Dropbox".into(),
        url_shortener: String::new(),
    };
    let filters = vec![
        sharex_core::settings::UploaderFilter::new("pomf", [".webp", "tar.gz"]),
        sharex_core::settings::UploaderFilter::new("CustomFileUploader", ["webp"]),
    ];

    assert_eq!(
        sharex_uploaders::match_filter(&filters, "shot.WEBP"),
        Some(sharex_uploaders::UploaderService::File("Pomf"))
    );
    assert_eq!(
        sharex_uploaders::host_name_for(&destinations, &filters, DataKind::Image, "shot.webp"),
        "Pomf"
    );
    assert_eq!(
        sharex_uploaders::host_name_for(&destinations, &filters, DataKind::Image, "shot.png"),
        "Imgur"
    );

    let interaction: Arc<dyn Interaction> = Arc::new(NoInteraction);
    let result = sharex_uploaders::upload_with_filters(
        &Job::default(),
        &config,
        &destinations,
        &filters,
        DataKind::Image,
        Arc::from(b"webp-bytes".to_vec()),
        "shot.webp",
        &interaction,
    );
    assert!(result.errors.is_empty(), "{:?}", result.errors);
    assert_eq!(result.url, "https://pomf.example/clip.mp4");
    let request = String::from_utf8_lossy(&received.lock().unwrap()).into_owned();
    assert!(request.starts_with("POST /pomf HTTP/1.1"), "{request}");
}

#[test]
fn uploader_filter_unknown_service_falls_back_to_default() {
    // Matches WorkerTask.CheckUploadFilters: FirstOrDefault finds the first matching extension; if
    // its Uploader is unknown, it falls back to the normal destination instead of checking later filters.
    let filters = vec![
        sharex_core::settings::UploaderFilter::new("NoSuchService", ["png"]),
        sharex_core::settings::UploaderFilter::new("Pomf", ["png"]),
    ];
    assert_eq!(sharex_uploaders::match_filter(&filters, "shot.png"), None);
    // "FileUploader" is a category sentinel, not a concrete generic uploader service.
    let sentinel = vec![sharex_core::settings::UploaderFilter::new("FileUploader", ["png"])];
    assert_eq!(sharex_uploaders::match_filter(&sentinel, "shot.png"), None);
    // Case-insensitive resolution works for image, text and file services.
    assert_eq!(
        sharex_uploaders::UploaderService::from_identifier("imgur"),
        Some(sharex_uploaders::UploaderService::Image("Imgur"))
    );
    assert_eq!(
        sharex_uploaders::UploaderService::from_identifier("hastebin"),
        Some(sharex_uploaders::UploaderService::Text("Hastebin"))
    );
    assert_eq!(
        sharex_uploaders::UploaderService::from_identifier("amazons3"),
        Some(sharex_uploaders::UploaderService::File("AmazonS3"))
    );
    assert!(!sharex_uploaders::UploaderService::all().is_empty());
}
