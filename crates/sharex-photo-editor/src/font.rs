//! Fonts as the text layer uses Skia's (`SKTypeface.FromFamilyName`, `SKFont`): one typeface, no shaping and no
//! fallback, each character's glyph placed at the previous glyph's advance, metrics from the font's tables.
//!
//! Skia on Windows takes the ascent and descent from DirectWrite, which reads the OS/2 table's Windows ascent and
//! descent; this does the same. Glyph outlines are the font's own, unhinted, as `SKFont.GetTextPath` returns them.
//! Fonts come from the system font database (`fontdb`, through `cosmic-text`), loaded once; #701 proposes sharing
//! `sharex-render`'s instead.

use std::sync::OnceLock;

use cosmic_text::fontdb::{self, Database, Family, Query, Stretch, Style, Weight};
use cosmic_text::ttf_parser::{Face, GlyphId, OutlineBuilder, Tag};
use tiny_skia::{Path, PathBuilder, Stroke};

use crate::geometry::Point;

fn database() -> &'static Database {
    static DB: OnceLock<Database> = OnceLock::new();
    DB.get_or_init(|| {
        let mut db = Database::new();
        db.load_system_fonts();
        db
    })
}

/// The installed families, each once, ordered as .NET's `StringComparer.OrdinalIgnoreCase` orders them
/// (`SKFontManager.Default.FontFamilies`, as the Type tools list them). Loaded once.
pub fn families() -> &'static [String] {
    static FAMILIES: OnceLock<Vec<String>> = OnceLock::new();
    FAMILIES.get_or_init(|| {
        let mut names: Vec<String> = database().faces().filter_map(|f| f.families.first().map(|(n, _)| n.clone())).collect();
        names.sort_by(|a, b| compare_ignore_case(a, b));
        names.dedup();
        names
    })
}

/// `StringComparer.OrdinalIgnoreCase`: UTF-16 code units compared after a simple upper-casing.
fn compare_ignore_case(a: &str, b: &str) -> std::cmp::Ordering {
    let upper = |s: &str| -> Vec<u16> {
        s.chars()
            .map(|c| {
                let mut u = c.to_uppercase();
                match (u.next(), u.next()) {
                    (Some(single), None) => single,
                    _ => c,
                }
            })
            .collect::<String>()
            .encode_utf16()
            .collect()
    };
    upper(a).cmp(&upper(b)).then_with(|| a.cmp(b))
}

/// Sans-serif families systems use for their default font, tried in order when neither the family asked for nor
/// Segoe UI is installed.
const FALLBACK_FAMILIES: [&str; 6] = ["DejaVu Sans", "Helvetica", "Liberation Sans", "Noto Sans", "Ubuntu", "Cantarell"];

/// The C# default family.
pub const DEFAULT_FAMILY: &str = "Segoe UI";

/// A typeface at a size with Skia's font options (`SKFont`).
#[derive(Clone, Debug)]
pub struct Font {
    face: Option<fontdb::ID>,
    pub size: f32,
    /// Fake bold (`SKFont.Embolden`).
    pub embolden: bool,
    /// Fake italic skew (`SKFont.SkewX`).
    pub skew_x: f32,
    /// Aliased text (`SKFontEdging.Alias`): Skia's DirectWrite backend then measures in GDI's classic mode, with
    /// whole-pixel metrics and advances.
    pub aliased: bool,
}

/// Vertical metrics in pixels (`SKFontMetrics`): `ascent` is negative, above the baseline.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FontMetrics {
    pub ascent: f32,
    pub descent: f32,
}

