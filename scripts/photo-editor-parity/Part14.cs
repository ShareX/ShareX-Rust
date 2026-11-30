// Parity cases for files the C# Photo editor opens past what a plain decoder takes (#754): palette TIFFs, which GDI+
// opens, and PNGs cut off part way, which Skia's codec opens with the rows it read (`IncompleteInput`). The fixtures go
// in tests/golden/open; every palette TIFF and every prefix of each PNG is decoded with ImageIO.DecodeImage into
// open.bin, and open.txt lists each case's outcome. The Rust tests are in crates/sharex-photo-editor/tests/image_io.rs.
using System.Text;
using ShareX.PhotoEditor.Core;
using SkiaSharp;
using static Fixtures;

static class Part14
{
    /// <summary>A little-endian TIFF with one uncompressed strip: `bits` per sample, `samples` a pixel (the first the
    /// palette index, the rest extra samples of kind `extra`), and the colour map `map`.</summary>
    static byte[] Tiff(int w, int h, int bits, int samples, int extra, ushort[] map, Func<int, int, int[]> sample)
    {
        int rowBytes = (w * bits * samples + 7) / 8;
        byte[] data = new byte[rowBytes * h];
        for (int y = 0; y < h; y++)
        {
            int bit = 0;
            for (int x = 0; x < w; x++)
            {
                foreach (int v in sample(x, y))
                {
                    for (int b = bits - 1; b >= 0; b--, bit++)
                    {
                        if (((v >> b) & 1) != 0) data[y * rowBytes + bit / 8] |= (byte)(0x80 >> (bit % 8));
                    }
                }
            }
        }
        static byte[] U16(params int[] v) => v.SelectMany(x => BitConverter.GetBytes((ushort)x)).ToArray();
        static byte[] U32(params int[] v) => v.SelectMany(x => BitConverter.GetBytes((uint)x)).ToArray();
        List<(ushort Tag, ushort Type, uint Count, byte[] Value)> entries =
        [
            (256, 3, 1, U16(w)), (257, 3, 1, U16(h)), (258, 3, (uint)samples, U16(Enumerable.Repeat(bits, samples).ToArray())),
            (259, 3, 1, U16(1)), (262, 3, 1, U16(3)), (273, 4, 1, U32(0)), (277, 3, 1, U16(samples)), (278, 3, 1, U16(h)),
            (279, 4, 1, U32(data.Length)), (284, 3, 1, U16(1)),
        ];
        if (map.Length > 0) entries.Add((320, 3, (uint)map.Length, U16(map.Select(v => (int)v).ToArray())));
        if (samples > 1) entries.Add((338, 3, (uint)(samples - 1), U16(Enumerable.Repeat(extra, samples - 1).ToArray())));
        entries.Sort((a, b) => a.Tag.CompareTo(b.Tag));
        const int ifd = 8;
        int outsideAt = ifd + 2 + entries.Count * 12 + 4;
        int dataAt = outsideAt + entries.Where(e => e.Value.Length > 4).Sum(e => (e.Value.Length + 1) & ~1);
        List<byte> outside = [];
        using MemoryStream ms = new();
        using BinaryWriter bw = new(ms);
        bw.Write((byte)'I'); bw.Write((byte)'I'); bw.Write((ushort)42); bw.Write((uint)ifd);
        bw.Write((ushort)entries.Count);
        foreach (var e in entries)
        {
            bw.Write(e.Tag); bw.Write(e.Type); bw.Write(e.Count);
            byte[] v = e.Tag == 273 ? U32(dataAt) : e.Value;
            if (v.Length <= 4)
            {
                bw.Write(v);
                for (int i = v.Length; i < 4; i++) bw.Write((byte)0);
            }
            else
            {
                bw.Write((uint)(outsideAt + outside.Count));
                outside.AddRange(v);
                if ((v.Length & 1) != 0) outside.Add(0);
            }
        }
        bw.Write((uint)0);
        bw.Write(outside.ToArray());
        bw.Write(data);
        return ms.ToArray();
    }

