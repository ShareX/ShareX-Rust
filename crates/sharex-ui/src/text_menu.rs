//! The context flyout of every text box: Fluent's `DefaultTextBoxContextFlyout`, which `TextBox`'s theme sets as its
//! `ContextFlyout`, or the ShareX `ContextMenu` of variables a few text boxes set instead (`textBox.ContextMenu = menu`).
//!
//! What the C# app does (Avalonia 12.1.6 and Fluent, decompiled):
//! - The flyout is a `MenuFlyout` (`ShowMode` `Standard`) with Cut, Copy and Paste (`StringTextFlyoutCutText` and the
//!   others, which Avalonia does not translate), no icons, each with its gesture (`TextBox.CutGesture` and the others).
//!   Cut is enabled by `CanCut`, Copy by `CanCopy` and Paste by `CanPaste` (`TextBox.UpdateCommandStates`): Copy needs a
//!   selection in a box that isn't a password box, Cut that and a box that isn't read-only, Paste only a box that isn't
//!   read-only (the clipboard isn't looked at).
//! - A right-click opens it on the release (`Control.OnPointerReleased` raises `ContextRequested`) with its top left at
//!   the pointer (`PlacementMode.Pointer`). `TextBox` handles only the left button, so a right-click moves neither the
//!   caret nor the selection.
//! - The keyboard opens it on the release of the menu key (`OpenContextMenu`), or Shift+F10 on Windows (which the
//!   Windows platform adds; X11 and macOS keep the default), placed against the box (`PlacementMode.Bottom`), for a
//!   `ContextMenu` too.
//! - A disabled box gets no pointer or keyboard input, so it has no flyout.
//!
//! GPUI Kit's `Input` and `Textarea` show the operating system's menu from their state's context menu handler, which
//! they set again on every render; only the element's `context_menu` builder replaces it. [`input`] and [`textarea`]
//! wrap a built element: they set that builder to open this flyout instead, and draw it. The wrapper takes no room of
//! its own: its layout is the text box's.

use crate::flyout::{FlyoutEntry, FlyoutMenu};
use gpui::base::input::{InputBaseState, InputModeKind};
use gpui::component::input::{Input, InputState, Textarea, TextareaState};
use gpui::{
    point, px, size, AnyElement, App, AppContext as _, AvailableSpace, Bounds, DispatchPhase, Element, ElementId, Entity,
    FocusHandle, Focusable as _, GlobalElementId, InspectorElementId, InteractiveElement as _,
    IntoElement, KeyUpEvent, LayoutId, MouseButton, MouseDownEvent, ParentElement as _, Pixels, Point, Styled as _,
    Window,
};
use std::ops::Range;
use std::rc::Rc;

/// Above the window's own popups, as the scroll bar menu: the flyout is a popup over everything in the window.
const MENU_PRIORITY: usize = 50;

/// What a text box is when its flyout opens: what decides which items are enabled.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BoxState {
    pub readonly: bool,
    /// A password box (`PasswordChar` set; GPUI's masked input).
    pub password: bool,
    pub has_selection: bool,
}

/// An item of the flyout.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    Cut,
    Copy,
    Paste,
}

impl Command {
    /// The items in their order.
    pub const ALL: [Command; 3] = [Command::Cut, Command::Copy, Command::Paste];

    /// `StringTextFlyoutCutText`, `StringTextFlyoutCopyText` and `StringTextFlyoutPasteText`: Avalonia does not
    /// translate them, and ShareX doesn't override them.
    pub fn label(self) -> &'static str {
        match self {
            Command::Cut => "Cut",
            Command::Copy => "Copy",
            Command::Paste => "Paste",
        }
    }

    /// `TextBox.CutGesture`, `CopyGesture` and `PasteGesture` as the item shows them.
    pub fn gesture(self, mac: bool) -> &'static str {
        match (self, mac) {
            (Command::Cut, false) => "Ctrl+X",
            (Command::Copy, false) => "Ctrl+C",
            (Command::Paste, false) => "Ctrl+V",
            (Command::Cut, true) => "\u{2318}X",
            (Command::Copy, true) => "\u{2318}C",
            (Command::Paste, true) => "\u{2318}V",
        }
    }

    /// `CanCut`, `CanCopy` and `CanPaste` (`TextBox.UpdateCommandStates`).
    pub fn enabled(self, s: BoxState) -> bool {
        let can_copy = !s.password && s.has_selection;
        match self {
            Command::Cut => can_copy && !s.readonly,
            Command::Copy => can_copy,
            Command::Paste => !s.readonly,
        }
    }
}

