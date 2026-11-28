using System.Text.Json.Nodes;
using ShareX.PixelEditor.Core;
using SkiaSharp;
using static PixelEditorRef.Golden;

namespace PixelEditorRef;

/// <summary>PE-04 part 1: colours, buffers, the compositor, palettes, selections, the sprite and its history.</summary>
public static class DocumentScenarios
{
    // ------------------------------------------------------------------ colours

    public static Golden ArgbChecks()
    {
        Golden g = new("argb");
        Rng rng = new(1);
        int[] opacities = [0, 1, 64, 127, 128, 200, 254, 255];

        JsonArray over = [];
        for (int i = 0; i < 800; i++)
        {
            uint dst = rng.Color(), src = rng.Color();
            int opacity = i % 3 == 0 ? rng.Int(256) : opacities[rng.Int(opacities.Length)];
            over.Add(Hex(Argb.Over(dst, src, opacity)));
        }
        g.Add("over", over);

        List<uint> colors = [0, 0xFF000000, 0xFFFFFFFF, 0x80FF0000, 0x01ABCDEF, 0xFE123456, 0x00FFFFFF, 0xFF808080];
        for (int i = 0; i < 200; i++) colors.Add(rng.Color());
        g.Add("premultiply", Colors(colors.Select(Argb.Premultiply)));
        g.Add("luma", Ints(colors.Select(Argb.Luma)));
        g.Add("to_hex", new JsonArray([.. colors.Select(c => (JsonNode)Argb.ToHex(c))]));
        g.Add("to_hsv", new JsonArray([.. colors.Select(c => { (float h, float s, float v) = Argb.ToHsv(c); return (JsonNode)$"{F(h)} {F(s)} {F(v)}"; })]));
        g.Add("to_hsl", new JsonArray([.. colors.Select(c => { (float h, float s, float l) = Argb.ToHsl(c); return (JsonNode)$"{F(h)} {F(s)} {F(l)}"; })]));

        JsonArray distance = [];
        for (int i = 0; i < 300; i++) distance.Add(Argb.Distance(rng.Color(), rng.Color()));
        g.Add("distance", distance);

        float[] ts = [-0.5f, 0f, 0.25f, 0.5f, 1f / 3f, 1f, 1.5f];
        JsonArray lerp = [];
        for (int i = 0; i < 400; i++)
        {
            uint a = rng.Color(), b = rng.Color();
            float t = i % 2 == 0 ? ts[rng.Int(ts.Length)] : rng.Unit();
            lerp.Add(Hex(Argb.Lerp(a, b, t)));
        }
        g.Add("lerp", lerp);

        JsonArray fromHsv = [], fromHsl = [];
        for (int i = 0; i < 400; i++)
        {
            float h = rng.Int(14401) / 10f - 720f, s = rng.Int(1401) / 1000f - 0.2f, v = rng.Int(1401) / 1000f - 0.2f;
            int a = rng.Int(300) - 20;
            fromHsv.Add(Hex(Argb.FromHsv(h, s, v, a)));
            fromHsl.Add(Hex(Argb.FromHsl(h, s, v, a)));
        }
        g.Add("from_hsv", fromHsv);
        g.Add("from_hsl", fromHsl);

        // Round trips through HSV and HSL, which is how the colour panel uses them.
        g.Add("hsv_round_trip", Colors(colors.Select(c => { (float h, float s, float v) = Argb.ToHsv(c); return Argb.FromHsv(h, s, v, Argb.A(c)); })));
        g.Add("hsl_round_trip", Colors(colors.Select(c => { (float h, float s, float l) = Argb.ToHsl(c); return Argb.FromHsl(h, s, l, Argb.A(c)); })));

        JsonArray make = [];
        for (int i = 0; i < 100; i++) make.Add(Hex(Argb.Make(rng.Int(400) - 70, rng.Int(400) - 70, rng.Int(400) - 70, rng.Int(400) - 70)));
        g.Add("make", make);
        JsonArray withAlpha = [];
        for (int i = 0; i < 50; i++) withAlpha.Add(Hex(Argb.WithAlpha(rng.Color(), rng.Int(400) - 70)));
        g.Add("with_alpha", withAlpha);

        string[] hexes = ["", "   ", "#fff", "fff", "#FFF", "#123456", "123456", " #abcdef ", "#12345678", "1234567", "#12", "#ggg", "#1234567g", "0x123456", "##123456", "  12 34 56  ", "#  123456", "#123456  ", "abc", "ABCDEF80"];
        g.Add("try_parse_hex", new JsonArray([.. hexes.Select(h => (JsonNode?)(Argb.TryParseHex(h, out uint c) ? Hex(c) : null))]));
        return g;
    }

