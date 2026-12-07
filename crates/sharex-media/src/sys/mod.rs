//! Platform code (R003 §6 rule 4): the media engine of each system.

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::*;

// Linux and macOS play through the FFmpeg executable; only the sound output differs.
#[cfg(any(target_os = "linux", target_os = "macos"))]
mod ffmpeg;
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub use ffmpeg::*;

#[cfg(target_os = "linux")]
mod pulse;
#[cfg(target_os = "linux")]
use pulse as audio;

#[cfg(target_os = "macos")]
mod coreaudio;
#[cfg(target_os = "macos")]
use coreaudio as audio;

#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
mod other;
#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
pub use other::*;
