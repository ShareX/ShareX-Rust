//! The active tool on the canvas (`CanvasView`'s pointer handlers and `PixelEditorWindow.OnKeyDownTunnel`): presses,
//! drags and releases go to the tool as sprite positions, the Spray tool's timer runs while its button is held, keys
//! reach the tool before the tool shortcuts, Alt turns a painting tool into the Eyedropper while held, and the Move tool
//! drags the guides.

use std::time::Duration;

use gpui::{Context, CursorStyle, Keystroke, MouseButton};
use sharex_pixel_editor::tools::{CursorKind, Key, Modifiers, ToolId, ToolPointer};

use crate::rulers::GuideDrag;
use crate::window::PixelEditorWindow;

/// GPUI's modifiers as the tools see them (`KeyModifiers`).
pub(crate) fn modifiers(m: gpui::Modifiers) -> Modifiers {
    Modifiers { shift: m.shift, control: m.control, alt: m.alt, meta: m.platform }
}

/// A key as the tools see it (`Key`), or `None` for a modifier on its own.
pub(crate) fn key(k: &Keystroke) -> Option<Key> {
    Some(match k.key.as_str() {
        "left" => Key::Left,
        "right" => Key::Right,
        "up" => Key::Up,
        "down" => Key::Down,
        "enter" => Key::Enter,
        "escape" => Key::Escape,
        "backspace" => Key::Back,
        "delete" => Key::Delete,
        "shift" | "control" | "alt" | "platform" | "function" => return None,
        s if s.chars().count() == 1 && s.chars().all(|c| c.is_ascii_alphabetic()) => Key::Letter(s.to_ascii_uppercase().chars().next()?),
        _ => Key::Other,
    })
}

/// The canvas cursor a tool asks for (`StandardCursorType`): the system crosshair, the four-way move arrow, the
/// pointing hand and the text cursor.
pub(crate) fn cursor_of(kind: CursorKind) -> CursorStyle {
    match kind {
        CursorKind::Cross => sharex_ui::cursor::system_crosshair(),
        CursorKind::SizeAll => sharex_ui::cursor::size_all(),
        CursorKind::Hand => CursorStyle::PointingHand,
        CursorKind::IBeam => CursorStyle::IBeam,
    }
}

impl PixelEditorWindow {
    /// `MakePointer`: a canvas position as the tool's pointer.
    pub(crate) fn tool_pointer(&self, at: (f64, f64), right: bool, m: gpui::Modifiers) -> Option<ToolPointer> {
        let view = self.editor.view()?;
        let (x, y) = view.to_document(at.0, at.1);
        Some(ToolPointer::at(x, y, right, modifiers(m)))
    }

    /// After the tool acted: the dialogs it asked for (they come with the dialogs, #125 part 8) and a redraw.
    pub(crate) fn after_tool(&mut self, cx: &mut Context<Self>) {
        for request in self.editor.take_requests() {
            log::warn!("Pixel editor: {request:?} needs a dialog that is not ported yet");
        }
        cx.notify();
    }

    /// `OnPointerPressed` for the tools: the Move tool takes a guide under the pointer, a second click goes to the
    /// tool's double-click first, and otherwise the press starts the tool's stroke (one at a time). Returns whether the
    /// canvas took the press.
    pub(crate) fn tool_press(&mut self, button: MouseButton, at: (f64, f64), clicks: usize, m: gpui::Modifiers, cx: &mut Context<Self>) -> bool {
        // A ruler holds the pointer while a guide is dragged out of it.
        if self.canvas.tool_down || self.ruler_drag.is_some() || !matches!(button, MouseButton::Left | MouseButton::Right) {
            return false;
        }
        if button == MouseButton::Left
            && modifiers(m).is_none()
            && self.tools.active_id() == ToolId::Move
            && self.editor.floating().is_none()
            && let Some(index) = self.guide_at(at)
            && let Some(view) = self.editor.view()
        {
            self.ruler_drag = Some(GuideDrag { view: view.id(), index, vertical: view.guides[index].vertical, canvas: true });
            cx.notify();
            return true;
        }
        let right = button == MouseButton::Right;
        let Some(p) = self.tool_pointer(at, right, m) else { return false };
        if clicks == 2 && self.tools.active_mut().double_click(&mut self.editor, p) {
            self.after_tool(cx);
            return true;
        }
        self.canvas.tool_down = true;
        self.canvas.tool_right = right;
        self.tools.active_mut().down(&mut self.editor, p);
        self.start_tool_timer(cx);
        self.after_tool(cx);
        true
    }

    /// `OnPointerMoved` for the tools: a drag while the button is held, else a hover.
    pub(crate) fn tool_move(&mut self, at: (f64, f64), m: gpui::Modifiers, cx: &mut Context<Self>) {
        let Some(p) = self.tool_pointer(at, self.canvas.tool_right, m) else { return };
        self.canvas.hover_pixel = (p.x, p.y);
        if self.canvas.tool_down {
            self.tools.active_mut().drag(&mut self.editor, p);
        } else {
            self.tools.active_mut().hover(&mut self.editor, p);
        }
        self.after_tool(cx);
    }

    /// `OnPointerReleased` for the tools: only the button that started the stroke ends it.
    pub(crate) fn tool_release(&mut self, button: MouseButton, at: (f64, f64), m: gpui::Modifiers, cx: &mut Context<Self>) {
        if !self.canvas.tool_down {
            return;
        }
        let expected = if self.canvas.tool_right { MouseButton::Right } else { MouseButton::Left };
        if button != expected {
            return;
        }
        self.canvas.tool_down = false;
        self.canvas.tool_timer = None;
        if let Some(p) = self.tool_pointer(at, self.canvas.tool_right, m) {
            self.tools.active_mut().up(&mut self.editor, p);
        }
        self.after_tool(cx);
    }

