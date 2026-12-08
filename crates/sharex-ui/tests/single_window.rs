//! A single-instance window asked for twice in one turn opens once, and the second request waits for the open (#1623
//! §2). GPUI Fast opens a window from a task, so the window's handle is kept only on a later turn.

use gpui::{div, AppContext as _, Context, IntoElement, Render, TestAppContext, Window, WindowHandle, WindowOptions};
use sharex_ui::single_window::{begin, begin_with};
use std::cell::RefCell;
use std::rc::Rc;

struct Empty;

impl Render for Empty {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

type Log = Rc<RefCell<Vec<String>>>;

/// What an opener of a window `name` does, as every one of ShareX's does: the handle is kept as the window is built,
/// a request that finds a window open brings it to the front, and else one asks to begin an open. Logs what happens.
fn show(name: &'static str, kept: &Rc<RefCell<Option<WindowHandle<Empty>>>>, log: &Log, cx: &mut gpui::App) {
    if let Some(handle) = *kept.borrow() {
        log.borrow_mut().push(format!("{name}: found open"));
        let _ = handle.update(cx, |_, window, _| window.activate_window());
        return;
    }
    let Some(opening) = begin::<WindowHandle<Empty>>(name, cx) else {
        log.borrow_mut().push(format!("{name}: joined"));
        return;
    };
    let (store, built) = (kept.clone(), log.clone());
    let opened = cx.open_window(WindowOptions::default(), move |window, cx| {
        built.borrow_mut().push(format!("{name}: built"));
        *store.borrow_mut() = Some(window.window_handle().downcast().unwrap());
        cx.new(|_| Empty)
    });
    let after = log.clone();
    opening.when_open(opened, cx, move |opened, _| after.borrow_mut().push(format!("{name}: then ok={}", opened.is_ok())));
}

#[gpui::test]
fn two_requests_in_one_turn_build_one_window(cx: &mut TestAppContext) {
    let (log, kept): (Log, _) = (Log::default(), Rc::new(RefCell::new(None)));
    cx.update(|cx| {
        show("one", &kept, &log, cx);
        show("one", &kept, &log, cx);
        show("one", &kept, &log, cx);
    });
    assert_eq!(log.borrow().as_slice(), ["one: joined", "one: joined"], "before the turn that opens it");
    cx.run_until_parked();
    assert_eq!(log.borrow().iter().filter(|e| e.ends_with("built")).count(), 1, "{:?}", log.borrow());
    assert_eq!(log.borrow().iter().filter(|e| e.contains("then")).count(), 1, "{:?}", log.borrow());
    // Once open, a request finds it.
    cx.update(|cx| show("one", &kept, &log, cx));
    assert_eq!(log.borrow().last().unwrap(), "one: found open");
}

#[gpui::test]
fn a_joined_request_runs_once_the_window_is_open_and_after_then(cx: &mut TestAppContext) {
    let events: Log = Log::default();
    let kept: Rc<RefCell<Option<WindowHandle<Empty>>>> = Rc::default();
    cx.update(|cx| {
        let (store, built) = (kept.clone(), events.clone());
        let opening = begin::<WindowHandle<Empty>>("main", cx).expect("the first request opens");
        let opened = cx.open_window(WindowOptions::default(), move |window, cx| {
            built.borrow_mut().push("built".into());
            *store.borrow_mut() = Some(window.window_handle().downcast().unwrap());
            cx.new(|_| Empty)
        });
        let after = events.clone();
        opening.when_open(opened, cx, move |_, _| after.borrow_mut().push("then".into()));
        for n in 1..=2 {
            let (seen, store) = (events.clone(), kept.clone());
            let joined = begin_with::<WindowHandle<Empty>>("main", cx, move |window, cx| {
                // The window is there by now, and it is the one that was built.
                assert_eq!(Some(*window), *store.borrow());
                assert!(window.update(cx, |_, _, _| ()).is_ok());
                seen.borrow_mut().push(format!("joined {n}"));
            });
            assert!(joined.is_none(), "request {n} joins the pending open");
        }
        assert!(events.borrow().is_empty(), "nothing has opened in this turn");
    });
    cx.run_until_parked();
    assert_eq!(events.borrow().as_slice(), ["built", "then", "joined 1", "joined 2"]);
}

#[gpui::test]
fn another_window_does_not_join(cx: &mut TestAppContext) {
    cx.update(|cx| {
        let first = begin::<WindowHandle<Empty>>("a", cx);
        let second = begin::<WindowHandle<Empty>>("b", cx);
        assert!(first.is_some() && second.is_some());
    });
}

#[gpui::test]
fn a_window_that_could_not_open_is_not_pending_and_its_joins_are_dropped(cx: &mut TestAppContext) {
    let events: Log = Log::default();
    cx.update(|cx| {
        let opening = begin::<WindowHandle<Empty>>("broken", cx).unwrap();
        let seen = events.clone();
        assert!(begin_with::<WindowHandle<Empty>>("broken", cx, move |_, _| seen.borrow_mut().push("joined".into())).is_none());
        let after = events.clone();
        opening.when_open(gpui::Task::ready(Err(anyhow::anyhow!("no display"))), cx, move |opened, _| {
            after.borrow_mut().push(format!("then err={}", opened.is_err()));
        });
    });
    cx.run_until_parked();
    assert_eq!(events.borrow().as_slice(), ["then err=true"]);
    // The next request tries again.
    cx.update(|cx| assert!(begin::<WindowHandle<Empty>>("broken", cx).is_some()));
}

#[gpui::test]
fn dropping_the_opening_ends_the_pending_open(cx: &mut TestAppContext) {
    cx.update(|cx| {
        let opening = begin::<WindowHandle<Empty>>("dropped", cx).unwrap();
        assert!(begin::<WindowHandle<Empty>>("dropped", cx).is_none());
        // An opener that gives up before it builds anything (a missing setting, an error).
        drop(opening);
        assert!(begin::<WindowHandle<Empty>>("dropped", cx).is_some());
    });
}
