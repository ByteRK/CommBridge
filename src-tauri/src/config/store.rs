//! Load/save with a per-instance file lock and an atomic-ish replace.

use std::fs::{self, File, OpenOptions};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use fs2::FileExt;

use crate::config::model::{AppConfig, ConfigView, ScriptConfig};
use crate::config::probe_writable;
use crate::error::{AppError, ErrorCode};

const CONFIG_FILE_NAME: &str = "commbridge.config.json";
const LOCK_FILE_NAME: &str = ".commbridge.lock";
const INVALID_BACKUP_NAME: &str = "commbridge.config.invalid.json";

struct ConfigState {
    config: AppConfig,
    is_persistence_enabled: bool,
    error: Option<String>,
    _lock: Option<File>,
}

pub struct ConfigStore {
    path: PathBuf,
    state: Mutex<ConfigState>,
}

impl ConfigStore {
    pub fn new(exe_dir: &Path) -> Self {
        let path = exe_dir.join(CONFIG_FILE_NAME);
        let lock_path = exe_dir.join(LOCK_FILE_NAME);
        let mut error = None;
        let mut is_enabled = probe_writable(exe_dir);

        let lock = if is_enabled {
            match try_lock(&lock_path) {
                Ok(file) => Some(file),
                Err(lock_error) => {
                    is_enabled = false;
                    error = Some(format!("另一个实例正在使用配置，本次不保存: {lock_error}"));
                    None
                }
            }
        } else {
            error = Some("配置目录不可写，本次不保存配置".to_string());
            None
        };

        let mut config = match load_config(&path, is_enabled) {
            Ok(config) => config,
            Err(load_error) => {
                error = Some(load_error);
                AppConfig::default()
            }
        };
        config.script.normalize();

        Self {
            path,
            state: Mutex::new(ConfigState {
                config,
                is_persistence_enabled: is_enabled,
                error,
                _lock: lock,
            }),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, ConfigState> {
        match self.state.lock() {
            Ok(state) => state,
            Err(poisoned) => poisoned.into_inner(),
        }
    }

    pub fn view(&self) -> ConfigView {
        let state = self.lock();
        ConfigView {
            config: state.config.clone(),
            is_persistence_enabled: state.is_persistence_enabled,
            error: state.error.clone(),
            path: self.path.display().to_string(),
        }
    }

    /// `<data>/scripts`, next to the configuration file.
    pub fn scripts_dir(&self) -> PathBuf {
        self.path
            .parent()
            .unwrap_or_else(|| Path::new("."))
            .join("scripts")
    }

    /// Source file for a library entry, e.g. `<data>/scripts/main.rhai`.
    pub fn script_file(&self, id: &str) -> PathBuf {
        self.scripts_dir().join(format!("{id}.rhai"))
    }

    #[cfg(test)]
    pub fn save(&self, config: AppConfig) -> Result<(), AppError> {
        let mut state = self.lock();
        self.persist(&mut state, config)
    }

    /// Full save sent by the UI. The script library is owned by the backend
    /// (its sources live under `<data>/scripts` and every change goes through a
    /// script command), so the stored library always wins: a UI snapshot built
    /// before an enable/disable round trip must not revert it.
    pub fn save_from_frontend(&self, mut config: AppConfig) -> Result<(), AppError> {
        let mut state = self.lock();
        config.script = state.config.script.clone();
        self.persist(&mut state, config)
    }

    /// Applies one script-library mutation under the same lock used by save,
    /// so a concurrent full UI save and a script command can never lose each
    /// other's changes. The in-memory configuration always reflects the
    /// mutation; `error` only reports that it could not be written to disk.
    pub fn update_script<F>(&self, mutate: F) -> ScriptUpdate
    where
        F: FnOnce(&mut ScriptConfig),
    {
        let mut state = self.lock();
        let mut config = state.config.clone();
        mutate(&mut config.script);
        let error = self.persist(&mut state, config.clone()).err();
        ScriptUpdate { config, error }
    }

    fn persist(&self, state: &mut ConfigState, mut config: AppConfig) -> Result<(), AppError> {
        config.script.normalize();
        config.schema_version = 1;
        // Keep the session's configuration current even when the file cannot be
        // written: runtime features must not depend on a writable data folder.
        state.config = config.clone();
        if !state.is_persistence_enabled {
            return Err(AppError::new(
                ErrorCode::ConfigNotWritable,
                state
                    .error
                    .clone()
                    .unwrap_or_else(|| "配置目录不可写".to_string()),
            ));
        }
        let serialized = serde_json::to_string_pretty(&config).map_err(|error| {
            AppError::new(ErrorCode::InvalidConfig, format!("配置序列化失败: {error}"))
        })?;
        let temp_path = self.path.with_extension("json.tmp");
        fs::write(&temp_path, serialized.as_bytes()).map_err(|error| {
            AppError::new(
                ErrorCode::ConfigNotWritable,
                format!("写入临时配置失败: {error}"),
            )
        })?;
        // Windows rename does not replace an existing file.
        let _ = fs::remove_file(&self.path);
        fs::rename(&temp_path, &self.path).map_err(|error| {
            AppError::new(
                ErrorCode::ConfigNotWritable,
                format!("替换配置文件失败: {error}"),
            )
        })?;
        state.error = None;
        Ok(())
    }
}

/// Result of [`ConfigStore::update_script`]: the configuration after the
/// mutation plus an optional persistence error (the change is live either way).
pub struct ScriptUpdate {
    pub config: AppConfig,
    pub error: Option<AppError>,
}

fn try_lock(lock_path: &Path) -> std::io::Result<File> {
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(lock_path)?;
    file.try_lock_exclusive()?;
    Ok(file)
}

fn load_config(path: &Path, persistence_enabled: bool) -> Result<AppConfig, String> {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(AppConfig::default())
        }
        Err(error) => return Err(format!("读取配置失败，回退默认值: {error}")),
    };
    match serde_json::from_str::<AppConfig>(&text) {
        Ok(config) => Ok(config),
        Err(error) => {
            if persistence_enabled {
                let backup = path.with_file_name(INVALID_BACKUP_NAME);
                let _ = fs::copy(path, &backup);
            }
            Err(format!("配置解析失败，已回退默认值: {error}"))
        }
    }
}

