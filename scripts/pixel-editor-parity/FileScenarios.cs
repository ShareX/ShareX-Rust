using System.IO.Compression;
using System.Text;
using System.Text.Json.Nodes;
using ShareX.PixelEditor.Core;
using SkiaSharp;
using static PixelEditorRef.Golden;

namespace PixelEditorRef;

/// <summary>PE-04 part 5a: palette files and the .sxpixel project file.</summary>
public static class FileScenarios
{
    /// <summary>The sprites saved as projects, by file name.</summary>
    private static List<(string Name, Sprite Sprite)> ProjectSprites()
    {
        Rng rng = new(13);
        List<(string, Sprite)> sprites = [];

        // Groups, blend modes, a reference layer, linked cels, empty cels, slices, a tag, translucent pixels.
        Sprite ops = OpsScenarios.OpsSprite(rng);
        ops.Palette = [0xFF102030, 0x80FF0000, 0x00000000, 0x01020304, 0xFFFFFFFF];
        ((GroupLayer)ops.AllLayers.First(l => l.Name == "Group")).Collapsed = true;
        ops.AllLayers.First(l => l.Name == "Top").Locked = true;
        ops.ActiveLayer = ops.AllLayers.First(l => l.Name == "Inner");
        ops.SetActiveFrame(2);
        // A cel cropped away from the corner, and a cel that was painted and then cleared, which saves as no cel.
        PixelLayer sparse = ops.CreatePixelLayer("Sparse");
        ops.AddLayer(sparse);
        PixelBuffer sparseCel = ops.GetWritable(sparse, 0);
        sparseCel[5, 3] = 0xFF00FF00;
        sparseCel[6, 4] = 0x80FF0000;
        ops.GetWritable(sparse, 1).Clear();
        sprites.Add(("layers", ops));

        // Frames with durations, tags in every direction, linked cels, a group.
        Sprite frames = FrameScenarios.FrameSprite(rng);
        frames.Tags.Add(new Tag { Name = "Out of range", From = 4, To = 9 });
        sprites.Add(("frames", frames));

        // A tilemap layer, synced, with a tile past the sprite edge.
        Sprite tiles = new(10, 7) { Title = "Tiles" };
        GroupLayer root = new();
        PixelLayer layer = new() { Name = "Tiles", Tileset = new Tileset(4, 3) };
        CelImage first = new(rng.Buffer(10, 7, true));
        layer.Cels.Add(new Cel(first));
        layer.Cels.Add(new Cel(first) { Opacity = 77 });
        layer.Cels.Add(new Cel(new CelImage(rng.Buffer(10, 7, true))));
        layer.Parent = root;
        root.Children.Add(layer);
        tiles.Adopt(root, [new FrameInfo(), new FrameInfo { Duration = 40 }, new FrameInfo()], []);
        Tilemaps.Sync(tiles, false);
        sprites.Add(("tilemap", tiles));

        // A new, empty sprite.
        sprites.Add(("empty", Sprite.Create(5, 4, "Empty", "Layer 1")));
        return sprites;
    }

