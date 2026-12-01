//! Links Apple Clang's `clang_rt.osx` static runtime on macOS so `ort-sys` CoreML objects
//! referencing `___isPlatformVersionAtLeast` link cleanly.

use std::path::{Path, PathBuf};
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-env-changed=DEVELOPER_DIR");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("macos") {
        return;
    }

    if let Some(dir) = find_clang_rt_osx_dir() {
        println!("cargo:rustc-link-search=native={}", dir.display());
        println!("cargo:rustc-link-lib=static=clang_rt.osx");
    } else {
        println!("cargo:warning=could not locate libclang_rt.osx.a via xcrun/clang");
    }
}

fn find_clang_rt_osx_dir() -> Option<PathBuf> {
    let candidates: [(&str, &[&str]); 4] = [
        ("xcrun", &["clang", "--print-resource-dir"]),
        ("clang", &["--print-resource-dir"]),
        ("xcrun", &["clang", "--print-file-name=libclang_rt.osx.a"]),
        ("clang", &["--print-file-name=libclang_rt.osx.a"]),
    ];

    for (index, (program, args)) in candidates.iter().enumerate() {
        let Ok(output) = Command::new(program).args(*args).output() else {
            continue;
        };
        if !output.status.success() {
            continue;
        }
        let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
        if stdout.is_empty() {
            continue;
        }
        if index < 2 {
            let dir = Path::new(&stdout).join("lib").join("darwin");
            if dir.join("libclang_rt.osx.a").is_file() {
                return Some(dir);
            }
        } else {
            let path = Path::new(&stdout);
            if path.is_file() {
                if let Some(parent) = path.parent() {
                    return Some(parent.to_path_buf());
                }
            }
        }
    }

    None
}
