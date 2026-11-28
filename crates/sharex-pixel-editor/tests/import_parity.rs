//! PE-04 part 5c against the C# core: opening images and cutting sheets into frames, compared with what
//! `scripts/pixel-editor-parity/ImportScenarios.cs` opened (`tests/golden/import.json`, from the input files it wrote into
//! `tests/golden/import`).
//!
//! Lossless files open to the same document as in C#. JPEG and lossy WebP decode through different decoders (Skia's
//! and the `image` crate's), so their pixels are compared within a tolerance.

mod common;

use std::path::{Path, PathBuf};

use common::{GoldenFile, Rng, ops_dump};
use serde_json::{Map, Value};
use sharex_pixel_editor::{PixelBuffer, argb, compositor, import};

fn golden_dir(sub: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests").join("golden").join(sub)
}

/// A `Golden.Buffer` string back to a buffer.
fn parse_buffer(text: &str) -> PixelBuffer {
    let (size, hex) = text.split_once(':').expect("size");
    let (w, h) = size.split_once('x').expect("w x h");
    let pixels = hex.as_bytes().chunks(8).map(|c| u32::from_str_radix(std::str::from_utf8(c).unwrap(), 16).unwrap()).collect();
    PixelBuffer::from_pixels(w.parse().unwrap(), h.parse().unwrap(), pixels)
}

/// The largest difference of any channel, alpha included.
fn largest_difference(a: &PixelBuffer, b: &PixelBuffer) -> i32 {
    a.pixels()
        .iter()
        .zip(b.pixels())
        .map(|(&p, &q)| {
            [argb::a(p) - argb::a(q), argb::r(p) - argb::r(q), argb::g(p) - argb::g(q), argb::b(p) - argb::b(q)]
                .into_iter()
                .map(i32::abs)
                .max()
                .unwrap()
        })
        .max()
        .unwrap_or(0)
}

/// How far a lossy file's decoded pixels may be from Skia's: JPEG through zune-jpeg against libjpeg-turbo, measured at
/// 4 levels at most (lossy WebP matches exactly). A wrong orientation would be far further off.
const LOSSY_TOLERANCE: i32 = 4;

/// Files that open differently on purpose (`DIFFERENCES.md` D072), with what opens here: `error`, or the size and the
/// number of frames.
const DIFFERENT: [(&str, &str); 5] = [
    // Cut short without alpha, or a GIF cut short: Skia keeps what it read; here it does not open.
    ("cut-short-rgb.png", "error"),
    ("cut-short-still.gif", "error"),
    // A GIF screen smaller than its frames: Skia grows the canvas to the first frame; here it is the screen.
    ("zero-screen.gif", "error"),
    ("first-frame-big.gif", "6x4:2"),
    // An animated GIF cut short: Skia keeps the frame it was reading.
    ("cut-short-animated.gif", "10x8:4"),
];

