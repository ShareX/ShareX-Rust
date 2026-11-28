//! PE-04 part 5b against the C# core: exporting frames, animations and sprite sheets, compared with what
//! `scripts/pixel-editor-parity/ExportScenarios.cs` wrote (`tests/golden/export.json` and the files in
//! `tests/golden/export`).
//!
//! GIFs match C#'s bytes exactly. APNGs match chunk for chunk, with the zlib data compared once inflated (the two
//! zlib libraries compress differently). JPEGs are lossy and come from different encoders, so they are compared within
//! a tolerance; WebP is written lossless here (`DIFFERENCES.md` D065), so it is compared with the frame itself.

mod common;

use std::io::Read;
use std::path::{Path, PathBuf};

use common::{GoldenFile, Rng, buffer, rect};
use serde_json::{Map, Value, json};
use sharex_pixel_editor::export::{self, ExportOptions, SheetLayout};
use sharex_pixel_editor::{Layer, PixelBuffer, Sprite, argb, codec, project};

fn golden_dir(sub: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests").join("golden").join(sub)
}

/// `ExportScenarios.Sprites`.
fn sprites() -> Vec<(&'static str, Sprite)> {
    let folder = golden_dir("projects");
    let mut sprites: Vec<(&'static str, Sprite)> = ["layers", "frames", "tilemap"]
        .into_iter()
        .map(|name| (name, project::load_project(&folder.join(format!("{name}.sxpixel"))).expect("project")))
        .collect();
    let mut rng = Rng::new(29);
    sprites.push(("colors", Sprite::from_buffer(rng.buffer(24, 20, false), "Colors", "Layer 1")));
    sprites.push(("coarse", Sprite::from_buffer(rng.buffer(9, 7, true), "Coarse", "Layer 1")));
    sprites.push(("trim", project::load_project(&golden_dir("export").join("trim.sxpixel")).expect("trim project")));
    sprites
}

fn all_frames(sprite: &Sprite) -> Vec<i32> {
    (0..sprite.frame_count()).collect()
}

/// `ExportScenarios.SheetFrames`: every frame, then the first two again.
fn sheet_frames(sprite: &Sprite) -> Vec<i32> {
    let mut frames = all_frames(sprite);
    frames.extend(all_frames(sprite).into_iter().take(2));
    frames
}

/// `ExportScenarios.SheetOptions`, over the given frames.
fn sheet_options(frames: &[i32]) -> Vec<(&'static str, ExportOptions<'_>)> {
    let make = |layout, trim, merge, padding, spacing, scale, columns| ExportOptions {
        frames,
        layout,
        trim,
        merge_duplicates: merge,
        padding,
        spacing,
        scale,
        columns,
        ..ExportOptions::default()
    };
    use SheetLayout::*;
    vec![
        ("horizontal", make(Horizontal, false, false, 0, 0, 1, 3)),
        ("vertical-padded", make(Vertical, false, false, 2, 1, 1, 3)),
        ("grid", make(Grid, false, true, 0, 0, 1, 3)),
        ("grid-wide", make(Grid, false, false, 0, 3, 1, 50)),
        ("grid-trim", make(Grid, true, true, 1, 2, 1, 3)),
        ("horizontal-trim-scaled", make(Horizontal, true, false, 0, 0, 2, 3)),
        ("packed", make(Packed, true, false, 0, 0, 1, 3)),
        ("packed-merged", make(Packed, true, true, 3, 1, 1, 3)),
        ("packed-untrimmed", make(Packed, false, false, 0, 2, 2, 3)),
    ]
}

/// `ExportScenarios.Hash`: the size and the 64-bit FNV-1a hash of the pixels' little-endian bytes.
fn hash(b: &PixelBuffer) -> Value {
    let mut hash: u64 = 0xCBF2_9CE4_8422_2325;
    for p in b.pixels() {
        for byte in p.to_le_bytes() {
            hash ^= u64::from(byte);
            hash = hash.wrapping_mul(0x0000_0100_0000_01B3);
        }
    }
    Value::String(format!("{}x{}:{hash:016X}", b.width(), b.height()))
}

fn not_top(layer: &Layer) -> bool {
    layer.name != "Top"
}

#[test]
fn frames_render_as_in_csharp() {
    let mut g = GoldenFile::load("export");
    let mut render = Map::new();
    let mut plans = Map::new();
    let mut sheets = Map::new();
    for (name, sprite) in sprites() {
        let small = sprite.width() * sprite.height() <= 100;
        let mut variants = vec![("1x", ExportOptions::default())];
        if small {
            variants.push(("3x", ExportOptions { scale: 3, ..ExportOptions::default() }));
            variants.push(("smooth-2x", ExportOptions { scale: 2, smooth_scale: true, ..ExportOptions::default() }));
        }
        variants.push(("no-top", ExportOptions { layer_filter: Some(&not_top), ..ExportOptions::default() }));
        let mut frames = Map::new();
        for (variant, options) in &variants {
            let rendered = all_frames(&sprite).into_iter().map(|f| buffer(&export::render_frame(&sprite, f, options).unwrap())).collect();
            frames.insert((*variant).to_owned(), Value::Array(rendered));
        }
        render.insert(name.to_owned(), Value::Object(frames));

        let frames = sheet_frames(&sprite);
        let mut sprite_plans = Map::new();
        let mut sprite_sheets = Map::new();
        for (option, options) in sheet_options(&frames) {
            let plan = export::plan_sheet(&sprite, &options).unwrap();
            let (sheet, cells) = export::render_sheet(&sprite, &options).unwrap();
            assert_eq!(cells, plan.cells, "{name} {option}: render_sheet's cells");
            sprite_plans.insert(
                option.to_owned(),
                json!({
                    "width": plan.width,
                    "height": plan.height,
                    "images": plan.images.iter().map(hash).collect::<Vec<_>>(),
                    "sheet": hash(&sheet),
                    "positions": plan.positions.iter().map(|p| json!([p.x, p.y])).collect::<Vec<_>>(),
                    "cells": plan.cells.iter().map(|c| json!({
                        "frame": rect(c.frame),
                        "source": rect(c.source),
                        "size": [c.source_width, c.source_height],
                    })).collect::<Vec<_>>(),
                }),
            );
            let text = export::sheet_json(&sprite, &options, &format!("{name} {option}.png"), &sheet, &cells).expect("json");
            sprite_sheets.insert(option.to_owned(), serde_json::from_str(&text).expect("sheet JSON"));
        }
        plans.insert(name.to_owned(), Value::Object(sprite_plans));
        sheets.insert(name.to_owned(), Value::Object(sprite_sheets));
    }
    g.check("render", Value::Object(render));
    g.check("plans", Value::Object(plans));
    g.check("sheets", Value::Object(sheets));

    let mut sequences = Map::new();
    for count in [1usize, 9, 10, 99, 100, 101] {
        let names = export::sequence_paths(Path::new("walk cycle.png"), count)
            .iter()
            .map(|p| Value::String(p.file_name().unwrap().to_string_lossy().into_owned()))
            .collect();
        sequences.insert(count.to_string(), Value::Array(names));
    }
    g.check("sequences", Value::Object(sequences));

    // .NET's way of splitting names, for sequences and the sheet's JSON.
    let mut names = Map::new();
    for file in [".png", "walk.", "walk.cycle.png", "walk", "WALK.PNG"] {
        let folder = Path::new("out");
        let sequence = export::sequence_paths(&folder.join(file), 2)
            .iter()
            .map(|p| Value::String(p.file_name().unwrap().to_string_lossy().into_owned()))
            .collect();
        let json = export::sheet_json_path(&folder.join(file));
        names.insert(file.to_owned(), json!({ "sequence": Value::Array(sequence), "json": json.file_name().unwrap().to_string_lossy() }));
    }
    g.check("names", Value::Object(names));
    g.finish();
}

fn read_golden(file: &str) -> Vec<u8> {
    std::fs::read(golden_dir("export").join(file)).unwrap_or_else(|e| panic!("{file}: {e}"))
}

#[test]
fn gifs_match_csharp_byte_for_byte() {
    for (name, sprite) in sprites() {
        let frames = all_frames(&sprite);
        let options = ExportOptions { frames: &frames, ..ExportOptions::default() };
        let gif = export::write_gif(&sprite, Vec::new(), &options, None).expect("gif");
        assert!(gif == read_golden(&format!("{name}.gif")), "{name}.gif differs");

        let mut still = Vec::new();
        export::to_indexed(&export::render_frame(&sprite, 0, &ExportOptions::default()).unwrap()).unwrap().save_gif(&mut still).unwrap();
        assert!(still == read_golden(&format!("{name}.still.gif")), "{name}.still.gif differs");
    }
    let sprite = sprites().into_iter().find(|(n, _)| *n == "frames").unwrap().1;
    let once = ExportOptions { frames: &[3, 0, 0, 5], looping: false, scale: 2, ..ExportOptions::default() };
    assert!(export::write_gif(&sprite, Vec::new(), &once, None).unwrap() == read_golden("frames.once.gif"), "frames.once.gif differs");

    // A large frame of noise with more than 255 colours, so the LZW dictionary fills and restarts many times.
    let noise = Sprite::from_buffer(Rng::new(37).buffer(160, 120, false), "Noise", "Layer 1");
    let one = ExportOptions { frames: &[0], ..ExportOptions::default() };
    assert!(export::write_gif(&noise, Vec::new(), &one, None).unwrap() == read_golden("noise.gif"), "noise.gif differs");
}

/// A PNG's chunks, with the zlib data of `IDAT` and `fdAT` inflated (an `fdAT` keeps its sequence number first).
fn apng_chunks(png: &[u8]) -> Vec<(String, Vec<u8>)> {
    assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
    let mut chunks = Vec::new();
    let mut at = 8;
    while at < png.len() {
        let len = u32::from_be_bytes(png[at..at + 4].try_into().unwrap()) as usize;
        let kind = String::from_utf8(png[at + 4..at + 8].to_vec()).unwrap();
        let data = &png[at + 8..at + 8 + len];
        let crc = u32::from_be_bytes(png[at + 8 + len..at + 12 + len].try_into().unwrap());
        let mut checked = png[at + 4..at + 8 + len].to_vec();
        assert_eq!(crc, crc32(&mut checked), "{kind}: CRC");
        let inflate = |zlib: &[u8]| {
            let mut out = Vec::new();
            flate2::read::ZlibDecoder::new(zlib).read_to_end(&mut out).expect("zlib");
            out
        };
        let data = match kind.as_str() {
            "IDAT" => inflate(data),
            "fdAT" => [&data[..4], &inflate(&data[4..])[..]].concat(),
            _ => data.to_vec(),
        };
        chunks.push((kind, data));
        at += 12 + len;
    }
    chunks
}

fn crc32(data: &mut [u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &byte in data.iter() {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = if crc & 1 != 0 { (crc >> 1) ^ 0xEDB8_8320 } else { crc >> 1 };
        }
    }
    !crc
}

#[test]
fn apngs_match_csharp_chunk_for_chunk() {
    for (name, sprite) in sprites() {
        let frames = all_frames(&sprite);
        let options = ExportOptions { frames: &frames, ..ExportOptions::default() };
        let ours = export::write_apng(&sprite, Vec::new(), &options, None).expect("apng");
        assert_eq!(apng_chunks(&ours), apng_chunks(&read_golden(&format!("{name}.apng.png"))), "{name}.apng.png");
    }
    let sprite = sprites().into_iter().find(|(n, _)| *n == "frames").unwrap().1;
    let once = ExportOptions { frames: &[3, 0, 0, 5], looping: false, scale: 2, ..ExportOptions::default() };
    let ours = export::write_apng(&sprite, Vec::new(), &once, None).unwrap();
    assert_eq!(apng_chunks(&ours), apng_chunks(&read_golden("frames.once.apng.png")), "frames.once.apng.png");
}

fn rgba(bytes: &[u8]) -> image::RgbaImage {
    image::load_from_memory(bytes).expect("image").to_rgba8()
}

/// The frame flattened on white as straight 8-bit RGB, what both JPEG encoders are given.
fn on_white(frame: &PixelBuffer) -> Vec<u8> {
    frame
        .pixels()
        .iter()
        .flat_map(|&p| {
            let a = argb::a(p);
            let over = |c: i32| ((c * a + 127) / 255 + 255 - a) as u8;
            [over(argb::r(p)), over(argb::g(p)), over(argb::b(p))]
        })
        .collect()
}

/// Each channel's mean over the image.
fn means(rgb: &[u8]) -> [f64; 3] {
    let mut sums = [0f64; 3];
    for pixel in rgb.chunks_exact(3) {
        for (sum, &c) in sums.iter_mut().zip(pixel) {
            *sum += f64::from(c);
        }
    }
    sums.map(|s| s / (rgb.len() / 3) as f64)
}

#[test]
fn jpeg_and_webp_frames_match_csharp() {
    for (name, sprite) in sprites() {
        let frame = export::render_frame(&sprite, 0, &ExportOptions::default()).unwrap();
        // JPEG, quality 95, flattened on white. C#'s encoder subsamples the colour 4:2:0 and this one keeps it whole
        // (D065), so on these noisy frames single pixels differ a lot; each stays close to the frame here, and the
        // colours average out the same as C#'s.
        let decode = |bytes: &[u8]| image::load_from_memory(bytes).expect("jpeg").to_rgb8();
        let ours = decode(&export::encode_image(&frame, ".jpg", 95).expect("jpeg"));
        let theirs = decode(&read_golden(&format!("{name}.jpg")));
        assert_eq!(ours.dimensions(), theirs.dimensions(), "{name}.jpg size");
        let source = on_white(&frame);
        let off = ours.as_raw().iter().zip(&source).map(|(a, b)| a.abs_diff(*b)).max().unwrap();
        assert!(off <= 16, "{name}.jpg: a channel is {off} away from the frame");
        for (channel, (a, b)) in means(ours.as_raw()).iter().zip(means(theirs.as_raw())).enumerate() {
            assert!((a - b).abs() <= 3.0, "{name}.jpg: channel {channel} averages {a:.2} here and {b:.2} in C#");
        }
        // WebP: lossless here, so it decodes to the frame exactly.
        let webp = rgba(&export::encode_image(&frame, ".webp", 95).expect("webp"));
        assert_eq!(codec::from_rgba(webp.width(), webp.height(), webp.as_raw()), frame, "{name}.webp");
    }
}

#[test]
fn exported_files_are_written() {
    let folder = std::env::temp_dir().join(format!("sharex-pixel-editor-export-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let sprite = sprites().into_iter().find(|(n, _)| *n == "layers").unwrap().1;
    let frames = all_frames(&sprite);
    let options = ExportOptions { frames: &frames, ..ExportOptions::default() };

    let files = export::export_sequence(&sprite, &folder.join("walk.png"), &options).unwrap();
    assert_eq!(files.len(), frames.len());
    for (file, &f) in files.iter().zip(&frames) {
        let decoded = rgba(&std::fs::read(file).unwrap());
        assert_eq!(codec::from_rgba(decoded.width(), decoded.height(), decoded.as_raw()), export::render_frame(&sprite, f, &options).unwrap());
    }

    export::export_sheet(&sprite, &folder.join("sheet.png"), &options).unwrap();
    let json: Value = serde_json::from_slice(&std::fs::read(folder.join("sheet.json")).unwrap()).unwrap();
    assert_eq!(json["meta"]["image"], "sheet.png");
    let no_json = ExportOptions { write_metadata: false, ..options };
    export::export_sheet(&sprite, &folder.join("bare.png"), &no_json).unwrap();
    assert!(!folder.join("bare.json").exists());

    export::export_gif(&sprite, &folder.join("anim.gif"), &options, None).unwrap();
    assert_eq!(std::fs::read(folder.join("anim.gif")).unwrap(), read_golden("layers.gif"));
    // With no frames, no file, as C#'s writer creates it with the first frame.
    export::export_gif(&sprite, &folder.join("none.gif"), &ExportOptions::default(), None).unwrap();
    assert!(!folder.join("none.gif").exists());

    export::export_image(&sprite, &folder.join("still.gif"), 0, &ExportOptions::default(), 95).unwrap();
    assert_eq!(std::fs::read(folder.join("still.gif")).unwrap(), read_golden("layers.still.gif"));
    let mut progress = Vec::new();
    export::export_apng(&sprite, &folder.join("anim.png"), &options, Some(&mut |p| progress.push(p))).unwrap();
    assert_eq!(progress.last().copied(), Some(1.0));
    std::fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn bad_frames_and_sizes_are_errors() {
    let sprite = sprites().into_iter().find(|(n, _)| *n == "frames").unwrap().1;
    // C# throws reading the duration of a frame that does not exist (GIF, APNG and the sheet's JSON).
    let missing = ExportOptions { frames: &[0, 99], ..ExportOptions::default() };
    assert!(export::write_gif(&sprite, Vec::new(), &missing, None).is_err());
    assert!(export::write_apng(&sprite, Vec::new(), &missing, None).is_err());
    let (sheet, cells) = export::render_sheet(&sprite, &missing).unwrap();
    assert!(export::sheet_json(&sprite, &missing, "sheet.png", &sheet, &cells).is_err());
    let negative = ExportOptions { frames: &[-1], ..ExportOptions::default() };
    assert!(export::write_gif(&sprite, Vec::new(), &negative, None).is_err());

    // A scale of 0 or below is 1, as in C#.
    let frames = [0, 1];
    for scale in [0, -3] {
        let options = ExportOptions { frames: &frames, scale, ..ExportOptions::default() };
        let one = ExportOptions { frames: &frames, ..ExportOptions::default() };
        assert_eq!(export::render_frame(&sprite, 0, &options).unwrap(), export::render_frame(&sprite, 0, &one).unwrap());
        assert_eq!(export::plan_sheet(&sprite, &options).unwrap(), export::plan_sheet(&sprite, &one).unwrap());
    }

    // An export too large for a buffer is an error, not an abort: 6 x 4 at a scale past what fits.
    let huge = ExportOptions { frames: &frames, scale: 1 << 15, ..ExportOptions::default() };
    assert!(export::render_frame(&sprite, 0, &huge).is_err());
    assert!(export::write_apng(&sprite, Vec::new(), &huge, None).is_err());
    assert!(export::plan_sheet(&sprite, &huge).is_err());
    let overflow = ExportOptions { frames: &frames, scale: i32::MAX, ..ExportOptions::default() };
    assert!(export::render_frame(&sprite, 0, &overflow).is_err());
    // A size that fits is not refused: 6 x 4 at 400x is 2400 x 1600.
    let large = ExportOptions { frames: &frames, scale: 400, ..ExportOptions::default() };
    assert_eq!(export::render_frame(&sprite, 0, &large).unwrap().width(), 2400);
    let smooth = ExportOptions { smooth_scale: true, ..large };
    assert_eq!(export::render_frame(&sprite, 0, &smooth).unwrap().height(), 1600);
    // A missing frame leaves an existing file as it was.
    let folder = std::env::temp_dir().join(format!("sharex-pixel-editor-missing-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    for file in ["old.gif", "old.png"] {
        std::fs::write(folder.join(file), b"kept").unwrap();
    }
    assert!(export::export_gif(&sprite, &folder.join("old.gif"), &missing, None).is_err());
    assert!(export::export_apng(&sprite, &folder.join("old.png"), &missing, None).is_err());
    for file in ["old.gif", "old.png"] {
        assert_eq!(std::fs::read(folder.join(file)).unwrap(), b"kept");
    }
    std::fs::remove_dir_all(&folder).unwrap();
    // A sheet whose layout is too wide for a buffer.
    let wide = ExportOptions { frames: &frames, spacing: i32::MAX / 2, ..ExportOptions::default() };
    assert!(export::render_sheet(&sprite, &wide).is_err());
}
