using System.Globalization;
using System.Text;
using System.Text.Json.Nodes;
using ShareX.PixelEditor.Core;
using SkiaSharp;
using static PixelEditorRef.Golden;

namespace PixelEditorRef;

/// <summary>PE-04 part 3: the rasterizers, selection shapes, the painter and the image effects.</summary>
public static class DrawScenarios
{
    /// <summary>Plotted points in order, as "x,y x,y ...".</summary>
    private static string Points(Action<Action<int, int>> draw)
    {
        StringBuilder text = new();
        draw((x, y) =>
        {
            if (text.Length > 0) text.Append(' ');
            text.Append(CultureInfo.InvariantCulture, $"{x},{y}");
        });
        return text.ToString();
    }

    private static string Region(bool[] region) => new(region.Select(v => v ? '1' : '0').ToArray());

    public static Golden RasterChecks()
    {
        Golden g = new("raster");
        Rng rng = new(8);

        JsonArray lines = [];
        int[][] ends = [[0, 0, 0, 0], [0, 0, 7, 3], [7, 3, 0, 0], [2, 9, 2, -4], [-3, 1, 5, 1], [0, 0, 5, 5], [6, 1, 1, 8], [0, 0, 3, 11]];
        foreach (int[] e in ends) lines.Add(Points(p => Raster.Line(e[0], e[1], e[2], e[3], p)));
        for (int i = 0; i < 20; i++)
        {
            int x0 = rng.Int(41) - 20, y0 = rng.Int(41) - 20, x1 = rng.Int(41) - 20, y1 = rng.Int(41) - 20;
            lines.Add(Points(p => Raster.Line(x0, y0, x1, y1, p)));
        }
        g.Add("line", lines);
        g.Add("line_points", new JsonArray([.. Raster.LinePoints(1, 2, 6, -1).Select(p => (JsonNode)$"{p.X},{p.Y}")]));

        JsonArray rects = [], ellipses = [];
        for (int w = 0; w < 9; w++)
        {
            for (int h = 0; h < 9; h += w % 2 == 0 ? 1 : 2)
            {
                foreach (bool filled in new[] { false, true })
                {
                    rects.Add(Points(p => Raster.Rect(1 + w, 2 + h, 1, 2, filled, p)));
                    ellipses.Add(Points(p => Raster.Ellipse(3, 1, 3 + w, 1 + h, filled, p)));
                }
            }
        }
        ellipses.Add(Points(p => Raster.Ellipse(20, 15, 0, 0, false, p)));
        ellipses.Add(Points(p => Raster.Ellipse(0, 0, 31, 6, true, p)));
        g.Add("rect", rects);
        g.Add("ellipse", ellipses);

        SKPointI[][] polygons =
        [
            [],
            [new(2, 3)],
            [new(1, 1), new(6, 4)],
            [new(0, 0), new(9, 2), new(3, 8)],
            [new(0, 0), new(10, 0), new(10, 10), new(5, 4), new(0, 10)],
            [new(5, 0), new(7, 4), new(11, 4), new(8, 7), new(9, 11), new(5, 9), new(1, 11), new(2, 7), new(-1, 4), new(3, 4)],
            [new(0, 0), new(8, 8), new(8, 0), new(0, 8)],
        ];
        g.Add("fill_polygon", new JsonArray([.. polygons.Select(poly => (JsonNode)Points(p => Raster.FillPolygon(poly, p)))]));

        PixelBuffer image = new(16, 12);
        uint[] colors = [0xFF102030, 0xFF112131, 0xFF405060, 0x00000000, 0x80102030];
        for (int y = 0; y < 12; y++)
            for (int x = 0; x < 16; x++)
                image[x, y] = colors[(x / 3 + y / 4 + (x * y) % 3) % colors.Length];
        image[5, 5] = 0x00FFFFFF;
        bool[] clip = new bool[16 * 12];
        for (int i = 0; i < clip.Length; i++) clip[i] = i % 16 < 11;
        JsonArray flood = [];
        foreach ((int x, int y) in new[] { (0, 0), (5, 5), (9, 3), (15, 11), (-1, 0) })
            foreach (int tolerance in new[] { 0, 4, 60 })
                foreach (bool contiguous in new[] { true, false })
                    foreach (bool diagonal in new[] { false, true })
                    {
                        flood.Add(Region(Raster.FloodRegion(image, x, y, tolerance, contiguous, diagonal)));
                        flood.Add(Region(Raster.FloodRegion(image, x, y, tolerance, contiguous, diagonal, clip)));
                    }
        g.Add("flood_region", flood);

        JsonArray tips = [];
        foreach (int size in new[] { -2, 1, 2, 3, 4, 5, 6, 7, 8, 9, 16 })
            foreach (bool round in new[] { false, true })
                tips.Add(new JsonArray([.. Raster.BrushTip(size, round).Select(p => (JsonNode)$"{p.X},{p.Y}")]));
        g.Add("brush_tip", tips);
        g.Add("brush_tip_clamped", new JsonArray(Raster.BrushTip(300, false).Length, Raster.BrushTip(300, true).Length));

        JsonArray bayer = [];
        for (int y = -2; y < 10; y++)
            for (int x = -2; x < 10; x++)
                bayer.Add($"{F(Raster.BayerThreshold(x, y, false))} {F(Raster.BayerThreshold(x, y, true))}");
        g.Add("bayer_threshold", bayer);

        g.Add("selection_ellipse", new JsonArray(
            Mask(SelectionMask.FromEllipse(14, 10, new SKRectI(1, 1, 12, 9))),
            Mask(SelectionMask.FromEllipse(14, 10, new SKRectI(-4, -3, 6, 5))),
            Mask(SelectionMask.FromEllipse(14, 10, new SKRectI(3, 3, 3, 8))),
            Mask(SelectionMask.FromEllipse(14, 10, new SKRectI(5, 2, 6, 3)))));
        g.Add("selection_polygon", new JsonArray([.. polygons.Select(poly => Mask(SelectionMask.FromPolygon(14, 10, poly)))]));
        return g;
    }

