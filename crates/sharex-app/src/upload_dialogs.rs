//! The upload dialogs: Shorten URL (`ShortenURLWindow`), URL upload (`URLUploadWindow`), Text upload
//! (`TextUploadWindow`) and the clipboard content viewer (`ClipboardUploadWindow`). They share one layout: a
//! toolbar-colored header with an icon tile, a card holding the input or preview, and Cancel and the action button.

use crate::state::AppState;
use gpui::component::input::{InputEvent, InputState, Textarea, TextareaState};
use gpui::{
    div, img, prelude::FluentBuilder, px, AnyElement, App, AppContext, Context, Entity, FocusHandle, FontWeight, Global,
    ImageSource, InteractiveElement, IntoElement, KeyDownEvent, ObjectFit, ParentElement, Render, RenderImage, SharedString,
    StatefulInteractiveElement, Styled, StyledImage, Subscription, Window, WindowHandle,
};
use sharex_core::settings::TaskSettings;
use sharex_icons::app as i;
use sharex_l10n::{main as m, tr, uploaders as u};
use sharex_theme::{Palette, Rgba8};
use sharex_ui::controls::{button_frame, disabled_foreground};
use sharex_ui::fields::{checkered, input, watermark};
use sharex_ui::form::check_box;
use sharex_ui::{content_text, hsla, icon, Theme};
use std::path::PathBuf;
use std::sync::Arc;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    ShortenUrl,
    UploadUrl,
    Text,
    Clipboard,
}

/// What the clipboard held when the content viewer opened (`ClipboardUploadWindow.LoadClipboardContent`).
enum ClipboardContent {
    Image(image::RgbaImage, Arc<RenderImage>),
    Text(String),
    Files(Vec<PathBuf>),
    Empty,
}

struct UploadDialog {
    kind: Kind,
    task: TaskSettings,
    /// The URL text box.
    url: Option<Entity<InputState>>,
    /// The text to upload, or the clipboard text preview.
    text: Option<Entity<TextareaState>>,
    clipboard: ClipboardContent,
    show_dont_show_again: bool,
    dont_show_again: bool,
    focus: FocusHandle,
    _subs: Vec<Subscription>,
}

/// The open clipboard content viewer; showing it again activates it (`ClipboardUploadWindowIntegration`).
#[derive(Default)]
struct ClipboardWindow(Option<WindowHandle<UploadDialog>>);
impl Global for ClipboardWindow {}

/// `UploadManager.ShowShortenURLDialog`: the URL to shorten, filled in from the clipboard when it holds one.
pub fn show_shorten_url(task: TaskSettings, cx: &mut App) {
    open(Kind::ShortenUrl, task, false, cx);
}

/// `UploadManager.UploadURL`: a URL to download and upload, filled in from the clipboard when it holds one.
pub fn show_url_upload(task: TaskSettings, cx: &mut App) {
    open(Kind::UploadUrl, task, false, cx);
}

/// `UploadManager.ShowTextUploadDialog`: text to upload, filled in with the clipboard text.
pub fn show_text_upload(task: TaskSettings, cx: &mut App) {
    open(Kind::Text, task, false, cx);
}

/// `UploadManager.ClipboardUploadWithContentViewer`: a preview of the clipboard before uploading it.
pub fn show_clipboard_upload(task: TaskSettings, cx: &mut App) {
    open(Kind::Clipboard, task, false, cx);
}

/// `UploadManager.ClipboardUploadMainWindow`: the content viewer while `ShowClipboardContentViewer` is on (with
/// "Don't show this window again"), otherwise the clipboard is uploaded directly.
pub fn clipboard_upload_main_window(task: TaskSettings, cx: &mut App) {
    if AppState::get(cx).config.show_clipboard_content_viewer {
        open(Kind::Clipboard, task, true, cx);
    } else {
        crate::upload_jobs::clipboard_upload(task, cx);
    }
}

