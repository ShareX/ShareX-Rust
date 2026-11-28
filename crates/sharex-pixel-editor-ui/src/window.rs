//! `PixelEditorWindow`: the window with its own title bar (`PixelEditorWindow.Documents.cs` `CreateTitleBar`), the tool
//! options bar, the toolbar, the document tabs over the canvas area and the timeline, the dock on the right and the
//! status bar (`PixelEditorWindow.cs`), opening and closing, and the start screen shown while no sprite is open.
//!
//! The editor state the tools act on ([`Editor`], [`ToolManager`]) lives here from the start; the canvas, toolbar,
//! panels, timeline and menus that draw it come in the later parts of #125.

use std::path::Path;
use std::sync::Arc;

use gpui::{
    App, AppContext, Bounds, Context, FocusHandle, Focusable, FontWeight, ImageSource, InteractiveElement, IntoElement, ParentElement, Render,
    RenderImage, SharedString, StatefulInteractiveElement, Styled, TitlebarOptions, Window, WindowBounds, WindowControlArea, WindowHandle, WindowOptions,
    div, img, prelude::FluentBuilder, px, relative, size,
};
use sharex_icons::pixel_editor as icons;
use sharex_l10n::{pixel_editor as s, tr};
use sharex_photo_editor_ui::chrome::{self, caption_button};
use sharex_photo_editor_ui::layout as placement;
use sharex_pixel_editor::editor::Editor;
use sharex_pixel_editor::tools::ToolManager;
use sharex_theme::photo_editor::{colors as c, metrics as m};
use sharex_theme::pixel_editor::metrics as pm;
use sharex_ui::{Theme, hsla, icon};

use crate::layout;
use crate::settings_file::SettingsFile;
use crate::start_screen;
use crate::PixelEditorServices;

pub struct PixelEditorWindow {
    pub(crate) services: PixelEditorServices,
    /// The file's window state; the editor's settings are `editor.settings`.
    window_state: sharex_photo_editor_ui::settings::WindowState,
    pub(crate) editor: Editor,
    pub(crate) tools: ToolManager,
    /// The Tab key's state (`TogglePanels`).
    panels_hidden: bool,
    /// The window's bounds the last time it was normal (x, y, width, height), whether it is maximized and whether it is
    /// full screen, kept as they change (`QueueWindowPlacementSave`), so the settings can be saved without the window
    /// (on quit) and whatever GPUI reports for a maximized window on each system.
    placement: Tracked,
    /// The title last given to the system's window (`UpdateTitle`).
    native_title: String,
    focus: FocusHandle,
    title_icon: Option<(u32, Option<Arc<RenderImage>>)>,
    pub(crate) start: start_screen::StartState,
}

/// Where Windows puts a minimized window, in device pixels (no other system puts a window there).
const MINIMIZED_ORIGIN: f32 = -32000.0;


type Rect = (f32, f32, f32, f32);

/// What GPUI's `window_bounds()` reports.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Reported {
    Windowed(Rect),
    Maximized(Rect),
    FullScreen,
}

/// GPUI's `WindowBounds` with its rectangle turned into a [`Rect`].
pub(crate) enum ReportedBounds {
    Windowed(Rect),
    Maximized(Rect),
    Fullscreen,
}

impl Reported {
    /// What the window reports. X11 says a full screen window is `Windowed` at its full screen geometry, so the full
    /// screen state comes first.
    pub fn of(bounds: ReportedBounds, full_screen: bool) -> Reported {
        match bounds {
            _ if full_screen => Reported::FullScreen,
            ReportedBounds::Windowed(r) => Reported::Windowed(r),
            ReportedBounds::Maximized(r) => Reported::Maximized(r),
            ReportedBounds::Fullscreen => Reported::FullScreen,
        }
    }
}

/// What [`PixelEditorWindow::save_settings`] needs of the window, sampled whenever its bounds change and when it closes
/// or ShareX quits (`QueueWindowPlacementSave`, `SaveNormalWindowPlacement`). It takes the normal placement from what
/// each backend reports exactly:
/// - Windows reports the restore rectangle (`GetWindowPlacement`) in every state, maximized and minimized included;
/// - a window that isn't maximized is at its normal placement;
/// - otherwise (X11 reports a maximized window's current bounds and has no restore rectangle; macOS reports a zoomed
///   window as windowed) the last normal placement seen stays.
///
/// X11's backend reports geometry and the maximized state separately and doesn't report state changes at all, so a
/// window maximized or minimized just before it closes can still save its maximized bounds there (#803).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Tracked {
    pub normal: Option<Rect>,
    pub maximized: bool,
    pub full_screen: bool,
}

