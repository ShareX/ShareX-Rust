//! The Image comparer window (`ShareX.Tools/Tools/ImageComparer/ImageComparerWindow.axaml`, `ImageComparerViewModel`,
//! `Controls/ImageComparisonSlider`): two images chosen from files, shown with a slider between them or as the
//! difference preview, and their similarity. The comparison is `sharex_tools::image_comparer`, run off the UI thread.

use gpui::{
    canvas, div, point, prelude::FluentBuilder, px, size, App, AppContext, BorderStyle, Bounds, Context, Corners, CursorStyle, DispatchPhase,
    FontWeight, Hitbox, HitboxBehavior, InteractiveElement, IntoElement, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    ParentElement, Pixels, Render, RenderImage, SharedString, StatefulInteractiveElement, Styled, Window,
};
use image::RgbaImage;
use sharex_l10n::{tools as t, tr};
use sharex_theme::{Palette, Rgba8};
use sharex_tools::image_comparer::{self as ic, Comparison, RectF};
use sharex_ui::{form, hsla, Theme};
use std::path::PathBuf;
use std::sync::Arc;

/// The similarity in green when the images are the same (`Color.FromRgb(16, 185, 129)`).
const SAME_COLOR: Rgba8 = Rgba8::rgb(0x10B981);
/// `CreateCheckerBrush`: 12px cells.
const CHECKER_CELL: f32 = 12.0;
const CHECKER_LIGHT: Rgba8 = Rgba8::rgb(0xEBEBEB);
const CHECKER_DARK: Rgba8 = Rgba8::rgb(0xCDCDCD);

/// `TaskHelpers.OpenImageComparer`: a new Image comparer window.
pub fn show(cx: &mut App) {
    // Width 1180, Height 760, MinWidth 900, MinHeight 600, CenterScreen.
    let bounds = Bounds::centered(None, size(px(1180.0), px(760.0)), cx);
    let title = SharedString::from(tr(t::ImageComparerWindow_ShareX_Image_Comparer));
    let options = gpui::WindowOptions {
        window_bounds: Some(gpui::WindowBounds::Windowed(bounds)),
        titlebar: Some(gpui::TitlebarOptions { title: Some(title.clone()), appears_transparent: false, traffic_light_position: None }),
        window_min_size: Some(size(px(900.0), px(600.0))),
        is_resizable: true,
        app_id: Some("ShareX".into()),
        ..Default::default()
    };
    let opened = cx.open_window(options, move |window, cx| {
        window.set_window_title(&title);
        cx.new(|cx| ImageComparerWindow { images: [None, None], comparison: None, mode: Mode::Slider, position: 0.5, dragging: false, focus: cx.focus_handle() })
    });
    if let Err(e) = opened {
        log::error!("opening the image comparer failed: {e:#}");
    }
}

/// `ImageComparerMode`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mode {
    Slider,
    DiffView,
}

/// A chosen image: its file, the full image for the comparison, and its preview.
struct Chosen {
    path: PathBuf,
    image: Arc<RgbaImage>,
    preview: Arc<RenderImage>,
    preview_size: (u32, u32),
}

struct ComparisonView {
    comparison: Comparison,
    diff: Arc<RenderImage>,
}

pub struct ImageComparerWindow {
    images: [Option<Chosen>; 2],
    comparison: Option<ComparisonView>,
    mode: Mode,
    /// `SliderPosition`, 0..1.
    position: f64,
    dragging: bool,
    focus: gpui::FocusHandle,
}

