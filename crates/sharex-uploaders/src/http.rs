//! HTTP requests of the uploaders (`Uploader.SendRequest*`): bodies streamed with progress, multipart forms,
//! cancellation, and the error report ShareX shows when a request fails.

use crate::url;
use sharex_l10n::{tr, uploaders as s};
use std::io::{Cursor, Read};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Upload progress (`ProgressManager`).
#[derive(Clone, Copy, Debug, Default)]
pub struct Progress {
    pub position: u64,
    pub length: u64,
    /// Bytes per second.
    pub speed: f64,
    pub elapsed: Duration,
}

impl Progress {
    pub fn percentage(&self) -> f64 {
        if self.length == 0 { 0.0 } else { self.position as f64 * 100.0 / self.length as f64 }
    }

    /// The estimated time left.
    pub fn remaining(&self) -> Option<Duration> {
        (self.speed > 0.0).then(|| Duration::from_secs_f64((self.length.saturating_sub(self.position)) as f64 / self.speed))
    }
}

pub type ProgressFn = Arc<dyn Fn(Progress) + Send + Sync>;

/// What an upload reports to and is controlled by: progress, cancellation and the accumulated errors.
#[derive(Clone)]
pub struct Job {
    pub progress: Option<ProgressFn>,
    pub cancel: Arc<AtomicBool>,
    pub proxy: Option<String>,
}

impl Default for Job {
    fn default() -> Self {
        Self { progress: None, cancel: Arc::new(AtomicBool::new(false)), proxy: None }
    }
}

impl Job {
    pub fn is_cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }
}

/// `ResponseInfo`.
#[derive(Clone, Debug, Default)]
pub struct ResponseInfo {
    pub status: u16,
    pub status_text: String,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub text: String,
}

impl ResponseInfo {
    pub fn is_success(&self) -> bool {
        (200..300).contains(&self.status)
    }

    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v.as_str())
    }
}

/// A request body.
pub enum Body {
    None,
    Bytes(Vec<u8>, Option<String>),
    /// A file or data streamed with progress.
    Stream { data: Arc<[u8]>, content_type: Option<String> },
    Multipart(Multipart),
}

/// A `multipart/form-data` body: text fields and at most one file.
pub struct Multipart {
    pub boundary: String,
    pub fields: Vec<(String, String)>,
    pub file: Option<(String, String, Arc<[u8]>)>,
}

impl Multipart {
    pub fn new(fields: Vec<(String, String)>) -> Self {
        Self { boundary: format!("--------------------{:x}", fastrand::u64(..)), fields, file: None }
    }

    pub fn file(mut self, form_name: &str, file_name: &str, data: Arc<[u8]>) -> Self {
        self.file = Some((form_name.into(), file_name.into(), data));
        self
    }

    /// The parts before and after the file data.
    fn parts(&self) -> (Vec<u8>, Vec<u8>) {
        // Raw UTF-8 names like browsers send, quoted with `"` and `\` escaped.
        let quote = |v: &str| format!("\"{}\"", v.replace('\\', "\\\\").replace('"', "\\\"").replace('\r', "%0D").replace('\n', "%0A"));
        let mut head = String::new();
        for (k, v) in self.fields.iter().filter(|(k, _)| !k.is_empty()) {
            head.push_str(&format!("--{}\r\nContent-Disposition: form-data; name={}\r\n\r\n{v}\r\n", self.boundary, quote(k)));
        }
        let mut tail = String::new();
        if let Some((form, name, _)) = &self.file {
            head.push_str(&format!(
                "--{}\r\nContent-Disposition: form-data; name={}; filename={}\r\nContent-Type: {}\r\n\r\n",
                self.boundary,
                quote(form),
                quote(name),
                mime_type(name)
            ));
            tail.push_str("\r\n");
        }
        tail.push_str(&format!("--{}--\r\n", self.boundary));
        (head.into_bytes(), tail.into_bytes())
    }

    pub fn content_type(&self) -> String {
        format!("multipart/form-data; boundary={}", self.boundary)
    }
}

/// `MimeTypes.GetMimeTypeFromFileName`.
pub fn mime_type(file_name: &str) -> String {
    mime_guess::from_path(file_name).first_raw().unwrap_or("application/octet-stream").to_string()
}

/// A reader that reports progress and stops when the job is cancelled.
struct ProgressReader<R> {
    inner: R,
    job: Job,
    /// Only the file part counts toward progress.
    counted: (u64, u64),
    position: u64,
    progress: Progress,
    started: Instant,
    last_report: Instant,
}

