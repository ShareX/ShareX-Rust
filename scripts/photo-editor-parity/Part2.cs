// Parity cases for vector paths, shape layers, text layers and the document's paths (PE-01 part 2).
using System.Text;
using ShareX.PhotoEditor.Core;
using SkiaSharp;
using static Fixtures;

static class Part2
{
    static string P(SKPoint p) => $"{F(p.X)},{F(p.Y)}";

    static string R(SKRect r) => $"{F(r.Left)},{F(r.Top)},{F(r.Right)},{F(r.Bottom)}";

    public static string DumpPath(VectorPath path)
    {
        StringBuilder sb = new();
        sb.Append($"fill={path.FillType} subs={path.SubPaths.Count}\n");
        foreach (SubPath sub in path.SubPaths)
        {
            sb.Append($"  closed={Dump.B(sub.Closed)}");
            foreach (PathAnchor a in sub.Anchors) sb.Append($" [{P(a.Point)} {P(a.In)} {P(a.Out)} {Dump.B(a.Smooth)}]");
            sb.Append('\n');
        }
        return sb.ToString();
    }

    /// <summary>A closed sub-path with a curve and lines, and an open one.</summary>
    public static VectorPath SamplePath()
    {
        VectorPath path = new();
        SubPath a = new() { Closed = true };
        a.Anchors.Add(new PathAnchor(new SKPoint(2, 3)));
        a.Anchors.Add(new PathAnchor(new SKPoint(20, 4), new SKPoint(16, 1), new SKPoint(24, 8), true));
        a.Anchors.Add(new PathAnchor(new SKPoint(18, 22)));
        a.Anchors.Add(new PathAnchor(new SKPoint(5, 19), new SKPoint(9, 23), new SKPoint(5, 19), false));
        path.SubPaths.Add(a);
        SubPath b = new();
        b.Anchors.Add(new PathAnchor(new SKPoint(26, 26)));
        b.Anchors.Add(new PathAnchor(new SKPoint(30, 12), new SKPoint(31, 20), new SKPoint(29, 6), true));
        path.SubPaths.Add(b);
        return path;
    }

