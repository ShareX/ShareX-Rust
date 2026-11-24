//! Window operations GPUI does not offer: hiding and showing a window, and keeping it on top.

use gpui::Window;

#[cfg(target_os = "windows")]
fn hwnd(window: &Window) -> Option<windows_sys::Win32::Foundation::HWND> {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    match HasWindowHandle::window_handle(window).ok()?.as_raw() {
        RawWindowHandle::Win32(h) => Some(h.hwnd.get() as windows_sys::Win32::Foundation::HWND),
        _ => None,
    }
}

/// The window's native handle (`HWND` on Windows), or 0 where it has none to compare with other windows.
pub fn native_handle(window: &Window) -> isize {
    #[cfg(target_os = "windows")]
    {
        hwnd(window).map_or(0, |h| h as isize)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = window;
        0
    }
}

/// Shows or hides a window without closing it. Returns whether the window was visible before hiding.
pub fn set_window_visible(window: &mut Window, visible: bool) -> bool {
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::UI::WindowsAndMessaging::{IsWindowVisible, ShowWindow, SW_HIDE, SW_SHOW};
        let Some(h) = hwnd(window) else { return false };
        unsafe {
            let was_visible = IsWindowVisible(h) != 0;
            ShowWindow(h, if visible { SW_SHOW } else { SW_HIDE });
            was_visible
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        // Elsewhere the window is minimized instead, which also takes it out of the screenshot.
        if !visible {
            window.minimize_window();
            true
        } else {
            window.activate_window();
            false
        }
    }
}

/// Keeps a window above the others (`Topmost`).
pub fn set_topmost(window: &mut Window, topmost: bool) {
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::UI::WindowsAndMessaging::{SetWindowPos, HWND_NOTOPMOST, HWND_TOPMOST, SWP_NOMOVE, SWP_NOSIZE};
        if let Some(h) = hwnd(window) {
            unsafe {
                SetWindowPos(h, if topmost { HWND_TOPMOST } else { HWND_NOTOPMOST }, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE);
            }
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (window, topmost);
        log::warn!("always on top is not supported on this platform yet");
    }
}

/// Makes a window a plain popup without any frame (GPUI's popups are overlapped windows, which Windows gives a
/// border), without Windows 11's border, rounded corners and shadow, and brings it to the front. `rect` (desktop
/// pixels: x, y, width, height) places it exactly; otherwise it stays where its visible frame was.
pub fn make_menu_popup(window: &mut Window, activate: bool, rect: Option<(i32, i32, i32, i32)>) {
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::Graphics::Dwm::{
            DwmSetWindowAttribute, DWMNCRP_DISABLED, DWMWA_BORDER_COLOR, DWMWA_NCRENDERING_POLICY, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND,
        };
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            SetForegroundWindow, SetWindowLongPtrW, SetWindowPos, GWL_STYLE, HWND_TOPMOST, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
            WS_POPUP, WS_VISIBLE,
        };
        let Some(h) = hwnd(window) else { return };
        let none: u32 = 0xFFFF_FFFE; // DWMWA_COLOR_NONE
        let corners = DWMWCP_DONOTROUND;
        let policy = DWMNCRP_DISABLED;
        unsafe {
            // GPUI placed the visible frame of an overlapped window (its invisible resize borders lie outside);
            // a popup has no such borders, so it goes back to where the frame was.
            let mut visible = windows_sys::Win32::Foundation::RECT { left: 0, top: 0, right: 0, bottom: 0 };
            let have = windows_sys::Win32::Graphics::Dwm::DwmGetWindowAttribute(
                h,
                windows_sys::Win32::Graphics::Dwm::DWMWA_EXTENDED_FRAME_BOUNDS as u32,
                &mut visible as *mut _ as _,
                std::mem::size_of::<windows_sys::Win32::Foundation::RECT>() as u32,
            ) == 0;
            // Keep the visibility it has: a window created hidden must not appear here, even for a moment (Windows
            // shows the wait cursor over a new window whose thread is still busy creating it).
            let visible_bit = windows_sys::Win32::UI::WindowsAndMessaging::GetWindowLongPtrW(h, GWL_STYLE) as u32 & WS_VISIBLE;
            SetWindowLongPtrW(h, GWL_STYLE, (WS_POPUP | visible_bit) as isize);
            if let Some((x, y, w, hgt)) = rect {
                SetWindowPos(h, HWND_TOPMOST, x, y, w, hgt, SWP_FRAMECHANGED | SWP_NOACTIVATE);
            } else if have {
                SetWindowPos(h, HWND_TOPMOST, visible.left, visible.top, visible.right - visible.left, visible.bottom - visible.top, SWP_FRAMECHANGED | SWP_NOACTIVATE);
            } else {
                SetWindowPos(h, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_FRAMECHANGED | SWP_NOACTIVATE);
            }
            DwmSetWindowAttribute(h, DWMWA_NCRENDERING_POLICY as u32, &policy as *const _ as _, 4);
            DwmSetWindowAttribute(h, DWMWA_BORDER_COLOR as u32, &none as *const u32 as _, 4);
            DwmSetWindowAttribute(h, DWMWA_WINDOW_CORNER_PREFERENCE as u32, &corners as *const _ as _, 4);
            if activate {
                SetForegroundWindow(h);
            }
        }
    }
    #[cfg(not(target_os = "windows"))]
    let _ = (window, activate, rect);
}

