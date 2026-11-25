//! Files and text dropped on a window (`DragDrop.AllowDrop`, with `DataFormat.File` and `DataFormat.Text`), for the
//! windows that upload what is dropped on them (`UploadManager.DragDropUpload`): the Actions toolbar, and the main
//! window once it takes text too (#4).
//!
//! GPUI reports dropped files only. [`register`] puts ShareX's own drop target on a window where the system lets it
//! read text as well:
//!
//! - Windows: an OLE drop target in place of GPUI's (`sys/windows_drop.rs`). It reads the files (`CF_HDROP`) and the
//!   text (`CF_UNICODETEXT`) of the drag and takes it as a copy when it has either. GPUI's own file drop events then
//!   no longer come for that window.
//! - macOS, X11 and Wayland: GPUI reads the drag in its own event loop (the `NSView`, XDND and the Wayland data device)
//!   and offers files only, so [`register`] returns `false` there and the window keeps GPUI's file drops (#436).

use std::path::PathBuf;

/// What a drop target reports to its window.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DropEvent {
    /// A drag the window takes (files, or text that is not empty) came over it (`DragEnter` with the copy effect).
    Enter,
    /// The drag left the window, or was cancelled (`DragLeave`).
    Leave,
    /// The drag was dropped on the window.
    Drop(DropData),
}

/// What a drag carries that ShareX can upload.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DropData {
    /// The dragged files (`TryGetFiles`), as local paths.
    pub files: Vec<PathBuf>,
    /// The dragged text (`TryGetText`).
    pub text: Option<String>,
}

/// What `UploadManager.DragDropUpload` uploads for a drop.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DropUpload {
    /// `UploadFile(files)`.
    Files(Vec<PathBuf>),
    /// `UploadText(text, taskSettings, allowCustomText: true)`.
    Text(String),
}

impl DropData {
    /// `UpdateDragState`: the window takes a drag with files, or with text that is not empty.
    pub fn is_supported(&self) -> bool {
        !self.files.is_empty() || self.text.as_deref().is_some_and(|t| !t.is_empty())
    }

    /// `UploadManager.DragDropUpload`: the files when there are any, otherwise the text when it is not empty.
    pub fn into_upload(self) -> Option<DropUpload> {
        if !self.files.is_empty() {
            Some(DropUpload::Files(self.files))
        } else {
            self.text.filter(|t| !t.is_empty()).map(DropUpload::Text)
        }
    }
}

/// The text of a `CF_UNICODETEXT` buffer: UTF-16 up to the first NUL, or the whole buffer when it has none.
pub fn text_from_utf16(units: &[u16]) -> String {
    let end = units.iter().position(|&u| u == 0).unwrap_or(units.len());
    String::from_utf16_lossy(&units[..end])
}

/// Takes the drops on `window`, files and text, where the system lets ShareX read text (see the module docs).
/// `on_event` runs on the UI thread, after the system's drag call has returned. Returns `false` when it cannot, and the
/// window keeps GPUI's file drops (`on_drop::<ExternalPaths>`).
pub fn register(window: &gpui::Window, cx: &mut gpui::App, on_event: impl Fn(DropEvent, &mut gpui::App) + 'static) -> bool {
    crate::sys::register_drop_target(window, cx, Box::new(on_event))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn data(files: &[&str], text: Option<&str>) -> DropData {
        DropData { files: files.iter().map(PathBuf::from).collect(), text: text.map(str::to_string) }
    }

    #[test]
    fn files_or_text_make_a_drag_one_the_window_takes() {
        assert!(data(&["C:\\a.png"], None).is_supported());
        assert!(data(&[], Some("hello")).is_supported());
        assert!(data(&["C:\\a.png"], Some("")).is_supported());
        // `!string.IsNullOrEmpty(e.DataTransfer.TryGetText())`.
        assert!(!data(&[], Some("")).is_supported());
        assert!(!data(&[], None).is_supported());
        // Whitespace is text.
        assert!(data(&[], Some(" ")).is_supported());
    }

    #[test]
    fn files_win_over_text_and_empty_text_uploads_nothing() {
        assert_eq!(data(&["C:\\a.png", "C:\\b.txt"], Some("x")).into_upload(), Some(DropUpload::Files(vec!["C:\\a.png".into(), "C:\\b.txt".into()])));
        assert_eq!(data(&[], Some("some text\r\nline 2")).into_upload(), Some(DropUpload::Text("some text\r\nline 2".into())));
        assert_eq!(data(&[], Some("")).into_upload(), None);
        assert_eq!(data(&[], None).into_upload(), None);
    }

    #[test]
    fn unicode_text_stops_at_the_first_nul() {
        let mut units: Vec<u16> = "héllo ✓".encode_utf16().collect();
        assert_eq!(text_from_utf16(&units), "héllo ✓");
        units.extend([0, 'x' as u16, 0]);
        assert_eq!(text_from_utf16(&units), "héllo ✓");
        assert_eq!(text_from_utf16(&[0]), "");
        assert_eq!(text_from_utf16(&[]), "");
    }
}
