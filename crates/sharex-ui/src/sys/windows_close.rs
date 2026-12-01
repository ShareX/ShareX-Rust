//! Windows: closing a window without GPUI using its native window after it is gone (#1039).
//!
//! GPUI (gpui-pre-windows 0.3.15) logs errors around a window that closes, in two ways this works around:
//!
//! - **The system closes it** (its caption's close button, Alt+F4, the taskbar's Close, a `WM_CLOSE`): when the
//!   window's `on_window_should_close` allows it, GPUI (`events.rs` `handle_close_msg`) lets `DefWindowProc` destroy the
//!   native window at once and removes its GPUI window later, from a task. Until then it still uses the destroyed
//!   handle: the deactivation the destruction sends reads its placement and the pointer (`window.rs`
//!   `on_active_status_change` → `bounds_changed`: `GetWindowPlacement`, `ScreenToClient`), and dropping the window
//!   hides, unregisters and destroys it again (`WindowsWindow::drop`: `ShowWindowAsync`, `RevokeDragDrop`,
//!   `DestroyWindow`). Three to five "Invalid window handle" lines a window. So the destruction inside a `WM_CLOSE` is
//!   refused (a thread `WH_CBT` hook) and the window goes through GPUI's `remove_window`, as `Escape` closes windows;
//!   GPUI destroys the native window when it drops it.
//! - **GPUI drops a window it removed while the window is still active**: `WindowsWindow::drop` hides it (inside the
//!   app update) and destroys it later (from a task), and whichever of the two deactivates it, GPUI reports that from
//!   another task after the window is gone ("handling active status change: window not found"); the window Windows
//!   activates instead during the hide hears of it inside the update ("dispatching input: RefCell already borrowed").
//!   So an activation change during the drop reaches GPUI right after the update, for windows GPUI still has, and a
//!   window's deactivation while GPUI destroys it stays with Windows (GPUI has nothing left to tell). With the first point, every GPUI window
//!   destroyed on this thread is one GPUI removed already, or one Windows destroys with its owner.
//! - **ShareX hides the active window at once** (`native::hide_now`, #1067): the activation of the window Windows
//!   activates instead reaches GPUI right after the update, the same way.
//!
//! Only GPUI's own windows (class `Zed::Window`) are touched.

use std::cell::{Cell, RefCell};
use std::sync::atomic::{AtomicIsize, Ordering};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetActiveWindow;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, CallWindowProcW, DefWindowProcW, EnumThreadWindows, GetClassNameW, GetWindowLongPtrW, IsWindow,
    SendMessageW, SetWindowLongPtrW, SetWindowsHookExW, GWLP_WNDPROC, HCBT_CREATEWND, HCBT_DESTROYWND, WA_INACTIVE, WH_CBT, WM_ACTIVATE, WM_CLOSE,
    WM_NCDESTROY, WNDPROC,
};

/// GPUI's window class (gpui-pre-windows `WINDOW_CLASS_NAME`).
const GPUI_CLASS: &str = "Zed::Window";

/// GPUI's window procedure, which all its windows share.
static GPUI_PROC: AtomicIsize = AtomicIsize::new(0);

thread_local! {
    static APP: RefCell<Option<gpui::AsyncApp>> = const { RefCell::new(None) };
    /// The windows whose `WM_CLOSE` GPUI is handling, innermost last, and whether it let them be destroyed.
    static CLOSING: RefCell<Vec<(isize, bool)>> = const { RefCell::new(Vec::new()) };
    /// The windows given [`window_proc`] (until their `WM_NCDESTROY`); others may subclass them after it.
    static SUBCLASSED: RefCell<Vec<isize>> = const { RefCell::new(Vec::new()) };
    /// GPUI's windows being destroyed (from `HCBT_DESTROYWND` to their `WM_NCDESTROY`).
    static DESTROYING: RefCell<Vec<isize>> = const { RefCell::new(Vec::new()) };
    /// Windows the system closed that wait for GPUI to remove them (until their `WM_NCDESTROY`).
    static REMOVING: RefCell<Vec<isize>> = const { RefCell::new(Vec::new()) };
    /// Whether GPUI is dropping a window it removed (from its window-closed observers to the end of that app update).
    static DROPPING: Cell<bool> = const { Cell::new(false) };
    /// Whether ShareX is hiding one of GPUI's windows at once, maybe inside an app update ([`activation_after_update_during`]).
    static HIDING: Cell<bool> = const { Cell::new(false) };
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetCurrentThreadId() -> u32;
}

