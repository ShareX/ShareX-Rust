// Parity cases for the imaging port's first part (PE-03 part 1): ColorMath, ColorLut, ImageOps and MaskOps. Writes
// imaging_color.txt (float results as their bits), lut/* (the table files both sides load) with imaging_lut.txt,
// imaging_ops.bin (images, and masks as one byte a pixel under "mask/" names) and imaging_ops.txt. The Rust tests are
// crates/sharex-photo-editor/tests/imaging.rs.
using System.Text;
using ShareX.PhotoEditor.Core;
using ShareX.PhotoEditor.Imaging;
using SkiaSharp;
using static Fixtures;

static class Part7
{
    /// <summary>A float as "f" and its bits in hex, so the Rust test can tell floats from integers and count ULPs.</summary>
    public static string Bits(float v) => "f" + BitConverter.SingleToUInt32Bits(v).ToString("x8");

    public static string Bits(params float[] v) => string.Join(" ", v.Select(Bits));

    static string C(SKColor c) => $"{c.Red},{c.Green},{c.Blue},{c.Alpha}";

    public static readonly float[] Channel = [0, 0.0031f, 0.04f, 0.1f, 0.25f, 0.5f, 0.73f, 0.9f, 1];

    public static void Write(string output)
    {
        File.WriteAllText(Path.Combine(output, "imaging_color.txt"), ColorCases().ReplaceLineEndings("\n"));
        File.WriteAllText(Path.Combine(output, "imaging_lut.txt"), LutCases(Path.Combine(output, "lut")).ReplaceLineEndings("\n"));
        using PixelWriter w = new(Path.Combine(output, "imaging_ops.bin"));
        File.WriteAllText(Path.Combine(output, "imaging_ops.txt"), OpsCases(w).ReplaceLineEndings("\n"));
    }

    static string ColorCases()
    {
        StringBuilder sb = new();
        foreach (float r in Channel)
            foreach (float g in Channel)
                foreach (float b in Channel)
                {
                    ColorMath.RgbToHsl(r, g, b, out float h, out float s, out float l);
                    ColorMath.HslToRgb(h, s, l, out float r1, out float g1, out float b1);
                    ColorMath.RgbToHsv(r, g, b, out float hv, out float sv, out float v);
                    ColorMath.HsvToRgb(hv, sv, v, out float r2, out float g2, out float b2);
                    ColorMath.RgbToLab(r, g, b, out float labL, out float labA, out float labB);
                    ColorMath.LabToRgb(labL, labA, labB, out float r3, out float g3, out float b3);
                    sb.Append($"rgb {Bits(r, g, b)} hsl {Bits(h, s, l)} back {Bits(r1, g1, b1)} hsv {Bits(hv, sv, v)} back {Bits(r2, g2, b2)}");
                    sb.Append($" lab {Bits(labL, labA, labB)} back {Bits(r3, g3, b3)} lum {Bits(ColorMath.Luminance(r, g, b))}\n");
                }
        // Hues out of range, and Lab colours outside the gamut.
        foreach (float h in new[] { -30f, 0, 59.9f, 120, 359.99f, 360, 725, -725.5f })
        {
            foreach (float s in new[] { 0f, 0.4f, 1 })
            {
                ColorMath.HslToRgb(h, s, 0.35f, out float r, out float g, out float b);
                ColorMath.HsvToRgb(h, s, 0.8f, out float r2, out float g2, out float b2);
                sb.Append($"hue {Bits(h, s)} hsl {Bits(r, g, b)} hsv {Bits(r2, g2, b2)} fromHsv {C(ColorMath.FromHsv(h, s, 0.8f, 200))} fromHsl {C(ColorMath.FromHsl(h, s, 0.35f))}\n");
            }
        }
        foreach ((float l, float a, float b) in new[] { (50f, 120f, -90f), (100f, 0f, 0f), (0f, 0f, 0f), (70f, -128f, 127f), (5f, 60f, 60f) })
        {
            ColorMath.LabToRgb(l, a, b, out float r, out float g, out float bb);
            sb.Append($"labToRgb {Bits(l, a, b)} {Bits(r, g, bb)}\n");
        }
        for (int i = -10; i <= 265; i++)
        {
            float c = i / 255f;
            sb.Append($"linear {Bits(c)} {Bits(ColorMath.ToLinear(c))} {Bits(ColorMath.FromLinear(c))}\n");
        }
        for (int kind = 0; kind < 3; kind++)
        {
            for (int y = 0; y < Size; y++)
                for (int x = 0; x < Size; x++)
                {
                    uint p = Pattern(kind, x, y, Size, Size);
                    ColorMath.Unpack(p, out float r, out float g, out float b, out float a);
                    sb.Append($"pixel {p:x8} {C(ColorMath.ToColor(p))} {Bits(r, g, b, a)} {ColorMath.FromColor(ColorMath.ToColor(p)):x8}\n");
                }
        }
        return sb.ToString();
    }

