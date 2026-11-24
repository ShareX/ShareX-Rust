//! Sends requests through a fake proxy and checks where they went: the absolute-form request line
//! and the credentials for the proxy (`ProxyInfo.GetWebProxy`), local targets direct
//! (`BypassOnLocal`), and no proxy credentials on a redirect hop that leaves the proxy.

use sharex_uploaders::http::{Body, Job, Method, ProxySettings};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};

/// Serves one request per response, in order, and returns everything it received.
fn serve(responses: Vec<String>) -> (String, Arc<Mutex<Vec<u8>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let received = Arc::new(Mutex::new(Vec::new()));
    let store = received.clone();
    std::thread::spawn(move || {
        for response in responses {
            let Ok((stream, _)) = listener.accept() else { return };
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
            store.lock().unwrap().extend_from_slice(&head);
            let mut stream = stream;
            write!(stream, "{response}").unwrap();
        }
    });
    (address, received)
}

fn ok(body: &'static str) -> String {
    format!("HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len())
}

fn redirect(location: &str) -> String {
    format!("HTTP/1.1 302 Found\r\nLocation: {location}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
}

fn port(address: &str) -> i64 {
    address.rsplit(':').next().unwrap().parse().unwrap()
}

fn received(received: &Arc<Mutex<Vec<u8>>>) -> String {
    String::from_utf8_lossy(&received.lock().unwrap()).into_owned()
}

fn manual_job(proxy_port: i64, username: &str, password: &str) -> Job {
    let settings = ProxySettings { method: "Manual".into(), host: "127.0.0.1".into(), port: proxy_port, username: username.into(), password: password.into() };
    Job { proxy: Some(settings), ..Default::default() }
}

#[test]
fn request_goes_through_the_manual_proxy() {
    let (proxy_address, got) = serve(vec![ok("ok")]);
    let job = manual_job(port(&proxy_address), "user", "pass");
    // 192.0.2.1 is a documentation address: the proxy answers, so it is never reached.
    let response = sharex_uploaders::http::send(&job, Method::Post, "http://192.0.2.1:9/upload", &[], Body::None).unwrap();
    assert_eq!(response.status, 200);
    assert_eq!(response.text, "ok");
    let request = received(&got);
    // A request through an HTTP proxy carries the target in absolute form.
    assert!(request.starts_with("POST http://192.0.2.1:9/upload HTTP/1.1"), "{request}");
    assert!(request.to_ascii_lowercase().contains("proxy-authorization:"), "{request}");
    assert!(request.contains("basic dXNlcjpwYXNz"), "{request}");
}

#[test]
fn proxy_without_credentials_does_not_authenticate() {
    let (proxy_address, got) = serve(vec![ok("ok")]);
    let job = manual_job(port(&proxy_address), "", "");
    sharex_uploaders::http::send(&job, Method::Get, "http://192.0.2.1:9/x", &[], Body::None).unwrap();
    let request = received(&got);
    assert!(request.starts_with("GET http://192.0.2.1:9/x HTTP/1.1"), "{request}");
    assert!(!request.to_ascii_lowercase().contains("proxy-authorization"), "{request}");
}

#[test]
fn local_targets_bypass_the_proxy() {
    let (target, got_target) = serve(vec![ok("direct")]);
    let (proxy_address, got_proxy) = serve(vec![ok("should not happen")]);
    // `BypassOnLocal`: the proxy is configured, but a localhost target is reached directly.
    let job = manual_job(port(&proxy_address), "user", "pass");
    let response = sharex_uploaders::http::send(&job, Method::Get, &format!("{target}/x"), &[], Body::None).unwrap();
    assert_eq!(response.text, "direct");
    let request = received(&got_target);
    assert!(request.starts_with("GET /x HTTP/1.1"), "{request}");
    assert!(!request.to_ascii_lowercase().contains("proxy-authorization"), "{request}");
    assert_eq!(received(&got_proxy), "");
}

#[test]
fn redirect_hops_never_carry_the_proxy_authorization() {
    let (target, got_target) = serve(vec![ok("second")]);
    let (proxy_address, got_proxy) = serve(vec![redirect(&format!("{target}/hop"))]);
    let job = manual_job(port(&proxy_address), "user", "pass");
    let response = sharex_uploaders::http::send(&job, Method::Get, "http://192.0.2.1:9/first", &[], Body::None).unwrap();
    assert_eq!(response.status, 200);
    assert_eq!(response.text, "second");
    // The proxy got the first hop in absolute form, authenticated for itself.
    let first = received(&got_proxy);
    assert!(first.starts_with("GET http://192.0.2.1:9/first HTTP/1.1"), "{first}");
    assert!(first.contains("basic dXNlcjpwYXNz"), "{first}");
    // The redirect target is local, so the second hop left the proxy: it went direct, and the
    // request it received carries no proxy credentials.
    let second = received(&got_target);
    assert!(second.starts_with("GET /hop HTTP/1.1"), "{second}");
    assert!(!second.to_ascii_lowercase().contains("proxy-authorization"), "{second}");
}

#[test]
fn redirect_hops_between_http_targets_stay_authenticated() {
    // A proxy usually wants the credentials on every request, so each http hop carries them.
    let (proxy_address, got_proxy) = serve(vec![redirect("http://192.0.2.1:9/second"), ok("second")]);
    let job = manual_job(port(&proxy_address), "user", "pass");
    let response = sharex_uploaders::http::send(&job, Method::Get, "http://192.0.2.1:9/first", &[], Body::None).unwrap();
    assert_eq!(response.status, 200);
    assert_eq!(response.text, "second");
    let all = received(&got_proxy);
    assert!(all.starts_with("GET http://192.0.2.1:9/first HTTP/1.1"), "{all}");
    assert!(all.contains("GET http://192.0.2.1:9/second HTTP/1.1"), "{all}");
    assert_eq!(all.matches("basic dXNlcjpwYXNz").count(), 2, "{all}");
}

#[test]
fn redirect_hops_resolve_dot_segments() {
    let (proxy_address, got_proxy) = serve(vec![redirect("/a/./b/../hop"), ok("done")]);
    let job = manual_job(port(&proxy_address), "", "");
    let response = sharex_uploaders::http::send(&job, Method::Get, "http://192.0.2.1:9/first", &[], Body::None).unwrap();
    assert_eq!(response.text, "done");
    // The `.` and `..` segments are resolved, as the client's own redirects would resolve them.
    let all = received(&got_proxy);
    assert!(all.contains("GET http://192.0.2.1:9/a/hop HTTP/1.1"), "{all}");
    assert!(!all.contains(".."), "{all}");
}

#[test]
fn redirects_stop_when_the_job_is_cancelled() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let cancel = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let flag = cancel.clone();
    std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut line = String::new();
        let mut reader = BufReader::new(stream.try_clone().unwrap());
        while reader.read_line(&mut line).is_ok() && line != "\r\n" {
            line.clear();
        }
        // Cancel between the hops, before the redirect answer is on the wire.
        flag.store(true, std::sync::atomic::Ordering::SeqCst);
        let _ = write!(
            stream,
            "HTTP/1.1 302 Found\r\nLocation: http://192.0.2.1:9/second\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
        );
    });
    let job = manual_job(port(&address), "", "");
    let job = Job { cancel, ..job };
    let error = sharex_uploaders::http::send(&job, Method::Get, "http://192.0.2.1:9/first", &[], Body::None).unwrap_err();
    assert!(error.to_string().contains("cancelled"), "{error}");
}

