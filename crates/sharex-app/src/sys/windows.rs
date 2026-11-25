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
