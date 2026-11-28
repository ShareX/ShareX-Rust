//! The Photo editor's pixel maths, ported from `legacy/ShareX.PhotoEditor/Imaging` (PE-03, #123): colour spaces,
//! lookup tables, bitmap and mask operations, the adjustments (with Match Color and HDR Toning) and colour-similarity
//! selection, and (in later parts) the filters, brushes and retouching the tools and the compositor use. Nothing here
//! draws a window.
//!
//! Pixels are premultiplied RGBA `tiny_skia::Pixmap`s, read and written as the C# `0xAARRGGBB` values through
//! [`crate::color::load`] and [`crate::color::store`], so the integer maths is the C# maths. Masks are
//! [`crate::Mask`]s.

pub mod adjustments;
pub mod color_lut;
pub mod color_match;
pub mod color_math;
pub mod flood_fill;
pub mod hdr_toning;
pub mod image_ops;
pub mod mask_ops;

pub use color_lut::{LutError, LutSampler};
pub use mask_ops::SelectionMode;

/// Runs `f` on chunks of `items` on several threads (`Parallel.For` over rows or columns). Each chunk is a run of
/// consecutive items with its first index, so the result is the same however the work is split.
pub(crate) fn par_chunks_mut<T: Send>(items: &mut [T], chunk: usize, f: impl Fn(usize, &mut [T]) + Sync) {
    let chunk = chunk.max(1);
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get());
    if threads <= 1 || items.len() <= chunk {
        for (i, c) in items.chunks_mut(chunk).enumerate() {
            f(i * chunk, c);
        }
        return;
    }
    // Hand the chunks out in order to a fixed number of workers.
    let next = std::sync::Mutex::new(items.chunks_mut(chunk).enumerate());
    std::thread::scope(|scope| {
        for _ in 0..threads {
            scope.spawn(|| {
                loop {
                    let Some((i, c)) = next.lock().unwrap().next() else { break };
                    f(i * chunk, c);
                }
            });
        }
    });
}

/// Runs `f(i)` for every `i` in `0..count` on several threads and collects the results in order.
pub(crate) fn par_map<R: Send>(count: usize, f: impl Fn(usize) -> R + Sync) -> Vec<R> {
    let mut out: Vec<Option<R>> = (0..count).map(|_| None).collect();
    let rows_per = (count / (4 * std::thread::available_parallelism().map_or(1, |n| n.get()))).max(1);
    par_chunks_mut(&mut out, rows_per, |start, chunk| {
        for (k, slot) in chunk.iter_mut().enumerate() {
            *slot = Some(f(start + k));
        }
    });
    out.into_iter().map(|r| r.expect("every item ran")).collect()
}
