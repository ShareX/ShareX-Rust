//! `PhotoEditorWindow`: the window with its own title bar (`PhotoEditorWindow.TitleBar.cs`), the tool options bar,
//! the toolbar, the document tabs over the canvas area, the dock on the right and the status bar
//! (`PhotoEditorWindow.cs`), opening and closing (`PhotoEditorWindow.Lifetime.cs`) and the start screen shown while
//! no document is open.

use crate::layout::{self, ScreenMode, WindowShown};
use crate::settings::EditorSettings;
use crate::{start_screen, sys, PhotoEditorServices, TaskCallback};
use gpui::{
    div, img, prelude::FluentBuilder, px, relative, size, App, AppContext, Bounds, Context, FocusHandle, Focusable, FontWeight, ImageSource,
    InteractiveElement, IntoElement, ParentElement, Render, RenderImage, SharedString, StatefulInteractiveElement, Styled, TitlebarOptions,
    Window, WindowBounds, WindowControlArea, WindowHandle, WindowOptions,
};
use sharex_l10n::{photo_editor as s, tr};
use sharex_theme::photo_editor::{colors as c, metrics as m};
use sharex_theme::Rgba8;
use sharex_ui::{hsla, Theme};
use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;

/// A task window's callback, taken once when the window closes.
pub(crate) type TaskSlot = Rc<RefCell<Option<TaskCallback>>>;

pub struct PhotoEditorWindow {
    pub(crate) services: PhotoEditorServices,
    pub(crate) settings: EditorSettings,
    screen_mode: ScreenMode,
    panels_hidden: bool,
    /// Set for a window opened by an after capture task (`TaskDocument`): closing it hands the image back.
    task: Option<TaskSlot>,
    focus: FocusHandle,
    title_icon: Option<(u32, Option<Arc<RenderImage>>)>,
    pub(crate) thumbnails: start_screen::Thumbnails,
    pub(crate) recent: start_screen::RecentList,
}

/// The `ToolTip` style of `PhotoEditorTheme.axaml`: light and compact.
pub fn tooltip_style() -> sharex_ui::tooltip::TooltipStyle {
    sharex_ui::tooltip::TooltipStyle {
        background: c::TOOLTIP_BACKGROUND,
        foreground: c::TOOLTIP_FOREGROUND,
        border: c::TOOLTIP_BORDER,
        radius: 2.0,
        padding: [7.0, 4.0, 7.0, 4.0],
        max_width: 360.0,
    }
}

/// A tooltip builder in the editor's style.
pub fn tooltip(text: impl Into<SharedString>) -> impl Fn(&mut Window, &mut App) -> gpui::AnyView + 'static {
    let text: SharedString = text.into();
    move |window, cx| sharex_ui::tooltip::Tooltip::view_styled(text.clone(), tooltip_style(), window, cx)
}

/// Opens a Photo editor window where its settings say (`ApplySavedWindowState`), or centred on the host's screen.
pub(crate) fn open(services: PhotoEditorServices, task: Option<TaskSlot>, cx: &mut App) -> anyhow::Result<WindowHandle<PhotoEditorWindow>> {
    let settings = EditorSettings::load(services.settings_file_path.as_deref());
    let displays = cx.displays();
    let screens: Vec<(f32, f32, f32, f32)> = displays
        .iter()
        .map(|d| {
            let b = d.bounds();
            (f32::from(b.origin.x), f32::from(b.origin.y), f32::from(b.size.width), f32::from(b.size.height))
        })
        .collect();
    let target = services.display.and_then(|id| displays.iter().position(|d| d.id() == id));
    let placement = layout::saved_placement(&settings, &screens, target);
    // GPUI checks the bounds against the display it is given (the primary without one), so the window always gets the
    // display it opens on.
    let display_id = placement.screen.map(|i| displays[i].id());
    let window_size = size(px(placement.width), px(placement.height));
    let bounds = match placement.origin {
        Some((x, y)) => Bounds { origin: gpui::point(px(x), px(y)), size: window_size },
        None => Bounds::centered(display_id, window_size, cx),
    };
    let title = SharedString::from(tr(s::PhotoEditorWindow_WindowTitle));
    let options = WindowOptions {
        window_bounds: Some(if placement.maximized { WindowBounds::Maximized(bounds) } else { WindowBounds::Windowed(bounds) }),
        titlebar: Some(TitlebarOptions { title: Some(title.clone()), appears_transparent: true, traffic_light_position: None }),
        window_min_size: Some(size(px(m::WINDOW_MIN_WIDTH), px(m::WINDOW_MIN_HEIGHT))),
        app_id: Some("ShareX".into()),
        display_id,
        ..Default::default()
    };
    cx.open_window(options, move |window, cx| {
        window.set_window_title(&title);
        let view = cx.new(|cx| PhotoEditorWindow {
            services,
            settings,
            screen_mode: ScreenMode::Standard,
            panels_hidden: false,
            task,
            focus: cx.focus_handle(),
            title_icon: None,
            thumbnails: Default::default(),
            recent: Default::default(),
        });
        // `ApplyVisibility` refreshes the start screen as it first shows.
        view.update(cx, |v, _| v.refresh_start_screen());
        let focus = view.read(cx).focus.clone();
        window.focus(&focus, cx);
        let v = view.clone();
        window.on_window_should_close(cx, move |window, cx| v.update(cx, |v, cx| v.closing(window, cx)));
        view
    })
}

