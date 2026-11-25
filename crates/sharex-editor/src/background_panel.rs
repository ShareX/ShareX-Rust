//! The Background panel (`BackgroundSettingsPanel`): margin, padding, smart padding, rounded corner, shadow, output
//! ratio and the fill (gradient, color, transparent or image). While the panel is open the image is shown, copied and
//! saved in its background frame (`AreBackgroundEffectsActive`); closing it turns the frame off.

use crate::view::EditorView;
use gpui::{
    div, prelude::FluentBuilder, px, AnyElement, AppContext, Context, Entity, InteractiveElement, IntoElement, ParentElement, RenderImage,
    SharedString, StatefulInteractiveElement, Styled, Subscription, Window,
};
use sharex_annotate::Rgba8;
use sharex_l10n::{image_editor as s, tr};
use sharex_render::background::{self, Fill, Layout, Settings, GRADIENT_PRESETS};
use sharex_theme::Palette;
use sharex_ui::color_picker::{ColorPicker, ColorPickerEvent};
use sharex_ui::hsla;
use std::sync::Arc;

/// The panel width: 250 plus a 16px margin on both sides (`editor-sidebar.open`).
pub(crate) const PANEL_WIDTH: f32 = 282.0;

/// The output ratios offered (`SetOutputRatio`), `None` for Auto.
const RATIOS: [Option<(u32, u32)>; 9] = [None, Some((1, 1)), Some((4, 3)), Some((3, 2)), Some((16, 9)), Some((5, 3)), Some((9, 16)), Some((3, 4)), Some((2, 3))];

/// Which color is being picked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ColorTarget {
    Gradient1,
    Gradient2,
    Color,
}

/// The background modes in the panel's list (`BuildBackgroundModeOptions`): the wallpaper mode only where the desktop
/// wallpaper can be read.
fn modes() -> Vec<(&'static str, sharex_l10n::Key)> {
    let mut modes = vec![
        ("Gradient", s::MainViewModel_BackgroundModeGradient),
        ("Color", s::MainViewModel_BackgroundModeColor),
        ("Transparent", s::MainViewModel_BackgroundModeTransparent),
        ("Image", s::MainViewModel_BackgroundModeImage),
    ];
    if sharex_capture::desktop_wallpaper_supported() {
        modes.push(("Wallpaper", s::MainViewModel_BackgroundModeWallpaper));
    }
    modes
}

/// The drawn frame around the image, at image scale, kept until the settings or the image change.
pub(crate) struct FrameLayers {
    key: (usize, u64, (Rgba8, Rgba8)),
    pub(crate) layout: Layout,
    pub(crate) under: Arc<RenderImage>,
    pub(crate) over: Arc<RenderImage>,
}

#[derive(Default)]
pub(crate) struct BackgroundState {
    pub(crate) open: bool,
    /// The output ratio for this session (`SelectedOutputRatio`), `None` for Auto.
    ratio: Option<(u32, u32)>,
    mode_open: bool,
    picker: Option<(ColorTarget, Entity<ColorPicker>, Subscription)>,
    /// Bumped when a setting changes, so the frame is drawn again.
    version: u64,
    /// The smart padding border of the image, by image identity.
    insets: Option<(usize, (u32, u32, u32, u32))>,
    /// The loaded background picture, by path.
    picture: Option<(String, Option<Arc<image::RgbaImage>>)>,
    pub(crate) layers: Option<FrameLayers>,
}

impl EditorView {
    /// The Background item: opens or closes the panel (`ToggleSettingsPanelCommand`).
    pub(crate) fn toggle_background_panel(&mut self, cx: &mut Context<Self>) {
        let b = &mut self.background;
        b.open = !b.open;
        b.mode_open = false;
        b.picker = None;
        b.version += 1;
        self.layer_dirty = true;
        cx.notify();
    }

    fn background_changed(&mut self, cx: &mut Context<Self>) {
        self.background.version += 1;
        self.layer_dirty = true;
        cx.notify();
    }

