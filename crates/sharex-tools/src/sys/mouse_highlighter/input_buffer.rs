//! `MouseHighlighterInputBuffer` for backends whose input thread owns its state: what the input thread hands the UI
//! thread, the latest position, the buttons held and the button events, at most [`INPUT_CAPACITY`] between two reads.
//! The input thread never waits for the UI.

use super::{RawButtonEvent, INPUT_CAPACITY};
use crate::mouse_highlighter::Button;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicU8, Ordering};
use std::sync::Mutex;

pub struct InputBuffer {
    position: AtomicU64,
    pressed: AtomicU8,
    overflow: AtomicBool,
    events: Mutex<VecDeque<RawButtonEvent>>,
}

const fn pack(p: (i32, i32)) -> u64 {
    ((p.0 as u32 as u64) << 32) | p.1 as u32 as u64
}

fn unpack(v: u64) -> (i32, i32) {
    ((v >> 32) as u32 as i32, v as u32 as i32)
}

impl InputBuffer {
    pub const fn new(position: (i32, i32)) -> InputBuffer {
        InputBuffer { position: AtomicU64::new(pack(position)), pressed: AtomicU8::new(0), overflow: AtomicBool::new(false), events: Mutex::new(VecDeque::new()) }
    }

    /// Starts over at `position`: no buttons held, no events waiting and no overflow.
    #[cfg_attr(not(target_os = "windows"), allow(dead_code))]
    pub fn reset(&self, position: (i32, i32)) {
        self.position.store(pack(position), Ordering::SeqCst);
        self.pressed.store(0, Ordering::SeqCst);
        self.overflow.store(false, Ordering::SeqCst);
        if let Ok(mut events) = self.events.lock() {
            events.clear();
        }
    }

    /// `SetPosition`.
    pub fn set_position(&self, position: (i32, i32)) {
        self.position.store(pack(position), Ordering::Relaxed);
    }

    pub fn position(&self) -> (i32, i32) {
        unpack(self.position.load(Ordering::Relaxed))
    }

    /// `PublishButton`: the buttons held follow every event; the event itself is dropped, and the overflow noted, once
    /// [`INPUT_CAPACITY`] events wait unread.
    pub fn publish(&self, event: RawButtonEvent) {
        self.set_position(event.position);
        let bit = 1u8 << (event.button as u8);
        if event.pressed {
            self.pressed.fetch_or(bit, Ordering::Relaxed);
        } else {
            self.pressed.fetch_and(!bit, Ordering::Relaxed);
        }
        if let Ok(mut events) = self.events.lock() {
            if events.len() >= INPUT_CAPACITY {
                // Keep the buttons' state even when a UI stall fills the queue; the reader starts over from it.
                self.overflow.store(true, Ordering::Relaxed);
            } else {
                events.push_back(event);
            }
        }
    }

    /// The buttons held, in [`Button::ALL`] order.
    pub fn pressed(&self) -> [bool; 3] {
        let p = self.pressed.load(Ordering::Relaxed);
        Button::ALL.map(|b| p & (1 << (b as u8)) != 0)
    }

    /// The button events since the last call, and whether the queue overflowed in between (`ConsumeOverflow`).
    pub fn drain(&self) -> (bool, Vec<RawButtonEvent>) {
        let overflow = self.overflow.swap(false, Ordering::SeqCst);
        let events = self.events.lock().map(|mut e| e.drain(..).collect()).unwrap_or_default();
        (overflow, events)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    fn event(button: Button, pressed: bool, position: (i32, i32)) -> RawButtonEvent {
        RawButtonEvent { button, pressed, position, at: Instant::now() }
    }

    #[test]
    fn positions_round_trip_left_of_and_above_the_origin() {
        let buffer = InputBuffer::new((-1920, -5));
        assert_eq!(buffer.position(), (-1920, -5));
        buffer.set_position((3839, 2159));
        assert_eq!(buffer.position(), (3839, 2159));
    }

    #[test]
    fn reset_starts_over() {
        let buffer = InputBuffer::new((0, 0));
        buffer.publish(event(Button::Primary, true, (10, 20)));
        buffer.reset((5, 6));
        assert_eq!(buffer.position(), (5, 6));
        assert_eq!(buffer.pressed(), [false, false, false]);
        assert_eq!(buffer.drain(), (false, Vec::new()));
    }

    #[test]
    fn events_come_out_in_order_once() {
        let buffer = InputBuffer::new((0, 0));
        buffer.publish(event(Button::Primary, true, (10, 20)));
        buffer.publish(event(Button::Middle, true, (11, 21)));
        buffer.publish(event(Button::Primary, false, (12, 22)));
        assert_eq!(buffer.pressed(), [false, false, true]);
        assert_eq!(buffer.position(), (12, 22));
        let (overflow, events) = buffer.drain();
        assert!(!overflow);
        assert_eq!(events.iter().map(|e| (e.button, e.pressed)).collect::<Vec<_>>(), [(Button::Primary, true), (Button::Middle, true), (Button::Primary, false)]);
        assert_eq!(buffer.drain().1.len(), 0);
    }

    #[test]
    fn a_full_queue_drops_events_but_keeps_the_buttons_held() {
        let buffer = InputBuffer::new((0, 0));
        for i in 0..INPUT_CAPACITY {
            buffer.publish(event(Button::Secondary, i % 2 == 0, (0, 0)));
        }
        // The queue is full: these are dropped, the state still follows them.
        buffer.publish(event(Button::Secondary, true, (5, 5)));
        buffer.publish(event(Button::Primary, true, (6, 6)));
        assert_eq!(buffer.pressed(), [true, true, false]);
        let (overflow, events) = buffer.drain();
        assert!(overflow);
        assert_eq!(events.len(), INPUT_CAPACITY);
        // Read once: the next read starts clean.
        buffer.publish(event(Button::Primary, false, (7, 7)));
        let (overflow, events) = buffer.drain();
        assert!(!overflow);
        assert_eq!(events.len(), 1);
    }
}
