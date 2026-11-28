//! The Image menu's transforms against the C# core: `Part4.Cases` in `scripts/photo-editor-parity/Part4.cs`,
//! compared with `tests/golden/transforms.bin` (pixels, masks) and `transforms.txt` (geometry and items).

mod common;

use std::collections::BTreeMap;
use std::fmt::Write;

use common::*;
use sharex_photo_editor::geometry::Size;
use sharex_photo_editor::items::{AlphaChannel, ColorSamplerPoint, CountItem, Guide, NoteItem, SliceItem};
use sharex_photo_editor::tiny_skia::Pixmap;
use sharex_photo_editor::transforms::{self, CanvasAnchor};
use sharex_photo_editor::{
    Color, FillType, FrameContent, Layer, LayerContent, Mask, Matrix, NamedPath, PathAnchor, PhotoDocument, Point, PointI, Rect, RectI,
    ResampleMethod, ShapeContent, SmartObjectContent, SubPath, TextContent, VectorPath, compositor,
};

const W: i32 = 20;
const H: i32 = 14;
const BACKGROUND: Color = Color::rgba(30, 60, 90, 255);

fn f(v: f32) -> String {
    v.to_string()
}

fn p(v: Point) -> String {
    format!("{},{}", f(v.x), f(v.y))
}

fn r(v: Rect) -> String {
    format!("{},{},{},{}", f(v.left), f(v.top), f(v.right), f(v.bottom))
}

fn ri(v: RectI) -> String {
    format!("{},{},{},{}", v.left, v.top, v.right, v.bottom)
}

fn m(v: &Matrix) -> String {
    v.values.iter().map(|&x| f(x)).collect::<Vec<_>>().join(",")
}

fn b(v: bool) -> &'static str {
    if v { "1" } else { "0" }
}

