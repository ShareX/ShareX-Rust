# Feature parity checklist

The Rust port is complete when every item here is **Done**: implemented, tested, and compared against the
Avalonia ShareX on screen. A feature is not done because a placeholder exists.

Status: **Done** · **Partial** (what is missing is listed) · **Not started**

Platforms: implementation is cross-platform unless noted. Windows is the only platform verified on screen so far;
Linux and macOS have a CI build configured but have not been built or tested on screen yet (see [PLATFORMS.md](PLATFORMS.md)).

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

| Feature | Status | Notes |
| --- | --- | --- |
| Main window (title bar, theme toggle, always on top, navigation panel, task list, thumbnails, hotkey panel) | Partial | Title bar, caption buttons, navigation, Capture flyout and hotkey panel pixel-compared (text antialiasing differs); thumbnail view works but is not compared; list view, thumbnail context menu, drag and drop, combine images, image preview pane missing; Tools opens a flat menu instead of the category grid |
| Tray icon and tray menu | Partial | Windows: tray icon with left, double, middle and right click actions and ShareX's own menu at the pointer (verified on screen). macOS (`tray-icon`) and Linux (`ksni`) use native menus built from the same entries, untested; tray progress icon and balloon tips missing |
| Global hotkeys and hotkey settings | Partial | Hotkeys from `HotkeysConfig.json` are registered (`global-hotkey`), repeat limit and Disable hotkeys work. Hotkey settings window: add, remove, edit task, duplicate, move, reset, task picker by category, hotkey recording (Windows reads virtual keys, so Print Screen, Pause and numpad keys work; elsewhere letters, digits, F keys and navigation keys), registration state (pixel-compared). Disable hotkeys on fullscreen not implemented |
| Task pipeline: after capture tasks, after upload tasks, destinations, workflows | Partial | Copy image, save (patterns, sub folders, auto JPEG, file exists rule), save with dialog, thumbnail, copy file/path/folder, show in explorer, annotate (editor task mode) work. Not ported: quick task menu, after capture window, beautify, effects, photo editor, pin, print, actions, analyze, QR, OCR, before upload window, upload, delete file, file exists dialog (unique name used). Workflows menu runs hotkey workflows; After capture/upload task and destination menus edit the default task settings |
| Application settings, task settings | Partial | `ApplicationConfig.json`, `HotkeysConfig.json` read and written compatibly (unknown values kept; a real ShareX config round-trips unchanged), with backups. Application settings window: General, Theme (theme, icon pack), Paths, Settings, Main window, Upload, History, Print, Proxy and Advanced pages with search (General page pixel-compared). Missing: Integration page (startup shortcut, shell menus, browser extensions, Steam), Clipboard formats page, spacing sliders, accent color, Edit quick task menu, Install dev build, personal folder editing, export/import/reset. Task settings window (default and per hotkey, with Override sections and a page tree): Task, Notifications, Image, Thumbnail, Capture, Region capture, File naming, Clipboard upload and Advanced pages (Notifications pixel-compared). Missing pages: Effects, Screen recorder, OCR, Uploader filters, Tools, Image editor, Mouse highlighter, Actions, Watch folders; missing rows: PNG/BMP/GIF/JPEG encoder options, preconfigured region, notification buttons, custom sounds, time zone, destination menu and uploader accounts on the Task page |
| History and image history | Partial | Finished tasks are saved to `History.db` (same SQLite schema and value formats as ShareX). History window (`sharex-history-ui`, pixel-compared): search with process name suggestions, Advanced filters (file name, URL, type, host, date range), Favorites, Stats, Import folder, Settings (remember search text and window state, saved in `ApplicationConfig.HistorySettings`); list with configurable, resizable columns (header context menu) and multi-selection; image preview; the item context menu (open and copy submenus, favorite, edit tag, edit item, rename file, delete from history, delete file) and its shortcuts; window size, position and list width remembered. Missing: dragging files out of the list, previews of remote image URLs, the actions that need features not ported yet (upload, photo editor, video/GIF trimming, pin to screen, analyze image, image viewer). Image history window (pixel-compared): thumbnail cards (file name above, below or hidden, favorite star) loaded in batches as the list scrolls with thumbnails decoded in the background, multi-selection, keyboard navigation, the same dialogs and its own context menu and settings (thumbnail size, header, batch size, auto load, hide missing files, images and videos only); clicking an image opens it with the system viewer until the image viewer is ported; no video thumbnails. Stats window (pixel-compared): totals with the split bar, Today, Past 7 days, Streak and Busiest day, the calendar heat map (past year, all years, single years), the time of day chart with filters, and the day of week, top apps, destinations and file types breakdowns, with hover tooltips and the region date formats. Missing: the Share button (needs the image upload task) |
| Uploaders (image, text, file, URL shorteners, sharing services, custom uploaders) | Partial | `sharex-uploaders`: `UploadersConfig.json` read and written compatibly (a ShareX config round-trips unchanged); HTTP uploads with streamed bodies, upload progress, cancellation and ShareX's error report; custom uploaders (`.sxcu` read and written, old syntax migrated, request URL, parameters, headers, multipart, form, JSON, XML and binary bodies; `{response}`, `{responseurl}`, `{header}`, `{json}` (JSONPath subset), `{xml}` (XPath subset), `{regex}` with lookarounds and named groups, `{filename}`, `{input}`, `{base64}`, `{random}`, `{select}`, `{inputbox}`, `{outputbox}`); Imgur (anonymous; no client ID is built in, like ShareX's source), Pomf, Uguu, Hastebin, shared folder; URL shorteners is.gd, v.gd, TinyURL, turl.ca, vurl, 2.gp, qr.net, YOURLS, Polr, Kutt, Zero Width Shortener and custom. Capture tasks upload with progress on the thumbnail, a failure badge, URL regex replace, force HTTPS, URL shortening (also automatic by length), copy URL with the clipboard content format and open URL; uploads go to the history with their URLs (tested end to end against a local server). Upload jobs: file upload and folder upload (pickers, more than 10 files confirmed, last folder remembered), files and folders passed on the command line, clipboard upload (image with or without the after capture tasks, files, text with the custom text format and `TextTaskSaveAsFile`, URLs shortened with `ClipboardUploadShortenURL`), URL shortening tasks and Stop all uploads. Missing: OAuth uploaders (Imgur accounts, Dropbox, Google Drive, OneDrive, Box, Gist, bit.ly, ...), FTP and SFTP, Amazon S3, Azure, Backblaze B2, Google Cloud Storage, ownCloud, Seafile, Immich, Email, the other text and file hosts, URL sharing services, uploader filters, the input box and select prompts (they use their defaults), proxy settings, the Upload text, Upload URL and Shorten URL dialogs, the clipboard content viewer, drag and drop upload, URL contents download, folder indexing, the Destination settings window, the response window, the syntax token menus of the Custom uploader settings text boxes. Custom uploader settings window (compared with the reference): library with search, New, Import (and dropping `.sxcu` files), Duplicate, Export, Remove, Export all and Clear all; the Overview, Request (method, URL, parameters, headers), Body (type, arguments, file form name, JSON/XML data with Beautify and Minify), Response (URLs, error message, Test URL syntax dialog) and Test sections (uploads the ShareX logo, a sample text or the ShareX URL with the uploader chosen for each kind and shows the result); changes apply immediately |
| Tools (color picker, ruler, pin to screen, OCR, QR code, hash checker, image combiner/splitter/resizer/converter/thumbnailer, video tools, monitor test, ...) | Not started | |
| Photo editor, pixel editor | Not started | |
| Watch folders, CLI arguments, single instance | Partial | `-portable`, `-sandbox`, `-silent`, job arguments (`-RectangleRegion`, ...), `-ImageEditor [file]`; single instance and watch folders missing |
| Localization (all ShareX languages) | Partial | All eleven RESX catalogs are compiled in; the language setting (and Automatic) applies to every ported window; strings of unported windows are naturally unused |
| Themes (dark, light, accent color, density), icon packs (Modern, Legacy) | Partial | Dark/Light and Modern/Legacy switch from the title bar and Application settings; system theme, accent color and compact density missing |
| Settings files compatible with ShareX JSON | Partial | `ImageEditorOptions` reads ShareX's JSON |