fn title(kind: Kind) -> String {
    match kind {
        Kind::ShortenUrl => tr(m::ShortenURLWindow_Title).to_string(),
        Kind::UploadUrl => tr(m::URLUploadWindow_Title).to_string(),
        Kind::Text => tr(u::TextUploadWindow_ShareX_Text_upload).to_string(),
        Kind::Clipboard => format!("ShareX - {}", tr(m::ClipboardUploadWindow_ClipboardUpload)),
    }
}

fn clipboard_text() -> Option<String> {
    arboard::Clipboard::new().ok()?.get_text().ok().filter(|t| !t.is_empty())
}

fn read_clipboard() -> ClipboardContent {
    let Ok(mut clipboard) = arboard::Clipboard::new() else { return ClipboardContent::Empty };
    if let Ok(data) = clipboard.get_image() {
        if let Some(image) = image::RgbaImage::from_raw(data.width as u32, data.height as u32, data.bytes.into_owned()) {
            let (w, h) = image.dimensions();
            let render = sharex_editor::surface::render_image(&image, 0, 0, w, h);
            return ClipboardContent::Image(image, render);
        }
    }
    if let Some(text) = clipboard_text() {
        return ClipboardContent::Text(text);
    }
    match clipboard.get().file_list() {
        Ok(files) if !files.is_empty() => ClipboardContent::Files(files),
        _ => ClipboardContent::Empty,
    }
}

fn open(kind: Kind, task: TaskSettings, show_dont_show_again: bool, cx: &mut App) {
    if kind == Kind::Clipboard {
        if let Some(handle) = cx.default_global::<ClipboardWindow>().0 {
            if handle.update(cx, |_, w, _| w.activate_window()).is_ok() {
                return;
            }
        }
    }
    // Width, initial height and whether the window can be resized (`SizeToContent="Height"` for the URL windows).
    let (width, height, resizable) = match kind {
        Kind::ShortenUrl => (620.0, 231.0, false),
        Kind::UploadUrl => (620.0, 237.0, false),
        Kind::Text => (680.0, 560.0, true),
        Kind::Clipboard => (620.0, 500.0, true),
    };
    let bounds = gpui::Bounds::centered(None, gpui::size(px(width), px(height)), cx);
    let title = SharedString::from(title(kind));
    let options = gpui::WindowOptions {
        window_bounds: Some(gpui::WindowBounds::Windowed(bounds)),
        titlebar: Some(gpui::TitlebarOptions { title: Some(title.clone()), appears_transparent: false, traffic_light_position: None }),
        window_min_size: Some(gpui::size(px(480.0), px(if resizable { 380.0 } else { 100.0 }))),
        is_resizable: resizable,
        app_id: Some("ShareX".into()),
        ..Default::default()
    };
    let result = cx.open_window(options, move |window, cx| {
        window.set_window_title(&title);
        cx.new(|cx| UploadDialog::new(kind, task, show_dont_show_again, window, cx))
    });
    match result {
        Ok(handle) => {
            if kind == Kind::Clipboard {
                cx.set_global(ClipboardWindow(Some(handle)));
            }
        }
        Err(e) => log::error!("opening the upload dialog failed: {e:#}"),
    }
}

