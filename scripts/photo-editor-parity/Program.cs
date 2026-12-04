// Writes what the C# Photo editor core (legacy/ShareX.PhotoEditor/Core) produces for a fixed set of documents, as the
// reference the Rust port (crates/sharex-photo-editor) is tested against.
//
//   PhotoEditorRef <output folder> [bench]   (scripts/photo-editor-parity/regenerate.sh builds and runs it)
//
// Writes compositor.bin (named premultiplied RGBA images), layer_ops.bin, commands.txt, history.txt, vector.txt,
// shapes.bin, text.txt (text layout with Segoe UI and Arial), text.bin, paths.txt, kinds.bin, adjustments.txt,
// transforms.bin, transforms.txt, project_cs.sxpe and project_cs.txt, and project_rs.txt from the Rust-written
// project_rs.sxpe when it is there; io/cs_* with image_io.bin and image_io.txt (decoding io/rs_* too). "bench"
// instead prints the time to flatten a few document sizes and to rotate, resize and flip a 1920 x 1080 one; "cut"
// "glyphs", "families" and "heif" write only Part15's, Part16's, Part17's or Part18's files, and "io" only Part6's.
using System.Diagnostics;
using System.Globalization;
using System.Text;
using ShareX.PhotoEditor.Core;
using ShareX.PhotoEditor.Imaging;
using ShareX.PhotoEditor.Localization;
using SkiaSharp;
using static Fixtures;

CultureInfo.CurrentCulture = CultureInfo.InvariantCulture;
CultureInfo.CurrentUICulture = CultureInfo.InvariantCulture;
Strings.Culture = CultureInfo.InvariantCulture;

if (args.Length > 1 && args[1] == "bench")
{
    if (args.Length > 2 && args[2] == "imaging") Part7Bench.Run();
    else if (args.Length > 2 && args[2] == "adjustments") Part8Bench.Run(Path.Combine(args[0], "lut"));
    else if (args.Length > 2 && args[2] == "filters") Part9Bench.Run();
    else if (args.Length > 2 && args[2] == "brushes") Part11Bench.Run();
    else if (args.Length > 2 && args[2] == "retouch") Part12Bench.Run();
    else if (args.Length > 2 && args[2] == "tools") Part13Bench.Run();
    else Bench.Run();
    return;
}

string output = args.Length > 0 ? args[0] : ".";
Directory.CreateDirectory(output);
if (args.Length > 1 && args[1] == "io")
{
    Part6.Write(output);
    return;
}
if (args.Length > 1 && args[1] == "cut")
{
    Part15.Write(output);
    return;
}
if (args.Length > 1 && args[1] == "glyphs")
{
    Part16.Write(output);
    return;
}
if (args.Length > 1 && args[1] == "families")
{
    Part17.Write(output);
    return;
}
if (args.Length > 1 && args[1] == "heif")
{
    Part18.Write(output, required: true);
    return;
}
if (args.Length > 2 && args[1] == "glyph-case")
{
    Part16.WriteCase(output, int.Parse(args[2]));
    return;
}
using (PixelWriter w = new(Path.Combine(output, "compositor.bin"))) Cases.Compositor(w);
using (PixelWriter w = new(Path.Combine(output, "layer_ops.bin"))) Cases.LayerOpsCases(w);
File.WriteAllText(Path.Combine(output, "commands.txt"), Cases.CommandCases().ReplaceLineEndings("\n"));
File.WriteAllText(Path.Combine(output, "history.txt"), Cases.HistoryCases().ReplaceLineEndings("\n"));
File.WriteAllText(Path.Combine(output, "vector.txt"), Part2.VectorCases().ReplaceLineEndings("\n"));
using (PixelWriter w = new(Path.Combine(output, "shapes.bin"))) Part2.ShapeCases(w);
File.WriteAllText(Path.Combine(output, "text.txt"), Part2.TextLayoutCases().ReplaceLineEndings("\n"));
using (PixelWriter w = new(Path.Combine(output, "text.bin"))) Part2.TextRenderCases(w);
using (PixelWriter w = new(Path.Combine(output, "kinds.bin"))) Part3.RenderCases(w);
File.WriteAllText(Path.Combine(output, "adjustments.txt"), Part3.AdjustmentCases().ReplaceLineEndings("\n"));
File.WriteAllText(Path.Combine(output, "paths.txt"), Part2.PathHistoryCases().ReplaceLineEndings("\n"));
using (PixelWriter w = new(Path.Combine(output, "transforms.bin")))
{
    File.WriteAllText(Path.Combine(output, "transforms.txt"), Part4.Cases(w).ReplaceLineEndings("\n"));
}
Part5.Write(output);
Part6.Write(output);
Part14.Write(output);
Part15.Write(output);
Part16.Write(output);
Part17.Write(output);
Part18.Write(output, required: false);
Part7.Write(output);
Part8.Write(output);
Part9.Write(output);
Part10.Write(output);
Part11.Write(output);
Part12.Write(output);
Part13.Write(output);
Console.WriteLine($"wrote {output}");

