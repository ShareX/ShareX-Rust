//! Text shaping and rasterization for text annotations, with cosmic-text (system fonts, fallback, shaping)
//! and swash (glyph rasterization), so text renders the same on every platform and in exports.

use cosmic_text::{Attrs, Buffer, Family, FontSystem, Metrics, Shaping, Style, SwashCache, SwashContent, Weight};
use sharex_annotate::Rgba8;
use std::sync::{Mutex, OnceLock};
use tiny_skia::{Pixmap, PremultipliedColorU8};

/// Line height relative to the font size; Segoe UI's natural line spacing (ascent + descent + gap).
pub const LINE_HEIGHT: f32 = 1.33;

/// The number of lines of `text` laid out in `runs` layout lines. Text ending in a line ending has an empty line after
/// it, which the buffer leaves out; it counts, as a text box shows it, so the text's box grows when a line is started.
fn line_count(runs: usize, text: &str) -> usize {
    runs.max(1) + usize::from(text.ends_with(['\n', '\r']))
}

pub struct TextEngine {
    fonts: FontSystem,
    cache: SwashCache,
}

static ENGINE: OnceLock<Mutex<TextEngine>> = OnceLock::new();

/// The shared text engine. Loading system fonts takes a moment, so it starts on first use.
pub fn engine() -> &'static Mutex<TextEngine> {
    ENGINE.get_or_init(|| Mutex::new(TextEngine { fonts: FontSystem::new(), cache: SwashCache::new() }))
}

/// A copy of the system font database the shared engine loaded, so another crate (the Photo editor's text layers) can
/// look fonts up without scanning and parsing every font file a second time (#701). The faces keep their ids.
pub fn font_database() -> cosmic_text::fontdb::Database {
    engine().lock().unwrap_or_else(|e| e.into_inner()).fonts.db().clone()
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
        (width, line_count(lines, spec.text) as f32 * spec.size * LINE_HEIGHT)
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

/// Horizontal alignment of text lines.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineAlign {
    Left,
    Center,
    Right,
}

/// Laid-out text as glyph outlines.
pub struct TextOutline {
    /// Outlines with the layout box's top-left at (0, 0), y down, in the spec's units.
    pub path: Option<tiny_skia::Path>,
    pub width: f32,
    pub height: f32,
    /// The first line's baseline, from the top of the layout box.
    pub baseline: f32,
}

impl TextEngine {
    /// Width and height of `spec` wrapped at `max_width` (Avalonia `FormattedText` with `MaxTextWidth`).
    pub fn measure_wrapped(&mut self, spec: &TextSpec, max_width: Option<f32>) -> (f32, f32) {
        let buffer = self.buffer(spec, 1.0, max_width);
        let mut width: f32 = 0.0;
        let mut lines = 0;
        for run in buffer.layout_runs() {
            width = width.max(run.line_w);
            lines += 1;
        }
        (width, line_count(lines, spec.text) as f32 * spec.size * LINE_HEIGHT)
    }

    /// The glyph outlines of `spec`, wrapped at `max_width`, lines aligned within `max_width` (or the widest line).
    pub fn outline(&mut self, spec: &TextSpec, max_width: Option<f32>, align: LineAlign) -> TextOutline {
        use cosmic_text::Command;
        let buffer = self.buffer(spec, 1.0, max_width);
        let runs: Vec<(f32, f32, Vec<cosmic_text::LayoutGlyph>)> =
            buffer.layout_runs().map(|r| (r.line_y, r.line_w, r.glyphs.to_vec())).collect();
        let text_width = runs.iter().map(|r| r.1).fold(0.0f32, f32::max);
        let box_width = max_width.unwrap_or(text_width).max(text_width);
        let mut pb = tiny_skia::PathBuilder::new();
        for (line_y, line_w, glyphs) in &runs {
            let dx = match align {
                LineAlign::Left => 0.0,
                LineAlign::Center => (box_width - line_w) / 2.0,
                LineAlign::Right => box_width - line_w,
            };
            for g in glyphs {
                let physical = g.physical((0.0, 0.0), 1.0);
                let Some(commands) = self.cache.get_outline_commands(&mut self.fonts, physical.cache_key) else { continue };
                let ox = physical.x as f32 + dx;
                let oy = physical.y as f32 + line_y;
                // Outlines are y-up around the baseline.
                let p = |v: [f32; 2]| (ox + v[0], oy - v[1]);
                for c in commands {
                    match *c {
                        Command::MoveTo(v) => {
                            let (x, y) = p([v.x, v.y]);
                            pb.move_to(x, y);
                        }
                        Command::LineTo(v) => {
                            let (x, y) = p([v.x, v.y]);
                            pb.line_to(x, y);
                        }
                        Command::QuadTo(c1, v) => {
                            let (cx, cy) = p([c1.x, c1.y]);
                            let (x, y) = p([v.x, v.y]);
                            pb.quad_to(cx, cy, x, y);
                        }
                        Command::CurveTo(c1, c2, v) => {
                            let (ax, ay) = p([c1.x, c1.y]);
                            let (bx, by) = p([c2.x, c2.y]);
                            let (x, y) = p([v.x, v.y]);
                            pb.cubic_to(ax, ay, bx, by, x, y);
                        }
                        Command::Close => pb.close(),
                    }
                }
            }
        }
        let height = line_count(runs.len(), spec.text) as f32 * spec.size * LINE_HEIGHT;
        let baseline = runs.first().map_or(spec.size, |r| r.0);
        TextOutline { path: pb.finish(), width: text_width, height, baseline }
    }
}

