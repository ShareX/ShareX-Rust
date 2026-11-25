//! Dragging files out of a window to other apps (`DragDrop.DoDragDropAsync` with `DataTransferItem.CreateFile`), for
//! the main window's tasks and the history windows.
//!
//! A view keeps a [`Gesture`]: a left press on a draggable item arms it, and the move that passes the threshold starts
//! the drag with [`start`]. The C# app offers the files and nothing else, with the copy effect only, and does nothing
//! after the drop. It sets no drag image.
//!
//! - Windows: the system's drag loop (`SHDoDragDrop`) with a shell data object of the files (`CF_HDROP`, the shell's
//!   item list), copy only. The drop target picks the image Windows shows.
//! - macOS: GPUI's own file drag, which it hands to the system when the pointer leaves the window
//!   (`NSDraggingSession`, copy only outside the app), with [`native_source`] on the dragged element.
//! - X11 and Wayland: nothing yet. GPUI has no outbound drag on X11, and its Wayland one also offers the move action,
//!   which lets a file manager move the file out of ShareX's folder.

use gpui::{App, AppContext, Pixels, Point, Size, StatefulInteractiveElement, Window, WindowId};
use std::path::{Path, PathBuf};

/// The history windows' threshold: the drag starts when the pointer has moved 5px or more across or down
/// (`Math.Abs(current.X - _dragStart.X) < 5 && Math.Abs(current.Y - _dragStart.Y) < 5` returns).
pub const HISTORY_THRESHOLD: Size<Pixels> = Size { width: gpui::px(5.0), height: gpui::px(5.0) };

/// The main window's threshold: half the system's drag rectangle (`PlatformSettings.GetTapSize(PointerType.Mouse) / 2`),
/// which Avalonia reads from `SM_CXDRAG` and `SM_CYDRAG` on Windows (4px by default) and sets to 4px elsewhere.
pub fn tap_threshold() -> Size<Pixels> {
    let (w, h) = crate::sys::drag_rectangle();
    Size { width: gpui::px(w / 2.0), height: gpui::px(h / 2.0) }
}

/// Whether the pointer has left the box around `start` (`< width` across and `< height` down stays inside).
pub fn passed_threshold(start: Point<Pixels>, current: Point<Pixels>, threshold: Size<Pixels>) -> bool {
    (current.x - start.x).abs() >= threshold.width || (current.y - start.y).abs() >= threshold.height
}

/// The files of `paths` that can be dragged: not blank, an existing file (`File.Exists`, so not a folder), each once
/// whatever its case (`Distinct(StringComparer.OrdinalIgnoreCase)`), in the order given.
pub fn draggable_files<S: AsRef<str>>(paths: impl IntoIterator<Item = S>, exists: impl Fn(&Path) -> bool) -> Vec<PathBuf> {
    let mut seen = std::collections::HashSet::new();
    let mut files = Vec::new();
    for path in paths {
        let path = path.as_ref();
        if path.trim().is_empty() || !exists(Path::new(path)) {
            continue;
        }
        if seen.insert(path.to_lowercase()) {
            files.push(PathBuf::from(path));
        }
    }
    files
}

/// The press-and-move that starts a drag (`_dragPointerPressed`, `_dragStart` and `_dragStarted`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Gesture {
    pressed: Option<Point<Pixels>>,
    passed: bool,
}

impl Gesture {
    /// A left press on a draggable item, at `position`.
    pub fn press(&mut self, position: Point<Pixels>) {
        *self = Gesture { pressed: Some(position), passed: false };
    }

    /// Forgets the press: the button came up, or the press was not on an item.
    pub fn cancel(&mut self) {
        self.pressed = None;
    }

    /// A pointer move. Returns true once, on the move that passes `threshold` with the left button still down; the
    /// caller then starts the drag, or does nothing when no files can be dragged. A move without the left button
    /// forgets the press.
    pub fn moved(&mut self, position: Point<Pixels>, left_down: bool, threshold: Size<Pixels>) -> bool {
        let Some(start) = self.pressed else { return false };
        if !left_down {
            self.pressed = None;
            return false;
        }
        if !passed_threshold(start, position, threshold) {
            return false;
        }
        self.pressed = None;
        self.passed = true;
        true
    }

    /// Whether the last press went past the threshold, so its release is not a click (`wasDragging`).
    pub fn passed(&self) -> bool {
        self.passed
    }
}

/// Starts dragging `files` out of `window` with the copy effect. Does nothing when `files` is empty, and on systems
/// where ShareX has no drag of its own ([`native_source`] covers macOS).
pub fn start(window: &Window, cx: &mut App, files: Vec<PathBuf>) {
    if files.is_empty() {
        return;
    }
    crate::sys::start_file_drag(window, cx, files);
}

/// The window a file drag that [`start`] began is coming from, while it lasts. A window that takes dropped files
/// ignores its own drag, as the main window does while `_thumbnailDragSource` is set.
pub fn source_window() -> Option<WindowId> {
    crate::sys::file_drag_source()
}