    /// <summary>The table files both sides load, by name.</summary>
    public static (string Name, string Text)[] LutFiles()
    {
        StringBuilder cube = new("# A three-point table with a domain\nTITLE \"Warm\"\nLUT_3D_SIZE 3\nDOMAIN_MIN 0 0 0\nDOMAIN_MAX 1 2 1\n\n");
        for (int b = 0; b < 3; b++)
            for (int g = 0; g < 3; g++)
                for (int r = 0; r < 3; r++)
                    cube.Append($"{F(MathF.Pow(r / 2f, 0.8f))} {F(g / 2f * 0.9f + 0.05f)} {F(MathF.Min(1, b / 2f + r * 0.1f))}\n");
        StringBuilder crlf = new("﻿LUT_3D_SIZE 2\r\n");
        for (int i = 0; i < 8; i++) crlf.Append($"{F((i & 1) * 0.8f)} {F(((i >> 1) & 1) * 1.2f)} {F(((i >> 2) & 1) * 0.5f - 0.1f)}\r\n");
        StringBuilder tenBit = new("# 10-bit, with an input shaper line\n0 64 128 192 256 320 384 448 512 576 640 704 768 832 896 960 1023\n");
        for (int r = 0; r < 3; r++)
            for (int g = 0; g < 3; g++)
                for (int b = 0; b < 3; b++)
                    tenBit.Append($"{r * 500 + g * 11} {g * 511} {Math.Min(1023, b * 480 + r * 31)}\n");
        StringBuilder twelveBit = new();
        for (int i = 0; i < 8; i++) twelveBit.Append($"{(i >> 2) * 4095} {((i >> 1) & 1) * 2000} {(i & 1) * 3000 + 7}\n");
        StringBuilder unit3dl = new();
        for (int i = 0; i < 8; i++) unit3dl.Append($"{F((i >> 2) * 0.25f)} {F(((i >> 1) & 1) * 0.5f)} {F((i & 1) * 1f)}\n");
        return
        [
            ("warm.cube", cube.ToString()),
            ("crlf.cube", crlf.ToString()),
            ("tenbit.3dl", tenBit.ToString()),
            ("twelvebit.3DL", twelveBit.ToString()),
            ("unit.3dl", unit3dl.ToString()),
            ("nosize.cube", "0 0 0\n"),
            ("onedim.cube", "LUT_1D_SIZE 4\n"),
            ("toobig.cube", "LUT_3D_SIZE 200\n"),
            ("toosmall.cube", "LUT_3D_SIZE 1\n"),
            ("short.cube", "LUT_3D_SIZE 2\n0 0 0\n1 1 1\n"),
            ("long.cube", "LUT_3D_SIZE 2\n" + string.Concat(Enumerable.Repeat("0 0 0\n", 9))),
            ("twovalues.cube", "LUT_3D_SIZE 2\n0 0\n"),
            ("domain.cube", "LUT_3D_SIZE 2\nDOMAIN_MIN 0 0\n" + string.Concat(Enumerable.Repeat("0 0 0\n", 8))),
            ("domainorder.cube", "LUT_3D_SIZE 2\nDOMAIN_MAX 1 0 1\n" + string.Concat(Enumerable.Repeat("0 0 0\n", 8))),
            ("badnumber.cube", "LUT_3D_SIZE 2\n0 0 x\n"),
            ("nosizevalue.cube", "LUT_3D_SIZE\n"),
            ("hugesize.cube", "LUT_3D_SIZE 99999999999\n"),
            ("odd.3dl", "0 0 0\n1 1 1\n0.5 0.5 0.5\n"),
            ("empty.3dl", "# nothing\n"),
            ("inf.cube", "LUT_3D_SIZE 2\n0 0 inf\n"),
            // A line starting with a letter is a keyword line, so these values are skipped.
            ("infinity.cube", "LUT_3D_SIZE 2\n" + string.Concat(Enumerable.Repeat("Infinity -1e3 NaN\n", 8))),
            ("signed.cube", "LUT_3D_SIZE 2\n" + string.Concat(Enumerable.Repeat("-Infinity 1e3 -NaN\n", 4)) + string.Concat(Enumerable.Repeat("+0.25 .5 1.\n", 4))),
            ("plusnan.cube", "LUT_3D_SIZE 2\n" + string.Concat(Enumerable.Repeat("+NaN 0 0\n", 8))),
            ("twosizes.cube", "LUT_3D_SIZE 2\nLUT_3D_SIZE 2\n" + string.Concat(Enumerable.Repeat("0.5 0.5 0.5\n", 8))),
            // Written in the encoding their name gives, with its byte order mark (see Encode).
            ("utf16le.cube", crlf.ToString().TrimStart('\uFEFF')),
            ("utf16be.3dl", unit3dl.ToString()),
            ("utf32le.cube", crlf.ToString().TrimStart('\uFEFF')),
            ("utf32be.cube", crlf.ToString().TrimStart('\uFEFF')),
        ];
    }

