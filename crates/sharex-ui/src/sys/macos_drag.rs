//! Dragging files out of a window on macOS (#422): AppKit's own drag session on the window's view, with the files as
//! file URLs. GPUI's drag is not used: it starts after 2px and takes the click before the files are known.
//!
//! The drag source is ShareX's own object, so the drop target is offered the copy effect only (copy or move for the
//! toast) and a file manager cannot move a file out of ShareX's folder. Each file shows its Finder icon, as a drag
//! without an image would show nothing.

use crate::file_drag::Effects;
use gpui::{App, Window, WindowId};
use objc2::rc::Retained;
use objc2::runtime::{NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{define_class, msg_send, AllocAnyThread, DefinedClass, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSApplication, NSDragOperation, NSDraggingContext, NSDraggingItem, NSDraggingSession, NSDraggingSource,
    NSEventType, NSView, NSWorkspace,
};
use objc2_foundation::{NSArray, NSPoint, NSRect, NSSize, NSString, NSURL};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::cell::{Cell, RefCell};
use std::path::PathBuf;

thread_local! {
    /// The window a drag is coming from, until it is over.
    static SOURCE: Cell<Option<WindowId>> = const { Cell::new(None) };
    /// The drag source object, kept while its session lasts.
    static ACTIVE: RefCell<Option<Retained<DragSource>>> = const { RefCell::new(None) };
}

pub fn file_drag_source() -> Option<WindowId> {
    SOURCE.get()
}

fn operations(effects: Effects) -> NSDragOperation {
    match effects {
        Effects::Copy => NSDragOperation::Copy,
        Effects::CopyOrMove => NSDragOperation::Copy | NSDragOperation::Move,
    }
}

struct Ivars {
    operations: NSDragOperation,
    done: Cell<Option<futures_channel::oneshot::Sender<bool>>>,
}

define_class!(
    // SAFETY: `NSObject` has no subclassing requirements, and the class has no `Drop`.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "ShareXFileDragSource"]
    #[ivars = Ivars]
    struct DragSource;

    unsafe impl NSObjectProtocol for DragSource {}

    unsafe impl NSDraggingSource for DragSource {
        #[unsafe(method(draggingSession:sourceOperationMaskForDraggingContext:))]
        fn operation_mask(&self, _session: &NSDraggingSession, _context: NSDraggingContext) -> NSDragOperation {
            self.ivars().operations
        }

        #[unsafe(method(draggingSession:endedAtPoint:operation:))]
        fn ended(&self, _session: &NSDraggingSession, _point: NSPoint, operation: NSDragOperation) {
            if let Some(done) = self.ivars().done.take() {
                let _ = done.send(operation != NSDragOperation::None);
            }
        }
    }
);

/// Starts dragging `files` out of `window`. Must run while AppKit delivers the pointer move that passed the threshold.
/// One drag runs at a time: returns false when one is still running or there is no such event, and then `on_end` is not
/// called.
pub fn start_file_drag(window: &Window, cx: &mut App, files: Vec<PathBuf>, effects: Effects, on_end: Box<dyn FnOnce(&mut App)>) -> bool {
    if SOURCE.get().is_some() {
        return false;
    }
    let Some(mtm) = MainThreadMarker::new() else { return false };
    let Ok(handle) = HasWindowHandle::window_handle(window) else { return false };
    let RawWindowHandle::AppKit(handle) = handle.as_raw() else { return false };
    // SAFETY: the handle is the window's live `NSView`, and this is the main thread.
    let view: &NSView = unsafe { handle.ns_view.cast::<NSView>().as_ref() };
    let Some(event) = NSApplication::sharedApplication(mtm).currentEvent() else { return false };
    if !matches!(event.r#type(), NSEventType::LeftMouseDown | NSEventType::LeftMouseDragged) {
        log::debug!("cannot drag {} file(s) out: no mouse event to start from", files.len());
        return false;
    }

    // The icons are centred on the pointer. AppKit keeps their distance from the event's location.
    let at = view.convertPoint_fromView(event.locationInWindow(), None);
    let frame = NSRect::new(NSPoint::new(at.x - 16.0, at.y - 16.0), NSSize::new(32.0, 32.0));
    let workspace = NSWorkspace::sharedWorkspace();
    let items: Vec<Retained<NSDraggingItem>> = files
        .iter()
        .filter_map(|path| {
            let url = NSURL::from_file_path(path)?;
            let item = NSDraggingItem::initWithPasteboardWriter(NSDraggingItem::alloc(), ProtocolObject::from_ref(&*url));
            let icon = workspace.iconForFile(&NSString::from_str(&path.to_string_lossy()));
            // SAFETY: an `NSImage` is a valid dragging image.
            unsafe { item.setDraggingFrame_contents(frame, Some(&icon)) };
            Some(item)
        })
        .collect();
    if items.is_empty() {
        return false;
    }

    let (done, ended) = futures_channel::oneshot::channel::<bool>();
    let source = DragSource::alloc(mtm).set_ivars(Ivars { operations: operations(effects), done: Cell::new(Some(done)) });
    // SAFETY: `NSObject`'s `init` on the freshly allocated object.
    let source: Retained<DragSource> = unsafe { msg_send![super(source), init] };
    SOURCE.set(Some(window.window_handle().window_id()));
    ACTIVE.set(Some(source.clone()));
    view.beginDraggingSessionWithItems_event_source(&NSArray::from_retained_slice(&items), &event, ProtocolObject::from_ref(&*source));
    cx.spawn(async move |cx| {
        let taken = ended.await.unwrap_or(false);
        log::debug!("file drag over: {}", if taken { "dropped" } else { "not taken" });
        ACTIVE.set(None);
        SOURCE.set(None);
        cx.update(on_end);
    })
    .detach();
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_drag_offers_copy_only_unless_the_toast_allows_move() {
        assert_eq!(operations(Effects::Copy), NSDragOperation::Copy);
        assert_eq!(operations(Effects::CopyOrMove), NSDragOperation::Copy | NSDragOperation::Move);
    }
}
