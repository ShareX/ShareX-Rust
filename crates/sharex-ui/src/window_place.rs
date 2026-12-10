//! Where a window opens.

use gpui::{App, Bounds, DisplayId, Pixels, Size};

/// A display's work area and frame, in device pixels, for placing a window on it ([`centered`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct DisplayMetrics {
    /// The work area: left, top, width, height.
    pub area: (i32, i32, i32, i32),
    /// Device pixels a pixel.
    pub scale: f32,
    /// What a titled, resizable window's frame adds to its client area: width, height (`GetWindowRect` against
    /// `GetClientRect`, invisible resize borders included).
    pub frame: (i32, i32),
    /// What the frame adds to the height of a window that draws its own title bar ([`centered_with_own_title_bar`]):
    /// the 1 px top border Avalonia keeps above its client area and the bottom border, invisible resize border included
    /// (9 at 100%).
    pub own_title_bar_frame: i32,
    /// The largest window Windows makes (`SM_CXMAXTRACK`, `SM_CYMAXTRACK`): a window asked to be larger is cut to it,
    /// and Avalonia centres the frame it ends up with (1100 device pixels high on a 1080px screen at 100%).
    pub max_track: (i32, i32),
}

impl DisplayMetrics {
    /// The metrics for a window that draws its own title bar (`appears_transparent`): its frame keeps only a 1 px border
    /// at the top, as Avalonia's does (`sys::windows`), so the frame adds the side borders, that one and the bottom one
    /// (16x9 at 100%).
    fn own_title_bar(self) -> Self {
        DisplayMetrics { frame: (self.frame.0, self.own_title_bar_frame), ..self }
    }
}

/// Bounds for a window of client `size` centred on the display `display_id` (the primary display when `None`), where
/// Avalonia's `WindowStartupLocation.CenterScreen` puts a window of that client size: GPUI's `Bounds::centered` centres
/// the client area and rounds it to device pixels, which on Windows leaves the window 1px lower (#975 row 8) and, for
/// an odd difference in width, 1px further right than the reference.
///
/// Where the frame can't be known before the window opens (X11, macOS), this is `Bounds::centered`. On X11 the window
/// is then put where Avalonia's X11 backend centres it, before it is mapped ([`Startup`]).
pub fn centered(display_id: Option<DisplayId>, size: Size<Pixels>, cx: &App) -> Bounds<Pixels> {
    startup(place(display_id, size, cx, centred_origin), Startup::CenterScreen)
}

/// [`centered`] on the screen `target` (`DesktopServices.PlaceOnScreen`, which makes the window `CenterScreen` with its
/// position at that screen's working area): on its display on Windows and macOS, and on its monitor on X11, where GPUI
/// has one display for every monitor ([`Startup::CenterScreenOn`]).
pub fn centered_on_screen(target: TargetScreen, size: Size<Pixels>, cx: &App) -> Bounds<Pixels> {
    startup(place(target.display, size, cx, centred_origin), target.startup())
}

/// [`centered_with_own_title_bar`] on the screen `target`, as [`centered_on_screen`] places a window.
pub fn centered_with_own_title_bar_on_screen(target: TargetScreen, size: Size<Pixels>, cx: &App) -> Bounds<Pixels> {
    startup(place(target.display, size, cx, |metrics, client| centred_origin(metrics.own_title_bar(), client)), target.startup())
}

/// A screen to open a window on (the `screen` of `DesktopServices.PlaceOnScreen`): its GPUI display and, on X11, where
/// GPUI has one display for the whole desktop, the monitor's bounds in desktop pixels (`None` elsewhere).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TargetScreen {
    pub display: Option<DisplayId>,
    pub monitor: Option<(i32, i32, i32, i32)>,
}

impl TargetScreen {
    /// The startup location of a window that `PlaceOnScreen` put on this screen.
    fn startup(self) -> Startup {
        self.monitor.map_or(Startup::CenterScreen, Startup::CenterScreenOn)
    }

    /// Whether this is the screen `other` names: the same monitor where both know theirs (X11), else the same display.
    pub fn is(self, other: TargetScreen) -> bool {
        match (self.monitor, other.monitor) {
            (Some(a), Some(b)) => a == b,
            _ => self.display == other.display,
        }
    }
}

/// The screen a window is on (`Screens.ScreenFromTopLevel`): its display, and on X11 the monitor with the largest part
/// of its frame. `None` where the window is known not to be on screen (X11: unmapped or minimized, which is how ShareX
/// hides a window there) or, on X11, on no monitor.
pub fn screen_of(window: &gpui::Window, cx: &App) -> Option<TargetScreen> {
    let display = window.display(cx).map(|d| d.id());
    match crate::sys::monitor_of(window) {
        // X11: the monitor, when the window is on screen and on one.
        Some(monitor) => monitor.map(|monitor| TargetScreen { display, monitor: Some(monitor) }),
        None => Some(TargetScreen { display, monitor: None }),
    }
}

/// The screen under the pointer where it is read here: on X11, the monitor that holds it, on the display GPUI has for
/// the whole desktop. `None` elsewhere (on Windows the app finds the pointer's display itself) and off every monitor.
pub fn pointer_screen(cx: &App) -> Option<TargetScreen> {
    let monitor = crate::sys::monitor_at_pointer()?;
    Some(TargetScreen { display: cx.primary_display().map(|d| d.id()), monitor: Some(monitor) })
}

/// A screen a window can be placed on by a remembered position (`ApplySavedWindowState`): its bounds in the unit a
/// position is remembered in ([`remembered_position`]) and the screen it is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlacementScreen {
    pub bounds: (f32, f32, f32, f32),
    pub target: TargetScreen,
}

/// The screens a window can be placed on by position (`Screens.All`): GPUI's displays in GPUI pixels, and on X11, where
/// GPUI has one display for the whole desktop, its monitors (RandR) in desktop pixels, the unit Avalonia remembers a
/// position in there (`PixelPoint`).
pub fn placement_screens(cx: &App) -> Vec<PlacementScreen> {
    let displays = cx.displays();
    if let Some((monitors, display)) = crate::sys::monitors().zip(cx.primary_display().or_else(|| displays.first().cloned())) {
        return monitors
            .iter()
            .map(|&(x, y, w, h)| PlacementScreen {
                bounds: (x as f32, y as f32, w as f32, h as f32),
                target: TargetScreen { display: Some(display.id()), monitor: Some((x, y, w, h)) },
            })
            .collect();
    }
    let rect = |b: Bounds<Pixels>| (f32::from(b.origin.x), f32::from(b.origin.y), f32::from(b.size.width), f32::from(b.size.height));
    displays.iter().map(|d| PlacementScreen { bounds: rect(d.bounds()), target: TargetScreen { display: Some(d.id()), monitor: None } }).collect()
}

/// [`centered`] for a window that draws its own title bar (`TitlebarOptions::appears_transparent`; the main window and
/// the editors, `ExtendClientAreaToDecorationsHint` in the reference): its outer rectangle, which is the client area
/// with the side and bottom borders around it, is centred.
pub fn centered_with_own_title_bar(display_id: Option<DisplayId>, size: Size<Pixels>, cx: &App) -> Bounds<Pixels> {
    startup(place(display_id, size, cx, |metrics, client| centred_origin(metrics.own_title_bar(), client)), Startup::CenterScreen)
}

/// Bounds for a window of client `size` centred on its owner, whose window rectangle is `owner` (desktop pixels,
/// `GetWindowRect`, as [`crate::native::placed_window_rect`] gives it) on the display `display_id`, where Avalonia's
/// `WindowStartupLocation.CenterOwner` puts it: centred on the owner's frame and kept inside the work area of the
/// owner's display where it fits. Without an owner rectangle this is [`centered`] (Avalonia falls back to
/// `CenterScreen` without an owner). Where the frame can't be known before the window opens (X11, macOS), this is
/// `Bounds::centered`; on X11 the window is then put where Avalonia's X11 backend centres it on its owner, and made
/// the owner's (`WM_TRANSIENT_FOR`), before it is mapped ([`Startup`]).
pub fn centered_on_owner(owner: Option<(i32, i32, i32, i32)>, display_id: Option<DisplayId>, size: Size<Pixels>, cx: &App) -> Bounds<Pixels> {
    match owner {
        Some(owner) => centered_on_owner_in_points(owner, display_id, size, cx)
            .unwrap_or_else(|| startup(place(display_id, size, cx, move |metrics, client| owner_origin(metrics, owner, client)), Startup::CenterOwner(owner))),
        None => centered(display_id, size, cx),
    }
}

