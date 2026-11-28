//! Fill, frame and smart object layers, layer styles and adjustment settings against the C# core:
//! `Part3.RenderCases` and `AdjustmentCases` in `scripts/photo-editor-parity/Part3.cs`, compared with
//! `tests/golden/kinds.bin` and `adjustments.txt`.

mod common;

use std::collections::HashMap;

use common::*;
use sharex_photo_editor::geometry::Rect;
use sharex_photo_editor::resources::FOREGROUND_TO_TRANSPARENT;
use sharex_photo_editor::shape::StrokePosition;
use sharex_photo_editor::tiny_skia::Pixmap;
use sharex_photo_editor::{
    AdjustmentKind, AdjustmentSettings, Color, FillContent, FillKind, FrameContent, GradientDefinition, GradientStop, GradientType, Layer, LayerBlendMode,
    LayerStyle, Matrix, PatternDefinition, PhotoDocument, PointI, SmartObjectContent, compositor,
};

const S: i32 = 32;

fn flat(layers: Vec<Layer>) -> Pixmap {
    let mut doc = PhotoDocument::with_options(S, S, 72.0, false, None);
    let root = doc.root().id();
    for l in layers {
        doc.add_to_group(root, l, None);
    }
    compositor::flatten(&doc)
}

fn gradient(t: GradientType, reverse: bool, angle: f32) -> GradientDefinition {
    GradientDefinition {
        name: "Test".into(),
        gradient_type: t,
        reverse,
        angle,
        stops: vec![
            GradientStop::new(0.0, Color::rgb(255, 0, 0)),
            GradientStop::new(0.4, Color::rgba(0, 200, 50, 128)),
            GradientStop::new(1.0, Color::rgb(20, 40, 255)),
        ],
        ..GradientDefinition::default()
    }
}

fn fill(f: FillContent) -> Layer {
    Layer::fill("Fill", f)
}

fn styled(set: impl Fn(&mut LayerStyle)) -> Layer {
    let mut style = LayerStyle::default();
    set(&mut style);
    let mut shape = Layer::raster("Shape", surface(2, 14, 12), PointI::new(8, 9));
    shape.style = Some(style);
    shape.fill_opacity = 0.8;
    shape
}

