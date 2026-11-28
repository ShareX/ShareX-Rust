// Parity cases for the imaging port's sixth part (PE-03 part 6): Retouch (PoissonBlend, LiveWire, SmartSelection)
// and Inpainting. Writes retouch.bin (blended, selected, red-eye and filled images and masks) and retouch.txt (the
// live wire's gradient, snaps and paths, and the fills' progress). The Rust tests are
// crates/sharex-photo-editor/tests/retouch.rs, which builds the same inputs.
using System.Diagnostics;
using System.Text;
using ShareX.PhotoEditor.Core;
using ShareX.PhotoEditor.Imaging;
using SkiaSharp;
using static Fixtures;
using static Part7;

static class Part12
{
    /// <summary>A mask from a formula.</summary>
    public static PixelSurface MaskOf(int w, int h, Func<int, int, byte> value)
    {
        PixelSurface m = PixelSurface.CreateMask(w, h);
        Span<byte> px = m.GetSpan();
        for (int y = 0; y < h; y++)
            for (int x = 0; x < w; x++) px[y * m.RowBytes + x] = value(x, y);
        return m;
    }

    /// <summary>An image from a formula of premultiplied pixels.</summary>
    public static PixelSurface ImageOf(int w, int h, Func<int, int, uint> value)
    {
        PixelSurface s = PixelSurface.CreateColor(w, h);
        Span<uint> px = s.GetPixelSpan();
        int stride = s.RowBytes / 4;
        for (int y = 0; y < h; y++)
            for (int x = 0; x < w; x++) px[y * stride + x] = value(x, y);
        return s;
    }

    static byte Rect(int x, int y, int l, int t, int r, int b) => x >= l && x < r && y >= t && y < b ? (byte)255 : (byte)0;

    /// <summary>A disc of coverage falling off over its last few pixels.</summary>
    public static byte Disc(int x, int y, float cx, float cy, float radius)
    {
        float d = MathF.Sqrt((x - cx) * (x - cx) + (y - cy) * (y - cy));
        return (byte)Math.Clamp((int)((radius - d) * 64), 0, 255);
    }

    /// <summary>An image with an object on it: a blue disc and a yellow square on pattern 2, or on white.</summary>
    public static uint Scene(int kind, int x, int y, int w, int h)
    {
        int dx = x - w / 3, dy = y - h / 2;
        if (dx * dx + dy * dy < (w / 5) * (w / 5)) return 0xFF2040C0;
        if (x > w * 3 / 5 && x < w * 4 / 5 && y > h / 4 && y < h / 2) return 0xFFE0D020;
        return kind == 0 ? Pattern(2, x, y, w, h) : 0xFFF4F4F0;
    }

    /// <summary>Red eyes: two red discs with pinkish edges on a skin colour.</summary>
    public static uint Eyes(int x, int y)
    {
        foreach ((int cx, int cy) in new[] { (12, 14), (34, 15) })
        {
            int d = (x - cx) * (x - cx) + (y - cy) * (y - cy);
            if (d < 25) return 0xFFD01818;
            if (d < 49) return 0xFFC06060;
        }
        return 0xFFE0B090;
    }

    static string Points(IEnumerable<SKPointI> points) => string.Join(" ", points.Select(p => $"{p.X},{p.Y}"));

