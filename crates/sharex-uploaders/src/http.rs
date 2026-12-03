//! HTTP requests of the uploaders (`Uploader.SendRequest*`): bodies streamed with progress, multipart forms,
//! cancellation, and the error report ShareX shows when a request fails.

use crate::url;
use base64::Engine;
use sharex_l10n::{tr, uploaders as s};
use std::io::{Cursor, Read};
use std::net::ToSocketAddrs;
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
        // `(double)Position / Length * 100`, in that order: 29 of 100 is 28.999999999999996, shown as 28%.
        if self.length == 0 { 0.0 } else { self.position as f64 / self.length as f64 * 100.0 }
    }

    /// The estimated time left.
    pub fn remaining(&self) -> Option<Duration> {
        (self.speed > 0.0).then(|| Duration::from_secs_f64((self.length.saturating_sub(self.position)) as f64 / self.speed))
    }
}

pub type ProgressFn = Arc<dyn Fn(Progress) + Send + Sync>;

/// What an uploader calls with the URL a file will have, before it sends it (`EarlyURLCopyRequested`).
pub type EarlyUrlFn = Arc<dyn Fn(&str) + Send + Sync>;

/// What an upload reports to and is controlled by: progress, cancellation and the accumulated errors.
#[derive(Clone)]
pub struct Job {
    pub progress: Option<ProgressFn>,
    pub cancel: Arc<AtomicBool>,
    /// The proxy the job's requests go through (`ProxyInfo`), decided per request.
    pub proxy: Option<ProxySettings>,
    /// The known hosts file SFTP trusts host keys through (`<settings folder>/SftpKnownHosts`), set by the app. None
    /// refuses SFTP, as a key that cannot be remembered is never accepted.
    pub known_hosts: Option<std::path::PathBuf>,
    /// Told the URL as soon as an uploader that knows it beforehand has it (S3, Azure, Google Cloud Storage, FTP and
    /// SFTP), for "Early copy URL".
    pub early_url: Option<EarlyUrlFn>,
}

impl Default for Job {
    fn default() -> Self {
        Self { progress: None, cancel: Arc::new(AtomicBool::new(false)), proxy: None, known_hosts: None, early_url: None }
    }
}

impl Job {
    pub fn is_cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }

    /// `OnEarlyURLCopyRequested`: hands a non-empty `url` to [`Job::early_url`].
    pub fn early_url_known(&self, url: &str) {
        if let Some(f) = self.early_url.as_ref().filter(|_| !url.is_empty()) {
            f(url);
        }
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
    pub bytes: Vec<u8>,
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
    /// One range of a larger upload (`SendRequestFileRangeAsync`): `data` is the bytes from `position` of a file
    /// `total` bytes long, and its progress runs on from `position` against `total`, not from 0 to 100% per range.
    StreamRange { data: Arc<[u8]>, content_type: Option<String>, position: u64, total: u64 },
    Multipart(Multipart),
    /// A `multipart/related` body with a JSON metadata part followed by a file part.
    MultipartRelated {
        boundary: String,
        metadata_json: String,
        data: Arc<[u8]>,
        file_content_type: String,
    },
}

impl Body {
    /// Builds a `multipart/related` body (`CreateRelatedMultipartContent`) for JSON metadata + file bytes.
    pub fn multipart_related(metadata_json: impl Into<String>, file_name: &str, data: Arc<[u8]>) -> Self {
        Self::MultipartRelated {
            boundary: format!("--------------------{:x}", fastrand::u64(..)),
            metadata_json: metadata_json.into(),
            data,
            file_content_type: mime_type(file_name),
        }
    }
}

