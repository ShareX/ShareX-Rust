//! Cross-platform FFmpeg CLI recording runner, segment concatenation, and two-pass encoding.
//!
//! Stub module ready for SR-05 (#592).

use crate::{RecorderBackend, RecorderCallbacks, RecordingOptions};
use anyhow::{Result, bail};
use sharex_core::settings::FFmpegOptions;

/// Creates an FFmpeg CLI recorder backend (`ScreenRecordUseNative = false` or `SHAREX_BACKEND_RECORD=ffmpeg`).
pub fn create_ffmpeg_recorder(
    _options: RecordingOptions,
    _ffmpeg: FFmpegOptions,
    _callbacks: RecorderCallbacks,
) -> Result<Box<dyn RecorderBackend>> {
    bail!("FFmpeg CLI screen recorder backend is not yet implemented (tracked in #592).")
}
