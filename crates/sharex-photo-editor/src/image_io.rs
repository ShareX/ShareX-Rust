//! Opening and saving documents (`ImageIO`): the layered project format (`.sxpe`, [`crate::project`]) and flat
//! images. A flat image opens as a one-layer document, and a document saves to a flat format flattened.
//!
//! Pixels go in and out as SkiaSharp hands them to the C# app: decoded images are premultiplied with
//! `SkMulDiv255Round` after their EXIF orientation is applied; PNG, WebP and TIFF are written unpremultiplied as
//! Skia's encoders do (skcms), and GIF and BMP from the straight colours `SkiaPixelBuffer` reads (the raster
//! pipeline's unpremultiply), through ShareX's own GIF quantizer and BMP writer (`sharex_tools::image_converter`).
//! JPEG is flattened onto white first, as in C#.

use std::fmt;
use std::path::{Path, PathBuf};

use sharex_l10n::photo_editor as s;
use tiny_skia::Pixmap;

use crate::codec;
use crate::color::Color;
use crate::compositor;
use crate::document::PhotoDocument;
use crate::geometry::PointI;
use crate::layer::Layer;
use crate::project::{self, PROJECT_EXTENSION, ProjectError};
use crate::resample;
use crate::skia;
use crate::surface::Surface;

/// A file format the editor opens, and whether it saves to it (`FileFormatInfo`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileFormatInfo {
    pub name: String,
    pub extensions: &'static [&'static str],
    pub can_save: bool,
}

/// The formats the editor opens, in the order the file dialogs list them (`ImageIO.Formats`).
pub fn formats() -> Vec<FileFormatInfo> {
    let f = |name: &str, extensions: &'static [&'static str], can_save| FileFormatInfo { name: name.to_string(), extensions, can_save };
    vec![
        f(sharex_l10n::tr(s::ImageIO_ProjectFormat), &[PROJECT_EXTENSION], true),
        f("PNG", &[".png"], true),
        f("JPEG", &[".jpg", ".jpeg", ".jpe", ".jfif"], true),
        f("WebP", &[".webp"], true),
        f("BMP", &[".bmp"], true),
        f("GIF", &[".gif"], true),
        f("TIFF", &[".tif", ".tiff"], true),
        f("ICO", &[".ico"], false),
        f("HEIF", &[".heic", ".heif", ".avif"], false),
    ]
}

/// The file's extension with its dot, lower case, as `Path.GetExtension` finds it: from the file name's last dot,
/// a leading one included (`.sxpe` is a project), and none for a name ending in a dot.
fn extension(path: &Path) -> String {
    // The text after the last separator, as written: `file_name` would drop a trailing `/` or `/.`.
    let text = path.as_os_str().to_string_lossy();
    let name = text.rsplit(['/', '\\']).next().unwrap_or_default().to_string();
    match name.rfind('.') {
        Some(i) if i + 1 < name.len() => name[i..].to_lowercase(),
        _ => String::new(),
    }
}

/// Whether the path is a project file (`IsProject`).
pub fn is_project(path: &Path) -> bool {
    extension(path) == PROJECT_EXTENSION
}

/// Whether the path has an extension of a format the editor opens (`IsSupported`).
pub fn is_supported(path: &Path) -> bool {
    let ext = extension(path);
    formats().iter().any(|f| f.extensions.contains(&ext.as_str()))
}

/// The open dialog's filter (`BuildOpenFilter`): every extension, in the C# app's English wording.
pub fn build_open_filter() -> String {
    let all: Vec<String> = formats().iter().flat_map(|f| f.extensions.iter().map(|e| format!("*{e}"))).collect();
    format!("All supported images|{}", all.join(";"))
}

/// Why a document did not open, with the message the C# app shows (`FileNotFoundException`,
/// `DocumentOpenException`).
#[derive(Debug)]
pub enum OpenError {
    /// The file does not exist (`ImageIO_FileDoesNotExist`).
    NotFound(PathBuf),
    /// A message ready to show.
    Failed(String),
}

impl fmt::Display for OpenError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            OpenError::NotFound(_) => f.write_str(sharex_l10n::tr(s::ImageIO_FileDoesNotExist)),
            OpenError::Failed(message) => f.write_str(message),
        }
    }
}

impl std::error::Error for OpenError {}

