// Parity cases for the project file (ProjectSerializer, PE-01 part 5). The C# core saves a document using every layer
// kind and item to project_cs.sxpe and dumps what it loads back; it also dumps what it loads from project_rs.sxpe,
// which the Rust example `write_project_golden` writes from the same document. The Rust tests load both files and
// compare their dumps (crates/sharex-photo-editor/tests/project.rs).
using System.Text;
using ShareX.PhotoEditor.Core;
using ShareX.PhotoEditor.Imaging;
using SkiaSharp;
using static Fixtures;

static class Part5
{
    const int W = 20, H = 14;

    static string P(SKPoint p) => $"{F(p.X)},{F(p.Y)}";

    static string R(SKRect r) => $"{F(r.Left)},{F(r.Top)},{F(r.Right)},{F(r.Bottom)}";

    static string RI(SKRectI r) => $"{r.Left},{r.Top},{r.Right},{r.Bottom}";

    static string M(SKMatrix m) => string.Join(",", m.Values.Select(F));

    static string C(SKColor c) => ColorMath.ToHex(c, true);

    static string C(SKColor? c) => c is SKColor v ? C(v) : "-";

    static string Values(Dictionary<string, float>? v) => v == null ? "-" : string.Join(";", v.Select(p => $"{p.Key}={F(p.Value)}"));

    public static PhotoDocument Build()
    {
        PhotoDocument doc = new(W, H, 96, createBackground: false) { Title = "Test" };
        doc.Root.Add(new RasterLayer("Background", Surface(2, W, H), default) { IsBackground = true, LockPosition = true, LockTransparency = true });
        RasterLayer paint = new("Paint", Surface(0, 9, 7), new SKPointI(6, 4))
        {
            Mask = Mask(1, W, H), MaskEnabled = false, Opacity = 0.6f, FillOpacity = 0.8f, BlendMode = LayerBlendMode.Multiply, LinkId = 3, LabelColor = new SKColor(200, 30, 60),
            Style = new LayerStyle { DropShadow = true, ShadowColor = new SKColor(10, 20, 30, 200), ShadowAngle = 45, Stroke = true, StrokeSize = 2.5f, StrokePosition = StrokePosition.Center, InnerShadow = true }
        };
        doc.Root.Add(paint);
        doc.Root.Add(new RasterLayer("Clipped", Surface(1, 6, 5), new SKPointI(-2, 10)) { IsClipped = true, LockPixels = true });
        doc.Root.Add(new ShapeLayer("Shape", Part2.SamplePath()) { FillColor = new SKColor(20, 120, 220, 180), StrokeColor = SKColors.Gold, StrokeWidth = 3, StrokeAlignment = StrokePosition.Center, Dashed = true });
        doc.Root.Add(new TextLayer("Text")
        {
            Text = "Héllo \"wörld\"\nline two", FontFamily = "Arial", Bold = true, FauxItalic = true, Underline = true, AllCaps = true, FontSize = 18.5f,
            Color = new SKColor(250, 10, 90, 230), Alignment = TextAlignment.Center, Position = new SKPoint(3, 2), BoxSize = new SKSize(14, 9), Tracking = 0.25f, Leading = 1.5f,
            AntiAlias = TextAntiAlias.Crisp, Transform = SKMatrix.CreateRotationDegrees(15)
        });
        SmartObjectLayer smart = new("Smart", Surface(1, 8, 8)) { Transform = new SKMatrix(1.2f, 0.1f, 3, -0.2f, 0.9f, 2, 0, 0, 1) };
        SmartFilterRecipe blur = new() { Kind = "filter", Id = "Blur|Gaussian Blur", Values = new() { ["radius"] = 3.5f }, Seed = 7, Foreground = SKColors.Red, Background = new SKColor(1, 2, 3, 4), Library = new() { ["mode"] = "fast", ["note"] = "a \"quoted\" value" } };
        AdjustmentSettings bc = new(AdjustmentKind.BrightnessContrast);
        bc.Values["brightness"] = 12; bc.Values["contrast"] = -7.5f;
        SmartFilterRecipe adjust = new() { Kind = "adjustment", Adjustment = bc };
        smart.Filters.Add(SmartFilterFactory.Restore("Gaussian Blur", "blur-1", true, blur)!);
        smart.Filters.Add(SmartFilterFactory.Restore("Brightness/Contrast", "bc-2", false, adjust)!);
        doc.Root.Add(smart);
        doc.Root.Add(new FrameLayer("Frame", new SKRect(2, 3, 12, 9), true) { ContentRect = new SKRect(1, 2, 13, 11), Content = Surface(0, 6, 4), StrokeColor = SKColors.Teal, StrokeWidth = 1.5f });
        GradientDefinition plain = Part3.Gradient(GradientType.Radial, true, 30);
        plain.Dither = false;
        doc.Root.Add(new FillLayer("Gradient fill") { FillKind = FillKind.Gradient, Gradient = plain });
        doc.Root.Add(new FillLayer("Pattern fill") { FillKind = FillKind.Pattern, Pattern = new PatternDefinition("Dots", Surface(0, 5, 4).Bitmap), PatternScale = 1.75f, Opacity = 0.5f });
        AdjustmentSettings curves = new(AdjustmentKind.Curves);
        curves.Curves[1] = [new SKPoint(0, 10), new SKPoint(128, 140.5f), new SKPoint(255, 240)];
        curves.Curves[3] = null!;
        doc.Root.Add(new AdjustmentLayer("Curves", curves));
        AdjustmentSettings map = new(AdjustmentKind.GradientMap) { Gradient = Part3.Gradient(GradientType.Linear, false, 0), Color = new SKColor(5, 6, 7) };
        map.SampleColors.Add(new SKColor(1, 2, 3)); map.ExcludedColors.Add(new SKColor(9, 8, 7, 6));
        map.Lut = new ColorLut { Name = "Tiny", Size = 2, Data = Enumerable.Range(0, 24).Select(i => (byte)(i * 11)).ToArray(), DomainMin = [0, 0.1f, 0], DomainMax = [1, 1, 0.9f] };
        doc.Root.Add(new AdjustmentLayer("Gradient map", map) { Visible = false });
        GroupLayer art = new("Art") { ArtboardBounds = new SKRectI(2, 2, 12, 10), ArtboardBackground = new SKColor(240, 240, 200), BlendMode = LayerBlendMode.Normal };
        art.Add(new RasterLayer("Inner", Surface(1, 6, 6), new SKPointI(3, 3)));
        GroupLayer closed = new("Closed") { Expanded = false };
        closed.Add(new RasterLayer("Deep", Surface(2, 4, 3), new SKPointI(1, 1)) { BlendMode = LayerBlendMode.Screen });
        art.Add(closed);
        doc.Root.Add(art);
        doc.SetSelectionLive(Mask(0, W, H));
        doc.Channels.Add(new AlphaChannel("Alpha 1", Mask(1, W, H)));
        doc.Channels.Add(new AlphaChannel("Alpha 2", Mask(0, W, H)));
        doc.Guides.Add(new Guide(true, 5.5f));
        doc.Guides.Add(new Guide(false, 7));
        doc.Notes.Add(new NoteItem { Position = new SKPoint(4.5f, 3), Author = "Tester", Text = "A note", Color = new SKColor(1, 200, 3) });
        doc.CountGroups.Add(new CountGroup { Name = "Second", Color = SKColors.Purple, MarkerSize = 9, LabelSize = 14, Visible = false });
        doc.Counts.Add(new CountItem { Position = new SKPoint(11, 6.25f), Group = 1 });
        doc.Counts.Add(new CountItem { Position = new SKPoint(2, 2), Group = 0 });
        doc.Samplers.Add(new ColorSamplerPoint { Position = new SKPoint(17, 12) });
        doc.Slices.Add(new SliceItem { Bounds = new SKRectI(1, 1, 8, 6), Name = "S", UserSlice = false, Url = "https://example.com" });
        doc.Paths.Add(new NamedPath("Path 1", Part2.SamplePath()));
        VectorPath work = Part2.SamplePath();
        work.FillType = SKPathFillType.EvenOdd;
        doc.WorkPath = work;
        doc.ActiveLayer = smart;
        return doc;
    }

