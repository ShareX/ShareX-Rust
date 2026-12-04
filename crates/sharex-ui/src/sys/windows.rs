//! ShareX's cursors on Windows (`CursorAssetLoader`).
//!
//! GPUI's Windows platform maps `CursorStyle::Crosshair` to `IDC_CROSS` and both hands to `IDC_ARROW`, and has no
//! custom cursor images. [`CursorPlatform`] wraps it: it passes every call through, sees the cursor style GPUI settles
//! on for the window under the pointer, and subclasses each window it opens so `WM_SETCURSOR` shows the bundled
//! cursor, made at that window's DPI, instead. The cursor GPUI would set for everything else is left alone.
//!
//! An open hand over an area that drags the window (`WindowControlArea::Drag`, Pin to screen) closes while Windows
//! moves the window, as `PinToScreenWindow.UpdateCursor` does while `_dragging`.
//!
//! Three styles ShareX never uses for their own meaning stand for cursors GPUI cannot name: [`SYSTEM_CROSSHAIR`]
//! (`StandardCursorType.Cross`, the Ruler and the Inspect window picker), [`SIZE_ALL`] (`StandardCursorType.SizeAll`,
//! the toolbar drag handles) and [`HIDDEN`] (`StandardCursorType.None`, the Photo editor's canvas while it draws the
//! brush outline instead).
//!
//! It also wraps GPUI's text system ([`BidiTextSystem`]): GPUI's DirectWrite layout leaves right-to-left runs in logical
//! order, so Arabic, Hebrew and Persian read back to front; each line with such text is put in visual order
//! (`sys::bidi_layout`, #1284).

use crate::cursor::{CursorImage, CustomCursor};
use futures_channel::oneshot;
use gpui::{
    Action, ActivationPolicy, ActivityGuard, AnyWindowHandle, AppLifecyclePhase, BackgroundExecutor, ClipboardItem,
    ClipboardReadError, CursorStyle, ForegroundExecutor, GraphicalEnvironment, Keymap, Menu, MenuItem, OwnedMenu,
    PathPromptOptions, Platform, PlatformDisplay, PlatformGestures, PlatformInfo, PlatformKeyboardLayout,
    PlatformKeyboardMapper, PlatformTextSystem, PlatformWindow, PowerMode, ScreenCaptureSource, SystemNotification,
    SystemNotificationResponse, Task, ThermalState, WindowAppearance, WindowButtonLayout, WindowParams,
    WindowingRequest,
};
use raw_window_handle::RawWindowHandle;
use smallvec::SmallVec;
use std::cell::RefCell;
use std::collections::HashMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateBitmap, CreateDIBSection, DIB_RGB_COLORS, DeleteObject, GetDC,
    ReleaseDC,
};
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::IsWindowEnabled;
use windows_sys::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateIconIndirect, GetCursor, HCURSOR, HTBOTTOM, HTBOTTOMLEFT, HTBOTTOMRIGHT, HTCAPTION, HTLEFT, HTRIGHT, HTTOP,
    HTTOPLEFT, HTTOPRIGHT, ICONINFO, IDC_ARROW, IDC_CROSS, IDC_HAND, IDC_IBEAM, IDC_NO, IDC_SIZEALL, IDC_SIZENESW, IDC_SIZENS,
    IDC_SIZENWSE, IDC_SIZEWE, LoadCursorW, GetClientRect, GetWindowRect, MINMAXINFO, SetCursor, WM_GETMINMAXINFO, WM_ENTERSIZEMOVE, WM_MOUSEMOVE, WM_NCDESTROY, WM_NCLBUTTONDOWN,
    WM_SETCURSOR,
};

pub fn application() -> gpui::Application {
    let inner = gpui::platform::current_platform(false);
    let text_system = Arc::new(BidiTextSystem { inner: inner.text_system() });
    gpui::Application::with_platform(Rc::new(CursorPlatform { inner, text_system }))
}

/// `StandardCursorType.Cross`: the system crosshair, not ShareX's.
pub const SYSTEM_CROSSHAIR: CursorStyle = CursorStyle::ContextualMenu;
/// `StandardCursorType.SizeAll`: the four-way move arrow.
pub const SIZE_ALL: CursorStyle = CursorStyle::DragCopy;
/// `StandardCursorType.None`: no cursor.
pub const HIDDEN: CursorStyle = CursorStyle::DragLink;

const SUBCLASS_ID: usize = 0x5348_4152; // "SHAR"

/// A cursor shown over GPUI's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Shown {
    ShareX(CustomCursor),
    SizeAll,
    Hidden,
}

