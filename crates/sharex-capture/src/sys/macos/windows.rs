//! Which of macOS's on-screen windows are app windows (#1509, #1500). `CGWindowListCopyWindowInfo` lists everything the
//! Window Server draws: the menu bar (layer 24), Notification Centre (21), the Dock (20), the desktop widgets and the
//! pointer's own window all come before, or among, the apps' windows. xcap keeps them all, so Region capture's window
//! detection met a full-screen system window first, Capture > Window listed them, and the active window came out as the
//! Dock. Ordinary app windows are on layer 0 (`kCGNormalWindowLevel`).
//!
//! The row filter is plain data handling, so it is also built for the tests on every system.

/// One row of the window list, as far as the filter needs it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct WindowRow {
    pub id: u32,
    /// `kCGWindowLayer`.
    pub layer: i32,
    /// `kCGWindowOwnerName`.
    pub owner: String,
    /// `kCGWindowBounds`, in points.
    pub width: f64,
    pub height: f64,
}

/// `kCGNormalWindowLevel`: where app windows are.
const NORMAL_LAYER: i32 = 0;

/// Whether `row` is a window an app shows: on the normal layer, not drawn by the Window Server itself, and not empty.
pub(crate) fn is_app_window(row: &WindowRow) -> bool {
    row.layer == NORMAL_LAYER && row.owner != "Window Server" && row.width >= 1.0 && row.height >= 1.0
}

/// The ids of the app windows among `rows`.
pub(crate) fn app_window_ids(rows: &[WindowRow]) -> std::collections::HashSet<u32> {
    rows.iter().filter(|r| is_app_window(r)).map(|r| r.id).collect()
}

/// The window of the Window Server that draws the pointer (#1510): a small window of the Window Server on a layer
/// above the status items (25), where `kCGCursorWindowLevel` is. `rows` are topmost first; with several, the lowest
/// one, so everything below it leaves them all out.
pub(crate) fn pointer_window(rows: &[WindowRow]) -> Option<u32> {
    rows.iter()
        .filter(|r| r.owner == "Window Server" && r.layer > STATUS_LAYER && r.width >= 1.0 && r.height >= 1.0 && r.width <= POINTER_MAX && r.height <= POINTER_MAX)
        .next_back()
        .map(|r| r.id)
}

/// `kCGStatusWindowLevel`: the menu bar's status items.
const STATUS_LAYER: i32 = 25;
/// The pointer's window is the pointer's size (28x40 points on a Mac with a default pointer); a larger one is not it.
const POINTER_MAX: f64 = 256.0;

/// The ids of the app windows on screen now; `None` when the list can't be read.
#[cfg(target_os = "macos")]
pub(crate) fn on_screen_app_window_ids() -> Option<std::collections::HashSet<u32>> {
    list().map(|rows| app_window_ids(&rows))
}

