//! Channel commands exposed to the frontend.

use tauri::ipc::{Channel, InvokeResponseBody};
use tauri::State;

use crate::app::AppState;
use crate::channel::manager::{SendDataRequest, SendResult, StatsEvent};
use crate::channel::session::ChannelSnapshot;
use crate::error::AppError;
use crate::transport::{ForwardConfig, TransportConfig};
use crate::types::{ChannelRole, ConnectionId, DisplayFormat};

#[derive(Debug, Clone, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SetDisplayFormatRequest {
    pub role: ChannelRole,
    pub format: DisplayFormat,
    pub show_hex_offset: bool,
}

#[tauri::command]
pub async fn attach_data_channel(
    state: State<'_, AppState>,
    channel: Channel<InvokeResponseBody>,
) -> Result<(), AppError> {
    state.manager.attach_data_channel(channel).await
}

#[tauri::command]
pub async fn open_channel(
    state: State<'_, AppState>,
    config: TransportConfig,
    forward: Option<ForwardConfig>,
) -> Result<ChannelSnapshot, AppError> {
    state.manager.open(config, forward).await
}

#[tauri::command]
pub async fn close_channel(state: State<'_, AppState>, role: ChannelRole) -> Result<(), AppError> {
    state.manager.close(role).await
}

#[tauri::command]
pub async fn send_data(
    state: State<'_, AppState>,
    request: SendDataRequest,
) -> Result<SendResult, AppError> {
    state.manager.send(request).await
}

#[tauri::command]
pub async fn set_display_format(
    state: State<'_, AppState>,
    request: SetDisplayFormatRequest,
) -> Result<(), AppError> {
    state
        .manager
        .set_format(request.role, request.format, request.show_hex_offset)
        .await
}

#[tauri::command]
pub async fn clear_buffer(state: State<'_, AppState>, role: ChannelRole) -> Result<(), AppError> {
    state.manager.clear_buffer(role).await
}

#[tauri::command]
pub async fn disconnect_connection(
    state: State<'_, AppState>,
    role: ChannelRole,
    connection_id: ConnectionId,
) -> Result<(), AppError> {
    state.manager.disconnect(role, connection_id).await
}

#[tauri::command]
pub async fn set_forward_direction(
    state: State<'_, AppState>,
    connection_id: ConnectionId,
    tx_enabled: Option<bool>,
    rx_enabled: Option<bool>,
) -> Result<(), AppError> {
    state
        .manager
        .set_forward_direction(connection_id, tx_enabled, rx_enabled)
        .await
}

#[tauri::command]
pub async fn set_auto_allow_forward_rx(
    state: State<'_, AppState>,
    enabled: bool,
) -> Result<(), AppError> {
    state.manager.set_auto_allow_forward_rx(enabled).await
}

#[tauri::command]
pub async fn get_stats(state: State<'_, AppState>) -> Result<StatsEvent, AppError> {
    state.manager.get_stats().await
}

#[tauri::command]
pub async fn set_buffer_limit(
    state: State<'_, AppState>,
    limit_bytes: usize,
) -> Result<(), AppError> {
    state.manager.set_buffer_limit(limit_bytes).await
}
