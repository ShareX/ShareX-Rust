// Regenerates crates/sharex-photo-editor/tests/fixtures/jpeg-cut (#931): dotnet run -c Release -- <that folder>
// Writes Skia JPEGs and, for every cut length, how many top rows Skia's decoder keeps (rows with any opaque pixel).
using SkiaSharp;
using System.IO;
var outDir = args[0];
Directory.CreateDirectory(outDir);
var cases = new (string name, int w, int h, SKJpegEncoderDownsample ds, bool gray)[] {
    ("s420", 37, 45, SKJpegEncoderDownsample.Downsample420, false),
    ("s422", 37, 45, SKJpegEncoderDownsample.Downsample422, false),
    ("s444", 37, 45, SKJpegEncoderDownsample.Downsample444, false),
    ("gray", 37, 45, SKJpegEncoderDownsample.Downsample444, true),
};
foreach (var c in cases) {
    using var bmp = new SKBitmap(c.w, c.h, c.gray ? SKColorType.Gray8 : SKColorType.Rgba8888, SKAlphaType.Opaque);
    for (int y = 0; y < c.h; y++) for (int x = 0; x < c.w; x++)
        bmp.SetPixel(x, y, new SKColor((byte)(x * 7), (byte)(y * 5), (byte)((x * y) & 255)));
    using var pix = bmp.PeekPixels();
    using var data = pix.Encode(new SKJpegEncoderOptions(80, c.ds, SKJpegEncoderAlphaOption.Ignore));
    var bytes = data.ToArray();
    File.WriteAllBytes(Path.Combine(outDir, c.name + ".jpg"), bytes);
    using var w = new StreamWriter(Path.Combine(outDir, c.name + ".rows"));
    for (int len = 0; len <= bytes.Length; len++) {
        // SkiaImageHelpers.Decode: SKCodec over the bytes, a transparent BGRA premultiplied bitmap, GetPixels.
        using var sdata = SKData.CreateCopy(bytes.AsSpan(0, len).ToArray());
        using var codec = SKCodec.Create(sdata);
        if (codec == null) { w.WriteLine($"{len} none"); continue; }
        using var decoded = new SKBitmap(new SKImageInfo(codec.Info.Width, codec.Info.Height, SKColorType.Bgra8888, SKAlphaType.Premul));
        decoded.Erase(SKColors.Transparent);
        var result = codec.GetPixels(decoded.Info, decoded.GetPixels());
        if (result != SKCodecResult.Success && result != SKCodecResult.IncompleteInput) { w.WriteLine($"{len} fail"); continue; }
        int kept = 0;
        for (int y = 0; y < decoded.Height; y++) { bool any = false; for (int x = 0; x < decoded.Width; x++) if (decoded.GetPixel(x, y).Alpha != 0) { any = true; break; } if (any) kept = y + 1; }
        w.WriteLine($"{len} {kept}");
    }
}
