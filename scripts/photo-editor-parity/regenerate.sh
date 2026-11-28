#!/usr/bin/env bash
# Runs the C# Photo editor core (legacy/ShareX.PhotoEditor) on the parity documents and rewrites the golden files the
# Rust tests compare against (crates/sharex-photo-editor/tests/golden), then runs those tests.
#
#   scripts/photo-editor-parity/regenerate.sh          # goldens and tests
#   scripts/photo-editor-parity/regenerate.sh bench    # C# and Rust compositor timings instead
#
# Needs the .NET SDK and Windows (the legacy project targets net11.0-windows). The cases are in Program.cs and
# Commands.cs; the Rust side builds the same documents in crates/sharex-photo-editor/tests.
set -e
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
OUT="$ROOT/target/photo-editor-ref/bin"
EXE="$OUT/PhotoEditorRef"; [ -f "$EXE.exe" ] && EXE="$EXE.exe"
mkdir -p "$OUT"
dotnet build "$ROOT/scripts/photo-editor-parity/PhotoEditorRef.csproj" -c Release -o "$OUT" -v q > "$OUT/build.log" 2>&1 || { cat "$OUT/build.log"; exit 1; }
EXE="$OUT/PhotoEditorRef"; [ -f "$EXE.exe" ] && EXE="$EXE.exe"
if [ "${1:-}" = bench ]; then
    echo "C#:";   "$EXE" . bench
    echo "Rust:"; cargo run -q --release -p sharex-photo-editor --example bench_compositor --manifest-path "$ROOT/Cargo.toml"
    exit
fi
"$EXE" "$ROOT/crates/sharex-photo-editor/tests/golden"
cargo test -q -p sharex-photo-editor --manifest-path "$ROOT/Cargo.toml"
