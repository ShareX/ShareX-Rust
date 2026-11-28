//! Lossless BGRA frame cache + post-capture adaptive GIF encoder (`GifWriter.cs`).
//!
//! During capture, [`GifWriter::try_write_bgra`] copies raw BGRA rows into a bounded
//! queue drained by a background caching thread so zero quantization runs on the capture
//! loop. After capture stops, [`GifWriter::finish`] deduplicates identical frames,
//! computes variable centisecond delays (>= 10 ms), encodes an adaptive looping GIF via
//! the workspace `image` crate, and reports `0..=100` progress with abort support.

use crate::VideoEncoderInfo;
use anyhow::{Context, Result, bail};
use image::codecs::gif::{GifEncoder, Repeat};
use image::{Delay, Frame, RgbaImage};
use std::fs::{File, OpenOptions};
use std::io::{BufReader, BufWriter, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, SyncSender, TrySendError};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};

const NS_PER_CENTISECOND: i64 = 10_000_000;
const GIF_ENCODER_SPEED: i32 = 10;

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
            file.seek(SeekFrom::Start(0))?;
            let mut reader = BufReader::with_capacity(256 * 1024, file);

            let out_file = File::create(&self.output_path)
                .with_context(|| format!("creating GIF output {}", self.output_path.display()))?;
            let mut encoder =
                GifEncoder::new_with_speed(BufWriter::with_capacity(256 * 1024, out_file), GIF_ENCODER_SPEED);
            encoder.set_repeat(Repeat::Infinite)?;

            let mut bgra_buf = vec![0u8; self.frame_bytes];
            let mut previous: Option<Vec<u8>> = None;
            let mut pending: Option<Vec<u8>> = None;
            let mut written_cs: i64 = 0;

            for index in 0..frame_count {
                if aborted() {
                    bail!("GIF encoding aborted.");
                }
                let timestamp_ns = read_cached_frame(&mut reader, &mut bgra_buf)?;
                let rgba = bgra_to_opaque_rgba(&bgra_buf);

                let changed = match &previous {
                    None => true,
                    Some(prev) => prev.as_slice() != rgba.as_slice(),
                };
                if changed {
                    if let Some(frame_rgba) = pending.take() {
                        write_timed_frame(
                            &mut encoder,
                            self.width,
                            self.height,
                            frame_rgba,
                            timestamp_ns,
                            &mut written_cs,
                        )?;
                    }
                    previous = Some(rgba.clone());
                    pending = Some(rgba);
                }

                if index + 1 < frame_count {
                    let pct = (((index + 1) * 95) / frame_count).min(95) as u8;
                    report(pct);
                }
            }

            if aborted() {
                bail!("GIF encoding aborted.");
            }
            if let Some(frame_rgba) = pending.take() {
                write_timed_frame(
                    &mut encoder,
                    self.width,
                    self.height,
                    frame_rgba,
                    duration_ns,
                    &mut written_cs,
                )?;
            }
            drop(encoder);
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

/// Converts BGRA8888 to opaque RGBA8888 (screen recordings are always opaque).
fn bgra_to_opaque_rgba(bgra: &[u8]) -> Vec<u8> {
    let mut rgba = vec![0u8; bgra.len()];
    for (src, dst) in bgra.as_chunks::<4>().0.iter().zip(rgba.as_chunks_mut::<4>().0.iter_mut()) {
        dst[0] = src[2]; // R
        dst[1] = src[1]; // G
        dst[2] = src[0]; // B
        dst[3] = 255; // Opaque A
    }
    rgba
}

fn write_timed_frame<W: Write>(
    encoder: &mut GifEncoder<W>,
    width: u32,
    height: u32,
    rgba: Vec<u8>,
    until_ns: i64,
    written_cs: &mut i64,
) -> Result<()> {
    // Round cumulative timestamps to avoid drift at rates such as 15 FPS, enforcing >= 10 ms.
    let target_cs = (until_ns.saturating_add(NS_PER_CENTISECOND / 2)) / NS_PER_CENTISECOND;
    let end_cs = (*written_cs + 1).max(target_cs);
    let mut rgba = Some(rgba);
    while *written_cs < end_cs {
        let delay_cs = (end_cs - *written_cs).min(u16::MAX as i64) as u32;
        let is_last = *written_cs + (delay_cs as i64) >= end_cs;
        let buf = if is_last {
            rgba.take().unwrap()
        } else {
            rgba.as_ref().unwrap().clone()
        };
        let img = RgbaImage::from_raw(width, height, buf)
            .context("constructing RGBA frame buffer")?;
        let delay = Delay::from_numer_denom_ms(delay_cs * 10, 1);
        encoder.encode_frame(Frame::from_parts(img, 0, 0, delay))?;
        *written_cs += delay_cs as i64;
        if is_last {
            break;
        }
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
