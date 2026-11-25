# Parity report

Reference: the C# app's Integration page; port: the Rust app's, both at 950x720 and 100% scaling, dark theme, nothing turned on. The C# card has "Run ShareX when Windows starts" first (#28) and the Chrome and Firefox cards (#30), so `rows` compares the four rows of this PR, cropped at the same place in each window. Threshold 8.

3 screens: 0 identical, 3 differ, 0 missing.

| Screen | Result | Pixels differing | Areas | Notes |
|---|---|---:|---:|---|
| `nav` | differs | 3.476% | 21 |  |
| `page-top` | differs | 1.830% | 9 |  |
| `rows` | differs | 10.087% | 4 |  |

## `nav`

Reference (blue) | port (green) | difference (magenta, boxed; orange edge: rows that only moved)

![nav](nav/compare.png)


## `page-top`

Reference (blue) | port (green) | difference (magenta, boxed; orange edge: rows that only moved)

![page-top](page-top/compare.png)

Largest areas, zoomed:

![page-top](page-top/focus-1.png)


## `rows`

Reference (blue) | port (green) | difference (magenta, boxed; orange edge: rows that only moved)

![rows](rows/compare.png)


## Full pages

C# (the start-with-system row is #28, the browser cards #30):

![csharp](extra/csharp-integration.png)

Rust, nothing turned on:

![rust](extra/rust-integration.png)

Rust, after turning on Upload, Image editor and Send to, closing and reopening the window (states read back from the registry and the shortcut):

![rust checked](extra/rust-integration-checked.png)

## Explorer context menu

The classic shell context menu (Show more options) of a PNG, built by the shell's own `IContextMenu` while the Rust app's entries were on. Cropped to the two ShareX rows; both carry the Rust executable's icon:

![explorer](extra/explorer-menu.png)
