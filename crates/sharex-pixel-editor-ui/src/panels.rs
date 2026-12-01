//! The dock's panels (`UI/Panels`, `PanelDock`): the dock is the Photo editor's ([`sharex_photo_editor_ui::dock_view`]),
//! as the C# docks differ only in the panels, the default layout, the menu's texts and its last item (Reset Panels
//! here, Close Tab Group there). The layout is saved as `PixelEditor.json`'s `Panels`.

use gpui::{AnyElement, Context, IntoElement, Styled, Window, div};
use sharex_icons::pixel_editor as icons;
use sharex_l10n::{Key, pixel_editor as s, tr};
use sharex_photo_editor_ui::dock;
use sharex_photo_editor_ui::dock_view::{DockHost, DockState, DockTexts, LastItem};
use sharex_photo_editor_ui::settings::PanelGroupLayout;
use sharex_pixel_editor::settings::DockGroupLayout;

use crate::window::PixelEditorWindow;

/// Every panel in the order the window makes them (`new PanelDock(this, [...])`), which the Panels menu and the
/// command palette list them in, with its title (`EditorPanel.Title`).
pub(crate) const PANELS: [(&str, Key); 6] = [
    ("color", s::Panel_Color),
    ("palette", s::Panel_Palette),
    ("layers", s::Panel_Layers),
    ("preview", s::Panel_Preview),
    ("history", s::Panel_History),
    ("tiles", s::Panel_Tiles),
];

/// A panel's title, empty for an unknown one.
pub(crate) fn title(id: &str) -> &'static str {
    PANELS.iter().find(|(p, _)| *p == id).map(|(_, k)| tr(*k)).unwrap_or_default()
}

/// `PanelDock.DefaultLayout`: Color; Palette and Tiles; Layers and History; Preview.
pub(crate) fn default_layout() -> Vec<PanelGroupLayout> {
    let group = |panels: &[&str], height: f64| PanelGroupLayout {
        panels: panels.iter().map(|p| p.to_string()).collect(),
        selected: Some(panels[0].to_string()),
        collapsed: false,
        height,
    };
    vec![group(&["color"], 1.0), group(&["palette", "tiles"], 1.0), group(&["layers", "history"], 1.25), group(&["preview"], 0.85)]
}

/// The layout the dock starts with: the saved one when it has groups and every panel in them is one of [`PANELS`], else
/// the default.
pub(crate) fn from_settings(saved: &[DockGroupLayout]) -> Vec<PanelGroupLayout> {
    let saved: Vec<PanelGroupLayout> = saved
        .iter()
        .map(|g| PanelGroupLayout { panels: g.panels.clone(), selected: g.selected.clone(), collapsed: g.collapsed, height: g.height })
        .collect();
    dock::from_saved(&saved, |p| PANELS.iter().any(|(id, _)| *id == p), default_layout)
}

/// The layout as the settings keep it.
pub(crate) fn to_settings(layout: &[PanelGroupLayout]) -> Vec<DockGroupLayout> {
    layout
        .iter()
        .map(|g| DockGroupLayout { panels: g.panels.clone(), selected: g.selected.clone(), collapsed: g.collapsed, height: g.height })
        .collect()
}

impl DockHost for PixelEditorWindow {
    fn dock(&mut self) -> &mut DockState {
        &mut self.dock
    }

    fn dock_ref(&self) -> &DockState {
        &self.dock
    }

    fn panel_title(&self, id: &str) -> &'static str {
        title(id)
    }

    fn panel_body(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        match id {
            "color" => self.color_panel(window, cx),
            "palette" => self.palette_panel(window, cx),
            "history" => self.history_panel(window, cx),
            "tiles" => self.tiles_panel(window, cx),
            "layers" => self.layers_panel(window, cx),
            "preview" => self.preview_panel(window, cx),
            _ => div().flex_1().into_any_element(),
        }
    }

    fn dock_texts(&self) -> DockTexts {
        DockTexts {
            menu_icon: icons::PANEL_MENU,
            menu_tip: tr(s::Dock_PanelMenu),
            move_to_group: tr(s::Dock_MoveToGroup),
            move_to_new_group: tr(s::Dock_MoveToNewGroup),
            expand: tr(s::Dock_Expand),
            collapse: tr(s::Dock_Collapse),
            close_panel: tr(s::Dock_ClosePanel),
            last: LastItem::Reset(tr(s::Command_ResetPanels), default_layout),
        }
    }
}

impl PixelEditorWindow {
    /// `TogglePanel`: a panel showing in an expanded group closes; otherwise it shows.
    pub(crate) fn toggle_panel(&mut self, id: &str, cx: &mut Context<Self>) {
        dock::toggle(&mut self.dock.layout, id);
        self.dock.changed();
        cx.notify();
    }

    /// `ShowPanel`: the panel's group shows it, open; a panel in no group goes at the end of the last one.
    pub(crate) fn show_panel(&mut self, id: &str, cx: &mut Context<Self>) {
        dock::show(&mut self.dock.layout, id);
        self.dock.changed();
        cx.notify();
    }

    /// `ResetLayout`.
    pub(crate) fn reset_panels(&mut self) {
        self.dock.layout = default_layout();
        self.dock.changed();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_saved_layout_is_kept_only_when_it_knows_every_panel() {
        let saved = vec![DockGroupLayout { panels: vec!["tiles".into(), "color".into()], selected: None, collapsed: true, height: 2.0 }];
        let layout = from_settings(&saved);
        assert_eq!(layout.len(), 1);
        assert_eq!(layout[0].selected.as_deref(), Some("tiles"));
        assert_eq!(to_settings(&layout)[0], DockGroupLayout { selected: Some("tiles".into()), ..saved[0].clone() });
        // A panel the window doesn't have (the Photo editor's), or no groups: the default.
        let other = vec![DockGroupLayout { panels: vec!["swatches".into()], ..DockGroupLayout::default() }];
        assert_eq!(from_settings(&other), default_layout());
        assert_eq!(from_settings(&[]), default_layout());
    }

    #[test]
    fn every_panel_has_a_title_and_the_default_layout_holds_them_all() {
        let layout = default_layout();
        for (id, _) in PANELS {
            assert!(!title(id).is_empty());
            assert!(dock::is_visible(&layout, id), "{id}");
        }
        assert!(dock::is_shown(&layout, "color") && !dock::is_shown(&layout, "tiles"));
    }
}
