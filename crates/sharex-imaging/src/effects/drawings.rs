//! The Drawings effects (`Core/ImageEffects/Drawings`), with their helpers (`DrawingEffectHelpers`,
//! `DrawingEnums`). Border, Candy Cane Border and Fake Hair are Drawings effects too, but their files are in Filters.

mod images;
mod scatter;
mod text;

use super::helpers::*;
use super::skia::*;
use super::{effect, params, EffectCategory::*, EffectDefinition, Param, Values};
use image::RgbaImage;
use tiny_skia::{FillRule, LineCap, LineJoin, PathBuilder, Pixmap, Rect, Stroke, Transform};

/// `DrawingPlacement`, in its order (the option labels every placement parameter shows).
pub(super) const PLACEMENTS: &[&str] = &[
    "Top left",
    "Top center",
    "Top right",
    "Middle left",
    "Middle center",
    "Middle right",
    "Bottom left",
    "Bottom center",
    "Bottom right",
];

pub(super) fn definitions() -> Vec<EffectDefinition> {
    let mut all = vec![
        effect(
            "draw_background",
            "Background",
            "Draws a solid color background behind the image.",
            "image-effect/paint-bucket",
            Drawings,
            params![Param::color("color", "Color", [0, 0, 0, 255])],
            draw_background,
        ),
        effect(
            "draw_checkerboard",
            "Checkerboard",
            "Draws a checkerboard pattern behind the image.",
            "image-effect/checkerboard",
            Drawings,
            params![
                Param::int_number("size", "Size", 1, 100, 10),
                Param::color("color", "Color", [211, 211, 211, 255]),
                Param::color("color2", "Color 2", [255, 255, 255, 255]),
            ],
            draw_checkerboard,
        ),
        effect(
            "draw_line",
            "Line",
            "Draws a line on the image.",
            "image-editor/line",
            Drawings,
            params![
                Param::int_number("start_x", "Start X", -10000, 10000, 0),
                Param::int_number("start_y", "Start Y", -10000, 10000, 0),
                Param::int_number("end_x", "End X", -10000, 10000, 200),
                Param::int_number("end_y", "End Y", -10000, 10000, 0),
                Param::color("color", "Color", [255, 255, 255, 255]),
                Param::slider("thickness", "Thickness", 0.5, 100.0, 4.0),
            ],
            draw_line,
        ),
        effect(
            "draw_shape",
            "Shape",
            "Draws a shape on the image.",
            "image-effect/shapes",
            Drawings,
            params![
                Param::choice("shape", "Shape", &["Rectangle", "Rounded rectangle", "Ellipse", "Triangle", "Diamond"], 0),
                Param::choice("placement", "Placement", PLACEMENTS, 0),
                Param::int_number("offset_x", "Offset X", -10000, 10000, 0),
                Param::int_number("offset_y", "Offset Y", -10000, 10000, 0),
                Param::int_number("size_width", "Size width", -1, 10000, 100),
                Param::int_number("size_height", "Size height", -1, 10000, 100),
                Param::color("color", "Color", [255, 255, 255, 255]),
            ],
            draw_shape,
        ),
        effect(
            "gradient_overlay",
            "Gradient overlay",
            "Blends a two-color gradient overlay on the image.",
            "image-effect/paint-brush",
            Drawings,
            params![
                Param::color("color1", "Start color", [255, 0, 128, 255]),
                Param::color("color2", "End color", [0, 128, 255, 255]),
                Param::int_slider("angle", "Angle", 0, 360, 0),
                Param::slider("opacity", "Opacity", 0.0, 100.0, 50.0),
            ],
            gradient_overlay,
        ),
    ];
    all.extend(images::definitions());
    all.extend(scatter::definitions());
    all.extend(text::definitions());
    all
}

// ---------------------------------------------------------------------------------------------------------------------
// DrawingEffectHelpers

/// `DrawingEffectHelpers.GetPosition`: where an object of `object` size goes on a `background` with `placement`
/// (a `DrawingPlacement` index) and `offset`, which pushes it in from the edge it is placed against.
pub(super) fn get_position(placement: usize, offset: (i32, i32), background: (i32, i32), object: (i32, i32)) -> (i32, i32) {
    let mid_x = round_half_even(background.0 as f32 / 2.0 - object.0 as f32 / 2.0) as i32;
    let mid_y = round_half_even(background.1 as f32 / 2.0 - object.1 as f32 / 2.0) as i32;
    let right = background.0 - object.0;
    let bottom = background.1 - object.1;
    match placement {
        1 => (mid_x, offset.1),
        2 => (right - offset.0, offset.1),
        3 => (offset.0, mid_y),
        4 => (mid_x, mid_y),
        5 => (right - offset.0, mid_y),
        6 => (offset.0, bottom - offset.1),
        7 => (mid_x, bottom - offset.1),
        8 => (right - offset.0, bottom - offset.1),
        _ => offset,
    }
}

