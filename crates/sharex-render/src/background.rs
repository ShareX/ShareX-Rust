//! The editor's background frame (`BackgroundSettingsPanel`, the `PreviewFrame` of `EditorView`): the image placed on a
//! color, gradient or picture, inside a rounded box with a drop shadow, optional padding in the image's corner color
//! and smart padding, which crops a uniform border off the image.
//!
//! The frame is drawn as two layers around the image so the editor can keep drawing the image and annotations live in
//! between: [`Layers::under`] goes below the image and [`Layers::over`] on top, with a hole where the image shows.

use crate::effects::{gaussian_blur, radius_to_sigma};
use image::RgbaImage;
use sharex_annotate::{Rect, Rgba8};
use std::sync::Arc;
use tiny_skia::{FillRule, FilterQuality, GradientStop, LinearGradient, Paint, PathBuilder, Pattern, Pixmap, PixmapPaint, SpreadMode, Transform};

/// How far the shadow falls (`CanvasShadowOffsetY`).
const SHADOW_OFFSET_Y: f32 = 10.0;
/// The shadow's alpha for the default shadow color (`CanvasShadowDefaultAlpha`).
const SHADOW_ALPHA: f32 = 80.0;
/// The default shadow color's alpha (`ImageEditorOptions.DefaultShadowColor`).
const DEFAULT_SHADOW_ALPHA: f32 = 128.0;
/// How far a pixel may differ from the corner color and still count as border (smart padding).
const SMART_TOLERANCE: i32 = 30;

/// What fills the frame (`CanvasBackgroundMode`).
#[derive(Clone, Debug, PartialEq)]
pub enum Fill {
    Transparent,
    Color(Rgba8),
    /// From the top-left corner to the bottom-right corner.
    Gradient(Rgba8, Rgba8),
    /// Scaled to cover the frame, centered (`Stretch.UniformToFill`).
    Image(Arc<RgbaImage>),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub margin: f32,
    pub padding: f32,
    pub smart_padding: bool,
    pub corner_radius: f32,
    pub shadow_radius: f32,
    pub shadow_color: Rgba8,
    /// Width over height of the output, or `None` for the image's own (`Auto`).
    pub ratio: Option<f32>,
    pub fill: Fill,
}

/// Where everything goes in the output, in output pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Layout {
    pub width: u32,
    pub height: u32,
    /// The rounded box: the viewport plus the padding.
    pub frame_box: Rect,
    /// The part of the image that shows.
    pub viewport: Rect,
    /// Where the image's (0, 0) lands.
    pub image_origin: (f32, f32),
}

/// The border of `image` to crop for smart padding: rows and columns at the edges that all match the top-left pixel
/// within a tolerance of 30 per channel, as left, top, right, bottom (`EnsureSmartPaddingCache`). All zero when the
/// image is one color.
pub fn smart_insets(image: &RgbaImage) -> (u32, u32, u32, u32) {
    let (w, h) = image.dimensions();
    if w == 0 || h == 0 {
        return (0, 0, 0, 0);
    }
    let t = image.get_pixel(0, 0).0;
    let differs = |p: &image::Rgba<u8>| p.0.iter().zip(t.iter()).any(|(a, b)| (*a as i32 - *b as i32).abs() > SMART_TOLERANCE);
    let (mut min_x, mut min_y, mut max_x, mut max_y) = (w, h, 0u32, 0u32);
    let mut found = false;
    for y in 0..h {
        let Some(first) = (0..w).find(|&x| differs(image.get_pixel(x, y))) else { continue };
        let last = (0..w).rev().find(|&x| differs(image.get_pixel(x, y))).unwrap_or(first);
        found = true;
        min_x = min_x.min(first);
        max_x = max_x.max(last);
        min_y = min_y.min(y);
        max_y = max_y.max(y);
    }
    if !found {
        return (0, 0, 0, 0);
    }
    (min_x, min_y, w - max_x - 1, h - max_y - 1)
}

