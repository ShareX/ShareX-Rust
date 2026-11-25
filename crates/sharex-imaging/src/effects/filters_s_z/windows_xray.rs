//! Windows 11, Woodcut print, X-ray scan.

use super::draw::*;
use super::prelude::*;
use tiny_skia::{FillRule, LineCap, Mask, Paint, Pixmap, PixmapPaint, Point, Rect, Transform};

pub(super) fn definitions() -> Vec<EffectDefinition> {
    vec![
        effect(
            "windows11_window",
            "Windows 11",
            "Wraps the image in a Windows 11-style window frame with a title bar and window controls.",
            "app/monitor",
            Filters,
            params![
                Param::text("title", "Title", ""),
                Param::int_slider("corner_radius", "Corner radius", 0, 16, 8),
                Param::toggle("dark_mode", "Dark mode", false),
                Param::int_slider("shadow_size", "Shadow size", 0, 60, 16),
                Param::int_slider("padding", "Padding", 0, 100, 20),
            ],
            windows11,
        ),
        effect(
            "woodcut_print",
            "Woodcut Print",
            "Simulates a woodcut or linocut print style.",
            "image-effect/axe",
            Filters,
            params![
                Param::slider("threshold", "Threshold", 0.0, 100.0, 50.0),
                Param::slider("edge_strength", "Edge Strength", 0.0, 100.0, 60.0),
                Param::slider("grain_amount", "Wood Grain", 0.0, 100.0, 30.0),
                Param::color("ink_color", "Ink Color", [15, 10, 5, 255]),
                Param::color("paper_color", "Paper Color", [235, 225, 200, 255]),
            ],
            woodcut_print,
        ),
        effect(
            "x_ray_scan",
            "X-ray scan",
            "Simulates an X-ray scan with edge detection and glow effects.",
            "app/scan-eye",
            Filters,
            params![
                Param::slider("contrast", "Contrast", 0.0, 100.0, 70.0),
                Param::slider("glow", "Glow", 0.0, 100.0, 60.0),
                Param::slider("edge_boost", "Edge boost", 0.0, 100.0, 68.0),
                Param::slider("scanlines", "Scanlines", 0.0, 100.0, 40.0),
                Param::slider("noise", "Noise", 0.0, 100.0, 14.0),
            ],
            x_ray_scan,
        ),
    ]
}

// ---------------------------------------------------------------------------------------------------------------------
// Windows 11

const TITLE_BAR_HEIGHT: i32 = 32;
const BUTTON_WIDTH: f32 = 46.0;
const BUTTON_HEIGHT: f32 = 32.0;
const WHITE: Px = [255, 255, 255, 255];

