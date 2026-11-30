//! Text layers: point and paragraph text, horizontal and vertical, with a transform around the block
//! (`Core/TextLayer.cs`).

use tiny_skia::{LineCap, Path, PathBuilder, Pixmap, Stroke, Transform};

use crate::color::Color;
use crate::font::{DEFAULT_FAMILY, Font};
use crate::geometry::{Matrix, Point, Rect, RectI, Size};
use crate::shape::paint;
use crate::surface::{copy_into, new_pixmap};

/// Paragraph alignment (`TextAlignment`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum TextAlignment {
    #[default]
    Left,
    Center,
    Right,
    Justify,
}

impl TextAlignment {
    /// Every member, in the C# enum's order (its numbers).
    pub const ALL: [TextAlignment; 4] = [TextAlignment::Left, TextAlignment::Center, TextAlignment::Right, TextAlignment::Justify];

    pub fn id(self) -> &'static str {
        match self {
            TextAlignment::Left => "Left",
            TextAlignment::Center => "Center",
            TextAlignment::Right => "Right",
            TextAlignment::Justify => "Justify",
        }
    }

    pub fn from_id(id: &str) -> Option<TextAlignment> {
        [TextAlignment::Left, TextAlignment::Center, TextAlignment::Right, TextAlignment::Justify].into_iter().find(|a| a.id() == id)
    }
}

/// Text antialiasing (`TextAntiAlias`); only None draws aliased, Sharp and Crisp hint fully in C#.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum TextAntiAlias {
    None,
    Sharp,
    Crisp,
    Strong,
    #[default]
    Smooth,
}

impl TextAntiAlias {
    /// Every member, in the C# enum's order (its numbers).
    pub const ALL: [TextAntiAlias; 5] = [TextAntiAlias::None, TextAntiAlias::Sharp, TextAntiAlias::Crisp, TextAntiAlias::Strong, TextAntiAlias::Smooth];

    pub fn id(self) -> &'static str {
        match self {
            TextAntiAlias::None => "None",
            TextAntiAlias::Sharp => "Sharp",
            TextAntiAlias::Crisp => "Crisp",
            TextAntiAlias::Strong => "Strong",
            TextAntiAlias::Smooth => "Smooth",
        }
    }

    pub fn from_id(id: &str) -> Option<TextAntiAlias> {
        [TextAntiAlias::None, TextAntiAlias::Sharp, TextAntiAlias::Crisp, TextAntiAlias::Strong, TextAntiAlias::Smooth]
            .into_iter()
            .find(|a| a.id() == id)
    }
}

/// One laid-out line, or one character of vertical text: its text, baseline origin and width.
#[derive(Clone, Debug, PartialEq)]
pub struct TextRun {
    pub text: String,
    pub origin: Point,
    pub width: f32,
}

/// The text a character at a time as C#'s `foreach (char c in text)` goes: one item per UTF-16 unit. Each half of a
/// surrogate pair is a lone surrogate, which Skia's UTF-16 decoding measures as nothing and does not draw, so it is an
/// empty string here.
fn utf16_units(text: &str) -> impl Iterator<Item = String> + '_ {
    text.chars().flat_map(|c| if c.len_utf16() == 2 { vec![String::new(), String::new()] } else { vec![c.to_string()] })
}

/// A text layer's content (`TextLayer`).
#[derive(Clone, Debug, PartialEq)]
pub struct TextContent {
    pub text: String,
    pub font_family: String,
    pub bold: bool,
    pub italic: bool,
    pub faux_bold: bool,
    pub faux_italic: bool,
    pub underline: bool,
    pub strikethrough: bool,
    pub all_caps: bool,
    pub font_size: f32,
    pub color: Color,
    pub alignment: TextAlignment,
    pub vertical: bool,
    /// Top-left of the text block (point text) or of the paragraph box.
    pub position: Point,
    /// Paragraph box size; zero means point text.
    pub box_size: Size,
    /// Character tracking in thousandths of an em.
    pub tracking: f32,
    /// Line spacing as a multiple of the font size.
    pub leading: f32,
    pub anti_alias: TextAntiAlias,
    /// A transform around the text block's center.
    pub transform: Matrix,
}

impl Default for TextContent {
    fn default() -> Self {
        Self {
            text: String::new(),
            font_family: DEFAULT_FAMILY.into(),
            bold: false,
            italic: false,
            faux_bold: false,
            faux_italic: false,
            underline: false,
            strikethrough: false,
            all_caps: false,
            font_size: 48.0,
            color: Color::BLACK,
            alignment: TextAlignment::Left,
            vertical: false,
            position: Point::default(),
            box_size: Size::default(),
            tracking: 0.0,
            leading: 1.2,
            anti_alias: TextAntiAlias::Smooth,
            transform: Matrix::IDENTITY,
        }
    }
}

