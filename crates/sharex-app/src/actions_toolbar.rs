//! The Actions toolbar (`ShareX/Presentation/ActionsToolbar/ActionsToolbarWindow.axaml`): a small borderless bar
//! with a "ShareX" handle and one button per action in `ActionsToolbarList` (`HotkeyType.None` is a separator).
//! Clicking a button runs its job (`TaskHelpers.ExecuteJob`). The handle moves the bar (unless the position is
//! locked), closes it on a middle click and opens the toolbar menu on a right click: Close, Lock position, Stay on
//! top, Open at ShareX startup and Edit... (`ActionsToolbarEditorWindow`, in `actions_toolbar_editor`). Files, images
//! and text dropped on it are uploaded (images and text on Windows only so far, `sharex_ui::drop_target`). It opens
//! from the tray menu, the `ToggleActionsToolbar` hotkey and at startup (`ActionsToolbarRunAtStartup`), at its saved position when that is
//! in a work area, otherwise in the bottom right corner of the work area under the pointer, and it is kept inside the
//! work area of its monitor.
//!
//! The window is only as tall as the bar, so its tooltips and its menu open in their own popup windows: the tooltips
//! in a small window that never takes the focus, the menu in the tray menu's window (`tray_menu::show_context_menu`).
//!
//! While an action's job runs, the bar leaves the top (`OnActionClick` awaits `ExecuteJob`), so the windows the job
//! opens are not hidden under it; while its editor is open the bar leaves the top too and takes no input, as the
//! editor is its modal dialog (`ShowDialog(this)`). See [`TopmostChange`].

use crate::state::AppState;
use gpui::{
    div, point, prelude::FluentBuilder, px, size, AnyView, App, AppContext, Bounds, Context, ExternalPaths, FocusHandle,
    FontWeight, Global, InteractiveElement, IntoElement, MouseButton, ParentElement, Pixels, Render, SharedString,
    StatefulInteractiveElement, Styled, Subscription, Window, WindowBounds, WindowControlArea, WindowDecorations,
    WindowHandle, WindowKind, WindowOptions,
};
use sharex_core::drawing::DPoint;
use sharex_core::HotkeyType;
use sharex_icons::app as i;
use sharex_l10n::{main as m, tr};
use sharex_ui::drop_target::{DropEvent, DropUpload};
use sharex_ui::flyout::{FlyoutEntry, Toggle};
use sharex_ui::{hsla, icon, Theme};
use std::time::{Duration, Instant};

/// `Button.toolbar-action`: 34x34, and the title handle's height.
const BUTTON: f32 = 34.0;
/// `StackPanel Spacing="2"` between the handle and the items.
const SPACING: f32 = 2.0;
/// `Border#ToolbarFrame`: padding 2, border 1, corner radius 5.
const FRAME_PADDING: f32 = 2.0;
const FRAME_BORDER: f32 = 1.0;
const FRAME_RADIUS: f32 = 5.0;
/// A separator: 1x22 with a margin of 3 on each side.
const SEPARATOR_WIDTH: f32 = 1.0;
const SEPARATOR_HEIGHT: f32 = 22.0;
const SEPARATOR_MARGIN: f32 = 3.0;
/// `Border.toolbar-title`: padding 8,0; the text is 13px semibold.
const TITLE_PADDING: f32 = 8.0;
const TITLE_FONT: f32 = 13.0;
const TITLE: &str = "ShareX";
/// The action icons are 17px.
const ICON: f32 = 17.0;
/// The bar's height: a button and the frame around it.
pub const HEIGHT: f32 = BUTTON + 2.0 * (FRAME_PADDING + FRAME_BORDER);
/// `ToolTip.ShowDelay="400"`, `ToolTip.BetweenShowDelay="100"`, `ToolTip.VerticalOffset="-4"`.
const TOOLTIP_DELAY: Duration = Duration::from_millis(400);
const TOOLTIP_BETWEEN_DELAY: Duration = Duration::from_millis(100);
const TOOLTIP_OFFSET: f32 = 4.0;
/// The hover key of the title handle (action buttons use their index).
const TITLE_KEY: usize = usize::MAX;

/// The width an item takes in the bar.
fn item_width(job: HotkeyType) -> f32 {
    if job == HotkeyType::None {
        SEPARATOR_WIDTH + 2.0 * SEPARATOR_MARGIN
    } else {
        BUTTON
    }
}

/// Where each item starts from the window's left edge, and the window's width (`SizeToContent="WidthAndHeight"`),
/// for a title text `title_width` wide.
pub fn layout(title_width: f32, list: &[HotkeyType]) -> (Vec<f32>, f32) {
    let mut x = FRAME_BORDER + FRAME_PADDING + title_width + 2.0 * TITLE_PADDING;
    let mut offsets = Vec::with_capacity(list.len());
    for job in list {
        x += SPACING;
        offsets.push(x);
        x += item_width(*job);
    }
    (offsets, x + FRAME_PADDING + FRAME_BORDER)
}

/// A rectangle in desktop pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl Rect {
    pub const fn new(x: i32, y: i32, width: i32, height: i32) -> Self {
        Self { x, y, width, height }
    }

    fn right(&self) -> i32 {
        self.x + self.width
    }

    fn bottom(&self) -> i32 {
        self.y + self.height
    }

    /// `PixelRect.Contains`: the right and bottom edges count.
    fn contains(&self, (x, y): (i32, i32)) -> bool {
        x >= self.x && x <= self.right() && y >= self.y && y <= self.bottom()
    }

    /// `PixelRect.ContainsExclusive`, as `Screens.ScreenFromPoint` uses it.
    fn contains_exclusive(&self, (x, y): (i32, i32)) -> bool {
        x >= self.x && x < self.right() && y >= self.y && y < self.bottom()
    }
}

/// A monitor (`Avalonia.Platform.Screen`): its bounds, its work area and its scale, in desktop pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Screen {
    pub bounds: Rect,
    pub work: Rect,
    pub scale: f32,
    pub primary: bool,
}

/// `Screens.ScreenFromPoint(point) ?? Screens.Primary`.
pub(crate) fn screen_at(screens: &[Screen], p: (i32, i32)) -> Option<&Screen> {
    screens.iter().find(|s| s.bounds.contains_exclusive(p)).or_else(|| screens.iter().find(|s| s.primary)).or(screens.first())
}

/// `PixelSize.FromSize(ClientSize, screen.Scaling)`.
fn physical_size((width, height): (f32, f32), scale: f32) -> (i32, i32) {
    ((width * scale).ceil() as i32, (height * scale).ceil() as i32)
}

/// `RestorePosition`: the saved position when it is in a work area, otherwise the bottom right corner of the work area
/// under the pointer. `size` is the bar's size in logical pixels.
pub fn restore_position(saved: DPoint, size: (f32, f32), screens: &[Screen], cursor: (i32, i32)) -> Option<(i32, i32)> {
    let saved = (saved.x, saved.y);
    // `Point.IsEmpty`: both 0.
    if saved != (0, 0) && screens.iter().any(|s| s.work.contains(saved)) {
        return Some(saved);
    }
    let screen = screen_at(screens, cursor)?;
    let (w, h) = physical_size(size, screen.scale);
    Some((screen.work.right() - w, screen.work.bottom() - h))
}

