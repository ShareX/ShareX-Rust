#!/usr/bin/env bash
# Compares the Rust OCR engine (crates/sharex-ocr) with the C# one (legacy/ShareX.OCR) on the same image.
#
#   scripts/ocr-parity/check.sh <image>
#
# Builds the C# runner (needs the .NET SDK) and the Rust example (release) on first use, runs both with the models in
# crates/sharex-ocr/models, writes target/ocr-ref/<name>.{cs,rs}.txt and prints a diff of the two (empty when they read
# the same regions, boxes to 0.1 px and text).
set -e
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
# The C# app is not tracked; put it at legacy/ (scripts/legacy.rev) if it is not there yet.
bash "$ROOT/scripts/fetch-legacy.sh"
R="$ROOT/target/ocr-ref"
MODELS="$ROOT/crates/sharex-ocr/models"
mkdir -p "$R"
EXE="$R/bin/OcrRef"; [ -f "$EXE.exe" ] && EXE="$EXE.exe"
if [ ! -f "$EXE" ] || [ "$ROOT/scripts/ocr-parity/Program.cs" -nt "$EXE" ]; then
    dotnet build "$ROOT/scripts/ocr-parity/OcrRef.csproj" -c Release -o "$R/bin" -v q >/dev/null
    EXE="$R/bin/OcrRef"; [ -f "$EXE.exe" ] && EXE="$EXE.exe"
fi
E="$ROOT/target/release/examples/ocr"; [ -f "$E.exe" ] && E="$E.exe"
[ "${SKIP_CARGO:-}" = 1 ] || cargo build -q --release -p sharex-ocr --example ocr --manifest-path "$ROOT/Cargo.toml"
name="$(basename "${1%.*}")"
"$EXE" "$MODELS" "$1" | tr -d '\r' > "$R/$name.cs.txt"
"$E" "$MODELS" "$1" | tr -d '\r' > "$R/$name.rs.txt"
head -n 1 "$R/$name.cs.txt" | sed 's/^/C#:   /'
head -n 1 "$R/$name.rs.txt" | sed 's/^/Rust: /'
diff <(tail -n +2 "$R/$name.cs.txt") <(tail -n +2 "$R/$name.rs.txt") && echo "same regions and text"