/// [`centered_on_owner`] where the owner's rectangle is in GPUI's points ([`crate::native::OWNER_RECT_IN_POINTS`],
/// macOS): the window's frame (its client area under a title bar of [`crate::native::title_bar_height`]) centred on the
/// owner's frame and kept inside the visible area of the display `display_id`, which GPUI gives in the same points. GPUI
/// there opens a window with its frame's top left corner at the origin it is given. `None` elsewhere, and when the
/// display is unknown.
fn centered_on_owner_in_points(owner: (i32, i32, i32, i32), display_id: Option<DisplayId>, size: Size<Pixels>, cx: &App) -> Option<Bounds<Pixels>> {
    if !crate::native::OWNER_RECT_IN_POINTS {
        return None;
    }
    let display = display_id.and_then(|id| cx.find_display(id)).or_else(|| cx.primary_display())?;
    let area = whole_points(display.visible_bounds());
    // The frame, title bar included, is no larger than the area: a client area that asks for more is cut to what is
    // left of it under the title bar.
    let title_bar = crate::native::title_bar_height();
    let visible = display.visible_bounds().size;
    let (w, h) = client_fitting_area((f32::from(size.width), f32::from(size.height)), (f32::from(visible.width), f32::from(visible.height)), title_bar);
    let size = Size { width: gpui::px(w), height: gpui::px(h) };
    let frame = ((f32::from(size.width)).ceil() as i32, (f32::from(size.height) + title_bar).ceil() as i32);
    let (x, y) = centered_frame_on_owner(owner, frame, area);
    Some(Bounds::new(gpui::point(gpui::px(x as f32), gpui::px(y as f32)), size))
}

/// A client area of `size` cut so that its frame, `title_bar` taller, is no larger than the `visible` area.
fn client_fitting_area(size: (f32, f32), visible: (f32, f32), title_bar: f32) -> (f32, f32) {
    (size.0.min(visible.0), size.1.min((visible.1 - title_bar).max(0.0)))
}

/// GPUI bounds as whole points (x, y, width, height).
fn whole_points(bounds: Bounds<Pixels>) -> (i32, i32, i32, i32) {
    let round = |v: Pixels| f32::from(v).round() as i32;
    (round(bounds.origin.x), round(bounds.origin.y), round(bounds.size.width), round(bounds.size.height))
}

/// Where a window frame of `frame` size (width, height) goes to be centred on `owner`'s frame (`PixelRect.CenterRect`,
/// which drops the half pixel) and then kept inside `area`, the work area of the owner's display, on each axis where it
/// fits there (`ApplyScreenConstraint`): Avalonia's `CenterOwner`, in whatever unit the rectangles share (device pixels
/// on Windows, points on macOS). The top left corner of the frame.
pub fn centered_frame_on_owner(owner: (i32, i32, i32, i32), frame: (i32, i32), area: (i32, i32, i32, i32)) -> (i32, i32) {
    constrain(center_rect(owner, frame), frame, area)
}

/// `bounds` that the caller worked out itself for a window centred on `owner` (its window rectangle in desktop pixels),
/// noted so the window is centred on it as it opens where that is done then ([`Startup::CenterOwner`], X11). Returns
/// `bounds`; nothing changes on the other platforms.
pub fn opens_centered_on(bounds: Bounds<Pixels>, owner: (i32, i32, i32, i32)) -> Bounds<Pixels> {
    startup(bounds, Startup::CenterOwner(owner))
}

/// Bounds of client `size` for a window that opens at a remembered position (`ApplySavedWindowState`:
/// `WindowStartupLocation.Manual` and `Position`), `position` as [`remembered_position`] gave it. On X11 that is the
/// frame's top left corner in desktop pixels, which is put there before the window is mapped ([`Startup::Manual`]), as
/// Avalonia's X11 backend does; GPUI there creates the window at the origin it is given but leaves it to the window
/// manager, which places it where it likes (#1243). Elsewhere it is the origin of GPUI's bounds, given as it is.
pub fn opens_at_saved_position(position: (i32, i32), size: Size<Pixels>, cx: &App) -> Bounds<Pixels> {
    let (x, y) = position;
    let gpui_px = |scale: f32| Bounds { origin: gpui::point(gpui::px(x as f32 / scale), gpui::px(y as f32 / scale)), size };
    let display = cx.primary_display().or_else(|| cx.displays().first().cloned());
    match display.filter(|_| crate::sys::monitors().is_some()) {
        Some(display) => startup(gpui_px(crate::sys::desktop_scale(display.bounds())), Startup::Manual(position)),
        None => gpui_px(1.0),
    }
}

/// [`opens_at_saved_position`] where `ApplySavedWindowState` puts a window that keeps a `WindowState` (History, Image
/// history, OCR): at its remembered `location` when that isn't (0,0) (`Location.IsEmpty`) and is on a screen
/// ([`placement_screens`], `Screens.ScreenFromPoint`); `None` leaves the window where it starts.
pub fn at_saved_location(location: (i32, i32), size: Size<Pixels>, cx: &App) -> Option<Bounds<Pixels>> {
    let screens: Vec<_> = placement_screens(cx).iter().map(|s| s.bounds).collect();
    saved_location_on_screen(location, &screens).then(|| opens_at_saved_position(location, size, cx))
}

/// Where the main window's `RestoreWindowBounds` puts it, a window of client `size` that draws its own title bar: at
/// its remembered `location` when that isn't (0,0) (`Point.IsEmpty`) and the window there meets a screen (`IsOnScreen`:
/// its rectangle intersects one). On Windows `location` is the frame's top left corner in desktop pixels, as Avalonia
/// keeps `Position` and [`remembered_frame_position`] gives it, and the screens are the monitors' work areas; GPUI is
/// given the client origin that puts the frame there ([`client_origin`]). On X11 it is placed as
/// [`opens_at_saved_position`] does. Elsewhere `location` is GPUI's own origin. `None` leaves the window where it starts.
pub fn at_saved_frame_position_with_own_title_bar(location: (i32, i32), size: Size<Pixels>, cx: &App) -> Option<Bounds<Pixels>> {
    if location == (0, 0) {
        return None;
    }
    let metrics: Vec<DisplayMetrics> = cx.displays().iter().filter_map(|d| crate::sys::display_metrics(d.id(), d.visible_bounds())).map(DisplayMetrics::own_title_bar).collect();
    if metrics.is_empty() {
        return at_saved_location_meeting_a_screen(location, size, cx);
    }
    let client = (f32::from(size.width), f32::from(size.height));
    let on = |m: &&DisplayMetrics| {
        let (w, h) = frame_size(**m, client);
        let (ax, ay, aw, ah) = m.area;
        rect_meets_a_screen((location.0 as f32, location.1 as f32, w as f32, h as f32), &[(ax as f32, ay as f32, aw as f32, ah as f32)])
    };
    let m = *metrics.iter().find(on)?;
    let (x, y) = client_origin(m, location);
    let (w, h) = (client_length(client.0, m.scale), client_length(client.1, m.scale));
    Some(Bounds::new(gpui::point(gpui::px(x), gpui::px(y)), gpui::size(gpui::px(w), gpui::px(h))))
}

/// The position to remember for a window that [`at_saved_frame_position_with_own_title_bar`] puts back: on Windows its
/// frame's top left corner in desktop pixels (`GetWindowRect`, Avalonia's `Position`), on X11 [`remembered_position`];
/// `None` elsewhere, where the caller keeps the origin of GPUI's bounds.
pub fn remembered_frame_position(window: &gpui::Window) -> Option<(i32, i32)> {
    remembered_position(window).or_else(|| crate::native::window_rect(window).map(|(x, y, _, _)| (x, y)))
}

/// [`placement_screens`] in the unit [`remembered_frame_position`] keeps a position in: on Windows the monitors'
/// bounds in desktop pixels, as Avalonia's `Screen.Bounds` (GPUI gives each display's bounds divided by its scale), so a
/// remembered frame position is checked against them at any scale; elsewhere as [`placement_screens`] gives them.
pub fn frame_placement_screens(cx: &App) -> Vec<PlacementScreen> {
    let mut screens = placement_screens(cx);
    for screen in &mut screens {
        // X11's monitors are already in desktop pixels.
        if screen.target.monitor.is_some() {
            continue;
        }
        let Some(display) = screen.target.display.and_then(|id| cx.find_display(id)) else { continue };
        if let Some(m) = crate::sys::display_metrics(display.id(), display.visible_bounds()) {
            screen.bounds = desktop_bounds(screen.bounds, m.scale);
        }
    }
    screens
}

/// A display's bounds as GPUI gives them on Windows (desktop pixels divided by the display's `scale`) back in desktop
/// pixels.
fn desktop_bounds((x, y, w, h): (f32, f32, f32, f32), scale: f32) -> (f32, f32, f32, f32) {
    ((x * scale).round(), (y * scale).round(), (w * scale).round(), (h * scale).round())
}

/// Bounds of client `size` for a window with the system's title bar that opens with its frame's top left corner at a
/// remembered `location` (`WindowStartupLocation.Manual` and `Position`, as [`remembered_frame_position`] gives it), on
/// the display `display_id`. On Windows that is in desktop pixels with the invisible resize border included, as
/// Avalonia keeps `Position`, so a position either app wrote opens the window at the same pixel; GPUI is given the
/// client origin that puts the frame there ([`client_origin`]). On X11 it is [`opens_at_saved_position`]; elsewhere
/// (macOS) `location` is GPUI's own origin.
pub fn opens_at_saved_frame_position(location: (i32, i32), display_id: Option<DisplayId>, size: Size<Pixels>, cx: &App) -> Bounds<Pixels> {
    let display = display_id.and_then(|id| cx.find_display(id)).or_else(|| cx.primary_display());
    if display.and_then(|d| crate::sys::display_metrics(d.id(), d.visible_bounds())).is_some() {
        return place(display_id, size, cx, |m, _| client_origin(m, location));
    }
    opens_at_saved_position(location, size, cx)
}

