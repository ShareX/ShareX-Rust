using System.Text.Json.Nodes;
using ShareX.PixelEditor.Core;
using SkiaSharp;
using static PixelEditorRef.Golden;

namespace PixelEditorRef;

/// <summary>PE-04 part 4: whole-sprite operations, tilemaps and the built-in pixel font.</summary>
public static class OpsScenarios
{
    /// <summary>
    /// 8x6, three frames. Root: "Back" (pixel, cels in every frame, frames 1 and 2 linked), group "Group" (opacity 200,
    /// Multiply) holding "Inner" (Screen, opacity 180, cel opacity 120 in frame 0) and a hidden "Hidden", "Top" (pixel,
    /// cel opacity 90 in frame 1, a cel only in frames 0 and 1), "Ref" (reference). Two slices, a selection and a tag.
    /// </summary>
    public static Sprite OpsSprite(Rng rng)
    {
        Sprite sprite = new(8, 6) { Title = "Ops" };
        GroupLayer root = new();
        void Put(GroupLayer parent, Layer layer)
        {
            layer.Parent = parent;
            parent.Children.Add(layer);
        }
        PixelLayer back = new() { Name = "Back" };
        CelImage shared = new(rng.Buffer(8, 6));
        back.Cels.Add(new Cel(new CelImage(rng.Buffer(8, 6))));
        back.Cels.Add(new Cel(shared));
        back.Cels.Add(new Cel(shared) { Opacity = 170 });
        Put(root, back);
        GroupLayer group = new() { Name = "Group", Opacity = 200, Blend = BlendMode.Multiply };
        PixelLayer inner = new() { Name = "Inner", Blend = BlendMode.Screen, Opacity = 180 };
        for (int f = 0; f < 3; f++) inner.Cels.Add(new Cel(new CelImage(rng.Buffer(8, 6))) { Opacity = f == 0 ? 120 : 255 });
        Put(group, inner);
        PixelLayer hidden = new() { Name = "Hidden", Visible = false };
        for (int f = 0; f < 3; f++) hidden.Cels.Add(new Cel(new CelImage(rng.Buffer(8, 6))));
        Put(group, hidden);
        Put(root, group);
        PixelLayer top = new() { Name = "Top" };
        top.Cels.Add(new Cel(new CelImage(rng.Buffer(8, 6))));
        top.Cels.Add(new Cel(new CelImage(rng.Buffer(8, 6))) { Opacity = 90 });
        top.Cels.Add(null);
        Put(root, top);
        PixelLayer reference = new() { Name = "Ref", IsReference = true };
        for (int f = 0; f < 3; f++) reference.Cels.Add(new Cel(new CelImage(rng.Buffer(8, 6))));
        Put(root, reference);
        List<Slice> slices =
        [
            new() { Name = "Body", Bounds = new SKRectI(1, 1, 6, 5), Center = SKRectI.Create(1, 1, 2, 2), Pivot = new SKPointI(2, 3) },
            new() { Name = "Corner", Bounds = new SKRectI(6, 4, 8, 6) },
        ];
        sprite.Adopt(root, [new FrameInfo(), new FrameInfo { Duration = 150 }, new FrameInfo { Duration = 50 }], [new Tag { Name = "All", From = 0, To = 2 }], slices);
        sprite.Selection = SelectionMask.FromRect(8, 6, new SKRectI(2, 1, 7, 5));
        sprite.History.Initialize("Open");
        return sprite;
    }

    private static Layer Find(Sprite sprite, string name) => sprite.AllLayers.First(l => l.Name == name);

    private static JsonNode Cels(Sprite sprite, CelScope scope) =>
        new JsonArray([.. SpriteOps.Cels(sprite, scope).Select(c => (JsonNode)$"{c.Layer.Id}:{c.Frame}")]);