#[cfg(test)]
mod tests {
    use tempfile::TempDir;

    use super::ConfigStore;
    use crate::config::model::{
        AppConfig, CommandGroup, CommandItem, LogConfig, ScriptConfig, ScriptMeta, Theme, UiConfig,
    };
    use crate::transport::config::{
        ForwardConfig, SerialConfig, StopBits, TcpServerConfig, TransportConfig,
    };
    use crate::types::DisplayFormat;

    fn sample_config() -> AppConfig {
        AppConfig {
            schema_version: 1,
            last_channel: Some(TransportConfig::Serial(SerialConfig {
                port_name: "COM4".to_string(),
                baud_rate: 115200,
                data_bits: 8,
                stop_bits: StopBits::One,
                parity: crate::transport::config::Parity::None,
                flow_control: crate::transport::config::FlowControl::None,
            })),
            last_forward: Some(ForwardConfig::Server {
                target: TcpServerConfig {
                    bind_address: "127.0.0.1".to_string(),
                    listen_port: 9001,
                    max_connections: None,
                },
            }),
            log: LogConfig {
                last_directory: Some("D:/Logs".to_string()),
                is_timestamp_enabled: false,
                timestamp_format: "%Y-%m-%d %H:%M:%S".to_string(),
            },
            ui: UiConfig {
                theme: Theme::Light,
                format: DisplayFormat::Hex,
                show_hex_offset: true,
                buffer_limit_bytes: 1024 * 1024,
                column_widths_px: [240, 300],
                font_size_px: 15,
                use_system_title_bar: true,
                auto_allow_forward_rx: true,
            },
            commands: vec![CommandGroup {
                id: 1,
                name: "常用".to_string(),
                items: vec![CommandItem {
                    id: 2,
                    content: "AA BB CC".to_string(),
                    note: "回显测试".to_string(),
                }],
            }],
            script: ScriptConfig {
                enabled: true,
                active_id: "main".to_string(),
                scripts: vec![ScriptMeta {
                    id: "main".to_string(),
                    name: "默认脚本".to_string(),
                    interval_ms: 2500,
                }],
                legacy_interval_ms: 0,
            },
        }
    }

    fn test_dir() -> TempDir {
        let target = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target");
        std::fs::create_dir_all(&target).expect("target dir");
        tempfile::Builder::new()
            .prefix("commbridge-config-")
            .tempdir_in(target)
            .expect("temp dir")
    }

    #[test]
    fn save_and_reload_round_trip() {
        let directory = test_dir();
        let store = ConfigStore::new(directory.path());
        assert!(store.view().is_persistence_enabled);
        store.save(sample_config()).expect("save");
        drop(store);

        let reopened = ConfigStore::new(directory.path());
        let view = reopened.view();
        assert_eq!(view.config.last_channel, sample_config().last_channel);
        assert_eq!(view.config.last_forward, sample_config().last_forward);
        assert_eq!(view.config.log, sample_config().log);
        assert_eq!(
            view.config.ui.buffer_limit_bytes,
            sample_config().ui.buffer_limit_bytes
        );
        assert_eq!(
            view.config.ui.column_widths_px,
            sample_config().ui.column_widths_px
        );
        assert_eq!(view.config.ui.font_size_px, sample_config().ui.font_size_px);
        assert_eq!(
            view.config.ui.use_system_title_bar,
            sample_config().ui.use_system_title_bar
        );
        assert_eq!(view.config.ui.theme, Theme::Light);
        assert_eq!(view.config.commands, sample_config().commands);
        assert_eq!(view.config.script, sample_config().script);
    }

