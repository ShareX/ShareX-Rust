//! macOS camera enumeration and `AVCaptureSession` webcam PiP capture.
//!
//! Camera initialization and runtime errors are designed to be non-fatal: callers emit a
//! diagnostic and keep screen and audio recording running.

use super::audio::current_macos_version;
use super::config::camera_resolution_dimensions;
use crate::{CameraCaptureInfo, CameraDevice, RecordingOptions};
use anyhow::{Result, anyhow, bail};
use dispatch2::{DispatchQueue, DispatchQueueAttr, DispatchRetained};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{AnyThread, DefinedClass, define_class, msg_send};
use objc2_av_foundation::{
    AVAuthorizationStatus, AVCaptureConnection, AVCaptureDevice, AVCaptureDeviceDiscoverySession,
    AVCaptureDeviceInput, AVCaptureDevicePosition, AVCaptureDeviceType,
    AVCaptureDeviceTypeBuiltInWideAngleCamera, AVCaptureDeviceTypeExternal,
    AVCaptureDeviceTypeExternalUnknown, AVCaptureOutput, AVCaptureSession,
    AVCaptureSessionPreset1280x720, AVCaptureSessionPreset1920x1080, AVCaptureSessionPreset640x480,
    AVCaptureVideoDataOutput, AVCaptureVideoDataOutputSampleBufferDelegate, AVMediaTypeVideo,
};
use objc2_core_foundation::CFString;
use objc2_core_media::CMSampleBuffer;
use objc2_core_video::{
    CVPixelBufferGetBaseAddress, CVPixelBufferGetBytesPerRow, CVPixelBufferGetHeight,
    CVPixelBufferGetWidth, CVPixelBufferLockBaseAddress, CVPixelBufferLockFlags,
    CVPixelBufferUnlockBaseAddress, kCVPixelBufferPixelFormatTypeKey, kCVPixelFormatType_32BGRA,
};
use objc2_foundation::{NSArray, NSDictionary, NSNumber, NSString};
use sharex_core::enums::CameraCaptureResolution;
use std::sync::{Arc, Mutex};

/// Lists available macOS webcam devices via `AVCaptureDeviceDiscoverySession`.
pub fn list_cameras() -> Result<Vec<CameraDevice>> {
    let Some(media) = (unsafe { AVMediaTypeVideo }) else {
        return Ok(Vec::new());
    };
    let ver = current_macos_version();
    let types: Retained<NSArray<AVCaptureDeviceType>> = if ver.supports_modern_capture_device_types() {
        let builtin = unsafe { AVCaptureDeviceTypeBuiltInWideAngleCamera };
        let external = unsafe { AVCaptureDeviceTypeExternal };
        NSArray::from_slice(&[builtin, external])
    } else {
        let builtin = unsafe { AVCaptureDeviceTypeBuiltInWideAngleCamera };
        #[allow(deprecated)]
        let external = unsafe { AVCaptureDeviceTypeExternalUnknown };
        NSArray::from_slice(&[builtin, external])
    };

    let session = unsafe {
        AVCaptureDeviceDiscoverySession::discoverySessionWithDeviceTypes_mediaType_position(
            &types,
            Some(media),
            AVCaptureDevicePosition::Unspecified,
        )
    };
    let devices = unsafe { session.devices() };
    let count = devices.count();
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        let dev = devices.objectAtIndex(i);
        let id = unsafe { dev.uniqueID().to_string() };
        let name = unsafe { dev.localizedName().to_string() };
        if !id.is_empty() {
            out.push(CameraDevice { id, name });
        }
    }
    Ok(out)
}

/// Latest BGRA webcam frame captured by `AVCaptureVideoDataOutput`.
#[derive(Clone)]
pub struct CameraFrame {
    pub width: u32,
    pub height: u32,
    pub stride: usize,
    pub bgra: Vec<u8>,
}

struct CameraDelegateIvars {
    latest: Arc<Mutex<Option<CameraFrame>>>,
}

