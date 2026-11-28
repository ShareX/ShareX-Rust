// Parity cases for PE-03 part 7: the tool framework (ToolBase, ToolManager, ToolRegistry), DocumentView's geometry
// and the navigation, sampling and annotation tools. Writes tools_cases.txt (scripted pointer, key, option and
// prompt events, which the Rust test replays) and tools.txt (every tool's name, hint, cursor and shortcut; the view
// maths; and after each scripted step, the state the tools changed and the options bar). The Rust tests are
// crates/sharex-photo-editor/tests/tools.rs.
using System.Diagnostics;
using System.Globalization;
using System.Text;
using Avalonia;
using Avalonia.Controls;
using Avalonia.Input;
using Avalonia.Interactivity;
using ShareX.Icons;
using ShareX.PhotoEditor.Core;
using ShareX.PhotoEditor.Imaging;
using ShareX.PhotoEditor.Tools;
using ShareX.PhotoEditor.UI;
using SkiaSharp;
using static Fixtures;
using static Part7;

static class Part13
{
    public static string D(double v) => "d" + BitConverter.DoubleToInt64Bits(v).ToString("x16");

    static string Q(string? s) => s == null ? "-" : "\"" + s.Replace("\\", "\\\\").Replace("\"", "\\\"").Replace("\n", "\\n") + "\"";

    static string Hex(SKColor c) => $"{c.Red:x2}{c.Green:x2}{c.Blue:x2}{c.Alpha:x2}";

    /// <summary>A host that records what tools ask of it.</summary>
    sealed class TestHost : IEditorHost
    {
        public PhotoDocument? Document { get; set; }
        public DocumentView? View { get; set; }
        public EditorSettings Settings { get; } = new();
        public SKColor Foreground { get; set; } = SKColors.Black;
        public SKColor Background { get; set; } = SKColors.White;
        public GradientDefinition Gradient { get; set; } = GradientDefinition.CreateDefault(SKColors.Black, SKColors.White);
        public PatternDefinition? Pattern { get; set; }
        public List<PatternDefinition> Patterns { get; } = [];
        public List<BrushPreset> BrushPresets { get; } = [];
        public ToolManager Tools { get; set; } = null!;
        public Window Window => null!;
        public int Canvas, Overlay, Panels, Options, Messages;
        public string? Status, LastMessage;
        public (string Title, string Label, string Initial, bool Multiline)? Prompt;
        public TaskCompletionSource<string?>? Pending;

        public void InvalidateCanvas(SKRectI? area = null) => Canvas++;
        public void InvalidateOverlay() => Overlay++;
        public void RefreshPanels() => Panels++;
        public void RefreshOptions() => Options++;
        public void SetStatus(string? text) => Status = text;
        public SKBitmap GetSampleImage(bool allLayers) => Compositor.Flatten(Document!);
        public void BeginTextEditing(TextLayer layer, bool isNew) { }
        public void EndTextEditing(bool commit) { }
        public bool IsTextEditing => false;
        public Task RunBusyAsync(string message, Func<IProgress<float>?, Task> work) => work(null);
        public void ShowMessage(string text) { Messages++; LastMessage = text; }

        public Task<string?> PromptTextAsync(string title, string label, string initial, bool multiline = false)
        {
            Prompt = (title, label, initial, multiline);
            Pending = new TaskCompletionSource<string?>();
            return Pending.Task;
        }
    }