    /// The smart padding border of the current image, worked out once per image.
    fn smart_insets(&mut self) -> (u32, u32, u32, u32) {
        let key = Arc::as_ptr(&self.editor.document.image) as usize;
        if let Some((k, insets)) = self.background.insets {
            if k == key {
                return insets;
            }
        }
        let insets = background::smart_insets(&self.editor.document.image);
        self.background.insets = Some((key, insets));
        insets
    }

    /// Whether smart padding can be used: the image has a uniform border (`CanUseBackgroundSmartPadding`).
    fn can_smart_pad(&mut self) -> bool {
        self.smart_insets() != (0, 0, 0, 0)
    }

    /// The frame settings from the options, or `None` while the panel is closed.
    pub(crate) fn background_settings(&mut self) -> Option<Settings> {
        if !self.background.open {
            return None;
        }
        let o = self.editor.options.clone();
        let fill = match o.background_type.as_str() {
            "Gradient" => Fill::Gradient(o.background_gradient_color1, o.background_gradient_color2),
            "Color" => Fill::Color(o.background_color),
            "Image" => match self.background_picture(&o.background_image_path) {
                Some(img) => Fill::Image(img),
                None => Fill::Transparent,
            },
            // The desktop wallpaper, laid out as ShareX reads it on Windows (`DesktopWallpaperLayout.Fill`), like an image;
            // transparent when it cannot be found (`ApplyWallpaperBackground`).
            "Wallpaper" => match sharex_capture::desktop_wallpaper().and_then(|p| self.background_picture(&p.to_string_lossy())) {
                Some(img) => Fill::Image(img),
                None => {
                    log::debug!("cannot find the desktop wallpaper");
                    Fill::Transparent
                }
            },
            _ => Fill::Transparent,
        };
        let smart = o.background_smart_padding && self.can_smart_pad();
        Some(Settings {
            margin: o.background_margin.max(0.0) as f32,
            padding: o.background_padding.max(0.0) as f32,
            smart_padding: smart,
            corner_radius: o.background_rounded_corner.max(0.0) as f32,
            shadow_radius: o.background_shadow_radius.max(0.0) as f32,
            shadow_color: o.shadow_color,
            ratio: self.background.ratio.map(|(w, h)| w as f32 / h as f32),
            fill,
        })
    }

    fn background_picture(&mut self, path: &str) -> Option<Arc<image::RgbaImage>> {
        if path.trim().is_empty() {
            return None;
        }
        if let Some((p, img)) = &self.background.picture {
            if p == path {
                return img.clone();
            }
        }
        let img = sharex_imaging::load_image(std::path::Path::new(path)).ok().map(Arc::new);
        if img.is_none() {
            log::warn!("cannot open the background image {path}");
        }
        self.background.picture = Some((path.to_string(), img.clone()));
        img
    }

    /// The frame layout while the panel is open.
    pub(crate) fn background_layout(&mut self) -> Option<Layout> {
        let s = self.background_settings()?;
        let insets = if s.smart_padding { self.smart_insets() } else { (0, 0, 0, 0) };
        Some(background::layout(self.editor.document.width(), self.editor.document.height(), insets, &s))
    }

    /// Draws the frame layers again when the settings, the image or the checkerboard changed.
    pub(crate) fn update_background_layers(&mut self, p: &Palette) {
        let Some(s) = self.background_settings() else {
            self.background.layers = None;
            return;
        };
        let key = (Arc::as_ptr(&self.editor.document.image) as usize, self.background.version, (p.checker_base, p.checker_alt));
        if self.background.layers.as_ref().is_some_and(|l| l.key == key) {
            return;
        }
        let insets = if s.smart_padding { self.smart_insets() } else { (0, 0, 0, 0) };
        let layout = background::layout(self.editor.document.width(), self.editor.document.height(), insets, &s);
        let corner = self.editor.document.image.get_pixel_checked(0, 0).map(|px| Rgba8 { r: px.0[0], g: px.0[1], b: px.0[2], a: px.0[3] }).unwrap_or(Rgba8::TRANSPARENT);
        self.background.layers = background::layers(layout, &s, corner, Some((p.checker_base, p.checker_alt))).map(|l| FrameLayers {
            key,
            layout,
            under: crate::surface::pixmap_image(&l.under),
            over: crate::surface::pixmap_image(&l.over),
        });
    }

