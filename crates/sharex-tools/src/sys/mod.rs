//! Platform code of the tools (R003 §6 rule 4): one module per system, picked at build time.

#[cfg(any(unix, test))]
mod icmp;

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::*;

#[cfg(unix)]
mod unix;
#[cfg(unix)]
pub use unix::*;

pub(crate) mod borderless_window;
pub(crate) mod inspect_window;
pub(crate) mod mouse_highlighter;
