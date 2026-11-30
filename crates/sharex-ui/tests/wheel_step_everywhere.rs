//! Every scroll viewer moves 50px a wheel notch, as Avalonia's `ScrollContentPresenter` does, where GPUI moves three of
//! its lines (#917): it has the shared bar (`sharex_ui::scroll_bar::vertical`, `both`, `horizontal`,
//! `ScrollBarExt::vertical_scroll_bar`), or, where the C# `ScrollViewer` shows no bar, the step without one
//! (`ScrollBar::wheel_only`, `ScrollBarExt::wheel_step`), or `ScrollBar::own_wheel` where the C# control handles the
//! wheel itself. A viewer is an element with `overflow_y_scroll`, `overflow_x_scroll` or `overflow_scroll`, or a
//! `uniform_list`; its scroll handle is the one it tracks (`track_scroll`), and one of those calls must take the same
//! handle in the same file.
//!
//! The Photo editor and its kit shared with the Pixel editor wait for #122, and the Image editor is its own area, so
//! those crates aren't scanned yet (#958, #959).

use std::path::{Path, PathBuf};

/// The crates scanned, under `crates/`.
const CRATES: &[&str] = &["sharex-ui", "sharex-app", "sharex-history-ui", "sharex-pixel-editor-ui"];

/// Viewers left without the step, each with why: the file (relative to `crates/`), the viewer's element id (or its
/// handle's name when it has no id), and the reason.
const ALLOWED: &[(&str, &str, &str)] = &[
    ("sharex-app/src/analyze_image_options.rs", "analyze-options-scroll", "#917: the app's windows come in the next pull request"),
    ("sharex-app/src/custom_uploader_settings.rs", "syntax-test-scroll", "#917: the app's windows come in the next pull request"),
    ("sharex-app/src/image_effects_window/options.rs", "effects-gradient-stops", "#917: the app's windows come in the next pull request"),
    ("sharex-app/src/mouse_highlighter_settings.rs", "scroll", "#917: the app's windows come in the next pull request"),
    ("sharex-app/src/scrolling_capture_window.rs", "scroll-options-panel", "#917: the app's windows come in the next pull request"),
    ("sharex-app/src/task_settings_actions.rs", "task-action-editor-body", "#917: the app's windows come in the next pull request"),
    ("sharex-app/src/task_settings_watch_folders.rs", "task-watch-folder-editor-body", "#917: the app's windows come in the next pull request"),
    ("sharex-pixel-editor-ui/src/command_palette.rs", "px-palette-list", "#917: the Pixel editor comes in a later pull request"),
    ("sharex-pixel-editor-ui/src/layers_panel.rs", "px-layers-list", "#917: the Pixel editor comes in a later pull request"),
    ("sharex-pixel-editor-ui/src/options_bar.rs", "px-options-left", "#917: the Pixel editor comes in a later pull request"),
    ("sharex-pixel-editor-ui/src/palette_panel.rs", "px-palette-swatches", "#917: the Pixel editor comes in a later pull request"),
    ("sharex-pixel-editor-ui/src/palette_panel.rs", "px-history-list", "#917: the Pixel editor comes in a later pull request"),
    ("sharex-pixel-editor-ui/src/start_screen.rs", "px-start-screen", "#917: the Pixel editor comes in a later pull request"),
    ("sharex-pixel-editor-ui/src/tiles_panel.rs", "px-tiles", "#917: the Pixel editor comes in a later pull request"),
    ("sharex-pixel-editor-ui/src/toolbar.rs", "px-toolbar", "#917: the Pixel editor comes in a later pull request"),
    ("sharex-pixel-editor-ui/src/window.rs", "px-tabs", "#917: the Pixel editor comes in a later pull request"),
];

const VIEWERS: &[&str] = &[".overflow_y_scroll()", ".overflow_x_scroll()", ".overflow_scroll()", "uniform_list("];

/// Calls that give a handle the wheel step: the bar, the step alone, or a bar that leaves the wheel to the viewer.
const STEPS: &[&str] = &["scroll_bar::vertical(", "scroll_bar::both(", "scroll_bar::horizontal(", ".vertical_scroll_bar(", ".vertical_scroll_bar_inside_border(", ".wheel_step(", "ScrollBarExt::vertical_scroll_bar("];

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

/// The last name in an argument: `&self.list_scroll` is `list_scroll`, `&keys.scroll` is `scroll`, and
/// `self.rows.clone()` is `rows`.
fn last_name(mut arg: &str) -> &str {
    arg = arg.trim();
    while let Some(call) = arg.strip_suffix("()") {
        arg = &call[..call.rfind('.').unwrap_or(0)];
    }
    arg.rsplit(|c: char| !(c.is_alphanumeric() || c == '_')).find(|s| !s.is_empty()).unwrap_or_default()
}

/// Argument `n` (from 0) of the call whose `(` ends at `start`.
fn nth_arg(code: &str, start: usize, n: usize) -> &str {
    let (mut depth, mut from, mut index) = (0i32, start, 0);
    for (i, c) in code[start..].char_indices() {
        match c {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' if depth == 0 => return if index == n { &code[from..start + i] } else { "" },
            ')' | ']' | '}' => depth -= 1,
            ',' if depth == 0 => {
                if index == n {
                    return &code[from..start + i];
                }
                index += 1;
                from = start + i + 1;
            }
            _ => {}
        }
    }
    ""
}

fn first_arg(code: &str, start: usize) -> &str {
    nth_arg(code, start, 0)
}

