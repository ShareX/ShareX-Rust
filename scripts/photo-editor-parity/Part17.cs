// Every installed family in each style the text layer asks for (#937): C#'s width and text path bounds for one string
// at 100 px, with the font `TextLayer.CreateFont` makes, so the Rust test can count how many families measure and
// outline alike. Families DirectWrite gives with simulated bold or oblique, and symbol fonts, are the cases #937 is
// about. Written to text_families.txt, one line a family and style: family, bold, italic, then the width and the
// path bounds (left, top, right, bottom) as float bits. The Rust test is `families_measure_and_outline_as_csharp` in
// crates/sharex-photo-editor/tests/layers.rs; the families differ per machine, so it compares those both sides have.
using System.Text;
using ShareX.PhotoEditor.Core;
using SkiaSharp;

static class Part17
{
    public const string Sample = "Hamburgefonstiv 0123";

    static string Bits(float v) => BitConverter.SingleToInt32Bits(v).ToString("x8");

    public static void Write(string output)
    {
        StringBuilder sb = new();
        foreach (string family in SKFontManager.Default.FontFamilies.Order(StringComparer.OrdinalIgnoreCase))
        {
            foreach ((bool bold, bool italic) in new[] { (false, false), (true, false), (false, true), (true, true) })
            {
                TextLayer t = new("Text") { FontFamily = family, Bold = bold, Italic = italic, FontSize = 100 };
                using SKFont font = t.CreateFont();
                using SKPath path = font.GetTextPath(Sample, new SKPoint(0, 0));
                SKRect b = path.Bounds;
                sb.Append(string.Join('\t', family, bold ? "1" : "0", italic ? "1" : "0", Bits(font.MeasureText(Sample)), Bits(b.Left), Bits(b.Top), Bits(b.Right), Bits(b.Bottom))).Append('\n');
            }
        }
        File.WriteAllText(Path.Combine(output, "text_families.txt"), sb.ToString());
    }
}
