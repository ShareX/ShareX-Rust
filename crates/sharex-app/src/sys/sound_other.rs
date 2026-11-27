//! Sounds on macOS and Linux: not played yet. The reference plays them with `System.Media.SoundPlayer`, which is
//! Windows only, so it is silent on these systems too.

use std::path::Path;

/// Whether this system plays sounds at all.
pub const AVAILABLE: bool = false;

/// Does nothing; returns `false`.
pub fn play_wav(_data: &'static [u8]) -> bool {
    false
}

/// Does nothing; returns `false`.
pub fn play_file(_path: &Path) -> bool {
    false
}
