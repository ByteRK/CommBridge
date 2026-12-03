//! WebSocket server with exactly one active client. A second client is
//! rejected; the active session is never silently replaced.

use std::collections::HashMap;
use std::net::SocketAddr;
use std::time::Duration;

use async_trait::async_trait;
use bytes::Bytes;
use futures_util::{SinkExt, StreamExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::handshake::server::{ErrorResponse, Request, Response};
use tokio_tungstenite::tungstenite::http::HeaderValue;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::{accept_hdr_async, WebSocketStream};
use tokio_util::sync::CancellationToken;

use crate::constants::{MAX_READ_CHUNK_BYTES, WS_CONNECT_TIMEOUT_MS};
use crate::error::{ErrorCode, TransportError};
use crate::types::ConnectionId;

use super::config::{TransportConfig, WsServerConfig};
use super::server::{
    connection_info, dispatch_disconnect, dispatch_send, shutdown_connections, ActiveConnection,
    ConnectionCommand, ServerCommand, ServerCore,
};
use super::{
    emit_stream_data, emit_transport_error, EventSink, SendTarget, Transport, TransportEvent,
};

type ServerWsStream = WebSocketStream<TcpStream>;

/// Requirement: a WebSocket server accepts a single device at a time.
const MAX_CONNECTIONS: usize = 1;

pub struct WsServerTransport {
    core: ServerCore,
}

impl WsServerTransport {
    pub fn new() -> Self {
        Self {
            core: ServerCore::new(),
        }
    }
}

#[async_trait]
impl Transport for WsServerTransport {
    async fn open(
        &mut self,
        config: TransportConfig,
        events: EventSink,
    ) -> Result<(), TransportError> {
        let TransportConfig::WsServer(server_config) = config else {
            return Err(TransportError::new(
                ErrorCode::InvalidConfig,
                "WebSocket 服务端传输收到非服务端配置",
            ));
        };
        let listener = self
            .core
            .bind(
                &server_config.bind_address,
                server_config.listen_port,
                "WebSocket 监听",
            )
            .await?;
        let (commands, cancel) = self.core.command_channel();
        self.core.spawn(run_server(
            listener,
            server_config,
            events,
            commands,
            cancel,
        ));
        Ok(())
    }

    async fn send(&mut self, target: SendTarget, payload: Bytes) -> Result<(), TransportError> {
        self.core.send(target, payload, "WebSocket 服务端")
    }

    async fn disconnect(&mut self, connection_id: ConnectionId) -> Result<(), TransportError> {
        self.core.disconnect(connection_id, "WebSocket 服务端")
    }

    async fn close(&mut self) -> Result<(), TransportError> {
        self.core.close("WebSocket 服务端").await
    }
}

async fn run_server(
    listener: TcpListener,
    config: WsServerConfig,
    events: EventSink,
    mut commands: mpsc::Receiver<ServerCommand>,
    cancel: CancellationToken,
) {
    let (done_tx, mut done_rx) = mpsc::channel::<ConnectionId>(8);
    let mut active: HashMap<ConnectionId, ActiveConnection> = HashMap::new();
    let mut next_id: ConnectionId = 1;
    events.send(TransportEvent::Opened).await;

    loop {
        tokio::select! {
            accepted = listener.accept() => {
                match accepted {
                    Ok((stream, peer)) => {
                        if active.len() >= MAX_CONNECTIONS {
                            drop(stream);
                            events.send(TransportEvent::Error {
                                error: TransportError::new(
                                    ErrorCode::ConnectionLimitReached,
                                    format!("拒绝 {peer}: 服务端只允许一台设备连接"),
                                ),
                            }).await;
                        } else {
                            match handshake(stream, &config).await {
                                Ok(ws) => {
                                    let id = next_id;
                                    next_id = next_id.wrapping_add(1).max(1);
                                    let (connection, writer_rx) = ActiveConnection::new();
                                    active.insert(id, connection);
                                    events.send(TransportEvent::ConnectionOpened {
                                        info: connection_info(id, format!("ws://{peer}")),
                                    }).await;
                                    spawn_connection(
                                        ws,
                                        id,
                                        peer,
                                        writer_rx,
                                        events.clone(),
                                        cancel.clone(),
                                        done_tx.clone(),
                                    );
                                }
                                Err(error) => {
                                    events.send(TransportEvent::Error { error }).await;
                                }
                            }
                        }
                    }
                    Err(error) => {
                        events.send(TransportEvent::Error {
                            error: TransportError::new(
                                ErrorCode::Internal,
                                format!("接受 WebSocket 连接失败: {error}"),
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
                            "当前没有已连接的 WebSocket 客户端",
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
            reason: "WebSocket 服务端停止".to_string(),
        })
        .await;
}

async fn handshake(
    stream: TcpStream,
    config: &WsServerConfig,
) -> Result<ServerWsStream, TransportError> {
    let subprotocol = config
        .subprotocol
        .clone()
        .filter(|value| !value.trim().is_empty());
    let callback =
        move |_request: &Request, mut response: Response| -> Result<Response, ErrorResponse> {
            if let Some(protocol) = subprotocol.as_deref() {
                if let Ok(value) = HeaderValue::from_str(protocol) {
                    response
                        .headers_mut()
                        .insert("Sec-WebSocket-Protocol", value);
                }
            }
            Ok(response)
        };
    match tokio::time::timeout(
        Duration::from_millis(WS_CONNECT_TIMEOUT_MS),
        accept_hdr_async(stream, callback),
    )
    .await
    {
        Ok(Ok(ws)) => Ok(ws),
        Ok(Err(error)) => Err(TransportError::new(
            ErrorCode::WebSocketHandshakeFailed,
            format!("WebSocket 握手失败: {error}"),
        )),
        Err(_) => Err(TransportError::new(
            ErrorCode::WebSocketHandshakeFailed,
            "WebSocket 握手超时".to_string(),
        )),
    }
}

fn spawn_connection(
    ws: ServerWsStream,
    id: ConnectionId,
    peer: SocketAddr,
    commands: mpsc::Receiver<ConnectionCommand>,
    events: EventSink,
    cancel: CancellationToken,
    done: mpsc::Sender<ConnectionId>,
) {
    tokio::spawn(async move {
        connection_loop(ws, id, peer, commands, events, cancel, done).await;
    });
}

async fn connection_loop(
    ws: ServerWsStream,
    id: ConnectionId,
    peer: SocketAddr,
    mut commands: mpsc::Receiver<ConnectionCommand>,
    events: EventSink,
    cancel: CancellationToken,
    done: mpsc::Sender<ConnectionId>,
) {
    let (mut sink, mut source) = ws.split();
    let mut reason = "客户端断开".to_string();
    let mut buffer: Vec<u8> = Vec::with_capacity(MAX_READ_CHUNK_BYTES);

    loop {
        tokio::select! {
            message = source.next() => {
                match message {
                    Some(Ok(Message::Binary(bytes))) => {
                        buffer.clear();
                        buffer.extend_from_slice(&bytes);
                        emit_stream_data(&events, id, &mut buffer).await;
                    }
                    Some(Ok(Message::Text(text))) => {
                        buffer.clear();
                        buffer.extend_from_slice(text.as_bytes());
                        emit_stream_data(&events, id, &mut buffer).await;
                    }
                    Some(Ok(Message::Ping(payload))) => {
                        let _ = sink.send(Message::Pong(payload)).await;
                    }
                    Some(Ok(Message::Pong(_))) => {}
                    Some(Ok(Message::Close(_))) => break,
                    Some(Ok(_)) => {}
                    Some(Err(error)) => {
                        emit_transport_error(
                            &events,
                            format!("WebSocket 客户端 {peer} 读取失败: {error}"),
                        )
                        .await;
                        reason = "读取失败".to_string();
                        break;
                    }
                    None => break,
                }
            }
            command = commands.recv() => {
                match command {
                    Some(ConnectionCommand::Send(payload)) => {
                        if let Err(error) = sink.send(Message::Binary(payload.to_vec())).await {
                            emit_transport_error(
                                &events,
                                format!("WebSocket 客户端 {peer} 写入失败: {error}"),
                            )
                            .await;
                            reason = "写入失败".to_string();
                            break;
                        }
                    }
                    Some(ConnectionCommand::Disconnect) => {
                        reason = "主动断开".to_string();
                        let _ = sink.send(Message::Close(None)).await;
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