/// The item the flyout focuses when it opens: the first enabled one (`MenuFlyoutPresenter` focuses its first focusable
/// item; a disabled item can't take the focus). None when every item is disabled.
pub fn first_enabled(s: BoxState) -> Option<usize> {
    Command::ALL.iter().position(|c| c.enabled(s))
}

/// Whether a key release opens the flyout from the keyboard (`OpenContextMenu`): the menu key, or Shift+F10 on
/// Windows.
pub fn opens_from_keyboard(key: &str, m: &gpui::Modifiers, windows: bool) -> bool {
    let none = !m.control && !m.alt && !m.platform && !m.function;
    match key {
        "menu" => none && !m.shift,
        "f10" => windows && none && m.shift,
        _ => false,
    }
}

/// Where a flyout opened from the keyboard goes (`PlacementMode.Bottom`): below the box, centred on it.
pub fn keyboard_position(text_box: Bounds<Pixels>, menu_width: Pixels) -> Point<Pixels> {
    point(text_box.center().x - menu_width / 2.0, text_box.bottom())
}

/// Where the flyout opens from: the pointer puts its top left at the pointer, the keyboard places it against the box.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Origin {
    Pointer(Point<Pixels>),
    Keyboard,
}

/// Builds the menu a box shows instead of Cut, Copy and Paste, given the window it opens in.
type Variables = Rc<dyn Fn(gpui::AnyWindowHandle, &App) -> Vec<FlyoutEntry>>;

/// The caret and selection: the selected range, and whether the caret is at its start.
type Selection = (Range<usize>, bool);

/// A text box as it is now.
#[derive(Clone, Default)]
struct Snapshot {
    state: BoxState,
    disabled: bool,
    selection: Selection,
}

/// What the wrapper needs from the text box's state, whichever kind it is. It holds the state weakly: the state keeps
/// the `context_menu` builder that holds this.
#[derive(Clone)]
struct Target {
    focus: Rc<dyn Fn(&App) -> Option<FocusHandle>>,
    snapshot: Rc<dyn Fn(&App) -> Option<Snapshot>>,
    select: Rc<dyn Fn(Selection, &mut App)>,
    keep_selection: Rc<dyn Fn(Option<FocusHandle>, &mut App)>,
    entity: gpui::EntityId,
}

impl Target {
    fn new<M: InputModeKind>(state: &Entity<InputBaseState<M>>) -> Self {
        let (focus, read, select, keep) = (state.downgrade(), state.downgrade(), state.downgrade(), state.downgrade());
        Target {
            focus: Rc::new(move |cx| focus.upgrade().map(|s| s.read(cx).focus_handle(cx))),
            snapshot: Rc::new(move |cx| {
                read.upgrade().map(|s| {
                    let s = s.read(cx);
                    let range = s.selected_range();
                    let caps = s.context_menu_capabilities();
                    Snapshot {
                        state: BoxState { readonly: caps.is_readonly(), password: caps.is_masked(), has_selection: !range.is_empty() },
                        disabled: caps.is_disabled(),
                        selection: (range, s.is_selection_reversed()),
                    }
                })
            }),
            select: Rc::new(move |(range, reversed), cx| {
                let _ = select.update(cx, |s, cx| s.set_selected_range_with_direction(range, reversed, cx));
            }),
            keep_selection: Rc::new(move |focus, cx| {
                let _ = keep.update(cx, |s, cx| s.set_selection_focus(focus, cx));
            }),
            entity: state.entity_id(),
        }
    }
}

/// The open flyout of one text box, and the caret and selection it had when a right-press began.
#[derive(Default)]
pub struct Slot {
    menu: Option<(Point<Pixels>, Entity<FlyoutMenu>)>,
    pressed: Option<Selection>,
    bounds: Option<Bounds<Pixels>>,
}

/// A text box with ShareX's context flyout: [`input`] or [`textarea`].
pub struct TextBoxMenu {
    child: Option<Box<dyn FnOnce(Rc<dyn Fn(&mut Window, &mut App)>) -> AnyElement>>,
    element: Option<AnyElement>,
    target: Target,
    variables: Option<Variables>,
}

