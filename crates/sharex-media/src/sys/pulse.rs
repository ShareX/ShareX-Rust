//! Sound output on Linux through PulseAudio's simple API (`libpulse-simple.so.0`), which PipeWire desktops serve
//! too (`pipewire-pulse`). The library is opened at run time, so ShareX starts and plays pictures without it; the
//! video is then silent.

use std::ffi::{CString, c_char, c_int, c_void};
use std::sync::OnceLock;

unsafe extern "C" {
    fn dlopen(file: *const c_char, mode: c_int) -> *mut c_void;
    fn dlsym(handle: *mut c_void, name: *const c_char) -> *mut c_void;
}

const RTLD_NOW: c_int = 2;
const PA_STREAM_PLAYBACK: c_int = 1;
const PA_SAMPLE_FLOAT32LE: c_int = 5;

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

type New = unsafe extern "C" fn(
    server: *const c_char,
    name: *const c_char,
    dir: c_int,
    dev: *const c_char,
    stream_name: *const c_char,
    ss: *const SampleSpec,
    map: *const c_void,
    attr: *const BufferAttr,
    error: *mut c_int,
) -> *mut c_void;
type Write = unsafe extern "C" fn(s: *mut c_void, data: *const c_void, bytes: usize, error: *mut c_int) -> c_int;
type Latency = unsafe extern "C" fn(s: *mut c_void, error: *mut c_int) -> u64;
type Free = unsafe extern "C" fn(s: *mut c_void);

struct Lib {
    new: New,
    write: Write,
    latency: Latency,
    free: Free,
}

fn lib() -> Option<&'static Lib> {
    static LIB: OnceLock<Option<Lib>> = OnceLock::new();
    LIB.get_or_init(|| {
        // SAFETY: dlopen and dlsym with NUL-terminated names; each symbol is cast to the type libpulse declares for it,
        // and the library stays loaded for the life of the process.
        unsafe {
            let handle = dlopen(c"libpulse-simple.so.0".as_ptr(), RTLD_NOW);
            if handle.is_null() {
                log::info!("libpulse-simple.so.0 is not installed: videos play without sound");
                return None;
            }
            let get = |name: &std::ffi::CStr| {
                let p = dlsym(handle, name.as_ptr());
                (!p.is_null()).then_some(p)
            };
            Some(Lib {
                new: std::mem::transmute::<*mut c_void, New>(get(c"pa_simple_new")?),
                write: std::mem::transmute::<*mut c_void, Write>(get(c"pa_simple_write")?),
                latency: std::mem::transmute::<*mut c_void, Latency>(get(c"pa_simple_get_latency")?),
                free: std::mem::transmute::<*mut c_void, Free>(get(c"pa_simple_free")?),
            })
        }
    })
    .as_ref()
}

/// A playback stream of interleaved 32-bit float samples.
pub(crate) struct Output {
    lib: &'static Lib,
    stream: *mut c_void,
}

// SAFETY: a pa_simple connection may be used from any one thread at a time; `Output` is owned by one thread.
unsafe impl Send for Output {}

impl Output {
    /// A stream on the default device, or `None` when there is no PulseAudio (or PipeWire) server to play on.
    /// `buffer` is how much sound the server holds ahead, in seconds: it is also how late the sound is.
    pub(crate) fn open(rate: u32, channels: u8, buffer: f64, stream_name: &str) -> Option<Output> {
        let lib = lib()?;
        let spec = SampleSpec { format: PA_SAMPLE_FLOAT32LE, rate, channels };
        let target = ((rate as f64 * channels as f64 * 4.0 * buffer) as u32).max(4096);
        let attr = BufferAttr { maxlength: u32::MAX, tlength: target, prebuf: u32::MAX, minreq: u32::MAX, fragsize: u32::MAX };
        let name = CString::new(stream_name).unwrap_or_default();
        let mut error = 0;
        // SAFETY: every pointer is valid for the call or null where libpulse allows it.
        let stream = unsafe {
            (lib.new)(std::ptr::null(), c"ShareX".as_ptr(), PA_STREAM_PLAYBACK, std::ptr::null(), name.as_ptr(), &spec, std::ptr::null(), &attr, &mut error)
        };
        if stream.is_null() {
            log::info!("no PulseAudio server to play sound on (error {error}): the video plays without sound");
            return None;
        }
        Some(Output { lib, stream })
    }

    /// Plays `samples`, blocking while the server's buffer is full. False when the stream broke.
    pub(crate) fn write(&mut self, samples: &[f32]) -> bool {
        let mut error = 0;
        // SAFETY: `samples` is valid for its length in bytes.
        unsafe { (self.lib.write)(self.stream, samples.as_ptr().cast(), std::mem::size_of_val(samples), &mut error) == 0 }
    }

    /// Seconds between a sample written now and when it is heard.
    pub(crate) fn latency(&mut self) -> f64 {
        let mut error = 0;
        // SAFETY: a live stream.
        let micros = unsafe { (self.lib.latency)(self.stream, &mut error) };
        if micros == u64::MAX { 0.0 } else { micros as f64 / 1_000_000.0 }
    }
}

impl Drop for Output {
    fn drop(&mut self) {
        // SAFETY: the stream is live and dropped once; freeing it drops what it had not played yet.
        unsafe { (self.lib.free)(self.stream) }
    }
}