define_class!(
    // SAFETY:
    // - `NSObject` has no subclassing requirements.
    // - `ShareXMacCameraDelegate` implements no custom `Drop`.
    #[unsafe(super(NSObject))]
    #[name = "ShareXMacCameraDelegate"]
    #[ivars = CameraDelegateIvars]
    struct ShareXMacCameraDelegate;

    unsafe impl NSObjectProtocol for ShareXMacCameraDelegate {}

    unsafe impl AVCaptureVideoDataOutputSampleBufferDelegate for ShareXMacCameraDelegate {
        #[unsafe(method(captureOutput:didOutputSampleBuffer:fromConnection:))]
        unsafe fn captureOutput_didOutputSampleBuffer_fromConnection(
            &self,
            _output: &AVCaptureOutput,
            sample_buffer: &CMSampleBuffer,
            _connection: &AVCaptureConnection,
        ) {
            let Some(pixel_buf) = (unsafe { sample_buffer.image_buffer() }) else {
                return;
            };
            let lock_res =
                unsafe { CVPixelBufferLockBaseAddress(&pixel_buf, CVPixelBufferLockFlags::ReadOnly) };
            if lock_res != 0 {
                return;
            }
            let width = CVPixelBufferGetWidth(&pixel_buf) as u32;
            let height = CVPixelBufferGetHeight(&pixel_buf) as u32;
            let stride = CVPixelBufferGetBytesPerRow(&pixel_buf);
            let base = CVPixelBufferGetBaseAddress(&pixel_buf) as *const u8;
            let byte_len = stride.saturating_mul(height as usize);

            if !base.is_null() && width > 0 && height > 0 && byte_len > 0 {
                // SAFETY: Pixel buffer is locked read-only for `stride * height` bytes.
                let slice = unsafe { std::slice::from_raw_parts(base, byte_len) };
                let mut guard = self.ivars().latest.lock().unwrap();
                match guard.as_mut() {
                    Some(existing)
                        if existing.width == width
                            && existing.height == height
                            && existing.stride == stride
                            && existing.bgra.len() == byte_len =>
                    {
                        existing.bgra.copy_from_slice(slice);
                    }
                    _ => {
                        *guard = Some(CameraFrame {
                            width,
                            height,
                            stride,
                            bgra: slice.to_vec(),
                        });
                    }
                }
            }

            let _ = unsafe {
                CVPixelBufferUnlockBaseAddress(&pixel_buf, CVPixelBufferLockFlags::ReadOnly)
            };
        }
    }
);

impl ShareXMacCameraDelegate {
    fn new(latest: Arc<Mutex<Option<CameraFrame>>>) -> Retained<Self> {
        let this = Self::alloc().set_ivars(CameraDelegateIvars { latest });
        unsafe { msg_send![super(this), init] }
    }
}

/// Active macOS webcam capture session producing BGRA frames for PiP compositing.
pub struct MacCameraCapture {
    session: Retained<AVCaptureSession>,
    _delegate: Retained<ShareXMacCameraDelegate>,
    _queue: DispatchRetained<DispatchQueue>,
    latest: Arc<Mutex<Option<CameraFrame>>>,
    info: CameraCaptureInfo,
    running: bool,
}

// SAFETY: `AVCaptureSession` start/stop/drop is driven solely from the recorder thread.
unsafe impl Send for MacCameraCapture {}

