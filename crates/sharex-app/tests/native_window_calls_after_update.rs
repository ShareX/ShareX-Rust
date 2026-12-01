//! A native call that shows, hides, moves or activates a window makes Windows send that window messages GPUI handles at
//! once, and those update the app. Made inside an app update (a job, an event handler, an `open_window` builder) they
//! fail with "RefCell already borrowed": GPUI drops the frame, the key state, the new size or the move, and a move
//! onto another monitor aborts ShareX (#416, #1039). So the app and its UI crate make those calls only in the helpers
//! below, which wait for the update to finish (or provably send nothing GPUI acts on), and everything else goes
//! through them (`platform::set_window_visible`, `platform::show_window`, `sys::show_later`, `sys::place_popup`,
//! `native::set_window_rect`). The one hide made at once, `native::hide_now`, hands the activation it causes to GPUI
//! after the update (#1067).

use std::path::{Path, PathBuf};

/// Where the calls may be made: the file (relative to `crates/`), the function, and why that is safe.
const ALLOWED: &[(&str, &str, &str)] = &[
    ("sharex-app/src/sys/windows.rs", "show_later", "runs in a task after the update"),
    ("sharex-app/src/sys/windows.rs", "place_popup", "runs in a task after the update"),
    ("sharex-app/src/sys/windows.rs", "show_popup_at", "called from tasks, outside updates"),
    ("sharex-app/src/sys/windows.rs", "set_foreground", "called from tasks, outside updates"),
    ("sharex-ui/src/sys/native.rs", "set_topmost", "z-order only (no move, size or activation)"),
    ("sharex-ui/src/sys/native.rs", "set_owner", "z-order only (no move, size or activation)"),
    ("sharex-ui/src/sys/native.rs", "set_window_rect", "runs in a task after the update"),
    ("sharex-ui/src/sys/native.rs", "hide_now", "SetWindowPos hide (no size, move or WM_SHOWWINDOW); activation after the update"),
    ("sharex-ui/src/sys/native.rs", "hide_from_taskbar", "only if the taskbar can't remove the button (ITaskbarList)"),
];

const CALLS: &[&str] = &["ShowWindow(", "ShowWindowAsync(", "SetWindowPos(", "SetForegroundWindow(", "SetActiveWindow(", "BringWindowToTop("];

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap().flatten() {
        let path = entry.path();
        if path.is_dir() {
            rust_files(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

/// The name of the function the text at `at` is in: the last `fn ` before it.
fn enclosing_fn(code: &str, at: usize) -> &str {
    let Some(start) = code[..at].rfind("fn ").map(|i| i + 3) else { return "" };
    let rest = &code[start..];
    let end = rest.find(|c: char| !(c.is_alphanumeric() || c == '_')).unwrap_or(rest.len());
    &rest[..end]
}

#[test]
fn native_show_move_and_activate_calls_wait_for_the_app_update() {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let mut files = Vec::new();
    for krate in ["sharex-app", "sharex-ui"] {
        rust_files(&crates.join(krate).join("src"), &mut files);
    }
    assert!(files.len() > 50, "found only {} source files under {}", files.len(), crates.display());
    let mut found = Vec::new();
    let mut used = vec![false; ALLOWED.len()];
    for file in files {
        let rel = file.strip_prefix(crates).unwrap().to_string_lossy().replace('\\', "/");
        let source = std::fs::read_to_string(&file).unwrap();
        let code = source.split("#[cfg(test)]").next().unwrap();
        for call in CALLS {
            for (at, _) in code.match_indices(call) {
                // Part of a longer name (`IsWindowVisible(` never matches; `MyShowWindow(` would).
                if code[..at].chars().next_back().is_some_and(|c| c.is_alphanumeric() || c == '_') {
                    continue;
                }
                let line_start = code[..at].rfind('\n').map_or(0, |i| i + 1);
                if code[line_start..at].trim_start().starts_with("//") {
                    continue;
                }
                let function = enclosing_fn(code, at);
                match ALLOWED.iter().position(|(f, name, _)| *f == rel && *name == function) {
                    Some(i) => used[i] = true,
                    None => found.push(format!("{rel}: `{call}` in `fn {function}`")),
                }
            }
        }
    }
    assert!(
        found.is_empty(),
        "native window calls outside the helpers that wait for the app update; use platform::set_window_visible, \
         platform::show_window, sys::show_later or sys::place_popup:\n{}",
        found.join("\n")
    );
    let stale: Vec<_> = ALLOWED.iter().zip(&used).filter(|(_, u)| !**u).map(|((f, n, _), _)| format!("{f} {n}")).collect();
    assert!(stale.is_empty(), "allowed places that no longer make such a call: {stale:?}");
}

/// `native::hide_now` hides inside app updates (the Quick task menu, the Inspect window's pickers, a notification): its
/// `SetWindowPos` must stay inside `activation_after_update_during`, or hiding the active window makes GPUI drop the
/// activated window's key state again (#1067).
#[test]
fn the_hide_made_at_once_hands_its_activation_to_gpui_after_the_update() {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let source = std::fs::read_to_string(crates.join("sharex-ui/src/sys/native.rs")).unwrap();
    let start = source.find("pub fn hide_now(").expect("native::hide_now");
    let body = &source[start..];
    let body = &body[..body[1..].find("\npub fn ").map_or(body.len(), |i| i + 1)];
    let deferral = body.find("activation_after_update_during(").expect("hide_now defers the activation");
    let hide = body.find("SetWindowPos(").expect("hide_now hides with SetWindowPos");
    assert!(deferral < hide, "the SetWindowPos in hide_now must run inside activation_after_update_during");
    assert_eq!(body.matches("SetWindowPos(").count(), 1, "one hide in hide_now");
}
