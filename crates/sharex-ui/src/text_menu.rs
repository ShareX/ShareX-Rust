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
//!
//! The whole `TextBox` takes the pointer, its border and padding too (#630): the padding is a `Margin` on the
//! template's `PART_InnerDockPanel`, inside the `TextBox`. A press there goes to the template's `Border`, which takes
//! the pointer's implicit capture, so `TextBox.OnPointerPressed` skips placing the caret (`!(Pointer.Captured is
//! Border)`): a left press focuses the box (`FocusManager`, left button only) and leaves the caret and selection as
//! they were, a double or triple click too. It still captures the pointer for the text, so a drag that starts there
//! selects from the caret to the point under the pointer, held inside the text (`OnPointerMoved` clamps it to the
//! presenter, and `TextLayout.HitTestPoint` takes the nearest line and character). A right-click opens the flyout at
//! the pointer, focusing nothing and keeping the caret, as on the text. The pointer over the padding is the arrow: only
//! the text's `ScrollContentPresenter` sets the I-beam. (Measured on the reference with posted presses, #630.)
//!
//! A frame built by hand around a GPUI Kit input has none of that: only the input takes the pointer, and a press in
//! the frame gives the focus to a focusable element around it. So every frame holds a [`frame`] (the shared frame
//! builders add it), the input's wrapper inside it finds it while laying out, and a press in the frame outside the
//! input focuses the input; the first move of a drag from there goes to the input as a Shift press at the nearest point
//! of its text ([`point_in_text`]), which selects from the caret to there and lets GPUI Kit go on with the drag. A
//! control inside a frame that isn't part of the text box (a numeric box's spin buttons) keeps its press with
//! [`keeps_press`].

use crate::flyout::{FlyoutEntry, FlyoutMenu};
use gpui::base::input::{InputBaseState, InputModeKind};
use gpui::component::input::{Input, InputState, Textarea, TextareaState};
use gpui::{
    point, px, size, AnyElement, App, AppContext as _, AvailableSpace, Bounds, DispatchPhase, Element, ElementId, Entity,
    FocusHandle, Focusable as _, GlobalElementId, Hitbox, HitboxBehavior, InspectorElementId, InteractiveElement,
    IntoElement, KeyUpEvent, LayoutId, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement as _,
    Pixels, PlatformInput, Point, Style, Styled as _, Window,
};
use std::cell::{Cell, RefCell};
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

/// Where a drag from a text box's frame selects to while the pointer is at `pointer`, for a text whose visible area is
/// `text`: the nearest point inside it, as `OnPointerMoved` holds the point inside the presenter and
/// `TextLayout.HitTestPoint` takes the nearest line and the nearest character on it. A point on the right or bottom
/// edge is outside a GPUI hitbox, so it stops half a pixel short of them.
pub fn point_in_text(text: Bounds<Pixels>, pointer: Point<Pixels>) -> Point<Pixels> {
    let nearest = |at: Pixels, start: Pixels, length: Pixels| {
        let (at, start, length) = (f32::from(at), f32::from(start), f32::from(length));
        px(at.clamp(start, start + (length - 0.5).max(0.0)))
    };
    point(nearest(pointer.x, text.origin.x, text.size.width), nearest(pointer.y, text.origin.y, text.size.height))
}

/// The part of a frame that is the text box, for a frame whose inside (within its border) is `inner` and whose
/// border is laid out at `border`: all of it, border included, but the `drop_down` column at its right (an editable
/// combo's, which is the combo's and not its text box's).
pub fn frame_region(inner: Bounds<Pixels>, border: Pixels, drop_down: Pixels) -> Bounds<Pixels> {
    let width = (inner.size.width + border * 2.0 - drop_down).max(px(0.0));
    Bounds::new(inner.origin - point(border, border), size(width, inner.size.height + border * 2.0))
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
    /// The visible text area, once the input has been laid out.
    text_area: Rc<dyn Fn(&App) -> Option<Bounds<Pixels>>>,
    entity: gpui::EntityId,
}

