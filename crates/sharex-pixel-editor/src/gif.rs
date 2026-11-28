//! The GIF89a writer the Pixel editor exports with: `IndexedImage` and `AnimatedGifCreator` from
//! `ShareX.HelpersLib/GIF`, ported byte for byte. `sharex-tools` has the same writer for its GIF tools; both are checked
//! against the C# bytes, so they can become one shared writer later without changing a file.

use std::io::Write;

use anyhow::{Result, ensure};

use crate::argb;

/// `IndexedImage`: palette pixels ready for the GIF writer. The palette's colours are ARGB; an entry with alpha under
/// 128 is the transparent one unless a frame says otherwise.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IndexedImage {
    width: i32,
    height: i32,
    pixels: Vec<u8>,
    palette: Vec<u32>,
}

impl IndexedImage {
    /// The constructor's checks: a size of at least 1 each way, one index per pixel, and 1 to 256 colours.
    pub fn new(width: i32, height: i32, pixels: Vec<u8>, palette: Vec<u32>) -> Result<Self> {
        ensure!(width >= 1 && height >= 1, "an indexed image must have a size");
        ensure!(
            width.checked_mul(height).is_some_and(|n| pixels.len() == n as usize) && (1..=256).contains(&palette.len()),
            "invalid palette image dimensions or palette"
        );
        Ok(Self { width, height, pixels, palette })
    }

    pub fn width(&self) -> i32 {
        self.width
    }

    pub fn height(&self) -> i32 {
        self.height
    }

    pub fn pixels(&self) -> &[u8] {
        &self.pixels
    }

    pub fn palette(&self) -> &[u32] {
        &self.palette
    }

    /// `SaveGif`: a still GIF of this image, with its own palette.
    pub fn save_gif(&self, out: &mut impl Write) -> Result<()> {
        self.write_header(out, false)?;
        self.write_frame(out, 0, 0, 0, true, false, None)?;
        out.write_all(&[0x3B])?;
        Ok(())
    }

    /// `WriteHeader`: the signature and the logical screen, with this image's palette as the global one when asked.
    fn write_header(&self, out: &mut impl Write, write_palette: bool) -> Result<()> {
        self.validate_size()?;
        let bits = self.palette_bits();
        let mut header = b"GIF89a".to_vec();
        header.extend_from_slice(&(self.width as u16).to_le_bytes());
        header.extend_from_slice(&(self.height as u16).to_le_bytes());
        header.push(0x70 | if write_palette { 0x80 | (bits - 1) as u8 } else { 0 });
        header.extend_from_slice(&[0, 0]);
        if write_palette {
            self.write_palette(&mut header, bits);
        }
        out.write_all(&header)?;
        Ok(())
    }

    /// `WriteFrame`: the graphic control extension, the image descriptor, the palette unless the global one is used,
    /// and the LZW data in sub-blocks.
    #[allow(clippy::too_many_arguments)]
    fn write_frame(
        &self,
        out: &mut impl Write,
        delay: i32,
        left: i32,
        top: i32,
        restore_background: bool,
        use_global_palette: bool,
        transparent_index: Option<i32>,
    ) -> Result<()> {
        self.validate_size()?;
        ensure!(
            left >= 0 && top >= 0 && left <= i32::from(u16::MAX) - self.width && top <= i32::from(u16::MAX) - self.height,
            "GIF frame offsets must fit within 65535 pixels"
        );
        let transparent = transparent_index
            .unwrap_or_else(|| self.palette.iter().position(|&c| argb::a(c) < 128).map_or(-1, |i| i as i32));
        ensure!((-1..self.palette.len() as i32).contains(&transparent), "the transparent index is out of range");
        let bits = self.palette_bits();
        let mut frame = vec![0x21, 0xF9, 4];
        // Partial updates retain the composed canvas instead of clearing it before the next frame.
        frame.push((if restore_background { 8 } else { 4 }) | u8::from(transparent >= 0));
        frame.extend_from_slice(&((delay / 10).clamp(0, i32::from(u16::MAX)) as u16).to_le_bytes());
        frame.push(transparent.max(0) as u8);
        frame.push(0);
        frame.push(0x2C);
        frame.extend_from_slice(&(left as u16).to_le_bytes());
        frame.extend_from_slice(&(top as u16).to_le_bytes());
        frame.extend_from_slice(&(self.width as u16).to_le_bytes());
        frame.extend_from_slice(&(self.height as u16).to_le_bytes());
        frame.push(if use_global_palette { 0 } else { 0x80 | (bits - 1) as u8 });
        if !use_global_palette {
            self.write_palette(&mut frame, bits);
        }
        let minimum_code_size = bits.max(2);
        frame.push(minimum_code_size as u8);
        let data = compress(&self.pixels, minimum_code_size);
        for block in data.chunks(255) {
            frame.push(block.len() as u8);
            frame.extend_from_slice(block);
        }
        frame.push(0);
        out.write_all(&frame)?;
        Ok(())
    }