fn multipart_related_parts(boundary: &str, metadata_json: &str, file_content_type: &str) -> (Vec<u8>, Vec<u8>) {
    let ct = if file_content_type.is_empty() { "application/octet-stream" } else { file_content_type };
    let head = format!(
        "--{boundary}\r\nContent-Type: application/json; charset=UTF-8\r\n\r\n{metadata_json}\r\n--{boundary}\r\nContent-Type: {ct}\r\n\r\n"
    );
    let tail = format!("\r\n--{boundary}--\r\n");
    (head.into_bytes(), tail.into_bytes())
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

/// `ProgressManager`: the upload position, and a speed that is the average of the last ten samples, each the bytes sent
/// over more than 250 ms. An upload that ends within its first 250 ms has no speed. The time to every update is passed
/// in, so the sampling is tested without a clock.
#[derive(Clone, Debug)]
pub(crate) struct ProgressManager {
    position: u64,
    length: u64,
    speed: f64,
    started: Instant,
    /// `startTimer` stops when the position reaches the length.
    stopped: Option<Duration>,
    /// `smoothTimer` and `speedTest`: when the current sample started and the bytes sent since.
    sample_started: Instant,
    sample_bytes: u64,
    /// `FixedSizedQueue<double>(10)`.
    samples: std::collections::VecDeque<f64>,
}

impl ProgressManager {
    /// `smoothTime`.
    const SAMPLE_TIME: Duration = Duration::from_millis(250);
    const AVERAGED_SAMPLES: usize = 10;

    pub(crate) fn new(length: u64, now: Instant) -> Self {
        Self::starting_at(length, 0, now)
    }

    /// `new ProgressManager(length, position)`: an upload that starts at `position`.
    pub(crate) fn starting_at(length: u64, position: u64, now: Instant) -> Self {
        Self {
            position,
            length,
            speed: 0.0,
            started: now,
            stopped: None,
            sample_started: now,
            sample_bytes: 0,
            samples: std::collections::VecDeque::with_capacity(Self::AVERAGED_SAMPLES),
        }
    }

    /// `UpdateProgress`: whether to report the progress, which is when the upload reaches its length and when a sample
    /// ends (`ElapsedMilliseconds > smoothTime`, in whole milliseconds).
    pub(crate) fn update(&mut self, bytes: u64, now: Instant) -> bool {
        self.position += bytes;
        self.sample_bytes += bytes;
        if self.position >= self.length {
            self.position = self.length;
            self.stopped.get_or_insert(now - self.started);
            return true;
        }
        let sample = now - self.sample_started;
        if sample.as_millis() > Self::SAMPLE_TIME.as_millis() {
            if self.samples.len() == Self::AVERAGED_SAMPLES {
                self.samples.pop_front();
            }
            self.samples.push_back(self.sample_bytes as f64 / sample.as_secs_f64());
            self.speed = self.samples.iter().sum::<f64>() / self.samples.len() as f64;
            self.sample_bytes = 0;
            self.sample_started = now;
            return true;
        }
        false
    }

    /// `if (AllowReportProgress && progress.UpdateProgress(bytes)) OnProgressChanged(progress)`.
    pub(crate) fn report(&mut self, job: &Job, bytes: u64) {
        self.report_at(job, bytes, Instant::now());
    }

    fn report_at(&mut self, job: &Job, bytes: u64, now: Instant) {
        if self.update(bytes, now)
            && let Some(f) = &job.progress
        {
            f(self.progress(now));
        }
    }

    pub(crate) fn progress(&self, now: Instant) -> Progress {
        Progress { position: self.position, length: self.length, speed: self.speed, elapsed: self.stopped.unwrap_or(now - self.started) }
    }
}

/// `Uploader.BufferSize`: how many bytes an upload writes at a time, so how often it reports progress and checks for a
/// cancel. The app sets it from `BufferSizePower` (`2^power` KiB, 32 KiB by default).
static UPLOAD_BUFFER_SIZE: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(32 * 1024);

/// `uploader.BufferSize = (int)Math.Pow(2, BufferSizePower) * 1024` (`WorkerTask.UploadData`); the power is kept to
/// the settings page's 0 to 13 (1 KiB to 8 MiB).
pub fn set_buffer_size_power(power: i32) {
    UPLOAD_BUFFER_SIZE.store(buffer_size_for_power(power), std::sync::atomic::Ordering::Relaxed);
}

/// The upload buffer size for `BufferSizePower`.
pub fn buffer_size_for_power(power: i32) -> usize {
    1024usize << power.clamp(0, 13)
}

/// The upload buffer size ([`set_buffer_size_power`]).
pub fn buffer_size() -> usize {
    UPLOAD_BUFFER_SIZE.load(std::sync::atomic::Ordering::Relaxed)
}

/// A reader that reports progress and stops when the job is cancelled. The bytes of a read count when the next read
/// is asked for, ending with the read at the end of the body: the request has written them by then, as `TransferData`
/// counts a chunk after writing it.
struct ProgressReader<R> {
    inner: R,
    job: Job,
    /// Only the file part counts toward progress.
    counted: (u64, u64),
    position: u64,
    /// The counted bytes of the last read, not yet in `progress`.
    pending: u64,
    progress: ProgressManager,
}

impl<R> ProgressReader<R> {
    fn new(inner: R, job: &Job, counted: (u64, u64)) -> Self {
        Self { inner, job: job.clone(), counted, position: 0, pending: 0, progress: ProgressManager::new(counted.1 - counted.0, Instant::now()) }
    }

    /// A range of a larger upload: the progress starts at `position` of `total`.
    fn starting_at(mut self, position: u64, total: u64) -> Self {
        self.progress = ProgressManager::starting_at(total, position, Instant::now());
        self
    }
}

impl<R: Read> Read for ProgressReader<R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if self.job.is_cancelled() {
            return Err(std::io::Error::other("cancelled"));
        }
        let written = std::mem::take(&mut self.pending);
        if written > 0 {
            let now = Instant::now();
            if self.progress.update(written, now)
                && let Some(f) = &self.job.progress
            {
                f(self.progress.progress(now));
            }
        }
        // At most a buffer's worth, as `ProgressStreamContent` copies `BufferSize` bytes at a time.
        let limit = buf.len().min(buffer_size());
        let n = self.inner.read(&mut buf[..limit])?;
        let start = self.position;
        self.position += n as u64;
        let (from, to) = self.counted;
        self.pending = self.position.min(to).saturating_sub(start.max(from));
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
#[derive(Clone, Default, PartialEq, Eq)]
pub struct ProxySettings {
    pub method: String,
    pub host: String,
    pub port: i64,
    pub username: String,
    pub password: String,
}

impl std::fmt::Debug for ProxySettings {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ProxySettings")
            .field("method", &self.method)
            .field("host", &self.host)
            .field("port", &self.port)
            .field("username", &self.username)
            .field("password", &crate::oauth::redact_str(&self.password))
            .finish()
    }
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
            // .NET reads the environment variables first, then the operating system's settings.
            "Automatic" => match system_env_proxy(is_https(target)) {
                Some(from_env) => self.automatic_from(Some(&from_env), no_proxy_env().as_deref().unwrap_or(""), target),
                None => self.automatic_from(crate::sys::system_proxy(target).as_deref(), "", target),
            },
            // A missing method is the legacy default: `ProxyInfo()` starts as Manual, and the
            // settings window shows Manual for anything it does not recognize.
            _ => self.manual_url(),
        }
    }

    /// `IsValidProxy` and `WebProxy("host:port", credentials)`: manual needs both a host and a
    /// port. A host typed with a scheme works (`http://proxy.local` is the host `proxy.local`),
    /// and an IPv6 host is bracketed as a proxy URL writes it. A username without a password
    /// still authenticates (`NetworkCredential`).
    fn manual_url(&self) -> Option<String> {
        if self.host.is_empty() || !(1..=65535).contains(&self.port) {
            return None;
        }
        let host = match self.host.split_once("://") {
            Some((_, rest)) => rest,
            None => self.host.as_str(),
        };
        let credentials = if self.username.is_empty() && self.password.is_empty() {
            None
        } else {
            Some((self.username.as_str(), self.password.as_str()))
        };
        Some(build_proxy_url("http", credentials, host, Some(self.port as u16)))
    }

    /// The automatic method (`GetDefaultWebProxy` then `GetWebProxy`): legacy takes the system
    /// proxy's host and port and applies the settings' Username and Password to them, so the same
    /// happens to the proxy the environment names. The environment's own credentials are kept when
    /// the settings have none, percent-decoded as a URL writes them. `no_proxy` is the NO_PROXY list
    /// for the target, already read.
    fn automatic_from(&self, from_env: Option<&str>, no_proxy: &str, target: &str) -> Option<String> {
        let from_env = from_env?;
        let (host, port) = url_host_port(target);
        if no_proxy_list_bypasses(no_proxy, host, port) {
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

/// The automatic method's proxy from the environment, which .NET reads before the operating
/// system's settings (`HttpEnvironmentProxy`): the proxy named for the target's scheme —
/// `HTTPS_PROXY` or `HTTP_PROXY` first, then `ALL_PROXY`, either case. Without one, the system's
/// settings are read ([`crate::sys::system_proxy`]: Internet Options on Windows).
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

/// The first non-empty `NO_PROXY`/`no_proxy` variable: an empty NO_PROXY does not hide a
/// non-empty no_proxy.
fn no_proxy_env() -> Option<String> {
    ["NO_PROXY", "no_proxy"].into_iter().find_map(|name| std::env::var(name).ok().filter(|list| !list.trim().is_empty()))
}

/// A NO_PROXY list: `*` covers everything, an entry covers its host and every domain under it, an
/// entry with a port covers that host and port, and a CIDR range like `10.0.0.0/8` covers the
/// addresses inside it.
fn no_proxy_list_bypasses(list: &str, host: &str, port: Option<u16>) -> bool {
    let host = host.to_ascii_lowercase();
    list.split(',').any(|entry| {
        let entry = entry.trim();
        if entry == "*" {
            return true;
        }
        let entry = entry.trim_start_matches('.');
        if entry.is_empty() {
            return false;
        }
        // A bracketed IPv6 entry keeps whatever port or range follows the brackets.
        let entry = match entry.strip_prefix('[') {
            Some(inner) => match inner.split_once(']') {
                Some((address, rest)) => format!("{address}{rest}"),
                None => inner.to_string(),
            },
            None => entry.to_string(),
        };
        // An entry may name one port of its host.
        let (entry, entry_port) = match entry.rsplit_once(':') {
            Some((e, p)) if !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()) => (e, p.parse::<u16>().ok()),
            _ => (entry.as_str(), None),
        };
        if entry_port.is_some() && entry_port != port {
            return false;
        }
        if let Some((network, prefix)) = entry.split_once('/')
            && let (Ok(network), Ok(address), Ok(prefix)) = (
                network.parse::<std::net::IpAddr>(),
                host.parse::<std::net::IpAddr>(),
                prefix.parse::<u8>(),
            )
        {
            return cidr_contains(network, prefix, address);
        }
        let entry = entry.to_ascii_lowercase();
        host == entry || host.ends_with(&format!(".{entry}"))
    })
}

/// Whether an address is inside a network range like `10.0.0.0/8`; the families must match.
fn cidr_contains(network: std::net::IpAddr, prefix: u8, address: std::net::IpAddr) -> bool {
    match (network, address) {
        (std::net::IpAddr::V4(network), std::net::IpAddr::V4(address)) if prefix <= 32 => {
            let mask = if prefix == 0 { 0 } else { u32::MAX << (32 - prefix) };
            u32::from(network) & mask == u32::from(address) & mask
        }
        (std::net::IpAddr::V6(network), std::net::IpAddr::V6(address)) if prefix <= 128 => {
            let mask = if prefix == 0 { 0 } else { u128::MAX << (128 - prefix) };
            u128::from(network) & mask == u128::from(address) & mask
        }
        _ => false,
    }
}

/// `WebProxy`'s `BypassOnLocal`: loopback addresses and single-label names (no dot, `localhost`
/// included) are reached directly, never through the proxy. A host that happens to start with
/// `127.` is a name, not a loopback address.
fn bypass_on_local(host: &str) -> bool {
    match host.parse::<std::net::IpAddr>() {
        Ok(ip) => ip.is_loopback(),
        Err(_) => !host.contains('.'),
    }
}

/// The authority of a request URL as its parts: the host (no brackets) and the port it names.
fn url_host_port(url: &str) -> (&str, Option<u16>) {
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
        let (host, after) = inner.split_once(']').unwrap_or((inner, ""));
        return (host, after.strip_prefix(':').and_then(|p| p.parse().ok()));
    }
    match authority.rsplit_once(':') {
        Some((host, port)) => (host, port.parse().ok()),
        None => (authority, None),
    }
}

