//! Fonts as Skia's DirectWrite font manager sees them (`SkFontMgr_DirectWrite`, which `SKFontManager.Default` is on
//! Windows): the system font collection of `IDWriteFactory::GetSystemFontCollection`, its families named in the user's
//! locale (`sk_get_locale_string`), and a family's face for a weight and slant from `GetFirstMatchingFont`
//! (`onLegacyMakeTypeface`). The collection groups faces into weight-width-slope families, takes in fonts installed by
//! app packages, and lists a variable font's named instances.

use std::path::PathBuf;

use windows::Win32::Globalization::GetUserDefaultLocaleName;
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_AXIS_VALUE, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_ITALIC, DWRITE_FONT_STYLE_NORMAL,
    DWRITE_FONT_WEIGHT_BOLD, DWRITE_FONT_WEIGHT_NORMAL, DWriteCreateFactory, IDWriteFactory, IDWriteFactory3, IDWriteFont, IDWriteFontCollection, IDWriteFontFace,
    IDWriteFontFace5, IDWriteFontFile, IDWriteLocalFontFileLoader, IDWriteLocalizedStrings,
};
use windows::core::{BOOL, Interface, PCWSTR};

use super::SystemFace;

/// The system font collection, made once per call (DirectWrite caches it itself).
fn collection() -> Option<IDWriteFontCollection> {
    unsafe {
        let factory: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED).ok()?;
        let mut collection = None;
        factory.GetSystemFontCollection(&mut collection, false).ok()?;
        collection
    }
}

/// The user's default locale name, NUL-terminated, as Skia passes it to `FindLocaleName`.
fn locale() -> Vec<u16> {
    let mut name = [0u16; 85];
    let n = unsafe { GetUserDefaultLocaleName(&mut name) };
    if n > 0 { name[..n as usize].to_vec() } else { vec![0] }
}

/// `sk_get_locale_string`: the name in `locale`, else the first one.
fn localized(names: &IDWriteLocalizedStrings, locale: &[u16]) -> Option<String> {
    unsafe {
        let (mut index, mut exists) = (0u32, BOOL(0));
        if names.FindLocaleName(PCWSTR(locale.as_ptr()), &mut index, &mut exists).is_err() || !exists.as_bool() {
            index = 0;
        }
        let len = names.GetStringLength(index).ok()?;
        let mut buffer = vec![0u16; len as usize + 1];
        names.GetString(index, &mut buffer).ok()?;
        Some(String::from_utf16_lossy(&buffer[..len as usize]))
    }
}

/// Every family's name, in the collection's order (`onCountFamilies`, `onGetFamilyName`).
pub(crate) fn families() -> Option<Vec<String>> {
    let collection = collection()?;
    let locale = locale();
    unsafe {
        let count = collection.GetFontFamilyCount();
        Some((0..count).filter_map(|i| collection.GetFontFamily(i).ok()?.GetFamilyNames().ok().and_then(|n| localized(&n, &locale))).collect())
    }
}

/// The path of a font file, if it is a local file.
fn file_path(file: &IDWriteFontFile) -> Option<PathBuf> {
    unsafe {
        let loader: IDWriteLocalFontFileLoader = file.GetLoader().ok()?.cast().ok()?;
        let (mut key, mut key_size) = (std::ptr::null_mut(), 0u32);
        file.GetReferenceKey(&mut key, &mut key_size).ok()?;
        let len = loader.GetFilePathLengthFromKey(key, key_size).ok()?;
        let mut path = vec![0u16; len as usize + 1];
        loader.GetFilePathFromKey(key, key_size, &mut path).ok()?;
        Some(PathBuf::from(String::from_utf16_lossy(&path[..len as usize])))
    }
}

/// The file behind a font face, if it is a local file.
fn face_file(face: &IDWriteFontFace) -> Option<PathBuf> {
    unsafe {
        let mut count = 0u32;
        face.GetFiles(&mut count, None).ok()?;
        if count == 0 {
            return None;
        }
        let mut files: Vec<Option<IDWriteFontFile>> = vec![None; count as usize];
        face.GetFiles(&mut count, Some(files.as_mut_ptr())).ok()?;
        file_path(&files.into_iter().next()??)
    }
}

/// A font's file, face index and, for a variable font's named instance, its axis values.
fn system_face(font: &IDWriteFont) -> Option<SystemFace> {
    unsafe {
        let face = font.CreateFontFace().ok()?;
        let path = face_file(&face)?;
        let index = face.GetIndex();
        let mut axes = Vec::new();
        if let Ok(face5) = face.cast::<IDWriteFontFace5>()
            && face5.HasVariations().as_bool()
        {
            let mut values = vec![DWRITE_FONT_AXIS_VALUE::default(); face5.GetFontAxisValueCount() as usize];
            if face5.GetFontAxisValues(&mut values).is_ok() {
                axes = values.iter().map(|v| (v.axisTag.0.to_le_bytes(), v.value)).collect();
            }
        }
        Some(SystemFace { path, index, axes })
    }
}

/// The files of every system font (fonts installed by app packages too), each once, from the system font set: the
/// same fonts as the collection, without making a face of each.
pub(crate) fn font_files() -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = Vec::new();
    unsafe {
        let Ok(factory) = DWriteCreateFactory::<IDWriteFactory3>(DWRITE_FACTORY_TYPE_SHARED) else { return files };
        let Ok(set) = factory.GetSystemFontSet() else { return files };
        for i in 0..set.GetFontCount() {
            let Some(path) = set.GetFontFaceReference(i).ok().and_then(|r| r.GetFontFile().ok()).and_then(|f| file_path(&f)) else { continue };
            if !files.contains(&path) {
                files.push(path);
            }
        }
    }
    files
}

/// The face Skia's `onLegacyMakeTypeface` takes for a family in a weight and slant: the family found by name (ignoring
/// case, as `FindFamilyName` does), then `GetFirstMatchingFont`. `None` when the collection has no such family.
pub(crate) fn match_face(family: &str, bold: bool, italic: bool) -> Option<SystemFace> {
    let collection = collection()?;
    let name: Vec<u16> = family.encode_utf16().chain(std::iter::once(0)).collect();
    unsafe {
        let (mut index, mut exists) = (0u32, BOOL(0));
        collection.FindFamilyName(PCWSTR(name.as_ptr()), &mut index, &mut exists).ok()?;
        if !exists.as_bool() {
            return None;
        }
        let weight = if bold { DWRITE_FONT_WEIGHT_BOLD } else { DWRITE_FONT_WEIGHT_NORMAL };
        let style = if italic { DWRITE_FONT_STYLE_ITALIC } else { DWRITE_FONT_STYLE_NORMAL };
        let font = collection.GetFontFamily(index).ok()?.GetFirstMatchingFont(weight, DWRITE_FONT_STRETCH_NORMAL, style).ok()?;
        system_face(&font)
    }
}
