//! The Mouse highlighter's settings (`MouseHighlighterSettingsControl`), used by its window (`MouseHighlighterWindow`,
//! Tools > Mouse highlighter) and by Task settings' Mouse highlighter page (TS-13): the mode, the three buttons with
//! their colors and release crosshairs, the circle or the ripple settings, and Auto activate. Every change is stored
//! at once and reaches a running highlighter (`RefreshOptions`).

use crate::state::AppState;
use gpui::component::input::{Input, InputEvent, InputState};
use gpui::{
    div, prelude::FluentBuilder, px, size, AnyElement, App, AppContext, Bounds, ClickEvent, Context, Entity, FontWeight, InteractiveElement,
    IntoElement, ParentElement, Render, SharedString, StatefulInteractiveElement, Styled, Subscription, Window,
};
use sharex_core::drawing::DColor;
use sharex_core::settings::{MouseHighlightMode, MouseHighlighterOptions};
use sharex_icons::app as i;
use sharex_l10n::{tools as t, tr};
use sharex_theme::{Palette, Rgba8};
use sharex_ui::color_picker::{ColorPicker, ColorPickerEvent};
use sharex_ui::scroll_bar::ScrollBarExt as _;
use sharex_ui::{combo, fields, form, hsla, icon, Theme};
use std::collections::HashMap;
use std::rc::Rc;

/// Reads the options being edited.
pub type GetOptions = Rc<dyn Fn(&App) -> MouseHighlighterOptions>;
/// Stores the edited options.
pub type SetOptions = Rc<dyn Fn(MouseHighlighterOptions, &mut App)>;

/// `Grid ColumnDefinitions="*,180" ColumnSpacing="12"`.
const EDITOR_WIDTH: f32 = 180.0;

/// The number rows: `NumberRow`'s label, range, increment and format, and the option it edits.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Number {
    Radius,
    FadeDelay,
    FadeDuration,
    RippleSize,
    RippleIntensity,
    RippleDuration,
}

impl Number {
    const ALL: [Number; 6] = [Number::Radius, Number::FadeDelay, Number::FadeDuration, Number::RippleSize, Number::RippleIntensity, Number::RippleDuration];

    /// (minimum, maximum, increment).
    fn range(self) -> (f64, f64, f64) {
        match self {
            Number::Radius => (5.0, 500.0, 1.0),
            Number::FadeDelay | Number::FadeDuration => (0.0, 10_000.0, 10.0),
            Number::RippleSize => (10.0, 300.0, 1.0),
            Number::RippleIntensity => (0.15, 1.35, 0.05),
            Number::RippleDuration => (60.0, 2000.0, 10.0),
        }
    }

    fn label(self) -> &'static str {
        match self {
            Number::Radius => tr(t::MouseHighlighter_Radius),
            Number::FadeDelay => tr(t::MouseHighlighter_FadeDelay),
            Number::FadeDuration => tr(t::MouseHighlighter_FadeDuration),
            Number::RippleSize => tr(t::MouseHighlighter_RippleSize),
            Number::RippleIntensity => tr(t::MouseHighlighter_RippleIntensity),
            Number::RippleDuration => tr(t::MouseHighlighter_RippleDuration),
        }
    }

    fn get(self, o: &MouseHighlighterOptions) -> f64 {
        match self {
            Number::Radius => f64::from(o.radius),
            Number::FadeDelay => f64::from(o.fade_delay),
            Number::FadeDuration => f64::from(o.fade_duration),
            Number::RippleSize => f64::from(o.ripple_size),
            Number::RippleIntensity => o.ripple_intensity,
            Number::RippleDuration => f64::from(o.ripple_duration),
        }
    }

    fn set(self, o: &mut MouseHighlighterOptions, v: f64) {
        let (min, max, _) = self.range();
        let v = v.clamp(min, max);
        match self {
            Number::Radius => o.radius = v.round() as i32,
            Number::FadeDelay => o.fade_delay = v.round() as i32,
            Number::FadeDuration => o.fade_duration = v.round() as i32,
            Number::RippleSize => o.ripple_size = v.round() as i32,
            Number::RippleIntensity => o.ripple_intensity = v,
            Number::RippleDuration => o.ripple_duration = v.round() as i32,
        }
    }

    /// `FormatString`: `0`, or `0.00` for the ripple intensity.
    fn format(self, v: f64) -> String {
        if self == Number::RippleIntensity { format!("{v:.2}") } else { format!("{}", v.round() as i64) }
    }
}