/// An `Input` with the text box flyout.
pub fn input(input: Input, state: &Entity<InputState>) -> TextBoxMenu {
    TextBoxMenu::new(Target::new(state), move |open| {
        input
            .context_menu(move |menu, window, cx| {
                open(window, cx);
                // The empty native menu isn't shown.
                menu
            })
            .into_any_element()
    })
}

/// A `Textarea` with the text box flyout.
pub fn textarea(textarea: Textarea, state: &Entity<TextareaState>) -> TextBoxMenu {
    TextBoxMenu::new(Target::new(state), move |open| {
        textarea
            .context_menu(move |menu, window, cx| {
                open(window, cx);
                menu
            })
            .into_any_element()
    })
}

impl TextBoxMenu {
    fn new(target: Target, child: impl FnOnce(Rc<dyn Fn(&mut Window, &mut App)>) -> AnyElement + 'static) -> Self {
        TextBoxMenu { child: Some(Box::new(child)), element: None, target, variables: None }
    }

    /// Shows this menu instead of Cut, Copy and Paste: a ShareX `ContextMenu` of variables set as the box's
    /// `ContextMenu` in C#. Its items insert their text themselves; they get the window the menu opened in.
    pub fn variables(mut self, entries: impl Fn(gpui::AnyWindowHandle, &App) -> Vec<FlyoutEntry> + 'static) -> Self {
        self.variables = Some(Rc::new(entries));
        self
    }
}

impl IntoElement for TextBoxMenu {
    type Element = Self;

    fn into_element(self) -> Self {
        self
    }
}

/// Opens the flyout of `target` from `origin`.
fn open(slot: &Entity<Slot>, target: &Target, variables: Option<&Variables>, origin: Origin, view: gpui::EntityId, window: &mut Window, cx: &mut App) {
    // A right-press moved the caret to the pointer, or collapsed a selection it was outside of; `TextBox` leaves both.
    if let Origin::Pointer(_) = origin
        && let Some(selection) = slot.update(cx, |s, _| s.pressed.take())
        && (target.snapshot)(cx).is_some_and(|now| now.selection != selection)
    {
        (target.select)(selection, cx);
    }
    let (Some(now), Some(own)) = ((target.snapshot)(cx), (target.focus)(cx)) else { return };
    let close_slot = slot.downgrade();
    let on_close = move |_: &mut Window, cx: &mut App| {
        let _ = close_slot.update(cx, |s, _| s.menu = None);
        cx.notify(view);
    };
    let id = gpui::SharedString::from(format!("text-box-menu-{}", target.entity.as_u64()));
    let menu = match variables {
        Some(entries) => {
            let (entries, handle) = (entries.clone(), window.window_handle());
            cx.new(|_| FlyoutMenu::context(id, move |cx| entries(handle, cx), on_close))
        }
        None => {
            let state = now.state;
            let mac = cx.platform_info().is_mac();
            let handle = window.window_handle();
            let entries: Vec<FlyoutEntry> = Command::ALL
                .iter()
                .map(|&command| {
                    let focus = own.clone();
                    FlyoutEntry::item(command.label(), "", move |cx| run(command, focus.clone(), handle, cx))
                        .enabled(command.enabled(state))
                        .gesture(command.gesture(mac))
                })
                .collect();
            let first = first_enabled(state);
            cx.new(|_| {
                let menu = FlyoutMenu::menu_flyout(id, move |_| entries.clone(), on_close);
                match first {
                    Some(index) => menu.focused(index),
                    None => menu,
                }
            })
        }
    };
    // The menu takes the keyboard now, so the text box sees where the focus went and keeps its selection showing
    // while the menu has it (as `TextBox.OnLostFocus` keeps it while its flyout is open).
    menu.update(cx, |menu, cx| menu.take_focus(window, cx));
    let menu_focus = window.focused(cx).filter(|f| *f != own);
    (target.keep_selection)(menu_focus, cx);
    let position = match origin {
        Origin::Pointer(position) => position,
        Origin::Keyboard => {
            let width = menu.read(cx).size(cx).width;
            slot.read(cx).bounds.map_or_else(|| window.mouse_position(), |b| keyboard_position(b, width))
        }
    };
    slot.update(cx, |s, _| s.menu = Some((position, menu)));
    cx.notify(view);
}