impl UploadDialog {
    fn new(kind: Kind, task: TaskSettings, show_dont_show_again: bool, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut subs = Vec::new();
        let mut url = None;
        let mut text = None;
        let mut clipboard = ClipboardContent::Empty;
        match kind {
            Kind::ShortenUrl | Kind::UploadUrl => {
                // `URLHelpers.IsValidURL` decides whether the clipboard text is taken.
                let initial = clipboard_text().map(|t| t.trim().to_string()).filter(|t| crate::upload_jobs::is_url(t));
                let state = cx.new(|cx| InputState::new(window, cx).default_value(initial.clone().unwrap_or_default()));
                subs.push(cx.subscribe_in(&state, window, |this: &mut Self, _, e: &InputEvent, window, cx| match e {
                    InputEvent::Change => cx.notify(),
                    InputEvent::PressEnter { .. } => this.submit(window, cx),
                    _ => {}
                }));
                let s = state.clone();
                let select = initial.is_some();
                window.on_next_frame(move |window, cx| {
                    s.update(cx, |s, cx| {
                        s.focus(window, cx);
                        if select {
                            s.select_all(window, cx);
                        }
                    });
                });
                url = Some(state);
            }
            Kind::Text => {
                let initial = clipboard_text();
                let state = cx.new(|cx| TextareaState::new(window, cx).soft_wrap(false).default_value(initial.clone().unwrap_or_default()));
                subs.push(cx.subscribe(&state, |_: &mut Self, _, e: &InputEvent, cx| {
                    if matches!(e, InputEvent::Change) {
                        cx.notify();
                    }
                }));
                let s = state.clone();
                let select = initial.is_some();
                window.on_next_frame(move |window, cx| {
                    s.update(cx, |s, cx| {
                        s.focus(window, cx);
                        if select {
                            s.select_all(window, cx);
                        }
                    });
                });
                text = Some(state);
            }
            Kind::Clipboard => {
                clipboard = read_clipboard();
                if let ClipboardContent::Text(t) = &clipboard {
                    let value = t.clone();
                    text = Some(cx.new(|cx| TextareaState::new(window, cx).soft_wrap(false).default_value(value)));
                }
            }
        }
        if kind == Kind::Clipboard {
            // However the window closes: forget it, and apply "Don't show this window again".
            cx.on_release(|this: &mut Self, cx: &mut App| {
                cx.set_global(ClipboardWindow(None));
                if this.show_dont_show_again {
                    AppState::get_mut(cx).config.show_clipboard_content_viewer = !this.dont_show_again;
                }
            })
            .detach();
        }
        let focus = cx.focus_handle();
        if kind == Kind::Clipboard {
            window.focus(&focus, cx);
        }
        Self { kind, task, url, text, clipboard, show_dont_show_again, dont_show_again: false, focus, _subs: subs }
    }

    fn url_value(&self, cx: &App) -> String {
        self.url.as_ref().map(|s| s.read(cx).value().trim().to_string()).unwrap_or_default()
    }

    fn can_submit(&self, cx: &App) -> bool {
        match self.kind {
            Kind::ShortenUrl | Kind::UploadUrl => crate::upload_jobs::is_supported_url(&self.url_value(cx)),
            Kind::Text => true,
            Kind::Clipboard => !matches!(self.clipboard, ClipboardContent::Empty),
        }
    }

