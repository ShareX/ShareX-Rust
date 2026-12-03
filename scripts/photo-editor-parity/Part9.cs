// Parity cases for the imaging port's third part (PE-03 part 3): Filters, SmartFilterFactory and smart objects drawn
// through their filters. Writes filters_cases.txt (every filter run, written out so the Rust test runs the same
// ones), filters.bin (their images and the smart object documents) and filters.txt (definitions, keys, .NET's Random
// and float formatting, smart filter keys and restores). The Rust tests are crates/sharex-photo-editor/tests/filters.rs.
using System.Text;
using ShareX.PhotoEditor.Core;
using ShareX.PhotoEditor.Imaging;
using SkiaSharp;
using static Fixtures;
using static Part7;

static class Part9
{
    public const int W = 24, H = 20;

    public static readonly FilterContext Context = new() { Foreground = new SKColor(20, 40, 200), Background = new SKColor(250, 240, 210, 230), Seed = 7 };

    static string C(SKColor c) => $"{c.Red}:{c.Green}:{c.Blue}:{c.Alpha}";

    static string Values(IReadOnlyDictionary<string, float> v) => string.Join(",", v.Select(p => $"{p.Key}={Bits(p.Value)}"));

    /// <summary>Every filter at its defaults, and with each parameter at its minimum and at its maximum.</summary>
    public static List<(string Name, FilterDefinition Filter, Dictionary<string, float> Values, FilterContext Context)> Runs()
    {
        List<(string, FilterDefinition, Dictionary<string, float>, FilterContext)> runs = [];
        foreach (FilterDefinition f in Filters.All)
        {
            runs.Add(($"{f.Category}|{f.Name}/defaults", f, f.Defaults, Context));
            foreach (FilterParameter p in f.Parameters)
            {
                foreach ((string end, float value) in new[] { ("min", p.Minimum), ("max", p.Maximum) })
                {
                    Dictionary<string, float> v = f.Defaults;
                    v[p.Key] = value;
                    runs.Add(($"{f.Category}|{f.Name}/{p.Key}={end}", f, v, Context));
                }
            }
        }
        // The default context (black, white, seed 1) for the filters that use it, and other seeds.
        foreach (string id in new[] { "Render|Clouds", "Render|Difference Clouds", "Render|Fibers", "Noise|Add Noise", "Pixelate|Crystallize", "Pixelate|Pointillize", "Stylize|Diffuse", "Stylize|Tiles" })
        {
            FilterDefinition f = Filters.All.First(d => d.Category + "|" + d.Name == id);
            runs.Add(($"{id}/plainContext", f, f.Defaults, new FilterContext()));
            runs.Add(($"{id}/seed-3", f, f.Defaults, new FilterContext { Foreground = SKColors.Red, Background = new SKColor(0, 0, 0, 0), Seed = -3 }));
        }
        return runs;
    }

