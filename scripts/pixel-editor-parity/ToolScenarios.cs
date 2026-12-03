using System.Globalization;
using System.Reflection;
using System.Text.Json.Nodes;
using Avalonia;
using Avalonia.Headless;
using Avalonia.Input;
using ShareX.AvaloniaUI.Integration;
using ShareX.PixelEditor.Core;
using ShareX.PixelEditor.Integration;
using ShareX.PixelEditor.Tools;
using ShareX.PixelEditor.UI;
using ShareX.PixelEditor.UI.Commands;
using SkiaSharp;
using static PixelEditorRef.Golden;

namespace PixelEditorRef;

/// <summary>
/// Runs the C# tools (ShareX.PixelEditor/Tools) on scripted pointer and key events. The tools need a
/// <see cref="PixelEditorWindow"/>, so each scenario gets a fresh one on Avalonia's headless platform, opens a fixture
/// project and plays its script, calling the tools as the canvas does. The script, the fixture (a project in
/// tests/golden/tools) and the results go into tools.json, and tests/tools_parity.rs replays the same script.
/// </summary>
public static class ToolScenarios
{
    private static string _settingsFolder = "";

    private sealed class Script
    {
        public JsonArray Steps { get; } = [];

        private Script Add(string op, JsonObject? args = null)
        {
            JsonObject step = args ?? [];
            step["op"] = op;
            Steps.Add(step);
            return this;
        }

        private Script Pointer(string op, double fx, double fy, string mods, bool right) =>
            Add(op, new JsonObject { ["fx"] = fx, ["fy"] = fy, ["mods"] = mods, ["right"] = right });

        public Script Down(double fx, double fy, string mods = "", bool right = false) => Pointer("down", fx, fy, mods, right);
        public Script Drag(double fx, double fy, string mods = "", bool right = false) => Pointer("drag", fx, fy, mods, right);
        public Script Up(double fx, double fy, string mods = "", bool right = false) => Pointer("up", fx, fy, mods, right);
        public Script Hover(double fx, double fy, string mods = "") => Pointer("hover", fx, fy, mods, false);
        public Script Double(double fx, double fy, string mods = "", bool right = false) => Pointer("double", fx, fy, mods, right);

        /// <summary>A press, drags through the points and a release at the last one.</summary>
        public Script Stroke(string mods, bool right, params (double X, double Y)[] points)
        {
            Down(points[0].X, points[0].Y, mods, right);
            foreach ((double x, double y) in points.Skip(1)) Drag(x, y, mods, right);
            return Up(points[^1].X, points[^1].Y, mods, right);
        }

        public Script Stroke(params (double X, double Y)[] points) => Stroke("", false, points);
        public Script Key(string key, string mods = "") => Add("key", new JsonObject { ["key"] = key, ["mods"] = mods });
        public Script Shortcut(string key, string mods = "") => Add("shortcut", new JsonObject { ["key"] = key, ["mods"] = mods });
        public Script Set(string key, JsonNode value) => Add("set", new JsonObject { ["key"] = key, ["value"] = value });
        public Script Tool(ToolId id) => Add("tool", new JsonObject { ["id"] = id.ToString() });
        public Script Fg(uint c) => Add("fg", new JsonObject { ["color"] = Hex(c) });
        public Script Bg(uint c) => Add("bg", new JsonObject { ["color"] = Hex(c) });
        public Script SelectRect(int l, int t, int r, int b) => Add("selectRect", new JsonObject { ["rect"] = new JsonArray(l, t, r, b) });
        public Script Layer(string name) => Add("layer", new JsonObject { ["name"] = name });
        public Script LayerFlags(string name, bool visible, bool locked) => Add("layerFlags", new JsonObject { ["name"] = name, ["visible"] = visible, ["locked"] = locked });
        public Script Zoom(double zoom, double ax = 0, double ay = 0) => Add("zoom", new JsonObject { ["zoom"] = zoom, ["ax"] = ax, ["ay"] = ay });
        public Script Update() => Add("update");
        public Script Cancel() => Add("cancel");
        public Script Undo() => Add("undo");
        public Script Seed(int seed) => Add("seed", new JsonObject { ["seed"] = seed });
        public Script Tick(int count = 1) => Add("tick", new JsonObject { ["count"] = count });
        public Script Tile(int tile) => Add("tile", new JsonObject { ["tile"] = tile });
        public Script Guide(bool vertical, int position) => Add("guide", new JsonObject { ["vertical"] = vertical, ["position"] = position });
        public Script CustomTip(params (int X, int Y)[] points) => Add("customTip", new JsonObject { ["points"] = new JsonArray([.. points.Select(p => (JsonNode)new JsonArray(p.X, p.Y))]) });
        public Script Paste(int x, int y, int w, int h, uint seed) => Add("paste", new JsonObject { ["x"] = x, ["y"] = y, ["w"] = w, ["h"] = h, ["seed"] = seed });
        public Script CommitFloating() => Add("commitFloating");
        public Script Frame(int frame) => Add("frame", new JsonObject { ["frame"] = frame });
        public Script Snap() => Add("snap");
        /// <summary>A menu or keyboard command, as the window runs it (`Execute`).</summary>
        public Script Command(string id) => Add("command", new JsonObject { ["id"] = id });
        /// <summary>`EditorCommands.ReplacePaletteColor`, as the Palette panel's swatch menu runs it.</summary>
        public Script ReplacePalette(int index, uint color) => Add("replacePalette", new JsonObject { ["index"] = index, ["color"] = Hex(color) });
        /// <summary>Selects frames `from` to `to` in the timeline with `active` the active one.</summary>
        public Script Range(int from, int to, int active) => Add("range", new JsonObject { ["from"] = from, ["to"] = to, ["active"] = active });
    }

