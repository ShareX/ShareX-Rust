//! What differs between systems in the editor's core (AGENTS.md rule 7): only the file system's error codes.

/// Whether a file system error is Windows' sharing violation (another program has the file open), which .NET reports
/// as an `IOException` naming the file. Other systems have no such error.
pub(crate) fn is_sharing_violation(error: &std::io::Error) -> bool {
    #[cfg(windows)]
    {
        // ERROR_SHARING_VIOLATION (.NET gives a lock violation the system's own message).
        error.raw_os_error() == Some(32)
    }
    #[cfg(not(windows))]
    {
        let _ = error;
        false
    }
}

/// What .NET puts after the quoted path of a file system error it has no sentence for: a full stop on Windows
/// (`Win32Marshal`), nothing on other systems (`Interop.IOErrors`).
pub(crate) const IO_ERROR_END: &str = if cfg!(windows) { "." } else { "" };

/// A sharing violation as the system reports it, for tests.
#[cfg(test)]
pub(crate) fn sharing_violation() -> Option<std::io::Error> {
    #[cfg(windows)]
    {
        Some(std::io::Error::from_raw_os_error(32))
    }
    #[cfg(not(windows))]
    {
        None
    }
}
