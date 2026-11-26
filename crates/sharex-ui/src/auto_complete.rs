//! The suggestions of Avalonia 12.1.6's `AutoCompleteBox`, as ShareX's History search box uses it (`FilterMode`
//! `ContainsOrdinal`, the default `MinimumPrefixLength` 1, no text completion).
//!
//! Typing shows the items that contain the typed text, ignoring case, or hides the list when none do. The text box
//! keeps the keys it types or moves with; the box takes:
//! - Closed: Down or F4 shows the suggestions for the text in the box, if there are any.
//! - Open: Down and Up select the next or previous suggestion and put it in the box, going through "none" (the
//!   typed text back) between the last and the first. Enter closes the list with the text as it is, Esc puts the
//!   typed text back and closes it, F4 closes it.
//!
//! The list closes when the box loses the keyboard (`OnLostFocus`), and on a press outside it, which goes no further
//! (the Fluent template's popup is `IsLightDismissEnabled`).

use crate::combo::{simple_upper, Mods};

/// The suggestions for `text` (`AutoCompleteSearch.ContainsOrdinal`, `StringComparison.OrdinalIgnoreCase`): every
/// item containing it, in order. None for an empty text.
pub fn suggestions<'a>(items: &'a [String], text: &str) -> Vec<&'a String> {
    if text.is_empty() {
        return Vec::new();
    }
    let term: Vec<char> = text.chars().map(simple_upper).collect();
    items.iter().filter(|item| contains_ignore_case(item, &term)).collect()
}

fn contains_ignore_case(text: &str, term: &[char]) -> bool {
    let chars: Vec<char> = text.chars().map(simple_upper).collect();
    term.is_empty() || chars.windows(term.len()).any(|w| w == term)
}

/// What a key in the box does to its suggestions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SuggestKey {
    /// Show the suggestions for the box's text (and take it as the typed text).
    Open,
    /// Close the list, keeping the text.
    Close,
    /// Select this suggestion, or none, and put its text (or the typed text) in the box.
    Select(Option<usize>),
    /// Close the list with the text as it is (Enter).
    Commit,
    /// Put the typed text back and close the list (Esc).
    Cancel,
}

/// What `key` does with `count` suggestions, `selected` being the selected one while open
/// (`AutoCompleteBox.OnKeyDown` and `SelectingItemsControlSelectionAdapter.HandleKeyDown`). `None` leaves the key to
/// the text box.
pub fn key(key: &str, mods: Mods, open: bool, selected: Option<usize>, count: usize) -> Option<SuggestKey> {
    if open {
        let selected = selected.filter(|&i| i < count);
        return match key {
            "enter" => Some(SuggestKey::Commit),
            // `SelectedIndexDecrement`: from none to the last, and from the first to none.
            "up" => Some(SuggestKey::Select(match selected {
                Some(0) => None,
                Some(i) => Some(i - 1),
                None => count.checked_sub(1),
            })),
            // `SelectedIndexIncrement`, which leaves Alt+Down alone: from the last to none.
            "down" if !mods.alt => Some(SuggestKey::Select(Some(selected.map_or(0, |i| i + 1)).filter(|&i| i < count))),
            "escape" => Some(SuggestKey::Cancel),
            "f4" if !mods.alt => Some(SuggestKey::Close),
            _ => None,
        };
    }
    match key {
        // The text box keeps Shift+Down, which selects to the end of its text.
        "down" if !mods.shift => Some(SuggestKey::Open),
        // Alt+F4 is the window's.
        "f4" if !mods.alt => Some(SuggestKey::Open),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NONE: Mods = Mods { alt: false, shift: false };
    const ALT: Mods = Mods { alt: true, shift: false };
    const SHIFT: Mods = Mods { alt: false, shift: true };

    #[test]
    fn suggestions_contain_the_text_ignoring_case() {
        let items: Vec<String> = ["chrome.exe", "ShareX.exe", "explorer.exe", "Code.exe"].map(String::from).to_vec();
        assert_eq!(suggestions(&items, "ex"), [&items[0], &items[1], &items[2], &items[3]]);
        assert_eq!(suggestions(&items, "SHAREX"), [&items[1]]);
        assert_eq!(suggestions(&items, "code"), [&items[3]]);
        // The item the text equals is a suggestion too.
        assert_eq!(suggestions(&items, "chrome.exe"), [&items[0]]);
        assert!(suggestions(&items, "").is_empty());
        assert!(suggestions(&items, "zip").is_empty());
    }

    #[test]
    fn down_or_f4_opens_a_closed_list() {
        assert_eq!(key("down", NONE, false, None, 3), Some(SuggestKey::Open));
        assert_eq!(key("down", ALT, false, None, 3), Some(SuggestKey::Open));
        assert_eq!(key("f4", NONE, false, None, 3), Some(SuggestKey::Open));
        for k in ["up", "enter", "escape", "space", "home"] {
            assert_eq!(key(k, NONE, false, None, 3), None, "{k}");
        }
        assert_eq!(key("down", SHIFT, false, None, 3), None);
    }

    #[test]
    fn arrows_go_through_the_suggestions_and_none() {
        assert_eq!(key("down", NONE, true, None, 3), Some(SuggestKey::Select(Some(0))));
        assert_eq!(key("down", NONE, true, Some(1), 3), Some(SuggestKey::Select(Some(2))));
        assert_eq!(key("down", NONE, true, Some(2), 3), Some(SuggestKey::Select(None)));
        assert_eq!(key("up", NONE, true, None, 3), Some(SuggestKey::Select(Some(2))));
        assert_eq!(key("up", NONE, true, Some(1), 3), Some(SuggestKey::Select(Some(0))));
        assert_eq!(key("up", NONE, true, Some(0), 3), Some(SuggestKey::Select(None)));
        assert_eq!(key("up", ALT, true, Some(1), 3), Some(SuggestKey::Select(Some(0))));
        assert_eq!(key("down", ALT, true, Some(1), 3), None);
        assert_eq!(key("down", NONE, true, None, 0), Some(SuggestKey::Select(None)));
        assert_eq!(key("up", NONE, true, None, 0), Some(SuggestKey::Select(None)));
        // A selection past suggestions that have since shrunk counts as none.
        assert_eq!(key("up", NONE, true, Some(7), 3), Some(SuggestKey::Select(Some(2))));
        assert_eq!(key("f4", ALT, true, Some(1), 3), None);
        assert_eq!(key("f4", ALT, false, None, 3), None);
    }

    #[test]
    fn enter_commits_escape_cancels_and_f4_closes() {
        assert_eq!(key("enter", NONE, true, Some(1), 3), Some(SuggestKey::Commit));
        assert_eq!(key("escape", NONE, true, Some(1), 3), Some(SuggestKey::Cancel));
        assert_eq!(key("f4", NONE, true, Some(1), 3), Some(SuggestKey::Close));
        for k in ["home", "end", "pageup", "space", "left"] {
            assert_eq!(key(k, NONE, true, Some(1), 3), None, "{k}");
        }
    }
}
