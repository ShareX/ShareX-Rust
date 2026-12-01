//! The Print window (`ShareX.HelpersLib/Presentation/Print/PrintWindow.axaml`, `PrintWindowIntegration`) and its
//! preview (`PrintPreviewWindow`).
//!
//! The Print window: a heading band with the printer tile, then a panel with the margin (a number box, 0 to 1000) and
//! the four placement options ("Allow image to enlarge" and "Center image position" only with "Auto scale image"),
//! and Preview, Print ("Print..." when the system's print dialog follows) and Cancel. 470 wide, sized to its content,
//! not resizable, centred. Each change is stored at once (the reference edits the settings object itself). Print
//! closes the window and prints; Enter prints, Escape cancels.
//!
//! The preview: the page as it will print (on the default printer's sheet, or 8.5 x 11 inches without a printer) on a
//! dim gray background, under a row with the page arrows, the page number, Print and Close. 850 by 900, at least 400
//! by 300.

use crate::print::{render_image_page, PrintSettings};
use crate::state::AppState;
use gpui::component::input::{Input, InputEvent, InputState};
use gpui::{
    canvas, div, prelude::FluentBuilder, Focusable, px, size, App, AppContext, Bounds, ClickEvent, Context, Corners, Entity, FocusHandle, FontWeight,
    InteractiveElement, IntoElement, KeyDownEvent, ParentElement, Pixels, Render, RenderImage, ScrollEvent, SharedString,
    StatefulInteractiveElement, Styled, Subscription, Window,
};
use image::RgbaImage;
use sharex_icons::app as i;
use sharex_l10n::{helpers as h, tr};
use sharex_theme::{Palette, Rgba8};
use sharex_ui::controls::{disabled_foreground, ButtonContent};
use sharex_ui::size_to_content::{fit_window, measure, Fit, Placement};
use sharex_ui::{hsla, icon, Theme};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;

const MIN_MARGIN: i32 = 0;
const MAX_MARGIN: i32 = 1000;

/// A margin typed in the box: a whole number from 0 to 1000, or nothing (the last value stays).
pub fn parse_margin(text: &str) -> Option<i32> {
    let value = text.trim().parse::<f64>().ok()?;
    (value.is_finite() && (f64::from(MIN_MARGIN)..=f64::from(MAX_MARGIN)).contains(&value)).then_some(value as i32)
}

/// `PrintWindowIntegration.Show`: the Print window for `image`; with `preview_only` its Print button is off.
pub fn show(image: Arc<RgbaImage>, settings: PrintSettings, preview_only: bool, cx: &mut App) {
    let bounds = sharex_ui::window_place::centered(None, size(px(470.0), px(330.0)), cx);
    let title = SharedString::from(tr(h::PrintWindow_Title));
    let options = gpui::WindowOptions {
        window_bounds: Some(gpui::WindowBounds::Windowed(bounds)),
        titlebar: Some(gpui::TitlebarOptions { title: Some(title.clone()), appears_transparent: false, traffic_light_position: None }),
        is_resizable: false,
        app_id: Some("ShareX".into()),
        ..Default::default()
    };
    let opened = cx.open_window(options, move |window, cx| {
        window.set_window_title(&title);
        window.activate_window();
        cx.new(|cx| PrintWindow::new(image, settings, preview_only, window, cx))
    });
    if let Err(e) = opened {
        log::error!("opening the Print window failed: {e:#}");
    }
}

pub struct PrintWindow {
    image: Arc<RgbaImage>,
    settings: PrintSettings,
    preview_only: bool,
    /// The print dialog is open.
    printing: bool,
    margin: Entity<InputState>,
    focus: FocusHandle,
    fit: Rc<RefCell<Fit>>,
    height: Rc<Cell<f32>>,
    _subscription: Subscription,
}

