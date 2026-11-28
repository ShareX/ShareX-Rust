#!/usr/bin/env bash
# Rewrites the Pixel editor golden files from the C# core and runs the Rust parity tests against them.
#
#   scripts/pixel-editor-parity/check.sh
#
# Needs the .NET SDK (net11.0-windows). Builds into target/pixel-editor-ref.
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
