// Parity cases for the imaging port's fifth part (PE-03 part 5): BrushEngine (BrushStroke and DabProcessors) and the
// brush presets. Writes brushes_cases.txt (every stroke, written out so the Rust test runs the same ones),
// brushes.bin (each stroke's target afterwards, its coverage masks and, for some, the pixels before it) and
// brushes.txt (dirty areas, base pixels and the default presets). The Rust tests are
// crates/sharex-photo-editor/tests/brushes.rs.
using System.Diagnostics;
using System.Text;
using ShareX.PhotoEditor.Core;
using ShareX.PhotoEditor.Imaging;
using SkiaSharp;
using static Fixtures;
using static Part7;

static class Part11
{
    public const int W = 64, H = 48;

    /// <summary>The document a stroke's coverage is laid out in.</summary>
    public const int DocW = 70, DocH = 50;

    public sealed record Case(string Name, BrushPreset Tip)
    {
        public bool Mask { get; init; }
        public int Ox { get; init; }
        public int Oy { get; init; }
        public StrokeMode Mode { get; init; } = StrokeMode.Accumulate;
        public float Size { get; init; } = 30;
        public float Opacity { get; init; } = 1;
        public float Flow { get; init; } = 1;
        public LayerBlendMode Blend { get; init; } = LayerBlendMode.Normal;
        public bool Lock { get; init; }
        public bool Aliased { get; init; }
        public SKColor Color { get; init; } = new(200, 30, 60, 230);
        public bool Source { get; init; }
        public bool Selection { get; init; }
        public float SpacingPixels { get; init; }
        public string Processor { get; init; } = "-";
        public (float X, float Y, float P)[] Points { get; init; } = Path;
    }

    public static readonly (float X, float Y, float P)[] Path = [(10.3f, 12.7f, 1), (40.5f, 30.2f, 0.6f), (55, 8, 0.2f), (55, 8, 0.9f), (20.25f, 40.75f, 0.45f)];

    static readonly (float X, float Y, float P)[] Short = [(30.5f, 20.5f, 1), (36, 26.5f, 0.8f)];

    static string C(SKColor c) => $"{c.Red}:{c.Green}:{c.Blue}:{c.Alpha}";

    static string C(SKColor? c) => c is SKColor v ? C(v) : "-";

    static SKColor? ParseColor(string s)
    {
        if (s == "-") return null;
        byte[] v = s.Split(':').Select(byte.Parse).ToArray();
        return new SKColor(v[0], v[1], v[2], v[3]);
    }

    static string B(bool v) => v ? "1" : "0";

    /// <summary>The sampled tip every sampled case uses.</summary>
    public static SKBitmap SampledTip() => Surface(1, 9, 7).Bitmap;

    static BrushPreset Sampled(float angle, float roundness) => new() { Shape = BrushTipShape.Sampled, SampledTip = SampledTip(), Hardness = 1, Spacing = 0.25f, Angle = angle, Roundness = roundness };

