using System.Buffers.Binary;
using System.Text.Json.Nodes;
using ShareX.HelpersLib;
using ShareX.PixelEditor.Core;
using SkiaSharp;
using static PixelEditorRef.Golden;

namespace PixelEditorRef;

/// <summary>PE-04 part 5c: opening images (still, with EXIF orientation, animated GIF and WebP) and cutting sheets into
/// frames. The input files are written here too, into tests/golden/import, so both sides open the same bytes.</summary>
public static class ImportScenarios
{
    // ------------------------------------------------------------------ input files

    /// <summary>A TIFF header (big-endian) with one IFD entry: the EXIF orientation.</summary>
    private static byte[] ExifOrientation(int orientation)
    {
        byte[] tiff = new byte[26];
        "MM"u8.CopyTo(tiff);
        BinaryPrimitives.WriteUInt16BigEndian(tiff.AsSpan(2), 42);
        BinaryPrimitives.WriteUInt32BigEndian(tiff.AsSpan(4), 8);
        BinaryPrimitives.WriteUInt16BigEndian(tiff.AsSpan(8), 1);
        BinaryPrimitives.WriteUInt16BigEndian(tiff.AsSpan(10), 0x0112);
        BinaryPrimitives.WriteUInt16BigEndian(tiff.AsSpan(12), 3);
        BinaryPrimitives.WriteUInt32BigEndian(tiff.AsSpan(14), 1);
        BinaryPrimitives.WriteUInt16BigEndian(tiff.AsSpan(18), (ushort)orientation);
        return tiff;
    }

    private static byte[] Encode(PixelBuffer buffer, SKEncodedImageFormat format, int quality)
    {
        using SKBitmap bitmap = buffer.ToBitmap();
        using SKData data = bitmap.Encode(format, quality);
        return data.ToArray();
    }

    private static byte[] Jpeg(PixelBuffer buffer, int? orientation)
    {
        byte[] jpeg = Encode(buffer, SKEncodedImageFormat.Jpeg, 90);
        if (orientation is not int o) return jpeg;
        byte[] exif = [.. "Exif\0\0"u8, .. ExifOrientation(o)];
        byte[] segment = new byte[4 + exif.Length];
        segment[0] = 0xFF;
        segment[1] = 0xE1;
        BinaryPrimitives.WriteUInt16BigEndian(segment.AsSpan(2), (ushort)(2 + exif.Length));
        exif.CopyTo(segment, 4);
        return [.. jpeg.AsSpan(0, 2), .. segment, .. jpeg.AsSpan(2)];
    }

    private static uint Crc(ReadOnlySpan<byte> data)
    {
        uint crc = 0xFFFFFFFF;
        foreach (byte b in data)
        {
            crc ^= b;
            for (int k = 0; k < 8; k++) crc = (crc & 1) != 0 ? 0xEDB88320 ^ (crc >> 1) : crc >> 1;
        }
        return crc ^ 0xFFFFFFFF;
    }

    private static byte[] PngChunk(string type, byte[] data)
    {
        byte[] chunk = new byte[12 + data.Length];
        BinaryPrimitives.WriteInt32BigEndian(chunk, data.Length);
        System.Text.Encoding.ASCII.GetBytes(type).CopyTo(chunk, 4);
        data.CopyTo(chunk, 8);
        BinaryPrimitives.WriteUInt32BigEndian(chunk.AsSpan(8 + data.Length), Crc(chunk.AsSpan(4, 4 + data.Length)));
        return chunk;
    }

    /// <summary>A PNG with an eXIf chunk after the header.</summary>
    private static byte[] PngWithExif(PixelBuffer buffer, int orientation)
    {
        byte[] png = Encode(buffer, SKEncodedImageFormat.Png, 100);
        return [.. png.AsSpan(0, 33), .. PngChunk("eXIf", ExifOrientation(orientation)), .. png.AsSpan(33)];
    }

    private static byte[] Riff(string type, ReadOnlySpan<byte> data)
    {
        byte[] chunk = new byte[8 + data.Length + (data.Length & 1)];
        System.Text.Encoding.ASCII.GetBytes(type).CopyTo(chunk, 0);
        BinaryPrimitives.WriteInt32LittleEndian(chunk.AsSpan(4), data.Length);
        data.CopyTo(chunk.AsSpan(8));
        return chunk;
    }

