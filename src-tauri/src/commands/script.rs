//! Script library storage and runtime commands.

use std::fs;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use tauri::State;

use crate::app::AppState;
use crate::channel::manager::ScriptStateEvent;
use crate::config::model::{AppConfig, ScriptConfig, ScriptMeta};
use crate::config::ConfigStore;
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

/// Runtime options for the active script, or `None` when scripts are disabled.
///
/// Also used when the backend prepares the script at application startup, so
/// an open channel never depends on the UI having pushed its state first.
pub(crate) fn runtime_options(
    store: &ConfigStore,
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
    let path = store.script_file(&meta.id);
    let source = match fs::read_to_string(&path) {
        Ok(source) => source,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            // The editor shows the built-in default when the file is absent.
            // Persist that same source so the script which runs is exactly the
            // one the user sees, instead of silently doing nothing.
            let source = script::default_script().to_string();
            if let Some(parent) = path.parent() {
                let _ = fs::create_dir_all(parent);
            }
            if let Err(write_error) = fs::write(&path, &source) {
                tracing::warn!(
                    path = %path.display(),
                    error = %write_error,
                    "failed to materialize the default script source"
                );
            }
            source
        }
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
        .set_script(runtime_options(&state.config, config)?)
        .await
}

/// Applies a script-library mutation and pushes the resulting runtime state to
/// the manager. The target configuration is derived first so an unreadable or
/// unparsable source is rejected before the stored configuration changes.
async fn update_script_state<F>(state: &AppState, mutate: F) -> Result<ScriptLibraryView, AppError>
where
    F: Fn(&mut ScriptConfig),
{
    let mut preview = state.config.view().config;
    mutate(&mut preview.script);
    preview.script.normalize();
    let options = runtime_options(&state.config, &preview)?;
    if let Some(options) = options.as_ref() {
        script::validate(&options.source)
            .map_err(|message| AppError::new(ErrorCode::InvalidConfig, message))?;
    }
    let outcome = state.config.update_script(mutate);
    if let Some(error) = outcome.error {
        // The change is live for this session; only the file write failed.
        tracing::warn!(message = %error.message, "script configuration not persisted");
    }
    state.manager.set_script(options).await?;
    Ok(library(&outcome.config))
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

    let config = state.config.view().config;
    if !config
        .script
        .scripts
        .iter()
        .any(|script| script.id == request.id)
    {
        return Err(AppError::new(ErrorCode::InvalidConfig, "脚本不存在"));
    }
    let id = request.id.clone();
    let name = request.name.trim().to_string();
    let interval_ms = clamp_interval(request.interval_ms);
    write_source(&state, &id, &request.source)?;
    let outcome = state.config.update_script(|script| {
        if let Some(meta) = script.scripts.iter_mut().find(|script| script.id == id) {
            meta.name = name;
            meta.interval_ms = interval_ms;
        }
    });
    if let Some(error) = outcome.error {
        tracing::warn!(message = %error.message, "script metadata not persisted");
    }

    if outcome.config.script.active_id == id {
        sync_manager(&state, &outcome.config).await?;
    }
    let meta = outcome
        .config
        .script
        .scripts
        .iter()
        .find(|script| script.id == request.id)
        .ok_or_else(|| AppError::internal("保存脚本后找不到记录"))?;
    detail(&state, meta)
}

#[tauri::command]
pub async fn create_script(
    state: State<'_, AppState>,
    request: CreateScriptRequest,
) -> Result<ScriptDetailView, AppError> {
    let config = state.config.view().config;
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
    let outcome = state.config.update_script(|script| {
        script.scripts.push(ScriptMeta {
            id: id.clone(),
            name: name.clone(),
            interval_ms,
        });
    });
    if let Some(error) = outcome.error {
        tracing::warn!(message = %error.message, "script metadata not persisted");
    }
    let meta = outcome
        .config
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
    let config = state.config.view().config;
    if config.script.scripts.len() <= 1 {
        return Err(AppError::new(ErrorCode::InvalidConfig, "至少保留一个脚本"));
    }
    if !config.script.scripts.iter().any(|script| script.id == id) {
        return Err(AppError::new(ErrorCode::InvalidConfig, "脚本不存在"));
    }
    let active_changed = config.script.active_id == id;
    let outcome = state.config.update_script(|script| {
        script.scripts.retain(|script| script.id != id);
        if script.active_id == id {
            script.active_id = script
                .scripts
                .first()
                .map(|script| script.id.clone())
                .unwrap_or_default();
        }
    });
    if let Some(error) = outcome.error {
        tracing::warn!(message = %error.message, "script metadata not persisted");
    }
    let _ = fs::remove_file(script_file(&state, &id));
    if active_changed {
        sync_manager(&state, &outcome.config).await?;
    }
    Ok(library(&outcome.config))
}

