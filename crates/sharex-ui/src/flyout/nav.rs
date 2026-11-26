//! Keyboard navigation of a cascading menu, as Avalonia 12.1.6's `DefaultMenuInteractionHandler` does it for a
//! `ContextMenu` (checked on the C# app's navigation flyouts and task menus, #443):
//!
//! - A menu opens with nothing highlighted and the keyboard focus on the menu itself. The first Down, Right or Page
//!   Down highlights the first item; Up, Left or Page Up the last one.
//! - Up and Down move the highlight and wrap around; Home and End go to the first and last item. Separators and
//!   disabled items are skipped (`ItemsControl.GetNextControl` takes only focusable, enabled rows).
//! - With an item highlighted, Page Up and Page Down scroll the menu by a page (its `ScrollViewer` takes them) and the
//!   highlight stays.
//! - Right or Enter on a submenu item opens the submenu and highlights its first item. Left in a submenu closes it and
//!   goes back to its item. A key a submenu does not answer goes on to its parent item, so Right on a plain item of a
//!   submenu highlights that submenu's first item again.
//! - Enter on a plain item runs it; Escape closes one level, and on the top level the whole menu.
//! - Tab moves the focus to the next item with the focus adorner (`KeyboardNavigationHandler`): within a submenu it
//!   wraps; on the top level it goes from the last item to the menu itself (the item stays highlighted) and then to
//!   the first.
//! - The pointer and the keyboard share one highlight: pointing at an item highlights and focuses it, so the keys go
//!   on from there; leaving a plain item clears its highlight but not the focus.
//!
//! The menu's levels are numbered from 0 (the menu itself); a level's rows are given by a function of the path to
//! it, the rows whose submenus are open on the way.

/// A row of a menu as the keyboard sees it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Row {
    Separator,
    Item { enabled: bool, submenu: bool },
}

impl Row {
    fn focusable(self) -> bool {
        matches!(self, Row::Item { enabled: true, .. })
    }

    fn submenu(self) -> bool {
        matches!(self, Row::Item { submenu: true, .. })
    }
}

/// The keys an open menu answers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Key {
    Up,
    Down,
    Left,
    Right,
    Home,
    End,
    PageUp,
    PageDown,
    Enter,
    Escape,
    Tab,
    BackTab,
}

impl Key {
    /// The key of a GPUI key name, or none for a key the menu only keeps from the window.
    pub(crate) fn from_name(key: &str, shift: bool) -> Option<Key> {
        Some(match key {
            "up" => Key::Up,
            "down" => Key::Down,
            "left" => Key::Left,
            "right" => Key::Right,
            "home" => Key::Home,
            "end" => Key::End,
            "pageup" => Key::PageUp,
            "pagedown" => Key::PageDown,
            "enter" => Key::Enter,
            "escape" => Key::Escape,
            "tab" if shift => Key::BackTab,
            "tab" => Key::Tab,
            _ => return None,
        })
    }
}

/// What a menu with the keyboard focus does with a key press.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Press {
    /// The key goes on to the window.
    Pass,
    /// The menu keeps the key from the window, and answers it when it is one of its keys.
    Keep(Option<Key>),
}

/// What a focused menu does with `key` (a GPUI key name) pressed with these modifiers. A key with Alt held goes on to
/// the window, which keeps the system's Alt shortcuts (Alt+F4) and the window's access keys working while a menu is
/// open. Escape is the exception: Avalonia's `DefaultMenuInteractionHandler.KeyDown` doesn't look at the modifiers,
/// so the C# menu closes on Alt+Escape whenever the key reaches it (checked on Windows with a posted
/// `WM_SYSKEYDOWN`, #558). Every other key stays with the menu, as a key in the C# menu's popup never reaches the
/// window.
pub(crate) fn press(key: &str, alt: bool, shift: bool) -> Press {
    if alt && key != "escape" {
        return Press::Pass;
    }
    Press::Keep(Key::from_name(key, shift))
}

/// `NavigationDirection`, the directions `MoveSelection` takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Dir {
    First,
    Last,
    Up,
    Down,
    Left,
    Right,
    PageUp,
    PageDown,
}

/// What the menu has to do after a key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Outcome {
    /// Nothing changed.
    Ignored,
    /// The highlight, the focus or the open submenus changed.
    Moved,
    /// Run the item `index` of level `depth`, as a click on it does.
    Activate { depth: usize, index: usize },
    /// Scroll level `depth` by a page.
    Page { depth: usize, up: bool },
    /// Close the whole menu.
    Close,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Level {
    /// The highlighted row (`SelectedIndex`).
    selected: Option<usize>,
    /// The row the next move starts from when the focus is not in this level (`Selection.AnchorIndex`).
    anchor: Option<usize>,
    /// The row whose submenu is open; the next level is that submenu.
    open: Option<usize>,
}

