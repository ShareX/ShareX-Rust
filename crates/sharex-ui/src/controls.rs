//! Buttons and small controls with the ShareX button style:
//! height 40, 1px border, corner radius 4, `Control.Background`, `Control.Background.Hover` while hovered,
//! the accent gradient when active, and 35% opacity when disabled.

use crate::{accent_gradient, hsla, icon, tooltip::Tooltip, Theme};
use gpui::{
    div, prelude::FluentBuilder, px, AnyElement, App, ClickEvent, ElementId, InteractiveElement, IntoElement, ParentElement,
    RenderOnce, SharedString, StatefulInteractiveElement, Styled, Window,
};
use sharex_theme::Rgba8;

type ClickHandler = Box<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>;
type PlainHandler = Box<dyn Fn(&mut Window, &mut App) + 'static>;

/// A square icon button (`Button.toolbar-button` and the bottom toolbar buttons).
#[derive(IntoElement)]
pub struct IconButton {
    id: ElementId,
    icon: &'static str,
    icon_size: f32,
    size: f32,
    active: bool,
    /// The compact toolbar style: no background or border until hovered, and this corner radius.
    flat: Option<f32>,
    disabled: bool,
    tooltip: Option<SharedString>,
    /// The name screen readers read out; the tooltip when not set, as ShareX's style names a button after its tooltip.
    name: Option<SharedString>,
    on_click: Option<ClickHandler>,
    on_right_click: Option<PlainHandler>,
}

impl IconButton {
    pub fn new(id: impl Into<ElementId>, icon: &'static str) -> Self {
        Self {
            id: id.into(),
            icon,
            icon_size: 20.0,
            size: 40.0,
            active: false,
            flat: None,
            disabled: false,
            tooltip: None,
            name: None,
            on_click: None,
            on_right_click: None,
        }
    }

    pub fn icon_size(mut self, size: f32) -> Self {
        self.icon_size = size;
        self
    }

    pub fn size(mut self, size: f32) -> Self {
        self.size = size;
        self
    }

    /// The compact toolbar button style (`AnnotationToolbar:compact`): transparent until hovered, `radius` corners.
    pub fn flat(mut self, radius: Option<f32>) -> Self {
        self.flat = radius;
        self
    }

    pub fn active(mut self, active: bool) -> Self {
        self.active = active;
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn tooltip(mut self, text: impl Into<SharedString>) -> Self {
        self.tooltip = Some(text.into());
        self
    }

    /// The name screen readers read out, for a button without a tooltip (`AutomationProperties.Name`).
    pub fn name(mut self, name: impl Into<SharedString>) -> Self {
        self.name = Some(name.into());
        self
    }

    pub fn on_click(mut self, f: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Box::new(f));
        self
    }

    pub fn on_right_click(mut self, f: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_right_click = Some(Box::new(f));
        self
    }
}

impl RenderOnce for IconButton {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = Theme::get(cx).palette.clone();
        let icon_color = if self.disabled {
            disabled_foreground(&p)
        } else if self.active {
            p.accent_foreground
        } else {
            p.text
        };
        let tooltip = self.tooltip.clone();
        let name = self.name.clone().or_else(|| tooltip.clone()).unwrap_or_default();
        let frame = match self.flat {
            Some(radius) if self.active => button_frame(self.id, &p, true, self.disabled).rounded(px(radius)).border_color(gpui::transparent_black()),
            Some(radius) => {
                // Transparent until hovered; built here because `button_frame` sets its own hover style.
                let (hover, border) = (hsla(p.control_background_hover), hsla(p.border));
                let flat = div()
                    .id(self.id)
                    .flex_none()
                    .rounded(px(radius))
                    .border_1()
                    .border_color(gpui::transparent_black())
                    .when(self.disabled, |d| d.opacity(0.35))
                    .when(!self.disabled, move |d| d.hover(move |s| s.bg(hover).border_color(border)));
                crate::focus::tab_stop(flat.role(gpui::Role::Button), !self.disabled, &p)
            }
            None => button_frame(self.id, &p, self.active, self.disabled),
        };
        let frame = crate::a11y::name(frame, name);
        let mut el = frame
            .w(px(self.size))
            .h(px(self.size))
            .flex()
            .items_center()
            .justify_center()
            .child(icon(self.icon, self.icon_size, icon_color));
        if let Some(text) = tooltip {
            el = el.tooltip(move |window, cx| Tooltip::view(text.clone(), window, cx));
        }
        if !self.disabled {
            if let Some(f) = self.on_click {
                el = el.on_click(move |e, w, cx| f(e, w, cx));
            }
            if let Some(f) = self.on_right_click {
                el = el.on_mouse_down(gpui::MouseButton::Right, move |_, w, cx| {
                    f(w, cx);
                    cx.stop_propagation();
                });
            }
        }
        el
    }
}