    // ------------------------------------------------------------------ buffers

    public static Golden BufferChecks()
    {
        Golden g = new("buffer");
        Rng rng = new(2);
        PixelBuffer b = rng.Buffer(13, 9);
        g.Add("source", Buffer(b));

        SKRectI[] rects = [new(0, 0, 13, 9), new(2, 3, 7, 8), new(-3, -2, 4, 5), new(10, 6, 16, 12), new(20, 20, 25, 23), new(5, 5, 5, 9), new(5, 5, 3, 9)];
        g.Add("clip", new JsonArray([.. rects.Select(r => Rect(b.Clip(r)))]));
        g.Add("crop", new JsonArray([.. rects.Where(r => r.Width > 0 && r.Height > 0).Select(r => (JsonNode)Buffer(b.Crop(r)))]));

        (int X, int Y)[] offsets = [(0, 0), (-3, -2), (5, 4), (12, 8), (-13, 0), (2, -9)];
        JsonArray blit = [];
        foreach ((int x, int y) in offsets)
        {
            foreach (bool blend in new[] { false, true })
            {
                foreach (int opacity in new[] { 255, 128 })
                {
                    PixelBuffer dst = new Rng((uint)(100 + x * 7 + y)).Buffer(11, 7);
                    dst.Blit(b, x, y, blend, opacity);
                    blit.Add(Buffer(dst));
                }
            }
        }
        g.Add("blit", blit);

        (int W, int H)[] sizes = [(26, 18), (5, 4), (13, 9), (1, 1), (40, 3), (7, 30)];
        g.Add("scale_nearest", new JsonArray([.. sizes.Select(s => (JsonNode)Buffer(b.ScaleNearest(s.W, s.H)))]));
        g.Add("flip_horizontal", Buffer(b.FlipHorizontal()));
        g.Add("flip_vertical", Buffer(b.FlipVertical()));
        g.Add("rotate", new JsonArray([.. Enumerable.Range(-1, 7).Select(t => (JsonNode)Buffer(b.Rotate90(t)))]));

        PixelBuffer sparse = new(10, 8);
        sparse[3, 2] = 0xFF00FF00;
        sparse[7, 5] = 0x10FFFFFF;
        sparse[4, 6] = 0x00FFFFFF;
        g.Add("content_bounds", new JsonArray(Rect(sparse.ContentBounds()), Rect(new PixelBuffer(4, 4).ContentBounds()), Rect(b.ContentBounds())));
        g.Add("is_empty", new JsonArray(sparse.IsEmpty, new PixelBuffer(3, 3).IsEmpty));

        PixelBuffer copy = new(13, 9);
        copy.CopyFrom(b, new SKRectI(-2, 3, 6, 20));
        g.Add("copy_from", Buffer(copy));
        g.Add("new_clamps", Buffer(new PixelBuffer(0, -4)));
        return g;
    }

    // ------------------------------------------------------------------ compositor

    public static Golden CompositorChecks()
    {
        Golden g = new("compositor");
        Rng rng = new(3);
        JsonObject blendColor = [];
        foreach (BlendMode mode in Enum.GetValues<BlendMode>())
        {
            JsonArray results = [];
            for (int i = 0; i < 150; i++) results.Add(Hex(Compositor.BlendColor(rng.Color(), rng.Color(), mode)));
            blendColor[mode.ToString()] = results;
        }
        g.Add("blend_color", blendColor);

        PixelBuffer src = rng.Buffer(10, 10);
        PixelBuffer dstBase = rng.Buffer(10, 10);
        JsonObject blendBuffer = [];
        foreach (BlendMode mode in Enum.GetValues<BlendMode>())
        {
            JsonArray results = [];
            foreach (int opacity in new[] { 255, 100 })
            {
                foreach (SKRectI area in new[] { new SKRectI(0, 0, 10, 10), new SKRectI(3, 2, 8, 9) })
                {
                    PixelBuffer dst = dstBase.Clone();
                    Compositor.BlendBuffer(dst, src, area, opacity, mode);
                    results.Add(Buffer(dst));
                }
            }
            blendBuffer[mode.ToString()] = results;
        }
        g.Add("blend_buffer", blendBuffer);

        Sprite sprite = CompositeSprite(rng);
        JsonArray flat = [];
        for (int f = 0; f < 3; f++)
        {
            flat.Add(Buffer(Compositor.Flatten(sprite, f)));
            flat.Add(Buffer(Compositor.Flatten(sprite, f, true)));
            flat.Add(Buffer(Compositor.Flatten(sprite, f, false, l => l.Name != "E")));
        }
        g.Add("flatten", flat);

        PixelBuffer target = rng.Buffer(16, 12);
        Compositor.Compose(sprite, 0, target, new SKRectI(-2, 3, 9, 30));
        g.Add("compose_area", Buffer(target));
        PixelBuffer outside = rng.Buffer(16, 12);
        Compositor.Compose(sprite, 7, outside, new SKRectI(4, 4, 8, 8));
        g.Add("compose_missing_frame", Buffer(outside));
        return g;
    }

