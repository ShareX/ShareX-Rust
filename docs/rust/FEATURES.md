# Feature parity checklist

The Rust port is complete when every item here is **Done**: implemented, tested, and compared against the
Avalonia ShareX on screen. A feature is not done because a placeholder exists.

Status: **Done** · **Partial** (what is missing is listed) · **Not started**

Platforms: implementation is cross-platform unless noted. Windows is the only platform verified on screen so far. Linux
and macOS build and pass tests in CI, and the Linux tray was checked on Hyprland, but no Linux or macOS window has been
compared with the reference yet (see [PLATFORMS.md](PLATFORMS.md)).

## Image Editor (`ShareX.ImageEditor`)

| Feature | Status | Notes |
| --- | --- | --- |
| Editor window (maximized, title `ShareX - Image Editor - WxH - name`) | Done | |
| Canvas: centered image, checkerboard, 1px border, 8px margin | Done | Pixel-compared |
| Zoom (Ctrl+wheel, Ctrl +/-, Ctrl+0 fit, zoom picker with levels and Zoom to Fit) | Partial | Picker popup position and hover state not compared yet |
| Scrolling (wheel, Shift+wheel, middle-button pan), collapsed scroll bars | Partial | Fluent's expanding scroll bars on hover and dragging the thumb are missing |
| Main toolbar (File, tools, groups, separators, tooltips with hotkeys) | Done | Pixel-compared; sub-1px icon antialiasing differs from Skia |
| Tool hotkeys (V R E L A F T O N I D J K H W B P M S C U X, numpad) | Partial | X (canvas size) has no action yet |
| Tool options row (per-tool visibility from `MainViewModel.ToolOptions`) | Done | |
| Border/fill/text color dropdowns | Partial | Popup is a quick palette; `ColorPickerPanel` (HSV, hex, recent colors, screen color picker) not ported |
| Thickness picker | Done | |
| Border style picker | Done | |
| Corner radius picker | Done | |
| Arrow style picker | Partial | Names are not localized; popup style not compared |
| Font size, font family, text alignment pickers | Partial | Font size and alignment work; the font family popup (system font list) is missing |
| Bold / italic toggles | Done | |
| Step type and start number pickers | Not started | |
| Effect strength slider | Partial | Shows the value; dragging not ported |
| Shadow toggle and shadow options popup (right click) | Partial | Toggle works; options popup not ported |
| Bottom toolbar (zoom, copy, save, save as, pin, print, upload) | Partial | Pin/print/upload need the main app (disabled in the standalone editor, as in ShareX) |
| File menu (New, Open, Open recent, New from screenshot, Save, Save as, Exit) | Partial | Open, Save, Save as, Exit work; New, Open recent and New from screenshot missing |
| Context menu (undo, redo, delete, flatten, cut, copy, paste, duplicate, z-order, toggle toolbars) | Partial | All entries work, enabled states follow `CanExecute`; not pixel-compared yet |
| Undo / redo (Ctrl+Z, Ctrl+Y) | Done | Snapshot history, 100 steps |
| Delete, delete all (Delete, Shift+Delete) | Done | |
| Duplicate (Ctrl+D), z-order (Home, End, PageUp, PageDown), nudge with arrows | Done | |
| Copy / cut / paste annotations (Ctrl+Shift+C, Ctrl+X, Ctrl+V), flatten (Ctrl+Shift+F) | Done | Process-wide annotation clipboard, 20px paste offset |
| Paste image from clipboard (bitmap or image files), drag & drop images | Done | Goes through the insert image dialog |
| Selection: click to select, move, 8 resize handles, rotate handle | Done | Handles drawn as in `SelectionResizeNode` |
| Hover outline (black/white dashes) | Not started | |
| Rectangle | Done | Pixel-compared with the reference |
| Ellipse | Done | |
| Line (with curve handle) | Done | |
| Arrow: Classic, Modern, Double, Basic, Line; rounded corners; curve | Done | |
| Freehand (smoothing, Shift for straight segments, arrow head) | Done | |
| Text (outlined text, editing, fonts) | Partial | Click to create, type, Enter/Esc/click away to commit, double click to edit; rendered as stroked glyph outlines like `OutlinedTextControl` (pixel-compared). Missing: rotation of the edit box, the creation preview rectangle |
| Speech balloon (tail, auto size) | Not started | |
| Step (number styles, tail) | Partial | Drawing, numbering and tail handle work; step type picker missing |
| Image (insert image, insert dialog: center, expand down, expand right) | Partial | Insert, move, resize, rotate work; replacing the image of an existing annotation (double click) missing |
| Clone | Done | Copies the image region into a movable image annotation |
| Emoji (picker dialog) | Not started | |
| Cursor | Not started | |
| Highlight | Done | `HighlightAnnotation` per-pixel math |
| Smart eraser | Partial | Draws the placeholder fill; edge sampling fill (`ConfigureFill`) not ported |
| Blur | Done | Triple box blur approximating Skia's Gaussian |
| Pixelate | Done | Linear downscale + nearest upscale, as Skia |
| Magnify | Done | |
| Spotlight (darken, blur, ellipse) | Partial | Strength/blur sliders missing |
| Crop (quick crop on release, or drag, Shift square, Enter/double-click confirm, right-click cancel) | Partial | Crop adorner handles for the non-quick mode missing |
| Cut out | Done | Direction picked after 15px, strip overlay, annotations shifted or removed |
| Canvas size, auto expand canvas | Partial | `resize_canvas` exists (used by image insertion); the canvas size panel and auto expand are missing |
| Background panel (margin, padding, smart padding, corners, shadow, gradients, image) | Not started | |
| Image effects browser and the ~90 image effects (`Core/ImageEffects`) | Not started | |
| Toolbar customization dialog | Not started | |
| Start screen, new image dialog | Not started | |
| Notifications (toast with icon, hover keeps it open, click dismisses) | Partial | Copy, save, insert, crop, cut out; open/rotate/flip ones come with those features; not pixel-compared |
| Exit confirmation | Not started | |
| Annotation shadows (`DropShadowEffect`) | Done | Blur sigma from Skia's radius conversion |
| Print, pin to screen, upload from editor | Not started | |
| Save formats (PNG, JPEG, BMP, GIF, WebP, TIFF, ICO) | Done | JPEG/BMP flattened onto white |
| Easter eggs (shader overlay) | Not started | |

