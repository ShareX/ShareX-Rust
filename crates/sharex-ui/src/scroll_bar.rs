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
    Hitbox, HitboxBehavior, Hsla, InspectorElementId, IntoElement, LayoutId, MouseButton, MouseDownEvent, MouseExitEvent, MouseMoveEvent,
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

/// A vertical or horizontal bar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Orientation {
    Vertical,
    Horizontal,
}

impl Orientation {
    fn index(self) -> usize {
        self as usize
    }

    /// `p` along and across a bar at `origin`: down and from the left for a vertical bar, right and from the top for
    /// a horizontal one (the thumb shrinks toward the right or bottom edge).
    pub fn along_across(self, origin: Point<Pixels>, p: Point<Pixels>) -> (f32, f32) {
        let (dx, dy) = (f32::from(p.x - origin.x), f32::from(p.y - origin.y));
        match self {
            Orientation::Vertical => (dy, dx),
            Orientation::Horizontal => (dx, dy),
        }
    }

    /// The rectangle `along`..`along + len` by `across`..`across + thick` of a bar at `origin`.
    fn rect(self, origin: Point<Pixels>, along: f32, len: f32, across: f32, thick: f32) -> Bounds<Pixels> {
        let (x, y, w, h) = match self {
            Orientation::Vertical => (across, along, thick, len),
            Orientation::Horizontal => (along, across, len, thick),
        };
        Bounds::new(point(origin.x + px(x), origin.y + px(y)), size(px(w), px(h)))
    }

    /// How far the content is scrolled along this axis (GPUI's offsets are negative).
    fn offset(self, handle: &dyn ScrollbarHandle) -> f32 {
        let o = handle.offset();
        -f32::from(match self {
            Orientation::Vertical => o.y,
            Orientation::Horizontal => o.x,
        })
    }

    fn set_offset(self, handle: &dyn ScrollbarHandle, offset: f32) {
        let o = handle.offset();
        handle.set_offset(match self {
            Orientation::Vertical => point(o.x, px(-offset)),
            Orientation::Horizontal => point(px(-offset), o.y),
        });
    }
}

