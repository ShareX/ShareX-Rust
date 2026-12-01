// Glyph drawing cases (#700): text layers drawn as C# draws them through Skia's DirectWrite backend, in every
// anti-alias mode at small, medium and large sizes, on each side of the sizes where Skia or DirectWrite change how a
// glyph is drawn, in colours over coloured layers, translucent, tracked, vertical, transformed and with faux bold and
// italic. The cases are written once, here: glyphs_cases.txt holds each case's document size, background and text
// layer (floats as bits) with C#'s font metrics and measured width, and glyphs.bin each flattened document. The Rust
// test that replays them is `glyphs_render_as_csharp` in crates/sharex-photo-editor/tests/layers.rs.
using System.Diagnostics;
using System.Text;
using ShareX.PhotoEditor.Core;
using SkiaSharp;

static class Part16
{
    record Case(string Name, TextLayer Layer, SKColor? Background);

    static string Bits(float v) => BitConverter.SingleToInt32Bits(v).ToString("x8");

    static IEnumerable<Case> Cases()
    {
        const string sample = "Hamburgefonstiv 0123";
        Case C(string name, Action<TextLayer> set, SKColor? background = null)
        {
            TextLayer t = new("Text") { Text = sample, FontSize = 20, Position = new SKPoint(3, 2) };
            set(t);
            return new Case(name, t, background);
        }
        // Each anti-alias mode at a small, a medium and a large size. On Windows Sharp, Crisp, Strong and Smooth draw
        // alike (DirectWrite gets normal hinting for each), None differs.
        foreach (TextAntiAlias aa in Enum.GetValues<TextAntiAlias>())
        {
            foreach (float size in new[] { 9f, 24f, 100f })
                yield return C($"mode/{aa}/{size}", t => { t.AntiAlias = aa; t.FontSize = size; if (size > 50) t.Text = "Rg&"; });
        }
        // Segoe UI's gasp ranges: symmetric smoothing up to 8 px, NATURAL for 9 to 19 px, symmetric from 20 px; the
        // range is looked up at the size rounded to whole pixels.
        foreach (float size in new[] { 8f, 8.4f, 8.6f, 9f, 19f, 19.4f, 19.6f, 20f })
            yield return C($"gasp/segoe/{size}", t => t.FontSize = size);
        // Arial: NATURAL for 9 to 17 px. Candara: 11 to 25 px. Impact: 9 to 21 px.
        foreach (float size in new[] { 17f, 18f })
            yield return C($"gasp/arial/{size}", t => { t.FontFamily = "Arial"; t.FontSize = size; });
        foreach (float size in new[] { 25f, 26f })
            yield return C($"gasp/candara/{size}", t => { t.FontFamily = "Candara"; t.FontSize = size; });
        foreach (float size in new[] { 21f, 22f })
            yield return C($"gasp/impact/{size}", t => { t.FontFamily = "Impact"; t.FontSize = size; });
        // No gasp table, hinted: NATURAL at the size rounded to 1/64 up to 20 px, symmetric at the real size above.
        foreach (float size in new[] { 12.3f, 20f, 20.5f })
        {
            yield return C($"nogasp/lucida/{size}", t => { t.FontFamily = "Lucida Console"; t.FontSize = size; });
            yield return C($"nogasp/lucida_aliased/{size}", t => { t.FontFamily = "Lucida Console"; t.FontSize = size; t.AntiAlias = TextAntiAlias.None; });
        }
        // Skia draws text from outlines once the text matrix maps an axis longer than 256 px; faux italic's skew
        // counts (at 250 px the skewed axis is 257.7 px long).
        foreach (float size in new[] { 255f, 257f })
        {
            yield return C($"path/smooth/{size}", t => { t.FontSize = size; t.Text = "g"; });
            yield return C($"path/aliased/{size}", t => { t.FontSize = size; t.Text = "g"; t.AntiAlias = TextAntiAlias.None; });
            yield return C($"path/faux_bold/{size}", t => { t.FontSize = size; t.Text = "g"; t.FauxBold = true; });
        }
        foreach (float size in new[] { 248f, 250f })
            yield return C($"path/faux_italic/{size}", t => { t.FontSize = size; t.Text = "g"; t.FauxItalic = true; });
        // The pre-blend depends on the text colour's luminance; over coloured layers.
        SKColor[] colors = [SKColors.Black, SKColors.White, new(200, 40, 40), new(0, 160, 60), new(40, 60, 220), new(128, 128, 128), new(250, 220, 40)];
        SKColor[] backgrounds = [new(30, 90, 160), new(240, 225, 200)];
        foreach (SKColor color in colors)
        {
            foreach (SKColor background in backgrounds)
                yield return C($"color/{color}/{background}", t => t.Color = color, background);
        }
        yield return C("color/translucent", t => t.Color = new SKColor(20, 40, 200, 140), new SKColor(240, 225, 200));
        yield return C("color/translucent_aliased", t => { t.Color = new SKColor(20, 40, 200, 140); t.AntiAlias = TextAntiAlias.None; }, new SKColor(240, 225, 200));
        yield return C("color/translucent_alone", t => t.Color = new SKColor(200, 40, 40, 100));
        // Tracking and vertical text draw a character at a time.
        yield return C("tracked/12", t => { t.FontSize = 12; t.Tracking = 80; });
        yield return C("tracked/24", t => { t.FontSize = 24; t.Tracking = -40; t.Text = "Tracked"; });
        yield return C("tracked/aliased", t => { t.FontSize = 15; t.Tracking = 120; t.AntiAlias = TextAntiAlias.None; });
        yield return C("vertical/16", t => { t.FontSize = 16; t.Vertical = true; t.Text = "Vert\nical"; });
        yield return C("vertical/tracked", t => { t.FontSize = 13; t.Vertical = true; t.Tracking = 60; t.Text = "ABCxyz"; });
        // Faux bold glyphs come from their outlines, stroked; faux italic is a skew DirectWrite draws.
        foreach (float size in new[] { 9f, 18f, 40f })
        {
            yield return C($"faux/bold/{size}", t => { t.FontSize = size; t.FauxBold = true; });
            yield return C($"faux/italic/{size}", t => { t.FontSize = size; t.FauxItalic = true; });
            yield return C($"faux/both/{size}", t => { t.FontSize = size; t.FauxBold = true; t.FauxItalic = true; });
        }
        yield return C("faux/bold_aliased", t => { t.FontSize = 18; t.FauxBold = true; t.AntiAlias = TextAntiAlias.None; });
        yield return C("faux/italic_aliased", t => { t.FontSize = 18; t.FauxItalic = true; t.AntiAlias = TextAntiAlias.None; });
        yield return C("faux/bold_on_bold", t => { t.FontSize = 18; t.Bold = true; t.FauxBold = true; t.Color = new SKColor(0, 120, 90); }, new SKColor(240, 225, 200));
        // Transforms: a rotation positions in subpixels on both axes, a quarter turn on y only; a non-uniform scale and
        // a flip go through Skia's matrix decomposition; a perspective transform draws outlines.
        yield return C("transform/rotate30", t => { t.Transform = SKMatrix.CreateRotationDegrees(30); t.Text = "Rotate"; });
        yield return C("transform/rotate90", t => { t.Transform = SKMatrix.CreateRotationDegrees(90); t.Text = "Quarter"; });
        yield return C("transform/scale", t => { t.Transform = SKMatrix.CreateScale(1.5f, 0.75f); t.Text = "Scaled"; });
        yield return C("transform/flip", t => { t.Transform = SKMatrix.CreateScale(-1, 1); t.Text = "Flipped"; });
        yield return C("transform/skew", t => { t.Transform = SKMatrix.CreateSkew(0.3f, 0.1f); t.Text = "Skewed"; });
        yield return C("transform/faux_rotate", t => { t.Transform = SKMatrix.CreateRotationDegrees(-20); t.FauxBold = true; t.FauxItalic = true; t.Text = "Faux turn"; });
        yield return C("transform/aliased_rotate", t => { t.Transform = SKMatrix.CreateRotationDegrees(12); t.AntiAlias = TextAntiAlias.None; t.Text = "Aliased turn"; });
        yield return C("transform/perspective", t => { t.Transform = new SKMatrix(1, 0.1f, 0, 0, 1, 0, 0.002f, 0, 1); t.Text = "Perspective"; });
        // DirectWrite's simulations and a symbol font (#937): Impact has no bold face and Lucida Console no italic, so
        // DirectWrite gives the regular face emboldened or slanted; Wingdings' characters map onto its symbol range.
        yield return C("simulated/impact_bold", t => { t.FontFamily = "Impact"; t.Bold = true; t.FontSize = 22; });
        yield return C("simulated/impact_bold_faux", t => { t.FontFamily = "Impact"; t.Bold = true; t.FauxBold = true; t.FontSize = 22; });
        yield return C("simulated/lucida_italic", t => { t.FontFamily = "Lucida Console"; t.Italic = true; t.FontSize = 18; });
        yield return C("simulated/lucida_bold_italic_faux_italic", t => { t.FontFamily = "Lucida Console"; t.Bold = true; t.Italic = true; t.FauxItalic = true; t.FontSize = 18; });
        yield return C("simulated/lucida_italic_aliased", t => { t.FontFamily = "Lucida Console"; t.Italic = true; t.FontSize = 18; t.AntiAlias = TextAntiAlias.None; });
        yield return C("simulated/impact_bold_path", t => { t.FontFamily = "Impact"; t.Bold = true; t.FontSize = 260; t.Text = "R"; });
        yield return C("symbol/wingdings", t => { t.FontFamily = "Wingdings"; t.FontSize = 24; t.Text = "Jabc 123"; });
        yield return C("symbol/wingdings_tracked", t => { t.FontFamily = "Wingdings"; t.FontSize = 24; t.Text = "Jabc"; t.Tracking = 60; });
        // Other families on every Windows install.
        foreach (string family in new[] { "Times New Roman", "Courier New", "Consolas", "Georgia", "Tahoma", "Verdana", "Calibri" })
        {
            yield return C($"family/{family}/13", t => { t.FontFamily = family; t.FontSize = 13; });
            yield return C($"family/{family}/31", t => { t.FontFamily = family; t.FontSize = 31; t.Bold = true; t.Italic = true; });
        }
        // #1025: the 256 px threshold itself (256 is still a mask, Skia compares strictly) and a much larger size,
        // drawn from paths as Skia's drawPath fills them.
        yield return C("path/smooth/256", t => { t.FontSize = 256; t.Text = "g"; });
        yield return C("path/smooth/600", t => { t.FontSize = 600; t.Text = "l"; });
        yield return C("path/translucent/300", t => { t.FontSize = 300; t.Text = "a"; t.Color = new SKColor(20, 40, 200, 140); }, new SKColor(240, 225, 200));
        // Perspective at a mild and a strong tilt: quads become conics, cubics are cut in four.
        yield return C("transform/perspective_mild", t => { t.Transform = new SKMatrix(1, 0, 0, 0, 1, 0, 0.0005f, 0, 1); t.Text = "Mild tilt"; t.FontSize = 28; });
        yield return C("transform/perspective_strong", t => { t.Transform = new SKMatrix(1, 0.2f, 0, 0, 1, 0, 0.004f, 0.001f, 1); t.Text = "Strong"; t.FontSize = 30; t.FontFamily = "Georgia"; });
        // Colour glyphs (Segoe UI Emoji's COLR layers): alone, with plain glyphs of the same font, in each anti-alias
        // mode, translucent, over a colour, through a transform, and large (drawn as a drawable in a layer).
        const string emoji = "\U0001F600\U0001F525❤";
        yield return C("colour/alone", t => { t.FontFamily = "Segoe UI Emoji"; t.FontSize = 32; t.Text = emoji; });
        yield return C("colour/mixed", t => { t.FontFamily = "Segoe UI Emoji"; t.FontSize = 24; t.Text = "Ax\U0001F600 1❤#"; t.Color = new SKColor(200, 40, 40); });
        foreach (TextAntiAlias aa in new[] { TextAntiAlias.None, TextAntiAlias.Sharp, TextAntiAlias.Smooth })
            yield return C($"colour/mode/{aa}", t => { t.FontFamily = "Segoe UI Emoji"; t.FontSize = 20; t.Text = emoji; t.AntiAlias = aa; });
        yield return C("colour/translucent", t => { t.FontFamily = "Segoe UI Emoji"; t.FontSize = 26; t.Text = emoji; t.Color = new SKColor(20, 40, 200, 140); }, new SKColor(240, 225, 200));
        yield return C("colour/rotate", t => { t.FontFamily = "Segoe UI Emoji"; t.FontSize = 26; t.Text = emoji; t.Transform = SKMatrix.CreateRotationDegrees(25); });
        yield return C("colour/faux_bold", t => { t.FontFamily = "Segoe UI Emoji"; t.FontSize = 26; t.Text = "B\U0001F600"; t.FauxBold = true; });
        yield return C("colour/large", t => { t.FontFamily = "Segoe UI Emoji"; t.FontSize = 260; t.Text = "\U0001F600"; });
        yield return C("colour/large_translucent", t => { t.FontFamily = "Segoe UI Emoji"; t.FontSize = 258; t.Text = "❤"; t.Color = new SKColor(0, 0, 0, 120); }, new SKColor(30, 90, 160));
        yield return C("colour/perspective", t => { t.FontFamily = "Segoe UI Emoji"; t.FontSize = 40; t.Text = emoji; t.Transform = new SKMatrix(1, 0.1f, 0, 0, 1, 0, 0.002f, 0, 1); });
    }