## Region Capture (`ShareX.ScreenCaptureLib/Presentation/RegionCapture`)

| Feature | Status | Notes |
| --- | --- | --- |
| Frozen screenshot of all monitors, one borderless topmost window per monitor | Done | Windows: fullscreen popups; Linux/macOS untested |
| Dim outside the selection (`BackgroundDimStrength`, 20%) | Done | Pixel-compared |
| Window and client-area detection on hover | Done | Windows: `WindowsRectangleList` port (client areas, controls, cloaked/tool windows skipped) |
| Ant outline (accent + halo dashes 5/5), center crosshair | Done | |
| Rectangle selection (inclusive pixels, Shift square, minimum size 5) | Done | |
| Quick capture (release captures) | Done | |
| Click on a hovered window selects it | Done | |
| Magnifier (circle/square, pixel grid, center highlight, size/pixel count via wheel) | Done | |
| Pointer and selection info labels | Done | Pointer label text is 1px higher than the reference |
| Toolbar (drag handle, region tool, annotation tools, options row) | Partial | Toolbar dragging and button size scaling not ported |
| Annotating in Region Capture (shared editor tools) | Partial | Same status as the editor tools |
| Resize nodes on the selection (non-quick mode), moving the selection | Partial | Moving works; resize nodes missing |
| Right click: remove shape / cancel capture; middle click: swap tool | Done | |
| X1/X2 buttons (fullscreen / active monitor) | Not started | |
| Enter captures the selection or the monitor under the pointer; Esc cancels | Done | |
| Multi-region mode, ellipse and freehand regions | Not started | |
| Last region, custom region, transparent region capture | Not started | |
| Screen crosshair option | Not started | |
| Custom info text (`$x $y $r $g $b $hex`) | Not started | |
| Custom cursors (Crosshair.cur, open/closed hand) | Partial | System cursors are used |

