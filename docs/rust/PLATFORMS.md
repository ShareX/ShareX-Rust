# Platforms

Windows, Linux and macOS are all first-class targets. CI (`.github/workflows/rust.yml`) is set up to build and test the
workspace on all three; it has not run yet (nothing is pushed). Status:

| | Windows | Linux | macOS |
| --- | --- | --- | --- |
| Builds and unit tests | Local (CI configured) | CI configured, not run yet | CI configured, not run yet |
| Image Editor checked against Avalonia ShareX | Yes (100% scaling) | Not yet | Not yet |
| Region Capture checked | Yes (single monitor, 100% scaling) | Not yet | Not yet |
| Multi-monitor / mixed DPI checked | Not yet | Not yet | Not yet |

## Platform-specific code

| Area | Windows | macOS | Linux |
| --- | --- | --- | --- |
| UI font | Segoe UI | Inter | Inter |
| Screen capture | xcap (DXGI) | xcap (CoreGraphics; monitor positions in points, scaled by the largest scale factor) | xcap (X11; Wayland through the XDG desktop portal) |
| Window detection | `windows-sys`: EnumWindows, DWM frame bounds, client areas, child controls, cloaked and tool windows skipped (`sharex-capture/src/windows_list.rs`) | xcap window list | xcap window list (X11 only; Wayland does not expose windows) |
| Region Capture windows | GPUI fullscreen windows (frameless popups covering the monitor exactly) | Borderless topmost windows over each display (fullscreen would open a new Space) | Borderless topmost windows over each display |
| Pointer position at start | `GetCursorPos` | First mouse move | First mouse move |
| Console | GUI subsystem; attaches to the parent console for logs | — | — |

## Known limitations to resolve

- macOS and Linux Region Capture windows may need native window levels (`NSWindow.level`, `_NET_WM_STATE_ABOVE`)
  to cover the menu bar and panels; to be verified on those systems.
- Wayland does not allow global window enumeration or screen-wide overlays without compositor support;
  region capture there will use the portal screenshot and a fullscreen surface.