/// One laid-out line of text being typed, for placing the caret and the selection over the drawn text.
#[derive(Clone, Debug, PartialEq)]
pub struct CaretLine {
    /// The line's top and height in the layout box.
    pub top: f32,
    pub height: f32,
    /// The byte range of the text on this line, without its line ending.
    pub start: usize,
    pub end: usize,
    /// Where the caret goes for each byte offset it can stop at on this line, in offset order: (offset, x).
    pub stops: Vec<(usize, f32)>,
}

/// Text laid out as [`TextEngine::outline`] lays it out, as caret positions.
#[derive(Clone, Debug, PartialEq)]
pub struct CaretLayout {
    pub lines: Vec<CaretLine>,
    /// The text's height, the outline's, which places the text in its box.
    pub height: f32,
    /// A space's width at the font size, for showing a selected line ending.
    pub space: f32,
}

impl CaretLayout {
    /// The line the caret at `offset` is on. An offset where a line wraps is the start of the next line.
    pub fn line_of(&self, offset: usize) -> usize {
        if let Some(i) = self.lines.iter().position(|l| l.start <= offset && offset < l.end) {
            return i;
        }
        self.lines.iter().rposition(|l| l.start <= offset).unwrap_or(0)
    }

    /// The x of the caret at `offset` on line `line`: the last stop at or before it.
    fn x_on(&self, line: usize, offset: usize) -> f32 {
        let l = &self.lines[line];
        l.stops.iter().rev().find(|(o, _)| *o <= offset).or(l.stops.first()).map_or(0.0, |s| s.1)
    }

    /// The caret at `offset`: its x, top and height in the layout box.
    pub fn caret(&self, offset: usize) -> (f32, f32, f32) {
        let i = self.line_of(offset);
        let l = &self.lines[i];
        (self.x_on(i, offset), l.top, l.height)
    }

    /// The byte offset nearest the layout box point (`x`, `y`). Past the end of a wrapped line it is the last offset
    /// before the wrap, as the wrap's offset shows at the start of the next line.
    pub fn hit(&self, x: f32, y: f32) -> usize {
        let Some(last) = self.lines.len().checked_sub(1) else { return 0 };
        let i = self.lines.iter().position(|l| y < l.top + l.height).unwrap_or(last);
        let line = &self.lines[i];
        let wrapped = self.lines.get(i + 1).is_some_and(|n| n.start == line.end) && line.stops.len() > 1;
        line.stops
            .iter()
            .filter(|s| !(wrapped && s.0 == line.end))
            .min_by(|a, b| (a.1 - x).abs().total_cmp(&(b.1 - x).abs()))
            .map_or(line.start, |s| s.0)
    }

    /// The selection of the byte range `range` as one rectangle per line, (left, top, right, bottom) in the layout box.
    /// A selected line ending shows as a space, so a selected empty line shows.
    pub fn selection(&self, range: std::ops::Range<usize>) -> Vec<(f32, f32, f32, f32)> {
        if range.is_empty() {
            return Vec::new();
        }
        let mut out = Vec::new();
        for (i, l) in self.lines.iter().enumerate() {
            let next = self.lines.get(i + 1).map(|n| n.start);
            // The line's own text and what follows it up to the next line (its line ending).
            let reach = next.unwrap_or(l.end).max(l.end);
            if range.end <= l.start || range.start >= reach.max(l.start + 1) {
                continue;
            }
            let (a, b) = (range.start.max(l.start), range.end.min(l.end));
            let (xa, xb) = (self.x_on(i, a), self.x_on(i, b.max(a)));
            let (left, mut right) = (xa.min(xb), xa.max(xb));
            if range.end > l.end && next.is_some_and(|n| n > l.end) {
                right += self.space;
            }
            if right > left {
                out.push((left, l.top, right, l.top + l.height));
            }
        }
        out
    }
}

