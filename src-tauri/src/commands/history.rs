//! Send-history commands. History lives in the backend so pinned entries can
//! persist next to the executable.

use tauri::State;

use crate::app::AppState;
use crate::history::HistoryView;

#[tauri::command]
pub fn list_history(state: State<'_, AppState>) -> HistoryView {
    state.history.view()
}

#[tauri::command]
pub fn set_history_pinned(
    state: State<'_, AppState>,
    id: u64,
    is_pinned: bool,
) -> HistoryView {
    state.history.set_pinned(id, is_pinned)
}

#[tauri::command]
pub fn delete_history(state: State<'_, AppState>, id: u64) -> HistoryView {
    state.history.delete(id)
}

#[tauri::command]
pub fn clear_history(state: State<'_, AppState>, include_pinned: bool) -> HistoryView {
    state.history.clear(include_pinned)
}
