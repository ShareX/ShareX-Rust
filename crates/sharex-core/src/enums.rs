//! The enums of `ShareX/Enums.cs`, in the same order so numeric values match.

use crate::{flags_enum, named_enum};

named_enum! {
    pub enum UpdateChannel { Release, PreRelease }
}

named_enum! {
    pub enum SupportedLanguage {
        Automatic, Arabic, Czech, Danish, Dutch, English, French, German, Hebrew, Hindi, Hungarian, Indonesian,
        Italian, Japanese, Korean, MexicanSpanish, Persian, Polish, Portuguese, PortugueseBrazil, Romanian,
        Russian, SimplifiedChinese, Spanish, Swedish, Thai, TraditionalChinese, Turkish, Ukrainian, Vietnamese,
    }
}

named_enum! {
    pub enum TaskJob { Job, DataUpload, FileUpload, TextUpload, ShortenURL, ShareURL, Download, DownloadUpload }
}

named_enum! {
    pub enum TaskStatus { InQueue, Preparing, Working, Stopping, Stopped, Failed, Completed, History }
}

flags_enum! {
    /// What happens after a capture (`AfterCaptureTasks`).
    pub struct AfterCaptureTasks {
        ShowQuickTaskMenu = 0,
        ShowAfterCaptureWindow = 1,
        BeautifyImage = 2,
        AddImageEffects = 3,
        AnnotateImage = 4,
        OpenInPhotoEditor = 5,
        CopyImageToClipboard = 6,
        PinToScreen = 7,
        SendImageToPrinter = 8,
        SaveImageToFile = 9,
        SaveImageToFileWithDialog = 10,
        SaveThumbnailImageToFile = 11,
        PerformActions = 12,
        CopyFileToClipboard = 13,
        CopyFilePathToClipboard = 14,
        CopyFolderPathToClipboard = 15,
        ShowInExplorer = 16,
        AnalyzeImage = 17,
        ScanQRCode = 18,
        DoOCR = 19,
        ShowBeforeUploadWindow = 20,
        UploadImageToHost = 21,
        DeleteFile = 22,
    }
}

flags_enum! {
    /// What happens after an upload (`AfterUploadTasks`).
    pub struct AfterUploadTasks {
        ShowAfterUploadWindow = 0,
        UseURLShortener = 1,
        ShareURL = 2,
        CopyURLToClipboard = 3,
        OpenURL = 4,
        ShowQRCode = 5,
    }
}

named_enum! {
    pub enum CaptureType { Fullscreen, Monitor, ActiveMonitor, Window, ActiveWindow, Region, CustomRegion, LastRegion }
}

named_enum! {
    pub enum ScreenRecordStartMethod { Region, ActiveWindow, CustomRegion, LastRegion }
}

/// Categories of [`HotkeyType`] (`EnumExtensions.HotkeyType_Category_*`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HotkeyCategory {
    None,
    Upload,
    ScreenCapture,
    ScreenRecord,
    Tools,
    Other,
}