/// `ClampAndSavePosition`: keeps the bar inside the work area of the monitor its top left corner is on.
pub fn clamp_position(position: (i32, i32), size: (f32, f32), screens: &[Screen]) -> Option<(i32, i32)> {
    let screen = screen_at(screens, position)?;
    let area = screen.work;
    let (w, h) = physical_size(size, screen.scale);
    let max_x = area.x.max(area.right() - w);
    let max_y = area.y.max(area.bottom() - h);
    Some((position.0.clamp(area.x, max_x), position.1.clamp(area.y, max_y)))
}

/// `WindowStartupLocation.CenterOwner`: where a window `size` big (desktop pixels) goes to be centred on `owner`
/// (`PixelRect.CenterRect`), kept inside the work area of the owner's monitor where it fits.
pub fn center_on(owner: Rect, size: (i32, i32), work: Rect) -> (i32, i32) {
    let mut x = owner.x + (owner.width - size.0) / 2;
    let mut y = owner.y + (owner.height - size.1) / 2;
    let max_x = work.right() - size.0;
    if work.x <= max_x {
        x = x.clamp(work.x, max_x);
    }
    let max_y = work.bottom() - size.1;
    if work.y <= max_y {
        y = y.clamp(work.y, max_y);
    }
    (x, y)
}

/// Where a tooltip of `size` goes for a target at `anchor` (`PlacementMode.Top`, 4px above it, centred on it), kept
/// inside `area` and below the target when there is no room above. Any unit, as long as all three use the same.
pub fn tooltip_origin(anchor: (f32, f32, f32, f32), size: (f32, f32), area: (f32, f32, f32, f32)) -> (f32, f32) {
    let (ax, ay, aw, ah) = anchor;
    let (w, h) = size;
    let (x0, y0, x1, y1) = (area.0, area.1, area.0 + area.2, area.1 + area.3);
    let mut y = ay - TOOLTIP_OFFSET - h;
    if y < y0 {
        y = ay + ah + TOOLTIP_OFFSET;
    }
    let x = (ax + (aw - w) / 2.0).min(x1 - w).max(x0);
    (x, y.min(y1 - h).max(y0))
}

/// The toolbar's tooltip style: the theme's, SemiBold for the title handle (see `sharex_ui::tooltip`).
fn tooltip_style(title: bool, cx: &App) -> sharex_ui::tooltip::TooltipStyle {
    let style = sharex_ui::tooltip::TooltipStyle::theme(sharex_ui::Theme::get(cx));
    if title { style.with_weight(gpui::FontWeight::SEMIBOLD) } else { style }
}

/// The desktop pixel a tooltip window goes to for a position `v` worked out in desktop pixels: Avalonia's popup takes
/// the whole part (`(int)devicePoint.X`), so a tooltip centred at a half pixel goes to the pixel before it (measured:
/// "Capture region" centred at 904.5 is at 904), allowing a thousandth for float drift.
fn popup_pixel(v: f32) -> i32 {
    if v >= 0.0 { (v + 1e-3).floor() as i32 } else { (v - 1e-3).ceil() as i32 }
}

/// The monitors in desktop pixels, with their work areas where the system reports them.
pub(crate) fn screens() -> Vec<Screen> {
    let work_areas = crate::sys::monitor_work_areas();
    sharex_capture::monitors()
        .unwrap_or_default()
        .iter()
        .map(|m| {
            let bounds = Rect::new(m.bounds.x, m.bounds.y, m.bounds.width as i32, m.bounds.height as i32);
            let work = work_areas
                .iter()
                .find(|(b, _)| *b == (bounds.x, bounds.y, bounds.width, bounds.height))
                .map_or(bounds, |(_, w)| Rect::new(w.0, w.1, w.2, w.3));
            Screen { bounds, work, scale: m.scale_factor.max(0.1), primary: m.primary }
        })
        .collect()
}

/// Global logical coordinates to desktop pixels, through the monitor that holds the point.
fn to_physical(p: gpui::Point<Pixels>) -> Option<(i32, i32)> {
    let (x, y) = (f32::from(p.x), f32::from(p.y));
    let monitors = sharex_capture::monitors().unwrap_or_default();
    let m = monitors
        .iter()
        .find(|m| x >= m.logical.0 && x < m.logical.0 + m.logical.2 && y >= m.logical.1 && y < m.logical.1 + m.logical.3)
        .or(monitors.first())?;
    let scale = m.scale_factor.max(0.1);
    Some((m.bounds.x + ((x - m.logical.0) * scale).round() as i32, m.bounds.y + ((y - m.logical.1) * scale).round() as i32))
}

/// Where a window of `size` (logical pixels) opens with its top left corner at the desktop pixel `physical`: the GPUI
/// display of the monitor there, and bounds in that display's logical pixels. GPUI then creates the window on that
/// monitor; a window created elsewhere and moved there by hand while GPUI is busy makes it panic (its display changed
/// in the middle of an event).
pub(crate) fn placement(physical: (i32, i32), size: gpui::Size<Pixels>, cx: &App) -> Option<(Bounds<Pixels>, Option<gpui::DisplayId>)> {
    let monitors = sharex_capture::monitors().unwrap_or_default();
    let m = monitors.iter().find(|m| m.bounds.contains(physical.0, physical.1)).or(monitors.first())?;
    Some(placement_on(m, physical, size, cx))
}

/// [`placement`] on the monitor `m`, which need not hold `physical` (a window that mostly lies on `m`).
pub(crate) fn placement_on(m: &sharex_capture::MonitorInfo, physical: (i32, i32), size: gpui::Size<Pixels>, cx: &App) -> (Bounds<Pixels>, Option<gpui::DisplayId>) {
    let scale = m.scale_factor.max(0.1);
    let displays = cx.displays();
    let all: Vec<Bounds<Pixels>> = displays.iter().map(|d| d.bounds()).collect();
    let display = crate::notification::match_display(m.logical, &all).map(|i| displays[i].clone());
    let base = display.as_ref().map_or(point(px(m.logical.0), px(m.logical.1)), |d| d.bounds().origin);
    let origin = point(base.x + px((physical.0 - m.bounds.x) as f32 / scale), base.y + px((physical.1 - m.bounds.y) as f32 / scale));
    (Bounds::new(origin, size), display.map(|d| d.id()))
}

/// What sets the bar's `Topmost` in `ActionsToolbarWindow`, besides opening it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TopmostChange {
    /// `OnActionClick`, before `await ExecuteJob`: off the top while the job runs, when the bar stays on top.
    JobStarted,
    /// `OnActionClick`'s `finally`, once the job is done however it ended: `ActionsToolbarStayTopMost` as it is now.
    JobDone,
    /// `ShowEditorAsync`, before `ShowDialog`: off the top while the editor is open.
    EditorOpened,
    /// `ShowEditorAsync`'s `finally`: what `ActionsToolbarStayTopMost` was when the editor opened.
    EditorClosed { stayed_on_top: bool },
    /// The Stay on top menu item: `Topmost = stayTopmost.IsChecked`.
    StayOnTopToggled,
}