/// Makes a window a notification: a plain topmost popup at `rect` (desktop pixels: x, y, width, height) that never
/// takes the focus and stays out of the taskbar and Alt+Tab (`WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE`). Elsewhere GPUI's
/// popup window already is one.
pub fn make_notification_window(window: &mut Window, rect: (i32, i32, i32, i32)) {
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            GetWindowLongPtrW, SetWindowLongPtrW, GWLP_WNDPROC, GWL_EXSTYLE, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
        };
        if let Some(h) = hwnd(window) {
            unsafe {
                let ex = GetWindowLongPtrW(h, GWL_EXSTYLE) as u32;
                SetWindowLongPtrW(h, GWL_EXSTYLE, (ex | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE) as isize);
                // GPUI answers WM_MOUSEACTIVATE with MA_ACTIVATE, which activates a window even with
                // WS_EX_NOACTIVATE; a click on the notification must leave the focus where it is.
                let ours = no_activate_proc as *const () as isize;
                let previous = GetWindowLongPtrW(h, GWLP_WNDPROC);
                if previous != 0 && previous != ours {
                    GPUI_WNDPROC.store(previous, std::sync::atomic::Ordering::Relaxed);
                    SetWindowLongPtrW(h, GWLP_WNDPROC, ours);
                }
            }
        }
        make_menu_popup(window, false, Some(rect));
    }
    #[cfg(not(target_os = "windows"))]
    let _ = (window, rect);
}

/// GPUI's window procedure, which every GPUI window shares, called by [`no_activate_proc`] for everything else.
#[cfg(target_os = "windows")]
static GPUI_WNDPROC: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);

#[cfg(target_os = "windows")]
unsafe extern "system" fn no_activate_proc(
    h: windows_sys::Win32::Foundation::HWND,
    msg: u32,
    wparam: windows_sys::Win32::Foundation::WPARAM,
    lparam: windows_sys::Win32::Foundation::LPARAM,
) -> windows_sys::Win32::Foundation::LRESULT {
    use windows_sys::Win32::UI::WindowsAndMessaging::{CallWindowProcW, DefWindowProcW, MA_NOACTIVATE, WM_MOUSEACTIVATE, WNDPROC};
    if msg == WM_MOUSEACTIVATE {
        return MA_NOACTIVATE as _;
    }
    let previous = GPUI_WNDPROC.load(std::sync::atomic::Ordering::Relaxed);
    if previous == 0 {
        return unsafe { DefWindowProcW(h, msg, wparam, lparam) };
    }
    // SAFETY: `previous` is GPUI's window procedure, read with `GetWindowLongPtrW` from a GPUI window.
    let proc: WNDPROC = unsafe { std::mem::transmute::<isize, WNDPROC>(previous) };
    unsafe { CallWindowProcW(proc, h, msg, wparam, lparam) }
}

/// Hides a window at once (Windows), before GPUI destroys it later, so a capture that starts right away does not see
/// it. Elsewhere closing the window is enough.
pub fn hide_window_now(window: &mut Window) {
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::UI::WindowsAndMessaging::{ShowWindow, SW_HIDE};
        if let Some(h) = hwnd(window) {
            unsafe {
                ShowWindow(h, SW_HIDE);
            }
        }
    }
    #[cfg(not(target_os = "windows"))]
    let _ = window;
}

/// Moves a hidden popup over `rect` (desktop pixels: x, y, width, height), shows it in front of everything and
/// activates it.
pub fn show_popup(window: &mut Window, rect: (i32, i32, i32, i32)) {
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::UI::WindowsAndMessaging::{SetForegroundWindow, SetWindowPos, HWND_TOPMOST, SWP_SHOWWINDOW};
        let Some(h) = hwnd(window) else { return };
        unsafe {
            SetWindowPos(h, HWND_TOPMOST, rect.0, rect.1, rect.2, rect.3, SWP_SHOWWINDOW);
            SetForegroundWindow(h);
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = rect;
        set_window_visible(window, true);
        window.activate_window();
    }
}

/// Lets the user move a window by dragging it with the left button held (`BeginMoveDrag`), for a left button press on
/// an element marked as `WindowControlArea::Drag`. On Windows that mark alone moves the window: Windows runs its move
/// loop when the press is left unhandled (GPUI's `start_window_move` does nothing there). Elsewhere the move starts
/// here.
pub fn begin_move_drag(window: &mut Window) {
    #[cfg(not(target_os = "windows"))]
    window.start_window_move();
    #[cfg(target_os = "windows")]
    let _ = window;
}

