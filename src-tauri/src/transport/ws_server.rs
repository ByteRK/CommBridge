//! WebSocket server with exactly one active client. A second client is
//! rejected; the active session is never silently replaced.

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

use crate::constants::{MAX_READ_CHUNK_BYTES, TRANSPORT_QUEUE_CAPACITY, WS_CONNECT_TIMEOUT_MS};
use crate::error::{ErrorCode, TransportError};
use crate::types::{now_ms, ConnectionId, ConnectionState, Direction};

use super::config::{TransportConfig, WsServerConfig};
use super::{ConnectionInfo, EventSink, SendTarget, Transport, TransportEvent};

type ServerWsStream = WebSocketStream<TcpStream>;

enum ServerCommand {
    Send { target: SendTarget, payload: Bytes },
    Disconnect { connection_id: ConnectionId },
}

enum ConnectionCommand {
    Send(Bytes),
    Disconnect,
}

struct ActiveConnection {
    id: ConnectionId,
    writer: mpsc::Sender<ConnectionCommand>,
}

pub struct WsServerTransport {
    command_tx: Option<mpsc::Sender<ServerCommand>>,
    cancel: Option<CancellationToken>,
    task: Option<tokio::task::JoinHandle<()>>,
}

impl WsServerTransport {
    pub fn new() -> Self {
        Self {
            command_tx: None,
            cancel: None,
            task: None,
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
        let listener = bind_listener(&server_config).await?;
        let (command_tx, command_rx) = mpsc::channel(TRANSPORT_QUEUE_CAPACITY);
        let cancel = CancellationToken::new();
        let task_cancel = cancel.clone();
        let task = tokio::spawn(run_server(
            listener,
            server_config,
            events,
            command_rx,
            task_cancel,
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
            .ok_or_else(|| TransportError::new(ErrorCode::ChannelNotOpen, "WebSocket 服务端尚未打开"))?;
        sender
            .try_send(ServerCommand::Send { target, payload })
            .map_err(|error| {
                TransportError::new(
                    ErrorCode::SendQueueFull,
                    format!("WebSocket 服务端发送队列不可用: {error}"),
                )
            })
    }

    async fn disconnect(&mut self, connection_id: ConnectionId) -> Result<(), TransportError> {
        let sender = self
            .command_tx
            .as_ref()
            .ok_or_else(|| TransportError::new(ErrorCode::ChannelNotOpen, "WebSocket 服务端尚未打开"))?;
        sender
            .try_send(ServerCommand::Disconnect { connection_id })
            .map_err(|error| {
                TransportError::new(
                    ErrorCode::SendQueueFull,
                    format!("WebSocket 服务端断开队列不可用: {error}"),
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
                    format!("等待 WebSocket 服务端任务失败: {error}"),
                )
            })?;
        }
        Ok(())
    }
}

async fn bind_listener(config: &WsServerConfig) -> Result<TcpListener, TransportError> {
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
                    "WebSocket 监听 {}:{} 失败: {error}",
                    config.bind_address, config.listen_port
                ),
            )
        })
}

