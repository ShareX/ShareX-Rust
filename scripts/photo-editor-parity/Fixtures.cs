// Shared inputs and output writers for the Photo editor parity harness. The Rust tests build the same inputs
// (crates/sharex-photo-editor/tests/common/mod.rs), so the patterns are integer formulas, not files.
using System.Globalization;
using System.Text;
using ShareX.PhotoEditor.Core;
using SkiaSharp;

static class Fixtures
{
    public const int Size = 16;

    /// <summary>A premultiplied 0xAARRGGBB pixel of one of the test patterns.</summary>
    public static uint Pattern(int kind, int x, int y, int w, int h)
    {
        int a, r, g, b;
        switch (kind)
        {
            case 0:
                a = new[] { 255, 255, 200, 128, 64, 0 }[(x / 3 + y / 5) % 6];
                r = x * 255 / (w - 1); g = y * 255 / (h - 1); b = ((x ^ y) * 16) & 255;
                break;
            case 1:
                a = new[] { 255, 180, 90, 255, 30 }[(x + 2 * y) % 5];
                r = 255 - x * 255 / (w - 1); g = (x * y * 7) & 255; b = y * 255 / (h - 1);
                break;
            default:
                a = new[] { 255, 230, 140 }[(x + y) % 3];
                r = (x * 47) & 255; g = 255 - y * 255 / (h - 1); b = (x * y * 13) & 255;
                break;
        }
        uint pa = (uint)a, pr = (uint)((r * a + 127) / 255), pg = (uint)((g * a + 127) / 255), pb = (uint)((b * a + 127) / 255);
        return (pa << 24) | (pr << 16) | (pg << 8) | pb;
    }

    public static byte MaskPattern(int kind, int x, int y, int w, int h) => kind switch
    {
        0 => (byte)((x + y) * 255 / (w + h - 2)),
        _ => (byte)(x < w / 2 ? 255 : y * 255 / (h - 1))
    };

    public static PixelSurface Surface(int kind, int w = Size, int h = Size)
    {
        PixelSurface s = PixelSurface.CreateColor(w, h);
        Span<uint> px = s.GetPixelSpan();
        int stride = s.RowBytes / 4;
        for (int y = 0; y < h; y++)
            for (int x = 0; x < w; x++)
                px[y * stride + x] = Pattern(kind, x, y, w, h);
        return s;
    }

    /// <summary>A one-pixel-high tile: the first row of a pattern two pixels high.</summary>
    public static PixelSurface Row(int kind, int w)
    {
        PixelSurface s = PixelSurface.CreateColor(w, 1);
        Span<uint> px = s.GetPixelSpan();
        for (int x = 0; x < w; x++) px[x] = Pattern(kind, x, 0, w, 2);
        return s;
    }

    public static PixelSurface Mask(int kind, int w = Size, int h = Size)
    {
        PixelSurface m = PixelSurface.CreateMask(w, h);
        Span<byte> px = m.GetSpan();
        for (int y = 0; y < h; y++)
            for (int x = 0; x < w; x++)
                px[y * m.RowBytes + x] = MaskPattern(kind, x, y, w, h);
        return m;
    }

    /// <summary>A mask that is 255 inside a rectangle and 0 outside.</summary>
    public static PixelSurface RectMask(int left, int top, int right, int bottom)
    {
        PixelSurface m = PixelSurface.CreateMask(Size, Size);
        Span<byte> px = m.GetSpan();
        for (int y = top; y < bottom; y++)
            for (int x = left; x < right; x++) px[y * m.RowBytes + x] = 255;
        return m;
    }

    public static RasterLayer Raster(string name, int kind, int w = Size, int h = Size, int ox = 0, int oy = 0) =>
        new(name, Surface(kind, w, h), new SKPointI(ox, oy));

    public static PhotoDocument Doc(params Layer[] layers)
    {
        PhotoDocument doc = new(Size, Size, 72, createBackground: false) { Title = "Test" };
        foreach (Layer layer in layers) doc.Root.Add(layer);
        doc.ActiveLayer = doc.Root.Children.LastOrDefault();
        return doc;
    }

    /// <summary>Premultiplied RGBA bytes of a BGRA premultiplied bitmap or surface.</summary>
    public static byte[] Rgba(SKBitmap bitmap)
    {
        byte[] result = new byte[bitmap.Width * bitmap.Height * 4];
        int i = 0;
        for (int y = 0; y < bitmap.Height; y++)
        {
            for (int x = 0; x < bitmap.Width; x++)
            {
                uint p = ShareX.PhotoEditor.Imaging.ImageOps.GetPixel(bitmap, x, y);
                result[i++] = (byte)(p >> 16); result[i++] = (byte)(p >> 8); result[i++] = (byte)p; result[i++] = (byte)(p >> 24);
            }
        }
        return result;
    }

    public static byte[] MaskBytes(PixelSurface mask)
    {
        byte[] result = new byte[mask.Width * mask.Height];
        Span<byte> span = mask.GetSpan();
        for (int y = 0; y < mask.Height; y++)
            for (int x = 0; x < mask.Width; x++) result[y * mask.Width + x] = span[y * mask.RowBytes + x];
        return result;
    }

