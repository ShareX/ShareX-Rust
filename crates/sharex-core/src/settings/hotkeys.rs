//! `HotkeysConfig.json`: the hotkeys and their workflows.

use super::task::TaskSettings;
use crate::enums::HotkeyType;
use crate::input_key::{HotkeyInfo, InputKey};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// One `Hotkeys` entry. `HotkeyInfo` stays small and `Copy` for the running hotkey system, so the
/// unknown fields of its JSON object are kept here instead of inside it: `other` holds the entry's
/// own unknown fields and `hotkey_info_other` the ones nested in `HotkeyInfo`, so a save drops
/// nothing ShareX wrote (SC-01).
#[derive(Clone, Debug, PartialEq)]
pub struct HotkeySettings {
    pub hotkey_info: HotkeyInfo,
    pub task_settings: TaskSettings,
    /// Hotkey fields this port does not model, kept so saving does not drop them (SC-01).
    pub other: Map<String, Value>,
    /// Fields inside the `HotkeyInfo` object this port does not model, kept so saving does not drop
    /// them (SC-01).
    pub hotkey_info_other: Map<String, Value>,
}

impl Default for HotkeySettings {
    fn default() -> Self {
        Self {
            hotkey_info: HotkeyInfo::default(),
            task_settings: TaskSettings::for_job(HotkeyType::None),
            other: Map::new(),
            hotkey_info_other: Map::new(),
        }
    }
}

impl HotkeySettings {
    pub fn new(job: HotkeyType, key: InputKey) -> Self {
        Self {
            hotkey_info: HotkeyInfo::new(key),
            task_settings: TaskSettings::for_job(job),
            other: Map::new(),
            hotkey_info_other: Map::new(),
        }
    }
}

impl<'de> Deserialize<'de> for HotkeySettings {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        /// The JSON shape of one `Hotkeys` entry, with the same flatten pattern as `other` (SC-01).
        #[derive(Deserialize)]
        #[serde(rename_all = "PascalCase", default)]
        struct Raw {
            hotkey_info: RawHotkeyInfo,
            task_settings: TaskSettings,
            #[serde(flatten)]
            other: Map<String, Value>,
        }

        /// A missing `TaskSettings` gets the same default as `HotkeySettings::default`.
        impl Default for Raw {
            fn default() -> Self {
                Self {
                    hotkey_info: RawHotkeyInfo::default(),
                    task_settings: TaskSettings::for_job(HotkeyType::None),
                    other: Map::new(),
                }
            }
        }

        /// `HotkeyInfo`'s JSON shape; unlike `HotkeyInfo` it keeps unknown fields (SC-01).
        #[derive(Default, Deserialize)]
        #[serde(rename_all = "PascalCase", default)]
        struct RawHotkeyInfo {
            hotkey: InputKey,
            win: bool,
            #[serde(flatten)]
            other: Map<String, Value>,
        }

        let raw = Raw::deserialize(d)?;
        Ok(Self {
            hotkey_info: HotkeyInfo {
                hotkey: raw.hotkey_info.hotkey,
                win: raw.hotkey_info.win,
            },
            task_settings: raw.task_settings,
            other: raw.other,
            hotkey_info_other: raw.hotkey_info.other,
        })
    }
}

impl Serialize for HotkeySettings {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        /// The JSON shape of one `Hotkeys` entry, mirroring `Deserialize` above (SC-01).
        #[derive(Serialize)]
        #[serde(rename_all = "PascalCase")]
        struct Raw<'a> {
            hotkey_info: RawHotkeyInfo<'a>,
            task_settings: &'a TaskSettings,
            #[serde(flatten)]
            other: &'a Map<String, Value>,
        }

        /// `HotkeyInfo`'s JSON shape, with its unknown fields flattened back in (SC-01).
        #[derive(Serialize)]
        #[serde(rename_all = "PascalCase")]
        struct RawHotkeyInfo<'a> {
            hotkey: &'a InputKey,
            win: &'a bool,
            #[serde(flatten)]
            other: &'a Map<String, Value>,
        }

        Raw {
            hotkey_info: RawHotkeyInfo {
                hotkey: &self.hotkey_info.hotkey,
                win: &self.hotkey_info.win,
                other: &self.hotkey_info_other,
            },
            task_settings: &self.task_settings,
            other: &self.other,
        }
        .serialize(s)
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
