//! Shape and text layers and the document's paths against the C# core: `Part2.ShapeCases`, `TextLayoutCases`,
//! `TextRenderCases` and `PathHistoryCases` in `scripts/photo-editor-parity/Part2.cs`, compared with
//! `tests/golden/shapes.bin`, `text.txt`, `text.bin` and `paths.txt`.

mod common;

use std::collections::HashMap;

use common::*;
use sharex_photo_editor::document::ActivePath;
use sharex_photo_editor::font::Font;
use sharex_photo_editor::geometry::{Point, Size};
use sharex_photo_editor::tiny_skia::Pixmap;
use sharex_photo_editor::{
    Color, FillType, Layer, LayerBlendMode, Matrix, NamedPath, PathAnchor, PhotoDocument, Rect, ShapeContent, StrokeCap, StrokeJoin, StrokePosition, SubPath,
    TextAlignment, TextAntiAlias, TextContent, VectorPath, compositor,
};

fn pt(x: f32, y: f32) -> Point {
    Point::new(x, y)
}

fn f(v: f32) -> String {
    v.to_string()
}

fn doc_sized(w: i32, h: i32, layers: Vec<Layer>) -> PhotoDocument {
    let mut doc = PhotoDocument::with_options(w, h, 72.0, false, None);
    let root = doc.root().id();
    for layer in layers {
        doc.add_to_group(root, layer, None);
    }
    doc
}

fn shape(set: impl Fn(&mut ShapeContent)) -> Layer {
    let outer = SubPath::new(vec![
            PathAnchor::corner(pt(5.0, 6.0)),
            PathAnchor::new(pt(26.0, 5.0), pt(20.0, 2.0), pt(30.0, 10.0), true),
            PathAnchor::corner(pt(24.5, 27.0)),
            PathAnchor::corner(pt(7.0, 22.0)),
        ], true);
    let hole = SubPath::new(vec![PathAnchor::corner(pt(11.0, 11.0)), PathAnchor::corner(pt(18.0, 12.0)), PathAnchor::corner(pt(15.0, 18.0))], true);
    let mut content = ShapeContent::new(VectorPath { sub_paths: vec![outer, hole], fill_type: FillType::Winding });
    set(&mut content);
    Layer::shape("Shape", content)
}

const NAVY: Color = Color::rgb(0, 0, 0x80);
const PURPLE: Color = Color::rgb(0x80, 0, 0x80);
const YELLOW: Color = Color::rgb(0xFF, 0xFF, 0);
const BROWN: Color = Color::rgb(0xA5, 0x2A, 0x2A);

