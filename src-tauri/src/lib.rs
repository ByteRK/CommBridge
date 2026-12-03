//! CommBridge desktop application entry point.

mod app;
mod channel;
mod commands;
mod config;
mod constants;
mod error;
mod format;
mod history;
mod ipc;
mod logging;
mod parser;
mod transport;
mod types;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use tauri::Manager;

use app::AppState;
use channel::manager::ChannelManager;
use config::ConfigStore;
use history::HistoryStore;

/// WebView2 fails to create a brand new profile under `%LOCALAPPDATA%` on some
/// Windows hosts (security software / profile ACLs). The exe-adjacent profile
/// is the portable default; fall back to the Tauri app-data path only when the
/// exe directory is not writable.
fn resolve_webview_profile(
    app: &tauri::App,
    exe_dir: &Path,
) -> Result<PathBuf, Box<dyn std::error::Error>> {
    let portable = exe_dir.join("webview-profile");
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
            let config = Arc::new(ConfigStore::new(exe_dir));
            let use_system_title_bar = config.view().config.ui.use_system_title_bar;
            let history = Arc::new(HistoryStore::new(exe_dir));
            let manager = ChannelManager::spawn(app.handle().clone(), history.clone());
            app.manage(AppState {
                manager,
                config,
                history,
            });

            let profile = resolve_webview_profile(app, exe_dir)?;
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
            commands::channel::get_stats,
            commands::channel::set_buffer_limit,
            commands::serial::list_serial_ports,
            commands::config::load_config,
            commands::config::save_config,
            commands::log::start_log,
            commands::log::stop_log,
            commands::log::set_log_options,
            commands::log::pick_log_directory,
            commands::history::list_history,
            commands::history::set_history_pinned,
            commands::history::delete_history,
            commands::history::clear_history,
            commands::parser::list_parsers,
            commands::parser::set_parser,
            commands::window::set_system_title_bar,
            commands::window::window_minimize,
            commands::window::window_toggle_maximize,
            commands::window::window_is_maximized,
            commands::window::window_close,
        ])
        .run(tauri::generate_context!())
}
