//! CommBridge desktop application entry point.

mod app;
mod channel;
mod commands;
mod config;
mod constants;
mod error;
mod format;
mod ipc;
mod logging;
mod script;
mod transport;
mod types;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use tauri::Manager;

use app::AppState;
use channel::manager::ChannelManager;
use config::ConfigStore;

/// Runtime data lives in `<exe-dir>/data/` so config, logs and the WebView2
/// profile do not litter the application directory. Falls back to the exe
/// directory only when `data/` cannot be created/written.
fn prepare_data_dir(exe_dir: &Path) -> PathBuf {
    let data_dir = exe_dir.join("data");
    if is_writable_dir(&data_dir) {
        return data_dir;
    }
    exe_dir.to_path_buf()
}

/// Moves files created by older versions (`commbridge.config.json`,
/// `webview-profile/`, `logs/`) into `data/` when possible.
fn migrate_legacy_data(exe_dir: &Path, data_dir: &Path) {
    if exe_dir == data_dir {
        return;
    }
    for name in [
        "commbridge.config.json",
        "commbridge.config.invalid.json",
        "commbridge.config.json.tmp",
        "commbridge.history.jsonl",
        ".commbridge.lock",
        "webview-profile",
        "logs",
    ] {
        let legacy = exe_dir.join(name);
        let target = data_dir.join(name);
        if !legacy.exists() {
            continue;
        }
        if target.exists() {
            // Stale root lock from an older version: the new lock lives in data/.
            if name == ".commbridge.lock" {
                let _ = std::fs::remove_file(&legacy);
            }
            continue;
        }
        // Directory moves can fail if WebView2 still holds the profile; a
        // best-effort move is enough, new data always goes to data/.
        let _ = std::fs::rename(&legacy, &target);
    }
}

/// WebView2 fails to create a brand new profile under `%LOCALAPPDATA%` on some
/// Windows hosts (security software / profile ACLs). The data-adjacent profile
/// is the portable default; fall back to the Tauri app-data path only when the
/// data directory is not writable.
fn resolve_webview_profile(
    app: &tauri::App,
    data_dir: &Path,
) -> Result<PathBuf, Box<dyn std::error::Error>> {
    let portable = data_dir.join("webview-profile");
    if is_writable_dir(&portable) {
        return Ok(portable);
    }
    Ok(app.path().app_local_data_dir()?)
}

fn is_writable_dir(path: &Path) -> bool {
    if std::fs::create_dir_all(path).is_err() {
        return false;
    }
    let probe = path.join(".write-probe");
    match std::fs::write(&probe, b"ok") {
        Ok(()) => {
            let _ = std::fs::remove_file(&probe);
            true
        }
        Err(_) => false,
    }
}

pub fn run() -> tauri::Result<()> {
    let filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info"));
    let _ = tracing_subscriber::fmt().with_env_filter(filter).try_init();

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            tracing::info!("CommBridge setup: start");
            let exe = std::env::current_exe()?;
            let exe_dir = exe.parent().ok_or_else(|| {
                std::io::Error::new(std::io::ErrorKind::NotFound, "可执行文件没有父目录")
            })?;
            let data_dir = prepare_data_dir(exe_dir);
            migrate_legacy_data(exe_dir, &data_dir);
            tracing::info!(path = %data_dir.display(), "using data directory");
            let config = Arc::new(ConfigStore::new(&data_dir));
            let initial = config.view();
            let use_system_title_bar = initial.config.ui.use_system_title_bar;
            // Prepare the enabled send script before the window exists: opening
            // the first channel then starts it immediately, without depending on
            // the UI having pushed its copy of the configuration.
            let initial_script = match commands::script::runtime_options(&config, &initial.config) {
                Ok(options) => options,
                Err(error) => {
                    tracing::warn!(message = %error.message, "脚本配置不可用，启动时忽略");
                    None
                }
            };
            let manager = ChannelManager::spawn(app.handle().clone(), initial_script);
            app.manage(AppState { manager, config });

            let profile = resolve_webview_profile(app, &data_dir)?;
            tracing::info!(path = %profile.display(), "using WebView2 profile");
            let window = tauri::WebviewWindowBuilder::new(
                app,
                "main",
                tauri::WebviewUrl::App("index.html".into()),
            )
            .title("CommBridge")
            .inner_size(1280.0, 800.0)
            .min_inner_size(900.0, 640.0)
            .decorations(use_system_title_bar)
            .data_directory(profile)
            .build()?;
            window.set_focus()?;
            tracing::info!(
                system_title_bar = use_system_title_bar,
                "CommBridge setup: done"
            );
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::channel::attach_data_channel,
            commands::channel::open_channel,
            commands::channel::close_channel,
            commands::channel::send_data,
            commands::channel::set_display_format,
            commands::channel::clear_buffer,
            commands::channel::disconnect_connection,
            commands::channel::set_forward_direction,
            commands::channel::set_auto_allow_forward_rx,
            commands::channel::get_stats,
            commands::channel::set_buffer_limit,
            commands::serial::list_serial_ports,
            commands::config::load_config,
            commands::config::save_config,
            commands::log::start_log,
            commands::log::stop_log,
            commands::log::set_log_options,
            commands::log::pick_log_directory,
            commands::network::list_local_addresses,
            commands::script::script_library,
            commands::script::script_detail,
            commands::script::validate_script,
            commands::script::save_script,
            commands::script::create_script,
            commands::script::delete_script,
            commands::script::set_active_script,
            commands::script::move_script,
            commands::script::set_script_enabled,
            commands::script::script_state,
            commands::window::set_system_title_bar,
            commands::window::window_minimize,
            commands::window::window_toggle_maximize,
            commands::window::window_is_maximized,
            commands::window::window_close,
        ])
        .run(tauri::generate_context!())
}
