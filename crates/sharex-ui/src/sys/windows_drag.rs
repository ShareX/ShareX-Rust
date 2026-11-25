//! Dragging files out of a window on Windows: the system's drag loop with the files, copy only, as Avalonia's
//! `DoDragDrop` runs it for `DataTransferItem.CreateFile`.
//!
//! The data object is the shell's for the files (`SHCreateDataObject`), as Explorer offers when files are dragged
//! from it: `CF_HDROP` and the shell's item list, so every app that takes dropped files gets them. `SHDoDragDrop`
//! supplies the drop source, the default cursors and the drag image the drop target asks for.

use gpui::{App, Window, WindowId};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::cell::Cell;
use std::os::windows::ffi::OsStrExt;
use std::path::PathBuf;
use windows::core::PCWSTR;
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::IDataObject;
use windows::Win32::System::Ole::{IDropSource, DROPEFFECT_COPY};
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::{ILCreateFromPathW, ILFree, SHCreateDataObject, SHDoDragDrop};

thread_local! {
    /// The window a drag is coming from, until its drag loop returns.
    static SOURCE: Cell<Option<WindowId>> = const { Cell::new(None) };
}

/// The system's drag rectangle in pixels (`SM_CXDRAG`, `SM_CYDRAG`), as Avalonia's `GetTapSize` reads it for a mouse.
pub fn drag_rectangle() -> (f32, f32) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXDRAG, SM_CYDRAG};
    let (w, h) = unsafe { (GetSystemMetrics(SM_CXDRAG), GetSystemMetrics(SM_CYDRAG)) };
    (if w > 0 { w as f32 } else { 4.0 }, if h > 0 { h as f32 } else { 4.0 })
}

pub fn file_drag_source() -> Option<WindowId> {
    SOURCE.get()
}

/// Starts the drag loop for `files`. It runs from a task, not inside the pointer event that started it: the loop
/// pumps messages until the drop, and GPUI must be free to handle them, as the drop may land on one of ShareX's own
/// windows. One drag runs at a time.
pub fn start_file_drag(window: &Window, cx: &mut App, files: Vec<PathBuf>) {
    let Ok(handle) = HasWindowHandle::window_handle(window) else { return };
    let RawWindowHandle::Win32(handle) = handle.as_raw() else { return };
    let hwnd = HWND(handle.hwnd.get() as *mut core::ffi::c_void);
    if SOURCE.get().is_some() {
        return;
    }
    SOURCE.set(Some(window.window_handle().window_id()));
    cx.spawn(async move |_| {
        if let Err(e) = drag_files(hwnd, &files) {
            log::warn!("cannot drag {} file(s) out: {e}", files.len());
        }
        SOURCE.set(None);
    })
    .detach();
}

/// Item ID lists that are freed when dropped.
struct ItemIdLists(Vec<*mut ITEMIDLIST>);

impl Drop for ItemIdLists {
    fn drop(&mut self) {
        for &pidl in &self.0 {
            unsafe { ILFree(Some(pidl)) };
        }
    }
}

fn drag_files(hwnd: HWND, files: &[PathBuf]) -> windows::core::Result<()> {
    let pidls = ItemIdLists(
        files
            .iter()
            .map(|file| {
                let wide: Vec<u16> = file.as_os_str().encode_wide().chain(Some(0)).collect();
                unsafe { ILCreateFromPathW(PCWSTR(wide.as_ptr())) }
            })
            .filter(|pidl| !pidl.is_null())
            .collect(),
    );
    if pidls.0.is_empty() {
        return Ok(());
    }
    // Absolute item ID lists, so relative to the desktop: the files may be in different folders.
    let items: Vec<*const ITEMIDLIST> = pidls.0.iter().map(|&pidl| pidl as *const _).collect();
    let data: IDataObject = unsafe { SHCreateDataObject(None, Some(&items), None::<&IDataObject>)? };
    unsafe { SHDoDragDrop(Some(hwnd), &data, None::<&IDropSource>, DROPEFFECT_COPY)? };
    Ok(())
}
