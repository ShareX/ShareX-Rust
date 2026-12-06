//! `StartScreen`'s drawing: quick actions, the size templates and the recent files, shown while no sprite is open.
//! What it lists and how thumbnails are made is in [`crate::start`].

use sharex_ui::border::ScaledBorder;
use sharex_ui::tooltip::TooltipExt as _;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui::{
    Context, FontWeight, ImageSource, InteractiveElement, IntoElement, MouseButton, ObjectFit, ParentElement, RenderImage,
    StatefulInteractiveElement, Styled, StyledImage, div, img, prelude::FluentBuilder, px,
};
use sharex_icons::pixel_editor as icons;
use sharex_l10n::{pixel_editor as s, tr};
use sharex_photo_editor_ui::chrome;
use sharex_pixel_editor::PixelBuffer;
use sharex_pixel_editor::settings::EditorSettings;
use sharex_theme::photo_editor::colors as c;
use sharex_theme::pixel_editor::{colors as pc, metrics as pm};
use sharex_ui::scroll_bar::ScrollBarExt as _;
use sharex_ui::{Theme, accent_gradient, hsla, icon};

use crate::start;
use crate::window::PixelEditorWindow;

#[derive(Clone)]
enum Thumb {
    Loading,
    Ready(Arc<RenderImage>),
    Failed,
}

/// The recent files and their dates, read when the start screen is refreshed (`Refresh`), and their thumbnails.
#[derive(Default)]
pub struct StartState {
    recent: Vec<(PathBuf, String)>,
    /// By file and the box's size in device pixels.
    thumbnails: HashMap<(PathBuf, u32), Thumb>,
}

impl StartState {
    /// `Refresh`: the recent files that exist, at most twelve, with their last write times.
    pub fn refresh(&mut self, settings: &EditorSettings) {
        self.recent = start::recent_files(settings).into_iter().map(|p| {
            let date = modified(&p);
            (p, date)
        }).collect();
    }
}

/// `File.GetLastWriteTime(path).ToString("g")`.
fn modified(path: &Path) -> String {
    std::fs::metadata(path)
        .and_then(|m| m.modified())
        .map(|t| sharex_core::locale::short_date_time(&chrono::DateTime::<chrono::Local>::from(t).naive_local()))
        .unwrap_or_default()
}

/// A thumbnail as an image GPUI draws (BGRA).
pub(crate) fn render_image(buffer: &PixelBuffer) -> Option<Arc<RenderImage>> {
    let (w, h) = (buffer.width() as u32, buffer.height() as u32);
    let mut bgra = Vec::with_capacity((w * h * 4) as usize);
    for &p in buffer.pixels() {
        let (a, r, g, b) = ((p >> 24) as u8, (p >> 16) as u8, (p >> 8) as u8, p as u8);
        bgra.extend_from_slice(&[b, g, r, a]);
    }
    let image = image::RgbaImage::from_raw(w, h, bgra)?;
    Some(Arc::new(RenderImage::new([image::Frame::new(image)])))
}

/// Fits a thumbnail into a `size` pixel box (`Stretch.Uniform`) with nearest neighbour sampling, as the C# image does
/// with `BitmapInterpolationMode.None`; GPUI's images are always filtered, so this is done before they're drawn.
fn fit_crisp(thumb: &PixelBuffer, size: u32) -> PixelBuffer {
    let (w, h) = (thumb.width() as f64, thumb.height() as f64);
    let scale = (size as f64 / w).min(size as f64 / h);
    thumb.scale_nearest(((w * scale).round() as i32).max(1), ((h * scale).round() as i32).max(1))
}

/// The thumbnail of `path` for a box `size` device pixels wide, made in the background the first time it is asked
/// for (`LoadThumbnail`).
fn thumbnail(view: &mut PixelEditorWindow, path: &Path, size: u32, cx: &mut Context<PixelEditorWindow>) -> Option<Arc<RenderImage>> {
    let key = (path.to_path_buf(), size);
    match view.start.thumbnails.get(&key) {
        Some(Thumb::Ready(image)) => return Some(image.clone()),
        Some(_) => return None,
        None => {}
    }
    view.start.thumbnails.insert(key.clone(), Thumb::Loading);
    let decode_path = key.0.clone();
    let task = sharex_ui::large_stack::spawn_opt("pixel-editor-start-thumb", move || start::thumbnail(&decode_path).and_then(|b| render_image(&fit_crisp(&b, size))));
    cx.spawn(async move |this, cx| {
        let result = task.await;
        let _ = this.update(cx, |v, cx| {
            v.start.thumbnails.insert(key, result.map(Thumb::Ready).unwrap_or(Thumb::Failed));
            cx.notify();
        });
    })
    .detach();
    None
}

