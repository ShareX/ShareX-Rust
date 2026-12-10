//! Sound output on Linux through PulseAudio's client library (`libpulse.so.0`), which PipeWire desktops serve too
//! (`pipewire-pulse`). The library is opened at run time, so ShareX starts and plays pictures without it; the video is
//! then silent.
//!
//! The stream runs on a main loop of its own that the sound thread turns, as PulseAudio's simple API does it, but
//! without that API's interpolated timing (#1745): libpulse's smoother counts wall time from the stream's start as
//! played until the server has played more than the output's latency, so on an output that takes 2 s (a latency
//! offset, Bluetooth, AirPlay) the sound counted as heard 0.1 s after the first write, about 2 s before it was. The
//! server's own timing is right from its first report, so what was heard is worked out from that here
//! ([`heard_from`]).

use std::ffi::{CString, c_char, c_int, c_long, c_void};
use std::sync::OnceLock;
use std::time::{SystemTime, UNIX_EPOCH};

unsafe extern "C" {
    fn dlopen(file: *const c_char, mode: c_int) -> *mut c_void;
    fn dlsym(handle: *mut c_void, name: *const c_char) -> *mut c_void;
}

const RTLD_NOW: c_int = 2;
const PA_SAMPLE_FLOAT32LE: c_int = 5;
const PA_CONTEXT_READY: c_int = 4;
const PA_CONTEXT_FAILED: c_int = 5;
const PA_CONTEXT_TERMINATED: c_int = 6;
const PA_STREAM_READY: c_int = 2;
const PA_STREAM_FAILED: c_int = 3;
const PA_STREAM_TERMINATED: c_int = 4;
/// The simple API's flags less `PA_STREAM_INTERPOLATE_TIMING` (0x2).
const PA_STREAM_ADJUST_LATENCY: c_int = 0x2000;
const PA_STREAM_AUTO_TIMING_UPDATE: c_int = 0x8;
const PA_SEEK_RELATIVE: c_int = 0;
/// The longest the server's last report is carried forward by the wall clock. libpulse asks for a new one at least
/// every 1.5 s; past this the server is taken to have stalled.
const MAX_EXTRAPOLATION: f64 = 2.0;

#[repr(C)]
struct SampleSpec {
    format: c_int,
    rate: u32,
    channels: u8,
}

#[repr(C)]
struct BufferAttr {
    maxlength: u32,
    tlength: u32,
    prebuf: u32,
    minreq: u32,
    fragsize: u32,
}

#[repr(C)]
struct Timeval {
    sec: c_long,
    usec: c_long,
}

/// `pa_timing_info`, as `pulse/def.h` declares it.
#[repr(C)]
struct TimingInfo {
    timestamp: Timeval,
    synchronized_clocks: c_int,
    sink_usec: u64,
    source_usec: u64,
    transport_usec: u64,
    playing: c_int,
    write_index_corrupt: c_int,
    write_index: i64,
    read_index_corrupt: c_int,
    read_index: i64,
    configured_sink_usec: u64,
    configured_source_usec: u64,
    since_underrun: i64,
}

type Ptr = *mut c_void;

struct Lib {
    mainloop_new: unsafe extern "C" fn() -> Ptr,
    mainloop_get_api: unsafe extern "C" fn(m: Ptr) -> Ptr,
    mainloop_iterate: unsafe extern "C" fn(m: Ptr, block: c_int, retval: *mut c_int) -> c_int,
    mainloop_free: unsafe extern "C" fn(m: Ptr),
    context_new: unsafe extern "C" fn(api: Ptr, name: *const c_char) -> Ptr,
    context_connect: unsafe extern "C" fn(c: Ptr, server: *const c_char, flags: c_int, api: *const c_void) -> c_int,
    context_get_state: unsafe extern "C" fn(c: Ptr) -> c_int,
    context_errno: unsafe extern "C" fn(c: Ptr) -> c_int,
    context_disconnect: unsafe extern "C" fn(c: Ptr),
    context_unref: unsafe extern "C" fn(c: Ptr),
    stream_new: unsafe extern "C" fn(c: Ptr, name: *const c_char, ss: *const SampleSpec, map: *const c_void) -> Ptr,
    stream_connect_playback:
        unsafe extern "C" fn(s: Ptr, dev: *const c_char, attr: *const BufferAttr, flags: c_int, volume: *const c_void, sync: Ptr) -> c_int,
    stream_get_state: unsafe extern "C" fn(s: Ptr) -> c_int,
    stream_writable_size: unsafe extern "C" fn(s: Ptr) -> usize,
    stream_write: unsafe extern "C" fn(s: Ptr, data: *const c_void, bytes: usize, free_cb: *const c_void, offset: i64, seek: c_int) -> c_int,
    stream_get_timing_info: unsafe extern "C" fn(s: Ptr) -> *const TimingInfo,
    stream_disconnect: unsafe extern "C" fn(s: Ptr) -> c_int,
    stream_unref: unsafe extern "C" fn(s: Ptr),
}

