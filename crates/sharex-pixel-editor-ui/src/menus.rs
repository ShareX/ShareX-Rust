//! `MenuBuilder`: the title bar's main menu made from the command table ([`crate::commands`]), each submenu built
//! when it opens with the window's state then (`RefreshItems`: enabled, checked, the dynamic items). It works as the
//! Photo editor's menu bar does, which the C# Pixel editor shares the theme and look of.

use std::cell::RefCell;
use std::rc::Rc;

use gpui::{
    AnyWindowHandle, App, AppContext, Bounds, Context, Entity, InteractiveElement, IntoElement, StatefulInteractiveElement, MouseButton, MouseMoveEvent, ParentElement, Pixels,
    Styled, WeakEntity, Window, div, prelude::FluentBuilder, px,
};
use sharex_l10n::{pixel_editor as s, tr};
use sharex_photo_editor_ui::chrome;
use sharex_theme::photo_editor::{colors as c, metrics as m};
use sharex_photo_editor_ui::menu_keys::{self, Focus, Look, MenuBarHost};
use sharex_ui::flyout::{FlyoutEntry, FlyoutMenu, Toggle};
use sharex_ui::hsla;

use crate::commands::{self, Dynamic, MENU_HEADERS, MenuNode};
use crate::window::PixelEditorWindow;

/// The open menu, where the headers are (for opening another one under the pointer), and the menu bar's keyboard
/// (Alt, the access keys and the headers' keyboard mode, #871).
pub(crate) struct MenuBarState {
    open: Option<(usize, Entity<FlyoutMenu>)>,
    headers: Rc<RefCell<Vec<Bounds<Pixels>>>>,
    pub(crate) keyboard: menu_keys::MenuBarKeyboard,
}

impl MenuBarState {
    pub(crate) fn new<T>(cx: &mut Context<T>) -> Self {
        Self { open: None, headers: Default::default(), keyboard: menu_keys::MenuBarKeyboard::new(MENU_HEADERS.len(), cx) }
    }
}

/// Who hears a key first, in the window's capture phase (`OnKeyDownTunnel`, before the focused element).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum KeyTurn {
    /// The focused element has the key first; the window's handler hears what it leaves.
    Later,
    /// The window's handler (the tools and the commands' shortcuts), then the menu bar and the open menu what it
    /// leaves.
    Window,
    /// Only the menu bar and the open menu: the window's tools and commands don't hear it.
    Menu,
}

/// The turn of `keystroke` while one of the editor's menus is in use (`menu`: the main menu, a context menu or a
/// flyout open, or a header of the menu bar selected from the keyboard), or while the window's handler comes first
/// (`window_first`: a splitter has the keyboard, or a header without a menu open and without its selected look).
///
/// The C# window's tunnel handler takes every key before an open menu, so Up and Down change the layer, Left and Right
/// the frame, Home and End go to the first and last frame and Enter plays, and the menu can't be worked from the
/// keyboard. Here the menu keeps its navigation keys (#872): Up, Down, Left, Right, Home, End, Page Up, Page Down,
/// Enter, Escape and Space, with Shift too (the menu takes Shift+Down as Down), but not with Ctrl, Alt or the platform
/// key, which are the window's shortcuts (Ctrl+S saves and Alt+Left moves the frame with the menu open, as in C#).
/// Tab isn't changed here (with the main menu open it toggles the panels, as in C#). A splitter with the keyboard still
/// hears only what the window leaves.
pub(crate) fn key_turn(menu: bool, window_first: bool, keystroke: &gpui::Keystroke) -> KeyTurn {
    let m = &keystroke.modifiers;
    let navigation = matches!(keystroke.key.as_str(), "up" | "down" | "left" | "right" | "home" | "end" | "pageup" | "pagedown" | "enter" | "escape" | "space");
    if menu && navigation && !(m.control || m.alt || m.platform) {
        KeyTurn::Menu
    } else if menu || window_first {
        KeyTurn::Window
    } else {
        KeyTurn::Later
    }
}

/// Whether the menu bar is in use from the keyboard: `Menu.IsOpen`, or a header with the keyboard drawn selected (an
/// access key that several headers share selects one without opening the menu bar).
pub(crate) fn bar_in_use(keys: &menu_keys::MenuKeys) -> bool {
    keys.is_open() || matches!(keys.focus(), Focus::Header(i) if keys.look(i) != Look::Normal)
}