    public static string VectorCases()
    {
        StringBuilder sb = new();
        VectorPath path = SamplePath();
        sb.Append("## sample\n").Append(DumpPath(path)).Append($"bounds={R(path.GetBounds())} empty={Dump.B(path.IsEmpty)}\n");
        foreach (SubPath sub in path.SubPaths) sb.Append($"segments={sub.SegmentCount}\n");

        sb.Append("## round_trip\n").Append(DumpPath(VectorPath.FromSKPath(path.ToSKPath())));

        using (SKPath sk = new())
        {
            sk.MoveTo(1, 1);
            sk.LineTo(10, 1);
            sk.QuadTo(14, 5, 10, 9);
            sk.CubicTo(8, 12, 4, 12, 1, 9);
            sk.LineTo(1, 1.005f);
            sk.Close();
            sk.LineTo(6, 3);
            sk.MoveTo(20, 20);
            sk.LineTo(25, 20);
            sb.Append("## from_path\n").Append(DumpPath(VectorPath.FromSKPath(sk)));
        }

        VectorPath moved = path.Clone();
        moved.Offset(new SKPoint(1.5f, -2.25f));
        moved.Transform(new SKMatrix(1.5f, 0.25f, 3, -0.5f, 0.75f, 2, 0, 0, 1));
        sb.Append("## transformed\n").Append(DumpPath(moved)).Append($"bounds={R(moved.GetBounds())}\n");

        sb.Append("## hits\n");
        foreach (SKPoint p in new[] { new SKPoint(2.5f, 3.5f), new SKPoint(20, 5), new SKPoint(11, 12), new SKPoint(28, 18), new SKPoint(40, 40), new SKPoint(10, 3.2f) })
        {
            var anchor = path.HitAnchor(p, 2);
            var segment = path.HitSegment(p, 2);
            SubPath? inside = path.HitSubPath(p, 1);
            sb.Append($"{P(p)} anchor={(anchor is { } a ? $"{path.SubPaths.IndexOf(a.Sub)}/{a.Index}" : "-")}");
            sb.Append($" segment={(segment is { } s ? $"{path.SubPaths.IndexOf(s.Sub)}/{s.Segment}/{F(s.T)}" : "-")}");
            sb.Append($" sub={(inside != null ? path.SubPaths.IndexOf(inside).ToString() : "-")}\n");
        }

        VectorPath inserted = path.Clone();
        inserted.InsertAnchor(inserted.SubPaths[0], 0, 0.3f);
        inserted.InsertAnchor(inserted.SubPaths[0], 2, 0.5f);
        inserted.InsertAnchor(inserted.SubPaths[0], 4, 0.25f);
        inserted.InsertAnchor(inserted.SubPaths[1], 0, 0.75f);
        sb.Append("## insert\n").Append(DumpPath(inserted));

        List<SKPoint> freehand = [];
        for (int i = 0; i <= 40; i++) freehand.Add(new SKPoint(i * 0.75f, 10 + 6 * MathF.Sin(i * 0.3f) + (i % 3) * 0.2f));
        sb.Append("## simplify\n").Append(string.Join(" ", VectorPath.Simplify(freehand, 0.5f).Select(P))).Append('\n');
        foreach (bool closed in new[] { false, true })
        {
            VectorPath fh = new();
            fh.SubPaths.Add(VectorPath.FromFreehand(freehand, 1.2f, closed));
            sb.Append($"## freehand/{closed}\n").Append(DumpPath(fh));
        }
        VectorPath two = new();
        two.SubPaths.Add(VectorPath.FromCurvaturePoints([new SKPoint(1, 1), new SKPoint(5, 7)], false));
        sb.Append("## curvature_two\n").Append(DumpPath(two));
        sb.Append($"## math\neval={P(VectorPath.EvalCubic(new(0, 0), new(3, 9), new(7, -2), new(10, 4), 0.37f))}");
        sb.Append($" dist={F(VectorPath.DistanceToSegment(new(3, 4), new(0, 0), new(10, 0)))} {F(VectorPath.DistanceToSegment(new(3, 4), new(1, 1), new(1, 1)))} {F(VectorPath.DistanceToSegment(new(-3, 4), new(0, 0), new(10, 2)))}\n");
        return sb.ToString();
    }

    static ShapeLayer Shape(string name, Action<ShapeLayer> set)
    {
        VectorPath path = new();
        SubPath sub = new() { Closed = true };
        sub.Anchors.Add(new PathAnchor(new SKPoint(5, 6)));
        sub.Anchors.Add(new PathAnchor(new SKPoint(26, 5), new SKPoint(20, 2), new SKPoint(30, 10), true));
        sub.Anchors.Add(new PathAnchor(new SKPoint(24.5f, 27)));
        sub.Anchors.Add(new PathAnchor(new SKPoint(7, 22)));
        path.SubPaths.Add(sub);
        SubPath hole = new() { Closed = true };
        hole.Anchors.Add(new PathAnchor(new SKPoint(11, 11)));
        hole.Anchors.Add(new PathAnchor(new SKPoint(18, 12)));
        hole.Anchors.Add(new PathAnchor(new SKPoint(15, 18)));
        path.SubPaths.Add(hole);
        ShapeLayer layer = new(name, path);
        set(layer);
        return layer;
    }

