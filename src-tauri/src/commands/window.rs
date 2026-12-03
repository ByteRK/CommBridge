//! Native window controls for the custom (frameless) titlebar.
//!
//! These commands avoid exposing the generic Tauri window IPC surface to the
//! webview: only minimize / maximize toggle / close / decorations are allowed.

use tauri::WebviewWindow;

use crate::error::AppError;

fn window_error(context: &str, error: impl std::fmt::Display) -> AppError {
    AppError::internal(format!("{context}: {error}"))
}

/// Keeps or removes the OS titlebar. Called when the user toggles the
/// "system titlebar" preference.
#[tauri::command]
pub fn set_system_title_bar(window: WebviewWindow, enabled: bool) -> Result<(), AppError> {
    window
        .set_decorations(enabled)
        .map_err(|error| window_error("设置系统标题栏失败", error))
}

#[tauri::command]
pub fn window_minimize(window: WebviewWindow) -> Result<(), AppError> {
    window
        .minimize()
        .map_err(|error| window_error("最小化窗口失败", error))
}

/// Toggles maximize/restore and returns the resulting maximized state so the
/// titlebar button can render the right icon.
#[tauri::command]
pub fn window_toggle_maximize(window: WebviewWindow) -> Result<bool, AppError> {
    let is_maximized = window
        .is_maximized()
        .map_err(|error| window_error("读取窗口状态失败", error))?;
    if is_maximized {
        window
            .unmaximize()
            .map_err(|error| window_error("还原窗口失败", error))?;
    } else {
        window
            .maximize()
            .map_err(|error| window_error("最大化窗口失败", error))?;
    }
    window
        .is_maximized()
        .map_err(|error| window_error("读取窗口状态失败", error))
}

#[tauri::command]
pub fn window_is_maximized(window: WebviewWindow) -> Result<bool, AppError> {
    window
        .is_maximized()
        .map_err(|error| window_error("读取窗口状态失败", error))
}

#[tauri::command]
pub fn window_close(window: WebviewWindow) -> Result<(), AppError> {
    window
        .close()
        .map_err(|error| window_error("关闭窗口失败", error))
}
