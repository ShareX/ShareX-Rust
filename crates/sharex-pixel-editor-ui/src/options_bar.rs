//! The options bar (`PixelEditorWindow.RefreshOptions`): the active tool's preset button with the other tools of its
//! group, its options ([`crate::options`]) and, at the right end for every tool, the view toggles.



use sharex_ui::border::ScaledBorder;
use sharex_ui::tooltip::TooltipExt as _;
use gpui::component::input::{Input, InputEvent, InputState};
use gpui::{
    AnyElement, AppContext, Context, Entity, Focusable, InteractiveElement, IntoElement, ParentElement, StatefulInteractiveElement, Styled, Subscription, Window, anchored,
    div, prelude::FluentBuilder, px,
};
use sharex_icons::pixel_editor as icons;
use sharex_l10n::{pixel_editor as s, tr};
use sharex_photo_editor_ui::chrome;
use sharex_photo_editor_ui::controls;
use sharex_pixel_editor::painter::SymmetryMode;
use sharex_pixel_editor::settings::{EditorSettings, TiledMode};
use sharex_theme::photo_editor::{colors as c, metrics as m};
use sharex_ui::{hsla, icon};

use std::rc::Rc;
use std::sync::Arc;

use sharex_pixel_editor::raster;
use sharex_pixel_editor::tools::ToolId;
use sharex_pixel_editor::PointI;

use crate::brush_library;
use crate::options::{self, Item, OnInt};
use crate::window::PixelEditorWindow;
use sharex_ui::text_undo::SetText as _;

/// The number boxes of the bar as built for the current options, and the combo box whose list is open.
#[derive(Default)]
pub(crate) struct OptionsBarState {
    /// What the bar was built for: each item's kind and label.
    shape: Vec<String>,
    inputs: Vec<Option<NumberInput>>,
    pub(crate) open_combo: Option<usize>,
    pub(crate) preset_menu: Option<Entity<sharex_ui::flyout::FlyoutMenu>>,
    /// The brush library's menu and where it opened (`ContextMenu.Open`: at the pointer).
    pub(crate) brush_menu: Option<(gpui::Point<gpui::Pixels>, Entity<sharex_ui::flyout::FlyoutMenu>)>,
    pub(crate) previews: crate::brush_library::PreviewCache,
}

/// Runs a step on the window from a menu item.
type RunOnWindow = Rc<dyn Fn(&mut gpui::App, Rc<dyn Fn(&mut PixelEditorWindow, &mut Window, &mut Context<PixelEditorWindow>)>)>;

struct NumberInput {
    state: Entity<InputState>,
    min: i32,
    max: i32,
    set: OnInt,
    _subscription: Subscription,
}

/// A tool's icon (`ToolBase.Icon`).
pub(crate) fn tool_icon(tool: sharex_pixel_editor::tools::ToolId) -> &'static str {
    use sharex_pixel_editor::tools::ToolId as T;
    match tool {
        T::Move => icons::MOVE,
        T::RectSelect => icons::RECT_SELECT,
        T::EllipseSelect => icons::ELLIPSE_SELECT,
        T::Lasso => icons::LASSO,
        T::PolygonLasso => icons::POLYGON_LASSO,
        T::MagicWand => icons::MAGIC_WAND,
        T::Pencil => icons::PENCIL,
        T::Spray => icons::SPRAY,
        T::Eraser => icons::ERASER,
        T::Shade => icons::SHADE,
        T::ColorReplace => icons::COLOR_REPLACE,
        T::Bucket => icons::BUCKET,
        T::Gradient => icons::GRADIENT,
        T::Eyedropper => icons::EYEDROPPER,
        T::Line => icons::LINE,
        T::Curve => icons::CURVE,
        T::Rectangle => icons::RECTANGLE,
        T::Ellipse => icons::ELLIPSE,
        T::Contour => icons::CONTOUR,
        T::Text => icons::TEXT,
        T::Slice => icons::SLICE,
        T::TileStamp => icons::TILE_STAMP,
        T::Hand => icons::HAND,
        T::Zoom => icons::ZOOM,
    }
}

