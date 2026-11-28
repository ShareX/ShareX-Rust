//! Lossless BGRA frame cache + post-capture adaptive GIF encoder (`GifWriter.cs`).
//!
//! During capture, [`GifWriter::try_write_bgra`] copies raw BGRA rows into a bounded
//! queue drained by a background caching thread so zero quantization runs on the capture
//! loop. After capture stops, [`GifWriter::finish`] reads the cache twice, as the C# writer
//! does: once to build one adaptive palette for the whole recording ([`quantizer`]), then to
//! map each frame to it, skip frames whose indices did not change (their time goes to the
//! previous frame), and write only the changed rectangle, with unchanged pixels transparent
//! and the canvas kept between frames. Delays are cumulative centiseconds (>= 10 ms), and
//! progress is reported `0..=100` (20% analysis, 80% encoding) with abort support.

mod quantizer;

use crate::VideoEncoderInfo;
use quantizer::AdaptiveGifQuantizer;
use anyhow::{Context, Result, bail};
use std::borrow::Cow;
use std::fs::{File, OpenOptions};
use std::io::{BufReader, BufWriter, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, SyncSender, TrySendError};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};

const NS_PER_CENTISECOND: i64 = 10_000_000;

struct CachedFrame {
    pixels: Vec<u8>,
    timestamp_ns: i64,
}

struct TempCachePath {
    path: PathBuf,
}

impl Drop for TempCachePath {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

struct CacheThreadOutput {
    file: File,
    frame_count: u64,
}

/// Captures lossless BGRA frames to a temporary delete-on-close disk cache, then encodes
/// an adaptive looping GIF when [`GifWriter::finish`] is called.
pub struct GifWriter {
    output_path: PathBuf,
    width: u32,
    height: u32,
    frame_bytes: usize,
    sender: Option<SyncSender<CachedFrame>>,
    pool: Arc<Mutex<Vec<Vec<u8>>>>,
    cache_failed: Arc<AtomicBool>,
    worker: Option<JoinHandle<Result<CacheThreadOutput>>>,
    _temp_guard: TempCachePath,
}

impl GifWriter {
    pub fn encoder_info() -> VideoEncoderInfo {
        VideoEncoderInfo {
            name: "ShareX adaptive GIF encoder".into(),
            is_hardware_accelerated: false,
            is_gpu_surface_aware: false,
        }
    }

    pub fn new(output_path: impl Into<PathBuf>, width: u32, height: u32) -> Result<Self> {
        let output_path = output_path.into();
        if width == 0 || height == 0 {
            bail!("GIF dimensions must be non-zero.");
        }
        if width > u16::MAX as u32 || height > u16::MAX as u32 {
            bail!("GIF dimensions exceed 65535 x 65535.");
        }
        let frame_bytes = (width as usize)
            .checked_mul(height as usize)
            .and_then(|n| n.checked_mul(4))
            .context("GIF frame byte size overflow")?;
        let queue_capacity = (64 * 1024 * 1024 / frame_bytes).clamp(1, 8);

        if let Some(parent) = output_path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent)
                .with_context(|| format!("creating GIF output directory {}", parent.display()))?;
        }
        let cache_path = temp_cache_path(&output_path);
        let cache_file = OpenOptions::new()
            .create_new(true)
            .read(true)
            .write(true)
            .open(&cache_path)
            .with_context(|| format!("creating GIF frame cache {}", cache_path.display()))?;
        let temp_guard = TempCachePath { path: cache_path };

        let (sender, receiver) = mpsc::sync_channel::<CachedFrame>(queue_capacity);
        let pool: Arc<Mutex<Vec<Vec<u8>>>> = Arc::new(Mutex::new(Vec::with_capacity(queue_capacity)));
        let cache_failed = Arc::new(AtomicBool::new(false));

        let worker_pool = Arc::clone(&pool);
        let worker_failed = Arc::clone(&cache_failed);
        let worker = thread::Builder::new()
            .name("sharex-gif-cache".into())
            .spawn(move || -> Result<CacheThreadOutput> {
                let res = run_cache_writer(cache_file, receiver, &worker_pool, queue_capacity);
                if res.is_err() {
                    worker_failed.store(true, Ordering::Release);
                }
                res
            })
            .context("spawning GIF frame cache thread")?;

