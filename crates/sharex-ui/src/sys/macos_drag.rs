//! Dragging files out of a window on macOS (#422): AppKit's own drag session on the window's view, with the files as
//! file URLs. GPUI's drag is not used: it starts after 2px and takes the click before the files are known.
//!
//! The drag source is ShareX's own object, so the drop target is offered the copy effect only (copy or move for the
//! toast) and a file manager cannot move a file out of ShareX's folder. Each file shows its Finder icon, as a drag
//! without an image would show nothing.
//!
//! A drag is over when AppKit says so. Should that never come, the next left press in ShareX ends it: AppKit keeps the
//! pointer's events while its session lasts, so a press means there is none, and the window a drag came from must not
//! go on ignoring dropped files.

use crate::file_drag::Effects;
use gpui::{App, Window, WindowId};
use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::{NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{define_class, msg_send, AllocAnyThread, DefinedClass, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSApplication, NSDragOperation, NSDraggingContext, NSDraggingItem, NSDraggingSession, NSDraggingSource,
    NSEvent, NSEventMask, NSEventType, NSView, NSWorkspace,
};
use objc2_foundation::{NSArray, NSPoint, NSRect, NSSize, NSString, NSURL};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::ptr::NonNull;

thread_local! {
    /// The drag that is running, by number, and the window it is coming from.
    static SOURCE: Cell<Option<(u64, WindowId)>> = const { Cell::new(None) };
    /// Its drag source object, kept while the drag lasts.
    static ACTIVE: RefCell<Option<Retained<DragSource>>> = const { RefCell::new(None) };
    static NEXT: Cell<u64> = const { Cell::new(0) };
}

pub fn file_drag_source() -> Option<WindowId> {
    SOURCE.get().map(|(_, window)| window)
}

/// Empties `slot` when it still holds drag `number`: an old drag's late end leaves a newer one alone.
fn release<T: Copy>(slot: &Cell<Option<(u64, T)>>, number: u64) -> bool {
    let current = slot.get().is_some_and(|(n, _)| n == number);
    if current {
        slot.set(None);
    }
    current
}

fn operations(effects: Effects) -> NSDragOperation {
    match effects {
        Effects::Copy => NSDragOperation::Copy,
        Effects::CopyOrMove => NSDragOperation::Copy | NSDragOperation::Move,
    }
}

struct Ivars {
    number: u64,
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
            self.finish(operation != NSDragOperation::None);
        }
    }
);

impl DragSource {
    /// Ends this drag, once.
    fn finish(&self, taken: bool) {
        if release_source(self.ivars().number)
            && let Some(done) = self.ivars().done.take()
        {
            let _ = done.send(taken);
        }
    }
}

fn release_source(number: u64) -> bool {
    SOURCE.with(|slot| release(slot, number))
}

/// The dragging item of one file, with its Finder icon centred on `at`, the pointer.
fn dragging_item(path: &Path, at: NSPoint) -> Option<Retained<NSDraggingItem>> {
    let url = NSURL::from_file_path(path)?;
    let item = NSDraggingItem::initWithPasteboardWriter(NSDraggingItem::alloc(), ProtocolObject::from_ref(&*url));
    let frame = NSRect::new(NSPoint::new(at.x - 16.0, at.y - 16.0), NSSize::new(32.0, 32.0));
    let icon = NSWorkspace::sharedWorkspace().iconForFile(&NSString::from_str(&path.to_string_lossy()));
    // SAFETY: an `NSImage` is a valid dragging image.
    unsafe { item.setDraggingFrame_contents(frame, Some(&icon)) };
    Some(item)
}

/// Starts dragging `files` out of `window`. Must run while AppKit delivers the pointer move that passed the threshold.
/// Returns false, without calling `on_end`, when there is no such event or no file to drag.
pub fn start_file_drag(window: &Window, cx: &mut App, files: Vec<PathBuf>, effects: Effects, on_end: Box<dyn FnOnce(&mut App)>) -> bool {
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

    // AppKit keeps the icons' distance from the event's location.
    let at = view.convertPoint_fromView(event.locationInWindow(), None);
    let items: Vec<Retained<NSDraggingItem>> = files.iter().filter_map(|path| dragging_item(path, at)).collect();
    if items.is_empty() {
        return false;
    }

    let (done, ended) = futures_channel::oneshot::channel::<bool>();
    let number = NEXT.get() + 1;
    NEXT.set(number);
    // A drag still marked as running never ended: this press could not have reached ShareX during its session.
    if let Some(stale) = ACTIVE.take() {
        stale.finish(false);
    }
    let source = DragSource::alloc(mtm).set_ivars(Ivars { number, operations: operations(effects), done: Cell::new(Some(done)) });
    // SAFETY: `NSObject`'s `init` on the freshly allocated object.
    let source: Retained<DragSource> = unsafe { msg_send![super(source), init] };
    SOURCE.set(Some((number, window.window_handle().window_id())));
    ACTIVE.set(Some(source.clone()));
    view.beginDraggingSessionWithItems_event_source(&NSArray::from_retained_slice(&items), &event, ProtocolObject::from_ref(&*source));
    // The next left press in any ShareX window ends a drag AppKit never reported over. It runs before the window sees
    // the press.
    let on_press = RcBlock::new({
        let source = source.clone();
        move |event: NonNull<NSEvent>| -> *mut NSEvent {
            source.finish(false);
            event.as_ptr()
        }
    });
    // SAFETY: the block runs on this, the main thread, and returns the event it was given.
    let monitor = unsafe { NSEvent::addLocalMonitorForEventsMatchingMask_handler(NSEventMask::LeftMouseDown, &on_press) };
    cx.spawn(async move |cx| {
        let taken = ended.await.unwrap_or(false);
        log::debug!("file drag over: {}", if taken { "dropped" } else { "not taken" });
        if let Some(monitor) = monitor {
            // SAFETY: the monitor added above, removed once.
            unsafe { NSEvent::removeMonitor(&monitor) };
        }
        if ACTIVE.with_borrow(|active| active.as_ref().is_some_and(|a| a.ivars().number == number)) {
            ACTIVE.set(None);
        }
        cx.update(on_end);
    })
    .detach();
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_dragged_file_has_its_icon_centred_on_the_pointer() {
        let item = dragging_item(Path::new("/etc/hosts"), NSPoint::new(100.0, 50.0)).expect("an item");
        assert_eq!(item.draggingFrame(), NSRect::new(NSPoint::new(84.0, 34.0), NSSize::new(32.0, 32.0)));
        assert!(item.imageComponents().is_some_and(|c| !c.is_empty()), "no image");
    }

    #[test]
    fn only_the_running_drag_clears_its_window() {
        let slot = Cell::new(Some((2, "window")));
        assert!(!release(&slot, 1), "an older drag's late end");
        assert_eq!(slot.get(), Some((2, "window")));
        assert!(release(&slot, 2));
        assert_eq!(slot.get(), None);
        assert!(!release(&slot, 2));
    }

    #[test]
    fn a_drag_offers_copy_only_unless_the_toast_allows_move() {
        assert_eq!(operations(Effects::Copy), NSDragOperation::Copy);
        assert_eq!(operations(Effects::CopyOrMove), NSDragOperation::Copy | NSDragOperation::Move);
    }
}
