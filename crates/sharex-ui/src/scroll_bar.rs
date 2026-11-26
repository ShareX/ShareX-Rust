//! The vertical scroll bar of a scroll viewer, drawn like Fluent's `ScrollBar` (`Avalonia.Themes.Fluent` 12.1.6,
//! `Controls/ScrollBar.xaml`, with `ScrollViewer.AllowAutoHide` from `ThemeOptions.AlwaysExpandScrollBars`).
//!
//! While the content overflows, the bar shows a thin collapsed thumb: the 16px thumb scaled to 2px
//! (`scaleX(0.125)` at its far edge) and moved 2px in from the edge (`translateX(-2px)`). Half a second after the
//! pointer enters the 16px bar it expands: the track fades in, the thumb grows to the full 16px and the arrow
//! buttons appear at both ends, each over 0.1s. Two seconds after the pointer leaves (and any drag ends) it
//! collapses again. The bar overlays the content's edge. With "Always expand scroll bars" on, it stays expanded and
//! takes a 16px column next to the content instead ([`ScrollBarExt::vertical_scroll_bar`] keeps that space).
//!
//! The thumb drags, the track pages by the viewport, the arrow buttons step 16px, and a held track or button repeats
//! like a `RepeatButton` (after 300ms, every 100ms) while the pointer stays on it. GPUI Kit's scroll bar can't widen
//! when the pointer is on the bar rather than the thumb, nor draw the arrow buttons, so this draws its own.

use crate::Theme;
use gpui::component::scroll::ScrollbarHandle;
use gpui::{
    fill, point, px, size, App, Bounds, Context, CursorStyle, DefiniteLength, Element, ElementId, Entity, GlobalElementId,
    Hitbox, HitboxBehavior, Hsla, InspectorElementId, IntoElement, LayoutId, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, ParentElement, Pixels, Point, Style, Styled, Task, Window,
};
use std::rc::Rc;
use std::time::{Duration, Instant};

/// `ScrollBarSize`: the bar's thickness, the arrow buttons' size and the shortest thumb.
pub const SIZE: f32 = 16.0;
/// `VerticalSmallScrollThumbScaleTransform`: the collapsed thumb is `scaleX(0.125) translateX(-2px)` of the full one.
const COLLAPSED_SCALE: f32 = 0.125;
const COLLAPSED_SHIFT: f32 = 2.0;
/// `ScrollViewer.DefaultSmallChange`: one arrow button step.
pub const SMALL_CHANGE: f32 = 16.0;
/// `ScrollBar.ShowDelay` and `HideDelay`.
pub const SHOW_DELAY: Duration = Duration::from_millis(500);
pub const HIDE_DELAY: Duration = Duration::from_secs(2);
/// The thumb's `TransformOperationsTransition` and the track's and buttons' `DoubleTransition` on opacity.
pub const TRANSITION: Duration = Duration::from_millis(100);
/// `RepeatButton.Delay` and `Interval`.
pub const REPEAT_DELAY: Duration = Duration::from_millis(300);
pub const REPEAT_INTERVAL: Duration = Duration::from_millis(100);

/// The parts of the bar along its length, as the template arranges them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    /// `PART_LineUpButton`.
    LineBack,
    /// `PART_PageUpButton`, the track before the thumb.
    PageBack,
    Thumb,
    /// `PART_PageDownButton`, the track after the thumb.
    PageForward,
    /// `PART_LineDownButton`.
    LineForward,
}

/// Where the thumb is along a bar of `len` logical pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Geometry {
    pub len: f32,
    pub viewport: f32,
    pub extent: f32,
    /// How far the content is scrolled, 0 to `extent - viewport`.
    pub offset: f32,
    /// The thumb's start from the bar's start and its length, or none when it doesn't fit the track (`Track` hides
    /// it then).
    pub thumb: Option<(f32, f32)>,
}

impl Geometry {
    /// The bar of a viewport `viewport` long showing content `extent` long, scrolled by `offset`; none when the
    /// content fits (`ScrollBarVisibility.Auto`). The track lies between the arrow buttons, which keep their space
    /// while hidden; the thumb is the viewport's share of it, at least [`SIZE`] (`Track.ArrangeOverride`).
    pub fn new(len: f32, viewport: f32, extent: f32, offset: f32) -> Option<Geometry> {
        if extent <= viewport || viewport <= 0.0 {
            return None;
        }
        let range = extent - viewport;
        let offset = offset.clamp(0.0, range);
        let track = (len - 2.0 * SIZE).max(0.0);
        let thumb_len = (track * viewport / extent).max(SIZE);
        let thumb = (thumb_len <= track).then(|| (SIZE + (track - thumb_len) * offset / range, thumb_len));
        Some(Geometry { len, viewport, extent, offset, thumb })
    }

    fn range(&self) -> f32 {
        self.extent - self.viewport
    }

