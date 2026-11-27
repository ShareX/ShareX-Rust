//! Offline OCR with the PaddleOCR PP-OCRv6 models (`ShareX.OCR`): a detection model finds the text lines and a
//! recognition model reads each one. The models are multilingual, so there is no language to choose. They run on ONNX
//! Runtime on the CPU, as the C# engine does (it ships the DirectML build but adds no execution provider).
//!
//! No window here: the OCR tool and the OCR after capture task use [`recognize`] off the UI thread.

mod config;
mod detector;
mod geometry;
mod recognizer;
mod result;
mod tensor;

use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use anyhow::bail;
use image::RgbaImage;

pub use geometry::{Point, Rect};
pub use result::{OcrResult, OcrTextLine, OcrTextRegion};

use detector::TextDetector;
use recognizer::TextRecognizer;

/// Models in the order they are preferred, the biggest and most accurate first. The small models ship with ShareX; a
/// user who downloads the medium models into the models folder gets them instead. The tiny models are used only when
/// the small ones have been removed. Detection and recognition are picked separately, so either one can be replaced on
/// its own.
const DETECTION_MODEL_NAMES: [&str; 3] = ["PP-OCRv6_medium_det", "PP-OCRv6_small_det", "PP-OCRv6_tiny_det"];
const RECOGNITION_MODEL_NAMES: [&str; 3] = ["PP-OCRv6_medium_rec", "PP-OCRv6_small_rec", "PP-OCRv6_tiny_rec"];
const BUILT_IN_DETECTION_MODEL_NAME: &str = "PP-OCRv6_small_det";
const BUILT_IN_RECOGNITION_MODEL_NAME: &str = "PP-OCRv6_small_rec";

/// Hugging Face names the ONNX downloads with this suffix, so a folder copied from there as-is is found too.
const DOWNLOAD_FOLDER_SUFFIX: &str = "_onnx";

/// Recognized text below this confidence is usually an icon or noise read as characters.
pub const DEFAULT_MIN_SCORE: f32 = 0.5;

pub struct OcrEngine {
    detector: TextDetector,
    recognizer: TextRecognizer,
    detection_model_folder: PathBuf,
    recognition_model_folder: PathBuf,
}

impl OcrEngine {
    /// The models ship next to the application under this folder.
    pub fn default_models_folder() -> PathBuf {
        let exe = std::env::current_exe().ok();
        exe.as_deref().and_then(Path::parent).unwrap_or(Path::new(".")).join("Models")
    }

    pub fn new(models_folder: &Path) -> anyhow::Result<Self> {
        let environment = environment()?;
        let detection_model_folder = find_model_folder(models_folder, &DETECTION_MODEL_NAMES, BUILT_IN_DETECTION_MODEL_NAME);
        let recognition_model_folder = find_model_folder(models_folder, &RECOGNITION_MODEL_NAMES, BUILT_IN_RECOGNITION_MODEL_NAME);
        let detector = TextDetector::new(environment, &detection_model_folder)?;
        let recognizer = TextRecognizer::new(environment, &recognition_model_folder)?;
        Ok(Self { detector, recognizer, detection_model_folder, recognition_model_folder })
    }

    /// The folders of the models in use.
    pub fn detection_model_folder(&self) -> &Path {
        &self.detection_model_folder
    }

    pub fn recognition_model_folder(&self) -> &Path {
        &self.recognition_model_folder
    }

    pub fn recognize(&mut self, image: &RgbaImage, min_score: f32) -> anyhow::Result<OcrResult> {
        if image.width() == 0 || image.height() == 0 {
            return Ok(OcrResult::default());
        }
        let source = tensor::to_opaque_bgr(image);
        let boxes = self.detector.detect(&source)?;
        if boxes.is_empty() {
            return Ok(OcrResult::default());
        }
        let texts = self.recognizer.recognize(&source, &boxes)?;
        let regions = boxes
            .into_iter()
            .zip(texts)
            .filter_map(|(points, (text, score))| {
                let text = text.trim();
                (!text.is_empty() && score >= min_score).then(|| OcrTextRegion::new(points, text.to_owned(), score))
            })
            .collect();
        Ok(OcrResult::new(regions))
    }
}