/// `EditorWindow.TryAutoSize` once a window has measured the client `size` its content wants: when the window's frame
/// at that size is larger than its screen's work area the window is maximized; otherwise it is made normal at that
/// size, its frame centred in the work area (`PixelRect` arithmetic, halves dropped). On Windows that is done in desktop
/// pixels with the display's own frame. On macOS, X11 and Wayland the frame isn't known, so the client size is checked
/// against the display's visible area and the window is made normal at that size where it is (macOS keeps its top left
/// corner; on X11 and Wayland the window manager places it).
pub fn auto_size_window(window: &mut gpui::Window, size: Size<Pixels>, cx: &mut App) {
    let display = window.display(cx);
    let client = (f32::from(size.width), f32::from(size.height));
    if let Some(m) = display.as_ref().and_then(|d| crate::sys::display_metrics(d.id(), d.visible_bounds())) {
        let outer = ((client.0 * m.scale).ceil() as i32 + m.frame.0, (client.1 * m.scale).ceil() as i32 + m.frame.1);
        let (_, _, aw, ah) = m.area;
        if outer.0 > aw || outer.1 > ah {
            if !window.is_maximized() {
                window.zoom_window();
            }
            return;
        }
        let (x, y) = center_rect(m.area, outer);
        crate::native::set_normal_window_rect(window, (x, y, outer.0, outer.1), cx);
        return;
    }
    let fits = display.is_none_or(|d| {
        let visible = d.visible_bounds();
        client.0 <= f32::from(visible.size.width) && client.1 <= f32::from(visible.size.height)
    });
    if !fits {
        if !window.is_maximized() {
            window.zoom_window();
        }
        return;
    }
    crate::native::restore_and_resize(window, size);
}

/// [`opens_at_saved_position`] at a remembered `location` when that isn't (0,0) and the window there, of client `size`,
/// meets a screen (`IsOnScreen`); for [`at_saved_frame_position_with_own_title_bar`] where the frame isn't known before
/// the window opens.
fn at_saved_location_meeting_a_screen(location: (i32, i32), size: Size<Pixels>, cx: &App) -> Option<Bounds<Pixels>> {
    let screens: Vec<_> = placement_screens(cx).iter().map(|s| s.bounds).collect();
    // On X11 a position is in desktop pixels, so the size is too.
    let scale = crate::sys::monitors().zip(cx.primary_display().or_else(|| cx.displays().first().cloned())).map_or(1.0, |(_, d)| crate::sys::desktop_scale(d.bounds()));
    let rect = (location.0 as f32, location.1 as f32, f32::from(size.width) * scale, f32::from(size.height) * scale);
    (location != (0, 0) && rect_meets_a_screen(rect, &screens)).then(|| opens_at_saved_position(location, size, cx))
}

/// Whether `rect` (x, y, width, height) shares an area with one of `screens` (`PixelRect.Intersects`: touching edges
/// don't count).
pub(crate) fn rect_meets_a_screen(rect: (f32, f32, f32, f32), screens: &[(f32, f32, f32, f32)]) -> bool {
    let (x, y, w, h) = rect;
    screens.iter().any(|&(sx, sy, sw, sh)| x < sx + sw && sx < x + w && y < sy + sh && sy < y + h)
}

/// Whether a remembered `location` is used: it isn't (0,0) and a screen's bounds hold it (right and bottom edges out).
pub(crate) fn saved_location_on_screen(location: (i32, i32), screens: &[(f32, f32, f32, f32)]) -> bool {
    let (x, y) = (location.0 as f32, location.1 as f32);
    location != (0, 0) && screens.iter().any(|&(sx, sy, sw, sh)| x >= sx && y >= sy && x < sx + sw && y < sy + sh)
}

/// `window.window_bounds()` as a window remembers them (`SaveWindowState`) for [`at_saved_location`] or GPUI to open it
/// at again: on macOS GPUI opens a window at its content size but reports its frame, so a size saved from the frame
/// grew by the title bar each time the window opened (History: 764, 796, 828 points high). There the windowed size is
/// the content size, as Avalonia's `ClientSize` is. The origin is the frame's top left corner everywhere, where GPUI
/// puts a window it opens.
pub fn saved_window_bounds(window: &gpui::Window) -> gpui::WindowBounds {
    saved_bounds(window.window_bounds(), window.viewport_size(), crate::sys::BOUNDS_INCLUDE_TITLE_BAR)
}

fn saved_bounds(bounds: gpui::WindowBounds, content: Size<Pixels>, frame_reported: bool) -> gpui::WindowBounds {
    match bounds {
        gpui::WindowBounds::Windowed(b) if frame_reported => gpui::WindowBounds::Windowed(Bounds { origin: b.origin, size: content }),
        other => other,
    }
}

/// The position to remember for a window (Avalonia's `Window.Position`, saved by `SaveWindowState`) where GPUI's own
/// bounds don't give it: on X11, its frame's top left corner in desktop pixels, as Avalonia's X11 backend keeps it (a
/// `PixelPoint`) and where [`opens_at_saved_position`] puts it back. Desktop pixels keep every position exactly at any
/// scale (an odd one at 2x has no whole GPUI pixel), and read the positions C# wrote. GPUI's X11 backend takes its
/// bounds' origin from each `ConfigureNotify`, which for a window in a frame is the client area's place inside the
/// frame, so that origin can't be saved there. `None` elsewhere, where the caller keeps the origin of GPUI's bounds.
pub fn remembered_position(window: &gpui::Window) -> Option<(i32, i32)> {
    crate::sys::frame_rect(window).map(|(x, y, _, _)| (x, y))
}

/// A window's normal placement to remember on X11, without the frame positions [`NormalFrames`] keeps: its position
/// ([`remembered_position`]) and client size, while it is neither maximized nor full screen. `None` otherwise, and on
/// the other platforms, where GPUI's bounds give it.
pub fn normal_placement(window: &gpui::Window) -> Option<((i32, i32), Size<Pixels>)> {
    let position = remembered_position(window)?;
    (!is_maximized(window) && !window.is_fullscreen()).then(|| (position, window.bounds().size))
}

/// The frame positions (desktop pixels) a window had at the GPUI bounds it was last seen normal at, on X11. GPUI's
/// X11 backend gives a maximized or full screen window the bounds it restores to (`WindowBounds::Maximized(restore)`,
/// ShareX's copy of GPUI Fast's Linux platform, #803), and those name where its frame was then; a restore rectangle seen
/// with none of them takes the frame's offset from GPUI's origin the newest one had (`SaveNormalWindowPlacement` keeps the frame's
/// position, #1243).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct NormalFrames {
    /// Newest last.
    seen: [Option<SeenFrame>; 4],
}

/// The most a window's frame reaches above or left of its client area, in desktop pixels.
const DECORATION: i32 = 256;

/// GPUI's bounds of a normal window and its frame's position then.
type SeenFrame = (Bounds<Pixels>, (i32, i32));

impl NormalFrames {
    /// The window was normal at `bounds`, its frame at `frame`.
    pub fn note(&mut self, bounds: Bounds<Pixels>, frame: (i32, i32)) {
        if self.seen[3] == Some((bounds, frame)) {
            return;
        }
        self.seen.rotate_left(1);
        self.seen[3] = Some((bounds, frame));
    }

    /// Where the frame of a window restored to `restore` goes, at `scale`.
    pub fn frame_of(&self, restore: Bounds<Pixels>, scale: f32) -> Option<(i32, i32)> {
        let seen = || self.seen.iter().rev().flatten();
        // The same bounds first: GPUI's origin may stay put while the window is resized (and maximized).
        if let Some((_, frame)) = seen().find(|(b, _)| *b == restore) {
            return Some(*frame);
        }
        // Otherwise the frame's offset from GPUI's origin. That origin is in desktop coordinates after a synthetic
        // `ConfigureNotify` (the frame sits a border and a title bar above and left of the client), but inside the
        // frame after a real one that didn't resize, which gives an offset as far out as the frame itself: only an
        // offset the size of a frame's decoration is used.
        let px = |v: Pixels| (f32::from(v) * scale).round() as i32;
        let offset = |(b, f): &SeenFrame| (f.0 - px(b.origin.x), f.1 - px(b.origin.y));
        let decoration = |d: i32| (-DECORATION..=DECORATION / 4).contains(&d);
        let (dx, dy) = seen().map(offset).find(|&(dx, dy)| decoration(dx) && decoration(dy))?;
        Some((px(restore.origin.x) + dx, px(restore.origin.y) + dy))
    }
}

/// What a window on X11 says of its normal placement now ([`x11_normal`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum X11Normal {
    /// Normal now: its frame's position and client size.
    Now((i32, i32), Size<Pixels>),
    /// Maximized or full screen (or restored before its geometry came): where it goes back to, from GPUI's restore
    /// rectangle.
    Restore((i32, i32), Size<Pixels>),
    /// Nothing to take: the last normal placement seen stays.
    Keep,
}

/// [`X11Normal`] of `window`, with `frames` kept up to date. `None` off X11.
///
/// The window manager's maximize can come as geometry before its state, so a normal sample may be the maximized
/// bounds; once GPUI has the state its restore rectangle replaces it.
pub fn x11_normal(window: &gpui::Window, frames: &mut NormalFrames) -> Option<X11Normal> {
    let frame = remembered_position(window)?;
    let bounds = window.bounds();
    Some(x11_normal_of(window.window_bounds(), bounds, frame, is_maximized(window), window.scale_factor(), frames))
}