/// `Environment.ExpandEnvironmentVariables`: each `%NAME%` of a variable that exists is replaced by its value; other
/// text, and `%NAME%` of a variable that does not exist, is kept as it is (the closing `%` may open the next name).
pub(super) fn expand_environment(text: &str) -> String {
    expand_environment_with(text, |name| if name.is_empty() || name.contains(['=', '\0']) { None } else { std::env::var(name).ok() })
}

fn expand_environment_with(text: &str, lookup: impl Fn(&str) -> Option<String>) -> String {
    let mut result = String::with_capacity(text.len());
    let mut last = 0;
    while last < text.len() {
        let from = last + text[last..].chars().next().map_or(1, char::len_utf8);
        let Some(pos) = text[from..].find('%').map(|p| p + from) else { break };
        if text.as_bytes()[last] == b'%' {
            if let Some(value) = lookup(&text[last + 1..pos]) {
                result.push_str(&value);
                last = pos + 1;
                continue;
            }
        }
        result.push_str(&text[last..pos]);
        last = pos;
    }
    result.push_str(&text[last.min(text.len())..]);
    result
}

/// `DrawingEffectHelpers.ExpandVariables`: a path trimmed, its environment variables expanded.
pub(super) fn expand_variables(path: &str) -> String {
    if path.trim().is_empty() {
        return String::new();
    }
    expand_environment(path.trim())
}

/// An integer rectangle as left, top, right, bottom (`SKRectI`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct RectI {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl RectI {
    pub fn new(left: i32, top: i32, right: i32, bottom: i32) -> Self {
        Self { left, top, right, bottom }
    }

    pub fn width(&self) -> i32 {
        self.right - self.left
    }

    pub fn height(&self) -> i32 {
        self.bottom - self.top
    }

    /// `DrawingEffectHelpers.Contains(this, inner)`.
    pub fn contains(&self, inner: &RectI) -> bool {
        inner.left >= self.left && inner.top >= self.top && inner.right <= self.right && inner.bottom <= self.bottom
    }

    /// `DrawingEffectHelpers.Intersects`.
    pub fn intersects(&self, other: &RectI) -> bool {
        self.left < other.right && self.right > other.left && self.top < other.bottom && self.bottom > other.top
    }

    /// `DrawingEffectHelpers.Inflate`.
    pub fn inflate(&self, amount: i32) -> RectI {
        RectI::new(self.left - amount, self.top - amount, self.right + amount, self.bottom + amount)
    }
}

/// The source as a canvas to draw on (`source.Copy()` and `new SKCanvas(result)`).
fn canvas(source: &RgbaImage) -> Pixmap {
    to_pixmap(source)
}

/// A solid-color paint with antialiasing on or off.
pub(super) fn solid(c: Px, anti_alias: bool) -> tiny_skia::Paint<'static> {
    let mut p = paint(c);
    p.anti_alias = anti_alias;
    p
}

/// A stroke of `width` with `cap` and `join` (Skia's defaults: butt caps, miter joins with a limit of 4).
pub(super) fn stroke(width: f32, cap: LineCap, join: LineJoin) -> Stroke {
    Stroke { width, line_cap: cap, line_join: join, ..Stroke::default() }
}

/// `SKCanvas.DrawLine` with a stroking paint. A zero-length line with round caps is a dot, as in Skia.
pub(super) fn draw_line_px(canvas: &mut Pixmap, from: (f32, f32), to: (f32, f32), color: Px, s: &Stroke, ts: Transform) {
    let p = solid(color, true);
    if from == to {
        if s.line_cap == LineCap::Round {
            if let Some(dot) = PathBuilder::from_circle(from.0, from.1, s.width / 2.0) {
                canvas.fill_path(&dot, &p, FillRule::Winding, ts, None);
            }
        } else if s.line_cap == LineCap::Square {
            let h = s.width / 2.0;
            if let Some(r) = Rect::from_ltrb(from.0 - h, from.1 - h, from.0 + h, from.1 + h) {
                canvas.fill_path(&PathBuilder::from_rect(r), &p, FillRule::Winding, ts, None);
            }
        }
        return;
    }
    let mut pb = PathBuilder::new();
    pb.move_to(from.0, from.1);
    pb.line_to(to.0, to.1);
    if let Some(path) = pb.finish() {
        canvas.stroke_path(&path, &p, s, ts, None);
    }
}

