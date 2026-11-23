//! Inspect window (`ShareX.Tools/Tools/InspectWindow`): the properties of a window or control picked on screen or
//! chosen from the list of visible windows, and its always-on-top and opacity settings.
//!
//! Reading and changing other applications' windows is Windows only (`InspectWindowService` and `WindowInfo` call
//! user32 directly, as ShareX does); elsewhere the list is empty and nothing can be picked.

use image::RgbaImage;

/// A native window handle (`HWND`); 0 is none.
pub type Handle = isize;

/// A rectangle in desktop pixels (`System.Drawing.Rectangle`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl Rect {
    /// `Rectangle.IsEmpty`: every field is zero.
    pub fn is_empty(&self) -> bool {
        *self == Rect::default()
    }
}

/// A window in the Select window list (`InspectWindowListItem`).
pub struct ListedWindow {
    pub handle: Handle,
    pub title: String,
    pub process_name: String,
    pub icon: Option<RgbaImage>,
}

impl ListedWindow {
    /// `DisplayName`: the title, then the process name after a dash.
    pub fn display_name(&self) -> String {
        display_name(&self.title, &self.process_name)
    }
}

/// `InspectWindowListItem.DisplayName`.
pub fn display_name(title: &str, process_name: &str) -> String {
    if process_name.trim().is_empty() { title.to_string() } else { format!("{title}  \u{2014}  {process_name}") }
}

/// What `WindowInfo` reads of a window. A value that cannot be read is empty (`TryGet`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WindowDetails {
    pub handle: Handle,
    pub title: String,
    pub class_name: String,
    pub process_name: String,
    pub process_file_name: String,
    pub process_id: Option<u32>,
    /// `CaptureHelpers.GetWindowRectangle`: the frame without invisible resize borders.
    pub rectangle: Rect,
    /// `NativeMethods.GetClientRect`: the client area in desktop pixels.
    pub client_rectangle: Rect,
    pub style: u32,
    pub ex_style: u32,
    pub top_most: bool,
    /// `WindowInfo.Opacity`: 255 unless the window is layered.
    pub opacity: u8,
}

/// The visible top-level windows with a title, sorted by title, without `ignored` (the Inspect window itself)
/// (`InspectWindowService.GetVisibleWindows`).
pub fn visible_windows(ignored: Handle) -> Vec<ListedWindow> {
    let mut windows = crate::sys::inspect_window::visible_windows(ignored);
    windows.sort_by_cached_key(|w| w.title.to_lowercase());
    windows
}

/// The window or control under a desktop pixel; with `top_level` its top-level window (`GetWindowAtPoint`).
pub fn window_at_point(x: i32, y: i32, top_level: bool) -> Handle {
    crate::sys::inspect_window::window_at_point(x, y, top_level)
}

/// Reads a window's properties (`InspectWindowViewModel.UpdateWindowInfo`).
pub fn details(handle: Handle) -> WindowDetails {
    crate::sys::inspect_window::details(handle)
}

/// The window's small icon, else its big one (`NativeMethods.GetApplicationIcon`).
pub fn icon(handle: Handle) -> Option<RgbaImage> {
    if handle == 0 { None } else { crate::sys::inspect_window::icon(handle) }
}

/// `WindowInfo.TopMost` setter.
pub fn set_top_most(handle: Handle, top_most: bool) -> anyhow::Result<()> {
    crate::sys::inspect_window::set_top_most(handle, top_most)
}

/// `WindowInfo.Opacity` setter: layered with this alpha below 255, not layered at 255.
pub fn set_opacity(handle: Handle, alpha: u8) -> anyhow::Result<()> {
    crate::sys::inspect_window::set_opacity(handle, alpha)
}

/// `Opacity = Math.Round(opacity / 255d * 100d)`: the slider's percentage for an alpha.
pub fn opacity_percent(alpha: u8) -> f32 {
    (alpha as f64 / 255.0 * 100.0).round_ties_even() as f32
}

/// `OnOpacityChanged`: the alpha for a slider percentage, clamped to 10..100 (`Math.Round` rounds halves to even).
pub fn opacity_alpha(percent: f32) -> u8 {
    (percent.clamp(10.0, 100.0) as f64 / 100.0 * 255.0).round_ties_even() as u8
}

