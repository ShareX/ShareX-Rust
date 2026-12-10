#!/usr/bin/env bash
# Runs the C# Photo editor core (legacy/ShareX.PhotoEditor) on the parity documents and rewrites the golden files the
# Rust tests compare against (crates/sharex-photo-editor/tests/golden), then runs those tests.
#
#   scripts/photo-editor-parity/regenerate.sh          # goldens and tests
#   scripts/photo-editor-parity/regenerate.sh bench    # C# and Rust compositor timings instead
#   scripts/photo-editor-parity/regenerate.sh bench imaging   # C# and Rust imaging timings (1920 x 1080)
#   scripts/photo-editor-parity/regenerate.sh bench adjustments   # the same for the adjustments and flood fill
#   scripts/photo-editor-parity/regenerate.sh bench filters   # the same for the Filter menu
#   scripts/photo-editor-parity/regenerate.sh bench brushes   # the same for brush strokes
#   scripts/photo-editor-parity/regenerate.sh bench retouch   # the same for healing, selection and fill
#   scripts/photo-editor-parity/regenerate.sh bench tools   # the same for the Eyedropper's sampling and the view
#   scripts/photo-editor-parity/regenerate.sh linux-glyphs   # on Linux: the text goldens FreeType draws (#943)
#
# Needs the .NET SDK and Windows (the legacy project targets net11.0-windows). The cases are in Program.cs and
# Commands.cs; the Rust side builds the same documents in crates/sharex-photo-editor/tests.
#
# linux-glyphs runs on Linux instead: it builds linux/PhotoEditorLinuxRef.csproj (the core's own sources for net10.0
# with SkiaSharp's Linux library), writes glyphs_linux.bin and glyphs_linux_cases.txt (cases in linux/Part19.cs) and
# runs glyphs_render_as_csharp_on_linux. A case whose family isn't installed is skipped by the test, so regenerate on
# a machine with fonts-dejavu, fonts-liberation, fonts-urw-base35, fonts-ubuntu and fonts-noto-color-emoji. Each case
# records the face C# drew with (family, head revision and a hash of its tables, #1738), so the goldens are only
# compared where the faces match. The default/* cases record that C# drew nothing where SkiaSharp has no default face
# (D130); on a machine where it finds one (Noto Sans on Ubuntu 26.04 with fonts-noto-core), keep the old lines for them.
set -e
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
# The C# app is not tracked; put it at legacy/ (scripts/legacy.rev) if it is not there yet.
bash "$ROOT/scripts/fetch-legacy.sh"
if [ "${1:-}" = linux-glyphs ]; then
    OUT="$ROOT/target/photo-editor-ref/linux"
    mkdir -p "$OUT"
    dotnet build "$ROOT/scripts/photo-editor-parity/linux/PhotoEditorLinuxRef.csproj" -c Release -o "$OUT" -v q > "$OUT/build.log" 2>&1 || { cat "$OUT/build.log"; exit 1; }
    "$OUT/PhotoEditorLinuxRef" "$ROOT/crates/sharex-photo-editor/tests/golden"
    cargo test -q -p sharex-photo-editor --test layers --manifest-path "$ROOT/Cargo.toml" glyphs_render_as_csharp_on_linux -- --nocapture
    exit
fi
OUT="$ROOT/target/photo-editor-ref/bin"
EXE="$OUT/PhotoEditorRef"; [ -f "$EXE.exe" ] && EXE="$EXE.exe"
mkdir -p "$OUT"
dotnet build "$ROOT/scripts/photo-editor-parity/PhotoEditorRef.csproj" -c Release -o "$OUT" -v q > "$OUT/build.log" 2>&1 || { cat "$OUT/build.log"; exit 1; }
EXE="$OUT/PhotoEditorRef"; [ -f "$EXE.exe" ] && EXE="$EXE.exe"
if [ "${1:-}" = bench ] && [ "${2:-}" = tools ]; then
    echo "C#:";   "$EXE" . bench tools
    echo "Rust:"; cargo run -q --release -p sharex-photo-editor --example bench_tools --manifest-path "$ROOT/Cargo.toml"
    exit
fi
if [ "${1:-}" = bench ] && [ "${2:-}" = retouch ]; then
    echo "C#:";   "$EXE" . bench retouch
    echo "Rust:"; cargo run -q --release -p sharex-photo-editor --example bench_retouch --manifest-path "$ROOT/Cargo.toml"
    exit
fi
if [ "${1:-}" = bench ] && [ "${2:-}" = brushes ]; then
    echo "C#:";   "$EXE" . bench brushes
    echo "Rust:"; cargo run -q --release -p sharex-photo-editor --example bench_brushes --manifest-path "$ROOT/Cargo.toml"
    exit
fi
if [ "${1:-}" = bench ] && [ "${2:-}" = filters ]; then
    echo "C#:";   "$EXE" . bench filters
    echo "Rust:"; cargo run -q --release -p sharex-photo-editor --example bench_filters --manifest-path "$ROOT/Cargo.toml"
    exit
fi
if [ "${1:-}" = bench ] && [ "${2:-}" = adjustments ]; then
    echo "C#:";   "$EXE" "$ROOT/crates/sharex-photo-editor/tests/golden" bench adjustments
    echo "Rust:"; cargo run -q --release -p sharex-photo-editor --example bench_adjustments --manifest-path "$ROOT/Cargo.toml"
    exit
fi
if [ "${1:-}" = bench ] && [ "${2:-}" = imaging ]; then
    echo "C#:";   "$EXE" . bench imaging
    echo "Rust:"; cargo run -q --release -p sharex-photo-editor --example bench_imaging --manifest-path "$ROOT/Cargo.toml"
    exit
fi
if [ "${1:-}" = bench ]; then
    echo "C#:";   "$EXE" . bench
    echo "Rust:"; cargo run -q --release -p sharex-photo-editor --example bench_compositor --manifest-path "$ROOT/Cargo.toml"
    exit
fi
# The Rust-written project the C# core opens (project_rs.sxpe), from the same document Part5.Build makes.
cargo run -q -p sharex-photo-editor --example write_project_golden --manifest-path "$ROOT/Cargo.toml" -- "$ROOT/crates/sharex-photo-editor/tests/golden/project_rs.sxpe"
# The Rust-written images the C# core decodes (io/rs_*).
cargo run -q -p sharex-photo-editor --example write_image_goldens --manifest-path "$ROOT/Cargo.toml" -- "$ROOT/crates/sharex-photo-editor/tests/golden/io"
"$EXE" "$ROOT/crates/sharex-photo-editor/tests/golden"
cargo test -q -p sharex-photo-editor --manifest-path "$ROOT/Cargo.toml"