/// `SKPath.AddRoundRect(rect, rx, ry)` (and `SKCanvas.DrawRoundRect`): radii scaled down to fit as `SKRRect` does,
/// a plain rectangle when either radius is zero. Corners are cubic quarter-ellipses (Skia uses conics; the two
/// differ by under 0.03% of the radius).
pub(super) fn round_rect_path(rect: Rect, rx: f32, ry: f32) -> Option<tiny_skia::Path> {
    let (w, h) = (rect.width(), rect.height());
    let (mut rx, mut ry) = (rx.max(0.0), ry.max(0.0));
    if w < rx + rx || h < ry + ry {
        let scale = (w / (rx + rx)).min(h / (ry + ry));
        rx *= scale;
        ry *= scale;
    }
    if rx <= 0.0 || ry <= 0.0 || !rx.is_finite() || !ry.is_finite() {
        return Some(PathBuilder::from_rect(rect));
    }
    const K: f32 = 0.552_284_8;
    let (l, t, r, b) = (rect.left(), rect.top(), rect.right(), rect.bottom());
    let (kx, ky) = (rx * K, ry * K);
    let mut pb = PathBuilder::new();
    pb.move_to(l + rx, t);
    pb.line_to(r - rx, t);
    pb.cubic_to(r - rx + kx, t, r, t + ry - ky, r, t + ry);
    pb.line_to(r, b - ry);
    pb.cubic_to(r, b - ry + ky, r - rx + kx, b, r - rx, b);
    pb.line_to(l + rx, b);
    pb.cubic_to(l + rx - kx, b, l, b - ry + ky, l, b - ry);
    pb.line_to(l, t + ry);
    pb.cubic_to(l, t + ry - ky, l + rx - kx, t, l + rx, t);
    pb.close();
    pb.finish()
}

// ---------------------------------------------------------------------------------------------------------------------
// The simple drawings

/// `DrawBackgroundEffect`: the color drawn first, the image over it.
fn draw_background(source: &RgbaImage, v: &Values) -> RgbaImage {
    let (w, h) = (source.width(), source.height());
    let mut out = Pixmap::new(w, h).expect("non-empty size");
    if let Some(rect) = Rect::from_xywh(0.0, 0.0, w as f32, h as f32) {
        out.fill_rect(rect, &solid(v.color("color"), true), Transform::identity(), None);
    }
    draw_layer(&mut out, &to_pixmap(source), 0, 0, Blend::SrcOver, 1.0);
    from_pixmap(&out)
}

/// `DrawCheckerboardEffect`: a repeating 2 x 2 pattern of `size` squares at the origin, the image over it.
fn draw_checkerboard(source: &RgbaImage, v: &Values) -> RgbaImage {
    let size = v.int("size").max(1) as usize;
    let premul = |c: Px| tiny_skia::ColorU8::from_rgba(c[0], c[1], c[2], c[3]).premultiply();
    let (c1, c2) = (premul(v.color("color")), premul(v.color("color2")));
    let (w, h) = (source.width(), source.height());
    let mut out = Pixmap::new(w, h).expect("non-empty size");
    for (i, p) in out.pixels_mut().iter_mut().enumerate() {
        let (x, y) = (i % w as usize, i / w as usize);
        *p = if (x / size + y / size) % 2 == 0 { c1 } else { c2 };
    }
    draw_layer(&mut out, &to_pixmap(source), 0, 0, Blend::SrcOver, 1.0);
    from_pixmap(&out)
}

/// `DrawLineEffect`: a round-capped line.
fn draw_line(source: &RgbaImage, v: &Values) -> RgbaImage {
    let thickness = v.f32("thickness");
    let color = v.color("color");
    if thickness <= 0.0 || color[3] == 0 {
        return source.clone();
    }
    let mut out = canvas(source);
    let from = (v.int("start_x") as f32, v.int("start_y") as f32);
    let to = (v.int("end_x") as f32, v.int("end_y") as f32);
    draw_line_px(&mut out, from, to, color, &stroke(thickness, LineCap::Round, LineJoin::Round), Transform::identity());
    from_pixmap(&out)
}

