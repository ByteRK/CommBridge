//! WebSocket client transport with optional subprotocol, heartbeat and
//! exponential-backoff reconnect.

use std::time::Duration;

use async_trait::async_trait;
use bytes::Bytes;
use futures_util::{SinkExt, StreamExt};
use tokio::net::TcpStream;
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::HeaderValue;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::{connect_async, MaybeTlsStream, WebSocketStream};
use tokio_util::sync::CancellationToken;

use crate::constants::{
    MAX_READ_CHUNK_BYTES, TRANSPORT_QUEUE_CAPACITY, WS_CONNECT_TIMEOUT_MS,
    WS_DEFAULT_PING_INTERVAL_MS, WS_DEFAULT_PONG_TIMEOUT_MS,
};
use crate::error::{ErrorCode, TransportError};

use super::config::{TransportConfig, WsClientConfig};
use super::reconnect::{session_was_stable, sleep_or_cancel, Backoff};
use super::{
    emit_stream_data, emit_transport_error, EventSink, SendTarget, Transport, TransportEvent,
};

type WsStream = WebSocketStream<MaybeTlsStream<TcpStream>>;

enum ClientCommand {
    Send(Bytes),
}

pub struct WsClientTransport {
    command_tx: Option<mpsc::Sender<ClientCommand>>,
    cancel: Option<CancellationToken>,
    task: Option<tokio::task::JoinHandle<()>>,
}

impl WsClientTransport {
    pub fn new() -> Self {
        Self {
            command_tx: None,
            cancel: None,
            task: None,
        }
    }
}

#[async_trait]
impl Transport for WsClientTransport {
    async fn open(
        &mut self,
        config: TransportConfig,
        events: EventSink,
    ) -> Result<(), TransportError> {
        let TransportConfig::WsClient(client_config) = config else {
            return Err(TransportError::new(
                ErrorCode::InvalidConfig,
                "WebSocket 客户端传输收到非客户端配置",
            ));
        };
        let (command_tx, command_rx) = mpsc::channel(TRANSPORT_QUEUE_CAPACITY);
        let cancel = CancellationToken::new();
        let task_cancel = cancel.clone();
        let task = tokio::spawn(run_client(client_config, events, command_rx, task_cancel));
        self.command_tx = Some(command_tx);
        self.cancel = Some(cancel);
        self.task = Some(task);
        Ok(())
    }

    async fn send(&mut self, target: SendTarget, payload: Bytes) -> Result<(), TransportError> {
        if target != SendTarget::Active {
            return Err(TransportError::new(
                ErrorCode::UnsupportedOperation,
                "WebSocket 客户端只支持发送到当前连接",
            ));
        }
        let sender = self
            .command_tx
            .as_ref()
            .ok_or_else(|| TransportError::new(ErrorCode::ChannelNotOpen, "WebSocket 尚未打开"))?;
        sender
            .try_send(ClientCommand::Send(payload))
            .map_err(|error| {
                TransportError::new(
                    ErrorCode::SendQueueFull,
                    format!("WebSocket 发送队列不可用: {error}"),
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
                    format!("等待 WebSocket 任务失败: {error}"),
                )
            })?;
        }
        Ok(())
    }
}

async fn run_client(
    config: WsClientConfig,
    events: EventSink,
    mut commands: mpsc::Receiver<ClientCommand>,
    cancel: CancellationToken,
) {
    let mut backoff = Backoff::new(&config.reconnect);

    // Only a terminal stop reports `Closed`; while reconnect is enabled every
    // drop/failed attempt reports `Reconnecting` so the UI keeps the channel
    // open instead of unlocking its configuration.
    let stop_reason = loop {
        if cancel.is_cancelled() {
            break "WebSocket 客户端停止".to_string();
        }
        let request = match build_request(&config) {
            Ok(request) => request,
            Err(error) => {
                events.send(TransportEvent::Error { error }).await;
                break "WebSocket 配置错误".to_string();
            }
        };
        let connect = tokio::time::timeout(
            Duration::from_millis(WS_CONNECT_TIMEOUT_MS),
            connect_async(request),
        )
        .await;

        let reason = match connect {
            Ok(Ok((stream, _response))) => {
                events.send(TransportEvent::Opened).await;
                let connected_at = std::time::Instant::now();
                run_connected(stream, &config, &events, &mut commands, &cancel).await;
                if session_was_stable(connected_at.elapsed()) {
                    backoff.reset();
                }
                if cancel.is_cancelled() {
                    break "WebSocket 客户端停止".to_string();
                }
                "WebSocket 连接断开".to_string()
            }
            Ok(Err(error)) => format!("WebSocket 握手失败 {}: {error}", config.url),
            Err(_) => format!("WebSocket 连接 {} 超时", config.url),
        };

        if !config.reconnect.enabled || cancel.is_cancelled() {
            break reason;
        }
        events.send(TransportEvent::Reconnecting { reason }).await;
        if !sleep_or_cancel(backoff.take_delay_ms(), &cancel).await {
            break "WebSocket 客户端停止".to_string();
        }
    };

    events
        .send(TransportEvent::Closed {
            reason: stop_reason,
        })
        .await;
}