/// The style to give GPUI for a style a view asked for, and the cursor to show over it.
fn translate(style: CursorStyle) -> (CursorStyle, Option<Shown>) {
    match style {
        SYSTEM_CROSSHAIR => (CursorStyle::Crosshair, None),
        SIZE_ALL => (CursorStyle::Arrow, Some(Shown::SizeAll)),
        HIDDEN => (CursorStyle::Arrow, Some(Shown::Hidden)),
        s => (s, CustomCursor::for_style(s).map(Shown::ShareX)),
    }
}

#[derive(Default)]
struct State {
    /// The cursor to show for the style GPUI set last, if it is not GPUI's own.
    shown: Option<Shown>,
    /// Windows is moving a window from a drag area pressed under the open hand.
    os_drag: bool,
    /// The window last under the pointer: its DPI sizes the cursor.
    hwnd: usize,
    cursors: HashMap<(CustomCursor, u32), Option<usize>>,
    /// Minimum sizes set on open windows (logical pixels), by window; GPUI keeps the one the window opened with.
    min_sizes: HashMap<usize, (f32, f32)>,
    /// The windows our subclass is on.
    subclassed: std::collections::HashSet<usize>,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

/// The cursor to show now.
fn effective() -> Option<Shown> {
    STATE.with_borrow(|s| match s.shown {
        Some(Shown::ShareX(CustomCursor::OpenHand)) if s.os_drag => Some(Shown::ShareX(CustomCursor::ClosedHand)),
        c => c,
    })
}

fn cursor_for(shown: Shown, hwnd: usize) -> Option<HCURSOR> {
    match shown {
        Shown::ShareX(kind) => sharex_cursor(kind, hwnd),
        Shown::SizeAll => Some(unsafe { LoadCursorW(std::ptr::null_mut(), IDC_SIZEALL) }),
        // `SetCursor(NULL)` hides it.
        Shown::Hidden => Some(std::ptr::null_mut()),
    }
}

/// ShareX's cursor `kind` at `hwnd`'s DPI, made once per DPI; `None` when it could not be made.
fn sharex_cursor(kind: CustomCursor, hwnd: usize) -> Option<HCURSOR> {
    let dpi = match unsafe { GetDpiForWindow(hwnd as HWND) } {
        0 => 96,
        d => d,
    };
    STATE.with_borrow_mut(|s| {
        *s.cursors
            .entry((kind, dpi))
            .or_insert_with(|| kind.image(dpi as f32 / 96.0).and_then(|c| create_cursor(&c)).map(|c| c as usize))
    })
    .map(|c| c as HCURSOR)
}

/// A 32 bit alpha cursor (`new Cursor(bitmap, hotSpot)`).
fn create_cursor(c: &CursorImage) -> Option<HCURSOR> {
    let (w, h) = c.image.dimensions();
    unsafe {
        let mut bmi: BITMAPINFO = std::mem::zeroed();
        bmi.bmiHeader = BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w as i32,
            biHeight: -(h as i32),
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            ..std::mem::zeroed()
        };
        let dc = GetDC(std::ptr::null_mut());
        let mut bits = std::ptr::null_mut();
        let color = CreateDIBSection(dc, &bmi, DIB_RGB_COLORS, &mut bits, std::ptr::null_mut(), 0);
        ReleaseDC(std::ptr::null_mut(), dc);
        if color.is_null() || bits.is_null() {
            return None;
        }
        let dst = std::slice::from_raw_parts_mut(bits as *mut u8, (w * h * 4) as usize);
        for (d, p) in dst.chunks_exact_mut(4).zip(c.image.pixels()) {
            d.copy_from_slice(&[p[2], p[1], p[0], p[3]]);
        }
        // The alpha channel shapes the cursor; the AND mask is all zero.
        let mask_bits = vec![0u8; (w.div_ceil(16) * 2 * h) as usize];
        let mask = CreateBitmap(w as i32, h as i32, 1, 1, mask_bits.as_ptr().cast());
        let info = ICONINFO { fIcon: 0, xHotspot: c.hotspot.0, yHotspot: c.hotspot.1, hbmMask: mask, hbmColor: color };
        let cursor = if mask.is_null() { std::ptr::null_mut() } else { CreateIconIndirect(&info) };
        DeleteObject(color);
        if !mask.is_null() {
            DeleteObject(mask);
        }
        (!cursor.is_null()).then_some(cursor)
    }
}