    #[test]
    fn a_stale_ui_save_does_not_revert_the_script_library() {
        let directory = test_dir();
        let store = ConfigStore::new(directory.path());
        let stale = sample_config();
        store.save(stale.clone()).expect("save");

        // The script command flips the flag; the UI snapshot was built before.
        let update = store.update_script(|script| script.enabled = false);
        assert!(update.error.is_none(), "{:?}", update.error);
        let mut snapshot = stale.clone();
        snapshot.script.enabled = true;
        snapshot.script.active_id = "main".to_string();
        snapshot.script.scripts = vec![ScriptMeta {
            id: "main".to_string(),
            name: "旧快照".to_string(),
            interval_ms: 1000,
        }];
        // The UI save also carries unrelated changes that must be kept.
        snapshot.ui.font_size_px = 12;
        store.save_from_frontend(snapshot).expect("frontend save");

        let view = store.view();
        assert!(
            !view.config.script.enabled,
            "stale UI script state must not win"
        );
        assert_eq!(view.config.script.active_id, "main");
        assert_eq!(view.config.script.scripts.len(), 1);
        assert_eq!(
            view.config.script.scripts[0].name, "默认脚本",
            "stale UI script list must not win"
        );
        assert_eq!(view.config.ui.font_size_px, 12);
    }

    #[test]
    fn script_update_keeps_the_rest_of_the_configuration() {
        let directory = test_dir();
        let store = ConfigStore::new(directory.path());
        store.save(sample_config()).expect("save");

        let update = store.update_script(|script| {
            script.enabled = false;
            script.active_id = "main".to_string();
        });
        assert!(update.error.is_none(), "{:?}", update.error);
        assert!(!update.config.script.enabled);
        assert_eq!(update.config.ui.theme, Theme::Light);
        assert_eq!(update.config.last_channel, sample_config().last_channel);
    }

    #[test]
    fn legacy_config_without_new_ui_fields_uses_defaults() {
        let directory = test_dir();
        std::fs::write(
            directory.path().join("commbridge.config.json"),
            br#"{"schemaVersion":1,"lastChannel":null,"lastForward":null,"log":{"lastDirectory":null,"isTimestampEnabled":true,"timestampFormat":"%H:%M:%S%.3f"},"ui":{"theme":"dark","format":"ascii","showHexOffset":false,"bufferLimitBytes":4194304,"columnWidthsPx":[264,288],"fontSizePx":13}}"#,
        )
        .expect("write legacy config");
        let store = ConfigStore::new(directory.path());
        let view = store.view();
        assert!(view.error.is_none());
        // Missing field: frameless (custom) titlebar stays the default.
        assert!(!view.config.ui.use_system_title_bar);
        // Legacy configs have no commands; they default to an empty list.
        assert!(view.config.commands.is_empty());
        // "自动放行 RX" defaults to on for configs written before it existed.
        assert!(view.config.ui.auto_allow_forward_rx);
        // Scripts are opt-in: old configs start with them disabled.
        assert!(!view.config.script.enabled);
        assert_eq!(view.config.script.active_id, "main");
        assert_eq!(view.config.script.scripts.len(), 1);
        assert_eq!(view.config.script.scripts[0].interval_ms, 1000);
    }

    #[test]
    fn legacy_single_script_interval_migrates_to_library() {
        let directory = test_dir();
        std::fs::write(
            directory.path().join("commbridge.config.json"),
            br#"{"schemaVersion":1,"script":{"enabled":true,"intervalMs":2500}}"#,
        )
        .expect("write legacy script config");
        let store = ConfigStore::new(directory.path());
        let view = store.view();
        assert!(view.error.is_none());
        assert!(view.config.script.enabled);
        assert_eq!(view.config.script.active_id, "main");
        assert_eq!(view.config.script.scripts.len(), 1);
        assert_eq!(view.config.script.scripts[0].id, "main");
        assert_eq!(view.config.script.scripts[0].interval_ms, 2500);
    }

    #[test]
    fn invalid_config_falls_back_and_backs_up() {
        let directory = test_dir();
        std::fs::write(
            directory.path().join("commbridge.config.json"),
            b"{not json",
        )
        .expect("write invalid config");
        let store = ConfigStore::new(directory.path());
        let view = store.view();
        assert!(view.error.is_some());
        assert_eq!(view.config, AppConfig::default());
        assert!(directory
            .path()
            .join("commbridge.config.invalid.json")
            .exists());
    }
}