impl Font {
    /// The family in a weight and slant, or the default family when it is not installed
    /// (`SKTypeface.FromFamilyName(...) ?? SKTypeface.Default`).
    pub fn new(family: &str, bold: bool, italic: bool, size: f32) -> Font {
        let db = database();
        let query = |name: &str| {
            db.query(&Query {
                families: &[Family::Name(name)],
                weight: if bold { Weight::BOLD } else { Weight::NORMAL },
                stretch: Stretch::Normal,
                style: if italic { Style::Italic } else { Style::Normal },
            })
        };
        // DirectWrite finds family names ignoring case; fontdb compares them exactly, so use the installed spelling.
        let canonical = db
            .faces()
            .flat_map(|f| f.families.iter())
            .find(|(n, _)| n.eq_ignore_ascii_case(family))
            .map_or_else(|| family.to_string(), |(n, _)| n.clone());
        // Skia's default typeface is the system's sans-serif (fontconfig's on Linux, DejaVu Sans on most systems;
        // Helvetica on macOS). fontdb's generic sans-serif is Arial, which Linux rarely has, so try the usual system
        // families too, then any installed face.
        let face = query(&canonical)
            .or_else(|| query(DEFAULT_FAMILY))
            .or_else(|| {
                db.query(&Query {
                    families: &[Family::SansSerif],
                    weight: if bold { Weight::BOLD } else { Weight::NORMAL },
                    stretch: Stretch::Normal,
                    style: if italic { Style::Italic } else { Style::Normal },
                })
            })
            .or_else(|| FALLBACK_FAMILIES.iter().find_map(|f| query(f)))
            .or_else(|| db.faces().next().map(|f| f.id));
        Font { face, size, embolden: false, skew_x: 0.0, aliased: false }
    }

    /// Whether a family is installed under that name.
    pub fn family_exists(family: &str) -> bool {
        database().faces().any(|f| f.families.iter().any(|(n, _)| n.eq_ignore_ascii_case(family)))
    }

    fn with_face<R>(&self, f: impl FnOnce(&Face) -> R) -> Option<R> {
        let id = self.face?;
        database().with_face_data(id, |data, index| Face::parse(data, index).ok().map(|face| f(&face))).flatten()
    }

    fn scale(&self, face: &Face) -> f32 {
        self.size / face.units_per_em() as f32
    }

    /// `SKFont.Metrics`.
    pub fn metrics(&self) -> FontMetrics {
        self.with_face(|face| {
            let s = self.scale(face);
            let (ascent, descent) = match face.tables().os2 {
                Some(os2) => (os2.windows_ascender() as f32, os2.windows_descender() as f32),
                None => (face.ascender() as f32, -(face.descender() as f32)),
            };
            let (design_ascent, design_descent) = (ascent, descent.abs());
            let (ascent, descent) = (ascent * s, descent.abs() * s);
            if self.aliased {
                // GDI classic metrics: whole pixels at the GDI pixel size, from the font's VDMX table when it has
                // one, otherwise the Windows ascent and descent at that size rounded to nearest (measured with
                // Candara, which has no VDMX); held in design units, rounded, and scaled back to the real size.
                let upem = face.units_per_em() as f32;
                let ppem = self.gdi_ppem() as f32;
                let fallback = || ((design_ascent * ppem / upem).round(), (design_descent * ppem / upem).round());
                let (ascent_px, descent_px) = vdmx(face, self.gdi_ppem()).unwrap_or_else(fallback);
                let design = |px: f32| (px * upem / self.size).round() * s;
                return FontMetrics { ascent: -design(ascent_px), descent: design(descent_px) };
            }
            FontMetrics { ascent: -ascent, descent }
        })
        .unwrap_or(FontMetrics { ascent: -self.size, descent: 0.0 })
    }

    /// `SKFontMetrics.Leading` in pixels: DirectWrite's line gap, the font's `hhea` line spacing beyond its Windows
    /// ascent and descent (the `hhea` line gap itself when they agree, as in most fonts), never negative. Aliased text
    /// has it in whole pixels at the GDI pixel size, held in design units and scaled back, as [`Self::metrics`] does.
    pub fn leading(&self) -> f32 {
        self.with_face(|face| {
            let hhea = face.tables().hhea;
            let line = hhea.ascender as f32 - hhea.descender as f32 + hhea.line_gap as f32;
            let windows = match face.tables().os2 {
                Some(os2) => os2.windows_ascender() as f32 + (os2.windows_descender() as f32).abs(),
                None => hhea.ascender as f32 - hhea.descender as f32,
            };
            let gap = (line - windows).max(0.0);
            let s = self.scale(face);
            if self.aliased {
                let upem = face.units_per_em() as f32;
                let px = (gap * self.gdi_ppem() as f32 / upem).round();
                return (px * upem / self.size).round() * s;
            }
            gap * s
        })
        .unwrap_or(0.0)
    }

    fn glyph(face: &Face, c: char) -> GlyphId {
        face.glyph_index(c).unwrap_or(GlyphId(0))
    }