/// The bar's `Topmost` after `change`, from `ActionsToolbarStayTopMost` and its `Topmost` before. A bar that is
/// closing keeps what it has (`if (!_closing)`): that is the caller's check.
pub fn topmost_after(change: TopmostChange, stay_on_top: bool, topmost: bool) -> bool {
    match change {
        TopmostChange::JobStarted => topmost && !stay_on_top,
        TopmostChange::JobDone | TopmostChange::StayOnTopToggled => stay_on_top,
        TopmostChange::EditorOpened => false,
        TopmostChange::EditorClosed { stayed_on_top } => stayed_on_top,
    }
}

/// The open toolbar, and the window its tooltips show in. On Windows that window is kept while the toolbar is open and
/// moved, shown and hidden for each tooltip: GPUI keeps drawing a closed window for a moment and logs an error for each
/// frame, and creating a window is slow (about 15 ms in a release build, measured for the tray menu).
#[derive(Default)]
struct OpenToolbar {
    bar: Option<WindowHandle<ActionsToolbarWindow>>,
    tooltip: Option<WindowHandle<TooltipWindow>>,
}
impl Global for OpenToolbar {}

/// Closes the tooltip window, when the toolbar closes.
fn remove_tooltip_window(cx: &mut App) {
    if let Some(t) = cx.default_global::<OpenToolbar>().tooltip.take() {
        let _ = t.update(cx, |_, window, _| window.remove_window());
    }
}

pub struct ActionsToolbarWindow {
    focus: FocusHandle,
    /// Whether the window is kept on top now (`Topmost`).
    topmost: bool,
    /// Files are dragged over the bar (`DropOverlay`).
    drag_over: bool,
    /// The bar's size in logical pixels, as last laid out.
    size: (f32, f32),
    /// The bar has been placed; moves are clamped and saved from then on (`_positionReady`).
    position_ready: bool,
    /// The item under the pointer and a counter that cancels pending tooltips.
    hovered: Option<usize>,
    hover_epoch: u64,
    /// A tooltip is showing.
    tooltip_shown: bool,
    tooltip_closed: Option<Instant>,
    _subscriptions: Vec<Subscription>,
}

fn handle(cx: &mut App) -> Option<WindowHandle<ActionsToolbarWindow>> {
    cx.default_global::<OpenToolbar>().bar
}

/// Whether the toolbar is open.
pub fn is_open(cx: &mut App) -> bool {
    match handle(cx) {
        Some(h) => h.update(cx, |_, _, _| ()).is_ok(),
        None => false,
    }
}

/// Opens the toolbar, or activates it when it is open (`ActionsToolbarWindowIntegration.Show`).
pub fn show(cx: &mut App) {
    if let Some(h) = handle(cx)
        && h.update(cx, |_, window, _| window.activate_window()).is_ok()
    {
        return;
    }
    open(cx);
}

/// Opens the toolbar, or closes it when it is open (`ActionsToolbarWindowIntegration.Toggle`).
pub fn toggle(cx: &mut App) {
    if is_open(cx) {
        close(cx);
    } else {
        open(cx);
    }
}

/// Closes the toolbar and saves the settings (`Closed += SaveApplicationConfigAsync`).
pub fn close(cx: &mut App) {
    if let Some(h) = cx.default_global::<OpenToolbar>().bar.take() {
        // Its editor first, as Avalonia closes a window's dialogs before the window.
        crate::actions_toolbar_editor::close(cx);
        let _ = h.update(cx, |_, window, _| window.remove_window());
    }
    remove_tooltip_window(cx);
    AppState::get_mut(cx).save();
}

/// Rebuilds the bar after its action list changed (`RefreshToolbar`).
pub fn refresh(cx: &mut App) {
    if let Some(h) = handle(cx) {
        let _ = h.update(cx, |_, _, cx| cx.notify());
    }
}

/// Whether `bar` is the open toolbar, and not closing (`!_closing`).
fn is_current(bar: WindowHandle<ActionsToolbarWindow>, cx: &mut App) -> bool {
    handle(cx).is_some_and(|h| h.window_id() == bar.window_id())
}

/// Sets `bar`'s `Topmost` for `change`, unless it is closing. Like Avalonia, the system is told only when it changes.
fn change_topmost(bar: WindowHandle<ActionsToolbarWindow>, change: TopmostChange, cx: &mut App) {
    if !is_current(bar, cx) {
        return;
    }
    let stay_on_top = AppState::get(cx).config.actions_toolbar_stay_top_most;
    let _ = bar.update(cx, |view, window, _| {
        let topmost = topmost_after(change, stay_on_top, view.topmost);
        if topmost != view.topmost {
            view.topmost = topmost;
            crate::platform::set_topmost(window, topmost);
        }
    });
}

/// Whether the toolbar's editor, its modal dialog, is open: the bar takes no input meanwhile.
fn is_modal(cx: &App) -> bool {
    crate::actions_toolbar_editor::is_open(cx)
}

/// The width of the "ShareX" title before a window exists to measure it with: the sum of the glyph advances.
fn estimated_title_width(cx: &App) -> f32 {
    let theme = Theme::get(cx);
    let font = gpui::Font { weight: FontWeight::SEMIBOLD, ..gpui::font(theme.font_family) };
    let text = cx.text_system();
    let id = text.resolve_font(&font);
    TITLE.chars().map(|c| text.advance(id, px(TITLE_FONT), c).map_or(TITLE_FONT * 0.6, |s| f32::from(s.width))).sum::<f32>().ceil()
}

fn title_width(window: &mut Window, cx: &App) -> f32 {
    let theme = Theme::get(cx);
    let font = gpui::Font { weight: FontWeight::SEMIBOLD, ..gpui::font(theme.font_family) };
    let text = SharedString::from(TITLE);
    let run = gpui::TextRun { len: text.len(), font, color: hsla(theme.palette.text), background_color: None, underline: None, strikethrough: None };
    f32::from(window.text_system().shape_line(text, px(TITLE_FONT), &[run], None).width).ceil()
}

