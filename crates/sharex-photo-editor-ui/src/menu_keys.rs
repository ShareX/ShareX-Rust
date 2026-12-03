//! The main menu's keyboard, shared by the Photo and Pixel editors: a port of Avalonia 12.2's `AccessKeyHandler` (Alt
//! shows the access keys, a bare Alt tap gives the menu the keyboard, Alt+letter opens a menu) and of what `Menu` and
//! `DefaultMenuInteractionHandler` do on the header level (the arrows move along the headers, Down or Enter opens one,
//! Escape closes). Measured on the C# editors (#871).
//!
//! The editor's own key handler comes first, as the C# window's tunnel handler does: what it marks handled never
//! reaches this (the Photo editor's Eyedropper spring takes Alt with a painting tool; the Pixel editor takes every Alt
//! outside a text box, so a bare Alt never focuses its menu). The caller says so with the `handled` arguments.
//!
//! No window here: events go in and the window applies the [`Request`]s that come out, and draws the headers from
//! [`MenuKeys::look`] and [`MenuKeys::underlines`].

/// Where the keyboard focus is, as far as the menu is concerned.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Focus {
    /// Somewhere else in the window (the canvas, a text box...).
    Elsewhere,
    /// On a header of the menu bar (a `MenuItem` in the window).
    Header(usize),
    /// In an open menu (its popup): `AccessKeyHandler` doesn't see keys from there.
    Popup,
}

/// What the window has to do after an event.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Request {
    /// Open the menu under a header (closing any other), with its first item highlighted when `first` is set (a menu
    /// opened from the keyboard has the keyboard in it). Sent again for the menu already open: highlight its first
    /// item.
    Open { index: usize, first: bool },
    /// Close the open menu.
    Close,
    /// Give the menu bar the keyboard focus.
    FocusBar,
    /// Remember what has the keyboard focus now, to give it back later.
    SaveFocus,
    /// Give the keyboard focus back to what was remembered (if it is still there).
    RestoreFocus,
}

/// How a header is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Look {
    /// Nothing (the pointer may still be over it).
    Normal,
    /// Selected (`:selected`): Fluent's pointer-over fill and white text; with the focus adorner when it got the
    /// keyboard by Tab navigation (an access key several headers share).
    Selected { adorner: bool },
    /// Its menu is open (`:open`).
    Open,
}

/// A key that reached the menu bar: the window's own handler didn't take it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Left,
    Right,
    Up,
    Down,
    Home,
    End,
    PageUp,
    PageDown,
    Enter,
    Escape,
}

impl Key {
    /// The key of a GPUI key name.
    pub fn from_name(name: &str) -> Option<Key> {
        Some(match name {
            "left" => Key::Left,
            "right" => Key::Right,
            "up" => Key::Up,
            "down" => Key::Down,
            "home" => Key::Home,
            "end" => Key::End,
            "pageup" => Key::PageUp,
            "pagedown" => Key::PageDown,
            "enter" => Key::Enter,
            "escape" => Key::Escape,
            _ => return None,
        })
    }
}

/// The menu bar's keyboard state.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MenuKeys {
    headers: usize,
    // `AccessKeyHandler`.
    alt_down: bool,
    ignore_alt_up: bool,
    /// The value `ignore_alt_up` had before the key being dispatched, for when the window's handler takes that key.
    ignore_before_key: Option<bool>,
    /// `_showingAccessKeys`: set by Alt, cleared only when the handler itself closes the menu.
    showing: bool,
    /// `ShowAccessKey`: whether the underlines are drawn. A press or a closing menu clears it without `showing`.
    underlines: bool,
    /// The focus remembered at the Alt press (`_restoreFocusElementRef`).
    restore: Option<Focus>,
    // `Menu`.
    /// `Menu.IsOpen`: the menu bar is in use (from the keyboard or with a menu open).
    open: bool,
    /// `SelectedIndex`.
    selected: Option<usize>,
    /// The header that got the keyboard by Tab navigation shows the focus adorner (`:focus-visible`).
    adorner: bool,
    /// Where the keyboard focus is.
    focus: Focus,
    /// The header whose menu is open.
    submenu: Option<usize>,
}

impl MenuKeys {
    /// The state of a menu bar with `headers` headers, nothing in use.
    pub fn new(headers: usize) -> Self {
        Self {
            headers,
            alt_down: false,
            ignore_alt_up: false,
            ignore_before_key: None,
            showing: false,
            underlines: false,
            restore: None,
            open: false,
            selected: None,
            adorner: false,
            focus: Focus::Elsewhere,
            submenu: None,
        }
    }

    /// Whether the access keys are underlined.
    pub fn underlines(&self) -> bool {
        self.underlines
    }

    /// How header `index` is drawn.
    pub fn look(&self, index: usize) -> Look {
        if self.submenu == Some(index) {
            Look::Open
        } else if self.selected == Some(index) {
            Look::Selected { adorner: self.adorner && self.focus == Focus::Header(index) }
        } else {
            Look::Normal
        }
    }

    /// Where the keyboard focus is.
    pub fn focus(&self) -> Focus {
        self.focus
    }

    /// Whether the menu bar has the keyboard (a header has the focus, no menu has it).
    pub fn has_keyboard(&self) -> bool {
        matches!(self.focus, Focus::Header(_))
    }

    /// The header whose menu is open.
    pub fn submenu(&self) -> Option<usize> {
        self.submenu
    }

    /// Whether the menu is in use (`Menu.IsOpen`): from the keyboard, or with a menu open.
    pub fn is_open(&self) -> bool {
        self.open
    }

    /// `Menu.Close`: every menu closes and nothing is selected; the underlines go (`MainMenuClosed`). The focus stays
    /// where it is (a header keeps it).
    fn close_menu(&mut self, out: &mut Vec<Request>) {
        if !self.open {
            return;
        }
        if self.submenu.take().is_some() {
            out.push(Request::Close);
        }
        self.open = false;
        self.selected = None;
        self.underlines = false;
        if self.focus == Focus::Popup {
            self.focus = Focus::Elsewhere;
        }
    }