## Capture

| Feature | Status | Notes |
| --- | --- | --- |
| Fullscreen, monitor, active monitor, window (Capture > Window menu), active window | Partial | Work from menus, hotkeys and `-PrintScreen`-style arguments; shadow, transparent and client area options partly; cursor not drawn into captures yet |
| Last region, custom region | Partial | Last region is remembered for the session only (ShareX keeps it in settings) |
| Scrolling capture | Not started | |
| Auto capture | Not started | |
| Screen recording (FFmpeg, MP4/GIF, region/window/monitor, recorder bar) | Not started | |
| HDR screen capture | Not started | |
| Capture delays, show cursor, transparent window capture | Partial | Screenshot delay and "just once" work; showing the cursor and transparent capture are not ported |

## Main application

Broken into tasks of about a week or less (the sections below replace one row per area). Each task has an **ID** to use in
issues and branches, a **size**, and what it **needs** first. Sizes are estimates for one developer, not measurements:
**S** up to 1 day, **M** 2 to 4 days, **L** 1 to 2 weeks, **XL** more than 2 weeks (split it before starting). "Legacy" is
the folder or file under `legacy/` to read first.

### Main window

The window you see first (`legacy/ShareX/Presentation/MainWindow`).

| ID | Task | Status | Size | Needs | Legacy | Notes |
| --- | --- | --- | --- | --- | --- | --- |
| MW-01 | Title bar, caption buttons, theme toggle, always on top, navigation panel, Capture flyout, hotkey panel | Done |  |  | Presentation/MainWindow | Pixel-compared; text antialiasing differs |
| MW-02 | Task thumbnail view | Partial | M |  | Presentation/MainWindow | Works, not compared with the reference |
| MW-03 | Task list view | Not started | M | MW-02 | Presentation/MainWindow |  |
| MW-04 | Thumbnail and list context menu | Not started | M | MW-02, TP-05 | Presentation/MainWindow | Many entries need features from other rows: upload again, copy URL, open, delete, analyze |
| MW-05 | Drag and drop onto the main window | Not started | S | UP-28 | Presentation/MainWindow |  |
| MW-06 | Combine images from the thumbnail list | Not started | S | TL-10 | Presentation/MainWindow |  |
| MW-07 | Image preview pane | Not started | M | MW-02 | Presentation/MainWindow |  |
| MW-08 | Tools opens the category grid | Partial | S | TL-01 to TL-35 | Presentation/MainWindow | A flat menu today |
| MW-09 | Per-task progress, speed and status text in the list | Partial | S | MW-03 | Presentation/MainWindow | Thumbnails show progress and failure; the list has no columns yet |

### Tray and notifications

`legacy/ShareX/Presentation/Notification`, `ActionsToolbar`, `Infrastructure`.

| ID | Task | Status | Size | Needs | Legacy | Notes |
| --- | --- | --- | --- | --- | --- | --- |
| TR-01 | Windows tray icon, click actions and ShareX menu at the pointer | Done |  |  | Presentation/MainWindow | Verified on screen |
| TR-02 | Linux tray icon and menu (`ksni`) | Partial | S |  |  | Registers with the host and the whole menu reads over D-Bus (checked on Hyprland); not checked on GNOME, KDE or in a real right click |
| TR-03 | macOS tray icon and menu (`tray-icon`) | Partial | S |  |  | Builds in CI, never run |
| TR-04 | Tray progress icon (percentage while uploading) | Not started | M |  | Infrastructure |  |
| TR-05 | Balloon tips and toast notification window | Not started | M |  | Presentation/Notification | Linux uses `org.freedesktop.Notifications` (session plan: Notifications) |
| TR-06 | Actions toolbar | Not started | M | HK-02 | Presentation/ActionsToolbar |  |

### Hotkeys

`HotkeyManager.cs`, `Presentation/HotkeySettings`.

