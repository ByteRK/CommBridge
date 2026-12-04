//! Log file rendering and writing. Kept free of Tauri types so it is unit
//! testable with a temp directory.

use std::fs::{self, File, OpenOptions};
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};

use chrono::format::StrftimeItems;
use chrono::{DateTime, Local, TimeZone};
use serde::{Deserialize, Serialize};

use crate::constants::{LOG_DEFAULT_TIMESTAMP_FORMAT, LOG_INSTANCE_PREFIX, LOG_FILE_PREFIX};
use crate::error::{AppError, ErrorCode};
use crate::types::{now_ms, ChannelRole, Direction, DisplayFormat};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LogOptions {
    pub is_timestamp_enabled: bool,
    pub timestamp_format: String,
}

impl Default for LogOptions {
    fn default() -> Self {
        Self {
            is_timestamp_enabled: true,
            timestamp_format: LOG_DEFAULT_TIMESTAMP_FORMAT.to_string(),
        }
    }
}

/// One displayed line group to persist (UI payload, not the log prefix).
#[derive(Debug, Clone)]
pub struct LogRecord {
    pub received_at_ms: u64,
    pub direction: Direction,
    pub role: ChannelRole,
    pub connection_id: u32,
    /// 一对多模式下的对端标识（如 `127.0.0.1:14387`）；单连接模式为空。
    pub peer: Option<String>,
    pub format: DisplayFormat,
    pub text: String,
}

pub fn validate_timestamp_format(format: &str) -> Result<(), String> {
    if format.trim().is_empty() {
        return Err("日志时间戳格式不能为空".to_string());
    }
    if StrftimeItems::new(format).any(|item| matches!(item, chrono::format::Item::Error)) {
        return Err(format!("日志时间戳格式非法: {format}"));
    }
    Ok(())
}

fn local_time(received_at_ms: u64) -> DateTime<Local> {
    let millis = i64::try_from(received_at_ms).unwrap_or(0);
    match Local.timestamp_millis_opt(millis).single() {
        Some(time) => time,
        None => Local::now(),
    }
}

fn direction_label(direction: Direction) -> &'static str {
    match direction {
        Direction::Rx => "RX",
        Direction::Tx => "TX",
        Direction::System => "SYS",
    }
}

fn role_label(role: ChannelRole) -> &'static str {
    match role {
        ChannelRole::Primary => "PRIMARY",
        ChannelRole::Forward => "FORWARD",
    }
}

fn format_label(format: DisplayFormat) -> &'static str {
    match format {
        DisplayFormat::Ascii => "ASCII",
        DisplayFormat::Utf8 => "UTF8",
        DisplayFormat::Hex => "HEX",
    }
}

/// Renders one log entry with a prefix on the first line and indentation on
/// continuation lines.
pub fn render_line(record: &LogRecord, options: &LogOptions, now: &DateTime<Local>) -> String {
    let mut output = String::new();
    if options.is_timestamp_enabled {
        output.push('[');
        output.push_str(&now.format(&options.timestamp_format).to_string());
        output.push_str("] ");
    }
    // 一对多模式附上对端标识，日志里才能区分是哪个客户端；单连接模式保持原样。
    let conn_field = match record.peer.as_deref().map(str::trim) {
        Some(peer) if !peer.is_empty() => {
            format!("[conn:{} {}]", record.connection_id, peer)
        }
        _ => format!("[conn:{}]", record.connection_id),
    };
    output.push_str(&format!(
        "[{}] [{}] {} [{}] ",
        direction_label(record.direction),
        role_label(record.role),
        conn_field,
        format_label(record.format)
    ));
    let mut lines = record.text.split('\n').peekable();
    while let Some(line) = lines.next() {
        output.push_str(line);
        if lines.peek().is_some() {
            output.push('\n');
            // Continuation lines keep readability without a second timestamp.
            output.push_str("    ");
        }
    }
    output.push('\n');
    output
}

/// Owns one log file named with the run start time inside the instance directory.
pub struct LogSession {
    instance_dir: PathBuf,
    options: LogOptions,
    file: BufWriter<File>,
}

