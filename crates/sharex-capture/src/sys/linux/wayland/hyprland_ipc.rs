//! Hyprland's IPC socket (`$XDG_RUNTIME_DIR/hypr/$HYPRLAND_INSTANCE_SIGNATURE/.socket.sock`): the pointer position
//! (`j/cursorpos`), which Wayland gives no client outside its own surfaces. Hyprland only, so it gets its own module
//! (R003 §3.2). Read without starting a process, with a short timeout so a busy compositor cannot hold up a capture.

use std::io::{Read, Write};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::time::Duration;

const TIMEOUT: Duration = Duration::from_millis(100);

/// The pointer in the compositor's logical layout coordinates, `None` outside Hyprland or when the socket does not
/// answer.
pub(crate) fn cursor_position() -> Option<(f64, f64)> {
    let path = socket_path(std::env::var_os("XDG_RUNTIME_DIR")?.into(), &std::env::var("HYPRLAND_INSTANCE_SIGNATURE").ok()?)?;
    let mut stream = UnixStream::connect(path).ok()?;
    stream.set_read_timeout(Some(TIMEOUT)).ok()?;
    stream.set_write_timeout(Some(TIMEOUT)).ok()?;
    stream.write_all(b"j/cursorpos").ok()?;
    let mut reply = String::new();
    stream.take(4096).read_to_string(&mut reply).ok()?;
    parse_cursorpos(&reply)
}

fn socket_path(runtime_dir: PathBuf, signature: &str) -> Option<PathBuf> {
    // The signature names a folder; anything that could leave it is not a signature.
    (!signature.is_empty() && !signature.contains('/') && signature != "..").then(|| runtime_dir.join("hypr").join(signature).join(".socket.sock"))
}

/// `{"x": 2341, "y": 1118}` (numbers may have a fraction).
fn parse_cursorpos(reply: &str) -> Option<(f64, f64)> {
    Some((json_number(reply, "x")?, json_number(reply, "y")?))
}

fn json_number(text: &str, key: &str) -> Option<f64> {
    let quoted = format!("\"{key}\"");
    let after = &text[text.find(&quoted)? + quoted.len()..];
    let after = after.trim_start().strip_prefix(':')?.trim_start();
    let end = after.find(|c: char| !(c.is_ascii_digit() || matches!(c, '-' | '+' | '.' | 'e' | 'E'))).unwrap_or(after.len());
    after[..end].parse::<f64>().ok().filter(|v| v.is_finite())
}