/// The highlight, focus and open submenus of a menu.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Nav {
    /// The open levels, the menu itself first.
    levels: Vec<Level>,
    /// The focused row: a level and a row of it. None while the menu itself has the focus.
    focus: Option<(usize, usize)>,
    /// The focus came from Tab, so the focused row shows the focus adorner.
    focus_visible: bool,
}

impl Default for Nav {
    fn default() -> Self {
        Self { levels: vec![Level::default()], focus: None, focus_visible: false }
    }
}

type Rows<'a> = &'a dyn Fn(&[usize]) -> Vec<Row>;

impl Nav {
    /// The highlighted row of level `depth`.
    pub(crate) fn selected(&self, depth: usize) -> Option<usize> {
        self.levels.get(depth).and_then(|l| l.selected)
    }

    /// The row of level `depth` whose submenu is open.
    pub(crate) fn open(&self, depth: usize) -> Option<usize> {
        self.levels.get(depth).and_then(|l| l.open)
    }

    /// The row of level `depth` that shows the focus adorner.
    pub(crate) fn adorned(&self, depth: usize) -> Option<usize> {
        self.focus.filter(|&(d, _)| self.focus_visible && d == depth).map(|(_, i)| i)
    }

    /// The focused row, for scrolling it into view.
    pub(crate) fn focus(&self) -> Option<(usize, usize)> {
        self.focus
    }

    /// The rows whose submenus are open on the way to level `depth`.
    pub(crate) fn path(&self, depth: usize) -> Vec<usize> {
        self.levels[..depth.min(self.levels.len())].iter().map(|l| l.open.unwrap_or(0)).collect()
    }

    /// A press on a submenu item opens its submenu without highlighting anything in it (`PointerPressed`). Returns
    /// whether anything changed.
    pub(crate) fn press_submenu(&mut self, depth: usize, index: usize, rows: Rows) -> bool {
        if depth >= self.levels.len() {
            return false;
        }
        let before = self.clone();
        self.open_submenu(depth, index, false, rows);
        *self != before
    }

    /// A screen reader collapsed the submenu item `index` of level `depth`: its submenu closes, if it is open.
    /// Returns whether anything changed.
    pub(crate) fn collapse_submenu(&mut self, depth: usize, index: usize) -> bool {
        if self.levels.get(depth).is_none_or(|l| l.open != Some(index)) {
            return false;
        }
        self.close_from(depth);
        true
    }

    fn select(&mut self, depth: usize, index: usize) {
        let level = &mut self.levels[depth];
        level.selected = Some(index);
        level.anchor = Some(index);
    }

    /// Focuses a row. It becomes the highlighted row of its level (`MenuItem.OnGotFocus`), and the levels below
    /// lose their highlight (`GotFocus` sets the item's own `SelectedItem` to itself, which is none of its rows).
    fn focus_row(&mut self, depth: usize, index: usize, visible: bool) {
        self.focus = Some((depth, index));
        self.focus_visible = visible;
        self.select(depth, index);
        for level in &mut self.levels[depth + 1..] {
            level.selected = None;
        }
    }

    /// Closes the submenu open in level `depth` and the ones below it. A focus that was in them goes to the row
    /// whose submenu it was.
    fn close_from(&mut self, depth: usize) {
        self.levels.truncate(depth + 1);
        let was = self.levels[depth].open.take();
        if self.focus.is_some_and(|(d, _)| d > depth) {
            self.focus = was.map(|w| (depth, w));
            self.focus_visible = false;
        }
    }

    /// `SelectingItemsControl.MoveSelection` in level `depth`, wrapping, from the focused row when it is in that
    /// level and otherwise from the anchor.
    fn move_selection(&mut self, depth: usize, dir: Dir, rows: &[Row]) -> bool {
        let from = match self.focus {
            Some((d, i)) if d == depth => Some(i),
            _ => self.levels[depth].anchor,
        };
        let dir = match (from, dir) {
            (None, Dir::Down | Dir::Right) => Dir::First,
            (None, Dir::Up | Dir::Left) => Dir::Last,
            (_, d) => d,
        };
        match next_control(rows, dir, from, true) {
            Some(index) => {
                self.focus_row(depth, index, false);
                true
            }
            None => false,
        }
    }

