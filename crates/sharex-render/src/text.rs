//! Text shaping and rasterization for text annotations, with cosmic-text (system fonts, fallback, shaping)
//! and swash (glyph rasterization), so text renders the same on every platform and in exports.

use cosmic_text::{Attrs, Buffer, Family, FontSystem, Metrics, Shaping, Style, SwashCache, SwashContent, Weight};
use sharex_annotate::Rgba8;
use std::sync::{Mutex, OnceLock};
use tiny_skia::{Pixmap, PremultipliedColorU8};

/// Line height relative to the font size; Segoe UI's natural line spacing (ascent + descent + gap).
pub const LINE_HEIGHT: f32 = 1.33;

pub struct TextEngine {
    fonts: FontSystem,
    cache: SwashCache,
}

static ENGINE: OnceLock<Mutex<TextEngine>> = OnceLock::new();

/// The shared text engine. Loading system fonts takes a moment, so it starts on first use.
pub fn engine() -> &'static Mutex<TextEngine> {
    ENGINE.get_or_init(|| Mutex::new(TextEngine { fonts: FontSystem::new(), cache: SwashCache::new() }))
}

/// Text to lay out.
#[derive(Clone, Debug)]
pub struct TextSpec<'a> {
    pub text: &'a str,
    pub family: &'a str,
    pub size: f32,
    pub bold: bool,
    pub italic: bool,
}

impl TextEngine {
    fn buffer(&mut self, spec: &TextSpec, scale: f32, max_width: Option<f32>) -> Buffer {
        let size = (spec.size * scale).max(1.0);
        let mut buffer = Buffer::new(&mut self.fonts, Metrics::new(size, size * LINE_HEIGHT));
        let family = if spec.family.is_empty() { Family::SansSerif } else { Family::Name(spec.family) };
        let attrs = Attrs::new()
            .family(family)
            .weight(if spec.bold { Weight::BOLD } else { Weight::NORMAL })
            .style(if spec.italic { Style::Italic } else { Style::Normal });
        buffer.set_size(&mut self.fonts, max_width.map(|w| w * scale), None);
        buffer.set_text(&mut self.fonts, spec.text, &attrs, Shaping::Advanced);
        buffer.shape_until_scroll(&mut self.fonts, false);
        buffer
    }

    /// Width and height of the laid out text, in the spec's units.
    pub fn measure(&mut self, spec: &TextSpec) -> (f32, f32) {
        let buffer = self.buffer(spec, 1.0, None);
        let mut width: f32 = 0.0;
        let mut lines = 0;
        for run in buffer.layout_runs() {
            width = width.max(run.line_w);
            lines += 1;
        }
        (width, lines.max(1) as f32 * spec.size * LINE_HEIGHT)
    }

    /// Draws text with its layout box's top-left at (`x`, `y`) device pixels, scaled by `scale`.
    pub fn draw(&mut self, pixmap: &mut Pixmap, spec: &TextSpec, color: Rgba8, x: f32, y: f32, scale: f32) {
        let buffer = self.buffer(spec, scale, None);
        let (pw, ph) = (pixmap.width() as i32, pixmap.height() as i32);
        let runs: Vec<_> = buffer
            .layout_runs()
            .flat_map(|run| {
                let line_y = run.line_y;
                run.glyphs.iter().map(move |g| (g.physical((x, y), 1.0), line_y)).collect::<Vec<_>>()
            })
            .collect();
        for (glyph, line_y) in runs {
            let Some(image) = self.cache.get_image(&mut self.fonts, glyph.cache_key).as_ref() else { continue };
            let gx = glyph.x + image.placement.left;
            let gy = glyph.y + line_y as i32 - image.placement.top;
            let (gw, gh) = (image.placement.width as i32, image.placement.height as i32);
            let pixels = pixmap.pixels_mut();
            for row in 0..gh {
                let py = gy + row;
                if py < 0 || py >= ph {
                    continue;
                }
                for col in 0..gw {
                    let px = gx + col;
                    if px < 0 || px >= pw {
                        continue;
                    }
                    let i = (row * gw + col) as usize;
                    let (r, g, b, a) = match image.content {
                        SwashContent::Mask => (color.r, color.g, color.b, mul(image.data[i], color.a)),
                        SwashContent::Color => {
                            let d = &image.data[i * 4..i * 4 + 4];
                            (d[0], d[1], d[2], d[3])
                        }
                        SwashContent::SubpixelMask => {
                            let d = &image.data[i * 4..i * 4 + 4];
                            (color.r, color.g, color.b, mul(d[0].max(d[1]).max(d[2]), color.a))
                        }
                    };
                    if a == 0 {
                        continue;
                    }
                    let dst = &mut pixels[(py * pw + px) as usize];
                    *dst = blend(*dst, r, g, b, a);
                }
            }
        }
    }
}

fn mul(a: u8, b: u8) -> u8 {
    ((a as u32 * b as u32 + 127) / 255) as u8
}

/// Source-over of a straight color onto a premultiplied pixel.
fn blend(dst: PremultipliedColorU8, r: u8, g: u8, b: u8, a: u8) -> PremultipliedColorU8 {
    let inv = 255 - a as u32;
    let c = |s: u8, d: u8| ((s as u32 * a as u32 + 127) / 255 + (d as u32 * inv + 127) / 255).min(255) as u8;
    let out_a = (a as u32 + (dst.alpha() as u32 * inv + 127) / 255).min(255) as u8;
    PremultipliedColorU8::from_rgba(c(r, dst.red()).min(out_a), c(g, dst.green()).min(out_a), c(b, dst.blue()).min(out_a), out_a)
        .unwrap_or(dst)
}
