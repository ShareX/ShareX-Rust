//! HTTP requests of the uploaders (`Uploader.SendRequest*`): bodies streamed with progress, multipart forms,
//! cancellation, and the error report ShareX shows when a request fails.

use crate::url;
use base64::Engine;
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
    /// The proxy the job's requests go through (`ProxyInfo`), decided per request.
    pub proxy: Option<ProxySettings>,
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

/// `ProxyInfo` (`ProxySettings.*` in `ApplicationConfig`): the settings a job resolves its proxy
/// from, request by request. `method` is `ProxyMethod` as it is serialized: "None", "Manual" or
/// "Automatic".
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProxySettings {
    pub method: String,
    pub host: String,
    pub port: i64,
    pub username: String,
    pub password: String,
}

impl ProxySettings {
    /// `ProxyInfo.GetWebProxy` for one request URL: the proxy it goes through, or `None` to go
    /// direct. Manual needs a host and a port (`IsValidProxy`); automatic takes the proxy the
    /// environment names for the target's scheme and applies the settings' credentials to it; the
    /// none method goes direct. `WebProxy`'s `BypassOnLocal` covers local targets first, whatever
    /// the method.
    pub fn url_for(&self, target: &str) -> Option<String> {
        if bypass_on_local(url_host(target)) {
            return None;
        }
        match self.method.as_str() {
            "None" => None,
            "Automatic" => self.automatic_from(system_env_proxy(is_https(target)).as_deref(), target),
            // A missing method is the legacy default: `ProxyInfo()` starts as Manual, and the
            // settings window shows Manual for anything it does not recognize.
            _ => self.manual_url(),
        }
    }

    /// `IsValidProxy` and `WebProxy("host:port", credentials)`: manual needs both a host and a
    /// port, and an IPv6 host is bracketed as a proxy URL writes it. A username without a password
    /// still authenticates (`NetworkCredential`).
    fn manual_url(&self) -> Option<String> {
        if self.host.is_empty() || !(1..=65535).contains(&self.port) {
            return None;
        }
        let credentials = if self.username.is_empty() && self.password.is_empty() {
            None
        } else {
            Some((self.username.as_str(), self.password.as_str()))
        };
        Some(build_proxy_url("http", credentials, &self.host, Some(self.port as u16)))
    }

    /// The automatic method (`GetDefaultWebProxy` then `GetWebProxy`): legacy takes the system
    /// proxy's host and port and applies the settings' Username and Password to them, so the same
    /// happens to the proxy the environment names. The environment's own credentials are kept when
    /// the settings have none, percent-decoded as a URL writes them.
    fn automatic_from(&self, from_env: Option<&str>, target: &str) -> Option<String> {
        let from_env = from_env?;
        if no_proxy_bypasses(url_host(target)) {
            return None;
        }
        let Some((scheme, host, port, credentials)) = parse_proxy_url(from_env) else {
            log::warn!("upload proxy ignored: the environment's proxy URL is malformed, uploading direct");
            return None;
        };
        let scheme = scheme.as_deref().unwrap_or("http");
        let credentials = if !self.username.is_empty() || !self.password.is_empty() {
            Some((self.username.as_str(), self.password.as_str()))
        } else {
            credentials.as_ref().map(|(u, p)| (u.as_str(), p.as_str()))
        };
        Some(build_proxy_url(scheme, credentials, &host, port))
    }
}

/// The automatic method's system proxy (`ProxyInfo.GetDefaultWebProxy`): the proxy the environment
/// names for the target's scheme — `HTTPS_PROXY` or `HTTP_PROXY` first, then `ALL_PROXY`, either
/// case. The Windows and macOS system proxy settings are deliberately not read: that is a recorded
/// gap (GitHub issue #136), and the environment is the system source for now.
fn system_env_proxy(https: bool) -> Option<String> {
    env_proxy_names(https).into_iter().find_map(|name| std::env::var(name).ok().filter(|p| !p.is_empty()))
}

fn env_proxy_names(https: bool) -> [&'static str; 4] {
    if https {
        ["HTTPS_PROXY", "https_proxy", "ALL_PROXY", "all_proxy"]
    } else {
        ["HTTP_PROXY", "http_proxy", "ALL_PROXY", "all_proxy"]
    }
}

/// `NO_PROXY`/`no_proxy`: whether the list sends the target direct.
fn no_proxy_bypasses(host: &str) -> bool {
    let list = ["NO_PROXY", "no_proxy"].into_iter().find_map(|name| std::env::var(name).ok());
    no_proxy_list_bypasses(list.as_deref().unwrap_or(""), host)
}