    // ------------------------------------------------------------------ fixtures

    private static Sprite Blank() => Sprite.Create(16, 16, "Blank", "Layer 1", 0);

    /// <summary>16x16: "Layer 1" in 4x4 blocks of three colours with a transparent hole and some noise; "Top" above it,
    /// translucent, over the right half; a grey ramp palette for the Shade tool; two frames.</summary>
    private static Sprite Blocks()
    {
        Rng rng = new(41);
        Sprite s = Sprite.Create(16, 16, "Blocks", "Layer 1", 0);
        PixelLayer layer = s.PixelLayers.First();
        PixelBuffer b = s.GetWritable(layer, 0);
        uint[] colors = [0xFF204080, 0xFFE0C040, 0xFF40A060];
        for (int y = 0; y < 16; y++)
            for (int x = 0; x < 16; x++) b[x, y] = colors[(x / 4 + y / 4 * 2) % 3];
        for (int i = 0; i < 10; i++) b[rng.Int(16), rng.Int(16)] = rng.CoarseColor();
        for (int y = 6; y < 9; y++)
            for (int x = 6; x < 9; x++) b[x, y] = 0;
        b[1, 1] = 0x80FF0000;
        PixelLayer top = s.CreatePixelLayer("Top");
        top.Opacity = 180;
        s.AddLayer(top, layer);
        PixelBuffer t = s.GetWritable(top, 0);
        for (int y = 2; y < 14; y++)
            for (int x = 9; x < 15; x++) t[x, y] = (x + y) % 3 == 0 ? 0xFFF02020 : 0;
        s.Palette = [0x00000000, 0xFF000000, 0xFF404040, 0xFF808080, 0xFFC0C0C0, 0xFFFFFFFF, 0xFF204080, 0xFFE0C040, 0xFF40A060];
        s.InsertFrame(1, 0);
        s.ActiveLayer = layer;
        return s;
    }

    /// <summary>16x12: "Map", a tilemap layer with 4x4 tiles drawn from blocks, under a plain "Paint" layer.</summary>
    private static Sprite Tiles()
    {
        Sprite s = Sprite.Create(16, 12, "Tiles", "Paint", 0);
        PixelLayer paint = s.PixelLayers.First();
        PixelLayer map = s.CreatePixelLayer("Map");
        map.Tileset = new Tileset(4, 4);
        s.InsertLayer(map, s.Root, 0);
        PixelBuffer b = s.GetWritable(map, 0);
        for (int y = 0; y < 12; y++)
            for (int x = 0; x < 16; x++)
            {
                int cell = x / 4 + y / 4 * 4;
                b[x, y] = cell % 5 == 0 ? 0 : cell % 2 == 0 ? 0xFF3060C0 : (x + y) % 2 == 0 ? 0xFFC06030 : 0xFF203040;
            }
        Tilemaps.Sync(s, true);
        s.ActiveLayer = paint;
        return s;
    }

    // ------------------------------------------------------------------ scenarios