/// The system cursor GPUI shows for a style (`gpui_windows::util::load_cursor`).
fn system_cursor(style: CursorStyle) -> HCURSOR {
    let id = match style {
        CursorStyle::IBeam | CursorStyle::IBeamCursorForVerticalLayout => IDC_IBEAM,
        CursorStyle::Crosshair => IDC_CROSS,
        CursorStyle::PointingHand => IDC_HAND,
        CursorStyle::ResizeLeft | CursorStyle::ResizeRight | CursorStyle::ResizeLeftRight | CursorStyle::ResizeColumn => {
            IDC_SIZEWE
        }
        CursorStyle::ResizeUp | CursorStyle::ResizeDown | CursorStyle::ResizeUpDown | CursorStyle::ResizeRow => {
            IDC_SIZENS
        }
        CursorStyle::ResizeUpLeftDownRight => IDC_SIZENWSE,
        CursorStyle::ResizeUpRightDownLeft => IDC_SIZENESW,
        CursorStyle::OperationNotAllowed => IDC_NO,
        _ => IDC_ARROW,
    };
    unsafe { LoadCursorW(std::ptr::null_mut(), id) }
}

/// GPUI settled on `style`. GPUI changes the shape only on the next `WM_SETCURSOR`, which does not come while the
/// mouse is captured (a drag), so a change to or from a ShareX cursor is shown at once.
fn style_changed(style: CursorStyle, shown: Option<Shown>, cursor_visible: bool) {
    let before = effective();
    STATE.with_borrow_mut(|s| s.shown = shown);
    let now = effective();
    if before == now || !cursor_visible {
        return;
    }
    let hwnd = STATE.with_borrow(|s| s.hwnd);
    let cursor = match now {
        Some(shown) => cursor_for(shown, hwnd),
        None => Some(system_cursor(style)),
    };
    if let Some(c) = cursor {
        unsafe { SetCursor(c) };
    }
}

/// Shows the cursor over `hwnd` if one is wanted; `false` leaves the cursor to GPUI.
fn apply(hwnd: HWND) -> bool {
    let Some(shown) = effective() else { return false };
    // A cursor GPUI hid while typing stays hidden until the mouse moves (ours is hidden on purpose).
    if shown != Shown::Hidden && unsafe { GetCursor() }.is_null() {
        return false;
    }
    match cursor_for(shown, hwnd as usize) {
        Some(c) => {
            unsafe { SetCursor(c) };
            true
        }
        None => false,
    }
}

unsafe extern "system" fn subclass_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM, _id: usize, _data: usize) -> LRESULT {
    match msg {
        WM_SETCURSOR => {
            STATE.with_borrow_mut(|s| s.hwnd = hwnd as usize);
            let hit = (lparam & 0xFFFF) as u32;
            // Like GPUI: the resize borders and a disabled window (under a modal dialog) keep the system's cursor.
            let border = matches!(hit, HTLEFT | HTRIGHT | HTTOP | HTTOPLEFT | HTTOPRIGHT | HTBOTTOM | HTBOTTOMLEFT | HTBOTTOMRIGHT);
            if !border && unsafe { IsWindowEnabled(hwnd) } != 0 && apply(hwnd) {
                return 1;
            }
        }
        WM_MOUSEMOVE => {
            // GPUI shows its cursor again on the first move after hiding it.
            let r = unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) };
            STATE.with_borrow_mut(|s| s.hwnd = hwnd as usize);
            apply(hwnd);
            return r;
        }
        WM_NCLBUTTONDOWN if wparam as u32 == HTCAPTION && effective() == Some(Shown::ShareX(CustomCursor::OpenHand)) => {
            // `DefWindowProc` runs the move loop and returns when the button is released.
            STATE.with_borrow_mut(|s| s.os_drag = true);
            apply(hwnd);
            let r = unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) };
            STATE.with_borrow_mut(|s| s.os_drag = false);
            apply(hwnd);
            return r;
        }
        WM_ENTERSIZEMOVE => {
            let r = unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) };
            if STATE.with_borrow(|s| s.os_drag) {
                apply(hwnd);
            }
            return r;
        }
        WM_GETMINMAXINFO => {
            // GPUI fills in the minimum size it opened the window with; a size set since replaces it.
            let r = unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) };
            if let Some((w, h)) = STATE.with_borrow(|s| s.min_sizes.get(&(hwnd as usize)).copied()) {
                if lparam != 0 {
                    let (mut window, mut client) = (unsafe { std::mem::zeroed::<RECT>() }, unsafe { std::mem::zeroed::<RECT>() });
                    let (fw, fh) = if unsafe { GetWindowRect(hwnd, &mut window) != 0 && GetClientRect(hwnd, &mut client) != 0 } {
                        super::frame_size((window.right - window.left, window.bottom - window.top), (client.right - client.left, client.bottom - client.top))
                    } else {
                        (0, 0)
                    };
                    let (w, h) = super::min_track_size(w, h, unsafe { GetDpiForWindow(hwnd) }, (fw, fh));
                    let info = unsafe { &mut *(lparam as *mut MINMAXINFO) };
                    info.ptMinTrackSize.x = w;
                    info.ptMinTrackSize.y = h;
                }
            }
            return r;
        }
        WM_NCDESTROY => {
            STATE.with_borrow_mut(|s| {
                s.min_sizes.remove(&(hwnd as usize));
                s.subclassed.remove(&(hwnd as usize));
            });
            unsafe { RemoveWindowSubclass(hwnd, Some(subclass_proc), SUBCLASS_ID) };
            STATE.with_borrow_mut(|s| {
                if s.hwnd == hwnd as usize {
                    s.hwnd = 0;
                }
            });
        }
        _ => {}
    }
    unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) }
}