impl TextContent {
    pub fn is_paragraph(&self) -> bool {
        self.box_size.width > 0.0 && self.box_size.height > 0.0
    }

    /// The font the layer draws with (`CreateFont`).
    pub fn font(&self) -> Font {
        let mut font = Font::new(&self.font_family, self.bold, self.italic, self.font_size);
        font.embolden = self.faux_bold;
        font.skew_x = if self.faux_italic { -0.25 } else { 0.0 };
        font.aliased = self.anti_alias == TextAntiAlias::None;
        font
    }

    /// The text as drawn: upper case with All Caps, a character at a time as .NET's `ToUpperInvariant` maps them.
    fn display_text(&self) -> String {
        if !self.all_caps {
            return self.text.clone();
        }
        self.text
            .chars()
            .map(|c| {
                let mut upper = c.to_uppercase();
                match (upper.next(), upper.next()) {
                    (Some(u), None) => u,
                    _ => c,
                }
            })
            .collect()
    }

    /// Lays the text out as runs in untransformed document coordinates (`Layout`): lines of point text, lines of
    /// paragraph text wrapped at spaces, or one run per character in columns for vertical text.
    pub fn layout(&self, font: &Font) -> Vec<TextRun> {
        let mut runs = Vec::new();
        let line_height = self.font_size * self.leading;
        let ascent = -font.metrics().ascent;
        let text = self.display_text().replace("\r\n", "\n");
        let paragraphs: Vec<&str> = text.split('\n').collect();
        let p = self.position;

        if self.vertical {
            let mut column_x = p.x + if self.is_paragraph() { self.box_size.width - line_height } else { 0.0 };
            for paragraph in &paragraphs {
                let mut y = p.y + ascent;
                for s in utf16_units(paragraph) {
                    let w = font.measure_text(&s);
                    if self.is_paragraph() && y - ascent + line_height > p.y + self.box_size.height && y > p.y + ascent {
                        column_x -= line_height;
                        y = p.y + ascent;
                    }
                    runs.push(TextRun { text: s, origin: Point::new(column_x + (line_height - w) / 2.0, y), width: w });
                    y += self.font_size * (1.0 + self.tracking / 1000.0);
                }
                column_x -= line_height;
            }
            return runs;
        }

        let mut lines: Vec<String> = Vec::new();
        for paragraph in &paragraphs {
            if !self.is_paragraph() {
                lines.push(paragraph.to_string());
                continue;
            }
            let mut current = String::new();
            for word in paragraph.split(' ') {
                let candidate = if current.is_empty() { word.to_string() } else { format!("{current} {word}") };
                if !current.is_empty() && self.measure_line(font, &candidate) > self.box_size.width {
                    lines.push(std::mem::replace(&mut current, word.to_string()));
                } else {
                    current = candidate;
                }
            }
            lines.push(current);
        }

        let block_width = if self.is_paragraph() { self.box_size.width } else { 0.0 };
        let mut baseline = p.y + ascent;
        for line in lines {
            let width = self.measure_line(font, &line);
            let x = match self.alignment {
                TextAlignment::Center if self.is_paragraph() => p.x + (block_width - width) / 2.0,
                TextAlignment::Center => p.x - width / 2.0,
                TextAlignment::Right if self.is_paragraph() => p.x + block_width - width,
                TextAlignment::Right => p.x - width,
                _ => p.x,
            };
            runs.push(TextRun { text: line, origin: Point::new(x, baseline), width });
            baseline += line_height;
        }
        runs
    }

    /// A line's width with tracking (`MeasureLine`).
    pub fn measure_line(&self, font: &Font, line: &str) -> f32 {
        if line.is_empty() {
            return 0.0;
        }
        let mut width = font.measure_text(line);
        if self.tracking != 0.0 {
            // C# counts UTF-16 code units.
            width += self.font_size * self.tracking / 1000.0 * (line.encode_utf16().count() as f32 - 1.0);
        }
        width
    }

    /// Adds a run's outlines, a character at a time with tracking.
    fn append_run(&self, pb: &mut PathBuilder, font: &Font, text: &str, origin: Point) {
        for (piece, at) in self.run_pieces(font, text, origin) {
            font.append_text_path(pb, &piece, at);
        }
    }