    fn palette_bits(&self) -> u32 {
        let mut bits = 1;
        while (1usize << bits) < self.palette.len() {
            bits += 1;
        }
        bits
    }

    /// The palette padded with black to a power of two.
    fn write_palette(&self, out: &mut Vec<u8>, bits: u32) {
        for index in 0..1usize << bits {
            let color = self.palette.get(index).copied().unwrap_or(0xFF00_0000);
            out.extend_from_slice(&[argb::r(color) as u8, argb::g(color) as u8, argb::b(color) as u8]);
        }
    }

    fn validate_size(&self) -> Result<()> {
        ensure!(
            self.width <= i32::from(u16::MAX) && self.height <= i32::from(u16::MAX),
            "GIF dimensions cannot exceed 65535 pixels"
        );
        Ok(())
    }
}

/// `Compress`: GIF LZW with little-endian bit packing and 12-bit codes at most. The dictionary is a direct lookup on
/// (prefix code, pixel); generation tags reset it without clearing it.
fn compress(pixels: &[u8], minimum_code_size: u32) -> Vec<u8> {
    struct Bits {
        output: Vec<u8>,
        buffer: u32,
        buffered: u32,
        size: u32,
    }
    impl Bits {
        fn write(&mut self, code: i32) {
            self.buffer |= (code as u32) << self.buffered;
            self.buffered += self.size;
            while self.buffered >= 8 {
                self.output.push(self.buffer as u8);
                self.buffer >>= 8;
                self.buffered -= 8;
            }
        }
    }
    let mut dictionary = vec![0i32; 1 << 20];
    let clear = 1i32 << minimum_code_size;
    let end = clear + 1;
    let mut next = end + 1;
    let mut bits = Bits { output: Vec::new(), buffer: 0, buffered: 0, size: minimum_code_size + 1 };
    let mut generation = 1i32 << 12;
    bits.write(clear);
    let mut prefix = i32::from(pixels[0]);
    for &pixel in &pixels[1..] {
        let key = ((prefix << 8) | i32::from(pixel)) as usize;
        let entry = dictionary[key];
        if (entry & !4095) == generation {
            prefix = entry & 4095;
            continue;
        }
        bits.write(prefix);
        if next < 4096 {
            dictionary[key] = generation | next;
            next += 1;
            // The decoder creates an entry one emitted code later than the encoder.
            if next > (1 << bits.size) && bits.size < 12 {
                bits.size += 1;
            }
        } else {
            bits.write(clear);
            generation += 1 << 12;
            next = end + 1;
            bits.size = minimum_code_size + 1;
        }
        prefix = i32::from(pixel);
    }
    bits.write(prefix);
    if next == (1 << bits.size) && bits.size < 12 {
        bits.size += 1;
    }
    bits.write(end);
    if bits.buffered > 0 {
        bits.output.push(bits.buffer as u8);
    }
    bits.output
}

