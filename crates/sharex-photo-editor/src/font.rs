//! Fonts as the text layer uses Skia's (`SKTypeface.FromFamilyName`, `SKFont`): one typeface, no shaping and no
//! fallback, each character's glyph placed at the previous glyph's advance, metrics from the font's tables.
//!
//! Skia on Windows takes the ascent and descent from DirectWrite, which reads the OS/2 table's Windows ascent and
//! descent; this does the same. Glyph outlines are the font's own, unhinted, as `SKFont.GetTextPath` returns them.
//! Fonts come from the system font database (`fontdb`, through `cosmic-text`), loaded once; #701 proposes sharing
//! `sharex-render`'s instead.

use std::sync::OnceLock;

use cosmic_text::fontdb::{self, Database, Family, Query, Stretch, Style, Weight};
use cosmic_text::ttf_parser::{Face, GlyphId, OutlineBuilder};
use tiny_skia::PathBuilder;

use crate::geometry::Point;

fn database() -> &'static Database {
    static DB: OnceLock<Database> = OnceLock::new();
    DB.get_or_init(|| {
        let mut db = Database::new();
        db.load_system_fonts();
        db
    })
}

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
        let face = query(family).or_else(|| query(DEFAULT_FAMILY)).or_else(|| {
            db.query(&Query {
                families: &[Family::SansSerif],
                weight: if bold { Weight::BOLD } else { Weight::NORMAL },
                stretch: Stretch::Normal,
                style: if italic { Style::Italic } else { Style::Normal },
            })
        });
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
            let (ascent, descent) = (ascent * s, descent.abs() * s);
            if self.aliased {
                // GDI classic metrics: whole pixels, held in design units and scaled back.
                let upem = face.units_per_em() as f32;
                let snap = |v: f32| (v.ceil() * upem / self.size).ceil() * s;
                return FontMetrics { ascent: -snap(ascent), descent: snap(descent) };
            }
            FontMetrics { ascent: -ascent, descent }
        })
        .unwrap_or(FontMetrics { ascent: -self.size, descent: 0.0 })
    }

    fn glyph(face: &Face, c: char) -> GlyphId {
        face.glyph_index(c).unwrap_or(GlyphId(0))
    }

    /// A glyph's advance in pixels; whole pixels for aliased text.
    fn advance(&self, face: &Face, glyph: GlyphId, scale: f32) -> f32 {
        let advance = face.glyph_hor_advance(glyph).unwrap_or(0) as f32 * scale;
        if self.aliased { advance.round() } else { advance }
    }

    /// `SKFont.MeasureText`: the sum of the characters' advances.
    pub fn measure_text(&self, text: &str) -> f32 {
        self.with_face(|face| {
            let s = self.scale(face);
            text.chars().map(|c| self.advance(face, Self::glyph(face, c), s)).sum()
        })
        .unwrap_or(0.0)
    }

    /// Adds the outlines of `text` with its baseline origin at `origin` to `pb` (`SKFont.GetTextPath`), with the
    /// fake italic skew. Fake bold is applied by the caller, which strokes the outline.
    pub fn append_text_path(&self, pb: &mut PathBuilder, text: &str, origin: Point) {
        self.with_face(|face| {
            let s = self.scale(face);
            let mut x = origin.x;
            for c in text.chars() {
                let glyph = Self::glyph(face, c);
                let mut sink = Sink { pb: &mut *pb, x, y: origin.y, scale: s, skew: self.skew_x };
                face.outline_glyph(glyph, &mut sink);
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
