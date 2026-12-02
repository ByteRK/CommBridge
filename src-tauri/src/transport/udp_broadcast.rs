//! UDP broadcast transport: binds a local port for receiving broadcasts and
//! sends every payload to the configured broadcast address/port.

use std::net::SocketAddr;

use async_trait::async_trait;
use bytes::Bytes;
use tokio::net::UdpSocket;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

use crate::constants::{MAX_READ_CHUNK_BYTES, TRANSPORT_QUEUE_CAPACITY};
use crate::error::{ErrorCode, TransportError};
use crate::types::{now_ms, Direction};

use super::config::{TransportConfig, UdpBroadcastConfig};
use super::udp::resolve_address;
use super::{EventSink, SendTarget, Transport, TransportEvent};

enum BroadcastCommand {
    Send(Bytes),
}

pub struct UdpBroadcastTransport {
    command_tx: Option<mpsc::Sender<BroadcastCommand>>,
    cancel: Option<CancellationToken>,
    task: Option<tokio::task::JoinHandle<()>>,
}

impl UdpBroadcastTransport {
    pub fn new() -> Self {
        Self {
            command_tx: None,
            cancel: None,
            task: None,
        }
    }
}

#[async_trait]
impl Transport for UdpBroadcastTransport {
    async fn open(
        &mut self,
        config: TransportConfig,
        events: EventSink,
    ) -> Result<(), TransportError> {
        let TransportConfig::UdpBroadcast(broadcast_config) = config else {
            return Err(TransportError::new(
                ErrorCode::InvalidConfig,
                "UDP 广播传输收到非广播配置",
            ));
        };
        let socket = bind_socket(&broadcast_config).await?;
        let target = resolve_address(
            &broadcast_config.broadcast_address,
            broadcast_config.broadcast_port,
        )
        .await?;
        let (command_tx, command_rx) = mpsc::channel(TRANSPORT_QUEUE_CAPACITY);
        let cancel = CancellationToken::new();
        let task_cancel = cancel.clone();
        let task = tokio::spawn(run_broadcast(socket, target, events, command_rx, task_cancel));
        self.command_tx = Some(command_tx);
        self.cancel = Some(cancel);
        self.task = Some(task);
        Ok(())
    }

    async fn send(&mut self, target: SendTarget, payload: Bytes) -> Result<(), TransportError> {
        if target != SendTarget::Active {
            return Err(TransportError::new(
                ErrorCode::UnsupportedOperation,
                "UDP 广播模式只支持发送到已配置的广播目标",
            ));
        }
        let sender = self
            .command_tx
            .as_ref()
            .ok_or_else(|| TransportError::new(ErrorCode::ChannelNotOpen, "UDP 广播尚未打开"))?;
        sender
            .try_send(BroadcastCommand::Send(payload))
            .map_err(|error| {
                TransportError::new(
                    ErrorCode::SendQueueFull,
                    format!("UDP 广播发送队列不可用: {error}"),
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
                TransportError::new(ErrorCode::Internal, format!("等待 UDP 广播任务失败: {error}"))
            })?;
        }
        Ok(())
    }
}

async fn bind_socket(config: &UdpBroadcastConfig) -> Result<UdpSocket, TransportError> {
    let socket = UdpSocket::bind((config.bind_address.as_str(), config.bind_port))
        .await
        .map_err(|error| {
            TransportError::new(
                ErrorCode::UdpBindFailed,
                format!(
                    "绑定 UDP 广播 {}:{} 失败: {error}",
                    config.bind_address, config.bind_port
                ),
            )
        })?;
    socket.set_broadcast(true).map_err(|error| {
        TransportError::new(
            ErrorCode::UdpBindFailed,
            format!("启用 UDP 广播失败: {error}"),
        )
    })?;
    Ok(socket)
}

async fn run_broadcast(
    socket: UdpSocket,
    target: SocketAddr,
    events: EventSink,
    commands: mpsc::Receiver<BroadcastCommand>,
    cancel: CancellationToken,
) {
    events.send(TransportEvent::Opened).await;
    let result = broadcast_loop(&socket, target, &events, commands, &cancel).await;
    if let Some(error) = result {
        events.send(TransportEvent::Error { error }).await;
    }
    events
        .send(TransportEvent::Closed {
            reason: "UDP 广播关闭".to_string(),
        })
        .await;
}

