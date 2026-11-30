//! `MenuBuilder`: the title bar's main menu made from the command table ([`crate::commands`]), each submenu built
//! when it opens with the window's state then (`RefreshItems`: enabled, checked, the dynamic items). It works as the
//! Photo editor's menu bar does, which the C# Pixel editor shares the theme and look of.

use std::cell::RefCell;
use std::rc::Rc;

use gpui::{
    AnyWindowHandle, App, AppContext, Bounds, Context, Entity, InteractiveElement, IntoElement, MouseButton, MouseMoveEvent, ParentElement, Pixels,
    Styled, WeakEntity, Window, div, prelude::FluentBuilder, px,
};
use sharex_l10n::{pixel_editor as s, tr};
use sharex_photo_editor_ui::chrome;
use sharex_theme::photo_editor::{colors as c, metrics as m};
use sharex_ui::flyout::{FlyoutEntry, FlyoutMenu, Toggle};
use sharex_ui::hsla;

use crate::commands::{self, Dynamic, MENU_HEADERS, MenuNode};
use crate::window::PixelEditorWindow;

/// The open menu and where the headers are, for opening another one under the pointer.
#[derive(Default)]
pub(crate) struct MenuBarState {
    open: Option<(usize, Entity<FlyoutMenu>)>,
    headers: Rc<RefCell<Vec<Bounds<Pixels>>>>,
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
    /// which stays on the open header), with the open menu under its header.
    pub(crate) fn menu_bar(&mut self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let open = self.menu_bar.open.clone();
        let headers = MENU_HEADERS.iter().enumerate().map(|(i, &key)| {
            let is_open = open.as_ref().is_some_and(|(o, _)| *o == i);
            let store = self.menu_bar.headers.clone();
            div()
                .id(("px-menu", i))
                .relative()
                .h(px(m::MENU_HEADER_HEIGHT))
                .px(px(m::MENU_HEADER_PADDING_X))
                .rounded(px(m::MENU_HEADER_RADIUS))
                .flex()
                .items_center()
                .whitespace_nowrap()
                .text_color(hsla(c::TEXT))
                .hover(|s| s.bg(hsla(c::HOVER)))
                .when(is_open, |d| d.bg(hsla(c::HOVER)))
                .on_mouse_down(MouseButton::Left, cx.listener(move |v, _, window, cx| {
                    cx.stop_propagation();
                    v.open_menu_at(i, false, window, cx);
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
                .child(chrome::access_text(tr(key)).0)
                .when_some(open.as_ref().filter(|(o, _)| *o == i).map(|(_, menu)| menu.clone()), |d, menu| {
                    // The menu's top left on the header's bottom left.
                    d.child(div().absolute().top(px(m::MENU_HEADER_HEIGHT)).left_0().child(gpui::deferred(gpui::anchored().snap_to_window_with_margin(px(4.0)).child(menu)).with_priority(4)))
                })
        });
        div().flex_none().h(px(m::MENU_HEIGHT)).px(px(m::MENU_PADDING_X)).flex().items_center().children(headers)
    }

    /// Opens the menu under header `index` (closing it when it is the one open); from the keyboard (an access key)
    /// with its first enabled item selected.
    pub(crate) fn open_menu_at(&mut self, index: usize, keyboard: bool, window: &mut Window, cx: &mut Context<Self>) {
        // A tab menu of the dock goes as a main menu opens (the access keys reach the window past it).
        self.dock.menu = None;
        if self.menu_bar.open.as_ref().is_some_and(|(i, _)| *i == index) {
            self.close_menu(cx);
            return;
        }
        let menus = Rc::new(commands::main_menu());
        let weak = cx.entity().downgrade();
        let handle = window.window_handle();
        let first = keyboard.then(|| entries_of(self, &menus[index], &weak, handle).iter().position(|e| matches!(e, FlyoutEntry::Item(i) if i.enabled))).flatten();
        let look = chrome::menu_look(cx);
        let close = weak.clone();
        let menu = cx.new(move |_| {
            let menu = FlyoutMenu::new(
                format!("px-menu-{index}"),
                move |cx| menus.get(index).map(|nodes| entries(nodes, &weak, handle, cx)).unwrap_or_default(),
                move |_, cx| {
                    let _ = close.update(cx, |v, cx| v.close_menu(cx));
                },
            )
            .look(look)
            .priority(4);
            match first {
                Some(i) => menu.focused(i),
                None => menu,
            }
        });
        self.menu_bar.open = Some((index, menu));
        cx.notify();
    }

    pub(crate) fn close_menu(&mut self, cx: &mut Context<Self>) {
        if self.menu_bar.open.take().is_some() {
            cx.notify();
        }
    }

    /// Closes the menu while the window is being drawn (which draws it without the menu anyway).
    pub(crate) fn drop_menu(&mut self) {
        self.menu_bar.open = None;
    }

    pub(crate) fn menu_open(&self) -> bool {
        self.menu_bar.open.is_some()
    }

    /// The header at `point`, in window coordinates.
    fn header_at(&self, point: gpui::Point<Pixels>) -> Option<usize> {
        self.menu_bar.headers.borrow().iter().position(|b| b.contains(&point))
    }

    /// An access key opens its menu (`_File`: Alt+F), also from another open menu; the one already open stays open.
    /// Returns whether the key was one.
    pub(crate) fn menu_access_key(&mut self, keystroke: &gpui::Keystroke, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let k = &keystroke.modifiers;
        if !k.alt || k.control || k.shift || k.platform {
            return false;
        }
        let mut chars = keystroke.key.chars();
        let (Some(key), None) = (chars.next(), chars.next()) else { return false };
        let found = MENU_HEADERS.iter().position(|h| {
            let (text, at) = chrome::access_text(tr(*h));
            at.and_then(|at| text.chars().nth(at)).is_some_and(|c| c.to_lowercase().eq(key.to_lowercase()))
        });
        let Some(index) = found else { return false };
        if self.menu_bar.open.as_ref().is_none_or(|(i, _)| *i != index) {
            self.menu_bar.open = None;
            self.open_menu_at(index, true, window, cx);
        }
        true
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
                    // The layer also closes the menu when the window is deactivated: no press then.
                    let point = window.mouse_position();
                    let _ = close.update(cx, |v, cx| {
                        let pressed = window.is_window_active().then(|| v.header_at(point)).flatten();
                        match pressed {
                            Some(index) if v.menu_bar.open.as_ref().is_some_and(|(i, _)| *i != index) => {
                                v.menu_bar.open = None;
                                v.open_menu_at(index, false, window, cx);
                            }
                            _ => v.close_menu(cx),
                        }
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
                                        if let Some(index) = v.header_at(e.position)
                                            && v.menu_bar.open.as_ref().is_some_and(|(i, _)| *i != index)
                                        {
                                            v.menu_bar.open = None;
                                            v.open_menu_at(index, false, window, cx);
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