    /// <summary>The frame dump plus the tilesets and the maps of every tilemap layer.</summary>
    public static JsonObject Dump(Sprite sprite)
    {
        JsonObject dump = FrameScenarios.Dump(sprite);
        JsonArray tilesets = [];
        foreach (PixelLayer layer in sprite.PixelLayers)
        {
            if (layer.Tileset is not Tileset set) continue;
            tilesets.Add(new JsonObject
            {
                ["layer"] = layer.Id,
                ["tile_width"] = set.TileWidth,
                ["tile_height"] = set.TileHeight,
                ["tiles"] = new JsonArray([.. set.Tiles.Select(t => (JsonNode)Buffer(t))]),
                ["maps"] = new JsonArray([.. layer.Cels.Select(c => c?.Image.Map is int[] map ? (JsonNode)Ints(map) : null)]),
                ["rendered"] = new JsonArray([.. layer.Cels.Select(c => c == null ? null : (JsonNode)ReferenceEquals(c.Image.Rendered, c.Image.Buffer))]),
            });
        }
        dump["tilesets"] = tilesets;
        return dump;
    }

    private static void Paint(Sprite sprite, PixelLayer layer, int frame, Rng rng, int count)
    {
        PixelBuffer target = sprite.GetWritable(layer, frame);
        for (int i = 0; i < count; i++) target[rng.Int(sprite.Width), rng.Int(sprite.Height)] = rng.Color() | 0xFF000000;
    }