    /// <summary>The encoding a table file is written in: the one its name starts with, else UTF-8 without a byte order mark.</summary>
    static Encoding Encode(string name) => name.Split('.')[0] switch
    {
        "utf16le" => new UnicodeEncoding(false, true),
        "utf16be" => new UnicodeEncoding(true, true),
        "utf32le" => new UTF32Encoding(false, true),
        "utf32be" => new UTF32Encoding(true, true),
        _ => new UTF8Encoding(false)
    };

    static string LutCases(string folder)
    {
        Directory.CreateDirectory(folder);
        StringBuilder sb = new();
        foreach ((string name, string text) in LutFiles())
        {
            string path = Path.Combine(folder, name);
            File.WriteAllText(path, text, Encode(name));
            ColorLut lut;
            try
            {
                lut = ColorLut.Load(path);
            }
            catch (Exception ex)
            {
                sb.Append($"{name}: {ex.GetType().Name} {ex.Message}\n");
                continue;
            }
            sb.Append($"{name}: {lut.Name} size={lut.Size} data={Hash(lut.Data)} min={Bits(lut.DomainMin)} max={Bits(lut.DomainMax)}\n");
            float[] points = [-0.2f, 0, 0.13f, 0.5f, 0.77f, 1, 1.6f];
            foreach (float r in points)
                foreach (float g in points)
                    foreach (float b in points)
                    {
                        float rr = r, gg = g, bb = b;
                        lut.Sample(ref rr, ref gg, ref bb);
                        sb.Append($"  {Bits(r, g, b)} {Bits(rr, gg, bb)}\n");
                    }
        }
        return sb.ToString();
    }

    /// <summary>A 30 x 24 mask of a disc, a box with a hole, and a few values either side of 128.</summary>
    public static PixelSurface Blobs()
    {
        PixelSurface m = PixelSurface.CreateMask(30, 24);
        Span<byte> px = m.GetSpan();
        for (int y = 0; y < 24; y++)
            for (int x = 0; x < 30; x++)
            {
                byte v = 0;
                if ((x - 10) * (x - 10) + (y - 9) * (y - 9) < 49) v = 255;
                else if (x > 18 && x < 26 && y > 4 && y < 20 && !(x >= 21 && x <= 22 && y >= 10 && y <= 12)) v = 255;
                else if ((x + y) % 7 == 0 && y > 15) v = 130;
                else if (x == 3 && y > 18) v = 127;
                px[y * m.RowBytes + x] = v;
            }
        return m;
    }

