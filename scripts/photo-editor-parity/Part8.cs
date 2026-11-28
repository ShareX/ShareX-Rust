// Parity cases for the imaging port's second part (PE-03 part 2): Adjustments, ColorMatch, HdrToning, FloodFill and
// adjustment layers in the compositor. Writes adjustments_cases.txt (every settings case, written out so the Rust test
// reads the same settings), adjustments.bin (images, and masks as one byte a pixel under "mask/" names) and
// adjustments_values.txt. The Rust tests are crates/sharex-photo-editor/tests/adjustments.rs.
using System.Text;
using ShareX.PhotoEditor.Core;
using ShareX.PhotoEditor.Imaging;
using SkiaSharp;
using static Fixtures;
using static Part7;

static class Part8
{
    /// <summary>The area and weight of the weighted cases: Mask(0) over part of the image.</summary>
    public static readonly SKRectI WeightedArea = new(3, 2, 13, 15);

    static AdjustmentSettings S(AdjustmentKind kind, params (string Key, float Value)[] values)
    {
        AdjustmentSettings s = new(kind);
        foreach ((string key, float value) in values) s.Set(key, value);
        return s;
    }

    static GradientDefinition Gradient(params (float Position, SKColor Color)[] stops) => new() { Stops = stops.Select(s => new GradientStop(s.Position, s.Color)).ToList() };

