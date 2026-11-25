//! Taking files and text dropped on a window on Windows, as Avalonia's `OleDropTarget` does for a window with
//! `DragDrop.AllowDrop`: ShareX's own OLE drop target replaces the one GPUI registers (which reads `CF_HDROP` only).
//! A drag with files (`CF_HDROP`) or text (`CF_UNICODETEXT`) that is not empty gets the copy effect, any other gets
//! none. There is no drag image over the window, as Avalonia uses no `IDropTargetHelper`.
//!
//! OLE calls the target on the UI thread while it pumps messages, where the app may be in use, so the target only
//! reads the drag and queues an event; a task hands the events to the window's handler. GPUI revokes the target when
//! the window is destroyed, which releases it and ends that task.

use crate::drop_target::{text_from_utf16, DropData, DropEvent};
use gpui::{App, Window};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;
use std::path::PathBuf;
use std::rc::Rc;
use std::task::{Poll, Waker};
use windows::core::{implement, Ref};
use windows::Win32::Foundation::{HWND, POINTL, S_OK};
use windows::Win32::System::Com::{IDataObject, DVASPECT_CONTENT, FORMATETC, TYMED_HGLOBAL};
use windows::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};
use windows::Win32::System::Ole::{
    IDropTarget, IDropTarget_Impl, RegisterDragDrop, ReleaseStgMedium, RevokeDragDrop, CF_HDROP, CF_UNICODETEXT, DROPEFFECT,
    DROPEFFECT_COPY, DROPEFFECT_NONE,
};
use windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS;
use windows::Win32::UI::Shell::{DragQueryFileW, HDROP};

/// The events a drop target has seen and its window has not handled yet. Only the UI thread uses it.
#[derive(Default)]
struct Queue {
    events: RefCell<VecDeque<DropEvent>>,
    waker: Cell<Option<Waker>>,
    closed: Cell<bool>,
}

impl Queue {
    fn push(&self, event: DropEvent) {
        self.events.borrow_mut().push_back(event);
        if let Some(w) = self.waker.take() {
            w.wake();
        }
    }

    fn close(&self) {
        self.closed.set(true);
        if let Some(w) = self.waker.take() {
            w.wake();
        }
    }

    /// The next event, or `None` once the target is gone and every event was handled.
    async fn next(&self) -> Option<DropEvent> {
        std::future::poll_fn(|cx| {
            if let Some(e) = self.events.borrow_mut().pop_front() {
                return Poll::Ready(Some(e));
            }
            if self.closed.get() {
                return Poll::Ready(None);
            }
            self.waker.set(Some(cx.waker().clone()));
            Poll::Pending
        })
        .await
    }
}

#[implement(IDropTarget)]
struct DropTarget {
    queue: Rc<Queue>,
    /// The drag over the window has files or text (`UpdateDragState`).
    supported: Cell<bool>,
}

impl Drop for DropTarget {
    fn drop(&mut self) {
        self.queue.close();
    }
}

impl DropTarget {
    /// The copy effect for a drag the window takes, if the source allows it.
    fn effect(&self, allowed: DROPEFFECT) -> DROPEFFECT {
        if self.supported.get() && allowed.0 & DROPEFFECT_COPY.0 != 0 { DROPEFFECT_COPY } else { DROPEFFECT_NONE }
    }
}

fn hglobal_format(format: u16) -> FORMATETC {
    FORMATETC { cfFormat: format, ptd: std::ptr::null_mut(), dwAspect: DVASPECT_CONTENT.0, lindex: -1, tymed: TYMED_HGLOBAL.0 as u32 }
}

/// The files of the drag (`CF_HDROP`).
fn read_files(data: &IDataObject) -> Vec<PathBuf> {
    let format = hglobal_format(CF_HDROP.0);
    let mut files = Vec::new();
    unsafe {
        if data.QueryGetData(&format) != S_OK {
            return files;
        }
        let Ok(mut medium) = data.GetData(&format) else { return files };
        if !medium.u.hGlobal.is_invalid() {
            let drop = HDROP(medium.u.hGlobal.0);
            let count = DragQueryFileW(drop, u32::MAX, None);
            for i in 0..count {
                let len = DragQueryFileW(drop, i, None) as usize;
                let mut buffer = vec![0u16; len + 1];
                let copied = DragQueryFileW(drop, i, Some(&mut buffer)) as usize;
                if copied > 0 {
                    files.push(PathBuf::from(OsString::from_wide(&buffer[..copied])));
                }
            }
        }
        ReleaseStgMedium(&mut medium);
    }
    files
}

