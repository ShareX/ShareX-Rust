//! What the recording's own tray icon shows (`ScreenRecordWindow`'s `TrayIcon`): its image, its tooltip and its menu
//! (Start/Stop, Pause/Resume, Restart, Abort), changed exactly where C# changes them (`ChangeState`, `UpdateUI`,
//! `ChangeStateProgress`, `SetTrayMenuEnabled`). Pure state, so the mapping is tested without a tray.

use super::record_window::{ScreenRecordState, ScreenRecordingStatus};
use sharex_icons::app as i;
use sharex_l10n::{screen_capture as sc, tr};

/// The tray icon's image (`SetTrayIcon`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecordTrayImage {
    /// `TrayIconImage.CreateIconBytes(AppIcons.VideoOff, Color.Gold)`: waiting or paused.
    VideoOff,
    /// `TrayIconImage.CreateIconBytes(AppIcons.Video, Color.Red)`: recording.
    Video,
    /// `TrayIconImage.CreateIconBytes(AppIcons.FileVideo)` in the taskbar's icon colour: encoding.
    FileVideo,
    /// `Helpers.GetProgressIconBytes(progress, Color.FromArgb(140, 0, 36))`: the encoding percentage.
    Progress(u8),
}

impl RecordTrayImage {
    /// The app icon and its colour for the icons drawn from an app icon (`None`: the taskbar's icon colour).
    pub fn app_icon(self) -> Option<(&'static str, Option<[u8; 4]>)> {
        match self {
            Self::VideoOff => Some((i::VIDEO_OFF, Some(GOLD))),
            Self::Video => Some((i::VIDEO, Some(RED))),
            Self::FileVideo => Some((i::FILE_VIDEO, None)),
            Self::Progress(_) => None,
        }
    }
}

/// `System.Drawing.Color.Gold`.
pub const GOLD: [u8; 4] = [255, 215, 0, 255];
/// `System.Drawing.Color.Red`.
pub const RED: [u8; 4] = [255, 0, 0, 255];
/// The encoding progress icon's fill (`Color.FromArgb(140, 0, 36)`).
pub const PROGRESS_FILL: (u8, u8, u8) = (140, 0, 36);

/// One of the tray menu's four items.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecordTrayItem {
    pub label: String,
    pub icon: &'static str,
    pub enabled: bool,
}

/// What a tray menu item does (`_trayStartItem.Click` and the others).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecordTrayCommand {
    /// `StartStopRecording`.
    StartStop,
    /// `PauseResumeRecording`.
    PauseResume,
    /// `RestartRecording`.
    Restart,
    /// `RequestAbortRecording`.
    Abort,
}

/// The recording tray icon's state.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecordTray {
    pub tooltip: String,
    pub image: RecordTrayImage,
    pub start: RecordTrayItem,
    pub pause: RecordTrayItem,
    pub restart: RecordTrayItem,
    pub abort: RecordTrayItem,
    /// The percentage the icon shows, or -1 (`_lastIconStatus`).
    last_icon_status: i32,
}

/// `"ShareX - " + text`, cut to the 63 characters a tray tooltip holds (`SetTrayText`, `Truncate(63)`, counted in
/// UTF-16 units as in .NET, without splitting a surrogate pair).
fn tray_text(text: &str) -> String {
    let full = format!("ShareX - {text}");
    let mut units = 0;
    full.chars()
        .take_while(|c| {
            units += c.len_utf16();
            units <= 63
        })
        .collect()
}

impl RecordTray {
    /// The icon as the window's constructor leaves it: `ChangeState(ScreenRecordState.Waiting)`, shown, menu disabled.
    pub fn new() -> Self {
        let item = |label: String, icon| RecordTrayItem { label, icon, enabled: true };
        let mut tray = Self {
            tooltip: "ShareX".to_owned(),
            image: RecordTrayImage::VideoOff,
            start: item(tr(sc::ScreenRecordForm_Start).to_owned(), i::CIRCLE_PLAY),
            pause: item(tr(sc::Pause).to_owned(), i::PAUSE),
            restart: item(tr(sc::ScreenRecordWindow_Restart).to_owned(), i::RESET),
            abort: item(tr(sc::ScreenRecordWindow_Abort).to_owned(), i::CLOSE),
            last_icon_status: -1,
        };
        tray.change_state(ScreenRecordState::Waiting, ScreenRecordingStatus::Waiting);
        tray
    }

