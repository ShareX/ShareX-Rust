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
        if (args[0] == "fillscene")
        {
            // Solid colour path fills and antialiased clips, as `sharex_render::sk_canvas` draws them: the scene its
            // parity test (`crates/sharex-render/tests/sk_canvas_parity.rs`) draws, written as premultiplied RGBA.
            File.WriteAllBytes(args[1], FillScene.Draw(args.Length > 2 && args[2] == "unpremul"));
            return 0;
        }
        if (args[0] == "hairscene")
        {
            // Hairline strokes (width 0, and antialiased ones up to a pixel wide), as `sharex_render::sk_canvas` draws
            // them: the scene its parity test (`crates/sharex-render/tests/sk_canvas_parity.rs`) draws.
            File.WriteAllBytes(args[1], HairScene.Draw());
            return 0;
        }
        if (args[0] == "pixels")
        {
            // The colours an effect reads from the input (`SKBitmap.Pixels` of the decoded, premultiplied bitmap), at
            // the given x,y points: to tell the input's premultiplied round trip apart from an effect's own difference.
            using var decoded = SKBitmap.Decode(args[1]);
            using var copy = decoded.Copy(SKColorType.Bgra8888);
            var px = copy.Pixels;
            foreach (var xy in args.Skip(2))
            {
                var p = xy.Split(',').Select(int.Parse).ToArray();
                var c = px[p[1] * copy.Width + p[0]];
                Console.WriteLine($"{xy} {c.Red} {c.Green} {c.Blue} {c.Alpha} {copy.AlphaType}");
            }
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

    static class FillScene
    {
        const int W = 160, H = 120;
        static uint state = 12345;

        static uint Next() { state = state * 1664525u + 1013904223u; return state >> 8; }
        static float Coord(int range) => (Next() % (uint)(range * 4 + 80)) / 4f - 10f;

        static void Shape(SKCanvas canvas, int i)
        {
            uint kind = Next() % 4;
            byte[] alphas = [255, 255, 128, 40, 200];
            byte a = alphas[Next() % 5];
            byte r = (byte)(Next() % 256), g = (byte)(Next() % 256), b = (byte)(Next() % 256);
            SKColor color = i % 7 == 3 ? new SKColor(0, 0, 0, 255) : new SKColor(r, g, b, a);
            bool aa = Next() % 5 != 0;
            bool evenOdd = Next() % 3 == 0;
            using var path = new SKPath();
            if (kind == 0)
            {
                uint n = 3 + Next() % 4;
                path.MoveTo(Coord(W), Coord(H));
                for (uint k = 1; k < n; k++) path.LineTo(Coord(W), Coord(H));
                path.Close();
            }
            else if (kind == 1)
            {
                float cx = Coord(W), cy = Coord(H);
                path.AddCircle(cx, cy, (Next() % 80 + 1) / 4f);
            }
            else
            {
                float l = Coord(W), t = Coord(H);
                float w = (Next() % 240 + 4) / 4f, h = (Next() % 160 + 4) / 4f;
                var rect = new SKRect(l, t, l + w, t + h);
                if (kind == 2)
                {
                    float rx = (Next() % 40) / 4f, ry = (Next() % 40) / 4f;
                    path.AddRoundRect(rect, rx, ry);
                }
                else
                {
                    path.AddOval(rect);
                }
            }
            path.FillType = evenOdd ? SKPathFillType.EvenOdd : SKPathFillType.Winding;
            using var paint = new SKPaint { Color = color, IsAntialias = aa, Style = SKPaintStyle.Fill };
            canvas.DrawPath(path, paint);
        }

        public static byte[] Draw(bool unpremul)
        {
            state = 12345;
            using var bitmap = new SKBitmap(new SKImageInfo(W, H, SKColorType.Bgra8888, unpremul ? SKAlphaType.Unpremul : SKAlphaType.Premul));
            using (var canvas = new SKCanvas(bitmap))
            {
                canvas.Clear(SKColors.Transparent);
                using (var bg = new SKPath())
                {
                    bg.AddRect(new SKRect(0, 0, W, H));
                    using var paint = new SKPaint { Color = new SKColor(20, 40, 60, 160), IsAntialias = true };
                    canvas.DrawPath(bg, paint);
                }
                int i = 0;
                for (int k = 0; k < 40; k++) Shape(canvas, i++);
                canvas.Save();
                using (var clip = new SKPath())
                {
                    clip.AddRoundRect(new SKRect(20, 15, W - 20, H - 15), 18, 18);
                    canvas.ClipPath(clip, SKClipOperation.Intersect, true);
                }
                for (int k = 0; k < 20; k++) Shape(canvas, i++);
                using (var clip = new SKPath())
                {
                    clip.AddCircle(W / 2f, H / 2f, 45);
                    canvas.ClipPath(clip, SKClipOperation.Intersect, true);
                }
                for (int k = 0; k < 15; k++) Shape(canvas, i++);
                canvas.Restore();
                for (int k = 0; k < 10; k++) Shape(canvas, i++);
                // A whole-pixel rectangle clip, then a circle within it, with a translucent rectangle that crosses it.
                canvas.Save();
                using (var clip = new SKPath())
                {
                    clip.AddRect(new SKRect(12, 8, W - 12, H - 8));
                    canvas.ClipPath(clip, SKClipOperation.Intersect, true);
                }
                for (int k = 0; k < 10; k++) Shape(canvas, i++);
                using (var clip = new SKPath())
                {
                    clip.AddCircle(W / 2f, H / 2f, 50);
                    canvas.ClipPath(clip, SKClipOperation.Intersect, true);
                }
                using (var cross = new SKPath())
                {
                    cross.AddRect(new SKRect(30.5f, 0, 200, 200));
                    using var paint = new SKPaint { Color = new SKColor(200, 100, 50, 128), IsAntialias = true };
                    canvas.DrawPath(cross, paint);
                }
                for (int k = 0; k < 12; k++) Shape(canvas, i++);
                canvas.Restore();
            }
            byte[] bgra = bitmap.Bytes;
            byte[] rgba = new byte[bgra.Length];
            for (int p = 0; p < bgra.Length; p += 4)
            {
                rgba[p] = bgra[p + 2];
                rgba[p + 1] = bgra[p + 1];
                rgba[p + 2] = bgra[p];
                rgba[p + 3] = bgra[p + 3];
            }
            return rgba;
        }
    }

    static class HairScene
    {
        const int W = 160, H = 120;
        static uint state = 777;

        static uint Next() { state = state * 1664525u + 1013904223u; return state >> 8; }
        // Eighths of a pixel, from 10 pixels before the canvas to 10 past it.
        static float Coord(int range) => (Next() % (uint)(range * 8 + 160)) / 8f - 10f;

        static void Shape(SKCanvas canvas, int i)
        {
            uint kind = Next() % 7;
            byte[] alphas = [255, 255, 128, 40, 200];
            byte a = alphas[Next() % 5];
            byte r = (byte)(Next() % 256), g = (byte)(Next() % 256), b = (byte)(Next() % 256);
            SKColor color = i % 7 == 3 ? new SKColor(0, 0, 0, 255) : new SKColor(r, g, b, a);
            bool aa = Next() % 4 != 0;
            float[] widths = [0, 0, 0.5f, 1];
            float width = widths[Next() % 4];
            if (!aa) width = 0;
            SKStrokeCap[] caps = [SKStrokeCap.Butt, SKStrokeCap.Square, SKStrokeCap.Round];
            SKStrokeCap cap = caps[Next() % 3];
            using var path = new SKPath();
            switch (kind)
            {
                case 0:
                    path.MoveTo(Coord(W), Coord(H));
                    path.LineTo(Coord(W), Coord(H));
                    break;
                case 1:
                {
                    uint n = 2 + Next() % 4;
                    path.MoveTo(Coord(W), Coord(H));
                    for (uint k = 1; k < n; k++) path.LineTo(Coord(W), Coord(H));
                    if (Next() % 2 == 0) path.Close();
                    break;
                }
                case 2:
                {
                    path.MoveTo(Coord(W), Coord(H));
                    float cx = Coord(W), cy = Coord(H);
                    path.QuadTo(cx, cy, Coord(W), Coord(H));
                    break;
                }
                case 3:
                {
                    path.MoveTo(Coord(W), Coord(H));
                    float x1 = Coord(W), y1 = Coord(H), x2 = Coord(W), y2 = Coord(H);
                    path.CubicTo(x1, y1, x2, y2, Coord(W), Coord(H));
                    break;
                }
                case 4:
                {
                    float cx = Coord(W), cy = Coord(H);
                    path.AddCircle(cx, cy, (Next() % 160 + 1) / 8f);
                    break;
                }
                case 5:
                {
                    float l = Coord(W), t = Coord(H);
                    float w = (Next() % 480 + 8) / 8f, h = (Next() % 320 + 8) / 8f;
                    float rx = (Next() % 80) / 8f, ry = (Next() % 80) / 8f;
                    path.AddRoundRect(new SKRect(l, t, l + w, t + h), rx, ry);
                    break;
                }
                default:
                {
                    // A dot, or a line along a row or a column.
                    float x = Coord(W), y = Coord(H);
                    path.MoveTo(x, y);
                    uint v = Next() % 4;
                    float len = (Next() % 240 + 1) / 8f;
                    if (v == 0) path.LineTo(x, y);
                    else if (v == 1) path.Close();
                    else if (v == 2) path.LineTo(x + len, y);
                    else path.LineTo(x, y + len);
                    break;
                }
            }
            using var paint = new SKPaint { Color = color, IsAntialias = aa, Style = SKPaintStyle.Stroke, StrokeWidth = width, StrokeCap = cap };
            canvas.DrawPath(path, paint);
        }

        public static byte[] Draw()
        {
            state = 777;
            using var bitmap = new SKBitmap(new SKImageInfo(W, H, SKColorType.Bgra8888, SKAlphaType.Premul));
            using (var canvas = new SKCanvas(bitmap))
            {
                canvas.Clear(SKColors.Transparent);
                using (var bg = new SKPath())
                {
                    bg.AddRect(new SKRect(0, 0, W, H / 2));
                    using var paint = new SKPaint { Color = new SKColor(20, 40, 60, 160), IsAntialias = true };
                    canvas.DrawPath(bg, paint);
                }
                int i = 0;
                for (int k = 0; k < 80; k++) Shape(canvas, i++);
                canvas.Save();
                using (var clip = new SKPath())
                {
                    clip.AddRoundRect(new SKRect(20, 15, W - 20, H - 15), 18, 18);
                    canvas.ClipPath(clip, SKClipOperation.Intersect, true);
                }
                for (int k = 0; k < 30; k++) Shape(canvas, i++);
                using (var clip = new SKPath())
                {
                    clip.AddCircle(W / 2f, H / 2f, 45);
                    canvas.ClipPath(clip, SKClipOperation.Intersect, true);
                }
                for (int k = 0; k < 20; k++) Shape(canvas, i++);
                canvas.Restore();
                canvas.Save();
                using (var clip = new SKPath())
                {
                    clip.AddRect(new SKRect(12, 8, W - 12, H - 8));
                    canvas.ClipPath(clip, SKClipOperation.Intersect, true);
                }
                for (int k = 0; k < 30; k++) Shape(canvas, i++);
                canvas.Restore();
            }
            byte[] bgra = bitmap.Bytes;
            byte[] rgba = new byte[bgra.Length];
            for (int p = 0; p < bgra.Length; p += 4)
            {
                rgba[p] = bgra[p + 2];
                rgba[p + 1] = bgra[p + 1];
                rgba[p + 2] = bgra[p];
                rgba[p + 3] = bgra[p + 3];
            }
            return rgba;
        }
    }

    static SKBitmap ToUnpremul(SKBitmap source)
    {
        SKBitmap result = new(new SKImageInfo(source.Width, source.Height, SKColorType.Bgra8888, SKAlphaType.Unpremul));
        using SKPixmap pixmap = source.PeekPixels();
        pixmap.ReadPixels(result.Info, result.GetPixels(), result.RowBytes);
        return result;
    }
}
