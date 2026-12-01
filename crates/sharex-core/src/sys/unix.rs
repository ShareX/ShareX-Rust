//! Unix file permissions: a file that holds secrets is readable by its owner only (`0600`).

use std::io::Write as _;
use std::os::unix::fs::{OpenOptionsExt as _, PermissionsExt as _};
use std::path::Path;

/// The mode of a file only its owner may read and write.
const OWNER_ONLY: u32 = 0o600;

/// Restricts `path` to owner-only read/write permissions (`0600`).
pub fn set_owner_only_permissions(path: &Path) -> std::io::Result<()> {
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(OWNER_ONLY))
}

/// Writes `bytes` to `path`, which is created with owner-only permissions (`0600`), so the secret it holds is
/// never readable by another user, not even while it is being written.
pub fn write_owner_only(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let mut file = std::fs::OpenOptions::new().write(true).create(true).truncate(true).mode(OWNER_ONLY).open(path)?;
    file.write_all(bytes)?;
    // A file that was there already keeps the mode it had, so it is set again.
    set_owner_only_permissions(path)
}