        Ok(Self {
            output_path,
            width,
            height,
            frame_bytes,
            sender: Some(sender),
            pool,
            cache_failed,
            worker: Some(worker),
            _temp_guard: temp_guard,
        })
    }

    /// Enqueues a BGRA frame with row `stride` bytes at `timestamp_ns`.
    /// Returns `Ok(false)` when the bounded queue is full (caller counts a dropped frame).
    pub fn try_write_bgra(&self, bgra: &[u8], stride: usize, timestamp_ns: i64) -> Result<bool> {
        if self.cache_failed.load(Ordering::Acquire) {
            bail!("GIF frame caching failed.");
        }
        let row_bytes = (self.width as usize) * 4;
        if stride < row_bytes {
            bail!("BGRA stride ({stride}) is smaller than row width ({row_bytes}).");
        }
        let required = stride
            .checked_mul((self.height as usize).saturating_sub(1))
            .and_then(|n| n.checked_add(row_bytes))
            .context("BGRA slice size overflow")?;
        if bgra.len() < required {
            bail!("BGRA buffer too small: got {}, need at least {required}.", bgra.len());
        }
        let Some(sender) = &self.sender else {
            bail!("GIF writer has already finished.");
        };

        let mut pixels = self
            .pool
            .lock()
            .unwrap()
            .pop()
            .unwrap_or_else(|| vec![0u8; self.frame_bytes]);
        if pixels.len() != self.frame_bytes {
            pixels.resize(self.frame_bytes, 0);
        }
        if stride == row_bytes {
            pixels.copy_from_slice(&bgra[..self.frame_bytes]);
        } else {
            for y in 0..self.height as usize {
                let src_off = y * stride;
                let dst_off = y * row_bytes;
                pixels[dst_off..dst_off + row_bytes]
                    .copy_from_slice(&bgra[src_off..src_off + row_bytes]);
            }
        }

        match sender.try_send(CachedFrame { pixels, timestamp_ns }) {
            Ok(()) => Ok(true),
            Err(TrySendError::Full(frame)) => {
                self.return_buffer(frame.pixels);
                Ok(false)
            }
            Err(TrySendError::Disconnected(frame)) => {
                self.return_buffer(frame.pixels);
                bail!("GIF frame cache thread terminated unexpectedly.");
            }
        }
    }

    fn return_buffer(&self, buf: Vec<u8>) {
        let mut pool = self.pool.lock().unwrap();
        if pool.len() < 8 {
            pool.push(buf);
        }
    }

    /// Stops caching and encodes all captured frames into the output GIF file.
    /// Reports progress in `0..=100` and aborts promptly (removing partial output and cache)
    /// whenever `aborted()` returns `true`.
    pub fn finish(
        mut self,
        duration_ns: i64,
        mut progress: impl FnMut(u8),
        aborted: impl Fn() -> bool,
    ) -> Result<()> {
        // Close channel so cache worker flushes and exits.
        self.sender.take();

        let worker_result = match self.worker.take() {
            Some(handle) => handle
                .join()
                .map_err(|_| anyhow::anyhow!("GIF cache thread panicked"))?,
            None => bail!("GIF writer already finalized."),
        };

        if aborted() {
            let _ = std::fs::remove_file(&self.output_path);
            bail!("GIF recording aborted.");
        }

        let CacheThreadOutput { mut file, frame_count } = worker_result?;
        if frame_count == 0 {
            let _ = std::fs::remove_file(&self.output_path);
            bail!("No video frames were captured for GIF encoding.");
        }

        let mut last_progress: u8 = 0;
        progress(0);
        let mut report = |pct: u8| {
            let pct = pct.min(100);
            if pct != last_progress {
                last_progress = pct;
                progress(pct);
            }
        };

        let encode_result = (|| -> Result<()> {
            let (width, height) = (self.width as usize, self.height as usize);
            let mut bgra = vec![0u8; self.frame_bytes];

            // Analyze the lossless cache once to build a stable palette for the whole recording.
            file.seek(SeekFrom::Start(0))?;
            let mut reader = BufReader::with_capacity(256 * 1024, &mut file);
            let mut quantizer = AdaptiveGifQuantizer::new();
            for index in 0..frame_count {
                if aborted() {
                    bail!("GIF encoding aborted.");
                }
                read_cached_frame(&mut reader, &mut bgra)?;
                quantizer.add_frame(&bgra, width, height);
                report(((index + 1) * 20 / frame_count) as u8);
            }
            drop(reader);
            let mut mapper = quantizer.build();

            file.seek(SeekFrom::Start(0))?;
            let mut reader = BufReader::with_capacity(256 * 1024, &mut file);
            let out_file = File::create(&self.output_path)
                .with_context(|| format!("creating GIF output {}", self.output_path.display()))?;
            let mut encoder = gif::Encoder::new(
                BufWriter::with_capacity(256 * 1024, out_file),
                self.width as u16,
                self.height as u16,
                &mapper.palette_rgb(),
            )?;
            encoder.set_repeat(gif::Repeat::Infinite)?;

            let pixel_count = width * height;
            let mut image = vec![0u8; pixel_count];
            let mut previous: Option<Vec<u8>> = None;
            let mut pending: Option<PatchFrame> = None;
            let mut written_cs: i64 = 0;
            for index in 0..frame_count {
                if aborted() {
                    bail!("GIF encoding aborted.");
                }
                let timestamp_ns = read_cached_frame(&mut reader, &mut bgra)?;
                mapper.quantize(&bgra, width, height, &mut image);
                // Shared palette indices identify all changed pixels, including restored background.
                // Skip duplicate frames and encode the rectangle containing the changes.
                let bounds = match &previous {
                    None => Some(Rect { x: 0, y: 0, width, height }),
                    Some(prev) => changed_bounds(prev, &image, width),
                };
                if let Some(bounds) = bounds {
                    if let Some(frame) = pending.take() {
                        write_patch(&mut encoder, &frame, timestamp_ns, &mut written_cs)?;
                    }
                    pending = Some(crop_frame(&image, previous.as_deref(), width, bounds, mapper.palette_len()));
                }
                match &mut previous {
                    Some(prev) => std::mem::swap(prev, &mut image),
                    None => previous = Some(std::mem::replace(&mut image, vec![0u8; pixel_count])),
                }
                if index + 1 < frame_count {
                    report((20 + (index + 1) * 80 / frame_count) as u8);
                }
            }

            if aborted() {
                bail!("GIF encoding aborted.");
            }
            if let Some(frame) = pending.take() {
                write_patch(&mut encoder, &frame, duration_ns, &mut written_cs)?;
            }
            encoder.into_inner()?.flush()?;
            if aborted() {
                bail!("GIF encoding aborted.");
            }
            report(100);
            Ok(())
        })();

        if encode_result.is_err() {
            let _ = std::fs::remove_file(&self.output_path);
        }
        encode_result
    }
}

