using System; using System.IO; using SkiaSharp;
// The JPEG fixtures of sharex-tools' `image_converter::jpeg` tests: a fixed pattern (flat blocks, hard edges and noise),
// encoded by SkiaSharp 3.119.4 as `SKPixmap.Encode(SKJpegEncoderOptions(quality, downsample, Ignore))`.
string dir = args[0]; Directory.CreateDirectory(dir);
(int w, int h, int q, SKJpegEncoderDownsample ds, string tag)[] cases = {
    (37, 22, 95, SKJpegEncoderDownsample.Downsample420, "420"),
    (20, 13, 75, SKJpegEncoderDownsample.Downsample422, "422"),
    (11, 9, 100, SKJpegEncoderDownsample.Downsample444, "444"),
    (17, 18, 0, SKJpegEncoderDownsample.Downsample420, "420"),
    (64, 2, 50, SKJpegEncoderDownsample.Downsample420, "420"),
};
foreach (var c in cases)
{
    byte[] rgba = Pattern(c.w, c.h);
    using SKBitmap b = new(new SKImageInfo(c.w, c.h, SKColorType.Bgra8888, SKAlphaType.Opaque));
    unsafe { byte* p = (byte*)b.GetPixels(); for (int i = 0; i < c.w * c.h; i++) { p[i*4] = rgba[i*4+2]; p[i*4+1] = rgba[i*4+1]; p[i*4+2] = rgba[i*4]; p[i*4+3] = 255; } }
    using SKPixmap pm = b.PeekPixels();
    using SKData data = pm.Encode(new SKJpegEncoderOptions(c.q, c.ds, SKJpegEncoderAlphaOption.Ignore));
    File.WriteAllBytes(Path.Combine(dir, $"{c.w}x{c.h}-{c.tag}-q{c.q}.jpg"), data.ToArray());
}
static byte[] Pattern(int w, int h)
{
    byte[][] palette = { new byte[] { 255, 255, 255 }, new byte[] { 0, 0, 0 }, new byte[] { 220, 40, 30 }, new byte[] { 30, 90, 200 } };
    uint state = 0x9E3779B9u ^ (uint)(w * 65536 + h);
    byte[] rgba = new byte[w * h * 4];
    for (int y = 0; y < h; y++) for (int x = 0; x < w; x++)
    {
        int i = (y * w + x) * 4;
        if (((x / 3 + y / 2) & 1) == 1) { for (int ch = 0; ch < 3; ch++) { state ^= state << 13; state ^= state >> 17; state ^= state << 5; rgba[i + ch] = (byte)(state >> 24); } }
        else { byte[] c = palette[(x * 7 + y * 3) % 4]; rgba[i] = c[0]; rgba[i + 1] = c[1]; rgba[i + 2] = c[2]; }
        rgba[i + 3] = 255;
    }
    return rgba;
}
