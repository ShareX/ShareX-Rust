#!/usr/bin/env bash
# Compares the Rust Background remover (crates/sharex-background-remover) with the C# one on the same image and model.
#
#   scripts/background-remover-parity/check.sh <model.onnx> <image> [Auto|GPU|CPU]
#
# Builds the C# runner (needs the .NET SDK) and the Rust example (release) on first use, writes
# target/bg-ref/<name>.{cs,rs}.png and prints both timings and how far apart the two results are (the effect parity
# example's diff: premultiplied, largest channel difference and the share of pixels further apart than 2 and 16).
set -e
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
# The C# app is not tracked; put it at legacy/ (scripts/legacy.rev) if it is not there yet.
bash "$ROOT/scripts/fetch-legacy.sh"
R="$ROOT/target/bg-ref"
mkdir -p "$R"
EXE="$R/bin/BgRef"; [ -f "$EXE.exe" ] && EXE="$EXE.exe"
if [ ! -f "$EXE" ] || [ "$ROOT/scripts/background-remover-parity/Program.cs" -nt "$EXE" ]; then
    dotnet build "$ROOT/scripts/background-remover-parity/BgRef.csproj" -c Release -o "$R/bin" -v q >/dev/null
    EXE="$R/bin/BgRef"; [ -f "$EXE.exe" ] && EXE="$EXE.exe"
fi
E="$ROOT/target/release/examples/remove_background"; [ -f "$E.exe" ] && E="$E.exe"
D="$ROOT/target/debug/examples/effect_parity"; [ -f "$D.exe" ] && D="$D.exe"
if [ "${SKIP_CARGO:-}" != 1 ]; then
    cargo build -q --release -p sharex-background-remover --example remove_background --manifest-path "$ROOT/Cargo.toml"
    cargo build -q -p sharex-imaging --example effect_parity --manifest-path "$ROOT/Cargo.toml"
fi
name="$(basename "${2%.*}")-$(basename "${1%.*}")-${3:-CPU}"
echo "C#:   $("$EXE" "$1" "$2" "$R/$name.cs.png" "${3:-CPU}" | tr -d '\r')"
echo "Rust: $("$E" "$1" "$2" "$R/$name.rs.png" "${3:-CPU}")"
"$D" diff "$R/$name.rs.png" "$R/$name.cs.png" "$R/$name.diff.png"