impl Target {
    fn new<M: InputModeKind>(state: &Entity<InputBaseState<M>>) -> Self {
        let (focus, read, select, keep) = (state.downgrade(), state.downgrade(), state.downgrade(), state.downgrade());
        let area = state.downgrade();
        Target {
            text_area: Rc::new(move |cx| {
                area.upgrade().map(|s| s.read(cx).input_bounds()).filter(|b| b.size.width > px(0.0) && b.size.height > px(0.0))
            }),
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
    /// The text box part of the frame the box is in ([`frame_region`]), if it is in one.
    frame: Option<Bounds<Pixels>>,
    /// What of the window the box is drawn in (its scroll viewers' clip), where a press can reach it.
    visible: Option<Bounds<Pixels>>,
    /// A left press in the frame outside the input whose drag hasn't reached the input yet.
    frame_drag: bool,
    /// A right press in the frame outside the input, whose release opens the flyout.
    frame_menu: bool,
}

thread_local! {
    /// The input (its state's entity) a press or release from its frame is being sent to.
    static FORWARDING: Cell<Option<gpui::EntityId>> = const { Cell::new(None) };
    /// What part of a frame the press being dispatched is on, as the parts inside it mark it ([`keeps_press`],
    /// [`beside_text`]).
    static PART: Cell<Part> = const { Cell::new(Part::Frame) };
    /// The last frame laid out, until the input inside it takes it.
    static OPEN_FRAME: RefCell<Option<OpenFrame>> = const { RefCell::new(None) };
}

/// A [`frame`] laid out and waiting for the input inside it.
struct OpenFrame {
    window: gpui::WindowId,
    region: Bounds<Pixels>,
    link: Rc<RefCell<Option<Link>>>,
}

/// The part of a frame a press is on.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Part {
    /// Its border or padding, or what is drawn there.
    Frame,
    /// A control that isn't part of the text box ([`keeps_press`]).
    Kept,
    /// Beside the text, where the `TextBox`'s text is wider than the input ([`beside_text`]).
    Text,
}

/// What a frame needs from the input inside it: where the input is, and what a press outside it does. Only a
/// [`FrameTarget`]'s prepaint state holds one.
#[derive(Clone)]
pub struct Link {
    input: Bounds<Pixels>,
    /// Whether a press is on the input but beside its text (GPUI Kit's own padding around the text), which the frame
    /// takes before the input sees it.
    beside: Rc<dyn Fn(&MouseDownEvent, &App) -> bool>,
    press: Rc<dyn Fn(Part, &MouseDownEvent, &mut Window, &mut App)>,
}

/// Keeps a press on a control inside a text box's frame that isn't part of the text box (a numeric box's spin
/// buttons) from going to the text box ([`frame`]).
pub fn keeps_press<E: InteractiveElement>(element: E) -> E {
    element.on_mouse_down(MouseButton::Left, |_, _, _| PART.set(Part::Kept)).on_mouse_down(MouseButton::Right, |_, _, _| PART.set(Part::Kept))
}

/// Marks the room around an input that is narrower than its `TextBox`'s text (a numeric box whose input is as wide as
/// its text, centred in the box, where Avalonia's text fills the box and centres its line): a press there places the
/// caret at the nearest point of the text ([`point_in_text`]), as a press on the text does, and a double or triple
/// click selects as there.
pub fn beside_text<E: InteractiveElement>(element: E) -> E {
    element.on_mouse_down(MouseButton::Left, |_, _, _| PART.set(Part::Text))
}

/// The pointer target of a text box's frame (its border and padding), sending a press there to the input inside it.
/// Add it as the frame's first child, so it lies under the input and the frame's other parts. The frame builders
/// ([`crate::fields::text_box_with`], [`crate::form::text_box_frame`] and the editable combo) add it already; a
/// frame built by hand needs one. A disabled frame's press goes nowhere.
pub fn frame(enabled: bool) -> FrameTarget {
    FrameTarget { enabled, drop_down: 0.0 }
}

/// [`frame`] for an editable combo, whose drop-down column at the right is the combo's.
pub(crate) fn combo_frame(drop_down: f32) -> FrameTarget {
    FrameTarget { enabled: true, drop_down }
}

/// See [`frame`].
pub struct FrameTarget {
    enabled: bool,
    drop_down: f32,
}

impl IntoElement for FrameTarget {
    type Element = Self;

