//! Closing a popup with a press on its own button. A popup closes on a mouse-down outside it, and that includes the
//! button that opened it, whose click then comes on the mouse-up and would open it again. The popup notes the press
//! that closed it, and the button skips the click that comes from that same press, so it closes the popup instead.

use gpui::{ClickEvent, Pixels, Point};
use std::cell::RefCell;

thread_local! {
    static LAST: RefCell<Option<(String, Point<Pixels>)>> = const { RefCell::new(None) };
}

/// Notes that the popup `key` was closed by a mouse-down at `position`.
pub fn closed_by_press(key: impl Into<String>, position: Point<Pixels>) {
    LAST.with(|l| *l.borrow_mut() = Some((key.into(), position)));
}

/// Whether the press at `position` just closed the popup `key`. Answers once.
pub fn just_closed_at(key: &str, position: Point<Pixels>) -> bool {
    LAST.with(|l| {
        let mut l = l.borrow_mut();
        let hit = l.as_ref().is_some_and(|(k, p)| k == key && *p == position);
        if hit {
            *l = None;
        }
        hit
    })
}

/// Whether the press of this click just closed the popup `key`: the button should leave it closed.
pub fn just_closed(key: &str, e: &ClickEvent) -> bool {
    match e {
        ClickEvent::Mouse(m) => just_closed_at(key, m.down.position),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{point, px};

    #[test]
    fn only_the_same_press_on_the_same_popup_counts() {
        let at = point(px(10.0), px(20.0));
        closed_by_press("Width", at);
        assert!(!just_closed_at("BorderStyle", at));
        assert!(!just_closed_at("Width", point(px(11.0), px(20.0))));
        assert!(just_closed_at("Width", at));
        // Answered once: the next click opens it again.
        assert!(!just_closed_at("Width", at));
    }
}