impl Tracked {
    /// A sample of the window: its current bounds, what `window_bounds()` reports, the display's scale factor and
    /// whether it is maximized.
    pub fn update(&mut self, current: Rect, reported: Reported, scale: f32, maximized: bool) {
        // Windows moves a minimized window to (-32000, -32000) device pixels; GPUI's bounds are logical (-25600 at
        // 125%). A minimized window keeps its maximized flag (`if (WindowState is Normal or Maximized)`).
        let at_minimized_spot = |v: f32| v * scale <= MINIMIZED_ORIGIN + 0.5;
        let minimized = at_minimized_spot(current.0) && at_minimized_spot(current.1);
        let usable = |r: Rect| r.2 > 0.0 && r.3 > 0.0;
        match reported {
            // Full screen leaves the placement and the flag as they were.
            Reported::FullScreen => {
                self.full_screen = true;
                return;
            }
            // Windows' restore rectangle, different from where the maximized window is.
            Reported::Maximized(restore) if restore != current && usable(restore) => self.normal = Some(restore),
            Reported::Maximized(_) => {}
            Reported::Windowed(r) if !maximized && usable(r) => self.normal = Some(r),
            Reported::Windowed(_) => {}
        }
        self.full_screen = false;
        if !minimized {
            self.maximized = maximized;
        }
    }

    /// `SaveSettings`' part for the window: the last normal placement, then whether it is maximized; a full screen
    /// window leaves the maximized flag as it was.
    pub fn save(&self, remember: bool, state: &mut sharex_photo_editor_ui::settings::WindowState) {
        use sharex_photo_editor_ui::settings::{DrawingPoint, DrawingSize};
        if !remember {
            return;
        }
        if let Some((x, y, w, h)) = self.normal {
            // C# stores the normal placement as the window moves, without touching `IsMaximized`.
            state.size = DrawingSize::new(w.round() as i32, h.round() as i32);
            state.location = DrawingPoint::new(x.round() as i32, y.round() as i32);
        }
        if !self.full_screen {
            state.is_maximized = self.maximized;
        }
    }
}

/// Opens a Pixel editor window where its settings say (`ApplySavedWindowState`), or centred on the host's screen.
pub(crate) fn open(services: PixelEditorServices, cx: &mut App) -> anyhow::Result<WindowHandle<PixelEditorWindow>> {
    let file = SettingsFile::load(services.settings_file_path.as_deref());
    let displays = cx.displays();
    let screens: Vec<(f32, f32, f32, f32)> = displays
        .iter()
        .map(|d| {
            let b = d.bounds();
            (f32::from(b.origin.x), f32::from(b.origin.y), f32::from(b.size.width), f32::from(b.size.height))
        })
        .collect();
    let target = services.display.and_then(|id| displays.iter().position(|d| d.id() == id));
    let place = placement::placement(file.editor.remember_window_state, &file.window_state, (pm::WINDOW_WIDTH, pm::WINDOW_HEIGHT), &screens, target);
    let display_id = place.screen.map(|i| displays[i].id());
    let window_size = size(px(place.width), px(place.height));
    let bounds = match place.origin {
        Some((x, y)) => Bounds { origin: gpui::point(px(x), px(y)), size: window_size },
        None => Bounds::centered(display_id, window_size, cx),
    };
    let title = SharedString::from(tr(s::Window_Title));
    let options = WindowOptions {
        window_bounds: Some(if place.maximized { WindowBounds::Maximized(bounds) } else { WindowBounds::Windowed(bounds) }),
        titlebar: Some(TitlebarOptions { title: Some(title.clone()), appears_transparent: true, traffic_light_position: None }),
        window_min_size: Some(size(px(pm::WINDOW_MIN_WIDTH), px(pm::WINDOW_MIN_HEIGHT))),
        app_id: Some("ShareX".into()),
        display_id,
        ..Default::default()
    };
    cx.open_window(options, move |window, cx| {
        window.set_window_title(&title);
        let SettingsFile { editor: settings, window_state } = file;
        let view = cx.new(|cx| PixelEditorWindow {
            services,
            window_state,
            editor: Editor::new(settings),
            tools: ToolManager::new(),
            panels_hidden: false,
            placement: Tracked::default(),
            native_title: title.to_string(),
            focus: cx.focus_handle(),
            title_icon: None,
            start: Default::default(),
        });
        // `ApplyVisibility` refreshes the start screen as it first shows.
        view.update(cx, |v, cx| {
            v.refresh_start_screen();
            v.track_placement(window);
            cx.observe_window_bounds(window, |v, window, _| v.track_placement(window)).detach();
        });
        let focus = view.read(cx).focus.clone();
        window.focus(&focus, cx);
        let v = view.clone();
        window.on_window_should_close(cx, move |window, cx| v.update(cx, |v, cx| v.closing(window, cx)));
        view
    })
}