    fn into_element(self) -> Self {
        self
    }
}

impl Element for FrameTarget {
    type RequestLayoutState = ();
    type PrepaintState = (Hitbox, Rc<RefCell<Option<Link>>>);

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, window: &mut Window, cx: &mut App) -> (LayoutId, ()) {
        let style = Style { position: gpui::Position::Absolute, inset: gpui::Edges::all(gpui::Length::Definite(px(0.0).into())), ..Style::default() };
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, bounds: Bounds<Pixels>, _: &mut (), window: &mut Window, _: &mut App) -> Self::PrepaintState {
        // An absolute child is laid out inside its parent's border: the border is the text box's too.
        let border = px(crate::form::laid_out_border(crate::form::TEXT_BOX_BORDER, window.scale_factor()));
        let region = frame_region(bounds, border, px(self.drop_down));
        let hitbox = window.insert_hitbox(region, HitboxBehavior::Normal);
        let link = Rc::new(RefCell::new(None));
        let window_id = window.window_handle().window_id();
        OPEN_FRAME.set(Some(OpenFrame { window: window_id, region, link: link.clone() }));
        (hitbox, link)
    }

    fn paint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, _: Bounds<Pixels>, _: &mut (), state: &mut Self::PrepaintState, window: &mut Window, _: &mut App) {
        if !self.enabled {
            return;
        }
        // A press on the input beside its text is padding too, but the input handles it first: GPUI Kit's `Input`
        // has a focus handle of its own around the text, which takes the focus from the editor, and a `Textarea`'s
        // editor pads its text and places the caret for a press there. Taken here, before either, they skip it (both
        // check `default_prevented`). A scroll bar over the text blocks this hitbox, so its presses stay its own.
        let (hitbox, link) = state.clone();
        window.on_mouse_event(move |e: &MouseDownEvent, phase, window, cx| {
            if phase != DispatchPhase::Capture {
                return;
            }
            PART.set(Part::Frame);
            if FORWARDING.get().is_some() || !hitbox.is_hovered(window) {
                return;
            }
            if link.borrow().as_ref().is_some_and(|link| (link.beside)(e, cx)) {
                window.prevent_default();
            }
        });
        // In the bubble phase this runs after everything drawn over it in the frame (it is the frame's first child):
        // anything focusable takes a press with `prevent_default`, other controls with `keeps_press`. A press on the
        // input beside its text was taken above.
        let (hitbox, link) = state.clone();
        window.on_mouse_event(move |e: &MouseDownEvent, phase, window, cx| {
            let part = PART.get();
            if phase != DispatchPhase::Bubble || FORWARDING.get().is_some() || !hitbox.is_hovered(window) || part == Part::Kept {
                return;
            }
            let Some(link) = link.borrow().clone() else { return };
            if !link.input.contains(&e.position) && window.default_prevented() {
                return;
            }
            (link.press)(part, e, window, cx);
        });
    }
}

/// Sends `events` to the window once the event being handled is done (the window's listeners are taken out while it
/// dispatches one), as events for the input whose state is `entity` alone.
fn forward(entity: gpui::EntityId, events: Vec<PlatformInput>, window: &Window, cx: &mut App) {
    window.defer(cx, move |window, cx| {
        FORWARDING.set(Some(entity));
        for event in events {
            window.dispatch_event(event, cx);
        }
        FORWARDING.set(None);
    });
}