impl Drop for GifWriter {
    fn drop(&mut self) {
        self.sender.take();
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
        // `_temp_guard` removes the temp cache file right after `worker` closes its `File`.
    }
}

fn temp_cache_path(output_path: &Path) -> PathBuf {
    let dir = output_path.parent().unwrap_or_else(|| Path::new("."));
    let name = output_path
        .file_name()
        .map(|n| n.to_string_lossy())
        .unwrap_or_else(|| "recording.gif".into());
    dir.join(format!(".{name}.{}.frames", uuid::Uuid::new_v4().simple()))
}

fn run_cache_writer(
    file: File,
    receiver: mpsc::Receiver<CachedFrame>,
    pool: &Mutex<Vec<Vec<u8>>>,
    pool_limit: usize,
) -> Result<CacheThreadOutput> {
    let mut writer = BufWriter::with_capacity(512 * 1024, file);
    let mut encoded = Vec::new();
    let mut frame_count: u64 = 0;

    for frame in receiver {
        encoded.clear();
        rle_encode_pixels(&frame.pixels, &mut encoded);
        writer.write_all(&frame.timestamp_ns.to_le_bytes())?;
        writer.write_all(&(encoded.len() as u64).to_le_bytes())?;
        writer.write_all(&encoded)?;
        frame_count += 1;

        let mut guard = pool.lock().unwrap();
        if guard.len() < pool_limit {
            guard.push(frame.pixels);
        }
    }

    writer.flush()?;
    let file = writer.into_inner().map_err(|e| e.into_error())?;
    Ok(CacheThreadOutput { file, frame_count })
}

fn read_cached_frame<R: Read>(reader: &mut R, dst: &mut [u8]) -> Result<i64> {
    let mut header = [0u8; 16];
    reader.read_exact(&mut header)?;
    let timestamp_ns = i64::from_le_bytes(header[0..8].try_into().unwrap());
    let compressed_len = u64::from_le_bytes(header[8..16].try_into().unwrap()) as usize;
    let mut compressed = vec![0u8; compressed_len];
    reader.read_exact(&mut compressed)?;
    rle_decode_pixels(&compressed, dst)?;
    Ok(timestamp_ns)
}

/// Fast lossless 32-bit pixel PackBits-style RLE:
/// - Control byte `0x80..=0xFF`: repeat next 4-byte pixel `(b & 0x7F) + 1` times.
/// - Control byte `0x00..=0x7F`: copy next `(b + 1)` literal 4-byte pixels.
fn rle_encode_pixels(src: &[u8], out: &mut Vec<u8>) {
    debug_assert_eq!(src.len() % 4, 0);
    let (pixels, _) = src.as_chunks::<4>();
    let count = pixels.len();
    let mut i = 0;
    while i < count {
        let p = &pixels[i];
        let mut run = 1;
        while i + run < count && run < 128 && &pixels[i + run] == p {
            run += 1;
        }
        if run >= 2 {
            out.push(0x80 | ((run - 1) as u8));
            out.extend_from_slice(p);
            i += run;
        } else {
            let start = i;
            let mut lit = 1;
            i += 1;
            while i < count && lit < 128 {
                if i + 1 < count && pixels[i] == pixels[i + 1] {
                    break;
                }
                i += 1;
                lit += 1;
            }
            out.push((lit - 1) as u8);
            out.extend_from_slice(&src[start * 4..(start + lit) * 4]);
        }
    }
}