named_enum! {
    /// The jobs a hotkey, workflow, tray click or toolbar button runs (`HotkeyType`).
    pub enum HotkeyType {
        None,
        FileUpload, FolderUpload, ClipboardUpload, ClipboardUploadWithContentViewer, UploadText, UploadURL,
        DragDropUpload, ShortenURL, StopUploads,
        PrintScreen, ActiveWindow, CustomWindow, ActiveMonitor, RectangleRegion, RectangleTransparent, CustomRegion,
        LastRegion, ScrollingCapture, AutoCapture, StartAutoCapture, StopAutoCapture,
        ScreenRecorder, ScreenRecorderActiveWindow, ScreenRecorderCustomRegion, StartScreenRecorder, ScreenRecorderGIF,
        ScreenRecorderGIFActiveWindow, ScreenRecorderGIFCustomRegion, StartScreenRecorderGIF, StopScreenRecording,
        PauseScreenRecording, AbortScreenRecording,
        ColorPicker, ScreenColorPicker, Ruler, ClassicRuler, MouseHighlighter, PinToScreen, PinToScreenFromScreen,
        PinToScreenFromClipboard, PinToScreenFromFile, PinToScreenCloseAll, ImageEditor, PhotoEditor, PixelEditor,
        ImageBeautifier, ImageEffects, ImageViewer, BackgroundRemover, ImageComparer, IconConverter, ImageCombiner,
        ImageSplitter, ImageResizer, ImageConverter, ImageWatermark, ImageThumbnailer, VideoConverter, VideoTrimmer,
        VideoThumbnailer, AnalyzeImage, OCR, QRCode, QRCodeDecodeFromScreen, QRCodeScanRegion, HashCheck, Metadata,
        StripMetadata, IndexFolder, ClipboardViewer, BorderlessWindow, ActiveWindowBorderless, ActiveWindowTopMost,
        InspectWindow, NetworkMonitor, MonitorTest,
        DisableHotkeys, OpenMainWindow, OpenScreenshotsFolder, OpenHistory, OpenImageHistory, ToggleActionsToolbar,
        ToggleTrayMenu, ExitShareX,
        AnimatedGifTrimmer,
    }
}

impl HotkeyType {
    pub fn category(self) -> HotkeyCategory {
        use HotkeyType::*;
        match self {
            None => HotkeyCategory::None,
            FileUpload
            | FolderUpload
            | ClipboardUpload
            | ClipboardUploadWithContentViewer
            | UploadText
            | UploadURL
            | DragDropUpload
            | ShortenURL
            | StopUploads => HotkeyCategory::Upload,
            PrintScreen | ActiveWindow | CustomWindow | ActiveMonitor | RectangleRegion
            | RectangleTransparent | CustomRegion | LastRegion | ScrollingCapture | AutoCapture
            | StartAutoCapture | StopAutoCapture => HotkeyCategory::ScreenCapture,
            ScreenRecorder
            | ScreenRecorderActiveWindow
            | ScreenRecorderCustomRegion
            | StartScreenRecorder
            | ScreenRecorderGIF
            | ScreenRecorderGIFActiveWindow
            | ScreenRecorderGIFCustomRegion
            | StartScreenRecorderGIF
            | StopScreenRecording
            | PauseScreenRecording
            | AbortScreenRecording => HotkeyCategory::ScreenRecord,
            DisableHotkeys
            | OpenMainWindow
            | OpenScreenshotsFolder
            | OpenHistory
            | OpenImageHistory
            | ToggleActionsToolbar
            | ToggleTrayMenu
            | ExitShareX => HotkeyCategory::Other,
            _ => HotkeyCategory::Tools,
        }
    }
}

named_enum! {
    pub enum ToastClickAction {
        CloseNotification, AnnotateImage, CopyImageToClipboard, CopyFile, CopyFilePath, CopyUrl, OpenFile,
        OpenFolder, OpenUrl, Upload, PinToScreen, DeleteFile,
    }
}

named_enum! {
    pub enum ToastWindowMonitor { ActiveMonitor, PrimaryMonitor, SpecificMonitor }
}

named_enum! {
    pub enum ThumbnailViewClickAction { Default, Select, OpenImageViewer, OpenFile, OpenFolder, OpenURL, EditImage }
}

named_enum! {
    pub enum FileExistAction { Ask, Overwrite, UniqueName, Cancel }
}

named_enum! {
    pub enum ThumbnailTitleLocation { Top, Bottom }
}

named_enum! {
    pub enum ImagePreviewVisibility { Show, Hide, Automatic }
}

named_enum! {
    pub enum ImagePreviewLocation { Side, Bottom }
}

named_enum! {
    pub enum TaskViewMode { ListView, ThumbnailView }
}

named_enum! {
    pub enum NotificationSound { Capture, TaskCompleted, ActionCompleted, Error }
}

