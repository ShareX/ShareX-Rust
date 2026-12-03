// The layer commands of legacy/ShareX.PhotoEditor/UI/Commands/EditorCommands.Layer.cs, with the window taken out:
// Commit pushes a history state and ShowMessage records the message. The bodies are copied from the C# file so the
// harness runs the same core calls; keep them in step with it.
using ShareX.PhotoEditor.Core;
using ShareX.PhotoEditor.Imaging;
using ShareX.PhotoEditor.Localization;
using SkiaSharp;

sealed class Host(PhotoDocument doc)
{
    public PhotoDocument Document { get; } = doc;
    public string? Message { get; private set; }
    public SKColor Background { get; set; } = SKColors.White;
    public void Commit(string name) => Document.History.Push(name);
    public void ShowMessage(string message) => Message = message;
}

enum MaskMode { RevealAll, HideAll, RevealSelection, HideSelection, FromTransparency }

static class Commands
{
    public static void NewLayer(Host w)
    {
        PhotoDocument doc = w.Document;
        RasterLayer layer = new(string.Format(Strings.EditorCommands_LayerNumber, doc.AllLayers.Count(l => l is RasterLayer) + 1), PixelSurface.CreateColor(doc.Width, doc.Height));
        doc.AddLayer(layer);
        w.Commit(Strings.EditorCommands_NewLayer);
    }

    public static void ToggleLinkLayers(Host w)
    {
        PhotoDocument doc = w.Document;
        List<Layer> layers = doc.SelectedLayers.Where(l => !l.IsBackground).ToList();
        bool anyLinked = layers.Any(l => l.LinkId != 0);
        bool sameLink = layers.Count > 0 && layers.All(l => l.LinkId != 0) && layers.Select(l => l.LinkId).Distinct().Count() == 1;
        if (layers.Count < 2 && !anyLinked)
        {
            w.ShowMessage(Strings.EditorCommands_SelectLayersToLink);
            return;
        }
        if (sameLink || layers.Count < 2)
        {
            HashSet<int> unlink = layers.Where(l => l.LinkId != 0).Select(l => l.LinkId).ToHashSet();
            foreach (Layer layer in doc.AllLayers.Where(l => unlink.Contains(l.LinkId))) layer.LinkId = 0;
            w.Commit(Strings.EditorCommands_UnlinkLayers);
            return;
        }
        HashSet<int> merged = layers.Where(l => l.LinkId != 0).Select(l => l.LinkId).ToHashSet();
        int id = doc.AllLayers.Select(l => l.LinkId).DefaultIfEmpty(0).Max() + 1;
        foreach (Layer layer in doc.AllLayers.Where(l => merged.Contains(l.LinkId)).Concat(layers)) layer.LinkId = id;
        w.Commit(Strings.EditorCommands_LinkLayers);
    }

    public static void NewGroup(Host w)
    {
        PhotoDocument doc = w.Document;
        doc.AddLayer(new GroupLayer(string.Format(Strings.EditorCommands_GroupNumber, doc.AllLayers.Count(l => l is GroupLayer) + 1)));
        w.Commit(Strings.EditorCommands_NewGroup);
    }

    public static void LayerVia(Host w, bool cut)
    {
        PhotoDocument doc = w.Document;
        if (doc.ActiveLayer is not RasterLayer raster)
        {
            DuplicateLayer(w);
            return;
        }
        SKRectI bounds = doc.SelectionBounds;
        SKBitmap pixels = doc.Selection != null
            ? ImageOps.ExtractMasked(raster.Surface.Bitmap, raster.Offset, doc.Selection, bounds)
            : ImageOps.Crop(raster.Surface.Bitmap, SKRectI.Create(bounds.Left - raster.Offset.X, bounds.Top - raster.Offset.Y, bounds.Width, bounds.Height));
        if (cut)
        {
            if (!raster.CanEditPixels)
            {
                pixels.Dispose();
                w.ShowMessage(Strings.EditorCommands_CannotCutLockedLayer);
                return;
            }
            if (raster.LockTransparency)
            {
                uint background = ColorMath.FromColor(w.Background);
                LayerOps.CompositeMasked(doc, raster, (_, _) => background, null, 1, LayerBlendMode.Normal);
            }
            else
            {
                LayerOps.EraseMasked(doc, raster, null, 1);
            }
        }
        RasterLayer layer = new(string.Format(Strings.EditorCommands_LayerNumber, doc.AllLayers.Count(l => l is RasterLayer) + 1), new PixelSurface(pixels), new SKPointI(bounds.Left, bounds.Top));
        doc.AddLayer(layer, raster);
        doc.SetSelectionLive(null);
        w.Commit(cut ? Strings.EditorCommands_LayerViaCut : Strings.EditorCommands_LayerViaCopy);
    }