    private static IEnumerable<(string Name, string Fixture, Script Script)> Scenarios()
    {
        Script S() => new();
        uint red = 0xFFE02020, blue = 0xFF2040E0;

        // Pencil
        yield return ("pencil_click", "blank", S().Fg(red).Stroke((3.2, 4.7)));
        yield return ("pencil_pixel_perfect", "blank", S().Fg(red).Stroke((1.5, 1.5), (2.5, 1.5), (3.5, 2.5), (4.5, 2.5), (4.5, 3.5), (6.5, 7.5), (2.5, 12.5)));
        yield return ("pencil_no_pixel_perfect", "blank", S().Set("PixelPerfect", false).Stroke((1.5, 1.5), (2.5, 1.5), (3.5, 2.5), (4.5, 2.5), (4.5, 3.5), (6.5, 7.5)));
        yield return ("pencil_round_3", "blank", S().Set("BrushSize", 3).Stroke((4.5, 4.5), (11.5, 6.5)));
        yield return ("pencil_square_4", "blank", S().Set("BrushSize", 4).Set("BrushRound", false).Stroke((4.5, 4.5), (11.5, 9.5)));
        yield return ("pencil_shift_line", "blank", S().Stroke((2.5, 2.5)).Snap().Stroke("S", false, (13.5, 9.5)));
        yield return ("pencil_right_opacity", "blocks", S().Bg(blue).Set("Opacity", 40).Stroke("", true, (0.5, 0.5), (15.5, 3.5)));
        yield return ("pencil_inks", "blocks", S().Fg(0x80FF00FF).Set("Ink", "Replace").Stroke((0.5, 2.5), (15.5, 2.5))
            .Set("Ink", "LockAlpha").Stroke((0.5, 7.5), (15.5, 7.5)).Set("Ink", "Behind").Stroke((0.5, 1.5), (15.5, 1.5)));
        yield return ("pencil_pattern_symmetry", "blank", S().Set("BrushSize", 3).Set("Pattern", "Checker").Set("Symmetry", "Both").Stroke((2.5, 3.5), (6.5, 5.5)));
        yield return ("pencil_tiled", "blank", S().Set("Tiled", "Both").Set("BrushSize", 2).Stroke((14.5, 14.5), (17.5, 15.5), (18.5, 19.5)));
        yield return ("pencil_lock_palette", "blocks", S().Fg(0xFF7A7A7A).Set("LockToPalette", true).Stroke((0.5, 4.5), (5.5, 4.5)));
        yield return ("pencil_selection_clip", "blank", S().SelectRect(4, 4, 10, 10).Set("BrushSize", 2).Stroke((0.5, 0.5), (15.5, 15.5)));
        yield return ("pencil_locked_layer", "blocks", S().LayerFlags("Layer 1", true, true).Stroke((3.5, 3.5)));
        yield return ("pencil_hidden_layer", "blocks", S().LayerFlags("Layer 1", false, false).Stroke((3.5, 3.5)));
        yield return ("pencil_custom_tip", "blank", S().CustomTip((0, 0), (2, 0), (1, 1), (-1, 2)).Stroke((5.5, 5.5), (9.5, 6.5)));
        yield return ("pencil_second_frame_cancel", "blocks", S().Frame(1).Down(3.5, 3.5).Drag(8.5, 9.5).Snap().Cancel().Snap().Stroke((10.5, 10.5)));
        yield return ("pencil_nothing_changed", "blocks", S().Fg(0xFF204080).Stroke((0.5, 0.5)));

        // Eraser, spray, shade, colour replace
        yield return ("eraser", "blocks", S().Tool(ToolId.Eraser).Set("EraserSize", 3).Set("Opacity", 60).Stroke((0.5, 0.5), (12.5, 9.5)));
        yield return ("spray", "blank", S().Tool(ToolId.Spray).Seed(7).Fg(red).Down(8.5, 8.5).Tick(2).Drag(4.5, 10.5).Tick(1).Up(4.5, 10.5));
        yield return ("spray_radius", "blank", S().Tool(ToolId.Spray).Seed(123).Set("SprayRadius", 3).Set("SprayDensity", 60).Down(2.5, 2.5).Tick(3).Up(2.5, 2.5));
        yield return ("shade", "blocks", S().Tool(ToolId.Shade).Set("BrushSize", 2).Stroke((0.5, 0.5), (15.5, 15.5)).Stroke("", true, (15.5, 0.5), (0.5, 15.5)));
        yield return ("color_replace", "blocks", S().Tool(ToolId.ColorReplace).Fg(red).Bg(0xFFE0C040).Set("BrushSize", 5).Stroke((0.5, 6.5), (15.5, 6.5))
            .Set("FillTolerance", 80).Stroke("", true, (6.5, 0.5), (6.5, 15.5)));

        // Bucket
        yield return ("bucket", "blocks", S().Tool(ToolId.Bucket).Fg(red).Down(4.5, 0.5).Up(4.5, 0.5));
        yield return ("bucket_global_diagonal", "blocks", S().Tool(ToolId.Bucket).Fg(red).Set("FillContiguous", false).Down(0.5, 0.5).Up(0.5, 0.5)
            .Set("FillContiguous", true).Set("FillDiagonal", true).Set("FillTolerance", 120).Fg(blue).Down(7.5, 7.5).Up(7.5, 7.5));
        yield return ("bucket_all_layers_selection", "blocks", S().Tool(ToolId.Bucket).SelectRect(2, 2, 14, 14).Set("FillAllLayers", true).Set("Pattern", "Dots").Bg(blue)
            .Down(12.5, 4.5, "", true).Up(12.5, 4.5, "", true).Down(40, 4).Up(40, 4));

        // Gradient
        yield return ("gradient_linear", "blank", S().Tool(ToolId.Gradient).Fg(red).Bg(blue).Stroke((1.5, 2.5), (9.5, 5.5), (14.5, 12.5)));
        yield return ("gradient_radial_options", "blank", S().Tool(ToolId.Gradient).Fg(red).Set("GradientRadial", true).Set("GradientDither", "None").Set("GradientToTransparent", true)
            .Stroke((8.5, 8.5), (14.5, 8.5)).Set("GradientRadial", false).Set("GradientDither", "Bayer8").Stroke("S", true, (0.5, 0.5), (12.5, 3.5)));

        // Eyedropper
        yield return ("eyedropper", "blocks", S().Tool(ToolId.Eyedropper).Update().Down(10.5, 3.5).Drag(12.5, 4.5).Up(12.5, 4.5).Snap()
            .Set("EyedropperAllLayers", false).Down(12.5, 4.5, "", true).Up(12.5, 4.5, "", true).Snap().Stroke((7.5, 7.5)).Stroke((30, 30)));

        // Shapes
        yield return ("line", "blank", S().Tool(ToolId.Line).Fg(red).Stroke((1.5, 1.5), (8.5, 3.5), (13.5, 6.5)).Stroke("S", false, (2.5, 14.5), (14.5, 9.5)));
        yield return ("line_snap_guides", "blank", S().Tool(ToolId.Line).Set("SnapToGrid", true).Set("GridWidth", 4).Set("GridHeight", 5).Stroke((1.5, 1.5), (9.5, 7.5))
            .Set("SnapToGrid", false).Set("ShowRulers", true).Zoom(2).Guide(true, 12).Guide(false, 3).Stroke((10.5, 13.5), (5.5, 4.5)));
        yield return ("rectangle", "blank", S().Tool(ToolId.Rectangle).Fg(red).Stroke((1.5, 1.5), (6.5, 4.5)).Set("ShapeFilled", true).Stroke("S", false, (8.5, 2.5), (13.5, 5.5))
            .Stroke("C", false, (5.5, 11.5), (7.5, 13.5)).Stroke("SC", false, (12.5, 12.5), (14.5, 15.5)));
        yield return ("ellipse", "blank", S().Tool(ToolId.Ellipse).Fg(red).Stroke((1.5, 1.5), (12.5, 8.5)).Set("ShapeFilled", true).Set("BrushSize", 2).Stroke("C", false, (8.5, 11.5), (12.5, 14.5)));
        yield return ("shape_status_cancel", "blank", S().Tool(ToolId.Rectangle).Down(2.5, 2.5).Drag(9.5, 6.5).Snap().Cancel());
        yield return ("curve", "blank", S().Tool(ToolId.Curve).Fg(red).Down(1.5, 13.5).Drag(8.5, 9.5).Drag(14.5, 13.5).Up(14.5, 13.5).Snap()
            .Hover(8.5, 2.5).Snap().Down(7.5, 1.5).Up(7.5, 1.5));
        yield return ("curve_click_escape", "blank", S().Tool(ToolId.Curve).Stroke((3.5, 3.5)).Down(1.5, 1.5).Drag(12.5, 2.5, "S").Up(12.5, 2.5).Key("Escape").Snap());
        yield return ("contour", "blank", S().Tool(ToolId.Contour).Fg(red).Stroke((2.5, 2.5), (12.5, 3.5), (13.5, 12.5), (4.5, 10.5)).Set("ShapeFilled", true)
            .Stroke((1.5, 14.5), (8.5, 12.5), (14.5, 15.5)));

        // Selections
        yield return ("rect_select_modes", "blank", S().Tool(ToolId.RectSelect).Stroke((1.2, 1.4), (6.6, 5.5)).Stroke("S", false, (4.1, 3.9), (10.5, 8.2))
            .Stroke("A", false, (5, 2), (8, 12)).Stroke("SA", false, (0, 0), (9, 7)).Snap().Stroke((12, 12)));
        yield return ("rect_select_square_move", "blank", S().Tool(ToolId.RectSelect).Down(2, 2).Drag(6, 9, "S").Up(6, 9, "S").Snap()
            .Stroke((3.5, 3.5), (7.5, 1.5)).Snap().Stroke((7.5, 3.5)));
        yield return ("ellipse_select", "blank", S().Tool(ToolId.EllipseSelect).Set("SelectionMode", "Add").Stroke((1, 1), (11, 7)).Stroke((5, 6), (15, 15)));
        yield return ("lasso", "blank", S().Tool(ToolId.Lasso).Stroke((2.5, 2.5), (12.5, 3.5), (12.5, 3.7), (10.5, 13.5), (3.5, 9.5)).Snap().Stroke("A", false, (4.5, 4.5), (9.5, 5.5), (6.5, 9.5))
            .Snap().Stroke((1.5, 1.5), (2.5, 2.5)));
        yield return ("polygon_lasso", "blank", S().Tool(ToolId.PolygonLasso).Stroke((2.5, 2.5)).Hover(9.5, 3.5).Stroke((12.5, 3.5)).Stroke("S", false, (12.5, 13.5)).Key("Back")
            .Stroke((11.5, 12.5)).Stroke((2.5, 3.5)).Snap().Stroke((1.5, 1.5)).Stroke((8.5, 1.5)).Stroke((8.5, 8.5)).Double(8.5, 8.5).Snap()
            .Stroke((10.5, 10.5)).Stroke((14.5, 10.5)).Stroke((14.5, 14.5)).Key("Enter"));
        yield return ("magic_wand", "blocks", S().Tool(ToolId.MagicWand).Stroke((4.5, 0.5)).Snap().Set("WandContiguous", false).Stroke("S", false, (0.5, 0.5)).Snap()
            .Set("WandAllLayers", true).Set("WandTolerance", 60).Stroke("A", false, (10.5, 3.5)).Stroke((99, 3)));

        // Move
        yield return ("move_cel", "blocks", S().Tool(ToolId.Move).Down(5.5, 5.5).Drag(7.2, 4.4).Drag(8.6, 6.1).Up(8.6, 6.1).Snap().Key("Enter"));
        yield return ("move_selection_copy", "blocks", S().SelectRect(0, 0, 6, 5).Tool(ToolId.Move).Down(2.5, 2.5, "A").Drag(9.5, 3.5, "S").Up(9.5, 3.5).Snap()
            .Key("Right").Key("Down", "S").Snap().Tool(ToolId.Pencil));
        yield return ("move_scale_rotate", "blocks", S().SelectRect(4, 4, 12, 10).Zoom(8).Tool(ToolId.Move).Key("Left").Snap()
            .Down(11.02, 10.0).Drag(14.4, 12.6).Up(14.4, 12.6).Snap().Down(3.03, 3.98).Drag(1.2, 2.4, "S").Up(1.2, 2.4).Snap()
            .Down(7.5, 0.0).Drag(12.5, 4.0).Up(12.5, 4.0).Snap().Down(8, 7).Drag(9, 9, "S").Up(9, 9));
        yield return ("move_rotate_shift_smooth", "blocks", S().SelectRect(2, 2, 10, 8).Zoom(4).Tool(ToolId.Move).Key("Up")
            .Down(5.0, -4.5).Drag(12.0, 1.0, "S").Up(12.0, 1.0).Snap().Set("SmoothRotation", false).Key("Right").Snap().Key("Escape"));
        yield return ("move_commit_outside", "blocks", S().Tool(ToolId.Move).Down(3.5, 3.5).Drag(4.5, 3.5).Up(4.5, 3.5).Down(40, 40).Up(40, 40).Snap().Key("Escape").Key("Enter"));
        yield return ("move_snap", "blocks", S().SelectRect(1, 1, 5, 5).Set("SnapToGrid", true).Set("GridWidth", 4).Set("GridHeight", 4).Tool(ToolId.Move)
            .Down(2.5, 2.5).Drag(4.8, 3.1).Up(4.8, 3.1));
        yield return ("move_empty_cel", "blank", S().Tool(ToolId.Move).Down(3.5, 3.5).Up(3.5, 3.5).Snap().Key("Left"));
        yield return ("paste_text", "blocks", S().Paste(3, 5, 4, 3, 77).Snap().Down(4.5, 6.5).Drag(9.5, 1.5).Up(9.5, 1.5).Snap().Tool(ToolId.Line));
        yield return ("text_tool_press", "blank", S().Tool(ToolId.Text).Down(4.5, 4.5).Up(4.5, 4.5));

        // Tile stamp
        yield return ("tile_stamp_no_tilemap", "tiles", S().Tool(ToolId.TileStamp).Stroke((2.5, 2.5)));
        yield return ("tile_stamp", "tiles", S().Layer("Map").Tool(ToolId.TileStamp).Tile(2).Hover(5.5, 5.5).Snap().Stroke((0.5, 0.5), (5.5, 0.5), (9.5, 4.5), (10.5, 4.5))
            .Snap().Stroke("", true, (13.5, 9.5)).Stroke("A", false, (6.5, 6.5)).Snap().Stroke("S", false, (1.5, 9.5)));
        yield return ("tile_stamp_fill_cancel", "tiles", S().Layer("Map").Tool(ToolId.TileStamp).Tile(9).Stroke("S", false, (0.5, 0.5)).Down(5.5, 5.5).Drag(9.5, 9.5).Cancel()
            .Snap().Tile(0).Stroke("S", true, (1.5, 9.5)));

        // Slices
        yield return ("slices", "blank", S().Tool(ToolId.Slice).Stroke((1.2, 1.4), (6.6, 5.5)).Stroke((8, 2), (20, 9)).Snap().Stroke((3.5, 3.5), (9.5, 9.5)).Snap()
            .Double(9.5, 9.5).Key("Delete").Snap().Stroke((4, 4)).Undo().Snap());
        yield return ("slices_undo_lost", "blank", S().Tool(ToolId.Slice).Stroke((2, 2), (9, 9)).Stroke((3.5, 3.5), (4.5, 5.5)).Undo().Key("Delete").Snap().Tool(ToolId.Pencil).Tool(ToolId.Slice));

        // View tools and shortcuts
        yield return ("hand_zoom", "blocks", S().Tool(ToolId.Zoom).Down(4.5, 4.5).Up(4.5, 4.5).Down(4.5, 4.5).Up(4.5, 4.5).Snap().Down(2.5, 2.5, "A").Up(2.5, 2.5, "A").Snap()
            .Down(1, 1, "", true).Tool(ToolId.Hand).Down(3, 3).Drag(5.5, 4.25).Drag(-80, -90).Up(-80, -90));
        yield return ("shortcuts", "blank", S().Shortcut("U").Shortcut("U", "S").Shortcut("U").Shortcut("U").Snap().Shortcut("M", "C").Shortcut("X").Shortcut("V"));

        // Commands that change only the document (`EditorCommands`)
        yield return ("commands_fill_clear", "blocks", S().Fg(0xFF3080C0).SelectRect(2, 3, 9, 11).Command("edit.fill").Snap().Fg(0xFFE04020).Command("edit.stroke").Snap()
            .Command("select.inverse").Command("edit.clear").Snap().Command("select.none").Command("edit.fill").Snap().Command("edit.clear").Snap().Command("edit.undo")
            .Command("edit.undo").Command("edit.redo").Snap());
        yield return ("commands_transform", "blocks", S().Command("edit.flipHorizontal").Snap().Command("edit.rotate180").Snap().Command("edit.rotateCW").Snap()
            .SelectRect(1, 1, 7, 5).Command("edit.flipVertical").Snap().SelectRect(3, 2, 12, 9).Command("edit.rotateCCW").Snap().Paste(2, 2, 5, 3, 7)
            .Command("edit.flipHorizontal").Command("edit.rotateCW").Snap().Command("edit.transform").Snap().CommitFloating().Command("edit.transform").Snap());
        yield return ("commands_shift", "blocks", S().Command("edit.shiftLeft").Command("edit.shiftUp").Snap().SelectRect(4, 4, 11, 9).Command("edit.shiftRight")
            .Command("edit.shiftRight").Command("edit.shiftDown").Snap().Layer("Top").Command("edit.shiftLeft").Snap());
        yield return ("commands_select", "blocks", S().Command("select.all").Snap().Command("select.inverse").Snap().Command("select.none").Command("select.inverse").Snap()
            .Fg(0xFFFFFFFF).Command("select.byColor").Snap().Command("select.celContent").Snap().Layer("Top").Command("select.celContent").Snap().Command("select.none")
            .Fg(0xFF123456).Command("select.byColor").Snap());
        yield return ("commands_misc", "blocks", S().Fg(0xFF102030).Bg(0xFF405060).Command("color.swap").Snap().Command("color.default").Snap().Command("tool.brushLarger")
            .Command("tool.brushLarger").Tool(ToolId.Eraser).Command("tool.brushSmaller").Command("tool.brushLarger").Command("tool.brushLarger").Snap()
            .Set("BrushSize", 64).Tool(ToolId.Pencil).Command("tool.brushLarger").Set("EraserSize", 1).Tool(ToolId.Eraser).Command("tool.brushSmaller").Snap()
            .Command("layer.above").Snap().Command("layer.above").Command("layer.below").Snap().Command("layer.below").Command("layer.below").Snap()
            .Command("frame.next").Snap().Command("frame.next").Snap().Command("frame.previous").Command("frame.previous").Snap().Command("frame.last").Command("frame.first").Snap());
        yield return ("commands_sprite", "blocks", S().SelectRect(3, 2, 13, 11).Command("sprite.crop").Snap().Command("edit.undo").Command("sprite.trim").Snap()
            .Command("sprite.rotateCW").Snap().Command("sprite.rotate180").Command("sprite.flipHorizontal").Command("sprite.flipVertical").Snap().Command("sprite.rotateCCW").Snap());
        yield return ("commands_layers", "blocks", S().Command("layer.new").Command("layer.new").Snap().Command("layer.newGroup").Snap().Command("layer.moveUp").Snap()
            .Command("layer.moveDown").Command("layer.moveDown").Snap().Command("layer.moveToTop").Snap().Command("layer.moveToBottom").Snap().Layer("Top").Command("layer.moveDown")
            .Command("layer.moveDown").Snap().Command("layer.duplicate").Snap().Command("layer.visible").Command("layer.lock").Command("layer.reference").Snap()
            .Command("layer.lock").Command("layer.mergeDown").Snap().Command("layer.delete").Snap().Command("layer.flatten").Snap());
        yield return ("commands_layers_selection", "blocks", S().SelectRect(2, 2, 9, 7).Command("layer.viaCopy").Snap().Layer("Layer 1").Command("layer.viaCut").Snap()
            .Command("layer.newGroup").Command("layer.mergeDown").Snap().Command("layer.mergeDown").Snap());
        yield return ("commands_frames", "blocks", S().Command("frame.new").Snap().Command("frame.newEmpty").Snap().Command("frame.newLinked").Snap().Command("cel.unlink").Snap()
            .Command("frame.moveLeft").Snap().Command("frame.moveRight").Command("frame.moveRight").Snap().Command("cel.clear").Snap().Frame(1).Command("frame.delete").Snap()
            .Command("frame.reverse").Command("frame.removeTag").Snap());
        yield return ("commands_palette", "blocks", S().Fg(0xFF123456).Command("palette.addForeground").Command("palette.addForeground").Snap().Command("palette.sortHue").Snap()
            .Command("palette.sortBrightness").Snap().Command("palette.sortSaturation").Command("palette.reverse").Snap().Command("palette.removeForeground").Snap()
            .Command("palette.fromSprite").Snap().Command("palette.addForeground").Command("palette.removeUnused").Snap());
        yield return ("commands_effects", "blocks", S().Command("fx.invert").Snap().SelectRect(4, 4, 12, 12).Command("fx.grayscale").Snap().Layer("Top").Command("fx.invert").Snap());
        yield return ("commands_tiles", "tiles", S().Layer("Map").Command("tiles.removeUnused").Snap().Command("layer.convertToPixels").Snap().Command("tiles.removeUnused").Snap());
        yield return ("commands_range", "blocks", S().Command("frame.new").Range(0, 1, 0).Command("cel.link").Snap().Command("cel.unlink").Snap().Command("frame.moveRight").Snap()
            .Command("frame.reverse").Snap().Command("fx.invert").Command("edit.shiftLeft").Snap().Command("cel.clear").Snap().Command("frame.delete").Snap());
        yield return ("commands_copy_frames", "blocks", S().Range(0, 1, 1).Command("frame.copy").Snap().Command("frame.paste").Snap().Frame(0).Command("frame.paste").Snap()
            .Command("layer.new").Command("frame.copy").Command("frame.paste").Snap());
        yield return ("commands_copy_frames_tilemap", "tiles", S().Command("frame.copy").Layer("Map").Command("frame.paste").Snap());
        yield return ("palette_replace", "blocks", S().Fg(0xFF808080).Command("palette.addForeground").Command("palette.fromSprite").Snap().ReplacePalette(0, 0xFF20C040).Snap()
            .LayerFlags("Top", true, true).ReplacePalette(1, 0x8010A0F0).Snap().ReplacePalette(1, 0x8010A0F0).Snap());
        yield return ("commands_pending", "blocks", S().Tool(ToolId.Curve).Stroke((1.5, 1.5), (12.5, 12.5)).Command("color.swap").Snap().Command("edit.fill").Snap()
            .SelectRect(2, 2, 6, 6).Paste(8, 8, 3, 3, 5).Command("edit.fill").Snap().Command("select.none").Command("edit.stroke").Snap());
    }