| ID | Task | Status | Size | Needs | Legacy | Notes |
| --- | --- | --- | --- | --- | --- | --- |
| HK-01 | Register hotkeys from `HotkeysConfig.json`, repeat limit, Disable hotkeys | Done |  |  | HotkeyManager.cs | Windows verified |
| HK-02 | Hotkey settings window (add, remove, edit task, duplicate, move, reset, record) | Done |  |  | Presentation/HotkeySettings | Pixel-compared; recording off Windows covers letters, digits, F keys and navigation keys only |
| HK-03 | Disable hotkeys while a fullscreen app is active | Not started | S |  | HotkeyManager.cs | Per platform: foreground window API on Windows, X11, none on Wayland |
| HK-04 | Linux hotkeys: GlobalShortcuts portal, compositor binding with the trigger client | Not started | L | sharex-session |  | R002 P3. Needs `sharex-ipc` and the trigger binary (R003 §5.3) |
| HK-05 | Single instance and handing arguments to the running instance | Not started | M | HK-04 | Program.cs | Same `sharex-ipc` |
| HK-06 | macOS hotkey permissions and first-run prompt | Not started | S |  |  | `global-hotkey` registers; the permission prompt is not handled |

### Task pipeline

What happens after a capture or upload (`TaskSettings.cs`, `WorkerTask.cs`, `TaskHelpers.cs`).

| ID | Task | Status | Size | Needs | Legacy | Notes |
| --- | --- | --- | --- | --- | --- | --- |
| TP-01 | Copy image, save (patterns, sub folders, auto JPEG, file exists rule), save with dialog, thumbnail | Done |  |  | WorkerTask.cs |  |
| TP-02 | Copy file, path and folder; show in file manager; annotate in the editor | Done |  |  | WorkerTask.cs |  |
| TP-03 | Workflows menu and the After capture, After upload and Destinations menus (edit default task settings) | Done |  |  | Presentation/MainWindow |  |
| TP-04 | Upload as an after capture task, with progress and history | Partial | S | UP-01 | WorkerTask.cs | Works for the ported destinations |
| TP-05 | Delete file after upload | Not started | S | TP-04 | WorkerTask.cs |  |
| TP-06 | File exists dialog (a unique name is used today) | Not started | S |  | Presentation/FileExist |  |
| TP-07 | After capture window | Not started | M |  | Presentation/AfterCapture |  |
| TP-08 | Before upload window and upload confirmation | Not started | S | TP-04 | Presentation/BeforeUpload, UploadConfirmation |  |
| TP-09 | Quick task menu | Not started | M |  | QuickTaskMenu.cs |  |
| TP-10 | Image effects as an after capture task, and beautify | Not started | M | image effects (Image Editor table) |  |  |
| TP-11 | Pin to screen and print as after capture tasks | Not started | S | TL-08 |  |  |
| TP-12 | Actions: run external programs after capture | Not started | M |  | Presentation/TaskSettings | Includes the Actions page of task settings, TS-14 |
| TP-13 | Analyze image, QR code and OCR as after capture tasks | Not started | S | TL-20, TL-24, TL-33 |  |  |

### Application settings

`Presentation/ApplicationSettings`. Pages General, Theme, Paths, Settings, Main window, Upload, History, Print, Proxy and Advanced exist, with search.

| ID | Task | Status | Size | Needs | Legacy | Notes |
| --- | --- | --- | --- | --- | --- | --- |
| AS-01 | Pages General, Theme, Paths, Settings, Main window, Upload, History, Print, Proxy, Advanced and search | Done |  |  | Presentation/ApplicationSettings | General page pixel-compared |
| AS-02 | Integration page: start with the system (startup shortcut) | Not started | S |  | StartupManager.cs | Per platform: Windows shortcut, Linux autostart `.desktop`, macOS login item |
| AS-03 | Integration page: file manager and shell menu entries | Not started | M |  | IntegrationHelpers.cs | Per platform; needs a design for Linux file managers |
| AS-04 | Integration page: browser extensions and the native messaging host | Not started | M |  | NativeMessageInput.cs | `ShareX.NativeMessagingHost`, Chrome and Firefox manifests |
| AS-05 | Integration page: Steam | Not started | S |  |  |  |
| AS-06 | Clipboard formats page | Not started | S |  |  |  |
| AS-07 | Theme: accent color, spacing sliders, compact density, system theme | Not started | M |  | ShareX.Avalonia/Theming | AccentPalette, SpacingArea, CompactMode |
| AS-08 | Edit quick task menu | Not started | S | TP-09 | Presentation/QuickTaskMenuEditor |  |
| AS-09 | Personal folder editing | Not started | S |  |  |  |
| AS-10 | Export, import and reset settings | Not started | M |  | SettingManager.cs |  |
| AS-11 | Update check and Install dev build | Not started | M |  | ShareXUpdateManager.cs | Needs a release feed decision (team) |