    public static void GroupLayers(Host w)
    {
        PhotoDocument doc = w.Document;
        List<Layer> layers = doc.SelectedLayers.Where(l => !l.IsBackground).ToList();
        if (layers.Count == 0) return;
        GroupLayer parent = layers[0].Parent ?? doc.Root;
        int index = layers.Where(l => l.Parent == parent).Max(l => parent.Children.IndexOf(l));
        GroupLayer group = new(string.Format(Strings.EditorCommands_GroupNumber, doc.AllLayers.Count(l => l is GroupLayer) + 1));
        parent.Add(group, index + 1);
        foreach (Layer layer in layers.OrderBy(l => doc.AllLayers.ToList().IndexOf(l))) group.Add(layer);
        doc.ActiveLayer = group;
        doc.SelectedLayerIds.Clear();
        doc.SelectedLayerIds.Add(group.Id);
        w.Commit(Strings.EditorCommands_GroupLayers);
    }

    public static void Ungroup(Host w)
    {
        PhotoDocument doc = w.Document;
        if (doc.ActiveLayer is not GroupLayer group) return;
        GroupLayer parent = group.Parent ?? doc.Root;
        int index = parent.Children.IndexOf(group);
        foreach (Layer child in group.Children.ToList()) parent.Add(child, index++);
        parent.Remove(group);
        doc.ActiveLayer = parent.Children.ElementAtOrDefault(Math.Max(0, index - 1));
        w.Commit(Strings.EditorCommands_UngroupLayers);
    }

    public static void DuplicateLayer(Host w)
    {
        PhotoDocument doc = w.Document;
        foreach (Layer layer in doc.SelectedLayers.ToList())
        {
            Layer copy = layer.Duplicate();
            copy.Name = string.Format(Strings.LayerNames_Copy, layer.Name);
            copy.IsBackground = false;
            copy.LockPosition = false;
            if (layer.IsBackground) copy.LockTransparency = false;
            doc.AddLayer(copy, layer);
        }
        w.Commit(Strings.EditorCommands_DuplicateLayer);
    }

    public static void DeleteLayers(Host w)
    {
        PhotoDocument doc = w.Document;
        List<Layer> layers = doc.SelectedLayers.ToList();
        if (layers.Count == 0) return;
        if (doc.EditingMask && doc.ActiveLayer?.Mask != null)
        {
            DeleteMask(w);
            return;
        }
        foreach (Layer layer in layers) doc.RemoveLayer(layer);
        w.Commit(layers.Count > 1 ? Strings.EditorCommands_DeleteLayers : Strings.EditorCommands_DeleteLayer);
    }

    public static void AddMask(Host w, MaskMode mode)
    {
        PhotoDocument doc = w.Document;
        Layer? layer = doc.ActiveLayer;
        if (layer == null) return;
        if (layer.IsBackground)
        {
            w.ShowMessage(Strings.EditorCommands_BackgroundCannotHaveMask);
            return;
        }
        if (layer.Mask != null && mode is MaskMode.RevealAll or MaskMode.HideAll)
        {
            doc.EditingMask = true;
            return;
        }
        PixelSurface mask;
        switch (mode)
        {
            case MaskMode.HideAll:
                mask = PixelSurface.CreateMask(doc.Width, doc.Height, 0);
                break;
            case MaskMode.RevealSelection when doc.Selection != null:
                mask = doc.Selection.Clone();
                break;
            case MaskMode.HideSelection when doc.Selection != null:
                mask = doc.Selection.Clone();
                MaskOps.Invert(mask);
                break;
            case MaskMode.FromTransparency when layer is RasterLayer raster:
                {
                    using SKBitmap full = Compositor.RenderLayer(doc, raster, false);
                    mask = ImageOps.ToMask(full, true);
                    break;
                }
            default:
                mask = PixelSurface.CreateMask(doc.Width, doc.Height, 255);
                break;
        }
        layer.Mask = mask;
        layer.MaskEnabled = true;
        doc.EditingMask = true;
        if (mode is MaskMode.RevealSelection or MaskMode.HideSelection) doc.SetSelectionLive(null);
        w.Commit(Strings.EditorCommands_AddLayerMask);
    }

