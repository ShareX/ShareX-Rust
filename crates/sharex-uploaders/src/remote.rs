//! What the FTP, FTPS and SFTP transfers share: the options, the small trait the UI calls, the plan of an upload (its
//! remote path and URL) and the result of a connection test.
//!
//! Nothing here opens a window or a real server on its own; the transfers live in `ftp_client` and `sftp`.

use crate::ftp::{FtpAccount, FtpProtocol};
use crate::http::Job;
use crate::result::UploadResult;
use sharex_core::name_parser::NameParserType;
use std::path::PathBuf;
use std::time::Duration;

/// How a transfer connects.
#[derive(Clone, Debug)]
pub struct TransferOptions {
    /// Where SFTP keeps the host keys it trusted (trust on first use). Without it an SFTP connection is refused: a host
    /// key is never accepted without being remembered.
    pub known_hosts: Option<PathBuf>,
    /// Connect, login and each read or write of the data.
    pub timeout: Duration,
    /// How long active-mode FTP waits for the server to open the data connection. A cancel cannot end this wait (the
    /// accept loop is inside the FTP library), so it is also the longest a cancel can take in active mode.
    pub active_accept_timeout: Duration,
}

impl Default for TransferOptions {
    fn default() -> Self {
        Self { known_hosts: None, timeout: Duration::from_secs(30), active_accept_timeout: Duration::from_secs(10) }
    }
}

/// The SSH host key a connection test saw.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HostKeyInfo {
    pub algorithm: String,
    /// `SHA256:...`, as `ssh-keygen -l` prints it.
    pub fingerprint: String,
    /// The key was not known before and is now remembered.
    pub newly_trusted: bool,
}

/// The result of [`RemoteTransfer::test_connection`]: a short message for the user, never with a credential.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConnectionTest {
    pub ok: bool,
    pub message: String,
    pub host_key: Option<HostKeyInfo>,
}

/// An FTP, FTPS or SFTP account that can upload a file and be tested. The settings UI and the upload task call this
/// and nothing protocol specific.
pub trait RemoteTransfer: Send + Sync {
    /// Connects and logs in, and says what happened. It creates nothing and uploads nothing.
    fn test_connection(&self, job: &Job) -> ConnectionTest;
    /// Uploads `data` as `file_name` into the account's sub folder (created when missing) and returns the URL.
    fn upload(&self, job: &Job, data: &[u8], file_name: &str) -> UploadResult;
}

/// The transfer for an account's protocol.
pub fn transfer_for(account: &FtpAccount, options: &TransferOptions) -> Box<dyn RemoteTransfer> {
    match account.protocol {
        FtpProtocol::FTP | FtpProtocol::FTPS => Box::new(crate::ftp_client::FtpTransfer::new(account.clone(), options.clone())),
        FtpProtocol::SFTP => Box::new(crate::sftp::SftpTransfer::new(account.clone(), options.clone())),
    }
}

/// Uploads with the account's own protocol.
pub fn upload(job: &Job, account: &FtpAccount, options: &TransferOptions, data: &[u8], file_name: &str) -> UploadResult {
    transfer_for(account, options).upload(job, data, file_name)
}

/// Tests the account's connection.
pub fn test_connection(job: &Job, account: &FtpAccount, options: &TransferOptions) -> ConnectionTest {
    transfer_for(account, options).test_connection(job)
}

/// Where a file goes and the URL it gets, decided before anything is sent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Plan {
    pub remote_path: String,
    pub url: String,
}

impl Plan {
    /// FTP and FTPS build the sub folder with the file path name parser, SFTP with the URL one (`FTP.cs` and `SFTP.cs`).
    pub(crate) fn new(account: &FtpAccount, file_name: &str) -> Result<Self, String> {
        let kind = if account.protocol == FtpProtocol::SFTP { NameParserType::Url } else { NameParserType::FilePath };
        let sub = account.sub_folder_path(None, kind);
        let remote_path = crate::url::combine(&sub, file_name);
        let url = account.uri_path(file_name, Some(&sub))?;
        Ok(Self { remote_path, url })
    }
}

/// Removes the account's secrets from a message before it is shown or logged.
pub(crate) fn redact(account: &FtpAccount, text: &str) -> String {
    let mut out = text.to_string();
    for secret in [&account.password, &account.passphrase].into_iter().flatten() {
        if secret.len() >= 3 {
            out = out.replace(secret.as_str(), "***");
        }
    }
    out
}

/// A failure result: no URL and one error.
pub(crate) fn failure(account: &FtpAccount, message: &str) -> UploadResult {
    UploadResult::error(redact(account, message))
}

/// The prefix legacy `JsonEncrypt` writes on Windows: the value is encrypted with DPAPI for that user and machine.
const DPAPI_PREFIX: &str = "$DPAPIEncrypted$";

/// Checks what every connection needs before it opens a socket: a host without spaces, and credentials that are not
/// still encrypted by the Windows data protection API (they cannot be read here and must never be sent).
pub(crate) fn check_account(account: &FtpAccount) -> Result<(), String> {
    let host = account.host();
    if host.trim().is_empty() {
        return Err("The host is empty.".into());
    }
    if host.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err("The host must not contain spaces.".into());
    }
    for (what, value) in [("password", &account.password), ("key passphrase", &account.passphrase)] {
        if value.as_deref().is_some_and(|v| v.starts_with(DPAPI_PREFIX)) {
            return Err(format!("The saved {what} was encrypted by Windows and cannot be read here. Enter the {what} again in the account's settings."));
        }
    }
    Ok(())
}