    /// `Menu.Open`: the menu bar comes into use and its first header gets the keyboard (`MenuOpened` moves the
    /// selection to the first item).
    fn open_menu(&mut self, out: &mut Vec<Request>) {
        if self.open {
            return;
        }
        self.open = true;
        if self.headers > 0 {
            self.select_header(0, false, out);
        }
    }

    /// `MoveSelection` onto a header: it is selected and focused (`Focus()`, no adorner; the adorner when `tab`).
    fn select_header(&mut self, index: usize, tab: bool, out: &mut Vec<Request>) {
        self.selected = Some(index);
        self.adorner = tab;
        if self.focus != Focus::Header(index) {
            self.focus = Focus::Header(index);
            out.push(Request::FocusBar);
        }
    }

    /// `Open(item, selectFirst)`: the header's menu opens (any other closes), the menu bar is in use.
    fn open_submenu(&mut self, index: usize, first: bool, out: &mut Vec<Request>) {
        self.open = true;
        self.selected = Some(index);
        self.adorner = false;
        self.submenu = Some(index);
        if first {
            self.focus = Focus::Popup;
        }
        out.push(Request::Open { index, first });
    }

    /// The menu bar's headers are no longer there (full screen hides the title bar): everything stops.
    pub fn hidden(&mut self) -> Vec<Request> {
        let mut out = Vec::new();
        self.close_menu(&mut out);
        self.underlines = false;
        self.showing = false;
        if matches!(self.focus, Focus::Header(_)) {
            self.focus = Focus::Elsewhere;
            out.push(Request::RestoreFocus);
        }
        out
    }

    /// Alt went down (`OnPreviewKeyDown`). `handled`: the window's own handler took it.
    pub fn alt_down(&mut self, handled: bool) -> Vec<Request> {
        let mut out = Vec::new();
        // `IsFocusWithinOwner`: keys from an open menu's popup aren't the window's.
        if handled || self.focus == Focus::Popup {
            return out;
        }
        self.alt_down = true;
        if !self.open {
            self.restore = Some(self.focus);
            out.push(Request::SaveFocus);
            self.showing = true;
            self.underlines = true;
            return out;
        }
        self.close_menu(&mut out);
        self.showing = false;
        self.underlines = false;
        self.ignore_alt_up = true;
        match self.restore.take() {
            // A header that had the keyboard gets it back, and with it the selection (`GotFocus`).
            Some(Focus::Header(index)) => {
                self.selected = Some(index);
                self.select_header(index, false, &mut out);
            }
            Some(focus) if focus != self.focus => {
                self.focus = focus;
                out.push(Request::RestoreFocus);
            }
            _ => {}
        }
        out
    }

    /// Alt went up (`OnPreviewKeyUp`) with `other_modifiers` (Ctrl, Shift or the Windows key) still down.
    /// `handled`: the window's own handler took it.
    pub fn alt_up(&mut self, handled: bool, other_modifiers: bool) -> Vec<Request> {
        let mut out = Vec::new();
        if handled {
            return out;
        }
        self.alt_down = false;
        if self.ignore_alt_up {
            self.ignore_alt_up = false;
        } else if self.showing && !other_modifiers {
            self.open_menu(&mut out);
        }
        out
    }

    /// A key other than Alt went down, before the window's handler sees it (Ctrl, Shift and the Windows key too).
    /// While Alt is held it makes the Alt release do nothing, unless the window's handler takes the key
    /// ([`Self::window_took_key`]).
    pub fn key_down(&mut self) {
        self.ignore_before_key = None;
        if self.focus == Focus::Popup || !self.alt_down {
            return;
        }
        self.ignore_before_key = Some(self.ignore_alt_up);
        self.ignore_alt_up = true;
    }

    /// The window's own handler took the key [`Self::key_down`] was told of: `AccessKeyHandler` never saw it.
    pub fn window_took_key(&mut self) {
        if let Some(before) = self.ignore_before_key.take() {
            self.ignore_alt_up = before;
        }
    }

    /// Ctrl, Shift or the Windows key went up while Alt may be held.
    pub fn modifier_up(&mut self) {
        if self.alt_down {
            self.ignore_alt_up = true;
        }
    }

    /// A pointer press anywhere in the window, before anything handles it (`OnPreviewPointerPressed` hides the
    /// underlines; `RootPointerPressed` closes the menu when the press is outside it). `in_menu`: on a header or in an
    /// open menu. A press outside moves the focus away from the menu bar.
    pub fn pointer_down(&mut self, in_menu: bool) -> Vec<Request> {
        let mut out = Vec::new();
        if self.showing {
            self.underlines = false;
        }
        if !in_menu {
            self.close_menu(&mut out);
            // The header that had the keyboard loses it, and its selection (measured: Edit selected after Escape and
            // Right is no longer highlighted after a press on the canvas).
            self.focus_lost();
        }
        out
    }

    /// A left press on header `index` (`PointerPressed`): it gets the keyboard; its menu opens, or closes when it is
    /// the one open.
    pub fn header_pressed(&mut self, index: usize) -> Vec<Request> {
        let mut out = Vec::new();
        if self.submenu == Some(index) {
            self.close_menu(&mut out);
            self.select_focus_only(index, &mut out);
            return out;
        }
        self.select_focus_only(index, &mut out);
        self.open_submenu(index, false, &mut out);
        out
    }

    /// The pointer moved onto header `index` (`PointerEntered`): while a menu is open, that header's opens instead;
    /// while the menu bar is in use, it is selected.
    pub fn header_entered(&mut self, index: usize) -> Vec<Request> {
        let mut out = Vec::new();
        // A header selected while the menu bar is in use takes the keyboard (`MenuItem.IsSelectedChanged` focuses it).
        match self.submenu {
            Some(open) if open != index => {
                self.select_header(index, false, &mut out);
                self.open_submenu(index, false, &mut out);
            }
            Some(_) => {}
            None if self.open => self.select_header(index, false, &mut out),
            None => {}
        }
        out
    }