/// The view toggles at the right end of the bar: icon, tip, whether on, command.
pub(crate) fn view_toggles(set: &EditorSettings) -> Vec<Option<(&'static str, String, bool, &'static str)>> {
    let horizontal = matches!(set.symmetry, SymmetryMode::Horizontal | SymmetryMode::Both);
    let vertical = matches!(set.symmetry, SymmetryMode::Vertical | SymmetryMode::Both);
    vec![
        Some((icons::SYMMETRY_HORIZONTAL, tr(s::Command_SymmetryHorizontal).into(), horizontal, "view.symmetryHorizontal")),
        Some((icons::SYMMETRY_VERTICAL, tr(s::Command_SymmetryVertical).into(), vertical, "view.symmetryVertical")),
        Some((icons::TILED, tr(s::Command_TiledMode).into(), set.tiled != TiledMode::None, "view.tiled")),
        None,
        Some((icons::PIXEL_GRID, tr(s::Command_PixelGrid).into(), set.show_pixel_grid, "view.pixelGrid")),
        Some((icons::GRID, tr(s::Command_Grid).into(), set.show_grid, "view.grid")),
        Some((icons::SNAP_TO_GRID, tr(s::Command_SnapToGrid).into(), set.snap_to_grid, "view.snapToGrid")),
        None,
        Some((icons::ONION_SKIN, tr(s::Command_OnionSkin).into(), set.onion_skin, "frame.onionSkin")),
    ]
}

/// The view commands the toggles run (`EditorCommands`: `Toggle`, `Tiled`, `Symmetry`, `frame.onionSkin`). Returns
/// false for any other command.
pub(crate) fn run_view_toggle(set: &mut EditorSettings, id: &str) -> bool {
    match id {
        "view.symmetryHorizontal" | "view.symmetryVertical" => {
            let (mut h, mut v) = (
                matches!(set.symmetry, SymmetryMode::Horizontal | SymmetryMode::Both),
                matches!(set.symmetry, SymmetryMode::Vertical | SymmetryMode::Both),
            );
            if id == "view.symmetryHorizontal" {
                h = !h;
            } else {
                v = !v;
            }
            set.symmetry = match (h, v) {
                (true, true) => SymmetryMode::Both,
                (true, false) => SymmetryMode::Horizontal,
                (false, true) => SymmetryMode::Vertical,
                (false, false) => SymmetryMode::None,
            };
        }
        "view.tiled" => set.tiled = if set.tiled == TiledMode::Both { TiledMode::None } else { TiledMode::Both },
        "view.pixelGrid" => set.show_pixel_grid = !set.show_pixel_grid,
        "view.grid" => set.show_grid = !set.show_grid,
        "view.snapToGrid" => set.snap_to_grid = !set.snap_to_grid,
        "frame.onionSkin" => set.onion_skin = !set.onion_skin,
        _ => return false,
    }
    true
}

/// What an item is, for knowing when the bar must be built again.
fn shape_of(item: &Item) -> String {
    match item {
        Item::Number { label, min, max, .. } => format!("number {label} {min} {max}"),
        Item::Label(t) => format!("label {t}"),
        other => options_kind(other).to_owned(),
    }
}

fn options_kind(item: &Item) -> &'static str {
    match item {
        Item::Label(_) => "label",
        Item::Separator => "separator",
        Item::Number { .. } => "number",
        Item::Check { .. } => "check",
        Item::Combo { .. } => "combo",
        Item::Choice { .. } => "choice",
        Item::Button { .. } => "button",
        Item::IconButton { .. } => "icon",
        Item::ColorButton { .. } => "color",
        Item::BrushPicker => "brushes",
    }
}

