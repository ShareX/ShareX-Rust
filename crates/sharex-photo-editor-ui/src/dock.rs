//! The right-hand dock (`UI/Panels/PanelDock.cs`): stacked groups of tabbed panels, each group collapsible and as
//! tall as its share of the dock, with splitters between them; panels move between groups or close through the
//! tab's menu and the Window menu. The layout is `PhotoEditor.json`'s `Panels`.
//!
//! The layout's operations are here, without the window; the window draws the groups and their panels.

use crate::settings::PanelGroupLayout;
use sharex_l10n::{photo_editor as s, Key};

/// Every panel, by id, with its title (`EditorPanel.Id`, `Title`).
pub const PANELS: &[(&str, Key)] = &[
    ("color", s::EditorCommands_Color),
    ("swatches", s::EditorCommands_Swatches),
    ("properties", s::EditorCommands_Properties),
    ("adjustments", s::EditorCommands_Adjustments),
    ("brushes", s::EditorCommands_Brushes),
    ("layers", s::EditorCommands_Layers),
    ("channels", s::EditorCommands_Channels),
    ("paths", s::EditorCommands_Paths),
    ("history", s::EditorCommands_History),
    ("navigator", s::EditorCommands_Navigator),
    ("info", s::EditorCommands_Info),
];

/// The splitters' height: `GridSplitter` with `Height = 2` is held at Fluent's `MinHeight` of 6 (as the dock's own
/// splitter is at its `MinWidth`), measured on the reference.
pub const SPLITTER: f32 = 6.0;

/// A panel's title.
pub fn title(id: &str) -> Option<Key> {
    PANELS.iter().find(|(p, _)| *p == id).map(|(_, k)| *k)
}

/// `DefaultLayout`: Color and Swatches; Properties, Adjustments and Brushes; Layers, Channels and Paths; History,
/// Navigator and Info.
pub fn default_layout() -> Vec<PanelGroupLayout> {
    let group = |panels: &[&str], height: f64| PanelGroupLayout {
        panels: panels.iter().map(|p| p.to_string()).collect(),
        selected: Some(panels[0].to_string()),
        collapsed: false,
        height,
    };
    vec![
        group(&["color", "swatches"], 1.05),
        group(&["properties", "adjustments", "brushes"], 1.25),
        group(&["layers", "channels", "paths"], 1.6),
        group(&["history", "navigator", "info"], 0.9),
    ]
}

/// The layout the dock starts with: the saved one when it has groups and knows every panel in them, else the default.
pub fn from_settings(saved: &[PanelGroupLayout]) -> Vec<PanelGroupLayout> {
    if !saved.is_empty() && saved.iter().flat_map(|g| &g.panels).all(|p| title(p).is_some()) {
        let mut layout = saved.to_vec();
        for group in &mut layout {
            // `group.Selected ??= group.Panels.FirstOrDefault()`.
            if group.selected.is_none() {
                group.selected = group.panels.first().cloned();
            }
        }
        layout
    } else {
        default_layout()
    }
}

/// `IsPanelVisible`: whether a group holds the panel.
pub fn is_visible(layout: &[PanelGroupLayout], id: &str) -> bool {
    layout.iter().any(|g| g.panels.iter().any(|p| p == id))
}

/// `ShowPanel`: the panel's tab selected and its group expanded; a hidden panel joins the last group.
pub fn show(layout: &mut Vec<PanelGroupLayout>, id: &str) {
    let index = match layout.iter().position(|g| g.panels.iter().any(|p| p == id)) {
        Some(i) => i,
        None => {
            if layout.is_empty() {
                layout.push(PanelGroupLayout::default());
            }
            let last = layout.len() - 1;
            layout[last].panels.push(id.to_string());
            last
        }
    };
    let group = &mut layout[index];
    group.selected = Some(id.to_string());
    group.collapsed = false;
}

