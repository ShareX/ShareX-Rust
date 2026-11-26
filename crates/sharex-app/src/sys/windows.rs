//! Windows: the accent color and its change event from WinRT's `UISettings`, the API Avalonia's
//! `Win32PlatformSettings` reads; the taskbar button's progress through `ITaskbarList3` (`TaskbarManager`).

use super::TaskbarProgress;
use sharex_theme::Rgba8;
use std::cell::RefCell;
use windows::Foundation::TypedEventHandler;
use windows::UI::ViewManagement::{UIColorType, UISettings};
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
use windows::Win32::UI::Shell::{ITaskbarList3, TaskbarList, TBPF_NOPROGRESS};

/// The system accent color (`UIColorType.Accent`), or `None` where `UISettings` is unavailable.
pub fn system_accent_color() -> Option<Rgba8> {
    let settings = UISettings::new().ok()?;
    let c = settings.GetColorValue(UIColorType::Accent).ok()?;
    Some(Rgba8 { r: c.R, g: c.G, b: c.B, a: c.A })
}

/// Keeps a system color watch alive; dropping it stops the notifications.
pub struct ColorWatch {
    settings: UISettings,
    token: i64,
}

impl Drop for ColorWatch {
    fn drop(&mut self) {
        let _ = self.settings.RemoveColorValuesChanged(self.token);
    }
}

/// Calls `on_change`, on a background thread, when the system's theme or accent color changes
/// (`UISettings.ColorValuesChanged`).
pub fn watch_system_colors(on_change: impl Fn() + Send + 'static) -> Option<ColorWatch> {
    let settings = UISettings::new().ok()?;
    let handler = TypedEventHandler::<UISettings, windows::core::IInspectable>::new(move |_, _| {
        on_change();
        Ok(())
    });
    match settings.ColorValuesChanged(&handler) {
        Ok(token) => Some(ColorWatch { settings, token }),
        Err(e) => {
            log::warn!("cannot watch the system colors: {e}");
            None
        }
    }
}

thread_local! {
    /// The taskbar list, created on first use on the UI thread and kept (`TaskbarManager.TaskbarList`).
    static TASKBAR: RefCell<Option<ITaskbarList3>> = const { RefCell::new(None) };
}

fn create() -> windows::core::Result<ITaskbarList3> {
    // GPUI has initialized COM (`OleInitialize`) on its UI thread, where this runs.
    unsafe {
        let taskbar: ITaskbarList3 = CoCreateInstance(&TaskbarList, None, CLSCTX_INPROC_SERVER)?;
        taskbar.HrInit()?;
        Ok(taskbar)
    }
}

fn apply(taskbar: &ITaskbarList3, hwnd: HWND, progress: TaskbarProgress) -> windows::core::Result<()> {
    unsafe {
        match progress {
            TaskbarProgress::None => taskbar.SetProgressState(hwnd, TBPF_NOPROGRESS),
            // Setting a value also turns the bar on, in the normal state (`TaskbarProgressBarStatus.Normal`).
            TaskbarProgress::Value(value) => taskbar.SetProgressValue(hwnd, value.min(100), 100),
        }
    }
}

/// Sets the progress on the taskbar button of the window with this native handle (`TaskbarManager`).
pub fn set_taskbar_progress(native_handle: isize, progress: TaskbarProgress) {
    if native_handle == 0 {
        return;
    }
    let hwnd = HWND(native_handle as *mut _);
    TASKBAR.with_borrow_mut(|cached| {
        // A call that fails on the kept taskbar list drops it and tries once more with a new one, as `InvokeTaskbar`
        // recreates a stale one.
        let tries = if cached.is_some() { 2 } else { 1 };
        for _ in 0..tries {
            let taskbar = match cached.take().map_or_else(create, Ok) {
                Ok(t) => t,
                Err(e) => {
                    // Said once: without Explorer's taskbar every update fails the same way.
                    static WARNED: std::sync::Once = std::sync::Once::new();
                    WARNED.call_once(|| log::warn!("taskbar progress: {e}"));
                    return;
                }
            };
            match apply(&taskbar, hwnd, progress) {
                Ok(()) => {
                    *cached = Some(taskbar);
                    return;
                }
                Err(e) => log::debug!("taskbar progress: {e}"),
            }
        }
    });
}

