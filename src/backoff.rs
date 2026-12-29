//! Retry spacing for the background update check.

use std::time::{Duration, Instant};

const FIRST_DELAY_SECS: u64 = 15 * 60;
const MAX_DELAY_SECS: u64 = 6 * 60 * 60;

/// 15 minutes after the first failure, then doubling: 30 min, 1 h, 2 h, 4 h, capped at 6 h.
pub fn failure_backoff(failures: u32) -> Duration {
    let doublings = failures.saturating_sub(1).min(5);
    Duration::from_secs((FIRST_DELAY_SECS << doublings).min(MAX_DELAY_SECS))
}

/// Decides whether the background checker may try again after failures.
#[derive(Debug, Default)]
pub struct RetryGate {
    failures: u32,
    not_before: Option<Instant>,
}

impl RetryGate {
    pub fn is_ready(&self, now: Instant) -> bool {
        self.not_before.is_none_or(|at| now >= at)
    }

    pub fn record_failure(&mut self, now: Instant) {
        self.failures = self.failures.saturating_add(1);
        self.not_before = Some(now + failure_backoff(self.failures));
    }

    pub fn record_success(&mut self) {
        *self = Self::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    #[test]
    fn backoff_doubles_from_15_minutes_up_to_6_hours() {
        let minutes = |failures| failure_backoff(failures).as_secs() / 60;
        assert_eq!(minutes(0), 15);
        assert_eq!(minutes(1), 15);
        assert_eq!(minutes(2), 30);
        assert_eq!(minutes(3), 60);
        assert_eq!(minutes(4), 120);
        assert_eq!(minutes(5), 240);
        assert_eq!(minutes(6), 360);
        assert_eq!(minutes(7), 360);
        assert_eq!(minutes(u32::MAX), 360);
    }

    #[test]
    fn a_new_gate_is_ready() {
        assert!(RetryGate::default().is_ready(Instant::now()));
    }

    #[test]
    fn the_gate_stays_closed_until_the_backoff_has_elapsed() {
        let start = Instant::now();
        let mut gate = RetryGate::default();
        gate.record_failure(start);
        assert!(!gate.is_ready(start));
        assert!(!gate.is_ready(start + Duration::from_secs(14 * 60)));
        assert!(gate.is_ready(start + Duration::from_secs(15 * 60)));
    }

    #[test]
    fn consecutive_failures_double_the_wait() {
        let start = Instant::now();
        let mut gate = RetryGate::default();
        gate.record_failure(start);
        gate.record_failure(start);
        assert!(!gate.is_ready(start + Duration::from_secs(29 * 60)));
        assert!(gate.is_ready(start + Duration::from_secs(30 * 60)));
    }

    #[test]
    fn a_success_reopens_the_gate_and_resets_the_wait() {
        let start = Instant::now();
        let mut gate = RetryGate::default();
        gate.record_failure(start);
        gate.record_failure(start);
        gate.record_success();
        assert!(gate.is_ready(start));
        gate.record_failure(start);
        assert!(gate.is_ready(start + Duration::from_secs(15 * 60)));
    }
}