/// `TogglePanel`: a panel showing in an expanded group closes; otherwise it shows.
pub fn toggle(layout: &mut Vec<PanelGroupLayout>, id: &str) {
    match layout.iter().find(|g| g.panels.iter().any(|p| p == id)) {
        Some(g) if g.selected.as_deref() == Some(id) && !g.collapsed => close(layout, id),
        _ => show(layout, id),
    }
}

/// `ClosePanel`: the panel out of its group (the group's first panel selected if it was), empty groups gone.
pub fn close(layout: &mut Vec<PanelGroupLayout>, id: &str) {
    for group in layout.iter_mut() {
        group.panels.retain(|p| p != id);
        if group.selected.as_deref() == Some(id) {
            group.selected = group.panels.first().cloned();
        }
    }
    layout.retain(|g| !g.panels.is_empty());
}

/// `MovePanel`: the panel into group `target` (by index before the move), or into a new group at the bottom.
pub fn move_to(layout: &mut Vec<PanelGroupLayout>, id: &str, target: Option<usize>) {
    // The target by identity, as the groups before it may go once empty.
    let marker = target.and_then(|t| layout.get(t)).map(|g| g.panels.clone());
    for group in layout.iter_mut() {
        group.panels.retain(|p| p != id);
        if group.selected.as_deref() == Some(id) {
            group.selected = group.panels.first().cloned();
        }
    }
    let index = match marker.and_then(|m| layout.iter().position(|g| m.iter().filter(|p| *p != id).eq(g.panels.iter()))) {
        Some(i) => i,
        None => {
            layout.push(PanelGroupLayout::default());
            layout.len() - 1
        }
    };
    let group = &mut layout[index];
    group.panels.push(id.to_string());
    group.selected = Some(id.to_string());
    layout.retain(|g| !g.panels.is_empty());
}

/// A tab's press (`tab.PointerPressed`): a double press, or a press on the selected tab of an expanded group, collapses
/// or expands the group; another tab is selected and its group expanded.
pub fn press_tab(group: &mut PanelGroupLayout, id: &str, double: bool) {
    if double || (group.selected.as_deref() == Some(id) && !group.collapsed) {
        group.collapsed = !group.collapsed;
    } else {
        group.selected = Some(id.to_string());
        group.collapsed = false;
    }
}

