//! Traffic logging: one writer thread per start, per-instance directory,
//! optional timestamp prefix and custom timestamp format.

pub mod worker;
pub mod writer;

pub use worker::LogHandle;
pub use writer::{validate_timestamp_format, LogOptions, LogRecord};

use serde::Serialize;

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct LogState {
    pub is_active: bool,
    pub directory: Option<String>,
    pub error: Option<String>,
}

impl LogState {
    pub fn inactive() -> Self {
        Self {
            is_active: false,
            directory: None,
            error: None,
        }
    }
}