/// The minimum size of an open window: the next `WM_GETMINMAXINFO` (a resize or a move) uses it. Windows opened through
/// [`application`] are subclassed.
pub fn set_min_size(window: &gpui::Window, width: f32, height: f32) -> bool {
    use raw_window_handle::HasWindowHandle;
    let Ok(handle) = HasWindowHandle::window_handle(window) else { return false };
    let RawWindowHandle::Win32(h) = handle.as_raw() else { return false };
    let hwnd = h.hwnd.get() as usize;
    STATE.with_borrow_mut(|s| {
        if s.subclassed.contains(&hwnd) {
            s.min_sizes.insert(hwnd, (width, height));
            true
        } else {
            false
        }
    })
}

fn subclass(window: &dyn PlatformWindow) {
    let Ok(handle) = window.window_handle() else { return };
    if let RawWindowHandle::Win32(h) = handle.as_raw() {
        let hwnd = h.hwnd.get() as HWND;
        if unsafe { SetWindowSubclass(hwnd, Some(subclass_proc), SUBCLASS_ID, 0) } == 0 {
            log::warn!("could not subclass a window for the ShareX cursors");
        } else {
            STATE.with_borrow_mut(|s| s.subclassed.insert(hwnd as usize));
        }
    }
}

/// GPUI's platform, unchanged but for the cursors. Every method passes through, the ones with default bodies too, so
/// the wrapped platform behaves as it does on its own.
struct CursorPlatform {
    inner: Rc<dyn Platform>,
    text_system: Arc<BidiTextSystem>,
}

impl Platform for CursorPlatform {
    fn open_window(&self, handle: AnyWindowHandle, options: WindowParams) -> anyhow::Result<Box<dyn PlatformWindow>> {
        let window = self.inner.open_window(handle, options)?;
        subclass(window.as_ref());
        Ok(window)
    }

    fn set_cursor_style(&self, style: CursorStyle) {
        let (style, shown) = translate(style);
        self.inner.set_cursor_style(style);
        style_changed(style, shown, self.inner.is_cursor_visible());
    }

    // Everything else passes through.

