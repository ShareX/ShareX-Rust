//! Linux: the FFmpeg executable ShareX already needs (screen recording, the trimmer's export) decodes, and PulseAudio's
//! simple API ([`super::pulse`]) plays the sound. C# ShareX has no player on Linux (`WindowsMediaPlayer.LoadAsync`
//! throws `PlatformNotSupportedException`); this goes further so the Video player and the Video trimmer work there.
//!
//! - Opening runs `ffmpeg -i` once and reads its report ([`crate::ffmpeg_info`]).
//! - Paused, a seek or a frame step decodes one frame with an `ffmpeg` of its own.
//! - Playing is a session: one `ffmpeg` writes BGRA frames to a pipe, another writes float samples for PulseAudio.
//!   The sound's clock (samples played minus the server's latency) paces the pictures; without sound, the wall clock.
//!   Pausing ends the session, playing starts a new one where the last stopped.
//!
//! As on Windows, every call returns at once: an engine thread takes the commands and runs the processes.

use super::pulse::Output;
use crate::ffmpeg_info::{self, Probe};
use crate::{Frame, MediaInfo, Status};
use anyhow::{Context, Result, anyhow, bail};
use std::ffi::OsString;
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdout, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

pub const SUPPORTED: bool = true;

/// The sound PulseAudio gets: 48 kHz stereo floats, whatever the file has.
const RATE: u32 = 48_000;
const CHANNELS: u8 = 2;
/// Sound held ahead by the server, in seconds: short, so pausing and seeking are heard at once.
const AUDIO_BUFFER: f64 = 0.1;
/// Frames of sound read and written at a time (about 21 ms).
const AUDIO_CHUNK: usize = 1024;
/// Frame rate assumed when FFmpeg reports none.
const DEFAULT_FPS: f64 = 30.0;

enum Op {
    Play,
    Pause,
    Seek(f64),
    Step(bool),
    Volume(f64),
    Muted(bool),
    Close,
}

#[derive(Default)]
struct Shared {
    status: Status,
    playing: bool,
    ended: bool,
    position: f64,
    frame: Option<Frame>,
    /// When the frame shown last was in the video (a frame step moves from here).
    shown: f64,
    /// The session allowed to hand frames in; older sessions' late frames are dropped.
    generation: u64,
    version: u64,
}

type State = Arc<Mutex<Shared>>;

fn lock(state: &State) -> std::sync::MutexGuard<'_, Shared> {
    state.lock().unwrap_or_else(|e| e.into_inner())
}

fn update(state: &State, f: impl FnOnce(&mut Shared)) {
    let mut s = lock(state);
    f(&mut s);
    s.version += 1;
}

pub struct Player {
    ops: Sender<Op>,
    shared: State,
}

impl Player {
    pub fn open(path: &Path, ffmpeg: &Path) -> Result<Player> {
        anyhow::ensure!(path.is_file(), "{} does not exist", path.display());
        let (ops, rx) = channel();
        let shared = State::default();
        let state = shared.clone();
        let (path, ffmpeg) = (path.to_path_buf(), ffmpeg.to_path_buf());
        std::thread::Builder::new()
            .name("media-ffmpeg".into())
            .spawn(move || {
                if let Err(e) = run(&path, &ffmpeg, &rx, &state) {
                    log::warn!("video playback failed: {e:#}");
                    update(&state, |s| {
                        if !matches!(s.status, Status::Invalid) {
                            s.status = Status::Failed(format!("{e:#}"));
                        }
                        s.playing = false;
                    });
                }
            })
            .context("starting the playback thread")?;
        Ok(Player { ops, shared })
    }

    fn send(&self, op: Op) {
        let _ = self.ops.send(op);
    }

    pub fn status(&self) -> Status {
        lock(&self.shared).status.clone()
    }

    pub fn play(&self) {
        self.send(Op::Play);
    }

    pub fn pause(&self) {
        self.send(Op::Pause);
    }

    pub fn is_playing(&self) -> bool {
        lock(&self.shared).playing
    }

    pub fn is_ended(&self) -> bool {
        lock(&self.shared).ended
    }

    pub fn position(&self) -> f64 {
        lock(&self.shared).position
    }

    pub fn seek(&self, seconds: f64) {
        self.send(Op::Seek(seconds));
    }

    pub fn step(&self, forward: bool) {
        self.send(Op::Step(forward));
    }