fn file_name(path: &Path) -> String {
    path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

/// Opens a project or an image (`ImageIO.Open`), with the file path and title set.
pub fn open(path: &Path) -> Result<PhotoDocument, OpenError> {
    if !path.is_file() {
        return Err(OpenError::NotFound(path.to_path_buf()));
    }
    let name = file_name(path);
    if is_project(path) {
        let mut doc = match project::load(path) {
            Ok(doc) => doc,
            Err(ProjectError::NewerVersion) => {
                let message = sharex_l10n::tr(s::ImageIO_CouldNotOpenReason).replace("{0}", &name).replace("{1}", &ProjectError::NewerVersion.to_string());
                return Err(OpenError::Failed(message));
            }
            // An I/O failure is not caught in C# either; its own message goes up.
            Err(ProjectError::Io(e)) => return Err(OpenError::Failed(e.to_string())),
            Err(ProjectError::Invalid(_)) => return Err(OpenError::Failed(sharex_l10n::tr(s::ImageIO_InvalidProject).replace("{0}", &name))),
        };
        doc.file_path = Some(path.to_path_buf());
        return Ok(doc);
    }
    let Some(pixmap) = decode_image(path) else {
        return Err(OpenError::Failed(sharex_l10n::tr(s::ImageIO_UnsupportedImage).replace("{0}", &name)));
    };
    let stem = path.file_stem().map(|n| n.to_string_lossy().into_owned());
    let mut doc = from_bitmap(pixmap, stem.as_deref());
    doc.file_path = Some(path.to_path_buf());
    doc.title = name;
    Ok(doc)
}

/// Decodes an image file to premultiplied pixels with its EXIF orientation applied (`DecodeImage`), or `None`.
///
/// Where the decoder fails, C# falls back to GDI+ on Windows, which opens none of the HEIF and AVIF files its format
/// list offers. Those open here through the system's HEIF decoder instead, on Windows where its codecs are installed
/// (#1022, #1028). Damaged files of other formats still fail (#930).
pub fn decode_image(path: &Path) -> Option<Pixmap> {
    let bytes = std::fs::read(path).ok()?;
    // Skia applies the EXIF orientation; TIFF, which C# opens through GDI+, keeps its pixels as stored (`codec`).
    codec::decode_oriented(&bytes).ok().or_else(|| looks_like_heif(&bytes).then(|| codec::decode_system_heif(&bytes).ok()).flatten())
}

/// An ISO base media file (`ftyp` first), the container HEIF and AVIF use; anything else isn't handed to the system's
/// HEIF decoder.
fn looks_like_heif(bytes: &[u8]) -> bool {
    bytes.get(4..8) == Some(b"ftyp")
}

/// Why this system can't decode the HEIF or AVIF file at `path`, where the reason is a missing decoder or codec (not
/// Windows, or Windows without its HEIF, HEVC or AV1 extension) rather than the file; `None` when it decodes or the
/// file is at fault. For tests that skip a format the machine has no codec for.
#[doc(hidden)]
pub fn system_codec_missing(path: &Path) -> Option<String> {
    let bytes = std::fs::read(path).ok()?;
    match codec::decode_system_heif(&bytes) {
        Err(crate::sys::SystemDecodeError::NoCodec(reason)) => Some(reason),
        _ => None,
    }
}

/// A one-layer document of an image (`FromBitmap`). An opaque image becomes a locked Background layer, anything
/// else "Layer 0".
pub fn from_bitmap(pixmap: Pixmap, title: Option<&str>) -> PhotoDocument {
    let (w, h) = (pixmap.width() as i32, pixmap.height() as i32);
    let mut doc = PhotoDocument::with_options(w, h, 72.0, false, None);
    let opaque = pixmap.data().chunks_exact(4).all(|p| p[3] == 255);
    let name = sharex_l10n::tr(if opaque { s::LayerNames_Background } else { s::LayerNames_Layer0 });
    let mut layer = Layer::raster(name, Surface::from_pixmap(pixmap), PointI::new(0, 0));
    layer.is_background = opaque;
    layer.lock_position = opaque;
    layer.lock_transparency = opaque;
    let id = layer.id();
    let root = doc.root().id();
    doc.add_to_group(root, layer, None);
    doc.active_layer = Some(id);
    if let Some(title) = title {
        doc.title = title.to_string();
    }
    doc
}

/// Why a document or image could not be saved.
#[derive(Debug)]
pub enum SaveError {
    Io(std::io::Error),
    Project(ProjectError),
    /// The encoder failed.
    Encode(String),
}

impl fmt::Display for SaveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SaveError::Io(e) => write!(f, "{e}"),
            SaveError::Project(e) => write!(f, "{e}"),
            SaveError::Encode(message) => f.write_str(message),
        }
    }
}

impl std::error::Error for SaveError {}

impl From<std::io::Error> for SaveError {
    fn from(e: std::io::Error) -> Self {
        SaveError::Io(e)
    }
}

/// Saves a document (`ImageIO.Save`): a project keeps its layers, any other format gets the flattened image.
pub fn save(doc: &PhotoDocument, path: &Path, quality: u8) -> Result<(), SaveError> {
    if is_project(path) {
        return project::save(doc, path).map_err(SaveError::Project);
    }
    save_bitmap(&compositor::flatten(doc), path, quality, false)
}

