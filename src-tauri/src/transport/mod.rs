//! Unified transport abstraction. Each implementation owns its I/O tasks and
//! pushes events into one manager channel.

pub mod config;
pub mod serial;
pub mod tcp_client;
pub mod tcp_server;

use async_trait::async_trait;
use bytes::Bytes;
use serde::Serialize;
use tokio::sync::mpsc;

use crate::error::{AppError, TransportError};
use crate::types::{ChannelRole, ConnectionId, ConnectionState, Direction};

pub use config::TransportConfig;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectionInfo {
    pub id: ConnectionId,
    pub label: String,
    pub state: ConnectionState,
    pub rx_bytes: u64,
    pub tx_bytes: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SendTarget {
    Active,
}

#[derive(Debug)]
pub enum TransportEvent {
    Opened,
    Closed {
        reason: String,
    },
    Data {
        connection_id: ConnectionId,
        direction: Direction,
        bytes: Bytes,
        received_at_ms: u64,
    },
    ConnectionOpened {
        info: ConnectionInfo,
    },
    ConnectionClosed {
        connection_id: ConnectionId,
        reason: String,
    },
    Error {
        error: TransportError,
    },
}

#[derive(Debug)]
pub struct TaggedEvent {
    pub role: ChannelRole,
    pub event: TransportEvent,
}

#[derive(Clone)]
pub struct EventSink {
    role: ChannelRole,
    tx: mpsc::Sender<TaggedEvent>,
}

impl EventSink {
    pub fn new(role: ChannelRole, tx: mpsc::Sender<TaggedEvent>) -> Self {
        Self { role, tx }
    }

    pub async fn send(&self, event: TransportEvent) {
        let _ = self
            .tx
            .send(TaggedEvent {
                role: self.role,
                event,
            })
            .await;
    }

    pub fn blocking_send(&self, event: TransportEvent) {
        let _ = self.tx.blocking_send(TaggedEvent {
            role: self.role,
            event,
        });
    }
}

#[async_trait]
pub trait Transport: Send {
    async fn open(
        &mut self,
        config: TransportConfig,
        events: EventSink,
    ) -> Result<(), TransportError>;
    async fn send(&mut self, target: SendTarget, payload: Bytes) -> Result<(), TransportError>;
    async fn close(&mut self) -> Result<(), TransportError>;
}

pub fn build_transport(kind: config::TransportKind) -> Result<Box<dyn Transport>, AppError> {
    match kind {
        config::TransportKind::Serial => Ok(Box::new(serial::SerialTransport::new())),
        config::TransportKind::TcpClient => Ok(Box::new(tcp_client::TcpClientTransport::new())),
        config::TransportKind::TcpServer => Ok(Box::new(tcp_server::TcpServerTransport::new())),
    }
}
