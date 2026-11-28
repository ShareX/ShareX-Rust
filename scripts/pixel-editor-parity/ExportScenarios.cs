using System.Text.Json.Nodes;
using ShareX.PixelEditor.Core;
using static PixelEditorRef.Golden;

namespace PixelEditorRef;

/// <summary>PE-04 part 5b: exporting frames, animations (GIF, APNG, image sequences) and sprite sheets.</summary>
public static class ExportScenarios
{
    /// <summary>The sprites exported: three of the golden projects, opened again, and two images made into sprites.</summary>
    public static List<(string Name, Sprite Sprite)> Sprites(string goldenFolder)
    {
        string folder = Path.Combine(goldenFolder, "projects");
        List<(string, Sprite)> sprites = [];
        foreach (string name in new[] { "layers", "frames", "tilemap" })
            sprites.Add((name, SpriteFile.LoadProject(Path.Combine(folder, name + SpriteFile.ProjectExtension))));
        Rng rng = new(29);
        // More than 255 colours, so the GIF palette is reduced; translucent and transparent pixels.
        sprites.Add(("colors", Sprite.FromBuffer(rng.Buffer(24, 20), "Colors", "Layer 1")));
        // A few colours, with ties.
        sprites.Add(("coarse", Sprite.FromBuffer(rng.Buffer(9, 7, true), "Coarse", "Layer 1")));
        return sprites;
    }

    /// <summary>A buffer as its size and the 64-bit FNV-1a hash of its pixels (little-endian), for images too large to
    /// keep whole.</summary>
    public static string Hash(PixelBuffer b)
    {
        ulong hash = 0xCBF29CE484222325;
        foreach (uint p in b.Pixels)
            for (int shift = 0; shift < 32; shift += 8)
            {
                hash ^= (p >> shift) & 0xFF;
                hash *= 0x100000001B3;
            }
        return $"{b.Width}x{b.Height}:{hash:X16}";
    }

    public static List<int> AllFrames(Sprite sprite) => [.. Enumerable.Range(0, sprite.Frames.Count)];

    /// <summary>The frames a sheet is made of: every frame, then some again, so duplicates can merge.</summary>
    public static List<int> SheetFrames(Sprite sprite)
    {
        List<int> frames = AllFrames(sprite);
        frames.AddRange(frames.Take(2));
        return frames;
    }

    /// <summary>The sheet options checked, by name: every layout, trimmed and not, merged and not, padded, scaled.</summary>
    public static List<(string Name, ExportOptions Options)> SheetOptions(Sprite sprite)
    {
        ExportOptions Make(SheetLayout layout, bool trim = false, bool merge = false, int padding = 0, int spacing = 0, int scale = 1, int columns = 3) =>
            new() { Frames = SheetFrames(sprite), Layout = layout, Trim = trim, MergeDuplicates = merge, Padding = padding, Spacing = spacing, Scale = scale, Columns = columns };
        return
        [
            ("horizontal", Make(SheetLayout.Horizontal)),
            ("vertical-padded", Make(SheetLayout.Vertical, padding: 2, spacing: 1)),
            ("grid", Make(SheetLayout.Grid, merge: true)),
            ("grid-wide", Make(SheetLayout.Grid, columns: 50, spacing: 3)),
            ("grid-trim", Make(SheetLayout.Grid, trim: true, merge: true, padding: 1, spacing: 2)),
            ("horizontal-trim-scaled", Make(SheetLayout.Horizontal, trim: true, scale: 2)),
            ("packed", Make(SheetLayout.Packed, trim: true)),
            ("packed-merged", Make(SheetLayout.Packed, trim: true, merge: true, padding: 3, spacing: 1)),
            ("packed-untrimmed", Make(SheetLayout.Packed, scale: 2, spacing: 2)),
        ];
    }