    public static List<Case> Cases()
    {
        List<Case> cases = [];
        List<BrushPreset> presets = BrushPreset.CreateDefaults();
        for (int i = 0; i < presets.Count; i++)
        {
            cases.Add(new Case($"preset{i}", presets[i]) { Size = presets[i].Size });
        }
        BrushPreset hard = new() { Hardness = 1, Spacing = 0.25f };
        BrushPreset soft = new() { Hardness = 0.5f, Spacing = 0.15f };
        foreach (float size in new[] { 1f, 1.5f, 2f, 7f })
        {
            cases.Add(new Case($"aliased/{F(size)}", new BrushPreset { Hardness = 1, Spacing = 0.05f, PressureOpacity = false }) { Size = size, Aliased = true });
            cases.Add(new Case($"aliasedSquare/{F(size)}", new BrushPreset { Hardness = 1, Shape = BrushTipShape.Square, Spacing = 0.05f }) { Size = size, Aliased = true });
        }
        foreach (LayerBlendMode mode in Enum.GetValues<LayerBlendMode>())
        {
            cases.Add(new Case($"blend/{mode}", soft) { Size = 14, Opacity = 0.7f, Flow = 0.5f, Blend = mode });
            cases.Add(new Case($"blendLocked/{mode}", hard) { Size = 9, Points = Short, Blend = mode, Lock = true });
        }
        cases.Add(new Case("opacityFlow", soft) { Size = 20, Opacity = 0.45f, Flow = 0.3f });
        cases.Add(new Case("offset", soft) { Size = 16, Ox = 3, Oy = -2 });
        cases.Add(new Case("selection", soft) { Size = 16, Selection = true });
        cases.Add(new Case("selectionOffset", soft) { Size = 16, Selection = true, Ox = 5, Oy = 1 });
        cases.Add(new Case("source", soft) { Size = 18, Source = true });
        cases.Add(new Case("sourceOffset", hard) { Size = 11, Source = true, Ox = -4, Oy = 3, Opacity = 0.8f });
        cases.Add(new Case("spacingPixels", hard) { Size = 8, SpacingPixels = 3 });
        cases.Add(new Case("spacingTiny", new BrushPreset { Hardness = 1, Spacing = 0 }) { Size = 4 });
        cases.Add(new Case("pressureSize", new BrushPreset { Hardness = 0.2f, PressureSize = true, PressureOpacity = false }) { Size = 24 });
        cases.Add(new Case("pressureBoth", new BrushPreset { Hardness = 0.7f, PressureSize = true }) { Size = 24, Flow = 0.8f });
        cases.Add(new Case("roundAngle", new BrushPreset { Hardness = 0.4f, Roundness = 0.3f, Angle = 120 }) { Size = 22 });
        cases.Add(new Case("squareAngle", new BrushPreset { Hardness = 0.9f, Shape = BrushTipShape.Square, Roundness = 0.5f, Angle = 30 }) { Size = 15 });
        cases.Add(new Case("roundnessTiny", new BrushPreset { Hardness = 1, Roundness = 0.01f, Angle = -15 }) { Size = 20 });
        cases.Add(new Case("hardnessOver", new BrushPreset { Hardness = 1.4f, Spacing = 0.2f }) { Size = 13 });
        cases.Add(new Case("transparentColor", soft) { Size = 16, Color = new SKColor(10, 200, 90, 0) });
        cases.Add(new Case("sampled", Sampled(0, 1)) { Size = 20 });
        cases.Add(new Case("sampledTurned", Sampled(30, 0.6f)) { Size = 26, Opacity = 0.8f });
        cases.Add(new Case("sampledSource", Sampled(-70, 1)) { Size = 17, Source = true });
        // Dabs off the target and touching its edges (no pixels, but the dirty area grows).
        cases.Add(new Case("edgeLeft", hard) { Size = 30, Points = [(-16, 10, 1)] });
        cases.Add(new Case("edgeBottom", hard) { Size = 30, Points = [(20, H + 16, 1)] });
        cases.Add(new Case("offTarget", hard) { Size = 6, Points = [(-40, -40, 1), (-30, -45, 1)] });
        cases.Add(new Case("single", soft) { Size = 12, Points = [(31.5f, 23.5f, 0.7f)] });
        cases.Add(new Case("zeroLength", soft) { Size = 12, Points = [(31.5f, 23.5f, 1), (31.5f, 23.5f, 0.3f), (31.5f, 23.5f, 1)] });
        // Mask targets.
        cases.Add(new Case("mask/gray", soft) { Mask = true, Size = 18, Color = new SKColor(128, 128, 128) });
        cases.Add(new Case("mask/white", hard) { Mask = true, Size = 12, Color = SKColors.White, Opacity = 0.6f });
        cases.Add(new Case("mask/clear", soft) { Mask = true, Size = 18, Color = SKColors.White, Blend = LayerBlendMode.Clear });
        cases.Add(new Case("mask/translucent", soft) { Mask = true, Size = 18, Color = new SKColor(255, 255, 255, 100) });
        cases.Add(new Case("mask/source", soft) { Mask = true, Size = 18, Source = true, Ox = 2, Oy = 2 });
        cases.Add(new Case("mask/selection", soft) { Mask = true, Size = 18, Selection = true, Color = SKColors.White });
        // Direct mode: each processor.
        string[] processors =
        [
            "blur:0.8", "blur:1", "blur:0.3",
            "sharpen:0.7:0", "sharpen:0.7:1", "sharpen:2:0",
            "smudge:0.6:-", "smudge:0.9:-", "smudge:0.5:30:200:90:255", "smudge:0.7:30:200:90:120",
            "sponge:1:0.8:0", "sponge:1:0.8:1", "sponge:0:0.8:0", "sponge:0:1:1",
            "replace:20:200:120:255:0:60:0", "replace:20:200:120:255:1:60:0", "replace:20:200:120:255:2:60:1",
            "replace:20:200:120:255:3:60:0", "replace:250:10:10:255:2:0:0", "replace:250:10:10:255:2:255:1",
            "eraser:40:0:0:-:-", "eraser:40:1:0:-:-", "eraser:60:0:1:-:-", "eraser:60:1:1:-:-",
            "eraser:90:0:0:180:20:20:255:-", "eraser:30:0:0:-:200:60:20:255", "eraser:30:0:1:-:0:0:0:0",
            "mixer:30:60:200:255:0.5:0.5:0.5:0", "mixer:200:30:30:255:1:0:1:1", "mixer:0:0:0:255:0:1:0:0",
        ];
        foreach (bool dodge in new[] { true, false })
            foreach (DabProcessors.ToneRange range in Enum.GetValues<DabProcessors.ToneRange>())
                foreach (bool protect in new[] { false, true })
                    processors = [.. processors, $"dodgeburn:{B(dodge)}:{(int)range}:0.6:{B(protect)}"];
        foreach (string p in processors)
        {
            cases.Add(new Case($"direct/{p}", soft) { Mode = StrokeMode.Direct, Size = 14, Processor = p });
        }
        foreach (string p in new[] { "blur:0.8", "smudge:0.6:-", "smudge:0.5:30:200:90:255", "mixer:30:60:200:255:0.5:0.5:0.5:0" })
        {
            cases.Add(new Case($"directLocked/{p}", hard) { Mode = StrokeMode.Direct, Size = 10, Processor = p, Lock = true, Opacity = 0.75f });
        }
        cases.Add(new Case("directSelection/blur:1", soft) { Mode = StrokeMode.Direct, Size = 16, Processor = "blur:1", Selection = true });
        cases.Add(new Case("directOffset/replace:20:200:120:255:2:60:1", soft) { Mode = StrokeMode.Direct, Size = 16, Processor = "replace:20:200:120:255:2:60:1", Ox = 4, Oy = -3 });
        cases.Add(new Case("directEdge/replace:20:200:120:255:2:60:1", hard) { Mode = StrokeMode.Direct, Size = 30, Processor = "replace:20:200:120:255:2:60:1", Points = [(-16, 10, 1), (20, 20, 1)] });
        cases.Add(new Case("directNone", soft) { Mode = StrokeMode.Direct, Size = 16 });
        return cases;
    }