    /// The pointer left header `index` (`PointerExited`): with the menu bar not in use, its selection goes.
    pub fn header_left(&mut self, index: usize) {
        if !self.open && self.selected == Some(index) {
            self.selected = None;
        }
    }

    /// A header got the keyboard without the selection logic of a key (a press: pointer focus, no adorner).
    fn select_focus_only(&mut self, index: usize, out: &mut Vec<Request>) {
        self.adorner = false;
        if self.focus != Focus::Header(index) {
            self.focus = Focus::Header(index);
            out.push(Request::FocusBar);
        }
    }

    /// The open menu closed by itself: an item ran, or it was dismissed (`Menu.Close` through `CloseMenu`). The
    /// keyboard it had goes back.
    pub fn menu_closed(&mut self) -> Vec<Request> {
        let mut out = Vec::new();
        let in_popup = self.focus == Focus::Popup;
        // The window closes the popup itself.
        self.submenu = None;
        self.close_menu(&mut out);
        if in_popup {
            out.push(Request::RestoreFocus);
        }
        out
    }

    /// An item of the open menu has the keyboard now (a key or the pointer moved it there in the menu itself): keys
    /// from there aren't the window's (`IsFocusWithinOwner`).
    pub fn menu_row_focused(&mut self) {
        if self.submenu.is_some() {
            self.focus = Focus::Popup;
        }
    }

    /// The window lost the activation (`WindowDeactivated` closes the menu; a header keeps the keyboard).
    pub fn deactivated(&mut self) -> Vec<Request> {
        let mut out = Vec::new();
        self.close_menu(&mut out);
        out
    }

    /// The keyboard focus moved off the menu bar by other means (a press on a text box, a dialog opening...).
    pub fn focus_lost(&mut self) {
        if matches!(self.focus, Focus::Header(_)) {
            self.focus = Focus::Elsewhere;
            self.adorner = false;
            if !self.open {
                self.selected = None;
            }
        }
    }

    /// A key that reached the menu bar while a header has the keyboard (`DefaultMenuInteractionHandler.KeyDown` on
    /// that header). Returns whether it was taken.
    pub fn key(&mut self, key: Key) -> (bool, Vec<Request>) {
        let mut out = Vec::new();
        let Focus::Header(index) = self.focus else { return (false, out) };
        let taken = self.header_key(index, key, &mut out);
        (taken, out)
    }

    fn header_key(&mut self, index: usize, key: Key, out: &mut Vec<Request>) -> bool {
        match key {
            Key::Up | Key::Down | Key::Enter => {
                // Opens the menu with its first item; on the open one, highlights its first item.
                self.open_submenu(index, true, out);
                true
            }
            // A menu open from a press with nothing highlighted in it closes; the key goes no further.
            Key::Left if self.submenu == Some(index) => {
                self.submenu = None;
                out.push(Request::Close);
                false
            }
            Key::Escape => {
                self.close_menu(out);
                true
            }
            Key::Left | Key::Right | Key::Home | Key::End => {
                let next = match key {
                    Key::Left => (index + self.headers - 1) % self.headers,
                    Key::Right => (index + 1) % self.headers,
                    Key::Home => 0,
                    _ => self.headers - 1,
                };
                let reopen = self.submenu == Some(index) && next != index;
                self.select_header(next, false, out);
                if reopen {
                    self.open_submenu(next, true, out);
                }
                true
            }
            Key::PageUp | Key::PageDown => false,
        }
    }

    /// A key the open menu passed on to its header (the menu's `menu_bar` hook). `from_row`: an item of the menu had
    /// the keyboard (opened from the keyboard, or pointed at); otherwise the header has it (opened by a press).
    pub fn menu_key(&mut self, key: Key, from_row: bool) -> Vec<Request> {
        let mut out = Vec::new();
        let Some(index) = self.submenu else { return out };
        if !from_row {
            self.focus = Focus::Header(index);
            self.header_key(index, key, &mut out);
            // The header keeps the keyboard the closed menu had.
            if out.last() == Some(&Request::Close) {
                out.push(Request::FocusBar);
            }
            return out;
        }
        match key {
            // `item.Parent.Close(); item.Parent.Focus()`: back on the header, the menu bar still in use.
            Key::Escape => {
                self.submenu = None;
                out.push(Request::Close);
                self.select_header(index, false, &mut out);
                // The bar takes the keyboard from the closed menu even when the model had it there already.
                if !out.contains(&Request::FocusBar) {
                    out.push(Request::FocusBar);
                }
            }
            Key::Left | Key::Right => {
                let next = if key == Key::Left { (index + self.headers - 1) % self.headers } else { (index + 1) % self.headers };
                self.selected = Some(next);
                self.open_submenu(next, true, &mut out);
            }
            _ => {}
        }
        out
    }

    /// An access key (`OnKeyDown` on the window, after its own handler and the focused control): with Alt (and not
    /// Ctrl), or with the menu bar in use. `matches` are the headers whose access key it is. Returns whether it was
    /// taken.
    pub fn access_key(&mut self, alt: bool, ctrl: bool, matches: &[usize]) -> (bool, Vec<Request>) {
        let mut out = Vec::new();
        if self.focus == Focus::Popup || ((!alt || ctrl) && !self.open) || matches.is_empty() {
            return (false, out);
        }
        if let [index] = matches {
            // `AccessKeyPressed`: the header's menu opens with its first item.
            self.open_submenu(*index, true, &mut out);
            return (true, out);
        }
        // Several headers share the key: the one after the focused one gets the keyboard (Tab: with the adorner).
        let at = matches.iter().position(|&i| self.focus == Focus::Header(i));
        let next = match at {
            Some(p) if p + 1 < matches.len() => matches[p + 1],
            _ => matches[0],
        };
        self.select_header(next, true, &mut out);
        (true, out)
    }
}

// ---------------------------------------------------------------------------------------------- the window's side

use gpui::{AnyElement, App, Context, FocusHandle, IntoElement, Modifiers, WeakFocusHandle, Window, px};

