//! The Color panel (`ColorPanel`, `ColorField`): the foreground or background colour picked with a saturation and
//! value square, hue and alpha bars and a hex box, the two targets that choose which one is edited, the values, and
//! the recently painted colours.

use sharex_ui::border::ScaledBorder;
use sharex_ui::tooltip::TooltipExt as _;
use std::cell::RefCell;
use std::rc::Rc;

use gpui::component::input::{Input, InputEvent, InputState};
use gpui::{
    AnyElement, AppContext, Bounds, Context, Entity, Focusable, InteractiveElement, IntoElement, MouseButton, MouseMoveEvent, MouseUpEvent, ParentElement,
    Pixels, Point, StatefulInteractiveElement, Styled, Subscription, Window, canvas, div, fill, linear_color_stop, linear_gradient, point,
    px, size,
};
use sharex_icons::pixel_editor as icons;
use sharex_l10n::{pixel_editor as s, tr};
use sharex_photo_editor_ui::{chrome, controls};
use sharex_pixel_editor::argb;
use sharex_theme::Rgba8;
use sharex_theme::photo_editor::colors as c;
use sharex_theme::pixel_editor::colors as pc;
use sharex_ui::hsla;

use crate::window::PixelEditorWindow;
use sharex_ui::text_undo::SetText as _;

/// The square and the two bars (`ColorField.FieldKind`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Field {
    SaturationValue,
    Hue,
    Alpha,
}

/// What the panel shows: which colour it edits, and the hue, saturation, value and alpha it keeps (the hue and
/// saturation survive a grey or black colour, where they are undefined).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ColorState {
    pub edit_background: bool,
    pub h: f32,
    pub s: f32,
    pub v: f32,
    pub a: i32,
}

impl Default for ColorState {
    fn default() -> Self {
        Self { edit_background: false, h: 0.0, s: 0.0, v: 1.0, a: 255 }
    }
}

impl ColorState {
    /// `Refresh`: follows the edited colour when it changed elsewhere, keeping the hue when the colour is grey or black
    /// and the saturation when it is black.
    pub fn refresh(&mut self, color: u32) {
        if argb::from_hsv(self.h, self.s, self.v, self.a) == color {
            return;
        }
        let (h, s, v) = argb::to_hsv(color);
        if s > 0.0 && v > 0.0 {
            self.h = h;
        }
        if v > 0.0 {
            self.s = s;
        }
        self.v = v;
        self.a = (color >> 24) as i32;
    }

    /// `FieldChanged`: a field picked at `x`, `y` (0..1 across and down it) gives the new colour.
    pub fn pick(&mut self, field: Field, x: f32, y: f32) -> u32 {
        let (x, y) = (x.clamp(0.0, 1.0), y.clamp(0.0, 1.0));
        match field {
            Field::SaturationValue => {
                self.s = x;
                self.v = 1.0 - y;
            }
            Field::Hue => {
                self.h = y * 360.0;
                if self.h >= 360.0 {
                    self.h = 359.9;
                }
            }
            Field::Alpha => self.a = ((1.0 - y as f64) * 255.0).round() as i32,
        }
        argb::from_hsv(self.h, self.s, self.v, self.a)
    }

    /// The line under the targets: the channels and the hue, saturation and value.
    pub fn values(&self, color: u32) -> String {
        let (r, g, b) = ((color >> 16) & 0xFF, (color >> 8) & 0xFF, color & 0xFF);
        format!(
            "R {r}   G {g}   B {b}   A {}      H {}\u{b0}   S {}%   V {}%",
            ((color >> 24) as i32),
            (self.h as f64).round(),
            (self.s as f64 * 100.0).round(),
            (self.v as f64 * 100.0).round()
        )
    }
}

/// The panel's controls: the hex box, the fields' places for the pointer, the field being dragged.
pub(crate) struct ColorPanel {
    pub state: ColorState,
    hex: Entity<InputState>,
    shown_hex: String,
    fields: Rc<RefCell<[Bounds<Pixels>; 3]>>,
    drag: Option<Field>,
    _hex_events: Subscription,
}

