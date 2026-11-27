//! Screen recording workflow, setup bar, live control bar and region border (`ScreenRecordManager`,
//! `ScreenRecorderBarWindow`, `ScreenRecordWindow`, `RecordingRegionBorder`).

pub mod manager;
pub mod record_window;
pub mod region_border;
pub mod setup_bar;

pub use manager::{
    abort_recording, is_recording, pause_resume_recording, recording_tray_entries,
    start_stop_recording, stop_recording, RecordingSession, RecordingSessionConfig,
    RecordingSessionOutcome,
};
pub use record_window::{
    apply_exclude_from_capture, current_toolbar_width, displayed_toolbar_width, format_timer,
    set_exclude_from_capture_hook, ExcludeFromCaptureHook, RecordControlAction, RecordControlState,
    RecordWindowGeometry, ScreenRecordState, ScreenRecordWindow, ScreenRecordingStatus,
};
pub use region_border::{BorderAccent, RecordingRegionBorder, RegionOutlineWindow};
pub use setup_bar::{
    CameraPreviewLayout, DeviceChoice, ScreenRecorderBarSettings, ScreenRecorderBarWindow,
    SourceKind, SourceState,
};