/// The host of a request URL: after the scheme and the userinfo, without port or brackets.
fn url_host(url: &str) -> &str {
    url_host_port(url).0
}

/// An IPv6 host as a proxy URL writes it: `2001:db8::1` becomes `[2001:db8::1]`, brackets already
/// there stay. Only a host that parses as IPv6 is bracketed, never a name that merely has a colon.
fn bracket_ipv6(host: &str) -> String {
    let inner = host.strip_prefix('[').and_then(|h| h.strip_suffix(']')).unwrap_or(host);
    if inner.parse::<std::net::Ipv6Addr>().is_ok() { format!("[{inner}]") } else { host.to_string() }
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
/// headers go, with the `.` and `..` segments resolved as `Url::join` normalizes them. Absolute
/// URLs pass, `//host` keeps the scheme, `/path` joins the authority, a query joins the path and a
/// fragment is dropped; anything else replaces the last path segment.
fn resolve_location(current: &str, location: &str) -> String {
    normalize_url_path(&resolve_location_raw(current, location))
}

fn resolve_location_raw(current: &str, location: &str) -> String {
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

/// A URL with its path's `.` and `..` segments resolved.
fn normalize_url_path(url: &str) -> String {
    let (scheme, rest) = match url.split_once("://") {
        Some((scheme, rest)) => (format!("{scheme}://"), rest),
        None => (String::new(), url),
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    let after = rest.strip_prefix(authority).unwrap_or("");
    let tail = after.find(['?', '#']).map(|i| &after[i..]).unwrap_or("");
    let path = &after[..after.len() - tail.len()];
    format!("{scheme}{authority}{}{tail}", normalize_path(path))
}

/// A path with its `.` and `..` segments resolved; a path ending in one keeps a trailing slash, and
/// `..` never climbs out of the root.
fn normalize_path(path: &str) -> String {
    let mut out: Vec<&str> = Vec::new();
    let mut trailing = false;
    for segment in path.split('/') {
        match segment {
            "." => trailing = true,
            ".." => {
                if out.last() != Some(&"") {
                    out.pop();
                }
                trailing = true;
            }
            _ => {
                out.push(segment);
                trailing = false;
            }
        }
    }
    let mut path = out.join("/");
    if trailing {
        path.push('/');
    }
    path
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

/// The proxy as the HTTP client takes it, or a logged warning and `None` when it cannot: ureq
/// speaks http proxies only, so an `https://` or `socks://` proxy is refused rather than failing
/// every request. The proxy URL is never logged: it can carry credentials.
fn client_proxy(proxy_url: &str) -> Option<ureq::Proxy> {
    let Some((scheme, _, _, _)) = parse_proxy_url(proxy_url) else {
        log::warn!("upload proxy ignored: the proxy URL is malformed, uploading direct");
        return None;
    };
    if !scheme.as_deref().unwrap_or("http").eq_ignore_ascii_case("http") {
        log::warn!("upload proxy ignored: the HTTP client speaks only http proxies, uploading direct");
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

/// The hostname that stands in for an IPv6 proxy inside the URLs ureq is given. It is only ever
/// answered by [`Ipv6ProxyResolver`]: never sent anywhere, never looked up.
const IPV6_PROXY_HOSTNAME: &str = "sharex-ipv6-proxy.invalid";

/// An IPv6 proxy as ureq can take it: ureq's URL parser splits host and port at the first colon,
/// so an IPv6 address cannot ride in `Proxy::new`. Instead the agent is given a placeholder
/// hostname it can parse, and its resolver answers that placeholder with the real address — with a
/// proxy set, ureq resolves the proxy and nothing else.
fn ipv6_proxy(proxy_url: &str) -> Option<(std::net::SocketAddr, String, String)> {
    let (scheme, host, port, credentials) = parse_proxy_url(proxy_url)?;
    if !scheme.as_deref().unwrap_or("http").eq_ignore_ascii_case("http") {
        return None;
    }
    let address: std::net::Ipv6Addr = host.parse().ok()?;
    let port = port.unwrap_or(80);
    let netloc = format!("{IPV6_PROXY_HOSTNAME}:{port}");
    let credentials = credentials.map(|(u, p)| format!("{u}:{p}@")).unwrap_or_default();
    Some((std::net::SocketAddr::from((address, port)), netloc, credentials))
}

/// Answers the placeholder hostname with the proxy's address, and resolves anything else as usual.
struct Ipv6ProxyResolver {
    netloc: String,
    address: std::net::SocketAddr,
}

impl ureq::Resolver for Ipv6ProxyResolver {
    fn resolve(&self, netloc: &str) -> std::io::Result<Vec<std::net::SocketAddr>> {
        if netloc == self.netloc {
            return Ok(vec![self.address]);
        }
        Ok(netloc.to_socket_addrs()?.collect())
    }
}

fn is_http(url: &str) -> bool {
    url.len() >= 7 && url[..7].eq_ignore_ascii_case("http://")
}

fn is_https(url: &str) -> bool {
    url.len() >= 8 && url[..8].eq_ignore_ascii_case("https://")
}

fn agent(proxy_url: Option<&str>, follow: bool, timeout: Option<Duration>) -> ureq::Agent {
    let mut builder = ureq::AgentBuilder::new().user_agent(&format!("ShareX/{}", sharex_core::settings::SHAREX_VERSION));
    if let Some(timeout) = timeout {
        // ureq's overall deadline: connecting, redirects and reading the body all count against it.
        builder = builder.timeout(timeout);
    }
    if !follow {
        // `send` follows the redirect chain itself when a proxy is configured.
        builder = builder.redirects(0);
    }
    let Some(proxy_url) = proxy_url else { return builder.build() };
    match ipv6_proxy(proxy_url) {
        // ureq cannot carry an IPv6 address through `Proxy::new`; see `ipv6_proxy`.
        Some((address, netloc, credentials)) => match ureq::Proxy::new(format!("http://{credentials}{netloc}")) {
            Ok(proxy) => builder = builder.proxy(proxy).resolver(Ipv6ProxyResolver { netloc, address }),
            Err(e) => log::warn!("upload proxy ignored: {e}, uploading direct"),
        },
        None => {
            if let Some(proxy) = client_proxy(proxy_url) {
                builder = builder.proxy(proxy);
            }
        }
    }
    builder.build()
}

/// Sends a request. Returns the response, also for non-2xx statuses; `Err` only when no response came.
/// With a proxy configured the redirect chain is followed here, one request at a time: ureq keeps
/// both its one proxy and the request headers across redirects, and the proxy decision
/// (`BypassOnLocal`, the automatic method's scheme-based variable, `NO_PROXY`) has to be made per
/// request URL. Without one, ureq's own redirect following is used as-is.
pub fn send(job: &Job, method: Method, url: &str, headers: &[(String, String)], body: Body) -> anyhow::Result<ResponseInfo> {
    send_with_timeout(job, method, url, headers, body, None)
}

/// [`send`] with an overall deadline per request (`None` waits as long as the server does, which is what uploads
/// want). For short calls that must not hang, such as the update check: a server that accepts and never answers ends
/// in an error after `timeout` instead of holding the thread for ever.
pub fn send_with_timeout(job: &Job, method: Method, url: &str, headers: &[(String, String)], body: Body, timeout: Option<Duration>) -> anyhow::Result<ResponseInfo> {
    if job.proxy.is_none() {
        return send_once(job, method, url, headers, body, true, timeout);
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
    let mut info = send_once(job, method, &current, hop_headers, body, false, timeout)?;
    for _ in 0..10 {
        if !(300..399).contains(&info.status) {
            break;
        }
        // Between the hops a cancelled upload stops, like everywhere else in a job.
        if job.is_cancelled() {
            anyhow::bail!("cancelled");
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
        info = send_once(job, method, &current, hop_headers, body, false, timeout)?;
    }
    Ok(info)
}

fn send_once(job: &Job, method: Method, url: &str, headers: &[(String, String)], body: Body, follow: bool, timeout: Option<Duration>) -> anyhow::Result<ResponseInfo> {
    let proxy_url = job.proxy.as_ref().and_then(|p| p.url_for(url));
    let mut request = agent(proxy_url.as_deref(), follow, timeout).request(method.as_str(), url);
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
    let make = |inner: Box<dyn Read + Send>, length: u64, counted: (u64, u64)| ProgressReader::new(inner.take(length), job, counted);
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
        Body::StreamRange { data, content_type, position, total } => {
            if let Some(ct) = content_type {
                request = request.set("Content-Type", &ct);
            }
            let len = data.len() as u64;
            request = request.set("Content-Length", &len.to_string());
            request.send(make(Box::new(Cursor::new(data)), len, (0, len)).starting_at(position, total))
        }
        Body::Multipart(form) => {
            let (head, tail) = form.parts();
            let data: Arc<[u8]> = form.file.as_ref().map(|(_, _, d)| d.clone()).unwrap_or_else(|| Arc::from(Vec::new()));
            let (h, d, t) = (head.len() as u64, data.len() as u64, tail.len() as u64);
            request = request.set("Content-Type", &form.content_type()).set("Content-Length", &(h + d + t).to_string());
            let reader = Cursor::new(head).chain(Cursor::new(data)).chain(Cursor::new(tail));
            request.send(make(Box::new(reader), h + d + t, (h, h + d)))
        }
        Body::MultipartRelated { boundary, metadata_json, data, file_content_type } => {
            let (head, tail) = multipart_related_parts(&boundary, &metadata_json, &file_content_type);
            let (h, d, t) = (head.len() as u64, data.len() as u64, tail.len() as u64);
            request = request
                .set("Content-Type", &format!("multipart/related; boundary={boundary}"))
                .set("Content-Length", &(h + d + t).to_string());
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
        bytes: Vec::new(),
    };
    let mut bytes = Vec::new();
    response.into_reader().take(64 * 1024 * 1024).read_to_end(&mut bytes)?;
    let text = String::from_utf8_lossy(&bytes).into_owned();
    Ok(ResponseInfo { text, bytes, ..info })
}

/// A request of the download helpers, through the job's proxy for this URL. ureq follows redirects here. It does not
/// add the manual `Proxy-Authorization` header that `send` adds on plain http hops, because ureq's own redirect loop
/// would carry it to the next target: an authenticated proxy with a plain http download is a known gap, and https
/// downloads authenticate in the CONNECT request as usual.
fn download_request(job: &Job, method: &str, url: &str) -> ureq::Request {
    let proxy_url = job.proxy.as_ref().and_then(|p| p.url_for(url));
    agent(proxy_url.as_deref(), true, None).request(method, url)
}

const HEAD_TIMEOUT: Duration = Duration::from_secs(100);

/// `WebHelpers.GetFileNameFromWebServerAsync`: the `filename="..."` of a HEAD response's `Content-Disposition`.
pub fn file_name_from_server(job: &Job, url: &str) -> Option<String> {
    // `HttpClientFactory.Create` keeps `HttpClient`'s 100 second timeout.
    let response = match download_request(job, "HEAD", url).timeout(HEAD_TIMEOUT).call() {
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

fn open_download(job: &Job, url: &str) -> anyhow::Result<(ProgressReader<Box<dyn Read + Send + Sync>>, u64)> {
    if job.is_cancelled() {
        anyhow::bail!("cancelled");
    }
    let response = match download_request(job, "GET", url).call() {
        Ok(r) => r,
        Err(ureq::Error::Status(code, r)) => anyhow::bail!("Response status code does not indicate success: {code} ({}).", r.status_text()),
        Err(e) => return Err(e.into()),
    };
    let length = response.header("Content-Length").and_then(|v| v.parse::<u64>().ok()).unwrap_or(0);
    // `WebHelpers.DownloadFileAsync` reports no progress: the job's progress is an upload's, so a download that runs
    // before the upload (`TaskJob.DownloadUpload`) never shows in it. No byte is counted, and the reader still stops
    // when the job is cancelled.
    let reader = ProgressReader::new(response.into_reader(), job, (0, 0));
    Ok((reader, length))
}

/// Downloads `url` into memory up to `max_bytes`, stopping when the job is cancelled or the limit is exceeded.
pub fn download_bytes(job: &Job, url: &str, max_bytes: usize) -> anyhow::Result<Vec<u8>> {
    let (mut reader, length) = open_download(job, url)?;
    if length > max_bytes as u64 {
        anyhow::bail!("Response exceeds maximum allowed size of {max_bytes} bytes ({length} bytes).");
    }
    let mut out = Vec::with_capacity((length as usize).min(max_bytes).min(1024 * 1024));
    let mut buf = [0u8; 8192];
    loop {
        if job.is_cancelled() {
            anyhow::bail!("cancelled");
        }
        match reader.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                if out.len() + n > max_bytes {
                    anyhow::bail!("Response exceeds maximum allowed size of {max_bytes} bytes.");
                }
                out.extend_from_slice(&buf[..n]);
            }
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e) => {
                if job.is_cancelled() {
                    anyhow::bail!("cancelled");
                }
                return Err(e.into());
            }
        }
    }
    Ok(out)
}

/// `WebHelpers.DownloadFileAsync`: downloads `url` into `path` without reporting progress, stopping when the job is
/// cancelled.
/// A failed download leaves no file behind.
pub fn download_file(job: &Job, url: &str, path: &std::path::Path) -> anyhow::Result<()> {
    let (mut reader, _) = open_download(job, url)?;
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

/// `SendRequestDownloadAsync`: a GET with `headers` (a signed request) whose body is written to `destination` as it
/// arrives, without reporting progress and without a size limit, stopping when the job is cancelled. A status that is
/// not a success is an error with the server's reply in it.
pub fn download_to_writer(job: &Job, url: &str, headers: &[(String, String)], destination: &mut dyn std::io::Write) -> anyhow::Result<()> {
    if job.is_cancelled() {
        anyhow::bail!("cancelled");
    }
    let mut request = download_request(job, "GET", url);
    for (k, v) in headers {
        request = request.set(k, v);
    }
    let response = match request.call() {
        Ok(r) => r,
        Err(ureq::Error::Status(code, r)) => {
            let status_text = r.status_text().to_string();
            let mut body = String::new();
            let _ = r.into_reader().take(64 * 1024).read_to_string(&mut body);
            anyhow::bail!("Response status code does not indicate success: {code} ({status_text}).{}{}", if body.trim().is_empty() { "" } else { "\n" }, body.trim());
        }
        Err(e) => {
            if job.is_cancelled() {
                anyhow::bail!("cancelled");
            }
            return Err(e.into());
        }
    };
    let mut reader = ProgressReader::new(response.into_reader(), job, (0, 0));
    let mut buffer = vec![0u8; buffer_size()];
    loop {
        if job.is_cancelled() {
            anyhow::bail!("cancelled");
        }
        let n = match reader.read(&mut buffer) {
            Ok(0) => return Ok(()),
            Ok(n) => n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e) => {
                if job.is_cancelled() {
                    anyhow::bail!("cancelled");
                }
                return Err(e.into());
            }
        };
        destination.write_all(&buffer[..n])?;
    }
}

/// What the Stack trace section of an error report holds: the error and each cause below it, one per line, innermost
/// last. A Rust error carries no .NET stack trace, so the cause chain stands in for it (D044).
pub fn error_chain(error: &anyhow::Error) -> String {
    let mut out = error.to_string();
    for cause in error.chain().skip(1) {
        out.push_str(&format!("\nCaused by: {cause}"));
    }
    out
}

/// The error report of a failed request (`ProcessError`). `trace` is the Stack trace section, see [`error_chain`].
pub fn error_report(error: &str, request_url: &str, response: Option<&ResponseInfo>, trace: &str) -> String {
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
    out.push_str(&format!("\n{}\n{trace}", tr(s::Uploader_Stack_trace)));
    out
}

/// Sends a request and turns non-2xx responses and failures into an error report in `errors`; the response
/// comes back either way when there was one.
pub fn request(job: &Job, errors: &mut Vec<String>, method: Method, url: &str, headers: &[(String, String)], body: Body) -> Option<ResponseInfo> {
    match send(job, method, url, headers, body) {
        Ok(r) if r.is_success() => Some(r),
        Ok(r) => {
            let message = format!("Response status code does not indicate success: {} ({}).", r.status, r.status_text);
            errors.push(error_report(&message, url, Some(&r), &message));
            log::warn!("upload error: {} {}", r.status, url::remove_query(url));
            Some(r)
        }
        Err(e) => {
            if !job.is_cancelled() {
                errors.push(error_report(&e.to_string(), url, None, &error_chain(&e)));
            }
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn error_report_ends_with_a_stack_trace_section() {
        let r = ResponseInfo { status: 500, status_text: "Internal Server Error".into(), text: "oops".into(), ..Default::default() };
        let message = "Response status code does not indicate success: 500 (Internal Server Error).";
        let report = error_report(message, "https://example.test/up", Some(&r), message);
        let tail = format!("{}:\noops\n\n{}\n{message}", tr(s::ResponseWindow_Response_text), tr(s::Uploader_Stack_trace));
        assert!(report.ends_with(&tail), "{report}");
    }

    #[test]
    fn error_chain_lists_the_causes() {
        let e = anyhow::anyhow!("connection refused").context("sending the request").context("upload failed");
        assert_eq!(error_chain(&e), "upload failed\nCaused by: sending the request\nCaused by: connection refused");
        let report = error_report(&e.to_string(), "", None, &error_chain(&e));
        assert!(report.ends_with(&format!("{}\nupload failed\nCaused by: sending the request\nCaused by: connection refused", tr(s::Uploader_Stack_trace))), "{report}");
    }

    #[test]
    fn percentage_divides_first_like_progress_manager() {
        let p = |position, length| Progress { position, length, ..Default::default() }.percentage();
        // `(double)29 / 100 * 100` is 28.999999999999996, so `(int)` gives 28, as ShareX's taskbar and tray show.
        assert_eq!(p(29, 100) as i32, 28);
        assert_eq!(p(50, 100), 50.0);
        assert_eq!(p(1, 0), 0.0);
    }

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    #[test]
    fn progress_manager_samples_over_250_ms() {
        let t0 = Instant::now();
        let mut m = ProgressManager::new(1_000_000, t0);
        // No report and no speed until a sample is more than 250 whole milliseconds long.
        assert!(!m.update(1000, t0 + ms(100)));
        assert!(!m.update(1000, t0 + ms(250)));
        assert!(!m.update(1000, t0 + ms(250) + Duration::from_micros(999)));
        assert_eq!(m.progress(t0 + ms(250)).speed, 0.0);
        assert!(m.update(1000, t0 + ms(251)));
        let p = m.progress(t0 + ms(251));
        assert_eq!(p.position, 4000);
        assert_eq!(p.speed, 4000.0 / 0.251);
        assert_eq!(p.elapsed, ms(251));
        // The next sample starts from the report, with only its own bytes.
        assert!(!m.update(500, t0 + ms(400)));
        assert!(m.update(500, t0 + ms(752)));
        assert_eq!(m.progress(t0 + ms(752)).speed, (4000.0 / 0.251 + 1000.0 / 0.501) / 2.0);
    }

    #[test]
    fn progress_manager_averages_the_last_ten_samples() {
        let t0 = Instant::now();
        let mut m = ProgressManager::new(u64::MAX, t0);
        let mut now = t0;
        // Twelve samples of 1 s, at 1000, 2000 ... 12000 bytes a second: the first two drop out.
        for i in 1..=12u64 {
            now += ms(1000);
            assert!(m.update(i * 1000, now));
        }
        let expected = (3..=12).map(|i| (i * 1000) as f64).sum::<f64>() / 10.0;
        assert_eq!(m.progress(now).speed, expected);
    }

    #[test]
    fn progress_manager_short_upload_has_no_speed_and_stops_the_clock() {
        let t0 = Instant::now();
        let mut m = ProgressManager::new(5000, t0);
        assert!(!m.update(3000, t0 + ms(50)));
        // Reaching the length always reports, and the position never passes it.
        assert!(m.update(4000, t0 + ms(120)));
        let p = m.progress(t0 + ms(900));
        assert_eq!((p.position, p.length), (5000, 5000));
        assert_eq!(p.speed, 0.0);
        assert_eq!(p.remaining(), None);
        // `startTimer` stopped when the upload reached its length.
        assert_eq!(p.elapsed, ms(120));
    }

    #[test]
    fn progress_manager_completion_keeps_the_last_average() {
        let t0 = Instant::now();
        let mut m = ProgressManager::new(10_000, t0);
        assert!(m.update(5000, t0 + ms(500)));
        // The last bytes end the upload without a sample of their own.
        assert!(m.update(5000, t0 + ms(2000)));
        let p = m.progress(t0 + ms(2000));
        assert_eq!(p.speed, 10_000.0);
        assert_eq!(p.remaining(), Some(Duration::ZERO));
        assert_eq!(p.elapsed, ms(2000));
    }

    #[test]
    fn progress_manager_starting_at_a_range_offset_runs_against_the_full_length() {
        // OneDrive: `new ProgressManager(fileLength, rangeStart)` per range, so a middle range never reads 100%.
        let t0 = Instant::now();
        let mut m = ProgressManager::starting_at(10_000, 4000, t0);
        assert_eq!(m.progress(t0).percentage(), 40.0);
        assert!(m.update(2000, t0 + ms(300)));
        let p = m.progress(t0 + ms(300));
        assert_eq!((p.position, p.length), (6000, 10_000));
        assert_eq!(p.speed, 2000.0 / 0.3);
        // The last range ends at the full length and reports.
        let mut last = ProgressManager::starting_at(10_000, 8000, t0);
        assert!(last.update(2000, t0 + ms(10)));
        assert_eq!(last.progress(t0 + ms(10)).percentage(), 100.0);
    }

    #[test]
    fn progress_manager_report_keeps_one_average_across_chunks() {
        // Mega: one manager for all chunks; a report only when a sample ends or the file is complete.
        let seen = Arc::new(std::sync::Mutex::new(Vec::<(u64, f64)>::new()));
        let sink = seen.clone();
        let job = Job { progress: Some(Arc::new(move |p: Progress| sink.lock().unwrap().push((p.position, p.speed)))), ..Default::default() };
        let t0 = Instant::now();
        let mut m = ProgressManager::new(300, t0);
        m.report_at(&job, 100, t0 + ms(10));
        m.report_at(&job, 100, t0 + ms(20));
        // Fast chunks within one sample report nothing.
        assert!(seen.lock().unwrap().is_empty());
        m.report_at(&job, 100, t0 + ms(30));
        assert_eq!(*seen.lock().unwrap(), vec![(300, 0.0)]);
        // A second manager: a chunk after the sample time reports, with the average from all the bytes so far.
        seen.lock().unwrap().clear();
        let mut m = ProgressManager::new(1000, t0);
        m.report_at(&job, 100, t0 + ms(100));
        m.report_at(&job, 100, t0 + ms(300));
        assert_eq!(*seen.lock().unwrap(), vec![(200, 200.0 / 0.3)]);
    }

    #[test]
    fn progress_reader_range_starts_at_its_offset() {
        let reports = Arc::new(std::sync::Mutex::new(Vec::new()));
        let seen = reports.clone();
        let job = Job { progress: Some(Arc::new(move |p: Progress| seen.lock().unwrap().push((p.position, p.length)))), ..Default::default() };
        // The last 4 bytes of a 10-byte file.
        let mut reader = ProgressReader::new(Cursor::new(b"DATA".to_vec()).take(4), &job, (0, 4)).starting_at(6, 10);
        let mut buf = [0u8; 8];
        assert_eq!(reader.read(&mut buf).unwrap(), 4);
        assert_eq!(reader.read(&mut buf).unwrap(), 0);
        assert_eq!(*reports.lock().unwrap(), vec![(10, 10)]);
    }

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
    fn multipart_related_layout() {
        let (head, tail) = multipart_related_parts("b123", r#"{"name":"shot.png"}"#, "image/png");
        assert_eq!(
            String::from_utf8(head).unwrap(),
            "--b123\r\nContent-Type: application/json; charset=UTF-8\r\n\r\n{\"name\":\"shot.png\"}\r\n--b123\r\nContent-Type: image/png\r\n\r\n"
        );
        assert_eq!(String::from_utf8(tail).unwrap(), "\r\n--b123--\r\n");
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
        let credentials = ProxySettings { method: "Manual".into(), host: "proxy.local".into(), port: 8080, username: "user".into(), ..Default::default() };
        assert_eq!(credentials.url_for("http://example.com/x").as_deref(), Some("http://user:@proxy.local:8080"));
        // IPv6 hosts, brackets or not, are bracketed as a proxy URL writes them.
        for (host, url) in [("::1", "http://[::1]:8080"), ("2001:db8::1", "http://[2001:db8::1]:8080"), ("[2001:db8::1]", "http://[2001:db8::1]:8080")] {
            let settings = ProxySettings { method: "Manual".into(), host: host.into(), port: 8080, ..Default::default() };
            assert_eq!(settings.url_for("http://example.com/x").as_deref(), Some(url), "{host}");
        }
        // Only a host that parses as IPv6 is bracketed, never a name that merely has a colon.
        for (host, url) in [("proxy:local", "http://proxy:local:8080"), ("[not an address]", "http://[not an address]:8080")] {
            let settings = ProxySettings { method: "Manual".into(), host: host.into(), port: 8080, ..Default::default() };
            assert_eq!(settings.url_for("http://example.com/x").as_deref(), Some(url), "{host}");
        }
        // What comes out must be a proxy ureq accepts, credentials included.
        let url = credentials.url_for("http://example.com/x").unwrap();
        ureq::Proxy::new(&url).unwrap();
    }

    #[test]
    fn proxy_settings_host_typed_with_a_scheme() {
        for (host, url) in [
            ("http://proxy.local", "http://proxy.local:8080"),
            ("https://proxy.local", "http://proxy.local:8080"),
            ("http://[2001:db8::1]", "http://[2001:db8::1]:8080"),
        ] {
            let settings = ProxySettings { method: "Manual".into(), host: host.into(), port: 8080, ..Default::default() };
            assert_eq!(settings.url_for("http://example.com/x").as_deref(), Some(url), "{host}");
        }
    }

    #[test]
    fn proxy_settings_bypass_local_targets() {
        // `WebProxy`'s `BypassOnLocal`: loopback addresses and single-label names go direct.
        let settings = ProxySettings { method: "Manual".into(), host: "proxy.local".into(), port: 8080, ..Default::default() };
        for target in ["http://localhost/x", "http://LOCALHOST:8080/x", "http://127.0.0.1/x", "http://127.55.0.9/x", "http://[::1]/x", "http://intranet/x"] {
            assert_eq!(settings.url_for(target), None, "{target}");
        }
        // Not local: addresses that are not loopback, and names that merely start with 127.
        for target in ["http://10.0.0.1/x", "http://[2001:db8::1]/x", "http://127.foo.example.com/x", "http://api.example.com/x"] {
            assert_eq!(settings.url_for(target).as_deref(), Some("http://proxy.local:8080"), "{target}");
        }
    }

    #[test]
    fn proxy_settings_automatic_applies_the_settings_credentials() {
        // Legacy takes the system proxy's host and port and applies the settings' credentials to it.
        let settings = ProxySettings { method: "Automatic".into(), username: "user".into(), password: "pass".into(), ..Default::default() };
        assert_eq!(settings.automatic_from(Some("http://env:3128"), "", "https://example.com/x").as_deref(), Some("http://user:pass@env:3128"));
        // Without settings credentials the environment's own are kept, percent-decoded.
        let settings = ProxySettings { method: "Automatic".into(), ..Default::default() };
        assert_eq!(settings.automatic_from(Some("http://u%40x:p%40ss@env:3128"), "", "https://example.com/x").as_deref(), Some("http://u@x:p@ss@env:3128"));
        assert_eq!(settings.automatic_from(Some("env:3128"), "", "https://example.com/x").as_deref(), Some("http://env:3128"));
        // The list is the target's NO_PROXY.
        assert_eq!(settings.automatic_from(Some("http://env:3128"), "example.com", "https://example.com/x"), None);
        // No system proxy, and the URL the environment gave can be unusable.
        assert_eq!(settings.automatic_from(None, "", "https://example.com/x"), None);
        assert_eq!(settings.automatic_from(Some("http://[2001:db8::1]:3128"), "", "https://example.com/x").as_deref(), Some("http://[2001:db8::1]:3128"));
    }

    #[test]
    fn proxy_settings_automatic_environment_variables_by_scheme() {
        assert_eq!(env_proxy_names(true), ["HTTPS_PROXY", "https_proxy", "ALL_PROXY", "all_proxy"]);
        assert_eq!(env_proxy_names(false), ["HTTP_PROXY", "http_proxy", "ALL_PROXY", "all_proxy"]);
    }

    #[test]
    fn no_proxy_takes_the_first_non_empty_variable() {
        // SAFETY: the only reader of these variables is `no_proxy_env`, and no other test calls it
        // (the automatic tests pass their list in), so this test owns them while it runs.
        unsafe {
            std::env::set_var("NO_PROXY", "");
            std::env::set_var("no_proxy", "example.com");
            assert_eq!(no_proxy_env().as_deref(), Some("example.com"));
            std::env::remove_var("NO_PROXY");
            std::env::remove_var("no_proxy");
        }
    }

    #[test]
    fn no_proxy_lists() {
        assert!(no_proxy_list_bypasses("*", "example.com", None));
        assert!(no_proxy_list_bypasses("example.com,other.com", "example.com", None));
        // An entry covers its subdomains, and a leading dot is the same thing.
        assert!(no_proxy_list_bypasses(".example.com", "a.example.com", None));
        assert!(no_proxy_list_bypasses("example.com", "A.Example.Com", None));
        assert!(!no_proxy_list_bypasses("example.com", "notexample.com", None));
        assert!(!no_proxy_list_bypasses("", "example.com", None));
        // An entry with a port covers that port of its host, and no other.
        assert!(no_proxy_list_bypasses("example.com:8080", "example.com", Some(8080)));
        assert!(!no_proxy_list_bypasses("example.com:8080", "example.com", Some(9090)));
        assert!(!no_proxy_list_bypasses("example.com:8080", "example.com", None));
        // CIDR ranges cover the addresses inside them, and only those.
        assert!(no_proxy_list_bypasses("10.0.0.0/8", "10.1.2.3", None));
        assert!(!no_proxy_list_bypasses("10.0.0.0/8", "192.0.2.1", None));
        assert!(no_proxy_list_bypasses("[::1]/128", "::1", None));
        assert!(!no_proxy_list_bypasses("2001:db8::/32", "2001:db9::1", None));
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
        // ureq speaks http proxies only: https and socks are refused, not failed at request time.
        assert!(client_proxy("https://proxy.local:8080").is_none());
        assert!(client_proxy("socks5://user:pass@proxy:1080").is_none());
        assert!(client_proxy("socks://proxy:1080").is_none());
    }

    #[test]
    fn ipv6_proxies_go_through_a_placeholder_the_client_can_parse() {
        let (address, netloc, credentials) = ipv6_proxy("http://user:pass@[2001:db8::1]:3128").unwrap();
        assert_eq!(address, std::net::SocketAddr::from(([0x2001, 0xdb8, 0, 0, 0, 0, 0, 1], 3128)));
        assert_eq!(netloc, format!("{IPV6_PROXY_HOSTNAME}:3128"));
        assert_eq!(credentials, "user:pass@");
        assert!(ipv6_proxy("http://proxy.local:8080").is_none());
        assert!(ipv6_proxy("socks5://[2001:db8::1]:1080").is_none());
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

    #[test]
    fn redirect_locations_resolve_dot_segments() {
        // `.` and `..` resolve as `Url::join` does, and `..` does not climb out of the root.
        assert_eq!(resolve_location("http://a.b/x/y", "/a/./b"), "http://a.b/a/b");
        assert_eq!(resolve_location("http://a.b/x/y", "/a/b/../c"), "http://a.b/a/c");
        assert_eq!(resolve_location("http://a.b/x/y", "../z"), "http://a.b/z");
        assert_eq!(resolve_location("http://a.b/x/y", "/a/b/.."), "http://a.b/a/");
        assert_eq!(resolve_location("http://a.b/x/y", "/../../z"), "http://a.b/z");
        assert_eq!(resolve_location("http://a.b/x/y", "http://c.d/e/../f"), "http://c.d/f");
    }

    #[test]
    fn content_disposition() {
        assert_eq!(content_disposition_file_name("attachment; filename=\"report.pdf\"").as_deref(), Some("report.pdf"));
        assert_eq!(content_disposition_file_name("attachment; FileName=\"a b.png\"; size=3").as_deref(), Some("a b.png"));
        assert_eq!(content_disposition_file_name("inline"), None);
        assert_eq!(content_disposition_file_name("attachment; filename=\"\""), None);
    }

    fn serve_http(response_bytes: Vec<u8>) -> (String, std::thread::JoinHandle<()>) {
        use std::io::Write;
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let handle = std::thread::spawn(move || {
            if let Ok((mut stream, _)) = listener.accept() {
                let mut buf = [0u8; 1024];
                let _ = stream.read(&mut buf);
                let _ = stream.write_all(&response_bytes);
            }
        });
        (format!("http://127.0.0.1:{}/image.png", addr.port()), handle)
    }

    #[test]
    fn download_file_cancels_promptly_during_transfer() {
        use std::io::Write;
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        let job = Job::default();
        let cancel = job.cancel.clone();
        let handle = std::thread::spawn(move || {
            if let Ok((mut stream, _)) = listener.accept() {
                let mut buf = [0u8; 1024];
                let _ = stream.read(&mut buf);
                let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 100\r\nConnection: close\r\n\r\n12345");
                let _ = stream.flush();
                // Stopped mid-transfer: the next read after these bytes sees it, while the connection stays open.
                cancel.store(true, Ordering::SeqCst);
                let _ = stream.write_all(b"67890");
                let _ = stream.flush();
                let _ = rx.recv_timeout(Duration::from_secs(5));
            }
        });

        let nonce = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
        let path = std::env::temp_dir().join(format!("sharex-http-cancel-test-{}-{nonce}.tmp", std::process::id()));
        let url = format!("http://127.0.0.1:{}/file.bin", addr.port());
        let err = download_file(&job, &url, &path).unwrap_err();
        let _ = tx.send(());
        let _ = handle.join();
        assert!(err.to_string().contains("cancelled"));
        assert!(!path.exists());
    }

    #[test]
    fn download_file_reports_no_progress() {
        // `WebHelpers.DownloadFileAsync` reports no progress, so the job's upload progress never sees the download,
        // not even the end of it.
        let (url, handle) = serve_http(b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\nConnection: close\r\n\r\n12345".to_vec());
        let reports = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let counted = reports.clone();
        let job = Job { progress: Some(Arc::new(move |_| _ = counted.fetch_add(1, Ordering::SeqCst))), ..Default::default() };
        let nonce = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
        let path = std::env::temp_dir().join(format!("sharex-http-progress-test-{}-{nonce}.tmp", std::process::id()));
        download_file(&job, &url, &path).unwrap();
        handle.join().unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"12345");
        let _ = std::fs::remove_file(&path);
        assert_eq!(reports.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn progress_reader_counts_a_read_when_the_next_one_starts() {
        let reports = Arc::new(std::sync::Mutex::new(Vec::new()));
        let seen = reports.clone();
        let job = Job { progress: Some(Arc::new(move |p: Progress| seen.lock().unwrap().push(p.position))), ..Default::default() };
        // A 2-byte head, 4 counted bytes and a 2-byte tail; the first read takes the head and the whole file part.
        let mut reader = ProgressReader::new(Cursor::new(b"hhDATAtt".to_vec()).take(8), &job, (2, 6));
        let mut buf = [0u8; 6];
        assert_eq!(reader.read(&mut buf).unwrap(), 6);
        // The file part is read but not written yet: nothing is reported until the next read.
        assert!(reports.lock().unwrap().is_empty());
        assert_eq!(reader.read(&mut buf).unwrap(), 2);
        assert_eq!(*reports.lock().unwrap(), vec![4]);
        assert_eq!(reader.read(&mut buf).unwrap(), 0);
        assert_eq!(*reports.lock().unwrap(), vec![4]);
    }

    #[test]
    fn buffer_size_is_two_to_the_power_kib_within_the_settings_range() {
        assert_eq!(buffer_size_for_power(5), 32 * 1024);
        assert_eq!(buffer_size_for_power(0), 1024);
        assert_eq!(buffer_size_for_power(13), 8 * 1024 * 1024);
        assert_eq!(buffer_size_for_power(-1), 1024);
        assert_eq!(buffer_size_for_power(40), 8 * 1024 * 1024);
    }

    #[test]
    fn progress_reader_reads_a_buffer_at_a_time() {
        let job = Job::default();
        let data = vec![7u8; buffer_size() + 10];
        let mut reader = ProgressReader::new(Cursor::new(data.clone()).take(data.len() as u64), &job, (0, data.len() as u64));
        let mut buf = vec![0u8; data.len() * 2];
        assert_eq!(reader.read(&mut buf).unwrap(), buffer_size());
        assert_eq!(reader.read(&mut buf).unwrap(), 10);
    }

    #[test]
    fn download_bytes_handles_success_cancellation_and_limits() {
        let payload = b"hello-image-bytes";
        let ok_resp = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", payload.len())
            .into_bytes()
            .into_iter()
            .chain(payload.iter().copied())
            .collect();
        let (url, handle) = serve_http(ok_resp);
        let got = download_bytes(&Job::default(), &url, 64).unwrap();
        assert_eq!(got, payload);
        handle.join().unwrap();

        let cancelled_job = Job { cancel: Arc::new(AtomicBool::new(true)), ..Default::default() };
        let err = download_bytes(&cancelled_job, "http://127.0.0.1:1/x.png", 64).unwrap_err();
        assert!(err.to_string().contains("cancelled"));

        let oversized_len_resp = b"HTTP/1.1 200 OK\r\nContent-Length: 100\r\nConnection: close\r\n\r\nhello".to_vec();
        let (url, handle) = serve_http(oversized_len_resp);
        let err = download_bytes(&Job::default(), &url, 16).unwrap_err();
        assert!(err.to_string().contains("exceeds maximum allowed size"));
        handle.join().unwrap();

        let chunked_oversized = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n15\r\n0123456789abcdef01234\r\n0\r\n\r\n".to_vec();
        let (url, handle) = serve_http(chunked_oversized);
        let err = download_bytes(&Job::default(), &url, 16).unwrap_err();
        assert!(err.to_string().contains("exceeds maximum allowed size"));
        handle.join().unwrap();
    }

    #[test]
    fn proxy_settings_debug_redacts_password() {
        let proxy = ProxySettings {
            method: "Manual".into(),
            host: "proxy.example.com".into(),
            port: 8080,
            username: "alice".into(),
            password: "PROXY-SECRET-PASSWORD".into(),
        };
        let dbg = format!("{proxy:?}");
        assert!(dbg.contains("proxy.example.com") && dbg.contains("alice"));
        assert!(!dbg.contains("PROXY-SECRET-PASSWORD"), "{dbg}");
    }
}