named_enum! {
    /// `ImageContentAlignment` (HelpersLib), used for toast and drop window placement.
    pub enum ContentAlignment { TopLeft, TopCenter, TopRight, MiddleLeft, MiddleCenter, MiddleRight, BottomLeft, BottomCenter, BottomRight }
}

named_enum! {
    /// `EImageFormat` (HelpersLib).
    pub enum ImageFormat { PNG, JPEG, WEBP, GIF, BMP }
}

named_enum! {
    /// `PNGBitDepth` (HelpersLib).
    pub enum PNGBitDepth { Default, Automatic, Bit32, Bit24 }
}

named_enum! {
    /// `BMPBitDepth` (HelpersLib).
    pub enum BMPBitDepth { Automatic, Bit32, Bit24 }
}

named_enum! {
    /// `GIFQuality` (HelpersLib).
    pub enum GIFQuality { Default, Bit8, Bit4, Grayscale, Adaptive }
}

/// `SKPngEncoderFilterFlags` (SkiaSharp): `[Flags]` enum serialized by name (`StringEnumConverter`)
/// or SkiaSharp numeric bitmask (`NoFilters = 0`, `None = 8`, `Sub = 16`, `Up = 32`, `Avg = 64`,
/// `Paeth = 128`, `AllFilters = 248`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum SKPngEncoderFilterFlags {
    #[default]
    AllFilters,
    None,
    Sub,
    Up,
    Avg,
    Paeth,
}

impl SKPngEncoderFilterFlags {
    pub const ALL: &'static [SKPngEncoderFilterFlags] = &[
        SKPngEncoderFilterFlags::AllFilters,
        SKPngEncoderFilterFlags::None,
        SKPngEncoderFilterFlags::Sub,
        SKPngEncoderFilterFlags::Up,
        SKPngEncoderFilterFlags::Avg,
        SKPngEncoderFilterFlags::Paeth,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::AllFilters => "AllFilters",
            Self::None => "None",
            Self::Sub => "Sub",
            Self::Up => "Up",
            Self::Avg => "Avg",
            Self::Paeth => "Paeth",
        }
    }

    pub fn from_name(s: &str) -> Option<Self> {
        let s = s.trim();
        Self::ALL.iter().copied().find(|v| v.name().eq_ignore_ascii_case(s))
    }

    pub fn index(self) -> usize {
        Self::ALL.iter().position(|v| *v == self).unwrap_or(0)
    }
}

impl serde::Serialize for SKPngEncoderFilterFlags {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(self.name())
    }
}

impl<'de> serde::Deserialize<'de> for SKPngEncoderFilterFlags {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let v = serde_json::Value::deserialize(d)?;
        Ok(match v {
            serde_json::Value::String(s) => Self::from_name(&s).unwrap_or(Self::AllFilters),
            serde_json::Value::Number(n) => match n.as_u64() {
                Some(8) => Self::None,
                Some(16) => Self::Sub,
                Some(32) => Self::Up,
                Some(64) => Self::Avg,
                Some(128) => Self::Paeth,
                _ => Self::AllFilters,
            },
            _ => Self::AllFilters,
        })
    }
}

named_enum! {
    /// `SKJpegEncoderDownsample` (SkiaSharp).
    pub enum SKJpegEncoderDownsample { Downsample420, Downsample422, Downsample444 }
}

named_enum! {
    /// `ScreenRecordOutput` (ShareX.ScreenCaptureLib).
    pub enum ScreenRecordOutput { FFmpeg, GIF }
}

named_enum! {
    /// `CameraOverlayPosition` (ShareX.ScreenRecordingLib).
    pub enum CameraOverlayPosition { TopLeft, TopRight, BottomLeft, BottomRight }
}

named_enum! {
    /// `CameraOverlayShape` (ShareX.ScreenRecordingLib).
    pub enum CameraOverlayShape { Rectangle, Circle }
}

