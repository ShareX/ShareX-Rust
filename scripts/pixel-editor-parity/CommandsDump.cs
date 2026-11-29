using System.Globalization;
using System.Text.Json;
using System.Text.Json.Nodes;
using ShareX.PixelEditor.UI.Commands;

namespace PixelEditorRef;

/// <summary>
/// Writes every command of the C# Pixel editor's registry, in registration order, and its main menu tree, in English:
///
///   PixelEditorRef commands crates/sharex-pixel-editor-ui/tests/golden/commands.json
///
/// The Rust command table (crates/sharex-pixel-editor-ui/src/commands) is tested against it.
/// </summary>
public static class CommandsDump
{
    public static int Write(string path)
    {
        CultureInfo english = CultureInfo.GetCultureInfo("en-US");
        CultureInfo.CurrentUICulture = english;
        CultureInfo.DefaultThreadCurrentUICulture = english;
        CommandRegistry.EnsureInitialized();
        JsonArray commands = [];
        foreach (EditorCommand command in CommandRegistry.Commands.Values)
        {
            commands.Add(new JsonObject
            {
                ["id"] = command.Id,
                ["text"] = command.Text,
                ["gesture"] = command.DefaultGesture,
                ["keepsFloating"] = command.KeepsFloating,
                ["stopsPlayback"] = command.StopsPlayback,
                ["canExecute"] = command.CanExecute != null,
                ["isChecked"] = command.IsChecked != null
            });
        }
        JsonObject root = new()
        {
            ["commands"] = commands,
            ["menu"] = Nodes(EditorCommands.MainMenu)
        };
        Directory.CreateDirectory(Path.GetDirectoryName(Path.GetFullPath(path))!);
        File.WriteAllText(path, root.ToJsonString(new JsonSerializerOptions { WriteIndented = true }) + "\n");
        return 0;
    }

    private static JsonArray Nodes(IEnumerable<MenuNode> nodes)
    {
        JsonArray list = [];
        foreach (MenuNode node in nodes)
        {
            if (node.IsSeparator) list.Add("-");
            else if (node.CommandId != null) list.Add(node.CommandId);
            else
            {
                JsonObject sub = new() { ["header"] = node.Header };
                if (node.Children != null) sub["children"] = Nodes(node.Children);
                if (node.Dynamic != null) sub["dynamic"] = true;
                list.Add(sub);
            }
        }
        return list;
    }
}