    /// The flattened image in its frame while the panel is open (`GetSnapshot`).
    pub(crate) fn framed(&mut self, flat: image::RgbaImage) -> image::RgbaImage {
        match self.background_settings() {
            Some(s) => background::compose(&flat, &self.editor.document.image, &s),
            None => flat,
        }
    }

    fn open_background_picker(&mut self, target: ColorTarget, window: &mut Window, cx: &mut Context<Self>) {
        if self.background.picker.as_ref().is_some_and(|(t, ..)| *t == target) {
            self.close_background_picker(cx);
            return;
        }
        self.close_background_picker(cx);
        let o = &self.editor.options;
        let color = match target {
            ColorTarget::Gradient1 => o.background_gradient_color1,
            ColorTarget::Gradient2 => o.background_gradient_color2,
            ColorTarget::Color => o.background_color,
        };
        let picker = cx.new(|cx| ColorPicker::new(color, window, cx));
        let sub = cx.subscribe_in(&picker, window, move |this: &mut EditorView, _, e: &ColorPickerEvent, _, cx| {
            if let ColorPickerEvent::Changed(c) = *e {
                let o = &mut this.editor.options;
                match target {
                    ColorTarget::Gradient1 => o.background_gradient_color1 = c,
                    ColorTarget::Gradient2 => o.background_gradient_color2 = c,
                    ColorTarget::Color => o.background_color = c,
                }
                this.background_changed(cx);
            }
        });
        self.background.picker = Some((target, picker, sub));
        cx.notify();
    }

    fn close_background_picker(&mut self, cx: &mut Context<Self>) {
        if let Some((_, picker, _)) = self.background.picker.take() {
            let (c, original) = {
                let p = picker.read(cx);
                (p.color(), p.original())
            };
            if c != original {
                sharex_ui::color_picker::add_recent_color(c, cx);
            }
            cx.notify();
        }
    }