impl Focusable for PixelEditorWindow {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl PixelEditorWindow {
    /// `BringToFront`: activates the window, restoring it when minimized.
    pub(crate) fn bring_to_front(&mut self, window: &mut Window, _cx: &mut Context<Self>) {
        window.activate_window();
    }

    /// `EditorCommands.OpenFile`. Sprites open with the canvas (#125, part 3).
    pub(crate) fn open_file(&mut self, path: &Path, _window: &mut Window, _cx: &mut Context<Self>) {
        log::warn!("Pixel editor: opening {} is not ported yet", path.display());
    }

    /// Runs a menu, start screen or tool command (`Execute`). The commands come with part 5 of #125.
    pub(crate) fn execute(&mut self, command: &str, _window: &mut Window, _cx: &mut Context<Self>) {
        log::warn!("Pixel editor: the {command} command is not ported yet");
    }

    /// A start screen template: a new sprite of that size (`OpenSprite(sprite, History_New)`). It opens in the editor
    /// state now and is drawn once the canvas is ported.
    pub(crate) fn open_template(&mut self, template: (i32, i32), _window: &mut Window, cx: &mut Context<Self>) {
        self.tools.open_sprite(&mut self.editor, crate::start::template_sprite(template), Some(tr(s::History_New)));
        log::warn!("Pixel editor: a {}x{} sprite is open but the canvas is not ported yet", template.0, template.1);
        cx.notify();
    }

    /// `RefreshStartScreen`: reads the recent files again.
    pub(crate) fn refresh_start_screen(&mut self) {
        self.start.refresh(&self.editor.settings);
    }

    pub(crate) fn track_placement(&mut self, window: &Window) {
        let rect = |b: Bounds<gpui::Pixels>| (f32::from(b.origin.x), f32::from(b.origin.y), f32::from(b.size.width), f32::from(b.size.height));
        let bounds = match window.window_bounds() {
            WindowBounds::Windowed(b) => ReportedBounds::Windowed(rect(b)),
            WindowBounds::Maximized(b) => ReportedBounds::Maximized(rect(b)),
            WindowBounds::Fullscreen(_) => ReportedBounds::Fullscreen,
        };
        let reported = Reported::of(bounds, window.is_fullscreen());
        self.placement.update(rect(window.bounds()), reported, window.scale_factor(), window.is_maximized());
    }

    /// `SaveSettings`: the window's placement, then the file.
    pub(crate) fn save_settings(&mut self) {
        self.placement.save(self.editor.settings.remember_window_state, &mut self.window_state);
        let file = SettingsFile { editor: self.editor.settings.clone(), window_state: self.window_state };
        file.save(self.services.settings_file_path.as_deref());
    }

    /// `UpdateTitle`: the system's window title names the open sprite.
    fn update_native_title(&mut self, window: &mut Window) {
        let title = match self.editor.sprite() {
            Some(sprite) => tr(s::Window_TitleWithSprite).replace("{0}", &sprite.display_name()),
            None => tr(s::Window_Title).to_owned(),
        };
        if title != self.native_title {
            window.set_window_title(&title);
            self.native_title = title;
        }
    }

    /// `OnClosing`: saves the settings. Asking about unsaved sprites comes with the documents (part 3).
    fn closing(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        self.editor.commit_floating();
        self.track_placement(window);
        self.save_settings();
        if let Some(handle) = window.window_handle().downcast::<PixelEditorWindow>() {
            cx.defer(move |cx| crate::window_closed(handle, cx));
        }
        true
    }

    /// The caption's close button: closes as the system's close does.
    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.closing(window, cx) {
            window.remove_window();
        }
    }

    fn title_icon(&mut self, window: &Window) -> Option<Arc<RenderImage>> {
        let px_size = (m::TITLE_ICON_SIZE * window.scale_factor()).round() as u32;
        if self.title_icon.as_ref().is_none_or(|(s, _)| *s != px_size) {
            let image = self.services.title_icon.as_ref().and_then(|f| f(px_size));
            self.title_icon = Some((px_size, image));
        }
        self.title_icon.as_ref().and_then(|(_, i)| i.clone())
    }

