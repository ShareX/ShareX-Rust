//! Where the left button went up, as the X server saw it, through the RECORD extension (#1183).
//!
//! GPUI's release event only has the release's position on the window, and its `ButtonRelease` goes to GPUI's
//! connection alone. A drag that ShareX moves itself needs the position on the screen, even when ShareX handles the
//! release after the pointer has moved on. RECORD hands a copy of the server's own event, with `root_x` and `root_y`.
//!
//! Only button releases are asked for (no keys, no motion), and only from [`ReleaseWatch::start`] to its drop, which
//! is the time a drag is on.

use std::sync::mpsc::{self, Receiver};
use std::thread::JoinHandle;
use std::time::Duration;
use x11rb::connection::Connection as _;
use x11rb::protocol::record::{self, ConnectionExt as _};
use x11rb::protocol::xproto::{ButtonReleaseEvent, ConnectionExt as _, KeyButMask, BUTTON_RELEASE_EVENT};
use x11rb::rust_connection::RustConnection;
use x11rb::x11_utils::TryParse as _;

/// `XRecordFromServer` and `XRecordStartOfData`, the reply categories.
const FROM_SERVER: u8 = 0;
const START_OF_DATA: u8 = 4;
const LEFT_BUTTON: u8 = 1;
/// How long to wait for the server to start recording; a drag goes on without the watch after it.
const START_TIMEOUT: Duration = Duration::from_millis(100);

#[derive(Debug, PartialEq, Eq)]
enum Heard {
    Started,
    Released((i32, i32)),
}

/// What one reply of the recording says: that it started, or the first left release in it. Nothing before the start
/// counts.
fn heard(category: u8, data: &[u8]) -> Option<Heard> {
    match category {
        START_OF_DATA => Some(Heard::Started),
        FROM_SERVER => data
            .as_chunks::<32>()
            .0
            .iter()
            .filter_map(|event| ButtonReleaseEvent::try_parse(event).ok())
            .map(|(e, _)| e)
            .find(|e| e.response_type & 0x7f == BUTTON_RELEASE_EVENT && e.detail == LEFT_BUTTON)
            .map(|e| Heard::Released((e.root_x.into(), e.root_y.into()))),
        _ => None,
    }
}

/// A recording of the left button's release, from now until it is dropped.
pub(crate) struct ReleaseWatch {
    control: RustConnection,
    context: record::Context,
    releases: Receiver<(i32, i32)>,
    /// A release already taken off `releases`.
    first: std::cell::Cell<Option<(i32, i32)>>,
    thread: Option<JoinHandle<()>>,
}

impl ReleaseWatch {
    /// Starts recording while the left button is held. `None` where the server has no RECORD, it doesn't start in
    /// time, or the button already went up before it did (a later release would be taken for this one).
    pub(crate) fn start() -> Option<Self> {
        let (control, screen) = x11rb::connect(None).ok()?;
        let root = control.setup().roots.get(screen)?.root;
        control.record_query_version(1, 13).ok()?.reply().ok()?;
        let context = control.generate_id().ok()?;
        let range = record::Range { device_events: record::Range8 { first: BUTTON_RELEASE_EVENT, last: BUTTON_RELEASE_EVENT }, ..Default::default() };
        control.record_create_context(context, 0, &[record::CS::ALL_CLIENTS.into()], &[range]).ok()?.check().ok()?;
        // The data connection must find the context made.
        control.get_input_focus().ok()?.reply().ok()?;
        let (data, _) = x11rb::connect(None).ok()?;
        let (started_tx, started) = mpsc::channel();
        let (released_tx, releases) = mpsc::channel();
        let thread = std::thread::Builder::new()
            .name("x11-record".into())
            .spawn(move || {
                let Ok(replies) = data.record_enable_context(context) else { return };
                let mut recording = false;
                // Ends when the context is disabled.
                for reply in replies {
                    let Ok(reply) = reply else { return };
                    match heard(reply.category, &reply.data) {
                        Some(Heard::Started) => {
                            recording = true;
                            let _ = started_tx.send(());
                        }
                        Some(Heard::Released(at)) if recording => {
                            let _ = released_tx.send(at);
                        }
                        _ => {}
                    }
                }
            })
            .ok()?;
        let watch = Self { control, context, releases, first: Default::default(), thread: Some(thread) };
        started.recv_timeout(START_TIMEOUT).ok()?;
        let held = watch.control.query_pointer(root).ok()?.reply().ok()?.mask.contains(KeyButMask::BUTTON1);
        (held || watch.release(Duration::ZERO).is_some()).then_some(watch)
    }

    /// Where the left button went up (desktop pixels), waiting up to `timeout` for the server to say.
    pub(crate) fn release(&self, timeout: Duration) -> Option<(i32, i32)> {
        let at = self.first.get().or_else(|| self.releases.recv_timeout(timeout).ok());
        self.first.set(at);
        at
    }
}

impl Drop for ReleaseWatch {
    fn drop(&mut self) {
        let disabled = self.control.record_disable_context(self.context).is_ok_and(|c| c.check().is_ok());
        // Without the disable the thread never ends, so it is left behind rather than waited for.
        if let Some(thread) = self.thread.take()
            && disabled
        {
            let _ = thread.join();
        }
        let _ = self.control.record_free_context(self.context);
        let _ = self.control.flush();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use x11rb::x11_utils::Serialize as _;

    fn event(response_type: u8, button: u8, root: (i16, i16)) -> [u8; 32] {
        let e = ButtonReleaseEvent { response_type, detail: button, sequence: 0, time: 1, root: 1, event: 2, child: 0, root_x: root.0, root_y: root.1, event_x: 0, event_y: 0, state: KeyButMask::BUTTON1, same_screen: true };
        e.serialize()
    }

    #[test]
    fn takes_the_first_left_release() {
        assert_eq!(heard(START_OF_DATA, &[]), Some(Heard::Started));
        // A right release, then two left ones: the first left one.
        let data = [event(BUTTON_RELEASE_EVENT, 3, (1, 2)), event(BUTTON_RELEASE_EVENT, 1, (160, -5)), event(BUTTON_RELEASE_EVENT, 1, (7, 8))].concat();
        assert_eq!(heard(FROM_SERVER, &data), Some(Heard::Released((160, -5))));
        // A press, another category and a short reply say nothing.
        assert_eq!(heard(FROM_SERVER, &event(4, 1, (1, 2))), None);
        assert_eq!(heard(5, &data), None);
        assert_eq!(heard(FROM_SERVER, &data[..16]), None);
    }
}