    public static void AddMask(PixelWriter w, string name, PixelSurface mask) => w.Add("mask/" + name, mask.Width, mask.Height, MaskBytes(mask));

    /// <summary>The paths FromPath fills, as the same commands the Rust test builds.</summary>
    public static SKPath PathCase(int index)
    {
        SKPath p = new();
        switch (index)
        {
            case 0:
                p.MoveTo(2.5f, 3.25f); p.LineTo(12.75f, 3.25f); p.LineTo(12.75f, 11.5f); p.LineTo(2.5f, 11.5f); p.Close();
                break;
            case 1:
                p.MoveTo(8, 1); p.LineTo(14.6f, 13.3f); p.LineTo(1.2f, 10.1f); p.Close();
                break;
            case 2:
                p.MoveTo(8, 0.5f); p.LineTo(10.6f, 14.2f); p.LineTo(0.9f, 5.4f); p.LineTo(15.1f, 5.6f); p.LineTo(5.2f, 14.6f); p.Close();
                break;
            case 3:
                {
                    float cx = 8.3f, cy = 7.6f, r = 5.4f, k = 0.5522847f * r;
                    p.MoveTo(cx + r, cy);
                    p.CubicTo(cx + r, cy + k, cx + k, cy + r, cx, cy + r);
                    p.CubicTo(cx - k, cy + r, cx - r, cy + k, cx - r, cy);
                    p.CubicTo(cx - r, cy - k, cx - k, cy - r, cx, cy - r);
                    p.CubicTo(cx + k, cy - r, cx + r, cy - k, cx + r, cy);
                    p.Close();
                    break;
                }
            case 4:
                p.MoveTo(1, 1); p.LineTo(15, 2); p.LineTo(15, 2.4f); p.Close();
                break;
            // Paths that leave the canvas (32 x 32), as a lasso dragged past the edge does.
            case 5:
                p.MoveTo(-0.6923077f, 10.347826f); p.CubicTo(9.307693f, 0.347826f, 29.636364f, 15.166667f, 35.636364f, 13.347826f);
                p.LineTo(30.166666f, 22.363636f); p.LineTo(23.636364f, 32.347824f); p.Close();
                break;
            case 6:
                p.MoveTo(-5, -3); p.LineTo(20.5f, 4.25f); p.LineTo(37, -2); p.LineTo(30.3f, 40); p.LineTo(-4, 28.6f); p.Close();
                break;
            default:
                for (int i = 0; i < 40; i++)
                {
                    float angle = i * MathF.PI * 2 / 40, radius = i % 2 == 0 ? 21.3f : 12.7f;
                    float x = 16.2f + radius * MathF.Cos(angle), y = 15.7f + radius * MathF.Sin(angle);
                    if (i == 0) p.MoveTo(x, y); else p.LineTo(x, y);
                }
                p.Close();
                break;
        }
        return p;
    }

    /// <summary>The mask size a path case fills.</summary>
    public static int PathSize(int index) => index >= 5 ? 32 : Size;

    public static readonly (int Path, SKPathFillType Fill)[] PathFills =
    [
        (0, SKPathFillType.Winding), (1, SKPathFillType.Winding), (2, SKPathFillType.Winding), (2, SKPathFillType.EvenOdd),
        (2, SKPathFillType.InverseWinding), (2, SKPathFillType.InverseEvenOdd), (3, SKPathFillType.Winding), (3, SKPathFillType.InverseEvenOdd),
        (4, SKPathFillType.Winding), (5, SKPathFillType.Winding), (6, SKPathFillType.Winding), (6, SKPathFillType.InverseWinding),
        (7, SKPathFillType.Winding), (7, SKPathFillType.EvenOdd),
    ];