    private static void Put24(Span<byte> span, int value)
    {
        span[0] = (byte)value;
        span[1] = (byte)(value >> 8);
        span[2] = (byte)(value >> 16);
    }

    /// <summary>The chunks of a WebP still after its RIFF header, without VP8X.</summary>
    private static byte[] WebpImageChunks(PixelBuffer buffer, bool lossless, int quality = 100)
    {
        using SKBitmap bitmap = buffer.ToBitmap();
        using SKPixmap pixmap = bitmap.PeekPixels();
        using SKData data = pixmap.Encode(new SKWebpEncoderOptions(lossless ? SKWebpEncoderCompression.Lossless : SKWebpEncoderCompression.Lossy, quality));
        byte[] file = data.ToArray();
        List<byte> chunks = [];
        for (int at = 12; at + 8 <= file.Length;)
        {
            int len = BinaryPrimitives.ReadInt32LittleEndian(file.AsSpan(at + 4));
            int total = 8 + len + (len & 1);
            if (System.Text.Encoding.ASCII.GetString(file, at, 4) != "VP8X") chunks.AddRange(file.AsSpan(at, total).ToArray());
            at += total;
        }
        return [.. chunks];
    }

    private static byte[] WebpFile(int flags, int width, int height, params byte[][] chunks)
    {
        byte[] vp8x = new byte[10];
        vp8x[0] = (byte)flags;
        Put24(vp8x.AsSpan(4), width - 1);
        Put24(vp8x.AsSpan(7), height - 1);
        byte[] body = [.. "WEBP"u8, .. Riff("VP8X", vp8x), .. chunks.SelectMany(c => c)];
        return [.. Riff("RIFF", body).AsSpan(0, 8), .. body];
    }

    /// <summary>An animated WebP: each frame is (x, y, image, duration, blend, dispose to background).</summary>
    private static byte[] AnimatedWebp(int width, int height, uint background, params (int X, int Y, PixelBuffer Image, int Duration, bool Blend, bool Dispose)[] frames)
    {
        byte[] anim = new byte[6];
        BinaryPrimitives.WriteUInt32LittleEndian(anim, background);
        List<byte[]> chunks = [Riff("ANIM", anim)];
        foreach ((int x, int y, PixelBuffer image, int duration, bool blend, bool dispose) in frames)
        {
            byte[] header = new byte[16];
            Put24(header.AsSpan(0), x / 2);
            Put24(header.AsSpan(3), y / 2);
            Put24(header.AsSpan(6), image.Width - 1);
            Put24(header.AsSpan(9), image.Height - 1);
            Put24(header.AsSpan(12), duration);
            header[15] = (byte)((blend ? 0 : 2) | (dispose ? 1 : 0));
            chunks.Add(Riff("ANMF", [.. header, .. WebpImageChunks(image, true)]));
        }
        return WebpFile(0x12, width, height, [.. chunks]);
    }

    /// <summary>One GIF frame's bytes (graphic control extension to the end of its data), from IndexedImage.SaveGif, with
    /// the disposal, delay and offset set.</summary>
    private static byte[] GifFrame(IndexedImage image, int disposal, int delayCs, int left, int top)
    {
        using MemoryStream stream = new();
        image.SaveGif(stream);
        byte[] gif = stream.ToArray();
        byte[] frame = gif[13..^1];
        frame[3] = (byte)((frame[3] & 1) | (disposal << 2));
        BinaryPrimitives.WriteUInt16LittleEndian(frame.AsSpan(4), (ushort)delayCs);
        BinaryPrimitives.WriteUInt16LittleEndian(frame.AsSpan(9), (ushort)left);
        BinaryPrimitives.WriteUInt16LittleEndian(frame.AsSpan(11), (ushort)top);
        return frame;
    }

    private static byte[] Gif(int width, int height, params byte[][] frames)
    {
        byte[] header = new byte[13];
        "GIF89a"u8.CopyTo(header);
        BinaryPrimitives.WriteUInt16LittleEndian(header.AsSpan(6), (ushort)width);
        BinaryPrimitives.WriteUInt16LittleEndian(header.AsSpan(8), (ushort)height);
        header[10] = 0x70;
        byte[] loop = [0x21, 0xFF, 0x0B, .. "NETSCAPE2.0"u8, 0x03, 0x01, 0, 0, 0];
        return [.. header, .. loop, .. frames.SelectMany(f => f), 0x3B];
    }