static class Cases
{
    public static readonly LayerBlendMode[] AllModes = Enum.GetValues<LayerBlendMode>();

    static PixelSurface Clone(PixelSurface s) => s.Clone();

    public static void Compositor(PixelWriter w)
    {
        // Two raster layers, the top one in every blend mode at three opacities (the direct and the CPU paths).
        foreach (LayerBlendMode mode in AllModes)
        {
            foreach (float opacity in new[] { 1f, 0.6f, 0.25f })
            {
                RasterLayer top = Raster("Top", 1);
                top.BlendMode = mode;
                top.Opacity = opacity;
                using PhotoDocument doc = Doc(Raster("Base", 0), top);
                using SKBitmap flat = ShareX.PhotoEditor.Core.Compositor.Flatten(doc);
                w.Add($"blend/{mode}/{F(opacity)}", flat);
            }
            // With a mask: the layer is rendered on its own first, then composited.
            foreach (float opacity in new[] { 1f, 0.6f })
            {
                RasterLayer top = Raster("Top", 1);
                top.BlendMode = mode;
                top.Opacity = opacity;
                top.Mask = Mask(0);
                using PhotoDocument doc = Doc(Raster("Base", 0), top);
                using SKBitmap flat = ShareX.PhotoEditor.Core.Compositor.Flatten(doc);
                w.Add($"masked/{mode}/{F(opacity)}", flat);
            }
            // Fill opacity, with the mask turned off.
            {
                RasterLayer top = Raster("Top", 1);
                top.BlendMode = mode;
                top.Opacity = 0.9f;
                top.FillOpacity = 0.5f;
                top.Mask = Mask(1);
                top.MaskEnabled = false;
                using PhotoDocument doc = Doc(Raster("Base", 0), top);
                using SKBitmap flat = ShareX.PhotoEditor.Core.Compositor.Flatten(doc);
                w.Add($"fill/{mode}", flat);
            }
            // A layer clipped to the one below it.
            {
                RasterLayer clipped = Raster("Clipped", 2);
                clipped.BlendMode = mode;
                clipped.Opacity = 0.7f;
                clipped.IsClipped = true;
                RasterLayer middle = Raster("Middle", 1);
                middle.Opacity = 0.8f;
                using PhotoDocument doc = Doc(Raster("Base", 0), middle, clipped);
                using SKBitmap flat = ShareX.PhotoEditor.Core.Compositor.Flatten(doc);
                w.Add($"clip/{mode}", flat);
            }
            // An isolated group in the blend mode, and a pass-through group with its children in the blend mode.
            {
                GroupLayer group = new("Group") { BlendMode = mode == LayerBlendMode.PassThrough ? LayerBlendMode.Normal : mode, Opacity = 0.8f };
                RasterLayer inner = Raster("Inner", 2);
                inner.BlendMode = LayerBlendMode.Multiply;
                inner.Opacity = 0.5f;
                group.Add(Raster("Top", 1));
                group.Add(inner);
                using PhotoDocument doc = Doc(Raster("Base", 0), group);
                using SKBitmap flat = ShareX.PhotoEditor.Core.Compositor.Flatten(doc);
                w.Add($"group/{mode}", flat);
            }
            {
                GroupLayer group = new("Group") { Opacity = 0.6f, Mask = Mask(1) };
                RasterLayer top = Raster("Top", 1);
                top.BlendMode = mode;
                group.Add(top);
                group.Add(Raster("Inner", 2, 8, 8, 4, 4));
                using PhotoDocument doc = Doc(Raster("Base", 0), group);
                using SKBitmap flat = ShareX.PhotoEditor.Core.Compositor.Flatten(doc);
                w.Add($"passthrough/{mode}", flat);
            }
        }

        // Pass-through group at full opacity, without a mask, renders straight into the document.
        {
            GroupLayer group = new("Group");
            RasterLayer top = Raster("Top", 1);
            top.BlendMode = LayerBlendMode.Overlay;
            group.Add(top);
            using PhotoDocument doc = Doc(Raster("Base", 0), group);
            using SKBitmap flat = ShareX.PhotoEditor.Core.Compositor.Flatten(doc);
            w.Add("passthrough_plain", flat);
        }
        // A pass-through group with a layer clipped to it is rendered isolated.
        {
            GroupLayer group = new("Group");
            RasterLayer top = Raster("Top", 1);
            top.BlendMode = LayerBlendMode.Screen;
            group.Add(top);
            RasterLayer clipped = Raster("Clipped", 2);
            clipped.IsClipped = true;
            clipped.BlendMode = LayerBlendMode.Multiply;
            using PhotoDocument doc = Doc(Raster("Base", 0), group, clipped);
            using SKBitmap flat = ShareX.PhotoEditor.Core.Compositor.Flatten(doc);
            w.Add("passthrough_clipped", flat);
        }
        // Hidden layers, including a hidden layer with layers clipped to it.
        {
            RasterLayer middle = Raster("Middle", 1);
            middle.Visible = false;
            RasterLayer clipped = Raster("Clipped", 2);
            clipped.IsClipped = true;
            RasterLayer hiddenClipped = Raster("Hidden clipped", 1, 6, 6, 2, 2);
            hiddenClipped.IsClipped = true;
            hiddenClipped.Visible = false;
            RasterLayer top = Raster("Top", 2, 8, 8, 6, 1);
            RasterLayer clippedToTop = Raster("Clipped to top", 1, 16, 16);
            clippedToTop.IsClipped = true;
            using PhotoDocument doc = Doc(Raster("Base", 0), middle, clipped, top, hiddenClipped, clippedToTop);
            using SKBitmap flat = ShareX.PhotoEditor.Core.Compositor.Flatten(doc);
            w.Add("hidden", flat);
        }
        // Layers offset partly outside the canvas.
        foreach (LayerBlendMode mode in new[] { LayerBlendMode.Normal, LayerBlendMode.Multiply, LayerBlendMode.LinearBurn })
        {
            RasterLayer top = Raster("Top", 1, 10, 10, 9, -4);
            top.BlendMode = mode;
            RasterLayer left = Raster("Left", 2, 7, 20, -3, 2);
            left.Opacity = 0.5f;
            using PhotoDocument doc = Doc(Raster("Base", 0), top, left);
            using SKBitmap flat = ShareX.PhotoEditor.Core.Compositor.Flatten(doc);
            w.Add($"offset/{mode}", flat);
        }
        // Artboards: an opaque and a translucent background, content offset outside the artboard.
        foreach (SKColor background in new[] { new SKColor(200, 220, 255, 255), new SKColor(10, 200, 30, 128) })
        {
            GroupLayer board = new("Artboard") { ArtboardBounds = new SKRectI(2, 3, 13, 12), ArtboardBackground = background, BlendMode = LayerBlendMode.Normal };
            board.Add(Raster("Top", 1, 16, 16, -3, -2));
            using PhotoDocument doc = Doc(Raster("Base", 0), board);
            using SKBitmap flat = ShareX.PhotoEditor.Core.Compositor.Flatten(doc);
            w.Add($"artboard/{background.Alpha}", flat);
        }
        // Nested groups.
        {
            GroupLayer inner = new("Inner") { BlendMode = LayerBlendMode.Multiply };
            inner.Add(Raster("Top", 1));
            GroupLayer outer = new("Outer") { Opacity = 0.5f };
            outer.Add(Raster("Middle", 2));
            outer.Add(inner);
            using PhotoDocument doc = Doc(Raster("Base", 0), outer);
            using SKBitmap flat = ShareX.PhotoEditor.Core.Compositor.Flatten(doc);
            w.Add("nested", flat);
        }
        // Render into part of a target that already has pixels.
        {
            RasterLayer top = Raster("Top", 1);
            top.BlendMode = LayerBlendMode.Difference;
            using PhotoDocument doc = Doc(Raster("Base", 0), top);
            using SKBitmap target = Surface(2).Bitmap.Copy();
            ShareX.PhotoEditor.Core.Compositor.Render(doc, target, new SKRectI(3, 4, 11, 20));
            w.Add("render_area", target);
            // A zero-width area inside the document leaves the target alone.
            using SKBitmap untouched = Surface(2).Bitmap.Copy();
            ShareX.PhotoEditor.Core.Compositor.Render(doc, untouched, new SKRectI(5, 0, 5, 16));
            w.Add("render_area_zero_width", untouched);
        }
        // Rounding of the 8-bit Destination In a mask is drawn with: alpha 253 masked by 191 is 189.5, which Skia
        // rounds up.
        {
            RasterLayer top = new("Top", PixelSurface.CreateColor(Size, Size, new SKColor(200, 100, 50, 253))) { Mask = PixelSurface.CreateMask(Size, Size, 191) };
            using PhotoDocument doc = Doc(top);
            using SKBitmap flat = ShareX.PhotoEditor.Core.Compositor.Flatten(doc);
            w.Add("rounding/dst_in", flat);
        }
        // A paint alpha that rounds to 0 draws nothing in Source Over.
        {
            RasterLayer top = Raster("Top", 1);
            top.Opacity = 0.01f;
            top.FillOpacity = 0.01f;
            using PhotoDocument doc = Doc(Raster("Base", 0), top);
            using SKBitmap flat = ShareX.PhotoEditor.Core.Compositor.Flatten(doc);
            w.Add("zero_alpha", flat);
        }
        // One layer on its own, with and without its mask, and a set of layers.
        {
            RasterLayer top = Raster("Top", 1, 12, 12, 2, 3);
            top.FillOpacity = 0.7f;
            top.Opacity = 0.3f;
            top.Mask = Mask(0);
            using PhotoDocument doc = Doc(Raster("Base", 0), top);
            using (SKBitmap one = ShareX.PhotoEditor.Core.Compositor.RenderLayer(doc, top, false)) w.Add("render_layer/no_mask", one);
            using (SKBitmap one = ShareX.PhotoEditor.Core.Compositor.RenderLayer(doc, top, true)) w.Add("render_layer/mask", one);
            using (SKBitmap set = ShareX.PhotoEditor.Core.Compositor.RenderLayers(doc, [doc.Root.Children[0], top])) w.Add("render_layers", set);
        }
    }

