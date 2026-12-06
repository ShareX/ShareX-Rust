//! Modifier keys the way ShareX's Ctrl uses read on each platform.

use gpui::Modifiers;

/// Whether a key press, click or wheel turn counts as one with Ctrl held, as ShareX's `KeyModifiers.Control` checks
/// do: Ctrl itself, or Cmd on macOS, where Cmd is the shortcut key and Control with a click is the right click.
pub fn ctrl_held(m: &Modifiers) -> bool {
    ctrl_held_on(m, crate::sys::CMD_IS_CTRL)
}

fn ctrl_held_on(m: &Modifiers, macos: bool) -> bool {
    m.control || (macos && m.platform)
}

/// Whether `key` (a GPUI key name) is the Delete key a list's `Keys.Delete` checks: Delete itself, or on macOS the key
/// marked delete, which sends Backspace, as a Mac keyboard has Forward Delete only with fn. Backspace counts only on its
/// own or with Shift (`m`): Cmd+Backspace is the Mac's Move to Trash, and Alt+Backspace deletes a word.
pub fn delete_key(key: &str, m: &Modifiers) -> bool {
    delete_key_on(key, m, crate::sys::BACKSPACE_IS_DELETE)
}

fn delete_key_on(key: &str, m: &Modifiers, macos: bool) -> bool {
    key == "delete" || (macos && key == "backspace" && !m.platform && !m.alt)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cmd_counts_as_ctrl_on_macos_only() {
        let ctrl = Modifiers { control: true, ..Default::default() };
        let cmd = Modifiers { platform: true, ..Default::default() };
        let shift = Modifiers { shift: true, ..Default::default() };
        assert!(ctrl_held_on(&ctrl, false) && ctrl_held_on(&ctrl, true));
        assert!(ctrl_held_on(&cmd, true));
        assert!(!ctrl_held_on(&cmd, false));
        assert!(!ctrl_held_on(&shift, true));
    }

    #[test]
    fn the_mac_delete_key_counts_as_delete_on_macos_only() {
        let none = Modifiers::default();
        assert!(delete_key_on("delete", &none, false) && delete_key_on("delete", &none, true));
        assert!(delete_key_on("backspace", &none, true));
        assert!(!delete_key_on("backspace", &none, false));
        assert!(!delete_key_on("d", &none, true));
    }

    /// Shift+Backspace deletes the files too, as Shift+Delete does; Cmd+Backspace (Move to Trash) and Alt+Backspace
    /// are left alone.
    #[test]
    fn backspace_deletes_only_on_its_own_or_with_shift() {
        let shift = Modifiers { shift: true, ..Default::default() };
        let cmd = Modifiers { platform: true, ..Default::default() };
        let alt = Modifiers { alt: true, ..Default::default() };
        assert!(delete_key_on("backspace", &shift, true));
        assert!(!delete_key_on("backspace", &cmd, true));
        assert!(!delete_key_on("backspace", &alt, true));
    }
}
