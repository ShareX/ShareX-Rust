// Writes the ShareX 22.5 settings files in ../ (see ../README.md): fills ApplicationConfig, HotkeysConfig and
// UploadersConfig with non-default values and saves them with SettingsBase's own serializer; also reloads files Rust saved
// with SettingsBase's own loader settings.
using System.Collections;
using System.Drawing;
using System.Reflection;
using System.Text;
using Newtonsoft.Json;
using Newtonsoft.Json.Converters;
using Newtonsoft.Json.Serialization;
using ShareX;
using ShareX.HelpersLib;
using ShareX.UploadersLib;

static class Program
{
    static int Main(string[] args)
    {
        try
        {
            if (args[0] == "gen") return Gen(args[1]);
            if (args[0] == "reload") return Reload(args[1], args[2]);
            Console.Error.WriteLine("usage: spgen gen <outdir> | reload <inputDir> <rustOutDir>");
            return 2;
        }
        catch (Exception e)
        {
            Console.Error.WriteLine(e);
            return 1;
        }
    }

    static readonly Type[] Roots = { typeof(ApplicationConfig), typeof(HotkeysConfig), typeof(UploadersConfig) };

    static int Gen(string outDir)
    {
        Directory.CreateDirectory(outDir);
        var inventory = new SortedDictionary<string, SortedSet<string>>();

        // Main variant: positive numbers, last enum value.
        var mainFiller = new Filler(inventory) { EnumIndex = -1, Negative = false };
        WriteAll(mainFiller, Path.Combine(outDir, "main"), dpapiVariant: true);

        // A fresh install: new T() untouched.
        WriteDefaults(Path.Combine(outDir, "defaults"));
        WriteAll(new Filler(null) { NullStrings = true }, Path.Combine(outDir, "nullstr"), dpapiVariant: false);
        WriteAll(new Filler(null) { NullCollections = true }, Path.Combine(outDir, "nullcoll"), dpapiVariant: false);
        WriteAll(new Filler(null) { NullObjects = true }, Path.Combine(outDir, "nullobj"), dpapiVariant: false);

        {
            string src = File.ReadAllText(Path.Combine(outDir, "main", "UploadersConfig.dpapi.json"));
            string bad = System.Text.RegularExpressions.Regex.Replace(src, "\\$DPAPIEncrypted\\$[A-Za-z0-9+/=]+", "$$DPAPIEncrypted$$AAAAAAAA");
            string tmp = Path.Combine(outDir, "dpapifail-src.tmp");
            File.WriteAllText(tmp, bad);
            UploadersConfig loaded = UploadersConfig.Load(tmp, null, false);
            File.Delete(tmp);
            Directory.CreateDirectory(Path.Combine(outDir, "dpapifail"));
            SetVersion(loaded);
            WriteSettings(loaded, Path.Combine(outDir, "dpapifail", "UploadersConfig.json"), true);
        }

        // Negative signed numbers variant.
        WriteAll(new Filler(null) { EnumIndex = -1, Negative = true }, Path.Combine(outDir, "neg"), dpapiVariant: false);

        // Enum sweep: variant k sets every non-flags enum to its k-th defined value (skipped when k >= count-1,
        // which the main variant covers). Flags enums get value k as a single flag.
        int maxCount = mainFiller.MaxEnumCount;
        int written = 0;
        for (int k = 0; k < maxCount - 1; k++)
        {
            var f = new Filler(null) { EnumIndex = k, Negative = false };
            WriteAll(f, Path.Combine(outDir, $"enum{k:D3}"), dpapiVariant: false);
            written++;
        }

        using (var w = new StreamWriter(Path.Combine(outDir, "types.txt")))
        {
            foreach (var kv in inventory) w.WriteLine($"{kv.Key}\t{string.Join(" | ", kv.Value.Take(6))}");
            w.WriteLine($"# enum variants: {written} (max enum count {maxCount}: {mainFiller.MaxEnumName})");
            foreach (var u in mainFiller.Unhandled) w.WriteLine("# UNHANDLED " + u);
        }
        Console.WriteLine($"generated main, neg and {written} enum variants into {outDir}");
        return 0;
    }