    public static void LayerOpsCases(PixelWriter w)
    {
        // CompositeMasked with a coverage mask and a selection, in each paint mode (Dissolve uses a random source in
        // C#, so it is left out), with transparency locked and not.
        foreach (LayerBlendMode mode in BlendModes.PaintModes.Where(m => m != LayerBlendMode.Dissolve))
        {
            foreach (bool locked in new[] { false, true })
            {
                RasterLayer layer = Raster("Base", 0);
                layer.LockTransparency = locked;
                using PhotoDocument doc = Doc(layer);
                doc.SetSelectionLive(Mask(1));
                PixelSurface source = Surface(1);
                Span<uint> src = source.GetPixelSpan();
                uint[] copy = src.ToArray();
                LayerOps.CompositeMasked(doc, layer, (x, y) => copy[y * Size + x], Mask(0), 0.7f, mode);
                w.Add($"composite/{mode}/{(locked ? "locked" : "free")}", layer.Surface.Bitmap);
            }
        }
        // A limit rectangle, no coverage, no selection.
        {
            RasterLayer layer = Raster("Base", 0);
            using PhotoDocument doc = Doc(layer);
            uint color = ShareX.PhotoEditor.Imaging.ColorMath.FromColor(new SKColor(30, 90, 200, 150));
            LayerOps.CompositeMasked(doc, layer, (_, _) => color, null, 1, LayerBlendMode.Normal, new SKRectI(2, 2, 9, 30));
            w.Add("composite/limit", layer.Surface.Bitmap);
        }
        // The layer grows to cover the document.
        {
            RasterLayer layer = Raster("Small", 0, 8, 6, 4, 5);
            using PhotoDocument doc = Doc(layer);
            uint color = ShareX.PhotoEditor.Imaging.ColorMath.FromColor(new SKColor(250, 10, 100, 255));
            LayerOps.CompositeMasked(doc, layer, (_, _) => color, Mask(0), 0.5f, LayerBlendMode.Multiply);
            w.Add($"composite/grow/{layer.Offset.X},{layer.Offset.Y}", layer.Surface.Bitmap);
        }
        // EraseMasked with coverage and a selection, and with only a selection.
        {
            RasterLayer layer = Raster("Base", 0);
            using PhotoDocument doc = Doc(layer);
            doc.SetSelectionLive(Mask(1));
            LayerOps.EraseMasked(doc, layer, Mask(0), 0.8f);
            w.Add("erase/coverage", layer.Surface.Bitmap);
        }
        {
            RasterLayer layer = Raster("Base", 0);
            using PhotoDocument doc = Doc(layer);
            doc.SetSelectionLive(Mask(1));
            LayerOps.EraseMasked(doc, layer, null, 1);
            w.Add("erase/selection", layer.Surface.Bitmap);
        }
        // The pixel helpers: CompositePixel and BlendBitmaps for every mode on every pair of pattern pixels.
        foreach (LayerBlendMode mode in AllModes)
        {
            SKBitmap dst = Surface(0).Bitmap;
            using PixelSurface srcSurface = Surface(1);
            BlendModes.BlendBitmaps(dst, srcSurface.Bitmap, mode, 0.65f, new SKRectI(1, 2, 15, 16), preserveAlpha: false);
            w.Add($"blend_bitmaps/{mode}", dst);
            SKBitmap kept = Surface(0).Bitmap;
            BlendModes.BlendBitmaps(kept, srcSurface.Bitmap, mode, 0.65f, new SKRectI(0, 0, 16, 16), preserveAlpha: true);
            w.Add($"blend_bitmaps_preserve/{mode}", kept);
        }
        // StrokeSelection (Edit > Stroke) in each position, the ring over a soft selection's edge.
        foreach (StrokePosition position in Enum.GetValues<StrokePosition>())
        {
            RasterLayer layer = Raster("Base", 0);
            using PhotoDocument doc = Doc(layer);
            doc.SetSelectionLive(Mask(1));
            LayerOps.StrokeSelection(doc, layer, 3, new SKColor(200, 40, 90, 220), position, 0.8f, LayerBlendMode.Normal);
            w.Add($"stroke_selection/{position}", layer.Surface.Bitmap);
        }
        // The built-in patterns' tiles (Edit > Fill's patterns).
        foreach (PatternDefinition pattern in PatternDefinition.CreateDefaults()) w.Add($"pattern/{pattern.Name}", pattern.Tile);
    }

