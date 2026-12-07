//! Sound output on macOS through an Audio Queue (AudioToolbox), the system's own playback queue: the same small
//! interface as PulseAudio's simple API on Linux (`pulse.rs`), a stream that takes interleaved 32-bit floats,
//! blocks while it holds enough, and says how late the sound is.
//!
//! The queue calls back on a thread of its own when it has played a buffer; the buffer goes back to a pool that
//! [`Output::write`] fills from.

use std::ffi::c_void;
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

type OSStatus = i32;
type AudioQueueRef = *mut c_void;
type AudioQueueBufferRef = *mut AudioQueueBuffer;
type OutputCallback = extern "C" fn(user: *mut c_void, queue: AudioQueueRef, buffer: AudioQueueBufferRef);

/// `kAudioFormatLinearPCM` (`'lpcm'`).
const LINEAR_PCM: u32 = u32::from_be_bytes(*b"lpcm");
/// `kAudioFormatFlagIsFloat | kAudioFormatFlagIsPacked`, in the machine's own byte order.
const FLOAT_PACKED: u32 = 1 | 8;
/// Frames of sound in each buffer the queue plays (about 21 ms at 48 kHz), as many as the player writes at a time.
const BUFFER_FRAMES: usize = 1024;
/// How long a write waits for the queue to play something before the stream counts as broken.
const STALL: Duration = Duration::from_secs(2);

#[repr(C)]
struct AudioStreamBasicDescription {
    sample_rate: f64,
    format_id: u32,
    format_flags: u32,
    bytes_per_packet: u32,
    frames_per_packet: u32,
    bytes_per_frame: u32,
    channels_per_frame: u32,
    bits_per_channel: u32,
    reserved: u32,
}

#[repr(C)]
struct AudioQueueBuffer {
    audio_data_bytes_capacity: u32,
    audio_data: *mut c_void,
    audio_data_byte_size: u32,
    user_data: *mut c_void,
    packet_description_capacity: u32,
    packet_descriptions: *mut c_void,
    packet_description_count: u32,
}

#[link(name = "AudioToolbox", kind = "framework")]
unsafe extern "C" {
    fn AudioQueueNewOutput(
        format: *const AudioStreamBasicDescription,
        callback: OutputCallback,
        user: *mut c_void,
        run_loop: *const c_void,
        run_loop_mode: *const c_void,
        flags: u32,
        queue: *mut AudioQueueRef,
    ) -> OSStatus;
    fn AudioQueueAllocateBuffer(queue: AudioQueueRef, bytes: u32, buffer: *mut AudioQueueBufferRef) -> OSStatus;
    fn AudioQueueEnqueueBuffer(queue: AudioQueueRef, buffer: AudioQueueBufferRef, packets: u32, descriptions: *const c_void) -> OSStatus;
    fn AudioQueueStart(queue: AudioQueueRef, start_time: *const c_void) -> OSStatus;
    fn AudioQueueDispose(queue: AudioQueueRef, immediate: u8) -> OSStatus;
}

/// The buffers not in the queue, and how much sound the queue holds.
#[derive(Default)]
struct Pool {
    /// Free buffers (`AudioQueueBufferRef`s kept as addresses so the pool can be shared between threads).
    free: Vec<usize>,
    /// Frames enqueued and not played yet.
    queued: usize,
}

#[derive(Default)]
struct Shared {
    pool: Mutex<Pool>,
    played: Condvar,
}

fn lock(shared: &Shared) -> std::sync::MutexGuard<'_, Pool> {
    shared.pool.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// The queue played `buffer`: it goes back to the pool, and a waiting write goes on.
extern "C" fn played(user: *mut c_void, _queue: AudioQueueRef, buffer: AudioQueueBufferRef) {
    // SAFETY: `user` is the `Shared` the output gave the queue, alive until the queue is disposed of, and `buffer` is
    // one of the queue's buffers, whose `user_data` holds the frames written into it.
    let (shared, frames) = unsafe { (&*user.cast::<Shared>(), (*buffer).user_data as usize) };
    let mut pool = lock(shared);
    pool.queued = pool.queued.saturating_sub(frames);
    pool.free.push(buffer as usize);
    shared.played.notify_one();
}

/// A playback stream of interleaved 32-bit float samples.
pub(crate) struct Output {
    queue: AudioQueueRef,
    /// The queue's reference to `shared`, given back once the queue is gone.
    user: *const Shared,
    shared: Arc<Shared>,
    rate: u32,
    channels: usize,
    /// Frames the queue holds before a write waits.
    target: usize,
    started: bool,
}

// SAFETY: the queue may be used from any one thread at a time; `Output` is owned by one thread, and the callback only
// touches `Shared`, which is `Sync`.
unsafe impl Send for Output {}