fn build_request(
    config: &WsClientConfig,
) -> Result<tokio_tungstenite::tungstenite::handshake::client::Request, TransportError> {
    let mut request = config.url.as_str().into_client_request().map_err(|error| {
        TransportError::new(
            ErrorCode::InvalidConfig,
            format!("WebSocket URL 非法 {}: {error}", config.url),
        )
    })?;
    if let Some(subprotocol) = config
        .subprotocol
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        let value = HeaderValue::from_str(subprotocol).map_err(|error| {
            TransportError::new(
                ErrorCode::InvalidConfig,
                format!("WebSocket 子协议非法 {subprotocol}: {error}"),
            )
        })?;
        request
            .headers_mut()
            .insert("Sec-WebSocket-Protocol", value);
    }
    Ok(request)
}

async fn run_connected(
    stream: WsStream,
    config: &WsClientConfig,
    events: &EventSink,
    commands: &mut mpsc::Receiver<ClientCommand>,
    cancel: &CancellationToken,
) {
    let (mut sink, mut source) = stream.split();
    let ping_interval_ms = if config.ping_interval_ms == 0 {
        WS_DEFAULT_PING_INTERVAL_MS
    } else {
        config.ping_interval_ms
    };
    let pong_timeout_ms = if config.pong_timeout_ms == 0 {
        WS_DEFAULT_PONG_TIMEOUT_MS
    } else {
        config.pong_timeout_ms
    };
    let mut ping_timer = tokio::time::interval(Duration::from_millis(ping_interval_ms));
    ping_timer.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    ping_timer.tick().await;
    let mut awaiting_pong_since: Option<std::time::Instant> = None;
    let mut buffer: Vec<u8> = Vec::with_capacity(MAX_READ_CHUNK_BYTES);

    loop {
        tokio::select! {
            message = source.next() => {
                match message {
                    Some(Ok(Message::Binary(bytes))) => {
                        buffer.clear();
                        buffer.extend_from_slice(&bytes);
                        emit_stream_data(events, 0, &mut buffer).await;
                    }
                    Some(Ok(Message::Text(text))) => {
                        buffer.clear();
                        buffer.extend_from_slice(text.as_bytes());
                        emit_stream_data(events, 0, &mut buffer).await;
                    }
                    Some(Ok(Message::Ping(payload))) => {
                        if let Err(error) = sink.send(Message::Pong(payload)).await {
                            emit_transport_error(events, format!("WebSocket 回 Pong 失败: {error}")).await;
                            break;
                        }
                    }
                    Some(Ok(Message::Pong(_))) => awaiting_pong_since = None,
                    Some(Ok(Message::Close(_))) => break,
                    Some(Ok(_)) => {}
                    Some(Err(error)) => {
                        emit_transport_error(events, format!("WebSocket 读取失败: {error}")).await;
                        break;
                    }
                    None => break,
                }
            }
            command = commands.recv() => {
                match command {
                    Some(ClientCommand::Send(payload)) => {
                        if let Err(error) = sink.send(Message::Binary(payload.to_vec())).await {
                            emit_transport_error(events, format!("WebSocket 发送失败: {error}")).await;
                            break;
                        }
                    }
                    None => break,
                }
            }
            _ = ping_tick(&mut ping_timer) => {
                if let Some(since) = awaiting_pong_since {
                    if since.elapsed() >= Duration::from_millis(pong_timeout_ms) {
                        emit_transport_error(events, "WebSocket 心跳超时，未收到 Pong".to_string()).await;
                        break;
                    }
                } else {
                    if let Err(error) = sink.send(Message::Ping(Vec::new())).await {
                        emit_transport_error(events, format!("WebSocket 发送 Ping 失败: {error}")).await;
                        break;
                    }
                    awaiting_pong_since = Some(std::time::Instant::now());
                }
            }
            _ = cancel.cancelled() => break,
        }
    }
}

