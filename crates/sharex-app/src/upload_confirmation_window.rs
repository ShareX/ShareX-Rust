//! The two upload confirmations (`ShareX/Presentation/UploadConfirmation`): the Upload files window
//! (`MultiUploadConfirmationWindow`), which `UploadManager.IsUploadConfirmed` opens before more than 10 files are
//! uploaded while `ShowMultiUploadWarning` is on, and the Large file upload window (`LargeFileUploadWarningWindow`),
//! which `WorkerTask.DoUploadJob` opens before a task uploads more than `ShowLargeFileSizeWarning` MB.
//!
//! Both are the same window: 440 wide, sized to their content, not resizable, on top, off the taskbar, centred on the
//! screen and activated. A card holds the 32px icon (files in the accent colour, or a warning in the cancel colour),
//! the 15px message and the "Don't show this message again." check box; below it, on the right, the primary button
//! (Upload or Continue, Enter) and Cancel (Escape). Closing the window with its close button answers Cancel. Each
//! caller waits for the answer without blocking the app: the reference pushes a dispatcher frame or blocks the task's
//! worker thread, here the caller awaits [`ask`].

use sharex_ui::border::ScaledBorder;
use sharex_ui::fonts::TextFont as _;
use gpui::{
    div, prelude::FluentBuilder, px, AnyWindowHandle, App, AppContext, Context, DisplayId, FocusHandle, FontWeight, Global, InteractiveElement,
    IntoElement, KeyDownEvent, ParentElement, Render, SharedString, StatefulInteractiveElement, Styled, Window, WindowBounds,
};
use sharex_icons::app as i;
use sharex_l10n::{main as m, tr};
use sharex_ui::controls::ButtonContent;
use sharex_ui::size_to_content::{fit_window, measure, Fit, Placement};
use sharex_ui::{hsla, icon, Theme};
use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::rc::Rc;

/// Which confirmation to ask.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// `MultiUploadConfirmationWindow(fileCount)`.
    MultiUpload(usize),
    /// `LargeFileUploadWarningWindow`.
    LargeFile,
}

/// How the window closed (`MultiUploadConfirmationResult`, `LargeFileUploadWarningResult`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Answer {
    /// Upload or Continue was clicked (`IsConfirmed`, `ShouldContinue`).
    pub confirmed: bool,
    /// "Don't show this message again." was checked, whichever button closed the window.
    pub dont_show_again: bool,
}

/// The texts of a window.
struct Texts {
    title: String,
    message: String,
    dont_show_again: &'static str,
    confirm: &'static str,
    cancel: &'static str,
}

impl Kind {
    fn texts(self) -> Texts {
        match self {
            Kind::MultiUpload(count) => Texts {
                title: tr(m::MultiUploadConfirmationWindow_Title).to_string(),
                message: tr(m::MultiUploadConfirmationWindow_Message).replace("{0}", &count.to_string()),
                dont_show_again: tr(m::MultiUploadConfirmationWindow_DontShowAgain),
                confirm: tr(m::MultiUploadConfirmationWindow_Upload),
                cancel: tr(m::MultiUploadConfirmationWindow_Cancel),
            },
            Kind::LargeFile => Texts {
                title: tr(m::LargeFileUploadWarningWindow_Title).to_string(),
                message: tr(m::LargeFileUploadWarningWindow_Message).to_string(),
                dont_show_again: tr(m::LargeFileUploadWarningWindow_DontShowAgain),
                confirm: tr(m::LargeFileUploadWarningWindow_Continue),
                cancel: tr(m::LargeFileUploadWarningWindow_Cancel),
            },
        }
    }
}

/// `ShowLargeFileSizeWarning` in bytes: megabytes of 1024 × 1024 with `BinaryUnits`, else of 1000 × 1000; `None`
/// when the warning is off (0 or less).
pub fn large_file_limit(megabytes: i32, binary_units: bool) -> Option<u64> {
    let mb = u64::try_from(megabytes).ok().filter(|mb| *mb > 0)?;
    Some(if binary_units { mb * 1024 * 1024 } else { mb * 1000 * 1000 })
}

/// Whether more than 10 files need the Upload files window first (`files.Length <= 10 || IsUploadConfirmed`).
pub fn needs_multi_upload_confirmation(count: usize, show_multi_upload_warning: bool) -> bool {
    count > 10 && show_multi_upload_warning
}

/// Pure FIFO queue ensuring at most one confirmation window opens at a time.
struct FifoQueue<T> {
    active: bool,
    pending: VecDeque<T>,
}

