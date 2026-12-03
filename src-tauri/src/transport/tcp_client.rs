//! TCP client transport with optional exponential-backoff reconnect.

use std::time::Duration;

use async_trait::async_trait;
use bytes::Bytes;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

use crate::constants::{MAX_READ_CHUNK_BYTES, TCP_CONNECT_TIMEOUT_MS, TRANSPORT_QUEUE_CAPACITY};
use crate::error::{ErrorCode, TransportError};
use crate::types::{now_ms, Direction};

use super::config::{TcpClientConfig, TransportConfig};
use super::reconnect::{session_was_stable, sleep_or_cancel, Backoff};
use super::{EventSink, SendTarget, Transport, TransportEvent};

enum ClientCommand {
    Send(Bytes),
}

pub struct TcpClientTransport {
    command_tx: Option<mpsc::Sender<ClientCommand>>,
    cancel: Option<CancellationToken>,
    task: Option<tokio::task::JoinHandle<()>>,
}

impl TcpClientTransport {
    pub fn new() -> Self {
        Self {
            command_tx: None,
            cancel: None,
            task: None,
        }
    }
}

#[async_trait]
impl Transport for TcpClientTransport {
    async fn open(
        &mut self,
        config: TransportConfig,
        events: EventSink,
    ) -> Result<(), TransportError> {
        let TransportConfig::TcpClient(client_config) = config else {
            return Err(TransportError::new(
                ErrorCode::InvalidConfig,
                "TCP 客户端传输收到非客户端配置",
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

    async fn send(&mut self, _target: SendTarget, payload: Bytes) -> Result<(), TransportError> {
        let sender = self
            .command_tx
            .as_ref()
            .ok_or_else(|| TransportError::new(ErrorCode::ChannelNotOpen, "TCP 客户端尚未打开"))?;
        sender
            .try_send(ClientCommand::Send(payload))
            .map_err(|error| {
                TransportError::new(
                    ErrorCode::SendQueueFull,
                    format!("TCP 发送队列不可用: {error}"),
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
                TransportError::new(ErrorCode::Internal, format!("等待 TCP 任务失败: {error}"))
            })?;
        }
        Ok(())
    }
}

async fn run_client(
    config: TcpClientConfig,
    events: EventSink,
    mut commands: mpsc::Receiver<ClientCommand>,
    cancel: CancellationToken,
) {
    let mut backoff = Backoff::new(&config.reconnect);
    let address = format!("{}:{}", config.remote_host, config.remote_port);

    loop {
        if cancel.is_cancelled() {
            break;
        }
        let connect = tokio::time::timeout(
            Duration::from_millis(TCP_CONNECT_TIMEOUT_MS),
            TcpStream::connect(&address),
        )
        .await;

        match connect {
            Ok(Ok(stream)) => {
                events.send(TransportEvent::Opened).await;
                let connected_at = std::time::Instant::now();
                run_connected(stream, &events, &mut commands, &cancel).await;
                if session_was_stable(connected_at.elapsed()) {
                    backoff.reset();
                }
                events
                    .send(TransportEvent::Closed {
                        reason: "TCP 连接断开".to_string(),
                    })
                    .await;
            }
            Ok(Err(error)) => {
                events
                    .send(TransportEvent::Error {
                        error: TransportError::new(
                            ErrorCode::TcpConnectFailed,
                            format!("连接 {address} 失败: {error}"),
                        ),
                    })
                    .await;
            }
            Err(_) => {
                events
                    .send(TransportEvent::Error {
                        error: TransportError::new(
                            ErrorCode::TcpConnectFailed,
                            format!("连接 {address} 超时"),
                        ),
                    })
                    .await;
            }
        }

        if !config.reconnect.enabled || cancel.is_cancelled() {
            break;
        }
        if !sleep_or_cancel(backoff.take_delay_ms(), &cancel).await {
            break;
        }
    }

    events
        .send(TransportEvent::Closed {
            reason: "TCP 客户端停止".to_string(),
        })
        .await;
}

async fn run_connected(
    stream: TcpStream,
    events: &EventSink,
    commands: &mut mpsc::Receiver<ClientCommand>,
    cancel: &CancellationToken,
) {
    let (mut reader, mut writer) = stream.into_split();
    let mut buffer = vec![0_u8; MAX_READ_CHUNK_BYTES];

    loop {
        tokio::select! {
            read = reader.read(&mut buffer) => {
                match read {
                    Ok(0) => break,
                    Ok(count) => {
                        events.send(TransportEvent::Data {
                            connection_id: 0,
                            direction: Direction::Rx,
                            bytes: Bytes::copy_from_slice(&buffer[..count]),
                            received_at_ms: now_ms(),
                        }).await;
                    }
                    Err(error) => {
                        events.send(TransportEvent::Error {
                            error: TransportError::new(
                                ErrorCode::Internal,
                                format!("TCP 读取失败: {error}"),
                            ),
                        }).await;
                        break;
                    }
                }
            }
            command = commands.recv() => {
                match command {
                    Some(ClientCommand::Send(payload)) => {
                        if let Err(error) = writer.write_all(&payload).await {
                            events.send(TransportEvent::Error {
                                error: TransportError::new(
                                    ErrorCode::Internal,
                                    format!("TCP 写入失败: {error}"),
                                ),
                            }).await;
                            break;
                        }
                        let _ = writer.flush().await;
                    }
                    None => break,
                }
            }
            _ = cancel.cancelled() => break,
        }
    }
}
