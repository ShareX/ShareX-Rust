//! Platform-specific primitives for `sharex-uploaders` (CSPRNG, file permissions, OS secret stores and reading
//! values legacy ShareX saved with the Windows data protection API).
//! All `cfg(target_os)` code in this crate lives under `src/sys/`.

use std::path::Path;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "windows")]
mod windows;

/// Error returned by the native OS secret store backend.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OsSecretError {
    /// No OS secret store is available in this environment (e.g. headless Linux without Secret Service).
    Unavailable(String),
    /// The OS secret store is present but returned an error.
    Backend(String),
}

impl std::fmt::Display for OsSecretError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unavailable(msg) => write!(f, "OS secret store unavailable: {msg}"),
            Self::Backend(msg) => write!(f, "OS secret store error: {msg}"),
        }
    }
}

impl std::error::Error for OsSecretError {}

/// Fills `buf` with cryptographically secure random bytes from the OS CSPRNG.
pub fn os_random(buf: &mut [u8]) -> std::io::Result<()> {
    #[cfg(target_os = "windows")]
    return windows::os_random(buf);
    #[cfg(target_os = "macos")]
    return macos::os_random(buf);
    #[cfg(target_os = "linux")]
    return linux::os_random(buf);
    #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
    {
        use std::io::Read as _;
        let mut f = std::fs::File::open("/dev/urandom")?;
        f.read_exact(buf)
    }
}

/// Restricts `path` to owner-only read/write permissions (`0600`) on Unix platforms.
pub fn set_owner_only_permissions(path: &Path) -> std::io::Result<()> {
    #[cfg(target_os = "windows")]
    return windows::set_owner_only_permissions(path);
    #[cfg(target_os = "macos")]
    return macos::set_owner_only_permissions(path);
    #[cfg(target_os = "linux")]
    return linux::set_owner_only_permissions(path);
    #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
    {
        let _ = path;
        Ok(())
    }
}

/// Reads a secret from the native OS secret store.
pub fn os_secret_get(service: &str, account: &str) -> Result<Option<String>, OsSecretError> {
    #[cfg(target_os = "windows")]
    return windows::secret_get(service, account);
    #[cfg(target_os = "macos")]
    return macos::secret_get(service, account);
    #[cfg(target_os = "linux")]
    return linux::secret_get(service, account);
    #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
    {
        let _ = (service, account);
        Err(OsSecretError::Unavailable("unsupported operating system".into()))
    }
}

/// Stores or replaces a secret in the native OS secret store.
pub fn os_secret_set(service: &str, account: &str, secret: &str) -> Result<(), OsSecretError> {
    #[cfg(target_os = "windows")]
    return windows::secret_set(service, account, secret);
    #[cfg(target_os = "macos")]
    return macos::secret_set(service, account, secret);
    #[cfg(target_os = "linux")]
    return linux::secret_set(service, account, secret);
    #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
    {
        let _ = (service, account, secret);
        Err(OsSecretError::Unavailable("unsupported operating system".into()))
    }
}

/// Deletes a secret from the native OS secret store (idempotent if absent).
pub fn os_secret_delete(service: &str, account: &str) -> Result<(), OsSecretError> {
    #[cfg(target_os = "windows")]
    return windows::secret_delete(service, account);
    #[cfg(target_os = "macos")]
    return macos::secret_delete(service, account);
    #[cfg(target_os = "linux")]
    return linux::secret_delete(service, account);
    #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
    {
        let _ = (service, account);
        Err(OsSecretError::Unavailable("unsupported operating system".into()))
    }
}

/// Decrypts a Windows data protection API (DPAPI) blob for the current user, as legacy ShareX's `DPAPI.Decrypt` does
/// (no entropy). `None` off Windows, where DPAPI does not exist, and when Windows refuses the blob (it was made by
/// another user or on another computer).
pub fn dpapi_unprotect(blob: &[u8]) -> Option<Vec<u8>> {
    #[cfg(target_os = "windows")]
    return windows::dpapi_unprotect(blob);
    #[cfg(not(target_os = "windows"))]
    {
        let _ = blob;
        None
    }
}

/// Encrypts `data` with DPAPI for the current user, as legacy ShareX's `DPAPI.Encrypt` does. For the round-trip test.
#[cfg(all(test, target_os = "windows"))]
pub fn dpapi_protect(data: &[u8]) -> Option<Vec<u8>> {
    windows::dpapi_protect(data)
}
