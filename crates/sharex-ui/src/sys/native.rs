//! Window operations GPUI does not offer, for dialogs: who owns a window, keeping it on top or off the taskbar,
//! disabling its owner, and its place in desktop pixels. Windows has them all; elsewhere they do nothing (and say so in
//! their return value) and the caller falls back on what GPUI does.

use gpui::{App, Window};

#[cfg(windows)]
use windows_sys::Win32::Foundation::HWND;

#[cfg(windows)]
fn hwnd(window: &Window) -> Option<HWND> {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    match HasWindowHandle::window_handle(window).ok()?.as_raw() {
        RawWindowHandle::Win32(h) => Some(h.hwnd.get() as HWND),
        _ => None,
    }
}

/// The window's native handle (`HWND` on Windows), or 0 where it has none to compare with other windows.
pub fn native_handle(window: &Window) -> isize {
    #[cfg(windows)]
    {
        hwnd(window).map_or(0, |h| h as isize)
    }
    #[cfg(not(windows))]
    {
        let _ = window;
        0
    }
}

/// Makes a window the system closes (its caption's close button, Alt+F4, the taskbar) go the way GPUI closes one
/// itself, for every window of the app from now on (#1039). On Windows GPUI lets the system destroy the native window
/// first and keeps using its handle until it removes the window, which logs "Invalid window handle". Elsewhere this
/// does nothing.
pub fn close_windows_through_gpui(cx: &mut App) {
    #[cfg(windows)]
    super::windows_close::install(cx);
    #[cfg(not(windows))]
    let _ = cx;
}

/// Hides a window at once, also from inside an app update, so a capture or a look at the window under a point that
/// comes right after does not see it (#1039, #1067). It only hides: no move, size or `WM_SHOWWINDOW` that GPUI would
/// handle inside the update, and when the window was the active one, the window Windows activates instead hears of it
/// right after the update (with [`close_windows_through_gpui`] installed). Elsewhere this does nothing: closing or
/// minimizing the window is the caller's way there.
pub fn hide_now(window: &mut Window) {
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            SetWindowPos, SWP_HIDEWINDOW, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER,
        };
        if let Some(h) = hwnd(window) {
            super::windows_close::activation_after_update_during(|| unsafe {
                SetWindowPos(h, std::ptr::null_mut(), 0, 0, 0, 0, SWP_HIDEWINDOW | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
            });
        }
    }
    #[cfg(not(windows))]
    let _ = window;
}

/// Keeps a window above the others (`Topmost`). Like Avalonia, this does not activate it.
pub fn set_topmost(window: &mut Window, topmost: bool) {
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            SetWindowPos, HWND_NOTOPMOST, HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
        };
        if let Some(h) = hwnd(window) {
            unsafe {
                SetWindowPos(h, if topmost { HWND_TOPMOST } else { HWND_NOTOPMOST }, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            }
        }
    }
    #[cfg(not(windows))]
    {
        let _ = (window, topmost);
        log::warn!("always on top is not supported on this platform yet");
    }
}

/// A window that another window can belong to (`ShowDialog(owner)`).
#[derive(Clone, Copy)]
pub struct Owner(#[cfg(windows)] HWND);

pub fn owner(window: &Window) -> Option<Owner> {
    #[cfg(windows)]
    {
        hwnd(window).map(Owner)
    }
    #[cfg(not(windows))]
    {
        let _ = window;
        None
    }
}

/// Makes `window` belong to `owner`, so Windows keeps it above its owner. An owner that is always on top is in the
/// layer above all other windows, so the window joins that layer too.
pub fn set_owner(window: &mut Window, owner: Owner) {
    #[cfg(windows)]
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
    #[cfg(not(windows))]
    let _ = (window, owner);
}

/// A hidden window that owns the windows that have no owner of their own but stay off the taskbar, as Avalonia's
/// `OffscreenParentWindow` does for `ShowInTaskbar="False"`: Windows lists every visible window without an owner
/// there. Created once, on the UI thread, and never shown. None where there is no such thing (or it can't be made).
pub fn hidden_owner() -> Option<Owner> {
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::WindowsAndMessaging::{CreateWindowExW, WS_POPUP};
        thread_local! {
            static HIDDEN: isize = {
                // A system class (`STATIC`) needs no registration; a popup without `WS_VISIBLE` is never shown.
                let class: Vec<u16> = "STATIC\0".encode_utf16().collect();
                let h = unsafe {
                    CreateWindowExW(0, class.as_ptr(), std::ptr::null(), WS_POPUP, 0, 0, 0, 0, std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null())
                };
                if h.is_null() {
                    log::warn!("could not create the hidden owner window");
                }
                h as isize
            };
        }
        HIDDEN.with(|h| (*h != 0).then_some(Owner(*h as HWND)))
    }
    #[cfg(not(windows))]
    {
        None
    }
}

