//! Log lifecycle commands.

use serde::Deserialize;
use tauri::{AppHandle, State};
use tauri_plugin_dialog::DialogExt;

use crate::app::AppState;
use crate::error::AppError;
use crate::logging::{LogOptions, LogState, validate_timestamp_format};

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SetLogOptionsRequest {
    pub is_timestamp_enabled: bool,
    pub timestamp_format: String,
}

#[tauri::command]
pub async fn start_log(
    state: State<'_, AppState>,
    directory: String,
) -> Result<LogState, AppError> {
    state.manager.start_log(directory).await
}

#[tauri::command]
pub async fn stop_log(state: State<'_, AppState>) -> Result<LogState, AppError> {
    state.manager.stop_log().await
}

#[tauri::command]
pub async fn set_log_options(
    state: State<'_, AppState>,
    request: SetLogOptionsRequest,
) -> Result<LogState, AppError> {
    validate_timestamp_format(&request.timestamp_format)
        .map_err(|message| AppError::new(crate::error::ErrorCode::InvalidConfig, message))?;
    state
        .manager
        .set_log_options(LogOptions {
            is_timestamp_enabled: request.is_timestamp_enabled,
            timestamp_format: request.timestamp_format,
        })
        .await
}

#[tauri::command]
pub async fn pick_log_directory(app: AppHandle) -> Result<Option<String>, AppError> {
    match app.dialog().file().blocking_pick_folder() {
        Some(path) => path
            .into_path()
            .map(|path| Some(path.display().to_string()))
            .map_err(|error| AppError::internal(format!("日志目录不可用: {error}"))),
        None => Ok(None),
    }
}