/// ONNX Runtime allows one environment per process, and `ort` refuses a second one even after the first is dropped,
/// so every engine shares this one (sessions keep it alive). Built under a lock so two first engines cannot race.
fn environment() -> anyhow::Result<&'static ort::environment::Environment> {
    static ENVIRONMENT: OnceLock<ort::environment::Environment> = OnceLock::new();
    static INIT: Mutex<()> = Mutex::new(());
    if let Some(environment) = ENVIRONMENT.get() {
        return Ok(environment);
    }
    let _guard = INIT.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(environment) = ENVIRONMENT.get() {
        return Ok(environment);
    }
    let environment = ort::init().with_name("ShareX OCR").build()?;
    Ok(ENVIRONMENT.get_or_init(|| environment))
}

/// Loading the models takes a moment, so one engine is kept for the life of the process. A failed load is tried again
/// next time.
static SHARED: Mutex<Option<OcrEngine>> = Mutex::new(None);

/// Recognizes the text of an image with the shared engine and the models next to the application. Blocks while the
/// models load and the image is read, so call it off the UI thread.
pub fn recognize(image: &RgbaImage) -> anyhow::Result<OcrResult> {
    let mut shared = SHARED.lock().unwrap_or_else(|e| e.into_inner());
    if shared.is_none() {
        *shared = Some(OcrEngine::new(&OcrEngine::default_models_folder())?);
    }
    shared.as_mut().expect("loaded above").recognize(image, DEFAULT_MIN_SCORE)
}

/// Returns the first model in the list that has both its files. When none does, the built-in one is returned, so
/// loading it reports that model as missing.
fn find_model_folder(models_folder: &Path, model_names: &[&str], built_in_model_name: &str) -> PathBuf {
    for name in model_names {
        for folder_name in [name.to_string(), format!("{name}{DOWNLOAD_FOLDER_SUFFIX}")] {
            let folder = models_folder.join(folder_name);
            if folder.join("inference.onnx").is_file() && folder.join("inference.yml").is_file() {
                return folder;
            }
        }
    }
    models_folder.join(built_in_model_name)
}

pub(crate) fn model_path(model_folder: &Path) -> anyhow::Result<PathBuf> {
    let path = model_folder.join("inference.onnx");
    if !path.is_file() {
        bail!("The OCR model file is missing.");
    }
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn model_folder_prefers_the_bigger_model_and_download_names() {
        let root = std::env::temp_dir().join(format!("sharex-ocr-models-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let make = |name: &str| {
            let folder = root.join(name);
            std::fs::create_dir_all(&folder).unwrap();
            std::fs::write(folder.join("inference.onnx"), b"").unwrap();
            std::fs::write(folder.join("inference.yml"), b"").unwrap();
        };
        assert_eq!(find_model_folder(&root, &DETECTION_MODEL_NAMES, BUILT_IN_DETECTION_MODEL_NAME), root.join("PP-OCRv6_small_det"));
        make("PP-OCRv6_tiny_det");
        assert_eq!(find_model_folder(&root, &DETECTION_MODEL_NAMES, BUILT_IN_DETECTION_MODEL_NAME), root.join("PP-OCRv6_tiny_det"));
        make("PP-OCRv6_small_det");
        assert_eq!(find_model_folder(&root, &DETECTION_MODEL_NAMES, BUILT_IN_DETECTION_MODEL_NAME), root.join("PP-OCRv6_small_det"));
        make("PP-OCRv6_medium_det_onnx");
        assert_eq!(find_model_folder(&root, &DETECTION_MODEL_NAMES, BUILT_IN_DETECTION_MODEL_NAME), root.join("PP-OCRv6_medium_det_onnx"));
        // Only one of the two files is not enough.
        std::fs::create_dir_all(root.join("PP-OCRv6_medium_rec")).unwrap();
        std::fs::write(root.join("PP-OCRv6_medium_rec").join("inference.onnx"), b"").unwrap();
        assert_eq!(find_model_folder(&root, &RECOGNITION_MODEL_NAMES, BUILT_IN_RECOGNITION_MODEL_NAME), root.join("PP-OCRv6_small_rec"));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn missing_models_say_so() {
        let root = std::env::temp_dir().join("sharex-ocr-no-models");
        let error = OcrEngine::new(&root).err().expect("no models there").to_string();
        assert_eq!(error, "The OCR model configuration file is missing.");
    }
}