    static void WriteAll(Filler filler, string dir, bool dpapiVariant)
    {
        Directory.CreateDirectory(dir);
        foreach (Type t in Roots)
        {
            filler.ResetCounters();
            object root = Activator.CreateInstance(t);
            filler.FillObject(root, t.Name, 0, new List<Type>());
            if (root is HotkeysConfig hk && hk.Hotkeys != null && hk.Hotkeys.Count > 0)
            {
                // A third, realistic hotkey: default task settings, cleaned up like SettingManager.CleanupHotkeysConfig.
                hk.Hotkeys[0].HotkeyInfo.Hotkey = InputKey.Control | InputKey.Shift | InputKey.D4;
                var hs = new HotkeySettings(HotkeyType.ScreenRecorder, InputKey.Control | InputKey.Shift | InputKey.PrintScreen);
                hs.TaskSettings.Description = "x_realistic_default_hotkey";
                hs.TaskSettings.Cleanup();
                hk.Hotkeys.Add(hs);
            }
            SetVersion(root);
            WriteSettings(root, Path.Combine(dir, t.Name + ".json"), false);
            if (dpapiVariant && t == typeof(UploadersConfig))
            {
                WriteSettings(root, Path.Combine(dir, t.Name + ".dpapi.json"), true);
            }
        }
    }

    static void WriteDefaults(string dir)
    {
        Directory.CreateDirectory(dir);
        foreach (Type t in Roots)
        {
            object root = Activator.CreateInstance(t);
            if (root is HotkeysConfig hk) foreach (var h in hk.Hotkeys) h.TaskSettings?.Cleanup(); // SettingManager.CleanupHotkeysConfig
            SetVersion(root);
            WriteSettings(root, Path.Combine(dir, t.Name + ".json"), false);
        }
    }

    static void SetVersion(object root)
    {
        root.GetType().GetProperty("ApplicationVersion").SetValue(root, "22.5.0");
    }

    // SettingsBase<T>.SaveToStream(Stream, bool supportDPAPIEncryption, bool leaveOpen), private.
    static void WriteSettings(object root, string path, bool dpapi)
    {
        Type baseType = root.GetType().BaseType; // SettingsBase<T>
        MethodInfo m = baseType.GetMethod("SaveToStream", BindingFlags.NonPublic | BindingFlags.Instance);
        using var fs = new FileStream(path, FileMode.Create, FileAccess.Write);
        m.Invoke(root, new object[] { fs, dpapi, false });
    }

    // Loads each Rust output with the exact serializer settings of SettingsBase<T>.LoadInternal, records every
    // serializer error (handled or not), and re-serializes the result plainly for diffing.
    static int Reload(string inDir, string rustDir)
    {
        var report = new StringBuilder();
        foreach (Type t in Roots)
        {
            foreach (string name in new[] { t.Name + ".json", t.Name + ".dpapi.json" })
            {
                string path = Path.Combine(rustDir, name.Replace(".json", ".rust.json"));
                if (!File.Exists(path)) continue;
                var errors = new List<string>();
                object settings = null;
                string fatal = null;
                try
                {
                    using var sr = new StreamReader(path);
                    using var jr = new JsonTextReader(sr);
                    var serializer = new JsonSerializer();
                    serializer.ContractResolver = new DPAPIEncryptedStringPropertyResolver();
                    serializer.Converters.Add(new StringEnumConverter());
                    serializer.DateTimeZoneHandling = DateTimeZoneHandling.Local;
                    serializer.ObjectCreationHandling = ObjectCreationHandling.Replace;
                    serializer.Error += (s, e) =>
                    {
                        bool handled = e.ErrorContext.Error.Message.StartsWith("Error converting value");
                        errors.Add($"{(handled ? "HANDLED(enum reset to default)" : "UNHANDLED")} {e.ErrorContext.Path}: {e.ErrorContext.Error.Message}");
                        if (handled) e.ErrorContext.Handled = true;
                    };
                    settings = serializer.Deserialize(jr, t);
                }
                catch (Exception e)
                {
                    fatal = e.GetType().Name + ": " + e.Message;
                }
                report.AppendLine($"== {path}");
                if (fatal != null) report.AppendLine("  FATAL (C# SettingsBase.Load would fall back to backup/new " + t.Name + "): " + fatal);
                foreach (var e in errors) report.AppendLine("  " + e);
                if (settings != null)
                {
                    WriteSettings(settings, path.Replace(".rust.json", ".csreload.json"), false);
                }
            }
        }
        File.WriteAllText(Path.Combine(rustDir, "csreload-report.txt"), report.ToString());
        Console.Write(report.ToString());
        return 0;
    }
}