    static string Step(Host host, string label)
    {
        PhotoDocument doc = host.Document;
        StringBuilder sb = new();
        sb.Append($"## {label}\n");
        if (host.Message != null) sb.Append($"message: {host.Message}\n");
        sb.Append($"history: [{string.Join(", ", doc.History.Entries.Select(e => e.Name))}] index={doc.History.Index}\n");
        sb.Append(Dump.Document(doc));
        return sb.ToString();
    }

    static Host Sample()
    {
        PhotoDocument doc = new(Size, Size, 72, createBackground: true) { Title = "Test" };
        RasterLayer one = Raster("One", 1, 12, 10, 2, 3);
        one.BlendMode = LayerBlendMode.Multiply;
        one.Opacity = 0.75f;
        doc.AddLayer(one);
        RasterLayer two = Raster("Two", 2);
        two.Mask = Mask(0);
        doc.AddLayer(two);
        doc.History.Initialize("Open");
        return new Host(doc);
    }

    static Layer Find(Host h, string name) => h.Document.AllLayers.First(l => l.Name == name);

    static void Select(Host h, params string[] names)
    {
        h.Document.SelectedLayerIds.Clear();
        foreach (string n in names) h.Document.SelectedLayerIds.Add(Find(h, n).Id);
        h.Document.ActiveLayer = Find(h, names[^1]);
    }

