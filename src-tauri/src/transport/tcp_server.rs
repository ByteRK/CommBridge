//! TCP server supporting multiple simultaneous clients. Serial-forwarding
//! passthrough reuses this transport with `max_connections = Some(1)`.

use std::collections::HashMap;
use std::net::SocketAddr;

use async_trait::async_trait;
use bytes::Bytes;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

use crate::constants::{MAX_READ_CHUNK_BYTES, TRANSPORT_QUEUE_CAPACITY};
use crate::error::{ErrorCode, TransportError};
use crate::types::{now_ms, ConnectionId, ConnectionState, Direction};

use super::config::{TcpServerConfig, TransportConfig};
use super::{ConnectionInfo, EventSink, SendTarget, Transport, TransportEvent};

enum ServerCommand {
    Send { target: SendTarget, payload: Bytes },
    Disconnect { connection_id: ConnectionId },
}

enum ConnectionCommand {
    Send(Bytes),
    Disconnect,
}

struct ActiveConnection {
    writer: mpsc::Sender<ConnectionCommand>,
}

pub struct TcpServerTransport {
    command_tx: Option<mpsc::Sender<ServerCommand>>,
    cancel: Option<CancellationToken>,
    task: Option<tokio::task::JoinHandle<()>>,
}

impl TcpServerTransport {
    pub fn new() -> Self {
        Self {
            command_tx: None,
            cancel: None,
            task: None,
        }
    }
}

#[async_trait]
impl Transport for TcpServerTransport {
    async fn open(
        &mut self,
        config: TransportConfig,
        events: EventSink,
    ) -> Result<(), TransportError> {
        let TransportConfig::TcpServer(server_config) = config else {
            return Err(TransportError::new(
                ErrorCode::InvalidConfig,
                "TCP 服务端传输收到非服务端配置",
            ));
        };
        let listener = bind_listener(&server_config).await?;
        let max_connections = server_config.max_connections;
        let (command_tx, command_rx) = mpsc::channel(TRANSPORT_QUEUE_CAPACITY);
        let cancel = CancellationToken::new();
        let task_cancel = cancel.clone();
        let task = tokio::spawn(run_server(
            listener,
            events,
            command_rx,
            task_cancel,
            max_connections,
        ));
        self.command_tx = Some(command_tx);
        self.cancel = Some(cancel);
        self.task = Some(task);
        Ok(())
    }

    async fn send(&mut self, target: SendTarget, payload: Bytes) -> Result<(), TransportError> {
        let sender = self
            .command_tx
            .as_ref()
            .ok_or_else(|| TransportError::new(ErrorCode::ChannelNotOpen, "TCP 服务端尚未打开"))?;
        sender
            .try_send(ServerCommand::Send { target, payload })
            .map_err(|error| {
                TransportError::new(
                    ErrorCode::SendQueueFull,
                    format!("TCP 服务端发送队列不可用: {error}"),
                )
            })
    }

    async fn disconnect(&mut self, connection_id: ConnectionId) -> Result<(), TransportError> {
        let sender = self
            .command_tx
            .as_ref()
            .ok_or_else(|| TransportError::new(ErrorCode::ChannelNotOpen, "TCP 服务端尚未打开"))?;
        sender
            .try_send(ServerCommand::Disconnect { connection_id })
            .map_err(|error| {
                TransportError::new(
                    ErrorCode::SendQueueFull,
                    format!("TCP 服务端断开队列不可用: {error}"),
                )
            })
    }

    async fn close(&mut self) -> Result<(), TransportError> {
        if let Some(cancel) = self.cancel.take() {
            cancel.cancel();
        }
        self.command_tx = None;
        if let Some(task) = self.task.take() {
            task.await.map_err(|error| {
                TransportError::new(
                    ErrorCode::Internal,
                    format!("等待 TCP 服务端任务失败: {error}"),
                )
            })?;
        }
        Ok(())
    }
}

async fn bind_listener(config: &TcpServerConfig) -> Result<TcpListener, TransportError> {
    TcpListener::bind((config.bind_address.as_str(), config.listen_port))
        .await
        .map_err(|error| {
            let code = if error.kind() == std::io::ErrorKind::AddrInUse {
                ErrorCode::TcpPortInUse
            } else {
                ErrorCode::Internal
            };
            TransportError::new(
                code,
                format!(
                    "监听 {}:{} 失败: {error}",
                    config.bind_address, config.listen_port
                ),
            )
        })
}

