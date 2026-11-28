using System.Text.Json.Nodes;
using ShareX.PixelEditor.UI;

namespace PixelEditorRef;

/// <summary>
/// The Pixel editor's settings file (UI/EditorSettings.cs): what C# writes for the defaults, and what it makes of a
/// hand-edited file once loaded and saved again. Its twin is `settings_match_csharp` in tests/settings_parity.rs.
/// </summary>
public static class SettingsScenarios
{
    private static JsonNode RoundTrip(string folder, string? input)
    {
        string path = Path.Combine(folder, "PixelEditor.json");
        if (File.Exists(path)) File.Delete(path);
        if (input != null) File.WriteAllText(path, input);
        EditorSettings settings = EditorSettings.Load(path);
        string saved = Path.Combine(folder, "saved.json");
        settings.Save(saved);
        return JsonNode.Parse(File.ReadAllText(saved))!;
    }

    public static Golden SettingsChecks()
    {
        string folder = Path.Combine(Path.GetTempPath(), "pixel-editor-ref-settings-" + Environment.ProcessId);
        Directory.CreateDirectory(folder);
        Golden g = new("editor_settings");
        g.Add("defaults", RoundTrip(folder, null));
        string edited = """
            {"ShowPixelGrid":false,"BrushSize":200,"EraserSize":0,"Opacity":0,"Ink":"lockalpha","Tiled":2,"SheetLayout":"Packed","Pattern":"3","Symmetry":"Horizontal, vertical",
             "SelectionMode":"Intersect","GradientDither":"Bayer8,","RecentColors":[4278190335,16711680],"RecentFiles":null,"RecentCommands":null,
             "Brushes":null,"Shortcuts":{"edit.undo":"Ctrl+Z","view.fit":"Ctrl+0","file.new":null},"Panels":[null,{"Panels":null,"Height":2.5,"Selected":"layers"}],
             "RightDockWidth":-1,"TimelineHeight":-3,"TextFont":"","ExportFormat":"","CheckerColor1":null,"AutoSaveMinutes":99,
             "GridWidth":5000,"GridHeight":0,"CheckerSize":0,"PixelGridZoom":1,"OnionPrevious":9,"OnionNext":-1,"OnionOpacity":1,
             "HistoryStates":5,"NewWidth":0,"NewHeight":99999,"ExportScale":0,"TimelineCellSize":100,"TextSize":1,"Unknown":1}
            """;
        g.Add("edited", new JsonObject { ["input"] = edited, ["saved"] = RoundTrip(folder, edited) });
        Directory.Delete(folder, true);
        return g;
    }
}