#[test]
fn images_open_as_in_csharp() {
    let mut g = GoldenFile::load("import");
    let folder = golden_dir("import");
    let mut worst = Vec::new();
    let mut failures: Vec<String> = Vec::new();
    for (name, expected) in g.take_object("opened") {
        let actual = import::load(&folder.join(&name), "Layer 1");
        if let Some((_, here)) = DIFFERENT.iter().find(|(n, _)| *n == name) {
            assert!(expected != "error", "{name}: C# opens it");
            let opened = match &actual {
                Ok(sprite) => format!("{}x{}:{}", sprite.width(), sprite.height(), sprite.frame_count()),
                Err(_) => "error".to_owned(),
            };
            assert_eq!(opened, *here, "{name}: opens here differently from what D072 says");
            continue;
        }
        match (&expected, actual) {
            (Value::String(s), Err(_)) if s == "error" => {}
            (Value::String(_), Ok(_)) => panic!("{name}: opens here, C# fails to open it"),
            (_, Err(e)) => panic!("{name}: C# opens it, here {e:#}"),
            (Value::Object(summary), Ok(sprite)) if !summary.contains_key("pixels") && !summary.contains_key("images") => {
                assert_eq!(summary["size"], serde_json::json!([sprite.width(), sprite.height()]), "{name}: size");
                assert_eq!(summary["frames"], sprite.frame_count(), "{name}: frames");
            }
            (Value::Object(lossy), Ok(sprite)) if lossy.contains_key("pixels") => {
                assert_eq!(lossy["size"], serde_json::json!([sprite.width(), sprite.height()]), "{name}: size");
                assert_eq!(lossy["frames"], sprite.frame_count(), "{name}: frames");
                let theirs = parse_buffer(lossy["pixels"].as_str().unwrap());
                let difference = largest_difference(&compositor::flatten(&sprite, 0, false, None), &theirs);
                worst.push(format!("{name} {difference}"));
                assert!(difference <= LOSSY_TOLERANCE, "{name}: a channel differs from Skia's by {difference}");
            }
            (_, Ok(sprite)) => {
                let actual = ops_dump(&sprite);
                if actual != expected {
                    let (a, b) = (&actual["images"], &expected["images"]);
                    eprintln!("DIFF {name}: frames {} vs {}", actual["frames"], expected["frames"]);
                    for (i, (x, y)) in a.as_array().unwrap().iter().zip(b.as_array().unwrap()).enumerate() {
                        if x != y {
                            let (x, y) = (parse_buffer(x.as_str().unwrap()), parse_buffer(y.as_str().unwrap()));
                            let diffs: Vec<String> = x.pixels().iter().zip(y.pixels()).enumerate().filter(|(_, (p, q))| p != q).take(6).map(|(k, (p, q))| format!("#{k} {p:08X}/{q:08X}")).collect();
                            eprintln!("   image {i}: {}x{} vs {}x{}, max {} : {}", x.width(), x.height(), y.width(), y.height(), largest_difference(&x, &y), diffs.join(" "));
                        }
                    }
                    failures.push(name.clone());
                }
            }
        }
    }
    eprintln!("lossy differences: {}", worst.join(", "));
    assert!(failures.is_empty(), "open differently: {failures:?}");

    // Sheets cut into frames: `ImportScenarios.SheetCuts`.
    let mut rng = Rng::new(43);
    let mut sheet = rng.buffer(13, 9, false);
    for y in 0..4 {
        for x in 0..4 {
            sheet.pixels_mut()[(y * 13 + 4 + x) as usize] = 0;
        }
    }
    let cuts: [(&str, i32, i32, i32, i32, bool, i32); 7] = [
        ("4x4", 4, 4, 0, 0, false, 100),
        ("4x4-skip", 4, 4, 0, 0, true, 100),
        ("3x2-padded", 3, 2, 1, 1, false, 70),
        ("whole", 13, 9, 0, 0, false, 100),
        ("too-big", 40, 40, 0, 0, false, 100),
        ("zero", 0, -5, 0, 0, true, 100),
        ("none-fit", 5, 5, 6, 0, false, 100),
    ];
    let mut sheets = Map::new();
    for (name, w, h, padding, spacing, skip, duration) in cuts {
        sheets.insert(name.to_owned(), ops_dump(&import::from_sheet(&sheet, w, h, padding, spacing, skip, "Sheet", "Cells", duration)));
    }
    let empty = PixelBuffer::new(8, 8);
    sheets.insert("all-skipped".to_owned(), ops_dump(&import::from_sheet(&empty, 4, 4, 0, 0, true, "Sheet", "Cells", 100)));
    g.check("sheets", Value::Object(sheets));
    g.finish();
}

#[test]
fn a_spacing_that_cancels_the_cell_ends() {
    // C# loops forever here; the step is at least one pixel.
    let sheet = PixelBuffer::new(6, 3);
    let sprite = import::from_sheet(&sheet, 2, 3, 0, -5, false, "Sheet", "Cells", 100);
    assert_eq!(sprite.frame_count(), 5);
}

#[test]
fn a_jpeg_cut_short_does_not_open() {
    // The JPEG decoder hands back garbage for rows it never read, so a JPEG without its end marker does not open (D072).
    let bytes = std::fs::read(golden_dir("import").join("plain.jpg")).unwrap();
    assert!(import::load_image_bytes(&bytes, ".jpg", "plain", "Layer 1").is_ok());
    for cut in [bytes.len() - 2, bytes.len() * 2 / 3] {
        assert!(import::load_image_bytes(&bytes[..cut], ".jpg", "plain", "Layer 1").is_err(), "cut at {cut}");
    }
    // Stray bytes between two segments are skipped, as libjpeg skips them.
    assert_eq!(&bytes[20..22], &[0xFF, 0xDB], "the second segment starts at 20 (after APP0)");
    for stray in [&[0, 0][..], &[0x12, 0xFF, 0x00, 0x34][..]] {
        let junk = [&bytes[..20], stray, &bytes[20..]].concat();
        assert!(import::load_image_bytes(&junk, ".jpg", "plain", "Layer 1").is_ok(), "stray bytes {stray:02X?}");
    }
    // Data after the end marker (a motion photo's video) does not count, whatever bytes it holds.
    for trailer in [&[0xFF, 0xDA, 0, 4, 1, 2][..], &[0x12, 0xFF, 0xD9, 0xFF, 0xDA, 0xFF][..]] {
        let longer = [&bytes[..], trailer].concat();
        assert!(import::load_image_bytes(&longer, ".jpg", "plain", "Layer 1").is_ok(), "trailer {trailer:02X?}");
    }
}
