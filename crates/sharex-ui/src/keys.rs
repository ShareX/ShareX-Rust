//! Modifier keys the way ShareX's Ctrl uses read on each platform.

use gpui::Modifiers;

/// Whether a key press, click or wheel turn counts as one with Ctrl held, as ShareX's `KeyModifiers.Control` checks
/// do: Ctrl itself, or Cmd on macOS, where Cmd is the shortcut key and Control with a click is the right click.
pub fn ctrl_held(m: &Modifiers) -> bool {
    ctrl_held_on(m, cfg!(target_os = "macos"))
}

fn ctrl_held_on(m: &Modifiers, macos: bool) -> bool {
    m.control || (macos && m.platform)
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
}
