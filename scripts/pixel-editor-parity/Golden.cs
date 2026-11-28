using System.Globalization;
using System.Text;
using System.Text.Json;
using System.Text.Json.Nodes;
using ShareX.PixelEditor.Core;
using SkiaSharp;

namespace PixelEditorRef;

/// <summary>The same small xorshift generator as `tests/common/mod.rs`, so both sides make the same inputs.</summary>
public sealed class Rng(uint seed)
{
    private uint _state = seed == 0 ? 1u : seed;

    public uint Next()
    {
        uint x = _state;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        _state = x;
        return x;
    }

    public int Int(int n) => (int)(Next() % (uint)n);

    /// <summary>A colour whose alpha is often 0, 255 or near an edge, so the special cases come up.</summary>
    public uint Color()
    {
        uint rgb = Next() & 0xFFFFFF;
        int[] alphas = [0, 255, 255, 255, 128, 127, 1, 254];
        int pick = Int(10);
        int a = pick < alphas.Length ? alphas[pick] : Int(256);
        return ((uint)a << 24) | rgb;
    }

    /// <summary>A colour from a small set of channel values, so sorts and reductions meet ties.</summary>
    public uint CoarseColor()
    {
        int r = Int(9) * 32, g = Int(9) * 32, b = Int(9) * 32;
        return Argb.Make(255, r, g, b);
    }

    public PixelBuffer Buffer(int w, int h, bool coarse = false)
    {
        PixelBuffer buffer = new(w, h);
        for (int i = 0; i < buffer.Pixels.Length; i++)
        {
            uint c = coarse ? CoarseColor() : Color();
            buffer.Pixels[i] = c >> 24 == 0 ? 0 : c;
        }
        return buffer;
    }

    public float Unit() => Int(1001) / 1000f;
}

/// <summary>Collects named results and writes them as one golden file.</summary>
public sealed class Golden(string name)
{
    private readonly JsonArray _checks = [];

    public string Name { get; } = name;

    public void Add(string check, JsonNode? value) => _checks.Add(new JsonObject { ["name"] = check, ["value"] = value });

    public void Write(string directory)
    {
        JsonObject root = new()
        {
            ["generator"] = "scripts/pixel-editor-parity (C# ShareX.PixelEditor/Core)",
            ["checks"] = _checks
        };
        string text = root.ToJsonString(new JsonSerializerOptions { WriteIndented = true }).Replace("\r\n", "\n") + "\n";
        File.WriteAllText(Path.Combine(directory, Name + ".json"), text, new UTF8Encoding(false));
    }

    // ------------------------------------------------------------------ encodings shared with the Rust tests

    public static string Hex(uint c) => c.ToString("X8", CultureInfo.InvariantCulture);

    public static JsonArray Colors(IEnumerable<uint> colors) => [.. colors.Select(c => (JsonNode)Hex(c))];

    /// <summary>A float as the hex of its bits, so it compares exactly.</summary>
    public static string F(float f) => BitConverter.SingleToUInt32Bits(f).ToString("X8", CultureInfo.InvariantCulture);

    public static string Buffer(PixelBuffer? b)
    {
        if (b == null) return "null";
        StringBuilder text = new();
        text.Append(CultureInfo.InvariantCulture, $"{b.Width}x{b.Height}:");
        foreach (uint p in b.Pixels) text.Append(Hex(p));
        return text.ToString();
    }

    public static JsonNode Rect(SKRectI r) => new JsonArray(r.Left, r.Top, r.Right, r.Bottom);

    public static JsonNode? Rect(SKRectI? r) => r is SKRectI v ? Rect(v) : null;

    public static JsonNode? Mask(SelectionMask? m)
    {
        if (m == null) return null;
        return new JsonObject
        {
            ["w"] = m.Width,
            ["h"] = m.Height,
            ["bounds"] = Rect(m.Bounds),
            ["data"] = new string(m.Data.Select(v => v ? '1' : '0').ToArray())
        };
    }

    public static JsonNode Ints(IEnumerable<int> values) => new JsonArray([.. values.Select(v => (JsonNode)v)]);
}