fn windows11(source: &RgbaImage, v: &Values) -> RgbaImage {
    let corner = v.int("corner_radius").clamp(0, 16) as f32;
    let shadow = v.int("shadow_size").clamp(0, 60);
    let padding = v.int("padding").clamp(0, 100);
    let dark = v.bool("dark_mode");
    let (ww, wh) = (source.width() as i32, TITLE_BAR_HEIGHT + source.height() as i32);
    let (tw, th) = (ww + padding * 2 + shadow * 2, wh + padding * 2 + shadow * 2);
    let mut canvas = Pixmap::new(tw as u32, th as u32).expect("non-empty size");
    let wx = (padding + shadow) as f32;
    let wy = (padding + shadow) as f32;
    let (wwf, whf) = (ww as f32, wh as f32);
    let Some(window) = round_rect(wx, wy, wwf, whf, corner) else { return source.clone() };
    if shadow > 0 {
        fill_path_blurred(&mut canvas, &window, [0, 0, 0, 40], shadow as f32 / 2.5, Transform::identity());
    }
    let mask = clip_mask(tw as u32, th as u32, &window);
    let mask = mask.as_ref();
    let title_color: Px = if dark { [32, 32, 32, 255] } else { [243, 243, 243, 255] };
    let tbh = TITLE_BAR_HEIGHT as f32;
    fill_rect_masked(&mut canvas, wx, wy, wwf, tbh, &paint(title_color), mask);
    let border_color: Px = if dark { [50, 50, 50, 255] } else { [229, 229, 229, 255] };
    draw_line(&mut canvas, wx, wy + tbh, wx + wwf, wy + tbh, 1.0, LineCap::Butt, &paint(border_color), mask);
    let icon_color: Px = if dark { [200, 200, 200, 255] } else { [90, 90, 90, 255] };
    let right = wx + wwf;
    let buttons: [(f32, Px, Px, u8); 3] = [
        (right - BUTTON_WIDTH, [196, 43, 28, 255], WHITE, 0),
        (right - BUTTON_WIDTH * 2.0, title_color, icon_color, 1),
        (right - BUTTON_WIDTH * 3.0, title_color, icon_color, 2),
    ];
    for (x, bg, icon, kind) in buttons {
        fill_rect_masked(&mut canvas, x, wy, BUTTON_WIDTH, BUTTON_HEIGHT, &paint(bg), mask);
        let (cx, cy, half) = (x + BUTTON_WIDTH / 2.0, wy + BUTTON_HEIGHT / 2.0, 5.0);
        let p = paint(if kind == 0 { WHITE } else { icon });
        match kind {
            0 => {
                draw_line(&mut canvas, cx - half, cy - half, cx + half, cy + half, 1.0, LineCap::Round, &p, mask);
                draw_line(&mut canvas, cx + half, cy - half, cx - half, cy + half, 1.0, LineCap::Round, &p, mask);
            }
            1 => {
                stroke_rect_frame(&mut canvas, cx - half, cy - half, 10.0, 10.0, 1.0, &p, mask);
            }
            _ => draw_line(&mut canvas, cx - half, cy, cx + half, cy, 1.0, LineCap::Round, &p, mask),
        }
    }
    let title = v.text("title");
    if !title.trim().is_empty() {
        let text_color: Px = if dark { [220, 220, 220, 255] } else { [50, 50, 50, 255] };
        let t = text_path(title, "Segoe UI", 12.0, false, false);
        if let Some(path) = &t.path {
            let (x, y) = (wx + 12.0, wy + tbh / 2.0 + 12.0 / 3.0);
            canvas.fill_path(path, &paint(text_color), FillRule::Winding, Transform::from_translate(x, y - t.baseline), mask);
        }
    }
    let src = to_pixmap(source);
    canvas.draw_pixmap(wx as i32, (wy + tbh) as i32, src.as_ref(), &PixmapPaint::default(), Transform::identity(), mask);
    let window_border: Px = if dark { [60, 60, 60, 160] } else { [200, 200, 200, 160] };
    if corner > 0.0 {
        let stroke = tiny_skia::Stroke { width: 1.0, ..Default::default() };
        canvas.stroke_path(&window, &paint(window_border), &stroke, Transform::identity(), None);
    } else {
        // A round rectangle without radii is drawn as a rectangle (`SkDraw::drawRRect`).
        stroke_rect_frame(&mut canvas, wx, wy, wwf, whf, 1.0, &paint(window_border), None);
    }
    if !dark {
        let shader = tiny_skia::LinearGradient::new(
            Point::from_xy(wx, wy),
            Point::from_xy(wx, wy + 2.0),
            vec![tiny_skia::GradientStop::new(0.0, color([255, 255, 255, 80])), tiny_skia::GradientStop::new(1.0, color([255, 255, 255, 0]))],
            tiny_skia::SpreadMode::Pad,
            Transform::identity(),
        );
        if let Some(shader) = shader {
            let p = Paint { shader, anti_alias: true, ..Default::default() };
            fill_rect_masked(&mut canvas, wx, wy, wwf, 2.0, &p, mask);
        }
    }
    from_pixmap(&canvas)
}

