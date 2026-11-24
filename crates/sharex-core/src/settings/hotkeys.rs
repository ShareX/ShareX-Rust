//! `HotkeysConfig.json`: the hotkeys and their workflows.

use super::task::TaskSettings;
use crate::enums::HotkeyType;
use crate::input_key::{HotkeyInfo, InputKey};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct HotkeySettings {
    pub hotkey_info: HotkeyInfo,
    pub task_settings: TaskSettings,
    /// Hotkey fields this port does not model, kept so saving does not drop them (SC-01).
    #[serde(flatten)]
    pub other: Map<String, Value>,
}

impl Default for HotkeySettings {
    fn default() -> Self {
        Self {
            hotkey_info: HotkeyInfo::default(),
            task_settings: TaskSettings::for_job(HotkeyType::None),
            other: Map::new(),
        }
    }
}

impl HotkeySettings {
    pub fn new(job: HotkeyType, key: InputKey) -> Self {
        Self {
            hotkey_info: HotkeyInfo::new(key),
            task_settings: TaskSettings::for_job(job),
            other: Map::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct HotkeysConfig {
    pub hotkeys: Vec<HotkeySettings>,
    pub application_version: String,
    #[serde(flatten)]
    pub other: Map<String, Value>,
}

impl Default for HotkeysConfig {
    fn default() -> Self {
        Self {
            hotkeys: default_hotkeys(),
            application_version: String::new(),
            other: Map::new(),
        }
    }
}

/// `HotkeyManager.GetDefaultHotkeyList`.
pub fn default_hotkeys() -> Vec<HotkeySettings> {
    let ps = InputKey::PRINT_SCREEN;
    vec![
        HotkeySettings::new(
            HotkeyType::RectangleRegion,
            InputKey::new(ps, true, false, false),
        ),
        HotkeySettings::new(
            HotkeyType::PrintScreen,
            InputKey::new(ps, false, false, false),
        ),
        HotkeySettings::new(
            HotkeyType::ActiveWindow,
            InputKey::new(ps, false, false, true),
        ),
        HotkeySettings::new(
            HotkeyType::ScreenRecorder,
            InputKey::new(ps, false, true, false),
        ),
        HotkeySettings::new(
            HotkeyType::ScreenRecorderGIF,
            InputKey::new(ps, true, true, false),
        ),
    ]
}
