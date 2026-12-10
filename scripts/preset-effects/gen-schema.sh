#!/usr/bin/env bash
# Regenerates crates/sharex-core/src/image_effects/schema.rs and its test fixtures from legacy/ShareX.ImageEffectsLib
# (needs the .NET SDK).
set -e
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
# The C# app is not tracked; put it at legacy/ (scripts/legacy.rev) if it is not there yet.
bash "$ROOT/scripts/fetch-legacy.sh"
OUT="$ROOT/target/preset-ref/bin"
dotnet build "$ROOT/scripts/preset-effects/PresetRef.csproj" -c Release -o "$OUT" -v q >/dev/null
EXE="$OUT/PresetRef"; [ -f "$EXE.exe" ] && EXE="$EXE.exe"
"$EXE" schema > "$ROOT/crates/sharex-core/src/image_effects/schema.rs"
# The test fixtures: every effect with its defaults and the default preset as the C# app saves them, and the names
# the effect list shows for them.
"$EXE" defaults | tr -d '\r' > "$ROOT/crates/sharex-core/src/image_effects/testdata/defaults.json"
"$EXE" names | tr -d '\r' > "$ROOT/crates/sharex-core/src/image_effects/testdata/names.txt"