### Task settings

`Presentation/TaskSettings`, default and per hotkey, with Override sections and a page tree.

| ID | Task | Status | Size | Needs | Legacy | Notes |
| --- | --- | --- | --- | --- | --- | --- |
| TS-01 | Pages Task, Notifications, Image, Thumbnail, Capture, Region capture, File naming, Clipboard upload, Advanced | Done |  |  | Presentation/TaskSettings | Notifications pixel-compared |
| TS-02 | Task page: destination menu and uploader accounts | Not started | M | UP-30 |  |  |
| TS-03 | Image page: PNG, BMP, GIF and JPEG encoder options | Not started | S |  |  |  |
| TS-04 | Capture page: preconfigured region | Not started | S |  |  |  |
| TS-05 | Notifications: notification buttons, custom sounds | Not started | S | TR-05 |  |  |
| TS-06 | File naming: time zone | Not started | S |  |  |  |
| TS-07 | Effects page | Not started | M | image effects (Image Editor table) |  |  |
| TS-08 | Screen recorder page | Not started | M | screen recording (Capture table) |  |  |
| TS-09 | OCR page | Not started | S | TL-24 |  |  |
| TS-10 | Uploader filters page | Not started | S | UP-23 |  |  |
| TS-11 | Tools page | Not started | S |  |  |  |
| TS-12 | Image editor page | Not started | S |  |  |  |
| TS-13 | Mouse highlighter page | Not started | S | TL-15 |  |  |
| TS-14 | Actions page | Not started | M | TP-12 |  |  |
| TS-15 | Watch folders page | Not started | M | WF-01 |  |  |

### History

`ShareX.HistoryLib`, `legacy/ShareX/Presentation` history windows. Stored in the same `History.db`.

| ID | Task | Status | Size | Needs | Legacy | Notes |
| --- | --- | --- | --- | --- | --- | --- |
| HI-01 | History window: search, filters, favorites, columns, preview, context menu, remembered state | Done |  |  | ShareX.HistoryLib | Pixel-compared |
| HI-02 | Image history window: thumbnail cards, batches, selection, settings | Done |  |  | ShareX.HistoryLib | Pixel-compared; opens the system viewer until TL-28 |
| HI-03 | Stats window | Partial | S | UP-34 | ShareX.HistoryLib | Share button needs the image upload task |
| HI-04 | Drag files out of the history list | Not started | S |  |  |  |
| HI-05 | Previews of remote image URLs | Not started | S |  |  |  |
| HI-06 | Video thumbnails in image history | Not started | M | screen recording (Capture table) |  |  |
| HI-07 | History actions that need other features: upload, photo editor, trim, pin, analyze, image viewer | Not started | M | TL-*, PE-* |  | Wire each in as its feature lands |

### Uploaders and destinations

`ShareX.UploadersLib`. The service lists below are the destination enums in `legacy/ShareX.UploadersLib/Enums.cs`. Before porting a host, check it is still live.

