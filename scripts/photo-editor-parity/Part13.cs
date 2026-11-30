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
using Avalonia.VisualTree;
using Avalonia.LogicalTree;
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
    internal sealed class TestHost : IEditorHost
    {
        public PhotoDocument? Document { get; set; }
        public DocumentView? View { get; set; }
        public EditorSettings Settings { get; } = new();
        public SKColor Foreground { get; set; } = SKColors.Black;
        public SKColor Background { get; set; } = SKColors.White;
        public GradientDefinition Gradient { get; set; } = GradientDefinition.CreateDefault(SKColors.Black, SKColors.White);
        public PatternDefinition? Pattern { get; set; }
        public List<PatternDefinition> Patterns { get; } = [new PatternDefinition("Test", Surface(1, 7, 5).Bitmap)];
        public List<BrushPreset> BrushPresets { get; } = BrushPreset.CreateDefaults();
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
        // The document side of the window's in-place text editing (PhotoEditorWindow.TextEditing.cs), which the Rust
        // core has as `TextEditing`; the text box is the window's.
        public TextLayer? Editing;
        public bool EditingIsNew, EditingWasVisible;
        public TextLayer? EditingOriginal;

        public void BeginTextEditing(TextLayer layer, bool isNew)
        {
            if (IsTextEditing) EndTextEditing(true);
            Editing = layer;
            EditingIsNew = isNew;
            EditingOriginal = new TextLayer("original");
            layer.CopyTextPropertiesTo(EditingOriginal);
            bool inline = !layer.Vertical && layer.Transform.IsIdentity;
            EditingWasVisible = layer.Visible;
            if (inline) layer.Visible = false;
            RefreshOptions();
            InvalidateCanvas();
            SetStatus(ShareX.PhotoEditor.Localization.Strings.TextEditing_Hint);
        }

        public void EndTextEditing(bool commit)
        {
            TextLayer? layer = Editing;
            if (layer == null) return;
            Editing = null;
            layer.Visible = EditingWasVisible;
            PhotoDocument? doc = Document;
            if (doc != null)
            {
                if (Tools.Active is TypeTool { IsMask: true } maskTool && maskTool.FinishMaskEditing(layer, commit))
                {
                }
                else if (!commit)
                {
                    if (EditingIsNew) doc.RemoveLayer(layer);
                    else if (EditingOriginal != null) EditingOriginal.CopyTextPropertiesTo(layer);
                    layer.Invalidate();
                }
                else if (string.IsNullOrWhiteSpace(layer.Text))
                {
                    if (EditingIsNew) doc.RemoveLayer(layer);
                    else doc.History.Push(ShareX.PhotoEditor.Localization.Strings.PropertiesPanel_EditTypeLayer);
                }
                else
                {
                    if (EditingIsNew || layer.Name == ShareX.PhotoEditor.Localization.Strings.LayerNames_NewTypeLayer) layer.Name = layer.Text.Split('\n')[0].Trim() is { Length: > 0 } first ? first[..Math.Min(first.Length, 32)] : ShareX.PhotoEditor.Localization.Strings.LayerNames_Text;
                    doc.History.Push(EditingIsNew ? ShareX.PhotoEditor.Localization.Strings.TextEditing_TypeTool : ShareX.PhotoEditor.Localization.Strings.PropertiesPanel_EditTypeLayer);
                }
            }
            EditingOriginal = null;
            InvalidateCanvas();
            RefreshPanels();
            RefreshOptions();
            SetStatus(null);
        }

        public bool IsTextEditing => Editing != null;
        public string? Busy;

        // Finished before it returns, so the tool carries on at once (the window would show a busy overlay).
        public Task RunBusyAsync(string message, Func<IProgress<float>?, Task> work)
        {
            Busy = message;
            work(null).Wait();
            return Task.CompletedTask;
        }
        public void ShowMessage(string text) { Messages++; LastMessage = text; }

        public Task<string?> PromptTextAsync(string title, string label, string initial, bool multiline = false)
        {
            Prompt = (title, label, initial, multiline);
            Pending = new TaskCompletionSource<string?>();
            return Pending.Task;
        }
    }

    /// <summary>The options bar's controls, flattened in order, the way tests/tools.rs flattens its options.</summary>
    public static List<(Control Control, string Text)> FlattenOptions(Panel root) => Flatten(root);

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
                    list.Add((c, $"number {D((double)n.Minimum)} {D((double)n.Maximum)} {D((double)(n.Value ?? 0))} {n.FormatString} {D((double)n.Increment)} {D(n.Width)} tip={tip}{(n.IsEnabled ? "" : " disabled")}"));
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
                case Button b when b.Content is StackPanel picker:
                    // The brush picker: its tip preview and size.
                    string size = picker.GetVisualDescendants().OfType<TextBlock>().FirstOrDefault()?.Text ?? "-";
                    list.Add((c, $"brush {size} tip={tip}"));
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
        "doc 32 24; viewport 320 240 1; view 4 0 0 0; tool RectangularMarquee; options; down 104 80 - 1 1; move 130 100 - 1 1; move 160 120 - 1 1; up 160 120 - 1 1; down 150 110 S 1 1; move 190 150 S 1 1; up 190 150 S 1 1; down 120 90 - 1 1; move 129 101 - 1 1; up 129 101 - 1 1; down 300 60 - 1 1; up 300 60 - 1 1; down 104 80 - 1 1; move 200 150 A 1 1; up 200 150 A 1 1",
        "doc 32 24; viewport 320 240 1; view 4 0 0 0; tool RectangularMarquee; option style 11 i:1; options; down 110 90 - 1 1; move 170 100 - 1 1; up 170 100 - 1 1; option style 11 i:2; option width 13 n:9; option height 15 n:5; options; down 110 90 - 1 1; move 130 120 A 1 1; up 130 120 A 1 1; option style 11 i:0; option feather 6 n:2.5; down 100 76 - 1 1; move 150 110 - 1 1; up 150 110 - 1 1; option mode 2 click; options; down 120 90 - 1 1; move 140 100 - 1 1; up 140 100 - 1 1",
        "doc 32 24; viewport 320 240 1; view 4 0 0 0; tool EllipticalMarquee; options; down 104 80 - 1 1; move 150 100 S 1 1; move 170 130 S 1 1; up 170 130 S 1 1; down 200 160 - 1 1; move 230 180 A 1 1; up 230 180 A 1 1; option antialias 9 b:0; down 110 90 S 1 1; move 150 130 S 1 1; up 150 130 S 1 1",
        "doc 32 24; viewport 320 240 1; view 4 0 0 0; tool SingleRowMarquee; options; move 130 101 - 1 1; down 130 101 - 1 1; down 130 141 S 1 1; tool SingleColumnMarquee; down 150 100 A 1 1; down 150 100 S 1 1",
        "doc 32 24; viewport 320 240 1; view 4 0 0 0; tool Lasso; options; down 100 80 - 1 1; move 100.2 80.1 - 1 1; move 160 84 - 1 1; move 170 130 - 1 1; move 120 140 - 1 1; up 120 140 - 1 1; down 300 200 - 1 1; up 300 200 - 1 1; selrect 4 4 12 12; down 120 100 - 1 1; move 141 112 - 1 1; up 141 112 - 1 1",
        "doc 32 24; viewport 320 240 1; view 4 0 0 0; tool PolygonalLasso; options; down 100 80 - 1 1; move 150 90 - 1 1; down 150 90 - 1 1; move 160 150 S 1 1; down 160 150 S 1 1; key Back -; down 170 140 - 1 1; down 110 140 - 1 1; key Enter -; down 100 80 - 1 1; down 180 90 - 1 1; down 150 150 - 1 1; down 101 81 - 1 1; down 120 90 - 1 1; down 160 100 - 1 1; key Escape -; down 120 90 - 1 1; down 160 100 - 1 1; down 140 130 - 1 1; down 140 130 - 2 1",
        "doc 32 24; viewport 320 240 1; view 4 0 0 0; tool MagneticLasso; options; down 112 100 - 1 1; move 150 100 - 1 1; move 180 120 - 1 1; down 180 120 - 1 1; move 150 160 - 1 1; down 150 160 - 1 1; key Back -; down 130 150 - 1 1; down 130 150 - 2 1; option width 12 n:4; option frequency 20 n:90; options; down 100 80 - 1 1; move 200 160 - 1 1; key Escape -",
        "doc 32 24; viewport 320 240 1; view 4 0 0 0; tool MagicWand; options; down 101 77 - 1 1; down 141 101 S 1 1; option tolerance 8 n:5; option contiguous 11 b:0; down 101 77 - 1 1; option size 6 i:2; option antialias 10 b:0; down 160 120 A 1 1; options; down 5 5 - 1 1",
        "doc 32 24; viewport 320 240 1; view 4 0 0 0; tool ObjectSelection; options; down 100 76 - 1 1; move 180 160 - 1 1; up 180 160 - 1 1; down 100 76 - 1 1; move 105 79 - 1 1; up 105 79 - 1 1; option lasso 6 i:1; options; down 100 76 - 1 1; move 200 80 - 1 1; move 210 150 - 1 1; move 110 160 - 1 1; up 110 160 - 1 1",
        "doc 32 24; viewport 320 240 1; view 4 0 0 0; tool QuickSelection; options; move 130 100 - 1 1; down 130 100 - 1 1; move 134 101 - 1 1; move 160 120 - 1 1; up 160 120 - 1 1; down 200 150 A 1 1; move 210 160 A 1 1; up 210 160 A 1 1; key OemOpenBrackets -; key OemCloseBrackets -; key OemCloseBrackets -; options",
        "doc 32 24; viewport 320 240 1; view 4 0 0 0; tool SelectionBrush; options; move 130 100 - 1 1; down 130 100 - 1 1; move 160 120 - 1 1; up 160 120 - 1 1; option hardness 7 n:35; option size 3 n:15; down 150 110 A 1 1; move 170 110 A 1 1; up 170 110 A 1 1; option mode 1 i:1; options; down 120 90 - 1 1; up 120 90 - 1 1",
        "doc 32 24; viewport 320 240 1; view 4 0 0 0; tool Gradient; options; down 100 80 - 1 1; move 150 100 - 1 1; move 160 140 S 1 1; up 160 140 S 1 1; down 120 120 - 1 1; up 120.5 120 - 1 1; option radial 5 click; option opacity 13 n:60; down 160 120 - 1 1; move 200 160 - 1 1; up 200 160 - 1 1; option diamond 8 click; option reverse 16 b:1; down 150 110 - 1 1; move 175 130 - 1 1; up 175 130 - 1 1; options",
        "doc 32 24; viewport 320 240 1; view 4 0 0 0; tool Gradient; option transparency 18 b:0; option gradient 1 i:1; option blend 11 i:3; option angle 6 click; down 130 100 - 1 1; move 190 170 - 1 1; up 190 170 - 1 1; option reflected 7 click; option dither 17 b:0; selrect 4 4 20 16; down 140 100 - 1 1; move 160 110 - 1 1; up 160 110 - 1 1; options",
        "doc 32 24; viewport 320 240 1; view 4 0 0 0; tool Gradient; quickmask 1; down 100 80 - 1 1; move 200 160 - 1 1; up 200 160 - 1 1; quickmask 0; addmask; option linear 4 click; down 220 80 - 1 1; move 110 150 - 1 1; up 110 150 - 1 1",
        "doc 32 24; viewport 320 240 1; view 4 0 0 0; tool Gradient; lockpixels; down 100 80 - 1 1; move 200 160 - 1 1; up 200 160 - 1 1; unlock; hide; down 100 80 - 1 1; move 200 160 - 1 1; up 200 160 - 1 1",
        "doc 32 24; viewport 320 240 1; view 4 0 0 0; fg #ff3080c0; tool PaintBucket; options; down 101 77 - 1 1; option tolerance 9 n:80; option contiguous 12 b:0; down 141 101 - 1 1; option fill 1 i:1; options; option opacity 6 n:40; option blend 4 i:3; down 161 121 - 1 1; selrect 2 2 14 10; option antialias 12 b:0; down 110 90 - 1 1; down 5 5 - 1 1",
        "doc 32 24; viewport 320 240 1; view 4 0 0 0; tool PaintBucket; lockpixels; down 101 77 - 1 1; unlock; hide; down 101 77 - 1 1; show; option alllayers 13 b:1; down 101 77 - 1 1",
        "doc 32 24; viewport 320 240 1; view 4 0 0 0; tool MagicEraser; options; background; down 101 77 - 1 1; option tolerance 1 n:90; option opacity 7 n:50; down 141 101 - 1 1; option contiguous 4 b:0; selrect 0 0 16 12; down 161 121 - 1 1; option antialias 3 b:0; down 105 81 - 1 1; lockpixels; down 105 81 - 1 1",
        "doc 32 24; viewport 320 240 1; view 4 0 0 0; fg #ffd02040; tool Brush; options; down 100 80 - 1 1; move 104 82 - 1 1; move 140 100 - 1 1; move 180 140 - 1 1; up 180 140 - 1 1; down 120 150 S 1 1; up 120 150 S 1 1; brushpreset 1; options; brushsize 6; brushhardness 40; option opacity 5 n:55; option flow 9 n:70; option smoothing 14 n:0; down 110 90 - 1 1; move 200 100 - 1 1; up 200 100 - 1 1; key OemOpenBrackets -; key OemCloseBrackets S; key D5 -; key D0 -; options",
        "doc 32 24; viewport 320 240 1; view 4 0 0 0; tool Brush; quickmask 1; down 100 80 - 1 1; move 160 120 - 1 1; up 160 120 - 1 1; quickmask 0; addmask; down 150 90 - 1 1; move 200 100 - 1 1; up 200 100 - 1 1; channel; down 120 140 - 1 1; move 180 150 - 1 1; up 180 150 - 1 1",
        "doc 32 24; viewport 320 240 1; view 4 0 0 0; tool Brush; option airbrush 12 click; options; down 140 110 - 1 1; tick; tick; move 141 111 - 1 1; tick; up 141 111 - 1 1; tick",
        "doc 32 24; viewport 320 240 1; view 4 0 0 0; fg #ff10e060; bg #ff2020ff; tool Pencil; options; option autoerase 13 b:1; down 100 80 - 1 1; move 160 80 - 1 1; up 160 80 - 1 1; down 120 80 - 1 1; move 120 140 - 1 1; up 120 140 - 1 1; brushsize 3; down 150 150 - 1 1; up 150 150 - 1 1",
        "doc 32 24; viewport 320 240 1; view 4 0 0 0; fg #ff20c0e0; tool ColorReplacement; options; down 110 90 - 1 1; move 180 140 - 1 1; up 180 140 - 1 1; option replacemode 2 i:0; option sampling 4 i:1; option tolerance 6 n:80; down 200 100 - 1 1; move 130 150 - 1 1; up 130 150 - 1 1; addmask; down 120 120 - 1 1",
        "doc 32 24; viewport 320 240 1; view 4 0 0 0; fg #ffe09020; tool MixerBrush; options; down 110 90 - 1 1; move 180 140 - 1 1; up 180 140 - 1 1; option wet 3 n:90; option mix 11 n:20; down 200 100 - 1 1; move 130 150 - 1 1; up 130 150 - 1 1",
        "doc 32 24; viewport 320 240 1; view 4 0 0 0; tool AdjustmentBrush; options; down 110 90 - 1 1; move 180 140 - 1 1; up 180 140 - 1 1; down 150 120 A 1 1; move 160 125 A 1 1; up 160 125 A 1 1; option adjustment 2 i:2; option amount 4 n:-1.5; down 120 100 - 1 1; up 120 100 - 1 1; option newlayer 14 b:1; down 125 100 - 1 1; up 125 100 - 1 1",
        "doc 32 24; viewport 320 240 1; view 4 0 0 0; bg #ff2020ff; tool Eraser; options; down 110 90 - 1 1; move 180 140 - 1 1; up 180 140 - 1 1; locktransparency; down 200 100 - 1 1; move 130 150 - 1 1; up 130 150 - 1 1; option erasemode 2 i:2; down 120 80 - 1 1; move 150 80 - 1 1; up 150 80 - 1 1; option erasemode 2 i:1; down 100 150 A 1 1; move 200 150 A 1 1; up 200 150 A 1 1",
        "doc 32 24; viewport 320 240 1; view 4 0 0 0; bg #ff808080; tool BackgroundEraser; background; options; down 110 90 - 1 1; move 180 140 - 1 1; up 180 140 - 1 1; option sampling 2 i:2; option limits 4 i:1; option protect 9 b:1; down 200 100 - 1 1; move 130 150 - 1 1; up 130 150 - 1 1",
        "doc 32 24; viewport 320 240 1; view 4 0 0 0; tool Blur; options; down 110 90 - 1 1; move 180 140 - 1 1; up 180 140 - 1 1; tool Sharpen; options; option protect 5 b:0; down 200 100 - 1 1; move 130 150 - 1 1; up 130 150 - 1 1; fg #ff3060f0; tool Smudge; options; down 120 80 - 1 1; move 170 120 - 1 1; up 170 120 - 1 1; option finger 5 b:1; down 140 140 - 1 1; move 200 150 - 1 1; up 200 150 - 1 1",
        "doc 32 24; viewport 320 240 1; view 4 0 0 0; tool Dodge; options; down 110 90 - 1 1; move 180 140 - 1 1; up 180 140 - 1 1; option range 2 i:0; down 120 100 A 1 1; move 160 120 A 1 1; up 160 120 A 1 1; tool Burn; option protect 8 b:0; down 200 100 - 1 1; move 130 150 - 1 1; up 130 150 - 1 1; tool Sponge; options; option saturate 2 i:1; down 120 80 - 1 1; move 170 120 - 1 1; up 170 120 - 1 1",
        "doc 32 24; viewport 320 240 1; view 4 0 0 0; fg #ffffffff; tool Brush; brushsize 60; down 160 120 - 1 1; up 160 120 - 1 1; tool HistoryBrush; options; down 110 90 - 1 1; move 180 140 - 1 1; up 180 140 - 1 1; tool Eraser; down 150 100 A 1 1; move 190 110 A 1 1; up 190 110 A 1 1; nosource; tool HistoryBrush; down 160 120 - 1 1; tool ArtHistoryBrush; options; down 160 120 - 1 1",
        "doc 32 24; viewport 320 240 1; view 4 0 0 0; tool Brush; lockpixels; down 110 90 - 1 1; tool Blur; down 110 90 - 1 1; unlock; hide; tool Brush; down 110 90 - 1 1; show; addmask; tool Smudge; down 110 90 - 1 1",
        "doc 32 24; viewport 320 240 1; view 4 0 0 0; tool CloneStamp; options; down 120 100 - 1 1; down 110 90 A 1 1; brushsize 8; down 180 140 - 1 1; move 200 150 - 1 1; up 200 150 - 1 1; down 150 100 - 1 1; move 170 110 - 1 1; up 170 110 - 1 1; option aligned 18 b:0; down 120 150 - 1 1; move 140 150 - 1 1; up 140 150 - 1 1; option sample 20 i:1",
        "doc 32 24; viewport 320 240 1; view 4 0 0 0; tool PatternStamp; options; brushsize 10; down 120 100 - 1 1; move 180 140 - 1 1; up 180 140 - 1 1; option aligned 20 b:0; down 200 100 - 1 1; move 150 150 - 1 1; up 150 150 - 1 1",
        "doc 32 24; viewport 320 240 1; view 4 0 0 0; tool HealingBrush; options; down 120 100 - 1 1; down 110 90 A 1 1; brushsize 6; down 180 140 - 1 1; move 200 150 - 1 1; up 200 150 - 1 1; option aligned 1 b:0; down 140 110 - 1 1; up 140 110 - 1 1",
        "doc 32 24; viewport 320 240 1; view 4 0 0 0; tool SpotHealingBrush; options; brushsize 6; down 150 110 - 1 1; move 160 115 - 1 1; up 160 115 - 1 1; option type 2 i:1; down 120 140 - 1 1; up 120 140 - 1 1; tool Remove; options; brushsize 8; down 200 100 - 1 1; move 210 105 - 1 1; up 210 105 - 1 1",
        "doc 32 24; viewport 320 240 1; view 4 0 0 0; tool Patch; options; selrect 6 7 16 15; down 140 115 - 1 1; move 170 130 - 1 1; up 170 130 - 1 1; option patch 1 i:1; down 140 115 - 1 1; move 120 100 - 1 1; up 120 100 - 1 1; option transparent 2 b:1; down 135 110 - 1 1; move 180 150 - 1 1; up 180 150 - 1 1; down 100 80 S 1 1; move 110 80 S 1 1; move 110 90 S 1 1; up 110 90 S 1 1",
        "doc 32 24; viewport 320 240 1; view 4 0 0 0; tool ContentAwareMove; options; selrect 6 7 14 13; down 135 112 - 1 1; move 175 140 - 1 1; up 175 140 - 1 1; option extend 1 i:1; option structure 3 n:6; down 175 140 - 1 1; move 145 150 - 1 1; up 145 150 - 1 1",
        "doc 32 24; viewport 320 240 1; view 4 0 0 0; tool RedEye; options; down 180 100 - 1 1; move 220 130 - 1 1; up 220 130 - 1 1; option pupil 1 n:80; option darken 5 n:90; down 200 120 - 1 1; up 200 120 - 1 1; down 100 80 - 1 1; up 100 80 - 1 1",
        // Crop.
        "doc 32 24; viewport 320 240 1; view 4 0 0 0; tool Crop; options; dumptool; down 100 76 - 1 1; move 136 104 - 1 1; up 136 104 - 1 1; dumptool; dumpdoc; down 176 132 - 1 1; move 186 136 - 1 1; up 186 136 - 1 1; dumptool; options; key Enter -; dumptool; dumpdoc",
        "doc 32 24; viewport 320 240 1; view 4 0 0 0; tool Crop; down 236 120 - 1 1; move 236 142 - 1 1; up 236 142 - 1 1; dumptool; option ratio 1 i:3; down 224 168 - 1 1; dumptool; option ratiowidth 3 n:3; option swap 4 click; options; down 210 170 - 1 1; move 196 152 - 1 1; up 196 152 - 1 1; dumptool; key Enter -; dumpdoc",
        "doc 32 24; viewport 320 240 1; view 4 0 0 0; tool Crop; down 396 292 - 1 1; move 296 222 A 1 1; up 296 222 A 1 1; dumptool; key Escape -; dumptool; down 396 292 - 1 1; move 456 252 - 1 1; up 456 252 - 1 1; dumptool; option clear 7 click; option delete 10 b:0; option thirds 9 b:0; down 222 120 S 1 1; move 206 112 S 1 1; up 206 112 S 1 1; dumptool; down 197 153 - 2 1; dumpdoc; dumptool",
        "doc 32 24; viewport 320 240 1; view 4 0 0 0; tool Crop; down 396 292 - 1 1; move 397 293 - 1 1; up 397 293 - 1 1; dumptool; option ratio 1 i:1; options; down 116 92 - 1 1; move 156 122 - 1 1; up 156 122 - 1 1; dumptool; option cancel 12 click; dumptool; down 116 92 - 1 1; move 156 122 - 1 1; up 156 122 - 1 1; option commit 13 click; dumpdoc",
        // Perspective Crop.
        "doc 32 24; viewport 320 240 1; view 4 0 0 0; tool PerspectiveCrop; options; down 116 92 - 1 1; move 196 152 - 1 1; up 196 152 - 1 1; dumptool; down 196 152 - 1 1; move 208 164 - 1 1; up 208 164 - 1 1; dumptool; down 156 122 - 1 1; move 160 124 - 1 1; up 160 124 - 1 1; dumptool; key Enter -; dumptool; dumpdoc",
        "doc 32 24; viewport 320 240 1; view 4 0 0 0; tool PerspectiveCrop; down 116 92 - 1 1; move 120 96 - 1 1; up 120 96 - 1 1; dumptool; option grid 0 b:0; options; down 106 82 - 1 1; move 176 132 S 1 1; up 176 132 S 1 1; dumptool; down 136 112 - 2 1; dumpdoc; down 106 82 - 1 1; move 176 132 - 1 1; up 176 132 - 1 1; key Escape -; dumptool; option commit 2 click; dumpdoc",
        // Slice and Slice Select.
        "doc 32 24; viewport 320 240 1; view 4 0 0 0; tool Slice; options; down 104 80 - 1 1; move 156 112 - 1 1; up 156 112 - 1 1; dumpdoc; down 106 82 - 1 1; move 110 84 - 1 1; up 110 84 - 1 1; option fixedwidth 1 n:5; option fixedheight 4 n:4; down 176 152 - 1 1; up 176 152 - 1 1; down 216 162 - 1 1; up 216 162 - 1 1; dumpdoc; guide v 10; guide h 6.5; guide v 10; guide v 20.75; option fromguides 6 click; dumpdoc; option clear 7 click; dumpdoc",
        "doc 32 24; viewport 320 240 1; view 4 0 0 0; tool Slice; down 104 80 - 1 1; move 156 112 - 1 1; up 156 112 - 1 1; down 166 122 - 1 1; move 216 162 - 1 1; up 216 162 - 1 1; tool SliceSelect; options; down 126 92 - 2 1; answer Renamed; dumpdoc; down 126 92 - 1 1; dumptool; options; move 134 96 - 1 1; up 134 96 - 1 1; dumpdoc; down 164 116 - 1 1; move 176 124 - 1 1; up 176 124 - 1 1; dumpdoc; down 164 116 - 1 1; move 136 92 - 1 1; up 136 92 - 1 1; dumpdoc; option url 3 t:https://example.com; dumpdoc; option divide 4 click; answer 2X3; dumptool; dumpdoc",
        "doc 32 24; viewport 320 240 1; view 4 0 0 0; tool Slice; down 104 80 - 1 1; move 156 112 - 1 1; up 156 112 - 1 1; tool SliceSelect; down 126 92 - 1 1; up 126 92 - 1 1; option divide 4 click; answer 0x2; dumpdoc; option divide 4 click; answer 3; dumpdoc; option divide 4 click; cancel; down 126 92 - 2 1; cancel; dumpdoc; key Delete -; dumptool; dumpdoc; down 97 73 - 1 1; options; key Delete -",
        // Ruler.
        "doc 32 24; viewport 320 240 1; view 4 0 0 0; tool Ruler; options; down 116 92 - 1 1; move 196 132 - 1 1; move 196 162 S 1 1; up 196 162 S 1 1; options; dumptool; down 197 161 - 1 1; move 216 172 - 1 1; up 216 172 - 1 1; dumptool; down 117 93 - 1 1; move 106 102 S 1 1; up 106 102 S 1 1; options; option scale 2 b:1; options; option clear 4 click; dumptool; options",
        // Frame.
        "doc 32 24; viewport 320 240 1; view 4 0 0 0; layer 1 10 8 5 4; tool Frame; options; down 104 80 - 1 1; move 156 112 - 1 1; up 156 112 - 1 1; dumpdoc; option ellipse 1 click; options; down 176 92 - 1 1; move 216 152 S 1 1; up 216 152 S 1 1; dumpdoc; down 166 92 - 1 1; move 168 94 - 1 1; up 168 94 - 1 1; dumpdoc; select 1; down 100 76 - 1 1; move 196 162 C 1 1; up 196 162 C 1 1; dumpdoc; down 126 92 - 1 1; up 126 92 - 1 1; dumpdoc; option clearcontent 4 click; dumpdoc; option clearcontent 4 click; option rectangle 0 click; options",
        // Artboard.
        "doc 32 24; viewport 320 240 1; view 4 0 0 0; tool Artboard; options; down 104 80 - 1 1; move 156 112 - 1 1; up 156 112 - 1 1; dumpdoc; down 126 76 - 1 1; move 142 84 - 1 1; up 142 84 - 1 1; dumpdoc; down 106 82 - 1 1; up 107 83 - 1 1; dumpdoc; option add 3 click; dumpdoc; option size 1 i:6; options; down 116 92 - 1 1; up 116 92 - 1 1; dumpdoc",
        // Move and Free Transform.
        "doc 32 24; viewport 320 240 1; view 4 0 0 0; tool Move; options; dumptool; down 136 112 - 1 1; move 150 122 - 1 1; move 152 123 S 1 1; up 152 123 S 1 1; dumpdoc; key Right -; key Down S; key A -; dumpdoc; options",
        "doc 32 24; viewport 320 240 1; view 4 0 0 0; guide v 10; guide h 6; tool Move; down 136.8 140 - 1 1; move 161.6 140 - 1 1; up 161.6 140 - 1 1; dumpdoc; down 200 96 - 1 1; move 200 40 - 1 1; up 200 40 - 1 1; dumpdoc; settings lockguides 1; down 160 140 - 1 1; move 168 140 - 1 1; up 168 140 - 1 1; dumpdoc; settings lockguides 0; settings showguides 0; down 168 140 - 1 1; move 172 144 - 1 1; up 172 144 - 1 1; dumpdoc",
        "doc 32 24; viewport 320 240 1; view 4 0 0 0; selrect 4 4 12 10; tool Move; down 128 100 - 1 1; dumpdoc; move 160 148 - 1 1; dumpdoc; up 160 148 - 1 1; dumpdoc; selrect 2 2 8 8; down 112 88 A 1 1; move 140 100 A 1 1; up 140 100 A 1 1; dumpdoc; key Left -; key Up S; dumpdoc; down 116 92 - 1 1; up 116 92 - 1 1; dumpdoc",
        "doc 32 24; viewport 320 240 1; view 4 0 0 0; layer 1 8 6 20 14; select 0; tool Move; settings autoselect 1; down 196 136 - 1 1; move 180 128 - 1 1; up 180 128 - 1 1; dumpdoc; settings autoselect 0; select 0; down 168 124 C 1 1; up 168 124 C 1 1; dumpdoc; down 168 124 A 1 1; move 172 132 A 1 1; up 172 132 A 1 1; dumpdoc; down 168 124 A 1 1; up 168 124 A 1 1; dumpdoc; group 1; settings groups 1; select 0; down 168 124 C 1 1; move 164 124 C 1 1; up 164 124 C 1 1; dumpdoc; selectlayers 0 2; down 104 80 - 1 1; move 112 84 - 1 1; up 112 84 - 1 1; dumpdoc; key Right S; dumpdoc",
        "doc 32 24; viewport 320 240 1; view 4 0 0 0; tool Move; option autoselect 0 b:1; option autoselectgroups 1 i:1; options; option controls 2 b:0; options; dumptool; option autoselect 0 b:0; option controls 2 b:1; lockposition; options; down 136 112 - 1 1; up 136 112 - 1 1; key Right -; down 96 72 - 1 1; dumptool",
        "doc 32 24; viewport 320 240 1; view 4 0 0 0; layer 1 8 6 20 14; tool Move; down 176 128 - 1 1; dumptool; tool FreeTransform; move 168 120 - 1 1; up 168 120 - 1 1; dumptool; options; move 168 120 - 1 1; down 192 152 - 1 1; move 200 160 S 1 1; up 200 160 S 1 1; dumptool; key Right S; dumptool; key Enter -; dumptool; dumpdoc; tool Move; down 208 152 - 1 1; tool FreeTransform; move 216 160 A 1 1; up 216 160 A 1 1; key Escape -; dumptool; dumpdoc",
        "doc 32 24; viewport 320 240 1; view 4 0 0 0; layer 1 8 6 20 14; transform Free; tool FreeTransform; dumptool; down 192 128 - 1 1; move 200 128 C 1 1; up 200 128 C 1 1; dumptool; down 208 128 - 1 1; move 216 120 C 1 1; up 216 120 C 1 1; dumptool; down 208 152 - 1 1; move 220 160 CAS 1 1; up 220 160 CAS 1 1; dumptool; down 192 140 - 1 1; move 196 146 S 1 1; up 196 146 S 1 1; dumptool; down 256 192 - 1 1; move 240 208 S 1 1; up 240 208 S 1 1; dumptool; down 256 192 - 1 1; move 248 204 - 1 1; up 248 204 - 1 1; dumptool; options; option x 1 n:20; dumptool; option angle 13 n:10; dumptool; option interpolation 17 i:0; option commit 20 click; dumptool; dumpdoc",
        "doc 32 24; viewport 320 240 1; view 4 0 0 0; layer 1 8 6 20 14; transform Rotate; tool FreeTransform; down 208 128 - 1 1; move 216 152 - 1 1; up 216 152 - 1 1; dumptool; option cancel 19 click; dumptool; transform Skew; tool FreeTransform; down 208 140 - 1 1; move 208 156 - 1 1; up 208 156 - 1 1; dumptool; down 192 152 - 1 1; move 196 164 S 1 1; up 196 164 S 1 1; dumptool; option h 10 n:50; option w 7 n:150; dumptool; key Enter -; transform Perspective; tool FreeTransform; down 176 128 - 1 1; move 180 120 - 1 1; up 180 120 - 1 1; dumptool; transform Distort; down 176 152 - 1 1; move 164 160 - 1 1; up 164 160 - 1 1; key Enter -; dumpdoc",
        "doc 32 24; viewport 320 240 1; view 4 0 0 0; selrect 4 4 12 10; transform Scale; tool FreeTransform; dumpdoc; dumptool; down 144 112 - 1 1; move 152 120 A 1 1; up 152 120 A 1 1; dumptool; key Escape -; dumpdoc; dumptool; transform Free; tool FreeTransform; down 128 100 - 1 1; move 140 112 - 1 1; up 140 112 - 1 1; option commit 20 click; dumpdoc; flip; dumpdoc; dumptool",
        "doc 32 24; viewport 320 240 1; view 4 0 0 0; tool FreeTransform; lockposition; transform Free; dumptool; unlockposition; lockpixels; selrect 4 4 12 10; transform Free; dumptool; unlock; selrect 15 0 18 5; transform Free; dumptool; dumpdoc",
        "doc 32 24; viewport 320 240 1; view 4 0 0 0; tool Move; key Right -; transform Free; tool FreeTransform; undo; key Right -; dumptool; dumpdoc; transform Free; down 116 92 - 1 1; move 124 96 - 1 1; up 124 96 - 1 1; activate Brush; dumptool; dumpdoc; transform Free; tool FreeTransform; key Down -; undo; down 116 92 - 1 1; dumptool; transform Free; undo; move 120 96 - 1 1; down 120 96 - 1 1; move 128 104 - 1 1; dumptool",
        // The shape tools.
        "doc 32 24; viewport 320 240 1; view 4 0 0 0; tool Rectangle; options; down 104 80 - 1 1; move 144 112 - 1 1; up 144 112 - 1 1; dumpdoc; option radius 13 n:3; down 152 80 - 1 1; move 208 120 S 1 1; up 208 120 S 1 1; dumppath; down 168 136 - 1 1; move 184 152 A 1 1; up 184 152 A 1 1; dumppath; down 100 76 - 1 1; move 102 76.8 - 1 1; up 102 76.8 - 1 1; dumpdoc",
        "doc 32 24; viewport 320 240 1; view 4 0 0 0; tool Ellipse; options; down 104 80 - 1 1; move 152 112 - 1 1; up 152 112 - 1 1; dumppath; tool Triangle; down 160 80 - 1 1; move 208 120 - 1 1; up 208 120 - 1 1; dumppath; option radius 13 n:2; down 104 120 - 1 1; move 152 160 - 1 1; up 152 160 - 1 1; dumppath; tool Polygon; options; down 160 120 - 1 1; move 216 160 - 1 1; up 216 160 - 1 1; dumppath; option sides 13 n:6; option starratio 16 n:50; option radius 20 n:1; down 104 80 - 1 1; move 216 160 - 1 1; up 216 160 - 1 1; dumppath",
        "doc 32 24; viewport 320 240 1; view 4 0 0 0; tool Line; options; down 104 80 - 1 1; move 176 112 - 1 1; up 176 112 - 1 1; dumppath; option weight 13 n:2; option arrowstart 16 b:1; option arrowend 17 b:1; down 112 152 - 1 1; move 208 128 S 1 1; up 208 128 S 1 1; dumppath; down 116 92 - 1 1; move 116.8 92 - 1 1; up 116.8 92 - 1 1; dumpdoc",
        "doc 32 24; viewport 320 240 1; view 4 0 0 0; shapefill #ff2080c0; tool Rectangle; options; down 104 80 - 1 1; move 136 112 - 1 1; up 136 112 - 1 1; dumpdoc; shapefill none; shapestroke #ffff0000; option strokewidth 5 n:6; option strokealign 8 i:1; options; down 144 80 - 1 1; move 176 112 - 1 1; up 176 112 - 1 1; dumpdoc; tool Line; down 104 128 - 1 1; move 176 152 - 1 1; up 176 152 - 1 1; dumpdoc; shapefill #ff00ff00; tool Ellipse; down 184 120 - 1 1; move 216 160 - 1 1; up 216 160 - 1 1; dumpdoc",
        "doc 32 24; viewport 320 240 1; view 4 0 0 0; tool Rectangle; option mode 0 i:1; options; down 104 80 - 1 1; move 144 112 - 1 1; up 144 112 - 1 1; dumppath; tool Ellipse; down 152 80 - 1 1; move 200 120 - 1 1; up 200 120 - 1 1; dumppath; option mode 0 i:2; options; tool Rectangle; down 112 128 - 1 1; move 176 160 - 1 1; up 176 160 - 1 1; dumpdoc",
        "doc 32 24; viewport 320 240 1; view 4 0 0 0; tool Ellipse; option mode 0 i:2; down 184 88 - 1 1; move 216 152 - 1 1; up 216 152 - 1 1; dumpdoc",
        "doc 32 24; viewport 320 240 1; view 4 0 0 0; tool Rectangle; down 104 80 - 1 1; move 160 128 - 1 1; up 160 128 - 1 1; option combine 10 i:1; tool Ellipse; down 136 104 - 1 1; move 200 152 - 1 1; up 200 152 - 1 1; dumpcombine; option combine 10 i:2; tool Triangle; down 112 88 - 1 1; move 144 120 - 1 1; up 144 120 - 1 1; dumpcombine; option combine 10 i:3; tool Rectangle; down 120 96 - 1 1; move 184 144 - 1 1; up 184 144 - 1 1; dumpcombine; option combine 10 i:4; tool Polygon; down 128 80 - 1 1; move 208 160 - 1 1; up 208 160 - 1 1; dumpcombine",
        "doc 32 24; viewport 320 240 1; view 4 0 0 0; tool CustomShape; options; down 104 80 - 1 1; move 216 160 - 1 1; up 216 160 - 1 1; dumppath; option custom 13 i:1; down 104 80 - 1 1; move 216 160 - 1 1; up 216 160 - 1 1; dumppath; option custom 13 i:2; down 104 80 - 1 1; move 216 160 - 1 1; up 216 160 - 1 1; dumppath; option custom 13 i:3; down 104 80 - 1 1; move 216 160 - 1 1; up 216 160 - 1 1; dumppath; option custom 13 i:4; down 104 80 - 1 1; move 216 160 - 1 1; up 216 160 - 1 1; dumppath; option custom 13 i:5; down 104 80 - 1 1; move 216 160 - 1 1; up 216 160 - 1 1; dumppath; option custom 13 i:6; down 104 80 - 1 1; move 216 160 - 1 1; up 216 160 - 1 1; dumppath; option custom 13 i:7; down 104 80 - 1 1; move 216 160 - 1 1; up 216 160 - 1 1; dumppath; option custom 13 i:8; down 104 80 - 1 1; move 216 160 - 1 1; up 216 160 - 1 1; dumppath; option custom 13 i:9; down 104 80 - 1 1; move 216 160 - 1 1; up 216 160 - 1 1; dumppath; option custom 13 i:10; down 104 80 - 1 1; move 216 160 - 1 1; up 216 160 - 1 1; dumppath; option custom 13 i:11; down 104 80 - 1 1; move 216 160 - 1 1; up 216 160 - 1 1; dumppath",
        // The type tools.
        "doc 32 24; viewport 320 240 1; view 4 0 0 0; fg #ff2080c0; tool HorizontalType; options; down 112 88 - 1 1; move 176 136 - 1 1; up 176 136 - 1 1; dumpdoc; dumptool; options; typetext Hello\\nWorld; dumpdoc; endtext 1; dumpdoc; dumptool; options; undo; dumpdoc",
        "doc 32 24; viewport 320 240 1; view 4 0 0 0; tool HorizontalType; option size 4 n:8; dumptool; down 104 80 - 1 1; move 152 120 - 1 1; up 152 120 - 1 1; typetext Abc; endtext 1; dumpdoc; down 120 96 - 1 1; up 120 96 - 1 1; dumptool; dumpdoc; typetext Changed; endtext 0; dumpdoc; down 120 96 - 1 1; typetext \\s\\s; endtext 1; dumpdoc; down 124 100 - 1 1; dumpdoc; typetext Abc def ghi jkl mno pqr stu vwx yz0 123; down 132 108 - 1 1; dumpdoc; down 168 128 - 1 1; move 216 164 - 1 1; up 216 164 - 1 1; dumpdoc; endtext 1; dumpdoc",
        "doc 32 24; viewport 320 240 1; view 4 0 0 0; tool HorizontalType; option size 4 n:8; down 104 80 - 1 1; move 176 128 - 1 1; up 176 128 - 1 1; typetext Hi; options; option style 2 i:1; option aa 8 i:0; option alignright 12 click; option tracking 16 n:50; option leading 18 n:1.5; option fauxbold 20 click; option underline 22 click; option allcaps 24 click; dumpdoc; option commit 27 click; dumpdoc; option orientation 0 click; option fauxitalic 21 click; option strikethrough 23 click; option aligncenter 11 click; option font 1 i:1; option size 4 n:12.5; dumpdoc; dumptool; options; select 0; option style 2 i:3; dumpdoc; dumptool",
        "doc 32 24; viewport 320 240 1; view 4 0 0 0; tool HorizontalType; down 104 80 - 1 1; move 176 128 - 1 1; up 176 128 - 1 1; typetext Gone; options; option cancel 26 click; dumpdoc; dumptool",
        "doc 32 24; viewport 320 240 1; view 4 0 0 0; tool VerticalType; options; down 104 80 - 1 1; move 176 152 - 1 1; up 176 152 - 1 1; dumpdoc; typetext AB; endtext 1; dumpdoc",
        "doc 32 24; viewport 320 240 1; view 4 0 0 0; tool HorizontalType; down 104 80 - 1 1; move 176 128 - 1 1; up 176 128 - 1 1; typetext Abc; endtext 1; down 120 96 - 1 1; typetext Xyz; undo; dumpdoc; typetext Xyz2; endtext 1; dumpdoc; dumptool",
        "doc 32 24; viewport 320 240 1; view 4 0 0 0; needsfonts; activate HorizontalTypeMask; tool HorizontalTypeMask; options; option size 4 n:16; down 100 76 - 1 1; move 220 164 - 1 1; up 220 164 - 1 1; dumpdoc; typetext AB; endtext 1; dumpdoc; dumptool; down 100 76 - 1 1; move 220 164 - 1 1; up 220 164 - 1 1; typetext \\s\\s; endtext 1; dumpdoc; down 100 76 - 1 1; move 220 164 - 1 1; up 220 164 - 1 1; typetext X; endtext 0; dumpdoc; option aa 8 i:0; down 100 76 - 1 1; move 220 164 - 1 1; up 220 164 - 1 1; typetext W; endtext 1; dumpdoc; down 100 76 - 1 1; move 220 164 - 1 1; up 220 164 - 1 1; typetext Mo; activate Move; dumpdoc; activate VerticalTypeMask; tool VerticalTypeMask; down 100 76 - 1 1; move 220 164 - 1 1; up 220 164 - 1 1; typetext AB; endtext 1; dumpdoc",
        "doc 32 24; viewport 320 240 1; view 4 0 0 0; needsfonts; tool HorizontalType; option size 4 n:10; down 112 128 - 1 1; up 112 128 - 1 1; dumpdoc; typetext Hi; endtext 1; dumpdoc; down 116 120 - 1 1; up 116 120 - 1 1; dumptool; endtext 1; down 216 80 - 1 1; up 216 80 - 1 1; dumpdoc",
        "doc 32 24; viewport 320 240 1; view 4 0 0 0; tool HorizontalType; down 104 80 - 1 1; move 176 128 - 1 1; up 176 128 - 1 1; typetext Abc; push Snap; undo; redo; dumptool; endtext 0; dumpdoc; dumptool",
        "doc 32 24; viewport 320 240 1; view 4 0 0 0; activate HorizontalTypeMask; tool HorizontalTypeMask; down 104 80 - 1 1; move 176 128 - 1 1; up 176 128 - 1 1; typetext Abc; push Snap; undo; redo; dumptool; endtext 0; dumpdoc; dumptool",
        "doc 32 24; viewport 320 240 1; view 4 0 0 0; tool HorizontalType; down 104 80 - 1 1; move 176 128 - 1 1; up 176 128 - 1 1; typetext Abc; endtext 1; down 116 96 - 1 1; typetext Xyz; push Snap; undo; redo; endtext 0; dumpdoc; dumptool",
        "doc 32 24; viewport 320 240 1; view 4 0 0 0; tool HorizontalType; down 100 76 - 1 1; move 220 164 - 1 1; up 220 164 - 1 1; typetext Abc; option size 4 n:6; deletelayer; dumpdoc; typetext Abcd; endtext 1; dumpdoc; dumptool",
        "doc 32 24; viewport 320 240 1; view 4 0 0 0; needsfonts; activate HorizontalTypeMask; tool HorizontalTypeMask; down 100 76 - 1 1; move 220 164 - 1 1; up 220 164 - 1 1; typetext AB; option size 4 n:14; deletelayer; typetext ABC; endtext 1; dumpdoc; dumptool",
        "doc 32 24; viewport 320 240 1; view 4 0 0 0; needsfonts; activate HorizontalTypeMask; tool HorizontalTypeMask; down 100 76 - 1 1; move 220 164 - 1 1; up 220 164 - 1 1; typetext AB; option size 4 n:14; option fauxbold 19 click; endtext 1; dumpdoc",
        "doc 32 24; viewport 320 240 1; view 4 0 0 0; activate HorizontalTypeMask; tool HorizontalTypeMask; down 100 76 - 1 1; move 220 164 - 1 1; up 220 164 - 1 1; typetext Abc; push Snap; deletelayer; undo; dumptool; endtext 0; dumpdoc; dumptool",
        "doc 32 24; viewport 320 240 1; view 4 0 0 0; tool HorizontalType; down 100 76 - 1 1; move 220 164 - 1 1; up 220 164 - 1 1; typetext Abc; push Snap; deletelayer; undo; endtext 0; dumpdoc; dumptool",
        "doc 32 24; viewport 320 240 1; view 4 0 0 0; activate HorizontalTypeMask; tool HorizontalTypeMask; down 100 76 - 1 1; move 220 164 - 1 1; up 220 164 - 1 1; typetext Abc; group 1; push Snap; selectlayers 1 2; deletelayer; undo; endtext 0; dumpdoc; dumptool",
        "doc 32 24; viewport 320 240 1; view 4 0 0 0; activate HorizontalTypeMask; tool HorizontalTypeMask; down 100 76 - 1 1; move 220 164 - 1 1; up 220 164 - 1 1; typetext Abc; group 1; push Snap; selectlayers 1; deletelayer; undo; endtext 0; dumpdoc; dumptool",
        "doc 32 24; viewport 320 240 1; view 4 0 0 0; needsfonts; activate VerticalTypeMask; tool VerticalTypeMask; option size 4 n:4; down 100 76 - 1 1; move 220 164 - 1 1; up 220 164 - 1 1; typetext A😀B; endtext 1; dumpdoc",
        "doc 32 24; viewport 320 240 1; view 4 0 0 0; needsfonts; activate HorizontalTypeMask; tool HorizontalTypeMask; option size 4 n:8; option tracking 15 n:100; down 100 76 - 1 1; move 220 164 - 1 1; up 220 164 - 1 1; typetext A😀B; endtext 1; dumpdoc",
        // Faux bold grows each glyph on its own: the I keeps its stem beside a glyph that winds the other way.
        "doc 160 120; viewport 320 240 1; view 1 0 0 0; needsfonts; activate HorizontalTypeMask; tool HorizontalTypeMask; option font 1 i:2; option size 4 n:90; option fauxbold 19 click; down 82 62 - 1 1; move 238 178 - 1 1; up 238 178 - 1 1; typetext I\u042D; endtext 1; dumpdoc",
        // The path tools.
        "doc 32 24; viewport 320 240 1; view 4 0 0 0; tool Pen; options; down 112 88 - 1 1; up 112 88 - 1 1; down 144 88 - 1 1; move 152 104 - 1 1; up 152 104 - 1 1; down 144 132 S 1 1; up 144 132 S 1 1; dumppath; down 114 88 - 1 1; move 104 96 - 1 1; up 104 96 - 1 1; dumppath; key Enter -; dumppath; down 176 88 - 1 1; up 176 88 - 1 1; down 208 88 - 1 1; up 208 88 - 1 1; key Escape -; dumppath",
        "doc 32 24; viewport 320 240 1; view 4 0 0 0; tool Pen; down 112 88 - 1 1; up 112 88 - 1 1; down 176 88 - 1 1; up 176 88 - 1 1; down 144 144 - 1 1; move 160 152 - 1 1; up 160 152 - 1 1; down 112 88 - 1 1; up 112 88 - 1 1; dumppath; down 144 88 - 1 1; up 144 88 - 1 1; dumppath; down 144 88 - 1 1; up 144 88 - 1 1; dumppath; down 144 144 A 1 1; up 144 144 A 1 1; dumppath; down 176 88 A 1 1; move 184 80 A 1 1; up 184 80 A 1 1; dumppath; down 184 80 C 1 1; move 192 72 C 1 1; up 192 72 C 1 1; down 176 88 C 1 1; move 180 96 CA 1 1; up 180 96 CA 1 1; dumppath; option autoadddelete 2 b:0; option rubberband 3 b:0; options; down 144 88 - 1 1; up 144 88 - 1 1; dumppath",
        "doc 32 24; viewport 320 240 1; view 4 0 0 0; fg #ff2080c0; tool Pen; option mode 1 i:0; down 112 88 - 1 1; up 112 88 - 1 1; down 160 88 - 1 1; up 160 88 - 1 1; down 136 136 - 1 1; up 136 136 - 1 1; down 112 88 - 1 1; up 112 88 - 1 1; dumppath; dumpdoc; tool PathSelection; options; down 136 88 - 1 1; move 144 96 - 1 1; up 144 96 - 1 1; dumppath; down 144 96 A 1 1; move 176 104 A 1 1; up 176 104 A 1 1; dumppath; key Delete -; dumppath; down 216 160 - 1 1; up 216 160 - 1 1; key Delete -; dumppath",
        "doc 32 24; viewport 320 240 1; view 4 0 0 0; tool FreeformPen; options; down 104 80 - 1 1; move 112 84 - 1 1; move 120 92 - 1 1; move 128 96 - 1 1; move 136 96 - 1 1; move 148 88 - 1 1; move 160 84 - 1 1; up 160 84 - 1 1; dumppath; option curvefit 3 n:5; down 120 112 - 1 1; move 144 112 - 1 1; move 160 128 - 1 1; move 144 152 - 1 1; move 120 144 - 1 1; move 122 114 - 1 1; up 122 114 - 1 1; dumppath; option magnetic 6 b:1; down 176 112 - 1 1; move 192 120 - 1 1; move 208 128 - 1 1; move 200 152 - 1 1; up 200 152 - 1 1; dumppath; option mode 1 i:0; down 104 152 - 1 1; move 120 160 - 1 1; up 120 160 - 1 1; dumppath; dumpdoc",
        "doc 32 24; viewport 320 240 1; view 4 0 0 0; tool CurvaturePen; options; down 112 88 - 1 1; down 144 96 - 1 1; move 160 104 - 1 1; down 176 88 - 1 1; dumppath; down 114 88 - 1 1; dumppath; down 112 128 - 1 1; down 144 152 - 1 1; down 176 128 - 2 1; dumppath; down 192 88 - 1 1; down 208 104 - 1 1; key Enter -; dumppath; down 104 160 - 1 1; key Escape -; dumppath",
        "doc 32 24; viewport 320 240 1; view 4 0 0 0; tool Pen; down 112 88 - 1 1; up 112 88 - 1 1; down 176 88 - 1 1; move 184 104 - 1 1; up 184 104 - 1 1; down 176 144 - 1 1; up 176 144 - 1 1; key Enter -; tool AddAnchorPoint; down 136 88 - 1 1; up 136 88 - 1 1; dumppath; down 104 160 - 1 1; tool DeleteAnchorPoint; down 176 144 - 1 1; up 176 144 - 1 1; dumppath; tool ConvertPoint; down 184 104 - 1 1; move 192 112 - 1 1; up 192 112 - 1 1; dumppath; down 176 88 - 1 1; up 176 88 - 1 1; dumppath; down 176 88 - 1 1; move 184 80 - 1 1; up 184 80 - 1 1; dumppath; tool DeleteAnchorPoint; down 176 88 - 1 1; down 112 88 - 1 1; dumppath",
        "doc 32 24; viewport 320 240 1; view 4 0 0 0; tool Pen; down 112 88 - 1 1; up 112 88 - 1 1; down 152 88 - 1 1; move 160 96 - 1 1; up 160 96 - 1 1; down 192 88 - 1 1; up 192 88 - 1 1; down 192 136 - 1 1; up 192 136 - 1 1; key Enter -; tool DirectSelection; options; down 112 88 - 1 1; move 116 92 - 1 1; up 116 92 - 1 1; dumppath; down 192 88 S 1 1; up 192 88 S 1 1; key Right S; key Up -; dumppath; down 216 160 - 1 1; move 176 80 - 1 1; up 176 80 - 1 1; key Delete -; dumppath; down 160 96 - 1 1; move 168 104 A 1 1; up 168 104 A 1 1; dumppath; down 152 88 - 1 1; key Left -; key Delete -; dumppath",
        "doc 32 24; viewport 320 240 1; view 4 0 0 0; tool Pen; down 104 80 - 1 1; up 104 80 - 1 1; down 160 80 - 1 1; up 160 80 - 1 1; down 160 128 - 1 1; up 160 128 - 1 1; down 104 128 - 1 1; up 104 128 - 1 1; down 104 80 - 1 1; up 104 80 - 1 1; down 136 104 - 1 1; up 136 104 - 1 1; down 208 104 - 1 1; up 208 104 - 1 1; down 208 152 - 1 1; up 208 152 - 1 1; down 136 152 - 1 1; up 136 152 - 1 1; down 136 104 - 1 1; up 136 104 - 1 1; tool PathSelection; option combine 0 click; dumpcombine",
        "doc 32 24; viewport 320 240 1; view 4 0 0 0; tool Pen; down 104 80 - 1 1; up 104 80 - 1 1; down 160 80 - 1 1; up 160 80 - 1 1; down 160 128 - 1 1; up 160 128 - 1 1; down 104 128 - 1 1; up 104 128 - 1 1; down 104 80 - 1 1; up 104 80 - 1 1; down 136 104 - 1 1; move 152 96 - 1 1; up 152 96 - 1 1; down 200 120 - 1 1; move 208 144 - 1 1; up 208 144 - 1 1; down 152 160 - 1 1; move 136 160 - 1 1; up 152 160 - 1 1; down 136 104 - 1 1; up 136 104 - 1 1; tool PathSelection; option subtract 1 click; dumpcombine",
        "doc 32 24; viewport 320 240 1; view 4 0 0 0; tool Pen; down 104 80 - 1 1; up 104 80 - 1 1; down 160 80 - 1 1; up 160 80 - 1 1; down 160 128 - 1 1; up 160 128 - 1 1; down 104 128 - 1 1; up 104 128 - 1 1; down 104 80 - 1 1; up 104 80 - 1 1; down 136 104 - 1 1; move 152 96 - 1 1; up 152 96 - 1 1; down 200 120 - 1 1; move 208 144 - 1 1; up 208 144 - 1 1; down 152 160 - 1 1; move 136 160 - 1 1; up 152 160 - 1 1; down 136 104 - 1 1; up 136 104 - 1 1; tool PathSelection; option intersect 2 click; dumpcombine",
        "doc 32 24; viewport 320 240 1; view 4 0 0 0; tool Pen; down 104 80 - 1 1; up 104 80 - 1 1; down 160 80 - 1 1; up 160 80 - 1 1; down 160 128 - 1 1; up 160 128 - 1 1; down 104 128 - 1 1; up 104 128 - 1 1; down 104 80 - 1 1; up 104 80 - 1 1; down 136 104 - 1 1; up 136 104 - 1 1; down 208 104 - 1 1; up 208 104 - 1 1; down 208 152 - 1 1; up 208 152 - 1 1; key Enter -; tool PathSelection; option exclude 3 click; dumpcombine; option combine 0 click; dumpcombine",
        "doc 32 24; viewport 320 240 1; view 4 0 0 0; layer 1 6 6 20 16; tool Artboard; down 56 32 - 1 1; move 136 112 S 1 1; up 136 112 S 1 1; dumpdoc; select 0; layer 2 4 4 26 2; down 186 132 - 1 1; move 226 172 - 1 1; up 226 172 - 1 1; dumpdoc",
        // Where result contours touch at a point (#869): a hole touching the outline at one point, two holes touching
        // each other, two squares touching at a corner (then subtracted, where the layout decides the area), and an
        // island touching its hole. Each sub-path starts on a free point (the Pen deletes an anchor it starts on).
        "doc 32 24; viewport 320 240 1; view 4 0 0 0; tool Pen; down 104 80 - 1 1; up 104 80 - 1 1; down 216 80 - 1 1; up 216 80 - 1 1; down 216 160 - 1 1; up 216 160 - 1 1; down 104 160 - 1 1; up 104 160 - 1 1; down 104 80 - 1 1; up 104 80 - 1 1; down 136 120 - 1 1; up 136 120 - 1 1; down 160 80 - 1 1; up 160 80 - 1 1; down 184 120 - 1 1; up 184 120 - 1 1; down 136 120 - 1 1; up 136 120 - 1 1; tool PathSelection; option subtract 1 click; dumpcombine; option combine 0 click; dumpcombine",
        "doc 32 24; viewport 320 240 1; view 4 0 0 0; tool Pen; down 104 80 - 1 1; up 104 80 - 1 1; down 216 80 - 1 1; up 216 80 - 1 1; down 216 160 - 1 1; up 216 160 - 1 1; down 104 160 - 1 1; up 104 160 - 1 1; down 104 80 - 1 1; up 104 80 - 1 1; down 128 96 - 1 1; up 128 96 - 1 1; down 160 120 - 1 1; up 160 120 - 1 1; down 128 144 - 1 1; up 128 144 - 1 1; down 128 96 - 1 1; up 128 96 - 1 1; down 192 96 - 1 1; up 192 96 - 1 1; down 192 144 - 1 1; up 192 144 - 1 1; down 160 120 - 1 1; up 160 120 - 1 1; down 192 96 - 1 1; up 192 96 - 1 1; tool PathSelection; option subtract 1 click; dumpcombine; option combine 0 click; dumpcombine",
        "doc 32 24; viewport 320 240 1; view 4 0 0 0; tool Pen; down 112 88 - 1 1; up 112 88 - 1 1; down 152 88 - 1 1; up 152 88 - 1 1; down 152 120 - 1 1; up 152 120 - 1 1; down 112 120 - 1 1; up 112 120 - 1 1; down 112 88 - 1 1; up 112 88 - 1 1; down 192 120 - 1 1; up 192 120 - 1 1; down 192 152 - 1 1; up 192 152 - 1 1; down 152 152 - 1 1; up 152 152 - 1 1; down 152 120 - 1 1; up 152 120 - 1 1; down 192 120 - 1 1; up 192 120 - 1 1; tool PathSelection; option combine 0 click; dumpcombine; option subtract 1 click; dumpcombine",
        "doc 32 24; viewport 320 240 1; view 4 0 0 0; tool Pen; down 104 80 - 1 1; up 104 80 - 1 1; down 216 80 - 1 1; up 216 80 - 1 1; down 216 160 - 1 1; up 216 160 - 1 1; down 104 160 - 1 1; up 104 160 - 1 1; down 104 80 - 1 1; up 104 80 - 1 1; down 128 96 - 1 1; up 128 96 - 1 1; down 192 96 - 1 1; up 192 96 - 1 1; down 192 144 - 1 1; up 192 144 - 1 1; down 128 144 - 1 1; up 128 144 - 1 1; down 128 96 - 1 1; up 128 96 - 1 1; down 144 112 - 1 1; up 144 112 - 1 1; down 160 128 - 1 1; up 160 128 - 1 1; down 128 96 - 1 1; up 128 96 - 1 1; down 144 112 - 1 1; up 144 112 - 1 1; tool PathSelection; option exclude 3 click; dumpcombine; option combine 0 click; dumpcombine",
        // A hole touching two sides of the outline, which linesweeper alone splits into two notched contours.
        "doc 32 24; viewport 320 240 1; view 4 0 0 0; tool Pen; down 104 80 - 1 1; up 104 80 - 1 1; down 216 80 - 1 1; up 216 80 - 1 1; down 216 160 - 1 1; up 216 160 - 1 1; down 104 160 - 1 1; up 104 160 - 1 1; down 104 80 - 1 1; up 104 80 - 1 1; down 128 112 - 1 1; up 128 112 - 1 1; down 160 80 - 1 1; up 160 80 - 1 1; down 216 120 - 1 1; up 216 120 - 1 1; down 160 144 - 1 1; up 160 144 - 1 1; down 128 112 - 1 1; up 128 112 - 1 1; tool PathSelection; option subtract 1 click; dumpcombine; option combine 0 click; dumpcombine",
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
    internal static void SetupAvalonia()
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
        using PixelWriter masks = new(Path.Combine(output, "tools_masks.bin"));
        using PixelWriter layers = new(Path.Combine(output, "tools_layers.bin"));
        for (int n = 0; n < Scenarios.Length; n++)
        {
            cases.Append($"tools {n}|{Scenarios[n]}\n");
            try
            {
                RunTools(n, Scenarios[n], sb, masks, layers);
            }
            catch (Exception e)
            {
                // Keep what ran, to see where the case went wrong.
                File.WriteAllText(Path.Combine(output, "tools.txt"), sb.ToString().ReplaceLineEndings("\n"));
                throw new InvalidOperationException($"tools case {n}", e);
            }
        }
        for (int n = 0; n < ManagerScenarios.Length; n++)
        {
            cases.Append($"manager {n}|{ManagerScenarios[n]}\n");
            RunManager(n, ManagerScenarios[n], sb);
        }
        File.WriteAllText(Path.Combine(output, "tools_cases.txt"), cases.ToString());
        // The Type tools' font list, which the Rust test's host hands its tools.
        string[] fonts = (string[])typeof(TypeTool).GetField("FontFamilies", System.Reflection.BindingFlags.NonPublic | System.Reflection.BindingFlags.Static)!.GetValue(null)!;
        File.WriteAllText(Path.Combine(output, "tools_fonts.txt"), string.Concat(fonts.Select(f => f + "\n")));
        File.WriteAllText(Path.Combine(output, "tools.txt"), sb.ToString().ReplaceLineEndings("\n"));
    }

    static KeyModifiers Mods(string m) =>
        (m.Contains('S') ? KeyModifiers.Shift : 0) | (m.Contains('C') ? KeyModifiers.Control : 0) | (m.Contains('A') ? KeyModifiers.Alt : 0);

    static void RunTools(int n, string script, StringBuilder sb, PixelWriter masks, PixelWriter layers)
    {
        string? lastSelection = null, lastLayer = null, lastMask = null;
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
                        // The shape tools keep their settings in statics; each case starts from their defaults.
                        ShapeTool.Mode = ShapeToolMode.Shape;
                        ShapeTool.Combine = PathCombine.NewLayer;
                        ShapeTool.Fill = null;
                        ShapeTool.Stroke = null;
                        ShapeTool.StrokeWidth = 3;
                        ShapeTool.StrokeAlign = StrokePosition.Center;
                        new TextLayer("settings").CopyTextPropertiesTo(TypeTool.Settings);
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
                case "lockpixels": ((RasterLayer)host.Document!.ActiveLayer!).LockPixels = true; continue;
                case "unlock": ((RasterLayer)host.Document!.ActiveLayer!).LockPixels = false; continue;
                case "hide": host.Document!.ActiveLayer!.Visible = false; continue;
                case "show": host.Document!.ActiveLayer!.Visible = true; continue;
                case "background": host.Document!.ActiveLayer!.IsBackground = true; host.Document.ActiveLayer.Name = ShareX.PhotoEditor.Localization.Strings.LayerNames_Background; continue;
                case "quickmask": host.Document!.QuickMask = a[1] == "1"; continue;
                case "addmask":
                    host.Document!.ActiveLayer!.Mask = Mask(0, host.Document.Width, host.Document.Height);
                    host.Document.EditingMask = true;
                    continue;
                case "fg": host.Foreground = SKColor.Parse(a[1]); continue;
                case "bg": host.Background = SKColor.Parse(a[1]); continue;
                case "locktransparency": ((RasterLayer)host.Document!.ActiveLayer!).LockTransparency = true; continue;
                case "nosource": host.Document!.History.Source = null; continue;
                case "channel":
                    host.Document!.Channels.Add(new AlphaChannel("Alpha 1", Mask(1, host.Document.Width, host.Document.Height)));
                    host.Document.ActiveChannel = host.Document.Channels[^1];
                    continue;
                case "brushpreset":
                    {
                        // A preset from the picker's flyout, as its click does.
                        BrushPreset preset = host.BrushPresets[int.Parse(a[1])];
                        BrushToolBase brush = (BrushToolBase)tool!;
                        brush.Tip = preset.Clone();
                        brush.Size = preset.Size;
                        host.RefreshOptions();
                        break;
                    }
                case "brushsize": ((BrushToolBase)tool!).Size = float.Parse(a[1], CultureInfo.InvariantCulture); host.InvalidateOverlay(); break;
                case "brushhardness": ((BrushToolBase)tool!).Tip.Hardness = (float)(double.Parse(a[1], CultureInfo.InvariantCulture) / 100); break;
                case "tick":
                    {
                        var timer = typeof(BrushToolBase).GetField("_airbrushTimer", System.Reflection.BindingFlags.NonPublic | System.Reflection.BindingFlags.Instance)!.GetValue(tool);
                        timer?.GetType().GetMethod("FireTick", System.Reflection.BindingFlags.NonPublic | System.Reflection.BindingFlags.Instance)!.Invoke(timer, null);
                        extra = "timer=" + (timer == null ? 0 : 1);
                        break;
                    }
                case "selrect":
                    host.Document!.SetSelection(MaskOps.FromRect(new SKRectI(int.Parse(a[1]), int.Parse(a[2]), int.Parse(a[3]), int.Parse(a[4])), host.Document.Width, host.Document.Height));
                    continue;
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
                case "transform":
                    extra = "began=" + (((TransformTool)manager.Get(ToolId.FreeTransform)).Begin(Enum.Parse<TransformMode>(a[1])) ? 1 : 0);
                    break;
                case "flip": ((TransformTool)manager.Get(ToolId.FreeTransform)).ApplyImmediate(b => SKMatrix.CreateScale(-1, 1, b.MidX, b.MidY), "Flip Horizontal"); break;
                case "activate": manager.Select(Enum.Parse<ToolId>(a[1])); break;
                case "undo": host.Document!.History.Undo(); break;
                case "settings":
                    {
                        bool on = a[2] == "1";
                        switch (a[1])
                        {
                            case "autoselect": host.Settings.MoveAutoSelect = on; break;
                            case "groups": host.Settings.MoveAutoSelectGroups = on; break;
                            case "controls": host.Settings.MoveShowTransformControls = on; break;
                            case "lockguides": host.Settings.LockGuides = on; break;
                            case "showguides": host.Settings.ShowGuides = on; break;
                        }
                        continue;
                    }
                case "lockposition": host.Document!.ActiveLayer!.LockPosition = true; continue;
                case "unlockposition": host.Document!.ActiveLayer!.LockPosition = false; continue;
                case "selectlayers":
                    {
                        // The layers selected in the Layers panel, by their place in AllLayers; the last is active.
                        PhotoDocument doc = host.Document!;
                        doc.SelectedLayerIds.Clear();
                        foreach (string place in a.Skip(1)) doc.SelectedLayerIds.Add(doc.AllLayers.ElementAt(int.Parse(place)).Id);
                        doc.ActiveLayer = doc.AllLayers.ElementAt(int.Parse(a[^1]));
                        continue;
                    }
                case "group":
                    {
                        // A new group on top holding the layer at that place in AllLayers.
                        PhotoDocument doc = host.Document!;
                        GroupLayer group = new("Group 1");
                        doc.Root.Add(group);
                        group.Add(doc.AllLayers.ElementAt(int.Parse(a[1])));
                        continue;
                    }
                case "dumppath":
                    {
                        PhotoDocument doc = host.Document!;
                        string activePath = doc.ActivePath == null ? "-" : doc.WorkPath != null && doc.ActivePath.Path == doc.WorkPath ? "Work" : "Saved" + doc.Paths.IndexOf(doc.ActivePath);
                        extra = $"paths work={DescribePath(doc.WorkPath)} active={activePath} saved={doc.Paths.Count} shape={DescribePath((doc.ActiveLayer as ShapeLayer)?.Path)}";
                        break;
                    }
                case "dumpcombine":
                    {
                        // The combined path's anchors are PathOps'; Rust's come from another library, so the area they
                        // fill is compared instead, as a mask.
                        PhotoDocument doc = host.Document!;
                        VectorPath p = doc.ActivePath?.Path ?? (doc.ActiveLayer as ShapeLayer)?.Path ?? doc.WorkPath!;
                        using SKPath sk = p.ToSKPath();
                        masks.Add($"combine/{n}.{step}", doc.Width, doc.Height, MaskBytes(MaskOps.FromPath(sk, doc.Width, doc.Height)));
                        extra = $"combine fill={p.FillType}";
                        break;
                    }
                case "shapefill": ShapeTool.Fill = a[1] == "none" ? null : SKColor.Parse(a[1]); continue;
                case "shapestroke": ShapeTool.Stroke = a[1] == "none" ? null : SKColor.Parse(a[1]); continue;
                // The text box's TextChanged.
                case "typetext": host.Editing!.Text = raw.Trim()[9..].Replace("\\n", "\n").Replace("\\s", " "); host.Editing.Invalidate(); host.InvalidateCanvas(); break;
                case "endtext": host.EndTextEditing(a[1] == "1"); break;
                case "redo": host.Document!.History.Redo(); break;
                // EditorCommands.DeleteLayers, which needs the window; its document side.
                case "deletelayer":
                    {
                        PhotoDocument doc = host.Document!;
                        List<Layer> selected = doc.SelectedLayers.ToList();
                        foreach (Layer gone in selected) doc.RemoveLayer(gone);
                        doc.History.Push(selected.Count > 1 ? ShareX.PhotoEditor.Localization.Strings.EditorCommands_DeleteLayers : ShareX.PhotoEditor.Localization.Strings.EditorCommands_DeleteLayer);
                        host.InvalidateCanvas();
                        break;
                    }
                case "push": host.Document!.History.Push(a[1]); break;
                // The case compares only where its fonts are installed.
                case "needsfonts": continue;
                case "guide": host.Document!.Guides.Add(new Guide(a[1] == "h", float.Parse(a[2], CultureInfo.InvariantCulture))); continue;
                case "layer":
                    {
                        // A pattern layer of a size at an offset, added above the active one.
                        PhotoDocument doc = host.Document!;
                        doc.AddLayer(Raster($"Layer {doc.AllLayers.Count()}", int.Parse(a[1]), int.Parse(a[2]), int.Parse(a[3]), int.Parse(a[4]), int.Parse(a[5])));
                        continue;
                    }
                case "select": host.Document!.ActiveLayer = host.Document.AllLayers.ElementAt(int.Parse(a[1])); continue;
                case "dumpdoc":
                    {
                        PhotoDocument doc = host.Document!;
                        string slices = string.Join(";", doc.Slices.Select(s => $"{s.Bounds.Left},{s.Bounds.Top},{s.Bounds.Right},{s.Bounds.Bottom},{Q(s.Name)},{Q(s.Url)},{(s.UserSlice ? 1 : 0)}"));
                        string guides = string.Join(";", doc.Guides.Select(g => (g.Horizontal ? "h" : "v") + Bits(g.Position)));
                        extra = $"doc={doc.Width}x{doc.Height} pending={(tool!.HasPendingOperation ? 1 : 0)} slices=[{slices}] guides=[{guides}] tree={Tree(doc.Root)} active={Q(doc.ActiveLayer?.Name)}";
                        break;
                    }
                case "dumptool":
                    {
                        static object? F(object o, string name) => o.GetType().GetField(name, System.Reflection.BindingFlags.NonPublic | System.Reflection.BindingFlags.Instance)!.GetValue(o);
                        extra = tool switch
                        {
                            CropTool crop => $"crop {Bits(((SKPoint)F(crop, "_center")!).X, ((SKPoint)F(crop, "_center")!).Y)} {Bits(((SKSize)F(crop, "_size")!).Width, ((SKSize)F(crop, "_size")!).Height)} {Bits((float)F(crop, "_angle")!)} active={((bool)F(crop, "_active")! ? 1 : 0)} pending={(crop.HasPendingOperation ? 1 : 0)}",
                            PerspectiveCropTool p => "quad " + (F(p, "_quad") is SKPoint[] q ? string.Join(" ", q.Select(c => Bits(c.X, c.Y))) : "-") + $" pending={(p.HasPendingOperation ? 1 : 0)}",
                            RulerTool r => $"ruler {(F(r, "_a") is SKPoint pa ? Bits(pa.X, pa.Y) : "-")} {(F(r, "_b") is SKPoint pb ? Bits(pb.X, pb.Y) : "-")} {Bits(r.Angle)} {Bits(r.Length)}",
                            SliceSelectTool s => $"selected={(s.Selected is SliceItem item ? host.Document!.Slices.IndexOf(item) : -1)}",
                            TransformTool ft => $"transform active={(ft.IsActive ? 1 : 0)} quad={string.Join(" ", ((SKPoint[])F(ft, "_quad")!).Select(c => Bits(c.X, c.Y)))} source={Bits(((SKRect)F(ft, "_source")!).Left, ((SKRect)F(ft, "_source")!).Top, ((SKRect)F(ft, "_source")!).Right, ((SKRect)F(ft, "_source")!).Bottom)} mode={ft.ForcedMode} interpolation={ft.Interpolation} tool={manager.Active.Id} previous={manager.Previous?.Id.ToString() ?? "-"}",
                            TypeTool tt => $"type editing={(host.IsTextEditing ? 1 : 0)} new={(host.IsTextEditing && host.EditingIsNew ? 1 : 0)} pending={(tt.HasPendingOperation ? 1 : 0)} tool={manager.Active.Id} selected=[{string.Join(",", host.Document!.AllLayers.Where(l => host.Document.SelectedLayerIds.Contains(l.Id)).Select(l => Q(l.Name)))}] settings={DescribeText(TypeTool.Settings)}",
                            MoveTool => $"move tool={manager.Active.Id} previous={manager.Previous?.Id.ToString() ?? "-"}",
                            _ => throw new InvalidOperationException(raw)
                        };
                        break;
                    }
                case "answer": host.Prompt = null; (host.Pending ?? throw new InvalidOperationException($"{n}.{step} {raw}: no prompt")).SetResult(raw.Trim()[7..]); break;
                case "cancel": host.Prompt = null; (host.Pending ?? throw new InvalidOperationException($"{n}.{step} {raw}: no prompt")).SetResult(null); break;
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
            // The selection by its hash; each new one is in tools_masks.bin too.
            string selection = d0.Selection == null ? "-" : Hash(MaskBytes(d0.Selection));
            if (d0.Selection != null && selection != lastSelection) masks.Add($"tools/{n}.{step - 1}", d0.Width, d0.Height, MaskBytes(d0.Selection));
            lastSelection = selection;
            sb.Append($" sel={selection} busy={Q(host.Busy)}");
            // The active layer's pixels and mask by their hashes; each new one is in tools_layers.bin too.
            if (d0.ActiveLayer is Layer active)
            {
                string layer = "-";
                if (active is RasterLayer raster)
                {
                    using SKBitmap pixels = raster.Surface.Bitmap.Copy();
                    layer = Hash(Rgba(pixels)) + "@" + raster.Offset.X + "," + raster.Offset.Y + "," + pixels.Width + "x" + pixels.Height;
                    // Only the layers a tool changed.
                    if (lastLayer != null && layer != lastLayer) layers.Add($"layer/{n}.{step - 1}", pixels);
                    lastLayer = layer;
                }
                string mask = active.Mask == null ? "-" : Hash(MaskBytes(active.Mask));
                if (active.Mask != null && mask != lastMask) masks.Add($"lmask/{n}.{step - 1}", active.Mask.Width, active.Mask.Height, MaskBytes(active.Mask));
                lastMask = mask;
                sb.Append($" layer={Q(active.Name)}:{layer} lmask={mask} bgl={(active.IsBackground ? 1 : 0)} layers={d0.Root.Children.Count}");
            }
            sb.Append($" prompt={(host.Prompt is var (t, l, i, m) ? $"{Q(t)},{Q(l)},{Q(i)},{(m ? 1 : 0)}" : "-")}");
            if (extra != null) sb.Append(' ').Append(extra);
            sb.Append('\n');
        }
    }

    /// <summary>A vector path for `dumppath`: its fill type, then each sub-path (c closed, o open) as its anchors'
    /// point, in and out handles and smooth flag.</summary>
    static string DescribePath(VectorPath? path) => path == null ? "-" : path.FillType + ":" + string.Join("|", path.SubPaths.Select(s =>
        (s.Closed ? "c" : "o") + string.Join(";", s.Anchors.Select(a => $"{Bits(a.Point.X, a.Point.Y)},{Bits(a.In.X, a.In.Y)},{Bits(a.Out.X, a.Out.Y)},{(a.Smooth ? 1 : 0)}"))));

    /// <summary>A text layer's properties for `dumpdoc` and `dumptool`.</summary>
    static string DescribeText(TextLayer t) =>
        $"{Q(t.Text)}:{Q(t.FontFamily)}:{string.Concat(new[] { t.Bold, t.Italic, t.FauxBold, t.FauxItalic, t.Underline, t.Strikethrough, t.AllCaps }.Select(b => b ? '1' : '0'))}:{Bits(t.FontSize)}:{Hex(t.Color)}:{t.Alignment}:{(t.Vertical ? 1 : 0)}:{Bits(t.Position.X, t.Position.Y)}:{Bits(t.BoxSize.Width, t.BoxSize.Height)}:{Bits(t.Tracking)}:{Bits(t.Leading)}:{t.AntiAlias}:{(t.Transform.IsIdentity ? 1 : 0)}";

    /// <summary>The layer tree for `dumpdoc`: each layer's name and kind, with what the geometry tools change.</summary>
    static string Tree(GroupLayer group) => "[" + string.Join(",", group.Children.Select(Describe)) + "]";

    static string Describe(Layer layer) => Q(layer.Name) + ":" + layer switch
    {
        RasterLayer r => $"raster:{Hash(Rgba(r.Surface.Bitmap))}@{r.Offset.X},{r.Offset.Y},{r.Surface.Width}x{r.Surface.Height}",
        GroupLayer g => $"group:{(g.ArtboardBounds is SKRectI b ? $"{b.Left},{b.Top},{b.Right},{b.Bottom}" : "-")}:{Hex(g.ArtboardBackground)}:{g.BlendMode}:{Tree(g)}",
        ShapeLayer sh => $"shape:{(sh.FillColor is SKColor fc ? Hex(fc) : "-")}:{(sh.StrokeColor is SKColor sc ? Hex(sc) : "-")}:{Bits(sh.StrokeWidth)}:{sh.StrokeAlignment}:{DescribePath(sh.Path)}",
        TextLayer t => $"text:{(t.Visible ? 1 : 0)}:{DescribeText(t)}",
        FrameLayer f => $"frame:{Bits(f.Frame.Left, f.Frame.Top, f.Frame.Right, f.Frame.Bottom)}:{(f.Ellipse ? 1 : 0)}:{(f.Content is PixelSurface c ? Hash(Rgba(c.Bitmap)) + "@" + c.Width + "x" + c.Height : "-")}:{Bits(f.ContentRect.Left, f.ContentRect.Top, f.ContentRect.Right, f.ContentRect.Bottom)}",
        _ => layer.Kind.ToString()
    };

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
    static IEditorHost Host(this ToolBase tool) => (IEditorHost)typeof(ToolBase).GetProperty("Host", System.Reflection.BindingFlags.NonPublic | System.Reflection.BindingFlags.Instance)!.GetValue(tool)!;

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

        // Selection tools on a 1920 x 1080 document at 100%, events in document pixels.
        void Tool(string name, ToolId id, Action<ToolBase, Func<float, float, KeyModifiers, ToolInput>> run, int runs = 3)
        {
            double best = double.MaxValue;
            for (int r = 0; r < runs + 1; r++)
            {
                Part13.TestHost host = new();
                PhotoDocument d = new(w, h, 72, createBackground: false);
                d.Root.Add(Raster("Base", 0, w, h));
                d.ActiveLayer = d.Root.Children[0];
                d.History.Initialize("Open");
                host.Document = d;
                host.View = new DocumentView(d) { Viewport = new Size(w, h) };
                ToolManager tools = new(host);
                host.Tools = tools;
                ToolInput At(float x, float y, KeyModifiers m) => new() { Doc = new SKPoint(x, y), Screen = new Point(x, y), LeftButton = true, IsPressed = true, Modifiers = m };
                Stopwatch sw = Stopwatch.StartNew();
                run(tools.Get(id), At);
                if (r > 0) best = Math.Min(best, sw.Elapsed.TotalMilliseconds);
            }
            Console.WriteLine($"{name}: {best:0.0} ms");
        }
        Tool("rectangular marquee, 800 x 600", ToolId.RectangularMarquee, (t, at) => { t.PointerDown(at(300, 200, 0)); t.PointerMove(at(1100, 800, 0)); t.PointerUp(at(1100, 800, 0)); });
        Tool("elliptical marquee, 800 x 600", ToolId.EllipticalMarquee, (t, at) => { t.PointerDown(at(300, 200, 0)); t.PointerMove(at(1100, 800, 0)); t.PointerUp(at(1100, 800, 0)); });
        Tool("lasso, 200 points", ToolId.Lasso, (t, at) =>
        {
            t.PointerDown(at(960, 140, 0));
            for (int i = 1; i < 200; i++) t.PointerMove(at(960 + MathF.Sin(i * MathF.PI / 100) * 600, 540 - MathF.Cos(i * MathF.PI / 100) * 400, 0));
            t.PointerUp(at(960, 140, 0));
        });
        Tool("magic wand click", ToolId.MagicWand, (t, at) => t.PointerDown(at(500, 300, 0)));
        Tool("quick selection, 10 steps", ToolId.QuickSelection, (t, at) =>
        {
            t.PointerDown(at(600, 500, 0));
            for (int i = 1; i <= 10; i++) t.PointerMove(at(600 + i * 10, 500, 0));
            t.PointerUp(at(700, 500, 0));
        }, 1);
        Tool("gradient, linear", ToolId.Gradient, (t, at) => { t.PointerDown(at(200, 300, 0)); t.PointerMove(at(1700, 800, 0)); t.PointerUp(at(1700, 800, 0)); });
        Tool("gradient, diamond", ToolId.Gradient, (t, at) =>
        {
            ((GradientTool)t).Type = GradientType.Diamond;
            t.PointerDown(at(960, 540, 0)); t.PointerMove(at(1300, 700, 0)); t.PointerUp(at(1300, 700, 0));
        });
        Tool("paint bucket click", ToolId.PaintBucket, (t, at) => t.PointerDown(at(500, 300, 0)));
        Tool("magic eraser click", ToolId.MagicEraser, (t, at) => t.PointerDown(at(500, 300, 0)));
        void Stroke(ToolBase t, Func<float, float, KeyModifiers, ToolInput> at, float size)
        {
            ((BrushToolBase)t).Size = size;
            t.PointerDown(at(200, 300, 0));
            for (int i = 1; i <= 40; i++) t.PointerMove(at(200 + i * 35, 300 + MathF.Sin(i * 0.3f) * 200, 0));
            t.PointerUp(at(1600, 300, 0));
        }
        Tool("brush, 100 px, 40 points", ToolId.Brush, (t, at) => Stroke(t, at, 100));
        Tool("eraser, 60 px, 40 points", ToolId.Eraser, (t, at) => Stroke(t, at, 60));
        Tool("blur, 60 px, 40 points", ToolId.Blur, (t, at) => Stroke(t, at, 60));
        Tool("dodge, 60 px, 40 points", ToolId.Dodge, (t, at) => Stroke(t, at, 60));
        Tool("history brush, 60 px, 40 points", ToolId.HistoryBrush, (t, at) => Stroke(t, at, 60));
        Tool("clone stamp, 60 px, 40 points", ToolId.CloneStamp, (t, at) => { t.PointerDown(at(100, 100, KeyModifiers.Alt)); Stroke(t, at, 60); });
        Tool("healing brush, 30 px, 40 points", ToolId.HealingBrush, (t, at) => { t.PointerDown(at(100, 100, KeyModifiers.Alt)); Stroke(t, at, 30); }, 3);
        Tool("spot healing, 25 px, 10 points", ToolId.SpotHealingBrush, (t, at) =>
        {
            t.PointerDown(at(900, 500, 0));
            for (int i = 1; i <= 10; i++) t.PointerMove(at(900 + i * 4, 500, 0));
            t.PointerUp(at(940, 500, 0));
        }, 3);
        Tool("patch, 200 x 150 dragged 300 px", ToolId.Patch, (t, at) =>
        {
            t.Host().Document!.SetSelection(MaskOps.FromRect(new SKRectI(800, 400, 1000, 550), w, h));
            t.PointerDown(at(900, 475, 0)); t.PointerMove(at(1200, 475, 0)); t.PointerUp(at(1200, 475, 0));
        }, 3);
        Tool("red eye click", ToolId.RedEye, (t, at) => { t.PointerDown(at(1700, 300, 0)); t.PointerUp(at(1700, 300, 0)); });
        Tool("selection brush, 100 steps", ToolId.SelectionBrush, (t, at) =>
        {
            t.PointerDown(at(400, 400, 0));
            for (int i = 1; i <= 100; i++) t.PointerMove(at(400 + i * 8, 400 + i * 3, 0));
            t.PointerUp(at(1200, 700, 0));
        });
        Tool("crop to 1760 x 990", ToolId.Crop, (t, at) =>
        {
            t.PointerDown(at(2, 2, 0)); t.PointerMove(at(160, 90, 0)); t.PointerUp(at(160, 90, 0)); t.Commit();
        });
        Tool("crop rotated 5 degrees", ToolId.Crop, (t, at) =>
        {
            t.PointerDown(at(1930, 540, 0)); t.PointerMove(at(1930, 708, 0)); t.PointerUp(at(1930, 708, 0)); t.Commit();
        });
        Tool("perspective crop", ToolId.PerspectiveCrop, (t, at) =>
        {
            t.PointerDown(at(100, 100, 0)); t.PointerMove(at(1800, 1000, 0)); t.PointerUp(at(1800, 1000, 0));
            t.PointerDown(at(1800, 100, 0)); t.PointerMove(at(1700, 150, 0)); t.PointerUp(at(1700, 150, 0));
            t.Commit();
        });
        Tool("frame from the layer", ToolId.Frame, (t, at) =>
        {
            t.PointerDown(at(100, 100, KeyModifiers.Control)); t.PointerMove(at(1800, 1000, KeyModifiers.Control)); t.PointerUp(at(1800, 1000, KeyModifiers.Control));
        });
        Tool("move layer, 100 steps", ToolId.Move, (t, at) =>
        {
            t.PointerDown(at(900, 500, 0));
            for (int i = 1; i <= 100; i++) t.PointerMove(at(900 + i * 3, 500 + i, 0));
            t.PointerUp(at(1200, 600, 0));
        });
        Tool("move selection 400 x 300, 100 steps", ToolId.Move, (t, at) =>
        {
            PhotoDocument d = t.Host().Document!;
            d.SetSelection(MaskOps.FromRect(new SKRectI(700, 400, 1100, 700), d.Width, d.Height));
            t.PointerDown(at(900, 500, 0));
            for (int i = 1; i <= 100; i++) t.PointerMove(at(900 + i * 3, 500 + i, 0));
            t.PointerUp(at(1200, 600, 0));
        });
        Tool("free transform scale, 10 moves, commit", ToolId.FreeTransform, (t, at) =>
        {
            TransformTool ft = (TransformTool)t;
            ft.Begin(TransformMode.Free);
            ft.PointerDown(at(1920, 1080, 0));
            for (int i = 1; i <= 10; i++) ft.PointerMove(at(1920 - i * 20, 1080 - i * 12, 0));
            ft.PointerUp(at(1720, 960, 0));
            ft.Commit();
        });
        Tool("free transform rotate 10 degrees, commit", ToolId.FreeTransform, (t, at) =>
        {
            TransformTool ft = (TransformTool)t;
            ft.Begin(TransformMode.Free);
            Part13.SetupAvalonia();
            OptionsBuilder builder = new(t.Host());
            ft.BuildOptions(builder);
            ((NumericUpDown)Part13.FlattenOptions(builder.Root)[13].Control).Value = 10;
            ft.Commit();
        });
        Tool("freeform pen, 500 points", ToolId.FreeformPen, (t, at) =>
        {
            t.PointerDown(at(960, 240, 0));
            for (int i = 1; i <= 500; i++)
            {
                float a = i / 500f * MathF.Tau;
                t.PointerMove(at(960 + MathF.Sin(a) * 300, 540 - MathF.Cos(a) * 300, 0));
            }
            t.PointerUp(at(960, 240, 0));
        });
        Tool("magnetic freeform pen, 200 points", ToolId.FreeformPen, (t, at) =>
        {
            ((FreeformPenTool)t).Magnetic = true;
            t.PointerDown(at(960, 240, 0));
            for (int i = 1; i <= 200; i++)
            {
                float a = i / 200f * MathF.Tau;
                t.PointerMove(at(960 + MathF.Sin(a) * 300, 540 - MathF.Cos(a) * 300, 0));
            }
            t.PointerUp(at(960, 240, 0));
        });
        Tool("combine two 32-anchor circles", ToolId.PathSelection, (t, at) =>
        {
            static SubPath Circle(float cx, float cy, float r)
            {
                const int n = 32;
                float k = 4f / 3f * MathF.Tan(MathF.PI / (2 * n)) * r;
                SubPath sub = new() { Closed = true };
                for (int i = 0; i < n; i++)
                {
                    float a = i / (float)n * MathF.Tau;
                    (float s, float c) = MathF.SinCos(a);
                    SKPoint p = new(cx + c * r, cy + s * r);
                    sub.Anchors.Add(new PathAnchor(p, new SKPoint(p.X + s * k, p.Y - c * k), new SKPoint(p.X - s * k, p.Y + c * k), true));
                }
                return sub;
            }
            PhotoDocument d = t.Host().Document!;
            d.WorkPath = new VectorPath();
            d.WorkPath.SubPaths.Add(Circle(800, 540, 300));
            d.WorkPath.SubPaths.Add(Circle(1100, 540, 300));
            d.ActivePath = new NamedPath(ShareX.PhotoEditor.Localization.Strings.PathNames_WorkPath, d.WorkPath);
            typeof(PathSelectionTool).GetMethod("Combine", System.Reflection.BindingFlags.NonPublic | System.Reflection.BindingFlags.Instance)!.Invoke(t, [SKPathOp.Union]);
        });
        foreach (var (name, mode, kind) in new[] { ("rectangle in pixels", ShapeToolMode.Pixels, ToolId.Rectangle), ("ellipse in pixels", ShapeToolMode.Pixels, ToolId.Ellipse), ("gear as a shape layer", ShapeToolMode.Shape, ToolId.CustomShape) })
        {
            Tool($"{name}, 1600 x 900", kind, (t, at) =>
            {
                ShapeTool.Mode = mode;
                if (kind == ToolId.CustomShape) ((ShapeTool)t).Custom = CustomShape.Defaults[8];
                t.PointerDown(at(160, 90, 0)); t.PointerMove(at(1760, 990, 0)); t.PointerUp(at(1760, 990, 0));
            });
        }
        ShapeTool.Mode = ShapeToolMode.Shape;
        Tool("type mask, two lines at 120 px, committed", ToolId.HorizontalTypeMask, (t, at) =>
        {
            Part13.TestHost host = (Part13.TestHost)t.Host();
            host.Tools.Select(ToolId.HorizontalTypeMask);
            TypeTool.Settings.FontSize = 120;
            t.PointerDown(at(160, 90, 0)); t.PointerMove(at(1760, 990, 0)); t.PointerUp(at(1760, 990, 0));
            host.Editing!.Text = "The quick brown fox\njumps over the lazy dog";
            host.Editing.Invalidate();
            host.EndTextEditing(true);
        });
        foreach (float tracking in new[] { 0f, 50f })
        {
            double best = double.MaxValue;
            for (int r = 0; r < 4; r++)
            {
                PhotoDocument d = new(w, h, 72, createBackground: false);
                d.Root.Add(new TextLayer("Text")
                {
                    Text = string.Concat(Enumerable.Repeat("The quick brown fox jumps over the lazy dog. ", 22)),
                    FontSize = 24,
                    Tracking = tracking,
                    Position = new SKPoint(100, 100),
                    BoxSize = new SKSize(1600, 900)
                });
                Stopwatch sw = Stopwatch.StartNew();
                using SKBitmap flat = Compositor.Flatten(d);
                if (r > 0) best = Math.Min(best, sw.Elapsed.TotalMilliseconds);
            }
            Console.WriteLine($"text layer, 990 characters at 24 px, tracking {tracking}, flattened: {best:0.0} ms");
        }
        Tool("artboard around the layer", ToolId.Artboard, (t, at) =>
        {
            t.PointerDown(at(0, 0, 0)); t.PointerMove(at(1920, 1080, 0)); t.PointerUp(at(1920, 1080, 0));
        });
    }
}
