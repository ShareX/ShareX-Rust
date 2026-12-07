//! Windows that only show something over another app's window on macOS (the lime border around a Scrolling capture
//! region, the screen recording border): on Windows they are `WS_EX_TRANSPARENT` popups that never take the keyboard
//! (`ApplyNativeFrameRegion`). GPUI's pop-up is a non-activating panel that can become key, and AppKit makes it key
//! when ShareX's region overlay closes under it, as the panel is then ShareX's front window: the keys Scrolling
//! capture sends (Down arrow, Page down) then went to the border, not to the window being captured, which never
//! scrolled. Such a window now lets the pointer through, and whenever it becomes key it is ordered out and in again,
//! which hands the keyboard back to the active app without taking it again.

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{msg_send, MainThreadMarker};
use objc2_app_kit::{NSView, NSWindow};
use objc2_foundation::NSString;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::cell::RefCell;
use std::ptr::NonNull;

thread_local! {
    /// The observers of each passive window, by window number, removed when it closes.
    static OBSERVERS: RefCell<Vec<(isize, Vec<Retained<AnyObject>>)>> = const { RefCell::new(Vec::new()) };
    /// The one-shot monitor waiting for the button to be let go before a window gives the keyboard back.
    static WAITING: RefCell<Option<Retained<AnyObject>>> = const { RefCell::new(None) };
}

/// `NSEventMaskLeftMouseUp`, `NSEventMaskRightMouseUp` and `NSEventMaskOtherMouseUp`.
const BUTTON_UP_MASK: u64 = (1 << 2) | (1 << 4) | (1 << 26);

/// Keeps `window` from taking the keyboard or the pointer: the pointer goes through it, and it gives up the keyboard
/// whenever it gets it, so the keys go to the active app's window under it.
pub fn keep_keyboard_off(window: &gpui::Window) {
    let Some(mtm) = MainThreadMarker::new() else { return };
    let Some(ns_window) = ns_window(window, mtm) else { return };
    ns_window.setIgnoresMouseEvents(true);
    let number = ns_window.windowNumber();
    if OBSERVERS.with_borrow(|o| o.iter().any(|e| e.0 == number)) {
        return;
    }
    let center: Retained<AnyObject> = unsafe { msg_send![objc2::class!(NSNotificationCenter), defaultCenter] };
    let give_back = RcBlock::new(move |_: NonNull<AnyObject>| {
        let Some(mtm) = MainThreadMarker::new() else { return };
        let app = objc2_app_kit::NSApplication::sharedApplication(mtm);
        if let Some(w) = app.windowWithWindowNumber(number)
            && w.isKeyWindow()
        {
            give_back_keyboard(&w);
        }
    });
    let forget = RcBlock::new({
        let center = center.clone();
        move |_: NonNull<AnyObject>| {
            let observers = OBSERVERS.with_borrow_mut(|o| o.iter().position(|e| e.0 == number).map(|i| o.swap_remove(i).1));
            // This block's own observer is the last token (`tokens` below), so it is removed after the others, as the
            // last thing the block does; removing an observer while its notification is delivered is allowed.
            for token in observers.into_iter().flatten() {
                // SAFETY: a token `addObserverForName:` returned, removed once, as its entry was taken.
                let () = unsafe { msg_send![&*center, removeObserver: &*token] };
            }
        }
    });
    let observe = |name: &str, block: &RcBlock<dyn Fn(NonNull<AnyObject>)>| -> Retained<AnyObject> {
        let name = NSString::from_str(name);
        // SAFETY: the window is live and on the main thread; the block is copied by the center and called on the
        // posting (main) thread, as no queue is given.
        unsafe { msg_send![&*center, addObserverForName: &*name, object: &*ns_window, queue: std::ptr::null::<AnyObject>(), usingBlock: &**block] }
    };
    // `forget`'s own token goes last: it removes the tokens in this order.
    let tokens = vec![observe("NSWindowDidBecomeKeyNotification", &give_back), observe("NSWindowWillCloseNotification", &forget)];
    OBSERVERS.with_borrow_mut(|o| o.push((number, tokens)));
    if ns_window.isKeyWindow() {
        give_back_keyboard(&ns_window);
    }
}

/// Ordered out, the key window hands the keyboard back to the active app; ordered in again without being made key,
/// it shows as it did. While a button is held (a click on the window made it key, as a press on the recorder bar does)
/// it waits until the button is let go: ordered out, the window would lose the press, and a drag by the bar's timer
/// stopped after its first moves (#1632). It is ordered out and in on the run loop's next turn after the release, once
/// the window has had the button-up event.
fn give_back_keyboard(window: &NSWindow) {
    // SAFETY: a class method with no arguments returning an integer.
    let pressed: usize = unsafe { msg_send![objc2::class!(NSEvent), pressedMouseButtons] };
    if pressed == 0 {
        window.orderOut(None);
        window.orderFrontRegardless();
        return;
    }
    if WAITING.with_borrow(|w| w.is_some()) {
        return;
    }
    let number = window.windowNumber();
    let released = RcBlock::new(move |event: NonNull<AnyObject>| -> *mut AnyObject {
        if let Some(monitor) = WAITING.with_borrow_mut(Option::take) {
            // SAFETY: the monitor `addLocalMonitorForEventsMatchingMask:` returned, removed once as it was taken.
            let () = unsafe { msg_send![objc2::class!(NSEvent), removeMonitor: &*monitor] };
        }
        if let Some(mtm) = MainThreadMarker::new()
            && let Some(w) = objc2_app_kit::NSApplication::sharedApplication(mtm).windowWithWindowNumber(number)
            && w.isKeyWindow()
        {
            let nil = std::ptr::null::<AnyObject>();
            // SAFETY: `performSelector:withObject:afterDelay:` retains the window until it runs both, in this order,
            // on the main run loop.
            unsafe {
                let () = msg_send![&*w, performSelector: objc2::sel!(orderOut:), withObject: nil, afterDelay: 0.0f64];
                let () = msg_send![&*w, performSelector: objc2::sel!(orderFrontRegardless), withObject: nil, afterDelay: 0.0f64];
            }
        }
        event.as_ptr()
    });
    // SAFETY: AppKit copies the block and calls it on the main thread; the monitor is kept until the block removes it.
    let monitor: Option<Retained<AnyObject>> =
        unsafe { msg_send![objc2::class!(NSEvent), addLocalMonitorForEventsMatchingMask: BUTTON_UP_MASK, handler: &*released] };
    WAITING.with_borrow_mut(|w| *w = monitor);
}

fn ns_window(window: &gpui::Window, _mtm: MainThreadMarker) -> Option<Retained<NSWindow>> {
    // `Window` has a `window_handle` of its own (GPUI's handle), so the trait's is named.
    let RawWindowHandle::AppKit(handle) = HasWindowHandle::window_handle(window).ok()?.as_raw() else { return None };
    // SAFETY: `_mtm` proves this runs on the AppKit main thread, and `handle.ns_view` comes from GPUI's live `Window`
    // borrow for the duration of this call; it is only borrowed to retain its owning `NSWindow`.
    let view: &NSView = unsafe { handle.ns_view.cast::<NSView>().as_ref() };
    view.window()
}