/// `ActionButton`: `Button.primary` (the accent fill) or `Button.secondary` (a 2px outline), pill shaped, 32 high,
/// 13px text that wraps.
fn action_button(id: &'static str, text: &'static str, primary: bool, command: &'static str, cx: &mut Context<PixelEditorWindow>) -> impl IntoElement {
    let p = sharex_theme::photo_editor::palette(&Theme::get(cx).palette);
    let base = div()
        .id(id)
        .w_full()
        .min_h(px(32.0))
        .px(px(16.0))
        .py(px(3.0))
        .rounded(px(15.0))
        .flex()
        .items_center()
        .justify_center()
        .text_center()
        .text_size(px(13.0))
        // The theme's `TextBlock` style keeps the primary button's text regular; `Button.secondary TextBlock` makes
        // the secondary one semi-bold.
        .font_weight(if primary { FontWeight::NORMAL } else { FontWeight::SEMIBOLD })
        .on_click(cx.listener(move |v, _, window, cx| v.execute(command, window, cx)));
    if primary {
        let (start, fg) = (p.accent_start, p.accent_foreground);
        base.bg(accent_gradient(&p))
            .scaled_border(1.0)
            .border_color(hsla(p.accent_border))
            .text_color(hsla(fg))
            .hover(move |s| s.bg(hsla(start)))
            .active(|s| s.opacity(0.85))
            .child(sharex_ui::line_text::wrapping(text))
    } else {
        base.scaled_border(2.0)
            .border_color(hsla(c::SECONDARY_BORDER))
            .text_color(hsla(c::TEXT))
            .hover(|s| s.bg(hsla(c::HOVER)).border_color(hsla(c::SECONDARY_BORDER_HOVER)))
            .active(|s| s.bg(hsla(c::PRESSED)))
            .child(sharex_ui::line_text::wrapping(text))
    }
}

/// `LinkButton`: a `Button.icon` stretched across the column, a 16px icon and a label without its "...".
fn link_button(id: &'static str, icon_key: &'static str, text: &str, command: &'static str, cx: &mut Context<PixelEditorWindow>) -> impl IntoElement {
    div()
        .id(id)
        .w_full()
        .px(px(6.0))
        .py(px(5.0))
        .rounded(px(3.0))
        .flex()
        .items_center()
        .gap(px(8.0))
        .hover(|s| s.bg(hsla(c::HOVER)))
        .active(|s| s.bg(hsla(c::PRESSED)))
        .on_click(cx.listener(move |v, _, window, cx| v.execute(command, window, cx)))
        .child(icon(icon_key, 16.0, c::TEXT))
        .child(div().flex_1().min_w_0().child(sharex_ui::line_text::wrapping(text.replace("...", ""))))
}

/// A template button: the theme's plain `Button` (1px outline, radius 4, 24 high) with 7,2 padding and 0,0,4,4 margin.
fn template_button(i: usize, template: (i32, i32), cx: &mut Context<PixelEditorWindow>) -> impl IntoElement {
    div()
        .id(("px-template", i))
        .mr(px(4.0))
        .mb(px(4.0))
        .min_h(px(24.0))
        .px(px(7.0))
        .py(px(2.0))
        .rounded(px(4.0))
        .scaled_border(1.0)
        .border_color(hsla(c::BUTTON_BORDER))
        .flex()
        .items_center()
        .justify_center()
        .hover(|s| s.bg(hsla(c::HOVER)).border_color(hsla(c::BUTTON_BORDER_HOVER)))
        .active(|s| s.bg(hsla(c::PRESSED)))
        .on_click(cx.listener(move |v, _, window, cx| v.open_template(template, window, cx)))
        .child(start::template_label(template))
}

fn recent_row(i: usize, path: &Path, date: String, scale: f32, view: &mut PixelEditorWindow, cx: &mut Context<PixelEditorWindow>) -> impl IntoElement {
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let folder = path.parent().map(|d| d.display().to_string()).unwrap_or_default();
    // The image sits in a 3px margin.
    let inner = pm::START_THUMB_SIZE - 6.0;
    let thumb = thumbnail(view, path, (inner * scale).round() as u32, cx);
    let open = path.to_path_buf();
    let thumb_box = div()
        .flex_none()
        .size(px(pm::START_THUMB_SIZE))
        .rounded(px(2.0))
        .overflow_hidden()
        .bg(hsla(pc::START_THUMB))
        .when_some(thumb, |d, image| {
            // `Stretch.Uniform` in a 3px margin, with crisp pixels (`BitmapInterpolationMode.None`).
            d.p(px(3.0)).child(img(ImageSource::Render(image)).size_full().object_fit(ObjectFit::Contain))
        });
    div()
        .id(("px-recent", i))
        .p(px(6.0))
        .rounded(px(3.0))
        .cursor_pointer()
        .hover(|s| s.bg(hsla(pc::START_CARD_HOVER)))
        .tip_styled(path.display().to_string(), chrome::tooltip_style())
        .on_mouse_down(MouseButton::Left, cx.listener(move |v, _, window, cx| {
            cx.stop_propagation();
            v.open_file(&open, window, cx);
        }))
        .child(
            div()
                .flex()
                .items_center()
                .child(thumb_box)
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .ml(px(12.0))
                        .flex()
                        .flex_col()
                        .gap(px(2.0))
                        .child(div().text_color(hsla(c::WHITE)).overflow_hidden().text_ellipsis().whitespace_nowrap().child(name))
                        .child(div().text_size(px(11.0)).text_color(hsla(c::TEXT_DIM)).overflow_hidden().text_ellipsis().whitespace_nowrap().child(folder)),
                )
                .child(div().flex_none().ml(px(12.0)).mr(px(4.0)).text_size(px(11.0)).text_color(hsla(c::TEXT_DIM)).child(date)),
        )
}