fn rle_decode_pixels(src: &[u8], dst: &mut [u8]) -> Result<()> {
    let mut si = 0;
    let mut di = 0;
    while si < src.len() {
        let ctrl = src[si];
        si += 1;
        let n = ((ctrl & 0x7F) as usize) + 1;
        if ctrl & 0x80 != 0 {
            if si + 4 > src.len() || di + n * 4 > dst.len() {
                bail!("Corrupted RLE frame cache (run overflow).");
            }
            let pixel = &src[si..si + 4];
            si += 4;
            for _ in 0..n {
                dst[di..di + 4].copy_from_slice(pixel);
                di += 4;
            }
        } else {
            let bytes = n * 4;
            if si + bytes > src.len() || di + bytes > dst.len() {
                bail!("Corrupted RLE frame cache (literal overflow).");
            }
            dst[di..di + bytes].copy_from_slice(&src[si..si + bytes]);
            si += bytes;
            di += bytes;
        }
    }
    if di != dst.len() {
        bail!("Corrupted RLE frame cache: decoded {di} bytes, expected {}.", dst.len());
    }
    Ok(())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Rect {
    x: usize,
    y: usize,
    width: usize,
    height: usize,
}

/// A frame's changed rectangle in palette indices, with the index that marks unchanged pixels.
struct PatchFrame {
    bounds: Rect,
    pixels: Vec<u8>,
    transparent: Option<u8>,
}

/// The rectangle containing every index that differs from `previous` (`GetChangedBounds`).
fn changed_bounds(previous: &[u8], image: &[u8], width: usize) -> Option<Rect> {
    let (mut left, mut top, mut right, mut bottom) = (width, usize::MAX, 0usize, None::<usize>);
    for (y, (current, before)) in image.chunks_exact(width).zip(previous.chunks_exact(width)).enumerate() {
        let Some(first) = current.iter().zip(before).position(|(a, b)| a != b) else {
            continue;
        };
        // Only search for a new right edge when pixels beyond the known edge differ.
        let edge = if bottom.is_some() { right + 1 } else { 0 };
        if current[edge..] != before[edge..] {
            let mut last = width - 1;
            while last > first && current[last] == before[last] {
                last -= 1;
            }
            right = last;
        }
        left = left.min(first);
        top = top.min(y);
        bottom = Some(y);
    }
    bottom.map(|bottom| Rect { x: left, y: top, width: right + 1 - left, height: bottom + 1 - top })
}

/// Crops `image` to `bounds`; pixels equal to `previous` become a borrowed transparent index (`CropFrame`).
fn crop_frame(image: &[u8], previous: Option<&[u8]>, width: usize, bounds: Rect, palette_len: usize) -> PatchFrame {
    let rows = bounds.y..bounds.y + bounds.height;
    let span = |y: usize| y * width + bounds.x..y * width + bounds.x + bounds.width;
    let mut transparent = None;
    if let Some(previous) = previous {
        let mut used = [false; 256];
        let mut used_count = 0usize;
        let mut has_unchanged = false;
        for y in rows.clone() {
            if used_count >= palette_len {
                break;
            }
            for (&color, &before) in image[span(y)].iter().zip(&previous[span(y)]) {
                if color == before {
                    has_unchanged = true;
                } else if !used[color as usize] {
                    used[color as usize] = true;
                    used_count += 1;
                }
            }
        }
        // Transparency is per frame. Borrow a palette index unused by changed pixels;
        // never remove a color or make pixels restoring old content transparent.
        if has_unchanged && used_count < palette_len {
            transparent = (0..palette_len).find(|&c| !used[c]).map(|c| c as u8);
        }
    }
    let mut pixels = Vec::with_capacity(bounds.width * bounds.height);
    for y in rows {
        match (transparent, previous) {
            (Some(t), Some(previous)) => pixels.extend(
                image[span(y)].iter().zip(&previous[span(y)]).map(|(&c, &b)| if c == b { t } else { c }),
            ),
            _ => pixels.extend_from_slice(&image[span(y)]),
        }
    }
    PatchFrame { bounds, pixels, transparent }
}

/// Writes `frame` until `until_ns`, keeping the composed canvas for the next partial frame (`WriteFrame`).
fn write_patch<W: Write>(
    encoder: &mut gif::Encoder<W>,
    frame: &PatchFrame,
    until_ns: i64,
    written_cs: &mut i64,
) -> Result<()> {
    // Round cumulative timestamps to avoid drift at rates such as 15 FPS, enforcing >= 10 ms.
    let target_cs = (until_ns.saturating_add(NS_PER_CENTISECOND / 2)) / NS_PER_CENTISECOND;
    let end_cs = (*written_cs + 1).max(target_cs);
    while *written_cs < end_cs {
        let delay_cs = (end_cs - *written_cs).min(u16::MAX as i64);
        let gif_frame = gif::Frame {
            delay: delay_cs as u16,
            dispose: gif::DisposalMethod::Keep,
            transparent: frame.transparent,
            left: frame.bounds.x as u16,
            top: frame.bounds.y as u16,
            width: frame.bounds.width as u16,
            height: frame.bounds.height as u16,
            buffer: Cow::Borrowed(&frame.pixels),
            ..gif::Frame::default()
        };
        encoder.write_frame(&gif_frame)?;
        *written_cs += delay_cs;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::AnimationDecoder;
    use image::codecs::gif::GifDecoder;

    fn solid_bgra(width: u32, height: u32, stride: usize, b: u8, g: u8, r: u8, a: u8) -> Vec<u8> {
        let mut buf = vec![0xAAu8; stride * height as usize];
        for y in 0..height as usize {
            for x in 0..width as usize {
                let off = y * stride + x * 4;
                buf[off] = b;
                buf[off + 1] = g;
                buf[off + 2] = r;
                buf[off + 3] = a;
            }
        }
        buf
    }

    #[test]
    fn encodes_variable_delays_deduplicates_and_reports_progress() {
        let dir = std::env::temp_dir().join(format!("sharex-gif-test-{}", uuid::Uuid::new_v4()));
        let output = dir.join("recorded.gif");
        let w = 16;
        let h = 12;
        // Include stride padding (72 bytes vs 64 bytes per row).
        let stride = (w as usize) * 4 + 8;

        let writer = GifWriter::new(&output, w, h).unwrap();
        let red = solid_bgra(w, h, stride, 0, 0, 255, 0); // alpha=0 must become opaque 255
        let green = solid_bgra(w, h, stride, 0, 255, 0, 128);
        let blue = solid_bgra(w, h, stride, 255, 0, 0, 255);

        // Frame 0: red at 0 ms
        assert!(writer.try_write_bgra(&red, stride, 0).unwrap());
        // Frame 1: duplicate red at 50 ms (should collapse into Frame 0)
        assert!(writer.try_write_bgra(&red, stride, 50_000_000).unwrap());
        // Frame 2: green at 120 ms (gives red 120 ms = 12 cs)
        assert!(writer.try_write_bgra(&green, stride, 120_000_000).unwrap());
        // Frame 3: blue at 122 ms (2 ms gap -> clamped to >= 10 ms minimum GIF delay!)
        assert!(writer.try_write_bgra(&blue, stride, 122_000_000).unwrap());

        let mut progress_values = Vec::new();
        writer
            .finish(300_000_000, |p| progress_values.push(p), || false)
            .unwrap();

        assert_eq!(progress_values.first(), Some(&0));
        assert_eq!(progress_values.last(), Some(&100));
        assert!(progress_values.windows(2).all(|w| w[0] < w[1]));

        // Verify temporary cache file was deleted.
        let remaining: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(remaining, vec!["recorded.gif".to_string()]);

        // Decode with `image::codecs::gif::GifDecoder` and verify frames & delays.
        let decoder = GifDecoder::new(BufReader::new(File::open(&output).unwrap())).unwrap();
        let frames: Vec<_> = decoder.into_frames().collect_frames().unwrap();
        assert_eq!(frames.len(), 3, "duplicate red frame should have been collapsed");

        let delays_ms: Vec<u32> = frames
            .iter()
            .map(|f| {
                let (num, den) = f.delay().numer_denom_ms();
                num / den
            })
            .collect();
        assert_eq!(delays_ms[0], 120);
        assert!(delays_ms[1] >= 10, "minimum GIF delay is 10 ms, got {}", delays_ms[1]);
        assert!(delays_ms[2] >= 10);

        // Check BGRA->RGBA swap and opaque alpha on first frame.
        let p0 = frames[0].buffer().get_pixel(0, 0).0;
        assert_eq!(p0, [255, 0, 0, 255]);

        let _ = std::fs::remove_dir_all(&dir);
    }

    struct DecodedFrame {
        left: u16,
        top: u16,
        width: u16,
        height: u16,
        transparent: Option<u8>,
        dispose: gif::DisposalMethod,
        delay_cs: u16,
        /// The composed canvas after this frame, RGB.
        canvas: Vec<[u8; 3]>,
    }

    /// Decodes with the `gif` crate in indexed mode and composes the frames as a viewer does.
    fn decode(path: &Path) -> (u16, u16, Vec<DecodedFrame>) {
        let mut options = gif::DecodeOptions::new();
        options.set_color_output(gif::ColorOutput::Indexed);
        let mut decoder = options.read_info(BufReader::new(File::open(path).unwrap())).unwrap();
        let (w, h) = (decoder.width(), decoder.height());
        let palette = decoder.global_palette().expect("global palette").to_vec();
        let mut canvas = vec![[0u8; 3]; w as usize * h as usize];
        let mut frames = Vec::new();
        while let Some(f) = decoder.read_next_frame().unwrap() {
            assert!(f.palette.is_none(), "frames use the global palette");
            for y in 0..f.height as usize {
                for x in 0..f.width as usize {
                    let i = f.buffer[y * f.width as usize + x];
                    if Some(i) == f.transparent {
                        continue;
                    }
                    let c = &palette[i as usize * 3..i as usize * 3 + 3];
                    canvas[(f.top as usize + y) * w as usize + f.left as usize + x] = [c[0], c[1], c[2]];
                }
            }
            frames.push(DecodedFrame {
                left: f.left,
                top: f.top,
                width: f.width,
                height: f.height,
                transparent: f.transparent,
                dispose: f.dispose,
                delay_cs: f.delay,
                canvas: canvas.clone(),
            });
        }
        (w, h, frames)
    }

    /// A BGRA frame with a gradient (well over 256 colors), a flat panel and an optional box.
    fn scene(w: u32, h: u32, boxes: &[(usize, usize, usize, [u8; 3])]) -> Vec<u8> {
        let (w, h) = (w as usize, h as usize);
        let mut px = vec![0u8; w * h * 4];
        for y in 0..h {
            for x in 0..w {
                let rgb = if x >= w / 2 {
                    [240, 240, 236]
                } else {
                    [(x * 255 / w) as u8, (y * 255 / h) as u8, ((x * 7 + y * 3) % 256) as u8]
                };
                px[(y * w + x) * 4..(y * w + x) * 4 + 4].copy_from_slice(&[rgb[2], rgb[1], rgb[0], 255]);
            }
        }
        for &(bx, by, size, rgb) in boxes {
            for y in by..by + size {
                for x in bx..bx + size {
                    px[(y * w + x) * 4..(y * w + x) * 4 + 4].copy_from_slice(&[rgb[2], rgb[1], rgb[0], 255]);
                }
            }
        }
        px
    }

    fn source_rgb(bgra: &[u8]) -> Vec<[u8; 3]> {
        bgra.as_chunks::<4>().0.iter().map(|p| [p[2], p[1], p[0]]).collect()
    }

    fn encode(dir: &Path, w: u32, h: u32, frames: &[(Vec<u8>, i64)], duration_ns: i64) -> (PathBuf, Vec<u8>) {
        let output = dir.join("out.gif");
        let writer = GifWriter::new(&output, w, h).unwrap();
        for (bgra, ts) in frames {
            while !writer.try_write_bgra(bgra, w as usize * 4, *ts).unwrap() {
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
        }
        let mut progress = Vec::new();
        writer.finish(duration_ns, |p| progress.push(p), || false).unwrap();
        (output, progress)
    }

    #[test]
    fn round_trips_frames_with_a_global_palette_and_changed_rectangles() {
        let dir = std::env::temp_dir().join(format!("sharex-gif-rt-{}", uuid::Uuid::new_v4()));
        let (w, h) = (96u32, 64u32);
        let red = [220, 30, 30];
        let frames: Vec<(Vec<u8>, i64)> = (0..4)
            .map(|i| (scene(w, h, &[(56 + i * 6, 10 + i * 4, 8, red)]), i as i64 * 100_000_000))
            .collect();
        let (output, progress) = encode(&dir, w, h, &frames, 400_000_000);
        assert_eq!(progress.first(), Some(&0));
        assert_eq!(progress.last(), Some(&100));
        assert!(progress.windows(2).all(|p| p[0] < p[1]), "progress rises: {progress:?}");

        let (dw, dh, decoded) = decode(&output);
        assert_eq!((dw, dh), (w as u16, h as u16));
        assert_eq!(decoded.len(), 4);
        assert_eq!((decoded[0].left, decoded[0].top, decoded[0].width, decoded[0].height), (0, 0, 96, 64));
        for (i, frame) in decoded.iter().enumerate() {
            assert_eq!(frame.dispose, gif::DisposalMethod::Keep);
            assert_eq!(frame.delay_cs, 10);
            let source = source_rgb(&frames[i].0);
            let mut total = 0u64;
            for (j, (got, want)) in frame.canvas.iter().zip(&source).enumerate() {
                let x = j % w as usize;
                if x >= w as usize / 2 {
                    // The flat panel and the box are exact palette colors: never dithered.
                    assert_eq!(got, want, "frame {i} pixel {j}");
                }
                total += (0..3).map(|c| (got[c] as i64 - want[c] as i64).unsigned_abs()).sum::<u64>();
            }
            let mean = total / source.len() as u64;
            assert!(mean <= 8, "frame {i} mean channel error {mean}");
        }
        // Later frames hold only the box's old and new place, on the flat panel.
        for frame in &decoded[1..] {
            assert!(frame.left >= 48, "patch starts in the flat panel: {}", frame.left);
            assert_eq!((frame.width, frame.height), (14, 12));
            assert!(frame.transparent.is_some(), "unchanged pixels inside the patch are transparent");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn identical_frames_merge_into_the_previous_delay() {
        let dir = std::env::temp_dir().join(format!("sharex-gif-dup-{}", uuid::Uuid::new_v4()));
        let (w, h) = (64u32, 48u32);
        let a = scene(w, h, &[]);
        let b = scene(w, h, &[(40, 20, 4, [0, 90, 200])]);
        let frames = vec![(a.clone(), 0), (a.clone(), 100_000_000), (a, 200_000_000), (b, 300_000_000)];
        let (output, progress) = encode(&dir, w, h, &frames, 450_000_000);
        assert_eq!(progress.last(), Some(&100));
        let (_, _, decoded) = decode(&output);
        assert_eq!(decoded.len(), 2, "two duplicates add no frames");
        assert_eq!(decoded[0].delay_cs, 30, "duplicate time goes to the previous frame");
        assert_eq!(decoded[1].delay_cs, 15);
        // A solid box with no unchanged pixels inside needs no transparency.
        assert_eq!((decoded[1].left, decoded[1].top, decoded[1].width, decoded[1].height), (40, 20, 4, 4));
        assert_eq!(decoded[1].transparent, None);
        let size = std::fs::metadata(&output).unwrap().len();
        assert!(size < 4096, "a 4x4 change keeps the file small: {size} bytes");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn unchanged_frames_after_a_still_screen_cost_only_their_changes() {
        let dir = std::env::temp_dir().join(format!("sharex-gif-small-{}", uuid::Uuid::new_v4()));
        let (w, h) = (320u32, 200u32);
        let frames: Vec<(Vec<u8>, i64)> = (0..10)
            .map(|i| (scene(w, h, &[(170 + i * 10, 20, 6, [10, 160, 60])]), i as i64 * 66_666_667))
            .collect();
        let (output, _) = encode(&dir, w, h, &frames, 700_000_000);
        let (_, _, decoded) = decode(&output);
        assert_eq!(decoded.len(), 10);
        for frame in &decoded[1..] {
            assert!(
                (frame.width as u32) * (frame.height as u32) <= 16 * 6,
                "patch {}x{} covers only the moved box",
                frame.width,
                frame.height
            );
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn abort_removes_cache_and_output_file() {
        let dir = std::env::temp_dir().join(format!("sharex-gif-abort-{}", uuid::Uuid::new_v4()));
        let output = dir.join("aborted.gif");
        let writer = GifWriter::new(&output, 8, 8).unwrap();
        let frame = solid_bgra(8, 8, 32, 10, 20, 30, 255);
        assert!(writer.try_write_bgra(&frame, 32, 0).unwrap());

        let res = writer.finish(100_000_000, |_| {}, || true);
        assert!(res.is_err());
        assert!(!output.exists(), "aborted GIF must not leave an output file");
        let entries: Vec<_> = std::fs::read_dir(&dir).unwrap().collect();
        assert!(entries.is_empty(), "aborted GIF must delete its frame cache");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn drop_without_finish_deletes_cache() {
        let dir = std::env::temp_dir().join(format!("sharex-gif-drop-{}", uuid::Uuid::new_v4()));
        let output = dir.join("dropped.gif");
        {
            let writer = GifWriter::new(&output, 8, 8).unwrap();
            let frame = solid_bgra(8, 8, 32, 1, 2, 3, 255);
            assert!(writer.try_write_bgra(&frame, 32, 0).unwrap());
        }
        let entries: Vec<_> = std::fs::read_dir(&dir).unwrap().collect();
        assert!(entries.is_empty(), "dropping GifWriter must delete temp cache");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn rle_round_trips_mixed_runs_and_literals() {
        let mut src = Vec::new();
        // 5 identical pixels, 3 distinct pixels, 130 identical pixels (> 128 max run), 1 literal.
        for _ in 0..5 {
            src.extend_from_slice(&[1, 2, 3, 4]);
        }
        src.extend_from_slice(&[10, 20, 30, 40, 50, 60, 70, 80, 90, 100, 110, 120]);
        for _ in 0..130 {
            src.extend_from_slice(&[7, 7, 7, 255]);
        }
        src.extend_from_slice(&[9, 8, 7, 6]);

        let mut encoded = Vec::new();
        rle_encode_pixels(&src, &mut encoded);
        assert!(encoded.len() < src.len());
        let mut decoded = vec![0u8; src.len()];
        rle_decode_pixels(&encoded, &mut decoded).unwrap();
        assert_eq!(decoded, src);
    }
}

/// Release-build size and speed harness (`cargo test --release -p sharex-record gif_bench -- --ignored --nocapture`).
/// Writes to `SHAREX_GIF_BENCH_DIR` (or the temp directory) and prints seconds and bytes per frame.
#[cfg(test)]
mod bench {
    use super::*;
    use std::time::Instant;

    /// A synthetic desktop: a gradient wallpaper (thousands of colors), flat windows with text-like stripes and a taskbar.
    fn desktop(width: u32, height: u32) -> Vec<u8> {
        let (w, h) = (width as usize, height as usize);
        let mut px = vec![0u8; w * h * 4];
        for y in 0..h {
            for x in 0..w {
                let o = (y * w + x) * 4;
                // Photo-like grain: a deterministic hash adds up to +-12 per channel.
                let n = ((x as u32).wrapping_mul(73_856_093) ^ (y as u32).wrapping_mul(19_349_663)).wrapping_mul(2_654_435_761);
                let g = |shift: u32| ((n >> shift) & 31) as usize;
                px[o] = (28 + (x * 160) / w + g(3)).min(255) as u8;
                px[o + 1] = (48 + (y * 120) / h + g(11)).min(255) as u8;
                px[o + 2] = (78 + ((x + y) * 100) / (w + h) + g(19)).min(255) as u8;
                px[o + 3] = 255;
            }
        }
        let mut rect = |x0: usize, y0: usize, rw: usize, rh: usize, c: [u8; 4], stripes: bool| {
            for y in y0..(y0 + rh).min(h) {
                for x in x0..(x0 + rw).min(w) {
                    let o = (y * w + x) * 4;
                    let text = stripes && (y - y0) % 24 < 2 && (x - x0) % 9 < 6 && y > y0 + 40;
                    let c = if text { [30, 30, 30, 255] } else { c };
                    px[o..o + 4].copy_from_slice(&c);
                }
            }
        };
        rect(w / 10, h / 10, w / 2, h / 2, [245, 245, 245, 255], true);
        rect(w / 10, h / 10, w / 2, 36, [200, 120, 40, 255], false);
        rect(w / 2, h / 3, w / 3, h / 2, [32, 32, 36, 255], true);
        rect(0, h - 48, w, 48, [20, 22, 28, 255], false);
        px
    }

    fn run(width: u32, height: u32, frames: usize) {
        let dir = std::env::var_os("SHAREX_GIF_BENCH_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir)
            .join(format!("sharex-gif-bench-{}", uuid::Uuid::new_v4().simple()));
        let output = dir.join(format!("bench-{width}x{height}.gif"));
        let base = desktop(width, height);
        let writer = GifWriter::new(&output, width, height).unwrap();
        let stride = width as usize * 4;
        let box_size = 64usize;
        let fed = Instant::now();
        for i in 0..frames {
            let mut frame = base.clone();
            let bx = 200 + i * 24;
            let by = 300 + i * 8;
            for y in by..by + box_size {
                for x in bx..bx + box_size {
                    let o = y * stride + x * 4;
                    frame[o..o + 4].copy_from_slice(&[0, 0, 220, 255]);
                }
            }
            let ts = (i as i64) * 1_000_000_000 / 15;
            while !writer.try_write_bgra(&frame, stride, ts).unwrap() {
                std::thread::sleep(std::time::Duration::from_millis(2));
            }
        }
        let feed_s = fed.elapsed().as_secs_f64();
        let start = Instant::now();
        let mut last = 0;
        writer
            .finish((frames as i64) * 1_000_000_000 / 15, |p| last = p, || false)
            .unwrap();
        let secs = start.elapsed().as_secs_f64();
        let bytes = std::fs::metadata(&output).unwrap().len();
        assert_eq!(last, 100);
        println!(
            "GIF bench {width}x{height}, {frames} frames: finish {secs:.2} s ({:.3} s/frame), {bytes} bytes ({} bytes/frame), feed {feed_s:.2} s",
            secs / frames as f64,
            bytes / frames as u64
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    #[ignore]
    fn gif_bench_1080p() {
        run(1920, 1080, 32);
    }

    #[test]
    #[ignore]
    fn gif_bench_4k() {
        run(3840, 2160, 32);
    }
}