#[expect(clippy::missing_transmute_annotations, reason = "each symbol becomes the type its `Lib` field declares")]
fn lib() -> Option<&'static Lib> {
    static LIB: OnceLock<Option<Lib>> = OnceLock::new();
    LIB.get_or_init(|| {
        // SAFETY: dlopen and dlsym with NUL-terminated names; each symbol is cast to the type libpulse declares for it,
        // and the library stays loaded for the life of the process.
        unsafe {
            let handle = dlopen(c"libpulse.so.0".as_ptr(), RTLD_NOW);
            if handle.is_null() {
                log::info!("libpulse.so.0 is not installed: videos play without sound");
                return None;
            }
            macro_rules! sym {
                ($name:literal) => {{
                    let p = dlsym(handle, concat!($name, "\0").as_ptr().cast());
                    if p.is_null() {
                        log::info!("libpulse.so.0 has no {}: videos play without sound", $name);
                        return None;
                    }
                    std::mem::transmute::<*mut c_void, _>(p)
                }};
            }
            Some(Lib {
                mainloop_new: sym!("pa_mainloop_new"),
                mainloop_get_api: sym!("pa_mainloop_get_api"),
                mainloop_iterate: sym!("pa_mainloop_iterate"),
                mainloop_free: sym!("pa_mainloop_free"),
                context_new: sym!("pa_context_new"),
                context_connect: sym!("pa_context_connect"),
                context_get_state: sym!("pa_context_get_state"),
                context_errno: sym!("pa_context_errno"),
                context_disconnect: sym!("pa_context_disconnect"),
                context_unref: sym!("pa_context_unref"),
                stream_new: sym!("pa_stream_new"),
                stream_connect_playback: sym!("pa_stream_connect_playback"),
                stream_get_state: sym!("pa_stream_get_state"),
                stream_writable_size: sym!("pa_stream_writable_size"),
                stream_write: sym!("pa_stream_write"),
                stream_get_timing_info: sym!("pa_stream_get_timing_info"),
                stream_disconnect: sym!("pa_stream_disconnect"),
                stream_unref: sym!("pa_stream_unref"),
            })
        }
    })
    .as_ref()
}

/// What the server last reported about the stream, in seconds of sound.
#[derive(Clone, Copy, Debug)]
struct Timing {
    /// How much sound the server has taken from the stream (its read index).
    read: f64,
    /// How long a sample takes from there until it is heard: the output's latency.
    sink: f64,
    /// Whether the server was playing the stream: only then does the read index move on between reports.
    playing: bool,
    /// How long ago the server reported.
    age: f64,
}

/// Seconds of sound heard: what the server had taken, carried forward by the time since it said so while it plays, less
/// the output's latency. Not negative, and never more than was `written`.
fn heard_from(t: Timing, written: f64) -> f64 {
    let age = if t.playing && t.age.is_finite() { t.age.clamp(0.0, MAX_EXTRAPOLATION) } else { 0.0 };
    let heard = t.read + age - t.sink;
    if heard.is_finite() { heard.clamp(0.0, written.max(0.0)) } else { 0.0 }
}

/// A playback stream of interleaved 32-bit float samples.
pub(crate) struct Output {
    lib: &'static Lib,
    mainloop: Ptr,
    context: Ptr,
    stream: Ptr,
    bytes_per_second: f64,
    frame: usize,
    written: u64,
    /// The most heard so far, so it never steps back.
    heard: f64,
}

// SAFETY: the main loop, its context and its stream are used by one thread at a time, and only through `Output`, which
// that thread owns.
unsafe impl Send for Output {}

