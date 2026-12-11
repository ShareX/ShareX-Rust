//! A lock on a file, so that two processes do not write the same settings file at once (#1817).
//!
//! The lock is the one the operating system keeps for the file: `flock` on Linux and macOS, `LockFileEx` on
//! Windows. It is taken on a file of its own next to the file it protects (`UploadersConfig.json.lock`), so that
//! writing the settings file does not touch the lock.
//!
//! The lock of a file is shared by the threads of the process: the first [`FileLock`] takes the lock of that
//! file and the others wait for it. A lock taken while the thread already holds the lock of that same file is that
//! same lock, so a save that saves again does not wait for itself. The lock of another file is a lock of its own.

use std::fs::{File, OpenOptions};
use std::io;
use std::marker::PhantomData;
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

/// The locks this process holds: the file each one is taken on.
static PROCESS: Mutex<Vec<(PathBuf, File)>> = Mutex::new(Vec::new());
static PROCESS_RELEASED: Condvar = Condvar::new();

/// A lock this thread holds: the lock file as the path it was taken on gives it, and the path it resolves to.
#[derive(Clone)]
struct Held {
    /// The lock file as the path it was taken on gives it.
    path: PathBuf,
    /// The path the lock file resolves to: two paths to the same file are one lock.
    canonical: PathBuf,
}

impl Held {
    /// Whether this is the lock of `path`, or of the file `path` resolves to.
    fn is(&self, path: &Path, canonical: &Path) -> bool {
        self.path == path || self.canonical == canonical
    }
}

thread_local! {
    /// The locks this thread holds: a lock taken while the thread holds the lock of that same file is that same
    /// lock, and not one of another file.
    static HELD: std::cell::RefCell<Vec<Held>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// The lock is given up on the thread that took it, so it must not be sent to another thread. This check is in
/// the type: the code below does not compile when `FileLock` is `Send`, which would be a mistake to make.
const _: fn() = || {
    trait AmbiguousIfSend<A> {
        fn some_item() {}
    }
    struct Invalid;
    impl<T: ?Sized> AmbiguousIfSend<()> for T {}
    impl<T: ?Sized + Send> AmbiguousIfSend<Invalid> for T {}
    let _ = <FileLock as AmbiguousIfSend<_>>::some_item;
};

/// A lock on a file: the file stays locked until this is dropped.
pub struct FileLock {
    /// Whether this is the lock of the file itself. A lock taken while the thread holds one is not.
    own: bool,
    /// The lock file this lock is on.
    held: Held,
    /// The lock is given up on the thread that took it: it cannot be sent to another one, where the thread that
    /// holds the lock is not the one that took it.
    _not_send: PhantomData<*const ()>,
}

impl FileLock {
    /// Takes the lock of `path` and waits until it is free.
    pub fn acquire(path: &Path) -> io::Result<Self> {
        let lock_file = lock_path(path);
        // The folder of the lock file is made first: the path it resolves to is then the same every time.
        ensure_dir(&lock_file);
        let canonical = canonical_path(&lock_file);
        // A lock this thread holds on this file is shared: taking it again would wait for itself. The lock of
        // another file is a lock of its own.
        if HELD.with(|state| state.borrow().iter().any(|held| held.is(&lock_file, &canonical))) {
            let held = Held { path: lock_file, canonical };
            HELD.with(|state| state.borrow_mut().push(held.clone()));
            return Ok(Self { own: false, held, _not_send: PhantomData });
        }
        let mut process = PROCESS.lock().unwrap_or_else(|e| e.into_inner());
        // Another thread of this process holds the lock of this file: wait for it.
        while process.iter().any(|(held, _)| held == &canonical) {
            process = PROCESS_RELEASED.wait(process).unwrap_or_else(|e| e.into_inner());
        }
        let file = open(&lock_file)?;
        // The lock of the operating system: another process holds it until it has written the file.
        platform::lock(&file)?;
        process.push((canonical.clone(), file));
        let held = Held { path: lock_file, canonical };
        HELD.with(|state| state.borrow_mut().push(held.clone()));
        Ok(Self { own: true, held, _not_send: PhantomData })
    }
}

impl Drop for FileLock {
    fn drop(&mut self) {
        if !self.own {
            // The lock of the file is still held: only this one is given up.
            HELD.with(|state| {
                let mut locks = state.borrow_mut();
                if let Some(at) = locks.iter().rposition(|h| h.is(&self.held.path, &self.held.canonical)) {
                    locks.remove(at);
                }
            });
            return;
        }
        HELD.with(|state| state.borrow_mut().retain(|h| !h.is(&self.held.path, &self.held.canonical)));
        let mut process = PROCESS.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(at) = process.iter().position(|(held, _)| held == &self.held.canonical) {
            let (_, file) = process.remove(at);
            platform::unlock(&file);
        }
        PROCESS_RELEASED.notify_all();
    }
}

/// Opens the lock file, creating it when it is not there yet.
fn open(path: &Path) -> io::Result<File> {
    ensure_dir(path);
    OpenOptions::new().read(true).write(true).create(true).truncate(false).open(path)
}

/// Makes the folder of the lock file, so that the path the lock file resolves to is the same every time.
fn ensure_dir(path: &Path) {
    if let Some(dir) = path.parent()
        && !dir.as_os_str().is_empty()
    {
        let _ = std::fs::create_dir_all(dir);
    }
}

/// The path the lock file resolves to: two paths to the same file are one lock. The file itself when it is there,
/// the folder it is in otherwise.
fn canonical_path(path: &Path) -> PathBuf {
    if let Ok(canonical) = path.canonicalize() {
        return canonical;
    }
    if let Some(dir) = path.parent()
        && let Ok(canonical) = dir.canonicalize()
        && let Some(name) = path.file_name()
    {
        return canonical.join(name);
    }
    path.to_path_buf()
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

    #[test]
    fn the_lock_of_another_file_is_a_lock_of_its_own() {
        let dir = std::env::temp_dir().join(format!("sharex-uploaders-lock-other-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let settings = dir.join("UploadersConfig.json");
        let other = dir.join("OtherConfig.json");
        {
            let _lock = FileLock::acquire(&settings).unwrap();
            // The lock of another file is not the lock this thread holds: it is really taken.
            let other_lock = FileLock::acquire(&other).unwrap();
            assert!(holds(&other), "the lock of the other file was not taken");
            drop(other_lock);
            assert!(!holds(&other), "the lock of the other file was not given up");
            assert!(holds(&settings), "the lock of the settings file was given up");
        }
        assert!(!holds(&settings), "the lock of the settings file is still held");
        std::fs::remove_dir_all(&dir).ok();
    }

    /// Whether this process holds the lock of `path`.
    fn holds(path: &Path) -> bool {
        let canonical = canonical_path(&lock_path(path));
        PROCESS.lock().unwrap().iter().any(|(held, _)| held == &canonical)
    }
}
