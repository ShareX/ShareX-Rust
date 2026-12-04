#!/usr/bin/env python3
"""Builds crates/sharex-ui/assets/fonts/ShareXPasswordMask.ttf from the bundled Inter Regular (#698).

C# masks a password box with PasswordChar="●" (U+25CF), drawn in the box's Inter. GPUI Kit's masked input draws a
fixed U+2022 (•) per character and has no setting for it, so ShareX draws a box's mask in this font instead: one glyph,
Inter's own U+25CF outline and advance, reached from U+2022, with Inter's vertical metrics so the line, the caret and
the baseline stay where Inter puts them. The kit still decides what is drawn; only the glyph's look changes. The font
also keeps Inter's `m`, never drawn in a password box: GPUI's macOS and Linux text systems skip a family without one.

Inter is under the SIL Open Font License 1.1 with no Reserved Font Name; "Inter" is a trademark, so the derived font
has a name of its own. Needs fontTools (`pip install fonttools`). Run from the repository root:

    python scripts/password-mask-font.py
"""

from pathlib import Path

from fontTools import subset
from fontTools.ttLib import TTFont

FONTS = Path(__file__).resolve().parent.parent / "crates" / "sharex-ui" / "assets" / "fonts"
SOURCE = FONTS / "Inter-Regular.ttf"
TARGET = FONTS / "ShareXPasswordMask.ttf"
FAMILY = "ShareX Password Mask"
BULLET, BLACK_CIRCLE, M = 0x2022, 0x25CF, ord("m")


def main() -> None:
    # Inter's own timestamps are kept, so the same input always gives the same file.
    font = TTFont(SOURCE, recalcTimestamp=False)
    options = subset.Options()
    options.layout_features = []
    options.name_IDs = []
    options.notdef_outline = True
    options.glyph_names = True
    options.hinting = False
    sub = subset.Subsetter(options)
    sub.populate(unicodes=[BLACK_CIRCLE, M])
    sub.subset(font)

    cmap = font.getBestCmap()
    for table in font["cmap"].tables:
        if table.isUnicode():
            table.cmap = {M: cmap[M], BULLET: cmap[BLACK_CIRCLE]}
    for tag in ("GDEF", "GPOS", "GSUB", "STAT"):
        if tag in font:
            del font[tag]

    name = font["name"]
    name.names = []
    copyright = "Copyright 2020 The Inter Project Authors (https://github.com/rsms/inter)"
    for name_id, value in (
        (0, copyright),
        (1, FAMILY),
        (2, "Regular"),
        (3, "ShareX;" + FAMILY.replace(" ", "") + "-Regular"),
        (4, FAMILY),
        (5, "Version 3.019; derived from Inter 3.019 for ShareX"),
        (6, FAMILY.replace(" ", "") + "-Regular"),
        (13, "This Font Software is licensed under the SIL Open Font License, Version 1.1. "
             "This license is available with a FAQ at: https://openfontlicense.org"),
        (14, "https://openfontlicense.org"),
    ):
        name.setName(value, name_id, 3, 1, 0x409)
        name.setName(value, name_id, 1, 0, 0)

    os2 = font["OS/2"]
    os2.recalcUnicodeRanges(font)
    os2.usFirstCharIndex, os2.usLastCharIndex = M, BULLET
    font.save(TARGET, reorderTables=True)
    print(f"{TARGET} ({TARGET.stat().st_size} bytes)")


if __name__ == "__main__":
    main()