impl Output {
    /// A stream on the default device, or `None` when there is no PulseAudio (or PipeWire) server to play on.
    /// `buffer` is how much sound the server holds ahead, in seconds: it is also how late the sound is.
    pub(crate) fn open(rate: u32, channels: u8, buffer: f64, stream_name: &str) -> Option<Output> {
        let lib = lib()?;
        // SAFETY: a new main loop; `out` frees whatever was made if a later step fails.
        let mainloop = unsafe { (lib.mainloop_new)() };
        if mainloop.is_null() {
            return None;
        }
        let frame = channels as usize * 4;
        let mut out = Output {
            lib,
            mainloop,
            context: std::ptr::null_mut(),
            stream: std::ptr::null_mut(),
            bytes_per_second: rate as f64 * frame as f64,
            frame,
            written: 0,
            heard: 0.0,
        };
        let spec = SampleSpec { format: PA_SAMPLE_FLOAT32LE, rate, channels };
        let target = ((rate as f64 * frame as f64 * buffer) as u32).max(4096);
        let attr = BufferAttr { maxlength: u32::MAX, tlength: target, prebuf: u32::MAX, minreq: u32::MAX, fragsize: u32::MAX };
        let name = CString::new(stream_name).unwrap_or_default();
        // SAFETY: every pointer is valid for its call or null where libpulse allows it; the context and stream are
        // kept in `out` as soon as they exist, so its drop releases them.
        unsafe {
            out.context = (lib.context_new)((lib.mainloop_get_api)(mainloop), c"ShareX".as_ptr());
            if out.context.is_null() || (lib.context_connect)(out.context, std::ptr::null(), 0, std::ptr::null()) < 0 {
                out.log_failure("connecting");
                return None;
            }
            if !out.wait_until(|lib, o| match (lib.context_get_state)(o.context) {
                PA_CONTEXT_READY => Some(true),
                PA_CONTEXT_FAILED | PA_CONTEXT_TERMINATED => Some(false),
                _ => None,
            }) {
                out.log_failure("connecting");
                return None;
            }
            out.stream = (lib.stream_new)(out.context, name.as_ptr(), &spec, std::ptr::null());
            let flags = PA_STREAM_ADJUST_LATENCY | PA_STREAM_AUTO_TIMING_UPDATE;
            if out.stream.is_null()
                || (lib.stream_connect_playback)(out.stream, std::ptr::null(), &attr, flags, std::ptr::null(), std::ptr::null_mut()) < 0
                || !out.wait_until(|_, o| o.stream_state())
            {
                out.log_failure("opening a stream");
                return None;
            }
        }
        Some(out)
    }

    fn log_failure(&self, doing: &str) {
        // SAFETY: a live context, or none.
        let error = if self.context.is_null() { -1 } else { unsafe { (self.lib.context_errno)(self.context) } };
        log::info!("no PulseAudio server to play sound on ({doing}: error {error}): the video plays without sound");
    }

    /// Whether the stream is ready (`Some(true)`), gone (`Some(false)`) or still connecting.
    fn stream_state(&self) -> Option<bool> {
        // SAFETY: a live stream.
        match unsafe { (self.lib.stream_get_state)(self.stream) } {
            PA_STREAM_READY => Some(true),
            PA_STREAM_FAILED | PA_STREAM_TERMINATED => Some(false),
            _ => None,
        }
    }

    /// Turns the main loop, waiting for events, until `done` answers.
    fn wait_until(&mut self, done: impl Fn(&Lib, &Output) -> Option<bool>) -> bool {
        loop {
            if let Some(answer) = done(self.lib, self) {
                return answer;
            }
            // SAFETY: the main loop is live and turned by this thread only.
            if unsafe { (self.lib.mainloop_iterate)(self.mainloop, 1, std::ptr::null_mut()) } < 0 {
                return false;
            }
        }
    }

    /// Handles whatever the server sent meanwhile (its timing reports among them), without waiting.
    fn dispatch(&mut self) {
        for _ in 0..64 {
            // SAFETY: as in `wait_until`.
            if unsafe { (self.lib.mainloop_iterate)(self.mainloop, 0, std::ptr::null_mut()) } <= 0 {
                break;
            }
        }
    }

    /// Plays `samples`, blocking while the server's buffer is full. False when the stream broke.
    pub(crate) fn write(&mut self, samples: &[f32]) -> bool {
        let mut bytes: &[u8] = as_bytes(samples);
        while !bytes.is_empty() {
            if self.stream_state() != Some(true) {
                return false;
            }
            // SAFETY: a live stream.
            let room = unsafe { (self.lib.stream_writable_size)(self.stream) };
            if room == usize::MAX {
                return false;
            }
            let n = room.min(bytes.len()) / self.frame * self.frame;
            if n == 0 {
                // SAFETY: as in `wait_until`; the server's request for more wakes it.
                if unsafe { (self.lib.mainloop_iterate)(self.mainloop, 1, std::ptr::null_mut()) } < 0 {
                    return false;
                }
                continue;
            }
            // SAFETY: `bytes` is valid for `n` bytes; without a free callback libpulse copies them.
            if unsafe { (self.lib.stream_write)(self.stream, bytes.as_ptr().cast(), n, std::ptr::null(), 0, PA_SEEK_RELATIVE) } < 0 {
                return false;
            }
            self.written += n as u64;
            bytes = &bytes[n..];
        }
        self.dispatch();
        true
    }