fn open(cx: &mut App) {
    let config = &AppState::get(cx).config;
    let list = config.actions_toolbar_list.clone();
    let saved = config.actions_toolbar_position;
    let topmost = config.actions_toolbar_stay_top_most;
    let (_, width) = layout(estimated_title_width(cx), &list);
    let logical = (width, HEIGHT);
    let screens = screens();
    let cursor = sharex_capture::cursor_position().unwrap_or((0, 0));
    let position = restore_position(saved, logical, &screens, cursor).and_then(|p| clamp_position(p, logical, &screens).or(Some(p)));
    let bar_size = size(px(logical.0), px(logical.1));
    let (bounds, display_id) = position.and_then(|p| placement(p, bar_size, cx)).unwrap_or_else(|| (Bounds::centered(None, bar_size, cx), None));
    let physical = position.map(|p| {
        let scale = screen_at(&screens, p).map_or(1.0, |s| s.scale);
        let (w, h) = physical_size(logical, scale);
        (p.0, p.1, w, h)
    });
    let title = SharedString::from(tr(m::ActionsToolbarWindow_Title));
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        display_id,
        titlebar: None,
        window_decorations: Some(WindowDecorations::Client),
        is_resizable: false,
        is_minimizable: false,
        // A popup: no taskbar button (`ShowInTaskbar="False"`).
        kind: WindowKind::PopUp,
        app_id: Some("ShareX".into()),
        ..Default::default()
    };
    let opened = cx.open_window(options, move |window, cx| {
        window.set_window_title(&title);
        // A plain popup without Windows 11's frame, activated (`Activate()`), where GPUI placed it.
        crate::platform::make_menu_popup(window, true, None, cx);
        if !topmost {
            crate::platform::set_topmost(window, false);
        }
        // Closed by the system (Alt+F4): the same close as the menu's, after this event, so GPUI removes the window
        // itself and revokes its drop target before the window is destroyed.
        window.on_window_should_close(cx, |_, cx| {
            cx.defer(close);
            false
        });
        cx.new(|cx| {
            let moved = cx.observe_window_bounds(window, |this: &mut ActionsToolbarWindow, window, cx| this.clamp_and_save(window, cx));
            let focus = cx.focus_handle();
            window.focus(&focus, cx);
            ActionsToolbarWindow {
                focus,
                topmost,
                drag_over: false,
                size: logical,
                position_ready: false,
                hovered: None,
                hover_epoch: 0,
                tooltip_shown: false,
                tooltip_closed: None,
                _subscriptions: vec![moved],
            }
        })
    });
    match opened {
        Ok(h) => {
            cx.default_global::<OpenToolbar>().bar = Some(h);
            // `OnOpened`: placed at exactly these desktop pixels (after this event, like every move), so moves are
            // clamped and saved from now on.
            let _ = h.update(cx, |view, window, cx| {
                view.position_ready = true;
                match physical {
                    Some(rect) => {
                        AppState::get_mut(cx).config.actions_toolbar_position = DPoint { x: rect.0, y: rect.1 };
                        crate::platform::set_window_rect(window, rect, cx);
                    }
                    None => view.clamp_and_save(window, cx),
                }
                // Text as well as files, where the system lets ShareX read it; elsewhere GPUI's file drops below.
                sharex_ui::drop_target::register(window, cx, move |event, cx| {
                    let _ = h.update(cx, |view, _, cx| view.on_drop_event(event, cx));
                });
            });
        }
        Err(e) => log::error!("opening the actions toolbar failed: {e:#}"),
    }
}

impl ActionsToolbarWindow {
    /// The window's top left corner in desktop pixels.
    fn physical_origin(window: &Window) -> Option<(i32, i32)> {
        crate::platform::window_rect(window).map(|r| (r.0, r.1)).or_else(|| to_physical(window.bounds().origin))
    }

