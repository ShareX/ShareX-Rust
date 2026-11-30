// Parity cases for BMP and GIF files cut off part way (#923), which the C# Photo editor opens with the part its
// codec decoded: Skia's BMP codec and its Wuffs GIF codec return `IncompleteInput` and keep what they read, the rest
// transparent. The fixtures go in tests/golden/cut; every prefix of each is decoded with ImageIO.DecodeImage into
// cut.bin, and cut.txt lists each run of lengths with one outcome. An outcome Skia's codec gave is "opened"; one only
// GDI+ gave (ImageIO's Windows-only fallback after Skia failed) is "opened by GDI+". The Rust tests are in
// crates/sharex-photo-editor/tests/image_io.rs.
//
//   PhotoEditorRef <output folder> cut      writes only these
using System.Text;
using ShareX.HelpersLib;
using ShareX.PhotoEditor.Core;
using SkiaSharp;
using static Fixtures;

static class Part15
{
    static void U16(List<byte> b, int v) { b.Add((byte)v); b.Add((byte)(v >> 8)); }
    static void U32(List<byte> b, long v) { for (int i = 0; i < 4; i++) b.Add((byte)(v >> (8 * i))); }

    /// <summary>A BMP: the file header, an info header of `infoBytes` (40 BITMAPINFOHEADER, 108 V4, 12 OS/2 1.x), the
    /// colour masks after a 40-byte header when `masks` is given with compression 3, the palette (BGRA quads, or BGR
    /// triples for OS/2) and the pixel data as stored.</summary>
    static byte[] Bmp(int w, int h, int bpp, int compression, byte[] palette, byte[] pixels, int infoBytes = 40, uint[]? masks = null, int colorsUsed = 0)
    {
        List<byte> info = [];
        if (infoBytes == 12)
        {
            U32(info, 12); U16(info, w); U16(info, h); U16(info, 1); U16(info, bpp);
        }
        else
        {
            U32(info, infoBytes); U32(info, w); U32(info, h); U16(info, 1); U16(info, bpp); U32(info, compression);
            U32(info, pixels.Length); U32(info, 2835); U32(info, 2835); U32(info, colorsUsed); U32(info, 0);
            if (infoBytes >= 108)
            {
                foreach (uint m in masks ?? [0, 0, 0, 0]) U32(info, m);
                U32(info, 0x73524742); // 'sRGB'
                for (int i = 0; i < 12; i++) U32(info, 0);
            }
            while (info.Count < infoBytes) info.Add(0);
        }
        List<byte> extra = [];
        if (masks != null && infoBytes == 40) foreach (uint m in masks.Take(3)) U32(extra, m);
        int offset = 14 + info.Count + extra.Count + palette.Length;
        List<byte> f = [(byte)'B', (byte)'M'];
        U32(f, offset + pixels.Length); U32(f, 0); U32(f, offset);
        f.AddRange(info); f.AddRange(extra); f.AddRange(palette); f.AddRange(pixels);
        return [.. f];
    }

    /// <summary>`n` palette entries (BGRA quads with a zero fourth byte, or BGR triples).</summary>
    static byte[] Palette(int n, bool quads = true) => Enumerable.Range(0, n)
        .SelectMany(i => quads
            ? new[] { (byte)(i * 37 + 5), (byte)(255 - i * 23), (byte)(i * 61 + 90), (byte)0 }
            : new[] { (byte)(i * 37 + 5), (byte)(255 - i * 23), (byte)(i * 61 + 90) })
        .ToArray();

    /// <summary>Uncompressed rows, bottom-up unless `topDown`, each padded to four bytes. `px` gives a pixel's bits
    /// (an index for 1, 4 and 8 bits) or its bytes as stored.</summary>
    static byte[] Rows(int w, int h, int bpp, bool topDown, Func<int, int, long> px)
    {
        int rowBytes = (w * bpp + 31) / 32 * 4;
        byte[] data = new byte[rowBytes * h];
        for (int r = 0; r < h; r++)
        {
            int y = topDown ? r : h - 1 - r;
            for (int x = 0; x < w; x++)
            {
                long v = px(x, y);
                if (bpp < 8)
                {
                    int bit = x * bpp;
                    data[r * rowBytes + bit / 8] |= (byte)(v << (8 - bpp - bit % 8));
                }
                else
                {
                    for (int i = 0; i < bpp / 8; i++) data[r * rowBytes + x * bpp / 8 + i] = (byte)(v >> (8 * i));
                }
            }
        }
        return data;
    }