    fn browse_background_image(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let receiver = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(SharedString::from(tr(s::EditorView_BrowsebackgroundimageEllipsis).to_string())),
        });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = receiver.await else { return };
            let Some(path) = paths.into_iter().next() else { return };
            let _ = this.update(cx, |v, cx| {
                v.editor.options.background_image_path = path.to_string_lossy().into_owned();
                v.background.picture = None;
                v.background_changed(cx);
            });
        })
        .detach();
    }

    /// The panel on the left of the canvas.
    /// The Background panel, opening and closing with its transition.
    pub(crate) fn background_panel(&mut self, p: &Palette, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.anim.background.visible() {
            return None;
        }
        let panel = self.background_panel_content(p, window, cx)?;
        Some(crate::transition::sidebar(&self.anim.background, false, PANEL_WIDTH, panel))
    }

    fn background_panel_content(&mut self, p: &Palette, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let _ = window;
        let o = self.editor.options.clone();
        let can_smart = self.can_smart_pad();
        let capsule = |text: String| {
            // `Border.capsule`: the accent gradient.
            div().px(px(6.0)).py(px(3.0)).rounded(px(4.0)).bg(sharex_ui::accent_gradient(p)).text_color(hsla(p.accent_foreground)).child(text)
        };
        let slider = |id: &'static str, label: sharex_l10n::Key, value: f64, max: f32, set: fn(&mut sharex_annotate::EditorOptions, f64), cx: &mut Context<Self>| {
            let entity = cx.entity();
            div()
                .flex()
                .flex_col()
                .child(div().flex().items_center().child(div().flex_1().child(tr(label))).child(capsule(format!("{:.0} px", value))))
                .child(sharex_ui::slider::Slider::new(id, value as f32, 0.0, max).step(1.0).width(250.0).height(52.0).track_height(2.0).track(sharex_ui::slider::fluent_track(p)).on_change(move |v, _, cx| {
                    entity.update(cx, |this, cx| {
                        set(&mut this.editor.options, v.round() as f64);
                        this.background_changed(cx);
                    })
                }))
        };
        let section_label = |text: sharex_l10n::Key| div().child(tr(text));

        // Smart padding (`LabeledToggleSwitch`): the label on the left, the switch on the right; off and disabled
        // when the image has no uniform border.
        let smart_on = o.background_smart_padding && can_smart;
        let smart = div()
            .id("bg-smart")
            .mb(px(16.0))
            .h(px(32.0))
            .flex()
            .items_center()
            .gap(px(12.0))
            .when(!can_smart, |d| d.opacity(0.5))
            .child(div().flex_1().child(tr(s::EditorView_SmartPadding)))
            .child(sharex_ui::form::switch_pill(smart_on, p))
            .when(can_smart, |d| {
                d.cursor_pointer().on_click(cx.listener(move |this, _, _, cx| {
                    this.editor.options.background_smart_padding = !smart_on;
                    this.background_changed(cx);
                }))
            });

        // Ratio buttons (`Button.ratio-button`): 3 columns, 32px tall, 2px margin, the selected one in the accent.
        let ratio = self.background.ratio;
        let hover = hsla(p.control_background_hover);
        let mut grid = div().w(px(250.0)).flex().flex_wrap();
        for (i, r) in RATIOS.iter().enumerate() {
            let active = *r == ratio;
            let label: SharedString = match r {
                None => tr(s::EditorView_Auto).into(),
                Some((w, h)) => format!("{w}:{h}").into(),
            };
            let r = *r;
            grid = grid.child(
                div()
                    .id(("bg-ratio", i))
                    .w(px(250.0 / 3.0 - 4.0))
                    .m(px(2.0))
                    .h(px(32.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(4.0))
                    .border_1()
                    .border_color(hsla(p.border))
                    .when(active, |d| d.bg(sharex_ui::accent_gradient(p)).text_color(hsla(p.accent_foreground)))
                    .when(!active, move |d| d.bg(hsla(p.control_background)).hover(move |s| s.bg(hover)))
                    // Button text is not semibold (`Button TextBlock`).
                    .font_weight(gpui::FontWeight::NORMAL)
                    .cursor_pointer()
                    .child(label)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.background.ratio = r;
                        this.background_changed(cx);
                    })),
            );
        }

        // Background mode list.
        let modes = modes();
        let mode = modes.iter().position(|(k, _)| *k == o.background_type).unwrap_or(2);
        let labels: Vec<SharedString> = modes.iter().map(|(_, l)| SharedString::from(tr(*l))).collect();
        let select = {
            let entity = cx.entity();
            std::rc::Rc::new(move |i: usize, _: &mut Window, cx: &mut gpui::App| {
                entity.update(cx, |this, cx| {
                    this.background.mode_open = false;
                    if let Some((key, _)) = self::modes().get(i) {
                        this.editor.options.background_type = key.to_string();
                    }
                    this.background_changed(cx);
                })
            })
        };
        let set_open = sharex_ui::fields::by_value(cx, |this: &mut Self, open: bool, _, cx| {
            this.background.mode_open = open;
            cx.notify();
        });
        let nav = sharex_ui::combo::state("bg-mode", window, cx);
        let keys = sharex_ui::combo::ComboKeys::new(self.background.mode_open, labels.clone(), Some(mode), set_open, {
            let select = select.clone();
            move |i, w, cx| select(i, w, cx)
        });
        let trigger = sharex_ui::form::combo_box("bg-mode", tr(modes[mode].1), 250.0, true, self.background.mode_open, p)
            .w_full()
            .h(px(40.0))
            .on_click(cx.listener(|this, _, _, cx| {
                this.background.mode_open = !this.background.mode_open;
                cx.notify();
            }));
        let mut mode_combo = div().relative().mb(px(12.0)).child(sharex_ui::combo::keyboard(trigger, &nav, keys, p, window, cx));
        if self.background.mode_open {
            let list = sharex_ui::form::combo_list("bg-mode-list", labels, mode, 250.0, nav.read(cx).list(), p, move |i, w, cx| select(i, w, cx));
            mode_combo = mode_combo.child(div().absolute().top(px(34.0)).left_0().child(gpui::deferred(gpui::anchored().snap_to_window_with_margin(px(4.0)).child(list)).with_priority(3)));
        }

        let picker_for = |t: ColorTarget| self.background.picker.as_ref().filter(|(pt, ..)| *pt == t).map(|(_, e, _)| e.clone());
        let popup = |picker: Entity<ColorPicker>| {
            gpui::deferred(
                div().absolute().top(px(44.0)).left_0().child(
                    div().id("bg-color-popup").occlude().bg(hsla(p.background_panel)).border_1().border_color(hsla(p.border)).rounded(px(8.0)).p(px(4.0)).child(picker),
                ),
            )
            .with_priority(2)
        };
        let half_hover = |d: gpui::Stateful<gpui::Div>| {
            d.border_1().border_color(gpui::transparent_black()).hover(|s| s.bg(hsla(Rgba8::argb(0x66FFFFFF))).border_color(hsla(Rgba8::argb(0xCCFFFFFF)))).cursor_pointer()
        };

        let mode_content: AnyElement = match o.background_type.as_str() {
            "Gradient" => {
                let (c1, c2) = (o.background_gradient_color1, o.background_gradient_color2);
                let mut preview = div()
                    .relative()
                    .mb(px(4.0))
                    .child(
                        div()
                            .h(px(40.0))
                            .rounded(px(5.0))
                            .border_1()
                            .border_color(hsla(p.border))
                            .bg(gpui::linear_gradient(135.0, gpui::linear_color_stop(hsla(c1), 0.0), gpui::linear_color_stop(hsla(c2), 1.0)))
                            .flex()
                            .child(
                                half_hover(div().id("bg-grad-1").flex_1().rounded_l(px(5.0)))
                                    .tooltip(|w, cx| sharex_ui::tooltip::Tooltip::view(tr(s::EditorView_Editgradientcolor1).into(), w, cx))
                                    .on_click(cx.listener(|this, _, w, cx| this.open_background_picker(ColorTarget::Gradient1, w, cx))),
                            )
                            .child(
                                half_hover(div().id("bg-grad-2").flex_1().rounded_r(px(5.0)))
                                    .tooltip(|w, cx| sharex_ui::tooltip::Tooltip::view(tr(s::EditorView_Editgradientcolor2).into(), w, cx))
                                    .on_click(cx.listener(|this, _, w, cx| this.open_background_picker(ColorTarget::Gradient2, w, cx))),
                            ),
                    );
                if let Some(picker) = picker_for(ColorTarget::Gradient1).or_else(|| picker_for(ColorTarget::Gradient2)) {
                    preview = preview.child(popup(picker));
                }
                // `UniformGrid Columns="4"`: 62.5px cells, each a 46 x 36 swatch in the middle.
                let mut presets = div().w(px(250.0)).flex().flex_wrap();
                for (i, (name, a, b)) in GRADIENT_PRESETS.iter().enumerate() {
                    let (a, b) = (Rgba8::rgb(*a), Rgba8::rgb(*b));
                    let name: SharedString = (*name).into();
                    presets = presets.child(div().w(px(62.5)).h(px(40.0)).flex().items_center().justify_center().child(
                        div()
                            .id(("bg-preset", i))
                            .w(px(46.0))
                            .h(px(36.0))
                            .rounded(px(5.0))
                            .border_1()
                            .border_color(hsla(p.border))
                            .bg(gpui::linear_gradient(135.0, gpui::linear_color_stop(hsla(a), 0.0), gpui::linear_color_stop(hsla(b), 1.0)))
                            .cursor_pointer()
                            .tooltip(move |w, cx| sharex_ui::tooltip::Tooltip::view(name.clone(), w, cx))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.editor.options.background_gradient_color1 = a;
                                this.editor.options.background_gradient_color2 = b;
                                this.editor.options.background_type = "Gradient".into();
                                this.background_changed(cx);
                            })),
                    ));
                }
                div().flex().flex_col().gap(px(8.0)).child(preview).child(presets).into_any_element()
            }
            "Color" => {
                let c = o.background_color;
                let mut preview = div().relative().mb(px(4.0)).child(
                    half_hover(
                        div()
                            .id("bg-color")
                            .h(px(40.0))
                            .rounded(px(5.0))
                            .overflow_hidden()
                            .child(sharex_ui::controls::color_swatch(c, 250.0, 5.0, false, p).h(px(40.0)).w_full()),
                    )
                    .tooltip(|w, cx| sharex_ui::tooltip::Tooltip::view(tr(s::EditorView_Editbackgroundcolor).into(), w, cx))
                    .on_click(cx.listener(|this, _, w, cx| this.open_background_picker(ColorTarget::Color, w, cx))),
                );
                if let Some(picker) = picker_for(ColorTarget::Color) {
                    preview = preview.child(popup(picker));
                }
                preview.into_any_element()
            }
            "Image" => {
                let path = o.background_image_path.clone();
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .child(
                        sharex_ui::form::compact_button("bg-browse", tr(s::EditorView_BrowsebackgroundimageEllipsis), true, p, {
                            let entity = cx.entity();
                            move |w, cx| entity.update(cx, |this, cx| this.browse_background_image(w, cx))
                        })
                        .w_full(),
                    )
                    .when(!path.trim().is_empty(), |d| {
                        d.child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(2.0))
                                .text_size(px(11.0))
                                .child(div().text_color(hsla(p.text_secondary)).child(tr(s::EditorView_Backgroundimage)))
                                .child(div().child(path)),
                        )
                    })
                    .into_any_element()
            }
            _ => div().into_any_element(),
        };

        Some(
            div()
                .id("background-panel")
                .occlude()
                .absolute()
                .left_0()
                .top_0()
                .bottom_0()
                .w(px(PANEL_WIDTH))
                .bg(hsla(p.background_panel))
                // `.left.open`: the border shows only while it is open.
                .when(self.anim.background.is_open(), |d| d.border_r_1())
                .border_color(hsla(p.border))
                .overflow_y_scroll()
                .child(
                    div()
                        .w(px(250.0))
                        .m(px(16.0))
                        // The panel's TextBlocks take the global style: 13px semibold.
                        .text_size(px(13.0))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(8.0))
                                .mb(px(8.0))
                                .pb(px(13.0))
                                .child(sharex_ui::icon(sharex_icons::app::WALLPAPER, 14.0, p.text))
                                .child(div().text_size(px(20.0)).text_color(hsla(p.accent_text)).child(tr(s::EditorView_Background))),
                        )
                        .child(slider("bg-margin", s::EditorView_Margin, o.background_margin, 200.0, |o, v| o.background_margin = v, cx))
                        .child(slider("bg-padding", s::EditorView_Padding, o.background_padding, 200.0, |o, v| o.background_padding = v, cx))
                        .child(smart)
                        .child(slider("bg-corner", s::EditorView_RoundedCorner, o.background_rounded_corner, 50.0, |o, v| o.background_rounded_corner = v, cx))
                        .child(slider("bg-shadow", s::EditorView_ShadowRadius, o.background_shadow_radius, 100.0, |o, v| o.background_shadow_radius = v, cx))
                        .child(section_label(s::EditorView_Ratio).mb(px(16.0)))
                        .child(grid)
                        .child(section_label(s::EditorView_Background).my(px(16.0)))
                        .child(mode_combo)
                        .child(mode_content),
                )
                .into_any_element(),
        )
    }
}