    /// What `DrawRun` draws with one `DrawText` each: the whole run without tracking; with tracking, each UTF-16 unit
    /// (an empty piece for each half of a surrogate pair draws nothing but still adds the tracking).
    fn run_pieces(&self, font: &Font, text: &str, origin: Point) -> Vec<(String, Point)> {
        if self.tracking == 0.0 {
            return vec![(text.to_string(), origin)];
        }
        let mut pieces = Vec::new();
        let mut x = origin.x;
        let extra = self.font_size * self.tracking / 1000.0;
        for s in utf16_units(text) {
            let advance = font.measure_text(&s);
            if !s.is_empty() {
                pieces.push((s, Point::new(x, origin.y)));
            }
            x += advance + extra;
        }
        pieces
    }

    /// The text's outline in document coordinates with the layer transform (`GetTextPath`); with fake bold, Skia's
    /// stroke-and-fill outline ([`embolden`]). Affine transforms only: a perspective transform gives `None`.
    pub fn text_path(&self) -> Option<Path> {
        let font = self.font();
        let mut pb = PathBuilder::new();
        for run in self.layout(&font) {
            if !run.text.is_empty() {
                self.append_run(&mut pb, &font, &run.text, run.origin);
            }
        }
        let mut path = pb.finish()?;
        if font.embolden {
            path = embolden(&path, font.embolden_width());
        }
        if self.transform.is_identity() { Some(path) } else { path.transform(self.transform_around_block().to_transform()?) }
    }

    /// The untransformed bounds of the text block (`GetBlockBounds`).
    pub fn block_bounds(&self) -> Rect {
        if self.is_paragraph() {
            return Rect::from_xywh(self.position.x, self.position.y, self.box_size.width, self.box_size.height);
        }
        let font = self.font();
        let runs = self.layout(&font);
        let metrics = font.metrics();
        if runs.is_empty() {
            return Rect::from_xywh(self.position.x, self.position.y, 1.0, self.font_size);
        }
        let left = runs.iter().map(|r| r.origin.x).fold(f32::INFINITY, f32::min);
        let right = runs.iter().map(|r| r.origin.x + r.width.max(1.0)).fold(f32::NEG_INFINITY, f32::max);
        let top = runs.iter().map(|r| r.origin.y).fold(f32::INFINITY, f32::min) + metrics.ascent;
        let bottom = runs.iter().map(|r| r.origin.y).fold(f32::NEG_INFINITY, f32::max) + metrics.descent;
        Rect::new(left, top, right, bottom)
    }

    /// The layer transform applied around the block's center (`GetTransformAroundBlock`).
    pub fn transform_around_block(&self) -> Matrix {
        if self.transform.is_identity() {
            return Matrix::IDENTITY;
        }
        let block = self.block_bounds();
        let (cx, cy) = (block.mid_x(), block.mid_y());
        Matrix::translation(-cx, -cy).post_concat(&self.transform).post_concat(&Matrix::translation(cx, cy))
    }

    /// The block grown by a quarter of the font size, transformed (`GetContentBounds`).
    pub fn content_bounds(&self) -> Rect {
        let mut bounds = self.block_bounds();
        bounds.inflate(self.font_size * 0.25, self.font_size * 0.25);
        if self.transform.is_identity() { bounds } else { self.transform_around_block().map_rect(bounds) }
    }

    /// Draws the text in document coordinates moved by (`dx`, `dy`) whole pixels (`RenderContent`). C# draws it into
    /// a cached bitmap the size of the rounded-up content bounds first, so anything outside those bounds is cut off.
    /// A perspective transform (from Perspective Crop) maps the glyph outlines' points, curves split into short lines
    /// first, as Skia subdivides curves it draws through perspective.
    pub fn render(&self, target: &mut Pixmap, dx: i32, dy: i32) {
        let mut bounds = self.content_bounds().ceiling();
        if bounds.width() <= 0 || bounds.height() <= 0 {
            bounds = RectI::from_xywh(self.position.x as i32, self.position.y as i32, 1, 1);
        }
        let mut cache = new_pixmap(bounds.width(), bounds.height());
        let transform = Matrix::concat(&Matrix::translation(-bounds.left as f32, -bounds.top as f32), &self.transform_around_block());
        self.draw_text(&mut cache, &transform);
        // The cached bitmap is drawn with Source Over onto transparent content, which is a copy.
        copy_into(target, &cache, bounds.left + dx, bounds.top + dy);
    }