/// Where the bars of a viewport go: the vertical one down the right edge, the horizontal one along the bottom, each
/// [`SIZE`] thick and short of the corner square when both show (the `ScrollViewer` template's grid). Returns the
/// vertical bar, the horizontal bar and the corner, each when it shows.
pub fn layout(viewport: Bounds<Pixels>, content: gpui::Size<Pixels>, vertical: bool, horizontal: bool) -> [Option<Bounds<Pixels>>; 3] {
    let shows_v = vertical && content.height > viewport.size.height && viewport.size.height > px(0.0);
    let shows_h = horizontal && content.width > viewport.size.width && viewport.size.width > px(0.0);
    let corner = if shows_v && shows_h { px(SIZE) } else { px(0.0) };
    let (o, s) = (viewport.origin, viewport.size);
    let right = o.x + s.width - px(SIZE);
    let bottom = o.y + s.height - px(SIZE);
    [
        shows_v.then(|| Bounds::new(point(right, o.y), size(px(SIZE), (s.height - corner).max(px(0.0))))),
        shows_h.then(|| Bounds::new(point(o.x, bottom), size((s.width - corner).max(px(0.0)), px(SIZE)))),
        (shows_v && shows_h).then(|| Bounds::new(point(right, bottom), size(px(SIZE), px(SIZE)))),
    ]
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

/// What one bar keeps between frames.
struct AxisState {
    expansion: Expansion,
    hovered: bool,
    /// The part under the pointer, for the hover colours.
    hover_part: Option<Part>,
    drag: Option<Drag>,
    press: Option<Press>,
    /// The bar as last drawn, for the repeat timer.
    frame: Option<Bounds<Pixels>>,
    /// Wakes the view when a pending expand or collapse is due.
    timer: Option<(Instant, Task<()>)>,
    repeat: Option<Task<()>>,
}

impl AxisState {
    fn new(now: Instant) -> Self {
        Self { expansion: Expansion::new(now), hovered: false, hover_part: None, drag: None, press: None, frame: None, timer: None, repeat: None }
    }
}

/// What a scroll viewer's bars keep between frames.
struct BarState {
    axes: [AxisState; 2],
    presses: u64,
    /// Whether a frame reserved space for an always-expanded bar, to redraw once the overflow changes.
    reserved: bool,
}

impl BarState {
    fn new() -> Self {
        let now = Instant::now();
        Self { axes: [AxisState::new(now), AxisState::new(now)], presses: 0, reserved: false }
    }
}

/// The vertical bar of the scroll viewer `handle` tracks. Add it as the scroll viewer's last child (or with
/// [`ScrollBarExt::vertical_scroll_bar`]), or, for a `uniform_list`, as the next sibling in a `relative()` parent:
/// it draws over the viewer's right edge, wherever it is laid out, after the content.
#[track_caller]
pub fn vertical<H: ScrollbarHandle + Clone>(handle: &H) -> ScrollBar {
    ScrollBar::new(handle, true, false)
}

/// Both bars and the corner between them, for a viewer that also scrolls sideways (a text box that doesn't wrap).
#[track_caller]
pub fn both<H: ScrollbarHandle + Clone>(handle: &H) -> ScrollBar {
    ScrollBar::new(handle, true, true)
}

/// See [`vertical`].
pub struct ScrollBar {
    id: ElementId,
    handle: Rc<dyn ScrollbarHandle>,
    vertical: bool,
    horizontal: bool,
    /// The viewer's border, which GPUI clips its children inside of.
    border: f32,
}

impl ScrollBar {
    #[track_caller]
    fn new<H: ScrollbarHandle + Clone>(handle: &H, vertical: bool, horizontal: bool) -> Self {
        Self { id: ElementId::CodeLocation(*std::panic::Location::caller()), handle: Rc::new(handle.clone()), vertical, horizontal, border: 0.0 }
    }

    /// Puts the bar inside a viewer's border `width` wide, as the template puts the `ScrollViewer` inside the `Border`.
    pub fn inside_border(mut self, width: f32) -> Self {
        self.border = width;
        self
    }

    /// Overrides the element id, which defaults to the caller's location.
    pub fn id(mut self, id: impl Into<ElementId>) -> Self {
        self.id = id.into();
        self
    }
}

/// Space for an always-expanded vertical bar ([`reserved_space`]) on the scroll viewer `handle` tracks.
pub fn reserve<E: Styled, H: ScrollbarHandle>(element: E, handle: &H, cx: &App) -> E {
    reserve_for(element, handle, Theme::get(cx).always_expand_scroll_bars)
}

/// The width [`reserve`] keeps for the bar of the viewer `handle` tracks, for layouts that size their content from the
/// viewer's width (a grid of cards).
pub fn reserved_width<H: ScrollbarHandle>(handle: &H, cx: &App) -> f32 {
    reserved_width_for(handle, Theme::get(cx).always_expand_scroll_bars)
}

fn reserved_width_for<H: ScrollbarHandle>(handle: &H, always_expand: bool) -> f32 {
    let viewport = handle.viewport_bounds().size.height;
    let overflows = handle.content_size().height > viewport && viewport > px(0.0);
    reserved_space(always_expand, overflows)
}

/// [`reserve`] with the setting given, where there is a [`Theme`] but no `App`.
pub fn reserve_for<E: Styled, H: ScrollbarHandle>(mut element: E, handle: &H, always_expand: bool) -> E {
    let extra = reserved_width_for(handle, always_expand);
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

    /// [`Self::vertical_scroll_bar`] for a viewer with a border `width` wide ([`ScrollBar::inside_border`]).
    #[track_caller]
    fn vertical_scroll_bar_inside_border<H: ScrollbarHandle + Clone>(self, handle: &H, width: f32, cx: &App) -> Self {
        let bar = vertical(handle).inside_border(width);
        reserve(self, handle, cx).child(bar)
    }
}

impl<E: ParentElement + Styled> ScrollBarExt for E {}

/// Draws a text area's bars (GPUI Kit's `Textarea`, as Fluent's `TextBox` template has a `ScrollViewer`): both bars
/// when it doesn't wrap (`TextBox` makes it `Auto` with `AcceptsReturn` and `NoWrap`), the vertical one when it does
/// (`Disabled`). Wrap the state in it where it is made.
pub fn text_area(mut state: gpui::component::input::TextareaState) -> gpui::component::input::TextareaState {
    state.set_scrollbar_renderer(Some(Rc::new(|bars: gpui::base::input::EditorScrollbarContext, _: &mut Window, _: &mut App| {
        let horizontal = bars.axis().has_horizontal();
        ScrollBar::new(&bars, true, horizontal).into_any_element()
    })));
    state
}

impl IntoElement for ScrollBar {
    type Element = Self;

    fn into_element(self) -> Self {
        self
    }
}

/// One bar as prepainted.
struct BarFrame {
    orientation: Orientation,
    bounds: Bounds<Pixels>,
    geometry: Geometry,
    hitbox: Hitbox,
    expansion: f32,
}

pub struct Prepaint {
    state: Entity<BarState>,
    bars: Vec<BarFrame>,
    corner: Option<(Bounds<Pixels>, f32)>,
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
        // A zero-size absolute child at the top left: it takes no room in the viewer's content and adds nothing to its
        // extent (left at its static place, it would sit below the last child's bottom margin).
        let mut style = Style { position: gpui::Position::Absolute, ..Style::default() };
        style.inset.top = px(0.0).into();
        style.inset.left = px(0.0).into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, _: Bounds<Pixels>, _: &mut (), window: &mut Window, cx: &mut App) -> Prepaint {
        let state = window.use_state(cx, |_, _| BarState::new());
        // The viewer's own prepaint, which runs before its children's and before a later sibling's, has just set
        // these for this frame.
        let b = px(self.border);
        let viewport = self.handle.viewport_bounds();
        let viewport = Bounds::new(viewport.origin + point(b, b), size((viewport.size.width - b * 2.0).max(px(0.0)), (viewport.size.height - b * 2.0).max(px(0.0))));
        let content = self.handle.content_size();
        let content = size(content.width - b * 2.0, content.height - b * 2.0);
        let [v_bounds, h_bounds, corner] = layout(viewport, content, self.vertical, self.horizontal);
        let always = Theme::get(cx).always_expand_scroll_bars;
        let now = Instant::now();
        let view = window.current_view();
        let mut bars = Vec::new();
        let mut wakes = Vec::new();
        let mut animating = false;
        let left_window = crate::sys::pointer_left_window(window);
        for (orientation, bounds) in [(Orientation::Vertical, v_bounds), (Orientation::Horizontal, h_bounds)] {
            let i = orientation.index();
            let geometry = bounds.and_then(|b| {
                let (len, viewport, extent) = match orientation {
                    Orientation::Vertical => (b.size.height, viewport.size.height, content.height),
                    Orientation::Horizontal => (b.size.width, viewport.size.width, content.width),
                };
                Geometry::new(f32::from(len), f32::from(viewport), f32::from(extent), orientation.offset(&*self.handle))
            });
            let expansion = state.update(cx, |s, _| {
                let a = &mut s.axes[i];
                if a.hovered && left_window {
                    a.hovered = false;
                    a.hover_part = None;
                    if !always {
                        a.expansion.pointer_exited(a.drag.is_some(), now);
                    }
                }
                if let Some(at) = a.expansion.tick(now) {
                    wakes.push((i, at));
                }
                a.frame = geometry.and(bounds);
                if geometry.is_none() {
                    // No bar: forget the pointer and the press, so a bar that comes back starts collapsed.
                    if a.drag.take().is_some() {
                        self.handle.end_drag();
                    }
                    a.press = None;
                    a.repeat = None;
                    a.hovered = false;
                    a.hover_part = None;
                    a.expansion = Expansion::new(now);
                }
                animating |= !always && a.expansion.animating(now);
                if always { 1.0 } else { a.expansion.progress(now) }
            });
            if let (Some(bounds), Some(geometry)) = (bounds, geometry) {
                let hitbox = window.insert_hitbox(bounds, HitboxBehavior::BlockMouseExceptScroll);
                bars.push(BarFrame { orientation, bounds, geometry, hitbox, expansion });
            }
        }
        if animating {
            window.request_animation_frame();
        }
        for (i, at) in wakes {
            schedule_wake(&state, i, at, view, window, cx);
        }
        let reserved = self.vertical && reserved_space(always, v_bounds.is_some()) > 0.0;
        let reserve_changed = state.update(cx, |s, _| std::mem::replace(&mut s.reserved, reserved) != reserved);
        if reserve_changed {
            // The viewer was laid out with the space of the last frame's overflow; lay it out again.
            window.on_next_frame(move |_, cx| cx.notify(view));
        }
        // `PART_ScrollBarsSeparator` shows while either bar is expanded (`ScrollViewer.IsExpanded`).
        let corner = corner.map(|b| (b, bars.iter().map(|bar| bar.expansion).fold(0.0, f32::max)));
        Prepaint { state, bars, corner }
    }

    fn paint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, _: Bounds<Pixels>, _: &mut (), p: &mut Prepaint, window: &mut Window, cx: &mut App) {
        let theme = Theme::get(cx);
        let colors = Colors::new(theme.palette.is_dark());
        let always = theme.always_expand_scroll_bars;
        if let Some((bounds, t)) = p.corner
            && t > 0.0
        {
            let mut track = colors.track;
            track.a *= t;
            window.paint_quad(fill(bounds, track));
        }
        let view = window.current_view();
        for bar in &p.bars {
            paint_bar(bar, &p.state, &colors, always, window, cx);
            listen(bar, &p.state, self.handle.clone(), always, view, window);
        }
    }
}