    /// <summary>The options bar's controls, flattened in order, the way tests/tools.rs flattens its options.</summary>
    static List<(Control Control, string Text)> Flatten(Panel root)
    {
        List<(Control, string)> list = [];
        void Walk(Control c)
        {
            string tip = ToolTip.GetTip(c) is string t ? Q(t) : "-";
            switch (c)
            {
                case Panel p:
                    foreach (Control child in p.Children) Walk(child);
                    break;
                case TextBlock tb:
                    list.Add((c, (tb.Classes.Contains("dim") ? "suffix " : "text ") + Q(tb.Text) + " tip=" + tip));
                    break;
                case NumericUpDown n:
                    list.Add((c, $"number {D((double)n.Minimum)} {D((double)n.Maximum)} {D((double)(n.Value ?? 0))} {n.FormatString} {D((double)n.Increment)} {D(n.Width)} tip={tip}"));
                    break;
                case CheckBox cb:
                    list.Add((c, $"check {Q(cb.Content as string)} {(cb.IsChecked == true ? 1 : 0)} tip={tip}"));
                    break;
                case ComboBox combo:
                    list.Add((c, $"combo {D(combo.Width)} {combo.SelectedIndex} [{string.Join("|", combo.Items.Cast<ComboBoxItem>().Select(i => i.Content as string))}] tip={tip}"));
                    break;
                case TextBox box:
                    list.Add((c, $"textbox {Q(box.Text)} {D(box.Width)}"));
                    break;
                case Button b when b.Content is IconView icon:
                    list.Add((c, $"icon {icon.Icon} tip={tip} active={(b.Classes.Contains("checked") ? 1 : 0)}"));
                    break;
                case Button b when b.Content is Border swatch:
                    list.Add((c, $"color {(swatch.Background is Avalonia.Media.ISolidColorBrush s ? $"{s.Color.R:x2}{s.Color.G:x2}{s.Color.B:x2}{s.Color.A:x2}" : "none")} tip={tip}"));
                    break;
                case Button b:
                    list.Add((c, $"button {Q(b.Content as string)} tip={tip}"));
                    break;
                case Border border when border.Classes.Contains("vsep"):
                    list.Add((c, "separator"));
                    break;
                default:
                    list.Add((c, "other " + c.GetType().Name));
                    break;
            }
        }
        Walk(root);
        return list;
    }

    /// <summary>The scripted cases: one scenario a line, steps separated by `;`.</summary>
    public static readonly string[] Scenarios =
    [
        // The view.
        "doc 300 200; viewport 800 600 1; dumpview; fit; dumpview; initial; dumpview; fill; dumpview; actual; dumpview",
        "doc 3000 2000; viewport 800 600 1.25; initial; dumpview; zoomstep 1 400 300; dumpview; zoomstep 1 10 10; dumpview; zoomstep 0 700 500; dumpview; zoomat 3.7 123.5 456.25; dumpview",
        "doc 64 48; viewport 640 480 1.5; view 3 90 12.5 -7.25; dumpview; view 2.5 45 0 0; dumpview; view 0.37 270 3 4; dumpview; view 1 180 0.5 0.5; dumpview",
        // Hand.
        "doc 64 48; viewport 640 480 1; tool Hand; options; down 100 100 - 1 1; move 130 90 - 1 1; move 160 120 - 1 1; up 160 120 - 1 1; down 10 10 - 2 1; up 10 10 - 2 1",
        "doc 64 48; viewport 640 480 1; tool Hand; option actual 0 click; option fit 1 click; option fill 2 click",
        // Rotate View.
        "doc 64 48; viewport 640 480 1; tool RotateView; options; down 400 240 - 1 1; move 320 340 - 1 1; options; move 250 200 S 1 1; up 250 200 S 1 1; options; key Escape -",
        "doc 64 48; viewport 640 480 1; tool RotateView; option rotation 1 n:30; option rotation 1 n:-200; option reset 4 click; key Enter -",
        // Zoom.
        "doc 64 48; viewport 640 480 1; tool Zoom; options; down 300 200 - 1 1; up 301 201 - 1 1; down 300 200 A 1 1; up 300 200 A 1 1; down 200 200 - 1 1; move 260 220 - 1 1; move 150 220 - 1 1; up 150 220 - 1 1",
        "doc 64 48; viewport 640 480 1; tool Zoom; option scrubby 2 b:0; options; down 250 150 - 1 1; move 400 300 - 1 1; up 400 300 - 1 1; option in 0 click; option out 1 click; option actual 3 click",
        // Eyedropper.
        "doc 32 24; viewport 320 240 1; view 4 0 0 0; tool Eyedropper; options; down 100 100 - 1 1; move 130 120 - 1 1; up 130 120 - 1 1; down 160 120 A 1 1; up 160 120 A 1 1; down 5 5 - 1 1; down 100 100 - 1 0",
        "doc 32 24; viewport 320 240 1; view 4 0 0 0; tool Eyedropper; option size 1 i:2; option layers 3 i:0; option ring 4 b:0; options; down 150 110 - 1 1; up 150 110 - 1 1; option size 1 i:6; down 150 110 - 1 1",
        // Color Sampler.
        "doc 32 24; viewport 320 240 1; view 4 0 0 0; tool ColorSampler; options; down 100 100 - 1 1; up 100 100 - 1 1; down 200 150 - 1 1; up 200 150 - 1 1; down 102 99 - 1 1; move 120 140 - 1 1; up 120 140 - 1 1; down 120 141 A 1 1; options; option clear 2 click; option clear 2 click",
        "doc 32 24; viewport 320 240 1; view 4 0 0 0; tool ColorSampler; down 10 10 - 1 1; down 30 10 - 1 1; down 50 10 - 1 1; down 70 10 - 1 1; down 90 10 - 1 1; down 110 10 - 1 1; down 130 10 - 1 1; down 150 10 - 1 1; down 170 10 - 1 1; down 190 10 - 1 1; down 210 10 - 1 1; option size 1 i:2; options",
        // Note.
        "doc 32 24; viewport 320 240 1; view 4 0 0 0; tool Note; options; down 100 100 - 1 1; answer Hello; down 104 104 - 1 1; up 104 104 - 1 1; answer Edited; down 104 104 - 1 1; move 160 140 - 1 1; up 160 140 - 1 1; down 30 30 - 1 1; cancel; down 162 142 A 1 1",
        "doc 32 24; viewport 320 240 2; view 4 0 0 0; tool Note; option author 1 t:Someone; down 60 60 - 1 1; answer First; down 61 61 - 1 1; up 61 61 - 1 1; cancel; option clear 3 click; options",
        // Count.
        "doc 32 24; viewport 320 240 1; view 4 0 0 0; tool Count; options; down 100 100 - 1 1; up 100 100 - 1 1; down 140 100 - 1 1; up 140 100 - 1 1; down 101 101 - 1 1; move 180 180 - 1 1; up 180 180 - 1 1; options; option add 3 click; options; down 60 60 - 1 1; options; option group 2 i:0; options; option marker 6 n:7; option label 10 n:20; options; option clear 13 click; options; down 140 100 A 1 1; options",
    ];