impl<T> Default for FifoQueue<T> {
    fn default() -> Self {
        Self { active: false, pending: VecDeque::new() }
    }
}

impl<T> FifoQueue<T> {
    fn enqueue(&mut self, item: T) -> Option<T> {
        if !self.active {
            self.active = true;
            Some(item)
        } else {
            self.pending.push_back(item);
            None
        }
    }

    fn finish_current(&mut self) -> Option<T> {
        if let Some(next) = self.pending.pop_front() {
            self.active = true;
            Some(next)
        } else {
            self.active = false;
            None
        }
    }
}

struct PendingPrompt {
    kind: Kind,
    owner: Option<AnyWindowHandle>,
    reply: async_channel::Sender<Answer>,
}

#[derive(Default)]
struct ConfirmationQueueGlobal(FifoQueue<PendingPrompt>);

impl Global for ConfirmationQueueGlobal {}

struct OwnerInfo {
    platform: Option<sharex_ui::native::Owner>,
    rect: Option<(i32, i32, i32, i32)>,
    display: Option<DisplayId>,
}

fn resolve_owner(owner: Option<AnyWindowHandle>, cx: &mut App) -> Option<OwnerInfo> {
    let handle = owner?;
    handle
        .update(cx, |_, window, cx| OwnerInfo {
            platform: sharex_ui::native::owner(window),
            rect: sharex_ui::native::placed_window_rect(window),
            display: window.display(cx).map(|d| d.id()),
        })
        .ok()
}

fn placement_for_owner(owner: Option<&OwnerInfo>) -> Placement {
    match owner {
        Some(info) => Placement::CenterOwner(info.rect),
        None => Placement::CenterScreen,
    }
}

fn finish_queued_prompt(cx: &mut App) {
    if !cx.has_global::<ConfirmationQueueGlobal>() {
        return;
    }
    let next = cx.global_mut::<ConfirmationQueueGlobal>().0.finish_current();
    if let Some(prompt) = next {
        cx.defer(move |cx| open_prompt(prompt, cx));
    }
}

fn open_prompt(prompt: PendingPrompt, cx: &mut App) {
    let PendingPrompt { kind, owner, reply } = prompt;
    let owner_info = resolve_owner(owner, cx);
    let placement = placement_for_owner(owner_info.as_ref());
    let display = owner_info.as_ref().and_then(|o| o.display);
    let owner_rect = owner_info.as_ref().and_then(|o| o.rect);
    let owner_platform = owner_info.map(|o| o.platform);
    let texts = kind.texts();
    // `Width="440"`, `SizeToContent="Height"`, `CanResize="False"`, `CenterScreen` or `CenterOwner`; the height
    // follows the content.
    let bounds = sharex_ui::window_place::centered_on_owner(owner_rect, display, gpui::size(px(440.0), px(170.0)), cx);
    let title = SharedString::from(texts.title.clone());
    let options = gpui::WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        titlebar: Some(gpui::TitlebarOptions { title: Some(title.clone()), appears_transparent: false, traffic_light_position: None }),
        is_resizable: false,
        display_id: display,
        app_id: Some("ShareX".into()),
        ..Default::default()
    };
    let for_window = reply.clone();
    let opened = cx.open_window(options, move |window, cx| {
        window.set_window_title(&title);
        // `ShowInTaskbar="False"` (Windows; a window without an owner needs a hidden one), `Topmost="True"`, and
        // `Activate()` when it opens.
        match owner_platform {
            Some(Some(platform)) => sharex_ui::native::set_owner(window, platform),
            Some(None) => {}
            None => {
                if let Some(hidden) = sharex_ui::native::hidden_owner() {
                    sharex_ui::native::set_owner(window, hidden);
                }
            }
        }
        sharex_ui::native::hide_from_taskbar(sharex_ui::native::native_handle(window));
        crate::platform::set_topmost(window, true);
        window.activate_window();
        let view = cx.new(|cx| UploadConfirmationWindow::new(kind, placement, for_window, window, cx));
        let weak = view.downgrade();
        window.on_window_should_close(cx, move |_, cx| {
            let _ = weak.update(cx, |v, cx| v.reply(false, cx));
            true
        });
        view
    });
    if let Err(e) = opened {
        log::error!("opening the upload confirmation window failed: {e:#}");
        let _ = reply.try_send(Answer::default());
        finish_queued_prompt(cx);
    }
}