    /// <summary>A palette image of the given size: index 0 transparent, the rest from the generator.</summary>
    private static IndexedImage Indexed(Rng rng, int width, int height, int colors, int transparentShare)
    {
        System.Drawing.Color[] palette = new System.Drawing.Color[colors];
        palette[0] = System.Drawing.Color.FromArgb(0, 0, 0, 0);
        for (int i = 1; i < colors; i++)
        {
            uint c = rng.Next();
            palette[i] = System.Drawing.Color.FromArgb(255, (byte)(c >> 16), (byte)(c >> 8), (byte)c);
        }
        byte[] pixels = new byte[width * height];
        for (int i = 0; i < pixels.Length; i++) pixels[i] = rng.Int(100) < transparentShare ? (byte)0 : (byte)(1 + rng.Int(colors - 1));
        return new IndexedImage(width, height, pixels, palette);
    }

    private static PixelBuffer Opaque(Rng rng, int width, int height)
    {
        PixelBuffer buffer = new(width, height);
        for (int i = 0; i < buffer.Pixels.Length; i++) buffer.Pixels[i] = rng.Color() | 0xFF000000;
        return buffer;
    }

    /// <summary>Smooth gradients, so lossy codecs stay close and their differences show the decoders, not the noise.</summary>
    private static PixelBuffer Gradient(int width, int height, bool alpha)
    {
        PixelBuffer buffer = new(width, height);
        for (int y = 0; y < height; y++)
            for (int x = 0; x < width; x++)
                buffer[x, y] = Argb.Make(alpha ? 64 + x * 191 / Math.Max(1, width - 1) : 255, x * 255 / Math.Max(1, width - 1), y * 255 / Math.Max(1, height - 1), 128);
        return buffer;
    }

    /// <summary>A PNG Skia writes without alpha (RGB), from an opaque bitmap.</summary>
    private static byte[] OpaquePng(PixelBuffer buffer)
    {
        using SKBitmap bitmap = new(new SKImageInfo(buffer.Width, buffer.Height, SKColorType.Bgra8888, SKAlphaType.Opaque));
        System.Runtime.InteropServices.Marshal.Copy(System.Runtime.InteropServices.MemoryMarshal.AsBytes(buffer.Pixels.AsSpan()).ToArray(), 0, bitmap.GetPixels(), buffer.Width * buffer.Height * 4);
        using SKData data = bitmap.Encode(SKEncodedImageFormat.Png, 100);
        return data.ToArray();
    }

    /// <summary>A 16-bit RGBA PNG with samples from the generator, opaque, written by hand (no filter).</summary>
    private static byte[] Png16(Rng rng, int width, int height)
    {
        byte[] header = new byte[13];
        BinaryPrimitives.WriteInt32BigEndian(header, width);
        BinaryPrimitives.WriteInt32BigEndian(header.AsSpan(4), height);
        header[8] = 16;
        header[9] = 6;
        using MemoryStream raw = new();
        using (System.IO.Compression.ZLibStream zlib = new(raw, System.IO.Compression.CompressionLevel.Optimal, true))
        {
            for (int y = 0; y < height; y++)
            {
                zlib.WriteByte(0);
                for (int i = 0; i < width * 4; i++)
                {
                    ushort v = i % 4 == 3 ? (ushort)0xFFFF : (ushort)(rng.Next() & 0xFFFF);
                    zlib.WriteByte((byte)(v >> 8));
                    zlib.WriteByte((byte)v);
                }
            }
        }
        return [0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, .. PngChunk("IHDR", header), .. PngChunk("IDAT", raw.ToArray()), .. PngChunk("IEND", [])];
    }