    // ------------------------------------------------------------------ running

    private static KeyModifiers Mods(string? text)
    {
        KeyModifiers m = KeyModifiers.None;
        foreach (char c in text ?? "")
        {
            m |= c switch { 'S' => KeyModifiers.Shift, 'C' => KeyModifiers.Control, 'A' => KeyModifiers.Alt, _ => KeyModifiers.None };
        }
        return m;
    }

    private static ToolPointer PointerOf(JsonObject step)
    {
        double fx = step["fx"]!.GetValue<double>(), fy = step["fy"]!.GetValue<double>();
        return new ToolPointer((int)Math.Floor(fx), (int)Math.Floor(fy), fx, fy, step["right"]!.GetValue<bool>(), Mods((string?)step["mods"]));
    }

    private static void SetSetting(EditorSettings settings, string key, JsonNode value)
    {
        PropertyInfo property = typeof(EditorSettings).GetProperty(key) ?? throw new InvalidOperationException($"No setting {key}");
        object converted = property.PropertyType.IsEnum ? Enum.Parse(property.PropertyType, value.GetValue<string>())
            : property.PropertyType == typeof(bool) ? value.GetValue<bool>()
            : property.PropertyType == typeof(int) ? value.GetValue<int>()
            : throw new InvalidOperationException($"Unsupported setting type for {key}");
        property.SetValue(settings, converted);
    }

