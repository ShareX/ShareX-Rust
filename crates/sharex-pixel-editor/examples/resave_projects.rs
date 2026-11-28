//! Opens every `.sxpixel` project in a folder and saves it again with this crate into another folder, so the C#
//! harness can check that the C# app opens projects saved here (`scripts/pixel-editor-parity/check.sh`).
//!
//!   cargo run -p sharex-pixel-editor --example resave_projects -- <from folder> <to folder>

use std::path::PathBuf;

use sharex_pixel_editor::project;

fn main() -> anyhow::Result<()> {
    let mut args = std::env::args_os().skip(1);
    let (from, to) = match (args.next(), args.next()) {
        (Some(from), Some(to)) => (PathBuf::from(from), PathBuf::from(to)),
        _ => anyhow::bail!("usage: resave_projects <from folder> <to folder>"),
    };
    std::fs::create_dir_all(&to)?;
    let mut files: Vec<PathBuf> = std::fs::read_dir(&from)?.filter_map(|e| e.ok().map(|e| e.path())).filter(|p| project::is_project(p)).collect();
    files.sort();
    for file in files {
        let sprite = project::load_project(&file)?;
        let target = to.join(file.file_name().expect("file name"));
        project::save_project(&sprite, &target)?;
        println!("{}", target.display());
    }
    Ok(())
}