impl ImageComparerWindow {
    /// `SelectImageAsync`: the file picker, then the image, then the comparison.
    fn choose(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let receiver = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(tr(t::ImageComparerViewModel_Select_image_dialog).replace("{0}", &(index + 1).to_string()).into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = receiver.await else { return };
            let Some(path) = paths.into_iter().next() else { return };
            let load = cx.background_executor().spawn({
                let path = path.clone();
                async move {
                    let image = sharex_imaging::load_image(&path).ok()?;
                    let preview = ic::preview(&image);
                    Some((image, preview))
                }
            });
            match load.await {
                Some((image, preview)) => {
                    let _ = this.update(cx, |this, cx| {
                        let preview_size = preview.dimensions();
                        this.images[index] = Some(Chosen { path, image: Arc::new(image), preview: crate::main_window::thumbnails::to_render_image(preview), preview_size });
                        this.update_comparison(cx);
                    });
                }
                None => log::warn!("{}", tr(t::ImageComparerViewModel_Image_load_failed)),
            }
        })
        .detach();
    }

    /// `UpdateComparison`, the comparison off the UI thread.
    fn update_comparison(&mut self, cx: &mut Context<Self>) {
        self.comparison = None;
        cx.notify();
        let (Some(a), Some(b)) = (&self.images[0], &self.images[1]) else { return };
        let (a, b) = (a.image.clone(), b.image.clone());
        let work = cx.background_executor().spawn(async move { ic::compare(&a, &b, ic::MAX_PREVIEW_DIMENSION) });
        cx.spawn(async move |this, cx| {
            let comparison = work.await;
            let diff = crate::main_window::thumbnails::to_render_image(comparison.diff.clone());
            let _ = this.update(cx, |this, cx| {
                this.comparison = Some(ComparisonView { comparison, diff });
                cx.notify();
            });
        })
        .detach();
    }

    fn panel(index: usize, chosen: Option<&Chosen>, p: &Palette, cx: &mut Context<Self>) -> gpui::Div {
        let title = tr(if index == 0 { t::ImageComparerWindow_Image_1 } else { t::ImageComparerWindow_Image_2 });
        // `TargetNullValue='No image selected'`.
        let path = chosen.map_or_else(|| "No image selected".to_string(), |c| c.path.display().to_string());
        let choose = tr(t::ImageComparerWindow_Choose);
        div()
            .flex_1()
            .min_w_0()
            .bg(hsla(p.background_panel))
            .border_1()
            .border_color(hsla(p.border))
            .rounded(px(4.0))
            .p(px(12.0))
            .flex()
            .items_center()
            .gap(px(12.0))
            .child(div().flex_none().text_size(px(16.0)).text_color(hsla(p.text)).child(title))
            .child(div().flex_1().min_w_0().overflow_hidden().text_ellipsis().whitespace_nowrap().font_weight(FontWeight::NORMAL).text_color(hsla(p.text_secondary)).child(path))
            .child(
                sharex_ui::a11y::name(sharex_ui::dialog::button(SharedString::from(format!("comparer-choose-{index}")), p), choose)
                    .child(choose)
                    .on_click(cx.listener(move |this, _, window, cx| this.choose(index, window, cx))),
            )
    }

    /// `ImageComparisonSlider`: the right image, the left one up to the slider over the checkerboard, and the handle.
    fn slider(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let (left, right) = (self.images[0].as_ref().map(|c| (c.preview.clone(), c.preview_size)), self.images[1].as_ref().map(|c| (c.preview.clone(), c.preview_size)));
        let position = self.position;
        let entity = cx.entity();
        canvas(
            move |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
            move |bounds: Bounds<Pixels>, hitbox: Hitbox, window, _| {
                let area = RectF { x: f32::from(bounds.origin.x).into(), y: f32::from(bounds.origin.y).into(), width: f32::from(bounds.size.width).into(), height: f32::from(bounds.size.height).into() };
                let b = ic::image_bounds(area, left.as_ref().map(|l| l.1), right.as_ref().map(|r| r.1));
                let rect = |x: f64, w: f64| Bounds::new(point(px(x as f32), px(b.y as f32)), size(px(w.max(0.0) as f32), px(b.height as f32)));
                let image_rect = rect(b.x, b.width);
                let checker = |clip: Bounds<Pixels>, window: &mut Window| {
                    window.with_content_mask(Some(gpui::ContentMask { bounds: clip }), |window| {
                        window.paint_quad(gpui::fill(image_rect, hsla(CHECKER_LIGHT)));
                        let cols = (b.width as f32 / CHECKER_CELL).ceil() as i32;
                        let rows = (b.height as f32 / CHECKER_CELL).ceil() as i32;
                        for y in 0..rows {
                            for x in 0..cols {
                                if (x + y) % 2 == 1 {
                                    let cell = Bounds::new(point(px(b.x as f32 + x as f32 * CHECKER_CELL), px(b.y as f32 + y as f32 * CHECKER_CELL)), size(px(CHECKER_CELL), px(CHECKER_CELL)));
                                    window.paint_quad(gpui::fill(cell, hsla(CHECKER_DARK)));
                                }
                            }
                        }
                    });
                };
                let draw = |image: &Arc<RenderImage>, window: &mut Window| {
                    let _ = window.paint_image(image_rect, image_rect, Corners::default(), image.clone(), 0, false);
                };
                match (&left, &right) {
                    (None, None) => return,
                    (Some(only), None) | (None, Some(only)) => {
                        checker(image_rect, window);
                        draw(&only.0, window);
                        return;
                    }
                    (Some(l), Some(r)) => {
                        checker(image_rect, window);
                        draw(&r.0, window);
                        let sx = ic::slider_x(b, position);
                        let clip = rect(b.x, sx - b.x);
                        checker(clip, window);
                        window.with_content_mask(Some(gpui::ContentMask { bounds: clip }), |window| draw(&l.0, window));
                        // `DrawSlider`: a 2px white line, the 34 x 52 handle (radius 16, #E6232323, 2px white pen) and its
                        // two grip lines.
                        let white = hsla(Rgba8::WHITE);
                        let line = |x: f32, y0: f32, y1: f32, window: &mut Window| window.paint_quad(gpui::fill(Bounds::new(point(px(x - 1.0), px(y0)), size(px(2.0), px(y1 - y0))), white));
                        let (x, top, bottom) = (sx as f32, b.y as f32, (b.y + b.height) as f32);
                        line(x, top, bottom, window);
                        let handle_top = (b.y + b.height / 2.0 - 26.0) as f32;
                        let handle = Bounds::new(point(px(x - 17.0 - 1.0), px(handle_top - 1.0)), size(px(36.0), px(54.0)));
                        window.paint_quad(gpui::quad(handle, px(17.0), hsla(Rgba8::argb(0xE6232323)), px(2.0), white, BorderStyle::Solid));
                        line(x - 5.0, handle_top + 17.0, handle_top + 52.0 - 17.0, window);
                        line(x + 5.0, handle_top + 17.0, handle_top + 52.0 - 17.0, window);
                        window.set_cursor_style(CursorStyle::ResizeLeftRight, &hitbox);
                    }
                }
                let to_position = move |x: Pixels| ic::slider_position(b, f64::from(f32::from(x)));
                let v = entity.clone();
                let hb = hitbox.clone();
                window.on_mouse_event(move |e: &MouseDownEvent, phase, window, cx| {
                    if phase == DispatchPhase::Bubble && e.button == MouseButton::Left && hb.is_hovered(window) {
                        v.update(cx, |this, cx| {
                            this.dragging = true;
                            this.set_position(to_position(e.position.x), cx);
                        });
                    }
                });
                let v = entity.clone();
                window.on_mouse_event(move |e: &MouseMoveEvent, phase, _, cx| {
                    if phase == DispatchPhase::Bubble {
                        v.update(cx, |this, cx| {
                            if this.dragging {
                                if e.pressed_button == Some(MouseButton::Left) { this.set_position(to_position(e.position.x), cx) } else { this.dragging = false }
                            }
                        });
                    }
                });
                let v = entity.clone();
                window.on_mouse_event(move |e: &MouseUpEvent, phase, _, cx| {
                    if phase == DispatchPhase::Bubble && e.button == MouseButton::Left {
                        v.update(cx, |this, cx| {
                            if std::mem::take(&mut this.dragging) {
                                this.set_position(to_position(e.position.x), cx);
                            }
                        });
                    }
                });
            },
        )
        .size_full()
    }

    fn set_position(&mut self, position: f64, cx: &mut Context<Self>) {
        if position != self.position {
            self.position = position;
            cx.notify();
        }
    }

    /// The difference preview, `Stretch="Uniform"` in its 12px margin.
    fn diff_view(diff: Arc<RenderImage>, diff_size: (u32, u32)) -> impl IntoElement {
        canvas(
            |_, _, _| {},
            move |bounds: Bounds<Pixels>, _, window, _| {
                let (bw, bh) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
                let (iw, ih) = (diff_size.0 as f32, diff_size.1 as f32);
                let scale = (bw / iw).min(bh / ih);
                let (w, h) = (iw * scale, ih * scale);
                let r = Bounds::new(point(bounds.origin.x + px((bw - w) / 2.0), bounds.origin.y + px((bh - h) / 2.0)), size(px(w), px(h)));
                let _ = window.paint_image(r, r, Corners::default(), diff.clone(), 0, false);
            },
        )
        .size_full()
    }
}