    public static void ShapeCases(PixelWriter w)
    {
        const int size = 32;
        var cases = new (string, Action<ShapeLayer>)[]
        {
            ("fill", l => { }),
            ("fill_evenodd", l => { l.Path.FillType = SKPathFillType.EvenOdd; l.FillColor = new SKColor(30, 120, 220, 200); }),
            ("stroke_center", l => { l.FillColor = null; l.StrokeColor = new SKColor(200, 30, 60); l.StrokeWidth = 3; }),
            ("stroke_inside", l => { l.StrokeColor = SKColors.Black; l.StrokeWidth = 2.5f; l.StrokeAlignment = StrokePosition.Inside; }),
            ("stroke_outside", l => { l.StrokeColor = new SKColor(0, 160, 0, 180); l.StrokeWidth = 2; l.StrokeAlignment = StrokePosition.Outside; }),
            ("dashed", l => { l.FillColor = null; l.StrokeColor = SKColors.Navy; l.StrokeWidth = 1.5f; l.Dashed = true; }),
            ("round", l => { l.FillColor = null; l.StrokeColor = SKColors.Purple; l.StrokeWidth = 4; l.StrokeCap = SKStrokeCap.Round; l.StrokeJoin = SKStrokeJoin.Round; }),
            ("bevel_square", l => { l.FillColor = SKColors.Yellow; l.StrokeColor = SKColors.Brown; l.StrokeWidth = 3; l.StrokeCap = SKStrokeCap.Square; l.StrokeJoin = SKStrokeJoin.Bevel; }),
            ("hairline", l => { l.FillColor = null; l.StrokeColor = SKColors.Black; l.StrokeWidth = 0.5f; }),
        };
        foreach (var (name, set) in cases)
        {
            ShapeLayer layer = Shape(name, set);
            PhotoDocument doc = new(size, size, 72, createBackground: false) { Title = "Test" };
            doc.Root.Add(layer);
            using SKBitmap flat = Compositor.Flatten(doc);
            w.Add($"shape/{name}", flat);
            doc.Dispose();
        }
        // Moved by a fraction of a pixel, inside a group with a blend mode.
        {
            ShapeLayer layer = Shape("moved", l => { l.StrokeColor = SKColors.Black; l.StrokeWidth = 1; });
            layer.Translate(0.5f, 1.25f);
            GroupLayer group = new("Group") { BlendMode = LayerBlendMode.Multiply, Opacity = 0.8f };
            group.Add(layer);
            PhotoDocument doc = new(size, size, 72, createBackground: false) { Title = "Test" };
            doc.Root.Add(new RasterLayer("Base", Surface(0, size, size)));
            doc.Root.Add(group);
            using SKBitmap flat = Compositor.Flatten(doc);
            w.Add("shape/moved_in_group", flat);
            doc.Dispose();
        }
    }

    public static IEnumerable<(string Name, TextLayer Layer)> TextLayers()
    {
        TextLayer T(Action<TextLayer> set)
        {
            TextLayer t = new("Text") { Text = "Hello, world", FontSize = 20, Position = new SKPoint(4, 3) };
            set(t);
            return t;
        }
        yield return ("point", T(_ => { }));
        yield return ("bold_italic", T(t => { t.Bold = true; t.Italic = true; t.Color = new SKColor(200, 40, 40); }));
        yield return ("center", T(t => { t.Alignment = TextAlignment.Center; t.Position = new SKPoint(60, 3); t.Text = "Ab\nlonger line"; }));
        yield return ("right", T(t => { t.Alignment = TextAlignment.Right; t.Position = new SKPoint(110, 3); t.Text = "Right\nr"; t.Leading = 1.5f; }));
        yield return ("paragraph", T(t => { t.Text = "The quick brown fox jumps over the lazy dog"; t.BoxSize = new SKSize(70, 60); t.FontSize = 12; }));
        yield return ("paragraph_center", T(t => { t.Text = "One two  three four"; t.BoxSize = new SKSize(50, 40); t.FontSize = 12; t.Alignment = TextAlignment.Center; }));
        yield return ("tracking", T(t => { t.Tracking = 150; t.Text = "Track"; }));
        yield return ("all_caps", T(t => { t.AllCaps = true; t.Text = "caps ß é"; t.FontSize = 16; }));
        yield return ("vertical", T(t => { t.Vertical = true; t.Text = "Vert\nAB"; t.FontSize = 14; }));
        yield return ("vertical_box", T(t => { t.Vertical = true; t.Text = "ABCDEFG"; t.BoxSize = new SKSize(40, 50); t.FontSize = 12; t.Tracking = 50; }));
        yield return ("underline_strike", T(t => { t.Underline = true; t.Strikethrough = true; t.FontSize = 18; }));
        yield return ("faux", T(t => { t.FauxBold = true; t.FauxItalic = true; t.FontSize = 18; }));
        yield return ("aliased", T(t => { t.AntiAlias = TextAntiAlias.None; t.FontSize = 18; }));
        yield return ("rotated", T(t => { t.Transform = SKMatrix.CreateRotationDegrees(15); t.Text = "Turn"; }));
        yield return ("empty", T(t => { t.Text = ""; }));
        yield return ("aliased_fractional", T(t => { t.AntiAlias = TextAntiAlias.None; t.FontSize = 12.5f; t.Text = "Fractional size"; }));
        yield return ("aliased_no_vdmx", T(t => { t.AntiAlias = TextAntiAlias.None; t.FontSize = 12.5f; t.FontFamily = "Candara"; t.Text = "Candara 12.5"; }));
        yield return ("other_font", T(t => { t.FontFamily = "Arial"; t.Text = "Arial text"; }));
    }

