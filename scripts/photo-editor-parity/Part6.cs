// Parity cases for opening and saving flat images (ImageIO, PE-01 part 5d). The C# core writes every format from the
// same pixels into io/cs.*, decodes those files and the Rust-written io/rs.* (from the example write_image_goldens),
// and dumps FromBitmap, the open errors and FlattenOnto. The Rust tests are crates/sharex-photo-editor/tests/image_io.rs.
using System.Text;
using ShareX.PhotoEditor.Core;
using ShareX.PhotoEditor.Imaging;
using SkiaSharp;
using static Fixtures;

static class Part6
{
    /// <summary>The files both sides write: name, and whether the pixels are opaque.</summary>
    public static readonly (string Name, bool Opaque)[] Files =
    [
        ("png.png", false), ("jpeg.jpg", true), ("lossless.webp", false), ("bmp.bmp", false), ("opaque.bmp", true), ("gif.gif", false), ("tiff.tif", false)
    ];

    static SKBitmap Source(bool opaque)
    {
        SKBitmap translucent = Surface(0, 12, 9).Bitmap;
        return opaque ? ImageIO.FlattenOnto(translucent, new SKColor(30, 60, 90)) : translucent;
    }

    /// <summary>A JPEG with an EXIF orientation inserted after its start marker.</summary>
    static byte[] WithOrientation(byte[] jpeg, ushort orientation)
    {
        byte[] tiff = [0x49, 0x49, 0x2A, 0, 8, 0, 0, 0, 1, 0, 0x12, 0x01, 3, 0, 1, 0, 0, 0, (byte)orientation, 0, 0, 0, 0, 0, 0, 0];
        byte[] app1 = [0xFF, 0xE1, 0, (byte)(2 + 6 + tiff.Length), (byte)'E', (byte)'x', (byte)'i', (byte)'f', 0, 0, .. tiff];
        return [.. jpeg[..2], .. app1, .. jpeg[2..]];
    }