/// What a window with the editors' menu bar keeps for its keyboard: the state, the menu bar's focus handle, the focus
/// to give back, and the modifiers last seen (GPUI reports Alt, Ctrl, Shift and the Windows key as changes of
/// modifiers, not as keys).
pub struct MenuBarKeyboard {
    pub keys: MenuKeys,
    pub focus: FocusHandle,
    restore: Option<WeakFocusHandle>,
    modifiers: Modifiers,
    active: bool,
    /// [`crate::dialogs::opened`] when last seen.
    dialogs: u64,
}

/// A change of modifiers, as the separate key events C# gets.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ModifierChange {
    /// Alt went down (`Some(true)`) or up.
    pub alt: Option<bool>,
    /// Ctrl, Shift or the Windows key went down.
    pub others_down: bool,
    /// Ctrl, Shift or the Windows key went up.
    pub others_up: bool,
    /// Ctrl, Shift or the Windows key is held now.
    pub others_held: bool,
}

impl ModifierChange {
    pub fn between(before: Modifiers, now: Modifiers) -> Self {
        let others = |m: Modifiers| [m.control, m.shift, m.platform];
        let (b, n) = (others(before), others(now));
        Self {
            alt: (before.alt != now.alt).then_some(now.alt),
            others_down: b.iter().zip(n).any(|(b, n)| !*b && n),
            others_up: b.iter().zip(n).any(|(b, n)| *b && !n),
            others_held: n.iter().any(|h| *h),
        }
    }
}

impl MenuBarKeyboard {
    pub fn new<T>(headers: usize, cx: &mut Context<T>) -> Self {
        Self { keys: MenuKeys::new(headers), focus: cx.focus_handle(), restore: None, modifiers: Modifiers::default(), active: true, dialogs: crate::dialogs::opened() }
    }

    /// The modifiers now: what changed since the last time.
    pub fn modifiers(&mut self, now: Modifiers) -> ModifierChange {
        let change = ModifierChange::between(self.modifiers, now);
        self.modifiers = now;
        change
    }

    /// Whether the window's activation changed to inactive since the last call.
    pub fn deactivated(&mut self, window: &Window) -> bool {
        let active = window.is_window_active();
        let lost = self.active && !active;
        self.active = active;
        lost
    }

    /// Whether an editor dialog or a system file dialog opened since the last call ([`crate::dialogs::opened`]).
    pub fn dialog_opened(&mut self) -> bool {
        let opened = crate::dialogs::opened();
        let changed = opened != self.dialogs;
        self.dialogs = opened;
        changed
    }
}

/// The window that has the menu bar: it opens and closes the menus the state asks for.
pub trait MenuBarHost: Sized + 'static {
    fn menu_bar_keyboard(&mut self) -> &mut MenuBarKeyboard;
    /// Opens the menu under header `index` now, replacing any open one, with its first enabled item highlighted when
    /// `first` is set.
    fn show_menu(&mut self, index: usize, first: bool, window: &mut Window, cx: &mut Context<Self>);
    /// Drops the open menu.
    fn hide_menu(&mut self, cx: &mut Context<Self>);
    /// The window's own focus handle, which takes the keyboard when nothing remembered can.
    fn root_focus(&self) -> FocusHandle;
}

/// Does what the state asked for.
pub fn apply<H: MenuBarHost>(host: &mut H, requests: Vec<Request>, window: &mut Window, cx: &mut Context<H>) {
    // The state may have changed without asking for anything (Escape ends the menu bar's use): redraw either way.
    for request in requests {
        match request {
            Request::Open { index, first } => host.show_menu(index, first, window, cx),
            Request::Close => host.hide_menu(cx),
            Request::FocusBar => {
                let focus = host.menu_bar_keyboard().focus.clone();
                window.focus(&focus, cx);
            }
            Request::SaveFocus => {
                let focused = window.focused(cx).map(|f| f.downgrade());
                host.menu_bar_keyboard().restore = focused;
            }
            Request::RestoreFocus => {
                let saved = host.menu_bar_keyboard().restore.take().and_then(|f| f.upgrade());
                let bar = host.menu_bar_keyboard().focus.clone();
                // Nothing to go back to: the window takes it from the menu bar.
                let target = saved.filter(|f| *f != bar).unwrap_or_else(|| host.root_focus());
                window.focus(&target, cx);
            }
        }
    }
    cx.notify();
}

/// The state's view of where the keyboard went, before a frame is drawn: the menu bar lost it to something else (a
/// press on a text box, a dialog), or the window was deactivated.
pub fn sync<H: MenuBarHost>(host: &mut H, window: &mut Window, cx: &mut Context<H>) {
    let kb = host.menu_bar_keyboard();
    // A dialog that opens over the window closes the menu as deactivation does: the C# menu closes when Ctrl+N,
    // Ctrl+O or Ctrl+Shift+S open their dialog with it open (#1216), and a system dialog doesn't take the activation
    // from the window every time here (not on a desktop without a foreground window).
    if kb.deactivated(window) | kb.dialog_opened() {
        let requests = kb.keys.deactivated();
        apply(host, requests, window, cx);
    }
    let kb = host.menu_bar_keyboard();
    if kb.keys.has_keyboard() && kb.keys.submenu().is_none() && !kb.focus.is_focused(window) {
        kb.keys.focus_lost();
    }
}

/// Tells the state whether the open menu's own items have the keyboard, before a key or Alt is handled.
pub fn sync_menu_focus<H: MenuBarHost>(host: &mut H, menu: Option<&gpui::Entity<sharex_ui::flyout::FlyoutMenu>>, cx: &App) {
    if menu.is_some_and(|m| m.read(cx).row_focused()) {
        host.menu_bar_keyboard().keys.menu_row_focused();
    }
}