async fn ping_tick(timer: &mut tokio::time::Interval) {
    timer.tick().await;
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use bytes::Bytes;
    use tokio::sync::mpsc;
    use tokio::time::timeout;

    use super::WsClientTransport;
    use crate::transport::config::{
        ReconnectConfig, TransportConfig, WsClientConfig, WsServerConfig,
    };
    use crate::transport::test_support::{wait_for, wait_for_connection};
    use crate::transport::ws_server::WsServerTransport;
    use crate::transport::{EventSink, SendTarget, Transport, TransportEvent};
    use crate::types::ChannelRole;

    const TEST_PORT: u16 = 39221;

    #[tokio::test]
    async fn ws_server_client_round_trip() {
        let (event_tx, mut event_rx) = mpsc::channel(128);
        let mut server = WsServerTransport::new();
        server
            .open(
                TransportConfig::WsServer(WsServerConfig {
                    bind_address: "127.0.0.1".to_string(),
                    listen_port: TEST_PORT,
                    subprotocol: Some("commbridge.test".to_string()),
                }),
                EventSink::new(ChannelRole::Primary, event_tx.clone()),
            )
            .await
            .expect("server open");

        let mut client = WsClientTransport::new();
        client
            .open(
                TransportConfig::WsClient(WsClientConfig {
                    url: format!("ws://127.0.0.1:{TEST_PORT}/debug"),
                    subprotocol: Some("commbridge.test".to_string()),
                    ping_interval_ms: 0,
                    pong_timeout_ms: 0,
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
            "server should accept the websocket client"
        );

        client
            .send(SendTarget::Active, Bytes::from_static(b"ws-ping"))
            .await
            .expect("client send");
        assert!(
            wait_for(&mut event_rx, |event| matches!(
                event,
                TransportEvent::Data { bytes, .. } if bytes.as_ref() == b"ws-ping"
            ))
            .await,
            "server should receive ws-ping"
        );

        server
            .send(SendTarget::Active, Bytes::from_static(b"ws-pong"))
            .await
            .expect("server send");
        assert!(
            wait_for(&mut event_rx, |event| matches!(
                event,
                TransportEvent::Data { bytes, .. } if bytes.as_ref() == b"ws-pong"
            ))
            .await,
            "client should receive ws-pong"
        );

        timeout(Duration::from_secs(3), client.close())
            .await
            .expect("client close timeout")
            .expect("client close");
        timeout(Duration::from_secs(3), server.close())
            .await
            .expect("server close timeout")
            .expect("server close");
    }

    #[tokio::test]
    async fn ws_client_reports_reconnecting_until_stopped() {
        let port = TEST_PORT + 2;
        // Keep server and client events apart so the server's own Closed event
        // cannot be mistaken for a terminal client event.
        let (server_tx, _server_rx) = mpsc::channel(128);
        let (client_tx, mut client_rx) = mpsc::channel(128);
        let mut server = WsServerTransport::new();
        server
            .open(
                TransportConfig::WsServer(WsServerConfig {
                    bind_address: "127.0.0.1".to_string(),
                    listen_port: port,
                    subprotocol: None,
                }),
                EventSink::new(ChannelRole::Primary, server_tx),
            )
            .await
            .expect("server open");

        let mut client = WsClientTransport::new();
        client
            .open(
                TransportConfig::WsClient(WsClientConfig {
                    url: format!("ws://127.0.0.1:{port}/debug"),
                    subprotocol: None,
                    ping_interval_ms: 0,
                    pong_timeout_ms: 0,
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
            "websocket client should connect to the server"
        );

        server.close().await.expect("server close");
        assert!(
            wait_for(&mut client_rx, |event| matches!(
                event,
                TransportEvent::Reconnecting { .. }
            ))
            .await,
            "a reconnect-enabled websocket client should report reconnecting after a drop"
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

        timeout(Duration::from_secs(3), client.close())
            .await
            .expect("client close timeout")
            .expect("client close");
        assert!(
            wait_for(&mut client_rx, |event| matches!(
                event,
                TransportEvent::Closed { .. }
            ))
            .await,
            "stopping the websocket client should close the channel"
        );
    }

    #[tokio::test]
    async fn ws_server_rejects_second_client_and_disconnects() {
        let port = TEST_PORT + 1;
        let (event_tx, mut event_rx) = mpsc::channel(128);
        let mut server = WsServerTransport::new();
        server
            .open(
                TransportConfig::WsServer(WsServerConfig {
                    bind_address: "127.0.0.1".to_string(),
                    listen_port: port,
                    subprotocol: None,
                }),
                EventSink::new(ChannelRole::Primary, event_tx.clone()),
            )
            .await
            .expect("server open");

        let mut first = WsClientTransport::new();
        first
            .open(
                ws_config(port),
                EventSink::new(ChannelRole::Primary, event_tx.clone()),
            )
            .await
            .expect("first client open");
        let info = wait_for_connection(&mut event_rx).await;

        let mut second = WsClientTransport::new();
        second
            .open(
                ws_config(port),
                EventSink::new(ChannelRole::Primary, event_tx),
            )
            .await
            .expect("second client transport starts");
        assert!(
            wait_for(&mut event_rx, |event| matches!(
                event,
                TransportEvent::Error { error }
                    if error.message.contains("只允许一台设备连接")
            ))
            .await,
            "server should reject the second websocket client"
        );

        server
            .disconnect(info.id)
            .await
            .expect("disconnect command queued");
        assert!(
            wait_for(&mut event_rx, |event| matches!(
                event,
                TransportEvent::ConnectionClosed { connection_id, .. } if *connection_id == info.id
            ))
            .await,
            "server should report the active websocket connection closed"
        );

        let _ = second.close().await;
        let _ = first.close().await;
        let _ = server.close().await;
    }

    fn ws_config(port: u16) -> TransportConfig {
        TransportConfig::WsClient(WsClientConfig {
            url: format!("ws://127.0.0.1:{port}/debug"),
            subprotocol: None,
            ping_interval_ms: 0,
            pong_timeout_ms: 0,
            reconnect: ReconnectConfig {
                enabled: false,
                initial_delay_ms: 100,
                max_delay_ms: 1000,
            },
        })
    }
}