    /// <summary>An 8-bit RLE stream: per row an encoded run, an absolute run and a delta on one row, then EOL; EOF at
    /// the end.</summary>
    static byte[] Rle8(int w, int h)
    {
        List<byte> d = [];
        for (int y = 0; y < h; y++)
        {
            if (y == 2)
            {
                d.AddRange([3, (byte)(y + 1)]);
                d.AddRange([0, 2, 2, 0]); // two pixels skipped
                d.AddRange([0, 3, 7, 8, 9, 0]); // absolute, padded to even
                d.AddRange([(byte)(w - 8), 4]);
            }
            else
            {
                d.AddRange([4, (byte)y]);
                d.AddRange([0, 3, (byte)(10 + y), (byte)(11 + y), (byte)(12 + y), 0]);
                d.AddRange([(byte)(w - 7), 5]);
            }
            d.AddRange([0, 0]);
        }
        d.AddRange([0, 1]);
        return [.. d];
    }

    /// <summary>A 24-bit RLE stream (compression 4 at 24 bits): an encoded run of a BGR colour, an absolute run of
    /// three pixels (nine bytes, padded to even), and the rest of the row encoded.</summary>
    static byte[] Rle24(int w, int h)
    {
        List<byte> d = [];
        for (int y = 0; y < h; y++)
        {
            d.AddRange([2, (byte)(y * 40), (byte)(200 - y * 30), (byte)(y * 9 + 1)]);
            d.AddRange([0, 3, 10, 20, 30, 40, 50, 60, 70, 80, (byte)(90 + y), 0]);
            d.AddRange([(byte)(w - 5), 250, 128, (byte)(y * 60)]);
            d.AddRange([0, 0]);
        }
        d.AddRange([0, 1]);
        return [.. d];
    }

    /// <summary>A 4-bit RLE stream, as `Rle8` with nibbles, and a delta that moves down a row.</summary>
    static byte[] Rle4(int w, int h)
    {
        List<byte> d = [];
        for (int y = 0; y < h; y++)
        {
            if (y == 1)
            {
                d.AddRange([5, 0x12]);
                d.AddRange([0, 2, 1, 1]); // one right and one down: row 1 ends here
                d.AddRange([0, 5, 0x34, 0x56, 0x70, 0]); // absolute, five pixels in three bytes, padded to even
                d.AddRange([0, 0]);
                y++;
                continue;
            }
            d.AddRange([4, (byte)(0x10 * (y % 16) + 3)]);
            d.AddRange([0, 4, 0xAB, 0xCD]);
            d.AddRange([(byte)(w - 8), 0x9E]);
            d.AddRange([0, 0]);
        }
        d.AddRange([0, 1]);
        return [.. d];
    }

    /// <summary>GIF LZW data for `indices`, in sub-blocks of at most `block` bytes, with each code as wide as the
    /// decoder expects it.</summary>
    static byte[] Lzw(int minCodeSize, IReadOnlyList<int> indices, int block)
    {
        int clear = 1 << minCodeSize, eoi = clear + 1;
        List<byte> bytes = [];
        int acc = 0, bits = 0;
        // The decoder's next free code before it reads each code: it adds an entry for every code but the first after
        // a clear.
        int emitted = 0;
        void Emit(int code)
        {
            int next = eoi + 1 + Math.Max(0, emitted - 1);
            int size = Math.Min(12, Math.Max(minCodeSize + 1, 32 - System.Numerics.BitOperations.LeadingZeroCount((uint)next)));
            acc |= code << bits; bits += size;
            while (bits >= 8) { bytes.Add((byte)acc); acc >>= 8; bits -= 8; }
            emitted++;
        }
        Dictionary<(int, int), int> dict = [];
        int nextCode = eoi + 1;
        Emit(clear);
        emitted = 0;
        int prefix = indices[0];
        for (int i = 1; i < indices.Count; i++)
        {
            int k = indices[i];
            if (dict.TryGetValue((prefix, k), out int code)) { prefix = code; continue; }
            Emit(prefix);
            dict[(prefix, k)] = nextCode++;
            prefix = k;
        }
        Emit(prefix);
        Emit(eoi);
        if (bits > 0) bytes.Add((byte)acc);
        List<byte> o = [(byte)minCodeSize];
        for (int i = 0; i < bytes.Count; i += block)
        {
            int n = Math.Min(block, bytes.Count - i);
            o.Add((byte)n);
            o.AddRange(bytes.Skip(i).Take(n));
        }
        o.Add(0);
        return [.. o];
    }