    fn draw_text(&self, target: &mut Pixmap, transform: &Matrix) {
        let font = self.font();
        let mut fill = paint(self.color);
        fill.anti_alias = self.anti_alias != TextAntiAlias::None;
        let bold = font.embolden.then(|| font.embolden_width());
        for run in self.layout(&font) {
            // Each `DrawText` call blends on its own, so with tracking overlapping characters build up, as in C#.
            for (piece, at) in self.run_pieces(&font, &run.text, run.origin) {
                let mut pb = PathBuilder::new();
                font.append_text_path(&mut pb, &piece, at);
                let Some(mut path) = pb.finish() else { continue };
                // Faux bold is the glyph's outline grown by a stroke, filled once as one shape (Skia emboldens the
                // glyph path), so the fill and the stroke do not blend twice.
                if let Some(width) = bold {
                    path = embolden(&path, width);
                }
                fill_through(target, &path, &fill, transform);
            }
            if !self.vertical && (self.underline || self.strikethrough) && run.width > 0.0 {
                let thickness = (self.font_size / 15.0).max(1.0);
                let line = Stroke { width: thickness, line_cap: LineCap::Butt, ..Stroke::default() };
                let mut line_paint = paint(self.color);
                line_paint.anti_alias = true;
                let mut draw_line = |y: f32| {
                    let mut pb = PathBuilder::new();
                    pb.move_to(run.origin.x, y);
                    pb.line_to(run.origin.x + run.width, y);
                    if let Some(path) = pb.finish() {
                        stroke_through(target, &path, &line_paint, &line, transform);
                    }
                };
                if self.underline {
                    draw_line(run.origin.y + thickness * 2.0);
                }
                if self.strikethrough {
                    draw_line(run.origin.y - self.font_size * 0.3);
                }
            }
        }
    }

    /// Moves the text (`Translate`).
    pub fn translate(&mut self, dx: f32, dy: f32) {
        self.position = Point::new(self.position.x + dx, self.position.y + dy);
    }
}

/// Fills a path drawn through a matrix: tiny-skia's transform for an affine matrix; with perspective, the path's points
/// mapped (`map_perspective`).
fn fill_through(target: &mut Pixmap, path: &Path, paint: &tiny_skia::Paint, matrix: &Matrix) {
    match matrix.to_transform() {
        Some(t) => target.fill_path(path, paint, tiny_skia::FillRule::Winding, t, None),
        None => {
            if let Some(mapped) = map_perspective(path, matrix) {
                target.fill_path(&mapped, paint, tiny_skia::FillRule::Winding, Transform::identity(), None);
            }
        }
    }
}

/// Strokes a path drawn through a matrix; with perspective the stroke's outline is built first and then mapped, as
/// Skia strokes before it transforms.
fn stroke_through(target: &mut Pixmap, path: &Path, paint: &tiny_skia::Paint, stroke: &Stroke, matrix: &Matrix) {
    match matrix.to_transform() {
        Some(t) => target.stroke_path(path, paint, stroke, t, None),
        None => {
            if let Some(outline) = path.stroke(stroke, 1.0) {
                fill_through(target, &outline, paint, matrix);
            }
        }
    }
}

/// A path's points through a perspective matrix: each contour flattened (curves split into short lines), clipped in
/// front of the horizon as `SkPath::transform` clips, then mapped.
fn map_perspective(path: &Path, matrix: &Matrix) -> Option<Path> {
    const PIECES: usize = 8;
    let mut contours: Vec<Vec<Point>> = Vec::new();
    let mut last = tiny_skia::Point::zero();
    for segment in path.segments() {
        match segment {
            tiny_skia::PathSegment::MoveTo(p) => {
                contours.push(vec![Point::new(p.x, p.y)]);
                last = p;
            }
            tiny_skia::PathSegment::LineTo(p) => {
                if let Some(c) = contours.last_mut() {
                    c.push(Point::new(p.x, p.y));
                }
                last = p;
            }
            tiny_skia::PathSegment::QuadTo(c1, p) => {
                if let Some(c) = contours.last_mut() {
                    for i in 1..=PIECES {
                        let t = i as f32 / PIECES as f32;
                        let u = 1.0 - t;
                        c.push(Point::new(
                            u * u * last.x + 2.0 * u * t * c1.x + t * t * p.x,
                            u * u * last.y + 2.0 * u * t * c1.y + t * t * p.y,
                        ));
                    }
                }
                last = p;
            }
            tiny_skia::PathSegment::CubicTo(c1, c2, p) => {
                if let Some(c) = contours.last_mut() {
                    for i in 1..=PIECES {
                        let t = i as f32 / PIECES as f32;
                        let u = 1.0 - t;
                        let (a, b, cc, d) = (u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t);
                        c.push(Point::new(
                            a * last.x + b * c1.x + cc * c2.x + d * p.x,
                            a * last.y + b * c1.y + cc * c2.y + d * p.y,
                        ));
                    }
                }
                last = p;
            }
            tiny_skia::PathSegment::Close => {}
        }
    }
    let mut pb = PathBuilder::new();
    for contour in contours {
        let visible = matrix.perspective_clip(&contour);
        let mut points = visible.into_iter().map(|p| matrix.map_point(p));
        let Some(first) = points.next() else { continue };
        pb.move_to(first.x, first.y);
        for p in points {
            pb.line_to(p.x, p.y);
        }
        pb.close();
    }
    pb.finish()
}