    public static void DeleteMask(Host w)
    {
        Layer layer = w.Document.ActiveLayer!;
        layer.Mask = null;
        w.Document.EditingMask = false;
        w.Commit(Strings.EditorCommands_DeleteLayerMask);
    }

    public static unsafe void ApplyMask(Host w)
    {
        PhotoDocument doc = w.Document;
        if (doc.ActiveLayer is not RasterLayer { Mask: not null } raster) return;
        raster.EnsureCovers(doc.Bounds);
        PixelSurface surface = raster.GetWritableSurface();
        uint* p = (uint*)surface.Bitmap.GetPixels();
        int stride = surface.RowBytes / 4;
        for (int y = 0; y < surface.Height; y++)
        {
            for (int x = 0; x < surface.Width; x++)
            {
                int dx = x + raster.Offset.X, dy = y + raster.Offset.Y;
                int coverage = dx >= 0 && dy >= 0 && dx < doc.Width && dy < doc.Height ? MaskOps.Get(raster.Mask!, dx, dy) : 255;
                if (coverage < 255) p[y * stride + x] = ImageOps.ScalePixel(p[y * stride + x], coverage);
            }
        }
        raster.Mask = null;
        doc.EditingMask = false;
        w.Commit(Strings.EditorCommands_ApplyLayerMask);
    }

    private static void ReplaceLayer(PhotoDocument doc, Layer old, Layer replacement)
    {
        GroupLayer parent = old.Parent ?? doc.Root;
        int index = parent.Children.IndexOf(old);
        parent.Remove(old);
        parent.Add(replacement, index);
        doc.ActiveLayer = replacement;
        doc.SelectedLayerIds.Clear();
        doc.SelectedLayerIds.Add(replacement.Id);
    }

    public static void Arrange(Host w, int delta)
    {
        PhotoDocument doc = w.Document;
        Layer layer = doc.ActiveLayer!;
        GroupLayer parent = layer.Parent ?? doc.Root;
        int index = parent.Children.IndexOf(layer);
        int minimum = parent == doc.Root && parent.Children.FirstOrDefault()?.IsBackground == true && !layer.IsBackground ? 1 : 0;
        if (layer.IsBackground) return;
        int target = delta == int.MaxValue ? parent.Children.Count - 1 : delta == int.MinValue ? minimum : Math.Clamp(index + delta, minimum, parent.Children.Count - 1);
        if (target == index) return;
        parent.Children.RemoveAt(index);
        parent.Children.Insert(target, layer);
        w.Commit(Strings.EditorCommands_ArrangeLayer);
    }

    public static void MoveLayer(Host w, Layer layer, Layer target, int position)
    {
        PhotoDocument doc = w.Document;
        if (layer == target || PhotoDocument.IsDescendant(target, layer) || layer.IsBackground) return;
        if (position == 2 && target is GroupLayer group)
        {
            group.Add(layer);
            group.Expanded = true;
        }
        else
        {
            if (target.IsBackground && position == 1) return;
            GroupLayer parent = target.Parent ?? doc.Root;
            layer.Parent?.Remove(layer);
            int index = parent.Children.IndexOf(target);
            parent.Add(layer, position == 0 ? index + 1 : index);
        }
        doc.ActiveLayer = layer;
        w.Commit(Strings.EditorCommands_MoveLayer);
    }

    public enum LayerAlignment { Left, HorizontalCenter, Right, Top, VerticalCenter, Bottom }