    /// The part at `along` from the bar's start and `across` from its near edge (the left of a vertical bar), with
    /// the bar `expansion` of the way from collapsed (0) to expanded (1). Beside a collapsed thumb is nothing: the
    /// thumb is hit where it is drawn, and the track buttons end at it.
    pub fn part_at(&self, along: f32, across: f32, expansion: f32) -> Option<Part> {
        if !(0.0..self.len).contains(&along) || !(0.0..SIZE).contains(&across) {
            return None;
        }
        if along < SIZE {
            return Some(Part::LineBack);
        }
        if along >= self.len - SIZE {
            return Some(Part::LineForward);
        }
        let (start, len) = self.thumb?;
        if along < start {
            Some(Part::PageBack)
        } else if along < start + len {
            let (near, far) = thumb_across(expansion);
            (near..far).contains(&across).then_some(Part::Thumb)
        } else {
            Some(Part::PageForward)
        }
    }

    /// The offset after the thumb, pressed at `offset`, moved `moved` pixels along the bar.
    pub fn drag(&self, offset: f32, moved: f32) -> f32 {
        let Some((_, len)) = self.thumb else { return offset };
        let travel = self.len - 2.0 * SIZE - len;
        if travel <= 0.0 {
            return offset;
        }
        (offset + moved * self.range() / travel).clamp(0.0, self.range())
    }

    /// The offset after one click of `part` at `offset`: a line is [`SMALL_CHANGE`], a page the viewport.
    pub fn step(&self, part: Part, offset: f32) -> f32 {
        let delta = match part {
            Part::LineBack => -SMALL_CHANGE,
            Part::LineForward => SMALL_CHANGE,
            Part::PageBack => -self.viewport,
            Part::PageForward => self.viewport,
            Part::Thumb => 0.0,
        };
        (offset + delta).clamp(0.0, self.range())
    }
}

/// The thumb's near and far edges across the bar, from the bar's near edge, `expansion` of the way from collapsed to
/// expanded: the 16px thumb is scaled from its far edge and moved in, both interpolated as the transition does.
pub fn thumb_across(expansion: f32) -> (f32, f32) {
    let t = expansion.clamp(0.0, 1.0);
    let scale = COLLAPSED_SCALE + (1.0 - COLLAPSED_SCALE) * t;
    let far = SIZE - COLLAPSED_SHIFT * (1.0 - t);
    (far - SIZE * scale, far)
}

/// `ScrollBar.IsExpanded` with its delays and the 0.1s transitions, kept per bar.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Expansion {
    expanded: bool,
    /// A pending expand (`true`) or collapse, and when it fires (`InvokeAfterDelay`: a new one replaces it).
    pending: Option<(bool, Instant)>,
    /// The transition: where it started and when.
    from: f32,
    since: Instant,
}

impl Expansion {
    pub fn new(now: Instant) -> Self {
        Self { expanded: false, pending: None, from: 0.0, since: now }
    }

    /// `OnPointerEntered`: expand after the show delay.
    pub fn pointer_entered(&mut self, now: Instant) {
        self.pending = Some((true, now + SHOW_DELAY));
    }

    /// `OnPointerExited`: collapse after the hide delay, unless the thumb is being dragged.
    pub fn pointer_exited(&mut self, dragging: bool, now: Instant) {
        if !dragging {
            self.pending = Some((false, now + HIDE_DELAY));
        }
    }

    /// `OnThumbDragComplete`: collapse after the hide delay if the pointer is off the bar.
    pub fn drag_ended(&mut self, hovered: bool, now: Instant) {
        if !hovered {
            self.pending = Some((false, now + HIDE_DELAY));
        }
    }

    /// Applies a pending change that is due. Returns when the next one is due, if any.
    pub fn tick(&mut self, now: Instant) -> Option<Instant> {
        match self.pending {
            Some((expand, at)) if at <= now => {
                self.pending = None;
                if expand != self.expanded {
                    self.from = self.progress(now);
                    self.since = now;
                    self.expanded = expand;
                }
                None
            }
            Some((_, at)) => Some(at),
            None => None,
        }
    }

    pub fn is_expanded(&self) -> bool {
        self.expanded
    }

    /// How far the bar is from collapsed (0) to expanded (1) at `now`, along the linear transition.
    pub fn progress(&self, now: Instant) -> f32 {
        let target = if self.expanded { 1.0 } else { 0.0 };
        let t = now.saturating_duration_since(self.since).as_secs_f32() / TRANSITION.as_secs_f32();
        if t >= 1.0 { target } else { self.from + (target - self.from) * t }
    }

    /// Whether the transition is still running at `now`.
    pub fn animating(&self, now: Instant) -> bool {
        let target = if self.expanded { 1.0 } else { 0.0 };
        self.progress(now) != target
    }
}