/// The groups' heights in a dock `height` tall (`Grid` rows: a collapsed group is its 26px header; the others share
/// the rest by their `Height` stars, at least 0.2, each at least 60), less the splitters between them.
pub fn group_heights(layout: &[PanelGroupLayout], height: f32) -> Vec<f32> {
    const HEADER: f32 = 26.0;
    const MIN: f32 = 60.0;
    let splitters = SPLITTER * layout.len().saturating_sub(1) as f32;
    let fixed: f32 = layout.iter().filter(|g| g.collapsed).count() as f32 * HEADER;
    let room = (height - splitters - fixed).max(0.0);
    let stars: f32 = layout.iter().filter(|g| !g.collapsed).map(|g| g.height.max(0.2) as f32).sum();
    // Avalonia gives each star row its share, raises those under their minimum to it, and shares the rest again.
    let mut sizes: Vec<Option<f32>> = layout.iter().map(|g| g.collapsed.then_some(HEADER)).collect();
    let mut left = room;
    let mut open_stars = stars;
    loop {
        let mut changed = false;
        for (i, g) in layout.iter().enumerate() {
            if sizes[i].is_some() {
                continue;
            }
            let star = g.height.max(0.2) as f32;
            if open_stars > 0.0 && left * star / open_stars < MIN {
                sizes[i] = Some(MIN);
                left -= MIN;
                open_stars -= star;
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
    layout
        .iter()
        .enumerate()
        .map(|(i, g)| sizes[i].unwrap_or_else(|| if open_stars > 0.0 { left.max(0.0) * g.height.max(0.2) as f32 / open_stars } else { 0.0 }))
        .collect()
}

/// A splitter between groups `above` and `above + 1` dragged by `dy`: the two rows trade height, neither below its
/// minimum, and their stars follow (`GridSplitter`); the other rows keep theirs.
pub fn drag_splitter(layout: &mut [PanelGroupLayout], heights: &[f32], above: usize, dy: f32) {
    const MIN: f32 = 60.0;
    let below = above + 1;
    if below >= layout.len() || layout[above].collapsed || layout[below].collapsed {
        return;
    }
    let total = heights[above] + heights[below];
    let top = (heights[above] + dy).clamp(MIN.min(total / 2.0), (total - MIN).max(total / 2.0));
    let stars = layout[above].height.max(0.2) + layout[below].height.max(0.2);
    if total > 0.0 {
        layout[above].height = stars * (top / total) as f64;
        layout[below].height = stars * ((total - top) / total) as f64;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(layout: &[PanelGroupLayout]) -> Vec<Vec<&str>> {
        layout.iter().map(|g| g.panels.iter().map(String::as_str).collect()).collect()
    }

    #[test]
    fn toggling_a_shown_panel_closes_it_and_again_brings_it_to_the_last_group() {
        let mut l = default_layout();
        toggle(&mut l, "color");
        assert_eq!(ids(&l)[0], vec!["swatches"]);
        assert_eq!(l[0].selected.as_deref(), Some("swatches"));
        toggle(&mut l, "color");
        assert_eq!(ids(&l)[3], vec!["history", "navigator", "info", "color"]);
        assert_eq!(l[3].selected.as_deref(), Some("color"));
    }

    #[test]
    fn toggling_a_panel_behind_another_tab_selects_it() {
        let mut l = default_layout();
        toggle(&mut l, "swatches");
        assert_eq!(l[0].selected.as_deref(), Some("swatches"));
        assert!(is_visible(&l, "swatches"));
    }

    #[test]
    fn moving_the_last_panel_out_of_a_group_drops_the_group() {
        let mut l = default_layout();
        move_to(&mut l, "color", Some(1));
        move_to(&mut l, "swatches", Some(1));
        assert_eq!(l.len(), 3);
        assert_eq!(ids(&l)[0], vec!["properties", "adjustments", "brushes", "color", "swatches"]);
        move_to(&mut l, "info", None);
        assert_eq!(ids(&l).last().unwrap(), &vec!["info"]);
    }

    #[test]
    fn a_press_on_the_selected_tab_collapses_its_group() {
        let mut g = default_layout().remove(0);
        press_tab(&mut g, "color", false);
        assert!(g.collapsed);
        press_tab(&mut g, "swatches", false);
        assert!(!g.collapsed);
        assert_eq!(g.selected.as_deref(), Some("swatches"));
        press_tab(&mut g, "color", true);
        assert!(g.collapsed);
    }

    #[test]
    fn groups_share_the_dock_by_their_stars_and_a_collapsed_one_is_its_header() {
        let l = default_layout();
        let h = group_heights(&l, 4.8 + 18.0);
        // 4.8 stars over 4.8px would be under the 60px minimum: every row gets 60.
        assert!(h.iter().all(|&v| v == 60.0));
        // The reference's dock at 1500 x 920: 824 high, groups 176, 210, 269 and 151 (rounded).
        let h = group_heights(&l, 824.0);
        assert_eq!(h.iter().map(|v| v.round()).collect::<Vec<_>>(), vec![176.0, 210.0, 269.0, 151.0]);
        assert!((h[2] / h[3] - 1.6 / 0.9).abs() < 0.01);
        let mut c = l.clone();
        c[0].collapsed = true;
        assert_eq!(group_heights(&c, 824.0)[0], 26.0);
    }

    #[test]
    fn a_saved_layout_with_an_unknown_panel_falls_back_to_the_default() {
        let mut saved = default_layout();
        saved[0].panels.push("timeline".into());
        assert_eq!(ids(&from_settings(&saved)), ids(&default_layout()));
    }
}