/// Fluent's `ButtonForegroundDisabled`, which disabled buttons draw their content in (under the 35% opacity).
pub fn disabled_foreground(p: &sharex_theme::Palette) -> Rgba8 {
    if p.is_dark() { Rgba8::argb(0x5DFFFFFF) } else { Rgba8::argb(0x5C000000) }
}

/// The frame of a standard ShareX button: background, 1px border, radius 4 and the hover/active/disabled states.
pub fn button_frame(id: impl Into<ElementId>, p: &sharex_theme::Palette, active: bool, disabled: bool) -> gpui::Stateful<gpui::Div> {
    button_frame_with(id, p, active, disabled, true)
}

/// [`button_frame`], with the hover state only when `hoverable`. An enabled button is a tab stop
/// ([`crate::focus::tab_stop`]).
///
/// It is a `Button` node for screen readers. The frame doesn't know its content, so the caller names it
/// ([`crate::a11y::name`]) unless it uses a helper that does (`form::compact_button`, `fields::text_button`, ...).
pub fn button_frame_with(id: impl Into<ElementId>, p: &sharex_theme::Palette, active: bool, disabled: bool, hoverable: bool) -> gpui::Stateful<gpui::Div> {
    let hover = hsla(p.control_background_hover);
    let base = div()
        .id(id)
        .role(gpui::Role::Button)
        .flex_none()
        .rounded(px(4.0))
        .border_1()
        .border_color(hsla(p.border));
    let base = if active { base.bg(accent_gradient(p)) } else { base.bg(hsla(p.control_background)) };
    let base = base.when(disabled, |d| d.opacity(0.35)).when(!active && !disabled && hoverable, move |d| d.hover(move |s| s.bg(hover)));
    crate::focus::tab_stop(base, !disabled, p)
}

/// A dropdown button: content on the left and a 10px chevron on the right (the picker dropdowns).
#[derive(IntoElement)]
pub struct DropdownButton {
    id: ElementId,
    content: AnyElement,
    min_width: f32,
    height: f32,
    open: bool,
    tooltip: Option<SharedString>,
    /// The name screen readers read out; the tooltip when not set.
    name: Option<SharedString>,
    on_click: Option<ClickHandler>,
    chevron_margin: (f32, f32),
    stretch: bool,
    /// The compact toolbar style: padding 4,0 and corner radius 2.
    compact: bool,
}

impl DropdownButton {
    pub fn new(id: impl Into<ElementId>, content: impl IntoElement) -> Self {
        Self { id: id.into(), content: content.into_any_element(), min_width: 60.0, height: 40.0, open: false, tooltip: None, name: None, on_click: None, chevron_margin: (0.0, 0.0), stretch: false, compact: false }
    }

    pub fn min_width(mut self, w: f32) -> Self {
        self.min_width = w;
        self
    }

    pub fn height(mut self, h: f32) -> Self {
        self.height = h;
        self
    }

    /// Left and right margin of the chevron.
    pub fn chevron_margin(mut self, left: f32, right: f32) -> Self {
        self.chevron_margin = (left, right);
        self
    }