    fn platform_info(&self) -> PlatformInfo {
        self.inner.platform_info()
    }
    fn background_executor(&self) -> BackgroundExecutor {
        self.inner.background_executor()
    }
    fn foreground_executor(&self) -> ForegroundExecutor {
        self.inner.foreground_executor()
    }
    fn text_system(&self) -> Arc<dyn PlatformTextSystem> {
        self.text_system.clone()
    }
    fn run(&self, on_finish_launching: Box<dyn 'static + FnOnce()>) {
        self.inner.run(on_finish_launching)
    }
    fn quit(&self) {
        self.inner.quit()
    }
    fn set_initial_windowing(&self, request: WindowingRequest) {
        self.inner.set_initial_windowing(request)
    }
    fn request_windowing(&self, request: WindowingRequest) -> Task<anyhow::Result<()>> {
        self.inner.request_windowing(request)
    }
    fn restart(&self, binary_path: Option<PathBuf>, arguments: Vec<OsString>) {
        self.inner.restart(binary_path, arguments)
    }
    fn activate(&self, ignoring_other_apps: bool) {
        self.inner.activate(ignoring_other_apps)
    }
    fn set_activation_policy(&self, policy: ActivationPolicy) {
        self.inner.set_activation_policy(policy)
    }
    fn hide(&self) {
        self.inner.hide()
    }
    fn hide_other_apps(&self) {
        self.inner.hide_other_apps()
    }
    fn unhide_other_apps(&self) {
        self.inner.unhide_other_apps()
    }
    fn displays(&self) -> Vec<Rc<dyn PlatformDisplay>> {
        self.inner.displays()
    }
    fn primary_display(&self) -> Option<Rc<dyn PlatformDisplay>> {
        self.inner.primary_display()
    }
    fn on_displays_changed(&self, callback: Box<dyn FnMut()>) {
        self.inner.on_displays_changed(callback)
    }
    fn active_window(&self) -> Option<AnyWindowHandle> {
        self.inner.active_window()
    }
    fn window_stack(&self) -> Option<Vec<AnyWindowHandle>> {
        self.inner.window_stack()
    }
    fn is_screen_capture_supported(&self) -> bool {
        self.inner.is_screen_capture_supported()
    }
    fn screen_capture_sources(&self) -> oneshot::Receiver<anyhow::Result<Vec<Rc<dyn ScreenCaptureSource>>>> {
        self.inner.screen_capture_sources()
    }
    fn window_appearance(&self) -> WindowAppearance {
        self.inner.window_appearance()
    }
    fn set_window_appearance(&self, appearance: Option<WindowAppearance>) {
        self.inner.set_window_appearance(appearance)
    }
    fn button_layout(&self) -> Option<WindowButtonLayout> {
        self.inner.button_layout()
    }
    fn open_url(&self, url: &str) {
        self.inner.open_url(url)
    }
    fn on_open_urls(&self, callback: Box<dyn FnMut(Vec<String>)>) {
        self.inner.on_open_urls(callback)
    }
    fn register_url_scheme(&self, url: &str) -> Task<anyhow::Result<()>> {
        self.inner.register_url_scheme(url)
    }
    fn prompt_for_paths(&self, options: PathPromptOptions) -> oneshot::Receiver<anyhow::Result<Option<Vec<PathBuf>>>> {
        self.inner.prompt_for_paths(options)
    }
    fn prompt_for_new_path(&self, directory: &Path, suggested_name: Option<&str>) -> oneshot::Receiver<anyhow::Result<Option<PathBuf>>> {
        self.inner.prompt_for_new_path(directory, suggested_name)
    }
    fn can_select_mixed_files_and_dirs(&self) -> bool {
        self.inner.can_select_mixed_files_and_dirs()
    }
    fn reveal_path(&self, path: &Path) {
        self.inner.reveal_path(path)
    }
    fn open_with_system(&self, path: &Path) {
        self.inner.open_with_system(path)
    }
    fn on_quit(&self, callback: Box<dyn FnMut() -> bool>) {
        self.inner.on_quit(callback)
    }
    fn on_reopen(&self, callback: Box<dyn FnMut()>) {
        self.inner.on_reopen(callback)
    }
    fn on_system_sleep(&self, callback: Box<dyn FnMut()>) {
        self.inner.on_system_sleep(callback)
    }
    fn on_system_wake(&self, callback: Box<dyn FnMut()>) {
        self.inner.on_system_wake(callback)
    }
    fn on_app_lifecycle(&self, callback: Box<dyn FnMut(AppLifecyclePhase)>) {
        self.inner.on_app_lifecycle(callback)
    }
    fn on_memory_warning(&self, callback: Box<dyn FnMut()>) {
        self.inner.on_memory_warning(callback)
    }
    fn gestures(&self) -> Option<Rc<dyn PlatformGestures>> {
        self.inner.gestures()
    }
    fn set_menus(&self, menus: Vec<Menu>, keymap: &Keymap) {
        self.inner.set_menus(menus, keymap)
    }
    fn get_menus(&self) -> Option<Vec<OwnedMenu>> {
        self.inner.get_menus()
    }
    fn set_dock_menu(&self, menu: Vec<MenuItem>, keymap: &Keymap) {
        self.inner.set_dock_menu(menu, keymap)
    }
    fn perform_dock_menu_action(&self, action: usize) {
        self.inner.perform_dock_menu_action(action)
    }
    fn add_recent_document(&self, path: &Path) {
        self.inner.add_recent_document(path)
    }
    fn update_jump_list(&self, menus: Vec<MenuItem>, entries: Vec<SmallVec<[PathBuf; 2]>>) -> Task<Vec<SmallVec<[PathBuf; 2]>>> {
        self.inner.update_jump_list(menus, entries)
    }
    // The three below have defaults in the trait, so leaving one out would still build and hide GPUI's own answer.
    fn debug_state(&self) -> serde_json::Value {
        self.inner.debug_state()
    }
    fn text_scale_factor(&self) -> f32 {
        self.inner.text_scale_factor()
    }
    fn on_text_scale_factor_change(&self, callback: Box<dyn FnMut()>) {
        self.inner.on_text_scale_factor_change(callback)
    }
    fn on_app_menu_action(&self, callback: Box<dyn FnMut(&dyn Action)>) {
        self.inner.on_app_menu_action(callback)
    }
    fn on_will_open_app_menu(&self, callback: Box<dyn FnMut()>) {
        self.inner.on_will_open_app_menu(callback)
    }
    fn on_validate_app_menu_command(&self, callback: Box<dyn FnMut(&dyn Action) -> bool>) {
        self.inner.on_validate_app_menu_command(callback)
    }
    fn thermal_state(&self) -> ThermalState {
        self.inner.thermal_state()
    }
    fn on_thermal_state_change(&self, callback: Box<dyn FnMut()>) {
        self.inner.on_thermal_state_change(callback)
    }
    fn prevent_idle_sleep(&self, reason: &str) -> Task<anyhow::Result<ActivityGuard>> {
        self.inner.prevent_idle_sleep(reason)
    }
    fn power_mode(&self) -> PowerMode {
        self.inner.power_mode()
    }
    fn on_power_mode_change(&self, callback: Box<dyn FnMut()>) {
        self.inner.on_power_mode_change(callback)
    }
    fn set_app_identity(&self, identifier: &str, name: &str) {
        self.inner.set_app_identity(identifier, name)
    }
    fn show_system_notification(&self, notification: SystemNotification) {
        self.inner.show_system_notification(notification)
    }
    fn dismiss_system_notification(&self, tag: &str) -> Task<()> {
        self.inner.dismiss_system_notification(tag)
    }
    fn on_system_notification_response(&self, callback: Box<dyn FnMut(SystemNotificationResponse)>) {
        self.inner.on_system_notification_response(callback)
    }
    fn compositor_name(&self) -> &'static str {
        self.inner.compositor_name()
    }
    fn graphical_environment(&self) -> Option<GraphicalEnvironment> {
        self.inner.graphical_environment()
    }
    fn app_path(&self) -> anyhow::Result<PathBuf> {
        self.inner.app_path()
    }
    fn path_for_auxiliary_executable(&self, name: &str) -> anyhow::Result<PathBuf> {
        self.inner.path_for_auxiliary_executable(name)
    }
    fn hide_cursor_until_mouse_moves(&self) {
        self.inner.hide_cursor_until_mouse_moves()
    }
    fn is_cursor_visible(&self) -> bool {
        self.inner.is_cursor_visible()
    }
    fn should_auto_hide_scrollbars(&self) -> bool {
        self.inner.should_auto_hide_scrollbars()
    }
    fn read_from_clipboard(&self) -> Option<ClipboardItem> {
        self.inner.read_from_clipboard()
    }
    fn write_to_clipboard(&self, item: ClipboardItem) {
        self.inner.write_to_clipboard(item)
    }
    fn read_from_clipboard_async(&self) -> Task<Result<Option<ClipboardItem>, ClipboardReadError>> {
        self.inner.read_from_clipboard_async()
    }
    fn write_credentials(&self, url: &str, username: &str, password: &[u8]) -> Task<anyhow::Result<()>> {
        self.inner.write_credentials(url, username, password)
    }
    fn read_credentials(&self, url: &str) -> Task<anyhow::Result<Option<(String, Vec<u8>)>>> {
        self.inner.read_credentials(url)
    }
    fn delete_credentials(&self, url: &str) -> Task<anyhow::Result<()>> {
        self.inner.delete_credentials(url)
    }
    fn keyboard_layout(&self) -> Box<dyn PlatformKeyboardLayout> {
        self.inner.keyboard_layout()
    }
    fn keyboard_mapper(&self) -> Rc<dyn PlatformKeyboardMapper> {
        self.inner.keyboard_mapper()
    }
    fn on_keyboard_layout_change(&self, callback: Box<dyn FnMut()>) {
        self.inner.on_keyboard_layout_change(callback)
    }
}