impl PrintWindow {
    fn new(image: Arc<RgbaImage>, settings: PrintSettings, preview_only: bool, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let margin = cx.new(|cx| InputState::new(window, cx).default_value(settings.margin.to_string()));
        let subscription = cx.subscribe_in(&margin, window, |this: &mut Self, input, e: &InputEvent, window, cx| match e {
            // `OnMarginChanged`: a valid number takes effect as it is typed.
            InputEvent::Change => {
                if let Some(v) = parse_margin(&input.read(cx).value()) {
                    this.settings.margin = v;
                    this.store(cx);
                }
            }
            InputEvent::PressEnter { .. } | InputEvent::Blur => {
                let value = this.settings.margin.to_string();
                if input.read(cx).value() != value.as_str() {
                    input.update(cx, |s, cx| s.set_value(value, window, cx));
                }
            }
            _ => {}
        });
        Self { image, settings, preview_only, printing: false, margin, focus: sharex_ui::focus::initial_focus(window, cx), fit: Rc::default(), height: Rc::default(), _subscription: subscription }
    }

    fn store(&self, cx: &mut App) {
        self.settings.store_options(&mut AppState::get_mut(cx).config);
    }

    fn step_margin(&mut self, delta: i32, window: &mut Window, cx: &mut Context<Self>) {
        let v = (self.settings.margin + delta).clamp(MIN_MARGIN, MAX_MARGIN);
        self.settings.margin = v;
        self.margin.update(cx, |s, cx| s.set_value(v.to_string(), window, cx));
        self.store(cx);
        cx.notify();
    }

    /// `OnPrintClick`: the window takes no input while the print dialog it owns is open (`RunNativeDialog`), then
    /// closes.
    fn print(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.preview_only || self.printing {
            return;
        }
        self.printing = true;
        let (image, settings) = (self.image.clone(), self.settings.clone());
        let native = crate::platform::native_handle(window);
        sharex_ui::native::set_window_enabled(native, false);
        let handle = window.window_handle();
        cx.defer(move |cx| {
            crate::print::print_then(image, settings, (native != 0).then_some(native), move |cx| {
                sharex_ui::native::set_window_enabled(native, true);
                let _ = handle.update(cx, |_, window, _| window.remove_window());
            }, cx)
        });
    }

    /// `OnPreviewClick`.
    fn preview(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        show_preview(self.image.clone(), self.settings.clone(), sharex_ui::window_place::owner_place(window, cx), cx);
    }

    fn on_key_down(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        match e.keystroke.key.as_str() {
            "enter" => {
                self.print(window, cx);
                cx.stop_propagation();
            }
            "escape" => {
                window.remove_window();
                cx.stop_propagation();
            }
            _ => {}
        }
    }