/// `$"0x{handle.ToInt64():X8}"`.
pub fn format_handle(handle: Handle) -> String {
    format!("0x{:08X}", handle as i64)
}

/// `FormatRectangle`: empty for an empty rectangle, else `format` with `{0}` to `{3}` replaced by X, Y, width and
/// height (`InspectWindowViewModel_Rectangle_format`).
pub fn format_rectangle(rect: Rect, format: &str) -> String {
    if rect.is_empty() {
        return String::new();
    }
    format
        .replace("{0}", &rect.x.to_string())
        .replace("{1}", &rect.y.to_string())
        .replace("{2}", &rect.width.to_string())
        .replace("{3}", &rect.height.to_string())
}

/// `WindowStyles` (`ShareX.HelpersLib/Native/NativeEnums.cs`) in declaration order. ShareX formats both the style
/// and the extended style with this one enum, so a value shared by a `WS_` and a `WS_EX_` name shows the name .NET
/// picks for it.
const WINDOW_STYLES: &[(&str, u32)] = &[
    ("WS_OVERLAPPED", 0x0000_0000),
    ("WS_POPUP", 0x8000_0000),
    ("WS_CHILD", 0x4000_0000),
    ("WS_MINIMIZE", 0x2000_0000),
    ("WS_VISIBLE", 0x1000_0000),
    ("WS_DISABLED", 0x0800_0000),
    ("WS_CLIPSIBLINGS", 0x0400_0000),
    ("WS_CLIPCHILDREN", 0x0200_0000),
    ("WS_MAXIMIZE", 0x0100_0000),
    ("WS_BORDER", 0x0080_0000),
    ("WS_DLGFRAME", 0x0040_0000),
    ("WS_VSCROLL", 0x0020_0000),
    ("WS_HSCROLL", 0x0010_0000),
    ("WS_SYSMENU", 0x0008_0000),
    ("WS_THICKFRAME", 0x0004_0000),
    ("WS_GROUP", 0x0002_0000),
    ("WS_TABSTOP", 0x0001_0000),
    ("WS_MINIMIZEBOX", 0x0002_0000),
    ("WS_MAXIMIZEBOX", 0x0001_0000),
    ("WS_CAPTION", 0x00C0_0000),
    ("WS_TILED", 0x0000_0000),
    ("WS_ICONIC", 0x2000_0000),
    ("WS_SIZEBOX", 0x0004_0000),
    ("WS_TILEDWINDOW", 0x00CF_0000),
    ("WS_OVERLAPPEDWINDOW", 0x00CF_0000),
    ("WS_POPUPWINDOW", 0x8088_0000),
    ("WS_CHILDWINDOW", 0x4000_0000),
    ("WS_EX_DLGMODALFRAME", 0x0000_0001),
    ("WS_EX_NOPARENTNOTIFY", 0x0000_0004),
    ("WS_EX_TOPMOST", 0x0000_0008),
    ("WS_EX_ACCEPTFILES", 0x0000_0010),
    ("WS_EX_TRANSPARENT", 0x0000_0020),
    ("WS_EX_MDICHILD", 0x0000_0040),
    ("WS_EX_TOOLWINDOW", 0x0000_0080),
    ("WS_EX_WINDOWEDGE", 0x0000_0100),
    ("WS_EX_CLIENTEDGE", 0x0000_0200),
    ("WS_EX_CONTEXTHELP", 0x0000_0400),
    ("WS_EX_RIGHT", 0x0000_1000),
    ("WS_EX_LEFT", 0x0000_0000),
    ("WS_EX_RTLREADING", 0x0000_2000),
    ("WS_EX_LTRREADING", 0x0000_0000),
    ("WS_EX_LEFTSCROLLBAR", 0x0000_4000),
    ("WS_EX_RIGHTSCROLLBAR", 0x0000_0000),
    ("WS_EX_CONTROLPARENT", 0x0001_0000),
    ("WS_EX_STATICEDGE", 0x0002_0000),
    ("WS_EX_APPWINDOW", 0x0004_0000),
    ("WS_EX_OVERLAPPEDWINDOW", 0x0000_0300),
    ("WS_EX_PALETTEWINDOW", 0x0000_0188),
    ("WS_EX_LAYERED", 0x0008_0000),
    ("WS_EX_NOINHERITLAYOUT", 0x0010_0000),
    ("WS_EX_LAYOUTRTL", 0x0040_0000),
    ("WS_EX_COMPOSITED", 0x0200_0000),
    ("WS_EX_NOACTIVATE", 0x0800_0000),
];

