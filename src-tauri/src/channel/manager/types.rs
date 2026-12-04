//! IPC request/response types for the channel manager.

use serde::{Deserialize, Serialize};
use tauri::ipc::{Channel, InvokeResponseBody};

use crate::channel::session::ChannelStats;
use crate::transport::{ConnectionInfo, SendTarget};
use crate::types::{ChannelRole, ChannelState, DisplayFormat, LineEnding};

pub type DataChannel = Channel<InvokeResponseBody>;

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SendDataRequest {
    pub role: ChannelRole,
    pub content: String,
    pub format: DisplayFormat,
    pub line_ending: LineEnding,
    #[serde(default)]
    pub target: SendTarget,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SendResult {
    pub bytes_written: usize,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StatsEvent {
    pub role: ChannelRole,
    pub stats: ChannelStats,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChannelStateEvent {
    pub role: ChannelRole,
    pub state: ChannelState,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectionListEvent {
    pub role: ChannelRole,
    pub connections: Vec<ConnectionInfo>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppNoticeEvent {
    pub level: String,
    pub code: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScriptStateEvent {
    pub running: bool,
    pub name: Option<String>,
    pub error: Option<String>,
}