/// A NO_PROXY list: `*` covers everything, an entry covers its own host and every domain under it.
fn no_proxy_list_bypasses(list: &str, host: &str) -> bool {
    let host = host.to_ascii_lowercase();
    list.split(',').any(|entry| {
        let entry = entry.trim().trim_start_matches('.').to_ascii_lowercase();
        entry == "*" || (!entry.is_empty() && (host == entry || host.ends_with(&format!(".{entry}"))))
    })
}

/// `WebProxy`'s `BypassOnLocal`: localhost, single-label hosts (no dot, `::1` included) and the
/// 127.0.0.0/8 loopback range are reached directly, never through the proxy.
fn bypass_on_local(host: &str) -> bool {
    !host.contains('.') || host.strip_prefix("127.").is_some()
}

/// The host of a request URL: after the scheme and the userinfo, without port or brackets.
fn url_host(url: &str) -> &str {
    let rest = match url.split_once("://") {
        Some((_, rest)) => rest,
        None => url,
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    let authority = match authority.rsplit_once('@') {
        Some((_, host)) => host,
        None => authority,
    };
    if let Some(inner) = authority.strip_prefix('[') {
        return inner.split(']').next().unwrap_or(inner);
    }
    authority.split(':').next().unwrap_or(authority)
}

/// An IPv6 host as a proxy URL writes it: `2001:db8::1` becomes `[2001:db8::1]`, brackets already
/// there stay, names and IPv4 addresses pass through.
fn bracket_ipv6(host: &str) -> String {
    let inner = host.strip_prefix('[').and_then(|h| h.strip_suffix(']')).unwrap_or(host);
    if inner.contains(':') { format!("[{inner}]") } else { host.to_string() }
}

/// A proxy URL from its parts: the host bracketed when IPv6, the port only when the URL has one
/// (the HTTP client defaults it by scheme) and the credentials when there are any.
fn build_proxy_url(scheme: &str, credentials: Option<(&str, &str)>, host: &str, port: Option<u16>) -> String {
    let host = bracket_ipv6(host);
    let credentials = credentials.map(|(u, p)| format!("{u}:{p}@")).unwrap_or_default();
    match port {
        Some(port) => format!("{scheme}://{credentials}{host}:{port}"),
        None => format!("{scheme}://{credentials}{host}"),
    }
}

/// A proxy URL as its parts: scheme, host, port and percent-decoded credentials. An IPv6 host
/// carries no brackets here, and credentials without a password are dropped (the HTTP client
/// rejects them whole).
type ProxyUrlParts = (Option<String>, String, Option<u16>, Option<(String, String)>);

fn parse_proxy_url(url: &str) -> Option<ProxyUrlParts> {
    let url = url.trim().trim_end_matches('/');
    let (scheme, rest) = match url.split_once("://") {
        Some((scheme, rest)) => (Some(scheme.to_string()), rest),
        None => (None, url),
    };
    let rest = rest.split(['/', '?', '#']).next().unwrap_or("");
    let (credentials, host_part) = match rest.rsplit_once('@') {
        Some((credentials, host_part)) => (credentials.split_once(':').map(|(u, p)| (percent_decode(u), percent_decode(p))), host_part),
        None => (None, rest),
    };
    let (host, port) = if let Some(inner) = host_part.strip_prefix('[') {
        let (host, after) = inner.split_once(']')?;
        (host, after.strip_prefix(':').and_then(|p| p.parse().ok()))
    } else if host_part.matches(':').count() > 1 {
        // An IPv6 host without brackets: there is no port to tell apart from the address.
        (host_part, None)
    } else {
        match host_part.rsplit_once(':') {
            Some((host, port)) => (host, port.parse().ok()),
            None => (host_part, None),
        }
    };
    if host.is_empty() {
        return None;
    }
    Some((scheme, host.to_string(), port, credentials))
}

/// Percent-decoding for the userinfo of a URL (`%40` for `@`); `+` stays literal there.
fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() && let Ok(b) = u8::from_str_radix(&text[i + 1..i + 3], 16) {
            out.push(b);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// A redirect target: `Location` resolved against the URL it came from, as far as real redirect
/// headers go. Absolute URLs pass, `//host` keeps the scheme, `/path` joins the authority, a query
/// joins the path and a fragment is dropped; anything else replaces the last path segment.
fn resolve_location(current: &str, location: &str) -> String {
    let location = location.trim();
    if let Some((scheme, _)) = location.split_once("://")
        && !scheme.is_empty()
        && scheme.chars().all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c))
    {
        return location.to_string();
    }
    let (scheme, rest) = current.split_once("://").unwrap_or(("", current));
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    let path = rest.strip_prefix(authority).unwrap_or("").split(['?', '#']).next().unwrap_or("");
    if let Some(host) = location.strip_prefix("//") {
        return format!("{scheme}://{host}");
    }
    if let Some(absolute) = location.strip_prefix('/') {
        return format!("{scheme}://{authority}/{absolute}");
    }
    if let Some(query) = location.strip_prefix('?') {
        return format!("{scheme}://{authority}{path}?{query}");
    }
    if location.is_empty() || location.starts_with('#') {
        return format!("{scheme}://{authority}{path}");
    }
    let directory = match path.rfind('/') {
        Some(i) => &path[..=i],
        None => "/",
    };
    format!("{scheme}://{authority}{directory}{location}")
}