/// Makes `element` hand its files to the system when a drag of it leaves the window, where GPUI does that itself
/// (macOS). `files` gives them when the drag leaves. Elsewhere the element is returned as it is, and the view's
/// [`Gesture`] and [`start`] do the drag.
pub fn native_source<E: StatefulInteractiveElement>(element: E, files: impl Fn(&mut Window, &mut App) -> Vec<PathBuf> + 'static) -> E {
    if !crate::sys::GPUI_FILE_DRAG {
        return element;
    }
    element
        .on_drag(NativeFileDrag(Box::new(files)), |_, _, _, cx| cx.new(|_| NativeFileDragView))
        .external_drag_payload::<NativeFileDrag>(|drag, window, cx| {
            let files = (drag.0)(window, cx);
            (!files.is_empty()).then(|| gpui::ExternalDragPayload::Files(gpui::FileDragPaths::new(files.into_iter().map(|f| (f, false)))))
        })
}

/// What gives the files of a drag when it leaves the window.
type FilesFn = Box<dyn Fn(&mut Window, &mut App) -> Vec<PathBuf>>;

/// The value of a GPUI file drag.
struct NativeFileDrag(FilesFn);

/// Nothing follows the pointer inside the window: the C# app sets no drag image, and the system draws its own
/// once the drag leaves.
struct NativeFileDragView;

impl gpui::Render for NativeFileDragView {
    fn render(&mut self, _: &mut Window, _: &mut gpui::Context<Self>) -> impl gpui::IntoElement {
        gpui::Empty
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{point, px};

    #[test]
    fn threshold_is_a_box_not_a_circle() {
        let start = point(px(10.0), px(10.0));
        assert!(!passed_threshold(start, point(px(14.9), px(14.9)), HISTORY_THRESHOLD));
        assert!(passed_threshold(start, point(px(15.0), px(10.0)), HISTORY_THRESHOLD));
        assert!(passed_threshold(start, point(px(10.0), px(5.0)), HISTORY_THRESHOLD));
        let two = Size { width: px(2.0), height: px(2.0) };
        assert!(!passed_threshold(start, point(px(11.0), px(11.0)), two));
        assert!(passed_threshold(start, point(px(8.0), px(10.0)), two));
    }

    #[test]
    fn gesture_starts_once_with_the_left_button_down() {
        let mut g = Gesture::default();
        assert!(!g.moved(point(px(50.0), px(50.0)), true, HISTORY_THRESHOLD), "no press, no drag");
        g.press(point(px(0.0), px(0.0)));
        assert!(!g.moved(point(px(4.0), px(4.0)), true, HISTORY_THRESHOLD));
        assert!(!g.passed());
        assert!(g.moved(point(px(0.0), px(5.0)), true, HISTORY_THRESHOLD));
        assert!(g.passed());
        assert!(!g.moved(point(px(0.0), px(20.0)), true, HISTORY_THRESHOLD), "only the first move starts it");
        g.press(point(px(0.0), px(0.0)));
        assert!(!g.passed(), "a new press is a click again");
    }

    #[test]
    fn gesture_forgets_a_press_without_the_button_or_after_cancel() {
        let mut g = Gesture::default();
        g.press(point(px(0.0), px(0.0)));
        assert!(!g.moved(point(px(9.0), px(0.0)), false, HISTORY_THRESHOLD));
        assert!(!g.moved(point(px(9.0), px(0.0)), true, HISTORY_THRESHOLD), "the release ended it");
        g.press(point(px(0.0), px(0.0)));
        g.cancel();
        assert!(!g.moved(point(px(9.0), px(0.0)), true, HISTORY_THRESHOLD));
        assert!(!g.passed());
    }

    #[test]
    fn draggable_files_keep_existing_files_once() {
        let exists = |p: &Path| !p.to_string_lossy().contains("missing");
        let files = draggable_files(["C:/a/One.png", "", "   ", "C:/a/missing.png", "c:/A/one.PNG", "C:/a/two.txt"], exists);
        assert_eq!(files, [PathBuf::from("C:/a/One.png"), PathBuf::from("C:/a/two.txt")]);
        assert!(draggable_files(["https://example.com/a.png"], |_| false).is_empty(), "a URL-only entry has no file");
    }

    #[test]
    fn draggable_files_skip_folders() {
        let dir = std::env::temp_dir();
        let file = dir.join(format!("sharex-drag-{}.txt", std::process::id()));
        std::fs::write(&file, b"x").unwrap();
        let paths = [dir.to_string_lossy().into_owned(), file.to_string_lossy().into_owned()];
        assert_eq!(draggable_files(&paths, Path::is_file), [file.as_path()]);
        std::fs::remove_file(file).unwrap();
    }

    #[test]
    fn the_tap_threshold_is_half_the_drag_rectangle() {
        let t = tap_threshold();
        assert!(t.width > px(0.0) && t.height > px(0.0));
    }
}
