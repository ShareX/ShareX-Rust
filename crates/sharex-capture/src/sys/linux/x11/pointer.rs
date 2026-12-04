//! The pointer's position on X11 sessions (`QueryPointer` on the root window): what `GetCursorPos` answers on Windows,
//! for the tools that open on the pointer's monitor (#1437). Root coordinates are the desktop pixels xcap's monitor
//! bounds use on X11, so no scale is applied.
//!
//! Only on an X11 session: under XWayland the X server knows the pointer only while it is over an X window, and a
//! Wayland session has no global pointer at all, so the callers fall back there.

use std::sync::OnceLock;
use x11rb::protocol::xproto::{ConnectionExt as _, Window};
use x11rb::rust_connection::RustConnection;

/// One connection for the process, opened on the first ask: a drag reads the pointer on every move.
static CONNECTION: OnceLock<Option<(RustConnection, Window)>> = OnceLock::new();

fn connection() -> Option<&'static (RustConnection, Window)> {
    CONNECTION
        .get_or_init(|| {
            if !super::input::available() {
                return None;
            }
            match x11rb::connect(None) {
                Ok((conn, screen)) => {
                    let root = x11rb::connection::Connection::setup(&conn).roots.get(screen)?.root;
                    Some((conn, root))
                }
                Err(e) => {
                    log::debug!("pointer position: no X11 connection: {e}");
                    None
                }
            }
        })
        .as_ref()
}

/// The pointer in desktop pixels, as the X server has it now.
pub fn cursor_position() -> Option<(i32, i32)> {
    let (conn, root) = connection()?;
    let reply = conn.query_pointer(*root).ok()?.reply().ok()?;
    root_point(reply.same_screen, reply.root_x, reply.root_y)
}

/// The reply's root position, or `None` when the pointer is on another X screen, where the server reports 0, 0.
fn root_point(same_screen: bool, x: i16, y: i16) -> Option<(i32, i32)> {
    same_screen.then_some((i32::from(x), i32::from(y)))
}

#[cfg(test)]
mod tests {
    use super::root_point;

    #[test]
    fn root_point_is_the_desktop_pixel_on_this_screen() {
        assert_eq!(root_point(true, 2200, 300), Some((2200, 300)));
        // A monitor left of or above the primary one.
        assert_eq!(root_point(true, -1280, -10), Some((-1280, -10)));
    }

    #[test]
    fn root_point_is_none_on_another_screen() {
        assert_eq!(root_point(false, 0, 0), None);
    }
}
