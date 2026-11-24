#!/usr/bin/env bash
# Delete build output in target/ that has not been used for N days (default 7), then report the size.
# Cargo never removes old artifacts itself: each source change leaves a new copy of every test binary behind, which is
# how target/ grew past 70 GB. cargo-sweep only removes files not touched recently, so builds in progress are safe.
#   scripts/sweep-target.sh        # older than 7 days
#   scripts/sweep-target.sh 3      # older than 3 days
set -euo pipefail
days="${1:-7}"
cd "$(dirname "$0")/.."
if ! cargo sweep --version >/dev/null 2>&1; then
  echo "cargo-sweep is not installed. Install it once with: cargo install cargo-sweep" >&2
  exit 1
fi
before=$(du -sk target 2>/dev/null | cut -f1 || echo 0)
cargo sweep --time "$days"
after=$(du -sk target 2>/dev/null | cut -f1 || echo 0)
echo "target/: $((before / 1024)) MB -> $((after / 1024)) MB"
