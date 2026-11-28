//! `PixelEditor.json`: the editor's settings ([`EditorSettings`]) and the window's remembered placement, as
//! `EditorSettings.Load` and `Save` read and write them. A file that is missing or doesn't parse gives the defaults.

use std::path::Path;

use serde::{Deserialize, Deserializer, Serialize};
use sharex_photo_editor_ui::settings::WindowState;
use sharex_pixel_editor::settings::EditorSettings;

fn nullable<'de, D: Deserializer<'de>, T: Deserialize<'de> + Default>(d: D) -> Result<T, D::Error> {
    Ok(Option::<T>::deserialize(d)?.unwrap_or_default())
}

/// Everything in the file. `WindowState` is the last property, as C# writes it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct SettingsFile {
    #[serde(flatten)]
    pub editor: EditorSettings,
    /// `WindowState ??= new()`.
    #[serde(default, deserialize_with = "nullable")]
    pub window_state: WindowState,
}

impl SettingsFile {
    /// `Load`: the file's settings, normalized, or the defaults when there is no path, no file or it doesn't parse.
    pub fn load(path: Option<&Path>) -> Self {
        let Some(path) = path else { return Self::default() };
        match std::fs::read(path) {
            Ok(bytes) => Self::parse(&bytes).unwrap_or_else(|e| {
                log::warn!("Pixel editor settings could not be loaded: {e}");
                Self::default()
            }),
            Err(_) => Self::default(),
        }
    }

    /// Reads settings JSON (a UTF-8 byte order mark is skipped, as `File.ReadAllText` does) and normalizes it. A JSON
    /// `null` gives the defaults (`Deserialize(...) ?? new EditorSettings()`).
    pub fn parse(bytes: &[u8]) -> serde_json::Result<Self> {
        let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
        // `from_slice` also refuses anything after the value, as System.Text.Json does.
        let mut file: SettingsFile = serde_json::from_slice::<Option<SettingsFile>>(bytes)?.unwrap_or_default();
        file.editor.normalize();
        Ok(file)
    }

    /// `Save`: writes the settings, creating the folder; nothing without a path. A failure is logged.
    pub fn save(&self, path: Option<&Path>) {
        let Some(path) = path else { return };
        let result = (|| -> anyhow::Result<()> {
            if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
                std::fs::create_dir_all(dir)?;
            }
            std::fs::write(path, serde_json::to_string_pretty(self)?)?;
            Ok(())
        })();
        if let Err(e) = result {
            log::warn!("Pixel editor settings could not be saved: {e:#}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sharex_photo_editor_ui::settings::{DrawingPoint, DrawingSize};

    #[test]
    fn reads_the_file_csharp_writes() {
        // `PixelEditorRef`'s golden of the C# defaults, `WindowState` included.
        let golden: serde_json::Value =
            serde_json::from_str(include_str!("../../sharex-pixel-editor/tests/golden/editor_settings.json")).unwrap();
        let defaults = golden["checks"].as_array().unwrap().iter().find(|c| c["name"] == "defaults").unwrap()["value"].clone();
        let read = SettingsFile::parse(defaults.to_string().as_bytes()).unwrap();
        assert_eq!(read, SettingsFile::default());
        let written = serde_json::to_value(&read).unwrap();
        assert_eq!(written["WindowState"], defaults["WindowState"]);
        let keys = |v: &serde_json::Value| {
            let mut k: Vec<String> = v.as_object().unwrap().keys().cloned().collect();
            k.sort();
            k
        };
        assert_eq!(keys(&written), keys(&defaults));
    }

    #[test]
    fn a_bad_or_null_file_gives_the_defaults_and_values_are_normalized() {
        assert_eq!(SettingsFile::parse(b"null").unwrap(), SettingsFile::default());
        assert!(SettingsFile::parse(b"{\"BrushSize\":").is_err());
        assert!(SettingsFile::parse(b"{\"BrushSize\":5} x").is_err());
        assert!(SettingsFile::parse(b"{} {}").is_err());
        let file = SettingsFile::parse(b"\xEF\xBB\xBF{\"BrushSize\":900,\"WindowState\":null}").unwrap();
        assert_eq!(file.editor.brush_size, 64);
        assert_eq!(file.window_state, WindowState::default());
        let dir = std::env::temp_dir().join(format!("pe-settings-{}", std::process::id()));
        let path = dir.join("sub").join("PixelEditor.json");
        assert_eq!(SettingsFile::load(Some(&path)), SettingsFile::default());
        let mut saved = SettingsFile::default();
        saved.editor.brush_size = 5;
        saved.window_state = WindowState { location: DrawingPoint::new(10, 20), size: DrawingSize::new(900, 700), is_maximized: true };
        saved.save(Some(&path));
        assert_eq!(SettingsFile::load(Some(&path)), saved);
        std::fs::write(&path, b"garbage").unwrap();
        assert_eq!(SettingsFile::load(Some(&path)), SettingsFile::default());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