    private static readonly FieldInfo StatusField = typeof(PixelEditorWindow).GetField("_statusOverride", BindingFlags.NonPublic | BindingFlags.Instance)!;

    private static JsonObject Snapshot(PixelEditorWindow w)
    {
        Sprite sprite = w.Sprite!;
        Floating? f = w.Floating;
        SliceTool slices = (SliceTool)w.Tools.Get(ToolId.Slice);
        return new JsonObject
        {
            ["sprite"] = OpsScenarios.Dump(sprite),
            ["fg"] = Hex(w.ForegroundColor),
            ["bg"] = Hex(w.BackgroundColor),
            ["status"] = (string?)StatusField.GetValue(w),
            ["tool"] = w.Tools.Active.Id.ToString(),
            ["pending"] = w.Tools.Active.HasPendingEdit,
            ["recent"] = Colors(w.Settings.RecentColors),
            ["selected_tile"] = w.SelectedTile,
            ["zoom"] = w.View!.Zoom,
            ["pan"] = new JsonArray(w.View.PanX, w.View.PanY),
            ["slice"] = slices.Selected is Slice s && sprite.Slices.Contains(s) ? sprite.Slices.IndexOf(s) : null,
            ["floating"] = f == null ? null : new JsonObject
            {
                ["x"] = f.X,
                ["y"] = f.Y,
                ["w"] = f.Width,
                ["h"] = f.Height,
                ["angle"] = f.Angle,
                ["flip"] = new JsonArray(f.FlipX, f.FlipY),
                ["selects"] = f.Selects,
                ["name"] = f.HistoryName,
                ["source"] = Buffer(f.Source),
                ["base"] = Buffer(f.Base),
            },
        };
    }