    /// <summary>The input files, by name, with how they are compared: "exact" (the whole document), "lossy" (the first
    /// frame's pixels within a tolerance) or "summary" (the size and the number of frames).</summary>
    public static List<(string Name, byte[] Data, string Mode)> Inputs()
    {
        Rng rng = new(41);
        List<(string, byte[], string)> files = [];
        PixelBuffer still = rng.Buffer(7, 5);
        files.Add(("still.png", Encode(still, SKEncodedImageFormat.Png, 100), "exact"));
        // Every EXIF orientation, on a picture that is not symmetric.
        PixelBuffer photo = Gradient(12, 8, false);
        photo[1, 1] = 0xFFFF0000;
        for (int o = 1; o <= 8; o++) files.Add(($"oriented-{o}.jpg", Jpeg(photo, o), "lossy"));
        files.Add(("plain.jpg", Jpeg(photo, null), "lossy"));
        files.Add(("oriented-6.png", PngWithExif(still, 6), "exact"));
        files.Add(("lossless.webp", [.. Riff("RIFF", [.. "WEBP"u8, .. WebpImageChunks(still, true)])], "exact"));
        files.Add(("oriented-8.webp", WebpFile(0x18, 7, 5, WebpImageChunks(still, true), Riff("EXIF", ExifOrientation(8))), "exact"));
        files.Add(("lossy.webp", [.. Riff("RIFF", [.. "WEBP"u8, .. WebpImageChunks(Gradient(16, 12, false), false, 90)])], "lossy"));
        files.Add(("lossy-alpha.webp", WebpFile(0x10, 16, 12, WebpImageChunks(Gradient(16, 12, true), false, 90)), "lossy"));
        byte[] png = Encode(Opaque(rng, 20, 30), SKEncodedImageFormat.Png, 100);
        files.Add(("cut-short.png", png[..(png.Length * 2 / 3)], "exact"));
        files.Add(("not-an-image.png", "not an image"u8.ToArray(), "exact"));
        files.Add(("too-wide.png", Encode(new PixelBuffer(8193, 1), SKEncodedImageFormat.Png, 100), "exact"));

        // GIF: every disposal, offsets, transparency, a frame past the canvas, delays of 0 and 2 centiseconds.
        IndexedImage full = Indexed(rng, 10, 8, 6, 20);
        files.Add(("one-frame.gif", Gif(10, 8, GifFrame(full, 0, 5, 0, 0)), "exact"));
        files.Add(("animated.gif", Gif(10, 8,
            GifFrame(full, 1, 10, 0, 0),
            GifFrame(Indexed(rng, 4, 3, 4, 30), 2, 0, 2, 1),
            GifFrame(Indexed(rng, 5, 5, 5, 40), 3, 2, 5, 3),
            GifFrame(Indexed(rng, 6, 2, 3, 50), 0, 7, 1, 6),
            GifFrame(Indexed(rng, 8, 8, 7, 10), 1, 4, 6, 4)), "exact"));
        // WebP: blending and not, disposing and not, offsets, a translucent frame, a coloured background.
        PixelBuffer translucent = rng.Buffer(6, 4);
        files.Add(("animated.webp", AnimatedWebp(12, 10, 0xFF00FF00,
            (0, 0, Opaque(rng, 12, 10), 80, false, false),
            (2, 2, translucent, 0, true, true),
            (4, 6, rng.Buffer(8, 4), 30, true, false),
            (0, 4, rng.Buffer(6, 6), 50, false, false)), "exact"));
        files.Add(("animated-transparent.webp", AnimatedWebp(8, 6, 0x00000000,
            (2, 0, rng.Buffer(6, 6), 40, true, true),
            (0, 2, rng.Buffer(4, 4), 60, true, false)), "exact"));

        // Cut short: an RGB PNG, a 16-bit PNG, a still GIF and an animated one.
        byte[] rgb = OpaquePng(Opaque(rng, 20, 30));
        files.Add(("cut-short-rgb.png", rgb[..(rgb.Length * 2 / 3)], "exact"));
        byte[] deep = Png16(rng, 12, 16);
        files.Add(("cut-short-16.png", deep[..(deep.Length * 2 / 3)], "lossy"));
        byte[] stillGif = Gif(10, 8, GifFrame(Indexed(rng, 10, 8, 6, 20), 0, 5, 0, 0));
        files.Add(("cut-short-still.gif", stillGif[..(stillGif.Length - 12)], "exact"));
        byte[] animatedGif = files.First(f => f.Item1 == "animated.gif").Item2;
        files.Add(("cut-short-animated.gif", animatedGif[..(animatedGif.Length - 12)], "summary"));
        // GIF screens that do not hold the frames: none at all, and smaller than the first frame.
        files.Add(("zero-screen.gif", Gif(0, 0, GifFrame(Indexed(rng, 4, 4, 3, 10), 0, 5, 0, 0), GifFrame(Indexed(rng, 4, 4, 3, 10), 0, 5, 0, 0)), "summary"));
        files.Add(("first-frame-big.gif", Gif(6, 4, GifFrame(Indexed(rng, 8, 6, 4, 10), 1, 5, 0, 0), GifFrame(Indexed(rng, 2, 2, 3, 10), 1, 5, 1, 1)), "summary"));
        // Named for the other format: Skia reads what the data is.
        files.Add(("webp-named.gif", files.First(f => f.Item1 == "animated.webp").Item2, "exact"));
        files.Add(("gif-named.webp", animatedGif, "exact"));
        // One frame, and a second frame that does not decode.
        files.Add(("one-frame.webp", AnimatedWebp(8, 6, 0, (2, 0, rng.Buffer(6, 6), 70, true, false)), "exact"));
        byte[] bad = AnimatedWebp(8, 6, 0, (0, 0, rng.Buffer(8, 6), 70, false, false), (0, 0, rng.Buffer(8, 6), 30, true, false));
        int second = bad.AsSpan().LastIndexOf("VP8L"u8);
        bad[second + 8] = 0;
        files.Add(("bad-second-frame.webp", bad, "exact"));
        // An EXIF chunk the VP8X header does not announce: Skia does not read it.
        files.Add(("exif-unflagged.webp", WebpFile(0x10, 7, 5, WebpImageChunks(still, true), Riff("EXIF", ExifOrientation(6))), "exact"));
        // Frames that are part of a large canvas.
        files.Add(("large-parts.gif", Gif(2400, 2400,
            GifFrame(Indexed(rng, 2300, 2300, 2, 100), 1, 5, 0, 0),
            GifFrame(Indexed(rng, 2300, 2300, 2, 100), 1, 5, 100, 100),
            GifFrame(Indexed(rng, 2300, 2300, 2, 100), 1, 5, 50, 50)), "summary"));
        return files;
    }

