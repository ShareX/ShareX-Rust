// Runs one C# Image Editor effect on a PNG and writes the result, as the reference for the Rust port.
// Usage: EffectRef list | EffectRef random <seed> | EffectRef expand <text> | EffectRef <effect id> <in.png> <out.png> [key=value ...]
using System.Globalization;
using System.Reflection;
using ShareX.ImageEditor.Core.ImageEffects;
using ShareX.ImageEditor.Core.ImageEffects.Parameters;
using SkiaSharp;

static class Program
{
    static IEnumerable<ImageEffectBase> All() => typeof(ImageEffectBase).Assembly.GetTypes()
        .Where(t => !t.IsAbstract && typeof(ImageEffectBase).IsAssignableFrom(t) && t.GetConstructor(Type.EmptyTypes) != null)
        .Select(t => (ImageEffectBase)Activator.CreateInstance(t)!);

    static int Main(string[] args)
    {
        CultureInfo.DefaultThreadCurrentCulture = CultureInfo.InvariantCulture;
        CultureInfo.CurrentCulture = CultureInfo.InvariantCulture;
        if (args[0] == "list")
        {
            foreach (var e in All().OrderBy(e => e.Category).ThenBy(e => e.Name, StringComparer.OrdinalIgnoreCase))
            {
                Console.WriteLine($"{e.Category}\t{e.Id}\t{e.Name}\t{e.ExecutionMode}\t{e.IconKey}\t{e.Parameters.Count}\t{e.Description}");
            }
            return 0;
        }
        if (args[0] == "expand")
        {
            // Environment.ExpandEnvironmentVariables, for the Drawings effects' path and text variables.
            Console.WriteLine(Environment.ExpandEnvironmentVariables(args[1]));
            return 0;
        }
        if (args[0] == "random")
        {
            var r = new Random(int.Parse(args[1]));
            Console.WriteLine($"{r.Next()} {r.Next()} {r.Next()} {r.Next(100)} {r.NextDouble():R} {r.NextSingle():R} {r.Next(-5, 5)}");
            return 0;
        }
        var effect = All().First(e => e.Id == args[0]);
        var values = args.Skip(3).Select(a => a.Split('=', 2)).ToDictionary(a => a[0], a => a[1]);
        foreach (var p in effect.Parameters)
        {
            object? v = p switch
            {
                SliderEffectParameter s => values.TryGetValue(p.Key, out var x) ? double.Parse(x) : s.DefaultValue,
                CheckboxEffectParameter c => values.TryGetValue(p.Key, out var x) ? bool.Parse(x) : c.DefaultValue,
                EnumEffectParameter en => en.Options[values.TryGetValue(p.Key, out var x) ? int.Parse(x) : en.DefaultIndex].Value,
                ColorEffectParameter c => values.TryGetValue(p.Key, out var x) ? SKColor.Parse(x) : c.DefaultValue,
                NumericEffectParameter n => values.TryGetValue(p.Key, out var x) ? decimal.Parse(x) : n.DefaultValue,
                TextEffectParameter t => values.TryGetValue(p.Key, out var x) ? x : t.DefaultValue,
                FilePathEffectParameter f => values.TryGetValue(p.Key, out var x) ? x : f.DefaultValue,
                _ => null,
            };
            p.Apply(effect, v);
        }
        using var src = SKBitmap.Decode(args[1]);
        using var bgra = src.Copy(SKColorType.Bgra8888);
        // STRAIGHT=1: hand the effect an unpremultiplied bitmap, as the Photo editor's smart filters do
        // (SmartFilterFactory.ToUnpremul).
        using var input = Environment.GetEnvironmentVariable("STRAIGHT") == "1" ? ToUnpremul(bgra) : bgra.Copy();
        using var outBmp = effect.Apply(input, new ImageEffectContext(false));
        using var img = SKImage.FromBitmap(outBmp);
        using var data = img.Encode(SKEncodedImageFormat.Png, 100);
        File.WriteAllBytes(args[2], data.ToArray());
        return 0;
    }

    static SKBitmap ToUnpremul(SKBitmap source)
    {
        SKBitmap result = new(new SKImageInfo(source.Width, source.Height, SKColorType.Bgra8888, SKAlphaType.Unpremul));
        using SKPixmap pixmap = source.PeekPixels();
        pixmap.ReadPixels(result.Info, result.GetPixels(), result.RowBytes);
        return result;
    }
}