    /// `DefaultMenuInteractionHandler.Open`: opens the submenu of a row (closing the one open beside it) and, when
    /// `select_first`, highlights its first row. Opening selects the row, which focuses it if it was not selected.
    fn open_submenu(&mut self, depth: usize, index: usize, select_first: bool, rows: Rows) -> bool {
        if !rows(&self.path(depth)).get(index).is_some_and(|r| r.submenu()) {
            return false;
        }
        if self.levels[depth].open != Some(index) {
            self.close_from(depth);
            self.levels[depth].open = Some(index);
            self.levels.push(Level::default());
            if self.levels[depth].selected != Some(index) {
                self.focus_row(depth, index, false);
            }
        }
        if select_first {
            let child = rows(&self.path(depth + 1));
            self.move_selection(depth + 1, Dir::First, &child);
        }
        true
    }

    /// The pointer entered row `index` of level `depth` (`PointerEntered`): it and the rows on the way to it are
    /// highlighted, each newly highlighted one taking the focus, and its submenu opens, or the submenu open beside it
    /// closes. Returns whether anything changed.
    pub(crate) fn pointer_enter(&mut self, depth: usize, index: usize, rows: Rows) -> bool {
        if depth >= self.levels.len() {
            return false;
        }
        let before = self.clone();
        if self.levels[depth].selected != Some(index) {
            self.focus_row(depth, index, false);
        }
        for d in (0..depth).rev() {
            let Some(open) = self.levels[d].open else { break };
            if self.levels[d].selected != Some(open) {
                self.focus_row(d, open, false);
            }
        }
        let row = rows(&self.path(depth)).get(index).copied().unwrap_or(Row::Separator);
        if row.submenu() {
            self.open_submenu(depth, index, false, rows);
        } else if self.levels[depth].open.is_some() {
            self.close_from(depth);
        }
        *self != before
    }

    /// The pointer left row `index` of level `depth` (`PointerExited`): a plain item loses its highlight, a submenu
    /// item keeps it. The focus stays.
    pub(crate) fn pointer_leave(&mut self, depth: usize, index: usize, rows: Rows) -> bool {
        let submenu = rows(&self.path(depth.min(self.levels.len() - 1))).get(index).is_some_and(|r| r.submenu());
        match self.levels.get_mut(depth) {
            Some(level) if level.selected == Some(index) && !submenu => {
                level.selected = None;
                true
            }
            _ => false,
        }
    }

    /// Focuses row `index` of the menu itself as the menu opens (`item.Focus()` from code): it is highlighted,
    /// without the focus adorner.
    pub(crate) fn focus_initial(&mut self, index: usize) {
        self.focus_row(0, index, false);
    }

    /// A key pressed while the menu has the keyboard focus.
    pub(crate) fn key(&mut self, key: Key, rows: Rows) -> Outcome {
        if matches!(key, Key::Tab | Key::BackTab) {
            return self.tab(key == Key::BackTab, rows);
        }
        match self.focus {
            Some((depth, index)) => self.key_on_row(depth, index, key, rows, false),
            None => self.key_on_menu(key, rows),
        }
    }

    /// A key with the focus on the menu itself (`KeyDown` with no item).
    fn key_on_menu(&mut self, key: Key, rows: Rows) -> Outcome {
        match key {
            Key::Escape => Outcome::Close,
            _ => match direction(key) {
                Some(dir) if self.move_selection(0, dir, &rows(&[])) => Outcome::Moved,
                _ => Outcome::Ignored,
            },
        }
    }

