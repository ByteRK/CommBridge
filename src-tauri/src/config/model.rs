//! Persisted application configuration (C scheme: one config next to the exe).

use serde::{Deserialize, Serialize};

use crate::transport::{ForwardConfig, TransportConfig};
use crate::types::DisplayFormat;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Theme {
    Dark,
    Light,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UiConfig {
    pub theme: Theme,
    pub format: DisplayFormat,
    pub show_hex_offset: bool,
}

impl Default for UiConfig {
    fn default() -> Self {
        Self {
            theme: Theme::Dark,
            format: DisplayFormat::Ascii,
            show_hex_offset: false,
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
    pub ui: UiConfig,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            schema_version: 1,
            last_channel: None,
            last_forward: None,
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
