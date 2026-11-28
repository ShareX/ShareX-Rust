//! Windows: Media Foundation's media engine in frame server mode (`WindowsMediaPlayer`). The engine lives on a thread of
//! its own (an MTA): commands reach it through a channel, its events through another, and the newest frame is copied
//! out through a WIC bitmap into shared state. As in ShareX, seeks and frame steps run one at a time; the next waits
//! for the engine to report the last one done.

use crate::{Frame, MediaInfo, Status};
use anyhow::{anyhow, Context, Result};
use std::path::Path;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use windows::core::{implement, Interface, BSTR};
use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_WICPixelFormat32bppBGRA, IWICBitmap, IWICImagingFactory, WICBitmapCacheOnDemand, WICBitmapLockRead, WICRect,
};
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED};

pub const SUPPORTED: bool = true;

enum Command {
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
}

pub struct Player {
    commands: Sender<Command>,
    shared: Arc<Mutex<Shared>>,
}

#[implement(IMFMediaEngineNotify)]
struct Notify {
    events: Mutex<Sender<u32>>,
}

impl IMFMediaEngineNotify_Impl for Notify_Impl {
    /// Media Foundation holds its own lock here: the engine is never called back from this, only told about it.
    fn EventNotify(&self, event: u32, _param1: usize, _param2: u32) -> windows_core::Result<()> {
        if let Ok(tx) = self.events.lock() {
            let _ = tx.send(event);
        }
        Ok(())
    }
}

impl Player {
    pub fn open(path: &Path) -> Result<Player> {
        anyhow::ensure!(path.is_file(), "{} does not exist", path.display());
        let (commands, rx) = channel();
        let shared = Arc::new(Mutex::new(Shared::default()));
        let state = shared.clone();
        let url = path.to_string_lossy().into_owned();
        std::thread::Builder::new()
            .name("media-engine".into())
            .spawn(move || {
                if let Err(e) = run(&url, rx, &state) {
                    log::warn!("video playback failed: {e:#}");
                    if let Ok(mut s) = state.lock() {
                        s.status = Status::Failed(e.to_string());
                        s.playing = false;
                    }
                }
            })
            .context("starting the media engine thread")?;
        Ok(Player { commands, shared })
    }

    fn send(&self, c: Command) {
        let _ = self.commands.send(c);
    }

    fn read<T>(&self, f: impl FnOnce(&Shared) -> T) -> T {
        f(&self.shared.lock().unwrap_or_else(|e| e.into_inner()))
    }

    pub fn status(&self) -> Status {
        self.read(|s| s.status.clone())
    }

    pub fn play(&self) {
        self.send(Command::Play);
    }

    pub fn pause(&self) {
        self.send(Command::Pause);
    }

    pub fn is_playing(&self) -> bool {
        self.read(|s| s.playing)
    }

    pub fn is_ended(&self) -> bool {
        self.read(|s| s.ended)
    }

    pub fn position(&self) -> f64 {
        self.read(|s| s.position)
    }

    pub fn seek(&self, seconds: f64) {
        self.send(Command::Seek(seconds));
    }

    pub fn step(&self, forward: bool) {
        self.send(Command::Step(forward));
    }

    pub fn set_volume(&self, volume: f64) {
        self.send(Command::Volume(volume));
    }

    pub fn set_muted(&self, muted: bool) {
        self.send(Command::Muted(muted));
    }

    pub fn take_frame(&self) -> Option<Frame> {
        self.shared.lock().ok()?.frame.take()
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        self.send(Command::Close);
    }
}

/// COM and Media Foundation for the engine thread.
struct Session;

impl Session {
    fn start() -> Result<Session> {
        unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED).ok().context("CoInitializeEx")?;
            if let Err(e) = MFStartup(MF_VERSION, MFSTARTUP_FULL) {
                CoUninitialize();
                return Err(e).context("MFStartup");
            }
        }
        Ok(Session)
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        unsafe {
            let _ = MFShutdown();
            CoUninitialize();
        }
    }
}

/// The WIC bitmap frames are copied into, at the video's size.
struct Target {
    bitmap: IWICBitmap,
    width: u32,
    height: u32,
}

impl Target {
    fn new(factory: &IWICImagingFactory, width: u32, height: u32) -> Result<Target> {
        let bitmap = unsafe { factory.CreateBitmap(width, height, &GUID_WICPixelFormat32bppBGRA, WICBitmapCacheOnDemand) }.context("CreateBitmap")?;
        Ok(Target { bitmap, width, height })
    }

