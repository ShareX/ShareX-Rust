//! The Pixel editor window, ported from `legacy/ShareX.PixelEditor/UI` and `Integration` (PE-05, #125): the window
//! with its menus, the start screen, documents and the canvas with rulers, the toolbar and tool options bar, the
//! command registry and command palette, the dock and its panels, the timeline, the dialogs, recovery and settings. It
//! draws the `sharex-pixel-editor` core (PE-04) and drives its tools and editor state (`tools`, `editor`, `view`,
//! `settings`). `sharex-app` opens it from the Tools menu and the Pixel editor hotkey and supplies the ShareX services.
//!
//! The parts land one pull request at a time; so far there are the window-free parts of the shell: which areas show
//! ([`layout`]) and what the start screen offers ([`start`]).

pub mod layout;
pub mod settings_file;
pub mod start;