    public static string Line(Case c)
    {
        BrushPreset t = c.Tip;
        string tip = $"{(int)t.Shape}:{F(t.Size)}:{F(t.Hardness)}:{F(t.Spacing)}:{F(t.Roundness)}:{F(t.Angle)}:{B(t.PressureSize)}:{B(t.PressureOpacity)}:{F(t.SizeJitter)}:{F(t.Scatter)}:{B(t.SampledTip != null)}";
        string points = string.Join(";", c.Points.Select(p => $"{Bits(p.X)}:{Bits(p.Y)}:{Bits(p.P)}"));
        return $"{c.Name}|{B(c.Mask)}|{c.Ox}|{c.Oy}|{tip}|{(int)c.Mode}|{F(c.Size)}|{F(c.Opacity)}|{F(c.Flow)}|{(int)c.Blend}|{B(c.Lock)}|{B(c.Aliased)}|{C(c.Color)}|{B(c.Source)}|{B(c.Selection)}|{F(c.SpacingPixels)}|{c.Processor}|{points}";
    }

    public static DabProcessor? Processor(string spec)
    {
        string[] a = spec.Split(':');
        float Fl(int i) => float.Parse(a[i], System.Globalization.CultureInfo.InvariantCulture);
        SKColor? Col(int i) => a[i] == "-" ? null : new SKColor(byte.Parse(a[i]), byte.Parse(a[i + 1]), byte.Parse(a[i + 2]), byte.Parse(a[i + 3]));
        int Next(int i) => a[i] == "-" ? i + 1 : i + 4;
        switch (a[0])
        {
            case "-": return null;
            case "blur": return DabProcessors.Blur(Fl(1));
            case "sharpen": return DabProcessors.Sharpen(Fl(1), a[2] == "1");
            case "smudge": return new DabProcessors.Smudge(Fl(1), Col(2)).Process;
            case "dodgeburn": return DabProcessors.DodgeBurn(a[1] == "1", (DabProcessors.ToneRange)int.Parse(a[2]), Fl(3), a[4] == "1");
            case "sponge": return DabProcessors.Sponge(a[1] == "1", Fl(2), a[3] == "1");
            case "replace": return new DabProcessors.ColorReplace(Col(1)!.Value, (DabProcessors.ReplaceMode)int.Parse(a[5]), int.Parse(a[6]), a[7] == "1").Process;
            case "eraser":
                {
                    int protect = 4;
                    int fixedAt = Next(protect);
                    return new DabProcessors.BackgroundEraser(int.Parse(a[1]), a[2] == "1", a[3] == "1", Col(protect), Col(fixedAt)).Process;
                }
            case "mixer": return new DabProcessors.Mixer(Col(1)!.Value, Fl(5), Fl(6), Fl(7), a[8] == "1").Process;
            default: throw new ArgumentException(spec);
        }
    }

