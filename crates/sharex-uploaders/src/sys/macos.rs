//! macOS CSPRNG (`/dev/urandom`), `0600` file permissions, and Keychain via `/usr/bin/security`.

use super::OsSecretError;
use std::io::{Read as _, Write as _};
use std::os::unix::fs::PermissionsExt as _;
use std::path::Path;
use std::process::{Command, Stdio};

pub fn os_random(buf: &mut [u8]) -> std::io::Result<()> {
    let mut f = std::fs::File::open("/dev/urandom")?;
    f.read_exact(buf)
}

pub fn set_owner_only_permissions(path: &Path) -> std::io::Result<()> {
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))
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

pub fn secret_get(service: &str, account: &str) -> Result<Option<String>, OsSecretError> {
    let out = Command::new("/usr/bin/security")
        .args(["find-generic-password", "-s", service, "-a", account, "-w"])
        .stdin(Stdio::null())
        .output()
        .map_err(|e| OsSecretError::Unavailable(format!("cannot run /usr/bin/security: {e}")))?;
    if out.status.success() {
        let text = String::from_utf8(out.stdout)
            .map_err(|e| OsSecretError::Backend(format!("keychain output is not UTF-8: {e}")))?;
        return Ok(Some(text.trim_end_matches(['\r', '\n']).to_string()));
    }
    // Exit code 44 = errSecItemNotFound
    if out.status.code() == Some(44) {
        return Ok(None);
    }
    let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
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
        Ok(())
    } else {
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
        Err(OsSecretError::Backend(format!("security add-generic-password failed: {stderr}")))
    }
}

pub fn secret_delete(service: &str, account: &str) -> Result<(), OsSecretError> {
    let out = Command::new("/usr/bin/security")
        .args(["delete-generic-password", "-s", service, "-a", account])
        .stdin(Stdio::null())
        .output()
        .map_err(|e| OsSecretError::Unavailable(format!("cannot run /usr/bin/security: {e}")))?;
    if out.status.success() || out.status.code() == Some(44) {
        Ok(())
    } else {
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
        Err(OsSecretError::Backend(format!("security delete-generic-password failed: {stderr}")))
    }
}