type StyleCase = (&'static str, Box<dyn Fn(&mut LayerStyle)>);

fn produce() -> HashMap<String, Pixmap> {
    let mut out = HashMap::new();
    out.insert("fill/solid".into(), flat(vec![fill(FillContent { color: Color::rgba(40, 90, 200, 180), ..FillContent::default() })]));
    for t in [GradientType::Linear, GradientType::Radial, GradientType::Angle, GradientType::Reflected, GradientType::Diamond] {
        for reverse in [false, true] {
            let f = FillContent { fill_kind: FillKind::Gradient, gradient: gradient(t, reverse, 30.0), ..FillContent::default() };
            out.insert(format!("fill/{}/{}", t.id(), if reverse { "True" } else { "False" }), flat(vec![fill(f)]));
        }
    }
    let tile = PatternDefinition { name: "Tile".into(), tile: pixmap(2, 6, 5) };
    for (name, scale) in [("fill/pattern", 1.0), ("fill/pattern_scaled", 2.0)] {
        let f = FillContent { fill_kind: FillKind::Pattern, pattern: Some(tile.clone()), pattern_scale: scale, ..FillContent::default() };
        out.insert(name.into(), flat(vec![fill(f)]));
    }
    out.insert("fill/pattern_missing".into(), flat(vec![fill(FillContent { fill_kind: FillKind::Pattern, ..FillContent::default() })]));
    for ellipse in [false, true] {
        let mut frame = FrameContent::new(Rect::new(4.0, 5.0, 27.0, 24.0), ellipse);
        frame.stroke_color = Color::rgb(200, 30, 30);
        frame.stroke_width = 2.0;
        frame.place_content(surface(1, 12, 9));
        let name = format!("frame/{}", if ellipse { "ellipse" } else { "rect" });
        out.insert(name, flat(vec![raster_at("Base", 0, S, S, 0, 0), Layer::frame("Frame", frame)]));
    }
    let mut empty = FrameContent::new(Rect::new(4.0, 5.0, 27.0, 24.0), false);
    empty.stroke_color = Color::BLACK;
    empty.stroke_width = 1.5;
    out.insert("frame/empty".into(), flat(vec![Layer::frame("Frame", empty)]));
    let mut smart = SmartObjectContent::new(surface(1, 16, 12));
    smart.transform = Matrix::translation(5.0, 7.0);
    out.insert("smart/translate".into(), flat(vec![Layer::smart_object("Smart", smart)]));
    let mut turned = SmartObjectContent::new(surface(1, 16, 12));
    turned.transform = Matrix::scale(1.5, 1.25).post_concat(&Matrix::rotation_degrees(20.0)).post_concat(&Matrix::translation(9.0, 2.0));
    out.insert("smart/rotate_scale".into(), flat(vec![Layer::smart_object("Smart", turned)]));

    let styles: Vec<StyleCase> = vec![
        ("drop_shadow", Box::new(|s| s.drop_shadow = true)),
        (
            "drop_shadow_angle",
            Box::new(|s| {
                s.drop_shadow = true;
                s.shadow_angle = 45.0;
                s.shadow_distance = 3.0;
                s.shadow_size = 2.0;
                s.shadow_color = Color::rgb(0, 0, 120);
            }),
        ),
        ("stroke_outside", Box::new(|s| s.stroke = true)),
        (
            "stroke_inside",
            Box::new(|s| {
                s.stroke = true;
                s.stroke_position = StrokePosition::Inside;
                s.stroke_size = 2.0;
                s.stroke_color = Color::rgb(255, 0, 0);
            }),
        ),
        (
            "stroke_center",
            Box::new(|s| {
                s.stroke = true;
                s.stroke_position = StrokePosition::Center;
                s.stroke_size = 3.0;
                s.stroke_opacity = 0.6;
            }),
        ),
        (
            "outer_glow",
            Box::new(|s| {
                s.outer_glow = true;
                s.glow_size = 4.0;
            }),
        ),
        (
            "color_overlay",
            Box::new(|s| {
                s.color_overlay = true;
                s.overlay_opacity = 0.7;
            }),
        ),
        ("inner_shadow", Box::new(|s| s.inner_shadow = true)),
        (
            "all",
            Box::new(|s| {
                s.drop_shadow = true;
                s.stroke = true;
                s.outer_glow = true;
                s.glow_size = 3.0;
                s.color_overlay = true;
                s.overlay_opacity = 0.3;
                s.inner_shadow = true;
                s.inner_shadow_distance = 2.0;
            }),
        ),
    ];
    for (name, set) in styles {
        out.insert(format!("style/{name}"), flat(vec![styled(set)]));
    }
    let mut on_base = Layer::raster("Shape", surface(2, 14, 12), PointI::new(8, 9));
    on_base.style = Some(LayerStyle { stroke: true, drop_shadow: true, ..LayerStyle::default() });
    on_base.blend_mode = LayerBlendMode::Multiply;
    on_base.opacity = 0.8;
    out.insert("style/on_base".into(), flat(vec![raster_at("Base", 0, S, S, 0, 0), on_base]));
    let mut none = Layer::raster("Shape", surface(2, 14, 12), PointI::new(8, 9));
    none.style = Some(LayerStyle::default());
    none.fill_opacity = 0.5;
    out.insert("style/none".into(), flat(vec![none]));
    out
}

/// Measured against C#, per family:
/// - solid and pattern fills, rectangle frames, strokes, color overlays and styles without effects: the same pixels;
/// - gradients: 1 level in about 750 of 4096 channels (Skia interpolates in its float pipeline);
/// - an ellipse frame: 3 levels on its antialiased edge (tiny-skia supersamples, Skia computes coverage);
/// - smart objects: 1 level in a few channels (the cubic resampler);
/// - outer glow: 1 level; drop and inner shadows: up to 14 levels where the blurred edge falls, as Skia's blur for
///   small sigmas is not the box blur `sharex-imaging` reproduces (#709).
#[test]
fn kinds_and_styles_match_csharp() {
    compare_all("kinds.bin", &produce(), &|name| {
        if name.starts_with("fill/") && !name.contains("pattern") && name != "fill/solid" {
            Some((1, 800))
        } else if name == "frame/ellipse" {
            Some((3, 250))
        } else if name.starts_with("smart/") {
            Some((1, 10))
        } else if name == "style/outer_glow" {
            Some((1, 100))
        } else if ["style/drop_shadow", "style/drop_shadow_angle", "style/inner_shadow", "style/all", "style/on_base"].contains(&name) {
            Some((14, 620))
        } else {
            None
        }
    });
}

fn produce_adjustments() -> String {
    let f = |v: f32| v.to_string();
    let mut s = String::new();
    for &kind in AdjustmentKind::ALL {
        let a = AdjustmentSettings::new(kind);
        s += &format!("## {}\nname={} color=#{}\n", kind.id(), kind.name(), a.color.to_hex(true));
        s += &format!("values={}\n", a.values.iter().map(|(k, v)| format!("{k}={}", f(*v))).collect::<Vec<_>>().join(","));
        let curves: Vec<String> = a
            .curves
            .iter()
            .map(|c| match c {
                None => "-".to_string(),
                Some(points) => points.iter().map(|p| format!("{},{}", f(p.x), f(p.y))).collect::<Vec<_>>().join(" "),
            })
            .collect();
        s += &format!("curves={}\n", curves.join("|"));
    }
    s += "## gradients\n";
    for g in GradientDefinition::presets(Color::rgb(10, 20, 30), Color::rgb(250, 240, 230)) {
        let lut: Vec<u8> = g.build_lut().iter().flat_map(|v| v.to_le_bytes()).collect();
        let samples: Vec<String> = [0.0f32, 0.1, 0.33, 0.5, 0.99, 1.0].iter().map(|&t| g.sample(t).to_hex(true)).collect();
        s += &format!(
            "{} display={} dynamic={} lut={} samples={}\n",
            g.name,
            g.display_name(),
            if g.is_dynamic() { "1" } else { "0" },
            hash(&lut),
            samples.join(" ")
        );
    }
    let r = gradient(GradientType::Linear, true, 30.0);
    s += &format!("reverse samples={}\n", [0.0f32, 0.25, 0.6, 1.0].iter().map(|&t| r.sample(t).to_hex(true)).collect::<Vec<_>>().join(" "));
    let resolved = GradientDefinition::two_color(Color::rgb(255, 0, 0), Color::rgb(0, 0, 255), FOREGROUND_TO_TRANSPARENT)
        .resolve_colors(Color::rgb(1, 2, 3), Color::rgb(4, 5, 6));
    s += &format!("resolved={}\n", resolved.stops.iter().map(|st| format!("{}:{}", f(st.position), st.color.to_hex(true))).collect::<Vec<_>>().join(" "));
    s
}

#[test]
fn adjustment_settings_and_gradients_match_csharp() {
    let expected = sections(&read_text("adjustments.txt"));
    let actual = sections(&produce_adjustments());
    assert_eq!(actual.len(), expected.len());
    for ((label, a), (el, e)) in actual.iter().zip(&expected) {
        assert_eq!(label, el);
        assert_eq!(a, e, "{label}");
    }
}