async fn run_server(
    listener: TcpListener,
    events: EventSink,
    mut commands: mpsc::Receiver<ServerCommand>,
    cancel: CancellationToken,
    max_connections: Option<usize>,
) {
    let (done_tx, mut done_rx) = mpsc::channel::<ConnectionId>(32);
    let mut active: HashMap<ConnectionId, ActiveConnection> = HashMap::new();
    let mut next_id: ConnectionId = 1;
    events.send(TransportEvent::Opened).await;

    loop {
        tokio::select! {
            accepted = listener.accept() => {
                match accepted {
                    Ok((stream, peer)) => {
                        let at_capacity =
                            max_connections.is_some_and(|max| active.len() >= max);
                        if at_capacity {
                            drop(stream);
                            events.send(TransportEvent::Error {
                                error: TransportError::new(
                                    ErrorCode::ConnectionLimitReached,
                                    format!(
                                        "拒绝 {peer}: 服务端最多允许 {} 台设备连接",
                                        max_connections.unwrap_or_default()
                                    ),
                                ),
                            }).await;
                        } else {
                            let id = next_id;
                            next_id = next_id.wrapping_add(1).max(1);
                            let (writer, writer_rx) = mpsc::channel(TRANSPORT_QUEUE_CAPACITY);
                            active.insert(id, ActiveConnection { writer });
                            events.send(TransportEvent::ConnectionOpened {
                                info: connection_info(id, peer),
                            }).await;
                            spawn_connection(
                                stream,
                                id,
                                peer,
                                writer_rx,
                                events.clone(),
                                cancel.clone(),
                                done_tx.clone(),
                            );
                        }
                    }
                    Err(error) => {
                        events.send(TransportEvent::Error {
                            error: TransportError::new(
                                ErrorCode::Internal,
                                format!("接受 TCP 连接失败: {error}"),
                            ),
                        }).await;
                    }
                }
            }
            command = commands.recv() => {
                match command {
                    Some(ServerCommand::Send { target, payload }) => {
                        dispatch_send(&active, target, payload, &events).await;
                    }
                    Some(ServerCommand::Disconnect { connection_id }) => {
                        dispatch_disconnect(&active, connection_id, &events).await;
                    }
                    None => break,
                }
            }
            Some(done_id) = done_rx.recv() => {
                active.remove(&done_id);
            }
            _ = cancel.cancelled() => break,
        }
    }

    for connection in active.values() {
        let _ = connection.writer.try_send(ConnectionCommand::Disconnect);
    }
    events
        .send(TransportEvent::Closed {
            reason: "TCP 服务端停止".to_string(),
        })
        .await;
}

fn connection_info(id: ConnectionId, peer: SocketAddr) -> ConnectionInfo {
    ConnectionInfo {
        id,
        label: peer.to_string(),
        state: ConnectionState::Connected,
        rx_bytes: 0,
        tx_bytes: 0,
    }
}

fn spawn_connection(
    stream: TcpStream,
    id: ConnectionId,
    peer: SocketAddr,
    commands: mpsc::Receiver<ConnectionCommand>,
    events: EventSink,
    cancel: CancellationToken,
    done: mpsc::Sender<ConnectionId>,
) {
    tokio::spawn(async move {
        connection_loop(stream, id, peer, commands, events, cancel, done).await;
    });
}

