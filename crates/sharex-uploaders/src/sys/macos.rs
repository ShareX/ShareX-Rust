//! macOS CSPRNG (`arc4random_buf`) and Keychain via `/usr/bin/security`.

use super::OsSecretError;
use std::ffi::c_void;
use std::io::Write as _;
use std::process::{Command, Stdio};

/// `errSecInteractionNotAllowed` (locked/headless Keychain).
const ERR_SEC_INTERACTION_NOT_ALLOWED: i32 = 36;
/// `errSecItemNotFound`.
const ERR_SEC_ITEM_NOT_FOUND: i32 = 44;

unsafe extern "C" {
    fn arc4random_buf(buf: *mut c_void, nbytes: usize);
}

pub fn os_random(buf: &mut [u8]) -> std::io::Result<()> {
    if !buf.is_empty() {
        unsafe { arc4random_buf(buf.as_mut_ptr().cast(), buf.len()) };
    }
    Ok(())
}

fn quote_security_arg(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' | '\\' => {
                out.push('\\');
                out.push(ch);
            }
            '\n' | '\r' => {}
            _ => out.push(ch),
        }
    }
    out.push('"');
    out
}

/// Strips only the single trailing newline (`\n`, and an optional preceding `\r`) printed by `security -w`,
/// preserving legitimate trailing newlines in the secret itself.
fn strip_security_newline(s: &str) -> &str {
    match s.strip_suffix('\n') {
        Some(rest) => rest.strip_suffix('\r').unwrap_or(rest),
        None => s,
    }
}

fn is_interaction_not_allowed(code: Option<i32>, stderr: &str) -> bool {
    code == Some(ERR_SEC_INTERACTION_NOT_ALLOWED)
        || stderr.to_ascii_lowercase().contains("user interaction is not allowed")
}

pub fn secret_get(service: &str, account: &str) -> Result<Option<String>, OsSecretError> {
    let out = Command::new("/usr/bin/security")
        .args(["find-generic-password", "-s", service, "-a", account, "-w"])
        .stdin(Stdio::null())
        .output()
        .map_err(|e| OsSecretError::Unavailable(format!("cannot run /usr/bin/security: {e}")))?;
    if out.status.success() {
        let text = String::from_utf8(out.stdout)
            .map_err(|e| OsSecretError::Backend(format!("keychain output is not UTF-8: {}", e.utf8_error())))?;
        return Ok(Some(strip_security_newline(&text).to_string()));
    }
    let code = out.status.code();
    if code == Some(ERR_SEC_ITEM_NOT_FOUND) {
        return Ok(None);
    }
    let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
    if is_interaction_not_allowed(code, &stderr) {
        return Err(OsSecretError::Unavailable(format!("keychain interaction not allowed: {stderr}")));
    }
    Err(OsSecretError::Backend(format!("security find-generic-password failed: {stderr}")))
}

pub fn secret_set(service: &str, account: &str, secret: &str) -> Result<(), OsSecretError> {
    // Use interactive mode (`security -i`) so the secret is sent over stdin and never appears in argv.
    let mut child = Command::new("/usr/bin/security")
        .arg("-i")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| OsSecretError::Unavailable(format!("cannot run /usr/bin/security: {e}")))?;

    let hex_secret: String = secret.as_bytes().iter().map(|b| format!("{b:02x}")).collect();
    let cmd = format!(
        "add-generic-password -U -s {} -a {} -X {hex_secret}\n",
        quote_security_arg(service),
        quote_security_arg(account)
    );
    if let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(cmd.as_bytes())
            .map_err(|e| OsSecretError::Backend(format!("writing to /usr/bin/security failed: {e}")))?;
    }
    let out = child
        .wait_with_output()
        .map_err(|e| OsSecretError::Backend(format!("waiting for /usr/bin/security failed: {e}")))?;
    if out.status.success() {
        return Ok(());
    }
    let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
    if is_interaction_not_allowed(out.status.code(), &stderr) {
        return Err(OsSecretError::Unavailable(format!("keychain interaction not allowed: {stderr}")));
    }
    Err(OsSecretError::Backend(format!("security add-generic-password failed: {stderr}")))
}

pub fn secret_delete(service: &str, account: &str) -> Result<(), OsSecretError> {
    let out = Command::new("/usr/bin/security")
        .args(["delete-generic-password", "-s", service, "-a", account])
        .stdin(Stdio::null())
        .output()
        .map_err(|e| OsSecretError::Unavailable(format!("cannot run /usr/bin/security: {e}")))?;
    let code = out.status.code();
    if out.status.success() || code == Some(ERR_SEC_ITEM_NOT_FOUND) {
        return Ok(());
    }
    let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
    if is_interaction_not_allowed(code, &stderr) {
        return Err(OsSecretError::Unavailable(format!("keychain interaction not allowed: {stderr}")));
    }
    Err(OsSecretError::Backend(format!("security delete-generic-password failed: {stderr}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strip_security_newline_removes_at_most_one_line_ending() {
        assert_eq!(strip_security_newline("secret\n"), "secret");
        assert_eq!(strip_security_newline("secret\r\n"), "secret");
        assert_eq!(strip_security_newline("secret\n\n"), "secret\n");
        assert_eq!(strip_security_newline("secret\r\n\n"), "secret\r\n");
        assert_eq!(strip_security_newline("secret\r"), "secret\r");
        assert_eq!(strip_security_newline(""), "");
        assert!(is_interaction_not_allowed(Some(36), ""));
        assert!(is_interaction_not_allowed(Some(1), "User interaction is not allowed."));
        assert!(!is_interaction_not_allowed(Some(51), "other error"));
    }
}
