//! A save dialog that lists the file types it saves under "Save as type", as the C# app's `SaveFilePickerAsync` with
//! `FileTypeChoices` does. GPUI's own save prompt offers only "All files" (D083, #852). On Windows this is the system's
//! `IFileSaveDialog` with the types; elsewhere it falls back to GPUI's prompt for now.

use gpui::App;
use std::path::{Path, PathBuf};

/// The result of a save dialog, as GPUI's `App::prompt_for_new_path` gives it: the chosen path, or `None` when the
/// dialog was cancelled.
pub type SaveReceiver = futures_channel::oneshot::Receiver<anyhow::Result<Option<PathBuf>>>;

/// One entry of "Save as type" (`FilePickerFileType`): its name and its extensions without the dot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FileType {
    pub name: &'static str,
    pub extensions: &'static [&'static str],
}

impl FileType {
    pub const fn new(name: &'static str, extensions: &'static [&'static str]) -> Self {
        Self { name, extensions }
    }

    /// The dialog's pattern for the type (`*.png;*.webp`).
    pub fn pattern(&self) -> String {
        self.extensions.iter().map(|e| format!("*.{e}")).collect::<Vec<_>>().join(";")
    }
}

/// The type the dialog starts on for `suggested_name`: the first type that has the name's extension, else the first
/// type (0-based).
pub fn initial_type(types: &[FileType], suggested_name: Option<&str>) -> usize {
    let ext = suggested_name.and_then(|n| Path::new(n).extension()).map(|e| e.to_string_lossy().to_lowercase());
    ext.and_then(|ext| types.iter().position(|t| t.extensions.iter().any(|e| e.eq_ignore_ascii_case(&ext)))).unwrap_or(0)
}

/// Asks where to save, starting in `directory` with `suggested_name`, listing `types` under "Save as type"; a name
/// typed without an extension gets the chosen type's. Without types it is GPUI's prompt.
pub fn prompt_for_new_path(directory: &Path, suggested_name: Option<&str>, types: &[FileType], cx: &App) -> SaveReceiver {
    if types.is_empty() {
        return cx.prompt_for_new_path(directory, suggested_name);
    }
    crate::sys::prompt_for_new_path(directory, suggested_name, types, cx)
}

#[cfg(test)]
mod tests {
    use super::*;

    const IMAGE: [FileType; 2] = [FileType::new("PNG", &["png"]), FileType::new("WebP", &["webp"])];

    #[test]
    fn the_dialog_starts_on_the_suggested_names_type() {
        assert_eq!(initial_type(&IMAGE, Some("photo-output.png")), 0);
        assert_eq!(initial_type(&IMAGE, Some("photo.WEBP")), 1);
        assert_eq!(initial_type(&IMAGE, Some("photo.jpg")), 0);
        assert_eq!(initial_type(&IMAGE, None), 0);
        assert_eq!(FileType::new("Images", &["png", "jpg"]).pattern(), "*.png;*.jpg");
    }
}
