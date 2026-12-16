//! TCP server supporting multiple simultaneous clients. Forwarding passthrough
//! reuses this transport, optionally with `max_connections = Some(1)`.

use std::collections::HashMap;
use std::net::SocketAddr;

use async_trait::async_trait;
use bytes::Bytes;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

use crate::constants::MAX_READ_CHUNK_BYTES;
use crate::error::{ErrorCode, TransportError};
use crate::types::{now_ms, ConnectionId, Direction};

use super::config::TransportConfig;
use super::server::{
    connection_info, dispatch_disconnect, dispatch_send, shutdown_connections, ActiveConnection,
    ConnectionCommand, ServerCommand, ServerCore,
};
use super::{EventSink, SendTarget, Transport, TransportEvent};

pub struct TcpServerTransport {
    core: ServerCore,
}

impl TcpServerTransport {
    pub fn new() -> Self {
        Self {
            core: ServerCore::new(),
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
        let listener = self
            .core
            .bind(
                &server_config.bind_address,
                server_config.listen_port,
                "监听",
            )
            .await?;
        let (commands, cancel) = self.core.command_channel();
        let max_connections = server_config.max_connections;
        self.core.spawn(run_server(
            listener,
            events,
            commands,
            cancel,
            max_connections,
        ));
        Ok(())
    }

    async fn send(&mut self, target: SendTarget, payload: Bytes) -> Result<(), TransportError> {
        self.core.send(target, payload, "TCP 服务端")
    }

    async fn disconnect(&mut self, connection_id: ConnectionId) -> Result<(), TransportError> {
        self.core.disconnect(connection_id, "TCP 服务端")
    }

    async fn close(&mut self) -> Result<(), TransportError> {
        self.core.close("TCP 服务端").await
    }
}

async fn run_server(
    listener: tokio::net::TcpListener,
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
                            let (connection, writer_rx) = ActiveConnection::new();
                            active.insert(id, connection);
                            events.send(TransportEvent::ConnectionOpened {
                                info: connection_info(id, peer.to_string()),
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
                        dispatch_send(
                            &active,
                            target,
                            payload,
                            &events,
                            "当前没有已连接的客户端",
                        )
                        .await;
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

    shutdown_connections(&active);
    events
        .send(TransportEvent::Closed {
            reason: "TCP 服务端停止".to_string(),
        })
        .await;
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
    use crate::transport::test_support::{wait_for, wait_for_connection};
    use crate::transport::{EventSink, SendTarget, Transport, TransportEvent};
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
    async fn client_reports_reconnecting_until_stopped() {
        let port = TEST_PORT + 2;
        // Keep server and client events apart so the server's own Closed event
        // cannot be mistaken for a terminal client event.
        let (server_tx, _server_rx) = mpsc::channel(128);
        let (client_tx, mut client_rx) = mpsc::channel(128);
        let mut server = TcpServerTransport::new();
        server
            .open(
                TransportConfig::TcpServer(TcpServerConfig {
                    bind_address: "127.0.0.1".to_string(),
                    listen_port: port,
                    max_connections: None,
                }),
                EventSink::new(ChannelRole::Primary, server_tx),
            )
            .await
            .expect("server open");

        let mut client = TcpClientTransport::new();
        client
            .open(
                TransportConfig::TcpClient(TcpClientConfig {
                    remote_host: "127.0.0.1".to_string(),
                    remote_port: port,
                    reconnect: ReconnectConfig {
                        enabled: true,
                        initial_delay_ms: 100,
                        max_delay_ms: 200,
                    },
                }),
                EventSink::new(ChannelRole::Primary, client_tx),
            )
            .await
            .expect("client open");
        assert!(
            wait_for(&mut client_rx, |event| matches!(
                event,
                TransportEvent::Opened
            ))
            .await,
            "client should connect to the server"
        );

        server.close().await.expect("server close");
        assert!(
            wait_for(&mut client_rx, |event| matches!(
                event,
                TransportEvent::Reconnecting { .. }
            ))
            .await,
            "a reconnect-enabled client should report reconnecting after a drop"
        );

        // While the retry loop is alive, the channel must not look terminal.
        let deadline = tokio::time::Instant::now() + Duration::from_millis(350);
        while tokio::time::Instant::now() < deadline {
            match timeout(Duration::from_millis(100), client_rx.recv()).await {
                Ok(Some(tagged)) => {
                    assert!(
                        !matches!(tagged.event, TransportEvent::Closed { .. }),
                        "reconnecting client must not report Closed before it is stopped"
                    );
                }
                Ok(None) => break,
                Err(_) => {}
            }
        }

        timeout(Duration::from_secs(2), client.close())
            .await
            .expect("client close timeout")
            .expect("client close");
        assert!(
            wait_for(&mut client_rx, |event| matches!(
                event,
                TransportEvent::Closed { .. }
            ))
            .await,
            "stopping the client should close the channel"
        );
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
}