impl MacCameraCapture {
    pub fn new(options: &RecordingOptions) -> Result<Self> {
        let media = unsafe { AVMediaTypeVideo }
            .ok_or_else(|| anyhow!("AVMediaTypeVideo is unavailable."))?;

        let auth = unsafe { AVCaptureDevice::authorizationStatusForMediaType(media) };
        if auth == AVAuthorizationStatus::Denied || auth == AVAuthorizationStatus::Restricted {
            bail!(
                "Camera permission is denied. Enable Camera access for ShareX in \
                 System Settings -> Privacy & Security -> Camera."
            );
        }

        let device = if let Some(uid) = options
            .camera_device_id
            .as_deref()
            .filter(|s| !s.trim().is_empty())
        {
            let ns_uid = NSString::from_str(uid);
            unsafe { AVCaptureDevice::deviceWithUniqueID(&ns_uid) }
                .or_else(|| unsafe { AVCaptureDevice::defaultDeviceWithMediaType(media) })
        } else {
            unsafe { AVCaptureDevice::defaultDeviceWithMediaType(media) }
        }
        .ok_or_else(|| anyhow!("No webcam device was found."))?;

        let name = unsafe { device.localizedName().to_string() };
        let input = unsafe { AVCaptureDeviceInput::deviceInputWithDevice_error(&device) }
            .map_err(|e| anyhow!("Opening camera device failed: {}", e.localizedDescription()))?;

        let session = unsafe { AVCaptureSession::new() };
        let output = unsafe { AVCaptureVideoDataOutput::new() };

        let (target_w, target_h) = camera_resolution_dimensions(options.camera_resolution);
        let preset = unsafe {
            match options.camera_resolution {
                CameraCaptureResolution::Size640x480 => AVCaptureSessionPreset640x480,
                CameraCaptureResolution::Size1280x720 => AVCaptureSessionPreset1280x720,
                CameraCaptureResolution::Size1920x1080 => AVCaptureSessionPreset1920x1080,
            }
        };

        // SAFETY: `CFString` is toll-free bridged to `NSString` on macOS.
        let pixel_format_key: &NSString =
            unsafe { &*(kCVPixelBufferPixelFormatTypeKey as *const CFString as *const NSString) };
        let bgra_val: Retained<AnyObject> =
            NSNumber::numberWithUnsignedInt(kCVPixelFormatType_32BGRA).into();
        let video_settings = NSDictionary::from_retained_objects(&[pixel_format_key], &[bgra_val]);

        let latest = Arc::new(Mutex::new(None));
        let delegate = ShareXMacCameraDelegate::new(Arc::clone(&latest));
        let queue = DispatchQueue::new("com.sharex.record.camera", DispatchQueueAttr::SERIAL);

        unsafe {
            output.setVideoSettings(Some(&video_settings));
            output.setAlwaysDiscardsLateVideoFrames(true);
            let proto = ProtocolObject::from_ref(&*delegate);
            output.setSampleBufferDelegate_queue(Some(proto), Some(&queue));

            session.beginConfiguration();
            if session.canSetSessionPreset(preset) {
                session.setSessionPreset(preset);
            }
            if !session.canAddInput(&input) {
                session.commitConfiguration();
                bail!("AVCaptureSession cannot add camera input.");
            }
            session.addInput(&input);
            if !session.canAddOutput(&output) {
                session.commitConfiguration();
                bail!("AVCaptureSession cannot add camera video output.");
            }
            session.addOutput(&output);
            session.commitConfiguration();
        }

        Ok(Self {
            session,
            _delegate: delegate,
            _queue: queue,
            latest,
            info: CameraCaptureInfo {
                name,
                width: target_w,
                height: target_h,
                frames_per_second: options.camera_frames_per_second as f64,
                pixel_format: "BGRA".into(),
            },
            running: false,
        })
    }

    pub fn info(&self) -> CameraCaptureInfo {
        self.info.clone()
    }

    pub fn start(&mut self) {
        if !self.running {
            unsafe { self.session.startRunning() };
            self.running = true;
        }
    }

    pub fn stop(&mut self) {
        if self.running {
            unsafe { self.session.stopRunning() };
            self.running = false;
        }
    }

    /// Returns a cloned snapshot of the latest BGRA camera frame, if one has arrived.
    pub fn latest_frame(&self) -> Option<CameraFrame> {
        self.latest.lock().unwrap().clone()
    }
}

impl Drop for MacCameraCapture {
    fn drop(&mut self) {
        self.stop();
    }
}
