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

## Files the app ships from legacy/

The Rust build reads nothing from `legacy/`. The files it ships from the C# app have copies in the crates that use
them: the OCR models (`crates/sharex-ocr/models`), the sounds and the logo (`crates/sharex-app/assets`), the name
parser's word lists (`crates/sharex-core/assets`), the emoji catalog (`crates/sharex-editor/assets`), the Directory
Indexer's style sheet (`crates/sharex-tools/assets`) and the PaddleOCR and Avalonia licences (`packaging/licenses`).
`scripts/legacy-assets.py` lists them. The translations are not among them: `crates/sharex-l10n/locales` was converted
once from the RESX catalogs and is edited in place ([DEVELOPMENT.md](DEVELOPMENT.md)), so a string upstream adds or
changes in a RESX catalog has to be carried over by hand.

After merging legacy upstream, run `python3 scripts/legacy-assets.py` and commit what it copied. CI runs it with
`--check` and fails while a copy differs from `legacy/`.
