// Writes the golden files for crates/sharex-pixel-editor/tests from the C# Pixel editor core.
//
//   dotnet run --project scripts/pixel-editor-parity -c Release -- <output folder>
//
// Every scenario here has a twin in the Rust tests that builds the same inputs from the same seeded generator.

using PixelEditorRef;

if (args.Length == 2 && args[0] == "ordinal-casing")
{
    // Writes the OrdinalIgnoreCase table (src/ordinal_casing.rs); run with DOTNET_SYSTEM_GLOBALIZATION_USENLS=1.
    return OrdinalCasing.Write(args[1]);
}

if (args.Length == 2 && args[0] == "commands")
{
    // Writes the command registry and the main menu (crates/sharex-pixel-editor-ui/tests/golden/commands.json).
    return CommandsDump.Write(args[1]);
}

if (args.Length == 3 && args[0] == "verify-projects")
{
    // Opens the projects the Rust crate saved (args[2]) with the C# core and compares them with the C#-saved ones.
    return FileScenarios.VerifyProjects(args[1], args[2]) == 0 ? 0 : 1;
}

string output = args.Length > 0 ? args[0] : Path.Combine("crates", "sharex-pixel-editor", "tests", "golden");
Directory.CreateDirectory(output);

Golden[] files =
[
    DocumentScenarios.ArgbChecks(),
    DocumentScenarios.BufferChecks(),
    DocumentScenarios.CompositorChecks(),
    DocumentScenarios.PaletteChecks(),
    DocumentScenarios.SelectionChecks(),
    DocumentScenarios.SpriteChecks(),
    FrameScenarios.FrameChecks(),
    DrawScenarios.RasterChecks(),
    DrawScenarios.PainterChecks(),
    DrawScenarios.EffectChecks(),
    OpsScenarios.OpsChecks(),
    OpsScenarios.TilemapChecks(),
    OpsScenarios.FontChecks(),
    FileScenarios.ProjectChecks(output),
    FileScenarios.PaletteFileChecks(output),
    // After the projects: it exports some of them.
    ExportScenarios.ExportChecks(output),
    ImportScenarios.ImportChecks(output),
    ToolScenarios.ToolChecks(output),
    SettingsScenarios.SettingsChecks(),
];
foreach (Golden file in files)
{
    file.Write(output);
    Console.WriteLine($"{file.Name}.json");
}
return 0;