    public static Golden OpsChecks()
    {
        Golden g = new("sprite_ops");
        Rng rng = new(11);

        Sprite s = OpsSprite(rng);
        g.Add("start", Dump(s));
        JsonObject scopes = [];
        foreach (CelScope scope in Enum.GetValues<CelScope>())
        {
            s.ActiveLayer = Find(s, "Inner");
            s.SetRange(1, 2, 2);
            scopes[$"{scope}_inner"] = Cels(s, scope);
            s.ActiveLayer = Find(s, "Group");
            scopes[$"{scope}_group"] = Cels(s, scope);
        }
        g.Add("cels", scopes);

        // Apply: once per image, skipping locked layers, inside the selection; nothing when the effect changes nothing.
        Sprite a = OpsSprite(rng);
        a.ActiveLayer = Find(a, "Back");
        a.SetRange(0, 2, 1);
        bool changed = SpriteOps.Apply(a, CelScope.SelectedFrames, (b, mask) => Effects.Map(b, mask, Effects.Invert));
        g.Add("apply_selected_frames", new JsonObject { ["changed"] = changed, ["sprite"] = Dump(a) });
        Find(a, "Group").Locked = true;
        changed = SpriteOps.Apply(a, CelScope.Sprite, (b, mask) => Effects.Map(b, null, Effects.Grayscale));
        g.Add("apply_sprite_locked_group", new JsonObject { ["changed"] = changed, ["sprite"] = Dump(a) });
        changed = SpriteOps.Apply(a, CelScope.Layer, (b, _) => b.Clone());
        g.Add("apply_no_change", new JsonArray(changed));
        a.ActiveLayer = Find(a, "Group");
        g.Add("apply_group_active", new JsonArray(SpriteOps.Apply(a, CelScope.Cel, (b, _) => new PixelBuffer(b.Width, b.Height))));

        Sprite r = OpsSprite(rng);
        SpriteOps.Resize(r, 16, 9, ResizeMethod.Nearest);
        g.Add("resize_nearest", Dump(r));
        SpriteOps.Resize(r, 5, 4, ResizeMethod.PixelArtScale);
        g.Add("resize_down", Dump(r));
        Sprite c = OpsSprite(rng);
        SpriteOps.ResizeCanvas(c, 11, 4, 2, -1);
        g.Add("resize_canvas", Dump(c));
        SpriteOps.Crop(c, new SKRectI(1, 0, 7, 3));
        g.Add("crop", Dump(c));
        Sprite e = OpsSprite(rng);
        g.Add("content_bounds", new JsonArray(Rect(SpriteOps.ContentBounds(e)), Rect(SpriteOps.ContentBounds(new Sprite(4, 4)))));
        Sprite sparse = Sprite.Create(9, 7, "Sparse", "L");
        sparse.GetWritable((PixelLayer)sparse.ActiveLayer!, 0)[2, 3] = 0xFF00FF00;
        sparse.InsertFrame(1, 0, true);
        PixelLayer second = sparse.CreatePixelLayer("L2");
        sparse.AddLayer(second);
        sparse.GetWritable(second, 1)[7, 1] = 0x10FFFFFF;
        g.Add("content_bounds_sparse", Rect(SpriteOps.ContentBounds(sparse)));

        Sprite f = OpsSprite(rng);
        SpriteOps.Flip(f, true);
        g.Add("flip_horizontal", Dump(f));
        SpriteOps.Flip(f, false);
        g.Add("flip_vertical", Dump(f));
        Sprite t = OpsSprite(rng);
        SpriteOps.Rotate(t, 1);
        g.Add("rotate_1", Dump(t));
        SpriteOps.Rotate(t, -1);
        g.Add("rotate_minus_1", Dump(t));
        SpriteOps.Rotate(t, 2);
        g.Add("rotate_2", Dump(t));

        // Merging, flattening and duplicating.
        Sprite m = OpsSprite(rng);
        PixelLayer? merged = SpriteOps.MergeDown(m, Find(m, "Top"));
        g.Add("merge_down_onto_group_fails", new JsonArray(merged?.Id ?? -1));
        m.RemoveLayer(Find(m, "Group"));
        merged = SpriteOps.MergeDown(m, Find(m, "Top"));
        g.Add("merge_down", new JsonObject { ["merged"] = merged?.Id ?? -1, ["sprite"] = Dump(m) });
        merged = SpriteOps.MergeDown(m, Find(m, "Back"));
        g.Add("merge_down_bottom_fails", new JsonArray(merged?.Id ?? -1));
        Sprite mg = OpsSprite(rng);
        GroupLayer upperGroup = mg.CreateGroup("Upper");
        mg.InsertLayer(upperGroup, mg.Root, 1);
        PixelLayer upperChild = mg.CreatePixelLayer("Upper child");
        mg.InsertLayer(upperChild, upperGroup, 0);
        Paint(mg, upperChild, 0, rng, 6);
        Paint(mg, upperChild, 2, rng, 6);
        upperGroup.Opacity = 150;
        upperGroup.Blend = BlendMode.Difference;
        merged = SpriteOps.MergeDown(mg, upperGroup);
        g.Add("merge_down_group", new JsonObject { ["merged"] = merged?.Id ?? -1, ["sprite"] = Dump(mg) });
        Sprite hiddenTop = OpsSprite(rng);
        Find(hiddenTop, "Ref").Visible = false;
        merged = SpriteOps.MergeDown(hiddenTop, Find(hiddenTop, "Ref"));
        g.Add("merge_down_hidden_reference", new JsonObject { ["merged"] = merged?.Id ?? -1, ["sprite"] = Dump(hiddenTop) });

        Sprite nested = OpsSprite(rng);
        merged = SpriteOps.MergeDown(nested, Find(nested, "Hidden"));
        g.Add("merge_down_in_group", new JsonObject { ["merged"] = merged?.Id ?? -1, ["sprite"] = Dump(nested) });
        Layer innerCopy = SpriteOps.Duplicate(nested, Find(nested, "Inner"), "Inner copy");
        g.Add("duplicate_in_group", new JsonObject { ["copy"] = innerCopy.Id, ["sprite"] = Dump(nested) });
        Sprite emptyFrame = OpsSprite(rng);
        emptyFrame.RemoveLayer(Find(emptyFrame, "Group"));
        emptyFrame.SetBuffer((PixelLayer)Find(emptyFrame, "Back"), 2, null);
        merged = SpriteOps.MergeDown(emptyFrame, Find(emptyFrame, "Top"));
        g.Add("merge_down_empty_frame", new JsonObject { ["merged"] = merged?.Id ?? -1, ["sprite"] = Dump(emptyFrame) });

        Sprite fg = OpsSprite(rng);
        Find(fg, "Group").Visible = false;
        PixelLayer flat = SpriteOps.FlattenGroup(fg, (GroupLayer)Find(fg, "Group"));
        g.Add("flatten_group", new JsonObject { ["flat"] = flat.Id, ["sprite"] = Dump(fg) });
        Sprite fl = OpsSprite(rng);
        SpriteOps.Flatten(fl, "Flattened");
        g.Add("flatten", Dump(fl));
        Sprite d = OpsSprite(rng);
        Layer copy = SpriteOps.Duplicate(d, Find(d, "Back"), "Back copy");
        Paint(d, (PixelLayer)copy, 1, rng, 4);
        g.Add("duplicate", Dump(d));
        Layer groupCopy = SpriteOps.Duplicate(d, Find(d, "Group"), "Group copy");
        g.Add("duplicate_group", new JsonObject { ["copy"] = groupCopy.Id, ["sprite"] = Dump(d) });
        d.History.Push("Duplicate");
        d.History.Undo();
        g.Add("duplicate_undo", Dump(d));
        return g;
    }