    public static string CommandCases()
    {
        StringBuilder sb = new();
        void Run(string label, Action<Host> action)
        {
            Host h = Sample();
            action(h);
            sb.Append(Step(h, label));
            h.Document.Dispose();
        }

        Run("sample", _ => { });
        Run("new_layer", h => { Commands.NewLayer(h); Commands.NewLayer(h); });
        Run("new_group", h => { Commands.NewGroup(h); Commands.NewLayer(h); });
        Run("new_group_collapsed", h => { Commands.NewGroup(h); ((GroupLayer)h.Document.ActiveLayer!).Expanded = false; Commands.NewLayer(h); });
        Run("duplicate", h => { Select(h, "Background", "Two"); Commands.DuplicateLayer(h); });
        Run("delete_one", h => Commands.DeleteLayers(h));
        Run("delete_two", h => { Select(h, "One", "Two"); Commands.DeleteLayers(h); });
        Run("delete_mask_when_editing", h => { h.Document.EditingMask = true; Commands.DeleteLayers(h); });
        Run("group_ungroup", h =>
        {
            Select(h, "One", "Two");
            Commands.GroupLayers(h);
            sb.Append(Step(h, "group_ungroup/grouped"));
            Commands.Ungroup(h);
        });
        Run("arrange_down", h => Commands.Arrange(h, -1));
        Run("arrange_bottom", h => Commands.Arrange(h, int.MinValue));
        Run("arrange_top", h => { Select(h, "One"); Commands.Arrange(h, int.MaxValue); });
        Run("arrange_background", h => { Select(h, "Background"); Commands.Arrange(h, 1); });
        Run("move_into_group", h =>
        {
            Commands.NewGroup(h);
            Layer group = h.Document.ActiveLayer!;
            ((GroupLayer)group).Expanded = false;
            Commands.MoveLayer(h, Find(h, "One"), group, 2);
            Commands.MoveLayer(h, Find(h, "Two"), Find(h, "One"), 1);
            Commands.MoveLayer(h, Find(h, "Background"), group, 0);
            Commands.MoveLayer(h, group, Find(h, "Two"), 0);
        });
        Run("move_below_background", h => Commands.MoveLayer(h, Find(h, "Two"), Find(h, "Background"), 1));
        Run("merge_down", h => Commands.MergeDown(h));
        Run("merge_down_twice", h => { Commands.MergeDown(h); Commands.MergeDown(h); });
        Run("merge_down_bottom", h => { Select(h, "Background"); Commands.MergeDown(h); });
        Run("merge_group", h => { Select(h, "One", "Two"); Commands.GroupLayers(h); h.Document.ActiveLayer!.Opacity = 0.5f; Commands.MergeDown(h); });
        Run("merge_visible", h => { Find(h, "One").Visible = false; Commands.MergeVisible(h); });
        Run("merge_visible_no_background", h => { Select(h, "Background"); Commands.LayerFromBackground(h); Commands.MergeVisible(h); });
        Run("stamp_visible", h => Commands.StampVisible(h));
        Run("flatten", h => Commands.Flatten(h));
        Run("background_from_layer", h => { h.Background = new SKColor(20, 40, 60); Select(h, "One"); Commands.BackgroundFromLayer(h); });
        Run("layer_from_background", h => { Select(h, "Background"); Commands.LayerFromBackground(h); });
        Run("link", h =>
        {
            Commands.ToggleLinkLayers(h);
            sb.Append(Step(h, "link/one_selected"));
            Select(h, "One", "Two");
            Commands.ToggleLinkLayers(h);
            sb.Append(Step(h, "link/linked"));
            Commands.NewLayer(h);
            Select(h, h.Document.ActiveLayer!.Name, "Two");
            Commands.ToggleLinkLayers(h);
            sb.Append(Step(h, "link/joined"));
            Select(h, "One");
            Commands.ToggleLinkLayers(h);
        });
        foreach (MaskMode mode in Enum.GetValues<MaskMode>())
        {
            Run($"add_mask/{mode}", h =>
            {
                Select(h, "One");
                h.Document.SetSelectionLive(Mask(1));
                Commands.AddMask(h, mode);
            });
        }
        Run("add_mask_background", h => { Select(h, "Background"); Commands.AddMask(h, MaskMode.RevealAll); });
        Run("add_mask_existing", h => Commands.AddMask(h, MaskMode.HideAll));
        Run("apply_mask", h => Commands.ApplyMask(h));
        Run("apply_mask_offset", h => { Select(h, "One"); h.Document.ActiveLayer!.Mask = Mask(1); Commands.ApplyMask(h); });
        Run("layer_via_copy", h => { Select(h, "One"); h.Document.SetSelectionLive(Mask(0)); Commands.LayerVia(h, false); });
        Run("layer_via_copy_all", h => Commands.LayerVia(h, false));
        Run("layer_via_cut", h => { h.Document.SetSelectionLive(Mask(1)); Commands.LayerVia(h, true); });
        Run("layer_via_cut_background", h => { Select(h, "Background"); h.Background = new SKColor(9, 99, 199); h.Document.SetSelectionLive(Mask(1)); Commands.LayerVia(h, true); });
        Run("layer_via_cut_locked", h => { h.Document.ActiveLayer!.LockPixels = true; h.Document.SetSelectionLive(Mask(1)); Commands.LayerVia(h, true); });
        Run("select_adjacent", h =>
        {
            Commands.SelectAdjacent(h, 1);
            sb.Append(Step(h, "select_adjacent/down"));
            Commands.SelectAdjacent(h, 1);
            Commands.SelectAdjacent(h, 1);
            sb.Append(Step(h, "select_adjacent/bottom"));
            Commands.SelectAdjacent(h, -1);
        });
        foreach (Commands.LayerAlignment alignment in Enum.GetValues<Commands.LayerAlignment>())
        {
            Run($"align/{alignment}", h => { Select(h, "One"); Commands.AlignLayers(h, alignment); });
            Run($"align_two/{alignment}", h =>
            {
                Commands.NewLayer(h);
                RasterLayer three = (RasterLayer)h.Document.ActiveLayer!;
                three.Surface = Surface(2, 5, 4);
                three.Offset = new SKPointI(9, 1);
                Select(h, "One", three.Name);
                Commands.AlignLayers(h, alignment);
            });
        }
        Run("align_selection", h => { Select(h, "One"); h.Document.SetSelectionLive(RectMask(3, 4, 9, 11)); Commands.AlignLayers(h, Commands.LayerAlignment.Right); });
        Run("toggle_mask", h => { Commands.ToggleMaskEnabled(h); sb.Append(Step(h, "toggle_mask/off")); Commands.ToggleMaskEnabled(h); });
        Run("edit_mask", h => { Commands.ToggleEditMask(h); sb.Append(Step(h, "edit_mask/on")); Commands.ToggleEditMask(h); });
        Run("clipping", h => { Commands.ToggleClipping(h); sb.Append(Step(h, "clipping/on")); Commands.ToggleClipping(h); });
        Run("lock_all", h => { Commands.ToggleLockAll(h); sb.Append(Step(h, "lock_all/on")); Commands.ToggleLockAll(h); });
        Run("hide_layers", h => { Select(h, "One", "Two"); Commands.HideLayers(h); sb.Append(Step(h, "hide_layers/hidden")); Select(h, "Background", "Two"); Commands.HideLayers(h); });
        Run("fill_layer", h => { h.Document.SetSelectionLive(Mask(1)); FillLayer f = Commands.FillOf(FillKind.SolidColor); f.Color = new SKColor(10, 200, 90); Commands.NewFillLayer(h, f); });
        Run("fill_layer_gradient", h => { FillLayer f = Commands.FillOf(FillKind.Gradient); f.Gradient = Part3.Gradient(GradientType.Radial, false, 0); Commands.NewFillLayer(h, f); });
        Run("adjustment_layer", h => Commands.NewAdjustmentLayer(h, AdjustmentKind.Levels, SKColors.Red, SKColors.Blue));
        Run("adjustment_layer_masked", h => { h.Document.SetSelectionLive(Mask(0)); Commands.NewAdjustmentLayer(h, AdjustmentKind.GradientMap, SKColors.Red, SKColors.Blue); });
        Run("smart_object", h => { Select(h, "One"); Commands.ConvertToSmartObject(h); });
        Run("smart_object_masked", h => Commands.ConvertToSmartObject(h));
        Run("smart_object_empty", h => { Commands.NewLayer(h); Commands.ConvertToSmartObject(h); });
        Run("rasterize_fill", h => { FillLayer f = Commands.FillOf(FillKind.SolidColor); f.Color = new SKColor(200, 30, 30, 200); Commands.NewFillLayer(h, f); h.Document.ActiveLayer!.FillOpacity = 0.6f; h.Document.ActiveLayer!.Style = new LayerStyle { Stroke = true }; Commands.Rasterize(h, false); });
        Run("rasterize_style", h => { Select(h, "One"); h.Document.ActiveLayer!.Style = new LayerStyle { Stroke = true, StrokeSize = 2 }; h.Document.ActiveLayer!.FillOpacity = 0.5f; Commands.Rasterize(h, true); });
        Run("style_paste_clear", h =>
        {
            Select(h, "One", "Two");
            Commands.PasteStyle(h, new LayerStyle { DropShadow = true });
            sb.Append(Step(h, "style_paste_clear/pasted"));
            Commands.ClearStyle(h);
        });
        Run("merge_down_adjustment", h => { Commands.NewAdjustmentLayer(h, AdjustmentKind.Invert, SKColors.Red, SKColors.Blue); Commands.NewLayer(h); Commands.MergeDown(h); });
        Run("delete_group_and_child", h =>
        {
            Select(h, "One", "Two");
            Commands.GroupLayers(h);
            string group = h.Document.ActiveLayer!.Name;
            Select(h, group, "Two");
            Commands.DeleteLayers(h);
            sb.Append($"## delete_group_and_child/ids\nselected ids left: {h.Document.SelectedLayerIds.Count}\n");
        });
        Run("remove_layer_in_group", h =>
        {
            Select(h, "One", "Two");
            Commands.GroupLayers(h);
            Select(h, "One");
            h.Document.RemoveLayer(Find(h, "One"));
            sb.Append(Step(h, "remove_layer_in_group/one"));
            Select(h, "Two");
            h.Document.RemoveLayer(Find(h, "Two"));
        });
        return sb.ToString();
    }

