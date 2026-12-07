//! `PixelEditorWindow`: the window with its own title bar (`PixelEditorWindow.Documents.cs` `CreateTitleBar`), the tool
//! options bar, the toolbar, the document tabs over the canvas area and the timeline, the dock on the right and the
//! status bar (`PixelEditorWindow.cs`), opening and closing, and the start screen shown while no sprite is open.
//!
//! The editor state the tools act on ([`Editor`], [`ToolManager`]) lives here from the start; the canvas, toolbar,
//! panels, timeline and menus that draw it come in the later parts of #125.

use sharex_ui::tooltip::TooltipExt as _;
use sharex_ui::fonts::TextFont as _;
use std::path::Path;
use std::sync::Arc;

use gpui::component::input::{Input, InputEvent, InputState};
use gpui::{
    App, AppContext, Bounds, Context, Entity, ExternalPaths, FocusHandle, Focusable, FontWeight, ImageSource, InteractiveElement, IntoElement,
    KeyDownEvent, KeyUpEvent, MouseButton, ParentElement, Render, RenderImage, SharedString, StatefulInteractiveElement, Styled, TitlebarOptions,
    Window, WindowBounds, WindowControlArea, WindowHandle, WindowOptions, div, img, prelude::FluentBuilder, px, relative, size,
};
use sharex_icons::pixel_editor as icons;
use sharex_l10n::{pixel_editor as s, tr};
use sharex_photo_editor_ui::chrome::{self, caption_button};
use sharex_photo_editor_ui::dock;
use sharex_photo_editor_ui::dock_view::{self, DockState};
use sharex_photo_editor_ui::layout as placement;
use sharex_photo_editor_ui::menu_keys::{KeyTurn, key_turn};
use sharex_pixel_editor::editor::Editor;
use sharex_pixel_editor::settings::equals_ignore_case;
use sharex_pixel_editor::tools::ToolManager;
use sharex_pixel_editor::{import, palettes};
use sharex_theme::photo_editor::{colors as c, metrics as m};
use sharex_theme::pixel_editor::{colors as pc, metrics as pm};
use sharex_ui::{Theme, hsla, icon};

use crate::canvas::{self, CanvasState};
use crate::documents;
use crate::layout;
use crate::rulers;
use crate::settings_file::SettingsFile;
use crate::start_screen;
use crate::PixelEditorServices;
use sharex_ui::text_undo::SetText as _;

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
    /// X11: the frame positions that place GPUI's restore rectangle (#803).
    frames: sharex_ui::window_place::NormalFrames,
    /// The title last given to the system's window (`UpdateTitle`).
    native_title: String,
    pub(crate) focus: FocusHandle,
    pub(crate) start: start_screen::StartState,
    /// Whether the start screen showed in the last frame: `ApplyVisibility` reads the recent files again each time it
    /// comes back.
    start_shown: bool,
    pub(crate) canvas: CanvasState,
    /// Every sprite with unsaved changes has been asked about, so closing goes ahead (`_closingConfirmed`).
    pub(crate) closing_confirmed: bool,
    /// Alt was down at the last change of modifiers, so only its press and release switch tools.
    alt_held: bool,
    /// The status bar's zoom box (`_zoomBox`): Enter zooms to the percentage typed.
    pub(crate) zoom_box: Entity<InputState>,
    pub(crate) color_panel: crate::color_panel::ColorPanel,
    pub(crate) palette_panel: crate::palette_panel::PaletteState,
    pub(crate) thumbs: crate::thumbs::Thumbs,
    pub(crate) layers_panel: crate::layers_panel::LayersState,
    pub(crate) preview_panel: crate::preview_panel::PreviewState,
    /// The dialogs the tools asked for, waiting for the next frame.
    pub(crate) requests: Vec<sharex_pixel_editor::editor::EditorRequest>,
    /// The timeline and the playback timer.
    pub(crate) timeline: crate::timeline::TimelineState,
    /// The dock (`PanelDock`), shared with the Photo editor.
    pub(crate) dock: DockState,
    /// The dock's width in the last frame while it showed (`_dockColumn.ActualWidth`), for `SaveSettings`.
    dock_drawn_width: Option<f32>,
    /// The timeline's height in the last frame while it showed (`_timelineRow.ActualHeight`).
    timeline_drawn_height: Option<f32>,
    /// The sprite shown in the last frame: a change applies the visibility again (`ActivateView`).
    shown_view: Option<u64>,
    /// A guide being dragged out of a ruler (`Ruler._dragging`) or by the Move tool (`CanvasView._guideDrag`).
    pub(crate) ruler_drag: Option<crate::rulers::GuideDrag>,
    /// A trackpad pinch's magnification not yet turned into zoom steps (`canvas_pinch`).
    pub(crate) pinch: sharex_ui::wheel::PinchSteps,
    /// The painting tool Alt switched away from, to go back to when it is let go (`_springReturn`).
    pub(crate) spring_return: Option<sharex_pixel_editor::tools::ToolId>,
    /// The options bar's number boxes and open lists.
    pub(crate) options_bar: crate::options_bar::OptionsBarState,
    pub(crate) toolbar: crate::toolbar::ToolbarState,
    pub(crate) menu_bar: crate::menus::MenuBarState,
    /// What the editor last put on the clipboard (`EditorCommands._clipboard`).
    pub(crate) clipboard: Option<crate::clipboard::Copied>,
    /// The number of the last clipboard paste or New from Clipboard; an older one still reading is dropped.
    pub(crate) clipboard_request: u64,
    /// The command palette while it is open.
    pub(crate) palette: Option<crate::command_palette::Palette>,
    /// Work running behind the busy layer (`RunBusyAsync`).
    pub(crate) busy: crate::busy::BusyState,
    /// The copies of unsaved sprites (`_recovery`), and which start of the auto-save timer is the live one.
    pub(crate) recovery: crate::recovery::Recovery,
    pub(crate) auto_save_generation: u64,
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
/// - otherwise (macOS reports a zoomed window as windowed) the last normal placement seen stays.
///
/// X11 doesn't come here: [`PixelEditorWindow::track_placement`] takes the frame's position while the window is normal
/// and, once it is maximized, GPUI's restore rectangle (`sharex_ui::window_place::x11_normal`, #803).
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