/// The output layout for an image of `width` x `height` with smart padding `insets` (all zero when off)
/// (`CalculateOutputPadding`, `GetSnapshot`).
pub fn layout(width: u32, height: u32, insets: (u32, u32, u32, u32), s: &Settings) -> Layout {
    let (il, it, ir, ib) = insets;
    let vw = (width as f32 - (il + ir) as f32).max(0.0);
    let vh = (height as f32 - (it + ib) as f32).max(0.0);
    // Extra room on two sides to reach the ratio, measured on the viewport and the margin (not the padding).
    let (mut extra_x, mut extra_y) = (0.0, 0.0);
    if let Some(target) = s.ratio.filter(|r| *r > 0.0) {
        if vw > 0.0 && vh > 0.0 {
            let (tw, th) = (vw + s.margin * 2.0, vh + s.margin * 2.0);
            let current = tw / th;
            if current > target + 0.0001 {
                extra_y = ((tw / target) - th).max(0.0) / 2.0;
            } else if current + 0.0001 < target {
                extra_x = ((th * target) - tw).max(0.0) / 2.0;
            }
        }
    }
    let (mx, my) = (s.margin + extra_x, s.margin + extra_y);
    let out_w = (vw + s.padding * 2.0 + mx * 2.0).round().max(1.0);
    let out_h = (vh + s.padding * 2.0 + my * 2.0).round().max(1.0);
    let frame_box = Rect::new(mx, my, mx + vw + s.padding * 2.0, my + vh + s.padding * 2.0);
    let viewport = Rect::new(mx + s.padding, my + s.padding, mx + s.padding + vw, my + s.padding + vh);
    Layout { width: out_w as u32, height: out_h as u32, frame_box, viewport, image_origin: (viewport.left - il as f32, viewport.top - it as f32) }
}

fn color(c: Rgba8) -> tiny_skia::Color {
    tiny_skia::Color::from_rgba8(c.r, c.g, c.b, c.a)
}

fn rounded(r: Rect, radius: f32) -> Option<tiny_skia::Path> {
    let radius = radius.min(r.width() / 2.0).min(r.height() / 2.0).max(0.0);
    if radius <= 0.0 {
        return tiny_skia::Rect::from_ltrb(r.left, r.top, r.right, r.bottom).map(PathBuilder::from_rect);
    }
    crate::shapes::rounded_rect(r, radius)
}

/// The two layers around the image.
pub struct Layers {
    pub layout: Layout,
    /// The fill, the shadow and the rounded box in `corner_color`.
    pub under: Pixmap,
    /// The same with a hole where the image shows: the viewport inside the rounded box.
    pub over: Pixmap,
}

