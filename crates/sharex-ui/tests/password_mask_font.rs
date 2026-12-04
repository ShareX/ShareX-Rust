//! The password mask font (#698) is Inter's `●` reached from U+2022, the character GPUI Kit's masked input draws, and
//! nothing else: its advance and outline box are Inter's U+25CF, and its vertical metrics are Inter's, so a password
//! box's line, caret and baseline stay where Inter puts them. It keeps Inter's `m` too, never drawn in a password box:
//! GPUI's macOS and Linux text systems skip a family without one. `scripts/password-mask-font.py` builds it.

use sharex_ui::fonts::{FILES, PASSWORD_MASK, PASSWORD_MASK_FILE};

/// A TrueType file, read only as far as these checks need.
struct Sfnt<'a>(&'a [u8]);

impl<'a> Sfnt<'a> {
    fn u16(&self, at: usize) -> u16 {
        u16::from_be_bytes([self.0[at], self.0[at + 1]])
    }

    fn i16(&self, at: usize) -> i16 {
        self.u16(at) as i16
    }

    fn u32(&self, at: usize) -> u32 {
        u32::from_be_bytes(self.0[at..at + 4].try_into().unwrap())
    }

    /// The offset of the table `tag`.
    fn table(&self, tag: &[u8; 4]) -> usize {
        (0..self.u16(4) as usize)
            .map(|i| 12 + 16 * i)
            .find(|&r| &self.0[r..r + 4] == tag)
            .map(|r| self.u32(r + 8) as usize)
            .unwrap_or_else(|| panic!("no {} table", String::from_utf8_lossy(tag)))
    }

    /// The (3, 1) format 4 subtable: every `(code, glyph)` it maps.
    fn cmap(&self) -> Vec<(u32, u16)> {
        let cmap = self.table(b"cmap");
        let sub = (0..self.u16(cmap + 2) as usize)
            .map(|i| cmap + 4 + 8 * i)
            .find(|&r| self.u16(r) == 3 && self.u16(r + 2) == 1)
            .map(|r| cmap + self.u32(r + 4) as usize)
            .expect("a Windows Unicode BMP cmap");
        assert_eq!(self.u16(sub), 4, "format 4");
        let segs = self.u16(sub + 6) as usize / 2;
        let (ends, starts, deltas, offsets) = (sub + 14, sub + 16 + 2 * segs, sub + 16 + 4 * segs, sub + 16 + 6 * segs);
        let mut out = Vec::new();
        for s in 0..segs {
            let (start, end) = (self.u16(starts + 2 * s) as u32, self.u16(ends + 2 * s) as u32);
            let (delta, range) = (self.u16(deltas + 2 * s), self.u16(offsets + 2 * s) as usize);
            for code in start..=end.min(0xFFFE) {
                let glyph = if range == 0 {
                    (code as u16).wrapping_add(delta)
                } else {
                    let g = self.u16(offsets + 2 * s + range + 2 * (code - start) as usize);
                    if g == 0 { 0 } else { g.wrapping_add(delta) }
                };
                if glyph != 0 {
                    out.push((code, glyph));
                }
            }
        }
        out
    }

    fn glyph(&self, code: u32) -> u16 {
        self.cmap().into_iter().find(|&(c, _)| c == code).map(|(_, g)| g).unwrap_or_else(|| panic!("U+{code:04X} unmapped"))
    }

    fn advance(&self, glyph: u16) -> u16 {
        let long = self.u16(self.table(b"hhea") + 34) as usize;
        self.u16(self.table(b"hmtx") + 4 * (glyph as usize).min(long - 1))
    }

    /// The glyph's outline box: (xMin, yMin, xMax, yMax).
    fn bounds(&self, glyph: u16) -> [i16; 4] {
        let long_loca = self.i16(self.table(b"head") + 50) == 1;
        let loca = self.table(b"loca");
        let offset = if long_loca { self.u32(loca + 4 * glyph as usize) as usize } else { 2 * self.u16(loca + 2 * glyph as usize) as usize };
        let at = self.table(b"glyf") + offset;
        [self.i16(at + 2), self.i16(at + 4), self.i16(at + 6), self.i16(at + 8)]
    }

    /// Units per em, hhea ascender, descender and line gap, OS/2 typo ascender, descender and line gap, win ascent and
    /// descent, and whether the typo metrics are used.
    fn vertical_metrics(&self) -> [i32; 10] {
        let (head, hhea, os2) = (self.table(b"head"), self.table(b"hhea"), self.table(b"OS/2"));
        [
            self.u16(head + 18) as i32,
            self.i16(hhea + 4) as i32,
            self.i16(hhea + 6) as i32,
            self.i16(hhea + 8) as i32,
            self.i16(os2 + 68) as i32,
            self.i16(os2 + 70) as i32,
            self.i16(os2 + 72) as i32,
            self.u16(os2 + 74) as i32,
            self.u16(os2 + 76) as i32,
            (self.u16(os2 + 62) & 0x80) as i32,
        ]
    }

    /// Name `id` in the Windows English (US) record.
    fn name(&self, id: u16) -> String {
        let name = self.table(b"name");
        let strings = name + self.u16(name + 4) as usize;
        let rec = (0..self.u16(name + 2) as usize)
            .map(|i| name + 6 + 12 * i)
            .find(|&r| self.u16(r) == 3 && self.u16(r + 2) == 1 && self.u16(r + 4) == 0x409 && self.u16(r + 6) == id)
            .unwrap_or_else(|| panic!("no name {id}"));
        let (len, off) = (self.u16(rec + 8) as usize, self.u16(rec + 10) as usize);
        let units: Vec<u16> = (0..len / 2).map(|i| self.u16(strings + off + 2 * i)).collect();
        String::from_utf16(&units).unwrap()
    }
}

#[test]
fn the_mask_font_is_inters_black_circle_at_the_bullet() {
    let (mask, inter) = (Sfnt(PASSWORD_MASK_FILE), Sfnt(FILES[0]));
    assert_eq!(inter.name(1), "Inter", "FILES[0] is Inter Regular");
    assert_eq!(mask.name(1), PASSWORD_MASK, "the family the text boxes ask for");
    assert!(mask.name(13).contains("SIL Open Font License"), "licensed as Inter is");

    // U+2022, the kit's mask character, drawn as Inter's U+25CF, and the `m` GPUI asks every font for.
    let (m, bullet) = (mask.glyph('m' as u32), mask.glyph(0x2022));
    assert_eq!(mask.cmap(), [('m' as u32, m), (0x2022, bullet)]);
    let circle = inter.glyph(0x25CF);
    assert_eq!(mask.advance(bullet), inter.advance(circle), "each character is as wide as C#'s ●");
    assert_eq!(mask.bounds(bullet), inter.bounds(circle), "and has its outline");
    assert_ne!(mask.advance(bullet), inter.advance(inter.glyph(0x2022)), "not the kit's smaller •");

    // The line is laid out as Inter's.
    assert_eq!(mask.vertical_metrics(), inter.vertical_metrics());
}