impl PixelEditorWindow {
    /// The number boxes for `items`, made again when the options changed shape (`RefreshOptions` builds new controls),
    /// and their text brought up to a value changed elsewhere while they aren't being typed in.
    fn sync_number_boxes(&mut self, items: &[Item], window: &mut Window, cx: &mut Context<Self>) {
        // The tool and the slice the options are for, then each item: another slice with the same name gets new boxes.
        let tool = self.tools.active_id();
        let mut shape = vec![format!("{tool:?} {:?}", self.tools.active().selected_slice(&self.editor))];
        shape.extend(items.iter().map(shape_of));
        if shape != self.options_bar.shape {
            self.options_bar.shape = shape;
            // `RefreshOptions` builds new controls: an open list or menu goes with the old ones.
            self.options_bar.open_combo = None;
            self.options_bar.preset_menu = None;
            self.options_bar.inputs = items
                .iter()
                .map(|item| {
                    let Item::Number { value, min, max, set, .. } = item else { return None };
                    let state = cx.new(|cx| InputState::new(window, cx).default_value(value.to_string()));
                    // `NumericUpDown`: leaving it or Enter writes its text back, which clears its undo steps.
                    sharex_ui::text_undo::number_box(&state, cx);
                    let (min, max, set): (i32, i32, OnInt) = (*min, *max, set.clone());
                    // `NumericUpDown`: each change of the text that is a number in the range is stored at once; the
                    // box shows whole numbers (`FormatString = "0"`) and stores `(int)Value`.
                    let on_change = set.clone();
                    let subscription = cx.subscribe_in(&state, window, move |v, state, e: &InputEvent, window, cx| match e {
                        InputEvent::Change => {
                            if let Ok(n) = state.read(cx).value().trim().parse::<f64>()
                                && n >= min as f64
                                && n <= max as f64
                            {
                                on_change(v, n.trunc() as i32, window, cx);
                            }
                        }
                        // `OnLostFocus` shows the value again over text that wasn't one.
                        InputEvent::Blur => cx.notify(),
                        _ => {}
                    });
                    Some(NumberInput { state, min, max, set, _subscription: subscription })
                })
                .collect();
            return;
        }
        for (item, input) in items.iter().zip(&self.options_bar.inputs) {
            if let (Item::Number { value, .. }, Some(input)) = (item, input) {
                let typing = input.state.read(cx).focus_handle(cx).is_focused(window);
                let shown = input.state.read(cx).value().trim().parse::<f64>().ok().map(|n| n.trunc() as i32);
                if !typing && shown != Some(*value) {
                    input.state.set_text(value.to_string(), window, cx);
                }
            }
        }
    }

    /// The bar (`_optionsHost`): padding 6,3, the preset button, a separator and the options on the left, the view
    /// toggles 12 in from them on the right.
    pub(crate) fn options_bar(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let items = options::tool_options(&self.editor, &self.tools);
        self.sync_number_boxes(&items, window, cx);
        let accent = sharex_theme::photo_editor::palette(&sharex_ui::Theme::get(cx).palette).accent_border;
        let tool = self.tools.active_id();
        let preset = div()
            .relative()
            .child(
                // `Button.icon` with `Padding = new Thickness(5, 3)` round the 20px icon, 3 apart from the 10px chevron.
                controls::icon_button("px-options-preset", tr(tool.title()), tool_icon(tool), 20.0, (0.0, 0.0), false)
                    .w_auto()
                    .h_auto()
                    .px(px(5.0))
                    .py(px(3.0))
                    .tip_styled(tr(tool.title()).to_owned(), chrome::tooltip_style())
                    .child(icon(icons::CHEVRON_DOWN, 10.0, c::TEXT))
                    .gap(px(3.0))
                    .on_click(cx.listener(|v, _, _, cx| v.open_preset_menu(cx))),
            )
            .when_some(self.options_bar.preset_menu.clone(), |d, menu| {
                d.child(div().absolute().top(px(30.0)).left_0().child(sharex_ui::dismiss::popup(anchored().snap_to_window_with_margin(px(4.0)).child(menu)).with_priority(4)))
            });
        let built: Vec<AnyElement> = items.into_iter().enumerate().map(|(i, item)| self.option_element(i, item, accent, window, cx)).collect();
        let left_scroll = sharex_ui::focus::keyed_scroll("px-options-left", window, cx);
        let left = div()
            .id("px-options-left")
            .flex_1()
            .min_w_0()
            .overflow_x_scroll()
            .track_scroll(&left_scroll)
            .flex()
            .items_center()
            .gap(px(4.0))
            .child(preset)
            .child(controls::vsep())
            .child(div().flex().items_center().gap(px(6.0)).children(built))
            // `HorizontalScrollBarVisibility="Hidden"`: no bar, Shift+wheel 50px a notch.
            .child(sharex_ui::scroll_bar::horizontal(&left_scroll).wheel_only());
        let toggles = view_toggles(&self.editor.settings).into_iter().enumerate().map(|(i, t)| match t {
            None => controls::vsep().into_any_element(),
            Some((key, tip, on, id)) => controls::icon_button(("px-view-toggle", i), tip.clone(), key, 16.0, (26.0, 24.0), on)
                .tip_styled(tip, chrome::tooltip_style())
                .on_click(cx.listener(move |v, _, window, cx| v.execute(id, window, cx)))
                .into_any_element(),
        });
        div()
            .flex_none()
            .h(px(sharex_ui::layout_round::round_up(m::OPTIONS_HEIGHT, sharex_ui::border::scale())))
            .mb(px(m::OPTIONS_MARGIN_BOTTOM))
            .px(px(6.0))
            .py(px(3.0))
            .bg(hsla(c::CHROME))
            .flex()
            .items_center()
            .child(left)
            .child(div().flex_none().ml(px(12.0)).flex().items_center().gap(px(6.0)).children(toggles))
            .when_some(self.options_bar.brush_menu.clone(), |d, (at, menu)| {
                d.child(div().absolute().top_0().left_0().child(sharex_ui::dismiss::popup(anchored().position(at).snap_to_window_with_margin(px(4.0)).child(menu)).with_priority(4)))
            })
    }

