// Writes the Photo editor's text layers as the C# core draws them on Linux (#943): Part19's cases into
// glyphs_linux.bin and glyphs_linux_cases.txt in the output folder.
//
//   PhotoEditorLinuxRef <output folder>
using System.Globalization;

CultureInfo.CurrentCulture = CultureInfo.InvariantCulture;
CultureInfo.CurrentUICulture = CultureInfo.InvariantCulture;
string output = args.Length > 0 ? args[0] : ".";
Directory.CreateDirectory(output);
Part19.Write(output);
