// Glyph drawing cases on Linux (#943): text layers drawn as the C# core draws them there, through Skia's FreeType
// backend and fontconfig. The anti-alias modes really differ here: None is FreeType's mono target, Smooth and Strong
// its light autohinter with linear advances, Sharp and Crisp the font's own hinting with hinted advances. Rotation,
// skew and faux italic turn hinting off. The cases use fonts an Ubuntu desktop has (DejaVu, Liberation, Ubuntu,
// Nimbus); a case whose family the machine lacks, or has in another version, is skipped by the Rust test
// (`glyphs_render_as_csharp_on_linux` in crates/sharex-photo-editor/tests/layers.rs). glyphs_linux_cases.txt holds the
// same fields as Part16's glyphs_cases.txt, then the face Skia drew with: its family name, head revision and a hash of
// its tables (FaceFingerprint, which tells a Bold Italic file from a Bold face slanted by fontconfig when both are the
// same family and revision, #1738).
using System.Text;
using ShareX.PhotoEditor.Core;
using SkiaSharp;

static class Part19
{
    record Case(string Name, TextLayer Layer, SKColor? Background);

    static string Bits(float v) => BitConverter.SingleToInt32Bits(v).ToString("x8");

    static IEnumerable<Case> Cases()
    {
        const string sample = "Hamburgefonstiv 0123";
        Case C(string name, Action<TextLayer> set, SKColor? background = null)
        {
            TextLayer t = new("Text") { Text = sample, FontSize = 20, Position = new SKPoint(3, 2), FontFamily = "DejaVu Sans" };
            set(t);
            return new Case(name, t, background);
        }
        // Each mode at a small, a medium and a large size, in a font with TrueType instructions (Liberation Sans), one
        // whose instructions the light autohinter ignores anyway (DejaVu Sans), and one in CFF (Nimbus Sans).
        foreach (string family in new[] { "Liberation Sans", "DejaVu Sans", "Nimbus Sans" })
        {
            foreach (TextAntiAlias aa in Enum.GetValues<TextAntiAlias>())
            {
                foreach (float size in new[] { 9f, 13f, 24f, 100f })
                    yield return C($"mode/{family}/{aa}/{size}", t => { t.FontFamily = family; t.AntiAlias = aa; t.FontSize = size; if (size > 50) t.Text = "Rg&"; });
            }
        }
        // C#'s default family isn't installed: SKTypeface.Default, fontconfig's match for no family.
        foreach (TextAntiAlias aa in new[] { TextAntiAlias.None, TextAntiAlias.Sharp, TextAntiAlias.Smooth })
            yield return C($"default/{aa}", t => { t.FontFamily = "Segoe UI"; t.AntiAlias = aa; });
        // Fractional sizes: FreeType's size is the 26.6 truncation.
        foreach (float size in new[] { 11.3f, 12.7f, 16.5f })
        {
            yield return C($"size/smooth/{size}", t => { t.FontFamily = "Liberation Sans"; t.FontSize = size; });
            yield return C($"size/sharp/{size}", t => { t.FontFamily = "Liberation Sans"; t.FontSize = size; t.AntiAlias = TextAntiAlias.Sharp; });
        }
        // The 256 px path threshold (paths are unhinted 64 px outlines), with faux bold and faux italic.
        foreach (float size in new[] { 255f, 257f })
        {
            yield return C($"path/smooth/{size}", t => { t.FontSize = size; t.Text = "g"; });
            yield return C($"path/sharp/{size}", t => { t.FontSize = size; t.Text = "g"; t.AntiAlias = TextAntiAlias.Sharp; });
            yield return C($"path/aliased/{size}", t => { t.FontSize = size; t.Text = "g"; t.AntiAlias = TextAntiAlias.None; });
            yield return C($"path/faux_bold/{size}", t => { t.FontSize = size; t.Text = "g"; t.FauxBold = true; });
        }
        foreach (float size in new[] { 248f, 250f })
            yield return C($"path/faux_italic/{size}", t => { t.FontSize = size; t.Text = "g"; t.FauxItalic = true; });
        yield return C("path/smooth/256", t => { t.FontSize = 256; t.Text = "g"; });
        yield return C("path/smooth/600", t => { t.FontSize = 600; t.Text = "l"; });
        yield return C("path/translucent/300", t => { t.FontSize = 300; t.Text = "a"; t.Color = new SKColor(20, 40, 200, 140); }, new SKColor(240, 225, 200));
        // Grey masks get no pre-blend on FreeType, so the colour only changes the blend.
        SKColor[] colors = [SKColors.Black, SKColors.White, new(200, 40, 40), new(250, 220, 40)];
        SKColor[] backgrounds = [new(30, 90, 160), new(240, 225, 200)];
        foreach (SKColor color in colors)
        {
            foreach (SKColor background in backgrounds)
                yield return C($"color/{color}/{background}", t => t.Color = color, background);
        }
        yield return C("color/translucent", t => t.Color = new SKColor(20, 40, 200, 140), new SKColor(240, 225, 200));
        yield return C("color/translucent_aliased", t => { t.Color = new SKColor(20, 40, 200, 140); t.AntiAlias = TextAntiAlias.None; }, new SKColor(240, 225, 200));
        yield return C("color/translucent_alone", t => t.Color = new SKColor(200, 40, 40, 100));
        // Tracking and vertical text draw a character at a time; hinted advances move them too.
        yield return C("tracked/12", t => { t.FontSize = 12; t.Tracking = 80; });
        yield return C("tracked/sharp", t => { t.FontSize = 15; t.Tracking = 60; t.AntiAlias = TextAntiAlias.Sharp; t.FontFamily = "Liberation Serif"; });
        yield return C("tracked/aliased", t => { t.FontSize = 15; t.Tracking = 120; t.AntiAlias = TextAntiAlias.None; });
        yield return C("vertical/16", t => { t.FontSize = 16; t.Vertical = true; t.Text = "Vert\nical"; });
        yield return C("vertical/sharp", t => { t.FontSize = 13; t.Vertical = true; t.Tracking = 60; t.Text = "ABCxyz"; t.AntiAlias = TextAntiAlias.Sharp; });
        // Faux bold glyphs come from their (hinted) outlines, stroked; faux italic turns hinting off.
        foreach (float size in new[] { 9f, 18f, 40f })
        {
            yield return C($"faux/bold/{size}", t => { t.FontSize = size; t.FauxBold = true; });
            yield return C($"faux/bold_sharp/{size}", t => { t.FontSize = size; t.FauxBold = true; t.AntiAlias = TextAntiAlias.Sharp; t.FontFamily = "Liberation Sans"; });
            yield return C($"faux/italic/{size}", t => { t.FontSize = size; t.FauxItalic = true; });
            yield return C($"faux/both/{size}", t => { t.FontSize = size; t.FauxBold = true; t.FauxItalic = true; });
        }
        yield return C("faux/bold_aliased", t => { t.FontSize = 18; t.FauxBold = true; t.AntiAlias = TextAntiAlias.None; });
        yield return C("faux/italic_aliased", t => { t.FontSize = 18; t.FauxItalic = true; t.AntiAlias = TextAntiAlias.None; });
        yield return C("faux/italic_sharp", t => { t.FontSize = 18; t.FauxItalic = true; t.AntiAlias = TextAntiAlias.Sharp; t.FontFamily = "Liberation Sans"; });
        // Transforms: a quarter turn and a flip stay axis aligned (still hinted), a rotation or skew is not.
        foreach (TextAntiAlias aa in new[] { TextAntiAlias.Smooth, TextAntiAlias.Sharp, TextAntiAlias.None })
        {
            yield return C($"transform/{aa}/rotate30", t => { t.Transform = SKMatrix.CreateRotationDegrees(30); t.Text = "Rotate"; t.AntiAlias = aa; });
            yield return C($"transform/{aa}/rotate90", t => { t.Transform = SKMatrix.CreateRotationDegrees(90); t.Text = "Quarter"; t.AntiAlias = aa; });
            yield return C($"transform/{aa}/scale", t => { t.Transform = SKMatrix.CreateScale(1.5f, 0.75f); t.Text = "Scaled"; t.AntiAlias = aa; });
            yield return C($"transform/{aa}/flip", t => { t.Transform = SKMatrix.CreateScale(-1, 1); t.Text = "Flipped"; t.AntiAlias = aa; });
            yield return C($"transform/{aa}/skew", t => { t.Transform = SKMatrix.CreateSkew(0.3f, 0.1f); t.Text = "Skewed"; t.AntiAlias = aa; });
        }
        yield return C("transform/faux_rotate", t => { t.Transform = SKMatrix.CreateRotationDegrees(-20); t.FauxBold = true; t.FauxItalic = true; t.Text = "Faux turn"; });
        yield return C("transform/perspective", t => { t.Transform = new SKMatrix(1, 0.1f, 0, 0, 1, 0, 0.002f, 0, 1); t.Text = "Perspective"; });
        // Families an Ubuntu desktop has: TrueType with and without instructions, CFF, a variable font's default and
        // named instances, styles fontconfig synthesises nothing for, and Arial through fontconfig's metric alias.
        foreach (string family in new[] { "DejaVu Serif", "DejaVu Sans Mono", "Liberation Serif", "Liberation Mono", "Ubuntu", "Ubuntu Sans", "Ubuntu Sans Mono", "URW Gothic", "C059", "Arial" })
        {
            yield return C($"family/{family}/13", t => { t.FontFamily = family; t.FontSize = 13; });
            yield return C($"family/{family}/13/sharp", t => { t.FontFamily = family; t.FontSize = 13; t.AntiAlias = TextAntiAlias.Sharp; });
            yield return C($"family/{family}/31", t => { t.FontFamily = family; t.FontSize = 31; t.Bold = true; t.Italic = true; });
        }
        // Colour glyphs: Noto Color Emoji is a bitmap-only (CBDT) font, which FreeType scales from its strike.
        const string emoji = "\U0001F600\U0001F525❤";
        yield return C("colour/alone", t => { t.FontFamily = "Noto Color Emoji"; t.FontSize = 32; t.Text = emoji; });
        yield return C("colour/mixed", t => { t.FontFamily = "Noto Color Emoji"; t.FontSize = 24; t.Text = "Ax\U0001F600 1❤#"; t.Color = new SKColor(200, 40, 40); });
        yield return C("colour/sharp", t => { t.FontFamily = "Noto Color Emoji"; t.FontSize = 20; t.Text = emoji; t.AntiAlias = TextAntiAlias.Sharp; });
        yield return C("colour/translucent", t => { t.FontFamily = "Noto Color Emoji"; t.FontSize = 26; t.Text = emoji; t.Color = new SKColor(20, 40, 200, 140); }, new SKColor(240, 225, 200));
        // Small enough for a mipmap level, large enough for the path drawing (which hands bitmap glyphs back to the
        // mask drawing), and through a rotation.
        yield return C("colour/small", t => { t.FontFamily = "Noto Color Emoji"; t.FontSize = 9; t.Text = emoji; });
        yield return C("colour/large", t => { t.FontFamily = "Noto Color Emoji"; t.FontSize = 300; t.Text = "\U0001F600"; });
        // Glyph images wider than the 127 pixels the legacy sampler maps at once, at fractional positions.
        yield return C("colour/wide", t => { t.FontFamily = "Noto Color Emoji"; t.FontSize = 160; t.Text = emoji; });
        yield return C("colour/rotated", t => { t.FontFamily = "Noto Color Emoji"; t.FontSize = 32; t.Text = emoji; t.Transform = SKMatrix.CreateRotationDegrees(-20); });
        yield return C("colour/perspective", t => { t.FontFamily = "Noto Color Emoji"; t.FontSize = 32; t.Text = emoji; t.Transform = new SKMatrix(1, 0.1f, 0, 0, 1, 0, 0.002f, 0, 1); });
        // Under perspective a space is dropped before the scaled bitmaps are paired with their positions (#1236); a
        // tracked run is one DrawText call a character, each with its own scale; the paint's alpha scales the bitmaps.
        yield return C("colour/perspective_spaced", t => { t.FontFamily = "Noto Color Emoji"; t.FontSize = 28; t.Text = "😀 🔥  ❤"; t.Transform = new SKMatrix(1, 0.1f, 0, 0, 1, 0, 0.002f, 0, 1); });
        yield return C("colour/perspective_tracked", t => { t.FontFamily = "Noto Color Emoji"; t.FontSize = 24; t.Text = "❤ ⭐❤"; t.Tracking = 200; t.Color = new SKColor(20, 40, 200, 140); t.Transform = new SKMatrix(0.9f, -0.2f, 10, 0.15f, 1, 0, -0.0015f, 0.001f, 1); }, new SKColor(240, 225, 200));
    }