    /// `BrushLibrary.CreatePicker`: the brush in use (16 square, the standard brush at most 16 big) and a chevron in a
    /// `Button` with padding 5,3; a click opens the library's menu.
    fn brush_picker(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let set = &self.editor.settings;
        let tip = self.editor.custom_tip.clone().unwrap_or_else(|| raster::brush_tip(set.brush_size.min(16), set.brush_round));
        let (_, image) = self.options_bar.previews.get(&tip, 16.0, 16.0, window.scale_factor());
        let name = tr(s::Options_Brushes).to_owned();
        controls::button_frame("px-brush-picker", name.clone(), None)
            .px(px(5.0))
            .py(px(3.0))
            .gap(px(4.0))
            .tip_styled(name, chrome::tooltip_style())
            .child(div().size(px(16.0)).children(image.map(|i| gpui::img(gpui::ImageSource::Render(i)).size(px(16.0)))))
            .child(icon(icons::CHEVRON_DOWN, 10.0, c::TEXT))
            .on_click(cx.listener(|v, _, window, cx| v.open_brush_menu(window, cx)))
            .into_any_element()
    }

    pub(crate) fn close_brush_menu(&mut self) {
        self.options_bar.brush_menu = None;
        self.options_bar.previews.pinned.clear();
    }

    /// `BrushLibrary.BuildMenu`: the standard brush, the library's brushes (`W x H`, the one in use checked), Define
    /// brush (with a selection) and Remove brush (when the one in use is in the library).
    fn open_brush_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.options_bar.brush_menu.is_some() {
            self.close_brush_menu();
            cx.notify();
            return;
        }
        let scale = window.scale_factor();
        let previews = &mut self.options_bar.previews;
        let (key, standard) = previews.get(&raster::brush_tip(5, self.editor.settings.brush_round), 16.0, 16.0, scale);
        let mut pinned = vec![key];
        let current = self.editor.custom_tip.as_deref().map(brush_library::encode);
        let mut brushes = Vec::new();
        for code in &self.editor.settings.brushes {
            let Some(tip) = brush_library::decode(code) else { continue };
            let (l, t, r, b) = brush_library::bounds(&tip);
            let (key, image) = previews.get(&tip, 24.0, 16.0, scale);
            pinned.push(key);
            brushes.push((Some(code) == current.as_ref(), format!("{} \u{d7} {}", r - l, b - t), tip, image));
        }
        previews.pinned = pinned;
        let can_define = self.editor.sprite().is_some_and(|s| s.selection.is_some());
        let removable = current.clone().filter(|c| self.editor.settings.brushes.contains(c));
        let weak = cx.entity().downgrade();
        let handle = window.window_handle();
        // Runs `f` on the window from a menu item, after the menu's own update of the window.
        let run: RunOnWindow = Rc::new(move |cx, f| {
            let weak = weak.clone();
            cx.defer(move |cx| {
                let _ = handle.update(cx, |_, window, cx| {
                    let _ = weak.update(cx, |v, cx| {
                        v.close_brush_menu();
                        f(v, window, cx);
                        cx.notify();
                    });
                });
            });
        });
        let entries = move |_: &gpui::App| {
            use sharex_ui::flyout::{FlyoutEntry, Toggle};
            let pick = |tip: Option<Vec<PointI>>| {
                let run = run.clone();
                move |cx: &mut gpui::App| {
                    let tip = tip.clone();
                    run(cx, Rc::new(move |v, _, _| v.pick_brush(tip.clone())))
                }
            };
            let with_image = |entry: FlyoutEntry, image: &Option<Arc<gpui::RenderImage>>| match image {
                Some(image) => entry.image_icon(image.clone()),
                None => entry,
            };
            let mut out = vec![with_image(FlyoutEntry::item(tr(s::Options_StandardBrush), "", pick(None)), &standard)];
            if !brushes.is_empty() {
                out.push(FlyoutEntry::Separator);
            }
            for (checked, label, tip, image) in &brushes {
                out.push(with_image(FlyoutEntry::item(label.clone(), "", pick(Some(tip.clone()))), image).toggle(Toggle::Radio(*checked)));
            }
            out.push(FlyoutEntry::Separator);
            let define = run.clone();
            out.push(FlyoutEntry::item(tr(s::Command_DefineBrush), "", move |cx| define(cx, Rc::new(|v, window, cx| v.execute("edit.defineBrush", window, cx)))).enabled(can_define));
            let remove = run.clone();
            let code = removable.clone();
            out.push(
                FlyoutEntry::item(tr(s::Options_RemoveBrush), "", move |cx| {
                    let code = code.clone();
                    remove(cx, Rc::new(move |v, _, _| {
                        if let Some(code) = &code {
                            v.editor.settings.brushes.retain(|b| b != code);
                        }
                        v.pick_brush(None);
                    }))
                })
                .enabled(removable.is_some()),
            );
            out
        };
        let close = cx.entity().downgrade();
        let look = brush_menu_look(cx);
        let menu = cx.new(move |_| {
            sharex_ui::flyout::FlyoutMenu::new("px-brush-menu", entries, move |_, cx| {
                let _ = close.update(cx, |v, cx| {
                    v.close_brush_menu();
                    cx.notify();
                });
            })
            .look(look)
            .priority(4)
        });
        self.options_bar.brush_menu = Some((window.mouse_position(), menu));
        cx.notify();
    }

    /// `Pick`: the brush in use (`None` for the standard one); a tool that doesn't paint gives way to the Pencil.
    pub(crate) fn pick_brush(&mut self, tip: Option<Vec<PointI>>) {
        self.editor.custom_tip = tip;
        if !self.tools.active_id().is_paint() {
            self.tools.select(&mut self.editor, ToolId::Pencil);
        }
        self.editor.invalidate_overlay();
    }

    /// One option.
    fn option_element(&mut self, i: usize, item: Item, accent: sharex_theme::Rgba8, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        match item {
            Item::Label(text) => div().whitespace_nowrap().text_color(hsla(c::TEXT_DIM)).child(text).into_any_element(),
            Item::Separator => controls::vsep().into_any_element(),
            Item::Number { label, min, max, suffix, .. } => {
                let width = if max >= 1000 || min < 0 { 60.0 } else { 46.0 };
                let input = self.options_bar.inputs.get(i).and_then(|n| n.as_ref()).map(|n| n.state.clone());
                // The editor theme's text field: the accent outline while the box has the keyboard.
                let frame = match &input {
                    Some(state) => controls::field(&state.read(cx).focus_handle(cx), window, cx),
                    None => div(),
                };
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .child(div().whitespace_nowrap().child(label.clone()))
                    // The box is 22 high (`MinHeight = 22`); the input keeps to it.
                    .child(frame.id(("px-option-number", i)).flex_none().w(px(width)).h(px(22.0)).overflow_hidden()
                        // The box under the pointer spins only while it has the keyboard, as Avalonia's spinner does;
                        // otherwise the wheel goes on.
                        .on_scroll(cx.listener(move |v, e: &gpui::ScrollEvent, window, cx| {
                            let (_, dy) = sharex_ui::wheel::notches(e.delta, e.modifiers.shift);
                            if dy != 0.0 && v.spin_number_box(dy > 0.0, Some(i), window, cx) {
                                cx.stop_propagation();
                            }
                        }))
                        .when_some(input, |d, state| {
                        // ShareX's text box menu on a right-click (#568), as every text box has.
                        d.child(sharex_ui::text_menu::input(
                            sharex_ui::a11y::text_input(Input::new(&state).appearance(false).px_0().h(px(20.0)).text_size(px(12.0)), label),
                            &state,
                        ))
                    }))
                    .when_some(suffix, |d, suffix| d.child(div().ml(px(-3.0)).mr(px(2.0)).text_color(hsla(c::TEXT_DIM)).child(suffix)))
                    .into_any_element()
            }
            Item::Check { label, value, tip, set } => {
                let view = cx.entity().downgrade();
                let check = controls::check_box(("px-option-check", i), label, value, move |v, window, cx| {
                    let set = set.clone();
                    let _ = view.update(cx, |w, cx| set(w, v, window, cx));
                });
                match tip {
                    Some(tip) => check.tip_styled(tip, chrome::tooltip_style()).into_any_element(),
                    None => check.into_any_element(),
                }
            }
            Item::Combo { label, items, selected, set } => self.combo_element(i, label, items, selected, set, cx),
            Item::Choice { items, selected, set } => div()
                .flex()
                .items_center()
                .gap(px(1.0))
                .children(items.into_iter().enumerate().map(|(j, (key, tip))| {
                    let set = set.clone();
                    controls::icon_button(("px-option-choice", i * 16 + j), tip.clone(), key, 16.0, (26.0, 24.0), j == selected)
                        .tip_styled(tip, chrome::tooltip_style())
                        .on_click(cx.listener(move |v, _, window, cx| set(v, j as i32, window, cx)))
                }))
                .into_any_element(),
            Item::Button { text, primary, click } => controls::button(("px-option-button", i), text, primary.then_some(accent))
                .on_click(cx.listener(move |v, _, window, cx| click(v, window, cx)))
                .into_any_element(),
            Item::IconButton { icon: key, tip, click } => controls::icon_button(("px-option-icon", i), tip.clone(), key, 16.0, (24.0, 24.0), false)
                .tip_styled(tip, chrome::tooltip_style())
                .on_click(cx.listener(move |v, _, window, cx| click(v, window, cx)))
                .into_any_element(),
            Item::ColorButton { label, color, set } => {
                let title = label.clone();
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .child(div().whitespace_nowrap().child(label))
                    .child(
                        div()
                            .id(("px-option-color", i))
                            .size(px(18.0))
                            .scaled_border(1.0)
                            .border_color(hsla(c::GUTTER))
                            .bg(hsla(crate::overlays::rgba(color)))
                            .cursor_pointer()
                            // `PointerPressed`: any button opens the picker.
                            .on_any_mouse_down(cx.listener(move |v, _, window, cx| {
                                cx.stop_propagation();
                                let set = set.clone();
                                v.pick_color(color, &title, move |v, c, window, cx| set(v, c, window, cx), window, cx);
                            })),
                    )
                    .into_any_element()
            }
            Item::BrushPicker => self.brush_picker(window, cx),
        }
    }

    /// A combo box (`OptionsBuilder.Combo`): its label, the box at least 96 wide, and its list when open.
    fn combo_element(&mut self, i: usize, label: String, items: Vec<String>, selected: usize, set: OnInt, cx: &mut Context<Self>) -> AnyElement {
        let open = self.options_bar.open_combo == Some(i);
        let chosen = items.get(selected).cloned().unwrap_or_default();
        let palette = sharex_ui::Theme::get(cx).palette.clone();
        let (accent, accent_text) = (palette.accent, palette.accent_foreground);
        let list = open.then(|| {
            let rows = items.into_iter().enumerate().map(|(j, text)| {
                let set = set.clone();
                div()
                    .id(("px-combo-item", i * 64 + j))
                    .min_h(px(22.0))
                    .px(px(10.0))
                    .py(px(2.0))
                    .flex()
                    .items_center()
                    .whitespace_nowrap()
                    .when(j == selected, |d| d.bg(hsla(c::PRESSED)).text_color(hsla(c::WHITE)))
                    // `ComboBoxItem:pointerover`: the accent with its text colour, the selected item too.
                    .hover(move |s| s.bg(hsla(accent)).text_color(hsla(accent_text)))
                    .on_click(cx.listener(move |v, _, window, cx| {
                        v.options_bar.open_combo = None;
                        set(v, j as i32, window, cx);
                    }))
                    .child(text)
            });
            // Under the box, from its outer left edge (`Placement.Bottom`): an absolute child sits inside the box's 1px
            // border, so -1 and 21 (an `anchored` in a flex row would start where the row puts it).
            div().absolute().top(px(21.0)).left(px(-1.0)).child(sharex_ui::dismiss::popup(
                anchored().snap_to_window_with_margin(px(4.0)).child(
                    div()
                        .id(("px-combo-list", i))
                        .occlude()
                        .min_w(px(96.0))
                        .py(px(3.0))
                        .rounded(px(3.0))
                        .scaled_border(1.0)
                        .border_color(hsla(c::GUTTER))
                        .bg(hsla(c::MENU))
                        .text_size(px(12.0))
                        .text_color(hsla(c::TEXT))
                        .children(rows),
                ),
            )
            .with_priority(4))
        });
        div()
            .flex()
            .items_center()
            .gap(px(6.0))
            .child(div().whitespace_nowrap().child(label))
            .child(
                div().relative().child(
                    controls::combo_box(("px-option-combo", i), chosen, 96.0)
                        .on_click(cx.listener(move |v, _, _, cx| {
                            v.options_bar.open_combo = if v.options_bar.open_combo == Some(i) { None } else { Some(i) };
                            cx.notify();
                        }))
                        .children(list),
                ),
            )
            .into_any_element()
    }

    /// Whether a text box of the window has the keyboard (`IsTextInput`): the zoom box or a number box of the bar.
    pub(crate) fn typing_in_text_box(&self, window: &Window, cx: &gpui::App) -> bool {
        self.zoom_box.read(cx).focus_handle(cx).is_focused(window)
            || self.palette_has_keyboard(window, cx)
            || self.color_panel.hex_has_keyboard(window, cx)
            || self.layers_panel.slider_focus.as_ref().is_some_and(|f| f.is_focused(window))
            || self.options_bar.inputs.iter().flatten().any(|n| n.state.read(cx).focus_handle(cx).is_focused(window))
            || self.typing_duration(window, cx)
    }

    /// `NumericUpDown`'s spin (Up or Down in the focused box, or the wheel over box `only` while it has the keyboard):
    /// the value steps by 1 within the range; a box without a number goes to the minimum going up and the maximum going
    /// down. Returns whether a box took it.
    pub(crate) fn spin_number_box(&mut self, up: bool, only: Option<usize>, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let focused = |n: &NumberInput| n.state.read(cx).focus_handle(cx).is_focused(window);
        let found = match only {
            Some(i) => self.options_bar.inputs.get(i).and_then(|n| n.as_ref()).filter(|n| focused(n)),
            None => self.options_bar.inputs.iter().flatten().find(|n| focused(n)),
        };
        let Some(n) = found else { return false };
        let (state, min, max, set) = (n.state.clone(), n.min, n.max, n.set.clone());
        let next = match state.read(cx).value().trim().parse::<f64>() {
            Ok(v) => (v.trunc() as i64 + if up { 1 } else { -1 }).clamp(min as i64, max as i64) as i32,
            Err(_) => if up { min } else { max },
        };
        state.set_text(next.to_string(), window, cx);
        set(self, next, window, cx);
        true
    }

    /// A press outside the open preset menu or combo list closes it and goes no further (`Popup` light dismiss).
    pub(crate) fn options_popup_layer(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        if self.options_bar.preset_menu.is_none() && self.options_bar.open_combo.is_none() && self.options_bar.brush_menu.is_none() && self.palette_panel.menu.is_none() && self.layers_panel.menu.is_none() && self.timeline.menu.is_none() && !self.toolbar_flyout_open() {
            return None;
        }
        let view = cx.entity().downgrade();
        // The brush menu is a `ContextMenu`, which passes the press that closes it on; the others are popups.
        let kind = if self.options_bar.brush_menu.is_some() || self.palette_panel.menu.is_some() || self.layers_panel.menu.is_some() || self.timeline.menu.is_some() { sharex_ui::dismiss::Kind::ContextMenu } else { sharex_ui::dismiss::Kind::Popup };
        Some(sharex_ui::flyout::dismiss_layer(kind, move |_, cx| {
            let _ = view.update(cx, |v, cx| {
                v.options_bar.preset_menu = None;
                v.options_bar.open_combo = None;
                v.close_brush_menu();
                v.palette_panel.menu = None;
                v.layers_panel.menu = None;
                v.timeline.menu = None;
                v.close_toolbar_flyout();
                cx.notify();
            });
        }))
    }

    /// The preset button's menu: the tools of the active tool's group (`MenuFlyout` of `Tools.GroupOf(tool).Tools`).
    fn open_preset_menu(&mut self, cx: &mut Context<Self>) {
        if self.options_bar.preset_menu.take().is_some() {
            cx.notify();
            return;
        }
        let group: Vec<sharex_pixel_editor::tools::ToolId> = self.tools.group_of(self.tools.active_id()).tools.clone();
        let weak = cx.entity().downgrade();
        let close = weak.clone();
        let look = chrome::menu_look(cx);
        let menu = cx.new(move |_| {
            sharex_ui::flyout::FlyoutMenu::new(
                "px-preset-menu",
                move |_| {
                    group
                        .iter()
                        .map(|&tool| {
                            let weak = weak.clone();
                            sharex_ui::flyout::FlyoutEntry::item(tr(tool.title()), tool_icon(tool), move |cx| {
                                // The menu's window is being updated while the item runs.
                                let weak = weak.clone();
                                cx.defer(move |cx| {
                                    let _ = weak.update(cx, |v, cx| {
                                        v.options_bar.preset_menu = None;
                                        v.tools.select(&mut v.editor, tool);
                                        v.after_tool(cx);
                                    });
                                });
                            })
                        })
                        .collect()
                },
                move |_, cx| {
                    let _ = close.update(cx, |v, cx| {
                        v.options_bar.preset_menu = None;
                        cx.notify();
                    });
                },
            )
            .look(look)
            .priority(4)
        });
        self.options_bar.preset_menu = Some(menu);
        cx.notify();
    }
}

