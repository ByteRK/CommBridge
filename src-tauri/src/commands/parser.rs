//! Parser registry commands. Adding a parser only touches the backend registry;
//! the UI selector is populated from `list_parsers`.

use tauri::State;

use crate::app::AppState;
use crate::error::AppError;
use crate::parser::{available_parsers, ParserInfo};

#[tauri::command]
pub fn list_parsers() -> Vec<ParserInfo> {
    available_parsers()
}

#[tauri::command]
pub async fn set_parser(state: State<'_, AppState>, name: String) -> Result<(), AppError> {
    state.manager.set_parser(name).await
}