/// Draws the layers for `layout`; `corner_color` is the image's top-left pixel, which fills the padding
/// (`SmartPaddingColor`).
pub fn layers(layout: Layout, s: &Settings, corner_color: Rgba8, backdrop: Option<(Rgba8, Rgba8)>) -> Option<Layers> {
    let (w, h) = (layout.width, layout.height);
    let mut under = Pixmap::new(w, h)?;
    let full = tiny_skia::Rect::from_xywh(0.0, 0.0, w as f32, h as f32)?;
    // The editor's checkerboard behind a see-through frame (15px squares).
    if let Some((base, alt)) = backdrop {
        under.fill(color(base));
        let mut paint = Paint::default();
        paint.set_color(color(alt));
        for cy in 0..h.div_ceil(15) {
            for cx in 0..w.div_ceil(15) {
                if (cx + cy) % 2 == 0 {
                    if let Some(r) = tiny_skia::Rect::from_xywh(cx as f32 * 15.0, cy as f32 * 15.0, 15.0, 15.0) {
                        under.fill_rect(r, &paint, Transform::identity(), None);
                    }
                }
            }
        }
    }
    match &s.fill {
        Fill::Transparent => {}
        Fill::Color(c) => under.fill(color(*c)),
        Fill::Gradient(a, b) => {
            let shader = LinearGradient::new(
                tiny_skia::Point::from_xy(0.0, 0.0),
                tiny_skia::Point::from_xy(w as f32, h as f32),
                vec![GradientStop::new(0.0, color(*a)), GradientStop::new(1.0, color(*b))],
                SpreadMode::Pad,
                Transform::identity(),
            );
            if let Some(shader) = shader {
                under.fill_rect(full, &Paint { shader, anti_alias: true, ..Default::default() }, Transform::identity(), None);
            }
        }
        Fill::Image(img) => {
            if let Some(src) = crate::effects::pixmap_from_rgba(img.width().max(1), img.height().max(1), img.as_raw()) {
                let scale = (w as f32 / src.width() as f32).max(h as f32 / src.height() as f32);
                let (dw, dh) = (src.width() as f32 * scale, src.height() as f32 * scale);
                let t = Transform::from_row(scale, 0.0, 0.0, scale, (w as f32 - dw) / 2.0, (h as f32 - dh) / 2.0);
                under.fill_rect(full, &Paint { shader: Pattern::new(src.as_ref(), SpreadMode::Pad, FilterQuality::Bicubic, 1.0, t), anti_alias: true, ..Default::default() }, Transform::identity(), None);
            }
        }
    }
    let box_path = rounded(layout.frame_box, s.corner_radius);
    // The shadow of the rounded box (`CreateCanvasShadow`): offset down, the shadow color with alpha scaled from 80.
    if s.shadow_radius > 0.0 {
        if let Some(path) = &box_path {
            let alpha = (s.shadow_color.a as f32 * SHADOW_ALPHA / DEFAULT_SHADOW_ALPHA).round().clamp(0.0, 255.0) as u8;
            let mut shadow = Pixmap::new(w, h)?;
            let mut paint = Paint::default();
            paint.set_color(color(s.shadow_color.with_alpha(alpha)));
            paint.anti_alias = true;
            shadow.fill_path(path, &paint, FillRule::Winding, Transform::from_translate(0.0, SHADOW_OFFSET_Y), None);
            let blurred = gaussian_blur(&shadow, radius_to_sigma(s.shadow_radius));
            under.draw_pixmap(0, 0, blurred.as_ref(), &PixmapPaint::default(), Transform::identity(), None);
        }
    }
    if let Some(path) = &box_path {
        let mut paint = Paint::default();
        paint.set_color(color(corner_color));
        paint.anti_alias = true;
        under.fill_path(path, &paint, FillRule::Winding, Transform::identity(), None);
    }
    // The over layer: everything outside the viewport-inside-the-box shape.
    let mut over = under.clone();
    if let Some(hole) = hole_mask(&layout, s) {
        let mut clear = Paint::default();
        clear.set_color(tiny_skia::Color::BLACK);
        clear.blend_mode = tiny_skia::BlendMode::DestinationOut;
        over.fill_rect(full, &clear, Transform::identity(), Some(&hole));
    }
    Some(Layers { layout, under, over })
}


/// Where the image shows: the viewport inside the rounded box.
fn hole_mask(layout: &Layout, s: &Settings) -> Option<tiny_skia::Mask> {
    let (w, h) = (layout.width, layout.height);
    let path = rounded(layout.frame_box, s.corner_radius)?;
    let vp = tiny_skia::Rect::from_ltrb(layout.viewport.left, layout.viewport.top, layout.viewport.right, layout.viewport.bottom)?;
    let mut hole = tiny_skia::Mask::new(w, h)?;
    hole.fill_path(&path, FillRule::Winding, true, Transform::identity());
    let mut vmask = tiny_skia::Mask::new(w, h)?;
    vmask.fill_path(&PathBuilder::from_rect(vp), FillRule::Winding, false, Transform::identity());
    for (a, b) in hole.data_mut().iter_mut().zip(vmask.data().iter()) {
        *a = ((*a as u16 * *b as u16 + 127) / 255) as u8;
    }
    Some(hole)
}
/// The flattened `image` in its background frame, as exported (`GetSnapshot` with the background on). `source` is
/// the image without annotations, for the smart padding border and the corner color.
pub fn compose(image: &RgbaImage, source: &RgbaImage, s: &Settings) -> RgbaImage {
    let insets = if s.smart_padding { smart_insets(source) } else { (0, 0, 0, 0) };
    let layout = layout(image.width(), image.height(), insets, s);
    let corner = source.get_pixel_checked(0, 0).map(|p| Rgba8 { r: p.0[0], g: p.0[1], b: p.0[2], a: p.0[3] }).unwrap_or(Rgba8::TRANSPARENT);
    let Some(Layers { mut under, .. }) = layers(layout, s, corner, None) else { return image.clone() };
    if let Some(img) = crate::effects::pixmap_from_rgba(image.width().max(1), image.height().max(1), image.as_raw()) {
        let clip = hole_mask(&layout, s);
        let t = Transform::from_translate(layout.image_origin.0, layout.image_origin.1);
        under.draw_pixmap(0, 0, img.as_ref(), &PixmapPaint { quality: FilterQuality::Nearest, ..Default::default() }, t, clip.as_ref());
    }
    RgbaImage::from_raw(under.width(), under.height(), crate::effects::rgba_from_pixmap(&under)).unwrap_or_else(|| image.clone())
}

