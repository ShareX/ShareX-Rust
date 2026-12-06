//! Which of macOS's on-screen windows are app windows (#1509, #1500). `CGWindowListCopyWindowInfo` lists everything the
//! Window Server draws: the menu bar (layer 24), Notification Centre (21), the Dock (20), the desktop widgets and the
//! pointer's own window all come before, or among, the apps' windows. xcap keeps them all, so Region capture's window
//! detection met a full-screen system window first, Capture > Window listed them, and the active window came out as the
//! Dock. Ordinary app windows are on layer 0 (`kCGNormalWindowLevel`), and floating ones (Picture in Picture, palettes,
//! layer 3) above it, as C# lists the topmost windows too; everything from the Dock's layer up belongs to the system.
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

/// `kCGNormalWindowLevel`: where app windows are, and the lowest layer kept (below it are the desktop's own windows).
const NORMAL_LAYER: i32 = 0;
/// `kCGDockWindowLevel`: the Dock, and above it Notification Centre, the menu bar and the pointer. Floating app
/// windows (`kCGFloatingWindowLevel` 3, `kCGModalPanelWindowLevel` 8) are below it.
const DOCK_LAYER: i32 = 20;

/// Whether `row` is a window an app shows: from the normal layer up to below the Dock's, not drawn by the Window
/// Server itself, and not empty.
pub(crate) fn is_app_window(row: &WindowRow) -> bool {
    (NORMAL_LAYER..DOCK_LAYER).contains(&row.layer) && row.owner != "Window Server" && row.width >= 1.0 && row.height >= 1.0
}

/// The ids of the app windows among `rows`.
pub(crate) fn app_window_ids(rows: &[WindowRow]) -> std::collections::HashSet<u32> {
    rows.iter().filter(|r| is_app_window(r)).map(|r| r.id).collect()
}

/// `kCGCursorWindowLevel` (`CGWindowLevelForKey(kCGCursorWindowLevelKey)`), 2147483630: the level of the pointer's
/// window, and of nothing else the Window Server draws.
const CURSOR_LAYER: i32 = 2_147_483_630;

/// The window of the Window Server that draws the pointer (#1510): the one at exactly the cursor level
/// (`kCGCursorWindowLevel`). `rows` are topmost first, so the first is the topmost; everything below it leaves the
/// pointer out. `None` with no such window, and the caller keeps every window, the pointer too, as xcap does.
///
/// A level above the status items (25) is not enough: a small window of the Window Server on layer 100 is not the
/// pointer, and drawing only below it would hide the menus above that.
pub(crate) fn pointer_window(rows: &[WindowRow]) -> Option<u32> {
    rows.iter().find(|r| r.layer == CURSOR_LAYER && r.owner == "Window Server" && r.width >= 1.0 && r.height >= 1.0).map(|r| r.id)
}

/// The ids of the app windows on screen now; `None` when the list can't be read.
#[cfg(target_os = "macos")]
pub(crate) fn on_screen_app_window_ids() -> Option<std::collections::HashSet<u32>> {
    list().map(|rows| app_window_ids(&rows))
}