    /// The action button: runs the upload with the entered content and closes the window.
    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.can_submit(cx) {
            return;
        }
        let task = self.task.clone();
        match self.kind {
            Kind::ShortenUrl => {
                let url = self.url_value(cx);
                cx.defer(move |cx| crate::upload_jobs::shorten_url(url, task, cx));
            }
            Kind::UploadUrl => {
                let url = self.url_value(cx);
                cx.defer(move |cx| crate::upload_jobs::download_and_upload_file(url, task, cx));
            }
            Kind::Text => {
                let content = self.text.as_ref().map(|s| s.read(cx).value().to_string()).unwrap_or_default();
                if !content.is_empty() {
                    cx.defer(move |cx| crate::upload_jobs::upload_text(content, task, true, cx));
                }
            }
            Kind::Clipboard => match std::mem::replace(&mut self.clipboard, ClipboardContent::Empty) {
                ClipboardContent::Image(image, _) => cx.defer(move |cx| crate::upload_jobs::process_image_upload(image, task, cx)),
                ClipboardContent::Text(text) => cx.defer(move |cx| crate::upload_jobs::process_text_upload(text, task, cx)),
                ClipboardContent::Files(files) => cx.defer(move |cx| crate::upload_jobs::upload_files(files, task, cx)),
                ClipboardContent::Empty => {}
            },
        }
        close(window, cx);
    }

    fn header(&self, p: &Palette, cx: &App) -> impl IntoElement {
        let line_height = Theme::get(cx).line_height;
        let (icon_key, heading, subtitle): (&str, &str, Option<SharedString>) = match self.kind {
            Kind::ShortenUrl => (i::SHORT_LINK, tr(m::ShortenURLWindow_Heading), None),
            Kind::UploadUrl => (i::LINK, tr(m::URLUploadWindow_Heading), Some(tr(m::URLUploadWindow_Prompt).into())),
            Kind::Text => (i::FILE_TEXT, tr(u::TextUploadWindow_Text_upload), Some(tr(u::TextUploadWindow_Enter_or_paste_the_text_you_want_to_upload).into())),
            Kind::Clipboard => (i::CLIPBOARD, tr(m::ClipboardUploadWindow_ClipboardUpload), Some(self.clipboard_summary(cx).into())),
        };
        div()
            .flex_none()
            .bg(hsla(p.background_toolbar))
            .px(px(18.0))
            .py(px(12.0))
            .flex()
            .items_center()
            .gap(px(10.0))
            .child(div().size(px(40.0)).flex_none().rounded(px(6.0)).bg(hsla(p.background_panel)).flex().items_center().justify_center().child(icon(icon_key, 20.0, p.accent_icon)))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .child(div().h(line_box(19.0, line_height)).pt(px(1.0)).text_size(px(19.0)).text_color(hsla(p.accent_text)).child(heading))
                    .children(subtitle.map(|s| div().h(line_box(13.0, line_height)).text_color(hsla(p.text_secondary)).overflow_hidden().whitespace_nowrap().text_ellipsis().child(s))),
            )
    }

    fn clipboard_summary(&self, _cx: &App) -> String {
        match &self.clipboard {
            ClipboardContent::Image(image, _) => {
                tr(m::ClipboardUploadWindow_ImageSummary).replace("{0}", &image.width().to_string()).replace("{1}", &image.height().to_string())
            }
            ClipboardContent::Text(text) => tr(m::ClipboardUploadWindow_TextSummary).replace("{0}", &text.encode_utf16().count().to_string()),
            ClipboardContent::Files(files) => tr(m::ClipboardUploadWindow_FileSummary).replace("{0}", &files.len().to_string()),
            ClipboardContent::Empty => tr(m::ClipboardUploadWindow_Empty).to_string(),
        }
    }

    /// `Border.input-card` with the URL text box and its validation message.
    fn url_card(&self, p: &Palette, cx: &App) -> AnyElement {
        let Some(state) = &self.url else { return div().into_any_element() };
        let value = self.url_value(cx);
        let invalid = !value.is_empty() && !crate::upload_jobs::is_supported_url(&value);
        let (label, validation, placeholder) = if self.kind == Kind::ShortenUrl {
            (tr(m::ShortenURLWindow_URL), tr(m::ShortenURLWindow_Validation), "https://example.com/long-url")
        } else {
            (tr(m::URLUploadWindow_URL), tr(m::URLUploadWindow_Validation), "https://example.com/file")
        };
        let hover = hsla(p.control_background_hover);
        let line_height = Theme::get(cx).line_height;
        card(p)
            .p(px(12.0))
            .flex()
            .flex_col()
            .gap(px(6.0))
            .child(div().h(line_box(13.0, line_height)).child(label))
            .child(
                content_text(div())
                    .h(px(32.0))
                    .px(px(8.0))
                    .flex()
                    .items_center()
                    .rounded(px(4.0))
                    .border_1()
                    .border_color(hsla(p.border))
                    .bg(hsla(p.control_background))
                    .hover(move |s| s.bg(hover))
                    .font_weight(FontWeight::NORMAL)
                    .child(div().flex_1().relative().child(input(state)).children(watermark(state, placeholder, 0.0, cx))),
            )
            .when(invalid, |d| d.child(div().h(line_box(12.0, line_height)).text_size(px(12.0)).font_weight(FontWeight::NORMAL).text_color(hsla(error_text(p))).child(validation)))
            .into_any_element()
    }

    /// The text box filling `Border.editor-card` (`TextBox` padding 12, its template border inside the card's).
    fn text_card(&self, readonly: bool, p: &Palette) -> AnyElement {
        let Some(state) = &self.text else { return div().into_any_element() };
        let hover = hsla(p.control_background_hover);
        card(p)
            .flex_1()
            .min_h_0()
            .flex()
            .child(
                content_text(div())
                    .flex_1()
                    .min_w_0()
                    .rounded(px(4.0))
                    .border_1()
                    .border_color(hsla(p.border))
                    .bg(hsla(p.control_background))
                    .hover(move |s| s.bg(hover))
                    // `TextBox` padding 12, less the textarea's own editor padding of 10,8.
                    .px(px(2.0))
                    .py(px(4.0))
                    .font_weight(FontWeight::NORMAL)
                    .child(Textarea::new(state).appearance(false).readonly(readonly).h_full()),
            )
            .into_any_element()
    }

    /// `Border.preview-card`: the image on a checkered surface, the text, the file list or the empty message.
    fn clipboard_card(&self, p: &Palette) -> AnyElement {
        match &self.clipboard {
            ClipboardContent::Image(_, render) => card(p)
                .flex_1()
                .min_h_0()
                .child(
                    div()
                        .absolute()
                        .inset_0()
                        .rounded(px(5.0))
                        .overflow_hidden()
                        .child(checkered(p.checker_base, p.checker_alt))
                        .child(div().absolute().inset(px(10.0)).child(img(ImageSource::Render(render.clone())).size_full().object_fit(ObjectFit::Contain))),
                )
                .into_any_element(),
            ClipboardContent::Text(_) => self.text_card(true, p),
            ClipboardContent::Files(files) => card(p)
                .flex_1()
                .min_h_0()
                .child(
                    div()
                        .id("clipboard-files")
                        .size_full()
                        .p(px(6.0))
                        .overflow_y_scroll()
                        .font_weight(FontWeight::NORMAL)
                        .children(files.iter().map(|f| div().px(px(12.0)).py(px(9.0)).whitespace_nowrap().overflow_hidden().text_ellipsis().child(f.to_string_lossy().into_owned()))),
                )
                .into_any_element(),
            ClipboardContent::Empty => card(p)
                .flex_1()
                .min_h_0()
                .flex()
                .items_center()
                .justify_center()
                .p(px(24.0))
                .child(div().text_center().text_color(hsla(p.text_secondary)).child(tr(m::ClipboardUploadWindow_Empty)))
                .into_any_element(),
        }
    }

    fn footer(&self, p: &Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let (cancel, action, min_width) = match self.kind {
            Kind::ShortenUrl => (tr(m::ShortenURLWindow_Cancel), tr(m::ShortenURLWindow_Shorten), 96.0),
            Kind::UploadUrl => (tr(m::URLUploadWindow_Cancel), tr(m::URLUploadWindow_Upload), 96.0),
            Kind::Text => (tr(u::TextUploadWindow_Cancel), tr(u::TextUploadWindow_Upload), 96.0),
            Kind::Clipboard => (tr(m::ClipboardUploadWindow_Cancel), tr(m::ClipboardUploadWindow_Upload), 92.0),
        };
        let enabled = self.can_submit(cx);
        let left: Option<AnyElement> = match self.kind {
            Kind::Text => {
                let length = self.text.as_ref().map(|s| s.read(cx).value().encode_utf16().count()).unwrap_or(0);
                let format = if length == 1 { tr(u::TextUploadWindow_Character_count_singular) } else { tr(u::TextUploadWindow_Character_count_plural) };
                let count = format.replace("{0:N0}", &sharex_core::locale::number(length as i64));
                Some(div().text_color(hsla(p.text_secondary)).child(count).into_any_element())
            }
            Kind::Clipboard if self.show_dont_show_again => {
                let entity = cx.entity().downgrade();
                Some(
                    check_box("dont-show-again", tr(m::ClipboardUploadWindow_DontShowAgain), self.dont_show_again, true, p, move |checked, _, cx| {
                        let _ = entity.update(cx, |v, cx| {
                            v.dont_show_again = checked;
                            cx.notify();
                        });
                    })
                    .font_weight(FontWeight::NORMAL)
                    .into_any_element(),
                )
            }
            _ => None,
        };
        div()
            .flex_none()
            .px(px(18.0))
            .pb(px(18.0))
            .flex()
            .items_center()
            .gap(px(7.0))
            .child(div().flex_1().min_w_0().children(left))
            .child(content_text(dialog_button("cancel", cancel, min_width, false, true, p)).on_click(|_, window, cx| close(window, cx)))
            .child(content_text(dialog_button("action", action, min_width, true, enabled, p)).when(enabled, |b| b.on_click(cx.listener(|this, _, window, cx| this.submit(window, cx)))))
    }
}

