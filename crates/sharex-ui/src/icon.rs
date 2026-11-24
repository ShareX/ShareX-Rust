//! `IconPresenter`: draws a ShareX icon at the pixel size it is shown at, in a given color.

use crate::Theme;
use gpui::{canvas, div, px, App, Corners, IntoElement, ParentElement, RenderImage, RenderOnce, Styled, Window};
use sharex_icons::IconPack;
use sharex_theme::Rgba8;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

/// Key, color, size and sub-pixel offset in 1/8 device pixels, pack, dark background.
type Key = (&'static str, u32, u32, u32, u32, IconPack, bool);

fn cache() -> &'static Mutex<HashMap<Key, Option<Arc<RenderImage>>>> {
    static CACHE: OnceLock<Mutex<HashMap<Key, Option<Arc<RenderImage>>>>> = OnceLock::new();
    CACHE.get_or_init(Default::default)
}

/// A rasterized icon ready to paint, cached by key, color, pixel size and pack.
pub fn render_image(key: &'static str, color: Rgba8, size_px: f32, dx: f32, dy: f32, pack: IconPack, dark: bool) -> Option<Arc<RenderImage>> {
    let q = |v: f32| (v * 8.0).round() as u32;
    let cache_key = (key, color.to_u32_rgba(), q(size_px), q(dx), q(dy), pack, dark);
    let (dx, dy) = (q(dx) as f32 / 8.0, q(dy) as f32 / 8.0);
    let mut map = cache().lock().unwrap();
    map.entry(cache_key)
        .or_insert_with(|| {
            let bmp = sharex_icons::rasterize_at(key, pack, dark, [color.r, color.g, color.b, color.a], size_px, dx, dy)?;
            let mut data = bmp.rgba;
            for p in data.chunks_exact_mut(4) {
                p.swap(0, 2);
            }
            let buffer = image::RgbaImage::from_raw(bmp.width, bmp.height, data)?;
            Some(Arc::new(RenderImage::new([image::Frame::new(buffer)])))
        })
        .clone()
}

/// An icon element. `size` is the `FontSize` of the Avalonia `IconPresenter`, in pixels.
#[derive(IntoElement)]
pub struct Icon {
    key: &'static str,
    size: f32,
    color: Rgba8,
    opacity: f32,
    pack: Option<IconPack>,
}

pub fn icon(key: &'static str, size: f32, color: Rgba8) -> Icon {
    Icon { key, size, color, opacity: 1.0, pack: None }
}

impl Icon {
    pub fn opacity(mut self, opacity: f32) -> Self {
        self.opacity = opacity;
        self
    }

    /// Draws the icon from `pack` instead of the theme's pack (`IconPackScope.Pack`), for previews of a pack.
    pub fn pack(mut self, pack: IconPack) -> Self {
        self.pack = Some(pack);
        self
    }
}

impl RenderOnce for Icon {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = Theme::get(cx);
        let dark = theme.palette.is_dark();
        let Icon { key, size, color, opacity, pack } = self;
        let pack = pack.unwrap_or(theme.icon_pack);
        let color = color.with_alpha((color.a as f32 * opacity).round() as u8);
        div().size(px(size)).flex_none().child(
            canvas(
                |_, _, _| (),
                move |bounds, _, window, _| {
                    // Rasterized at the exact device position: the whole-pixel origin plus the sub-pixel offset
                    // baked into the bitmap, so nothing is resampled.
                    let scale = window.scale_factor();
                    let size_px = f32::from(bounds.size.width) * scale;
                    let (x, y) = (f32::from(bounds.origin.x) * scale, f32::from(bounds.origin.y) * scale);
                    let (fx, fy) = (x.floor(), y.floor());
                    if let Some(image) = render_image(key, color, size_px, x - fx, y - fy, pack, dark) {
                        let s = image.size(0);
                        let snapped = gpui::Bounds::new(
                            gpui::point(px(fx / scale), px(fy / scale)),
                            gpui::size(px(s.width.0 as f32 / scale), px(s.height.0 as f32 / scale)),
                        );
                        let _ = window.paint_image(snapped, snapped, Corners::default(), image, 0, false);
                    }
                },
            )
            .size_full(),
        )
    }
}
