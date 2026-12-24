//! Pure synchronization maths: clock offset estimation, playback anchors and drift correction.
use afterlight_protocol::Playback;
use std::collections::VecDeque;

/// Estimates (server clock - local clock) from ping round trips. The lowest-latency samples carry
/// the least queueing error, so the estimate is the median offset of the fastest quarter.
#[derive(Default)]
pub struct ClockEstimator {
    samples: VecDeque<(f64, f64)>,
}

impl ClockEstimator {
    pub fn add(&mut self, sent: i64, server: i64, received: i64) {
        let rtt = (received - sent) as f64;
        if !(0.0..=10_000.0).contains(&rtt) {
            return;
        }
        self.samples.push_back((rtt, server as f64 - (sent as f64 + rtt / 2.0)));
        if self.samples.len() > 40 {
            self.samples.pop_front();
        }
    }
    pub fn offset(&self) -> f64 {
        if self.samples.is_empty() {
            return 0.0;
        }
        let mut v: Vec<_> = self.samples.iter().copied().collect();
        v.sort_by(|a, b| a.0.total_cmp(&b.0));
        v.truncate((v.len() / 4).max(1));
        v.sort_by(|a, b| a.1.total_cmp(&b.1));
        v[v.len() / 2].1
    }
    pub fn rtt(&self) -> Option<f64> {
        self.samples.iter().map(|s| s.0).min_by(f64::total_cmp)
    }
    /// Typical difference between one round trip and the next.
    pub fn jitter(&self) -> Option<f64> {
        let v: Vec<f64> = self.samples.iter().map(|s| s.0).collect();
        if v.len() < 5 {
            return None;
        }
        let mut d: Vec<f64> = v.windows(2).map(|w| (w[1] - w[0]).abs()).collect();
        d.sort_by(f64::total_cmp);
        Some(d[d.len() / 2])
    }
    pub fn reset(&mut self) {
        self.samples.clear();
    }
}

pub fn halted(p: &Playback) -> bool {
    p.paused || !p.holding.is_empty()
}

/// Where playback should be at `server_now`. Before `at`, a scheduled start sits at `position`.
pub fn expected(p: &Playback, server_now: f64) -> f64 {
    if halted(p) {
        return p.position;
    }
    p.position + ((server_now - p.at as f64).max(0.0) / 1000.0) * p.speed
}

/// Moves the anchor to `now` without changing the logical position. A start that is still ahead keeps
/// its moment: nothing that happens during a countdown may set the film off early.
pub fn rebase(p: &mut Playback, now: i64) {
    p.position = expected(p, now as f64);
    p.at = if counting(p, now) { p.at } else { now };
}
/// People are counting down to a start together.
pub fn counting(p: &Playback, now: i64) -> bool {
    !halted(p) && p.media.is_some() && p.at > now
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Correction {
    Hold,
    Speed(f64),
    Seek(f64),
}

/// Drift = actual - expected, in seconds. Has hysteresis, so correction runs until drift is
/// nearly gone rather than stopping at the threshold and oscillating around it.
#[derive(Default)]
pub struct DriftController {
    correcting: bool,
}

impl DriftController {
    pub const START: f64 = 0.040;
    pub const STOP: f64 = 0.012;
    pub const SEEK: f64 = 1.2;
    /// Largest speed change; small enough to go unnoticed with pitch correction.
    pub const MAX_NUDGE: f64 = 0.06;

    pub fn step(&mut self, actual: f64, target: f64, speed: f64) -> Correction {
        let drift = actual - target;
        if drift.abs() > Self::SEEK {
            self.correcting = false;
            return Correction::Seek(target);
        }
        let limit = if self.correcting { Self::STOP } else { Self::START };
        self.correcting = drift.abs() > limit;
        if !self.correcting {
            return Correction::Hold;
        }
        Correction::Speed(speed * (1.0 - (drift * 0.35).clamp(-Self::MAX_NUDGE, Self::MAX_NUDGE)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn playing(pos: f64, at: i64) -> Playback {
        Playback { position: pos, at, paused: false, ..Default::default() }
    }

    #[test]
    fn anchor_maths() {
        let mut p = playing(10.0, 1000);
        assert_eq!(expected(&p, 500.0), 10.0, "scheduled start waits");
        assert_eq!(expected(&p, 3000.0), 12.0);
        p.speed = 1.5;
        assert_eq!(expected(&p, 3000.0), 13.0);
        rebase(&mut p, 3000);
        assert_eq!((p.position, p.at), (13.0, 3000));
        p.holding.push("u".into());
        assert_eq!(expected(&p, 99999.0), 13.0, "held rooms do not advance");
        let mut p = Playback { media: Some("m".into()), ..playing(10.0, 5000) };
        rebase(&mut p, 1000);
        assert_eq!((p.position, p.at), (10.0, 5000), "a scheduled start keeps its moment");
    }

    #[test]
    fn clock_survives_jitter() {
        let mut c = ClockEstimator::default();
        // True offset 5000 ms; asymmetric queueing on most samples.
        for i in 0..40i64 {
            let sent = i * 1000;
            let (up, down) = if i % 4 == 0 { (20, 20) } else { (20 + (i * 37) % 200, 20) };
            c.add(sent, sent + up + 5000, sent + up + down);
        }
        assert!((c.offset() - 5000.0).abs() < 5.0, "offset {}", c.offset());
    }

    /// A player whose clock runs 0.05% fast for three hours must stay bounded: no cumulative drift.
    #[test]
    fn no_cumulative_drift() {
        let p = playing(0.0, 0);
        let (mut pos, mut rate, mut ctl) = (0.5, 1.0, DriftController::default());
        let (mut worst, mut seeks) = (0f64, 0);
        for tick in 1..(3 * 3600 * 4) {
            pos += 0.25 * rate * 1.0005;
            let want = expected(&p, tick as f64 * 250.0);
            match ctl.step(pos, want, 1.0) {
                Correction::Hold => rate = 1.0,
                Correction::Speed(s) => rate = s,
                Correction::Seek(t) => {
                    pos = t;
                    seeks += 1
                }
            }
            if tick > 200 {
                worst = worst.max((pos - want).abs());
            }
        }
        assert_eq!(seeks, 0);
        assert!(worst < 0.06, "worst drift {worst}");
    }

    #[test]
    fn big_gap_seeks() {
        assert_eq!(DriftController::default().step(100.0, 50.0, 1.0), Correction::Seek(50.0));
    }
}