    static string OpsCases(PixelWriter w)
    {
        StringBuilder sb = new();

        // ImageOps.
        using (SKBitmap source = Surface(0, 13, 9).Bitmap)
        {
            w.Add("flip/h", ImageOps.Flip(source, true));
            w.Add("flip/v", ImageOps.Flip(source, false));
            foreach (float degrees in new[] { 30f, -45, 90, 180, 12.5f, 271 })
            {
                foreach (SKColor? background in new SKColor?[] { null, new SKColor(40, 90, 200, 160) })
                {
                    using SKBitmap rotated = ImageOps.Rotate(source, degrees, out SKPoint offset, background);
                    string name = $"rotate/{F(degrees)}/{(background == null ? "clear" : "fill")}";
                    w.Add(name, rotated);
                    sb.Append($"{name} {rotated.Width}x{rotated.Height} offset {Bits(offset.X, offset.Y)}\n");
                }
            }
        }
        using (SKBitmap source = Surface(1, 10, 12).Bitmap)
        {
            PixelSurface mask = Mask(0);
            w.Add("extract/inside", ImageOps.ExtractMasked(source, new SKPointI(3, -2), mask, new SKRectI(-2, 1, 14, 17)));
            w.Add("extract/offset", ImageOps.ExtractMasked(source, new SKPointI(-4, 5), Mask(1), new SKRectI(2, 2, 9, 20)));
        }
        foreach ((string name, SKRectI rect, SKPointI offset) in new[] { ("all", new SKRectI(0, 0, 16, 16), new SKPointI(1, 2)), ("part", new SKRectI(-3, 4, 9, 30), new SKPointI(-2, 1)) })
        {
            using SKBitmap target = Surface(2).Bitmap.Copy();
            ImageOps.EraseMasked(target, offset, Mask(1), rect);
            w.Add($"erase/{name}", target);
        }
        w.Add("maskToGray", ImageOps.MaskToGray(Mask(0)));
        using (SKBitmap source = Surface(0).Bitmap)
        {
            w.Add("toMask/alpha", ImageOps.MaskToGray(ImageOps.ToMask(source, true)));
            w.Add("toMask/luminance", ImageOps.MaskToGray(ImageOps.ToMask(source, false)));
            foreach ((int x, int y) in new[] { (0, 0), (5, 7), (15, 15), (-1, 3), (8, 20), (17, 0) })
                foreach (int size in new[] { 1, 2, 3, 5, 11 })
                    sb.Append($"sample {x},{y} {size}: {C(ImageOps.SampleAverage(source, x, y, size))}\n");
            foreach (int threshold in new[] { -1, 0, 100, 200, 254, 255 })
            {
                SKRectI b = ImageOps.GetOpaqueBounds(source, threshold);
                SKRectI mb = ImageOps.GetOpaqueBounds(Blobs().Bitmap, threshold);
                sb.Append($"bounds {threshold}: {b.Left},{b.Top},{b.Right},{b.Bottom} mask {mb.Left},{mb.Top},{mb.Right},{mb.Bottom}\n");
            }
        }

        // MaskOps.
        foreach ((int index, SKPathFillType fill) in PathFills)
        {
            foreach (bool aa in new[] { true, false })
            {
                using SKPath path = PathCase(index);
                path.FillType = fill;
                AddMask(w, $"fromPath/{index}/{fill}/{(aa ? "aa" : "aliased")}", MaskOps.FromPath(path, PathSize(index), PathSize(index), aa));
            }
        }
        using (SKPath empty = new()) AddMask(w, "fromPath/empty", MaskOps.FromPath(empty, Size, Size));
        using (SKPath empty = new() { FillType = SKPathFillType.InverseWinding }) AddMask(w, "fromPath/emptyInverse", MaskOps.FromPath(empty, Size, Size));
        foreach (SKRectI rect in new[] { new SKRectI(2, 3, 9, 14), new SKRectI(-4, -2, 5, 30), new SKRectI(20, 0, 30, 5) })
            AddMask(w, $"fromRect/{rect.Left},{rect.Top},{rect.Right},{rect.Bottom}", MaskOps.FromRect(rect, Size, Size));
        {
            PixelSurface small = Mask(1, 12, 10);
            foreach (SelectionMode mode in Enum.GetValues<SelectionMode>())
            {
                AddMask(w, $"combine/{mode}", MaskOps.Combine(Mask(0), Mask(1), mode)!);
                AddMask(w, $"combine/small/{mode}", MaskOps.Combine(small, Mask(0), mode)!);
                PixelSurface? none = MaskOps.Combine(null, Mask(0), mode);
                sb.Append($"combine none {mode}: {(none == null ? "-" : Hash(MaskBytes(none)))}\n");
            }
        }
        foreach (float radius in new[] { 0f, 0.5f, 1, 2.5f, 7, 20 })
        {
            PixelSurface m = Mask(1);
            MaskOps.Blur(m, radius);
            AddMask(w, $"blur/{F(radius)}", m);
            PixelSurface b = Blobs();
            MaskOps.Blur(b, radius);
            AddMask(w, $"blur/blobs/{F(radius)}", b);
        }
        foreach (float sigma in new[] { 0.1f, 0.25f, 0.5f, 0.75f, 1, 1.25f, 2.5f, 3.5f, 5, 10, 33.3f })
            sb.Append($"boxes {Bits(sigma)}: {string.Join(",", MaskOps.BoxesForGauss(sigma, 3))} {string.Join(",", MaskOps.BoxesForGauss(sigma, 2))}\n");
        foreach (bool toSelected in new[] { true, false })
            foreach (byte threshold in new byte[] { 128, 200, 1 })
            {
                float[] d = MaskOps.DistanceTransform(Blobs(), toSelected, threshold);
                byte[] bytes = new byte[d.Length * 4];
                Buffer.BlockCopy(d, 0, bytes, 0, bytes.Length);
                sb.Append($"distance {toSelected} {threshold}: {Hash(bytes)}\n");
            }
        foreach (float radius in new[] { 0.3f, -0.4f, 1, 2, -2, 3.7f, -3.7f, 5.5f })
        {
            AddMask(w, $"morph/{F(radius)}", MaskOps.Morph(Blobs(), radius));
            AddMask(w, $"morph/soft/{F(radius)}", MaskOps.Morph(Mask(1), radius));
        }
        foreach (float width in new[] { 1f, 2, 5 }) AddMask(w, $"border/{F(width)}", MaskOps.Border(Blobs(), width));
        foreach (float radius in new[] { 0.5f, 1, 2.5f }) AddMask(w, $"smooth/{F(radius)}", MaskOps.Smooth(Blobs(), radius));
        foreach (byte level in new byte[] { 1, 128, 255 })
        {
            PixelSurface m = Mask(0);
            MaskOps.Threshold(m, level);
            AddMask(w, $"threshold/{level}", m);
        }
        foreach (int max in new[] { 400_000, 5, 0 })
        {
            List<(SKPoint A, SKPoint B)> segments = MaskOps.TraceOutline(Blobs(), max);
            sb.Append($"outline {max}: {segments.Count} {string.Join(" ", segments.Select(s => $"{s.A.X},{s.A.Y}-{s.B.X},{s.B.Y}"))}\n");
        }
        foreach ((string name, PixelSurface mask) in new[] { ("blobs", Blobs()), ("soft", Mask(1)), ("empty", PixelSurface.CreateMask(5, 4)), ("full", PixelSurface.CreateMask(5, 4, 255)) })
        {
            foreach (List<SKPoint> contour in MaskOps.TraceContours(mask))
                sb.Append($"contour {name}: {string.Join(" ", contour.Select(p => $"{p.X},{p.Y}"))}\n");
            foreach (float tolerance in new[] { 0.75f, 1.5f, 4f })
            {
                using SKPath path = MaskOps.ToPath(mask, tolerance);
                sb.Append($"toPath {name} {F(tolerance)}: {path.FillType} {string.Join(" ", path.Points.Select(p => $"{p.X},{p.Y}"))}\n");
            }
        }
        foreach ((int width, int height, int ox, int oy, byte fill) in new[] { (20, 18, 2, 1, (byte)0), (10, 8, -3, -5, (byte)255), (16, 16, 0, 0, (byte)7), (24, 20, 30, 2, (byte)99) })
            AddMask(w, $"reframe/{width}x{height}/{ox},{oy}/{fill}", MaskOps.Reframe(Mask(1), width, height, ox, oy, fill));
        return sb.ToString();
    }
}