/// A glyph outline grown by a stroke of `width`, as Skia's stroke-and-fill emboldening builds it (`SkStroke` with
/// `strokeAndFill`): the stroke's outline, then the outline itself, reversed first when its first direction is
/// counter-clockwise (CFF glyphs) so that the two wind the same way and fill as one shape.
fn embolden(path: &Path, width: f32) -> Path {
    let stroke = Stroke { width, ..Stroke::default() };
    let Some(outline) = path.stroke(&stroke, 1.0) else { return path.clone() };
    let mut both = PathBuilder::new();
    both.push_path(&outline);
    match first_direction_clockwise(path) {
        Some(false) => push_reversed(&mut both, path),
        _ => both.push_path(path),
    }
    both.finish().unwrap_or_else(|| path.clone())
}

/// One contour's start, its segments as (controls, end) and whether it closes.
type Contour = (tiny_skia::Point, Vec<(Vec<tiny_skia::Point>, tiny_skia::Point)>, bool);

fn contours(path: &Path) -> Vec<Contour> {
    let mut list: Vec<Contour> = Vec::new();
    for segment in path.segments() {
        match segment {
            tiny_skia::PathSegment::MoveTo(p) => list.push((p, Vec::new(), false)),
            tiny_skia::PathSegment::LineTo(p) => list.last_mut().unwrap().1.push((Vec::new(), p)),
            tiny_skia::PathSegment::QuadTo(c, p) => list.last_mut().unwrap().1.push((vec![c], p)),
            tiny_skia::PathSegment::CubicTo(c1, c2, p) => list.last_mut().unwrap().1.push((vec![c1, c2], p)),
            tiny_skia::PathSegment::Close => list.last_mut().unwrap().2 = true,
        }
    }
    list
}

/// `SkPathPriv::ComputeFirstDirection`: the direction of the contour holding the path's largest y (a hole may come
/// first), from the sign of its area in y-down coordinates; `None` for a flat path.
fn first_direction_clockwise(path: &Path) -> Option<bool> {
    let mut best: Option<(f32, f64)> = None;
    for (start, segments, _) in contours(path) {
        let points: Vec<tiny_skia::Point> = std::iter::once(start).chain(segments.iter().flat_map(|(c, p)| c.iter().copied().chain(std::iter::once(*p)))).collect();
        let max_y = points.iter().map(|p| p.y).fold(f32::NEG_INFINITY, f32::max);
        let area: f64 = (0..points.len())
            .map(|i| {
                let (a, b) = (points[i], points[(i + 1) % points.len()]);
                a.x as f64 * b.y as f64 - b.x as f64 * a.y as f64
            })
            .sum();
        if area != 0.0 && best.is_none_or(|(y, _)| max_y > y) {
            best = Some((max_y, area));
        }
    }
    best.map(|(_, area)| area > 0.0)
}

/// `SkPath::reverseAddPath`: the contours last to first, each traced backwards.
fn push_reversed(pb: &mut PathBuilder, path: &Path) {
    for (start, segments, closed) in contours(path).into_iter().rev() {
        let end = segments.last().map_or(start, |(_, p)| *p);
        pb.move_to(end.x, end.y);
        for i in (0..segments.len()).rev() {
            let to = if i == 0 { start } else { segments[i - 1].1 };
            match segments[i].0.as_slice() {
                [] => pb.line_to(to.x, to.y),
                [c] => pb.quad_to(c.x, c.y, to.x, to.y),
                [c1, c2] => pb.cubic_to(c2.x, c2.y, c1.x, c1.y, to.x, to.y),
                _ => unreachable!(),
            }
        }
        if closed {
            pb.close();
        }
    }
}