/// Opens the window (`…WindowIntegration.Show`) with no owner window. The receiver gets the answer once the window
/// closes, however it closes; a window that can't open answers Cancel. Concurrent requests are serialized FIFO.
pub fn ask(kind: Kind, cx: &mut App) -> async_channel::Receiver<Answer> {
    ask_over(kind, None, cx)
}

/// Opens the confirmation window centered over `owner` when `Some` and still open, falling back to screen-centered
/// with a hidden owner otherwise. Concurrent confirmation requests are serialized FIFO.
pub fn ask_over(kind: Kind, owner: Option<AnyWindowHandle>, cx: &mut App) -> async_channel::Receiver<Answer> {
    let (reply, answer) = async_channel::bounded(1);
    if !cx.has_global::<ConfirmationQueueGlobal>() {
        cx.set_global(ConfirmationQueueGlobal::default());
    }
    let next = cx.global_mut::<ConfirmationQueueGlobal>().0.enqueue(PendingPrompt { kind, owner, reply });
    if let Some(prompt) = next {
        cx.defer(move |cx| open_prompt(prompt, cx));
    }
    answer
}

pub struct UploadConfirmationWindow {
    kind: Kind,
    placement: Placement,
    texts: Texts,
    dont_show_again: bool,
    /// Until the window is answered.
    reply: Option<async_channel::Sender<Answer>>,
    focus: FocusHandle,
    fit: Rc<RefCell<Fit>>,
    height: Rc<Cell<f32>>,
}

impl UploadConfirmationWindow {
    fn new(kind: Kind, placement: Placement, reply: async_channel::Sender<Answer>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        // Gone without an answer (ShareX quits): Cancel.
        cx.on_release(|v: &mut Self, cx| v.reply(false, cx)).detach();
        let focus = sharex_ui::focus::initial_focus(window, cx);
        Self { kind, placement, texts: kind.texts(), dont_show_again: false, reply: Some(reply), focus, fit: Rc::default(), height: Rc::default() }
    }

    /// Hands the answer to the caller that waits, once, and advances any queued confirmation prompt.
    fn reply(&mut self, confirmed: bool, cx: &mut App) {
        if let Some(reply) = self.reply.take() {
            let _ = reply.try_send(Answer { confirmed, dont_show_again: self.dont_show_again });
            finish_queued_prompt(cx);
        }
    }

    fn close(&mut self, confirmed: bool, window: &mut Window, cx: &mut App) {
        self.reply(confirmed, cx);
        window.remove_window();
    }

    fn on_key_down(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        match e.keystroke.key.as_str() {
            // `IsDefault="True"` on the primary button, `IsCancel="True"` on Cancel.
            "enter" => {
                self.close(true, window, cx);
                cx.stop_propagation();
            }
            "escape" => {
                self.close(false, window, cx);
                cx.stop_propagation();
            }
            _ => {}
        }
    }
}

/// A `Button.compact` (`MinWidth="96"`, padding 14,5). Its `MinHeight="32"` loses to ShareX's own button height of 40,
/// as measured on the reference.
fn compact(id: &'static str, label: &'static str, primary: bool, p: &sharex_theme::Palette) -> gpui::Stateful<gpui::Div> {
    let content = if primary { ButtonContent::Primary } else { ButtonContent::Text };
    sharex_ui::a11y::name(sharex_ui::dialog::button_for(id, content, true, p), label)
        .min_w(px(96.0))
        .px(px(14.0))
        .py(px(5.0))
        .child(label)
}