impl Focusable for PhotoEditorWindow {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl PhotoEditorWindow {
    /// `BringToFront`: activates the window, restoring it when minimized.
    pub(crate) fn bring_to_front(&mut self, window: &mut Window, _cx: &mut Context<Self>) {
        window.activate_window();
    }

    /// `EditorCommands.OpenFile`. Documents come with the canvas (#122, part 2).
    pub(crate) fn open_file(&mut self, path: &Path, _window: &mut Window, _cx: &mut Context<Self>) {
        log::warn!("Photo editor: opening {} is not ported yet", path.display());
    }

    /// `EditorCommands.OpenBitmap`. Documents come with the canvas (#122, part 2).
    pub(crate) fn open_image(&mut self, image: image::RgbaImage, title: Option<String>, _window: &mut Window, _cx: &mut Context<Self>) {
        log::warn!("Photo editor: opening a {}x{} image ({}) is not ported yet", image.width(), image.height(), title.unwrap_or_default());
    }

    /// The image of a task window (`TaskDocument = Document`).
    pub(crate) fn open_task_image(&mut self, image: image::RgbaImage, title: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        self.open_image(image, title, window, cx);
    }

    /// Runs a menu or start screen command (`Execute`). The commands come with their parts of #122; until then they
    /// do nothing.
    pub(crate) fn execute(&mut self, command: &str, _window: &mut Window, _cx: &mut Context<Self>) {
        log::warn!("Photo editor: the {command} command is not ported yet");
    }

    /// `RefreshStartScreen`: reads the recent files again.
    pub(crate) fn refresh_start_screen(&mut self) {
        self.recent = start_screen::RecentList::read(&self.settings.recent_files);
    }

    /// `SaveSettings`: the window's placement, then the file.
    pub(crate) fn save_settings(&mut self, window: &Window) {
        let normal = |b: Bounds<gpui::Pixels>| WindowShown::Normal(f32::from(b.origin.x), f32::from(b.origin.y), f32::from(b.size.width), f32::from(b.size.height));
        match window.window_bounds() {
            WindowBounds::Windowed(b) => layout::save_window_state(&mut self.settings, normal(b)),
            WindowBounds::Maximized(b) => {
                // GPUI keeps the bounds a maximized window restores to, which `SaveNormalWindowPlacement` stored while
                // it was normal.
                layout::save_window_state(&mut self.settings, normal(b));
                layout::save_window_state(&mut self.settings, WindowShown::Maximized);
            }
            WindowBounds::Fullscreen(_) => layout::save_window_state(&mut self.settings, WindowShown::Other),
        }
        self.settings.save(self.services.settings_file_path.as_deref());
    }