impl<R: Read> Read for ProgressReader<R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if self.job.is_cancelled() {
            return Err(std::io::Error::new(std::io::ErrorKind::Interrupted, "cancelled"));
        }
        let n = self.inner.read(buf)?;
        let start = self.position;
        self.position += n as u64;
        let (from, to) = self.counted;
        let counted = self.position.min(to).saturating_sub(start.max(from));
        if counted > 0 {
            self.progress.position += counted;
            let now = Instant::now();
            self.progress.elapsed = now - self.started;
            let secs = self.progress.elapsed.as_secs_f64();
            if secs > 0.0 {
                self.progress.speed = self.progress.position as f64 / secs;
            }
            // Report at most every 100 ms, and at the end.
            if now - self.last_report >= Duration::from_millis(100) || self.progress.position >= self.progress.length {
                self.last_report = now;
                if let Some(f) = &self.job.progress {
                    f(self.progress);
                }
            }
        }
        Ok(n)
    }
}

/// HTTP methods (`HttpMethod`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Method {
    Get,
    Post,
    Put,
    Patch,
    Delete,
}

impl Method {
    pub fn as_str(self) -> &'static str {
        match self {
            Method::Get => "GET",
            Method::Post => "POST",
            Method::Put => "PUT",
            Method::Patch => "PATCH",
            Method::Delete => "DELETE",
        }
    }

    pub fn parse(s: &str) -> Method {
        match s.to_ascii_uppercase().as_str() {
            "GET" => Method::Get,
            "PUT" => Method::Put,
            "PATCH" => Method::Patch,
            "DELETE" => Method::Delete,
            _ => Method::Post,
        }
    }
}

fn agent(job: &Job) -> ureq::Agent {
    let mut builder = ureq::AgentBuilder::new().user_agent(&format!("ShareX/{}", sharex_core::settings::SHAREX_VERSION));
    if let Some(proxy) = job.proxy.as_deref().and_then(|p| ureq::Proxy::new(p).ok()) {
        builder = builder.proxy(proxy);
    }
    builder.build()
}

/// Sends a request. Returns the response, also for non-2xx statuses; `Err` only when no response came.
pub fn send(job: &Job, method: Method, url: &str, headers: &[(String, String)], body: Body) -> anyhow::Result<ResponseInfo> {
    let mut request = agent(job).request(method.as_str(), url);
    let mut cookie_header = None;
    for (k, v) in headers {
        if k.eq_ignore_ascii_case("cookie") {
            cookie_header = Some(v.clone());
        } else {
            request = request.set(k, v);
        }
    }
    if let Some(c) = cookie_header {
        request = request.set("Cookie", &c);
    }
    let make = |inner: Box<dyn Read + Send>, length: u64, counted: (u64, u64)| ProgressReader {
        inner,
        job: job.clone(),
        counted,
        position: 0,
        progress: Progress { length: counted.1 - counted.0, ..Default::default() },
        started: Instant::now(),
        last_report: Instant::now() - Duration::from_secs(1),
    }
    .take(length);
    let result = match body {
        Body::None => request.call(),
        Body::Bytes(bytes, content_type) => {
            if let Some(ct) = content_type {
                request = request.set("Content-Type", &ct);
            }
            request.send_bytes(&bytes)
        }
        Body::Stream { data, content_type } => {
            if let Some(ct) = content_type {
                request = request.set("Content-Type", &ct);
            }
            let len = data.len() as u64;
            request = request.set("Content-Length", &len.to_string());
            request.send(make(Box::new(Cursor::new(data)), len, (0, len)))
        }
        Body::Multipart(form) => {
            let (head, tail) = form.parts();
            let data: Arc<[u8]> = form.file.as_ref().map(|(_, _, d)| d.clone()).unwrap_or_else(|| Arc::from(Vec::new()));
            let (h, d, t) = (head.len() as u64, data.len() as u64, tail.len() as u64);
            request = request.set("Content-Type", &form.content_type()).set("Content-Length", &(h + d + t).to_string());
            let reader = Cursor::new(head).chain(Cursor::new(data)).chain(Cursor::new(tail));
            request.send(make(Box::new(reader), h + d + t, (h, h + d)))
        }
    };
    let response = match result {
        Ok(r) => r,
        Err(ureq::Error::Status(_, r)) => r,
        Err(e) => {
            if job.is_cancelled() {
                anyhow::bail!("cancelled");
            }
            return Err(e.into());
        }
    };
    let info = ResponseInfo {
        status: response.status(),
        status_text: response.status_text().to_string(),
        url: response.get_url().to_string(),
        headers: response.headers_names().iter().filter_map(|n| response.header(n).map(|v| (n.clone(), v.to_string()))).collect(),
        text: String::new(),
    };
    let mut text = String::new();
    response.into_reader().take(64 * 1024 * 1024).read_to_string(&mut text)?;
    Ok(ResponseInfo { text, ..info })
}

/// `WebHelpers.GetFileNameFromWebServerAsync`: the `filename="..."` of a HEAD response's `Content-Disposition`.
pub fn file_name_from_server(job: &Job, url: &str) -> Option<String> {
    let response = match agent(job).head(url).call() {
        Ok(r) => r,
        Err(ureq::Error::Status(_, r)) => r,
        Err(_) => return None,
    };
    content_disposition_file_name(response.header("Content-Disposition")?)
}

