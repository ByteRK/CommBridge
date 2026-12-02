//! One-second sliding-window byte counters.

use serde::Serialize;

use crate::constants::{STATS_BUCKET_COUNT, STATS_BUCKET_MS, STATS_WINDOW_MS};

#[derive(Debug, Clone, Copy, Default, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct StatsSnapshot {
    pub rx_bytes_total: u64,
    pub tx_bytes_total: u64,
    pub rx_bytes_per_second: u64,
    pub tx_bytes_per_second: u64,
}

#[derive(Debug)]
pub struct StatsWindow {
    rx_buckets: [u64; STATS_BUCKET_COUNT],
    tx_buckets: [u64; STATS_BUCKET_COUNT],
    bucket_index: usize,
    bucket_start_ms: u64,
    rx_total: u64,
    tx_total: u64,
}

impl StatsWindow {
    pub fn new(now_ms: u64) -> Self {
        Self {
            rx_buckets: [0; STATS_BUCKET_COUNT],
            tx_buckets: [0; STATS_BUCKET_COUNT],
            bucket_index: 0,
            bucket_start_ms: now_ms,
            rx_total: 0,
            tx_total: 0,
        }
    }

    pub fn add_rx(&mut self, bytes: usize, now_ms: u64) {
        self.advance(now_ms);
        self.rx_buckets[self.bucket_index] =
            self.rx_buckets[self.bucket_index].saturating_add(bytes as u64);
        self.rx_total = self.rx_total.saturating_add(bytes as u64);
    }

    pub fn add_tx(&mut self, bytes: usize, now_ms: u64) {
        self.advance(now_ms);
        self.tx_buckets[self.bucket_index] =
            self.tx_buckets[self.bucket_index].saturating_add(bytes as u64);
        self.tx_total = self.tx_total.saturating_add(bytes as u64);
    }

    pub fn snapshot(&mut self, now_ms: u64) -> StatsSnapshot {
        self.advance(now_ms);
        let rx_window: u64 = self.rx_buckets.iter().sum();
        let tx_window: u64 = self.tx_buckets.iter().sum();
        StatsSnapshot {
            rx_bytes_total: self.rx_total,
            tx_bytes_total: self.tx_total,
            rx_bytes_per_second: scale_to_per_second(rx_window),
            tx_bytes_per_second: scale_to_per_second(tx_window),
        }
    }

    fn advance(&mut self, now_ms: u64) {
        if now_ms <= self.bucket_start_ms {
            return;
        }
        let elapsed_buckets = ((now_ms - self.bucket_start_ms) / STATS_BUCKET_MS) as usize;
        if elapsed_buckets >= STATS_BUCKET_COUNT {
            self.rx_buckets = [0; STATS_BUCKET_COUNT];
            self.tx_buckets = [0; STATS_BUCKET_COUNT];
            self.bucket_start_ms = now_ms;
            return;
        }
        for _ in 0..elapsed_buckets {
            self.bucket_index = (self.bucket_index + 1) % STATS_BUCKET_COUNT;
            self.rx_buckets[self.bucket_index] = 0;
            self.tx_buckets[self.bucket_index] = 0;
            self.bucket_start_ms = self.bucket_start_ms.saturating_add(STATS_BUCKET_MS);
        }
    }
}

fn scale_to_per_second(window_bytes: u64) -> u64 {
    window_bytes.saturating_mul(1000) / STATS_WINDOW_MS
}

#[cfg(test)]
mod tests {
    use super::StatsWindow;

    #[test]
    fn totals_and_rate() {
        let mut stats = StatsWindow::new(0);
        stats.add_rx(100, 10);
        stats.add_tx(50, 10);
        let snapshot = stats.snapshot(10);
        assert_eq!(snapshot.rx_bytes_total, 100);
        assert_eq!(snapshot.tx_bytes_total, 50);
        assert_eq!(snapshot.rx_bytes_per_second, 100);
        assert_eq!(snapshot.tx_bytes_per_second, 50);
    }

    #[test]
    fn window_rotates() {
        let mut stats = StatsWindow::new(0);
        stats.add_rx(100, 0);
        let later = stats.snapshot(1000);
        assert_eq!(later.rx_bytes_per_second, 0);
        assert_eq!(later.rx_bytes_total, 100);
    }
}