#[test]
fn bracketed_ipv6_proxies_work() {
    let listener = TcpListener::bind("[::1]:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let got: Arc<Mutex<Vec<u8>>> = Arc::new(Mutex::new(Vec::new()));
    let store = got.clone();
    std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut reader = BufReader::new(stream.try_clone().unwrap());
        let mut head = Vec::new();
        loop {
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            head.extend_from_slice(line.as_bytes());
            if line == "\r\n" {
                break;
            }
        }
        *store.lock().unwrap() = head;
        let _ = write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok");
    });
    let settings = ProxySettings { method: "Manual".into(), host: "[::1]".into(), port: port as i64, username: "user".into(), password: "pass".into() };
    let job = Job { proxy: Some(settings), ..Default::default() };
    // ureq cannot carry an IPv6 address through its proxy URL parser; the agent resolves a
    // placeholder to the real address instead, so this goes through the proxy on [::1].
    let response = sharex_uploaders::http::send(&job, Method::Get, "http://192.0.2.1:9/x", &[], Body::None).unwrap();
    assert_eq!(response.text, "ok");
    let request = String::from_utf8_lossy(&got.lock().unwrap()).into_owned();
    assert!(request.contains("GET http://192.0.2.1:9/x HTTP/1.1"), "{request}");
    assert!(request.to_ascii_lowercase().contains("proxy-authorization:"), "{request}");
    assert!(request.contains("basic dXNlcjpwYXNz"), "{request}");
}