/// Runs a command in the window after the menu's own update.
fn run(view: &WeakEntity<PixelEditorWindow>, window: AnyWindowHandle, id: &'static str) -> impl Fn(&mut App) + 'static {
    on(view, window, Rc::new(move |v, window, cx| v.execute(id, window, cx)))
}

/// A step run on the window from a menu item.
type Step = Rc<dyn Fn(&mut PixelEditorWindow, &mut Window, &mut Context<PixelEditorWindow>)>;

/// Runs `f` on the window after the menu's own update.
fn on(view: &WeakEntity<PixelEditorWindow>, window: AnyWindowHandle, f: Step) -> impl Fn(&mut App) + 'static {
    let view = view.clone();
    move |cx| {
        let (view, f) = (view.clone(), f.clone());
        cx.defer(move |cx| {
            let _ = window.update(cx, |_, window, cx| {
                let _ = view.update(cx, |v, cx| f(v, window, cx));
            });
        })
    }
}

/// The items of a menu level, with the window's state now.
fn entries(nodes: &[MenuNode], view: &WeakEntity<PixelEditorWindow>, window: AnyWindowHandle, cx: &App) -> Vec<FlyoutEntry> {
    let Some(editor) = view.upgrade() else { return Vec::new() };
    entries_of(editor.read(cx), nodes, view, window)
}

/// `CreateItem` for each node.
fn entries_of(editor: &PixelEditorWindow, nodes: &[MenuNode], view: &WeakEntity<PixelEditorWindow>, window: AnyWindowHandle) -> Vec<FlyoutEntry> {
    let host = editor.command_host();
    nodes
        .iter()
        .map(|node| match node {
            MenuNode::Separator => FlyoutEntry::Separator,
            MenuNode::Command(id) => {
                let Some(command) = commands::get(id) else { return FlyoutEntry::disabled(*id, "") };
                let mut entry = FlyoutEntry::item(command.text(), "", run(view, window, command.id)).enabled(commands::can_execute(id, &editor.editor, host));
                if let Some(gesture) = commands::menu_gesture(id, &editor.editor.settings) {
                    entry = entry.gesture(sharex_photo_editor_ui::commands::display(&gesture));
                }
                if let Some(checked) = commands::is_checked(id, &editor.editor) {
                    entry = entry.toggle(Toggle::CheckBox(checked));
                }
                entry
            }
            MenuNode::Submenu(header, children) => {
                let (children, view) = (children.clone(), view.clone());
                FlyoutEntry::parent(tr(*header), "", move |cx| entries(&children, &view, window, cx))
            }
            MenuNode::Dynamic(header, dynamic) => {
                let (dynamic, view) = (*dynamic, view.clone());
                FlyoutEntry::parent(tr(*header), "", move |cx| {
                    let items = view.upgrade().map(|e| dynamic_items(dynamic, e.read(cx), &view, window)).unwrap_or_default();
                    // `Menu_Empty`: a disabled item stands in when there is nothing.
                    if items.is_empty() { vec![FlyoutEntry::disabled(tr(s::Menu_Empty), "")] } else { items }
                })
            }
        })
        .collect()
}

/// The items made when a submenu opens (`MenuNode.Dynamic`).
fn dynamic_items(dynamic: Dynamic, editor: &PixelEditorWindow, view: &WeakEntity<PixelEditorWindow>, window: AnyWindowHandle) -> Vec<FlyoutEntry> {
    match dynamic {
        // `RecentFiles`: the first 12 that exist, by their paths.
        Dynamic::RecentFiles => editor
            .editor
            .settings
            .recent_files
            .iter()
            .filter(|p| std::path::Path::new(p).is_file())
            .take(12)
            .map(|path| {
                let open = std::path::PathBuf::from(path);
                FlyoutEntry::item(path.clone(), "", on(view, window, Rc::new(move |v, window, cx| v.open_file(&open, window, cx))))
            })
            .collect(),
        // `PanelItems`: each panel, checked while a group holds it; choosing it shows or closes it (`TogglePanel`).
        Dynamic::Panels => crate::panels::PANELS
            .iter()
            .map(|&(id, _)| {
                let visible = sharex_photo_editor_ui::dock::is_visible(&editor.dock.layout, id);
                FlyoutEntry::item(crate::panels::title(id), "", on(view, window, Rc::new(move |v, _, cx| v.toggle_panel(id, cx)))).toggle(Toggle::CheckBox(visible))
            })
            .collect(),
    }
}