impl ColorPanel {
    pub(crate) fn new(window: &mut Window, cx: &mut Context<PixelEditorWindow>) -> Self {
        let hex = cx.new(|cx| InputState::new(window, cx));
        let hex_events = cx.subscribe_in(&hex, window, |v, _, e: &InputEvent, window, cx| v.hex_event(e, window, cx));
        Self { state: ColorState::default(), hex, shown_hex: String::new(), fields: Default::default(), drag: None, _hex_events: hex_events }
    }

    pub(crate) fn hex_has_keyboard(&self, window: &Window, cx: &gpui::App) -> bool {
        self.hex.read(cx).focus_handle(cx).is_focused(window)
    }
}

fn index(field: Field) -> usize {
    match field {
        Field::SaturationValue => 0,
        Field::Hue => 1,
        Field::Alpha => 2,
    }
}

fn rgba(color: u32) -> Rgba8 {
    Rgba8::argb(color)
}

/// `Ui.Checker(0xFFFFFFFF, 0xFFC8C8C8, cell)` over `bounds`.
pub(crate) fn paint_checker(window: &mut Window, bounds: Bounds<Pixels>, cell: f32) {
    let (w, h) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
    let (cols, rows) = ((w / cell).ceil() as i32, (h / cell).ceil() as i32);
    for y in 0..rows {
        for x in 0..cols {
            let color = if (x + y) % 2 == 0 { Rgba8::rgb(0xFFFFFF) } else { Rgba8::rgb(0xC8C8C8) };
            let tile = Bounds::new(point(bounds.origin.x + px(x as f32 * cell), bounds.origin.y + px(y as f32 * cell)), size(px(cell), px(cell)));
            window.paint_quad(fill(tile.intersect(&bounds), hsla(color)));
        }
    }
}

/// A checker behind a colour, the `Ui.Swatch` look.
fn swatch(color: u32, side: f32, cell: f32) -> gpui::Div {
    div()
        .relative()
        .size(px(side))
        .child(canvas(|_, _, _| (), move |b, _, window, _| paint_checker(window, b, cell)).absolute().inset_0())
        .child(div().absolute().inset_0().bg(hsla(rgba(color))))
}

impl PixelEditorWindow {
    /// The colour the panel edits.
    fn panel_color(&self) -> u32 {
        if self.color_panel.state.edit_background { self.editor.background() } else { self.editor.foreground() }
    }

    fn set_panel_color(&mut self, color: u32) {
        if self.color_panel.state.edit_background {
            self.editor.set_background(color);
        } else {
            self.editor.set_foreground(color);
        }
    }

    /// The hex box: Enter applies what was typed and gives the canvas the keyboard; leaving it applies a changed colour.
    fn hex_event(&mut self, e: &InputEvent, window: &mut Window, cx: &mut Context<Self>) {
        let typed = || self.color_panel.hex.read(cx).value().to_string();
        match e {
            InputEvent::PressEnter { .. } => {
                if let Some(color) = argb::try_parse_hex(&typed()) {
                    self.set_panel_color(color);
                }
                window.focus(&self.focus, cx);
            }
            InputEvent::Blur => {
                if let Some(color) = argb::try_parse_hex(&typed()).filter(|&c| c != self.panel_color()) {
                    self.set_panel_color(color);
                }
            }
            _ => return,
        }
        cx.notify();
    }

    /// A field picked at a window point.
    fn pick_field(&mut self, field: Field, at: Point<Pixels>, cx: &mut Context<Self>) {
        let b = self.color_panel.fields.borrow()[index(field)];
        let (w, h) = (f32::from(b.size.width), f32::from(b.size.height));
        if w <= 0.0 || h <= 0.0 {
            return;
        }
        let x = f32::from(at.x - b.origin.x) / w;
        let y = f32::from(at.y - b.origin.y) / h;
        let color = self.color_panel.state.pick(field, x, y);
        self.set_panel_color(color);
        cx.notify();
    }