/// The color buttons.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ColorTarget {
    Primary,
    Secondary,
    Middle,
    Always,
}

impl ColorTarget {
    fn get(self, o: &MouseHighlighterOptions) -> Rgba8 {
        let c = match self {
            ColorTarget::Primary => o.primary_color,
            ColorTarget::Secondary => o.secondary_color,
            ColorTarget::Middle => o.middle_color,
            ColorTarget::Always => o.always_color,
        }
        .0;
        Rgba8 { r: c.r, g: c.g, b: c.b, a: c.a }
    }

    fn set(self, o: &mut MouseHighlighterOptions, c: Rgba8) {
        let c = DColor(sharex_annotate::Rgba8 { r: c.r, g: c.g, b: c.b, a: c.a });
        match self {
            ColorTarget::Primary => o.primary_color = c,
            ColorTarget::Secondary => o.secondary_color = c,
            ColorTarget::Middle => o.middle_color = c,
            ColorTarget::Always => o.always_color = c,
        }
    }

    fn key(self) -> &'static str {
        match self {
            ColorTarget::Primary => "mh-primary-color",
            ColorTarget::Secondary => "mh-secondary-color",
            ColorTarget::Middle => "mh-middle-color",
            ColorTarget::Always => "mh-always-color",
        }
    }
}

struct OpenPicker {
    target: ColorTarget,
    picker: Entity<ColorPicker>,
    _subscription: Subscription,
}

pub struct MouseHighlighterSettings {
    get: GetOptions,
    set: SetOptions,
    enabled: Rc<dyn Fn(&App) -> bool>,
    /// Whether a running highlighter uses these options (`ReferenceEquals(_service.Options, options)`).
    refresh_running: bool,
    numbers: HashMap<Number, Entity<InputState>>,
    mode_open: bool,
    picker: Option<OpenPicker>,
    _subscriptions: Vec<Subscription>,
}

impl MouseHighlighterSettings {
    pub fn new(get: GetOptions, set: SetOptions, enabled: Rc<dyn Fn(&App) -> bool>, refresh_running: bool, window: &mut Window, cx: &mut Context<Self>) -> Self {
        // `options.Validate()` when the control is made.
        let mut options = get(cx);
        clamp(&mut options);
        let mut numbers = HashMap::new();
        let mut subscriptions = Vec::new();
        for n in Number::ALL {
            let state = cx.new(|cx| InputState::new(window, cx).default_value(n.format(n.get(&options))));
            subscriptions.push(cx.subscribe_in(&state, window, move |this: &mut Self, state, e: &InputEvent, _, cx| match e {
                InputEvent::Change => {
                    // `NumericUpDown` takes a typed number in its range.
                    if let Ok(v) = state.read(cx).value().trim().parse::<f64>() {
                        this.change(|o| n.set(o, v), cx);
                    }
                }
                InputEvent::Blur => cx.notify(),
                _ => {}
            }));
            numbers.insert(n, state);
        }
        Self { get, set, enabled, refresh_running, numbers, mode_open: false, picker: None, _subscriptions: subscriptions }
    }

    /// `Changed`: validated, stored, and given to a running highlighter.
    fn change(&mut self, f: impl FnOnce(&mut MouseHighlighterOptions), cx: &mut Context<Self>) {
        let mut options = (self.get)(cx);
        f(&mut options);
        clamp(&mut options);
        (self.set)(options.clone(), cx);
        if self.refresh_running {
            crate::mouse_highlighter::refresh_options(&options, cx);
        }
        cx.notify();
    }