    record GifFrame(int X, int Y, int W, int H, Func<int, int, int> Index, byte[]? LocalTable = null, int Transparent = -1, bool Interlaced = false, int Block = 255, int Delay = 10);

    /// <summary>A GIF89a with a global table of `global` colours (none when 0) and the frames given.</summary>
    static byte[] Gif(int w, int h, int global, params GifFrame[] frames)
    {
        List<byte> f = [.. Encoding.ASCII.GetBytes("GIF89a")];
        U16(f, w); U16(f, h);
        int globalBits = global > 0 ? (int)Math.Ceiling(Math.Log2(global)) : 1;
        f.Add((byte)(global > 0 ? 0x80 | (globalBits - 1) << 4 | (globalBits - 1) : 0));
        f.Add(0); f.Add(0);
        if (global > 0) f.AddRange(GifTable(1 << globalBits, 0));
        if (frames.Length > 1)
        {
            f.AddRange([0x21, 0xFF, 11, .. Encoding.ASCII.GetBytes("NETSCAPE2.0"), 3, 1, 0, 0, 0]);
        }
        foreach (GifFrame fr in frames)
        {
            f.AddRange([0x21, 0xF9, 4, (byte)(fr.Transparent >= 0 ? 0x05 : 0x04), (byte)fr.Delay, 0, (byte)Math.Max(0, fr.Transparent), 0]);
            f.Add(0x2C);
            U16(f, fr.X); U16(f, fr.Y); U16(f, fr.W); U16(f, fr.H);
            int localBits = fr.LocalTable != null ? (int)Math.Log2(fr.LocalTable.Length / 3) : 0;
            f.Add((byte)((fr.LocalTable != null ? 0x80 | (localBits - 1) : 0) | (fr.Interlaced ? 0x40 : 0)));
            if (fr.LocalTable != null) f.AddRange(fr.LocalTable);
            List<int> rows = [];
            if (fr.Interlaced)
            {
                foreach (var (start, step) in new[] { (0, 8), (4, 8), (2, 4), (1, 2) })
                    for (int y = start; y < fr.H; y += step) rows.Add(y);
            }
            else rows.AddRange(Enumerable.Range(0, fr.H));
            List<int> indices = [];
            foreach (int y in rows) for (int x = 0; x < fr.W; x++) indices.Add(fr.Index(x, y));
            int bitsUsed = fr.LocalTable != null ? localBits : globalBits;
            f.AddRange(Lzw(Math.Max(2, bitsUsed), indices, fr.Block));
        }
        f.Add(0x3B);
        return [.. f];
    }

    /// <summary>A colour table of `n` RGB entries.</summary>
    static byte[] GifTable(int n, int seed) => Enumerable.Range(0, n)
        .SelectMany(i => new[] { (byte)(i * 41 + seed), (byte)(200 - i * 19 + seed), (byte)(i * 73 + 30) })
        .ToArray();

    /// <summary>An image GDI+ writes as `format`, from a pattern of `w` x `h`.</summary>
    static byte[] GdiImage(int w, int h, System.Drawing.Imaging.ImageFormat format)
    {
        using System.Drawing.Bitmap bitmap = new(w, h, System.Drawing.Imaging.PixelFormat.Format24bppRgb);
        for (int y = 0; y < h; y++)
            for (int x = 0; x < w; x++)
                bitmap.SetPixel(x, y, System.Drawing.Color.FromArgb((x * 23) & 255, (y * 37) & 255, ((x + y) * 11) & 255));
        using MemoryStream ms = new();
        bitmap.Save(ms, format);
        return ms.ToArray();
    }