    public static void Write(string output)
    {
        var runs = Runs();
        File.WriteAllText(Path.Combine(output, "filters_cases.txt"),
            string.Concat(runs.Select(r => $"{r.Name}|{r.Filter.Category}|{r.Filter.Name}|{Values(r.Values)}|{r.Context.Seed}|{C(r.Context.Foreground)}|{C(r.Context.Background)}\n")));
        using PixelWriter w = new(Path.Combine(output, "filters.bin"));
        foreach (var r in runs)
        {
            using SKBitmap source = Surface(0, W, H).Bitmap;
            using SKBitmap result = r.Filter.Apply(source, r.Values, r.Context);
            w.Add($"filter/{r.Name}", result);
        }
        // Filters on the other patterns, and a two-pixel-wide image.
        foreach (string id in new[] { "Blur|Gaussian Blur", "Noise|Median", "Stylize|Find Edges", "Noise|Despeckle", "Other|Maximum", "Distort|Twirl", "Sharpen|Unsharp Mask", "Stylize|Oil Paint" })
        {
            FilterDefinition f = Filters.All.First(d => d.Category + "|" + d.Name == id);
            foreach (int kind in new[] { 1, 2 })
            {
                using SKBitmap source = Surface(kind, W, H).Bitmap;
                using SKBitmap result = f.Apply(source, f.Defaults, Context);
                w.Add($"pattern{kind}/{id}", result);
            }
            using SKBitmap thin = Surface(1, 2, 9).Bitmap;
            using SKBitmap thinResult = f.Apply(thin, f.Defaults, Context);
            w.Add($"thin/{id}", thinResult);
        }

        StringBuilder sb = new();
        foreach (FilterDefinition f in Filters.All)
        {
            sb.Append($"def {f.Category}|{f.Name}: {f.DisplayName} [{Filters.GetCategoryName(f.Category)}]");
            foreach (FilterParameter p in f.Parameters)
                sb.Append($" {p.Key}:{p.Label}:{Bits(p.Minimum, p.Maximum, p.Default, p.Step)}:{(p.Options == null ? "-" : string.Join("/", p.Options))}");
            sb.Append($" key={f.Key(f.Defaults)}\n");
        }
        foreach (float v in new[] { 0f, -0f, 1, -1, 0.5f, 0.1f, 1.5f, 12.5f, 100, 1234567, 12345678, 1e7f, 1e8f, 123456789f, 999999940f, 1e9f, 1.5e9f, 1e13f, 1e14f, 1e15f, 1e16f, 3.4e38f, 1e-4f, 1e-5f, 1.5e-5f, 1e-6f, 0.00012345f, 1f / 3, 2f / 3, -273.15f, float.NaN, float.PositiveInfinity, float.NegativeInfinity, float.Epsilon })
            sb.Append($"float {Bits(v)}: {v}\n");
        foreach (int seed in new[] { 0, 1, -5, 7, 12345, int.MinValue, int.MaxValue, 7919 * 3 + 2 })
        {
            Random a = new(seed), b = new(seed), c = new(seed), d = new(seed);
            sb.Append($"random {seed}: next {string.Join(",", Enumerable.Range(0, 8).Select(_ => a.Next()))}");
            sb.Append($" below {string.Join(",", Enumerable.Range(0, 8).Select(_ => b.Next(100)))}");
            sb.Append($" range {string.Join(",", Enumerable.Range(0, 8).Select(_ => c.Next(-2, 3)))}");
            sb.Append($" single {string.Join(",", Enumerable.Range(0, 8).Select(_ => Bits(d.NextSingle())))}\n");
        }
        {
            Random big = new(3);
            sb.Append($"random wide: {string.Join(",", Enumerable.Range(0, 6).Select(_ => big.Next(int.MinValue, int.MaxValue)))}\n");
        }
        foreach ((float x, float y, int seed, int octaves) in new[] { (0.3f, 0.7f, 1, 6), (12.25f, -3.5f, 7, 4), (-100.1f, 55.5f, -9, 6), (1e4f, 2e4f, 3, 2) })
            sb.Append($"noise {Bits(x, y)} {seed} {octaves}: {Bits(Filters.FractalNoise(x, y, seed, octaves))}\n");

        // Smart filters: made from filters and adjustments, and restored from recipes.
        List<SmartFilter> made = [];
        {
            FilterDefinition blur = Filters.All.First(d => d.Name == "Gaussian Blur");
            Dictionary<string, float> v = blur.Defaults;
            v["radius"] = 2.5f;
            made.Add(SmartFilterFactory.CreateFilter(blur, v, Context, 0));
            FilterDefinition noise = Filters.All.First(d => d.Name == "Add Noise");
            made.Add(SmartFilterFactory.CreateFilter(noise, noise.Defaults, Context, 3));
            AdjustmentSettings hue = new(AdjustmentKind.HueSaturation);
            hue.Set("saturation", -40); hue.Set("hue", 30.5f);
            made.Add(SmartFilterFactory.CreateAdjustment("Hue/Saturation", hue, 1));
            AdjustmentSettings replace = new(AdjustmentKind.ReplaceColor);
            replace.SampleColors.Add(new SKColor(200, 40, 40)); replace.ExcludedColors.Add(new SKColor(1, 2, 3, 4)); replace.Set("hue", 1e-6f);
            made.Add(SmartFilterFactory.CreateAdjustment("Replace Color", replace, 2));
            AdjustmentSettings lookup = new(AdjustmentKind.ColorLookup) { Lut = ColorLut.Load(Path.Combine(output, "lut", "warm.cube")) };
            made.Add(SmartFilterFactory.CreateAdjustment("Color Lookup", lookup, 4));
        }
        foreach (SmartFilter f in made)
            sb.Append($"smart {f.Name}|{f.Key}|{f.Enabled}|{f.Recipe!.Kind}|{f.Recipe.Id}|{(f.Recipe.Values == null ? "-" : Values(f.Recipe.Values))}|{f.Recipe.Seed}|{C(f.Recipe.Foreground)}|{C(f.Recipe.Background)}\n");
        foreach ((string label, SmartFilterRecipe? recipe) in new (string, SmartFilterRecipe?)[]
                 {
                     ("partial", new SmartFilterRecipe { Kind = "filter", Id = "Blur|Motion Blur", Values = new() { ["distance"] = 7, ["extra"] = 2 } }),
                     ("noValues", new SmartFilterRecipe { Kind = "filter", Id = "Noise|Median" }),
                     ("unknownFilter", new SmartFilterRecipe { Kind = "filter", Id = "Blur|Nothing" }),
                     ("noAdjustment", new SmartFilterRecipe { Kind = "adjustment", Id = "Invert" }),
                     ("adjustment", new SmartFilterRecipe { Kind = "adjustment", Id = "Invert", Adjustment = new AdjustmentSettings(AdjustmentKind.Invert) }),
                     ("unknownKind", new SmartFilterRecipe { Kind = "other", Id = "x" }),
                     ("noRecipe", null),
                 })
        {
            foreach (bool enabled in new[] { true, false })
            {
                SmartFilter? r = SmartFilterFactory.Restore("Name", "Key#1", enabled, recipe!);
                sb.Append($"restore {label} {enabled}: {(r == null ? "-" : $"{r.Name}|{r.Key}|{r.Enabled}|{(r.Recipe!.Values == null ? "-" : Values(r.Recipe.Values))}")}\n");
            }
        }
        File.WriteAllText(Path.Combine(output, "filters.txt"), sb.ToString().ReplaceLineEndings("\n"));

        // Smart objects drawn through their filters.
        foreach ((string name, SKMatrix transform) in new[] { ("identity", SKMatrix.Identity), ("moved", SKMatrix.CreateTranslation(2, 1)), ("scaled", SKMatrix.CreateScale(0.75f, 0.75f)) })
        {
            SmartObjectLayer smart = new("Smart", Surface(0, 14, 12)) { Transform = transform };
            smart.Filters.AddRange(made.Take(1));
            smart.Filters.Add(made[2]);
            SmartFilter disabled = SmartFilterFactory.CreateFilter(Filters.All.First(d => d.Name == "Mosaic"), new Dictionary<string, float> { ["size"] = 3 }, Context, 3);
            disabled.Enabled = false;
            smart.Filters.Add(disabled);
            using PhotoDocument doc = Doc(Raster("Base", 2), smart);
            using SKBitmap flat = Compositor.Flatten(doc);
            w.Add($"smart/{name}", flat);
        }
    }
}