/// Paints the track, the arrow buttons and the thumb of `bar`.
fn paint_bar(bar: &BarFrame, state: &Entity<BarState>, colors: &Colors, always: bool, window: &mut Window, cx: &App) {
    let (o, origin, g, t) = (bar.orientation, bar.bounds.origin, bar.geometry, bar.expansion);
    let (expanded, press, dragging, hovered) = {
        let a = &state.read(cx).axes[o.index()];
        (always || a.expansion.is_expanded(), a.press, a.drag.is_some(), a.hovered)
    };
    // The part under the pointer as drawn now: the thumb grows under a pointer that stays still, and Avalonia
    // re-evaluates `:pointerover` then.
    let hover_part = (hovered && bar.hitbox.is_hovered(window)).then(|| {
        let (along, across) = o.along_across(origin, window.mouse_position());
        g.part_at(along, across, t)
    });
    let hover_part = hover_part.flatten();
    window.set_cursor_style(CursorStyle::Arrow, &bar.hitbox);
    // The track, under everything, fading with the expansion; the arrow buttons fade with it.
    if t > 0.0 {
        let mut track = colors.track;
        track.a *= t;
        window.paint_quad(fill(bar.bounds, track));
        for (part, along) in [(Part::LineBack, 0.0), (Part::LineForward, g.len - SIZE)] {
            let hovered = hover_part == Some(part);
            let pressed = hovered && press.is_some_and(|pr| pr.part == part);
            let button = o.rect(origin, along, SIZE, 0.0, SIZE);
            if hovered {
                let mut bg = if pressed { colors.button_pressed } else { colors.button_hover };
                bg.a *= t;
                window.paint_quad(fill(button, bg));
            }
            let mut fg = if pressed { colors.arrow_pressed } else { colors.arrow };
            fg.a *= t;
            let arrow = match (o, part == Part::LineBack) {
                (Orientation::Vertical, true) => Arrow::Up,
                (Orientation::Vertical, false) => Arrow::Down,
                (Orientation::Horizontal, true) => Arrow::Left,
                (Orientation::Horizontal, false) => Arrow::Right,
            };
            paint_arrow(button, arrow, fg, window);
        }
    }
    if let Some((start, len)) = g.thumb {
        let (near, far) = thumb_across(t);
        // Snapped to device pixels, as Avalonia rounds the layout.
        let snap = |v: f32| f32::from(window.pixel_snap(px(v)));
        let (a0, a1) = (snap(start), snap(start + len));
        let (c0, c1) = (snap(near), snap(far));
        let hovered = hover_part == Some(Part::Thumb) && !dragging;
        window.paint_quad(fill(o.rect(origin, a0, a1 - a0, c0, c1 - c0), colors.thumb(expanded, hovered, dragging)));
    }
}