pub(crate) fn render(view: &mut PixelEditorWindow, scale: f32, window: &mut gpui::Window, cx: &mut Context<PixelEditorWindow>) -> impl IntoElement {
    let page_scroll = sharex_ui::focus::keyed_scroll("px-start-screen", window, cx);
    let files = std::mem::take(&mut view.start.recent);
    let divider = || div().h(px(1.0)).bg(hsla(c::DIVIDER));
    let heading_line = (22.0 * Theme::get(cx).line_height).ceil();
    let actions = div()
        .flex_none()
        .w(px(pm::START_ACTIONS_WIDTH))
        .flex()
        .flex_col()
        .gap(px(8.0))
        .child(
            div()
                .mb(px(14.0))
                .text_size(px(22.0))
                // Avalonia rounds a text line's height up to whole pixels.
                .line_height(px(heading_line))
                .font_weight(FontWeight::LIGHT)
                .text_color(hsla(c::WHITE))
                .child(tr(s::Window_Name)),
        )
        .child(action_button("px-start-new", tr(s::Start_NewSprite), true, "file.new", cx))
        .child(action_button("px-start-open", tr(s::Start_Open), false, "file.open", cx))
        .child(divider().my(px(8.0)))
        .child(link_button("px-start-clipboard", icons::CLIPBOARD, tr(s::Command_NewFromClipboard), "file.newFromClipboard", cx))
        .child(link_button("px-start-sheet", icons::IMPORT_SHEET, tr(s::Command_ImportSheet), "file.importSheet", cx))
        .child(divider().my(px(8.0)))
        .child(div().mb(px(2.0)).text_color(hsla(c::TEXT_DIM)).child(tr(s::Start_Templates)))
        .child({
            let mut templates = div().flex().flex_wrap();
            for (i, &t) in start::TEMPLATES.iter().enumerate() {
                templates = templates.child(template_button(i, t, cx));
            }
            templates
        });

    let clear = sharex_ui::a11y::button(div().id("px-start-clear"), tr(s::Start_ClearRecent))
        .w(px(28.0))
        .h(px(26.0))
        .rounded(px(3.0))
        .flex()
        .items_center()
        .justify_center()
        .tip_styled(tr(s::Start_ClearRecent), chrome::tooltip_style())
        .hover(|s| s.bg(hsla(c::HOVER)))
        .on_click(cx.listener(|v, _, _, cx| {
            v.editor.settings.recent_files.clear();
            v.save_settings();
            v.refresh_start_screen();
            cx.notify();
        }))
        .child(icon(icons::TRASH, 16.0, c::TEXT));
    let header = div().mb(px(6.0)).flex().items_center().child(div().flex_1().text_size(px(16.0)).text_color(hsla(c::WHITE)).child(tr(s::Start_Recent))).child(clear);

    let list: Vec<gpui::AnyElement> = files.iter().enumerate().map(|(i, (path, date))| recent_row(i, path, date.clone(), scale, view, cx).into_any_element()).collect();
    let is_empty = files.is_empty();
    view.start.recent = files;
    let recent = div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(6.0))
        .child(header)
        .child(divider())
        .when(!is_empty, |d| d.child(div().flex().flex_col().gap(px(2.0)).children(list)))
        .when(is_empty, |d| d.child(div().my(px(8.0)).text_color(hsla(c::TEXT_DIM)).child(tr(s::Start_NoRecent))));

    div()
        .id("px-start-screen")
        .absolute()
        .inset_0()
        .bg(hsla(pc::START_BACKGROUND))
        .overflow_y_scroll()
        .track_scroll(&page_scroll)
        // A stretched grid with a maximum width: Avalonia centres it in what the 56px margin leaves.
        .child(
            div().p(px(pm::START_MARGIN)).flex().justify_center().child(
                div()
                    .w_full()
                    .max_w(px(pm::START_MAX_WIDTH))
                    .flex()
                    .items_start()
                    .child(actions)
                    .child(div().flex_none().w(px(pm::START_COLUMN_GAP)))
                    .child(recent),
            ),
        )
        .vertical_scroll_bar(&page_scroll, cx)
}