/// The gradient presets (`BuildGradientPresets`): name and the two colors.
pub const GRADIENT_PRESETS: &[(&str, u32, u32)] = &[
    ("Sunset Glow", 0xFF7E5F, 0xFEB47B),
    ("Ocean Breeze", 0x2193B0, 0x6DD5ED),
    ("Skyline", 0x00C6FF, 0x0072FF),
    ("Peach Bloom", 0xED4264, 0xFFEDBC),
    ("Mint Fresh", 0x11998E, 0x38EF7D),
    ("Royal Blue", 0x396AFC, 0x2948FF),
    ("Warm Flame", 0xFF9A9E, 0xFAD0C4),
    ("Coral Candy", 0xFF9966, 0xFF5E62),
    ("Mango", 0xFFE259, 0xFFA751),
    ("Violet Dream", 0x4776E6, 0x8E54E9),
    ("Ruby Fire", 0xDD2476, 0xFF512F),
    ("Aqua Marine", 0x1A2980, 0x26D0CE),
    ("Instagram", 0x833AB4, 0xFD1D1D),
    ("Aurora Green", 0x00F260, 0x0575E6),
    ("Citrus Pop", 0xF7971E, 0xFFD200),
    ("Arctic Sky", 0x74EBD5, 0x9FACE6),
    ("Cherry Rush", 0xEB3349, 0xF45C43),
    ("Lavender Sky", 0xE0C3FC, 0x8EC5FC),
    ("Midnight City", 0x232526, 0x414345),
    ("Deep Space", 0x000428, 0x004E92),
    ("Lagoon", 0x43C6AC, 0x191654),
    ("Rose Gold", 0xEECDA3, 0xEF629F),
    ("Emerald Water", 0x348F50, 0x56B4D3),
    ("Lemon Lime", 0x56AB2F, 0xA8E063),
    ("Pink Haze", 0xEC008C, 0xFC6767),
    ("Slate", 0xBDC3C7, 0x2C3E50),
    ("Carbon Steel", 0x485563, 0x29323C),
    ("Purple Bliss", 0x8E2DE2, 0x4A00E0),
    ("Ember", 0xCB2D3E, 0xEF473A),
    ("Soft Lilac", 0xC471F5, 0xFA71CD),
    ("Blue Hour", 0x355C7D, 0x6C5B7B),
    ("Golden Hour", 0xF3904F, 0xFFD194),
    ("Watermelon", 0xFF5F6D, 0xFFC371),
    ("Sea Foam", 0x4CB8C4, 0x3CD3AD),
    ("Twilight Plum", 0x41295A, 0x2F0743),
    ("Candy Grape", 0xB24592, 0xF15F79),
    ("Fresh Mint", 0x76B852, 0x8DC26F),
    ("Polar Night", 0x283048, 0x859398),
    ("Tropical Sun", 0xF6D365, 0xFDA085),
    ("Blue Raspberry", 0x00B4DB, 0x0083B0),
    ("Rosewater", 0xE55D87, 0x5FC3E4),
    ("Copper Glow", 0xB79891, 0x94716B),
    ("Aurora Violet", 0x654EA3, 0xEAAFC8),
    ("Apple Mint", 0x5A3F37, 0x2C7744),
    ("Sunrise Peach", 0xF857A6, 0xFF5858),
    ("Iceberg", 0xC9FFBF, 0xFFAFBD),
    ("Nightfall", 0x141E30, 0x243B55),
    ("Electric Cyan", 0x0575E6, 0x00F260),
    ("Velvet Rose", 0xDA4453, 0x89216B),
    ("Desert Sand", 0xBA8B02, 0x181818),
    ("Cosmic Fusion", 0xFF00CC, 0x333399),
    ("Deep Ocean", 0x360033, 0x0B8793),
    ("Northern Lights", 0x43E97B, 0x38F9D7),
    ("Neon Glow", 0x4FACFE, 0x00F2FE),
    ("Burning Orange", 0xFF416C, 0xFF4B2B),
    ("Mystic Purple", 0x9D50BB, 0x6E48AA),
    ("Golden Sunset", 0xF12711, 0xF5AF19),
    ("Midnight Dark", 0x2C3E50, 0x3498DB),
    ("Cool Sky", 0x2980B9, 0x6DD5FA),
    ("Purple Love", 0xCC2B5E, 0x753A88),
];

