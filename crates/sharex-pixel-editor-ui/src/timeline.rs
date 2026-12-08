//! The timeline (`UI/Timeline.cs`): the playback and frame buttons, the frame duration and the frame count over a grid
//! of layers (rows) and frames (columns) whose cells are the cels, with the tags and frame numbers above and the layer
//! names on the left; and the playback timer (`PixelEditorWindow.Editing`'s `StartPlayback`, `AdvancePlayback`).
//! Pressing and dragging in the grid comes with the next part of #125.

use sharex_ui::border::ScaledBorder;
use sharex_ui::tooltip::TooltipExt as _;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui::component::input::{Input, InputEvent, InputState};
use gpui::prelude::FluentBuilder;
use gpui::{
    AnyElement, AppContext, Bounds, Context, Entity, FocusHandle, Focusable, FontWeight, InteractiveElement, IntoElement, MouseButton, MouseDownEvent, MouseMoveEvent,
    ParentElement, Pixels, Point, Size, StatefulInteractiveElement, Styled, Subscription, Task, Window, canvas, div, point, px, size,
};
use sharex_icons::pixel_editor as icons;
use sharex_l10n::{pixel_editor as s, tr};
use sharex_photo_editor_ui::{chrome, controls};
use sharex_pixel_editor::layers::LayerKind;
use sharex_pixel_editor::{PixelBuffer, argb};
use sharex_theme::Rgba8;
use sharex_theme::photo_editor::colors as c;
use sharex_theme::pixel_editor::{colors as pc, metrics as pm};
use sharex_ui::hsla;

use crate::window::PixelEditorWindow;
use sharex_ui::text_undo::SetText as _;

/// The layer names' column (`HeaderWidth`), the tags' and frame numbers' rows (`TagHeight`, `NumberHeight`).
pub(crate) const HEADER_WIDTH: f32 = 176.0;
pub(crate) const TAG_HEIGHT: f32 = 16.0;
const NUMBER_HEIGHT: f32 = 20.0;
pub(crate) const TOP_HEIGHT: f32 = TAG_HEIGHT + NUMBER_HEIGHT;
/// Where dragged cels can't land (`Brushes.IndianRed`).
const INDIAN_RED: Rgba8 = Rgba8::rgb(0xCD5C5C);
/// The scroll bars' row and column (`ScrollBar` in an `Auto` row and column: Fluent's 16px, shown or not).
const BAR: f32 = 16.0;
/// The bar over the grid.
const TOP_BAR_HEIGHT: f32 = 30.0;
/// The timeline row's least height (`MinHeight = 80`).
const MIN_HEIGHT: f32 = 80.0;

const ROW_LINE: Rgba8 = Rgba8::rgb(0x1E1E1E);
const CELL_EVEN: Rgba8 = Rgba8::rgb(0x2B2B2B);
const CELL_ODD: Rgba8 = Rgba8::rgb(0x2F2F2F);
const HEADER: Rgba8 = Rgba8::rgb(0x323232);
const RANGE: Rgba8 = Rgba8::rgb(0x454545);
const CEL: Rgba8 = Rgba8::rgb(0xC8C8C8);
const EMPTY: Rgba8 = Rgba8::rgb(0x4A4A4A);
const THUMB_BACKGROUND: Rgba8 = Rgba8::rgb(0x3C3C3C);

/// How far the grid is scrolled and how far it can go, shared with its scroll bars.
#[derive(Clone, Default)]
pub(crate) struct TimelineScroll(Rc<RefCell<ScrollData>>);

#[derive(Default)]
struct ScrollData {
    /// The grid with the bars' row and column, as last laid out.
    bounds: Bounds<Pixels>,
    x: f32,
    y: f32,
    max_x: f32,
    max_y: f32,
}

impl TimelineScroll {
    /// The grid with the bars' row and column, in the window.
    pub(crate) fn bounds(&self) -> Bounds<Pixels> {
        self.0.borrow().bounds
    }

    /// The grid's size without the bars' row and column.
    pub(crate) fn grid_size(&self) -> (f32, f32) {
        let b = self.0.borrow().bounds;
        ((f32::from(b.size.width) - BAR).max(0.0), (f32::from(b.size.height) - BAR).max(0.0))
    }

    /// The horizontal scroll set, within its range.
    fn set_x(&self, x: f32) {
        let mut d = self.0.borrow_mut();
        d.x = x.clamp(0.0, d.max_x);
    }

    pub(crate) fn get(&self) -> (f32, f32) {
        let d = self.0.borrow();
        (d.x, d.y)
    }

    /// `UpdateScrollBars`: how far each bar goes, the values kept in it.
    fn set_extent(&self, max_x: f32, max_y: f32) {
        let mut d = self.0.borrow_mut();
        d.max_x = max_x.max(0.0);
        d.max_y = max_y.max(0.0);
        d.x = d.x.clamp(0.0, d.max_x);
        d.y = d.y.clamp(0.0, d.max_y);
    }

    /// `ScrollBy`.
    pub(crate) fn scroll_by(&self, dx: f32, dy: f32) {
        let mut d = self.0.borrow_mut();
        d.x = (d.x + dx).clamp(0.0, d.max_x);
        d.y = (d.y + dy).clamp(0.0, d.max_y);
    }
}

/// One of the grid's two `ScrollBar`s: the horizontal one under the grid, as wide as it, or the vertical one beside it,
/// as tall. Its thumb is the cells' part shown (`ViewportSize` over the range), so the value is scaled by the bar's
/// length over the cells' viewport.
#[derive(Clone)]
pub(crate) struct AxisHandle {
    scroll: TimelineScroll,
    vertical: bool,
}

impl AxisHandle {
    /// The bar's length, the cells' viewport along it, and how far it scrolls.
    fn axis(&self) -> (f32, f32, f32) {
        let d = self.scroll.0.borrow();
        if self.vertical {
            let len = (f32::from(d.bounds.size.height) - BAR).max(0.0);
            (len, len - TOP_HEIGHT, d.max_y)
        } else {
            let len = (f32::from(d.bounds.size.width) - BAR).max(0.0);
            (len, len - HEADER_WIDTH, d.max_x)
        }
    }

    /// Bar units per scrolled pixel.
    pub(crate) fn scale(&self) -> f32 {
        let (len, view, _) = self.axis();
        if view > 0.0 { len / view } else { 1.0 }
    }
}