/// The mouse handlers of `bar`: press, drag and hover.
fn listen(bar: &BarFrame, state: &Entity<BarState>, handle: Rc<dyn ScrollbarHandle>, always: bool, view: gpui::EntityId, window: &mut Window) {
    let (o, i, origin, g, t) = (bar.orientation, bar.orientation.index(), bar.bounds.origin, bar.geometry, bar.expansion);
    let part_at = move |position: Point<Pixels>| {
        let (along, across) = o.along_across(origin, position);
        g.part_at(along, across, t)
    };

    window.on_mouse_event({
        let hitbox = bar.hitbox.clone();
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
            let offset = o.offset(&*handle);
            match part_at(e.position) {
                Some(Part::Thumb) => {
                    handle.start_drag();
                    let origin = o.along_across(point(px(0.0), px(0.0)), e.position).0;
                    state.update(cx, |s, cx| {
                        s.axes[i].drag = Some(Drag { origin, offset });
                        cx.notify();
                    });
                }
                Some(part) => {
                    o.set_offset(&*handle, g.step(part, offset));
                    let id = state.update(cx, |s, cx| {
                        s.presses += 1;
                        s.axes[i].press = Some(Press { part, id: s.presses });
                        cx.notify();
                        s.presses
                    });
                    start_repeat(&state, o, handle.clone(), part, id, view, window, cx);
                }
                None => {}
            }
        }
    });

    window.on_mouse_event({
        let hitbox = bar.hitbox.clone();
        let state = state.clone();
        let handle = handle.clone();
        move |e: &MouseMoveEvent, phase, window, cx| {
            if !phase.bubble() {
                return;
            }
            let now = Instant::now();
            let hovered = hitbox.is_hovered(window);
            if let Some(drag) = state.read(cx).axes[i].drag
                && e.pressed_button == Some(MouseButton::Left)
            {
                let along = o.along_across(point(px(0.0), px(0.0)), e.position).0;
                o.set_offset(&*handle, g.drag(drag.offset, along - drag.origin));
                cx.notify(view);
            }
            let part = if hovered { part_at(e.position) } else { None };
            state.update(cx, |s, cx| {
                let a = &mut s.axes[i];
                let mut changed = part != a.hover_part;
                if hovered != a.hovered {
                    a.hovered = hovered;
                    if !always {
                        if hovered {
                            a.expansion.pointer_entered(now)
                        } else {
                            a.expansion.pointer_exited(a.drag.is_some(), now)
                        }
                    }
                    changed = true;
                }
                a.hover_part = part;
                if changed {
                    cx.notify();
                }
            });
        }
    });

    // Leaving the window from the bar sends no move off it, and the hit test keeps the last position.
    window.on_mouse_event({
        let state = state.clone();
        move |_: &MouseExitEvent, _, _, cx| {
            state.update(cx, |s, cx| {
                let a = &mut s.axes[i];
                if a.hovered {
                    a.hovered = false;
                    a.hover_part = None;
                    if !always {
                        a.expansion.pointer_exited(a.drag.is_some(), Instant::now());
                    }
                    cx.notify();
                }
            });
        }
    });

    window.on_mouse_event({
        let hitbox = bar.hitbox.clone();
        let state = state.clone();
        move |e: &MouseUpEvent, _, window, cx| {
            if e.button != MouseButton::Left {
                return;
            }
            let hovered = hitbox.is_hovered(window);
            state.update(cx, |s, cx| {
                let a = &mut s.axes[i];
                if a.drag.take().is_some() {
                    handle.end_drag();
                    if !always {
                        a.expansion.drag_ended(hovered, Instant::now());
                    }
                    cx.notify();
                }
                if a.press.take().is_some() {
                    a.repeat = None;
                    cx.notify();
                }
            });
        }
    });
}