    public static Golden ImportChecks(string goldenFolder)
    {
        Golden g = new("import");
        string folder = Path.Combine(goldenFolder, "import");
        Directory.CreateDirectory(folder);
        JsonObject opened = [];
        foreach ((string name, byte[] data, string mode) in Inputs())
        {
            string path = Path.Combine(folder, name);
            File.WriteAllBytes(path, data);
            try
            {
                Sprite sprite = SpriteFile.Load(path, "Layer 1");
                opened[name] = mode switch
                {
                    "lossy" => new JsonObject
                    {
                        ["size"] = new JsonArray(sprite.Width, sprite.Height),
                        ["frames"] = sprite.Frames.Count,
                        ["pixels"] = Buffer(Compositor.Flatten(sprite, 0, false)),
                    },
                    "summary" => new JsonObject
                    {
                        ["size"] = new JsonArray(sprite.Width, sprite.Height),
                        ["frames"] = sprite.Frames.Count,
                    },
                    _ => OpsScenarios.Dump(sprite),
                };
            }
            catch (Exception)
            {
                opened[name] = "error";
            }
        }
        g.Add("opened", opened);

        // Sheets cut into frames.
        Rng rng = new(43);
        PixelBuffer sheet = rng.Buffer(13, 9);
        for (int y = 0; y < 4; y++)
            for (int x = 0; x < 4; x++)
                sheet[4 + x, y] = 0;
        JsonObject cut = [];
        foreach ((string name, int w, int h, int padding, int spacing, bool skip, int duration) in SheetCuts)
            cut[name] = OpsScenarios.Dump(SpriteFile.FromSheet(sheet, w, h, padding, spacing, skip, "Sheet", "Cells", duration));
        // Every cell empty and skipped: one empty frame is left.
        cut["all-skipped"] = OpsScenarios.Dump(SpriteFile.FromSheet(new PixelBuffer(8, 8), 4, 4, 0, 0, true, "Sheet", "Cells", 100));
        g.Add("sheets", cut);
        return g;
    }

    public static readonly (string Name, int Width, int Height, int Padding, int Spacing, bool SkipEmpty, int Duration)[] SheetCuts =
    [
        ("4x4", 4, 4, 0, 0, false, 100),
        ("4x4-skip", 4, 4, 0, 0, true, 100),
        ("3x2-padded", 3, 2, 1, 1, false, 70),
        ("whole", 13, 9, 0, 0, false, 100),
        ("too-big", 40, 40, 0, 0, false, 100),
        ("zero", 0, -5, 0, 0, true, 100),
        ("none-fit", 5, 5, 6, 0, false, 100),
    ];
}