| ID | Task | Status | Size | Needs | Legacy | Notes |
| --- | --- | --- | --- | --- | --- | --- |
| UP-01 | Config compatible with ShareX, HTTP engine with progress and cancel, error report | Done |  |  | UploadersConfig.cs |  |
| UP-02 | Custom uploaders (`.sxcu`, all body types and syntax tokens) | Done |  |  | CustomUploader |  |
| UP-03 | Destinations: Imgur (anonymous), Pomf, Uguu, Hastebin, Shared folder | Done |  |  |  |  |
| UP-04 | URL shorteners: is.gd, v.gd, TinyURL, turl.ca, vurl, 2.gp, qr.net, YOURLS, Polr, Kutt, Zero Width, custom | Done |  |  | URLShorteners |  |
| UP-05 | Custom uploader settings window | Done |  |  | Presentation/CustomUploaderSettings | Compared with the reference |
| UP-06 | Upload jobs: file, folder, clipboard, URL shortening, command line files | Done |  |  | UploadManager.cs |  |
| UP-07 | OAuth foundation: OAuth 1 and 2, browser sign-in with a local redirect, token storage (secrets stay out of the settings file, R008 §3.9) | Not started | L |  | OAuth | Unblocks UP-08 to UP-16 |
| UP-08 | Imgur accounts | Not started | M | UP-07 | ImageUploaders/Imgur |  |
| UP-09 | Dropbox | Not started | M | UP-07 | FileUploaders/Dropbox |  |
| UP-10 | Google Drive | Not started | M | UP-07 | FileUploaders/GoogleDrive |  |
| UP-11 | OneDrive | Not started | M | UP-07 | FileUploaders/OneDrive |  |
| UP-12 | Box | Not started | M | UP-07 | FileUploaders/Box |  |
| UP-13 | GitHub Gist | Not started | S | UP-07 | TextUploaders/GitHubGist |  |
| UP-14 | bit.ly and Firebase Dynamic Links shorteners | Not started | S | UP-07 | URLShorteners |  |
| UP-15 | YouTube | Not started | M | UP-07 | FileUploaders/YouTube |  |
| UP-16 | Google Cloud Storage | Not started | M | UP-07 | FileUploaders/GoogleCloudStorage |  |
| UP-17 | FTP, FTPS and SFTP | Not started | L |  | FileUploaders/FTP, SFTP | Pick a Rust SFTP crate (team, DEPENDENCIES.md) |
| UP-18 | Amazon S3 and S3-compatible (also Lambda) | Not started | M |  | FileUploaders/AmazonS3 |  |
| UP-19 | Azure Storage | Not started | M |  | FileUploaders/AzureStorage |  |
| UP-20 | Backblaze B2 | Not started | M |  | FileUploaders/BackblazeB2 |  |
| UP-21 | ownCloud, Seafile, Immich | Not started | M |  | FileUploaders | Three small WebDAV and REST clients |
| UP-22 | Email (SMTP) uploader and email sharing | Not started | M |  | FileUploaders/Email |  |
| UP-23 | Uploader filters | Not started | S |  | UploaderFilter.cs |  |
| UP-24 | Other image hosts: ImageShack, Flickr, Photobucket, Chevereto, vgy.me | Not started | M | UP-07 (Flickr, Photobucket) | ImageUploaders | One row until each host is checked |
| UP-25 | Other text hosts: Pastebin, Paste2, Slexy, Paste.ee, Upaste, OneTimeSecret, Pastie, PrivateBin | Not started | M |  | TextUploaders |  |
| UP-26 | Other file hosts: Puush, Mega, MediaFire, SendSpace, ImgFish, Streamable, Sul, Lithiio, Transfersh, Plik, Pushbullet | Not started | M |  | FileUploaders |  |
| UP-27 | URL sharing services (Facebook, Reddit, Pinterest, Tumblr, LinkedIn, VK, Google Lens, Bing and others) and custom sharing | Not started | S |  | SharingServices |  |
| UP-28 | Drag and drop upload window | Not started | S |  | Presentation/DragDropUpload |  |
| UP-29 | Upload text, Upload URL and Shorten URL dialogs, clipboard content viewer | Done |  |  | Presentation/ClipboardUpload, URLUpload, ShortenURL | Compared with the reference (same window sizes; text in text boxes and buttons differs until Inter is bundled). Clicking the clipboard image preview needs the image viewer (TL-28) |
| UP-30 | Destination settings window (instances and routes, R008) | Not started | L | UP-07 | Presentation/ApplicationSettings | Design is R008; the C# app has per-uploader settings pages |
| UP-31 | Input box and select prompts in custom uploaders (defaults used today) | Not started | S |  |  |  |
| UP-32 | Proxy settings applied to uploads | Not started | S |  |  |  |
| UP-33 | Download URL contents and the response window | Partial | S |  |  | Download and upload (URL upload, clipboard URLs with `ClipboardUploadURLContents`) works; the response window is missing |
| UP-34 | Share button of the Stats window | Not started | S | TP-04 |  |  |
| UP-35 | Syntax token menus in the Custom uploader settings text boxes | Not started | S |  |  |  |