impl gpui::component::scroll::ScrollbarHandle for AxisHandle {
    /// The grid with this bar's strip: the bar goes along that edge.
    fn viewport_bounds(&self) -> Bounds<Pixels> {
        let b = self.scroll.0.borrow().bounds;
        let (len, _, _) = self.axis();
        if self.vertical { Bounds::new(b.origin, size(b.size.width, px(len))) } else { Bounds::new(b.origin, size(px(len), b.size.height)) }
    }

    fn offset(&self) -> Point<Pixels> {
        let (x, y) = self.scroll.get();
        let k = self.scale();
        if self.vertical { point(px(0.0), px(-y * k)) } else { point(px(-x * k), px(0.0)) }
    }

    fn set_offset(&self, offset: Point<Pixels>) {
        let k = self.scale();
        let mut d = self.scroll.0.borrow_mut();
        if self.vertical {
            d.y = (-f32::from(offset.y) / k).clamp(0.0, d.max_y);
        } else {
            d.x = (-f32::from(offset.x) / k).clamp(0.0, d.max_x);
        }
    }

    fn content_size(&self) -> Size<Pixels> {
        let bounds = self.viewport_bounds();
        let (_, _, max) = self.axis();
        let extra = px(max * self.scale());
        if self.vertical { size(bounds.size.width, bounds.size.height + extra) } else { size(bounds.size.width + extra, bounds.size.height) }
    }
}

/// The timeline's state between frames.
#[derive(Default)]
pub(crate) struct TimelineState {
    pub(crate) scroll: TimelineScroll,
    /// The duration box (`NumericUpDown`, 1 to 65535 by 10).
    duration: Option<(Entity<InputState>, Subscription)>,
    /// Cel pictures made for the thumbnails (`_thumbs`), by buffer and size, and the history state they were made in.
    shrunk: HashMap<(usize, i32, i32), Arc<PixelBuffer>>,
    shrunk_state: Option<(u64, u64)>,
    /// Counts the prunes: a picture made after one may reuse a freed buffer's address, so it is in the GPU image's key.
    shrunk_generation: u64,
    /// `FitInfo`'s measures: the bar's buttons, the frame count and the whole top row, and whether the count shows.
    bar_width: Rc<Cell<f32>>,
    info_width: Rc<Cell<f32>>,
    top_width: Rc<Cell<f32>>,
    info_shown: Rc<Cell<bool>>,
    /// The playback timer (`_playTimer`).
    play_timer: Option<Task<()>>,
    /// A press in the grid being dragged.
    pub(crate) drag: Option<crate::timeline_input::GridDrag>,
    /// The grid's open menu and where it opened.
    pub(crate) menu: Option<(Point<Pixels>, Entity<sharex_ui::flyout::FlyoutMenu>)>,
    /// The editor's count of `GoToFrame`s as of the last scroll: a new one scrolls the active frame into view
    /// (`ScrollToFrame`).
    last_active: Option<u64>,
    /// The timeline's height while its splitter was moved, until visibility is applied again.
    pub(crate) live_height: Option<f32>,
    /// The splitter being dragged: where the press was, the height then, the most it can be, and the height to go
    /// back to on Escape.
    height_drag: Option<(f32, f32, f32, Option<f32>)>,
    pub(crate) splitter_focus: Option<FocusHandle>,
    /// The canvas area's drawn height, the splitter's budget with the timeline's own.
    pub(crate) canvas_height: Rc<Cell<f32>>,
}

/// `Thumbnail`'s size: the sprite fitted into `width` by `height`, at least 1 by 1.
pub(crate) fn thumbnail_size(sprite: (i32, i32), width: i32, height: i32) -> (i32, i32) {
    let scale = (width as f64 / sprite.0 as f64).min(height as f64 / sprite.1 as f64);
    let w = ((sprite.0 as f64 * scale).round() as i32).clamp(1, width.max(1));
    let h = ((sprite.1 as f64 * scale).round() as i32).clamp(1, height.max(1));
    (w, h)
}

/// `Shrink`: a cel scaled down for a thumbnail, each pixel the most opaque of its block so that single pixels stay
/// visible; nearest scaling when it isn't smaller or the blocks would be too big.
pub(crate) fn shrink(source: &PixelBuffer, width: i32, height: i32) -> PixelBuffer {
    let (sw, sh) = (source.width(), source.height());
    if width >= sw || height >= sh || sw as i64 * sh as i64 > width as i64 * height as i64 * 64 {
        return source.scale_nearest(width, height);
    }
    let mut result = PixelBuffer::new(width, height);
    let src = source.pixels();
    let out = result.pixels_mut();
    for y in 0..height {
        let y0 = y * sh / height;
        let y1 = ((y + 1) * sh / height).max(y0 + 1);
        for x in 0..width {
            let x0 = x * sw / width;
            let x1 = ((x + 1) * sw / width).max(x0 + 1);
            let mut best = 0u32;
            for sy in y0..y1 {
                for sx in x0..x1 {
                    let p = src[(sy * sw + sx) as usize];
                    if p >> 24 > best >> 24 {
                        best = p;
                    }
                }
            }
            out[(y * width + x) as usize] = best;
        }
    }
    result
}

/// `Timeline_Info` with the range before it (`Refresh`): "Frames a–b   n frames   t s   f fps".
pub(crate) fn info_text(frames: i32, total_ms: i32, range: (i32, i32)) -> String {
    let range_text = if range.0 != range.1 {
        format!("{}   ", tr(s::Timeline_Range).replace("{0}", &(range.0 + 1).to_string()).replace("{1}", &(range.1 + 1).to_string()))
    } else {
        String::new()
    };
    let seconds = crate::documents::format_number(total_ms as f64 / 1000.0, 2);
    let fps = crate::documents::format_number(frames as f64 * 1000.0 / total_ms.max(1) as f64, 1);
    range_text + &tr(s::Timeline_Info).replace("{0}", &frames.to_string()).replace("{1:0.##}", &seconds).replace("{2:0.#}", &fps)
}

/// The timeline splitter's drag or key moving it by `d` (down is positive): the timeline at least 80 and at most its
/// height and the canvas area's together (`GridSplitter` between the star row and the timeline's).
pub(crate) fn timeline_height(from: f32, d: f32, budget: f32) -> f32 {
    (from - d).clamp(MIN_HEIGHT, budget.max(MIN_HEIGHT))
}

/// A cel's picture in the grid.
struct Thumb {
    image: Arc<gpui::RenderImage>,
    size: (f32, f32),
}

