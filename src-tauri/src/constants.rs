//! Named defaults; no bare magic values in the core modules.

pub const DEFAULT_BUFFER_LIMIT_BYTES: usize = 4 * 1024 * 1024;
pub const MIN_BUFFER_LIMIT_BYTES: usize = 256 * 1024;
pub const MAX_BUFFER_LIMIT_BYTES: usize = 64 * 1024 * 1024;
pub const MAX_READ_CHUNK_BYTES: usize = 64 * 1024;

pub const STATS_WINDOW_MS: u64 = 1000;
pub const STATS_BUCKET_MS: u64 = 100;
pub const STATS_BUCKET_COUNT: usize = (STATS_WINDOW_MS / STATS_BUCKET_MS) as usize;
pub const STATS_EMIT_INTERVAL_MS: u64 = 1000;

/// Incoming chunks are debounced by this idle time before formatting, so a
/// byte-at-a-time serial read shows up as one line instead of one block per byte.
pub const RX_COALESCE_IDLE_MS: u64 = 25;
/// Continuous traffic still flushes at least this often to keep display latency low.
pub const RX_COALESCE_MAX_HOLD_MS: u64 = 100;
/// How often the coalescing buffer is checked for idle bursts.
pub const RX_FLUSH_TICK_MS: u64 = 5;
/// Safety cap: flush pending RX early if a burst grows past this size.
pub const MAX_PENDING_RX_BYTES: usize = 256 * 1024;

pub const HEX_BYTES_PER_LINE: usize = 16;
pub const HEX_OFFSET_WIDTH: usize = 8;

pub const DATA_FRAME_HEADER_BYTES: usize = 36;
pub const DATA_FRAME_VERSION: u16 = 1;

pub const MANAGER_COMMAND_CAPACITY: usize = 16;
pub const MANAGER_EVENT_CAPACITY: usize = 1024;
pub const TRANSPORT_QUEUE_CAPACITY: usize = 64;

/// The webview cannot render faster than roughly this rate. Display frames above
/// the budget are skipped so a flooding peer cannot grow the IPC backlog into
/// gigabytes; raw bytes stay in the ring buffer and the log.
pub const DISPLAY_BUDGET_BYTES_PER_S: f64 = 6.0 * 1024.0 * 1024.0;
pub const DISPLAY_BUDGET_BURST_BYTES: f64 = 12.0 * 1024.0 * 1024.0;
pub const DISPLAY_LIMIT_NOTICE_INTERVAL_MS: u64 = 2_000;

pub const SERIAL_READ_TIMEOUT_MS: u64 = 10;
/// How long the serial writer waits for the next queued frame before checking
/// for cancellation on an idle link.
pub const SERIAL_WRITE_POLL_MS: u64 = 50;
/// A read error (overrun/framing) is retried; only this many consecutive
/// failures without a successful read are treated as a dead port.
pub const SERIAL_MAX_CONSECUTIVE_ERRORS: u32 = 20;
pub const SERIAL_ERROR_RETRY_MS: u64 = 20;
pub const TCP_CONNECT_TIMEOUT_MS: u64 = 5000;
pub const WS_CONNECT_TIMEOUT_MS: u64 = 8000;
pub const WS_DEFAULT_PING_INTERVAL_MS: u64 = 15000;
pub const WS_DEFAULT_PONG_TIMEOUT_MS: u64 = 10000;

pub const LOG_DEFAULT_TIMESTAMP_FORMAT: &str = "%Y-%m-%d %H:%M:%S%.3f";
pub const LOG_QUEUE_LINES: usize = 4096;
pub const LOG_INSTANCE_PREFIX: &str = "instance-";
pub const LOG_FILE_PREFIX: &str = "traffic-";
