// Fills every path of a corpus into an A8 mask with SkiaSharp, antialiased, as the reference for sharex-render's port
// of Skia's scan converters (crates/sharex-render/src/scan). Usage: AaaRef <paths.txt> <masks.bin>
//
// paths.txt: "case <name> <width> <height> <winding|evenodd|inverse-winding|inverse-evenodd> <aa|bw>", then one
// command a line (M x y, L x y, Q x1 y1 x y, C x1 y1 x2 y2 x y, Z), then "end". Numbers parse to the same f32 in C# and
// Rust. masks.bin: per case, the name as a u16 length and UTF-8 bytes, then width and height as i32, then the mask's
// width * height bytes, rows top to bottom, run-length encoded as (u16 count, u8 value) pairs.
using System.Globalization;
using System.Text;
using SkiaSharp;

CultureInfo.CurrentCulture = CultureInfo.InvariantCulture;
using var output = new BinaryWriter(File.Create(args[1]));
string? name = null;
int width = 0, height = 0;
bool aa = true;
SKPath path = new();
foreach (string raw in File.ReadLines(args[0]))
{
    string line = raw.Trim();
    if (line.Length == 0 || line.StartsWith('#')) continue;
    string[] t = line.Split(' ', StringSplitOptions.RemoveEmptyEntries);
    float F(int i) => float.Parse(t[i], CultureInfo.InvariantCulture);
    switch (t[0])
    {
        case "case":
            name = t[1];
            width = int.Parse(t[2]);
            height = int.Parse(t[3]);
            path = new SKPath
            {
                FillType = t[4] switch
                {
                    "evenodd" => SKPathFillType.EvenOdd,
                    "inverse-winding" => SKPathFillType.InverseWinding,
                    "inverse-evenodd" => SKPathFillType.InverseEvenOdd,
                    _ => SKPathFillType.Winding,
                }
            };
            aa = t[5] == "aa";
            break;
        case "M": path.MoveTo(F(1), F(2)); break;
        case "L": path.LineTo(F(1), F(2)); break;
        case "Q": path.QuadTo(F(1), F(2), F(3), F(4)); break;
        case "C": path.CubicTo(F(1), F(2), F(3), F(4), F(5), F(6)); break;
        case "Z": path.Close(); break;
        case "end":
        {
            using var mask = new SKBitmap(new SKImageInfo(width, height, SKColorType.Alpha8, SKAlphaType.Premul));
            mask.Erase(SKColors.Transparent);
            using (var canvas = new SKCanvas(mask))
            using (var paint = new SKPaint { IsAntialias = aa, Color = SKColors.White, Style = SKPaintStyle.Fill })
            {
                canvas.DrawPath(path, paint);
            }
            byte[] bytes = Encoding.UTF8.GetBytes(name!);
            output.Write((ushort)bytes.Length);
            output.Write(bytes);
            output.Write(width);
            output.Write(height);
            // Run-length encoded: (count as u16, value) pairs, rows top to bottom.
            byte[] pixels = new byte[width * height];
            for (int y = 0; y < height; y++)
                for (int x = 0; x < width; x++)
                    pixels[y * width + x] = System.Runtime.InteropServices.Marshal.ReadByte(mask.GetAddress(x, y));
            for (int i = 0; i < pixels.Length;)
            {
                int run = 1;
                while (i + run < pixels.Length && run < ushort.MaxValue && pixels[i + run] == pixels[i]) run++;
                output.Write((ushort)run);
                output.Write(pixels[i]);
                i += run;
            }
            path.Dispose();
            break;
        }
    }
}
