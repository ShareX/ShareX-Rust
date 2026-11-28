// Parity cases for fill, frame and smart object layers, layer styles and adjustment settings (PE-01 part 3).
using System.Text;
using ShareX.PhotoEditor.Core;
using ShareX.PhotoEditor.Imaging;
using SkiaSharp;
using static Fixtures;

static class Part3
{
    const int S = 32;

    static PhotoDocument Doc32(params Layer[] layers)
    {
        PhotoDocument doc = new(S, S, 72, createBackground: false) { Title = "Test" };
        foreach (Layer l in layers) doc.Root.Add(l);
        return doc;
    }

    static void AddSized(PixelWriter w, string name, int size, params Layer[] layers)
    {
        using PhotoDocument doc = new(size, size, 72, createBackground: false) { Title = "Test" };
        foreach (Layer l in layers) doc.Root.Add(l);
        using SKBitmap flat = Compositor.Flatten(doc);
        w.Add(name, flat);
    }

    static void AddWH(PixelWriter w, string name, int width, int height, params Layer[] layers)
    {
        using PhotoDocument doc = new(width, height, 72, createBackground: false) { Title = "Test" };
        foreach (Layer l in layers) doc.Root.Add(l);
        using SKBitmap flat = Compositor.Flatten(doc);
        w.Add(name, flat);
    }

    static void Add(PixelWriter w, string name, params Layer[] layers)
    {
        using PhotoDocument doc = Doc32(layers);
        using SKBitmap flat = Compositor.Flatten(doc);
        w.Add(name, flat);
    }

    public static GradientDefinition Gradient(GradientType type, bool reverse, float angle)
    {
        GradientDefinition g = new() { Name = "Test", Type = type, Reverse = reverse, Angle = angle };
        g.Stops.Add(new GradientStop(0, new SKColor(255, 0, 0)));
        g.Stops.Add(new GradientStop(0.4f, new SKColor(0, 200, 50, 128)));
        g.Stops.Add(new GradientStop(1, new SKColor(20, 40, 255)));
        return g;
    }