/// A header's label: its access key underlined while the access keys show (`AccessText`). The underline is drawn
/// here rather than as the text's underline: GPUI puts that 1px lower than Avalonia does (measured: the glyphs on the
/// same rows, Avalonia's underline on the second row under the baseline, GPUI's on the third). It spans the key's
/// advance, from where the shaped text before it ends.
pub fn header_label(text: &str, underlines: bool, color: sharex_theme::Rgba8, window: &Window, cx: &App) -> AnyElement {
    use gpui::{InteractiveElement as _, ParentElement as _, Styled as _};
    let (shown, at) = crate::window::access_text(text);
    let range = at.filter(|_| underlines).and_then(|at| {
        let start = shown.char_indices().nth(at)?.0;
        let len = shown[start..].chars().next()?.len_utf8();
        Some(start..start + len)
    });
    let Some(range) = range else { return shown.into_any_element() };
    let family = sharex_ui::Theme::get(cx).font_family;
    let width = |s: &str| -> f32 {
        if s.is_empty() {
            return 0.0;
        }
        let run = gpui::TextRun { len: s.len(), font: sharex_ui::fonts::font(family), color: gpui::black(), background_color: None, underline: None, strikethrough: None };
        f32::from(window.text_system().layout_line(s, px(sharex_theme::photo_editor::metrics::FONT_SIZE), &[run], None).width)
    };
    let (before, through) = (width(&shown[..range.start]), width(&shown[..range.end]));
    gpui::div()
        .id("access-text")
        .relative()
        .child(shown)
        .child(gpui::div().absolute().left(px(before)).w(px(through - before)).bottom(px(UNDERLINE_ABOVE_BOTTOM)).h(px(1.0)).bg(sharex_ui::hsla(color)))
        .into_any_element()
}

/// How far the access key's underline is above the bottom of the label's line box (16px for the 12px text).
const UNDERLINE_ABOVE_BOTTOM: f32 = 1.0;

/// A header's fill and text colour for its look (`None`: the bar's).
pub fn header_colors(look: Look) -> (Option<sharex_theme::Rgba8>, sharex_theme::Rgba8) {
    use sharex_theme::photo_editor::colors as c;
    match look {
        Look::Normal => (None, c::TEXT),
        Look::Selected { .. } => (Some(c::MENU_SELECTED), c::MENU_SELECTED_TEXT),
        Look::Open => (Some(c::HOVER), c::MENU_SELECTED_TEXT),
    }
}

/// The headers whose access key is `key` (a GPUI key name), in order.
pub fn access_matches(key: &str, headers: &[&str]) -> Vec<usize> {
    let mut chars = key.chars();
    let (Some(c), None) = (chars.next(), chars.next()) else { return Vec::new() };
    headers
        .iter()
        .enumerate()
        .filter(|(_, h)| {
            let (text, at) = crate::window::access_text(h);
            at.and_then(|at| text.chars().nth(at)).is_some_and(|k| k.to_lowercase().eq(c.to_lowercase()))
        })
        .map(|(i, _)| i)
        .collect()
}

/// The keys of a menu's `menu_bar` hook as the state's.
pub fn bar_key(key: sharex_ui::flyout::BarKey) -> Key {
    use sharex_ui::flyout::BarKey as B;
    match key {
        B::Left => Key::Left,
        B::Right => Key::Right,
        B::Home => Key::Home,
        B::End => Key::End,
        B::PageUp => Key::PageUp,
        B::PageDown => Key::PageDown,
        B::Escape => Key::Escape,
    }
}

/// The hook for a menu bar's open menu: the key goes to the window's state after the menu's own update.
pub fn menu_hook<H: MenuBarHost>(view: gpui::WeakEntity<H>, handle: gpui::AnyWindowHandle) -> impl Fn(sharex_ui::flyout::BarKey, bool, &mut Window, &mut App) + 'static {
    move |key, from_row, _, cx| {
        let view = view.clone();
        cx.defer(move |cx| {
            let _ = handle.update(cx, |_, window, cx| {
                let _ = view.update(cx, |v, cx| {
                    let requests = v.menu_bar_keyboard().keys.menu_key(bar_key(key), from_row);
                    apply(v, requests, window, cx);
                });
            });
        });
    }
}

/// Which of the editor's menus is in use, for [`key_turn`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuInUse {
    /// None: the keys go where the keyboard focus is.
    None,
    /// The main menu: open, or a header of the menu bar selected from the keyboard.
    Main,
    /// A context menu or another flyout with the keyboard, the main menu not open.
    Popup,
}

/// Who hears a key first, in the window's capture phase (`OnKeyDownTunnel`, before the focused element).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyTurn {
    /// The focused element has the key first; the window's handler hears what it leaves.
    Later,
    /// The window's handler (the tools and the commands' shortcuts), then the menu bar and the open menu what it
    /// leaves.
    Window,
    /// Only the menu bar and the open menu: the window's tools and commands don't hear it.
    Menu,
}

