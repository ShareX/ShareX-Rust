// Parity cases for the Image menu's transforms (DocumentTransforms, PE-01 part 4). The Rust tests build the same
// documents in crates/sharex-photo-editor/tests/transforms.rs.
using System.Text;
using ShareX.PhotoEditor.Core;
using ShareX.PhotoEditor.Imaging;
using SkiaSharp;
using static Fixtures;

static class Part4
{
    public const int W = 20, H = 14;
    static readonly SKColor Background = new(30, 60, 90);

    static string P(SKPoint p) => $"{F(p.X)},{F(p.Y)}";

    static string R(SKRect r) => $"{F(r.Left)},{F(r.Top)},{F(r.Right)},{F(r.Bottom)}";

    static string RI(SKRectI r) => $"{r.Left},{r.Top},{r.Right},{r.Bottom}";

    static string M(SKMatrix m) => string.Join(",", m.Values.Select(F));

    /// <summary>A document with every kind of layer content and overlay item the transforms move.</summary>
    public static PhotoDocument Build()
    {
        PhotoDocument doc = new(W, H, 72, createBackground: false) { Title = "Test" };
        doc.Root.Add(new RasterLayer("Background", Surface(2, W, H), default) { IsBackground = true });
        RasterLayer paint = new("Paint", Surface(0, 9, 7), new SKPointI(6, 4)) { Mask = Mask(1, W, H) };
        doc.Root.Add(paint);
        doc.Root.Add(new RasterLayer("Edge", Surface(1, 6, 5), new SKPointI(-2, 10)));
        doc.Root.Add(new ShapeLayer("Shape", Part2.SamplePath()));
        doc.Root.Add(new TextLayer("Text") { Text = "Hi", Position = new SKPoint(3, 2), BoxSize = new SKSize(8, 5), FontSize = 6 });
        doc.Root.Add(new SmartObjectLayer("Smart", Surface(1, 8, 8)) { Transform = SKMatrix.CreateTranslation(3, 2) });
        doc.Root.Add(new FrameLayer("Frame", new SKRect(2, 3, 12, 9), false) { ContentRect = new SKRect(1, 2, 13, 11) });
        GroupLayer art = new("Art") { ArtboardBounds = new SKRectI(2, 2, 12, 10) };
        art.Add(new RasterLayer("Inner", Surface(1, 6, 6), new SKPointI(3, 3)));
        doc.Root.Add(art);
        doc.SetSelectionLive(Mask(0, W, H));
        doc.Channels.Add(new AlphaChannel("Alpha 1", Mask(1, W, H)));
        doc.Notes.Add(new NoteItem { Position = new SKPoint(4.5f, 3) });
        doc.Counts.Add(new CountItem { Position = new SKPoint(11, 6.25f) });
        doc.Samplers.Add(new ColorSamplerPoint { Position = new SKPoint(17, 12) });
        doc.Paths.Add(new NamedPath("Path 1", Part2.SamplePath()));
        doc.WorkPath = Part2.SamplePath();
        doc.Guides.Add(new Guide(true, 5.5f));
        doc.Guides.Add(new Guide(false, 7));
        doc.Slices.Add(new SliceItem { Bounds = new SKRectI(1, 1, 8, 6), Name = "S" });
        doc.ActiveLayer = paint;
        return doc;
    }

