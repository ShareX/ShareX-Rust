// Parity cases for the imaging port's fourth part (PE-03 part 4): the Image Editor's effects as smart filters
// (SmartFilterFactory's library recipes). Writes library_types.txt (every effect type the C# factory finds by
// reflection, with its parameters), library.bin (each effect run through LibraryFunc with its defaults and with other
// values, and the unpremultiply round trip on its own) and library.txt (keys, encoded values and restores). The Rust
// tests are crates/sharex-photo-editor/tests/library_filters.rs.
using System.Globalization;
using System.Reflection;
using System.Text;
using ShareX.ImageEditor.Core.ImageEffects;
using ShareX.ImageEditor.Core.ImageEffects.Parameters;
using ShareX.PhotoEditor.Core;
using ShareX.PhotoEditor.Imaging;
using SkiaSharp;
using static Fixtures;

static class Part10
{
    public const int W = 24, H = 20;

    public static IReadOnlyList<Type> Types() =>
        typeof(ImageEffectBase).Assembly.GetTypes()
            .Where(t => t is { IsAbstract: false, IsClass: true } && typeof(ImageEffectBase).IsAssignableFrom(t) && t.GetConstructor(Type.EmptyTypes) != null)
            .OrderBy(t => t.FullName, StringComparer.Ordinal)
            .ToList();

    static string D(double v) => "d" + BitConverter.DoubleToInt64Bits(v).ToString("x16");

    static string M(decimal v) => v.ToString(CultureInfo.InvariantCulture);

    static string Value(object? v) => v switch
    {
        null => "null",
        Enum e => $"{e.GetType().FullName}|{e}",
        _ => v.ToString() ?? "null"
    };

    /// <summary>A value for each parameter other than its default, as the dialog would store it: numbers about a quarter
    /// of the way from the default to the maximum (the maximums make images of thousands of pixels), on a slider's ticks
    /// when it snaps to them and on whole numbers in a number box.</summary>
    static object? Alternate(EffectParameter p) => p switch
    {
        SliderEffectParameter s => s.IsSnapToTickEnabled && s.TickFrequency > 0
            ? s.DefaultValue + Math.Round((s.Maximum - s.DefaultValue) / 4 / s.TickFrequency) * s.TickFrequency
            : s.DefaultValue + (s.Maximum - s.DefaultValue) / 4,
        NumericEffectParameter n => n.DefaultValue + Math.Round((n.Maximum - n.DefaultValue) / 4),
        CheckboxEffectParameter c => !c.DefaultValue,
        EnumEffectParameter e => e.Options[^1].Value,
        ColorEffectParameter => new SKColor(10, 200, 30, 180),
        TextEffectParameter => "Abc",
        FilePathEffectParameter f => f.DefaultValue,
        _ => null
    };

    static object? Default(EffectParameter p) => p switch
    {
        SliderEffectParameter s => s.DefaultValue,
        NumericEffectParameter n => n.DefaultValue,
        CheckboxEffectParameter c => c.DefaultValue,
        EnumEffectParameter e => e.Options[e.DefaultIndex].Value,
        ColorEffectParameter c => c.DefaultValue,
        TextEffectParameter t => t.DefaultValue,
        FilePathEffectParameter f => f.DefaultValue,
        _ => null
    };

    /// <summary>The values the Photo editor's dialog stores (CreateParameterEditor): every parameter it has an editor
    /// for, which file paths have not, in order.</summary>
    static Dictionary<string, object?> Dialog(ImageEffectBase effect, Func<EffectParameter, object?> value) =>
        effect.Parameters.Where(p => p is not FilePathEffectParameter).ToDictionary(p => p.Key, value);

    static string Describe(EffectParameter p) => p switch
    {
        SliderEffectParameter s => $"slider {D(s.Minimum)} {D(s.Maximum)} {D(s.DefaultValue)}",
        NumericEffectParameter n => $"numeric {M(n.Minimum)} {M(n.Maximum)} {M(n.DefaultValue)} {M(n.Increment)}",
        CheckboxEffectParameter c => $"checkbox {c.DefaultValue}",
        EnumEffectParameter e => $"enum {e.DefaultIndex} {string.Join(";", e.Options.Select(o => $"{o.Label}={Value(o.Value)}"))}",
        ColorEffectParameter c => $"color {((uint)c.DefaultValue):X8}",
        TextEffectParameter t => $"text {t.DefaultValue}",
        FilePathEffectParameter f => $"file {f.DefaultValue}",
        _ => "other"
    };