/// `WindowStyles.ToString().Replace(", ", NewLine)`: .NET's `[Flags]` formatting, one name per line. The names are
/// sorted by value (a stable sort, so equal values keep their declaration order); an exact match is the last name
/// with that value; otherwise names are taken from the largest value down until every bit is covered, and shown
/// smallest first. Bits no name covers make it the decimal number.
pub fn format_window_styles(value: u32) -> String {
    let mut sorted = WINDOW_STYLES.to_vec();
    sorted.sort_by_key(|(_, v)| *v);
    if value == 0 {
        return sorted.first().filter(|(_, v)| *v == 0).map_or("0", |(n, _)| n).to_string();
    }
    if let Some((name, _)) = sorted.iter().rev().find(|(_, v)| *v == value) {
        return name.to_string();
    }
    let mut rest = value;
    let mut found = Vec::new();
    for (name, v) in sorted.iter().rev() {
        if *v != 0 && *v <= value && rest & v == *v {
            rest &= !v;
            found.push(*name);
            if rest == 0 {
                break;
            }
        }
    }
    if rest != 0 {
        return value.to_string();
    }
    found.reverse();
    found.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn style_names_follow_dotnet_flags_formatting() {
        assert_eq!(format_window_styles(0), "WS_OVERLAPPED");
        // A normal top-level window: the composite name covers caption, frame and boxes, and WS_CLIPCHILDREN shows
        // as WS_EX_COMPOSITED, which has the same value and is declared later.
        assert_eq!(format_window_styles(0x16CF_0000), "WS_OVERLAPPEDWINDOW\nWS_EX_COMPOSITED\nWS_CLIPSIBLINGS\nWS_VISIBLE");
        // Equal values: the last declared name wins.
        assert_eq!(format_window_styles(0x4000_0000), "WS_CHILDWINDOW");
        assert_eq!(format_window_styles(0x0001_0000), "WS_EX_CONTROLPARENT");
        assert_eq!(format_window_styles(0x0000_0100 | 0x0004_0000 | 0x0000_0008), "WS_EX_TOPMOST\nWS_EX_WINDOWEDGE\nWS_EX_APPWINDOW");
        assert_eq!(format_window_styles(0x0000_0300), "WS_EX_OVERLAPPEDWINDOW");
        // A bit without a name (0x2) gives the number.
        assert_eq!(format_window_styles(0x1000_0002), "268435458");
    }

    #[test]
    fn opacity_rounds_like_dotnet() {
        assert_eq!(opacity_percent(255), 100.0);
        assert_eq!(opacity_percent(128), 50.0);
        assert_eq!(opacity_percent(0), 0.0);
        // 25.5, 76.5 and 127.5 round to the even neighbour.
        assert_eq!(opacity_alpha(10.0), 26);
        assert_eq!(opacity_alpha(30.0), 76);
        assert_eq!(opacity_alpha(50.0), 128);
        assert_eq!(opacity_alpha(100.0), 255);
        assert_eq!(opacity_alpha(0.0), 26);
    }

    #[test]
    fn formats_handles_rectangles_and_names() {
        assert_eq!(format_handle(0x1A2B), "0x00001A2B");
        assert_eq!(format_handle(0x1_2345_6789), "0x123456789");
        let format = "X: {0}  Y: {1}  |  Width: {2}  Height: {3}";
        assert_eq!(format_rectangle(Rect { x: -8, y: 10, width: 800, height: 600 }, format), "X: -8  Y: 10  |  Width: 800  Height: 600");
        assert_eq!(format_rectangle(Rect::default(), format), "");
        assert_eq!(format_rectangle(Rect { x: 5, y: 5, width: 0, height: 0 }, format), "X: 5  Y: 5  |  Width: 0  Height: 0");
        assert_eq!(display_name("Untitled - Notepad", "notepad"), "Untitled - Notepad  \u{2014}  notepad");
        assert_eq!(display_name("Desktop", " "), "Desktop");
    }
}
