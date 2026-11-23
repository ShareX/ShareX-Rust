# Feature parity checklist

The Rust port is complete when every item here is **Done**: implemented, tested, and compared against the
Avalonia ShareX on screen. A feature is not done because a placeholder exists.

Status, per platform (the **Windows**, **Linux** and **macOS** columns): **Done** · **Partial** (what is missing is
listed) · **Not started** · **Not checked** (written, but not yet run and compared with the reference on that platform).
A platform column only says Done after that feature was run and compared on that platform (GOAL.md). Until then it
says Not checked. Task rows in the Main application section link to their GitHub issue.

Platforms: implementation is cross-platform unless noted. Windows is the only platform verified on screen so far. Linux
and macOS build and pass tests in CI, and the Linux tray was checked on Hyprland, but no Linux or macOS window has been
compared with the reference yet (see [PLATFORMS.md](PLATFORMS.md)).

## Image Editor (`ShareX.ImageEditor`)

| Feature | Windows | Linux | macOS | Notes |
| --- | --- | --- | --- | --- |
| Editor window (maximized, title `ShareX - Image Editor - WxH - name`) | Done | Not checked | Not checked |  |
| Canvas: centered image, checkerboard, 1px border, 8px margin | Done | Not checked | Not checked | Pixel-compared |
| Zoom (Ctrl+wheel, Ctrl +/-, Ctrl+0 fit, zoom picker with levels and Zoom to Fit) | Done | Not checked | Not checked | Picker compared with ShareX: same levels, layout and text; rows show the hover of the other pickers for consistency (ShareX's `transparent-button` shows none, decided by Jaex 23 Nov 2026); the popup fades in rising 8px, with the same 8px padding under Zoom to Fit as above the first row (ShareX adds 6px more there). ShareX leaves its popup at 98% scale and 8px low (`zoom-upward` overrides the open state); that bug is not copied |
| Scrolling (wheel, Shift+wheel, middle-button pan), scroll bars | Done | Not checked | Not checked | Fluent's overlay bars, thicker than Fluent's to be easier to press: a 6px thumb until the pointer is over one, then a 10px thumb with arrow buttons on a 16px bar. The thumb drags, the track pages by the viewport and the arrows step 48px; a held track or arrow repeats (400ms, then every 50ms) |
| Main toolbar (drag handle, File, tools, groups, separators, tooltips with hotkeys) | Done | Not checked | Not checked | Pixel-compared; sub-1px icon antialiasing differs from Skia. Layout read from `ToolbarItems` (order, hidden items, groups, spacer width and line, edited hotkeys). The drag handle moves the main and options toolbars together, kept inside the view, with four round corners away from the top edge; a double click puts them back; the offset is saved in `TopToolbarOffsetX` and `TopToolbarOffsetY`. Dropdowns turn their chevron up and drop their hover and tooltip while open; popups use the `popup-surface` shadow and fade in sliding down 8px. GPUI has no four-way move cursor, so the handle shows an open hand |
| Tool hotkeys (V R E L A F T O N I D J K H W B P M S C U X, numpad) | Partial | Not checked | Not checked | Hotkeys come from `ToolbarItems` and hidden items keep them; GPUI reports number row and number pad digits alike, so `D1` and `NumPad1` both match either |
| Tool options row (per-tool visibility from `MainViewModel.ToolOptions`) | Done | Not checked | Not checked |  |
| Border/fill/text color dropdowns | Done | Not checked | Not checked | Own color picker design (agreed with Jaex, #198), not a copy of `ColorPickerPanel`: saturation/brightness area, hue and opacity sliders, hex field, palette, recent colors shared through `ApplicationConfig.RecentColors`, screen color picker (frozen screen; in Region Capture it picks from the capture). Changes apply live and undo as one step |
| Thickness picker | Done | Not checked | Not checked |  |
| Border style picker | Done | Not checked | Not checked |  |
| Corner radius picker | Done | Not checked | Not checked |  |
| Arrow style picker | Done | Not checked | Not checked | Localized names in `BuildAvailableArrowStyles` order, each with its 36 x 14 preview (`ArrowStylePreviewGeometryConverter`), also on the button; compared with ShareX |
| Font size, font family, text alignment pickers | Done | Not checked | Not checked | Compared with ShareX. Font size popup: a box for a custom size (focused and selected when it opens; Enter applies "36", "36.5" or "36 pt", 1 to 1000), then the sizes. Font family popup (260 wide): search (ignores case, spaces and symbols; Enter picks the first match, Escape clears then closes), the fonts the text engine can draw, each in its own font unless the font cannot draw its own name (symbol fonts), opening at the top. Alignment popup: a list of icon and name |
| Bold / italic toggles | Done | Not checked | Not checked |  |
| Step type and start number pickers | Done | Not checked | Not checked | `StepTypePickerDropdown` and `NumberPickerDropdown` (1 to 10) |
| Effect strength slider | Done | Not checked | Not checked | `StrengthSlider` on a Fluent-style slider (sharex-ui `Slider`); dragging undoes as one step |
| Shadow toggle and shadow options popup (right click) | Done | Not checked | Not checked | Color (with the color picker), blur, opacity and offsets; applied to the selected shape when it has a shadow. Compared with ShareX (13px semibold labels) |
| Bottom toolbar (zoom, copy, save, save as, pin, print, upload) | Partial | Not checked | Not checked | Pin, print and upload are host services (`ImageEditorCallbacks`), disabled in the standalone editor as in ShareX. Upload (Ctrl+U) and pin (Ctrl+P) work in the app; print (Ctrl+Shift+P) waits for the app's printing |
| File menu (New, Open, Open recent, New from screenshot, Save, Save as, Exit) | Done | Not checked | Not checked | New (Ctrl+N, the New image dialog), Open, Open recent (a submenu of the last `MaxRecentImageFiles` opened files; a missing file is dropped with a notification), Save, Save as, Exit work. New from screenshot (region, full screen) when the app hosts the editor, also on the start screen: the editor leaves the screen for 250 ms and comes back with the screenshot; a cancelled capture keeps the image |
| Context menu (undo, redo, delete, flatten, cut, copy, paste, duplicate, z-order, toggle toolbars) | Done | Not checked | Not checked | All entries work, enabled states follow `CanExecute`. Compared with ShareX, as is the File menu: 14px headers, 13px gestures (semibold in the context menu), 13px icons, disabled items dim their header and gesture |
| Undo / redo (Ctrl+Z, Ctrl+Y) | Done | Not checked | Not checked | Snapshot history, 100 steps |
| Delete, delete all (Delete, Shift+Delete) | Done | Not checked | Not checked |  |
| Duplicate (Ctrl+D), z-order (Home, End, PageUp, PageDown), nudge with arrows | Done | Not checked | Not checked |  |
| Copy / cut / paste annotations (Ctrl+Shift+C, Ctrl+X, Ctrl+V), flatten (Ctrl+Shift+F) | Done | Not checked | Not checked | Process-wide annotation clipboard, 20px paste offset |
| Paste image from clipboard (bitmap or image files), drag & drop images | Done | Not checked | Not checked | Goes through the insert image dialog |
| Selection: click to select, move, 8 resize handles, rotate handle | Done | Not checked | Not checked | Handles drawn as in `SelectionResizeNode` |
| Hover outline (black/white dashes) | Done | Not checked | Not checked | Along lines, arrows and freehand paths, an ellipse for ellipses, round effects and steps without a tail, else the rotated bounds 2px out; active tool shapes only (any with Select) |
| Rectangle | Done | Not checked | Not checked | Pixel-compared with the reference |
| Ellipse | Done | Not checked | Not checked |  |
| Line (with curve handle) | Done | Not checked | Not checked |  |
| Arrow: Classic, Modern, Double, Basic, Line; rounded corners; curve | Done | Not checked | Not checked |  |
| Freehand (smoothing, Shift for straight segments, arrow head) | Done | Not checked | Not checked |  |
| Text (outlined text, editing, fonts) | Done | Not checked | Not checked | Click to create, type, Enter/Esc/click away to commit, Shift+Enter or Ctrl+Enter for a new line, double click to edit; rendered as stroked glyph outlines like `OutlinedTextControl` (pixel-compared). A new text has a white-bordered box that grows with the text and no handles until it is committed (`CreateCreationTextEditor`); editing an existing one shows a gray-bordered box that wraps at its width (`CreateTextEditor`). GPUI cannot rotate or align text in an input, so the box stays upright and left-aligned while typing |
| Speech balloon (tail, auto size) | Done | Not checked | Not checked | Rounded body joined with the tail as one outline (`SpeechBalloonControl`); tail handle, a placed tail stays put while the body moves, resizes or turns; text box opens on creation and double click (grows a short drag to 200 x 100), Enter or click away ends it, Shift+Enter adds a line; auto size fits the body to the text as it is typed; tail, auto size and corner radius in the options row. The text box is left-aligned while typing (GPUI's multi-line input has no alignment) and does not turn with a rotated balloon. Region Capture uses the same text box |
| Step (number styles, tail) | Done | Not checked | Not checked | Drawing, numbering, tail handle, step type and start number pickers; the tail toggle applies to the selected step |
| Image (insert image, insert dialog: center, expand down, expand right) | Done | Not checked | Not checked | Insert, move, resize, rotate work; double click on an image or clone picks a file that replaces it at its own size, centered where the old one was (one undo step) |
| Clone | Done | Not checked | Not checked | Copies the image region into a movable image annotation |
| Emoji (picker dialog) | Done | Not checked | Not checked | Picker with search and groups over the C# emoji catalog (`EmojiPickerDialogView`), previews drawn in the background; the chosen emoji is a 160px sticker at the center of the visible canvas; double click picks a replacement. Drawn with the system color emoji font (Segoe UI Emoji, Apple Color Emoji or Noto Color Emoji) at the size it is shown, so it stays sharp when resized or zoomed. Region Capture opens it over the window the tool was chosen in and puts the emoji in the middle of that monitor |
| Cursor | Done | Not checked | Not checked | The bundled split, no-move and pan cursors decode on every platform; the other types are the system cursors on Windows only. Cursor type picker with previews; changing the type updates the selected cursor |
| Highlight | Done | Not checked | Not checked | `HighlightAnnotation` per-pixel math |
| Smart eraser | Done | Not checked | Not checked | `ConfigureFill`: stretches matching left/right columns, else top/bottom rows, else the color sampled where drawing started |
| Blur | Done | Not checked | Not checked | Triple box blur approximating Skia's Gaussian |
| Pixelate | Done | Not checked | Not checked | Linear downscale + nearest upscale, as Skia |
| Magnify | Done | Not checked | Not checked |  |
| Spotlight (darken, blur, ellipse) | Done | Not checked | Not checked | Strength and blur sliders |
| Crop (quick crop on release, or drag, Shift square, Enter/double-click confirm, right-click cancel) | Done | Not checked | Not checked | The adorner of `CropAdorner`: #8C000000 shade outside the crop, white dashed outline, rule-of-thirds guides from 24 x 24 and the "X: Y: W: H:" label above the corner (inside it near the image top). Without quick crop the pending crop gets the C# handles (L brackets at the corners, bars at the edges, resize cursors), dragging inside moves it, and a Crop button sits under it (above when it would leave the image); handles keep it inside the image and at least 16 x 16, Escape during a drag restores it. The Crop button stays at its own size at any zoom; C# scales it with the canvas |
| Cut out | Done | Not checked | Not checked | Direction picked after 15px, strip overlay, annotations shifted or removed |
| Canvas size, auto expand canvas | Done | Not checked | Not checked | Canvas size tool (X or its toolbar button, `EditorView.CanvasResize`): a frame in the accent color over a black or white halo with eight handles; edges drag outward to add room (shown in the fill color, a checkerboard when transparent) or inward to crop (shaded); a panel under the frame shows the new size, the fill color picker, Apply and Cancel; Enter or a double click applies, Escape or a right click cancels, choosing a tool or an undo closes it; a big image is zoomed out to show the whole frame and the zoom comes back after. Auto expand (`AutoExpandCanvasToFit`): a shape drawn, moved, resized or nudged past the image edge, or text committed past it, grows the canvas on the crossed sides with 16px to spare, in the canvas fill color, as its own undo step; effects, spotlight and smart eraser never expand it; off in Region Capture. While a new text is typed the canvas grows right and down in steps of 150px (`ExpandCanvasLive`, not an undo step) and is fitted exactly when the text is committed |
| Background panel (margin, padding, smart padding, corners, shadow, gradients, image) | Done | Not checked | Not checked | Left panel (`BackgroundSettingsPanel`) with margin, padding, smart padding (off when the image has no uniform border), rounded corner and shadow sliders, output ratio (Auto, 1:1 ... 2:3), and the fill: gradient with two color popups and the 60 presets, color, transparent or an image (covering the frame). While the panel is open the canvas shows the frame live and copy, save and task results include it (`AreBackgroundEffectsActive`). Wallpaper mode (`CanvasBackgroundMode.Wallpaper`): the desktop wallpaper covering the frame, offered where it can be read; Windows for now (`SPI_GETDESKWALLPAPER`, then `TranscodedImageCache`); macOS and Linux still to do |
| Image effects browser and the ~90 image effects (`Core/ImageEffects`) | Not started | Not started | Not started |  |
| Toolbar customization dialog | Done | Not checked | Not checked | `ToolbarCustomizationDialogView` from Task settings (Image editor and Region capture pages, Customize toolbar...), in its own window: the toolbar row and the palette of spacers and hidden items, drag and drop between them, double click to add, Delete, Ctrl+Left/Right to move, Shift+Left/Right for the spacer width; hotkey boxes (click and press, Backspace or Delete clears) with invalid and duplicate checks; spacer width; Reset, OK, Cancel. Spacers are resized with the width buttons or Shift+arrows, not by dragging their edge |
| Start screen, new image dialog | Done | Not checked | Not checked | Start screen compared with ShareX pixel by pixel (text antialiasing aside); Tools > Image editor opens on it, as `OpenImageEditor` does. New image dialog (`NewImageDialogView`: width and height 1 to 10000, transparent or a solid color, Enter for OK). Start screen (`StartScreenDialogView`) when the standalone editor opens without a file: new image, open, load from clipboard, load from URL (the box is filled from a URL on the clipboard; the host downloads it), exit, and the recent files; problems show in the red status box. New from screenshot is not offered yet |
| Notifications (toast with icon, hover keeps it open, click dismisses) | Done | Not checked | Not checked | Copy, save, insert, crop, cut out, image opened (Open and Open recent, with the file path) and new image created (with the size), as ShareX shows them; none for the image given at startup or loaded from the clipboard, a URL or a screenshot, as in ShareX. Compared with ShareX: the text is one TextBlock in `Text`, 13px semibold |
| Exit confirmation | Done | Not checked | Not checked | `ConfirmationDialogView` when closing with unsaved changes (Escape, File > Exit, the window close button) and `ShowExitConfirmation` is on: Yes saves (asking where when there is no file) and closes, No closes, Cancel or a click outside keeps editing; changes are counted from the last open or save |
| Annotation shadows (`DropShadowEffect`) | Done | Not checked | Not checked | Blur sigma from Skia's radius conversion. Only the shape's area and its coverage are blurred; a moved shape's layer is moved on the GPU, not drawn again |
| Print, pin to screen, upload from editor | Partial | Not checked | Not checked | Upload goes through the task's image upload, pin to screen through the task's pin options. Print is wired as a service; it needs the app's printing, which is not ported yet |
| Save formats (PNG, JPEG, BMP, GIF, WebP, TIFF, ICO) | Done | Not checked | Not checked | JPEG/BMP flattened onto white |
| Easter eggs (shader overlay) | Not planned | Not planned | Not planned | Dropped by Jaex (23 Nov 2026) |

## Region Capture (`ShareX.ScreenCaptureLib/Presentation/RegionCapture`)

| Feature | Windows | Linux | macOS | Notes |
| --- | --- | --- | --- | --- |
| Frozen screenshot of all monitors, one borderless topmost window per monitor | Done | Not checked | Not checked | Windows: fullscreen popups; Linux/macOS untested |
| Dim outside the selection (`BackgroundDimStrength`, 20%) | Done | Not checked | Not checked | Pixel-compared |
| Window and client-area detection on hover | Done | Not checked | Not checked | Windows: `WindowsRectangleList` port (client areas, controls, cloaked/tool windows skipped). The selected or clicked window's title and process name go to the task (`%t`, `%pn`) |
| Ant outline (accent + halo dashes 5/5), center crosshair | Done | Not checked | Not checked |  |
| Rectangle selection (inclusive pixels, Shift square, minimum size 5) | Done | Not checked | Not checked | Shift squares at once when pressed or released while drawing; Ctrl moves the region being drawn; a press on a hovered window becomes a new region after 4px |
| Quick capture (release captures) | Done | Not checked | Not checked |  |
| Click on a hovered window selects it | Done | Not checked | Not checked |  |
| Magnifier (circle/square, pixel grid, center highlight, size/pixel count via wheel) | Done | Not checked | Not checked | Wheel follows `MagnifierScrollAction` (resize or zoom, Ctrl for the other); shrinking past the smallest size hides it until scrolled up. The changed size and zoom are saved back to the task settings they came from |
| Pointer and selection info labels | Done | Not checked | Not checked | Pointer label text is 1px higher than the reference |
| Toolbar (drag handle, region tool, annotation tools, options row) | Done | Not checked | Not checked | Layout from Region Capture's own `ToolbarItems` with the rectangle, ellipse and freehand region items. Dragged by its handle (double click resets), position saved in `ToolbarPosition`, follows the pointer across monitors until the first interaction, Ctrl+wheel sets the button size (saved), compact toolbar, Ctrl+H hides it. GPUI has no four-way move cursor, so the handle shows an open hand. Scaling covers the buttons, spacing and option controls but not the content of the option dropdowns |
| Annotating in Region Capture (shared editor tools) | Partial | Not checked | Not checked | Same status as the editor tools |
| Resize nodes on the selection (non-quick mode), moving the selection | Done | Not checked | Not checked | Eight nodes, none on freehand regions |
| Right, middle, X1 and X2 click actions (`RegionCaptureAction*Click`) | Done | Not checked | Not checked | All nine actions, in region and annotation mode; a right press while drawing cancels the region |
| Keys: Enter, Space (fullscreen), ` (active monitor), arrows move the pointer (Shift: 10px), Delete, Ctrl+H, Tab | Done | Not checked | Not checked | 500ms input delay as in ShareX (Escape always works). Arrow keys move the pointer on Windows only |
| Enter captures the selection or the monitor under the pointer; Esc cancels | Done | Not checked | Not checked |  |
| Multi-region mode, ellipse and freehand regions | Done | Not checked | Not checked | Ellipse/freehand outlines are dashed GPUI paths; their dim is an antialiased image cut to the shapes; the capture keeps only pixels inside the regions |
| Last region, custom region, transparent region capture | Done | Not checked | Not checked | Capture last region action and the last region job (several regions masked) work, for the session; custom region selection has no annotation tools. Transparent region capture draws over the live desktop (transparent GPUI windows) and captures after they close |
| Screen crosshair option, dim all except selection | Done | Not checked | Not checked |  |
| Custom info text (`$x $y $r $g $b $hex $HEX $name $c100` ...) | Done | Not checked | Not checked | `CodeMenuEntryPixelInfo` with the closest known color name |
| Custom cursors (Crosshair.cur, open/closed hand) | Partial | Not checked | Not checked | System cursors are used: GPUI only offers its cursor styles, not cursor images |
| Cursor in the capture (`ShowCursor`), active monitor mode | Done | Not checked | Not checked | Windows: the cursor is a movable image annotation in Region Capture and drawn into other captures; monochrome cursors that invert the screen are drawn over the captured pixels. Active monitor mode captures only the monitor under the pointer and keeps the pointer on it (`ClipCursor`). Linux and macOS have no cursor capture yet |

## Capture

| Feature | Windows | Linux | macOS | Notes |
| --- | --- | --- | --- | --- |
| Fullscreen, monitor, active monitor, window (Capture > Window menu), active window | Partial | Not checked | Not checked | Work from menus, hotkeys and `-PrintScreen`-style arguments; shadow, transparent and client area options partly; the cursor is drawn into captures on Windows |
| Last region, custom region | Partial | Not checked | Not checked | Last region is remembered for the session only (ShareX keeps it in settings) |
| Scrolling capture | Not started | Not started | Not started |  |
| Auto capture | Not started | Not started | Not started |  |
| Screen recording (FFmpeg, MP4/GIF, region/window/monitor, recorder bar) | Not started | Not started | Not started |  |
| HDR screen capture | Not started | Not started | Not started |  |
| Capture delays, show cursor, transparent window capture | Partial | Not checked | Not checked | Screenshot delay and "just once" work; showing the cursor and transparent capture are not ported |

## Main application

Broken into tasks of about a week or less (the sections below replace one row per area). Each task has an **ID** to use in
issues and branches, a **size**, and what it **needs** first. Sizes are estimates for one developer, not measurements:
**S** up to 1 day, **M** 2 to 4 days, **L** 1 to 2 weeks, **XL** more than 2 weeks (split it before starting). "Legacy" is
the folder or file under `legacy/` to read first.

### Main window

The window you see first (`legacy/ShareX/Presentation/MainWindow`).

| ID | Task | Windows | Linux | macOS | Size | Needs | Issue | Legacy | Notes |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| MW-01 | Title bar, caption buttons, theme toggle, always on top, navigation panel, Capture flyout, hotkey panel | Done | Not checked | Not checked |  |  |  | Presentation/MainWindow | Pixel-compared; text antialiasing differs |
| MW-02 | Task thumbnail view | Partial | Not checked | Not checked | M |  | [#1](https://github.com/ShareX/ShareX-Rust/issues/1) | Presentation/MainWindow | Works, not compared with the reference |
| MW-03 | Task list view | Not started | Not started | Not started | M | MW-02 | [#2](https://github.com/ShareX/ShareX-Rust/issues/2) | Presentation/MainWindow |  |
| MW-04 | Thumbnail and list context menu | Not started | Not started | Not started | M | MW-02, TP-05 | [#3](https://github.com/ShareX/ShareX-Rust/issues/3) | Presentation/MainWindow | Many entries need features from other rows: upload again, copy URL, open, delete, analyze |
| MW-05 | Drag and drop onto the main window | Partial | Not checked | Not checked | S | UP-28 | [#4](https://github.com/ShareX/ShareX-Rust/issues/4) | Presentation/MainWindow | Files and folders dropped anywhere on the window upload with the default task settings (`UploadManager.DragDropUpload`), under the "Release to upload files" overlay (`DropOverlay`); pixel-compared on Windows at 100% (the card sits 1px higher, antialiasing otherwise). Missing: dropped text and images (not files), which GPUI does not deliver from other apps; dragging a thumbnail onto another to combine is MW-06 |
| MW-06 | Combine images from the thumbnail list | Not started | Not started | Not started | S | TL-10 | [#5](https://github.com/ShareX/ShareX-Rust/issues/5) | Presentation/MainWindow |  |
| MW-07 | Image preview pane | Not started | Not started | Not started | M | MW-02 | [#6](https://github.com/ShareX/ShareX-Rust/issues/6) | Presentation/MainWindow |  |
| MW-08 | Tools opens the category grid | Done | Not checked | Not checked |  | TL-01 to TL-35 | [#7](https://github.com/ShareX/ShareX-Rust/issues/7) | Presentation/MainWindow | Grid in the navigation flyout and as the tray Tools submenu, with Edit (`HiddenTools`); pixel-compared (antialiasing only). GPUI cannot draw outside the main window, so a grid taller than the window scrolls inside it instead of extending below it. The tools themselves are TL-01 to TL-35 |
| MW-09 | Per-task progress, speed and status text in the list | Partial | Not checked | Not checked | S | MW-03 | [#8](https://github.com/ShareX/ShareX-Rust/issues/8) | Presentation/MainWindow | Thumbnails show progress and failure; the list has no columns yet |

### Tray and notifications

`legacy/ShareX/Presentation/Notification`, `ActionsToolbar`, `Infrastructure`.

| ID | Task | Windows | Linux | macOS | Size | Needs | Issue | Legacy | Notes |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| TR-01 | Windows tray icon, click actions and ShareX menu at the pointer | Done | n/a | n/a |  |  |  | Presentation/MainWindow | Verified on screen |
| TR-02 | Linux tray icon and menu (`ksni`) | n/a | Partial | n/a | S |  | [#9](https://github.com/ShareX/ShareX-Rust/issues/9) |  | Registers with the host and the whole menu reads over D-Bus (checked on Hyprland); not checked on GNOME, KDE or in a real right click |
| TR-03 | macOS tray icon and menu (`tray-icon`) | n/a | n/a | Partial | S |  | [#10](https://github.com/ShareX/ShareX-Rust/issues/10) |  | Builds in CI, never run |
| TR-04 | Tray progress icon (percentage while uploading) | Partial | Partial | Partial | M |  | [#11](https://github.com/ShareX/ShareX-Rust/issues/11) | Infrastructure | Average percentage of the working tasks drawn as in `GetProgressIconBytes` (`ShowProgressInTrayIcon`); icon drawing unit tested, not yet seen in a tray during a real upload |
| TR-05 | Balloon tips and toast notification window | Partial | Not checked | Not checked | M |  | [#12](https://github.com/ShareX/ShareX-Rust/issues/12) | Presentation/Notification | Windows, on screen at 100%: the tip and the image notification open in the work area corner 5 px from the edges, from the task's placement, monitor, size, duration and fade settings, without taking the focus or showing in the taskbar. Shown after a capture or upload completes or fails, on Disable hotkeys, and the first time the main window goes to the tray; Automatically hide on screen capture closes it. The hover caption and buttons, the click actions and the fade are tested in code but not compared with the C# window on screen. Missing: dragging the file out (GPUI's Windows backend cannot start a drag to other apps), the Pin to screen and Delete file actions (not ported), Disable notifications on full screen, the settings save failure tip, sounds (TS-05). Linux posts to `org.freedesktop.Notifications` through GPUI when the session plan picks it (title, text, buttons as actions, the body runs the left click action; no preview image, the desktop's own timeout, Automatically hide on screen capture cannot close it, and nothing is shown when no notification service runs); never run. macOS uses the window; never run, and the pointer position is only known on Windows, so Active monitor means the primary monitor there and hover comes from the card's mouse events |
| TR-06 | Actions toolbar | Not started | Not started | Not started | M | HK-02 | [#13](https://github.com/ShareX/ShareX-Rust/issues/13) | Presentation/ActionsToolbar |  |

### Hotkeys

`HotkeyManager.cs`, `Presentation/HotkeySettings`.

| ID | Task | Windows | Linux | macOS | Size | Needs | Issue | Legacy | Notes |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| HK-01 | Register hotkeys from `HotkeysConfig.json`, repeat limit, Disable hotkeys | Done | Not checked | Not checked |  |  |  | HotkeyManager.cs | Windows verified |
| HK-02 | Hotkey settings window (add, remove, edit task, duplicate, move, reset, record) | Done | Not checked | Not checked |  |  |  | Presentation/HotkeySettings | Pixel-compared; recording off Windows covers letters, digits, F keys and navigation keys only |
| HK-03 | Disable hotkeys while a fullscreen app is active | Not started | Not started | Not started | S |  | [#14](https://github.com/ShareX/ShareX-Rust/issues/14) | HotkeyManager.cs | Per platform: foreground window API on Windows, X11, none on Wayland |
| HK-04 | Linux hotkeys: GlobalShortcuts portal, compositor binding with the trigger client | n/a | Not started | n/a | L | sharex-session | [#15](https://github.com/ShareX/ShareX-Rust/issues/15) |  | R002 P3. Needs `sharex-ipc` and the trigger binary (R003 §5.3) |
| HK-05 | Single instance and handing arguments to the running instance | Not started | Not started | Not started | M | HK-04 | [#16](https://github.com/ShareX/ShareX-Rust/issues/16) | Program.cs | Same `sharex-ipc` |
| HK-06 | macOS hotkey permissions and first-run prompt | n/a | n/a | Not started | S |  | [#17](https://github.com/ShareX/ShareX-Rust/issues/17) |  | `global-hotkey` registers; the permission prompt is not handled |

### Task pipeline

What happens after a capture or upload (`TaskSettings.cs`, `WorkerTask.cs`, `TaskHelpers.cs`).

| ID | Task | Windows | Linux | macOS | Size | Needs | Issue | Legacy | Notes |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| TP-01 | Copy image, save (patterns, sub folders, auto JPEG, file exists rule), save with dialog, thumbnail | Done | Not checked | Not checked |  |  |  | WorkerTask.cs |  |
| TP-02 | Copy file, path and folder; show in file manager; annotate in the editor | Done | Not checked | Not checked |  |  |  | WorkerTask.cs |  |
| TP-03 | Workflows menu and the After capture, After upload and Destinations menus (edit default task settings) | Done | Not checked | Not checked |  |  |  | Presentation/MainWindow |  |
| TP-04 | Upload as an after capture task, with progress and history | Partial | Not checked | Not checked | S | UP-01 | [#18](https://github.com/ShareX/ShareX-Rust/issues/18) | WorkerTask.cs | Works for the ported destinations |
| TP-05 | Delete file after upload | Not checked | Not checked | Not checked | S | TP-04 | [#19](https://github.com/ShareX/ShareX-Rust/issues/19) | WorkerTask.cs | Coded and unit tested, not run on screen. Deletes only the capture's own file, only after a successful upload (issue #135) |
| TP-06 | File exists dialog (a unique name is used today) | Not started | Not started | Not started | S |  | [#20](https://github.com/ShareX/ShareX-Rust/issues/20) | Presentation/FileExist |  |
| TP-07 | After capture window | Not started | Not started | Not started | M |  | [#21](https://github.com/ShareX/ShareX-Rust/issues/21) | Presentation/AfterCapture |  |
| TP-08 | Before upload window and upload confirmation | Not started | Not started | Not started | S | TP-04 | [#22](https://github.com/ShareX/ShareX-Rust/issues/22) | Presentation/BeforeUpload, UploadConfirmation |  |
| TP-09 | Quick task menu | Not started | Not started | Not started | M |  | [#23](https://github.com/ShareX/ShareX-Rust/issues/23) | QuickTaskMenu.cs |  |
| TP-10 | Image effects as an after capture task, and beautify | Not started | Not started | Not started | M | image effects (Image Editor table) | [#24](https://github.com/ShareX/ShareX-Rust/issues/24) |  |  |
| TP-11 | Pin to screen and print as after capture tasks | Not started | Not started | Not started | S | TL-08 | [#25](https://github.com/ShareX/ShareX-Rust/issues/25) |  |  |
| TP-12 | Actions: run external programs after capture | Not started | Not started | Not started | M |  | [#26](https://github.com/ShareX/ShareX-Rust/issues/26) | Presentation/TaskSettings | Includes the Actions page of task settings, TS-14 |
| TP-13 | Analyze image, QR code and OCR as after capture tasks | Not started | Not started | Not started | S | TL-20, TL-24, TL-33 | [#27](https://github.com/ShareX/ShareX-Rust/issues/27) |  |  |

### Application settings

`Presentation/ApplicationSettings`. Pages General, Theme, Paths, Settings, Main window, Upload, History, Print, Proxy and Advanced exist, with search.

| ID | Task | Windows | Linux | macOS | Size | Needs | Issue | Legacy | Notes |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| AS-01 | Pages General, Theme, Paths, Settings, Main window, Upload, History, Print, Proxy, Advanced and search | Done | Not checked | Not checked |  |  |  | Presentation/ApplicationSettings | General page pixel-compared |
| AS-02 | Integration page: start with the system (startup shortcut) | Not started | Not started | Not started | S |  | [#28](https://github.com/ShareX/ShareX-Rust/issues/28) | StartupManager.cs | Per platform: Windows shortcut, Linux autostart `.desktop`, macOS login item |
| AS-03 | Integration page: file manager and shell menu entries | Not started | Not started | Not started | M |  | [#29](https://github.com/ShareX/ShareX-Rust/issues/29) | IntegrationHelpers.cs | Per platform; needs a design for Linux file managers |
| AS-04 | Integration page: browser extensions and the native messaging host | Not started | Not started | Not started | M |  | [#30](https://github.com/ShareX/ShareX-Rust/issues/30) | NativeMessageInput.cs | `ShareX.NativeMessagingHost`, Chrome and Firefox manifests |
| AS-05 | Integration page: Steam | Not started | Not started | Not started | S |  | [#31](https://github.com/ShareX/ShareX-Rust/issues/31) |  |  |
| AS-06 | Clipboard formats page | Not started | Not started | Not started | S |  | [#32](https://github.com/ShareX/ShareX-Rust/issues/32) |  |  |
| AS-07 | Theme: accent color, spacing sliders, compact density, system theme | Not started | Not started | Not started | M |  | [#33](https://github.com/ShareX/ShareX-Rust/issues/33) | ShareX.Avalonia/Theming | AccentPalette, SpacingArea, CompactMode |
| AS-08 | Edit quick task menu | Not started | Not started | Not started | S | TP-09 | [#34](https://github.com/ShareX/ShareX-Rust/issues/34) | Presentation/QuickTaskMenuEditor |  |
| AS-09 | Personal folder editing | Not started | Not started | Not started | S |  | [#35](https://github.com/ShareX/ShareX-Rust/issues/35) |  |  |
| AS-10 | Export, import and reset settings | Not started | Not started | Not started | M |  | [#36](https://github.com/ShareX/ShareX-Rust/issues/36) | SettingManager.cs |  |
| AS-11 | Update check and Install dev build | Not started | Not started | Not started | M |  | [#37](https://github.com/ShareX/ShareX-Rust/issues/37) | ShareXUpdateManager.cs | Needs a release feed decision (team) |

### Task settings

`Presentation/TaskSettings`, default and per hotkey, with Override sections and a page tree.

| ID | Task | Windows | Linux | macOS | Size | Needs | Issue | Legacy | Notes |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| TS-01 | Pages Task, Notifications, Image, Thumbnail, Capture, Region capture, File naming, Clipboard upload, Advanced | Done | Not checked | Not checked |  |  |  | Presentation/TaskSettings | Notifications pixel-compared |
| TS-02 | Task page: destination menu and uploader accounts | Not started | Not started | Not started | M | UP-30 | [#38](https://github.com/ShareX/ShareX-Rust/issues/38) |  |  |
| TS-03 | Image page: PNG, BMP, GIF and JPEG encoder options | Not checked | Not checked | Not checked | S |  | [#39](https://github.com/ShareX/ShareX-Rust/issues/39) | Presentation/TaskSettings | Image page conditional PNG/JPEG/GIF/BMP/WebP encoder options and Automatic JPEG visibility/enablement + modeled TaskSettingsImage encoder fields/enums implemented and unit tested; not compared on screen yet |
| TS-04 | Capture page: preconfigured region | Not checked | Not checked | Not checked | S |  | [#40](https://github.com/ShareX/ShareX-Rust/issues/40) | Presentation/TaskSettings | Capture page Preconfigured region 2x2 X/Y/Width/Height grid, Select region... capture hook, and transparent-gated shadow controls implemented and unit tested; not compared on screen yet |
| TS-05 | Notifications: notification buttons, custom sounds | Not started | Not started | Not started | S | TR-05 | [#41](https://github.com/ShareX/ShareX-Rust/issues/41) |  |  |
| TS-06 | File naming: time zone | Not checked | Not checked | Not checked | S |  | [#42](https://github.com/ShareX/ShareX-Rust/issues/42) |  | Parser (`chrono_tz` + Windows CLDR mapping) and `TaskSettings` File naming `TimeZone` card (`UseCustomTimeZone` checkbox, `CustomTimeZone` combo box, and live zoned pattern previews) implemented and unit tested ([#139](https://github.com/ShareX/ShareX-Rust/issues/139)) |
| TS-07 | Effects page | Not started | Not started | Not started | M | image effects (Image Editor table) | [#43](https://github.com/ShareX/ShareX-Rust/issues/43) |  |  |
| TS-08 | Screen recorder page | Not started | Not started | Not started | M | screen recording (Capture table) | [#44](https://github.com/ShareX/ShareX-Rust/issues/44) |  |  |
| TS-09 | OCR page | Not started | Not started | Not started | S | TL-24 | [#45](https://github.com/ShareX/ShareX-Rust/issues/45) |  |  |
| TS-10 | Uploader filters page | Not checked | Not checked | Not checked | S | UP-23 | [#46](https://github.com/ShareX/ShareX-Rust/issues/46) | Presentation/TaskSettings | Uploader filters settings page (`uploader_filters_page` in `task_settings.rs` with filter list, sorted `Uploader` combo, `Extensions` input, and Add/Update/Remove actions) implemented and unit tested; not compared on screen yet |
| TS-11 | Tools page | Not checked | Not checked | Not checked | S |  | [#47](https://github.com/ShareX/ShareX-Rust/issues/47) | Presentation/TaskSettings | Tools page (OverrideToolsSettings + ScreenColorPickerOptions format/ctrl/info/magnifier) and modeled TaskSettingsTools implemented and unit tested; not compared on screen yet |
| TS-12 | Image editor page | Not checked | Not checked | Not checked | S |  | [#48](https://github.com/ShareX/ShareX-Rust/issues/48) | Presentation/TaskSettings | Image editor page under Tools (EditorOptions toggles + CanvasFillColor swatch/hex picker) implemented and unit tested; not compared on screen yet |
| TS-13 | Mouse highlighter page | Not started | Not started | Not started | S | TL-15 | [#49](https://github.com/ShareX/ShareX-Rust/issues/49) |  |  |
| TS-14 | Actions page | Not started | Not started | Not started | M | TP-12 | [#50](https://github.com/ShareX/ShareX-Rust/issues/50) |  |  |
| TS-15 | Watch folders page | Not started | Not started | Not started | M | WF-01 | [#51](https://github.com/ShareX/ShareX-Rust/issues/51) |  |  |

### History

`ShareX.HistoryLib`, `legacy/ShareX/Presentation` history windows. Stored in the same `History.db`.

| ID | Task | Windows | Linux | macOS | Size | Needs | Issue | Legacy | Notes |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| HI-01 | History window: search, filters, favorites, columns, preview, context menu, remembered state | Done | Not checked | Not checked |  |  |  | ShareX.HistoryLib | Pixel-compared |
| HI-02 | Image history window: thumbnail cards, batches, selection, settings | Done | Not checked | Not checked |  |  |  | ShareX.HistoryLib | Pixel-compared; opens the system viewer until TL-28 |
| HI-03 | Stats window | Done | Not checked | Not checked | S |  | [#52](https://github.com/ShareX/ShareX-Rust/issues/52) | ShareX.HistoryLib | Share button draws the whole page on the CPU (tiny-skia, cosmic-text), as the window lays it out, and runs the after capture tasks on it; checked against the window on Windows |
| HI-04 | Drag files out of the history list | Not started | Not started | Not started | S |  | [#53](https://github.com/ShareX/ShareX-Rust/issues/53) |  |  |
| HI-05 | Previews of remote image URLs | Not checked | Not checked | Not checked | S |  | [#54](https://github.com/ShareX/ShareX-Rust/issues/54) | ShareX.HistoryLib | Remote HTTP/HTTPS image URL fallback in HistoryView::update_preview via HistoryServices::download_image + sharex_uploaders::http::download_bytes (64 MiB cap, cancellation on selection change/window close, ProgressReader cancellation fix); unit tested, not checked on screen yet |
| HI-06 | Video thumbnails in image history | Not started | Not started | Not started | M | screen recording (Capture table) | [#55](https://github.com/ShareX/ShareX-Rust/issues/55) |  |  |
| HI-07 | History actions that need other features: upload, photo editor, trim, pin, analyze, image viewer | Not started | Not started | Not started | M | TL-*, PE-* | [#56](https://github.com/ShareX/ShareX-Rust/issues/56) |  | Wire each in as its feature lands |

### Uploaders and destinations

`ShareX.UploadersLib`. The service lists below are the destination enums in `legacy/ShareX.UploadersLib/Enums.cs`. Before porting a host, check it is still live.

| ID | Task | Windows | Linux | macOS | Size | Needs | Issue | Legacy | Notes |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| UP-01 | Config compatible with ShareX, HTTP engine with progress and cancel, error report | Done | Not checked | Not checked |  |  |  | UploadersConfig.cs |  |
| UP-02 | Custom uploaders (`.sxcu`, all body types and syntax tokens) | Done | Not checked | Not checked |  |  |  | CustomUploader |  |
| UP-03 | Destinations: Imgur (anonymous), Pomf, Uguu, Hastebin, Shared folder | Done | Not checked | Not checked |  |  |  |  |  |
| UP-04 | URL shorteners: is.gd, v.gd, TinyURL, turl.ca, vurl, 2.gp, qr.net, YOURLS, Polr, Kutt, Zero Width, custom | Done | Not checked | Not checked |  |  |  | URLShorteners |  |
| UP-05 | Custom uploader settings window | Done | Not checked | Not checked |  |  |  | Presentation/CustomUploaderSettings | Compared with the reference |
| UP-06 | Upload jobs: file, folder, clipboard, URL shortening, command line files | Done | Not checked | Not checked |  |  |  | UploadManager.cs |  |
| UP-07 | OAuth foundation: OAuth 1 and 2, browser sign-in with a local redirect, token storage (secrets stay out of the settings file, R008 §3.9) | Not checked | Not checked | Not checked | L |  | [#57](https://github.com/ShareX/ShareX-Rust/issues/57) | OAuth | OAuth 1.0a (RFC 5849 HMAC-SHA1, verified against official test vector), OAuth 2.0 + PKCE (RFC 7636 S256/plain, token exchange/refresh, Google OAuth2 config), loopback browser listener (`OAuthCallbackPage`), and out-of-settings `SecretStore` (OS stores under `src/sys/` with Encrypt-then-MAC `FileSecretStore` fallback; secrets skipped on settings serialization, R008 §3.9). Unblocks UP-08 to UP-16; not tested against live OAuth providers yet |
| UP-08 | Imgur accounts | Not checked | Not checked | Not checked | M | UP-07 | [#58](https://github.com/ShareX/ShareX-Rust/issues/58) | ImageUploaders/Imgur | OAuth 2.0 PIN authorization, refresh token + automatic retry on invalid-token error, album upload (`ImgurUploadSelectedAlbum`/`ImgurSelectedAlbum`), paginated `get_albums` and `get_album_images`, and `UploadersConfig` round-trip wired in `imgur.rs`; verified against mock HTTP server, not tested against live Imgur yet |
| UP-09 | Dropbox | Not checked | Not checked | Not checked | M | UP-07 | [#59](https://github.com/ShareX/ShareX-Rust/issues/59) | FileUploaders/Dropbox | OAuth 2.0 auth/code exchange, account lookup, `/2/files/upload` (150 MB limit check, `NameParser` path), `/2/sharing/create_shared_link_with_settings` with `shared_link_already_exists` -> `list_shared_links` fallback, direct link rewrite (`dl.dropboxusercontent.com/scl/fi/`), `UploadersConfig` round-trip, and `upload_file_to("Dropbox")` wired in `dropbox.rs`; verified against mock HTTP server, not tested against live Dropbox yet |
| UP-10 | Google Drive | Not checked | Not checked | Not checked | M | UP-07 | [#60](https://github.com/ShareX/ShareX-Rust/issues/60) | FileUploaders/GoogleDrive | OAuth 2.0 token refresh check, `Body::MultipartRelated` upload (`/upload/drive/v3/files`), public reader permissions, `DirectLink` (`webContentLink` without `export` vs `webViewLink`), folder/shared drive metadata (`GetFolders`/`GetDrives`), and `UploadersConfig` round-trip wired in `google_drive.rs`; verified against mock HTTP server, not tested against live Google Drive yet |
| UP-11 | OneDrive | Not checked | Not checked | Not checked | M | UP-07 | [#61](https://github.com/ShareX/ShareX-Rust/issues/61) | FileUploaders/OneDrive | Microsoft v2.0 OAuth2+PKCE, token refresh, `get_path_info`, `createUploadSession`, chunked `PUT` (`MAX_SEGMENT_SIZE = 64 MiB`), `createLink`, `UploadersConfig` round-trip, and `upload_file_to("OneDrive")` wired in `onedrive.rs`; verified against mock HTTP server, not tested against live OneDrive yet |
| UP-12 | Box | Not checked | Not checked | Not checked | M | UP-07 | [#62](https://github.com/ShareX/ShareX-Rust/issues/62) | FileUploaders/Box | OAuth2 token exchange/refresh, `get_files`, `create_shared_link`, multipart upload, `UploadersConfig` round-trip, and `upload_file_to("Box")` wired in `box_storage.rs`; verified against mock HTTP server, not tested against live Box yet |
| UP-13 | GitHub Gist | Not checked | Not checked | Not checked | S | UP-07 | [#63](https://github.com/ShareX/ShareX-Rust/issues/63) | TextUploaders/GitHubGist | OAuth 2.0 authorization URL/code exchange, public/secret Gist upload (`POST /gists`), `GistRawURL`, `GistCustomURL` (GitHub Enterprise), `UploadersConfig` round-trip, and `Text("Gist")` dispatch wired in `gist.rs`; verified against mock HTTP server, not tested against live GitHub yet |
| UP-14 | bit.ly and Firebase Dynamic Links shorteners | Not checked | Not checked | Not checked | S | UP-07 | [#64](https://github.com/ShareX/ShareX-Rust/issues/64) | URLShorteners | `BITLY` (OAuth 2.0 auth/code exchange + `/v4/shorten` with custom domain) and `FirebaseDynamicLinks` (`v1/shortLinks` with `SHORT` suffix and scheme stripping) wired into `UploadersConfig` and `services::shorten`; verified against mock HTTP servers, not tested live yet |
| UP-15 | YouTube | Not checked | Not checked | Not checked | M | UP-07 | [#65](https://github.com/ShareX/ShareX-Rust/issues/65) | FileUploaders/YouTube | Google OAuth2 config, `Body::MultipartRelated` upload to `youtube/v3/videos`, `UploadersConfig` round-trip, and `upload_file_to("YouTube")` wired in `youtube.rs`; verified against mock HTTP server, not tested against live YouTube yet |
| UP-16 | Google Cloud Storage | Not checked | Not checked | Not checked | M | UP-07 | [#66](https://github.com/ShareX/ShareX-Rust/issues/66) | FileUploaders/GoogleCloudStorage | OAuth 2.0 `Body::MultipartRelated` upload (`/upload/storage/v1/b/{Bucket}/o`), `NameParserType::FilePath` prefix + per-category extension removal, public `allUsers` ACL, custom domain/default `storage.googleapis.com` URL generation, and `UploadersConfig` round-trip wired in `gcs.rs`; verified against mock HTTP server, not tested against live GCS yet |
| UP-17 | FTP, FTPS and SFTP | Not started | Not started | Not started | L |  | [#67](https://github.com/ShareX/ShareX-Rust/issues/67) | FileUploaders/FTP, SFTP | Pick a Rust SFTP crate (team, DEPENDENCIES.md) |
| UP-18 | Amazon S3 and S3-compatible (also Lambda) | Not checked | Not checked | Not checked | M |  | [#68](https://github.com/ShareX/ShareX-Rust/issues/68) | FileUploaders/AmazonS3 | AWS SigV4 (verified against official AWS PutObject vector), path-style and virtual-host addressing, single and multipart upload with abort-on-error, `ListObjectsV2`, `DeleteObject`, custom CNAME, and `Lambda` uploader wired into `UploadersConfig` and `upload_file_to`; verified against mock HTTP server, not tested against live AWS yet |
| UP-19 | Azure Storage | Not checked | Not checked | Not checked | M |  | [#69](https://github.com/ShareX/ShareX-Rust/issues/69) | FileUploaders/AzureStorage | SharedKey HMAC-SHA256 `Put Blob` (`BlockBlob`, API `2016-05-31`), `x-ms-blob-cache-control`, `$root` container, custom domain/environment, `NameParser` upload path, and `UploadersConfig` round-trip wired into `upload_file_to`; verified against mock HTTP server, not tested against live Azure yet |
| UP-20 | Backblaze B2 | Not checked | Not checked | Not checked | M |  | [#70](https://github.com/ShareX/ShareX-Rust/issues/70) | FileUploaders/BackblazeB2 | `b2_authorize_account`, bucket lookup, capability/prefix validation, `b2_get_upload_url`, SHA-1 `b2_upload_file` with 401/408/429/503 retries, custom URL and `UploadersConfig` round-trip wired and verified against mock HTTP server; not tested against live B2 yet |
| UP-21 | ownCloud, Seafile, Immich | Not checked | Not checked | Not checked | M |  | [#71](https://github.com/ShareX/ShareX-Rust/issues/71) | FileUploaders | Three WebDAV/REST clients (`OwnCloud`, `Seafile`, `Immich`) wired into `UploadersConfig` and `upload_file_to` and verified against mock HTTP servers; not tested against live servers yet |
| UP-22 | Email (SMTP) uploader and email sharing | Not checked | Not checked | Not checked | M |  | [#72](https://github.com/ShareX/ShareX-Rust/issues/72) | FileUploaders/Email | Synchronous RFC 5321/4954/3207/5322 SMTP client (`email.rs`, STARTTLS + implicit TLS on 465 via `rustls`/`webpki-roots`, `AUTH PLAIN`/`AUTH LOGIN`, RFC 2047 UTF-8 subjects, MIME multipart attachments, multiple recipients, progress & cancellation), `UploadersConfig` Email fields + destination instance snapshot, `Email` file uploader and `Email` URL sharing dispatch, and GPUI `EmailWindow` prompt (`upload_dialogs.rs`, `EmailRememberLastTo` persistence); verified against mock SMTP server and unit tests, not tested against a live SMTP server or pixel-compared on screen yet |
| UP-23 | Uploader filters | Not checked | Not checked | Not checked | S |  | [#73](https://github.com/ShareX/ShareX-Rust/issues/73) | UploaderFilter.cs | Settings model (`TaskSettingsUpload.UploaderFilters`), extension matching (`.tar.<ext>`, case-insensitive, leading dots ignored), `UploaderService` resolution and upload dispatch wired and unit tested; not run on screen. Settings UI page is TS-10 ([#46](https://github.com/ShareX/ShareX-Rust/issues/46)) |
| UP-24 | Other image hosts: ImageShack, Flickr, Photobucket, Chevereto, vgy.me | Not checked | Not checked | Not checked | M | UP-07 (Flickr, Photobucket) | [#74](https://github.com/ShareX/ShareX-Rust/issues/74) | ImageUploaders | All 5 image hosts (ImageShack, Flickr OAuth 1.0a + getSizes, Photobucket OAuth 1.0a, Chevereto, vgy.me) wired into UploadersConfig, image_hosts.rs, upload_to_service/upload_with_filters, and instances.rs; verified against mock HTTP servers (not tested live yet) |
| UP-25 | Other text hosts: Pastebin, Paste2, Slexy, Paste.ee, Upaste, OneTimeSecret, Pastie, PrivateBin | Not checked | Not checked | Not checked | M |  | [#75](https://github.com/ShareX/ShareX-Rust/issues/75) | TextUploaders | All 8 text uploaders (`Pastebin` login/raw/syntax list, `Paste2`, `Slexy`, `Paste_ee`, `Upaste`, `OneTimeSecret`, `Pastie`, and `PrivateBin` v2 client-encrypted PBKDF2-HMAC-SHA256 + AES-256-CBC + Base58) wired into `UploadersConfig` round-trip, `upload_text_to`, and `instances.rs`; verified against mock HTTP servers (not tested live yet) |
| UP-26 | Other file hosts: Puush, Mega, MediaFire, SendSpace, ImgFish, Streamable, Sul, Lithiio, Transfersh, Plik, Pushbullet | Not checked | Not checked | Not checked | M |  | [#76](https://github.com/ShareX/ShareX-Rust/issues/76) | FileUploaders | All 11 file hosts (`Puush`, `Mega` with chunked AES-128-CTR/CBC-MAC + hashcash + v1/v2 login/RSA session decryption + folder listing, `MediaFire` with SHA-1/MD5 signatures + key rotation + polling, `SendSpace` anonymous/user XML + MD5 login, `ImgFish`, `Streamable` transcode polling, `Sul`, `Lithiio`/`LobFile`, `Transfersh`, `Plik`, `Pushbullet` 3-step file push & devices) plus `Localhostr`/`Hostr` wired into `UploadersConfig` round-trip, `upload_file_to`, and `instances.rs`; verified against mock HTTP servers (not tested live yet) |
| UP-27 | URL sharing services (Facebook, Reddit, Pinterest, Tumblr, LinkedIn, VK, Google Lens, Bing and others) and custom sharing | Not checked | Not checked | Not checked | S |  | [#77](https://github.com/ShareX/ShareX-Rust/issues/77) | SharingServices | All 10 browser sharing services (Facebook, Reddit, Pinterest, Tumblr, LinkedIn, StumbleUpon, Delicious, VK, Google Lens, Bing Visual Search), CustomURLSharingService, Pushbullet link sharing, Email sharing (`UP-22`, [#72](https://github.com/ShareX/ShareX-Rust/issues/72)), `AfterUploadTasks::ShareURL` and `ClipboardUploadShareURL` wired and unit tested; not run on screen |
| UP-28 | Drag and drop upload window | Not checked | Not checked | Not checked | S |  | [#78](https://github.com/ShareX/ShareX-Rust/issues/78) | Presentation/DragDropUpload | Singleton borderless topmost GPUI `DragDropUploadWindow` (`drag_drop_upload.rs`) wired to `HotkeyType::DragDropUpload` with `DropSize`/`DropOffset`/`DropAlignment`/`DropOpacity`/`DropHoverOpacity`, left-drag move, right-click close, hover/drag-over highlight, and external file/folder drop upload; unit tested, not pixel-compared on screen yet |
| UP-29 | Upload text, Upload URL and Shorten URL dialogs, clipboard content viewer | Done | Not checked | Not checked |  |  | [#79](https://github.com/ShareX/ShareX-Rust/issues/79) | Presentation/ClipboardUpload, URLUpload, ShortenURL | Compared with the reference (same window sizes). Clicking the clipboard image preview needs the image viewer (TL-28) |
| UP-30 | Destination settings window (instances and routes, R008) | Partial | Partial | Partial | L | UP-07 | [#80](https://github.com/ShareX/ShareX-Rust/issues/80) | Presentation/ApplicationSettings | Core ShareX#8868 / R008 destination instances, premade & custom file types, multi-instance settings overlay, per-task/hotkey route overrides, history tags, legacy migration (`migrate_from_legacy`), cross-process `FileTypeRoutes.json` store, `sharex instance`/`route`/`upload` CLI, and GPUI Destination settings window (Extension routes, File type routes, Instances & migration tabs + per-hotkey route overrides in Task settings) in place (#176, #178, #80); visual parity check and per-uploader OAuth login forms still to complete |
| UP-31 | Input box and select prompts in custom uploaders (defaults used today) | Not checked | Not checked | Not checked | S |  | [#81](https://github.com/ShareX/ShareX-Rust/issues/81) | Presentation/Dialogs | GPUI `AppInteraction` (`upload_dialogs.rs`) wired into `upload.rs` for `{inputbox:...}`, `{select:...}`, and `{outputbox:...}` with foreground modal prompts (`PromptDialog`) and headless/close fallback |
| UP-32 | Proxy settings applied to uploads | Not checked | Not checked | Not checked | S |  | [#82](https://github.com/ShareX/ShareX-Rust/issues/82) | HelpersLib/ProxyInfo.cs, HttpClientFactory.cs | Per-request proxy: manual, automatic (environment vars; Windows/macOS system proxy is #136), BypassOnLocal, IPv6 bracketed, credentials never carried to a redirect target; unit tested, not run on screen |
| UP-33 | Download URL contents and the response window | Not checked | Not checked | Not checked | S |  | [#83](https://github.com/ShareX/ShareX-Rust/issues/83) |  | Download and upload (URL upload, clipboard URLs with `ClipboardUploadURLContents`) and singleton GPUI `ResponseWindow` (`response_window.rs`: Result, Response info, and Response text tabs with Copy/Open URLs and JSON/XML pretty-formatting, wired into Custom uploader settings tests and `TaskItem.upload_result`) implemented and unit tested; not pixel-compared on screen yet |
| UP-34 | Share button of the Stats window | Done | Not checked | Not checked | S |  | [#84](https://github.com/ShareX/ShareX-Rust/issues/84) | StatsWindow.axaml.cs | Done with HI-03 (#52): the default task's after capture tasks run on the picture, so it uploads when they do |
| UP-35 | Syntax token menus in the Custom uploader settings text boxes | Not checked | Not checked | Not checked | S |  | [#85](https://github.com/ShareX/ShareX-Rust/issues/85) | Presentation/CustomUploaderSettings | Compact `{}` syntax token menu button and `FlyoutMenu` on request/body (`InputTokens`) and response/syntax-test (`OutputTokens`) fields in `custom_uploader_settings.rs`, inserting tokens at the selection/caret and triggering `apply`/`update_syntax_test` |

### Tools

`legacy/ShareX.Tools/Tools`. One tool per row. "overlay" means it draws on the screen like Region Capture, so it uses the capture surface per platform (R005). The Linux side of each overlay tool follows the overlay backends in [PLATFORMS.md](PLATFORMS.md). FFmpeg tools wait for the recording decision (screen recording (Capture table)).

| ID | Task | Windows | Linux | macOS | Size | Needs | Issue | Legacy | Notes |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| TL-01 | Color picker | Not started | Not started | Not started | M | overlay | [#86](https://github.com/ShareX/ShareX-Rust/issues/86) | Tools |  |
| TL-02 | Screen color picker | Not started | Not started | Not started | M | overlay | [#87](https://github.com/ShareX/ShareX-Rust/issues/87) | ShareX.Avalonia/Windows |  |
| TL-03 | Ruler | Done | Not checked | Not checked | M | overlay | [#88](https://github.com/ShareX/ShareX-Rust/issues/88) | Tools/Ruler | Logic in `sharex_tools::ruler` (color runs, content snapping, tolerance, nudge, label layout), transparent overlay per monitor in `sharex-app/src/ruler.rs`; Tools grid, tray Tools menu, hotkey and `-Ruler`. Compared with the C# app on Windows at 100%: same measurements, label positions within 2 px. Linux and macOS use the same GPUI overlay windows as Region Capture (no layer-shell on Wayland yet) |
| TL-04 | Classic ruler | Not checked | Not checked | Not checked | S | overlay | [#89](https://github.com/ShareX/ShareX-Rust/issues/89) | Tools/ClassicRuler | A ruler mode of Region Capture (`sharex_region::classic_ruler`) with Region Capture's options: draw, move, resize (handles, arrow keys with Ctrl/Alt/Shift) or click a window to measure it; 10/100px ticks, position/size/area/perimeter/distance/angle card, Ctrl+C copies the measurement, right click removes the rectangle or closes. From the Tools menu and the `ClassicRuler` hotkey/`-ClassicRuler`. Not yet compared with the C# app on screen |
| TL-05 | Mouse highlighter | Not started | Not started | Not started | M | overlay | [#90](https://github.com/ShareX/ShareX-Rust/issues/90) | Tools/MouseHighlighter |  |
| TL-06 | Inspect window | Not started | Not started | Not started | S | window list | [#91](https://github.com/ShareX/ShareX-Rust/issues/91) | Tools/InspectWindow |  |
| TL-07 | Borderless window | Not started | Not started | Not started | S | window list | [#92](https://github.com/ShareX/ShareX-Rust/issues/92) | Tools/BorderlessWindow |  |
| TL-08 | Pin to screen | Partial | Not checked | Not checked | M | overlay | [#93](https://github.com/ShareX/ShareX-Rust/issues/93) | Tools/PinToScreen | Pinned window (drag, wheel scale, Ctrl+wheel opacity, double click preview, middle click reset, right click close, arrow keys, Ctrl+C, hover toolbar), startup window, the five Pin to screen hotkeys, the Tools entry and the pin of the Image Editor and History work on Windows; `PinToScreenOptions` read and written in task settings. The options window (toolbar gear) saves to the task the image was pinned with and applies to the open image; it stays above its pinned image. Missing: the ActionCompleted sound. Not compared with ShareX yet. Dragging across monitors with different scaling flickers until released: GPUI applies Windows' suggested size for the new DPI and does not handle `WM_GETDPISCALEDSIZE` |
| TL-09 | Image beautifier | Not started | Not started | Not started | M | image effects (Image Editor table) | [#94](https://github.com/ShareX/ShareX-Rust/issues/94) | Tools |  |
| TL-10 | Image combiner | Not started | Not started | Not started | M |  | [#95](https://github.com/ShareX/ShareX-Rust/issues/95) | Tools/ImageCombiner |  |
| TL-11 | Image splitter | Not started | Not started | Not started | S |  | [#96](https://github.com/ShareX/ShareX-Rust/issues/96) | Tools/ImageSplitter |  |
| TL-12 | Image resizer | Done | Not checked | Not checked | S |  | [#97](https://github.com/ShareX/ShareX-Rust/issues/97) | Tools/ImageResizer | Window (`image_resizer_window.rs`) on the `sharex-tools` logic, opened from the Tools grid and the `ImageResizer` hotkey: image list with multiple selection, Add/Remove, drop, width/height, Fill/Fit/Stretch, PNG/JPEG with quality and background, file name template, output folder, live preview (100ms debounce, off the UI thread), Resize opens the folder of the first file. Pixel-compared on Windows at 100% in the empty, PNG and JPEG states (1.2 to 2.2% differ, text antialiasing). Clicking the preview needs the image viewer (TL-28) |
| TL-13 | Image converter | Not started | Not started | Not started | S |  | [#98](https://github.com/ShareX/ShareX-Rust/issues/98) | Tools/ImageConverter |  |
| TL-14 | Image thumbnailer | Not started | Not started | Not started | S |  | [#99](https://github.com/ShareX/ShareX-Rust/issues/99) | Tools/ImageThumbnailer |  |
| TL-15 | Image comparer | Not started | Not started | Not started | M |  | [#100](https://github.com/ShareX/ShareX-Rust/issues/100) | Tools/ImageComparer |  |
| TL-16 | Image watermark | Not started | Not started | Not started | S |  | [#101](https://github.com/ShareX/ShareX-Rust/issues/101) | Tools/ImageWatermark |  |
| TL-17 | Icon converter | Not started | Not started | Not started | S |  | [#102](https://github.com/ShareX/ShareX-Rust/issues/102) | Tools/IconConverter |  |
| TL-18 | Background remover | Not started | Not started | Not started | L | ONNX runner | [#103](https://github.com/ShareX/ShareX-Rust/issues/103) | Tools/BackgroundRemover |  |
| TL-19 | Image effects window | Not started | Not started | Not started | M | image effects (Image Editor table) | [#104](https://github.com/ShareX/ShareX-Rust/issues/104) | Tools |  |
| TL-20 | QR code (generate and scan) | Not started | Not started | Not started | M |  | [#105](https://github.com/ShareX/ShareX-Rust/issues/105) | Tools/QRCode |  |
| TL-21 | Hash checker | Not started | Not started | Not started | S |  | [#106](https://github.com/ShareX/ShareX-Rust/issues/106) | Tools/HashChecker |  |
| TL-22 | Metadata viewer | Not started | Not started | Not started | S |  | [#107](https://github.com/ShareX/ShareX-Rust/issues/107) | Tools/Metadata |  |
| TL-23 | Analyze image | Not started | Not started | Not started | S |  | [#108](https://github.com/ShareX/ShareX-Rust/issues/108) | Tools/AnalyzeImage |  |
| TL-24 | OCR (PaddleOCR through ONNX, R003 §11.1 item 12) | Not started | Not started | Not started | L | ONNX runner | [#109](https://github.com/ShareX/ShareX-Rust/issues/109) | Tools/OCR |  |
| TL-25 | Directory indexer | Not started | Not started | Not started | M |  | [#110](https://github.com/ShareX/ShareX-Rust/issues/110) | Tools/DirectoryIndexer |  |
| TL-26 | Clipboard viewer | Not started | Not started | Not started | S |  | [#111](https://github.com/ShareX/ShareX-Rust/issues/111) | Tools/ClipboardViewer |  |
| TL-27 | Monitor test | Not started | Not started | Not started | S |  | [#112](https://github.com/ShareX/ShareX-Rust/issues/112) | Tools/MonitorTest |  |
| TL-28 | Image viewer | Not started | Not started | Not started | M |  | [#113](https://github.com/ShareX/ShareX-Rust/issues/113) | Tools |  |
| TL-29 | Network monitor | Done | Not checked | Not checked | S |  | [#114](https://github.com/ShareX/ShareX-Rust/issues/114) | Tools/NetworkMonitor | Opens from Tools and the `NetworkMonitor` job. Pings the target's endpoints at once and keeps the fastest reply, confirms a failure a second later before logging a disconnect, keeps 24 hours of samples and the newest 1000 events, writes `Logs/NetworkMonitor.log` (none in the sandbox). Pings: `IcmpSendEcho` on Windows; an unprivileged ICMP datagram socket on macOS and Linux, else the `ping` command. Compared with ShareX on Windows at 100%: layout, sizes and colours match; the combo chevrons are Lucide's, a little heavier than Fluent's glyph, and the chart's grid lines are not split across two pixel rows. The "No active network interface" check is left out: its message is never shown |
| TL-30 | Remote storage browser | Not started | Not started | Not started | M | UP-09 and others | [#115](https://github.com/ShareX/ShareX-Rust/issues/115) | Tools/RemoteStorageBrowser |  |
| TL-31 | Animated GIF maker | Not started | Not started | Not started | M | FFmpeg | [#116](https://github.com/ShareX/ShareX-Rust/issues/116) | Tools/AnimatedGifMaker |  |
| TL-32 | Animated GIF trimmer | Not started | Not started | Not started | M |  | [#117](https://github.com/ShareX/ShareX-Rust/issues/117) | Tools/AnimatedGifTrimmer | Logic done in `sharex-tools::animated_gif_trimmer` (block parser, lossless cut, re-encode with crop and scale, frame composition, selection state); the window is next. Needs no FFmpeg: legacy reads and writes GIF itself |
| TL-33 | Video converter | Not started | Not started | Not started | L | FFmpeg | [#118](https://github.com/ShareX/ShareX-Rust/issues/118) | Tools/VideoConverter |  |
| TL-34 | Video player | Not started | Not started | Not started | L | FFmpeg | [#119](https://github.com/ShareX/ShareX-Rust/issues/119) | Tools/VideoPlayer |  |
| TL-35 | Video thumbnailer and video trimmer | Not started | Not started | Not started | M | FFmpeg | [#120](https://github.com/ShareX/ShareX-Rust/issues/120) | Tools/VideoThumbnailer, VideoTrimmer |  |

### Photo editor and pixel editor

`legacy/ShareX.PhotoEditor`, `legacy/ShareX.PixelEditor`; design in planning R007 (document model split into `sharex-doc`). Each needs a task list of its own once R007 is Accepted.

| ID | Task | Windows | Linux | macOS | Size | Needs | Issue | Legacy | Notes |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| PE-01 | Photo editor: document model, layers, undo | Not started | Not started | Not started | XL | R007 | [#121](https://github.com/ShareX/ShareX-Rust/issues/121) | ShareX.PhotoEditor/Core | Split further before starting |
| PE-02 | Photo editor: window, layers panel, tool options | Not started | Not started | Not started | XL | PE-01 | [#122](https://github.com/ShareX/ShareX-Rust/issues/122) | ShareX.PhotoEditor/UI |  |
| PE-03 | Photo editor: tools and imaging | Not started | Not started | Not started | XL | PE-01 | [#123](https://github.com/ShareX/ShareX-Rust/issues/123) | ShareX.PhotoEditor/Tools, Imaging |  |
| PE-04 | Pixel editor: document model, palette, animation frames | Not started | Not started | Not started | XL | R007 | [#124](https://github.com/ShareX/ShareX-Rust/issues/124) | ShareX.PixelEditor/Core | Split further before starting |
| PE-05 | Pixel editor: window and tools | Not started | Not started | Not started | XL | PE-04 | [#125](https://github.com/ShareX/ShareX-Rust/issues/125) | ShareX.PixelEditor/UI, Tools |  |

### Watch folders, command line, single instance

| ID | Task | Windows | Linux | macOS | Size | Needs | Issue | Legacy | Notes |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| WF-01 | Watch folders (settings, per-folder task, filters) | Not started | Not started | Not started | M | TP-04 | [#126](https://github.com/ShareX/ShareX-Rust/issues/126) | WatchFolderManager.cs |  |
| WF-02 | Command line: `-portable`, `-sandbox`, `-silent`, job arguments, `-ImageEditor [file]` | Done | Not checked | Not checked |  |  |  | ShareXCLIManager.cs |  |
| WF-03 | Command line: upload and other commands of `ShareXCLIManager` | Not checked | Not checked | Not checked | S |  | [#127](https://github.com/ShareX/ShareX-Rust/issues/127) | ShareXCLIManager.cs | `CLIManager` parsing and `UseCommandLineArgs` (`-task`, `-workflow`, `-CustomUploader` `.sxcu` import, `-ImageEffect` notice, `-NativeMessagingInput`, `-<HotkeyType> [filePath]`, positional HTTP/HTTPS URLs and files/folders) wired in `crates/sharex-app` and unit tested; not tested on screen yet |
| WF-04 | Single instance | Not started | Not started | Not started | M | HK-05 | [#128](https://github.com/ShareX/ShareX-Rust/issues/128) | Program.cs | Same as HK-05 |

### Smaller windows and first run

`legacy/ShareX/Presentation`.

| ID | Task | Windows | Linux | macOS | Size | Needs | Issue | Legacy | Notes |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| SW-01 | About window | Done | Not checked | Not checked | S |  | [#129](https://github.com/ShareX/ShareX-Rust/issues/129) | Presentation/About | Pixel-compared on Windows at 100%: layout within 1px, text antialiasing differs. Single window, Esc closes, links open in the browser. The update status shows once AS-11 adds the update check (hidden until then, as in ShareX with update checks off); the Clicker is dropped with SW-05 |
| SW-02 | Debug log window | Done | Not checked | Not checked | S |  | [#130](https://github.com/ShareX/ShareX-Rust/issues/130) | Presentation/DebugLog | Compared with ShareX at 834x561, 100% scaling, with and without the upload prompt: toolbar buttons, log panel, text inset and 14px line spacing, prompt panel, text and buttons match; the startup path line is 1px lower than the reference. `sharex_core::debug_log` keeps every log line of the run (`yyyy-MM-dd HH:mm:ss.fff - message`; warnings and errors start with their level) and appends it to `Logs/ShareX-Log-yyyy-MM.txt` (none with `-sandbox`). The window updates live, keeps a selection, follows the end when the caret is there, opens a web address on double click, and asks before Upload log. Loaded assemblies lists the executable: the crates are built into it |
| SW-03 | Display diagnostics | Not started | Not started | Not started | S | sharex-session | [#131](https://github.com/ShareX/ShareX-Rust/issues/131) | Presentation/DisplayDiagnostics | Can show `sharex --diagnose` output on Linux |
| SW-04 | Start screen and icon pack prompt (first run) | Not started | Not started | Not started | S |  | [#132](https://github.com/ShareX/ShareX-Rust/issues/132) | Presentation/StartScreen, IconPackPrompt |  |
| SW-05 | Easter eggs | Not planned | Not planned | Not planned | S |  | [#133](https://github.com/ShareX/ShareX-Rust/issues/133) | EasterEggs | Dropped by Jaex (23 Nov 2026) |
| SW-06 | Donate, Follow ShareX and Discord links | Done | Not checked | Not checked |  |  |  | Presentation/MainWindow | In the navigation panel |

### Localization, themes and settings files

| ID | Task | Windows | Linux | macOS | Size | Needs | Issue | Legacy | Notes |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| LO-01 | All eleven RESX catalogs compiled in, language setting applies to every ported window | Done | Not checked | Not checked |  |  |  | Localization |  |
| TH-01 | Dark and light themes, Modern and Legacy icon packs, switch from the title bar and Application settings | Done | Not checked | Not checked |  |  |  | ShareX.Avalonia/Theming | Inter (Regular and Bold, as `Avalonia.Fonts.Inter` names them) is bundled for text that is not a `TextBlock`: text boxes and the string content of buttons, check boxes and menu items. Watermarks stay in the TextBlock font. Avalonia draws SemiBold Inter with simulated bold on Regular widths; the port draws Regular, so those labels are slightly lighter |
| SC-01 | `ApplicationConfig.json`, `HotkeysConfig.json`, `UploadersConfig.json`, `ImageEditorOptions` read and written compatibly | Done | Not checked | Not checked |  |  |  | SettingManager.cs | A real ShareX config round-trips unchanged |
| SC-02 | Migrate ShareX settings to destination instances and routes, with a report | Not started | Not started | Not started | M | UP-30 | [#134](https://github.com/ShareX/ShareX-Rust/issues/134) |  | R008 §3.7 |