impl PixelEditorWindow {
    /// The menu headers (`Menu > MenuItem` of the Photo editor theme: 24 high, 9,3 padding, radius 3, the hover fill,
    /// which stays on the open header; selected from the keyboard, Fluent's pointer-over fill and white text), with
    /// the open menu under its header.
    pub(crate) fn menu_bar(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let open = self.menu_bar.open.clone();
        let keys = &self.menu_bar.keyboard.keys;
        let underlines = keys.underlines();
        let focus_colors = sharex_ui::focus::focus_colors(&sharex_theme::photo_editor::palette(&sharex_ui::Theme::get(cx).palette));
        let looks: Vec<(Look, bool)> = (0..MENU_HEADERS.len()).map(|i| (keys.look(i), keys.focus() == Focus::Header(i) && keys.submenu().is_none())).collect();
        let headers = looks.into_iter().enumerate().map(|(i, (look, keyboard))| {
            let key = MENU_HEADERS[i];
            let store = self.menu_bar.headers.clone();
            let (fill, text) = menu_keys::header_colors(look);
            let header = div()
                .id(("px-menu", i))
                .relative()
                .h(px(m::MENU_HEADER_HEIGHT))
                // `Padding="9,3"`, rounded to device pixels as Avalonia rounds a thickness (13.5 is 14 at 150%, #1087).
                .px(px(sharex_ui::layout_round::round(m::MENU_HEADER_PADDING_X, window.scale_factor())))
                .rounded(px(m::MENU_HEADER_RADIUS))
                .flex()
                .items_center()
                .whitespace_nowrap()
                .text_color(hsla(text))
                .when_some(fill, |d, fill| d.bg(hsla(fill)))
                .hover(|s| s.bg(hsla(c::HOVER)));
            let header = sharex_ui::a11y::MenuItemA11y::new(chrome::access_text(tr(key)).0, None, Some(look == Look::Open), None, keyboard).apply(header);
            let header = if matches!(look, Look::Selected { adorner: true }) { sharex_ui::focus::adorn(header, focus_colors.0, focus_colors.1) } else { header };
            header
                .on_hover(cx.listener(move |v, hovered: &bool, window, cx| {
                    if *hovered {
                        v.header_entered(i, window, cx);
                    } else {
                        v.menu_bar.keyboard.keys.header_left(i);
                        cx.notify();
                    }
                }))
                .on_mouse_down(MouseButton::Left, cx.listener(move |v, _, window, cx| {
                    cx.stop_propagation();
                    let requests = v.menu_bar.keyboard.keys.header_pressed(i);
                    menu_keys::apply(v, requests, window, cx);
                }))
                .child(
                    gpui::canvas(
                        move |bounds, _, _| {
                            let mut headers = store.borrow_mut();
                            if headers.len() <= i {
                                headers.resize(i + 1, Bounds::default());
                            }
                            headers[i] = bounds;
                        },
                        |_, _, _, _| {},
                    )
                    .absolute()
                    .inset_0(),
                )
                .child(menu_keys::header_label(tr(key), underlines, text, window, cx))
                .when_some(open.as_ref().filter(|(o, _)| *o == i).map(|(_, menu)| menu.clone()), |d, menu| {
                    // The menu's top left on the header's bottom left.
                    d.child(div().absolute().top(px(m::MENU_HEADER_HEIGHT)).left_0().child(gpui::deferred(gpui::anchored().snap_to_window_with_margin(px(4.0)).child(menu)).with_priority(4)))
                })
        });
        // The menu bar holds the keyboard while a header has it (`Menu > MenuItem` focused), so the keys come through
        // the window's handlers to it.
        sharex_ui::a11y::menu(div().id("px-menu-bar").track_focus(&self.menu_bar.keyboard.focus))
            .flex_none()
            // A height rounds up to device pixels in Avalonia (32.5 is 33 at 125%, #1087).
            .h(px(sharex_ui::layout_round::round_up(m::MENU_HEIGHT, window.scale_factor())))
            .px(px(m::MENU_PADDING_X))
            .flex()
            .items_center()
            .children(headers)
    }