impl PixelEditorWindow {
    /// `TogglePlayback` (`frame.play`).
    pub(crate) fn toggle_playback(&mut self, cx: &mut Context<Self>) {
        if self.editor.is_playing() {
            self.editor.stop_playback();
            self.timeline.play_timer = None;
        } else if let Some(ms) = self.editor.start_playback() {
            self.schedule_playback(ms, cx);
        }
        cx.notify();
    }

    /// The timer's next tick after `ms` (`_playTimer.Interval`): the next frame of the sequence.
    fn schedule_playback(&mut self, ms: u64, cx: &mut Context<Self>) {
        self.timeline.play_timer = Some(cx.spawn(async move |v, cx| {
            cx.background_executor().timer(Duration::from_millis(ms)).await;
            let _ = v.update(cx, |v, cx| {
                v.timeline.play_timer = None;
                if let Some(next) = v.editor.advance_playback() {
                    v.schedule_playback(next, cx);
                }
                cx.notify();
            });
        }));
    }

    /// Whether the duration box has the keyboard (`IsTextInput`).
    pub(crate) fn typing_duration(&self, window: &Window, cx: &gpui::App) -> bool {
        self.timeline.duration.as_ref().is_some_and(|(state, _)| state.read(cx).focus_handle(cx).is_focused(window))
    }

    /// The duration box's spin (Up and Down while it has the keyboard): by 10, within 1 to 65535, from the typed
    /// number when it is one in the range, else from the box's value (the active frame's duration, as Avalonia keeps
    /// the last valid `Value`); an empty box goes to the minimum going up and the maximum going down.
    pub(crate) fn spin_duration(&mut self, up: bool, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if !self.typing_duration(window, cx) {
            return false;
        }
        let Some((state, _)) = self.timeline.duration.as_ref() else { return false };
        let state = state.clone();
        let text = state.read(cx).value().trim().to_string();
        let current = text.parse::<f64>().ok().filter(|v| (1.0..=65535.0).contains(v)).map(|v| v.trunc() as i64).or_else(|| {
            if text.is_empty() {
                None
            } else {
                self.editor.sprite().map(|s| s.frames[s.active_frame() as usize].duration as i64)
            }
        });
        let next = match current {
            Some(v) => (v + if up { 10 } else { -10 }).clamp(1, 65535) as i32,
            None => if up { 1 } else { 65535 },
        };
        state.set_text(next.to_string(), window, cx);
        self.set_frame_duration(next, cx);
        true
    }

    /// `SetFrameDuration` for the selected frames.
    fn set_frame_duration(&mut self, duration: i32, cx: &mut Context<Self>) {
        let Some(sprite) = self.editor.sprite() else { return };
        let (from, to) = (sprite.range_from(), sprite.range_to());
        sharex_pixel_editor::commands::set_frame_duration(&mut self.editor, from, to, duration);
        cx.notify();
    }

