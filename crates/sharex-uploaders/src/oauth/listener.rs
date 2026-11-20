//! Localhost loopback HTTP redirect listener for browser-based OAuth sign-in
//! (`ShareX.UploadersLib/OAuth/OAuthListener.cs` + `Resources/OAuthCallbackPage.html`).

use crate::crypto;
use crate::http::Job;
use crate::oauth::oauth2::{self, OAuth2ClientConfig};
use crate::oauth::OAuth2Info;
use crate::url;
use sharex_l10n::{tr, uploaders as s};
use std::io::{Read as _, Write as _};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

const CALLBACK_PAGE_HTML: &str = r#"<!DOCTYPE html>
<html lang="en">

<head>
    <meta charset="utf-8">
    <meta name="viewport" content="width=device-width, initial-scale=1">
    <title>Authorization - ShareX</title>
    <style>
        body {
            background-color: #242424;
            color: #fafafa;
            font-family: Arial, sans-serif;
            text-align: center;
        }

        .container {
            position: absolute;
            top: 50%;
            left: 50%;
            transform: translate(-50%, -50%);
        }

        .container h1 {
            margin: 0px 0px 30px 0px;
            font-size: 80px;
        }

        .container p {
            font-size: 20px;
        }
    </style>
</head>

<body>
    <div class="container">
        <h1>ShareX</h1>
        <p>{0}</p>
        <p>You can now close this page.</p>
    </div>
</body>

</html>"#;

/// Result received from the OAuth provider's loopback redirect.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OAuthCallback {
    pub code: String,
    pub state: String,
}

/// Errors that can occur while waiting for an OAuth browser callback.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OAuthListenerError {
    Bind(String),
    Cancelled,
    Timeout,
    InvalidState,
    AuthorizationFailed(String),
    Io(String),
}

impl std::fmt::Display for OAuthListenerError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Bind(m) => write!(f, "cannot bind loopback OAuth listener: {m}"),
            Self::Cancelled => write!(f, "authorization was cancelled"),
            Self::Timeout => write!(f, "timed out waiting for browser authorization"),
            Self::InvalidState => write!(f, "{}", tr(s::OAuthListener_Invalid_state_parameter)),
            Self::AuthorizationFailed(m) => write!(f, "{m}"),
            Self::Io(m) => write!(f, "OAuth loopback I/O error: {m}"),
        }
    }
}

impl std::error::Error for OAuthListenerError {}

/// One-shot loopback HTTP listener (`http://127.0.0.1:<port>/`) for OAuth 2.0 browser redirects.
pub struct LoopbackListener {
    listener: TcpListener,
    redirect_uri: String,
    state: String,
}

impl LoopbackListener {
    /// Binds an unused ephemeral port on `127.0.0.1` and generates a 32-character CSPRNG `state`.
    pub fn bind() -> Result<Self, OAuthListenerError> {
        let listener = TcpListener::bind("127.0.0.1:0").map_err(|e| OAuthListenerError::Bind(e.to_string()))?;
        let addr = listener.local_addr().map_err(|e| OAuthListenerError::Bind(e.to_string()))?;
        listener.set_nonblocking(true).map_err(|e| OAuthListenerError::Bind(e.to_string()))?;
        let redirect_uri = format!("http://127.0.0.1:{}/", addr.port());
        let state = crypto::random_alphanumeric(32);
        Ok(Self { listener, redirect_uri, state })
    }

    pub fn redirect_uri(&self) -> &str {
        &self.redirect_uri
    }

    pub fn state(&self) -> &str {
        &self.state
    }