    /// The pointer moved onto header `index`: while a menu is open that header's opens (`Menu`'s behaviour); while the
    /// menu bar is in use it is selected.
    fn header_entered(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let requests = self.menu_bar.keyboard.keys.header_entered(index);
        menu_keys::apply(self, requests, window, cx);
        cx.notify();
    }

    /// Closes the open menu from elsewhere (the command palette opening).
    pub(crate) fn close_menu(&mut self, cx: &mut Context<Self>) {
        let _ = self.menu_bar.keyboard.keys.menu_closed();
        if self.menu_bar.open.take().is_some() {
            cx.notify();
        }
    }

    /// The menu bar is gone while the window is being drawn (full screen hides the title bar), which draws it without
    /// the menu anyway.
    pub(crate) fn drop_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.menu_bar.open = None;
        self.menu_bar.headers.borrow_mut().clear();
        let requests = self.menu_bar.keyboard.keys.hidden();
        if !requests.is_empty() {
            cx.defer_in(window, move |v, window, cx| menu_keys::apply(v, requests, window, cx));
        }
    }

    pub(crate) fn menu_open(&self) -> bool {
        self.menu_bar.open.is_some()
    }

    /// Whether one of the editor's menus is in use: the main menu open or the menu bar in use from the keyboard (a
    /// header selected), or a context menu or flyout with the focus. A header can keep the keyboard without either
    /// once its menu closed (an item clicked, Escape on a menu opened by a press): nothing shows then, so the window's
    /// keys work as without a menu.
    pub(crate) fn menu_in_use(&self, window: &Window) -> bool {
        self.menu_open() || bar_in_use(&self.menu_bar.keyboard.keys) || sharex_ui::flyout::has_focus(window)
    }

    /// Tells the menu bar whether the open menu's own items have the keyboard.
    pub(crate) fn sync_menu_focus(&mut self, cx: &App) {
        let open = self.menu_bar.open.as_ref().map(|(_, m)| m.clone());
        menu_keys::sync_menu_focus(self, open.as_ref(), cx);
    }

    /// Whether a header has the keyboard (the menu bar's keyboard mode, or a header pressed).
    pub(crate) fn menu_bar_has_keyboard(&self) -> bool {
        self.menu_bar.keyboard.keys.has_keyboard()
    }

    /// The header at `point`, in window coordinates.
    fn header_at(&self, point: gpui::Point<Pixels>) -> Option<usize> {
        self.menu_bar.headers.borrow().iter().position(|b| b.contains(&point))
    }

    /// Whether the point is on a header or in the open menu (`Menu.IsLogicalAncestorOf` for a press).
    fn in_menu(&self, point: gpui::Point<Pixels>, cx: &App) -> bool {
        self.header_at(point).is_some() || self.menu_bar.open.as_ref().is_some_and(|(_, m)| m.read(cx).contains(point, cx))
    }

    /// A press anywhere in the window, before anything handles it (`OnPreviewPointerPressed` hides the access keys,
    /// `RootPointerPressed` ends the menu bar's use when the press is outside it).
    pub(crate) fn menu_press(&mut self, position: gpui::Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let in_menu = self.in_menu(position, cx);
        let requests = self.menu_bar.keyboard.keys.pointer_down(in_menu);
        menu_keys::apply(self, requests, window, cx);
        // The press goes on; what it lands on takes the keyboard if it takes any, else the window does.
        if !in_menu && self.menu_bar.keyboard.focus.is_focused(window) {
            window.focus(&self.focus, cx);
        }
        cx.notify();
    }

    /// An access key (`_File`: Alt+F), as the menu bar's state says: with Alt, or without while the menu bar is in
    /// use; not from a menu opened from the keyboard. Returns whether the key was one.
    pub(crate) fn menu_access_key(&mut self, keystroke: &gpui::Keystroke, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let k = &keystroke.modifiers;
        if k.platform {
            return false;
        }
        let headers: Vec<&str> = MENU_HEADERS.iter().map(|h| tr(*h)).collect();
        let matches = menu_keys::access_matches(&keystroke.key, &headers);
        let (taken, requests) = self.menu_bar.keyboard.keys.access_key(k.alt, k.control, &matches);
        menu_keys::apply(self, requests, window, cx);
        taken
    }

    /// What the window's handler left of a key: the header that has the keyboard (`DefaultMenuInteractionHandler`),
    /// then the access keys. Returns whether it was taken.
    pub(crate) fn menu_bar_key(&mut self, keystroke: &gpui::Keystroke, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.menu_bar.keyboard.keys.has_keyboard()
            && let Some(key) = menu_keys::Key::from_name(&keystroke.key)
        {
            let (taken, requests) = self.menu_bar.keyboard.keys.key(key);
            menu_keys::apply(self, requests, window, cx);
            if taken {
                return true;
            }
        }
        self.menu_access_key(keystroke, window, cx)
    }

    /// While a menu is open: a press outside it closes it and goes no further (a press on another header opens that
    /// menu), and the pointer moving onto another header opens that one (`Menu`'s behaviour).
    pub(crate) fn menu_layer(&mut self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        self.menu_bar.open.as_ref()?;
        let (close, hover) = (cx.entity().downgrade(), cx.entity().downgrade());
        Some(
            div()
                .absolute()
                .inset_0()
                .child(sharex_ui::flyout::dismiss_layer(sharex_ui::dismiss::Kind::Popup, move |window, cx| {
                    // The layer also closes the menu when the window is deactivated: no press then. A press outside
                    // closed it already (`menu_press`).
                    let point = window.mouse_position();
                    let _ = close.update(cx, |v, cx| {
                        let requests = if !window.is_window_active() {
                            v.menu_bar.keyboard.keys.deactivated()
                        } else if let Some(index) = v.header_at(point) {
                            v.menu_bar.keyboard.keys.header_pressed(index)
                        } else {
                            v.menu_bar.keyboard.keys.pointer_down(false)
                        };
                        menu_keys::apply(v, requests, window, cx);
                    });
                }))
                .child(
                    gpui::canvas(
                        |_, _, _| (),
                        move |_, _, window, _| {
                            let hover = hover.clone();
                            window.on_mouse_event(move |e: &MouseMoveEvent, phase, window, cx| {
                                if phase == gpui::DispatchPhase::Bubble {
                                    let _ = hover.update(cx, |v, cx| {
                                        if let Some(index) = v.header_at(e.position) {
                                            v.header_entered(index, window, cx);
                                        }
                                    });
                                }
                            });
                        },
                    )
                    .absolute()
                    .size_0(),
                ),
        )
    }
}