    /// <summary>
    /// 16x12, three frames: A (normal), group G (opacity 180, Multiply) holding B (Screen, opacity 200) and a hidden C,
    /// reference layer D, group H holding E (Overlay). B's cel in frame 0 has opacity 150; frame 2 has no cel in A.
    /// </summary>
    public static Sprite CompositeSprite(Rng rng)
    {
        Sprite sprite = new(16, 12);
        GroupLayer root = new();
        PixelLayer Pixel(string name, BlendMode blend = BlendMode.Normal, int opacity = 255)
        {
            PixelLayer layer = new() { Name = name, Blend = blend, Opacity = opacity };
            for (int f = 0; f < 3; f++) layer.Cels.Add(new Cel(new CelImage(rng.Buffer(16, 12))));
            return layer;
        }
        void Put(GroupLayer parent, Layer layer)
        {
            layer.Parent = parent;
            parent.Children.Add(layer);
        }
        PixelLayer a = Pixel("A");
        a.Cels[2] = null;
        Put(root, a);
        GroupLayer group = new() { Name = "G", Opacity = 180, Blend = BlendMode.Multiply };
        PixelLayer b = Pixel("B", BlendMode.Screen, 200);
        b.Cels[0]!.Opacity = 150;
        Put(group, b);
        PixelLayer c = Pixel("C");
        c.Visible = false;
        Put(group, c);
        Put(root, group);
        PixelLayer d = Pixel("D", BlendMode.Difference);
        d.IsReference = true;
        Put(root, d);
        GroupLayer h = new() { Name = "H" };
        Put(h, Pixel("E", BlendMode.Overlay));
        Put(root, h);
        sprite.Adopt(root, [new FrameInfo(), new FrameInfo(), new FrameInfo()], []);
        return sprite;
    }

    // ------------------------------------------------------------------ palettes