/// Every monitor's bounds and work area (without the taskbar) in desktop pixels, as (x, y, width, height)
/// (`Screen.Bounds` and `Screen.WorkingArea`).
pub fn monitor_work_areas() -> Vec<(super::DesktopRect, super::DesktopRect)> {
    use windows_sys::Win32::Foundation::{LPARAM, RECT};
    use windows_sys::Win32::Graphics::Gdi::{EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFO};

    fn rect(r: &RECT) -> (i32, i32, i32, i32) {
        (r.left, r.top, r.right - r.left, r.bottom - r.top)
    }
    unsafe extern "system" fn each(monitor: HMONITOR, _: HDC, _: *mut RECT, data: LPARAM) -> windows_sys::core::BOOL {
        // SAFETY: `data` is the `Vec` passed to `EnumDisplayMonitors` below, alive for the whole call.
        let list = unsafe { &mut *(data as *mut Vec<(super::DesktopRect, super::DesktopRect)>) };
        let mut info: MONITORINFO = unsafe { std::mem::zeroed() };
        info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        if unsafe { GetMonitorInfoW(monitor, &mut info) } != 0 {
            list.push((rect(&info.rcMonitor), rect(&info.rcWork)));
        }
        1
    }
    let mut list = Vec::new();
    unsafe {
        EnumDisplayMonitors(std::ptr::null_mut(), std::ptr::null(), Some(each), &mut list as *mut _ as LPARAM);
    }
    list
}

/// Moves a popup over `rect` (desktop pixels: x, y, width, height; where it is when `None`) and shows it in front of
/// everything, activated or not, by its native handle. Call it outside GPUI's updates (from a spawned task): GPUI updates the app from inside
/// `SetWindowPos` when a window lands on another monitor (its display changed), which panics while the app is busy
/// with an event. Returns whether it was handled.
pub fn show_popup_at(native_handle: isize, rect: Option<super::DesktopRect>, activate: bool) -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        SetForegroundWindow, SetWindowPos, HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW,
    };
    if native_handle == 0 {
        return false;
    }
    let h = native_handle as windows_sys::Win32::Foundation::HWND;
    let mut flags = if activate { SWP_SHOWWINDOW } else { SWP_SHOWWINDOW | SWP_NOACTIVATE };
    let (x, y, w, hgt) = rect.unwrap_or_else(|| {
        flags |= SWP_NOMOVE | SWP_NOSIZE;
        (0, 0, 0, 0)
    });
    unsafe {
        SetWindowPos(h, HWND_TOPMOST, x, y, w, hgt, flags);
        if activate {
            SetForegroundWindow(h);
        }
    }
    true
}

/// Lets a window take the user's input or not (`EnableWindow`), by its native handle, as Avalonia disables a window
/// while a dialog it owns is open (`ShowDialog(owner)`). A disabled window gets no clicks, hover or drops; a click on
/// it brings its dialog to the front instead. Returns whether it was handled.
pub fn set_window_enabled(native_handle: isize, enabled: bool) -> bool {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::EnableWindow;
    if native_handle == 0 {
        return false;
    }
    unsafe { EnableWindow(native_handle as windows_sys::Win32::Foundation::HWND, enabled.into()) };
    true
}

/// Takes a window off the taskbar (`ShowInTaskbar="False"`), by its native handle. GPUI gives every window
/// `WS_EX_APPWINDOW`, which puts even an owned window there. The taskbar only sees the change while the window is
/// hidden, so a visible window is hidden for it and shown again (call it before the window's first frame). Returns
/// whether it was handled.
pub fn hide_from_taskbar(native_handle: isize) -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetWindowLongPtrW, IsWindowVisible, SetWindowLongPtrW, ShowWindow, GWL_EXSTYLE, SW_HIDE, SW_SHOW, WS_EX_APPWINDOW,
    };
    if native_handle == 0 {
        return false;
    }
    let h = native_handle as windows_sys::Win32::Foundation::HWND;
    unsafe {
        let ex = GetWindowLongPtrW(h, GWL_EXSTYLE) as u32;
        if ex & WS_EX_APPWINDOW != 0 {
            let visible = IsWindowVisible(h) != 0;
            if visible {
                ShowWindow(h, SW_HIDE);
            }
            SetWindowLongPtrW(h, GWL_EXSTYLE, (ex & !WS_EX_APPWINDOW) as isize);
            if visible {
                ShowWindow(h, SW_SHOW);
            }
        }
    }
    true
}
