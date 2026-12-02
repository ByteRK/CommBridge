//! Application state shared by Tauri commands.

use std::sync::Arc;

use crate::channel::manager::ManagerHandle;
use crate::config::ConfigStore;

pub struct AppState {
    pub manager: ManagerHandle,
    pub config: Arc<ConfigStore>,
}