/// The bar's colours for the dark or light theme (`FluentControlResources.xaml`, `BaseColorsPalette.xaml`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Colors {
    /// `ScrollBarPanningThumbBackground` (`SystemChromeDisabledLowColor`): the collapsed thumb.
    pub collapsed_thumb: Hsla,
    /// `ScrollBarThumbBackgroundColor` (`SystemBaseLowColor`): the expanded thumb.
    pub thumb: Hsla,
    /// `ScrollBarThumbFillPointerOver` (`SystemBaseMediumLowColor`).
    pub thumb_hover: Hsla,
    /// `ScrollBarThumbFillPressed` (`SystemBaseMediumColor`).
    pub thumb_pressed: Hsla,
    /// `ScrollBarTrackFillPointerOver`: `SystemChromeMediumColor` at 0.9 opacity.
    pub track: Hsla,
    /// `ScrollBarButtonBackgroundPointerOver` (`SystemListLowColor`) and `...Pressed` (`SystemBaseMediumColor`).
    pub button_hover: Hsla,
    pub button_pressed: Hsla,
    /// `ScrollBarButtonArrowForeground` (`SystemBaseHighColor`), and `...Pressed` (`SystemAltHighColor`).
    pub arrow: Hsla,
    pub arrow_pressed: Hsla,
}

impl Colors {
    pub fn new(dark: bool) -> Self {
        let argb = |v: u32| crate::hsla(sharex_theme::Rgba8::argb(v));
        let mut track = argb(if dark { 0xFF1F1F1F } else { 0xFFE6E6E6 });
        track.a = 0.9;
        if dark {
            Self {
                collapsed_thumb: argb(0xFF858585),
                thumb: argb(0x33FFFFFF),
                thumb_hover: argb(0x66FFFFFF),
                thumb_pressed: argb(0x99FFFFFF),
                track,
                button_hover: argb(0x19FFFFFF),
                button_pressed: argb(0x99FFFFFF),
                arrow: argb(0xFFFFFFFF),
                arrow_pressed: argb(0xFF000000),
            }
        } else {
            Self {
                collapsed_thumb: argb(0xFF7A7A7A),
                thumb: argb(0x33000000),
                thumb_hover: argb(0x66000000),
                thumb_pressed: argb(0x99000000),
                track,
                button_hover: argb(0x19000000),
                button_pressed: argb(0x99000000),
                arrow: argb(0xFF000000),
                arrow_pressed: argb(0xFFFFFFFF),
            }
        }
    }

    /// The thumb's colour: pressed, then pointer-over (the template `Border`'s styles win in either state), then
    /// expanded or collapsed. The colour switches at once; only the size moves.
    pub fn thumb(&self, expanded: bool, hovered: bool, pressed: bool) -> Hsla {
        if pressed {
            self.thumb_pressed
        } else if hovered {
            self.thumb_hover
        } else if expanded {
            self.thumb
        } else {
            self.collapsed_thumb
        }
    }
}

/// The space next to the content a scroll viewer keeps for its bar: none while the bar overlays the content, 16px
/// while scroll bars always stay expanded and the content overflows (the `ScrollViewer` template's `Auto` column).
pub fn reserved_space(always_expand: bool, overflows: bool) -> f32 {
    if always_expand && overflows { SIZE } else { 0.0 }
}

/// A held track or arrow button.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Press {
    part: Part,
    /// Tells the repeat timer whether this press is still held.
    id: u64,
}

/// A thumb drag: where along the bar it was pressed, and the offset then.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Drag {
    origin: f32,
    offset: f32,
}

/// What a bar keeps between frames.
struct BarState {
    expansion: Expansion,
    hovered: bool,
    /// The part under the pointer, for the hover colours.
    hover_part: Option<Part>,
    drag: Option<Drag>,
    press: Option<Press>,
    presses: u64,
    /// The bar as last drawn, for the repeat timer.
    frame: Option<(Bounds<Pixels>, Geometry)>,
    /// Whether a frame reserved space for an always-expanded bar, to redraw once the overflow changes.
    reserved: bool,
    /// Wakes the view when a pending expand or collapse is due.
    timer: Option<(Instant, Task<()>)>,
    repeat: Option<Task<()>>,
}

impl BarState {
    fn new() -> Self {
        Self {
            expansion: Expansion::new(Instant::now()),
            hovered: false,
            hover_part: None,
            drag: None,
            press: None,
            presses: 0,
            frame: None,
            reserved: false,
            timer: None,
            repeat: None,
        }
    }
}

/// The vertical bar of the scroll viewer `handle` tracks. Add it as the scroll viewer's last child (or with
/// [`ScrollBarExt::vertical_scroll_bar`]), or, for a `uniform_list`, as the next sibling in a `relative()` parent:
/// it draws over the viewer's right edge, wherever it is laid out, after the content.
#[track_caller]
pub fn vertical<H: ScrollbarHandle + Clone>(handle: &H) -> ScrollBar {
    ScrollBar { id: ElementId::CodeLocation(*std::panic::Location::caller()), handle: Rc::new(handle.clone()) }
}