class Filler
{
    public int EnumIndex = -1; // -1: last defined value
    public bool Negative;
    public bool NullStrings, NullCollections, NullObjects;
    public int MaxEnumCount;
    public string MaxEnumName;
    public readonly SortedSet<string> Unhandled = new();
    readonly SortedDictionary<string, SortedSet<string>> inventory;
    readonly WritablePropertiesOnlyResolver resolver = new();
    int counter;

    public Filler(SortedDictionary<string, SortedSet<string>> inventory) { this.inventory = inventory; }

    public void ResetCounters() { counter = 0; }

    int Next() => ++counter;

    void Note(Type t, string path)
    {
        if (inventory == null) return;
        string k = t.FullName ?? t.Name;
        if (!inventory.TryGetValue(k, out var set)) inventory[k] = set = new SortedSet<string>();
        if (set.Count < 6) set.Add(path);
    }

    public void FillObject(object obj, string path, int depth, List<Type> stack)
    {
        Type type = obj.GetType();
        if (depth > 14 || stack.Count(x => x == type) >= 2) return;
        stack.Add(type);
        if (resolver.ResolveContract(type) is JsonObjectContract oc)
        {
            foreach (JsonProperty p in oc.Properties)
            {
                if (p.Ignored || !p.Writable || p.ValueProvider == null) continue;
                if (p.PropertyName == "ApplicationVersion") continue;
                object current;
                try { current = p.ValueProvider.GetValue(obj); } catch { current = null; }
                string childPath = path + "." + p.PropertyName;
                object value = p.PropertyType == typeof(string) && p.PropertyName.EndsWith("Hex") && !NullStrings
                    ? $"#80{(Next() % 250 + 1):X2}203C"
                    : Make(p.PropertyType, current, childPath, depth + 1, stack);
                try { p.ValueProvider.SetValue(obj, value); }
                catch (Exception e) { Unhandled.Add($"{childPath}: set failed {e.GetBaseException().Message}"); }
            }
        }
        stack.RemoveAt(stack.Count - 1);
    }

    object Make(Type t, object current, string path, int depth, List<Type> stack)
    {
        Note(t, path);
        Type nt = Nullable.GetUnderlyingType(t);
        if (nt != null) return Make(nt, null, path, depth, stack);

