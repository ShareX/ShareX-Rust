# Development

## Build and run

```sh
cargo build -p sharex
cargo run -p sharex -- --image-editor path/to/image.png   # Image Editor
cargo run -p sharex -- --region                            # Region Capture: saves to Documents/ShareX/Screenshots and copies to the clipboard
cargo test --workspace
```

Dependencies are optimized in debug builds (`[profile.dev.package."*"]`) because GPUI is slow unoptimized; the
workspace crates stay fast to compile.

Linux needs the packages listed in `.github/workflows/rust.yml`.

## Comparing with Avalonia ShareX

The C# solution builds with the .NET SDK and is the visual reference:

```sh
dotnet build ShareX.ImageEditor.App/ShareX.ImageEditor.App.csproj -c Release   # standalone editor
dotnet build ShareX/ShareX.csproj -c Release                                    # full app; run with -portable -multi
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
