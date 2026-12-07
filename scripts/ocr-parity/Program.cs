// Runs the C# PaddleOCR engine (legacy/ShareX.OCR) on an image and prints what it read, as the reference for the
// Rust port. Usage: OcrRef <models folder> <image>
// Prints the time taken, one "region" line per region (score, the four corners, text) and then the text.
using System.Diagnostics;
using System.Globalization;
using ShareX.OCR;
using SkiaSharp;

CultureInfo.CurrentCulture = CultureInfo.InvariantCulture;
Console.OutputEncoding = System.Text.Encoding.UTF8;
using SKBitmap bitmap = SKBitmap.Decode(args[1]);
Stopwatch load = Stopwatch.StartNew();
using PaddleOCREngine engine = new(args[0]);
long loadMs = load.ElapsedMilliseconds;
engine.Recognize(bitmap);
Stopwatch run = Stopwatch.StartNew();
OCRResult result = engine.Recognize(bitmap);
Console.WriteLine($"load {loadMs} ms, recognize {run.ElapsedMilliseconds} ms");
foreach (OCRTextRegion region in result.Regions)
{
    string points = string.Join(" ", region.Points.Select(p => $"{p.X:F1},{p.Y:F1}"));
    Console.WriteLine($"region {region.Score:F3} {points} {region.Text}");
}
Console.WriteLine("---");
Console.WriteLine(result.GetText().ReplaceLineEndings("\n"));
