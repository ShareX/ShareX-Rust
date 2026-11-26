//! Native Windows recording backend skeleton (SR-02, #589: WGC + D3D11 + WASAPI + Media Foundation).

use crate::{AudioDevice, CameraDevice, RecorderBackend, RecorderCallbacks, RecordingOptions};
use anyhow::{Result, bail};

pub(crate) fn create_native_recorder(
    _options: RecordingOptions,
    _callbacks: RecorderCallbacks,
) -> Result<Box<dyn RecorderBackend>> {
    bail!("Native Windows screen recorder backend is not yet implemented (tracked in #589).")
}

pub(crate) fn list_system_audio_devices() -> Result<Vec<AudioDevice>> {
    Ok(Vec::new())
}

pub(crate) fn list_microphones() -> Result<Vec<AudioDevice>> {
    Ok(Vec::new())
}

pub(crate) fn default_system_audio_device() -> Result<Option<AudioDevice>> {
    Ok(None)
}

pub(crate) fn default_microphone() -> Result<Option<AudioDevice>> {
    Ok(None)
}

pub(crate) fn list_cameras() -> Result<Vec<CameraDevice>> {
    Ok(Vec::new())
}