fn x11_normal_of(
    reported: gpui::WindowBounds,
    bounds: Bounds<Pixels>,
    frame: (i32, i32),
    wm_maximized: bool,
    scale: f32,
    frames: &mut NormalFrames,
) -> X11Normal {
    let restore = |r: Bounds<Pixels>, frames: &NormalFrames| match frames.frame_of(r, scale) {
        Some(position) => X11Normal::Restore(position, r.size),
        None => X11Normal::Keep,
    };
    match reported {
        // A window never seen normal reports where it is.
        gpui::WindowBounds::Maximized(r) | gpui::WindowBounds::Fullscreen(r) if r != bounds => restore(r, frames),
        gpui::WindowBounds::Maximized(_) | gpui::WindowBounds::Fullscreen(_) => X11Normal::Keep,
        // Restored, before its normal geometry came.
        gpui::WindowBounds::Windowed(r) if r != bounds => restore(r, frames),
        // GPUI hasn't read the maximized state the window manager has set.
        gpui::WindowBounds::Windowed(_) if wm_maximized => X11Normal::Keep,
        gpui::WindowBounds::Windowed(_) => {
            frames.note(bounds, frame);
            X11Normal::Now(frame, bounds.size)
        }
    }
}

/// A normal placement as `SaveNormalWindowSize` stores it: the position and the size, whole pixels.
pub type SavedNormal = ((i32, i32), (i32, i32));

/// What `SaveNormalWindowSize` keeps of a window as it moves and resizes, and whether it is maximized, sampled where
/// GPUI keeps no restore rectangle and its maximized state can lag the window manager's (X11) ([`Self::sample`]).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TrackedPlacement {
    /// The last normal placement seen: the frame's position (desktop pixels) and the client size (GPUI pixels).
    pub normal: Option<((i32, i32), Size<Pixels>)>,
    pub maximized: bool,
    /// The frame positions that place GPUI's restore rectangle.
    pub frames: NormalFrames,
}

impl TrackedPlacement {
    /// A window that opens maximized or not; its normal placement isn't known yet.
    pub fn opening(maximized: bool) -> Self {
        TrackedPlacement { normal: None, maximized, frames: NormalFrames::default() }
    }

    /// Samples the window on X11 (`OnResized`, `OnPositionChanged`): a normal window's placement, and whether it is
    /// maximized. Returns `false`, and changes nothing, elsewhere.
    pub fn sample(&mut self, window: &gpui::Window) -> bool {
        let Some(normal) = x11_normal(window, &mut self.frames) else { return false };
        self.maximized = is_maximized(window);
        if let X11Normal::Now(position, size) | X11Normal::Restore(position, size) = normal {
            self.normal = Some((position, size));
        }
        true
    }

    /// `SaveWindowState`: the normal position and size to remember (`None` keeps the saved ones: the window was never
    /// seen normal), the size rounded as `SaveNormalWindowSize` does (`Math.Round`, halves to even), and whether it is
    /// maximized.
    pub fn to_save(&self) -> (Option<SavedNormal>, bool) {
        let round = |v: Pixels| f32::from(v).round_ties_even() as i32;
        let normal = self.normal.map(|(position, size)| (position, (round(size.width), round(size.height))));
        (normal, self.maximized)
    }
}

/// Whether the window is maximized, for remembering its normal placement: on X11 as the window manager has it now
/// (GPUI's own state can lag the maximized geometry it has already reported, which would be taken for the normal
/// placement), elsewhere as GPUI says.
pub fn is_maximized(window: &gpui::Window) -> bool {
    crate::sys::wm_maximized(window).unwrap_or_else(|| window.is_maximized())
}

/// `WindowBounds::Maximized(bounds)` for a window that opens maximized (`WindowState.Maximized`), restoring to
/// `bounds`. On X11 the window's `_NET_WM_STATE` says so before it is mapped, as Avalonia's X11 backend does (the EWMH
/// has a client set the property on a window that isn't mapped yet): GPUI asks the window manager to maximize it with
/// a client message before the map, which window managers ignore for a window they don't have yet (#1248).
pub fn maximized(bounds: Bounds<Pixels>) -> gpui::WindowBounds {
    crate::sys::note_maximized(bounds);
    gpui::WindowBounds::Maximized(bounds)
}

/// Where a window is placed as it opens (Avalonia's `WindowStartupLocation`), for the platforms where that is done
/// after GPUI has made the window ([`crate::sys::note_startup`], X11).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Startup {
    /// `Manual` at a remembered `Position`: the frame's top left corner, in desktop pixels.
    Manual((i32, i32)),
    /// `CenterScreen`: on the screen that holds the window's position, (0,0) for a new window, else the primary one.
    CenterScreen,
    /// `CenterScreen` for a window that `DesktopServices.PlaceOnScreen` put on the monitor with these bounds (desktop
    /// pixels): its position is that monitor's working area's top left corner, so it opens there. As `CenterScreen`
    /// when no monitor has these bounds any more.
    CenterScreenOn((i32, i32, i32, i32)),
    /// `CenterOwner`, over the owner's window rectangle (desktop pixels, its frame included).
    CenterOwner((i32, i32, i32, i32)),
}

/// Notes that the window about to open with `bounds` is placed as `startup` says, and returns `bounds`.
fn startup(bounds: Bounds<Pixels>, startup: Startup) -> Bounds<Pixels> {
    crate::sys::note_startup(bounds, startup);
    bounds
}

/// A monitor as Avalonia lists it (`Screen`): its bounds and its working area (the bounds without the panels), in
/// desktop pixels, and whether it is the primary one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Screen {
    pub bounds: (i32, i32, i32, i32),
    pub working_area: (i32, i32, i32, i32),
    pub primary: bool,
}

/// `PixelRect.ContainsExclusive`: the right and bottom edges are outside.
fn contains(rect: (i32, i32, i32, i32), (x, y): (i32, i32)) -> bool {
    x >= rect.0 && x < rect.0 + rect.2 && y >= rect.1 && y < rect.1 + rect.3
}

/// `ScreenHelper.ScreenFromPoint`: the first screen whose bounds hold `point`.
pub(crate) fn screen_from_point(screens: &[Screen], point: (i32, i32)) -> Option<&Screen> {
    screens.iter().find(|s| contains(s.bounds, point))
}

/// `ScreenHelper.ScreenFromRect`: the screen with the largest part of `rect` on it, none when it is on none.
pub(crate) fn screen_from_rect(screens: &[Screen], rect: (i32, i32, i32, i32)) -> Option<&Screen> {
    let mut best: Option<&Screen> = None;
    let mut most = 0i64;
    for s in screens {
        let (sx, sy, sw, sh) = s.bounds;
        let (left, top) = (rect.0.clamp(sx, sx + sw), rect.1.clamp(sy, sy + sh));
        let (right, bottom) = ((rect.0 + rect.2).clamp(sx, sx + sw), (rect.1 + rect.3).clamp(sy, sy + sh));
        let area = i64::from(right - left) * i64::from(bottom - top);
        if area > most {
            most = area;
            best = Some(s);
        }
    }
    best
}

/// `ApplyScreenConstraint`: `origin` moved inside `area` on each axis where a rectangle of `size` fits there.
fn constrain(origin: (i32, i32), size: (i32, i32), area: (i32, i32, i32, i32)) -> (i32, i32) {
    let (ax, ay, aw, ah) = area;
    let (mut x, mut y) = origin;
    if ax <= ax + aw - size.0 {
        x = x.clamp(ax, ax + aw - size.0);
    }
    if ay <= ay + ah - size.1 {
        y = y.clamp(ay, ay + ah - size.1);
    }
    (x, y)
}

/// Where Avalonia's `Window.SetWindowStartupLocation` puts a window whose frame isn't known yet: the top left corner it
/// asks for, in desktop pixels, for a window of `size` (its client area in device pixels). That is how it places a
/// window on X11, where it runs before the window is mapped, so the window has no `_NET_FRAME_EXTENTS` yet
/// (`FrameSize` is null) and the client area alone is centred; the window manager then puts the frame's top left
/// corner there (`NorthWest` gravity), so the frame hangs over to the right and below by its own size.
/// - `CenterScreen`: on the screen that holds (0,0), where a new window's `Position` is before it is placed, else on the
///   primary screen, centred in its working area, and moved inside it if that left the window's corner off every screen.
/// - `CenterOwner`: centred on the owner's frame, then inside the working area of the owner's screen where it fits.
///
/// - `Manual`: the position as it is, on a screen or not (`ApplySavedWindowState` checked that it is on one).
///
/// `None` when there is no screen to place it on: the window is left where it is.
pub fn unframed_origin(startup: Startup, screens: &[Screen], size: (i32, i32)) -> Option<(i32, i32)> {
    match startup {
        Startup::Manual(position) => Some(position),
        Startup::CenterScreen => center_screen(screens, (0, 0), size),
        Startup::CenterScreenOn(monitor) => {
            // `window.Position = screen.WorkingArea.Position`: the new window's position, which `CenterScreen` then uses.
            let position = screens.iter().find(|s| s.bounds == monitor).map_or((0, 0), |s| (s.working_area.0, s.working_area.1));
            center_screen(screens, position, size)
        }
        Startup::CenterOwner(owner) => {
            let origin = center_rect(owner, size);
            Some(match screen_from_rect(screens, owner) {
                Some(screen) => constrain(origin, size, screen.working_area),
                None => origin,
            })
        }
    }
}