    public static void AlignLayers(Host w, LayerAlignment alignment)
    {
        PhotoDocument doc = w.Document;
        List<Layer> layers = doc.SelectedLayers.Where(l => l.CanMove && !l.IsBackground).ToList();
        if (layers.Count == 0) return;
        static SKRect Bounds(Layer l) => l is RasterLayer r ? r.GetOpaqueBounds() : l.GetContentBounds();
        SKRect reference;
        if (doc.Selection != null) reference = doc.SelectionBounds;
        else if (layers.Count > 1) reference = layers.Select(Bounds).Aggregate(SKRect.Union);
        else reference = doc.Bounds;
        foreach (Layer layer in layers)
        {
            SKRect b = Bounds(layer);
            if (b.IsEmpty) continue;
            float dx = alignment switch
            {
                LayerAlignment.Left => reference.Left - b.Left,
                LayerAlignment.HorizontalCenter => reference.MidX - b.MidX,
                LayerAlignment.Right => reference.Right - b.Right,
                _ => 0
            };
            float dy = alignment switch
            {
                LayerAlignment.Top => reference.Top - b.Top,
                LayerAlignment.VerticalCenter => reference.MidY - b.MidY,
                LayerAlignment.Bottom => reference.Bottom - b.Bottom,
                _ => 0
            };
            layer.Translate(dx, dy);
        }
        w.Commit(Strings.EditorCommands_Align);
    }

    private static RasterLayer MergeLayers(PhotoDocument doc, IReadOnlyList<Layer> layers, string name)
    {
        using SKBitmap merged = Compositor.RenderLayers(doc, layers);
        return new RasterLayer(name, PixelSurface.FromBitmap(merged));
    }

    public static void MergeDown(Host w)
    {
        PhotoDocument doc = w.Document;
        Layer top = doc.ActiveLayer!;
        GroupLayer parent = top.Parent ?? doc.Root;
        int index = parent.Children.IndexOf(top);
        if (top is GroupLayer)
        {
            Layer flattened = MergeLayers(doc, [top], top.Name);
            ReplaceLayer(doc, top, flattened);
            w.Commit(Strings.EditorCommands_MergeGroup);
            return;
        }
        if (index <= 0)
        {
            w.ShowMessage(Strings.EditorCommands_CannotMergeDownNoLayerBelow);
            return;
        }
        Layer below = parent.Children[index - 1];
        if (below is AdjustmentLayer)
        {
            w.ShowMessage(Strings.EditorCommands_CannotMergeDownNotPixelLayer);
            return;
        }
        LayerBlendMode belowMode = below.BlendMode;
        float belowOpacity = below.Opacity;
        below.BlendMode = LayerBlendMode.Normal;
        below.Opacity = 1;
        RasterLayer merged = MergeLayers(doc, [below, top], below.Name);
        below.BlendMode = belowMode;
        below.Opacity = belowOpacity;
        merged.BlendMode = belowMode == LayerBlendMode.PassThrough ? LayerBlendMode.Normal : belowMode;
        merged.Opacity = belowOpacity;
        merged.IsBackground = below.IsBackground;
        merged.LockPosition = below.IsBackground;
        merged.LockTransparency = below.IsBackground;
        parent.Remove(top);
        ReplaceLayer(doc, below, merged);
        w.Commit(Strings.EditorCommands_MergeDown);
    }

    public static void MergeVisible(Host w)
    {
        PhotoDocument doc = w.Document;
        List<Layer> visible = doc.Root.Children.Where(l => l.Visible).ToList();
        if (visible.Count < 2) return;
        RasterLayer merged = MergeLayers(doc, visible, visible.FirstOrDefault(l => l.IsBackground)?.Name ?? Strings.EditorCommands_Merged);
        merged.IsBackground = visible.Any(l => l.IsBackground);
        merged.LockPosition = merged.LockTransparency = merged.IsBackground;
        int index = doc.Root.Children.IndexOf(visible[0]);
        foreach (Layer layer in visible) doc.Root.Remove(layer);
        doc.Root.Add(merged, Math.Max(0, index));
        doc.ActiveLayer = merged;
        w.Commit(Strings.EditorCommands_MergeVisible);
    }

