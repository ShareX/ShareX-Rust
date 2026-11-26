// The reference for the Rust port of ShareX.ImageEffectsLib (the Image effects window's presets).
// Usage: PresetRef defaults   prints every effect with its default values, serialized as TaskSettings saves them.
using System.Globalization;
using Newtonsoft.Json;
using Newtonsoft.Json.Converters;
using ShareX.HelpersLib;
using ShareX.ImageEffectsLib;

static class Program
{
    static IEnumerable<Type> EffectTypes() => typeof(ImageEffect).Assembly.GetTypes()
        .Where(t => !t.IsAbstract && typeof(ImageEffect).IsAssignableFrom(t))
        .OrderBy(t => t.Namespace).ThenBy(t => t.Name, StringComparer.Ordinal);

    static JsonSerializer Serializer()
    {
        // SettingsBase.SaveInternal's serializer.
        var s = new JsonSerializer { ContractResolver = new WritablePropertiesOnlyResolver(), Formatting = Formatting.Indented };
        s.Converters.Add(new StringEnumConverter());
        s.DateTimeZoneHandling = DateTimeZoneHandling.Utc;
        return s;
    }

    static int Main(string[] args)
    {
        Console.OutputEncoding = new System.Text.UTF8Encoding(false);
        // English names and default texts whatever the Windows language (`Strings` reads the UI culture).
        CultureInfo.DefaultThreadCurrentCulture = CultureInfo.InvariantCulture;
        CultureInfo.DefaultThreadCurrentUICulture = CultureInfo.InvariantCulture;
        CultureInfo.CurrentUICulture = CultureInfo.InvariantCulture;
        CultureInfo.CurrentCulture = CultureInfo.InvariantCulture;
        if (args[0] == "defaults")
        {
            var preset = new ImageEffectPreset { Name = "All" };
            foreach (var t in EffectTypes()) preset.Effects.Add((ImageEffect)Activator.CreateInstance(t, true));
            var w = new StringWriter();
            Serializer().Serialize(w, new List<ImageEffectPreset> { preset, ImageEffectPreset.GetDefaultPreset() });
            Console.WriteLine(w.ToString());
            return 0;
        }
        if (args[0] == "schema")
        {
            Console.Write(Schema.Rust(Serializer()));
            return 0;
        }
        if (args[0] == "apply")
        {
            // apply <Type> <in.png> <out.png> [Property=<JSON value> ...]: the effect with these values, read as Json.NET
            // reads a saved preset, run on the image as the after capture task runs it.
            var json = new Newtonsoft.Json.Linq.JObject { ["$type"] = $"ShareX.ImageEffectsLib.{args[1]}, ShareX.ImageEffectsLib" };
            foreach (var a in args.Skip(4))
            {
                var kv = a.Split('=', 2);
                Newtonsoft.Json.Linq.JToken value;
                try { value = Newtonsoft.Json.Linq.JToken.Parse(kv[1]); } catch (JsonReaderException) { value = kv[1]; }
                json[kv[0]] = value;
            }
            var reader = JsonSerializer.Create(new JsonSerializerSettings
            {
                TypeNameHandling = TypeNameHandling.Auto,
                ObjectCreationHandling = ObjectCreationHandling.Replace,
                Converters = { new StringEnumConverter() },
            });
            var effect = (ImageEffect)json.ToObject(typeof(ImageEffect), reader);
            using var src = SkiaSharp.SKBitmap.Decode(args[2]);
            using var bmp = src.Copy(SkiaSharp.SKColorType.Bgra8888);
            using var result = effect.Apply(bmp.Copy());
            if (result == null) { Console.WriteLine("NULL"); return 2; }
            using var img = SkiaSharp.SKImage.FromBitmap(result);
            using var data = img.Encode(SkiaSharp.SKEncodedImageFormat.Png, 100);
            File.WriteAllBytes(args[3], data.ToArray());
            return 0;
        }
        if (args[0] == "names")
        {
            foreach (var t in EffectTypes()) Console.WriteLine($"{t.Name}\t{Activator.CreateInstance(t, true)}");
            return 0;
        }
        return 1;
    }
}

// Writes crates/sharex-core/src/image_effects/schema.rs: every effect's browsable properties in the order the options
// panel lists them (`TypeDescriptor.GetProperties`), with their kind, default value as saved, English name and
// description fallbacks, and the clamps of their setters, found by setting extreme values and reading them back.
static class Schema
{
    static string Lit(string s) => "\"" + s.Replace("\\", "\\\\").Replace("\"", "\\\"").Replace("\r", "").Replace("\n", "\\n") + "\"";

    static string Num(double v) => v.ToString("R", CultureInfo.InvariantCulture) is var s && (s.Contains('.') || s.Contains('E')) ? s : s + ".0";

    static string Clamp(object effect, System.ComponentModel.PropertyDescriptor p, bool floating)
    {
        object original = p.GetValue(effect);
        object Set(double v) { p.SetValue(effect, Convert.ChangeType(v, p.PropertyType, CultureInfo.InvariantCulture)); return p.GetValue(effect); }
        // The probes stay inside the property type's own range (0 to 255 for a byte), which is then no clamp.
        double low = p.PropertyType == typeof(byte) ? 0 : -1_000_000, high = p.PropertyType == typeof(byte) ? 255 : 1_000_000;
        double lo = Convert.ToDouble(Set(low), CultureInfo.InvariantCulture);
        double hi = Convert.ToDouble(Set(high), CultureInfo.InvariantCulture);
        p.SetValue(effect, original);
        // A float property's clamp is written as the float it is (0.1, not 0.10000000149011612).
        string Fmt(double v) => floating ? Num(double.Parse(((float)v).ToString("R", CultureInfo.InvariantCulture), CultureInfo.InvariantCulture)) : Num(v);
        string min = lo > low ? $"Some({Fmt(lo)})" : "None";
        string max = hi < high ? $"Some({Fmt(hi)})" : "None";
        return $"min: {min}, max: {max}";
    }