/// See [`vertical`].
pub struct ScrollBar {
    id: ElementId,
    handle: Rc<dyn ScrollbarHandle>,
}

impl ScrollBar {
    /// Overrides the element id, which defaults to the caller's location.
    pub fn id(mut self, id: impl Into<ElementId>) -> Self {
        self.id = id.into();
        self
    }
}

/// Space for an always-expanded bar ([`reserved_space`]) on the scroll viewer `handle` tracks.
pub fn reserve<E: Styled, H: ScrollbarHandle>(mut element: E, handle: &H, cx: &App) -> E {
    let viewport = handle.viewport_bounds().size.height;
    let overflows = handle.content_size().height > viewport && viewport > px(0.0);
    let extra = reserved_space(Theme::get(cx).always_expand_scroll_bars, overflows);
    if extra > 0.0 {
        let padding = &mut element.style().padding;
        let current = match padding.right {
            Some(DefiniteLength::Absolute(gpui::AbsoluteLength::Pixels(p))) => f32::from(p),
            Some(DefiniteLength::Absolute(gpui::AbsoluteLength::Rems(r))) => r.0 * 16.0,
            _ => 0.0,
        };
        padding.right = Some(px(current + extra).into());
    }
    element
}

/// Adds the vertical scroll bar to a scroll viewer.
pub trait ScrollBarExt: ParentElement + Styled + Sized {
    /// Adds [`vertical`] as the last child, and space for it while it always stays expanded ([`reserve`]). Call it
    /// after the children and the padding.
    #[track_caller]
    fn vertical_scroll_bar<H: ScrollbarHandle + Clone>(self, handle: &H, cx: &App) -> Self {
        let bar = vertical(handle);
        reserve(self, handle, cx).child(bar)
    }
}

impl<E: ParentElement + Styled> ScrollBarExt for E {}

impl IntoElement for ScrollBar {
    type Element = Self;

    fn into_element(self) -> Self {
        self
    }
}

pub struct Prepaint {
    state: Entity<BarState>,
    bounds: Bounds<Pixels>,
    geometry: Option<Geometry>,
    hitbox: Option<Hitbox>,
    expansion: f32,
}

impl Element for ScrollBar {
    type RequestLayoutState = ();
    type PrepaintState = Prepaint;

    fn id(&self) -> Option<ElementId> {
        Some(self.id.clone())
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, window: &mut Window, cx: &mut App) -> (LayoutId, ()) {
        // A zero-size absolute child: it takes no room in the viewer's content and adds nothing to its extent.
        let style = Style { position: gpui::Position::Absolute, ..Style::default() };
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, _: Bounds<Pixels>, _: &mut (), window: &mut Window, cx: &mut App) -> Prepaint {
        let state = window.use_state(cx, |_, _| BarState::new());
        // The viewer's own prepaint, which runs before its children's and before a later sibling's, has just set
        // these for this frame.
        let viewport = self.handle.viewport_bounds();
        let content = self.handle.content_size();
        let offset = -f32::from(self.handle.offset().y);
        let bounds = Bounds::new(point(viewport.origin.x + viewport.size.width - px(SIZE), viewport.origin.y), size(px(SIZE), viewport.size.height));
        let geometry = Geometry::new(f32::from(bounds.size.height), f32::from(viewport.size.height), f32::from(content.height), offset);
        let always = Theme::get(cx).always_expand_scroll_bars;
        let now = Instant::now();
        let view = window.current_view();
        let (expansion, next, animating, reserve_changed) = state.update(cx, |s, _| {
            let next = s.expansion.tick(now);
            s.frame = geometry.map(|g| (bounds, g));
            let reserved = reserved_space(always, geometry.is_some()) > 0.0;
            let changed = reserved != s.reserved;
            s.reserved = reserved;
            if geometry.is_none() {
                s.drag = None;
                s.press = None;
            }
            let expansion = if always { 1.0 } else { s.expansion.progress(now) };
            (expansion, next, !always && s.expansion.animating(now), changed)
        });
        if animating {
            window.request_animation_frame();
        }
        if let Some(at) = next {
            schedule_wake(&state, at, view, window, cx);
        }
        if reserve_changed && always {
            // The viewer was laid out with the space of the last frame's overflow; lay it out again.
            window.on_next_frame(move |_, cx| cx.notify(view));
        }
        let hitbox = geometry.map(|_| window.insert_hitbox(bounds, HitboxBehavior::BlockMouseExceptScroll));
        Prepaint { state, bounds, geometry, hitbox, expansion }
    }