    /// The title bar's text: the sprite's name (with ` *` while unsaved), or "Pixel Editor" (`UpdateTitle`).
    fn title_text(&self) -> String {
        match self.editor.sprite() {
            Some(sprite) => format!("{}{}", sprite.display_name(), if sprite.is_dirty() { " *" } else { "" }),
            None => tr(s::Window_Name).to_owned(),
        }
    }

    /// `CreateTitleBar`: the icon and menu on the left, the sprite's name centred on the window when it fits
    /// (`TitleBarPanel`), the command palette button and the caption buttons on the right. Everything but the menu and
    /// the buttons drags the window.
    fn title_bar(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let maximized = window.is_maximized();
        let drag = || div().h_full().window_control_area(WindowControlArea::Drag);
        let icon_image = self.title_icon(window);
        let left = div()
            .flex_1()
            .flex_basis(px(0.0))
            .h_full()
            .flex()
            .items_center()
            .child(drag().w(px(chrome::SYSTEM_BUTTONS_INSET)).flex_none())
            .child(
                drag()
                    .flex_none()
                    .flex()
                    .items_center()
                    .pl(px(m::TITLE_ICON_MARGIN_LEFT))
                    .pr(px(m::TITLE_ICON_MARGIN_RIGHT))
                    .child(match icon_image {
                        Some(i) => img(ImageSource::Render(i)).size(px(m::TITLE_ICON_SIZE)).into_any_element(),
                        None => div().size(px(m::TITLE_ICON_SIZE)).into_any_element(),
                    }),
            )
            .child(menu_bar())
            .child(drag().flex_1());
        let title = div()
            .flex_shrink(1.0)
            .min_w_0()
            .h_full()
            .px(px(m::TITLE_TEXT_MARGIN))
            .flex()
            .items_center()
            .window_control_area(WindowControlArea::Drag)
            .child(div().min_w_0().overflow_hidden().text_ellipsis().whitespace_nowrap().text_color(hsla(c::TEXT_DIM)).child(self.title_text()));
        // `CommandRegistry.GetGesture("help.commandPalette")`: a saved shortcut, none when it was taken away, else the
        // default.
        let gesture = match self.editor.settings.shortcuts.iter().find(|(id, _)| id == "help.commandPalette") {
            Some((_, custom)) => custom.clone().filter(|g| !g.trim().is_empty()),
            None => Some(COMMAND_PALETTE_GESTURE.to_owned()),
        };
        let search_tip = match gesture {
            Some(g) => format!("{} ({g})", tr(s::Command_CommandPalette).replace("...", "")),
            None => tr(s::Command_CommandPalette).replace("...", ""),
        };
        let search = sharex_ui::a11y::button(div().id("px-command-palette"), search_tip.clone())
            .flex_none()
            .mr(px(pm::SEARCH_MARGIN_RIGHT))
            .w(px(pm::SEARCH_ICON_SIZE + 12.0))
            .h(px(pm::SEARCH_ICON_SIZE + 10.0))
            .rounded(px(3.0))
            .flex()
            .items_center()
            .justify_center()
            .hover(|s| s.bg(hsla(c::HOVER)))
            .tooltip(chrome::tooltip(search_tip))
            .on_click(cx.listener(|v, _, window, cx| v.execute("help.commandPalette", window, cx)))
            .child(icon(icons::ZOOM, pm::SEARCH_ICON_SIZE, c::TEXT));
        let close = cx.listener(|v, _, window, cx| v.close(window, cx));
        let right = div().flex_1().flex_basis(px(0.0)).h_full().flex().items_center().child(drag().flex_1()).child(search).when(chrome::DRAWS_CAPTION_BUTTONS, |d| {
            d.child(caption_button("px-minimize", tr(s::TitleBar_Minimize), chrome::MINIMIZE_GLYPH, WindowControlArea::Min, false).on_click(|_, window, _| window.minimize_window()))
                .child(
                    caption_button(
                        "px-maximize",
                        tr(if maximized { s::TitleBar_Restore } else { s::TitleBar_Maximize }),
                        if maximized { chrome::RESTORE_GLYPH } else { chrome::MAXIMIZE_GLYPH },
                        WindowControlArea::Max,
                        false,
                    )
                    .on_click(|_, window, _| window.zoom_window()),
                )
                .child(caption_button("px-close", tr(s::Command_Close), chrome::CLOSE_GLYPH, WindowControlArea::Close, true).on_click(close))
        });
        div().id("px-title-bar").flex_none().h(px(m::TITLE_BAR_HEIGHT)).w_full().flex().items_center().bg(hsla(c::CHROME)).child(left).child(title).child(right)
    }
}

