//! Playing a WAV sound on Windows as `System.Media.SoundPlayer.PlaySync` does: `PlaySound` with `SND_SYNC`, from
//! memory (`SND_MEMORY`) or a file (`SND_FILENAME`), and no fallback to the system's default sound (`SND_NODEFAULT`).
//! A sound started while another plays stops the first, as `PlaySound` does for the whole process.

use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use windows_sys::Win32::Media::Audio::{PlaySoundW, SND_FILENAME, SND_MEMORY, SND_NODEFAULT, SND_SYNC};

/// Whether this system plays sounds at all.
pub const AVAILABLE: bool = true;

/// Plays a whole WAV file held in memory, until it ends. Returns whether it played.
pub fn play_wav(data: &'static [u8]) -> bool {
    unsafe { PlaySoundW(data.as_ptr() as *const u16, std::ptr::null_mut(), SND_MEMORY | SND_SYNC | SND_NODEFAULT) != 0 }
}

/// Plays a WAV file, until it ends. Returns whether it played.
pub fn play_file(path: &Path) -> bool {
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    unsafe { PlaySoundW(wide.as_ptr(), std::ptr::null_mut(), SND_FILENAME | SND_SYNC | SND_NODEFAULT) != 0 }
}