/// `CenterScreen` for a window at `position`: on the screen that holds it, else on the primary one, centred in its
/// working area, and moved inside it if that left the window's corner off every screen. `None` without either.
fn center_screen(screens: &[Screen], position: (i32, i32), size: (i32, i32)) -> Option<(i32, i32)> {
    let screen = screen_from_point(screens, position).or_else(|| screens.iter().find(|s| s.primary))?;
    let origin = center_rect(screen.working_area, size);
    Some(match screen_from_point(screens, origin) {
        Some(_) => origin,
        None => constrain(origin, size, screen.working_area),
    })
}

/// Where a window that sizes to its content goes once it has opened (the start screen's `FitToWorkingArea`), for a
/// window with its frame's top left corner at `origin`, a client area of `size` and a frame that adds `frame` to the
/// width and height (desktop pixels): on the screen with the largest part of it (`ScreenFromWindow`), else the primary
/// one, a window taller than that screen's working area gets the working area's height less the frame, and its top
/// goes to the working area's top. Returns the frame's top left corner and the client height; `None` without a screen.
pub fn fit_to_working_area(screens: &[Screen], origin: (i32, i32), size: (i32, i32), frame: (i32, i32)) -> Option<((i32, i32), i32)> {
    let rect = (origin.0, origin.1, size.0 + frame.0, size.1 + frame.1);
    let screen = screen_from_rect(screens, rect).or_else(|| screens.iter().find(|s| s.primary))?;
    let available = screen.working_area.3 - frame.1;
    Some(if size.1 > available { ((origin.0, screen.working_area.1), available) } else { (origin, size.1) })
}

/// The scale of the display `display_id` (the primary display when `None`, as [`centered`] takes it) before a window
/// opens there, where it is known (Windows); `None` elsewhere.
pub fn display_scale(display_id: Option<DisplayId>, cx: &App) -> Option<f32> {
    let display = display_id.and_then(|id| cx.find_display(id)).or_else(|| cx.primary_display())?;
    crate::sys::display_metrics(display.id(), display.visible_bounds()).map(|m| m.scale)
}

/// An owner window's rectangle (desktop pixels, where it is known) and display ([`owner_place`]).
pub type OwnerPlace = (Option<(i32, i32, i32, i32)>, Option<DisplayId>);

/// The window rectangle and the display of `owner`: where [`centered_on_owner`] centres a window it owns.
pub fn owner_place(owner: &gpui::Window, cx: &App) -> OwnerPlace {
    (crate::native::owner_rect(owner), owner.display(cx).map(|d| d.id()))
}

/// `Bounds::centered`, moved to the origin `origin` gives for the display's metrics where they are known.
///
/// Where they are, the window asks for its whole `size`, as Avalonia's does: `Bounds::centered` shrinks a size to the
/// display's work area, but Avalonia sets the client size it was given and centres that frame, and Windows then stops
/// the window at its maximum tracking size (the screen and a little). So a 720px window at 150% on a 1080px screen
/// with a 48px taskbar is 1061 device pixels high there, not the work area's 1032 (#1436).
fn place(display_id: Option<DisplayId>, size: Size<Pixels>, cx: &App, origin: impl FnOnce(DisplayMetrics, (f32, f32)) -> (f32, f32)) -> Bounds<Pixels> {
    let bounds = Bounds::centered(display_id, size, cx);
    let Some(display) = display_id.and_then(|id| cx.find_display(id)).or_else(|| cx.primary_display()) else { return bounds };
    let Some(metrics) = crate::sys::display_metrics(display.id(), display.visible_bounds()) else { return bounds };
    let client = (f32::from(size.width), f32::from(size.height));
    let (x, y) = origin(metrics, client);
    let (w, h) = (client_length(client.0, metrics.scale), client_length(client.1, metrics.scale));
    Bounds::new(gpui::point(gpui::px(x), gpui::px(y)), gpui::size(gpui::px(w), gpui::px(h)))
}

/// A client size as Avalonia's Windows backend makes it at `scale` ([`client_length`] on each side), for a window placed
/// some other way than [`centered`]: 570 at 125% is 712 device pixels high, where GPUI makes it 713 (#1436). Elsewhere
/// `size` as it is, as [`centered`] leaves it there.
pub fn client_size(size: Size<Pixels>, scale: f32) -> Size<Pixels> {
    if !crate::sys::cuts_client_size() {
        return size;
    }
    gpui::size(gpui::px(client_length(f32::from(size.width), scale)), gpui::px(client_length(f32::from(size.height), scale)))
}

/// A client length of `logical` pixels as Avalonia's Windows backend sizes the client area at `scale`: it cuts the
/// device length to whole pixels (`(int)(Width * RenderScaling)`), where GPUI rounds it, so a 650px window at 125%
/// (812.5) is 812 high in the reference and was 813 here (#1087). The result is a whole number of device pixels, which
/// GPUI keeps; a length that already is one (allowing for `f32` noise) stays as it is.
fn client_length(logical: f32, scale: f32) -> f32 {
    if scale == 1.0 {
        return logical;
    }
    let device = logical * scale;
    let whole = device.round();
    let device = if (device - whole).abs() < 1e-3 { whole } else { device.floor() };
    device / scale
}

/// Avalonia's `PixelRect.CenterRect`: where a rectangle of `size` goes to be centred in `rect` (x, y, width, height),
/// with an integer division that drops the half pixel (towards zero, as C#'s does).
pub fn center_rect(rect: (i32, i32, i32, i32), size: (i32, i32)) -> (i32, i32) {
    (rect.0 + (rect.2 - size.0) / 2, rect.1 + (rect.3 - size.1) / 2)
}

/// The window's outer size in device pixels: the client size rounded up (`PixelSize.FromSize`) plus the frame, no larger
/// than Windows makes a window ([`DisplayMetrics::max_track`]).
fn frame_size(metrics: DisplayMetrics, client: (f32, f32)) -> (i32, i32) {
    let DisplayMetrics { scale, frame: (fw, fh), max_track: (mw, mh), .. } = metrics;
    (((client.0 * scale).ceil() as i32 + fw).min(mw), ((client.1 * scale).ceil() as i32 + fh).min(mh))
}

/// The client origin to give GPUI for a window whose outer rectangle should start at `outer`: GPUI's Windows backend
/// puts the outer rectangle half the frame (rounded down) before the client origin it is given
/// (`calculate_window_rect`).
fn client_origin(metrics: DisplayMetrics, outer: (i32, i32)) -> (f32, f32) {
    let DisplayMetrics { scale, frame: (fw, fh), .. } = metrics;
    ((outer.0 + fw / 2) as f32 / scale, (outer.1 + fh / 2) as f32 / scale)
}

/// The origin to give GPUI for a window whose client area is `client` pixels, so that the window lands where Avalonia
/// centres it in `metrics`' work area: Avalonia (`Window.SetWindowStartupLocation`) takes the window's frame size in
/// device pixels ([`frame_size`]) and centres it with `PixelRect.CenterRect` ([`center_rect`]).
fn centred_origin(metrics: DisplayMetrics, client: (f32, f32)) -> (f32, f32) {
    client_origin(metrics, center_rect(metrics.area, frame_size(metrics, client)))
}

