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

/// Whether this platform provides the Windows Data Protection API (`CryptProtectData` / `CryptUnprotectData`).
pub const HAS_DPAPI: bool = cfg!(target_os = "windows");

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

/// The proxy the operating system's settings give for the request URL `target`, as `http://host:port`, or none to go
/// direct: on Windows the user's Internet Options (auto-detection, setup script, manual proxy and bypass list), read
/// through WinHTTP as .NET reads them for the C# app. Elsewhere none: .NET reads the environment variables there,
/// which the caller already did (on macOS .NET also reads the system configuration; not done yet, #136).
pub fn system_proxy(target: &str) -> Option<String> {
    #[cfg(target_os = "windows")]
    return windows::system_proxy(target);
    #[cfg(not(target_os = "windows"))]
    {
        let _ = target;
        None
    }
}

/// Restricts `path` to owner-only read/write permissions (`0600`) on Unix platforms.
pub fn set_owner_only_permissions(path: &Path) -> std::io::Result<()> {
    sharex_core::sys::set_owner_only_permissions(path)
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

/// Encrypts `data` with DPAPI for the current user, as legacy ShareX's `DPAPI.Encrypt` does. `None` off Windows,
/// where DPAPI does not exist.
pub fn dpapi_protect(data: &[u8]) -> Option<Vec<u8>> {
    #[cfg(target_os = "windows")]
    return windows::dpapi_protect(data);
    #[cfg(not(target_os = "windows"))]
    {
        let _ = data;
        None
    }
}

/// DPAPI for the current user with `entropy`, for ShareX's own files. An error off Windows.
pub fn dpapi_protect_with_entropy(data: &[u8], entropy: &[u8]) -> Result<Vec<u8>, String> {
    #[cfg(target_os = "windows")]
    return windows::dpapi_protect_with_entropy(data, entropy).map_err(|e| format!("CryptProtectData failed (Win32 error {e})"));
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (data, entropy);
        Err("DPAPI exists only on Windows".into())
    }
}

/// Opens a blob of [`dpapi_protect_with_entropy`]. An error off Windows.
pub fn dpapi_unprotect_with_entropy(blob: &[u8], entropy: &[u8]) -> Result<Vec<u8>, String> {
    #[cfg(target_os = "windows")]
    return windows::dpapi_unprotect_with_entropy(blob, entropy).map_err(|e| format!("CryptUnprotectData failed (Win32 error {e})"));
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (blob, entropy);
        Err("DPAPI exists only on Windows".into())
    }
}
