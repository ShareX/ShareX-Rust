//! Helpers shared by the unit tests.

use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

/// A new, empty folder under the system temp folder for one test, unique to this process and call
/// (`sharex-test-<label>-<pid>-<n>`).
pub(crate) fn temp_dir(label: &str) -> PathBuf {
    static SEQ: AtomicU64 = AtomicU64::new(0);
    let n = SEQ.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("sharex-test-{label}-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// A new [`temp_dir`] holding a small file for each of `names`, and the files' paths in that order.
pub(crate) fn temp_files(names: &[&str]) -> (PathBuf, Vec<PathBuf>) {
    let dir = temp_dir("files");
    let files = names
        .iter()
        .map(|n| {
            let f = dir.join(n);
            std::fs::write(&f, b"x").unwrap();
            f
        })
        .collect();
    (dir, files)
}

/// A file of the C# app's sources under `legacy/` (the path relative to it), read at run time so the build never needs
/// that folder. `None`, with a note, when it is not beside the workspace: the tests that compare with it then skip.
pub(crate) fn legacy_source(path: &str) -> Option<String> {
    let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../legacy").join(path);
    match std::fs::read_to_string(&file) {
        Ok(text) => Some(text),
        Err(_) => {
            eprintln!("SKIPPED: legacy/{path} is not beside the workspace");
            None
        }
    }
}