    /// Seconds between a sample written now and when it is heard: what was written and isn't heard yet.
    pub(crate) fn latency(&mut self) -> f64 {
        self.dispatch();
        let written = self.written as f64 / self.bytes_per_second;
        // SAFETY: a live stream; the report stays valid until the main loop is turned again, and it is copied first.
        let info = unsafe { (self.lib.stream_get_timing_info)(self.stream).as_ref().map(|i| (i.timestamp.sec, i.timestamp.usec, i.sink_usec, i.playing, i.read_index, i.read_index_corrupt)) };
        if let Some((sec, usec, sink, playing, read, corrupt)) = info
            && corrupt == 0
        {
            let reported = sec as f64 + usec as f64 / 1_000_000.0;
            let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(reported, |d| d.as_secs_f64());
            let timing = Timing { read: read.max(0) as f64 / self.bytes_per_second, sink: sink as f64 / 1_000_000.0, playing: playing != 0, age: now - reported };
            self.heard = self.heard.max(heard_from(timing, written));
        }
        (written - self.heard).max(0.0)
    }
}

/// The bytes of `samples`.
fn as_bytes(samples: &[f32]) -> &[u8] {
    // SAFETY: f32 has no padding and u8 has no alignment, so the same memory read as bytes is valid for its length.
    unsafe { std::slice::from_raw_parts(samples.as_ptr().cast(), std::mem::size_of_val(samples)) }
}

impl Drop for Output {
    fn drop(&mut self) {
        // SAFETY: each is live or null and released once; disconnecting the stream drops what it had not played yet.
        unsafe {
            if !self.stream.is_null() {
                (self.lib.stream_disconnect)(self.stream);
                (self.lib.stream_unref)(self.stream);
            }
            if !self.context.is_null() {
                (self.lib.context_disconnect)(self.context);
                (self.lib.context_unref)(self.context);
            }
            (self.lib.mainloop_free)(self.mainloop);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn timing(read: f64, sink: f64, playing: bool, age: f64) -> Timing {
        Timing { read, sink, playing, age }
    }

    #[test]
    fn nothing_is_heard_before_the_outputs_latency() {
        // A 2 s output (#1745): the server has taken 1.3 s, all of it still on its way.
        assert_eq!(heard_from(timing(1.3, 2.02, true, 0.0), 1.4), 0.0);
        // Half a second after that report the first of it is still 0.2 s away.
        assert_eq!(heard_from(timing(1.3, 2.02, true, 0.5), 1.9), 0.0);
        // Then it is heard from about 2.02 s after the server started taking it.
        assert!((heard_from(timing(1.3, 2.02, true, 0.9), 2.2) - 0.18).abs() < 1e-9);
        assert!((heard_from(timing(2.6, 2.02, true, 0.0), 2.7) - 0.58).abs() < 1e-9);
    }

    #[test]
    fn a_low_latency_output_is_heard_at_once() {
        assert!((heard_from(timing(0.05, 0.03, true, 0.0), 0.15) - 0.02).abs() < 1e-9);
        assert!((heard_from(timing(0.05, 0.03, true, 0.04), 0.17) - 0.06).abs() < 1e-9);
    }

    #[test]
    fn the_report_is_carried_forward_only_while_playing() {
        // Before the server starts (the buffer is filling) time passing moves nothing.
        assert_eq!(heard_from(timing(0.0, 0.03, false, 1.0), 0.1), 0.0);
        assert!((heard_from(timing(0.5, 0.03, false, 1.0), 0.6) - 0.47).abs() < 1e-9);
        // A clock that went back counts as no time; a stalled server as at most a couple of seconds.
        assert!((heard_from(timing(0.5, 0.03, true, -3.0), 0.6) - 0.47).abs() < 1e-9);
        assert!((heard_from(timing(10.0, 0.03, true, 60.0), 100.0) - (10.0 + MAX_EXTRAPOLATION - 0.03)).abs() < 1e-9);
    }

    #[test]
    fn what_was_not_written_is_not_heard() {
        // The stream ran dry: the server's clock runs on, but only what was written can be heard.
        assert_eq!(heard_from(timing(3.0, 0.03, true, 1.0), 3.0), 3.0);
        assert_eq!(heard_from(timing(0.1, 0.0, true, 0.0), -1.0), 0.0);
    }

    #[test]
    fn nonsense_counts_as_nothing_heard() {
        for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            assert_eq!(heard_from(timing(bad, 0.03, true, 0.0), 1.0), 0.0, "{bad}");
            assert_eq!(heard_from(timing(0.5, bad, true, 0.0), 1.0), 0.0, "{bad}");
            assert!((heard_from(timing(0.5, 0.03, true, bad), 1.0) - 0.47).abs() < 1e-9, "{bad}");
        }
    }
}
