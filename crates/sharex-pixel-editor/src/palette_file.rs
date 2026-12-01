//! Palette files (`Palettes.Load` and `Palettes.Save` in `Core/Palettes.cs`): GIMP (`.gpl`), JASC (`.pal`), hex lists
//! (`.hex`, `.txt`) and the colours of an image.

use std::fmt::Write as _;
use std::path::Path;

use anyhow::Result;

use crate::argb;
use crate::buffer::PixelBuffer;
use crate::codec;
use crate::palettes;

/// The extensions the palette dialogs offer.
pub const FILE_EXTENSIONS: [&str; 7] = [".gpl", ".hex", ".pal", ".txt", ".png", ".gif", ".bmp"];

fn extension(path: &Path) -> String {
    path.extension().map(|e| format!(".{}", e.to_string_lossy().to_lowercase())).unwrap_or_default()
}

/// `int.TryParse` on a whole token: an optional sign and decimal digits.
fn parse_int(token: &str) -> Option<i32> {
    token.parse::<i32>().ok()
}

/// Text as `File.ReadAllLines` decodes it: UTF-8 unless a byte order mark says UTF-16 or UTF-32 (either byte order).
fn decode_text(bytes: &[u8]) -> String {
    let units = |data: &[u8], width: usize, big: bool| -> Vec<u32> {
        data.chunks_exact(width)
            .map(|c| if width == 2 { u32::from(if big { u16::from_be_bytes([c[0], c[1]]) } else { u16::from_le_bytes([c[0], c[1]]) }) } else if big { u32::from_be_bytes([c[0], c[1], c[2], c[3]]) } else { u32::from_le_bytes([c[0], c[1], c[2], c[3]]) })
            .collect()
    };
    if let Some(rest) = bytes.strip_prefix(b"\xFF\xFE\x00\x00") {
        return units(rest, 4, false).into_iter().map(|u| char::from_u32(u).unwrap_or('\u{FFFD}')).collect();
    }
    if let Some(rest) = bytes.strip_prefix(b"\x00\x00\xFE\xFF") {
        return units(rest, 4, true).into_iter().map(|u| char::from_u32(u).unwrap_or('\u{FFFD}')).collect();
    }
    if let Some(rest) = bytes.strip_prefix(b"\xFF\xFE") {
        let utf16: Vec<u16> = units(rest, 2, false).into_iter().map(|u| u as u16).collect();
        return String::from_utf16_lossy(&utf16);
    }
    if let Some(rest) = bytes.strip_prefix(b"\xFE\xFF") {
        let utf16: Vec<u16> = units(rest, 2, true).into_iter().map(|u| u as u16).collect();
        return String::from_utf16_lossy(&utf16);
    }
    String::from_utf8_lossy(bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes)).into_owned()
}

/// `File.ReadAllLines`: decoded as [`decode_text`] does, lines split at `\r\n`, `\n` or `\r`.
fn read_lines(bytes: &[u8]) -> Vec<String> {
    let text = decode_text(bytes);
    let mut lines = Vec::new();
    let mut current = String::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\r' => {
                if chars.peek() == Some(&'\n') {
                    chars.next();
                }
                lines.push(std::mem::take(&mut current));
            }
            '\n' => lines.push(std::mem::take(&mut current)),
            _ => current.push(c),
        }
    }
    if !current.is_empty() {
        lines.push(current);
    }
    lines
}

/// Reads a GIMP, JASC or hex list palette, or the colours of an image (reduced to 256). An error when the file has no
/// colours or cannot be read.
pub fn load(path: &Path) -> Result<Vec<u32>> {
    let extension = extension(path);
    // An image goes through `SKBitmap.Decode(path)`, which gives nothing for a file it can't read; a text palette
    // through `File.ReadAllLines`, which throws the file system's exception.
    let bytes = std::fs::read(path).map_err(|e| if is_image(&extension) { crate::net_errors::invalid_data() } else { crate::net_errors::io_error(&e, path) })?;
    load_bytes(&extension, &bytes)
}

/// The extensions `Palettes.Load` reads as images.
fn is_image(extension: &str) -> bool {
    matches!(extension, ".png" | ".gif" | ".bmp" | ".jpg" | ".jpeg" | ".webp")
}