    /// <summary>The manager's cases, over every C# tool.</summary>
    public static readonly string[] ManagerScenarios =
    [
        "dump; select Zoom; dump; select Hand; dump; select Zoom; dump",
        "shortcut I -; dump; shortcut I -; dump; shortcut I S; dump; shortcut I S; dump; shortcut I S; dump; shortcut I S; dump; shortcut I S; dump; shortcut I S; dump",
        "shortcut B -; dump; shortcut M S; dump; shortcut M S; dump; shortcut M S; dump; shortcut X -; dump; shortcut B C; dump; shortcut H -; dump; shortcut R -; dump; shortcut Z -; dump; shortcut H S; dump",
        "select Pencil; dump; shortcut E -; dump; shortcut B -; dump; select Lasso; shortcut L S; dump; shortcut L -; dump",
        "layout Zoom,Hand/Eyedropper,Count,Nope,Zoom/Brush | Ruler,Note; dump; shortcut I -; dump; shortcut I S; dump",
        "layout | Hand,RotateView,Zoom,Move; dump; layout | ; dump; layout Brush | ; dump",
    ];

    /// <summary>The options bar's controls need Avalonia's platform services (cursors, geometry): set it up without
    /// starting an application.</summary>
    static void SetupAvalonia()
    {
        if (Application.Current == null) AppBuilder.Configure<Application>().UsePlatformDetect().SetupWithoutStarting();
    }