    static string Kind(object effect, System.ComponentModel.PropertyDescriptor p)
    {
        Type t = p.PropertyType;
        if (t == typeof(bool)) return "PropKind::Bool";
        if (t.IsEnum)
        {
            bool flags = t.GetCustomAttributes(typeof(FlagsAttribute), false).Length > 0;
            string resource = t.Name switch
            {
                "ImageContentAlignment" => "ContentAlignment",
                "ImageSides" => "AnchorStyles",
                "ImageDashStyle" => "DashStyle",
                "ImageGradientMode" => "LinearGradientMode",
                "ImageCompositingMode" => "CompositingMode",
                "ImageTextRenderingMode" => "TextRenderingHint",
                _ => t.Name
            };
            resource = System.Text.RegularExpressions.Regex.Replace(resource, "[^A-Za-z0-9]+", "_").Trim('_');
            var values = Enum.GetValues(t).Cast<object>().Select(v =>
            {
                string name = Enum.GetName(t, v);
                var desc = t.GetField(name)?.GetCustomAttributes(typeof(System.ComponentModel.DescriptionAttribute), false)
                    .OfType<System.ComponentModel.DescriptionAttribute>().FirstOrDefault()?.Description ?? Helpers.GetProperName(name);
                return $"EnumValue {{ name: {Lit(name)}, value: {Convert.ToInt64(v, CultureInfo.InvariantCulture)}, label: {Lit(desc)} }}";
            });
            return $"PropKind::Enum {{ resource: {Lit(resource)}, flags: {(flags ? "true" : "false")}, values: &[{string.Join(", ", values)}] }}";
        }
        if (t == typeof(int) || t == typeof(long) || t == typeof(short)) return $"PropKind::Int {{ {Clamp(effect, p, false)} }}";
        if (t == typeof(byte)) return $"PropKind::Byte {{ {Clamp(effect, p, false)} }}";
        if (t == typeof(float) || t == typeof(double) || t == typeof(decimal)) return $"PropKind::Float {{ {Clamp(effect, p, true)} }}";
        if (t == typeof(System.Drawing.Color)) return "PropKind::Color";
        if (t == typeof(System.Drawing.Point)) return "PropKind::Point";
        if (t == typeof(System.Drawing.Size)) return "PropKind::Size";
        if (t == typeof(ImageMargins)) return "PropKind::Margins";
        if (t == typeof(GradientInfo)) return "PropKind::Gradient";
        if (t == typeof(ImageFont)) return "PropKind::Font";
        if (t == typeof(string))
        {
            string editor = p.Attributes.OfType<System.ComponentModel.EditorAttribute>().FirstOrDefault()?.EditorTypeName ?? "";
            if (editor.Contains("DirectoryNameEditor", StringComparison.Ordinal)) return "PropKind::Folder";
            if (editor.Contains("FileNameEditor", StringComparison.Ordinal)) return "PropKind::File";
            return "PropKind::Text";
        }
        return $"PropKind::Other({Lit(t.Name)})";
    }

    public static string Rust(JsonSerializer serializer)
    {
        var sb = new System.Text.StringBuilder();
        sb.AppendLine("// Generated by `scripts/preset-effects/gen-schema.sh` from legacy/ShareX.ImageEffectsLib. Do not edit.");
        sb.AppendLine();
        sb.AppendLine("use super::schema_types::*;");
        sb.AppendLine();
        sb.AppendLine("pub static EFFECTS: &[EffectDef] = &[");
        // In the Add effect menu's order (`ImageEffectCatalog`).
        foreach (ImageEffectDefinition definition in ImageEffectCatalog.All)
        {
            Type t = definition.EffectType;
            object effect = Activator.CreateInstance(t, true);
            var json = Newtonsoft.Json.Linq.JObject.FromObject(effect, serializer);
            string group = definition.CategoryResourceKey.Replace("ImageEffectCategory_", "");
            string name = t.GetCustomAttributes(typeof(System.ComponentModel.DescriptionAttribute), false)
                .OfType<System.ComponentModel.DescriptionAttribute>().FirstOrDefault()?.Description ?? Helpers.GetProperName(t.Name);
            sb.AppendLine("    EffectDef {");
            sb.AppendLine($"        type_name: {Lit(t.Name)},");
            sb.AppendLine($"        name: {Lit(name)},");
            sb.AppendLine($"        group: EffectGroup::{group},");
            // Effects whose constructor skips `ApplyDefaultPropertyValues` leave `Name` null, which Json.NET writes.
            sb.AppendLine($"        null_name: {(json.ContainsKey("Name") ? "true" : "false")},");
            sb.AppendLine("        props: &[");
            foreach (var p in System.ComponentModel.TypeDescriptor.GetProperties(effect).Cast<System.ComponentModel.PropertyDescriptor>()
                .Where(x => x.IsBrowsable && !x.IsReadOnly))
            {
                string def = json[p.Name]?.ToString(Formatting.None) ?? "null";
                string desc = p.Description ?? "";
                sb.AppendLine($"            PropDef {{ name: {Lit(p.Name)}, label: {Lit(Helpers.GetProperName(p.DisplayName))}, description: {Lit(desc)}, kind: {Kind(effect, p)}, default: {Lit(def)} }},");
            }
            sb.AppendLine("        ],");
            sb.AppendLine("    },");
        }
        sb.AppendLine("];");
        return sb.ToString();
    }
}