    /// `ChangeState(state)`, with `status` the window's status after the state change.
    pub fn change_state(&mut self, state: ScreenRecordState, status: ScreenRecordingStatus) {
        match state {
            ScreenRecordState::Waiting => {
                self.tooltip = tray_text(tr(sc::ScreenRecordForm_StartRecording_Waiting___));
                self.image = RecordTrayImage::VideoOff;
                self.set_menu_enabled(false, status);
            }
            ScreenRecordState::BeforeStart => {
                self.set_menu_enabled(true, status);
                self.update_ui(status);
            }
            ScreenRecordState::AfterStart
            | ScreenRecordState::AfterRecordingStart
            | ScreenRecordState::RecordingEnd => self.update_ui(status),
            ScreenRecordState::Encoding => {
                self.set_menu_enabled(false, status);
                self.tooltip = tray_text(tr(sc::ScreenRecordForm_StartRecording_Encoding___));
                self.image = RecordTrayImage::FileVideo;
            }
        }
    }

    /// `ChangeStateProgress(progress)`: the tooltip always, the icon when the percentage changed.
    pub fn change_progress(&mut self, progress: u8) {
        self.tooltip = tray_text(&format!("{} {progress}%", tr(sc::ScreenRecordForm_StartRecording_Encoding___)));
        if self.last_icon_status != i32::from(progress) {
            self.image = RecordTrayImage::Progress(progress);
            self.last_icon_status = i32::from(progress);
        }
    }

    /// `UpdateUI`: what follows the status (stopped and aborted change nothing).
    pub fn update_ui(&mut self, status: ScreenRecordingStatus) {
        match status {
            ScreenRecordingStatus::Working => {
                self.tooltip = tray_text(tr(sc::ScreenRecordForm_StartRecording_Click_tray_icon_to_stop_recording_));
                self.image = RecordTrayImage::Video;
                self.start.label = tr(sc::ScreenRecordForm_Stop).to_owned();
                self.start.icon = i::STOP;
                self.pause.icon = i::PAUSE;
                self.restart.enabled = false;
            }
            ScreenRecordingStatus::Waiting | ScreenRecordingStatus::Paused => {
                let paused = status == ScreenRecordingStatus::Paused;
                self.tooltip = tray_text(if paused {
                    tr(sc::ScreenRecordForm_StartRecording_Click_tray_icon_to_stop_recording_)
                } else {
                    tr(sc::ScreenRecordForm_StartRecording_Click_tray_icon_to_start_recording_)
                });
                self.image = RecordTrayImage::VideoOff;
                self.start.label = if paused { tr(sc::ScreenRecordForm_Stop) } else { tr(sc::ScreenRecordForm_Start) }.to_owned();
                self.start.icon = if paused { i::STOP } else { i::CIRCLE_PLAY };
                self.pause.label = tr(sc::Resume).to_owned();
                self.pause.icon = i::PLAY;
                self.restart.enabled = paused;
            }
            // The tooltip stays as it was (Working's "Click tray icon to stop recording.").
            ScreenRecordingStatus::Recording => {
                self.image = RecordTrayImage::Video;
                self.start.label = tr(sc::ScreenRecordForm_Stop).to_owned();
                self.start.icon = i::STOP;
                self.pause.label = tr(sc::Pause).to_owned();
                self.pause.icon = i::PAUSE;
                self.restart.enabled = true;
            }
            ScreenRecordingStatus::Stopped | ScreenRecordingStatus::Aborted => {}
        }
    }

    /// `SetTrayMenuEnabled`: Restart only while recording or paused.
    fn set_menu_enabled(&mut self, enabled: bool, status: ScreenRecordingStatus) {
        self.start.enabled = enabled;
        self.pause.enabled = enabled;
        self.abort.enabled = enabled;
        self.restart.enabled =
            enabled && matches!(status, ScreenRecordingStatus::Recording | ScreenRecordingStatus::Paused);
    }

    /// The menu's items in order, with what each does.
    pub fn items(&self) -> [(&RecordTrayItem, RecordTrayCommand); 4] {
        [
            (&self.start, RecordTrayCommand::StartStop),
            (&self.pause, RecordTrayCommand::PauseResume),
            (&self.restart, RecordTrayCommand::Restart),
            (&self.abort, RecordTrayCommand::Abort),
        ]
    }
}

impl Default for RecordTray {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ScreenRecordState as St;
    use ScreenRecordingStatus as S;

    fn labels(t: &RecordTray) -> Vec<(String, &'static str, bool)> {
        t.items().iter().map(|(item, _)| (item.label.clone(), item.icon, item.enabled)).collect()
    }

    fn en(key: sharex_l10n::Key) -> String {
        tr(key).to_owned()
    }

    #[test]
    fn a_new_icon_waits_gold_with_its_menu_disabled() {
        let t = RecordTray::new();
        assert_eq!(t.tooltip, format!("ShareX - {}", en(sc::ScreenRecordForm_StartRecording_Waiting___)));
        assert_eq!(t.image, RecordTrayImage::VideoOff);
        assert_eq!(
            labels(&t),
            vec![
                (en(sc::ScreenRecordForm_Start), i::CIRCLE_PLAY, false),
                (en(sc::Pause), i::PAUSE, false),
                (en(sc::ScreenRecordWindow_Restart), i::RESET, false),
                (en(sc::ScreenRecordWindow_Abort), i::CLOSE, false),
            ]
        );
    }

