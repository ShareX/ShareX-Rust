//! Sends a request through a fake proxy and checks the proxy got it: the absolute-form request line
//! and the credentials (`ProxyInfo.GetWebProxy` applied to every uploader request).

use sharex_uploaders::http::{proxy_from_settings, Body, Job, Method};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};

/// Serves one request and returns what it received.
fn serve_once(response_body: &'static str) -> (String, Arc<Mutex<Vec<u8>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("{}", listener.local_addr().unwrap());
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
        write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{response_body}", response_body.len()).unwrap();
    });
    (address, received)
}

fn received(received: &Arc<Mutex<Vec<u8>>>) -> String {
    String::from_utf8_lossy(&received.lock().unwrap()).into_owned()
}

#[test]
fn request_goes_through_the_manual_proxy() {
    let (proxy_address, got) = serve_once("ok");
    let port: i64 = proxy_address.rsplit(':').next().unwrap().parse().unwrap();
    let proxy = proxy_from_settings("Manual", "127.0.0.1", port, "user", "pass").unwrap();
    let job = Job { proxy: Some(proxy), ..Default::default() };
    // Port 9 is never reached: the proxy answers instead.
    let response = sharex_uploaders::http::send(&job, Method::Post, "http://127.0.0.1:9/upload", &[], Body::None).unwrap();
    assert_eq!(response.status, 200);
    assert_eq!(response.text, "ok");
    let request = received(&got);
    // A request through an HTTP proxy carries the target in absolute form.
    assert!(request.starts_with("POST http://127.0.0.1:9/upload HTTP/1.1"), "{request}");
    assert!(request.to_ascii_lowercase().contains("proxy-authorization:"), "{request}");
    assert!(request.contains("basic dXNlcjpwYXNz"), "{request}");
}

#[test]
fn proxy_without_credentials_does_not_authenticate() {
    let (proxy_address, got) = serve_once("ok");
    let port: i64 = proxy_address.rsplit(':').next().unwrap().parse().unwrap();
    let proxy = proxy_from_settings("Manual", "127.0.0.1", port, "", "").unwrap();
    let job = Job { proxy: Some(proxy), ..Default::default() };
    sharex_uploaders::http::send(&job, Method::Get, "http://127.0.0.1:9/x", &[], Body::None).unwrap();
    let request = received(&got);
    assert!(request.starts_with("GET http://127.0.0.1:9/x HTTP/1.1"), "{request}");
    assert!(!request.to_ascii_lowercase().contains("proxy-authorization"), "{request}");
}