### Tools

`legacy/ShareX.Tools/Tools`. One tool per row. "overlay" means it draws on the screen like Region Capture, so it uses the capture surface per platform (R005). The Linux side of each overlay tool follows the overlay backends in [PLATFORMS.md](PLATFORMS.md). FFmpeg tools wait for the recording decision (screen recording (Capture table)).

| ID | Task | Status | Size | Needs | Legacy | Notes |
| --- | --- | --- | --- | --- | --- | --- |
| TL-01 | Color picker | Not started | M | overlay | Tools |  |
| TL-02 | Screen color picker | Not started | M | overlay | ShareX.Avalonia/Windows |  |
| TL-03 | Ruler | Not started | M | overlay | Tools/Ruler |  |
| TL-04 | Classic ruler | Not started | S | overlay | Tools/ClassicRuler |  |
| TL-05 | Mouse highlighter | Not started | M | overlay | Tools/MouseHighlighter |  |
| TL-06 | Inspect window | Not started | S | window list | Tools/InspectWindow |  |
| TL-07 | Borderless window | Not started | S | window list | Tools/BorderlessWindow |  |
| TL-08 | Pin to screen | Not started | M | overlay | Tools/PinToScreen |  |
| TL-09 | Image beautifier | Not started | M | image effects (Image Editor table) | Tools |  |
| TL-10 | Image combiner | Not started | M |  | Tools/ImageCombiner |  |
| TL-11 | Image splitter | Not started | S |  | Tools/ImageSplitter |  |
| TL-12 | Image resizer | Not started | S |  | Tools/ImageResizer |  |
| TL-13 | Image converter | Not started | S |  | Tools/ImageConverter |  |
| TL-14 | Image thumbnailer | Not started | S |  | Tools/ImageThumbnailer |  |
| TL-15 | Image comparer | Not started | M |  | Tools/ImageComparer |  |
| TL-16 | Image watermark | Not started | S |  | Tools/ImageWatermark |  |
| TL-17 | Icon converter | Not started | S |  | Tools/IconConverter |  |
| TL-18 | Background remover | Not started | L | ONNX runner | Tools/BackgroundRemover |  |
| TL-19 | Image effects window | Not started | M | image effects (Image Editor table) | Tools |  |
| TL-20 | QR code (generate and scan) | Not started | M |  | Tools/QRCode |  |
| TL-21 | Hash checker | Not started | S |  | Tools/HashChecker |  |
| TL-22 | Metadata viewer | Not started | S |  | Tools/Metadata |  |
| TL-23 | Analyze image | Not started | S |  | Tools/AnalyzeImage |  |
| TL-24 | OCR (PaddleOCR through ONNX, R003 §11.1 item 12) | Not started | L | ONNX runner | Tools/OCR |  |
| TL-25 | Directory indexer | Not started | M |  | Tools/DirectoryIndexer |  |
| TL-26 | Clipboard viewer | Not started | S |  | Tools/ClipboardViewer |  |
| TL-27 | Monitor test | Not started | S |  | Tools/MonitorTest |  |
| TL-28 | Image viewer | Not started | M |  | Tools |  |
| TL-29 | Network monitor | Not started | S |  | Tools/NetworkMonitor |  |
| TL-30 | Remote storage browser | Not started | M | UP-09 and others | Tools/RemoteStorageBrowser |  |
| TL-31 | Animated GIF maker | Not started | M | FFmpeg | Tools/AnimatedGifMaker |  |
| TL-32 | Animated GIF trimmer | Not started | M | FFmpeg | Tools/AnimatedGifTrimmer |  |
| TL-33 | Video converter | Not started | L | FFmpeg | Tools/VideoConverter |  |
| TL-34 | Video player | Not started | L | FFmpeg | Tools/VideoPlayer |  |
| TL-35 | Video thumbnailer and video trimmer | Not started | M | FFmpeg | Tools/VideoThumbnailer, VideoTrimmer |  |

