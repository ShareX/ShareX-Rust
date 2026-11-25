//! Platform code of the single instance channel (R003 §6 rule 4): a Unix domain socket on Linux and macOS, a named pipe on
//! Windows. Both offer the same small surface: [`Listener::bind`] (the instance lock is the first bind), [`Listener::accept`],
//! [`connect`] and a [`Stream`] that reads and writes lines.

#[cfg(unix)]
mod unix;
#[cfg(unix)]
pub use unix::*;

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::*;
