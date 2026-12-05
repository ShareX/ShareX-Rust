//! Where the left button went up, as the X server saw it, through the RECORD extension (#1183).
//!
//! GPUI's release event only has the release's position on the window, and its `ButtonRelease` goes to GPUI's
//! connection alone. A drag that ShareX moves itself needs the position on the screen, even when ShareX handles the
//! release after the pointer has moved on. RECORD hands a copy of the server's own event, with `root_x` and `root_y`.
//!
//! Only button releases are asked for (no keys, no motion), and only from [`ReleaseWatch::start`], at a drag's press,
//! until the left button goes up.

use std::sync::mpsc::{self, Receiver, Sender};
use std::time::Duration;
use x11rb::connection::Connection as _;
use x11rb::protocol::record::{self, ConnectionExt as _};
use x11rb::protocol::xproto::{ButtonReleaseEvent, ConnectionExt as _, KeyButMask, BUTTON_RELEASE_EVENT};
use x11rb::x11_utils::TryParse as _;

/// `XRecordFromServer` and `XRecordStartOfData`, the reply categories.
const FROM_SERVER: u8 = 0;
const START_OF_DATA: u8 = 4;
const LEFT_BUTTON: u8 = 1;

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

/// A recording of the left button's release, running on its own thread.
///
/// Nothing waits for it to start, and nothing stops it from outside: the thread ends itself at the first left release
/// anywhere, which every held button comes to, so dropping this never blocks.
pub(crate) struct ReleaseWatch {
    releases: Receiver<(i32, i32)>,
    /// The release, once taken off `releases`.
    first: std::cell::Cell<Option<(i32, i32)>>,
}

impl ReleaseWatch {
    /// Starts recording for a left button that is held now. `None` only when the thread can't be made.
    pub(crate) fn start() -> Option<Self> {
        let (released_tx, releases) = mpsc::channel();
        std::thread::Builder::new()
            .name("x11-record".into())
            .spawn(move || {
                record_release(&released_tx);
            })
            .ok()?;
        Some(Self { releases, first: Default::default() })
    }

    /// Where the left button went up (desktop pixels), waiting up to `timeout` for the server to say. `None` at once
    /// when the recording is over without a release: no RECORD, or the button was up before it started.
    pub(crate) fn release(&self, timeout: Duration) -> Option<(i32, i32)> {
        let at = self.first.get().or_else(|| self.releases.recv_timeout(timeout).ok());
        self.first.set(at);
        at
    }
}

/// Records until the first left release and sends where it was.
fn record_release(released: &Sender<(i32, i32)>) -> Option<()> {
    let (control, screen) = x11rb::connect(None).ok()?;
    let root = control.setup().roots.get(screen)?.root;
    control.record_query_version(1, 13).ok()?.reply().ok()?;
    let context = control.generate_id().ok()?;
    let range = record::Range { device_events: record::Range8 { first: BUTTON_RELEASE_EVENT, last: BUTTON_RELEASE_EVENT }, ..Default::default() };
    // Checked, so the context is there for the data connection.
    control.record_create_context(context, 0, &[record::CS::ALL_CLIENTS.into()], &[range]).ok()?.check().ok()?;
    let (data, _) = x11rb::connect(None).ok()?;
    // Disabled only once the recording has started: a disable that came first would do nothing.
    let disable = || control.record_disable_context(context).is_ok_and(|c| c.check().is_ok());
    let mut recording = false;
    let mut found = false;
    // Ends when the context is disabled.
    for reply in data.record_enable_context(context).ok()? {
        let reply = reply.ok()?;
        match heard(reply.category, &reply.data) {
            Some(Heard::Started) => {
                recording = true;
                let held = control.query_pointer(root).ok()?.reply().ok()?.mask.contains(KeyButMask::BUTTON1);
                // Up already: what was recorded up to the disable is still read, and holds the release if it came
                // after the start. If it came before, there is none, rather than a later one taken for it.
                if !held && !disable() {
                    return None;
                }
            }
            Some(Heard::Released(at)) if recording && !found => {
                found = true;
                let _ = released.send(at);
                if !disable() {
                    return None;
                }
            }
            _ => {}
        }
    }
    control.record_free_context(context).ok()?;
    control.flush().ok()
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
