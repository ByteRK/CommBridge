//! Serial transport backed by one blocking I/O thread. The thread owns the
//! `SerialPort`; reads and writes are serialized there, so no async task ever
//! blocks on serial I/O.

use std::sync::mpsc as std_mpsc;
use std::time::Duration;

use async_trait::async_trait;
use bytes::Bytes;
use serialport::{
    DataBits, FlowControl as SerialFlowControl, Parity as SerialParity, SerialPort,
    StopBits as SerialStopBits,
};
use tokio_util::sync::CancellationToken;

use crate::constants::{MAX_READ_CHUNK_BYTES, SERIAL_READ_TIMEOUT_MS, TRANSPORT_QUEUE_CAPACITY};
use crate::error::{ErrorCode, TransportError};
use crate::types::{now_ms, Direction};

use super::config::{FlowControl, Parity, SerialConfig, StopBits, TransportConfig};
use super::{EventSink, SendTarget, Transport, TransportEvent};

pub struct SerialTransport {
    writer_tx: Option<std_mpsc::SyncSender<Bytes>>,
    cancel: Option<CancellationToken>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl SerialTransport {
    pub fn new() -> Self {
        Self {
            writer_tx: None,
            cancel: None,
            thread: None,
        }
    }
}

#[async_trait]
impl Transport for SerialTransport {
    async fn open(
        &mut self,
        config: TransportConfig,
        events: EventSink,
    ) -> Result<(), TransportError> {
        let TransportConfig::Serial(serial_config) = config else {
            return Err(TransportError::new(
                ErrorCode::InvalidConfig,
                "串口传输收到非串口配置",
            ));
        };
        let port = build_serial_port(&serial_config)?;
        let (writer_tx, writer_rx) = std_mpsc::sync_channel(TRANSPORT_QUEUE_CAPACITY);
        let cancel = CancellationToken::new();
        let thread_cancel = cancel.clone();
        let thread_events = events.clone();
        let thread_name = format!("commbridge-serial-{}", serial_config.port_name);
        let thread = std::thread::Builder::new()
            .name(thread_name)
            .spawn(move || serial_loop(port, writer_rx, thread_events, thread_cancel))
            .map_err(|error| {
                TransportError::new(ErrorCode::Internal, format!("启动串口线程失败: {error}"))
            })?;

        self.writer_tx = Some(writer_tx);
        self.cancel = Some(cancel);
        self.thread = Some(thread);
        Ok(())
    }

    async fn send(&mut self, _target: SendTarget, payload: Bytes) -> Result<(), TransportError> {
        let sender = self
            .writer_tx
            .as_ref()
            .ok_or_else(|| TransportError::new(ErrorCode::ChannelNotOpen, "串口尚未打开"))?;
        sender.try_send(payload).map_err(|error| {
            TransportError::new(
                ErrorCode::SendQueueFull,
                format!("串口发送队列不可用: {error}"),
            )
        })
    }

