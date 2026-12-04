//! Taking text dropped on a window on X11 and Wayland. GPUI's Linux platform answers XDND and the Wayland data device
//! itself and reports files only; ShareX's copy of it (`gpui-pre-linux`, #436) hands a drag with no local files to a
//! handler instead when it is over a window with a target and offers one of the types asked for here. Files still
//! come as GPUI's own file drops (`on_drop::<ExternalPaths>`), so a window keeps those as well. A drag with text that
//! is not empty is taken; the text is read once, when the drag comes over the window, and dropped as it was read (a
//! drop that comes before the text waits for it).
//!
//! Text is asked for as UTF-8 first (`text/plain;charset=utf-8`, then `UTF8_STRING`), then as `text/plain`, read as
//! UTF-8 too. Bitmaps aren't read here yet.
//!
//! The platform calls the handler inside its event dispatch, where the app may be in use, so the handler only queues an
//! event; a task hands the events to the window's handler, as on Windows.

use super::drop_queue::Queue;
use crate::drop_target::{DropData, DropEvent};
use gpui::{App, Window, WindowId};
use gpui_linux::external_drop::{self, DropWindow, ExternalDropEvent};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

/// The text types asked for, in the order they are preferred.
const TEXT_TYPES: [&str; 3] = ["text/plain;charset=utf-8", "UTF8_STRING", "text/plain"];

struct Target {
    window: WindowId,
    queue: Rc<Queue>,
    /// The text of the drag over the window, when the window takes it.
    text: RefCell<Option<String>>,
}

thread_local! {
    static TARGETS: RefCell<HashMap<DropWindow, Rc<Target>>> = RefCell::new(HashMap::new());
    static INSTALLED: Cell<bool> = const { Cell::new(false) };
}

/// The text of a drag's data: UTF-8 up to the first NUL, as `text_from_utf16` reads `CF_UNICODETEXT`.
pub(crate) fn text_from_utf8(data: &[u8]) -> String {
    let end = data.iter().position(|&b| b == 0).unwrap_or(data.len());
    String::from_utf8_lossy(&data[..end]).into_owned()
}

fn on_drag(window: DropWindow, event: ExternalDropEvent) {
    let Some(target) = TARGETS.with_borrow(|t| t.get(&window).cloned()) else { return };
    match event {
        ExternalDropEvent::Entered { data, .. } => {
            let data = DropData { text: Some(text_from_utf8(&data)), ..Default::default() };
            match data.kind() {
                Some(kind) => {
                    *target.text.borrow_mut() = data.text;
                    target.queue.push(DropEvent::Enter(kind));
                }
                None => *target.text.borrow_mut() = None,
            }
        }
        ExternalDropEvent::Moved { .. } => {}
        ExternalDropEvent::Exited => {
            if target.text.take().is_some() {
                target.queue.push(DropEvent::Leave);
            }
        }
        ExternalDropEvent::Dropped { .. } => {
            if let Some(text) = target.text.take() {
                target.queue.push(DropEvent::Drop(DropData { text: Some(text), ..Default::default() }));
            }
        }
    }
}

/// The platform's handle of `window`, which the drop hook and the file drag (`linux_drag`) name it by.
pub(super) fn drop_window(window: &Window) -> Option<DropWindow> {
    match HasWindowHandle::window_handle(window).ok()?.as_raw() {
        RawWindowHandle::Xcb(h) => Some(DropWindow::X11(h.window.get())),
        RawWindowHandle::Xlib(h) => Some(DropWindow::X11(h.window as u32)),
        RawWindowHandle::Wayland(h) => Some(DropWindow::Wayland(h.surface.as_ptr() as usize)),
        _ => None,
    }
}

pub fn register_drop_target(window: &Window, cx: &mut App, on_event: Box<dyn Fn(DropEvent, &mut App)>) -> bool {
    let Some(key) = drop_window(window) else { return false };
    if !INSTALLED.replace(true) {
        // Only the windows with a target take text: a drag over another window (a settings window) is refused.
        let has_target = |w| TARGETS.with_borrow(|t| t.contains_key(&w));
        external_drop::set_handler(TEXT_TYPES.iter().map(|t| t.to_string()).collect(), has_target, on_drag);
        // A closed window's target goes, which ends its task. Its X window id may be given to a new window later.
        cx.on_window_closed(|_, id| {
            TARGETS.with_borrow_mut(|targets| {
                targets.retain(|_, t| {
                    let open = t.window != id;
                    if !open {
                        t.queue.close();
                    }
                    open
                })
            })
        })
        .detach();
    }
    let queue = Rc::new(Queue::default());
    let target = Rc::new(Target { window: window.window_handle().window_id(), queue: queue.clone(), text: RefCell::new(None) });
    if let Some(old) = TARGETS.with_borrow_mut(|t| t.insert(key, target)) {
        old.queue.close();
    }
    cx.spawn(async move |cx| {
        while let Some(event) = queue.next().await {
            cx.update(|cx| on_event(event, cx));
        }
    })
    .detach();
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dragged_text_is_utf8_up_to_the_first_nul() {
        assert_eq!(text_from_utf8("héllo ✓".as_bytes()), "héllo ✓");
        assert_eq!(text_from_utf8(b"abc\0def"), "abc");
        assert_eq!(text_from_utf8(b""), "");
        assert_eq!(text_from_utf8(b"a\xffb"), "a\u{fffd}b");
    }
}