#[cfg(target_os = "macos")]
pub(crate) fn list() -> Option<Vec<WindowRow>> {
    use objc2_core_foundation::{CFDictionary, CFNumber, CFNumberType, CFString, CFType, CGRect};
    use objc2_core_graphics::{CGRectMakeWithDictionaryRepresentation, CGWindowListCopyWindowInfo, CGWindowListOption};

    /// The value under `key`, as a `CFType` that is only used after a type check.
    fn value<'a>(dict: &'a CFDictionary, key: &str) -> Option<&'a CFType> {
        let key = CFString::from_str(key);
        // SAFETY: the key is a live CFString and the dictionary maps CF strings.
        let v = unsafe { dict.value(std::ptr::from_ref::<CFString>(&key).cast()) };
        // SAFETY: a value of a CF dictionary is a CF object, and it lives as long as the dictionary.
        unsafe { v.cast::<CFType>().as_ref() }
    }
    fn int(dict: &CFDictionary, key: &str) -> Option<i32> {
        // A row whose value is not a number is skipped, not read as one.
        let number = value(dict, key)?.downcast_ref::<CFNumber>()?;
        let mut out = 0i32;
        // SAFETY: `out` holds an `IntType`.
        let ok = unsafe { number.value(CFNumberType::IntType, std::ptr::from_mut(&mut out).cast()) };
        ok.then_some(out)
    }
    fn string(dict: &CFDictionary, key: &str) -> Option<String> {
        value(dict, key)?.downcast_ref::<CFString>().map(ToString::to_string)
    }

    // The same list xcap reads: on-screen windows, topmost first, without the desktop's own elements.
    let array = CGWindowListCopyWindowInfo(CGWindowListOption::OptionOnScreenOnly | CGWindowListOption::ExcludeDesktopElements, 0)?;
    let mut rows = Vec::new();
    for i in 0..array.count() {
        // SAFETY: the array's items are window dictionaries; a null item is skipped.
        let dict = unsafe { array.value_at_index(i).cast::<CFDictionary>().as_ref() };
        let Some(dict) = dict else { continue };
        let (Some(id), Some(layer)) = (int(dict, "kCGWindowNumber"), int(dict, "kCGWindowLayer")) else { continue };
        let owner = string(dict, "kCGWindowOwnerName").unwrap_or_default();
        let mut rect = CGRect::default();
        let bounds = value(dict, "kCGWindowBounds").and_then(|b| {
            // The bounds are a rectangle's dictionary representation; anything else gives no area.
            let b = b.downcast_ref::<CFDictionary>()?;
            // SAFETY: `b` is a live CFDictionary, and `rect` is a rectangle to fill.
            unsafe { CGRectMakeWithDictionaryRepresentation(Some(b), &mut rect) }.then_some(())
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
            row(1, CURSOR_LAYER, "Window Server", 28.0, 40.0),
            row(2, 24, "Window Server", 1920.0, 24.0),
            row(3, 21, "Notification Centre", 1920.0, 1080.0),
            row(4, 20, "Dock", 1920.0, 1080.0),
            row(5, 0, "Finder", 800.0, 600.0),
            row(6, 0, "ShareX", 700.0, 500.0),
            row(7, 0, "Weather", 300.0, 300.0),
            row(8, -1, "Dock", 1920.0, 1080.0),
            // A Picture in Picture window floats above the others on layer 3.
            row(9, 3, "Safari", 400.0, 225.0),
        ]
    }

    #[test]
    fn only_app_windows_are_kept() {
        let ids = app_window_ids(&list());
        let mut ids: Vec<u32> = ids.into_iter().collect();
        ids.sort();
        assert_eq!(ids, vec![5, 6, 7, 9]);
    }

    #[test]
    fn the_menu_bar_notification_centre_the_dock_and_the_pointer_are_not_app_windows() {
        // The cursor's level is 2147483630.
        for (layer, owner) in [
            (i32::MAX - 17, "Window Server"),
            (25, "Window Server"),
            (24, "Window Server"),
            (24, "SystemUIServer"),
            (21, "Notification Centre"),
            (20, "Dock"),
            (-1, "Dock"),
        ] {
            assert!(!is_app_window(&row(1, layer, owner, 1920.0, 1080.0)), "{owner} on layer {layer}");
        }
        assert!(is_app_window(&row(1, 0, "Finder", 800.0, 600.0)));
    }

    #[test]
    fn floating_app_windows_below_the_dock_are_kept() {
        // Floating (3), modal panel (8), and the highest layer below the Dock (19): Picture in Picture, palettes.
        for layer in [1, 3, 8, 19] {
            assert!(is_app_window(&row(1, layer, "Safari", 400.0, 225.0)), "layer {layer}");
        }
        assert!(!is_app_window(&row(1, DOCK_LAYER, "Safari", 400.0, 225.0)));
        assert!(!is_app_window(&row(1, DOCK_LAYER + 1, "Safari", 400.0, 225.0)));
    }

    #[test]
    fn a_layer_0_window_of_the_window_server_or_with_no_area_is_not_kept() {
        assert!(!is_app_window(&row(1, 0, "Window Server", 800.0, 600.0)));
        assert!(!is_app_window(&row(1, 0, "Finder", 0.0, 600.0)));
        assert!(!is_app_window(&row(1, 0, "Finder", 800.0, 0.5)));
    }

    #[test]
    fn the_pointer_window_is_the_window_server_window_at_the_cursor_level() {
        // The pointer's window sits at `kCGCursorWindowLevel`, above everything else: row 1 of the list.
        let mut rows = list();
        assert_eq!(pointer_window(&rows), Some(1));
        // No pointer window in a list (a Mac without one): nothing to leave out.
        rows.remove(0);
        assert_eq!(pointer_window(&rows), None);
        // Not the menu bar (24), a status item (25), a small Window Server window on layer 100 (above the status
        // items, not at the cursor level), another app's window, nor one with no area.
        for r in [
            row(1, 24, "Window Server", 28.0, 40.0),
            row(2, 25, "Window Server", 28.0, 40.0),
            row(3, 100, "Window Server", 28.0, 40.0),
            row(4, CURSOR_LAYER - 1, "Window Server", 28.0, 40.0),
            row(5, CURSOR_LAYER, "Dock", 28.0, 40.0),
            row(6, CURSOR_LAYER, "Window Server", 0.0, 0.0),
        ] {
            assert_eq!(pointer_window(std::slice::from_ref(&r)), None, "{r:?}");
        }
        // A layer 100 window above the pointer's own does not take its place; the topmost match wins.
        let rows = [
            row(7, 100, "Window Server", 30.0, 30.0),
            row(8, CURSOR_LAYER, "Window Server", 28.0, 40.0),
            row(9, CURSOR_LAYER, "Window Server", 28.0, 40.0),
            row(10, 0, "Finder", 800.0, 600.0),
        ];
        assert_eq!(pointer_window(&rows), Some(8));
    }

    #[test]
    fn the_first_hit_in_a_topmost_first_list_is_an_app_window() {
        let rows = list();
        let ids = app_window_ids(&rows);
        let first = rows.iter().find(|r| ids.contains(&r.id)).unwrap();
        assert_eq!(first.owner, "Finder");
    }

    /// The real list: every kept window is below the Dock's layer, and the menu bar is never among them. Without a login session
    /// (an SSH shell, a CI job) the Window Server gives no list, and there is nothing to check.
    #[cfg(target_os = "macos")]
    #[test]
    fn the_real_window_list_keeps_no_system_window() {
        let Some(rows) = super::list() else { return };
        let ids = on_screen_app_window_ids().unwrap();
        for r in rows.iter().filter(|r| ids.contains(&r.id)) {
            assert!((NORMAL_LAYER..DOCK_LAYER).contains(&r.layer), "{r:?}");
        }
        assert!(rows.iter().filter(|r| r.layer == 24).all(|r| !ids.contains(&r.id)));
    }
}