    fn step(&mut self, n: Number, up: bool, window: &mut Window, cx: &mut Context<Self>) {
        let (_, _, step) = n.range();
        let v = n.get(&(self.get)(cx)) + if up { step } else { -step };
        self.change(|o| n.set(o, v), cx);
        let text = n.format(n.get(&(self.get)(cx)));
        if let Some(state) = self.numbers.get(&n).cloned() {
            state.update(cx, |s, cx| s.set_value(text, window, cx));
        }
    }

    fn toggle_picker(&mut self, target: ColorTarget, e: &ClickEvent, window: &mut Window, cx: &mut Context<Self>) {
        if sharex_ui::dismiss::just_closed(target.key(), e) {
            return;
        }
        if self.picker.take().is_some_and(|p| p.target == target) {
            cx.notify();
            return;
        }
        // `ColorView IsAlphaEnabled="True" IsAlphaVisible="True"`, which has no screen color picker.
        let picker = cx.new(|cx| ColorPicker::new(target.get(&(self.get)(cx)), window, cx).without_eyedropper());
        let subscription = cx.subscribe_in(&picker, window, move |this: &mut Self, _, e: &ColorPickerEvent, _, cx| {
            if let ColorPickerEvent::Changed(c) = *e {
                this.change(|o| target.set(o, c), cx);
            }
        });
        self.picker = Some(OpenPicker { target, picker, _subscription: subscription });
        cx.notify();
    }

    /// `ColorRow`'s button: the 28 x 20 swatch with a grey border, and its `ColorView` flyout.
    fn color_button(&self, target: ColorTarget, enabled: bool, p: &Palette, viewport: gpui::Size<gpui::Pixels>, cx: &mut Context<Self>) -> AnyElement {
        let color = target.get(&(self.get)(cx));
        // `HorizontalAlignment="Left"`: as wide as its swatch, which has no checkerboard (`Brushes.Gray` border).
        let button = sharex_ui::dialog::button_for(target.key(), sharex_ui::controls::ButtonContent::Text, enabled, p)
            .h(px(40.0))
            .flex()
            .items_center()
            .child(div().w(px(28.0)).h(px(20.0)).border_1().border_color(hsla(Rgba8::rgb(0x808080))).bg(hsla(color)))
            .when(enabled, |d| d.on_click(cx.listener(move |this, e, window, cx| this.toggle_picker(target, e, window, cx))));
        let mut el = div().relative().flex().child(button);
        if let Some(open) = self.picker.as_ref().filter(|o| o.target == target) {
            let view = cx.entity().downgrade();
            // `ColorView` in a `Popup` with light dismiss: a press outside it closes it and goes no further, its button's
            // too.
            el = el.child(sharex_ui::dismiss::window_layer(
                SharedString::from(format!("{}-dismiss", target.key())),
                sharex_ui::dismiss::Kind::Popup,
                2,
                viewport,
                move |_, cx| {
                    let _ = view.update(cx, |this, cx| {
                        this.picker = None;
                        cx.notify();
                    });
                },
            ));
            el = el.child(
                div().absolute().top(px(36.0)).left_0().child(
                    gpui::deferred(
                        gpui::anchored().snap_to_window_with_margin(px(4.0)).child(
                            div()
                                .id(SharedString::from(format!("{}-popup", target.key())))
                                .occlude()
                                .bg(hsla(p.control_background))
                                .border_1()
                                .border_color(hsla(p.border))
                                .rounded(px(4.0))
                                .p(px(8.0))
                                .child(open.picker.clone()),
                        ),
                    )
                    .with_priority(3),
                ),
            );
        }
        el.into_any_element()
    }

