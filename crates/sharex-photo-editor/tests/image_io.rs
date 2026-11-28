//! Opening and saving flat images against the C# core: `Part6` in `scripts/photo-editor-parity/Part6.cs` writes every
//! format from the same pixels as `tests/golden/io/cs_*`, decodes those and the Rust-written `io/rs_*`
//! (`image_io.bin`), and dumps `FromBitmap`, the open errors and the format list (`image_io.txt`).

mod common;

use std::fmt::Write;
use std::path::{Path, PathBuf};

use common::*;
use sharex_photo_editor::Color;
use sharex_photo_editor::image_io::{self, OpenError};

fn io_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden/io")
}

/// The largest channel difference a decoded image may have from C#'s decode of the same file. JPEG decoders round
/// their inverse transforms and chroma upsampling differently (libjpeg-turbo in Skia, zune-jpeg here; measured: up
/// to 5 levels); every other format decodes exactly.
fn decode_tolerance(file: &str) -> u8 {
    if file.ends_with(".jpg") { 5 } else { 0 }
}

/// A file decodes here to the pixels C# decodes it to, for the files C# wrote and the files Rust wrote.
#[test]
fn images_decode_as_in_csharp() {
    let goldens = read_pixels("image_io.bin");
    let mut failures = Vec::new();
    let mut checked = 0;
    for (name, g) in goldens.iter().filter(|(n, _)| n.starts_with("decode/")) {
        let file = &name["decode/".len()..];
        let Some(decoded) = image_io::decode_image(&io_dir().join(file)) else {
            failures.push(format!("{file}: does not decode here"));
            continue;
        };
        checked += 1;
        if (decoded.width() as i32, decoded.height() as i32) != (g.width, g.height) {
            failures.push(format!("{file}: {}x{}, C# {}x{}", decoded.width(), decoded.height(), g.width, g.height));
            continue;
        }
        let d = diff(decoded.data(), &g.rgba);
        println!("{file}: max {} in {} channels", d.max, d.channels);
        if d.max > decode_tolerance(file) {
            failures.push(format!("{file}: max {} in {} channels", d.max, d.channels));
        }
    }
    // Every file both sides wrote, the two oriented JPEGs, the lossy WebP and the icon.
    assert_eq!(checked, image_files().len() * 2 + 4, "files decoded");
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// Both writers store the same pixels: C# decodes the file Rust wrote to what it decodes its own file to. JPEG is
/// lossy and the two encoders differ (Skia subsamples chroma, this one does not), so for it each file is measured
/// against the pixels it was made from, and ours may not stray further than C#'s.
#[test]
fn both_writers_store_the_same_pixels() {
    let goldens = read_pixels("image_io.bin");
    let get = |file: String| goldens.iter().find(|(n, _)| *n == format!("decode/{file}")).map(|(_, g)| g).unwrap_or_else(|| panic!("no golden for {file}"));
    let mut failures = Vec::new();
    for (name, _) in image_files() {
        let (cs, rs) = (get(format!("cs_{name}")), get(format!("rs_{name}")));
        assert_eq!((cs.width, cs.height), (rs.width, rs.height), "{name}");
        if name.ends_with(".jpg") {
            let source = sharex_photo_editor::image_io::flatten_onto(&pixmap(0, 12, 9), Color::rgb(30, 60, 90));
            let error = |decoded: &[u8]| decoded.iter().zip(source.data()).map(|(a, b)| a.abs_diff(*b) as u64).sum::<u64>() as f64 / decoded.len() as f64;
            let (ours, theirs) = (error(&rs.rgba), error(&cs.rgba));
            println!("{name}: mean error {ours:.2} here, {theirs:.2} in C#");
            if ours > theirs {
                failures.push(format!("{name}: mean error {ours:.2} here, more than C#'s {theirs:.2}"));
            }
            continue;
        }
        let d = diff(&rs.rgba, &cs.rgba);
        println!("{name}: max {} in {} channels", d.max, d.channels);
        if d.max > 0 {
            failures.push(format!("{name}: max {} in {} channels", d.max, d.channels));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// The encoders as they are now still write what C# reads back as its own files' pixels: each image saved again and
/// opened here, against C#'s decode of the file it wrote (JPEG: no further from the source than C#'s).
#[test]
fn encoders_still_write_what_csharp_writes() {
    let goldens = read_pixels("image_io.bin");
    let dir = std::env::temp_dir().join(format!("photo-editor-encode-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut failures = Vec::new();
    for (name, opaque) in image_files() {
        let translucent = pixmap(0, 12, 9);
        let source = if opaque { image_io::flatten_onto(&translucent, Color::rgb(30, 60, 90)) } else { translucent };
        let path = dir.join(name);
        image_io::save_bitmap(&source, &path, 90, name == "lossless.webp").expect(name);
        let ours = image_io::decode_image(&path).expect(name);
        let cs = &goldens.iter().find(|(n, _)| *n == format!("decode/cs_{name}")).expect("golden").1;
        if name.ends_with(".jpg") {
            let error = |decoded: &[u8]| decoded.iter().zip(source.data()).map(|(a, b)| a.abs_diff(*b) as u64).sum::<u64>() as f64 / decoded.len() as f64;
            if error(ours.data()) > error(&cs.rgba) {
                failures.push(format!("{name}: further from the source than C#'s"));
            }
        } else if ours.data() != &cs.rgba[..] {
            failures.push(format!("{name}: max {}", diff(ours.data(), &cs.rgba).max));
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// Saving BMP or GIF into a folder that does not exist fails, as in C#, rather than making the folder.
#[test]
fn saving_into_a_missing_folder_fails() {
    let dir = std::env::temp_dir().join(format!("photo-editor-missing-{}", std::process::id())).join("nope");
    for name in ["a.bmp", "a.gif", "a.png"] {
        assert!(image_io::save_bitmap(&pixmap(0, 12, 9), &dir.join(name), 90, false).is_err(), "{name}");
    }
    assert!(!dir.exists());
}

/// `FlattenOnto` over an opaque and a translucent background.
#[test]
fn flatten_onto_matches_csharp() {
    let goldens = read_pixels("image_io.bin");
    for (background, hex) in [(Color::rgb(30, 60, 90), "1E3C5AFF"), (Color::rgba(200, 100, 50, 128), "C8643280")] {
        let flat = image_io::flatten_onto(&pixmap(0, 12, 9), background);
        let g = &goldens.iter().find(|(n, _)| *n == format!("flatten/{hex}")).expect("golden").1;
        assert_eq!(flat.data(), &g.rgba[..], "{hex}");
    }
}

/// `Part6`'s text dump.
fn produce() -> String {
    let mut s = String::new();
    for opaque in [false, true] {
        let translucent = pixmap(0, 12, 9);
        let source = if opaque { image_io::flatten_onto(&translucent, Color::rgb(30, 60, 90)) } else { translucent };
        let doc = image_io::from_bitmap(source, Some("Pic"));
        let l = &doc.root().children()[0];
        let active = doc.active_layer.and_then(|id| doc.find_layer(id)).map_or("-".into(), |l| format!("\"{}\"", l.name));
        writeln!(
            s,
            "from_bitmap opaque={} title={} layer=\"{}\" bg={} lockPos={} lockAlpha={} active={} res={} {}x{}",
            b(opaque),
            doc.title,
            l.name,
            b(l.is_background),
            b(l.lock_position),
            b(l.lock_transparency),
            active,
            doc.resolution,
            doc.width(),
            doc.height()
        )
        .unwrap();
    }
    let opened = image_io::open(&io_dir().join("cs_png.png")).expect("opening a PNG");
    writeln!(
        s,
        "open title={} path={} layer=\"{}\"",
        opened.title,
        opened.file_path.as_ref().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
        opened.root().children()[0].name
    )
    .unwrap();
    let scratch = std::env::temp_dir().join(format!("photo-editor-io-{}", std::process::id()));
    std::fs::create_dir_all(&scratch).unwrap();
    std::fs::write(scratch.join("garbage.png"), "not an image").unwrap();
    std::fs::write(scratch.join("garbage.sxpe"), "not a zip").unwrap();
    {
        use std::io::Write as _;
        let mut zip = zip::ZipWriter::new(std::fs::File::create(scratch.join("newer.sxpe")).unwrap());
        zip.start_file("document.json", zip::write::SimpleFileOptions::default()).unwrap();
        zip.write_all(b"{\"Version\": 2, \"Width\": 4, \"Height\": 4}").unwrap();
        zip.finish().unwrap();
    }
    for name in ["missing.png", "garbage.png", "garbage.sxpe", "newer.sxpe"] {
        let message = match image_io::open(&scratch.join(name)) {
            Ok(_) => "opened".to_string(),
            Err(e @ OpenError::NotFound(_)) => format!("not found: {e}"),
            Err(e) => e.to_string(),
        };
        writeln!(s, "error {name}: {message}").unwrap();
    }
    let _ = std::fs::remove_dir_all(&scratch);
    let corrupt = image_io::open(&io_dir().join("corrupt.sxpe")).err().map_or("opened".to_string(), |e| e.to_string());
    writeln!(s, "error corrupt.sxpe: {corrupt}").unwrap();
    for name in ["a.SXPE", "a.png", "a.JPG", "a.heic", "a.txt", "a", ".sxpe", "a.", "dir/.png", "a.png/", "a.sxpe/."] {
        writeln!(s, "kind {name} project={} supported={}", b(image_io::is_project(Path::new(name))), b(image_io::is_supported(Path::new(name)))).unwrap();
    }
    writeln!(s, "filter {}", image_io::build_open_filter()).unwrap();
    for f in image_io::formats() {
        writeln!(s, "format {} {} save={}", f.name, f.extensions.join(","), b(f.can_save)).unwrap();
    }
    s
}

#[test]
fn opening_and_the_format_list_match_csharp() {
    let expected = read_text("image_io.txt");
    let actual = produce();
    for (a, e) in actual.lines().zip(expected.lines()) {
        assert_eq!(a, e);
    }
    assert_eq!(actual.lines().count(), expected.lines().count(), "lines");
}

/// Saving a document flattens it for flat formats and keeps its layers for a project.
#[test]
fn saving_a_document_picks_the_format_by_extension() {
    let doc = image_io::from_bitmap(pixmap(0, 12, 9), Some("Pic"));
    let dir = std::env::temp_dir().join(format!("photo-editor-save-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    for name in ["a.png", "a.sxpe", "a.jpg", "a.unknown"] {
        let path = dir.join(name);
        image_io::save(&doc, &path, 90).expect(name);
        assert!(!dir.join(format!("{name}.tmp")).exists(), "{name}: the temporary file is left");
        // An unknown extension is written as PNG, which opens like any image (`Open` decodes by content).
        let opened = image_io::open(&path).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!((opened.width(), opened.height()), (12, 9), "{name}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// TIFF saves on every platform here (C# saves it through GDI+, on Windows only: DIFFERENCES D070), and opens to the
/// pixels C# opens its own TIFF of the same image to.
#[test]
fn tiff_saves_on_every_platform() {
    let source = pixmap(0, 12, 9);
    let path = std::env::temp_dir().join(format!("photo-editor-tiff-{}.tif", std::process::id()));
    image_io::save_bitmap(&source, &path, 90, false).expect("saving a TIFF");
    let back = image_io::decode_image(&path).expect("opening it");
    let _ = std::fs::remove_file(&path);
    let goldens = read_pixels("image_io.bin");
    let csharp = &goldens.iter().find(|(n, _)| n == "decode/cs_tiff.tif").expect("golden").1;
    assert_eq!(back.data(), &csharp.rgba[..]);
}