/// GPUI's DirectWrite text system, with right-to-left text put in visual order ([`super::bidi_layout`], #1284).
/// Every other method passes through.
struct BidiTextSystem {
    inner: Arc<dyn PlatformTextSystem>,
}

impl PlatformTextSystem for BidiTextSystem {
    fn layout_line(&self, text: &str, font_size: gpui::Pixels, runs: &[gpui::FontRun]) -> gpui::LineLayout {
        let layout = self.inner.layout_line(text, font_size, runs);
        if !super::bidi_layout::has_right_to_left(text) {
            return layout;
        }
        let units_per_em = RefCell::new(HashMap::new());
        super::bidi_layout::reorder(text, layout, |font_id, glyph_id| {
            let units = *units_per_em
                .borrow_mut()
                .entry(font_id)
                .or_insert_with(|| self.inner.font_metrics(font_id).units_per_em.max(1) as f32);
            // One glyph's own advance inside a shaped cluster (a mark's is 0), not a sum standing for a width.
            let advance = self.inner.advance(font_id, glyph_id).map_or(0.0, |a| a.width);
            advance * f32::from(font_size) / units
        })
    }

    fn add_fonts(&self, fonts: Vec<std::borrow::Cow<'static, [u8]>>) -> anyhow::Result<()> {
        self.inner.add_fonts(fonts)
    }
    fn set_missing_glyph_sink(&self, sink: Option<Arc<dyn gpui::MissingGlyphSink>>) {
        self.inner.set_missing_glyph_sink(sink)
    }
    fn all_font_names(&self) -> Vec<String> {
        self.inner.all_font_names()
    }
    fn font_id(&self, descriptor: &gpui::Font) -> anyhow::Result<gpui::FontId> {
        self.inner.font_id(descriptor)
    }
    fn prewarm_fonts(&self, font_ids: &[gpui::FontId]) {
        self.inner.prewarm_fonts(font_ids)
    }
    fn font_metrics(&self, font_id: gpui::FontId) -> gpui::FontMetrics {
        self.inner.font_metrics(font_id)
    }
    fn typographic_bounds(&self, font_id: gpui::FontId, glyph_id: gpui::GlyphId) -> anyhow::Result<gpui::Bounds<f32>> {
        self.inner.typographic_bounds(font_id, glyph_id)
    }
    fn advance(&self, font_id: gpui::FontId, glyph_id: gpui::GlyphId) -> anyhow::Result<gpui::Size<f32>> {
        self.inner.advance(font_id, glyph_id)
    }
    fn glyph_for_char(&self, font_id: gpui::FontId, ch: char) -> Option<gpui::GlyphId> {
        self.inner.glyph_for_char(font_id, ch)
    }
    fn glyph_raster_bounds(&self, params: &gpui::RenderGlyphParams) -> anyhow::Result<gpui::Bounds<gpui::DevicePixels>> {
        self.inner.glyph_raster_bounds(params)
    }
    fn rasterize_glyph(
        &self,
        params: &gpui::RenderGlyphParams,
        raster_bounds: gpui::Bounds<gpui::DevicePixels>,
    ) -> anyhow::Result<(gpui::Size<gpui::DevicePixels>, Vec<u8>)> {
        self.inner.rasterize_glyph(params, raster_bounds)
    }
    fn recommended_rendering_mode(&self, font_id: gpui::FontId, font_size: gpui::Pixels) -> gpui::TextRenderingMode {
        self.inner.recommended_rendering_mode(font_id, font_size)
    }
    fn glyph_dilation_for_color(&self, color: gpui::Hsla) -> u8 {
        self.inner.glyph_dilation_for_color(color)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::Graphics::Gdi::{CreateCompatibleDC, DeleteDC, SelectObject};
    use windows_sys::Win32::UI::WindowsAndMessaging::{DI_NORMAL, DestroyCursor, DrawIconEx};

    /// Draws the cursor over white and checks the soft edges of a scaled cursor blend as straight alpha, the way
    /// `CustomCursor::image` makes them.
    #[test]
    fn scaled_cursors_draw_with_their_alpha() {
        for kind in CustomCursor::ALL {
            let image = kind.image(1.5).unwrap();
            // Black and white blend the same either way; a grey soft pixel tells straight from premultiplied alpha.
            let telling = |p: &image::Rgba<u8>| {
                let a = p[3] as f32 / 255.0;
                let c = p[0] as f32;
                p[3] < 255 && ((c + 255.0 * (1.0 - a)).min(255.0) - (c * a + 255.0 * (1.0 - a))).abs() > 10.0
            };
            assert!(image.image.pixels().any(telling), "{kind:?} has no soft grey pixel to check");
            let cursor = create_cursor(&image).unwrap();
            let (w, h) = image.image.dimensions();
            unsafe {
                let mut bmi: BITMAPINFO = std::mem::zeroed();
                bmi.bmiHeader = BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w as i32,
                    biHeight: -(h as i32),
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB,
                    ..std::mem::zeroed()
                };
                let dc = CreateCompatibleDC(std::ptr::null_mut());
                let mut bits = std::ptr::null_mut();
                let target = CreateDIBSection(dc, &bmi, DIB_RGB_COLORS, &mut bits, std::ptr::null_mut(), 0);
                let px = std::slice::from_raw_parts_mut(bits as *mut u8, (w * h * 4) as usize);
                px.fill(255);
                let old = SelectObject(dc, target);
                assert_ne!(DrawIconEx(dc, 0, 0, cursor, w as i32, h as i32, 0, std::ptr::null_mut(), DI_NORMAL), 0);
                for (i, p) in image.image.pixels().enumerate() {
                    let a = p[3] as f32 / 255.0;
                    for c in 0..3 {
                        let want = p[2 - c] as f32 * a + 255.0 * (1.0 - a);
                        let got = px[i * 4 + c] as f32;
                        assert!((got - want).abs() <= 3.0, "{kind:?} pixel {i}: {got} for {want}");
                    }
                }
                SelectObject(dc, old);
                DeleteObject(target);
                DeleteDC(dc);
                DestroyCursor(cursor);
            }
        }
    }

