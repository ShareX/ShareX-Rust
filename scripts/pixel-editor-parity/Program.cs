// Writes the golden files for crates/sharex-pixel-editor/tests from the C# Pixel editor core.
//
//   dotnet run --project scripts/pixel-editor-parity -c Release -- <output folder>
//
// Every scenario here has a twin in the Rust tests that builds the same inputs from the same seeded generator.

using PixelEditorRef;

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
];
foreach (Golden file in files)
{
    file.Write(output);
    Console.WriteLine($"{file.Name}.json");
}