    public static string HistoryCases()
    {
        StringBuilder sb = new();
        Host h = Sample();
        PhotoDocument doc = h.Document;
        History history = doc.History;
        void Log(string label)
        {
            sb.Append(Step(h, label));
            sb.Append($"canUndo={Dump.B(history.CanUndo)} canRedo={Dump.B(history.CanRedo)} dirty={Dump.B(doc.IsDirty)} snapshots=[{string.Join(", ", history.Snapshots.Select(s => s.Name))}] source={history.Source?.Name ?? "-"} previous={history.Previous?.Name ?? "-"}\n");
        }

        Log("initialized");
        Commands.NewLayer(h);
        Find(h, "One").Opacity = 0.3f;
        h.Commit("Opacity");
        RasterLayer two = (RasterLayer)Find(h, "Two");
        LayerOps.EraseMasked(doc, two, Mask(1), 1);
        h.Commit("Erase");
        Log("three_steps");
        history.Undo();
        Log("undo");
        history.Undo();
        Log("undo_twice");
        history.Redo();
        Log("redo");
        // Edits after an undo replace the redo chain.
        Find(h, "Background").Visible = false;
        h.Commit("Hide");
        Log("push_after_undo");
        history.Undo();
        history.Undo();
        Log("before_snapshot");
        history.CreateSnapshot();
        history.CreateSnapshot("Mine");
        history.JumpTo(history.Entries.Count - 1);
        Log("jump_to_end");
        history.Source = history.Entries[2];
        history.Undo();
        history.Undo();
        history.Undo();
        Log("undo_past_start");
        history.Redo();
        Commands.NewGroup(h);
        Log("new_group_drops_source");
        history.RestoreSnapshot(history.Snapshots[1]);
        Log("restore_snapshot");
        history.DeleteSnapshot(history.Snapshots[0]);
        Log("delete_first_snapshot");
        history.RenameCurrent("Renamed");
        history.Undo();
        Log("rename_then_undo");
        history.DiscardRedo();
        Log("discard_redo");
        history.MaxStates = 5;
        for (int i = 0; i < 7; i++)
        {
            Find(h, "One").Opacity = i / 10f;
            h.Commit($"Step {i}");
        }
        Log("trimmed_to_max");
        history.Source = history.Entries[0];
        Find(h, "One").Opacity = 1;
        h.Commit("Drops oldest");
        Log("trim_drops_source");
        history.JumpTo(2);
        history.Purge();
        Log("purged");
        history.JumpTo(7);
        history.JumpTo(-1);
        Log("jump_out_of_range");
        doc.Dispose();
        return sb.ToString();
    }
}