    /// `TransferVideoFrame` into the bitmap, then its pixels.
    fn grab(&self, engine: &IMFMediaEngine, position: f64) -> Result<Frame> {
        let rect = RECT { left: 0, top: 0, right: self.width as i32, bottom: self.height as i32 };
        unsafe { engine.TransferVideoFrame(&self.bitmap, None, &rect, None) }.context("TransferVideoFrame")?;
        let lock_rect = WICRect { X: 0, Y: 0, Width: self.width as i32, Height: self.height as i32 };
        let lock = unsafe { self.bitmap.Lock(&lock_rect, WICBitmapLockRead.0 as u32) }.context("Lock")?;
        let stride = unsafe { lock.GetStride() }? as usize;
        let mut size = 0u32;
        let mut data = std::ptr::null_mut();
        unsafe { lock.GetDataPointer(&mut size, &mut data) }.context("GetDataPointer")?;
        let row = self.width as usize * 4;
        anyhow::ensure!(!data.is_null() && stride >= row && size as usize >= stride * (self.height as usize - 1) + row, "frame buffer too small");
        let mut bgra = Vec::with_capacity(row * self.height as usize);
        for y in 0..self.height as usize {
            // SAFETY: the lock holds the buffer for `size` bytes, checked above for every row.
            let line = unsafe { std::slice::from_raw_parts(data.add(y * stride), row) };
            bgra.extend_from_slice(line);
        }
        // The engine leaves alpha at 0 in BGRX output; video is opaque.
        for px in bgra.chunks_exact_mut(4) {
            px[3] = 255;
        }
        Ok(Frame { width: self.width, height: self.height, bgra, position })
    }
}

