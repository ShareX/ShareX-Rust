# benchmarking

How we measure the Rust port against its two yardsticks: the Avalonia ShareX (does it look and behave the same) and
the clock (is it fast). Neither is judged by opinion (GOAL.md, R002 P5 and P6).

| Folder | Measures | Status |
|---|---|---|
| [`parity/`](parity) | Visual parity with the Avalonia ShareX: compares two screenshots of the same screen and reports where and how much they differ | `compare`, `align`, `batch` and `publish` work, with tests |
| `startup/` (planned) | Hotkey to first overlay frame and cold start, with hyperfine (planning repo: `research/benchmarking-method.md`, R003 §7) | not started |

## parity

`parity compare reference.png port.png out/` writes a side-by-side image, a diff and a 50/50 overlay, and prints the
differing pixels and the boxes around them in the reference's own coordinates (see [DEVELOPMENT.md](../docs/rust/DEVELOPMENT.md)). A screen is "visually
identical" when the remaining differences are only text antialiasing of identical shapes. It has no window and no
platform code, so it runs on every platform and in CI.

To check many screens at once, keep the screenshots in two folders with the same file names and run `batch`:

```sh
parity batch reference/ port/ out/ --align-rows        # add --crop-border for Windows captures
parity publish out/ --pr 123 --dry-run                 # writes out/comment.md and lists the uploads
parity publish out/ --pr 123                           # pushes the images and posts or updates the comment
```

`batch` pairs `reference/<screen>.png` with `port/<screen>.png` (subfolders too). For each screen that differs it
writes `out/<screen>/compare.png` (reference | port | difference, under blue, green and magenta bars) and up to three
`focus-N.png` crops of the largest changed areas, doubled when small. `out/report.md` lists every screen: identical,
differs (percent and areas), or missing on one side. `--align-rows` first matches rows that only moved up or down, so a
toolbar 3 pixels taller shows as the toolbar alone and the rest is noted as "rows only moved" (an orange edge in the
difference panel), not as a changed window. It needs both screenshots at the same width.

`publish` runs from a clone of this repository, on your own machine, with `git` and a signed-in `gh`, so it uses no
Actions minutes. It commits `report.md` and its images under `pr-<N>/` on the `parity-assets` branch with git plumbing
(your working tree, index and branch are untouched; each run adds a commit and never force-pushes), then creates one
comment on the pull request or updates the one it posted before. The images are linked by commit, so only people who
can read the repository can see them. It refuses a public repository unless you pass `--allow-public`.

Taking the screenshots at the same window size and scaling is still done by hand. Planned:

- a `capture` step per platform (Windows API, `grim` on Wayland, X11 and macOS tools) so a screen is shot the same way
  every time;
- a headless "render this screen to a PNG" mode in the app, so a screen can be compared in CI without a display;
- a folder of reference screenshots of the Avalonia ShareX, compared with `batch`.

The outputs follow the idea of the comparison scripts in CubityFirst's `sharexrs` repository. The code is our own.
`batch`, `--align-rows` and `publish` borrow their design from [imuratalpay/ui-diff](https://github.com/imuratalpay/ui-diff)
(MIT, © 2026 Murat Alpay), which does the same for web pages; the row alignment in `src/rows.rs` is a translation of its
`alignRows` and carries its licence notice.