/// The command palette's default shortcut (`R("help.commandPalette", ..., "Ctrl+Shift+P")`).
const COMMAND_PALETTE_GESTURE: &str = "Ctrl+Shift+P";

/// The top level menus of `EditorCommands.MainMenu`. Their items come with the commands (#125, part 5).
pub(crate) const MENUS: [sharex_l10n::Key; 9] =
    [s::Menu_File, s::Menu_Edit, s::Menu_Sprite, s::Menu_Layer, s::Menu_Frame, s::Menu_Select, s::Menu_Effects, s::Menu_View, s::Menu_Help];

/// The menu headers (`Menu > MenuItem` of the Photo editor theme: 24 high, 9,3 padding, radius 3, the hover fill).
fn menu_bar() -> impl IntoElement {
    div().flex_none().h(px(m::MENU_HEIGHT)).px(px(m::MENU_PADDING_X)).flex().items_center().children(MENUS.into_iter().enumerate().map(|(i, key)| {
        div()
            .id(("px-menu", i))
            .h(px(m::MENU_HEADER_HEIGHT))
            .px(px(m::MENU_HEADER_PADDING_X))
            .rounded(px(m::MENU_HEADER_RADIUS))
            .flex()
            .items_center()
            .whitespace_nowrap()
            .text_color(hsla(c::TEXT))
            .hover(|s| s.bg(hsla(c::HOVER)))
            .child(chrome::access_text(tr(key)).0)
    }))
}

/// The status bar: the zoom box, the sprite's size and the pointer's position on the left, the status text filling
/// the rest; all empty while no sprite is open (`RefreshStatus`).
fn status_bar() -> impl IntoElement {
    div()
        .flex_none()
        .mt(px(m::STATUS_MARGIN_TOP))
        .h(px(m::STATUS_HEIGHT))
        .bg(hsla(c::CHROME))
        .child(div().mx(px(m::STATUS_MARGIN_X)).h_full().flex().items_center().text_size(px(m::SMALL_FONT_SIZE)).text_color(hsla(c::TEXT_DIM)))
}

/// The toolbar's width (`ToolbarControl.ApplyColumns`): two 34px columns plus 8, or one column wide enough for the
/// colour widget.
pub(crate) fn toolbar_width(two_columns: bool) -> f32 {
    const COLOR_WIDGET_WIDTH: f32 = 46.0;
    if two_columns { m::TOOLBAR_BUTTON_WIDTH * 2.0 + 8.0 } else { (m::TOOLBAR_BUTTON_WIDTH + 6.0).max(COLOR_WIDGET_WIDTH + 2.0) }
}

