//! The font family picker popup (`FontFamilyPickerDropdown`): a search box over the installed fonts, each shown in its
//! own font. Enter picks the first match; Escape clears the search, or closes the popup when it is empty.

use gpui::component::input::{Input, InputEvent, InputState};
use gpui::{
    div, prelude::FluentBuilder, px, uniform_list, AppContext, Context, Entity, EventEmitter, Focusable, InteractiveElement,
    IntoElement, KeyDownEvent, ParentElement, Render, SharedString, StatefulInteractiveElement, Styled, Subscription,
    UniformListScrollHandle, Window,
};
use sharex_l10n::{image_editor as s, tr};
use sharex_ui::{hsla, Theme};

#[derive(Clone, Debug, PartialEq)]
pub enum FontPickerEvent {
    Selected(String),
    Close,
}

pub struct FontFamilyPicker {
    search: Entity<InputState>,
    selected: String,
    /// Indexes into the font list that match the search.
    matches: Vec<usize>,
    scroll: UniformListScrollHandle,
    _subscription: Subscription,
}

impl EventEmitter<FontPickerEvent> for FontFamilyPicker {}

/// Whether `family` matches `query`, ignoring case, spaces and punctuation, so "segoeui" matches "Segoe UI"
/// (`CompareOptions.IgnoreCase | IgnoreSymbols`).
pub fn matches_search(family: &str, query: &str) -> bool {
    let fold = |s: &str| s.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect::<String>();
    let q = fold(query);
    q.is_empty() || fold(family).contains(&q)
}

impl FontFamilyPicker {
    pub fn new(selected: String, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder(tr(s::FontFamilyPickerDropdown_SearchfontsEllipsis)));
        let sub = cx.subscribe(&search, |this: &mut Self, _, e: &InputEvent, cx| {
            if matches!(e, InputEvent::Change) {
                this.filter(cx);
            }
        });
        let focus = search.focus_handle(cx);
        window.focus(&focus, cx);
        let mut picker = Self { search, selected, matches: Vec::new(), scroll: UniformListScrollHandle::new(), _subscription: sub };
        picker.filter(cx);
        // Open at the selected family.
        if let Some(i) = picker.matches.iter().position(|&i| sharex_render::text::font_families()[i] == picker.selected) {
            picker.scroll.scroll_to_item(i, gpui::ScrollStrategy::Center);
        }
        picker
    }

    fn filter(&mut self, cx: &mut Context<Self>) {
        let query = self.search.read(cx).value().to_string();
        self.matches = sharex_render::text::font_families().iter().enumerate().filter(|(_, f)| matches_search(f, &query)).map(|(i, _)| i).collect();
        self.scroll.scroll_to_item(0, gpui::ScrollStrategy::Top);
        cx.notify();
    }

    /// Whether the search box has the keyboard focus, so typed keys are not editor hotkeys.
    pub fn is_typing(&self, window: &Window, cx: &gpui::App) -> bool {
        self.search.read(cx).focus_handle(cx).is_focused(window)
    }

    fn on_key_down(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        match e.keystroke.key.as_str() {
            "enter" => {
                if let Some(&i) = self.matches.first() {
                    cx.emit(FontPickerEvent::Selected(sharex_render::text::font_families()[i].clone()));
                }
                cx.stop_propagation();
            }
            "escape" => {
                if self.search.read(cx).value().is_empty() {
                    cx.emit(FontPickerEvent::Close);
                } else {
                    self.search.update(cx, |s, cx| s.set_value("", window, cx));
                }
                cx.stop_propagation();
            }
            _ => {}
        }
    }
}

impl Render for FontFamilyPicker {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = Theme::get(cx).palette.clone();
        let entity = cx.entity();
        let matches = self.matches.clone();
        let selected = self.selected.clone();
        let hover = hsla(p.control_background_disabled);
        let lp = p.clone();
        let list = uniform_list("font-families", matches.len(), move |range, _window, _cx| {
            let p = &lp;
            range
                .map(|n| {
                    let family = sharex_render::text::font_families()[matches[n]].clone();
                    let active = family == selected;
                    let e = entity.clone();
                    let name: SharedString = family.clone().into();
                    let tip = name.clone();
                    div()
                        .id(("font", n))
                        .w_full()
                        .h(px(32.0))
                        .px(px(8.0))
                        .rounded(px(4.0))
                        .flex()
                        .items_center()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_size(px(14.0))
                        .font_family(name.clone())
                        .text_color(hsla(if active { p.accent_foreground } else { p.text }))
                        .when(active, |d| d.bg(sharex_ui::accent_gradient(p)))
                        .when(!active, move |d| d.hover(move |s| s.bg(hover)))
                        .tooltip(move |window, cx| sharex_ui::tooltip::Tooltip::view(tip.clone(), window, cx))
                        .child(name)
                        .on_click(move |_, _, cx| e.update(cx, |_, cx| cx.emit(FontPickerEvent::Selected(family.clone()))))
                })
                .collect()
        })
        .track_scroll(&self.scroll)
        .h(px((self.matches.len() as f32 * 32.0).min(360.0)));
        div()
            .id("font-family-picker")
            .w(px(260.0))
            .flex()
            .flex_col()
            .on_key_down(cx.listener(Self::on_key_down))
            .child(
                sharex_ui::form::text_box_frame(true, &p).mb(px(4.0)).h(px(32.0)).px(px(8.0)).rounded(px(4.0)).flex().items_center().child(Input::new(&self.search).appearance(false).px_0()),
            )
            .when(self.matches.is_empty(), |d| {
                d.child(div().mx(px(8.0)).my(px(6.0)).text_size(px(12.0)).text_color(hsla(p.text_secondary)).child(tr(s::FontFamilyPickerDropdown_Nomatchingfonts)))
            })
            .child(list)
    }
}

#[cfg(test)]
mod tests {
    use super::matches_search;

    #[test]
    fn search_ignores_case_spaces_and_symbols() {
        assert!(matches_search("Segoe UI", "segoeui"));
        assert!(matches_search("Segoe UI", "UI"));
        assert!(matches_search("Times New Roman", ""));
        assert!(matches_search("Fira Code", "fira-co"));
        assert!(!matches_search("Arial", "segoe"));
    }
}