/// `Proxy-Authorization` for a proxy URL that carries credentials: `basic` over `user:password`.
/// ureq sends this itself when it tunnels https through the proxy, but not for plain http requests,
/// so `send` adds it there (`WebProxy` credentials cover both). Socks proxies authenticate in their
/// handshake, not with a header, so they give `None`.
fn proxy_authorization(proxy: &str) -> Option<String> {
    let (rest, is_http) = match proxy.split_once("://") {
        Some((scheme, rest)) => (rest, scheme.eq_ignore_ascii_case("http")),
        None => (proxy, true),
    };
    if !is_http {
        return None;
    }
    let (credentials, _) = rest.rsplit_once('@')?;
    let (user, password) = credentials.split_once(':')?;
    Some(format!("basic {}", base64::engine::general_purpose::STANDARD.encode(format!("{user}:{password}"))))
}

/// The proxy as the HTTP client takes it, or a logged warning and `None` when it cannot: ureq's
/// URL parser splits host and port at the first colon, so an IPv6 address would come out mangled
/// and the request would fail on a nonsense host (2.12 has no way to hand one over), and it rejects
/// schemes it does not speak, an `https://` proxy for example. The proxy URL is never logged: it
/// can carry credentials.
fn client_proxy(proxy_url: &str) -> Option<ureq::Proxy> {
    if parse_proxy_url(proxy_url).is_some_and(|(_, host, _, _)| host.contains(':')) {
        log::warn!("upload proxy ignored: the HTTP client cannot use an IPv6 proxy, uploading direct");
        return None;
    }
    match ureq::Proxy::new(proxy_url) {
        Ok(proxy) => Some(proxy),
        Err(e) => {
            log::warn!("upload proxy ignored: {e}, uploading direct");
            None
        }
    }
}

fn is_http(url: &str) -> bool {
    url.len() >= 7 && url[..7].eq_ignore_ascii_case("http://")
}

fn is_https(url: &str) -> bool {
    url.len() >= 8 && url[..8].eq_ignore_ascii_case("https://")
}

fn agent(proxy_url: Option<&str>, follow: bool) -> ureq::Agent {
    let mut builder = ureq::AgentBuilder::new().user_agent(&format!("ShareX/{}", sharex_core::settings::SHAREX_VERSION));
    if !follow {
        // `send` follows the redirect chain itself when a proxy is configured.
        builder = builder.redirects(0);
    }
    if let Some(proxy_url) = proxy_url.and_then(client_proxy) {
        builder = builder.proxy(proxy_url);
    }
    builder.build()
}

/// Sends a request. Returns the response, also for non-2xx statuses; `Err` only when no response came.
/// With a proxy configured the redirect chain is followed here, one request at a time: ureq keeps
/// both its one proxy and the request headers across redirects, and the proxy decision
/// (`BypassOnLocal`, the automatic method's scheme-based variable, `NO_PROXY`) has to be made per
/// request URL. Without one, ureq's own redirect following is used as-is.
pub fn send(job: &Job, method: Method, url: &str, headers: &[(String, String)], body: Body) -> anyhow::Result<ResponseInfo> {
    if job.proxy.is_none() {
        return send_once(job, method, url, headers, body, true);
    }
    // Headers ureq itself drops on a redirect hop: cookies and credentials go to the host they
    // were meant for, and the next request's length is not this one's.
    let stripped: Vec<(String, String)> = headers
        .iter()
        .filter(|(k, _)| !k.eq_ignore_ascii_case("cookie") && !k.eq_ignore_ascii_case("authorization") && !k.eq_ignore_ascii_case("content-length"))
        .cloned()
        .collect();
    let mut current = url.to_string();
    let mut method = method;
    let mut body = body;
    let mut hop_headers = headers;
    let mut info = send_once(job, method, &current, hop_headers, body, false)?;
    for _ in 0..10 {
        if !(300..399).contains(&info.status) {
            break;
        }
        let Some(location) = info.header("location") else { break };
        // curl's rules, which ureq's own loop follows too: 301/302/303 become GET, 307/308 keep
        // only the methods that carry no body, and the body is dropped either way, never resent.
        let next = match info.status {
            301..=303 => Method::Get,
            307 | 308 if method == Method::Get => Method::Get,
            _ => break,
        };
        current = resolve_location(&current, location);
        method = next;
        hop_headers = &stripped;
        body = Body::None;
        info = send_once(job, method, &current, hop_headers, body, false)?;
    }
    Ok(info)
}