/// Redraws the view when a pending expand or collapse of bar `i` is due.
fn schedule_wake(state: &Entity<BarState>, i: usize, at: Instant, view: gpui::EntityId, window: &mut Window, cx: &mut App) {
    if state.read(cx).axes[i].timer.as_ref().is_some_and(|(when, _)| *when == at) {
        return;
    }
    let delay = at.saturating_duration_since(Instant::now());
    let task = window.spawn(cx, async move |cx| {
        cx.background_executor().timer(delay).await;
        let _ = cx.update(|_, cx| cx.notify(view));
    });
    state.update(cx, |s, _| s.axes[i].timer = Some((at, task)));
}

/// Repeats a held track or arrow button after [`REPEAT_DELAY`], every [`REPEAT_INTERVAL`], while the press is held
/// and the pointer is still on that part (a page press stops once the thumb reaches the pointer).
#[allow(clippy::too_many_arguments)]
fn start_repeat(state: &Entity<BarState>, o: Orientation, handle: Rc<dyn ScrollbarHandle>, part: Part, id: u64, view: gpui::EntityId, window: &mut Window, cx: &mut App) {
    let i = o.index();
    let weak = state.downgrade();
    let task = window.spawn(cx, async move |cx| {
        let mut delay = REPEAT_DELAY;
        loop {
            cx.background_executor().timer(delay).await;
            delay = REPEAT_INTERVAL;
            let held = cx.update(|window, cx| {
                let Some(state) = weak.upgrade() else { return false };
                let a = &state.read(cx).axes[i];
                if a.press.map(|p| p.id) != Some(id) {
                    return false;
                }
                let Some(bounds) = a.frame else { return false };
                // The thumb has moved since the press: read where it is now.
                let offset = o.offset(&*handle);
                let viewport = handle.viewport_bounds().size;
                let content = handle.content_size();
                let (len, viewport, extent) = match o {
                    Orientation::Vertical => (bounds.size.height, viewport.height, content.height),
                    Orientation::Horizontal => (bounds.size.width, viewport.width, content.width),
                };
                let Some(g) = Geometry::new(f32::from(len), f32::from(viewport), f32::from(extent), offset) else { return false };
                let (along, across) = o.along_across(bounds.origin, window.mouse_position());
                if g.part_at(along, across, 1.0) == Some(part) {
                    o.set_offset(&*handle, g.step(part, offset));
                    cx.notify(view);
                }
                true
            });
            if !matches!(held, Ok(true)) {
                break;
            }
        }
    });
    state.update(cx, |s: &mut BarState, _: &mut Context<BarState>| s.axes[i].repeat = Some(task));
}

