//! The ShareX Image Editor (`ShareX.ImageEditor`): the editor view, its window, and the annotation toolbar that
//! Region Capture shares.

pub mod surface;
pub mod toolbar;
pub mod toolbar_items;
pub mod tools;
pub mod view;
mod overlays;
pub mod cursors;
mod drawn_cursors;
pub mod font_picker;
pub mod annotation_canvas;
pub mod annotation_layers;
pub mod background_panel;
mod effect_search;
mod effects_panel;
pub mod file_menu;
pub mod start_screen;
pub mod text_box;
pub mod toolbar_customize;
pub mod toolbar_customize_dialog;
pub mod canvas_size;
mod scroll_bars;
mod transition;
pub mod emoji;
pub mod emoji_picker;
pub mod top_toolbar;

pub use view::{CaptureRequest, EditorConfig, EditorView, HostServices, ImageAction, OptionsCallback};

use gpui::{px, size, App, AppContext, Bounds, Focusable, TitlebarOptions, WindowBounds, WindowOptions};
use sharex_annotate::EditorOptions;
use sharex_ui::window_place::TargetScreen;
use std::path::PathBuf;

/// Opens an Image Editor window, maximized like `EditorWindow` (`WindowState="Maximized"`).
/// The image the editor holds when it opens without one, under the start screen: 800 x 600 in the editor's background
/// color (`Background.Main`), so it does not show, as ShareX shows no image there.
pub fn blank_image() -> image::RgbaImage {
    image::RgbaImage::from_pixel(800, 600, image::Rgba([0x27, 0x27, 0x27, 255]))
}

/// The window options the editor opens with: maximized (`WindowState="Maximized"`) on `screen`
/// (`DesktopServices.PlaceOnMainWindowScreen`: the main window's screen while it is shown, else the pointer's), with its
/// restore bounds centred there as `CenterScreen` centres them. On Windows and macOS the window opens on the screen's
/// display (GPUI on Windows keeps the bounds only when they are on that display, which is the primary without one); on
/// X11 the window is placed on the screen's monitor and maximized there before it is mapped (#1248). Without a
/// screen, the primary display, as before.
fn editor_window_options(screen: Option<TargetScreen>, cx: &App) -> WindowOptions {
    let restored = size(px(1280.0), px(720.0));
    let bounds = match screen {
        Some(target) => sharex_ui::window_place::centered_on_screen(target, restored, cx),
        None => Bounds::centered(None, restored, cx),
    };
    WindowOptions {
        window_bounds: Some(sharex_ui::window_place::maximized(bounds)),
        titlebar: Some(TitlebarOptions { title: None, appears_transparent: false, traffic_light_position: None }),
        window_min_size: Some(size(px(640.0), px(360.0))),
        display_id: screen.and_then(|s| s.display),
        app_id: Some("ShareX".into()),
        ..Default::default()
    }
}

/// Opens the editor on `image` in its own window; the task gives the window once it is open (`sharex_ui::when_open`).
pub fn open_editor_window(
    image: image::RgbaImage,
    path: Option<PathBuf>,
    options: EditorOptions,
    config: EditorConfig,
    screen: Option<TargetScreen>,
    cx: &mut App,
) -> gpui::Task<anyhow::Result<gpui::AnyWindowHandle>> {
    let window_options = editor_window_options(screen, cx);
    let opening = gpui::open_window(window_options, cx, |window, cx| {
        let view = cx.new(|cx| {
            let mut v = EditorView::new(image, options, config, cx);
            if let Some(p) = &path {
                v.remember_recent(p);
            }
            v.file_path = path;
            if v.config.show_start_screen {
                v.open_start_screen(cx);
            }
            if v.config.open_background_panel {
                v.toggle_background_panel(cx);
            }
            v
        });
        window.set_window_title(&view.read(cx).title());
        let handle = view.focus_handle(cx);
        window.focus(&handle, cx);
        // Closing with unsaved changes asks first (`RequestClose`).
        let v = view.clone();
        window.on_window_should_close(cx, move |window, cx| v.update(cx, |v, cx| v.should_close(window, cx)));
        view
    });
    cx.spawn(async move |_| opening.await.map(|(window, _)| window))
}

/// Opens the editor for an after capture task (`TaskHelpers.AnnotateImage`): Continue or Enter calls `done` with
/// the edited image, Cancel, Escape or closing the window with `None`.
///
/// The window opens asynchronously; the task gives it once it is open (`sharex_ui::when_open`).
pub fn open_editor_task(
    image: image::RgbaImage,
    options: EditorOptions,
    config: EditorConfig,
    screen: Option<TargetScreen>,
    cx: &mut App,
    done: impl FnOnce(Option<image::RgbaImage>, &mut App) + 'static,
) -> gpui::Task<anyhow::Result<gpui::AnyWindowHandle>> {
    let window_options = editor_window_options(screen, cx);
    let opening = gpui::open_window(window_options, cx, |window, cx| {
        let view = cx.new(|cx| {
            let mut v = EditorView::new(image, options, config, cx);
            v.task = Some(Box::new(done));
            if v.config.open_background_panel {
                v.toggle_background_panel(cx);
            }
            v
        });
        window.set_window_title(&view.read(cx).title());
        let handle = view.focus_handle(cx);
        window.focus(&handle, cx);
        let v = view.clone();
        window.on_window_should_close(cx, move |window, cx| {
            if !v.update(cx, |v, cx| v.should_close(window, cx)) {
                return false;
            }
            if let Some(done) = v.update(cx, |v, _| v.task.take()) {
                cx.defer(move |cx| done(None, cx));
            }
            true
        });
        view
    });
    cx.spawn(async move |_| opening.await.map(|(window, _)| window))
}

/// Opens the toolbar customization dialog in its own window (`ShowToolbarEditor` of the task settings): `layout` is
/// the toolbar to edit, `defaults` what Reset goes back to; `on_save` gets the new `ToolbarItems` when OK is pressed.
pub fn open_toolbar_customization(
    layout: toolbar_items::ToolbarLayout,
    defaults: toolbar_items::ToolbarLayout,
    on_save: impl Fn(Vec<sharex_annotate::ToolbarItemOptions>, &mut App) + 'static,
    cx: &mut App,
) -> gpui::Task<anyhow::Result<gpui::AnyWindowHandle>> {
    use toolbar_customize_dialog::{CancelCallback, SaveCallback, ToolbarCustomizationDialog};
    let bounds = Bounds::centered(None, size(px(722.0), px(642.0)), cx);
    let window_options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        titlebar: Some(TitlebarOptions { title: Some(sharex_l10n::tr(sharex_l10n::image_editor::ToolbarCustomizationDialogView_CustomizeToolbar).to_string().into()), appears_transparent: false, traffic_light_position: None }),
        ..Default::default()
    };
    let on_save = std::rc::Rc::new(on_save);
    let opening = gpui::open_window(window_options, cx, move |window, cx| {
        let save: SaveCallback = std::rc::Rc::new(move |items, window, cx| {
            on_save(items, cx);
            window.remove_window();
        });
        let cancel: CancelCallback = std::rc::Rc::new(|window, _| window.remove_window());
        let view = cx.new(|cx| ToolbarCustomizationDialog::new(&layout, &defaults, save, cancel, cx));
        let handle = view.focus_handle(cx);
        window.focus(&handle, cx);
        view
    });
    cx.spawn(async move |_| opening.await.map(|(window, _)| window))
}