/// The height of a one-line `TextBlock`: Avalonia rounds the line height up to whole pixels.
fn line_box(font_size: f32, line_height: f32) -> gpui::Pixels {
    px((font_size * line_height).ceil())
}

/// Closes a dialog window after the current event.
fn close(window: &mut Window, cx: &mut App) {
    let handle = window.window_handle();
    cx.defer(move |cx| {
        let _ = handle.update(cx, |_, window, _| window.remove_window());
    });
}

/// `SystemControlErrorTextForegroundBrush` of the Fluent theme.
fn error_text(p: &Palette) -> Rgba8 {
    if p.is_dark() { Rgba8::rgb(0xFF99A4) } else { Rgba8::rgb(0xC50500) }
}

/// The card around the dialog content (`Border.input-card` and its siblings): margin 18,14, `Background.Panel`,
/// 1px border, radius 6.
fn card(p: &Palette) -> gpui::Div {
    div().relative().mx(px(18.0)).my(px(14.0)).bg(hsla(p.background_panel)).border_1().border_color(hsla(p.border)).rounded(px(6.0))
}

/// `Button.compact`: at least `min_width` wide, padding 14,5, 40px tall like ShareX's buttons; the primary one is
/// filled with the accent.
fn dialog_button(id: &'static str, label: &'static str, min_width: f32, primary: bool, enabled: bool, p: &Palette) -> gpui::Stateful<gpui::Div> {
    let fg = if !enabled && !primary { disabled_foreground(p) } else if primary { p.accent_foreground } else { p.text };
    // `Button.primary`: the accent with `Accent.Border`; disabled, the normal control background at 35%.
    let accent = primary && enabled;
    button_frame(id, p, accent, !enabled)
        .when(accent, |b| b.border_color(hsla(p.accent_border)))
        .min_w(px(min_width))
        .h(px(40.0))
        .px(px(14.0))
        .flex()
        .items_center()
        .justify_center()
        .font_weight(FontWeight::NORMAL)
        .text_color(hsla(fg))
        .child(label)
}