impl Render for ImageComparerWindow {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::get(cx).clone();
        let p = theme.palette.clone();
        let similarity = match &self.comparison {
            Some(r) => SharedString::from(sharex_imaging::effects::format_dotnet(tr(t::ImageComparerViewModel_Similarity_value), r.comparison.similarity())),
            None => tr(t::ImageComparerViewModel_Similarity_empty).into(),
        };
        let same = self.comparison.as_ref().is_some_and(|r| r.comparison.identical());
        let radio = |id: &'static str, key, mode: Mode, cx: &mut Context<Self>| {
            let label = tr(key);
            let view = cx.entity().downgrade();
            form::radio_button(id, label, form::RadioContent::Text, div().font_family(sharex_ui::fonts::INTER).text_size(px(14.0)).font_weight(FontWeight::NORMAL).child(label), self.mode == mode, &p, move |_, cx| {
                let _ = view.update(cx, |this, cx| {
                    this.mode = mode;
                    cx.notify();
                });
            })
        };
        let header = div()
            .bg(hsla(p.background_toolbar))
            .border_b_1()
            .border_color(hsla(p.border))
            .px(px(16.0))
            .py(px(12.0))
            .flex()
            .items_center()
            .gap(px(16.0))
            .child(radio("comparer-slider", t::ImageComparerWindow_Slider, Mode::Slider, cx))
            .child(radio("comparer-diff", t::ImageComparerWindow_Diff_View, Mode::DiffView, cx))
            .child(div().flex_1().flex().justify_end().text_size(px(16.0)).font_weight(FontWeight::SEMIBOLD).text_color(hsla(if same { SAME_COLOR } else { Rgba8::WHITE })).child(similarity));
        let body = div().flex_1().min_h_0().relative().bg(hsla(p.background_panel));
        let body = match (&self.comparison, self.mode) {
            (None, _) => body.flex().items_center().justify_center().child(
                div().text_size(px(16.0)).font_weight(FontWeight::NORMAL).child(tr(t::ImageComparerWindow_Select_Image_1_and_Image_2_to_show_the_comparison_preview)),
            ),
            (Some(_), Mode::Slider) => body.child(div().absolute().inset(px(12.0)).child(self.slider(cx))),
            (Some(r), Mode::DiffView) => body.child(div().absolute().inset(px(12.0)).child(Self::diff_view(r.diff.clone(), r.comparison.diff.dimensions()))),
        };
        let main = div().flex_1().min_h_0().flex().flex_col().bg(hsla(p.background_panel)).border_1().border_color(hsla(p.border)).rounded(px(4.0)).overflow_hidden().child(header).child(body);
        div()
            .id("image-comparer")
            .track_focus(&self.focus)
            .map(sharex_ui::focus::tab_navigation)
            .size_full()
            .font_family(theme.font_family)
            .text_size(px(13.0))
            .line_height(gpui::relative(theme.line_height))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(hsla(p.text_secondary))
            .bg(hsla(p.background_main))
            .p(px(16.0))
            .flex()
            .flex_col()
            .gap(px(12.0))
            .child(div().flex().gap(px(12.0)).child(Self::panel(0, self.images[0].as_ref(), &p, cx)).child(Self::panel(1, self.images[1].as_ref(), &p, cx)))
            .child(main)
    }
}
