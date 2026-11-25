# Dependencies

Each dependency is here because it solves something hard that would be worse to rebuild. Versions are in the
workspace `Cargo.toml`.

| Crate | Used for | Why this one |
| --- | --- | --- |
| `gpui-kit` (as `gpui`) | UI framework: windows, layout, GPU rendering (DirectX 11 on Windows, Metal on macOS, Vulkan via wgpu on Linux X11/Wayland), input, text. | Required by the project. Pinned exactly: GPUI Kit pins the GPUI snapshot it was built against. Its styled components are only used where they fit ShareX's look; ShareX controls are drawn with GPUI elements to match Avalonia 1:1. |
| `tiny-skia` | Annotation and effect rendering, magnifier, the Stats window's Share picture. | A Rust port of Skia's rasterizer, the renderer Avalonia uses, so strokes, dashes and antialiasing look the same. Pure Rust, no system dependency. |
| `resvg` | SVG icons and small vector previews. | The most complete Rust SVG renderer (masks, gradients, opacity used by the ShareX icon packs); built on tiny-skia. |
| `cosmic-text` | Text in annotations (steps, text, speech balloons) and in the Stats window's Share picture. | Shaping (rustybuzz), font fallback and system font loading on all platforms, with swash rasterization into our own pixmaps for exports. |
| `image` | Decoding/encoding PNG, JPEG, GIF, BMP, WebP, TIFF, ICO; pixel buffers. | The standard; GPUI and xcap use the same version, so buffers move between them without conversion. |
| `xcap` | Monitor and window capture. | One API over Windows (DXGI/GDI), macOS (CoreGraphics) and Linux (X11, Wayland portal). |
| `windows-sys` | Window detection on Windows (client areas, child controls, DWM frame bounds, cloaked windows); the Network monitor's pings (`IcmpSendEcho`); ShareX's cursors (`CreateIconIndirect`, window subclassing for `WM_SETCURSOR`). The single instance channel in `crates/sharex` (`CreateNamedPipeW` with a DACL for the user's SID, so a second launch can hand its arguments to the running one; Linux and macOS use a Unix socket from the standard library). Display diagnostics: monitors, DPI and DPI awareness, the display configuration (`QueryDisplayConfig`), taskbars (`SHAppBarMessage`) and the Windows version from the registry. | xcap does not expose client areas or controls, which ShareX's window selection uses. `IcmpSendEcho` is what .NET's `Ping` calls and needs no administrator rights. |
| `raw-window-handle`, `futures-channel`, `smallvec` (Windows, `sharex-ui`) | ShareX's cursors: `sharex-ui` wraps GPUI's Windows platform to swap in the bundled `.cur` cursors, so it names the window handle and the types in GPUI's `Platform` trait. | The versions GPUI itself uses, already in the build, so they add no new code. |
| `windows` (Windows) | The system accent color and the event that reports theme and accent changes (`UISettings`), for "Follow system accent color". Emoji in the Image Editor drawn with Direct2D, DirectWrite and WIC (`sharex-render`, with `windows-numerics` for its vector type). The upload progress on the main window's taskbar button (`ITaskbarList3`, `Win32_UI_Shell` and `Win32_System_Com`). Shell thumbnails of video files (`IShellItemImageFactory`, `sharex-ui`, with `Win32_Graphics_Gdi` for the bitmap), the call `NativeMethods.GetFileThumbnail` makes. The startup shortcut in the Startup folder (`IShellLinkW` and `IPersistFile`; `IShellLinkW::GetPath` needs `Win32_Storage_FileSystem`), what `ShortcutHelpers` writes and reads through `WshShell`. | The WinRT API Avalonia reads, so the accent is the same one the C# app follows. `windows-sys` has no WinRT. GPUI already builds this version with `UI_ViewManagement`, `Win32_UI_Shell`, `Win32_System_Com` and `Win32_Storage_FileSystem`, so they add no new code. `windows-sys` has no COM interfaces such as `ITaskbarList3` and `IShellItemImageFactory`. For emoji: Segoe UI Emoji's Fluent glyphs are COLRv1 color layers that only DirectWrite draws on Windows (the text engine reads the older flat layers), and it is the path `WindowsEmojiBitmapRenderer` takes. |
| `ashpd`, `futures-lite` (Linux) | The system accent color for "Follow system accent color": the XDG desktop portal's `org.freedesktop.appearance` `accent-color` and its `SettingChanged` signal, the setting Avalonia's `DBusPlatformSettings` reads on X11 and Wayland. | GPUI already builds this version with the `async-io` and `settings` features to follow the portal's `color-scheme`, so it adds no new code. `futures-lite` (already in the build through `ksni` and `async-io`) runs that watch on its own thread and reads the signal stream. |
| `socket2` (macOS, Linux) | The Network monitor's pings: an ICMP datagram socket. | The standard library has no ICMP sockets. Already in the build through the HTTP stack, so it adds no new code; no privileges needed on macOS, nor on Linux where `net.ipv4.ping_group_range` allows it (else the `ping` command is used). |
| `arboard` | Copying images to the clipboard. | Writes the native image formats (DIB on Windows) other applications read. |
| `serde`, `serde_json` | Settings, compatible with ShareX's JSON files. | |
| `uuid` | Annotation identities. | |
| `roxmltree` | Reading RESX catalogs at build time; XMP packets in the Metadata viewer. | Small, read-only XML. |
| `flate2` | The Metadata viewer's zlib-compressed PNG chunks (`zTXt`, `iTXt`, `iCCP`). | Already in the build through `png`, `tiff` and `ureq`, so it adds no new code. |
| `dirs`, `chrono` | Default folders and file names. | |
| `chrono-tz` | The custom time zone of the file naming patterns (`%y`, `%mo`, ... in the zone `TaskSettingsUpload.CustomTimeZone` names). | Embeds the IANA database, so the same zone ids resolve on Windows, macOS and Linux without system tz files; Windows ids from C#-written settings map through the CLDR table vendored in `crates/sharex-core/src/windows_time_zones.txt`. |
| `log`, `env_logger`, `anyhow` | Logging and error context. | |

Rejected or deferred:

- **GPU paths for annotations** (GPUI `paint_path`): fast, but the antialiasing and stroking would differ from the
  exported image and from Skia. See ARCHITECTURE.md.
- **`tray-icon`, `global-hotkey`**: will be evaluated with the main application (Linux needs a StatusNotifierItem
  implementation such as `ksni`, and Wayland global shortcuts go through the XDG portal).