    /// `Row`: the label and the editor in its 180px column.
    fn row(label: &'static str, editor: impl IntoElement) -> gpui::Div {
        div()
            .flex()
            .items_center()
            .gap(px(12.0))
            .child(div().flex_1().min_w_0().font_weight(FontWeight::NORMAL).child(label))
            .child(div().w(px(EDITOR_WIDTH)).flex_none().child(editor))
    }

    /// `Check`: a check box with a wrapping label in normal weight.
    #[allow(clippy::too_many_arguments)]
    fn check(&self, id: &'static str, label: &'static str, value: bool, enabled: bool, f: fn(&mut MouseHighlighterOptions, bool), p: &Palette, cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        let view = cx.entity().downgrade();
        // `Content = new TextBlock { FontWeight = Normal, TextWrapping = Wrap }`: the global `TextBlock` style's font and
        // secondary color, checked or not; a plain `CheckBox` has no margin.
        let font = Theme::get(cx).font_family;
        let text = if enabled { p.text_secondary } else { sharex_ui::controls::disabled_foreground(p) };
        let label_el = div().font_family(font).font_weight(FontWeight::NORMAL).text_color(hsla(text)).child(label);
        sharex_ui::a11y::name(
            form::check_box_with(id, label_el, value, enabled, p, move |on, _, cx| {
                let _ = view.update(cx, |this, cx| this.change(|o| f(o, on), cx));
            }),
            label,
        )
        .my(px(0.0))
    }

    /// `NumberRow`: a `NumericUpDown` with its spinner buttons.
    fn number(&self, n: Number, enabled: bool, p: &Palette, cx: &mut Context<Self>) -> gpui::Div {
        let state = self.numbers[&n].clone();
        sharex_ui::focus::skip_input(&state, !enabled, cx);
        let fg = if enabled { p.text } else { sharex_ui::controls::disabled_foreground(p) };
        let key = format!("mh-number-{n:?}");
        let spin = |up: bool, cx: &mut Context<Self>| {
            div()
                .id(SharedString::from(format!("{key}-{}", if up { "up" } else { "down" })))
                .w(px(34.0))
                .h_full()
                .border_l_1()
                .border_color(hsla(p.border))
                .when(!up, |d| d.rounded_tr(px(4.0)).rounded_br(px(4.0)))
                .flex()
                .items_center()
                .justify_center()
                .child(icon(if up { i::CHEVRON_UP } else { i::CHEVRON_DOWN }, 16.0, fg))
                .when(enabled, |d| d.hover(|s| s.bg(hsla(p.control_background_hover))).on_click(cx.listener(move |this, _, window, cx| this.step(n, up, window, cx))))
        };
        Self::row(
            n.label(),
            fields::text_box_with(enabled, p)
                .w_full()
                .h(px(40.0))
                .pr(px(0.0))
                .child(div().flex_1().min_w_0().child(sharex_ui::text_menu::input(sharex_ui::a11y::text_input(Input::new(&state).appearance(false).px_0().text_center(), n.label()).disabled(!enabled), &state)))
                .child(sharex_ui::text_menu::keeps_press(div().h_full().flex()).child(spin(true, cx)).child(spin(false, cx))),
        )
    }