impl Render for PixelEditorWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.update_native_title(window);
        let theme = Theme::get(cx);
        let (font, line_height) = (theme.font_family, theme.line_height);
        let full_screen = window.is_fullscreen();
        let vis = layout::visibility(&self.editor.settings, self.panels_hidden, full_screen, self.editor.sprite().is_some());
        let scale = window.scale_factor();
        let canvas_area = div().flex_1().min_h_0().relative().when(vis.start_screen, |d| d.child(start_screen::render(self, scale, cx)));
        let center = div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .when(vis.tabs, |d| d.child(div().flex_none().h(px(m::TAB_STRIP_HEIGHT)).bg(hsla(c::DEEP))))
            .child(canvas_area)
            .when(vis.timeline, |d| {
                d.child(div().flex_none().h(px(pm::SPLITTER_SIZE)).bg(hsla(c::GUTTER))).child(div().flex_none().h(px(vis.timeline_height as f32)).bg(hsla(c::CHROME)))
            });
        let body = div()
            .flex_1()
            .min_h_0()
            .flex()
            .when(vis.toolbar, |d| {
                d.child(div().flex_none().w(px(toolbar_width(self.editor.settings.toolbar_two_columns))).mr(px(m::TOOLBAR_MARGIN_RIGHT)).bg(hsla(c::CHROME)))
            })
            .child(center)
            .when(vis.dock, |d| {
                d.child(div().flex_none().w(px(pm::SPLITTER_SIZE)).bg(hsla(c::GUTTER))).child(div().flex_none().w(px(vis.dock_width as f32)).bg(hsla(c::CHROME)))
            });
        div()
            .id("pixel-editor")
            .track_focus(&self.focus)
            .size_full()
            .flex()
            .flex_col()
            .bg(hsla(c::GUTTER))
            .font_family(font)
            .text_size(px(m::FONT_SIZE))
            .line_height(relative(line_height))
            .font_weight(FontWeight::NORMAL)
            .text_color(hsla(c::TEXT))
            .when(vis.title_bar, |d| d.child(self.title_bar(window, cx)))
            .when(vis.options, |d| d.child(div().flex_none().h(px(m::OPTIONS_HEIGHT)).mb(px(m::OPTIONS_MARGIN_BOTTOM)).bg(hsla(c::CHROME))))
            .child(body)
            .child(status_bar())
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn toolbar_width_follows_the_columns() {
        assert_eq!(super::toolbar_width(true), 76.0);
        assert_eq!(super::toolbar_width(false), 48.0);
    }

    #[test]
    fn the_normal_placement_and_maximized_state_are_saved_as_tracked() {
        use super::Reported::{FullScreen, Maximized, Windowed};
        use sharex_photo_editor_ui::settings::{DrawingPoint, DrawingSize, WindowState};
        let state = |r: super::Rect, m| WindowState {
            location: DrawingPoint::new(r.0 as i32, r.1 as i32),
            size: DrawingSize::new(r.2 as i32, r.3 as i32),
            is_maximized: m,
        };
        let saved = |t: &super::Tracked| {
            let mut s = WindowState::default();
            t.save(true, &mut s);
            s
        };
        let (a, b) = ((10.0, 20.0, 900.0, 700.0), (30.0, 40.0, 1000.0, 800.0));
        let (big, other_big) = ((0.0, 0.0, 2560.0, 1400.0), (2560.0, 0.0, 1920.0, 1040.0));

        // Windows: the restore rectangle in every state.
        let mut t = super::Tracked::default();
        t.update(a, Windowed(a), 1.0, false);
        t.update(big, Maximized(a), 1.0, true);
        assert_eq!(saved(&t), state(a, true));
        // Minimized (at 125%) keeps the flag; the restore rectangle is still the placement.
        t.update((-25600.0, -25600.0, 720.0, 560.0), Windowed(a), 1.25, false);
        assert_eq!(saved(&t), state(a, true));
        // Restored, moved, maximized on a monitor of another size: the move is the placement.
        t.update(a, Windowed(a), 1.0, false);
        t.update(b, Windowed(b), 1.0, false);
        t.update(other_big, Maximized(b), 1.0, true);
        assert_eq!(saved(&t), state(b, true));
        // Full screen leaves the file's flag and placement.
        t.update(big, FullScreen, 1.0, false);
        let mut was = state(a, false);
        t.save(true, &mut was);
        assert_eq!(was, state(b, false));

        // macOS: a zoomed window says it is windowed at the zoomed bounds; the last normal placement stays.
        let mut m = super::Tracked::default();
        m.update(a, Windowed(a), 2.0, false);
        m.update(big, Windowed(big), 2.0, true);
        assert_eq!(saved(&m), state(a, true));

        // X11: full screen is reported as windowed at the full screen geometry; the state wins.
        let mut f = super::Tracked::default();
        f.update(b, Windowed(b), 1.0, false);
        let full = (0.0, 0.0, 2560.0, 1440.0);
        f.update(full, super::Reported::of(super::ReportedBounds::Windowed(full), true), 1.0, false);
        assert_eq!(saved(&f), state(b, false));
        assert!(f.full_screen);

        // X11: a maximized window reports its current bounds; the last normal placement stays.
        let mut x = super::Tracked::default();
        x.update(b, Windowed(b), 1.0, false);
        x.update(big, Maximized(big), 1.0, true);
        assert_eq!(saved(&x), state(b, true));

        let mut untouched = WindowState::default();
        t.save(false, &mut untouched);
        assert_eq!(untouched, WindowState::default());
    }

    #[test]
    fn menus_are_the_csharp_main_menu() {
        let shown: Vec<String> = super::MENUS.iter().map(|&k| sharex_photo_editor_ui::chrome::access_text(sharex_l10n::tr(k)).0).collect();
        assert_eq!(shown, ["File", "Edit", "Sprite", "Layer", "Frame", "Select", "Effects", "View", "Help"]);
    }
}
