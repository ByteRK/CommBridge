//! Unified transport abstraction. Each implementation owns its I/O tasks and
//! pushes events into one manager channel.

pub mod config;
mod reconnect;
pub mod serial;
mod server;
pub mod tcp_client;
pub mod tcp_server;
#[cfg(test)]
mod test_support;
pub mod udp;
pub mod udp_broadcast;
pub mod ws_client;
pub mod ws_server;

use async_trait::async_trait;
use bytes::Bytes;
use serde::{Deserialize, Serialize};
use tokio::sync::mpsc;

use crate::error::{AppError, ErrorCode, TransportError};
use crate::types::{now_ms, ChannelRole, ConnectionId, ConnectionState, Direction};

pub use config::{ForwardConfig, TransportConfig};

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectionInfo {
    pub id: ConnectionId,
    pub label: String,
    pub state: ConnectionState,
    pub rx_bytes: u64,
    pub tx_bytes: u64,
    /// Serial-forwarding server only: whether serial data is written to this
    /// client. Always true for non-forwarding servers.
    pub tx_enabled: bool,
    /// Serial-forwarding server only: whether this client's RX is forwarded to
    /// the serial port. At most one client is enabled at a time.
    pub rx_enabled: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SendTarget {
    /// Client transports: the channel's active peer. TCP server with multiple
    /// clients: send to every connection (the UI switches to Broadcast).
    Active,
    /// A specific server-side connection id.
    Connection(ConnectionId),
    /// All server-side connections.
    Broadcast,
}

impl Default for SendTarget {
    fn default() -> Self {
        Self::Active
    }
}

#[derive(Debug)]
pub enum TransportEvent {
    Opened,
    /// The peer went away but the transport will keep retrying. Unlike
    /// `Closed`, the session is still alive and must not be torn down.
    Reconnecting {
        reason: String,
    },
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
    /// Session generation; lets the manager drop events from a transport that
    /// has already been replaced by a newer session on the same role.
    pub generation: u64,
    pub event: TransportEvent,
}

#[derive(Clone)]
pub struct EventSink {
    role: ChannelRole,
    generation: u64,
    tx: mpsc::Sender<TaggedEvent>,
}

impl EventSink {
    /// Test/default constructor; manager-owned sessions use
    /// [`EventSink::with_generation`] so stale transports can be identified.
    #[cfg(test)]
    pub fn new(role: ChannelRole, tx: mpsc::Sender<TaggedEvent>) -> Self {
        Self {
            role,
            generation: 0,
            tx,
        }
    }

    pub fn with_generation(
        role: ChannelRole,
        tx: mpsc::Sender<TaggedEvent>,
        generation: u64,
    ) -> Self {
        Self {
            role,
            generation,
            tx,
        }
    }

    pub async fn send(&self, event: TransportEvent) {
        let _ = self
            .tx
            .send(TaggedEvent {
                role: self.role,
                generation: self.generation,
                event,
            })
            .await;
    }

    pub fn blocking_send(&self, event: TransportEvent) {
        let _ = self.tx.blocking_send(TaggedEvent {
            role: self.role,
            generation: self.generation,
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

    /// Aborts one server-side connection. Client-style transports return an
    /// explicit error instead of silently closing the whole channel.
    async fn disconnect(&mut self, _connection_id: ConnectionId) -> Result<(), TransportError> {
        Err(TransportError::new(
            crate::error::ErrorCode::UnsupportedOperation,
            "当前传输不支持断开指定连接",
        ))
    }
}

/// Emits one received chunk from a transport that buffers socket messages.
/// An empty buffer is skipped so ping/pong traffic cannot fabricate data.
pub(crate) async fn emit_stream_data(
    events: &EventSink,
    connection_id: ConnectionId,
    buffer: &mut Vec<u8>,
) {
    if buffer.is_empty() {
        return;
    }
    events
        .send(TransportEvent::Data {
            connection_id,
            direction: Direction::Rx,
            bytes: Bytes::from(std::mem::take(buffer)),
            received_at_ms: now_ms(),
        })
        .await;
}

/// Reports a transport-level failure that has no dedicated error code.
pub(crate) async fn emit_transport_error(events: &EventSink, message: String) {
    events
        .send(TransportEvent::Error {
            error: TransportError::new(ErrorCode::Internal, message),
        })
        .await;
}

pub fn build_transport(kind: config::TransportKind) -> Result<Box<dyn Transport>, AppError> {
    match kind {
        config::TransportKind::Serial => Ok(Box::new(serial::SerialTransport::new())),
        config::TransportKind::TcpClient => Ok(Box::new(tcp_client::TcpClientTransport::new())),
        config::TransportKind::TcpServer => Ok(Box::new(tcp_server::TcpServerTransport::new())),
        config::TransportKind::Udp => Ok(Box::new(udp::UdpTransport::new())),
        config::TransportKind::UdpBroadcast => {
            Ok(Box::new(udp_broadcast::UdpBroadcastTransport::new()))
        }
        config::TransportKind::WsClient => Ok(Box::new(ws_client::WsClientTransport::new())),
        config::TransportKind::WsServer => Ok(Box::new(ws_server::WsServerTransport::new())),
    }
}
