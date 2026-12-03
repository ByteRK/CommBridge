//! Serial transport backed by one blocking reader thread and one writer thread.
//! Both share the port through `SerialPort::try_clone`, so a slow or
//! flow-controlled write can never stall the receive path (and vice versa).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc as std_mpsc;
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use bytes::Bytes;
use serialport::{
    DataBits, FlowControl as SerialFlowControl, Parity as SerialParity, SerialPort,
    StopBits as SerialStopBits,
};
use tokio_util::sync::CancellationToken;

use crate::constants::{
    MAX_READ_CHUNK_BYTES, SERIAL_ERROR_RETRY_MS, SERIAL_MAX_CONSECUTIVE_ERRORS,
    SERIAL_READ_TIMEOUT_MS, SERIAL_WRITE_POLL_MS, TRANSPORT_QUEUE_CAPACITY,
};
use crate::error::{ErrorCode, TransportError};
use crate::types::{now_ms, Direction};

use super::config::{FlowControl, Parity, SerialConfig, StopBits, TransportConfig};
use super::{EventSink, SendTarget, Transport, TransportEvent};

pub struct SerialTransport {
    writer_tx: Option<std_mpsc::SyncSender<Bytes>>,
    cancel: Option<CancellationToken>,
    reader: Option<std::thread::JoinHandle<()>>,
    writer: Option<std::thread::JoinHandle<()>>,
}

impl SerialTransport {
    pub fn new() -> Self {
        Self {
            writer_tx: None,
            cancel: None,
            reader: None,
            writer: None,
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
        let writer_port = port.try_clone().map_err(|error| {
            TransportError::new(
                ErrorCode::Internal,
                format!("复制串口 {} 句柄失败: {error}", serial_config.port_name),
            )
        })?;

        let (writer_tx, writer_rx) = std_mpsc::sync_channel(TRANSPORT_QUEUE_CAPACITY);
        let cancel = CancellationToken::new();
        let failed = Arc::new(AtomicBool::new(false));

        let reader_cancel = cancel.clone();
        let reader_events = events.clone();
        let reader_failed = failed.clone();
        let reader_name = format!("commbridge-serial-rx-{}", serial_config.port_name);
        let reader = std::thread::Builder::new()
            .name(reader_name)
            .spawn(move || serial_read_loop(port, reader_events, reader_cancel, reader_failed))
            .map_err(|error| {
                TransportError::new(
                    ErrorCode::Internal,
                    format!("启动串口读取线程失败: {error}"),
                )
            })?;

        let writer_cancel = cancel.clone();
        let writer_name = format!("commbridge-serial-tx-{}", serial_config.port_name);
        let writer = match std::thread::Builder::new()
            .name(writer_name)
            .spawn(move || serial_write_loop(writer_port, writer_rx, events, writer_cancel, failed))
        {
            Ok(writer) => writer,
            Err(error) => {
                cancel.cancel();
                let _ = reader.join();
                return Err(TransportError::new(
                    ErrorCode::Internal,
                    format!("启动串口写入线程失败: {error}"),
                ));
            }
        };

        self.writer_tx = Some(writer_tx);
        self.cancel = Some(cancel);
        self.reader = Some(reader);
        self.writer = Some(writer);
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
        // Dropping the sender lets the writer finish its poll and exit.
        self.writer_tx = None;
        let reader = self.reader.take();
        let writer = self.writer.take();
        tokio::task::spawn_blocking(move || {
            if let Some(reader) = reader {
                let _ = reader.join();
            }
            if let Some(writer) = writer {
                let _ = writer.join();
            }
        })
        .await
        .map_err(|error| {
            TransportError::new(ErrorCode::Internal, format!("等待串口线程失败: {error}"))
        })?;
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

fn serial_read_loop(
    mut port: Box<dyn SerialPort>,
    events: EventSink,
    cancel: CancellationToken,
    failed: Arc<AtomicBool>,
) {
    events.blocking_send(TransportEvent::Opened);
    let mut buffer = vec![0_u8; MAX_READ_CHUNK_BYTES];
    let mut consecutive_errors = 0_u32;

    loop {
        if cancel.is_cancelled() {
            break;
        }
        match port.read(&mut buffer) {
            // A zero-byte read must not spin the CPU; some drivers report it
            // while the line is idle or the peer has gone away.
            Ok(0) => {
                consecutive_errors = 0;
                std::thread::sleep(Duration::from_millis(1));
            }
            Ok(count) => {
                consecutive_errors = 0;
                let bytes = Bytes::copy_from_slice(&buffer[..count]);
                events.blocking_send(TransportEvent::Data {
                    connection_id: 0,
                    direction: Direction::Rx,
                    bytes,
                    received_at_ms: now_ms(),
                });
            }
            Err(error) if error.kind() == std::io::ErrorKind::TimedOut => {
                consecutive_errors = 0;
            }
            // Overrun / framing errors are reported once and then retried: a
            // burst on the line must not tear down the session. Only a
            // persistent failure (unplugged adapter) closes the channel.
            Err(error) => {
                consecutive_errors += 1;
                if consecutive_errors == 1 {
                    events.blocking_send(TransportEvent::Error {
                        error: TransportError::new(
                            ErrorCode::Internal,
                            format!("串口读取错误，正在重试: {error}"),
                        ),
                    });
                }
                if consecutive_errors >= SERIAL_MAX_CONSECUTIVE_ERRORS {
                    events.blocking_send(TransportEvent::Error {
                        error: TransportError::new(
                            ErrorCode::Internal,
                            format!("串口读取连续失败 {consecutive_errors} 次: {error}"),
                        ),
                    });
                    events.blocking_send(TransportEvent::Closed {
                        reason: "串口读取失败".to_string(),
                    });
                    return;
                }
                std::thread::sleep(Duration::from_millis(SERIAL_ERROR_RETRY_MS));
            }
        }
    }

    // The writer reports its own failure; do not also emit a second Closed.
    if !failed.load(Ordering::SeqCst) {
        events.blocking_send(TransportEvent::Closed {
            reason: "串口关闭".to_string(),
        });
    }
}

fn serial_write_loop(
    mut port: Box<dyn SerialPort>,
    writer_rx: std_mpsc::Receiver<Bytes>,
    events: EventSink,
    cancel: CancellationToken,
    failed: Arc<AtomicBool>,
) {
    loop {
        match writer_rx.recv_timeout(Duration::from_millis(SERIAL_WRITE_POLL_MS)) {
            Ok(payload) => {
                if let Err(error) = port.write_all(&payload) {
                    failed.store(true, Ordering::SeqCst);
                    events.blocking_send(TransportEvent::Error {
                        error: TransportError::new(
                            ErrorCode::Internal,
                            format!("串口写入失败: {error}"),
                        ),
                    });
                    events.blocking_send(TransportEvent::Closed {
                        reason: "串口写入失败".to_string(),
                    });
                    cancel.cancel();
                    return;
                }
            }
            Err(std_mpsc::RecvTimeoutError::Timeout) => {
                if cancel.is_cancelled() {
                    break;
                }
            }
            Err(std_mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }
    // Drain whatever the driver still holds before the port handle is dropped.
    let _ = port.flush();
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use bytes::Bytes;
    use tokio::sync::mpsc;
    use tokio::time::timeout;

    use super::SerialTransport;
    use crate::transport::config::{FlowControl, Parity, SerialConfig, StopBits, TransportConfig};
    use crate::transport::test_support::wait_for;
    use crate::transport::{EventSink, SendTarget, Transport, TransportEvent};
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
}