/// `DrawShapeEffect`: a filled shape of a size (-1: the image's) at a placement.
fn draw_shape(source: &RgbaImage, v: &Values) -> RgbaImage {
    let (sw, sh) = (source.width() as i32, source.height() as i32);
    let resolve = |value: i32, full: i32| if value == -1 { full } else { value };
    let width = resolve(v.int("size_width"), sw);
    let height = resolve(v.int("size_height"), sh);
    let color = v.color("color");
    if width <= 0 || height <= 0 || color[3] == 0 {
        return source.clone();
    }
    let (x, y) = get_position(v.choice("placement"), (v.int("offset_x"), v.int("offset_y")), (sw, sh), (width, height));
    let Some(rect) = Rect::from_ltrb(x as f32, y as f32, (x + width) as f32, (y + height) as f32) else {
        return source.clone();
    };
    let (mid_x, mid_y) = ((rect.left() + rect.right()) / 2.0, (rect.top() + rect.bottom()) / 2.0);
    let path = match v.choice("shape") {
        1 => {
            let radius = 1f32.max(rect.width().min(rect.height()) * 0.2);
            round_rect_path(rect, radius, radius)
        }
        2 => PathBuilder::from_oval(rect),
        3 => {
            let mut pb = PathBuilder::new();
            pb.move_to(mid_x, rect.top());
            pb.line_to(rect.right(), rect.bottom());
            pb.line_to(rect.left(), rect.bottom());
            pb.close();
            pb.finish()
        }
        4 => {
            let mut pb = PathBuilder::new();
            pb.move_to(mid_x, rect.top());
            pb.line_to(rect.right(), mid_y);
            pb.line_to(mid_x, rect.bottom());
            pb.line_to(rect.left(), mid_y);
            pb.close();
            pb.finish()
        }
        _ => Some(PathBuilder::from_rect(rect)),
    };
    let mut out = canvas(source);
    if let Some(path) = path {
        out.fill_path(&path, &solid(color, true), FillRule::Winding, Transform::identity(), None);
    }
    from_pixmap(&out)
}

/// `GradientOverlayImageEffect`: a two-color linear gradient across the diagonal at `angle`, blended with Overlay.
fn gradient_overlay(source: &RgbaImage, v: &Values) -> RgbaImage {
    let alpha = (v.f32("opacity") / 100.0).clamp(0.0, 1.0);
    if alpha <= 0.0 {
        return source.clone();
    }
    let (w, h) = (source.width() as f32, source.height() as f32);
    let (cx, cy) = (w / 2.0, h / 2.0);
    let rad = v.int("angle") as f32 * std::f32::consts::PI / 180.0;
    let diagonal = (w * w + h * h).sqrt() / 2.0;
    let start = tiny_skia::Point::from_xy(cx - rad.cos() * diagonal, cy - rad.sin() * diagonal);
    let end = tiny_skia::Point::from_xy(cx + rad.cos() * diagonal, cy + rad.sin() * diagonal);
    let fade = |c: Px| with_alpha(c, (c[3] as f32 * alpha) as u8);
    let stops = vec![tiny_skia::GradientStop::new(0.0, color(fade(v.color("color1")))), tiny_skia::GradientStop::new(1.0, color(fade(v.color("color2"))))];
    let Some(shader) = tiny_skia::LinearGradient::new(start, end, stops, tiny_skia::SpreadMode::Pad, Transform::identity()) else {
        return source.clone();
    };
    // tiny-skia's Overlay overflows its 16-bit pipeline (a panic in debug builds), so the gradient is drawn into a layer
    // and blended here.
    let p = tiny_skia::Paint { shader, anti_alias: false, ..Default::default() };
    let mut layer = Pixmap::new(source.width(), source.height()).expect("non-empty size");
    if let Some(rect) = Rect::from_xywh(0.0, 0.0, w, h) {
        layer.fill_rect(rect, &p, Transform::identity(), None);
    }
    let mut out = canvas(source);
    for (d, s) in out.pixels_mut().iter_mut().zip(layer.pixels()) {
        *d = overlay_premul(*s, *d);
    }
    from_pixmap(&out)
}

