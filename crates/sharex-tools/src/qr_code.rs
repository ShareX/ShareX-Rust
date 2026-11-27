//! QR code (`TaskHelpers.GenerateQRCode`, `BarcodeScan`, `CheckQRCodeContent`): a QR code made from text, and the QR
//! codes and barcodes found in an image, through `rxing`, the Rust port of the ZXing library the C# app uses. The
//! window is in `sharex-app`.

use image::RgbaImage;
use rxing::{BarcodeFormat, DecodeHintValue, DecodeHints, EncodeHintValue, EncodeHints, Writer};

/// `CheckQRCodeContent`: text that fits a QR code, at most 2952 bytes of UTF-8.
pub fn check_content(text: &str) -> bool {
    !text.is_empty() && text.len() <= 2952
}

/// `GenerateQRCode`: a `size` x `size` QR code (`QrCodeEncodingOptions`: UTF-8, margin 1), black on white, or `None`
/// for text that doesn't fit or can't be encoded.
pub fn generate(text: &str, size: u32) -> Option<RgbaImage> {
    if !check_content(text) {
        return None;
    }
    let hints = EncodeHints::default().with(EncodeHintValue::CharacterSet("UTF-8".into())).with(EncodeHintValue::Margin("1".into()));
    let size = i32::try_from(size).ok()?;
    let matrix = rxing::qrcode::QRCodeWriter.encode_with_hints(text, &BarcodeFormat::QR_CODE, size, size, &hints).ok()?;
    let (w, h) = (matrix.getWidth(), matrix.getHeight());
    Some(RgbaImage::from_fn(w, h, |x, y| if matrix.get(x, y) { image::Rgba([0, 0, 0, 255]) } else { image::Rgba([255, 255, 255, 255]) }))
}

/// ZXing.Net's `RGBLuminanceSource` for `BGRA32`: the weighted luminance, blended with white by the alpha.
fn luminance(p: [u8; 4]) -> u8 {
    let [r, g, b, a] = p.map(u32::from);
    let luma = (19562 * r + 38550 * g + 7424 * b) >> 16;
    ((luma * a + 255 * (255 - a)) >> 8).min(255) as u8
}

/// `BarcodeScan`: the text of every QR code and barcode found in `image` (`DecodeMultiple` with `TryHarder` and
/// `TryInverted`), empty ones left out.
pub fn scan(image: &RgbaImage) -> Vec<String> {
    let (w, h) = image.dimensions();
    if w == 0 || h == 0 {
        return Vec::new();
    }
    let luma: Vec<u8> = image.pixels().map(|p| luminance(p.0)).collect();
    let mut hints = DecodeHints::default().with(DecodeHintValue::TryHarder(true)).with(DecodeHintValue::AlsoInverted(true));
    match rxing::helpers::detect_multiple_in_luma_with_hints(luma, w, h, &mut hints) {
        Ok(results) => {
            let mut texts: Vec<String> = Vec::new();
            for r in results {
                let text = r.getText().to_string();
                if !text.is_empty() && !texts.contains(&text) {
                    texts.push(text);
                }
            }
            texts
        }
        Err(_) => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn content_is_limited_to_2952_bytes() {
        assert!(!check_content(""));
        assert!(check_content(&"a".repeat(2952)));
        assert!(!check_content(&"a".repeat(2953)));
        // Bytes of UTF-8, not characters.
        assert!(!check_content(&"é".repeat(1477)));
    }

    #[test]
    fn a_generated_code_scans_back() {
        let image = generate("https://getsharex.com", 200).unwrap();
        assert_eq!(image.dimensions(), (200, 200));
        // Margin 1: the corner pixel is white, the finder pattern starts soon after.
        assert_eq!(image.get_pixel(0, 0).0, [255, 255, 255, 255]);
        assert_eq!(scan(&image), vec!["https://getsharex.com".to_string()]);
    }

    #[test]
    fn unicode_and_inverted_codes_are_read() {
        let mut image = generate("ShareX ✓ 日本", 240).unwrap();
        assert_eq!(scan(&image), vec!["ShareX ✓ 日本".to_string()]);
        for p in image.pixels_mut() {
            p.0 = [255 - p.0[0], 255 - p.0[1], 255 - p.0[2], 255];
        }
        assert_eq!(scan(&image), vec!["ShareX ✓ 日本".to_string()]);
    }

    #[test]
    fn nothing_is_found_in_a_blank_image() {
        assert!(scan(&RgbaImage::from_pixel(50, 50, image::Rgba([255, 255, 255, 255]))).is_empty());
        assert!(generate("", 100).is_none());
    }
}
