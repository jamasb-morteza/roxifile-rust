//! Conservative AIMD at completed batch boundaries. No new RPC is authorized
//! by this policy: the caller still obeys persisted retry, review and lease rules.
use super::{BatchSample, MAX_BATCH, TickOutcome};
use std::{num::NonZeroU32, time::Duration};

#[derive(Debug)]
pub struct AdaptiveWindow {
    cap: NonZeroU32,
    width: NonZeroU32,
    baseline: Option<Duration>,
    healthy: u8,
    slow: u8,
}
impl AdaptiveWindow {
    pub fn new(cap: NonZeroU32) -> Self {
        let cap = cap.min(NonZeroU32::new(MAX_BATCH as u32).unwrap());
        Self {
            cap,
            width: cap.min(NonZeroU32::new(2).unwrap()),
            baseline: None,
            healthy: 0,
            slow: 0,
        }
    }
    pub fn width(&self) -> NonZeroU32 {
        self.width
    }
    fn reset(&mut self, width: u32) {
        self.width = NonZeroU32::new(width.max(1)).unwrap().min(self.cap);
        self.baseline = None;
        self.healthy = 0;
        self.slow = 0;
    }
    pub fn observe(&mut self, outcome: TickOutcome, sample: BatchSample) {
        if matches!(outcome, TickOutcome::RetryScheduled | TickOutcome::ReviewRequired) {
            self.reset(self.width.get() / 2);
            return;
        }
        // An idle or underfilled batch says nothing about network capacity.
        if sample.dispatched != self.width.get()
            || sample.acknowledged != sample.dispatched
            || sample.max_latency.is_zero()
        {
            self.healthy = 0;
            self.slow = 0;
            return;
        }
        let Some(baseline) = self.baseline else {
            self.baseline = Some(sample.max_latency);
            return;
        };
        // Relative latency at the current width, not an absolute speed target.
        if sample.max_latency > baseline.saturating_mul(2) {
            self.healthy = 0;
            self.slow += 1;
            if self.slow >= 2 {
                self.reset(self.width.get() / 2);
            }
            return;
        }
        self.slow = 0;
        self.baseline = Some(baseline.mul_f64(0.8) + sample.max_latency.mul_f64(0.2));
        if outcome == TickOutcome::Progress {
            self.healthy += 1;
            if self.healthy >= 3 && self.width < self.cap {
                self.reset(self.width.get() + 1);
            } else if self.healthy >= 3 {
                self.healthy = 0;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn full(width: u32, ms: u64) -> BatchSample {
        BatchSample {
            dispatched: width,
            acknowledged: width,
            max_latency: Duration::from_millis(ms),
        }
    }
    #[test]
    fn stable_batches_grow_slowly_and_never_exceed_cap() {
        let mut a = AdaptiveWindow::new(NonZeroU32::new(4).unwrap());
        assert_eq!(a.width().get(), 2);
        for _ in 0..3 {
            a.observe(TickOutcome::Progress, full(2, 100));
        }
        assert_eq!(a.width().get(), 2);
        a.observe(TickOutcome::Progress, full(2, 100));
        assert_eq!(a.width().get(), 3);
        for _ in 0..32 {
            let w = a.width().get();
            a.observe(TickOutcome::Progress, full(w, 100));
        }
        assert_eq!(a.width().get(), 4);
    }
    #[test]
    fn one_latency_spike_is_not_enough_but_repeated_spikes_downshift() {
        let mut a = AdaptiveWindow::new(NonZeroU32::new(8).unwrap());
        a.observe(TickOutcome::Progress, full(2, 100));
        a.observe(TickOutcome::Progress, full(2, 300));
        assert_eq!(a.width().get(), 2);
        a.observe(TickOutcome::Progress, full(2, 300));
        assert_eq!(a.width().get(), 1);
    }
    #[test]
    fn idle_partial_and_completed_batches_do_not_grow() {
        let mut a = AdaptiveWindow::new(NonZeroU32::new(8).unwrap());
        for _ in 0..10 {
            a.observe(TickOutcome::WaitingForIngress, BatchSample::default());
            a.observe(TickOutcome::Progress, full(1, 100));
            a.observe(TickOutcome::ReadyToPublish, full(2, 100));
        }
        assert_eq!(a.width().get(), 2);
    }
    #[test]
    fn retry_or_uncertainty_downshifts_but_never_below_one() {
        let mut a = AdaptiveWindow::new(NonZeroU32::new(8).unwrap());
        a.observe(TickOutcome::RetryScheduled, BatchSample::default());
        assert_eq!(a.width().get(), 1);
        a.observe(TickOutcome::ReviewRequired, BatchSample::default());
        assert_eq!(a.width().get(), 1);
    }
    #[test]
    fn configured_sequential_and_hard_cap() {
        let mut a = AdaptiveWindow::new(NonZeroU32::new(1).unwrap());
        for _ in 0..20 {
            a.observe(TickOutcome::Progress, full(1, 100));
        }
        assert_eq!(a.width().get(), 1);
        let mut a = AdaptiveWindow::new(NonZeroU32::new(100).unwrap());
        for _ in 0..100 {
            a.observe(TickOutcome::Progress, full(a.width().get(), 100));
        }
        assert_eq!(a.width().get(), 8);
    }
}