/// What carries a drag from the frame into the text, whose area is `text`, when the pointer is at `pointer` with
/// `modifiers` held and `visible` is what of the window the box is drawn in: a Shift press at the top left corner of
/// what shows of the text (clear of a scroll bar at its right or bottom, and inside a scroll viewer that hides part of
/// the box, where a press can reach the text) starts GPUI Kit's drag from the caret, and a move to the nearest point of
/// the text to the pointer selects to there, as the moves after it do (they aren't hit-tested). The move carries the
/// real modifiers, so Shift isn't left held. None when none of the text shows.
pub fn drag_start(text: Bounds<Pixels>, visible: Bounds<Pixels>, pointer: Point<Pixels>, modifiers: gpui::Modifiers) -> Option<(MouseDownEvent, MouseMoveEvent)> {
    let shown = text.intersect(&visible);
    if shown.size.width <= px(0.0) || shown.size.height <= px(0.0) {
        return None;
    }
    let press = MouseDownEvent {
        button: MouseButton::Left,
        position: point_in_text(shown, shown.origin),
        modifiers: gpui::Modifiers { shift: true, ..Default::default() },
        click_count: 1,
        first_mouse: false,
    };
    Some((press, MouseMoveEvent { position: point_in_text(text, pointer), pressed_button: Some(MouseButton::Left), modifiers }))
}

