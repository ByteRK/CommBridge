//! Script file storage and runtime commands.

use std::fs;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use tauri::State;

use crate::app::AppState;
use crate::config::ScriptConfig;
use crate::error::{AppError, ErrorCode};
use crate::script::{self, ScriptOptions};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScriptView {
    pub source: String,
    pub enabled: bool,
    pub interval_ms: u64,
    pub path: String,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveScriptRequest {
    pub source: String,
    pub enabled: bool,
    pub interval_ms: u64,
}

fn script_path(state: &AppState) -> PathBuf {
    state.config.script_path()
}

#[tauri::command]
pub fn load_script(state: State<'_, AppState>) -> ScriptView {
    let view = state.config.view();
    let path = script_path(&state);
    let mut file_exists = true;
    let (source, error) = match fs::read_to_string(&path) {
        Ok(source) => (source, None),
        Err(read_error) if read_error.kind() == std::io::ErrorKind::NotFound => {
            file_exists = false;
            (script::default_script().to_string(), None)
        }
        Err(read_error) => {
            file_exists = false;
            (
                script::default_script().to_string(),
                Some(format!("读取脚本失败，已显示示例: {read_error}")),
            )
        }
    };
    ScriptView {
        source,
        // A missing file means the script was deleted: do not silently start
        // the example template.
        enabled: file_exists && view.config.script.enabled,
        interval_ms: view.config.script.interval_ms,
        path: path.display().to_string(),
        error,
    }
}

#[tauri::command]
pub async fn save_script(
    state: State<'_, AppState>,
    request: SaveScriptRequest,
) -> Result<ScriptView, AppError> {
    script::validate(&request.source)
        .map_err(|message| AppError::new(ErrorCode::InvalidConfig, message))?;

    let interval_ms = request.interval_ms.min(600_000);
    let path = script_path(&state);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|error| {
            AppError::new(
                ErrorCode::ConfigNotWritable,
                format!("创建脚本目录失败: {error}"),
            )
        })?;
    }
    let temp = path.with_extension("rhai.tmp");
    fs::write(&temp, request.source.as_bytes()).map_err(|error| {
        AppError::new(
            ErrorCode::ConfigNotWritable,
            format!("写入脚本临时文件失败: {error}"),
        )
    })?;
    // Windows rename does not replace an existing file.
    let _ = fs::remove_file(&path);
    fs::rename(&temp, &path).map_err(|error| {
        AppError::new(
            ErrorCode::ConfigNotWritable,
            format!("替换脚本文件失败: {error}"),
        )
    })?;

    let mut config = state.config.view().config;
    config.script = ScriptConfig {
        enabled: request.enabled,
        interval_ms,
    };
    let mut persistence_warning = None;
    if let Err(error) = state.config.save(config) {
        persistence_warning = Some(format!("脚本已应用，但配置未持久化: {}", error.message));
    }

    let options = if request.enabled {
        Some(ScriptOptions {
            source: request.source.clone(),
            interval_ms,
        })
    } else {
        None
    };
    state.manager.set_script(options).await?;

    Ok(ScriptView {
        source: request.source,
        enabled: request.enabled,
        interval_ms,
        path: path.display().to_string(),
        error: persistence_warning,
    })
}

#[tauri::command]
pub async fn set_script(
    state: State<'_, AppState>,
    options: Option<ScriptOptions>,
) -> Result<(), AppError> {
    state.manager.set_script(options).await
}