/// Starts closing GPUI's windows this way on this (the UI) thread: the windows open now and every one opened later.
pub fn install(cx: &mut gpui::App) {
    if APP.with_borrow(Option::is_some) {
        return;
    }
    unsafe {
        let thread = GetCurrentThreadId();
        // Kept for the life of the process.
        let hook = SetWindowsHookExW(WH_CBT, Some(cbt), std::ptr::null_mut(), thread);
        if hook.is_null() {
            log::warn!("closing windows through GPUI: {}", std::io::Error::last_os_error());
            return;
        }
        APP.set(Some(cx.to_async()));
        EnumThreadWindows(thread, Some(existing), 0);
    }
    // Called after GPUI took the window out and before it drops it, in the same update; deferred work runs after it.
    cx.on_window_closed(|cx, _| {
        DROPPING.set(true);
        cx.defer(|_| DROPPING.set(false));
    })
    .detach();
}

unsafe extern "system" fn existing(h: HWND, _: LPARAM) -> windows_sys::core::BOOL {
    unsafe { subclass(h) };
    1
}

fn is_gpui_window(h: HWND) -> bool {
    let mut name = [0u16; 32];
    let n = unsafe { GetClassNameW(h, name.as_mut_ptr(), name.len() as i32) };
    n > 0 && String::from_utf16_lossy(&name[..n as usize]) == GPUI_CLASS
}

unsafe fn subclass(h: HWND) {
    if !is_gpui_window(h) {
        return;
    }
    let ours = window_proc as *const () as isize;
    let current = unsafe { GetWindowLongPtrW(h, GWLP_WNDPROC) };
    if current == 0 || current == ours {
        return;
    }
    // Every GPUI window starts with GPUI's procedure; one another hook put in first is left alone.
    let gpui = match GPUI_PROC.compare_exchange(0, current, Ordering::Relaxed, Ordering::Relaxed) {
        Ok(_) => current,
        Err(known) => known,
    };
    if gpui == current {
        unsafe { SetWindowLongPtrW(h, GWLP_WNDPROC, ours) };
        SUBCLASSED.with_borrow_mut(|s| s.push(h as isize));
    }
}

unsafe extern "system" fn cbt(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match code as u32 {
        // Before the window gets its first message, so GPUI still sees all of them.
        HCBT_CREATEWND => unsafe { subclass(wparam as HWND) },
        HCBT_DESTROYWND => {
            let refused = CLOSING.with_borrow_mut(|closing| match closing.last_mut() {
                Some((h, destroyed)) if *h == wparam as isize => {
                    *destroyed = true;
                    true
                }
                _ => false,
            });
            if refused {
                return 1;
            }
            let result = unsafe { CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam) };
            // Only a window going through this procedure, which sees its `WM_NCDESTROY`.
            if result == 0 && SUBCLASSED.with_borrow(|s| s.contains(&(wparam as isize))) {
                DESTROYING.with_borrow_mut(|d| d.push(wparam as isize));
            }
            return result;
        }
        _ => {}
    }
    unsafe { CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam) }
}