    // ------------------------------------------------------------------ painter

    /// <summary>A painter on a copy of <paramref name="original"/>; returns the target, the dirty areas and the total.</summary>
    private static JsonObject Paint(PixelBuffer original, Action<Painter> setup, Action<Painter> draw)
    {
        PixelBuffer target = original.Clone();
        Painter painter = new(target, original);
        setup(painter);
        draw(painter);
        SKRectI dirty = painter.TakeDirty();
        return new JsonObject { ["pixels"] = Buffer(target), ["dirty"] = Rect(dirty), ["after_take"] = Rect(painter.TakeDirty()), ["total"] = Rect(painter.TotalDirty) };
    }

    public static Golden PainterChecks()
    {
        Golden g = new("painter");
        Rng rng = new(9);
        PixelBuffer original = rng.Buffer(12, 10);
        uint[] palette = [.. Palettes.Presets[1].Colors];
        // Some pixels of the original are palette colours, so the shading inks find them.
        for (int i = 0; i < 30; i++) original.Pixels[rng.Int(original.Pixels.Length)] = palette[rng.Int(palette.Length)] & (rng.Int(2) == 0 ? 0xFFFFFFFF : 0x80FFFFFF);
        g.Add("original", Buffer(original));

        JsonObject inks = [];
        foreach (Ink ink in Enum.GetValues<Ink>())
        {
            foreach (int opacity in new[] { 255, 128, 0 })
            {
                foreach (uint color in new[] { 0xFFC03020u, 0x80C03020u, 0x00000000u })
                {
                    inks[$"{ink}_{opacity}_{Hex(color)}"] = Paint(original, p =>
                    {
                        p.Ink = ink;
                        p.Opacity = opacity;
                        p.Color = color;
                        p.SecondaryColor = original[4, 4];
                        p.Tolerance = 30;
                        p.Palette = palette;
                    }, p => p.Rect(0, 0, 11, 9, true));
                }
            }
        }
        g.Add("inks", inks);
        g.Add("shade_without_palette", Paint(original, p => p.Ink = Ink.Lighten, p => p.Rect(0, 0, 11, 9, true)));

        JsonObject patterns = [];
        foreach (BrushPattern pattern in Enum.GetValues<BrushPattern>())
            patterns[pattern.ToString()] = Paint(original, p => p.Pattern = pattern, p => p.Rect(0, 0, 11, 9, true));
        g.Add("patterns", patterns);

        JsonObject symmetry = [];
        foreach (SymmetryMode mode in Enum.GetValues<SymmetryMode>())
            foreach ((int ax, int ay) in new[] { (12, 10), (11, 9), (5, 14) })
                symmetry[$"{mode}_{ax}_{ay}"] = Paint(original, p =>
                {
                    p.Symmetry = mode;
                    p.AxisX2 = ax;
                    p.AxisY2 = ay;
                    p.Tip = Raster.BrushTip(2, false);
                }, p => p.Line(1, 1, 4, 7));
        g.Add("symmetry", symmetry);

        g.Add("tiled", new JsonArray(
            Paint(original, p => { p.TiledX = true; p.Tip = Raster.BrushTip(4, true); }, p => p.Line(-3, 2, 14, 5)),
            Paint(original, p => { p.TiledY = true; p.Tip = Raster.BrushTip(4, true); }, p => p.Line(2, -3, 5, 12)),
            Paint(original, p => { p.TiledX = true; p.TiledY = true; }, p => p.Rect(-2, -2, 13, 11, false))));

        SelectionMask selection = SelectionMask.FromEllipse(12, 10, new SKRectI(2, 1, 10, 9));
        g.Add("clip", Paint(original, p => p.Clip = selection, p => p.Rect(0, 0, 11, 9, true)));
        uint[] snap = [.. Palettes.Presets[6].Colors];
        g.Add("snap_palette", new JsonArray(
            Paint(original, p => { p.SnapPalette = snap; p.Color = 0xFF7090A0; }, p => p.Rect(0, 0, 11, 9, true)),
            Paint(original, p => { p.SnapPalette = snap; p.Color = 0x60FFFFFF; p.Ink = Ink.Replace; }, p => p.Rect(0, 0, 5, 9, true)),
            Paint(original, p => { p.SnapPalette = snap; p.Ink = Ink.Erase; p.Opacity = 100; }, p => p.Rect(0, 0, 11, 9, true))));

        g.Add("shapes", new JsonArray(
            Paint(original, p => p.Tip = Raster.BrushTip(3, true), p => p.Line(0, 9, 11, 0)),
            Paint(original, p => p.Tip = Raster.BrushTip(3, false), p => p.Rect(2, 2, 9, 7, false)),
            Paint(original, p => p.Tip = Raster.BrushTip(3, false), p => p.Rect(2, 2, 9, 7, true)),
            Paint(original, p => p.Tip = Raster.BrushTip(2, false), p => p.Ellipse(1, 1, 10, 8, false)),
            Paint(original, p => p.Tip = Raster.BrushTip(2, false), p => p.Ellipse(1, 1, 10, 8, true)),
            Paint(original, p => p.Tip = Raster.BrushTip(2, false), p => p.Polygon([new(1, 1), new(10, 2), new(4, 8)], false)),
            Paint(original, p => p.Opacity = 200, p => p.Polygon([new(1, 1), new(10, 2), new(4, 8)], true)),
            Paint(original, p => p.Color = 0xFF00FF00, p => p.FillRegion(Raster.FloodRegion(original, 0, 0, 80, true, false))),
            Paint(original, _ => { }, p => p.Stamp(5, 5))));

        JsonArray gradients = [];
        foreach (bool radial in new[] { false, true })
            foreach (DitherMode dither in Enum.GetValues<DitherMode>())
            {
                gradients.Add(Paint(original, _ => { }, p => p.Gradient(1.5f, 2f, 10f, 7.25f, 0xFFFF0000, 0x400000FF, radial, dither)));
                gradients.Add(Paint(original, p => p.Ink = Ink.LockAlpha, p => p.Gradient(6f, 5f, 6f, 5f, 0xFF00FF00, 0xFF000000, radial, dither)));
            }
        bool[] half = new bool[120];
        for (int i = 0; i < 120; i++) half[i] = i % 12 < 6;
        gradients.Add(Paint(original, p => { p.Ink = Ink.Erase; p.Color = 0xFF123456; }, p =>
        {
            p.Gradient(0f, 0f, 12f, 10f, 0xFFFFFFFF, 0x00000000, false, DitherMode.None, half);
            g.Add("gradient_restores_ink", new JsonArray(p.Ink.ToString(), Hex(p.Color)));
        }));
        gradients.Add(Paint(original, p => { p.Clip = SelectionMask.FromRect(12, 10, new SKRectI(2, 2, 9, 8)); p.SnapPalette = [.. Palettes.Presets[6].Colors]; }, p => p.Gradient(0f, 0f, 12f, 0f, 0xFF000000, 0xFFFFFFFF, false, DitherMode.None)));
        g.Add("gradients", gradients);

        g.Add("restore", new JsonArray(
            Paint(original, p => p.Tip = Raster.BrushTip(3, false), p => { p.Line(0, 0, 11, 9); p.TakeDirty(); p.Restore(new SKRectI(2, 2, 8, 6)); }),
            Paint(original, p => p.Tip = Raster.BrushTip(3, false), p => { p.Line(0, 0, 11, 9); p.RestoreAll(); p.Line(0, 9, 11, 0); }),
            Paint(original, p => { p.Tip = Raster.BrushTip(2, false); p.Symmetry = SymmetryMode.Both; p.AxisX2 = 12; p.AxisY2 = 10; p.TiledX = true; }, p => { p.Line(0, 0, 13, 3); p.TakeDirty(); p.RestoreStamp(2, 0); p.RestoreStamp(13, 3); }),
            Paint(original, _ => { }, p => { p.RestoreAll(); p.Restore(new SKRectI(-5, -5, -1, -1)); })));
        return g;
    }

