// HEIF and AVIF files (#1022, #1028). The C# Photo editor lists .heic, .heif and .avif but opens none of them: Skia has
// no codec for them and its fallback, GDI+, has no HEIF codec either. Rust opens them on Windows through WIC's HEIF
// decoder. So this records two things for every file in tests/golden/heif (and a cut-off copy of two of them):
//
//   heif.txt  "file <name>: <outcome>"  what ImageIO.Open does with it in C# (the error message, or "opened")
//             "wic <name>: <w>x<h>" or "wic <name>: failed 0x<HRESULT>"  WIC's HEIF decoder through WPF
//   heif.bin  "wic/<name>"  those pixels handed on the way C#'s fallback hands GDI+'s: saved as PNG and opened with
//             SKBitmap.Decode, premultiplied
//
// The test files were made on Windows 11 with tools already there: the .heic files with WIC's own HEIF encoder
// (32bppBGR, so no alpha; hevc_irot and hevc_imir with /heifProps/Orientation 6 and 2, which it writes as irot and
// imir boxes), the .avif files with ffmpeg 8.1's libaom-av1 (-still-picture 1 -crf 20; 4:2:0 8-bit, 10-bit, and with
// an alpha plane), all from source.png. The Rust tests are in crates/sharex-photo-editor/tests/image_io.rs.
using System.Runtime.InteropServices;
using System.Text;
using System.Windows.Media;
using System.Windows.Media.Imaging;
using ShareX.PhotoEditor.Core;
using SkiaSharp;

static class Part18
{
    /// <summary>The cut-off copies: the file, and how many bytes of it are kept (the same as the Rust test).</summary>
    public static readonly (string File, Func<int, int> Keep)[] Cut = [("hevc.heic", n => n / 2), ("av1.avif", n => n - 60)];

    static string Outcome(string path)
    {
        try { using PhotoDocument _ = ImageIO.Open(path); return "opened"; }
        catch (DocumentOpenException e) { return e.Message; }
    }

    /// <summary>
    /// Writes heif.txt and heif.bin. The pixels depend on this machine's HEIF, HEVC and AV1 codecs, so nothing is
    /// replaced unless WIC decodes every intact file. <paramref name="required"/> (the "heif" mode) throws then; the
    /// full run leaves the committed files as they are and says so.
    /// </summary>
    public static void Write(string output, bool required)
    {
        string dir = Path.Combine(output, "heif");
        if (!Directory.Exists(dir))
        {
            string none = $"no HEIF test files in {dir}: they are committed in crates/sharex-photo-editor/tests/golden/heif";
            if (required) throw new DirectoryNotFoundException(none);
            Console.WriteLine($"heif.txt and heif.bin left as they are: {none}");
            return;
        }
        string scratch = Path.Combine(Path.GetTempPath(), "photo-editor-parity-heif");
        Directory.CreateDirectory(scratch);
        List<string> files = Directory.GetFiles(dir).Where(f => !f.EndsWith(".png")).Order(StringComparer.Ordinal).ToList();
        foreach ((string file, Func<int, int> keep) in Cut)
        {
            byte[] bytes = File.ReadAllBytes(Path.Combine(dir, file));
            string cut = Path.Combine(scratch, "cut_" + file);
            File.WriteAllBytes(cut, bytes[..keep(bytes.Length)]);
            files.Add(cut);
        }
        StringBuilder sb = new();
        List<(string Name, SKBitmap Bitmap)> pixels = [];
        List<string> missing = [];
        foreach (string path in files)
        {
            string name = Path.GetFileName(path);
            sb.Append($"file {name}: {Outcome(path)}\n");
            try
            {
                using FileStream fs = File.OpenRead(path);
                BitmapDecoder decoder = BitmapDecoder.Create(fs, BitmapCreateOptions.PreservePixelFormat | BitmapCreateOptions.IgnoreColorProfile, BitmapCacheOption.OnLoad);
                BitmapSource frame = new FormatConvertedBitmap(decoder.Frames[0], PixelFormats.Bgra32, null, 0);
                PngBitmapEncoder png = new();
                png.Frames.Add(BitmapFrame.Create(frame));
                using MemoryStream ms = new();
                png.Save(ms);
                ms.Position = 0;
                SKBitmap bitmap = SKBitmap.Decode(ms);
                sb.Append($"wic {name}: {bitmap.Width}x{bitmap.Height}\n");
                pixels.Add((name, bitmap));
            }
            catch (Exception e)
            {
                sb.Append($"wic {name}: failed 0x{Marshal.GetHRForException(e):X8}\n");
                if (!name.StartsWith("cut_")) missing.Add(name);
            }
        }
        if (missing.Count > 0)
        {
            string why = $"WIC can't decode {string.Join(", ", missing)}: this machine lacks the HEIF, HEVC or AV1 codec";
            if (required) throw new InvalidOperationException(why);
            Console.WriteLine($"heif.txt and heif.bin left as they are: {why}");
            return;
        }
        using (PixelWriter w = new(Path.Combine(output, "heif.bin")))
        {
            foreach ((string name, SKBitmap bitmap) in pixels) { w.Add($"wic/{name}", bitmap); bitmap.Dispose(); }
        }
        File.WriteAllText(Path.Combine(output, "heif.txt"), sb.ToString().ReplaceLineEndings("\n"));
    }
}