        if (t == typeof(string)) return NullStrings ? null : "x_" + path;
        if (t == typeof(bool)) return current is bool b ? !b : true;
        if (t.IsEnum) return MakeEnum(t);
        if (t == typeof(int)) return Num(int.MaxValue, true);
        if (t == typeof(long)) return (long)Num(int.MaxValue, true) * 1000L;
        if (t == typeof(short)) return (short)Num(30000, true);
        if (t == typeof(sbyte)) return (sbyte)Num(100, true);
        if (t == typeof(uint)) return (uint)Num(int.MaxValue, false);
        if (t == typeof(ulong)) return (ulong)Num(int.MaxValue, false);
        if (t == typeof(ushort)) return (ushort)Num(60000, false);
        if (t == typeof(byte)) return (byte)(Next() % 200 + 1);
        if (t == typeof(double)) return (Negative ? -1 : 1) * (Next() + 0.25);
        if (t == typeof(float)) return (float)((Negative ? -1 : 1) * (Next() + 0.25));
        if (t == typeof(decimal)) return (decimal)((Negative ? -1 : 1) * (Next() + 0.5));
        if (t == typeof(char)) return 'q';
        if (t == typeof(DateTime)) return new DateTime(2025, 3, 4, 5, 6, 7, DateTimeKind.Utc).AddMinutes(Next());
        if (t == typeof(DateTimeOffset)) return new DateTimeOffset(2025, 3, 4, 5, 6, 7, TimeSpan.Zero).AddMinutes(Next());
        if (t == typeof(TimeSpan)) return TimeSpan.FromSeconds(Next() + 0.5);
        if (t == typeof(Guid)) return new Guid(Next(), 2, 3, 4, 5, 6, 7, 8, 9, 10, 11);
        if (t == typeof(Version)) return new Version(1, 2, Next(), 4);
        if (t == typeof(byte[])) return new byte[] { 1, 2, (byte)Next() };
        if (t == typeof(object)) return "x_obj_" + path;
        if (t == typeof(Color)) { int n = Next(); return Color.FromArgb(128, n % 250 + 1, 20, 30); }
        if (t == typeof(Point)) { int n = Num(5000, true); return new Point(n, n + 1); }
        if (t == typeof(PointF)) { float n = Next() + 0.25f; return new PointF(Negative ? -n : n, n + 1); }
        if (t == typeof(Size)) { int n = Num(5000, false); return new Size(n, n + 1); }
        if (t == typeof(SizeF)) { float n = Next() + 0.25f; return new SizeF(n, n + 1); }
        if (t == typeof(Rectangle)) { int n = Num(5000, true); return new Rectangle(n, n + 1, Math.Abs(n) + 2, Math.Abs(n) + 3); }
        if (t == typeof(RectangleF)) { float n = Next() + 0.25f; return new RectangleF(n, n + 1, n + 2, n + 3); }
        if (t.FullName == "SkiaSharp.SKColor") { int n = Next(); return Activator.CreateInstance(t, (byte)(n % 250 + 1), (byte)20, (byte)30, (byte)128); }
        if (t.FullName == "Avalonia.Media.Color")
        {
            int n = Next();
            return t.GetMethod("FromArgb", new[] { typeof(byte), typeof(byte), typeof(byte), typeof(byte) })
                .Invoke(null, new object[] { (byte)128, (byte)(n % 250 + 1), (byte)20, (byte)30 });
        }
        if (t == typeof(ImageMargins)) { int n = Num(500, true); return new ImageMargins(n, n + 1, n + 2, n + 3); }
        if (t == typeof(ImageFont)) { Next(); return new ImageFont("Consolas", 13.5f, ImageFontStyle.Bold | ImageFontStyle.Underline, ImageFontUnit.Pixel); }
        if (t == typeof(TimeZoneInfo)) { Next(); return TimeZoneInfo.FindSystemTimeZoneById("Tokyo Standard Time"); }
        if (t.FullName == "System.Drawing.Font")
        {
            return new Font("Consolas", 13.5f, FontStyle.Bold | FontStyle.Italic);
        }

        JsonContract c = resolver.ResolveContract(t);
        if (c is JsonArrayContract ac)
        {
            if (NullCollections) return null;
            Type item = ac.CollectionItemType ?? typeof(object);
            var items = MakeItems(item, path, depth, stack);
            if (t.IsArray)
            {
                Array arr = Array.CreateInstance(item, items.Count);
                for (int i = 0; i < items.Count; i++) arr.SetValue(items[i], i);
                return arr;
            }
            object list = CreateCollection(t, item);
            if (list is IList il) { foreach (var x in items) il.Add(x); return list; }
            MethodInfo add = list?.GetType().GetMethod("Add");
            if (add != null) { foreach (var x in items) add.Invoke(list, new[] { x }); return list; }
            Unhandled.Add($"{path}: collection {t}");
            return current;
        }
        if (c is JsonDictionaryContract dc)
        {
            if (NullCollections) return null;
            object dict = CreateCollection(t, null);
            if (dict is IDictionary d)
            {
                for (int i = 0; i < 2; i++)
                {
                    object k = Make(dc.DictionaryKeyType ?? typeof(string), null, path + ".key" + i, depth + 1, stack);
                    if (k is string ks) k = ks + "_" + i;
                    if (k == null) k = "x_key_" + i;
                    object v = Make(dc.DictionaryValueType ?? typeof(object), null, $"{path}[{i}]", depth + 1, stack);
                    if (!d.Contains(k)) d[k] = v;
                }
                return dict;
            }
            Unhandled.Add($"{path}: dictionary {t}");
            return current;
        }
        if (c is JsonObjectContract)
        {
            if (NullObjects && !t.IsValueType && depth >= 2) return null;
            // Recursion guard: keep whatever the constructor set rather than an unfilled new object.
            if (depth > 14 || stack.Count(x => x == t) >= 2) return current;
            object obj = current;
            if (obj == null || t.IsAbstract || t.IsInterface)
            {
                Type concrete = Concrete(t).FirstOrDefault();
                if (concrete == null) { Unhandled.Add($"{path}: no concrete {t}"); return current; }
                obj = Create(concrete);
                if (obj == null) { Unhandled.Add($"{path}: cannot create {t}"); return current; }
            }
            if (t.IsValueType)
            {
                object boxed = obj;
                FillObject(boxed, path, depth, stack);
                return boxed;
            }
            FillObject(obj, path, depth, stack);
            return obj;
        }
        Unhandled.Add($"{path}: {c?.GetType().Name} {t.FullName}");
        return current;
    }