/// <summary>Times the filters on a 1920 x 1080 layer (regenerate.sh bench filters); bench_filters.rs times the same calls.</summary>
static class Part9Bench
{
    public static void Run()
    {
        using SKBitmap source = Surface(0, 1920, 1080).Bitmap;
        foreach (FilterDefinition f in Filters.All)
        {
            Dictionary<string, float> values = f.Defaults;
            f.Apply(source, values, Part9.Context).Dispose();
            const int runs = 3;
            System.Diagnostics.Stopwatch sw = System.Diagnostics.Stopwatch.StartNew();
            for (int i = 0; i < runs; i++) f.Apply(source, values, Part9.Context).Dispose();
            Console.WriteLine($"{f.Category}|{f.Name}: {sw.Elapsed.TotalMilliseconds / runs:F1} ms");
        }
        // What a library smart filter adds around its effect: ToUnpremul and ImageOps.Convert.
        System.Diagnostics.Stopwatch convert = System.Diagnostics.Stopwatch.StartNew();
        for (int i = 0; i < 3; i++)
        {
            using SKBitmap unpremul = new(new SKImageInfo(source.Width, source.Height, SKColorType.Bgra8888, SKAlphaType.Unpremul));
            using (SKPixmap pixmap = source.PeekPixels()) pixmap.ReadPixels(unpremul.Info, unpremul.GetPixels(), unpremul.RowBytes);
            ImageOps.Convert(unpremul).Dispose();
        }
        Console.WriteLine($"Library round trip: {convert.Elapsed.TotalMilliseconds / 3:F1} ms");
    }
}
