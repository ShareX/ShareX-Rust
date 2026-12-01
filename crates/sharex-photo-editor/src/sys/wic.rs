//! HEIF and AVIF images through the Windows Imaging Component's HEIF decoder (#1022), which decodes HEVC- and
//! AV1-coded images where Windows' HEVC and AV1 codecs are installed.
//!
//! C# lists these formats but can't open them: its fallback is GDI+, which has no HEIF codec (#1028). This decodes
//! them the way that fallback would have handed them on: frame 0, as the decoder gives it (the HEIF decoder applies
//! the file's `irot` and `imir` itself and returns 8-bit pixels), no colour management, converted to straight BGRA.

use windows::Win32::Foundation::{WINCODEC_ERR_BADIMAGE, WINCODEC_ERR_COMPONENTINITIALIZEFAILURE, WINCODEC_ERR_COMPONENTNOTFOUND};
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_ContainerFormatHeif, GUID_WICPixelFormat32bppBGRA, IWICImagingFactory, WICConvertBitmapSource,
    WICDecodeMetadataCacheOnDemand,
};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize};
use windows::core::HRESULT;

use super::{SystemDecodeError, SystemImage};

/// Media Foundation found no decoder for the image's coding (`MF_E_TOPO_CODEC_NOT_FOUND`), without building the
/// whole of its bindings for one code.
const MF_E_TOPO_CODEC_NOT_FOUND: HRESULT = HRESULT(0xC00D5212_u32 as i32);

/// COM for the calling thread, released when dropped if this call initialised it. A thread already in a
/// single-threaded apartment (`RPC_E_CHANGED_MODE`) keeps it: WIC's components run in either.
struct Com(bool);

impl Drop for Com {
    fn drop(&mut self) {
        if self.0 {
            unsafe { CoUninitialize() };
        }
    }
}

/// Whether a failure means the system can't decode this kind of image at all (no HEIF decoder, or no codec for the
/// image's coding) rather than that the file is damaged. Measured here: an image coded in a format the HEIF decoder
/// doesn't know fails with `WINCODEC_ERR_BADIMAGE`; a cut-off file with `MF_E_INVALID_FILE_FORMAT`. The codes for a
/// missing HEVC or AV1 extension are the documented ones; this machine has both, so they aren't measured.
fn codec_missing(code: HRESULT) -> bool {
    [WINCODEC_ERR_COMPONENTNOTFOUND, WINCODEC_ERR_COMPONENTINITIALIZEFAILURE, WINCODEC_ERR_BADIMAGE, MF_E_TOPO_CODEC_NOT_FOUND].contains(&code)
}

/// Decodes a HEIF file (HEIC, AVIF) to straight BGRA, row by row, or says why it can't.
pub(crate) fn decode_heif(bytes: &[u8], max_bytes: u64) -> Result<SystemImage, SystemDecodeError> {
    let _com = Com(unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok());
    let missing = |e: windows::core::Error| if codec_missing(e.code()) { SystemDecodeError::NoCodec(e.message()) } else { SystemDecodeError::Failed(e.message()) };
    unsafe {
        let factory: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).map_err(|e| SystemDecodeError::NoCodec(e.message()))?;
        // The HEIF decoder by name, so only the HEIF container comes this way whatever the file is called; without it
        // (a Windows without the HEIF extension) creating it fails.
        let decoder = factory.CreateDecoder(&GUID_ContainerFormatHeif, std::ptr::null()).map_err(|e| SystemDecodeError::NoCodec(e.message()))?;
        let stream = factory.CreateStream().map_err(missing)?;
        // The stream reads `bytes` in place; it and the decoder are dropped before this returns.
        stream.InitializeFromMemory(bytes).map_err(missing)?;
        decoder.Initialize(&stream, WICDecodeMetadataCacheOnDemand).map_err(missing)?;
        let frame = decoder.GetFrame(0).map_err(missing)?;
        let (mut width, mut height) = (0, 0);
        frame.GetSize(&mut width, &mut height).map_err(missing)?;
        if width == 0 || height == 0 || u64::from(width) * u64::from(height) * 4 > max_bytes {
            return Err(SystemDecodeError::Failed("the image is too large to decode".into()));
        }
        let source = WICConvertBitmapSource(&GUID_WICPixelFormat32bppBGRA, &frame).map_err(missing)?;
        let stride = width * 4;
        let mut bgra = vec![0u8; stride as usize * height as usize];
        source.CopyPixels(std::ptr::null(), stride, &mut bgra).map_err(missing)?;
        Ok(SystemImage { width, height, bgra })
    }
}