static class Bench
{
    public static void Run()
    {
        foreach (int size in new[] { 512, 1920, 4000 })
        {
            int w = size, h = size * 9 / 16;
            PhotoDocument doc = new(w, h, 72, createBackground: false);
            doc.Root.Add(Raster("Base", 0, w, h));
            RasterLayer two = Raster("Two", 1, w, h);
            two.Opacity = 0.7f;
            doc.Root.Add(two);
            RasterLayer three = Raster("Three", 2, w, h);
            three.BlendMode = LayerBlendMode.Multiply;
            doc.Root.Add(three);
            RasterLayer four = Raster("Four", 1, w, h);
            four.BlendMode = LayerBlendMode.LinearBurn;
            four.Mask = Mask(0, w, h);
            doc.Root.Add(four);
            using (SKBitmap warm = Compositor.Flatten(doc)) { }
            Stopwatch sw = Stopwatch.StartNew();
            const int runs = 5;
            for (int i = 0; i < runs; i++)
            {
                using SKBitmap flat = Compositor.Flatten(doc);
            }
            Console.WriteLine($"{w}x{h}: {sw.Elapsed.TotalMilliseconds / runs:F1} ms per flatten (4 layers: Normal, 70% Normal, Multiply, Linear Burn with a mask)");
            doc.Dispose();
        }
        // Image menu transforms of a 1920 x 1080 document with one pixel layer and a layer mask.
        foreach ((string name, Action<PhotoDocument> transform) in new (string, Action<PhotoDocument>)[]
                 {
                     ("rotate 30 degrees", d => DocumentTransforms.Rotate(d, 30, SKColors.White)),
                     ("resize to half, bicubic", d => DocumentTransforms.ResizeImage(d, 960, 540, ResampleMethod.Bicubic)),
                     ("flip horizontally", d => DocumentTransforms.Flip(d, true)),
                 })
        {
            double total = 0;
            const int runs = 3;
            for (int i = 0; i <= runs; i++)
            {
                using PhotoDocument doc = new(1920, 1080, 72, createBackground: false);
                RasterLayer layer = Raster("Base", 0, 1920, 1080);
                layer.Mask = Mask(0, 1920, 1080);
                doc.Root.Add(layer);
                Stopwatch sw = Stopwatch.StartNew();
                transform(doc);
                if (i > 0) total += sw.Elapsed.TotalMilliseconds;
            }
            Console.WriteLine($"1920x1080 {name}: {total / runs:F1} ms");
        }
    }
}
