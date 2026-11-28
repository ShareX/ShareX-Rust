//! Writes `tests/golden/project_rs.sxpe`: the document `Part5.Build` makes, saved by the Rust project writer, for the C#
//! core to open (`scripts/photo-editor-parity/regenerate.sh` runs this before the harness).
//!
//! `cargo run -p sharex-photo-editor --example write_project_golden -- <path>`

#[path = "../tests/common/mod.rs"]
mod common;

fn main() {
    let path = std::env::args().nth(1).expect("the path to write the project to");
    let doc = common::project_doc::build();
    sharex_photo_editor::project::save(&doc, std::path::Path::new(&path)).expect("saving the project");
    println!("wrote {path}");
}