impl Output {
    /// A stream on the default output device, or `None` when the system has none to play on. `buffer` is how much
    /// sound the queue holds ahead, in seconds: it is also how late the sound is.
    pub(crate) fn open(rate: u32, channels: u8, buffer: f64, _stream_name: &str) -> Option<Output> {
        let channels = usize::from(channels.max(1));
        let bytes_per_frame = (channels * 4) as u32;
        let format = AudioStreamBasicDescription {
            sample_rate: f64::from(rate),
            format_id: LINEAR_PCM,
            format_flags: FLOAT_PACKED,
            bytes_per_packet: bytes_per_frame,
            frames_per_packet: 1,
            bytes_per_frame,
            channels_per_frame: channels as u32,
            bits_per_channel: 32,
            reserved: 0,
        };
        let shared = Arc::new(Shared::default());
        let user = Arc::into_raw(shared.clone());
        let mut queue: AudioQueueRef = std::ptr::null_mut();
        // SAFETY: `format` and `queue` are valid for the call; without a run loop the queue calls back on a thread of
        // its own, and `user` stays alive until the queue is disposed of (`Drop`).
        let status = unsafe { AudioQueueNewOutput(&format, played, user.cast_mut().cast(), std::ptr::null(), std::ptr::null(), 0, &mut queue) };
        if status != 0 || queue.is_null() {
            log::info!("no sound output to play on (Audio Queue error {status}): the video plays without sound");
            // SAFETY: the queue was not made, so nothing else holds this reference.
            drop(unsafe { Arc::from_raw(user) });
            return None;
        }
        let target = ((f64::from(rate) * buffer) as usize).max(BUFFER_FRAMES);
        let output = Output { queue, user, shared, rate, channels, target, started: false };
        // Enough buffers to hold `target` frames and one more that is being filled.
        for _ in 0..target.div_ceil(BUFFER_FRAMES) + 1 {
            let mut buffer: AudioQueueBufferRef = std::ptr::null_mut();
            // SAFETY: a live queue; the buffer belongs to it and goes with it.
            let status = unsafe { AudioQueueAllocateBuffer(queue, BUFFER_FRAMES as u32 * bytes_per_frame, &mut buffer) };
            if status != 0 || buffer.is_null() {
                log::info!("the sound output has no buffers (Audio Queue error {status}): the video plays without sound");
                return None;
            }
            lock(&output.shared).free.push(buffer as usize);
        }
        Some(output)
    }

    /// Plays `samples`, blocking while the queue holds enough. False when the stream broke.
    pub(crate) fn write(&mut self, samples: &[f32]) -> bool {
        for chunk in samples.chunks(BUFFER_FRAMES * self.channels) {
            let frames = chunk.len() / self.channels;
            if frames == 0 {
                break;
            }
            let Some(buffer) = self.free_buffer(frames) else { return false };
            let buffer = buffer as AudioQueueBufferRef;
            // SAFETY: a free buffer of the queue holds `BUFFER_FRAMES` frames, and `chunk` is at most that many.
            let status = unsafe {
                std::ptr::copy_nonoverlapping(chunk.as_ptr(), (*buffer).audio_data.cast::<f32>(), frames * self.channels);
                (*buffer).audio_data_byte_size = (frames * self.channels * 4) as u32;
                (*buffer).user_data = frames as *mut c_void;
                AudioQueueEnqueueBuffer(self.queue, buffer, 0, std::ptr::null())
            };
            if status != 0 {
                let mut pool = lock(&self.shared);
                pool.queued = pool.queued.saturating_sub(frames);
                pool.free.push(buffer as usize);
                return false;
            }
            if !self.started {
                // SAFETY: a live queue with sound in it; a null time starts it at once.
                let status = unsafe { AudioQueueStart(self.queue, std::ptr::null()) };
                if status != 0 {
                    log::warn!("the sound output did not start (Audio Queue error {status})");
                    return false;
                }
                self.started = true;
            }
        }
        true
    }

    /// A free buffer once the queue holds less than it should, counted as holding `frames` more; `None` when the queue
    /// played nothing for a while (the device went away).
    fn free_buffer(&self, frames: usize) -> Option<usize> {
        let deadline = Instant::now() + STALL;
        let mut pool = lock(&self.shared);
        loop {
            if pool.queued < self.target
                && let Some(buffer) = pool.free.pop()
            {
                pool.queued += frames;
                return Some(buffer);
            }
            let left = deadline.checked_duration_since(Instant::now())?;
            pool = self.shared.played.wait_timeout(pool, left).unwrap_or_else(std::sync::PoisonError::into_inner).0;
        }
    }

    /// Seconds between a sample written now and when it is heard: the sound the queue holds.
    pub(crate) fn latency(&mut self) -> f64 {
        lock(&self.shared).queued as f64 / f64::from(self.rate)
    }
}

impl Drop for Output {
    fn drop(&mut self) {
        // SAFETY: the queue is live and disposed of once. Disposing at once stops it, drops what it had not played and
        // frees its buffers; no callback runs after it returns, so the queue's reference to `shared` can go.
        unsafe {
            AudioQueueDispose(self.queue, 1);
            drop(Arc::from_raw(self.user));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_format_is_interleaved_native_floats() {
        assert_eq!(LINEAR_PCM, 0x6C70_636D);
        assert_eq!(FLOAT_PACKED, 9);
        assert_eq!(std::mem::size_of::<AudioStreamBasicDescription>(), 40);
    }

    #[test]
    fn an_output_takes_silence_and_plays_it_out() {
        // A machine without a sound device (a build server) has nothing to play on.
        let Some(mut out) = Output::open(48_000, 2, 0.1, "Test") else { return };
        let silence = vec![0f32; 48_000 / 10 * 2];
        for _ in 0..3 {
            assert!(out.write(&silence));
        }
        let held = out.latency();
        assert!(held > 0.0 && held <= 0.1 + BUFFER_FRAMES as f64 / 48_000.0, "{held}");
        let until = Instant::now() + Duration::from_secs(2);
        while out.latency() > 0.0 && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(out.latency(), 0.0);
    }
}