/// <summary>Times the part 1 operations on a 1920 x 1080 layer (regenerate.sh bench imaging); bench_imaging.rs times the same calls.</summary>
static class Part7Bench
{
    const int W = 1920, H = 1080;

    static void Time(string name, Action run)
    {
        run();
        const int runs = 5;
        System.Diagnostics.Stopwatch sw = System.Diagnostics.Stopwatch.StartNew();
        for (int i = 0; i < runs; i++) run();
        Console.WriteLine($"{name}: {sw.Elapsed.TotalMilliseconds / runs:F2} ms");
    }

    static SKPath Disc()
    {
        SKPath p = new();
        p.AddCircle(960, 540, 400);
        return p;
    }

    public static void Run()
    {
        PixelSurface soft = Mask(1, W, H);
        using SKPath disc = Disc();
        PixelSurface discMask = MaskOps.FromPath(disc, W, H);
        PixelSurface surface = Surface(0, W, H);
        Time("MaskOps.FromPath (disc, antialiased)", () => MaskOps.FromPath(disc, W, H).Dispose());
        Time("MaskOps.Combine (intersect)", () => MaskOps.Combine(soft, discMask, SelectionMode.Intersect)!.Dispose());
        Time("MaskOps.Blur (radius 10)", () => { using PixelSurface m = soft.Clone(); MaskOps.Blur(m, 10); });
        Time("MaskOps.Morph (grow 5)", () => MaskOps.Morph(discMask, 5).Dispose());
        Time("MaskOps.Morph (shrink 5)", () => MaskOps.Morph(discMask, -5).Dispose());
        Time("MaskOps.Smooth (radius 2)", () => MaskOps.Smooth(discMask, 2).Dispose());
        Time("MaskOps.TraceOutline (disc)", () => MaskOps.TraceOutline(discMask));
        Time("MaskOps.ToPath (disc)", () => MaskOps.ToPath(discMask).Dispose());
        Time("ImageOps.Rotate (30 degrees)", () => ImageOps.Rotate(surface.Bitmap, 30, out _).Dispose());
        Time("ImageOps.ExtractMasked (whole layer)", () => ImageOps.ExtractMasked(surface.Bitmap, new SKPointI(0, 0), soft, new SKRectI(0, 0, W, H)).Dispose());
        uint[] pixels = ImageOps.ToPremulArray(surface.Bitmap);
        Time("ColorMath HSL round trip (every pixel)", () =>
        {
            float sum = 0;
            foreach (uint p in pixels)
            {
                ColorMath.Unpack(p, out float r, out float g, out float b, out _);
                ColorMath.RgbToHsl(r, g, b, out float h, out float s, out float l);
                ColorMath.HslToRgb(h, s, l, out r, out _, out _);
                sum += r;
            }
            GC.KeepAlive(sum);
        });
        Time("ColorMath Lab round trip (every pixel)", () =>
        {
            float sum = 0;
            foreach (uint p in pixels)
            {
                ColorMath.Unpack(p, out float r, out float g, out float b, out _);
                ColorMath.RgbToLab(r, g, b, out float l, out float a, out float bb);
                ColorMath.LabToRgb(l, a, bb, out r, out _, out _);
                sum += r;
            }
            GC.KeepAlive(sum);
        });
        string cube = Path.Combine(Path.GetTempPath(), "sxpe-bench-33.cube");
        StringBuilder text = new("LUT_3D_SIZE 33\n");
        for (int b = 0; b < 33; b++)
            for (int g = 0; g < 33; g++)
                for (int r = 0; r < 33; r++) text.Append($"{F(r / 32f)} {F(g / 32f * 0.9f)} {F(MathF.Sqrt(b / 32f))}\n");
        File.WriteAllText(cube, text.ToString());
        Time("ColorLut.Load (33-point .cube)", () => ColorLut.Load(cube));
        ColorLut lut = ColorLut.Load(cube);
        Time("ColorLut.Sample (every pixel, 33 points)", () =>
        {
            float sum = 0;
            foreach (uint p in pixels)
            {
                ColorMath.Unpack(p, out float r, out float g, out float b, out _);
                lut.Sample(ref r, ref g, ref b);
                sum += r;
            }
            GC.KeepAlive(sum);
        });
    }
}