    public static Golden ExportChecks(string goldenFolder)
    {
        Golden g = new("export");
        string files = Path.Combine(goldenFolder, "export");
        Directory.CreateDirectory(files);
        string temp = Path.Combine(Path.GetTempPath(), "pixel-editor-export-" + Guid.NewGuid().ToString("N"));
        Directory.CreateDirectory(temp);
        try
        {
            JsonObject render = [], plans = [], sheets = [];
            foreach ((string name, Sprite sprite) in Sprites(goldenFolder))
            {
                bool small = sprite.Width * sprite.Height <= 100;
                // Every frame as exported: at 1x, enlarged by repeating pixels, with the pixel art scaler, and with one layer
                // left out.
                JsonObject frames = [];
                List<(string Variant, ExportOptions Options)> variants = [("1x", new ExportOptions())];
                if (small)
                {
                    variants.Add(("3x", new ExportOptions { Scale = 3 }));
                    variants.Add(("smooth-2x", new ExportOptions { Scale = 2, SmoothScale = true }));
                }
                variants.Add(("no-top", new ExportOptions { LayerFilter = l => l.Name != "Top" }));
                foreach ((string variant, ExportOptions options) in variants)
                    frames[variant] = new JsonArray([.. AllFrames(sprite).Select(f => (JsonNode)Buffer(SpriteFile.RenderFrame(sprite, f, options)))]);
                render[name] = frames;

                // The animation and the first frame as files.
                ExportOptions all = new() { Frames = AllFrames(sprite) };
                SpriteFile.ExportGif(sprite, Path.Combine(files, name + ".gif"), all);
                SpriteFile.ExportApng(sprite, Path.Combine(files, name + ".apng.png"), all);
                SpriteFile.ExportImage(sprite, Path.Combine(files, name + ".still.gif"), 0, new ExportOptions());
                SpriteFile.ExportImage(sprite, Path.Combine(files, name + ".jpg"), 0, new ExportOptions(), 95);
                SpriteFile.ExportImage(sprite, Path.Combine(files, name + ".webp"), 0, new ExportOptions(), 95);

                // Sprite sheets: the plan, the sheet's pixels and the JSON beside it.
                JsonObject spritePlans = [], spriteSheets = [];
                foreach ((string option, ExportOptions options) in SheetOptions(sprite))
                {
                    SpriteFile.SheetPlan plan = SpriteFile.PlanSheet(sprite, options);
                    spritePlans[option] = new JsonObject
                    {
                        ["width"] = plan.Width,
                        ["height"] = plan.Height,
                        ["images"] = new JsonArray([.. plan.Images.Select(i => (JsonNode)Hash(i))]),
                        ["sheet"] = Hash(SpriteFile.RenderSheet(sprite, options, out _)),
                        ["positions"] = new JsonArray([.. plan.Positions.Select(p => (JsonNode)new JsonArray(p.X, p.Y))]),
                        ["cells"] = new JsonArray([.. plan.Cells.Select(c => (JsonNode)new JsonObject
                        {
                            ["frame"] = Rect(c.Frame),
                            ["source"] = Rect(c.Source),
                            ["size"] = new JsonArray(c.SourceWidth, c.SourceHeight),
                        })]),
                    };
                    string sheetPath = Path.Combine(temp, $"{name} {option}.png");
                    SpriteFile.ExportSheet(sprite, sheetPath, options);
                    spriteSheets[option] = JsonNode.Parse(File.ReadAllText(Path.ChangeExtension(sheetPath, ".json")));
                }
                plans[name] = spritePlans;
                sheets[name] = spriteSheets;
            }
            // Loops once, at 2x: the loop extension and acTL's play count change.
            Sprite framesSprite = Sprites(goldenFolder).First(s => s.Name == "frames").Sprite;
            ExportOptions once = new() { Frames = [3, 0, 0, 5], Loop = false, Scale = 2 };
            SpriteFile.ExportGif(framesSprite, Path.Combine(files, "frames.once.gif"), once);
            SpriteFile.ExportApng(framesSprite, Path.Combine(files, "frames.once.apng.png"), once);
            g.Add("render", render);
            g.Add("plans", plans);
            g.Add("sheets", sheets);

            // The numbered names of an image sequence.
            JsonObject sequences = [];
            foreach (int count in new[] { 1, 9, 10, 99, 100, 101 })
            {
                string folder = Path.Combine(temp, "sequence" + count);
                Directory.CreateDirectory(folder);
                List<string> written = SpriteFile.ExportSequence(framesSprite, Path.Combine(folder, "walk cycle.png"), new ExportOptions { Frames = [.. Enumerable.Repeat(0, count)] });
                sequences[count.ToString(System.Globalization.CultureInfo.InvariantCulture)] = new JsonArray([.. written.Select(f => (JsonNode)Path.GetFileName(f))]);
            }
            g.Add("sequences", sequences);
        }
        finally
        {
            Directory.Delete(temp, true);
        }
        return g;
    }
}