    fn paint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, _: Bounds<Pixels>, _: &mut (), p: &mut Prepaint, window: &mut Window, cx: &mut App) {
        let (Some(geometry), Some(hitbox)) = (p.geometry, p.hitbox.clone()) else { return };
        let theme = Theme::get(cx);
        let colors = Colors::new(theme.palette.is_dark());
        let always = theme.always_expand_scroll_bars;
        let bounds = p.bounds;
        let t = p.expansion;
        let (expanded, hover_part, press, dragging) = {
            let s = p.state.read(cx);
            (always || s.expansion.is_expanded(), s.hover_part, s.press, s.drag.is_some())
        };
        window.set_cursor_style(CursorStyle::Arrow, &hitbox);
        let snap = |v: f32, window: &Window| f32::from(window.pixel_snap(px(v)));
        let x0 = f32::from(bounds.origin.x);
        let y0 = f32::from(bounds.origin.y);

        // The track, under everything, fading with the expansion.
        if t > 0.0 {
            let mut track = colors.track;
            track.a *= t;
            window.paint_quad(fill(bounds, track));
            for (part, top) in [(Part::LineBack, y0), (Part::LineForward, y0 + geometry.len - SIZE)] {
                let pressed = press.is_some_and(|pr| pr.part == part) && hover_part == Some(part);
                let hovered = hover_part == Some(part);
                let button = Bounds::new(point(px(x0), px(top)), size(px(SIZE), px(SIZE)));
                if pressed || hovered {
                    let mut bg = if pressed { colors.button_pressed } else { colors.button_hover };
                    bg.a *= t;
                    window.paint_quad(fill(button, bg));
                }
                let mut fg = if pressed { colors.arrow_pressed } else { colors.arrow };
                fg.a *= t;
                paint_arrow(button, part == Part::LineBack, fg, window);
            }
        }

        if let Some((start, len)) = geometry.thumb {
            let (near, far) = thumb_across(t);
            let top = snap(y0 + start, window);
            let bottom = snap(y0 + start + len, window);
            let left = snap(x0 + near, window);
            let right = snap(x0 + far, window);
            let hovered = hover_part == Some(Part::Thumb) && !dragging;
            let color = colors.thumb(expanded, hovered, dragging);
            window.paint_quad(fill(Bounds::new(point(px(left), px(top)), size(px(right - left), px(bottom - top))), color));
        }

        let view = window.current_view();
        let handle = self.handle.clone();
        let state = p.state.clone();
        let part_at = move |position: Point<Pixels>, expansion: f32| {
            geometry.part_at(f32::from(position.y - bounds.origin.y), f32::from(position.x - bounds.origin.x), expansion)
        };

        window.on_mouse_event({
            let hitbox = hitbox.clone();
            let state = state.clone();
            let handle = handle.clone();
            move |e: &MouseDownEvent, phase, window, cx| {
                if !phase.bubble() || !hitbox.is_hovered(window) {
                    return;
                }
                // The bar takes the press, as the content under it isn't hit while the pointer is over the bar.
                cx.stop_propagation();
                if e.button != MouseButton::Left {
                    return;
                }
                let offset = -f32::from(handle.offset().y);
                match part_at(e.position, t) {
                    Some(Part::Thumb) => {
                        handle.start_drag();
                        state.update(cx, |s, cx| {
                            s.drag = Some(Drag { origin: f32::from(e.position.y), offset });
                            cx.notify();
                        });
                    }
                    Some(part) => {
                        set_offset(&*handle, geometry.step(part, offset));
                        let id = state.update(cx, |s, cx| {
                            s.presses += 1;
                            s.press = Some(Press { part, id: s.presses });
                            cx.notify();
                            s.presses
                        });
                        start_repeat(&state, handle.clone(), part, id, view, window, cx);
                    }
                    None => {}
                }
            }
        });

        window.on_mouse_event({
            let hitbox = hitbox.clone();
            let state = state.clone();
            let handle = handle.clone();
            move |e: &MouseMoveEvent, phase, window, cx| {
                if !phase.bubble() {
                    return;
                }
                let now = Instant::now();
                let hovered = hitbox.is_hovered(window);
                let drag = state.read(cx).drag;
                if let Some(drag) = drag {
                    if e.pressed_button == Some(MouseButton::Left) {
                        set_offset(&*handle, geometry.drag(drag.offset, f32::from(e.position.y) - drag.origin));
                        cx.notify(view);
                    }
                }
                let part = if hovered { part_at(e.position, t) } else { None };
                state.update(cx, |s, cx| {
                    let mut changed = part != s.hover_part;
                    if hovered != s.hovered {
                        s.hovered = hovered;
                        if !always {
                            if hovered { s.expansion.pointer_entered(now) } else { s.expansion.pointer_exited(s.drag.is_some(), now) }
                        }
                        changed = true;
                    }
                    s.hover_part = part;
                    if changed {
                        cx.notify();
                    }
                });
            }
        });

        window.on_mouse_event({
            let state = state.clone();
            move |e: &MouseUpEvent, _, window, cx| {
                if e.button != MouseButton::Left {
                    return;
                }
                let hovered = hitbox.is_hovered(window);
                state.update(cx, |s, cx| {
                    if s.drag.take().is_some() {
                        handle.end_drag();
                        if !always {
                            s.expansion.drag_ended(hovered, Instant::now());
                        }
                        cx.notify();
                    }
                    if s.press.take().is_some() {
                        s.repeat = None;
                        cx.notify();
                    }
                });
            }
        });
    }
}