    /// The duration box, made once, its text brought up to the active frame's duration while it isn't typed in.
    fn sync_duration(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Entity<InputState> {
        let value = self.editor.sprite().map(|s| s.frames[s.active_frame() as usize].duration);
        if self.timeline.duration.is_none() {
            let state = cx.new(|cx| InputState::new(window, cx).default_value(value.map(|v| v.to_string()).unwrap_or_default()));
            // `NumericUpDown`: leaving it or Enter writes its text back, which clears its undo steps.
            sharex_ui::text_undo::number_box(&state, cx);
            // `ValueChanged`: text that is a number in the range sets the selected frames' duration at once.
            let subscription = cx.subscribe_in(&state, window, |v, state, e: &InputEvent, _, cx| match e {
                InputEvent::Change => {
                    if let Ok(n) = state.read(cx).value().trim().parse::<f64>()
                        && (1.0..=65535.0).contains(&n)
                    {
                        v.set_frame_duration(n.trunc() as i32, cx);
                    }
                }
                InputEvent::Blur => cx.notify(),
                _ => {}
            });
            self.timeline.duration = Some((state, subscription));
        }
        let state = self.timeline.duration.as_ref().map(|(s, _)| s.clone()).expect("made");
        let typing = state.read(cx).focus_handle(cx).is_focused(window);
        let shown = state.read(cx).value().trim().parse::<f64>().ok().map(|n| n.trunc() as i32);
        if !typing && value.is_some() && shown != value {
            state.set_text(value.map(|v| v.to_string()).unwrap_or_default(), window, cx);
        }
        state
    }

    /// The timeline: the bar over the grid and its scroll bars (`Timeline`, on `Ui.Deep`).
    pub(crate) fn timeline(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        if !self.editor.is_playing() {
            self.timeline.play_timer = None;
        }
        let top = self.timeline_bar(window, cx);
        let grid = self.timeline_grid(window, cx);
        let menu = self.timeline.menu.clone();
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(hsla(c::DEEP))
            .child(top)
            .child(grid)
            .when_some(menu, |d, (at, menu)| {
                d.child(div().absolute().top_0().left_0().child(sharex_ui::dismiss::popup(gpui::anchored().position(at).snap_to_window_with_margin(px(4.0)).child(menu)).with_priority(4)))
            })
            .into_any_element()
    }

    /// The 30px bar on the chrome colour: the buttons, then the frame count on the right while there is room for it.
    fn timeline_bar(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let settings = &self.editor.settings;
        let playing = self.editor.is_playing();
        let button = |id: &'static str, key: &'static str, command: &'static str, checked: bool, cx: &mut Context<Self>| {
            let text = crate::commands::get(command).map(|c| c.text().replace("...", "")).unwrap_or_else(|| command.to_owned());
            let tip = match crate::commands::gesture_of(command, settings) {
                Some(g) => format!("{text} ({g})"),
                None => text,
            };
            controls::icon_button(id, tip.clone(), key, 16.0, (28.0, 26.0), checked)
                .tip_styled(tip, chrome::tooltip_style())
                .on_click(cx.listener(move |v, _, window, cx| v.execute(command, window, cx)))
                .into_any_element()
        };
        let mut items: Vec<AnyElement> = vec![
            button("px-tl-first", icons::FRAME_FIRST, "frame.first", false, cx),
            button("px-tl-previous", icons::FRAME_PREVIOUS, "frame.previous", false, cx),
            button("px-tl-play", if playing { icons::PAUSE } else { icons::PLAY }, "frame.play", false, cx),
            button("px-tl-next", icons::FRAME_NEXT, "frame.next", false, cx),
            button("px-tl-last", icons::FRAME_LAST, "frame.last", false, cx),
            controls::vsep().into_any_element(),
            button("px-tl-new", icons::NEW_FRAME, "frame.new", false, cx),
            button("px-tl-new-empty", icons::NEW_EMPTY_FRAME, "frame.newEmpty", false, cx),
            button("px-tl-delete", icons::TRASH, "frame.delete", false, cx),
            button("px-tl-tag", icons::TAG, "frame.newTag", false, cx),
            controls::vsep().into_any_element(),
            button("px-tl-onion", icons::ONION_SKIN, "frame.onionSkin", settings.onion_skin, cx),
            button("px-tl-loop", icons::LOOP, "frame.loop", settings.loop_playback, cx),
            button("px-tl-play-tag", icons::PLAY_TAG, "frame.playTagOnly", settings.play_tag_only, cx),
            button("px-tl-thumbs", icons::THUMBNAILS, "view.timelineThumbnails", settings.timeline_thumbnails, cx),
            controls::vsep().into_any_element(),
        ];
        let duration = self.sync_duration(window, cx);
        let frame = controls::field(&duration.read(cx).focus_handle(cx), window, cx);
        items.push(div().ml(px(2.0)).mr(px(5.0)).whitespace_nowrap().child(tr(s::Timeline_Duration)).into_any_element());
        items.push(
            frame
                .id("px-tl-duration")
                .flex_none()
                .w(px(56.0))
                .h(px(22.0))
                .overflow_hidden()
                .tip_styled(tr(s::Timeline_Duration_Tip), chrome::tooltip_style())
                .on_scroll(cx.listener(|v, e: &gpui::ScrollEvent, window, cx| {
                    let (_, dy) = sharex_ui::wheel::notches(e.delta, e.modifiers.shift);
                    if dy != 0.0 && v.spin_duration(dy > 0.0, window, cx) {
                        cx.stop_propagation();
                    }
                }))
                .child(sharex_ui::text_menu::input(
                    sharex_ui::a11y::text_input(Input::new(&duration).appearance(false).px_0().h(px(20.0)).text_size(px(12.0)), tr(s::Timeline_Duration)),
                    &duration,
                ))
                .into_any_element(),
        );
        items.push(div().mx(px(4.0)).text_color(hsla(c::TEXT_DIM)).child("ms").into_any_element());
        let info = self.editor.sprite().map(|sprite| info_text(sprite.frame_count(), sprite.total_duration(), (sprite.range_from(), sprite.range_to()))).unwrap_or_default();
        // `FitInfo`: the count shows while the row has room for the buttons and it; once hidden, only with 160 to spare.
        let (bar_width, info_width, top_width, shown) = (self.timeline.bar_width.clone(), self.timeline.info_width.clone(), self.timeline.top_width.clone(), self.timeline.info_shown.clone());
        let fits = {
            // `bar.Margin` (4 each side) and the count's `Margin(8, 0)` in its `DesiredSize`.
            let needed = bar_width.get() + 8.0;
            let width = top_width.get();
            width >= needed + info_width.get() + 16.0 + 4.0 || !shown.get() && width >= needed + 160.0
        };
        if fits != shown.get() {
            shown.set(fits);
            window.on_next_frame(|window, _| window.refresh());
        }
        let measure = |cell: Rc<Cell<f32>>| {
            canvas(
                move |b, window, _| {
                    let w = f32::from(b.size.width);
                    if cell.replace(w) != w {
                        window.on_next_frame(|window, _| window.refresh());
                    }
                },
                |_, _, _, _| {},
            )
            .absolute()
            .inset_0()
        };
        let bar = div()
            .flex_1()
            .min_w_0()
            .overflow_hidden()
            .flex()
            .child(div().relative().flex_none().mx(px(4.0)).flex().items_center().gap(px(1.0)).children(items).child(measure(bar_width.clone())));
        let info = div()
            .relative()
            // A pixel lower, where Avalonia's centred text lands (measured at 100%).
            .top(px(1.0))
            .flex_none()
            .mx(px(8.0))
            .text_size(px(11.0))
            .text_color(hsla(c::TEXT_DIM))
            .whitespace_nowrap()
            .child(info)
            .child(measure(info_width.clone()))
            .when(!fits, |d| d.invisible().absolute());
        div()
            .relative()
            .flex_none()
            .h(px(TOP_BAR_HEIGHT))
            .bg(hsla(c::CHROME))
            .flex()
            .items_center()
            .child(measure(top_width))
            .child(bar)
            .child(info)
            .into_any_element()
    }

