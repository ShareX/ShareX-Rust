# Legacy drift

`legacy/` is a snapshot of the C# Avalonia app that we match for parity. When a refresh (merging upstream) changes a
legacy file we already matched, nothing used to say so. `docs/rust/legacy-fingerprints.json` records, per FEATURES.md
row, which legacy paths were compared and a fingerprint of them.

The fingerprint is the `git hash-object --stdin` of the sorted `git ls-tree -r <rev> -- <paths>` output (blob ids and
paths), so it is deterministic and needs no network.

- `scripts/legacy-drift.sh check [--fail]`: one line per area, OK or DRIFT (changed file count and first paths; `hash
  unknown` when no commit of those paths has the recorded fingerprint). `--fail` exits 1 on any drift.
- `scripts/legacy-drift.sh record <id>`: after you re-compared an area, store the current fingerprint and today's date.
- `scripts/legacy-drift.sh add <id> "<name>" <legacy-path>...` adds an area; `list` prints them. Unknown ids only warn.

Rule: recording a fingerprint is part of marking a FEATURES.md row Done. After merging legacy upstream, run
`scripts/legacy-drift.sh check` and look at every DRIFT line.
