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
cargo build -p devtools --release
target/release/imgdiff reference.png port.png diff.png 16   # differing pixels in magenta, count and bounds
target/release/imgalign reference.png port.png X Y W H      # the offset at which a region of both matches best
```

`imgalign` finds layout shifts (a whole toolbar 1px off), `imgdiff` the remaining rendering differences. A feature
is checked when the remaining differences are only antialiasing of identical shapes.

## Porting rules

- Take values from the XAML and C# of the reference (sizes, paddings, colors, geometry), not from screenshots, and
  cite the source in comments (`Border#MainToolbarBorder`, `SelectionResizeNode`).
- Keep the UI-free crates free of GPUI so they stay unit-testable.
- Update [FEATURES.md](FEATURES.md) with every feature: a feature is Done only after it is compared on screen.