impl LogSession {
    pub fn open(
        root: &Path,
        options: LogOptions,
        pid: u32,
        startup_ms: u64,
    ) -> Result<Self, AppError> {
        validate_timestamp_format(&options.timestamp_format)
            .map_err(|message| AppError::new(ErrorCode::InvalidConfig, message))?;
        let instance_dir = root.join(format!("{LOG_INSTANCE_PREFIX}{pid}-{startup_ms}"));
        fs::create_dir_all(&instance_dir).map_err(|error| {
            AppError::new(
                ErrorCode::LogWriteFailed,
                format!("创建日志目录 {} 失败: {error}", instance_dir.display()),
            )
        })?;
        let stamp = local_time(startup_ms)
            .format("%Y%m%d-%H%M%S-%3f")
            .to_string();
        let path = instance_dir.join(format!("{LOG_FILE_PREFIX}{stamp}.log"));
        let file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)
            .map_err(|error| {
                AppError::new(
                    ErrorCode::LogWriteFailed,
                    format!("打开日志文件 {} 失败: {error}", path.display()),
                )
            })?;
        Ok(Self {
            instance_dir,
            options,
            file: BufWriter::new(file),
        })
    }

    pub fn directory(&self) -> &Path {
        &self.instance_dir
    }

    pub fn set_options(&mut self, options: LogOptions) {
        self.options = options;
    }

    pub fn write(&mut self, record: &LogRecord) -> Result<(), AppError> {
        let now = local_time(record.received_at_ms);
        let line = render_line(record, &self.options, &now);
        self.file
            .write_all(line.as_bytes())
            .and_then(|()| self.file.flush())
            .map_err(|error| {
                AppError::new(ErrorCode::LogWriteFailed, format!("写入日志失败: {error}"))
            })
    }

    pub fn flush(&mut self) {
        let _ = self.file.flush();
    }
}

impl Drop for LogSession {
    fn drop(&mut self) {
        self.flush();
    }
}

/// Timestamp used in the per-instance directory name.
pub fn startup_stamp() -> u64 {
    now_ms()
}

#[cfg(test)]
mod tests {
    use super::{render_line, validate_timestamp_format, LogOptions, LogRecord, LogSession};
    use crate::types::{ChannelRole, Direction, DisplayFormat};
    use chrono::TimeZone;
    use std::io::Read;

    fn record(text: &str) -> LogRecord {
        LogRecord {
            received_at_ms: 1_700_000_000_123,
            direction: Direction::Rx,
            role: ChannelRole::Primary,
            connection_id: 0,
            peer: None,
            format: DisplayFormat::Ascii,
            text: text.to_string(),
        }
    }

    #[test]
    fn renders_prefix_and_multiline_indent() {
        let now = chrono::Local
            .timestamp_millis_opt(1_700_000_000_123)
            .single()
            .expect("local time");
        let line = render_line(&record("hello\nworld"), &LogOptions::default(), &now);
        assert!(line.starts_with(&format!(
            "[{}] [RX] [PRIMARY] [conn:0] [ASCII] hello\n",
            now.format("%Y-%m-%d %H:%M:%S%.3f")
        )));
        assert!(line.contains("\n    world\n"));
    }

    #[test]
    fn timestamp_can_be_disabled_and_customized() {
        let now = chrono::Local
            .timestamp_millis_opt(1_700_000_000_123)
            .single()
            .expect("local time");
        let options = LogOptions {
            is_timestamp_enabled: false,
            timestamp_format: "%H:%M:%S%.3f".to_string(),
        };
        let line = render_line(&record("x"), &options, &now);
        assert!(line.starts_with("[RX] [PRIMARY]"));

        let options = LogOptions {
            is_timestamp_enabled: true,
            timestamp_format: "%Y-%m-%d %H:%M:%S%.3f".to_string(),
        };
        let line = render_line(&record("x"), &options, &now);
        assert!(line.starts_with(&format!("[{}]", now.format("%Y-%m-%d %H:%M:%S%.3f"))));
    }

    #[test]
    fn rejects_invalid_timestamp_format() {
        assert!(validate_timestamp_format("%H:%M:%S%.3f").is_ok());
        assert!(validate_timestamp_format("").is_err());
        assert!(validate_timestamp_format("%Q").is_err());
    }

    #[test]
    fn writes_instance_directory_and_file() {
        let base = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("target")
            .join(format!("commbridge-log-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).expect("test base dir");
        let mut session = LogSession::open(&base, LogOptions::default(), 42, 1234).expect("open log");
        let instance = session.directory().to_path_buf();
        assert!(instance.ends_with("instance-42-1234"));
        session.write(&record("payload")).expect("write");
        let file_names: Vec<String> = std::fs::read_dir(&instance)
            .expect("read dir")
            .filter_map(|entry| entry.ok())
            .map(|entry| entry.file_name().to_string_lossy().to_string())
            .collect();
        let log_file = file_names
            .iter()
            .find(|name| name.starts_with("traffic-") && name.ends_with(".log"))
            .expect("traffic log file");
        // traffic-YYYYMMDD-HHmmss-SSS.log uses the run start time, not just a date.
        assert_eq!(
            log_file.split('-').count(),
            4,
            "log file should include date, time and milliseconds: {log_file}"
        );
        let mut text = String::new();
        std::fs::File::open(instance.join(log_file))
            .expect("open log file")
            .read_to_string(&mut text)
            .expect("read log file");
        assert!(text.contains("[RX] [PRIMARY] [conn:0] [ASCII] payload"));
        let _ = std::fs::remove_dir_all(&base);
    }
}