    public static Golden PaletteChecks()
    {
        Golden g = new("palettes");
        Rng rng = new(4);
        g.Add("presets", new JsonArray([.. Palettes.Presets.Select(p => (JsonNode)new JsonObject { ["name"] = p.Name, ["colors"] = Colors(p.Colors) })]));

        // Few colours: the distinct colours in order of first use.
        uint[] few = [0xFF102030, 0x80102030, 0xFFFFFFFF, 0x00123456, 0xFF000000, 0x40FF0000];
        PixelBuffer small = new(32, 32);
        for (int i = 0; i < small.Pixels.Length; i++) small.Pixels[i] = few[rng.Int(few.Length)];
        g.Add("from_image_few", Colors(Palettes.FromImage(small, 256)));

        // Many colours: median cut, with coarse channels so boxes meet ties when they are sorted.
        PixelBuffer coarse = rng.Buffer(48, 48, true);
        PixelBuffer fine = rng.Buffer(64, 64);
        JsonObject reduced = [];
        foreach (int max in new[] { 255, 32, 16, 7, 2, 1 })
        {
            reduced[$"coarse_{max}"] = Colors(Palettes.FromImage(coarse, max));
            reduced[$"fine_{max}"] = Colors(Palettes.FromImage(fine, max));
        }
        reduced["both_12"] = Colors(Palettes.FromImages([coarse, fine], 12));
        g.Add("from_image_reduced", reduced);

        uint[] db32 = Palettes.Presets[0].Colors;
        JsonArray nearest = [];
        for (int i = 0; i < 300; i++) nearest.Add(Palettes.Nearest(db32, rng.Color()));
        g.Add("nearest", nearest);
        g.Add("nearest_empty", Palettes.Nearest([], 0xFF123456));

        PixelBuffer image = rng.Buffer(24, 24);
        bool[] checker = new bool[24 * 24];
        for (int i = 0; i < checker.Length; i++) checker[i] = (i / 24 + i % 24) % 3 != 0;
        uint[] pico = Palettes.Presets.First(p => p.Name == "PICO-8").Colors;
        JsonObject remap = [];
        foreach (RemapDither dither in Enum.GetValues<RemapDither>())
        {
            foreach (bool binary in new[] { false, true })
            {
                remap[$"{dither}_{binary}"] = Buffer(Palettes.Remap(image, pico, dither, binary));
                remap[$"{dither}_{binary}_mask"] = Buffer(Palettes.Remap(image, pico, dither, binary, checker));
            }
        }
        remap["empty_palette"] = Buffer(Palettes.Remap(image, [], RemapDither.FloydSteinberg, true));
        g.Add("remap", remap);

        List<uint> mixed = [0xFF808080, 0xFF7F7F80, 0xFFFFFFFF, 0xFF000000];
        for (int i = 0; i < 60; i++) mixed.Add(i % 4 == 0 ? rng.CoarseColor() : rng.Color() | 0xFF000000);
        JsonObject sorted = [];
        foreach (string by in new[] { "hue", "saturation", "reverse", "luma" })
        {
            sorted[by] = Colors(Palettes.Sort(mixed, by));
            sorted[by + "_endesga"] = Colors(Palettes.Sort(Palettes.Presets[2].Colors, by));
        }
        g.Add("sort", sorted);

        (uint From, uint To)[] ends = [(0xFFFF0000, 0xFF0000FF), (0xFF000000, 0xFFFFFFFF), (0xFF808080, 0xFF00FF00), (0xFF00FF00, 0xFF808080), (0xFFFF00FF, 0xFFFFFF00), (0x80123456, 0xFF654321)];
        JsonArray ramps = [];
        foreach ((uint from, uint to) in ends)
            foreach (int steps in new[] { 0, 1, 2, 5, 9 })
                ramps.Add(Colors(Palettes.Ramp(from, to, steps)));
        g.Add("ramp", ramps);
        return g;
    }

    // ------------------------------------------------------------------ selections

    public static Golden SelectionChecks()
    {
        Golden g = new("selection");
        Rng rng = new(5);
        const int W = 20, H = 14;
        bool[] blob = new bool[W * H];
        for (int y = 0; y < H; y++)
            for (int x = 0; x < W; x++)
                blob[y * W + x] = (x - 9) * (x - 9) + (y - 6) * (y - 6) * 2 < 40 || rng.Int(9) == 0;
        SelectionMask a = new(W, H, blob);
        SelectionMask rect = SelectionMask.FromRect(W, H, new SKRectI(4, 3, 15, 11));
        SelectionMask edge = SelectionMask.FromRect(W, H, new SKRectI(-5, -5, 3, 30));
        SelectionMask none = new(W, H, new bool[W * H]);
        g.Add("blob", Mask(a));
        g.Add("rect", Mask(rect));
        g.Add("edge", Mask(edge));
        g.Add("all", Mask(SelectionMask.All(W, H)));

        JsonObject combine = [];
        foreach (SelectionMode mode in Enum.GetValues<SelectionMode>())
        {
            combine[$"{mode}_null"] = Mask(SelectionMask.Combine(null, rect, mode));
            combine[$"{mode}_blob"] = Mask(SelectionMask.Combine(a, rect, mode));
            combine[$"{mode}_none"] = Mask(SelectionMask.Combine(a, none, mode));
            combine[$"{mode}_null_none"] = Mask(SelectionMask.Combine(null, none, mode));
        }
        g.Add("combine", combine);
        g.Add("invert", new JsonArray(Mask(a.Invert()), Mask(SelectionMask.All(W, H).Invert())));
        g.Add("offset", new JsonArray(Mask(a.Offset(3, -2)), Mask(a.Offset(-7, 5)), Mask(a.Offset(40, 0))));
        JsonArray grow = [];
        foreach (int amount in new[] { 1, 2, -1, -2, -10, 0 })
            foreach (bool diagonal in new[] { false, true })
                grow.Add(Mask(a.Grow(amount, diagonal)));
        g.Add("grow", grow);
        SelectionMask? unchanged = rect.Border(20);
        g.Add("border", new JsonArray(Mask(a.Border(1)), Mask(a.Border(2)), Mask(unchanged)));
        g.Add("border_unchanged_is_same", new JsonArray(ReferenceEquals(unchanged, rect)));
        g.Add("resized", new JsonArray(Mask(a.Resized(30, 10, 4, -2)), Mask(a.Resized(8, 8, -5, -3)), Mask(a.Resized(5, 5, 50, 50))));
        g.Add("outline", new JsonArray([.. new[] { a, rect, edge }.Select(m => (JsonNode)new JsonArray([.. m.Outline().Select(s => (JsonNode)new JsonArray(s.X0, s.Y0, s.X1, s.Y1))]))]));
        g.Add("get", new JsonArray([.. new[] { (-1, 0), (0, -1), (9, 6), (19, 13), (20, 0), (0, 14) }.Select(p => (JsonNode)a[p.Item1, p.Item2])]));
        return g;
    }