named_enum! {
    /// `CameraCaptureResolution` (ShareX.ScreenRecordingLib).
    pub enum CameraCaptureResolution { Size640x480, Size1280x720, Size1920x1080 }
}

impl CameraCaptureResolution {
    pub fn dimensions(self) -> (u32, u32) {
        match self {
            Self::Size640x480 => (640, 480),
            Self::Size1280x720 => (1280, 720),
            Self::Size1920x1080 => (1920, 1080),
        }
    }
}

named_enum! {
    /// `FFmpegVideoCodec` (ShareX.ScreenCaptureLib).
    #[allow(non_camel_case_types)]
    pub enum FFmpegVideoCodec {
        libx264,
        libx265,
        libvpx,
        libvpx_vp9,
        libxvid,
        h264_nvenc,
        hevc_nvenc,
        h264_amf,
        hevc_amf,
        h264_qsv,
        hevc_qsv,
        gif,
        libwebp,
        apng,
    }
}

named_enum! {
    /// `FFmpegAudioCodec` (ShareX.ScreenCaptureLib).
    #[allow(non_camel_case_types)]
    pub enum FFmpegAudioCodec { libvoaacenc, libopus, libvorbis, libmp3lame }
}

named_enum! {
    /// `FFmpegPreset` (ShareX.ScreenCaptureLib).
    #[allow(non_camel_case_types)]
    pub enum FFmpegPreset {
        ultrafast,
        superfast,
        veryfast,
        faster,
        fast,
        medium,
        slow,
        slower,
        veryslow,
        placebo,
    }
}

named_enum! {
    /// `FFmpegTune` (ShareX.ScreenCaptureLib).
    #[allow(non_camel_case_types)]
    pub enum FFmpegTune { film, animation, grain, stillimage, psnr, ssim, fastdecode, zerolatency }
}

named_enum! {
    /// `FFmpegNVENCPreset` (ShareX.ScreenCaptureLib).
    #[allow(non_camel_case_types)]
    pub enum FFmpegNVENCPreset { p1, p2, p3, p4, p5, p6, p7 }
}

named_enum! {
    /// `FFmpegNVENCTune` (ShareX.ScreenCaptureLib).
    #[allow(non_camel_case_types)]
    pub enum FFmpegNVENCTune { hq, ll, ull, lossless }
}

named_enum! {
    /// `FFmpegAMFUsage` (ShareX.ScreenCaptureLib).
    #[allow(non_camel_case_types)]
    pub enum FFmpegAMFUsage {
        transcoding,
        ultralowlatency,
        lowlatency,
        webcam,
        high_quality,
        lowlatency_high_quality,
    }
}

named_enum! {
    /// `FFmpegAMFQuality` (ShareX.ScreenCaptureLib).
    #[allow(non_camel_case_types)]
    pub enum FFmpegAMFQuality { speed, balanced, quality }
}

named_enum! {
    /// `FFmpegQSVPreset` (ShareX.ScreenCaptureLib).
    #[allow(non_camel_case_types)]
    pub enum FFmpegQSVPreset { veryfast, faster, fast, medium, slow, slower, veryslow }
}

named_enum! {
    /// `FFmpegPaletteGenStatsMode` (ShareX.ScreenCaptureLib).
    #[allow(non_camel_case_types)]
    pub enum FFmpegPaletteGenStatsMode { full, diff, single }
}

