//! Single-owner channel actor. Commands are serialized through one task; the
//! transport event channel is the only inbound data path.

use std::time::Duration;

use bytes::Bytes;
use serde::{Deserialize, Serialize};
use tauri::ipc::{Channel, InvokeResponseBody};
use tauri::{AppHandle, Emitter};
use tokio::sync::{mpsc, oneshot};

use crate::channel::ring_buffer::DropNotice;
use crate::channel::session::{ChannelSnapshot, ChannelStats, Session};
use crate::constants::{
    DEFAULT_BUFFER_LIMIT_BYTES, MANAGER_COMMAND_CAPACITY, MANAGER_EVENT_CAPACITY,
    MAX_BUFFER_LIMIT_BYTES, MIN_BUFFER_LIMIT_BYTES, STATS_EMIT_INTERVAL_MS,
};
use crate::error::{AppError, ErrorCode};
use crate::format;
use crate::ipc::data_frame::{self, DataFrame, FrameKind};
use crate::transport::{
    build_transport, EventSink, SendTarget, TaggedEvent, TransportConfig, TransportEvent,
};
use crate::types::{
    now_ms, ChannelRole, ChannelState, ConnectionId, Direction, DisplayFormat, LineEnding,
};

pub type DataChannel = Channel<InvokeResponseBody>;

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SendDataRequest {
    pub role: ChannelRole,
    pub content: String,
    pub format: DisplayFormat,
    pub line_ending: LineEnding,
    #[serde(default)]
    pub target: SendTarget,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SendResult {
    pub bytes_written: usize,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StatsEvent {
    pub role: ChannelRole,
    pub stats: ChannelStats,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChannelStateEvent {
    pub role: ChannelRole,
    pub state: ChannelState,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectionListEvent {
    pub role: ChannelRole,
    pub connections: Vec<crate::transport::ConnectionInfo>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppNoticeEvent {
    pub level: String,
    pub code: String,
    pub message: String,
}

pub enum ManagerCommand {
    AttachDataChannel(DataChannel),
    Open {
        config: TransportConfig,
        reply: oneshot::Sender<Result<ChannelSnapshot, AppError>>,
    },
    Close {
        role: ChannelRole,
        reply: oneshot::Sender<Result<(), AppError>>,
    },
    Send {
        request: SendDataRequest,
        reply: oneshot::Sender<Result<SendResult, AppError>>,
    },
    SetFormat {
        role: ChannelRole,
        format: DisplayFormat,
        show_hex_offset: bool,
        reply: oneshot::Sender<Result<(), AppError>>,
    },
    ClearBuffer {
        role: ChannelRole,
        reply: oneshot::Sender<Result<(), AppError>>,
    },
    Disconnect {
        role: ChannelRole,
        connection_id: ConnectionId,
        reply: oneshot::Sender<Result<(), AppError>>,
    },
    GetStats {
        reply: oneshot::Sender<Result<StatsEvent, AppError>>,
    },
}

#[derive(Clone)]
pub struct ManagerHandle {
    tx: mpsc::Sender<ManagerCommand>,
}

impl ManagerHandle {
    pub async fn attach_data_channel(&self, channel: DataChannel) -> Result<(), AppError> {
        self.tx
            .send(ManagerCommand::AttachDataChannel(channel))
            .await
            .map_err(|_| AppError::internal("通道管理器已停止"))
    }

    pub async fn open(&self, config: TransportConfig) -> Result<ChannelSnapshot, AppError> {
        let (reply, receiver) = oneshot::channel();
        self.tx
            .send(ManagerCommand::Open { config, reply })
            .await
            .map_err(|_| AppError::internal("通道管理器已停止"))?;
        receiver
            .await
            .map_err(|_| AppError::internal("打开通道无响应"))?
    }

    pub async fn close(&self, role: ChannelRole) -> Result<(), AppError> {
        let (reply, receiver) = oneshot::channel();
        self.tx
            .send(ManagerCommand::Close { role, reply })
            .await
            .map_err(|_| AppError::internal("通道管理器已停止"))?;
        receiver
            .await
            .map_err(|_| AppError::internal("关闭通道无响应"))?
    }

    pub async fn send(&self, request: SendDataRequest) -> Result<SendResult, AppError> {
        let (reply, receiver) = oneshot::channel();
        self.tx
            .send(ManagerCommand::Send { request, reply })
            .await
            .map_err(|_| AppError::internal("通道管理器已停止"))?;
        receiver
            .await
            .map_err(|_| AppError::internal("发送无响应"))?
    }

    pub async fn set_format(
        &self,
        role: ChannelRole,
        format: DisplayFormat,
        show_hex_offset: bool,
    ) -> Result<(), AppError> {
        let (reply, receiver) = oneshot::channel();
        self.tx
            .send(ManagerCommand::SetFormat {
                role,
                format,
                show_hex_offset,
                reply,
            })
            .await
            .map_err(|_| AppError::internal("通道管理器已停止"))?;
        receiver
            .await
            .map_err(|_| AppError::internal("格式切换无响应"))?
    }

    pub async fn clear_buffer(&self, role: ChannelRole) -> Result<(), AppError> {
        let (reply, receiver) = oneshot::channel();
        self.tx
            .send(ManagerCommand::ClearBuffer { role, reply })
            .await
            .map_err(|_| AppError::internal("通道管理器已停止"))?;
        receiver
            .await
            .map_err(|_| AppError::internal("清空缓冲无响应"))?
    }

    pub async fn get_stats(&self) -> Result<StatsEvent, AppError> {
        let (reply, receiver) = oneshot::channel();
        self.tx
            .send(ManagerCommand::GetStats { reply })
            .await
            .map_err(|_| AppError::internal("通道管理器已停止"))?;
        receiver
            .await
            .map_err(|_| AppError::internal("统计无响应"))?
    }

    pub async fn disconnect(
        &self,
        role: ChannelRole,
        connection_id: ConnectionId,
    ) -> Result<(), AppError> {
        let (reply, receiver) = oneshot::channel();
        self.tx
            .send(ManagerCommand::Disconnect {
                role,
                connection_id,
                reply,
            })
            .await
            .map_err(|_| AppError::internal("通道管理器已停止"))?;
        receiver
            .await
            .map_err(|_| AppError::internal("断开连接无响应"))?
    }
}

pub struct ChannelManager {
    app: AppHandle,
    command_rx: mpsc::Receiver<ManagerCommand>,
    event_rx: mpsc::Receiver<TaggedEvent>,
    event_tx: mpsc::Sender<TaggedEvent>,
    primary: Option<Session>,
    data_channel: Option<DataChannel>,
}

impl ChannelManager {
    pub fn spawn(app: AppHandle) -> ManagerHandle {
        let (command_tx, command_rx) = mpsc::channel(MANAGER_COMMAND_CAPACITY);
        let (event_tx, event_rx) = mpsc::channel(MANAGER_EVENT_CAPACITY);
        let manager = Self {
            app,
            command_rx,
            event_rx,
            event_tx,
            primary: None,
            data_channel: None,
        };
        tauri::async_runtime::spawn(manager.run());
        ManagerHandle { tx: command_tx }
    }

    async fn run(mut self) {
        let mut ticker = tokio::time::interval(Duration::from_millis(STATS_EMIT_INTERVAL_MS));
        loop {
            tokio::select! {
                command = self.command_rx.recv() => {
                    match command {
                        Some(command) => self.handle_command(command).await,
                        None => break,
                    }
                }
                event = self.event_rx.recv() => {
                    if let Some(event) = event {
                        self.handle_event(event).await;
                    }
                }
                _ = ticker.tick() => self.emit_stats(),
            }
        }
        if let Some(mut session) = self.primary.take() {
            let _ = session.close().await;
        }
    }

    async fn handle_command(&mut self, command: ManagerCommand) {
        match command {
            ManagerCommand::AttachDataChannel(channel) => {
                self.data_channel = Some(channel);
                self.replay_primary();
            }
            ManagerCommand::Open { config, reply } => {
                let result = self.open_primary(config).await;
                let _ = reply.send(result);
            }
            ManagerCommand::Close { role, reply } => {
                let result = self.close_role(role).await;
                let _ = reply.send(result);
            }
            ManagerCommand::Send { request, reply } => {
                let result = self.send_payload(request).await;
                let _ = reply.send(result);
            }
            ManagerCommand::SetFormat {
                role,
                format,
                show_hex_offset,
                reply,
            } => {
                let result = self.set_format(role, format, show_hex_offset);
                let _ = reply.send(result);
            }
            ManagerCommand::ClearBuffer { role, reply } => {
                let result = self.clear_buffer(role);
                let _ = reply.send(result);
            }
            ManagerCommand::GetStats { reply } => {
                let result = self.current_stats();
                let _ = reply.send(result);
            }
            ManagerCommand::Disconnect {
                role,
                connection_id,
                reply,
            } => {
                let result = self.disconnect_connection(role, connection_id).await;
                let _ = reply.send(result);
            }
        }
    }

    async fn open_primary(&mut self, config: TransportConfig) -> Result<ChannelSnapshot, AppError> {
        if let Some(mut session) = self.primary.take() {
            let _ = session.close().await;
        }
        let kind = config.kind();
        let transport = build_transport(kind)?;
        let buffer_limit =
            DEFAULT_BUFFER_LIMIT_BYTES.clamp(MIN_BUFFER_LIMIT_BYTES, MAX_BUFFER_LIMIT_BYTES);
        let mut session = Session::new(ChannelRole::Primary, transport, buffer_limit);
        let sink = EventSink::new(ChannelRole::Primary, self.event_tx.clone());
        session.open(config, sink).await.map_err(|error| {
            self.emit_state(
                ChannelRole::Primary,
                ChannelState::Error,
                Some(error.message.clone()),
            );
            AppError::from(error)
        })?;
        let snapshot = session.snapshot();
        self.primary = Some(session);
        self.emit_state(ChannelRole::Primary, snapshot.state, None);
        self.emit_connections();
        Ok(snapshot)
    }

    async fn close_role(&mut self, role: ChannelRole) -> Result<(), AppError> {
        if role != ChannelRole::Primary {
            return Err(AppError::new(
                ErrorCode::UnsupportedTransport,
                "转发通道尚未实现",
            ));
        }
        let Some(mut session) = self.primary.take() else {
            return Ok(());
        };
        let result = session.close().await.map_err(AppError::from);
        self.emit_state(role, ChannelState::Closed, None);
        self.emit_connections();
        result
    }

    async fn send_payload(&mut self, request: SendDataRequest) -> Result<SendResult, AppError> {
        if request.role != ChannelRole::Primary {
            return Err(AppError::new(
                ErrorCode::UnsupportedTransport,
                "转发通道尚未实现",
            ));
        }
        let payload = format::encode_send(request.format, &request.content, request.line_ending)?;
        let (bytes_written, display_seq, display, role, connection_id) = {
            let session = self
                .primary
                .as_mut()
                .ok_or_else(|| AppError::new(ErrorCode::ChannelNotOpen, "当前通道未打开"))?;
            let start_offset = session.tx_start_offset();
            let display = session.format_bytes_at(&payload, start_offset);
            let display_seq = session.take_display_seq();
            let bytes_written = session
                .send(request.target, payload)
                .await
                .map_err(AppError::from)?;
            session.record_connection_tx(request.target, bytes_written);
            let connection_id = match request.target {
                SendTarget::Connection(id) => id,
                _ => 0,
            };
            (bytes_written, display_seq, display, session.role, connection_id)
        };
        self.send_frame(DataFrame {
            kind: FrameKind::Entry,
            role,
            direction: Direction::Tx,
            seq: display_seq,
            received_at_ms: now_ms(),
            connection_id,
            payload: display.into_bytes(),
        });
        Ok(SendResult { bytes_written })
    }

    async fn disconnect_connection(
        &mut self,
        role: ChannelRole,
        connection_id: ConnectionId,
    ) -> Result<(), AppError> {
        if role != ChannelRole::Primary {
            return Err(AppError::new(
                ErrorCode::UnsupportedTransport,
                "转发通道尚未实现",
            ));
        }
        let Some(session) = self.primary.as_mut() else {
            return Err(AppError::new(ErrorCode::ChannelNotOpen, "当前通道未打开"));
        };
        session
            .disconnect(connection_id)
            .await
            .map_err(AppError::from)
    }

    fn set_format(
        &mut self,
        role: ChannelRole,
        format: DisplayFormat,
        show_hex_offset: bool,
    ) -> Result<(), AppError> {
        if role != ChannelRole::Primary {
            return Err(AppError::new(
                ErrorCode::UnsupportedTransport,
                "转发通道尚未实现",
            ));
        }
        let Some(session) = self.primary.as_mut() else {
            return Err(AppError::new(ErrorCode::ChannelNotOpen, "当前通道未打开"));
        };
        session.format = format;
        session.show_hex_offset = show_hex_offset;
        self.replay_primary();
        Ok(())
    }

    fn clear_buffer(&mut self, role: ChannelRole) -> Result<(), AppError> {
        if role != ChannelRole::Primary {
            return Err(AppError::new(
                ErrorCode::UnsupportedTransport,
                "转发通道尚未实现",
            ));
        }
        let Some(session) = self.primary.as_mut() else {
            return Err(AppError::new(ErrorCode::ChannelNotOpen, "当前通道未打开"));
        };
        session.clear_buffer();
        self.send_reset();
        self.emit_stats();
        Ok(())
    }

    fn current_stats(&mut self) -> Result<StatsEvent, AppError> {
        let Some(session) = self.primary.as_mut() else {
            return Ok(StatsEvent {
                role: ChannelRole::Primary,
                stats: ChannelStats {
                    rx_bytes_total: 0,
                    tx_bytes_total: 0,
                    rx_bytes_per_second: 0,
                    tx_bytes_per_second: 0,
                    buffer_bytes: 0,
                    buffer_limit_bytes: DEFAULT_BUFFER_LIMIT_BYTES as u64,
                },
            });
        };
        Ok(StatsEvent {
            role: ChannelRole::Primary,
            stats: session.stats_snapshot(),
        })
    }

    async fn handle_event(&mut self, tagged: TaggedEvent) {
        if tagged.role != ChannelRole::Primary {
            return;
        }
        match tagged.event {
            TransportEvent::Opened => {
                if let Some(session) = self.primary.as_mut() {
                    session.state = ChannelState::Open;
                }
                self.emit_state(ChannelRole::Primary, ChannelState::Open, None);
            }
            TransportEvent::Closed { reason } => {
                if let Some(session) = self.primary.as_mut() {
                    session.state = ChannelState::Closed;
                    session.connections.clear();
                }
                self.emit_state(ChannelRole::Primary, ChannelState::Closed, Some(reason));
                self.emit_connections();
            }
            TransportEvent::Data {
                connection_id,
                direction,
                bytes,
                received_at_ms,
            } => {
                if direction == Direction::Rx {
                    if let Some(session) = self.primary.as_mut() {
                        session.record_connection_rx(connection_id, bytes.len());
                    }
                    self.handle_rx(connection_id, bytes, received_at_ms);
                }
            }
            TransportEvent::ConnectionOpened { info } => {
                if let Some(session) = self.primary.as_mut() {
                    session.add_connection(info);
                }
                self.emit_connections();
            }
            TransportEvent::ConnectionClosed {
                connection_id,
                reason,
            } => {
                if let Some(session) = self.primary.as_mut() {
                    session.remove_connection(connection_id);
                }
                self.emit_connections();
                self.emit_notice("info", "connectionClosed", reason);
            }
            TransportEvent::Error { error } => {
                self.emit_notice("error", &format!("{:?}", error.code), error.message);
            }
        }
    }

    fn handle_rx(&mut self, connection_id: u32, bytes: Bytes, received_at_ms: u64) {
        let mut entry = None;
        let mut drop_notice = None;
        if let Some(session) = self.primary.as_mut() {
            let chunk = session.make_rx_chunk(bytes, received_at_ms, connection_id);
            let seq = chunk.seq;
            let text = session.format_chunk(&chunk);
            session.record_rx(chunk.payload.len());
            drop_notice = session.push_chunk(chunk);
            entry = Some(DataFrame {
                kind: FrameKind::Entry,
                role: session.role,
                direction: Direction::Rx,
                seq,
                received_at_ms,
                connection_id,
                payload: text.into_bytes(),
            });
        }
        if let Some(frame) = entry {
            self.send_frame(frame);
        }
        if let Some(notice) = drop_notice {
            self.handle_drop(notice);
        }
    }

    fn handle_drop(&mut self, notice: DropNotice) {
        self.send_frame(DataFrame {
            kind: FrameKind::Drop,
            role: ChannelRole::Primary,
            direction: Direction::System,
            seq: notice.oldest_seq,
            received_at_ms: now_ms(),
            connection_id: 0,
            payload: Vec::new(),
        });
        self.emit_notice(
            "warning",
            "bufferOverflow",
            format!(
                "缓冲区已达上限，已丢弃 {} 段/{} 字节最旧数据",
                notice.dropped_chunks, notice.dropped_bytes
            ),
        );
    }

    fn replay_primary(&mut self) {
        let frames = if let Some(session) = self.primary.as_ref() {
            let mut frames = Vec::new();
            for chunk in session.ring.iter() {
                frames.push(DataFrame {
                    kind: FrameKind::Entry,
                    role: session.role,
                    direction: chunk.direction,
                    seq: chunk.seq,
                    received_at_ms: chunk.received_at_ms,
                    connection_id: chunk.connection_id,
                    payload: session.format_chunk(chunk).into_bytes(),
                });
            }
            frames
        } else {
            Vec::new()
        };
        self.send_reset();
        for frame in frames {
            self.send_frame(frame);
        }
        self.send_frame(DataFrame {
            kind: FrameKind::ReplayDone,
            role: ChannelRole::Primary,
            direction: Direction::System,
            seq: 0,
            received_at_ms: now_ms(),
            connection_id: 0,
            payload: Vec::new(),
        });
    }

    fn send_reset(&mut self) {
        self.send_frame(DataFrame {
            kind: FrameKind::Reset,
            role: ChannelRole::Primary,
            direction: Direction::System,
            seq: 0,
            received_at_ms: now_ms(),
            connection_id: 0,
            payload: Vec::new(),
        });
    }

    fn send_frame(&mut self, frame: DataFrame) {
        let mut drop_channel = false;
        if let Some(channel) = self.data_channel.as_ref() {
            let bytes = data_frame::encode(&frame);
            if channel.send(InvokeResponseBody::Raw(bytes)).is_err() {
                drop_channel = true;
            }
        }
        if drop_channel {
            self.data_channel = None;
        }
    }

    fn emit_stats(&mut self) {
        let Some(session) = self.primary.as_mut() else {
            return;
        };
        let payload = StatsEvent {
            role: ChannelRole::Primary,
            stats: session.stats_snapshot(),
        };
        let _ = self.app.emit("stats_updated", payload);
        if !session.connections.is_empty() {
            self.emit_connections();
        }
    }

    fn emit_state(&self, role: ChannelRole, state: ChannelState, error: Option<String>) {
        let _ = self.app.emit(
            "channel_state_changed",
            ChannelStateEvent { role, state, error },
        );
    }

    fn emit_connections(&self) {
        let connections = self
            .primary
            .as_ref()
            .map_or_else(Vec::new, |session| session.connections.clone());
        let _ = self.app.emit(
            "connection_list_changed",
            ConnectionListEvent {
                role: ChannelRole::Primary,
                connections,
            },
        );
    }

    fn emit_notice(&self, level: &str, code: &str, message: String) {
        let _ = self.app.emit(
            "app_notice",
            AppNoticeEvent {
                level: level.to_string(),
                code: code.to_string(),
                message,
            },
        );
    }
}

#[cfg(test)]
mod tests {
    use super::SendDataRequest;
    use crate::transport::SendTarget;
    use crate::types::{ChannelRole, DisplayFormat, LineEnding};

    #[test]
    fn send_target_wire_format_matches_frontend() {
        assert_eq!(
            serde_json::to_string(&SendTarget::Active).unwrap_or_default(),
            "\"active\""
        );
        assert_eq!(
            serde_json::to_string(&SendTarget::Broadcast).unwrap_or_default(),
            "\"broadcast\""
        );
        assert_eq!(
            serde_json::to_string(&SendTarget::Connection(7)).unwrap_or_default(),
            "{\"connection\":7}"
        );
    }

    #[test]
    fn send_request_deserializes_target_and_defaults_to_active() {
        let request: SendDataRequest = serde_json::from_str(
            r#"{"role":"primary","content":"41","format":"hex","lineEnding":"none","target":{"connection":7}}"#,
        )
        .expect("request with target");
        assert_eq!(request.role, ChannelRole::Primary);
        assert_eq!(request.format, DisplayFormat::Hex);
        assert_eq!(request.line_ending, LineEnding::None);
        assert_eq!(request.target, SendTarget::Connection(7));

        let legacy: SendDataRequest = serde_json::from_str(
            r#"{"role":"primary","content":"hi","format":"ascii","lineEnding":"crlf"}"#,
        )
        .expect("request without target");
        assert_eq!(legacy.target, SendTarget::Active);
    }
}
