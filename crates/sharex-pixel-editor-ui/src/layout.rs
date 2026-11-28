//! Which parts of the window show and how big the dock and timeline are (`PixelEditorWindow.ApplyVisibility`), as
//! plain arithmetic so it is tested without a window.

use sharex_pixel_editor::settings::EditorSettings;

/// What the window shows, as `ApplyVisibility` sets it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Visibility {
    pub title_bar: bool,
    pub toolbar: bool,
    pub options: bool,
    /// The right dock and its splitter.
    pub dock: bool,
    /// The dock column's width and minimum width; 0 while the dock is hidden.
    pub dock_width: f64,
    pub dock_min_width: f64,
    /// The top and left rulers and their corner.
    pub rulers: bool,
    /// The timeline and its splitter.
    pub timeline: bool,
    /// The timeline row's height and minimum height; 0 while the timeline is hidden.
    pub timeline_height: f64,
    pub timeline_min_height: f64,
    /// The document tabs.
    pub tabs: bool,
    /// The start screen, shown while no sprite is open.
    pub start_screen: bool,
}

/// `ApplyVisibility`: `panels_hidden` is the Tab key's state (`TogglePanels`), `full_screen` the window's, and
/// `has_sprite` whether a sprite is open.
pub fn visibility(settings: &EditorSettings, panels_hidden: bool, full_screen: bool, has_sprite: bool) -> Visibility {
    let panels = !panels_hidden;
    let dock = panels && settings.right_dock_visible;
    let timeline = panels && settings.timeline_visible && has_sprite;
    Visibility {
        title_bar: !full_screen,
        toolbar: panels && settings.toolbar_visible,
        options: panels && settings.options_visible,
        dock,
        dock_width: if dock { clamp(settings.right_dock_width, 220.0, 600.0) } else { 0.0 },
        dock_min_width: if dock { 200.0 } else { 0.0 },
        rulers: settings.show_rulers && has_sprite,
        timeline,
        timeline_height: if timeline { clamp(settings.timeline_height, 90.0, 600.0) } else { 0.0 },
        timeline_min_height: if timeline { 80.0 } else { 0.0 },
        tabs: has_sprite,
        start_screen: !has_sprite,
    }
}

/// The initial dock width and timeline height (the column and row the constructor makes, before any
/// `ApplyVisibility`).
pub fn initial_sizes(settings: &EditorSettings) -> (f64, f64) {
    (clamp(settings.right_dock_width, 220.0, 600.0), clamp(settings.timeline_height, 90.0, 600.0))
}

/// `Math.Clamp(double)` for the normalized settings (unlike `Math.Clamp`, NaN would give `min`; it doesn't arise).
fn clamp(value: f64, min: f64, max: f64) -> f64 {
    value.max(min).min(max)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_start_screen_shows_until_a_sprite_opens() {
        let s = EditorSettings::default();
        let v = visibility(&s, false, false, false);
        assert!(v.start_screen && !v.tabs && !v.timeline && !v.rulers);
        assert!(v.title_bar && v.toolbar && v.options && v.dock);
        assert_eq!((v.dock_width, v.dock_min_width), (290.0, 200.0));
        assert_eq!((v.timeline_height, v.timeline_min_height), (0.0, 0.0));
        let v = visibility(&s, false, false, true);
        assert!(!v.start_screen && v.tabs && v.timeline);
        assert_eq!((v.timeline_height, v.timeline_min_height), (196.0, 80.0));
    }

    #[test]
    fn tab_hides_the_panels_and_full_screen_the_title_bar() {
        let s = EditorSettings { show_rulers: true, right_dock_width: 900.0, timeline_height: 10.0, ..EditorSettings::default() };
        let v = visibility(&s, true, true, true);
        assert!(!v.title_bar && !v.toolbar && !v.options && !v.dock && !v.timeline);
        // Rulers and tabs aren't panels.
        assert!(v.rulers && v.tabs);
        assert_eq!(v.dock_width, 0.0);
        let v = visibility(&s, false, false, true);
        assert_eq!((v.dock_width, v.timeline_height), (600.0, 90.0));
        assert_eq!(initial_sizes(&s), (600.0, 90.0));
        let s = EditorSettings { right_dock_visible: false, timeline_visible: false, toolbar_visible: false, options_visible: false, ..s };
        let v = visibility(&s, false, false, true);
        assert!(!v.dock && !v.timeline && !v.toolbar && !v.options);
    }
}