    /// The compact toolbar style (`AnnotationToolbar:compact`): padding 4,0 and corner radius 2.
    pub fn compact(mut self, compact: bool) -> Self {
        self.compact = compact;
        self
    }

    /// Lets the content fill the space before the chevron (a `*` column).
    pub fn stretch(mut self) -> Self {
        self.stretch = true;
        self
    }

    pub fn open(mut self, open: bool) -> Self {
        self.open = open;
        self
    }

    pub fn tooltip(mut self, text: impl Into<SharedString>) -> Self {
        self.tooltip = Some(text.into());
        self
    }

    /// The name screen readers read out, for a button without a tooltip.
    pub fn name(mut self, name: impl Into<SharedString>) -> Self {
        self.name = Some(name.into());
        self
    }

    pub fn on_click(mut self, f: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Box::new(f));
        self
    }
}

impl RenderOnce for DropdownButton {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = Theme::get(cx).palette.clone();
        // The chevron turns up while the popup is open (`IconPresenter.dropdown-chevron.open`).
        let chevron = crate::icon(if self.open { sharex_icons::app::CHEVRON_UP } else { sharex_icons::app::CHEVRON_DOWN }, 10.0, p.text_secondary);
        // An open popup takes the pointer, so the button shows neither its hover state nor its tooltip.
        let mut el = button_frame_with(self.id, &p, false, false, !self.open)
            .h(px(self.height))
            .min_w(px(self.min_width))
            .px(px(if self.compact { 4.0 } else { 10.0 }))
            .when(self.compact, |d| d.rounded(px(2.0)))
            .flex()
            .items_center()
            .map(|d| if self.stretch { d.child(div().flex_1().flex().child(self.content)) } else { d.child(self.content).child(div().flex_1()) })
            .child(div().ml(px(self.chevron_margin.0)).mr(px(self.chevron_margin.1)).child(chevron));
        if let Some(name) = self.name.clone().or_else(|| self.tooltip.clone()) {
            el = crate::a11y::name(el, name);
        }
        if let Some(text) = self.tooltip.filter(|_| !self.open) {
            el = el.tooltip(move |window, cx| Tooltip::view(text.clone(), window, cx));
        }
        if let Some(f) = self.on_click {
            el = el.on_click(move |e, w, cx| f(e, w, cx));
        }
        el
    }
}

/// `Border.toolbar-separator`: a 1px vertical line in `Separator`.
pub fn v_separator(p: &sharex_theme::Palette) -> gpui::Div {
    div().w(px(1.0)).flex_none().self_stretch().bg(hsla(p.separator))
}

/// A color swatch on the small checkerboard, as in `ColorPickerDropdown`.
pub fn color_swatch(color: Rgba8, size: f32, radius: f32, hole: bool, p: &sharex_theme::Palette) -> gpui::Div {
    let checker = crate::controls::checker(size, 4.0, p.checker_base, p.checker_alt).rounded(px(radius));
    let mut d = div().size(px(size)).flex_none().relative().child(checker).child(
        div().absolute().inset_0().rounded(px(radius)).bg(hsla(color)),
    );
    if hole {
        let inner = size - 10.0;
        d = d.child(
            div().absolute().top(px(5.0)).left(px(5.0)).child(crate::controls::checker(inner, 4.0, p.checker_base, p.checker_alt).rounded(px(2.0))),
        );
    }
    d
}

/// A checkerboard of `cell` px squares (`ShareX.Brush.Checkered.Small`: 4px).
pub fn checker(size: f32, cell: f32, base: Rgba8, alt: Rgba8) -> gpui::Div {
    let n = (size / cell).ceil() as usize;
    let mut rows = div().size(px(size)).overflow_hidden().flex().flex_col().bg(hsla(base));
    for y in 0..n {
        let mut row = div().flex().flex_none().h(px(cell));
        for x in 0..n {
            let c = if (x + y) % 2 == 0 { alt } else { base };
            row = row.child(div().size(px(cell)).flex_none().bg(hsla(c)));
        }
        rows = rows.child(row);
    }
    rows
}