fn send_once(job: &Job, method: Method, url: &str, headers: &[(String, String)], body: Body, follow: bool) -> anyhow::Result<ResponseInfo> {
    let proxy_url = job.proxy.as_ref().and_then(|p| p.url_for(url));
    let mut request = agent(proxy_url.as_deref(), follow).request(method.as_str(), url);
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
    // ureq authenticates to an http proxy itself only when tunneling https; a plain http request
    // through it needs the header on the request (`WebProxy` credentials cover both). It goes on
    // this hop only — `send` follows the redirect chain, so a later hop never carries another
    // hop's proxy credentials to its target.
    if is_http(url) && let Some(auth) = proxy_url.as_deref().and_then(proxy_authorization) {
        request = request.set("Proxy-Authorization", &auth);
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
    fn proxy_settings_none_or_invalid_go_direct() {
        let none = ProxySettings { method: "None".into(), host: "proxy.local".into(), port: 8080, ..Default::default() };
        assert_eq!(none.url_for("https://example.com/x"), None);
        // `IsValidProxy`: manual needs both a host and a port.
        for (host, port) in [("", 8080), ("proxy.local", 0), ("proxy.local", -1), ("proxy.local", 65536)] {
            let settings = ProxySettings { method: "Manual".into(), host: host.into(), port, ..Default::default() };
            assert_eq!(settings.url_for("https://example.com/x"), None, "{host}:{port}");
        }
    }

    #[test]
    fn proxy_settings_missing_method_is_manual() {
        // A missing method is the legacy default: `ProxyInfo()` starts as Manual, and the settings
        // window shows Manual for anything it does not recognize.
        for method in ["", "Manual", "Unrecognized"] {
            let settings = ProxySettings { method: method.into(), host: "proxy.local".into(), port: 8080, username: "user".into(), password: "pass".into() };
            assert_eq!(settings.url_for("https://example.com/x").as_deref(), Some("http://user:pass@proxy.local:8080"), "{method}");
        }
    }

    #[test]
    fn proxy_settings_manual() {
        let settings = ProxySettings { method: "Manual".into(), host: "proxy.local".into(), port: 8080, ..Default::default() };
        assert_eq!(settings.url_for("http://example.com/x").as_deref(), Some("http://proxy.local:8080"));
        // A username alone still authenticates, as `NetworkCredential` does.
        let settings = ProxySettings { method: "Manual".into(), host: "proxy.local".into(), port: 8080, username: "user".into(), ..Default::default() };
        assert_eq!(settings.url_for("http://example.com/x").as_deref(), Some("http://user:@proxy.local:8080"));
        // IPv6 hosts, brackets or not, are bracketed as a proxy URL writes them.
        for (host, url) in [("::1", "http://[::1]:8080"), ("2001:db8::1", "http://[2001:db8::1]:8080"), ("[2001:db8::1]", "http://[2001:db8::1]:8080")] {
            let settings = ProxySettings { method: "Manual".into(), host: host.into(), port: 8080, ..Default::default() };
            assert_eq!(settings.url_for("http://example.com/x").as_deref(), Some(url), "{host}");
        }
        // What comes out must be a proxy ureq accepts, credentials included.
        let url = settings.url_for("http://example.com/x").unwrap();
        ureq::Proxy::new(&url).unwrap();
    }

    #[test]
    fn proxy_settings_bypass_local_targets() {
        // `WebProxy`'s `BypassOnLocal`: localhost, loopback, and single-label hosts go direct.
        let settings = ProxySettings { method: "Manual".into(), host: "proxy.local".into(), port: 8080, ..Default::default() };
        for target in ["http://localhost/x", "http://LOCALHOST:8080/x", "http://127.0.0.1/x", "http://127.55.0.9/x", "http://[::1]/x", "http://intranet/x"] {
            assert_eq!(settings.url_for(target), None, "{target}");
        }
        assert_eq!(settings.url_for("http://10.0.0.1/x").as_deref(), Some("http://proxy.local:8080"));
        assert_eq!(settings.url_for("http://api.example.com/x").as_deref(), Some("http://proxy.local:8080"));
    }

    #[test]
    fn proxy_settings_automatic_applies_the_settings_credentials() {
        // Legacy takes the system proxy's host and port and applies the settings' credentials to it.
        let settings = ProxySettings { method: "Automatic".into(), username: "user".into(), password: "pass".into(), ..Default::default() };
        assert_eq!(settings.automatic_from(Some("http://env:3128"), "https://example.com/x").as_deref(), Some("http://user:pass@env:3128"));
        // Without settings credentials the environment's own are kept, percent-decoded.
        let settings = ProxySettings { method: "Automatic".into(), ..Default::default() };
        assert_eq!(settings.automatic_from(Some("http://u%40x:p%40ss@env:3128"), "https://example.com/x").as_deref(), Some("http://u@x:p@ss@env:3128"));
        assert_eq!(settings.automatic_from(Some("env:3128"), "https://example.com/x").as_deref(), Some("http://env:3128"));
        // No system proxy, and the URL the environment gave can be unusable.
        assert_eq!(settings.automatic_from(None, "https://example.com/x"), None);
        assert_eq!(settings.automatic_from(Some("http://[2001:db8::1]:3128"), "https://example.com/x").as_deref(), Some("http://[2001:db8::1]:3128"));
    }

    #[test]
    fn proxy_settings_automatic_environment_variables_by_scheme() {
        assert_eq!(env_proxy_names(true), ["HTTPS_PROXY", "https_proxy", "ALL_PROXY", "all_proxy"]);
        assert_eq!(env_proxy_names(false), ["HTTP_PROXY", "http_proxy", "ALL_PROXY", "all_proxy"]);
    }

    #[test]
    fn no_proxy_lists() {
        assert!(no_proxy_list_bypasses("*", "example.com"));
        assert!(no_proxy_list_bypasses("example.com,other.com", "example.com"));
        // An entry covers its subdomains, and the list is case-insensitive.
        assert!(no_proxy_list_bypasses(".example.com", "a.example.com"));
        assert!(no_proxy_list_bypasses("example.com", "A.Example.Com"));
        assert!(!no_proxy_list_bypasses("example.com", "notexample.com"));
        assert!(!no_proxy_list_bypasses("", "example.com"));
    }

    #[test]
    fn proxy_authorization_covers_http_only() {
        assert_eq!(proxy_authorization("http://user:pass@proxy:8080").as_deref(), Some("basic dXNlcjpwYXNz"));
        // Without a scheme ureq treats the proxy as http, and a username alone still authenticates.
        assert_eq!(proxy_authorization("user:pass@proxy:8080").as_deref(), Some("basic dXNlcjpwYXNz"));
        assert_eq!(proxy_authorization("http://user:@[2001:db8::1]:8080").as_deref(), Some("basic dXNlcjo="));
        // No credentials to send, and socks proxies authenticate in their handshake instead.
        assert_eq!(proxy_authorization("http://proxy:8080"), None);
        assert_eq!(proxy_authorization("socks5://user:pass@proxy:1080"), None);
    }

    #[test]
    fn client_proxy_rejects_what_it_cannot_use() {
        assert!(client_proxy("http://proxy.local:8080").is_some());
        assert!(client_proxy("http://user:pass@proxy.local:8080").is_some());
        // ureq speaks http and socks proxies; an https:// one it rejects outright.
        assert!(client_proxy("https://proxy.local:8080").is_none());
        // Its URL parser splits host and port at the first colon: an IPv6 address would come out
        // mangled, so it is never handed over.
        assert!(client_proxy("http://[2001:db8::1]:3128").is_none());
    }

    #[test]
    fn redirect_locations() {
        // Absolute, protocol-relative, absolute path, query, fragment and relative segment.
        assert_eq!(resolve_location("http://a.b/x/y?z=1", "https://c.d/e"), "https://c.d/e");
        assert_eq!(resolve_location("http://a.b/x/y", "//c.d/e"), "http://c.d/e");
        assert_eq!(resolve_location("http://a.b/x/y", "/e/f"), "http://a.b/e/f");
        assert_eq!(resolve_location("http://a.b/x/y", "?q=2"), "http://a.b/x/y?q=2");
        assert_eq!(resolve_location("http://a.b/x/y", "#f"), "http://a.b/x/y");
        assert_eq!(resolve_location("http://a.b/x/y", "z"), "http://a.b/x/z");
        assert_eq!(resolve_location("http://a.b", "z"), "http://a.b/z");
    }
}