/// Maps a logical layout point to desktop pixels through the monitor whose output contains it: `outputs[i]` is
/// monitor `i`'s output in logical coordinates and `bounds[i]` its desktop pixels `(x, y, width, height)`, both
/// upright. `None` when no output contains the point, or when an output's pixels are not an even scale of its logical
/// size (the two lists then disagree, and a guess would put the crosshair in the wrong place).
pub(crate) fn logical_to_desktop(point: (f64, f64), outputs: &[(f64, f64, f64, f64)], bounds: &[(i32, i32, u32, u32)]) -> Option<(i32, i32)> {
    if outputs.len() != bounds.len() {
        return None;
    }
    for (o, b) in outputs.iter().zip(bounds) {
        if o.2 <= 0.0 || o.3 <= 0.0 || b.2 == 0 || b.3 == 0 {
            return None;
        }
        let (sx, sy) = (b.2 as f64 / o.2, b.3 as f64 / o.3);
        // A pixel or two of rounding over the whole width or height.
        if (sx - sy).abs() > 3.0 / o.2.min(o.3) {
            return None;
        }
    }
    let (px, py) = point;
    let index = outputs.iter().position(|o| px >= o.0 && py >= o.1 && px < o.0 + o.2 && py < o.1 + o.3)?;
    let (o, b) = (outputs[index], bounds[index]);
    let x = b.0 as f64 + (px - o.0) * b.2 as f64 / o.2;
    let y = b.1 as f64 + (py - o.1) * b.3 as f64 / o.3;
    let x = (x.floor() as i32).clamp(b.0, b.0 + b.2 as i32 - 1);
    let y = (y.floor() as i32).clamp(b.1, b.1 + b.3 as i32 - 1);
    Some((x, y))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_cursorpos_replies() {
        assert_eq!(parse_cursorpos("{\n    \"x\": 2341,\n    \"y\": 1118\n}\n"), Some((2341.0, 1118.0)));
        assert_eq!(parse_cursorpos("{\"x\":-10.5,\"y\":3}"), Some((-10.5, 3.0)));
        assert_eq!(parse_cursorpos("unknown request"), None);
        assert_eq!(parse_cursorpos("{\"x\": nan, \"y\": 1}"), None);
    }

    #[test]
    fn socket_path_stays_in_the_runtime_folder() {
        assert_eq!(socket_path("/run/user/1000".into(), "abc_123"), Some(PathBuf::from("/run/user/1000/hypr/abc_123/.socket.sock")));
        assert_eq!(socket_path("/run/user/1000".into(), "../x"), None);
        assert_eq!(socket_path("/run/user/1000".into(), ".."), None);
        assert_eq!(socket_path("/run/user/1000".into(), ""), None);
    }

    #[test]
    fn maps_logical_points_at_every_scale() {
        // One 3840x2160 output at 1.25: 3072x1728 logical.
        let outputs = [(0.0, 0.0, 3072.0, 1728.0)];
        let bounds = [(0, 0, 3840, 2160)];
        assert_eq!(logical_to_desktop((2341.0, 1118.0), &outputs, &bounds), Some((2926, 1397)));
        assert_eq!(logical_to_desktop((3071.9, 1727.9), &outputs, &bounds), Some((3839, 2159)));
        assert_eq!(logical_to_desktop((3072.0, 0.0), &outputs, &bounds), None);
        // Scale 1 and 2 side by side: each output keeps its own scale in desktop pixels.
        let outputs = [(0.0, 0.0, 1920.0, 1080.0), (1920.0, 0.0, 1920.0, 1080.0)];
        let bounds = [(0, 0, 1920, 1080), (1920, 0, 3840, 2160)];
        assert_eq!(logical_to_desktop((100.0, 50.0), &outputs, &bounds), Some((100, 50)));
        assert_eq!(logical_to_desktop((1920.0 + 100.0, 50.0), &outputs, &bounds), Some((1920 + 200, 100)));
        // 2560x1600 at 1.5: 1707x1067 logical (rounded by the compositor), 2560x1600 pixels.
        let outputs = [(0.0, 0.0, 1707.0, 1067.0)];
        let bounds = [(0, 0, 2560, 1600)];
        assert_eq!(logical_to_desktop((853.5, 533.5), &outputs, &bounds), Some((1280, 800)));
        // A portrait output turned 90 degrees: both lists are upright.
        let outputs = [(0.0, 0.0, 1080.0, 1920.0)];
        let bounds = [(0, 0, 1080, 1920)];
        assert_eq!(logical_to_desktop((10.0, 1900.0), &outputs, &bounds), Some((10, 1900)));
    }

    #[test]
    fn refuses_lists_that_disagree() {
        // Pixels that are not an even scale of the logical size (a landscape monitor against a portrait output).
        assert_eq!(logical_to_desktop((10.0, 10.0), &[(0.0, 0.0, 1080.0, 1920.0)], &[(0, 0, 1920, 1080)]), None);
        assert_eq!(logical_to_desktop((10.0, 10.0), &[(0.0, 0.0, 100.0, 100.0)], &[]), None);
        assert_eq!(logical_to_desktop((10.0, 10.0), &[(0.0, 0.0, 0.0, 100.0)], &[(0, 0, 100, 100)]), None);
    }
}
