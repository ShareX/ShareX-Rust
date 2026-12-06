//! Open and close transitions of the editor's panels, as Avalonia's `DoubleTransition`s with their default linear
//! easing: a value that moves between 0 (closed) and 1 (open) over a duration after the panel's state flips, from
//! where it was when it flipped.

use std::time::{Duration, Instant};

/// The sidebars' width and slide (`Border.editor-sidebar`: `Width` and `RenderTransform`, 0.22 s).
pub(crate) const SIDEBAR_MOVE: Duration = Duration::from_millis(220);
/// The sidebars' fade (`Opacity`, 0.18 s), also the browser's scrim (`Grid.overlay-scrim`).
pub(crate) const SIDEBAR_FADE: Duration = Duration::from_millis(180);
/// The effect browser's fade, rise and shadow (`Border.floating-panel`, 0.2 s).
pub(crate) const FLOATING_PANEL: Duration = Duration::from_millis(200);
/// The sidebars' slide distance (`translateX(-18px)` on the left, `translateX(18px)` on the right).
pub(crate) const SIDEBAR_SLIDE: f32 = 18.0;
/// The effect browser's rise (`translateY(-24px)`).
pub(crate) const FLOATING_RISE: f32 = 24.0;
/// The toolbars' fade and slide when Ctrl+H hides or shows them (`Border.editor-toolbar-host`, 0.2 s).
pub(crate) const TOOLBARS: Duration = Duration::from_millis(200);
/// The toolbars' slide distance (`translateY(-28px)` on the top one, `translateY(28px)` on the bottom one).
pub(crate) const TOOLBAR_SLIDE: f32 = 28.0;

/// The time the transitions read. Under test it stands still on each test's thread, so only `Transition::age` moves
/// a transition and the time a slow machine spends drawing a frame doesn't finish it early (#1527).
#[cfg(not(test))]
fn now() -> Instant {
    Instant::now()
}

#[cfg(test)]
fn now() -> Instant {
    thread_local! { static NOW: Instant = Instant::now(); }
    NOW.with(|n| *n)
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Transition {
    open: bool,
    /// The progress when it last flipped.
    from: f32,
    changed: Option<Instant>,
    /// The longest of its properties' durations; it is still moving until this has passed.
    longest: Duration,
}

impl Transition {
    pub(crate) const fn new(longest: Duration) -> Self {
        Self { open: false, from: 0.0, changed: None, longest }
    }

    /// Starts open, with nothing to animate.
    pub(crate) const fn opened(longest: Duration) -> Self {
        Self { open: true, from: 1.0, changed: None, longest }
    }

    /// Follows the panel's state; call it before reading the values in a frame.
    pub(crate) fn sync(&mut self, open: bool) {
        self.sync_at(open, now());
    }

    fn sync_at(&mut self, open: bool, now: Instant) {
        if open != self.open {
            self.from = self.value_at(self.longest, now);
            self.open = open;
            self.changed = Some(now);
        }
    }

    /// The progress of a property that takes `duration`: 0 closed, 1 open.
    pub(crate) fn value(&self, duration: Duration) -> f32 {
        self.value_at(duration, now())
    }

    fn value_at(&self, duration: Duration, now: Instant) -> f32 {
        let target = if self.open { 1.0 } else { 0.0 };
        let Some(changed) = self.changed else { return target };
        let t = if duration.is_zero() { 1.0 } else { (now.saturating_duration_since(changed).as_secs_f32() / duration.as_secs_f32()).min(1.0) };
        self.from + (target - self.from) * t
    }

    /// Moves the last flip `by` into the past, so a test can step through the transition.
    #[cfg(test)]
    pub(crate) fn age(&mut self, by: Duration) {
        self.changed = self.changed.and_then(|c| c.checked_sub(by));
    }

    /// Whether any of its properties is still moving, so the view should draw another frame.
    pub(crate) fn animating(&self) -> bool {
        self.changed.is_some_and(|c| now().saturating_duration_since(c) < self.longest)
    }

    /// Whether the panel shows at all: open, or still closing.
    pub(crate) fn visible(&self) -> bool {
        self.open || self.animating()
    }

    pub(crate) fn is_open(&self) -> bool {
        self.open
    }
}

/// A sidebar as its transition shows it: `width` wide when open, its width, a slide of `SIDEBAR_SLIDE` toward its
/// edge and its opacity following the transition; the panel inside keeps its full width and is cut on its far side.
pub(crate) fn sidebar(t: &Transition, right: bool, width: f32, panel: gpui::AnyElement) -> gpui::AnyElement {
    use gpui::{div, px, IntoElement, ParentElement, Styled};
    let w = t.value(SIDEBAR_MOVE);
    let slide = -SIDEBAR_SLIDE * (1.0 - w);
    let frame = div().absolute().top_0().bottom_0().w(px(width * w)).overflow_hidden().opacity(t.value(SIDEBAR_FADE)).child(panel);
    if right { frame.right(px(slide)).into_any_element() } else { frame.left(px(slide)).into_any_element() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn moves_linearly_and_reverses_from_where_it_is() {
        let start = Instant::now();
        let mut t = Transition::new(Duration::from_millis(200));
        assert_eq!(t.value_at(Duration::from_millis(200), start), 0.0);
        t.sync_at(true, start);
        assert!((t.value_at(Duration::from_millis(200), start + Duration::from_millis(50)) - 0.25).abs() < 1e-4);
        assert!((t.value_at(Duration::from_millis(100), start + Duration::from_millis(50)) - 0.5).abs() < 1e-4);
        assert_eq!(t.value_at(Duration::from_millis(200), start + Duration::from_millis(400)), 1.0);
        // Closed half way: it starts back from 0.5.
        t.sync_at(false, start + Duration::from_millis(100));
        let v = t.value_at(Duration::from_millis(200), start + Duration::from_millis(150));
        assert!((v - 0.375).abs() < 1e-4, "{v}");
    }

    #[test]
    fn opened_starts_shown_and_closes_over_its_duration() {
        let start = Instant::now();
        let mut t = Transition::opened(TOOLBARS);
        assert!(t.is_open());
        assert_eq!(t.value_at(TOOLBARS, start), 1.0);
        t.sync_at(false, start);
        assert!((t.value_at(TOOLBARS, start + Duration::from_millis(50)) - 0.75).abs() < 1e-4);
        assert_eq!(t.value_at(TOOLBARS, start + TOOLBARS), 0.0);
    }
}