    public static List<(string Name, AdjustmentSettings Settings, string? Lut)> SettingsCases(string lutFolder)
    {
        List<(string, AdjustmentSettings, string?)> cases = [];
        void Add(string name, AdjustmentSettings s, string? lut = null) => cases.Add((name, s, lut));
        Add("brightness/plain", S(AdjustmentKind.BrightnessContrast, ("brightness", 40), ("contrast", 30)));
        Add("brightness/dark", S(AdjustmentKind.BrightnessContrast, ("brightness", -60), ("contrast", -40)));
        Add("brightness/legacy", S(AdjustmentKind.BrightnessContrast, ("brightness", 50), ("contrast", 80), ("legacy", 1)));
        Add("brightness/fullContrast", S(AdjustmentKind.BrightnessContrast, ("contrast", 100)));
        Add("levels/default", new AdjustmentSettings(AdjustmentKind.Levels));
        Add("levels/rgb", S(AdjustmentKind.Levels, ("rgb.inBlack", 20), ("rgb.inWhite", 230), ("rgb.gamma", 1.6f), ("rgb.outBlack", 10), ("rgb.outWhite", 240)));
        Add("levels/channels", S(AdjustmentKind.Levels, ("r.gamma", 0.5f), ("g.inBlack", 50), ("b.outWhite", 180), ("rgb.inWhite", 200)));
        {
            AdjustmentSettings c = new(AdjustmentKind.Curves);
            c.Curves[0] = [new SKPoint(0, 0), new SKPoint(64, 90), new SKPoint(192, 170), new SKPoint(255, 255)];
            c.Curves[1] = [new SKPoint(0, 30), new SKPoint(255, 220)];
            c.Curves[2] = [new SKPoint(200, 180), new SKPoint(0, 0), new SKPoint(255, 255)];
            c.Curves[3] = [new SKPoint(0, 100), new SKPoint(128, 100), new SKPoint(255, 255)];
            Add("curves/mixed", c);
            AdjustmentSettings d = new(AdjustmentKind.Curves);
            d.Curves[0] = [new SKPoint(10, 10)];
            d.Curves[1] = [new SKPoint(0, 255), new SKPoint(40, 0), new SKPoint(100, 250), new SKPoint(101, 3), new SKPoint(255, 128)];
            d.Curves[2] = null!;
            Add("curves/steep", d);
        }
        Add("exposure/up", S(AdjustmentKind.Exposure, ("exposure", 1.2f), ("offset", -0.05f), ("gamma", 0.8f)));
        Add("exposure/down", S(AdjustmentKind.Exposure, ("exposure", -2), ("gamma", 1.7f)));
        Add("vibrance/up", S(AdjustmentKind.Vibrance, ("vibrance", 60), ("saturation", 20)));
        Add("vibrance/down", S(AdjustmentKind.Vibrance, ("vibrance", -50), ("saturation", -30)));
        Add("hue/shift", S(AdjustmentKind.HueSaturation, ("hue", 45), ("saturation", 30), ("lightness", -20)));
        Add("hue/back", S(AdjustmentKind.HueSaturation, ("hue", -120), ("saturation", -60), ("lightness", 40)));
        Add("hue/colorize", S(AdjustmentKind.HueSaturation, ("hue", 200), ("saturation", 50), ("lightness", 10), ("colorize", 1)));
        Add("hue/colorizeNegative", S(AdjustmentKind.HueSaturation, ("hue", -30), ("saturation", -100), ("lightness", -50), ("colorize", 1)));
        Add("balance/preserve", S(AdjustmentKind.ColorBalance, ("shadows.cr", 50), ("midtones.mg", -40), ("highlights.yb", 30), ("shadows.yb", -70)));
        Add("balance/plain", S(AdjustmentKind.ColorBalance, ("shadows.cr", 50), ("midtones.mg", -40), ("highlights.yb", 30), ("preserve", 0)));
        Add("bw/default", new AdjustmentSettings(AdjustmentKind.BlackAndWhite));
        {
            AdjustmentSettings bw = S(AdjustmentKind.BlackAndWhite, ("reds", -50), ("yellows", 120), ("greens", 10), ("cyans", 200), ("blues", 0), ("magentas", 55), ("tint", 1));
            bw.Color = new SKColor(200, 150, 100);
            Add("bw/tint", bw);
        }
        Add("photoFilter/default", new AdjustmentSettings(AdjustmentKind.PhotoFilter));
        {
            AdjustmentSettings pf = S(AdjustmentKind.PhotoFilter, ("density", 60), ("preserve", 0));
            pf.Color = new SKColor(0, 100, 255);
            Add("photoFilter/blue", pf);
        }
        Add("mixer/default", new AdjustmentSettings(AdjustmentKind.ChannelMixer));
        Add("mixer/mixed", S(AdjustmentKind.ChannelMixer, ("r.g", 40), ("r.b", -20), ("r.c", 10), ("g.r", 30), ("b.b", 150), ("g.c", -15)));
        Add("mixer/mono", S(AdjustmentKind.ChannelMixer, ("r.r", 40), ("r.g", 40), ("r.b", 20), ("monochrome", 1)));
        Add("lookup/none", new AdjustmentSettings(AdjustmentKind.ColorLookup));
        {
            AdjustmentSettings l = new(AdjustmentKind.ColorLookup) { Lut = ColorLut.Load(Path.Combine(lutFolder, "warm.cube")) };
            Add("lookup/warm", l, "warm.cube");
            AdjustmentSettings t = new(AdjustmentKind.ColorLookup) { Lut = ColorLut.Load(Path.Combine(lutFolder, "tenbit.3dl")) };
            Add("lookup/tenbit", t, "tenbit.3dl");
        }
        Add("invert", new AdjustmentSettings(AdjustmentKind.Invert));
        Add("posterize/4", new AdjustmentSettings(AdjustmentKind.Posterize));
        Add("posterize/2", S(AdjustmentKind.Posterize, ("levels", 2)));
        Add("posterize/7.3", S(AdjustmentKind.Posterize, ("levels", 7.3f)));
        Add("posterize/300", S(AdjustmentKind.Posterize, ("levels", 300)));
        Add("threshold/128", new AdjustmentSettings(AdjustmentKind.Threshold));
        Add("threshold/60", S(AdjustmentKind.Threshold, ("level", 60)));
        Add("gradientMap/default", new AdjustmentSettings(AdjustmentKind.GradientMap));
        Add("gradientMap/three", new AdjustmentSettings(AdjustmentKind.GradientMap)
        {
            Gradient = Gradient((0, new SKColor(20, 0, 80)), (0.35f, new SKColor(230, 40, 40, 200)), (1, new SKColor(255, 240, 120)))
        });
        Add("selective", S(AdjustmentKind.SelectiveColor, ("reds.c", 30), ("reds.k", 10), ("yellows.m", -20), ("whites.y", 40), ("neutrals.k", 15), ("blacks.c", -30), ("blues.m", 50), ("magentas.y", -45), ("greens.k", -20), ("cyans.c", 60)));
        Add("desaturate", new AdjustmentSettings(AdjustmentKind.Desaturate));
        {
            AdjustmentSettings m = new(AdjustmentKind.MatchColor);
            ColorMatch.Store(m, "target", ColorMatch.Measure(Surface(0).Bitmap)!.Value);
            ColorMatch.Store(m, "source", ColorMatch.Measure(Surface(1).Bitmap)!.Value);
            m.Set("hasSource", 1);
            Add("match/source", m);
            AdjustmentSettings n = m.Clone();
            n.Set("neutralize", 1); n.Set("luminance", 80); n.Set("intensity", 120); n.Set("fade", 30);
            Add("match/neutralize", n);
            AdjustmentSettings self = new(AdjustmentKind.MatchColor);
            ColorMatch.Store(self, "target", ColorMatch.Measure(Surface(2).Bitmap)!.Value);
            self.Set("fade", 10);
            Add("match/self", self);
        }
        {
            AdjustmentSettings r = S(AdjustmentKind.ReplaceColor, ("hue", 90), ("saturation", 20), ("lightness", -10), ("fuzziness", 60));
            r.SampleColors.AddRange([new SKColor(200, 40, 40), new SKColor(30, 200, 90)]);
            r.ExcludedColors.Add(new SKColor(220, 30, 30));
            Add("replace/samples", r);
            Add("replace/none", S(AdjustmentKind.ReplaceColor, ("hue", 90)));
            AdjustmentSettings tight = S(AdjustmentKind.ReplaceColor, ("hue", -60), ("saturation", -50), ("lightness", 30), ("fuzziness", 0.2f));
            tight.SampleColors.Add(new SKColor(136, 0, 16));
            Add("replace/tight", tight);
        }
        for (int i = 0; i < HdrToning.Presets.Length; i++)
        {
            AdjustmentSettings h = new(AdjustmentKind.HdrToning);
            HdrToning.ApplyPreset(h, i);
            Add($"hdr/preset{i}", h);
        }
        {
            AdjustmentSettings h = new(AdjustmentKind.HdrToning);
            h.Set("radius", 3); h.Set("strength", 1.5f); h.Set("smoothEdges", 1); h.Set("exposure", 0.4f); h.Set("shadow", 60); h.Set("highlight", -45); h.Set("detail", -40);
            h.Curves[0] = [new SKPoint(0, 20), new SKPoint(128, 150), new SKPoint(255, 235)];
            Add("hdr/custom", h);
            Add("hdr/equalize", S(AdjustmentKind.HdrToning, ("method", 1)));
            Add("hdr/exposure", S(AdjustmentKind.HdrToning, ("method", 2), ("globalExposure", 0.7f), ("globalGamma", 1.3f)));
            Add("hdr/compress", S(AdjustmentKind.HdrToning, ("method", 3)));
            Add("hdr/unknown", S(AdjustmentKind.HdrToning, ("method", 7), ("radius", 0.5f)));
        }
        return cases;
    }