/// Whether a window, by its native handle, is the system's foreground window (`GetForegroundWindow`): `None` where
/// that isn't known (elsewhere than on Windows). GPUI's active window on Windows is the thread's (`GetActiveWindow`),
/// which a window of a program in the background can still be.
pub fn is_foreground(native_handle: isize) -> Option<bool> {
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::WindowsAndMessaging::GetForegroundWindow;
        Some(native_handle != 0 && unsafe { GetForegroundWindow() } as isize == native_handle)
    }
    #[cfg(not(windows))]
    {
        let _ = native_handle;
        None
    }
}

/// Lets a window take the user's input or not (`EnableWindow`), by its native handle, as Avalonia disables a window
/// while a dialog it owns is open (`ShowDialog(owner)`). A disabled window gets no clicks, hover or drops; a click on
/// it brings its dialog to the front instead. Returns whether it was handled (Windows only; elsewhere the window
/// ignores input itself).
pub fn set_window_enabled(native_handle: isize, enabled: bool) -> bool {
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::EnableWindow;
        if native_handle == 0 {
            return false;
        }
        unsafe { EnableWindow(native_handle as HWND, enabled.into()) };
        true
    }
    #[cfg(not(windows))]
    {
        let _ = (native_handle, enabled);
        false
    }
}

/// Takes a window off the taskbar (`ShowInTaskbar="False"`), by its native handle. GPUI gives every window
/// `WS_EX_APPWINDOW`, which puts even an owned window there; a window without an owner also needs one
/// ([`hidden_owner`]). The taskbar only reads the style when a window is shown, so a visible window's button is
/// removed through the taskbar (`ITaskbarList::DeleteTab`) rather than by hiding and showing it again: this runs inside
/// GPUI's `open_window`, where GPUI fails to draw a window shown again and to take in its activation (#1039). Only if
/// that fails is it hidden and shown. Returns whether it was handled (Windows only; elsewhere a dialog's place there is
/// up to the desktop).
pub fn hide_from_taskbar(native_handle: isize) -> bool {
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            GetWindowLongPtrW, IsWindowVisible, SetWindowLongPtrW, ShowWindow, GWL_EXSTYLE, SW_HIDE, SW_SHOW, WS_EX_APPWINDOW,
        };
        if native_handle == 0 {
            return false;
        }
        let h = native_handle as HWND;
        unsafe {
            let ex = GetWindowLongPtrW(h, GWL_EXSTYLE) as u32;
            if ex & WS_EX_APPWINDOW != 0 {
                let visible = IsWindowVisible(h) != 0;
                SetWindowLongPtrW(h, GWL_EXSTYLE, (ex & !WS_EX_APPWINDOW) as isize);
                if visible && !delete_taskbar_tab(native_handle) {
                    ShowWindow(h, SW_HIDE);
                    ShowWindow(h, SW_SHOW);
                }
            }
        }
        true
    }
    #[cfg(not(windows))]
    {
        let _ = native_handle;
        false
    }
}

/// Removes a window's taskbar button (`ITaskbarList::DeleteTab`); whether it worked.
#[cfg(windows)]
fn delete_taskbar_tab(native_handle: isize) -> bool {
    use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
    use windows::Win32::UI::Shell::{ITaskbarList, TaskbarList};
    // GPUI has initialized COM (`OleInitialize`) on its UI thread, where this runs.
    unsafe {
        let Ok(list) = CoCreateInstance::<_, ITaskbarList>(&TaskbarList, None, CLSCTX_INPROC_SERVER) else { return false };
        list.HrInit().is_ok() && list.DeleteTab(windows::Win32::Foundation::HWND(native_handle as _)).is_ok()
    }
}

/// A window's position and size in desktop pixels (x, y, width, height).
pub fn window_rect(window: &Window) -> Option<(i32, i32, i32, i32)> {
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::WindowsAndMessaging::GetWindowRect;
        let h = hwnd(window)?;
        let mut r = windows_sys::Win32::Foundation::RECT { left: 0, top: 0, right: 0, bottom: 0 };
        (unsafe { GetWindowRect(h, &mut r) } != 0).then(|| (r.left, r.top, r.right - r.left, r.bottom - r.top))
    }
    #[cfg(not(windows))]
    {
        let _ = window;
        None
    }
}

/// Moves and sizes a window in desktop pixels (x, y, width, height), keeping its place in the z-order. On Windows it
/// happens right after the current event: moving the window inside it makes Windows report the new size while GPUI is
/// still busy with the event, so GPUI would drop that report and keep drawing the old size.
pub fn set_window_rect(window: &mut Window, rect: (i32, i32, i32, i32), cx: &mut App) {
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::WindowsAndMessaging::{SetWindowPos, SWP_NOACTIVATE, SWP_NOZORDER};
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
    #[cfg(not(windows))]
    {
        // Without desktop coordinates, only the size follows, in the window's own scale.
        let _ = cx;
        let scale = window.scale_factor();
        window.resize(gpui::size(gpui::px(rect.2 as f32 / scale), gpui::px(rect.3 as f32 / scale)));
    }
}
