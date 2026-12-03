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
    /// The frame's bottom border, also invisible resize border included: all the frame there is below a window that
    /// draws its own title bar ([`centered_with_own_title_bar`]).
    pub bottom_border: i32,
}

impl DisplayMetrics {
    /// The metrics for a window that draws its own title bar (`appears_transparent`): GPUI's Windows backend keeps the
    /// frame's top edge as the client area's (`handle_calc_client_size`), so the frame adds the side borders and the
    /// bottom one (16x8 at 100%).
    fn own_title_bar(self) -> Self {
        DisplayMetrics { frame: (self.frame.0, self.bottom_border), ..self }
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
        Some(owner) => startup(place(display_id, size, cx, move |metrics, client| owner_origin(metrics, owner, client)), Startup::CenterOwner(owner)),
        None => centered(display_id, size, cx),
    }
}

/// `bounds` that the caller worked out itself for a window centred on `owner` (its window rectangle in desktop pixels),
/// noted so the window is centred on it as it opens where that is done then ([`Startup::CenterOwner`], X11). Returns
/// `bounds`; nothing changes on the other platforms.
pub fn opens_centered_on(bounds: Bounds<Pixels>, owner: (i32, i32, i32, i32)) -> Bounds<Pixels> {
    startup(bounds, Startup::CenterOwner(owner))
}

/// Where a window is placed as it opens (Avalonia's `WindowStartupLocation`), for the platforms where that is done
/// after GPUI has made the window ([`crate::sys::note_startup`], X11).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Startup {
    /// `CenterScreen`.
    CenterScreen,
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
fn screen_from_point(screens: &[Screen], point: (i32, i32)) -> Option<&Screen> {
    screens.iter().find(|s| contains(s.bounds, point))
}

/// `ScreenHelper.ScreenFromRect`: the screen with the largest part of `rect` on it, none when it is on none.
fn screen_from_rect(screens: &[Screen], rect: (i32, i32, i32, i32)) -> Option<&Screen> {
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
/// `None` when there is no screen to place it on: the window is left where it is.
pub fn unframed_origin(startup: Startup, screens: &[Screen], size: (i32, i32)) -> Option<(i32, i32)> {
    match startup {
        Startup::CenterScreen => {
            let screen = screen_from_point(screens, (0, 0)).or_else(|| screens.iter().find(|s| s.primary))?;
            let origin = center_rect(screen.working_area, size);
            Some(match screen_from_point(screens, origin) {
                Some(_) => origin,
                None => constrain(origin, size, screen.working_area),
            })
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
    (crate::native::placed_window_rect(owner), owner.display(cx).map(|d| d.id()))
}

/// `Bounds::centered`, moved to the origin `origin` gives for the display's metrics where they are known.
fn place(display_id: Option<DisplayId>, size: Size<Pixels>, cx: &App, origin: impl FnOnce(DisplayMetrics, (f32, f32)) -> (f32, f32)) -> Bounds<Pixels> {
    let bounds = Bounds::centered(display_id, size, cx);
    let Some(display) = display_id.and_then(|id| cx.find_display(id)).or_else(|| cx.primary_display()) else { return bounds };
    let Some(metrics) = crate::sys::display_metrics(display.id(), display.visible_bounds()) else { return bounds };
    let client = (f32::from(bounds.size.width), f32::from(bounds.size.height));
    let (x, y) = origin(metrics, client);
    let (w, h) = (client_length(client.0, metrics.scale), client_length(client.1, metrics.scale));
    Bounds::new(gpui::point(gpui::px(x), gpui::px(y)), gpui::size(gpui::px(w), gpui::px(h)))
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

/// The window's outer size in device pixels: the client size rounded up (`PixelSize.FromSize`) plus the frame.
fn frame_size(metrics: DisplayMetrics, client: (f32, f32)) -> (i32, i32) {
    let DisplayMetrics { scale, frame: (fw, fh), .. } = metrics;
    ((client.0 * scale).ceil() as i32 + fw, (client.1 * scale).ceil() as i32 + fh)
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
    client_origin(metrics, constrain(center_rect(owner, size), size, metrics.area))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// CUBE-WIN-01: a 1920x1080 display at 100% with a 48px taskbar; a resizable window's frame is 16x39.
    const HD: DisplayMetrics = DisplayMetrics { area: (0, 0, 1920, 1032), scale: 1.0, frame: (16, 39), bottom_border: 8 };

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
        let m = DisplayMetrics { area: (1920, 0, 2560, 1392), scale: 1.5, frame: (22, 53), bottom_border: 11 };
        // 950x720 is 1425x1080 device pixels, a 1447x1133 frame: 1920 + 556 = 2476 (556.5 dropped), 0 + 129 (129.5).
        assert_eq!(window_rect_origin(m, centred_origin(m, (950.0, 720.0))), (2476, 129));
    }

    #[test]
    fn a_window_with_its_own_title_bar_centres_its_outer_rectangle() {
        // Tesseract: 2560x1440 at 100% with a 48px taskbar. Measured on the reference: the main window at 822,340,
        // 916x712; here its client area is 900x704 and the frame adds 16x8.
        let qhd = DisplayMetrics { area: (0, 0, 2560, 1392), scale: 1.0, frame: (16, 39), bottom_border: 8 }.own_title_bar();
        assert_eq!(qhd.frame, (16, 8));
        assert_eq!(window_rect_origin(qhd, centred_origin(qhd, (900.0, 704.0))), (822, 340));
        // The Photo editor (1500x920): a 1516x928 rectangle, (1392 - 928) / 2 = 232. The reference's is 1px taller
        // (Avalonia keeps a 1px top border above the client area), at 231: the client areas are at the same place.
        assert_eq!(window_rect_origin(qhd, centred_origin(qhd, (1500.0, 920.0))), (522, 232));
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

    #[test]
    fn a_window_centred_on_its_owner_stays_inside_the_owners_work_area_where_it_fits() {
        // An owner near the bottom right corner: 1500 - 48 and 800 + 15 would run past the work area (1920x1032).
        let owner = (1500, 800, 600, 400);
        assert_eq!(window_rect_origin(HD, owner_origin(HD, owner, (680.0, 330.0))), (1920 - 696, 1032 - 369));
        // An owner off the top left corner.
        assert_eq!(window_rect_origin(HD, owner_origin(HD, (-400, -300, 300, 200), (680.0, 330.0))), (0, 0));
        // Taller than the work area: that axis stays centred on the owner (`ApplyScreenConstraint` skips it).
        assert_eq!(window_rect_origin(HD, owner_origin(HD, (100, 100, 800, 600), (400.0, 1100.0))), (292, 100 + (600 - 1139) / 2));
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