fn fill_rect_masked(target: &mut Pixmap, x: f32, y: f32, w: f32, h: f32, paint: &Paint, mask: Option<&Mask>) {
    if let Some(r) = Rect::from_xywh(x, y, w, h) {
        target.fill_rect(r, paint, Transform::identity(), mask);
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Woodcut print

fn woodcut_print(source: &RgbaImage, v: &Values) -> RgbaImage {
    let threshold = v.f32("threshold").clamp(0.0, 100.0) / 100.0;
    let edge_weight = v.f32("edge_strength").clamp(0.0, 100.0) / 100.0;
    let grain_weight = v.f32("grain_amount").clamp(0.0, 100.0) / 100.0;
    let s = Src::new(source);
    let (w, h) = (s.w, s.h);
    let lum: Vec<f32> = s
        .px
        .iter()
        .map(|&c| {
            let c = skia_px(c);
            (0.299 * c[0] as f32 + 0.587 * c[1] as f32 + 0.114 * c[2] as f32) / 255.0
        })
        .collect();
    let phases: Option<Vec<f32>> = (grain_weight > 0.001).then(|| {
        let mut rng = 7919i32;
        (0..h)
            .map(|_| {
                rng = xorshift(rng);
                (rng & 0x7FFF_FFFF) as f32 / i32::MAX as f32 * std::f32::consts::PI * 2.0
            })
            .collect()
    });
    let ink = v.color("ink_color");
    let paper = v.color("paper_color");
    let ink = [ink[0] as f32 / 255.0, ink[1] as f32 / 255.0, ink[2] as f32 / 255.0];
    let paper = [paper[0] as f32 / 255.0, paper[1] as f32 / 255.0, paper[2] as f32 / 255.0];
    par_rows(w, h, |y, row| {
        let fy = y as f32;
        for (x, out) in row.iter_mut().enumerate() {
            let l = lum[y * w + x];
            let e = if y >= 1 && y + 1 < h && x >= 1 && x + 1 < w {
                let p = |dx: usize, dy: usize| lum[(y + dy - 1) * w + (x + dx - 1)];
                let gx = -p(0, 0) + p(2, 0) - 2.0 * p(0, 1) + 2.0 * p(2, 1) - p(0, 2) + p(2, 2);
                let gy = -p(0, 0) - 2.0 * p(1, 0) - p(2, 0) + p(0, 2) + 2.0 * p(1, 2) + p(2, 2);
                (gx * gx + gy * gy).sqrt()
            } else {
                0.0
            };
            let g = match &phases {
                Some(ph) => {
                    let phase = ph[y];
                    let wave = (x as f32 * 0.08 + phase).sin() * 0.5 + 0.5;
                    let fine = (x as f32 * 0.3 + fy * 0.15 + phase * 2.0).sin() * 0.5 + 0.5;
                    wave * 0.6 + fine * 0.4
                }
                None => 0.0,
            };
            let local = threshold + (g - 0.5) * grain_weight * 0.4;
            let score = l - e * edge_weight;
            let is_ink = if score < local - 0.05 {
                1.0
            } else if score > local + 0.05 {
                0.0
            } else {
                1.0 - (score - (local - 0.05)) / 0.1
            };
            let ch = |i: usize| round_half_even((ink[i] * is_ink + paper[i] * (1.0 - is_ink)).clamp(0.0, 1.0) * 255.0) as u8;
            *out = [ch(0), ch(1), ch(2), s.px[y * w + x][3]];
        }
    })
}

// ---------------------------------------------------------------------------------------------------------------------
// X-ray scan

fn x_ray_scan(source: &RgbaImage, v: &Values) -> RgbaImage {
    let contrast = v.f32("contrast").clamp(0.0, 100.0) / 100.0;
    let glow = v.f32("glow").clamp(0.0, 100.0) / 100.0;
    let edge_boost = v.f32("edge_boost").clamp(0.0, 100.0) / 100.0;
    let scanlines = v.f32("scanlines").clamp(0.0, 100.0) / 100.0;
    let noise = v.f32("noise").clamp(0.0, 100.0) / 100.0;
    let s = Src::new(source);
    let (w, h) = (s.w, s.h);
    let lum = |x: usize, y: usize| luminance(px_at(&s, x, y)) / 255.0;
    par_rows(w, h, |y, row| {
        let scan = 1.0 - scanlines * 0.16 * (0.5 + 0.5 * (y as f32 * std::f32::consts::PI).sin());
        for (x, out) in row.iter_mut().enumerate() {
            let src = px_at(&s, x, y);
            let l = luminance(src) / 255.0;
            let left = lum(x.saturating_sub(1), y);
            let right = lum((x + 1).min(w - 1), y);
            let top = lum(x, y.saturating_sub(1));
            let bottom = lum(x, (y + 1).min(h - 1));
            let edge = clamp01(((right - left).abs() + (bottom - top).abs()) * (0.85 + edge_boost * 1.45));
            let density = clamp01(1.0 - l).powf(1.85 - contrast * 1.25);
            let energy = clamp01(density * 0.48 + edge * 0.92);
            let glow_mask = clamp01(edge * (0.25 + glow * 0.95) + energy * glow * 0.18);
            let grain = (hash01(x as i32, y as i32, 8849) * 2.0 - 1.0) * noise * 0.08;
            let r = clamp01((energy * 0.14 + glow_mask * 0.08 + grain * 0.30) * scan);
            let g = clamp01((energy * 0.72 + glow_mask * 0.16 + grain * 0.40) * scan);
            let b = clamp01((energy * 1.00 + glow_mask * 0.26 + grain * 0.48) * scan);
            *out = [to_byte(r * 255.0), to_byte(g * 255.0), to_byte(b * 255.0), src[3]];
        }
    })
}