fn set_offset(handle: &dyn ScrollbarHandle, offset: f32) {
    let current = handle.offset();
    handle.set_offset(point(current.x, px(-offset)));
}

/// Redraws the view when a pending expand or collapse is due.
fn schedule_wake(state: &Entity<BarState>, at: Instant, view: gpui::EntityId, window: &mut Window, cx: &mut App) {
    if state.read(cx).timer.as_ref().is_some_and(|(when, _)| *when == at) {
        return;
    }
    let delay = at.saturating_duration_since(Instant::now());
    let task = window.spawn(cx, async move |cx| {
        cx.background_executor().timer(delay).await;
        let _ = cx.update(|_, cx| cx.notify(view));
    });
    state.update(cx, |s, _| s.timer = Some((at, task)));
}

/// Repeats a held track or arrow button after [`REPEAT_DELAY`], every [`REPEAT_INTERVAL`], while the press is held
/// and the pointer is still on that part (a page press stops once the thumb reaches the pointer).
fn start_repeat(state: &Entity<BarState>, handle: Rc<dyn ScrollbarHandle>, part: Part, id: u64, view: gpui::EntityId, window: &mut Window, cx: &mut App) {
    let weak = state.downgrade();
    let task = window.spawn(cx, async move |cx| {
        let mut delay = REPEAT_DELAY;
        loop {
            cx.background_executor().timer(delay).await;
            delay = REPEAT_INTERVAL;
            let held = cx.update(|window, cx| {
                let Some(state) = weak.upgrade() else { return false };
                let s = state.read(cx);
                if s.press.map(|p| p.id) != Some(id) {
                    return false;
                }
                let Some((bounds, _)) = s.frame else { return false };
                let mouse = window.mouse_position();
                // The thumb has moved since the press: read where it is now.
                let offset = -f32::from(handle.offset().y);
                let viewport = handle.viewport_bounds();
                let Some(g) = Geometry::new(f32::from(bounds.size.height), f32::from(viewport.size.height), f32::from(handle.content_size().height), offset)
                else {
                    return false;
                };
                if g.part_at(f32::from(mouse.y - bounds.origin.y), f32::from(mouse.x - bounds.origin.x), 1.0) == Some(part) {
                    set_offset(&*handle, g.step(part, offset));
                    cx.notify(view);
                }
                true
            });
            if !matches!(held, Ok(true)) {
                break;
            }
        }
    });
    state.update(cx, |s: &mut BarState, _: &mut Context<BarState>| s.repeat = Some(task));
}

/// The arrow glyphs of `PART_LineUpButton` and `PART_LineDownButton` (`PathIcon` data in a 20-unit box), drawn
/// uniformly scaled into the 8px `ScrollBarButtonArrowIconFontSize` square at the button's centre.
const ARROW_UP: [(f32, f32); 6] = [(19.091797, 14.970703), (10.0, 5.888672), (0.908203, 14.970703), (0.029297, 14.091797), (10.0, 4.111328), (19.970703, 14.091797)];
const ARROW_DOWN: [(f32, f32); 6] = [(18.935547, 4.560547), (19.814453, 5.439453), (10.0, 15.253906), (0.185547, 5.439453), (1.064453, 4.560547), (10.0, 13.496094)];
const ARROW_ICON: f32 = 8.0;

/// The glyph's points fitted into `ARROW_ICON` (as `Viewbox` stretches the path's bounds) and centred on `center`.
pub fn arrow_points(up: bool, center: (f32, f32)) -> [(f32, f32); 6] {
    let pts = if up { ARROW_UP } else { ARROW_DOWN };
    let (mut min_x, mut min_y, mut max_x, mut max_y) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    for (x, y) in pts {
        min_x = min_x.min(x);
        min_y = min_y.min(y);
        max_x = max_x.max(x);
        max_y = max_y.max(y);
    }
    let scale = ARROW_ICON / (max_x - min_x).max(max_y - min_y);
    let (cx, cy) = ((min_x + max_x) / 2.0, (min_y + max_y) / 2.0);
    pts.map(|(x, y)| (center.0 + (x - cx) * scale, center.1 + (y - cy) * scale))
}