    public static void Write(string output)
    {
        SetupAvalonia();
        StringBuilder sb = new();
        TestHost host = new();
        ToolManager manager = new(host);
        host.Tools = manager;
        foreach (ToolBase tool in manager.All.OrderBy(t => t.Id))
        {
            char? key = ToolManager.GetShortcut(tool.Id);
            sb.Append($"tool {tool.Id} name={Q(tool.Name)} hint={Q(tool.Hint)} cursor={tool.Cursor} shortcut={(key is char k ? k.ToString() : "-")}\n");
        }

        // DragRect and Constrain45.
        foreach ((float x0, float y0, float x1, float y1) in new[] { (10f, 10f, 30f, 25f), (30f, 25f, 10f, 10f), (5.5f, 5f, 5.5f, 9f), (0f, 0f, -7f, 3f), (1f, 2f, 1f, 2f) })
        {
            foreach ((bool square, bool center) in new[] { (false, false), (true, false), (false, true), (true, true) })
            {
                SKRect r = (SKRect)typeof(ToolBase).GetMethod("DragRect", System.Reflection.BindingFlags.NonPublic | System.Reflection.BindingFlags.Static)!.Invoke(null, [new SKPoint(x0, y0), new SKPoint(x1, y1), square, center])!;
                sb.Append($"dragrect {Bits(x0, y0, x1, y1)} {(square ? 1 : 0)}{(center ? 1 : 0)}: {Bits(r.Left, r.Top, r.Right, r.Bottom)}\n");
            }
            SKPoint c = (SKPoint)typeof(ToolBase).GetMethod("Constrain45", System.Reflection.BindingFlags.NonPublic | System.Reflection.BindingFlags.Static)!.Invoke(null, [new SKPoint(x0, y0), new SKPoint(x1, y1)])!;
            sb.Append($"constrain {Bits(x0, y0, x1, y1)}: {Bits(c.X, c.Y)}\n");
        }

        StringBuilder cases = new();
        for (int n = 0; n < Scenarios.Length; n++)
        {
            cases.Append($"tools {n}|{Scenarios[n]}\n");
            RunTools(n, Scenarios[n], sb);
        }
        for (int n = 0; n < ManagerScenarios.Length; n++)
        {
            cases.Append($"manager {n}|{ManagerScenarios[n]}\n");
            RunManager(n, ManagerScenarios[n], sb);
        }
        File.WriteAllText(Path.Combine(output, "tools_cases.txt"), cases.ToString());
        File.WriteAllText(Path.Combine(output, "tools.txt"), sb.ToString().ReplaceLineEndings("\n"));
    }

    static KeyModifiers Mods(string m) =>
        (m.Contains('S') ? KeyModifiers.Shift : 0) | (m.Contains('C') ? KeyModifiers.Control : 0) | (m.Contains('A') ? KeyModifiers.Alt : 0);