impl MenuBarHost for PixelEditorWindow {
    fn menu_bar_keyboard(&mut self) -> &mut menu_keys::MenuBarKeyboard {
        &mut self.menu_bar.keyboard
    }

    /// Opens the menu under header `index`; from the keyboard with its first enabled item selected.
    fn show_menu(&mut self, index: usize, first: bool, window: &mut Window, cx: &mut Context<Self>) {
        // A tab menu of the dock goes as a main menu opens (the access keys reach the window past it).
        self.dock.menu = None;
        let menus = Rc::new(commands::main_menu());
        let weak = cx.entity().downgrade();
        let handle = window.window_handle();
        let first = first.then(|| entries_of(self, &menus[index], &weak, handle).iter().position(|e| matches!(e, FlyoutEntry::Item(i) if i.enabled))).flatten();
        let look = chrome::menu_look(cx);
        let (close, hook) = (weak.clone(), weak.clone());
        let menu = cx.new(move |_| {
            let menu = FlyoutMenu::new(
                format!("px-menu-{index}"),
                move |cx| menus.get(index).map(|nodes| entries(nodes, &weak, handle, cx)).unwrap_or_default(),
                move |window, cx| {
                    // An item ran: the keyboard the menu had goes back.
                    let _ = close.update(cx, |v, cx| {
                        v.menu_bar.open = None;
                        let requests = v.menu_bar.keyboard.keys.menu_closed();
                        menu_keys::apply(v, requests, window, cx);
                        cx.notify();
                    });
                },
            )
            .look(look)
            .menu_bar(menu_keys::menu_hook(hook, handle))
            .priority(4);
            match first {
                Some(i) => menu.focused(i),
                None => menu,
            }
        });
        self.menu_bar.open = Some((index, menu));
        cx.notify();
    }

    fn hide_menu(&mut self, cx: &mut Context<Self>) {
        if self.menu_bar.open.take().is_some() {
            cx.notify();
        }
    }