    static string Points(List<SKPoint>? points) => points == null ? "-" : string.Join(",", points.Select(p => $"{Bits(p.X)}:{Bits(p.Y)}"));

    static string Colors(IEnumerable<SKColor> colors) => string.Join(",", colors.Select(c => $"{c.Red}:{c.Green}:{c.Blue}:{c.Alpha}"));

    /// <summary>A settings case as one line: name|kind|values|color|curve0..3|gradient|samples|excluded|lut.</summary>
    public static string Describe(string name, AdjustmentSettings s, string? lut)
    {
        string values = string.Join(",", s.Values.Select(v => $"{v.Key}={Bits(v.Value)}"));
        string gradient = s.Gradient == null ? "-" : string.Join(",", s.Gradient.Stops.Select(st => $"{Bits(st.Position)}:{st.Color.Red}:{st.Color.Green}:{st.Color.Blue}:{st.Color.Alpha}"));
        return $"{name}|{s.Kind}|{values}|{s.Color.Red}:{s.Color.Green}:{s.Color.Blue}:{s.Color.Alpha}|{Points(s.Curves[0])}|{Points(s.Curves[1])}|{Points(s.Curves[2])}|{Points(s.Curves[3])}|{gradient}|{Colors(s.SampleColors)}|{Colors(s.ExcludedColors)}|{lut ?? "-"}";
    }

