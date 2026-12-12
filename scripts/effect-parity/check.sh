#!/usr/bin/env bash
# Compares a Rust image effect with the C# Image Editor's (legacy/ShareX.ImageEditor) on the same input and values.
#
#   scripts/effect-parity/check.sh <effect id> [key=value ...]
#
# Builds the C# runner (needs the .NET SDK) and the Rust example on first use, writes target/effect-ref/in.png (the
# test image) and target/effect-ref/out/<id>[-values].{cs,rs,diff}.png, and prints the difference, compared
# premultiplied: "max" is the largest channel difference, ">2" and ">16" the share of pixels further apart than that.
# Values: numbers, true/false, list option indexes, #AARRGGBB colors, text. STRAIGHT=1 runs both as the Photo editor's
# smart filters do, on an unpremultiplied bitmap (INPUT=<png> picks another input, one with translucent pixels).
set -e
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
# The C# app is not tracked; put it at legacy/ (scripts/legacy.rev) if it is not there yet.
bash "$ROOT/scripts/fetch-legacy.sh"
R="$ROOT/target/effect-ref"
mkdir -p "$R/out"
EXE="$R/bin/EffectRef"; [ -f "$EXE.exe" ] && EXE="$EXE.exe"
if [ ! -f "$EXE" ] || [ "$ROOT/scripts/effect-parity/Program.cs" -nt "$EXE" ]; then
    dotnet build "$ROOT/scripts/effect-parity/EffectRef.csproj" -c Release -o "$R/bin" -v q >/dev/null
    EXE="$R/bin/EffectRef"; [ -f "$EXE.exe" ] && EXE="$EXE.exe"
fi
E="$ROOT/target/debug/examples/effect_parity_glyphs"; [ -f "$E.exe" ] && E="$E.exe"
[ "${SKIP_CARGO:-}" = 1 ] || cargo build -q -p sharex-photo-editor --example effect_parity_glyphs --manifest-path "$ROOT/Cargo.toml"
[ -f "$R/in.png" ] || "$E" gen "$R/in.png"
id="$1"; shift
tag="$id"; [ "${STRAIGHT:-}" = 1 ] && tag="$id-straight"; if [ $# -gt 0 ]; then tag="$tag-$(echo "$*" | tr ' =#/' '_-__' | cut -c1-60)"; fi
IN="${INPUT:-$R/in.png}"
"$EXE" "$id" "$IN" "$R/out/$tag.cs.png" "$@"
"$E" run "$id" "$IN" "$R/out/$tag.rs.png" "$@"
"$E" diff "$R/out/$tag.rs.png" "$R/out/$tag.cs.png" "$R/out/$tag.diff.png"
