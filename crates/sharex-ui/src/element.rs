//! Layout styles the crate's own `Element`s ask for.

use gpui::{px, Edges, Length, Position, Style};

/// Out of the flow and as large as the parent's padding box: an overlay over the whole parent.
pub(crate) fn cover_style() -> Style {
    Style { position: Position::Absolute, inset: Edges::all(Length::Definite(px(0.0).into())), ..Style::default() }
}

/// Out of the flow, taking no room.
pub(crate) fn absolute_style() -> Style {
    Style { position: Position::Absolute, ..Style::default() }
}
