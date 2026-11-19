# benchmarking

How we measure the Rust port against its two yardsticks: the Avalonia ShareX (does it look and behave the same) and
the clock (is it fast). Neither is judged by opinion (GOAL.md, R002 P5 and P6).

| Folder | Measures | Status |
|---|---|---|
| [`parity/`](parity) | Visual parity with the Avalonia ShareX: compares two screenshots of the same screen and reports where and how much they differ | `compare` and `align` work, with tests |
| `startup/` (planned) | Hotkey to first overlay frame and cold start, with hyperfine (planning repo: `research/benchmarking-method.md`, R003 §7) | not started |

## parity

`parity compare reference.png port.png out/` writes a side-by-side image, a diff and a 50/50 overlay, and prints the
differing pixels and the boxes around them in the reference's own coordinates (see [DEVELOPMENT.md](../docs/rust/DEVELOPMENT.md)). A screen is "visually
identical" when the remaining differences are only text antialiasing of identical shapes. It has no window and no
platform code, so it runs on every platform and in CI.

Taking the two screenshots at the same window size and scaling is still done by hand. Planned:

- a `capture` step per platform (Windows API, `grim` on Wayland, X11 and macOS tools) so a screen is shot the same way
  every time;
- a headless "render this screen to a PNG" mode in the app, so a screen can be compared in CI without a display;
- a folder of reference screenshots of the Avalonia ShareX and a script that compares every screen against its
  reference.

The outputs follow the idea of the comparison scripts in CubityFirst's `sharexrs` repository. The code is our own.
