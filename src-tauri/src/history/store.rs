//! History store with JSONL persistence for pinned entries only.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};

use crate::config::writable_probe::probe_writable;
use crate::constants::HISTORY_FILE_NAME;
use crate::types::{now_ms, DisplayFormat};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryEntry {
    pub id: u64,
    pub content: String,
    pub format: DisplayFormat,
    pub target_label: String,
    pub sent_at_ms: u64,
    pub is_pinned: bool,
    pub bytes_written: usize,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryView {
    pub entries: Vec<HistoryEntry>,
    pub is_persistence_enabled: bool,
    pub error: Option<String>,
}

struct HistoryState {
    entries: Vec<HistoryEntry>,
    next_id: u64,
    is_persistence_enabled: bool,
    error: Option<String>,
}

pub struct HistoryStore {
    path: PathBuf,
    state: Mutex<HistoryState>,
}

impl HistoryStore {
    pub fn new(exe_dir: &Path) -> Self {
        let path = exe_dir.join(HISTORY_FILE_NAME);
        let is_persistence_enabled = probe_writable(exe_dir);
        let (entries, load_error) = load_pinned(&path, is_persistence_enabled);
        let next_id = entries.iter().map(|entry| entry.id).max().unwrap_or(0) + 1;
        let error = if is_persistence_enabled {
            load_error
        } else {
            Some("历史目录不可写，固定发送历史仅保存在内存".to_string())
        };
        Self {
            path,
            state: Mutex::new(HistoryState {
                entries,
                next_id,
                is_persistence_enabled,
                error,
            }),
        }
    }

    pub fn view(&self) -> HistoryView {
        let state = self.lock();
        HistoryView {
            entries: state.entries.clone(),
            is_persistence_enabled: state.is_persistence_enabled,
            error: state.error.clone(),
        }
    }

    pub fn record(
        &self,
        content: String,
        format: DisplayFormat,
        target_label: String,
        bytes_written: usize,
    ) -> HistoryView {
        let mut state = self.lock();
        let entry = HistoryEntry {
            id: state.next_id,
            content,
            format,
            target_label,
            sent_at_ms: now_ms(),
            is_pinned: false,
            bytes_written,
        };
        state.next_id = state.next_id.saturating_add(1);
        state.entries.insert(0, entry);
        drop(state);
        self.view()
    }

    pub fn set_pinned(&self, id: u64, is_pinned: bool) -> HistoryView {
        let mut state = self.lock();
        if let Some(entry) = state.entries.iter_mut().find(|entry| entry.id == id) {
            entry.is_pinned = is_pinned;
        }
        persist_pinned(&self.path, &mut state);
        drop(state);
        self.view()
    }

    pub fn delete(&self, id: u64) -> HistoryView {
        let mut state = self.lock();
        state.entries.retain(|entry| entry.id != id);
        persist_pinned(&self.path, &mut state);
        drop(state);
        self.view()
    }

    pub fn clear(&self, include_pinned: bool) -> HistoryView {
        let mut state = self.lock();
        if include_pinned {
            state.entries.clear();
        } else {
            state.entries.retain(|entry| entry.is_pinned);
        }
        persist_pinned(&self.path, &mut state);
        drop(state);
        self.view()
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HistoryState> {
        match self.state.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        }
    }
}

fn load_pinned(path: &Path, persistence_enabled: bool) -> (Vec<HistoryEntry>, Option<String>) {
    if !persistence_enabled {
        return (Vec::new(), None);
    }
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return (Vec::new(), None),
        Err(error) => {
            return (
                Vec::new(),
                Some(format!("读取固定发送历史失败，仅本次内存可用: {error}")),
            )
        }
    };
    let mut entries = Vec::new();
    for line in text.lines().filter(|line| !line.trim().is_empty()) {
        match serde_json::from_str::<HistoryEntry>(line) {
            Ok(mut entry) => {
                entry.is_pinned = true;
                entries.push(entry);
            }
            Err(_) => continue,
        }
    }
    (entries, None)
}

fn persist_pinned(path: &Path, state: &mut HistoryState) {
    if !state.is_persistence_enabled {
        return;
    }
    let mut body = String::new();
    for entry in state.entries.iter().filter(|entry| entry.is_pinned) {
        match serde_json::to_string(entry) {
            Ok(line) => {
                body.push_str(&line);
                body.push('\n');
            }
            Err(error) => {
                state.error = Some(format!("序列化固定发送历史失败: {error}"));
                return;
            }
        }
    }
    let temp_path = path.with_extension("jsonl.tmp");
    let write_result = fs::write(&temp_path, body.as_bytes())
        .and_then(|()| fs::rename(&temp_path, path));
    match write_result {
        Ok(()) => state.error = None,
        Err(error) => {
            let _ = fs::remove_file(&temp_path);
            state.error = Some(format!("写入固定发送历史失败: {error}"));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::HistoryStore;
    use crate::types::DisplayFormat;

    fn temp_dir() -> tempfile::TempDir {
        let target = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target");
        std::fs::create_dir_all(&target).expect("target dir");
        tempfile::Builder::new()
            .prefix("commbridge-history-")
            .tempdir_in(target)
            .expect("temp dir")
    }

    #[test]
    fn unpinned_entries_are_memory_only() {
        let dir = temp_dir();
        let store = HistoryStore::new(dir.path());
        store.record("abc".to_string(), DisplayFormat::Ascii, "当前通道".to_string(), 3);
        let view = store.view();
        assert_eq!(view.entries.len(), 1);
        assert!(!view.entries[0].is_pinned);
        drop(store);

        let reopened = HistoryStore::new(dir.path());
        assert!(reopened.view().entries.is_empty());
    }

    #[test]
    fn pinned_entries_survive_restart_and_unpinning_removes_them() {
        let dir = temp_dir();
        let store = HistoryStore::new(dir.path());
        let view = store.record("AA BB".to_string(), DisplayFormat::Hex, "127.0.0.1:9000".to_string(), 2);
        let id = view.entries[0].id;
        let view = store.set_pinned(id, true);
        assert!(view.entries[0].is_pinned);
        drop(store);

        let reopened = HistoryStore::new(dir.path());
        let view = reopened.view();
        assert_eq!(view.entries.len(), 1);
        assert_eq!(view.entries[0].content, "AA BB");
        assert!(view.entries[0].is_pinned);

        let view = reopened.set_pinned(id, false);
        assert!(!view.entries[0].is_pinned);
        drop(reopened);
        assert!(HistoryStore::new(dir.path()).view().entries.is_empty());
    }

    #[test]
    fn delete_and_clear_respect_pins() {
        let dir = temp_dir();
        let store = HistoryStore::new(dir.path());
        let first = store.record("one".to_string(), DisplayFormat::Ascii, "a".to_string(), 1);
        let second = store.record("two".to_string(), DisplayFormat::Ascii, "b".to_string(), 1);
        let pinned_id = first.entries[0].id;
        store.set_pinned(pinned_id, true);
        let deleted_id = second.entries[0].id;
        let view = store.delete(deleted_id);
        assert_eq!(view.entries.len(), 1);

        store.record("three".to_string(), DisplayFormat::Ascii, "c".to_string(), 1);
        let view = store.clear(false);
        assert_eq!(view.entries.len(), 1);
        assert!(view.entries[0].is_pinned);
        let view = store.clear(true);
        assert!(view.entries.is_empty());
    }
}
