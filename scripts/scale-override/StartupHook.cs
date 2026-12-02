// The C# half of SHAREX_DEBUG_SCALE_FACTOR (the Rust half is crates/sharex-ui/src/sys/windows_scale.rs): a .NET
// startup hook that makes the C# ShareX see every display at another scale, in its own process only, so its windows
// can be compared with the Rust app's at 125% or 150% on a machine whose displays are at 100%.
//
//   dotnet build scripts/scale-override -c Release -o %TEMP%\scale-override
//   set DOTNET_STARTUP_HOOKS=%TEMP%\scale-override\ScaleOverride.dll
//   set SHAREX_DEBUG_SCALE_FACTOR=1.25
//   ShareX.exe -portable -multi ...
//
// Avalonia has no scale override on Windows (AVALONIA_GLOBAL_SCALE_FACTOR is read on X11 only): it takes the scale
// from GetDpiForMonitor and sizes frames with AdjustWindowRectExForDpi. This writes the same three answers as the Rust
// half over the start of GetDpiForWindow, GetDpiForMonitor and AdjustWindowRectExForDpi. x86-64 only.

using System;
using System.Globalization;
using System.Runtime.InteropServices;

internal static unsafe class StartupHook
{
    public static void Initialize()
    {
        var value = Environment.GetEnvironmentVariable("SHAREX_DEBUG_SCALE_FACTOR");
        if (!double.TryParse(value, NumberStyles.Float, CultureInfo.InvariantCulture, out var scale) || scale < 1 || scale > 4)
        {
            return;
        }
        if (RuntimeInformation.ProcessArchitecture != Architecture.X64)
        {
            Console.Error.WriteLine("SHAREX_DEBUG_SCALE_FACTOR: x86-64 only");
            return;
        }
        var d = BitConverter.GetBytes((uint)Math.Round(scale * 96));
        // GetDpiForWindow(hwnd): mov eax, dpi; ret
        Write("user32.dll", "GetDpiForWindow", [0xB8, d[0], d[1], d[2], d[3], 0xC3]);
        // GetDpiForMonitor(monitor, type, *x, *y): mov dword [r8], dpi; mov dword [r9], dpi; xor eax, eax; ret
        Write("shcore.dll", "GetDpiForMonitor",
            [0x41, 0xC7, 0x00, d[0], d[1], d[2], d[3], 0x41, 0xC7, 0x01, d[0], d[1], d[2], d[3], 0x31, 0xC0, 0xC3]);
        // AdjustWindowRectExForDpi(rect, style, menu, exStyle, dpi): jmp AdjustWindowRectEx (same first four arguments),
        // which sizes the frame at the DPI the window really has.
        var a = BitConverter.GetBytes((ulong)Export("user32.dll", "AdjustWindowRectEx"));
        Write("user32.dll", "AdjustWindowRectExForDpi", [0x48, 0xB8, a[0], a[1], a[2], a[3], a[4], a[5], a[6], a[7], 0xFF, 0xE0]);
    }

    private static nint Export(string dll, string name) => NativeLibrary.GetExport(NativeLibrary.Load(dll), name);

    private static void Write(string dll, string name, byte[] code)
    {
        var target = Export(dll, name);
        if (!VirtualProtect(target, (nuint)code.Length, 0x40, out var old))
        {
            throw new InvalidOperationException("SHAREX_DEBUG_SCALE_FACTOR: could not patch " + name);
        }
        Marshal.Copy(code, 0, target, code.Length);
        VirtualProtect(target, (nuint)code.Length, old, out _);
        FlushInstructionCache(GetCurrentProcess(), target, (nuint)code.Length);
    }

    [DllImport("kernel32.dll")]
    private static extern bool VirtualProtect(nint address, nuint size, uint protect, out uint oldProtect);

    [DllImport("kernel32.dll")]
    private static extern bool FlushInstructionCache(nint process, nint address, nuint size);

    [DllImport("kernel32.dll")]
    private static extern nint GetCurrentProcess();
}