    /// The whole pixel size GDI's classic mode works at: the size rounded half up.
    fn gdi_ppem(&self) -> u16 {
        (self.size + 0.5).floor().max(1.0) as u16
    }

    /// A glyph's advance in pixels. Aliased text uses GDI's whole-pixel widths at the GDI pixel size, from the
    /// font's `hdmx` table when it has that size, otherwise the linear advance at that size rounded; C# does not scale
    /// them back to the real size (measured: Segoe UI at 12.5 px).
    fn advance(&self, face: &Face, glyph: GlyphId, scale: f32) -> f32 {
        let design = face.glyph_hor_advance(glyph).unwrap_or(0) as f32;
        if !self.aliased {
            return design * scale;
        }
        let ppem = self.gdi_ppem();
        hdmx(face, ppem, glyph).unwrap_or_else(|| (design * ppem as f32 / face.units_per_em() as f32).round())
    }

    /// `SKFont.MeasureText`: the sum of the characters' advances.
    pub fn measure_text(&self, text: &str) -> f32 {
        self.with_face(|face| {
            let s = self.scale(face);
            text.chars().map(|c| self.advance(face, Self::glyph(face, c), s)).sum()
        })
        .unwrap_or(0.0)
    }

    /// Adds the outlines of `text` with its baseline origin at `origin` to `pb`, as `SKFont.GetTextPath` returns them:
    /// with the fake italic skew, and with fake bold each glyph grown on its own (`embolden`). Skia builds text paths
    /// at 64 px and scales them (`setupForAsPaths`), so fake bold grows each glyph by the width for 64 px scaled back:
    /// a 32nd of the size, whatever the size. Drawing goes glyph by glyph through [`Self::for_each_glyph_path`], with
    /// [`Self::embolden_width`].
    pub fn append_text_path_as_path(&self, pb: &mut PathBuilder, text: &str, origin: Point) {
        self.append_glyphs(pb, text, origin, self.path_embolden_width());
    }

    /// The fake bold width of a text path ([`Self::append_text_path_as_path`]): a 32nd of the size.
    pub fn path_embolden_width(&self) -> f32 {
        self.size / 32.0
    }

    /// Each glyph's outline of `text` on its own, grown by `bold_width` with fake bold, for drawing glyph by glyph as
    /// Skia blends each glyph. With `tracking`, the extra space comes after each UTF-16 unit, as C#'s
    /// `foreach (char c in text)` draws: each half of a surrogate pair draws nothing and adds the space on its own.
    /// The face is opened once for the whole text.
    pub fn for_each_glyph_path(&self, text: &str, origin: Point, bold_width: f32, tracking: Option<f32>, mut f: impl FnMut(Path)) {
        self.with_face(|face| {
            let s = self.scale(face);
            let mut x = origin.x;
            for c in text.chars() {
                if let Some(extra) = tracking
                    && c.len_utf16() == 2
                {
                    x += extra;
                    x += extra;
                    continue;
                }
                let glyph = Self::glyph(face, c);
                let mut one = PathBuilder::new();
                let mut sink = Sink { pb: &mut one, x, y: origin.y, scale: s, skew: self.skew_x };
                face.outline_glyph(glyph, &mut sink);
                if let Some(path) = one.finish() {
                    f(if self.embolden { embolden(&path, bold_width) } else { path });
                }
                x += self.advance(face, glyph, s) + tracking.unwrap_or(0.0);
            }
        });
    }

    fn append_glyphs(&self, pb: &mut PathBuilder, text: &str, origin: Point, bold_width: f32) {
        self.with_face(|face| {
            let s = self.scale(face);
            let mut x = origin.x;
            for c in text.chars() {
                let glyph = Self::glyph(face, c);
                if self.embolden {
                    let mut one = PathBuilder::new();
                    let mut sink = Sink { pb: &mut one, x, y: origin.y, scale: s, skew: self.skew_x };
                    face.outline_glyph(glyph, &mut sink);
                    if let Some(path) = one.finish() {
                        pb.push_path(&embolden(&path, bold_width));
                    }
                } else {
                    let mut sink = Sink { pb: &mut *pb, x, y: origin.y, scale: s, skew: self.skew_x };
                    face.outline_glyph(glyph, &mut sink);
                }
                x += self.advance(face, glyph, s);
            }
        });
    }