/// [`centred_origin`] for `CenterOwner`: Avalonia centres the frame on the owner's (`owner.Position` and
/// `owner.FrameSize`, which on Windows are its `GetWindowRect`), then keeps it inside the work area of the owner's display
/// on each axis where it fits there (`ApplyScreenConstraint`).
fn owner_origin(metrics: DisplayMetrics, owner: (i32, i32, i32, i32), client: (f32, f32)) -> (f32, f32) {
    let size = frame_size(metrics, client);
    client_origin(metrics, centered_frame_on_owner(owner, size, metrics.area))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Where GPUI reports the frame (macOS), a window remembers its content size, so it opens at the same size again.
    #[test]
    fn a_window_remembers_its_content_size_where_gpui_reports_its_frame() {
        use gpui::WindowBounds::{Fullscreen, Windowed};
        let frame = b(270.0, 160.0, 1300.0, 764.0);
        let content = gpui::size(gpui::px(1300.0), gpui::px(732.0));
        assert_eq!(saved_bounds(Windowed(frame), content, true), Windowed(b(270.0, 160.0, 1300.0, 732.0)));
        assert_eq!(saved_bounds(Windowed(frame), content, false), Windowed(frame));
        assert_eq!(saved_bounds(Fullscreen(frame), content, true), Fullscreen(frame));
    }

    fn b(x: f32, y: f32, w: f32, h: f32) -> Bounds<Pixels> {
        Bounds::new(gpui::point(gpui::px(x), gpui::px(y)), gpui::size(gpui::px(w), gpui::px(h)))
    }

    #[test]
    fn x11_restore_rectangle_replaces_a_maximized_geometry_taken_as_normal() {
        use gpui::WindowBounds::{Maximized, Windowed};
        let mut frames = NormalFrames::default();
        // X11 keeps GPUI's origin where the client sits in its frame; the frame is what moves.
        let normal = b(0.0, 25.0, 800.0, 600.0);
        assert_eq!(x11_normal_of(Windowed(normal), normal, (300, 200), false, 1.0, &mut frames), X11Normal::Now((300, 200), normal.size));
        // The maximize's geometry came before its state: taken as normal for now.
        let max = b(0.0, 25.0, 1920.0, 1032.0);
        assert_eq!(x11_normal_of(Windowed(max), max, (0, 0), false, 1.0, &mut frames), X11Normal::Now((0, 0), max.size));
        // Then GPUI has the state and its restore rectangle: the frame goes back where it was.
        assert_eq!(x11_normal_of(Maximized(normal), max, (0, 0), true, 1.0, &mut frames), X11Normal::Restore((300, 200), normal.size));
    }

    #[test]
    fn x11_state_before_gpui_has_it_keeps_the_last_normal() {
        let mut frames = NormalFrames::default();
        let max = b(0.0, 25.0, 1920.0, 1032.0);
        assert_eq!(x11_normal_of(gpui::WindowBounds::Windowed(max), max, (0, 0), true, 1.0, &mut frames), X11Normal::Keep);
        assert_eq!(frames, NormalFrames::default());
    }

    #[test]
    fn x11_restored_before_its_geometry_came() {
        let mut frames = NormalFrames::default();
        let normal = b(0.0, 25.0, 800.0, 600.0);
        x11_normal_of(gpui::WindowBounds::Windowed(normal), normal, (300, 200), false, 2.0, &mut frames);
        let max = b(0.0, 25.0, 1920.0, 1032.0);
        assert_eq!(
            x11_normal_of(gpui::WindowBounds::Windowed(normal), max, (0, 0), false, 2.0, &mut frames),
            X11Normal::Restore((300, 200), normal.size)
        );
    }

    #[test]
    fn x11_restore_rectangle_never_seen_takes_the_newest_frame_offset() {
        let mut frames = NormalFrames::default();
        // A synthetic ConfigureNotify gives root coordinates: the frame is 10 left and 30 up of the client at 2x.
        frames.note(b(100.0, 100.0, 400.0, 300.0), (190, 170));
        assert_eq!(frames.frame_of(b(150.0, 120.0, 500.0, 400.0), 2.0), Some((290, 210)));
        assert_eq!(NormalFrames::default().frame_of(b(0.0, 0.0, 1.0, 1.0), 1.0), None);
    }

    #[test]
    fn x11_frame_offset_skips_an_origin_inside_the_frame() {
        let mut frames = NormalFrames::default();
        // Root coordinates: the frame 4 left and 28 up of the client.
        frames.note(b(296.0, 228.0, 400.0, 300.0), (292, 200));
        // A real ConfigureNotify that didn't resize: GPUI's origin is the client's place inside the frame.
        frames.note(b(4.0, 28.0, 400.0, 300.0), (292, 200));
        assert_eq!(frames.frame_of(b(500.0, 400.0, 640.0, 480.0), 1.0), Some((496, 372)));
        // Only origins inside the frame: no offset to trust, the last normal placement stays.
        let mut inside = NormalFrames::default();
        inside.note(b(4.0, 28.0, 400.0, 300.0), (292, 200));
        assert_eq!(inside.frame_of(b(500.0, 400.0, 640.0, 480.0), 1.0), None);
        assert_eq!(x11_normal_of(gpui::WindowBounds::Maximized(b(500.0, 400.0, 640.0, 480.0)), b(0.0, 0.0, 1920.0, 1032.0), (0, 0), true, 1.0, &mut inside), X11Normal::Keep);
    }

    #[test]
    fn x11_never_seen_normal_keeps() {
        let mut frames = NormalFrames::default();
        let max = b(0.0, 0.0, 1920.0, 1032.0);
        assert_eq!(x11_normal_of(gpui::WindowBounds::Maximized(max), max, (0, 0), true, 1.0, &mut frames), X11Normal::Keep);
    }

    /// CUBE-WIN-01: a 1920x1080 display at 100% with a 48px taskbar; a resizable window's frame is 16x39.
    const HD: DisplayMetrics = DisplayMetrics { area: (0, 0, 1920, 1032), scale: 1.0, frame: (16, 39), own_title_bar_frame: 9, max_track: (1940, 1100) };

    /// Where GPUI's Windows backend then puts the window's outer rectangle (`calculate_window_rect`).
    fn window_rect_origin(metrics: DisplayMetrics, origin: (f32, f32)) -> (i32, i32) {
        let device = |v: f32| (v * metrics.scale).round() as i32;
        (device(origin.0) - metrics.frame.0 / 2, device(origin.1) - metrics.frame.1 / 2)
    }

    #[test]
    fn a_centred_window_drops_the_half_pixel_as_avalonia_does() {
        // Measured on the reference (`GetWindowRect`): Task settings (950x720 client) at 477,136, Destination settings
        // (1100x760) at 402,116; GPUI's `Bounds::centered` put them at 477,137 and 402,117.
        assert_eq!(window_rect_origin(HD, centred_origin(HD, (950.0, 720.0))), (477, 136));
        assert_eq!(window_rect_origin(HD, centred_origin(HD, (1100.0, 760.0))), (402, 116));
        // The Clipboard viewer (900x580): 502,206 in the reference.
        assert_eq!(window_rect_origin(HD, centred_origin(HD, (900.0, 580.0))), (502, 206));
        // An odd difference in width drops the half pixel on the left too: (1920 - 917) / 2 = 501.5.
        assert_eq!(window_rect_origin(HD, centred_origin(HD, (901.0, 580.0))), (501, 206));
    }

    #[test]
    fn a_centred_window_uses_the_work_area_and_scale_of_its_display() {
        // A second display to the right at 150%, work area 2560x1392 from 1920,0, frame 22x53 (illustrative).
        let m = DisplayMetrics { area: (1920, 0, 2560, 1392), scale: 1.5, frame: (22, 53), own_title_bar_frame: 12, max_track: (i32::MAX, i32::MAX) };
        // 950x720 is 1425x1080 device pixels, a 1447x1133 frame: 1920 + 556 = 2476 (556.5 dropped), 0 + 129 (129.5).
        assert_eq!(window_rect_origin(m, centred_origin(m, (950.0, 720.0))), (2476, 129));
    }

    #[test]
    fn a_window_taller_than_its_screen_centres_the_frame_windows_cuts_it_to() {
        // Measured on the reference at 150% on CUBE-WIN-01 (#1436): the Video trimmer (900x720, 1350x1080 device
        // pixels) asks for a 1366x1119 frame, Windows makes it 1366x1100 (`SM_CYMAXTRACK`), and Avalonia centres that
        // in the 1032px work area: 277,-34, with a 1350x1061 client area.
        let m = DisplayMetrics { scale: 1.5, ..HD };
        assert_eq!(frame_size(m, (900.0, 720.0)), (1366, 1100));
        assert_eq!(window_rect_origin(m, centred_origin(m, (900.0, 720.0))), (277, -34));
        // One that fits keeps its whole frame.
        assert_eq!(frame_size(m, (900.0, 650.0)), (1366, 1014));
    }

    #[test]
    fn a_window_with_its_own_title_bar_centres_its_outer_rectangle() {
        // Tesseract: 2560x1440 at 100% with a 48px taskbar. Measured on the reference: the main window at 822,340,
        // 916x712; its client area is 900x703 and the frame adds 16x9, the 1 px top border included.
        let qhd = DisplayMetrics { area: (0, 0, 2560, 1392), scale: 1.0, frame: (16, 39), own_title_bar_frame: 9, max_track: (1940, 1100) }.own_title_bar();
        assert_eq!(qhd.frame, (16, 9));
        assert_eq!(window_rect_origin(qhd, centred_origin(qhd, (900.0, 703.0))), (822, 340));
        // The Photo editor (1500x920): a 1516x929 rectangle, (1392 - 929) / 2 = 231 (231.5), as the reference's.
        assert_eq!(window_rect_origin(qhd, centred_origin(qhd, (1500.0, 920.0))), (522, 231));
        // CUBE-WIN-01 (#1659): the main window, client 900x703, at 502,160, 916x712, as the reference's.
        let hd = HD.own_title_bar();
        assert_eq!(window_rect_origin(hd, centred_origin(hd, (900.0, 703.0))), (502, 160));
    }

    #[test]
    fn a_client_length_drops_the_half_device_pixel_as_avalonia_does() {
        let device = |logical: f32, scale: f32| client_length(logical, scale) * scale;
        // Measured on the reference at 125% (#1087): the Image converter's 650 is 812 (812.5), the Color picker's 790
        // is 987 (987.5), the URL upload's 238 is 297 (297.5).
        assert!((device(650.0, 1.25) - 812.0).abs() < 1e-3);
        assert!((device(790.0, 1.25) - 987.0).abs() < 1e-3);
        assert!((device(238.0, 1.25) - 297.0).abs() < 1e-3);
        // Whole device lengths stay, f32 noise and all: 488 at 125%, 650 at 150%, and a length made from one.
        assert!((device(488.0, 1.25) - 610.0).abs() < 1e-3);
        assert!((device(650.0, 1.5) - 975.0).abs() < 1e-3);
        assert!((device(812.0 / 1.25, 1.25) - 812.0).abs() < 1e-3);
        assert_eq!(client_length(650.0, 1.0), 650.0);
    }

    #[test]
    fn a_remembered_position_is_kept_as_it_is() {
        // `WindowStartupLocation.Manual`: the frame's corner goes to the position, partly off a monitor or not, and
        // with no screens listed too (`ApplySavedWindowState` checked it is on one).
        let screens = [Screen { bounds: (0, 0, 1920, 1080), working_area: (0, 40, 1920, 1015), primary: true }];
        assert_eq!(unframed_origin(Startup::Manual((1700, 900)), &screens, (1500, 920)), Some((1700, 900)));
        assert_eq!(unframed_origin(Startup::Manual((-200, 10)), &screens, (1500, 920)), Some((-200, 10)));
        assert_eq!(unframed_origin(Startup::Manual((5, 6)), &[], (1500, 920)), Some((5, 6)));
    }

    #[test]
    fn a_saved_location_is_used_when_it_is_set_and_on_a_screen() {
        // Two 1920x1080 monitors at 2x in desktop pixels, as X11 lists them; the position is the frame's corner there.
        let screens = [(0.0, 0.0, 1920.0, 1080.0), (1920.0, 0.0, 1920.0, 1080.0)];
        assert!(saved_location_on_screen((1001, 37), &screens));
        assert!(saved_location_on_screen((3839, 1079), &screens));
        // `Location.IsEmpty`, the right and bottom edges, and a monitor that went.
        assert!(!saved_location_on_screen((0, 0), &screens));
        assert!(!saved_location_on_screen((3840, 10), &screens));
        assert!(!saved_location_on_screen((10, 1080), &screens));
        assert!(!saved_location_on_screen((-5, 10), &screens));
        assert!(!saved_location_on_screen((5, 6), &[]));
    }

    #[test]
    fn a_window_meets_a_screen_when_any_of_it_is_on_one() {
        let screens = [(0.0, 0.0, 1920.0, 1080.0), (1920.0, 0.0, 1920.0, 1080.0)];
        // Partly off the left edge, or with only its right part on screen, is still on screen (`IsOnScreen`).
        assert!(rect_meets_a_screen((-800.0, 100.0, 900.0, 700.0), &screens));
        assert!(rect_meets_a_screen((3800.0, 1000.0, 900.0, 700.0), &screens));
        // Touching an edge, or on a monitor that went, is not.
        assert!(!rect_meets_a_screen((-900.0, 100.0, 900.0, 700.0), &screens));
        assert!(!rect_meets_a_screen((3840.0, 100.0, 900.0, 700.0), &screens));
        assert!(!rect_meets_a_screen((100.0, 1080.0, 900.0, 700.0), &screens));
        assert!(!rect_meets_a_screen((100.0, 100.0, 900.0, 700.0), &[]));
    }

    #[test]
    fn a_tracked_placement_saves_the_last_normal_one_seen() {
        // Opened maximized and never seen normal: the saved position and size stay, and it stays maximized.
        let opened = TrackedPlacement::opening(true);
        assert_eq!(opened.to_save(), (None, true));
        // A normal window at an odd desktop position (2x): kept exactly. An odd client size at 2x rounds its half to
        // even, as `Math.Round` does.
        let normal = TrackedPlacement { normal: Some(((1001, 37), gpui::size(gpui::px(650.5), gpui::px(401.5)))), maximized: false, frames: NormalFrames::default() };
        assert_eq!(normal.to_save(), (Some(((1001, 37), (650, 402))), false));
        // Maximized after that: the normal placement is kept for the next time it opens.
        let maximized = TrackedPlacement { maximized: true, ..normal };
        assert_eq!(maximized.to_save(), (Some(((1001, 37), (650, 402))), true));
    }

    #[test]
    fn center_rect_divides_towards_zero_as_csharp_does() {
        assert_eq!(center_rect((10, 20, 101, 51), (10, 10)), (55, 40));
        // A bigger rectangle than the one it is centred in: -417 / 2 is -208 in C#, not -209.
        assert_eq!(center_rect((0, 0, 500, 500), (917, 3)), (-208, 248));
    }

    #[test]
    fn a_window_centred_on_its_owner_is_centred_on_the_owners_frame() {
        // Task settings' frame where the reference opens it (477,136, 966x759), and FFmpeg options (940x720 client, a
        // 956x759 frame) over it: 477 + 10 / 2.
        let owner = (477, 136, 966, 759);
        assert_eq!(window_rect_origin(HD, owner_origin(HD, owner, (940.0, 720.0))), (482, 136));
        // An odd difference drops the half pixel: 966 - 696 = 270, 759 - 369 = 390; 966 - 697 = 269.
        assert_eq!(window_rect_origin(HD, owner_origin(HD, owner, (680.0, 330.0))), (612, 331));
        assert_eq!(window_rect_origin(HD, owner_origin(HD, owner, (681.0, 330.0))), (611, 331));
    }

    /// macOS (#1556): the same maths on the owner's frame in points, which is all GPUI gives there. A 480x200 client area
    /// under a 28pt title bar over a 900x600 owner at (300, 200), on a 1440x875 visible area.
    #[test]
    fn a_dialog_is_centred_on_its_owner_rectangle_in_points() {
        let area = (0, 25, 1440, 875);
        assert_eq!(centered_frame_on_owner((300, 200, 900, 600), (480, 228), area), (510, 386));
        // Not the middle of the screen (480 / 2 and 228 / 2 off the area's centre, 720, 462).
        assert_ne!(centered_frame_on_owner((300, 200, 900, 600), (480, 228), area), center_rect(area, (480, 228)));
        // The half point is dropped, as CenterRect does: 900 - 481 = 419, 600 - 229 = 371.
        assert_eq!(centered_frame_on_owner((300, 200, 900, 600), (481, 229), area), (509, 385));
    }

    #[test]
    fn a_dialog_over_an_owner_near_the_edge_is_kept_on_the_owners_display() {
        let area = (0, 25, 1440, 875);
        // Past the right and bottom edges: moved back so the whole frame is visible.
        assert_eq!(centered_frame_on_owner((1100, 700, 600, 400), (480, 228), area), (1440 - 480, 25 + 875 - 228));
        // Past the left and top (under the menu bar): moved to the area's corner.
        assert_eq!(centered_frame_on_owner((-300, -100, 400, 200), (480, 228), area), (0, 25));
        // Taller than the area: that axis stays centred on the owner (`ApplyScreenConstraint` skips it).
        assert_eq!(centered_frame_on_owner((300, 200, 900, 600), (480, 1000), area), (510, 200 + (600 - 1000) / 2));
    }

    /// A dialog as tall as the screen: its frame (client area plus the 28pt title bar) must fit the visible area, or the
    /// constraint skips that axis and the window runs off the screen.
    #[test]
    fn a_tall_client_area_is_cut_so_that_its_frame_fits_the_visible_area() {
        assert_eq!(client_fitting_area((480.0, 900.0), (1440.0, 875.0), 28.0), (480.0, 847.0));
        assert_eq!(client_fitting_area((2000.0, 300.0), (1440.0, 875.0), 28.0), (1440.0, 300.0));
        assert_eq!(client_fitting_area((480.0, 228.0), (1440.0, 875.0), 28.0), (480.0, 228.0));
        // The frame is then the area's height, so it stays inside it.
        let (_, h) = client_fitting_area((480.0, 900.0), (1440.0, 875.0), 28.0);
        let area = (0, 25, 1440, 875);
        assert_eq!(centered_frame_on_owner((300, 200, 900, 600), (480, (h + 28.0) as i32), area), (510, 25));
    }

    /// Windows and X11 keep their results: `owner_origin` is the same centring (and constraint) in device pixels.
    #[test]
    fn the_shared_centring_is_what_windows_computes() {
        let owner = (1500, 800, 600, 400);
        let frame = frame_size(HD, (680.0, 330.0));
        assert_eq!(centered_frame_on_owner(owner, frame, HD.area), (1920 - 696, 1032 - 369));
        assert_eq!(window_rect_origin(HD, owner_origin(HD, owner, (680.0, 330.0))), centered_frame_on_owner(owner, frame, HD.area));
    }

    #[test]
    fn a_window_centred_on_its_owner_stays_inside_the_owners_work_area_where_it_fits() {
        // An owner near the bottom right corner: 1500 - 48 and 800 + 15 would run past the work area (1920x1032).
        let owner = (1500, 800, 600, 400);
        assert_eq!(window_rect_origin(HD, owner_origin(HD, owner, (680.0, 330.0))), (1920 - 696, 1032 - 369));
        // An owner off the top left corner.
        assert_eq!(window_rect_origin(HD, owner_origin(HD, (-400, -300, 300, 200), (680.0, 330.0))), (0, 0));
        // Taller than the work area: that axis stays centred on the owner (`ApplyScreenConstraint` skips it), with the
        // frame Windows cuts the window to (1139 asked, 1100 made, as a centred window measured on the reference, #1436).
        assert_eq!(window_rect_origin(HD, owner_origin(HD, (100, 100, 800, 600), (400.0, 1100.0))), (292, 100 + (600 - 1100) / 2));
    }

    /// Two 1920x1080 monitors side by side under openbox with 40 px top and 25 px bottom margins (`_NET_WORKAREA`),
    /// the right one primary.
    const TWO: [Screen; 2] = [
        Screen { bounds: (0, 0, 1920, 1080), working_area: (0, 40, 1920, 1015), primary: false },
        Screen { bounds: (1920, 0, 1920, 1080), working_area: (1920, 40, 1920, 1015), primary: true },
    ];

    #[test]
    fn unframed_centre_screen_is_on_the_screen_at_the_origin_else_the_primary() {
        // The client area alone is centred: 1920 - 760 = 1160 / 2, 40 + (1015 - 560) / 2 (227.5 dropped).
        assert_eq!(unframed_origin(Startup::CenterScreen, &TWO, (760, 560)), Some((580, 267)));
        // No screen holds (0,0) (the left one starts at -1920): the primary one.
        let shifted = [
            Screen { bounds: (-1920, 0, 1920, 1080), working_area: (-1920, 0, 1920, 1080), primary: false },
            Screen { bounds: (0, 100, 1280, 1024), working_area: (0, 100, 1280, 1024), primary: true },
        ];
        assert_eq!(unframed_origin(Startup::CenterScreen, &shifted, (480, 160)), Some((400, 532)));
        // Neither: nowhere to put it.
        let none = [Screen { bounds: (100, 100, 800, 600), working_area: (100, 100, 800, 600), primary: false }];
        assert_eq!(unframed_origin(Startup::CenterScreen, &none, (480, 160)), None);
        assert_eq!(unframed_origin(Startup::CenterScreen, &[], (480, 160)), None);
    }

    #[test]
    fn unframed_centre_screen_keeps_a_corner_that_fell_off_every_screen_on_its_screen() {
        // Wider than the working area: centred, the corner is at x = -40, off the only screen, so the constraint runs,
        // but only on an axis where the window fits (`ApplyScreenConstraint`): x stays at -40, y is already inside.
        let one = [Screen { bounds: (0, 0, 1024, 768), working_area: (0, 0, 1024, 768), primary: true }];
        assert_eq!(unframed_origin(Startup::CenterScreen, &one, (1104, 700)), Some((-40, 34)));
        // A working area below a top panel that the centred corner would sit above.
        let panel = [Screen { bounds: (0, 0, 1024, 768), working_area: (0, 300, 1024, 468), primary: true }];
        assert_eq!(unframed_origin(Startup::CenterScreen, &panel, (400, 300)), Some((312, 384)));
        let tall = [Screen { bounds: (0, 0, 1024, 768), working_area: (0, 300, 1024, 400), primary: true }];
        // 300 + (400 - 900) / 2 = 50 is still on the screen (in the panel): left there.
        assert_eq!(unframed_origin(Startup::CenterScreen, &tall, (400, 900)), Some((312, 50)));
    }

    /// Two monitors of different heights side by side, the taller one on the left and primary, a 30 px panel at the top
    /// of the work area (`_NET_WORKAREA` 0,30 3200x1050: the short monitor's working area is its part of that).
    const UNEVEN: [Screen; 2] = [
        Screen { bounds: (0, 0, 1920, 1080), working_area: (0, 30, 1920, 1050), primary: true },
        Screen { bounds: (1920, 0, 1280, 720), working_area: (1920, 30, 1280, 690), primary: false },
    ];

    #[test]
    fn unframed_centre_screen_on_a_monitor_is_centred_in_its_working_area() {
        // After capture (760x560) under the pointer on the short monitor: 1920 + (1280 - 760) / 2, 30 + (690 - 560) / 2.
        assert_eq!(unframed_origin(Startup::CenterScreenOn(UNEVEN[1].bounds), &UNEVEN, (760, 560)), Some((2180, 95)));
        // On the tall one it is where plain `CenterScreen` puts it (the screen at (0,0)).
        let tall = unframed_origin(Startup::CenterScreenOn(UNEVEN[0].bounds), &UNEVEN, (760, 560));
        assert_eq!(tall, Some((580, 275)));
        assert_eq!(tall, unframed_origin(Startup::CenterScreen, &UNEVEN, (760, 560)));
        // Bigger than the short monitor's working area both ways (the Photo editor, 1516x929): its centred corner
        // (1802,-89) is on no screen, but the constraint only moves it on an axis where it fits, so it stays.
        assert_eq!(unframed_origin(Startup::CenterScreenOn(UNEVEN[1].bounds), &UNEVEN, (1516, 929)), Some((1802, -89)));
        // A monitor that has gone: as `CenterScreen`.
        assert_eq!(unframed_origin(Startup::CenterScreenOn((5000, 0, 800, 600)), &UNEVEN, (760, 560)), Some((580, 275)));
    }

    #[test]
    fn unframed_centre_screen_on_a_monitor_left_of_the_origin() {
        // The short monitor left of the primary, at negative x: `CenterScreen` would pick the one at (0,0).
        let left = [
            Screen { bounds: (-1280, 360, 1280, 720), working_area: (-1280, 360, 1280, 720), primary: false },
            Screen { bounds: (0, 0, 1920, 1080), working_area: (0, 0, 1920, 1080), primary: true },
        ];
        assert_eq!(unframed_origin(Startup::CenterScreenOn(left[0].bounds), &left, (760, 560)), Some((-1280 + 260, 360 + 80)));
    }

    #[test]
    fn fitting_to_the_working_area_caps_a_window_taller_than_its_monitor() {
        // The start screen (480x900 client, openbox frame 2x23) centred on the short monitor: its top would be at
        // 30 + (690 - 900) / 2 = -75, so `FitToWorkingArea` gives it 690 - 23 and moves its top to 30.
        let origin = unframed_origin(Startup::CenterScreenOn(UNEVEN[1].bounds), &UNEVEN, (480, 900)).unwrap();
        assert_eq!(origin, (2320, -75));
        assert_eq!(fit_to_working_area(&UNEVEN, origin, (480, 900), (2, 23)), Some(((2320, 30), 667)));
        // On the tall monitor it fits and stays.
        let origin = unframed_origin(Startup::CenterScreen, &UNEVEN, (480, 900)).unwrap();
        assert_eq!(fit_to_working_area(&UNEVEN, origin, (480, 900), (2, 23)), Some((origin, 900)));
        // Exactly the working area less the frame still fits.
        assert_eq!(fit_to_working_area(&UNEVEN, (2000, 30), (480, 667), (2, 23)), Some(((2000, 30), 667)));
        // On no monitor: the primary one's working area.
        assert_eq!(fit_to_working_area(&UNEVEN, (9000, 0), (480, 1200), (0, 0)), Some(((9000, 30), 1050)));
        assert_eq!(fit_to_working_area(&[], (0, 0), (480, 1200), (0, 0)), None);
    }

    #[test]
    fn display_bounds_go_back_to_desktop_pixels() {
        // 1920x1080 at 150% is 1280x720 in GPUI; a frame saved at (1400,100) desktop pixels is on it.
        assert_eq!(desktop_bounds((0.0, 0.0, 1280.0, 720.0), 1.5), (0.0, 0.0, 1920.0, 1080.0));
        // A second monitor right of it at 125%: GPUI's origin is divided by that monitor's scale too.
        assert_eq!(desktop_bounds((1536.0, 0.0, 2048.0, 1152.0), 1.25), (1920.0, 0.0, 2560.0, 1440.0));
        assert_eq!(desktop_bounds((10.0, 20.0, 800.0, 600.0), 1.0), (10.0, 20.0, 800.0, 600.0));
    }

    #[test]
    fn a_target_screen_is_the_same_monitor_or_else_the_same_display() {
        let on = |monitor| TargetScreen { display: None, monitor };
        assert!(on(Some(UNEVEN[1].bounds)).is(on(Some(UNEVEN[1].bounds))));
        assert!(!on(Some(UNEVEN[1].bounds)).is(on(Some(UNEVEN[0].bounds))));
        // Without monitors (Windows, macOS) the displays decide.
        assert!(on(None).is(on(None)));
        assert_eq!(on(None).startup(), Startup::CenterScreen);
        assert_eq!(on(Some(UNEVEN[1].bounds)).startup(), Startup::CenterScreenOn(UNEVEN[1].bounds));
    }

    #[test]
    fn unframed_centre_owner_centres_the_client_area_on_the_owners_frame() {
        // The icon pack prompt (620x400 client) over a main window whose frame is 902x727 at 509,177 (openbox: 1 px
        // sides and bottom, a 22 px title): 509 + 141, 177 + 163 (163.5 dropped).
        let main = (509, 177, 902, 727);
        assert_eq!(unframed_origin(Startup::CenterOwner(main), &TWO, (620, 400)), Some((650, 340)));
        // The same owner on the right monitor: the right monitor's working area keeps it.
        let right = (2429, 177, 902, 727);
        assert_eq!(unframed_origin(Startup::CenterOwner(right), &TWO, (620, 400)), Some((2570, 340)));
        // An owner mostly on the right monitor, near its bottom right: kept inside that monitor's working area.
        let corner = (3500, 900, 400, 300);
        assert_eq!(unframed_origin(Startup::CenterOwner(corner), &TWO, (620, 400)), Some((3840 - 620, 1055 - 400)));
        // An owner across both: the screen with more of it (the left one here) constrains it.
        let across = (1500, 100, 600, 400);
        assert_eq!(unframed_origin(Startup::CenterOwner(across), &TWO, (760, 560)), Some((1160, 40)));
        // An owner off every screen: centred on it, unconstrained.
        assert_eq!(unframed_origin(Startup::CenterOwner((5000, 0, 100, 100)), &TWO, (60, 40)), Some((5020, 30)));
    }
}