    fn mode_combo(&self, enabled: bool, p: &Palette, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let names: Vec<SharedString> = vec![tr(t::MouseHighlighter_Circle).into(), tr(t::MouseHighlighter_Ripple).into()];
        let selected = usize::from((self.get)(cx).mode == MouseHighlightMode::Ripple);
        let select = Rc::new(fields::by_value(cx, |this: &mut Self, index: usize, _, cx| {
            this.mode_open = false;
            this.change(|o| o.mode = if index == 0 { MouseHighlightMode::Circle } else { MouseHighlightMode::Ripple }, cx);
        }));
        let set_open = fields::by_value(cx, |this: &mut Self, open: bool, _, cx| {
            this.mode_open = open;
            cx.notify();
        });
        let nav = combo::state("mh-mode", window, cx);
        let keys = combo::ComboKeys::new(self.mode_open, names.clone(), Some(selected), set_open, {
            let select = select.clone();
            move |i, w, cx| select(i, w, cx)
        })
        .enabled(enabled);
        let trigger = sharex_ui::a11y::name(fields::combo("mh-mode", names.get(selected).cloned(), "", enabled, p), tr(t::MouseHighlighter_Mode))
            .w_full()
            .font_weight(FontWeight::SEMIBOLD)
            .when(enabled, |d| {
                d.on_click(cx.listener(|this, e, _, cx| {
                    if sharex_ui::dismiss::just_closed("mh-mode", e) {
                        return;
                    }
                    this.mode_open = !this.mode_open;
                    cx.notify();
                }))
            });
        let mut el = div().relative().w_full().flex().child(combo::keyboard(trigger, &nav, keys, p, window, cx));
        if self.mode_open {
            let list = form::combo_list("mh-mode-list", names, selected, EDITOR_WIDTH, nav.read(cx).list(), p, move |i, w, cx| select(i, w, cx));
            el = sharex_ui::combo::with_drop_down(el, list, 3);
        }
        el.into_any_element()
    }
}

/// `MouseHighlighterOptions.Validate` on the settings model.
fn clamp(o: &mut MouseHighlighterOptions) {
    let mut tools = crate::mouse_highlighter::to_options(o);
    tools.validate();
    o.radius = tools.radius;
    o.fade_delay = tools.fade_delay;
    o.fade_duration = tools.fade_duration;
    o.ripple_size = tools.ripple_size;
    o.ripple_intensity = tools.ripple_intensity;
    o.ripple_duration = tools.ripple_duration;
}