fn run(url: &str, commands: Receiver<Command>, shared: &Arc<Mutex<Shared>>) -> Result<()> {
    let _session = Session::start()?;
    let (events_tx, events) = channel::<u32>();
    let notify: IMFMediaEngineNotify = Notify { events: Mutex::new(events_tx) }.into();
    let engine: IMFMediaEngine = unsafe {
        let factory: IMFMediaEngineClassFactory = CoCreateInstance(&CLSID_MFMediaEngineClassFactory, None, CLSCTX_INPROC_SERVER).context("the media engine factory")?;
        let mut attributes: Option<IMFAttributes> = None;
        MFCreateAttributes(&mut attributes, 2)?;
        let attributes = attributes.ok_or_else(|| anyhow!("MFCreateAttributes gave nothing"))?;
        attributes.SetUnknown(&MF_MEDIA_ENGINE_CALLBACK, &notify)?;
        // Frame server mode: no window; frames are pulled with `TransferVideoFrame`.
        attributes.SetUINT32(&MF_MEDIA_ENGINE_VIDEO_OUTPUT_FORMAT, DXGI_FORMAT_B8G8R8A8_UNORM.0 as u32)?;
        factory.CreateInstance(0, &attributes).context("creating the media engine")?
    };
    let engine_ex: IMFMediaEngineEx = engine.cast().context("IMFMediaEngineEx")?;
    let wic: IWICImagingFactory = unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER) }.context("the WIC factory")?;
    unsafe { engine.SetSource(&BSTR::from(url)) }.context("SetSource")?;

    let mut target: Option<Target> = None;
    let mut last_pts: Option<i64> = None;
    let mut pending_seek: Option<f64> = None;
    let mut pending_steps: i32 = 0;
    let mut play_when_ready = false;
    let mut busy = false;
    let mut loaded = false;
    let mut duration = 0.0;
    let set = |f: &dyn Fn(&mut Shared)| {
        if let Ok(mut s) = shared.lock() {
            f(&mut s);
        }
    };

    let result = (|| -> Result<()> {
        loop {
            // The engine's events.
            while let Ok(event) = events.try_recv() {
                let event = MF_MEDIA_ENGINE_EVENT(event as i32);
                if event == MF_MEDIA_ENGINE_EVENT_LOADEDMETADATA {
                    duration = unsafe { engine.GetDuration() };
                    let (mut w, mut h) = (0u32, 0u32);
                    unsafe { engine.GetNativeVideoSize(Some(&mut w), Some(&mut h)) }.ok();
                    if w > 0 && h > 0 {
                        target = Some(Target::new(&wic, w, h)?);
                    }
                    loaded = true;
                    let info = MediaInfo { duration: if duration.is_finite() { duration } else { 0.0 }, width: w, height: h };
                    set(&|s| s.status = Status::Ready(info));
                } else if event == MF_MEDIA_ENGINE_EVENT_FORMATCHANGE {
                    let (mut w, mut h) = (0u32, 0u32);
                    unsafe { engine.GetNativeVideoSize(Some(&mut w), Some(&mut h)) }.ok();
                    if w > 0 && h > 0 && target.as_ref().is_none_or(|t| (t.width, t.height) != (w, h)) {
                        target = Some(Target::new(&wic, w, h)?);
                    }
                } else if event == MF_MEDIA_ENGINE_EVENT_SEEKED || event == MF_MEDIA_ENGINE_EVENT_FRAMESTEPCOMPLETED {
                    busy = false;
                    // A paused engine draws the frame it moved to.
                    last_pts = None;
                } else if event == MF_MEDIA_ENGINE_EVENT_ENDED {
                    play_when_ready = false;
                    set(&|s| {
                        s.ended = true;
                        s.playing = false;
                    });
                } else if event == MF_MEDIA_ENGINE_EVENT_ERROR {
                    let code = unsafe { engine.GetError() }.map(|e| unsafe { e.GetErrorCode() }).unwrap_or(0);
                    return Err(anyhow!("the media engine reported error {code}"));
                }
            }

            // Commands, with seeks and steps queued while one runs (`RunPendingOperation`).
            loop {
                match commands.try_recv() {
                    Ok(Command::Close) | Err(std::sync::mpsc::TryRecvError::Disconnected) => return Ok(()),
                    Err(std::sync::mpsc::TryRecvError::Empty) => break,
                    Ok(Command::Play) => {
                        play_when_ready = true;
                        set(&|s| s.ended = false);
                    }
                    Ok(Command::Pause) => {
                        play_when_ready = false;
                        if loaded {
                            unsafe { engine.Pause() }.ok();
                        }
                    }
                    Ok(Command::Seek(t)) => {
                        pending_seek = Some(t);
                        pending_steps = 0;
                        set(&|s| s.ended = false);
                    }
                    Ok(Command::Step(forward)) => {
                        play_when_ready = false;
                        if loaded {
                            unsafe { engine.Pause() }.ok();
                        }
                        pending_steps = (pending_steps + if forward { 1 } else { -1 }).clamp(-60, 60);
                    }
                    Ok(Command::Volume(v)) => unsafe { engine.SetVolume(v) }.ok().unwrap_or(()),
                    Ok(Command::Muted(m)) => unsafe { engine.SetMuted(m) }.ok().unwrap_or(()),
                }
            }
            if loaded && !busy {
                if let Some(t) = pending_seek.take() {
                    let t = if duration > 0.0 { t.clamp(0.0, duration) } else { t.max(0.0) };
                    busy = true;
                    // Normal seeks decode to the time asked for; approximate ones stop at a key frame.
                    unsafe { engine_ex.SetCurrentTimeEx(t, MF_MEDIA_ENGINE_SEEK_MODE_NORMAL) }.context("seeking")?;
                } else if pending_steps != 0 {
                    let forward = pending_steps > 0;
                    pending_steps += if forward { -1 } else { 1 };
                    busy = true;
                    unsafe { engine_ex.FrameStep(forward) }.context("stepping a frame")?;
                } else if play_when_ready && unsafe { engine.IsPaused() }.as_bool() {
                    if unsafe { engine.IsEnded() }.as_bool() {
                        unsafe { engine.SetCurrentTime(0.0) }.ok();
                    }
                    unsafe { engine.Play() }.context("playing")?;
                }
            }

            // The newest frame.
            if let Some(t) = &target
                && let Ok(pts) = unsafe { engine.OnVideoStreamTick() }
                && pts >= 0
                && last_pts != Some(pts)
            {
                last_pts = Some(pts);
                let position = unsafe { engine.GetCurrentTime() };
                match t.grab(&engine, position) {
                    Ok(frame) => set(&|s| s.frame = Some(frame.clone())),
                    Err(e) => log::debug!("copying a video frame failed: {e:#}"),
                }
            }
            if loaded {
                let position = unsafe { engine.GetCurrentTime() };
                let playing = !unsafe { engine.IsPaused() }.as_bool();
                set(&|s| {
                    s.position = if position.is_finite() { position } else { 0.0 };
                    s.playing = playing;
                });
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    })();
    unsafe {
        let _ = engine.Shutdown();
    }
    result
}