fn dump_path(path: &VectorPath) -> String {
    let mut s = format!("fill={} subs={}\n", path.fill_type.id(), path.sub_paths.len());
    for sub in &path.sub_paths {
        s += &format!("  closed={}", b(sub.closed));
        for a in &sub.anchors {
            s += &format!(" [{} {} {} {}]", p(a.point), p(a.r#in), p(a.out), b(a.smooth));
        }
        s += "\n";
    }
    s
}

/// `Part2.SamplePath`.
fn sample_path() -> VectorPath {
    let pt = Point::new;
    let a = SubPath {
        closed: true,
        anchors: vec![
            PathAnchor::corner(pt(2.0, 3.0)),
            PathAnchor::new(pt(20.0, 4.0), pt(16.0, 1.0), pt(24.0, 8.0), true),
            PathAnchor::corner(pt(18.0, 22.0)),
            PathAnchor::new(pt(5.0, 19.0), pt(9.0, 23.0), pt(5.0, 19.0), false),
        ],
    };
    let b = SubPath {
        closed: false,
        anchors: vec![PathAnchor::corner(pt(26.0, 26.0)), PathAnchor::new(pt(30.0, 12.0), pt(31.0, 20.0), pt(29.0, 6.0), true)],
    };
    VectorPath { sub_paths: vec![a, b], fill_type: FillType::Winding }
}

/// `Part4.Build`.
fn build() -> PhotoDocument {
    let mut doc = PhotoDocument::with_options(W, H, 72.0, false, None);
    doc.title = "Test".into();
    let root = doc.root().id();
    let mut background = Layer::raster("Background", surface(2, W, H), PointI::new(0, 0));
    background.is_background = true;
    let mut paint = Layer::raster("Paint", surface(0, 9, 7), PointI::new(6, 4));
    paint.mask = Some(mask_sized(1, W, H));
    let paint_id = paint.id();
    let text = TextContent { text: "Hi".into(), position: Point::new(3.0, 2.0), box_size: Size::new(8.0, 5.0), font_size: 6.0, ..TextContent::default() };
    let mut smart = SmartObjectContent::new(surface(1, 8, 8));
    smart.transform = Matrix::translation(3.0, 2.0);
    let mut frame = FrameContent::new(Rect::new(2.0, 3.0, 12.0, 9.0), false);
    frame.content_rect = Rect::new(1.0, 2.0, 13.0, 11.0);
    let mut art = Layer::group("Art");
    if let LayerContent::Group(g) = &mut art.content {
        g.artboard_bounds = Some(RectI::new(2, 2, 12, 10));
        g.children.push(Layer::raster("Inner", surface(1, 6, 6), PointI::new(3, 3)));
    }
    for layer in [
        background,
        paint,
        Layer::raster("Edge", surface(1, 6, 5), PointI::new(-2, 10)),
        Layer::shape("Shape", ShapeContent::new(sample_path())),
        Layer::text("Text", text),
        Layer::smart_object("Smart", smart),
        Layer::frame("Frame", frame),
        art,
    ] {
        doc.add_to_group(root, layer, None);
    }
    doc.set_selection_live(Some(mask_sized(0, W, H)));
    doc.channels.push(AlphaChannel { name: "Alpha 1".into(), mask: mask_sized(1, W, H), visible: false });
    doc.notes.push(NoteItem { position: Point::new(4.5, 3.0), ..NoteItem::default() });
    doc.counts.push(CountItem { position: Point::new(11.0, 6.25), group: 0 });
    doc.samplers.push(ColorSamplerPoint { position: Point::new(17.0, 12.0) });
    doc.paths.push(NamedPath { name: "Path 1".into(), path: sample_path() });
    doc.work_path = Some(sample_path());
    doc.guides.push(Guide { horizontal: true, position: 5.5 });
    doc.guides.push(Guide { horizontal: false, position: 7.0 });
    doc.slices.push(SliceItem { bounds: RectI::new(1, 1, 8, 6), name: "S".into(), ..SliceItem::default() });
    doc.active_layer = Some(paint_id);
    doc
}

/// Images by name: width, height and bytes (RGBA for layers, one byte a pixel for masks).
type Images = BTreeMap<String, (i32, i32, Vec<u8>)>;

fn add_mask(images: &mut Images, name: String, mask: &Mask) {
    images.insert(name, (mask.width(), mask.height(), mask.data().to_vec()));
}

fn add_pixmap(images: &mut Images, name: String, pixmap: &Pixmap) {
    images.insert(name, (pixmap.width() as i32, pixmap.height() as i32, pixmap.data().to_vec()));
}

/// `Part4.Write`.
fn write(images: &mut Images, s: &mut String, name: &str, doc: &PhotoDocument) {
    writeln!(s, "## {name}\ndoc {}x{} res={}", doc.width(), doc.height(), f(doc.resolution)).unwrap();
    for layer in doc.root().descendants() {
        write!(s, "layer \"{}\" {}", layer.name, layer.kind().id()).unwrap();
        match &layer.content {
            LayerContent::Raster(raster) => {
                write!(s, " off={},{} size={}x{}", raster.offset.x, raster.offset.y, raster.surface.width(), raster.surface.height()).unwrap();
                add_pixmap(images, format!("{name}/{}", layer.name), raster.surface.pixmap());
            }
            LayerContent::Text(t) => write!(
                s,
                " size={} pos={} box={},{} transform={}",
                f(t.font_size),
                p(t.position),
                f(t.box_size.width),
                f(t.box_size.height),
                m(&t.transform)
            )
            .unwrap(),
            LayerContent::Shape(shape) => write!(s, "\n{}", dump_path(&shape.path).trim_end_matches('\n')).unwrap(),
            LayerContent::SmartObject(so) => write!(s, " source={}x{} transform={}", so.source.width(), so.source.height(), m(&so.transform)).unwrap(),
            LayerContent::Frame(fr) => write!(s, " frame={} content={}", r(fr.frame), r(fr.content_rect)).unwrap(),
            LayerContent::Group(g) => write!(s, " artboard={}", g.artboard_bounds.map_or("-".to_string(), ri)).unwrap(),
            _ => {}
        }
        s.push('\n');
        if let Some(mask) = &layer.mask {
            writeln!(s, "mask {}x{}", mask.width(), mask.height()).unwrap();
            add_mask(images, format!("{name}/{}/mask", layer.name), mask);
        }
    }
    if let Some(selection) = doc.selection() {
        add_mask(images, format!("{name}/selection"), selection);
    }
    for c in &doc.channels {
        add_mask(images, format!("{name}/channel/{}", c.name), &c.mask);
    }
    for n in &doc.notes {
        writeln!(s, "note {}", p(n.position)).unwrap();
    }
    for c in &doc.counts {
        writeln!(s, "count {}", p(c.position)).unwrap();
    }
    for sp in &doc.samplers {
        writeln!(s, "sampler {}", p(sp.position)).unwrap();
    }
    for g in &doc.guides {
        writeln!(s, "guide {} {}", b(g.horizontal), f(g.position)).unwrap();
    }
    for sl in &doc.slices {
        writeln!(s, "slice {}", ri(sl.bounds)).unwrap();
    }
    for path in &doc.paths {
        write!(s, "path {}\n{}", path.name, dump_path(&path.path)).unwrap();
    }
    if let Some(path) = &doc.work_path {
        write!(s, "work path\n{}", dump_path(path)).unwrap();
    }
}

fn case(images: &mut Images, s: &mut String, name: &str, transform: impl FnOnce(&mut PhotoDocument)) {
    let mut doc = build();
    transform(&mut doc);
    write(images, s, name, &doc);
}

/// `Part4.LargeCase`: a 64 x 44 document with a background and one smaller pixel layer.
fn large_case(images: &mut Images, s: &mut String, name: &str, transform: impl FnOnce(&mut PhotoDocument)) {
    let mut doc = PhotoDocument::with_options(64, 44, 72.0, false, None);
    doc.title = "Test".into();
    let root = doc.root().id();
    let mut background = Layer::raster("Background", surface(2, 64, 44), PointI::new(0, 0));
    background.is_background = true;
    doc.add_to_group(root, background, None);
    doc.add_to_group(root, Layer::raster("Paint", surface(0, 40, 30), PointI::new(10, 6)), None);
    transform(&mut doc);
    write(images, s, name, &doc);
}

fn paint_layer(doc: &mut PhotoDocument, index: usize) -> &mut Layer {
    let id = doc.root().children()[index].id();
    doc.find_layer_mut(id).unwrap()
}

fn produce() -> (Images, String) {
    let mut images = Images::new();
    let mut s = String::new();
    let im = &mut images;
    case(im, &mut s, "crop/keep", |d| transforms::crop(d, RectI::new(3, 2, 15, 11), false, BACKGROUND));
    case(im, &mut s, "crop/delete", |d| transforms::crop(d, RectI::new(3, 2, 15, 11), true, BACKGROUND));
    case(im, &mut s, "crop/outside", |d| transforms::crop(d, RectI::new(-3, -2, 22, 16), true, BACKGROUND));
    case(im, &mut s, "crop_rotated/flat", |d| {
        transforms::crop_rotated(d, Point::new(10.3, 7.0), Size::new(12.0, 8.0), 0.005, true, BACKGROUND, ResampleMethod::Bicubic)
    });
    for method in ResampleMethod::ALL {
        case(im, &mut s, &format!("crop_rotated/{}", method.id()), |d| {
            transforms::crop_rotated(d, Point::new(10.0, 7.0), Size::new(12.4, 8.6), 30.0, true, BACKGROUND, method)
        });
    }
    let quad = [Point::new(2.0, 1.0), Point::new(18.0, 3.0), Point::new(17.0, 13.0), Point::new(1.0, 12.0)];
    for method in [ResampleMethod::NearestNeighbor, ResampleMethod::Bilinear, ResampleMethod::Bicubic] {
        case(im, &mut s, &format!("perspective/{}", method.id()), |d| transforms::perspective_crop(d, &quad, 16, 12, method));
    }
    for method in ResampleMethod::ALL {
        case(im, &mut s, &format!("resize/{}/up", method.id()), |d| transforms::resize_image(d, 30, 21, method, None));
        case(im, &mut s, &format!("resize/{}/down", method.id()), |d| transforms::resize_image(d, 15, 10, method, Some(96.0)));
        case(im, &mut s, &format!("resize/{}/small", method.id()), |d| transforms::resize_image(d, 6, 4, method, None));
    }
    case(im, &mut s, "resize/stretch", |d| transforms::resize_image(d, 26, 9, ResampleMethod::Bicubic, None));
    let yellow = Color::rgba(200, 180, 40, 255);
    for anchor in CanvasAnchor::ALL {
        case(im, &mut s, &format!("canvas/{}", anchor.id()), |d| transforms::canvas_size(d, 25, 17, anchor, yellow));
    }
    case(im, &mut s, "canvas/shrink", |d| transforms::canvas_size(d, 14, 10, CanvasAnchor::Center, yellow));
    case(im, &mut s, "canvas/translucent", |d| transforms::canvas_size(d, 24, 16, CanvasAnchor::TopLeft, Color::rgba(200, 100, 50, 128)));
    for deg in [90.0f32, 180.0, 270.0, -90.0, 30.0, -45.0] {
        case(im, &mut s, &format!("rotate/{deg}"), |d| transforms::rotate(d, deg, BACKGROUND));
    }
    case(im, &mut s, "flip/h", |d| transforms::flip(d, true));
    case(im, &mut s, "flip/v", |d| transforms::flip(d, false));
    case(im, &mut s, "in_place/rotate", |d| {
        let rot = rotation_about(25.0, 10.0, 7.0);
        transforms::transform_layer_in_place(paint_layer(d, 1), &rot, W, H, ResampleMethod::Bicubic, None)
    });
    case(im, &mut s, "in_place/scale", |d| {
        transforms::transform_layer_in_place(paint_layer(d, 1), &scale_about(3.0, 5.0, 5.0), W, H, ResampleMethod::NearestNeighbor, None)
    });
    case(im, &mut s, "in_place/group", |d| {
        transforms::transform_layer_in_place(paint_layer(d, 7), &Matrix::translation(2.5, 1.0), W, H, ResampleMethod::Bilinear, None)
    });
    case(im, &mut s, "in_place/background", |d| {
        transforms::transform_layer_in_place(paint_layer(d, 0), &Matrix::scale(0.5, 0.5), W, H, ResampleMethod::BicubicSmoother, None)
    });

    // Past 28 pixels Skia antialiases a rotated image's edges with its analytic rasterizer.
    large_case(im, &mut s, "large/rotate", |d| transforms::rotate(d, 30.0, BACKGROUND));
    large_case(im, &mut s, "large/crop_rotated", |d| {
        transforms::crop_rotated(d, Point::new(32.0, 22.0), Size::new(40.0, 26.0), -20.0, true, BACKGROUND, ResampleMethod::Bicubic)
    });
    add_mask(im, "large/mask".into(), &transforms::transform_mask(&mask_sized(0, 64, 44), &rotation_about(25.0, 32.0, 22.0), 64, 44, true));

    s += "## bounds\n";
    let doc = build();
    writeln!(s, "content {}", ri(transforms::content_bounds(&doc))).unwrap();
    let flat = compositor::flatten(&doc);
    for transparent in [true, false] {
        for top_left in [true, false] {
            writeln!(s, "trim {}{} {}", b(transparent), b(top_left), ri(transforms::trim_bounds(&flat, transparent, top_left))).unwrap();
        }
    }
    let mut framed = Pixmap::new(10, 8).unwrap();
    let fill_rect = |p: &mut Pixmap, x0: i32, y0: i32, w: i32, h: i32, c: [u8; 4]| {
        for y in y0..y0 + h {
            for x in x0..x0 + w {
                let i = ((y * p.width() as i32 + x) * 4) as usize;
                p.data_mut()[i..i + 4].copy_from_slice(&c);
            }
        }
    };
    fill_rect(&mut framed, 0, 0, 10, 8, [10, 200, 30, 255]);
    fill_rect(&mut framed, 3, 2, 4, 3, [13, 200, 30, 255]);
    writeln!(s, "trim_color {}", ri(transforms::trim_bounds(&framed, false, true))).unwrap();
    fill_rect(&mut framed, 1, 5, 2, 1, [13, 204, 30, 255]);
    writeln!(s, "trim_color2 {}", ri(transforms::trim_bounds(&framed, false, false))).unwrap();
    for anchor in CanvasAnchor::ALL {
        let o = transforms::anchor_offset(anchor, 20, 14, 25, 9);
        writeln!(s, "anchor {} {},{}", anchor.id(), o.x, o.y).unwrap();
    }
    let unit = Rect::from_xywh(0.0, 0.0, 16.0, 12.0);
    writeln!(s, "quad_to_rect {}", m(&transforms::quad_to_rect(&quad, unit))).unwrap();
    let parallelogram = [Point::new(2.0, 1.0), Point::new(18.0, 3.0), Point::new(17.0, 13.0), Point::new(1.0, 11.0)];
    writeln!(s, "quad_to_rect_affine {}", m(&transforms::quad_to_rect(&parallelogram, unit))).unwrap();
    writeln!(s, "rect_to_quad {}", m(&transforms::rect_to_quad(Rect::from_xywh(1.0, 2.0, 16.0, 12.0), &quad))).unwrap();

    let source = pixmap(0, 12, 9);
    for method in ResampleMethod::ALL {
        for (rw, rh) in [(12, 9), (25, 19), (9, 7), (5, 4), (2, 1), (13, 9)] {
            add_pixmap(im, format!("image_resize/{}/{rw}x{rh}", method.id()), &transforms::resize_image_pixels(&source, rw, rh, method));
        }
        let t = rotation_about(17.0, 6.0, 4.0).post_concat(&Matrix::translation(2.25, 1.5));
        add_pixmap(im, format!("image_transform/{}", method.id()), &transforms::transform_image(&source, &t, 16, 14, method));
        add_pixmap(im, format!("image_move/{}", method.id()), &transforms::transform_image(&source, &Matrix::translation(2.5, -1.25), 16, 12, method));
    }
    let mask = mask_sized(0, 12, 9);
    for (n, mat) in [
        ("rotate", rotation_about(-20.0, 6.0, 4.0)),
        ("scale", Matrix::scale(1.7, 0.6)),
        ("move", Matrix::translation(1.5, 2.0)),
        ("whole", Matrix::translation(3.0, -2.0)),
    ] {
        for aa in [true, false] {
            add_mask(im, format!("mask_transform/{n}/{}", b(aa)), &transforms::transform_mask(&mask, &mat, 16, 12, aa));
        }
    }
    (images, s)
}

/// `SKMatrix.CreateRotationDegrees(degrees, px, py)`: SkiaSharp sets the pivot's translation from the sine and cosine.
fn rotation_about(degrees: f32, px: f32, py: f32) -> Matrix {
    let mut rot = Matrix::rotation_degrees(degrees);
    let (sin, cos) = (rot.values[3], rot.values[0]);
    rot.values[2] = sin * py + (1.0 - cos) * px;
    rot.values[5] = -sin * px + (1.0 - cos) * py;
    rot
}

/// `SKMatrix.CreateScale(sx, sy, px, py)`.
fn scale_about(scale: f32, px: f32, py: f32) -> Matrix {
    Matrix::new([scale, 0.0, px - scale * px, 0.0, scale, py - scale * py, 0.0, 0.0, 1.0])
}

/// The largest channel difference each image may have from C#, and how many channels may differ. Anything not
/// listed must be exact.
fn tolerance(name: &str) -> Option<(u8, usize)> {
    // Rotated images past 28 pixels: Skia antialiases their edges with its analytic rasterizer, which the resampler
    // approximates with the exact covered area. Only edge pixels differ (measured: up to 34 levels, 543 channels).
    name.starts_with("large/").then_some((40, 600))
}

#[test]
fn transforms_match_the_csharp_core() {
    let (images, text) = produce();
    // Geometry and items.
    let expected = sections(&read_text("transforms.txt"));
    let actual = sections(&text);
    assert_eq!(actual.iter().map(|s| &s.0).collect::<Vec<_>>(), expected.iter().map(|s| &s.0).collect::<Vec<_>>(), "sections");
    let mut text_failures = Vec::new();
    let mut inexact = 0;
    for ((label, a), (_, e)) in actual.iter().zip(&expected) {
        match compare_section(a, e, 1e-4) {
            Ok(d) if d > 0.0 => inexact += 1,
            Ok(_) => {}
            Err(err) => text_failures.push(format!("{label}: {err}")),
        }
    }
    println!("transforms.txt: {} sections, {inexact} within 1e-4", actual.len());
    // Pixels.
    let goldens = read_pixels("transforms.bin");
    let mut failures = Vec::new();
    let (mut exact, mut report) = (0, String::new());
    for (name, g) in &goldens {
        let Some((w, h, data)) = images.get(name) else {
            failures.push(format!("{name}: no Rust result"));
            continue;
        };
        if (*w, *h) != (g.width, g.height) {
            failures.push(format!("{name}: {w}x{h}, C# has {}x{}", g.width, g.height));
            continue;
        }
        let d = diff(data, &g.rgba);
        let (allowed, channels) = tolerance(name).unwrap_or((0, 0));
        if d.max == 0 {
            exact += 1;
        } else {
            let ch = data.len() / (*w * *h) as usize;
            let i = data.iter().zip(&g.rgba).position(|(a, e)| a != e).unwrap_or(0);
            let (px, c) = (i / ch, i % ch);
            writeln!(
                report,
                "{name}: max {} in {} channels, first at {},{} channel {c}: {} (C# {})",
                d.max,
                d.channels,
                px as i32 % w,
                px as i32 / w,
                data[i],
                g.rgba[i]
            )
            .unwrap();
        }
        if d.max > allowed || d.channels > channels {
            failures.push(format!("{name}: max {} in {} of {} channels, allowed {allowed} in {channels}", d.max, d.channels, data.len()));
        }
    }
    assert_eq!(goldens.len(), images.len(), "number of images");
    println!("transforms.bin: {exact} of {} exact\n{report}", goldens.len());
    assert!(text_failures.is_empty(), "transforms.txt:\n{}", text_failures.join("\n"));
    assert!(failures.is_empty(), "transforms.bin:\n{}", failures.join("\n"));
}