    List<object> MakeItems(Type item, string path, int depth, List<Type> stack)
    {
        var result = new List<object>();
        if ((item.IsAbstract || item.IsInterface) && item != typeof(object))
        {
            // Polymorphic list: one instance of every concrete type.
            int i = 0;
            foreach (Type ct in Concrete(item))
            {
                object o = Create(ct);
                if (o == null) { Unhandled.Add($"{path}: cannot create {ct}"); continue; }
                FillObject(o, $"{path}[{i++}:{ct.Name}]", depth + 1, stack);
                result.Add(o);
            }
            return result;
        }
        for (int i = 0; i < 2; i++)
        {
            object v = Make(item, null, $"{path}[{i}]", depth + 1, stack);
            if (v != null) result.Add(v);
        }
        return result;
    }

    static object CreateCollection(Type t, Type item)
    {
        if (!t.IsInterface && !t.IsAbstract) return Activator.CreateInstance(t);
        if (t.IsGenericType)
        {
            Type[] ga = t.GetGenericArguments();
            if (ga.Length == 1) return Activator.CreateInstance(typeof(List<>).MakeGenericType(ga));
            if (ga.Length == 2) return Activator.CreateInstance(typeof(Dictionary<,>).MakeGenericType(ga));
        }
        return null;
    }

    static object Create(Type t)
    {
        try { return Activator.CreateInstance(t, true); }
        catch
        {
            try { return System.Runtime.CompilerServices.RuntimeHelpers.GetUninitializedObject(t); } catch { return null; }
        }
    }

    static readonly Dictionary<Type, List<Type>> concreteCache = new();

    static IEnumerable<Type> Concrete(Type baseType)
    {
        if (!concreteCache.TryGetValue(baseType, out var list))
        {
            list = AppDomain.CurrentDomain.GetAssemblies()
                .Where(a => a.GetName().Name.StartsWith("ShareX"))
                .SelectMany(a => { try { return a.GetTypes(); } catch (ReflectionTypeLoadException e) { return e.Types.Where(x => x != null); } })
                .Where(x => !x.IsAbstract && !x.IsInterface && baseType.IsAssignableFrom(x) && !x.IsGenericTypeDefinition)
                .OrderBy(x => x.FullName).ToList();
            concreteCache[baseType] = list;
        }
        return list;
    }

    int Num(int max, bool signed)
    {
        int n = Next() * 7 + 3;
        n %= max;
        if (n == 0) n = 1;
        return signed && Negative ? -n : n;
    }

    static ulong U64(object v) => unchecked((ulong)Convert.ToInt64(Convert.ChangeType(v, Enum.GetUnderlyingType(v.GetType())) is ulong ul ? (long)ul : Convert.ToInt64(Convert.ChangeType(v, Enum.GetUnderlyingType(v.GetType())))));

    object MakeEnum(Type t)
    {
        Array values = Enum.GetValues(t);
        var distinct = values.Cast<object>().Distinct().ToList();
        if (t.GetCustomAttribute<FlagsAttribute>() != null)
        {
            var bits = distinct.Where(v => { ulong u = U64(v); return u != 0 && (u & (u - 1)) == 0; }).ToList();
            if (EnumIndex < 0)
            {
                if (bits.Count >= 2) return Enum.ToObject(t, U64(bits[^1]) | U64(bits[^2]));
                return distinct[^1];
            }
            var all = distinct;
            return all[Math.Min(EnumIndex, all.Count - 1)];
        }
        if (distinct.Count > MaxEnumCount) { MaxEnumCount = distinct.Count; MaxEnumName = t.FullName; }
        if (EnumIndex < 0) return distinct[^1];
        return distinct[Math.Min(EnumIndex, distinct.Count - 1)];
    }
}