    /// Whether the canvas or a ruler holds the pointer (`Pointer.Capture`): presses elsewhere then do nothing.
    pub(crate) fn pointer_captured(&self) -> bool {
        self.canvas.tool_down || self.ruler_drag.is_some() || self.is_panning()
    }

    /// `AbortTool`: ends a stroke without committing it.
    pub(crate) fn abort_tool(&mut self, cx: &mut Context<Self>) {
        if !self.canvas.tool_down {
            return;
        }
        self.canvas.tool_down = false;
        self.canvas.tool_timer = None;
        self.tools.active_mut().cancel(&mut self.editor);
        self.editor.invalidate_canvas(None);
        self.after_tool(cx);
    }

    /// The Spray tool's timer (`SprayTool`'s `DispatcherTimer`): it sprays while the button is held.
    fn start_tool_timer(&mut self, cx: &mut Context<Self>) {
        let Some(interval) = self.tools.active().tick_interval() else {
            self.canvas.tool_timer = None;
            return;
        };
        let interval = Duration::from_millis(interval.max(1) as u64);
        self.canvas.tool_timer = Some(cx.spawn(async move |v, cx| {
            loop {
                cx.background_executor().timer(interval).await;
                let ticked = v.update(cx, |v, cx| {
                    if !v.canvas.tool_down {
                        return false;
                    }
                    v.tools.active_mut().tick(&mut v.editor);
                    v.after_tool(cx);
                    true
                });
                if !matches!(ticked, Ok(true)) {
                    break;
                }
            }
        }));
    }

    /// `GuideAt`: the guide within 3 screen pixels of a canvas position, while the rulers show.
    pub(crate) fn guide_at(&self, at: (f64, f64)) -> Option<usize> {
        let view = self.editor.view()?;
        if !self.editor.settings.show_rulers {
            return None;
        }
        view.guides.iter().position(|g| {
            let (x, y) = view.to_screen(g.position as f64, g.position as f64);
            if g.vertical { (x - at.0).abs() <= 3.0 } else { (y - at.1).abs() <= 3.0 }
        })
    }

    /// The canvas cursor (`UpdateCursor`): the hand while Space is held or a pan is in progress, the resize cursor
    /// over a guide the Move tool can drag, else the tool's.
    pub(crate) fn canvas_cursor(&self) -> CursorStyle {
        if self.canvas.space_held || self.is_panning() {
            return CursorStyle::PointingHand;
        }
        if !self.canvas.tool_down
            && self.tools.active_id() == ToolId::Move
            && let Some(at) = self.canvas.pointer
            && let Some(i) = self.guide_at(at)
            && let Some(view) = self.editor.view()
        {
            return if view.guides[i].vertical { CursorStyle::ResizeLeftRight } else { CursorStyle::ResizeUpDown };
        }
        cursor_of(self.tools.active().cursor())
    }

    /// `OnKeyDownTunnel` past Space: while a stroke is in progress only Escape and Enter reach the tool; Tab hides
    /// the panels; the tool's own keys; Escape aborts a stroke; then the tool shortcuts. Returns whether the key was
    /// taken. The commands' shortcuts come with the commands (#125 part 5).
    pub(crate) fn tool_key(&mut self, k: &Keystroke, window: &mut gpui::Window, cx: &mut Context<Self>) -> bool {
        let Some(key) = key(k) else { return false };
        let m = modifiers(k.modifiers);
        if self.canvas.tool_down && !matches!(key, Key::Escape | Key::Enter) {
            return true;
        }
        if k.key == "tab" && m.is_none() {
            self.toggle_panels(cx);
            return true;
        }
        if self.tools.active_mut().key_down(&mut self.editor, key, m) {
            self.after_tool(cx);
            return true;
        }
        if key == Key::Escape && self.canvas.tool_down {
            self.abort_tool(cx);
            return true;
        }
        // `CommandRegistry.Match`, matched as the Photo editor matches its gestures (the layout's keys).
        if let Some(command) = crate::commands::find_by(&self.editor.settings, |g| sharex_photo_editor_ui::commands::keystroke_matches(g, k, cx)) {
            self.execute(command.id, window, cx);
            return true;
        }
        if self.tools.handle_shortcut(&mut self.editor, key, m) {
            self.after_tool(cx);
            return true;
        }
        false
    }

    /// Alt held turns a painting tool into the Eyedropper until it is let go (`_springReturn`).
    pub(crate) fn alt_changed(&mut self, alt: bool, cx: &mut Context<Self>) {
        if alt {
            if self.spring_return.is_none() && !self.canvas.tool_down && self.tools.active_id().is_paint() {
                self.spring_return = Some(self.tools.active_id());
                self.tools.select(&mut self.editor, ToolId::Eyedropper);
                self.after_tool(cx);
            }
        } else if let Some(tool) = self.spring_return.take() {
            self.tools.select(&mut self.editor, tool);
            self.after_tool(cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_reach_the_tools_as_their_keys() {
        fn k(s: &'static str) -> Keystroke {
            Keystroke::parse(s).unwrap()
        }
        assert_eq!(key(&k("b")), Some(Key::Letter('B')));
        assert_eq!(key(&k("shift-m")), Some(Key::Letter('M')));
        assert_eq!(key(&k("escape")), Some(Key::Escape));
        assert_eq!(key(&k("backspace")), Some(Key::Back));
        assert_eq!(key(&k("f5")), Some(Key::Other));
        assert_eq!(modifiers(k("ctrl-shift-a").modifiers), Modifiers { shift: true, control: true, alt: false, meta: false });
    }
}