fn paint_arrow(button: Bounds<Pixels>, up: bool, color: Hsla, window: &mut Window) {
    let c = button.center();
    let pts = arrow_points(up, (f32::from(c.x), f32::from(c.y))).map(|(x, y)| point(px(x), px(y)));
    let mut pb = gpui::PathBuilder::fill();
    pb.add_polygon(&pts, true);
    if let Ok(path) = pb.build() {
        window.paint_path(path, color);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_bar_when_the_content_fits() {
        assert_eq!(Geometry::new(300.0, 300.0, 300.0, 0.0), None);
        assert_eq!(Geometry::new(300.0, 300.0, 120.0, 0.0), None);
        assert!(Geometry::new(300.0, 300.0, 300.5, 0.0).is_some());
    }

    #[test]
    fn thumb_is_the_viewports_share_of_the_track_between_the_buttons() {
        // The C# Inspect window: a 462px viewer whose thumb is 252px at the top, starting below the 16px button.
        let g = Geometry::new(462.0, 462.0, 788.4, 0.0).unwrap();
        let (start, len) = g.thumb.unwrap();
        assert_eq!(start, 16.0);
        assert!((len - 252.0).abs() < 0.5, "{len}");
        // At the end it touches the bottom button.
        let g = Geometry::new(462.0, 462.0, 788.4, 326.4).unwrap();
        let (start, len) = g.thumb.unwrap();
        assert!((start + len - (462.0 - 16.0)).abs() < 0.01);
    }

    #[test]
    fn thumb_is_at_least_the_bar_size_and_hidden_when_it_does_not_fit() {
        let g = Geometry::new(400.0, 400.0, 100_000.0, 0.0).unwrap();
        assert_eq!(g.thumb.unwrap().1, SIZE);
        // 40px leaves an 8px track: no thumb, but the buttons still step.
        let g = Geometry::new(40.0, 40.0, 400.0, 0.0).unwrap();
        assert_eq!(g.thumb, None);
        assert_eq!(g.part_at(5.0, 8.0, 1.0), Some(Part::LineBack));
        assert_eq!(g.part_at(20.0, 8.0, 1.0), None);
    }

    #[test]
    fn collapsed_thumb_is_2px_wide_2px_from_the_edge_and_expanded_is_the_full_bar() {
        assert_eq!(thumb_across(0.0), (12.0, 14.0));
        assert_eq!(thumb_across(1.0), (0.0, 16.0));
        let (near, far) = thumb_across(0.5);
        assert!(near > 0.0 && near < 12.0 && far > 14.0 && far < 16.0);
    }

    #[test]
    fn parts_along_the_bar() {
        let g = Geometry::new(300.0, 300.0, 600.0, 0.0).unwrap();
        // Track 268, thumb 134 from 16 to 150.
        assert_eq!(g.part_at(0.0, 8.0, 1.0), Some(Part::LineBack));
        assert_eq!(g.part_at(15.9, 8.0, 1.0), Some(Part::LineBack));
        assert_eq!(g.part_at(16.0, 8.0, 1.0), Some(Part::Thumb));
        assert_eq!(g.part_at(149.9, 8.0, 1.0), Some(Part::Thumb));
        assert_eq!(g.part_at(150.0, 8.0, 1.0), Some(Part::PageForward));
        assert_eq!(g.part_at(284.0, 8.0, 1.0), Some(Part::LineForward));
        assert_eq!(g.part_at(300.0, 8.0, 1.0), None);
        let g = Geometry::new(300.0, 300.0, 600.0, 300.0).unwrap();
        assert_eq!(g.part_at(100.0, 8.0, 1.0), Some(Part::PageBack));
    }

    #[test]
    fn collapsed_thumb_is_hit_only_where_it_is_drawn() {
        let g = Geometry::new(300.0, 300.0, 600.0, 0.0).unwrap();
        assert_eq!(g.part_at(50.0, 12.5, 0.0), Some(Part::Thumb));
        assert_eq!(g.part_at(50.0, 8.0, 0.0), None);
        assert_eq!(g.part_at(50.0, 15.0, 0.0), None);
        // The buttons and the track are hit while hidden.
        assert_eq!(g.part_at(5.0, 2.0, 0.0), Some(Part::LineBack));
        assert_eq!(g.part_at(200.0, 2.0, 0.0), Some(Part::PageForward));
    }

    #[test]
    fn drag_moves_the_content_by_the_thumbs_share() {
        let g = Geometry::new(300.0, 300.0, 600.0, 0.0).unwrap();
        // Travel 268 - 134 = 134 px for a 300 px range.
        assert!((g.drag(0.0, 67.0) - 150.0).abs() < 0.01);
        assert_eq!(g.drag(0.0, 1000.0), 300.0);
        assert_eq!(g.drag(100.0, -1000.0), 0.0);
    }

    #[test]
    fn steps_are_a_line_or_a_page_clamped_to_the_range() {
        let g = Geometry::new(300.0, 300.0, 1000.0, 0.0).unwrap();
        assert_eq!(g.step(Part::LineForward, 0.0), 16.0);
        assert_eq!(g.step(Part::LineBack, 0.0), 0.0);
        assert_eq!(g.step(Part::PageForward, 0.0), 300.0);
        assert_eq!(g.step(Part::PageForward, 600.0), 700.0);
        assert_eq!(g.step(Part::PageBack, 200.0), 0.0);
    }

    #[test]
    fn expands_half_a_second_after_the_pointer_enters_and_collapses_two_seconds_after_it_leaves() {
        let t0 = Instant::now();
        let mut e = Expansion::new(t0);
        e.pointer_entered(t0);
        assert_eq!(e.tick(t0 + Duration::from_millis(250)), Some(t0 + SHOW_DELAY));
        assert!(!e.is_expanded());
        assert_eq!(e.tick(t0 + SHOW_DELAY), None);
        assert!(e.is_expanded());
        let left = t0 + Duration::from_secs(1);
        e.pointer_exited(false, left);
        e.tick(left + Duration::from_millis(500));
        assert!(e.is_expanded());
        e.tick(left + HIDE_DELAY);
        assert!(!e.is_expanded());
    }

    #[test]
    fn leaving_before_the_show_delay_never_expands_and_returning_keeps_it_expanded() {
        let t0 = Instant::now();
        let mut e = Expansion::new(t0);
        e.pointer_entered(t0);
        e.pointer_exited(false, t0 + Duration::from_millis(200));
        e.tick(t0 + Duration::from_secs(5));
        assert!(!e.is_expanded());
        e.pointer_entered(t0 + Duration::from_secs(6));
        e.tick(t0 + Duration::from_secs(7));
        assert!(e.is_expanded());
        e.pointer_exited(false, t0 + Duration::from_secs(8));
        e.pointer_entered(t0 + Duration::from_secs(9));
        e.tick(t0 + Duration::from_secs(20));
        assert!(e.is_expanded());
    }

    #[test]
    fn a_drag_keeps_it_expanded_until_it_ends_off_the_bar() {
        let t0 = Instant::now();
        let mut e = Expansion::new(t0);
        e.pointer_entered(t0);
        e.tick(t0 + SHOW_DELAY);
        e.pointer_exited(true, t0 + Duration::from_secs(1));
        e.tick(t0 + Duration::from_secs(10));
        assert!(e.is_expanded());
        e.drag_ended(false, t0 + Duration::from_secs(10));
        e.tick(t0 + Duration::from_secs(12));
        assert!(!e.is_expanded());
    }

    #[test]
    fn the_transition_takes_a_tenth_of_a_second_linearly() {
        let t0 = Instant::now();
        let mut e = Expansion::new(t0);
        e.pointer_entered(t0);
        let at = t0 + SHOW_DELAY;
        e.tick(at);
        assert_eq!(e.progress(at), 0.0);
        assert!((e.progress(at + Duration::from_millis(50)) - 0.5).abs() < 0.01);
        assert!(e.animating(at + Duration::from_millis(50)));
        assert_eq!(e.progress(at + TRANSITION), 1.0);
        assert!(!e.animating(at + TRANSITION));
    }

    #[test]
    fn thumb_colours_by_state() {
        let c = Colors::new(true);
        assert_eq!(c.thumb(false, false, false), c.collapsed_thumb);
        assert_eq!(c.thumb(true, false, false), c.thumb);
        assert_eq!(c.thumb(false, true, false), c.thumb_hover);
        assert_eq!(c.thumb(true, true, true), c.thumb_pressed);
        // Over the dark track (#1F1F1F at 0.9 on #242424 = #202020) these read #4D4D4D, #797979 and #A6A6A6, as
        // sampled from the C# app.
        let over = |fg: Hsla| {
            let bg = 32.0 / 255.0;
            let fg = fg.to_rgb();
            ((fg.r * fg.a + bg * (1.0 - fg.a)) * 255.0).round() as u8
        };
        assert_eq!(over(c.thumb), 0x4D);
        assert_eq!(over(c.thumb_hover), 0x79);
        assert_eq!(over(c.thumb_pressed), 0xA6);
        assert_eq!(over(c.collapsed_thumb), 0x85);
        assert_eq!(over(Colors::new(false).collapsed_thumb), 0x7A);
    }

    #[test]
    fn space_is_kept_only_for_an_always_expanded_bar_over_overflowing_content() {
        assert_eq!(reserved_space(false, true), 0.0);
        assert_eq!(reserved_space(true, false), 0.0);
        assert_eq!(reserved_space(true, true), SIZE);
    }

    #[test]
    fn arrows_fit_the_8px_icon_at_the_button_centre() {
        let up = arrow_points(true, (8.0, 8.0));
        let xs = up.map(|p| p.0);
        let ys = up.map(|p| p.1);
        let w = xs.iter().cloned().fold(f32::MIN, f32::max) - xs.iter().cloned().fold(f32::MAX, f32::min);
        let h = ys.iter().cloned().fold(f32::MIN, f32::max) - ys.iter().cloned().fold(f32::MAX, f32::min);
        assert!((w - 8.0).abs() < 0.001 && h < 8.0, "{w} {h}");
        // The up arrow's apex is its top point, at the centre column.
        assert_eq!(up[4].0, 8.0);
        assert!(up[4].1 < 8.0);
        let down = arrow_points(false, (8.0, 8.0));
        assert!(down[2].1 > 8.0);
    }
}