    public static void RenderCases(PixelWriter w)
    {
        Add(w, "fill/solid", new FillLayer("Fill") { Color = new SKColor(40, 90, 200, 180) });
        foreach (GradientType type in Enum.GetValues<GradientType>())
        {
            foreach (bool reverse in new[] { false, true })
            {
                Add(w, $"fill/{type}/{reverse}", new FillLayer("Fill") { FillKind = FillKind.Gradient, Gradient = Gradient(type, reverse, 30) });
            }
        }
        {
            PixelSurface tile = Surface(2, 6, 5);
            Add(w, "fill/pattern", new FillLayer("Fill") { FillKind = FillKind.Pattern, Pattern = new PatternDefinition("Tile", tile.Bitmap), PatternScale = 1 });
            Add(w, "fill/pattern_scaled", new FillLayer("Fill") { FillKind = FillKind.Pattern, Pattern = new PatternDefinition("Tile", tile.Bitmap), PatternScale = 2 });
            Add(w, "fill/pattern_missing", new FillLayer("Fill") { FillKind = FillKind.Pattern });
            Add(w, "fill/pattern_half", new FillLayer("Fill") { FillKind = FillKind.Pattern, Pattern = new PatternDefinition("Tile", tile.Bitmap), PatternScale = 0.5f });
            Add(w, "fill/pattern_odd", new FillLayer("Fill") { FillKind = FillKind.Pattern, Pattern = new PatternDefinition("Tile", tile.Bitmap), PatternScale = 0.75f });
        }
        {
            GradientDefinition hard = new() { Name = "Hard", Type = GradientType.Angle };
            hard.Stops.Add(new GradientStop(0, new SKColor(255, 0, 0)));
            hard.Stops.Add(new GradientStop(0, new SKColor(0, 0, 255)));
            hard.Stops.Add(new GradientStop(1, new SKColor(0, 255, 0)));
            AddSized(w, "fill/Angle/hard_stop", 31, new FillLayer("Fill") { FillKind = FillKind.Gradient, Gradient = hard });
            GradientDefinition turned = hard.Clone();
            turned.Angle = 45;
            AddSized(w, "fill/Angle/hard_stop_45", 64, new FillLayer("Fill") { FillKind = FillKind.Gradient, Gradient = turned });
        }
        {
            PixelSurface tile = Surface(2, 6, 5);
            Add(w, "fill/pattern_tiny", new FillLayer("Fill") { FillKind = FillKind.Pattern, Pattern = new PatternDefinition("Tile", tile.Bitmap), PatternScale = 0.01f });
            PixelSurface stripe = Surface(1, 3, 2);
            Add(w, "fill/pattern_stripe_half", new FillLayer("Fill") { FillKind = FillKind.Pattern, Pattern = new PatternDefinition("Stripe", stripe.Bitmap), PatternScale = 0.5f });
            Add(w, "fill/pattern_zero", new FillLayer("Fill") { FillKind = FillKind.Pattern, Pattern = new PatternDefinition("Tile", tile.Bitmap), PatternScale = 0 });
            PixelSurface big = Surface(2, 12, 12);
            AddWH(w, "fill/pattern_wide", 600, 2, new FillLayer("Fill") { FillKind = FillKind.Pattern, Pattern = new PatternDefinition("Tile", big.Bitmap), PatternScale = 0.5f });
            Add(w, "fill/pattern_column", new FillLayer("Fill") { FillKind = FillKind.Pattern, Pattern = new PatternDefinition("Column", Surface(2, 1, 5).Bitmap), PatternScale = 0.01f });
            Add(w, "fill/pattern_row", new FillLayer("Fill") { FillKind = FillKind.Pattern, Pattern = new PatternDefinition("Row", Row(2, 5).Bitmap), PatternScale = 0.01f });
        }
        foreach (bool ellipse in new[] { false, true })
        {
            FrameLayer frame = new("Frame", new SKRect(4, 5, 27, 24), ellipse) { StrokeColor = new SKColor(200, 30, 30), StrokeWidth = 2 };
            frame.PlaceContent(Surface(1, 12, 9));
            Add(w, $"frame/{(ellipse ? "ellipse" : "rect")}", new RasterLayer("Base", Surface(0, S, S)), frame);
        }
        Add(w, "frame/empty", new FrameLayer("Frame", new SKRect(4, 5, 27, 24), false) { StrokeColor = SKColors.Black, StrokeWidth = 1.5f });
        {
            FrameLayer native = new("Frame", new SKRect(4, 5, 16, 14), false);
            native.PlaceContent(Surface(1, 12, 9));
            Add(w, "frame/native", native);
            FrameLayer moved = new("Frame", new SKRect(4, 5, 16, 14), false);
            moved.PlaceContent(Surface(1, 12, 9));
            moved.Translate(1.25f, 0.5f);
            Add(w, "frame/native_fractional", moved);
        }
        {
            SmartObjectLayer smart = new("Smart", Surface(1, 16, 12)) { Transform = SKMatrix.CreateTranslation(5, 7) };
            Add(w, "smart/translate", smart);
            SmartObjectLayer turned = new("Smart", Surface(1, 16, 12)) { Transform = SKMatrix.CreateScale(1.5f, 1.25f).PostConcat(SKMatrix.CreateRotationDegrees(20)).PostConcat(SKMatrix.CreateTranslation(9, 2)) };
            Add(w, "smart/rotate_scale", turned);
            Add(w, "smart/fractional_move", new SmartObjectLayer("Smart", Surface(1, 16, 12)) { Transform = SKMatrix.CreateTranslation(5.25f, 7.5f) });
            Add(w, "smart/perspective", new SmartObjectLayer("Smart", Surface(1, 16, 12)) { Transform = new SKMatrix(1.1f, 0.2f, 3, 0.05f, 0.9f, 4, 0.004f, 0.002f, 1) });
            Add(w, "smart/horizon", new SmartObjectLayer("Smart", Surface(1, 16, 12)) { Transform = new SKMatrix(1, 0, 0, 0, 1, 0, -0.125f, 0, 1) });
        }

        var styles = new (string, Action<LayerStyle>)[]
        {
            ("drop_shadow", s => s.DropShadow = true),
            ("drop_shadow_angle", s => { s.DropShadow = true; s.ShadowAngle = 45; s.ShadowDistance = 3; s.ShadowSize = 2; s.ShadowColor = new SKColor(0, 0, 120); }),
            ("stroke_outside", s => s.Stroke = true),
            ("stroke_inside", s => { s.Stroke = true; s.StrokePosition = StrokePosition.Inside; s.StrokeSize = 2; s.StrokeColor = new SKColor(255, 0, 0); }),
            ("stroke_center", s => { s.Stroke = true; s.StrokePosition = StrokePosition.Center; s.StrokeSize = 3; s.StrokeOpacity = 0.6f; }),
            ("outer_glow", s => { s.OuterGlow = true; s.GlowSize = 4; }),
            ("color_overlay", s => { s.ColorOverlay = true; s.OverlayOpacity = 0.7f; }),
            ("inner_shadow", s => s.InnerShadow = true),
            ("shadow_half_pixel", s => { s.DropShadow = true; s.ShadowSize = 0; s.ShadowAngle = 180; s.ShadowDistance = 2.5f; s.ShadowOpacity = 1; }),
            ("all", s => { s.DropShadow = true; s.Stroke = true; s.OuterGlow = true; s.GlowSize = 3; s.ColorOverlay = true; s.OverlayOpacity = 0.3f; s.InnerShadow = true; s.InnerShadowDistance = 2; }),
        };
        foreach (var (name, set) in styles)
        {
            LayerStyle style = new();
            set(style);
            RasterLayer shape = new("Shape", Surface(2, 14, 12), new SKPointI(8, 9)) { Style = style, FillOpacity = 0.8f };
            Add(w, $"style/{name}", shape);
        }
        {
            LayerStyle style = new() { Stroke = true, DropShadow = true };
            Add(w, "style/on_base", new RasterLayer("Base", Surface(0, S, S)), new RasterLayer("Shape", Surface(2, 14, 12), new SKPointI(8, 9)) { Style = style, BlendMode = LayerBlendMode.Multiply, Opacity = 0.8f });
            // An inner shadow on a layer filling the document: the blur's halo outside the document moves in.
            Add(w, "style/inner_shadow_edge", new RasterLayer("Full", Surface(2, S, S)) { Style = new LayerStyle { InnerShadow = true, InnerShadowSize = 4, InnerShadowDistance = 1 } });
            LayerStyle none = new();
            Add(w, "style/none", new RasterLayer("Shape", Surface(2, 14, 12), new SKPointI(8, 9)) { Style = none, FillOpacity = 0.5f });
        }
    }

