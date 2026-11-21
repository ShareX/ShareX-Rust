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

named_enum! {
    /// `SKPngEncoderFilterFlags` (SkiaSharp).
    pub enum SKPngEncoderFilterFlags { AllFilters, None, Sub, Up, Avg, Paeth }
}

named_enum! {
    /// `SKJpegEncoderDownsample` (SkiaSharp).
    pub enum SKJpegEncoderDownsample { Downsample420, Downsample422, Downsample444 }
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
    }
}
