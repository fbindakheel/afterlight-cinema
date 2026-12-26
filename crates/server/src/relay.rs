//! How much passes through this PC when two people can't reach each other, and what keeps that within bounds.
use parking_lot::Mutex;
use std::{
    sync::atomic::{AtomicU32, AtomicU64, Ordering::Relaxed},
    time::{Duration, Instant},
};

/// A sender that is silent for this long isn't coming back.
pub const QUIET: Duration = Duration::from_secs(30);
/// Someone who stopped taking what they asked for gives the place to others after this long.
pub const STUCK: Duration = Duration::from_secs(60);

#[derive(Default)]
pub struct Relay {
    /// Passed on since the start.
    pub bytes: AtomicU64,
    /// Fetched directly from each other since the start, as the apps report it.
    pub direct: AtomicU64,
    /// Given up because a side stopped.
    pub ended: AtomicU64,
    mbps: AtomicU32,
    next: Mutex<Option<Instant>>,
}
impl Relay {
    /// Megabits per second for everyone together. 0 is no limit.
    pub fn limit(&self, mbps: u32) {
        self.mbps.store(mbps, Relaxed);
        *self.next.lock() = None;
    }
    pub fn mbps(&self) -> u32 {
        self.mbps.load(Relaxed)
    }
    /// Counts these bytes and says when they may go on. Whoever asks takes the next free moment, so everyone gets a turn.
    pub fn turn(&self, bytes: usize) -> Option<Instant> {
        self.bytes.fetch_add(bytes as u64, Relaxed);
        let m = self.mbps();
        if m == 0 {
            return None;
        }
        let mut n = self.next.lock();
        let now = Instant::now();
        let start = n.unwrap_or(now).max(now);
        *n = Some(start + Duration::from_secs_f64(bytes as f64 * 8.0 / (f64::from(m) * 1e6)));
        (start > now).then_some(start)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_limit_is_for_everyone_together() {
        let r = Relay::default();
        assert!(r.turn(1 << 20).is_none() && r.turn(1 << 20).is_none(), "no limit, no waiting");
        r.limit(8);
        let now = Instant::now();
        assert!(r.turn(1_000_000).is_none(), "the first goes at once");
        let (a, b) = (r.turn(1_000_000).unwrap(), r.turn(1_000_000).unwrap());
        assert!((a - now).as_secs_f64() > 0.9 && (b - now).as_secs_f64() > 1.9 && (b - now).as_secs_f64() < 2.2);
        assert_eq!(r.bytes.load(Relaxed), (2 << 20) + 3_000_000);
    }
}
