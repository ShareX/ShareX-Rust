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
- Every value compares exactly: pixels as `AARRGGBB` hex, floats as the hex of their bits, palette indices and
  history state as they are.

## Running it

```sh
scripts/pixel-editor-parity/check.sh
```

It builds the harness (needs the .NET SDK with `net11.0-windows`, so Windows), rewrites the golden files, shows whether
they changed (`git diff --stat`) and runs the Rust parity tests. The golden files are committed, so `cargo test` needs
no .NET on Linux or macOS. Regenerate them when a scenario changes, and say in the pull request which SDK you used.

A scenario is written twice, once in C# and once in Rust, and both must call the generator in the same order. When a
check fails on both sides of a new scenario, look at the order of the generator calls first.