/// Skia's `Overlay` blend of a premultiplied source pixel onto a premultiplied destination pixel.
fn overlay_premul(s: tiny_skia::PremultipliedColorU8, d: tiny_skia::PremultipliedColorU8) -> tiny_skia::PremultipliedColorU8 {
    let f = |c: u8| c as f32 / 255.0;
    let (sa, da) = (f(s.alpha()), f(d.alpha()));
    let channel = |sc: u8, dc: u8| {
        let (sc, dc) = (f(sc), f(dc));
        let base = sc * (1.0 - da) + dc * (1.0 - sa);
        if 2.0 * dc <= da { base + 2.0 * sc * dc } else { base + sa * da - 2.0 * (da - dc) * (sa - sc) }
    };
    let a = sa + da - sa * da;
    let to = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    let a8 = to(a);
    let (r, g, b) = (to(channel(s.red(), d.red())).min(a8), to(channel(s.green(), d.green())).min(a8), to(channel(s.blue(), d.blue())).min(a8));
    tiny_skia::PremultipliedColorU8::from_rgba(r, g, b, a8).unwrap_or(d)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An opaque 16 x 12 gradient.
    pub(super) fn sample() -> RgbaImage {
        RgbaImage::from_fn(16, 12, |x, y| image::Rgba([(x * 15) as u8, (y * 20) as u8, 90, 255]))
    }

    pub(super) fn run(id: &str, src: &RgbaImage, set: &[(&str, super::super::Value)]) -> RgbaImage {
        let d = definitions().into_iter().find(|d| d.id == id).expect("effect exists");
        let mut v = d.defaults();
        for (k, value) in set {
            assert!(v.index_of(k).is_some(), "{id} has {k}");
            v.set_key(k, value.clone());
        }
        d.apply(src, &v)
    }

    #[test]
    fn every_effect_runs_at_its_defaults_and_keeps_the_size() {
        let defs = definitions();
        assert_eq!(defs.len(), 13);
        for d in &defs {
            assert_eq!(d.category, Drawings, "{}", d.id);
            for src in [sample(), RgbaImage::from_pixel(1, 1, image::Rgba([10, 20, 30, 255])), RgbaImage::new(3, 2)] {
                let out = d.apply(&src, &d.defaults());
                assert_eq!(out.dimensions(), src.dimensions(), "{}", d.id);
            }
        }
    }

    #[test]
    fn drawing_effects_change_the_image_and_file_effects_without_a_file_do_not() {
        let src = RgbaImage::from_fn(64, 48, |x, y| image::Rgba([(x * 3) as u8, (y * 4) as u8, 60, if x < 8 { 0 } else { 255 }]));
        for id in ["draw_background", "draw_checkerboard", "draw_line", "draw_shape", "gradient_overlay", "confetti", "snowflakes", "fake_cursor", "draw_text", "text_watermark"] {
            assert_ne!(run(id, &src, &[]), src, "{id} draws something");
        }
        for id in ["draw_image", "draw_background_image", "draw_particles"] {
            assert_eq!(run(id, &src, &[]), src, "{id} without a file keeps the image");
        }
    }

    #[test]
    fn background_and_checkerboard_go_behind_the_image() {
        use super::super::Value;
        let mut src = RgbaImage::from_pixel(4, 4, image::Rgba([200, 100, 50, 255]));
        src.put_pixel(0, 0, image::Rgba([0, 0, 0, 0]));
        let out = run("draw_background", &src, &[("color", Value::Color([0, 0, 255, 255]))]);
        assert_eq!(out.get_pixel(0, 0).0, [0, 0, 255, 255]);
        assert_eq!(out.get_pixel(1, 0).0, [200, 100, 50, 255]);

        let clear = RgbaImage::new(5, 3);
        let out = run("draw_checkerboard", &clear, &[("size", Value::Number(2.0))]);
        let (c1, c2) = ([211, 211, 211, 255], [255, 255, 255, 255]);
        assert_eq!([out.get_pixel(0, 0).0, out.get_pixel(1, 1).0, out.get_pixel(2, 0).0, out.get_pixel(2, 2).0, out.get_pixel(4, 1).0], [c1, c1, c2, c1, c1]);
    }

    #[test]
    fn shapes_and_lines_fill_where_the_csharp_draws_them() {
        use super::super::Value;
        let src = RgbaImage::from_pixel(40, 30, image::Rgba([0, 0, 0, 255]));
        let white = [255, 255, 255, 255];
        // A 10 x 6 rectangle at the bottom right, pushed in by (2, 3).
        let out = run(
            "draw_shape",
            &src,
            &[("placement", Value::Choice(8)), ("offset_x", Value::Number(2.0)), ("offset_y", Value::Number(3.0)), ("size_width", Value::Number(10.0)), ("size_height", Value::Number(6.0))],
        );
        assert_eq!(out.get_pixel(28, 21).0, white);
        assert_eq!(out.get_pixel(37, 26).0, white);
        assert_eq!(out.get_pixel(38, 26).0, [0, 0, 0, 255]);
        assert_eq!(out.get_pixel(27, 21).0, [0, 0, 0, 255]);
        // Width -1 is the image width.
        let out = run("draw_shape", &src, &[("size_width", Value::Number(-1.0)), ("size_height", Value::Number(2.0))]);
        assert_eq!(out.get_pixel(39, 1).0, white);
        assert_eq!(out.get_pixel(39, 2).0, [0, 0, 0, 255]);
        // A 4 px line along y = 10 covers rows 8 and 11 and not 12.
        let out = run("draw_line", &src, &[("start_x", Value::Number(5.0)), ("start_y", Value::Number(10.0)), ("end_x", Value::Number(30.0)), ("end_y", Value::Number(10.0))]);
        assert_eq!(out.get_pixel(15, 8).0, white);
        assert_eq!(out.get_pixel(15, 11).0, white);
        assert_eq!(out.get_pixel(15, 12).0, [0, 0, 0, 255]);
    }

    #[test]
    fn gradient_overlay_at_zero_opacity_keeps_the_image() {
        use super::super::Value;
        let src = sample();
        assert_eq!(run("gradient_overlay", &src, &[("opacity", Value::Number(0.0))]), src);
        // Overlay of a color onto black keeps black.
        let black = RgbaImage::from_pixel(8, 8, image::Rgba([0, 0, 0, 255]));
        assert_eq!(run("gradient_overlay", &black, &[("opacity", Value::Number(100.0))]), black);
    }

    #[test]
    fn placement_matches_get_position() {
        let bg = (100, 50);
        let obj = (21, 10);
        let off = (3, 4);
        let expected = [(3, 4), (40, 4), (76, 4), (3, 20), (40, 20), (76, 20), (3, 36), (40, 36), (76, 36)];
        for (placement, want) in expected.iter().enumerate() {
            assert_eq!(get_position(placement, off, bg, obj), *want, "placement {placement}");
        }
        // Math.Round halves to even: 50 / 2 - 15 / 2 = 17.5 -> 18, 51 / 2 - 16 / 2 = 17.5 -> 18, 3 / 2 - 0 = 1.5 -> 2.
        assert_eq!(get_position(4, (0, 0), (50, 51), (15, 16)), (18, 18));
        assert_eq!(get_position(4, (0, 0), (5, 3), (0, 2)), (2, 0));
    }

    #[test]
    fn rectangles_follow_the_csharp_helpers() {
        let a = RectI::new(0, 0, 10, 10);
        assert!(a.contains(&RectI::new(0, 0, 10, 10)));
        assert!(!a.contains(&RectI::new(-1, 0, 9, 10)));
        assert!(a.intersects(&RectI::new(9, 9, 12, 12)));
        assert!(!a.intersects(&RectI::new(10, 0, 12, 10)));
        assert_eq!(a.inflate(2), RectI::new(-2, -2, 12, 12));
    }

    #[test]
    fn environment_variables_expand_like_dotnet() {
        let lookup = |name: &str| match name {
            "A" => Some("x".to_string()),
            "PATHY" => Some(r"C:\p".to_string()),
            _ => None,
        };
        let e = |s: &str| expand_environment_with(s, lookup);
        assert_eq!(e("%A%"), "x");
        assert_eq!(e("a%A%b%A%c"), "axbxc");
        assert_eq!(e(r"%PATHY%\f.png"), r"C:\p\f.png");
        assert_eq!(e("%NOPE%"), "%NOPE%");
        assert_eq!(e("%NOPE%A%"), "%NOPEx", "the closing % of a missing name opens the next one");
        assert_eq!(e("100%"), "100%");
        assert_eq!(e("%%A%"), "%x", "checked against .NET");
        assert_eq!(e("ü%A%ö"), "üxö");
        assert_eq!(e("%width"), "%width");
        assert_eq!(expand_variables("   "), "");
        assert_eq!(expand_variables("  a.png "), "a.png");
    }

    #[test]
    fn round_rect_radii_are_scaled_to_fit() {
        let rect = Rect::from_xywh(0.0, 0.0, 10.0, 4.0).unwrap();
        let path = round_rect_path(rect, 5.0, 5.0).unwrap();
        let b = path.bounds();
        assert_eq!((b.left(), b.top(), b.right(), b.bottom()), (0.0, 0.0, 10.0, 4.0));
        assert_eq!(round_rect_path(rect, 0.0, 0.0).unwrap().len(), PathBuilder::from_rect(rect).len());
    }
}