impl Render for MouseHighlighterSettings {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = Theme::get(cx).palette.clone();
        let o = (self.get)(cx);
        let enabled = (self.enabled)(cx);
        // The boxes show the stored values unless one is being typed in.
        for n in Number::ALL {
            let state = self.numbers[&n].clone();
            let focused = gpui::Focusable::focus_handle(state.read(cx), cx).is_focused(window);
            let text = n.format(n.get(&o));
            if !focused && state.read(cx).value() != text.as_str() {
                state.update(cx, |s, cx| s.set_value(text, window, cx));
            }
        }
        let ripple = o.mode == MouseHighlightMode::Ripple;
        let viewport = window.viewport_size();
        let enabled_color_row = |this: &Self, id: &'static str, label: &'static str, on: bool, f: fn(&mut MouseHighlighterOptions, bool), target: ColorTarget, cx: &mut Context<Self>| {
            div()
                .flex()
                .items_center()
                .gap(px(12.0))
                .child(div().flex_1().min_w_0().flex().child(this.check(id, label, on, enabled, f, &p, cx)))
                .child(div().w(px(EDITOR_WIDTH)).flex_none().child(this.color_button(target, enabled && on, &p, viewport, cx)))
        };
        let mut panel = div().flex().flex_col().gap(px(12.0)).child(Self::row(tr(t::MouseHighlighter_Mode), self.mode_combo(enabled, &p, window, cx)));
        panel = panel.child(enabled_color_row(self, "mh-primary", tr(t::MouseHighlighter_PrimaryColor), o.highlight_primary_clicks, |o, v| o.highlight_primary_clicks = v, ColorTarget::Primary, cx));
        if ripple {
            panel = panel.child(self.check("mh-primary-crosshairs", tr(t::MouseHighlighter_PrimaryReleaseCrosshairs), o.show_primary_release_crosshairs, enabled && o.highlight_primary_clicks, |o, v| o.show_primary_release_crosshairs = v, &p, cx));
        }
        panel = panel.child(enabled_color_row(self, "mh-secondary", tr(t::MouseHighlighter_SecondaryColor), o.highlight_secondary_clicks, |o, v| o.highlight_secondary_clicks = v, ColorTarget::Secondary, cx));
        if ripple {
            panel = panel.child(self.check("mh-secondary-crosshairs", tr(t::MouseHighlighter_ReleaseCrosshairs), o.show_secondary_release_crosshairs, enabled && o.highlight_secondary_clicks, |o, v| o.show_secondary_release_crosshairs = v, &p, cx));
        }
        panel = panel.child(enabled_color_row(self, "mh-middle", tr(t::MouseHighlighter_MiddleColor), o.highlight_middle_clicks, |o, v| o.highlight_middle_clicks = v, ColorTarget::Middle, cx));
        if ripple {
            panel = panel.child(self.check("mh-middle-crosshairs", tr(t::MouseHighlighter_MiddleReleaseCrosshairs), o.show_middle_release_crosshairs, enabled && o.highlight_middle_clicks, |o, v| o.show_middle_release_crosshairs = v, &p, cx));
        }
        let mode_panel = if ripple {
            div()
                .flex()
                .flex_col()
                .gap(px(10.0))
                .child(self.number(Number::RippleSize, enabled, &p, cx))
                .child(self.number(Number::RippleIntensity, enabled, &p, cx))
                .child(self.number(Number::RippleDuration, enabled, &p, cx))
                .child(self.check("mh-follow", tr(t::MouseHighlighter_FollowCursor), o.follow_cursor_while_held, enabled, |o, v| o.follow_cursor_while_held = v, &p, cx))
        } else {
            div()
                .flex()
                .flex_col()
                .gap(px(10.0))
                .child(Self::row(tr(t::MouseHighlighter_AlwaysColor), self.color_button(ColorTarget::Always, enabled, &p, viewport, cx)))
                .child(div().font_weight(FontWeight::NORMAL).text_color(hsla(Rgba8::rgb(0x808080))).child(tr(t::MouseHighlighter_AlwaysColorHelp)))
                .child(self.number(Number::Radius, enabled, &p, cx))
                .child(self.number(Number::FadeDelay, enabled, &p, cx))
                .child(self.number(Number::FadeDuration, enabled, &p, cx))
        };
        panel.child(mode_panel).child(self.check("mh-auto-activate", tr(t::MouseHighlighter_AutoActivate), o.auto_activate, enabled, |o, v| o.auto_activate = v, &p, cx))
    }
}

/// The settings of the default task settings, which the window and Tools edit (`ToolsSettingsReference` of the
/// defaults).
pub fn default_options_view(window: &mut Window, cx: &mut App) -> Entity<MouseHighlighterSettings> {
    let get: GetOptions = Rc::new(|cx| AppState::get(cx).config.default_task_settings.tools().mouse_highlighter_options);
    let set: SetOptions = Rc::new(|o, cx| {
        let tools = AppState::get_mut(cx).config.default_task_settings.tools_settings.get_or_insert_with(Default::default);
        tools.mouse_highlighter_options = o;
    });
    cx.new(|cx| MouseHighlighterSettings::new(get, set, Rc::new(|_| true), true, window, cx))
}

/// `MouseHighlighterWindow`: the Start / Stop button, the recording tip and the settings, one window at a time.
pub struct MouseHighlighterWindow {
    settings: Entity<MouseHighlighterSettings>,
    scroll: gpui::ScrollHandle,
}

