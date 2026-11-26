//! ShareX's message box (`ShareX.AvaloniaUI.MessageBox`, `MessageBoxWindow.axaml`) for messages that come before
//! any other window, like the personal folder errors at startup: width 480 with the height of the text, a 48px icon
//! tile beside the message, and the buttons on a toolbar strip below. Only the OK button and the error icon are
//! needed so far.

use gpui::{
    App, AppContext, Bounds, Context, FocusHandle, FontWeight, InteractiveElement, IntoElement,
    KeyDownEvent, ParentElement, Render, SharedString, StatefulInteractiveElement, Styled,
    TitlebarOptions, Window, WindowBounds, WindowOptions, div, prelude::FluentBuilder, px, size,
};
use sharex_icons::app as i;
use sharex_l10n::{avalonia as a, tr};
use sharex_theme::Rgba8;
use sharex_ui::controls::button_frame;
use sharex_ui::{Theme, content_text, dialog, hsla, icon};

/// `MessageBoxWindow.ErrorColor`.
const ERROR_COLOR: Rgba8 = Rgba8 {
    r: 0xEF,
    g: 0x44,
    b: 0x44,
    a: 0xFF,
};

type OnClosed = Box<dyn FnOnce(&mut App)>;

/// `MessageBox.Show(text, caption, MessageBoxButtons.OK, MessageBoxIcon.Error)` with no owner window: centered on
/// the screen. `on_closed` runs once when the box closes, however it is closed, or at once when it cannot open, so
/// whatever waits on it (the rest of the startup) always goes on.
pub fn show_error(
    text: String,
    caption: String,
    on_closed: impl FnOnce(&mut App) + 'static,
    cx: &mut App,
) {
    let on_closed: OnClosed = Box::new(on_closed);
    // `Width="480"`; the height is a first guess that `dialog::size_to_content` corrects after the first layout.
    let bounds = Bounds::centered(None, size(px(480.0), px(240.0)), cx);
    let title = SharedString::from(caption);
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        titlebar: Some(TitlebarOptions {
            title: Some(title.clone()),
            appears_transparent: false,
            traffic_light_position: None,
        }),
        is_resizable: false,
        is_minimizable: false,
        app_id: Some("ShareX".into()),
        ..Default::default()
    };
    let pending = std::rc::Rc::new(std::cell::RefCell::new(Some(on_closed)));
    let for_window = pending.clone();
    let opened = cx.open_window(options, move |window, cx| {
        window.set_window_title(&title);
        let view =
            cx.new(|cx| MessageBoxWindow::new(text, for_window.borrow_mut().take(), window, cx));
        // With no owner the C# box is centered on the screen and `Topmost`, so nothing hides it while startup waits.
        crate::platform::set_topmost(window, true);
        window.activate_window();
        view
    });
    if let Err(e) = opened {
        log::error!("opening the message box failed: {e:#}");
        if let Some(f) = pending.borrow_mut().take() {
            f(cx);
        }
    }
}

struct MessageBoxWindow {
    text: SharedString,
    focus: FocusHandle,
}

impl MessageBoxWindow {
    fn new(
        text: String,
        on_closed: Option<OnClosed>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        // The view goes when its window closes, by the OK button, Enter, Escape or the title bar. What waits on the
        // box runs after the window is gone, so it can open the next one.
        let mut on_closed = on_closed;
        cx.on_release(move |_, cx| {
            if let Some(f) = on_closed.take() {
                cx.defer(f);
            }
        })
        .detach();
        Self {
            text: text.into(),
            focus: sharex_ui::focus::initial_focus(window, cx),
        }
    }
}

/// The errors `PersonalPathManager.Initialize` shows, one message box after the other, then `then`.
pub fn show_startup_errors(
    errors: Vec<sharex_core::paths::StartupError>,
    then: impl FnOnce(&mut App) + 'static,
    cx: &mut App,
) {
    let mut errors = std::collections::VecDeque::from(errors);
    let Some(error) = errors.pop_front() else {
        then(cx);
        return;
    };
    show_error(
        error.message(),
        error.caption(),
        move |cx| show_startup_errors(errors.into(), then, cx),
        cx,
    );
}

/// Closes the window after the current event.
fn close(window: &mut Window, cx: &mut App) {
    let handle = window.window_handle();
    cx.defer(move |cx| {
        let _ = handle.update(cx, |_, window, _| window.remove_window());
    });
}

impl Render for MessageBoxWindow {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::get(cx);
        let (p, font_family, line_height) =
            (theme.palette.clone(), theme.font_family, theme.line_height);
        let ok = tr(a::MessageBox_OK);
        div()
            .id("message-box")
            .track_focus(&self.focus)
            .map(sharex_ui::focus::tab_navigation)
            .size_full()
            .font_family(font_family)
            .line_height(gpui::relative(line_height))
            .text_color(hsla(p.text))
            .bg(hsla(p.background_main))
            // OK is the default button (`IsDefault`) and the cancel button (`IsCancel`) of an OK-only box.
            .on_key_down(cx.listener(|_, e: &KeyDownEvent, window, cx| {
                if matches!(e.keystroke.key.as_str(), "enter" | "escape") {
                    close(window, cx);
                }
            }))
            .child(
                div()
                    .relative()
                    .flex()
                    .flex_col()
                    .child(
                        // `ScrollViewer MaxHeight="420"` around `Margin="22,22,22,20"`, `ColumnSpacing="16"`.
                        div()
                            .id("message-box-scroll")
                            .max_h(px(420.0))
                            .overflow_y_scroll()
                            .child(
                                div()
                                    .pt(px(22.0))
                                    .px(px(22.0))
                                    .pb(px(20.0))
                                    .flex()
                                    .gap(px(16.0))
                                    .child(
                                        div()
                                            .flex_none()
                                            .size(px(48.0))
                                            .rounded(px(8.0))
                                            .bg(hsla(p.background_panel))
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .child(icon(i::CIRCLE_X, 24.0, ERROR_COLOR)),
                                    )
                                    .child(
                                        // `FontSize="14"`, wrapped, vertically centered beside the icon. A `Text` node for
                                        // screen readers, as the C# `MessageText` is.
                                        content_text(div().id("message-text").role(gpui::Role::Label).aria_value(self.text.clone()))
                                            .flex_1()
                                            .min_w_0()
                                            .self_center()
                                            .text_size(px(14.0))
                                            .font_weight(FontWeight::NORMAL)
                                            .whitespace_normal()
                                            .child(self.text.clone()),
                                    ),
                            ),
                    )
                    .child(
                        // The button strip: `Padding="14,12"`, `Background.Toolbar`, a 1px top border.
                        div()
                            .px(px(14.0))
                            .py(px(12.0))
                            .bg(hsla(p.background_toolbar))
                            .border_t_1()
                            .border_color(hsla(p.border))
                            .flex()
                            .justify_end()
                            .child(
                                // `MinWidth="88"`, `Height="36"`, the default button `active`.
                                content_text(sharex_ui::a11y::name(button_frame("message-box-ok", &p, true, false), ok))
                                    .min_w(px(88.0))
                                    .h(px(36.0))
                                    .px(px(10.0))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .text_size(px(13.0))
                                    .font_weight(FontWeight::NORMAL)
                                    .text_color(hsla(p.accent_foreground))
                                    .child(ok)
                                    .on_click(cx.listener(|_, _, window, cx| close(window, cx))),
                            ),
                    )
                    .child(dialog::size_to_content()),
            )
    }
}