/// The text of the drag (`CF_UNICODETEXT`).
fn read_text(data: &IDataObject) -> Option<String> {
    let format = hglobal_format(CF_UNICODETEXT.0);
    unsafe {
        if data.QueryGetData(&format) != S_OK {
            return None;
        }
        let mut medium = data.GetData(&format).ok()?;
        let global = medium.u.hGlobal;
        let mut text = None;
        if !global.is_invalid() {
            let units = GlobalSize(global) / 2;
            let pointer = GlobalLock(global) as *const u16;
            if !pointer.is_null() {
                // Only the units up to the NUL are text; the allocation may be padded with uninitialized memory.
                let len = (0..units).find(|&i| *pointer.add(i) == 0).unwrap_or(units);
                text = Some(text_from_utf16(std::slice::from_raw_parts(pointer, len)));
                let _ = GlobalUnlock(global);
            }
        }
        ReleaseStgMedium(&mut medium);
        text
    }
}

fn read(data: &IDataObject) -> DropData {
    DropData { files: read_files(data), text: read_text(data) }
}

#[allow(non_snake_case)]
impl IDropTarget_Impl for DropTarget_Impl {
    fn DragEnter(&self, data: Ref<IDataObject>, _keys: MODIFIERKEYS_FLAGS, _point: &POINTL, effect: *mut DROPEFFECT) -> windows::core::Result<()> {
        let supported = data.ok().is_ok_and(|d| read(d).is_supported());
        self.supported.set(supported);
        if supported {
            self.queue.push(DropEvent::Enter);
        }
        unsafe { *effect = self.effect(*effect) };
        Ok(())
    }

    fn DragOver(&self, _keys: MODIFIERKEYS_FLAGS, _point: &POINTL, effect: *mut DROPEFFECT) -> windows::core::Result<()> {
        unsafe { *effect = self.effect(*effect) };
        Ok(())
    }

    fn DragLeave(&self) -> windows::core::Result<()> {
        self.supported.set(false);
        self.queue.push(DropEvent::Leave);
        Ok(())
    }

    fn Drop(&self, data: Ref<IDataObject>, _keys: MODIFIERKEYS_FLAGS, _point: &POINTL, effect: *mut DROPEFFECT) -> windows::core::Result<()> {
        let accepted = self.effect(unsafe { *effect });
        self.supported.set(false);
        let dropped = if accepted == DROPEFFECT_COPY { data.ok().ok().map(read).filter(DropData::is_supported) } else { None };
        unsafe { *effect = if dropped.is_some() { DROPEFFECT_COPY } else { DROPEFFECT_NONE } };
        self.queue.push(match dropped {
            Some(d) => DropEvent::Drop(d),
            None => DropEvent::Leave,
        });
        Ok(())
    }
}

pub fn register_drop_target(window: &Window, cx: &mut App, on_event: Box<dyn Fn(DropEvent, &mut App)>) -> bool {
    let Ok(handle) = HasWindowHandle::window_handle(window) else { return false };
    let RawWindowHandle::Win32(h) = handle.as_raw() else { return false };
    let hwnd = HWND(h.hwnd.get() as *mut std::ffi::c_void);
    let queue = Rc::new(Queue::default());
    let target: IDropTarget = DropTarget { queue: queue.clone(), supported: Cell::new(false) }.into();
    unsafe {
        // GPUI's target goes; OLE keeps a window's target until it is revoked, which GPUI does when it destroys it.
        let _ = RevokeDragDrop(hwnd);
        if let Err(e) = RegisterDragDrop(hwnd, &target) {
            log::warn!("cannot take text drops on this window: {e}");
            return false;
        }
    }
    drop(target);
    cx.spawn(async move |cx| {
        while let Some(event) = queue.next().await {
            cx.update(|cx| on_event(event, cx));
        }
    })
    .detach();
    true
}
