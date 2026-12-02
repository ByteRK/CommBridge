//! Configuration load/save commands.

use tauri::State;

use crate::app::AppState;
use crate::config::{AppConfig, ConfigView};
use crate::error::AppError;

#[tauri::command]
pub fn load_config(state: State<'_, AppState>) -> ConfigView {
    state.config.view()
}

#[tauri::command]
pub async fn save_config(state: State<'_, AppState>, config: AppConfig) -> Result<(), AppError> {
    let store = state.config.clone();
    tokio::task::spawn_blocking(move || store.save(config))
        .await
        .map_err(|error| AppError::internal(format!("配置保存任务失败: {error}")))?
}