impl Render for UploadConfirmationWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        sharex_ui::border::set_scale(window);
        let theme = Theme::get(cx).clone();
        let p = theme.palette.clone();
        let lh = theme.line_height;
        // `AppIcons.Files` in `Accent.Icon`, or `AppIcons.Warning` in `TaskMode.Cancel.Border`.
        let (glyph, color) = match self.kind {
            Kind::MultiUpload(_) => (i::FILES, p.accent_icon),
            Kind::LargeFile => (i::WARNING, p.task_cancel_border),
        };
        let this = cx.entity().downgrade();
        let checked = self.dont_show_again;

        // `Border.message-group`: the icon beside the message and the check box (row spacing 14, column spacing 16).
        let card = div()
            .p(px(14.0))
            .bg(hsla(p.background_panel))
            .scaled_border(1.0)
            .border_color(hsla(p.border))
            .rounded(px(8.0))
            .flex()
            .gap(px(16.0))
            .child(div().flex_none().child(icon(glyph, 32.0, color)))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(14.0))
                    // The message's row is as tall as its text.
                    .child(sharex_ui::size_to_content::text_block(15.0, lh).font_weight(FontWeight::NORMAL).child(self.texts.message.clone()))
                    .child(sharex_ui::form::check_box("dont-show-again", self.texts.dont_show_again, checked, true, &p, move |on, _, cx| {
                        let _ = this.update(cx, |v, cx| {
                            v.dont_show_again = on;
                            cx.notify();
                        });
                    })
                    // A plain `CheckBox` in a grid row: 32 high, without the settings rows' 1px margin.
                    .my(px(0.0))),
            );

        let buttons = div()
            .flex()
            .justify_end()
            .gap(px(7.0))
            .child(compact("confirm", self.texts.confirm, true, &p).on_click(cx.listener(|this, _, window, cx| this.close(true, window, cx))))
            .child(compact("cancel", self.texts.cancel, false, &p).on_click(cx.listener(|this, _, window, cx| this.close(false, window, cx))));

        let height = self.height.clone();
        let fit = self.fit.clone();
        let placement = self.placement;
        div()
            .id("upload-confirmation-window")
            .track_focus(&self.focus)
            .map(sharex_ui::focus::tab_navigation)
            .on_key_down(cx.listener(Self::on_key_down))
            .size_full()
            .text_font(theme.font_family)
            .text_size(px(13.0))
            .line_height(gpui::relative(lh))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(hsla(p.text))
            .bg(hsla(p.background_main))
            .child(
                div()
                    .relative()
                    .p(px(18.0))
                    .flex()
                    .flex_col()
                    .gap(px(12.0))
                    .child(measure(self.height.clone()))
                    .child(card)
                    .child(buttons)
                    .child(
                        gpui::canvas(
                            move |_, window, _| {
                                let h = height.get();
                                let fit = fit.clone();
                                if h > 0.0 && fit.borrow().needs(h, window) {
                                    window.on_next_frame(move |window, cx| fit_window(&fit, h, placement, window, cx));
                                }
                            },
                            |_, _, _, _| {},
                        )
                        .absolute()
                        .inset_0(),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_large_file_limit_follows_the_units() {
        assert_eq!(large_file_limit(100, false), Some(100_000_000));
        assert_eq!(large_file_limit(100, true), Some(104_857_600));
        // 0 turns the warning off; a negative value too.
        assert_eq!(large_file_limit(0, true), None);
        assert_eq!(large_file_limit(-5, false), None);
    }

    #[test]
    fn only_more_than_ten_files_ask() {
        assert!(!needs_multi_upload_confirmation(10, true));
        assert!(needs_multi_upload_confirmation(11, true));
        assert!(!needs_multi_upload_confirmation(11, false));
    }

    #[test]
    fn the_message_names_the_file_count() {
        let texts = Kind::MultiUpload(12).texts();
        assert!(texts.message.contains("12"), "{}", texts.message);
        assert!(!texts.message.contains("{0}"));
        assert_eq!(Kind::LargeFile.texts().confirm, tr(m::LargeFileUploadWarningWindow_Continue));
    }

    #[test]
    fn fifo_queue_serializes_concurrent_confirmations() {
        let mut queue = FifoQueue::default();
        assert_eq!(queue.enqueue((Kind::MultiUpload(12), Some("main"))), Some((Kind::MultiUpload(12), Some("main"))));
        assert_eq!(queue.enqueue((Kind::LargeFile, Some("drop_target"))), None);
        assert_eq!(queue.enqueue((Kind::MultiUpload(15), None)), None);

        assert_eq!(queue.finish_current(), Some((Kind::LargeFile, Some("drop_target"))));
        assert_eq!(queue.finish_current(), Some((Kind::MultiUpload(15), None)));
        assert_eq!(queue.finish_current(), None);
        assert_eq!(queue.enqueue((Kind::LargeFile, None)), Some((Kind::LargeFile, None)));
    }

    #[test]
    fn placement_uses_owner_when_present_else_center_screen() {
        let with_rect = OwnerInfo { platform: None, rect: Some((100, 50, 800, 600)), display: None };
        assert!(matches!(placement_for_owner(Some(&with_rect)), Placement::CenterOwner(Some((100, 50, 800, 600)))));

        let without_rect = OwnerInfo { platform: None, rect: None, display: None };
        assert!(matches!(placement_for_owner(Some(&without_rect)), Placement::CenterOwner(None)));
        assert!(matches!(placement_for_owner(None), Placement::CenterScreen));
    }
}