    /// The outline width Skia's fake bold adds: a fraction of the size between 1/24 at 9 px and 1/32 at 36 px
    /// (`SkScalerContext`'s `kStdFakeBoldInterpKeys` and `Values`).
    pub fn embolden_width(&self) -> f32 {
        let ratio = if self.size <= 9.0 {
            1.0 / 24.0
        } else if self.size >= 36.0 {
            1.0 / 32.0
        } else {
            let t = (self.size - 9.0) / (36.0 - 9.0);
            1.0 / 24.0 + (1.0 / 32.0 - 1.0 / 24.0) * t
        };
        self.size * ratio
    }
}

/// Turns font units (y up) into pixels (y down) around a baseline origin.
struct Sink<'a> {
    pb: &'a mut PathBuilder,
    x: f32,
    y: f32,
    scale: f32,
    skew: f32,
}

impl Sink<'_> {
    fn p(&self, x: f32, y: f32) -> (f32, f32) {
        let (px, py) = (x * self.scale, -y * self.scale);
        (self.x + px + self.skew * py, self.y + py)
    }
}

impl OutlineBuilder for Sink<'_> {
    fn move_to(&mut self, x: f32, y: f32) {
        let (x, y) = self.p(x, y);
        self.pb.move_to(x, y);
    }

    fn line_to(&mut self, x: f32, y: f32) {
        let (x, y) = self.p(x, y);
        self.pb.line_to(x, y);
    }

    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        let (ax, ay) = self.p(x1, y1);
        let (x, y) = self.p(x, y);
        self.pb.quad_to(ax, ay, x, y);
    }

    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        let (ax, ay) = self.p(x1, y1);
        let (bx, by) = self.p(x2, y2);
        let (x, y) = self.p(x, y);
        self.pb.cubic_to(ax, ay, bx, by, x, y);
    }

    fn close(&mut self) {
        self.pb.close();
    }
}

/// A glyph's device width at a pixel size from the `hdmx` table; `None` for a missing or malformed table.
fn hdmx(face: &Face, ppem: u16, glyph: GlyphId) -> Option<f32> {
    let t = face.raw_face().table(Tag::from_bytes(b"hdmx"))?;
    let count = u16::from_be_bytes([*t.get(2)?, *t.get(3)?]) as usize;
    let size = usize::try_from(i32::from_be_bytes([*t.get(4)?, *t.get(5)?, *t.get(6)?, *t.get(7)?])).ok()?;
    if size < 2 {
        return None;
    }
    (0..count).find_map(|r| {
        let start = size.checked_mul(r)?.checked_add(8)?;
        let record = t.get(start..start.checked_add(size)?)?;
        (record[0] as u16 == ppem).then(|| record.get(2 + glyph.0 as usize).map(|&w| w as f32)).flatten()
    })
}

/// The whole-pixel ascent and descent at a pixel height from the `VDMX` table, for the 1:1 (or any) aspect ratio.
fn vdmx(face: &Face, ppem: u16) -> Option<(f32, f32)> {
    let t = face.raw_face().table(Tag::from_bytes(b"VDMX"))?;
    let u16_at = |i: usize| Some(u16::from_be_bytes([*t.get(i)?, *t.get(i + 1)?]));
    let i16_at = |i: usize| Some(i16::from_be_bytes([*t.get(i)?, *t.get(i + 1)?]));
    let ratios = u16_at(4)? as usize;
    let group = (0..ratios).find_map(|r| {
        let range = t.get(6 + r * 4..6 + r * 4 + 4)?;
        let (x, start, end) = (range[1], range[2], range[3]);
        let matches = x == 0 || (start <= x && x <= end);
        matches.then(|| u16_at(6 + ratios * 4 + r * 2)).flatten()
    })? as usize;
    let records = u16_at(group)? as usize;
    (0..records).find_map(|i| {
        let at = group + 4 + i * 6;
        (u16_at(at)? == ppem).then(|| Some((i16_at(at + 2)? as f32, -(i16_at(at + 4)? as f32)))).flatten()
    })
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
        // On a tie the later contour wins, as in Skia.
        if area != 0.0 && best.is_none_or(|(y, _)| max_y >= y) {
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
