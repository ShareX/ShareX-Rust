//! What differs between systems here: the recovery session's lock file (`Recovery`'s `session.lock`, opened with
//! `FileShare.None` and `FileOptions.DeleteOnClose`).
//!
//! On Windows .NET opens it unshared, so another process can't open it while it is held, and the system deletes it when
//! the handle closes, even in a crash. Elsewhere .NET takes `FileShare.None` as an advisory `flock` (which std's
//! `File::try_lock` also takes), and the file stays after a crash, unlocked. Either way a C# and a Rust editor sharing
//! a settings folder see each other's live sessions as locked.

use std::fs::File;
use std::io;
use std::path::Path;

/// Creates and holds the lock file of a session for as long as the returned file is open.
pub(crate) fn hold_lock(path: &Path) -> io::Result<File> {
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // `FILE_FLAG_DELETE_ON_CLOSE`.
        const DELETE_ON_CLOSE: u32 = 0x0400_0000;
        std::fs::OpenOptions::new().read(true).write(true).create(true).truncate(true).share_mode(0).custom_flags(DELETE_ON_CLOSE).open(path)
    }
    #[cfg(not(windows))]
    {
        let file = std::fs::OpenOptions::new().read(true).write(true).create(true).truncate(true).open(path)?;
        file.try_lock().map_err(|e| match e {
            std::fs::TryLockError::Error(e) => e,
            std::fs::TryLockError::WouldBlock => io::Error::from(io::ErrorKind::WouldBlock),
        })?;
        Ok(file)
    }
}

/// `IsLocked`: whether an editor holds the lock file at `path` (one that can't be opened counts as held, as an
/// `IOException` or `UnauthorizedAccessException` does). A missing file isn't held.
pub(crate) fn is_locked(path: &Path) -> bool {
    if !path.exists() {
        return false;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        std::fs::OpenOptions::new().read(true).write(true).share_mode(0).open(path).is_err()
    }
    #[cfg(not(windows))]
    {
        match std::fs::OpenOptions::new().read(true).write(true).open(path) {
            Ok(file) => file.try_lock().is_err(),
            Err(_) => true,
        }
    }
}