    private static JsonArray Run(string fixture, JsonArray steps)
    {
        string settings = Path.Combine(_settingsFolder, Guid.NewGuid().ToString("N"), "PixelEditor.json");
        Directory.CreateDirectory(Path.GetDirectoryName(settings)!);
        File.WriteAllText(settings, "{\"AutoSaveMinutes\":0}");
        PixelEditorWindow w = new(new PixelEditorServices { SettingsFilePath = settings });
        w.Show();
        w.OpenSprite(SpriteFile.LoadProject(fixture));
        w.View!.Viewport = new Size(640, 480);
        JsonArray snaps = [];
        foreach (JsonObject step in steps.Cast<JsonObject>())
        {
            ToolBase tool = w.Tools.Active;
            switch ((string)step["op"]!)
            {
                case "down": tool.Down(PointerOf(step)); break;
                case "drag": tool.Move(PointerOf(step)); break;
                case "up": tool.Up(PointerOf(step)); break;
                case "hover": tool.Hover(PointerOf(step)); break;
                case "double":
                    // As the canvas does: a double-click the tool doesn't take is an ordinary press.
                    ToolPointer p = PointerOf(step);
                    if (!tool.DoubleClick(p)) tool.Down(p);
                    break;
                case "key": tool.KeyDown(Enum.Parse<Key>((string)step["key"]!), Mods((string?)step["mods"])); break;
                case "shortcut": w.Tools.HandleShortcut(Enum.Parse<Key>((string)step["key"]!), Mods((string?)step["mods"])); break;
                case "set": SetSetting(w.Settings, (string)step["key"]!, step["value"]!); break;
                case "tool": w.Tools.Select(Enum.Parse<ToolId>((string)step["id"]!)); break;
                case "fg": w.ForegroundColor = uint.Parse((string)step["color"]!, NumberStyles.HexNumber); break;
                case "bg": w.BackgroundColor = uint.Parse((string)step["color"]!, NumberStyles.HexNumber); break;
                case "selectRect":
                    JsonArray r = step["rect"]!.AsArray();
                    w.SetSelection(SelectionMask.FromRect(w.Sprite!.Width, w.Sprite.Height, new SKRectI((int)r[0]!, (int)r[1]!, (int)r[2]!, (int)r[3]!)));
                    break;
                case "layer": w.SetActiveLayer(w.Sprite!.AllLayers.First(l => l.Name == (string)step["name"]!)); break;
                case "layerFlags":
                    Layer layer = w.Sprite!.AllLayers.First(l => l.Name == (string)step["name"]!);
                    layer.Visible = (bool)step["visible"]!;
                    layer.Locked = (bool)step["locked"]!;
                    break;
                case "zoom": w.View.ZoomTo((double)step["zoom"]!, new Point((double)step["ax"]!, (double)step["ay"]!)); break;
                case "update": w.View.Update(w.Settings); break;
                case "cancel": tool.Cancel(); break;
                case "undo":
                    w.Sprite!.History.Undo();
                    w.AfterHistoryChange();
                    break;
                case "seed":
                    typeof(SprayTool).GetField("_random", BindingFlags.NonPublic | BindingFlags.Instance)!.SetValue(w.Tools.Get(ToolId.Spray), new Random((int)step["seed"]!));
                    break;
                case "tick":
                    MethodInfo emit = typeof(SprayTool).GetMethod("Emit", BindingFlags.NonPublic | BindingFlags.Instance)!;
                    for (int i = 0; i < (int)step["count"]!; i++) emit.Invoke(w.Tools.Get(ToolId.Spray), null);
                    break;
                case "tile": w.SelectedTile = (int)step["tile"]!; break;
                case "guide": w.View.Guides.Add(new Guide { Vertical = (bool)step["vertical"]!, Position = (int)step["position"]! }); break;
                case "customTip": w.CustomTip = [.. step["points"]!.AsArray().Select(pt => new SKPointI((int)pt![0]!, (int)pt[1]!))]; break;
                case "paste":
                    Rng rng = new((uint)step["seed"]!);
                    w.PasteFloating(rng.Buffer((int)step["w"]!, (int)step["h"]!), (int)step["x"]!, (int)step["y"]!, ShareX.PixelEditor.Localization.Strings.Tool_Text);
                    break;
                case "commitFloating": w.CommitFloating(); break;
                case "frame": w.GoToFrame((int)step["frame"]!); break;
                case "snap": snaps.Add(Snapshot(w)); break;
                case "range": w.Sprite!.SetRange((int)step["from"]!, (int)step["to"]!, (int)step["active"]!); break;
                case "replacePalette": EditorCommands.ReplacePaletteColor(w, (int)step["index"]!, uint.Parse((string)step["color"]!, NumberStyles.HexNumber)); break;
                case "command":
                    // What the Rust core needs to run it as `Execute` does: the command's flags and whether it can run.
                    EditorCommand command = CommandRegistry.Get((string)step["id"]!)!;
                    step["keepsFloating"] = command.KeepsFloating;
                    step["stopsPlayback"] = command.StopsPlayback;
                    step["can"] = command.CanExecute?.Invoke(w) ?? true;
                    w.Execute(command.Id);
                    break;
                default: throw new InvalidOperationException($"Unknown step {step["op"]}");
            }
        }
        snaps.Add(Snapshot(w));
        w.Hide();
        return snaps;
    }