/// The brush menu's look: a `ContextMenu` of the editor's theme, measured on the C# brush menu. Its text is 13px, its
/// radio column (16, then 12) shows only once a brush is checked, and the 16px previews have a column of their own,
/// 12 before the text.
fn brush_menu_look(cx: &gpui::App) -> std::rc::Rc<sharex_ui::flyout::MenuLook> {
    let mut look = (*chrome::menu_look(cx)).clone();
    look.text_size = 13.0;
    look.check_gap = 12.0;
    look.check_column_when_checked = true;
    look.icon_column = 16.0;
    look.icon_size = 16.0;
    look.icon_gap = 12.0;
    std::rc::Rc::new(look)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_view_toggles_switch_the_settings_as_the_commands_do() {
        let mut set = EditorSettings::default();
        assert!(run_view_toggle(&mut set, "view.symmetryHorizontal"));
        assert_eq!(set.symmetry, SymmetryMode::Horizontal);
        run_view_toggle(&mut set, "view.symmetryVertical");
        assert_eq!(set.symmetry, SymmetryMode::Both);
        run_view_toggle(&mut set, "view.symmetryHorizontal");
        assert_eq!(set.symmetry, SymmetryMode::Vertical);
        run_view_toggle(&mut set, "view.tiled");
        assert_eq!(set.tiled, TiledMode::Both);
        run_view_toggle(&mut set, "view.tiled");
        assert_eq!(set.tiled, TiledMode::None);
        let grid = set.show_pixel_grid;
        run_view_toggle(&mut set, "view.pixelGrid");
        assert_eq!(set.show_pixel_grid, !grid);
        assert!(!run_view_toggle(&mut set, "file.open"));
        assert_eq!(view_toggles(&set).iter().filter(|t| t.is_none()).count(), 2);
    }
}