    static void Write(PixelWriter w, StringBuilder sb, string name, PhotoDocument doc)
    {
        sb.Append($"## {name}\n").Append($"doc {doc.Width}x{doc.Height} res={F(doc.Resolution)}\n");
        foreach (Layer layer in doc.Root.Descendants())
        {
            sb.Append($"layer \"{layer.Name}\" {layer.Kind}");
            switch (layer)
            {
                case RasterLayer r:
                    sb.Append($" off={r.Offset.X},{r.Offset.Y} size={r.Surface.Width}x{r.Surface.Height}");
                    w.Add($"{name}/{layer.Name}", r.Surface.Bitmap);
                    break;
                case TextLayer t:
                    sb.Append($" size={F(t.FontSize)} pos={P(t.Position)} box={F(t.BoxSize.Width)},{F(t.BoxSize.Height)} transform={M(t.Transform)}");
                    break;
                case ShapeLayer s:
                    sb.Append('\n').Append(Part2.DumpPath(s.Path).TrimEnd('\n'));
                    break;
                case SmartObjectLayer so:
                    sb.Append($" source={so.Source.Width}x{so.Source.Height} transform={M(so.Transform)}");
                    break;
                case FrameLayer f:
                    sb.Append($" frame={R(f.Frame)} content={R(f.ContentRect)}");
                    break;
                case GroupLayer g:
                    sb.Append($" artboard={(g.ArtboardBounds is SKRectI a ? RI(a) : "-")}");
                    break;
            }
            sb.Append('\n');
            if (layer.Mask != null)
            {
                sb.Append($"mask {layer.Mask.Width}x{layer.Mask.Height}\n");
                w.Add($"{name}/{layer.Name}/mask", layer.Mask.Width, layer.Mask.Height, MaskBytes(layer.Mask));
            }
        }
        if (doc.Selection != null) w.Add($"{name}/selection", doc.Selection.Width, doc.Selection.Height, MaskBytes(doc.Selection));
        foreach (AlphaChannel c in doc.Channels) w.Add($"{name}/channel/{c.Name}", c.Mask.Width, c.Mask.Height, MaskBytes(c.Mask));
        foreach (NoteItem n in doc.Notes) sb.Append($"note {P(n.Position)}\n");
        foreach (CountItem c in doc.Counts) sb.Append($"count {P(c.Position)}\n");
        foreach (ColorSamplerPoint s in doc.Samplers) sb.Append($"sampler {P(s.Position)}\n");
        foreach (Guide g in doc.Guides) sb.Append($"guide {Dump.B(g.Horizontal)} {F(g.Position)}\n");
        foreach (SliceItem s in doc.Slices) sb.Append($"slice {RI(s.Bounds)}\n");
        foreach (NamedPath p in doc.Paths) sb.Append($"path {p.Name}\n").Append(Part2.DumpPath(p.Path));
        if (doc.WorkPath != null) sb.Append("work path\n").Append(Part2.DumpPath(doc.WorkPath));
    }

    static void Case(PixelWriter w, StringBuilder sb, string name, Action<PhotoDocument> transform)
    {
        using PhotoDocument doc = Build();
        transform(doc);
        Write(w, sb, name, doc);
    }

    /// <summary>A 64 x 44 document with a background and one smaller pixel layer.</summary>
    static void LargeCase(PixelWriter w, StringBuilder sb, string name, Action<PhotoDocument> transform)
    {
        using PhotoDocument doc = new(64, 44, 72, createBackground: false) { Title = "Test" };
        doc.Root.Add(new RasterLayer("Background", Surface(2, 64, 44), default) { IsBackground = true });
        doc.Root.Add(new RasterLayer("Paint", Surface(0, 40, 30), new SKPointI(10, 6)));
        transform(doc);
        Write(w, sb, name, doc);
    }

    static readonly ResampleMethod[] Methods = Enum.GetValues<ResampleMethod>();

