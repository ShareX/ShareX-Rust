#!/usr/bin/env bash
# Rewrites the Pixel editor golden files from the C# core and runs the Rust parity tests against them.
#
#   scripts/pixel-editor-parity/check.sh
#
# Needs the .NET SDK (net11.0-windows). Builds into target/pixel-editor-ref. Ends by opening projects saved by the Rust
# crate in the C# core (`verify-projects`), which fails the script when C# reads one differently.
set -e
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
OUT="$ROOT/target/pixel-editor-ref/bin"
GOLDEN="$ROOT/crates/sharex-pixel-editor/tests/golden"
dotnet build "$ROOT/scripts/pixel-editor-parity/PixelEditorRef.csproj" -c Release -p:Platform=x64 -o "$OUT" -v q -nologo >/dev/null
EXE="$OUT/PixelEditorRef"; [ -f "$EXE.exe" ] && EXE="$EXE.exe"
dotnet --version | sed 's/^/.NET SDK /'
"$EXE" "$GOLDEN" >/dev/null
git -C "$ROOT" diff --stat -- "$GOLDEN"
cargo test -q -p sharex-pixel-editor --manifest-path "$ROOT/Cargo.toml" --test '*'
# The other direction: projects saved by the Rust crate, opened by the C# core.
RESAVED="$ROOT/target/pixel-editor-ref/rust-projects"
rm -rf "$RESAVED"
cargo run -q -p sharex-pixel-editor --manifest-path "$ROOT/Cargo.toml" --example resave_projects -- "$GOLDEN/projects" "$RESAVED" >/dev/null
"$EXE" verify-projects "$GOLDEN" "$RESAVED"