    async fn close(&mut self) -> Result<(), TransportError> {
        if let Some(cancel) = self.cancel.take() {
            cancel.cancel();
        }
        self.writer_tx = None;
        if let Some(thread) = self.thread.take() {
            tokio::task::spawn_blocking(move || {
                let _ = thread.join();
            })
            .await
            .map_err(|error| {
                TransportError::new(ErrorCode::Internal, format!("等待串口线程失败: {error}"))
            })?;
        }
        Ok(())
    }
}

fn build_serial_port(config: &SerialConfig) -> Result<Box<dyn SerialPort>, TransportError> {
    let data_bits = match config.data_bits {
        5 => DataBits::Five,
        6 => DataBits::Six,
        7 => DataBits::Seven,
        8 => DataBits::Eight,
        other => {
            return Err(TransportError::new(
                ErrorCode::InvalidConfig,
                format!("不支持的数据位: {other}"),
            ))
        }
    };
    let stop_bits = match config.stop_bits {
        StopBits::One => SerialStopBits::One,
        StopBits::Two => SerialStopBits::Two,
    };
    let parity = match config.parity {
        Parity::None => SerialParity::None,
        Parity::Odd => SerialParity::Odd,
        Parity::Even => SerialParity::Even,
    };
    let flow_control = match config.flow_control {
        FlowControl::None => SerialFlowControl::None,
        FlowControl::Software => SerialFlowControl::Software,
        FlowControl::Hardware => SerialFlowControl::Hardware,
    };

    serialport::new(&config.port_name, config.baud_rate)
        .data_bits(data_bits)
        .stop_bits(stop_bits)
        .parity(parity)
        .flow_control(flow_control)
        .timeout(Duration::from_millis(SERIAL_READ_TIMEOUT_MS))
        .open()
        .map_err(|error| {
            TransportError::new(
                ErrorCode::SerialPortBusy,
                format!("打开串口 {} 失败: {error}", config.port_name),
            )
        })
}

fn serial_loop(
    mut port: Box<dyn SerialPort>,
    writer_rx: std_mpsc::Receiver<Bytes>,
    events: EventSink,
    cancel: CancellationToken,
) {
    events.blocking_send(TransportEvent::Opened);
    let mut buffer = vec![0_u8; MAX_READ_CHUNK_BYTES];

    loop {
        if cancel.is_cancelled() {
            break;
        }
        while let Ok(payload) = writer_rx.try_recv() {
            if let Err(error) = port.write_all(&payload) {
                events.blocking_send(TransportEvent::Error {
                    error: TransportError::new(
                        ErrorCode::Internal,
                        format!("串口写入失败: {error}"),
                    ),
                });
                events.blocking_send(TransportEvent::Closed {
                    reason: "串口写入失败".to_string(),
                });
                return;
            }
            let _ = port.flush();
        }

        match port.read(&mut buffer) {
            Ok(0) => {}
            Ok(count) => {
                let bytes = Bytes::copy_from_slice(&buffer[..count]);
                events.blocking_send(TransportEvent::Data {
                    connection_id: 0,
                    direction: Direction::Rx,
                    bytes,
                    received_at_ms: now_ms(),
                });
            }
            Err(error) if error.kind() == std::io::ErrorKind::TimedOut => {}
            Err(error) => {
                events.blocking_send(TransportEvent::Error {
                    error: TransportError::new(
                        ErrorCode::Internal,
                        format!("串口读取失败: {error}"),
                    ),
                });
                events.blocking_send(TransportEvent::Closed {
                    reason: "串口读取失败".to_string(),
                });
                return;
            }
        }
    }

    events.blocking_send(TransportEvent::Closed {
        reason: "串口关闭".to_string(),
    });
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use bytes::Bytes;
    use tokio::sync::mpsc;
    use tokio::time::timeout;

    use super::SerialTransport;
    use crate::transport::config::{FlowControl, Parity, SerialConfig, StopBits, TransportConfig};
    use crate::transport::{EventSink, SendTarget, TaggedEvent, Transport, TransportEvent};
    use crate::types::ChannelRole;

    #[tokio::test]
    #[ignore = "requires a crossed COM4/COM5 pair"]
    async fn serial_loopback_between_com4_and_com5() {
        let (event_tx, mut event_rx) = mpsc::channel(64);
        let mut port_a = SerialTransport::new();
        let mut port_b = SerialTransport::new();
        port_a
            .open(
                serial_config("COM4"),
                EventSink::new(ChannelRole::Primary, event_tx.clone()),
            )
            .await
            .expect("open COM4");
        port_b
            .open(
                serial_config("COM5"),
                EventSink::new(ChannelRole::Primary, event_tx),
            )
            .await
            .expect("open COM5");

        port_a
            .send(SendTarget::Active, Bytes::from_static(&[0x55]))
            .await
            .expect("send COM4");

        assert!(
            wait_for(&mut event_rx, |event| matches!(
                event,
                TransportEvent::Data { bytes, .. } if bytes.as_ref().contains(&0x55)
            ))
            .await,
            "COM5 should receive data sent on COM4"
        );

        timeout(Duration::from_secs(2), port_a.close())
            .await
            .expect("close COM4 timeout")
            .expect("close COM4");
        timeout(Duration::from_secs(2), port_b.close())
            .await
            .expect("close COM5 timeout")
            .expect("close COM5");
    }

    fn serial_config(port_name: &str) -> TransportConfig {
        TransportConfig::Serial(SerialConfig {
            port_name: port_name.to_string(),
            baud_rate: 115200,
            data_bits: 8,
            stop_bits: StopBits::One,
            parity: Parity::None,
            flow_control: FlowControl::None,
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
