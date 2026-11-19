//! ShareX's history windows (`ShareX.HistoryLib/Views`): the History window (a list of every task with filters,
//! a preview and the item actions), the Image history window and the Stats window.

pub mod columns;
mod dialogs;
mod history_window;
mod image_grid;
mod stats_window;
mod menu;
mod widgets;

pub use history_window::{open_history_window, open_image_history_window, HistoryView, WindowSettings};
pub use stats_window::{open_stats_window, StatsView};

use gpui::App;
use std::path::{Path, PathBuf};
use std::rc::Rc;

pub type FileAction = Rc<dyn Fn(&Path, &mut App)>;

/// What the windows can ask the application to do with a file (`HistoryWindowServices`). An action that is
/// `None` hides its menu item.
#[derive(Clone, Default)]
pub struct HistoryServices {
    pub upload_file: Option<FileAction>,
    pub edit_image: Option<FileAction>,
    pub edit_image_in_photo_editor: Option<FileAction>,
    pub trim_video: Option<FileAction>,
    pub trim_animated_gif: Option<FileAction>,
    pub pin_to_screen: Option<FileAction>,
    pub analyze_image: Option<FileAction>,
    /// Shows images in the image viewer, starting at the index.
    pub show_images: Option<Rc<dyn Fn(Vec<PathBuf>, usize, &mut App)>>,
}

pub(crate) fn is_image(path: &str) -> bool {
    !path.is_empty() && sharex_core::files::is_image_file(Path::new(path))
}

pub(crate) fn is_text(path: &str) -> bool {
    !path.is_empty() && sharex_core::files::is_text_file(Path::new(path))
}

pub(crate) fn is_video(path: &str) -> bool {
    !path.is_empty() && sharex_core::files::is_video_file(Path::new(path))
}

pub(crate) fn file_exists(path: &str) -> bool {
    !path.is_empty() && Path::new(path).is_file()
}

/// Fills `{0}` or `{0:N0}` in a .NET format string with a count.
pub(crate) fn format_count(format: &str, n: usize) -> String {
    let digits = n.to_string();
    let mut grouped = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            grouped.push(',');
        }
        grouped.push(c);
    }
    format.replace("{0:N0}", &grouped).replace("{0}", &digits)
}
