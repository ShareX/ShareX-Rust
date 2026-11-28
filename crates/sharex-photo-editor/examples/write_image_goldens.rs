//! Writes `tests/golden/io/rs_*`: the images `Part6` writes as `cs_*`, saved by the Rust encoders, for the C# core to
//! decode (`scripts/photo-editor-parity/regenerate.sh` runs this before the harness).
//!
//! `cargo run -p sharex-photo-editor --example write_image_goldens -- <folder>`

#[path = "../tests/common/mod.rs"]
mod common;

use sharex_photo_editor::Color;
use sharex_photo_editor::image_io;

fn main() {
    let folder = std::path::PathBuf::from(std::env::args().nth(1).expect("the folder to write the images to"));
    std::fs::create_dir_all(&folder).expect("creating the folder");
    for (name, opaque) in common::image_files() {
        let translucent = common::pixmap(0, 12, 9);
        let source = if opaque { image_io::flatten_onto(&translucent, Color::rgb(30, 60, 90)) } else { translucent };
        let path = folder.join(format!("rs_{name}"));
        image_io::save_bitmap(&source, &path, 90, name == "lossless.webp").expect("saving");
    }
    println!("wrote {}", folder.display());
}
