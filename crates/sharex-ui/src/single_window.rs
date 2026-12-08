//! Windows that exist once at a time (#1623 §2).
//!
//! GPUI Fast opens a window from a task, on a later turn of the main thread, and a single-instance window keeps its
//! handle only when it is built there. A second request in the same turn (a hotkey pressed twice, a tray entry
//! clicked twice, a second launch forwarded while the first request waits) therefore finds no window and opens
//! another one. The window's opener asks [`begin`] before it builds anything: the first request gets an [`Opening`]
//! to finish the open with, and each request that comes while it is pending joins it and is not opened at all. Once
//! the window is open the joined requests run, in the order they came: by default they bring the window to the front,
//! and a request that has more to do (the main window shows again from the tray, a drop window takes the new task)
//! says so with [`begin_with`]. A request that finds the window already open does what it did before.
//!
//! A pending open ends when the [`Opening`] goes: when the window opened, when it could not open (the next request
//! tries again, and the joined ones are dropped with the error the opener logs), or when the task that waits for it
//! is cancelled.

use gpui::{AnyWindowHandle, App, Global, Render, Task, WindowHandle};
use std::any::Any;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::{Rc, Weak};

/// A window an open task gives back, which a joined request can use.
pub trait OpenedWindow: Clone + 'static {
    /// Brings the window to the front.
    fn activate(&self, cx: &mut App);
}

impl<V: 'static + Render> OpenedWindow for WindowHandle<V> {
    fn activate(&self, cx: &mut App) {
        let _ = self.update(cx, |_, window, _| window.activate_window());
    }
}

impl OpenedWindow for AnyWindowHandle {
    fn activate(&self, cx: &mut App) {
        let _ = self.update(cx, |_, window, _| window.activate_window());
    }
}

type Join<T> = Box<dyn FnOnce(&T, &mut App)>;

/// The requests that joined one pending open.
struct Joined<T>(RefCell<Vec<Join<T>>>);

/// The pending opens, by the name of the window. An entry is pending while its [`Opening`] is alive.
#[derive(Default)]
struct Pending(HashMap<&'static str, Weak<dyn Any>>);

impl Global for Pending {}

/// The open of a single-instance window that this request started: [`Opening::when_open`] finishes it.
#[must_use = "the open is pending until it is finished with `when_open` or `detached`, or dropped"]
pub struct Opening<T: OpenedWindow> {
    joined: Rc<Joined<T>>,
}

/// Starts the open of the window `name`, unless one is pending: `None` then, and the window is brought to the front
/// when it has opened. Call it after the check for an open window and before the window is built; `name` is the
/// window's own (two windows of one view type have two names).
pub fn begin<T: OpenedWindow>(name: &'static str, cx: &mut App) -> Option<Opening<T>> {
    begin_with(name, cx, |window: &T, cx| window.activate(cx))
}

/// [`begin`], with what to do with the window when this request joins a pending open, in place of bringing it to the
/// front.
pub fn begin_with<T: OpenedWindow>(name: &'static str, cx: &mut App, join: impl FnOnce(&T, &mut App) + 'static) -> Option<Opening<T>> {
    begin_joining(name, cx, join, |join, window, cx| join(window, cx)).map(|(opening, _)| opening)
}

/// [`begin_with`] for a request that carries what it asks for (`request`: the task a window is to show, the files it
/// is to open): this request opens the window and gets `request` back with the [`Opening`], or it joins the pending
/// open, and `join` runs with `request` once the window is open.
pub fn begin_joining<T: OpenedWindow, R: 'static>(
    name: &'static str,
    cx: &mut App,
    request: R,
    join: impl FnOnce(R, &T, &mut App) + 'static,
) -> Option<(Opening<T>, R)> {
    let pending = cx.default_global::<Pending>();
    if let Some(waiting) = pending.0.get(name).and_then(Weak::upgrade) {
        match waiting.downcast::<Joined<T>>() {
            Ok(joined) => joined.0.borrow_mut().push(Box::new(move |window, cx| join(request, window, cx))),
            Err(_) => log::error!("the {name} window is opened with two kinds of window handle"),
        }
        return None;
    }
    let joined = Rc::new(Joined(RefCell::new(Vec::new())));
    let erased: Rc<dyn Any> = joined.clone();
    pending.0.insert(name, Rc::downgrade(&erased));
    Some((Opening { joined }, request))
}

/// [`begin_joining`] for an opener that gives its caller a task for the window: a request that joins a pending open
/// gets a task of its own, which gives the window once `join` has run on it, or an error when the window did not open.
pub fn begin_awaiting<T: OpenedWindow, R: 'static>(
    name: &'static str,
    cx: &mut App,
    request: R,
    join: impl FnOnce(R, &T, &mut App) + 'static,
) -> Result<(Opening<T>, R), Task<anyhow::Result<T>>> {
    let (sender, receiver) = futures_channel::oneshot::channel();
    let joined = begin_joining(name, cx, request, move |request, window: &T, cx| {
        join(request, window, cx);
        let _ = sender.send(window.clone());
    });
    joined.ok_or_else(|| cx.spawn(async move |_| receiver.await.map_err(|_| anyhow::anyhow!("the window could not be opened"))))
}

impl<T: OpenedWindow> Opening<T> {
    /// Runs `then` once the window `opening` opens, with its handle, or with the error when it could not open (as
    /// [`crate::when_open`]), and then the requests that joined. The window is no longer pending when `then` runs.
    pub fn when_open(self, opening: Task<anyhow::Result<T>>, cx: &mut App, then: impl FnOnce(anyhow::Result<T>, &mut App) + 'static) {
        cx.spawn(async move |cx| {
            let opened = opening.await;
            cx.update(|cx| {
                let joins = self.joined.0.take();
                // Nothing pends any more: a request made from `then` or a join opens a window of its own.
                drop(self);
                let window = opened.as_ref().ok().cloned();
                then(opened, cx);
                if let Some(window) = window {
                    for join in joins {
                        join(&window, cx);
                    }
                }
            });
        })
        .detach();
    }

    /// Ends the pending open for a caller that waits for its window itself (the task it gives its own caller has more
    /// to do than [`Opening::when_open`] allows): `opened` is how the open ended, and the requests that joined run
    /// when it is a window.
    pub fn finish(self, opened: &anyhow::Result<T>, cx: &mut App) {
        let joins = self.joined.0.take();
        drop(self);
        if let Ok(window) = opened {
            for join in joins {
                join(window, cx);
            }
        }
    }

    /// [`Opening::when_open`] for a window the caller has no more use for than to log that it could not open (`what`
    /// names the window).
    pub fn detached(self, opening: Task<anyhow::Result<T>>, what: &'static str, cx: &mut App) {
        self.when_open(opening, cx, move |opened, _| {
            if let Err(e) = opened {
                log::error!("opening the {what} failed: {e:#}");
            }
        });
    }
}