    // ------------------------------------------------------------------ tilemaps

    public static Golden TilemapChecks()
    {
        Golden g = new("tilemap");
        Rng rng = new(12);

        // A tileset by hand: Find and AddOrFind.
        Tileset set = new(3, 2);
        PixelBuffer a = rng.Buffer(3, 2), b = rng.Buffer(3, 2);
        g.Add("find", new JsonArray(set.Find(new PixelBuffer(3, 2)), set.Find(a), set.AddOrFind(a), set.AddOrFind(b), set.AddOrFind(a.Clone()), set.Find(b), set.AddOrFind(new PixelBuffer(3, 2))));
        g.Add("tileset_clamps", new JsonArray(new Tileset(0, 900).TileWidth, new Tileset(0, 900).TileHeight));

        // A 10x7 sprite with a 4x3 tilemap layer: the right column and bottom row of cells are cut off.
        Sprite s = new(10, 7) { Title = "Tiles" };
        GroupLayer root = new();
        PixelLayer tiles = new() { Name = "Tiles", Tileset = new Tileset(4, 3) };
        PixelBuffer pattern = new(10, 7);
        uint[] colors = [0xFF204060, 0xFF60A020, 0x00000000, 0xFFE0E0E0];
        for (int y = 0; y < 7; y++)
            for (int x = 0; x < 10; x++)
                pattern[x, y] = colors[((x / 4) * 3 + (y / 3) + (x % 2)) % colors.Length];
        CelImage first = new(pattern);
        tiles.Cels.Add(new Cel(first));
        tiles.Cels.Add(new Cel(first));
        tiles.Cels.Add(new Cel(new CelImage(rng.Buffer(10, 7))));
        tiles.Parent = root;
        root.Children.Add(tiles);
        PixelLayer plain = new() { Name = "Plain" };
        plain.Cels.Add(new Cel(new CelImage(rng.Buffer(10, 7))));
        plain.Parent = root;
        root.Children.Add(plain);
        s.Adopt(root, [new FrameInfo(), new FrameInfo(), new FrameInfo()], []);
        s.History.Initialize("Open");
        tiles = (PixelLayer)Find(s, "Tiles");
        g.Add("start", Dump(s));

        Tilemaps.Sync(s, false);
        g.Add("sync_builds_maps", Dump(s));
        Tilemaps.Sync(s, false);
        g.Add("sync_again_nothing_changes", Dump(s));
        s.History.Push("Sync");

        // Painting a used tile: its own tile, or, shared, the tile everywhere it is used.
        PixelBuffer canvas = s.GetWritable(tiles, 0);
        canvas[1, 1] = 0xFFFF0000;
        canvas[9, 6] = 0xFF0000FF;
        Tilemaps.Sync(s, false);
        g.Add("sync_own_tile", Dump(s));
        s.History.Push("Pencil");
        canvas = s.GetWritable(tiles, 2);
        canvas[5, 4] = 0xFF00FF00;
        canvas[0, 0] = 0x00000000;
        Tilemaps.Sync(s, true);
        g.Add("sync_shared_tile", Dump(s));
        s.History.Push("Pencil");
        canvas = s.GetWritable(tiles, 1);
        canvas.Clear();
        Tilemaps.Sync(s, true);
        g.Add("sync_cleared_cell", Dump(s));
        s.History.Push("Clear");

        CelImage image = tiles.Cels[2]!.Image;
        Tilemaps.SetTile(s, tiles, image, 1, 1, 2);
        Tilemaps.SetTile(s, tiles, image, 2, 2, 999);
        Tilemaps.SetTile(s, tiles, image, 3, 0, -5);
        Tilemaps.SetTile(s, tiles, image, 9, 0, 1);
        g.Add("set_tile", Dump(s));
        JsonArray at = [];
        for (int row = -1; row < 4; row++)
            for (int column = -1; column < 4; column++)
                at.Add(Tilemaps.TileAt(s, tiles, image, column, row));
        at.Add(Tilemaps.TileAt(s, tiles, null, 0, 0));
        at.Add(Tilemaps.TileAt(s, (PixelLayer)Find(s, "Plain"), image, 0, 0));
        g.Add("tile_at", at);

        int removed = Tilemaps.RemoveUnused(tiles);
        g.Add("remove_unused", new JsonObject { ["removed"] = removed, ["sprite"] = Dump(s) });
        g.Add("remove_unused_again", new JsonArray(Tilemaps.RemoveUnused(tiles), Tilemaps.RemoveUnused((PixelLayer)Find(s, "Plain"))));

        Tileset own = tiles.Tileset!;
        g.Add("render_tileset", new JsonArray(Buffer(Tilemaps.RenderTileset(own, 1)), Buffer(Tilemaps.RenderTileset(own, 3)), Buffer(Tilemaps.RenderTileset(own, 99)), Buffer(Tilemaps.RenderTileset(new Tileset(2, 2), 4))));
        g.Add("render", new JsonArray(Buffer(Tilemaps.Render(own, [1, 2, 0, -1, 99, 1], 9, 5)), Buffer(Tilemaps.Render(own, [], 4, 4))));
        g.Add("read_tile", new JsonArray(Buffer(Tilemaps.ReadTile(pattern, own, 0, 0)), Buffer(Tilemaps.ReadTile(pattern, own, 2, 2))));

        s.History.Undo();
        s.History.Undo();
        g.Add("undo", Dump(s));

        // Rebuilding maps: after a resize, for an image of the wrong size, for a map with no rendered buffer, and a tile
        // placed on a cel that was never synced.
        SpriteOps.Resize(s, 12, 8, ResizeMethod.Nearest);
        Tilemaps.Sync(s, false);
        g.Add("sync_after_resize", Dump(s));
        tiles = (PixelLayer)Find(s, "Tiles");
        tiles.Cels[1] = new Cel(new CelImage(rng.Buffer(5, 5)));
        tiles.Cels[2] = new Cel(new CelImage(rng.Buffer(12, 8)) { Map = [1, 0, 2, 0, 1, 0, 2, 0, 1] });
        Tilemaps.Sync(s, false);
        g.Add("sync_wrong_size_and_unrendered", Dump(s));
        CelImage fresh = new(rng.Buffer(12, 8));
        tiles.Cels[0] = new Cel(fresh);
        Tilemaps.SetTile(s, tiles, fresh, 1, 1, 1);
        g.Add("set_tile_unsynced", Dump(s));
        return g;
    }

