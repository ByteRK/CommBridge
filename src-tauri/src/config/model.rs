//! Persisted application configuration (C scheme: one config next to the exe).

use serde::{Deserialize, Serialize};

use crate::constants::{DEFAULT_BUFFER_LIMIT_BYTES, LOG_DEFAULT_TIMESTAMP_FORMAT};
use crate::parser::DEFAULT_PARSER;
use crate::transport::{ForwardConfig, TransportConfig};
use crate::types::DisplayFormat;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Theme {
    Dark,
    Light,
}

fn default_buffer_limit_bytes() -> usize {
    DEFAULT_BUFFER_LIMIT_BYTES
}

fn default_column_widths_px() -> [u32; 2] {
    [264, 288]
}

fn default_font_size_px() -> u32 {
    13
}

/// Custom (frameless) titlebar is the default; users can switch back to the
/// native system titlebar from the UI.
fn default_use_system_title_bar() -> bool {
    false
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UiConfig {
    pub theme: Theme,
    pub format: DisplayFormat,
    pub show_hex_offset: bool,
    #[serde(default = "default_buffer_limit_bytes")]
    pub buffer_limit_bytes: usize,
    /// Left and right column widths in CSS pixels.
    #[serde(default = "default_column_widths_px")]
    pub column_widths_px: [u32; 2],
    /// Data-area font size (12-16 px).
    #[serde(default = "default_font_size_px")]
    pub font_size_px: u32,
    /// When true the OS titlebar is kept; otherwise the app draws its own.
    #[serde(default = "default_use_system_title_bar")]
    pub use_system_title_bar: bool,
}

impl Default for UiConfig {
    fn default() -> Self {
        Self {
            theme: Theme::Dark,
            format: DisplayFormat::Ascii,
            show_hex_offset: false,
            buffer_limit_bytes: DEFAULT_BUFFER_LIMIT_BYTES,
            column_widths_px: default_column_widths_px(),
            font_size_px: default_font_size_px(),
            use_system_title_bar: default_use_system_title_bar(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LogConfig {
    pub last_directory: Option<String>,
    pub is_timestamp_enabled: bool,
    pub timestamp_format: String,
}

impl Default for LogConfig {
    fn default() -> Self {
        Self {
            last_directory: None,
            is_timestamp_enabled: true,
            timestamp_format: LOG_DEFAULT_TIMESTAMP_FORMAT.to_string(),
        }
    }
}

fn default_parser_name() -> String {
    DEFAULT_PARSER.to_string()
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppConfig {
    pub schema_version: u32,
    #[serde(default)]
    pub last_channel: Option<TransportConfig>,
    #[serde(default)]
    pub last_forward: Option<ForwardConfig>,
    #[serde(default = "default_parser_name")]
    pub parser: String,
    #[serde(default)]
    pub log: LogConfig,
    pub ui: UiConfig,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            schema_version: 1,
            last_channel: None,
            last_forward: None,
            parser: default_parser_name(),
            log: LogConfig::default(),
            ui: UiConfig::default(),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConfigView {
    pub config: AppConfig,
    pub is_persistence_enabled: bool,
    pub error: Option<String>,
    pub path: String,
}
