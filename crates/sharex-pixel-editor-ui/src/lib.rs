//! The Pixel editor window, ported from `legacy/ShareX.PixelEditor/UI` and `Integration` (PE-05, #125): the window
//! with its menus, the start screen, documents and the canvas with rulers, the toolbar and tool options bar, the
//! command registry and command palette, the dock and its panels, the timeline, the dialogs, recovery and settings. It
//! draws the `sharex-pixel-editor` core (PE-04) and drives its tools and editor state (`tools`, `editor`, `view`,
//! `settings`). `sharex-app` opens it ([`show`]) from the Tools menu and the Pixel editor hotkey and supplies the
//! ShareX services ([`PixelEditorServices`]). Like the C# window, it uses the Photo editor's theme and title bar look
//! (`sharex_photo_editor_ui::chrome`).
//!
//! The parts land one pull request at a time; so far there are the window shell (title bar, menu bar, the empty
//! toolbar, options bar, dock and timeline areas, the start screen), its settings file, the document tabs, opening
//! files, the canvas with its zoom and pan, and the status bar; and the window-free parts: which areas show
//! ([`layout`]), what the start screen offers ([`start`]), the canvas's picture ([`picture`]) and the texts of the
//! tabs and the status bar ([`documents`]).

mod brush_library;
mod busy;
mod effect_dialogs;
mod text_dialog;
mod recovery;
mod sys;
mod export_dialogs;
mod file_pickers;
mod canvas;
mod clipboard;
mod color_panel;
mod layers_panel;
mod palette_panel;
mod panels;
mod properties_dialogs;
mod settings_dialogs;
mod shortcuts_dialog;
mod sprite_dialogs;
mod timeline;
mod timeline_input;
mod preview_panel;
mod thumbs;
mod tiles_panel;
mod command_palette;
mod command_run;
pub mod commands;
pub mod documents;
pub mod layout;
mod menus;
mod options;
mod options_bar;
mod overlays;
pub mod picture;
mod rulers;
mod saving;
pub mod settings_file;
pub mod start;
mod start_screen;
mod tool_input;
mod tool_overlays;
mod toolbar;
mod window;

pub use window::PixelEditorWindow;

use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use gpui::{App, Global, RenderImage, WindowHandle};

/// Does something with an image of the editor (upload).
pub type ImageAction = Rc<dyn Fn(image::RgbaImage, &mut App)>;
/// The ShareX icon at a size in device pixels.
pub type TitleIcon = Rc<dyn Fn(u32) -> Option<Arc<RenderImage>>>;

/// `PixelEditorServices`: the callbacks the host application gives the editor.
#[derive(Clone, Default)]
pub struct PixelEditorServices {
    /// Where preferences, shortcuts and the workspace layout are stored (`PixelEditor.json`); `None` keeps them in
    /// memory only (the sandbox).
    pub settings_file_path: Option<PathBuf>,
    /// Uploads an image with the host's uploader.
    pub upload_image: Option<ImageAction>,
    /// The host's screenshots folder, where the file dialogs start.
    pub default_folder: Option<PathBuf>,
    /// The ShareX icon at a size in device pixels, for the title bar (the C# window loads `ShareXResources.IconBytes`).
    /// Called every frame, so it should keep its images.
    pub title_icon: Option<TitleIcon>,
    /// The screen the window opens on (`DesktopServices.PlaceOnMainWindowScreen`: the main window's while it is
    /// visible, else the one under the pointer).
    pub screen: Option<sharex_ui::window_place::TargetScreen>,
}

/// The one window that `Show` reuses (`PixelEditorIntegration._window`), and whether its settings are saved when the
/// app quits.
#[derive(Default)]
struct SharedWindow(Option<WindowHandle<PixelEditorWindow>>, bool);

impl Global for SharedWindow {}

/// `PixelEditorIntegration.Show`: opens the editor, or brings its window to the front, and opens `files` (those that
/// exist) in it. The `services` of a window already open stay its own.
pub fn show(services: PixelEditorServices, files: Vec<PathBuf>, cx: &mut App) {
    let files: Vec<PathBuf> = files.into_iter().filter(|p| p.is_file()).collect();
    let existing = cx.try_global::<SharedWindow>().and_then(|w| w.0);
    let open_files = move |handle: WindowHandle<PixelEditorWindow>, cx: &mut App| {
        if files.is_empty() {
            return;
        }
        let _ = handle.update(cx, |v, window, cx| {
            for path in files {
                v.open_file(&path, window, cx);
            }
        });
    };
    if let Some(handle) = existing.filter(|h| h.update(cx, |v, window, cx| v.bring_to_front(window, cx)).is_ok()) {
        open_files(handle, cx);
        return;
    }
    // The shared window is kept once it is open, a turn after this: a request in between joins the open that is
    // pending, and brings the window forward and opens its files in it once it is open (#1623).
    let Some((pending, open_files)) = sharex_ui::single_window::begin_joining("pixel editor", cx, open_files, |open_files, handle: &WindowHandle<PixelEditorWindow>, cx| {
        let _ = handle.update(cx, |v, window, cx| v.bring_to_front(window, cx));
        open_files(*handle, cx);
    }) else {
        return;
    };
    let opening = window::open(services, cx);
    pending.when_open(opening, cx, move |opened, cx| match opened {
        Ok(handle) => {
            let shared = cx.default_global::<SharedWindow>();
            shared.0 = Some(handle);
            if !std::mem::replace(&mut shared.1, true) {
                // Quitting ShareX closes the window without its close handler; C# saves on `Closing` then too.
                cx.on_app_quit(|cx| {
                    if let Some(handle) = cx.try_global::<SharedWindow>().and_then(|w| w.0) {
                        let _ = handle.update(cx, |v, window, _| {
                            v.track_placement(window);
                            v.save_settings();
                        });
                    }
                    async {}
                })
                .detach();
            }
            open_files(handle, cx);
        }
        Err(e) => log::error!("the Pixel editor window could not be opened: {e:#}"),
    });
}

/// Whether the shared Pixel editor window is open.
pub fn is_open(cx: &App) -> bool {
    cx.try_global::<SharedWindow>().is_some_and(|w| w.0.is_some())
}

fn window_closed(handle: WindowHandle<PixelEditorWindow>, cx: &mut App) {
    if let Some(shared) = cx.try_global::<SharedWindow>()
        && shared.0 == Some(handle)
    {
        cx.default_global::<SharedWindow>().0 = None;
    }
}
