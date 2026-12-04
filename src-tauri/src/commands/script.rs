//! Script library storage and runtime commands.

use std::fs;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use tauri::State;

use crate::app::AppState;
use crate::channel::manager::ScriptStateEvent;
use crate::config::model::{AppConfig, ScriptMeta};
use crate::error::{AppError, ErrorCode};
use crate::script::{self, ScriptOptions};
use crate::types::now_ms;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScriptLibraryView {
    pub active_id: String,
    pub enabled: bool,
    pub scripts: Vec<ScriptMeta>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScriptDetailView {
    pub id: String,
    pub name: String,
    pub source: String,
    pub interval_ms: u64,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveScriptRequest {
    pub id: String,
    pub name: String,
    pub source: String,
    pub interval_ms: u64,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateScriptRequest {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub source: String,
    #[serde(default)]
    pub interval_ms: u64,
}

fn library(config: &AppConfig) -> ScriptLibraryView {
    ScriptLibraryView {
        active_id: config.script.active_id.clone(),
        enabled: config.script.enabled,
        scripts: config.script.scripts.clone(),
    }
}

fn validate_id(id: &str) -> Result<(), AppError> {
    if id.is_empty()
        || id.len() > 64
        || !id.chars().all(|character| {
            character.is_ascii_alphanumeric() || character == '-' || character == '_'
        })
    {
        return Err(AppError::new(
            ErrorCode::InvalidConfig,
            "脚本 id 只能包含字母、数字、- 和 _（1–64 字符）",
        ));
    }
    Ok(())
}

fn validate_name(name: &str) -> Result<(), AppError> {
    if name.trim().is_empty() || name.chars().count() > 80 {
        return Err(AppError::new(
            ErrorCode::InvalidConfig,
            "脚本名称不能为空，且不超过 80 个字符",
        ));
    }
    Ok(())
}

fn clamp_interval(value: u64) -> u64 {
    value.min(600_000)
}

fn script_file(state: &AppState, id: &str) -> PathBuf {
    state.config.script_file(id)
}

fn read_source(state: &AppState, id: &str) -> Result<String, AppError> {
    let path = script_file(state, id);
    match fs::read_to_string(&path) {
        Ok(source) => Ok(source),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            Ok(script::default_script().to_string())
        }
        Err(error) => Err(AppError::new(
            ErrorCode::InvalidConfig,
            format!("读取脚本失败: {error}"),
        )),
    }
}

fn write_source(state: &AppState, id: &str, source: &str) -> Result<(), AppError> {
    let path = script_file(state, id);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|error| {
            AppError::new(
                ErrorCode::ConfigNotWritable,
                format!("创建脚本目录失败: {error}"),
            )
        })?;
    }
    let temp = path.with_extension("rhai.tmp");
    fs::write(&temp, source.as_bytes()).map_err(|error| {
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
    })
}

fn detail(state: &AppState, meta: &ScriptMeta) -> Result<ScriptDetailView, AppError> {
    Ok(ScriptDetailView {
        id: meta.id.clone(),
        name: meta.name.clone(),
        source: read_source(state, &meta.id)?,
        interval_ms: meta.interval_ms,
    })
}

fn runtime_options(
    state: &AppState,
    config: &AppConfig,
) -> Result<Option<ScriptOptions>, AppError> {
    if !config.script.enabled {
        return Ok(None);
    }
    let Some(meta) = config
        .script
        .scripts
        .iter()
        .find(|script| script.id == config.script.active_id)
    else {
        return Ok(None);
    };
    validate_id(&meta.id)?;
    let path = script_file(state, &meta.id);
    let source = match fs::read_to_string(&path) {
        Ok(source) => source,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => {
            return Err(AppError::new(
                ErrorCode::InvalidConfig,
                format!("读取脚本失败: {error}"),
            ));
        }
    };
    Ok(Some(ScriptOptions {
        id: meta.id.clone(),
        name: meta.name.clone(),
        source,
        interval_ms: meta.interval_ms,
    }))
}

async fn sync_manager(state: &AppState, config: &AppConfig) -> Result<(), AppError> {
    state
        .manager
        .set_script(runtime_options(state, config)?)
        .await
}

fn save_config(state: &AppState, config: &AppConfig) -> Result<(), AppError> {
    state.config.save(config.clone())
}

#[tauri::command]
pub fn script_library(state: State<'_, AppState>) -> ScriptLibraryView {
    library(&state.config.view().config)
}

#[tauri::command]
pub fn script_detail(state: State<'_, AppState>, id: String) -> Result<ScriptDetailView, AppError> {
    validate_id(&id)?;
    let config = state.config.view().config;
    let meta = config
        .script
        .scripts
        .iter()
        .find(|script| script.id == id)
        .ok_or_else(|| AppError::new(ErrorCode::InvalidConfig, "脚本不存在"))?;
    detail(&state, meta)
}