    fn header(&self, p: &Palette) -> impl IntoElement {
        div()
            .bg(hsla(p.background_toolbar))
            .px(px(18.0))
            .py(px(12.0))
            .flex()
            .items_center()
            .gap(px(10.0))
            .child(div().size(px(40.0)).flex_none().rounded(px(6.0)).bg(hsla(p.background_panel)).flex().items_center().justify_center().child(icon(i::PRINTER, 20.0, p.accent_icon)))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(1.0))
                    .child(div().text_size(px(19.0)).line_height(px(26.0)).text_color(hsla(p.accent_text)).child(tr(h::PrintWindow_Heading)))
                    .child(div().line_height(px(18.0)).font_weight(FontWeight::NORMAL).text_color(hsla(p.text_secondary)).child(tr(h::PrintWindow_Description))),
            )
    }

    /// The `NumericUpDown` (130 x 34, the number centred) with its two spinner buttons.
    fn margin_box(&self, p: &Palette, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let value = self.settings.margin;
        let hover = hsla(p.control_background_hover);
        let base_low = hsla(if p.is_dark() { Rgba8::argb(0x33FFFFFF) } else { Rgba8::argb(0x33000000) });
        let step = |delta: i32| cx.listener(move |this, _: &ClickEvent, window, cx| this.step_margin(delta, window, cx));
        let spin = |suffix: &'static str, key: &'static str, last: bool, enabled: bool| {
            div()
                .id(SharedString::from(format!("print-margin-{suffix}")))
                .w(px(34.0))
                .h_full()
                .border_l_1()
                .border_color(hsla(p.border))
                .when(last, |d| d.rounded_tr(px(4.0)).rounded_br(px(4.0)))
                .flex()
                .items_center()
                .justify_center()
                .when(enabled, |d| d.hover(move |s| s.bg(hover)))
                .when(!enabled, |d| d.bg(base_low))
                .child(icon(key, 24.0, if enabled { p.text } else { disabled_foreground(p) }))
        };
        let (can_up, can_down) = (value < MAX_MARGIN, value > MIN_MARGIN);
        let focused = self.margin.read(cx).focus_handle(cx).contains_focused(window, cx);
        sharex_ui::fields::text_box(p)
            .w(px(130.0))
            .flex_none()
            .h(px(34.0))
            .pr(px(0.0))
            .capture_key_down(cx.listener(|this, e: &KeyDownEvent, window, cx| {
                let delta = match e.keystroke.key.as_str() {
                    "up" => 1,
                    "down" => -1,
                    _ => return,
                };
                cx.stop_propagation();
                this.step_margin(delta, window, cx);
            }))
            .when(focused, |d| {
                d.on_scroll(cx.listener(|this, e: &ScrollEvent, window, cx| {
                    let dy = e.delta.pixel_delta(px(16.0)).y;
                    if dy != px(0.0) {
                        this.step_margin(if dy > px(0.0) { 1 } else { -1 }, window, cx);
                    }
                }))
            })
            .child(div().flex_1().min_w_0().mr(px(8.0)).child(sharex_ui::text_menu::input(sharex_ui::a11y::text_input(Input::new(&self.margin).appearance(false).px_0(), tr(h::PrintWindow_Margin)).text_center(), &self.margin)))
            .child(sharex_ui::text_menu::keeps_press(div().h_full().flex()).child(spin("up", i::CHEVRON_UP, false, can_up).when(can_up, |d| d.on_click(step(1)))).child(spin("down", i::CHEVRON_DOWN, true, can_down).when(can_down, |d| d.on_click(step(-1)))))
    }

    /// A `CheckBox.print-option` (Regular, margin 0,1), indented 24 for the options under "Auto scale image".
    #[allow(clippy::too_many_arguments)]
    fn option(&self, id: &'static str, label: &'static str, checked: bool, enabled: bool, indent: bool, p: &Palette, cx: &mut Context<Self>, set: fn(&mut PrintSettings, bool)) -> impl IntoElement {
        let this = cx.entity().downgrade();
        sharex_ui::form::check_box(id, label, checked, enabled, p, move |on, _, cx| {
            let _ = this.update(cx, |v, cx| {
                set(&mut v.settings, on);
                v.store(cx);
                cx.notify();
            });
        })
        .when(indent, |d| d.ml(px(24.0)))
    }
}

/// A `Button.compact` of this window: 36 high, at least 92 wide, padding 14,5.
fn compact(id: &'static str, label: SharedString, content: ButtonContent, enabled: bool, p: &Palette) -> gpui::Stateful<gpui::Div> {
    sharex_ui::a11y::name(sharex_ui::dialog::button_for(id, content, enabled, p), label.clone()).min_h(px(36.0)).h(px(36.0)).min_w(px(92.0)).px(px(14.0)).py(px(5.0)).child(label)
}