    /// Blocks until the browser hits the loopback redirect, `cancel` is set, or `timeout` elapses.
    /// Auxiliary browser requests such as `/favicon.ico` are answered with 404 without aborting the flow.
    pub fn wait_for_callback(&self, cancel: &AtomicBool, timeout: Duration) -> Result<OAuthCallback, OAuthListenerError> {
        let deadline = Instant::now() + timeout;
        loop {
            if cancel.load(Ordering::Relaxed) {
                return Err(OAuthListenerError::Cancelled);
            }
            if Instant::now() >= deadline {
                return Err(OAuthListenerError::Timeout);
            }
            match self.listener.accept() {
                Ok((mut stream, _)) => {
                    let _ = stream.set_nonblocking(false);
                    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
                    let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));
                    if let Some(outcome) = self.handle_connection(&mut stream)? {
                        return outcome;
                    }
                }
                Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(25));
                }
                Err(e) => return Err(OAuthListenerError::Io(e.to_string())),
            }
        }
    }

    fn handle_connection(&self, stream: &mut TcpStream) -> Result<Option<Result<OAuthCallback, OAuthListenerError>>, OAuthListenerError> {
        let mut buf = [0u8; 8192];
        let mut total = 0usize;
        while total < buf.len() {
            match stream.read(&mut buf[total..]) {
                Ok(0) => break,
                Ok(n) => {
                    total += n;
                    if buf[..total].windows(4).any(|w| w == b"\r\n\r\n") {
                        break;
                    }
                }
                Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock || e.kind() == std::io::ErrorKind::TimedOut => break,
                Err(e) => return Err(OAuthListenerError::Io(e.to_string())),
            }
        }
        let head = String::from_utf8_lossy(&buf[..total]);
        let request_line = head.lines().next().unwrap_or("");
        let target = request_line.split_whitespace().nth(1).unwrap_or("/");
        let path_only = url::remove_query(target);

        // Browsers routinely request /favicon.ico right after loading a localhost URL.
        if path_only == "/favicon.ico" {
            let _ = stream.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
            let _ = stream.flush();
            return Ok(None);
        }

        let query = url::parse_query(target);
        let find = |name: &str| query.iter().find(|(k, _)| k == name).map(|(_, v)| v.clone());
        let query_code = find("code").unwrap_or_default();
        let query_state = find("state").unwrap_or_default();
        let query_error = find("error").unwrap_or_default();
        let query_error_desc = find("error_description").unwrap_or_default();

        let state_ok = crypto::constant_time_eq(query_state.as_bytes(), self.state.as_bytes());
        let (status_text, result) = if !state_ok {
            (tr(s::OAuthListener_Invalid_state_parameter).to_string(), Err(OAuthListenerError::InvalidState))
        } else if !query_code.is_empty() {
            (
                tr(s::OAuthListener_Authorization_completed_successfully).to_string(),
                Ok(OAuthCallback { code: query_code, state: query_state }),
            )
        } else {
            let detail = if !query_error_desc.is_empty() {
                query_error_desc
            } else if !query_error.is_empty() {
                query_error
            } else {
                tr(s::OAuthListener_Authorization_did_not_succeed).to_string()
            };
            (tr(s::OAuthListener_Authorization_did_not_succeed).to_string(), Err(OAuthListenerError::AuthorizationFailed(detail)))
        };

        let body = CALLBACK_PAGE_HTML.replace("{0}", &escape_html(&status_text));
        let response = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        let _ = stream.write_all(response.as_bytes());
        let _ = stream.flush();
        Ok(Some(result))
    }
}

/// Runs a complete browser-based OAuth 2.0 loopback authorization flow (`OAuthListener.ConnectAsync`):
/// binds a loopback listener, builds the authorization URL (including PKCE if configured), opens it via
/// `open_browser` (normally `sharex_core::shell::open_url`), waits for the callback, and exchanges the code
/// for a token.
pub fn authorize_in_browser<F>(
    job: &Job,
    errors: &mut Vec<String>,
    info: &mut OAuth2Info,
    config: &OAuth2ClientConfig,
    open_browser: F,
    timeout: Duration,
) -> Result<(), OAuthListenerError>
where
    F: FnOnce(&str),
{
    let listener = LoopbackListener::bind()?;
    let redirect_uri = listener.redirect_uri().to_string();
    let state = listener.state().to_string();
    let auth_url = oauth2::build_authorization_url(info, config, Some(&redirect_uri), Some(&state));
    open_browser(&auth_url);

    let callback = listener.wait_for_callback(&job.cancel, timeout)?;
    if oauth2::exchange_code(job, errors, info, config, &callback.code, Some(&redirect_uri)) {
        Ok(())
    } else {
        Err(OAuthListenerError::AuthorizationFailed("token exchange failed".into()))
    }
}

fn escape_html(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}