/// `Active` and `Broadcast` both target every connected client now that a
/// normal TCP server accepts multiple devices.
async fn dispatch_send(
    active: &HashMap<ConnectionId, ActiveConnection>,
    target: SendTarget,
    payload: Bytes,
    events: &EventSink,
) {
    let connection_ids: Vec<ConnectionId> = match target {
        SendTarget::Broadcast | SendTarget::Active => active.keys().copied().collect(),
        SendTarget::Connection(id) => {
            if active.contains_key(&id) {
                vec![id]
            } else {
                Vec::new()
            }
        }
    };
    if connection_ids.is_empty() {
        let message = match target {
            SendTarget::Connection(id) => format!("连接 {id} 不存在或已断开"),
            _ => "当前没有已连接的客户端".to_string(),
        };
        events
            .send(TransportEvent::Error {
                error: TransportError::new(ErrorCode::ConnectionNotFound, message),
            })
            .await;
        return;
    }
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

async fn dispatch_disconnect(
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

async fn connection_loop(
    stream: TcpStream,
    id: ConnectionId,
    peer: SocketAddr,
    mut commands: mpsc::Receiver<ConnectionCommand>,
    events: EventSink,
    cancel: CancellationToken,
    done: mpsc::Sender<ConnectionId>,
) {
    let (mut reader, mut writer) = stream.into_split();
    let mut buffer = vec![0_u8; MAX_READ_CHUNK_BYTES];
    let mut reason = "客户端断开".to_string();

    loop {
        tokio::select! {
            read = reader.read(&mut buffer) => {
                match read {
                    Ok(0) => break,
                    Ok(count) => {
                        events.send(TransportEvent::Data {
                            connection_id: id,
                            direction: Direction::Rx,
                            bytes: Bytes::copy_from_slice(&buffer[..count]),
                            received_at_ms: now_ms(),
                        }).await;
                    }
                    Err(error) => {
                        events.send(TransportEvent::Error {
                            error: TransportError::new(
                                ErrorCode::Internal,
                                format!("TCP 客户端 {peer} 读取失败: {error}"),
                            ),
                        }).await;
                        reason = "读取失败".to_string();
                        break;
                    }
                }
            }
            command = commands.recv() => {
                match command {
                    Some(ConnectionCommand::Send(payload)) => {
                        if let Err(error) = writer.write_all(&payload).await {
                            events.send(TransportEvent::Error {
                                error: TransportError::new(
                                    ErrorCode::Internal,
                                    format!("TCP 客户端 {peer} 写入失败: {error}"),
                                ),
                            }).await;
                            reason = "写入失败".to_string();
                            break;
                        }
                        let _ = writer.flush().await;
                    }
                    Some(ConnectionCommand::Disconnect) => {
                        reason = "主动断开".to_string();
                        break;
                    }
                    None => break,
                }
            }
            _ = cancel.cancelled() => {
                reason = "服务端关闭".to_string();
                break;
            }
        }
    }

    events
        .send(TransportEvent::ConnectionClosed {
            connection_id: id,
            reason,
        })
        .await;
    let _ = done.send(id).await;
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use bytes::Bytes;
    use tokio::sync::mpsc;
    use tokio::time::timeout;

    use super::TcpServerTransport;
    use crate::transport::config::{
        ReconnectConfig, TcpClientConfig, TcpServerConfig, TransportConfig,
    };
    use crate::transport::tcp_client::TcpClientTransport;
    use crate::transport::{EventSink, SendTarget, TaggedEvent, Transport, TransportEvent};
    use crate::types::ChannelRole;

    const TEST_PORT: u16 = 39123;

    #[tokio::test]
    async fn loopback_server_client_round_trip() {
        let (event_tx, mut event_rx) = mpsc::channel(128);
        let mut server = TcpServerTransport::new();
        server
            .open(
                TransportConfig::TcpServer(TcpServerConfig {
                    bind_address: "127.0.0.1".to_string(),
                    listen_port: TEST_PORT,
                    max_connections: None,
                }),
                EventSink::new(ChannelRole::Primary, event_tx.clone()),
            )
            .await
            .expect("server open");

        let mut client = TcpClientTransport::new();
        client
            .open(
                TransportConfig::TcpClient(TcpClientConfig {
                    remote_host: "127.0.0.1".to_string(),
                    remote_port: TEST_PORT,
                    reconnect: ReconnectConfig {
                        enabled: false,
                        initial_delay_ms: 100,
                        max_delay_ms: 1000,
                    },
                }),
                EventSink::new(ChannelRole::Primary, event_tx),
            )
            .await
            .expect("client open");

        assert!(
            wait_for(&mut event_rx, |event| matches!(
                event,
                TransportEvent::ConnectionOpened { .. }
            ))
            .await,
            "server should accept the client"
        );

        client
            .send(SendTarget::Active, Bytes::from_static(b"ping"))
            .await
            .expect("client send");
        assert!(
            wait_for(&mut event_rx, |event| matches!(
                event,
                TransportEvent::Data { bytes, .. } if bytes.as_ref() == b"ping"
            ))
            .await,
            "server should receive ping"
        );

        server
            .send(SendTarget::Active, Bytes::from_static(b"pong"))
            .await
            .expect("server send");
        assert!(
            wait_for(&mut event_rx, |event| matches!(
                event,
                TransportEvent::Data { bytes, .. } if bytes.as_ref() == b"pong"
            ))
            .await,
            "client should receive pong"
        );

        timeout(Duration::from_secs(2), client.close())
            .await
            .expect("client close timeout")
            .expect("client close");
        timeout(Duration::from_secs(2), server.close())
            .await
            .expect("server close timeout")
            .expect("server close");
    }

    #[tokio::test]
    async fn allows_multiple_clients_broadcast_and_targeted_send() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        let port = TEST_PORT + 1;
        let (event_tx, mut event_rx) = mpsc::channel(128);
        let mut server = TcpServerTransport::new();
        server
            .open(
                TransportConfig::TcpServer(TcpServerConfig {
                    bind_address: "127.0.0.1".to_string(),
                    listen_port: port,
                    max_connections: None,
                }),
                EventSink::new(ChannelRole::Primary, event_tx.clone()),
            )
            .await
            .expect("server open");

        let mut first = TcpClientTransport::new();
        first
            .open(
                TransportConfig::TcpClient(TcpClientConfig {
                    remote_host: "127.0.0.1".to_string(),
                    remote_port: port,
                    reconnect: ReconnectConfig {
                        enabled: false,
                        initial_delay_ms: 100,
                        max_delay_ms: 1000,
                    },
                }),
                EventSink::new(ChannelRole::Primary, event_tx.clone()),
            )
            .await
            .expect("first client open");
        let first_info = wait_for_connection(&mut event_rx).await;

        let mut second = tokio::net::TcpStream::connect(("127.0.0.1", port))
            .await
            .expect("second socket connects");
        let second_info = wait_for_connection(&mut event_rx).await;
        assert_ne!(first_info.id, second_info.id, "connection ids must differ");

        // Broadcast reaches every connected client.
        server
            .send(SendTarget::Broadcast, Bytes::from_static(b"all"))
            .await
            .expect("broadcast send");
        assert!(
            wait_for(&mut event_rx, |event| matches!(
                event,
                TransportEvent::Data { bytes, .. } if bytes.as_ref() == b"all"
            ))
            .await,
            "first client should receive the broadcast payload"
        );
        let mut buffer = [0_u8; 16];
        let count = timeout(Duration::from_secs(2), second.read(&mut buffer))
            .await
            .expect("second client read timeout")
            .expect("second client read");
        assert_eq!(&buffer[..count], b"all");

        // Targeted send only reaches the chosen connection.
        server
            .send(
                SendTarget::Connection(second_info.id),
                Bytes::from_static(b"only-second"),
            )
            .await
            .expect("targeted send");
        let count = timeout(Duration::from_secs(2), second.read(&mut buffer))
            .await
            .expect("second client targeted read timeout")
            .expect("second client targeted read");
        assert_eq!(&buffer[..count], b"only-second");

        server
            .disconnect(first_info.id)
            .await
            .expect("disconnect command queued");
        assert!(
            wait_for(&mut event_rx, |event| matches!(
                event,
                TransportEvent::ConnectionClosed { connection_id, .. }
                    if *connection_id == first_info.id
            ))
            .await,
            "server should report the disconnected connection"
        );

        let _ = first.close().await;
        let _ = second.shutdown().await;
        let _ = server.close().await;
    }

    async fn wait_for_connection(
        receiver: &mut mpsc::Receiver<TaggedEvent>,
    ) -> crate::transport::ConnectionInfo {
        let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
        while tokio::time::Instant::now() < deadline {
            match timeout(Duration::from_millis(200), receiver.recv()).await {
                Ok(Some(event)) => {
                    if let TransportEvent::ConnectionOpened { info } = event.event {
                        return info;
                    }
                }
                Ok(None) => break,
                Err(_) => {}
            }
        }
        panic!("connection opened event not received");
    }

    async fn wait_for(
        receiver: &mut mpsc::Receiver<TaggedEvent>,
        predicate: impl Fn(&TransportEvent) -> bool,
    ) -> bool {
        let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
        while tokio::time::Instant::now() < deadline {
            match timeout(Duration::from_millis(200), receiver.recv()).await {
                Ok(Some(event)) => {
                    if predicate(&event.event) {
                        return true;
                    }
                }
                Ok(None) => return false,
                Err(_) => {}
            }
        }
        false
    }
}