    /// The panel's body (margin 8): the fields filling what the targets, values and recent colours leave.
    pub(crate) fn color_panel(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let color = self.panel_color();
        self.color_panel.state.refresh(color);
        let st = self.color_panel.state.clone();
        // The hex box shows the colour unless it is being typed in.
        let hex = argb::to_hex(color);
        if !self.color_panel.hex_has_keyboard(window, cx) && self.color_panel.shown_hex != hex {
            self.color_panel.shown_hex = hex.clone();
            self.color_panel.hex.set_text(hex, window, cx);
        }
        let base = argb::from_hsv(st.h, 1.0, 1.0, 255);
        let opaque = color | 0xFF00_0000;
        let field = |f: Field, this: &mut Self, cx: &mut Context<Self>| {
            let store = this.color_panel.fields.clone();
            div()
                .id(("px-color-field", index(f)))
                .relative()
                .overflow_hidden()
                .cursor_crosshair()
                .child(canvas(move |b, _, _| store.borrow_mut()[index(f)] = b, |_, _, _, _| {}).absolute().inset_0())
                .on_mouse_down(MouseButton::Left, cx.listener(move |v, e: &gpui::MouseDownEvent, _, cx| {
                    v.color_panel.drag = Some(f);
                    v.pick_field(f, e.position, cx);
                }))
        };
        // `ColorField.Render`: the square is white to the hue across, fading to black down; the bars have a two-pixel
        // marker across them.
        let square = {
            let (sx, sy) = (st.s, 1.0 - st.v);
            let store = self.color_panel.fields.clone();
            field(Field::SaturationValue, self, cx)
                .flex_1()
                .min_h(px(60.0))
                .bg(linear_gradient(90.0, linear_color_stop(hsla(Rgba8::rgb(0xFFFFFF)), 0.0), linear_color_stop(hsla(rgba(base)), 1.0)))
                .child(div().absolute().inset_0().bg(linear_gradient(180.0, linear_color_stop(hsla(Rgba8 { r: 0, g: 0, b: 0, a: 0 }), 0.0), linear_color_stop(hsla(Rgba8::rgb(0)), 1.0))))
                .child(
                    canvas(
                        |_, _, _| (),
                        move |_, _, window, _| {
                            let b = store.borrow()[0];
                            let p = point(b.origin.x + px((sx * f32::from(b.size.width)).round()), b.origin.y + px((sy * f32::from(b.size.height)).round()));
                            for (radius, color) in [(6.0, Rgba8::rgb(0x000000)), (5.0, Rgba8::rgb(0xFFFFFF))] {
                                let ring = Bounds::new(p - point(px(radius), px(radius)), size(px(radius * 2.0), px(radius * 2.0)));
                                window.paint_quad(gpui::outline(ring, hsla(color), gpui::BorderStyle::Solid).corner_radii(px(radius)));
                            }
                        },
                    )
                    .absolute()
                    .inset_0(),
                )
        };
        let marker = |f: Field, y: f32, store: Rc<RefCell<[Bounds<Pixels>; 3]>>| {
            canvas(
                |_, _, _| (),
                move |_, _, window, _| {
                    let b = store.borrow()[index(f)];
                    let (w, h) = (f32::from(b.size.width), f32::from(b.size.height));
                    let yi = (y * (h - 1.0)).round();
                    let at = |x: f32, y: f32| point(b.origin.x + px(x), b.origin.y + px(y));
                    window.paint_quad(gpui::outline(Bounds::new(at(0.0, yi - 2.0), size(px(w), px(5.0))), hsla(Rgba8::rgb(0x000000)), gpui::BorderStyle::Solid));
                    window.paint_quad(gpui::outline(Bounds::new(at(1.0, yi - 1.0), size(px(w - 2.0), px(3.0))), hsla(Rgba8::rgb(0xFFFFFF)), gpui::BorderStyle::Solid));
                },
            )
            .absolute()
            .inset_0()
        };
        let hue = {
            // Six two-stop gradients make the hue bar's seven stops.
            let stops = [0xFF0000, 0xFFFF00, 0x00FF00, 0x00FFFF, 0x0000FF, 0xFF00FF, 0xFF0000];
            let store = self.color_panel.fields.clone();
            field(Field::Hue, self, cx)
                .flex_none()
                .w(px(16.0))
                .flex()
                .flex_col()
                .children(stops.windows(2).map(|w| div().flex_1().bg(linear_gradient(180.0, linear_color_stop(hsla(Rgba8::rgb(w[0])), 0.0), linear_color_stop(hsla(Rgba8::rgb(w[1])), 1.0)))))
                .child(marker(Field::Hue, st.h / 360.0, store))
        };
        let alpha = {
            let store = self.color_panel.fields.clone();
            let clear = Rgba8 { a: 0, ..rgba(opaque) };
            field(Field::Alpha, self, cx)
                .flex_none()
                .w(px(16.0))
                .child(canvas(|_, _, _| (), |b, _, window, _| paint_checker(window, b, 4.0)).absolute().inset_0())
                .child(div().absolute().inset_0().bg(linear_gradient(180.0, linear_color_stop(hsla(rgba(opaque)), 0.0), linear_color_stop(hsla(clear), 1.0))))
                .child(marker(Field::Alpha, 1.0 - st.a as f32 / 255.0, store))
        };
        let fields = div().flex_1().min_h_0().flex().gap(px(6.0)).child(square).child(hue).child(alpha);
        // `MakeTarget`: 26 by 22 with a 2px border, white round the edited colour.
        let target = |background: bool, this: &Self, cx: &mut Context<Self>| {
            let color = if background { this.editor.background() } else { this.editor.foreground() };
            let edited = this.color_panel.state.edit_background == background;
            let tip = tr(if background { s::Toolbar_BackgroundColor } else { s::Toolbar_ForegroundColor }).to_owned();
            sharex_ui::a11y::button(div().id(if background { "px-color-bg" } else { "px-color-fg" }), tip.clone())
                .flex_none()
                .w(px(26.0))
                .h(px(22.0))
                .scaled_border(2.0)
                .border_color(hsla(if edited { Rgba8::rgb(0xFFFFFF) } else { c::GUTTER }))
                .cursor_pointer()
                .tip_styled(tip, chrome::tooltip_style())
                .on_mouse_down(MouseButton::Left, cx.listener(move |v, _, _, cx| {
                    v.color_panel.state.edit_background = background;
                    cx.notify();
                }))
                .child(swatch(color, 22.0, 4.0).w_full().h_full())
        };
        let row = div()
            .mt(px(6.0))
            .flex()
            .items_center()
            .gap(px(6.0))
            .child(target(false, self, cx))
            .child(target(true, self, cx))
            .child(
                controls::icon_button("px-color-swap", tr(s::Toolbar_SwitchColors), icons::SWAP_COLORS, 12.0, (24.0, 22.0), false)
                    .tip_styled(tr(s::Toolbar_SwitchColors), chrome::tooltip_style())
                    .on_click(cx.listener(|v, _, window, cx| v.execute("color.swap", window, cx))),
            )
            .child(div().ml(px(2.0)).mr(px(-4.0)).text_color(hsla(c::TEXT_DIM)).child("#"))
            .child(
                controls::field(&self.color_panel.hex.read(cx).focus_handle(cx), window, cx).w(px(78.0)).h(px(22.0)).child(sharex_ui::text_menu::input(
                    sharex_ui::a11y::text_input(Input::new(&self.color_panel.hex).appearance(false).px_0().h(px(20.0)).text_size(px(12.0)), "#"),
                    &self.color_panel.hex,
                )),
            )
            .child(
                controls::icon_button("px-color-add", tr(s::Palette_AddColor), icons::PLUS, 12.0, (24.0, 22.0), false)
                    .tip_styled(tr(s::Palette_AddColor), chrome::tooltip_style())
                    .on_click(cx.listener(|v, _, window, cx| v.execute("palette.addForeground", window, cx))),
            );
        let recent: Vec<u32> = self.editor.settings.recent_colors.clone();
        let recent_row = (!recent.is_empty()).then(|| {
            div().mt(px(6.0)).flex().flex_wrap().children(recent.into_iter().enumerate().map(|(i, color)| {
                let tip = format!("#{}\n{}", argb::to_hex(color), tr(s::Color_RecentTip));
                div()
                    .id(("px-recent-color", i))
                    .mr(px(3.0))
                    .mb(px(3.0))
                    .cursor_pointer()
                    .tip_styled(tip, chrome::tooltip_style())
                    .on_any_mouse_down(cx.listener(move |v, e: &gpui::MouseDownEvent, _, cx| {
                        if e.button == MouseButton::Right {
                            v.editor.set_background(color);
                        } else {
                            v.editor.set_foreground(color);
                        }
                        cx.stop_propagation();
                        cx.notify();
                    }))
                    .child(swatch(color, 14.0, 3.5))
            }))
        });
        // While a field is dragged, the pointer goes on picking wherever it is, until the button is let go.
        let tracking = self.color_panel.drag.map(|f| {
            let view = cx.entity().downgrade();
            canvas(
                |_, _, _| (),
                move |_, _, window, _| {
                    let (moves, ups) = (view.clone(), view.clone());
                    window.on_mouse_event(move |e: &MouseMoveEvent, phase, _, cx| {
                        if phase == gpui::DispatchPhase::Bubble {
                            let _ = moves.update(cx, |v, cx| {
                                if e.pressed_button == Some(MouseButton::Left) {
                                    v.pick_field(f, e.position, cx);
                                } else {
                                    v.color_panel.drag = None;
                                    cx.notify();
                                }
                            });
                        }
                    });
                    window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
                        if phase == gpui::DispatchPhase::Bubble {
                            let _ = ups.update(cx, |v, cx| {
                                v.color_panel.drag = None;
                                cx.notify();
                            });
                        }
                    });
                },
            )
            .absolute()
            .size_0()
        });
        div()
            .size_full()
            .p(px(8.0))
            .flex()
            .flex_col()
            .text_color(hsla(c::TEXT))
            .child(fields)
            .child(row)
            .child(div().mt(px(5.0)).text_size(px(11.0)).text_color(hsla(pc::DIM_BRUSH)).whitespace_nowrap().overflow_hidden().text_ellipsis().child(st.values(color)))
            .children(recent_row)
            .children(tracking)
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grey_and_black_keep_the_picked_hue_and_saturation() {
        let mut st = ColorState::default();
        st.refresh(0xFF3080C0);
        let (h, s) = (st.h, st.s);
        assert!(h > 200.0 && s > 0.5);
        // Grey: the hue stays, the saturation follows.
        st.refresh(0xFF808080);
        assert_eq!((st.h, st.s), (h, 0.0));
        st.refresh(0xFF3080C0);
        // Black: hue and saturation both stay.
        st.refresh(0xFF000000);
        assert_eq!((st.h, st.s, st.v), (h, s, 0.0));
        // The colour the state already makes changes nothing.
        let before = st.clone();
        st.refresh(argb::from_hsv(st.h, st.s, st.v, st.a));
        assert_eq!(st, before);
    }

    #[test]
    fn fields_pick_their_part_of_the_colour() {
        let mut st = ColorState::default();
        assert_eq!(st.pick(Field::SaturationValue, 1.0, 0.0), 0xFFFF0000);
        assert_eq!(st.pick(Field::Hue, 0.0, 1.0) & 0xFFFFFF, argb::from_hsv(359.9, 1.0, 1.0, 255) & 0xFFFFFF);
        assert_eq!(st.h, 359.9);
        assert_eq!(st.pick(Field::Alpha, 0.0, 0.5) >> 24, 128);
        assert_eq!(st.pick(Field::SaturationValue, 2.0, -1.0) >> 24, 128);
        assert_eq!(st.values(0x80FF0000), format!("R 255   G 0   B 0   A 128      H 360\u{b0}   S 100%   V 100%"));
    }
}