impl Render for MouseHighlighterWindow {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::get(cx).clone();
        let p = theme.palette.clone();
        let active = crate::mouse_highlighter::is_active(cx);
        // `RefreshState`: Start or Stop (screen recording isn't ported, so the recording texts don't show).
        let label = tr(if active { t::MouseHighlighter_Stop } else { t::MouseHighlighter_Start });
        let toggle = sharex_ui::a11y::name(sharex_ui::dialog::button("mh-toggle", &p), label).child(label).on_click(cx.listener(|_, _, _, cx| {
            let options = AppState::get(cx).config.default_task_settings.tools().mouse_highlighter_options;
            crate::mouse_highlighter::toggle(&options, cx);
            cx.notify();
        }));
        let tip = div()
            .p(px(12.0))
            .border_1()
            .border_color(hsla(p.border))
            .rounded(px(6.0))
            .bg(hsla(p.background_panel))
            .flex()
            .child(icon(i::INFO, 18.0, p.accent_icon))
            .child(div().ml(px(10.0)).flex_1().min_w_0().font_weight(FontWeight::NORMAL).text_color(hsla(p.text_secondary)).child(tr(t::MouseHighlighter_RecordingHelp)));
        div()
            .id("mouse-highlighter-window")
            .map(sharex_ui::focus::tab_navigation)
            .size_full()
            .font_family(theme.font_family)
            .text_size(px(13.0))
            .line_height(gpui::relative(theme.line_height))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(hsla(p.text_secondary))
            .bg(hsla(p.background_main))
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .child(div().m(px(20.0)).flex().flex_col().gap(px(14.0)).child(div().flex().child(toggle)).child(tip).child(self.settings.clone()))
            .vertical_scroll_bar(&self.scroll, cx)
    }
}

#[derive(Default)]
struct WindowGlobal(Option<gpui::WindowHandle<MouseHighlighterWindow>>);

impl gpui::Global for WindowGlobal {}

/// `TaskHelpers.OpenMouseHighlighter`: the settings window, brought to the front when it is open.
pub fn show(cx: &mut App) {
    if let Some(handle) = cx.default_global::<WindowGlobal>().0
        && handle.update(cx, |_, window, _| window.activate_window()).is_ok()
    {
        return;
    }
    // Width 620, Height 690, MinWidth 520, MinHeight 460, CenterScreen.
    let bounds = Bounds::centered(None, size(px(620.0), px(690.0)), cx);
    let title = SharedString::from(format!("ShareX - {}", tr(t::MouseHighlighter_Title)));
    let options = gpui::WindowOptions {
        window_bounds: Some(gpui::WindowBounds::Windowed(bounds)),
        titlebar: Some(gpui::TitlebarOptions { title: Some(title.clone()), appears_transparent: false, traffic_light_position: None }),
        window_min_size: Some(size(px(520.0), px(460.0))),
        is_resizable: true,
        app_id: Some("ShareX".into()),
        ..Default::default()
    };
    let opened = cx.open_window(options, move |window, cx| {
        window.set_window_title(&title);
        let settings = default_options_view(window, cx);
        // Saved when it closes, as `SettingManager.SaveApplicationConfigAsync` runs after each change.
        window.on_window_should_close(cx, |_, cx| {
            AppState::get_mut(cx).save();
            true
        });
        cx.new(|_| MouseHighlighterWindow { settings, scroll: gpui::ScrollHandle::new() })
    });
    match opened {
        Ok(handle) => cx.default_global::<WindowGlobal>().0 = Some(handle),
        Err(e) => log::error!("opening the mouse highlighter window failed: {e:#}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_keep_their_ranges_and_formats() {
        let mut o = MouseHighlighterOptions::default();
        Number::Radius.set(&mut o, 2.0);
        Number::RippleIntensity.set(&mut o, 9.0);
        Number::FadeDelay.set(&mut o, 123.4);
        assert_eq!((o.radius, o.ripple_intensity, o.fade_delay), (5, 1.35, 123));
        assert_eq!(Number::RippleIntensity.format(0.7), "0.70");
        assert_eq!(Number::RippleDuration.format(500.0), "500");
    }

    #[test]
    fn color_buttons_edit_their_option() {
        let mut o = MouseHighlighterOptions::default();
        ColorTarget::Middle.set(&mut o, Rgba8 { r: 1, g: 2, b: 3, a: 4 });
        assert_eq!(ColorTarget::Middle.get(&o), Rgba8 { r: 1, g: 2, b: 3, a: 4 });
        assert_eq!(ColorTarget::Primary.get(&o).a, 166);
    }
}
