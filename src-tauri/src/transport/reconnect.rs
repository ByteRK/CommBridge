//! Exponential-backoff policy shared by the TCP and WebSocket clients. Keeping
//! the arithmetic in one place means a retry tweak cannot drift between the two
//! transports.

use std::time::Duration;

use tokio_util::sync::CancellationToken;

use crate::transport::config::ReconnectConfig;

/// Historical floor for the first retry: a zero or tiny configured delay is
/// raised to 100 ms so a dead peer cannot be hammered in a tight loop.
const MIN_DELAY_MS: u64 = 100;

/// A session that stayed up this long is considered healthy; its reconnect
/// starts again from the initial delay instead of the grown backoff.
const STABLE_SESSION_MS: u64 = 5_000;

pub(crate) struct Backoff {
    initial_ms: u64,
    next_ms: u64,
    max_ms: u64,
}

impl Backoff {
    pub(crate) fn new(config: &ReconnectConfig) -> Self {
        let next_ms = config.initial_delay_ms.max(MIN_DELAY_MS);
        Self {
            initial_ms: next_ms,
            next_ms,
            max_ms: config.max_delay_ms.max(next_ms),
        }
    }

    /// Delay to wait before the next attempt; the following attempt doubles it.
    pub(crate) fn take_delay_ms(&mut self) -> u64 {
        let delay = self.next_ms;
        self.next_ms = self.next_ms.saturating_mul(2).min(self.max_ms);
        delay
    }

    /// Called after a connection lived long enough to be useful, so a transient
    /// drop does not inherit the backoff of an earlier outage.
    pub(crate) fn reset(&mut self) {
        self.next_ms = self.initial_ms;
    }
}

/// Whether a session lasted long enough to count as healthy rather than as a
/// flapping server.
pub(crate) fn session_was_stable(elapsed: Duration) -> bool {
    elapsed >= Duration::from_millis(STABLE_SESSION_MS)
}

/// Sleeps for `delay_ms`, returning `false` when cancellation fired first so the
/// caller can stop without a second check.
pub(crate) async fn sleep_or_cancel(delay_ms: u64, cancel: &CancellationToken) -> bool {
    tokio::select! {
        _ = tokio::time::sleep(Duration::from_millis(delay_ms)) => true,
        _ = cancel.cancelled() => false,
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::{session_was_stable, sleep_or_cancel, Backoff};
    use crate::transport::config::ReconnectConfig;
    use tokio_util::sync::CancellationToken;

    fn config(initial_delay_ms: u64, max_delay_ms: u64) -> ReconnectConfig {
        ReconnectConfig {
            enabled: true,
            initial_delay_ms,
            max_delay_ms,
        }
    }

    #[test]
    fn doubles_up_to_the_cap_and_keeps_the_configured_floor() {
        let mut backoff = Backoff::new(&config(0, 1000));
        assert_eq!(backoff.take_delay_ms(), 100);
        assert_eq!(backoff.take_delay_ms(), 200);
        assert_eq!(backoff.take_delay_ms(), 400);
        assert_eq!(backoff.take_delay_ms(), 800);
        assert_eq!(backoff.take_delay_ms(), 1000);
    }

    #[test]
    fn max_delay_is_raised_to_the_initial_delay() {
        let mut backoff = Backoff::new(&config(500, 100));
        assert_eq!(backoff.take_delay_ms(), 500);
        assert_eq!(backoff.take_delay_ms(), 500);
    }

    #[tokio::test]
    async fn sleep_returns_false_when_cancelled() {
        let cancel = CancellationToken::new();
        cancel.cancel();
        assert!(!sleep_or_cancel(10_000, &cancel).await);
    }

    #[test]
    fn reset_returns_to_the_initial_delay() {
        let mut backoff = Backoff::new(&config(200, 2000));
        assert_eq!(backoff.take_delay_ms(), 200);
        assert_eq!(backoff.take_delay_ms(), 400);
        backoff.reset();
        assert_eq!(backoff.take_delay_ms(), 200);
    }

    #[test]
    fn only_a_long_lived_session_counts_as_stable() {
        assert!(!session_was_stable(Duration::from_millis(1_000)));
        assert!(session_was_stable(Duration::from_millis(5_000)));
    }
}