#[cfg(test)]
mod tests {
    use super::*;

    fn settings() -> Settings {
        Settings { margin: 80.0, padding: 40.0, smart_padding: true, corner_radius: 20.0, shadow_radius: 30.0, shadow_color: Rgba8::argb(0x80000000), ratio: None, fill: Fill::Color(Rgba8::rgb(0x222222)) }
    }

    #[test]
    fn smart_insets_find_the_uniform_border() {
        let mut img = RgbaImage::from_pixel(100, 80, image::Rgba([250, 250, 250, 255]));
        for y in 10..60 {
            for x in 20..70 {
                img.put_pixel(x, y, image::Rgba([0, 0, 0, 255]));
            }
        }
        assert_eq!(smart_insets(&img), (20, 10, 30, 20));
        // Close to the corner color is still border.
        img.put_pixel(5, 5, image::Rgba([230, 230, 230, 255]));
        assert_eq!(smart_insets(&img), (20, 10, 30, 20));
        assert_eq!(smart_insets(&RgbaImage::from_pixel(10, 10, image::Rgba([1, 2, 3, 255]))), (0, 0, 0, 0));
    }

    #[test]
    fn layout_adds_padding_margin_and_ratio() {
        let s = settings();
        let l = layout(100, 50, (0, 0, 0, 0), &s);
        assert_eq!((l.width, l.height), (100 + 80 + 160, 50 + 80 + 160));
        assert_eq!(l.viewport, Rect::new(120.0, 120.0, 220.0, 170.0));
        assert_eq!(l.image_origin, (120.0, 120.0));
        // Smart padding crops the viewport and moves the image.
        let l = layout(100, 50, (10, 5, 20, 0), &s);
        assert_eq!(l.viewport, Rect::new(120.0, 120.0, 190.0, 165.0));
        assert_eq!(l.image_origin, (110.0, 115.0));
        // 1:1 adds height to a wide image: (100 + 160) x (50 + 160) needs 25 more on top and bottom.
        let l = layout(100, 50, (0, 0, 0, 0), &Settings { ratio: Some(1.0), ..s });
        assert_eq!((l.width, l.height), (340, 340));
        assert_eq!(l.viewport.top, 145.0);
    }

    #[test]
    fn compose_puts_the_image_in_its_frame() {
        let s = Settings { shadow_radius: 0.0, padding: 10.0, margin: 20.0, smart_padding: false, ..settings() };
        let img = RgbaImage::from_pixel(40, 30, image::Rgba([0, 200, 0, 255]));
        let out = compose(&img, &img, &s);
        assert_eq!(out.dimensions(), (40 + 20 + 40, 30 + 20 + 40));
        // The fill, the padding in the corner color, the image.
        assert_eq!(out.get_pixel(2, 2).0, [0x22, 0x22, 0x22, 255]);
        assert_eq!(out.get_pixel(25, 50).0, [0, 200, 0, 255]);
        assert_eq!(out.get_pixel(50, 45).0, [0, 200, 0, 255]);
        // A rounded corner of the box shows the fill.
        assert_eq!(out.get_pixel(20, 20).0, [0x22, 0x22, 0x22, 255]);
    }

    #[test]
    fn rounded_corners_clip_the_image_without_padding() {
        let s = Settings { shadow_radius: 0.0, padding: 0.0, margin: 10.0, smart_padding: false, corner_radius: 10.0, fill: Fill::Transparent, ..settings() };
        let img = RgbaImage::from_pixel(40, 40, image::Rgba([255, 0, 0, 255]));
        let out = compose(&img, &img, &s);
        assert_eq!(out.get_pixel(10, 10).0[3], 0, "the image's corner is cut");
        assert_eq!(out.get_pixel(30, 30).0, [255, 0, 0, 255]);
    }
}