/// The handles' names the step calls in `code` take, with where each call is. The handle is the first argument, or the
/// second where the call is written as a function (`ScrollBarExt::vertical_scroll_bar(div, &handle, cx)`).
fn step_calls(code: &str) -> Vec<(usize, &str)> {
    let mut calls = Vec::new();
    for call in STEPS {
        for (at, _) in code.match_indices(call) {
            let n = usize::from(call.starts_with("ScrollBarExt::"));
            calls.push((at, last_name(nth_arg(code, at + call.len(), n))));
        }
    }
    calls.sort_unstable();
    calls
}

/// The names of the handles a file gives the wheel step.
fn stepped_handles(code: &str) -> Vec<&str> {
    step_calls(code).into_iter().map(|(_, name)| name).collect()
}

/// A viewer in a file: its line, its element id (if one is near) and the handle it tracks (if it tracks one).
#[derive(Debug, PartialEq)]
struct Viewer {
    line: usize,
    id: Option<String>,
    handle: Option<String>,
}

/// The viewers of a file. A viewer's handle is the first `track_scroll` after it and before the next viewer, or else
/// one just before it on the same element, or else the handle of a step call just before it on the same element (a
/// drop-down list made further up, whose bar is added before it scrolls); its id the nearest `.id("…")` before it,
/// within a few lines.
fn viewers(code: &str) -> Vec<Viewer> {
    let steps = step_calls(code);
    let mut at: Vec<usize> = VIEWERS.iter().flat_map(|v| code.match_indices(v).map(|(i, _)| i)).collect();
    at.sort_unstable();
    let (mut out, mut last_track) = (Vec::new(), 0);
    for (n, &start) in at.iter().enumerate() {
        let end = at.get(n + 1).copied().unwrap_or(code.len()).min(start + 6000);
        let after = code[start..end].find(".track_scroll(").map(|i| start + i);
        // Not one an earlier viewer took.
        let before_from = start.saturating_sub(800).max(last_track).min(start);
        let before = code[before_from..start].rfind(".track_scroll(").map(|i| before_from + i);
        if let Some(t) = after.or(before) {
            last_track = t + 1;
        }
        let handle = after.or(before).map(|t| last_name(first_arg(code, t + ".track_scroll(".len())).to_string());
        let handle = handle.or_else(|| steps.iter().rev().find(|(at, _)| (before_from..start).contains(at)).map(|(_, name)| name.to_string()));
        let id_from = start.saturating_sub(400);
        let id = code[id_from..start].rfind(".id(\"").map(|i| {
            let s = &code[id_from + i + 5..];
            s[..s.find('"').unwrap_or(0)].to_string()
        });
        out.push(Viewer { line: code[..start].lines().count(), id, handle });
    }
    out
}

/// The code before a file's test module (`#[cfg(test)]` on a `mod`; one on a single item doesn't end the code).
fn without_tests(source: &str) -> &str {
    for (at, attr) in source.match_indices("#[cfg(test)]") {
        if source[at + attr.len()..].trim_start().starts_with("mod ") {
            return &source[..at];
        }
    }
    source
}

#[test]
fn finds_a_viewers_handle_and_id() {
    let code = r#"
        div().id("list").overflow_y_scroll().track_scroll(&self.list_scroll).child(x).vertical_scroll_bar(&self.list_scroll, cx)
        let a = div().id("menu").track_scroll(&self.scroll).overflow_y_scroll().child(y);
        uniform_list("rows", 3, f).track_scroll(self.rows.clone())
        div().overflow_y_scroll()
        rows.vertical_scroll_bar_inside_border(&keys.scroll, 1.0, cx).max_h(px(200.0)).overflow_y_scroll()
        ScrollBarExt::vertical_scroll_bar(div().child(list), &self.pages, cx)
    "#;
    let v = viewers(code);
    assert_eq!(v.iter().map(|v| v.handle.as_deref()).collect::<Vec<_>>(), [Some("list_scroll"), Some("scroll"), Some("rows"), None, Some("scroll")]);
    assert_eq!(v[0].id.as_deref(), Some("list"));
    assert_eq!(stepped_handles(code), ["list_scroll", "scroll", "pages"]);
    assert_eq!(last_name("&keys.scroll"), "scroll");
    assert_eq!(last_name("self.rows.clone()"), "rows");
    assert_eq!(without_tests("a
#[cfg(test)]
fn f() {}
b
#[cfg(test)]
mod tests {}"), "a
#[cfg(test)]
fn f() {}
b
");
}

#[test]
fn every_scroll_viewer_moves_50px_a_notch() {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let (mut checked, mut missing, mut allowed_used) = (0, Vec::new(), Vec::new());
    for name in CRATES {
        let mut files = Vec::new();
        rust_files(&crates.join(name).join("src"), &mut files);
        for file in files {
            let rel = file.strip_prefix(crates).unwrap().to_string_lossy().replace('\\', "/");
            let source = std::fs::read_to_string(&file).unwrap();
            let code = without_tests(&source);
            let stepped = stepped_handles(code);
            for v in viewers(code) {
                let key = v.id.clone().or(v.handle.clone()).unwrap_or_default();
                if let Some(entry) = ALLOWED.iter().find(|(f, k, _)| *f == rel && *k == key) {
                    allowed_used.push(*entry);
                    continue;
                }
                checked += 1;
                if !v.handle.as_deref().is_some_and(|h| stepped.contains(&h)) {
                    missing.push(format!("{rel}:{} (id {:?}, handle {:?})", v.line, v.id, v.handle));
                }
            }
        }
    }
    assert!(checked > 50, "found only {checked} viewers; the scan is broken");
    assert!(missing.is_empty(), "scroll viewers without the wheel step (give them the shared bar, `wheel_step` or `own_wheel`, or allow them with a reason):\n{}", missing.join("\n"));
    let stale: Vec<_> = ALLOWED.iter().filter(|a| !allowed_used.contains(a)).collect();
    assert!(stale.is_empty(), "allowed viewers no longer found: {stale:?}");
}