async fn broadcast_loop(
    socket: &UdpSocket,
    target: SocketAddr,
    events: &EventSink,
    mut commands: mpsc::Receiver<BroadcastCommand>,
    cancel: &CancellationToken,
) -> Option<TransportError> {
    let mut buffer = vec![0_u8; MAX_READ_CHUNK_BYTES];
    loop {
        tokio::select! {
            received = socket.recv_from(&mut buffer) => {
                match received {
                    Ok((count, _peer)) => {
                        events.send(TransportEvent::Data {
                            connection_id: 0,
                            direction: Direction::Rx,
                            bytes: Bytes::copy_from_slice(&buffer[..count]),
                            received_at_ms: now_ms(),
                        }).await;
                    }
                    Err(error) => {
                        return Some(TransportError::new(
                            ErrorCode::UdpBindFailed,
                            format!("UDP 广播接收失败: {error}"),
                        ));
                    }
                }
            }
            command = commands.recv() => {
                match command {
                    Some(BroadcastCommand::Send(payload)) => {
                        if let Err(error) = socket.send_to(&payload, target).await {
                            return Some(TransportError::new(
                                ErrorCode::Internal,
                                format!("UDP 广播到 {target} 失败: {error}"),
                            ));
                        }
                    }
                    None => return None,
                }
            }
            _ = cancel.cancelled() => return None,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use bytes::Bytes;
    use tokio::sync::mpsc;
    use tokio::time::timeout;

    use super::UdpBroadcastTransport;
    use crate::transport::config::{TransportConfig, UdpBroadcastConfig};
    use crate::transport::udp::UdpTransport;
    use crate::transport::{EventSink, SendTarget, TaggedEvent, Transport, TransportEvent};
    use crate::types::ChannelRole;

    const BIND_PORT: u16 = 39211;
    const TARGET_PORT: u16 = 39212;

    #[tokio::test]
    async fn broadcast_socket_sends_to_configured_target() {
        let (event_tx, mut event_rx) = mpsc::channel(64);
        let mut listener = UdpTransport::new();
        listener
            .open(
                TransportConfig::Udp(crate::transport::config::UdpConfig {
                    bind_address: "0.0.0.0".to_string(),
                    bind_port: TARGET_PORT,
                    remote_host: "127.0.0.1".to_string(),
                    remote_port: BIND_PORT,
                }),
                EventSink::new(ChannelRole::Primary, event_tx.clone()),
            )
            .await
            .expect("open listener");

        let mut broadcaster = UdpBroadcastTransport::new();
        broadcaster
            .open(
                TransportConfig::UdpBroadcast(UdpBroadcastConfig {
                    bind_address: "0.0.0.0".to_string(),
                    bind_port: BIND_PORT,
                    broadcast_address: "127.0.0.1".to_string(),
                    broadcast_port: TARGET_PORT,
                }),
                EventSink::new(ChannelRole::Primary, event_tx),
            )
            .await
            .expect("open broadcaster");

        broadcaster
            .send(SendTarget::Active, Bytes::from_static(b"broadcast"))
            .await
            .expect("broadcast send");

        assert!(
            wait_for(&mut event_rx, |event| matches!(
                event,
                TransportEvent::Data { bytes, .. } if bytes.as_ref() == b"broadcast"
            ))
            .await,
            "listener should receive the broadcast datagram"
        );

        timeout(Duration::from_secs(2), broadcaster.close())
            .await
            .expect("close timeout")
            .expect("close broadcaster");
        timeout(Duration::from_secs(2), listener.close())
            .await
            .expect("close timeout")
            .expect("close listener");
    }

    async fn wait_for(
        receiver: &mut mpsc::Receiver<TaggedEvent>,
        predicate: impl Fn(&TransportEvent) -> bool,
    ) -> bool {
        let deadline = tokio::time::Instant::now() + Duration::from_secs(3);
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