    public static string Hash(byte[] data)
    {
        ulong h = 0xcbf29ce484222325;
        foreach (byte b in data) { h ^= b; h *= 0x100000001b3; }
        return h.ToString("x16");
    }

    public static string F(float v) => v.ToString(CultureInfo.InvariantCulture);
}

/// <summary>Writes the pixel goldens: a list of named premultiplied RGBA images.</summary>
sealed class PixelWriter : IDisposable
{
    private readonly BinaryWriter _w;
    public int Count { get; private set; }

    public PixelWriter(string path)
    {
        _w = new BinaryWriter(File.Create(path));
        _w.Write(Encoding.ASCII.GetBytes("SXPEGLD1"));
    }

    public void Add(string name, SKBitmap bitmap) => Add(name, bitmap.Width, bitmap.Height, Fixtures.Rgba(bitmap));

    public void Add(string name, int width, int height, byte[] rgba)
    {
        byte[] n = Encoding.UTF8.GetBytes(name);
        _w.Write((ushort)n.Length); _w.Write(n);
        _w.Write(width); _w.Write(height);
        _w.Write(rgba.Length); _w.Write(rgba);
        Count++;
    }

    public void Dispose() => _w.Dispose();
}

/// <summary>Text dump of a document's structure, the same as the Rust tests print.</summary>
static class Dump
{
    public static string Document(PhotoDocument doc)
    {
        StringBuilder sb = new();
        sb.Append($"doc {doc.Width}x{doc.Height} res={Fixtures.F(doc.Resolution)} active={Name(doc.ActiveLayer)} editingMask={B(doc.EditingMask)}");
        List<string> selected = doc.SelectedLayers.Select(l => l.Name).ToList();
        sb.Append($" selected=[{string.Join(",", selected)}]");
        sb.Append($" selection={(doc.Selection != null ? Fixtures.Hash(Fixtures.MaskBytes(doc.Selection)) : "-")}\n");
        void Walk(GroupLayer group, int depth)
        {
            foreach (Layer layer in group.Children)
            {
                sb.Append(new string(' ', depth * 2)).Append(Layer(layer)).Append('\n');
                if (layer is GroupLayer g) Walk(g, depth + 1);
            }
        }
        Walk(doc.Root, 1);
        return sb.ToString();
    }

    public static string Layer(Layer l)
    {
        StringBuilder sb = new();
        sb.Append($"{l.Kind} \"{l.Name}\" vis={B(l.Visible)} op={Fixtures.F(l.Opacity)} fill={Fixtures.F(l.FillOpacity)} blend={l.BlendMode} clip={B(l.IsClipped)}");
        sb.Append($" locks={B(l.LockTransparency)}{B(l.LockPixels)}{B(l.LockPosition)}{B(l.LockAll)} bg={B(l.IsBackground)} link={l.LinkId}");
        sb.Append($" mask={(l.Mask != null ? Fixtures.Hash(Fixtures.MaskBytes(l.Mask)) : "-")} maskOn={B(l.MaskEnabled)}");
        switch (l)
        {
            case RasterLayer r:
                sb.Append($" off={r.Offset.X},{r.Offset.Y} size={r.Surface.Width}x{r.Surface.Height} px={Fixtures.Hash(Fixtures.Rgba(r.Surface.Bitmap))}");
                break;
            case GroupLayer g:
                sb.Append($" expanded={B(g.Expanded)} artboard={(g.ArtboardBounds is SKRectI a ? $"{a.Left},{a.Top},{a.Right},{a.Bottom}" : "-")}");
                break;
            case FillLayer f:
                sb.Append($" fill={f.FillKind} color={ShareX.PhotoEditor.Imaging.ColorMath.ToHex(f.Color, true)} gradient={Gradient(f.Gradient)} pattern={f.Pattern?.Name ?? "-"} scale={Fixtures.F(f.PatternScale)}");
                break;
            case SmartObjectLayer so:
                sb.Append($" source={so.Source.Width}x{so.Source.Height} px={Fixtures.Hash(Fixtures.Rgba(so.Source.Bitmap))} transform={string.Join(",", so.Transform.Values.Select(Fixtures.F))} filters={so.Filters.Count}");
                break;
            case AdjustmentLayer ad:
                sb.Append($" adjustment={ad.Settings.Kind} values={string.Join(";", ad.Settings.Values.Select(v => $"{v.Key}={Fixtures.F(v.Value)}"))} gradient={(ad.Settings.Gradient != null ? Gradient(ad.Settings.Gradient) : "-")}");
                break;
        }
        LayerStyle? st = l.Style;
        sb.Append(st == null ? " style=-" : $" style={B(st.DropShadow)}{B(st.Stroke)}{B(st.OuterGlow)}{B(st.ColorOverlay)}{B(st.InnerShadow)}/{Fixtures.F(st.StrokeSize)}");
        return sb.ToString();
    }

    public static string Name(Layer? l) => l == null ? "-" : $"\"{l.Name}\"";

    public static string Gradient(GradientDefinition g) =>
        $"{g.Name}/{g.Type}/{Fixtures.F(g.Angle)}/{B(g.Reverse)}/{string.Join(";", g.Stops.Select(s => $"{Fixtures.F(s.Position)}:{ShareX.PhotoEditor.Imaging.ColorMath.ToHex(s.Color, true)}"))}";

    public static string B(bool b) => b ? "1" : "0";
}