impl Render for PrintWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::get(cx).clone();
        let p = theme.palette.clone();
        let s = self.settings.clone();
        let print_label: SharedString = if s.show_print_dialog { format!("{}...", tr(h::PrintForm_LoadSettings_Print)).into() } else { tr(h::PrintForm_LoadSettings_Print).into() };

        let margin_row = div()
            .mb(px(3.0))
            .flex()
            .items_center()
            .gap(px(8.0))
            .child(div().font_weight(FontWeight::NORMAL).child(tr(h::PrintWindow_Margin)))
            .child(self.margin_box(&p, window, cx))
            .child(div().font_weight(FontWeight::NORMAL).text_color(hsla(p.text_secondary)).child(tr(h::PrintWindow_Pixels)));
        let panel = div()
            .mx(px(18.0))
            .mt(px(14.0))
            .mb(px(12.0))
            .px(px(14.0))
            .py(px(12.0))
            .bg(hsla(p.background_panel))
            .border_1()
            .border_color(hsla(p.border))
            .rounded(px(6.0))
            .flex()
            .flex_col()
            .gap(px(6.0))
            .child(margin_row)
            .child(self.option("print-auto-rotate", tr(h::PrintWindow_Auto_rotate_image), s.auto_rotate_image, true, false, &p, cx, |s, v| s.auto_rotate_image = v))
            .child(self.option("print-auto-scale", tr(h::PrintWindow_Auto_scale_image), s.auto_scale_image, true, false, &p, cx, |s, v| s.auto_scale_image = v))
            // `UpdateScaleDependentOptions`.
            .child(self.option("print-enlarge", tr(h::PrintWindow_Allow_image_to_enlarge), s.allow_enlarge_image, s.auto_scale_image, true, &p, cx, |s, v| s.allow_enlarge_image = v))
            .child(self.option("print-center", tr(h::PrintWindow_Center_image_position), s.center_image, s.auto_scale_image, true, &p, cx, |s, v| s.center_image = v));
        let buttons = div()
            .mx(px(18.0))
            .mb(px(18.0))
            .flex()
            .gap(px(7.0))
            .child(compact("print-preview", tr(h::PrintWindow_Preview).into(), ButtonContent::Text, true, &p).on_click(cx.listener(|this, _, window, cx| this.preview(window, cx))))
            .child(div().flex_1())
            .child(compact("print-print", print_label, ButtonContent::Primary, !self.preview_only, &p).when(!self.preview_only, |d| d.on_click(cx.listener(|this, _, window, cx| this.print(window, cx)))))
            .child(compact("print-cancel", tr(h::MyMessageBox_MyMessageBox_Cancel).into(), ButtonContent::Text, true, &p).on_click(|_, window, _| window.remove_window()));

        let height = self.height.clone();
        let fit = self.fit.clone();
        div()
            .id("print-window")
            .track_focus(&self.focus)
            .map(sharex_ui::focus::tab_navigation)
            .on_key_down(cx.listener(Self::on_key_down))
            .size_full()
            .font_family(theme.font_family)
            .text_size(px(13.0))
            .line_height(gpui::relative(theme.line_height))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(hsla(p.text))
            .bg(hsla(p.background_main))
            .child(
                div()
                    .relative()
                    .flex()
                    .flex_col()
                    .child(measure(self.height.clone()))
                    .child(self.header(&p))
                    .child(panel)
                    .child(buttons)
                    .child(
                        canvas(
                            move |_, window, _| {
                                let h = height.get();
                                let fit = fit.clone();
                                if h > 0.0 && fit.borrow().needs(h, window) {
                                    window.on_next_frame(move |window, cx| fit_window(&fit, h, Placement::CenterScreen, window, cx));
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

/// `PrintHelper.ShowPreview`: the page on the default printer's sheet.
pub fn show_preview(image: Arc<RgbaImage>, settings: PrintSettings, owner: sharex_ui::window_place::OwnerPlace, cx: &mut App) {
    let page = crate::sys::print::default_page_size().unwrap_or((850, 1100));
    let rendered = render_image_page(&image, page, &settings);
    let (pw, ph) = (rendered.width(), rendered.height());
    let mut bgra = rendered;
    for px in bgra.pixels_mut() {
        px.0.swap(0, 2);
    }
    let render = Arc::new(RenderImage::new([image::Frame::new(bgra)]));
    // `CenterOwner` over the Print window, the active window when Preview is clicked (`DesktopServices.GetWindow`).
    let bounds = sharex_ui::window_place::centered_on_owner(owner.0, owner.1, size(px(850.0), px(900.0)), cx);
    let title = SharedString::from(tr(h::PrintWindow_Preview).trim_end_matches('.').to_string());
    let options = gpui::WindowOptions {
        window_bounds: Some(gpui::WindowBounds::Windowed(bounds)),
        titlebar: Some(gpui::TitlebarOptions { title: Some(title.clone()), appears_transparent: false, traffic_light_position: None }),
        window_min_size: Some(size(px(400.0), px(300.0))),
        display_id: owner.1,
        app_id: Some("ShareX".into()),
        ..Default::default()
    };
    let opened = cx.open_window(options, move |window, cx| {
        window.set_window_title(&title);
        cx.new(|_| PrintPreview { image, settings, page: render, size: (pw, ph) })
    });
    if let Err(e) = opened {
        log::error!("opening the print preview failed: {e:#}");
    }
}

pub struct PrintPreview {
    image: Arc<RgbaImage>,
    settings: PrintSettings,
    page: Arc<RenderImage>,
    size: (u32, u32),
}

impl Render for PrintPreview {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::get(cx).clone();
        let p = theme.palette.clone();
        let button = |id: &'static str, label: SharedString, enabled: bool| {
            sharex_ui::a11y::name(sharex_ui::dialog::button_for(id, ButtonContent::Text, enabled, &p), label.clone()).min_h(px(32.0)).h(px(32.0)).px(px(11.0)).child(label)
        };
        let page = self.page.clone();
        let (w, h) = (self.size.0 as f32, self.size.1 as f32);
        // A single image page: the arrows are off (`HasMore` is false).
        let row = div()
            .m(px(8.0))
            .flex()
            .items_center()
            .gap(px(8.0))
            .child(button("preview-previous", "←".into(), false))
            .child(div().font_weight(FontWeight::NORMAL).child("1"))
            .child(button("preview-next", "→".into(), false))
            .child(button("preview-print", tr(h::PrintForm_LoadSettings_Print).into(), true).on_click(cx.listener(|this, _, window, cx| {
                let (image, settings) = (this.image.clone(), this.settings.clone());
                window.remove_window();
                cx.defer(move |cx| crate::print::print(image, settings, cx));
            })))
            .child(button("preview-close", tr(h::OutputBoxWindow_Close).into(), true).on_click(|_, window, _| window.remove_window()));
        let surface = canvas(
            |_, _, _| (),
            move |bounds: Bounds<Pixels>, _, window: &mut Window, _: &mut App| {
                let target = crate::after_upload_window::uniform(bounds, w, h);
                let _ = window.paint_image(target, target, Corners::default(), page.clone(), 0, false);
            },
        )
        .size_full();
        div()
            .size_full()
            .font_family(theme.font_family)
            .text_size(px(13.0))
            .text_color(hsla(p.text))
            .bg(hsla(p.background_main))
            .flex()
            .flex_col()
            .child(row)
            // `Border Background="DimGray" Padding="12"`.
            .child(div().flex_1().min_h_0().bg(hsla(Rgba8::rgb(0x696969))).p(px(12.0)).child(surface))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_margin_box_takes_whole_numbers_from_0_to_1000() {
        assert_eq!(parse_margin("12"), Some(12));
        assert_eq!(parse_margin(" 0 "), Some(0));
        assert_eq!(parse_margin("1000"), Some(1000));
        assert_eq!(parse_margin("1001"), None);
        assert_eq!(parse_margin("-1"), None);
        assert_eq!(parse_margin("abc"), None);
        assert_eq!(parse_margin("7.9"), Some(7));
    }
}