    /// <summary>Writes every case's flattened document and its line.</summary>
    public static void Write(string output)
    {
        StringBuilder sb = new();
        using PixelWriter w = new(Path.Combine(output, "glyphs_linux.bin"));
        foreach (Case c in Cases())
        {
            TextLayer t = c.Layer;
            SKRect content = t.GetContentBounds();
            int width = Math.Clamp((int)Math.Ceiling(content.Right) + 2, 8, 2048);
            int height = Math.Clamp((int)Math.Ceiling(content.Bottom) + 2, 8, 2048);
            using PhotoDocument doc = new(width, height, 72, createBackground: false) { Title = "Test" };
            if (c.Background is SKColor bg)
            {
                PixelSurface s = PixelSurface.CreateColor(width, height);
                s.GetPixelSpan().Fill((uint)bg);
                doc.Root.Add(new RasterLayer("Background", s, new SKPointI(0, 0)));
            }
            doc.Root.Add(t);
            using (SKBitmap flat = Compositor.Flatten(doc))
            {
                w.Add($"glyphs/{c.Name}", flat);
            }
            using SKFont font = t.CreateFont();
            SKFontMetrics m = font.Metrics;
            string text = t.Text.Replace("\\", "\\\\").Replace("\n", "\\n");
            string[] fields =
            [
                c.Name, width.ToString(), height.ToString(), c.Background is SKColor b ? ((uint)b).ToString("x8") : "-",
                t.FontFamily, t.Bold ? "1" : "0", t.Italic ? "1" : "0", t.FauxBold ? "1" : "0", t.FauxItalic ? "1" : "0",
                Bits(t.FontSize), ((uint)t.Color).ToString("x8"), t.AntiAlias.ToString(), Bits(t.Tracking), t.Vertical ? "1" : "0",
                string.Join(",", t.Transform.Values.Select(Bits)), Bits(t.Position.X), Bits(t.Position.Y),
                Bits(m.Ascent), Bits(m.Descent), Bits(font.MeasureText(t.Text)), text,
                font.Typeface.FamilyName, Revision(font.Typeface), FaceFingerprint(font.Typeface),
            ];
            sb.Append(string.Join('\t', fields)).Append('\n');
        }
        File.WriteAllText(Path.Combine(output, "glyphs_linux_cases.txt"), sb.ToString());
    }