    fn root_focus(&self) -> gpui::FocusHandle {
        self.focus.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::{KeyTurn, key_turn};
    use gpui::Keystroke;
    use sharex_pixel_editor::settings::EditorSettings;

    fn k(s: &'static str) -> Keystroke {
        Keystroke::parse(s).unwrap()
    }

    /// The command a key runs in the window, as `key_down_capture` and `key_down` route it with the default
    /// shortcuts: none when the menu keeps the key.
    fn command(menu: bool, key: &'static str) -> Option<&'static str> {
        let k = k(key);
        if key_turn(menu, false, &k) == KeyTurn::Menu {
            return None;
        }
        let m = &k.modifiers;
        crate::commands::find_by(&EditorSettings::default(), |g| sharex_photo_editor_ui::commands::matches(g, &k.key, m.control, m.shift, m.alt, m.platform)).map(|c| c.id)
    }

    #[test]
    fn an_open_menu_keeps_its_navigation_keys_from_the_commands() {
        // No menu: the keys run their commands, as before (#872).
        let before = [("up", "layer.above"), ("down", "layer.below"), ("left", "frame.previous"), ("right", "frame.next"), ("enter", "frame.play"), ("home", "frame.first"), ("end", "frame.last"), ("ctrl-s", "file.save")];
        for (key, id) in before {
            assert_eq!(command(false, key), Some(id), "{key} without a menu");
        }
        // A menu open: the layer and the frame stay, Enter doesn't play, and the menu has the keys.
        for key in ["up", "down", "left", "right", "enter", "home", "end", "pageup", "pagedown", "escape", "space", "shift-down"] {
            assert_eq!(key_turn(true, false, &k(key)), KeyTurn::Menu, "{key}");
            assert_eq!(command(true, key), None, "{key} with a menu open");
        }
        // The other shortcuts still run with the menu open, as in C#: Ctrl+S saves, Alt+Left moves the frame, and the
        // Ctrl+Shift arrows shift the pixels.
        assert_eq!(command(true, "ctrl-s"), Some("file.save"));
        assert_eq!(command(true, "alt-left"), Some("frame.moveLeft"));
        assert_eq!(command(true, "ctrl-shift-up"), Some("edit.shiftUp"));
        assert_eq!(key_turn(true, false, &k("ctrl-s")), KeyTurn::Window);
        assert_eq!(key_turn(true, false, &k("tab")), KeyTurn::Window);
        assert_eq!(key_turn(true, false, &k("b")), KeyTurn::Window);
    }

    #[test]
    fn a_header_left_with_the_keyboard_after_its_menu_closed_leaves_the_keys_to_the_window() {
        use sharex_photo_editor_ui::menu_keys::MenuKeys;
        // A menu opened by a press on its header, closed by a click on an item: the header keeps the keyboard, but
        // nothing shows, so the menu bar isn't in use and Down changes the layer as without a menu.
        let mut keys = MenuKeys::new(crate::commands::MENU_HEADERS.len());
        let _ = keys.header_pressed(0);
        assert!(keys.is_open());
        let _ = keys.menu_closed();
        assert!(keys.has_keyboard() && !keys.is_open());
        assert!(!super::bar_in_use(&keys));
        assert_eq!(key_turn(super::bar_in_use(&keys), keys.has_keyboard(), &k("down")), KeyTurn::Window);
        assert_eq!(command(false, "down"), Some("layer.below"));

        // An access key two headers share selects the next one without opening the menu bar (French: Alt+A for
        // Affichage and Aide): the header shows selected, so it keeps Down, which opens its menu.
        let mut keys = MenuKeys::new(crate::commands::MENU_HEADERS.len());
        let (taken, _) = keys.access_key(true, false, &[7, 8]);
        assert!(taken && !keys.is_open() && super::bar_in_use(&keys));
        assert_eq!(key_turn(super::bar_in_use(&keys), keys.has_keyboard(), &k("down")), KeyTurn::Menu);
    }

    #[test]
    fn keys_wait_for_the_focused_element_without_a_menu() {
        for key in ["up", "enter", "ctrl-s", "b", "space"] {
            assert_eq!(key_turn(false, false, &k(key)), KeyTurn::Later, "{key}");
        }
        // A splitter with the keyboard still hears only what the window leaves, navigation keys too.
        for key in ["up", "down", "left", "enter", "ctrl-s"] {
            assert_eq!(key_turn(false, true, &k(key)), KeyTurn::Window, "{key}");
        }
    }
}