/// Saves premultiplied pixels to an image file chosen by its extension (`SaveBitmap`), through `<path>.tmp` moved
/// over `path`. `lossless` writes WebP losslessly. Unknown extensions get PNG, as in C#.
pub fn save_bitmap(pixmap: &Pixmap, path: &Path, quality: u8, lossless: bool) -> Result<(), SaveError> {
    let mut temp = path.as_os_str().to_owned();
    temp.push(".tmp");
    let temp = PathBuf::from(temp);
    let result = encode_to(pixmap, &extension(path), quality, lossless, &temp).and_then(|_| std::fs::rename(&temp, path).map_err(SaveError::Io));
    if temp.exists() {
        let _ = std::fs::remove_file(&temp);
    }
    result
}

fn encode_to(pixmap: &Pixmap, ext: &str, quality: u8, _lossless: bool, temp: &Path) -> Result<(), SaveError> {
    let encode_err = |e: image::ImageError| SaveError::Encode(e.to_string());
    match ext {
        ".jpg" | ".jpeg" | ".jpe" | ".jfif" => {
            // JPEG has no alpha: composite onto white first. Skia subsamples chroma 4:2:0; this encoder writes 4:4:4
            // (#157).
            let opaque = flatten_onto(pixmap, Color::WHITE);
            let rgb: Vec<u8> = opaque.data().chunks_exact(4).flat_map(|p| [p[0], p[1], p[2]]).collect();
            let mut bytes = Vec::new();
            image::codecs::jpeg::JpegEncoder::new_with_quality(&mut bytes, quality.clamp(1, 100))
                .encode(&rgb, opaque.width(), opaque.height(), image::ExtendedColorType::Rgb8)
                .map_err(encode_err)?;
            write_file(temp, &bytes)
        }
        // C# writes lossless WebP when asked and lossy at `quality` otherwise; the encoder here is lossless only, so
        // both are written losslessly (#157, as in the Image converter).
        ".webp" => {
            let straight = codec::unpremultiply_for_encoder(pixmap);
            let mut bytes = Vec::new();
            image::codecs::webp::WebPEncoder::new_lossless(&mut bytes)
                .encode(&straight, pixmap.width(), pixmap.height(), image::ExtendedColorType::Rgba8)
                .map_err(|_| SaveError::Encode(sharex_l10n::tr(s::ImageIO_WebPEncodingFailed).to_string()))?;
            write_file(temp, &bytes)
        }
        ".bmp" | ".gif" => {
            use sharex_tools::image_converter::{BmpBitDepth, ConvertOptions, GifQuality, ImageConverterOutputFormat};
            // The converter's `save` creates a missing folder; C# fails there, as the other formats here do.
            if let Some(parent) = temp.parent().filter(|p| !p.as_os_str().is_empty() && !p.is_dir()) {
                return Err(SaveError::Io(std::io::Error::new(std::io::ErrorKind::NotFound, format!("{} does not exist", parent.display()))));
            }
            let straight = image::RgbaImage::from_raw(pixmap.width(), pixmap.height(), codec::unpremultiply_pipeline(pixmap))
                .ok_or_else(|| SaveError::Encode("the image has no pixels".into()))?;
            let options = ConvertOptions {
                format: if ext == ".bmp" { ImageConverterOutputFormat::Bmp } else { ImageConverterOutputFormat::Gif },
                bmp_bit_depth: BmpBitDepth::Automatic,
                gif_quality: GifQuality::Adaptive,
                ..ConvertOptions::default()
            };
            sharex_tools::image_converter::save(&straight, temp, &options).map_err(|e| SaveError::Encode(format!("{e:#}")))
        }
        // C# writes TIFF through GDI+, on Windows only; the `image` crate writes it everywhere (DIFFERENCES D070).
        ".tif" | ".tiff" => {
            let straight = codec::unpremultiply_for_encoder(pixmap);
            let mut bytes = std::io::Cursor::new(Vec::new());
            {
                use image::ImageEncoder;
                image::codecs::tiff::TiffEncoder::new(&mut bytes)
                    .write_image(&straight, pixmap.width(), pixmap.height(), image::ExtendedColorType::Rgba8)
                    .map_err(encode_err)?;
            }
            write_file(temp, bytes.get_ref())
        }
        _ => {
            let bytes = codec::encode_png(pixmap).map_err(SaveError::Encode)?;
            write_file(temp, &bytes)
        }
    }
}

/// Writes a whole file, reporting a failed write as `FileStream` does.
fn write_file(path: &Path, bytes: &[u8]) -> Result<(), SaveError> {
    use std::io::Write as _;
    let mut file = std::fs::File::create(path)?;
    file.write_all(bytes)?;
    Ok(())
}

/// The image over a solid background (`FlattenOnto`): `Clear(background)`, then the pixels drawn over it.
pub fn flatten_onto(pixmap: &Pixmap, background: Color) -> Pixmap {
    let mut result = Pixmap::new(pixmap.width().max(1), pixmap.height().max(1)).expect("a pixmap of the same size");
    let fill = resample::clear_pixel(background);
    for px in result.data_mut().chunks_exact_mut(4) {
        px.copy_from_slice(&fill);
    }
    skia::draw(&mut result, pixmap, 0, 0, skia::SkBlend::SrcOver, 255);
    result
}
