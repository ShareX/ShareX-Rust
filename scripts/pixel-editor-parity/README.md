# Pixel editor parity harness

Proves that `crates/sharex-pixel-editor` matches the C# Pixel editor core (`legacy/ShareX.PixelEditor/Core`) with
numbers. There is no window to compare, so a small .NET console app references the legacy project, runs the C# core on
fixed inputs and writes what it produces to `crates/sharex-pixel-editor/tests/golden/*.json`. The Rust tests in
`crates/sharex-pixel-editor/tests/` build the same inputs and compare against those files.

- `Golden.cs` holds the seeded xorshift generator and the encodings. `crates/sharex-pixel-editor/tests/common/mod.rs`
  is its twin: change both together.
- `DocumentScenarios.cs` covers the document: colours, buffers, the compositor and blend modes, palettes, selections,
  the sprite and its history. Its twin is `tests/document_parity.rs`.
- `FileScenarios.cs` covers palette files and `.sxpixel` projects; its twin is `tests/file_parity.rs`. The projects
  and palette files it writes are kept in `tests/golden/projects` and `tests/golden/palettes`. `check.sh` also saves
  each project again with the Rust crate (`examples/resave_projects.rs`) and has the C# core open those
  (`PixelEditorRef verify-projects`), so files go both ways.
- `ExportScenarios.cs` covers exporting: rendered frames, sprite sheet plans and their JSON, sequence names, and the
  GIF, APNG, JPEG and WebP files in `tests/golden/export` (JPEG and WebP image sequences and sheets in `export/lossy`). It exports some of the golden projects, so it runs after
  `FileScenarios.cs`. Its twin is `tests/export_parity.rs`.
- `ImportScenarios.cs` covers opening images and cutting sheets into frames. It writes its input files (still images
  with every EXIF orientation, a cut-short PNG, animated GIF and WebP with every disposal and blend) into
  `tests/golden/import` and records what C# opens from them. Its twin is `tests/import_parity.rs`.
- `ToolScenarios.cs` covers the tools (`Tools/`) and the editing they do through the window
  (`PixelEditorWindow.Editing`). The C# tools need a `PixelEditorWindow`, so each scenario opens a fresh one on
  Avalonia's headless platform (`Avalonia.Headless`), loads a fixture project from `tests/golden/tools`, and calls the
  tools with scripted presses, drags, releases, hovers, double-clicks and keys, as the canvas does. Each check in
  `tools.json` holds its script and fixture with the snapshots it produced, so the twin, `tests/tools_parity.rs`,
  only replays scripts: a new scenario needs no Rust code unless it uses a new step. The Spray tool's
  `System.Random` is seeded by reflection and its 40 ms timer is stepped by hand (`dotnet::NetRandom` is the Rust
  twin). The UI culture is forced to the invariant one, so history names and messages are the English ones.
- `OrdinalCasing.cs` writes `crates/sharex-pixel-editor/src/ordinal_casing.rs`, the table `StringComparison.OrdinalIgnoreCase`
  folds characters by, as the ShareX host runs it (NLS globalization, so Windows' upper-case table). It isn't part of
  `check.sh`: rerun it by hand when the table should follow a newer Windows, with
  `DOTNET_SYSTEM_GLOBALIZATION_USENLS=1 target/pixel-editor-ref/bin/PixelEditorRef ordinal-casing crates/sharex-pixel-editor/src/ordinal_casing.rs`.
- Values compare exactly: pixels as `AARRGGBB` hex (large images as their size and an FNV-1a hash), floats as the hex
  of their bits, palette indices and history state as they are, and GIFs byte for byte. The exceptions are measured and
  stated in the tests: the smooth resize and APNG's zlib data (compared once inflated). JPEG and WebP files compare byte for byte.

## Running it

```sh
scripts/pixel-editor-parity/check.sh
```

It builds the harness (needs the .NET SDK with `net11.0-windows`, so Windows), rewrites the golden files, shows whether
they changed (`git diff --stat`) and runs the Rust parity tests. The golden files are committed, so `cargo test` needs
no .NET on Linux or macOS. Regenerate them when a scenario changes, and say in the pull request which SDK you used.

A scenario is written twice, once in C# and once in Rust, and both must call the generator in the same order. When a
check fails on both sides of a new scenario, look at the order of the generator calls first.
