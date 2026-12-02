//! Persisted application configuration (C scheme: one config next to the exe).

use serde::{Deserialize, Serialize};

use crate::constants::{DEFAULT_BUFFER_LIMIT_BYTES, LOG_DEFAULT_TIMESTAMP_FORMAT};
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

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UiConfig {
    pub theme: Theme,
    pub format: DisplayFormat,
    pub show_hex_offset: bool,
    #[serde(default = "default_buffer_limit_bytes")]
    pub buffer_limit_bytes: usize,
}

impl Default for UiConfig {
    fn default() -> Self {
        Self {
            theme: Theme::Dark,
            format: DisplayFormat::Ascii,
            show_hex_offset: false,
            buffer_limit_bytes: DEFAULT_BUFFER_LIMIT_BYTES,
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

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppConfig {
    pub schema_version: u32,
    #[serde(default)]
    pub last_channel: Option<TransportConfig>,
    #[serde(default)]
    pub last_forward: Option<ForwardConfig>,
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
