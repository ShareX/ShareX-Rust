//! The taskbar button's progress through `ITaskbarList3` (`TaskbarManager`).

use super::TaskbarProgress;
use std::cell::RefCell;
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED};
use windows::Win32::UI::Shell::{ITaskbarList3, TaskbarList, TBPF_NOPROGRESS};

thread_local! {
    /// The taskbar list, created on first use on the UI thread and kept (`TaskbarManager.TaskbarList`).
    static TASKBAR: RefCell<Option<ITaskbarList3>> = const { RefCell::new(None) };
}

fn create() -> windows::core::Result<ITaskbarList3> {
    unsafe {
        // GPUI has already initialized COM on its UI thread; this only makes sure, and its result does not matter.
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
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

pub fn set_taskbar_progress(native_handle: isize, progress: TaskbarProgress) {
    if native_handle == 0 {
        return;
    }
    let hwnd = HWND(native_handle as *mut _);
    TASKBAR.with_borrow_mut(|cached| {
        // A failed call drops the taskbar list and tries once more with a new one, as `InvokeTaskbar` recreates a
        // stale one.
        for _ in 0..2 {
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
