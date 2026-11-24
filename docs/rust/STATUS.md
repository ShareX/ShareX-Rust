# Status

One line per area. Each owner edits their own rows in the PR that changes them. Dates are when the row was last
touched. States: `not started`, `in progress`, `working`, `checked` (compared against the C# app or measured).

| Area | Owner | State | Next | Updated |
|---|---|---|---|---|
| Linux builds and tray | Jaex | working: builds, tests pass, tray registers and opens windows on Hyprland | check on GNOME, KDE, X11 | 2026-11-20 |
| Session detection and backend plan (`sharex-session`) | Jaex | working, tested on 9 recorded desktops | probe Wayland globals; add fixtures from real GNOME, KDE and Sway sessions | 2026-11-20 |
| Native Wayland capture (`ext-image-copy-capture`, `wlr-screencopy`, KWin, portal) | Jaex | not started (xcap and the portal today) | spike and TTIO measure, R005 | 2026-11-20 |
| Region overlay on Wayland (layer-shell, per-output surfaces) | Jaex | not started (GPUI windows today) | decide GPUI or own renderer for the overlay (R004 §11.1 item 7) | 2026-11-20 |
| Global hotkeys on Linux (GlobalShortcuts portal, trigger client) | Jaex | not started | `sharex-ipc` and the trigger binary | 2026-11-20 |
| Windows | Michael | builds; main window, Image Editor and Region Capture checked at 100% scaling | multi-monitor and mixed DPI | 2026-11-20 |
| macOS | Michael | builds in CI | first run on a Mac | 2026-11-20 |
| Visual parity tooling (`benchmarking/parity`) | Michael | working: `compare`, `align`, `batch` (composites, zoomed crops, row alignment, `report.md`) and `publish` (one sticky PR comment, run locally) | per-platform capture step and a folder of reference screenshots (#190) | 2026-11-20 |
| Uploaders and destination instances (R008) | Michael | uploads, Custom uploader settings (syntax token menus, input/select/output prompts, GPUI Response window with Result/Response info/Response text tabs and JSON/XML formatting), GPUI Drag-and-drop upload window, proxy, uploader filters + UI page, URL sharing services, ImageShack/Flickr/Photobucket/Chevereto/vgy.me image hosts, ownCloud/Seafile/Immich, Backblaze B2, Amazon S3/Lambda, Azure Storage, OAuth 1/2 + secret store, Imgur accounts, GitHub Gist, Pastebin/Paste2/Slexy/Paste.ee/uPaste/OneTimeSecret/Pastie/PrivateBin, bit.ly/Firebase shorteners, Dropbox, Google Drive, OneDrive, Box, YouTube, Google Cloud Storage, Puush/MEGA/MediaFire/SendSpace/ImgFish/Streamable/s-ul/LobFile/transfer.sh/Plik/Pushbullet/Hostr file hosts, Email (SMTP) file uploader & URL sharing + GPUI Send email dialog, file naming time zone card, CLI upload/workflow commands, cancellable HTTP byte downloads for History remote previews, Task settings Image encoder/preconfigured region/Tools/Image editor pages, ShareX#8868 destination instances + file-type routes + legacy migration + CLI + GPUI Destination settings window (`Extension routes`, `File type routes`, `Instances & migration`, per-hotkey overrides), Stats window Share button (`#52`, `#84`) in place | FTP (`#67`), per-uploader OAuth UI & parity check (`#80`) | 2026-11-24 |
| Main window, settings windows | CubityFirst | like-for-like in progress; files dropped onto the main window (MW-05), the task thumbnail view (MW-02) and the About window (SW-01) checked on Windows; toast notifications (TR-05) working on Windows; tray progress icon (TR-04) built; every combo box takes the keyboard and the wheel (TH-02, checked on Windows); the History window's Host, search and date drop-downs take their controls' keys (#285, checked on Windows) | compare against the C# app; see TR-04 in a tray during an upload; Tab focus order (#284) | 2026-11-24 |
| Tools (`sharex-tools`, tool windows) | CubityFirst | Network monitor (TL-29), Icon converter (TL-17), Directory indexer (TL-25), Image thumbnailer (TL-14), Image splitter (TL-11) and Monitor test (TL-27) checked on Windows; Image converter window (TL-13) compared on Windows | Linux and macOS runs; the next `like-for-like` tool | 2026-11-24 |
| Tools, task pipeline (`sharex-tools`, tool windows) | Fuzz | Pin to screen (TL-08) working on Windows, options window included; Hash checker (TL-21) checked on Windows; hotkey captures no longer hide the main window (#255) | Linux and macOS runs; the next `like-for-like` tool | 2026-11-24 |
| Image Editor | Jaex | checked on Windows at 100% | performance fixes, Linux and macOS | 2026-11-24 |
| Screen tools: Ruler (TL-03) | Michael | working on Windows, compared with the C# app at 100% | run on Linux (X11, Wayland) and macOS; mixed DPI | 2026-11-23 |
| CI | Michael | `rust.yml` is the gate; the C# workflows run by hand only | branch protection on `rust` | 2026-11-20 |

The owners here are the proposal in `AGENTS.md` §3. Change them when the team does.