impl TextEngine {
    /// The caret positions of `spec` laid out as [`Self::outline`] lays it out.
    pub fn caret_layout(&mut self, spec: &TextSpec, max_width: Option<f32>, align: LineAlign) -> CaretLayout {
        let buffer = self.buffer(spec, 1.0, max_width);
        let mut starts = Vec::with_capacity(buffer.lines.len());
        let mut offset = 0;
        for line in &buffer.lines {
            starts.push(offset);
            offset += line.text().len() + line.ending().as_str().len();
        }
        // Text ending in a line ending has an empty line after it, which the buffer leaves out.
        let ends_with_break = spec.text.ends_with(['\n', '\r']);
        let runs: Vec<(usize, f32, f32, Vec<cosmic_text::LayoutGlyph>)> =
            buffer.layout_runs().map(|r| (r.line_i, r.line_top, r.line_w, r.glyphs.to_vec())).collect();
        let line_height = spec.size * LINE_HEIGHT;
        let text_width = runs.iter().map(|r| r.2).fold(0.0f32, f32::max);
        let box_width = max_width.unwrap_or(text_width).max(text_width);
        let dx = |w: f32| match align {
            LineAlign::Left => 0.0,
            LineAlign::Center => (box_width - w) / 2.0,
            LineAlign::Right => box_width - w,
        };
        let mut lines: Vec<CaretLine> = Vec::with_capacity(runs.len() + 1);
        for (k, (line_i, top, line_w, glyphs)) in runs.iter().enumerate() {
            let base = starts.get(*line_i).copied().unwrap_or(0);
            let x0 = dx(*line_w);
            let mut stops: Vec<(usize, f32)> = Vec::with_capacity(glyphs.len() * 2 + 1);
            for g in glyphs {
                let (left, right) = (x0 + g.x, x0 + g.x + g.w);
                let (at_start, at_end) = if g.level.is_rtl() { (right, left) } else { (left, right) };
                stops.push((base + g.start, at_start));
                stops.push((base + g.end, at_end));
            }
            stops.sort_by_key(|s| s.0);
            stops.dedup_by_key(|s| s.0);
            // The last part of a buffer line takes the line's whole text, with any trailing spaces.
            let last_part = runs.get(k + 1).is_none_or(|n| n.0 != *line_i);
            let start = stops.first().map_or(base, |s| s.0);
            let end = if last_part { base + buffer.lines.get(*line_i).map_or(0, |l| l.text().len()) } else { stops.last().map_or(base, |s| s.0) };
            if stops.is_empty() {
                stops.push((base, x0));
            }
            lines.push(CaretLine { top: *top, height: line_height, start, end, stops });
        }
        if lines.is_empty() || ends_with_break {
            let top = lines.last().map_or(0.0, |l| l.top + l.height);
            let at = offset;
            lines.push(CaretLine { top, height: line_height, start: at, end: at, stops: vec![(at, dx(0.0))] });
        }
        let space = self.measure(&TextSpec { text: " ", ..spec.clone() }).0;
        let height = line_count(runs.len(), spec.text) as f32 * line_height;
        CaretLayout { lines, height, space }
    }
}

/// The installed font families the text engine can draw, sorted and without duplicates
/// (`BuildAvailableFontFamilies`). Loaded once.
pub fn font_families() -> &'static [String] {
    static FAMILIES: OnceLock<Vec<String>> = OnceLock::new();
    FAMILIES.get_or_init(|| {
        let engine = engine().lock().unwrap_or_else(|e| e.into_inner());
        let mut names: Vec<String> = engine.fonts.db().faces().filter_map(|f| f.families.first().map(|(n, _)| n.clone())).filter(|n| !n.trim().is_empty()).collect();
        names.sort_by_key(|n| n.to_lowercase());
        names.dedup_by(|a, b| a.eq_ignore_ascii_case(b));
        if names.is_empty() {
            names.push("Segoe UI".into());
        }
        names
    })
}

/// Whether `family`'s own font has glyphs for every letter of its name. Symbol fonts do not, so a font list shows their
/// names in the UI font instead, as Avalonia's glyph fallback does.
pub fn family_draws_own_name(family: &str) -> bool {
    static CACHE: OnceLock<Mutex<std::collections::HashMap<String, bool>>> = OnceLock::new();
    let cache = CACHE.get_or_init(Default::default);
    if let Some(&known) = cache.lock().unwrap_or_else(|e| e.into_inner()).get(family) {
        return known;
    }
    let mut engine = engine().lock().unwrap_or_else(|e| e.into_inner());
    let id = engine.fonts.db().faces().find(|f| f.families.iter().any(|(n, _)| n == family)).map(|f| f.id);
    let draws = id.and_then(|id| engine.fonts.get_font(id)).is_none_or(|font| {
        let face = font.rustybuzz();
        family.chars().filter(|c| !c.is_whitespace()).all(|c| face.glyph_index(c).is_some_and(|g| g.0 != 0))
    });
    drop(engine);
    cache.lock().unwrap_or_else(|e| e.into_inner()).insert(family.to_string(), draws);
    draws
}