    static void RunTools(int n, string script, StringBuilder sb)
    {
        TestHost host = new();
        ToolManager manager = new(host);
        host.Tools = manager;
        ((NoteTool)manager.Get(ToolId.Note)).Author = "Tester";
        ToolBase? tool = null;
        int step = 0;
        foreach (string raw in script.Split(';'))
        {
            string[] a = raw.Trim().Split(' ');
            DocumentView view = host.View!;
            string? extra = null;
            switch (a[0])
            {
                case "doc":
                    {
                        int w = int.Parse(a[1]), h = int.Parse(a[2]);
                        PhotoDocument doc = new(w, h, 72, createBackground: false) { Title = "Test" };
                        doc.Root.Add(Raster("Base", 0, w, h));
                        doc.ActiveLayer = doc.Root.Children[0];
                        doc.History.Initialize("Open");
                        host.Document = doc;
                        host.View = new DocumentView(doc);
                        continue;
                    }
                case "viewport":
                    view.Viewport = new Size(double.Parse(a[1], CultureInfo.InvariantCulture), double.Parse(a[2], CultureInfo.InvariantCulture));
                    view.RenderScaling = double.Parse(a[3], CultureInfo.InvariantCulture);
                    continue;
                case "view":
                    view.Zoom = double.Parse(a[1], CultureInfo.InvariantCulture);
                    view.Rotation = double.Parse(a[2], CultureInfo.InvariantCulture);
                    view.Pan = new Vector(double.Parse(a[3], CultureInfo.InvariantCulture), double.Parse(a[4], CultureInfo.InvariantCulture));
                    break;
                case "fit": view.FitOnScreen(); break;
                case "initial": view.FitInitial(); break;
                case "fill": view.FillScreen(); break;
                case "actual": view.ActualPixels(); break;
                case "zoomstep": view.ZoomStep(a[1] == "1", new Point(double.Parse(a[2], CultureInfo.InvariantCulture), double.Parse(a[3], CultureInfo.InvariantCulture))); break;
                case "zoomat": view.ZoomAt(double.Parse(a[1], CultureInfo.InvariantCulture), new Point(double.Parse(a[2], CultureInfo.InvariantCulture), double.Parse(a[3], CultureInfo.InvariantCulture))); break;
                case "dumpview":
                    {
                        StringBuilder v = new();
                        foreach ((float x, float y) in new[] { (0f, 0f), (12.5f, 7.25f), (view.Document.Width, view.Document.Height), (-3f, 100f) })
                        {
                            Point s = view.DocToScreen(new SKPoint(x, y));
                            SKPoint back = view.ScreenToDoc(s);
                            v.Append($" {D(s.X)},{D(s.Y)}>{Bits(back.X)},{Bits(back.Y)}");
                        }
                        SKPoint d = view.ScreenToDoc(new Point(100.5, 33.25));
                        extra = $"points{v} screen {Bits(d.X)},{Bits(d.Y)}";
                        break;
                    }
                case "tool": tool = manager.Get(Enum.Parse<ToolId>(a[1])); continue;
                case "down" or "move" or "up":
                    {
                        Point screen = new(double.Parse(a[1], CultureInfo.InvariantCulture), double.Parse(a[2], CultureInfo.InvariantCulture));
                        ToolInput input = new()
                        {
                            Doc = view.ScreenToDoc(screen),
                            Screen = screen,
                            Modifiers = Mods(a[3]),
                            ClickCount = int.Parse(a[4]),
                            LeftButton = a[5] == "1",
                            IsPressed = a[0] != "up" && a[5] == "1"
                        };
                        if (a[0] == "down") tool!.PointerDown(input);
                        else if (a[0] == "move") tool!.PointerMove(input);
                        else tool!.PointerUp(input);
                        break;
                    }
                case "key":
                    extra = "used=" + (tool!.KeyDown(Enum.Parse<Key>(a[1]), Mods(a[2])) ? 1 : 0);
                    break;
                case "option":
                    {
                        OptionsBuilder builder = new(host);
                        tool!.BuildOptions(builder);
                        var (c, text) = Flatten(builder.Root)[int.Parse(a[2])];
                        string value = a[3];
                        // The case names the control by its place in the bar; the kinds must agree.
                        string kind = value == "click" ? "button" : value[0] switch { 'n' => "number", 'b' => "check", 'i' => "combo", _ => "textbox" };
                        if (!text.StartsWith(kind) && !(kind == "button" && text.StartsWith("icon"))) throw new InvalidOperationException($"{raw}: control {a[2]} is {text}");
                        switch (c)
                        {
                            case NumericUpDown box: box.Value = decimal.Parse(value[2..], CultureInfo.InvariantCulture); break;
                            case CheckBox box: box.IsChecked = value == "b:1"; break;
                            case ComboBox box: box.SelectedIndex = int.Parse(value[2..]); break;
                            case TextBox box: box.Text = value[2..]; break;
                            case Button button: button.RaiseEvent(new RoutedEventArgs(Button.ClickEvent)); break;
                        }
                        // A text box reports its change through the dispatcher.
                        Avalonia.Threading.Dispatcher.UIThread.RunJobs();
                        break;
                    }
                case "options":
                    {
                        OptionsBuilder builder = new(host);
                        tool!.BuildOptions(builder);
                        extra = "options " + string.Join(" / ", Flatten(builder.Root).Select(f => f.Text));
                        break;
                    }
                case "answer": host.Prompt = null; host.Pending!.SetResult(raw.Trim()[7..]); break;
                case "cancel": host.Prompt = null; host.Pending!.SetResult(null); break;
            }
            PhotoDocument d0 = host.Document!;
            sb.Append($"tools {n}.{step++} {raw.Trim()}: cursor={tool?.Cursor.ToString() ?? "-"} view={D(view.Zoom)},{D(view.Rotation)},{D(view.Pan.X)},{D(view.Pan.Y)}");
            sb.Append($" fg={Hex(host.Foreground)} bg={Hex(host.Background)} status={Q(host.Status)} msg={host.Messages}:{Q(host.LastMessage)}");
            sb.Append($" counts={host.Canvas},{host.Overlay},{host.Panels},{host.Options}");
            sb.Append($" samplers=[{string.Join(";", d0.Samplers.Select(p => Bits(p.Position.X, p.Position.Y)))}]");
            sb.Append($" marks=[{string.Join(";", d0.Counts.Select(c => $"{Bits(c.Position.X, c.Position.Y)},{c.Group}"))}] active={d0.ActiveCountGroup}");
            sb.Append($" groups=[{string.Join(";", d0.CountGroups.Select(g => $"{Q(g.Name)},{Hex(g.Color)},{Bits(g.MarkerSize)},{Bits(g.LabelSize)}"))}]");
            sb.Append($" notes=[{string.Join(";", d0.Notes.Select(o => $"{Bits(o.Position.X, o.Position.Y)},{Q(o.Author)},{Q(o.Text)},{Hex(o.Color)}"))}]");
            sb.Append($" history={d0.History.Entries.Count}:{d0.History.Index}:{Q(d0.History.Current?.Name)}");
            sb.Append($" prompt={(host.Prompt is var (t, l, i, m) ? $"{Q(t)},{Q(l)},{Q(i)},{(m ? 1 : 0)}" : "-")}");
            if (extra != null) sb.Append(' ').Append(extra);
            sb.Append('\n');
        }
    }

