//! The dock's panels (`UI/Panels`). Until the dock itself is shared with the Photo editor (#125, part 6), the dock
//! area shows `PanelDock.DefaultLayout`'s groups stacked in their shares, each with its selected panel's title over
//! its body, without tabs, splitters or menus.

use gpui::{AnyElement, Context, IntoElement, ParentElement, Styled, Window, div, px};
use sharex_l10n::{pixel_editor as s, tr};
use sharex_theme::photo_editor::colors as c;
use sharex_theme::pixel_editor::colors as pc;
use sharex_ui::hsla;

use crate::window::PixelEditorWindow;

/// `PanelDock.DefaultLayout`: each group's selected panel and its share of the height.
const DEFAULT_GROUPS: [(&str, f32); 4] = [("color", 1.0), ("palette", 1.0), ("layers", 1.25), ("preview", 0.85)];

impl PixelEditorWindow {
    /// A panel's title (`EditorPanel.Title`).
    fn panel_title(id: &str) -> &'static str {
        match id {
            "color" => tr(s::Panel_Color),
            "palette" => tr(s::Panel_Palette),
            "layers" => tr(s::Panel_Layers),
            "preview" => tr(s::Panel_Preview),
            _ => "",
        }
    }

    /// A panel's body, or nothing for the panels still to come.
    fn panel_body(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        match id {
            "color" => Some(self.color_panel(window, cx)),
            "palette" => Some(self.palette_panel(cx)),
            "history" => Some(self.history_panel(cx)),
            "tiles" => Some(self.tiles_panel(window, cx)),
            "layers" => Some(self.layers_panel(window, cx)),
            "preview" => Some(self.preview_panel(window, cx)),
            _ => None,
        }
    }

    /// The dock area: the default groups, each a 26 high strip with its panel's title over the body.
    pub(crate) fn panels(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let groups: Vec<AnyElement> = DEFAULT_GROUPS
            .iter()
            .map(|&(id, share)| {
                let body = self.panel_body(id, window, cx);
                // A star row's share (`Height = n*`).
                div()
                    .flex_grow(share)
                    .flex_basis(px(0.0))
                    .flex_shrink(1.0)
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .child(div().flex_none().h(px(26.0)).px(px(10.0)).flex().items_center().bg(hsla(pc::STRIP)).text_color(hsla(c::TEXT)).child(Self::panel_title(id)))
                    .child(div().flex_1().min_h_0().bg(hsla(c::CHROME)).children(body))
                    .into_any_element()
            })
            .collect();
        div().size_full().flex().flex_col().gap(px(2.0)).bg(hsla(c::GUTTER)).children(groups)
    }
}
