//! Monotonic media timeline with pause/resume and segment tracking (`RecordingClock.cs`).

use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

fn process_epoch() -> Instant {
    static EPOCH: OnceLock<Instant> = OnceLock::new();
    *EPOCH.get_or_init(Instant::now)
}

/// `d` in nanoseconds, saturating at `i64::MAX`.
pub(crate) fn duration_ns(d: Duration) -> i64 {
    d.as_nanos().min(i64::MAX as u128) as i64
}

/// `ns` nanoseconds as a [`Duration`], clamped at zero.
pub(crate) fn ns_duration(ns: i64) -> Duration {
    Duration::from_nanos(ns.max(0) as u64)
}

#[derive(Default)]
struct ClockState {
    origin: i64,
    pause_started: i64,
    paused_time: i64,
    segment_start: i64,
    stopped_elapsed: i64,
    started: bool,
    paused: bool,
    stopped: bool,
}

impl ClockState {
    /// The active time at `now_ns` while not stopped: frozen at the pause while paused, zero before the start.
    fn running_elapsed(&self, now_ns: i64) -> i64 {
        if self.started {
            let current = if self.paused { self.pause_started } else { now_ns };
            current - self.origin - self.paused_time
        } else {
            0
        }
    }
}

/// Shared monotonic nanosecond clock that freezes media timestamps across pauses
/// and tracks segment boundaries so [`crate::AudioMixer`] can resync cleanly after resume.
#[derive(Default)]
pub struct RecordingClock {
    state: Mutex<ClockState>,
}

impl RecordingClock {
    pub fn new() -> Self {
        Self::default()
    }

    /// Monotonic timestamp in nanoseconds since a process-wide epoch.
    pub fn now_ns() -> i64 {
        duration_ns(process_epoch().elapsed())
    }

    pub fn is_paused(&self) -> bool {
        self.state.lock().unwrap().paused
    }

    /// Active (non-paused) elapsed recording time in nanoseconds.
    pub fn elapsed_ns(&self) -> i64 {
        self.elapsed_at(Self::now_ns())
    }

    /// Active (non-paused) elapsed recording time at an explicit monotonic timestamp `now_ns`.
    pub fn elapsed_at(&self, now_ns: i64) -> i64 {
        let s = self.state.lock().unwrap();
        if s.stopped { s.stopped_elapsed } else { s.running_elapsed(now_ns) }
    }

    /// Active elapsed recording time as a [`Duration`], clamped at zero.
    pub fn elapsed(&self) -> Duration {
        ns_duration(self.elapsed_ns())
    }

    /// Starts the timeline at `timestamp_ns` (typically the first video frame timestamp).
    pub fn start(&self, timestamp_ns: i64) {
        let mut s = self.state.lock().unwrap();
        s.origin = timestamp_ns;
        s.segment_start = timestamp_ns;
        s.started = true;
    }

    pub fn pause(&self) {
        self.pause_at(Self::now_ns());
    }

    pub fn pause_at(&self, now_ns: i64) {
        let mut s = self.state.lock().unwrap();
        if s.started && !s.paused && !s.stopped {
            s.pause_started = now_ns;
            s.paused = true;
        }
    }

    pub fn resume(&self) {
        self.resume_at(Self::now_ns());
    }

    pub fn resume_at(&self, now_ns: i64) {
        let mut s = self.state.lock().unwrap();
        if s.paused && !s.stopped {
            s.segment_start = now_ns;
            s.paused_time += s.segment_start - s.pause_started;
            s.paused = false;
        }
    }

    pub fn stop(&self) {
        self.stop_at(Self::now_ns());
    }

    pub fn stop_at(&self, now_ns: i64) {
        let mut s = self.state.lock().unwrap();
        if s.stopped {
            return;
        }
        s.stopped_elapsed = s.running_elapsed(now_ns);
        s.stopped = true;
        s.paused = false;
    }

    /// Maps a monotonic system timestamp `timestamp_ns` to `(relative_ns, segment_start_ns)`.
    /// Returns `None` while not started, paused, stopped, or for packets predating the active segment.
    pub fn try_map(&self, timestamp_ns: i64) -> Option<(i64, i64)> {
        let s = self.state.lock().unwrap();
        if s.started && !s.paused && !s.stopped && timestamp_ns >= s.segment_start {
            let relative = timestamp_ns - s.origin - s.paused_time;
            Some((relative, s.segment_start))
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn start_pause_resume_and_segment_mapping() {
        let clock = RecordingClock::new();
        assert_eq!(clock.elapsed_at(1_000), 0);
        assert_eq!(clock.try_map(1_000), None);

        // Start at t = 1_000_000 ns (1 ms).
        clock.start(1_000_000);
        assert!(!clock.is_paused());
        assert_eq!(clock.elapsed_at(2_500_000), 1_500_000);
        assert_eq!(clock.try_map(999_999), None);
        assert_eq!(clock.try_map(1_000_000), Some((0, 1_000_000)));
        assert_eq!(clock.try_map(2_500_000), Some((1_500_000, 1_000_000)));

        // Pause at t = 3_000_000 ns (2 ms elapsed).
        clock.pause_at(3_000_000);
        assert!(clock.is_paused());
        assert_eq!(clock.elapsed_at(8_000_000), 2_000_000);
        assert_eq!(clock.try_map(4_000_000), None);

        // Second pause is a no-op.
        clock.pause_at(5_000_000);
        assert_eq!(clock.elapsed_at(9_000_000), 2_000_000);

        // Resume at t = 10_000_000 ns (7 ms paused).
        clock.resume_at(10_000_000);
        assert!(!clock.is_paused());
        assert_eq!(clock.elapsed_at(10_000_000), 2_000_000);
        assert_eq!(clock.elapsed_at(11_500_000), 3_500_000);
        // Packets from during the pause are rejected because they predate segment_start.
        assert_eq!(clock.try_map(9_999_999), None);
        assert_eq!(clock.try_map(10_000_000), Some((2_000_000, 10_000_000)));
        assert_eq!(clock.try_map(12_000_000), Some((4_000_000, 10_000_000)));

        // Second pause/resume accumulates paused time.
        clock.pause_at(13_000_000); // 5 ms elapsed
        clock.resume_at(18_000_000); // +5 ms paused = 12 ms total paused
        assert_eq!(clock.try_map(19_000_000), Some((6_000_000, 18_000_000)));

        // Stop freezes elapsed time permanently and rejects further packets.
        clock.stop_at(20_000_000);
        assert_eq!(clock.elapsed_at(99_000_000), 7_000_000);
        assert_eq!(clock.try_map(20_000_000), None);
        // Second stop is a no-op.
        clock.stop_at(30_000_000);
        assert_eq!(clock.elapsed_at(99_000_000), 7_000_000);
    }

    #[test]
    fn stop_while_paused_keeps_pause_start_elapsed() {
        let clock = RecordingClock::new();
        clock.start(100);
        clock.pause_at(600);
        clock.stop_at(2_000);
        assert!(!clock.is_paused());
        assert_eq!(clock.elapsed_at(5_000), 500);
    }
}
