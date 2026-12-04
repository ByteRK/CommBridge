//! Writer-thread plumbing around [`LogSession`].

use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, SyncSender};
use std::thread::JoinHandle;

use tauri::{AppHandle, Emitter};

use super::writer::{startup_stamp, LogOptions, LogRecord, LogSession};
use super::LogState;
use crate::constants::LOG_QUEUE_LINES;
use crate::error::AppError;

pub enum LogCommand {
    Record(Box<LogRecord>),
    SetOptions(LogOptions),
}

pub enum LogStatus {
    Failed(String),
}

pub struct LogHandle {
    tx: Option<SyncSender<LogCommand>>,
    status_rx: Receiver<LogStatus>,
    thread: Option<JoinHandle<()>>,
    directory: PathBuf,
}

impl LogHandle {
    pub fn spawn(
        app: AppHandle,
        root: &Path,
        options: LogOptions,
    ) -> Result<Self, AppError> {
        Self::spawn_with(root, options, move |state| {
            let _ = app.emit("log_state_changed", state);
        })
    }

    pub(crate) fn spawn_with<F>(
        root: &Path,
        options: LogOptions,
        notify: F,
    ) -> Result<Self, AppError>
    where
        F: Fn(LogState) + Send + 'static,
    {
        let session = LogSession::open(root, options, std::process::id(), startup_stamp())?;
        let directory = session.directory().to_path_buf();
        let (tx, rx) = mpsc::sync_channel(LOG_QUEUE_LINES);
        let (status_tx, status_rx) = mpsc::channel();
        let thread = std::thread::Builder::new()
            .name("commbridge-log".to_string())
            .spawn(move || writer_loop(session, rx, status_tx, notify))
            .map_err(|error| AppError::new(crate::error::ErrorCode::LogWriteFailed, format!("启动日志线程失败: {error}")))?;
        Ok(Self {
            tx: Some(tx),
            status_rx,
            thread: Some(thread),
            directory,
        })
    }

    pub fn directory(&self) -> &Path {
        &self.directory
    }

    /// Non-blocking enqueue; returns false when the queue is full (line dropped).
    pub fn try_record(&self, record: LogRecord) -> bool {
        match self.tx.as_ref() {
            Some(tx) => tx.try_send(LogCommand::Record(Box::new(record))).is_ok(),
            None => false,
        }
    }

    pub fn set_options(&self, options: LogOptions) {
        if let Some(tx) = self.tx.as_ref() {
            let _ = tx.try_send(LogCommand::SetOptions(options));
        }
    }

    /// Returns a fatal writer error exactly once after the thread stopped.
    pub fn poll_failure(&self) -> Option<String> {
        match self.status_rx.try_recv() {
            Ok(LogStatus::Failed(message)) => Some(message),
            Err(_) => None,
        }
    }

    pub fn stop(mut self) {
        self.shutdown();
    }

    fn shutdown(&mut self) {
        self.tx = None;
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

impl Drop for LogHandle {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn writer_loop<F>(
    mut session: LogSession,
    rx: Receiver<LogCommand>,
    status: mpsc::Sender<LogStatus>,
    notify: F,
) where
    F: Fn(LogState),
{
    while let Ok(command) = rx.recv() {
        match command {
            LogCommand::Record(record) => {
                if let Err(error) = session.write(&record) {
                    let _ = status.send(LogStatus::Failed(error.message.clone()));
                    let state = LogState {
                        is_active: false,
                        directory: Some(session.directory().display().to_string()),
                        error: Some(error.message),
                    };
                    notify(state);
                    break;
                }
            }
            LogCommand::SetOptions(options) => session.set_options(options),
        }
    }
    session.flush();
}

#[cfg(test)]
mod tests {
    use std::io::Read;

    use super::LogHandle;
    use crate::logging::writer::{LogOptions, LogRecord};
    use crate::types::{ChannelRole, Direction, DisplayFormat};

    #[test]
    fn writer_thread_persists_records() {
        let base = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("target")
            .join(format!("commbridge-log-worker-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).expect("test base dir");
        let handle = LogHandle::spawn_with(&base, LogOptions::default(), |_| {}).expect("spawn");
        let directory = handle.directory().to_path_buf();
        let record = LogRecord {
            received_at_ms: crate::types::now_ms(),
            direction: Direction::Tx,
            role: ChannelRole::Primary,
            connection_id: 3,
            peer: Some("127.0.0.1:14387".to_string()),
            format: DisplayFormat::Hex,
            text: "41 42".to_string(),
        };
        assert!(handle.try_record(record));
        handle.stop();

        let file = std::fs::read_dir(&directory)
            .expect("read dir")
            .filter_map(|entry| entry.ok())
            .find(|entry| entry.file_name().to_string_lossy().starts_with("traffic-"))
            .expect("traffic log");
        let mut text = String::new();
        std::fs::File::open(file.path())
            .expect("open log")
            .read_to_string(&mut text)
            .expect("read log");
        assert!(text.contains("[TX] [PRIMARY] [conn:3 127.0.0.1:14387] [HEX] 41 42"));
        let _ = std::fs::remove_dir_all(&base);
    }
}