    public static List<(string Name, byte[] Bytes)> Files()
    {
        long Bgr(int x, int y) => (x * 31 + 7) | ((long)(y * 45 + 3) << 8) | ((long)((x + y) * 17) << 16);
        return
        [
            ("bmp24.bmp", Bmp(7, 5, 24, 0, [], Rows(7, 5, 24, false, Bgr))),
            ("bmp24_topdown.bmp", Bmp(7, -5, 24, 0, [], Rows(7, 5, 24, true, Bgr))),
            ("bmp32.bmp", Bmp(5, 4, 32, 0, [], Rows(5, 4, 32, false, (x, y) => Bgr(x, y) | ((long)(x * 50) << 24)))),
            ("bmp32_alpha.bmp", Bmp(5, 4, 32, 3, [], Rows(5, 4, 32, false, (x, y) => Bgr(x, y) | ((long)(x * 50 + y * 10) << 24)), 108, [0x00FF0000, 0x0000FF00, 0x000000FF, 0xFF000000])),
            ("bmp16.bmp", Bmp(5, 4, 16, 3, [], Rows(5, 4, 16, false, (x, y) => (x * 6) << 11 | (y * 15) << 5 | (x + y) * 3), 40, [0xF800, 0x07E0, 0x001F])),
            ("bmp8.bmp", Bmp(7, 5, 8, 0, Palette(16), Rows(7, 5, 8, false, (x, y) => (x + 2 * y) % 16), colorsUsed: 16)),
            ("bmp8_short_palette.bmp", Bmp(7, 5, 8, 0, Palette(4), Rows(7, 5, 8, false, (x, y) => (x + 2 * y) % 6), colorsUsed: 4)),
            ("bmp8_topdown.bmp", Bmp(7, -5, 8, 0, Palette(16), Rows(7, 5, 8, true, (x, y) => (x + 2 * y) % 16), colorsUsed: 16)),
            ("bmp4.bmp", Bmp(9, 5, 4, 0, Palette(16), Rows(9, 5, 4, false, (x, y) => (x + 3 * y) % 16))),
            ("bmp1.bmp", Bmp(19, 5, 1, 0, Palette(2), Rows(19, 5, 1, false, (x, y) => (x + y) % 3 == 0 ? 1 : 0))),
            ("bmp_os2.bmp", Bmp(7, 5, 8, 0, Palette(256, false), Rows(7, 5, 8, false, (x, y) => (x * 30 + y) % 256), 12)),
            ("rle8.bmp", Bmp(12, 5, 8, 1, Palette(16), Rle8(12, 5), colorsUsed: 16)),
            ("rle4.bmp", Bmp(12, 5, 4, 2, Palette(16), Rle4(12, 5), colorsUsed: 16)),
            ("rle24.bmp", Bmp(6, 4, 24, 4, [], Rle24(6, 4))),
            ("gdi.bmp", GdiImage(7, 5, System.Drawing.Imaging.ImageFormat.Bmp)),
            ("still.gif", Gif(7, 5, 8, new GifFrame(0, 0, 7, 5, (x, y) => (x + 2 * y) % 8))),
            ("blocks.gif", Gif(7, 5, 8, new GifFrame(0, 0, 7, 5, (x, y) => (x * 3 + y * 5) % 8, Block: 3))),
            ("transparent.gif", Gif(7, 5, 8, new GifFrame(2, 1, 4, 3, (x, y) => (x + y) % 4, Transparent: 2))),
            ("local.gif", Gif(6, 4, 0, new GifFrame(0, 0, 6, 4, (x, y) => (x + y * 3) % 4, LocalTable: GifTable(4, 9)))),
            ("interlaced.gif", Gif(5, 11, 8, new GifFrame(0, 0, 5, 11, (x, y) => (x + y) % 8, Interlaced: true))),
            ("animated.gif", Gif(6, 4, 8,
                new GifFrame(0, 0, 6, 4, (x, y) => (x + y) % 8),
                new GifFrame(1, 1, 3, 2, (x, y) => 7 - x, LocalTable: GifTable(4, 50)))),
            ("interlaced_offset.gif", Gif(7, 13, 8, new GifFrame(1, 2, 5, 9, (x, y) => (x * 2 + y) % 8, Interlaced: true))),
            ("interlaced_transparent.gif", Gif(5, 11, 8, new GifFrame(0, 0, 5, 11, (x, y) => (x + y) % 8, Transparent: 3, Interlaced: true))),
            ("gdi.gif", GdiImage(9, 6, System.Drawing.Imaging.ImageFormat.Gif)),
        ];
    }