    /// <summary>Writes every case, each drawn in a process of its own (`PhotoEditorRef &lt;folder&gt; glyph-case &lt;n&gt;`):
    /// DirectWrite's mask for a glyph can differ by a pixel or two depending on what the process drew before (the same
    /// case drawn alone and after the others differs in 12 of these cases), so each case is drawn from a fresh
    /// start.</summary>
    public static void Write(string output)
    {
        int count = Cases().Count();
        string scratch = Path.Combine(Path.GetTempPath(), $"pe-glyphs-{Environment.ProcessId}");
        Directory.CreateDirectory(scratch);
        StringBuilder sb = new();
        using (PixelWriter w = new(Path.Combine(output, "glyphs.bin")))
        {
            for (int i = 0; i < count; i++)
            {
                using Process child = Process.Start(new ProcessStartInfo(Environment.ProcessPath!, [scratch, "glyph-case", i.ToString()]) { UseShellExecute = false })!;
                child.WaitForExit();
                if (child.ExitCode != 0) throw new InvalidOperationException($"glyph case {i} failed");
                byte[] pixels = File.ReadAllBytes(Path.Combine(scratch, "case.bin"));
                using BinaryReader r = new(new MemoryStream(pixels));
                r.ReadBytes(8);
                string name = Encoding.UTF8.GetString(r.ReadBytes(r.ReadUInt16()));
                int width = r.ReadInt32(), height = r.ReadInt32();
                w.Add(name, width, height, r.ReadBytes(r.ReadInt32()));
                sb.Append(File.ReadAllText(Path.Combine(scratch, "case.txt")));
            }
        }
        Directory.Delete(scratch, true);
        File.WriteAllText(Path.Combine(output, "glyphs_cases.txt"), sb.ToString());
    }

    /// <summary>Draws case `index` into case.bin and its line into case.txt in `output`.</summary>
    public static void WriteCase(string output, int index)
    {
        Case c = Cases().ElementAt(index);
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
        using (PixelWriter w = new(Path.Combine(output, "case.bin")))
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
        ];
        File.WriteAllText(Path.Combine(output, "case.txt"), string.Join('\t', fields) + "\n");
    }
}
