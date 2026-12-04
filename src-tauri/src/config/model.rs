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
    System,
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

/// The "自动放行 RX" preference for serial-forwarding servers defaults to on.
fn default_auto_allow_forward_rx() -> bool {
    true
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
    /// Data-area font size (12-20 px).
    #[serde(default = "default_font_size_px")]
    pub font_size_px: u32,
    /// When true the OS titlebar is kept; otherwise the app draws its own.
    #[serde(default = "default_use_system_title_bar")]
    pub use_system_title_bar: bool,
    /// Serial-forwarding server: automatically give RX to the first connected
    /// device and hand it over when that device disconnects.
    #[serde(default = "default_auto_allow_forward_rx")]
    pub auto_allow_forward_rx: bool,
}

impl Default for UiConfig {
    fn default() -> Self {
        Self {
            theme: Theme::System,
            format: DisplayFormat::Ascii,
            show_hex_offset: false,
            buffer_limit_bytes: DEFAULT_BUFFER_LIMIT_BYTES,
            column_widths_px: default_column_widths_px(),
            font_size_px: default_font_size_px(),
            use_system_title_bar: default_use_system_title_bar(),
            auto_allow_forward_rx: default_auto_allow_forward_rx(),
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

/// One reusable composer command. `content` is inserted into the send box as-is;
/// `note` is a free-form remark shown in the command list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CommandItem {
    pub id: u64,
    pub content: String,
    #[serde(default)]
    pub note: String,
}

impl Default for CommandItem {
    fn default() -> Self {
        Self {
            id: 0,
            content: String::new(),
            note: String::new(),
        }
    }
}

/// User-defined command group. Groups and items are ordered by their position
/// in the vectors; the UI provides move-up/move-down controls.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CommandGroup {
    pub id: u64,
    pub name: String,
    #[serde(default)]
    pub items: Vec<CommandItem>,
}

impl Default for CommandGroup {
    fn default() -> Self {
        Self {
            id: 0,
            name: String::new(),
            items: Vec::new(),
        }
    }
}

/// One entry in the script library. Source lives in
/// `<data>/scripts/<id>.rhai`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScriptMeta {
    pub id: String,
    pub name: String,
    pub interval_ms: u64,
}

/// Script library configuration. The active script is the one selected from
/// the send box; `enabled` controls whether it runs on non-forward channels.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScriptConfig {
    pub enabled: bool,
    #[serde(default)]
    pub active_id: String,
    #[serde(default)]
    pub scripts: Vec<ScriptMeta>,
    /// Legacy single-script interval; read once to migrate old configs, never
    /// written back.
    #[serde(default, rename = "intervalMs", skip_serializing)]
    pub legacy_interval_ms: u64,
}

pub const DEFAULT_SCRIPT_ID: &str = "main";

impl Default for ScriptConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            active_id: DEFAULT_SCRIPT_ID.to_string(),
            scripts: vec![ScriptMeta {
                id: DEFAULT_SCRIPT_ID.to_string(),
                name: "默认脚本".to_string(),
                interval_ms: 1000,
            }],
            legacy_interval_ms: 0,
        }
    }
}

impl ScriptConfig {
    /// Migrates the single-script schema and repairs an empty/unknown active id.
    pub fn normalize(&mut self) {
        self.scripts.retain(|script| !script.id.trim().is_empty());
        if self.scripts.is_empty() {
            let interval = if self.legacy_interval_ms > 0 {
                self.legacy_interval_ms
            } else {
                1000
            };
            self.scripts.push(ScriptMeta {
                id: DEFAULT_SCRIPT_ID.to_string(),
                name: "默认脚本".to_string(),
                interval_ms: interval,
            });
        }
        for script in &mut self.scripts {
            if script.name.trim().is_empty() {
                script.name = "未命名脚本".to_string();
            }
        }
        if self.active_id.trim().is_empty()
            || !self
                .scripts
                .iter()
                .any(|script| script.id == self.active_id)
        {
            self.active_id = self
                .scripts
                .first()
                .map(|script| script.id.clone())
                .unwrap_or_else(|| DEFAULT_SCRIPT_ID.to_string());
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
    #[serde(default)]
    pub ui: UiConfig,
    /// Reusable send commands (replaces the old automatic send history).
    #[serde(default)]
    pub commands: Vec<CommandGroup>,
    #[serde(default)]
    pub script: ScriptConfig,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            schema_version: 1,
            last_channel: None,
            last_forward: None,
            log: LogConfig::default(),
            ui: UiConfig::default(),
            commands: Vec::new(),
            script: ScriptConfig::default(),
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
