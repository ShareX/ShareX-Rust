//! Helpers the integration test modules share: a local HTTP server that answers a fixed sequence of requests, a raw GET,
//! and a JSON comparison that names the first difference.

use serde_json::Value;
use std::io::{Read as _, Write as _};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::thread;

/// Serves one `(status, JSON body)` reply per connection, in order, and records each request it read.
pub fn serve_sequence(responses: Vec<(&'static str, &'static str)>) -> (String, Arc<Mutex<Vec<String>>>) {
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

/// Sends a plain GET to `url_str` (`http://host:port/path`) and returns the whole raw response.
pub fn http_get_raw(url_str: &str) -> String {
    let rest = url_str.strip_prefix("http://").unwrap();
    let (host_port, path) = rest.split_once('/').map(|(h, p)| (h, format!("/{p}"))).unwrap_or((rest, "/".into()));
    let mut stream = TcpStream::connect(host_port).unwrap();
    let req = format!("GET {path} HTTP/1.1\r\nHost: {host_port}\r\nConnection: close\r\n\r\n");
    stream.write_all(req.as_bytes()).unwrap();
    let mut out = String::new();
    stream.read_to_string(&mut out).unwrap();
    out
}

/// The first place `b` differs from `a`, as a JSON pointer and what changed there.
fn first_difference(path: &str, a: &Value, b: &Value) -> Option<String> {
    match (a, b) {
        (Value::Object(x), Value::Object(y)) => {
            for (k, v) in x {
                match y.get(k) {
                    None => return Some(format!("{path}/{k} was dropped")),
                    Some(w) => {
                        if let Some(d) = first_difference(&format!("{path}/{k}"), v, w) {
                            return Some(d);
                        }
                    }
                }
            }
            y.keys().find(|k| !x.contains_key(*k)).map(|k| format!("{path}/{k} was added"))
        }
        (Value::Array(x), Value::Array(y)) => {
            if x.len() != y.len() {
                return Some(format!("{path} has {} items, was {}", y.len(), x.len()));
            }
            x.iter().zip(y).enumerate().find_map(|(i, (v, w))| first_difference(&format!("{path}/{i}"), v, w))
        }
        _ => (a != b).then(|| format!("{path}: {a} became {b}")),
    }
}

/// Panics with the first difference when `written` is not `original`.
pub fn assert_same(name: &str, original: &Value, written: &Value) {
    if let Some(d) = first_difference("", original, written) {
        panic!("{name} does not round trip: {d}");
    }
}