    public static void Write(string output)
    {
        string dir = Path.Combine(output, "cut");
        Directory.CreateDirectory(dir);
        List<(string Name, byte[] Bytes)> files = Files();
        foreach (var (name, bytes) in files) File.WriteAllBytes(Path.Combine(dir, name), bytes);

        string scratch = Path.Combine(Path.GetTempPath(), $"photo-editor-parity-cut-{Environment.ProcessId}");
        Directory.CreateDirectory(scratch);
        string Message(string path)
        {
            try { using PhotoDocument _ = ImageIO.Open(path); return "opened"; }
            catch (DocumentOpenException e) { return e.Message; }
        }
        // What Skia alone makes of the file, as ImageIO tries first.
        SKBitmap? SkiaDecode(string path)
        {
            try { using FileStream stream = File.OpenRead(path); return SkiaImageHelpers.Decode(stream, true); }
            catch (Exception) { return null; }
        }
        StringBuilder sb = new();
        StringBuilder debug = new();
        using (PixelWriter w = new(Path.Combine(output, "cut.bin")))
        {
            foreach (var (name, bytes) in files)
            {
                using SKBitmap? whole = ImageIO.DecodeImage(Path.Combine(dir, name));
                byte[]? wholeRgba = whole != null ? Rgba(whole) : null;
                (int From, string Key, string Text)? run = null;
                void Flush(int to)
                {
                    if (run is { } r) sb.Append($"cut {name} {r.From}-{to}: {r.Text}").Append('\n');
                }
                for (int n = 1; n <= bytes.Length; n++)
                {
                    string path = Path.Combine(scratch, name);
                    File.WriteAllBytes(path, bytes[..n]);
                    using SKBitmap? decoded = ImageIO.DecodeImage(path);
                    string text = "opened";
                    if (decoded != null)
                    {
                        using SKBitmap? skia = SkiaDecode(path);
                        if (skia == null || Hash(Rgba(skia)) != Hash(Rgba(decoded))) text = "opened by GDI+";
                    }
                    string key = decoded == null ? Message(path) : $"{text} {decoded.Width}x{decoded.Height} {Hash(Rgba(decoded))}";
                    if (run is { } r && r.Key == key) continue;
                    Flush(n - 1);
                    if (decoded != null)
                    {
                        w.Add($"cut/{name}/{n}", decoded);
                        debug.Append($"{name} {n}: {text} {RowMap(Rgba(decoded), decoded.Width, decoded.Height, wholeRgba)}\n");
                    }
                    else debug.Append($"{name} {n}: failed\n");
                    run = (n, key, decoded == null ? key : text);
                }
                Flush(bytes.Length);
            }
        }
        File.WriteAllText(Path.Combine(output, "cut.txt"), sb.ToString().ReplaceLineEndings("\n"));
        File.WriteAllText(Path.Combine(scratch, "cut_debug.txt"), debug.ToString());
        Console.WriteLine($"cut debug: {Path.Combine(scratch, "cut_debug.txt")}");
    }

    /// <summary>Each row as the whole file decodes it ("="), all transparent ("."), or how many of its pixels match.</summary>
    static string RowMap(byte[] rgba, int w, int h, byte[]? whole)
    {
        StringBuilder s = new();
        for (int y = 0; y < h; y++)
        {
            int same = 0, clear = 0;
            for (int x = 0; x < w; x++)
            {
                int i = (y * w + x) * 4;
                if (whole != null && whole.Length == rgba.Length && rgba.AsSpan(i, 4).SequenceEqual(whole.AsSpan(i, 4))) same++;
                if (rgba[i + 3] == 0 && rgba[i] == 0 && rgba[i + 1] == 0 && rgba[i + 2] == 0) clear++;
            }
            s.Append(same == w ? "=" : clear == w ? "." : $"[{same}/{clear}]");
        }
        return s.ToString();
    }
}
