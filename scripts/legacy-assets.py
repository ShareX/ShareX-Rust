#!/usr/bin/env python3
"""Copy the files the Rust app ships from the C# app in legacy/ into the crates that use them, or check the copies.

Usage: legacy-assets.py [--check]

The build reads none of these from legacy/: translations (the RESX catalogs), the OCR models, sounds, the logo, the
emoji catalog, the name parser's word lists, the Directory Indexer's style sheet and two licences each have a copy in
the crate or folder that uses them. Merging upstream ShareX into legacy/ updates only legacy/, so run this afterwards
and commit what it copied. Without arguments it makes every copy match legacy/ (new files are added, files gone from
legacy/ are removed). With --check it changes nothing and exits 1 when a copy differs; CI runs that.
"""

import filecmp
import shutil
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
LEGACY = ROOT / "legacy"

# The projects whose `Localization/Strings[.<lang>].resx` catalogs sharex-l10n builds its string tables from
# (CATALOGS in crates/sharex-l10n/build.rs).
CATALOG_PROJECTS = [
    "ShareX",
    "ShareX.Avalonia",
    "ShareX.HelpersLib",
    "ShareX.HistoryLib",
    "ShareX.ImageEditor",
    "ShareX.ImageEffectsLib",
    "ShareX.PhotoEditor",
    "ShareX.ScreenCaptureLib",
    "ShareX.Tools",
    "ShareX.UploadersLib",
]

# Folders copied whole, with the files in them that match: (legacy folder, copy, glob).
FOLDERS = [(f"{p}/Localization", f"crates/sharex-l10n/catalogs/{p}", "Strings*.resx") for p in CATALOG_PROJECTS] + [
    ("ShareX.OCR/Models/PP-OCRv6_small_det", "crates/sharex-ocr/models/PP-OCRv6_small_det", "*"),
    ("ShareX.OCR/Models/PP-OCRv6_small_rec", "crates/sharex-ocr/models/PP-OCRv6_small_rec", "*"),
]

# Single files: (legacy file, copy).
FILES = [
    ("ShareX/Resources/CaptureSound.wav", "crates/sharex-app/assets/sounds/CaptureSound.wav"),
    ("ShareX/Resources/TaskCompletedSound.wav", "crates/sharex-app/assets/sounds/TaskCompletedSound.wav"),
    ("ShareX/Resources/ActionCompletedSound.wav", "crates/sharex-app/assets/sounds/ActionCompletedSound.wav"),
    ("ShareX/Resources/ErrorSound.wav", "crates/sharex-app/assets/sounds/ErrorSound.wav"),
    ("ShareX.HelpersLib/Resources/ShareX_Logo.png", "crates/sharex-app/assets/ShareX_Logo.png"),
    ("ShareX.HelpersLib/Resources/adjectives.txt", "crates/sharex-core/assets/adjectives.txt"),
    ("ShareX.HelpersLib/Resources/animals.txt", "crates/sharex-core/assets/animals.txt"),
    ("ShareX.HelpersLib/Emoji.cs", "crates/sharex-core/assets/Emoji.cs"),
    ("ShareX.ImageEditor/Assets/emoji-catalog.json", "crates/sharex-editor/assets/emoji-catalog.json"),
    ("ShareX.Tools/Tools/DirectoryIndexer/IndexerDefault.css", "crates/sharex-tools/assets/IndexerDefault.css"),
    ("Licenses/PaddleOCR_license.txt", "packaging/licenses/PaddleOCR.txt"),
    ("Licenses/Avalonia_license.txt", "packaging/licenses/Avalonia.txt"),
]


def pairs() -> tuple[list[tuple[Path, Path]], list[Path]]:
    """Every (legacy file, copy) pair, and the copies whose legacy file is gone."""
    out = [(LEGACY / src, ROOT / dst) for src, dst in FILES]
    stale = []
    for src, dst, pattern in FOLDERS:
        names = {p.name for p in (LEGACY / src).glob(pattern) if p.is_file()}
        if not names:
            sys.exit(f"legacy-assets: nothing matches legacy/{src}/{pattern}")
        out += [(LEGACY / src / n, ROOT / dst / n) for n in sorted(names)]
        stale += [p for p in sorted((ROOT / dst).glob(pattern)) if p.is_file() and p.name not in names]
    return out, stale


def main() -> int:
    check = sys.argv[1:] == ["--check"]
    if sys.argv[1:] not in ([], ["--check"]):
        print(__doc__.strip(), file=sys.stderr)
        return 2
    if not LEGACY.is_dir():
        print("legacy-assets: no legacy/ folder, nothing to compare")
        return 0
    copies, stale = pairs()
    differ = []
    for src, dst in copies:
        if not src.is_file():
            sys.exit(f"legacy-assets: {src.relative_to(ROOT).as_posix()} is missing")
        if dst.is_file() and filecmp.cmp(src, dst, shallow=False):
            continue
        differ.append(dst)
        if not check:
            dst.parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(src, dst)
    for path in stale:
        differ.append(path)
        if not check:
            path.unlink()
    for path in differ:
        print(f"{'differs' if check else 'updated'}: {path.relative_to(ROOT).as_posix()}")
    if check and differ:
        print("legacy-assets: run `python3 scripts/legacy-assets.py` and commit the copies", file=sys.stderr)
        return 1
    print(f"legacy-assets: {len(copies)} files, {'all current' if not differ else f'{len(differ)} changed'}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
