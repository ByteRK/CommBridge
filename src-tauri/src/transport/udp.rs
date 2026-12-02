//! UDP point-to-point transport: one bound local socket, one configured remote
//! target. Datagrams from any sender are received on the bound port.

use std::net::SocketAddr;

use async_trait::async_trait;
use bytes::Bytes;
use tokio::net::UdpSocket;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

use crate::constants::{MAX_READ_CHUNK_BYTES, TRANSPORT_QUEUE_CAPACITY};
use crate::error::{ErrorCode, TransportError};
use crate::types::{now_ms, Direction};

use super::config::{TransportConfig, UdpConfig};
use super::{EventSink, SendTarget, Transport, TransportEvent};

enum UdpCommand {
    Send(Bytes),
}

pub struct UdpTransport {
    command_tx: Option<mpsc::Sender<UdpCommand>>,
    cancel: Option<CancellationToken>,
    task: Option<tokio::task::JoinHandle<()>>,
}

impl UdpTransport {
    pub fn new() -> Self {
        Self {
            command_tx: None,
            cancel: None,
            task: None,
        }
    }
}

#[async_trait]
impl Transport for UdpTransport {
    async fn open(
        &mut self,
        config: TransportConfig,
        events: EventSink,
    ) -> Result<(), TransportError> {
        let TransportConfig::Udp(udp_config) = config else {
            return Err(TransportError::new(
                ErrorCode::InvalidConfig,
                "UDP 传输收到非 UDP 配置",
            ));
        };
        let socket = bind_socket(&udp_config).await?;
        let remote = resolve_remote(&udp_config).await?;
        let (command_tx, command_rx) = mpsc::channel(TRANSPORT_QUEUE_CAPACITY);
        let cancel = CancellationToken::new();
        let task_cancel = cancel.clone();
        let task = tokio::spawn(run_udp(socket, remote, events, command_rx, task_cancel));
        self.command_tx = Some(command_tx);
        self.cancel = Some(cancel);
        self.task = Some(task);
        Ok(())
    }

    async fn send(&mut self, target: SendTarget, payload: Bytes) -> Result<(), TransportError> {
        if target != SendTarget::Active {
            return Err(TransportError::new(
                ErrorCode::UnsupportedOperation,
                "UDP 点对点模式只支持发送到当前目标",
            ));
        }
        let sender = self
            .command_tx
            .as_ref()
            .ok_or_else(|| TransportError::new(ErrorCode::ChannelNotOpen, "UDP 尚未打开"))?;
        sender.try_send(UdpCommand::Send(payload)).map_err(|error| {
            TransportError::new(
                ErrorCode::SendQueueFull,
                format!("UDP 发送队列不可用: {error}"),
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
                TransportError::new(ErrorCode::Internal, format!("等待 UDP 任务失败: {error}"))
            })?;
        }
        Ok(())
    }
}

async fn bind_socket(config: &UdpConfig) -> Result<UdpSocket, TransportError> {
    UdpSocket::bind((config.bind_address.as_str(), config.bind_port))
        .await
        .map_err(|error| {
            TransportError::new(
                ErrorCode::UdpBindFailed,
                format!(
                    "绑定 UDP {}:{} 失败: {error}",
                    config.bind_address, config.bind_port
                ),
            )
        })
}

async fn resolve_remote(config: &UdpConfig) -> Result<SocketAddr, TransportError> {
    resolve_address(&config.remote_host, config.remote_port).await
}

pub(crate) async fn resolve_address(host: &str, port: u16) -> Result<SocketAddr, TransportError> {
    let target = format!("{host}:{port}");
    let mut addresses = tokio::net::lookup_host(&target)
        .await
        .map_err(|error| TransportError::new(ErrorCode::InvalidConfig, format!("解析 {target} 失败: {error}")))?;
    addresses
        .next()
        .ok_or_else(|| TransportError::new(ErrorCode::InvalidConfig, format!("{target} 没有可用地址")))
}

async fn run_udp(
    socket: UdpSocket,
    remote: SocketAddr,
    events: EventSink,
    commands: mpsc::Receiver<UdpCommand>,
    cancel: CancellationToken,
) {
    events.send(TransportEvent::Opened).await;
    let result = udp_loop(&socket, remote, &events, commands, &cancel).await;
    if let Some(error) = result {
        events.send(TransportEvent::Error { error }).await;
    }
    events
        .send(TransportEvent::Closed {
            reason: "UDP 关闭".to_string(),
        })
        .await;
}

async fn udp_loop(
    socket: &UdpSocket,
    remote: SocketAddr,
    events: &EventSink,
    mut commands: mpsc::Receiver<UdpCommand>,
    cancel: &CancellationToken,
) -> Option<TransportError> {
    let mut buffer = vec![0_u8; MAX_READ_CHUNK_BYTES];
    loop {
        tokio::select! {
            received = socket.recv_from(&mut buffer) => {
                match received {
                    Ok((count, peer)) => {
                        events.send(TransportEvent::Data {
                            connection_id: 0,
                            direction: Direction::Rx,
                            bytes: Bytes::copy_from_slice(&buffer[..count]),
                            received_at_ms: now_ms(),
                        }).await;
                        let _ = peer;
                    }
                    Err(error) => {
                        return Some(TransportError::new(
                            ErrorCode::UdpBindFailed,
                            format!("UDP 接收失败: {error}"),
                        ));
                    }
                }
            }
            command = commands.recv() => {
                match command {
                    Some(UdpCommand::Send(payload)) => {
                        if let Err(error) = socket.send_to(&payload, remote).await {
                            return Some(TransportError::new(
                                ErrorCode::Internal,
                                format!("UDP 发送到 {remote} 失败: {error}"),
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

    use super::UdpTransport;
    use crate::transport::config::{TransportConfig, UdpConfig};
    use crate::transport::{EventSink, SendTarget, TaggedEvent, Transport, TransportEvent};
    use crate::types::ChannelRole;

    const PORT_A: u16 = 39201;
    const PORT_B: u16 = 39202;

    #[tokio::test]
    async fn udp_loopback_between_two_local_sockets() {
        let (event_tx, mut event_rx) = mpsc::channel(64);
        let mut sender = UdpTransport::new();
        let mut receiver = UdpTransport::new();
        sender
            .open(
                udp_config(PORT_A, PORT_B),
                EventSink::new(ChannelRole::Primary, event_tx.clone()),
            )
            .await
            .expect("open sender");
        receiver
            .open(
                udp_config(PORT_B, PORT_A),
                EventSink::new(ChannelRole::Primary, event_tx),
            )
            .await
            .expect("open receiver");

        sender
            .send(SendTarget::Active, Bytes::from_static(b"udp-ping"))
            .await
            .expect("udp send");

        assert!(
            wait_for(&mut event_rx, |event| matches!(
                event,
                TransportEvent::Data { bytes, .. } if bytes.as_ref() == b"udp-ping"
            ))
            .await,
            "receiver should get the datagram"
        );

        timeout(Duration::from_secs(2), sender.close())
            .await
            .expect("close timeout")
            .expect("close sender");
        timeout(Duration::from_secs(2), receiver.close())
            .await
            .expect("close timeout")
            .expect("close receiver");
    }

    fn udp_config(bind_port: u16, remote_port: u16) -> TransportConfig {
        TransportConfig::Udp(UdpConfig {
            bind_address: "127.0.0.1".to_string(),
            bind_port,
            remote_host: "127.0.0.1".to_string(),
            remote_port,
        })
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