    /// `ClampAndSavePosition`: keeps the bar in the work area of its monitor and remembers where it is. Moving the
    /// window needs desktop coordinates, which only Windows gives; elsewhere the position is only remembered.
    fn clamp_and_save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.position_ready {
            return;
        }
        let Some(origin) = Self::physical_origin(window) else { return };
        let screens = screens();
        let adjusted = clamp_position(origin, self.size, &screens).unwrap_or(origin);
        if adjusted != origin
            && let Some((_, _, w, h)) = crate::platform::window_rect(window)
        {
            crate::platform::set_window_rect(window, (adjusted.0, adjusted.1, w, h), cx);
        }
        AppState::get_mut(cx).config.actions_toolbar_position = DPoint { x: adjusted.0, y: adjusted.1 };
    }

    /// Resizes the window to the bar after the action list or the scale changed (`SizeToContent`).
    fn fit(&mut self, wanted: (f32, f32), window: &mut Window, cx: &mut Context<Self>) {
        self.size = wanted;
        match crate::platform::window_rect(window) {
            Some((x, y, _, _)) => {
                let (w, h) = physical_size(wanted, window.scale_factor());
                crate::platform::set_window_rect(window, (x, y, w, h), cx);
            }
            None => window.resize(size(px(wanted.0), px(wanted.1))),
        }
        // `Dispatcher.UIThread.Post(ClampAndSavePosition)`, once the new size is in place.
        cx.defer_in(window, |this, window, cx| this.clamp_and_save(window, cx));
    }

    fn close_tooltip(&mut self, cx: &mut App) {
        if !std::mem::take(&mut self.tooltip_shown) {
            return;
        }
        self.tooltip_closed = Some(Instant::now());
        let Some(t) = cx.default_global::<OpenToolbar>().tooltip else { return };
        let kept = t
            .update(cx, |view, window, cx| {
                // Windows keeps the window for the next tooltip; elsewhere a window cannot be moved, so each tooltip
                // gets its own. It draws one empty frame before it is hidden, so it never shows the old text again.
                if crate::platform::window_rect(window).is_some() {
                    view.content = None;
                    cx.notify();
                    crate::platform::hide_window_now(window);
                    true
                } else {
                    window.remove_window();
                    false
                }
            })
            .unwrap_or(false);
        if !kept {
            cx.default_global::<OpenToolbar>().tooltip = None;
        }
    }

    /// A press hides the tooltip and cancels a pending one; it comes back only after the pointer leaves and returns.
    fn dismiss_tooltip(&mut self, cx: &mut App) {
        self.hover_epoch += 1;
        self.close_tooltip(cx);
    }

    /// Shows the item's tooltip after the delay while the pointer stays on it, and hides it when the pointer leaves.
    #[allow(clippy::too_many_arguments)]
    fn on_hover(&mut self, key: usize, hovered: bool, text: SharedString, anchor_x: f32, anchor_w: f32, window: &mut Window, cx: &mut Context<Self>) {
        if hovered {
            if self.hovered == Some(key) {
                return;
            }
            self.close_tooltip(cx);
            self.hovered = Some(key);
            self.hover_epoch += 1;
            let epoch = self.hover_epoch;
            let delay = if self.tooltip_closed.is_some_and(|t| t.elapsed() < TOOLTIP_BETWEEN_DELAY) { Duration::ZERO } else { TOOLTIP_DELAY };
            cx.spawn_in(window, async move |this, cx| {
                cx.background_executor().timer(delay).await;
                let _ = this.update_in(cx, |view, window, cx| {
                    // No tooltip over the open toolbar menu.
                    if view.hover_epoch == epoch && !view.tooltip_shown && !crate::tray_menu::is_open(cx) {
                        view.open_tooltip(text, anchor_x, anchor_w, window, cx);
                    }
                });
            })
            .detach();
        } else if self.hovered == Some(key) {
            self.hovered = None;
            self.hover_epoch += 1;
            self.close_tooltip(cx);
        }
    }

    /// Opens the tooltip over the item at `anchor_x` (from the window's left edge, logical pixels).
    fn open_tooltip(&mut self, text: SharedString, anchor_x: f32, anchor_w: f32, window: &mut Window, cx: &mut Context<Self>) {
        // The tooltip's box in the shared style, one line: SemiBold on the title handle, a `Border`, Regular on the
        // buttons (measured on the C# toolbar: the title's tip 223 wide, "Capture region" 105, as ours now).
        let style = tooltip_style(self.hovered == Some(TITLE_KEY), cx);
        let tip = sharex_ui::tooltip::measure_styled(&text, &style, window, cx);
        let anchor_y = FRAME_BORDER + FRAME_PADDING;
        let (bounds, physical, display_id) = match crate::platform::window_rect(window) {
            Some((wx, wy, _, _)) => {
                let s = window.scale_factor();
                let anchor = (wx as f32 + anchor_x * s, wy as f32 + anchor_y * s, anchor_w * s, BUTTON * s);
                let tip_px = (tip.0 * s, tip.1 * s);
                let area = screen_at(&screens(), (wx, wy)).map_or((f32::MIN / 4.0, f32::MIN / 4.0, f32::MAX / 2.0, f32::MAX / 2.0), |sc| {
                    (sc.bounds.x as f32, sc.bounds.y as f32, sc.bounds.width as f32, sc.bounds.height as f32)
                });
                let (x, y) = tooltip_origin(anchor, tip_px, area);
                let rect = (popup_pixel(x), popup_pixel(y), tip_px.0.ceil() as i32, tip_px.1.ceil() as i32);
                // On the toolbar's monitor, which the tooltip was kept inside, so placing it exactly does not move it
                // to another monitor.
                let (bounds, display) = placement((wx, wy), size(px(tip.0), px(tip.1)), cx)
                    .map(|(b, d)| (Bounds::new(point(b.origin.x + px((rect.0 - wx) as f32 / s), b.origin.y + px((rect.1 - wy) as f32 / s)), b.size), d))
                    .unwrap_or((Bounds::new(point(px(0.0), px(0.0)), size(px(tip.0), px(tip.1))), None));
                (bounds, Some(rect), display)
            }
            None => {
                let o = window.bounds().origin;
                let anchor = (f32::from(o.x) + anchor_x, f32::from(o.y) + anchor_y, anchor_w, BUTTON);
                let area = window
                    .display(cx)
                    .map(|d| d.bounds())
                    .map_or((f32::MIN / 4.0, f32::MIN / 4.0, f32::MAX / 2.0, f32::MAX / 2.0), |b| {
                        (f32::from(b.origin.x), f32::from(b.origin.y), f32::from(b.size.width), f32::from(b.size.height))
                    });
                let (x, y) = tooltip_origin(anchor, tip, area);
                (Bounds::new(point(px(x), px(y)), size(px(tip.0), px(tip.1))), None, window.display(cx).map(|d| d.id()))
            }
        };
        // The kept window: new text, then moved and shown after this event (it may go to another monitor).
        if let (Some(rect), Some(t)) = (physical, cx.default_global::<OpenToolbar>().tooltip) {
            let native = t.update(cx, |view, window, cx| {
                view.content = Some(sharex_ui::tooltip::Tooltip::content_styled(text.clone(), style.clone(), window, cx));
                cx.notify();
                crate::platform::native_handle(window)
            });
            if let Ok(native) = native {
                self.show_tooltip_later(native, rect, cx);
                return;
            }
            cx.default_global::<OpenToolbar>().tooltip = None;
        }
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            display_id,
            titlebar: None,
            focus: false,

            kind: WindowKind::PopUp,
            is_movable: false,
            is_resizable: false,
            is_minimizable: false,
            window_background: gpui::WindowBackgroundAppearance::Transparent,
            app_id: Some("ShareX".into()),
            ..Default::default()
        };
        let opened = cx.open_window(options, move |window, cx| {
            // A plain popup without the Windows 11 frame, where GPUI placed it; it never takes the focus. Its exact
            // place and size follow after this event.
            crate::platform::make_menu_popup(window, false, None, cx);
            let content = Some(sharex_ui::tooltip::Tooltip::content_styled(text, style, window, cx));
            cx.new(|_| TooltipWindow { content })
        });
        match opened {
            Ok(t) => {
                cx.default_global::<OpenToolbar>().tooltip = Some(t);
                match physical {
                    Some(rect) => {
                        let native = t.update(cx, |_, window, _| crate::platform::native_handle(window)).unwrap_or(0);
                        self.show_tooltip_later(native, rect, cx);
                    }
                    None => self.tooltip_shown = true,
                }
            }
            Err(e) => log::warn!("opening a toolbar tooltip failed: {e:#}"),
        }
    }

    /// Shows the tooltip window at `rect` after this event, unless the tooltip was closed or replaced meanwhile.
    fn show_tooltip_later(&mut self, native: isize, rect: (i32, i32, i32, i32), cx: &mut Context<Self>) {
        self.tooltip_shown = true;
        let epoch = self.hover_epoch;
        cx.spawn(async move |this, cx| {
            if this.update(cx, |view, _| view.tooltip_shown && view.hover_epoch == epoch).unwrap_or(false) {
                crate::sys::show_popup_at(native, Some(rect), false);
            }
        })
        .detach();
    }

    /// A drag over the bar from its drop target (`OnDragEnter`, `OnDragLeave`, `OnDrop`). While the editor is open
    /// the bar takes no drops: Windows sends none to a disabled window.
    fn on_drop_event(&mut self, event: DropEvent, cx: &mut Context<Self>) {
        match event {
            DropEvent::Enter(_) => {
                if !self.drag_over && !is_modal(cx) {
                    self.drag_over = true;
                    cx.notify();
                }
            }
            DropEvent::Leave => {
                if self.drag_over {
                    self.drag_over = false;
                    cx.notify();
                }
            }
            DropEvent::Drop(data) => {
                self.drag_over = false;
                cx.notify();
                if !is_modal(cx)
                    && let Some(upload) = data.into_upload()
                {
                    cx.defer(move |cx| upload_drop(upload, cx));
                }
            }
            // The toolbar starts no file drag of its own.
            DropEvent::OwnOver(_) | DropEvent::OwnDrop(_) => {}
        }
    }

    /// Opens the toolbar menu at the pointer (`TitleHandle.ContextMenu`); where the system does not report the pointer,
    /// at the click.
    fn open_menu(&mut self, position: gpui::Point<Pixels>, window: &Window, cx: &mut Context<Self>) {
        self.dismiss_tooltip(cx);
        let logical = window.bounds().origin + position;
        let physical = sharex_capture::cursor_position().or_else(|| to_physical(logical));
        // Without monitors (Wayland without XWayland): on the toolbar's display, at the click.
        let fallback = window.display(cx).map(|d| {
            let b = d.bounds();
            (b, if b.contains(&logical) { logical - b.origin } else { position })
        });
        cx.defer(move |cx| crate::tray_menu::show_context_menu(physical, fallback, toolbar_menu, cx));
    }
}