/// [`load`] on a file's contents, with the file's extension (lower case, with the dot) choosing how to read it.
pub fn load_bytes(extension: &str, bytes: &[u8]) -> Result<Vec<u32>> {
    if is_image(extension) {
        // `SKBitmap.Decode(path) ?? throw new InvalidDataException()`.
        let buffer = codec::decode(bytes).map_err(|_| crate::net_errors::invalid_data())?;
        return Ok(palettes::from_image(&buffer, 256));
    }
    let lines = read_lines(bytes);
    let first = lines.first().map(|l| l.trim()).unwrap_or("");
    let jasc = first.eq_ignore_ascii_case("JASC-PAL");
    let gimp = first.get(..12).is_some_and(|s| s.eq_ignore_ascii_case("GIMP Palette"));
    let mut colors = Vec::new();
    for (i, raw) in lines.iter().enumerate() {
        let line = raw.trim();
        if line.is_empty() || (line.starts_with('#') && (gimp || jasc)) || line.starts_with(';') {
            continue;
        }
        if jasc || gimp {
            if jasc && i < 3 {
                continue;
            }
            let parts: Vec<&str> = line.split([' ', '\t']).filter(|p| !p.is_empty()).collect();
            if parts.len() >= 3
                && let (Some(r), Some(g), Some(b)) = (parse_int(parts[0]), parse_int(parts[1]), parse_int(parts[2]))
            {
                let a = if jasc && parts.len() >= 4 { parse_int(parts[3]).unwrap_or(255) } else { 255 };
                colors.push(argb::make(a, r, g, b));
            }
            continue;
        }
        // Hex lists: one colour per line, optionally prefixed with # or 0x, sometimes several per line.
        for token in line.split([' ', '\t', ',']).filter(|t| !t.is_empty()) {
            let hex = if token.get(..2).is_some_and(|s| s.eq_ignore_ascii_case("0x")) { &token[2..] } else { token };
            if let Some(color) = argb::try_parse_hex(hex) {
                colors.push(color);
            }
        }
    }
    if colors.is_empty() {
        return Err(crate::net_errors::invalid_data());
    }
    Ok(colors)
}

/// Writes a palette as GIMP (`.gpl`), JASC (`.pal`), a PNG strip (`.png`) or a hex list (anything else). Text files
/// drop alpha, as C# writes them.
pub fn save(path: &Path, colors: &[u32], name: &str) -> Result<()> {
    let bytes = save_bytes(&extension(path), colors, name)?;
    // `File.WriteAllText` / `File.WriteAllBytes`: the file system's exception.
    std::fs::write(path, bytes).map_err(|e| crate::net_errors::io_error(&e, path))
}

/// [`save`]'s file contents for an extension (lower case, with the dot).
pub fn save_bytes(extension: &str, colors: &[u32], name: &str) -> Result<Vec<u8>> {
    let mut text = String::new();
    match extension {
        ".gpl" => {
            text.push_str("GIMP Palette\n");
            let _ = write!(text, "Name: {name}\nColumns: 8\n#\n");
            for &c in colors {
                let _ = writeln!(text, "{:>3} {:>3} {:>3}\t#{}", argb::r(c), argb::g(c), argb::b(c), argb::to_hex(argb::opaque(c)));
            }
        }
        ".pal" => {
            let _ = write!(text, "JASC-PAL\r\n0100\r\n{}\r\n", colors.len());
            for &c in colors {
                let _ = write!(text, "{} {} {}\r\n", argb::r(c), argb::g(c), argb::b(c));
            }
        }
        ".png" => {
            let mut strip = PixelBuffer::new(colors.len() as i32, 1);
            for (p, &c) in strip.pixels_mut().iter_mut().zip(colors) {
                *p = c;
            }
            return codec::encode_png(&strip);
        }
        _ => {
            for &c in colors {
                text.push_str(&argb::to_hex(argb::opaque(c)).to_lowercase());
                text.push('\n');
            }
        }
    }
    Ok(text.into_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::net_errors::INVALID_DATA;

    #[test]
    fn palettes_that_cant_be_read_read_as_csharps_exceptions() {
        let message = |r: Result<Vec<u32>>| r.err().map(|e| format!("{e:#}"));
        // No colours in a text palette, or an image palette that isn't an image: `InvalidDataException`.
        assert_eq!(message(load_bytes(".gpl", b"this is not a palette\n")), Some(INVALID_DATA.to_owned()));
        assert_eq!(message(load_bytes(".pal", b"JASC-PAL\n0100\nlots\n")), Some(INVALID_DATA.to_owned()));
        assert_eq!(message(load_bytes(".png", b"this is not an image")), Some(INVALID_DATA.to_owned()));
        // A text palette that isn't there: `File.ReadAllLines`' exception; an image one: no codec.
        let dir = std::env::temp_dir();
        let missing = dir.join(format!("px-missing-{}.gpl", std::process::id()));
        assert_eq!(message(load(&missing)), Some(format!("Could not find file '{}'.", missing.display())));
        assert_eq!(message(load(&missing.with_extension("png"))), Some(INVALID_DATA.to_owned()));
        // Writing into a folder that isn't there: `File.WriteAllText`' exception.
        let nowhere = dir.join(format!("px-no-folder-{}", std::process::id())).join("p.gpl");
        let e = save(&nowhere, &[0xFF00_0000], "p").unwrap_err();
        assert_eq!(format!("{e:#}"), format!("Could not find a part of the path '{}'.", nowhere.display()));
        // A good one still loads.
        assert_eq!(load_bytes(".hex", b"ff8800\n0088ff\n").unwrap().len(), 2);
    }
}