    #[test]
    fn view_styles_translate_for_gpui() {
        assert_eq!(translate(CursorStyle::Crosshair), (CursorStyle::Crosshair, Some(Shown::ShareX(CustomCursor::Crosshair))));
        assert_eq!(translate(CursorStyle::ClosedHand), (CursorStyle::ClosedHand, Some(Shown::ShareX(CustomCursor::ClosedHand))));
        assert_eq!(translate(SYSTEM_CROSSHAIR), (CursorStyle::Crosshair, None));
        assert_eq!(translate(SIZE_ALL), (CursorStyle::Arrow, Some(Shown::SizeAll)));
        assert_eq!(translate(HIDDEN), (CursorStyle::Arrow, Some(Shown::Hidden)));
        assert_eq!(translate(CursorStyle::PointingHand), (CursorStyle::PointingHand, None));
    }

    /// Arabic, Hebrew and Persian through DirectWrite and the wrapper read from the right: a word's first letter is its
    /// rightmost glyph, and in a mixed caption the Latin text stays on the left and the number left of the Arabic.
    #[test]
    fn right_to_left_text_reads_from_the_right() {
        let text_system = BidiTextSystem { inner: gpui::platform::current_platform(false).text_system() };
        let font_id = text_system.font_id(&crate::fonts::font("Segoe UI")).unwrap();
        let layout = |text: &str| {
            let runs = [gpui::FontRun { len: text.len(), font_id }];
            let layout = text_system.layout_line(text, gpui::px(20.0), &runs);
            let glyphs: Vec<(usize, f32)> = layout
                .runs
                .iter()
                .flat_map(|run| run.glyphs.iter())
                .map(|g| (g.index, f32::from(g.position.x)))
                .collect();
            assert!(glyphs.windows(2).all(|w| w[0].1 <= w[1].1), "{text:?} glyphs left to right: {glyphs:?}");
            glyphs
        };
        for word in ["مرحبا", "שלום", "فارسی"] {
            let indices: Vec<usize> = layout(word).iter().map(|g| g.0).collect();
            let mut logical = indices.clone();
            logical.sort_unstable();
            logical.reverse();
            assert_eq!(indices, logical, "{word:?}");
        }
        let text = "ShareX مرحبا 123";
        let indices: Vec<usize> = layout(text).iter().map(|g| g.0).collect();
        let arabic = text.find('م').unwrap();
        let digits = text.find('1').unwrap();
        assert_eq!(indices[..7], [0, 1, 2, 3, 4, 5, 6], "ShareX and its space first");
        assert_eq!(indices[7..10], [digits, digits + 1, digits + 2], "then the number, left to right");
        assert_eq!(*indices.last().unwrap(), arabic, "the Arabic word ends with its first letter");
        // Persian's zero width non-joiner opens no gap: "ه" keeps the room DirectWrite gave it before "ص".
        let text = "به\u{200c}صورت";
        let x_of = |glyphs: &[(usize, f32)], index: usize| glyphs.iter().find(|g| g.0 == index).unwrap().1;
        let raw = text_system.inner.layout_line(text, gpui::px(20.0), &[gpui::FontRun { len: text.len(), font_id }]);
        let raw: Vec<(usize, f32)> =
            raw.runs.iter().flat_map(|r| r.glyphs.iter()).map(|g| (g.index, f32::from(g.position.x))).collect();
        let shown = layout(text);
        let heh = x_of(&raw, "به\u{200c}".len()) - x_of(&raw, 2);
        assert!((x_of(&shown, 0) - x_of(&shown, 2) - heh).abs() < 0.01, "{raw:?} {shown:?}");
        let latin = layout("Application settings");
        assert_eq!(latin.len(), "Application settings".len());
    }

}