/// `CreateToolbarMenu`.
fn toolbar_menu(cx: &App) -> Vec<FlyoutEntry> {
    let c = &AppState::get(cx).config;
    vec![
        FlyoutEntry::item(tr(m::ActionsToolbarWindow_Close), "", close),
        FlyoutEntry::Separator,
        FlyoutEntry::item(tr(m::ActionsToolbarWindow_LockPosition), "", |cx| {
            let state = AppState::get_mut(cx);
            state.config.actions_toolbar_lock_position = !state.config.actions_toolbar_lock_position;
            state.save();
            refresh(cx);
        })
        .toggle(Toggle::CheckBox(c.actions_toolbar_lock_position)),
        FlyoutEntry::item(tr(m::ActionsToolbarWindow_StayOnTop), "", |cx| {
            let state = AppState::get_mut(cx);
            state.config.actions_toolbar_stay_top_most = !state.config.actions_toolbar_stay_top_most;
            state.save();
            if let Some(bar) = handle(cx) {
                change_topmost(bar, TopmostChange::StayOnTopToggled, cx);
            }
        })
        .toggle(Toggle::CheckBox(c.actions_toolbar_stay_top_most)),
        FlyoutEntry::item(tr(m::ActionsToolbarWindow_OpenAtStartup), "", |cx| {
            let state = AppState::get_mut(cx);
            state.config.actions_toolbar_run_at_startup = !state.config.actions_toolbar_run_at_startup;
            state.save();
        })
        .toggle(Toggle::CheckBox(c.actions_toolbar_run_at_startup)),
        FlyoutEntry::Separator,
        FlyoutEntry::item(tr(m::ActionsToolbarWindow_Edit), "", show_editor),
    ]
}

/// `ShowEditorAsync`: the editor opens as the toolbar's modal dialog (`ShowDialog(this)`). The toolbar leaves the top
/// and takes no input while it is open; when it closes the toolbar takes input again (before the editor goes, so
/// Windows activates the toolbar), goes back on top as it was, and is rebuilt. A toolbar that closes closes its
/// editor first and then keeps what it has (`if (!_closing)`).
fn show_editor(cx: &mut App) {
    let Some(bar) = handle(cx) else { return };
    let Ok((owner, owner_rect, native)) = bar.update(cx, |_, window, _| {
        (crate::platform::owner(window), crate::platform::window_rect(window), crate::platform::native_handle(window))
    }) else {
        return;
    };
    let stayed_on_top = AppState::get(cx).config.actions_toolbar_stay_top_most;
    change_topmost(bar, TopmostChange::EditorOpened, cx);
    crate::actions_toolbar_editor::open(
        owner,
        owner_rect.map(|r| Rect::new(r.0, r.1, r.2, r.3)),
        move |cx| {
            sharex_ui::native::set_window_enabled(native, true);
            if is_current(bar, cx) {
                change_topmost(bar, TopmostChange::EditorClosed { stayed_on_top }, cx);
                refresh(cx);
            }
        },
        cx,
    );
    if is_modal(cx) {
        sharex_ui::native::set_window_enabled(native, false);
    } else {
        // The editor did not open.
        change_topmost(bar, TopmostChange::EditorClosed { stayed_on_top }, cx);
    }
    refresh(cx);
}

/// Runs an action (`OnActionClick`): the toolbar leaves the top until the job is done (see
/// [`crate::jobs::execute_job_awaited`] for when that is), unless it closed meanwhile.
fn run(job: HotkeyType, cx: &mut App) {
    // After the click: a job may open a window or a prompt, which GPUI cannot do while it dispatches this window's
    // event.
    cx.defer(move |cx| {
        let bar = handle(cx);
        if let Some(bar) = bar {
            change_topmost(bar, TopmostChange::JobStarted, cx);
        }
        let (done, wait) = crate::jobs::JobDone::new();
        crate::jobs::execute_job_awaited(job, done, cx);
        let Some(bar) = bar else { return };
        // A job C# does not await is done at once, and the toolbar goes back on top in the same step.
        if wait.is_done() {
            change_topmost(bar, TopmostChange::JobDone, cx);
        } else {
            cx.spawn(async move |cx| {
                wait.wait().await;
                cx.update(|cx| change_topmost(bar, TopmostChange::JobDone, cx));
            })
            .detach();
        }
    });
}

/// `UploadManager.DragDropUpload` with the default task settings.
fn upload_drop(upload: DropUpload, cx: &mut App) {
    let task = AppState::get(cx).default_task_settings();
    crate::upload_jobs::drag_drop_upload(upload, task, cx);
}

/// A tooltip in its own window.
pub struct TooltipWindow {
    content: Option<AnyView>,
}

impl Render for TooltipWindow {
    fn render(&mut self, window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        sharex_ui::border::set_scale(window);
        div().size_full().children(self.content.clone())
    }
}