    static uint SourcePixel(int x, int y) => Pattern(2, ((x % 16) + 16) % 16, ((y % 16) + 16) % 16, 16, 16);

    static PixelSurface Selection() => Mask(1, DocW, DocH);

    public static BrushStroke Stroke(Case c, PixelSurface target)
    {
        BrushStroke stroke = new(target, new SKPointI(c.Ox, c.Oy), c.Tip, c.Mode)
        {
            Size = c.Size,
            Opacity = c.Opacity,
            Flow = c.Flow,
            BlendMode = c.Blend,
            LockTransparency = c.Lock,
            Aliased = c.Aliased,
            Color = c.Color,
            SpacingPixels = c.SpacingPixels,
            Processor = Processor(c.Processor),
        };
        if (c.Source) stroke.Source = SourcePixel;
        if (c.Selection) stroke.Selection = Selection();
        return stroke;
    }

    public static void Paint(BrushStroke stroke, (float X, float Y, float P)[] points)
    {
        stroke.Begin(new SKPoint(points[0].X, points[0].Y), points[0].P);
        foreach (var p in points.Skip(1)) stroke.LineTo(new SKPoint(p.X, p.Y), p.P);
    }

    static string R(SKRectI r) => $"{r.Left},{r.Top},{r.Right},{r.Bottom}";