    /// `KeyDown` with the focus on a row. A key the row's level does not answer goes on to the row whose submenu it
    /// is. `changed` carries a change made before the key went on.
    fn key_on_row(&mut self, depth: usize, index: usize, key: Key, rows: Rows, mut changed: bool) -> Outcome {
        let row = rows(&self.path(depth)).get(index).copied().unwrap_or(Row::Separator);
        let handled = match key {
            Key::Left => {
                if self.levels[depth].open == Some(index) && self.levels.get(depth + 1).is_some_and(|l| l.selected.is_none()) {
                    // The submenu opened by the pointer closes, and the key still goes on.
                    self.close_from(depth);
                    changed = true;
                    None
                } else if depth > 0 {
                    self.leave_submenu(depth);
                    Some(Outcome::Moved)
                } else {
                    self.directional(depth, Dir::Left, rows)
                }
            }
            Key::Right if row.submenu() => {
                self.open_submenu(depth, index, true, rows);
                Some(Outcome::Moved)
            }
            Key::Right => self.directional(depth, Dir::Right, rows),
            Key::Enter if row.submenu() => {
                self.open_submenu(depth, index, true, rows);
                Some(Outcome::Moved)
            }
            Key::Enter => Some(Outcome::Activate { depth, index }),
            Key::Escape if depth == 0 => Some(Outcome::Close),
            Key::Escape => {
                self.leave_submenu(depth);
                Some(Outcome::Moved)
            }
            // The level's `ScrollViewer` takes them before the menu does.
            Key::PageUp | Key::PageDown => Some(Outcome::Page { depth, up: key == Key::PageUp }),
            Key::Up => self.directional(depth, Dir::Up, rows),
            Key::Down => self.directional(depth, Dir::Down, rows),
            Key::Home => self.directional(depth, Dir::First, rows),
            Key::End => self.directional(depth, Dir::Last, rows),
            Key::Tab | Key::BackTab => None,
        };
        match handled {
            Some(outcome) => outcome,
            None if depth > 0 => {
                let parent = self.levels[depth - 1].open.unwrap_or(0);
                self.key_on_row(depth - 1, parent, key, rows, changed)
            }
            None if changed => Outcome::Moved,
            None => Outcome::Ignored,
        }
    }

    /// Closes the submenu that level `depth` is and focuses its row.
    fn leave_submenu(&mut self, depth: usize) {
        let parent = self.levels[depth - 1].open.unwrap_or(0);
        self.close_from(depth - 1);
        self.focus_row(depth - 1, parent, false);
    }

    /// Moves the highlight in level `depth` from the focused row. On the top level, a submenu open from the row the
    /// highlight left closes and the newly highlighted row's submenu opens with its first row highlighted.
    fn directional(&mut self, depth: usize, dir: Dir, rows: Rows) -> Option<Outcome> {
        let focused = self.focus;
        if !self.move_selection(depth, dir, &rows(&self.path(depth))) {
            return None;
        }
        if let Some((0, left)) = focused {
            if depth == 0 && self.levels[0].open == Some(left) && self.levels[0].selected != Some(left) {
                self.close_from(0);
                if let Some(now) = self.levels[0].selected {
                    self.open_submenu(0, now, true, rows);
                }
            }
        }
        Some(Outcome::Moved)
    }

    /// Tab and Shift+Tab: the next or previous row with the focus adorner. They wrap within a submenu; on the top
    /// level the menu itself is a stop between the last row and the first.
    fn tab(&mut self, back: bool, rows: Rows) -> Outcome {
        let (depth, from) = match self.focus {
            Some((d, i)) => (d, Some(i)),
            None => (0, None),
        };
        let level = rows(&self.path(depth));
        let focusable = |i: &usize| level[*i].focusable();
        let next = match (back, from) {
            (false, None) => (0..level.len()).find(focusable),
            (false, Some(f)) => (f + 1..level.len()).find(focusable),
            (true, None) => (0..level.len()).rev().find(focusable),
            (true, Some(f)) => (0..f).rev().find(focusable),
        };
        let next = match next {
            Some(n) => Some(n),
            None if depth == 0 => None,
            None if back => (0..level.len()).rev().find(focusable),
            None => (0..level.len()).find(focusable),
        };
        match next {
            Some(n) => {
                self.focus_row(depth, n, true);
                Outcome::Moved
            }
            None if self.focus.is_some() => {
                self.focus = None;
                self.focus_visible = false;
                Outcome::Moved
            }
            None => Outcome::Ignored,
        }
    }
}

fn direction(key: Key) -> Option<Dir> {
    Some(match key {
        Key::Up => Dir::Up,
        Key::Down => Dir::Down,
        Key::Left => Dir::Left,
        Key::Right => Dir::Right,
        Key::Home => Dir::First,
        Key::End => Dir::Last,
        Key::PageUp => Dir::PageUp,
        Key::PageDown => Dir::PageDown,
        _ => return None,
    })
}

/// `StackPanel.GetControlInDirection` for a vertical panel.
fn control_in_direction(len: usize, dir: Dir, from: Option<usize>) -> Option<usize> {
    let at = from.map(|f| f as isize).unwrap_or(-1);
    let index = match dir {
        Dir::First => 0,
        Dir::Last => len as isize - 1,
        Dir::Up if at != -1 => at - 1,
        Dir::Down if at != -1 => at + 1,
        _ => -1,
    };
    (index >= 0 && (index as usize) < len).then_some(index as usize)
}