    public static void Write(string output)
    {
        string io = Path.Combine(output, "io");
        Directory.CreateDirectory(io);
        foreach ((string name, bool opaque) in Files)
        {
            using SKBitmap source = Source(opaque);
            string path = Path.Combine(io, "cs_" + name);
            if (name == "lossless.webp") ImageIO.SaveBitmap(source, path, 90, lossless: true);
            else ImageIO.SaveBitmap(source, path, 90);
        }
        using (SKBitmap source = Source(true))
        {
            string jpeg = Path.Combine(io, "cs_jpeg.jpg");
            File.WriteAllBytes(Path.Combine(io, "orientation6.jpg"), WithOrientation(File.ReadAllBytes(jpeg), 6));
            File.WriteAllBytes(Path.Combine(io, "orientation2.jpg"), WithOrientation(File.ReadAllBytes(jpeg), 2));
        }
        // Files only C# writes: lossy WebP (the Rust encoder is lossless only), an icon holding a PNG, and a project
        // whose document.json is damaged inside the zip.
        using (SKBitmap source = Source(false)) ImageIO.SaveBitmap(source, Path.Combine(io, "lossy.webp"), 90);
        byte[] png = File.ReadAllBytes(Path.Combine(io, "cs_png.png"));
        byte[] ico = [0, 0, 1, 0, 1, 0, 12, 9, 0, 0, 1, 0, 32, 0, .. BitConverter.GetBytes(png.Length), 22, 0, 0, 0, .. png];
        File.WriteAllBytes(Path.Combine(io, "icon.ico"), ico);
        string corrupt = Path.Combine(io, "corrupt.sxpe");
        using (FileStream fs = File.Create(corrupt))
        using (System.IO.Compression.ZipArchive zip = new(fs, System.IO.Compression.ZipArchiveMode.Create))
        using (StreamWriter json = new(zip.CreateEntry("document.json", System.IO.Compression.CompressionLevel.Optimal).Open()))
        {
            json.Write("{\"Version\": 1, \"Width\": 4, \"Height\": 4, \"Layers\": [], \"Guides\": [" + string.Join(",", Enumerable.Range(0, 200).Select(i => $"{{\"Horizontal\": true, \"Position\": {i}}}")) + "]}");
        }
        byte[] damaged = File.ReadAllBytes(corrupt);
        for (int i = 50; i < 60; i++) damaged[i] ^= 0x5A;
        File.WriteAllBytes(corrupt, damaged);

        using (PixelWriter w = new(Path.Combine(output, "image_io.bin")))
        {
            foreach (string file in Directory.GetFiles(io).Select(Path.GetFileName).Order(StringComparer.Ordinal)!)
            {
                if (file!.EndsWith(".tmp")) continue;
                using SKBitmap? decoded = ImageIO.DecodeImage(Path.Combine(io, file));
                if (decoded != null) w.Add($"decode/{file}", decoded);
            }
            foreach (SKColor background in new[] { new SKColor(30, 60, 90), new SKColor(200, 100, 50, 128) })
            {
                using SKBitmap source = Source(false);
                using SKBitmap flat = ImageIO.FlattenOnto(source, background);
                w.Add($"flatten/{ColorMath.ToHex(background, true)}", flat);
            }
        }

        StringBuilder sb = new();
        foreach (bool opaque in new[] { false, true })
        {
            using SKBitmap source = Source(opaque);
            using PhotoDocument doc = ImageIO.FromBitmap(source, "Pic");
            Layer l = doc.Root.Children[0];
            sb.Append($"from_bitmap opaque={Dump.B(opaque)} title={doc.Title} layer=\"{l.Name}\" bg={Dump.B(l.IsBackground)} lockPos={Dump.B(l.LockPosition)} lockAlpha={Dump.B(l.LockTransparency)} active={Dump.Name(doc.ActiveLayer)} res={F(doc.Resolution)} {doc.Width}x{doc.Height}\n");
        }
        using (PhotoDocument opened = ImageIO.Open(Path.Combine(io, "cs_png.png")))
        {
            sb.Append($"open title={opened.Title} path={Path.GetFileName(opened.FilePath)} layer=\"{opened.Root.Children[0].Name}\"\n");
        }
        string Message(string path)
        {
            try { using PhotoDocument _ = ImageIO.Open(path); return "opened"; }
            catch (FileNotFoundException e) { return "not found: " + e.Message; }
            catch (DocumentOpenException e) { return e.Message; }
        }
        string scratch = Path.Combine(Path.GetTempPath(), "photo-editor-parity");
        Directory.CreateDirectory(scratch);
        File.WriteAllText(Path.Combine(scratch, "garbage.png"), "not an image");
        File.WriteAllText(Path.Combine(scratch, "garbage.sxpe"), "not a zip");
        using (FileStream fs = File.Create(Path.Combine(scratch, "newer.sxpe")))
        using (System.IO.Compression.ZipArchive zip = new(fs, System.IO.Compression.ZipArchiveMode.Create))
        using (StreamWriter json = new(zip.CreateEntry("document.json").Open()))
        {
            json.Write("{\"Version\": 2, \"Width\": 4, \"Height\": 4}");
        }
        foreach (string name in new[] { "missing.png", "garbage.png", "garbage.sxpe", "newer.sxpe" })
        {
            sb.Append($"error {name}: {Message(Path.Combine(scratch, name))}\n");
        }
        sb.Append($"error corrupt.sxpe: {Message(corrupt)}\n");
        foreach (string name in new[] { "a.SXPE", "a.png", "a.JPG", "a.heic", "a.txt", "a", ".sxpe", "a.", "dir/.png", "a.png/", "a.sxpe/." })
        {
            sb.Append($"kind {name} project={Dump.B(ImageIO.IsProject(name))} supported={Dump.B(ImageIO.IsSupported(name))}\n");
        }
        sb.Append($"filter {ImageIO.BuildOpenFilter()}\n");
        foreach (FileFormatInfo f in ImageIO.Formats) sb.Append($"format {f.Name} {string.Join(",", f.Extensions)} save={Dump.B(f.CanSave)}\n");
        File.WriteAllText(Path.Combine(output, "image_io.txt"), sb.ToString().ReplaceLineEndings("\n"));
    }
}