impl Render for ActionsToolbarWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        sharex_ui::border::set_scale(window);
        let theme = Theme::get(cx).clone();
        let p = theme.palette.clone();
        let config = &AppState::get(cx).config;
        let list = config.actions_toolbar_list.clone();
        let locked = config.actions_toolbar_lock_position;
        // While the editor is open the bar takes no input at all, so nothing reacts to the pointer either.
        let modal = is_modal(cx);

        let title_width = title_width(window, cx);
        let (offsets, width) = layout(title_width, &list);
        let wanted = (width, HEIGHT);
        if (wanted.0 - self.size.0).abs() > 0.5 || (wanted.1 - self.size.1).abs() > 0.5 {
            cx.defer_in(window, move |this, window, cx| this.fit(wanted, window, cx));
        }

        let hover = hsla(p.control_background_hover);
        let pressed = hsla(p.control_background);
        let title_anchor_w = title_width + 2.0 * TITLE_PADDING;
        let title_anchor_x = FRAME_BORDER + FRAME_PADDING;
        let title = div()
            .id("toolbar-title")
            .h(px(BUTTON))
            .px(px(TITLE_PADDING))
            .rounded(px(4.0))
            .flex()
            .items_center()
            .child(div().text_size(px(TITLE_FONT)).font_weight(FontWeight::SEMIBOLD).child(TITLE))
            .when(!modal, |d| {
                d.hover(move |s| s.bg(hover))
                    .when(!locked, |d| d.window_control_area(WindowControlArea::Drag).cursor(sharex_ui::cursor::size_all()))
                    .on_hover(cx.listener(move |this, hovered: &bool, window, cx| {
                        this.on_hover(TITLE_KEY, *hovered, tr(m::ActionsToolbarWindow_Tip).into(), title_anchor_x, title_anchor_w, window, cx)
                    }))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _, window, cx| {
                            this.dismiss_tooltip(cx);
                            if !AppState::get(cx).config.actions_toolbar_lock_position {
                                crate::platform::begin_move_drag(window);
                            }
                        }),
                    )
                    .on_mouse_down(MouseButton::Middle, |_, _, cx| cx.defer(close))
                    .on_mouse_up(MouseButton::Right, cx.listener(|this, e: &gpui::MouseUpEvent, window, cx| this.open_menu(e.position, window, cx)))
            });

        let mut row = div().flex().items_center().gap(px(SPACING)).child(title);
        for (index, job) in list.iter().copied().enumerate() {
            if job == HotkeyType::None {
                row = row.child(div().w(px(SEPARATOR_WIDTH)).h(px(SEPARATOR_HEIGHT)).mx(px(SEPARATOR_MARGIN)).bg(hsla(p.border)));
                continue;
            }
            let x = offsets[index];
            let tip: SharedString = sharex_core::text::hotkey_type_description(job).into();
            row = row.child(
                div()
                    .id(("toolbar-action", index))
                    .size(px(BUTTON))
                    .rounded(px(4.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    // Icons sit on the toolbar surface, so they use the accent icon color.
                    .child(icon(crate::menus::job_icon(job), ICON, p.accent_icon))
                    .when(!modal, |d| {
                        d.hover(move |s| s.bg(hover))
                            .active(move |s| s.bg(pressed))
                            .on_hover(cx.listener(move |this, hovered: &bool, window, cx| this.on_hover(index, *hovered, tip.clone(), x, BUTTON, window, cx)))
                            .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| this.dismiss_tooltip(cx)))
                            .on_click(move |_, _, cx| run(job, cx))
                    })
                    // Each action is a `Button.toolbar-action`: a tab stop that Enter and Space run.
                    .map(|d| sharex_ui::focus::tab_stop(d, !modal, &p)),
            );
        }

        let overlay = div()
            .absolute()
            .inset_0()
            .rounded(px(4.0))
            .bg(hsla(p.overlay_modal))
            .flex()
            .items_center()
            .justify_center()
            .gap(px(7.0))
            .child(icon(i::UPLOAD, 16.0, p.accent_icon))
            .child(div().font_weight(FontWeight::NORMAL).child(tr(m::ActionsToolbarWindow_DropToUpload)));

        div()
            .id("actions-toolbar")
            .track_focus(&self.focus)
            .map(sharex_ui::focus::tab_navigation)
            .size_full()
            // `Window.Background` and the frame both use the toolbar brush.
            .bg(hsla(p.background_toolbar))
            .font_family(theme.font_family)
            .text_size(px(13.0))
            .text_color(hsla(p.text))
            .child(
                div()
                    .size_full()
                    .p(px(FRAME_PADDING))
                    .border(px(FRAME_BORDER))
                    .border_color(hsla(p.border))
                    .rounded(px(FRAME_RADIUS))
                    .bg(hsla(p.background_toolbar))
                    .child(div().relative().size_full().child(row).when(self.drag_over, |d| d.child(overlay))),
            )
            .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                if !*hovered && this.drag_over {
                    this.drag_over = false;
                    cx.notify();
                }
            }))
            // A file drag leaving the window gives no hover change (GPUI holds the hover state during a drag).
            .on_file_drop_exit(cx.listener(|this, _, _, cx| {
                if this.drag_over {
                    this.drag_over = false;
                    cx.notify();
                }
            }))
            // GPUI's file drops, where the bar has no drop target of its own (`sharex_ui::drop_target`).
            .on_drag_move::<ExternalPaths>(cx.listener(|this, _, _, cx| {
                if !this.drag_over && !is_modal(cx) {
                    this.drag_over = true;
                    cx.notify();
                }
            }))
            .on_drop(cx.listener(|this, paths: &ExternalPaths, _, cx| {
                this.drag_over = false;
                let files: Vec<_> = paths.paths().to_vec();
                if !files.is_empty() && !is_modal(cx) {
                    // `UploadManager.DragDropUpload`, after the drop event (the upload may open a prompt).
                    cx.defer(move |cx| upload_drop(DropUpload::Files(files), cx));
                }
                cx.notify();
            }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sharex_core::settings::ApplicationConfig;

    const MAIN: Screen = Screen { bounds: Rect::new(0, 0, 1920, 1080), work: Rect::new(0, 0, 1920, 1040), scale: 1.0, primary: true };
    const RIGHT: Screen = Screen { bounds: Rect::new(1920, 0, 2560, 1440), work: Rect::new(1920, 0, 2560, 1392), scale: 1.5, primary: false };

    #[test]
    fn the_default_list_matches_the_csharp_defaults() {
        use HotkeyType::*;
        let c = ApplicationConfig::default();
        assert_eq!(c.actions_toolbar_list, vec![RectangleRegion, PrintScreen, ScreenRecorder, None, FileUpload, ClipboardUploadWithContentViewer]);
        assert!(!c.actions_toolbar_run_at_startup);
        assert_eq!(c.actions_toolbar_position, DPoint { x: 0, y: 0 });
        assert!(!c.actions_toolbar_lock_position);
        assert!(c.actions_toolbar_stay_top_most);
    }

    #[test]
    fn settings_round_trip_in_the_csharp_format() {
        let json = r#"{"ActionsToolbarList":["PrintScreen","None","OpenHistory"],"ActionsToolbarRunAtStartup":true,
            "ActionsToolbarPosition":"120, -40","ActionsToolbarLockPosition":true,"ActionsToolbarStayTopMost":false}"#;
        let c: ApplicationConfig = serde_json::from_str(json).unwrap();
        assert_eq!(c.actions_toolbar_list, vec![HotkeyType::PrintScreen, HotkeyType::None, HotkeyType::OpenHistory]);
        assert!(c.actions_toolbar_run_at_startup);
        assert_eq!(c.actions_toolbar_position, DPoint { x: 120, y: -40 });
        assert!(c.actions_toolbar_lock_position);
        assert!(!c.actions_toolbar_stay_top_most);
        let out = serde_json::to_value(&c).unwrap();
        assert_eq!(out["ActionsToolbarList"], serde_json::json!(["PrintScreen", "None", "OpenHistory"]));
        assert_eq!(out["ActionsToolbarPosition"], serde_json::json!("120, -40"));
        assert_eq!(out["ActionsToolbarRunAtStartup"], serde_json::json!(true));
        assert_eq!(out["ActionsToolbarLockPosition"], serde_json::json!(true));
        assert_eq!(out["ActionsToolbarStayTopMost"], serde_json::json!(false));
    }

    #[test]
    fn the_bar_is_as_wide_as_its_items() {
        use HotkeyType::*;
        // Border and padding, the title with its padding, then spacing and an item per entry.
        let (offsets, width) = layout(40.0, &[RectangleRegion, None, FileUpload]);
        assert_eq!(offsets, vec![61.0, 97.0, 106.0]);
        assert_eq!(width, 143.0);
        let (offsets, width) = layout(40.0, &[]);
        assert!(offsets.is_empty());
        assert_eq!(width, 62.0);
        assert_eq!(HEIGHT, 40.0);
    }

    #[test]
    fn a_saved_position_in_a_work_area_is_kept() {
        let screens = [MAIN, RIGHT];
        assert_eq!(restore_position(DPoint { x: 2000, y: 100 }, (200.0, 40.0), &screens, (10, 10)), Some((2000, 100)));
        // The right and bottom edges of a work area count (`PixelRect.Contains`).
        assert_eq!(restore_position(DPoint { x: 1920, y: 1040 }, (200.0, 40.0), &[MAIN], (10, 10)), Some((1920, 1040)));
    }

    #[test]
    fn otherwise_the_bar_goes_in_the_corner_under_the_pointer() {
        let screens = [MAIN, RIGHT];
        // Never saved (0, 0 is `Point.Empty`), on the monitor under the pointer, at that monitor's scale.
        assert_eq!(restore_position(DPoint::default(), (200.0, 40.0), &screens, (2500, 700)), Some((4480 - 300, 1392 - 60)));
        // Saved on a monitor that is gone: the pointer's monitor.
        assert_eq!(restore_position(DPoint { x: -3000, y: 5 }, (200.0, 40.0), &screens, (100, 100)), Some((1720, 1000)));
        // A pointer outside every monitor falls back to the primary one.
        assert_eq!(restore_position(DPoint::default(), (200.0, 40.0), &screens, (-50, -50)), Some((1720, 1000)));
        assert_eq!(restore_position(DPoint::default(), (200.0, 40.0), &[], (0, 0)), Option::None);
    }

    #[test]
    fn moves_are_kept_inside_the_work_area() {
        let screens = [MAIN, RIGHT];
        assert_eq!(clamp_position((1800, 1030), (200.0, 40.0), &screens), Some((1720, 1000)));
        assert_eq!(clamp_position((500, 300), (200.0, 40.0), &screens), Some((500, 300)));
        // On the second monitor, in its own pixels.
        assert_eq!(clamp_position((4400, 1380), (200.0, 40.0), &screens), Some((4180, 1332)));
        // Off every monitor: clamped into the primary work area.
        assert_eq!(clamp_position((-400, -20), (200.0, 40.0), &screens), Some((0, 0)));
        // A bar wider than the work area stays at its left edge.
        assert_eq!(clamp_position((300, 10), (4000.0, 40.0), &[MAIN]), Some((0, 10)));
    }

    #[test]
    fn the_editor_is_centred_on_the_toolbar_inside_the_work_area() {
        let work = Rect::new(0, 0, 1920, 1040);
        // The C# editor (636x609) over a 253x40 toolbar at 300,300 opened at 109,16, measured on Windows; division
        // rounds toward zero as in C#.
        assert_eq!(center_on(Rect::new(300, 300, 253, 40), (636, 609), work), (109, 16));
        // A toolbar in the bottom right corner keeps the editor on the screen.
        assert_eq!(center_on(Rect::new(1667, 1000, 253, 40), (636, 609), work), (1284, 431));
        // Too big for the work area: centred, not clamped.
        assert_eq!(center_on(Rect::new(300, 300, 253, 40), (2000, 609), work), (-573, 16));
    }

    /// Plays `changes` from a bar opened with `stay_on_top`, as `ActionsToolbarWindow` does: `Topmost` after each one.
    fn play(stay_on_top: bool, changes: &[(TopmostChange, bool)]) -> Vec<bool> {
        let mut topmost = stay_on_top;
        changes
            .iter()
            .map(|&(change, stay)| {
                topmost = topmost_after(change, stay, topmost);
                topmost
            })
            .collect()
    }

    #[test]
    fn a_job_takes_the_bar_off_the_top_until_it_is_done() {
        use TopmostChange::*;
        assert_eq!(play(true, &[(JobStarted, true), (JobDone, true)]), vec![false, true]);
        // A bar that does not stay on top is left as it is, and stays off the top.
        assert_eq!(play(false, &[(JobStarted, false), (JobDone, false)]), vec![false, false]);
        // `finally` reads the setting again: turned on meanwhile, the bar goes on top.
        assert_eq!(play(false, &[(JobStarted, false), (StayOnTopToggled, true), (JobDone, true)]), vec![false, true, true]);
    }

    #[test]
    fn overlapping_jobs_each_put_the_bar_back_when_they_end() {
        use TopmostChange::*;
        // A dialog job (Upload text) runs; a quick job clicked meanwhile ends at once and puts the bar back on top, as
        // each `OnActionClick` restores `Topmost` on its own.
        assert_eq!(play(true, &[(JobStarted, true), (JobStarted, true), (JobDone, true), (JobDone, true)]), vec![false, false, true, true]);
    }

    #[test]
    fn the_editor_keeps_the_bar_off_the_top_and_restores_what_it_found() {
        use TopmostChange::*;
        assert_eq!(play(true, &[(EditorOpened, true), (EditorClosed { stayed_on_top: true }, true)]), vec![false, true]);
        // Off the top even when the bar does not stay on top, and back to that.
        assert_eq!(play(false, &[(EditorOpened, false), (EditorClosed { stayed_on_top: false }, false)]), vec![false, false]);
        // The value from when the editor opened wins over the setting now (`restoreTopmost` is captured).
        assert_eq!(play(true, &[(EditorOpened, true), (EditorClosed { stayed_on_top: true }, false)]), vec![false, true]);
        // A job still running when the editor opened: the editor puts the bar back on top, the job's end keeps it there.
        assert_eq!(
            play(true, &[(JobStarted, true), (EditorOpened, true), (EditorClosed { stayed_on_top: true }, true), (JobDone, true)]),
            vec![false, false, true, true]
        );
    }

    #[test]
    fn a_job_is_done_when_its_token_is_dropped() {
        let (done, wait) = crate::jobs::JobDone::new();
        assert!(!wait.is_done());
        let held = Some(done);
        assert!(!wait.is_done());
        drop(held);
        assert!(wait.is_done());
        // A job that never takes the token is done before the caller looks.
        let (done, wait) = crate::jobs::JobDone::new();
        drop(done);
        assert!(wait.is_done());
    }

    #[test]
    fn tooltips_go_above_the_item_and_stay_on_screen() {
        let area = (0.0, 0.0, 1920.0, 1080.0);
        assert_eq!(tooltip_origin((100.0, 500.0, 34.0, 34.0), (80.0, 26.0), area), (77.0, 470.0));
        // No room above: below.
        assert_eq!(tooltip_origin((100.0, 10.0, 34.0, 34.0), (80.0, 26.0), area), (77.0, 48.0));
        // Kept inside the monitor horizontally.
        assert_eq!(tooltip_origin((1900.0, 500.0, 20.0, 34.0), (80.0, 26.0), area), (1840.0, 470.0));
        assert_eq!(tooltip_origin((0.0, 500.0, 20.0, 34.0), (80.0, 26.0), area), (0.0, 470.0));
    }

    #[test]
    fn a_tooltip_centred_at_a_half_pixel_goes_to_the_pixel_before_it() {
        // The C# toolbar's first button (x 940..973 on screen) and its 105px "Capture region" tooltip: 904, not 905.
        let (x, _) = tooltip_origin((940.0, 523.0, 34.0, 34.0), (105.0, 32.0), (0.0, 0.0, 1920.0, 1032.0));
        assert_eq!((x, popup_pixel(x)), (904.5, 904));
        // Whole pixels stay where they are, a hair under one included; left of the primary monitor it goes toward 0.
        assert_eq!((popup_pixel(904.0), popup_pixel(903.9999)), (904, 904));
        assert_eq!(popup_pixel(-904.5), -904);
    }
}