    /// <summary>A hash of the face's tables as sixteen hex digits, or "-": the 64-bit FNV-1a hash of each table's tag
    /// and length (big-endian) and then its bytes, in the order of their tags, leaving out FFTM and DSIG and zeroing
    /// checkSumAdjustment, created and modified in head and bhed, so that two builds of one font hash alike. A tag listed
    /// twice counts once (FreeType reads its first table). "-" where no table is left or one can't be read (an empty
    /// table, or a face that isn't sfnt). `Font::face_fingerprint` in the Rust core.</summary>
    static string FaceFingerprint(SKTypeface typeface)
    {
        ulong hash = 0xcbf29ce484222325;
        void Add(ReadOnlySpan<byte> bytes)
        {
            foreach (byte b in bytes)
                hash = (hash ^ b) * 0x100000001b3;
        }
        Span<byte> be = stackalloc byte[4];
        // GetTableTags throws where there are none (an empty SKTypeface.Default, a face that isn't sfnt).
        if (!typeface.TryGetTableTags(out uint[] tags)) return "-";
        int hashed = 0;
        foreach (uint tag in tags.Where(t => t is not (0x4646544d or 0x44534947)).Distinct().Order()) // FFTM, DSIG
        {
            if (!typeface.TryGetTableData(tag, out byte[] data) || data.Length == 0) return "-";
            hashed++;
            if (tag is 0x68656164 or 0x62686564) // head, bhed
            {
                data = (byte[])data.Clone();
                if (data.Length >= 12) data.AsSpan(8, 4).Clear();
                if (data.Length >= 36) data.AsSpan(20, 16).Clear();
            }
            System.Buffers.Binary.BinaryPrimitives.WriteUInt32BigEndian(be, tag);
            Add(be);
            System.Buffers.Binary.BinaryPrimitives.WriteUInt32BigEndian(be, (uint)data.Length);
            Add(be);
            Add(data);
        }
        return hashed == 0 ? "-" : hash.ToString("x16");
    }

    /// <summary>The face's `head.fontRevision` as eight hex digits, or "-".</summary>
    static string Revision(SKTypeface typeface)
    {
        // A bitmap-only font has no head table (GetTableData throws then); its bhed table has the same layout.
        byte[]? head = null;
        foreach (uint tag in new uint[] { 0x68656164, 0x62686564 })
        {
            if (typeface.TryGetTableData(tag, out head)) break;
        }
        if (head == null || head.Length < 8) return "-";
        return ((uint)(head[4] << 24 | head[5] << 16 | head[6] << 8 | head[7])).ToString("x8");
    }
}
