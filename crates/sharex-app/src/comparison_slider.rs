//! `ShareX.Tools/Controls/ImageComparisonSlider`: two images on a checkerboard, the left one shown up to a slider that
//! is dragged across them. The Image comparer and the Background remover embed it. Its geometry is
//! `sharex_tools::image_comparer` (`GetImageBounds`, the slider's x and position), tested there.

use gpui::{
    canvas, point, px, size, BorderStyle, Bounds, Context, Corners, CursorStyle, DispatchPhase, Hitbox, HitboxBehavior, IntoElement,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Render, RenderImage, Styled, Window,
};
use sharex_theme::Rgba8;
use sharex_tools::image_comparer::{self as ic, RectF};
use sharex_ui::hsla;
use std::sync::Arc;

/// `CreateCheckerBrush`: 12px cells.
const CHECKER_CELL: f32 = 12.0;
const CHECKER_LIGHT: Rgba8 = Rgba8::rgb(0xEBEBEB);
const CHECKER_DARK: Rgba8 = Rgba8::rgb(0xCDCDCD);

/// An image to show and its size in pixels.
pub type SliderImage = (Arc<RenderImage>, (u32, u32));

pub struct ComparisonSlider {
    left: Option<SliderImage>,
    right: Option<SliderImage>,
    /// `SliderPosition`, 0..1.
    position: f64,
    dragging: bool,
    /// Replaced images, whose textures the window frees at the next frame (GPUI keeps them until told).
    stale: Vec<Arc<RenderImage>>,
}

impl ComparisonSlider {
    pub fn new() -> Self {
        Self { left: None, right: None, position: 0.5, dragging: false, stale: Vec::new() }
    }

    /// `LeftImage` and `RightImage`.
    pub fn set_images(&mut self, left: Option<SliderImage>, right: Option<SliderImage>, cx: &mut Context<Self>) {
        self.set_left(left, cx);
        self.set_right(right, cx);
    }

    pub fn set_left(&mut self, left: Option<SliderImage>, cx: &mut Context<Self>) {
        let old = std::mem::replace(&mut self.left, left);
        self.retire(old);
        cx.notify();
    }

    pub fn set_right(&mut self, right: Option<SliderImage>, cx: &mut Context<Self>) {
        let old = std::mem::replace(&mut self.right, right);
        self.retire(old);
        cx.notify();
    }

    /// An image no longer shown, unless it is still the other side's.
    fn retire(&mut self, old: Option<SliderImage>) {
        if let Some((image, _)) = old {
            let shown = |side: &Option<SliderImage>| side.as_ref().is_some_and(|(i, _)| Arc::ptr_eq(i, &image));
            if !shown(&self.left) && !shown(&self.right) {
                self.stale.push(image);
            }
        }
    }

    pub fn set_position(&mut self, position: f64, cx: &mut Context<Self>) {
        if position != self.position {
            self.position = position;
            cx.notify();
        }
    }
}

impl Default for ComparisonSlider {
    fn default() -> Self {
        Self::new()
    }
}

impl Render for ComparisonSlider {
    /// The right image, the left one up to the slider over the checkerboard, and the handle.
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        for image in self.stale.drain(..) {
            let _ = window.drop_image(image);
        }
        let (left, right) = (self.left.clone(), self.right.clone());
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
}