/// Runs an item on the text box once the click is handled (menu actions get no window): the box gets the focus back,
/// as the flyout gives it back when it closes, and runs the command as its own key would.
fn run(command: Command, focus: FocusHandle, handle: gpui::AnyWindowHandle, cx: &mut App) {
    cx.defer(move |cx| {
        let _ = handle.update(cx, |_, window, cx| {
            window.focus(&focus, cx);
            let action: Box<dyn gpui::Action> = match command {
                Command::Cut => Box::new(gpui::base::input::Cut),
                Command::Copy => Box::new(gpui::base::input::Copy),
                Command::Paste => Box::new(gpui::base::input::Paste),
            };
            window.dispatch_action(action, cx);
        });
    });
}

/// The open flyout over a window-wide layer that closes it on a press of either button outside it (a popup's light
/// dismiss), as the scroll bar menu draws its own.
fn menu_layer(position: Point<Pixels>, menu: Entity<FlyoutMenu>, slot: gpui::WeakEntity<Slot>, view: gpui::EntityId, window: &Window) -> AnyElement {
    let viewport = window.viewport_size();
    let close = move |_: &MouseDownEvent, _: &mut Window, cx: &mut App| {
        cx.stop_propagation();
        let _ = slot.update(cx, |s, _| s.menu = None);
        cx.notify(view);
    };
    gpui::div()
        .child(
            gpui::deferred(
                gpui::anchored().position(point(px(0.0), px(0.0))).child(
                    gpui::div()
                        .id("text-box-menu-dismiss")
                        .w(viewport.width)
                        .h(viewport.height)
                        .occlude()
                        .on_mouse_down(MouseButton::Left, close.clone())
                        .on_mouse_down(MouseButton::Right, close),
                ),
            )
            .with_priority(MENU_PRIORITY - 1),
        )
        // Flipped or pushed in where it doesn't fit, as a popup is.
        .child(gpui::deferred(gpui::anchored().position(position).snap_to_window_with_margin(px(4.0)).child(menu)).with_priority(MENU_PRIORITY))
        .into_any_element()
}

pub struct Prepaint {
    slot: Entity<Slot>,
    bounds: Bounds<Pixels>,
    layer: Option<AnyElement>,
}

impl Element for TextBoxMenu {
    type RequestLayoutState = Entity<Slot>;
    type PrepaintState = Prepaint;

    fn id(&self) -> Option<ElementId> {
        Some(ElementId::NamedInteger("sharex-text-box-menu".into(), self.target.entity.as_u64()))
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, window: &mut Window, cx: &mut App) -> (LayoutId, Entity<Slot>) {
        let slot = window.use_state(cx, |_, _| Slot::default());
        let view = window.current_view();
        let (weak, target, variables) = (slot.downgrade(), self.target.clone(), self.variables.clone());
        let open_menu: Rc<dyn Fn(&mut Window, &mut App)> = Rc::new(move |window, cx| {
            let Some(slot) = weak.upgrade() else { return };
            open(&slot, &target, variables.as_ref(), Origin::Pointer(window.mouse_position()), view, window, cx);
        });
        let build = self.child.take().expect("a text box is laid out once");
        let mut element = build(open_menu);
        // The text box's own layout: the wrapper adds nothing to it.
        let layout_id = element.request_layout(window, cx);
        self.element = Some(element);
        (layout_id, slot)
    }