type ShapeCase = (&'static str, Box<dyn Fn(&mut ShapeContent)>);

fn produce_shapes() -> HashMap<String, Pixmap> {
    let mut out = HashMap::new();
    let cases: Vec<ShapeCase> = vec![
        ("fill", Box::new(|_| {})),
        (
            "fill_evenodd",
            Box::new(|s| {
                s.path.fill_type = FillType::EvenOdd;
                s.fill_color = Some(Color::rgba(30, 120, 220, 200));
            }),
        ),
        (
            "stroke_center",
            Box::new(|s| {
                s.fill_color = None;
                s.stroke_color = Some(Color::rgb(200, 30, 60));
                s.stroke_width = 3.0;
            }),
        ),
        (
            "stroke_inside",
            Box::new(|s| {
                s.stroke_color = Some(Color::BLACK);
                s.stroke_width = 2.5;
                s.stroke_alignment = StrokePosition::Inside;
            }),
        ),
        (
            "stroke_outside",
            Box::new(|s| {
                s.stroke_color = Some(Color::rgba(0, 160, 0, 180));
                s.stroke_width = 2.0;
                s.stroke_alignment = StrokePosition::Outside;
            }),
        ),
        (
            "dashed",
            Box::new(|s| {
                s.fill_color = None;
                s.stroke_color = Some(NAVY);
                s.stroke_width = 1.5;
                s.dashed = true;
            }),
        ),
        (
            "round",
            Box::new(|s| {
                s.fill_color = None;
                s.stroke_color = Some(PURPLE);
                s.stroke_width = 4.0;
                s.stroke_cap = StrokeCap::Round;
                s.stroke_join = StrokeJoin::Round;
            }),
        ),
        (
            "bevel_square",
            Box::new(|s| {
                s.fill_color = Some(YELLOW);
                s.stroke_color = Some(BROWN);
                s.stroke_width = 3.0;
                s.stroke_cap = StrokeCap::Square;
                s.stroke_join = StrokeJoin::Bevel;
            }),
        ),
        (
            "hairline",
            Box::new(|s| {
                s.fill_color = None;
                s.stroke_color = Some(Color::BLACK);
                s.stroke_width = 0.5;
            }),
        ),
    ];
    for (name, set) in cases {
        out.insert(format!("shape/{name}"), compositor::flatten(&doc_sized(32, 32, vec![shape(set)])));
    }
    let mut moved = shape(|s| {
        s.stroke_color = Some(Color::BLACK);
        s.stroke_width = 1.0;
    });
    moved.translate(0.5, 1.25);
    let mut group = Layer::group("Group");
    group.blend_mode = LayerBlendMode::Multiply;
    group.opacity = 0.8;
    group.as_group_mut().unwrap().children.push(moved);
    let base = Layer::raster("Base", surface(0, 32, 32), Default::default());
    out.insert("shape/moved_in_group".into(), compositor::flatten(&doc_sized(32, 32, vec![base, group])));
    out
}

/// tiny-skia rasterizes paths with 4 x 4 supersampling where Skia computes coverage analytically, so edge pixels
/// differ; inside and outside the shape the pixels are the same. Measured: at most 2 levels on edge pixels, in at most
/// 262 channels of a 32 x 32 case, and 16 levels in 31 channels for the round joins and caps.
#[test]
fn shapes_match_csharp() {
    compare_all("shapes.bin", &produce_shapes(), &|name| Some(if name == "shape/round" { (16, 40) } else { (2, 300) }));
}

pub fn text_layers() -> Vec<(&'static str, TextContent)> {
    let t = |set: &dyn Fn(&mut TextContent)| {
        let mut t = TextContent { text: "Hello, world".into(), font_size: 20.0, position: pt(4.0, 3.0), ..TextContent::default() };
        set(&mut t);
        t
    };
    vec![
        ("point", t(&|_| {})),
        (
            "bold_italic",
            t(&|t| {
                t.bold = true;
                t.italic = true;
                t.color = Color::rgb(200, 40, 40);
            }),
        ),
        (
            "center",
            t(&|t| {
                t.alignment = TextAlignment::Center;
                t.position = pt(60.0, 3.0);
                t.text = "Ab\nlonger line".into();
            }),
        ),
        (
            "right",
            t(&|t| {
                t.alignment = TextAlignment::Right;
                t.position = pt(110.0, 3.0);
                t.text = "Right\nr".into();
                t.leading = 1.5;
            }),
        ),
        (
            "paragraph",
            t(&|t| {
                t.text = "The quick brown fox jumps over the lazy dog".into();
                t.box_size = Size::new(70.0, 60.0);
                t.font_size = 12.0;
            }),
        ),
        (
            "paragraph_center",
            t(&|t| {
                t.text = "One two  three four".into();
                t.box_size = Size::new(50.0, 40.0);
                t.font_size = 12.0;
                t.alignment = TextAlignment::Center;
            }),
        ),
        (
            "tracking",
            t(&|t| {
                t.tracking = 150.0;
                t.text = "Track".into();
            }),
        ),
        (
            "all_caps",
            t(&|t| {
                t.all_caps = true;
                t.text = "caps ß é".into();
                t.font_size = 16.0;
            }),
        ),
        (
            "vertical",
            t(&|t| {
                t.vertical = true;
                t.text = "Vert\nAB".into();
                t.font_size = 14.0;
            }),
        ),
        (
            "vertical_box",
            t(&|t| {
                t.vertical = true;
                t.text = "ABCDEFG".into();
                t.box_size = Size::new(40.0, 50.0);
                t.font_size = 12.0;
                t.tracking = 50.0;
            }),
        ),
        (
            "underline_strike",
            t(&|t| {
                t.underline = true;
                t.strikethrough = true;
                t.font_size = 18.0;
            }),
        ),
        (
            "faux",
            t(&|t| {
                t.faux_bold = true;
                t.faux_italic = true;
                t.font_size = 18.0;
            }),
        ),
        (
            "aliased",
            t(&|t| {
                t.anti_alias = TextAntiAlias::None;
                t.font_size = 18.0;
            }),
        ),
        (
            "rotated",
            t(&|t| {
                t.transform = Matrix::rotation_degrees(15.0);
                t.text = "Turn".into();
            }),
        ),
        ("empty", t(&|t| t.text = String::new())),
        (
            "aliased_fractional",
            t(&|t| {
                t.anti_alias = TextAntiAlias::None;
                t.font_size = 12.5;
                t.text = "Fractional size".into();
            }),
        ),
        (
            "aliased_no_vdmx",
            t(&|t| {
                t.anti_alias = TextAntiAlias::None;
                t.font_size = 12.5;
                t.font_family = "Candara".into();
                t.text = "Candara 12.5".into();
            }),
        ),
        (
            "other_font",
            t(&|t| {
                t.font_family = "Arial".into();
                t.text = "Arial text".into();
            }),
        ),
    ]
}

fn r(v: Rect) -> String {
    format!("{},{},{},{}", f(v.left), f(v.top), f(v.right), f(v.bottom))
}

fn produce_text_layout() -> String {
    let mut s = String::new();
    for (name, t) in text_layers() {
        let font = t.font();
        let m = font.metrics();
        s += &format!("## {name}\nmetrics={},{} measure={}\n", f(m.ascent), f(m.descent), f(font.measure_text(&t.text)));
        for run in t.layout(&font) {
            s += &format!("run \"{}\" {},{} {}\n", run.text, f(run.origin.x), f(run.origin.y), f(run.width));
        }
        s += &format!("block={} content={}\n", r(t.block_bounds()), r(t.content_bounds()));
    }
    s
}

/// The C# text uses Segoe UI, Arial and Candara, which only Windows has; elsewhere the text tests have nothing to
/// compare.
fn fonts_available() -> bool {
    let ok = Font::family_exists("Segoe UI") && Font::family_exists("Arial") && Font::family_exists("Candara");
    if !ok {
        println!("Segoe UI, Arial or Candara is not installed: skipping the text comparison");
    }
    ok
}

/// The layout reads the same font tables as Skia's DirectWrite backend, so metrics, advances, line breaks and
/// positions match; measured, the largest difference is a float rounding step.
#[test]
fn text_layout_matches_csharp() {
    if !fonts_available() {
        return;
    }
    let expected = sections(&read_text("text.txt"));
    let actual = sections(&produce_text_layout());
    assert_eq!(actual.len(), expected.len(), "number of cases");
    let mut failures = Vec::new();
    let mut max = 0.0f64;
    for ((label, a), (expected_label, e)) in actual.iter().zip(&expected) {
        assert_eq!(label, expected_label);
        match compare_section(a, e, 1e-5) {
            Ok(d) => max = max.max(d),
            Err(err) => failures.push(format!("## {label}\n{err}")),
        }
    }
    println!("largest difference: {max}");
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// The box around the pixels with alpha of at least `threshold`, and the sum of all alpha ("ink").
fn ink(alpha: &[u8], width: usize, threshold: u8) -> (Option<(usize, usize, usize, usize)>, u64) {
    let mut bbox: Option<(usize, usize, usize, usize)> = None;
    let mut total = 0u64;
    for (i, &a) in alpha.iter().enumerate() {
        total += a as u64;
        if a >= threshold {
            let (x, y) = (i % width, i / width);
            bbox = Some(bbox.map_or((x, y, x, y), |(l, t, r, b)| (l.min(x), t.min(y), r.max(x), b.max(y))));
        }
    }
    (bbox, total)
}

/// C# draws glyphs with DirectWrite's hinted rasterizer; this fills the same unhinted outlines with tiny-skia, so
/// glyph edges differ pixel by pixel while the layout matches (`text_layout_matches_csharp`). What is compared here:
/// the box around the solidly inked pixels is within 1 px of C#'s on every side, and the total ink. DirectWrite
/// hints and applies a text gamma that makes glyphs lighter: measured, ours carry 6% to 29% more ink (aliased text
/// the most), except aliased text at a fractional size, which GDI hints at the next whole size: 15% less. The check
/// allows 0.85 to 1.30 times C#'s.
#[test]
fn text_renders_close_to_csharp() {
    if !fonts_available() {
        return;
    }
    let goldens = read_pixels("text.bin");
    let mut failures = Vec::new();
    for (name, t) in text_layers() {
        let color = t.color;
        let actual = compositor::flatten(&doc_sized(128, 64, vec![Layer::text("Text", t)]));
        let golden = &goldens.iter().find(|(n, _)| *n == format!("text/{name}")).expect("golden").1;
        // The golden holds only alpha.
        let alpha: Vec<u8> = actual.data().chunks_exact(4).map(|p| p[3]).collect();
        let (ab, ai) = ink(&alpha, 128, 128);
        let (eb, ei) = ink(&golden.rgba, 128, 128);
        let d = diff(&alpha, &golden.rgba);
        if std::env::var("PE_TEXT_PAIRS").is_ok() {
            let mut pairs: std::collections::BTreeMap<(u8, u8), u32> = Default::default();
            for (a, e) in alpha.iter().zip(&golden.rgba) {
                if a != e {
                    *pairs.entry((*a, *e)).or_default() += 1;
                }
            }
            println!("  pairs (rust, c#): {pairs:?}");
            let mut all: std::collections::BTreeMap<u8, std::collections::BTreeSet<u8>> = Default::default();
            for (a, e) in alpha.iter().zip(&golden.rgba) {
                all.entry(*a).or_default().insert(*e);
            }
            println!("  map: {all:?}");
        }
        let ratio = if ei == 0 { if ai == 0 { 1.0 } else { f64::INFINITY } } else { ai as f64 / ei as f64 };
        let box_off = match (ab, eb) {
            (Some(a), Some(e)) => [a.0.abs_diff(e.0), a.1.abs_diff(e.1), a.2.abs_diff(e.2), a.3.abs_diff(e.3)].into_iter().max().unwrap_or(0),
            (None, None) => 0,
            _ => usize::MAX,
        };
        println!("text/{name}: box {box_off} px off, ink {:.3} of C#, alpha max {} in {} pixels", ratio, d.max, d.channels);
        if box_off > 1 || !(0.85..=1.30).contains(&ratio) {
            failures.push(format!("text/{name}: box {box_off} px off, ink {ratio:.3} of C#"));
        }
        // The golden has no colour; a fully inked pixel must be the layer's colour.
        if let Some(px) = actual.data().chunks_exact(4).find(|p| p[3] == 255)
            && px[..3] != [color.r, color.g, color.b]
        {
            failures.push(format!("text/{name}: solid pixel {px:?}, layer colour {color:?}"));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

fn produce_paths() -> String {
    let mut s = String::new();
    let mut doc = PhotoDocument::new(16, 16);
    doc.title = "Test".into();
    let log = |doc: &PhotoDocument, label: &str| {
        let names: Vec<&str> = doc.history().entries().iter().map(|e| e.name.as_str()).collect();
        let paths: Vec<&str> = doc.paths.iter().map(|p| p.name.as_str()).collect();
        format!(
            "## {label}\nhistory=[{}] index={} paths=[{}] work={} active={}\n",
            names.join(", "),
            doc.history().index(),
            paths.join(", "),
            doc.work_path.as_ref().map_or("-".to_string(), |w| w.sub_paths.len().to_string()),
            doc.active_path_name().unwrap_or_else(|| "-".into())
        )
    };
    doc.init_history("Open");
    doc.work_path = Some(vector_sample());
    doc.active_path = Some(ActivePath::Work);
    doc.commit("Work");
    s += &log(&doc, "work");
    doc.paths.push(NamedPath { name: "Path 1".into(), path: vector_sample() });
    doc.paths.push(NamedPath { name: "Path 2".into(), path: VectorPath::default() });
    doc.active_path = Some(ActivePath::Saved(1));
    doc.commit("Save");
    s += &log(&doc, "saved");
    doc.undo();
    s += &log(&doc, "undo_saved");
    doc.redo();
    s += &log(&doc, "redo");
    doc.active_path = Some(ActivePath::Work);
    doc.jump_to(0);
    s += &log(&doc, "jump_start_from_work");
    doc.jump_to(2);
    s += &log(&doc, "jump_end");
    doc.active_path = Some(ActivePath::Saved(0));
    doc.commit("Edit");
    doc.undo();
    s += &log(&doc, "undo_keeps_saved");
    doc.active_path = Some(ActivePath::Work);
    doc.jump_to(1);
    s += &log(&doc, "jump_keeps_work");
    s
}

fn vector_sample() -> VectorPath {
    let a = SubPath::new(vec![
            PathAnchor::corner(pt(2.0, 3.0)),
            PathAnchor::new(pt(20.0, 4.0), pt(16.0, 1.0), pt(24.0, 8.0), true),
            PathAnchor::corner(pt(18.0, 22.0)),
            PathAnchor::new(pt(5.0, 19.0), pt(9.0, 23.0), pt(5.0, 19.0), false),
        ], true);
    let b = SubPath::new(vec![PathAnchor::corner(pt(26.0, 26.0)), PathAnchor::new(pt(30.0, 12.0), pt(31.0, 20.0), pt(29.0, 6.0), true)], false);
    VectorPath { sub_paths: vec![a, b], fill_type: FillType::Winding }
}

#[test]
fn paths_follow_history_as_in_csharp() {
    assert_eq!(produce_paths(), read_text("paths.txt"));
}