    // ------------------------------------------------------------------ pixel font

    public static Golden FontChecks()
    {
        Golden g = new("pixel_font");
        g.Add("names", new JsonArray(PixelFont.BuiltInName, PixelFont.BuiltInMonoName, PixelFont.IsBuiltIn(PixelFont.BuiltInName), PixelFont.IsBuiltIn(PixelFont.BuiltInMonoName), PixelFont.IsBuiltIn("Arial")));
        string[] texts = ["A", "Hi!", "ShareX 1.0", "a b", " ", "  ", "", "\n", "line one\r\nline 2", "{}|~`", "é€😀", "Wide  gap", "i.l"];
        JsonArray rendered = [];
        foreach (string text in texts)
            foreach (bool mono in new[] { false, true })
                foreach (int scale in new[] { 1, 2 })
                    rendered.Add(Buffer(PixelFont.RenderBuiltIn(text, 0xFF336699, scale, mono)));
        g.Add("render_built_in", rendered);
        PixelBuffer huge = PixelFont.RenderBuiltIn("o", 0xFF00FF00, 40, true)!;
        g.Add("render_built_in_scale", new JsonArray(Buffer(PixelFont.RenderBuiltIn("Ok", 0x80FF0000, 0, false)), huge.Width, huge.Height, huge.Pixels.Count(p => p != 0)));
        StringWithAll(g);
        return g;
    }

    /// <summary>Every printable glyph once, so every column of the font's data is checked.</summary>
    private static void StringWithAll(Golden g)
    {
        string all = new([.. Enumerable.Range(32, 95).Select(i => (char)i)]);
        g.Add("all_glyphs", new JsonArray(Buffer(PixelFont.RenderBuiltIn(all, 0xFFFFFFFF, 1, true)), Buffer(PixelFont.RenderBuiltIn(all, 0xFFFFFFFF, 1, false))));
    }
}