    /// `TimelineGrid.Render`: the cels, the frame numbers and tags, the layer names and the corner, over the bars' row
    /// and column, with the wheel scrolling it.
    fn timeline_grid(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let scroll = self.timeline.scroll.clone();
        let bounds = scroll.0.borrow().bounds;
        let (gw, gh) = ((f32::from(bounds.size.width) - BAR).max(0.0), (f32::from(bounds.size.height) - BAR).max(0.0));
        let cell = self.editor.settings.timeline_cell_size as f32;
        let mut cels: Vec<AnyElement> = Vec::new();
        let mut header: Vec<AnyElement> = Vec::new();
        let mut names: Vec<AnyElement> = Vec::new();
        let theme = sharex_ui::Theme::get(cx);
        let palette = sharex_theme::photo_editor::palette(&theme.palette);
        let (accent_border, accent) = (palette.accent_border, palette.accent);
        let scale = window.scale_factor();
        if let Some(sprite) = self.editor.sprite() {
            let rows: Vec<_> = sprite.root().rows(false).iter().map(|l| l.id).collect();
            let frames = sprite.frame_count();
            // `UpdateScrollBars`.
            scroll.set_extent(frames as f32 * cell - (gw - HEADER_WIDTH).max(0.0), rows.len() as f32 * cell - (gh - TOP_HEIGHT).max(0.0));
            // `GoToFrame` scrolls the frame it goes to into view, once the grid has been laid out.
            let goes = self.editor.frame_goes();
            if self.timeline.last_active != Some(goes) && gw > 0.0 {
                self.timeline.last_active = Some(goes);
                let (x, _) = scroll.get();
                let max = scroll.0.borrow().max_x;
                scroll.set_x(crate::timeline_input::scroll_to_frame(x, max, sprite.active_frame(), cell, gw - HEADER_WIDTH));
            }
            let (sx, sy) = scroll.get();
            let first = ((sx / cell) as i32).max(0);
            let last = (((sx + gw - HEADER_WIDTH) / cell) as i32).min(frames - 1);
            let shown = self.editor.view().map_or(sprite.active_frame(), |v| v.shown_frame());
            let playing = self.editor.is_playing();
            let thumbnails = self.editor.settings.timeline_thumbnails && cell >= 18.0;
            let (from, to, active_frame, active_layer) = (sprite.range_from(), sprite.range_to(), sprite.active_frame(), sprite.active_layer());
            // `PruneThumbnails`: the pictures go once the sprite or its history state changes, or there are 2000.
            let state = (self.editor.view().map_or(0, |v| v.id()), crate::thumbs::key_of(&(sprite.version(), sprite.history().revision())));
            if thumbnails && (self.timeline.shrunk_state != Some(state) || self.timeline.shrunk.len() >= 2000) {
                self.timeline.shrunk.clear();
                self.timeline.shrunk_state = Some(state);
                self.timeline.shrunk_generation += 1;
            } else if !thumbnails && !self.timeline.shrunk.is_empty() {
                // No thumbnails drawn: their pictures go.
                self.timeline.shrunk.clear();
                self.timeline.shrunk_state = None;
                self.timeline.shrunk_generation += 1;
            }
            let picture_key = crate::thumbs::key_of(&(state, self.timeline.shrunk_generation));
            let sprite = self.editor.sprite().expect("a sprite");
            for (r, &id) in rows.iter().enumerate() {
                let y = r as f32 * cell - sy;
                if y + cell < 0.0 || y > gh - TOP_HEIGHT {
                    continue;
                }
                let Some(layer) = sprite.find_layer(id) else { continue };
                let active_row = active_layer == Some(id);
                let visible = sprite.is_effectively_visible(id);
                let middle = (cell - 1.0) / 2.0;
                for f in first..=last {
                    let x = f as f32 * cell - sx;
                    let in_range = f >= from && f <= to;
                    let fill = if active_row && in_range { RANGE } else if f % 2 == 0 { CELL_EVEN } else { CELL_ODD };
                    let mut cell_el = div().absolute().left(px(x)).top(px(y)).size(px(cell - 1.0)).bg(hsla(fill));
                    let mut marks: Vec<AnyElement> = Vec::new();
                    match &layer.kind {
                        LayerKind::Pixel(pixels) => match pixels.cels.get(f as usize).and_then(|c| c.as_ref()) {
                            None => marks.push(ring(middle, middle, 3.0, 1.0, EMPTY)),
                            Some(c) => {
                                let image = c.image;
                                let link_previous = f > 0 && pixels.cels.get(f as usize - 1).and_then(|p| p.as_ref()).is_some_and(|p| p.image == image);
                                let link_next = pixels.cels.get(f as usize + 1).and_then(|p| p.as_ref()).is_some_and(|p| p.image == image);
                                if thumbnails {
                                    // A picture of the cel; linked cels are joined by a bar under their pictures.
                                    let side = (cell - 7.0).max(0.0);
                                    marks.push(div().absolute().left(px(3.0)).top(px(3.0)).size(px(side)).bg(hsla(THUMB_BACKGROUND)).into_any_element());
                                    if let Some(buffer) = sprite.get_buffer(id, f).cloned()
                                        && let Some(thumb) = timeline_thumb(&mut self.timeline.shrunk, &mut self.thumbs, &buffer, (sprite.width(), sprite.height()), side as i32, scale, picture_key)
                                    {
                                        let (tw, th) = thumb.size;
                                        marks.push(
                                            gpui::img(gpui::ImageSource::Render(thumb.image))
                                                .absolute()
                                                .left(px(3.0 + (side - tw) / 2.0))
                                                .top(px(3.0 + (side - th) / 2.0))
                                                .w(px(tw))
                                                .h(px(th))
                                                .opacity(if visible { 1.0 } else { 0.4 })
                                                .into_any_element(),
                                        );
                                    }
                                    let bottom = cell - 3.0;
                                    if link_previous {
                                        marks.push(bar_rect(-1.0, bottom, cell / 2.0 + 1.0, 2.0, CEL));
                                    }
                                    if link_next {
                                        marks.push(bar_rect(middle, bottom, cell / 2.0, 2.0, CEL));
                                    }
                                } else {
                                    // Linked cels are joined by a line through their dots.
                                    let dot = if visible { CEL } else { EMPTY };
                                    if link_previous {
                                        marks.push(bar_rect(-1.0, middle - 1.0, cell / 2.0 + 1.0, 2.0, dot));
                                    }
                                    if link_next {
                                        marks.push(bar_rect(middle, middle - 1.0, cell / 2.0, 2.0, dot));
                                    }
                                    marks.push(div().absolute().left(px(middle - 4.5)).top(px(middle - 4.5)).size(px(9.0)).rounded_full().bg(hsla(dot)).into_any_element());
                                }
                            }
                        },
                        LayerKind::Group(_) => marks.push(bar_rect(3.0, middle - 0.5, cell - 7.0, 1.0, EMPTY)),
                    }
                    if active_row && f == active_frame {
                        marks.push(div().absolute().inset_0().scaled_border(2.0).border_color(hsla(accent_border)).into_any_element());
                    }
                    cell_el = cell_el.children(marks);
                    cels.push(cell_el.into_any_element());
                }
                // The layer's name row: visibility (a dot when shown, a ring when hidden), the padlock, the name.
                let is_active = active_row;
                let mut row = div().absolute().left_0().top(px(y)).w(px(HEADER_WIDTH - 1.0)).h(px(cell - 1.0)).bg(hsla(if is_active { c::ROW_SELECTED } else { HEADER }));
                let mut parts: Vec<AnyElement> = Vec::new();
                if layer.visible {
                    parts.push(div().absolute().left(px(7.5)).top(px(middle - 3.5)).size(px(7.0)).rounded_full().bg(hsla(c::TEXT)).into_any_element());
                } else {
                    parts.push(ring(11.0, middle, 4.0, 1.0, EMPTY));
                }
                if layer.locked {
                    parts.push(bar_rect(24.0, middle - 1.0, 8.0, 6.0, c::TEXT));
                    parts.push(div().absolute().left(px(28.0 - 3.0)).top(px(middle - 1.5 - 3.7)).w(px(6.0)).h(px(7.4)).rounded_full().border(px(1.4)).border_color(hsla(c::TEXT)).into_any_element());
                } else {
                    parts.push(div().absolute().left(px(24.0)).top(px(middle - 1.0)).w(px(8.0)).h(px(6.0)).scaled_border(1.0).border_color(hsla(EMPTY)).into_any_element());
                }
                let indent = 42.0 + sprite.depth(id) as f32 * 10.0;
                let label = match &layer.kind {
                    LayerKind::Group(g) => format!("{}{}", if g.collapsed { "\u{25B8} " } else { "\u{25BE} " }, layer.name),
                    LayerKind::Pixel(_) => layer.name.clone(),
                };
                let color = if is_active { c::WHITE } else if visible { c::TEXT } else { pc::DIM_BRUSH };
                parts.push(
                    div()
                        .absolute()
                        .left(px(indent))
                        .top_0()
                        .w(px((HEADER_WIDTH - indent - 6.0).max(0.0)))
                        // Centred on the row's middle, `(cell - 1) / 2`.
                        .h(px(cell - 1.0))
                        .overflow_hidden()
                        .flex()
                        .items_center()
                        .whitespace_nowrap()
                        .text_size(px(12.0))
                        .text_color(hsla(color))
                        .child(label)
                        .into_any_element(),
                );
                row = row.children(parts);
                names.push(row.into_any_element());
            }
            // Where dragged cels will land.
            if let Some(drag) = self.timeline.drag.filter(|d| d.mode == crate::timeline_input::DragMode::Cels && d.moved && d.drop_row >= 0) {
                let count = (to - from + 1) as f32;
                let (x, y) = (drag.drop_frame as f32 * cell - sx, drag.drop_row as f32 * cell - sy);
                let valid = rows.get(drag.drop_row as usize).is_some_and(|&l| sprite.pixel_layer(l).is_some());
                cels.push(
                    div()
                        .absolute()
                        .left(px(x))
                        .top(px(y))
                        .w(px(count * cell - 1.0))
                        .h(px(cell - 1.0))
                        .bg(hsla(accent).opacity(0.25))
                        .scaled_border(2.0)
                        .border_color(hsla(if valid { accent_border } else { INDIAN_RED }))
                        .into_any_element(),
                );
            }
            // The playhead while the animation runs.
            if playing {
                let x = shown as f32 * cell - sx;
                cels.push(div().absolute().left(px(x)).top_0().w(px(cell - 1.0)).h(px(gh)).bg(hsla(accent).opacity(0.25)).into_any_element());
            }
            // The frame numbers, the selected frames and the playing one behind them.
            for f in first..=last {
                let x = f as f32 * cell - sx;
                let active = f == active_frame;
                if f >= from && f <= to {
                    header.push(div().absolute().left(px(x)).top(px(TAG_HEIGHT)).w(px(cell - 1.0)).h(px(NUMBER_HEIGHT - 1.0)).bg(hsla(if active { accent_border } else { RANGE })).into_any_element());
                }
                if playing && f == shown {
                    header.push(div().absolute().left(px(x)).top(px(TAG_HEIGHT)).w(px(cell - 1.0)).h(px(NUMBER_HEIGHT - 1.0)).bg(hsla(accent).opacity(0.5)).into_any_element());
                }
                header.push(
                    div()
                        .absolute()
                        .left(px(x))
                        // Avalonia's text lands a pixel lower than GPUI's centring puts it (measured at 100%).
                        .top(px(TAG_HEIGHT + 1.0))
                        .w(px(cell - 1.0))
                        .h(px(NUMBER_HEIGHT))
                        .flex()
                        .items_center()
                        .justify_center()
                        .whitespace_nowrap()
                        .text_size(px(11.0))
                        .text_color(hsla(if active { c::WHITE } else { pc::DIM_BRUSH }))
                        .when(active, |d| d.font_weight(FontWeight::SEMIBOLD))
                        .child((f + 1).to_string())
                        .into_any_element(),
                );
            }
            // The tags: a band over their frames in their colour, the name in black or white for contrast.
            for tag in &sprite.tags {
                let x0 = tag.from as f32 * cell - sx;
                let x1 = (tag.to + 1) as f32 * cell - sx - 1.0;
                let width = (x1 - x0).max(4.0);
                let text = if argb::luma(tag.color) > 150 { Rgba8::rgb(0x000000) } else { c::WHITE };
                let a = (tag.color >> 24) as u8;
                let color = Rgba8 { r: (tag.color >> 16) as u8, g: (tag.color >> 8) as u8, b: tag.color as u8, a };
                header.push(
                    div()
                        .absolute()
                        .left(px(x0))
                        .top(px(2.0))
                        .w(px(width))
                        .h(px(TAG_HEIGHT - 3.0))
                        .rounded(px(2.0))
                        .bg(hsla(color))
                        .overflow_hidden()
                        .child(
                            div()
                                .absolute()
                                .left(px(x0.max(0.0) - x0 + 4.0))
                                .top_0()
                                .bottom_0()
                                .flex()
                                .items_center()
                                .whitespace_nowrap()
                                .text_size(px(10.0))
                                .text_color(hsla(text))
                                .child(tag.name.clone()),
                        )
                        .into_any_element(),
                );
            }
        }
        let frames_drop = self.timeline.drag.filter(|d| d.mode == crate::timeline_input::DragMode::Frames && d.moved).and_then(|d| {
            let x = HEADER_WIDTH + d.drop_frame as f32 * cell - self.timeline.scroll.get().0 - 1.0;
            (x >= HEADER_WIDTH - 2.0).then_some(x)
        });
        let area = |left: f32, top: f32, w: f32, h: f32| div().absolute().left(px(left)).top(px(top)).w(px(w.max(0.0))).h(px(h.max(0.0))).overflow_hidden();
        let grid = div()
            .absolute()
            .left_0()
            .top_0()
            .w(px(gw))
            .h(px(gh))
            .overflow_hidden()
            .bg(hsla(c::DEEP))
            .when(self.editor.sprite().is_some(), |d| {
                d.child(area(HEADER_WIDTH, TOP_HEIGHT, gw - HEADER_WIDTH, gh - TOP_HEIGHT).children(cels))
                    .child(area(HEADER_WIDTH, 0.0, gw - HEADER_WIDTH, TOP_HEIGHT).bg(hsla(HEADER)).children(header))
                    .child(area(0.0, TOP_HEIGHT, HEADER_WIDTH, gh - TOP_HEIGHT).children(names))
                    .child(
                        div()
                            .absolute()
                            .left_0()
                            .top_0()
                            .w(px(HEADER_WIDTH - 1.0))
                            .h(px(TOP_HEIGHT))
                            .bg(hsla(HEADER))
                            .child(div().absolute().left(px(10.0)).top(px(TAG_HEIGHT + 1.0)).h(px(NUMBER_HEIGHT)).flex().items_center().text_size(px(11.0)).text_color(hsla(pc::DIM_BRUSH)).child(tr(s::Timeline_Layers))),
                    )
                    .child(bar_rect(HEADER_WIDTH - 1.0, 0.0, 1.0, gh, ROW_LINE))
                    .child(bar_rect(0.0, TOP_HEIGHT - 1.0, gw, 1.0, ROW_LINE))
            })
            // Where dragged frames will be inserted.
            .children(frames_drop.map(|x| bar_rect(x - 1.0, TAG_HEIGHT, 3.0, gh - TAG_HEIGHT, accent_border)))
            .on_any_mouse_down(cx.listener(|v, e: &MouseDownEvent, window, cx| {
                cx.stop_propagation();
                v.timeline.menu = None;
                v.grid_press(e, window, cx);
            }));
        let store = scroll.clone();
        div()
            .id("px-timeline-grid")
            .relative()
            .flex_1()
            .min_h_0()
            .overflow_hidden()
            .child(
                canvas(
                    move |b, window, _| {
                        let changed = store.0.borrow().bounds != b;
                        store.0.borrow_mut().bounds = b;
                        if changed {
                            window.on_next_frame(|window, _| window.refresh());
                        }
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .inset_0(),
            )
            .child(grid)
            // `OnPointerWheelChanged`: Shift scrolls sideways by two cells a notch; otherwise up and down by a cell
            // and sideways by two.
            .on_scroll(cx.listener(move |v, e: &gpui::ScrollEvent, _, cx| {
                let (dx, dy) = sharex_ui::wheel::notches(e.delta, e.modifiers.shift);
                let cell = v.editor.settings.timeline_cell_size as f32;
                if e.modifiers.shift {
                    v.timeline.scroll.scroll_by(-dy as f32 * cell * 2.0, 0.0);
                } else {
                    v.timeline.scroll.scroll_by(-dx as f32 * cell * 2.0, -dy as f32 * cell);
                }
                cx.stop_propagation();
                cx.notify();
            }))
            // `SmallChange` a cell, `LargeChange` the viewport less a cell, at least a cell, in each bar's units. The
            // wheel is the grid's own (above), so the bars leave it alone.
            .child({
                let h = AxisHandle { scroll: scroll.clone(), vertical: false };
                let (k, view) = (h.scale(), (gw - HEADER_WIDTH).max(0.0));
                sharex_ui::scroll_bar::both(&h).steps(cell * k, cell.max(view - cell) * k).own_wheel().id("px-timeline-hbar")
            })
            .child({
                let v = AxisHandle { scroll: scroll.clone(), vertical: true };
                let (k, view) = (v.scale(), (gh - TOP_HEIGHT).max(0.0));
                sharex_ui::scroll_bar::both(&v).steps(cell * k, cell.max(view - cell) * k).own_wheel().id("px-timeline-vbar")
            })
            // A press dragging follows the pointer anywhere until its button comes up (`Pointer.Capture`). The
            // listeners are there whenever the grid is, so a release in the same frame as its press isn't missed.
            .child({
                let view = cx.entity().downgrade();
                let moving = self.timeline.drag.is_some_and(|d| d.moved && d.mode != crate::timeline_input::DragMode::Range);
                canvas(
                    |_, _, _| (),
                    move |_, _, window, _| {
                        if moving {
                            window.set_window_cursor_style(sharex_ui::cursor::size_all());
                        }
                        let move_view = view.clone();
                        window.on_mouse_event(move |e: &MouseMoveEvent, phase, _, cx| {
                            if phase != gpui::DispatchPhase::Bubble {
                                return;
                            }
                            let _ = move_view.update(cx, |v, cx| {
                                let Some(drag) = v.timeline.drag else { return };
                                if e.pressed_button != Some(drag.button) {
                                    v.grid_drag_lost(cx);
                                } else {
                                    v.grid_drag_move(e.position, cx);
                                }
                            });
                        });
                        let up_view = view.clone();
                        window.on_mouse_event(move |e: &gpui::MouseUpEvent, phase, _, cx| {
                            if phase != gpui::DispatchPhase::Bubble {
                                return;
                            }
                            let _ = up_view.update(cx, |v, cx| {
                                if v.timeline.drag.is_some_and(|d| d.button == e.button) {
                                    v.grid_release(sharex_photo_editor_ui::commands::ctrl_held(&e.modifiers), cx);
                                }
                            });
                        });
                    },
                )
                .absolute()
                .size_0()
            })
            .into_any_element()
    }

    /// The splitter over the timeline (`_timelineSplitter`, 6px): a drag, or Up and Down by 10, set the timeline's
    /// height, at least 80 and at most its height and the canvas area's together; Escape during a drag puts it back.
    pub(crate) fn timeline_splitter(&mut self, height: f32, cx: &mut Context<Self>) -> AnyElement {
        let dragging = self.timeline.height_drag.is_some();
        let focus = self.timeline.splitter_focus.get_or_insert_with(|| cx.focus_handle().tab_stop(true)).clone();
        let to_focus = focus.clone();
        let canvas_height = self.timeline.canvas_height.clone();
        let key_canvas = canvas_height.clone();
        div()
            .id("px-timeline-splitter")
            .track_focus(&focus)
            .flex_none()
            .h(px(pm::SPLITTER_SIZE))
            .bg(hsla(c::GUTTER))
            .cursor(gpui::CursorStyle::ResizeRow)
            .on_mouse_down(MouseButton::Left, cx.listener(move |v, e: &MouseDownEvent, window, cx| {
                cx.stop_propagation();
                window.focus(&to_focus, cx);
                v.timeline.height_drag = Some((f32::from(e.position.y), height, height + canvas_height.get(), v.timeline.live_height));
                cx.notify();
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(|v, _, _, cx| {
                v.timeline.height_drag = None;
                cx.notify();
            }))
            .on_mouse_up_out(MouseButton::Left, cx.listener(|v, _, _, cx| {
                v.timeline.height_drag = None;
                cx.notify();
            }))
            .on_key_down(cx.listener(move |v, e: &gpui::KeyDownEvent, _, cx| {
                match e.keystroke.key.as_str() {
                    "escape" if v.timeline.height_drag.is_some() => {
                        if let Some((_, _, _, before)) = v.timeline.height_drag.take() {
                            v.timeline.live_height = before;
                        }
                    }
                    "up" | "down" if v.timeline.height_drag.is_none() => {
                        let d = if e.keystroke.key == "up" { -10.0 } else { 10.0 };
                        v.timeline.live_height = Some(timeline_height(height, d, height + key_canvas.get()));
                    }
                    _ => return,
                }
                cx.stop_propagation();
                cx.notify();
            }))
            .when(dragging, |d| {
                let view = cx.entity().downgrade();
                d.child(
                    canvas(
                        |_, _, _| (),
                        move |_, _, window, _| {
                            let view = view.clone();
                            window.on_mouse_event(move |e: &MouseMoveEvent, phase, _, cx| {
                                if phase != gpui::DispatchPhase::Bubble {
                                    return;
                                }
                                let _ = view.update(cx, |v, cx| {
                                    let Some((start, from, budget, _)) = v.timeline.height_drag else { return };
                                    if e.pressed_button != Some(MouseButton::Left) {
                                        v.timeline.height_drag = None;
                                    } else {
                                        v.timeline.live_height = Some(timeline_height(from, f32::from(e.position.y) - start, budget));
                                    }
                                    cx.notify();
                                });
                            });
                        },
                    )
                    .absolute()
                    .size_0(),
                )
            })
            .into_any_element()
    }

    /// The timeline hides: its splitter's drag ends where it got to, a drag in the grid without its drop, and its menu
    /// closes.
    pub(crate) fn timeline_hidden(&mut self) {
        self.timeline.height_drag = None;
        self.timeline.drag = None;
        self.timeline.menu = None;
    }
}

/// `Thumbnail`: the cel's picture fitted into a `side` square, made once per buffer and history state.
fn timeline_thumb(
    shrunk: &mut HashMap<(usize, i32, i32), Arc<PixelBuffer>>,
    thumbs: &mut crate::thumbs::Thumbs,
    buffer: &Arc<PixelBuffer>,
    sprite: (i32, i32),
    side: i32,
    scale: f32,
    version: u64,
) -> Option<Thumb> {
    if side <= 0 {
        return None;
    }
    let (w, h) = thumbnail_size(sprite, side, side);
    let key = (Arc::as_ptr(buffer) as usize, w, h);
    let picture = shrunk.entry(key).or_insert_with(|| Arc::new(shrink(buffer, w, h))).clone();
    let image = thumbs.get(&picture, w as f32, h as f32, scale, version)?;
    Some(Thumb { image, size: (w as f32, h as f32) })
}

/// A filled rectangle at a place in its parent.
fn bar_rect(x: f32, y: f32, w: f32, h: f32, color: Rgba8) -> AnyElement {
    div().absolute().left(px(x)).top(px(y)).w(px(w.max(0.0))).h(px(h.max(0.0))).bg(hsla(color)).into_any_element()
}

/// A ring of outer radius `r` and `width` about (`cx`, `cy`) (`DrawEllipse` with a pen and no fill).
fn ring(cx: f32, cy: f32, r: f32, width: f32, color: Rgba8) -> AnyElement {
    div().absolute().left(px(cx - r)).top(px(cy - r)).size(px(r * 2.0)).rounded_full().border(px(width)).border_color(hsla(color)).into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thumbnails_fit_the_box_and_keep_single_pixels() {
        assert_eq!(thumbnail_size((64, 32), 17, 17), (17, 9));
        assert_eq!(thumbnail_size((1, 400), 17, 17), (1, 17));
        // A 4x4 cel with one opaque pixel shrunk to 2x2: the block with it takes it.
        let mut cel = PixelBuffer::new(4, 4);
        cel.pixels_mut()[5] = 0xFF11_2233;
        let small = shrink(&cel, 2, 2);
        assert_eq!(small.pixels(), &[0xFF11_2233, 0, 0, 0]);
        // Not smaller: nearest.
        assert_eq!(shrink(&cel, 8, 8).width(), 8);
    }

    #[test]
    fn the_info_names_the_range_frames_seconds_and_rate() {
        assert_eq!(info_text(1, 100, (0, 0)), "1 frames   0.1 s   10 fps");
        assert_eq!(info_text(3, 250, (0, 2)), "Frames 1\u{2013}3   3 frames   0.25 s   12 fps");
        assert_eq!(info_text(7, 1000, (2, 2)), "7 frames   1 s   7 fps");
    }

    #[test]
    fn the_splitter_keeps_the_timeline_between_80_and_its_budget() {
        assert_eq!(timeline_height(196.0, -50.0, 600.0), 246.0);
        assert_eq!(timeline_height(196.0, 200.0, 600.0), 80.0);
        assert_eq!(timeline_height(196.0, -1000.0, 600.0), 600.0);
    }

    #[test]
    fn a_bars_thumb_is_the_cells_part_shown() {
        use gpui::component::scroll::ScrollbarHandle;
        let s = TimelineScroll::default();
        // A grid 576 wide with the bars' 16: the bar is 576 long, the cells' viewport 400; 600 more to scroll.
        s.0.borrow_mut().bounds = Bounds::new(point(px(0.0), px(0.0)), size(px(592.0), px(216.0)));
        s.set_extent(600.0, 0.0);
        let h = AxisHandle { scroll: s.clone(), vertical: false };
        assert_eq!(f32::from(h.viewport_bounds().size.width), 576.0);
        // 576 over 576 + 600 * 576/400: the same as 400 over 1000.
        let content = f32::from(h.content_size().width);
        assert!((576.0 / content - 0.4).abs() < 1e-6);
        h.set_offset(point(px(-144.0), px(0.0)));
        assert!((s.get().0 - 100.0).abs() < 1e-3);
        assert!((f32::from(h.offset().x) + 144.0).abs() < 1e-3);
    }

    #[test]
    fn the_scroll_stays_within_its_extent() {
        let s = TimelineScroll::default();
        s.set_extent(100.0, -5.0);
        s.scroll_by(150.0, 20.0);
        assert_eq!(s.get(), (100.0, 0.0));
        s.set_extent(40.0, 0.0);
        assert_eq!(s.get(), (40.0, 0.0));
    }
}
