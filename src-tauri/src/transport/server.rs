//! Scaffolding shared by the listener transports (TCP server, WebSocket
//! server): command plumbing, target resolution and connection bookkeeping.
//!
//! The accept path and the socket loop stay in each transport because they
//! differ (plain `TcpStream` vs a WebSocket handshake); everything around them
//! is identical and lives here.

use std::collections::HashMap;
use std::future::Future;

use bytes::Bytes;
use tokio::net::TcpListener;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

use crate::constants::TRANSPORT_QUEUE_CAPACITY;
use crate::error::{ErrorCode, TransportError};
use crate::types::{ConnectionId, ConnectionState};

use super::{ConnectionInfo, EventSink, SendTarget, TransportEvent};

/// Commands handled by the listener task.
pub(crate) enum ServerCommand {
    Send { target: SendTarget, payload: Bytes },
    Disconnect { connection_id: ConnectionId },
}

/// Commands handled by one accepted connection task.
pub(crate) enum ConnectionCommand {
    Send(Bytes),
    Disconnect,
}

pub(crate) struct ActiveConnection {
    pub writer: mpsc::Sender<ConnectionCommand>,
}

impl ActiveConnection {
    pub(crate) fn new() -> (Self, mpsc::Receiver<ConnectionCommand>) {
        let (writer, receiver) = mpsc::channel(TRANSPORT_QUEUE_CAPACITY);
        (Self { writer }, receiver)
    }
}

/// Owns the listener task lifecycle for a server transport.
pub(crate) struct ServerCore {
    command_tx: Option<mpsc::Sender<ServerCommand>>,
    cancel: Option<CancellationToken>,
    task: Option<tokio::task::JoinHandle<()>>,
}

impl ServerCore {
    pub(crate) fn new() -> Self {
        Self {
            command_tx: None,
            cancel: None,
            task: None,
        }
    }

    /// Binds the listener, mapping `AddrInUse` to the error code the UI expects.
    pub(crate) async fn bind(
        &mut self,
        bind_address: &str,
        listen_port: u16,
        label: &str,
    ) -> Result<TcpListener, TransportError> {
        TcpListener::bind((bind_address, listen_port))
            .await
            .map_err(|error| {
                let code = if error.kind() == std::io::ErrorKind::AddrInUse {
                    ErrorCode::TcpPortInUse
                } else {
                    ErrorCode::Internal
                };
                TransportError::new(
                    code,
                    format!("{label} {bind_address}:{listen_port} 失败: {error}"),
                )
            })
    }

    /// Creates the command channel and returns the receiving half plus a cancel
    /// token for the listener task.
    pub(crate) fn command_channel(&mut self) -> (mpsc::Receiver<ServerCommand>, CancellationToken) {
        let (command_tx, command_rx) = mpsc::channel(TRANSPORT_QUEUE_CAPACITY);
        let cancel = CancellationToken::new();
        self.command_tx = Some(command_tx);
        self.cancel = Some(cancel.clone());
        (command_rx, cancel)
    }

    pub(crate) fn spawn(&mut self, task: impl Future<Output = ()> + Send + 'static) {
        self.task = Some(tokio::spawn(task));
    }

    pub(crate) fn send(
        &self,
        target: SendTarget,
        payload: Bytes,
        label: &str,
    ) -> Result<(), TransportError> {
        let sender = self.command_tx.as_ref().ok_or_else(|| {
            TransportError::new(ErrorCode::ChannelNotOpen, format!("{label}尚未打开"))
        })?;
        sender
            .try_send(ServerCommand::Send { target, payload })
            .map_err(|error| {
                TransportError::new(
                    ErrorCode::SendQueueFull,
                    format!("{label}发送队列不可用: {error}"),
                )
            })
    }

    pub(crate) fn disconnect(
        &self,
        connection_id: ConnectionId,
        label: &str,
    ) -> Result<(), TransportError> {
        let sender = self.command_tx.as_ref().ok_or_else(|| {
            TransportError::new(ErrorCode::ChannelNotOpen, format!("{label}尚未打开"))
        })?;
        sender
            .try_send(ServerCommand::Disconnect { connection_id })
            .map_err(|error| {
                TransportError::new(
                    ErrorCode::SendQueueFull,
                    format!("{label}断开队列不可用: {error}"),
                )
            })
    }

    /// Cancels the listener, drops the command channel and waits for the task.
    pub(crate) async fn close(&mut self, label: &str) -> Result<(), TransportError> {
        if let Some(cancel) = self.cancel.take() {
            cancel.cancel();
        }
        self.command_tx = None;
        if let Some(task) = self.task.take() {
            task.await.map_err(|error| {
                TransportError::new(ErrorCode::Internal, format!("等待{label}任务失败: {error}"))
            })?;
        }
        Ok(())
    }
}

pub(crate) fn connection_info(id: ConnectionId, label: String) -> ConnectionInfo {
    ConnectionInfo {
        id,
        label,
        state: ConnectionState::Connected,
        rx_bytes: 0,
        tx_bytes: 0,
        tx_enabled: true,
        rx_enabled: true,
    }
}

/// Resolves a UI send target to the connections that exist right now.
/// `Active` and `Broadcast` both reach every accepted client for a server.
fn resolve_targets(
    target: SendTarget,
    active: &HashMap<ConnectionId, ActiveConnection>,
    empty_message: &str,
) -> Result<Vec<ConnectionId>, TransportError> {
    match target {
        SendTarget::Broadcast | SendTarget::Active => {
            if active.is_empty() {
                Err(TransportError::new(
                    ErrorCode::ConnectionNotFound,
                    empty_message,
                ))
            } else {
                Ok(active.keys().copied().collect())
            }
        }
        SendTarget::Connection(id) => {
            if active.contains_key(&id) {
                Ok(vec![id])
            } else {
                Err(TransportError::new(
                    ErrorCode::ConnectionNotFound,
                    format!("连接 {id} 不存在或已断开"),
                ))
            }
        }
    }
}

pub(crate) async fn dispatch_send(
    active: &HashMap<ConnectionId, ActiveConnection>,
    target: SendTarget,
    payload: Bytes,
    events: &EventSink,
    empty_message: &str,
) {
    let connection_ids = match resolve_targets(target, active, empty_message) {
        Ok(ids) => ids,
        Err(error) => {
            events.send(TransportEvent::Error { error }).await;
            return;
        }
    };
    for connection_id in connection_ids {
        let Some(connection) = active.get(&connection_id) else {
            continue;
        };
        if let Err(error) = connection
            .writer
            .try_send(ConnectionCommand::Send(payload.clone()))
        {
            events
                .send(TransportEvent::Error {
                    error: TransportError::new(
                        ErrorCode::SendQueueFull,
                        format!("客户端发送队列不可用: {error}"),
                    ),
                })
                .await;
        }
    }
}

pub(crate) async fn dispatch_disconnect(
    active: &HashMap<ConnectionId, ActiveConnection>,
    connection_id: ConnectionId,
    events: &EventSink,
) {
    let Some(connection) = active.get(&connection_id) else {
        events
            .send(TransportEvent::Error {
                error: TransportError::new(
                    ErrorCode::ConnectionNotFound,
                    format!("连接 {connection_id} 不存在或已断开"),
                ),
            })
            .await;
        return;
    };
    let _ = connection.writer.try_send(ConnectionCommand::Disconnect);
}

/// Asks every accepted connection to stop when the listener shuts down.
pub(crate) fn shutdown_connections(active: &HashMap<ConnectionId, ActiveConnection>) {
    for connection in active.values() {
        let _ = connection.writer.try_send(ConnectionCommand::Disconnect);
    }
}