    // ------------------------------------------------------------------ sprite and history

    /// <summary>The whole observable state of a sprite, with images numbered by first use.</summary>
    public static JsonObject Dump(Sprite sprite)
    {
        Dictionary<CelImage, int> numbers = [];
        JsonArray images = [];
        JsonArray layers = [];
        foreach (Layer layer in sprite.AllLayers)
        {
            JsonObject item = new()
            {
                ["id"] = layer.Id,
                ["name"] = layer.Name,
                ["parent"] = layer.Parent?.Id ?? -1,
                ["depth"] = layer.Depth,
                ["visible"] = layer.Visible,
                ["locked"] = layer.Locked,
                ["opacity"] = layer.Opacity,
                ["blend"] = layer.Blend.ToString(),
                ["effectively_visible"] = layer.IsEffectivelyVisible,
                ["effectively_locked"] = layer.IsEffectivelyLocked,
            };
            if (layer is GroupLayer group)
            {
                item["collapsed"] = group.Collapsed;
            }
            else if (layer is PixelLayer pixels)
            {
                item["reference"] = pixels.IsReference;
                JsonArray cels = [];
                for (int f = 0; f < pixels.Cels.Count; f++)
                {
                    Cel? cel = pixels.Cels[f];
                    if (cel == null)
                    {
                        cels.Add(null);
                        continue;
                    }
                    if (!numbers.TryGetValue(cel.Image, out int number))
                    {
                        number = numbers.Count;
                        numbers[cel.Image] = number;
                        images.Add(Buffer(cel.Buffer));
                    }
                    cels.Add(new JsonArray(number, cel.Opacity));
                }
                item["cels"] = cels;
                item["linked"] = new JsonArray([.. Enumerable.Range(0, pixels.Cels.Count).Select(f => (JsonNode)sprite.IsLinked(pixels, f))]);
            }
            layers.Add(item);
        }
        History h = sprite.History;
        return new JsonObject
        {
            ["w"] = sprite.Width,
            ["h"] = sprite.Height,
            ["active_layer"] = sprite.ActiveLayer?.Id ?? -1,
            ["active_pixel_layer"] = sprite.ActivePixelLayer?.Id ?? -1,
            ["active_frame"] = sprite.ActiveFrame,
            ["range"] = new JsonArray(sprite.RangeFrom, sprite.RangeTo),
            ["frames"] = Ints(sprite.Frames.Select(f => f.Duration)),
            ["palette"] = Colors(sprite.Palette),
            ["selection"] = Mask(sprite.Selection),
            ["layers"] = layers,
            ["rows"] = Ints(sprite.Root.Rows().Select(l => l.Id)),
            ["rows_all"] = Ints(sprite.Root.Rows(true).Select(l => l.Id)),
            ["images"] = images,
            ["flat"] = new JsonArray([.. Enumerable.Range(0, sprite.Frames.Count).Select(f => (JsonNode)Buffer(Compositor.Flatten(sprite, f)))]),
            ["history"] = new JsonObject
            {
                ["index"] = h.Index,
                ["count"] = h.Count,
                ["names"] = new JsonArray([.. h.Names.Select(n => (JsonNode)n)]),
                ["can_undo"] = h.CanUndo,
                ["can_redo"] = h.CanRedo,
                ["undo_name"] = h.UndoName,
                ["redo_name"] = h.RedoName,
                ["modified"] = h.IsModified,
            },
            ["tags"] = new JsonArray([.. sprite.Tags.Select(t => (JsonNode)new JsonObject
            {
                ["name"] = t.Name,
                ["from"] = t.From,
                ["to"] = t.To,
                ["color"] = Hex(t.Color),
                ["direction"] = t.Direction.ToString(),
                ["repeat"] = t.Repeat
            })]),
            ["slices"] = new JsonArray([.. sprite.Slices.Select(s => (JsonNode)new JsonObject
            {
                ["name"] = s.Name,
                ["bounds"] = Rect(s.Bounds),
                ["color"] = Hex(s.Color),
                ["center"] = Rect(s.Center),
                ["pivot"] = s.Pivot is SKPointI p ? new JsonArray(p.X, p.Y) : null
            })]),
            ["dirty"] = sprite.IsDirty,
            ["display_name"] = sprite.DisplayName,
        };
    }