#[cfg(target_os = "macos")]
pub(crate) fn list() -> Option<Vec<WindowRow>> {
    use objc2_core_foundation::{CFDictionary, CFNumber, CFNumberType, CFString, CGRect};
    use objc2_core_graphics::{CGRectMakeWithDictionaryRepresentation, CGWindowListCopyWindowInfo, CGWindowListOption};
    use std::ffi::c_void;

    fn value(dict: &CFDictionary, key: &str) -> Option<*const c_void> {
        let key = CFString::from_str(key);
        // SAFETY: the key is a live CFString and the dictionary maps CF strings.
        let v = unsafe { dict.value(std::ptr::from_ref::<CFString>(&key).cast()) };
        (!v.is_null()).then_some(v)
    }
    fn int(dict: &CFDictionary, key: &str) -> Option<i32> {
        let number = value(dict, key)?.cast::<CFNumber>();
        let mut out = 0i32;
        // SAFETY: the window list's numbers are CFNumbers, and `out` holds an `IntType`.
        let ok = unsafe { (*number).value(CFNumberType::IntType, std::ptr::from_mut(&mut out).cast()) };
        ok.then_some(out)
    }

    // The same list xcap reads: on-screen windows, topmost first, without the desktop's own elements.
    let array = CGWindowListCopyWindowInfo(CGWindowListOption::OptionOnScreenOnly | CGWindowListOption::ExcludeDesktopElements, 0)?;
    let mut rows = Vec::new();
    for i in 0..array.count() {
        // SAFETY: the array's items are window dictionaries; a null item is skipped.
        let dict = unsafe { array.value_at_index(i).cast::<CFDictionary>().as_ref() };
        let Some(dict) = dict else { continue };
        let (Some(id), Some(layer)) = (int(dict, "kCGWindowNumber"), int(dict, "kCGWindowLayer")) else { continue };
        let owner = value(dict, "kCGWindowOwnerName").map(|v| unsafe { (*v.cast::<CFString>()).to_string() }).unwrap_or_default();
        let mut rect = CGRect::default();
        let bounds = value(dict, "kCGWindowBounds").and_then(|b| {
            // SAFETY: `kCGWindowBounds` is a rectangle's dictionary representation.
            unsafe { CGRectMakeWithDictionaryRepresentation(b.cast::<CFDictionary>().as_ref(), &mut rect) }.then_some(())
        });
        let (width, height) = if bounds.is_some() { (rect.size.width, rect.size.height) } else { (0.0, 0.0) };
        rows.push(WindowRow { id: id as u32, layer, owner, width, height });
    }
    Some(rows)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(id: u32, layer: i32, owner: &str, width: f64, height: f64) -> WindowRow {
        WindowRow { id, layer, owner: owner.into(), width, height }
    }

    /// A list as #1509 and #1500 saw it (3840x2160 at 2x is 1920x1080 points), topmost first.
    fn list() -> Vec<WindowRow> {
        vec![
            row(1, 2_147_483_630, "Window Server", 28.0, 40.0),
            row(2, 24, "Window Server", 1920.0, 24.0),
            row(3, 21, "Notification Centre", 1920.0, 1080.0),
            row(4, 20, "Dock", 1920.0, 1080.0),
            row(5, 0, "Finder", 800.0, 600.0),
            row(6, 0, "ShareX", 700.0, 500.0),
            row(7, 0, "Weather", 300.0, 300.0),
            row(8, -1, "Dock", 1920.0, 1080.0),
        ]
    }

    #[test]
    fn only_app_windows_are_kept() {
        let ids = app_window_ids(&list());
        let mut ids: Vec<u32> = ids.into_iter().collect();
        ids.sort();
        assert_eq!(ids, vec![5, 6, 7]);
    }

    #[test]
    fn the_menu_bar_notification_centre_the_dock_and_the_pointer_are_not_app_windows() {
        for (layer, owner) in [(25, "Window Server"), (24, "Window Server"), (21, "Notification Centre"), (20, "Dock"), (-1, "Dock")] {
            assert!(!is_app_window(&row(1, layer, owner, 1920.0, 1080.0)), "{owner} on layer {layer}");
        }
        assert!(is_app_window(&row(1, 0, "Finder", 800.0, 600.0)));
    }

    #[test]
    fn a_layer_0_window_of_the_window_server_or_with_no_area_is_not_kept() {
        assert!(!is_app_window(&row(1, 0, "Window Server", 800.0, 600.0)));
        assert!(!is_app_window(&row(1, 0, "Finder", 0.0, 600.0)));
        assert!(!is_app_window(&row(1, 0, "Finder", 800.0, 0.5)));
    }

    #[test]
    fn the_pointer_window_is_the_small_window_server_window_above_the_status_items() {
        // The pointer's window sits at `kCGCursorWindowLevel`, above everything else: row 1 of the list.
        let mut rows = list();
        assert_eq!(pointer_window(&rows), Some(1));
        // No pointer window in a list (a Mac without one): nothing to leave out.
        rows.remove(0);
        assert_eq!(pointer_window(&rows), None);
        // Not the menu bar (24), a status item (25), another app's window, nor a big Window Server window.
        for r in [row(1, 24, "Window Server", 28.0, 40.0), row(2, 25, "Window Server", 28.0, 40.0), row(3, 2_147_483_630, "Dock", 28.0, 40.0), row(4, 2_147_483_630, "Window Server", 1920.0, 1080.0), row(5, 2_147_483_630, "Window Server", 0.0, 0.0)] {
            assert_eq!(pointer_window(&[r.clone()]), None, "{r:?}");
        }
        // Several candidates: the lowest, so all of them are left out.
        let rows = [row(7, 2_147_483_630, "Window Server", 28.0, 40.0), row(8, 100, "Window Server", 30.0, 30.0), row(9, 0, "Finder", 800.0, 600.0)];
        assert_eq!(pointer_window(&rows), Some(8));
    }

    #[test]
    fn the_first_hit_in_a_topmost_first_list_is_an_app_window() {
        let rows = list();
        let ids = app_window_ids(&rows);
        let first = rows.iter().find(|r| ids.contains(&r.id)).unwrap();
        assert_eq!(first.owner, "Finder");
    }

    /// The real list: every kept window is on layer 0, and the menu bar is never among them. Without a login session
    /// (an SSH shell, a CI job) the Window Server gives no list, and there is nothing to check.
    #[cfg(target_os = "macos")]
    #[test]
    fn the_real_window_list_keeps_no_system_window() {
        let Some(rows) = super::list() else { return };
        let ids = on_screen_app_window_ids().unwrap();
        for r in rows.iter().filter(|r| ids.contains(&r.id)) {
            assert_eq!(r.layer, 0, "{r:?}");
        }
        assert!(rows.iter().filter(|r| r.layer == 24).all(|r| !ids.contains(&r.id)));
    }
}