    public static void StampVisible(Host w)
    {
        PhotoDocument doc = w.Document;
        using SKBitmap flat = Compositor.Flatten(doc);
        RasterLayer layer = new(string.Format(Strings.EditorCommands_LayerNumber, doc.AllLayers.Count() + 1), PixelSurface.FromBitmap(flat));
        doc.Root.Add(layer);
        doc.ActiveLayer = layer;
        w.Commit(Strings.EditorCommands_StampVisible);
    }

    public static void Flatten(Host w)
    {
        PhotoDocument doc = w.Document;
        using SKBitmap flat = Compositor.Flatten(doc);
        using SKBitmap opaque = ImageIO.FlattenOnto(flat, SKColors.White);
        RasterLayer background = new(Strings.LayerNames_Background, PixelSurface.FromBitmap(opaque)) { IsBackground = true, LockPosition = true, LockTransparency = true };
        GroupLayer root = new("Root") { BlendMode = LayerBlendMode.Normal };
        root.Add(background);
        doc.ReplaceRoot(root);
        doc.EditingMask = false;
        w.Commit(Strings.EditorCommands_FlattenImage);
    }

    public static void BackgroundFromLayer(Host w)
    {
        PhotoDocument doc = w.Document;
        if (doc.ActiveLayer is not RasterLayer layer) return;
        foreach (RasterLayer other in doc.AllLayers.OfType<RasterLayer>().Where(l => l.IsBackground)) LayerOps.UnlockBackground(other);
        using SKBitmap rendered = Compositor.RenderLayer(doc, layer);
        using SKBitmap opaque = ImageIO.FlattenOnto(rendered, w.Background);
        RasterLayer background = new(Strings.LayerNames_Background, PixelSurface.FromBitmap(opaque)) { IsBackground = true, LockPosition = true, LockTransparency = true };
        doc.RemoveLayer(layer);
        doc.Root.Add(background, 0);
        doc.ActiveLayer = background;
        w.Commit(Strings.EditorCommands_BackgroundFromLayer);
    }

    public static void LayerFromBackground(Host w)
    {
        if (w.Document.ActiveLayer is RasterLayer r) { LayerOps.UnlockBackground(r); w.Commit(Strings.EditorCommands_LayerFromBackground); }
    }

    // NewFillLayerAsync after its picker, NewAdjustmentLayer, ConvertToSmartObject, Rasterize and the style commands.
    public static void NewFillLayer(Host w, FillLayer layer)
    {
        PhotoDocument doc = w.Document;
        if (doc.Selection != null) layer.Mask = doc.Selection.Clone();
        doc.AddLayer(layer);
        w.Commit(Strings.EditorCommands_NewFillLayer);
    }

    public static FillLayer FillOf(FillKind kind) => new(kind switch { FillKind.Gradient => Strings.EditorCommands_GradientFill, FillKind.Pattern => Strings.EditorCommands_PatternFill, _ => Strings.EditorCommands_ColorFill }) { FillKind = kind };

    public static void NewAdjustmentLayer(Host w, AdjustmentKind kind, SKColor foreground, SKColor background)
    {
        PhotoDocument doc = w.Document;
        AdjustmentSettings settings = new(kind);
        if (kind == AdjustmentKind.GradientMap) settings.Gradient = GradientDefinition.CreateDefault(foreground, background);
        AdjustmentLayer layer = new(AdjustmentSettings.GetName(kind) + " 1", settings);
        if (doc.Selection != null) layer.Mask = doc.Selection.Clone();
        else layer.Mask = PixelSurface.CreateMask(doc.Width, doc.Height, 255);
        doc.AddLayer(layer);
        w.Commit(string.Format(Strings.EditorCommands_NewAdjustmentLayerHistory, AdjustmentSettings.GetName(kind)));
    }