    public static Golden ProjectChecks(string goldenFolder)
    {
        Golden g = new("projects");
        string folder = Path.Combine(goldenFolder, "projects");
        Directory.CreateDirectory(folder);
        JsonObject loaded = [], json = [];
        foreach ((string name, Sprite sprite) in ProjectSprites())
        {
            string path = Path.Combine(folder, name + SpriteFile.ProjectExtension);
            SpriteFile.SaveProject(sprite, path);
            Sprite back = SpriteFile.LoadProject(path);
            loaded[name] = OpsScenarios.Dump(back);
            // What C# writes for a project it opened: Rust's save of the same opened project is compared with this.
            string resaved = Path.Combine(folder, name + ".resaved.bin");
            SpriteFile.SaveProject(back, resaved);
            using ZipArchive zip = ZipFile.OpenRead(resaved);
            json[name] = new JsonObject
            {
                ["entries"] = new JsonArray([.. zip.Entries.Select(e => (JsonNode)e.FullName)]),
                ["sprite_json"] = JsonNode.Parse(new StreamReader(zip.GetEntry("sprite.json")!.Open()).ReadToEnd()),
            };
        }
        g.Add("loaded", loaded);
        g.Add("written", json);

        // Hand-made projects for the loader's checks: names and enums as other writers spell them, values out of
        // range, damaged entries. C# opens them; what it opens is the expected result.
        JsonObject crafted = [];
        foreach ((string name, string spriteJson, (string Entry, byte[] Data)[] entries) in CraftedProjects())
        {
            string path = Path.Combine(folder, name + SpriteFile.ProjectExtension);
            using (FileStream stream = File.Create(path))
            using (ZipArchive zip = new(stream, ZipArchiveMode.Create))
            {
                using (Stream entry = zip.CreateEntry("sprite.json").Open()) entry.Write(Encoding.UTF8.GetBytes(spriteJson));
                foreach ((string entryName, byte[] data) in entries)
                    using (Stream entry = zip.CreateEntry(entryName).Open()) entry.Write(data);
            }
            try
            {
                crafted[name] = OpsScenarios.Dump(SpriteFile.LoadProject(path));
            }
            catch (Exception)
            {
                // The window shows any exception from opening a file as an error.
                crafted[name] = "error";
            }
        }
        g.Add("crafted", crafted);
        return g;
    }

    /// <summary>A 2x2 RGBA PNG with a valid header and an invalid scanline filter (9), so only its pixels fail.</summary>
    private static byte[] BadFilterPng()
    {
        static uint Crc(byte[] data)
        {
            uint crc = 0xFFFFFFFF;
            foreach (byte b in data)
            {
                crc ^= b;
                for (int k = 0; k < 8; k++) crc = (crc & 1) != 0 ? 0xEDB88320 ^ (crc >> 1) : crc >> 1;
            }
            return crc ^ 0xFFFFFFFF;
        }
        static void Chunk(MemoryStream output, string type, byte[] data)
        {
            byte[] length = BitConverter.GetBytes(data.Length);
            Array.Reverse(length);
            output.Write(length);
            byte[] typed = [.. Encoding.ASCII.GetBytes(type), .. data];
            output.Write(typed);
            byte[] crc = BitConverter.GetBytes(Crc(typed));
            Array.Reverse(crc);
            output.Write(crc);
        }
        using MemoryStream png = new();
        png.Write([0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A]);
        Chunk(png, "IHDR", [0, 0, 0, 2, 0, 0, 0, 2, 8, 6, 0, 0, 0]);
        using MemoryStream raw = new();
        using (System.IO.Compression.ZLibStream zlib = new(raw, CompressionLevel.Optimal, true))
            for (int row = 0; row < 2; row++) zlib.Write([9, 1, 2, 3, 255, 4, 5, 6, 255]);
        Chunk(png, "IDAT", raw.ToArray());
        Chunk(png, "IEND", []);
        return png.ToArray();
    }