    /// <summary>A colour map for `bits`-bit indices whose entries are not multiples of 257, to show how the 16-bit
    /// entries become 8-bit.</summary>
    static ushort[] Map(int bits)
    {
        int n = 1 << bits;
        ushort[] m = new ushort[3 * n];
        for (int i = 0; i < n; i++)
        {
            m[i] = (ushort)((i * 40503 + 0x1280) & 0xFFFF);
            m[n + i] = (ushort)((i * 25000 + 0x00FF) & 0xFFFF);
            m[2 * n + i] = (ushort)(0xFFFF - i * 997 % 0x10000);
        }
        return m;
    }

    /// <summary>A palette TIFF as GDI+ writes it (LZW, and a horizontal predictor at 8 bits).</summary>
    static byte[] GdiTiff(System.Drawing.Imaging.PixelFormat format)
    {
        using System.Drawing.Bitmap bitmap = new(9, 4, format);
        System.Drawing.Imaging.ColorPalette palette = bitmap.Palette;
        for (int i = 0; i < palette.Entries.Length; i++) palette.Entries[i] = System.Drawing.Color.FromArgb(255, (i * 53) & 255, (i * 91) & 255, (i * 17) & 255);
        bitmap.Palette = palette;
        System.Drawing.Imaging.BitmapData data = bitmap.LockBits(new System.Drawing.Rectangle(0, 0, 9, 4), System.Drawing.Imaging.ImageLockMode.WriteOnly, format);
        byte[] raw = new byte[data.Stride * 4];
        for (int i = 0; i < raw.Length; i++) raw[i] = (byte)(i * 29 + 3);
        System.Runtime.InteropServices.Marshal.Copy(raw, 0, data.Scan0, raw.Length);
        bitmap.UnlockBits(data);
        using MemoryStream ms = new();
        bitmap.Save(ms, System.Drawing.Imaging.ImageFormat.Tiff);
        return ms.ToArray();
    }

    static readonly uint[] CrcTable = Enumerable.Range(0, 256).Select(n =>
    {
        uint c = (uint)n;
        for (int k = 0; k < 8; k++) c = (c & 1) != 0 ? 0xEDB88320 ^ (c >> 1) : c >> 1;
        return c;
    }).ToArray();

    static uint Crc(byte[] b)
    {
        uint c = 0xFFFFFFFF;
        foreach (byte x in b) c = CrcTable[(c ^ x) & 0xFF] ^ (c >> 8);
        return c ^ 0xFFFFFFFF;
    }

    static byte[] Be(uint v) => [(byte)(v >> 24), (byte)(v >> 16), (byte)(v >> 8), (byte)v];

    static byte[] Chunk(string type, byte[] data)
    {
        byte[] t = Encoding.ASCII.GetBytes(type);
        return [.. Be((uint)data.Length), .. t, .. data, .. Be(Crc([.. t, .. data]))];
    }

    /// <summary>A PNG whose zlib stream holds each scanline in its own stored block, so a cut lands on a known row.
    /// `px` gives a pixel's sample bytes.</summary>
    static byte[] StoredPng(int w, int h, int colorType, int bitDepth, bool interlace, Func<int, int, byte[]> px, byte[]? plte = null, byte[]? trns = null)
    {
        List<byte[]> lines = [];
        (int X0, int Y0, int Dx, int Dy)[] passes = interlace
            ? [(0, 0, 8, 8), (4, 0, 8, 8), (0, 4, 4, 8), (2, 0, 4, 4), (0, 2, 2, 4), (1, 0, 2, 2), (0, 1, 1, 2)]
            : [(0, 0, 1, 1)];
        foreach (var (x0, y0, dx, dy) in passes)
        {
            if (x0 >= w) continue;
            for (int y = y0; y < h; y += dy)
            {
                List<byte> line = [0];
                for (int x = x0; x < w; x += dx) line.AddRange(px(x, y));
                lines.Add([.. line]);
            }
        }
        List<byte> z = [0x78, 0x01];
        uint a = 1, b = 0;
        for (int i = 0; i < lines.Count; i++)
        {
            byte[] l = lines[i];
            z.Add((byte)(i == lines.Count - 1 ? 1 : 0));
            z.AddRange(BitConverter.GetBytes((ushort)l.Length));
            z.AddRange(BitConverter.GetBytes((ushort)~l.Length));
            z.AddRange(l);
            foreach (byte x in l) { a = (a + x) % 65521; b = (b + a) % 65521; }
        }
        z.AddRange(Be((b << 16) | a));
        byte[] ihdr = [.. Be((uint)w), .. Be((uint)h), (byte)bitDepth, (byte)colorType, 0, 0, (byte)(interlace ? 1 : 0)];
        List<byte> f = [0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A];
        f.AddRange(Chunk("IHDR", ihdr));
        if (plte != null) f.AddRange(Chunk("PLTE", plte));
        if (trns != null) f.AddRange(Chunk("tRNS", trns));
        f.AddRange(Chunk("IDAT", [.. z]));
        f.AddRange(Chunk("IEND", []));
        return [.. f];
    }