    fn prepaint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, bounds: Bounds<Pixels>, slot: &mut Entity<Slot>, window: &mut Window, cx: &mut App) -> Prepaint {
        if let Some(element) = &mut self.element {
            element.prepaint(window, cx);
        }
        slot.update(cx, |s, _| s.bounds = Some(bounds));
        let view = window.current_view();
        let layer = slot.read(cx).menu.clone().map(|(position, menu)| {
            let mut layer = menu_layer(position, menu, slot.downgrade(), view, window);
            layer.prepaint_as_root(point(px(0.0), px(0.0)), size(AvailableSpace::MinContent, AvailableSpace::MinContent), window, cx);
            layer
        });
        Prepaint { slot: slot.clone(), bounds, layer }
    }

    fn paint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, _: Bounds<Pixels>, _: &mut Entity<Slot>, p: &mut Prepaint, window: &mut Window, cx: &mut App) {
        // The listeners go first, on this element's dispatch node: painting a child moves the active node into it,
        // where the text box's focus path doesn't pass.
        let view = window.current_view();
        // Before the text box handles a right-press (it moves the caret there, or collapses a selection the press is
        // outside of), keep the caret and selection to put back when the flyout opens.
        // A press while the flyout is open goes to its dismiss layer, not to the text box.
        let (slot, bounds, target) = (p.slot.downgrade(), p.bounds, self.target.clone());
        window.on_mouse_event(move |e: &MouseDownEvent, phase, _, cx| {
            if phase != DispatchPhase::Capture || e.button != MouseButton::Right || !bounds.contains(&e.position) {
                return;
            }
            let Some(now) = (target.snapshot)(cx) else { return };
            let _ = slot.update(cx, |s, _| {
                if s.menu.is_none() {
                    s.pressed = Some(now.selection);
                }
            });
        });
        let (slot, target, variables) = (p.slot.downgrade(), self.target.clone(), self.variables.clone());
        window.on_key_event(move |e: &KeyUpEvent, phase, window, cx| {
            if phase != DispatchPhase::Bubble || !opens_from_keyboard(&e.keystroke.key, &e.keystroke.modifiers, cx.platform_info().os == gpui::OperatingSystem::Windows) || !(target.focus)(cx).is_some_and(|f| f.is_focused(window)) {
                return;
            }
            // A box disabled while it has the focus keeps it, but takes no input.
            if (target.snapshot)(cx).is_none_or(|now| now.disabled) {
                return;
            }
            let Some(slot) = slot.upgrade() else { return };
            if slot.read(cx).menu.is_some() {
                return;
            }
            cx.stop_propagation();
            open(&slot, &target, variables.as_ref(), Origin::Keyboard, view, window, cx);
        });
        if let Some(element) = &mut self.element {
            element.paint(window, cx);
        }
        if let Some(layer) = &mut p.layer {
            layer.paint(window, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state(readonly: bool, password: bool, has_selection: bool) -> BoxState {
        BoxState { readonly, password, has_selection }
    }

    fn enabled(s: BoxState) -> [bool; 3] {
        Command::ALL.map(|c| c.enabled(s))
    }

    #[test]
    fn the_items_are_cut_copy_and_paste_with_their_gestures() {
        assert_eq!(Command::ALL.map(Command::label), ["Cut", "Copy", "Paste"]);
        assert_eq!(Command::ALL.map(|c| c.gesture(false)), ["Ctrl+X", "Ctrl+C", "Ctrl+V"]);
        assert_eq!(Command::ALL.map(|c| c.gesture(true)), ["\u{2318}X", "\u{2318}C", "\u{2318}V"]);
    }

    #[test]
    fn an_editable_box_cuts_and_copies_a_selection_and_always_pastes() {
        assert_eq!(enabled(state(false, false, true)), [true, true, true]);
        // Nothing selected: only Paste, whatever is on the clipboard.
        assert_eq!(enabled(state(false, false, false)), [false, false, true]);
    }

    #[test]
    fn a_read_only_box_only_copies() {
        assert_eq!(enabled(state(true, false, true)), [false, true, false]);
        assert_eq!(enabled(state(true, false, false)), [false, false, false]);
    }

    #[test]
    fn a_password_box_only_pastes() {
        assert_eq!(enabled(state(false, true, true)), [false, false, true]);
        assert_eq!(enabled(state(true, true, true)), [false, false, false]);
    }

    #[test]
    fn the_first_enabled_item_takes_the_focus() {
        assert_eq!(first_enabled(state(false, false, true)), Some(0));
        assert_eq!(first_enabled(state(false, false, false)), Some(2));
        assert_eq!(first_enabled(state(true, false, true)), Some(1));
        assert_eq!(first_enabled(state(true, false, false)), None);
    }

    #[test]
    fn the_menu_key_opens_it_and_shift_f10_on_windows() {
        let m = |shift, control| gpui::Modifiers { shift, control, ..Default::default() };
        for windows in [true, false] {
            assert!(opens_from_keyboard("menu", &m(false, false), windows));
            assert!(!opens_from_keyboard("f10", &m(false, false), windows));
            assert!(!opens_from_keyboard("f10", &m(true, true), windows));
            assert!(!opens_from_keyboard("menu", &m(true, false), windows));
            assert!(!opens_from_keyboard("a", &m(false, false), windows));
        }
        assert!(opens_from_keyboard("f10", &m(true, false), true));
        assert!(!opens_from_keyboard("f10", &m(true, false), false));
    }

    #[test]
    fn from_the_keyboard_it_opens_below_the_box_centred_on_it() {
        let b = Bounds::new(point(px(100.0), px(50.0)), size(px(200.0), px(32.0)));
        assert_eq!(keyboard_position(b, px(120.0)), point(px(140.0), px(82.0)));
    }
}