    private static List<(string Name, string Json, (string Entry, byte[] Data)[] Entries)> CraftedProjects()
    {
        byte[] png = SpriteFile.EncodeImage(new Rng(15).Buffer(3, 2), ".png", 100);
        byte[] tiles = SpriteFile.EncodeImage(new Rng(16).Buffer(4, 2), ".png", 100);
        string odd = """
        {
          "Version": 7,
          "Width": 4, "Height": 3,
          "Frames": [0, 70000, 50],
          "Tags": [
            { "Name": "lower", "From": 0, "To": 1, "Color": "zz", "Direction": "pingpong" },
            { "Name": "number", "From": 1, "To": 2, "Color": "#80ff0000", "Direction": 3, "Repeat": 2 },
            { "Name": "past the end", "From": 1, "To": 3 },
            { "Name": "backwards", "From": 2, "To": 1 }
          ],
          "Slices": [ { "Name": "flat", "X": 1, "Y": 1, "Width": 0, "Height": -2, "Color": "nothex", "Center": [0, 0, 0, 5], "Pivot": [1] } ],
          "Palette": ["FF0000", "00000000", "zz", "#abc", "12345678"],
          "Images": [ { "X": 1, "Y": 1 }, { "X": 0, "Y": 0 }, { "X": 0, "Y": 0 } ],
          "Layers": [
            { "Name": "Base", "Opacity": 300, "Blend": "MULTIPLY", "Active": true,
              "Cels": [ { "Image": 0, "Opacity": -5 }, { "Image": 9 }, { "Image": 1 } ] },
            { "Name": "Folder", "Group": true, "Active": true, "Blend": 2, "Opacity": -1,
              "Children": [ { "Name": "Child", "Active": true, "Cels": [ { "Image": 0, "Opacity": 128 }, null, { "Image": 2 } ] } ] },
            { "Name": "Tiles", "TileWidth": 2, "TileHeight": 2, "Tileset": 0, "TileCount": 2,
              "Cels": [ { "Image": 0, "Map": [1, 2, 7, -1] }, { "Image": 0, "Map": [1] }, null ] },
            { "Name": "Missing tiles", "TileWidth": 2, "TileHeight": 2, "Tileset": 5, "TileCount": 3, "Cels": [] }
          ],
          "ActiveFrame": 9
        }
        """;
        string bomJson = (char)0xFEFF + "{ \"Width\": 2, \"Height\": 2, \"Layers\": [ { \"Name\": \"Only\" } ] }";
        return
        [
            ("crafted", odd, [("cels/0.png", png), ("tilesets/0.png", tiles)]),
            // SKBitmap.Decode throws for data no codec opens, so such a cel or tileset image fails the whole load...
            ("crafted_damaged_cel", odd, [("cels/0.png", png), ("cels/1.png", [1, 2, 3, 4]), ("tilesets/0.png", tiles)]),
            ("crafted_damaged_tileset", odd, [("cels/0.png", png), ("tilesets/0.png", [5, 6, 7])]),
            // ...but gives null for a PNG whose header reads and whose pixels do not, and the cel or tileset is left out.
            ("crafted_bad_pixels_cel", odd, [("cels/0.png", png), ("cels/1.png", BadFilterPng()), ("tilesets/0.png", tiles)]),
            ("crafted_bad_pixels_tileset", odd, [("cels/0.png", png), ("tilesets/0.png", BadFilterPng())]),
            ("crafted_bom", bomJson, []),
            ("crafted_too_big", "{ \"Width\": 9000, \"Height\": 2 }", []),
            ("crafted_zero", "{ \"Width\": 0, \"Height\": 2 }", []),
        ];
    }