/// What a press in the frame outside the input does. A left press focuses the box and leaves its caret (a double or
/// triple click too), and a drag from there selects; a right press focuses nothing, and its release opens the
/// flyout. Either keeps the focus from going to a focusable element around the box.
fn frame_press(slot: gpui::WeakEntity<Slot>, target: Target, input: Bounds<Pixels>) -> Rc<dyn Fn(Part, &MouseDownEvent, &mut Window, &mut App)> {
    Rc::new(move |part, e, window, cx| {
        if (target.snapshot)(cx).is_none_or(|now| now.disabled) {
            return;
        }
        // A press on the text is GPUI Kit's.
        if (target.text_area)(cx).unwrap_or(input).contains(&e.position) {
            return;
        }
        // Beside the text: a left press goes to the input at the nearest point of its text, as if it were on it. A
        // right-click there is the frame's: on the text it also opens the flyout at the pointer and moves nothing.
        if part == Part::Text && e.button == MouseButton::Left {
            window.prevent_default();
            let text = (target.text_area)(cx).unwrap_or(input);
            let press = MouseDownEvent { position: point_in_text(text, e.position), ..e.clone() };
            forward(target.entity, vec![PlatformInput::MouseDown(press)], window, cx);
            return;
        }
        match e.button {
            MouseButton::Left => {
                window.prevent_default();
                if let Some(focus) = (target.focus)(cx) {
                    window.focus(&focus, cx);
                }
                let _ = slot.update(cx, |s, _| s.frame_drag = true);
            }
            MouseButton::Right => {
                window.prevent_default();
                // Nothing moved the caret, so there is nothing to put back when the flyout opens.
                let _ = slot.update(cx, |s, _| {
                    s.frame_menu = true;
                    s.pressed = None;
                });
            }
            _ => {}
        }
    })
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
    // while the menu has it (as `TextBox.OnLostFocus` keeps it while its flyout is open). A box without the focus (a
    // right-click in its frame doesn't give it one) shows none.
    let had_focus = own.is_focused(window);
    menu.update(cx, |menu, cx| menu.take_focus(window, cx));
    let menu_focus = window.focused(cx).filter(|f| had_focus && *f != own);
    (target.keep_selection)(menu_focus, cx);
    let position = match origin {
        Origin::Pointer(position) => position,
        Origin::Keyboard => {
            let width = menu.read(cx).size(cx).width;
            // Below the box, its frame when it has one (a centred text area is shorter than its box), centred on the
            // input (a numeric box's frame holds its spin buttons too).
            let s = slot.read(cx);
            let anchor = match (s.bounds, s.frame) {
                (Some(input), Some(frame)) => Some(Bounds::from_corners(point(input.left(), frame.top()), point(input.right(), frame.bottom()))),
                (input, frame) => input.or(frame),
            };
            anchor.map_or_else(|| window.mouse_position(), |b| keyboard_position(b, width))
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
        // The frame laid out last, if this box is inside it, sends its presses here.
        let window_id = window.window_handle().window_id();
        let frame = OPEN_FRAME.with_borrow_mut(|open| match open {
            Some(f) if f.window == window_id && f.region.contains(&bounds.center()) => open.take(),
            _ => None,
        });
        let frame = frame.map(|f| {
            let (target, input) = (self.target.clone(), bounds);
            let beside = Rc::new(move |e: &MouseDownEvent, cx: &App| {
                matches!(e.button, MouseButton::Left | MouseButton::Right)
                    && input.contains(&e.position)
                    && !(target.text_area)(cx).unwrap_or(input).contains(&e.position)
                    && (target.snapshot)(cx).is_some_and(|now| !now.disabled)
            });
            *f.link.borrow_mut() = Some(Link { input: bounds, beside, press: frame_press(slot.downgrade(), self.target.clone(), bounds) });
            f.region
        });
        slot.update(cx, |s, _| {
            s.bounds = Some(bounds);
            s.frame = frame;
            s.visible = Some(window.content_mask().bounds);
        });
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
        // A press sent here from the frame is the input's alone: what is around the box saw the real one. In the
        // bubble phase this runs after the input's own listeners.
        let entity = self.target.entity;
        window.on_mouse_event(move |_: &MouseDownEvent, phase, _, cx| {
            if phase == DispatchPhase::Bubble && FORWARDING.get() == Some(entity) {
                cx.stop_propagation();
            }
        });
        // The first move of a drag from the frame takes it into the text; GPUI Kit follows the rest.
        let (slot, target) = (p.slot.downgrade(), self.target.clone());
        window.on_mouse_event(move |e: &MouseMoveEvent, phase, window, cx| {
            if phase != DispatchPhase::Capture || FORWARDING.get().is_some() {
                return;
            }
            let Some(slot) = slot.upgrade() else { return };
            if !slot.read(cx).frame_drag {
                return;
            }
            slot.update(cx, |s, _| s.frame_drag = false);
            if e.pressed_button != Some(MouseButton::Left) || !(target.focus)(cx).is_some_and(|f| f.is_focused(window)) {
                return;
            }
            let Some(text) = (target.text_area)(cx).or(slot.read(cx).bounds) else { return };
            let visible = slot.read(cx).visible.unwrap_or(text);
            let Some((press, to)) = drag_start(text, visible, e.position, e.modifiers) else { return };
            forward(target.entity, vec![PlatformInput::MouseDown(press), PlatformInput::MouseMove(to)], window, cx);
        });
        // The release of a press in the frame outside the input, wherever it is (Avalonia's `TextBox` captures the
        // pointer on a press): a right one over the frame opens the flyout at the pointer.
        let (slot, target, variables) = (p.slot.downgrade(), self.target.clone(), self.variables.clone());
        window.on_mouse_event(move |e: &MouseUpEvent, phase, window, cx| {
            if phase != DispatchPhase::Capture || FORWARDING.get().is_some() {
                return;
            }
            let Some(slot) = slot.upgrade() else { return };
            match e.button {
                MouseButton::Left => slot.update(cx, |s, _| s.frame_drag = false),
                MouseButton::Right if slot.update(cx, |s, _| std::mem::take(&mut s.frame_menu)) => {
                    if slot.read(cx).frame.is_some_and(|f| f.contains(&e.position)) && slot.read(cx).menu.is_none() {
                        open(&slot, &target, variables.as_ref(), Origin::Pointer(e.position), view, window, cx);
                    }
                }
                _ => {}
            }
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

    // A `TextBox.form-control` at (100, 50), 200x40 with its 1px border: the single-line text area is 8 in from the
    // inside of the border and 18 tall in the middle.
    fn text() -> Bounds<Pixels> {
        Bounds::new(point(px(109.0), px(61.0)), size(px(182.0), px(18.0)))
    }

    #[test]
    fn a_point_left_or_right_of_the_text_is_that_end_of_its_line() {
        // In the left padding, level with the text: its first character.
        assert_eq!(point_in_text(text(), point(px(103.0), px(70.0))), point(px(109.0), px(70.0)));
        // In the right padding: its end, inside the text area's hitbox.
        assert_eq!(point_in_text(text(), point(px(296.0), px(70.0))), point(px(290.5), px(70.0)));
        assert!(text().contains(&point_in_text(text(), point(px(296.0), px(70.0)))));
    }

    #[test]
    fn a_point_above_or_below_the_text_keeps_its_x() {
        // Above the line, as `TextLayout.HitTestPoint` takes the first line and the character nearest the x.
        assert_eq!(point_in_text(text(), point(px(150.0), px(52.0))), point(px(150.0), px(61.0)));
        // Below it, the last line.
        assert_eq!(point_in_text(text(), point(px(150.0), px(88.0))), point(px(150.0), px(78.5)));
        // In a corner, the nearest corner of the text.
        assert_eq!(point_in_text(text(), point(px(101.0), px(51.0))), point(px(109.0), px(61.0)));
    }

    #[test]
    fn a_drag_from_the_frame_selects_from_the_caret_to_the_nearest_point_of_the_text() {
        let held = gpui::Modifiers { control: true, ..Default::default() };
        let window = Bounds::new(point(px(0.0), px(0.0)), size(px(800.0), px(600.0)));
        let (press, to) = drag_start(text(), window, point(px(320.0), px(95.0)), held).unwrap();
        // Shift extends the selection from the caret instead of placing it; one click, so no word or line selection;
        // at the text's top left, clear of a scroll bar at its right or bottom edge.
        assert!(press.modifiers.shift && !press.modifiers.alt && !press.modifiers.control);
        assert_eq!((press.button, press.click_count, press.position), (MouseButton::Left, 1, point(px(109.0), px(61.0))));
        // Out of the left padding, then down and right past the box: held inside the text, as `OnPointerMoved`
        // clamps the point to the presenter, with the modifiers really held.
        assert_eq!((to.position, to.pressed_button, to.modifiers), (point(px(290.5), px(78.5)), Some(MouseButton::Left), held));
    }

    #[test]
    fn a_drag_from_a_box_partly_scrolled_out_of_view_starts_where_its_text_shows() {
        // A multi-line box whose top 40px are above its scroll viewer's clip, which starts at y=100.
        let text = Bounds::new(point(px(109.0), px(60.0)), size(px(182.0), px(200.0)));
        let viewer = Bounds::new(point(px(0.0), px(100.0)), size(px(800.0), px(400.0)));
        let (press, to) = drag_start(text, viewer, point(px(103.0), px(150.0)), gpui::Modifiers::default()).unwrap();
        assert_eq!(press.position, point(px(109.0), px(100.0)));
        assert!(viewer.contains(&press.position) && text.contains(&press.position));
        assert_eq!(to.position, point(px(109.0), px(150.0)));
        // Scrolled right out of view: no drag.
        let gone = Bounds::new(point(px(0.0), px(300.0)), size(px(800.0), px(100.0)));
        assert!(drag_start(text, gone, point(px(103.0), px(150.0)), gpui::Modifiers::default()).is_none());
    }

    #[test]
    fn a_point_on_the_text_stays_where_it_is() {
        let at = point(px(200.0), px(65.0));
        assert_eq!(point_in_text(text(), at), at);
    }

    #[test]
    fn an_empty_text_area_takes_every_point_to_its_origin() {
        let empty = Bounds::new(point(px(10.0), px(10.0)), size(px(0.0), px(0.0)));
        assert_eq!(point_in_text(empty, point(px(40.0), px(2.0))), point(px(10.0), px(10.0)));
    }

    #[test]
    fn the_frame_is_the_text_box_border_included() {
        // Laid out inside a 1px border.
        let inner = Bounds::new(point(px(101.0), px(51.0)), size(px(198.0), px(38.0)));
        assert_eq!(frame_region(inner, px(1.0), px(0.0)), Bounds::new(point(px(100.0), px(50.0)), size(px(200.0), px(40.0))));
    }

    #[test]
    fn an_editable_combo_leaves_its_drop_down_column_out() {
        // `ColumnDefinitions="*,32"` over the whole combo, border included.
        let inner = Bounds::new(point(px(101.0), px(51.0)), size(px(198.0), px(38.0)));
        assert_eq!(frame_region(inner, px(1.0), px(32.0)), Bounds::new(point(px(100.0), px(50.0)), size(px(168.0), px(40.0))));
        // Never negative.
        assert_eq!(frame_region(Bounds::new(inner.origin, size(px(10.0), px(38.0))), px(1.0), px(32.0)).size.width, px(0.0));
    }
}