    pub fn set_volume(&self, volume: f64) {
        self.send(Op::Volume(volume));
    }

    pub fn set_muted(&self, muted: bool) {
        self.send(Op::Muted(muted));
    }

    pub fn take_frame(&self) -> Option<Frame> {
        lock(&self.shared).frame.take()
    }

    pub fn version(&self) -> u64 {
        lock(&self.shared).version
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        self.send(Op::Close);
    }
}

/// A child process killed and reaped when dropped, which another thread may kill early through its slot.
type Slot = Arc<Mutex<Option<Child>>>;

fn kill(slot: &Slot) {
    if let Some(child) = slot.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        let _ = child.kill();
    }
}

fn reap(slot: &Slot) {
    if let Some(mut child) = slot.lock().unwrap_or_else(|e| e.into_inner()).take() {
        let _ = child.kill();
        let _ = child.wait();
    }
}

/// Fills `buf` from `from`; false at the end of the stream (a partial last block is dropped).
fn read_full(from: &mut impl Read, buf: &mut [u8]) -> std::io::Result<bool> {
    let mut filled = 0;
    while filled < buf.len() {
        match from.read(&mut buf[filled..]) {
            Ok(0) => return Ok(false),
            Ok(n) => filled += n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    Ok(true)
}

/// A file FFmpeg can read, and what it said about it.
struct Source {
    ffmpeg: PathBuf,
    /// `file:<path>`, so a name with a colon is not taken for a protocol.
    input: OsString,
    probe: Probe,
    video: usize,
    duration: f64,
    fps: f64,
}

impl Source {
    /// `ffmpeg -i`, read. An error when FFmpeg is missing or cannot read the file; `Ok(None)` when the file has no
    /// picture or no length (`VideoTrimmer_InvalidVideo`).
    fn open(path: &Path, ffmpeg: &Path) -> Result<Option<Source>> {
        let mut input = OsString::from("file:");
        input.push(path.as_os_str());
        let output = Command::new(ffmpeg)
            .args(["-nostdin", "-hide_banner", "-i"])
            .arg(&input)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .output()
            .map_err(|e| match e.kind() {
                std::io::ErrorKind::NotFound => anyhow!("FFmpeg was not found at {}", ffmpeg.display()),
                _ => anyhow!("running FFmpeg ({}): {e}", ffmpeg.display()),
            })?;
        let text = String::from_utf8_lossy(&output.stderr);
        let Some(probe) = ffmpeg_info::parse(&text) else {
            // FFmpeg's own reason, without the input name it starts with.
            let reason = text.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("FFmpeg could not read the file");
            let reason = reason.rsplit_once(": ").map_or(reason, |(_, r)| r);
            bail!("{}", reason.trim());
        };
        let (Some(video), Some(duration)) = (probe.video, probe.duration) else { return Ok(None) };
        if duration <= 0.0 || probe.width == 0 || probe.height == 0 {
            return Ok(None);
        }
        let fps = if probe.fps > 0.0 { probe.fps } else { DEFAULT_FPS };
        Ok(Some(Source { ffmpeg: ffmpeg.to_path_buf(), input, probe, video, duration, fps }))
    }

    /// `ffmpeg` started at `start` seconds (an accurate seek: decoding begins at the key frame before and frames before
    /// `start` are dropped).
    fn command(&self, start: f64, loglevel: &str) -> Command {
        let mut c = Command::new(&self.ffmpeg);
        c.args(["-nostdin", "-hide_banner", "-nostats", "-loglevel", loglevel, "-ss", &format!("{:.6}", start.max(0.0)), "-i"])
            .arg(&self.input)
            .stdin(Stdio::null());
        c
    }

    /// Decodes from the first frame at or after `start`, `limit` frames at most, scaled to `size`, and hands each
    /// to `each` with its time in the video until it answers false. The number of frames decoded, or FFmpeg's error
    /// when it gave none.
    fn decode(&self, start: f64, limit: Option<u32>, size: (u32, u32), slot: &Slot, mut each: impl FnMut(Frame) -> bool) -> Result<usize> {
        let start = start.max(0.0);
        let mut c = self.command(start, "level+info");
        c.args(["-map", &format!("0:v:{}", self.video), "-an", "-sn", "-dn"]);
        if let Some(n) = limit {
            c.args(["-frames:v", &n.to_string()]);
        }
        // `showinfo` reports each frame's time; the scale is a no-op unless the size changes mid-stream.
        c.args(["-vf", &format!("showinfo,scale={}:{}:flags=bilinear", size.0, size.1), "-fps_mode", "passthrough", "-f", "rawvideo", "-pix_fmt", "bgra", "pipe:1"]);
        c.stdout(Stdio::piped()).stderr(Stdio::piped());
        let mut child = c.spawn().with_context(|| format!("running FFmpeg ({})", self.ffmpeg.display()))?;
        let mut stdout = child.stdout.take().context("FFmpeg's output")?;
        let stderr = child.stderr.take().context("FFmpeg's messages")?;
        *slot.lock().unwrap_or_else(|e| e.into_inner()) = Some(child);
        let (times, times_rx) = channel();
        let messages = std::thread::spawn(move || {
            let mut error = String::new();
            for line in BufReader::new(stderr).lines().map_while(Result::ok) {
                if let Some(t) = ffmpeg_info::showinfo_time(&line) {
                    let _ = times.send(t);
                } else if let Some(i) = line.find("[error] ").or_else(|| line.find("[fatal] ")) {
                    error = line[i + 8..].trim().to_owned();
                }
            }
            error
        });
        let result = self.read_frames(&mut stdout, &times_rx, start, size, &mut each);
        reap(slot);
        drop(stdout);
        let error = messages.join().unwrap_or_default();
        match result {
            Ok(0) if !error.is_empty() => bail!("{error}"),
            other => other,
        }
    }

    fn read_frames(&self, stdout: &mut ChildStdout, times: &Receiver<f64>, start: f64, size: (u32, u32), each: &mut impl FnMut(Frame) -> bool) -> Result<usize> {
        let bytes = size.0 as usize * size.1 as usize * 4;
        let mut count = 0;
        let mut last = start - 1.0 / self.fps;
        loop {
            let mut bgra = vec![0u8; bytes];
            if !read_full(stdout, &mut bgra).context("reading frames from FFmpeg")? {
                return Ok(count);
            }
            // `showinfo` prints before the frame is written, so its time is there already or about to be.
            let position = times.recv_timeout(Duration::from_secs(2)).map(|t| start + t).unwrap_or(last + 1.0 / self.fps);
            last = position;
            // Video is opaque, as on Windows.
            for px in bgra.as_chunks_mut::<4>().0 {
                px[3] = 255;
            }
            count += 1;
            if !each(Frame { width: size.0, height: size.1, bgra, position }) {
                return Ok(count);
            }
        }
    }

    /// The first frame at or after `t`, at the video's size.
    fn first_at(&self, t: f64) -> Result<Option<Frame>> {
        let mut found = None;
        self.decode(t, Some(1), (self.probe.width, self.probe.height), &Slot::default(), |f| {
            found = Some(f);
            false
        })?;
        Ok(found)
    }

    /// The frame shown at `t`: the last one starting at or before it (one frame back, then the first after that).
    fn still(&self, t: f64) -> Result<Option<Frame>> {
        let size = (self.probe.width, self.probe.height);
        let slot = Slot::default();
        let mut found = self.first_at(t - 1.0 / self.fps + 0.001)?;
        if found.is_none() {
            // Past the last frame (a seek to the end): the last frame there is.
            self.decode(t - 2.0, None, size, &slot, |f| {
                found = Some(f);
                true
            })?;
        }
        Ok(found)
    }
}

/// The time playback is at: frozen until the sound (or the first picture) starts, then running.
#[derive(Default)]
struct Clock(Mutex<Option<(f64, Instant)>>);

impl Clock {
    fn now(&self) -> Option<f64> {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).map(|(at, since)| at + since.elapsed().as_secs_f64())
    }

    fn run_from(&self, at: f64) {
        *self.0.lock().unwrap_or_else(|e| e.into_inner()) = Some((at, Instant::now()));
    }

    /// Follows the sound: moves only when it drifted more than a few milliseconds, so pictures don't jitter.
    fn follow(&self, at: f64) {
        let mut c = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let drift = c.map_or(f64::INFINITY, |(a, s)| (a + s.elapsed().as_secs_f64() - at).abs());
        if drift > 0.015 {
            *c = Some((at, Instant::now()));
        }
    }
}

/// The volume and mute the sound thread applies, shared with the engine.
#[derive(Default)]
struct Gain {
    volume: AtomicU64,
    muted: AtomicBool,
}

impl Gain {
    fn get(&self) -> f32 {
        if self.muted.load(Ordering::Relaxed) { 0.0 } else { f64::from_bits(self.volume.load(Ordering::Relaxed)) as f32 }
    }
}

/// Playback from one place: the picture and sound processes and their threads.
struct Session {
    start: f64,
    stop: Arc<AtomicBool>,
    clock: Arc<Clock>,
    slots: Vec<Slot>,
    threads: Vec<JoinHandle<()>>,
    /// Set when the pictures ran out, with the last one's time.
    video_end: Arc<Mutex<Option<Result<f64, String>>>>,
    /// The highest position reported, so it never steps back.
    reported: f64,
}

impl Session {
    fn start(source: &Arc<Source>, at: f64, gain: &Arc<Gain>, state: &State) -> Session {
        let generation = {
            let mut s = lock(state);
            s.generation += 1;
            s.generation
        };
        let stop = Arc::new(AtomicBool::new(false));
        let clock = Arc::new(Clock::default());
        let video_end = Arc::new(Mutex::new(None));
        let (video_slot, audio_slot) = (Slot::default(), Slot::default());
        // Sound first, so the server is ready by the first picture. Without sound the first picture starts the clock.
        let sound = source.probe.has_audio.then(|| Output::open(RATE, CHANNELS, AUDIO_BUFFER, "Video")).flatten();
        let has_sound = sound.is_some();
        let mut threads = Vec::new();
        if let Some(out) = sound {
            let (source, stop, clock, gain, slot) = (source.clone(), stop.clone(), clock.clone(), gain.clone(), audio_slot.clone());
            threads.push(std::thread::spawn(move || play_sound(&source, at, out, &stop, &clock, &gain, &slot)));
        }
        {
            let (source, stop, clock, state, slot, end) = (source.clone(), stop.clone(), clock.clone(), state.clone(), video_slot.clone(), video_end.clone());
            threads.push(std::thread::spawn(move || {
                let size = (source.probe.width, source.probe.height);
                let first = Instant::now();
                let mut last = at;
                let result = source.decode(at - 1.0 / source.fps + 0.001, None, size, &slot, |frame| {
                    let due = frame.position;
                    loop {
                        if stop.load(Ordering::Relaxed) {
                            return false;
                        }
                        match clock.now() {
                            Some(now) if now + 0.002 >= due => break,
                            Some(now) => std::thread::sleep(Duration::from_secs_f64((due - now).min(0.01))),
                            None if !has_sound || first.elapsed() > Duration::from_millis(1500) => clock.run_from(at),
                            None => std::thread::sleep(Duration::from_millis(2)),
                        }
                    }
                    last = due;
                    let mut s = lock(&state);
                    if s.generation != generation {
                        return false;
                    }
                    s.shown = due;
                    s.frame = Some(frame);
                    s.version += 1;
                    true
                });
                if !stop.load(Ordering::Relaxed) {
                    *end.lock().unwrap_or_else(|e| e.into_inner()) = Some(result.map(|_| last).map_err(|e| format!("{e:#}")));
                }
            }));
        }
        Session { start: at, stop, clock, slots: vec![video_slot, audio_slot], threads, video_end, reported: at }
    }

    fn position(&mut self, duration: f64) -> f64 {
        let now = self.clock.now().unwrap_or(self.start).clamp(0.0, duration);
        self.reported = self.reported.max(now);
        self.reported
    }

    /// The pictures ran out and the last one has had its time: `Ok(())` at the end, or FFmpeg's error.
    fn finished(&self, fps: f64) -> Option<Result<(), String>> {
        match self.video_end.lock().unwrap_or_else(|e| e.into_inner()).clone()? {
            Ok(last) => (self.clock.now().is_none_or(|now| now >= last + 1.0 / fps)).then_some(Ok(())),
            Err(e) => Some(Err(e)),
        }
    }

    fn end(self, state: &State) {
        self.stop.store(true, Ordering::Relaxed);
        lock(state).generation += 1;
        for slot in &self.slots {
            kill(slot);
        }
        for t in self.threads {
            let _ = t.join();
        }
    }
}

/// The sound thread: FFmpeg's samples, at the volume asked for, into PulseAudio; the clock follows what is heard.
fn play_sound(source: &Source, at: f64, mut out: Output, stop: &AtomicBool, clock: &Clock, gain: &Gain, slot: &Slot) {
    let mut c = source.command(at, "error");
    c.args(["-map", "0:a:0", "-vn", "-sn", "-dn", "-f", "f32le", "-ac", &CHANNELS.to_string(), "-ar", &RATE.to_string(), "pipe:1"]);
    c.stdout(Stdio::piped()).stderr(Stdio::null());
    let mut stdout = match c.spawn() {
        Ok(mut child) => {
            let stdout = child.stdout.take();
            *slot.lock().unwrap_or_else(|e| e.into_inner()) = Some(child);
            stdout
        }
        Err(e) => {
            log::warn!("decoding the sound failed: {e}");
            None
        }
    };
    let channels = CHANNELS as usize;
    let mut bytes = vec![0u8; AUDIO_CHUNK * channels * 4];
    let mut samples = vec![0f32; AUDIO_CHUNK * channels];
    let mut written = 0usize;
    while let Some(pipe) = stdout.as_mut()
        && !stop.load(Ordering::Relaxed)
    {
        // The last block may be short: keep whole sample frames.
        let mut filled = 0;
        while filled < bytes.len() {
            match pipe.read(&mut bytes[filled..]) {
                Ok(0) | Err(_) => break,
                Ok(n) => filled += n,
            }
        }
        let frames = filled / (4 * channels);
        if frames == 0 {
            break;
        }
        let level = gain.get();
        for (s, b) in samples.iter_mut().zip(bytes[..frames * channels * 4].as_chunks::<4>().0) {
            *s = f32::from_le_bytes(*b) * level;
        }
        if stop.load(Ordering::Relaxed) || !out.write(&samples[..frames * channels]) {
            break;
        }
        written += frames;
        let heard = written as f64 / RATE as f64 - out.latency();
        if heard > 0.0 {
            clock.follow(at + heard);
        }
    }
    reap(slot);
    if !stop.load(Ordering::Relaxed) {
        // Let the last of the sound play out before the stream goes, checking for a pause meanwhile.
        let until = Instant::now() + Duration::from_secs_f64(out.latency().min(1.0));
        while Instant::now() < until && !stop.load(Ordering::Relaxed) {
            std::thread::sleep(Duration::from_millis(10));
        }
    }
    if written == 0 && clock.now().is_none() {
        clock.run_from(at);
    }
}

fn run(path: &Path, ffmpeg: &Path, ops: &Receiver<Op>, state: &State) -> Result<()> {
    let Some(source) = Source::open(path, ffmpeg)? else {
        update(state, |s| s.status = Status::Invalid);
        bail!("not a playable video");
    };
    let source = Arc::new(source);
    let duration = source.duration;
    let info = MediaInfo { duration, width: source.probe.width, height: source.probe.height };
    let gain = Arc::new(Gain { volume: AtomicU64::new(1f64.to_bits()), muted: AtomicBool::new(false) });
    let mut session: Option<Session> = None;
    let mut position = 0.0;
    let mut ended = false;

    // Paused at the start, showing the first frame, as the media engine does.
    let first = source.still(0.0)?;
    update(state, |s| {
        if let Some(f) = first {
            s.shown = f.position;
            s.frame = Some(f);
        }
        s.status = Status::Ready(info);
    });

    let show_still = |t: f64| match source.still(t) {
        Ok(Some(f)) => {
            let shown = f.position;
            update(state, |s| {
                s.shown = shown;
                s.frame = Some(f);
            });
            Some(shown)
        }
        Ok(None) => None,
        Err(e) => {
            log::debug!("decoding a frame at {t:.3}s failed: {e:#}");
            None
        }
    };

    loop {
        // Every command waiting, taken together: a run of seeks becomes the last one, as `RunPendingOperation` does.
        let wait = if session.is_some() { Duration::from_millis(5) } else { Duration::from_millis(20) };
        let mut batch = Vec::new();
        match ops.recv_timeout(wait) {
            Ok(op) => batch.push(op),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => batch.push(Op::Close),
        }
        batch.extend(ops.try_iter());
        let (mut play, mut seek, mut steps) = (None, None, 0i32);
        for op in batch {
            match op {
                Op::Close => {
                    if let Some(s) = session.take() {
                        s.end(state);
                    }
                    return Ok(());
                }
                Op::Play => play = Some(true),
                Op::Pause => play = Some(false),
                Op::Seek(t) => {
                    seek = Some(t);
                    steps = 0;
                }
                Op::Step(forward) => {
                    play = Some(false);
                    steps = (steps + if forward { 1 } else { -1 }).clamp(-60, 60);
                }
                Op::Volume(v) => gain.volume.store(v.to_bits(), Ordering::Relaxed),
                Op::Muted(m) => gain.muted.store(m, Ordering::Relaxed),
            }
        }
        let playing = play.unwrap_or(session.is_some());
        let stop = |session: &mut Option<Session>, position: &mut f64| {
            if let Some(mut s) = session.take() {
                *position = s.position(duration);
                s.end(state);
            }
        };

        if let Some(t) = seek {
            // Seeking exactly to the end has no frame to show; stop just before it.
            let t = if t.is_finite() { t.clamp(0.0, (duration - 0.000001).max(0.0)) } else { 0.0 };
            stop(&mut session, &mut position);
            position = t;
            ended = false;
            if playing {
                session = Some(Session::start(&source, t, &gain, state));
            } else {
                show_still(t);
            }
        } else if steps != 0 {
            stop(&mut session, &mut position);
            ended = false;
            let shown = lock(state).shown;
            // `n` frames on is the first frame at or after half a frame before it, the same either way.
            let target = shown + (steps as f64 - 0.5) / source.fps;
            if let Some(f) = source.first_at(target.max(0.0)).ok().flatten() {
                let at = f.position.clamp(0.0, duration);
                update(state, |s| {
                    s.shown = f.position;
                    s.frame = Some(f);
                });
                position = at;
            }
        } else if playing && session.is_none() {
            if ended || position >= duration - 0.001 {
                position = 0.0;
            }
            ended = false;
            session = Some(Session::start(&source, position, &gain, state));
        } else if !playing && session.is_some() {
            stop(&mut session, &mut position);
        }

        if let Some(s) = session.as_mut() {
            position = s.position(duration);
            if let Some(done) = s.finished(source.fps) {
                stop(&mut session, &mut position);
                if let Err(e) = done {
                    bail!("{e}");
                }
                ended = true;
                position = duration;
            }
        }
        let is_playing = session.is_some();
        let mut s = lock(state);
        if s.position != position || s.playing != is_playing || s.ended != ended {
            s.position = position;
            s.playing = is_playing;
            s.ended = ended;
            s.version += 1;
        }
    }
}

/// `NativeVideoThumbnails.CreateAsync` through FFmpeg: for each time, the first frame at or after it, scaled to fit
/// `max` as the Windows reader scales. A few FFmpegs run at once.
pub fn thumbnails(path: &Path, ffmpeg: &Path, duration: f64, count: usize, max: (u32, u32), cancel: &AtomicBool) -> Result<Vec<Frame>> {
    let source = Source::open(path, ffmpeg)?.ok_or_else(|| anyhow!("not a playable video"))?;
    let (width, height) = (source.probe.width, source.probe.height);
    let scale = (max.0 as f64 / width as f64).min(max.1 as f64 / height as f64);
    let tw = (((width as f64 * scale) as u32) & !1).max(2);
    let th = (((height as f64 * scale) as u32) & !1).max(2);
    let results: Vec<Mutex<Option<Frame>>> = (0..count).map(|_| Mutex::new(None)).collect();
    let next = std::sync::atomic::AtomicUsize::new(0);
    std::thread::scope(|scope| {
        for _ in 0..count.clamp(1, 4) {
            scope.spawn(|| {
                while !cancel.load(Ordering::Relaxed) {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    if i >= count {
                        break;
                    }
                    let target = duration * i as f64 / count as f64;
                    let slot = Slot::default();
                    let mut found = None;
                    let decoded = source.decode(target, Some(1), (tw, th), &slot, |mut f| {
                        f.position = target;
                        found = Some(f);
                        false
                    });
                    if let Err(e) = decoded {
                        log::debug!("a filmstrip frame at {target:.3}s failed: {e:#}");
                    }
                    *results[i].lock().unwrap_or_else(|e| e.into_inner()) = found;
                }
            });
        }
    });
    anyhow::ensure!(!cancel.load(Ordering::Relaxed), "cancelled");
    Ok(results.into_iter().map_while(|r| r.into_inner().unwrap_or_else(|e| e.into_inner())).collect())
}