    #[test]
    fn each_state_sets_the_icon_tooltip_and_menu_as_csharp_does() {
        let mut t = RecordTray::new();
        // BeforeStart while waiting: menu on (Restart off), "click to start", Resume.
        t.change_state(St::BeforeStart, S::Waiting);
        assert_eq!(t.tooltip, format!("ShareX - {}", en(sc::ScreenRecordForm_StartRecording_Click_tray_icon_to_start_recording_)));
        assert_eq!(t.image, RecordTrayImage::VideoOff);
        assert_eq!(
            labels(&t),
            vec![
                (en(sc::ScreenRecordForm_Start), i::CIRCLE_PLAY, true),
                (en(sc::Resume), i::PLAY, true),
                (en(sc::ScreenRecordWindow_Restart), i::RESET, false),
                (en(sc::ScreenRecordWindow_Abort), i::CLOSE, true),
            ]
        );
        // AfterStart: Working, red, "click to stop"; Pause keeps its "Resume" label but takes the pause icon.
        t.change_state(St::AfterStart, S::Working);
        let stop_text = format!("ShareX - {}", en(sc::ScreenRecordForm_StartRecording_Click_tray_icon_to_stop_recording_));
        assert_eq!(t.tooltip, stop_text);
        assert_eq!(t.image, RecordTrayImage::Video);
        assert_eq!(labels(&t)[0], (en(sc::ScreenRecordForm_Stop), i::STOP, true));
        assert_eq!(labels(&t)[1], (en(sc::Resume), i::PAUSE, true));
        assert!(!t.restart.enabled);
        // AfterRecordingStart: Recording keeps the tooltip, Pause and Restart on.
        t.change_state(St::AfterRecordingStart, S::Recording);
        assert_eq!(t.tooltip, stop_text);
        assert_eq!(t.image, RecordTrayImage::Video);
        assert_eq!(labels(&t)[1], (en(sc::Pause), i::PAUSE, true));
        assert!(t.restart.enabled);
        // Paused: gold, still "click to stop", Stop and Resume, Restart on.
        t.update_ui(S::Paused);
        assert_eq!(t.tooltip, stop_text);
        assert_eq!(t.image, RecordTrayImage::VideoOff);
        assert_eq!(labels(&t)[0], (en(sc::ScreenRecordForm_Stop), i::STOP, true));
        assert_eq!(labels(&t)[1], (en(sc::Resume), i::PLAY, true));
        assert!(t.restart.enabled);
        // Stopped changes nothing; Encoding turns the menu off and shows the file icon.
        let before = t.clone();
        t.change_state(St::RecordingEnd, S::Stopped);
        assert_eq!(t, before);
        t.change_state(St::Encoding, S::Stopped);
        assert_eq!(t.tooltip, format!("ShareX - {}", en(sc::ScreenRecordForm_StartRecording_Encoding___)));
        assert_eq!(t.image, RecordTrayImage::FileVideo);
        assert!(t.items().iter().all(|(item, _)| !item.enabled));
    }

    #[test]
    fn progress_sets_the_text_each_time_and_the_icon_when_it_changes() {
        let mut t = RecordTray::new();
        t.change_state(St::Encoding, S::Stopped);
        t.change_progress(0);
        assert_eq!(t.tooltip, format!("ShareX - {} 0%", en(sc::ScreenRecordForm_StartRecording_Encoding___)));
        assert_eq!(t.image, RecordTrayImage::Progress(0));
        t.change_progress(42);
        assert_eq!(t.image, RecordTrayImage::Progress(42));
        assert!(t.tooltip.ends_with(" 42%"));
    }

    #[test]
    fn tooltips_are_cut_to_63_utf16_units() {
        assert_eq!(tray_text(&"a".repeat(100)).encode_utf16().count(), 63);
        // A pair that would straddle the limit is left out whole.
        let s = format!("{}\u{1F600}", "a".repeat(53));
        assert_eq!(tray_text(&s), format!("ShareX - {}", "a".repeat(53)));
        assert_eq!(tray_text("Waiting..."), "ShareX - Waiting...");
    }

    #[test]
    fn the_app_icons_and_colours_match_csharp() {
        assert_eq!(RecordTrayImage::VideoOff.app_icon(), Some((i::VIDEO_OFF, Some(GOLD))));
        assert_eq!(RecordTrayImage::Video.app_icon(), Some((i::VIDEO, Some(RED))));
        assert_eq!(RecordTrayImage::FileVideo.app_icon(), Some((i::FILE_VIDEO, None)));
        assert_eq!(RecordTrayImage::Progress(5).app_icon(), None);
    }
}