    public static void Write(string output)
    {
        List<Case> cases = Cases();
        File.WriteAllText(System.IO.Path.Combine(output, "brushes_cases.txt"), string.Concat(cases.Select(c => Line(c) + "\n")));
        StringBuilder sb = new();
        using PixelWriter w = new(System.IO.Path.Combine(output, "brushes.bin"));
        foreach (Case c in cases)
        {
            using PixelSurface target = c.Mask ? Mask(0, W, H) : Surface(0, W, H);
            using BrushStroke stroke = Stroke(c, target);
            Paint(stroke, c.Points);
            if (c.Mask) AddMask(w, "stroke/" + c.Name, target);
            else w.Add("stroke/" + c.Name, target.Bitmap);
            sb.Append($"{c.Name}: dirty={R(stroke.Dirty)} painted={B(stroke.HasPainted)}");
            if (!c.Mask) sb.Append($" base={stroke.BasePixel(0, 0):x8},{stroke.BasePixel(33, 21):x8},{stroke.BasePixel(-1, 3):x8},{stroke.BasePixel(W, 0):x8}");
            sb.Append('\n');
            using PixelSurface coverage = stroke.GetCoverageMask(DocW, DocH);
            AddMask(w, "coverage/" + c.Name, coverage);
            using PixelSurface local = stroke.GetLocalCoverageMask();
            AddMask(w, "local/" + c.Name, local);
            using PixelSurface threshold = stroke.GetLocalCoverageMask(128);
            AddMask(w, "local128/" + c.Name, threshold);
            if (!c.Mask && (c.Name.StartsWith("preset") || c.Name.StartsWith("direct/blur")))
            {
                using SKBitmap before = stroke.CreateBaseBitmap();
                w.Add("base/" + c.Name, before);
                stroke.RestoreBase(new SKRectI(10, 6, 40, 30));
                w.Add("restored/" + c.Name, target.Bitmap);
                stroke.RestoreBase(new SKRectI(-5, 40, 80, 60));
                w.Add("restored2/" + c.Name, target.Bitmap);
            }
        }
        foreach (BrushPreset p in BrushPreset.CreateDefaults())
        {
            sb.Append($"preset {p.Name}: shape={p.Shape} size={Bits(p.Size)} hardness={Bits(p.Hardness)} spacing={Bits(p.Spacing)} roundness={Bits(p.Roundness)} angle={Bits(p.Angle)} pressureSize={B(p.PressureSize)} pressureOpacity={B(p.PressureOpacity)} jitter={Bits(p.SizeJitter)} scatter={Bits(p.Scatter)}\n");
        }
        BrushPreset d = new();
        sb.Append($"default {d.Name}: shape={d.Shape} size={Bits(d.Size)} hardness={Bits(d.Hardness)} spacing={Bits(d.Spacing)} roundness={Bits(d.Roundness)} angle={Bits(d.Angle)} pressureSize={B(d.PressureSize)} pressureOpacity={B(d.PressureOpacity)} jitter={Bits(d.SizeJitter)} scatter={Bits(d.Scatter)}\n");
        File.WriteAllText(System.IO.Path.Combine(output, "brushes.txt"), sb.ToString().ReplaceLineEndings("\n"));
    }
}

/// <summary>1920 x 1080 brush timings: `regenerate.sh bench brushes`.</summary>
static class Part11Bench
{
    public static void Run()
    {
        const int w = 1920, h = 1080;
        (float, float, float)[] path = Enumerable.Range(0, 41).Select(i => (40 + i * 45f, 540 + MathF.Sin(i * 0.4f) * 400, 1f)).ToArray();
        void Time(string name, Func<PixelSurface> target, Func<PixelSurface, BrushStroke> make)
        {
            double best = double.MaxValue;
            for (int run = 0; run < 5; run++)
            {
                using PixelSurface t = target();
                Stopwatch sw = Stopwatch.StartNew();
                using BrushStroke s = make(t);
                Part11.Paint(s, path);
                sw.Stop();
                best = Math.Min(best, sw.Elapsed.TotalMilliseconds);
            }
            Console.WriteLine($"{name}: {best:0.0} ms");
        }
        PixelSurface Color() => Surface(0, w, h);
        PixelSurface MaskTarget() => Mask(0, w, h);
        BrushPreset soft = new() { Hardness = 0, Spacing = 0.1f };
        BrushPreset hard = new() { Hardness = 1, Spacing = 0.25f };
        Time("soft round 100 px", Color, t => new BrushStroke(t, default, soft, StrokeMode.Accumulate) { Size = 100, Color = new SKColor(200, 30, 60) });
        Time("hard round 30 px, multiply", Color, t => new BrushStroke(t, default, hard, StrokeMode.Accumulate) { Size = 30, BlendMode = LayerBlendMode.Multiply });
        Time("soft round 100 px on a mask", MaskTarget, t => new BrushStroke(t, default, soft, StrokeMode.Accumulate) { Size = 100, Color = SKColors.White });
        Time("blur 60 px", Color, t => new BrushStroke(t, default, soft, StrokeMode.Direct) { Size = 60, Processor = DabProcessors.Blur(0.8f) });
        Time("smudge 60 px", Color, t => new BrushStroke(t, default, soft, StrokeMode.Direct) { Size = 60, Processor = new DabProcessors.Smudge(0.6f, null).Process });
        Time("dodge 60 px", Color, t => new BrushStroke(t, default, soft, StrokeMode.Direct) { Size = 60, Processor = DabProcessors.DodgeBurn(true, DabProcessors.ToneRange.Midtones, 0.6f, true) });
        Time("background eraser 60 px, contiguous", Color, t => new BrushStroke(t, default, soft, StrokeMode.Direct) { Size = 60, Processor = new DabProcessors.BackgroundEraser(60, true, true, null, null).Process });
    }
}