    public static string Cases(PixelWriter w)
    {
        StringBuilder sb = new();
        Case(w, sb, "crop/keep", d => DocumentTransforms.Crop(d, new SKRectI(3, 2, 15, 11), false, Background));
        Case(w, sb, "crop/delete", d => DocumentTransforms.Crop(d, new SKRectI(3, 2, 15, 11), true, Background));
        Case(w, sb, "crop/outside", d => DocumentTransforms.Crop(d, new SKRectI(-3, -2, 22, 16), true, Background));
        Case(w, sb, "crop_rotated/flat", d => DocumentTransforms.CropRotated(d, new SKPoint(10.3f, 7), new SKSize(12, 8), 0.005f, true, Background, ResampleMethod.Bicubic));
        foreach (ResampleMethod m in Methods)
        {
            Case(w, sb, $"crop_rotated/{m}", d => DocumentTransforms.CropRotated(d, new SKPoint(10, 7), new SKSize(12.4f, 8.6f), 30, true, Background, m));
        }
        SKPoint[] quad = [new(2, 1), new(18, 3), new(17, 13), new(1, 12)];
        foreach (ResampleMethod m in new[] { ResampleMethod.NearestNeighbor, ResampleMethod.Bilinear, ResampleMethod.Bicubic })
        {
            Case(w, sb, $"perspective/{m}", d => DocumentTransforms.PerspectiveCrop(d, quad, 16, 12, m));
        }
        foreach (ResampleMethod m in Methods)
        {
            Case(w, sb, $"resize/{m}/up", d => DocumentTransforms.ResizeImage(d, 30, 21, m));
            Case(w, sb, $"resize/{m}/down", d => DocumentTransforms.ResizeImage(d, 15, 10, m, 96));
            Case(w, sb, $"resize/{m}/small", d => DocumentTransforms.ResizeImage(d, 6, 4, m));
        }
        Case(w, sb, "resize/stretch", d => DocumentTransforms.ResizeImage(d, 26, 9, ResampleMethod.Bicubic));
        foreach (CanvasAnchor a in Enum.GetValues<CanvasAnchor>())
        {
            Case(w, sb, $"canvas/{a}", d => DocumentTransforms.CanvasSize(d, 25, 17, a, new SKColor(200, 180, 40)));
        }
        Case(w, sb, "canvas/shrink", d => DocumentTransforms.CanvasSize(d, 14, 10, CanvasAnchor.Center, new SKColor(200, 180, 40)));
        Case(w, sb, "canvas/translucent", d => DocumentTransforms.CanvasSize(d, 24, 16, CanvasAnchor.TopLeft, new SKColor(200, 100, 50, 128)));
        foreach (float deg in new[] { 90f, 180f, 270f, -90f, 30f, -45f })
        {
            Case(w, sb, $"rotate/{F(deg)}", d => DocumentTransforms.Rotate(d, deg, Background));
        }
        Case(w, sb, "flip/h", d => DocumentTransforms.Flip(d, true));
        Case(w, sb, "flip/v", d => DocumentTransforms.Flip(d, false));
        Case(w, sb, "in_place/rotate", d =>
        {
            SKMatrix rot = SKMatrix.CreateRotationDegrees(25, 10, 7);
            DocumentTransforms.TransformLayerInPlace(d.Root.Children[1], rot, d.Width, d.Height, ResampleMethod.Bicubic);
        });
        Case(w, sb, "in_place/scale", d => DocumentTransforms.TransformLayerInPlace(d.Root.Children[1], SKMatrix.CreateScale(3, 3, 5, 5), d.Width, d.Height, ResampleMethod.NearestNeighbor));
        Case(w, sb, "in_place/group", d => DocumentTransforms.TransformLayerInPlace(d.Root.Children[^1], SKMatrix.CreateTranslation(2.5f, 1), d.Width, d.Height, ResampleMethod.Bilinear));
        Case(w, sb, "in_place/background", d => DocumentTransforms.TransformLayerInPlace(d.Root.Children[0], SKMatrix.CreateScale(0.5f, 0.5f), d.Width, d.Height, ResampleMethod.BicubicSmoother));

        // Past 28 pixels Skia antialiases a rotated image's edges with its analytic rasterizer.
        LargeCase(w, sb, "large/rotate", d => DocumentTransforms.Rotate(d, 30, Background));
        LargeCase(w, sb, "large/crop_rotated", d => DocumentTransforms.CropRotated(d, new SKPoint(32, 22), new SKSize(40, 26), -20, true, Background, ResampleMethod.Bicubic));
        using (PixelSurface large = Mask(0, 64, 44))
        {
            using PixelSurface t = MaskOps.Transform(large, SKMatrix.CreateRotationDegrees(25, 32, 22), 64, 44);
            w.Add("large/mask", t.Width, t.Height, MaskBytes(t));
        }
        // A skew keeps the top and bottom edges horizontal at a fractional row; a perspective warp of a large image.
        using (SKBitmap big = Surface(0, 40, 40).Bitmap)
        {
            using SKBitmap skew = ImageOps.Transform(big, new SKMatrix(1, 0.3f, 2, 0, 1, 3.5f, 0, 0, 1), 64, 48, ResampleMethod.Bicubic);
            w.Add("large/skew", skew);
            SKPoint[] warp = [new(1, 2), new(60, 0), new(52, 45), new(6, 40)];
            using SKBitmap persp = ImageOps.Transform(big, ImageOps.RectToQuad(SKRect.Create(40, 40), warp), 64, 48, ResampleMethod.Bicubic);
            w.Add("large/perspective", persp);
            // The same warp leaving the target on every side, so Skia clips its edges (and wraps its blitter in a
            // clip), with the bilinear sampler of the window's view.
            SKPoint[] wide = [new(-9, -6), new(58, 4), new(70, 52), new(3, 41)];
            using SKBitmap clipped = ImageOps.Transform(big, ImageOps.RectToQuad(SKRect.Create(40, 40), wide), 56, 44, ResampleMethod.Bilinear);
            w.Add("large/perspective_clipped", clipped);
            // A rotation cut by the target's left and bottom edges only.
            using SKBitmap left = ImageOps.Transform(big, SKMatrix.CreateRotationDegrees(33, 20, 20).PostConcat(SKMatrix.CreateTranslation(-8, 9)), 48, 44, ResampleMethod.Bilinear);
            w.Add("large/rotate_clipped", left);
        }
        // Bounds just past 28 pixels but at most 32 wide: Skia's analytic rasterizer with its small mask blitter.
        using (SKBitmap mid = Surface(1, 26, 12).Bitmap)
        {
            using SKBitmap t = ImageOps.Transform(mid, SKMatrix.CreateRotationDegrees(15, 13, 6).PostConcat(SKMatrix.CreateTranslation(3.3f, 5.6f)), 36, 28, ResampleMethod.Bicubic);
            w.Add("large/mid_rotate", t);
        }
        // A small perspective draw: through perspective Skia's path has a fifth point (an explicit closing line), so it
        // still supersamples at 30 px.
        using (SKBitmap small = Surface(2, 30, 10).Bitmap)
        {
            using SKBitmap t = ImageOps.Transform(small, new SKMatrix(1, 0.25f, 4, 0.1f, 1, 4, 0.004f, 0, 1), 48, 30, ResampleMethod.Bicubic);
            w.Add("large/perspective_small", t);
        }
        // A rotated mask leaving the canvas on the right.
        using (PixelSurface large = Mask(0, 64, 44))
        {
            using PixelSurface t = MaskOps.Transform(large, SKMatrix.CreateRotationDegrees(-25, 32, 22).PostConcat(SKMatrix.CreateTranslation(14.5f, 0.25f)), 64, 44);
            w.Add("large/mask_clipped", t.Width, t.Height, MaskBytes(t));
        }
        Case(w, sb, "rotate/90/translucent", d => DocumentTransforms.Rotate(d, 90, new SKColor(200, 100, 50, 128)));
        Case(w, sb, "in_place/horizon", d => DocumentTransforms.TransformLayerInPlace(d.Root.Children[1], new SKMatrix(1, 0, 0, 0, 1, 0, -0.08f, 0, 1), d.Width, d.Height, ResampleMethod.Bicubic));
        // Targets wider than Skia's 8191-pixel tiles.
        using (SKBitmap small = Surface(1, 6, 4).Bitmap)
        {
            w.Add("tile/skew", ImageOps.Transform(small, new SKMatrix(1, 0.4f, 8187.25f, 0.1f, 1, 0.5f, 0, 0, 1), 8200, 6, ResampleMethod.Bicubic));
            w.Add("tile/rect", ImageOps.Transform(small, new SKMatrix(1.5f, 0, 8186.3f, 0, 1, 0.75f, 0, 0, 1), 8200, 6, ResampleMethod.Bilinear));
            w.Add("tile/nearest", ImageOps.Transform(small, new SKMatrix(0.9f, -0.3f, 8188, 0.3f, 0.9f, 0, 0, 0, 1), 8200, 6, ResampleMethod.NearestNeighbor));
        }
        // An image wider than a tile, so it is drawn in two tiles that meet at a seam; antialiased, and through perspective.
        using (SKBitmap wide = Surface(1, 8300, 3).Bitmap)
        {
            w.Add("tile/seam", ImageOps.Transform(wide, new SKMatrix(1, 0, 5.5f, 0, 1.3f, 1.25f, 0, 0, 1), 16400, 6, ResampleMethod.Bilinear));
            w.Add("tile/seam_perspective", ImageOps.Transform(wide, new SKMatrix(1, 0, 5, 0, 1, 1, 0.000001f, 0, 1), 16400, 6, ResampleMethod.NearestNeighbor));
        }
        // Text through a perspective crop (Arial, so the comparison runs where the font is installed).
        using (PhotoDocument textDoc = new(96, 48, 72, createBackground: false) { Title = "Test" })
        {
            textDoc.Root.Add(new TextLayer("Text") { Text = "Perspective", FontFamily = "Arial", FontSize = 20, Position = new SKPoint(6, 30) });
            SKPoint[] tquad = [new(4, 2), new(90, 8), new(86, 44), new(2, 40)];
            DocumentTransforms.PerspectiveCrop(textDoc, tquad, 80, 40, ResampleMethod.Bicubic);
            using SKBitmap flat = Compositor.Flatten(textDoc);
            byte[] rgba = Rgba(flat);
            w.Add("text/perspective", flat.Width, flat.Height, Enumerable.Range(0, flat.Width * flat.Height).Select(i => rgba[i * 4 + 3]).ToArray());
        }

        sb.Append("## bounds\n");
        using (PhotoDocument doc = Build())
        {
            sb.Append($"content {RI(DocumentTransforms.ContentBounds(doc))}\n");
            using SKBitmap flat = Compositor.Flatten(doc);
            foreach (bool transparent in new[] { true, false })
            {
                foreach (bool topLeft in new[] { true, false })
                {
                    sb.Append($"trim {Dump.B(transparent)}{Dump.B(topLeft)} {RI(DocumentTransforms.TrimBounds(flat, transparent, topLeft))}\n");
                }
            }
        }
        using (PhotoDocument sparse = new(W, H, 72, createBackground: false) { Title = "Test" })
        {
            sparse.Root.Add(new RasterLayer("Paint", Surface(1, 9, 7), new SKPointI(6, 4)));
            using SKBitmap flat = Compositor.Flatten(sparse);
            sb.Append($"trim_sparse {RI(DocumentTransforms.TrimBounds(flat, true, true))}\n");
        }
        using (SKBitmap framed = ImageOps.CreateBitmap(10, 8))
        {
            framed.Erase(new SKColor(10, 200, 30));
            using (SKCanvas c = new(framed)) c.DrawRect(SKRect.Create(3, 2, 4, 3), new SKPaint { Color = new SKColor(13, 200, 30) });
            sb.Append($"trim_color {RI(DocumentTransforms.TrimBounds(framed, false, true))}\n");
            using (SKCanvas c = new(framed)) c.DrawRect(SKRect.Create(1, 5, 2, 1), new SKPaint { Color = new SKColor(13, 204, 30) });
            sb.Append($"trim_color2 {RI(DocumentTransforms.TrimBounds(framed, false, false))}\n");
        }
        foreach (CanvasAnchor a in Enum.GetValues<CanvasAnchor>())
        {
            SKPointI o = DocumentTransforms.AnchorOffset(a, 20, 14, 25, 9);
            sb.Append($"anchor {a} {o.X},{o.Y}\n");
        }
        sb.Append($"quad_to_rect {M(ImageOps.QuadToRect(quad, SKRect.Create(16, 12)))}\n");
        SKPoint[] parallelogram = [new(2, 1), new(18, 3), new(17, 13), new(1, 11)];
        sb.Append($"quad_to_rect_affine {M(ImageOps.QuadToRect(parallelogram, SKRect.Create(16, 12)))}\n");
        sb.Append($"rect_to_quad {M(ImageOps.RectToQuad(SKRect.Create(1, 2, 16, 12), quad))}\n");

        // ImageOps.Resize and Transform on their own, through every sampler.
        using SKBitmap source = Surface(0, 12, 9).Bitmap;
        foreach (ResampleMethod m in Methods)
        {
            foreach ((int rw, int rh) in new[] { (12, 9), (25, 19), (9, 7), (5, 4), (2, 1), (13, 9) })
            {
                using SKBitmap r = ImageOps.Resize(source, rw, rh, m);
                w.Add($"image_resize/{m}/{rw}x{rh}", r);
            }
            using SKBitmap t = ImageOps.Transform(source, SKMatrix.CreateRotationDegrees(17, 6, 4).PostConcat(SKMatrix.CreateTranslation(2.25f, 1.5f)), 16, 14, m);
            w.Add($"image_transform/{m}", t);
            using SKBitmap moved = ImageOps.Transform(source, SKMatrix.CreateTranslation(2.5f, -1.25f), 16, 12, m);
            w.Add($"image_move/{m}", moved);
        }
        using PixelSurface mask = Mask(0, 12, 9);
        foreach ((string n, SKMatrix m) in new[]
                 {
                     ("rotate", SKMatrix.CreateRotationDegrees(-20, 6, 4)), ("scale", SKMatrix.CreateScale(1.7f, 0.6f)),
                     ("move", SKMatrix.CreateTranslation(1.5f, 2)), ("whole", SKMatrix.CreateTranslation(3, -2))
                 })
        {
            foreach (bool aa in new[] { true, false })
            {
                using PixelSurface t = MaskOps.Transform(mask, m, 16, 12, aa);
                w.Add($"mask_transform/{n}/{Dump.B(aa)}", t.Width, t.Height, MaskBytes(t));
            }
        }
        return sb.ToString();
    }
}
