//! Track observed download inactivity separately from the time spent on opaque
//! installer work. The process supervisor enforces the hard total independently.
use super::{Duration, Instant, PayloadTransfer, TransferState};

pub(super) struct Budget {
    stall: Option<Duration>,
    pause: bool,
    remaining: Duration,
    sampled: Instant,
    // Attempt, high-water mark and time of last observed growth.
    active: Option<(u32, u64, Instant)>,
}

impl Budget {
    pub(super) fn new(
        now: Instant,
        deadline: Instant,
        stall: Option<Duration>,
        pause: bool,
    ) -> Self {
        Self {
            stall,
            pause: pause && stall.is_some(),
            remaining: deadline.saturating_duration_since(now),
            sampled: now,
            active: None,
        }
    }

    pub(super) fn fixed_timeout(&self) -> Option<Duration> {
        (!self.pause).then_some(self.remaining)
    }

    pub(super) fn next_sample(&self) -> Instant {
        let mut delay = Duration::from_millis(100);
        if let Some(stall) = self.stall {
            let elapsed = self.active.map_or(Duration::ZERO, |(_, _, last)| {
                self.sampled.duration_since(last)
            });
            delay = delay.min(stall.saturating_sub(elapsed));
        }
        if self.pause && self.active.is_none() {
            delay = delay.min(self.remaining);
        }
        self.sampled + delay
    }

    /// On expiry, an active attempt identifies the stall. The opaque-work
    /// budget can expire only when there is no active attempt.
    pub(super) fn stalled_id(&self) -> Option<u32> {
        self.active.map(|(id, _, _)| id)
    }

    pub(super) fn expired(&mut self, now: Instant, transfer: Option<PayloadTransfer>) -> bool {
        if self.pause && self.active.is_none() {
            self.remaining = self
                .remaining
                .saturating_sub(now.duration_since(self.sampled));
            if self.remaining.is_zero() {
                return true;
            }
        }
        self.sampled = now;
        let Some(stall) = self.stall else {
            return false;
        };
        let Some(sample) = transfer.filter(|s| s.state == TransferState::Active) else {
            self.active = None;
            return false;
        };
        if let Some((id, bytes, last)) = self.active
            && id == sample.id
            && sample.received_bytes <= bytes
        {
            return now.duration_since(last) >= stall;
        }
        self.active = Some((sample.id, sample.received_bytes, now));
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retry_resets_stall_and_unknown_steps_still_use_the_install_budget() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let active = |id, received_bytes| {
            Some(PayloadTransfer {
                id,
                received_bytes,
                exit_code: None,
                state: TransferState::Active,
                total_bytes: None,
            })
        };
        let mut b = Budget::new(start, at(500), Some(Duration::from_millis(100)), true);
        assert!(!b.expired(at(200), None));
        assert!(!b.expired(at(250), active(1, 20)));
        assert!(!b.expired(at(340), active(2, 0)));
        for n in 1..10 {
            assert!(!b.expired(at(340 + n * 80), active(2, n)));
        }
        assert!(!b.expired(at(1100), None));
        assert!(!b.expired(at(1349), None));
        assert!(b.expired(at(1350), None));
    }

    #[test]
    fn headers_and_regressions_cannot_refresh_a_stalled_transfer() {
        let start = Instant::now();
        let mut b = Budget::new(
            start,
            start + Duration::from_secs(10),
            Some(Duration::from_secs(1)),
            false,
        );
        let mut sample = PayloadTransfer {
            id: 1,
            exit_code: None,
            state: TransferState::Active,
            received_bytes: 10,
            total_bytes: None,
        };
        assert!(!b.expired(start, Some(sample)));
        sample.total_bytes = Some(20);
        sample.received_bytes = 8;
        assert!(!b.expired(start + Duration::from_millis(900), Some(sample)));
        assert!(b.expired(start + Duration::from_secs(1), Some(sample)));
    }
}
