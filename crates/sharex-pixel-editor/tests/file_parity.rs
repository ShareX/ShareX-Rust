//! PE-04 part 5a against the C# core: palette files and `.sxpixel` projects, compared with what
//! `scripts/pixel-editor-parity/FileScenarios.cs` wrote and read (`tests/golden/{palette_files,projects}.json` and the
//! files in `tests/golden/palettes` and `tests/golden/projects`).
//!
//! Projects go both ways: here, every project the C# app saved opens to the same document it opens to in C#, and the
//! project this crate saves for it writes the same `sprite.json`, entries and cel pixels as C# does when it saves the
//! same opened project. The other way (C# opening projects saved here) runs in `scripts/pixel-editor-parity/check.sh`.

mod common;

use std::io::Read;
use std::path::{Path, PathBuf};

use common::{GoldenFile, buffer, colors, ops_dump};
use serde_json::{Map, Value};
use sharex_pixel_editor::{PixelBuffer, codec, palette_file, project};

fn golden_dir(sub: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests").join("golden").join(sub)
}

/// The entries of a ZIP archive in order, with their bytes.
fn zip_entries(bytes: &[u8]) -> Vec<(String, Vec<u8>)> {
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes.to_vec())).expect("zip");
    (0..zip.len())
        .map(|i| {
            let mut entry = zip.by_index(i).expect("entry");
            let mut data = Vec::new();
            entry.read_to_end(&mut data).expect("read");
            (entry.name().expect("entry name").to_string(), data)
        })
        .collect()
}

/// A PNG's pixels as stored (straight, with no premultiplication round trip).
fn raw_png(bytes: &[u8]) -> PixelBuffer {
    let image = image::load_from_memory(bytes).expect("png").to_rgba8();
    codec::from_rgba(image.width(), image.height(), image.as_raw())
}

#[test]
fn projects_match_csharp() {
    let mut g = GoldenFile::load("projects");
    let folder = golden_dir("projects");
    let loaded = g.take_object("loaded");
    let written = g.take_object("written");
    for (name, expected) in &loaded {
        let path = folder.join(format!("{name}.sxpixel"));
        let sprite = project::load_project(&path).unwrap_or_else(|e| panic!("{name}: {e:#}"));
        assert_eq!(&ops_dump(&sprite), expected, "{name}: the C#-saved project opens differently");

        // Saving here what was opened writes what C# writes for it.
        let bytes = project::project_bytes(&sprite).expect("save");
        let ours = zip_entries(&bytes);
        let theirs = zip_entries(&std::fs::read(folder.join(format!("{name}.resaved.bin"))).expect("resaved"));
        let names: Vec<&str> = ours.iter().map(|(n, _)| n.as_str()).collect();
        let expected_names: Vec<&str> = written[name]["entries"].as_array().unwrap().iter().map(|v| v.as_str().unwrap()).collect();
        assert_eq!(names, expected_names, "{name}: entries");
        let json: Value = serde_json::from_slice(&ours[0].1).expect("sprite.json");
        assert_eq!(json, written[name]["sprite_json"], "{name}: sprite.json");
        for ((entry, data), (_, their_data)) in ours.iter().zip(&theirs).skip(1) {
            assert_eq!(raw_png(data), raw_png(their_data), "{name}: {entry}");
        }

        // And it opens again to the same document.
        let mut again = project::load_project_bytes(bytes).expect("load");
        again.title = sprite.title.clone();
        again.file_path = sprite.file_path.clone();
        assert_eq!(&ops_dump(&again), expected, "{name}: the project saved here opens differently");
    }

    // Hand-made projects: other spellings of names and enums, values out of range, damaged entries.
    for (name, expected) in g.take_object("crafted") {
        let actual = match project::load_project(&folder.join(format!("{name}.sxpixel"))) {
            Ok(sprite) => ops_dump(&sprite),
            Err(_) => Value::String("error".to_owned()),
        };
        assert_eq!(actual, expected, "{name}: the hand-made project opens differently");
    }
    g.finish();
}

#[test]
fn palette_files_match_csharp() {
    let mut g = GoldenFile::load("palette_files");
    let folder = golden_dir("palettes");
    let mut palette: Vec<u32> = sharex_pixel_editor::palettes::presets()[1].colors.clone();
    palette.extend([0x8012_3456, 0x0000_0000, 0x01FF_FFFF]);

    let mut saved = Map::new();
    for extension in [".gpl", ".pal", ".hex", ".txt"] {
        let bytes = palette_file::save_bytes(extension, &palette, "Saved & named").expect("save");
        saved.insert(extension.to_owned(), Value::String(String::from_utf8(bytes).expect("utf-8")));
    }
    let png = palette_file::save_bytes(".png", &palette, "ignored").expect("png");
    saved.insert(".png".to_owned(), buffer(&codec::decode(&png).expect("decode")));
    g.check("saved", Value::Object(saved));

    let expected = g.take_object("loaded");
    let mut loaded = Map::new();
    for file in expected.keys() {
        let value = match palette_file::load(&folder.join(file)) {
            Ok(c) => colors(&c),
            Err(_) => Value::String("error".to_owned()),
        };
        loaded.insert(file.clone(), value);
    }
    assert_eq!(Value::Object(loaded), Value::Object(expected), "palette files load differently");
    g.finish();
}