unsafe extern "system" fn window_proc(h: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // SAFETY: set from a GPUI window's procedure before this procedure was given to any window.
    let gpui: WNDPROC = unsafe { std::mem::transmute::<isize, WNDPROC>(GPUI_PROC.load(Ordering::Relaxed)) };
    match msg {
        // Closed already: GPUI removes it next, and asking it again would run its `on_window_should_close` twice.
        WM_CLOSE if REMOVING.with_borrow(|r| r.contains(&(h as isize))) => 0,
        WM_CLOSE => {
            CLOSING.with_borrow_mut(|closing| closing.push((h as isize, false)));
            let result = unsafe { CallWindowProcW(gpui, h, msg, wparam, lparam) };
            let allowed = CLOSING.with_borrow_mut(|closing| closing.pop()).is_some_and(|(_, destroyed)| destroyed);
            if allowed {
                REMOVING.with_borrow_mut(|r| r.push(h as isize));
                remove_through_gpui(h as isize);
            }
            result
        }
        WM_ACTIVATE if wparam & 0xFFFF == WA_INACTIVE as usize && DESTROYING.with_borrow(|d| d.contains(&(h as isize))) => unsafe {
            DefWindowProcW(h, msg, wparam, lparam)
        },
        // GPUI hears of it after the update, unless the window is the one it dropped.
        WM_ACTIVATE if DROPPING.get() || HIDING.get() => {
            activation_after_update(h as isize, wparam);
            unsafe { DefWindowProcW(h, msg, wparam, lparam) }
        }
        WM_NCDESTROY => {
            DESTROYING.with_borrow_mut(|d| d.retain(|&w| w != h as isize));
            SUBCLASSED.with_borrow_mut(|s| s.retain(|&w| w != h as isize));
            REMOVING.with_borrow_mut(|r| r.retain(|&w| w != h as isize));
            unsafe { CallWindowProcW(gpui, h, msg, wparam, lparam) }
        }
        _ => unsafe { CallWindowProcW(gpui, h, msg, wparam, lparam) },
    }
}

/// Runs `hide`, a native call that hides one of GPUI's windows at once, possibly inside an app update (#1067). Hiding
/// the active window makes Windows activate the next one right there, and GPUI (`events.rs` `handle_activate_msg`)
/// reports an activated window's modifier keys at once, which fails inside the update ("dispatching input: RefCell
/// already borrowed"). So, as while GPUI drops a window, the activation changes the hide causes reach GPUI right after
/// the update, for windows it still has. Without [`install`] the windows keep GPUI's own procedure and this only runs
/// `hide`.
pub(super) fn activation_after_update_during(hide: impl FnOnce()) {
    let was = HIDING.replace(true);
    hide();
    HIDING.set(was);
}

fn spawn(f: impl AsyncFnOnce(&mut gpui::AsyncApp) + 'static) {
    APP.with_borrow(|app| {
        if let Some(app) = app {
            app.spawn(f).detach();
        }
    });
}

/// Removes the window from GPUI, outside any app update; GPUI destroys it when it drops it.
fn remove_through_gpui(native: isize) {
    spawn(async move |cx| {
        cx.update(|cx| {
            for window in cx.windows() {
                let removed = window.update(cx, |_, window, _| {
                    let found = super::native::native_handle(window) == native;
                    if found {
                        window.remove_window();
                    }
                    found
                });
                if matches!(removed, Ok(true)) {
                    break;
                }
            }
        });
    });
}

/// Tells GPUI of a window's activation or deactivation once the update is done, if it is still one of GPUI's windows
/// and still (or no longer) the active one.
fn activation_after_update(native: isize, wparam: WPARAM) {
    spawn(async move |cx| {
        let live = cx.update(|cx| {
            cx.windows().into_iter().any(|w| w.update(cx, |_, window, _| super::native::native_handle(window) == native).unwrap_or(false))
        });
        let h = native as HWND;
        let activated = wparam & 0xFFFF != WA_INACTIVE as usize;
        unsafe {
            if live && IsWindow(h) != 0 && (GetActiveWindow() == h) == activated {
                SendMessageW(h, WM_ACTIVATE, wparam, 0);
            }
        }
    });
}