    static void RunManager(int n, string script, StringBuilder sb)
    {
        TestHost host = new();
        host.Document = new PhotoDocument(32, 24, 72, createBackground: false);
        host.View = new DocumentView(host.Document);
        ToolManager manager = new(host);
        host.Tools = manager;
        int step = 0;
        foreach (string raw in script.Split(';'))
        {
            string[] a = raw.Trim().Split(' ');
            switch (a[0])
            {
                case "select": manager.Select(Enum.Parse<ToolId>(a[1])); continue;
                case "shortcut":
                    {
                        bool used = manager.HandleShortcut(Enum.Parse<Key>(a[1]), Mods(a[2]));
                        sb.Append($"manager {n}.{step++} {raw.Trim()}: used={(used ? 1 : 0)}\n");
                        continue;
                    }
                case "layout":
                    {
                        string[] parts = raw.Trim()[7..].Split('|');
                        EditorSettings settings = new()
                        {
                            Toolbar = parts[0].Trim().Length == 0 ? [] : parts[0].Trim().Split('/').Select(g => new ToolbarGroupLayout { Tools = g.Split(',').ToList() }).ToList(),
                            HiddenTools = parts[1].Trim().Length == 0 ? [] : parts[1].Trim().Split(',').ToList()
                        };
                        manager.ApplyLayout(settings);
                        continue;
                    }
                case "dump":
                    sb.Append($"manager {n}.{step++} dump: active={manager.Active.Id} previous={manager.Previous?.Id.ToString() ?? "-"} groups=");
                    sb.Append(string.Join(" ", manager.Groups.Select(g => $"[{Q(g.Name)}:{g.Current.Id}:{string.Join(",", g.Tools.Select(t => t.Id))}]")));
                    sb.Append('\n');
                    continue;
            }
        }
    }
}

/// <summary>Tool timings at 1920 x 1080: `regenerate.sh bench tools`.</summary>
static class Part13Bench
{
    public static void Run()
    {
        const int w = 1920, h = 1080;
        using PixelSurface image = Surface(0, w, h);
        foreach (int size in new[] { 1, 11, 101 })
        {
            Stopwatch sw = Stopwatch.StartNew();
            SKColor c = default;
            for (int i = 0; i < 1000; i++) c = ImageOps.SampleAverage(image.Bitmap, 900 + i % 50, 500 + i % 30, size);
            Console.WriteLine($"eyedropper sample {size} x {size}, 1000 times: {sw.Elapsed.TotalMilliseconds:0.0} ms ({c})");
        }
        PhotoDocument doc = new(w, h, 72, createBackground: false);
        DocumentView view = new(doc) { Viewport = new Size(1600, 900), RenderScaling = 1.25, Zoom = 0.37, Rotation = 90 };
        Stopwatch t = Stopwatch.StartNew();
        double sum = 0;
        for (int i = 0; i < 100000; i++) sum += view.ScreenToDoc(new Point(i % 1600, i % 900)).X;
        Console.WriteLine($"view screen to document, 100000 points: {t.Elapsed.TotalMilliseconds:0.0} ms ({sum:0})");
    }
}