/// A window that another window can belong to (`ShowDialog(owner)`).
#[derive(Clone, Copy)]
pub struct Owner(#[cfg(target_os = "windows")] windows_sys::Win32::Foundation::HWND);

pub fn owner(window: &Window) -> Option<Owner> {
    #[cfg(target_os = "windows")]
    {
        hwnd(window).map(Owner)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = window;
        None
    }
}

/// Makes `window` belong to `owner`, so Windows keeps it above its owner. An owner that is always on top is in the
/// layer above all other windows, so the window joins that layer too.
pub fn set_owner(window: &mut Window, owner: Owner) {
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            GetWindowLongPtrW, SetWindowLongPtrW, SetWindowPos, GWLP_HWNDPARENT, GWL_EXSTYLE, HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE,
            SWP_NOSIZE, WS_EX_TOPMOST,
        };
        if let Some(h) = hwnd(window) {
            unsafe {
                SetWindowLongPtrW(h, GWLP_HWNDPARENT, owner.0 as isize);
                if GetWindowLongPtrW(owner.0, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST != 0 {
                    SetWindowPos(h, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
                }
            }
        }
    }
    #[cfg(not(target_os = "windows"))]
    let _ = (window, owner);
}

/// A window's position and size in desktop pixels (x, y, width, height).
pub fn window_rect(window: &Window) -> Option<(i32, i32, i32, i32)> {
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::UI::WindowsAndMessaging::GetWindowRect;
        let h = hwnd(window)?;
        let mut r = windows_sys::Win32::Foundation::RECT { left: 0, top: 0, right: 0, bottom: 0 };
        (unsafe { GetWindowRect(h, &mut r) } != 0).then(|| (r.left, r.top, r.right - r.left, r.bottom - r.top))
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = window;
        None
    }
}

/// Moves and sizes a window in desktop pixels (x, y, width, height), keeping its place in the z-order. On Windows it
/// happens right after the current event: moving the window inside it makes Windows report the new size while GPUI is
/// still busy with the event, so GPUI would drop that report and keep drawing the old size.
pub fn set_window_rect(window: &mut Window, rect: (i32, i32, i32, i32), cx: &mut gpui::App) {
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::UI::WindowsAndMessaging::{SetWindowPos, SWP_NOACTIVATE, SWP_NOZORDER};
        let _ = &window;
        if let Some(h) = hwnd(window) {
            cx.foreground_executor()
                .spawn(async move {
                    unsafe {
                        SetWindowPos(h, std::ptr::null_mut(), rect.0, rect.1, rect.2, rect.3, SWP_NOZORDER | SWP_NOACTIVATE);
                    }
                })
                .detach();
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        // Without desktop coordinates, only the size follows, in the window's own scale.
        let _ = cx;
        let scale = window.scale_factor();
        window.resize(gpui::size(gpui::px(rect.2 as f32 / scale), gpui::px(rect.3 as f32 / scale)));
    }
}

/// The usable area (without the taskbar) of the monitor under the pointer, in desktop pixels (x, y, width, height)
/// (`CaptureHelpers.GetActiveScreenWorkingArea`).
pub fn active_work_area() -> Option<(i32, i32, i32, i32)> {
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTONEAREST};
        use windows_sys::Win32::UI::WindowsAndMessaging::GetCursorPos;
        unsafe {
            let mut pt = windows_sys::Win32::Foundation::POINT { x: 0, y: 0 };
            GetCursorPos(&mut pt);
            let monitor = MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST);
            let mut info: MONITORINFO = std::mem::zeroed();
            info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
            (GetMonitorInfoW(monitor, &mut info) != 0).then(|| {
                let r = info.rcWork;
                (r.left, r.top, r.right - r.left, r.bottom - r.top)
            })
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        None
    }
}

/// Whether a mouse button is down right now (Windows), for closing menus on a click anywhere.
pub fn any_mouse_button_down() -> bool {
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON, VK_MBUTTON, VK_RBUTTON};
        unsafe { [VK_LBUTTON, VK_RBUTTON, VK_MBUTTON].iter().any(|k| (GetAsyncKeyState(*k as i32) as u16 & 0x8000) != 0) }
    }
    #[cfg(not(target_os = "windows"))]
    {
        false
    }
}

/// The bounds of a full screen overlay over one display. Windows: a fullscreen popup covers the monitor exactly.
/// Elsewhere: a borderless window over the display (a macOS fullscreen window would open a new Space).
pub fn overlay_window_bounds(bounds: gpui::Bounds<gpui::Pixels>) -> gpui::WindowBounds {
    if cfg!(target_os = "windows") {
        gpui::WindowBounds::Fullscreen(bounds)
    } else {
        gpui::WindowBounds::Windowed(bounds)
    }
}

/// The size of a small icon, as the tray draws it (`SM_CXSMICON`, `SM_CYSMICON` on Windows, 16 elsewhere).
pub fn small_icon_size() -> (u32, u32) {
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXSMICON, SM_CYSMICON};
        let (w, h) = unsafe { (GetSystemMetrics(SM_CXSMICON), GetSystemMetrics(SM_CYSMICON)) };
        if w > 0 && h > 0 {
            return (w as u32, h as u32);
        }
    }
    (16, 16)
}