    public static Golden ToolChecks(string output)
    {
        // The tools read English strings (history names, status messages) as the Rust tests do.
        CultureInfo.DefaultThreadCurrentUICulture = CultureInfo.InvariantCulture;
        CultureInfo.CurrentUICulture = CultureInfo.InvariantCulture;
        ShareX.PixelEditor.Localization.Strings.Culture = CultureInfo.InvariantCulture;
        AppBuilder.Configure<ShareXAvaloniaApplication>().UseHeadless(new AvaloniaHeadlessPlatformOptions { UseHeadlessDrawing = true }).SetupWithoutStarting();
        _settingsFolder = Path.Combine(Path.GetTempPath(), "pixel-editor-ref-tools-" + Environment.ProcessId);

        string folder = Path.Combine(output, "tools");
        Directory.CreateDirectory(folder);
        foreach ((string name, Sprite sprite) in new[] { ("blank", Blank()), ("blocks", Blocks()), ("tiles", Tiles()) })
        {
            SpriteFile.SaveProject(sprite, Path.Combine(folder, name + ".sxpixel"));
        }

        Golden g = new("tools");
        foreach ((string name, string fixture, Script script) in Scenarios())
        {
            JsonArray snaps = Run(Path.Combine(folder, fixture + ".sxpixel"), script.Steps);
            g.Add(name, new JsonObject { ["fixture"] = fixture, ["steps"] = script.Steps.DeepClone(), ["snaps"] = snaps });
        }
        try
        {
            Directory.Delete(_settingsFolder, true);
        }
        catch (IOException)
        {
        }
        return g;
    }
}
