//! A lock on a file, so that two processes do not write the same settings file at once (#1817).
//!
//! The lock is the one the operating system keeps for the file: `flock` on Linux and macOS, `LockFileEx` on
//! Windows. It is taken on a file of its own next to the file it protects (`UploadersConfig.json.lock`), so that
//! writing the settings file does not touch the lock.
//!
//! The lock of a process is shared by its threads: the first [`FileLock`] takes the lock of the file and the
//! others wait for it. A lock taken while the thread already holds one is that same lock, so a save that saves
//! again does not wait for itself.

use std::fs::{File, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Condvar, Mutex};

/// The file the lock of `path` is taken on: `UploadersConfig.json` is locked through
/// `UploadersConfig.json.lock`.
pub fn lock_path(path: &Path) -> PathBuf {
    let mut name = path.file_name().map(|n| n.to_os_string()).unwrap_or_default();
    name.push(".lock");
    match path.parent() {
        Some(dir) if !dir.as_os_str().is_empty() => dir.join(name),
        _ => PathBuf::from(name),
    }
}

/// The lock of this process: whether it is held, and the file it is taken on.
struct ProcessLock {
    held: bool,
    file: Option<File>,
}

static PROCESS: Mutex<ProcessLock> = Mutex::new(ProcessLock { held: false, file: None });
static PROCESS_RELEASED: Condvar = Condvar::new();

thread_local! {
    /// How many locks this thread holds: a lock taken while one is held is that same lock.
    static HELD: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// A lock on a file: the file stays locked until this is dropped.
pub struct FileLock {
    /// Whether this is the lock of the file itself. A lock taken while the thread holds one is not.
    own: bool,
}

impl FileLock {
    /// Takes the lock of `path` and waits until it is free.
    pub fn acquire(path: &Path) -> io::Result<Self> {
        // A lock this thread holds is shared: taking it again would wait for itself.
        let held = HELD.with(|h| h.get());
        if held > 0 {
            HELD.with(|h| h.set(held + 1));
            return Ok(Self { own: false });
        }
        let mut process = PROCESS.lock().unwrap_or_else(|e| e.into_inner());
        // Another thread of this process holds the lock: wait for it.
        while process.held {
            process = PROCESS_RELEASED.wait(process).unwrap_or_else(|e| e.into_inner());
        }
        let file = open(&lock_path(path))?;
        // The lock of the operating system: another process holds it until it has written the file.
        platform::lock(&file)?;
        process.held = true;
        process.file = Some(file);
        HELD.with(|h| h.set(1));
        Ok(Self { own: true })
    }
}

impl Drop for FileLock {
    fn drop(&mut self) {
        if !self.own {
            HELD.with(|h| h.set(h.get().saturating_sub(1)));
            return;
        }
        HELD.with(|h| h.set(0));
        let mut process = PROCESS.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(file) = process.file.take() {
            platform::unlock(&file);
        }
        process.held = false;
        PROCESS_RELEASED.notify_one();
    }
}

/// Opens the lock file, creating it when it is not there yet.
fn open(path: &Path) -> io::Result<File> {
    if let Some(dir) = path.parent()
        && !dir.as_os_str().is_empty()
    {
        std::fs::create_dir_all(dir)?;
    }
    OpenOptions::new().read(true).write(true).create(true).truncate(false).open(path)
}

#[cfg(unix)]
mod platform {
    //! `flock`, which Linux and macOS have.

    use std::fs::File;
    use std::io;
    use std::os::fd::AsRawFd as _;

    /// `LOCK_EX` of `<sys/file.h>`: the lock is exclusive.
    const LOCK_EX: i32 = 2;
    /// `LOCK_UN` of `<sys/file.h>`: the lock is dropped.
    const LOCK_UN: i32 = 8;

    unsafe extern "C" {
        fn flock(fd: i32, operation: i32) -> i32;
    }

    pub fn lock(file: &File) -> io::Result<()> {
        // An advisory lock: the other ShareX takes the same one.
        if unsafe { flock(file.as_raw_fd(), LOCK_EX) } == 0 {
            Ok(())
        } else {
            Err(io::Error::last_os_error())
        }
    }

    pub fn unlock(file: &File) {
        unsafe {
            flock(file.as_raw_fd(), LOCK_UN);
        }
    }
}

#[cfg(windows)]
mod platform {
    //! `LockFileEx`, which Windows has.

    use std::ffi::c_void;
    use std::fs::File;
    use std::io;
    use std::os::windows::io::AsRawHandle as _;

    /// `LOCKFILE_EXCLUSIVE_LOCK` of `<windows.h>`.
    const LOCKFILE_EXCLUSIVE_LOCK: u32 = 0x0000_0002;

    #[repr(C)]
    struct Overlapped {
        internal: usize,
        internal_high: usize,
        offset: u32,
        offset_high: u32,
        event: *mut c_void,
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn LockFileEx(
            file: *mut c_void,
            flags: u32,
            reserved: u32,
            bytes_low: u32,
            bytes_high: u32,
            overlapped: *mut Overlapped,
        ) -> i32;
        fn UnlockFileEx(file: *mut c_void, reserved: u32, bytes_low: u32, bytes_high: u32, overlapped: *mut Overlapped) -> i32;
    }

    pub fn lock(file: &File) -> io::Result<()> {
        let mut overlapped: Overlapped = unsafe { std::mem::zeroed() };
        // The whole file is locked, from its first byte to its last.
        let ok = unsafe { LockFileEx(file.as_raw_handle(), LOCKFILE_EXCLUSIVE_LOCK, 0, u32::MAX, u32::MAX, &mut overlapped) };
        if ok != 0 {
            Ok(())
        } else {
            Err(io::Error::last_os_error())
        }
    }

    pub fn unlock(file: &File) {
        let mut overlapped: Overlapped = unsafe { std::mem::zeroed() };
        unsafe {
            UnlockFileEx(file.as_raw_handle(), 0, u32::MAX, u32::MAX, &mut overlapped);
        }
    }
}

#[cfg(not(any(unix, windows)))]
mod platform {
    //! A platform without a file lock: the settings are written without one.

    use std::fs::File;
    use std::io;

    pub fn lock(_file: &File) -> io::Result<()> {
        Ok(())
    }

    pub fn unlock(_file: &File) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_lock_file_is_next_to_the_file_it_protects() {
        assert_eq!(lock_path(Path::new("/tmp/UploadersConfig.json")), PathBuf::from("/tmp/UploadersConfig.json.lock"));
        assert_eq!(lock_path(Path::new("UploadersConfig.json")), PathBuf::from("UploadersConfig.json.lock"));
    }

    #[test]
    fn a_lock_is_taken_and_given_up_again() {
        let dir = std::env::temp_dir().join(format!("sharex-uploaders-lock-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("UploadersConfig.json");
        {
            let _lock = FileLock::acquire(&path).unwrap();
            assert!(lock_path(&path).exists(), "the lock file is created");
            // A lock taken while the thread holds one is the same lock: it does not wait for itself.
            let again = FileLock::acquire(&path).unwrap();
            drop(again);
        }
        // The lock is given up: it can be taken again.
        let _lock = FileLock::acquire(&path).unwrap();
        std::fs::remove_dir_all(&dir).ok();
    }
}