named_enum! {
    /// `FFmpegPaletteUseDither` (ShareX.ScreenCaptureLib).
    #[allow(non_camel_case_types)]
    pub enum FFmpegPaletteUseDither {
        none,
        bayer,
        heckbert,
        floyd_steinberg,
        sierra2,
        sierra2_4a,
        sierra3,
        burkes,
        atkinson,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flags_round_trip() {
        let t = AfterCaptureTasks::CopyImageToClipboard | AfterCaptureTasks::SaveImageToFile;
        let json = serde_json::to_string(&t).unwrap();
        assert_eq!(json, "\"CopyImageToClipboard, SaveImageToFile\"");
        let back: AfterCaptureTasks = serde_json::from_str(&json).unwrap();
        assert_eq!(back, t);
        assert_eq!(
            serde_json::from_str::<AfterCaptureTasks>("\"None\"").unwrap(),
            AfterCaptureTasks::None
        );
    }

    #[test]
    fn lenient_names() {
        assert_eq!(
            serde_json::from_str::<HotkeyType>("\"RectangleRegion\"").unwrap(),
            HotkeyType::RectangleRegion
        );
        assert_eq!(
            serde_json::from_str::<HotkeyType>("\"Removed\"").unwrap(),
            HotkeyType::None
        );
        assert_eq!(
            serde_json::from_str::<HotkeyType>("14").unwrap(),
            HotkeyType::RectangleRegion
        );
    }

    #[test]
    fn encoder_enums_round_trip() {
        assert_eq!(PNGBitDepth::default(), PNGBitDepth::Default);
        assert_eq!(BMPBitDepth::default(), BMPBitDepth::Automatic);
        assert_eq!(GIFQuality::default(), GIFQuality::Default);
        assert_eq!(SKPngEncoderFilterFlags::default(), SKPngEncoderFilterFlags::AllFilters);
        assert_eq!(SKJpegEncoderDownsample::default(), SKJpegEncoderDownsample::Downsample420);

        for v in PNGBitDepth::ALL {
            let s = serde_json::to_string(v).unwrap();
            assert_eq!(serde_json::from_str::<PNGBitDepth>(&s).unwrap(), *v);
        }
        for v in BMPBitDepth::ALL {
            let s = serde_json::to_string(v).unwrap();
            assert_eq!(serde_json::from_str::<BMPBitDepth>(&s).unwrap(), *v);
        }
        for v in GIFQuality::ALL {
            let s = serde_json::to_string(v).unwrap();
            assert_eq!(serde_json::from_str::<GIFQuality>(&s).unwrap(), *v);
        }
        for v in SKPngEncoderFilterFlags::ALL {
            let s = serde_json::to_string(v).unwrap();
            assert_eq!(serde_json::from_str::<SKPngEncoderFilterFlags>(&s).unwrap(), *v);
        }
        for v in SKJpegEncoderDownsample::ALL {
            let s = serde_json::to_string(v).unwrap();
            assert_eq!(serde_json::from_str::<SKJpegEncoderDownsample>(&s).unwrap(), *v);
        }

        // SkiaSharp numeric flag values for SKPngEncoderFilterFlags.
        assert_eq!(serde_json::from_str::<SKPngEncoderFilterFlags>("8").unwrap(), SKPngEncoderFilterFlags::None);
        assert_eq!(serde_json::from_str::<SKPngEncoderFilterFlags>("16").unwrap(), SKPngEncoderFilterFlags::Sub);
        assert_eq!(serde_json::from_str::<SKPngEncoderFilterFlags>("32").unwrap(), SKPngEncoderFilterFlags::Up);
        assert_eq!(serde_json::from_str::<SKPngEncoderFilterFlags>("64").unwrap(), SKPngEncoderFilterFlags::Avg);
        assert_eq!(serde_json::from_str::<SKPngEncoderFilterFlags>("128").unwrap(), SKPngEncoderFilterFlags::Paeth);
        assert_eq!(serde_json::from_str::<SKPngEncoderFilterFlags>("248").unwrap(), SKPngEncoderFilterFlags::AllFilters);
        assert_eq!(serde_json::from_str::<SKPngEncoderFilterFlags>("0").unwrap(), SKPngEncoderFilterFlags::AllFilters);
        assert_eq!(serde_json::from_str::<SKPngEncoderFilterFlags>("\"NoFilters\"").unwrap(), SKPngEncoderFilterFlags::AllFilters);
    }
}