    /// <summary>Everything a project stores, the same as the Rust tests print.</summary>
    public static string DumpProject(PhotoDocument doc)
    {
        StringBuilder sb = new();
        sb.Append(Dump.Document(doc));
        sb.Append($"active={Dump.Name(doc.ActiveLayer)}\n");
        foreach (Layer l in doc.Root.Descendants())
        {
            sb.Append($"- \"{l.Name}\" label={C(l.LabelColor)}");
            if (l.Style is LayerStyle st)
            {
                sb.Append($" style={C(st.ShadowColor)},{F(st.ShadowOpacity)},{F(st.ShadowAngle)},{F(st.ShadowDistance)},{F(st.ShadowSize)};{C(st.StrokeColor)},{F(st.StrokeOpacity)},{st.StrokePosition};");
                sb.Append($"{C(st.GlowColor)},{F(st.GlowOpacity)},{F(st.GlowSize)};{C(st.OverlayColor)},{F(st.OverlayOpacity)};{C(st.InnerShadowColor)},{F(st.InnerShadowOpacity)},{F(st.InnerShadowDistance)},{F(st.InnerShadowSize)}");
            }
            switch (l)
            {
                case TextLayer t:
                    sb.Append($" text=\"{t.Text.Replace("\n", "\\n")}\" font={t.FontFamily} {Dump.B(t.Bold)}{Dump.B(t.Italic)}{Dump.B(t.FauxBold)}{Dump.B(t.FauxItalic)}{Dump.B(t.Underline)}{Dump.B(t.Strikethrough)}{Dump.B(t.AllCaps)}");
                    sb.Append($" size={F(t.FontSize)} color={C(t.Color)} align={t.Alignment} vertical={Dump.B(t.Vertical)} pos={P(t.Position)} box={F(t.BoxSize.Width)},{F(t.BoxSize.Height)}");
                    sb.Append($" tracking={F(t.Tracking)} leading={F(t.Leading)} aa={t.AntiAlias} transform={M(t.Transform)}");
                    break;
                case ShapeLayer s:
                    sb.Append($" fill={C(s.FillColor)} stroke={C(s.StrokeColor)} width={F(s.StrokeWidth)} align={s.StrokeAlignment} dashed={Dump.B(s.Dashed)}\n");
                    sb.Append(Part2.DumpPath(s.Path).TrimEnd('\n'));
                    break;
                case GroupLayer g:
                    sb.Append($" artboardBackground={C(g.ArtboardBackground)}");
                    break;
                case FillLayer f:
                    sb.Append($" tile={(f.Pattern != null ? $"{f.Pattern.Tile.Width}x{f.Pattern.Tile.Height}:{Hash(Rgba(f.Pattern.Tile))}" : "-")} dither={Dump.B(f.Gradient.Dither)}");
                    break;
                case SmartObjectLayer so:
                    foreach (SmartFilter filter in so.Filters)
                    {
                        SmartFilterRecipe? r = filter.Recipe;
                        sb.Append($" [{filter.Name}|{filter.Key}|{Dump.B(filter.Enabled)}|{r?.Kind}|{r?.Id}|{Values(r?.Values)}|{r?.Seed}|{(r != null ? C(r.Foreground) : "-")}|{(r != null ? C(r.Background) : "-")}|{(r?.Adjustment != null ? Adjustment(r.Adjustment) : "-")}|{(r?.Library != null ? string.Join(";", r.Library.Select(p => $"{p.Key}={p.Value}")) : "-")}]");
                    }
                    break;
                case FrameLayer fr:
                    sb.Append($" frame={R(fr.Frame)} ellipse={Dump.B(fr.Ellipse)} content={(fr.Content != null ? $"{fr.Content.Width}x{fr.Content.Height}:{Hash(Rgba(fr.Content.Bitmap))}" : "-")} rect={R(fr.ContentRect)} stroke={C(fr.StrokeColor)},{F(fr.StrokeWidth)}");
                    break;
                case AdjustmentLayer a:
                    sb.Append($" {Adjustment(a.Settings)}");
                    break;
            }
            sb.Append('\n');
        }
        foreach (AlphaChannel c in doc.Channels) sb.Append($"channel {c.Name} {Hash(MaskBytes(c.Mask))}\n");
        foreach (Guide g in doc.Guides) sb.Append($"guide {Dump.B(g.Horizontal)} {F(g.Position)}\n");
        foreach (NoteItem n in doc.Notes) sb.Append($"note {P(n.Position)} {n.Author} {n.Text} {C(n.Color)}\n");
        foreach (CountItem c in doc.Counts) sb.Append($"count {P(c.Position)} {c.Group}\n");
        foreach (CountGroup g in doc.CountGroups) sb.Append($"group {g.Name} {C(g.Color)} {F(g.MarkerSize)} {F(g.LabelSize)} {Dump.B(g.Visible)}\n");
        foreach (ColorSamplerPoint s in doc.Samplers) sb.Append($"sampler {P(s.Position)}\n");
        foreach (SliceItem s in doc.Slices) sb.Append($"slice {RI(s.Bounds)} {s.Name} {Dump.B(s.UserSlice)} {s.Url}\n");
        foreach (NamedPath p in doc.Paths) sb.Append($"path {p.Name}\n").Append(Part2.DumpPath(p.Path));
        if (doc.WorkPath != null) sb.Append("work path\n").Append(Part2.DumpPath(doc.WorkPath));
        return sb.ToString();
    }