/// Syntax check for the script editor. Returns the first error (with 1-based
/// line/column) or `None` when the source compiles. Runs off the async threads
/// because Rhai compilation is CPU work.
#[tauri::command]
pub async fn validate_script(source: String) -> Result<Option<script::ScriptDiagnostic>, AppError> {
    tokio::task::spawn_blocking(move || script::diagnose(&source))
        .await
        .map_err(|error| AppError::internal(format!("脚本检查任务失败: {error}")))?
        .map_err(|message| AppError::new(ErrorCode::InvalidConfig, message))
}

#[tauri::command]
pub async fn save_script(
    state: State<'_, AppState>,
    request: SaveScriptRequest,
) -> Result<ScriptDetailView, AppError> {
    validate_id(&request.id)?;
    validate_name(&request.name)?;
    script::validate(&request.source)
        .map_err(|message| AppError::new(ErrorCode::InvalidConfig, message))?;

    let mut config = state.config.view().config;
    let Some(index) = config
        .script
        .scripts
        .iter()
        .position(|script| script.id == request.id)
    else {
        return Err(AppError::new(ErrorCode::InvalidConfig, "脚本不存在"));
    };
    let interval_ms = clamp_interval(request.interval_ms);
    write_source(&state, &request.id, &request.source)?;
    config.script.scripts[index].name = request.name.trim().to_string();
    config.script.scripts[index].interval_ms = interval_ms;
    save_config(&state, &config)?;

    if config.script.active_id == request.id {
        sync_manager(&state, &config).await?;
    }
    detail(&state, &config.script.scripts[index])
}

#[tauri::command]
pub async fn create_script(
    state: State<'_, AppState>,
    request: CreateScriptRequest,
) -> Result<ScriptDetailView, AppError> {
    let mut config = state.config.view().config;
    let base = format!("s{}", now_ms());
    let mut id = base.clone();
    let mut suffix = 1_u32;
    while config.script.scripts.iter().any(|script| script.id == id) {
        id = format!("{base}-{suffix}");
        suffix = suffix.saturating_add(1);
    }
    let name = if request.name.trim().is_empty() {
        "新脚本".to_string()
    } else {
        request.name.trim().to_string()
    };
    validate_name(&name)?;
    let source = if request.source.trim().is_empty() {
        script::new_script_template().to_string()
    } else {
        request.source
    };
    script::validate(&source)
        .map_err(|message| AppError::new(ErrorCode::InvalidConfig, message))?;
    let interval_ms = if request.interval_ms == 0 {
        1000
    } else {
        clamp_interval(request.interval_ms)
    };
    write_source(&state, &id, &source)?;
    config.script.scripts.push(ScriptMeta {
        id: id.clone(),
        name: name.clone(),
        interval_ms,
    });
    save_config(&state, &config)?;
    let meta = config
        .script
        .scripts
        .iter()
        .find(|script| script.id == id)
        .ok_or_else(|| AppError::internal("新建脚本后找不到记录"))?;
    detail(&state, meta)
}

#[tauri::command]
pub async fn delete_script(
    state: State<'_, AppState>,
    id: String,
) -> Result<ScriptLibraryView, AppError> {
    validate_id(&id)?;
    let mut config = state.config.view().config;
    if config.script.scripts.len() <= 1 {
        return Err(AppError::new(ErrorCode::InvalidConfig, "至少保留一个脚本"));
    }
    let Some(index) = config
        .script
        .scripts
        .iter()
        .position(|script| script.id == id)
    else {
        return Err(AppError::new(ErrorCode::InvalidConfig, "脚本不存在"));
    };
    let active_changed = config.script.active_id == id;
    config.script.scripts.remove(index);
    if active_changed {
        config.script.active_id = config
            .script
            .scripts
            .first()
            .map(|script| script.id.clone())
            .unwrap_or_default();
    }
    let _ = fs::remove_file(script_file(&state, &id));
    save_config(&state, &config)?;
    if active_changed {
        sync_manager(&state, &config).await?;
    }
    Ok(library(&config))
}

#[tauri::command]
pub async fn set_active_script(
    state: State<'_, AppState>,
    id: String,
) -> Result<ScriptLibraryView, AppError> {
    validate_id(&id)?;
    let mut config = state.config.view().config;
    if !config.script.scripts.iter().any(|script| script.id == id) {
        return Err(AppError::new(ErrorCode::InvalidConfig, "脚本不存在"));
    }
    if config.script.active_id == id {
        return Ok(library(&config));
    }
    config.script.active_id = id;
    save_config(&state, &config)?;
    sync_manager(&state, &config).await?;
    Ok(library(&config))
}

#[tauri::command]
pub async fn set_script_enabled(
    state: State<'_, AppState>,
    enabled: bool,
) -> Result<ScriptLibraryView, AppError> {
    let mut config = state.config.view().config;
    config.script.enabled = enabled;
    save_config(&state, &config)?;
    sync_manager(&state, &config).await?;
    Ok(library(&config))
}

#[tauri::command]
pub async fn script_state(state: State<'_, AppState>) -> Result<ScriptStateEvent, AppError> {
    state.manager.script_state().await
}
