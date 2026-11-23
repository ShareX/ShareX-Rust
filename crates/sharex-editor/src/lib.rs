//! The ShareX Image Editor (`ShareX.ImageEditor`): the editor view, its window, and the annotation toolbar that
//! Region Capture shares.

pub mod surface;
pub mod toolbar;
pub mod toolbar_items;
pub mod tools;
pub mod view;
mod overlays;
pub mod cursors;
pub mod font_picker;
pub mod background_panel;
pub mod file_menu;
pub mod text_box;
pub mod toolbar_customize;
pub mod canvas_size;
pub mod emoji;
pub mod emoji_picker;

pub use view::{EditorConfig, EditorView, OptionsCallback};

use gpui::{px, size, App, AppContext, Bounds, Focusable, TitlebarOptions, WindowBounds, WindowOptions};
use sharex_annotate::EditorOptions;
use std::path::PathBuf;

/// Opens an Image Editor window, maximized like `EditorWindow` (`WindowState="Maximized"`).
pub fn open_editor_window(image: image::RgbaImage, path: Option<PathBuf>, options: EditorOptions, config: EditorConfig, cx: &mut App) -> anyhow::Result<()> {
    let bounds = Bounds::centered(None, size(px(1280.0), px(720.0)), cx);
    let window_options = WindowOptions {
        window_bounds: Some(WindowBounds::Maximized(bounds)),
        titlebar: Some(TitlebarOptions { title: None, appears_transparent: false, traffic_light_position: None }),
        window_min_size: Some(size(px(640.0), px(360.0))),
        ..Default::default()
    };
    gpui::open_window(window_options, cx, |window, cx| {
        let view = cx.new(|cx| {
            let mut v = EditorView::new(image, options, config, cx);
            if let Some(p) = &path {
                v.remember_recent(p);
            }
            v.file_path = path;
            v
        });
        window.set_window_title(&view.read(cx).title());
        let handle = view.focus_handle(cx);
        window.focus(&handle, cx);
        // Closing with unsaved changes asks first (`RequestClose`).
        let v = view.clone();
        window.on_window_should_close(cx, move |window, cx| v.update(cx, |v, cx| v.should_close(window, cx)));
        view
    })?;
    Ok(())
}

/// Opens the editor for an after capture task (`TaskHelpers.AnnotateImage`): Continue or Enter calls `done` with
/// the edited image, Cancel, Escape or closing the window with `None`.
pub fn open_editor_task(
    image: image::RgbaImage,
    options: EditorOptions,
    config: EditorConfig,
    cx: &mut App,
    done: impl FnOnce(Option<image::RgbaImage>, &mut App) + 'static,
) -> anyhow::Result<()> {
    let bounds = Bounds::centered(None, size(px(1280.0), px(720.0)), cx);
    let window_options = WindowOptions {
        window_bounds: Some(WindowBounds::Maximized(bounds)),
        titlebar: Some(TitlebarOptions { title: None, appears_transparent: false, traffic_light_position: None }),
        window_min_size: Some(size(px(640.0), px(360.0))),
        ..Default::default()
    };
    gpui::open_window(window_options, cx, |window, cx| {
        let view = cx.new(|cx| {
            let mut v = EditorView::new(image, options, config, cx);
            v.task = Some(Box::new(done));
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
    })?;
    Ok(())
}