    public static float Weight(int x, int y) => MaskOps.Get(Mask(0), x, y) / 255f;

    public static void Write(string output)
    {
        string lutFolder = Path.Combine(output, "lut");
        var cases = SettingsCases(lutFolder);
        File.WriteAllText(Path.Combine(output, "adjustments_cases.txt"), string.Concat(cases.Select(c => Describe(c.Name, c.Settings, c.Lut) + "\n")));
        StringBuilder sb = new();
        using PixelWriter w = new(Path.Combine(output, "adjustments.bin"));
        PixelSurface weightMask = Mask(0);
        float W(int x, int y) => MaskOps.Get(weightMask, x, y) / 255f;
        foreach ((string name, AdjustmentSettings settings, _) in cases)
        {
            foreach (int kind in new[] { 0, 2 })
            {
                using SKBitmap image = Surface(kind).Bitmap.Copy();
                Adjustments.Apply(settings, image, new SKRectI(0, 0, Size, Size));
                w.Add($"apply/{name}/k{kind}", image);
            }
            using SKBitmap weighted = Surface(0).Bitmap.Copy();
            Adjustments.Apply(settings, weighted, WeightedArea, W);
            w.Add($"apply/{name}/weighted", weighted);
        }
        // HDR Toning on an image big enough for the tone grid to be downsampled (step 2); a crop of it is compared.
        foreach (int preset in new[] { 0, 5 })
        {
            AdjustmentSettings h = new(AdjustmentKind.HdrToning);
            HdrToning.ApplyPreset(h, preset);
            using SKBitmap big = Surface(0, 1600, 1300).Bitmap.Copy();
            Adjustments.Apply(h, big, new SKRectI(0, 0, 1600, 1300));
            w.Add($"hdr/large/{preset}", ImageOps.Crop(big, SKRectI.Create(700, 600, 48, 40)));
        }
        foreach ((string name, AdjustmentSettings settings, _) in cases.Where(c => c.Name is "hue/shift" or "hdr/preset0"))
        {
            // An inverted area: C# loops over nothing.
            using SKBitmap image = Surface(0).Bitmap.Copy();
            if (settings.Kind != AdjustmentKind.HdrToning) Adjustments.Apply(settings, image, new SKRectI(1, 9, 6, 2));
            w.Add($"apply/{name}/inverted", image);
        }
        using (SKBitmap image = Surface(0).Bitmap.Copy())
        {
            Adjustments.Equalize(image, new SKRectI(0, 0, Size, Size));
            w.Add("equalize/all", image);
        }
        using (SKBitmap image = Surface(2).Bitmap.Copy())
        {
            Adjustments.Equalize(image, WeightedArea, W);
            w.Add("equalize/weighted", image);
        }

        // Values.
        foreach (int kind in new[] { 0, 1, 2 })
        {
            int[][] h = Adjustments.Histogram(Surface(kind).Bitmap);
            int[][] part = Adjustments.Histogram(Surface(kind).Bitmap, new SKRectI(-4, 5, 9, 40));
            sb.Append($"histogram {kind}: {string.Join(" ", h.Select(c => string.Join(",", c)))}\n");
            sb.Append($"histogram {kind} part: {string.Join(" ", part.Select(c => string.Join(",", c)))}\n");
            foreach (bool perChannel in new[] { true, false })
                foreach (float clip in new[] { 0.001f, 0.005f, 0.1f, 0.45f })
                {
                    AdjustmentSettings a = Adjustments.AutoLevels(Surface(kind).Bitmap, perChannel, clip);
                    sb.Append($"autoLevels {kind} {perChannel} {Bits(clip)}: {string.Join(",", a.Values.Select(v => $"{v.Key}={Bits(v.Value)}"))}\n");
                }
            ColorMatch.Statistics? st = ColorMatch.Measure(Surface(kind).Bitmap);
            ColorMatch.Statistics? weightedSt = ColorMatch.Measure(Surface(kind).Bitmap, W);
            string Stat(ColorMatch.Statistics? s) => s is ColorMatch.Statistics v ? Bits(v.MeanL, v.MeanA, v.MeanB, v.DeviationL, v.DeviationA, v.DeviationB) : "-";
            sb.Append($"measure {kind}: {Stat(st)} weighted {Stat(weightedSt)}\n");
        }
        {
            // Big enough that Histogram samples every second pixel (above a million pixels) and Measure every third (above 400,000).
            using SKBitmap big = Surface(1, 2100, 1950).Bitmap;
            sb.Append($"histogram big: {string.Join(" ", Adjustments.Histogram(big).Select(c => string.Join(",", c)))}\n");
            ColorMatch.Statistics v = ColorMatch.Measure(big)!.Value;
            sb.Append($"measure big: {Bits(v.MeanL, v.MeanA, v.MeanB, v.DeviationL, v.DeviationA, v.DeviationB)}\n");
            sb.Append($"measure empty: {(ColorMatch.Measure(PixelSurface.CreateColor(3, 3).Bitmap) == null ? "-" : "?")}\n");
        }
        foreach ((string name, AdjustmentSettings settings, _) in cases.Where(c => c.Settings.Kind == AdjustmentKind.Curves))
            for (int i = 0; i < 4; i++) sb.Append($"curveLut {name} {i}: {Bits(Adjustments.CurveLut(settings.Curves[i]))}\n");
        foreach ((string name, AdjustmentSettings settings, _) in cases.Where(c => c.Settings.Kind == AdjustmentKind.Levels))
            foreach (string channel in AdjustmentSettings.LevelsChannels) sb.Append($"levelsLut {name} {channel}: {Bits(Adjustments.LevelsLut(settings, channel))}\n");
        SKColor[] samples = [new SKColor(200, 40, 40), new SKColor(30, 200, 90), new SKColor(0, 0, 0, 0)];
        foreach (float range in new[] { 1f, 40, 255 })
            foreach ((float r, float g, float b) in new[] { (0.8f, 0.15f, 0.15f), (0.1f, 0.8f, 0.4f), (0.5f, 0.5f, 0.5f), (0f, 0f, 0f) })
            {
                sb.Append($"coverage {Bits(range)} {Bits(r, g, b)}: {Bits(FloodFill.ColorCoverage(r, g, b, samples, range))} {Bits(FloodFill.ColorCoverage(r, g, b, [], range))}");
                sb.Append($" replace {Bits(Adjustments.ReplaceCoverage(r, g, b, samples[..2], samples[..1], range))}\n");
            }
        File.WriteAllText(Path.Combine(output, "adjustments_values.txt"), sb.ToString().ReplaceLineEndings("\n"));

        // FloodFill.
        using (SKBitmap source = Surface(0).Bitmap)
        {
            foreach ((int x, int y) in new[] { (0, 0), (7, 9), (15, 3), (20, 4) })
                foreach (int tolerance in new[] { 0, 12, 60, 255 })
                    foreach (bool contiguous in new[] { true, false })
                        foreach (bool aa in new[] { true, false })
                            AddMask(w, $"select/{x},{y}/{tolerance}/{(contiguous ? "contiguous" : "global")}/{(aa ? "aa" : "aliased")}", FloodFill.Select(source, x, y, tolerance, contiguous, aa));
            AddMask(w, "selectColor/given", FloodFill.SelectColor(source, 0xC8C80000, 70, null, true));
            AddMask(w, "selectColor/transparent", FloodFill.SelectColor(source, 0, 0, (5, 5), false));
            foreach (float fuzziness in new[] { 0f, 25, 120 })
                AddMask(w, $"colorRange/{F(fuzziness)}", FloodFill.ColorRange(source, [new SKColor(255, 0, 0), new SKColor(40, 90, 200)], fuzziness));
        }
        foreach (int kind in new[] { 1, 2 })
            AddMask(w, $"select/kind{kind}", FloodFill.Select(Surface(kind).Bitmap, 4, 4, 40, true, true));
        {
            PixelSurface blobs = Blobs();
            MaskOps.Threshold(blobs);
            FloodFill.AntialiasEdges(blobs);
            AddMask(w, "antialiasEdges/blobs", blobs);
        }

        // Adjustment layers in the compositor.
        AdjustmentSettings curves = cases.First(c => c.Name == "curves/mixed").Settings;
        AdjustmentSettings hue = cases.First(c => c.Name == "hue/shift").Settings;
        AdjustmentSettings hdr = cases.First(c => c.Name == "hdr/custom").Settings;
        AdjustmentSettings invert = new(AdjustmentKind.Invert);
        foreach ((string name, AdjustmentSettings settings) in new[] { ("curves", curves), ("hue", hue), ("hdr", hdr), ("invert", invert) })
        {
            foreach (LayerBlendMode mode in new[] { LayerBlendMode.Normal, LayerBlendMode.Multiply, LayerBlendMode.Screen, LayerBlendMode.Luminosity, LayerBlendMode.Difference })
            {
                foreach ((float opacity, float fill, bool masked) in new[] { (1f, 1f, false), (0.6f, 1f, false), (1f, 0.5f, true), (0.8f, 0.9f, true) })
                {
                    AdjustmentLayer layer = new("Adjust", settings.Clone()) { BlendMode = mode, Opacity = opacity, FillOpacity = fill };
                    if (masked) layer.Mask = Mask(1);
                    using PhotoDocument doc = Doc(Raster("Base", 0), Raster("Middle", 2, 10, 12, 3, 2), layer);
                    using SKBitmap flat = Compositor.Flatten(doc);
                    w.Add($"layer/{name}/{mode}/{F(opacity)}/{F(fill)}/{(masked ? "masked" : "plain")}", flat);
                }
            }
            {
                // Clipped to a layer: it adjusts only that layer's content.
                AdjustmentLayer clipped = new("Adjust", settings.Clone()) { IsClipped = true, Opacity = 0.7f };
                using PhotoDocument doc = Doc(Raster("Base", 0), Raster("Middle", 2, 10, 12, 3, 2), clipped);
                using SKBitmap flat = Compositor.Flatten(doc);
                w.Add($"layer/{name}/clippedToLayer", flat);
            }
            {
                // A layer clipped to the adjustment renders normally, and hidden adjustments do nothing.
                AdjustmentLayer layer = new("Adjust", settings.Clone());
                RasterLayer above = Raster("Above", 1, 8, 8, 4, 4);
                above.IsClipped = true;
                AdjustmentLayer hidden = new("Hidden", new AdjustmentSettings(AdjustmentKind.Invert)) { Visible = false };
                using PhotoDocument doc = Doc(Raster("Base", 0), layer, above, hidden);
                using SKBitmap flat = Compositor.Flatten(doc);
                w.Add($"layer/{name}/clippedAbove", flat);
            }
            {
                // Inside an isolated group and a pass-through group.
                GroupLayer isolated = new("Isolated") { BlendMode = LayerBlendMode.Normal };
                isolated.Add(Raster("Inner", 2, 12, 12, 2, 2));
                isolated.Add(new AdjustmentLayer("Adjust", settings.Clone()));
                GroupLayer pass = new("Pass") { Opacity = 0.75f };
                pass.Add(new AdjustmentLayer("Adjust", settings.Clone()) { Mask = Mask(0) });
                using PhotoDocument doc = Doc(Raster("Base", 0), isolated, pass);
                using SKBitmap flat = Compositor.Flatten(doc);
                w.Add($"layer/{name}/groups", flat);
            }
        }
    }
}