/// Opens a Pixel editor window where its settings say (`ApplySavedWindowState`), or centred on the host's screen. The
/// window opens asynchronously (`sharex_ui::when_open`).
pub(crate) fn open(services: PixelEditorServices, cx: &mut App) -> gpui::Task<anyhow::Result<WindowHandle<PixelEditorWindow>>> {
    let file = SettingsFile::load(services.settings_file_path.as_deref());
    // GPUI's displays, or the monitors on X11, where GPUI has one display for all of them.
    let screens = sharex_ui::window_place::placement_screens(cx);
    let bounds: Vec<(f32, f32, f32, f32)> = screens.iter().map(|s| s.bounds).collect();
    let target = services.screen.and_then(|t| screens.iter().position(|s| s.target.is(t)));
    let place = placement::placement(file.editor.remember_window_state, &file.window_state, (pm::WINDOW_WIDTH, pm::WINDOW_HEIGHT), &bounds, target);
    let screen = place.screen.map(|i| screens[i].target);
    let display_id = screen.and_then(|s| s.display);
    // On Linux the window draws its frame around the client area the settings keep (`own_frame`).
    let window_size = sharex_ui::own_frame::outer_size(size(px(place.width), px(place.height)));
    let bounds = match (place.origin, screen) {
        // `WindowStartupLocation.Manual` at the remembered position: put there before the map on X11.
        (Some((x, y)), _) => sharex_ui::window_place::opens_at_saved_position((x as i32, y as i32), window_size, cx),
        (None, Some(screen)) => sharex_ui::window_place::centered_with_own_title_bar_on_screen(screen, window_size, cx),
        (None, None) => sharex_ui::window_place::centered_with_own_title_bar(None, window_size, cx),
    };
    let title = SharedString::from(tr(s::Window_Title));
    let mut options = WindowOptions {
        window_bounds: Some(if place.maximized { sharex_ui::window_place::maximized(bounds) } else { WindowBounds::Windowed(bounds) }),
        titlebar: Some(TitlebarOptions { title: Some(title.clone()), appears_transparent: true, traffic_light_position: None }),
        window_min_size: Some(size(px(pm::WINDOW_MIN_WIDTH), px(pm::WINDOW_MIN_HEIGHT))),
        app_id: Some("ShareX".into()),
        display_id,
        ..Default::default()
    };
    sharex_ui::own_frame::apply(&mut options);
    cx.open_window(options, move |window, cx| {
        window.set_window_title(&title);
        // Its text boxes' Cut, Copy and Paste flyout is `PhotoEditorTheme`'s, as the Photo editor's.
        sharex_ui::text_menu::set_flyout_look(window, cx, false, sharex_photo_editor_ui::chrome::text_box_flyout_look);
        // Cmd+W is its own Close (Ctrl+W, D161), which closes the document rather than the window (#1531).
        sharex_ui::close_shortcut::leave_to_window(window, cx);
        let SettingsFile { editor: settings, window_state } = file;
        let editor_settings_panels = settings.panels.clone();
        let recovery = crate::recovery::Recovery::new(services.settings_file_path.as_deref());
        let zoom_box = cx.new(|cx| InputState::new(window, cx));
        let view = cx.new(|cx| PixelEditorWindow {
            services,
            window_state,
            editor: Editor::new(settings),
            tools: ToolManager::new(),
            panels_hidden: false,
            placement: Tracked::default(),
            frames: Default::default(),
            native_title: title.to_string(),
            focus: cx.focus_handle(),
            start: Default::default(),
            start_shown: false,
            canvas: Default::default(),
            closing_confirmed: false,
            alt_held: false,
            zoom_box: zoom_box.clone(),
            color_panel: crate::color_panel::ColorPanel::new(window, cx),
            palette_panel: Default::default(),
            thumbs: Default::default(),
            layers_panel: Default::default(),
            preview_panel: Default::default(),
            requests: Vec::new(),
            timeline: Default::default(),
            dock: DockState::new(crate::panels::from_settings(&editor_settings_panels)),
            dock_drawn_width: None,
            timeline_drawn_height: None,
            shown_view: None,
            ruler_drag: None,
            pinch: Default::default(),
            spring_return: None,
            options_bar: Default::default(),
            toolbar: Default::default(),
            menu_bar: crate::menus::MenuBarState::new(cx),
            clipboard: None,
            clipboard_request: 0,
            palette: None,
            busy: Default::default(),
            recovery,
            auto_save_generation: 0,
        });
        view.update(cx, |v, cx| {
            // On X11 a window opening maximized isn't sampled yet: the window manager may have maximized it before GPUI
            // has read its state, and the maximized frame would be taken for its normal placement.
            let x11 = sharex_ui::window_place::remembered_position(window).is_some();
            if !(place.maximized && x11) {
                v.track_placement(window);
            }
            // `Opened`: the auto-save timer starts, then the question about sprites left by an editor that crashed.
            v.restart_auto_save(cx);
            let this = cx.entity();
            window.on_next_frame(move |window, cx| this.update(cx, |v, cx| v.restore_recovered(window, cx)));
            // On X11 sampled on the next frame, as C# posts the save: a maximize's geometry may come before its state (#1243).
            cx.observe_window_bounds(window, move |v, window, cx| {
                if x11 {
                    cx.on_next_frame(window, |v, window, _| v.track_placement(window));
                } else {
                    v.track_placement(window);
                }
            })
            .detach();
            cx.subscribe_in(&zoom_box, window, |v, _, e: &InputEvent, window, cx| v.zoom_box_event(e, window, cx)).detach();
            // `_antsTimer`: the selection's marching ants move every 160 ms while the window is open.
            cx.spawn(async move |v, cx| {
                loop {
                    cx.background_executor().timer(std::time::Duration::from_millis(160)).await;
                    if v.update(cx, |v, cx| v.tick_ants(cx)).is_err() {
                        break;
                    }
                }
            })
            .detach();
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

    /// `EditorCommands.OpenFile`: shows the sprite when that file is open already (compared without case), else loads
    /// it, gives an image its own colours as the palette when it has 256 or fewer, and remembers it as a recent file.
    pub(crate) fn open_file(&mut self, path: &Path, window: &mut Window, cx: &mut Context<Self>) {
        let text = path.to_string_lossy().into_owned();
        let open = self.editor.views().iter().position(|v| v.sprite.file_path.as_deref().is_some_and(|p| equals_ignore_case(&p.to_string_lossy(), &text)));
        if let Some(index) = open {
            self.activate_view(index, cx);
            return;
        }
        match import::load(path, tr(s::Layer_DefaultName)) {
            Ok(mut sprite) => {
                if sprite.palette.is_empty() {
                    // `PixelLayers.SelectMany(l => l.Cels).Select(c => c.Buffer).Distinct()`.
                    let mut buffers: Vec<&Arc<sharex_pixel_editor::PixelBuffer>> = Vec::new();
                    for layer in sprite.pixel_layer_ids() {
                        for frame in 0..sprite.frame_count() {
                            if let Some(b) = sprite.get_buffer(layer, frame)
                                && !buffers.iter().any(|seen| Arc::ptr_eq(seen, b))
                            {
                                buffers.push(b);
                            }
                        }
                    }
                    let colors = palettes::from_images(buffers.into_iter().map(|b| b.as_ref()), 257);
                    if (1..=256).contains(&colors.len()) {
                        sprite.palette = colors;
                    }
                }
                self.open_sprite(sprite, None);
                self.editor.set_status(None);
                self.editor.settings.add_recent_file(&text);
                cx.notify();
            }
            Err(e) => {
                let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                self.show_message(tr(s::Message_CouldNotOpen).replace("{0}", &name).replace("{1}", &format!("{e:#}")), window, cx);
            }
        }
    }

    /// `ShowMessage`: the editor's message dialog over the window, titled with its name (`DialogBuilder.ShowMessageAsync`).
    pub(crate) fn show_message(&mut self, text: String, window: &mut Window, cx: &mut Context<Self>) {
        sharex_photo_editor_ui::dialogs::message(window.window_handle(), tr(s::Window_Name).to_string(), text, |_| {}, cx);
    }

    /// `SetStatus`: a message in the status bar; `None` goes back to the tool's hint. The tools set it too.
    pub(crate) fn set_status(&mut self, text: Option<String>) {
        self.editor.set_status(text);
    }

    /// The ants timer's tick: moves the active sprite's selection outline along.
    fn tick_ants(&mut self, cx: &mut Context<Self>) {
        if let Some(view) = self.editor.view_mut()
            && view.sprite.selection.is_some()
        {
            view.ants_phase = (view.ants_phase + 1) % 8;
            cx.notify();
        }
    }

    /// `ActivateView`.
    /// Opens a sprite in a new view, made active (`ToolManager::open_sprite`), after an opacity drag still waiting
    /// for its release ends on the sprite it changed.
    pub(crate) fn open_sprite(&mut self, sprite: sharex_pixel_editor::sprite::Sprite, history_name: Option<&str>) {
        self.commit_opacity();
        self.tools.open_sprite(&mut self.editor, sprite, history_name);
    }

    pub(crate) fn activate_view(&mut self, index: usize, cx: &mut Context<Self>) {
        if self.editor.active_index() == Some(index) {
            return;
        }
        // An opacity drag still waiting for its release ends on the sprite it changed.
        self.commit_opacity();
        self.tools.activate_view(&mut self.editor, Some(index));
        self.editor.set_status(None);
        cx.notify();
    }

    /// Closes a view without asking; [`Self::close_view_asking`] asks first when it has unsaved changes.
    pub(crate) fn close_view(&mut self, index: usize, cx: &mut Context<Self>) {
        if index < self.editor.views().len() {
            // An opacity drag still waiting for its release ends on the sprite it changed, before any sprite goes.
            self.commit_opacity();
            if let Some(id) = self.editor.views().get(index).map(|v| v.id()) {
                self.recovery.remove(id);
            }
            self.tools.close_view(&mut self.editor, index);
            cx.notify();
        }
    }

    /// A tab's close button or middle click (`CloseViewAsync`); nothing while the canvas holds the pointer.
    fn close_tab(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if self.pointer_captured() {
            return;
        }
        if let Some(id) = self.editor.views().get(index).map(|v| v.id()) {
            self.close_view_asking(id, window, cx, Box::new(|_, _, _, _| {}));
        }
    }

    /// The zoom box (`_zoomBox.KeyDown`): Enter zooms to the percentage typed around the canvas's centre and gives the
    /// focus back to the canvas.
    fn zoom_box_event(&mut self, e: &InputEvent, window: &mut Window, cx: &mut Context<Self>) {
        if !matches!(e, InputEvent::PressEnter { .. }) {
            return;
        }
        let typed = self.zoom_box.read(cx).value().to_string();
        if let Some(view) = self.editor.view_mut()
            && let Some(percent) = documents::parse_percent(&typed)
            && percent > 0.0
        {
            let center = view.viewport_center();
            view.zoom_to(percent / 100.0, center);
        }
        window.focus(&self.focus, cx);
        cx.notify();
    }

    /// A start screen template: a new sprite of that size (`OpenSprite(sprite, History_New)`).
    pub(crate) fn open_template(&mut self, template: (i32, i32), _window: &mut Window, cx: &mut Context<Self>) {
        self.tools.open_sprite(&mut self.editor, crate::start::template_sprite(template), Some(tr(s::History_New)));
        self.editor.set_status(None);
        cx.notify();
    }

    /// `RefreshStartScreen`: reads the recent files again.
    pub(crate) fn refresh_start_screen(&mut self) {
        self.start.refresh(&self.editor.settings);
    }

    pub(crate) fn track_placement(&mut self, window: &Window) {
        // X11: the frame's position and the client size while normal, then GPUI's restore rectangle placed with the
        // frame positions seen (#803).
        if let Some(normal) = sharex_ui::window_place::x11_normal(window, &mut self.frames) {
            use sharex_ui::window_place::X11Normal;
            if let X11Normal::Now((x, y), size) | X11Normal::Restore((x, y), size) = normal {
                // The client area's size, without the frame the window draws on Linux (`own_frame`).
                let size = sharex_ui::own_frame::client_size(size);
                self.placement.normal = Some((x as f32, y as f32, f32::from(size.width), f32::from(size.height)));
            }
            // Full screen leaves the maximized flag as it was.
            self.placement.full_screen = window.is_fullscreen();
            if !self.placement.full_screen {
                self.placement.maximized = sharex_ui::window_place::is_maximized(window);
            }
            return;
        }
        // `Position` is the frame's top left corner; GPUI's origin is the client area's on X11 (#1243).
        let frame = sharex_ui::window_place::remembered_position(window).map(|(x, y)| (x as f32, y as f32));
        let rect = |b: Bounds<gpui::Pixels>| {
            let (x, y) = frame.unwrap_or((f32::from(b.origin.x), f32::from(b.origin.y)));
            // The client area's size, without the frame the window draws on Linux (`own_frame`).
            let size = sharex_ui::own_frame::client_size(b.size);
            (x, y, f32::from(size.width), f32::from(size.height))
        };
        let bounds = match window.window_bounds() {
            WindowBounds::Windowed(b) => ReportedBounds::Windowed(rect(b)),
            WindowBounds::Maximized(b) => ReportedBounds::Maximized(rect(b)),
            WindowBounds::Fullscreen(_) => ReportedBounds::Fullscreen,
        };
        let reported = Reported::of(bounds, window.is_fullscreen());
        self.placement.update(rect(window.bounds()), reported, window.scale_factor(), sharex_ui::window_place::is_maximized(window));
    }

    /// `SaveSettings`: the window's placement, then the file.
    pub(crate) fn save_settings(&mut self) {
        // `Panels.SaveLayout`, and `RightDockWidth = _dockColumn.ActualWidth` while the dock shows.
        self.editor.settings.panels = crate::panels::to_settings(&self.dock.saved_layout());
        if let Some(width) = self.dock_drawn_width.filter(|w| *w > 0.0) {
            self.editor.settings.right_dock_width = width as f64;
        }
        // `TimelineHeight = _timelineRow.ActualHeight` while the timeline shows.
        if let Some(height) = self.timeline_drawn_height.filter(|h| *h > 0.0) {
            self.editor.settings.timeline_height = height as f64;
        }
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

    /// `OnClosing`: asks about each sprite with unsaved changes first (the window stays open while it asks), then
    /// saves the settings.
    fn closing(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        // A question is open already (the owner of a modal dialog doesn't close), or work runs (`IsBusy`).
        if sharex_photo_editor_ui::dialogs::blocks(window.window_handle(), cx) || self.is_busy() {
            return false;
        }
        self.editor.commit_floating();
        // An opacity drag still waiting for its release ends first, so the sprite it changed counts as changed.
        self.commit_opacity();
        if !self.closing_confirmed && self.editor.views().iter().any(|v| v.sprite.is_dirty()) {
            self.close_window_asking(window, cx);
            return false;
        }
        self.track_placement(window);
        self.save_settings();
        // `Closed`: the timer stops and the session goes, as nothing needs recovering.
        self.auto_save_generation += 1;
        self.recovery.dispose();
        if let Some(handle) = window.window_handle().downcast::<PixelEditorWindow>() {
            cx.defer(move |cx| crate::window_closed(handle, cx));
        }
        true
    }

    /// The caption's close button: closes as the system's close does.
    pub(crate) fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.closing(window, cx) {
            window.remove_window();
        }
    }

    /// Asked of the host every frame, so the icon follows the host's setting (`UseWhiteShareXIcon`); the host keeps
    /// one image per size.
    fn title_icon(&self, window: &Window) -> Option<Arc<RenderImage>> {
        let px_size = (m::TITLE_ICON_SIZE * window.scale_factor()).round() as u32;
        self.services.title_icon.as_ref().and_then(|f| f(px_size))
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
        // Each part that moves the window (`WindowDecorationsElementRole.TitleBar`); on Linux the window moves it itself.
        let drag = || sharex_ui::own_frame::drag_area(div().h_full());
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
            .child(self.menu_bar(window, cx))
            .child(drag().flex_1());
        let title = div()
            .flex_shrink(1.0)
            .min_w_0()
            .h_full()
            .px(px(m::TITLE_TEXT_MARGIN))
            .flex()
            .items_center()
            .child(div().min_w_0().overflow_hidden().text_ellipsis().whitespace_nowrap().text_color(hsla(c::TEXT_DIM)).child(self.title_text()));
        let title = sharex_ui::own_frame::drag_area(title);
        // `CommandRegistry.GetGesture("help.commandPalette")`: a saved shortcut, none when it was taken away, else the
        // default.
        let gesture = crate::commands::gesture_of("help.commandPalette", &self.editor.settings);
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
            .tip_styled(search_tip, chrome::tooltip_style())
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


impl PixelEditorWindow {
    /// The status bar: the zoom box, the sprite's size and frame and the pointer's readout on the left, the status
    /// text (a message, or the tool's hint) filling the rest; all empty while no sprite is open (`RefreshStatus`).
    fn status_bar(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let content = self.editor.view().map(|view| (documents::zoom_text(view.zoom()), documents::sprite_info(view)));
        let bar = div().mx(px(m::STATUS_MARGIN_X)).h_full().flex().items_center().text_size(px(m::SMALL_FONT_SIZE)).text_color(hsla(c::TEXT_DIM));
        let bar = match content {
            None => bar,
            Some((zoom, info)) => {
                // `if (!_zoomBox.IsFocused) _zoomBox.Text = ...`: what is being typed stays.
                let typing = self.zoom_box.read(cx).focus_handle(cx).is_focused(window);
                if !typing && self.zoom_box.read(cx).value() != zoom.as_str() {
                    self.zoom_box.set_text(zoom, window, cx);
                }
                let status = self.editor.status().map(str::to_owned).unwrap_or_else(|| tr(self.tools.active_id().hint()).to_owned());
                bar.child(
                    div()
                        .flex_none()
                        .flex()
                        .items_center()
                        .gap(px(pm::STATUS_SPACING))
                        .child(
                            div()
                                .w(px(pm::ZOOM_BOX_WIDTH))
                                .h(px(pm::ZOOM_BOX_HEIGHT))
                                .flex()
                                .items_center()
                                .px(px(pm::ZOOM_BOX_PADDING_X))
                                .text_color(hsla(c::TEXT))
                                .child(sharex_ui::text_menu::input(sharex_ui::a11y::text_input(Input::new(&self.zoom_box).appearance(false).px_0().text_size(px(m::SMALL_FONT_SIZE)), tr(s::Tool_Zoom)), &self.zoom_box)),
                        )
                        .child(div().mx(px(pm::STATUS_INFO_MARGIN_X)).whitespace_nowrap().child(info))
                        .child(div().mx(px(pm::STATUS_INFO_MARGIN_X)).min_w(px(pm::CURSOR_INFO_MIN_WIDTH)).whitespace_nowrap().child(self.canvas.cursor_info.clone())),
                )
                .child(div().flex_1().min_w_0().overflow_hidden().text_ellipsis().whitespace_nowrap().child(status))
            }
        };
        div().flex_none().mt(px(m::STATUS_MARGIN_TOP)).h(px(sharex_ui::layout_round::round_up(m::STATUS_HEIGHT, window.scale_factor()))).bg(hsla(c::CHROME)).child(bar)
    }

    /// The document tabs (`RefreshTabs`): each sprite's name and zoom, the active one lighter with an accent line on
    /// top. Pressing a tab shows its sprite, the middle button or its close button closes it.
    fn tabs(&self, accent: sharex_theme::Rgba8, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let tabs_scroll = sharex_ui::focus::keyed_scroll("px-tabs", window, cx);
        let active = self.editor.active_index();
        let tabs: Vec<_> = self
            .editor
            .views()
            .iter()
            .enumerate()
            .map(|(i, view)| {
                let is_active = active == Some(i);
                let tip = view.sprite.file_path.as_ref().map_or_else(|| view.sprite.title.clone(), |p| p.to_string_lossy().into_owned());
                let close = sharex_ui::a11y::button(div().id(("px-tab-close", i)), tr(s::Command_Close))
                    .flex_none()
                    .size(px(pm::TAB_CLOSE_SIZE))
                    .rounded(px(3.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .opacity(if is_active { 1.0 } else { pm::TAB_CLOSE_INACTIVE_OPACITY })
                    .hover(|s| s.bg(hsla(c::HOVER)))
                    .active(|s| s.bg(hsla(c::PRESSED)))
                    .tip_styled(tr(s::Command_Close).to_owned(), chrome::tooltip_style())
                    // The button takes its own press, so the tab under it isn't shown first.
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(move |v, _, window, cx| v.close_tab(i, window, cx)))
                    .child(icon(icons::CLOSE, pm::TAB_CLOSE_ICON_SIZE, c::TEXT));
                div()
                    .id(("px-tab", i))
                    .flex_none()
                    .h(px(m::TAB_STRIP_HEIGHT))
                    .pl(px(pm::TAB_PADDING_LEFT))
                    .pr(px(pm::TAB_PADDING_RIGHT))
                    .mr(px(pm::TAB_GAP))
                    .bg(hsla(if is_active { c::CHROME } else { pc::TAB_INACTIVE }))
                    .when(is_active, |d| d.border_t(px(pm::TAB_ACCENT)).border_color(hsla(accent)))
                    .flex()
                    .items_center()
                    .gap(px(pm::TAB_SPACING))
                    .cursor_pointer()
                    .tip_styled(tip, chrome::tooltip_style())
                    .on_mouse_down(MouseButton::Middle, cx.listener(move |v, _, window, cx| v.close_tab(i, window, cx)))
                    .on_mouse_down(MouseButton::Left, cx.listener(move |v, _, _, cx| v.press_tab(i, cx)))
                    .on_mouse_down(MouseButton::Right, cx.listener(move |v, _, _, cx| v.press_tab(i, cx)))
                    .child(div().whitespace_nowrap().text_color(hsla(if is_active { c::WHITE } else { pc::DIM_BRUSH })).child(documents::tab_text(view)))
                    .child(close)
            })
            .collect();
        // `HorizontalScrollBarVisibility="Hidden"`: no bar, Shift+wheel 50px a notch.
        div()
            .id("px-tabs")
            .flex_none()
            .h(px(m::TAB_STRIP_HEIGHT))
            .bg(hsla(c::TAB_STRIP))
            .flex()
            .overflow_x_scroll()
            .track_scroll(&tabs_scroll)
            .children(tabs)
            .child(sharex_ui::scroll_bar::horizontal(&tabs_scroll).wheel_only())
    }

    /// A press on a tab shows its sprite, unless the canvas holds the pointer.
    fn press_tab(&mut self, index: usize, cx: &mut Context<Self>) {
        if !self.pointer_captured() {
            self.activate_view(index, cx);
        }
    }

    /// `OnKeyDownTunnel` while the main menu is open: the window's handler has the key before the menu, as the C#
    /// window's tunnel handler has the main menu's keys (measured in the C# app: Ctrl+S saves with the File menu open,
    /// opened with a click or with Alt+F). What it leaves goes on to the menu. The menu's navigation keys are the
    /// menu's alone ([`key_turn`], #872), where C#'s handler takes them too (Down changes the layer with the File menu
    /// open). A context menu keeps its keys, as C#'s does (#1216).
    fn key_down_capture(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        // `AccessKeyHandler.OnPreviewKeyDown` hears every key the window's handler doesn't take; keys from the open
        // menu's items aren't the window's.
        self.sync_menu_focus(cx);
        self.menu_bar.keyboard.keys.key_down();
        // While work runs the window swallows every key (`IsBusy`: `e.Handled = true`).
        if self.is_busy() {
            self.menu_bar.keyboard.keys.window_took_key();
            cx.stop_propagation();
            return;
        }
        if sharex_photo_editor_ui::dialogs::blocks(window.window_handle(), cx) {
            return;
        }
        // A dock splitter with the keyboard hears only what the window leaves (`OnKeyDownTunnel` comes first: Up and
        // Down are the layer commands, the arrows the Move tool's nudges). So do the menu bar while a header has it
        // (the header is in the window, under its tunnel handler) and the open main menu (its keys come through the
        // window in C#), but for the menu's navigation keys. A context menu or flyout with the keyboard has every key
        // first, and keeps them but the Alt ones, as C#'s context menus do.
        let window_first = self.splitter_has_keyboard(window) || self.menu_bar_has_keyboard();
        let taken = match key_turn(self.which_menu_in_use(window), window_first, &e.keystroke) {
            KeyTurn::Later => return,
            KeyTurn::Window => self.route_key(e, window, cx),
            // An open menu with the keyboard answers it itself (the main menu passes the header's keys on to the menu
            // bar); with none, the header that has the keyboard does.
            KeyTurn::Menu => !sharex_ui::flyout::has_focus(window) && self.title_bar_shown(window) && self.menu_bar_key(&e.keystroke, window, cx),
        };
        if taken {
            cx.stop_propagation();
            // A frame, in which `menu_keys::sync` closes an open menu if the key opened a dialog.
            cx.notify();
        }
    }

    /// Whether the title bar with the main menu shows.
    fn title_bar_shown(&self, window: &Window) -> bool {
        layout::visibility(&self.editor.settings, self.panels_hidden, window.is_fullscreen(), self.editor.sprite().is_some()).title_bar
    }

    /// `OnKeyDownTunnel` with no menu open: Space held makes the left button pan, then the tools' keys (`tool_key`).
    /// Typing in a text box keeps its keys.
    fn key_down(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        // A dialog over the window takes the keys (`ShowDialog` disables its owner).
        if sharex_photo_editor_ui::dialogs::blocks(window.window_handle(), cx) {
            return;
        }
        // An open menu, a dock splitter or the menu bar had its turn in the capture phase; what's left is theirs.
        if self.menu_in_use(window) || self.splitter_has_keyboard(window) || self.menu_bar_has_keyboard() {
            return;
        }
        if self.route_key(e, window, cx) {
            cx.stop_propagation();
        }
    }

    /// The window's key handling; returns whether it took the key. An access key opens its menu (`_File`: Alt+F) when
    /// nothing else took the key (`AccessKeyHandler` gets what the window's handler leaves, also from a text box), not
    /// while the title bar with the menu isn't shown.
    fn route_key(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let title_bar = self.title_bar_shown(window);
        // An open list or menu of the options bar closes on Escape.
        if e.keystroke.key == "escape" && (self.options_bar.open_combo.is_some() || self.options_bar.preset_menu.is_some()) {
            self.options_bar.open_combo = None;
            self.options_bar.preset_menu = None;
            cx.notify();
            return true;
        }
        // While the command palette is open the window's keys stay off, menu access keys too: its box has them (its own
        // keys come first, captured), or its text menu does.
        if self.palette.is_some() {
            return false;
        }
        // Text boxes keep their keys (`IsTextInput`); a number box spins on Up and Down.
        if self.typing_in_text_box(window, cx) {
            let up = e.keystroke.key == "up";
            if matches!(e.keystroke.key.as_str(), "up" | "down") && (self.spin_number_box(up, None, window, cx) || self.spin_duration(up, window, cx)) {
                self.menu_bar.keyboard.keys.window_took_key();
                return true;
            }
            return title_bar && e.keystroke.modifiers.alt && self.menu_access_key(&e.keystroke, window, cx);
        }
        if e.keystroke.key == "space" {
            self.set_space_held(true, cx);
            self.menu_bar.keyboard.keys.window_took_key();
            return true;
        }
        if self.tool_key(&e.keystroke, window, cx) {
            self.menu_bar.keyboard.keys.window_took_key();
            return true;
        }
        // What the window leaves: the header that has the keyboard, then the access keys (`AccessKeyHandler`).
        title_bar && self.menu_bar_key(&e.keystroke, window, cx)
    }

    /// `OnKeyDownTunnel` and `OnKeyUpTunnel` for Alt, which GPUI reports as a change of modifiers: only Alt going
    /// down (outside a text box) or up switches tools, not Shift or Ctrl changing while it is held.
    /// What the window leaves goes to the main menu's access keys: `OnKeyDownTunnel` takes every Alt press outside a
    /// text box and `OnKeyUpTunnel` every Alt release, so a bare Alt never gives the menu the keyboard here (measured on
    /// the C# editor, #871); in a text box Alt still shows the access keys.
    fn modifiers_changed(&mut self, e: &gpui::ModifiersChangedEvent, window: &mut Window, cx: &mut Context<Self>) {
        let change = self.menu_bar.keyboard.modifiers(e.modifiers);
        self.sync_menu_focus(cx);
        if change.others_down {
            self.menu_bar.keyboard.keys.key_down();
        }
        if change.others_up {
            self.menu_bar.keyboard.keys.modifier_up();
        }
        let alt = e.modifiers.alt;
        if alt == self.alt_held {
            return;
        }
        self.alt_held = alt;
        let typing = alt && self.typing_in_text_box(window, cx);
        let requests = if alt { self.menu_bar.keyboard.keys.alt_down(!typing) } else { self.menu_bar.keyboard.keys.alt_up(true, change.others_held) };
        sharex_photo_editor_ui::menu_keys::apply(self, requests, window, cx);
        if typing {
            return;
        }
        self.alt_changed(alt, cx);
    }

    /// `TogglePanels` (Tab): hides or shows everything round the canvas.
    pub(crate) fn toggle_panels(&mut self, cx: &mut Context<Self>) {
        self.panels_hidden = !self.panels_hidden;
        self.apply_visibility();
        cx.notify();
    }

    /// Whether a splitter (the dock's or the timeline's) has the keyboard: the window's keys go first.
    fn splitter_has_keyboard(&self, window: &Window) -> bool {
        self.dock.splitter_focused(window) || self.timeline.splitter_focus.as_ref().is_some_and(|f| f.is_focused(window))
    }

    /// `ApplyVisibility`'s dock column: back to the clamped setting, which only a save changes (a drag of its
    /// splitter lasts until then).
    pub(crate) fn apply_visibility(&mut self) {
        self.dock.live_width = None;
        self.timeline.live_height = None;
    }

    /// `OnKeyUpTunnel`'s Space.
    fn key_up(&mut self, e: &KeyUpEvent, _window: &mut Window, cx: &mut Context<Self>) {
        if e.keystroke.key == "space" && self.canvas.space_held {
            self.set_space_held(false, cx);
            cx.stop_propagation();
        }
    }

    /// `OnDrop`: opens the files dropped on the window that the editor reads.
    fn drop_files(&mut self, paths: &ExternalPaths, window: &mut Window, cx: &mut Context<Self>) {
        for path in paths.paths() {
            if import::is_supported(path) {
                self.open_file(path, window, cx);
            }
        }
    }
}

/// The toolbar's width (`ToolbarControl.ApplyColumns`): two 34px columns plus 8, or one column wide enough for the
/// colour widget.
pub(crate) fn toolbar_width(two_columns: bool) -> f32 {
    const COLOR_WIDGET_WIDTH: f32 = 46.0;
    if two_columns { m::TOOLBAR_BUTTON_WIDTH * 2.0 + 8.0 } else { (m::TOOLBAR_BUTTON_WIDTH + 6.0).max(COLOR_WIDGET_WIDTH + 2.0) }
}

impl Render for PixelEditorWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        sharex_ui::border::set_scale(window);
        // `LostFocus` of the opacity slider: a dialog opened over the window (drawn with its blocker before the dialog
        // exists) takes the pointer, so an opacity change waiting for its release is recorded at the frame it opens, a
        // step of its own before anything the dialog does. Only then: a message box doesn't stop the window's input
        // on Linux and macOS, where a drag goes on under it and records on its release.
        let handle = window.window_handle();
        let blocked = sharex_photo_editor_ui::dialogs::blocks(handle, cx) || sharex_ui::message_box::blocks(handle, cx);
        if blocked && !self.layers_panel.owner_blocked {
            self.record_opacity();
        }
        self.layers_panel.owner_blocked = blocked;
        self.update_native_title(window);
        self.open_requested_dialogs(window, cx);
        let full_screen = window.is_fullscreen();
        let vis = layout::visibility(&self.editor.settings, self.panels_hidden, full_screen, self.editor.sprite().is_some());
        // A menu can't stay open without its header: it closes when full screen hides the title bar.
        if !vis.title_bar {
            self.drop_menu(window, cx);
        }
        sharex_photo_editor_ui::menu_keys::sync(self, window, cx);
        let theme = Theme::get(cx);
        let (font, line_height) = (theme.font_family, theme.line_height);
        let scale = window.scale_factor();
        let editor_palette = sharex_theme::photo_editor::palette(&theme.palette);
        let accent = editor_palette.accent_border;
        // Windows sends no pointer exit when the pointer leaves the window from over the canvas.
        if sharex_ui::pointer_left_window(window) {
            self.canvas_pointer_left(cx);
        }
        // `ApplyVisibility`: the start screen reads the recent files again as it shows.
        if vis.start_screen && !self.start_shown {
            self.refresh_start_screen();
        }
        self.start_shown = vis.start_screen;
        let (frame, stale) = self.canvas_frame(scale, accent);
        let canvas = canvas::element(cx.entity(), frame, self.canvas.geometry.clone(), stale, self.canvas_cursor(), self.captured_cursor());
        // The rulers round the canvas (`rulers`: the corner, the top ruler, the left ruler and the canvas).
        let with_rulers = if vis.rulers {
            let (top, left) = self.ruler_frames();
            let tip = tr(s::Ruler_Tip).to_owned();
            let entity = cx.entity();
            div()
                .size_full()
                .flex()
                .flex_col()
                .child(
                    div()
                        .flex_none()
                        .flex()
                        .child(div().flex_none().size(px(pm::RULER_SIZE)).bg(hsla(c::GUTTER)))
                        .child(div().id("px-ruler-top").flex_1().min_w_0().tip_styled(tip.clone(), chrome::tooltip_style()).child(rulers::element(entity.clone(), false, top))),
                )
                .child(
                    div()
                        .flex_1()
                        .min_h_0()
                        .flex()
                        .child(div().id("px-ruler-left").flex_none().h_full().tip_styled(tip, chrome::tooltip_style()).child(rulers::element(entity, true, left)))
                        .child(div().flex_1().min_w_0().h_full().child(canvas)),
                )
                .into_any_element()
        } else {
            canvas.into_any_element()
        };
        // The canvas under the start screen (`canvasStack`), so it has its size when a sprite opens.
        let canvas_height = self.timeline.canvas_height.clone();
        let canvas_area = div()
            .flex_1()
            .min_h_0()
            .relative()
            .child(gpui::canvas(move |b, _, _| canvas_height.set(f32::from(b.size.height)), |_, _, _, _| {}).absolute().inset_0())
            .child(div().absolute().inset_0().child(with_rulers))
            .when(vis.start_screen, |d| d.child(div().absolute().inset_0().child(start_screen::render(self, scale, window, cx))));
        // The timeline, built only while shown; hiding it ends its splitter's drag.
        if !vis.timeline {
            self.timeline_hidden();
        }
        let timeline_height = self.timeline.live_height.unwrap_or(vis.timeline_height as f32);
        self.timeline_drawn_height = vis.timeline.then_some(timeline_height);
        let timeline = vis.timeline.then(|| (self.timeline_splitter(timeline_height, cx), self.timeline(window, cx)));
        let center_width = self.dock.center_width();
        let center = div()
            .relative()
            .child(gpui::canvas(move |b, _, _| center_width.set(f32::from(b.size.width)), |_, _, _, _| {}).absolute().inset_0())
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .when(vis.tabs, |d| d.child(self.tabs(accent, window, cx)))
            .child(canvas_area)
            .when_some(timeline, |d, (splitter, timeline)| d.child(splitter).child(div().flex_none().h(px(timeline_height)).child(timeline)));
        let toolbar = vis.toolbar.then(|| self.toolbar(window, cx));
        // `ApplyVisibility` runs as the sprite shown changes (`ActivateView`, the last one closed).
        let shown_view = self.editor.view().map(|v| v.id());
        if shown_view != self.shown_view {
            self.shown_view = shown_view;
            self.apply_visibility();
        }
        // A splitter that isn't drawn can't keep the keyboard, or the keys would go past the window's handlers: the
        // window takes it back. The dock's own splitter and one between each two groups are drawn with the dock.
        let drawn = if vis.dock { self.dock.layout.len().max(1) } else { 0 };
        let timeline_splitter_hidden = !vis.timeline && self.timeline.splitter_focus.as_ref().is_some_and(|f| f.is_focused(window));
        if self.dock.focus_on_retired_splitter(window) | self.dock.focus_on_hidden_splitter(drawn, window) | timeline_splitter_hidden {
            cx.defer_in(window, |v, window, cx| window.focus(&v.focus, cx));
        }
        // Built only while shown, so a hidden dock measures nothing; hiding it ends a splitter's drag where it got to.
        if !vis.dock {
            self.dock.end_drags();
        }
        let dock_width = self.dock.live_width.unwrap_or(vis.dock_width as f32);
        self.dock_drawn_width = vis.dock.then_some(dock_width);
        let dock = vis.dock.then(|| (dock_view::dock_gutter(self, dock_width, cx), dock_view::dock_view(self, window, cx)));
        // The Preview panel plays only while it is on screen (`Tick` stops otherwise).
        if !(vis.dock && dock::is_shown(&self.dock.layout, "preview")) {
            self.preview_panel_hidden();
        }
        let body = div()
            .flex_1()
            .min_h_0()
            .flex()
            .children(toolbar.map(|t| div().flex_none().h_full().mr(px(m::TOOLBAR_MARGIN_RIGHT)).child(t)))
            .child(center)
            .when_some(dock, |d, (gutter, dock)| d.child(gutter).child(div().flex_none().w(px(dock_width)).h_full().child(dock)));
        let status_bar = self.status_bar(window, cx);
        let root = div()
            .id("pixel-editor")
            .track_focus(&self.focus)
            .capture_key_down(cx.listener(Self::key_down_capture))
            .capture_action(cx.listener(|v, _: &sharex_ui::focus::FocusNextControl, window, cx| {
                // Tab with a menu open is the window's (`OnKeyDownTunnel` has it before the menu): it toggles the panels,
                // but not during a stroke, whose other keys the window swallows too.
                if v.menu_open() && !sharex_photo_editor_ui::dialogs::blocks(window.window_handle(), cx) {
                    if !v.canvas.tool_down {
                        v.toggle_panels(cx);
                    }
                    cx.stop_propagation();
                }
            }))
            .on_key_down(cx.listener(Self::key_down))
            .on_key_up(cx.listener(Self::key_up))
            .on_modifiers_changed(cx.listener(Self::modifiers_changed))
            .on_drop(cx.listener(Self::drop_files))
            // `OnPreviewPointerPressed` and `RootPointerPressed`: a press hides the access keys, and one outside the menu
            // bar and its menu ends its use.
            .child({
                let view = cx.entity().downgrade();
                gpui::canvas(
                    |_, _, _| (),
                    move |_, _, window, _| {
                        let view = view.clone();
                        window.on_mouse_event(move |e: &gpui::MouseDownEvent, phase, window, cx| {
                            if phase == gpui::DispatchPhase::Capture {
                                let _ = view.update(cx, |v, cx| v.menu_press(e.position, window, cx));
                            }
                        });
                    },
                )
                .absolute()
                .size_0()
            })
            // A tab's right press opens its menu on the release, wherever in the window that is; a release outside
            // it forgets the press.
            .on_mouse_up(MouseButton::Right, cx.listener(|v, e: &gpui::MouseUpEvent, window, cx| dock_view::right_release(v, e.position, window, cx)))
            .on_mouse_up_out(MouseButton::Right, cx.listener(|v, _: &gpui::MouseUpEvent, _, _| v.dock.forget_right_press()))
            .size_full()
            .flex()
            .flex_col()
            .bg(hsla(c::GUTTER))
            .text_font(font)
            .text_size(px(m::FONT_SIZE))
            .line_height(relative(line_height))
            .font_weight(FontWeight::NORMAL)
            .text_color(hsla(c::TEXT))
            .relative()
            .when(vis.title_bar, |d| d.child(self.title_bar(window, cx)))
            .when(vis.options, |d| d.child(self.options_bar(window, cx)))
            .child(body)
            .child(status_bar)
            .children(self.options_popup_layer(cx))
            .children(self.menu_layer(cx))
            .children(dock_view::dock_menu_layer(self, cx))
            .children(self.palette_layer(window, cx))
            .children(self.busy_layer(editor_palette.accent, line_height, f32::from(sharex_ui::own_frame::content_size(window).height), scale))
            // Where the system can't disable the window under a dialog, a layer takes its clicks.
            .children(sharex_photo_editor_ui::dialogs::owner_blocker(window.window_handle(), cx));
        // The brush previews no longer drawn leave the GPU.
        self.options_bar.previews.end_frame(window);
        self.thumbs.end_frame(window);
        // The frame the window draws on Linux (`own_frame`), its grips idle while a dialog blocks the window.
        let handle = window.window_handle();
        let resizable = !(sharex_photo_editor_ui::dialogs::blocks(handle, cx) || sharex_ui::message_box::blocks(handle, cx));
        sharex_ui::own_frame::frame(window, resizable, root)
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
        let shown: Vec<String> = crate::commands::MENU_HEADERS.iter().map(|&k| sharex_photo_editor_ui::chrome::access_text(sharex_l10n::tr(k)).0).collect();
        assert_eq!(shown, ["File", "Edit", "Sprite", "Layer", "Frame", "Select", "Effects", "View", "Help"]);
    }
}