    private static void Paint(Sprite sprite, PixelLayer layer, int frame, Rng rng, int count)
    {
        PixelBuffer target = sprite.GetWritable(layer, frame);
        for (int i = 0; i < count; i++) target[rng.Int(sprite.Width), rng.Int(sprite.Height)] = rng.Color() | 0xFF000000;
    }

    public static Golden SpriteChecks()
    {
        Golden g = new("sprite");
        Rng rng = new(6);

        // A new sprite, its layer tree and the history of a few edits.
        Sprite sprite = Sprite.Create(8, 6, "Untitled 1", "Layer 1", 0xFF112233);
        sprite.Palette = [.. Palettes.Presets[6].Colors];
        sprite.History.Initialize("New");
        g.Add("created", Dump(sprite));

        PixelLayer layer1 = (PixelLayer)sprite.ActiveLayer!;
        PixelLayer layer2 = sprite.CreatePixelLayer("Layer 2");
        sprite.AddLayer(layer2);
        GroupLayer group = sprite.CreateGroup("Group 1");
        sprite.AddLayer(group, layer1);
        PixelLayer layer3 = sprite.CreatePixelLayer("Layer 3");
        sprite.InsertLayer(layer3, group, 0);
        PixelLayer layer4 = sprite.CreatePixelLayer("Layer 4");
        sprite.AddLayer(layer4, layer3);
        GroupLayer inner = sprite.CreateGroup("Inner");
        sprite.InsertLayer(inner, group, 99);
        PixelLayer layer5 = sprite.CreatePixelLayer("Layer 5");
        sprite.AddLayer(layer5, inner);
        PixelLayer stray = sprite.CreatePixelLayer("Stray");
        sprite.AddLayer(stray, sprite.CreatePixelLayer("Not in the sprite"));
        sprite.ActiveLayer = layer3;
        sprite.History.Push("New Layers");
        g.Add("layers", Dump(sprite));

        Paint(sprite, layer3, 0, rng, 12);
        sprite.History.Push("Pencil");
        Paint(sprite, layer2, 0, rng, 5);
        sprite.History.Push("Brush");
        sprite.SetBuffer(layer4, 0, rng.Buffer(8, 6));
        sprite.History.Push("Paste");
        sprite.SetBuffer(layer1, 0, null);
        sprite.History.Push("Clear");
        g.Add("edits", Dump(sprite));

        group.Visible = false;
        inner.Locked = true;
        layer4.Opacity = 90;
        layer4.Blend = BlendMode.Lighten;
        group.Collapsed = true;
        g.Add("properties", Dump(sprite));
        group.Visible = true;
        inner.Locked = false;
        group.Collapsed = false;
        sprite.History.Push("Properties");

        sprite.History.Undo();
        g.Add("undo_1", Dump(sprite));
        sprite.History.Undo();
        sprite.History.Undo();
        g.Add("undo_3", Dump(sprite));
        sprite.History.Redo();
        g.Add("redo", Dump(sprite));
        g.Add("jump_out_of_range", new JsonArray(sprite.History.JumpTo(-1), sprite.History.JumpTo(99), sprite.History.JumpTo(sprite.History.Index)));
        sprite.History.JumpTo(0);
        g.Add("jump_0", Dump(sprite));
        sprite.History.JumpTo(5);
        sprite.History.Undo();
        sprite.History.Undo();
        PixelLayer active = sprite.ActivePixelLayer ?? (PixelLayer)sprite.PixelLayers.First();
        Paint(sprite, active, 0, rng, 4);
        sprite.History.Push("Pencil 2");
        g.Add("push_after_undo", Dump(sprite));

        Paint(sprite, active, 0, rng, 9);
        g.Add("before_revert", Dump(sprite));
        sprite.History.Revert();
        g.Add("reverted", Dump(sprite));

        sprite.History.MarkSaved();
        g.Add("saved", new JsonArray(sprite.IsDirty, sprite.History.IsModified));
        sprite.History.Undo();
        g.Add("saved_then_undo", new JsonArray(sprite.IsDirty));
        sprite.History.Redo();
        g.Add("saved_then_redo", new JsonArray(sprite.IsDirty));
        sprite.History.MarkModified();
        g.Add("mark_modified", new JsonArray(sprite.IsDirty));

        // Removing the active layer, or the group holding it, makes the top row active.
        sprite.ActiveLayer = sprite.FindLayer(layer5.Id);
        Layer? groupNow = sprite.AllLayers.FirstOrDefault(l => l.Name == "Group 1");
        sprite.RemoveLayer(groupNow!);
        sprite.History.Push("Delete Layer");
        g.Add("removed_group", Dump(sprite));
        sprite.ActiveLayer = sprite.Root.Children[^1];
        sprite.RemoveLayer(sprite.Root.Children[^1]);
        g.Add("removed_active", Dump(sprite));
        sprite.RemoveLayer(sprite.CreatePixelLayer("Never added"));
        g.Add("removed_unknown", Dump(sprite));

        // The history keeps MaxStates states, and drops the oldest while their buffers use more than the budget.
        Sprite capped = Sprite.Create(8, 6, "Capped", "Layer 1");
        capped.History.Initialize("New");
        capped.History.MaxStates = 3;
        PixelLayer cappedLayer = (PixelLayer)capped.ActiveLayer!;
        for (int i = 0; i < 5; i++)
        {
            Paint(capped, cappedLayer, 0, rng, 3);
            capped.History.Push($"Step {i}");
        }
        g.Add("max_states", Dump(capped));
        capped.History.MaxStates = 1;
        Paint(capped, cappedLayer, 0, rng, 3);
        capped.History.Push("Step 5");
        g.Add("max_states_floor", Dump(capped));

        Sprite budget = Sprite.Create(8, 6, "Budget", "Layer 1");
        budget.History.Initialize("New");
        budget.History.MemoryBudget = 8 * 6 * 4 * 4 + 10;
        PixelLayer budgetLayer = (PixelLayer)budget.ActiveLayer!;
        PixelLayer second = budget.CreatePixelLayer("Layer 2");
        budget.AddLayer(second);
        for (int i = 0; i < 6; i++)
        {
            Paint(budget, i % 2 == 0 ? budgetLayer : second, 0, rng, 2);
            budget.History.Push($"Step {i}");
        }
        g.Add("memory_budget", Dump(budget));

        // Linked cels share one image: painting one changes the others, also after the state is recorded.
        Sprite linked = new(6, 5) { Title = "Linked", FilePath = Path.Combine("folder", "walk.sxpixel") };
        GroupLayer root = new();
        PixelLayer walk = new() { Name = "Walk" };
        CelImage shared = new(rng.Buffer(6, 5));
        walk.Cels.Add(new Cel(shared));
        walk.Cels.Add(new Cel(shared) { Opacity = 128 });
        walk.Cels.Add(new Cel(new CelImage(rng.Buffer(6, 5))));
        walk.Cels.Add(new Cel(shared));
        walk.Cels.Add(null);
        walk.Cels.Add(new Cel(new CelImage(rng.Buffer(6, 5))));
        walk.Parent = root;
        root.Children.Add(walk);
        PixelLayer shortLayer = new() { Name = "Short", IsReference = true };
        shortLayer.Cels.Add(new Cel(new CelImage(rng.Buffer(6, 5))));
        shortLayer.Parent = root;
        root.Children.Add(shortLayer);
        List<Slice> slices =
        [
            new() { Name = "Head", Bounds = new SKRectI(1, 0, 5, 3), Color = 0xFF123456, Center = SKRectI.Create(1, 1, 2, 1), Pivot = new SKPointI(2, 2) },
            new() { Name = "Feet", Bounds = new SKRectI(0, 3, 6, 5) },
        ];
        linked.Adopt(root, [new FrameInfo { Duration = 80 }, new FrameInfo(), new FrameInfo { Duration = 250 }, new FrameInfo { Duration = 1 }], [new Tag { Name = "Run", From = 1, To = 2 }], slices);
        linked.History.Initialize("Open");
        g.Add("linked", Dump(linked));
        Paint(linked, walk, 3, rng, 6);
        linked.History.Push("Pencil");
        g.Add("linked_painted", Dump(linked));
        Paint(linked, walk, 1, rng, 6);
        g.Add("linked_painted_again", Dump(linked));
        linked.History.Undo();
        g.Add("linked_undo", Dump(linked));

        // Cloning a layer: its cels get their own images, linked to each other but not to the original. Undo replaced the
        // layer objects, so look the layer up again.
        walk = (PixelLayer)linked.FindLayer(walk.Id)!;
        Layer copy = walk.Clone([]);
        linked.AssignNewIds(copy);
        copy.Name = "Walk copy";
        linked.AddLayer(copy, walk);
        linked.ActiveLayer = copy;
        Paint(linked, (PixelLayer)copy, 0, rng, 5);
        g.Add("cloned_layer", Dump(linked));

        // Frame selection and the range it keeps.
        linked.SetActiveFrame(2);
        linked.SetActiveFrame(0, true);
        g.Add("range_extend_left", new JsonArray(linked.ActiveFrame, linked.RangeFrom, linked.RangeTo));
        linked.SetActiveFrame(3, true);
        g.Add("range_extend_right", new JsonArray(linked.ActiveFrame, linked.RangeFrom, linked.RangeTo));
        linked.SetActiveFrame(-5);
        g.Add("range_clamped", new JsonArray(linked.ActiveFrame, linked.RangeFrom, linked.RangeTo));
        linked.SetRange(5, 1, 0);
        g.Add("set_range", new JsonArray(linked.ActiveFrame, linked.RangeFrom, linked.RangeTo));
        linked.SetRange(2, 2, 3);
        g.Add("set_range_active_outside", new JsonArray(linked.ActiveFrame, linked.RangeFrom, linked.RangeTo));

        // Restoring a recorded state into a fresh sprite, as crash recovery does.
        linked.History.Push("Copy");
        SpriteState state = (SpriteState)linked.History.CurrentState!;
        Sprite recovered = new(state.Width, state.Height) { Title = linked.Title };
        recovered.Restore(state);
        g.Add("recovered", Dump(recovered));

        // Replacing every cel's pixels keeps linked cels linked; the selection goes through the map, or is cleared.
        linked.Selection = SelectionMask.FromRect(6, 5, new SKRectI(1, 1, 4, 3));
        linked.ReplaceContent(5, 6, b => b.Rotate90(1), s => s?.Resized(5, 6, 1, 0));
        g.Add("replace_content", Dump(linked));
        linked.ReplaceContent(5, 6, b => b.FlipHorizontal());
        g.Add("replace_content_clears_selection", Dump(linked));

        // Moving layers as the Layers panel drag and New group do: RemoveLayer, then InsertLayer, then the layer is active.
        Sprite moved = Sprite.Create(4, 3, "Moved", "L1", 0xFF102030);
        PixelLayer l1 = (PixelLayer)moved.ActiveLayer!;
        PixelLayer l2 = moved.CreatePixelLayer("L2");
        moved.AddLayer(l2);
        GroupLayer g1 = moved.CreateGroup("G1");
        moved.AddLayer(g1);
        PixelLayer l3 = moved.CreatePixelLayer("L3");
        moved.InsertLayer(l3, g1, 0);
        Paint(moved, l3, 0, rng, 4);
        moved.History.Initialize("New");
        moved.ActiveLayer = l2;
        moved.RemoveLayer(l1);
        moved.InsertLayer(l1, g1, g1.Children.IndexOf(l3) + 1);
        moved.ActiveLayer = l1;
        moved.History.Push("Reorder Layer");
        g.Add("move_into_group", Dump(moved));
        GroupLayer g2 = moved.CreateGroup("G2");
        moved.AddLayer(g2, l2);
        moved.RemoveLayer(l2);
        moved.InsertLayer(l2, g2, 0);
        moved.ActiveLayer = l2;
        moved.History.Push("New Group");
        g.Add("move_into_new_group", Dump(moved));
        moved.RemoveLayer(g1);
        moved.InsertLayer(g1, moved.Root, 0);
        moved.ActiveLayer = g1;
        moved.History.Push("Reorder Layer");
        g.Add("move_group_to_bottom", Dump(moved));
        moved.History.Undo();
        g.Add("move_undo", Dump(moved));

        Sprite fromBuffer = Sprite.FromBuffer(rng.Buffer(7, 3), "Pasted", "Background");
        g.Add("from_buffer", Dump(fromBuffer));
        Sprite huge = new(9000, -3);
        g.Add("new_clamps", new JsonArray(huge.Width, huge.Height, huge.Frames.Count));
        return g;
    }
}