/// <summary>Times the part 2 operations on a 1920 x 1080 layer (regenerate.sh bench adjustments); bench_adjustments.rs times the same calls.</summary>
static class Part8Bench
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

    public static void Run(string lutFolder)
    {
        var cases = Part8.SettingsCases(lutFolder);
        PixelSurface surface = Surface(0, W, H);
        foreach (string name in new[] { "brightness/plain", "curves/mixed", "levels/channels", "exposure/up", "vibrance/up", "hue/shift", "hue/colorize", "balance/preserve", "bw/tint", "photoFilter/blue", "mixer/mixed", "lookup/warm", "posterize/4", "gradientMap/three", "selective", "match/neutralize", "replace/samples", "hdr/preset0", "hdr/preset5", "hdr/equalize" })
        {
            AdjustmentSettings settings = cases.First(c => c.Name == name).Settings;
            using SKBitmap work = surface.Bitmap.Copy();
            Time($"Adjustments.Apply {name}", () => Adjustments.Apply(settings, work, new SKRectI(0, 0, W, H)));
        }
        PixelSurface mask = Mask(0, W, H);
        AdjustmentSettings hueSettings = cases.First(c => c.Name == "hue/shift").Settings;
        using (SKBitmap work = surface.Bitmap.Copy())
            Time("Adjustments.Apply hue/shift weighted by a mask", () => Adjustments.Apply(hueSettings, work, new SKRectI(0, 0, W, H), (x, y) => MaskOps.Get(mask, x, y) / 255f));
        Time("Adjustments.Histogram", () => Adjustments.Histogram(surface.Bitmap));
        Time("Adjustments.AutoLevels", () => Adjustments.AutoLevels(surface.Bitmap, true));
        Time("ColorMatch.Measure", () => ColorMatch.Measure(surface.Bitmap));
        Time("FloodFill.Select (contiguous, tolerance 32, antialiased)", () => FloodFill.Select(surface.Bitmap, 960, 540, 32, true, true).Dispose());
        Time("FloodFill.Select (global, tolerance 32)", () => FloodFill.Select(surface.Bitmap, 960, 540, 32, false, false).Dispose());
        Time("FloodFill.ColorRange (2 samples)", () => FloodFill.ColorRange(surface.Bitmap, [new SKColor(255, 0, 0), new SKColor(40, 90, 200)], 40).Dispose());
        PhotoDocument doc = new(W, H, 72, createBackground: false);
        doc.Root.Add(new RasterLayer("Base", Surface(0, W, H), new SKPointI(0, 0)));
        doc.Root.Add(new AdjustmentLayer("Curves", cases.First(c => c.Name == "curves/mixed").Settings) { Mask = Mask(1, W, H) });
        Time("Compositor.Flatten (a layer and a masked Curves layer)", () => Compositor.Flatten(doc).Dispose());
    }
}
