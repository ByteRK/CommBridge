//! Application and transport errors. Every error carries a stable code and a
//! human-readable message; command boundaries serialize this type.

use serde::Serialize;
use thiserror::Error;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ErrorCode {
    SerialPortNotFound,
    SerialPortBusy,
    TcpPortInUse,
    TcpConnectFailed,
    UdpBindFailed,
    WebSocketHandshakeFailed,
    ConnectionNotFound,
    ConnectionLimitReached,
    InvalidHex,
    InvalidConfig,
    ConfigNotWritable,
    LogWriteFailed,
    ParserError,
    UnsupportedOperation,
    ChannelNotOpen,
    SendQueueFull,
    Internal,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppError {
    pub code: ErrorCode,
    pub message: String,
    pub detail: Option<String>,
}

impl AppError {
    pub fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            detail: None,
        }
    }

    pub fn internal(message: impl Into<String>) -> Self {
        Self::new(ErrorCode::Internal, message)
    }
}

#[derive(Debug, Clone, Error)]
#[error("{message}")]
pub struct TransportError {
    pub code: ErrorCode,
    pub message: String,
    pub detail: Option<String>,
}

impl TransportError {
    pub fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            detail: None,
        }
    }
}

impl From<TransportError> for AppError {
    fn from(value: TransportError) -> Self {
        Self {
            code: value.code,
            message: value.message,
            detail: value.detail,
        }
    }
}

impl From<std::io::Error> for TransportError {
    fn from(value: std::io::Error) -> Self {
        Self::new(ErrorCode::Internal, value.to_string())
    }
}
