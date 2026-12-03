# Prototype patches for `ShareX/gpui-pre-linux` (#436)

Text dropped on the main window and the Actions toolbar on X11 and Wayland needs GPUI's Linux platform to hand over
drags that carry no files. These commits go on the fork's `sharex` branch, on top of `4a9e3cc` (the rev pinned in the
root `Cargo.toml`):

    git -C <gpui-pre-linux checkout> am <this folder>/*.patch

Until they are there and the pin is moved, the ShareX side is behind `sharex-ui`'s `linux-text-drop` feature. To try
it, point the root `Cargo.toml` patch at a local checkout with these commits (`gpui-pre-linux = { path = "..." }`, not
committed) and build with `--features sharex-ui/linux-text-drop`.

This folder goes once the patches are on the fork.
