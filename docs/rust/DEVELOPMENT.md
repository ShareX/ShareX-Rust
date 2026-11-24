# Development

How we work together (branches, ownership, what makes a PR done) is in [AGENTS.md](../../AGENTS.md); who is doing what is in [STATUS.md](STATUS.md).

## Build and run

```sh
cargo build -p sharex
cargo run -p sharex -- -portable                           # ShareX; settings and screenshots in target/debug/ShareX
cargo run -p sharex -- -portable -RectangleRegion          # ShareX, starting a region capture
cargo run -p sharex -- -ImageEditor path/to/image.png      # the standalone Image Editor
cargo test --workspace
```

Without `-portable` (or `-sandbox`, which saves nothing) ShareX uses the real personal folder (`Documents/ShareX` or the
path in `PersonalPath.cfg`) and writes its settings there on exit, like the C# ShareX: use `-portable` while developing.
A new settings folder opens the start screen first, as the C# app does on its first run; it saves its choices when
closed and does not come back. `-sandbox` never shows it.

Dependencies are optimized in debug builds (`[profile.dev.package."*"]`) because GPUI is slow unoptimized; the
workspace crates stay fast to compile.

Linux needs the packages listed in `.github/workflows/rust.yml`.

## Comparing with Avalonia ShareX

The C# solution (now in `legacy/`) builds with the .NET SDK and is the visual reference:

```sh
dotnet build legacy/ShareX.ImageEditor.App/ShareX.ImageEditor.App.csproj -c Release   # standalone editor
dotnet build legacy/ShareX/ShareX.csproj -c Release                                    # full app; run with -portable -multi
```

Run the same scenario in both (same window size, scaling, image, pointer positions), screenshot both windows, and
compare:

```sh
cargo build -p parity --release
target/release/parity compare reference.png port.png out/ [--threshold N] [--crop-border] [--fail]
target/release/parity align reference.png port.png X Y W H [--range N]
target/release/parity batch reference/ port/ out/ [--align-rows] [--crop-border]    # many screens, out/report.md
target/release/parity publish out/ --pr N [--dry-run]                                # one sticky comment on a PR
```

`compare` writes `side-by-side.png`, `diff.png` (the reference dimmed, differing pixels in magenta) and `overlay.png`
(50/50, an offset shows as doubled edges) to `out/`, and prints how many pixels differ and the boxes around the
differing areas, largest first (in the reference's own coordinates). The threshold defaults to 8 (a pixel differs when a
colour channel differs by more). `--fail` exits 1 when anything differs, and `--max-percent P` when the sizes differ or
more than P percent of the pixels do, so it can gate a script. `--crop-border` first cuts a black Windows window border
of up to 3 pixels from each image and prints how much it cut. `align` tries shifts up to `--range` pixels (default 4)
and finds layout shifts (a whole toolbar 1px off), `compare` the remaining rendering differences. More in
[benchmarking/README.md](../../benchmarking/README.md). `batch` compares two folders of
screenshots by file name and writes composites, zoomed crops and `report.md`; `--align-rows` stops a few pixels of
vertical shift from marking the rest of the window as changed. `publish` posts that report to a pull request from your
own machine (no CI minutes). A feature is checked when the remaining differences are only antialiasing of identical
shapes.

## Porting rules

- Take values from the XAML and C# of the reference (sizes, paddings, colors, geometry), not from screenshots, and
  cite the source in comments (`Border#MainToolbarBorder`, `SelectionResizeNode`).
- Keep the UI-free crates free of GPUI so they stay unit-testable.
- Update [FEATURES.md](FEATURES.md) with every feature: a feature is Done only after it is compared on screen.
