#!/usr/bin/env bash
# Compares a Rust image effect preset effect with the C# one (legacy/ShareX.ImageEffectsLib) on the same input and values.
#
#   scripts/preset-effects/check.sh <Type> [Property=<JSON value> ...]      e.g. check.sh Glow Size=10 'Color="255, 0, 0"'
#
# Builds the C# runner (needs the .NET SDK on Windows) and the Rust example on first use, uses the test image of
# scripts/effect-parity (target/effect-ref/in.png, or INPUT=...), writes target/preset-ref/out/<Type>[-values].{cs,rs,diff}.png
# and prints the difference, compared premultiplied: "max" is the largest channel difference, ">2" and ">16" the
# share of pixels further apart than that.
set -e
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
# The C# app is not tracked; put it at legacy/ (scripts/legacy.rev) if it is not there yet.
bash "$ROOT/scripts/fetch-legacy.sh"
R="$ROOT/target/preset-ref"
mkdir -p "$R/out" "$ROOT/target/effect-ref"
EXE="$R/bin/PresetRef"; [ -f "$EXE.exe" ] && EXE="$EXE.exe"
if [ ! -f "$EXE" ] || [ "$ROOT/scripts/preset-effects/Program.cs" -nt "$EXE" ]; then
    dotnet build "$ROOT/scripts/preset-effects/PresetRef.csproj" -c Release -o "$R/bin" -v q >/dev/null
    EXE="$R/bin/PresetRef"; [ -f "$EXE.exe" ] && EXE="$EXE.exe"
fi
if [ "${SKIP_CARGO:-}" != 1 ]; then
    cargo build -q -p sharex-imaging --example effect_parity --manifest-path "$ROOT/Cargo.toml"
    cargo build -q -p sharex-image-effects --example preset_parity --manifest-path "$ROOT/Cargo.toml"
fi
TOOL="$ROOT/target/debug/examples/effect_parity"; [ -f "$TOOL.exe" ] && TOOL="$TOOL.exe"
E="$ROOT/target/debug/examples/preset_parity"; [ -f "$E.exe" ] && E="$E.exe"
[ -f "$ROOT/target/effect-ref/in.png" ] || "$TOOL" gen "$ROOT/target/effect-ref/in.png"
type="$1"; shift
tag="$type"; if [ $# -gt 0 ]; then tag="$type-$(echo "$*" | tr ' =#/",:{}\' '_-_________' | cut -c1-60)"; fi
IN="${INPUT:-$ROOT/target/effect-ref/in.png}"
"$EXE" apply "$type" "$IN" "$R/out/$tag.cs.png" "$@"
"$E" "$type" "$IN" "$R/out/$tag.rs.png" "$@"
"$TOOL" diff "$R/out/$tag.rs.png" "$R/out/$tag.cs.png" "$R/out/$tag.diff.png"
