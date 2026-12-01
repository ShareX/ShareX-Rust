//! Linux CSPRNG (`getrandom`) and Secret Service via `secret-tool`.

use super::OsSecretError;
use std::ffi::c_void;
use std::io::Write as _;
use std::process::{Command, Stdio};

unsafe extern "C" {
    fn getrandom(buf: *mut c_void, buflen: usize, flags: u32) -> isize;
}

pub fn os_random(mut buf: &mut [u8]) -> std::io::Result<()> {
    while !buf.is_empty() {
        let n = unsafe { getrandom(buf.as_mut_ptr().cast(), buf.len(), 0) };
        if n < 0 {
            let err = std::io::Error::last_os_error();
            if err.kind() == std::io::ErrorKind::Interrupted {
                continue;
            }
            return Err(err);
        }
        if n == 0 {
            return Err(std::io::Error::new(
                std::io::ErrorKind::UnexpectedEof,
                "getrandom returned 0",
            ));
        }
        buf = &mut buf[n as usize..];
    }
    Ok(())
}

fn is_unavailable_stderr(stderr: &str) -> bool {
    let lower = stderr.to_ascii_lowercase();
    lower.contains("cannot autolaunch d-bus")
        || lower.contains("no such interface")
        || lower.contains("org.freedesktop.secrets")
        || lower.contains("dbus")
        || lower.contains("not provided by any .service files")
        || lower.contains("failed to connect to bus")
}

pub fn secret_get(service: &str, account: &str) -> Result<Option<String>, OsSecretError> {
    let out = Command::new("secret-tool")
        .args(["lookup", "service", service, "account", account])
        .stdin(Stdio::null())
        .output()
        .map_err(|e| OsSecretError::Unavailable(format!("secret-tool not available: {e}")))?;
    if out.status.success() {
        let text = String::from_utf8(out.stdout)
            .map_err(|e| OsSecretError::Backend(format!("secret-tool output is not UTF-8: {e}")))?;
        return Ok(Some(text));
    }
    let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
    if stderr.is_empty() && out.status.code() == Some(1) {
        return Ok(None);
    }
    if is_unavailable_stderr(&stderr) {
        return Err(OsSecretError::Unavailable(stderr));
    }
    Err(OsSecretError::Backend(format!("secret-tool lookup failed: {stderr}")))
}

pub fn secret_set(service: &str, account: &str, secret: &str) -> Result<(), OsSecretError> {
    let label = format!("{service} ({account})");
    let mut child = Command::new("secret-tool")
        .args(["store", "--label", &label, "service", service, "account", account])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| OsSecretError::Unavailable(format!("secret-tool not available: {e}")))?;

    if let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(secret.as_bytes())
            .map_err(|e| OsSecretError::Backend(format!("writing secret to secret-tool failed: {e}")))?;
    }
    let out = child
        .wait_with_output()
        .map_err(|e| OsSecretError::Backend(format!("waiting for secret-tool failed: {e}")))?;
    if out.status.success() {
        return Ok(());
    }
    let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
    if is_unavailable_stderr(&stderr) {
        return Err(OsSecretError::Unavailable(stderr));
    }
    Err(OsSecretError::Backend(format!("secret-tool store failed: {stderr}")))
}

pub fn secret_delete(service: &str, account: &str) -> Result<(), OsSecretError> {
    let out = Command::new("secret-tool")
        .args(["clear", "service", service, "account", account])
        .stdin(Stdio::null())
        .output()
        .map_err(|e| OsSecretError::Unavailable(format!("secret-tool not available: {e}")))?;
    if out.status.success() {
        return Ok(());
    }
    let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
    if is_unavailable_stderr(&stderr) {
        return Err(OsSecretError::Unavailable(stderr));
    }
    Err(OsSecretError::Backend(format!("secret-tool clear failed: {stderr}")))
}
