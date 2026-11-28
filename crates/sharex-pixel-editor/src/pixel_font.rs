//! Pixel text (`Core/PixelFont.cs`): a built-in 5x7 bitmap font for crisp text, and the last step of drawing text with
//! a system font.
//!
//! C# draws system fonts with SkiaSharp (`RenderSystem`). This crate has no font engine, so the window (PE-05) draws
//! the text's coverage with the platform's text system and hands it to [`finish_system_text`], which does what
//! `RenderSystem` does with Skia's coverage: makes it hard-edged unless antialiased, colours it and crops it.

use std::sync::LazyLock;

use crate::argb;
use crate::buffer::PixelBuffer;

pub const BUILT_IN_NAME: &str = "Pixel 5\u{d7}7";

pub const BUILT_IN_MONO_NAME: &str = "Pixel 5\u{d7}7 Mono";

// ASCII 32..126, five columns per glyph, bit 0 is the top row.
const DATA: [&str; 12] = [
    "000000000000005F00000007000700147F147F14242A7F2A12231308646236495522500005030000",
    "001C2241000041221C0014083E081408083E08080050300000080808080800606000002010080402",
    "3E5149453E00427F400042615149462141454B311814127F1027454545393C4A4949300171090503",
    "3649494936064949291E003636000000563600000814224100141414141400412214080201510906",
    "324979413E7E1111117E7F494949363E414141227F4141221C7F494949417F090909013E4149497A",
    "7F0808087F00417F41002040413F017F081422417F404040407F020C027F7F0408107F3E4141413E",
    "7F090909063E4151215E7F09192946464949493101017F01013F4040403F1F2040201F3F4038403F",
    "631408146307087008076151494543007F41410002040810200041417F0004020102044040404040",
    "000102040020545454787F484444383844444420384444487F3854545418087E0901020C5252523E",
    "7F0804047800447D40002040443D007F1028440000417F40007C041804787C080404783844444438",
    "7C14141408081414187C7C080404084854545420043F4440203C4040207C1C2040201C3C4030403C",
    "44281028440C5050503C4464544C44000836410000007F000000413608000804081008",
];

static COLUMNS: LazyLock<Vec<u8>> = LazyLock::new(|| {
    let data: String = DATA.concat();
    (0..data.len() / 2).map(|i| u8::from_str_radix(&data[i * 2..i * 2 + 2], 16).expect("glyph column")).collect()
});

pub fn is_built_in(font: &str) -> bool {
    font == BUILT_IN_NAME || font == BUILT_IN_MONO_NAME
}

/// Draws text with the built-in font at a whole-number scale (1..32). Glyphs are packed proportionally unless
/// `monospace`; characters outside printable ASCII draw as `?` (each UTF-16 unit, as C#). `None` when nothing is drawn.
pub fn render_built_in(text: &str, color: u32, scale: i32, monospace: bool) -> Option<PixelBuffer> {
    let scale = scale.clamp(1, 32);
    let text = text.replace('\r', "");
    let mut rows: Vec<Vec<(i32, u8)>> = Vec::new();
    let mut width = 0;
    for line in text.split('\n') {
        let mut columns = Vec::new();
        let mut x = 0;
        for raw in line.encode_utf16() {
            let c = if (0x20..=0x7E).contains(&raw) { raw } else { u16::from(b'?') };
            let glyph = (c as usize - 32) * 5;
            let (mut first, mut last) = (0, 4);
            if !monospace {
                while first < 4 && COLUMNS[glyph + first] == 0 {
                    first += 1;
                }
                while last > first && COLUMNS[glyph + last] == 0 {
                    last -= 1;
                }
                if c == u16::from(b' ') {
                    (first, last) = (0, 1);
                }
            }
            for i in first..=last {
                columns.push((x, COLUMNS[glyph + i]));
                x += 1;
            }
            x += 1;
        }
        width = width.max(x - 1);
        rows.push(columns);
    }
    if width <= 0 {
        return None;
    }
    let mut buffer = PixelBuffer::new(width * scale, (rows.len() as i32 * 9 - 2) * scale);
    for (r, columns) in rows.iter().enumerate() {
        for &(x, column) in columns {
            for bit in 0..7 {
                if column & (1 << bit) == 0 {
                    continue;
                }
                for sy in 0..scale {
                    for sx in 0..scale {
                        buffer.set(x * scale + sx, (r as i32 * 9 + bit) * scale + sy, color);
                    }
                }
            }
        }
    }
    if buffer.is_empty() { None } else { Some(buffer) }
}

/// The end of `RenderSystem`: turns drawn text (white or any colour, its alpha the coverage) into the text colour,
/// hard-edged at alpha 128 unless `antialias`, cropped to the drawn pixels. `None` when nothing is drawn.
pub fn finish_system_text(coverage: &PixelBuffer, antialias: bool, color: u32) -> Option<PixelBuffer> {
    let mut result = coverage.clone();
    for p in result.pixels_mut() {
        let mut alpha = argb::a(*p);
        if !antialias {
            alpha = if alpha >= 128 { 255 } else { 0 };
        }
        *p = if alpha == 0 { 0 } else { argb::with_alpha(color, alpha * argb::a(color) / 255) };
    }
    result.content_bounds().map(|bounds| result.crop(bounds))
}