    /// <summary>Opens each project in <paramref name="rustFolder"/> (saved by the Rust crate) and the C#-saved one of the same name, and compares what C# reads.</summary>
    public static int VerifyProjects(string goldenFolder, string rustFolder)
    {
        int failures = 0, checkedFiles = 0;
        foreach (string rust in Directory.GetFiles(rustFolder, "*" + SpriteFile.ProjectExtension).OrderBy(f => f))
        {
            string csharp = Path.Combine(goldenFolder, "projects", Path.GetFileName(rust));
            string expected = OpsScenarios.Dump(SpriteFile.LoadProject(csharp)).ToJsonString();
            string actual = OpsScenarios.Dump(SpriteFile.LoadProject(rust)).ToJsonString();
            checkedFiles++;
            bool same = expected == actual;
            if (!same) failures++;
            Console.WriteLine($"{Path.GetFileName(rust)}: {(same ? "C# reads the Rust file as it reads its own" : "DIFFERENT")}");
        }
        // Every project the C# side saved must have come back from Rust, by name (the crafted ones are only read).
        foreach (string saved in Directory.GetFiles(Path.Combine(goldenFolder, "projects"), "*" + SpriteFile.ProjectExtension).Where(f => !Path.GetFileName(f).StartsWith("crafted")))
        {
            if (File.Exists(Path.Combine(rustFolder, Path.GetFileName(saved)))) continue;
            Console.WriteLine($"{Path.GetFileName(saved)}: did not come back from Rust");
            failures++;
        }
        _ = checkedFiles;
        return failures;
    }

    // ------------------------------------------------------------------ palette files

    public static Golden PaletteFileChecks(string goldenFolder)
    {
        Golden g = new("palette_files");
        string folder = Path.Combine(goldenFolder, "palettes");
        Directory.CreateDirectory(folder);

        uint[] colors = [.. Palettes.Presets[1].Colors, 0x80123456, 0x00000000, 0x01FFFFFF];
        JsonObject saved = [];
        foreach (string extension in new[] { ".gpl", ".pal", ".hex", ".txt" })
        {
            string path = Path.Combine(folder, "saved" + extension);
            Palettes.Save(path, colors, "Saved & named");
            saved[extension] = File.ReadAllText(path);
        }
        string png = Path.Combine(folder, "saved.png");
        Palettes.Save(png, colors, "ignored");
        using (SKBitmap bitmap = SKBitmap.Decode(png)) saved[".png"] = Buffer(PixelBuffer.FromBitmap(bitmap));
        g.Add("saved", saved);

        // Files to load, written byte for byte so both sides read the same input.
        (string File, string Text)[] inputs =
        [
            ("gimp.gpl", "GIMP Palette\nName: Test\nColumns: 4\n#\n  0   0   0\tBlack\n255 128  64\tOrange\n# a comment\n 12  34\n-5 300 7 junk\n+1 2 3\n\n10\t20\t30\n"),
            ("gimp_crlf.gpl", "gimp palette\r\nName: x\r\n  1 2 3\r\n4 5 6\r\n"),
            ("jasc.pal", "JASC-PAL\r\n0100\r\n4\r\n255 0 0\r\n0 255 0 128\r\n0 0 255 x\r\n1 2\r\n; note\r\n9 9 9 300\r\n"),
            ("jasc_short.pal", "JASC-PAL\n1 2 3\n4 5 6\n7 8 9\n"),
            ("list.hex", "ff0000\n#00ff00\n0x0000FF\n0XABCDEF\nfff\n#12345678\n12345\nzzzzzz\n; skipped\n# 445566\n"),
            ("list.txt", "aa0000, bb0000\tcc0000 #dd0000,0xee0000\n\n  #ff000080  \n"),
            ("bom.hex", "﻿abcdef\n123456\n"),
            ("empty.hex", "\n; nothing\nxyz\n"),
            ("utf16le.gpl", "GIMP Palette\n1 2 3\n"),
            ("utf16be.gpl", "GIMP Palette\r\n4 5 6\r\n"),
            ("utf32le.hex", "#0a0b0c\n"),
            ("no_colours.gpl", "GIMP Palette\nName: none\n"),
        ];
        foreach ((string file, string text) in inputs)
        {
            // The UTF-16 and UTF-32 files start with their byte order mark (the encodings' preamble).
            Encoding encoding = file switch
            {
                "utf16le.gpl" => new UnicodeEncoding(false, true),
                "utf16be.gpl" => new UnicodeEncoding(true, true),
                "utf32le.hex" => new UTF32Encoding(false, true),
                _ => new UTF8Encoding(false),
            };
            File.WriteAllBytes(Path.Combine(folder, file), [.. encoding.GetPreamble(), .. encoding.GetBytes(text)]);
        }

        // An image: its distinct colours, with translucent pixels as Skia decodes them.
        Rng rng = new(14);
        PixelBuffer image = rng.Buffer(9, 5, true);
        for (int i = 0; i < 12; i++) image.Pixels[rng.Int(image.Pixels.Length)] = rng.Color();
        File.WriteAllBytes(Path.Combine(folder, "image.png"), SpriteFile.EncodeImage(image, ".png", 100));

        JsonObject loaded = [];
        foreach (string file in inputs.Select(i => i.File).Append("image.png").Append("saved.gpl").Append("saved.pal").Append("saved.hex").Append("saved.png"))
        {
            try
            {
                loaded[file] = Colors(Palettes.Load(Path.Combine(folder, file)));
            }
            catch (InvalidDataException)
            {
                loaded[file] = "error";
            }
        }
        g.Add("loaded", loaded);
        return g;
    }
}