    public static void Write(string output)
    {
        using PixelWriter w = new(Path.Combine(output, "retouch.bin"));
        StringBuilder sb = new();

        // Poisson blending.
        (string Name, int W, int H, Func<int, int, byte> Mask, SKRectI? Limit)[] blends =
        [
            ("rect", 40, 32, (x, y) => Rect(x, y, 8, 6, 30, 26), null),
            ("disc", 40, 32, (x, y) => Disc(x, y, 20, 15, 9.5f), null),
            ("limited", 40, 32, (x, y) => Rect(x, y, 8, 6, 30, 26), new SKRectI(12, 0, 22, 32)),
            ("edge", 40, 32, (x, y) => Rect(x, y, 0, 0, 14, 32), null),
            ("empty", 40, 32, (x, y) => 0, null),
            ("large", 80, 64, (x, y) => Rect(x, y, 5, 5, 75, 60), null),
            ("largeDisc", 90, 70, (x, y) => Disc(x, y, 44, 36, 30), null),
        ];
        foreach (var b in blends)
        {
            using PixelSurface target = Surface(0, b.W, b.H), source = Surface(2, b.W, b.H);
            using PixelSurface mask = MaskOf(b.W, b.H, b.Mask);
            PoissonBlend.Blend(target.Bitmap, source.Bitmap, mask, b.Limit);
            w.Add("poisson/" + b.Name, target.Bitmap);
        }

        // The live wire on the scene.
        using (PixelSurface scene = ImageOf(48, 40, (x, y) => Scene(0, x, y, 48, 40)))
        {
            LiveWire wire = new(scene.Bitmap);
            sb.Append("gradient");
            for (int y = 0; y < wire.Height; y++)
                for (int x = 0; x < wire.Width; x++) sb.Append(' ').Append(Bits(wire.GradientAt(x, y)));
            sb.Append('\n');
            foreach ((int x, int y, int r) in new[] { (16, 20, 4), (5, 5, 3), (30, 12, 6), (0, 0, 2), (47, 39, 5), (16, 12, 0) })
            {
                SKPointI s = wire.Snap(new SKPointI(x, y), r);
                sb.Append($"snap {x},{y},{r}: {s.X},{s.Y}\n");
            }
            foreach ((int x0, int y0, int x1, int y1, int m) in new[] { (6, 20, 26, 20, 24), (16, 8, 16, 32, 24), (30, 10, 38, 22, 4), (2, 2, 45, 37, 24), (-5, 50, 10, 10, 24), (20, 20, 20, 20, 24), (8, 30, 40, 6, 0) })
            {
                List<SKPointI> path = wire.FindPath(new SKPointI(x0, y0), new SKPointI(x1, y1), m);
                sb.Append($"path {x0},{y0},{x1},{y1},{m}: {Points(path)}\n");
            }
        }

        // Object Selection, Select Subject and Quick Selection.
        foreach (int kind in new[] { 0, 1 })
        {
            using PixelSurface scene = ImageOf(48, 40, (x, y) => Scene(kind, x, y, 48, 40));
            foreach ((string name, SKRectI rect) in new[] { ("disc", new SKRectI(4, 8, 28, 34)), ("all", new SKRectI(0, 0, 48, 40)), ("square", new SKRectI(26, 6, 42, 24)), ("thin", new SKRectI(10, 10, 12, 30)), ("outside", new SKRectI(-10, -10, 20, 15)) })
            {
                using PixelSurface m = SmartSelection.SelectObject(scene.Bitmap, rect);
                AddMask(w, $"object{kind}/{name}", m);
            }
            using (PixelSurface m = SmartSelection.SelectSubject(scene.Bitmap)) AddMask(w, $"subject{kind}", m);
            LiveWire edges = new(scene.Bitmap);
            sb.Append($"gradient{kind}");
            for (int y = 0; y < edges.Height; y++)
                for (int x = 0; x < edges.Width; x++) sb.Append(' ').Append(Bits(edges.GradientAt(x, y)));
            sb.Append('\n');
            foreach ((string name, SKPoint[] points, float radius) in new[]
            {
                ("dot", new[] { new SKPoint(16.5f, 20.5f) }, 3f),
                ("stroke", new[] { new SKPoint(12, 18), new SKPoint(16, 20), new SKPoint(20, 22) }, 4f),
                ("background", new[] { new SKPoint(40, 34), new SKPoint(44, 30) }, 2.5f),
                ("edge", new[] { new SKPoint(0, 0) }, 5f),
                ("none", Array.Empty<SKPoint>(), 5f),
            })
            {
                using PixelSurface m = SmartSelection.QuickSelect(scene.Bitmap, points, radius, edges);
                AddMask(w, $"quick{kind}/{name}", m);
            }
        }

        // Red eye.
        foreach ((string name, int ox, int oy, SKRectI area, float pupil, float darken) in new[]
        {
            ("both", 0, 0, new SKRectI(0, 0, 48, 30), 50f, 50f),
            ("left", 0, 0, new SKRectI(4, 6, 20, 22), 50f, 80f),
            ("offset", 3, -2, new SKRectI(7, 4, 23, 20), 100f, 20f),
            ("small", 0, 0, new SKRectI(8, 10, 16, 18), 5f, 100f),
            ("outside", 0, 0, new SKRectI(60, 60, 70, 70), 50f, 50f),
        })
        {
            using PixelSurface eyes = ImageOf(48, 30, Eyes);
            SmartSelection.RemoveRedEye(eyes.Bitmap, new SKPointI(ox, oy), area, pupil, darken);
            w.Add("redeye/" + name, eyes.Bitmap);
        }

        // Content-Aware Fill.
        (string Name, int Kind, int W, int H, Func<int, int, byte> Mask, int Patch, Func<int, int, bool>? Filter)[] fills =
        [
            ("rect", 0, 64, 56, (x, y) => Rect(x, y, 24, 20, 36, 30), 3, null),
            ("disc", 1, 64, 56, (x, y) => Disc(x, y, 30, 28, 7.5f), 3, null),
            ("patch2", 2, 64, 56, (x, y) => Rect(x, y, 20, 16, 30, 40), 2, null),
            ("filtered", 0, 64, 56, (x, y) => Rect(x, y, 24, 20, 36, 30), 3, (x, y) => x < 32),
            ("edge", 1, 64, 56, (x, y) => Rect(x, y, 0, 10, 10, 30), 3, null),
            ("large", 2, 110, 96, (x, y) => Disc(x, y, 55, 48, 20), 3, null),
            ("thin", 0, 30, 20, (x, y) => Rect(x, y, 12, 0, 15, 20), 3, null),
            ("faint", 0, 64, 56, (x, y) => (byte)(Rect(x, y, 24, 20, 36, 30) / 2), 3, null),
            ("whole", 0, 20, 16, (x, y) => 255, 3, null),
            ("noSource", 0, 64, 56, (x, y) => Rect(x, y, 24, 20, 36, 30), 3, (x, y) => false),
        ];
        foreach (var f in fills)
        {
            using PixelSurface image = Surface(f.Kind, f.W, f.H);
            using PixelSurface mask = MaskOf(f.W, f.H, f.Mask);
            List<float> reported = [];
            string result = "ok";
            try
            {
                Inpainting.Fill(image.Bitmap, mask, f.Patch, f.Filter, new SyncProgress(reported.Add));
            }
            catch (Exception e)
            {
                result = e.GetType().Name;
            }
            w.Add("fill/" + f.Name, image.Bitmap);
            sb.Append($"fill {f.Name}: {result} progress={string.Join(",", reported.Select(Bits))}\n");
        }

        File.WriteAllText(Path.Combine(output, "retouch.txt"), sb.ToString().ReplaceLineEndings("\n"));
    }