/// The arrow glyphs of the line buttons.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Arrow {
    Up,
    Down,
    Left,
    Right,
}

/// The `PathIcon` data of `PART_LineUpButton` and `PART_LineDownButton` of each bar, in a 20-unit box. The menu
/// scroll buttons (`FluentMenuScrollViewer`) draw the same up and down chevrons.
pub(crate) const ARROW_UP: [(f32, f32); 6] = [(19.091797, 14.970703), (10.0, 5.888672), (0.908203, 14.970703), (0.029297, 14.091797), (10.0, 4.111328), (19.970703, 14.091797)];
pub(crate) const ARROW_DOWN: [(f32, f32); 6] = [(18.935547, 4.560547), (19.814453, 5.439453), (10.0, 15.253906), (0.185547, 5.439453), (1.064453, 4.560547), (10.0, 13.496094)];
const ARROW_LEFT: [(f32, f32); 6] = [(14.091797, 19.970703), (4.111328, 10.0), (14.091797, 0.029297), (14.970703, 0.908203), (5.888672, 10.0), (14.970703, 19.091797)];
const ARROW_RIGHT: [(f32, f32); 6] = [(5.029297, 19.091797), (14.111328, 10.0), (5.029297, 0.908203), (5.908203, 0.029297), (15.888672, 10.0), (5.908203, 19.970703)];
/// `ScrollBarButtonArrowIconFontSize`.
const ARROW_ICON: f32 = 8.0;