async fn run_server(
    listener: TcpListener,
    config: WsServerConfig,
    events: EventSink,
    mut commands: mpsc::Receiver<ServerCommand>,
    cancel: CancellationToken,
) {
    let (done_tx, mut done_rx) = mpsc::channel::<ConnectionId>(8);
    let mut active: Option<ActiveConnection> = None;
    let mut next_id: ConnectionId = 1;
    events.send(TransportEvent::Opened).await;

    loop {
        tokio::select! {
            accepted = listener.accept() => {
                match accepted {
                    Ok((stream, peer)) => {
                        if active.is_some() {
                            drop(stream);
                            events.send(TransportEvent::Error {
                                error: TransportError::new(
                                    ErrorCode::TcpPortInUse,
                                    format!("拒绝 {peer}: 服务端只允许一台设备连接"),
                                ),
                            }).await;
                        } else {
                            match handshake(stream, &config).await {
                                Ok(ws) => {
                                    let id = next_id;
                                    next_id = next_id.wrapping_add(1).max(1);
                                    let (writer, writer_rx) = mpsc::channel(TRANSPORT_QUEUE_CAPACITY);
                                    active = Some(ActiveConnection { id, writer });
                                    events.send(TransportEvent::ConnectionOpened {
                                        info: connection_info(id, peer),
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
                        dispatch_send(&mut active, target, payload, &events).await;
                    }
                    Some(ServerCommand::Disconnect { connection_id }) => {
                        dispatch_disconnect(&mut active, connection_id, &events).await;
                    }
                    None => break,
                }
            }
            Some(done_id) = done_rx.recv() => {
                if active.as_ref().map(|connection| connection.id) == Some(done_id) {
                    active = None;
                }
            }
            _ = cancel.cancelled() => break,
        }
    }

    if let Some(connection) = active.take() {
        let _ = connection.writer.try_send(ConnectionCommand::Disconnect);
    }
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
    let callback = move |_request: &Request, mut response: Response| -> Result<Response, ErrorResponse> {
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

fn connection_info(id: ConnectionId, peer: SocketAddr) -> ConnectionInfo {
    ConnectionInfo {
        id,
        label: format!("ws://{peer}"),
        state: ConnectionState::Connected,
        rx_bytes: 0,
        tx_bytes: 0,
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

async fn dispatch_send(
    active: &mut Option<ActiveConnection>,
    target: SendTarget,
    payload: Bytes,
    events: &EventSink,
) {
    let connection = match target {
        SendTarget::Broadcast | SendTarget::Active => active.as_ref(),
        SendTarget::Connection(id) => active.as_ref().filter(|connection| connection.id == id),
    };
    let Some(connection) = connection else {
        let message = match target {
            SendTarget::Connection(id) => format!("连接 {id} 不存在或已断开"),
            _ => "当前没有已连接的 WebSocket 客户端".to_string(),
        };
        events
            .send(TransportEvent::Error {
                error: TransportError::new(ErrorCode::ConnectionNotFound, message),
            })
            .await;
        return;
    };
    if let Err(error) = connection.writer.try_send(ConnectionCommand::Send(payload)) {
        events
            .send(TransportEvent::Error {
                error: TransportError::new(
                    ErrorCode::SendQueueFull,
                    format!("WebSocket 客户端发送队列不可用: {error}"),
                ),
            })
            .await;
    }
}

async fn dispatch_disconnect(
    active: &mut Option<ActiveConnection>,
    connection_id: ConnectionId,
    events: &EventSink,
) {
    let Some(connection) = active
        .as_ref()
        .filter(|connection| connection.id == connection_id)
    else {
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
                        emit_data(&events, id, &mut buffer).await;
                    }
                    Some(Ok(Message::Text(text))) => {
                        buffer.clear();
                        buffer.extend_from_slice(text.as_bytes());
                        emit_data(&events, id, &mut buffer).await;
                    }
                    Some(Ok(Message::Ping(payload))) => {
                        let _ = sink.send(Message::Pong(payload)).await;
                    }
                    Some(Ok(Message::Pong(_))) => {}
                    Some(Ok(Message::Close(_))) => break,
                    Some(Ok(_)) => {}
                    Some(Err(error)) => {
                        emit_error(&events, id, format!("WebSocket 客户端 {peer} 读取失败: {error}")).await;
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
                            emit_error(&events, id, format!("WebSocket 客户端 {peer} 写入失败: {error}")).await;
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

async fn emit_data(events: &EventSink, id: ConnectionId, buffer: &mut Vec<u8>) {
    if buffer.is_empty() {
        return;
    }
    events
        .send(TransportEvent::Data {
            connection_id: id,
            direction: Direction::Rx,
            bytes: Bytes::from(std::mem::take(buffer)),
            received_at_ms: now_ms(),
        })
        .await;
}

async fn emit_error(events: &EventSink, id: ConnectionId, message: String) {
    let _ = id;
    events
        .send(TransportEvent::Error {
            error: TransportError::new(ErrorCode::Internal, message),
        })
        .await;
}