### Photo editor and pixel editor

`legacy/ShareX.PhotoEditor`, `legacy/ShareX.PixelEditor`; design in planning R007 (document model split into `sharex-doc`). Each needs a task list of its own once R007 is Accepted.

| ID | Task | Status | Size | Needs | Legacy | Notes |
| --- | --- | --- | --- | --- | --- | --- |
| PE-01 | Photo editor: document model, layers, undo | Not started | XL | R007 | ShareX.PhotoEditor/Core | Split further before starting |
| PE-02 | Photo editor: window, layers panel, tool options | Not started | XL | PE-01 | ShareX.PhotoEditor/UI |  |
| PE-03 | Photo editor: tools and imaging | Not started | XL | PE-01 | ShareX.PhotoEditor/Tools, Imaging |  |
| PE-04 | Pixel editor: document model, palette, animation frames | Not started | XL | R007 | ShareX.PixelEditor/Core | Split further before starting |
| PE-05 | Pixel editor: window and tools | Not started | XL | PE-04 | ShareX.PixelEditor/UI, Tools |  |

### Watch folders, command line, single instance

| ID | Task | Status | Size | Needs | Legacy | Notes |
| --- | --- | --- | --- | --- | --- | --- |
| WF-01 | Watch folders (settings, per-folder task, filters) | Not started | M | TP-04 | WatchFolderManager.cs |  |
| WF-02 | Command line: `-portable`, `-sandbox`, `-silent`, job arguments, `-ImageEditor [file]` | Done |  |  | ShareXCLIManager.cs |  |
| WF-03 | Command line: upload and other commands of `ShareXCLIManager` | Not started | S |  | ShareXCLIManager.cs | Check what the legacy CLI accepts beyond jobs |
| WF-04 | Single instance | Not started | M | HK-05 | Program.cs | Same as HK-05 |

### Smaller windows and first run

`legacy/ShareX/Presentation`.

| ID | Task | Status | Size | Needs | Legacy | Notes |
| --- | --- | --- | --- | --- | --- | --- |
| SW-01 | About window | Not started | S |  | Presentation/About |  |
| SW-02 | Debug log window | Not started | S |  | Presentation/DebugLog |  |
| SW-03 | Display diagnostics | Not started | S | sharex-session | Presentation/DisplayDiagnostics | Can show `sharex --diagnose` output on Linux |
| SW-04 | Start screen and icon pack prompt (first run) | Not started | S |  | Presentation/StartScreen, IconPackPrompt |  |
| SW-05 | Easter eggs | Not started | S |  | EasterEggs |  |
| SW-06 | Donate, Follow ShareX and Discord links | Done |  |  | Presentation/MainWindow | In the navigation panel |

### Localization, themes and settings files

| ID | Task | Status | Size | Needs | Legacy | Notes |
| --- | --- | --- | --- | --- | --- | --- |
| LO-01 | All eleven RESX catalogs compiled in, language setting applies to every ported window | Done |  |  | Localization |  |
| TH-01 | Dark and light themes, Modern and Legacy icon packs, switch from the title bar and Application settings | Done |  |  | ShareX.Avalonia/Theming |  |
| SC-01 | `ApplicationConfig.json`, `HotkeysConfig.json`, `UploadersConfig.json`, `ImageEditorOptions` read and written compatibly | Done |  |  | SettingManager.cs | A real ShareX config round-trips unchanged |
| SC-02 | Migrate ShareX settings to destination instances and routes, with a report | Not started | M | UP-30 |  | R008 §3.7 |