fn content_disposition_file_name(header: &str) -> Option<String> {
    const MARKER: &str = "filename=\"";
    let start = header.to_ascii_lowercase().find(MARKER)? + MARKER.len();
    let rest = &header[start..];
    let name = &rest[..rest.find('"')?];
    (!name.is_empty()).then(|| name.to_string())
}

/// `WebHelpers.DownloadFileAsync`: downloads `url` into `path` with progress, stopping when the job is cancelled.
/// A failed download leaves no file behind.
pub fn download_file(job: &Job, url: &str, path: &std::path::Path) -> anyhow::Result<()> {
    let response = match agent(job).get(url).call() {
        Ok(r) => r,
        Err(ureq::Error::Status(code, r)) => anyhow::bail!("Response status code does not indicate success: {code} ({}).", r.status_text()),
        Err(e) => return Err(e.into()),
    };
    let length = response.header("Content-Length").and_then(|v| v.parse::<u64>().ok()).unwrap_or(0);
    let mut reader = ProgressReader {
        inner: response.into_reader(),
        job: job.clone(),
        counted: (0, if length > 0 { length } else { u64::MAX }),
        position: 0,
        progress: Progress { length, ..Default::default() },
        started: Instant::now(),
        last_report: Instant::now() - Duration::from_secs(1),
    };
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let result = std::fs::File::create(path).and_then(|mut file| std::io::copy(&mut reader, &mut file));
    if let Err(e) = result {
        let _ = std::fs::remove_file(path);
        if job.is_cancelled() {
            anyhow::bail!("cancelled");
        }
        return Err(e.into());
    }
    Ok(())
}

/// The error report of a failed request (`ProcessError`).
pub fn error_report(error: &str, request_url: &str, response: Option<&ResponseInfo>) -> String {
    let mut out = format!("{}\n{error}\n", tr(s::Uploader_Error_message));
    if !request_url.is_empty() {
        out.push_str(&format!("\n{}\n{request_url}\n", tr(s::Uploader_Request_URL)));
    }
    if let Some(r) = response {
        out.push_str(&format!("\n{}:\n({}) {}\n", tr(s::ResponseWindow_Status_code), r.status, r.status_text));
        if !r.url.is_empty() && r.url != request_url {
            out.push_str(&format!("\n{}:\n{}\n", tr(s::ResponseWindow_Response_URL), r.url));
        }
        if !r.headers.is_empty() {
            out.push_str(&format!("\n{}:\n", tr(s::ResponseWindow_Headers)));
            for (k, v) in &r.headers {
                out.push_str(&format!("{k}: {v}\n"));
            }
        }
        out.push_str(&format!("\n{}:\n{}\n", tr(s::ResponseWindow_Response_text), r.text));
    }
    out
}

/// Sends a request and turns non-2xx responses and failures into an error report in `errors`; the response
/// comes back either way when there was one.
pub fn request(job: &Job, errors: &mut Vec<String>, method: Method, url: &str, headers: &[(String, String)], body: Body) -> Option<ResponseInfo> {
    match send(job, method, url, headers, body) {
        Ok(r) if r.is_success() => Some(r),
        Ok(r) => {
            let message = format!("Response status code does not indicate success: {} ({}).", r.status, r.status_text);
            errors.push(error_report(&message, url, Some(&r)));
            log::warn!("upload error: {} {}", r.status, url::remove_query(url));
            Some(r)
        }
        Err(e) => {
            if !job.is_cancelled() {
                errors.push(error_report(&e.to_string(), url, None));
            }
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn multipart_layout() {
        let form = Multipart::new(vec![("a".into(), "1".into())]).file("files[]", "x \"y\".png", Arc::from(b"DATA".to_vec()));
        let (head, tail) = form.parts();
        let head = String::from_utf8(head).unwrap();
        assert!(head.contains("name=\"a\"\r\n\r\n1\r\n"));
        assert!(head.contains("name=\"files[]\"; filename=\"x \\\"y\\\".png\"\r\nContent-Type: image/png\r\n\r\n"));
        assert_eq!(String::from_utf8(tail).unwrap(), format!("\r\n--{}--\r\n", form.boundary));
    }

    #[test]
    fn content_disposition() {
        assert_eq!(content_disposition_file_name("attachment; filename=\"report.pdf\"").as_deref(), Some("report.pdf"));
        assert_eq!(content_disposition_file_name("attachment; FileName=\"a b.png\"; size=3").as_deref(), Some("a b.png"));
        assert_eq!(content_disposition_file_name("inline"), None);
        assert_eq!(content_disposition_file_name("attachment; filename=\"\""), None);
    }
}
