use sharex_uploaders::config::UploadersConfig;
use sharex_uploaders::gist;
use sharex_uploaders::http::Job;
use sharex_uploaders::oauth::{OAuth2Info, OAuth2Token};
use sharex_uploaders::{DataKind, Destinations, NoInteraction};
use std::io::{Read as _, Write as _};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};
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
fn gist_oauth_and_html_or_raw_upload() {
    assert_eq!(
        gist::authorization_url("gh-cid"),
        "https://github.com/login/oauth/authorize?client_id=gh-cid&redirect_uri=https%3a%2f%2fgetsharex.com%2fcallback%2f&scope=gist"
    );

    let (base, recorded) = serve_sequence(vec![
        // 1. OAuth token exchange
        ("200 OK", r#"{"access_token":"gho_test_token","token_type":"bearer","scope":"gist"}"#),
        // 2. Upload returning html_url
        ("201 Created", r#"{"html_url":"https://gist.github.com/mike/123","files":{"notes.rs":{"filename":"notes.rs","raw_url":"https://gist.githubusercontent.com/mike/123/raw/notes.rs"}}}"#),
        // 3. Upload returning raw_url via GistCustomURL
        ("201 Created", r#"{"html_url":"https://ghe.local/gist/456","files":{"snippet.txt":{"filename":"snippet.txt","raw_url":"https://ghe.local/raw/snippet.txt"}}}"#),
    ]);

    let mut auth = OAuth2Info::new("gh-cid", "gh-sec");
    let mut errors = Vec::new();
    assert!(gist::exchange_code_at(&Job::default(), &mut errors, &mut auth, "code-42", &format!("{base}/login/oauth/access_token")));
    assert!(errors.is_empty(), "{errors:?}");
    assert_eq!(auth.token.as_ref().unwrap().access_token, "gho_test_token");

    let cfg = UploadersConfig {
        gist_oauth2_info: Some(auth.clone()),
        gist_publish_public: true,
        gist_raw_url: false,
        gist_custom_url: format!("{base}/api/v3"),
        ..Default::default()
    };
    let res = gist::upload(&Job::default(), &cfg, "fn main() {}", "notes.rs");
    assert!(res.is_success, "errors: {:?}", res.errors);
    assert_eq!(res.url, "https://gist.github.com/mike/123");

    // Dispatch through sharex_uploaders::upload with GistRawURL enabled.
    let cfg_raw = UploadersConfig { gist_raw_url: true, gist_publish_public: false, ..cfg };
    let dests = Destinations {
        image: "Imgur".into(),
        image_file: "Dropbox".into(),
        text: "Gist".into(),
        text_file: "Dropbox".into(),
        file: "Dropbox".into(),
        url_shortener: "Isgd".into(),
    };
    let interaction: Arc<dyn sharex_uploaders::Interaction> = Arc::new(NoInteraction);
    let res_raw = sharex_uploaders::upload(&Job::default(), &cfg_raw, &dests, DataKind::Text, Arc::from(b"hello gist".to_vec()), "snippet.txt", &interaction);
    assert!(res_raw.is_success, "errors: {:?}", res_raw.errors);
    assert_eq!(res_raw.url, "https://ghe.local/raw/snippet.txt");

    let reqs = recorded.lock().unwrap();
    assert!(reqs[0].contains("Accept: application/json") && reqs[0].contains("code-42"), "{}", reqs[0]);
    assert!(reqs[1].starts_with("POST /api/v3/gists HTTP/1.1"), "{}", reqs[1]);
    assert!(reqs[1].contains("Authorization: token gho_test_token"), "{}", reqs[1]);
    assert!(reqs[1].contains("\"public\":true") && reqs[1].contains("\"notes.rs\""), "{}", reqs[1]);
    assert!(reqs[2].contains("\"public\":false") && reqs[2].contains("hello gist"), "{}", reqs[2]);

    // Missing token returns error without making a network request.
    let empty = UploadersConfig {
        gist_oauth2_info: Some(OAuth2Info { client_id: "c".into(), token: Some(OAuth2Token::default()), ..Default::default() }),
        ..Default::default()
    };
    let err_res = gist::upload(&Job::default(), &empty, "hi", "a.txt");
    assert!(!err_res.is_success && err_res.is_error());
}