    static string Adjustment(AdjustmentSettings a)
    {
        string curves = string.Join("/", a.Curves.Select(c => c == null ? "null" : string.Join(" ", c.Select(P))));
        string lut = a.Lut == null ? "-" : $"{a.Lut.Name},{a.Lut.Size},{Hash(a.Lut.Data)},{string.Join(" ", a.Lut.DomainMin.Select(F))},{string.Join(" ", a.Lut.DomainMax.Select(F))}";
        return $"kind={a.Kind} values={Values(a.Values)} curves={curves} color={C(a.Color)} gradient={(a.Gradient != null ? Dump.Gradient(a.Gradient) + "/" + Dump.B(a.Gradient.Dither) : "-")} lut={lut} samples={string.Join(" ", a.SampleColors.Select(C))} excluded={string.Join(" ", a.ExcludedColors.Select(C))}";
    }

    public static void Write(string output)
    {
        string cs = Path.Combine(output, "project_cs.sxpe");
        using (PhotoDocument doc = Build()) ProjectSerializer.Save(doc, cs);
        using (PhotoDocument loaded = ProjectSerializer.Load(cs)) File.WriteAllText(Path.Combine(output, "project_cs.txt"), DumpProject(loaded).ReplaceLineEndings("\n"));
        string rs = Path.Combine(output, "project_rs.sxpe");
        if (File.Exists(rs))
        {
            using PhotoDocument loaded = ProjectSerializer.Load(rs);
            File.WriteAllText(Path.Combine(output, "project_rs.txt"), DumpProject(loaded).ReplaceLineEndings("\n"));
        }
    }
}