    /// <summary>`IProgress` that reports on the calling thread (`Progress&lt;T&gt;` posts to a thread pool).</summary>
    sealed class SyncProgress(Action<float> report) : IProgress<float>
    {
        public void Report(float value) => report(value);
    }
}

/// <summary>1920 x 1080 retouching timings: `regenerate.sh bench retouch`.</summary>
static class Part12Bench
{
    static void Time(string name, Action run, int runs = 3)
    {
        run();
        double best = double.MaxValue;
        for (int i = 0; i < runs; i++)
        {
            Stopwatch sw = Stopwatch.StartNew();
            run();
            best = Math.Min(best, sw.Elapsed.TotalMilliseconds);
        }
        Console.WriteLine($"{name}: {best:0.0} ms");
    }

    public static void Run()
    {
        const int w = 1920, h = 1080;
        using PixelSurface image = Surface(0, w, h), other = Surface(2, w, h);
        using PixelSurface scene = Part12.ImageOf(w, h, (x, y) => Part12.Scene(0, x, y, w, h));
        using PixelSurface heal = Part12.MaskOf(w, h, (x, y) => Part12.Disc(x, y, 900, 500, 60));
        Time("poisson blend, 120 px disc", () =>
        {
            using PixelSurface t = image.Clone();
            PoissonBlend.Blend(t.Bitmap, other.Bitmap, heal);
        });
        Time("live wire", () => _ = new LiveWire(scene.Bitmap));
        LiveWire wire = new(scene.Bitmap);
        Time("live wire path, 400 px", () => wire.FindPath(new SKPointI(500, 300), new SKPointI(900, 600)));
        Time("object selection, 800 x 600", () => SmartSelection.SelectObject(scene.Bitmap, new SKRectI(300, 200, 1100, 800)).Dispose(), 1);
        Time("quick selection", () => SmartSelection.QuickSelect(scene.Bitmap, [new SKPoint(640, 540), new SKPoint(660, 560)], 20, wire).Dispose(), 1);
        using PixelSurface hole = Part12.MaskOf(w, h, (x, y) => Part12.Disc(x, y, 900, 500, 30));
        Time("content-aware fill, 60 px disc", () =>
        {
            using PixelSurface t = image.Clone();
            Inpainting.Fill(t.Bitmap, hole);
        }, 1);
    }
}
