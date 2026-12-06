//! The macOS menu bar's Edit menu (#1521): Undo, Redo, Cut, Copy, Paste and Select All, for the focused text box.
//!
//! AppKit gives Cmd+Z, Cmd+X, Cmd+C, Cmd+V and Cmd+A to the Edit menu's items, and the system's own panels (a save or
//! open panel's name and search fields) get them nowhere else, so without the menu those keys did nothing there. ShareX's
//! text boxes have the keys bound already; the menu sends them the same actions:
//!
//! - Cut, Copy, Paste and Select All are AppKit's `cut:`, `copy:`, `paste:` and `selectAll:` (GPUI's `OsAction`), sent
//!   down the key window's responder chain: a panel's text field takes them, and in a ShareX window they reach GPUI,
//!   which runs GPUI Kit's input action of the same name on the focused box. Cut, Paste and Select All are greyed out
//!   without a box to take them; Copy stays enabled, as GPUI Kit's `Root` handles it in every window.
//! - Undo and Redo are the reference's undo steps ([`crate::text_undo`]); with a system panel as the key window they
//!   become AppKit's `undo:` and `redo:` for its field instead (`native::undo_in_system_panel`). They stay enabled (their
//!   listeners are global) and do nothing unless a ShareX text box in the key window has the focus.
//!
//! Elsewhere nothing is set: Windows and Linux have no application menu bar, and the C# app has no Edit menu.
//! The application menu before it stays empty, as it was without a menu (Avalonia's has About, Services, Hide and Quit).

use gpui::component::input::{Copy, Cut, Paste, SelectAll};
use gpui::{App, Menu, MenuItem, OsAction};
use sharex_l10n::{main, photo_editor, tr};

use crate::text_undo::{Redo, Undo};

/// Sets the menu bar, in the current language; call it again after the language changes. Nothing where the platform
/// has no application menu bar.
pub fn set(cx: &mut App) {
    if !crate::sys::native::HAS_APP_MENU_BAR {
        return;
    }
    cx.set_menus(menus());
}

fn menus() -> Vec<Menu> {
    vec![
        // The application menu: AppKit titles the first menu with the app's name.
        Menu::new("ShareX"),
        Menu::new(tr(main::MainMenuBuilder_EditTools)).items([
            MenuItem::os_action(tr(photo_editor::EditorCommands_Undo), Undo, OsAction::Undo),
            MenuItem::os_action(tr(photo_editor::EditorCommands_Redo), Redo, OsAction::Redo),
            MenuItem::separator(),
            MenuItem::os_action(tr(photo_editor::EditorCommands_Cut), Cut, OsAction::Cut),
            MenuItem::os_action(tr(photo_editor::EditorCommands_Copy), Copy, OsAction::Copy),
            MenuItem::os_action(tr(photo_editor::EditorCommands_Paste), Paste, OsAction::Paste),
            MenuItem::os_action(tr(photo_editor::EditorCommands_SelectAll), SelectAll, OsAction::SelectAll),
        ]),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The Edit menu has the standard items in macOS's order, each with the action AppKit sends a system panel.
    #[test]
    fn the_edit_menu_has_the_standard_items() {
        let menus = menus();
        assert_eq!(menus.len(), 2);
        assert!(menus[0].items.is_empty());
        assert_eq!(menus[1].name.as_ref(), "Edit");
        let items: Vec<(String, Option<OsAction>)> = menus[1]
            .items
            .iter()
            .map(|item| match item {
                MenuItem::Action { name, os_action, .. } => (name.to_string(), *os_action),
                MenuItem::Separator => ("-".to_string(), None),
                _ => ("?".to_string(), None),
            })
            .collect();
        let names: Vec<&str> = items.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(names, ["Undo", "Redo", "-", "Cut", "Copy", "Paste", "Select All"]);
        // `OsAction` has no `Debug`, so it is compared without `assert_eq`.
        let actions: Vec<Option<OsAction>> = items.iter().map(|(_, a)| *a).collect();
        let expected = [Some(OsAction::Undo), Some(OsAction::Redo), None, Some(OsAction::Cut), Some(OsAction::Copy), Some(OsAction::Paste), Some(OsAction::SelectAll)];
        assert!(actions == expected, "an Edit menu item sends the wrong action");
    }
}