    public static string TextLayoutCases()
    {
        StringBuilder sb = new();
        foreach (var (name, t) in TextLayers())
        {
            using SKFont font = t.CreateFont();
            SKFontMetrics m = font.Metrics;
            sb.Append($"## {name}\nmetrics={F(m.Ascent)},{F(m.Descent)} measure={F(font.MeasureText(t.Text))}\n");
            foreach (var (text, origin, width) in t.Layout(font)) sb.Append($"run \"{text}\" {P(origin)} {F(width)}\n");
            sb.Append($"block={R(t.GetBlockBounds())} content={R(t.GetContentBounds())}\n");
        }
        return sb.ToString();
    }

    public static void TextRenderCases(PixelWriter w)
    {
        foreach (var (name, t) in TextLayers())
        {
            PhotoDocument doc = new(128, 64, 72, createBackground: false) { Title = "Test" };
            doc.Root.Add(t);
            using SKBitmap flat = Compositor.Flatten(doc);
            // Only the alpha, which is what the Rust test compares.
            byte[] rgba = Rgba(flat);
            w.Add($"text/{name}", flat.Width, flat.Height, Enumerable.Range(0, rgba.Length / 4).Select(i => rgba[i * 4 + 3]).ToArray());
            doc.Dispose();
        }
    }

    public static string PathHistoryCases()
    {
        StringBuilder sb = new();
        PhotoDocument doc = new(16, 16) { Title = "Test" };
        void Log(string label)
        {
            sb.Append($"## {label}\nhistory=[{string.Join(", ", doc.History.Entries.Select(e => e.Name))}] index={doc.History.Index}");
            sb.Append($" paths=[{string.Join(", ", doc.Paths.Select(p => p.Name))}] work={(doc.WorkPath != null ? doc.WorkPath.SubPaths.Count.ToString() : "-")}");
            sb.Append($" active={doc.ActivePath?.Name ?? "-"}\n");
        }
        doc.History.Initialize("Open");
        doc.WorkPath = SamplePath();
        doc.ActivePath = new NamedPath(ShareX.PhotoEditor.Localization.Strings.PathNames_WorkPath, doc.WorkPath);
        doc.History.Push("Work");
        Log("work");
        doc.Paths.Add(new NamedPath("Path 1", SamplePath()));
        doc.Paths.Add(new NamedPath("Path 2", new VectorPath()));
        doc.ActivePath = doc.Paths[1];
        doc.History.Push("Save");
        Log("saved");
        doc.History.Undo();
        Log("undo_saved");
        doc.History.Redo();
        Log("redo");
        doc.ActivePath = new NamedPath(ShareX.PhotoEditor.Localization.Strings.PathNames_WorkPath, doc.WorkPath);
        doc.History.JumpTo(0);
        Log("jump_start_from_work");
        doc.History.JumpTo(2);
        Log("jump_end");
        doc.ActivePath = doc.Paths[0];
        doc.History.Push("Edit");
        doc.History.Undo();
        Log("undo_keeps_saved");
        doc.ActivePath = new NamedPath(ShareX.PhotoEditor.Localization.Strings.PathNames_WorkPath, doc.WorkPath);
        doc.History.JumpTo(1);
        Log("jump_keeps_work");
        doc.Dispose();
        return sb.ToString();
    }
}