/// The glyph's points fitted into the 8px icon square (as `Viewbox` stretches the path's bounds) and centred on
/// `center`.
pub fn arrow_points(arrow: Arrow, center: (f32, f32)) -> [(f32, f32); 6] {
    let pts = match arrow {
        Arrow::Up => ARROW_UP,
        Arrow::Down => ARROW_DOWN,
        Arrow::Left => ARROW_LEFT,
        Arrow::Right => ARROW_RIGHT,
    };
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

fn paint_arrow(button: Bounds<Pixels>, arrow: Arrow, color: Hsla, window: &mut Window) {
    let c = button.center();
    let pts = arrow_points(arrow, (f32::from(c.x), f32::from(c.y))).map(|(x, y)| point(px(x), px(y)));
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
        let up = arrow_points(Arrow::Up, (8.0, 8.0));
        let xs = up.map(|p| p.0);
        let ys = up.map(|p| p.1);
        let w = xs.iter().cloned().fold(f32::MIN, f32::max) - xs.iter().cloned().fold(f32::MAX, f32::min);
        let h = ys.iter().cloned().fold(f32::MIN, f32::max) - ys.iter().cloned().fold(f32::MAX, f32::min);
        assert!((w - 8.0).abs() < 0.001 && h < 8.0, "{w} {h}");
        // The up arrow's apex is its top point, at the centre column.
        assert_eq!(up[4].0, 8.0);
        assert!(up[4].1 < 8.0);
        let down = arrow_points(Arrow::Down, (8.0, 8.0));
        assert!(down[2].1 > 8.0);
        let left = arrow_points(Arrow::Left, (8.0, 8.0));
        assert!(left[1].0 < 8.0 && left[1].1 == 8.0);
        let right = arrow_points(Arrow::Right, (8.0, 8.0));
        assert!(right[4].0 > 8.0 && right[4].1 == 8.0);
    }

    fn b(x: f32, y: f32, w: f32, h: f32) -> Bounds<Pixels> {
        Bounds::new(point(px(x), px(y)), size(px(w), px(h)))
    }

    #[test]
    fn bars_sit_on_the_right_and_bottom_edges_short_of_the_corner() {
        let viewport = b(10.0, 20.0, 300.0, 200.0);
        let tall = size(px(300.0), px(800.0));
        assert_eq!(layout(viewport, tall, true, true), [Some(b(294.0, 20.0, 16.0, 200.0)), None, None]);
        let both = size(px(900.0), px(800.0));
        assert_eq!(layout(viewport, both, true, true), [Some(b(294.0, 20.0, 16.0, 184.0)), Some(b(10.0, 204.0, 284.0, 16.0)), Some(b(294.0, 204.0, 16.0, 16.0))]);
        // A viewer without a horizontal bar never shows one.
        assert_eq!(layout(viewport, both, true, false), [Some(b(294.0, 20.0, 16.0, 200.0)), None, None]);
        assert_eq!(layout(viewport, size(px(300.0), px(200.0)), true, true), [None, None, None]);
    }

    #[test]
    fn a_horizontal_bar_measures_along_x_and_across_from_the_top() {
        let origin = point(px(10.0), px(204.0));
        assert_eq!(Orientation::Horizontal.along_across(origin, point(px(50.0), px(217.0))), (40.0, 13.0));
        assert_eq!(Orientation::Vertical.along_across(origin, point(px(50.0), px(217.0))), (13.0, 40.0));
    }
}