/// `StackPanel`'s `INavigableContainer.GetControl`: past either end, Up and Page Up wrap to the last row and Down
/// and Page Down to the first.
fn control(len: usize, dir: Dir, from: Option<usize>, wrap: bool) -> Option<usize> {
    control_in_direction(len, dir, from).or_else(|| match dir {
        Dir::Up | Dir::PageUp if wrap => control_in_direction(len, Dir::Last, None),
        Dir::Down | Dir::PageDown if wrap => control_in_direction(len, Dir::First, None),
        _ => None,
    })
}

/// `ItemsControl.GetNextControl`: the next focusable row in `dir`, stepping over the others. First and Last go on
/// downwards and upwards from a row they cannot take.
fn next_control(rows: &[Row], mut dir: Dir, mut from: Option<usize>, wrap: bool) -> Option<usize> {
    let mut at = from;
    // Avalonia loops until it comes back to where it started; a bound keeps a menu with nothing to take from
    // looping forever.
    for _ in 0..rows.len() + 2 {
        let index = control(rows.len(), dir, at, wrap)?;
        if rows[index].focusable() {
            return Some(index);
        }
        at = Some(index);
        if at == from {
            return None;
        }
        match dir {
            Dir::First => {
                dir = Dir::Down;
                from = at;
            }
            Dir::Last => {
                dir = Dir::Up;
                from = at;
            }
            _ => {}
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    const ITEM: Row = Row::Item { enabled: true, submenu: false };
    const SUB: Row = Row::Item { enabled: true, submenu: true };
    const OFF: Row = Row::Item { enabled: false, submenu: false };
    const SEP: Row = Row::Separator;

    #[test]
    fn alt_keys_go_to_the_window_except_alt_escape() {
        // Alt+F4 and Alt with a letter (an access key) are the window's.
        assert_eq!(press("f4", true, false), Press::Pass);
        assert_eq!(press("c", true, false), Press::Pass);
        assert_eq!(press("down", true, false), Press::Pass);
        // Alt+Escape closes the menu, as Escape does; Shift doesn't change that.
        assert_eq!(press("escape", true, false), Press::Keep(Some(Key::Escape)));
        assert_eq!(press("escape", true, true), Press::Keep(Some(Key::Escape)));
        assert_eq!(press("escape", false, false), Press::Keep(Some(Key::Escape)));
        // Without Alt the menu keeps every key, and answers its own.
        assert_eq!(press("down", false, false), Press::Keep(Some(Key::Down)));
        assert_eq!(press("tab", false, true), Press::Keep(Some(Key::BackTab)));
        assert_eq!(press("c", false, false), Press::Keep(None));
    }

    /// The Capture flyout's shape: Fullscreen, Window >, Monitor >, three items, a separator, Show cursor and
    /// Screenshot delay >. Every submenu has three items.
    fn capture(path: &[usize]) -> Vec<Row> {
        match path {
            [] => vec![ITEM, SUB, SUB, ITEM, ITEM, ITEM, SEP, ITEM, SUB],
            [_] => vec![ITEM, ITEM, ITEM],
            _ => vec![],
        }
    }

    fn keys(nav: &mut Nav, rows: Rows, keys: &[Key]) -> Outcome {
        keys.iter().fold(Outcome::Ignored, |_, k| nav.key(*k, rows))
    }

    /// The highlighted row of every open level.
    fn shown(nav: &Nav) -> Vec<Option<usize>> {
        (0..nav.levels.len()).map(|d| nav.selected(d)).collect()
    }

    use Key::*;

    #[test]
    fn a_screen_reader_expands_and_collapses_a_submenu() {
        let mut nav = Nav::default();
        // Expand is a press: the submenu opens with nothing highlighted in it.
        assert!(nav.press_submenu(0, 2, &capture));
        assert_eq!(nav.open(0), Some(2));
        // Collapsing another row, or one that is not open, changes nothing.
        assert!(!nav.collapse_submenu(0, 1));
        assert!(!nav.collapse_submenu(1, 0));
        assert!(nav.collapse_submenu(0, 2));
        assert_eq!(nav.open(0), None);
        assert!(!nav.collapse_submenu(0, 2));
    }

    #[test]
    fn a_menu_opens_with_nothing_highlighted() {
        let nav = Nav::default();
        assert_eq!(shown(&nav), vec![None]);
        assert_eq!(nav.focus(), None);
    }

    #[test]
    fn a_menu_can_open_with_an_item_focused() {
        // The Quick task menu: Continue, a separator, two presets.
        let quick = |path: &[usize]| if path.is_empty() { vec![ITEM, SEP, ITEM, ITEM] } else { vec![] };
        let mut nav = Nav::default();
        nav.focus_initial(0);
        assert_eq!((shown(&nav), nav.focus(), nav.adorned(0)), (vec![Some(0)], Some((0, 0)), None));
        assert_eq!(nav.clone().key(Enter, &quick), Outcome::Activate { depth: 0, index: 0 });
        assert_eq!(nav.clone().key(Escape, &quick), Outcome::Close);
        nav.key(Down, &quick);
        assert_eq!(shown(&nav), vec![Some(2)]);
    }

    #[test]
    fn the_first_key_picks_an_end() {
        for (key, row) in [(Down, 0), (Right, 0), (PageDown, 0), (Home, 0), (Up, 8), (Left, 8), (PageUp, 8), (End, 8)] {
            let mut nav = Nav::default();
            assert_eq!(nav.key(key, &capture), Outcome::Moved, "{key:?}");
            assert_eq!(shown(&nav), vec![Some(row)], "{key:?}");
        }
    }

    #[test]
    fn up_and_down_wrap_and_skip_separators() {
        let mut nav = Nav::default();
        keys(&mut nav, &capture, &[Down, Up]);
        assert_eq!(shown(&nav), vec![Some(8)]);
        nav.key(Down, &capture);
        assert_eq!(shown(&nav), vec![Some(0)]);
        keys(&mut nav, &capture, &[End, Up, Up]);
        // Past the separator at 6.
        assert_eq!(shown(&nav), vec![Some(5)]);
        nav.key(Down, &capture);
        assert_eq!(shown(&nav), vec![Some(7)]);
    }

    #[test]
    fn disabled_items_are_skipped_by_every_move() {
        let rows = |_: &[usize]| vec![OFF, ITEM, OFF, SEP, ITEM, OFF];
        let mut nav = Nav::default();
        nav.key(Down, &rows);
        assert_eq!(shown(&nav), vec![Some(1)]);
        nav.key(Down, &rows);
        assert_eq!(shown(&nav), vec![Some(4)]);
        nav.key(Down, &rows);
        assert_eq!(shown(&nav), vec![Some(1)]);
        nav.key(End, &rows);
        assert_eq!(shown(&nav), vec![Some(4)]);
        nav.key(Home, &rows);
        assert_eq!(shown(&nav), vec![Some(1)]);
        let mut nav = Nav::default();
        nav.key(Up, &rows);
        assert_eq!(shown(&nav), vec![Some(4)]);
    }

    #[test]
    fn a_menu_with_nothing_to_take_ignores_the_keys() {
        let rows = |_: &[usize]| vec![OFF, SEP, OFF];
        for key in [Down, Up, Home, End, PageDown, PageUp, Tab, BackTab, Enter, Right, Left] {
            let mut nav = Nav::default();
            assert_eq!(nav.key(key, &rows), Outcome::Ignored, "{key:?}");
            assert_eq!(shown(&nav), vec![None]);
        }
        assert_eq!(Nav::default().key(Escape, &rows), Outcome::Close);
    }

    #[test]
    fn page_keys_scroll_once_an_item_is_highlighted() {
        let mut nav = Nav::default();
        keys(&mut nav, &capture, &[Down, Down]);
        assert_eq!(nav.key(PageDown, &capture), Outcome::Page { depth: 0, up: false });
        assert_eq!(nav.key(PageUp, &capture), Outcome::Page { depth: 0, up: true });
        assert_eq!(shown(&nav), vec![Some(1)]);
    }

    #[test]
    fn right_and_enter_open_a_submenu_at_its_first_item() {
        for key in [Right, Enter] {
            let mut nav = Nav::default();
            keys(&mut nav, &capture, &[Up]);
            assert_eq!(nav.key(key, &capture), Outcome::Moved);
            assert_eq!(nav.open(0), Some(8));
            assert_eq!(shown(&nav), vec![Some(8), Some(0)]);
            assert_eq!(nav.focus(), Some((1, 0)));
        }
    }

    #[test]
    fn left_closes_the_submenu_and_goes_back_to_its_item() {
        let mut nav = Nav::default();
        keys(&mut nav, &capture, &[Up, Right, Down, Left]);
        assert_eq!(nav.open(0), None);
        assert_eq!(shown(&nav), vec![Some(8)]);
        assert_eq!(nav.focus(), Some((0, 8)));
        // Left on the top level does nothing.
        assert_eq!(nav.key(Left, &capture), Outcome::Ignored);
        assert_eq!(shown(&nav), vec![Some(8)]);
    }

    #[test]
    fn right_on_a_plain_item_does_nothing_on_the_top_level_and_restarts_a_submenu() {
        let mut nav = Nav::default();
        nav.key(Down, &capture);
        assert_eq!(nav.key(Right, &capture), Outcome::Ignored);
        keys(&mut nav, &capture, &[Up, Right, Down, Down]);
        assert_eq!(shown(&nav), vec![Some(8), Some(2)]);
        // The submenu does not take Right, so its item does: it opens (already open) and highlights the first row.
        assert_eq!(nav.key(Right, &capture), Outcome::Moved);
        assert_eq!(shown(&nav), vec![Some(8), Some(0)]);
    }

    #[test]
    fn keys_move_within_the_submenu_that_has_the_focus() {
        let mut nav = Nav::default();
        keys(&mut nav, &capture, &[Up, Right, Up]);
        assert_eq!(shown(&nav), vec![Some(8), Some(2)]);
        keys(&mut nav, &capture, &[Down]);
        assert_eq!(shown(&nav), vec![Some(8), Some(0)]);
        keys(&mut nav, &capture, &[End]);
        assert_eq!(shown(&nav), vec![Some(8), Some(2)]);
        assert_eq!(nav.key(PageDown, &capture), Outcome::Page { depth: 1, up: false });
    }

    #[test]
    fn escape_closes_one_level_at_a_time() {
        let mut nav = Nav::default();
        keys(&mut nav, &capture, &[Up, Right]);
        assert_eq!(nav.key(Escape, &capture), Outcome::Moved);
        assert_eq!(nav.open(0), None);
        assert_eq!(shown(&nav), vec![Some(8)]);
        assert_eq!(nav.key(Escape, &capture), Outcome::Close);
    }

    #[test]
    fn enter_runs_a_plain_item_and_nothing_without_a_highlight() {
        let mut nav = Nav::default();
        assert_eq!(nav.key(Enter, &capture), Outcome::Ignored);
        keys(&mut nav, &capture, &[Down]);
        assert_eq!(nav.key(Enter, &capture), Outcome::Activate { depth: 0, index: 0 });
        keys(&mut nav, &capture, &[Up, Right, Down]);
        assert_eq!(nav.key(Enter, &capture), Outcome::Activate { depth: 1, index: 1 });
    }

    #[test]
    fn tab_wraps_in_a_submenu_and_stops_on_the_menu_at_the_top_level() {
        let mut nav = Nav::default();
        nav.key(Tab, &capture);
        assert_eq!((shown(&nav), nav.adorned(0)), (vec![Some(0)], Some(0)));
        // Arrow keys move without the adorner.
        nav.key(Down, &capture);
        assert_eq!((shown(&nav), nav.adorned(0)), (vec![Some(1)], None));
        // From the last row the focus goes to the menu, and the last row stays highlighted.
        keys(&mut nav, &capture, &[End, Tab]);
        assert_eq!((shown(&nav), nav.focus(), nav.adorned(0)), (vec![Some(8)], None, None));
        assert_eq!(nav.key(Enter, &capture), Outcome::Ignored);
        nav.key(Tab, &capture);
        assert_eq!((shown(&nav), nav.adorned(0)), (vec![Some(0)], Some(0)));
        // Down from the menu goes on from the last highlight.
        let mut nav = Nav::default();
        keys(&mut nav, &capture, &[End, Tab, Down]);
        assert_eq!(shown(&nav), vec![Some(0)]);
        // In a submenu Tab wraps around.
        let mut nav = Nav::default();
        keys(&mut nav, &capture, &[Up, Right, Tab, Tab, Tab]);
        assert_eq!((shown(&nav), nav.adorned(1)), (vec![Some(8), Some(0)], Some(0)));
        keys(&mut nav, &capture, &[BackTab]);
        assert_eq!((shown(&nav), nav.adorned(1)), (vec![Some(8), Some(2)], Some(2)));
    }

    #[test]
    fn the_pointer_and_the_keys_share_the_highlight() {
        let mut nav = Nav::default();
        assert!(nav.pointer_enter(0, 4, &capture));
        assert_eq!((shown(&nav), nav.focus()), (vec![Some(4)], Some((0, 4))));
        nav.key(Down, &capture);
        assert_eq!(shown(&nav), vec![Some(5)]);
        // The pointer leaving the item it no longer highlights changes nothing.
        assert!(!nav.pointer_leave(0, 4, &capture));
        // Leaving a highlighted plain item clears the highlight; the keys go on from it.
        nav.pointer_enter(0, 3, &capture);
        assert!(nav.pointer_leave(0, 3, &capture));
        assert_eq!((shown(&nav), nav.focus()), (vec![None], Some((0, 3))));
        nav.key(Down, &capture);
        assert_eq!(shown(&nav), vec![Some(4)]);
        // Entering the highlighted item again changes nothing.
        assert!(!nav.pointer_enter(0, 4, &capture));
    }

    #[test]
    fn pointing_opens_and_closes_submenus_without_a_highlight_in_them() {
        let mut nav = Nav::default();
        nav.pointer_enter(0, 2, &capture);
        assert_eq!((nav.open(0), shown(&nav)), (Some(2), vec![Some(2), None]));
        // A submenu item keeps its highlight when the pointer leaves it.
        assert!(!nav.pointer_leave(0, 2, &capture));
        nav.pointer_enter(1, 1, &capture);
        assert_eq!((shown(&nav), nav.focus()), (vec![Some(2), Some(1)], Some((1, 1))));
        // Back on a plain item of the top level: the submenu closes.
        nav.pointer_enter(0, 3, &capture);
        assert_eq!((nav.open(0), shown(&nav), nav.focus()), (None, vec![Some(3)], Some((0, 3))));
    }

    #[test]
    fn keys_after_pointing_at_a_submenu_item() {
        // Left closes the submenu the pointer opened.
        let mut nav = Nav::default();
        nav.pointer_enter(0, 2, &capture);
        assert_eq!(nav.key(Left, &capture), Outcome::Moved);
        assert_eq!((nav.open(0), shown(&nav)), (None, vec![Some(2)]));
        // Right goes into it.
        let mut nav = Nav::default();
        nav.pointer_enter(0, 2, &capture);
        nav.key(Right, &capture);
        assert_eq!((shown(&nav), nav.focus()), (vec![Some(2), Some(0)], Some((1, 0))));
        // Down closes it and opens the next item's submenu at its first row (Avalonia moves an open top-level
        // submenu along with the highlight).
        let mut nav = Nav::default();
        nav.pointer_enter(0, 1, &capture);
        nav.key(Down, &capture);
        assert_eq!((nav.open(0), shown(&nav), nav.focus()), (Some(2), vec![Some(2), Some(0)], Some((1, 0))));
        // Onto a plain item it just closes.
        let mut nav = Nav::default();
        nav.pointer_enter(0, 2, &capture);
        nav.key(Down, &capture);
        assert_eq!((nav.open(0), shown(&nav)), (None, vec![Some(3)]));
        // Escape with the focus on the pointed item closes the whole menu.
        let mut nav = Nav::default();
        nav.pointer_enter(0, 2, &capture);
        assert_eq!(nav.key(Escape, &capture), Outcome::Close);
    }

    #[test]
    fn pointing_at_the_open_item_leaves_the_focus_in_its_submenu() {
        let mut nav = Nav::default();
        keys(&mut nav, &capture, &[Up, Right, Down]);
        // Already highlighted, so it does not take the focus.
        assert!(!nav.pointer_enter(0, 8, &capture));
        assert_eq!(nav.focus(), Some((1, 1)));
    }

    #[test]
    fn a_grid_submenu_has_nothing_to_highlight() {
        let rows = |path: &[usize]| match path {
            [] => vec![ITEM, SUB],
            _ => vec![],
        };
        let mut nav = Nav::default();
        keys(&mut nav, &rows, &[Up, Right]);
        assert_eq!((nav.open(0), shown(&nav), nav.focus()), (Some(1), vec![Some(1), None], Some((0, 1))));
        // Left closes it again: nothing in it is highlighted.
        assert_eq!(nav.key(Left, &rows), Outcome::Moved);
        assert_eq!(nav.open(0), None);
    }

    #[test]
    fn key_names_map_to_menu_keys() {
        assert_eq!(Key::from_name("down", false), Some(Down));
        assert_eq!(Key::from_name("tab", true), Some(BackTab));
        assert_eq!(Key::from_name("tab", false), Some(Tab));
        assert_eq!(Key::from_name("space", false), None);
        assert_eq!(Key::from_name("a", false), None);
    }
}