    /// <summary>A 48 x 48 grid of the premultiplied pixels of a big image: pixel (x * width / 48, y * height / 48).</summary>
    public static byte[] Sampled(SKBitmap image)
    {
        byte[] rgba = new byte[48 * 48 * 4];
        for (int y = 0; y < 48; y++)
            for (int x = 0; x < 48; x++)
            {
                uint p = ImageOps.GetPixel(image, x * image.Width / 48, y * image.Height / 48);
                int i = (y * 48 + x) * 4;
                rgba[i] = (byte)(p >> 16); rgba[i + 1] = (byte)(p >> 8); rgba[i + 2] = (byte)p; rgba[i + 3] = (byte)(p >> 24);
            }
        return rgba;
    }

    public static void Write(string output)
    {
        var types = Types();
        StringBuilder dump = new();
        foreach (Type t in types)
        {
            ImageEffectBase effect = (ImageEffectBase)Activator.CreateInstance(t)!;
            dump.Append($"type {t.FullName}|{t.Name}|{effect.Id}|{effect.Category}|{effect.Name}\n");
            foreach (EffectParameter p in effect.Parameters) dump.Append($"  {p.Key}|{Describe(p)}\n");
        }
        File.WriteAllText(Path.Combine(output, "library_types.txt"), dump.ToString().ReplaceLineEndings("\n"));

        using PixelWriter w = new(Path.Combine(output, "library.bin"));
        StringBuilder sb = new();
        {
            // The round trip LibraryFunc puts every effect's input and output through.
            using SKBitmap source = Surface(0, W, H).Bitmap;
            SKBitmap unpremul = new(new SKImageInfo(W, H, SKColorType.Bgra8888, SKAlphaType.Unpremul));
            using (SKPixmap pixmap = source.PeekPixels()) pixmap.ReadPixels(unpremul.Info, unpremul.GetPixels(), unpremul.RowBytes);
            byte[] straight = new byte[W * H * 4];
            for (int y = 0; y < H; y++)
                for (int x = 0; x < W; x++)
                {
                    SKColor c = unpremul.GetPixel(x, y);
                    int i = (y * W + x) * 4;
                    straight[i] = c.Red; straight[i + 1] = c.Green; straight[i + 2] = c.Blue; straight[i + 3] = c.Alpha;
                }
            w.Add("roundtrip/straight", W, H, straight);
            w.Add("roundtrip/back", ImageOps.Convert(unpremul));
        }
        unsafe
        {
            // Every valid premultiplied pair (channel at most alpha), 256 to a row: R = G = B = channel.
            int count = 256 * 257 / 2, rows = (count + 255) / 256;
            using SKBitmap premul = ImageOps.CreateBitmap(256, rows);
            premul.Erase(SKColors.Transparent);
            uint* p = (uint*)premul.GetPixels();
            int k = 0;
            for (int a = 0; a < 256; a++)
                for (int c = 0; c <= a; c++, k++) p[k] = ((uint)a << 24) | ((uint)c << 16) | ((uint)c << 8) | (uint)c;
            using SKBitmap unpremul = new(new SKImageInfo(256, rows, SKColorType.Bgra8888, SKAlphaType.Unpremul));
            using (SKPixmap pixmap = premul.PeekPixels()) pixmap.ReadPixels(unpremul.Info, unpremul.GetPixels(), unpremul.RowBytes);
            byte[] raw = new byte[256 * rows * 4];
            byte* u = (byte*)unpremul.GetPixels();
            for (int i = 0; i < 256 * rows; i++) { raw[i * 4] = u[i * 4 + 2]; raw[i * 4 + 1] = u[i * 4 + 1]; raw[i * 4 + 2] = u[i * 4]; raw[i * 4 + 3] = u[i * 4 + 3]; }
            w.Add("roundtrip/all/straight", 256, rows, raw);
            // Every straight pair: x the channel, y the alpha.
            using SKBitmap straightAll = new(new SKImageInfo(256, 256, SKColorType.Bgra8888, SKAlphaType.Unpremul));
            uint* q = (uint*)straightAll.GetPixels();
            for (int a = 0; a < 256; a++)
                for (int c = 0; c < 256; c++) q[a * 256 + c] = ((uint)a << 24) | ((uint)c << 16) | ((uint)c << 8) | (uint)c;
            w.Add("roundtrip/all/premultiplied", ImageOps.Convert(straightAll));
        }
        // A portrait image resized with the aspect ratio kept (C# anchors on the largest dimension), and a fractional
        // value of an integer slider (rounded half to even).
        {
            Type resize = types.First(t => t.Name == "ResizeImageEffect");
            using SKBitmap portrait = Surface(0, 20, 24).Bitmap;
            using SKBitmap resized = SmartFilterFactory.LibraryFunc(resize, new Dictionary<string, object?> { ["width"] = 100m, ["height"] = 100m, ["maintain_aspect_ratio"] = true })(portrait);
            sb.Append($"special resize/portrait: {resized.Width}x{resized.Height}\n");
            Type outline = types.First(t => t.Name == "OutlineImageEffect");
            foreach (double size in new[] { 2.5, 3.5 })
            {
                using SKBitmap source = Surface(0, W, H).Bitmap;
                using SKBitmap o = SmartFilterFactory.LibraryFunc(outline, new Dictionary<string, object?> { ["size"] = size })(source);
                sb.Append($"special outline/{size.ToString(CultureInfo.InvariantCulture)}: {o.Width}x{o.Height}\n");
                if (o.Width * o.Height <= 64 * 64) w.Add($"special/outline/{size.ToString(CultureInfo.InvariantCulture)}", o);
                else w.Add($"special/outline/{size.ToString(CultureInfo.InvariantCulture)}", 48, 48, Sampled(o));
            }
        }
        foreach (Type t in types)
        {
            ImageEffectBase effect = (ImageEffectBase)Activator.CreateInstance(t)!;
            foreach ((string label, Dictionary<string, object?> values) in new[]
                     {
                         ("defaults", new Dictionary<string, object?>()),
                         ("alternate", Dialog(effect, Alternate)),
                     })
            {
                if (label == "alternate" && effect.Parameters.Count == 0) continue;
                using SKBitmap source = Surface(0, W, H).Bitmap;
                try
                {
                    using SKBitmap result = SmartFilterFactory.LibraryFunc(t, values)(source);
                    sb.Append($"size {effect.Id}/{label}: {result.Width}x{result.Height}\n");
                    if (result.Width * result.Height <= 64 * 64) w.Add($"effect/{effect.Id}/{label}", result);
                    else w.Add($"effect/{effect.Id}/{label}", 48, 48, Sampled(result));
                }
                catch (Exception ex)
                {
                    sb.Append($"error {effect.Id}/{label}: {ex.GetType().Name}\n");
                }
            }
        }

        // Smart filters made from effects with the values the dialog stores, and their recipes.
        foreach (Type t in types.Take(6).Concat(types.Where(t => t.Name.Contains("Blur") || t.Name.Contains("Pixelate") || t.Name.Contains("Border") || t.Name.Contains("DrawImage"))).Distinct())
        {
            ImageEffectBase effect = (ImageEffectBase)Activator.CreateInstance(t)!;
            Dictionary<string, object?> values = Dialog(effect, Alternate);
            SmartFilter f = SmartFilterFactory.CreateLibrary(effect.Name, t, values, 2);
            sb.Append($"smart {f.Name}|{f.Key}|{f.Recipe!.Kind}|{f.Recipe.Id}|{string.Join(",", f.Recipe.Library!.Select(v => $"{v.Key}={v.Value}"))}\n");
            Dictionary<string, object?> defaults = Dialog(effect, Default);
            SmartFilter d = SmartFilterFactory.CreateLibrary(effect.Name, t, defaults, 0);
            sb.Append($"smart {d.Name}|{d.Key}|{d.Recipe!.Kind}|{d.Recipe.Id}|{string.Join(",", d.Recipe.Library!.Select(v => $"{v.Key}={v.Value}"))}\n");
        }
        Type first = types.First(t => ((ImageEffectBase)Activator.CreateInstance(t)!).Parameters.Count > 1);
        foreach ((string label, SmartFilterRecipe recipe) in new (string, SmartFilterRecipe)[]
                 {
                     ("known", new SmartFilterRecipe { Kind = "library", Id = first.FullName!, Library = new() { ["x"] = "d:1.5" } }),
                     ("noValues", new SmartFilterRecipe { Kind = "library", Id = first.FullName! }),
                     ("unknownType", new SmartFilterRecipe { Kind = "library", Id = "ShareX.ImageEditor.Core.ImageEffects.Nothing" }),
                     ("badNumber", new SmartFilterRecipe { Kind = "library", Id = first.FullName!, Library = new() { ["x"] = "d:abc" } }),
                     ("badEnum", new SmartFilterRecipe { Kind = "library", Id = first.FullName!, Library = new() { ["x"] = "e:Nope.Type|Value" } }),
                     ("short", new SmartFilterRecipe { Kind = "library", Id = first.FullName!, Library = new() { ["x"] = "d" } }),
                     ("unicode", new SmartFilterRecipe { Kind = "library", Id = first.FullName!, Library = new() { ["x"] = "d\U0001F4A5" } }),
                     ("enumNoPipe", new SmartFilterRecipe { Kind = "library", Id = first.FullName!, Library = new() { ["x"] = "e:NoPipe" } }),
                     ("decimalNaN", new SmartFilterRecipe { Kind = "library", Id = first.FullName!, Library = new() { ["x"] = "m:NaN" } }),
                     ("decimalExponent", new SmartFilterRecipe { Kind = "library", Id = first.FullName!, Library = new() { ["x"] = "m:1e2" } }),
                     ("decimalGrouped", new SmartFilterRecipe { Kind = "library", Id = first.FullName!, Library = new() { ["x"] = "m:1,234.5" } }),
                     ("decimalHuge", new SmartFilterRecipe { Kind = "library", Id = first.FullName!, Library = new() { ["x"] = "m:99999999999999999999999999999" } }),
                     ("decimalSpaces", new SmartFilterRecipe { Kind = "library", Id = first.FullName!, Library = new() { ["x"] = "m: -12.5 " } }),
                     ("colorBad", new SmartFilterRecipe { Kind = "library", Id = first.FullName!, Library = new() { ["x"] = "c:XYZ" } }),
                     ("intBad", new SmartFilterRecipe { Kind = "library", Id = first.FullName!, Library = new() { ["x"] = "i:1.5" } }),
                     ("unicodeDigits", new SmartFilterRecipe { Kind = "library", Id = first.FullName!, Library = new() { ["x"] = "d\U0001F4A51.5" } }),
                     ("unicodeString", new SmartFilterRecipe { Kind = "library", Id = first.FullName!, Library = new() { ["x"] = "s\U0001F4A5abc" } }),
                     ("decimalTrailingSign", new SmartFilterRecipe { Kind = "library", Id = first.FullName!, Library = new() { ["x"] = "m:1-" } }),
                     ("decimalSpacedSign", new SmartFilterRecipe { Kind = "library", Id = first.FullName!, Library = new() { ["x"] = "m:1 -" } }),
                     ("decimalRoundsOver", new SmartFilterRecipe { Kind = "library", Id = first.FullName!, Library = new() { ["x"] = "m:79228162514264337593543950335.5" } }),
                     ("decimalRoundsUnder", new SmartFilterRecipe { Kind = "library", Id = first.FullName!, Library = new() { ["x"] = "m:79228162514264337593543950335.4" } }),
                 })
        {
            SmartFilter? r = SmartFilterFactory.Restore("Name", "Key", false, recipe);
            sb.Append($"restore {label}: {(r == null ? "-" : $"{r.Name}|{r.Key}|{r.Enabled}")}\n");
        }
        File.WriteAllText(Path.Combine(output, "library.txt"), sb.ToString().ReplaceLineEndings("\n"));
    }
}