    public static void ConvertToSmartObject(Host w)
    {
        PhotoDocument doc = w.Document;
        Layer layer = doc.ActiveLayer!;
        if (layer is SmartObjectLayer) return;
        using SKBitmap rendered = Compositor.RenderLayer(doc, layer, false);
        SKRectI bounds = ImageOps.GetOpaqueBounds(rendered);
        if (bounds.IsEmpty)
        {
            w.ShowMessage(Strings.EditorCommands_CannotConvertEmptyToSmartObject);
            return;
        }
        SmartObjectLayer smart = new(layer.Name, new PixelSurface(ImageOps.Crop(rendered, bounds)))
        {
            Transform = SKMatrix.CreateTranslation(bounds.Left, bounds.Top),
            Opacity = layer.Opacity,
            BlendMode = layer.BlendMode == LayerBlendMode.PassThrough ? LayerBlendMode.Normal : layer.BlendMode,
            Mask = layer.Mask,
            Visible = layer.Visible,
            IsClipped = layer.IsClipped
        };
        ReplaceLayer(doc, layer, smart);
        w.Commit(Strings.EditorCommands_ConvertToSmartObject);
    }

    public static void Rasterize(Host w, bool includeStyle)
    {
        PhotoDocument doc = w.Document;
        Layer layer = doc.ActiveLayer!;
        if (layer is GroupLayer or AdjustmentLayer) return;
        LayerStyle? style = layer.Style;
        float fill = layer.FillOpacity;
        if (!includeStyle) layer.Style = null;
        layer.FillOpacity = includeStyle ? fill : 1;
        using SKBitmap rendered = Compositor.RenderLayer(doc, layer, false);
        layer.Style = style;
        layer.FillOpacity = fill;
        RasterLayer raster = new(layer.Name, PixelSurface.FromBitmap(rendered))
        {
            Opacity = layer.Opacity,
            FillOpacity = includeStyle ? 1 : fill,
            BlendMode = layer.BlendMode,
            Mask = layer.Mask,
            MaskEnabled = layer.MaskEnabled,
            IsClipped = layer.IsClipped,
            Visible = layer.Visible,
            Style = includeStyle ? null : style
        };
        ReplaceLayer(doc, layer, raster);
        w.Commit(includeStyle ? Strings.EditorCommands_RasterizeLayerStyle : Strings.EditorCommands_RasterizeLayer);
    }

    public static void PasteStyle(Host w, LayerStyle? copied) { foreach (Layer l in w.Document.SelectedLayers) l.Style = copied?.Clone(); w.Commit(Strings.EditorCommands_PasteLayerStyle); }

    public static void ClearStyle(Host w) { w.Document.ActiveLayer!.Style = null; w.Commit(Strings.EditorCommands_ClearLayerStyle); }

    // The one-line commands of RegisterLayer.
    public static void ToggleMaskEnabled(Host w) { Layer l = w.Document.ActiveLayer!; l.MaskEnabled = !l.MaskEnabled; w.Commit(l.MaskEnabled ? Strings.EditorCommands_EnableLayerMask : Strings.EditorCommands_DisableLayerMask); }

    public static void ToggleEditMask(Host w) => w.Document.EditingMask = !w.Document.EditingMask;

    public static void ToggleClipping(Host w) { Layer l = w.Document.ActiveLayer!; l.IsClipped = !l.IsClipped; w.Commit(l.IsClipped ? Strings.EditorCommands_CreateClippingMask : Strings.EditorCommands_ReleaseClippingMask); }

    public static void ToggleLockAll(Host w) { Layer l = w.Document.ActiveLayer!; l.LockAll = !l.LockAll; w.Commit(Strings.EditorCommands_LockLayer); }

    public static void HideLayers(Host w) { foreach (Layer l in w.Document.SelectedLayers) l.Visible = !l.Visible; w.Commit(Strings.EditorCommands_HideLayers); }

    public static void SelectAdjacent(Host w, int delta)
    {
        PhotoDocument doc = w.Document;
        List<Layer> list = doc.GetLayerListTopDown().Select(x => x.Layer).ToList();
        int index = list.IndexOf(doc.ActiveLayer!);
        Layer next = list[Math.Clamp(index + delta, 0, list.Count - 1)];
        doc.ActiveLayer = next;
        doc.SelectedLayerIds.Clear();
        doc.SelectedLayerIds.Add(next.Id);
        doc.EditingMask = false;
    }
}
