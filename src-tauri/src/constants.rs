//! Named defaults; no bare magic values in the core modules.

pub const DEFAULT_BUFFER_LIMIT_BYTES: usize = 4 * 1024 * 1024;
pub const MIN_BUFFER_LIMIT_BYTES: usize = 256 * 1024;
pub const MAX_BUFFER_LIMIT_BYTES: usize = 64 * 1024 * 1024;
pub const MAX_READ_CHUNK_BYTES: usize = 64 * 1024;

pub const STATS_WINDOW_MS: u64 = 1000;
pub const STATS_BUCKET_MS: u64 = 100;
pub const STATS_BUCKET_COUNT: usize = (STATS_WINDOW_MS / STATS_BUCKET_MS) as usize;
pub const STATS_EMIT_INTERVAL_MS: u64 = 1000;

pub const HEX_BYTES_PER_LINE: usize = 16;
pub const HEX_OFFSET_WIDTH: usize = 8;

pub const DATA_FRAME_HEADER_BYTES: usize = 36;
pub const DATA_FRAME_VERSION: u16 = 1;

pub const MANAGER_COMMAND_CAPACITY: usize = 16;
pub const MANAGER_EVENT_CAPACITY: usize = 1024;
pub const TRANSPORT_QUEUE_CAPACITY: usize = 64;

pub const SERIAL_READ_TIMEOUT_MS: u64 = 10;
pub const TCP_CONNECT_TIMEOUT_MS: u64 = 5000;
pub const WS_CONNECT_TIMEOUT_MS: u64 = 8000;
pub const WS_DEFAULT_PING_INTERVAL_MS: u64 = 15000;
pub const WS_DEFAULT_PONG_TIMEOUT_MS: u64 = 10000;