/// `AnimatedGifCreator`: a GIF written one frame at a time. The header (and the loop extension when it loops) goes out
/// with the first frame, and [`AnimatedGif::finish`] ends the file; with no frame nothing is written.
pub struct AnimatedGif<W: Write> {
    out: W,
    repeat: i32,
    looping: bool,
    /// Store the first frame's palette globally and reuse it for matching frames.
    pub use_global_palette: bool,
    global_palette: Option<Vec<u32>>,
    started: bool,
    frame_count: usize,
}

impl<W: Write> AnimatedGif<W> {
    /// `repeat` is how many times the animation repeats when it loops; 0 loops forever.
    pub fn new(out: W, repeat: i32, looping: bool) -> Self {
        Self { out, repeat, looping, use_global_palette: false, global_palette: None, started: false, frame_count: 0 }
    }

    pub fn frame_count(&self) -> usize {
        self.frame_count
    }

    /// `AddFrame`: `delay` in milliseconds, at an offset; `restore_background` clears the frame's area before the
    /// next one, and `transparent_index` overrides the palette's own transparent entry.
    pub fn add_frame(
        &mut self,
        image: &IndexedImage,
        delay: i32,
        left: i32,
        top: i32,
        restore_background: bool,
        transparent_index: Option<i32>,
    ) -> Result<()> {
        if !self.started {
            self.global_palette = self.use_global_palette.then(|| image.palette.clone());
            image.write_header(&mut self.out, self.use_global_palette)?;
            if self.looping {
                self.out.write_all(&application_extension(self.repeat))?;
            }
            self.started = true;
        }
        let global = self.matches_global_palette(&image.palette);
        image.write_frame(&mut self.out, delay, left, top, restore_background, global, transparent_index)?;
        self.frame_count += 1;
        Ok(())
    }

    fn matches_global_palette(&self, palette: &[u32]) -> bool {
        self.global_palette.as_deref().is_some_and(|global| {
            global.len() == palette.len() && global.iter().zip(palette).all(|(a, b)| a & 0xFF_FFFF == b & 0xFF_FFFF)
        })
    }

    /// Writes the trailer after the last frame and hands the writer back.
    pub fn finish(mut self) -> Result<W> {
        if self.started {
            self.out.write_all(&[0x3B])?;
        }
        self.out.flush()?;
        Ok(self.out)
    }
}

/// `CreateApplicationExtensionBlock`: the NETSCAPE2.0 loop extension with `repeat` repetitions, 0 for endless.
fn application_extension(repeat: i32) -> [u8; 19] {
    let mut block = [0u8; 19];
    block[..3].copy_from_slice(&[0x21, 0xFF, 0x0B]);
    block[3..14].copy_from_slice(b"NETSCAPE2.0");
    block[14] = 0x03;
    block[15] = 0x01;
    block[16] = (repeat % 0x100) as u8;
    block[17] = (repeat / 0x100) as u8;
    block
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_still_gif_decodes_to_its_pixels() {
        // Enough pixels for the dictionary to fill and clear (4096 codes), with a transparent entry.
        let palette = vec![0, 0xFFFF_0000, 0xFF00_FF00, 0xFF00_00FF, 0xFF80_8080];
        let pixels: Vec<u8> = (0..300 * 200).map(|i: usize| ((i * 7 + i / 300 + i / 977) % 5) as u8).collect();
        let image = IndexedImage::new(300, 200, pixels.clone(), palette.clone()).unwrap();
        let mut gif = Vec::new();
        image.save_gif(&mut gif).unwrap();
        let decoded = image::load_from_memory_with_format(&gif, image::ImageFormat::Gif).unwrap().to_rgba8();
        for (i, (&index, pixel)) in pixels.iter().zip(decoded.pixels()).enumerate() {
            let color = palette[usize::from(index)];
            let expected = if index == 0 { [0, 0, 0, 0] } else { [argb::r(color) as u8, argb::g(color) as u8, argb::b(color) as u8, 255] };
            assert_eq!(pixel.0, expected, "pixel {i}");
        }
    }
}