    public static string AdjustmentCases()
    {
        StringBuilder sb = new();
        foreach (AdjustmentKind kind in Enum.GetValues<AdjustmentKind>())
        {
            AdjustmentSettings s = new(kind);
            sb.Append($"## {kind}\nname={AdjustmentSettings.GetName(kind)} color=#{ColorMath.ToHex(s.Color, true)}\n");
            sb.Append($"values={string.Join(",", s.Values.Select(v => $"{v.Key}={F(v.Value)}"))}\n");
            sb.Append($"curves={string.Join("|", s.Curves.Select(c => c == null ? "-" : string.Join(" ", c.Select(p => $"{F(p.X)},{F(p.Y)}"))))}\n");
        }
        sb.Append("## gradients\n");
        foreach (GradientDefinition g in GradientDefinition.CreatePresets(new SKColor(10, 20, 30), new SKColor(250, 240, 230)))
        {
            sb.Append($"{g.Name} display={g.DisplayName} dynamic={Dump.B(g.IsDynamic)} lut={Hash(g.BuildLut().SelectMany(BitConverter.GetBytes).ToArray())}");
            sb.Append($" samples={string.Join(" ", new[] { 0f, 0.1f, 0.33f, 0.5f, 0.99f, 1f }.Select(t => ColorMath.ToHex(g.Sample(t), true)))}\n");
        }
        GradientDefinition r = Gradient(GradientType.Linear, true, 30);
        sb.Append($"reverse samples={string.Join(" ", new[] { 0f, 0.25f, 0.6f, 1f }.Select(t => ColorMath.ToHex(r.Sample(t), true)))}\n");
        GradientDefinition resolved = GradientDefinition.CreateDefault(SKColors.Red, SKColors.Blue, GradientDefinition.ForegroundToTransparent).ResolveColors(new SKColor(1, 2, 3), new SKColor(4, 5, 6));
        sb.Append($"resolved={string.Join(" ", resolved.Stops.Select(st => $"{F(st.Position)}:{ColorMath.ToHex(st.Color, true)}"))}\n");
        return sb.ToString();
    }
}
