# Platforms

Windows, Linux and macOS are all first-class targets. CI (`.github/workflows/rust.yml`) is set up to build and test the
workspace on all three; it has not run yet (nothing is pushed). Status:

| | Windows | Linux | macOS |
| --- | --- | --- | --- |
| Builds and unit tests | Local (CI configured) | CI configured, not run yet | Local (macOS 27.0.1 arm64, 5 Dec 2026: `cargo test --workspace` 3809 passed, 0 failed; CI configured, not run yet) |
| Image Editor checked against Avalonia ShareX | Yes (100% scaling) | In part (Hyprland, 125%) | Not yet |
| Region Capture checked | Yes (single monitor, 100% scaling) | Not yet | Not yet |
| Multi-monitor / mixed DPI checked | Not yet | Not yet | Not yet |

## Platform-specific code

| Area | Windows | macOS | Linux |
| --- | --- | --- | --- |
| UI font | Segoe UI | Inter | Inter |
| Screen capture | xcap (DXGI) | xcap (CoreGraphics; monitor positions in points, scaled by the largest scale factor) | xcap (X11; Wayland through the XDG desktop portal), and on Wayland compositors with `wlr-screencopy` (Hyprland, Sway, river, labwc, Wayfire) each output is grabbed directly instead (`sharex-capture/src/sys/linux/wayland/wlr_screencopy.rs`), with xcap's monitor list; Hyprland also gives the pointer position at capture time over its IPC socket |
| Window detection | `windows-sys`: EnumWindows, DWM frame bounds, client areas, child controls, cloaked and tool windows skipped (`sharex-capture/src/windows_list.rs`) | xcap window list | xcap window list on X11. Wayland does not expose windows, except through a compositor's own interface: on Hyprland its IPC socket gives the windows on screen, the active window and every window for Capture > Window (`sys/linux/wayland/hyprland_ipc.rs`); other compositors list none |
| Region Capture windows | GPUI fullscreen windows (frameless popups covering the monitor exactly) | Borderless topmost windows over each display (fullscreen would open a new Space) | Borderless topmost windows over each display |
| Pointer position at start | `GetCursorPos` | First mouse move | First mouse move |
| Console | GUI subsystem; attaches to the parent console for logs | — | — |

## Linux: X11 and every Wayland compositor in one binary

One Linux binary has to work on X11 and on every Wayland compositor (planning repo, R002 P3 and R003 §3.2). The code is laid out for that:

- `crates/sharex-session` probes the system once into a `SessionProfile` (session type, compositor, sandbox, distribution, Wayland globals once probed). `plan()` is a pure function from that profile to the backends to try for each feature, first choice first. `SHAREX_BACKEND_<FEATURE>=<name>` forces one backend, for example `SHAREX_BACKEND_CAPTURE=portal`.
- Platform crates keep their OS code under `src/sys/`: `windows/`, `macos/`, `linux/x11/<rung>.rs` and `linux/wayland/<protocol>.rs`, one file per rung of the ladder. A module is named after a protocol or an interface, never after a distribution. A compositor gets a module only for an interface nobody else has (KWin's `ScreenShot2`). `sharex-capture` has this layout; `sharex-region`, the tray and the hotkeys still use `cfg` inline and move as their Linux backends are written.
- `sharex --diagnose` prints the profile and the plan. `sharex --diagnose --export-profile` prints the recorded environment as JSON: save it as a new file in `crates/sharex-session/tests/profiles/`, add what the plan must be under `expect`, and CI replays it. Add one for every desktop you test on.

Labels: Linux work is tracked by `compositor:*`, `session:*`, `distro:*`, `sandbox:*` and `portal` labels (see AGENTS.md §5). Report a problem with the Linux desktop report issue form: it asks for `sharex --diagnose` and labels the issue from it.

Status: detection and planning are implemented and tested. The `wlr-screencopy` rung captures directly where the compositor has it; the other native Wayland capture rungs, the layer-shell overlay, GlobalShortcuts and trigger-client backends are not written yet; the plan lists them, and everything else still goes through xcap and GPUI windows. Wayland globals are not probed yet, so the plan keeps every rung until they are.

## Known limitations to resolve

- macOS and Linux Region Capture windows may need native window levels (`NSWindow.level`, `_NET_WM_STATE_ABOVE`)
  to cover the menu bar and panels; to be verified on those systems.
- Wayland does not allow global window enumeration or screen-wide overlays without compositor support;
  region capture there will use the portal screenshot and a fullscreen surface.