/// The turn of `keystroke` while `menu` is in use, or while the window's handler comes first without a menu
/// (`window_first`: a splitter has the keyboard, or a header without a menu open and without its selected look).
///
/// The C# editors' main menu sends every key through the window's tunnel handler first, whether it was opened with a
/// click or with Alt and its access key, and the menu stays open: Ctrl+S saves, Ctrl+Z undoes, a tool's letter
/// selects the tool and Tab toggles the panels (measured on both editors, #1216). A command that opens a dialog closes
/// the menu as the dialog opens. Here the main menu keeps its navigation keys (#872): Up, Down, Left, Right, Home, End,
/// Page Up, Page Down, Enter, Escape and Space, with Shift too (the menu takes Shift+Down as Down), but not with Ctrl,
/// Alt or the platform key, which are the window's shortcuts. Tab isn't decided here: it is a focus action, which the
/// window takes with the main menu open.
///
/// A C# context menu keeps its keys from the window (Ctrl+Z and the tools' letters do nothing while one is open, in
/// both editors), so a popup menu has every key first, and keeps all but the Alt ones ([`sharex_ui::flyout`]). It
/// comes before `window_first`: a header can keep the keyboard invisibly once its menu closed.
pub fn key_turn(menu: MenuInUse, window_first: bool, keystroke: &gpui::Keystroke) -> KeyTurn {
    let m = &keystroke.modifiers;
    let navigation = matches!(keystroke.key.as_str(), "up" | "down" | "left" | "right" | "home" | "end" | "pageup" | "pagedown" | "enter" | "escape" | "space");
    match menu {
        MenuInUse::Main if navigation && !(m.control || m.alt || m.platform) => KeyTurn::Menu,
        MenuInUse::Main => KeyTurn::Window,
        MenuInUse::Popup => KeyTurn::Later,
        MenuInUse::None if window_first => KeyTurn::Window,
        MenuInUse::None => KeyTurn::Later,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const N: usize = 9;

    fn k(s: &'static str) -> gpui::Keystroke {
        gpui::Keystroke::parse(s).unwrap()
    }

    #[test]
    fn the_main_menu_gives_the_window_its_shortcuts_and_keeps_its_navigation_keys() {
        // Shortcuts, tool letters and Alt keys: the window first, as C#'s tunnel handler (#1216).
        for key in ["ctrl-s", "ctrl-shift-s", "ctrl-z", "ctrl-y", "ctrl-a", "ctrl-c", "ctrl-x", "ctrl-v", "ctrl-n", "ctrl-o", "b", "v", "shift-m", "alt-left", "ctrl-down", "ctrl-tab", "f12", "delete"] {
            assert_eq!(key_turn(MenuInUse::Main, false, &k(key)), KeyTurn::Window, "{key}");
        }
        // Navigation keys, also with Shift: the menu's alone (#872).
        for key in ["up", "down", "left", "right", "home", "end", "pageup", "pagedown", "enter", "escape", "space", "shift-down", "shift-enter"] {
            assert_eq!(key_turn(MenuInUse::Main, false, &k(key)), KeyTurn::Menu, "{key}");
            assert_eq!(key_turn(MenuInUse::Main, true, &k(key)), KeyTurn::Menu, "{key}");
        }
    }

    /// The Photo editor command a key runs with the main menu open and the default shortcuts, as `main_menu_key`
    /// routes it: none when the menu keeps the key.
    fn photo_command(key: &'static str) -> Option<&'static str> {
        let k = k(key);
        if key_turn(MenuInUse::Main, false, &k) != KeyTurn::Window {
            return None;
        }
        let m = &k.modifiers;
        crate::commands::find(&k.key, m.control, m.shift, m.alt, m.platform, &Default::default()).map(|c| c.id.as_str())
    }

    #[test]
    fn the_photo_editors_shortcuts_run_with_the_main_menu_open() {
        // Each measured on the C# editor with the File menu open (#1216).
        let runs = [("ctrl-s", "file.save"), ("ctrl-shift-s", "file.saveAs"), ("ctrl-z", "edit.undo"), ("ctrl-y", "edit.redo"), ("ctrl-a", "select.all"), ("ctrl-c", "edit.copy"), ("ctrl-x", "edit.cut"), ("ctrl-v", "edit.paste"), ("ctrl-n", "file.new"), ("ctrl-o", "file.open")];
        for (key, id) in runs {
            assert_eq!(photo_command(key), Some(id), "{key}");
        }
        // The menu's own keys run nothing in the window.
        for key in ["down", "enter", "escape", "space"] {
            assert_eq!(photo_command(key), None, "{key}");
        }
    }

    #[test]
    fn a_context_menu_has_every_key_first() {
        // C#'s context menus keep Ctrl+Z and the tools' letters from the window (#1216).
        for key in ["ctrl-s", "ctrl-z", "b", "down", "enter", "escape", "alt-f"] {
            assert_eq!(key_turn(MenuInUse::Popup, false, &k(key)), KeyTurn::Later, "{key}");
            // Even with a header that kept the keyboard after its menu closed.
            assert_eq!(key_turn(MenuInUse::Popup, true, &k(key)), KeyTurn::Later, "{key}");
        }
    }

    #[test]
    fn without_a_menu_keys_wait_for_the_focused_element_unless_the_window_comes_first() {
        for key in ["up", "enter", "ctrl-s", "b", "space"] {
            assert_eq!(key_turn(MenuInUse::None, false, &k(key)), KeyTurn::Later, "{key}");
            assert_eq!(key_turn(MenuInUse::None, true, &k(key)), KeyTurn::Window, "{key}");
        }
    }

    #[test]
    fn modifier_changes_come_out_as_the_keys_csharp_gets() {
        let m = |alt, control, shift| Modifiers { alt, control, shift, ..Default::default() };
        assert_eq!(ModifierChange::between(m(false, false, false), m(true, false, false)).alt, Some(true));
        let c = ModifierChange::between(m(true, false, false), m(true, true, false));
        assert_eq!((c.alt, c.others_down, c.others_up, c.others_held), (None, true, false, true));
        let c = ModifierChange::between(m(true, true, false), m(false, true, false));
        assert_eq!((c.alt, c.others_held), (Some(false), true));
        let c = ModifierChange::between(m(true, true, false), m(true, false, false));
        assert!(c.others_up && !c.others_held);
    }

    #[test]
    fn access_keys_match_every_header_that_has_them() {
        let headers = ["_File", "_Edit", "_Type", "Fil_ter", "_View"];
        assert_eq!(access_matches("t", &headers), vec![2, 3]);
        assert_eq!(access_matches("F", &headers), vec![0]);
        assert_eq!(access_matches("q", &headers), Vec::<usize>::new());
        assert_eq!(access_matches("ff", &headers), Vec::<usize>::new());
    }

    fn tap(m: &mut MenuKeys) -> Vec<Request> {
        let mut out = m.alt_down(false);
        out.extend(m.alt_up(false, false));
        out
    }

    #[test]
    fn a_bare_alt_tap_selects_the_first_header_and_shows_the_access_keys() {
        let mut m = MenuKeys::new(N);
        let out = m.alt_down(false);
        assert_eq!(out, vec![Request::SaveFocus]);
        assert!(m.underlines());
        assert_eq!(m.look(0), Look::Normal);
        assert_eq!(m.alt_up(false, false), vec![Request::FocusBar]);
        assert_eq!(m.look(0), Look::Selected { adorner: false });
        assert!(m.is_open() && m.has_keyboard() && m.underlines());
    }

    #[test]
    fn arrows_home_and_end_move_along_the_headers_and_wrap() {
        let mut m = MenuKeys::new(N);
        tap(&mut m);
        assert!(m.key(Key::Left).0);
        assert_eq!(m.look(8), Look::Selected { adorner: false });
        m.key(Key::Right);
        assert_eq!(m.focus(), Focus::Header(0));
        m.key(Key::Right);
        m.key(Key::Right);
        m.key(Key::Home);
        assert_eq!(m.focus(), Focus::Header(0));
        m.key(Key::End);
        assert_eq!(m.focus(), Focus::Header(8));
        // Page Up and Page Down do nothing; the mode stays.
        assert!(!m.key(Key::PageDown).0);
        assert_eq!(m.focus(), Focus::Header(8));
    }

    #[test]
    fn down_up_and_enter_open_the_header_with_its_first_item() {
        for key in [Key::Down, Key::Up, Key::Enter] {
            let mut m = MenuKeys::new(N);
            tap(&mut m);
            m.key(Key::Right);
            let (taken, out) = m.key(key);
            assert!(taken);
            assert_eq!(out, vec![Request::Open { index: 1, first: true }]);
            assert_eq!(m.look(1), Look::Open);
            assert_eq!(m.focus(), Focus::Popup);
        }
    }

    #[test]
    fn escape_ends_the_mode_but_the_header_keeps_the_keyboard() {
        let mut m = MenuKeys::new(N);
        tap(&mut m);
        assert_eq!(m.key(Key::Escape), (true, vec![]));
        assert!(!m.is_open() && !m.underlines());
        assert_eq!(m.look(0), Look::Normal);
        assert_eq!(m.focus(), Focus::Header(0));
        // A later Right selects the next header again, without the access keys.
        m.key(Key::Right);
        assert_eq!(m.look(1), Look::Selected { adorner: false });
        assert!(!m.underlines());
        // Escape with the menu bar not in use leaves the selection (`Menu.Close` returns early).
        m.key(Key::Escape);
        assert_eq!(m.look(1), Look::Selected { adorner: false });
    }

    #[test]
    fn a_second_tap_ends_the_mode_and_gives_the_focus_back() {
        let mut m = MenuKeys::new(N);
        tap(&mut m);
        m.key(Key::Right);
        let out = m.alt_down(false);
        assert_eq!(out, vec![Request::RestoreFocus]);
        assert!(m.alt_up(false, false).is_empty());
        assert!(!m.is_open() && !m.underlines());
        assert_eq!(m.focus(), Focus::Elsewhere);
        assert_eq!(m.look(1), Look::Normal);
    }

    #[test]
    fn re_entering_from_a_header_starts_on_the_first_header() {
        let mut m = MenuKeys::new(N);
        tap(&mut m);
        m.key(Key::Escape);
        m.key(Key::Right);
        tap(&mut m);
        assert_eq!(m.look(0), Look::Selected { adorner: false });
        assert_eq!(m.look(1), Look::Normal);
    }

    #[test]
    fn another_key_or_modifier_while_alt_is_held_cancels_the_tap_but_leaves_the_underlines() {
        let mut m = MenuKeys::new(N);
        m.alt_down(false);
        m.key_down();
        assert!(m.alt_up(false, false).is_empty());
        assert!(!m.is_open());
        assert!(m.underlines());
        // Ctrl pressed and released while Alt is held.
        let mut m = MenuKeys::new(N);
        m.alt_down(false);
        m.key_down();
        m.modifier_up();
        assert!(m.alt_up(false, false).is_empty());
        assert!(m.underlines());
        // A press hides them.
        m.pointer_down(false);
        assert!(!m.underlines());
        // Alt released with Shift still held.
        let mut m = MenuKeys::new(N);
        m.alt_down(false);
        assert!(m.alt_up(false, true).is_empty());
        assert!(!m.is_open());
    }

    #[test]
    fn a_key_the_window_takes_while_alt_is_held_doesnt_cancel_the_tap() {
        let mut m = MenuKeys::new(N);
        m.alt_down(false);
        m.key_down();
        m.window_took_key();
        m.alt_up(false, false);
        assert!(m.is_open());
    }

    #[test]
    fn a_press_while_alt_is_held_hides_the_underlines_and_the_release_still_selects() {
        let mut m = MenuKeys::new(N);
        m.alt_down(false);
        m.pointer_down(false);
        assert!(!m.underlines());
        m.alt_up(false, false);
        assert_eq!(m.look(0), Look::Selected { adorner: false });
        assert!(!m.underlines());
    }

    #[test]
    fn alt_the_window_takes_never_reaches_the_menu() {
        // The Photo editor's spring: both the press and the release are the window's.
        let mut m = MenuKeys::new(N);
        assert!(m.alt_down(true).is_empty());
        assert!(m.alt_up(true, false).is_empty());
        assert!(!m.is_open() && !m.underlines());
        // The Pixel editor in a text box: the press shows the underlines, the release is the window's.
        let mut m = MenuKeys::new(N);
        m.alt_down(false);
        assert!(m.alt_up(true, false).is_empty());
        assert!(!m.is_open());
        assert!(m.underlines());
    }

    #[test]
    fn a_press_outside_ends_the_mode_and_takes_the_focus() {
        let mut m = MenuKeys::new(N);
        tap(&mut m);
        m.pointer_down(false);
        assert!(!m.is_open());
        assert_eq!(m.focus(), Focus::Elsewhere);
        assert!(!m.key(Key::Right).0);
        // A header selected after the mode ended loses its selection too.
        let mut m = MenuKeys::new(N);
        tap(&mut m);
        m.key(Key::Escape);
        m.key(Key::Right);
        m.pointer_down(false);
        assert_eq!(m.look(1), Look::Normal);
    }

    #[test]
    fn letters_open_menus_with_alt_or_in_the_mode() {
        let mut m = MenuKeys::new(N);
        assert!(!m.access_key(false, false, &[0]).0);
        assert!(!m.access_key(true, true, &[0]).0);
        let (taken, out) = m.access_key(true, false, &[1]);
        assert!(taken);
        assert_eq!(out, vec![Request::Open { index: 1, first: true }]);
        // In the mode, without Alt.
        let mut m = MenuKeys::new(N);
        tap(&mut m);
        assert_eq!(m.access_key(false, false, &[2]).1, vec![Request::Open { index: 2, first: true }]);
        // Not from inside an open menu.
        assert!(!m.access_key(true, false, &[3]).0);
        assert_eq!(m.submenu(), Some(2));
    }

    #[test]
    fn a_shared_access_key_focuses_the_headers_in_turn_with_the_adorner() {
        let mut m = MenuKeys::new(N);
        m.alt_down(false);
        m.key_down();
        assert!(m.access_key(true, false, &[4, 6]).0);
        assert_eq!(m.look(4), Look::Selected { adorner: true });
        assert_eq!(m.submenu(), None);
        m.key_down();
        m.access_key(true, false, &[4, 6]);
        assert_eq!(m.look(6), Look::Selected { adorner: true });
        assert_eq!(m.look(4), Look::Normal);
        assert!(m.alt_up(false, false).is_empty());
        // Enter opens it.
        assert_eq!(m.key(Key::Enter).1, vec![Request::Open { index: 6, first: true }]);
    }

    #[test]
    fn alt_closes_a_menu_a_press_opened_but_not_one_opened_from_the_keyboard() {
        let mut m = MenuKeys::new(N);
        m.header_pressed(0);
        assert_eq!(m.submenu(), Some(0));
        assert_eq!(m.focus(), Focus::Header(0));
        let out = m.alt_down(false);
        assert!(out.contains(&Request::Close));
        assert_eq!(m.submenu(), None);
        assert!(m.alt_up(false, false).is_empty());
        assert!(!m.is_open());
        // From the keyboard the menu keeps it.
        let mut m = MenuKeys::new(N);
        tap(&mut m);
        m.key(Key::Down);
        assert!(m.alt_down(false).is_empty());
        assert!(m.alt_up(false, false).is_empty());
        assert_eq!(m.submenu(), Some(0));
    }

    #[test]
    fn keys_an_open_menu_passes_on() {
        // Escape in a menu opened from the keyboard: back on its header, the mode stays.
        let mut m = MenuKeys::new(N);
        tap(&mut m);
        m.key(Key::Enter);
        let out = m.menu_key(Key::Escape, true);
        assert_eq!(out, vec![Request::Close, Request::FocusBar]);
        assert_eq!(m.look(0), Look::Selected { adorner: false });
        assert!(m.is_open() && m.has_keyboard());
        // Left and Right go to the neighbour's menu with its first item.
        m.key(Key::Down);
        assert_eq!(m.menu_key(Key::Left, true), vec![Request::Open { index: 8, first: true }]);
        assert_eq!(m.menu_key(Key::Right, true), vec![Request::Open { index: 0, first: true }]);
        // A menu a press opened: Right moves on, Escape closes everything and the header keeps the keyboard.
        let mut m = MenuKeys::new(N);
        m.header_pressed(1);
        assert_eq!(m.menu_key(Key::Right, false), vec![Request::FocusBar, Request::Open { index: 2, first: true }]);
        let mut m = MenuKeys::new(N);
        m.header_pressed(1);
        assert_eq!(m.menu_key(Key::Escape, false), vec![Request::Close, Request::FocusBar]);
        assert!(!m.is_open());
        assert_eq!(m.focus(), Focus::Header(1));
        // Left closes a pressed menu and stays on its header.
        let mut m = MenuKeys::new(N);
        m.header_pressed(1);
        assert_eq!(m.menu_key(Key::Left, false), vec![Request::Close, Request::FocusBar]);
        assert_eq!(m.submenu(), None);
        assert_eq!(m.look(1), Look::Selected { adorner: false });
    }

    #[test]
    fn the_pointer_switches_open_menus_and_follows_in_the_mode() {
        let mut m = MenuKeys::new(N);
        m.header_pressed(0);
        assert_eq!(m.header_entered(3), vec![Request::FocusBar, Request::Open { index: 3, first: false }]);
        assert_eq!(m.submenu(), Some(3));
        assert_eq!(m.focus(), Focus::Header(3));
        // In the mode the header pointed at is selected and takes the keyboard: Down opens it.
        let mut m = MenuKeys::new(N);
        tap(&mut m);
        m.header_entered(2);
        assert_eq!(m.look(2), Look::Selected { adorner: false });
        assert_eq!(m.focus(), Focus::Header(2));
        m.header_left(2);
        assert_eq!(m.look(2), Look::Selected { adorner: false });
        assert_eq!(m.key(Key::Down).1, vec![Request::Open { index: 2, first: true }]);
    }

    #[test]
    fn an_item_of_a_pressed_menu_taking_the_keyboard_keeps_alt_from_closing_it() {
        let mut m = MenuKeys::new(N);
        m.header_pressed(0);
        m.menu_row_focused();
        assert!(m.alt_down(false).is_empty());
        assert_eq!(m.submenu(), Some(0));
        assert!(!m.has_keyboard());
        // Nothing open: nothing to focus.
        let mut m = MenuKeys::new(N);
        m.menu_row_focused();
        assert_eq!(m.focus(), Focus::Elsewhere);
    }

    #[test]
    fn an_item_run_closes_everything_and_gives_the_keyboard_back() {
        let mut m = MenuKeys::new(N);
        tap(&mut m);
        m.key(Key::Down);
        assert_eq!(m.menu_closed(), vec![Request::RestoreFocus]);
        assert!(!m.is_open() && !m.underlines());
        assert_eq!(m.focus(), Focus::Elsewhere);
    }

    #[test]
    fn deactivation_closes_the_menu_and_the_header_keeps_the_keyboard() {
        let mut m = MenuKeys::new(N);
        tap(&mut m);
        m.deactivated();
        assert!(!m.is_open() && !m.underlines());
        assert_eq!(m.focus(), Focus::Header(0));
    }

    #[test]
    fn a_hidden_menu_bar_lets_everything_go() {
        let mut m = MenuKeys::new(N);
        tap(&mut m);
        assert_eq!(m.hidden(), vec![Request::RestoreFocus]);
        assert!(!m.is_open() && !m.underlines() && !m.has_keyboard());
    }
}