#[tauri::command]
pub async fn move_script(
    state: State<'_, AppState>,
    id: String,
    delta: i32,
) -> Result<ScriptLibraryView, AppError> {
    validate_id(&id)?;
    let config = state.config.view().config;
    if !config.script.scripts.iter().any(|script| script.id == id) {
        return Err(AppError::new(ErrorCode::InvalidConfig, "脚本不存在"));
    }
    // 脚本库顺序由后端持有：这里只调整数组顺序，active_id 与运行状态都不受影响。
    let outcome = state.config.update_script(|script| {
        let Some(index) = script.scripts.iter().position(|item| item.id == id) else {
            return;
        };
        let target = index as i64 + delta as i64;
        if target < 0 || target >= script.scripts.len() as i64 {
            return;
        }
        script.scripts.swap(index, target as usize);
    });
    if let Some(error) = outcome.error {
        tracing::warn!(message = %error.message, "script order not persisted");
    }
    Ok(library(&outcome.config))
}

#[tauri::command]
pub async fn set_active_script(
    state: State<'_, AppState>,
    id: String,
) -> Result<ScriptLibraryView, AppError> {
    validate_id(&id)?;
    let config = state.config.view().config;
    if !config.script.scripts.iter().any(|script| script.id == id) {
        return Err(AppError::new(ErrorCode::InvalidConfig, "脚本不存在"));
    }
    if config.script.active_id == id {
        return Ok(library(&config));
    }
    update_script_state(&state, |script| script.active_id = id.clone()).await
}

#[tauri::command]
pub async fn set_script_enabled(
    state: State<'_, AppState>,
    enabled: bool,
) -> Result<ScriptLibraryView, AppError> {
    update_script_state(&state, |script| script.enabled = enabled).await
}

#[tauri::command]
pub async fn script_state(state: State<'_, AppState>) -> Result<ScriptStateEvent, AppError> {
    state.manager.script_state().await
}

#[cfg(test)]
mod tests {
    use super::runtime_options;
    use crate::config::ConfigStore;
    use crate::script;

    fn test_store() -> (tempfile::TempDir, ConfigStore) {
        let target = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target");
        std::fs::create_dir_all(&target).expect("target dir");
        let directory = tempfile::Builder::new()
            .prefix("commbridge-script-runtime-")
            .tempdir_in(target)
            .expect("temp dir");
        let store = ConfigStore::new(directory.path());
        (directory, store)
    }

    #[test]
    fn missing_active_source_is_materialized_before_startup() {
        let (_directory, store) = test_store();
        let update = store.update_script(|script| {
            script.enabled = true;
            script.active_id = "main".to_string();
        });
        assert!(update.error.is_none(), "{:?}", update.error);

        let config = store.view().config;
        let options = runtime_options(&store, &config)
            .expect("options load")
            .expect("enabled");
        assert_eq!(options.id, "main");
        // The script that runs is the one the editor shows.
        assert_eq!(options.source, script::default_script());
        assert!(
            store.script_file("main").exists(),
            "the default source should be written next to the config"
        );
        let again = runtime_options(&store, &config)
            .expect("options reload")
            .expect("enabled");
        assert_eq!(again.source, options.source);
    }

    #[test]
    fn disabled_scripts_load_no_source() {
        let (_directory, store) = test_store();
        let config = store.view().config;
        assert!(!config.script.enabled);
        assert!(runtime_options(&store, &config)
            .expect("options load")
            .is_none());
    }
}