    /// `OnClosing`: saves the settings; a task window hands its image back (`TaskResult`, none until documents are
    /// ported, so the task goes on with the image it had).
    fn closing(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        self.save_settings(window);
        if let Some(done) = self.task.take().and_then(|slot| slot.borrow_mut().take()) {
            cx.defer(move |cx| done(None, cx));
        }
        if let Some(handle) = window.window_handle().downcast::<PhotoEditorWindow>() {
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

    /// `CreateTitleBar`: the icon and menu on the left, the document's name centred on the window when it fits
    /// (`TitleBarPanel`: the two sides share what's left equally until one needs more), the caption buttons on the
    /// right. Everything but the menu and the buttons drags the window.
    fn title_bar(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let maximized = window.is_maximized();
        let drag = || div().h_full().window_control_area(WindowControlArea::Drag);
        let icon = self.title_icon(window);
        let left = div()
            .flex_1()
            .flex_basis(px(0.0))
            .h_full()
            .flex()
            .items_center()
            .child(drag().w(px(sys::SYSTEM_BUTTONS_INSET)).flex_none())
            .child(
                drag()
                    .flex_none()
                    .flex()
                    .items_center()
                    .pl(px(m::TITLE_ICON_MARGIN_LEFT))
                    .pr(px(m::TITLE_ICON_MARGIN_RIGHT))
                    .child(match icon {
                        Some(icon) => img(ImageSource::Render(icon)).size(px(m::TITLE_ICON_SIZE)).into_any_element(),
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
            .child(div().min_w_0().overflow_hidden().text_ellipsis().whitespace_nowrap().text_color(hsla(c::TEXT_DIM)).child(tr(s::PhotoEditorWindow_PhotoEditor)));
        let close = cx.listener(|v, _, window, cx| v.close(window, cx));
        let right = div().flex_1().flex_basis(px(0.0)).h_full().flex().items_center().child(drag().flex_1()).when(sys::DRAWS_CAPTION_BUTTONS, |d| {
            d.child(caption_button("pe-minimize", tr(s::TitleBar_Minimize), MINIMIZE_GLYPH, WindowControlArea::Min, false).on_click(|_, window, _| window.minimize_window()))
                .child(
                    caption_button(
                        "pe-maximize",
                        tr(if maximized { s::TitleBar_Restore } else { s::TitleBar_Maximize }),
                        if maximized { RESTORE_GLYPH } else { MAXIMIZE_GLYPH },
                        WindowControlArea::Max,
                        false,
                    )
                    .on_click(|_, window, _| window.zoom_window()),
                )
                .child(caption_button("pe-close", tr(s::EditorCommands_Close), CLOSE_GLYPH, WindowControlArea::Close, true).on_click(close))
        });
        div().id("pe-title-bar").flex_none().h(px(m::TITLE_BAR_HEIGHT)).w_full().flex().items_center().bg(hsla(c::CHROME)).child(left).child(title).child(right)
    }
}

/// The status bar: the zoom box, the document's size and the pointer's position on the left, the status text
/// filling the rest. All empty while no document is open (the tool's hint comes with the tools).
fn status_bar() -> impl IntoElement {
    div()
        .flex_none()
        .mt(px(m::STATUS_MARGIN_TOP))
        .h(px(m::STATUS_HEIGHT))
        .bg(hsla(c::CHROME))
        .child(div().mx(px(m::STATUS_MARGIN_X)).h_full().flex().items_center().text_size(px(m::SMALL_FONT_SIZE)).text_color(hsla(c::TEXT_DIM)))
}

pub const MINIMIZE_GLYPH: &str = "M0 5.5 H10";
pub const MAXIMIZE_GLYPH: &str = "M0.5 0.5 H9.5 V9.5 H0.5 Z";
pub const RESTORE_GLYPH: &str = "M0.5 2.5 H7.5 V9.5 H0.5 Z M2.5 2.5 V0.5 H9.5 V7.5 H7.5";
pub const CLOSE_GLYPH: &str = "M0 0 L10 10 M10 0 L0 10";

/// A caption glyph: a 10 by 10 path stroked 1px wide (`CreateCaptionButton`). Avalonia doesn't clip the stroke to
/// the path's box, so the close cross's ends spill a pixel past it: the glyph is drawn on a 12px canvas around it.
pub fn glyph(path: &str, color: Rgba8) -> impl IntoElement {
    let svg = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="12" height="12" viewBox="-1 -1 12 12"><path d="{path}" fill="none" stroke="{}" stroke-width="1"/></svg>"#,
        sharex_ui::vector::svg_hex(color)
    );
    div().ml(px(-1.0)).mt(px(-1.0)).child(sharex_ui::vector::vector(svg, 12.0, 12.0))
}

/// `Button.caption`: 46 by 32 with the hover and pressed fills, red for close with a white glyph.
pub fn caption_button(id: &'static str, tip: &'static str, path: &str, area: WindowControlArea, close: bool) -> gpui::Stateful<gpui::Div> {
    let group = SharedString::from(format!("{id}-group"));
    let (hover, pressed) = if close { (c::CLOSE_HOVER, c::CLOSE_PRESSED) } else { (c::HOVER, c::PRESSED) };
    let glyphs = div().relative().size(px(10.0)).child(div().absolute().top_0().left_0().child(glyph(path, c::TEXT))).when(close, |d| {
        d.child(div().absolute().top_0().left_0().opacity(0.0).group_hover(group.clone(), |s| s.opacity(1.0)).child(glyph(path, c::WHITE)))
    });
    sharex_ui::a11y::button(div().id(id), tip)
        .group(group)
        .flex_none()
        .w(px(m::CAPTION_BUTTON_WIDTH))
        .h(px(m::TITLE_BAR_HEIGHT))
        .flex()
        .items_center()
        .justify_center()
        .window_control_area(area)
        .hover(move |s| s.bg(hsla(hover)))
        .active(move |s| s.bg(hsla(pressed)))
        .tooltip(tooltip(tip))
        .child(glyphs)
}

/// The top level menus of `EditorCommands.MainMenu` (`Menu > MenuItem`: 24 high, 9,3 padding, radius 3, the hover
/// fill). Their items come with the commands (#122, part 3).
fn menu_bar() -> impl IntoElement {
    let headers = [
        s::EditorCommands_MenuFile,
        s::EditorCommands_MenuEdit,
        s::EditorCommands_MenuImage,
        s::EditorCommands_MenuLayer,
        s::EditorCommands_MenuType,
        s::EditorCommands_MenuSelect,
        s::EditorCommands_MenuFilter,
        s::EditorCommands_MenuView,
        s::EditorCommands_MenuWindow,
    ];
    div().flex_none().h(px(m::MENU_HEIGHT)).px(px(m::MENU_PADDING_X)).flex().items_center().children(headers.into_iter().enumerate().map(|(i, key)| {
        div()
            .id(("pe-menu", i))
            .h(px(m::MENU_HEADER_HEIGHT))
            .px(px(m::MENU_HEADER_PADDING_X))
            .rounded(px(m::MENU_HEADER_RADIUS))
            .flex()
            .items_center()
            .whitespace_nowrap()
            .text_color(hsla(c::TEXT))
            .hover(|s| s.bg(hsla(c::HOVER)))
            .child(access_text(tr(key)).0)
    }))
}

/// `AccessText`: the label without its access key marker (`_File` shows as File, `__` as one underscore), and the
/// index of the access key's character in what is shown.
pub fn access_text(text: &str) -> (String, Option<usize>) {
    let mut shown = String::with_capacity(text.len());
    let mut key = None;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '_' {
            match chars.next() {
                Some('_') => shown.push('_'),
                Some(next) => {
                    if key.is_none() {
                        key = Some(shown.chars().count());
                    }
                    shown.push(next);
                }
                None => {}
            }
        } else {
            shown.push(c);
        }
    }
    (shown, key)
}

/// The toolbar's width (`ApplyColumns`): two 34px columns plus 8, or one column wide enough for the color widget.
fn toolbar_width(two_columns: bool) -> f32 {
    const COLOR_WIDGET_WIDTH: f32 = 46.0;
    if two_columns { m::TOOLBAR_BUTTON_WIDTH * 2.0 + 8.0 } else { (m::TOOLBAR_BUTTON_WIDTH + 6.0).max(COLOR_WIDGET_WIDTH + 2.0) }
}

impl Render for PhotoEditorWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::get(cx);
        let (font, line_height) = (theme.font_family, theme.line_height);
        let vis = layout::visibility(self.screen_mode, self.panels_hidden, &self.settings, false);
        let dock_width = self.settings.dock_width();
        let canvas_area = div().flex_1().min_h_0().relative().when(vis.start_screen, |d| d.child(start_screen::render(self, cx)));
        let center = div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .when(vis.tabs, |d| d.child(div().flex_none().h(px(m::TAB_STRIP_HEIGHT)).bg(hsla(c::TAB_STRIP))))
            .child(canvas_area);
        let body = div()
            .flex_1()
            .min_h_0()
            .flex()
            .when(vis.toolbar, |d| d.child(div().flex_none().w(px(toolbar_width(self.settings.toolbar_two_columns))).mr(px(m::TOOLBAR_MARGIN_RIGHT)).bg(hsla(c::CHROME))))
            .child(center)
            .when(vis.dock, |d| {
                d.child(div().flex_none().w(px(m::DOCK_SPLITTER_WIDTH)).bg(hsla(c::GUTTER))).child(div().flex_none().w(px(dock_width)).bg(hsla(c::CHROME)))
            });
        div()
            .id("photo-editor")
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
    fn access_text_drops_the_marker() {
        assert_eq!(super::access_text("_File"), ("File".to_string(), Some(0)));
        assert_eq!(super::access_text("Fil_ter"), ("Filter".to_string(), Some(3)));
        assert_eq!(super::access_text("a__b_c"), ("a_bc".to_string(), Some(3)));
        assert_eq!(super::access_text("Plain"), ("Plain".to_string(), None));
    }
}
