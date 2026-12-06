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
/// marked delete, which sends Backspace, as a Mac keyboard has Forward Delete only with fn.
pub fn delete_key(key: &str) -> bool {
    delete_key_on(key, crate::sys::BACKSPACE_IS_DELETE)
}

fn delete_key_on(key: &str, macos: bool) -> bool {
    key == "delete" || (macos && key == "backspace")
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
        assert!(delete_key_on("delete", false) && delete_key_on("delete", true));
        assert!(delete_key_on("backspace", true));
        assert!(!delete_key_on("backspace", false));
        assert!(!delete_key_on("d", true));
    }
}