    static byte[] RgbaPixel(int x, int y) => [(byte)(x * 20), (byte)(y * 30), (byte)(x * y * 3), (byte)(255 - x * 9)];

    public static void Write(string output)
    {
        string dir = Path.Combine(output, "open");
        Directory.CreateDirectory(dir);
        List<(string Name, byte[] Bytes)> files =
        [
            ("pal1.tif", Tiff(7, 3, 1, 1, 0, Map(1), (x, y) => [(x + 3 * y) % 2])),
            ("pal2.tif", Tiff(7, 3, 2, 1, 0, Map(2), (x, y) => [(x + 3 * y) % 4])),
            ("pal4.tif", Tiff(7, 3, 4, 1, 0, Map(4), (x, y) => [(x + 3 * y) % 16])),
            ("pal8.tif", Tiff(7, 3, 8, 1, 0, Map(8), (x, y) => [x * 37 + y * 11])),
            ("pal8_alpha.tif", Tiff(5, 3, 8, 2, 2, Map(8), (x, y) => [x * 37 + y, x * 60 + y * 5])),
            ("pal8_premultiplied.tif", Tiff(5, 3, 8, 2, 1, Map(8), (x, y) => [x * 37 + y, x * 60 + y * 5])),
            ("pal8_two_extras.tif", Tiff(5, 3, 8, 3, 0, Map(8), (x, y) => [x * 37 + y, x * 60 + y * 5, 200])),
            ("pal4_long_map.tif", Tiff(5, 3, 4, 1, 0, Map(8), (x, y) => [(x + 3 * y) % 16])),
            ("pal4_alpha.tif", Tiff(5, 3, 4, 2, 2, Map(4), (x, y) => [x * 3 + y, x * 4 + y])),
            ("pal1_alpha.tif", Tiff(5, 3, 1, 2, 2, Map(1), (x, y) => [(x + y) % 2, (x * 7 + y) % 2])),
            ("pal8_short_map.tif", Tiff(5, 2, 8, 1, 0, Map(4), (x, y) => [x * 5 + y])),
            ("pal8_no_map.tif", Tiff(5, 2, 8, 1, 0, [], (x, y) => [x * 5 + y])),
            ("pal16.tif", Tiff(3, 2, 16, 1, 0, Map(8), (x, y) => [x * 5 + y])),
            ("gdi_pal8.tif", GdiTiff(System.Drawing.Imaging.PixelFormat.Format8bppIndexed)),
            ("gdi_pal4.tif", GdiTiff(System.Drawing.Imaging.PixelFormat.Format4bppIndexed)),
            ("garbage.tif", Encoding.ASCII.GetBytes("not an image")),
        ];
        byte[] plte = Enumerable.Range(0, 8).SelectMany(i => new[] { (byte)(i * 30), (byte)(255 - i * 20), (byte)(i * 7) }).ToArray();
        byte[] compressed;
        using (SKBitmap source = Surface(0, 16, 10).Bitmap)
        using (SKData encoded = source.Encode(SKEncodedImageFormat.Png, 100))
        {
            compressed = encoded.ToArray();
        }
        List<(string Name, byte[] Bytes)> pngs =
        [
            ("rgba.png", StoredPng(6, 5, 6, 8, false, RgbaPixel)),
            ("rgb.png", StoredPng(6, 5, 2, 8, false, (x, y) => [(byte)(x * 20), (byte)(y * 30), (byte)(x * y * 3)])),
            ("palette.png", StoredPng(6, 5, 3, 8, false, (x, y) => [(byte)((x + y) % 8)], plte, [255, 128, 0])),
            ("gray16.png", StoredPng(4, 3, 0, 16, false, (x, y) => [(byte)(x * 60 + y), (byte)(x * 7 + y * 90)])),
            ("graya16.png", StoredPng(4, 3, 4, 16, false, (x, y) => [(byte)(x * 60 + y), (byte)(x * 7 + y * 90), (byte)(250 - x * 30), (byte)(y * 99)])),
            ("rgb16.png", StoredPng(4, 3, 2, 16, false, (x, y) => [(byte)(x * 60 + y), (byte)(x * 7 + y * 90), (byte)(y * 70), (byte)(x * 130), (byte)(x + y * 50), 255])),
            ("rgba16.png", StoredPng(4, 3, 6, 16, false, (x, y) => [(byte)(x * 60 + y), (byte)(x * 7 + y * 90), (byte)(y * 70), (byte)(x * 130), (byte)(x + y * 50), 255, (byte)(250 - x * 30), (byte)(y * 99 + 1)])),
            ("interlaced.png", StoredPng(10, 9, 6, 8, true, RgbaPixel)),
            ("compressed.png", compressed),
        ];
        // Damaged rather than cut short: a wrong IDAT CRC, and broken deflate data under a right CRC.
        byte[] good = pngs[0].Bytes;
        byte[] badCrc = [.. good];
        badCrc[good.Length - 13] ^= 0x5A;
        byte[] badZlib = StoredPng(6, 5, 6, 8, false, RgbaPixel);
        int idat = 33 + 8;
        badZlib[idat + 2] = 0x07;
        uint crc = Crc([.. badZlib[(idat - 4)..(idat + (int)BitConverter.ToUInt32([.. badZlib[(idat - 8)..(idat - 4)].Reverse()]))]]);
        int crcAt = idat + (int)BitConverter.ToUInt32([.. badZlib[(idat - 8)..(idat - 4)].Reverse()]);
        Be(crc).CopyTo(badZlib, crcAt);
        files.Add(("damaged_crc.png", badCrc));
        files.Add(("damaged_deflate.png", badZlib));
        foreach (var (name, bytes) in files.Concat(pngs)) File.WriteAllBytes(Path.Combine(dir, name), bytes);

        string scratch = Path.Combine(Path.GetTempPath(), "photo-editor-parity-open");
        Directory.CreateDirectory(scratch);
        string Message(string path)
        {
            try { using PhotoDocument _ = ImageIO.Open(path); return "opened"; }
            catch (DocumentOpenException e) { return e.Message; }
        }
        StringBuilder sb = new();
        using (PixelWriter w = new(Path.Combine(output, "open.bin")))
        {
            foreach (var (name, _) in files)
            {
                string path = Path.Combine(dir, name);
                using SKBitmap? decoded = ImageIO.DecodeImage(path);
                if (decoded != null) w.Add($"file/{name}", decoded);
                sb.Append($"file {name}: {(decoded != null ? "opened" : Message(path))}\n");
            }
            // Every prefix of each PNG, as runs of lengths with one outcome: "cut <file> <from>-<to>: opened" with the
            // image as cut/<file>/<from>, or the open error.
            foreach (var (name, bytes) in pngs)
            {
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
                    string key = decoded == null ? Message(path) : $"{decoded.Width}x{decoded.Height} {Hash(Rgba(decoded))}";
                    if (run is { } r && r.Key == key) continue;
                    Flush(n - 1);
                    if (decoded != null) w.Add($"cut/{name}/{n}", decoded);
                    run = (n, key, decoded == null ? key : "opened");
                }
                Flush(bytes.Length);
            }
        }
        File.WriteAllText(Path.Combine(output, "open.txt"), sb.ToString().ReplaceLineEndings("\n"));
    }
}
