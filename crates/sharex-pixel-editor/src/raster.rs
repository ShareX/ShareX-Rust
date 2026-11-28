//! Integer rasterizers (`Core/Raster.cs`). For now only the ordered dithering matrices, which palette remapping uses;
//! lines, shapes, fills and brush tips come with the drawing part of PE-04.

/// The 4x4 Bayer matrix; values are 0..15.
pub const BAYER4: [i32; 16] = [0, 8, 2, 10, 12, 4, 14, 6, 3, 11, 1, 9, 15, 7, 13, 5];

/// The 8x8 Bayer matrix; values are 0..63.
pub const BAYER8: [i32; 64] = [
    0, 32, 8, 40, 2, 34, 10, 42, 48, 16, 56, 24, 50, 18, 58, 26, 12, 44, 4, 36, 14, 46, 6, 38, 60, 28, 52, 20, 62, 30, 54, 22,
    3, 35, 11, 43, 1, 33, 9, 41, 51, 19, 59, 27, 49, 17, 57, 25, 15, 47, 7, 39, 13, 45, 5, 37, 63, 31, 55, 23, 61, 29, 53, 21,
];

/// The ordered dithering threshold in 0..1 for a pixel position, from the 8x8 matrix when `large`, else the 4x4 one.
pub fn bayer_threshold(x: i32, y: i32, large: bool) -> f32 {
    if large {
        (BAYER8[((y & 7) * 8 + (x & 7)) as usize] as f32 + 0.5) / 64.0
    } else {
        (BAYER4[((y & 3) * 4 + (x & 3)) as usize] as f32 + 0.5) / 16.0
    }
}