    // ------------------------------------------------------------------ effects

    public static Golden EffectChecks()
    {
        Golden g = new("effects");
        Rng rng = new(10);
        PixelBuffer source = rng.Buffer(10, 8);
        bool[] mask = new bool[80];
        for (int i = 0; i < 80; i++) mask[i] = (i * 7) % 5 != 0;
        g.Add("source", Buffer(source));

        g.Add("invert", new JsonArray(Buffer(Effects.Map(source, null, Effects.Invert)), Buffer(Effects.Map(source, mask, Effects.Invert))));
        g.Add("grayscale", Buffer(Effects.Map(source, null, Effects.Grayscale)));
        JsonArray hsl = [];
        foreach ((float h, float s, float l) in new[] { (0f, 0f, 0f), (45f, 30f, -20f), (-200f, -100f, 100f), (370f, 100f, -100f), (12.5f, -37.5f, 62.5f) })
            hsl.Add(Buffer(Effects.Map(source, null, c => Effects.HueSaturation(c, h, s, l))));
        g.Add("hue_saturation", hsl);
        JsonArray bc = [];
        foreach ((float b, float c) in new[] { (0f, 0f), (50f, 0f), (-50f, 30f), (20f, -60f), (100f, 100f), (-100f, -100f), (33.3f, 66.6f) })
            bc.Add(Buffer(Effects.Map(source, null, c2 => Effects.BrightnessContrast(c2, b, c))));
        g.Add("brightness_contrast", bc);
        g.Add("posterize", new JsonArray([.. new[] { 0, 2, 3, 4, 7, 16, 64, 99 }.Select(n => (JsonNode)Buffer(Effects.Map(source, null, c => Effects.Posterize(c, n))))]));
        g.Add("map_to_transparent", Buffer(Effects.Map(source, mask, c => c & 0x00FFFFFF)));

        uint from = source[3, 3];
        g.Add("replace_color", new JsonArray(
            Buffer(Effects.ReplaceColor(source, null, from, 0xFF00FF00, 0)),
            Buffer(Effects.ReplaceColor(source, mask, from, 0xFF00FF00, 90)),
            Buffer(Effects.ReplaceColor(source, null, from, 0x00FF00FF, 200))));
        g.Add("alpha_threshold", new JsonArray([.. new[] { 0, 1, 128, 255, 256 }.Select(t => (JsonNode)Buffer(Effects.AlphaThreshold(source, t == 128 ? mask : null, t)))]));

        PixelBuffer shape = new(10, 8);
        foreach ((int x, int y) in new[] { (2, 2), (3, 2), (4, 2), (2, 3), (3, 3), (4, 3), (3, 4), (7, 6), (0, 0), (9, 7) }) shape[x, y] = 0xFF336699;
        shape[5, 5] = 0x40FFFFFF;
        JsonArray outlines = [];
        foreach (bool inside in new[] { false, true })
            foreach (bool corners in new[] { false, true })
            {
                outlines.Add(Buffer(Effects.Outline(shape, null, 0xFFFF0000, inside, corners)));
                outlines.Add(Buffer(Effects.Outline(shape, mask, 0x80FF0000, inside, corners)));
            }
        g.Add("outline", outlines);
        g.Add("drop_shadow", new JsonArray(
            Buffer(Effects.DropShadow(shape, null, 0xFF000000, 1, 1)),
            Buffer(Effects.DropShadow(shape, mask, 0x80202020, -2, 3)),
            Buffer(Effects.DropShadow(source, null, 0xC0000000, 1, 0))));

        PixelBuffer art = new(7, 5);
        foreach ((int x, int y) in new[] { (1, 1), (2, 1), (1, 2), (3, 2), (4, 3), (5, 3), (5, 2), (2, 3), (6, 4), (0, 4) }) art[x, y] = 0xFF223344;
        art[3, 3] = 0x80FF0000;
        g.Add("scale2x", new JsonArray(Buffer(Effects.Scale2x(art)), Buffer(Effects.Scale2x(source))));
        JsonArray resized = [];
        foreach ((int w, int h) in new[] { (7, 5), (14, 10), (28, 20), (21, 15), (3, 2), (30, 7), (56, 40) })
        {
            resized.Add(Buffer(Effects.Resize(art, w, h, ResizeMethod.Nearest)));
            resized.Add(Buffer(Effects.Resize(art, w, h, ResizeMethod.PixelArtScale)));
        }
        g.Add("resize", resized);
        // Smooth resizing runs in Skia's raster pipeline; the Rust tests allow a stated tolerance here.
        JsonArray smooth = [];
        foreach ((int w, int h) in new[] { (20, 16), (5, 4), (17, 9), (10, 8), (31, 3), (3, 31), (20, 8), (10, 3) })
            smooth.Add(Buffer(Effects.Resize(source, w, h, ResizeMethod.Smooth)));
        g.Add("resize_smooth", smooth);
        g.Add("resize_smooth_empty", new JsonArray(Buffer(Effects.Resize(source, 0, 5, ResizeMethod.Smooth)), Buffer(Effects.Resize(source, 4, -2, ResizeMethod.Smooth))));

        JsonArray transformed = [];
        PixelBuffer sprite = rng.Buffer(5, 4);
        bool[] spriteMask = new bool[20];
        for (int i = 0; i < 20; i++) spriteMask[i] = i % 4 != 1;
        foreach ((double x, double y, double w, double h, double angle, bool fx, bool fy) in new[]
        {
            (2.0, 1.0, 5.0, 4.0, 0.0, false, false),
            (0.5, 0.25, 7.5, 6.0, 0.0, true, false),
            (3.0, 2.0, 5.0, 4.0, 90.0, false, true),
            (2.0, 2.0, 6.0, 5.0, 33.0, true, true),
            (-2.0, -1.0, 10.0, 8.0, -147.5, false, false),
            (4.0, 3.0, 0.4, 3.0, 10.0, false, false),
        })
        {
            PixelBuffer target = new Rng(77).Buffer(12, 10);
            bool[] covered = new bool[120];
            Effects.DrawTransformed(target, sprite, spriteMask, x, y, w, h, angle, fx, fy, covered);
            transformed.Add(new JsonObject { ["pixels"] = Buffer(target), ["covered"] = Region(covered) });
            (PixelBuffer big, bool[]? bigMask) = Effects.UpscaleForRotation(sprite, spriteMask);
            PixelBuffer smoothTarget = new Rng(78).Buffer(12, 10);
            Effects.DrawTransformed(smoothTarget, sprite, spriteMask, x, y, w, h, angle, fx, fy, null, big, bigMask);
            transformed.Add(Buffer(smoothTarget));
        }
        (PixelBuffer plainBig, bool[]? plainMask) = Effects.UpscaleForRotation(sprite, null);
        PixelBuffer plainTarget = new Rng(79).Buffer(12, 10);
        Effects.DrawTransformed(plainTarget, sprite, null, 1.5, 0.5, 8.0, 7.0, 21.0, false, true, null, plainBig, plainMask);
        transformed.Add(Buffer(plainTarget));
        g.Add("draw_transformed", transformed);
        (PixelBuffer up, bool[]? upMask) = Effects.UpscaleForRotation(sprite, spriteMask);
        (PixelBuffer upNoMask, bool[]? none) = Effects.UpscaleForRotation(sprite, null);
        (PixelBuffer upLarge, bool[]? largeMask) = Effects.UpscaleForRotation(new PixelBuffer(800, 700), new bool[800 * 700]);
        g.Add("upscale_for_rotation", new JsonArray(Buffer(up), Region(upMask!), Buffer(upNoMask), none == null, upLarge.Width, upLarge.Height, largeMask?.Length ?? -1));
        return g;
    }
}