impl Render for UploadDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::get(cx);
        let (p, font_family, line_height) = (theme.palette.clone(), theme.font_family, theme.line_height);
        let body = match self.kind {
            Kind::ShortenUrl | Kind::UploadUrl => self.url_card(&p, cx),
            Kind::Text => self.text_card(false, &p),
            Kind::Clipboard => self.clipboard_card(&p),
        };
        let fits_content = matches!(self.kind, Kind::ShortenUrl | Kind::UploadUrl);
        let content = div()
            .relative()
            .flex()
            .flex_col()
            .when(!fits_content, |d| d.size_full())
            .child(self.header(&p, cx))
            .child(body)
            .child(self.footer(&p, cx))
            .when(fits_content, |d| d.child(sharex_ui::dialog::size_to_content()));
        let _ = window;
        div()
            .id("upload-dialog")
            .track_focus(&self.focus)
            .size_full()
            .font_family(font_family)
            .text_size(px(13.0))
            .line_height(gpui::relative(line_height))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(hsla(p.text))
            .bg(hsla(p.background_main))
            .on_key_down(cx.listener(|this, e: &KeyDownEvent, window, cx| match e.keystroke.key.as_str() {
                "escape" => close(window, cx),
                // `IsDefault` on the action button (the text upload window has none: Enter is a new line).
                "enter" if this.kind == Kind::Clipboard => this.submit(window, cx),
                _ => {}
            }))
            .child(content)
    }
}
